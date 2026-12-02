//! Le son de l'outil, celui de la maquette : une corde pincee
//! (Karplus-Strong), un passe-bas doux (3600 Hz), une petite salle stereo
//! (une reponse de bruit qui s'eteint, melee a 24 %). Le navigateur jouait
//! chaque note a 0,3 de crete fois sa velocite fois 0,85 : quatre notes ne
//! saturent pas.
//!
//! Chaque note se calcule une fois en deux sons : la corde filtree (mono) et
//! sa salle (stereo). Le moteur de CP Studio les joue comme deux clips ;
//! quand un accord s'arrete, la corde s'eteint vite et la salle continue un
//! peu, comme dans la maquette (la salle y etait apres le volume des notes).

/// Les notes preparees : de E2 (corde a vide grave) a E6.
pub const LOW: u8 = 40;
pub const HIGH: u8 = 88;
/// La duree d'une corde (s).
pub const SECONDS: f64 = 3.4;
/// Les sons sont ecrits a ce niveau (16 bits, pres de la crete) ; le jeu
/// divise d'autant.
pub const DRY_GAIN: f64 = 3.4;
pub const WET_GAIN: f64 = 68.0;
/// La version des sons (le nom des fichiers) : un son change, les fichiers
/// se refont.
pub const VERSION: u32 = 2;

/// La salle : 1,9 s de bruit qui s'eteint (constante 0,42 s), 12 ms de
/// silence d'abord.
const ROOM_S: f64 = 1.9;
const ROOM_TAU: f64 = 0.42;
const ROOM_PRE: f64 = 0.012;
const WET: f64 = 0.24;
const OUT: f64 = 0.85;
/// Le passe-bas : 3600 Hz, Q de 0,3 dB (le Q d'un passe-bas WebAudio est
/// en decibels).
const LP_HZ: f64 = 3600.0;
const LP_Q_DB: f64 = 0.3;

use crate::dsp::fft;

/// Un generateur de bruit (xorshift) : le meme bruit pour la meme graine.
struct Noise(u32);

impl Noise {
    fn next(&mut self) -> f64 {
        let s = &mut self.0;
        *s ^= *s << 13;
        *s ^= *s >> 17;
        *s ^= *s << 5;
        f64::from(*s) / f64::from(u32::MAX) * 2.0 - 1.0
    }
}

fn rate(sr: f64) -> f64 {
    if sr > 1000.0 { sr } else { 48000.0 }
}

/// Une corde pincee a la note MIDI `m`, a `sr` Hz : un bruit filtre (le
/// mediator), une boucle qui s'amortit (plus vite dans l'aigu), sans
/// continu, crete a 0,3, fondue sur 0,3 s a la fin.
pub fn pluck(m: u8, sr: f64) -> Vec<f64> {
    let sr = rate(sr);
    let f = 440.0 * 2f64.powf((f64::from(m) - 69.0) / 12.0);
    let len = (sr * SECONDS) as usize;
    let d = (sr / f - 0.5).max(2.0);
    let i0 = d.floor() as usize;
    let fr = d - i0 as f64;
    let t60 = (3.4 - (f64::from(m) - 40.0) * 0.05).max(1.3);
    let g = 10f64.powf(-3.0 / (t60 * f));
    let n = i0 + 1;
    let mut rnd = Noise(0x9E37_79B9u32 ^ u32::from(m).wrapping_mul(2_654_435_761));
    let mut ex = vec![0.0f64; n];
    let mut lp = 0.0;
    for v in ex.iter_mut() {
        lp += 0.5 * (rnd.next() - lp);
        *v = lp;
    }
    let pk = ((n as f64 * 0.14).round() as usize).max(1);
    let mut y = vec![0.0f64; len];
    let mut prev = 0.0;
    for k in 0..len {
        let x = if k < n {
            ex[k] - if k >= pk { ex[k - pk] } else { 0.0 }
        } else {
            0.0
        };
        let a = if k >= i0 { y[k - i0] } else { 0.0 };
        let b = if k > i0 { y[k - i0 - 1] } else { 0.0 };
        let dl = a * (1.0 - fr) + b * fr;
        y[k] = x + g * 0.5 * (dl + prev);
        prev = dl;
    }
    let (mut z, mut px, mut peak) = (0.0f64, 0.0f64, 0.0f64);
    for v in y.iter_mut() {
        let o = *v - px + 0.995 * z;
        px = *v;
        z = o;
        *v = o;
        peak = peak.max(o.abs());
    }
    let sc = if peak > 0.0 { 0.3 / peak } else { 0.0 };
    let fo = (sr * 0.3) as usize;
    for (k, v) in y.iter_mut().enumerate() {
        *v *= sc;
        if k + fo > len {
            *v *= (len - k) as f64 / fo as f64;
        }
    }
    y
}

