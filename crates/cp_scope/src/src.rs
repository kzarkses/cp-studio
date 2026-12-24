//! Le son d'une source, et ce qu'on en mesure au fil de l'eau : ses derniers
//! echantillons (un anneau), sa sonie (BS.1770 / EBU R128), sa crete vraie,
//! son onde par mesure. Tout est borne : des heures de lecture tiennent dans
//! la memoire du premier jour.

use std::f64::consts::PI;

/// Ou en est la musique au DERNIER echantillon pousse.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Beat {
    pub playing: bool,
    /// Le numero de la mesure, et la place dedans (noires).
    pub bar: i64,
    pub in_bar: f64,
    /// La longueur de la mesure (noires) ; 0 : inconnue.
    pub bar_len: f64,
    pub bpm: f64,
}

/// L'anneau : 65536 echantillons (0,34 s a 192 kHz, deux fenetres d'analyse).
pub(crate) const RING: usize = 1 << 16;
/// Les colonnes d'une mesure.
pub(crate) const BINS: usize = 4096;
/// Les colonnes des deux secondes glissantes.
pub(crate) const SLIDE: usize = 2048;
/// Les dernieres sonies de 400 ms, une tous les 10 ms.
pub(crate) const HIST: usize = 2048;
/// Sous ce niveau (-100 dBFS), c'est du silence.
const QUIET: f32 = 1e-5;
/// Le temps de silence au bout duquel tout est retombe (la courbe de sonie,
/// la plus longue, montre 5,6 s).
const REST_S: f64 = 6.0;
/// Une sonie en dessous ne compte pas (la porte absolue de la norme).
pub(crate) const GATE: f32 = -70.0;
/// Ce que rend une sonie sans rien.
pub(crate) const NONE_DB: f32 = -120.0;

const HOPS_M: usize = 40;
const HOPS_S: usize = 300;
/// L'histogramme des blocs : 0,1 LU par case, de -70 a +10 LUFS.
const CASES: usize = 800;
/// Les coefficients d'un point entre deux echantillons.
const TAPS: usize = 16;
/// Les echantillons traites d'un coup.
const PART: usize = 256;

/// Un filtre du second ordre (forme transposee), une voie.
#[derive(Clone, Copy, Debug, Default)]
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    z: [[f64; 2]; 2],
}

impl Biquad {
    #[inline]
    fn run(&mut self, ch: usize, x: &mut [f64]) {
        let ([b0, b1, b2], [a1, a2]) = (self.b, self.a);
        let [mut z1, mut z2] = self.z[ch];
        for v in x {
            let y = b0 * *v + z1;
            z1 = b1 * *v - a1 * y + z2;
            z2 = b2 * *v - a2 * y;
            *v = y;
        }
        // Un nombre minuscule (denormal) couterait cent fois plus.
        let f = |z: f64| if z.abs() < 1e-25 { 0.0 } else { z };
        self.z[ch] = [f(z1), f(z2)];
    }
}

/// La ponderation K, recalculee depuis ses deux filtres analogiques : elle
/// vaut a toute frequence d'echantillonnage.
fn k_filters(sr: f64) -> [Biquad; 2] {
    let k = (PI * 1_681.974_450_955_53 / sr).tan();
    let q = 0.707_175_236_955_42;
    let vh = 10f64.powf(3.999_843_853_973_35 / 20.0);
    let vb = vh.powf(0.499_666_774_154_542);
    let a0 = 1.0 + k / q + k * k;
    let shelf = Biquad {
        b: [
            (vh + vb * k / q + k * k) / a0,
            2.0 * (k * k - vh) / a0,
            (vh - vb * k / q + k * k) / a0,
        ],
        a: [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0],
        ..Biquad::default()
    };
    let k = (PI * 38.135_470_876_024_44 / sr).tan();
    let q = 0.500_327_037_323_877_3;
    let d = 1.0 + k / q + k * k;
    let a = [2.0 * (k * k - 1.0) / d, (1.0 - k / q + k * k) / d];
    // La norme donne b = (1, -2, 1) a 48 kHz : un gain de 1,004995 dans les
    // aigus, compris dans le -0,691. Le meme partout.
    let g = 1.004_994_9 * (1.0 - a[0] + a[1]) / 4.0;
    let high = Biquad {
        b: [g, -2.0 * g, g],
        a,
        ..Biquad::default()
    };
    [shelf, high]
}

