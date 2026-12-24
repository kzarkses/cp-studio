//! Le champ : chaque frequence, ou elle penche entre les deux oreilles. Une
//! lumiere par raie, plus large quand elle est forte.

use cp_gfx::text::Align;
use cp_gfx::{Color, IRect};

use super::{Env, Pen};
use crate::px::{Trace, light};
use crate::tone::{F1, TICKS, Txt, db, hue_of, hz_at, tilt, x_of};

/// Le plus grand cote de la trace (px).
const MAX: f32 = 900.0;

#[derive(Debug, Default)]
pub(crate) struct Field {
    t: Trace,
    /// Les raies lues : leur rang, leur hauteur (0..1), leur pente, leur
    /// couleur.
    rows: Vec<(usize, f32, f32, Color)>,
    of: Option<(usize, u64, bool, Color)>,
}

fn margins(h: f32) -> (f32, f32) {
    let top = if h < 90.0 { 8.0 } else { 24.0 };
    (top, h - top - if h < 90.0 { 4.0 } else { 18.0 })
}

impl Field {
    pub fn advance(&mut self, e: &Env, w: i32, h: i32) -> bool {
        let (cw, ch) = (w as f32 / e.s, h as f32 / e.s);
        let k = (MAX / cw.max(ch)).min(1.0);
        self.t
            .resize((cw * k).round() as i32, (ch * k).round() as i32);
        if e.fresh {
            self.t.clear();
        }
        let lit = !self.t.dark();
        let k60 = (e.dt * 7.0).clamp(0.0, 0.5);
        self.t.fade(256 - (k60 * 256.0) as u32);
        if let Some(i) =
            e.on.first()
                .filter(|i| !i.ana.mute() && !i.ana.short.silent)
        {
            let sp = &i.ana.short;
            let of = Some((sp.n, i.src.srate().to_bits(), e.note, i.c));
            if sp.n > 0 && self.of != of {
                self.of = of;
                self.rows.clear();
                let hz = i.src.srate() as f32 / sp.n as f32;
                let mut b = 3usize;
                while (b as f32) * hz <= F1 && b + 1 < sp.a.len() {
                    let f = b as f32 * hz;
                    let c = if e.note { hue_of(f) } else { i.c };
                    self.rows.push((b, 1.0 - x_of(f), tilt(f), c));
                    b += match b {
                        0..200 => 1,
                        200..700 => 3,
                        _ => 6,
                    };
                }
            }
            // La lumiere d'une image a sa duree : la meme a 30 et a 144
            // images par seconde.
            let gain = if e.fresh { 3.0 } else { (e.dt * 36.0).min(2.0) };
            // En grand, l'image s'etale : ses lumieres sont plus larges, et
            // les faibles plus fortes (les fortes satureraient en blanc).
            let side = cw.min(ch) * e.s / e.u;
            let far = ((side - 340.0) / 300.0).clamp(0.0, 1.0);
            let z = cw.min(ch) / 300.0 * k * (1.0 + 0.4 * far);
            let (tw, th) = (self.t.w as f32, self.t.h as f32);
            let (top, hh) = margins(ch);
            for &(b, y, tl, c) in &self.rows {
                let a = sp.a[b].max(sp.a[b + 1]);
                let d = ((db(a) + tl + 46.0) / 40.0).clamp(0.0, 1.0);
                if d < 0.12 || y < 0.0 {
                    continue;
                }
                let x = 0.5 + (sp.pan[b] * 1.15).clamp(-1.0, 1.0) * (0.5 - 22.0 / cw);
                let y = (top + hh * y) / ch;
                let up = 1.0 + 2.0 * far * (1.0 - d);
                let c = light(c, (0.05 + 0.22 * d) * gain * up);
                self.t.disc(x * tw, y * th, (1.0 + 9.0 * d * d) * z, c);
            }
        }
        lit || !self.t.dark() || e.fresh
    }

    pub fn draw(&mut self, p: &mut Pen, r: IRect, e: &Env, cur: Option<(f32, f32)>) {
        let s = p.s;
        let bg = if e.show { p.k.deep } else { p.k.bg };
        p.block(r.x, r.y, r.w, r.h, bg);
        let (x0, y0) = (r.x as f32, r.y as f32);
        let (w, h) = (r.w as f32, r.h as f32);
        let (top, hh) = margins(h / s);
        let (top, hh) = (top * s, hh * s);
        let hair = p.hair();
        let mid = (x0 + w * 0.5).round() as i32;
        p.block(mid, (y0 + top) as i32, hair, hh as i32, p.k.grid);
        for (f, t) in TICKS {
            if t.is_empty() {
                continue;
            }
            let y = (y0 + top + hh * (1.0 - x_of(f))).round();
            let x = (20.0 * s) as i32;
            p.block(
                r.x + x,
                y as i32,
                r.w - x - (6.0 * s) as i32,
                hair,
                p.k.grid,
            );
            p.small(x0 + 4.0 * s, y - 7.0 * s, t, p.k.dim, Align::Left);
        }
        if h > 90.0 * s {
            let y = y0 + h - 9.0 * s;
            p.small(x0 + 22.0 * s, y, "L", p.k.dim, Align::Left);
            p.small(x0 + w - 8.0 * s, y, "R", p.k.dim, Align::Right);
        }
        self.t.draw(&mut p.cv.pixels(), r);
        if let Some((x, y)) = cur.filter(|c| c.1 >= top && c.1 <= top + hh) {
            let f = hz_at(1.0 - (y - top) / hh);
            p.veil(r.x, r.y + y as i32, r.w, hair, p.k.hi.fade(0.45));
            let side = ((x / w - 0.5) / (0.5 - 22.0 * s / w)).clamp(-1.0, 1.0) * 100.0;
            let mut t = Txt::new().note(f).add("   ").hz(f).add("   ");
            t = match side.round() as i32 {
                0 => t.add("C"),
                v if v < 0 => t.fmt(format_args!("L{}", -v)),
                v => t.fmt(format_args!("R{v}")),
            };
            let dy = if y < 40.0 * s { 11.0 } else { -9.0 };
            p.read(
                x0 + 24.0 * s,
                y0 + y + dy * s,
                t.as_str(),
                p.k.hi,
                Align::Left,
            );
        }
    }
}
