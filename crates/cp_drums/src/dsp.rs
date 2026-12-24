//! Les briques : tout tourne a quatre fois la frequence du fichier (`FS`),
//! puis un filtre raide redescend a 48 kHz. Une saturation ou un carre y
//! gardent leurs harmoniques sans les replier dans l'audible.
//!
//! Deterministe : le hasard vient d'une graine, jamais de l'horloge.

use std::f64::consts::{PI, TAU};

/// La frequence des fichiers.
pub const SR: usize = 48_000;
/// Le surechantillonnage du rendu.
pub const OS: usize = 4;
/// La frequence du rendu.
pub const FS: f64 = (SR * OS) as f64;

/// Des secondes en echantillons du rendu.
pub fn n(sec: f64) -> usize {
    (sec * FS).round().max(0.0) as usize
}

/// Un tirage repetable (xorshift64*).
#[derive(Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        // Une graine petite donne des premiers tirages voisins : on la brasse.
        let mut z = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        Rng((z ^ (z >> 31)) | 1)
    }

    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// 0..1.
    pub fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }

    /// -1..1.
    pub fn sign(&mut self) -> f64 {
        2.0 * self.unit() - 1.0
    }

    pub fn range(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.unit()
    }
}

/// Un souffle blanc dont le niveau DANS L'AUDIBLE est le meme quel que soit
/// le surechantillonnage (sa puissance s'etale sur `OS` fois plus large).
pub fn white(r: &mut Rng) -> f64 {
    r.sign() * (OS as f64).sqrt()
}

/// Une chute exponentielle : -60 dB en `t60` secondes.
#[derive(Clone, Copy)]
pub struct Fall {
    pub v: f64,
    k: f64,
}

impl Fall {
    pub fn new(t60: f64) -> Fall {
        Fall {
            v: 1.0,
            k: fall_k(t60, FS),
        }
    }

    pub fn step(&mut self) -> f64 {
        let v = self.v;
        self.v *= self.k;
        v
    }
}

fn fall_k(t60: f64, fs: f64) -> f64 {
    10f64.powf(-3.0 / (t60.max(1e-4) * fs))
}

/// Un filtre a variable d'etat (forme TPT) : passe-bas, passe-bande (gain 1
/// au centre), passe-haut du meme echantillon.
#[derive(Clone, Copy)]
pub struct Svf {
    a1: f64,
    a2: f64,
    a3: f64,
    k: f64,
    s1: f64,
    s2: f64,
}

pub struct Bands {
    pub lp: f64,
    pub bp: f64,
    pub hp: f64,
}

impl Svf {
    pub fn new(hz: f64, q: f64) -> Svf {
        Svf::at(hz, q, FS)
    }

    pub fn at(hz: f64, q: f64, fs: f64) -> Svf {
        let g = (PI * (hz / fs).min(0.49)).tan();
        let k = 1.0 / q;
        let a1 = 1.0 / (1.0 + g * (g + k));
        Svf {
            a1,
            a2: g * a1,
            a3: g * g * a1,
            k,
            s1: 0.0,
            s2: 0.0,
        }
    }

    pub fn run(&mut self, x: f64) -> Bands {
        let v3 = x - self.s2;
        let v1 = self.a1 * self.s1 + self.a2 * v3;
        let v2 = self.s2 + self.a2 * self.s1 + self.a3 * v3;
        self.s1 = 2.0 * v1 - self.s1;
        self.s2 = 2.0 * v2 - self.s2;
        Bands {
            lp: v2,
            bp: self.k * v1,
            hp: x - self.k * v1 - v2,
        }
    }
}

const Q2: f64 = std::f64::consts::FRAC_1_SQRT_2;

/// Passe-haut et passe-bas (12 dB par octave), sur place.
pub fn hp(x: &mut [f64], hz: f64) {
    let mut f = Svf::new(hz, Q2);
    x.iter_mut().for_each(|v| *v = f.run(*v).hp);
}

pub fn lp(x: &mut [f64], hz: f64) {
    let mut f = Svf::new(hz, Q2);
    x.iter_mut().for_each(|v| *v = f.run(*v).lp);
}

/// Une cloche : `db` de plus (ou de moins) autour de `hz`.
pub fn boost(x: &mut [f64], hz: f64, q: f64, db: f64) {
    let mut f = Svf::new(hz, q);
    let g = 10f64.powf(db / 20.0) - 1.0;
    x.iter_mut().for_each(|v| *v += g * f.run(*v).bp);
}

