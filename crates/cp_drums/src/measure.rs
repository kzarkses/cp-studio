//! Ce qu'un ingenieur lit sur un coup, a la frequence du fichier : la crete,
//! le niveau percu, le centre du spectre, la duree, le depart.

use std::f64::consts::TAU;

use crate::SR;

/// Des amplitudes en decibels (plancher -120).
pub fn db(x: f64) -> f64 {
    20.0 * x.max(1e-6).log10()
}

pub fn peak(x: &[f32]) -> f64 {
    x.iter().fold(0.0, |a, v| f64::max(a, v.abs() as f64))
}

/// Les deux filtres de l'oreille (ITU-R BS.1770, a 48 kHz) : une bosse dans
/// les aigus, un passe-haut a 38 Hz.
fn weigh(x: &[f32]) -> Vec<f64> {
    let stage = |b: [f64; 3], a: [f64; 2], x: Vec<f64>| {
        let (mut s1, mut s2) = (0.0, 0.0);
        x.into_iter()
            .map(|v| {
                let y = b[0] * v + s1;
                s1 = b[1] * v - a[0] * y + s2;
                s2 = b[2] * v - a[1] * y;
                y
            })
            .collect::<Vec<f64>>()
    };
    let x = stage(
        [
            1.535_124_859_586_97,
            -2.691_696_189_406_38,
            1.198_392_810_852_85,
        ],
        [-1.690_659_293_182_41, 0.732_480_774_215_85],
        x.iter().map(|v| *v as f64).collect(),
    );
    stage(
        [1.0, -2.0, 1.0],
        [-1.990_047_454_833_98, 0.990_072_250_366_21],
        x,
    )
}

/// Le niveau percu d'un coup : la plus forte tranche de 100 ms, en LUFS. Un
/// coup plus bref que la tranche compte pour ce qu'il dure, comme a
/// l'oreille. Un coup mono sort des deux enceintes : il compte deux fois.
pub fn loudness(l: &[f32], r: Option<&[f32]>) -> f64 {
    let win = SR / 10;
    let sides = [weigh(l), weigh(r.unwrap_or(l))];
    let mut acc = 0.0;
    let mut best = 0.0f64;
    let len = l.len();
    for i in 0..len {
        for s in &sides {
            acc += s[i] * s[i];
            if i >= win {
                acc -= s[i - win] * s[i - win];
            }
        }
        best = best.max(acc);
    }
    -0.691 + 10.0 * (best / win as f64).max(1e-12).log10()
}

/// Le depart : le premier echantillon a -40 dB de la crete, en ms.
pub fn onset_ms(x: &[f32]) -> f64 {
    let p = peak(x) * 0.01;
    let i = x.iter().position(|v| v.abs() as f64 >= p).unwrap_or(0);
    i as f64 * 1000.0 / SR as f64
}

/// La duree audible : jusqu'au dernier echantillon a -40 dB de la crete.
pub fn length_ms(x: &[f32]) -> f64 {
    let p = peak(x) * 0.01;
    let i = x.iter().rposition(|v| v.abs() as f64 >= p).unwrap_or(0);
    i as f64 * 1000.0 / SR as f64
}

/// Le spectre de puissance d'une tranche (fenetre de Hann, `size` puissance
/// de deux) : `size / 2` raies.
pub fn spectrum(x: &[f32], at: usize, size: usize) -> Vec<f64> {
    let mut re: Vec<f64> = (0..size)
        .map(|i| {
            let w = 0.5 - 0.5 * (TAU * i as f64 / size as f64).cos();
            x.get(at + i).copied().unwrap_or(0.0) as f64 * w
        })
        .collect();
    let mut im = vec![0.0; size];
    fft(&mut re, &mut im);
    (0..size / 2)
        .map(|i| (re[i] * re[i] + im[i] * im[i]) / (size * size) as f64 * 16.0)
        .collect()
}

fn fft(re: &mut [f64], im: &mut [f64]) {
    let n = re.len();
    let bits = n.trailing_zeros();
    for i in 0..n {
        let j = i.reverse_bits() >> (usize::BITS - bits);
        if j > i {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let (ws, wc) = (-TAU / len as f64).sin_cos();
        for s in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0, 0.0);
            for k in 0..len / 2 {
                let (a, b) = (s + k, s + k + len / 2);
                let (tr, ti) = (re[b] * cr - im[b] * ci, re[b] * ci + im[b] * cr);
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
                (cr, ci) = (cr * wc - ci * ws, cr * ws + ci * wc);
            }
        }
        len *= 2;
    }
}

/// Le spectre du coup entier : la somme de ses tranches, en puissance.
pub fn average(x: &[f32], size: usize) -> Vec<f64> {
    let mut sum = vec![0.0; size / 2];
    let mut at = 0;
    while at < x.len() {
        for (a, b) in sum.iter_mut().zip(spectrum(x, at, size)) {
            *a += b;
        }
        at += size / 2;
    }
    sum
}

/// Le centre de gravite du spectre, en Hz (la brillance).
pub fn centroid(x: &[f32]) -> f64 {
    let s = average(x, 4096);
    let hz = SR as f64 / 4096.0;
    let (mut a, mut b) = (0.0, 0.0);
    for (i, p) in s.iter().enumerate().skip(1) {
        // En amplitude : la puissance seule ne verrait que le grave.
        a += p.sqrt() * i as f64 * hz;
        b += p.sqrt();
    }
    if b > 0.0 { a / b } else { 0.0 }
}

/// La raie la plus forte, en Hz (la hauteur d'une grosse caisse, d'un tom).
pub fn strongest(x: &[f32]) -> f64 {
    let s = average(x, 8192);
    let i = (1..s.len())
        .max_by(|a, b| s[*a].total_cmp(&s[*b]))
        .unwrap_or(0);
    i as f64 * SR as f64 / 8192.0
}
