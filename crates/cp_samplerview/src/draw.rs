//! Le dessin de la vue.
//!
//! Toutes les couleurs viennent du theme (celui de REAPER dans le module) :
//! les fonds, creux et bords sont des melanges du fond et du texte, jamais
//! une couleur a nous.

use cp_gfx::path::Path;
use cp_gfx::text::{Align, TextCache};
use cp_gfx::{Canvas, Color, rgb};
use cp_sampler::{PADS, flags};
use cp_ui::paint::{rline, rrect};
use cp_ui::pop::R;
use cp_ui::{Icon, IconCache, Theme};

use crate::{Chip, Data, Hit, KNOBS, Layout, P, View, knob_pos, note_of, short_name};

/// Lucide « arrow-left » (l'envers).
const ARROW_LEFT: &str = "M12 19l-7-7 7-7 M19 12H5";

/// Les teintes derivees du theme.
struct Pal {
    /// Le fond du panneau du pad choisi.
    zone: Color,
    zone_line: Color,
    /// Le creux de l'onde.
    well: Color,
    /// Un pad qui porte un son.
    pad: Color,
    /// Un pad vide, et son contour.
    pad_empty: Color,
    pad_line: Color,
    /// Le texte pose sur l'accent.
    on_accent: Color,
}

fn pal(th: &Theme) -> Pal {
    Pal {
        zone: th.bg.mix(th.text, 0.03),
        zone_line: th.bg.mix(th.text, 0.09),
        well: th.field,
        pad: th.bg.mix(th.text, 0.10),
        pad_empty: th.bg.mix(th.text, 0.02),
        pad_line: th.bg.mix(th.text, 0.13),
        on_accent: th.accent.mix(rgb(0, 0, 0), 0.78),
    }
}

/// Le point d'un bouton tourne pour la position `n` (270 degres, l'ecart en
/// bas).
fn knob_pt(cx: f32, cy: f32, r: f32, n: f64) -> (f32, f32) {
    let a = (-135.0 + 270.0 * n.clamp(0.0, 1.0)) as f32 * std::f32::consts::PI / 180.0;
    (cx + r * a.sin(), cy - r * a.cos())
}

