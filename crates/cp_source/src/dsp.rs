//! Les briques du son, sans etat de voix : le hasard, les corrections
//! PolyBLEP, les tables (sinus, fenetre, gauchissement, coefficient du
//! filtre), la saturation, le calage sur une gamme, le demi-bande du
//! surechantillonnage, le lissage des reglages.
//!
//! Tout ce qui coute (sinus, tangente, puissance) est en TABLE, construite une
//! fois hors du fil audio : le fil audio ne fait que lire et interpoler.

use std::sync::OnceLock;

// ---------------------------------------------------------------------------
// Le hasard.

/// xorshift64* : un generateur par voix, tire seulement quand un bruit, un
/// grain ou une phase aleatoire le demande.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        // splitmix64 : deux graines voisines donnent deux suites sans rapport,
        // et jamais l'etat nul (le point fixe de xorshift).
        let mut z = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        Rng(if z == 0 { 0x2545_F491_4F6C_DD1D } else { z })
    }

    /// De 0 (compris) a 1 (exclu).
    #[inline]
    pub fn next(&mut self) -> f64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f64 / (1u64 << 53) as f64
    }

    /// De -1 a 1.
    #[inline]
    pub fn bi(&mut self) -> f64 {
        self.next() * 2.0 - 1.0
    }
}

// ---------------------------------------------------------------------------
// Les corrections PolyBLEP.

/// La correction PolyBLEP d'un saut unitaire vers le HAUT (phase `t`, pas
/// `dt`, en tours). Au-dela d'un quart de tour par echantillon les deux
/// voisinages du saut se recouvrent : rien a corriger (le Sound Gen, `blep`).
#[inline]
pub(crate) fn blep(t: f64, dt: f64) -> f64 {
    if dt >= 0.25 || dt <= 0.0 {
        0.0
    } else if t < dt {
        let x = t / dt;
        x + x - x * x - 1.0
    } else if t > 1.0 - dt {
        let x = (t - 1.0) / dt;
        x * x + x + x + 1.0
    } else {
        0.0
    }
}

/// La correction de la scie MONTANTE (`2q - 1`, elle saute vers le bas au
/// tour) sous modulation de phase : `dq` est le pas reellement fait depuis
/// l'echantillon d'avant (ramene a un demi-tour) ; lue a l'envers, elle saute
/// vers le haut (le Sound Gen, `blep_saw_pm`, pour une scie montante).
#[inline]
pub(crate) fn blep_saw(q: f64, dq: f64) -> f64 {
    if dq >= 0.0 {
        -blep(q, dq)
    } else {
        blep(1.0 - q, -dq)
    }
}

/// La correction du carre (`+1` puis `-1`) sous modulation de phase (le
/// Sound Gen, `blep_sq_pm`).
#[inline]
pub(crate) fn blep_sq(q: f64, dq: f64) -> f64 {
    let half = |x: f64| if x < 0.5 { x + 0.5 } else { x - 0.5 };
    if dq >= 0.0 {
        blep(q, dq) - blep(half(q), dq)
    } else {
        let m = 1.0 - q;
        blep(half(m), -dq) - blep(m, -dq)
    }
}

// ---------------------------------------------------------------------------
// Les tables.

const SINE_N: usize = 4096;

/// Un sinus en table (4096 points, interpolation lineaire : erreur ~3e-7).
fn sine_table() -> &'static [f32] {
    static T: OnceLock<Vec<f32>> = OnceLock::new();
    T.get_or_init(|| {
        (0..=SINE_N)
            .map(|i| (std::f64::consts::TAU * i as f64 / SINE_N as f64).sin() as f32)
            .collect()
    })
}

/// Les tables partagees par toutes les instances, construites une fois.
pub(crate) struct Tables {
    sine: &'static [f32],
    hann: Vec<f32>,
    /// Le gauchissement `ph^(1 + 3w)` : 17 rangees (w = 0, 1/16, ... 1) de
    /// 257 points.
    warp: Vec<f32>,
}

const HANN_N: usize = 1024;
pub(crate) const WARP_ROWS: usize = 17;
const WARP_N: usize = 256;

