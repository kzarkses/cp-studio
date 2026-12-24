//! La barre du haut, a droite du panneau : le nom du clip, sa lecture, la
//! grille, la gamme, le suivi, l'oeil. Rien d'autre : le reste est dans le
//! panneau. Trop etroite, elle se resserre ; ce qui n'y tient plus reste
//! dans le panneau, sous l'oeil ou au clavier.
//!
//! Et la carte d'aide, qui s'ouvre par l'oeil.

use cp_gfx::text::{Align, Font};
use cp_gfx::{Color, rgb};
use cp_ui::paint;
use cp_ui::tokens::Role;

use crate::panel::icons;
use crate::panel::paint::Pen;
use crate::panel::rows::Btn;
use crate::{Clip, Ed, HBox, Hit, grid_name};

/// Ce que la barre montre selon sa largeur.
#[derive(Clone, Copy, PartialEq, PartialOrd)]
enum Fit {
    /// Tout.
    Full,
    /// Le nom en moins (son point reste), la gamme par sa tonique.
    Short,
    /// Seulement ce qui ne se fait pas ailleurs, sans chevrons.
    Tiny,
}

impl Ed {
    pub(crate) fn draw_bar(&self, pen: &mut Pen<'_, '_>, bx: &mut Vec<HBox>) {
        let l = self.lay;
        let k = pen.k;
        let x0 = self.pan.right;
        pen.cv.fill_rect(x0, 0.0, l.w - x0, l.bar_h, k.t.c.bar);
        if matches!(self.clip, Clip::None) {
            return;
        }
        let bold = Font::new(0, pen.px(12.0) as u16, 600);
        let name = self.name();
        let scale = match self.midi().map(|m| m.roll.scale) {
            Some(Some(s)) => s.name(),
            Some(None) => "No scale".into(),
            None => String::new(),
        };
        let root = match self.midi().and_then(|m| m.roll.scale) {
            Some(s) => s.name().split(' ').next().unwrap_or("").to_string(),
            None => "\u{266f}".into(),
        };
        let (nw, sw, rw) = (
            pen.text.measure(bold, &name).ceil(),
            pen.text.measure(bold, &scale).ceil(),
            pen.text.measure(bold, &root).ceil(),
        );
        let midi = self.midi().is_some();
        let gap = pen.px(4.0);
        // La largeur de chaque piece : nom, lecture, trait, aimant, grille,
        // gamme, suivi, oeil.
        let sizes = |f: Fit, named: f32| -> [f32; 8] {
            let px = |v: f32| (v * pen.s).round();
            let key = match f {
                _ if !midi => 0.0,
                Fit::Full => sw + px(32.0),
                Fit::Short => rw + px(30.0),
                Fit::Tiny => rw + px(16.0),
            };
            match f {
                Fit::Full => [
                    named + px(38.0),
                    px(36.0),
                    px(11.0),
                    px(28.0),
                    px(62.0),
                    key,
                    px(28.0),
                    px(42.0),
                ],
                Fit::Short => [
                    px(28.0),
                    px(36.0),
                    0.0,
                    px(28.0),
                    px(62.0),
                    key,
                    px(28.0),
                    px(42.0),
                ],
                Fit::Tiny => [
                    0.0,
                    px(28.0),
                    0.0,
                    px(24.0),
                    px(46.0),
                    key,
                    px(24.0),
                    px(28.0),
                ],
            }
        };
        let room = l.w - x0 - pen.px(14.0);
        let need = |w: &[f32; 8]| {
            let n = w.iter().filter(|v| **v > 0.0).count() as f32;
            w.iter().sum::<f32>() + gap * (n - 1.0)
        };
        let most = nw.min(pen.px(182.0));
        let least = nw.min(pen.px(40.0));
        let mut named = most;
        let fit = if need(&sizes(Fit::Full, least)) <= room {
            named = (most - (need(&sizes(Fit::Full, most)) - room).max(0.0)).max(least);
            Fit::Full
        } else if need(&sizes(Fit::Short, 0.0)) <= room {
            Fit::Short
        } else {
            Fit::Tiny
        };
        let w = sizes(fit, named);
        let h = pen.px(24.0);
        let y = ((l.bar_h - h) * 0.5).floor();
        let mut x = x0 + pen.px(8.0);
        let mut put = |x: f32, w: f32, hit: Hit| {
            bx.push((x, y, w, h, hit));
            self.hover == hit
        };
        let hov_bg = |c: Color, hov: bool| if hov { c.mix(Color::WHITE, 0.09) } else { c };
        // Le clip : un point de sa couleur (le cadenas, s'il est ferme), son
        // nom.
        if w[0] > 0.0 {
            let hov = put(x, w[0], Hit::ClipName);
            paint::rrect(pen.cv, x, y, w[0], h, k.t.r.ctl, hov_bg(k.btn, hov));
            let d = pen.px(11.0);
            let dx = if fit == Fit::Full {
                x + pen.px(9.0)
            } else {
                x + ((w[0] - d) * 0.5).round()
            };
            if self.lock {
                pen.icon(icons::LOCK, 2.8, 12.0, (dx, y, d, h), k.tint);
            } else {
                let r = 4.6 * pen.s;
                pen.cv.fill_circle(dx + d * 0.5, y + h * 0.5, r, k.tint);
            }
            if fit == Fit::Full {
                let tx = dx + d + pen.px(8.0);
                pen.text.draw_in(
                    pen.cv,
                    bold,
                    tx,
                    y,
                    named + 1.0,
                    h,
                    &name,
                    k.t.c.bright,
                    Align::Left,
                );
            }
            x += w[0] + gap;
        }
        // Lecture, arret.
        let hov = put(x, w[1], Hit::Play);
        paint::rrect(pen.cv, x, y, w[1], h, k.t.r.ctl, hov_bg(k.tint, hov));
        let g = if self.playing {
            icons::STOP
        } else {
            icons::PLAY
        };
        let n = pen.px(12.0);
        let (ix, iy) = (x + (w[1] - n) * 0.5, y + (h - n) * 0.5);
        pen.icons.draw_glyph(
            pen.cv,
            "",
            g,
            2.0,
            ix.round(),
            iy.round(),
            n as u16,
            k.on_tint,
        );
        x += w[1] + gap;
        if w[2] > 0.0 {
            let m = (x + w[2] * 0.5).floor();
            pen.cv
                .fill_rect(m, y + pen.px(3.0), 1.0, h - pen.px(6.0), k.t.c.seam);
            x += w[2] + gap;
        }
        // Un interrupteur : allume, un creux et la couleur du clip.
        let toggle = |pen: &mut Pen<'_, '_>, x: f32, w: f32, on: bool, hov: bool, svg, d| {
            if on || hov {
                let bg = if on { k.t.c.field } else { k.btn };
                paint::rrect(pen.cv, x, y, w, h, k.t.r.ctl, bg);
            }
            let c = match (on, hov) {
                (true, _) => k.tint,
                (_, true) => k.t.c.bright,
                _ => k.faint,
            };
            pen.icon(svg, 2.0, d, (x, y, w, h), c);
        };
        let hov = put(x, w[3], Hit::Snap);
        toggle(pen, x, w[3], self.snap, hov, icons::MAGNET, 14.0);
        x += w[3] + gap;
        let mut menu = |pen: &mut Pen<'_, '_>, x: f32, w: f32, text: &str, svg, hit: Hit| {
            let hov = put(x, w, hit);
            let mut b = Btn::new(hit, text);
            b.icon = svg;
            b.chev = fit != Fit::Tiny;
            pen.btn(&b, (x, y, w, h), hov, bold);
        };
        menu(pen, x, w[4], grid_name(self.grid), "", Hit::GridMenu);
        x += w[4] + gap;
        if w[5] > 0.0 {
            let t = if fit == Fit::Full { &scale } else { &root };
            menu(pen, x, w[5], t, "", Hit::ScaleMenu);
            x += w[5] + gap;
        }
        // A droite : l'oeil, le suivi.
        let rx = l.w - pen.px(6.0) - w[7];
        menu(pen, rx, w[7], "", icons::EYE, Hit::Eye);
        let rx = rx - gap - w[6];
        let hov = self.hover == Hit::Follow;
        bx.push((rx, y, w[6], h, Hit::Follow));
        toggle(pen, rx, w[6], self.follow, hov, icons::LOCATE, 15.0);
        // Ce que l'editeur a a dire, dans la place qui reste.
        if !self.status.is_empty() {
            let (a, b) = (x + pen.px(16.0), rx - pen.px(10.0));
            if b - a > pen.px(40.0) {
                let r = (a, y, b - a, h);
                pen.say(Role::Label, r, &self.status, k.t.c.dim, Align::Right);
            }
        }
    }

