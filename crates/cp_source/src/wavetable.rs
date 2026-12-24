//! La table d'ondes : huit images, du sinus au plus riche, et leurs NIVEAUX
//! sans repliement (v0.3). Chaque image est decomposee une fois (une FFT
//! maison : aucun crate exterieur) puis recomposee onze fois, avec 1, 2, 4
//! ... 1024 harmoniques. Une note lit le niveau le plus riche qui ne replie
//! rien a sa hauteur, en fondu avec le voisin : un glide ne fait pas de
//! marche de timbre. Les niveaux ne dependent pas de la frequence
//! d'echantillonnage : ils se batissent une fois pour toutes les instances.

use std::sync::OnceLock;

use crate::{WT_FRAMES, WT_LEN};

/// La table d'ondes : huit images, du sinus au plus riche.
#[derive(Clone, Debug)]
pub struct Wavetable {
    pub frames: Vec<[f32; WT_LEN]>,
}

impl Wavetable {
    /// Sinus, triangle, scie douce, scie, carre, impulsion, voyelle,
    /// cloche : chaque image normalisee, sans composante continue.
    pub fn builtin() -> Wavetable {
        let mut frames = Vec::with_capacity(WT_FRAMES);
        for f in 0..WT_FRAMES {
            let mut w = [0f32; WT_LEN];
            for (i, s) in w.iter_mut().enumerate() {
                let ph = i as f64 / WT_LEN as f64;
                let tau = std::f64::consts::TAU;
                // Des harmoniques additionnes : pas de repliement aux aigus.
                let v: f64 = match f {
                    0 => (tau * ph).sin(),
                    1 => (0..12)
                        .map(|k| {
                            let n = (2 * k + 1) as f64;
                            let sg = if k % 2 == 0 { 1.0 } else { -1.0 };
                            sg * (tau * n * ph).sin() / (n * n)
                        })
                        .sum(),
                    2 => (1..8).map(|n| (tau * n as f64 * ph).sin() / n as f64).sum(),
                    3 => (1..40)
                        .map(|n| (tau * n as f64 * ph).sin() / n as f64)
                        .sum(),
                    4 => (0..20)
                        .map(|k| {
                            let n = (2 * k + 1) as f64;
                            (tau * n * ph).sin() / n
                        })
                        .sum(),
                    5 => (1..32)
                        .map(|n| {
                            (tau * n as f64 * ph).sin()
                                * (n as f64 * 0.25 * std::f64::consts::PI).sin()
                                / n as f64
                        })
                        .sum(),
                    6 => [
                        (1.0, 1.0),
                        (3.0, 0.6),
                        (7.0, 0.45),
                        (11.0, 0.25),
                        (16.0, 0.1),
                    ]
                    .iter()
                    .map(|(n, a)| a * (tau * n * ph).sin())
                    .sum(),
                    _ => [(1.0, 1.0), (2.76, 0.5), (5.4, 0.3), (8.93, 0.2)]
                        .iter()
                        .map(|(n, a)| a * (tau * (n * ph).fract() * n.round()).sin())
                        .sum(),
                };
                *s = v as f32;
            }
            let mean = w.iter().sum::<f32>() / WT_LEN as f32;
            let peak = w
                .iter()
                .map(|x| (x - mean).abs())
                .fold(0f32, f32::max)
                .max(1e-6);
            for s in w.iter_mut() {
                *s = (*s - mean) / peak;
            }
            frames.push(w);
        }
        Wavetable { frames }
    }

    /// La table a la phase `ph` (0..1), position `pos` (0..1) entre ses
    /// images (l'image brute, sans niveaux : le dessin de la WorkStation).
    pub fn at(&self, ph: f64, pos: f64) -> f32 {
        let fp = pos.clamp(0.0, 1.0) * (self.frames.len() - 1) as f64;
        let f0 = fp.floor() as usize;
        let f1 = (f0 + 1).min(self.frames.len() - 1);
        let ft = (fp - f0 as f64) as f32;
        let x = ph.rem_euclid(1.0) * WT_LEN as f64;
        let i = x.floor() as usize % WT_LEN;
        let j = (i + 1) % WT_LEN;
        let t = (x - x.floor()) as f32;
        let a = self.frames[f0][i] + (self.frames[f0][j] - self.frames[f0][i]) * t;
        let b = self.frames[f1][i] + (self.frames[f1][j] - self.frames[f1][i]) * t;
        a + (b - a) * ft
    }
}

