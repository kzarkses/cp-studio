//! Le spectre : une surface par source, ses cretes qui retombent, et ou deux
//! sources se genent.

use cp_gfx::text::Align;
use cp_gfx::{Color, IRect};

use super::{Env, Pen};
use crate::px::{Bands, Curve, add, light, mix, solid};
use crate::tone::{FLOOR, NB, TICKS, Txt, hz_at, x_of};

#[derive(Debug, Default)]
pub(crate) struct Spectrum {
    /// La gene, par bande (0..1), et ou se tient son nom (0..1 de l'axe).
    clash: Vec<f32>,
    name: Option<(f32, f32)>,
    /// Combien le nom se voit.
    show: f32,
    cols: Bands,
}

/// La hauteur d'un niveau : de 0 (4 % au-dessus de 0 dB) a `h` (-66 dB).
fn y_db(d: f32, h: f32) -> f32 {
    h * (1.0 - ((d + 66.0) / 66.0).clamp(0.0, 1.04))
}

/// Le trait vertical d'un repere, et ce qu'il dit.
pub(super) fn scale(p: &mut Pen, x: i32, w: i32, y: i32, h: i32) {
    let (s, c) = (p.s, p.k.dim);
    for (f, t) in TICKS {
        if !t.is_empty() {
            let u = x as f32 + (x_of(f) * w as f32).round();
            p.small(u + 3.0 * s, (y + h) as f32 - 7.0 * s, t, c, Align::Left);
        }
    }
}

impl Spectrum {
    pub fn advance(&mut self, e: &Env, w: i32) -> bool {
        if self.clash.is_empty() || e.fresh {
            self.clash.clear();
            self.clash.resize(NB, 0.0);
            self.name = None;
            self.show = 0.0;
        }
        let mut moved = e.fresh || e.on.iter().any(|i| i.ana.moved);
        if let [a, b] = e.on {
            // Forts tous les deux, au meme endroit.
            let k = if e.still { 1.0 } else { (e.dt * 4.0).min(1.0) };
            let (mut top, mut at) = (0.0, 0);
            for (i, c) in self.clash.iter_mut().enumerate() {
                let (a, b) = (a.ana.bands.peak[i], b.ana.bands.peak[i]);
                let v = ((a.min(b) + 34.0) / 14.0).clamp(0.0, 1.0)
                    * ((14.0 - (a - b).abs()) / 8.0).clamp(0.0, 1.0);
                let d = (v - *c) * k;
                moved |= d.abs() > 0.002;
                *c = if v == 0.0 && *c < 0.004 { 0.0 } else { *c + d };
                if *c > top {
                    (top, at) = (*c, i);
                }
            }
            if top > 0.25 {
                let x = (at as f32 + 0.5) / NB as f32;
                let (lo, hi) = (44.0 * e.s / w as f32, 1.0 - 60.0 * e.s / w as f32);
                let u = x.min(hi).max(lo);
                let u0 = self.name.map_or(u, |n| n.0);
                let k = (e.dt * 5.0).min(1.0);
                self.name = Some((u0 + (u - u0) * k, hz_at(x)));
            }
            self.show = if top > 0.25 {
                ((top - 0.25) * 8.0).min(1.0)
            } else {
                0.0
            };
        }
        moved
    }

