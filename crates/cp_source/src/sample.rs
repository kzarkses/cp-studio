//! Un son charge : la lecture des WAV, et la lecture du son lui-meme a toute
//! hauteur sans repliement (le lecteur du Sound Gen, porte) : quatre niveaux
//! decimes d'une octave chacun, batis au chargement par le demi-bande (sur le
//! fil principal, jamais dans le fil audio), lus en Hermite a quatre points,
//! en fondu d'un niveau a l'autre.

use crate::dsp::{HB, HB_CENTER};

/// Les niveaux decimes (le Sound Gen, `SMP_NL`).
pub(crate) const SAMPLE_LEVELS: usize = 4;

/// Un son charge (mono ou stereo, entrelace), a sa frequence.
#[derive(Clone, Debug, Default)]
pub struct Sample {
    pub data: Vec<f32>,
    pub channels: usize,
    pub rate: f64,
    /// Les niveaux decimes 1..=4, chacun entrelace sur `min(channels, 2)`
    /// canaux ([`Sample::build_mips`]). Vide : le lecteur s'en tient au son
    /// tel quel.
    pub mips: Vec<Vec<f32>>,
}

impl Sample {
    /// Un son et ses niveaux (a appeler hors du fil audio).
    pub fn new(data: Vec<f32>, channels: usize, rate: f64) -> Sample {
        let mut s = Sample {
            data,
            channels,
            rate,
            mips: Vec::new(),
        };
        s.build_mips();
        s
    }