/// Les niveaux : 2^h harmoniques, h = 0..=10 (10 : l'image entiere).
pub(crate) const WT_LEVELS: usize = 11;
const ROW: usize = WT_LEN + 1;
use crate::dsp::WARP_ROWS;

/// Les images de la table d'ondes en niveaux sans repliement.
pub(crate) struct WtMips {
    /// `[image][niveau][WT_LEN + 1]` (un point de garde pour l'interpolation).
    data: Vec<f32>,
    /// `[image][niveau][WARP_ROWS]` : la moyenne de l'image lue par une phase
    /// gauchie. WARP serre la lecture d'un cote de l'onde : le son montait
    /// d'autant (0,39 sur un accord tenu), la place etait perdue et chaque
    /// depart de note faisait un « poc ».
    means: Vec<f32>,
}

/// Les niveaux de la table integree, batis au premier appel (hors du fil
/// audio : `Engine::new`).
pub(crate) fn mips() -> &'static WtMips {
    static M: OnceLock<WtMips> = OnceLock::new();
    M.get_or_init(|| WtMips::build(&Wavetable::builtin()))
}

impl WtMips {
    fn build(t: &Wavetable) -> WtMips {
        let n = WT_LEN;
        let mut data = vec![0f32; t.frames.len() * WT_LEVELS * ROW];
        for (f, frame) in t.frames.iter().enumerate() {
            let mut re: Vec<f64> = frame.iter().map(|&x| x as f64).collect();
            let mut im = vec![0.0; n];
            fft(&mut re, &mut im, false);
            for h in 0..WT_LEVELS {
                let keep = 1usize << h;
                let mut r2 = vec![0.0; n];
                let mut i2 = vec![0.0; n];
                for k in 1..n {
                    if k.min(n - k) <= keep {
                        r2[k] = re[k];
                        i2[k] = im[k];
                    }
                }
                fft(&mut r2, &mut i2, true);
                let base = (f * WT_LEVELS + h) * ROW;
                for i in 0..n {
                    data[base + i] = r2[i] as f32;
                }
                data[base + n] = r2[0] as f32;
            }
        }
        let mut m = WtMips {
            data,
            means: Vec::new(),
        };
        let tabs = crate::dsp::tables();
        let bent: Vec<Vec<f64>> = (0..WARP_ROWS)
            .map(|k| {
                let w = k as f64 / (WARP_ROWS - 1) as f64;
                (0..n)
                    .map(|i| tabs.warp((i as f64 + 0.5) / n as f64, w))
                    .collect()
            })
            .collect();
        for f in 0..t.frames.len() {
            for h in 0..WT_LEVELS {
                for row in &bent {
                    let sum: f64 = row.iter().map(|&q| m.read(f, h, q)).sum();
                    m.means.push((sum / n as f64) as f32);
                }
            }
        }
        m
    }

    /// La moyenne de l'image `f` au niveau `h`, lue par une phase gauchie de
    /// `w` (0..1) : ce qu'il faut lui oter pour qu'elle reste centree.
    #[inline]
    pub fn mean(&self, f: usize, h: usize, w: f64) -> f64 {
        let r = w.clamp(0.0, 1.0) * (WARP_ROWS - 1) as f64;
        let ri = (r as usize).min(WARP_ROWS - 2);
        let b = (f * WT_LEVELS + h) * WARP_ROWS + ri;
        let a = self.means[b] as f64;
        a + (self.means[b + 1] as f64 - a) * (r - ri as f64)
    }

    /// L'image `f` au niveau `h`, a la phase `ph` (0..1), interpolee.
    #[inline]
    pub fn read(&self, f: usize, h: usize, ph: f64) -> f64 {
        let x = ph * WT_LEN as f64;
        let i = (x as usize).min(WT_LEN - 1);
        let t = x - i as f64;
        let b = (f * WT_LEVELS + h) * ROW + i;
        let a = self.data[b] as f64;
        a + (self.data[b + 1] as f64 - a) * t
    }
}

/// Le niveau d'une note : `lambda` = log2 du nombre d'harmoniques permis.
/// Rend (niveau sombre, niveau clair, part du clair). Le clair n'entre qu'en
/// fondu : quand il devient permis il pese zero, et il pese tout quand il
/// redevient le sombre de l'octave suivante (aucune marche de timbre).
#[inline]
pub(crate) fn level_of(lambda: f64) -> (usize, usize, f64) {
    let top = (WT_LEVELS - 1) as f64;
    if lambda >= top {
        return (WT_LEVELS - 1, WT_LEVELS - 1, 0.0);
    }
    if lambda < 1.0 {
        return (0, 0, 0.0);
    }
    let n = lambda.floor();
    (n as usize - 1, n as usize, lambda - n)
}

