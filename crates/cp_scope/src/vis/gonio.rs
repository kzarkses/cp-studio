//! Le goniometre : la gauche et la droite tournees d'un huitieme de tour,
//! en lumiere qui s'efface, et la correlation dessous.

use cp_gfx::text::Align;
use cp_gfx::{Color, IRect};

use super::{Env, Pen, fade_of};
use crate::Source;
use crate::px::{Trace, light, line};
use crate::tone::Txt;

#[derive(Debug, Default)]
pub(crate) struct Gonio {
    t: Trace,
    /// Le dernier point de chaque source (le trait continue d'une image a
    /// l'autre).
    last: [Option<(f32, f32)>; 2],
    /// La correlation montree.
    co: [Option<f32>; 2],
}

/// Ou est la figure (px) : le centre, le rayon, et s'il y a une barre.
struct Geo {
    cx: f32,
    cy: f32,
    r: f32,
    bar: bool,
}

fn geo(w: f32, h: f32, s: f32) -> Geo {
    let (w, h) = (w / s, h / s);
    let bar = h >= 116.0;
    let (r, cy) = if bar {
        let r = (w * 0.5 - 14.0).min((h - 52.0) * 0.5).max(20.0);
        (r, 22.0 + (h - 48.0) * 0.5)
    } else {
        let r = (w * 0.5 - 14.0).min(h * 0.5 - 6.0).max(12.0);
        (r, h * 0.5)
    };
    Geo {
        cx: w * 0.5 * s,
        cy: cy * s,
        r: r * s,
        bar,
    }
}

/// Une trace plus grande se calcule a la moitie : la lumiere est douce.
const FULL: i32 = 800;
/// Le rayon (px, a 100 %) jusqu'ou la figure garde ses points de la maquette.
/// Au-dela tout grossit avec elle, les points comme les traits : la meme
/// lumiere sur une plus grande surface s'eteindrait.
const NEAR: f32 = 150.0;

impl Trace {
    /// Ajoute le nuage de `n` echantillons neufs autour de (`cx`, `cy`).
    fn cloud(
        &mut self,
        src: &Source,
        n: usize,
        c: Color,
        (cx, cy, rx, ry): (f32, f32, f32, f32),
        dot: f32,
        al: f32,
        last: &mut Option<(f32, f32)>,
        wire: bool,
    ) {
        let step = (src.srate() / 48_000.0).round().max(1.0) as u64;
        let (end, n) = (src.count(), n as u64);
        let ink = light(c, al);
        let thin = light(c, 0.1);
        let mut i = end.saturating_sub(n);
        // Les memes echantillons donnent un point, d'une image a l'autre.
        i += (step - i % step) % step;
        while i < end {
            let (l, r) = src.frame(i);
            if l.abs() + r.abs() < 1e-4 {
                *last = None;
            } else {
                let p = (cx + (r - l) * rx, cy - (l + r) * ry);
                if let (true, Some(a)) = (wire, *last) {
                    self.beam(a, p, thin);
                }
                if (i / step) % 2 == 0 {
                    self.square(p.0, p.1, dot, ink);
                }
                *last = Some(p);
            }
            i += step;
        }
    }

    /// Une image de goniometre seule (les petites vues) : `r`, le rayon.
    pub(crate) fn tiny(&mut self, src: &Source, n: usize, c: Color, r: f32, dot: f32) {
        let (cx, cy) = (self.w as f32 * 0.5, self.h as f32 * 0.5);
        let k = std::f32::consts::FRAC_1_SQRT_2 * r;
        let at = (cx, cy, k * 1.3, k * 0.95);
        self.cloud(src, n, c, at, dot, 0.5, &mut None, false);
    }
}