    /// Lit un WAV (PCM 8/16/24/32 bits, flottant 32/64 bits, format
    /// etendu compris), niveaux compris. `None` si ce n'en est pas un.
    pub fn from_wav(b: &[u8]) -> Option<Sample> {
        let u16_at = |i: usize| Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?));
        let u32_at = |i: usize| Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?));
        if b.get(0..4)? != b"RIFF" || b.get(8..12)? != b"WAVE" {
            return None;
        }
        let (mut fmt, mut channels, mut rate, mut bits) = (0u16, 0usize, 0u32, 0u16);
        let mut data: Option<&[u8]> = None;
        let mut i = 12;
        while i + 8 <= b.len() {
            let id = &b[i..i + 4];
            let len = u32_at(i + 4)? as usize;
            let body = i + 8;
            let end = (body + len).min(b.len());
            if id == b"fmt " {
                fmt = u16_at(body)?;
                channels = u16_at(body + 2)? as usize;
                rate = u32_at(body + 4)?;
                bits = u16_at(body + 14)?;
                if fmt == 0xFFFE {
                    // WAVE_FORMAT_EXTENSIBLE : le vrai format est au debut du
                    // sous-format.
                    fmt = u16_at(body + 24)?;
                }
            } else if id == b"data" {
                data = Some(&b[body..end]);
            }
            i = body + len + (len & 1);
        }
        let data = data?;
        if channels == 0 || rate == 0 {
            return None;
        }
        let out: Vec<f32> = match (fmt, bits) {
            (1, 8) => data.iter().map(|&x| (x as f32 - 128.0) / 128.0).collect(),
            (1, 16) => data
                .chunks_exact(2)
                .map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0)
                .collect(),
            (1, 24) => data
                .chunks_exact(3)
                .map(|c| (i32::from_le_bytes([0, c[0], c[1], c[2]]) >> 8) as f32 / 8_388_608.0)
                .collect(),
            (1, 32) => data
                .chunks_exact(4)
                .map(|c| i32::from_le_bytes([c[0], c[1], c[2], c[3]]) as f32 / 2_147_483_648.0)
                .collect(),
            (3, 32) => data
                .chunks_exact(4)
                .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                .collect(),
            (3, 64) => data
                .chunks_exact(8)
                .map(|c| f64::from_le_bytes(c.try_into().unwrap_or([0; 8])) as f32)
                .collect(),
            _ => return None,
        };
        let whole = out.len() / channels * channels;
        let mut out = out;
        out.truncate(whole);
        Some(Sample::new(out, channels, rate as f64))
    }

    pub fn frames(&self) -> usize {
        self.data.len().checked_div(self.channels).unwrap_or(0)
    }

    /// Les canaux des niveaux decimes (deux au plus).
    fn mch(&self) -> usize {
        self.channels.clamp(1, 2)
    }

    /// Batit les quatre niveaux decimes (le Sound Gen, `smp_mipc`) : la trame
    /// m du niveau L est la trame m x 2^L du son, sans dephasage.
    pub fn build_mips(&mut self) {
        self.mips.clear();
        let n0 = self.frames();
        if n0 < 4 {
            return;
        }
        let mch = self.mch();
        for lv in 1..=SAMPLE_LEVELS {
            let (src, sn, st): (&[f32], usize, usize) = if lv == 1 {
                (&self.data, n0, self.channels)
            } else {
                let s = &self.mips[lv - 2];
                (s, s.len() / mch, mch)
            };
            let dn = sn.div_ceil(2);
            let mut dst = vec![0f32; dn * mch];
            for m in 0..dn {
                for c in 0..mch {
                    dst[m * mch + c] = dec(src, sn, st, c, m) as f32;
                }
            }
            self.mips.push(dst);
        }
    }

    /// Le niveau d'un pas de `rt` trames par echantillon (le Sound Gen,
    /// `smp_lvl`) : le niveau lv et la part du niveau du dessus. Le niveau du
    /// dessous ne sert que jusqu'a 1,1 trame par echantillon (son repli reste
    /// au-dessus de 21 kHz), en fondu jusqu'a 1,4.
    pub(crate) fn level_for(&self, rt: f64) -> (usize, f64) {
        let rt = rt.abs();
        if rt <= 1.1 || self.mips.is_empty() {
            return (0, 0.0);
        }
        let l = rt.log2();
        let lv = l.floor() as usize;
        if lv >= SAMPLE_LEVELS {
            return (SAMPLE_LEVELS, 0.0);
        }
        let rp = rt / (1u32 << lv) as f64;
        let lf = ((rp - 1.1) * (1.0 / 0.3)).max(0.0);
        if lf >= 1.0 { (lv + 1, 0.0) } else { (lv, lf) }
    }

    /// Le canal `c` (0 gauche, 1 droite ; un son mono sert les deux) a la
    /// position `x` (trames du son), au niveau `lv` en fondu `lf` vers le
    /// suivant.
    #[inline]
    pub(crate) fn val(&self, c: usize, x: f64, lv: usize, lf: f64) -> f64 {
        let a = self.level_val(c, x, lv);
        if lf > 0.0 {
            a + (self.level_val(c, x, lv + 1) - a) * lf
        } else {
            a
        }
    }

    #[inline]
    fn level_val(&self, c: usize, x: f64, lv: usize) -> f64 {
        if lv == 0 || self.mips.len() < lv {
            let ch = self.channels.max(1);
            h4(&self.data, self.data.len() / ch, ch, c.min(ch - 1), x)
        } else {
            let mch = self.mch();
            let m = &self.mips[lv - 1];
            h4(
                m,
                m.len() / mch,
                mch,
                c.min(mch - 1),
                x / (1u32 << lv) as f64,
            )
        }
    }
}

/// Une trame decimee : le demi-bande centre sur la trame 2m de la source (`n`
/// trames, pas `st`), bords repetes.
fn dec(src: &[f32], n: usize, st: usize, c: usize, m: usize) -> f64 {
    let i = 2 * m;
    let at = |k: isize| {
        let k = k.clamp(0, n as isize - 1) as usize;
        src[k * st + c] as f64
    };
    let mut y = HB_CENTER * at(i as isize);
    for (j, h) in HB.iter().enumerate() {
        let k = (2 * j + 1) as isize;
        y += h * (at(i as isize - k) + at(i as isize + k));
    }
    y
}

