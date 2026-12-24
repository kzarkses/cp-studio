//! Les notes : six octaves en spirale, une couleur par note, l'accord au
//! milieu.

use std::f32::consts::{FRAC_PI_2, TAU};

use cp_gfx::IRect;
use cp_gfx::text::Align;

use super::{Env, Pen};
use crate::ana::Bin;
use crate::px::{glow, light, line};
use crate::tone::{NOTES, Txt, chord_of, db, hz_of, note_color};

/// La note du centre, les octaves, les points par octave.
const LOW: f32 = 24.0;
const PER: usize = 48;
const N: usize = 6 * PER;
/// Un accord change quand il a tenu ce temps (s).
const HOLD: f32 = 0.09;

type Chord = Option<(usize, &'static str)>;

#[derive(Debug, Default)]
pub(crate) struct NotesView {
    v: Vec<f32>,
    /// Les niveaux du moment (dB), pour la lecture.
    db: Vec<f32>,
    ch: [f32; 12],
    name: Chord,
    next: Chord,
    held: f32,
    bins: Vec<Bin>,
    of: (usize, u64),
    turn: Vec<(f32, f32)>,
}

/// Le centre et les rayons de la spirale.
struct Geo {
    cx: f32,
    cy: f32,
    r: f32,
    r0: f32,
}

/// La taille des lettres autour d'une spirale de rayon `r` (a 100 %).
fn letter(r: f32) -> f32 {
    (r / 18.0).clamp(11.0, 20.0)
}

fn geo(r: IRect, s: f32) -> Geo {
    let (w, h) = (r.w as f32, r.h as f32);
    let low = h < 190.0 * s;
    let dy = if low { 0.0 } else { 6.0 };
    let rad = (w * 0.5).min(h * 0.5 - dy * s) - 16.0 * s;
    // En grand, les lettres sont plus hautes : elles doivent tenir aussi.
    let rad = (rad - (letter(rad / s) - 11.0) * 1.3 * s).max(10.0);
    // Basse, les lettres montent a la hauteur du nom de la vue : la spirale
    // se pousse a droite.
    let side = (78.0 * s + rad * 0.5).min(w - rad - 20.0 * s);
    let cx = if low { side.max(w * 0.5) } else { w * 0.5 };
    Geo {
        cx: r.x as f32 + cx,
        cy: r.y as f32 + h * 0.5 + dy * s,
        r: rad,
        r0: rad * 0.3,
    }
}

impl Geo {
    fn at(&self, i: usize, turn: &[(f32, f32)]) -> (f32, f32) {
        let r = self.r0 + (self.r - self.r0) * (i as f32 / N as f32);
        let (c, s) = turn[i % PER];
        (self.cx + c * r, self.cy + s * r)
    }
}

impl NotesView {
    pub fn advance(&mut self, e: &Env) -> bool {
        if self.v.is_empty() || e.fresh {
            self.v = vec![0.0; N];
            self.db = vec![-140.0; N];
            self.ch = [0.0; 12];
            (self.name, self.next, self.held) = (None, None, 0.0);
            self.turn = (0..PER)
                .map(|i| {
                    let a = i as f32 / PER as f32 * TAU - FRAC_PI_2;
                    (a.cos(), a.sin())
                })
                .collect();
        }
        let mut ch = [0.0f32; 12];
        let (mut low, mut low_a) = (0, 0.0);
        let mut moved = e.fresh;
        let at_once = e.fresh;
        let up = if at_once { 1.0 } else { (e.dt * 16.0).min(1.0) };
        let dn = if at_once { 1.0 } else { (e.dt * 6.0).min(1.0) };
        let live =
            e.on.first()
                .filter(|i| !i.ana.mute() && !i.ana.long.silent && i.ana.long.n > 0);
        if let Some(i) = live {
            let of = (i.ana.long.n, i.src.srate().to_bits());
            if self.of != of {
                self.of = of;
                self.bins = (0..N)
                    .map(|k| {
                        let f = hz_of(LOW + k as f32 * 12.0 / PER as f32);
                        Bin::new(f * 0.993, f * 1.007, of.0, i.src.srate())
                    })
                    .collect();
            }
        }
        for k in 0..N {
            let m = LOW + k as f32 * 12.0 / PER as f32;
            let a = live.map_or(0.0, |i| self.bins[k].read(&i.ana.long.a));
            let l = db(a);
            self.db[k] = l;
            // La pente : 2,4 dB par octave autour du do du milieu.
            let d = ((l + 2.4 * (m - 59.96) / 12.0 + 50.0) / 36.0).clamp(0.0, 1.0);
            let v = &mut self.v[k];
            let q = *v + (d - *v) * if d > *v { up } else { dn };
            moved |= (q - *v).abs() > 0.002 && q.max(*v) >= 0.08;
            *v = if q < 0.004 { 0.0 } else { q };
            if k % 4 == 0 {
                let pc = (m as usize) % 12;
                if (43.0..80.0).contains(&m) {
                    ch[pc] += a;
                }
                if m < 50.0 && a > low_a {
                    (low, low_a) = (pc, a);
                }
            }
        }
        let k = if at_once { 1.0 } else { (e.dt * 7.0).min(1.0) };
        for (s, c) in self.ch.iter_mut().zip(ch) {
            let d = (c - *s) * k;
            moved |= d.abs() > 2e-4;
            *s = if *s + d < 1e-5 { 0.0 } else { *s + d };
        }
        let nm = chord_of(&self.ch, low);
        if nm != self.next {
            (self.next, self.held) = (nm, 0.0);
        }
        self.held += e.dt;
        if self.name != self.next && (self.held > HOLD || at_once || self.name.is_none()) {
            self.name = self.next;
            moved = true;
        }
        moved || self.name != self.next
    }

    #[cfg(test)]
    pub fn name(&self) -> Chord {
        self.name
    }

    pub fn draw(&mut self, p: &mut Pen, r: IRect, e: &Env, cur: Option<(f32, f32)>) {
        let s = p.s;
        p.block(r.x, r.y, r.w, r.h, if e.show { p.k.deep } else { p.k.bg });
        if self.turn.is_empty() {
            return;
        }
        let g = geo(r, s);
        {
            let mut px = p.cv.pixels();
            let lw = s.max(1.0);
            let mut a = g.at(0, &self.turn);
            for i in 1..=N {
                let b = g.at(i, &self.turn);
                line(&mut px, a, b, lw, p.k.spiral, 1.0);
                a = b;
            }
            let q = g.r / 150.0;
            for (i, &v) in self.v.iter().enumerate() {
                if v < 0.08 {
                    continue;
                }
                let (x, y) = g.at(i, &self.turn);
                let c = note_color((i + 2) / 4 % 12);
                glow(&mut px, x, y, (4.0 + 16.0 * v * v) * q, light(c, 0.13 * v));
                glow(
                    &mut px,
                    x,
                    y,
                    (0.8 + 4.0 * v * v) * q,
                    light(c, 0.25 + 0.7 * v),
                );
            }
        }
        // Les douze noms, autour ; celles qui sonnent prennent leur couleur.
        let top = self.ch.iter().copied().fold(0.0f32, f32::max);
        // Au silence, les lettres s'eteignent avec le son.
        let live = (top * 250.0).min(1.0);
        let fs = letter(g.r / s);
        if g.r > 40.0 * s {
            for (k, n) in NOTES.iter().enumerate() {
                let v = (self.ch[k] / top.max(1e-6)).clamp(0.0, 1.0) * live;
                let (c, sn) = self.turn[k * 4];
                let on = v > 0.45;
                let ink = if on { note_color(k) } else { p.k.faint };
                let f = p.font(fs, if on { 700 } else { 400 });
                let x = g.cx + c * (g.r + fs * 0.85 * s);
                let y = g.cy + sn * (g.r + fs * 0.75 * s);
                p.say(f, x, y, n, ink.fade(0.4 + 0.6 * v), Align::Center);
            }
        }
        if let Some((root, q)) = self.name {
            let t = Txt::new().add(NOTES[root]).add(q);
            let f = p.font((g.r0 / s * 0.62).clamp(12.0, 60.0), 600);
            p.say(f, g.cx, g.cy, t.as_str(), p.k.hi, Align::Center);
        }
        if let Some((x, y)) = cur {
            // Le point de la spirale le plus proche.
            let (x, y) = (r.x as f32 + x, r.y as f32 + y);
            let near = (0..N)
                .map(|i| {
                    let (a, b) = g.at(i, &self.turn);
                    (i, (a - x).powi(2) + (b - y).powi(2))
                })
                .min_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((i, d)) = near.filter(|n| n.1 < (14.0 * s).powi(2)) {
                let _ = d;
                let f = hz_of(LOW + i as f32 * 12.0 / PER as f32);
                // Deux lignes : une seule irait sous les lettres du bas.
                let t = Txt::new().hz(f).add("   ").db(self.db[i], -90.0);
                let (px, py) = g.at(i, &self.turn);
                glow(&mut p.cv.pixels(), px, py, 3.0 * s, light(p.k.hi, 0.8));
                let y = r.bottom() as f32 - 10.0 * s;
                let t = t.add(" dB");
                let x = r.x as f32 + 8.0 * s;
                p.read(x, y, t.as_str(), p.k.hi, Align::Left);
                let t = Txt::new().note(f);
                p.read(x, y - 15.0 * s, t.as_str(), p.k.hi, Align::Left);
            }
        }
    }
}