/// Le passe-bas de la maquette (un biquad WebAudio : formules du livre de
/// recettes de R. Bristow-Johnson, le Q en decibels).
pub fn lowpass(x: &mut [f64], sr: f64) {
    let sr = rate(sr);
    let w0 = 2.0 * std::f64::consts::PI * LP_HZ / sr;
    let (sn, cs) = w0.sin_cos();
    let alpha = sn / (2.0 * 10f64.powf(LP_Q_DB / 20.0));
    let a0 = 1.0 + alpha;
    let b0 = (1.0 - cs) / 2.0 / a0;
    let b1 = (1.0 - cs) / a0;
    let b2 = b0;
    let a1 = -2.0 * cs / a0;
    let a2 = (1.0 - alpha) / a0;
    let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
    for v in x.iter_mut() {
        let x0 = *v;
        let y0 = b0 * x0 + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2;
        x2 = x1;
        x1 = x0;
        y2 = y1;
        y1 = y0;
        *v = y0;
    }
}

/// La reponse de la salle, gauche et droite, mise a l'echelle comme le
/// fait un `ConvolverNode` (normalize, la regle de la specification
/// WebAudio : l'inverse de sa puissance efficace, fois 0,00125, fois
/// 44100 / sr) a 48 kHz, la frequence de la maquette ; a une autre
/// frequence, la salle garde ce niveau (la regle WebAudio la rendait plus
/// faible a 96 kHz).
pub fn room_ir(sr: f64) -> [Vec<f64>; 2] {
    let sr = rate(sr);
    let n = (sr * ROOM_S) as usize;
    let mut rnd = Noise(0x2545_F491);
    let mut ch = [vec![0.0f64; n], vec![0.0f64; n]];
    for c in &mut ch {
        for (i, v) in c.iter_mut().enumerate() {
            let t = i as f64 / sr;
            let r = rnd.next();
            *v = if t < ROOM_PRE {
                0.0
            } else {
                r * (-t / ROOM_TAU).exp() * 0.6
            };
        }
    }
    let power: f64 = ch.iter().flatten().map(|v| v * v).sum::<f64>() / (2 * n) as f64;
    let power = power.sqrt().max(0.000_125);
    let scale = 1.0 / power * 0.001_25 * 44100.0 / 48000.0 * (48000.0 / sr).sqrt();
    for c in &mut ch {
        for v in c.iter_mut() {
            *v *= scale;
        }
    }
    ch
}

/// La salle prete a convoluer : le spectre de (gauche + i droite).
pub struct Room {
    n: usize,
    re: Vec<f64>,
    im: Vec<f64>,
    sr: f64,
}

impl Room {
    /// Pour des cordes de `SECONDS` a `sr` Hz.
    pub fn new(sr: f64) -> Room {
        let sr = rate(sr);
        let [l, r] = room_ir(sr);
        let len = (sr * SECONDS) as usize;
        let n = (len + l.len()).next_power_of_two();
        let mut re = vec![0.0; n];
        let mut im = vec![0.0; n];
        re[..l.len()].copy_from_slice(&l);
        im[..r.len()].copy_from_slice(&r);
        fft(&mut re, &mut im, false);
        Room { n, re, im, sr }
    }
}

/// Une note prete a jouer : la corde (mono) et sa salle (stereo,
/// entrelacee), a leur niveau de la maquette.
pub struct Voice {
    pub dry: Vec<f32>,
    pub wet: Vec<f32>,
}