pub(crate) fn tables() -> &'static Tables {
    static T: OnceLock<Tables> = OnceLock::new();
    T.get_or_init(|| {
        let hann = (0..=HANN_N)
            .map(|i| {
                let s = (std::f64::consts::PI * i as f64 / HANN_N as f64).sin();
                (s * s) as f32
            })
            .collect();
        let mut warp = Vec::with_capacity(WARP_ROWS * (WARP_N + 1));
        for row in 0..WARP_ROWS {
            let e = 1.0 + 3.0 * row as f64 / (WARP_ROWS - 1) as f64;
            for i in 0..=WARP_N {
                warp.push((i as f64 / WARP_N as f64).powf(e) as f32);
            }
        }
        Tables {
            sine: sine_table(),
            hann,
            warp,
        }
    })
}

impl Tables {
    /// sin(2 pi ph), ph en tours (0..1).
    #[inline]
    pub fn sin(&self, ph: f64) -> f64 {
        let x = ph * SINE_N as f64;
        let i = (x as usize).min(SINE_N - 1);
        let t = x - i as f64;
        let a = self.sine[i] as f64;
        a + (self.sine[i + 1] as f64 - a) * t
    }

    /// La fenetre de Hann `sin^2(pi x)`, x de 0 a 1.
    #[inline]
    pub fn hann(&self, x: f64) -> f64 {
        let y = x.clamp(0.0, 1.0) * HANN_N as f64;
        let i = (y as usize).min(HANN_N - 1);
        let t = y - i as f64;
        let a = self.hann[i] as f64;
        a + (self.hann[i + 1] as f64 - a) * t
    }

    /// `ph^(1 + 3w)` : deux rangees voisines, interpolees.
    #[inline]
    pub fn warp(&self, ph: f64, w: f64) -> f64 {
        let r = w.clamp(0.0, 1.0) * (WARP_ROWS - 1) as f64;
        let ri = (r as usize).min(WARP_ROWS - 2);
        let rt = r - ri as f64;
        let x = ph.clamp(0.0, 1.0) * WARP_N as f64;
        let i = (x as usize).min(WARP_N - 1);
        let t = x - i as f64;
        let row = |k: usize| {
            let b = k * (WARP_N + 1) + i;
            let a = self.warp[b] as f64;
            a + (self.warp[b + 1] as f64 - a) * t
        };
        let a = row(ri);
        if rt <= 0.0 {
            a
        } else {
            a + (row(ri + 1) - a) * rt
        }
    }
}

/// tanh par une fraction de Lambert (7e ordre) : ~1e-7 d'erreur jusqu'a 3,
/// bornee a +-1 ensuite. Une division, aucune exponentielle.
#[inline]
pub(crate) fn tanh(x: f64) -> f64 {
    let x = x.clamp(-5.0, 5.0);
    let x2 = x * x;
    let n = x * (135135.0 + x2 * (17325.0 + x2 * (378.0 + x2)));
    let d = 135135.0 + x2 * (62370.0 + x2 * (3150.0 + x2 * 28.0));
    (n / d).clamp(-1.0, 1.0)
}

/// La saturation d'AVANT (v0.3, l'oracle fige) : `tanh(x g) / g`. Elle
/// baissait le son de 14 dB, bouton a fond.
#[cfg(test)]
pub(crate) fn drive(x: f64, d: f64) -> f64 {
    if d <= 0.0 {
        return x;
    }
    let g = 1.0 + 6.0 * d;
    x + (tanh(x * g) / g - x) * drive_open(d)
}

/// Son ouverture. Le moteur la LISSE a part : prise de la valeur lissee, un
/// grand saut du bouton la traverserait vingt fois trop vite.
#[inline]
pub(crate) fn drive_open(d: f64) -> f64 {
    (d * 20.0).clamp(0.0, 1.0)
}

/// La saturation : `tanh(x g) m`, g = 1 + 6 d. `m` rend au son l'energie que
/// la courbe lui prend (celle d'un signal de crete [`DRIVE_AT`]) : Drive MORD
/// sans baisser le volume. A d = 0 elle est NEUTRE (la v0.2 y laissait un
/// tanh), et elle s'ouvre en fondu (`open`) sur d de 0 a 0,05 : le premier
/// cran du bouton ne saute pas.
#[inline]
pub(crate) fn drive_by(x: f64, d: f64, open: f64) -> f64 {
    if d <= 0.0 {
        return x;
    }
    let g = 1.0 + 6.0 * d;
    let t = tanh(x * g) * drive_makeup(g);
    x + (t - x) * open
}

