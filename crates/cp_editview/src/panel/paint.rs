//! Le dessin du panneau : la bande d'icones, les sections et leurs cases.
//! Les cibles se posent toutes a chaque dessin ; seule la peinture se saute
//! quand la zone a redessiner n'est pas la.

use cp_gfx::text::{Align, Font, TextCache};
use cp_gfx::{Canvas, Color, Path, rgb};
use cp_roll::beats::BEATS;
use cp_roll::feel::Adsr;
use cp_ui::tokens::{Role, Tokens, luma, shift};
use cp_ui::{IconCache, Theme, paint};

use super::rows::{Btn, Cell, LINE, Lamp, head};
use super::{Col, EnvPt, Pb, RAIL, Sec, Set, icons};
use crate::{Clip, Ed, HBox, Hit};

type R4 = (f32, f32, f32, f32);

/// Les couleurs du panneau et de la barre.
#[derive(Clone, Copy)]
pub(crate) struct Ink {
    pub t: Tokens,
    /// Le clip ; ce qui s'ecrit dessus.
    pub tint: Color,
    pub on_tint: Color,
    /// Un bouton au repos ; celui dont le choix dort.
    pub btn: Color,
    pub held: Color,
    pub rail: Color,
    /// Un nom, une icone au repos ; une valeur au repos.
    pub label: Color,
    pub faint: Color,
}

impl Ink {
    pub fn new(th: &Theme, tint: Color) -> Ink {
        let t = Tokens::of(th);
        Ink {
            tint,
            on_tint: if luma(tint) >= 0.35 {
                tint.mix(rgb(20, 20, 22), 0.9)
            } else {
                Color::WHITE
            },
            btn: t.c.select,
            held: shift(t.c.select, 20),
            rail: shift(t.c.bg, -7),
            label: t.c.label.mix(t.c.text, 0.35),
            faint: t.c.faint.mix(t.c.dim, 0.5),
            t,
        }
    }
}

/// De quoi dessiner : la toile, le texte, les icones, les couleurs.
pub(crate) struct Pen<'a, 'c> {
    pub cv: &'a mut Canvas<'c>,
    pub text: &'a mut TextCache,
    pub icons: &'a mut IconCache,
    pub k: Ink,
    pub s: f32,
}

impl<'a, 'c> Pen<'a, 'c> {
    pub fn new(
        cv: &'a mut Canvas<'c>,
        text: &'a mut TextCache,
        icons: &'a mut IconCache,
        k: Ink,
    ) -> Pen<'a, 'c> {
        Pen {
            cv,
            text,
            icons,
            k,
            s: k.t.scale,
        }
    }

    pub fn px(&self, v: f32) -> f32 {
        (v * self.s).round()
    }

    /// Un texte dans sa boite, selon son role.
    pub fn say(&mut self, role: Role, r: R4, s: &str, c: Color, al: Align) {
        let f = self.k.t.font(role);
        self.text
            .draw_in_t(self.cv, f.font, r.0, r.1, r.2, r.3, s, c, al, f.track);
    }

    /// Une icone de `d` px (a 96 DPI) centree dans une boite.
    pub fn icon(&mut self, svg: &str, sw: f32, d: f32, r: R4, c: Color) {
        let n = self.px(d);
        let (x, y) = (r.0 + (r.2 - n) * 0.5, r.1 + (r.3 - n) * 0.5);
        self.icons
            .draw_glyph(self.cv, svg, "", sw, x.round(), y.round(), n as u16, c);
    }

    /// La couleur d'un bouton : son fond, son encre.
    fn btn_ink(&self, b: &Btn, hov: bool) -> (Color, Color) {
        let k = &self.k;
        let (mut bg, mut fg) = match (b.on, b.held) {
            (true, _) => (k.tint, k.on_tint),
            (_, true) => (k.held, k.t.c.bright),
            _ => (k.btn, k.t.c.bright),
        };
        if b.off {
            bg = k.t.c.panel.mix(bg, 0.4);
            fg = k.t.c.panel.mix(fg, 0.42);
        } else if hov {
            bg = bg.mix(Color::WHITE, 0.09);
        }
        (bg, fg)
    }

