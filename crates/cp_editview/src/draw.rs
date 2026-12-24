//! Le dessin de l'editeur : la regle, le clavier, les rangs, les notes, la
//! velocite ; ou le clip audio (onde, enveloppe, fondus, gain, bords). La
//! barre est dans [`crate::bar`], le panneau dans [`crate::panel`].

use cp_gfx::path::{Pt, pt};
use cp_gfx::text::{Align, Font, TextCache};
use cp_gfx::{Canvas, Color, Path, hex};
use cp_roll::{Note, note_name};
use cp_ui::{Icon, IconCache, Theme};

use crate::panel::paint::{Ink, Pen};
use crate::panel::{EnvPt, Pb};
use crate::{Clip, Colors, Ed, HBox, Hit, Lay, Rows};

const BAR_H: f32 = 33.0;
const RULER_H: f32 = 22.0;
const KEYS_W: f32 = 60.0;
const KEYS_W_NAMED: f32 = 128.0;
/// La voie du bas : une part de la hauteur, bornee.
const VEL_MIN: f32 = 34.0;
const VEL_MAX: f32 = 84.0;
const HS_H: f32 = 12.0;
const VS_W: f32 = 10.0;

/// Les couleurs par canal : les six premieres sont celles des cordes de
/// Guitar Tab (canal = corde).
const CHAN_C: [u32; 16] = [
    0xa8c97f, 0xde9a86, 0xc99ad6, 0x8fb0de, 0x7fc6b4, 0xd9b45a, 0xe58a8a, 0x8ad0e5, 0xc4d47a,
    0xe0a0c8, 0x9aa8f0, 0xe5b07a, 0x7ad4a0, 0xb8a0e0, 0xd8c890, 0xa0c0c0,
];

/// Par hauteur : les octaves partagent la couleur ; la clarte varie aussi
/// (pas la teinte seule).
const PITCH_C: [u32; 12] = [
    0xe5807a, 0xe59a72, 0xe2b56a, 0xd4cc6a, 0xa9cf7c, 0x7fcf9a, 0x6ccdbc, 0x72bde0, 0x8ca4ea,
    0xa894ea, 0xc690e2, 0xe28cc4,
];

type Box4 = (f32, f32, f32, f32);

const BLACK: [i32; 5] = [1, 3, 6, 8, 10];

fn vel_color(v: i32) -> Color {
    // Froid -> chaud, de plus en plus clair.
    let t = ((v - 40) as f32 / 87.0).clamp(0.0, 1.0);
    let a = hex(0x5d8fd6);
    let b = hex(0xf0a050);
    a.mix(b, t)
}

impl Ed {
    /// La couleur d'une note. Une case d'un seul canal : celle du clip, plus
    /// vive quand la note est forte.
    fn note_color(&self, n: &Note, tint: Color) -> Color {
        match self.colors {
            Colors::Channel if self.heard.one_chan => {
                let k = 0.5 + 0.5 * n.vel.clamp(0, 127) as f32 / 127.0;
                hex(0x3a3a3a).mix(tint, k)
            }
            Colors::Channel => hex(CHAN_C[n.chan.clamp(0, 15) as usize]),
            Colors::Pitch => hex(PITCH_C[n.pitch.rem_euclid(12) as usize]),
            Colors::Velocity => vel_color(n.vel),
        }
    }

    fn layout(&mut self, w: f32, h: f32, s: f32) {
        let px = |v: f32| (v * s).round();
        self.pan_layout(w, h, s);
        self.heard_refresh();
        let x0 = self.pan.right;
        let bar_h = px(BAR_H);
        let top = bar_h + 1.0;
        let ruler_h = px(RULER_H);
        // Des rangs nommes (les sons d'un kit) : un clavier plus large, pour
        // leurs noms.
        let named = self.rows_mode == Rows::Notes && !self.row_names.is_empty();
        let midi = matches!(self.clip, Clip::Midi(_));
        let keys = match (midi, named) {
            (true, true) => px(KEYS_W_NAMED),
            (true, false) => px(KEYS_W),
            _ => 0.0,
        };
        let sx = x0 + keys + 1.0;
        let sw = (w - sx - px(VS_W)).max(10.0);
        let hs_h = px(HS_H);
        let hs_y = h - hs_h;
        let vel_h = if midi && self.vel_lane {
            (h * 0.19).clamp(px(VEL_MIN), px(VEL_MAX)).round()
        } else {
            0.0
        };
        let vel_y = hs_y - vel_h;
        let area0 = top + ruler_h + 1.0;
        let area1 = if vel_h > 0.0 { vel_y - 3.0 } else { hs_y };
        // Les rangs ne changent jamais pendant un geste (le mode Notes en
        // depend) : la note glissee reste sous la souris.
        if !self.frozen() || self.rows.is_empty() {
            self.rows = self.compute_rows();
        }
        let gy = area0;
        let gh = (area1 - gy).max(10.0);
        let n = self.rows.len().max(1) as f32;
        // Une autre taille : les memes rangs, les memes noires.
        let resized = self.hold_size(sw, gh, s);
        let rh = (self.row_h * s).max(3.0);
        self.lay = Lay {
            w,
            h,
            bar_h,
            top,
            ruler_h,
            sx,
            sw,
            gy,
            gh,
            vel_y,
            vel_h,
            hs_y,
            hs_h,
            ppq: self.zoom * s,
            rh,
            content_h: rh * n,
        };
        // La timeline de l'item : la vue reste sur l'item.
        self.bound_view();
        let maxv = (self.lay.content_h - gh).max(0.0);
        self.vscroll = self.vscroll.clamp(0.0, maxv);
        if resized {
            // Une borne touchee par la taille n'est pas un choix : la
            // reference reste, on la retrouve en revenant.
            self.hold_seen();
        }
        if !self.frozen() {
            self.apply_camera();
        }
        self.hold_note();
    }

    /// Dessine toute la fenetre et retient les cibles de la barre.
    pub fn draw(
        &mut self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        icons: &mut IconCache,
        th: &Theme,
        w: f32,
        h: f32,
    ) {
        // Chaque decoupage pose est retire : sinon la suite de l'image
        // sortirait de la zone a redessiner (voir `Canvas::restore_clips`).
        let (depth, clip) = (cv.clip_depth(), cv.clip());
        self.draw_scene(cv, text, icons, th, w, h);
        let ok = cv.restore_clips(depth, clip);
        if cfg!(test) {
            assert!(ok, "decoupages desequilibres pendant le dessin");
        }
    }

