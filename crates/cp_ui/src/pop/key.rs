//! Le panneau d'une ecoute (la maquette `SideChain.dc.html`) : un effet
//! ecoute une autre piste, voici ce que cela lui fait.
//!
//! - En haut, la piste ecoutee et l'effet ; l'oreille (n'entendre que ce
//!   qu'il ecoute), la corbeille, la croix.
//! - Apres un cable lache sur une case vide, les recettes : elles remplacent
//!   l'effet.
//! - Le dessin d'une mesure : ce qu'il entend, ce que son bouton en fait ;
//!   un point a tirer (de haut en bas combien, de cote combien de temps).
//! - MOVES, trois boutons, HEARS, FROM ; pour un effet d'un autre editeur,
//!   le niveau de l'envoi et un bouton qui ouvre sa fenetre.
//!
//! Le panneau ne sait rien de REAPER ni des effets : on lui donne des
//! [`KeyData`], il rend des [`KeyOut`]. Il se redessine quand elles changent
//! (la tete de lecture, un bouton tourne ailleurs).

use cp_gfx::path::Path;
use cp_gfx::text::{Align, TextCache};
use cp_gfx::{Canvas, Color, hex};

use super::quick::{G_TRASH, G_X, draw_ear, glyph_ui};
use super::{Out, Pal, R, body, put, shadow};
use crate::paint::{Corners, Dial, rline, rline_c, rrect, rrect_c};
use crate::tokens::{Role, shift};
use crate::{Button, Ev, IconCache, Mods, Theme, Tokens, vk};

pub use super::quick::Glyph;

/// Une recette : elle remplace l'effet par un des notres, deja branche.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeyRecipe {
    pub label: &'static str,
    pub glyph: Glyph,
    pub tip: &'static str,
}

/// Un bouton du panneau : sa place (0..1), son defaut, ce qu'il lit.
#[derive(Clone, Debug, PartialEq)]
pub struct KeyKnob {
    pub label: &'static str,
    pub v: f64,
    pub def: f64,
    /// L'arc part du milieu (un reglage des deux cotes).
    pub bip: bool,
    /// Ctrl+clic le retourne ([`KeyOut::Flip`]).
    pub flip: bool,
    pub text: String,
}

/// Le dessin d'une mesure.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct KeyPlot {
    /// Ce qu'il entend, 0..1, regulierement sur la mesure.
    pub heard: Vec<f32>,
    /// Ce qu'il en fait, 0 (en bas) .. 1 (en haut).
    pub reacts: Vec<f32>,
    /// Le point a tirer.
    pub point: (f32, f32),
    /// La tete de lecture, quand le transport joue.
    pub head: Option<f32>,
    /// Il monte quand l'autre piste sonne (tirer vers le haut : plus).
    pub up: bool,
}

/// Tout ce que montre le panneau.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct KeyData {
    pub from: String,
    pub color: Color,
    pub to: String,
    /// L'oreille ; aucune : l'effet n'en a pas.
    pub listen: Option<bool>,
    pub recipes: Vec<KeyRecipe>,
    pub recipe: Option<usize>,
    pub plot: Option<KeyPlot>,
    pub moves: Vec<String>,
    pub mv: Option<usize>,
    /// Combien, puis l'attaque et le relachement (ou le niveau de l'envoi).
    pub knobs: Vec<KeyKnob>,
    /// All, Low, High.
    pub hears: Option<usize>,
    /// Les pistes qu'il peut ecouter, et leur couleur.
    pub froms: Vec<(String, Color)>,
    pub src: Option<usize>,
    /// Un bouton de plus : ouvrir la fenetre du plugin.
    pub open: Option<String>,
}

