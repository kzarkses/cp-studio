//! Le dessin des elements.
//!
//! Les couleurs viennent toutes du theme de REAPER (`Theme::reaper`) : le
//! fond, l'accent, le texte. Les cartes, les creux et les bordures en sont
//! des melanges, jamais une couleur a nous.

use cp_fxc::slots::{Band, band_of, long_label};
use cp_gfx::path::Path;
use cp_gfx::text::{Align, Font, TextCache};
use cp_gfx::{Canvas, Color, rgb};
use cp_ui::{Icon, IconCache, Theme};

use crate::build::{F, Item, Look, PadLook, Ring, Shade, Tone, amber, src_color};
use crate::{Ctl, R, View};

pub(crate) fn font(th: &Theme, f: F) -> Font {
    let px = |v: f32| th.s(v) as u16;
    match f {
        F::Normal => Font::new(0, px(12.0), 400),
        F::Bold => Font::new(0, px(12.0), 700),
        F::Small => Font::new(0, px(11.0), 400),
        F::Mono => th.font_mono(),
        F::Head => Font::new(0, px(11.0), 600),
        F::Tiny => Font::new(0, px(10.0), 700),
        F::Title => Font::new(0, px(13.0), 700),
    }
}

/// L'espacement des lettres d'une police (les titres en capitales).
pub(crate) fn track(th: &Theme, f: F) -> f32 {
    match f {
        F::Head => th.s(0.55),
        F::Tiny => th.s(0.5),
        _ => 0.0,
    }
}

/// Les teintes derivees du theme.
/// Les teintes de la maquette du 20 decembre, tirees du theme (sur un theme
/// gris #323232 : carte #3d3d3d, bande #373737, creux #2a2a2a, bord #262626,
/// case #454545, corps de bouton #4a4a4a).
pub(crate) struct Pal {
    pub(crate) card: Color,
    pub(crate) card_line: Color,
    pub(crate) head: Color,
    pub(crate) well: Color,
    pub(crate) sunk: Color,
    pub(crate) sunk_line: Color,
    pub(crate) hov: Color,
    /// Le texte pose sur l'accent.
    pub(crate) on_accent: Color,
    /// Les bords fins (cases, cartes, bandes).
    pub(crate) line: Color,
    /// Le fond d'une case (bouton, puce, segment).
    pub(crate) chip: Color,
    /// Le corps d'un bouton rotatif.
    pub(crate) knob: Color,
    /// Les noms sous les boutons, les titres des panneaux.
    pub(crate) label: Color,
    /// Le texte le plus clair (les titres, les champs).
    pub(crate) bright: Color,
    /// Une valeur au survol.
    pub(crate) val: Color,
    /// Le fond d'une bulle.
    pub(crate) bubble: Color,
}

pub(crate) fn pal(th: &Theme) -> Pal {
    let black = rgb(0, 0, 0);
    let white = rgb(255, 255, 255);
    let line = th.bg.mix(black, 0.24);
    Pal {
        card: th.panel,
        card_line: line,
        head: th.bg.mix(th.text, 0.03),
        well: th.bg.mix(th.text, 0.03),
        sunk: th.bg.mix(black, 0.16),
        sunk_line: line,
        hov: th.text.fade(0.07),
        on_accent: th.accent.mix(black, 0.78),
        line,
        chip: th.panel.mix(th.text, 0.05),
        knob: th.panel.mix(th.text, 0.08),
        label: th.text.mix(th.bg, 0.17),
        bright: th.text.mix(white, 0.45),
        val: th.accent.mix(white, 0.35),
        bubble: th.bg.mix(black, 0.45),
    }
}

/// Une couleur plus opaque (le bord d'une teinte).
fn stronger(c: Color, k: f32) -> Color {
    Color {
        a: (c.a as f32 * k).min(255.0) as u8,
        ..c
    }
}

/// Le point d'un bouton tourne pour la valeur `v` (270 degres, l'ecart en
/// bas).
fn knob_pt(cx: f32, cy: f32, r: f32, v: f64) -> (f32, f32) {
    let a = (-135.0 + 270.0 * v.clamp(0.0, 1.0)) as f32 * std::f32::consts::PI / 180.0;
    (cx + r * a.sin(), cy - r * a.cos())
}

#[allow(clippy::too_many_arguments)]
fn arc(cv: &mut Canvas<'_>, cx: f32, cy: f32, r: f32, v0: f64, v1: f64, w: f32, c: Color) {
    let (a, b) = (v0.min(v1), v0.max(v1));
    if b - a < 1e-4 {
        return;
    }
    // Un polygone : l'arc exterieur, puis l'interieur a l'envers. Un seul
    // remplissage, sans les recouvrements d'un trait (et dix fois moins
    // cher).
    let n = ((b - a) * (r as f64).max(8.0) * 1.2)
        .ceil()
        .clamp(3.0, 96.0) as usize;
    let (ro, ri) = (r + w / 2.0, (r - w / 2.0).max(0.0));
    let mut p = Path::new();
    for i in 0..=n {
        let v = a + (b - a) * i as f64 / n as f64;
        let (x, y) = knob_pt(cx, cy, ro, v);
        if i == 0 {
            p.move_to(x, y);
        } else {
            p.line_to(x, y);
        }
    }
    for i in (0..=n).rev() {
        let v = a + (b - a) * i as f64 / n as f64;
        let (x, y) = knob_pt(cx, cy, ri, v);
        p.line_to(x, y);
    }
    p.close();
    cv.fill_path(&p, c);
}

/// Un rectangle arrondi. Grand, il est pose sur des pixels entiers : cp_gfx
/// remplit alors ses bandes droites en lignes pleines et pose ses coins par
/// un masque garde par rayon (le chemin general tramait toute la surface).
#[allow(clippy::too_many_arguments)]
fn rrect(cv: &mut Canvas<'_>, x: f32, y: f32, w: f32, h: f32, r: f32, c: Color) {
    if w <= 0.0 || h <= 0.0 || c.a == 0 {
        return;
    }
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    if r < 1.0 {
        cv.fill_rect(x, y, w, h, c);
        return;
    }
    if w * h < 1200.0 {
        cv.fill_round_rect(x, y, w, h, r, c);
        return;
    }
    let (x0, y0, x1, y1) = (x.round(), y.round(), (x + w).round(), (y + h).round());
    cv.fill_round_rect(x0, y0, x1 - x0, y1 - y0, r, c);
}

/// Le contour d'un rectangle arrondi, `t` px vers l'interieur, pose sur des
/// pixels entiers (les cotes droits pleins, les coins par leur masque).
#[allow(clippy::too_many_arguments)]
fn rline(cv: &mut Canvas<'_>, x: f32, y: f32, w: f32, h: f32, r: f32, t: f32, c: Color) {
    if w <= 0.0 || h <= 0.0 || c.a == 0 {
        return;
    }
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    let (x0, y0, x1, y1) = (x.round(), y.round(), (x + w).round(), (y + h).round());
    if r < 1.0 {
        cv.stroke_rect(x0, y0, x1 - x0, y1 - y0, t, c);
        return;
    }
    cv.stroke_round_rect(x0, y0, x1 - x0, y1 - y0, r, t, c);
}

