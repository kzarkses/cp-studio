//! Le calcul du son commun a la voix de l'outil (sa salle) et a l'oreille
//! (ce que joue la guitare) : la transformee de Fourier.

/// La transformee de Fourier en place (longueur puissance de deux) ;
/// l'inverse divise par la longueur.
pub fn fft(re: &mut [f64], im: &mut [f64], inverse: bool) {
    let n = re.len();
    debug_assert!(n.is_power_of_two() && im.len() == n);
    let mut j = 0;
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
    // Les racines de l'unite, calculees une fois (pas de derive).
    let sign = if inverse { 1.0 } else { -1.0 };
    let half = n / 2;
    let tw: Vec<(f64, f64)> = (0..half)
        .map(|k| {
            let a = sign * 2.0 * std::f64::consts::PI * k as f64 / n as f64;
            (a.cos(), a.sin())
        })
        .collect();
    let mut len = 2;
    while len <= n {
        let step = n / len;
        let h = len / 2;
        for start in (0..n).step_by(len) {
            for k in 0..h {
                let (wr, wi) = tw[k * step];
                let (a, b) = (start + k, start + k + h);
                let (xr, xi) = (re[b] * wr - im[b] * wi, re[b] * wi + im[b] * wr);
                re[b] = re[a] - xr;
                im[b] = im[a] - xi;
                re[a] += xr;
                im[a] += xi;
            }
        }
        len <<= 1;
    }
    if inverse {
        let k = 1.0 / n as f64;
        for v in re.iter_mut().chain(im.iter_mut()) {
            *v *= k;
        }
    }
}

/// Le spectre d'amplitude d'un bout de son : fenetre de Hann, sans continu,
/// complete de zeros jusqu'a `n` (puissance de deux). Rend les `n / 2`
/// premieres cases.
pub fn magnitude(x: &[f32], n: usize) -> Vec<f64> {
    let w = x.len().min(n);
    let mean = x[..w].iter().map(|v| f64::from(*v)).sum::<f64>() / w.max(1) as f64;
    let mut re = vec![0.0; n];
    let mut im = vec![0.0; n];
    for (k, v) in x[..w].iter().enumerate() {
        let hann = 0.5 - 0.5 * (2.0 * std::f64::consts::PI * k as f64 / w as f64).cos();
        re[k] = (f64::from(*v) - mean) * hann;
    }
    fft(&mut re, &mut im, false);
    (0..n / 2).map(|k| re[k].hypot(im[k])).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_transformee_et_son_inverse() {
        let n = 1024;
        let x: Vec<f64> = (0..n).map(|k| ((k * 7919) % 101) as f64 - 50.0).collect();
        let (mut re, mut im) = (x.clone(), vec![0.0; n]);
        fft(&mut re, &mut im, false);
        // Une frequence pure : la raie au bon endroit.
        let (mut sr, mut si) = (
            (0..n)
                .map(|k| (2.0 * std::f64::consts::PI * 5.0 * k as f64 / n as f64).cos())
                .collect::<Vec<_>>(),
            vec![0.0; n],
        );
        fft(&mut sr, &mut si, false);
        assert!((sr[5] - n as f64 / 2.0).abs() < 1e-6 && sr[6].abs() < 1e-6);
        fft(&mut re, &mut im, true);
        for (a, b) in re.iter().zip(&x) {
            assert!((a - b).abs() < 1e-9);
        }
        // Le spectre d'un la 440 a 48 kHz : son pic au bon endroit.
        let s: Vec<f32> = (0..4096)
            .map(|k| (2.0 * std::f64::consts::PI * 440.0 * k as f64 / 48000.0).sin() as f32)
            .collect();
        let m = magnitude(&s, 16384);
        let pk = (0..m.len()).max_by(|a, b| m[*a].total_cmp(&m[*b])).unwrap();
        assert!((pk as f64 * 48000.0 / 16384.0 - 440.0).abs() < 3.0);
    }
}