/// Ce que rend un geste du panneau (il reste ouvert).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum KeyOut {
    Listen(bool),
    /// Retirer l'ecoute et son envoi.
    Remove,
    Recipe(usize),
    Move(usize),
    /// Un bouton (son rang), sa place 0..1 ; `done` : au relachement.
    Knob {
        i: usize,
        v: f64,
        done: bool,
    },
    /// Le point du dessin : combien (le premier bouton) et le relachement
    /// (le troisieme).
    Point {
        amount: f64,
        release: f64,
        done: bool,
    },
    /// L'autre sens : ce qu'elle poussait vers le bas monte, ce qui
    /// s'effacait attend et s'ouvre.
    Flip,
    Band(usize),
    From(usize),
    Open,
}

/// Les bandes ecoutees.
pub const KEY_BANDS: [&str; 3] = ["All", "Low", "High"];

const W: f32 = 284.0;
/// Les rangees de FROM au plus (la molette montre les suivantes).
const FROM_ROWS: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hit {
    None,
    Body,
    Listen,
    Remove,
    Close,
    Recipe(usize),
    Plot,
    Move(usize),
    Knob(usize),
    Band(usize),
    From(usize),
    Open,
}

#[derive(Clone, Copy, Debug)]
struct Drag {
    hit: Hit,
    x: f32,
    y: f32,
    v: f64,
    r: f64,
    moved: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct KeyPan {
    d: KeyData,
    /// Le bord gauche voulu, et l'autre cote s'il n'y tient pas (le bord
    /// droit du panneau).
    left: f32,
    scale: f32,
    pub(crate) card: R,
    hits: Vec<(R, Hit)>,
    plot_r: R,
    from_r: R,
    /// La premiere rangee montree de FROM.
    from_top: usize,
    hover: Hit,
    drag: Option<Drag>,
}

impl KeyPan {
    pub(crate) fn new(d: KeyData, left: f32) -> KeyPan {
        KeyPan {
            d,
            left,
            scale: 1.0,
            card: R::default(),
            hits: Vec::new(),
            plot_r: R::default(),
            from_r: R::default(),
            from_top: 0,
            hover: Hit::None,
            drag: None,
        }
    }

    /// Les donnees relues ; `true` : l'image change.
    pub(crate) fn set(&mut self, d: KeyData) -> bool {
        let ch = d != self.d;
        self.d = d;
        ch
    }

    pub(crate) fn data(&self) -> &KeyData {
        &self.d
    }

    pub(crate) fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// Les colonnes de FROM : autant de noms lisibles qu'il en tient.
    fn cols_of_from(&self) -> usize {
        match self.d.froms.len() {
            n @ 0..=3 => n.max(1),
            4 => 2,
            _ => 3,
        }
    }

