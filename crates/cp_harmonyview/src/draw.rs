//! Le dessin : la mise en page, la barre du haut, et les petites formes
//! communes (pastille d'accord, diagramme de doigte, texte avec ♭ et ♯).
//!
//! Le chrome (fonds, traits, textes) vient du theme de REAPER ; seules les
//! couleurs des accords sont a nous : la roue des tonalites
//! (`cp_harmony::theory::tint`, en OKLCH).

use cp_gfx::text::{Font, TextCache};
use cp_gfx::{Canvas, Color, rgb};
use cp_harmony::theory::{Chord, Key, Q, Tint, interval_name, key_tint};
use cp_harmony::voicing::{TUNING, Voicing};
use cp_ui::paint::{rline, rrect};
use cp_ui::pop::R;
use cp_ui::{Icon, IconCache, Theme};

use crate::{Data, MapKind, Mode, T, View, board, map, melody, panel};
use cp_harmony::Style;

/// Le texte pose sur une couleur d'accord.
pub(crate) const INK: Color = rgb(17, 19, 22);

/// OKLCH vers sRGB.
pub(crate) fn tint_color(t: Tint) -> Color {
    let hr = t.h.to_radians();
    let (a, b) = (t.c * hr.cos(), t.c * hr.sin());
    let l_ = t.l + 0.396_337_777_4 * a + 0.215_803_757_3 * b;
    let m_ = t.l - 0.105_561_345_8 * a - 0.063_854_172_8 * b;
    let s_ = t.l - 0.089_484_177_5 * a - 1.291_485_548 * b;
    let (l3, m3, s3) = (l_ * l_ * l_, m_ * m_ * m_, s_ * s_ * s_);
    let r = 4.076_741_662_1 * l3 - 3.307_711_591_3 * m3 + 0.230_969_929_2 * s3;
    let g = -1.268_438_004_6 * l3 + 2.609_757_401_1 * m3 - 0.341_319_396_5 * s3;
    let bb = -0.004_196_086_3 * l3 - 0.703_418_614_7 * m3 + 1.707_614_701 * s3;
    let gam = |x: f64| {
        let x = x.clamp(0.0, 1.0);
        let v = if x <= 0.003_130_8 {
            12.92 * x
        } else {
            1.055 * x.powf(1.0 / 2.4) - 0.055
        };
        (v * 255.0).round().clamp(0.0, 255.0) as u8
    };
    rgb(gam(r), gam(g), gam(bb))
}

/// La couleur d'un accord : la tonalite ou il mene, sa tension.
pub(crate) fn chord_color(tk: Key, tension: f64) -> Color {
    tint_color(key_tint(tk, tension))
}

/// La couleur d'une place du cercle.
pub(crate) fn pos_color(pos: u8, tension: f64) -> Color {
    tint_color(cp_harmony::theory::tint(pos, tension, false))
}

/// La police de l'interface, et celle des signes (♭ ♯ : Segoe UI Symbol,
/// famille 3 du module).
pub(crate) fn font(px: f32, weight: u16) -> Font {
    Font::new(0, px.round().max(6.0) as u16, weight)
}

fn sym(f: Font) -> Font {
    Font::new(3, f.px, 400)
}

fn is_sym(c: char) -> bool {
    matches!(c, '♭' | '♯' | '♮')
}

/// Les morceaux d'un texte : (police des signes ?, texte).
fn runs(s: &str) -> Vec<(bool, String)> {
    let mut out: Vec<(bool, String)> = Vec::new();
    for ch in s.chars() {
        let k = is_sym(ch);
        match out.last_mut() {
            Some((kk, t)) if *kk == k => t.push(ch),
            _ => out.push((k, ch.to_string())),
        }
    }
    out
}

/// La largeur d'un texte avec ses signes.
pub(crate) fn tw(text: &mut TextCache, f: Font, s: &str) -> f32 {
    runs(s)
        .iter()
        .map(|(k, t)| text.measure(if *k { sym(f) } else { f }, t))
        .sum()
}

