//! La transformee de Fourier de Scope : Stockham, base 4, en `f32`, le reel
//! et l'imaginaire a part. Les boucles interieures sont des additions de
//! tranches de meme longueur : le compilateur les fait par quatre (SSE2).
//! Les tables se font une fois par taille ; un calcul n'alloue rien.
//!
//! La gauche va dans le reel, la droite dans l'imaginaire : une transformee
//! pour les deux voies, separees ensuite par symetrie.

use std::f64::consts::TAU;

/// Les tables d'une taille (une puissance de deux, 16 au moins).
#[derive(Clone, Debug, Default)]
pub(crate) struct Plan {
    pub n: usize,
    /// La fenetre de Hann.
    pub win: Vec<f32>,
    /// cos et -sin de `TAU * i / n`, pour i < 3n/4.
    c: Vec<f32>,
    s: Vec<f32>,
    /// Le premier etage a ses tables serrees : (w1, w2, w3) a la suite.
    first: [Vec<f32>; 6],
}

impl Plan {
    pub fn new(n: usize) -> Plan {
        assert!(n.is_power_of_two() && n >= 16);
        let a = |i: usize| TAU * i as f64 / n as f64;
        let q = n / 4;
        let tab = |k: usize, f: fn(f64) -> f64| -> Vec<f32> {
            (0..q).map(|p| f(a(p * k)) as f32).collect()
        };
        let ms = |v: f64| -v.sin();
        Plan {
            n,
            win: (0..n).map(|i| (0.5 - 0.5 * a(i).cos()) as f32).collect(),
            c: (0..3 * q).map(|i| a(i).cos() as f32).collect(),
            s: (0..3 * q).map(|i| ms(a(i)) as f32).collect(),
            first: [
                tab(1, f64::cos),
                tab(1, ms),
                tab(2, f64::cos),
                tab(2, ms),
                tab(3, f64::cos),
                tab(3, ms),
            ],
        }
    }
}

/// Une transformee et ses tampons de travail.
#[derive(Clone, Debug, Default)]
pub(crate) struct Fft {
    plans: Vec<Plan>,
    pub re: Vec<f32>,
    pub im: Vec<f32>,
    wr: Vec<f32>,
    wi: Vec<f32>,
}

/// Quatre parts egales d'une tranche.
#[inline]
fn quarters(v: &[f32]) -> (&[f32], &[f32], &[f32], &[f32]) {
    let q = v.len() / 4;
    let (a, b) = v.split_at(2 * q);
    let (a0, a1) = a.split_at(q);
    let (b0, b1) = b.split_at(q);
    (a0, a1, b0, b1)
}

#[inline]
fn quarters_mut(v: &mut [f32]) -> (&mut [f32], &mut [f32], &mut [f32], &mut [f32]) {
    let q = v.len() / 4;
    let (a, b) = v.split_at_mut(2 * q);
    let (a0, a1) = a.split_at_mut(q);
    let (b0, b1) = b.split_at_mut(q);
    (a0, a1, b0, b1)
}

/// Le premier etage (pas de 1) : lit quatre quarts, ecrit par paquets de 4.
fn stage_first(p: &Plan, xr: &[f32], xi: &[f32], yr: &mut [f32], yi: &mut [f32]) {
    let q = p.n / 4;
    let (ar, br, cr, dr) = quarters(xr);
    let (ai, bi, ci, di) = quarters(xi);
    let [w1r, w1i, w2r, w2i, w3r, w3i] = &p.first;
    let (ar, br, cr, dr) = (&ar[..q], &br[..q], &cr[..q], &dr[..q]);
    let (ai, bi, ci, di) = (&ai[..q], &bi[..q], &ci[..q], &di[..q]);
    let (w1r, w1i, w2r) = (&w1r[..q], &w1i[..q], &w2r[..q]);
    let (w2i, w3r, w3i) = (&w2i[..q], &w3r[..q], &w3i[..q]);
    let (yr, yi) = (&mut yr[..4 * q], &mut yi[..4 * q]);
    for i in 0..q {
        let (sr, si) = (ar[i] + cr[i], ai[i] + ci[i]);
        let (tr, ti) = (ar[i] - cr[i], ai[i] - ci[i]);
        let (ur, ui) = (br[i] + dr[i], bi[i] + di[i]);
        // j * (b - d)
        let (vr, vi) = (di[i] - bi[i], br[i] - dr[i]);
        yr[4 * i] = sr + ur;
        yi[4 * i] = si + ui;
        let (r, m) = (tr - vr, ti - vi);
        yr[4 * i + 1] = r * w1r[i] - m * w1i[i];
        yi[4 * i + 1] = r * w1i[i] + m * w1r[i];
        let (r, m) = (sr - ur, si - ui);
        yr[4 * i + 2] = r * w2r[i] - m * w2i[i];
        yi[4 * i + 2] = r * w2i[i] + m * w2r[i];
        let (r, m) = (tr + vr, ti + vi);
        yr[4 * i + 3] = r * w3r[i] - m * w3i[i];
        yi[4 * i + 3] = r * w3i[i] + m * w3r[i];
    }
}