/// Hermite a quatre points (Catmull-Rom) sur le canal `c` (`n` trames, pas
/// `st`) a la position `x` ; les bords repetent la premiere et la derniere
/// trame (le Sound Gen, `smp_h4`).
#[inline]
fn h4(b: &[f32], n: usize, st: usize, c: usize, x: f64) -> f64 {
    if n == 0 {
        return 0.0;
    }
    let fl = x.floor();
    let f = x - fl;
    let i = fl as isize;
    let last = n as isize - 1;
    let at = |k: isize| b[k.clamp(0, last) as usize * st + c] as f64;
    let (y0, y1, y2, y3) = (at(i - 1), at(i), at(i + 1), at(i + 2));
    ((((y3 - y0) * 0.5 + (y1 - y2) * 1.5) * f + (y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3)) * f
        + (y2 - y0) * 0.5)
        * f
        + y1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wav_is_read_whatever_its_format() {
        let wav = |fmt: u16, bits: u16, ch: u16, body: &[u8]| {
            let mut b = Vec::new();
            b.extend(b"RIFF");
            b.extend(((36 + body.len()) as u32).to_le_bytes());
            b.extend(b"WAVEfmt ");
            b.extend(16u32.to_le_bytes());
            b.extend(fmt.to_le_bytes());
            b.extend(ch.to_le_bytes());
            b.extend(44100u32.to_le_bytes());
            b.extend((44100 * (bits / 8) as u32 * ch as u32).to_le_bytes());
            b.extend(((bits / 8) * ch).to_le_bytes());
            b.extend(bits.to_le_bytes());
            b.extend(b"data");
            b.extend((body.len() as u32).to_le_bytes());
            b.extend(body);
            b
        };
        let s = Sample::from_wav(&wav(1, 16, 2, &[0, 0x40, 0, 0xC0])).unwrap();
        assert_eq!((s.channels, s.frames(), s.rate), (2, 1, 44100.0));
        assert_eq!(s.data, vec![0.5, -0.5]);
        let s = Sample::from_wav(&wav(1, 24, 1, &[0, 0, 0x40])).unwrap();
        assert_eq!(s.data, vec![0.5]);
        let s = Sample::from_wav(&wav(3, 32, 1, &0.25f32.to_le_bytes())).unwrap();
        assert_eq!(s.data, vec![0.25]);
        assert!(Sample::from_wav(b"RIFF....WAVEjunk").is_none());
        assert!(Sample::from_wav(b"not a wav").is_none());
    }

    #[test]
    fn the_levels_halve_and_the_reader_interpolates() {
        let sr = 48000.0;
        // Un sinus a 1 kHz, stereo (la droite en opposition).
        let data: Vec<f32> = (0..4800)
            .flat_map(|i| {
                let v = (std::f64::consts::TAU * 1000.0 * i as f64 / sr).sin() as f32;
                [v, -v]
            })
            .collect();
        let s = Sample::new(data, 2, sr);
        assert_eq!(s.mips.len(), SAMPLE_LEVELS);
        assert_eq!(s.mips[0].len(), 2400 * 2);
        assert_eq!(s.mips[3].len(), 300 * 2);
        // Au niveau 0 : Hermite retrouve le sinus entre deux trames.
        let x = 1000.37;
        let want = (std::f64::consts::TAU * 1000.0 * x / sr).sin();
        assert!((s.val(0, x, 0, 0.0) - want).abs() < 1e-3);
        assert!((s.val(1, x, 0, 0.0) + want).abs() < 1e-3);
        // Au niveau 2 (une trame sur quatre), la meme valeur, a la meme place.
        assert!(
            (s.val(0, x, 2, 0.0) - want).abs() < 2e-2,
            "{}",
            s.val(0, x, 2, 0.0)
        );
        // Les niveaux : 1,1 trame par echantillon reste au niveau 0, puis le
        // fondu, puis le niveau du dessus.
        assert_eq!(s.level_for(1.05), (0, 0.0));
        let (lv, lf) = s.level_for(1.25);
        assert_eq!(lv, 0);
        assert!((lf - 0.5).abs() < 1e-9);
        assert_eq!(s.level_for(1.5), (1, 0.0));
        // 3 trames par echantillon : le niveau 1 en lirait 1,5 (repli), le 2
        // en lit 0,75.
        assert_eq!(s.level_for(-3.0), (2, 0.0));
        assert_eq!(s.level_for(100.0), (SAMPLE_LEVELS, 0.0));
        // Un son mono sert les deux canaux.
        let m = Sample::new(vec![0.0, 1.0, 0.0, -1.0, 0.0, 1.0], 1, sr);
        assert_eq!(m.val(1, 1.0, 0, 0.0), 1.0);
        assert_eq!(m.val(0, 1.0, 0, 0.0), 1.0);
    }
}