/// Une icone centree dans un rectangle.
impl View {
    /// Dessine la derniere image construite.
    pub fn draw(
        &self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        icons: &mut IconCache,
        th: &Theme,
    ) {
        let clips: Vec<(u8, R)> = self
            .items()
            .iter()
            .filter_map(|i| match i.look {
                Look::Clip(z) => Some((z, i.r)),
                _ => None,
            })
            .collect();
        let p = pal(th);
        let mut cur: Option<u8> = None;
        for it in self.items() {
            if it.clip != cur {
                if cur.is_some() {
                    cv.pop_clip();
                }
                cur = it.clip;
                if let Some(z) = cur {
                    let r = clips
                        .iter()
                        .find(|c| c.0 == z)
                        .map_or(R::default(), |c| c.1);
                    cv.push_clip(r.x, r.y, r.w, r.h);
                }
            }
            // Hors de la zone a repeindre (et de la zone qui defile) : rien.
            let c = cv.clip();
            let m = th.s(16.0);
            if it.r.x - m > c.right() as f32
                || it.r.right() + m < c.x as f32
                || it.r.y - m > c.bottom() as f32
                || it.r.bottom() + m < c.y as f32
            {
                continue;
            }
            self.draw_item(cv, text, icons, th, &p, it);
        }
        if cur.is_some() {
            cv.pop_clip();
        }
        // Par-dessus : la zone tiree, la pastille portee, les onglets.
        if let Some(z) = self.zone_preview {
            cv.fill_rect(z.x, z.y, z.w, z.h, th.text.fade(0.08));
            cv.stroke_rect(z.x, z.y, z.w, z.h, 1.0, th.text.fade(0.85));
        }
        // La ou tomberait l'onglet qu'on tire.
        if let Some(z) = self.drop_preview {
            cv.fill_rect(z.x, z.y, z.w, z.h, th.accent.fade(0.16));
            cv.stroke_rect(z.x, z.y, z.w, z.h, 1.0, th.accent);
        }
        if let Some((slot, x, y)) = self.carry {
            let c = src_color(th, slot);
            cv.fill_circle(x, y, th.s(11.0), c.fade(0.25));
            cv.fill_circle(x, y, th.s(5.5), c);
            let l = long_label(slot);
            let f = th.font_small();
            let w = text.measure(f, &l) + th.s(12.0);
            let (bx, by) = (x + th.s(12.0), y + th.s(8.0));
            rrect(cv, bx, by, w, th.s(20.0), th.s(5.0), p.card);
            rline(cv, bx, by, w, th.s(20.0), th.s(5.0), 1.0, c.fade(0.6));
            text.draw_in(cv, f, bx + th.s(6.0), by, w, th.s(20.0), &l, c, Align::Left);
        }
        let (w, h) = (cv.width() as f32, cv.height() as f32);
        self.dock.draw(cv, text, th, w, h, false);
        // Un popover ouvert (menu, saisie, reglages) : par-dessus tout.
        if let Some(pop) = &self.pop {
            pop.draw(cv, th, text, icons);
        }
    }

    /// Le cout de chaque sorte d'element (pour mesurer).
    #[doc(hidden)]
    pub fn draw_profile(
        &self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        icons: &mut IconCache,
        th: &Theme,
    ) -> Vec<(String, f64, usize)> {
        let p = pal(th);
        let mut acc: std::collections::BTreeMap<String, (f64, usize)> = Default::default();
        for it in self.items() {
            let full = format!("{:?}", it.look);
            let mut name = full.split([' ', '(', '{']).next().unwrap_or("").to_string();
            // Les fonds se distinguent par leur teinte (zone, carte, puits...).
            if let Look::Panel(sh) = it.look {
                let sh = format!("{sh:?}");
                name = format!("Panel:{}", sh.split('(').next().unwrap_or(""));
            }
            let t0 = std::time::Instant::now();
            self.draw_item(cv, text, icons, th, &p, it);
            let e = acc.entry(name).or_default();
            e.0 += t0.elapsed().as_secs_f64() * 1000.0;
            e.1 += 1;
        }
        let mut v: Vec<(String, f64, usize)> =
            acc.into_iter().map(|(k, (t, n))| (k, t, n)).collect();
        v.sort_by(|a, b| b.1.total_cmp(&a.1));
        v
    }

    fn hovered(&self, it: &Item) -> bool {
        it.ctl != Ctl::None && self.hover == it.ctl
    }

