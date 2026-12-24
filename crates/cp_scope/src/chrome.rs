//! Ce qui entoure les vues : la barre du haut et ses pistes, le nom et le
//! bouton d'un panneau, la palette, la barre du plein ecran.

use std::hash::{Hash, Hasher};

use cp_gfx::text::{Align, Font, TextCache};
use cp_gfx::{Canvas, Color, IRect, rgb};
use cp_ui::icons::{ENLARGE, FULL, SCOPE, SHRINK, UNFULL};
use cp_ui::paint::{rline, rrect};
use cp_ui::pop::R;
use cp_ui::tokens::shift;
use cp_ui::topbar::{self, TopBar};
use cp_ui::{IconCache, Role, Tokens};

use crate::px::{dot, frame, round};
use crate::view::{T, View};
use crate::{Data, Kind};

const PAUSE: &str = "M7.4 4v16M16.6 4v16";
const CHEVRON: &str = "M6 9.5l6 6 6-6";
/// Les trois couleurs du bouton « une couleur par note ».
const INKS: [(f32, f32, u32); 3] = [
    (7.0, 4.6, 0xe0705a),
    (4.6, 8.8, 0x5aa0e0),
    (9.4, 8.8, 0xd6b34c),
];
/// Un nom de piste ne prend pas plus (px a 100 %).
const NAME_W: f32 = 120.0;

fn ir(r: R) -> IRect {
    let (x, y) = (r.x.round(), r.y.round());
    IRect::new(
        x as i32,
        y as i32,
        (r.right().round() - x) as i32,
        (r.bottom().round() - y) as i32,
    )
}

/// La barre du haut : ou tombe chaque case. Recalculee quand les pistes, les
/// sources ou la largeur changent.
#[derive(Debug, Default)]
pub(crate) struct Bar {
    key: u64,
    seen: u64,
    title: Option<R>,
    /// Les cases montrees : leur rang dans les pistes, leur place.
    chips: Vec<(usize, u32, R)>,
    group: R,
    more: Option<R>,
    hidden: usize,
    note: R,
    freeze: R,
    full: R,
}

fn key(d: &Data, on: [Option<u32>; 2]) -> u64 {
    let mut h = std::hash::DefaultHasher::new();
    on.hash(&mut h);
    for c in d.chips {
        (c.id, &c.name, c.selected).hash(&mut h);
        c.color.map(|c| (c.r, c.g, c.b)).hash(&mut h);
    }
    h.finish()
}

impl Bar {
    /// Les pistes ont change depuis le dernier dessin.
    pub fn changed(&mut self, d: &Data, on: [Option<u32>; 2]) -> bool {
        let k = key(d, on);
        std::mem::replace(&mut self.seen, k) != k
    }

    pub fn hidden(&self) -> usize {
        self.hidden
    }

    pub fn more_rect(&self) -> R {
        self.more.unwrap_or(self.group)
    }

    pub fn at(&self, x: f32, y: f32) -> T {
        if let Some(c) = self.chips.iter().find(|c| c.2.has(x, y)) {
            return T::Chip(c.1);
        }
        let on = |r: &R| r.w > 0.0 && r.has(x, y);
        if self.more.as_ref().is_some_and(on) {
            T::More
        } else if on(&self.note) {
            T::Note
        } else if on(&self.freeze) {
            T::Freeze
        } else if on(&self.full) {
            T::Full
        } else {
            T::Bar
        }
    }