pub(crate) fn lufs(e: f64) -> f32 {
    if e <= 1e-12 {
        NONE_DB
    } else {
        (-0.691 + 10.0 * e.log10()) as f32
    }
}

/// L'onde en colonnes (minimum, maximum) de la somme des deux voies.
#[derive(Clone, Debug, Default)]
pub(crate) struct Wave {
    /// La mesure : une colonne garde ce que son dernier passage y a mis.
    pub bar: Vec<[f32; 2]>,
    /// Le passage qui a ecrit chaque colonne.
    pub pass: Vec<u32>,
    pub now: u32,
    /// La tete de lecture, en colonnes.
    pub head: f64,
    last_bar: i64,
    at: usize,
    /// Les deux dernieres secondes, un anneau.
    pub slide: Vec<[f32; 2]>,
    /// La colonne en cours, comptee depuis le debut.
    pub col: u64,
    phase: f64,
}

impl Wave {
    fn new() -> Wave {
        Wave {
            bar: vec![[0.0; 2]; BINS],
            pass: vec![0; BINS],
            now: 1,
            last_bar: i64::MIN,
            at: usize::MAX,
            slide: vec![[0.0; 2]; SLIDE],
            ..Wave::default()
        }
    }

    #[inline]
    fn put(cell: &mut [f32; 2], fresh: bool, v: f32) {
        if fresh {
            *cell = [v, v];
        } else {
            cell[0] = cell[0].min(v);
            cell[1] = cell[1].max(v);
        }
    }

    fn slide(&mut self, mono: &[f32], sr: f64) {
        let inc = SLIDE as f64 / (2.0 * sr);
        for &v in mono {
            self.phase += inc;
            let fresh = self.phase >= 1.0;
            if fresh {
                self.phase -= 1.0;
                self.col += 1;
            }
            let i = (self.col % SLIDE as u64) as usize;
            Wave::put(&mut self.slide[i], fresh, v);
        }
    }

    /// `at` : la place du dernier echantillon de `mono`.
    fn beat(&mut self, mono: &[f32], sr: f64, at: &Beat) {
        if !at.playing || at.bar_len <= 0.0 || at.bpm <= 0.0 || mono.is_empty() {
            self.at = usize::MAX;
            return;
        }
        let k = BINS as f64 / at.bar_len;
        let inc = at.bpm / 60.0 / sr * k;
        let mut pos = at.in_bar * k - (mono.len() - 1) as f64 * inc;
        let mut bar = at.bar;
        while pos < 0.0 {
            pos += BINS as f64;
            bar -= 1;
        }
        for &v in mono {
            if pos >= BINS as f64 {
                pos -= BINS as f64;
                bar += 1;
            }
            let i = (pos as usize).min(BINS - 1);
            if i != self.at {
                // Une autre mesure, ou la lecture est revenue en arriere.
                let back = self.at != usize::MAX && i + 1 < self.at;
                if bar != self.last_bar || back {
                    self.now += 1;
                    self.last_bar = bar;
                }
            }
            Wave::put(&mut self.bar[i], i != self.at, v);
            self.pass[i] = self.now;
            self.at = i;
            pos += inc;
        }
        self.head = pos;
    }
}

/// Une source : ses derniers echantillons (stereo), sa sonie, son onde.
#[derive(Clone, Debug, Default)]
pub struct Source {
    srate: f64,
    at: Beat,
    /// Les echantillons pousses depuis le debut.
    n: u64,
    ring: [Vec<f32>; 2],
    /// Depuis combien d'echantillons rien ne depasse le silence.
    quiet: u64,
    // La sonie
    filters: [Biquad; 2],
    hop: usize,
    hop_at: usize,
    hop_e: f64,
    /// Les energies de 10 ms (300), les sonies de 400 ms ([`HIST`]).
    energy: Vec<f64>,
    mom: Vec<f32>,
    hops: u64,
    /// Les pas de 10 ms d'affilee (un trou repart de zero).
    run: u64,
    short: f32,
    cases: Vec<(u32, f64)>,
    total: f32,
    // La crete vraie
    phases: [[f32; TAPS]; 3],
    over: usize,
    tail: [[f32; TAPS]; 2],
    peak: f32,
    // Le coup de grosse caisse : la crete du grave, par pas de 10 ms.
    low: [f32; 2],
    kicks: [f32; 3],
    pub(crate) wave: Wave,
}