    /// Un bouton : une icone, un mot, le chevron d'un menu.
    pub fn btn(&mut self, b: &Btn, r: R4, hov: bool, font: Font) {
        let (bg, fg) = self.btn_ink(b, hov);
        let rad = self.k.t.r.ctl;
        paint::rrect(self.cv, r.0, r.1, r.2, r.3, rad, bg);
        self.face(b, r, fg, font);
    }

    /// Ce qui s'ecrit sur un bouton, centre.
    pub fn face(&mut self, b: &Btn, r: R4, fg: Color, font: Font) {
        let (iw, gap, cw) = (self.px(14.0), self.px(6.0), self.px(9.0));
        let has = (!b.icon.is_empty(), !b.text.is_empty());
        let mut fixed = if has.0 { iw } else { 0.0 };
        if has.0 && has.1 {
            fixed += gap;
        }
        if b.chev {
            fixed += cw + self.px(4.0);
        }
        let room = (r.2 - fixed - self.px(6.0)).max(0.0);
        let tw = if has.1 {
            self.text.measure(font, &b.text).ceil().min(room)
        } else {
            0.0
        };
        let mut x = (r.0 + (r.2 - fixed - tw) * 0.5).round();
        if has.0 {
            self.icon(b.icon, 2.1, 14.0, (x, r.1, iw, r.3), fg);
            x += iw + if has.1 { gap } else { 0.0 };
        }
        if has.1 {
            // (Un pixel de plus : la mesure arrondie ne coupe jamais.)
            self.text.draw_in(
                self.cv,
                font,
                x,
                r.1,
                tw + 1.0,
                r.3,
                &b.text,
                fg,
                Align::Left,
            );
            x += tw;
        }
        if b.chev {
            let c = self.k.t.c.bright.mix(self.k.btn, 0.35);
            let box_ = (x + self.px(4.0), r.1 + self.px(1.0), cw, r.3);
            self.icon(icons::CHEVRON, 3.2, 9.0, box_, c);
        }
    }

    pub fn bold(&self) -> Font {
        self.k.t.font(Role::LabelSemi).font
    }
}

/// Un rythme : ses coups, une ligne par son (les cymbales en haut, la grosse
/// caisse en bas), et son nom.
fn draw_beat(pen: &mut Pen<'_, '_>, i: u16, on: bool, hov: bool, r: R4) {
    let Some(b) = BEATS.get(i as usize) else {
        return;
    };
    let k = pen.k;
    let btn = Btn::new(Hit::None, "").on(on);
    let (bg, fg) = pen.btn_ink(&btn, hov);
    paint::rrect(pen.cv, r.0, r.1, r.2, r.3, k.t.r.ctl, bg);
    let nh = pen.px(15.0);
    let (px, py) = (pen.px(6.0), pen.px(5.0));
    let (x, y) = (r.0 + px, r.1 + py);
    let (w, h) = (r.2 - 2.0 * px, r.3 - nh - py);
    let taps = b.taps();
    let mut lines: Vec<u8> = taps.iter().map(|t| t.drum.line()).collect();
    lines.sort_unstable();
    lines.dedup();
    let lh = (h / lines.len().max(1) as f32).min(pen.px(6.0));
    let top = y + ((h - lh * lines.len() as f32) * 0.5).floor();
    let all = b.bars as f32 * 4.0;
    let c = if on { k.on_tint } else { k.tint };
    for t in &taps {
        let n = lines.iter().position(|l| *l == t.drum.line()).unwrap_or(0);
        let x0 = x + t.q as f32 / all * w;
        let tw = (t.len as f32 / all * w - 1.0).max(1.5 * pen.s);
        // Un coup doux est plus pale.
        let al = 0.25 + 0.75 * (t.vel as f32 / 120.0).powi(2);
        let y0 = (top + n as f32 * lh).round();
        let y1 = (top + (n + 1) as f32 * lh).round() - 1.0;
        pen.cv
            .fill_rect(x0, y0, tw, (y1 - y0).max(1.0), bg.mix(c, al));
    }
    let f = pen.k.t.font(Role::LabelSemi).font;
    let nr = (r.0 + pen.px(3.0), r.1 + r.3 - nh, r.2 - pen.px(6.0), nh);
    pen.text.draw_in_line(
        pen.cv,
        f,
        nr.0,
        nr.1,
        nr.2,
        nr.3 - pen.px(2.0),
        b.name,
        fg,
        Align::Center,
    );
}