    /// Le nom du clip a l'ecran.
    pub(crate) fn name(&self) -> String {
        match (&self.info, &self.clip) {
            (Some(i), _) if !i.named.is_empty() => i.named.clone(),
            (_, Clip::Midi(m)) => m.name.clone(),
            (_, Clip::Audio(a)) => a.name.clone(),
            _ => String::new(),
        }
    }

    /// La carte d'aide, par-dessus tout : elle se ferme d'un clic, ou par
    /// Echap.
    pub(crate) fn draw_help(&self, pen: &mut Pen<'_, '_>, bx: &mut Vec<HBox>) {
        if !self.pan.help {
            return;
        }
        let l = self.lay;
        let k = pen.k;
        let list = if self.midi().is_some() {
            HELP_MIDI
        } else {
            HELP_AUDIO
        };
        bx.push((0.0, 0.0, l.w, l.h, Hit::Help));
        pen.cv.veil(rgb(0, 0, 0).with_alpha(120));
        let (line, head, pad) = (pen.px(17.0), pen.px(24.0), pen.px(14.0));
        let (kw, vw) = (pen.px(108.0), pen.px(172.0));
        let cw = kw + vw + pad;
        let n = (((l.w - pad) / cw) as usize).clamp(1, list.len());
        // Les groupes dans l'ordre, chacun dans la colonne la moins haute.
        let mut tall = vec![0.0f32; n];
        let mut at = Vec::new();
        for g in list {
            let i = (0..n).fold(0, |b, i| if tall[i] < tall[b] - 1.0 { i } else { b });
            at.push((i, tall[i]));
            tall[i] += head + g.1.len() as f32 * line + pen.px(8.0);
        }
        let h = tall.iter().fold(0.0f32, |a, b| a.max(*b)) + 2.0 * pad - pen.px(8.0);
        let w = cw * n as f32 + pad;
        let x0 = ((l.w - w) * 0.5).round().max(0.0);
        let y0 = ((l.h - h) * 0.5).round().max(0.0);
        paint::rrect(pen.cv, x0, y0, w, h, k.t.r.panel, k.t.c.panel);
        paint::rline(pen.cv, x0, y0, w, h, k.t.r.panel, 1.0, k.t.c.seam);
        for (g, (i, y)) in list.iter().zip(at) {
            let x = x0 + pad + cw * i as f32;
            let mut y = y0 + pad + y;
            let r = (x, y, cw - pad, line);
            pen.say(Role::Caps, r, &g.0.to_uppercase(), k.tint, Align::Left);
            y += head - pen.px(3.0);
            for (a, b) in g.1 {
                let r = (x, y, kw - pen.px(4.0), line);
                pen.say(Role::Label, r, a, k.t.c.dim, Align::Left);
                let r = (x + kw, y, vw, line);
                pen.say(Role::Label, r, b, k.t.c.bright, Align::Left);
                y += line;
            }
        }
    }
}