    pub(crate) fn layout(&mut self, th: &Theme, w: f32, h: f32, at: (f32, f32)) {
        self.scale = th.scale;
        let s = |v: f32| th.s(v);
        self.hits.clear();
        let (cols, n) = (self.cols_of_from(), self.d.froms.len());
        let rows = n.div_ceil(cols);
        let vis = rows.min(FROM_ROWS);
        self.from_top = self.from_top.min(rows - vis);
        let gap = s(9.0);
        let seg = s(22.0);
        let recipes = !self.d.recipes.is_empty();
        // La hauteur : les rangees qu'il y a.
        let mut bh = s(32.0) + s(9.0) + s(10.0);
        let mut parts = 0;
        let mut add = |v: f32| {
            bh += v;
            parts += 1;
        };
        if recipes {
            add(s(40.0));
        }
        if self.d.plot.is_some() {
            add(s(92.0));
        }
        if !self.d.moves.is_empty() {
            add(seg * self.d.moves.len().div_ceil(4) as f32);
        }
        if !self.d.knobs.is_empty() {
            add(s(70.0));
        }
        if self.d.hears.is_some() {
            add(seg);
        }
        if n > 0 {
            add(seg * vis as f32);
        }
        if self.d.open.is_some() {
            add(s(24.0));
        }
        bh += gap * (parts as f32 - 1.0).max(0.0);
        let m = s(6.0);
        let bw = s(W).min((w - 2.0 * m).max(s(120.0)));
        // A droite de la tranche ; sinon a sa gauche, jamais sur elle tant
        // qu'il y a la place.
        let x = if at.0 + bw <= w - m {
            at.0
        } else {
            self.left - bw
        }
        .clamp(m, (w - bw - m).max(m))
        .round();
        let y = at.1.clamp(m, (h - bh - m).max(m)).round();
        let card = R::new(x, y, bw, bh.min(h - 2.0 * m));
        self.card = card;
        // L'en-tete : l'oreille, la corbeille, la croix.
        let (iw, ih) = (s(24.0), s(22.0));
        let iy = y + s(5.0);
        let mut ix = card.right() - s(5.0) - iw;
        for (show, hit) in [
            (true, Hit::Close),
            // Rien d'ecoute encore : rien a retirer.
            (!self.d.knobs.is_empty(), Hit::Remove),
            (self.d.listen.is_some(), Hit::Listen),
        ] {
            if show {
                self.hits.push((R::new(ix, iy, iw, ih), hit));
                ix -= iw + s(6.0);
            }
        }
        let px = x + s(10.0);
        let pw = bw - s(20.0);
        let mut cy = y + s(32.0) + s(9.0);
        if recipes {
            let g = s(3.0);
            let k = self.d.recipes.len() as f32;
            let rw = ((pw - g * (k - 1.0)) / k).floor();
            for i in 0..self.d.recipes.len() {
                let r = R::new(px + i as f32 * (rw + g), cy, rw, s(40.0));
                self.hits.push((r, Hit::Recipe(i)));
            }
            cy += s(40.0) + gap;
        }
        if self.d.plot.is_some() {
            self.plot_r = R::new(px, cy, pw, s(92.0));
            self.hits.push((self.plot_r, Hit::Plot));
            cy += s(92.0) + gap;
        }
        // Un choix en rangees : `per` parts par rangee, collees.
        let lab = s(48.0);
        let segs = |cy: f32, n: usize, per: usize, i: usize, top: usize| -> R {
            let (row, col) = (i / per, i % per);
            let in_row = per.min(n - row * per);
            let ww = pw - lab;
            let x0 = (ww * col as f32 / in_row as f32).round();
            let x1 = (ww * (col + 1) as f32 / in_row as f32).round();
            R::new(px + lab + x0, cy + (row - top) as f32 * seg, x1 - x0, seg)
        };
        if !self.d.moves.is_empty() {
            let k = self.d.moves.len();
            for i in 0..k {
                self.hits.push((segs(cy, k, 4, i, 0), Hit::Move(i)));
            }
            cy += seg * k.div_ceil(4) as f32 + gap;
        }
        if !self.d.knobs.is_empty() {
            let k = self.d.knobs.len();
            for i in 0..k {
                let kw = pw / k as f32;
                self.hits.push((
                    R::new((px + i as f32 * kw).round(), cy, kw.round(), s(70.0)),
                    Hit::Knob(i),
                ));
            }
            cy += s(70.0) + gap;
        }
        if self.d.hears.is_some() {
            for i in 0..KEY_BANDS.len() {
                self.hits
                    .push((segs(cy, KEY_BANDS.len(), 3, i, 0), Hit::Band(i)));
            }
            cy += seg + gap;
        }
        if n > 0 {
            self.from_r = R::new(px, cy, pw, seg * vis as f32);
            for i in (self.from_top * cols)..n.min((self.from_top + vis) * cols) {
                self.hits
                    .push((segs(cy, n, cols, i, self.from_top), Hit::From(i)));
            }
            cy += seg * vis as f32 + gap;
        }
        if self.d.open.is_some() {
            self.hits.push((R::new(px, cy, pw, s(24.0)), Hit::Open));
        }
    }

    fn hit_at(&self, x: f32, y: f32) -> Hit {
        if !self.card.has(x, y) {
            return Hit::None;
        }
        self.hits
            .iter()
            .find(|(r, _)| r.has(x, y))
            .map_or(Hit::Body, |(_, h)| *h)
    }

