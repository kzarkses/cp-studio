//! La sonie : ce qu'on entend maintenant en grand, les trois mesures, et les
//! dernieres secondes devant la cible.

use cp_gfx::IRect;
use cp_gfx::text::Align;
use cp_ui::paint::rrect;

use super::{Env, Pen};
use crate::px::{Curve, light, over, solid};
use crate::src::NONE_DB;
use crate::tone::Txt;

/// Ce que montre la courbe (pas de 10 ms).
const SPAN: f32 = 560.0;
/// Sous ce niveau, « −inf ».
const NOTHING: f32 = -90.0;

#[derive(Debug, Default)]
pub(crate) struct Loud {
    now: Option<f32>,
    ys: Vec<f32>,
    /// La premiere ligne d'ecran de la surface, par colonne.
    tops: Vec<i32>,
}

impl Loud {
    pub fn advance(&mut self, e: &Env) -> bool {
        let Some(i) = e.on.first() else {
            return self.now.take().is_some();
        };
        let m = if i.ana.mute() {
            NONE_DB
        } else {
            i.src.momentary()
        };
        let a = match self.now {
            Some(v) if !e.fresh => v + (m - v) * (e.dt * 14.0).min(1.0),
            _ => m,
        };
        let moved = self
            .now
            .is_none_or(|v| (v - a).abs() > 0.01 && v.max(a) > NOTHING);
        self.now = Some(a);
        // La courbe glisse tant qu'il y reste du son.
        moved || e.fresh || (i.ana.new > 0 && !i.src.at_rest())
    }

    pub fn draw(&mut self, p: &mut Pen, r: IRect, e: &Env, cur: Option<(f32, f32)>) {
        let s = p.s;
        p.block(r.x, r.y, r.w, r.h, p.k.bg);
        let (x0, y0) = (r.x as f32, r.y as f32);
        let (w, h) = (r.w as f32 / s, r.h as f32 / s);
        let low = h < 104.0;
        let big = if w < 240.0 || low { 26.0 } else { 34.0 };
        let top = if low {
            ((h - 24.0 - big) * 0.5).max(0.0) + 22.0
        } else {
            28.0
        };
        let at = |x: f32, y: f32| (x0 + x * s, y0 + y * s);
        let now = Txt::new().db(self.now.unwrap_or(NONE_DB), NOTHING);
        let f = p.font(big, 300);
        let (x, y) = at(12.0, top + big * 0.55);
        let tw = p.say(f, x, y, now.as_str(), p.k.hi, Align::Left);
        let (dim, text) = (p.k.dim, p.k.text);
        p.small(
            x + tw + 6.0 * s,
            y0 + (top + big * 0.78) * s,
            "LUFS",
            dim,
            Align::Left,
        );
        // Les trois mesures : dessous, ou a droite quand c'est bas.
        let (cx, cy, cw) = if low {
            let c = 12.0 + tw / s + 44.0;
            (c, top + 4.0, ((w - c - 8.0) / 3.0).min(56.0))
        } else {
            (12.0, top + big + 18.0, (w - 24.0) / 3.0)
        };
        if cw >= 34.0 {
            let v = match e.on.first() {
                Some(i) => [i.src.short(), i.src.integrated(), i.src.peak_db()],
                None => [NONE_DB; 3],
            };
            for (k, (n, v)) in ["Short", "Total", "Peak"].iter().zip(v).enumerate() {
                let (x, y) = at(cx + k as f32 * cw, cy);
                p.small(x, y, n, dim, Align::Left);
                let hot = k == 2 && v > -1.0;
                let f = p.font(12.0, 600);
                let t = Txt::new().db(v, NOTHING);
                let c = if hot { p.k.warn } else { text };
                p.say(f, x, y + 15.0 * s, t.as_str(), c, Align::Left);
            }
        }
        let gy = cy + 32.0;
        let gh = h - gy - 8.0;
        if gh <= 20.0 || low {
            return;
        }
        // La cible est a un tiers du haut.
        let hi = e.target + 8.0;
        let yy = |v: f32| y0 + (gy + gh * ((hi - v) / 24.0).clamp(0.0, 1.0)) * s;
        let hair = p.hair();
        let lines = [6.0, 12.0, 18.0].map(|d| yy(hi - d).round() as i32);
        for y in lines {
            p.block(r.x, y, r.w, hair, p.k.grid);
        }
        let ty = yy(e.target);
        if let Some(i) = e.on.first() {
            let n = r.w as usize;
            self.ys.clear();
            self.ys.extend((0..n).map(|x| {
                let b = (1.0 - (x as f32 + 0.5) / n as f32) * SPAN;
                let (j, t) = (b as usize, b.fract());
                let (a, b) = (i.src.momentary_at(j), i.src.momentary_at(j + 1));
                yy(a.max(-99.0) * (1.0 - t) + b.max(-99.0) * t)
            }));
            // La surface laisse voir le quadrillage : deux fonds, deux tons.
            let foot = (y0 + (gy + gh) * s).round() as i32;
            let c = light(i.c, 0.18);
            let (bg, grid) = (solid(p.k.bg), solid(p.k.grid));
            self.tops.clear();
            self.tops
                .extend(self.ys.iter().map(|y| (y - 0.5).ceil() as i32));
            let mut px = p.cv.pixels();
            for y in (y0 + gy * s) as i32..foot {
                if let Some((x, row)) = px.row(r.x, r.right(), y) {
                    let a = (x - r.x) as usize;
                    let on = lines.iter().any(|l| (*l..*l + hair).contains(&y));
                    let base = if on { grid } else { bg };
                    let full = over(base, c);
                    for (d, t) in row.iter_mut().zip(&self.tops[a..]) {
                        *d = if y >= *t { full } else { base };
                    }
                }
            }
            let c = Curve {
                y: &self.ys,
                x0: x0 + 0.5,
                dx: 1.0,
            };
            c.stroke(&mut px, r.x, r.right(), 1.5 * p.u, i.c, 1.0, None);
        }
        let y = ty.round();
        p.cv.dash_h(x0, x0 + r.w as f32, y, 4.0 * s, 4.0 * s, p.k.hi.fade(0.55));
        let right = r.right() as f32;
        let tag = p.k.deep.fade(0.94);
        rrect(
            p.cv,
            right - 34.0 * s,
            y - 8.0 * s,
            30.0 * s,
            16.0 * s,
            3.0 * s,
            tag,
        );
        let t = Txt::new().fmt(format_args!("−{:.0}", -e.target));
        p.small(right - 8.0 * s, y + 0.5 * s, t.as_str(), text, Align::Right);
        // Sous la souris : la sonie de cet instant.
        if let (Some((x, y)), Some(i)) = (cur, e.on.first()) {
            if y > gy * s {
                let b = (1.0 - x / r.w as f32).clamp(0.0, 1.0) * SPAN;
                let v = i.src.momentary_at(b as usize);
                let t = Txt::new().db(v, NOTHING).add(" LUFS");
                p.veil(
                    r.x + x as i32,
                    r.y + (gy * s) as i32,
                    hair,
                    (gh * s) as i32,
                    p.k.hi.fade(0.5),
                );
                let end = x > r.w as f32 - 90.0 * s;
                let (d, al) = if end {
                    (-8.0, Align::Right)
                } else {
                    (8.0, Align::Left)
                };
                p.read(x0 + x + d * s, y0 + (gy + 8.0) * s, t.as_str(), p.k.hi, al);
            }
        }
    }
}