    pub fn draw(&mut self, p: &mut Pen, r: IRect, e: &Env, cur: Option<(f32, f32)>) {
        let s = p.s;
        let (w, h) = (r.w as f32, r.h as f32);
        let top = (24.0 * s).round();
        // Le bas de l'echelle est au-dessus des legendes.
        let hh = h - 16.0 * s - top;
        let (bg, grid) = (solid(p.k.bg), solid(p.k.grid));
        p.block(r.x, r.y, r.w, top as i32, p.k.bg);
        // Les deux premieres sources, colonne par colonne.
        let two = e.on.len() > 1;
        let mut ys = [[0.0f32; NB]; 2];
        let mut fills = [0u32; 2];
        // Tout au plancher : la courbe s'efface au lieu d'y trainer.
        let mut seen = [0.0f32; 2];
        for (k, i) in e.on.iter().take(2).enumerate() {
            for (y, b) in ys[k].iter_mut().zip(&i.ana.bands.b) {
                *y = r.y as f32 + top + y_db(*b, hh);
            }
            let m = i.ana.bands.peak.iter().copied().fold(FLOOR, f32::max);
            seen[k] = ((m - FLOOR) / 6.0).min(1.0);
            fills[k] = light(i.c, seen[k] * if two { 0.2 } else { 0.24 });
        }
        let dx = w / NB as f32;
        let curve = |y: &'_ [f32; NB], x: f32| {
            Curve {
                y,
                x0: r.x as f32 + 0.5 * dx,
                dx,
            }
            .at(x)
        };
        self.cols.reset(r.w as usize, bg);
        let warn = solid(p.k.warn);
        let hair = p.hair();
        let mut ticks = [-1i32; TICKS.len()];
        for (t, (f, _)) in ticks.iter_mut().zip(TICKS) {
            *t = (x_of(f) * w).round() as i32;
        }
        for x in 0..r.w {
            let xc = (r.x + x) as f32 + 0.5;
            let i = x as usize;
            for k in 0..e.on.len().min(2) {
                self.cols.top[k][i] = curve(&ys[k], xc).round() as i32;
                self.cols.bot[k][i] = r.bottom();
            }
            let line = ticks.iter().any(|t| (*t..*t + hair).contains(&x));
            self.cols
                .color(i, if line { grid } else { bg }, fills[0], fills[1]);
            if two {
                let c = self
                    .clash
                    .get(x as usize * NB / r.w as usize)
                    .copied()
                    .unwrap_or(0.0);
                if c > 0.03 {
                    let k = (c * 0.34 * 256.0) as u32;
                    for v in &mut self.cols.c {
                        v[i] = mix(v[i], warn, k);
                    }
                }
            }
        }
        {
            let mut px = p.cv.pixels();
            self.cols.draw(&mut px, r.x, r.y + top as i32, r.bottom());
            // Les niveaux : le meme gris, ajoute.
            let up = |a: Color, b: Color| a.r.saturating_sub(b.r) as u32;
            let g = up(p.k.grid, p.k.bg) * 0x0001_0101 * 4 / 5;
            for d in [-48.0, -36.0, -24.0, -12.0] {
                let y = r.y + (top + y_db(d, hh)).round() as i32;
                for y in y..y + hair {
                    if let Some((_, row)) = px.row(r.x, r.right(), y) {
                        for v in row {
                            *v = add(*v, g & 0x00FF_FFFF);
                        }
                    }
                }
            }
            for (k, i) in e.on.iter().take(2).enumerate() {
                let mut pk = [0.0f32; NB];
                for (y, b) in pk.iter_mut().zip(&i.ana.bands.peak) {
                    *y = r.y as f32 + top + y_db(*b, hh);
                }
                let x0 = r.x as f32 + 0.5 * dx;
                let c = Curve { y: &pk, x0, dx };
                c.stroke(&mut px, r.x, r.right(), p.u, i.c, 0.42 * seen[k], None);
                let c = Curve { y: &ys[k], x0, dx };
                c.stroke(&mut px, r.x, r.right(), 1.6 * p.u, i.c, seen[k], None);
            }
        }
        scale(p, r.x, r.w, r.y, r.h);
        if let (true, Some((u, f)), true) = (two, self.name, self.show > 0.0) {
            let t = Txt::new().hz(f);
            let c = p.k.warn.fade(self.show);
            let (x, y) = (r.x as f32 + u * w, r.y as f32 + top + 9.0 * s);
            p.read(x, y, t.as_str(), c, Align::Center);
        }
        if let Some((x, _)) = cur {
            let x = x.clamp(0.0, w - 1.0);
            let u = x / w;
            let f = hz_at(u);
            p.veil(
                r.x + x as i32,
                r.y + top as i32,
                hair,
                r.h - top as i32,
                p.k.hi.fade(0.5),
            );
            let mut t = Txt::new().note(f).add("   ").hz(f);
            for (k, i) in e.on.iter().take(2).enumerate() {
                let v = i.ana.bands.true_db(u);
                t = t.add(if k == 0 { "   " } else { " / " }).db(v, -90.0);
            }
            if !e.on.is_empty() {
                t = t.add(" dB");
            }
            let right = x > w - 170.0 * s;
            let (dx, al) = if right {
                (-8.0, Align::Right)
            } else {
                (8.0, Align::Left)
            };
            let y = (top + 24.0 * s).min(h - 8.0 * s);
            p.read(
                r.x as f32 + x + dx * s,
                r.y as f32 + y,
                t.as_str(),
                p.k.hi,
                al,
            );
        }
    }
}

/// Le plancher des bandes est le bas de l'echelle.
const _: () = assert!(FLOOR == -66.0);