    /// Ce qui est sous la souris (un numero : l'infobulle attend qu'il ne
    /// bouge plus), et ce qu'on en dit.
    pub(crate) fn tip(&self) -> Option<(u32, String)> {
        let t = |k: u32, s: &str| Some((k, s.to_string()));
        match self.hover {
            Hit::Listen => t(1, "Hear only what it listens to"),
            Hit::Remove => t(2, "Stop listening: the send goes away with it"),
            Hit::Plot => t(
                3,
                "Drag: up and down how much, sideways how long \u{00b7} Shift: fine \u{00b7} double-click: default",
            ),
            Hit::Recipe(i) => self
                .d
                .recipes
                .get(i)
                .map(|r| (10 + i as u32, r.tip.to_string())),
            Hit::Move(i) => self
                .d
                .moves
                .get(i)
                .map(|m| (20 + i as u32, format!("The other track moves {m}"))),
            Hit::Knob(i) => self.d.knobs.get(i).map(|k| {
                (
                    40 + i as u32,
                    format!(
                        "{} {} \u{00b7} drag, wheel (Shift: fine) \u{00b7} double-click: default{}",
                        k.label,
                        k.text,
                        if k.flip {
                            " \u{00b7} Ctrl+click: the other way"
                        } else {
                            ""
                        }
                    ),
                )
            }),
            Hit::Band(i) => t(
                50 + i as u32,
                [
                    "It hears everything",
                    "It hears only the low end",
                    "It hears only the high end",
                ][i.min(2)],
            ),
            Hit::From(i) => self
                .d
                .froms
                .get(i)
                .map(|f| (60 + i as u32, format!("Listen to {}", f.0))),
            Hit::Open => t(4, "Open the plug-in: its sidechain switch is in there"),
            _ => None,
        }
    }

    /// Un evenement : ce qu'il rend, et si l'image change.
    pub(crate) fn event(&mut self, ev: &Ev) -> (Option<Out>, bool) {
        let key = |k: KeyOut| Some(Out::Key(k));
        match *ev {
            Ev::Move { x, y, mods } => {
                if self.drag.is_some() {
                    return (self.drag_to(x, y, mods, false), true);
                }
                let h = self.hit_at(x, y);
                let ch = h != self.hover;
                self.hover = h;
                (None, ch)
            }
            Ev::Down {
                x, y, b, dbl, mods, ..
            } => {
                let h = self.hit_at(x, y);
                if h == Hit::None {
                    return (Some(Out::Closed), false);
                }
                if b != Button::Left {
                    return (None, false);
                }
                let out = match h {
                    Hit::Close => Some(Out::Closed),
                    Hit::Remove => key(KeyOut::Remove),
                    Hit::Listen => key(KeyOut::Listen(!self.d.listen.unwrap_or(false))),
                    Hit::Recipe(i) => key(KeyOut::Recipe(i)),
                    Hit::Move(i) if self.d.mv != Some(i) => key(KeyOut::Move(i)),
                    Hit::Band(i) if self.d.hears != Some(i) => key(KeyOut::Band(i)),
                    Hit::From(i) if self.d.src != Some(i) => key(KeyOut::From(i)),
                    Hit::Open => key(KeyOut::Open),
                    Hit::Knob(0) | Hit::Plot if mods.ctrl => (self.d.knobs.first())
                        .is_some_and(|k| k.flip)
                        .then_some(Out::Key(KeyOut::Flip)),
                    Hit::Knob(i) if dbl => {
                        let v = self.d.knobs.get(i).map_or(0.0, |k| k.def);
                        key(KeyOut::Knob { i, v, done: true })
                    }
                    Hit::Plot if dbl => {
                        let d = |i: usize| self.d.knobs.get(i).map_or(0.5, |k| k.def);
                        key(KeyOut::Point {
                            amount: d(0),
                            release: d(2),
                            done: true,
                        })
                    }
                    Hit::Knob(_) | Hit::Plot => {
                        let i = if let Hit::Knob(i) = h { i } else { 0 };
                        self.drag = Some(Drag {
                            hit: h,
                            x,
                            y,
                            v: self.d.knobs.get(i).map_or(0.0, |k| k.v),
                            r: self.d.knobs.get(2).map_or(0.0, |k| k.v),
                            moved: false,
                        });
                        None
                    }
                    _ => None,
                };
                (out, true)
            }
            Ev::Up { x, y, mods, .. } => {
                if self.drag.is_none() {
                    return (None, false);
                }
                let out = self.drag_to(x, y, mods, true);
                self.drag = None;
                self.hover = self.hit_at(x, y);
                (out, true)
            }
            Ev::Wheel { x, y, dy, mods, .. } if dy != 0.0 => {
                if let Hit::Knob(i) = self.hit_at(x, y) {
                    let step = if mods.shift { 0.002 } else { 0.02 } * dy.signum() as f64;
                    let v = self.d.knobs.get(i).map_or(0.0, |k| k.v);
                    let v = (v + step).clamp(0.0, 1.0);
                    return (key(KeyOut::Knob { i, v, done: true }), true);
                }
                if self.from_r.has(x, y) {
                    self.from_top = if dy > 0.0 {
                        self.from_top.saturating_sub(1)
                    } else {
                        self.from_top + 1
                    };
                    return (None, true);
                }
                (None, false)
            }
            Ev::Key { vk, .. } if vk == vk::ESCAPE || vk == vk::RETURN => {
                (Some(Out::Closed), false)
            }
            Ev::Leave => {
                let ch = self.hover != Hit::None && self.drag.is_none();
                if ch {
                    self.hover = Hit::None;
                }
                (None, ch)
            }
            _ => (None, false),
        }
    }