/// Le plus grand module, par huit a la fois.
fn max_abs(x: &[f32]) -> f32 {
    let mut m = [0.0f32; 8];
    let mut it = x.chunks_exact(8);
    for c in &mut it {
        for (m, v) in m.iter_mut().zip(c) {
            let a = v.abs();
            *m = if a > *m { a } else { *m };
        }
    }
    let r = it.remainder().iter().fold(0.0f32, |a, v| a.max(v.abs()));
    m.iter().fold(r, |a, &v| a.max(v))
}

/// Les trois filtres qui donnent le son au quart, a la moitie et aux trois
/// quarts de deux echantillons (un sinus cardinal sous une fenetre de Hann).
fn between() -> [[f32; TAPS]; 3] {
    let mut out = [[0.0; TAPS]; 3];
    let half = TAPS as f64 / 2.0;
    for (p, h) in out.iter_mut().enumerate() {
        let f = (p + 1) as f64 / 4.0;
        let mut raw = [0.0f64; TAPS];
        for (i, v) in raw.iter_mut().enumerate() {
            let x = i as f64 - (half - 1.0) - f;
            *v = (PI * x).sin() / (PI * x) * (0.5 + 0.5 * (PI * x / half).cos());
        }
        let sum: f64 = raw.iter().sum();
        for (o, v) in h.iter_mut().zip(raw) {
            *o = (v / sum) as f32;
        }
    }
    out
}

impl Source {
    pub fn new() -> Source {
        Source::default()
    }

    /// Une autre piste : rien de l'ancienne ne reste.
    pub fn reset(&mut self) {
        *self = Source::new();
    }

    fn start(srate: f64) -> Source {
        Source {
            srate,
            ring: [vec![0.0; RING], vec![0.0; RING]],
            quiet: u64::MAX / 2,
            filters: k_filters(srate),
            hop: (srate / 100.0).round().max(1.0) as usize,
            energy: vec![0.0; HOPS_S],
            mom: vec![NONE_DB; HIST],
            short: NONE_DB,
            cases: vec![(0, 0.0); CASES],
            total: NONE_DB,
            phases: between(),
            // Au-dela de 96 kHz, les echantillons serrent deja la crete.
            over: if srate < 80_000.0 {
                4
            } else if srate < 160_000.0 {
                2
            } else {
                1
            },
            wave: Wave::new(),
            ..Source::default()
        }
    }

    /// La suite du son (`l` et `r` de meme longueur, de 0 a plusieurs
    /// milliers d'echantillons), dans l'ordre et sans trou. Une autre
    /// frequence d'echantillonnage repart de zero. N'alloue rien en regime.
    pub fn push(&mut self, srate: f64, l: &[f32], r: &[f32], at: Beat) {
        if !srate.is_finite() || srate < 1000.0 {
            return;
        }
        if srate != self.srate || self.ring[0].is_empty() {
            *self = Source::start(srate);
        }
        self.at = at;
        let len = l.len().min(r.len());
        let mut i = 0;
        while i < len {
            let m = (len - i).min(PART).min(self.hop - self.hop_at);
            self.part(&l[i..i + m], &r[i..i + m], (len - i - m) as f64);
            i += m;
        }
    }