/// La saturation : `d` pousse, le niveau d'un signal plein reste a 1. Un peu
/// d'asymetrie (`bias`) donne les harmoniques paires.
pub fn sat(x: &mut [f64], d: f64, bias: f64) {
    let (b, n) = (bias.tanh(), (d + bias).tanh() - bias.tanh());
    x.iter_mut()
        .for_each(|v| *v = ((*v * d + bias).tanh() - b) / n);
}

/// Un pli : au-dela de 1 le signal se replie (le metal, la tole).
pub fn fold(x: &mut [f64], d: f64) {
    x.iter_mut().for_each(|v| *v = (*v * d * PI * 0.5).sin());
}

/// L'echantillonneur d'autrefois : un echantillon sur `every` tenu, et
/// `bits` de resolution. Le filtre d'avant et celui d'apres sont au choix de
/// l'appelant.
pub fn crush(x: &mut [f64], every: usize, bits: u32) {
    let step = 2f64.powi(1 - bits as i32);
    let mut held = 0.0;
    for (i, v) in x.iter_mut().enumerate() {
        if i % every.max(1) == 0 {
            held = (*v / step).round() * step;
        }
        *v = held;
    }
}

/// `x` ramene a une crete de 1 (muet : inchange).
pub fn unit_peak(x: &mut [f64]) {
    let p = x.iter().fold(0.0f64, |a, v| a.max(v.abs()));
    if p > 1e-12 {
        x.iter_mut().for_each(|v| *v /= p);
    }
}

/// Ajoute `y * g` a `x`, a partir de l'echantillon `at` (x s'allonge).
pub fn mix(x: &mut Vec<f64>, y: &[f64], g: f64, at: usize) {
    if x.len() < at + y.len() {
        x.resize(at + y.len(), 0.0);
    }
    for (a, b) in x[at..].iter_mut().zip(y) {
        *a += b * g;
    }
}

/// Une impulsion carree sans repliement (polyBLEP).
pub struct Pulse {
    ph: f64,
    dt: f64,
    duty: f64,
}

impl Pulse {
    pub fn new(hz: f64, phase: f64, duty: f64) -> Pulse {
        Pulse {
            ph: phase.rem_euclid(1.0),
            dt: hz / FS,
            duty,
        }
    }

    fn blep(t: f64, dt: f64) -> f64 {
        if t < dt {
            let t = t / dt;
            t + t - t * t - 1.0
        } else if t > 1.0 - dt {
            let t = (t - 1.0) / dt;
            t * t + t + t + 1.0
        } else {
            0.0
        }
    }

    pub fn step(&mut self) -> f64 {
        let up = if self.ph < self.duty { 1.0 } else { -1.0 };
        let v = up + Self::blep(self.ph, self.dt)
            - Self::blep((self.ph + 1.0 - self.duty).fract(), self.dt);
        self.ph = (self.ph + self.dt).fract();
        v
    }
}

/// Un mode d'une peau, d'une barre, d'une plaque : frequence, chute, niveau.
#[derive(Clone, Copy, Debug)]
pub struct Mode(pub f64, pub f64, pub f64);

/// Une banque de modes frappes par `hit` (une impulsion ou un frottement) :
/// des resonateurs complexes, en simple precision, par paquets de huit. Un
/// paquet eteint (-100 dB) ne se calcule plus : les aigus d'un plateau
/// tombent bien avant ses graves.
pub fn ring(modes: &[Mode], hit: &[f64], len: usize) -> Vec<f64> {
    let mut modes = modes.to_vec();
    modes.sort_by(|a, b| b.1.total_cmp(&a.1));
    let m = modes.len().div_ceil(8) * 8;
    let (mut re, mut im) = (vec![0f32; m], vec![0f32; m]);
    let (mut c, mut s, mut a) = (vec![0f32; m], vec![0f32; m], vec![0f32; m]);
    for (i, md) in modes.iter().enumerate() {
        let w = TAU * md.0 / FS;
        let k = fall_k(md.1, FS);
        c[i] = (k * w.cos()) as f32;
        s[i] = (k * w.sin()) as f32;
        a[i] = md.2 as f32;
    }
    let ends: Vec<usize> = modes
        .chunks(8)
        .map(|p| hit.len() + n(p[0].1 * 100.0 / 60.0))
        .collect();
    let mut live = m;
    let mut out = Vec::with_capacity(len);
    for i in 0..len {
        if i % 256 == 0 {
            live = ends.iter().take_while(|e| i < **e).count() * 8;
        }
        let x = hit.get(i).copied().unwrap_or(0.0) as f32;
        let mut y = 0f32;
        for (((re, im), (c, s)), a) in re[..live]
            .chunks_exact_mut(8)
            .zip(im.chunks_exact_mut(8))
            .zip(c.chunks_exact(8).zip(s.chunks_exact(8)))
            .zip(a.chunks_exact(8))
        {
            let mut acc = [0f32; 8];
            for j in 0..8 {
                let r = re[j] * c[j] - im[j] * s[j] + a[j] * x;
                im[j] = re[j] * s[j] + im[j] * c[j];
                re[j] = r;
                acc[j] = im[j];
            }
            y += acc.iter().sum::<f32>();
        }
        out.push(y as f64);
    }
    out
}