/// Un etage de pas `st` : `n` points par sous-transformee.
fn stage(p: &Plan, n: usize, st: usize, xr: &[f32], xi: &[f32], yr: &mut [f32], yi: &mut [f32]) {
    let q = n / 4;
    let (ar, br, cr, dr) = quarters(xr);
    let (ai, bi, ci, di) = quarters(xi);
    for k in 0..q {
        let at = k * st;
        let w = |m: usize| (p.c[m * at], p.s[m * at]);
        let ((w1r, w1i), (w2r, w2i), (w3r, w3i)) = (w(1), w(2), w(3));
        let r = at..at + st;
        let (ar, br, cr, dr) = (
            &ar[r.clone()],
            &br[r.clone()],
            &cr[r.clone()],
            &dr[r.clone()],
        );
        let (ai, bi, ci, di) = (&ai[r.clone()], &bi[r.clone()], &ci[r.clone()], &di[r]);
        let out = 4 * at..4 * at + 4 * st;
        let (y0r, y1r, y2r, y3r) = quarters_mut(&mut yr[out.clone()]);
        let (y0i, y1i, y2i, y3i) = quarters_mut(&mut yi[out]);
        let (y0r, y1r, y2r, y3r) = (
            &mut y0r[..st],
            &mut y1r[..st],
            &mut y2r[..st],
            &mut y3r[..st],
        );
        let (y0i, y1i, y2i, y3i) = (
            &mut y0i[..st],
            &mut y1i[..st],
            &mut y2i[..st],
            &mut y3i[..st],
        );
        for i in 0..st {
            let (sr, si) = (ar[i] + cr[i], ai[i] + ci[i]);
            let (tr, ti) = (ar[i] - cr[i], ai[i] - ci[i]);
            let (ur, ui) = (br[i] + dr[i], bi[i] + di[i]);
            let (vr, vi) = (di[i] - bi[i], br[i] - dr[i]);
            y0r[i] = sr + ur;
            y0i[i] = si + ui;
            let (r, m) = (tr - vr, ti - vi);
            y1r[i] = r * w1r - m * w1i;
            y1i[i] = r * w1i + m * w1r;
            let (r, m) = (sr - ur, si - ui);
            y2r[i] = r * w2r - m * w2i;
            y2i[i] = r * w2i + m * w2r;
            let (r, m) = (tr + vr, ti + vi);
            y3r[i] = r * w3r - m * w3i;
            y3i[i] = r * w3i + m * w3r;
        }
    }
}

/// Le dernier etage quand la taille est une puissance impaire de deux.
fn stage_two(xr: &[f32], xi: &[f32], yr: &mut [f32], yi: &mut [f32]) {
    let h = xr.len() / 2;
    for (x, y) in [(xr, yr), (xi, yi)] {
        let (a, b) = x.split_at(h);
        let (c, d) = y.split_at_mut(h);
        for (((a, b), c), d) in a.iter().zip(b).zip(c.iter_mut()).zip(d.iter_mut()) {
            *c = a + b;
            *d = a - b;
        }
    }
}

impl Fft {
    /// La table d'une taille, faite au premier besoin.
    pub fn plan(&mut self, n: usize) -> usize {
        if let Some(i) = self.plans.iter().position(|p| p.n == n) {
            return i;
        }
        self.plans.push(Plan::new(n));
        self.plans.len() - 1
    }

    pub fn window(&self, plan: usize) -> &[f32] {
        &self.plans[plan].win
    }