    /// Un morceau d'au plus [`PART`] echantillons, dans un seul pas de 10 ms ;
    /// `after` : ce qui le suit dans la meme poussee.
    fn part(&mut self, l: &[f32], r: &[f32], after: f64) {
        let m = l.len();
        let mut clean = [[0.0f32; PART]; 2];
        for (c, x) in clean.iter_mut().zip([l, r]) {
            for (o, &v) in c.iter_mut().zip(x) {
                *o = if v.is_finite() { v } else { 0.0 };
            }
        }
        let at = (self.n % RING as u64) as usize;
        for (ring, x) in self.ring.iter_mut().zip(&clean) {
            let a = m.min(RING - at);
            ring[at..at + a].copy_from_slice(&x[..a]);
            ring[..m - a].copy_from_slice(&x[a..m]);
        }
        self.n += m as u64;
        let top = max_abs(&clean[0][..m]).max(max_abs(&clean[1][..m]));
        self.quiet = if top > QUIET {
            0
        } else {
            self.quiet + m as u64
        };
        // La ponderation K, puis l'energie.
        for (ch, x) in clean.iter().enumerate() {
            let mut w = [0.0f64; PART];
            for (o, &v) in w.iter_mut().zip(&x[..m]) {
                *o = v as f64;
            }
            for f in &mut self.filters {
                f.run(ch, &mut w[..m]);
            }
            self.hop_e += w[..m].iter().map(|v| v * v).sum::<f64>();
        }
        for (ch, x) in clean.iter().enumerate() {
            self.true_peak(ch, &x[..m], top);
        }
        let mut mono = [0.0f32; PART];
        for ((o, a), b) in mono.iter_mut().zip(&clean[0][..m]).zip(&clean[1][..m]) {
            *o = (a + b) * 0.5;
        }
        self.kick(&mono[..m]);
        self.wave.slide(&mono[..m], self.srate);
        let mut beat = self.at;
        beat.in_bar -= after * beat.bpm / 60.0 / self.srate;
        self.wave.beat(&mono[..m], self.srate, &beat);
        self.hop_at += m;
        if self.hop_at >= self.hop {
            self.hop_done();
        }
    }

    fn kick(&mut self, x: &[f32]) {
        let k = 1.0 - (-std::f64::consts::TAU * 130.0 / self.srate).exp() as f32;
        let [mut a, mut b] = self.low;
        let mut top = self.kicks[0];
        for &v in x {
            a += k * (v - a);
            b += k * (a - b);
            top = top.max(b.abs());
        }
        let f = |z: f32| if z.abs() < 1e-20 { 0.0 } else { z };
        self.low = [f(a), f(b)];
        self.kicks[0] = top;
    }

    /// La crete entre les echantillons : le son au quart, a la moitie et aux
    /// trois quarts (a 88,2 et 96 kHz, la moitie suffit).
    fn true_peak(&mut self, ch: usize, x: &[f32], top: f32) {
        self.peak = self.peak.max(max_abs(x));
        let m = x.len();
        let mut buf = [0.0f32; PART + TAPS];
        buf[..TAPS].copy_from_slice(&self.tail[ch]);
        buf[TAPS..TAPS + m].copy_from_slice(x);
        let mut keep = [0.0f32; TAPS];
        keep.copy_from_slice(&buf[m..m + TAPS]);
        // Aucun point entre deux echantillons ne depasse de plus de trois
        // fois le plus grand : rien a chercher dans un passage calme.
        let near = top.max(max_abs(&self.tail[ch]));
        self.tail[ch] = keep;
        if self.over == 1 || near * 3.0 <= self.peak {
            return;
        }
        for (p, h) in self.phases.iter().enumerate() {
            if self.over == 2 && p != 1 {
                continue;
            }
            let mut acc = [0.0f32; PART];
            for (k, &c) in h.iter().enumerate() {
                for (o, &v) in acc[..m].iter_mut().zip(&buf[k + 1..k + 1 + m]) {
                    *o += c * v;
                }
            }
            self.peak = self.peak.max(max_abs(&acc[..m]));
        }
    }

    fn hop_done(&mut self) {
        let e = self.hop_e / self.hop as f64;
        self.hop_e = 0.0;
        self.hop_at = 0;
        self.kicks = [0.0, self.kicks[0], self.kicks[1]];
        self.energy[(self.hops % HOPS_S as u64) as usize] = e;
        self.hops += 1;
        self.run += 1;
        let mean = |n: usize| -> f64 {
            let n = n.min(self.run as usize);
            let mut t = 0.0;
            for i in 0..n {
                t += self.energy[((self.hops - 1 - i as u64) % HOPS_S as u64) as usize];
            }
            t / n as f64
        };
        let em = mean(HOPS_M);
        // Juste apres un trou, une fenetre d'un dixieme de seconde au moins.
        let m = if self.run >= 10 || self.hops < 10 {
            lufs(em)
        } else {
            self.momentary_at(1)
        };
        self.short = lufs(mean(HOPS_S));
        self.mom[(self.hops % HIST as u64) as usize] = m;
        // Un bloc de 400 ms tous les 100 ms, garde par sa sonie.
        if self.run >= HOPS_M as u64 && self.run % 10 == 0 {
            let l = lufs(em);
            if l > GATE {
                let c = (((l - GATE) * 10.0) as usize).min(CASES - 1);
                self.cases[c].0 += 1;
                self.cases[c].1 += em;
                self.total = self.gated();
            }
        }
    }