/// Pose un texte (ligne de base `base`) ; rend sa largeur.
pub(crate) fn tx(
    cv: &mut Canvas<'_>,
    text: &mut TextCache,
    f: Font,
    x: f32,
    base: f32,
    s: &str,
    c: Color,
) -> f32 {
    let mut pen = x;
    for (k, t) in runs(s) {
        let ff = if k { sym(f) } else { f };
        pen += text.draw(cv, ff, pen, base, &t, c);
    }
    pen - x
}

/// Pose un texte centre verticalement dans `h` depuis `y`, aligne a gauche,
/// au centre (`align` 0.5) ou a droite (1).
pub(crate) fn tx_in(
    cv: &mut Canvas<'_>,
    text: &mut TextCache,
    f: Font,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    s: &str,
    c: Color,
    align: f32,
) -> f32 {
    let wd = tw(text, f, s);
    let m = text.metrics(f);
    let base = y + (h - (m.ascent + m.descent)) * 0.5 + m.ascent;
    tx(cv, text, f, x + (w - wd) * align, base, s, c)
}

/// Une pastille d'accord.
pub(crate) fn pill(
    cv: &mut Canvas<'_>,
    text: &mut TextCache,
    r: R,
    fill: Color,
    label: &str,
    f: Font,
    ink: Color,
    outline: Option<Color>,
) {
    rrect(cv, r.x, r.y, r.w, r.h, r.h * 0.5, fill);
    if let Some(o) = outline {
        rline(
            cv,
            r.x - 1.0,
            r.y - 1.0,
            r.w + 2.0,
            r.h + 2.0,
            (r.h + 2.0) * 0.5,
            2.0,
            o,
        );
    }
    tx_in(cv, text, f, r.x, r.y, r.w, r.h, label, ink, 0.5);
}

/// Le diagramme d'un doigte (6 cordes verticales, la grave a gauche) ;
/// `labels` : le nom de chaque intervalle dans son point.
pub(crate) fn chord_box(
    cv: &mut Canvas<'_>,
    text: &mut TextCache,
    th: &Theme,
    v: Option<&Voicing>,
    c: &Chord,
    r: R,
    labels: bool,
    root: Color,
) {
    let Some(v) = v else { return };
    let s = th.scale;
    let used: Vec<i8> = v.frets.iter().copied().filter(|&f| f > 0).collect();
    let lo = used.iter().copied().min().unwrap_or(1);
    let hi = used.iter().copied().max().unwrap_or(1);
    let start = if hi <= 4 { 1 } else { lo };
    let nf = (hi - start + 1).max(4) as f32;
    let (pl, pr, pt, pb) = if labels {
        (22.0 * s, 8.0 * s, 16.0 * s, 4.0 * s)
    } else {
        (11.0 * s, 4.0 * s, 10.0 * s, 3.0 * s)
    };
    let (gw, gh) = (r.w - pl - pr, r.h - pt - pb);
    if gw <= 0.0 || gh <= 0.0 {
        return;
    }
    let (sx, sy) = (gw / 5.0, gh / nf);
    let line = th.bg.mix(th.text, 0.35);
    let fret = th.bg.mix(th.text, 0.2);
    for i in 0..6 {
        let x = (r.x + pl + i as f32 * sx).round();
        cv.fill_rect(x, r.y + pt, 1.0, gh, line);
    }
    for j in 0..=nf as i32 {
        let y = (r.y + pt + j as f32 * sy).round();
        if j == 0 && start == 1 {
            cv.fill_rect(
                r.x + pl,
                y - 1.0,
                gw + 1.0,
                (2.5 * s).max(2.0),
                th.text.mix(th.bg, 0.15),
            );
        } else {
            cv.fill_rect(r.x + pl, y, gw + 1.0, 1.0, fret);
        }
    }
    let small = font(9.5 * s, 400);
    let dr = (sx.min(sy) * if labels { 0.42 } else { 0.36 }).max(2.0);
    if start > 1 {
        tx_in(
            cv,
            text,
            small,
            r.x - 2.0 * s,
            r.y + pt,
            pl - dr - 1.0 * s,
            sy,
            &start.to_string(),
            th.text_dim,
            1.0,
        );
    }
    let lab = font((9.0 * s).max(dr * 1.05), 700);
    for i in 0..6 {
        let f = v.frets[i];
        let x = r.x + pl + i as f32 * sx;
        if f < 0 {
            tx_in(
                cv,
                text,
                small,
                x - 5.0 * s,
                r.y,
                10.0 * s,
                pt - 1.0,
                "×",
                th.text_faint,
                0.5,
            );
            continue;
        }
        if f == 0 {
            cv.stroke_circle(
                x + 0.5,
                r.y + pt * 0.5,
                (dr * 0.55).max(2.0),
                1.2,
                th.text_dim,
            );
            continue;
        }
        let y = r.y + pt + (f32::from(f) - f32::from(start) + 0.5) * sy;
        let iv = ((i32::from(TUNING[i]) + i32::from(f) - i32::from(c.root)).rem_euclid(12)) as u8;
        cv.fill_circle(
            x + 0.5,
            y,
            dr,
            if iv == 0 { root } else { rgb(233, 230, 225) },
        );
        if labels {
            tx_in(
                cv,
                text,
                lab,
                x + 0.5 - dr,
                y - dr,
                dr * 2.0,
                dr * 2.0,
                interval_name(c.q, iv),
                INK,
                0.5,
            );
        }
    }
}