    fn draw_item(
        &self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        icons: &mut IconCache,
        th: &Theme,
        p: &Pal,
        it: &Item,
    ) {
        let r = it.r;
        let s = th.scale;
        let rad = th.s(4.0);
        let hov = self.hovered(it);
        match &it.look {
            Look::Sample { name } => {
                rrect(
                    cv,
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    rad,
                    if hov {
                        p.sunk.mix(th.text, 0.04)
                    } else {
                        p.sunk
                    },
                );
                // Le bord en tirets.
                let c = p.label.mix(th.bg, 0.45);
                let (dash, gap) = (th.s(4.0), th.s(3.0));
                let mut x = r.x + rad;
                while x < r.right() - rad {
                    let w = dash.min(r.right() - rad - x);
                    cv.fill_rect(x, r.y, w, 1.0, c);
                    cv.fill_rect(x, r.bottom() - 1.0, w, 1.0, c);
                    x += dash + gap;
                }
                let mut y = r.y + rad;
                while y < r.bottom() - rad {
                    let h = dash.min(r.bottom() - rad - y);
                    cv.fill_rect(r.x, y, 1.0, h, c);
                    cv.fill_rect(r.right() - 1.0, y, 1.0, h, c);
                    y += dash + gap;
                }
                // Une petite onde, puis le nom.
                let wx = r.x + th.s(8.0);
                for (k, hh) in [4.0f32, 8.0, 5.0, 10.0, 6.0].iter().enumerate() {
                    let h = th.s(*hh);
                    cv.fill_rect(
                        wx + th.s(2.0) * k as f32,
                        r.cy() - h / 2.0,
                        1.0,
                        h,
                        th.accent,
                    );
                }
                text.draw_in(
                    cv,
                    th.font_small(),
                    r.x + th.s(22.0),
                    r.y,
                    r.w - th.s(28.0),
                    r.h,
                    name,
                    p.bright,
                    Align::Left,
                );
            }
            Look::Menu { label, on, enabled } => {
                // Une puce de menu : la case, le nom, une petite fleche.
                let hv = hov && *enabled;
                let (bg, line, fg) = if *on {
                    (th.accent, None, p.on_accent)
                } else {
                    (
                        if hv {
                            p.chip.mix(th.text, 0.06)
                        } else {
                            p.chip
                        },
                        Some(p.line),
                        p.bright,
                    )
                };
                let fg = if *enabled { fg } else { th.text_faint };
                rrect(cv, r.x, r.y, r.w, r.h, rad, bg);
                if let Some(l) = line {
                    rline(cv, r.x, r.y, r.w, r.h, rad, 1.0, l);
                }
                let isz = th.s(9.0) as u16;
                text.draw_in(
                    cv,
                    th.font_small(),
                    r.x + th.s(7.0),
                    r.y,
                    r.w - th.s(20.0),
                    r.h,
                    label,
                    fg,
                    Align::Left,
                );
                icons.draw(
                    cv,
                    Icon::ChevronDown,
                    (r.right() - th.s(13.0)).round(),
                    (r.cy() - isz as f32 / 2.0).round(),
                    isz,
                    if *on { fg } else { p.label },
                    false,
                );
            }
            Look::Tab { label, active } => {
                // L'onglet de la maquette : 27 px, arrondi en haut, ouvert en
                // bas ; le choisi a le fond de la carte et un trait d'accent
                // en haut.
                let rr = th.s(5.0);
                let bg = if *active {
                    p.card
                } else if hov {
                    th.bg.mix(th.text, 0.04)
                } else {
                    th.bg
                };
                rrect(cv, r.x, r.y, r.w, r.h + rr, rr, bg);
                rline(cv, r.x, r.y, r.w, r.h + rr, rr, 1.0, p.line);
                if *active {
                    cv.fill_rect(r.x + 1.0, r.bottom() - 1.0, r.w - 2.0, rr + 2.0, bg);
                    cv.fill_rect(r.x + 2.0, r.y + 1.0, r.w - 4.0, th.s(2.0), th.accent);
                } else {
                    cv.fill_rect(r.x, r.bottom(), r.w, rr + 1.0, th.bg);
                }
                text.draw_in_t(
                    cv,
                    font(th, F::Head),
                    r.x + th.s(4.0),
                    r.y + th.s(1.0),
                    r.w - th.s(8.0),
                    r.h,
                    label,
                    if *active {
                        p.bright
                    } else {
                        p.label.mix(th.bg, 0.2)
                    },
                    Align::Center,
                    track(th, F::Head),
                );
            }
            Look::Clip(_) => {}
            Look::Panel(sh) => self.draw_panel(cv, th, p, it, *sh),
            Look::Text {
                s: t,
                font: f,
                color,
                align,
            } => {
                let c = if hov && matches!(it.ctl, Ctl::Sel(_) | Ctl::FxHead(_)) {
                    color.mix(th.text, 0.5)
                } else {
                    *color
                };
                text.draw_in_t(
                    cv,
                    font(th, *f),
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    t,
                    c,
                    *align,
                    track(th, *f),
                );
            }
            Look::Sep => cv.fill_rect(r.x, r.y, r.w, 1.0, p.card.mix(p.line, 0.5)),
            Look::Button {
                label,
                icon,
                on,
                enabled,
                tone,
            } => {
                // La maquette : 4 px d'arrondi, un fond #454545 borde, l'accent
                // plein quand c'est allume ; une icone seule n'a pas de fond.
                let hv = hov && *enabled;
                let (bg, line, fg) = match (tone, on) {
                    (Tone::Accent, _) => (
                        if hv {
                            th.accent.mix(th.text, 0.12)
                        } else {
                            th.accent
                        },
                        None,
                        p.on_accent,
                    ),
                    (Tone::Danger, _) => (
                        th.error.fade(if hv { 0.22 } else { 0.14 }),
                        Some(th.error.fade(0.5)),
                        th.error,
                    ),
                    (Tone::Amber, _) => (
                        amber().fade(if hv { 0.2 } else { 0.12 }),
                        Some(amber().fade(0.45)),
                        amber(),
                    ),
                    (_, true) => (th.accent, None, p.on_accent),
                    _ if label.is_empty() => (
                        if hv { p.chip } else { Color { a: 0, ..p.chip } },
                        None,
                        if hv { p.bright } else { th.text },
                    ),
                    _ => (
                        if hv {
                            p.chip.mix(th.text, 0.06)
                        } else {
                            p.chip
                        },
                        Some(p.line),
                        p.bright,
                    ),
                };
                let fg = if *enabled { fg } else { th.text_faint };
                if bg.a > 0 {
                    rrect(cv, r.x, r.y, r.w, r.h, rad, bg);
                }
                if let Some(l) = line {
                    rline(cv, r.x, r.y, r.w, r.h, rad, 1.0, l);
                }
                let isz = th.s(14.0).min(r.h - th.s(8.0)).max(8.0) as u16;
                let f = if *tone == Tone::Accent || *on {
                    Font::new(0, th.s(11.0) as u16, 700)
                } else {
                    th.font_small()
                };
                let track = if *tone == Tone::Accent && r.h >= th.s(28.0) {
                    th.s(0.6)
                } else {
                    0.0
                };
                match icon {
                    Some(ic) if label.is_empty() => {
                        icons.draw(
                            cv,
                            *ic,
                            (r.cx() - isz as f32 / 2.0).round(),
                            (r.cy() - isz as f32 / 2.0).round(),
                            isz,
                            fg,
                            false,
                        );
                    }
                    Some(ic) => {
                        let lw = text.measure_t(f, label, track);
                        let total = isz as f32 + th.s(5.0) + lw;
                        let x0 = (r.cx() - total / 2.0).round();
                        icons.draw(
                            cv,
                            *ic,
                            x0,
                            (r.cy() - isz as f32 / 2.0).round(),
                            isz,
                            fg,
                            false,
                        );
                        text.draw_in_t(
                            cv,
                            f,
                            x0 + isz as f32 + th.s(5.0),
                            r.y,
                            lw + 2.0,
                            r.h,
                            label,
                            fg,
                            Align::Left,
                            track,
                        );
                    }
                    None => {
                        text.draw_in_t(
                            cv,
                            f,
                            r.x + 2.0,
                            r.y,
                            r.w - 4.0,
                            r.h,
                            label,
                            fg,
                            Align::Center,
                            track,
                        );
                    }
                }
            }
            Look::Seg {
                label,
                icon,
                sel,
                first: _,
                last: _,
            } => {
                // La maquette : des cases plates qui se touchent, bordees,
                // l'accent plein pour celle qui est choisie.
                let bg = if *sel {
                    th.accent
                } else if hov {
                    p.chip.mix(th.text, 0.06)
                } else {
                    p.chip
                };
                cv.fill_rect(r.x, r.y, r.w, r.h, bg);
                rline(cv, r.x, r.y, r.w + 1.0, r.h, 0.0, 1.0, p.line);
                let fg = if *sel { p.on_accent } else { th.text };
                let f = Font::new(0, th.s(10.0) as u16, 700);
                let isz = th.s(13.0).min(r.h - th.s(8.0)).max(8.0) as u16;
                match icon {
                    Some(ic) if label.is_empty() => {
                        icons.draw(
                            cv,
                            *ic,
                            (r.cx() - isz as f32 / 2.0).round(),
                            (r.cy() - isz as f32 / 2.0).round(),
                            isz,
                            fg,
                            false,
                        );
                    }
                    Some(ic) => {
                        let lw = text.measure_t(f, label, th.s(0.4));
                        let total = isz as f32 + th.s(5.0) + lw;
                        let x0 = (r.cx() - total / 2.0).round();
                        icons.draw(
                            cv,
                            *ic,
                            x0,
                            (r.cy() - isz as f32 / 2.0).round(),
                            isz,
                            fg,
                            false,
                        );
                        text.draw_in_t(
                            cv,
                            f,
                            x0 + isz as f32 + th.s(5.0),
                            r.y,
                            lw + 2.0,
                            r.h,
                            label,
                            fg,
                            Align::Left,
                            th.s(0.4),
                        );
                    }
                    None => {
                        text.draw_in_t(
                            cv,
                            f,
                            r.x + 2.0,
                            r.y,
                            r.w - 4.0,
                            r.h,
                            label,
                            fg,
                            Align::Center,
                            th.s(0.4),
                        );
                    }
                }
            }
            Look::Field {
                text: t,
                modified,
                muted,
            } => {
                // Un champ de la barre (preset, instantane) : le creux, le nom,
                // la fleche.
                rrect(
                    cv,
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    rad,
                    if hov {
                        p.sunk.mix(th.text, 0.04)
                    } else {
                        p.sunk
                    },
                );
                let mut x = r.x + th.s(8.0);
                if *modified {
                    cv.fill_circle(x + th.s(3.0), r.cy(), th.s(3.0), amber());
                    x += th.s(11.0);
                }
                let interactive = it.ctl != Ctl::None;
                text.draw_in(
                    cv,
                    font(th, F::Normal),
                    x,
                    r.y,
                    r.right() - x - th.s(if interactive { 20.0 } else { 8.0 }),
                    r.h,
                    t,
                    if *muted { th.text_faint } else { p.bright },
                    Align::Left,
                );
                if interactive {
                    let isz = th.s(10.0) as u16;
                    icons.draw(
                        cv,
                        Icon::ChevronDown,
                        (r.right() - th.s(16.0)).round(),
                        (r.cy() - isz as f32 / 2.0).round(),
                        isz,
                        p.bright,
                        false,
                    );
                }
            }
            Look::Chip {
                label,
                on,
                standby,
                amber: am,
                enabled,
            } => {
                let hv = hov && *enabled;
                let (bg, line, fg) = if *am && *on {
                    (amber(), None, p.on_accent)
                } else if *on {
                    (th.accent, None, p.on_accent)
                } else if *standby {
                    (p.chip, Some(th.accent), th.accent)
                } else {
                    (
                        if hv {
                            p.chip.mix(th.text, 0.06)
                        } else {
                            p.chip
                        },
                        Some(p.line),
                        p.bright,
                    )
                };
                let fg = if *enabled { fg } else { th.text_faint };
                rrect(cv, r.x, r.y, r.w, r.h, rad, bg);
                if let Some(l) = line {
                    rline(cv, r.x, r.y, r.w, r.h, rad, 1.0, l);
                }
                if !label.is_empty() {
                    let f = if *on {
                        Font::new(0, th.s(11.0) as u16, 700)
                    } else {
                        th.font_small()
                    };
                    text.draw_in(
                        cv,
                        f,
                        r.x + 1.0,
                        r.y,
                        r.w - 2.0,
                        r.h,
                        label,
                        fg,
                        Align::Center,
                    );
                }
            }
            Look::IconChip {
                icon,
                on,
                enabled,
                color,
            } => {
                let hv = hov && *enabled;
                let c = color.unwrap_or(th.accent);
                let (bg, line, fg) = if *on {
                    (c, None, p.on_accent)
                } else {
                    (
                        if hv {
                            p.chip.mix(th.text, 0.06)
                        } else {
                            p.chip
                        },
                        Some(p.line),
                        th.text,
                    )
                };
                let fg = if *enabled { fg } else { th.text_faint };
                rrect(cv, r.x, r.y, r.w, r.h, rad, bg);
                if let Some(l) = line {
                    rline(cv, r.x, r.y, r.w, r.h, rad, 1.0, l);
                }
                let sz = th.s(13.0).min(r.h - 4.0).min(r.w - 2.0).max(8.0) as u16;
                icons.draw(
                    cv,
                    *icon,
                    (r.cx() - sz as f32 / 2.0).round(),
                    (r.cy() - sz as f32 / 2.0).round(),
                    sz,
                    fg,
                    false,
                );
            }
            Look::Pill {
                color,
                label,
                driven,
            } => {
                // Une pastille ronde (X, Y du pad) : la source qui la mene la
                // borde de sa couleur.
                let rr = r.h / 2.0;
                rrect(
                    cv,
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    rr,
                    if hov {
                        p.chip.mix(th.text, 0.06)
                    } else {
                        p.chip
                    },
                );
                rline(
                    cv,
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    rr,
                    1.0,
                    if *driven { *color } else { p.line },
                );
                text.draw_in(
                    cv,
                    th.font_small(),
                    r.x + th.s(20.0),
                    r.y,
                    r.w - th.s(24.0),
                    r.h,
                    label,
                    p.bright,
                    Align::Left,
                );
            }
            Look::Scroll { pos, len, active } => {
                let c = if hov || *active {
                    th.text.fade(0.38)
                } else {
                    th.text.fade(0.2)
                };
                rrect(cv, r.x, r.y + pos, r.w, *len, r.w / 2.0, c);
            }
            Look::Search { focus, .. } => {
                rrect(cv, r.x, r.y, r.w, r.h, rad, p.sunk);
                let line = if *focus {
                    th.accent.fade(0.7)
                } else if hov {
                    p.sunk_line.mix(th.text, 0.2)
                } else {
                    p.sunk_line
                };
                rline(cv, r.x, r.y, r.w, r.h, rad, 1.0, line);
                let isz = th.s(14.0) as u16;
                icons.draw(
                    cv,
                    Icon::Search,
                    (r.x + th.s(9.0)).round(),
                    (r.cy() - isz as f32 / 2.0).round(),
                    isz,
                    th.text_dim,
                    false,
                );
                let mut tf = self.search.clone();
                let tx = r.x + th.s(26.0);
                let inner = R::new(tx, r.y + 1.0, r.right() - tx - 2.0, r.h - 2.0);
                // Le champ peint son propre fond : celui du creux.
                let mut th2 = th.clone();
                th2.field = p.sunk;
                th2.accent = Color { a: 0, ..th.accent };
                tf.draw_ex(
                    cv, text, &th2, inner.x, inner.y, inner.w, inner.h, *focus, "Filter", 0.0,
                );
            }
            Look::Badge { text: t, color } => {
                rrect(cv, r.x, r.y, r.w, r.h, r.h / 2.0, color.fade(0.16));
                text.draw_in(
                    cv,
                    th.font_small(),
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    t,
                    *color,
                    Align::Center,
                );
            }
            Look::Glyph { icon, color } => {
                let sz = th.s(14.0).min(r.h).min(r.w).max(8.0) as u16;
                let sz = if r.w > th.s(60.0) && r.h > th.s(60.0) {
                    th.s(22.0) as u16
                } else {
                    sz
                };
                icons.draw(
                    cv,
                    *icon,
                    (r.cx() - sz as f32 / 2.0).round(),
                    (r.cy() - sz as f32 / 2.0).round(),
                    sz,
                    *color,
                    false,
                );
            }
            Look::Wave { pts, color, phase } => {
                rrect(cv, r.x, r.y, r.w, r.h, rad, p.sunk);
                rline(cv, r.x, r.y, r.w, r.h, rad, 1.0, p.sunk_line);
                let ir = R::new(
                    r.x + th.s(8.0),
                    r.y + th.s(8.0),
                    r.w - th.s(16.0),
                    r.h - th.s(16.0),
                );
                cv.fill_rect(ir.x, ir.cy().round(), ir.w, 1.0, th.text.fade(0.07));
                cv.fill_rect(
                    ir.cx().round(),
                    r.y + th.s(4.0),
                    1.0,
                    r.h - th.s(8.0),
                    th.text.fade(0.05),
                );
                let mut path = Path::new();
                for (i, (t, v)) in pts.iter().enumerate() {
                    let (x, y) = (ir.x + ir.w * *t, ir.bottom() - ir.h * *v);
                    if i == 0 {
                        path.move_to(x, y);
                    } else {
                        path.line_to(x, y);
                    }
                }
                cv.stroke_path(&path, 2.0 * s, *color);
                if let Some((t, v)) = phase {
                    let x = ir.x + ir.w * *t;
                    cv.fill_rect(
                        x.round(),
                        r.y + th.s(4.0),
                        1.0,
                        r.h - th.s(8.0),
                        th.text.fade(0.22),
                    );
                    cv.fill_circle(
                        x,
                        ir.bottom() - ir.h * *v,
                        th.s(4.0),
                        color.mix(th.text, 0.4),
                    );
                }
            }
            Look::Knob {
                v,
                rings,
                live,
                label,
                value,
                hl,
                size,
                enabled,
                bipolar,
                dim,
                ..
            } => {
                // Le bouton de la maquette : 32 px, une piste de 3 px, un corps
                // #4a4a4a, une aiguille claire ; une ligne sous lui (le nom, la
                // valeur au geste) ; une bulle pour un petit bouton sans nom.
                let ks = if label.is_empty() {
                    size.min(r.w).min(r.h)
                } else {
                    size.min(r.w).min(r.h - th.s(16.0)).min(th.s(32.0))
                }
                .max(th.s(12.0));
                let cx = r.cx();
                let cy = if label.is_empty() {
                    r.cy()
                } else {
                    r.y + th.s(5.0) + ks / 2.0
                };
                let live_txt = hov || self.gesture_on(&it.ctl);
                let rt = ks / 2.0 - th.s(2.0);
                let tw0 = if ks < th.s(24.0) { 2.5 * s } else { 3.0 * s };
                // Les anneaux de modulation, dehors.
                let mut rm = rt + th.s(4.0);
                for g in rings {
                    let Ring {
                        lo,
                        hi,
                        color,
                        thin,
                        dim: rd,
                    } = g;
                    let c = if *rd { th.text_faint.fade(0.6) } else { *color };
                    arc(
                        cv,
                        cx,
                        cy,
                        rm,
                        *lo,
                        *hi,
                        if *thin { 1.5 * s } else { 2.5 * s },
                        c,
                    );
                    rm += if *thin { 2.0 * s } else { 3.0 * s };
                }
                // La piste, puis la valeur.
                arc(cv, cx, cy, rt, 0.0, 1.0, tw0, p.sunk);
                let base_c = if !*enabled {
                    th.text_faint
                } else if *dim {
                    th.text_dim.mix(p.sunk, 0.35)
                } else {
                    th.accent
                };
                if *bipolar {
                    arc(cv, cx, cy, rt, 0.5, *v, tw0, base_c);
                } else {
                    arc(cv, cx, cy, rt, 0.0, *v, tw0, base_c);
                }
                // Le corps et son aiguille (la base).
                let rb = (rt - tw0 - s).max(2.0);
                cv.fill_circle(cx, cy, rb, p.knob);
                let (px, py) = knob_pt(cx, cy, (rb - s).max(1.0), *v);
                let needle = if *enabled && !*dim {
                    p.bright
                } else {
                    th.text_dim
                };
                cv.line(cx, cy, px, py, 2.0 * s, needle);
                // Le point : ce qui joue.
                if let Some(lv) = live {
                    if (lv - v).abs() > 0.004 || !rings.is_empty() {
                        let (lx, ly) = knob_pt(cx, cy, rt, *lv);
                        cv.fill_circle(lx, ly, (tw0 * 0.8).max(2.0), p.bright);
                    }
                }
                if let Some(c) = hl {
                    cv.stroke_circle(cx, cy, rt + th.s(4.0), 1.5 * s, c.fade(0.9));
                }
                if hov && self.carry.is_some() {
                    cv.stroke_circle(cx, cy, rt + th.s(4.0), 2.0 * s, th.accent);
                }
                // Le mode Map : chaque bouton qu'on peut lier porte un fin
                // anneau de la couleur de la source choisie.
                if self.map && *enabled && self.linkable(&it.ctl) {
                    let c = crate::build::src_color(th, self.sel_slot);
                    cv.stroke_circle(cx, cy, rt + th.s(4.0), 1.2 * s, c.fade(0.7));
                }
                if !label.is_empty() {
                    let ty = cy + ks / 2.0 + th.s(3.0);
                    let (t, c) = if live_txt && !value.is_empty() {
                        (value, p.val)
                    } else if *enabled {
                        (label, p.label)
                    } else {
                        (label, th.text_faint)
                    };
                    text.draw_in(
                        cv,
                        th.font_small(),
                        r.x - th.s(8.0),
                        ty,
                        r.w + th.s(16.0),
                        th.s(14.0),
                        t,
                        c,
                        Align::Center,
                    );
                } else if live_txt && !value.is_empty() {
                    // Un petit bouton sans nom : la valeur en bulle au-dessus.
                    let f = th.font_small();
                    let w = text.measure(f, value) + th.s(12.0);
                    let h = th.s(16.0);
                    let (bx, by) = (cx - w / 2.0, cy - ks / 2.0 - h - th.s(2.0));
                    rrect(cv, bx, by, w, h, th.s(3.0), p.bubble);
                    text.draw_in(cv, f, bx, by, w, h, value, p.val, Align::Center);
                }
            }
            Look::Fader { v, label, enabled } => {
                let rr = (r.h / 2.0).min(rad);
                rrect(cv, r.x, r.y, r.w, r.h, rr, p.sunk);
                rline(cv, r.x, r.y, r.w, r.h, rr, 1.0, p.sunk_line);
                let fw = (r.w * *v as f32).clamp(0.0, r.w);
                if fw > 1.0 {
                    rrect(
                        cv,
                        r.x,
                        r.y,
                        fw,
                        r.h,
                        rr,
                        if *enabled {
                            th.accent.fade(if hov { 0.7 } else { 0.55 })
                        } else {
                            th.text_faint.fade(0.3)
                        },
                    );
                }
                if !label.is_empty() && r.h >= th.s(10.0) {
                    text.draw_in(
                        cv,
                        th.font_small(),
                        r.x,
                        r.y,
                        r.w,
                        r.h,
                        label,
                        th.text,
                        Align::Center,
                    );
                }
            }
            Look::Range { lo, hi } => {
                // La maquette : une piste de 6 px, l'accent entre deux poignees
                // claires de 8 x 14.
                let th6 = th.s(6.0).min(r.h);
                let ty = r.cy() - th6 / 2.0;
                rrect(cv, r.x, ty, r.w, th6, th6 / 2.0, p.sunk);
                let (a, b) = (r.x + r.w * *lo as f32, r.x + r.w * *hi as f32);
                rrect(cv, a, ty, (b - a).max(1.0), th6, th6 / 2.0, th.accent);
                let (hw, hh) = (th.s(8.0), th.s(14.0));
                for x in [a, b] {
                    rrect(
                        cv,
                        x - hw / 2.0,
                        r.cy() - hh / 2.0,
                        hw,
                        hh,
                        th.s(2.0),
                        p.bright,
                    );
                }
            }
            Look::Pad(pl) => self.draw_pad(cv, th, p, r, pl),
            Look::Dot { color, hollow } => {
                let rr = r.w.min(r.h) / 2.0;
                if hov {
                    cv.fill_circle(r.cx(), r.cy(), rr * 2.1, color.fade(0.3));
                }
                cv.fill_circle(r.cx(), r.cy(), rr, rgb(0, 0, 0).fade(0.45));
                if *hollow {
                    cv.stroke_circle(r.cx(), r.cy(), rr - 1.0, 1.5 * s, *color);
                } else {
                    cv.fill_circle(r.cx(), r.cy(), rr - 1.0, *color);
                }
            }
            Look::Tile {
                title,
                color,
                on,
                count,
                shape,
                phase,
                sel,
                hl,
            } => {
                let rr = th.s(4.0);
                let (bg, line) = if *sel {
                    (p.knob, *color)
                } else if *hl || hov {
                    (p.well.mix(th.text, 0.04), p.line.mix(th.text, 0.15))
                } else {
                    (p.well, p.line)
                };
                rrect(cv, r.x, r.y, r.w, r.h, rr, p.well);
                rrect(cv, r.x, r.y, r.w, r.h, rr, bg);
                rline(cv, r.x, r.y, r.w, r.h, rr, 1.0, line);
                // La maquette : le nom en 10 px, le compte a droite s'il y en a.
                let tx = r.x + th.s(14.0);
                let tf = Font::new(0, th.s(10.0) as u16, 400);
                text.draw_in(
                    cv,
                    tf,
                    tx,
                    r.y + th.s(1.0),
                    r.right() - tx - if *count > 0 { th.s(16.0) } else { th.s(3.0) },
                    th.s(16.0),
                    title,
                    if *on { th.text } else { th.text_dim },
                    Align::Left,
                );
                if *count > 0 {
                    let t = if *count > 9 {
                        "9+".to_string()
                    } else {
                        count.to_string()
                    };
                    text.draw_in(
                        cv,
                        Font::new(0, th.s(10.0) as u16, 400),
                        r.x,
                        r.y + th.s(1.0),
                        r.w - th.s(4.0),
                        th.s(16.0),
                        &t,
                        th.text_dim,
                        Align::Right,
                    );
                }
                let vr = R::new(
                    r.x + th.s(6.0),
                    r.y + th.s(18.0),
                    r.w - th.s(12.0),
                    (r.h - th.s(22.0)).max(th.s(6.0)),
                );
                let c = if *on {
                    color.fade(0.9)
                } else {
                    th.text_faint.fade(0.45)
                };
                let slot = match it.ctl {
                    Ctl::Tile(sl) => sl,
                    _ => 0,
                };
                let mut path = Path::new();
                let mut first = true;
                let mut to = |x: f32, y: f32, path: &mut Path| {
                    let (px, py) = (vr.x + vr.w * x, vr.bottom() - vr.h * y);
                    if first {
                        path.move_to(px, py);
                        first = false;
                    } else {
                        path.line_to(px, py);
                    }
                };
                match (shape, band_of(slot)) {
                    (Some((sh, curve)), _) => {
                        if *on {
                            for i in 0..=48 {
                                let t = i as f64 / 48.0;
                                to(
                                    t as f32,
                                    shape_value(*sh, *curve, t.min(0.99999)) as f32,
                                    &mut path,
                                );
                            }
                        } else {
                            to(0.0, 0.5, &mut path);
                            to(1.0, 0.5, &mut path);
                        }
                    }
                    (None, Some(Band::Env(_))) => {
                        for (x, y) in [(0.0, 0.0), (0.12, 1.0), (0.3, 0.6), (0.7, 0.6), (1.0, 0.0)]
                        {
                            to(x, y, &mut path);
                        }
                    }
                    (None, Some(Band::Seq(n))) => {
                        let hs: [f32; 8] = if n == 1 {
                            [0.7, 0.3, 0.9, 0.2, 0.6, 0.15, 0.8, 0.45]
                        } else {
                            [0.3, 0.8, 0.15, 0.6, 0.35, 0.95, 0.25, 0.55]
                        };
                        for (i, h) in hs.iter().enumerate() {
                            let x = vr.x + vr.w * (i as f32 + 0.5) / 8.0;
                            cv.fill_rect(
                                (x - s).round(),
                                vr.bottom() - vr.h * h,
                                (2.0 * s).max(1.0),
                                vr.h * h,
                                c,
                            );
                        }
                    }
                    _ => {
                        let pts: &[(f32, f32)] = match slot {
                            231 => &[
                                (0.0, 0.2),
                                (0.3, 0.2),
                                (0.3, 0.6),
                                (0.6, 0.6),
                                (0.6, 0.4),
                                (0.8, 0.4),
                                (0.8, 0.9),
                                (1.0, 0.9),
                            ],
                            232 => &[
                                (0.0, 0.0),
                                (0.0, 0.6),
                                (0.25, 0.6),
                                (0.25, 0.0),
                                (0.4, 0.0),
                                (0.4, 0.9),
                                (0.65, 0.9),
                                (0.65, 0.0),
                                (0.8, 0.0),
                                (0.8, 0.4),
                                (1.0, 0.4),
                            ],
                            233 => &[
                                (0.0, 0.5),
                                (0.15, 0.9),
                                (0.3, 0.2),
                                (0.45, 0.7),
                                (0.6, 0.35),
                                (0.75, 0.95),
                                (0.9, 0.15),
                                (1.0, 0.6),
                            ],
                            _ => &[
                                (0.0, 0.1),
                                (0.33, 0.1),
                                (0.33, 0.5),
                                (0.66, 0.5),
                                (0.66, 0.9),
                                (1.0, 0.9),
                            ],
                        };
                        for (x, y) in pts {
                            to(*x, *y, &mut path);
                        }
                    }
                }
                cv.stroke_path(&path, 1.5 * s, c);
                if let (Some((sh, curve)), Some(ph), true) = (shape, phase, *on) {
                    let t = ph.fract();
                    let v = shape_value(*sh, *curve, t);
                    cv.fill_circle(
                        vr.x + vr.w * t as f32,
                        vr.bottom() - vr.h * v as f32,
                        2.2 * s,
                        th.text,
                    );
                }
            }
            Look::Steps {
                n,
                vals,
                len,
                play,
                origin,
                color,
                bools,
            } => {
                // La maquette : une case par pas (2 px d'ecart, arrondi 2), le
                // premier de chaque temps plus clair ; les valeurs en barres
                // depuis le bas.
                let n = (*n).max(1) as usize;
                let gap = th.s(2.0);
                let cw = (r.w - gap * (n - 1) as f32) / n as f32;
                let rr = th.s(2.0);
                for (k, v) in vals.iter().enumerate().take(n) {
                    let x = r.x + (cw + gap) * k as f32;
                    let a = if (k as u8) < *len { 1.0 } else { 0.3 };
                    let beat = k % 4 == 0;
                    let lit = if beat {
                        color.mix(rgb(255, 255, 255), 0.2)
                    } else {
                        *color
                    };
                    rrect(cv, x, r.y, cw, r.h, rr, p.sunk);
                    if *bools {
                        if *v > 0.5 {
                            rrect(cv, x, r.y, cw, r.h, rr, lit.fade(a));
                        }
                    } else {
                        let y0 = r.bottom() - r.h * *origin as f32;
                        let y1 = r.bottom() - r.h * (*v as f32).max(0.06);
                        let (top, bot) = (y0.min(y1), y0.max(y1));
                        cv.fill_rect(x, top, cw, (bot - top).max(1.5), lit.fade(0.9 * a));
                    }
                    if *play == Some(k as u8) {
                        rline(cv, x, r.y, cw, r.h, rr, 1.5 * s, p.bright);
                    }
                }
                if *origin > 0.0 && !*bools {
                    let y0 = r.bottom() - r.h * *origin as f32;
                    cv.fill_rect(r.x, y0, r.w, 1.0, th.text_faint.fade(0.6));
                }
            }
            Look::Curve { pts, color, level } => {
                let ir = r.inset(th.s(3.0));
                let mut path = Path::new();
                for (i, (t, v)) in pts.iter().enumerate() {
                    let (x, y) = (ir.x + ir.w * *t, ir.bottom() - ir.h * *v);
                    if i == 0 {
                        path.move_to(x, y);
                    } else {
                        path.line_to(x, y);
                    }
                }
                cv.stroke_path(&path, 1.75 * s, *color);
                if let Some(l) = level {
                    if *l > 0.001 {
                        let y = ir.bottom() - ir.h * l.clamp(0.0, 1.0);
                        cv.fill_rect(ir.x, y, ir.w, 1.0, th.text.fade(0.7));
                    }
                }
            }
            Look::Key { black, lit } => {
                let c = match (black, lit) {
                    (_, true) => th.accent,
                    (true, false) => rgb(28, 28, 30),
                    (false, false) => {
                        if hov {
                            rgb(240, 240, 240)
                        } else {
                            rgb(222, 222, 224)
                        }
                    }
                };
                rrect(cv, r.x, r.y - th.s(4.0), r.w, r.h + th.s(4.0), th.s(3.0), c);
                if !black {
                    cv.fill_rect(r.x, r.y, r.w, 1.0, rgb(0, 0, 0).fade(0.25));
                }
            }
            Look::SrcLabel { dots, label } => {
                if hov {
                    rrect(
                        cv,
                        r.x - th.s(3.0),
                        r.y + 1.0,
                        r.w + th.s(3.0),
                        r.h - 2.0,
                        th.s(4.0),
                        p.hov,
                    );
                }
                let mut x = r.x;
                let dr = th.s(3.5);
                for (c, hollow) in dots {
                    if *hollow {
                        cv.stroke_circle(x + dr, r.cy(), dr, 1.2 * s, c.fade(0.6));
                    } else {
                        cv.fill_circle(x + dr, r.cy(), dr, *c);
                    }
                    x += dr * 2.0 + th.s(3.0);
                }
                if !label.is_empty() {
                    let c = dots
                        .first()
                        .map_or(th.text_faint, |d| d.0.mix(th.text, 0.3));
                    text.draw_in(
                        cv,
                        th.font_small(),
                        x + th.s(1.0),
                        r.y,
                        r.right() - x,
                        r.h,
                        label,
                        c,
                        Align::Left,
                    );
                }
            }
        }
    }