/// La FFT radix 2 en place (n puissance de deux) ; l'inverse divise par n.
pub(crate) fn fft(re: &mut [f64], im: &mut [f64], inverse: bool) {
    let n = re.len();
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let sign = if inverse { 1.0 } else { -1.0 };
    let mut len = 2;
    while len <= n {
        let half = len / 2;
        for k in 0..half {
            let a = sign * std::f64::consts::TAU * k as f64 / len as f64;
            let (wr, wi) = (a.cos(), a.sin());
            let mut s = 0;
            while s < n {
                let (p, q) = (s + k, s + k + half);
                let xr = re[q] * wr - im[q] * wi;
                let xi = re[q] * wi + im[q] * wr;
                re[q] = re[p] - xr;
                im[q] = im[p] - xi;
                re[p] += xr;
                im[p] += xi;
                s += len;
            }
        }
        len <<= 1;
    }
    if inverse {
        let k = 1.0 / n as f64;
        for (r, i) in re.iter_mut().zip(im.iter_mut()) {
            *r *= k;
            *i *= k;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fft_round_trips_and_finds_a_harmonic() {
        let n = 64;
        let mut re: Vec<f64> = (0..n)
            .map(|i| (std::f64::consts::TAU * 5.0 * i as f64 / n as f64).sin())
            .collect();
        let orig = re.clone();
        let mut im = vec![0.0; n];
        fft(&mut re, &mut im, false);
        let mag = |k: usize| (re[k] * re[k] + im[k] * im[k]).sqrt();
        assert!((mag(5) - n as f64 / 2.0).abs() < 1e-9);
        assert!(mag(4) < 1e-9 && mag(6) < 1e-9);
        fft(&mut re, &mut im, true);
        for (a, b) in re.iter().zip(&orig) {
            assert!((a - b).abs() < 1e-12);
        }
    }

    /// WARP deplace la phase, jamais le centre de l'onde.
    #[test]
    fn a_warped_frame_stays_centred() {
        let m = mips();
        let tabs = crate::dsp::tables();
        for f in 0..crate::WT_FRAMES {
            for w in [0.1, 0.33, 0.5, 0.77, 1.0] {
                let n = 4096;
                let (mut raw, mut sum) = (0.0, 0.0);
                for i in 0..n {
                    let x = m.read(f, 6, tabs.warp((i as f64 + 0.5) / n as f64, w));
                    raw += x;
                    sum += x - m.mean(f, 6, w);
                }
                assert!(
                    (sum / n as f64).abs() < 0.004,
                    "image {f} warp {w} : {:.4} (sans la moyenne {:.3})",
                    sum / n as f64,
                    raw / n as f64
                );
            }
        }
    }

    #[test]
    fn each_level_keeps_only_its_harmonics() {
        let m = mips();
        let t = Wavetable::builtin();
        // Le niveau entier est l'image.
        for (f, frame) in t.frames.iter().enumerate() {
            for i in (0..WT_LEN).step_by(97) {
                let ph = i as f64 / WT_LEN as f64;
                assert!((m.read(f, WT_LEVELS - 1, ph) - frame[i] as f64).abs() < 1e-5);
            }
        }
        // La scie (image 3) au niveau 2 (4 harmoniques) : la cinquieme a
        // disparu, la quatrieme est la.
        let n = WT_LEN;
        let mut re: Vec<f64> = (0..n).map(|i| m.read(3, 2, i as f64 / n as f64)).collect();
        let mut im = vec![0.0; n];
        fft(&mut re, &mut im, false);
        let mag = |k: usize| (re[k] * re[k] + im[k] * im[k]).sqrt();
        assert!(mag(4) > 10.0, "{}", mag(4));
        assert!(mag(5) < 1e-3, "{}", mag(5));
        // Le sinus est un sinus a tous les niveaux.
        assert!((m.read(0, 0, 0.25) - 1.0).abs() < 1e-3);
        assert_eq!(level_of(20.0), (10, 10, 0.0));
        assert_eq!(level_of(0.5), (0, 0, 0.0));
        let (a, b, w) = level_of(4.25);
        assert_eq!((a, b), (3, 4));
        assert!((w - 0.25).abs() < 1e-12);
    }
}