    /// La sonie integree : la moyenne des blocs au-dessus de la porte
    /// relative (10 LU sous la moyenne de ceux au-dessus de -70 LUFS).
    fn gated(&self) -> f32 {
        let mean = |from: usize| {
            let (mut n, mut e) = (0u64, 0.0);
            for c in &self.cases[from..] {
                n += u64::from(c.0);
                e += c.1;
            }
            if n == 0 { 0.0 } else { e / n as f64 }
        };
        let gate = lufs(mean(0)) - 10.0;
        let from = ((gate - GATE) * 10.0).round().max(0.0) as usize;
        lufs(mean(from.min(CASES - 1)))
    }

    /// Du son a manque (l'anneau a deborde) : les fenetres glissantes
    /// repartent, les mesures totales restent.
    pub fn gap(&mut self) {
        for r in &mut self.ring {
            r.fill(0.0);
        }
        for f in &mut self.filters {
            f.z = Default::default();
        }
        self.tail = Default::default();
        self.low = [0.0; 2];
        self.kicks = [0.0; 3];
        self.hop_at = 0;
        self.hop_e = 0.0;
        self.run = 0;
        self.wave.at = usize::MAX;
    }

    /// Plus rien ne bouge : silence, et toutes les queues sont retombees.
    /// Les images peuvent s'arreter.
    pub fn at_rest(&self) -> bool {
        self.n == 0 || self.quiet as f64 >= REST_S * self.srate
    }

    /// Remet a zero la sonie totale et la crete.
    pub fn reset_loudness(&mut self) {
        self.cases.fill((0, 0.0));
        self.total = NONE_DB;
        self.peak = 0.0;
    }

    /// La sonie courte (3 s), en LUFS ; `None` : rien d'audible.
    pub fn short_lufs(&self) -> Option<f32> {
        (self.n > 0 && self.hops > 0 && self.short > GATE).then_some(self.short)
    }

    /// La sonie de 400 ms (LUFS, [`NONE_DB`] sans rien).
    pub(crate) fn momentary(&self) -> f32 {
        self.mom
            .get((self.hops % HIST as u64) as usize)
            .copied()
            .unwrap_or(NONE_DB)
    }

    /// La sonie de 400 ms, `back` pas de 10 ms plus tot.
    pub(crate) fn momentary_at(&self, back: usize) -> f32 {
        if back as u64 >= self.hops.min(HIST as u64) {
            return NONE_DB;
        }
        self.mom[((self.hops - back as u64) % HIST as u64) as usize]
    }

    pub(crate) fn short(&self) -> f32 {
        if self.hops == 0 { NONE_DB } else { self.short }
    }

    /// La sonie integree, avec ses deux portes.
    pub(crate) fn integrated(&self) -> f32 {
        if self.n == 0 { NONE_DB } else { self.total }
    }

    /// La crete vraie, en dB.
    pub(crate) fn peak_db(&self) -> f32 {
        20.0 * self.peak.max(1e-6).log10()
    }

    /// Le grave en ce moment (0..1 environ), pour ce qui bat avec lui.
    pub(crate) fn thump(&self) -> f32 {
        self.kicks.iter().fold(0.0, |a: f32, &v| a.max(v))
    }

    pub(crate) fn srate(&self) -> f64 {
        self.srate
    }

    pub(crate) fn beat(&self) -> Beat {
        self.at
    }

    /// Les echantillons pousses depuis le debut.
    pub(crate) fn count(&self) -> u64 {
        self.n
    }

    /// Les `n` echantillons avant `end` sont du silence.
    pub(crate) fn silent(&self, end: u64, n: usize) -> bool {
        let last = self.n.saturating_sub(self.quiet);
        self.n == 0 || last + n as u64 <= end
    }