/// Un point du cadran (270 degres, l'ecart en bas).
fn dial(cx: f32, cy: f32, r: f32, v: f64) -> (f32, f32) {
    let a = (-135.0 + 270.0 * v.clamp(0.0, 1.0)) as f32 * std::f32::consts::PI / 180.0;
    (cx + r * a.sin(), cy - r * a.cos())
}

/// Une boite, coupee a la vue de sa section (`None` : elle n'y est pas).
fn crop(r: R4, y0: f32, y1: f32) -> Option<R4> {
    let (a, b) = (r.1.max(y0), (r.1 + r.3).min(y1));
    (b > a + 1.0).then_some((r.0, a, r.2, b - a))
}

impl Ed {
    /// Dessine le panneau et pose ses cibles.
    pub(crate) fn draw_panel(&mut self, pen: &mut Pen<'_, '_>, th: &Theme, bx: &mut Vec<HBox>) {
        let (h, right) = (self.lay.h, self.pan.right);
        let c = pen.cv.clip();
        let ox = pen.cv.origin().0;
        let seen = !c.is_empty() && (c.x as f32) < right + ox;
        let k = pen.k;
        let rail = pen.px(RAIL);
        if seen {
            pen.cv.fill_rect(0.0, 0.0, right, h, k.t.c.panel);
            pen.cv.fill_rect(0.0, 0.0, rail, h, k.rail);
            pen.cv.fill_rect(rail - 1.0, 0.0, 1.0, h, k.t.c.seam);
        }
        bx.push((0.0, 0.0, right, h, Hit::Pan(Pb::Back)));
        self.draw_rail(pen, seen, bx);
        for j in 0..self.pan.cols.len() {
            self.draw_col(pen, j, seen, bx);
        }
        if seen {
            pen.cv.fill_rect(right - 1.0, 0.0, 1.0, h, th.seam);
        }
        if !matches!(self.clip, Clip::None) {
            if self.hover == Hit::Pan(Pb::Seam) || self.seam_held() {
                pen.cv.fill_rect(right - 2.0, 0.0, 3.0, h, k.tint.fade(0.8));
            }
            // (Cote panneau : le bord gauche de l'onde a ses poignees.)
            let g = pen.px(5.0);
            bx.push((right - g, 0.0, g, h, Hit::Pan(Pb::Seam)));
        }
    }

    fn draw_rail(&self, pen: &mut Pen<'_, '_>, seen: bool, bx: &mut Vec<HBox>) {
        let k = pen.k;
        let none = matches!(self.clip, Clip::None);
        let (w, h) = (pen.px(RAIL), pen.px(30.0));
        for (i, &sec) in Sec::list(self.is_audio()).iter().enumerate() {
            let y = pen.px(4.0 + 31.0 * i as f32);
            let hit = Hit::Pan(Pb::Rail(sec));
            if !none {
                bx.push((0.0, y, w - 1.0, h, hit));
            }
            if !seen {
                continue;
            }
            let on = self.shown(sec);
            if on {
                pen.cv.fill_rect(0.0, y, w, h, k.t.c.panel);
                pen.cv.fill_rect(0.0, y, pen.px(2.0), h, k.tint);
            }
            let c = match (none, on, self.hover == hit) {
                (true, _, _) => k.t.c.tick,
                (_, true, _) => k.tint,
                (_, _, true) => k.t.c.bright,
                _ => k.label,
            };
            pen.icon(icons::section(sec), 1.9, 17.0, (0.0, y, w, h), c);
            if !none && self.is_on(sec) {
                let r = 2.5 * pen.s;
                let (cx, cy) = (w - pen.px(4.0) - r, y + pen.px(4.0) + r);
                pen.cv.fill_circle(cx, cy, r, k.tint);
            }
        }
    }