    /// Le geste en cours, la souris en (x, y). Relatif et sans saut ; Shift
    /// en route change la finesse.
    fn drag_to(&mut self, x: f32, y: f32, mods: Mods, done: bool) -> Option<Out> {
        let k = self.scale.max(0.1);
        let up = self.d.plot.as_ref().is_none_or(|p| p.up);
        let bip = self.d.knobs.first().is_some_and(|n| n.bip);
        let g = self.drag.as_mut()?;
        let (dx, dy) = ((x - g.x) / k, (y - g.y) / k);
        if !g.moved && dx.abs() + dy.abs() < 2.0 {
            return None;
        }
        g.moved = true;
        (g.x, g.y) = (x, y);
        let fine = if mods.shift { 0.1 } else { 1.0 };
        let out = match g.hit {
            Hit::Knob(i) => {
                g.v = (g.v - dy as f64 * fine / 140.0).clamp(0.0, 1.0);
                KeyOut::Knob { i, v: g.v, done }
            }
            _ => {
                // Toute la course sur les 60 px du dessin (la moitie pour un
                // bouton a deux cotes : son demi-tour y tient).
                let per = if bip { 120.0 } else { 60.0 };
                let d = if up { -dy } else { dy } as f64;
                g.v = (g.v + d * fine / per).clamp(0.0, 1.0);
                g.r = (g.r + dx as f64 * fine / 130.0).clamp(0.0, 1.0);
                KeyOut::Point {
                    amount: g.v,
                    release: g.r,
                    done,
                }
            }
        };
        Some(Out::Key(out))
    }

    // -----------------------------------------------------------------------
    // Le dessin
    // -----------------------------------------------------------------------