    fn draw_scene(
        &mut self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        icons: &mut IconCache,
        th: &Theme,
        w: f32,
        h: f32,
    ) {
        self.scale = th.scale;
        self.layout(w, h, th.scale);
        let mut bx: Vec<HBox> = Vec::new();
        let k = Ink::new(th, self.tint(th));
        cv.fill_rect(0.0, 0.0, w, h, th.bg);
        self.draw_bar(&mut Pen::new(cv, text, icons, k), &mut bx);
        cv.fill_rect(0.0, self.lay.bar_h, w, 1.0, th.seam);
        self.draw_ruler(cv, text, th, k.tint);
        match self.clip {
            Clip::Midi(_) => {
                self.draw_rows(cv, th, k.tint);
                self.draw_notes(cv, text, th, k.tint);
                self.draw_live(cv, th);
                self.draw_keys(cv, text, th, k.tint);
                if self.lay.vel_h > 0.0 {
                    self.draw_vel(cv, icons, th, k.tint, &mut bx);
                }
            }
            Clip::Audio(_) => self.draw_audio(cv, th, k.tint, &mut bx),
            Clip::None => {
                let s = th.scale;
                let isz = (48.0 * s) as u16;
                icons.draw(
                    cv,
                    Icon::Piano,
                    ((self.pan.right + w - isz as f32) * 0.5).round(),
                    ((h - isz as f32) * 0.45).round(),
                    isz,
                    th.text_faint.fade(0.6),
                    false,
                );
            }
        }
        // La tete de lecture et les curseurs sont des traits, poses par-dessus
        // la scene (`strokes`).
        self.draw_scrollbars(cv, th);
        self.draw_panel(&mut Pen::new(cv, text, icons, k), th, &mut bx);
        // Les onglets de la vue ancree : au pied du panneau, par-dessus la
        // scene, et pousses apres elle (ils l'emportent sur ce qu'ils
        // couvrent).
        if self.dock.shown {
            let grabbed = matches!(self.drag, Some(crate::Drag::Handle { .. }));
            self.dock.draw(cv, text, th, w, h, grabbed);
            let r = self.tab_rect();
            bx.push((r.0, r.1, r.2, r.3, Hit::DockHandle));
        }
        // La palette du clic droit, par-dessus tout (ses cibles d'abord).
        self.draw_palette(cv, text, icons, th, &mut bx);
        self.draw_help(&mut Pen::new(cv, text, icons, k), &mut bx);
        self.boxes = bx;
        self.over = self.palette.is_some() || self.pan.help;
        // Le panneau est a jour s'il vient d'etre peint en entier.
        let c = cv.clip();
        let (ox, oy) = cv.origin();
        let r = self.pan.right as i32;
        let all = cp_gfx::IRect::new(ox as i32, oy as i32, r, h as i32);
        if c.union(&all) == c {
            self.pan.drawn = self.pan_sig(w as i32, h as i32);
        }
    }

    // -----------------------------------------------------------------------
    // La regle
    // -----------------------------------------------------------------------

    fn draw_ruler(&self, cv: &mut Canvas<'_>, text: &mut TextCache, th: &Theme, tint: Color) {
        let l = self.lay;
        let s = |v: f32| th.s(v);
        let ry = l.top;
        let foot = ry + l.ruler_h;
        let rp = &th.rp;
        let x0 = self.pan.right;
        cv.fill_rect(x0, ry, l.w - x0, l.ruler_h, rp.m_ruler_bg);
        cv.fill_rect(x0, foot, l.w - x0, 1.0, th.seam);
        if !cv.push_clip(l.sx, ry, l.sw, l.ruler_h) {
            cv.pop_clip();
            return;
        }
        // Le clip : une bande plus claire.
        if let Some((a, b)) = self.span() {
            let (xa, xb) = (self.x_of(a), self.x_of(b));
            cv.fill_rect(xa, ry, xb - xa, l.ruler_h, th.text.with_alpha(14));
        }
        if let Some((a, b)) = self.range {
            let (xa, xb) = (self.x_of(a).round(), self.x_of(b).round());
            cv.fill_rect(xa, ry, xb - xa, l.ruler_h, rp.m_selbg.with_alpha(60));
        }
        // Une case MIDI : sa boucle, une bande au pied de la regle entre ses
        // deux poignees ; sa fin, une poignee en haut. Rouge pendant une
        // prise, grise quand elle ne joue qu'une fois.
        let cell = self
            .midi()
            .filter(|m| m.cell)
            .map(|m| (m.qn0, m.qn1, m.loop_span()));
        let held = match &self.drag {
            Some(crate::Drag::CellLen { .. }) => Hit::CellEnd,
            Some(crate::Drag::CellLoop { what, .. }) => *what,
            _ => self.hover,
        };
        let mut start_x = f32::NEG_INFINITY;
        if let Some((a, b, (la, lb))) = cell {
            let (xa, xb) = (self.x_of(a).round(), self.x_of(b).round());
            let (xla, xlb) = (self.x_of(a + la).round(), self.x_of(a + lb).round());
            let once = self.info.as_ref().is_some_and(|i| i.once);
            let c = if self.live.is_some() {
                th.error
            } else if once {
                th.text_faint
            } else {
                tint
            };
            let bh = s(4.0);
            cv.fill_rect(xa, foot - bh, (xb - xa).max(1.0), bh, c.with_alpha(76));
            let body = held == Hit::CellLoopBody;
            let h = if body { s(6.0) } else { bh };
            cv.fill_rect(xla, foot - h, (xlb - xla).max(1.0), h, c);
            let wide = |h: Hit, w: f32| s(if held == h { 7.0 } else { w });
            let hh = s(10.0);
            let w = wide(Hit::CellLoop, 5.0);
            cv.fill_rect(xla, foot - hh, w, hh, c);
            let w = wide(Hit::CellLoopEnd, 5.0);
            cv.fill_rect(xlb - w, foot - hh, w, hh, c);
            let w = wide(Hit::CellEnd, 4.0);
            let c = if held == Hit::CellEnd {
                th.text
            } else {
                th.text_dim
            };
            cv.fill_rect(xb - w, ry + 1.0, w, s(9.0), c);
            start_x = xla;
        }
        let bq = self.bar_qn();
        let o = self.origin();
        let first = ((self.scroll - o) / bq).floor().max(0.0) as i64;
        let last = ((self.scroll + self.view_qn() - o) / bq).ceil() as i64;
        let bar_px = bq as f32 * l.ppq;
        let step = [1i64, 2, 4, 8, 16, 32, 64]
            .into_iter()
            .find(|&k| bar_px * k as f32 >= s(30.0))
            .unwrap_or(128);
        let fb = Font::new(0, s(11.0) as u16, 700);
        for m in first..=last {
            let q = o + m as f64 * bq;
            let x = self.x_of(q).round();
            let major = m % step == 0;
            cv.fill_rect(
                x,
                ry + if major { s(3.0) } else { l.ruler_h - s(8.0) },
                1.0,
                if major { l.ruler_h - s(3.0) } else { s(8.0) },
                rp.m_ruler_fg.fade(0.6),
            );
            if major {
                // (La poignee du debut de la boucle, a cote du numero.)
                let near = (x - start_x).abs() < s(3.0);
                text.draw(
                    cv,
                    fb,
                    x + s(if near { 8.0 } else { 5.0 }),
                    ry + s(13.0),
                    &(m + 1).to_string(),
                    rp.m_ruler_fg,
                );
            }
            if step == 1 && bar_px > s(60.0) {
                for b in 1..self.sig.0.max(1) {
                    let bxx = self
                        .x_of(q + b as f64 * 4.0 / self.sig.1.max(1) as f64)
                        .round();
                    cv.fill_rect(bxx, foot - s(10.0), 1.0, s(5.0), rp.m_ruler_fg.fade(0.35));
                }
            }
        }
        // La longueur, pres de la poignee, pendant qu'on la survole ou la
        // tire : a sa gauche, sur un fond (les numeros passent dessous).
        let shown = cell.and_then(|(a, b, (la, lb))| match held {
            Hit::CellEnd => Some((b - a, b)),
            Hit::CellLoop | Hit::CellLoopEnd => Some((lb - la, a + lb)),
            _ => None,
        });
        if let Some((len, end)) = shown {
            let lab = len_label(len, self.bar_qn());
            let w = text.measure(fb, &lab);
            let x = (self.x_of(end).round() - s(13.0) - w).max(l.sx + s(10.0));
            cv.fill_rect(x - s(4.0), ry + 1.0, w + s(8.0), s(15.0), rp.m_ruler_bg);
            text.draw(cv, fb, x, ry + s(13.0), &lab, th.text);
        }
        cv.pop_clip();
    }