/// La note `m` : la corde filtree (fois 0,85, le volume de sortie de la
/// maquette), et cette corde passee dans la salle (fois 0,24).
pub fn voice(m: u8, room: &Room) -> Voice {
    let mut d = pluck(m, room.sr);
    lowpass(&mut d, room.sr);
    for v in d.iter_mut() {
        *v *= OUT;
    }
    // Une seule convolution pour les deux cotes : la corde est reelle, la
    // salle vaut gauche + i droite, la sortie aussi.
    let n = room.n;
    let mut re = vec![0.0; n];
    let mut im = vec![0.0; n];
    re[..d.len()].copy_from_slice(&d);
    fft(&mut re, &mut im, false);
    for k in 0..n {
        let (a, b) = (re[k], im[k]);
        let (c, e) = (room.re[k], room.im[k]);
        re[k] = a * c - b * e;
        im[k] = a * e + b * c;
    }
    fft(&mut re, &mut im, true);
    let wl = (d.len() + (room.sr * ROOM_S) as usize - 1).min(n);
    let mut wet = Vec::with_capacity(wl * 2);
    for k in 0..wl {
        wet.push((re[k] * WET) as f32);
        wet.push((im[k] * WET) as f32);
    }
    Voice {
        dry: d.iter().map(|v| *v as f32).collect(),
        wet,
    }
}