    pub(crate) fn draw(
        &self,
        cv: &mut Canvas<'_>,
        p: &Pal,
        text: &mut TextCache,
        icons: &mut IconCache,
    ) {
        let tk = &p.tk;
        let s = |v: f32| tk.s(v);
        let r = self.card;
        shadow(cv, p, r);
        body(cv, p, r);
        let d = &self.d;
        // L'en-tete.
        let hh = s(32.0);
        cv.fill_rect(r.x + 1.0, r.y + hh - 1.0, r.w - 2.0, 1.0, p.line);
        let cy = r.y + hh * 0.5;
        cv.fill_circle(r.x + s(14.0), cy, 4.0 * tk.scale, d.color);
        let f = tk.font(Role::Strong);
        let right = self
            .hits
            .iter()
            .filter(|(_, h)| matches!(h, Hit::Close | Hit::Remove | Hit::Listen))
            .map(|(r, _)| r.x)
            .fold(r.right(), f32::min)
            - s(4.0);
        let mut x = r.x + s(24.0);
        let aw = s(14.0);
        let room = (right - x - aw - s(12.0)).max(0.0);
        let from_w = text.measure_t(f.font, &d.from, f.track);
        let to_w = text.measure_t(f.font, &d.to, f.track);
        // Trop longs : chacun cede en proportion.
        let k = (room / (from_w + to_w).max(1.0)).min(1.0);
        let (from_w, to_w) = ((from_w * k).ceil() + 1.0, (to_w * k).ceil() + 1.0);
        put(
            text,
            cv,
            f,
            x,
            r.y,
            from_w,
            hh,
            &d.from,
            p.bright,
            Align::Left,
        );
        x += from_w + s(6.0);
        let mut ar = Path::new();
        let u = tk.scale;
        ar.move_to(x + u, cy).line_to(x + 12.0 * u, cy);
        ar.move_to(x + 9.0 * u, cy - 3.0 * u)
            .line_to(x + 12.0 * u, cy)
            .line_to(x + 9.0 * u, cy + 3.0 * u);
        cv.stroke_path(&ar, 1.3 * u, p.dim);
        x += aw + s(6.0);
        put(text, cv, f, x, r.y, to_w, hh, &d.to, p.bright, Align::Left);

        for (hr, h) in &self.hits {
            let hot = self.hover == *h;
            match *h {
                Hit::Close | Hit::Remove | Hit::Listen => {
                    let on = *h == Hit::Listen && d.listen == Some(true);
                    let bg = if on {
                        Some(p.accent)
                    } else if hot {
                        Some(p.raised)
                    } else {
                        None
                    };
                    if let Some(bg) = bg {
                        rrect(cv, hr.x, hr.y, hr.w, hr.h, tk.r.ctl, bg);
                    }
                    let c = if on {
                        p.on_accent
                    } else if hot {
                        p.bright
                    } else {
                        p.text
                    };
                    let z = if *h == Hit::Close { s(10.0) } else { s(12.0) };
                    let (gx, gy) = (hr.x + (hr.w - z) * 0.5, hr.cy() - z * 0.5);
                    match h {
                        Hit::Close => glyph_ui(cv, icons, G_X, "", 3.0, gx, gy, z, c),
                        Hit::Remove => glyph_ui(cv, icons, G_TRASH, "", 2.4, gx, gy, z, c),
                        _ => draw_ear(cv, icons, gx, gy, z, c),
                    }
                }
                Hit::Recipe(i) => {
                    let on = d.recipe == Some(i);
                    self.cell(cv, p, *hr, Corners::ALL, on, hot);
                    let c = if on { p.on_accent } else { p.bright };
                    let z = s(14.0);
                    let rc = d.recipes[i];
                    rc.glyph
                        .draw(cv, icons, hr.x + (hr.w - z) * 0.5, hr.y + s(5.0), z, c);
                    let f = tk.font(Role::LabelSemi);
                    let (ty, th) = (hr.y + s(20.0), s(17.0));
                    put(text, cv, f, hr.x, ty, hr.w, th, rc.label, c, Align::Center);
                }
                Hit::Plot => self.draw_plot(cv, p, *hr, hot),
                Hit::Move(i) => {
                    let n = d.moves.len();
                    let k = Corners::seg(i % 4 == 0, i % 4 == 3 || i + 1 == n);
                    self.seg(cv, p, text, *hr, k, &d.moves[i], None, d.mv == Some(i), hot);
                }
                Hit::Band(i) => {
                    let k = Corners::seg(i == 0, i == 2);
                    let on = d.hears == Some(i);
                    self.seg(cv, p, text, *hr, k, KEY_BANDS[i], None, on, hot);
                }
                Hit::From(i) => {
                    let (n, per) = (d.froms.len(), self.cols_of_from());
                    let k = Corners::seg(i % per == 0, i % per == per - 1 || i + 1 == n);
                    let (name, c) = &d.froms[i];
                    self.seg(cv, p, text, *hr, k, name, Some(*c), d.src == Some(i), hot);
                }
                Hit::Knob(i) => self.draw_knob(cv, p, text, *hr, &d.knobs[i], hot),
                Hit::Open => {
                    self.cell(cv, p, *hr, Corners::ALL, false, hot);
                    let f = tk.font(Role::LabelSemi);
                    let t = d.open.as_deref().unwrap_or("");
                    put(
                        text,
                        cv,
                        f,
                        hr.x,
                        hr.y,
                        hr.w,
                        hr.h,
                        t,
                        p.bright,
                        Align::Center,
                    );
                }
                Hit::None | Hit::Body => {}
            }
        }
        // Les noms des rangees, en face de leur premiere part.
        let f = tk.font(Role::CapsSm);
        for (first, name) in [
            (Hit::Move(0), "MOVES"),
            (Hit::Band(0), "HEARS"),
            (Hit::From(self.from_top * self.cols_of_from()), "FROM"),
        ] {
            if let Some((hr, _)) = self.hits.iter().find(|(_, h)| *h == first) {
                let lx = r.x + s(10.0);
                put(
                    text,
                    cv,
                    f,
                    lx,
                    hr.y,
                    s(46.0),
                    hr.h,
                    name,
                    p.dim,
                    Align::Left,
                );
            }
        }
        // FROM continue plus bas (ou plus haut) : un filet.
        let rows = d.froms.len().div_ceil(self.cols_of_from());
        if rows > FROM_ROWS {
            let fr = self.from_r;
            let h = fr.h * FROM_ROWS as f32 / rows as f32;
            let y = fr.y + fr.h * self.from_top as f32 / rows as f32;
            let (w, bx) = (s(3.0), fr.right() + s(3.0));
            rrect(cv, bx, y, w, h, w * 0.5, p.faint);
        }
    }

