//! L'onde : une mesure de large, son passage d'avant estompe devant la tete.
//! A l'arret (ou sans mesure), les deux dernieres secondes.

use cp_gfx::IRect;
use cp_gfx::text::Align;

use super::{Env, Pen};
use crate::Source;
use crate::px::{Bands, light, solid};
use crate::src::{BINS, SLIDE};
use crate::tone::{Txt, db};

#[derive(Debug, Default)]
pub(crate) struct WaveView {
    cols: Bands,
    /// L'image d'avant etait calee sur la mesure.
    bar: bool,
}

fn on_bar(src: &Source) -> bool {
    let b = src.beat();
    b.playing && b.bar_len > 0.0 && b.bpm > 0.0
}

/// Les cases (de `n`) d'une colonne : au moins un px a 100 %, pour que
/// l'onde ait le meme corps a toute echelle.
fn reach(x: usize, w: usize, n: usize, s: f32) -> (usize, usize) {
    let (k, m) = (n as f32 / w as f32, (s - 1.0).max(0.0) * 0.5);
    let a = ((x as f32 - m) * k).max(0.0) as usize;
    let b = ((x as f32 + 1.0 + m) * k) as usize;
    (a.min(n - 1), b.max(a + 1).min(n))
}

/// Ce que montre la colonne `x` de `w` : (minimum, maximum, passage d'avant).
fn column(src: &Source, bar: bool, x: usize, w: usize, s: f32) -> Option<(f32, f32, bool)> {
    let v = &src.wave;
    if v.bar.is_empty() {
        return None;
    }
    let (mut lo, mut hi, mut now, mut any) = (f32::MAX, f32::MIN, false, false);
    if bar {
        let (a, b) = reach(x, w, BINS, s);
        for i in a..b {
            if v.pass[i] == 0 {
                continue;
            }
            // Un passage plus recent efface l'autre dans la meme colonne.
            let n = v.pass[i] == v.now;
            if n && !now {
                (lo, hi) = (f32::MAX, f32::MIN);
            }
            if n || !now {
                lo = lo.min(v.bar[i][0]);
                hi = hi.max(v.bar[i][1]);
            }
            now |= n;
            any = true;
        }
    } else {
        // La derniere colonne finie est a droite.
        let (a, b) = reach(x, w, SLIDE - 1, s);
        for i in a..b {
            let back = (SLIDE - 1 - i) as u64;
            if back > v.col {
                continue;
            }
            let c = v.slide[((v.col - back) % SLIDE as u64) as usize];
            lo = lo.min(c[0]);
            hi = hi.max(c[1]);
            any = true;
        }
        now = true;
    }
    any.then_some((lo, hi, !now))
}

impl WaveView {
    pub fn advance(&mut self, e: &Env) -> bool {
        let bar = e.on.first().is_some_and(|i| on_bar(i.src));
        let was = std::mem::replace(&mut self.bar, bar);
        let live = e.on.iter().any(|i| i.ana.new > 0 && !i.src.at_rest());
        live || bar != was || e.fresh
    }

    pub fn draw(&mut self, p: &mut Pen, r: IRect, e: &Env, cur: Option<(f32, f32)>) {
        let s = p.s;
        let hair = p.hair();
        let top = (24.0 * s).round() as i32;
        let mid = r.y as f32 + top as f32 + (r.h - top) as f32 * 0.5;
        let a = ((r.h - top) as f32 * 0.5 - 6.0 * s).max(1.0);
        p.block(r.x, r.y, r.w, top, p.k.bg);
        let n = r.w as usize;
        let (bg, grid) = (solid(p.k.bg), solid(p.k.grid));
        self.cols.reset(n, bg);
        let lead = e.on.first().map(|i| i.src.beat()).unwrap_or_default();
        let beats = if self.bar && (2.0..=16.0).contains(&lead.bar_len) {
            lead.bar_len
        } else {
            4.0
        };
        let line = |x: usize| {
            let k = (x as f64 / n as f64 * beats).round();
            k > 0.0 && k < beats && {
                let g = (k / beats * n as f64).round() as i32;
                (g..g + hair).contains(&(x as i32))
            }
        };
        let two = e.on.len() > 1;
        for x in 0..n {
            let mut c = [0u32; 2];
            for (k, i) in e.on.iter().take(2).enumerate() {
                if let Some((lo, hi, past)) = column(i.src, self.bar, x, n, s) {
                    let t = (mid - hi.clamp(-1.2, 1.2) * a).round() as i32;
                    let b = (mid - lo.clamp(-1.2, 1.2) * a).round() as i32;
                    self.cols.top[k][x] = t;
                    self.cols.bot[k][x] = b.max(t + hair);
                    let al = match (past, two) {
                        (true, _) => 0.24,
                        (_, true) => 0.66,
                        _ => 0.9,
                    };
                    c[k] = light(i.c, al);
                }
            }
            self.cols
                .color(x, if line(x) { grid } else { bg }, c[0], c[1]);
        }
        {
            let mut px = p.cv.pixels();
            // Le milieu, puis l'onde.
            let my = mid.round() as i32;
            self.cols.draw(&mut px, r.x, r.y + top, my);
            for v in &mut self.cols.c[0] {
                *v = grid;
            }
            self.cols.draw(&mut px, r.x, my, my + hair);
            for (x, v) in self.cols.c[0].iter_mut().enumerate() {
                *v = if line(x) { grid } else { bg };
            }
            self.cols.draw(&mut px, r.x, my + hair, r.bottom());
        }
        let head = e.on.first().filter(|i| self.bar && !i.src.at_rest());
        if let Some(i) = head {
            let x = (i.src.wave.head / BINS as f64 * n as f64).round() as i32;
            let lw = s.round().max(1.0) as i32;
            let x = x.clamp(0, r.w - lw);
            p.block(r.x + x, r.y + top, lw, r.h - top, p.k.hi);
        }
        if let Some((x, _)) = cur {
            let x = x.clamp(0.0, r.w as f32 - 1.0);
            let mut t = Txt::new();
            if self.bar {
                let b = x as f64 / n as f64 * lead.bar_len;
                t = t.fmt(format_args!("{:.2}", b + 1.0));
            } else {
                let d = (1.0 - x / n as f32) * 2.0;
                t = t.fmt(format_args!("−{d:.2} s"));
            }
            for (k, i) in e.on.iter().take(2).enumerate() {
                let v = column(i.src, self.bar, x as usize, n, s)
                    .map_or(-120.0, |(lo, hi, _)| db(hi.max(-lo)));
                t = t.add(if k == 0 { "   " } else { " / " }).db(v, -90.0);
            }
            if !e.on.is_empty() {
                t = t.add(" dB");
            }
            p.veil(r.x + x as i32, r.y + top, hair, r.h - top, p.k.hi.fade(0.5));
            let end = x > r.w as f32 - 130.0 * s;
            let (d, al) = if end {
                (-8.0, Align::Right)
            } else {
                (8.0, Align::Left)
            };
            let y = r.y as f32 + top as f32 + 10.0 * s;
            p.read(r.x as f32 + x + d * s, y, t.as_str(), p.k.hi, al);
        }
    }
}