    fn draw_panel(&self, cv: &mut Canvas<'_>, th: &Theme, p: &Pal, it: &Item, sh: Shade) {
        let r = it.r;
        if r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        let hov = self.hovered(it);
        match sh {
            Shade::Zone => {
                cv.fill_rect(r.x, r.y, r.w, r.h, th.bg);
                if let Ctl::Seam(_) = it.ctl {
                    if hov {
                        cv.fill_rect(r.cx() - 0.5, r.y, 1.0, r.h, th.accent.fade(0.7));
                    }
                }
            }
            Shade::Bar => {
                // La barre du haut de la maquette : le fond de la fenetre.
                cv.fill_rect(r.x, r.y, r.w, r.h, th.bg);
            }
            Shade::Card => {
                // La carte d'un module : #3d3d3d, bord fin, 6 px, sans ombre.
                let rr = th.s(6.0);
                rrect(cv, r.x, r.y, r.w, r.h, rr, p.card);
                rline(cv, r.x, r.y, r.w, r.h, rr, 1.0, p.line);
                if matches!(it.ctl, Ctl::FxHead(_)) && hov {
                    rrect(
                        cv,
                        r.x + 1.0,
                        r.y + 1.0,
                        r.w - 2.0,
                        r.h - 2.0,
                        rr - 1.0,
                        p.hov,
                    );
                }
            }
            Shade::Head => {
                // La bande de titre d'un module (24 px, #373737).
                let c = if hov {
                    p.head.mix(th.text, 0.04)
                } else {
                    p.head
                };
                cv.fill_rect(r.x, r.y, r.w, r.h, c);
                cv.fill_rect(r.x, r.bottom() - 1.0, r.w, 1.0, p.line);
            }
            Shade::Sunk => {
                // Un creux (un dessin, un affichage) : #2a2a2a, 4 px.
                rrect(cv, r.x, r.y, r.w, r.h, th.s(4.0), p.sunk);
            }
            Shade::Well => {
                // Une bande dans un module (#373737, bord fin, 5 px).
                let rr = th.s(5.0);
                let c = if hov && it.ctl != Ctl::None {
                    p.well.mix(th.text, 0.04)
                } else {
                    p.well
                };
                rrect(cv, r.x, r.y, r.w, r.h, rr, c);
                rline(cv, r.x, r.y, r.w, r.h, rr, 1.0, p.line);
            }
            Shade::Group => {
                rrect(cv, r.x, r.y, r.w, r.h, th.s(4.0), p.card);
            }
            Shade::Nothing => {}
            Shade::Flat(c) => cv.fill_rect(r.x, r.y, r.w, r.h, c),
            Shade::Tint(c) => {
                let rr = th.s(5.0);
                rrect(cv, r.x, r.y, r.w, r.h, rr, p.well);
                rrect(cv, r.x, r.y, r.w, r.h, rr, c);
                rline(cv, r.x, r.y, r.w, r.h, rr, 1.0, stronger(c, 3.5));
            }
            Shade::Drop => {
                let rr = th.s(9.0);
                rrect(cv, r.x, r.y, r.w, r.h, rr, th.text.fade(0.015));
                // Des tirets sur le pourtour.
                let c = p.card_line.mix(th.text, 0.1);
                let (dash, gap) = (th.s(6.0), th.s(5.0));
                let mut x = r.x + rr;
                while x < r.right() - rr {
                    let w = dash.min(r.right() - rr - x);
                    cv.fill_rect(x, r.y, w, 1.0, c);
                    cv.fill_rect(x, r.bottom() - 1.0, w, 1.0, c);
                    x += dash + gap;
                }
                let mut y = r.y + rr;
                while y < r.bottom() - rr {
                    let h = dash.min(r.bottom() - rr - y);
                    cv.fill_rect(r.x, y, 1.0, h, c);
                    cv.fill_rect(r.right() - 1.0, y, 1.0, h, c);
                    y += dash + gap;
                }
            }
        }
    }