    /// Le fond d'un bouton du panneau.
    fn cell(&self, cv: &mut Canvas<'_>, p: &Pal, r: R, k: Corners, on: bool, hot: bool) {
        let tk = &p.tk;
        let bg = match (on, hot) {
            (true, false) => p.accent,
            (true, true) => tk.c.accent_hover,
            (false, false) => p.raised,
            (false, true) => tk.hover(p.raised),
        };
        rrect_c(cv, r.x, r.y, r.w, r.h, tk.r.ctl, k, bg);
        rline_c(cv, r.x, r.y, r.w, r.h, tk.r.ctl, 1.0, k, p.line);
    }

    /// Une part d'un choix en rangee : son nom, une pastille de couleur.
    #[allow(clippy::too_many_arguments)]
    fn seg(
        &self,
        cv: &mut Canvas<'_>,
        p: &Pal,
        text: &mut TextCache,
        mut r: R,
        k: Corners,
        name: &str,
        dot: Option<Color>,
        on: bool,
        hot: bool,
    ) {
        // Les bords se partagent entre voisins.
        if !k.has(Corners::TL) {
            r.x -= 1.0;
            r.w += 1.0;
        }
        self.cell(cv, p, r, k, on, hot);
        let tk = &p.tk;
        let f = tk.font(Role::LabelSemi);
        let c = if on { p.on_accent } else { p.bright };
        let pad = tk.s(4.0);
        let room = r.w - 2.0 * pad;
        let Some(dc) = dot else {
            put(
                text,
                cv,
                f,
                r.x + pad,
                r.y,
                room,
                r.h,
                name,
                c,
                Align::Center,
            );
            return;
        };
        let (dw, g) = (tk.s(7.0), tk.s(5.0));
        let tw = text
            .measure_t(f.font, name, f.track)
            .ceil()
            .min(room - dw - g)
            .max(0.0);
        let x = r.x + pad + ((room - tw - dw - g) * 0.5).max(0.0).round();
        cv.fill_circle(x + dw * 0.5, r.cy(), dw * 0.5, dc);
        let tx = x + dw + g;
        put(text, cv, f, tx, r.y, tw + 1.0, r.h, name, c, Align::Left);
    }