/// La mise en page d'une image.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Lay {
    pub bar: R,
    pub map: R,
    pub panel: Option<R>,
    pub board: R,
}

pub(crate) fn layout(th: &Theme, mode: Mode, w: f32, h: f32) -> Lay {
    let s = th.scale;
    let bar = R::new(0.0, 0.0, w, (36.0 * s).round());
    let bh = (if mode == Mode::Melody { 236.0 } else { 172.0 } * s).round();
    let bh = bh.min((h - bar.h - 160.0 * s).max(90.0 * s));
    let board = R::new(0.0, (h - bh).max(bar.bottom()), w, bh);
    let main_h = (board.y - bar.bottom()).max(0.0);
    let pw = (300.0 * s).round();
    let (map, panel) = if w >= 760.0 * s {
        (
            R::new(0.0, bar.bottom(), w - pw, main_h),
            Some(R::new(w - pw, bar.bottom(), pw, main_h)),
        )
    } else {
        (R::new(0.0, bar.bottom(), w, main_h), None)
    };
    Lay {
        bar,
        map,
        panel,
        board,
    }
}

impl View {
    /// Dessine toute la vue.
    pub fn draw(
        &mut self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        icons: &mut IconCache,
        th: &Theme,
        d: &Data,
        w: f32,
        h: f32,
    ) {
        self.boxes.clear();
        self.w = w;
        self.h = h;
        self.s = th.scale;
        cv.clear(th.bg);
        // Ancree, les onglets du docker prennent le pied : le tableau
        // s'arrete au-dessus d'eux.
        let foot = self.foot(w, h, th.scale);
        let lay = layout(th, d.mode, w, (h - foot).max(0.0));
        self.lay = lay;
        match d.mode {
            Mode::Chords => map::draw(self, cv, text, th, d, lay.map),
            Mode::Melody => melody::draw_map(self, cv, text, th, d, lay.map),
        }
        if let Some(p) = lay.panel {
            let bgp = th.bg.mix(th.text, 0.035);
            cv.fill_rect(p.x, p.y, p.w, p.h, bgp);
            cv.fill_rect(p.x, p.y, 1.0, p.h, th.bg.mix(th.text, 0.12));
            // Toujours dessine : ses cibles se posent en dessinant.
            cv.push_clip(p.x, p.y, p.w, p.h);
            match d.mode {
                Mode::Chords => panel::draw(self, cv, text, icons, th, d, p),
                Mode::Melody => melody::draw_panel(self, cv, text, icons, th, d, p),
            }
            cv.pop_clip();
        }
        board::draw(self, cv, text, icons, th, d, lay.board);
        self.draw_bar(cv, text, icons, th, d, lay.bar);
        let grabbed = matches!(self.drag, Some(crate::Drag::Dock { .. }));
        self.dock.draw(cv, text, th, w, h, grabbed);
        self.ghost_r = board::draw_ghost(self, cv, text, th);
        if let Some(p) = self.pop.as_mut() {
            p.layout(th, text, w, h);
            p.draw(cv, th, text, icons);
        }
    }