type Help = [(&'static str, &'static [(&'static str, &'static str)])];

const HELP_VIEW: &[(&str, &str)] = &[
    ("Wheel", "up and down"),
    ("Alt + wheel", "left and right"),
    ("Shift + wheel", "zoom in time"),
    ("Ctrl + wheel", "row height"),
    ("Middle drag", "move the view"),
    ("Home", "show everything"),
    ("Shift + Home", "show the loop"),
];

const HELP_PANEL: &[(&str, &str)] = &[
    ("Drag, wheel", "turn a knob"),
    ("Shift", "fine"),
    ("Double-click", "back to default"),
    ("Alt + click", "back to default"),
    ("Pin", "keep a section beside"),
];

const HELP_MIDI: &Help = &[
    (
        "Notes",
        &[
            ("Click", "select"),
            ("Shift, Ctrl", "a range, add one"),
            ("Shift + Alt", "the whole bar"),
            ("Ctrl + Alt", "and all the later ones"),
            ("Alt", "erase"),
            ("Drag", "move"),
            ("Shift", "without the grid"),
            ("Ctrl", "copy"),
            ("Shift + Ctrl", "one direction only"),
            ("Edges", "length (Alt: stretch)"),
            ("Shift, Ctrl + Win", "double, halve"),
        ],
    ),
    (
        "Empty grid",
        &[
            ("Click, drag", "a new note"),
            ("Ctrl", "cursor, drag to copy"),
            ("Alt drag", "erase"),
            ("Ctrl + Alt drag", "a line of notes"),
            ("+ Shift", "notes and chords"),
            ("Right drag", "select a zone"),
            ("Right click", "the palette"),
        ],
    ),
    ("View", HELP_VIEW),
    ("Panel", HELP_PANEL),
];

const HELP_AUDIO: &Help = &[
    (
        "Wave",
        &[
            ("Edges", "trim"),
            ("Shift", "without the grid"),
            ("Top corners", "fades"),
            ("Line", "gain"),
            ("Points", "envelope"),
            ("Alt + click", "remove a fade"),
        ],
    ),
    ("View", HELP_VIEW),
    ("Panel", HELP_PANEL),
];