/// La crete du son pour lequel la compensation de Drive est juste.
const DRIVE_AT: f64 = 0.8;

#[inline]
fn drive_makeup(g: f64) -> f64 {
    const E: f64 = DRIVE_AT * DRIVE_AT / 2.0;
    (1.0 + g * g * E).sqrt() / g
}

/// `2^x` sans appel de bibliotheque : `x = i + f`, `i` l'entier d'en
/// dessous (par la conversion entiere, pas `floor`, un appel sans SSE4),
/// `f` dans [0, 1[, `2^f` par sa serie au 11e ordre (erreur relative
/// < 3e-11, soit 5e-8 cent), `2^i` pose dans l'exposant. Exact en 0 (rend 1).
/// La hauteur a l'echantillon d'une voix modulee : un pas par echantillon et
/// par couche.
#[inline]
pub(crate) fn exp2_fast(x: f64) -> f64 {
    let x = x.clamp(-1000.0, 1000.0);
    let t = x as i64;
    let i = if (t as f64) > x { t - 1 } else { t };
    let f = (x - i as f64) * std::f64::consts::LN_2;
    // e^f, Horner.
    let mut p = 1.0 / 39916800.0;
    for c in [
        1.0 / 3628800.0,
        1.0 / 362880.0,
        1.0 / 40320.0,
        1.0 / 5040.0,
        1.0 / 720.0,
        1.0 / 120.0,
        1.0 / 24.0,
        1.0 / 6.0,
        0.5,
        1.0,
        1.0,
    ] {
        p = p * f + c;
    }
    p * f64::from_bits(((i + 1023) as u64) << 52)
}

// ---------------------------------------------------------------------------
// Le calage sur une gamme (le Sound Gen, `sg_mask` et `sg_snap`, au
// caractere pres).

/// Le masque de douze bits de la gamme `sc` (1..16 ; 0 : Off) : le bit k dit
/// « k demi-tons au-dessus de la tonique est dans la gamme ».
pub(crate) fn scale_mask(sc: usize) -> u32 {
    match sc {
        0 | 1 => 4095,
        2 => 2741,
        3 => 1453,
        4 => 1709,
        5 => 1451,
        6 => 2773,
        7 => 1717,
        8 => 1387,
        9 => 2477,
        10 => 2733,
        11 => 661,
        12 => 1193,
        13 => 1257,
        14 => 1365,
        15 => 129,
        _ => 1,
    }
}

/// La note `m` (demi-tons, flottante) calee sur le degre le plus proche de la
/// gamme `sc` de tonique `root` ; a egalite, le plus bas.
pub(crate) fn snap(m: f64, sc: usize, root: usize) -> f64 {
    let mask = scale_mask(sc);
    let rt = root as f64;
    let r = m - rt;
    let oc = (r / 12.0).floor();
    let d = r - oc * 12.0;
    let (mut best, mut bd) = (0.0, 100.0);
    for k in 0..13u32 {
        if (mask >> (k % 12)) & 1 == 1 {
            let dd = (d - k as f64).abs();
            if dd < bd - 0.000001 {
                bd = dd;
                best = k as f64;
            }
        }
    }
    rt + oc * 12.0 + best
}

// ---------------------------------------------------------------------------
// Le demi-bande (le Sound Gen, `HB`) : 47 prises, fenetre de Kaiser (beta 8),
// plat a 0,2 fs, -90 dB au-dela de 0,35 fs. Les prises paires sont nulles
// sauf le centre. Il sert deux fois : decimer un sample en niveaux d'octave,
// et ramener le surechantillonnage x2 (« Anti-Alias High ») au taux de base.

pub(crate) const HB_CENTER: f64 = 0.49999539684182204;
pub(crate) const HB: [f64; 12] = [
    0.31606293622138276,
    -0.09953458362943692,
    0.053239599217923476,
    -0.03190621204482747,
    0.01951168258705124,
    -0.011685384108269971,
    0.006670847582056133,
    -0.003539467846943864,
    0.0016906510319408038,
    -0.0006900036008054104,
    0.00021460425686417527,
    -3.236808784602273e-5,
];

/// Le retard du decimateur, en echantillons du taux de base.
#[cfg(test)]
pub(crate) const DECIM_DELAY: usize = 11;
const DECIM_LEN: usize = 64;

