//! Le son de l'outil : une corde pincee (Karplus-Strong), comme dans la
//! maquette. Chaque note se calcule une fois, s'ecrit en WAV, et le moteur
//! de CP Studio la joue comme un clip.

/// Les notes preparees : de E2 (corde a vide grave) a E6.
pub const LOW: u8 = 40;
pub const HIGH: u8 = 88;
/// La duree d'une note (s).
pub const SECONDS: f64 = 2.8;

/// Une corde pincee a la note MIDI `m`, a `sr` Hz : un bruit filtre (le
/// mediator), une boucle qui s'amortit (plus vite dans l'aigu), sans
/// continu, crete a 0.8, fondue a la fin. Le meme bruit pour la meme note.
pub fn pluck(m: u8, sr: f64) -> Vec<f32> {
    let sr = if sr > 1000.0 { sr } else { 48000.0 };
    let f = 440.0 * 2f64.powf((f64::from(m) - 69.0) / 12.0);
    let len = (sr * SECONDS) as usize;
    let d = (sr / f - 0.5).max(2.0);
    let i0 = d.floor() as usize;
    let fr = d - i0 as f64;
    let t60 = (3.4 - (f64::from(m) - 40.0) * 0.05).max(1.3);
    let g = 10f64.powf(-3.0 / (t60 * f));
    let n = i0 + 1;
    let mut seed = 0x9E37_79B9u32 ^ u32::from(m).wrapping_mul(2_654_435_761);
    let mut rnd = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        f64::from(seed) / f64::from(u32::MAX) * 2.0 - 1.0
    };
    let mut ex = vec![0.0f64; n];
    let mut lp = 0.0;
    for v in ex.iter_mut() {
        lp += 0.5 * (rnd() - lp);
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
    // Sans continu, a la crete voulue, fondue sur 0.3 s.
    let (mut z, mut px, mut peak) = (0.0f64, 0.0f64, 0.0f64);
    for v in y.iter_mut() {
        let o = *v - px + 0.995 * z;
        px = *v;
        z = o;
        *v = o;
        peak = peak.max(o.abs());
    }
    let sc = if peak > 0.0 { 0.8 / peak } else { 0.0 };
    let fo = (sr * 0.3) as usize;
    y.iter()
        .enumerate()
        .map(|(k, v)| {
            let fade = if k + fo > len {
                (len - k) as f64 / fo as f64
            } else {
                1.0
            };
            (v * sc * fade) as f32
        })
        .collect()
}

/// Un WAV mono 16 bits.
pub fn wav16(samples: &[f32], sr: u32) -> Vec<u8> {
    let data = samples.len() as u32 * 2;
    let mut out = Vec::with_capacity(44 + data as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&sr.to_le_bytes());
    out.extend_from_slice(&(sr * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data.to_le_bytes());
    for s in samples {
        let v = (s.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// La hauteur d'un son : le premier pic d'autocorrelation.
    fn pitch(x: &[f32], sr: f64) -> f64 {
        let w = &x[2000..6000];
        let (mut best, mut lag) = (f64::MIN, 0);
        for l in 30..1200 {
            let s: f64 = w[..w.len() - l]
                .iter()
                .zip(&w[l..])
                .map(|(a, b)| f64::from(*a) * f64::from(*b))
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
            let head: f32 = x[..4800].iter().map(|v| v.abs()).fold(0.0, f32::max);
            let tail: f32 = x[x.len() - 4800..]
                .iter()
                .map(|v| v.abs())
                .fold(0.0, f32::max);
            assert!(head > 0.5 && tail < head * 0.2, "{head} {tail}");
        }
        let w = wav16(&pluck(60, sr), 48000);
        assert_eq!(&w[..4], b"RIFF");
        assert_eq!(w.len(), 44 + (48000.0 * SECONDS) as usize * 2);
    }
}