    pub fn build(&mut self, d: &Data, on: [Option<u32>; 2], text: &mut TextCache, w: f32, s: f32) {
        let mut h = std::hash::DefaultHasher::new();
        (key(d, on), w.to_bits(), s.to_bits()).hash(&mut h);
        let k = h.finish();
        if self.key == k {
            return;
        }
        self.key = k;
        let m = TopBar::at(s);
        let side = w < 560.0 * s;
        let (y, c) = (m.y(0), m.cell);
        let mut right = w - m.edge;
        for r in [&mut self.full, &mut self.freeze, &mut self.note] {
            right -= c;
            *r = R::new(right, y, c, c);
            right -= m.step;
        }
        let mut x = m.edge;
        self.title = None;
        if !side {
            let tw = m.title_w("Scope");
            self.title = Some(R::new(x, y, tw, c));
            x += tw;
        }
        let room = right - m.gap - x;
        let f = chip_font(s);
        let pad = chip_pad(side) * s;
        let lead = pad * 2.0 + (dot_w(side) + 5.0) * s;
        let gap = s.round().max(1.0);
        let cap = (NAME_W * s).min(room * 0.6);
        let ws: Vec<f32> = d
            .chips
            .iter()
            .map(|c| (lead + text.measure(f, &c.name).min(cap)).ceil())
            .collect();
        let n = d.chips.len();
        let mut take = vec![true; n];
        let sum = |t: &[bool]| -> f32 {
            ws.iter()
                .zip(t)
                .filter(|(_, t)| **t)
                .map(|(w, _)| w + gap)
                .sum()
        };
        let more_w = (text.measure(f, "+00") + 2.0 * pad).ceil();
        if sum(&take) > room {
            // La maitre, les regardees et la choisie d'abord ; puis les
            // autres, dans l'ordre, tant qu'il y a de la place.
            for (t, c) in take.iter_mut().zip(d.chips) {
                *t = c.id == 0 || c.selected || on.contains(&Some(c.id));
            }
            let mut left = room - more_w - sum(&take);
            for i in 0..n {
                if !take[i] {
                    if ws[i] + gap > left {
                        break;
                    }
                    take[i] = true;
                    left -= ws[i] + gap;
                }
            }
        }
        self.hidden = take.iter().filter(|t| !**t).count();
        // Trop pour la place, meme seules : les plus longues se coupent, les
        // courtes (« Master ») restent entieres.
        let tail = if self.hidden > 0 { more_w } else { 0.0 };
        let seen = n - self.hidden;
        let room = room - tail - gap * seen as f32;
        let mut most = f32::MAX;
        let shown = || (0..n).filter(|i| take[*i]).map(|i| ws[i]);
        if shown().sum::<f32>() > room {
            most = room / seen as f32;
            // Ce que les courtes laissent va aux longues.
            for _ in 0..seen {
                let short: f32 = shown().filter(|w| *w < most).sum();
                let long = shown().filter(|w| *w >= most).count();
                if long == 0 {
                    break;
                }
                most = (room - short) / long as f32;
            }
        }
        self.chips.clear();
        let x0 = x;
        for i in 0..n {
            if take[i] {
                let cw = ws[i].min(most).max(1.0).floor();
                self.chips.push((i, d.chips[i].id, R::new(x, y, cw, c)));
                x += cw + gap;
            }
        }
        self.more = None;
        if self.hidden > 0 {
            self.more = Some(R::new(x, y, more_w, c));
            x += more_w + gap;
        }
        self.group = R::new(x0, y, (x - gap - x0).max(0.0), c);
    }
}

fn chip_font(s: f32) -> Font {
    Font::new(0, (12.0 * s).round() as u16, 600)
}

fn chip_pad(side: bool) -> f32 {
    if side { 7.0 } else { 10.0 }
}

fn dot_w(side: bool) -> f32 {
    if side { 6.0 } else { 7.0 }
}

/// Le bouton « une couleur par note », centre dans `r`, de `px` de cote.
fn draw_inks(cv: &mut Canvas<'_>, r: R, px: f32, a: f32) {
    let k = px / 14.0;
    let (x, y) = (r.x + (r.w - px) * 0.5, r.y + (r.h - px) * 0.5);
    let mut p = cv.pixels();
    for (cx, cy, c) in INKS {
        let c = rgb((c >> 16) as u8, (c >> 8) as u8, c as u8);
        dot(&mut p, x + cx * k, y + cy * k, 3.2 * k, c.fade(0.85 * a));
    }
}