/// Le contact d'une baguette : une bosse de `ms` millisecondes, d'aire 1
/// (le niveau d'un mode ne depend pas de la duree du contact), et du
/// souffle dedans.
pub fn strike(ms: f64, noise: f64, seed: u64) -> Vec<f64> {
    let len = n(ms / 1000.0).max(2);
    let mut r = Rng::new(seed);
    (0..len)
        .map(|i| {
            let w = 0.5 - 0.5 * (TAU * (i as f64 + 0.5) / len as f64).cos();
            w * (1.0 + noise * white(&mut r)) * 2.0 / len as f64
        })
        .collect()
}

/// Une petite piece : quatre lignes a retard bouclees (matrice de Hadamard),
/// amorties. `spread` decale les lignes (la droite et la gauche different).
pub fn room(x: &[f64], size_ms: f64, t60: f64, damp_hz: f64, spread: f64, len: usize) -> Vec<f64> {
    let taps = [1.0, 1.327, 1.713, 2.209].map(|k| n(size_ms * k * spread / 1000.0).max(1));
    let mut lines: Vec<Vec<f64>> = taps.iter().map(|&t| vec![0.0; t]).collect();
    let gain = taps.map(|t| 10f64.powf(-3.0 * t as f64 / FS / t60));
    let d = 1.0 - (-TAU * damp_hz / FS).exp();
    let mut low = [0.0; 4];
    let mut out = Vec::with_capacity(len);
    for i in 0..len {
        let dry = x.get(i).copied().unwrap_or(0.0);
        for j in 0..4 {
            let at = i % taps[j];
            low[j] += d * (lines[j][at] * gain[j] - low[j]);
        }
        let v = low;
        out.push(v[0] - v[1] + v[2] - v[3]);
        let h = [
            v[0] + v[1] + v[2] + v[3],
            v[0] - v[1] + v[2] - v[3],
            v[0] + v[1] - v[2] - v[3],
            v[0] - v[1] - v[2] + v[3],
        ];
        for j in 0..4 {
            let at = i % taps[j];
            lines[j][at] = 0.5 * h[j] + dry * 0.5;
        }
    }
    out
}

/// Le filtre qui redescend a 48 kHz : droit jusqu'a 20 kHz, -90 dB des 28.
fn decimator() -> Vec<f64> {
    const HALF: i32 = 80;
    let fc = 24_000.0 / FS;
    let beta = 8.96;
    let i0 = |x: f64| {
        let (mut s, mut t) = (1.0, 1.0);
        for k in 1..40 {
            t *= (x / (2.0 * k as f64)).powi(2);
            s += t;
        }
        s
    };
    let mut h: Vec<f64> = (-HALF..=HALF)
        .map(|i| {
            let x = i as f64;
            let sinc = if i == 0 {
                2.0 * fc
            } else {
                (TAU * fc * x).sin() / (PI * x)
            };
            sinc * i0(beta * (1.0 - (x / HALF as f64).powi(2)).max(0.0).sqrt()) / i0(beta)
        })
        .collect();
    let s: f64 = h.iter().sum();
    h.iter_mut().for_each(|v| *v /= s);
    h
}

/// Le rendu ramene a 48 kHz, sans retard.
pub fn down(x: &[f64]) -> Vec<f64> {
    let h = decimator();
    let half = h.len() / 2;
    (0..x.len().div_ceil(OS))
        .map(|i| {
            let c = i * OS;
            let lo = c.saturating_sub(half);
            let hi = (c + half + 1).min(x.len());
            x[lo..hi]
                .iter()
                .zip(&h[lo + half - c..])
                .map(|(a, b)| a * b)
                .sum()
        })
        .collect()
}