/// Le decimateur x2 d'une voix (deux canaux) : recoit deux echantillons au
/// double taux, rend un echantillon au taux de base, retarde de
/// [`DECIM_DELAY`].
#[derive(Clone, Copy, Debug)]
pub(crate) struct Decimator {
    buf: [[f32; DECIM_LEN]; 2],
    pos: usize,
}

impl Default for Decimator {
    fn default() -> Decimator {
        Decimator {
            buf: [[0.0; DECIM_LEN]; 2],
            pos: 0,
        }
    }
}

impl Decimator {
    pub fn clear(&mut self) {
        *self = Decimator::default();
    }

    /// Pousse (x0, x1) gauche puis droite ; rend l'echantillon centre 22
    /// pas doubles plus tot.
    #[inline]
    pub fn push(&mut self, l: [f64; 2], r: [f64; 2]) -> (f64, f64) {
        let m = DECIM_LEN - 1;
        for (ch, x) in [l, r].iter().enumerate() {
            self.buf[ch][self.pos & m] = x[0] as f32;
            self.buf[ch][(self.pos + 1) & m] = x[1] as f32;
        }
        let newest = self.pos + 1;
        self.pos = (self.pos + 2) & m;
        // Le centre : 22 pas avant le premier des deux derniers.
        let c = newest + DECIM_LEN - 23;
        let out = |b: &[f32; DECIM_LEN]| {
            let mut y = HB_CENTER * b[c & m] as f64;
            for (j, h) in HB.iter().enumerate() {
                let k = 2 * j + 1;
                y += h * (b[(c + DECIM_LEN - k) & m] as f64 + b[(c + k) & m] as f64);
            }
            y
        };
        (out(&self.buf[0]), out(&self.buf[1]))
    }
}

// ---------------------------------------------------------------------------
// Le lissage des reglages : trois poles en cascade, critiques (ni
// depassement, ni angle), 2,2 ms chacun. Une valeur qui ne bouge pas est
// RECOPIEE, pas filtree. (La v0.3 en avait deux de 1,5 ms : la valeur partait
// en angle, et un grand saut d'index de FM, de saturation ou de balance y
// claquait. Le troisieme pole arrondit le depart ; l'angle, d'un tick au
// suivant, est dix fois plus petit, le geste arrive 4 ms plus tard.)

pub(crate) const TICK: usize = 32;
const ZTAU: f64 = 0.0022;