/// Un dessin de la grille de 24 au milieu de `r`.
fn glyph(cv: &mut Canvas<'_>, icons: &mut IconCache, d: &str, sw: f32, r: R, px: f32, c: Color) {
    let z = px.round().max(1.0);
    let (x, y) = (r.x + (r.w - z) * 0.5, r.y + (r.h - z) * 0.5);
    icons.draw_glyph(cv, d, "", sw, x.round(), y.round(), z as u16, c);
}

impl View {
    pub(crate) fn draw_bar(
        &self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        icons: &mut IconCache,
        tk: &Tokens,
        d: &Data,
    ) {
        let (b, s) = (&self.bar, self.s);
        let side = self.w < 560.0 * s;
        if let Some(r) = b.title {
            topbar::title(cv, text, tk, r, "Scope");
        }
        if b.group.w > 0.0 {
            topbar::group(cv, tk, b.group);
        }
        let on_bg = shift(tk.c.bg, 32);
        let f = chip_font(s);
        for (i, id, r) in &b.chips {
            let Some(c) = d.chips.get(*i) else { continue };
            let on = d.srcs.iter().any(|s| s.0 == *id);
            let hot = self.hover == Some(T::Chip(*id));
            if on || hot {
                let bg = if on { on_bg } else { tk.hover(tk.c.panel) };
                rrect(cv, r.x, r.y, r.w, r.h, tk.r.ctl, bg);
            }
            let (pad, z) = (chip_pad(side) * s, dot_w(side) * s);
            let ink = self.ink.track(c.id, c.color);
            dot(&mut cv.pixels(), r.x + pad + z * 0.5, r.cy(), z * 0.5, ink);
            let x = r.x + pad + z + 5.0 * s;
            let fg = if on || hot { tk.c.bright } else { tk.c.label };
            // Le pixel d'air : la largeur est arrondie, jamais le nom coupe.
            let w = (r.right() - pad * 0.5 - x).max(0.0);
            text.draw_in(cv, f, x, r.y, w, r.h, &c.name, fg, Align::Left);
        }
        if let Some(r) = b.more {
            let hot = self.hover == Some(T::More);
            if hot {
                rrect(cv, r.x, r.y, r.w, r.h, tk.r.ctl, tk.hover(tk.c.panel));
            }
            let t = crate::tone::Txt::new().fmt(format_args!("+{}", b.hidden));
            let fg = if hot { tk.c.bright } else { tk.c.label };
            text.draw_in(cv, f, r.x, r.y, r.w, r.h, t.as_str(), fg, Align::Center);
        }
        let cell = |cv: &mut Canvas<'_>, r: R, t: T, on: Option<Color>| {
            let hot = self.hover == Some(t);
            let bg = match on {
                Some(c) => Some(if hot { tk.hover(c) } else { c }),
                None => hot.then_some(tk.c.raised),
            };
            if let Some(c) = bg {
                rrect(cv, r.x, r.y, r.w, r.h, tk.r.ctl, c);
            }
            if hot { tk.c.bright } else { tk.c.text }
        };
        cell(cv, b.note, T::Note, self.keep.note.then_some(on_bg));
        draw_inks(cv, b.note, 14.0 * s, 1.0);
        let fz = self.frozen();
        let c = cell(cv, b.freeze, T::Freeze, fz.then_some(tk.c.accent));
        let c = if fz { tk.c.on_accent } else { c };
        glyph(cv, icons, PAUSE, 4.0, b.freeze, 12.0 * s, c);
        let c = cell(cv, b.full, T::Full, None);
        glyph(cv, icons, FULL, 2.4, b.full, 12.0 * s, c);
    }

    // --- Un panneau ---

    pub(crate) fn title_rect(&self, r: IRect, slot: usize) -> R {
        let s = self.s;
        let n = self.kind(slot).name();
        let w = cp_ui::tokens::text_w(s, Role::LabelSemi, n).ceil() + 23.0 * s;
        let (x, y) = (r.x as f32 + 4.0 * s, r.y as f32 + 3.0 * s);
        R::new(x.round(), y.round(), w.round(), (20.0 * s).round())
    }

    pub(crate) fn enlarge_rect(&self, r: IRect) -> R {
        let s = self.s;
        let z = (20.0 * s).round();
        let y = r.y as f32 + (3.0 * s).round();
        R::new(r.right() as f32 - (4.0 * s).round() - z, y, z, z)
    }

    /// Le cadre d'un panneau, son nom, son bouton.
    pub(crate) fn draw_frame(
        &self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        icons: &mut IconCache,
        tk: &Tokens,
        slot: usize,
        r: IRect,
    ) {
        let s = self.s;
        let back = |hot: bool| {
            if hot {
                tk.c.raised
            } else {
                self.ink.bg.fade(0.72)
            }
        };
        let t = self.title_rect(r, slot);
        let open = self.pal.is_some_and(|p| p.slot == slot);
        let hot = open || self.hover == Some(T::Title(slot));
        round(&mut cv.pixels(), ir(t), tk.r.ctl, back(hot));
        let f = tk.font(Role::LabelSemi).font;
        let x = t.x + 6.0 * s;
        let ink = if hot { tk.c.bright } else { tk.c.text };
        let name = self.kind(slot).name();
        let w = text.measure(f, name);
        text.draw_in(cv, f, x, t.y, t.w, t.h, name, ink, Align::Left);
        let z = 10.0 * s;
        let at = R::new(x + w + 2.5 * s, t.y, z, t.h);
        glyph(cv, icons, CHEVRON, 3.0, at, z, tk.c.dim);
        let b = self.enlarge_rect(r);
        let hot = self.hover == Some(T::Enlarge(slot));
        round(&mut cv.pixels(), ir(b), tk.r.ctl, back(hot));
        let d = if self.big.is_some() { SHRINK } else { ENLARGE };
        let c = if hot { tk.c.bright } else { tk.c.dim };
        glyph(cv, icons, d, 2.8, b, 10.0 * s, c);
        let hair = s.floor().max(1.0);
        frame(&mut cv.pixels(), r, tk.r.panel, hair, tk.c.bg, tk.c.seam);
    }

    // --- La palette ---

    /// Combien de colonnes : trois, ou plus quand la fenetre est basse.
    fn pal_grid(&self) -> (usize, usize) {
        let h = self.h / self.s;
        if h >= 214.0 {
            (3, 3)
        } else if h >= 146.0 {
            (5, 2)
        } else {
            (9, 1)
        }
    }

    pub(crate) fn pal_rect(&self) -> R {
        let s = self.s;
        let (cols, rows) = self.pal_grid();
        let w = (12.0 + 78.7 * cols as f32 + 4.0 * (cols - 1) as f32 + 2.0) * s;
        let h = (14.0 + 58.0 * rows as f32 + 4.0 * (rows - 1) as f32) * s;
        let slot = self.pal.map_or(0, |p| p.slot);
        let at = self
            .lay()
            .cells()
            .iter()
            .find(|c| c.0 == slot)
            .map_or(IRect::default(), |c| c.1);
        let m = 6.0 * s;
        let x = (at.x as f32 + m)
            .min(self.w - w - m)
            .max(m.min(self.w - w).max(0.0));
        let y = (at.y as f32 + 28.0 * s).min(self.h - h - m).max(0.0);
        R::new(x.round(), y.round(), w.round(), h.round())
    }

    pub(crate) fn pal_cell(&self, i: usize) -> R {
        let s = self.s;
        let (r, (cols, _)) = (self.pal_rect(), self.pal_grid());
        let (p, g) = (7.0 * s, 4.0 * s);
        let w = (r.w - 2.0 * p - g * (cols - 1) as f32) / cols as f32;
        let x = r.x + p + (i % cols) as f32 * (w + g);
        let y = r.y + p + (i / cols) as f32 * (58.0 * s + g);
        R::new(x.round(), y.round(), w.floor(), (58.0 * s).round())
    }

    pub(crate) fn draw_pal(
        &self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        icons: &mut IconCache,
        tk: &Tokens,
    ) {
        let Some(p) = self.pal else { return };
        let (r, s) = (self.pal_rect(), self.s);
        let rad = tk.r.panel;
        // L'ombre et la caisse d'un popover.
        for (k, a) in [(1.0, 60), (2.0, 36), (4.0, 20), (7.0, 10)] {
            let k = k * s;
            let c = rgb(0, 0, 0).with_alpha(a);
            rline(
                cv,
                r.x - k,
                r.y - k * 0.4,
                r.w + 2.0 * k,
                r.h + 2.0 * k,
                rad + k,
                k,
                c,
            );
        }
        rrect(cv, r.x, r.y, r.w, r.h, rad, tk.c.panel);
        rline(cv, r.x, r.y, r.w, r.h, rad, s.floor().max(1.0), tk.c.seam);
        let f = tk.font(Role::Label).font;
        for (i, k) in Kind::ALL.iter().enumerate() {
            let c = self.pal_cell(i);
            let on = self.kind(p.slot) == *k;
            let hot = p.hot == Some(i);
            let bg = if on { tk.c.accent } else { tk.c.raised };
            let bg = if hot { tk.hover(bg) } else { bg };
            rrect(cv, c.x, c.y, c.w, c.h, tk.r.ctl, bg);
            let ink = if on { tk.c.on_accent } else { tk.c.bright };
            let at = R::new(c.x, c.y + 8.0 * s, c.w, 22.0 * s);
            glyph(cv, icons, SCOPE[i], 1.6, at, 22.0 * s, ink);
            text.draw_in(
                cv,
                f,
                c.x,
                c.y + 34.0 * s,
                c.w,
                16.0 * s,
                k.name(),
                ink,
                Align::Center,
            );
        }
    }

    // --- La barre du plein ecran ---

    pub(crate) fn show_rect(&self) -> R {
        let s = self.s;
        let w = (8.0 + 11.0 * 44.0 + 10.0 * 2.0 + 10.0) * s;
        let h = 44.0 * s;
        let x = ((self.w - w) * 0.5).round();
        R::new(x, (self.h - h - 18.0 * s).round(), w.round(), h.round())
    }

    /// Neuf vues, la couleur par note, la sortie.
    pub(crate) fn show_cell(&self, i: usize) -> R {
        let (r, s) = (self.show_rect(), self.s);
        let x = r.x + (4.0 + 46.0 * i as f32 + if i >= 9 { 10.0 } else { 0.0 }) * s;
        R::new(
            x.round(),
            r.y + (4.0 * s).round(),
            (44.0 * s).round(),
            (36.0 * s).round(),
        )
    }

    pub(crate) fn draw_show(&self, cv: &mut Canvas<'_>, icons: &mut IconCache, tk: &Tokens) {
        let (a, s) = (self.show, self.s);
        if a <= 0.0 {
            return;
        }
        let r = self.show_rect();
        round(
            &mut cv.pixels(),
            ir(r),
            tk.r.panel,
            self.ink.show.fade(0.86 * a),
        );
        for i in 0..11 {
            let c = self.show_cell(i);
            let (t, on, bg) = match i {
                9 => (T::ShowNote, self.keep.note, shift(tk.c.bg, 32)),
                10 => (T::ShowExit, false, tk.c.accent),
                _ => (T::Show(i), self.keep.full as usize == i, tk.c.accent),
            };
            let hot = self.hover == Some(t);
            let bg = if on { bg } else { tk.c.raised };
            let bg = if hot { tk.hover(bg) } else { bg };
            if on || hot || i < 9 {
                round(&mut cv.pixels(), ir(c), tk.r.ctl, bg.fade(a));
            }
            let ink = if on && i < 9 {
                tk.c.on_accent
            } else {
                tk.c.bright
            }
            .fade(a);
            match SCOPE.get(i) {
                Some(d) => glyph(cv, icons, d, 1.9, c, 18.0 * s, ink),
                None if i == 9 => draw_inks(cv, c, 18.0 * s, a),
                None => glyph(cv, icons, UNFULL, 1.9, c, 18.0 * s, ink),
            }
        }
    }
}