/// Un arc de bouton tourne, de `v0` a `v1` : un polygone (l'arc exterieur,
/// puis l'interieur a l'envers), un seul remplissage.
fn arc(cv: &mut Canvas<'_>, cx: f32, cy: f32, r: f32, v0: f64, v1: f64, w: f32, c: Color) {
    let (a, b) = (v0.min(v1), v0.max(v1));
    if b - a < 1e-4 {
        return;
    }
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

/// Une onde (min, max par colonne) dans le rectangle, une colonne par pixel ;
/// `color(x)` donne la teinte de la colonne.
fn wave_cols(
    cv: &mut Canvas<'_>,
    data: &[(f32, f32)],
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    color: &dyn Fn(f32) -> Color,
) {
    let n = w.max(0.0).floor() as usize;
    if n == 0 || data.is_empty() || h <= 0.0 {
        return;
    }
    let (mid, half) = (y + h * 0.5, h * 0.5);
    let len = data.len();
    for col in 0..n {
        let i0 = (col * len / n).min(len - 1);
        let i1 = ((col + 1) * len / n).clamp(i0 + 1, len);
        let (mut lo, mut hi) = (f32::MAX, f32::MIN);
        for &(a, b) in &data[i0..i1] {
            lo = lo.min(a.min(b));
            hi = hi.max(a.max(b));
        }
        if lo > hi {
            continue;
        }
        let (lo, hi) = (lo.clamp(-1.0, 1.0), hi.clamp(-1.0, 1.0));
        let top = mid - hi * half;
        let bot = mid - lo * half;
        let cx = x + col as f32;
        cv.fill_rect(cx, top, 1.0, (bot - top).max(1.0), color(cx));
    }
}

impl View {
    /// Dessine toute la vue (la geometrie se calcule d'abord sur `w`, `h`).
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
        // Ancree, les onglets du docker prennent le pied : la grille et le
        // panneau s'arretent au-dessus d'eux.
        let foot = self.foot(w, h, th.scale);
        self.lay = Layout::new(th, w, (h - foot).max(0.0));
        self.size = (w, h);
        let l = self.lay;
        let p = pal(th);
        cv.fill_rect(0.0, 0.0, w, h, th.bg);
        self.draw_header(cv, text, icons, th, d, &l);
        for i in 0..PADS {
            self.draw_pad(cv, text, th, &p, d, &l, i);
        }
        self.draw_panel(cv, text, icons, th, &p, d, &l);
        let grabbed = matches!(self.drag, Some(crate::Drag::Dock { .. }));
        self.dock.draw(cv, text, th, w, h, grabbed);
        self.draw_ghost(cv, text, th, &p, d, &l);
        // Un popover ouvert : par-dessus tout.
        if let Some(pp) = self.pop.as_mut() {
            pp.layout(th, text, w, h);
            pp.draw(cv, th, text, icons);
        }
    }

    fn draw_header(
        &self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        icons: &mut IconCache,
        th: &Theme,
        d: &Data,
        l: &Layout,
    ) {
        let r = l.header;
        cv.fill_rect(r.x, r.y, r.w, r.h, th.bar);
        cv.fill_rect(r.x, r.bottom() - 1.0, r.w, 1.0, th.seam);
        let isz = th.s(16.0);
        let ix = th.s(9.0);
        let iy = ((r.h - isz) * 0.5).round();
        let kit = d.track.is_some();
        // Le tambour : l'icone de l'outil dans CP Transport.
        icons.draw(
            cv,
            Icon::Drum,
            ix,
            iy,
            isz as u16,
            if kit { th.text_dim } else { th.text_faint },
            false,
        );
        let tx = ix + isz + th.s(8.0);
        // Le message bref : une pastille a droite, avant l'aide.
        let mut right = l.help.x - th.s(8.0);
        if let Some(m) = d.msg.filter(|m| !m.is_empty()) {
            let f = th.font_small();
            let room = (right - tx - th.s(60.0)).max(0.0);
            let tw = text.measure(f, m).ceil().min((room - th.s(16.0)).max(0.0));
            if tw > 0.0 {
                let (bw, bh) = (tw + th.s(16.0), th.s(20.0));
                let (bx, by) = (right - bw, ((r.h - bh) * 0.5).round());
                rrect(cv, bx, by, bw, bh, th.s(5.0), th.bar.mix(th.text, 0.12));
                text.draw_in(cv, f, bx + th.s(8.0), by, tw, bh, m, th.text, Align::Left);
                right = bx - th.s(8.0);
            }
        }
        let (name, c) = match d.track {
            Some(t) => (
                t,
                if self.hover == Hit::Track {
                    th.text
                } else {
                    th.text.mix(th.text_dim, 0.25)
                },
            ),
            None => ("No kit", th.text_faint),
        };
        text.draw_in(
            cv,
            th.font(),
            tx,
            r.y,
            (right - tx).max(0.0),
            r.h - 1.0,
            name,
            c,
            Align::Left,
        );
        let hb = l.help;
        let hov = self.hover == Hit::Help;
        if hov {
            rrect(
                cv,
                hb.x,
                hb.y,
                hb.w,
                hb.h,
                th.s(4.0),
                th.bar.mix(th.text, 0.10),
            );
        }
        let hs = th.s(16.0);
        icons.draw(
            cv,
            Icon::Help,
            hb.x + ((hb.w - hs) * 0.5).round(),
            hb.y + ((hb.h - hs) * 0.5).round(),
            hs as u16,
            if hov { th.text } else { th.text_dim },
            false,
        );
    }

    fn draw_pad(
        &self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        th: &Theme,
        p: &Pal,
        d: &Data,
        l: &Layout,
        i: usize,
    ) {
        let r = l.pad_rect(i);
        if r.w < 4.0 || r.h < 4.0 {
            return;
        }
        let info = d.pads.get(i).cloned().unwrap_or_default();
        let note = note_of(d, i);
        let rad = th.s(6.0);
        let drag = self.pad_drag();
        let target = drag.is_some_and(|(from, to)| to == Some(i) && from != i);
        let source = drag.is_some_and(|(from, _)| from == i);
        let hov = (self.hover == Hit::Pad(i) && drag.is_none()) || target;
        let fl = info.flags;
        let muted = fl & flags::MUTE != 0;
        let solo = fl & flags::SOLO != 0;
        let full = info.name.is_some() || info.loaded;
        let f = th.font_small();
        if full {
            let mut bg = p.pad;
            if hov {
                bg = bg.mix(th.text, 0.05);
            }
            if info.playing {
                bg = bg.mix(th.accent, 0.30);
            }
            if info.playing {
                // L'eclat : un lisere d'accent autour du pad.
                let g = th.s(2.0);
                rline(
                    cv,
                    r.x - g,
                    r.y - g,
                    r.w + 2.0 * g,
                    r.h + 2.0 * g,
                    rad + g,
                    g,
                    th.accent.fade(0.45),
                );
            }
            rrect(cv, r.x, r.y, r.w, r.h, rad, bg);
            // Le nom en haut a gauche, la note a droite (dessous si la place
            // manque).
            let pad_x = th.s(6.0);
            let line_h = th.s(16.0);
            let ty = r.y + th.s(3.0);
            let note_w = text.measure(f, &note).ceil();
            let room = r.w - 2.0 * pad_x;
            // La note : a droite du nom sur un grand pad, dessous sur un
            // moyen, tue sur un tout petit (elle est dans l'infobulle). Le
            // choix vaut pour toute la grille (la taille des pads).
            let side = r.w >= th.s(80.0);
            let below = !side && r.h >= th.s(56.0);
            let dr = th.s(3.0);
            let name_w = if side {
                room - note_w - th.s(6.0)
            } else if info.error && !below {
                room - 2.0 * dr - th.s(4.0)
            } else {
                room
            }
            .max(0.0);
            let name = info.name.unwrap_or("");
            let name_c = if muted {
                th.text_faint
            } else if info.error {
                th.error
            } else {
                th.text
            };
            text.draw_in(
                cv,
                f,
                r.x + pad_x,
                ty,
                name_w,
                line_h,
                name,
                name_c,
                Align::Left,
            );
            if muted && !name.is_empty() {
                let shown = text.fit(f, name, name_w);
                let sw = text.measure(f, &shown);
                cv.fill_rect(
                    r.x + pad_x,
                    (ty + line_h * 0.5).round(),
                    sw.ceil(),
                    1.0,
                    th.text_faint,
                );
            }
            let (nx, ny) = if side {
                (r.right() - pad_x - note_w, ty)
            } else {
                (r.x + pad_x, ty + line_h - th.s(2.0))
            };
            if side || below {
                text.draw_in(
                    cv,
                    f,
                    nx,
                    ny,
                    note_w + 1.0,
                    line_h,
                    &note,
                    th.text_faint,
                    Align::Left,
                );
            }
            // L'erreur : un point rouge, devant la note (en haut a droite si
            // elle est tue).
            if info.error {
                let (dx, dy) = if side {
                    (nx - th.s(4.0) - dr, ty + line_h * 0.5)
                } else if below {
                    (r.right() - pad_x - dr, ny + line_h * 0.5)
                } else {
                    (r.right() - pad_x - dr, ty + line_h * 0.5)
                };
                cv.fill_circle(dx, dy, dr, th.error);
            }
            // La petite onde, sur la moitie basse.
            if let Some(mini) = info.mini {
                let wy = if below {
                    (ny + line_h).max(r.y + (r.h * 0.44).round())
                } else {
                    r.y + (r.h * 0.44).round()
                };
                let wh = r.bottom() - th.s(7.0) - wy;
                let c = if info.playing {
                    th.text.mix(bg, 0.25)
                } else if muted {
                    th.text_faint.mix(bg, 0.45)
                } else {
                    th.text_dim.mix(bg, 0.30)
                };
                wave_cols(cv, mini, r.x + th.s(5.0), wy, r.w - th.s(10.0), wh, &|_| c);
            }
        } else {
            let bg = if hov {
                p.pad_empty.mix(th.text, 0.04)
            } else {
                p.pad_empty
            };
            rrect(cv, r.x, r.y, r.w, r.h, rad, bg);
            rline(
                cv,
                r.x,
                r.y,
                r.w,
                r.h,
                rad,
                1.0,
                if hov {
                    p.pad_line.mix(th.text, 0.10)
                } else {
                    p.pad_line
                },
            );
            text.draw_in(
                cv,
                f,
                r.x,
                r.y,
                r.w,
                r.h,
                &note,
                if hov { th.text_dim } else { th.text_faint },
                Align::Center,
            );
        }
        // Le badge Solo, en bas a droite.
        if solo {
            let (bw, bh) = (th.s(14.0), th.s(13.0));
            let bx = r.right() - bw - th.s(4.0);
            let by = r.bottom() - bh - th.s(4.0);
            rrect(cv, bx, by, bw, bh, th.s(3.0), th.star);
            text.draw_in(
                cv,
                f,
                bx,
                by,
                bw,
                bh,
                "S",
                th.star.mix(rgb(0, 0, 0), 0.8),
                Align::Center,
            );
        }
        // Le chargement : un filet en bas.
        if let Some(k) = info.loading {
            let bh = th.s(2.0).max(1.0);
            let bx = r.x + th.s(6.0);
            let bw = r.w - th.s(12.0);
            let by = r.bottom() - th.s(4.0) - bh;
            cv.fill_rect(bx, by, bw, bh, th.text.fade(0.12));
            cv.fill_rect(bx, by, (bw * k.clamp(0.0, 1.0)).round(), bh, th.accent);
        }
        if source {
            rrect(cv, r.x, r.y, r.w, r.h, rad, th.bg.fade(0.55));
        }
        if target {
            rrect(cv, r.x, r.y, r.w, r.h, rad, th.accent.fade(0.16));
            rline(cv, r.x, r.y, r.w, r.h, rad, 2.0, th.accent.fade(0.8));
        } else if i == d.sel {
            rline(cv, r.x, r.y, r.w, r.h, rad, 2.0, th.accent);
        }
    }

    fn draw_panel(
        &self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        icons: &mut IconCache,
        th: &Theme,
        p: &Pal,
        d: &Data,
        l: &Layout,
    ) {
        let pr = l.panel;
        if pr.w < 8.0 || pr.h < 8.0 {
            return;
        }
        let rad = th.s(6.0);
        rrect(cv, pr.x, pr.y, pr.w, pr.h, rad, p.zone);
        rline(cv, pr.x, pr.y, pr.w, pr.h, rad, 1.0, p.zone_line);
        cv.push_clip(pr.x, pr.y, pr.w, pr.h);
        self.draw_title(cv, text, th, d, l);
        self.draw_wave(cv, icons, th, p, d, l);
        for (k, &kp) in KNOBS.iter().enumerate() {
            let v = self.value(d, kp);
            let hov = self.hover == Hit::Knob(kp);
            draw_knob(
                cv,
                text,
                th,
                p,
                l.knobs[k],
                knob_pos(kp, v),
                matches!(kp, P::Pan | P::Tune),
                short_name(kp),
                &kp.format(v),
                hov,
            );
        }
        for (k, &c) in Chip::ALL.iter().enumerate() {
            self.draw_chip(cv, text, icons, th, p, d, l.chips[k], c);
        }
        cv.pop_clip();
    }

    fn draw_title(
        &self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        th: &Theme,
        d: &Data,
        l: &Layout,
    ) {
        let r = l.title;
        let info = d.pads.get(d.sel);
        let name = info.and_then(|p| p.name);
        let err = info.is_some_and(|p| p.error);
        let note = note_of(d, d.sel);
        let fb = th.font_bold();
        let fs = th.font_small();
        let label = name.unwrap_or("Empty");
        let c = match name {
            None => th.text_faint,
            Some(_) if err => th.error,
            Some(_) => th.text,
        };
        let note_w = text.measure(fs, &note).ceil();
        let gap = th.s(8.0);
        // Les fleches du dossier, a droite (un son pose seulement).
        let arrows = if name.is_some() {
            let rs = l.browse_rects();
            for (rr, dir) in rs.iter().zip([-1.0f32, 1.0]) {
                let hot = self.hover == Hit::Browse(dir as i32);
                cv.fill_round_rect(
                    rr.x,
                    rr.y,
                    rr.w,
                    rr.h,
                    th.s(3.0),
                    if hot {
                        th.hover
                    } else {
                        th.panel.mix(th.text, 0.06)
                    },
                );
                // Un chevron, trace.
                let (cx, cy) = (rr.x + rr.w * 0.5, rr.y + rr.h * 0.5);
                let (a, b) = (th.s(2.5), th.s(4.5));
                let mut p = Path::new();
                p.move_to(cx - dir * a, cy - b);
                p.line_to(cx + dir * a, cy);
                p.line_to(cx - dir * a, cy + b);
                cv.stroke_path(&p, th.s(1.6), if hot { th.text } else { th.text_dim });
            }
            r.right() - rs[0].x + gap
        } else {
            0.0
        };
        let shown = text.fit(fb, label, (r.w - note_w - gap - arrows).max(0.0));
        // Les deux textes sur la meme ligne de base.
        let m = text.metrics(fb);
        let base = (r.y + (r.h - (m.ascent + m.descent)) * 0.5 + m.ascent).round();
        let adv = text.draw(cv, fb, r.x, base, &shown, c);
        text.draw(cv, fs, r.x + adv + gap, base, &note, th.text_dim);
    }

    fn draw_wave(
        &self,
        cv: &mut Canvas<'_>,
        icons: &mut IconCache,
        th: &Theme,
        p: &Pal,
        d: &Data,
        l: &Layout,
    ) {
        let wr = l.wave;
        if wr.w < 4.0 || wr.h < 4.0 {
            return;
        }
        let rad = th.s(4.0);
        rrect(cv, wr.x, wr.y, wr.w, wr.h, rad, p.well);
        if !View::has_sound(d) {
            return;
        }
        let st = self.value(d, P::Start);
        let en = self.value(d, P::End);
        let sx = l.wave_x(st).round();
        let ex = l.wave_x(en).round();
        // La plage jouee, un peu plus claire que le creux.
        let region = p.well.mix(th.text, 0.045);
        if ex > sx {
            cv.fill_rect(sx, wr.y, ex - sx, wr.h, region);
        }
        let pad_y = th.s(5.0);
        let (iy, ih) = (wr.y + pad_y, wr.h - 2.0 * pad_y);
        let mid = (iy + ih * 0.5).floor();
        cv.fill_rect(wr.x + 1.0, mid, wr.w - 2.0, 1.0, th.text.fade(0.07));
        let c_in = th.text_dim;
        let c_out = th.text_dim.mix(p.well, 0.62);
        match d.wave {
            Some(w) => wave_cols(cv, w, wr.x + 1.0, iy, wr.w - 2.0, ih, &|x| {
                if x >= sx && x < ex { c_in } else { c_out }
            }),
            None => {
                cv.fill_rect(wr.x + 1.0, mid, wr.w - 2.0, 1.0, c_out);
                if ex > sx {
                    cv.fill_rect(sx, mid, ex - sx, 1.0, c_in);
                }
            }
        }
        // L'envers et la boucle : des icones dans les coins bas de la plage.
        let is = th.s(12.0);
        let iyb = wr.bottom() - is - th.s(5.0);
        if d.pad.has(flags::REVERSE) && ex - sx > 3.0 * is {
            icons.draw_glyph(
                cv,
                ARROW_LEFT,
                "",
                2.0,
                sx + th.s(6.0),
                iyb,
                is as u16,
                th.accent,
            );
        }
        if d.pad.has(flags::LOOP) && ex - sx > 3.0 * is {
            icons.draw(
                cv,
                Icon::Repeat,
                ex - th.s(6.0) - is,
                iyb,
                is as u16,
                th.accent,
                false,
            );
        }
        // Les poignees : une barre et son drapeau, cote interieur.
        let (fw, fh) = (th.s(9.0), th.s(11.0));
        let bw = th.s(2.0).max(1.0);
        for (hp, x) in [(P::Start, sx), (P::End, ex)] {
            let hot = self.hover == Hit::Handle(hp);
            let c = if hot {
                th.accent.mix(th.text, 0.35)
            } else {
                th.accent
            };
            let (bx, fx) = if hp == P::Start {
                (x, x)
            } else {
                (x - bw, x - fw)
            };
            cv.fill_rect(bx, wr.y, bw, wr.h, c);
            cv.fill_rect(fx, wr.y, fw, fh, c);
        }
        // La tete de lecture.
        if let Some(pp) = d.play_pos.filter(|v| v.is_finite()) {
            let px = l.wave_x(pp).round();
            cv.fill_rect(px, wr.y, 1.0, wr.h, th.playhead);
        }
    }

    fn draw_chip(
        &self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        icons: &mut IconCache,
        th: &Theme,
        p: &Pal,
        d: &Data,
        r: R,
        c: Chip,
    ) {
        if r.w < 4.0 {
            return;
        }
        let on = c.flag().is_some_and(|f| d.pad.has(f));
        let hov = self.hover == Hit::Chip(c);
        let bg = if on {
            if hov {
                th.accent.mix(th.text, 0.15)
            } else {
                th.accent
            }
        } else if hov {
            p.zone.mix(th.text, 0.12)
        } else {
            p.zone.mix(th.text, 0.06)
        };
        let fg = if on {
            p.on_accent
        } else if hov {
            th.text
        } else {
            th.text_dim
        };
        rrect(cv, r.x, r.y, r.w, r.h, th.s(4.0), bg);
        let f = th.font_small();
        let is = th.s(14.0);
        let (ix, iy) = (
            r.x + ((r.w - is) * 0.5).round(),
            r.y + ((r.h - is) * 0.5).round(),
        );
        match c {
            Chip::Reverse => icons.draw_glyph(cv, ARROW_LEFT, "", 2.0, ix, iy, is as u16, fg),
            Chip::Loop => icons.draw(cv, Icon::Repeat, ix, iy, is as u16, fg, false),
            Chip::Hold => text.draw_in(cv, f, r.x, r.y, r.w, r.h, "Hold", fg, Align::Center),
            Chip::Mute => text.draw_in(cv, f, r.x, r.y, r.w, r.h, "M", fg, Align::Center),
            Chip::Solo => text.draw_in(cv, f, r.x, r.y, r.w, r.h, "S", fg, Align::Center),
            Chip::Choke | Chip::Out => {
                let label = if c == Chip::Choke {
                    let v = d.pad.get(P::Choke);
                    if v < 0.5 {
                        "Choke off".to_string()
                    } else {
                        format!("Choke {}", P::Choke.format(v))
                    }
                } else {
                    format!("Out {}", P::Out.format(d.pad.get(P::Out)))
                };
                // Un menu : le chevron a droite, s'il reste la place.
                let cs = th.s(10.0);
                let set = c == Chip::Out || d.pad.get(P::Choke) >= 0.5;
                let tc = if set || hov { fg } else { th.text_faint };
                let pad = th.s(7.0);
                let lw = text.measure(f, &label).ceil();
                if lw + cs + th.s(4.0) <= r.w - 2.0 * pad {
                    let cx = r.right() - pad - cs;
                    text.draw_in(
                        cv,
                        f,
                        r.x + pad,
                        r.y,
                        lw + 1.0,
                        r.h,
                        &label,
                        tc,
                        Align::Left,
                    );
                    icons.draw(
                        cv,
                        Icon::ChevronDown,
                        cx,
                        r.y + ((r.h - cs) * 0.5).round(),
                        cs as u16,
                        tc,
                        false,
                    );
                } else {
                    text.draw_in(cv, f, r.x, r.y, r.w, r.h, &label, tc, Align::Center);
                }
            }
        }
    }

    /// Le fantome d'un pad glisse, sous la souris.
    fn draw_ghost(
        &self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        th: &Theme,
        p: &Pal,
        d: &Data,
        l: &Layout,
    ) {
        let Some((from, _)) = self.pad_drag() else {
            return;
        };
        let (mx, my) = self.mouse;
        let sz = (l.pad * 0.8).round().max(th.s(24.0));
        let r = R::new((mx - sz * 0.5).round(), (my - sz * 0.5).round(), sz, sz);
        let rad = th.s(6.0);
        rrect(
            cv,
            r.x,
            r.y,
            r.w,
            r.h,
            rad,
            p.pad.mix(th.text, 0.08).fade(0.88),
        );
        rline(cv, r.x, r.y, r.w, r.h, rad, 1.0, th.accent);
        let name = d.pads.get(from).and_then(|i| i.name).unwrap_or("");
        let label = if name.is_empty() {
            note_of(d, from)
        } else {
            name.to_string()
        };
        text.draw_in(
            cv,
            th.font_small(),
            r.x + th.s(5.0),
            r.y,
            r.w - th.s(10.0),
            r.h,
            &label,
            th.text,
            Align::Center,
        );
    }
}

