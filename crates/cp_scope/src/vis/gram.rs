//! Le spectrogramme : une colonne par soixantieme de seconde (a 100 %),
//! calee sur les echantillons ; l'image est un anneau, seules ses colonnes
//! neuves se calculent.

use cp_gfx::text::Align;
use cp_gfx::{Color, IRect, rgb};

use super::{Env, Pen};
use crate::ana::{Bin, Spec, size};
use crate::fft::Fft;
use crate::src::RING;
use crate::tone::{TICKS, Txt, db, hue_of, hz_at, tilt, x_of};

/// Les colonnes d'une image, au plus (le reste se saute).
const BURST: usize = 8;
/// Le noir de l'image.
const FLOOR: f32 = 30.0;

#[derive(Debug, Default)]
pub(crate) struct Gram {
    w: usize,
    h: usize,
    /// Le niveau (0..255) et la couleur de chaque point, ligne par ligne ;
    /// `head` : la colonne la plus ancienne.
    lev: Vec<u8>,
    px: Vec<u32>,
    head: usize,
    /// Les lignes : ce qu'elles lisent, leur pente, leur teinte.
    bins: Vec<Bin>,
    tilt: Vec<f32>,
    rows: (usize, usize, u64),
    hue: Vec<[f32; 3]>,
    of: Option<(bool, Color, usize)>,
    ramp: Vec<(f32, f32)>,
    spec: Spec,
    col: Vec<u8>,
    /// L'echantillon ou finit la prochaine colonne.
    next: f64,
    /// Les colonnes vides d'affilee.
    idle: usize,
}

/// La couleur d'un niveau : du noir a la teinte, puis vers le blanc.
#[inline]
fn tint(q: &[f32; 3], (a, hot): (f32, f32)) -> u32 {
    let f = |v: f32| {
        let v = FLOOR + (v - FLOOR) * a;
        (v + (255.0 - v) * hot) as u32
    };
    0xFF00_0000 | f(q[0]) << 16 | f(q[1]) << 8 | f(q[2])
}

impl Gram {
    fn resize(&mut self, w: usize, h: usize) {
        let mut lev = vec![0u8; w * h];
        if self.w > 0 && self.h > 0 {
            // Les colonnes gardent leur instant (calees a droite), les lignes
            // leur frequence.
            let n = w.min(self.w);
            for y in 0..h {
                let sy = y * self.h / h;
                for k in 1..=n {
                    let x = (self.head + self.w - k) % self.w;
                    lev[y * w + w - k] = self.lev[sy * self.w + x];
                }
            }
        }
        (self.w, self.h, self.head) = (w, h, 0);
        self.lev = lev;
        self.px = vec![0; w * h];
        self.idle = self.idle.min(w);
        self.of = None;
    }

    /// Les teintes, puis l'image entiere si elles changent.
    fn color(&mut self, note: bool, c: Color) {
        if self.ramp.is_empty() {
            self.ramp = (0..256)
                .map(|i| {
                    let t = i as f32 / 255.0;
                    (t.powf(1.45), ((t - 0.72) / 0.28).clamp(0.0, 1.0) * 0.3)
                })
                .collect();
        }
        let of = Some((note, if note { rgb(0, 0, 0) } else { c }, self.h));
        if self.of == of {
            return;
        }
        self.of = of;
        let h = self.h;
        self.hue.clear();
        self.hue.extend((0..h).map(|y| {
            if !note {
                return [c.r as f32, c.g as f32, c.b as f32];
            }
            let q = hue_of(hz_at(1.0 - (y as f32 + 0.5) / h as f32));
            let m = (q.r as f32 + q.g as f32 + q.b as f32) / 3.0;
            [q.r, q.g, q.b].map(|v| (m + (v as f32 - m) * 1.7).clamp(0.0, 255.0))
        }));
        let rows = self
            .px
            .chunks_exact_mut(self.w)
            .zip(self.lev.chunks_exact(self.w));
        for ((px, lev), q) in rows.zip(&self.hue) {
            let mut lut = [0u32; 256];
            for (l, r) in lut.iter_mut().zip(&self.ramp) {
                *l = tint(q, *r);
            }
            for (p, l) in px.iter_mut().zip(lev) {
                *p = lut[*l as usize];
            }
        }
    }