    /// Les `re.len()` echantillons avant `end`, chacun fois sa fenetre ;
    /// `end` au plus [`Source::count`].
    pub(crate) fn read(&self, end: u64, win: &[f32], re: &mut [f32], im: &mut [f32]) {
        let n = re.len().min(win.len());
        let from = (end.wrapping_sub(n as u64) % RING as u64) as usize;
        let a = n.min(RING - from);
        for (ring, out) in self.ring.iter().zip([re, im]) {
            let (o1, o2) = out[..n].split_at_mut(a);
            let (w1, w2) = win[..n].split_at(a);
            for ((o, v), w) in o1.iter_mut().zip(&ring[from..]).zip(w1) {
                *o = v * w;
            }
            for ((o, v), w) in o2.iter_mut().zip(&ring[..]).zip(w2) {
                *o = v * w;
            }
        }
    }

    /// L'echantillon a la place `at` (compte depuis le debut).
    #[inline]
    pub(crate) fn frame(&self, at: u64) -> (f32, f32) {
        let i = (at % RING as u64) as usize;
        (self.ring[0][i], self.ring[1][i])
    }

    /// Le tempo d'une fenetre a la frequence d'echantillonnage du son :
    /// `at44` echantillons a 44,1 kHz.
    pub(crate) fn scaled(&self, at44: usize) -> usize {
        (at44 as f64 * self.srate / 44_100.0).round() as usize
    }