/// Un bouton tourne dans sa case : l'anneau, le corps et son aiguille, le
/// nom, la valeur.
fn draw_knob(
    cv: &mut Canvas<'_>,
    text: &mut TextCache,
    th: &Theme,
    p: &Pal,
    r: R,
    n: f64,
    bipolar: bool,
    label: &str,
    value: &str,
    hov: bool,
) {
    let s = th.scale;
    if r.w < th.s(12.0) || r.h < th.s(12.0) {
        return;
    }
    let kd = (r.w - th.s(10.0)).clamp(th.s(16.0), th.s(36.0));
    let cx = r.x + r.w * 0.5;
    let cy = r.y + th.s(2.0) + kd * 0.5;
    let rr = kd * 0.5 - 1.0;
    let tw = (rr * 0.17).clamp(2.0 * s.min(1.5), 3.5 * s);
    let rv = rr - tw * 0.5;
    arc(cv, cx, cy, rv, 0.0, 1.0, tw, p.well.mix(th.text, 0.14));
    let vc = if hov {
        th.accent.mix(th.text, 0.25)
    } else {
        th.accent
    };
    if bipolar {
        arc(cv, cx, cy, rv, 0.5, n, tw, vc);
    } else {
        arc(cv, cx, cy, rv, 0.0, n, tw, vc);
    }
    let rb = (rv - tw * 0.5 - th.s(2.0)).max(2.0);
    let body = p.zone.mix(th.text, if hov { 0.13 } else { 0.08 });
    cv.fill_circle(cx, cy, rb, body);
    cv.stroke_circle(cx, cy, rb, 1.0, p.zone_line.mix(th.text, 0.08));
    let (px, py) = knob_pt(cx, cy, rb * 0.78, n);
    cv.line(cx, cy, px, py, 2.0 * s, th.text);
    let f = th.font_small();
    let lh = th.s(12.0);
    let ty = cy + kd * 0.5 + th.s(3.0);
    text.draw_in(cv, f, r.x, ty, r.w, lh, label, th.text_dim, Align::Center);
    // La valeur : sans son unite si elle ne tient pas.
    let room = r.w - th.s(2.0);
    let shown = if text.measure(f, value) > room {
        value
            .rsplit_once(' ')
            .map_or(value, |(num, _)| num)
            .to_string()
    } else {
        value.to_string()
    };
    text.draw_in(cv, f, r.x, ty + lh, r.w, lh, &shown, th.text, Align::Center);
}