    /// Prend `n` points dans `re` et `im` ; l'appelant les remplit.
    pub fn take(&mut self, n: usize) -> (&mut [f32], &mut [f32]) {
        for v in [&mut self.re, &mut self.im, &mut self.wr, &mut self.wi] {
            if v.len() < n {
                v.resize(n, 0.0);
            }
        }
        (&mut self.re[..n], &mut self.im[..n])
    }

    /// Transforme `re`, `im` en place.
    pub fn run(&mut self, plan: usize) {
        let p = &self.plans[plan];
        let n = p.n;
        let (mut xr, mut xi) = (&mut self.re[..n], &mut self.im[..n]);
        let (mut yr, mut yi) = (&mut self.wr[..n], &mut self.wi[..n]);
        let mut swapped = false;
        stage_first(p, xr, xi, yr, yi);
        let (mut m, mut st) = (n / 4, 4);
        loop {
            std::mem::swap(&mut xr, &mut yr);
            std::mem::swap(&mut xi, &mut yi);
            swapped = !swapped;
            if m == 1 {
                break;
            }
            if m == 2 {
                stage_two(xr, xi, yr, yi);
                m = 1;
                continue;
            }
            stage(p, m, st, xr, xi, yr, yi);
            m /= 4;
            st *= 4;
        }
        if swapped {
            std::mem::swap(&mut self.re, &mut self.wr);
            std::mem::swap(&mut self.im, &mut self.wi);
        }
    }

    /// Le module de chaque raie des deux voies ensemble (moyenne en
    /// puissance), 1 pour un sinus de pleine echelle ; et si `pan` est donne,
    /// ou penche la raie (-1 gauche, +1 droite). `re`, `im` : apres [`run`].
    ///
    /// [`run`]: Fft::run
    pub fn levels(&self, n: usize, a: &mut [f32], pan: Option<&mut [f32]>) {
        let h = a.len().min(n / 2);
        let g = 4.0 / n as f32;
        a[0] = 0.0;
        let (re, im) = (&self.re[..n], &self.im[..n]);
        // Z[k] et Z[n - k] : la seconde moitie se lit a rebours.
        let (fr, fi) = (&re[1..h], &im[1..h]);
        let (br, bi) = (&re[n - h + 1..n], &im[n - h + 1..n]);
        let m = h - 1;
        let gq = g * g * 0.25;
        for (i, o) in a[1..h].iter_mut().enumerate() {
            let j = m - 1 - i;
            let (r, s, u, v) = (fr[i], fi[i], br[j], bi[j]);
            *o = ((r * r + s * s + u * u + v * v) * gq).sqrt();
        }
        let Some(pan) = pan else { return };
        pan[0] = 0.0;
        for (i, o) in pan[1..h].iter_mut().enumerate() {
            let j = m - 1 - i;
            let (a, b, c, d) = (fr[i], fi[i], br[j], bi[j]);
            let l = ((a + c) * (a + c) + (b - d) * (b - d)).sqrt();
            let r = ((b + d) * (b + d) + (c - a) * (c - a)).sqrt();
            *o = (r - l) / (r + l + 1e-9);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_equals_the_plain_sum() {
        let mut f = Fft::default();
        for n in [16usize, 32, 64, 256, 512, 1024, 2048] {
            let p = f.plan(n);
            let mut seed = 7u32;
            let mut rnd = || {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (seed >> 8) as f32 / (1 << 23) as f32 - 1.0
            };
            let x: Vec<(f64, f64)> = (0..n).map(|_| (rnd() as f64, rnd() as f64)).collect();
            {
                let (re, im) = f.take(n);
                for (i, v) in x.iter().enumerate() {
                    re[i] = v.0 as f32;
                    im[i] = v.1 as f32;
                }
            }
            f.run(p);
            for k in (0..n).step_by((n / 64).max(1)) {
                let (mut r, mut m) = (0.0f64, 0.0f64);
                for (i, v) in x.iter().enumerate() {
                    let (s, c) = (-TAU * ((i * k) % n) as f64 / n as f64).sin_cos();
                    r += v.0 * c - v.1 * s;
                    m += v.0 * s + v.1 * c;
                }
                let (gr, gi) = (f.re[k] as f64, f.im[k] as f64);
                let tol = 2e-5 * (n as f64).sqrt();
                assert!(
                    (gr - r).abs() < tol && (gi - m).abs() < tol,
                    "{n}/{k} : {gr} {gi} pour {r} {m}"
                );
            }
        }
    }
}