    // -----------------------------------------------------------------------
    // Les rangs, la grille
    // -----------------------------------------------------------------------

    fn draw_rows(&self, cv: &mut Canvas<'_>, th: &Theme, tint: Color) {
        let l = self.lay;
        let scale = self.scale_of();
        let notes_mode = self.rows_mode == Rows::Notes && !self.rows.is_empty();
        let right = l.sx + l.sw;
        if !cv.push_clip(l.sx, l.gy, l.sw, l.gh) {
            cv.pop_clip();
            return;
        }
        let rp = &th.rp;
        let span = self
            .span()
            .map(|(a, b)| (self.x_of(a).round(), self.x_of(b).round()));
        for (i, &p) in self.rows.iter().enumerate() {
            let y = self.row_y(i);
            let rh = self.row_h(i);
            if y + rh < l.gy || y > l.gy + l.gh {
                continue;
            }
            let pc = p.rem_euclid(12);
            let in_scale = scale.is_none_or(|sc| sc.contains(p));
            // Les rangs de REAPER : touches blanches et noires (avec une
            // gamme, ses notes sont les blanches) ; hors de l'item, les fonds
            // exterieurs du theme.
            let k = if scale.is_some() {
                usize::from(!in_scale)
            } else {
                usize::from(BLACK.contains(&pc))
            };
            cv.fill_rect(l.sx, y, l.sw, rh, rp.m_bg[k]);
            if let Some((xa, xb)) = span {
                if xa > l.sx {
                    cv.fill_rect(l.sx, y, xa - l.sx, rh, rp.m_outer[k]);
                }
                if xb < right {
                    cv.fill_rect(xb, y, right - xb, rh, rp.m_outer[k]);
                }
            }
            // Un trait d'un pixel : l'octave (entre Si et Do), entre deux
            // touches blanches voisines (Mi, Fa), et un saut de hauteur en
            // mode Notes.
            let jump = notes_mode && i > 0 && self.rows[i - 1] - p > 1;
            if jump {
                cv.fill_rect(l.sx, y, l.sw, 1.0, th.seam);
            } else if !notes_mode && pc == 11 {
                cv.fill_rect(l.sx, y + rh, l.sw, 1.0, rp.m_oct.fade(0.55));
            } else if notes_mode || pc == 4 {
                cv.fill_rect(l.sx, y, l.sw, 1.0, rp.m_bg[1]);
            }
        }
        self.draw_lines(cv, th);
        // Une case MIDI : sa fin, bien visible (elle se tire sur la regle).
        if let Some(m) = self.midi().filter(|m| m.cell) {
            let xb = self.x_of(m.qn1).round();
            if xb >= l.sx && xb <= right {
                let c = if self.live.is_some() { th.error } else { tint };
                cv.fill_rect(xb - 1.0, l.gy, 2.0, l.gh, c.with_alpha(153));
            }
        }
        cv.pop_clip();
    }

    /// Les lignes de temps : mesures, temps, pas de grille.
    fn draw_lines(&self, cv: &mut Canvas<'_>, th: &Theme) {
        let l = self.lay;
        let s = |v: f32| th.s(v);
        let rp = &th.rp;
        let bq = self.bar_qn();
        let beat = 4.0 / self.sig.1.max(1) as f64;
        let g = if self.grid > 0.0 { self.grid } else { beat };
        let o = self.origin();
        let q0 = self.scroll - o;
        let q1 = self.scroll + self.view_qn() - o;
        let gpx = g as f32 * l.ppq;
        let step = if gpx >= s(7.0) {
            g
        } else if beat as f32 * l.ppq >= s(7.0) {
            beat
        } else {
            bq
        };
        let mut k = (q0 / step).floor() as i64;
        loop {
            let q = k as f64 * step;
            if q > q1 {
                break;
            }
            let x = self.x_of(o + q).round();
            let on_bar = ((q / bq).round() * bq - q).abs() < 1e-6;
            let on_beat = ((q / beat).round() * beat - q).abs() < 1e-6;
            let c = if on_bar {
                rp.m_grid_bar
            } else if on_beat {
                rp.m_grid_beat
            } else {
                rp.m_grid_sub
            };
            cv.fill_rect(x, l.gy, 1.0, l.gh, c);
            k += 1;
        }
    }

    /// Les notes d'une prise MIDI qui court : rouges, plus pleines quand
    /// elles sont fortes.
    fn draw_live(&self, cv: &mut Canvas<'_>, th: &Theme) {
        let Some(live) = self.live.as_ref().filter(|l| !l.is_empty()) else {
            return;
        };
        let l = self.lay;
        if !cv.push_clip(l.sx, l.gy, l.sw, l.gh) {
            cv.pop_clip();
            return;
        }
        for n in live {
            let Some(i) = self.row_of(n.pitch) else {
                continue;
            };
            let (y, h) = (self.row_y(i), self.row_h(i));
            if y + h < l.gy || y > l.gy + l.gh {
                continue;
            }
            let x0 = self.x_of(n.qn0).round();
            let x1 = self.x_of(n.qn1).round().max(x0 + 2.0);
            let k = n.vel.clamp(1, 127) as f32 / 127.0;
            cv.fill_rect(
                x0,
                y,
                x1 - x0,
                h,
                th.error.with_alpha((110.0 + 120.0 * k) as u8),
            );
            cv.stroke_rect(x0, y, x1 - x0, h, 1.0, th.error);
        }
        cv.pop_clip();
    }