    fn draw_knob(
        &self,
        cv: &mut Canvas<'_>,
        p: &Pal,
        text: &mut TextCache,
        r: R,
        k: &KeyKnob,
        hot: bool,
    ) {
        let tk = &p.tk;
        let d = tk.s(42.0);
        let cx = (r.x + r.w * 0.5).round();
        Dial {
            v: k.v,
            from: if k.bip { 0.5 } else { 0.0 },
            to: None,
            weight: 3.0,
            track: p.sunk,
            arc: p.accent,
            cap: if hot {
                shift(p.raised, 22)
            } else {
                shift(p.raised, 10)
            },
            hand: p.bright,
        }
        .draw(cv, cx, r.y + d * 0.5, d);
        let f = tk.font(Role::Label);
        let (ty, th) = (r.y + d, tk.s(14.0));
        put(
            text,
            cv,
            f,
            r.x,
            ty,
            r.w,
            th,
            k.label,
            p.text,
            Align::Center,
        );
        let f = tk.font(Role::Small);
        put(
            text,
            cv,
            f,
            r.x,
            ty + th,
            r.w,
            th,
            &k.text,
            p.dim,
            Align::Center,
        );
    }

    fn draw_plot(&self, cv: &mut Canvas<'_>, p: &Pal, r: R, hot: bool) {
        let Some(pl) = &self.d.plot else { return };
        let tk = &p.tk;
        let u = tk.scale;
        rrect(cv, r.x, r.y, r.w, r.h, tk.r.ctl, shift(p.sunk, -6));
        for k in 1..4 {
            let x = (r.x + r.w * k as f32 / 4.0).round();
            cv.fill_rect(x, r.y, 1.0, r.h, shift(p.sunk, 9));
        }
        // L'entendu : un remplissage aux couleurs de la piste ecoutee.
        let at = |n: usize, i: usize| r.x + r.w * i as f32 / (n - 1).max(1) as f32;
        let n = pl.heard.len();
        if n > 1 {
            let mut f = Path::new();
            f.move_to(r.x, r.bottom());
            for (i, v) in pl.heard.iter().enumerate() {
                f.line_to(at(n, i), r.bottom() - v.clamp(0.0, 1.0) * 60.0 * u);
            }
            f.line_to(r.right(), r.bottom()).close();
            cv.fill_path(&f, self.d.color.fade(0.28));
        }
        // La course du dessin : 12 px de marge en haut et en bas.
        let vy = |v: f32| r.bottom() - 12.0 * u - v.clamp(0.0, 1.0) * (r.h - 24.0 * u);
        let n = pl.reacts.len();
        if n > 1 {
            let mut f = Path::new();
            for (i, v) in pl.reacts.iter().enumerate() {
                let (x, y) = (at(n, i), vy(*v));
                if i == 0 {
                    f.move_to(x, y);
                } else {
                    f.line_to(x, y);
                }
            }
            cv.stroke_path(&f, 2.0 * u, p.accent);
        }
        if let Some(h) = pl.head {
            let x = (r.x + r.w * h.clamp(0.0, 1.0)).round();
            cv.fill_rect(x, r.y, u.max(1.0), r.h, p.bright.fade(0.8));
        }
        let (px, py) = (r.x + r.w * pl.point.0, vy(pl.point.1));
        let rad = if hot || self.drag.is_some() { 7.0 } else { 6.0 } * u;
        cv.fill_circle(px, py, rad, p.bright);
        cv.fill_circle(px, py, rad - 2.0 * u, p.accent);
        rline(cv, r.x, r.y, r.w, r.h, tk.r.ctl, 1.0, p.line);
    }
}

/// La couleur d'une piste qui n'en a pas.
pub fn plain_track(th: &Theme) -> Color {
    let c = Tokens::of(th).c.dim;
    if c.a == 0 { hex(0xA8A8A8) } else { c }
}

#[cfg(test)]
mod tests;