    /// La correlation des deux voies sur les `n` derniers echantillons (-1 :
    /// en opposition, 0 : sans rapport, +1 : mono) ; `None` : du silence.
    pub(crate) fn correlation(&self, n: usize) -> Option<f32> {
        let n = n.min(RING).min(self.n as usize);
        let (mut ll, mut rr, mut lr) = (0.0f32, 0.0f32, 0.0f32);
        for i in self.n - n as u64..self.n {
            let (l, r) = self.frame(i);
            ll += l * l;
            rr += r * r;
            lr += l * r;
        }
        (ll + rr > 1e-7 * n as f32).then(|| (lr / (ll * rr + 1e-12).sqrt()).clamp(-1.0, 1.0))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::f64::consts::TAU;

    pub(crate) fn sine(sr: f64, hz: f64, a: f64, ph: f64, secs: f64) -> Vec<f32> {
        (0..(sr * secs) as usize)
            .map(|i| (a * (TAU * hz * i as f64 / sr + ph).sin()) as f32)
            .collect()
    }

    /// Pousse par morceaux de tailles inegales, comme REAPER.
    pub(crate) fn feed(s: &mut Source, sr: f64, l: &[f32], r: &[f32]) {
        let mut i = 0;
        for m in [441usize, 64, 1024, 1, 333, 2048].iter().cycle() {
            if i >= l.len() {
                break;
            }
            let e = (i + m).min(l.len());
            s.push(sr, &l[i..e], &r[i..e], Beat::default());
            i = e;
        }
    }

    const RATES: [f64; 5] = [44_100.0, 48_000.0, 88_200.0, 96_000.0, 192_000.0];

    #[test]
    fn a_1k_tone_at_minus_23_reads_minus_23_lufs() {
        for sr in RATES {
            let x = sine(sr, 1000.0, 10f64.powf(-23.0 / 20.0), 0.0, 4.0);
            let mut s = Source::new();
            feed(&mut s, sr, &x, &x);
            for (n, v) in [
                ("400 ms", s.momentary()),
                ("3 s", s.short_lufs().unwrap()),
                ("integree", s.integrated()),
            ] {
                assert!((v + 23.0).abs() < 0.05, "{sr} {n} : {v}");
            }
            assert!((s.peak_db() + 23.0).abs() < 0.05, "{sr} : {}", s.peak_db());
            // Une voie seule : 3 dB de moins.
            let z = vec![0.0; x.len()];
            let mut s = Source::new();
            feed(&mut s, sr, &x, &z);
            assert!((s.integrated() + 26.01).abs() < 0.05);
        }
    }

    /// La ponderation K a d'autres frequences, contre la norme (les filtres
    /// de 48 kHz evalues exactement).
    #[test]
    fn the_k_curve_is_the_same_at_every_rate() {
        let gain = |sr: f64, hz: f64| {
            let f = k_filters(sr);
            let w = TAU * hz / sr;
            f.iter()
                .map(|q| {
                    let z = |c: [f64; 3]| {
                        let r = c[0] + c[1] * w.cos() + c[2] * (2.0 * w).cos();
                        let i = -c[1] * w.sin() - c[2] * (2.0 * w).sin();
                        r.hypot(i)
                    };
                    20.0 * (z(q.b) / z([1.0, q.a[0], q.a[1]])).log10()
                })
                .sum::<f64>()
        };
        // Les coefficients publies de la norme, a 48 kHz.
        let f = k_filters(48_000.0);
        for (got, want) in [
            (f[0].b[0], 1.535_124_859_586_97),
            (f[0].b[1], -2.691_696_189_406_38),
            (f[0].b[2], 1.198_392_810_852_85),
            (f[0].a[0], -1.690_659_293_182_41),
            (f[0].a[1], 0.732_480_774_215_85),
            (f[1].b[0], 1.0),
            (f[1].a[0], -1.990_047_454_833_98),
            (f[1].a[1], 0.990_072_250_366_21),
        ] {
            assert!((got - want).abs() < 1e-6, "{got} pour {want}");
        }
        for sr in RATES {
            for hz in [30.0, 60.0, 200.0, 1000.0, 3000.0, 8000.0] {
                let (a, b) = (gain(sr, hz), gain(48_000.0, hz));
                assert!((a - b).abs() < 0.12, "{sr} {hz} : {a} pour {b}");
            }
        }
    }

    #[test]
    fn the_two_gates_leave_the_quiet_parts_out() {
        let sr = 48_000.0;
        let a = |db: f64| 10f64.powf(db / 20.0);
        // Dix secondes a -20, dix a -40 (sous la porte relative), dix de
        // presque rien (sous la porte absolue).
        let mut x = sine(sr, 1000.0, a(-20.0), 0.0, 10.0);
        x.extend(sine(sr, 1000.0, a(-40.0), 0.0, 10.0));
        x.extend(sine(sr, 1000.0, a(-85.0), 0.0, 10.0));
        let mut s = Source::new();
        feed(&mut s, sr, &x, &x);
        assert!((s.integrated() + 20.0).abs() < 0.15, "{}", s.integrated());
        // A -26, il passe la porte : la moyenne des energies.
        let mut x = sine(sr, 1000.0, a(-20.0), 0.0, 10.0);
        x.extend(sine(sr, 1000.0, a(-26.0), 0.0, 10.0));
        let mut s = Source::new();
        feed(&mut s, sr, &x, &x);
        let want = 10.0 * ((a(-20.0).powi(2) + a(-26.0).powi(2)) / 2.0).log10();
        assert!((f64::from(s.integrated()) - want).abs() < 0.1);
        s.reset_loudness();
        assert_eq!(s.integrated(), NONE_DB);
        assert!(s.short_lufs().is_some(), "la fenetre glissante reste");
    }

    #[test]
    fn hours_of_sound_do_not_grow() {
        let mut s = Source::new();
        let x = sine(48_000.0, 440.0, 0.2, 0.0, 0.5);
        feed(&mut s, 48_000.0, &x, &x);
        let caps = |s: &Source| {
            (
                s.ring[0].capacity(),
                s.energy.capacity(),
                s.mom.capacity(),
                s.cases.capacity(),
                s.wave.bar.capacity(),
            )
        };
        let c = caps(&s);
        for _ in 0..200 {
            feed(&mut s, 48_000.0, &x, &x);
        }
        assert_eq!(c, caps(&s));
    }

    #[test]
    fn the_peak_between_two_samples_is_seen() {
        // Un quart de la frequence, a 45 degres : chaque echantillon vaut
        // 0,707, la crete vraie 1.
        for (sr, hz) in [
            (44_100.0, 11_025.0),
            (48_000.0, 12_000.0),
            (96_000.0, 24_000.0),
        ] {
            let x = sine(sr, hz, 1.0, std::f64::consts::FRAC_PI_4, 0.5);
            let top = x.iter().fold(0.0f32, |a, v| a.max(v.abs()));
            assert!((top - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-3);
            let mut s = Source::new();
            // Une montee douce : pas de clic au debut.
            let n = x.len();
            let y: Vec<f32> = x
                .iter()
                .enumerate()
                .map(|(i, v)| v * (i as f32 / 2000.0).min((n - i) as f32 / 2000.0).min(1.0))
                .collect();
            feed(&mut s, sr, &y, &y);
            assert!(s.peak_db().abs() < 0.1, "{sr} : {}", s.peak_db());
        }
    }

    #[test]
    fn correlation_reads_mono_wide_and_against() {
        let sr = 48_000.0;
        let a = sine(sr, 300.0, 0.5, 0.0, 1.0);
        let q = sine(sr, 300.0, 0.5, std::f64::consts::FRAC_PI_2, 1.0);
        let m: Vec<f32> = a.iter().map(|v| -v).collect();
        for (r, want) in [(&a, 1.0f32), (&q, 0.0), (&m, -1.0)] {
            let mut s = Source::new();
            feed(&mut s, sr, &a, r);
            let c = s.correlation(1600).unwrap();
            assert!((c - want).abs() < 0.02, "{c} pour {want}");
        }
        let mut s = Source::new();
        feed(&mut s, sr, &[0.0; 4000], &[0.0; 4000]);
        assert_eq!(s.correlation(1600), None);
    }

    #[test]
    fn it_rests_after_the_silence_and_wakes_up() {
        let sr = 48_000.0;
        let mut s = Source::new();
        assert!(s.at_rest());
        let x = sine(sr, 300.0, 0.5, 0.0, 0.5);
        feed(&mut s, sr, &x, &x);
        assert!(!s.at_rest());
        let z = vec![0.0; sr as usize];
        for _ in 0..5 {
            feed(&mut s, sr, &z, &z);
        }
        assert!(!s.at_rest());
        feed(&mut s, sr, &z, &z);
        feed(&mut s, sr, &z, &z);
        assert!(s.at_rest());
        assert_eq!(s.short_lufs(), None);
        feed(&mut s, sr, &x, &x);
        assert!(!s.at_rest());
    }

    #[test]
    fn a_gap_restarts_the_windows_and_keeps_the_totals() {
        let sr = 48_000.0;
        let mut s = Source::new();
        let x = sine(sr, 1000.0, 0.5, 0.0, 4.0);
        feed(&mut s, sr, &x, &x);
        let (i, p) = (s.integrated(), s.peak_db());
        s.gap();
        let y = sine(sr, 1000.0, 0.05, 0.0, 0.3);
        feed(&mut s, sr, &y, &y);
        assert_eq!((s.integrated(), s.peak_db()), (i, p));
        // Les 3 s ne melangent pas l'avant et l'apres.
        assert!((s.short_lufs().unwrap() - (i - 20.0)).abs() < 0.3);
        assert!((s.momentary() - (i - 20.0)).abs() < 0.3);
    }

    #[test]
    fn a_bar_keeps_its_last_pass_and_dims_the_one_before() {
        let sr = 48_000.0;
        let mut s = Source::new();
        // 120 BPM, 4/4 : une mesure de 96000 echantillons. La mesure 0 a
        // 0,5, la mesure 1 a 0,25 jusqu'a son milieu.
        let bar = 96_000usize;
        let total = bar + bar / 2;
        let mut i = 0;
        while i < total {
            let m = 777.min(total - i);
            let x: Vec<f32> = (i..i + m)
                .map(|k| if k < bar { 0.5 } else { 0.25 })
                .collect();
            let last = i + m - 1;
            let at = Beat {
                playing: true,
                bar: (last / bar) as i64,
                in_bar: (last % bar) as f64 / 24_000.0,
                bar_len: 4.0,
                bpm: 120.0,
            };
            s.push(sr, &x, &x, at);
            i += m;
        }
        let w = &s.wave;
        assert!((w.head - BINS as f64 / 2.0).abs() < 1.0, "{}", w.head);
        for (i, (c, p)) in w.bar.iter().zip(&w.pass).enumerate() {
            let now = i < BINS / 2;
            let want = if now { 0.25 } else { 0.5 };
            assert_eq!(*c, [want, want], "colonne {i}");
            assert_eq!(*p == w.now, now, "colonne {i}");
        }
    }

    #[test]
    fn a_long_push_is_the_same_as_many_short_ones() {
        let sr = 44_100.0;
        let x = sine(sr, 220.0, 0.4, 0.3, 1.5);
        let (mut a, mut b) = (Source::new(), Source::new());
        a.push(sr, &x, &x, Beat::default());
        feed(&mut b, sr, &x, &x);
        assert_eq!(a.count(), b.count());
        assert!((a.integrated() - b.integrated()).abs() < 1e-4);
        assert!((a.peak_db() - b.peak_db()).abs() < 1e-3);
        assert_eq!(a.wave.col, b.wave.col);
        assert_eq!(a.frame(60_000), b.frame(60_000));
    }
}