/// Le coefficient d'un pole pour 1..=32 echantillons (index = longueur).
pub(crate) fn smooth_k(sr: f64) -> [f64; TICK + 1] {
    std::array::from_fn(|n| 1.0 - (-(n as f64) / (ZTAU * sr)).exp())
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Smooth {
    pub target: f64,
    z1: f64,
    z2: f64,
    /// La valeur lissee (fin du dernier tick).
    pub z: f64,
    pub moving: bool,
}

impl Smooth {
    pub fn at(v: f64) -> Smooth {
        Smooth {
            target: v,
            z1: v,
            z2: v,
            z: v,
            moving: false,
        }
    }

    pub fn set(&mut self, v: f64) {
        if v != self.target {
            self.target = v;
            self.moving = true;
        }
    }

    /// Pose la valeur sans lisser.
    pub fn snap(&mut self, v: f64) {
        *self = Smooth::at(v);
    }

    /// Avance d'un tick (coefficient `k` de sa longueur).
    #[inline]
    pub fn tick(&mut self, k: f64) {
        if !self.moving {
            return;
        }
        self.z1 += (self.target - self.z1) * k;
        self.z2 += (self.z1 - self.z2) * k;
        self.z += (self.z2 - self.z) * k;
        let eps = 1e-9 * (1.0 + self.target.abs());
        let at = |z: f64| (z - self.target).abs() < eps;
        if at(self.z) && at(self.z2) && at(self.z1) {
            self.z1 = self.target;
            self.z2 = self.target;
            self.z = self.target;
            self.moving = false;
        }
    }
}

// ---------------------------------------------------------------------------
// Le coefficient du filtre : g = tan(pi fc / sr) en table de 1025 points sur
// 20 Hz..20 kHz (le Sound Gen, `ftab`), lue avec interpolation (le Sound Gen
// tronquait), bornee a 0,45 sr. La coupure se module en OCTAVES : une
// addition par echantillon au lieu d'une tangente.

pub(crate) const CUT_OCT: f64 = 9.965784284662087;
const GTAB_N: usize = 1024;

#[derive(Clone, Debug)]
pub(crate) struct GTable {
    g: Vec<f64>,
}

impl GTable {
    pub fn new(sr: f64) -> GTable {
        let g = (0..=GTAB_N)
            .map(|i| {
                let fc = (20.0 * (i as f64 / GTAB_N as f64 * CUT_OCT).exp2()).min(sr * 0.45);
                (std::f64::consts::PI * fc / sr).tan()
            })
            .collect();
        GTable { g }
    }

    /// g a `oct` octaves au-dessus de 20 Hz (borne a 0..CUT_OCT).
    #[inline]
    pub fn at(&self, oct: f64) -> f64 {
        let x = (oct / CUT_OCT).clamp(0.0, 1.0) * GTAB_N as f64;
        let i = (x as usize).min(GTAB_N - 1);
        let t = x - i as f64;
        let a = self.g[i];
        a + (self.g[i + 1] - a) * t
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tables_say_what_the_maths_say() {
        let t = tables();
        for i in 0..200 {
            let ph = i as f64 / 200.0;
            assert!((t.sin(ph) - (std::f64::consts::TAU * ph).sin()).abs() < 1e-5);
            assert!((t.hann(ph) - (std::f64::consts::PI * ph).sin().powi(2)).abs() < 1e-5);
            for w in [0.0, 0.3, 0.77, 1.0] {
                let want = ph.powf(1.0 + 3.0 * w);
                assert!((t.warp(ph, w) - want).abs() < 2e-3, "{ph} {w}");
            }
        }
        for xi in -60..=60 {
            let x = xi as f64 * 0.1;
            assert!((tanh(x) - x.tanh()).abs() < 2e-4, "{x}");
        }
        assert_eq!(drive_by(0.8, 0.0, 0.0), 0.8);
        let g = GTable::new(48000.0);
        for oct in [0.0, 1.3, 5.5, 8.0] {
            let fc = 20.0 * f64::exp2(oct);
            let want = (std::f64::consts::PI * fc / 48000.0).tan();
            assert!((g.at(oct) - want).abs() / want < 1e-3, "{oct}");
        }
        // 20 kHz en haut (sous 0,45 sr a 48 kHz) ; borne a 0,45 sr a 32 kHz.
        let top = (std::f64::consts::PI * 20000.0 / 48000.0).tan();
        assert!((g.at(CUT_OCT) - top).abs() < 1e-9);
        let low = GTable::new(32000.0);
        let cap = (std::f64::consts::PI * 0.45).tan();
        assert!((low.at(CUT_OCT) - cap).abs() < 1e-9);
    }

    /// Drive mord sans baisser le volume : d'un bout a l'autre du bouton,
    /// l'energie d'un sinus ou d'une dent de scie ne baisse pas de plus de 3 dB (la loi
    /// d'avant en perdait 14).
    #[test]
    fn drive_keeps_the_loudness() {
        let rms = |f: &dyn Fn(f64) -> f64, saw: bool, a: f64, d: f64| {
            let s: f64 = (0..4800)
                .map(|i| {
                    let ph = i as f64 / 480.0 % 1.0;
                    let x = match saw {
                        true => 2.0 * ph - 1.0,
                        false => (std::f64::consts::TAU * ph).sin(),
                    };
                    f(drive_by(a * x, d, drive_open(d))).powi(2)
                })
                .sum();
            10.0 * (s / 4800.0).log10()
        };
        for saw in [false, true] {
            for a in [0.35, 0.6, 1.0] {
                let clean = rms(&|x| x, saw, a, 0.0);
                for k in 1..=20 {
                    let d = k as f64 / 20.0;
                    let db = rms(&|x| x, saw, a, d) - clean;
                    assert!(db > -3.0 && db < 7.0, "{saw} {a} {d} : {db:.1} dB");
                }
            }
        }
        // Le premier cran ne saute pas.
        assert!((drive_by(0.8, 0.002, drive_open(0.002)) - 0.8).abs() < 0.02);
    }

    #[test]
    fn exp2_fast_is_within_a_millionth_of_a_cent() {
        assert_eq!(exp2_fast(0.0), 1.0);
        let mut worst: f64 = 0.0;
        for i in -40000..=40000 {
            let x = i as f64 * 0.00025;
            let r = exp2_fast(x) / x.exp2();
            worst = worst.max((r.log2() * 1200.0).abs());
        }
        assert!(worst < 1e-6, "{worst} cent");
    }

    #[test]
    fn the_scales_snap_like_the_sound_gen() {
        // Majeur de do : mi reste mi, fa# tombe sur fa (egalite : le plus bas).
        assert_eq!(snap(64.0, 2, 0), 64.0);
        assert_eq!(snap(66.0, 2, 0), 65.0);
        assert_eq!(snap(65.4, 2, 0), 65.0);
        assert_eq!(snap(66.4, 2, 0), 67.0);
        // Sous la tonique, l'octave du dessous ; si (11) monte au do d'au-dessus.
        assert_eq!(snap(59.0, 2, 0), 59.0);
        assert_eq!(snap(71.6, 2, 0), 72.0);
        // Quintes de re : re, la ; mi tombe sur re.
        assert_eq!(snap(64.0, 15, 2), 62.0);
        assert_eq!(snap(68.0, 15, 2), 69.0);
        // Octaves : tout tombe sur la tonique la plus proche.
        assert_eq!(snap(65.0, 16, 0), 60.0);
        assert_eq!(snap(67.0, 16, 0), 72.0);
        // Chromatique : l'entier le plus proche.
        assert_eq!(snap(61.4, 1, 0), 61.0);
        // Chaque masque a sa tonique, et le nombre de degres du Sound Gen.
        let degrees = [12, 12, 7, 7, 7, 7, 7, 7, 7, 7, 7, 5, 5, 6, 6, 2, 1];
        for (sc, n) in degrees.iter().enumerate() {
            assert_eq!(scale_mask(sc) & 1, 1, "{sc}");
            assert_eq!(scale_mask(sc).count_ones(), *n, "{sc}");
        }
    }

    #[test]
    fn the_decimator_passes_the_band_and_stops_the_fold() {
        // Un sinus a 0,1 fs (du taux de base) passe ; un a 0,85 fs (au double
        // taux : 0,425 du double) s'eteint.
        let level = |f: f64| {
            let mut d = Decimator::default();
            let mut e = 0.0;
            for n in 0..4000 {
                let x0 = (std::f64::consts::TAU * f * n as f64).sin();
                let x1 = (std::f64::consts::TAU * f * (n as f64 + 0.5)).sin();
                let (y, _) = d.push([x0, x1], [x0, x1]);
                if n > 100 {
                    e += y * y;
                }
            }
            (e / 3899.0).sqrt()
        };
        assert!((level(0.1) - 0.5f64.sqrt()).abs() < 1e-3, "{}", level(0.1));
        assert!(level(0.85) < 1e-3, "{}", level(0.85));
        // Le retard : une impulsion ressort au centre, DECIM_DELAY plus tard.
        let mut d = Decimator::default();
        let mut peak = (0, 0.0);
        for n in 0..40 {
            let x = if n == 3 { 1.0 } else { 0.0 };
            let (y, _) = d.push([x, 0.0], [x, 0.0]);
            if y > peak.1 {
                peak = (n, y);
            }
        }
        assert_eq!(peak.0, 3 + DECIM_DELAY);
    }

    #[test]
    fn a_smoothed_value_moves_without_steps_then_rests_on_its_target() {
        let k = smooth_k(48000.0);
        let mut s = Smooth::at(0.0);
        s.set(1.0);
        let mut prev = 0.0;
        let mut max_step: f64 = 0.0;
        for _ in 0..400 {
            s.tick(k[TICK]);
            max_step = max_step.max(s.z - prev);
            assert!(s.z >= prev && s.z <= 1.0);
            prev = s.z;
        }
        assert!(!s.moving && s.z == 1.0);
        // Trois poles : le premier tick ne fait qu'un petit pas.
        assert!(max_step < 0.3, "{max_step}");
        let mut r = Rng::new(7);
        let mean: f64 = (0..10000).map(|_| r.bi()).sum::<f64>() / 10000.0;
        assert!(mean.abs() < 0.03);
        assert_ne!(Rng::new(1).next(), Rng::new(2).next());
    }
}