    /// Un groupe de boutons colles ; rend sa largeur.
    fn seg(
        &mut self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        th: &Theme,
        x: f32,
        y: f32,
        h: f32,
        items: &[(&str, T, bool)],
    ) -> f32 {
        let s = th.scale;
        let f = font(13.0 * s, 400);
        let pad = 10.0 * s;
        let ws: Vec<f32> = items
            .iter()
            .map(|it| tw(text, f, it.0) + 2.0 * pad)
            .collect();
        let total: f32 = ws.iter().sum::<f32>() + 4.0 * s;
        rrect(cv, x, y, total, h, 7.0 * s, th.bg.mix(rgb(0, 0, 0), 0.25));
        rline(cv, x, y, total, h, 7.0 * s, 1.0, th.bg.mix(th.text, 0.12));
        let mut cx = x + 2.0 * s;
        for (it, w) in items.iter().zip(&ws) {
            let r = R::new(cx, y + 2.0 * s, *w, h - 4.0 * s);
            let hov = self.hover == Some(it.1);
            if it.2 {
                rrect(cv, r.x, r.y, r.w, r.h, 5.0 * s, th.bg.mix(th.text, 0.14));
            } else if hov {
                rrect(cv, r.x, r.y, r.w, r.h, 5.0 * s, th.bg.mix(th.text, 0.06));
            }
            let c = if it.2 || hov { th.text } else { th.text_dim };
            tx_in(cv, text, f, r.x, r.y, r.w, r.h, it.0, c, 0.5);
            self.put(r, it.1);
            cx += w;
        }
        total
    }

    /// Une puce a texte ; rend sa largeur.
    fn chip(
        &mut self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        th: &Theme,
        x: f32,
        y: f32,
        h: f32,
        label: &str,
        t: T,
        on: bool,
    ) -> f32 {
        let s = th.scale;
        let f = font(13.0 * s, 400);
        let w = tw(text, f, label) + 22.0 * s;
        let hov = self.hover == Some(t);
        if on {
            rrect(cv, x, y, w, h, 7.0 * s, th.bg.mix(th.text, 0.1));
        }
        rline(
            cv,
            x,
            y,
            w,
            h,
            7.0 * s,
            1.0,
            th.bg.mix(th.text, if hov || on { 0.3 } else { 0.12 }),
        );
        tx_in(
            cv,
            text,
            f,
            x,
            y,
            w,
            h,
            label,
            if on || hov { th.text } else { th.text_dim },
            0.5,
        );
        self.put(R::new(x, y, w, h), t);
        w
    }

    /// Un bouton icone carre.
    pub(crate) fn icon_btn(
        &mut self,
        cv: &mut Canvas<'_>,
        icons: &mut IconCache,
        th: &Theme,
        r: R,
        icon: Icon,
        t: T,
        on: bool,
    ) {
        let s = th.scale;
        let hov = self.hover == Some(t);
        if hov {
            rrect(cv, r.x, r.y, r.w, r.h, 6.0 * s, th.bg.mix(th.text, 0.08));
        }
        let sz = (16.0 * s).round();
        let c = if on || hov { th.text } else { th.text_dim };
        icons.draw(
            cv,
            icon,
            r.x + (r.w - sz) * 0.5,
            r.y + (r.h - sz) * 0.5,
            sz as u16,
            c,
            false,
        );
        self.put(r, t);
    }