/// Un WAV 16 bits, `nch` voies entrelacees, multiplie par `gain`.
pub fn wav16(samples: &[f32], nch: u16, sr: u32, gain: f64) -> Vec<u8> {
    let data = samples.len() as u32 * 2;
    let mut out = Vec::with_capacity(44 + data as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&nch.to_le_bytes());
    out.extend_from_slice(&sr.to_le_bytes());
    out.extend_from_slice(&(sr * 2 * u32::from(nch)).to_le_bytes());
    out.extend_from_slice(&(2 * nch).to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data.to_le_bytes());
    for s in samples {
        let v = ((f64::from(*s) * gain).clamp(-1.0, 1.0) * 32767.0).round() as i16;
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

/// Un WAV 16 bits (celui de `wav16`) relu : (voies, taux, echantillons
/// entre -1 et 1, entrelaces).
pub fn read_wav16(b: &[u8]) -> Option<(u16, u32, Vec<f32>)> {
    if b.len() < 12 || &b[..4] != b"RIFF" || &b[8..12] != b"WAVE" {
        return None;
    }
    let u16_at = |i: usize| Some(u16::from_le_bytes([*b.get(i)?, *b.get(i + 1)?]));
    let u32_at = |i: usize| {
        Some(u32::from_le_bytes([
            *b.get(i)?,
            *b.get(i + 1)?,
            *b.get(i + 2)?,
            *b.get(i + 3)?,
        ]))
    };
    let mut i = 12;
    let mut fmt: Option<(u16, u32, u16)> = None;
    while i + 8 <= b.len() {
        let id = &b[i..i + 4];
        let len = u32_at(i + 4)? as usize;
        let body = i + 8;
        if id == b"fmt " {
            fmt = Some((u16_at(body + 2)?, u32_at(body + 4)?, u16_at(body + 14)?));
        } else if id == b"data" {
            let (nch, sr, bits) = fmt?;
            if bits != 16 {
                return None;
            }
            let end = (body + len).min(b.len());
            let x = b[body..end]
                .chunks_exact(2)
                .map(|c| f32::from(i16::from_le_bytes([c[0], c[1]])) / 32767.0)
                .collect();
            return Some((nch, sr, x));
        }
        i = body + len + (len & 1);
    }
    None
}

/// Une note a rendre : sa hauteur, son debut et sa fin (s), son volume.
#[derive(Clone, Copy, Debug)]
pub struct RNote {
    pub p: u8,
    pub t0: f64,
    pub t1: f64,
    pub gain: f64,
}

/// Des notes rendues en stereo entrelacee (`len` s a `sr` Hz) avec les sons
/// `voices` (la corde et sa salle de chaque hauteur, a leur niveau de la
/// maquette), comme le moteur les joue : a la fin de sa note, la corde se
/// tait en 0,12 s et la salle en 0,9 s. La fin du rendu se fond en 20 ms.
pub fn render(
    notes: &[RNote],
    len: f64,
    sr: f64,
    voices: &std::collections::HashMap<u8, Voice>,
) -> Vec<f32> {
    let n = (len * sr).max(0.0) as usize;
    let mut out = vec![0.0f32; n * 2];
    for nt in notes {
        let Some(v) = voices.get(&nt.p) else { continue };
        let s0 = (nt.t0 * sr).round().max(0.0) as usize;
        let e = (nt.t1 * sr).round().max(0.0) as usize;
        let env = |i: usize, fade: f64| -> f32 {
            if i < e {
                1.0
            } else {
                (1.0 - (i - e) as f64 / (fade * sr)).max(0.0) as f32
            }
        };
        let g = nt.gain as f32;
        for (k, d) in v.dry.iter().enumerate() {
            let i = s0 + k;
            let a = env(i, 0.12);
            if i >= n || a <= 0.0 {
                break;
            }
            let x = d * g * a;
            out[2 * i] += x;
            out[2 * i + 1] += x;
        }
        for (k, w) in v.wet.chunks_exact(2).enumerate() {
            let i = s0 + k;
            let a = env(i, 0.9);
            if i >= n || a <= 0.0 {
                break;
            }
            out[2 * i] += w[0] * g * a;
            out[2 * i + 1] += w[1] * g * a;
        }
    }
    let fo = ((0.02 * sr) as usize).min(n);
    for k in 0..fo {
        let a = k as f32 / fo as f32;
        let i = n - 1 - k;
        out[2 * i] *= a;
        out[2 * i + 1] *= a;
    }
    out
}

/// La taille du fichier d'une corde et de sa salle a `sr` Hz.
pub fn wav_sizes(sr: f64) -> (u64, u64) {
    let sr = rate(sr);
    let len = (sr * SECONDS) as u64;
    let wl = len + (sr * ROOM_S) as u64 - 1;
    (44 + len * 2, 44 + wl * 4)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// La hauteur d'un son : le premier pic d'autocorrelation.
    fn pitch(x: &[f64], sr: f64) -> f64 {
        let w = &x[2000..6000];
        let (mut best, mut lag) = (f64::MIN, 0);
        for l in 30..1200 {
            let s: f64 = w[..w.len() - l]
                .iter()
                .zip(&w[l..])
                .map(|(a, b)| a * b)
                .sum();
            if s > best {
                best = s;
                lag = l;
            }
        }
        sr / lag as f64
    }

    #[test]
    fn la_corde_sonne_juste_et_s_eteint() {
        let sr = 48000.0;
        for m in [45u8, 57, 69] {
            let x = pluck(m, sr);
            let f = 440.0 * 2f64.powf((f64::from(m) - 69.0) / 12.0);
            let p = pitch(&x, sr);
            let cents = 1200.0 * (p / f).log2();
            assert!(
                cents.abs() < 20.0,
                "note {m} : {p:.1} Hz pour {f:.1} ({cents:.1} cents)"
            );
            let head = x[..4800].iter().fold(0.0f64, |a, v| a.max(v.abs()));
            let tail = x[x.len() - 4800..]
                .iter()
                .fold(0.0f64, |a, v| a.max(v.abs()));
            assert!(
                (head - 0.3).abs() < 1e-9 && tail < head * 0.2,
                "{head} {tail}"
            );
        }
    }

    #[test]
    fn le_passe_bas_garde_le_grave_et_coupe_l_aigu() {
        let sr = 48000.0;
        let gain = |f: f64| {
            let mut x: Vec<f64> = (0..48000)
                .map(|k| (2.0 * std::f64::consts::PI * f * k as f64 / sr).sin())
                .collect();
            lowpass(&mut x, sr);
            x[24000..].iter().fold(0.0f64, |a, v| a.max(v.abs()))
        };
        assert!((gain(200.0) - 1.0).abs() < 0.02);
        // A la coupure : le Q de 0,3 dB (un peu plus que 1).
        assert!((gain(3600.0) - 10f64.powf(0.3 / 20.0)).abs() < 0.03);
        assert!(gain(12000.0) < 0.12);
    }

    #[test]
    fn la_salle_prolonge_la_corde_des_deux_cotes() {
        let sr = 48000.0;
        let room = Room::new(sr);
        // Une convolution directe sur un bout, pour juger la rapide.
        let v = voice(57, &room);
        let mut d = pluck(57, sr);
        lowpass(&mut d, sr);
        let ir = room_ir(sr);
        for k in [700usize, 5000, 40000] {
            let want: f64 = (0..=k.min(ir[0].len() - 1))
                .map(|j| d[k - j] * OUT * ir[0][j])
                .sum::<f64>()
                * WET;
            assert!((f64::from(v.wet[k * 2]) - want).abs() < 1e-5, "{k}");
        }
        assert_eq!(v.dry.len(), (sr * SECONDS) as usize);
        assert_eq!(v.wet.len() / 2, v.dry.len() + ir[0].len() - 1);
        // La salle commence apres 12 ms, et ses deux cotes different.
        assert!(v.wet[..2 * 500].iter().all(|s| s.abs() < 1e-6));
        let diff: f64 = v.wet.chunks(2).map(|c| f64::from(c[0] - c[1]).abs()).sum();
        assert!(diff > 1.0);
    }

    #[test]
    fn une_suite_rendue_sonne_et_se_relit() {
        let sr = 48000.0;
        let room = Room::new(sr);
        let mut voices = std::collections::HashMap::new();
        for p in [48u8, 52, 55] {
            voices.insert(p, voice(p, &room));
        }
        let notes = [
            RNote {
                p: 48,
                t0: 0.0,
                t1: 0.5,
                gain: 0.5,
            },
            RNote {
                p: 52,
                t0: 0.02,
                t1: 0.5,
                gain: 0.42,
            },
            RNote {
                p: 55,
                t0: 0.04,
                t1: 0.5,
                gain: 0.42,
            },
        ];
        let x = render(&notes, 2.0, sr, &voices);
        assert_eq!(x.len(), 2 * 96000);
        let peak = |a: usize, b: usize| x[2 * a..2 * b].iter().fold(0.0f32, |m, v| m.max(v.abs()));
        // Ca sonne, sans saturer ; la corde s'est tue, la salle s'eteint.
        assert!(peak(0, 24000) > 0.1 && peak(0, 24000) < 0.9);
        assert!(peak(40000, 48000) < peak(0, 24000) * 0.2);
        assert!(peak(90000, 96000) < 1e-3);
        // Le WAV ecrit se relit.
        let w = wav16(&x, 2, 48000, 1.0);
        let (nch, r, y) = read_wav16(&w).unwrap();
        assert_eq!((nch, r, y.len()), (2, 48000, x.len()));
        assert!((y[1000] - x[1000]).abs() < 1e-4);
    }

    #[test]
    fn les_niveaux_ecrits_ne_saturent_pas() {
        // Toutes les notes, aux frequences courantes : la crete ecrite reste
        // sous 1 (16 bits) et au-dessus de 0,25 pour la corde, de 0,2 pour
        // la salle (assez de resolution).
        for sr in [44100.0, 48000.0, 96000.0] {
            let room = Room::new(sr);
            let (mut dmax, mut dmin, mut wmax, mut wmin) = (0.0f64, 9.0f64, 0.0f64, 9.0f64);
            for m in (LOW..=HIGH).step_by(4) {
                let v = voice(m, &room);
                let pd = v.dry.iter().fold(0.0f64, |a, s| a.max(f64::from(s.abs())));
                let pw = v.wet.iter().fold(0.0f64, |a, s| a.max(f64::from(s.abs())));
                dmax = dmax.max(pd * DRY_GAIN);
                dmin = dmin.min(pd * DRY_GAIN);
                wmax = wmax.max(pw * WET_GAIN);
                wmin = wmin.min(pw * WET_GAIN);
            }
            assert!(
                dmax < 0.99 && dmin > 0.25,
                "{sr} : corde {dmin:.2}..{dmax:.2}"
            );
            assert!(
                wmax < 0.99 && wmin > 0.2,
                "{sr} : salle {wmin:.2}..{wmax:.2}"
            );
        }
        let w = wav16(&[0.5, -0.5], 2, 48000, 2.0);
        assert_eq!(&w[..4], b"RIFF");
        assert_eq!(i16::from_le_bytes([w[44], w[45]]), 32767);
        assert_eq!(wav_sizes(48000.0).0, 44 + (48000.0 * SECONDS) as u64 * 2);
    }
}