impl Gonio {
    pub fn advance(&mut self, e: &Env, w: i32, h: i32) -> bool {
        let g = geo(w as f32, h as f32, e.s);
        let near = g.r / e.u / NEAR;
        let half = if near > 1.0 {
            1.0 / (near * e.u).max(1.0)
        } else if w.max(h) > FULL {
            0.5
        } else {
            1.0
        };
        let (tw, th) = ((w as f32 * half) as i32, (h as f32 * half) as i32);
        if (tw, th) != (self.t.w, self.t.h) {
            self.t.resize(tw, th);
            self.last = [None; 2];
        }
        if e.fresh {
            self.t.clear();
            *self = Gonio {
                t: std::mem::take(&mut self.t),
                ..Gonio::default()
            };
        }
        let lit = !self.t.dark();
        self.t.fade(fade_of(e.dt * 9.0));
        let k = std::f32::consts::FRAC_1_SQRT_2 * g.r * half;
        let at = (g.cx * half, g.cy * half, k * 1.15, k * 0.86);
        let mut moved = lit || e.fresh;
        for (j, i) in e.on.iter().take(2).enumerate() {
            let n = if e.fresh {
                i.src.scaled(1400)
            } else {
                (i.ana.new as usize).min(i.src.scaled(4410))
            };
            // Plus la figure est petite, plus ses points se recouvrent.
            let al = 0.6 * (g.r / e.u / 138.0).sqrt().clamp(0.5, 1.0);
            let dot = 1.2 * e.u * near.max(1.0) * half;
            self.t
                .cloud(i.src, n, i.c, at, dot, al, &mut self.last[j], true);
            // Rien a comparer quand la source se tait, ou ne vient plus.
            let read = i.src.correlation(i.src.scaled(1400));
            let k = (e.dt * 5.0).min(1.0);
            self.co[j] = match (read.filter(|_| !i.ana.mute()), self.co[j]) {
                (Some(v), Some(v0)) => {
                    let v1 = v0 + (v - v0) * k;
                    moved |= (v1 - v0).abs() > 0.001;
                    Some(v1)
                }
                (Some(v), None) => {
                    moved = true;
                    Some(v)
                }
                // L'aiguille revient au milieu, puis s'en va.
                (None, Some(v0)) => {
                    moved = true;
                    Some(v0 * (1.0 - k)).filter(|v| v.abs() > 0.01)
                }
                (None, None) => None,
            };
        }
        moved || !self.t.dark()
    }

    pub fn draw(&mut self, p: &mut Pen, r: IRect, e: &Env, cur: Option<(f32, f32)>) {
        let s = p.s;
        p.block(r.x, r.y, r.w, r.h, p.k.bg);
        let (w, h) = (r.w as f32, r.h as f32);
        let g = geo(w, h, s);
        let (cx, cy, d) = (
            (r.x as f32 + g.cx).floor() + 0.5,
            (r.y as f32 + g.cy).floor() + 0.5,
            g.r,
        );
        {
            let mut px = p.cv.pixels();
            let (c, lw) = (p.k.grid, p.u.floor().max(1.0));
            let m = d * 0.5;
            for (a, b) in [
                ((cx, cy - d), (cx + d, cy)),
                ((cx + d, cy), (cx, cy + d)),
                ((cx, cy + d), (cx - d, cy)),
                ((cx - d, cy), (cx, cy - d)),
                ((cx - m, cy - m), (cx + m, cy + m)),
                ((cx + m, cy - m), (cx - m, cy + m)),
                ((cx, cy - d), (cx, cy + d)),
            ] {
                line(&mut px, a, b, lw, c, 1.0);
            }
        }
        if d > 26.0 * s {
            let (m, y) = (d * 0.5 + 9.0 * s, cy - d * 0.5 - 5.0 * s);
            p.small(cx - m, y, "L", p.k.dim, Align::Center);
            p.small(cx + m, y, "R", p.k.dim, Align::Center);
        }
        self.t.draw(&mut p.cv.pixels(), r);
        if !g.bar {
            return;
        }
        let (bx, bw) = (24.0 * s, w - 48.0 * s);
        let by = (h - 15.0 * s).round() as i32 + r.y;
        let (bh, up) = ((5.0 * s).round() as i32, (2.0 * s).round() as i32);
        let x0 = r.x as f32 + bx;
        let mid = (x0 + bw * 0.5).round();
        p.block(x0.round() as i32, by, bw.round() as i32, bh, p.k.deep);
        p.block(mid as i32, by - up, p.hair(), bh + 2 * up, p.k.tick);
        for (j, i) in e.on.iter().take(2).enumerate() {
            let Some(v) = self.co[j] else { continue };
            let u = x0 + (v + 1.0) * 0.5 * bw;
            let c = if v < 0.0 { p.k.neg } else { i.c };
            let (a, b) = (mid.min(u), mid.max(u));
            p.cv.fill_rect(a, by as f32, b - a, bh as f32, c.fade(0.5));
            let x = (u - 1.5 * s).clamp(x0, x0 + bw - 3.0 * s).round();
            let (y, hh) = ((by - up) as f32, (bh + 2 * up) as f32);
            p.cv.fill_rect(x, y, (3.0 * s).round(), hh, c);
            if j == 0 && cur.is_some() {
                let t = Txt::new().fmt(format_args!(
                    "{}{:.2}",
                    if v < 0.0 { "−" } else { "+" },
                    v.abs()
                ));
                p.read(cx, by as f32 - 11.0 * s, t.as_str(), p.k.hi, Align::Center);
            }
        }
        let y = by as f32 + 2.5 * s;
        p.small(x0 - 5.0 * s, y, "−1", p.k.dim, Align::Right);
        p.small(x0 + bw + 4.0 * s, y, "+1", p.k.dim, Align::Left);
    }
}