    fn draw_pad(&self, cv: &mut Canvas<'_>, th: &Theme, p: &Pal, r: R, pl: &PadLook) {
        // Tout reste dans le carre : la lueur du point ne deborde pas sur la
        // carte (la ou la comparaison des images ne repeint pas).
        cv.push_clip(r.x, r.y, r.w, r.h);
        self.draw_pad_in(cv, th, p, r, pl);
        cv.pop_clip();
    }

    fn draw_pad_in(&self, cv: &mut Canvas<'_>, th: &Theme, p: &Pal, r: R, pl: &PadLook) {
        let s = th.scale;
        let rr = th.s(8.0);
        rrect(cv, r.x, r.y, r.w, r.h, rr, p.sunk);
        let px = |x: f64| r.x + r.w * x as f32;
        let py = |y: f64| r.bottom() - r.h * y as f32;
        // La grille, fixe : elle ne bouge jamais avec le point.
        let g = if pl.grains.is_empty() {
            8
        } else {
            pl.grid.max(2)
        };
        for i in 1..g {
            let k = i as f32 / g as f32;
            let c = if i * 2 == g {
                th.text.fade(0.09)
            } else {
                th.text.fade(0.045)
            };
            cv.fill_rect((r.x + r.w * k).round(), r.y + 1.0, 1.0, r.h - 2.0, c);
            cv.fill_rect(r.x + 1.0, (r.y + r.h * k).round(), r.w - 2.0, 1.0, c);
        }
        for (gx, gy) in &pl.grains {
            cv.stroke_circle(
                px(*gx),
                py(*gy),
                r.w / g as f32 / 2.0,
                1.0,
                th.text_faint.fade(0.25),
            );
            cv.fill_circle(px(*gx), py(*gy), 1.5 * s, th.text_dim);
        }
        if let Some(z) = pl.zone {
            let (x0, x1, y0, y1) = (px(z[0]), px(z[1]), py(z[3]), py(z[2]));
            let veil = th.bg.fade(0.55);
            cv.fill_rect(r.x, r.y, r.w, y0 - r.y, veil);
            cv.fill_rect(r.x, y1, r.w, r.bottom() - y1, veil);
            cv.fill_rect(r.x, y0, x0 - r.x, y1 - y0, veil);
            cv.fill_rect(x1, y0, r.right() - x1, y1 - y0, veil);
            cv.stroke_rect(x0, y0, x1 - x0, y1 - y0, 1.0, th.accent.fade(0.7));
        }
        if let Some(f) = &pl.figure {
            let mut path = Path::new();
            for (i, (x, y)) in f.iter().enumerate() {
                if i == 0 {
                    path.move_to(px(*x), py(*y));
                } else {
                    path.line_to(px(*x), py(*y));
                }
            }
            cv.stroke_path(&path, 1.25 * s, th.accent.fade(0.35));
        }
        rline(cv, r.x, r.y, r.w, r.h, rr, 1.0, p.sunk_line);
        // Le sillage : il s'efface avec l'age, plus net vers le point.
        for w in pl.trail.windows(2) {
            if w[1].3 {
                continue;
            }
            let a = w[1].2;
            if a <= 0.0 {
                continue;
            }
            cv.line(
                px(w[0].0),
                py(w[0].1),
                px(w[1].0),
                py(w[1].1),
                (1.0 + 2.0 * a) * s,
                th.accent.fade(0.06 + 0.55 * a * a),
            );
        }
        let (dx, dy) = (px(pl.x), py(pl.y));
        // Les reperes sur les bords (la ou il est), a la couleur de ce qui
        // mene l'axe.
        let cx_c = pl.drive_x.unwrap_or(th.accent);
        let cy_c = pl.drive_y.unwrap_or(th.accent);
        let tick = th.s(7.0);
        let tw0 = (2.0 * s).max(1.5);
        rrect(cv, dx - tw0 / 2.0, r.y, tw0, tick, tw0 / 2.0, cx_c);
        rrect(
            cv,
            dx - tw0 / 2.0,
            r.bottom() - tick,
            tw0,
            tick,
            tw0 / 2.0,
            cx_c,
        );
        rrect(cv, r.x, dy - tw0 / 2.0, tick, tw0, tw0 / 2.0, cy_c);
        rrect(
            cv,
            r.right() - tick,
            dy - tw0 / 2.0,
            tick,
            tw0,
            tw0 / 2.0,
            cy_c,
        );
        // L'ancre.
        let (ax, ay) = (px(pl.ax), py(pl.ay));
        let dot = (r.w * 0.024).clamp(th.s(5.0), th.s(8.0));
        if (ax - dx).abs() + (ay - dy).abs() > r.w * 0.01 {
            cv.stroke_circle(ax, ay, dot * 0.8, 1.5 * s, th.text.fade(0.35));
        }
        // Les sauts : une trainee qui file du depart a l'arrivee, des
        // etincelles qui s'ecartent, une onde a l'arrivee, un fantome au
        // depart. Tout reste dans le carre du pad (image partielle).
        let jumps = !pl.jumps.is_empty();
        if jumps && cv.push_clip(r.x, r.y, r.w, r.h) {
            for &(fx, fy, tx, ty, u) in &pl.jumps {
                let left = 1.0 - u;
                let e = 1.0 - left * left * left;
                let (ax, ay, zx, zy) = (px(fx), py(fy), px(tx), py(ty));
                let at = |k: f32| (ax + (zx - ax) * k, ay + (zy - ay) * k);
                let head = (e * 1.35).min(1.0);
                let tail = (e * 1.35 - 0.5).clamp(0.0, 1.0);
                let (h0, h1) = (at(tail), at(head));
                cv.line(
                    h0.0,
                    h0.1,
                    h1.0,
                    h1.1,
                    (3.5 * left + 0.8) * s,
                    th.accent.fade(0.75 * left),
                );
                // Les etincelles, de part et d'autre du chemin.
                let (nx, ny) = {
                    let (vx, vy) = (zx - ax, zy - ay);
                    let l = (vx * vx + vy * vy).sqrt().max(1.0);
                    (-vy / l, vx / l)
                };
                for k in 0..7 {
                    let f = (k as f32 + 0.5) / 7.0;
                    if f > head {
                        break;
                    }
                    let spread = ((k as f32 * 2.399).sin()) * 14.0 * s * e;
                    let (sx, sy) = at(f);
                    cv.fill_circle(
                        sx + nx * spread,
                        sy + ny * spread,
                        (2.4 * left + 0.4) * s,
                        th.text.fade(0.7 * left),
                    );
                }
                // L'onde a l'arrivee (deux, la seconde en retard).
                cv.stroke_circle(
                    zx,
                    zy,
                    dot * (1.2 + 5.0 * e),
                    (2.2 * left + 0.4) * s,
                    th.accent.fade(0.7 * left),
                );
                if u > 0.18 {
                    let e2 = (u - 0.18) / 0.82;
                    cv.stroke_circle(
                        zx,
                        zy,
                        dot * (1.0 + 3.5 * e2),
                        1.2 * s,
                        th.accent.fade(0.45 * (1.0 - e2)),
                    );
                }
                // Le fantome au depart.
                cv.fill_circle(ax, ay, dot * (1.0 - 0.5 * u), th.text.fade(0.3 * left));
            }
        }
        // `push_clip` empile toujours : on depile des qu'on a empile.
        if jumps {
            cv.pop_clip();
        }
        // Le point.
        let c = th.accent;
        cv.fill_circle(dx, dy, dot * 3.2, c.fade(if pl.runs { 0.16 } else { 0.11 }));
        cv.fill_circle(dx, dy, dot * 1.9, c.fade(0.18));
        cv.fill_circle(dx, dy, dot + 1.5 * s, rgb(0, 0, 0).fade(0.5));
        cv.fill_circle(dx, dy, dot, c);
    }
}

/// La valeur d'une forme de slot a la phase `t` (pour la miniature).
pub fn shape_value(shape: u8, curve: f64, t: f64) -> f64 {
    let pf = t.fract();
    let v = match shape {
        0 => 0.5 + 0.5 * (std::f64::consts::TAU * pf).sin(),
        1 => {
            if pf < 0.5 {
                2.0 * pf
            } else {
                2.0 - 2.0 * pf
            }
        }
        2 => pf,
        3 => 1.0 - pf,
        4 => {
            if pf < 0.5 + curve * 0.45 {
                1.0
            } else {
                0.0
            }
        }
        5 | 6 => [0.2, 0.8, 0.45, 0.65][((pf * 4.0) as usize).min(3)],
        _ => [0.3, 0.7, 0.5, 0.9, 0.2, 0.6, 0.4, 0.8][((pf * 8.0) as usize).min(7)],
    };
    if shape == 4 {
        v
    } else {
        v.clamp(0.0, 1.0).powf(2f64.powf(curve * 3.0))
    }
}