    fn draw_col(&mut self, pen: &mut Pen<'_, '_>, j: usize, seen: bool, bx: &mut Vec<HBox>) {
        let col = self.pan.cols[j];
        let k = pen.k;
        let s = pen.s;
        let sec = self.section(&col);
        let hh = pen.px(head(col.tight));
        let (places, bottom) = sec.place(col.h / s, col.tight);
        // Le defilement.
        let over = (bottom - col.h / s).max(0.0);
        let at = &mut self.pan.scroll[col.sec as usize];
        *at = at.clamp(0.0, over);
        let off = *at;
        // L'en-tete.
        let hr = (col.x, col.y, col.w, hh);
        let side = j == 1 && col.y == 0.0;
        if seen {
            pen.cv.fill_rect(hr.0, hr.1, hr.2, hr.3, k.t.c.bar);
            pen.cv
                .fill_rect(hr.0, hr.1 + hr.3 - 1.0, hr.2, 1.0, k.t.c.seam);
            if side {
                pen.cv.fill_rect(col.x, 0.0, 1.0, col.h, k.t.c.seam);
            } else if j == 1 {
                pen.cv.fill_rect(col.x, col.y, col.w, 1.0, k.t.c.seam);
            }
            let name = col.sec.name().to_uppercase();
            let f = k.t.font(Role::Caps);
            let nw = pen.text.measure_t(f.font, &name, f.track).ceil() + 2.0;
            let x = hr.0 + pen.px(8.0);
            let c = k.t.c.label.mix(k.t.c.text, 0.6);
            pen.say(Role::Caps, (x, hr.1, nw, hr.3 - 1.0), &name, c, Align::Left);
            let r = (x + nw + pen.px(6.0), hr.1, pen.px(60.0), hr.3 - 1.0);
            pen.say(Role::Label, r, &sec.info, k.t.c.dim, Align::Left);
        }
        let b = pen.px(22.0);
        let y = hr.1 + ((hh - 1.0 - b) * 0.5).floor();
        let mut x = hr.0 + hr.2 - pen.px(4.0) - b;
        let mut small = |pen: &mut Pen<'_, '_>, svg, pb, on: bool, sw| {
            let hit = Hit::Pan(pb);
            bx.push((x, y, b, b, hit));
            if seen {
                let c = match (on, self.hover == hit) {
                    (true, _) => k.tint,
                    (_, true) => k.t.c.bright,
                    _ => k.faint,
                };
                pen.icon(svg, sw, 13.0, (x, y, b, b), c);
            }
            x -= b + pen.px(6.0);
        };
        small(pen, icons::PIN, Pb::Pin(col.sec), j == 1, 2.0);
        if let Some(on) = sec.power {
            small(pen, icons::POWER, Pb::Power, on, 2.4);
        }
        // Le corps, coupe a sa colonne.
        let (y0, y1) = (col.y + hh, col.y + col.h);
        pen.cv.push_clip(col.x, y0, col.w, y1 - y0);
        let pad = pen.px(8.0);
        for (r, &(ry, rh)) in sec.rows.iter().zip(&places) {
            let y = (col.y + (ry - off) * s).round();
            let h = (rh * s).round();
            for (cell, (cx, cw)) in r.cells.iter().zip(r.split(col.w / s - 16.0)) {
                let x = col.x + pad + (cx * s).round();
                let w = ((cx + cw) * s).round() - (cx * s).round();
                let live = seen && y < y1 && y + h > y0;
                if matches!(cell, Cell::Env) {
                    self.pan.env_box = (x, y, w, h);
                }
                self.draw_cell(pen, cell, (x, y, w, h), (y0, y1), col.tight, live, bx);
            }
        }
        pen.cv.pop_clip();
        // Plus haut que la colonne : un fin curseur au bord.
        if over > 0.5 {
            let th = self.thumb_of(j, bottom);
            let hit = Hit::Pan(Pb::Thumb(j as u8));
            bx.push((th.0 - pen.px(4.0), th.1, th.2 + pen.px(5.0), th.3, hit));
            if seen {
                let c = if self.hover == hit || self.thumb_held(j) {
                    k.t.c.dim
                } else {
                    k.t.c.tick
                };
                pen.cv
                    .fill_round_rect(th.0, th.1, th.2, th.3, th.2 * 0.5, c);
            }
        }
    }