    fn draw_bar(
        &mut self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        icons: &mut IconCache,
        th: &Theme,
        d: &Data,
        r: R,
    ) {
        let s = th.scale;
        cv.fill_rect(r.x, r.y, r.w, r.h, th.bg.mix(th.text, 0.04));
        cv.fill_rect(r.x, r.bottom() - 1.0, r.w, 1.0, th.bg.mix(th.text, 0.12));
        let (y, h) = (r.y + 5.0 * s, r.h - 10.0 * s);
        // La roue des tonalites, en marque.
        let cx = r.x + 20.0 * s;
        let cy = r.y + r.h * 0.5;
        for p in 0..12u8 {
            let a = (f32::from(p) * 30.0 - 90.0).to_radians();
            cv.fill_circle(
                cx + a.cos() * 7.5 * s,
                cy + a.sin() * 7.5 * s,
                2.6 * s,
                pos_color(p, 0.4),
            );
        }
        let mut x = r.x + 38.0 * s;
        x += self.seg(
            cv,
            text,
            th,
            x,
            y,
            h,
            &[
                ("Chords", T::Mode(Mode::Chords), d.mode == Mode::Chords),
                ("Melody", T::Mode(Mode::Melody), d.mode == Mode::Melody),
            ],
        ) + 10.0 * s;
        if d.mode == Mode::Chords {
            x += self.seg(
                cv,
                text,
                th,
                x,
                y,
                h,
                &[
                    ("Jazz", T::Style(Style::Jazz), d.style == Style::Jazz),
                    ("Pop jazz", T::Style(Style::Pop), d.style == Style::Pop),
                ],
            ) + 10.0 * s;
            x += self.seg(
                cv,
                text,
                th,
                x,
                y,
                h,
                &[
                    ("Orbit", T::Map(MapKind::Orbit), d.map == MapKind::Orbit),
                    ("Circle", T::Map(MapKind::Circle), d.map == MapKind::Circle),
                    (
                        "Tonnetz",
                        T::Map(MapKind::Tonnetz),
                        d.map == MapKind::Tonnetz,
                    ),
                ],
            ) + 10.0 * s;
            let go = d
                .dest
                .map_or("Go to…".to_string(), |k| format!("To {}", k.name()));
            x += self.chip(cv, text, th, x, y, h, &go, T::Go, d.dest.is_some()) + 6.0 * s;
            let cy = d.cycle.map_or("Cycle", |c| c.name());
            self.chip(cv, text, th, x, y, h, cy, T::Cyc, d.cycle.is_some());
        }
        // A droite : ecoute, MIDI, annuler, aide.
        let b = h;
        let mut rx = r.right() - 6.0 * s - b;
        self.icon_btn(
            cv,
            icons,
            th,
            R::new(rx, y, b, b),
            Icon::Help,
            T::Help,
            false,
        );
        rx -= b + 2.0 * s;
        self.icon_btn(
            cv,
            icons,
            th,
            R::new(rx, y, b, b),
            Icon::History,
            T::Undo,
            d.can_undo,
        );
        rx -= b + 2.0 * s;
        self.icon_btn(
            cv,
            icons,
            th,
            R::new(rx, y, b, b),
            Icon::Piano,
            T::Midi,
            !d.midi.is_empty(),
        );
        if !d.midi.is_empty() {
            cv.fill_circle(rx + b - 6.0 * s, y + 6.0 * s, 2.5 * s, pos_color(4, 0.6));
        }
        rx -= b + 2.0 * s;
        let on = d.listen && !d.guitar.is_empty();
        self.icon_btn(
            cv,
            icons,
            th,
            R::new(rx, y, b, b),
            Icon::Guitar,
            T::Guitar,
            on,
        );
        if on {
            let c = if d.sound_in {
                pos_color(4, 0.85)
            } else {
                pos_color(4, 0.6).fade(0.45)
            };
            cv.fill_circle(rx + b - 6.0 * s, y + 6.0 * s, 2.5 * s, c);
        }
        rx -= b + 2.0 * s;
        self.icon_btn(
            cv,
            icons,
            th,
            R::new(rx, y, b, b),
            if d.hear { Icon::Volume } else { Icon::VolumeX },
            T::Hear,
            d.hear,
        );
        if let Some(m) = d.msg {
            let f = font(12.0 * s, 400);
            let w = tw(text, f, m);
            tx_in(cv, text, f, rx - w - 12.0 * s, y, w, h, m, th.text_dim, 0.0);
        }
    }
}

/// Le nom d'une qualite pour le menu (sans fondamentale).
#[allow(dead_code)]
pub(crate) fn q_name(q: Q) -> &'static str {
    if q.suffix().is_empty() {
        "maj"
    } else {
        q.suffix()
    }
}