    fn draw_notes(&self, cv: &mut Canvas<'_>, text: &mut TextCache, th: &Theme, tint: Color) {
        let l = self.lay;
        let s = |v: f32| th.s(v);
        let Some(m) = self.midi() else { return };
        if !cv.push_clip(l.sx, l.gy, l.sw, l.gh) {
            cv.pop_clip();
            return;
        }
        let (q0, q1) = (self.scroll, self.scroll + self.view_qn());
        let fs = (l.rh * 0.62).clamp(8.0 * th.scale, 13.0 * th.scale);
        let f = Font::new(0, fs as u16, 700);
        let hover_id = match self.hover {
            Hit::Note { id, .. } => Some(id),
            _ => None,
        };
        // L'apercu de la palette : ce que l'operation survolee donnerait.
        let pv = self
            .palette
            .as_ref()
            .and_then(|p| p.preview.as_ref())
            .map(|x| &x.1);
        // L'apercu d'un outil ; celui de la palette l'emporte.
        let made = self.heard.prev.as_ref().filter(|_| pv.is_none());
        // Son nom dans la note, s'il y tient entier (un son du kit se coupe).
        let tag = |cv: &mut Canvas<'_>, text: &mut TextCache, n: &Note, r: Box4, c: Color| {
            if r.2 < s(18.0) || r.3 < s(11.0) {
                return;
            }
            let own = self.row_name(n.pitch);
            let t = own.map_or_else(|| note_name(n.pitch), str::to_string);
            // (Sa duree, pas ses pixels : deux notes egales font pareil.)
            let room = (n.len as f32 * l.ppq).min(r.2 + 1.0) - s(6.0);
            if own.map_or(room >= text.measure(f, &t), |_| room >= s(18.0)) {
                let x = r.0 + s(4.0);
                text.draw_in(cv, f, x, r.1, room + 1.0, r.3, &t, c, Align::Left);
            }
        };
        let seen = |n: &Note| -> Option<Box4> {
            if n.end() < q0 || n.qn0 > q1 {
                return None;
            }
            self.note_rect(n)
                .filter(|r| r.1 + r.3 >= l.gy && r.1 <= l.gy + l.gh)
        };
        // Les notes ecrites, en transparence, la ou ce qu'on entend n'est
        // plus au meme endroit.
        if !self.heard.notes.is_empty() {
            for n in &m.roll.notes {
                let now = self.played(n);
                if (now.qn0, now.len, now.pitch) == (n.qn0, n.len, n.pitch) {
                    continue;
                }
                if let Some((x, y, w, h)) = seen(n) {
                    cv.fill_rect(x, y, w, h, Color::WHITE.with_alpha(28));
                    cv.stroke_rect(x, y, w, h, 1.0, Color::WHITE.with_alpha(87));
                }
            }
        }
        // Les choisies par-dessus.
        for pass in [false, true] {
            for n in m.roll.notes.iter().filter(|n| n.sel == pass) {
                let n = &self.played(n);
                let Some((x, y, w, h)) = seen(n) else {
                    continue;
                };
                let mut c = self.note_color(n, tint);
                if n.mute {
                    c = th.rp.m_note_mute;
                } else if m.cell {
                    let p = m.prob(n) as f64 * m.feel.chance / 100.0;
                    if p < 100.0 {
                        c = c.mix(th.bg, 0.55 * (1.0 - p as f32 / 100.0) + 0.15);
                    }
                }
                let mut border = if n.sel {
                    th.rp.m_note_sel
                } else {
                    th.rp.m_note_border
                };
                let mut ink = th.rp.m_note_text;
                // Remplacee par un apercu, ou passee la fin du clip : elle
                // s'efface.
                let gone = pv.is_some() || made.is_some_and(|p| p.dim.contains(&n.id));
                let al = if gone {
                    0.24
                } else if m.cell && n.qn0 >= m.qn1 - 1e-6 {
                    0.4
                } else {
                    1.0
                };
                if al < 1.0 {
                    (c, border, ink) = (c.fade(al), border.fade(al), ink.fade(al));
                }
                cv.fill_rect(x, y, w, h, c);
                cv.stroke_rect(x, y, w, h, 1.0, border);
                if n.sel && !gone && h > s(9.0) && w > s(6.0) {
                    cv.stroke_rect(x + 1.0, y + 1.0, w - 2.0, h - 2.0, 1.0, border);
                }
                // Le bend de la note (Guitar Tab : bends et glisses) : sa
                // hauteur au fil du temps, depuis le milieu de son rang.
                let curve = m.expr.curve(n);
                if curve.len() >= 2 && pv.is_none() {
                    let yc = y + h * 0.5;
                    let pt = |(q, st): (f64, f32)| (self.x_of(q), yc - st * l.rh);
                    let line = if n.sel {
                        th.rp.m_note_sel
                    } else {
                        th.rp.m_note_border
                    };
                    // Le bord sous tout le trait, puis le trait : sans
                    // pointilles aux jointures.
                    for (wd, col) in [(s(3.0), line), (s(1.5), c)] {
                        for w2 in curve.windows(2) {
                            let (xa, ya) = pt(w2[0]);
                            let (xb, yb) = pt(w2[1]);
                            cv.line(xa, ya, xb, yb, wd, col);
                        }
                    }
                }
                // Les poignees au survol : 30 % de chaque cote.
                if hover_id == Some(n.id) && w >= 5.0 * th.scale {
                    let hw = (w * 0.3).clamp(1.5 * th.scale, 6.0 * th.scale);
                    let hc = Color::WHITE.with_alpha(110);
                    cv.fill_rect(x, y, hw, h, hc);
                    cv.fill_rect(x + w - hw, y, hw, h, hc);
                }
                // Le nom dans la note, quand il tient.
                if !gone {
                    tag(cv, text, n, (x, y, w, h), ink);
                }
            }
        }
        // Les notes qu'on aurait : en pointilles.
        let ghost = |cv: &mut Canvas<'_>, text: &mut TextCache, n: &Note| {
            let Some((x, y, w, h)) = seen(n) else {
                return;
            };
            cv.fill_rect(x, y, w, h, self.note_color(n, tint).fade(0.82));
            cv.dash_rect(x, y, w, h, 3.0, 2.0, th.text);
            tag(cv, text, n, (x, y, w, h), th.rp.m_note_text);
        };
        if let Some(p) = made {
            for n in &p.out {
                ghost(cv, text, n);
            }
        }
        if let Some(pm) = pv {
            let out = self.through(pm, &pm.roll.notes);
            for (n, now) in pm.roll.notes.iter().zip(&out) {
                ghost(cv, text, now);
                let Some((_, y, _, h)) = seen(n) else {
                    continue;
                };
                let curve = pm.expr.curve(n);
                if curve.len() >= 2 {
                    let yc = y + h * 0.5;
                    for w2 in curve.windows(2) {
                        let (xa, ya) = (self.x_of(w2[0].0), yc - w2[0].1 * l.rh);
                        let (xb, yb) = (self.x_of(w2[1].0), yc - w2[1].1 * l.rh);
                        cv.line(xa, ya, xb, yb, s(1.6), th.accent);
                    }
                }
            }
        } else if made.is_none() {
            self.draw_bend_handles(cv, text, th);
        }
        // Le lasso.
        if let Some((x0, y0, x1, y1)) = self.marquee() {
            let (xa, ya) = (x0.min(x1), y0.min(y1));
            let (w, h) = ((x1 - x0).abs(), (y1 - y0).abs());
            cv.fill_rect(xa, ya, w, h, th.accent.with_alpha(30));
            cv.stroke_rect(xa, ya, w, h, 1.0, th.accent);
        }
        // Les notes et accords peints.
        if let Some(cells) = self.chord_cells() {
            let g = if self.grid > 0.0 { self.grid } else { 0.25 };
            for &(q, p) in cells {
                if let Some(i) = self.row_of(p) {
                    let (xa, xb) = (self.x_of(q), self.x_of(q + g));
                    let y = self.row_y(i);
                    cv.fill_rect(
                        xa,
                        y,
                        (xb - xa - 1.0).max(1.0),
                        l.rh,
                        th.accent.with_alpha(110),
                    );
                }
            }
        }
        // La ligne peinte.
        if let Some((qa, pa, qb, pb)) = self.paint() {
            if let (Some(ia), Some(ib)) = (self.row_of(pa), self.row_of(pb)) {
                let ya = self.row_y(ia) + l.rh * 0.5;
                let yb = self.row_y(ib) + l.rh * 0.5;
                cv.line(self.x_of(qa), ya, self.x_of(qb), yb, s(2.0), th.accent);
            }
        }
        cv.pop_clip();
    }

    fn draw_keys(&self, cv: &mut Canvas<'_>, text: &mut TextCache, th: &Theme, tint: Color) {
        let l = self.lay;
        let s = |v: f32| th.s(v);
        // Du panneau aux notes.
        let x0 = self.pan.right;
        let kw = l.sx - 1.0 - x0;
        cv.fill_rect(l.sx - 1.0, l.gy, 1.0, l.gh, th.seam);
        if !cv.push_clip(x0, l.gy, kw, l.gh) {
            cv.pop_clip();
            return;
        }
        let notes_mode = self.rows_mode == Rows::Notes;
        let scale = self.scale_of();
        let sel_pitches: Vec<i32> = self
            .midi()
            .map(|m| {
                m.roll
                    .notes
                    .iter()
                    .filter(|n| n.sel)
                    .map(|n| self.played(n).pitch)
                    .collect()
            })
            .unwrap_or_default();
        let fs = (l.rh * 0.6).clamp(8.0 * th.scale, 12.0 * th.scale);
        let f = Font::new(0, fs as u16, 600);
        for (i, &p) in self.rows.iter().enumerate() {
            let y = self.row_y(i);
            let rh = self.row_h(i);
            if y + rh < l.gy || y > l.gy + l.gh {
                continue;
            }
            let pc = p.rem_euclid(12);
            let black = BLACK.contains(&pc);
            let hov = self.hover == Hit::Key(p);
            let rp = &th.rp;
            let (bg, ink) = if black {
                (rp.m_key[1], rp.m_key[0])
            } else {
                (rp.m_key[0], rp.m_key[1])
            };
            let bg = if notes_mode && black {
                rp.m_key[1].mix(rp.m_key[0], 0.25)
            } else {
                bg
            };
            let bg = if hov || sel_pitches.contains(&p) {
                rp.m_key_sel
            } else {
                bg
            };
            cv.fill_rect(x0, y, kw, rh, bg);
            cv.fill_rect(x0, y, kw, 1.0, Color::BLACK.with_alpha(60));
            // Hors gamme : une marque a gauche.
            if scale.is_some_and(|sc| !sc.contains(p)) {
                cv.fill_rect(x0, y, s(3.0), l.rh, th.text_faint.fade(0.7));
            }
            if sel_pitches.contains(&p) {
                cv.fill_rect(x0 + kw - s(3.0), y, s(3.0), l.rh, tint);
            }
            let shown = notes_mode || pc == 0 || (l.rh >= s(16.0)) || sel_pitches.contains(&p);
            if let Some(name) = self.row_name(p).filter(|_| l.rh >= s(8.0)) {
                // Un son : son nom a gauche, la note a droite (en petit).
                let nn = note_name(p);
                let nw = text.measure(f, &nn) + s(10.0);
                text.draw_in(
                    cv,
                    f,
                    x0 + s(5.0),
                    y,
                    (kw - nw - s(8.0)).max(0.0),
                    l.rh,
                    name,
                    ink,
                    Align::Left,
                );
                text.draw_in(
                    cv,
                    f,
                    x0,
                    y,
                    kw - s(7.0),
                    l.rh,
                    &nn,
                    ink.fade(0.55),
                    Align::Right,
                );
            } else if shown && l.rh >= s(8.0) {
                text.draw_in(
                    cv,
                    f,
                    x0,
                    y,
                    kw - s(7.0),
                    l.rh,
                    &note_name(p),
                    ink,
                    Align::Right,
                );
            }
        }
        cv.pop_clip();
    }

    /// Les poignees du bend de la note retenue et des notes choisies : le
    /// pied (quand il part) et le sommet (de combien), sa valeur au survol.
    fn draw_bend_handles(&self, cv: &mut Canvas<'_>, text: &mut TextCache, th: &Theme) {
        let s = |v: f32| th.s(v);
        let Some(m) = self.midi() else { return };
        let dragged = match &self.drag {
            Some(crate::Drag::Bend { id, peak, .. }) => Some((*id, *peak)),
            _ => None,
        };
        let mut seen: Vec<u64> = Vec::new();
        let cands = self
            .bend_note
            .into_iter()
            .chain(m.roll.notes.iter().filter(|n| n.sel).take(64).map(|n| n.id));
        for id in cands {
            if seen.contains(&id) {
                continue;
            }
            seen.push(id);
            let Some(n) = m.roll.get(id) else { continue };
            let Some((foot, peak)) = self.bend_points(n) else {
                continue;
            };
            for (pt, top) in [(foot, false), (Some(peak), true)] {
                let Some((hx, hy)) = pt else { continue };
                let hit = if top {
                    Hit::BendPeak(id)
                } else {
                    Hit::BendFoot(id)
                };
                let hot = self.hover == hit || dragged == Some((id, top));
                let r = s(4.5);
                cv.fill_circle(hx, hy, r + s(1.5), th.bg.with_alpha(200));
                cv.fill_circle(hx, hy, r, if hot { th.accent } else { th.bg });
                let mut p = Path::new();
                p.circle(hx, hy, r);
                cv.stroke_path(&p, s(1.6), th.accent);
                if top && hot {
                    let v = crate::palette::bend_handles(&m.expr.curve(n)).map_or(0.0, |x| x.1.1);
                    let lab = crate::bend_label(v);
                    let f = Font::new(0, s(10.0) as u16, 700);
                    let tw = text.measure(f, &lab).ceil() + s(8.0);
                    let (bx, by) = (hx + s(8.0), hy - s(18.0));
                    cv.fill_round_rect(bx, by, tw, s(14.0), s(3.0), th.panel);
                    text.draw_in(cv, f, bx, by, tw, s(14.0), &lab, th.text, Align::Center);
                }
            }
        }
    }

    fn draw_vel(
        &self,
        cv: &mut Canvas<'_>,
        icons: &mut IconCache,
        th: &Theme,
        tint: Color,
        bx: &mut Vec<HBox>,
    ) {
        let l = self.lay;
        let s = |v: f32| th.s(v);
        let Some(m) = self.midi() else { return };
        let bottom = l.vel_y + l.vel_h - s(4.0);
        let span = l.vel_h - s(10.0);
        // La rampe de MAKE : ses trois points se tirent.
        let made = self.heard.prev.as_ref();
        let ramp = made.and_then(|p| p.ramp).map(|(a, b)| {
            let make = &self.pan.make;
            let at = move |t: f64| {
                let v = make.ramp_at(t).clamp(0.0, 127.0) as f32 / 127.0;
                (self.x_of(a + (b - a) * t), bottom - v * span)
            };
            for (i, t) in [0.0, 0.5, 1.0].into_iter().enumerate() {
                let ((x, y), d) = (at(t), s(9.0));
                let hit = Hit::Pan(Pb::Ramp(i as u8));
                bx.push((x - d, y - d, 2.0 * d, 2.0 * d, hit));
            }
            at
        });
        let x0 = self.pan.right;
        cv.fill_rect(x0, l.vel_y - 3.0, l.w - x0, 3.0, th.seam);
        cv.fill_rect(x0, l.vel_y, l.sx - 1.0 - x0, l.vel_h, th.panel);
        let isz = s(14.0) as u16;
        let chance = self.chance_lane();
        let hot = self.hover == Hit::LaneMode;
        icons.draw(
            cv,
            if chance { Icon::Dices } else { Icon::Bars },
            ((x0 + l.sx - isz as f32) * 0.5).round(),
            (l.vel_y + (l.vel_h - isz as f32) * 0.5).round(),
            isz,
            if chance || hot {
                th.accent
            } else {
                th.text_faint
            },
            false,
        );
        cv.fill_rect(l.sx, l.vel_y, l.sw, l.vel_h, th.bg.mix(Color::BLACK, 0.12));
        if !cv.push_clip(l.sx, l.vel_y, l.sw, l.vel_h) {
            cv.pop_clip();
            return;
        }
        // Les reperes : 64 et 127, ou 50 % et 100 %.
        for k in [0.5f32, 1.0] {
            let k = if chance {
                k
            } else {
                (k * 127.0).floor() / 127.0
            };
            let y = bottom - k * span;
            cv.fill_rect(l.sx, y.round(), l.sw, 1.0, th.seam.mix(th.bg, 0.3));
        }
        let (q0, q1) = (self.scroll, self.scroll + self.view_qn());
        let seen = |n: &Note| n.qn0 >= q0 - 1.0 && n.qn0 <= q1;
        let bar = |cv: &mut Canvas<'_>, n: &Note, h: f32, c: Color, al: f32| {
            let x = self.x_of(n.qn0).round();
            let w = if n.sel { s(4.0) } else { s(3.0) };
            cv.fill_rect(x, bottom - h, w, h, c.fade(al));
            let c = if n.sel { th.text } else { c };
            cv.fill_rect(
                x - s(1.5),
                bottom - h - s(1.0),
                w + s(3.0),
                s(2.0),
                c.fade(al),
            );
        };
        let palette = self.palette.as_ref().and_then(|p| p.preview.as_ref());
        let made = made.filter(|_| palette.is_none());
        for pass in [false, true] {
            for n in m.roll.notes.iter().filter(|n| n.sel == pass) {
                let now = self.played(n);
                if !seen(&now) {
                    continue;
                }
                // La force ecrite, quand FEEL en joue une autre.
                if !chance && now.vel != n.vel {
                    let y = bottom - n.vel as f32 / 127.0 * span;
                    let x = self.x_of(n.qn0).round();
                    let c = Color::WHITE.with_alpha(102);
                    cv.fill_rect(x - s(3.0), y - s(1.0), s(9.0), s(2.0), c);
                }
                let h = if chance {
                    m.prob(n) as f32 / 100.0 * span
                } else {
                    now.vel as f32 / 127.0 * span
                };
                let c = if n.mute {
                    th.rp.m_note_mute
                } else {
                    self.note_color(&now, tint)
                };
                let gone = palette.is_some() || made.is_some_and(|p| p.dim.contains(&n.id));
                let al = if gone || (m.cell && now.qn0 >= m.qn1 - 1e-6) {
                    0.25
                } else {
                    0.9
                };
                bar(cv, &now, h, c, al);
            }
        }
        for n in made.iter().flat_map(|p| &p.out).filter(|n| seen(n)) {
            let h = n.vel as f32 / 127.0 * span;
            bar(cv, n, h, self.note_color(n, tint), 1.0);
        }
        // L'apercu de la palette : les velocites qu'on aurait.
        if let Some((_, pm)) = palette {
            for n in &self.through(pm, &pm.roll.notes) {
                if !seen(n) {
                    continue;
                }
                let x = self.x_of(n.qn0);
                let h = n.vel as f32 / 127.0 * span;
                let (y, w) = (bottom - h - s(1.0), s(7.0));
                cv.dash_rect(x - s(1.5), y, w, h + s(1.0), 2.0, 2.0, th.accent);
            }
        }
        if let Some(at) = ramp {
            let on = |i: i32| at(i as f64 / 48.0);
            let pts: Vec<Pt> = (0..=48).map(on).map(|(x, y)| pt(x, y)).collect();
            cv.polyline(&pts, s(1.5), th.text);
            for (i, t) in [0.0, 0.5, 1.0].into_iter().enumerate() {
                let hot = self.hover == Hit::Pan(Pb::Ramp(i as u8)) || self.ramp_held(i as u8);
                let (x, y) = at(t);
                let r = s(if i == 1 { 3.5 } else { 5.0 }) + if hot { s(1.0) } else { 0.0 };
                let fill = if i == 1 && !hot { th.bg } else { th.text };
                cv.fill_circle(x, y, r, fill);
                cv.stroke_circle(x, y, r, s(1.5), th.text);
            }
        }
        cv.pop_clip();
    }

    // -----------------------------------------------------------------------
    // Le clip audio
    // -----------------------------------------------------------------------

    fn draw_audio(&self, cv: &mut Canvas<'_>, th: &Theme, tint: Color, bx: &mut Vec<HBox>) {
        let l = self.lay;
        let s = |v: f32| th.s(v);
        let Some(a) = self.audio() else { return };
        // Les points de l'enveloppe se tirent (la peinture vient plus bas).
        let env = self.env_points();
        for (pt, (x, y)) in &env {
            let d = s(9.0);
            let hit = Hit::Pan(Pb::Wave(*pt));
            bx.push((x - d, y - d, 2.0 * d, 2.0 * d, hit));
        }
        if !cv.push_clip(l.sx, l.gy, l.sw, l.gh) {
            cv.pop_clip();
            return;
        }
        let (xa, xb) = (self.x_of(a.qn0), self.x_of(a.qn1));
        let back = th.bg.mix(Color::BLACK, 0.08);
        cv.fill_rect(l.sx, l.gy, l.sw, l.gh, th.bg.mix(Color::BLACK, 0.2));
        // Une case : le fichier entier, la region en clair dedans.
        if let Some(c) = &a.cell {
            let (x0, x1) = (self.x_of(0.0), self.x_of(c.src_qn));
            cv.fill_rect(x0, l.gy, x1 - x0, l.gh, back);
        }
        cv.fill_rect(xa, l.gy, xb - xa, l.gh, th.bg.mix(th.text, 0.05));
        self.draw_lines(cv, th);
        // L'onde telle qu'on l'entend : le gain, les fondus, l'enveloppe ;
        // celle du fichier derriere, a peine visible, quand elle en differe.
        let mid = l.gy + l.gh * 0.5;
        let half = l.gh * 0.46;
        let g = if a.gain_db <= -60.0 {
            0.0
        } else {
            10f32.powf(a.gain_db / 20.0)
        };
        let wave = hex(0xa8a8a8).mix(tint, 0.62);
        let wave_out = back.mix(wave, 0.32);
        let raw = Color::WHITE.with_alpha(26);
        let changed =
            (g - 1.0).abs() > 1e-3 || a.env.is_some() || a.fade_in > 0.0 || a.fade_out > 0.0;
        if a.pk.2 > 0 && !a.peaks.is_empty() {
            let x0 = self.x_of(a.pk.0);
            let x1 = self.x_of(a.pk.1);
            let n = a.peaks.len();
            let cw = (x1 - x0) / n as f32;
            for (k, &(lo, hi)) in a.peaks.iter().enumerate() {
                // (Des pixels entiers : sans jour entre deux colonnes.)
                let x = (x0 + k as f32 * cw).floor();
                let w = ((x0 + (k + 1) as f32 * cw).floor() - x).max(1.0);
                if x + w < l.sx || x > l.sx + l.sw {
                    continue;
                }
                let q = a.pk.0 + (a.pk.1 - a.pk.0) * (k as f64 + 0.5) / n as f64;
                // Hors de la region (une case) : l'onde en retrait.
                let inside = q >= a.qn0 && q <= a.qn1;
                let (lv, c) = if inside {
                    (g * self.level_at(a, q) as f32, wave)
                } else {
                    (1.0, wave_out)
                };
                let mut col = |lv: f32, c: Color| {
                    let top = mid - (hi * lv).clamp(-1.0, 1.0) * half;
                    let bot = mid - (lo * lv).clamp(-1.0, 1.0) * half;
                    let h = (bot - top).abs().max(1.0);
                    cv.fill_rect(x, top.min(bot), w, h, c);
                };
                if changed && inside {
                    col(1.0, raw);
                }
                col(lv, c);
                // Trop fort : le bord rougit.
                if inside && (hi * lv > 1.0 || lo * lv < -1.0) {
                    let h = s(2.0);
                    if hi * lv > 1.0 {
                        cv.fill_rect(x, mid - half, w, h, th.error);
                    }
                    if lo * lv < -1.0 {
                        cv.fill_rect(x, mid + half - h, w, h, th.error);
                    }
                }
            }
        }
        cv.fill_rect(xa, mid.round(), xb - xa, 1.0, th.seam.fade(0.8));
        let mirror = self.mirrored();
        // Le fondu de la boucle : sa fin s'eteint pendant que son debut
        // revient.
        let looped = a.cell.as_ref().is_some_and(|c| c.looped);
        if looped && a.xfade > 0.0 {
            let w = (a.xfade.min(a.qn1 - a.qn0) * l.ppq as f64) as f32;
            let x = if mirror { xa } else { xb - w };
            cv.fill_rect(x, l.gy, w, l.gh, tint.fade(0.16));
            let (top, bot) = (l.gy + s(4.0), l.gy + l.gh);
            for (ya, yb) in [(top, bot), (bot, top)] {
                cv.line(x, ya, x + w, yb, s(1.5), tint.fade(0.9));
            }
        }
        // Une case : la bande de la boucle (grise si elle joue une fois).
        if a.cell.is_some() {
            let c = if looped { tint } else { th.text_faint };
            cv.fill_rect(xa, l.gy, xb - xa, s(3.0), c);
        }
        // La ligne du gain.
        let gy = self.gain_y(a.gain_db);
        let hot = |h: Hit| self.hover == h || self.audio_drag_hit() == Some(h);
        let (t, c) = if hot(Hit::Gain) {
            (s(2.0), tint)
        } else {
            (1.0, tint.fade(0.55))
        };
        cv.fill_rect(xa, gy.round(), xb - xa, t, c);
        // Les fondus : leurs courbes, et leurs poignees.
        let (fi, fo) = self.fade_xs(a);
        let fc = th.text.fade(0.75);
        let (start, end) = if mirror { (xb, xa) } else { (xa, xb) };
        for (on, edge, at) in [(a.fade_in > 0.0, start, fi), (a.fade_out > 0.0, end, fo)] {
            if on {
                cv.line(edge, mid, at, l.gy + s(4.0), s(1.5), fc);
                cv.line(edge, mid, at, l.gy + l.gh - 1.0, s(1.5), fc);
            }
        }
        if let Some(e) = a.env.filter(|_| self.env_shown()) {
            // L'enveloppe : la courbe qui joue, et son reflet. Une case qui
            // boucle ne s'eteint qu'apres son arret : la fin deborde.
            let spq = self.qn_ms() / 1000.0;
            let len = (a.qn1 - a.qn0) * spq;
            let tail = self.env_tail();
            let past = tail.unwrap_or(0.0);
            // Un point tous les trois pixels, et les coudes, exacts.
            let n = ((xb - xa) / s(3.0)).clamp(24.0, 400.0) as usize;
            let k = n as f64 / len.max(1e-6);
            let m = n + ((past * k).ceil() as usize).min(400);
            let bends = [e.a, e.a + e.d, len - e.r, len, len + past];
            let mut ts: Vec<f64> = (0..=m).map(|i| i as f64 / k).chain(bends).collect();
            ts.retain(|t| (0.0..=len + past).contains(t));
            ts.sort_by(f64::total_cmp);
            for (d, al) in [(-1.0f32, 0.35), (1.0, 1.0)] {
                let mut line: Vec<Pt> = Vec::with_capacity(ts.len() + 1);
                for &t in &ts {
                    let v = if tail.is_some() {
                        e.stopped(t, len)
                    } else if a.cell.as_ref().is_some_and(|c| c.looped) {
                        e.held(t)
                    } else {
                        e.at(t, len)
                    };
                    let x = start + (end - start) * (t / len.max(1e-6)) as f32;
                    line.push(pt(x, mid - d * half * v as f32));
                }
                if past == 0.0 {
                    line.push(pt(end, mid));
                }
                cv.polyline(&line, s(2.0), tint.fade(al));
            }
            for &(p, (x, y)) in &env {
                let hot = self.hover == Hit::Pan(Pb::Wave(p)) || self.env_held(p);
                let r = s(if hot { 7.0 } else { 5.5 });
                cv.fill_circle(x, y, r, th.bg);
                let c = if hot { th.text } else { tint };
                cv.stroke_circle(x, y, r, s(2.0), c);
            }
        }
        let y = self.fade_y();
        for (x, hit, left) in [(fi, Hit::FadeIn, mirror), (fo, Hit::FadeOut, !mirror)] {
            let sz = s(9.0);
            let c = if hot(hit) { th.text } else { th.text_dim };
            let x = if left { x - sz } else { x };
            cv.fill_rect(x.round(), y.round(), sz, sz, c);
        }
        // Les bords.
        for (x, hit) in [(xa, Hit::EdgeL), (xb, Hit::EdgeR)] {
            let (d, w, c) = if hot(hit) {
                (s(1.5), s(3.0), tint)
            } else {
                (0.5, 1.0, th.text_dim)
            };
            cv.fill_rect(x - d, l.gy, w, l.gh, c);
        }
        cv.pop_clip();
    }

    /// Ce que les fondus et l'enveloppe laissent du son a la noire `q`.
    fn level_at(&self, a: &crate::Audio, q: f64) -> f64 {
        let len = a.qn1 - a.qn0;
        let mut t = q - a.qn0;
        if self.mirrored() {
            t = len - t;
        }
        let mut k = 1.0;
        if a.fade_in > 0.0 && t < a.fade_in {
            k *= (t / a.fade_in).clamp(0.0, 1.0);
        }
        if a.fade_out > 0.0 && t > len - a.fade_out {
            k *= ((len - t) / a.fade_out).clamp(0.0, 1.0);
        }
        if let Some(e) = &a.env {
            let spq = self.qn_ms() / 1000.0;
            // (Qui boucle : la fin vient apres l'arret.)
            k *= if a.cell.as_ref().is_some_and(|c| c.looped) {
                e.held(t * spq)
            } else {
                e.at(t * spq, len * spq)
            };
        }
        k
    }

    /// Une case qui boucle joue la fin de son enveloppe apres son arret : de
    /// combien (s) elle deborde. `None` : la fin est dans la region (une
    /// fois par passe), ou un fondu de sortie la remplace.
    pub(crate) fn env_tail(&self) -> Option<f64> {
        let a = self.audio()?;
        let looped = a.cell.as_ref().is_some_and(|c| c.looped);
        a.env.filter(|_| looped && a.fade_out <= 0.0).map(|e| e.r)
    }

    /// Les points de l'enveloppe sur l'onde, si elle s'y montre.
    fn env_points(&self) -> Vec<(EnvPt, (f32, f32))> {
        let Some(a) = self.audio() else {
            return Vec::new();
        };
        let Some(e) = a.env.filter(|_| self.env_shown()) else {
            return Vec::new();
        };
        let l = self.lay;
        let spq = (self.qn_ms() / 1000.0).max(1e-6);
        let len = a.qn1 - a.qn0;
        let end = len * spq;
        let tail = self.env_tail();
        let x = |t: f64| {
            let q = (t / spq).clamp(0.0, len + tail.unwrap_or(0.0) / spq);
            self.x_of(if self.mirrored() {
                a.qn1 - q
            } else {
                a.qn0 + q
            })
        };
        let (mid, half) = (l.gy + l.gh * 0.5, l.gh * 0.46);
        let y = |v: f64| mid - half * v as f32;
        let mut v = vec![
            (EnvPt::Attack, (x(e.a.min(end)), y(1.0))),
            (EnvPt::Decay, (x((e.a + e.d).min(end)), y(e.s))),
        ];
        let looped = a.cell.as_ref().is_some_and(|c| c.looped);
        match tail {
            Some(r) => v.push((EnvPt::Release, (x(end + r), mid))),
            None if !looped => v.push((EnvPt::Release, (x((end - e.r).max(0.0)), y(e.s)))),
            None => {}
        }
        // Au bord de la vue, un point reste entier.
        let r = 7.0 * self.scale;
        let (x0, x1) = (l.sx, l.sx + l.sw);
        for p in &mut v {
            let x = &mut p.1.0;
            if (x0 - 1.0..=x1 + 1.0).contains(x) {
                *x = x.clamp(x0 + r, (x1 - r).max(x0 + r));
            }
        }
        v
    }

    // -----------------------------------------------------------------------
    // La tete de lecture, les barres de defilement
    // -----------------------------------------------------------------------

    fn draw_scrollbars(&self, cv: &mut Canvas<'_>, th: &Theme) {
        let l = self.lay;
        let s = |v: f32| th.s(v);
        let x0 = self.pan.right;
        cv.fill_rect(x0, l.hs_y, l.w - x0, l.hs_h, th.bg);
        if matches!(self.clip, Clip::None) {
            return;
        }
        let (tx, tw) = self.hthumb();
        let hh = s(6.0);
        let ty = l.hs_y + ((l.hs_h - hh) * 0.5).round();
        cv.fill_round_rect(l.sx, ty, l.sw, hh, s(3.0), th.field);
        let hot = self.hover == Hit::HScroll || self.hscroll_hot();
        cv.fill_round_rect(
            tx,
            ty,
            tw,
            hh,
            s(3.0),
            if hot { th.text_dim } else { th.text_faint },
        );
        // La verticale, quand les rangs debordent.
        if matches!(self.clip, Clip::Midi(_)) && l.content_h > l.gh + 0.5 {
            let x = l.sx + l.sw + s(2.0);
            let w = s(6.0);
            let k = l.gh / l.content_h;
            let h = (l.gh * k).max(s(20.0)).min(l.gh);
            let room = l.gh - h;
            let maxv = (l.content_h - l.gh).max(1.0);
            let y = l.gy + room * (self.vscroll / maxv);
            cv.fill_round_rect(x, l.gy, w, l.gh, s(3.0), th.field);
            cv.fill_round_rect(
                x,
                y,
                w,
                h,
                s(3.0),
                if self.hover == Hit::VScroll {
                    th.text_dim
                } else {
                    th.text_faint
                },
            );
        }
    }
}

/// La longueur d'une region, en mesures et en temps (« 2 bars », « 1 bar
/// 2 beats », « 3 beats »).
fn len_label(len: f64, bar: f64) -> String {
    let bars = ((len + 1e-6) / bar.max(1e-9)).floor();
    let rest = len - bars * bar;
    let mut s = String::new();
    if bars >= 1.0 {
        s = format!("{} bar{}", bars as i64, if bars == 1.0 { "" } else { "s" });
    }
    if rest > 1e-3 {
        let r = if (rest - rest.round()).abs() < 1e-3 {
            format!("{}", rest.round() as i64)
        } else {
            format!("{rest:.2}")
        };
        if !s.is_empty() {
            s.push(' ');
        }
        let one = (rest - 1.0).abs() < 1e-3;
        s += &format!("{r} beat{}", if one { "" } else { "s" });
    }
    if s.is_empty() {
        s.push('0');
    }
    s
}