    /// Le curseur du defilement de la colonne `j`, pour un contenu qui
    /// descend a `bottom` (px a 96 DPI).
    pub(super) fn thumb_of(&self, j: usize, bottom: f32) -> R4 {
        let s = self.scale;
        let col = self.pan.cols[j];
        let y0 = col.y + (head(col.tight) * s).round() + 2.0;
        let track = (col.y + col.h - y0 - 2.0).max(1.0);
        let view = col.h / s;
        let h = (track * view / bottom.max(1.0)).clamp((20.0 * s).min(track), track);
        let t = self.pan.scroll[col.sec as usize] / (bottom - view).max(1.0);
        let w = (3.0 * s).round();
        (
            col.x + col.w - w - (2.0 * s).round(),
            (y0 + (track - h) * t.clamp(0.0, 1.0)).round(),
            w,
            h.round(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_cell(
        &self,
        pen: &mut Pen<'_, '_>,
        cell: &Cell,
        r: R4,
        view: (f32, f32),
        tight: bool,
        live: bool,
        bx: &mut Vec<HBox>,
    ) {
        let k = pen.k;
        let mut put = |hit: Hit, r: R4| -> bool {
            if let Some(b) = crop(r, view.0, view.1) {
                bx.push((b.0, b.1, b.2, b.3, hit));
            }
            self.hover == hit
        };
        match cell {
            Cell::Btn(b) => {
                let hov = put(b.hit, r);
                if !live {
                    return;
                }
                let f = pen.bold();
                pen.btn(b, r, hov, f);
                if let (true, Some(i)) = (b.swatch, &self.info) {
                    let m = pen.px(5.0);
                    let c = rgb(i.color.0, i.color.1, i.color.2);
                    pen.cv.fill_round_rect(
                        r.0 + m,
                        r.1 + m,
                        r.2 - 2.0 * m,
                        r.3 - 2.0 * m,
                        pen.px(3.0),
                        c,
                    );
                }
            }
            Cell::Val(set, t) => {
                let hit = Hit::Pan(Pb::Knob(*set));
                let hov = put(hit, r) || self.knob_held(*set);
                if live {
                    let mut bg = k.btn;
                    if hov {
                        bg = bg.mix(Color::WHITE, 0.09);
                    }
                    paint::rrect(pen.cv, r.0, r.1, r.2, r.3, k.t.r.ctl, bg);
                    pen.say(Role::LabelSemi, r, t, k.t.c.bright, Align::Center);
                }
            }
            Cell::Text(t, mid) => {
                if live {
                    let al = if *mid { Align::Center } else { Align::Left };
                    pen.say(Role::Label, r, t, k.label, al);
                }
            }
            Cell::Name(t) => {
                let hov = self.info.is_some() && put(Hit::Pan(Pb::Name), r);
                if live {
                    let mut bg = k.t.c.field;
                    if hov {
                        bg = bg.mix(Color::WHITE, 0.05);
                    }
                    paint::rrect(pen.cv, r.0, r.1, r.2, r.3, k.t.r.ctl, bg);
                    let p = pen.px(8.0);
                    let f = Font::new(0, pen.px(12.0) as u16, 600);
                    let c = k.t.c.bright;
                    pen.text.draw_in(
                        pen.cv,
                        f,
                        r.0 + p,
                        r.1,
                        r.2 - 2.0 * p,
                        r.3,
                        t,
                        c,
                        Align::Left,
                    );
                }
            }
            Cell::Beat(i, on) => {
                let hov = put(Hit::Pan(Pb::Beat(*i)), r);
                if live {
                    draw_beat(pen, *i, *on, hov, r);
                }
            }
            Cell::Pic(v, on) => {
                if live {
                    self.draw_pic(pen, v, *on, r);
                }
            }
            Cell::Env => {
                for (pt, (x, y)) in self.env_pts(r) {
                    let d = pen.px(9.0);
                    put(Hit::Pan(Pb::Env(pt)), (x - d, y - d, 2.0 * d, 2.0 * d));
                }
                if live {
                    self.draw_env(pen, r);
                }
            }
            Cell::Knob(set, v, lamp) => {
                let hov = put(Hit::Pan(Pb::Knob(*set)), r);
                if live {
                    let hov = (hov || self.knob_held(*set)) && *lamp != Lamp::Dead;
                    self.draw_knob(pen, *set, *v, *lamp, r, tight, hov);
                }
            }
        }
    }

    /// Un bouton rond, son nom, sa valeur.
    #[allow(clippy::too_many_arguments)]
    fn draw_knob(
        &self,
        pen: &mut Pen<'_, '_>,
        set: Set,
        v: f64,
        lamp: Lamp,
        r: R4,
        tight: bool,
        hov: bool,
    ) {
        let k = pen.k;
        let c = &k.t.c;
        let sp = self.spec_of(set);
        let w = r.2 / pen.s;
        if hov {
            let bg = c.panel.mix(Color::WHITE, 0.045);
            paint::rrect(pen.cv, r.0, r.1, r.2, r.3, k.t.r.ctl, bg);
        }
        // Dormant ou sans objet : tout s'efface d'autant.
        let al = match lamp {
            Lamp::Dim => 0.5,
            Lamp::Dead => 0.4,
            _ => 1.0,
        };
        let ink = |x: Color| c.panel.mix(x, al);
        let on = lamp == Lamp::On;
        let d = pen.px((if tight { 30.0f32 } else { 36.0 }).min(w.floor() - 3.0));
        let (cx, cy) = ((r.0 + r.2 * 0.5).round(), r.1 + d * 0.5);
        let u = d / 38.0;
        let n = sp.to_n(v);
        paint::arc(pen.cv, cx, cy, 16.0 * u, 0.0, 1.0, 3.5 * u, ink(c.seam));
        let arc = if on { k.tint } else { c.disabled };
        let (from, wd) = (sp.from(), 3.5 * u);
        paint::arc(pen.cv, cx, cy, 16.0 * u, from, n, wd, ink(arc));
        pen.cv
            .fill_circle(cx, cy, 10.5 * u, ink(shift(c.select, 10)));
        let (a, b) = (dial(cx, cy, 3.0 * u, n), dial(cx, cy, 9.5 * u, n));
        let lw = (2.3 * u).max(1.4);
        pen.cv.line(a.0, a.1, b.0, b.1, lw, ink(c.bright));
        // Le nom et la valeur.
        let short = match set {
            Set::Transpose => w < 52.0,
            Set::FadeIn | Set::FadeOut => w < 47.0,
            _ => w < 40.0,
        };
        let name = if short && !sp.short.is_empty() {
            sp.short
        } else {
            sp.name
        };
        let (fg, vc) = if on {
            (c.bright, c.bright)
        } else {
            (k.label, k.faint)
        };
        let y = r.1 + d;
        let (nh, vh) = (pen.px(13.0), pen.px(12.0));
        let f = k.t.font(Role::Label).font;
        pen.text
            .draw_in_line(pen.cv, f, r.0, y, r.2, nh, name, ink(fg), Align::Center);
        let f = k.t.font(Role::Small).font;
        let t = set.text(v, w < 40.0);
        pen.text
            .draw_in_line(pen.cv, f, r.0, y + nh, r.2, vh, &t, ink(vc), Align::Center);
    }

    /// Ce que fait un outil : des barres, de bas en haut.
    fn draw_pic(&self, pen: &mut Pen<'_, '_>, v: &[(f32, f32, f32)], on: bool, r: R4) {
        let k = pen.k;
        let s = pen.s;
        let c = if on { k.tint } else { k.faint };
        let base = r.1 + pen.px(LINE - 2.0);
        pen.cv.fill_rect(r.0, base, r.2, 1.0, k.t.c.field);
        for &(x, w, h) in v {
            let (h, c) = if h < 0.0 { (1.0, k.t.c.field) } else { (h, c) };
            let t = (20.0 * h * s).max(1.0).round();
            let (x0, x1) = (r.0 + x * s, r.0 + (x + w) * s);
            pen.cv.fill_rect(x0, base - t, (x1 - x0).max(1.0), t, c);
        }
    }

    /// Les trois points de l'enveloppe en petit, dans leur boite.
    pub(super) fn env_pts(&self, r: R4) -> [(EnvPt, (f32, f32)); 3] {
        let n = |s: Set| self.spec_of(s).to_n(self.val(s)) as f32;
        let (a, d, z) = (
            0.27 * n(Set::Attack),
            0.34 * n(Set::Decay),
            0.27 * n(Set::Release),
        );
        let lv = self.val(Set::Sustain) as f32 / 100.0;
        let (x, y) = self.env_axes(r);
        [
            (EnvPt::Attack, (x(a), y(1.0))),
            (EnvPt::Decay, (x(a + d), y(lv))),
            (EnvPt::Release, (x(1.0 - z), y(lv))),
        ]
    }

    /// Le temps (0..1) et le niveau (0..1) dans la boite de l'enveloppe.
    fn env_axes(&self, r: R4) -> (impl Fn(f32) -> f32, impl Fn(f32) -> f32) {
        let s = self.scale;
        let x = move |t: f32| r.0 + 6.0 * s + t * (r.2 - 12.0 * s);
        let y = move |v: f32| r.1 + r.3 - 6.0 * s - v * (r.3 - 13.0 * s);
        (x, y)
    }

    fn draw_env(&self, pen: &mut Pen<'_, '_>, r: R4) {
        let k = pen.k;
        let on = self.audio().is_some_and(|a| a.env.is_some());
        let bg = k.t.c.field;
        paint::rrect(pen.cv, r.0, r.1, r.2, r.3, k.t.r.ctl, bg);
        let (c, al) = if on {
            (k.tint, 1.0)
        } else {
            (k.t.c.disabled, 0.6)
        };
        let ink = |x: Color| bg.mix(x, al);
        let [a, d, z] = self.env_pts(r).map(|p| p.1);
        let (x, y) = self.env_axes(r);
        // Les memes courbes que celles qui jouent (`Adsr::at`).
        let mut pts = vec![(x(0.0), y(0.0))];
        let n = 16;
        let mut seg = |p: (f32, f32), q: (f32, f32), f: &dyn Fn(f32) -> f32| {
            for i in 1..=n {
                let t = i as f32 / n as f32;
                pts.push((p.0 + (q.0 - p.0) * t, p.1 + (q.1 - p.1) * f(t)));
            }
        };
        seg((x(0.0), y(0.0)), a, &|t| Adsr::rise(t as f64) as f32);
        seg(a, d, &|t| 1.0 - Adsr::drop(t as f64) as f32);
        seg(d, z, &|t| t);
        seg(z, (x(1.0), y(0.0)), &|t| 1.0 - Adsr::fall(t as f64) as f32);
        let mut p = Path::new();
        p.move_to(pts[0].0, pts[0].1);
        for q in &pts[1..] {
            p.line_to(q.0, q.1);
        }
        pen.cv.stroke_path(&p, 2.0 * pen.s, ink(c));
        p.close();
        pen.cv.fill_path(&p, ink(c).fade(0.2));
        for (pt, (x, y)) in self.env_pts(r) {
            let hot = self.hover == Hit::Pan(Pb::Env(pt)) || self.env_held(pt);
            let rad = (if hot { 5.5 } else { 4.5 }) * pen.s;
            pen.cv.fill_circle(x, y, rad, bg);
            let c = if hot { k.t.c.bright } else { ink(c) };
            pen.cv.stroke_circle(x, y, rad, 2.0 * pen.s, c);
        }
    }
}

impl Col {
    /// Le point est dans cette colonne.
    pub fn has(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}
