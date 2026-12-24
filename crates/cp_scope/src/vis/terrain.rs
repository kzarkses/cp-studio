//! Le relief : le spectre des deux dernieres secondes, en lignes qui
//! s'eloignent. Se dessine de devant en arriere : ce qu'une ligne cache ne
//! se peint jamais.

use cp_gfx::text::Align;
use cp_gfx::{Color, IRect};

use super::{Env, Pen};
use crate::ana::{Bands as Ana, Spec, size};
use crate::fft::Fft;
use crate::px::Curve;
use crate::src::RING;
use crate::tone::{NB, Txt, hue_of, hz_at};

/// Les lignes, leurs points, le temps entre deux (s).
const M: usize = 46;
const P: usize = 130;
const STEP: f32 = 0.045;

#[derive(Debug, Default)]
pub(crate) struct Terrain {
    /// Un anneau ; `head` : la ligne de devant.
    rows: Vec<[f32; P]>,
    cols: Vec<Color>,
    head: usize,
    acc: f32,
    /// Les lignes plates d'affilee, depuis devant.
    flat: usize,
    hor: Vec<f32>,
}

impl Terrain {
    fn push(&mut self, b: &[f32; NB]) {
        self.head = (self.head + M - 1) % M;
        let l = &mut self.rows[self.head];
        let (mut top, mut at) = (0.0, 60);
        for (i, o) in l.iter_mut().enumerate() {
            let v = b[2 * i].max(b[(2 * i + 1).min(NB - 1)]);
            *o = ((v + 58.0) / 58.0).clamp(0.0, 1.1);
            if i > 24 && *o > top {
                (top, at) = (*o, i);
            }
        }
        let flat = l.iter().all(|v| *v <= 0.0);
        self.flat = if flat { (self.flat + 1).min(M) } else { 0 };
        self.cols[self.head] = hue_of(hz_at((at as f32 + 0.5) / P as f32));
    }

    pub fn advance(&mut self, e: &Env, f: &mut Fft) -> bool {
        if self.rows.is_empty() || e.fresh {
            self.rows = vec![[0.0; P]; M];
            self.cols = vec![Color::WHITE; M];
            (self.head, self.acc, self.flat) = (0, 0.0, M);
        }
        let Some(i) = e.on.first() else {
            return e.fresh;
        };
        if e.fresh {
            // Ce que l'anneau tient encore du passe.
            let sr = i.src.srate();
            let step = STEP as f64 * sr;
            let n = size(4096, sr);
            let past = (i.src.count().min((RING - n) as u64) as f64 / step.max(1.0)) as usize;
            let mut sp = Spec::default();
            for k in (1..=past.min(M)).rev() {
                let end = i.src.count() - (k as f64 * step) as u64;
                sp.read(f, i.src, end, n, false);
                let mut b = Ana::default();
                b.follow((!sp.silent).then_some(&sp), sr, 0.0);
                self.push(&b.b);
            }
            self.push(&i.ana.bands.b);
            return true;
        }
        let quiet = i.ana.bands.b.iter().all(|v| *v <= -58.0);
        if self.flat >= M && quiet {
            self.acc = 0.0;
            return false;
        }
        self.acc += e.dt;
        if self.acc > STEP {
            self.acc = (self.acc - STEP).min(STEP);
            self.push(&i.ana.bands.b);
        }
        true
    }

    pub fn draw(&mut self, p: &mut Pen, r: IRect, e: &Env, cur: Option<(f32, f32)>) {
        let s = p.s;
        p.block(r.x, r.y, r.w, r.h, if e.show { p.k.deep } else { p.k.bg });
        let (w, h) = (r.w as f32, r.h as f32);
        let (base, far, amp) = (h * 0.9, h * 0.34, h * 0.3);
        let off = (self.acc / STEP).clamp(0.0, 1.0);
        let one = e.on.first().map_or(p.k.accent, |i| i.c);
        self.hor.clear();
        self.hor.resize(r.w as usize, f32::MAX);
        let mut px = p.cv.pixels();
        let mut ys = [0.0f32; P];
        for k in 0..self.rows.len() {
            let j = (self.head + k) % M;
            let z = 1.0 / (1.0 + (k as f32 + off) * 0.055);
            let y0 = r.y as f32 + far + (base - far) * (z * 1.18 - 0.18);
            let ww = w * (0.24 + 0.72 * z);
            let x0 = r.x as f32 + (w - ww) * 0.5;
            let a = amp * z;
            for (i, (y, l)) in ys.iter_mut().zip(&self.rows[j]).enumerate() {
                // Les deux bouts touchent le sol.
                let ends = (i.min(P - 1 - i) as f32 / 5.0).min(1.0);
                *y = y0 - l * l * a * ends;
            }
            let c = Curve {
                y: &ys,
                x0,
                dx: ww / (P - 1) as f32,
            };
            let xa = (x0.floor() as i32).max(r.x);
            let xb = ((x0 + ww).ceil() as i32).min(r.right());
            let i0 = (xa - r.x) as usize;
            let i1 = (xb - r.x) as usize;
            let ink = if e.note { self.cols[j] } else { one };
            let lw = (z * 1.8).clamp(0.6, 2.0) * p.u;
            let al = (0.12 + z * z).clamp(0.0, 1.0);
            c.stroke(&mut px, xa, xb, lw, ink, al, Some(&self.hor[i0..i1]));
            for (x, v) in self.hor[i0..i1].iter_mut().enumerate() {
                let y = c.at((xa + x as i32) as f32 + 0.5) - lw * 0.5;
                *v = v.min(y);
            }
        }
        if let (Some((x, _)), Some(i)) = (cur, e.on.first()) {
            // La ligne de devant donne l'echelle.
            let u = ((x / w - 0.02) / 0.96).clamp(0.0, 0.999);
            let f = hz_at(u);
            let t = Txt::new().note(f).add("   ").hz(f).add("   ");
            let t = t.db(i.ana.bands.true_db(u), -90.0).add(" dB");
            let hair = p.hair();
            p.veil(
                r.x + x as i32,
                r.y + (h * 0.3) as i32,
                hair,
                (h * 0.62) as i32,
                p.k.hi.fade(0.3),
            );
            let end = x > w - 170.0 * s;
            let (d, al) = if end {
                (-8.0, Align::Right)
            } else {
                (8.0, Align::Left)
            };
            p.read(
                r.x as f32 + x + d * s,
                r.y as f32 + h * 0.3,
                t.as_str(),
                p.k.hi,
                al,
            );
        }
    }
}