    /// La colonne d'un spectre, a la place de la plus ancienne.
    fn push(&mut self, sr: f64) {
        let h = self.h;
        self.col.clear();
        if self.spec.silent {
            self.col.resize(h, 0);
            self.idle = (self.idle + 1).min(self.w);
        } else {
            let of = (self.spec.n, h, sr.to_bits());
            if self.rows != of {
                self.rows = of;
                self.bins.clear();
                self.tilt.clear();
                for y in 0..h {
                    let f1 = hz_at(1.0 - y as f32 / h as f32);
                    let f0 = hz_at(1.0 - (y + 1) as f32 / h as f32);
                    self.bins.push(Bin::new(f0, f1, self.spec.n, sr));
                    self.tilt.push(tilt(f0));
                }
            }
            let mut any = 0;
            for (b, t) in self.bins.iter().zip(&self.tilt) {
                let v = (db(b.read(&self.spec.a)) + t + 58.0) / 44.0;
                let v = (v.clamp(0.0, 1.0) * 255.0) as u8;
                any |= v;
                self.col.push(v);
            }
            self.idle = if any > 0 {
                0
            } else {
                (self.idle + 1).min(self.w)
            };
        }
        let x = self.head;
        for (y, &v) in self.col.iter().enumerate() {
            let i = y * self.w + x;
            self.lev[i] = v;
            self.px[i] = tint(&self.hue[y], self.ramp[v as usize]);
        }
        self.head = (self.head + 1) % self.w;
    }

    pub fn advance(&mut self, e: &Env, f: &mut Fft, w: i32, h: i32) -> bool {
        let mut moved = e.fresh;
        if (w as usize, h as usize) != (self.w, self.h) {
            self.resize(w as usize, h as usize);
            moved = true;
        }
        if e.fresh {
            self.lev.fill(0);
            (self.head, self.idle, self.of) = (0, self.w, None);
        }
        let Some(i) = e.on.first() else {
            self.color(e.note, Color::WHITE);
            return moved;
        };
        let was = self.of;
        self.color(e.note, i.c);
        moved |= was != self.of;
        let sr = i.src.srate();
        if sr <= 0.0 {
            return moved;
        }
        let end = i.src.count();
        let step = sr / (60.0 * e.u as f64);
        let n = size(8192, sr);
        let mut burst = BURST;
        if e.fresh {
            // Ce que l'anneau tient encore du passe.
            let past = (end.min((RING - n) as u64) as f64 / step) as usize;
            burst = past.min(self.w);
            self.next = end as f64 - burst as f64 * step;
        }
        if self.next > end as f64 + step || self.next < end as f64 - (burst + 1) as f64 * step {
            self.next = end as f64 - burst.min(1) as f64 * step;
        }
        while self.next + step <= end as f64 {
            self.next += step;
            // Une image deja vide n'a rien a pousser.
            if self.idle >= self.w && i.src.silent(self.next as u64, n) {
                continue;
            }
            self.spec.read(f, i.src, self.next as u64, n, false);
            self.push(sr);
            moved = true;
        }
        moved
    }

    pub fn draw(&mut self, p: &mut Pen, r: IRect, _: &Env, cur: Option<(f32, f32)>) {
        let s = p.s;
        if (r.w as usize, r.h as usize) == (self.w, self.h) && self.of.is_some() {
            let mut px = p.cv.pixels();
            let tail = self.w - self.head;
            for (y, row) in self.px.chunks_exact(self.w).enumerate() {
                let y = r.y + y as i32;
                let (new, old) = row.split_at(self.head);
                for (x0, part) in [(r.x, old), (r.x + tail as i32, new)] {
                    if let Some((x, d)) = px.row(x0, x0 + part.len() as i32, y) {
                        let i = (x - x0) as usize;
                        d.copy_from_slice(&part[i..i + d.len()]);
                    }
                }
            }
        } else {
            p.block(r.x, r.y, r.w, r.h, rgb(30, 30, 30));
        }
        let (h, right) = (r.h as f32, r.right() as f32 - 5.0 * s);
        for (f, t) in TICKS {
            let y = h * (1.0 - x_of(f));
            if !t.is_empty() && y > 32.0 * s {
                p.small(right, r.y as f32 + y, t, p.k.hi.fade(0.75), Align::Right);
            }
        }
        if let Some((_, y)) = cur {
            let y = y.clamp(0.0, h - 1.0);
            let f = hz_at(1.0 - y / h);
            p.veil(r.x, r.y + y as i32, r.w, p.hair(), p.k.hi.fade(0.45));
            let t = Txt::new().note(f).add("   ").hz(f);
            let dy = if y < 40.0 * s { 11.0 } else { -9.0 };
            let x = r.x as f32 + 8.0 * s;
            p.read(x, r.y as f32 + y + dy * s, t.as_str(), p.k.hi, Align::Left);
        }
    }
}
