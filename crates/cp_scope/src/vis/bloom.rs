//! La fleur : le spectre en cercle, dont l'image d'avant grandit et tourne
//! sous la neuve. La grosse caisse la pousse.

use std::f32::consts::{FRAC_PI_2, PI};

use cp_gfx::IRect;

use super::{Env, Pen};
use crate::px::{Trace, light};
use crate::tone::{NB, hsl};

/// Les traits d'un cote.
const N: usize = 130;
/// La plus grande largeur calculee (px), et sa part de l'ecran.
const MAX_W: f32 = 640.0;
const PART: f32 = 0.75;

#[derive(Debug, Default)]
pub(crate) struct Bloom {
    t: Trace,
    kick: f32,
    turn: f32,
    /// Vers le prochain « un de moins » (trente par seconde).
    dim: f32,
}

impl Bloom {
    fn step(&mut self, e: &Env, b: &[f32; NB], c: cp_gfx::Color, kick: f32, dt: f32) {
        let zoom = 1.0 + dt * (0.55 + kick * 0.9);
        self.dim += dt * 30.0;
        let dim = self.dim >= 0.99;
        if dim {
            self.dim = (self.dim - 1.0).clamp(0.0, 1.0);
        }
        self.t.bloom(zoom, dt * 0.16, (-dt * 1.5).exp(), dim);
        self.turn += dt * 0.12;
        let level = |v: f32| ((v + 56.0) / 56.0).clamp(0.0, 1.0);
        // Sans son, rien ne nait : la fleur s'eteint.
        let live = (b.iter().copied().fold(-140.0, f32::max) + 56.0) / 12.0;
        let live = live.clamp(0.0, 1.0) * (dt * 32.0).min(2.0);
        if live <= 0.0 {
            return;
        }
        let (w, h) = (self.t.w as f32, self.t.h as f32);
        let m = w.min(h);
        let (r, a) = (m * (0.13 + 0.07 * kick), m * 0.2);
        let lw = (m / 300.0).max(1.4);
        for side in [1.0f32, -1.0] {
            let mut last = None;
            for i in 0..=N {
                let t = i as f32 / N as f32;
                let j = ((t * (NB - 20) as f32).round() as usize + 6).min(NB - 1);
                let l = level(b[j]);
                let an = -FRAC_PI_2 + side * t * PI + self.turn.sin() * 0.25;
                let d = r + a * l * l;
                let p = (w * 0.5 + an.cos() * d, h * 0.5 + an.sin() * d);
                if let Some(q) = last {
                    let ink = if e.note {
                        let hue = (self.turn * 160.0 + 165.0 + t * 250.0) % 360.0;
                        light(hsl(hue, 0.85, 0.58), (0.1 + 0.62 * l) * live)
                    } else {
                        light(c, (0.12 + 0.6 * l) * live)
                    };
                    self.t.stroke(q, p, lw, ink);
                }
                last = Some(p);
            }
        }
    }

    pub fn advance(&mut self, e: &Env, w: i32, h: i32) -> bool {
        let cw = w as f32 / e.s;
        let k = PART.min(MAX_W / cw) / e.s;
        self.t
            .resize((w as f32 * k).round() as i32, (h as f32 * k).round() as i32);
        if e.fresh {
            self.t.clear();
            self.kick = 0.0;
        }
        let Some(i) = e.on.first() else {
            self.t.clear();
            return e.fresh;
        };
        let lit = !self.t.dark();
        if e.still && e.fresh {
            for _ in 0..90 {
                self.step(e, &i.ana.bands.b, i.c, i.src.thump(), 1.0 / 40.0);
            }
        } else if e.dt > 0.0 {
            let k = if i.ana.mute() {
                0.0
            } else {
                i.src.thump().min(1.2)
            };
            self.kick += (k - self.kick) * (e.dt * 18.0).min(1.0);
            self.step(e, &i.ana.bands.b, i.c, self.kick, e.dt);
        }
        lit || !self.t.dark() || e.fresh
    }

    pub fn draw(&mut self, p: &mut Pen, r: IRect, _: &Env) {
        p.block(r.x, r.y, r.w, r.h, p.k.deep);
        self.t.draw(&mut p.cv.pixels(), r, true);
    }
}
