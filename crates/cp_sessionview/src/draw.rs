//! Le dessin de la Session.

use cp_gfx::text::{Align, TextCache};
use cp_gfx::{Canvas, Color, hex, rgb};
use cp_session::{CellState, ClockMode, Kind, Session};
use cp_ui::paint::rrect;
use cp_ui::tokens::{Role, shift};
use cp_ui::{Icon, IconCache, Theme, Tokens};

use crate::strip::track_color;
use crate::{Drag, Hit, Land, Layout, Strip, Tool, View};

/// Les couleurs d'etat de la Session.
pub struct Ink;

impl Ink {
    pub const PLAY: u32 = 0x5BD07A;
    pub const REC: u32 = 0xE5534B;
    pub const QUEUE: u32 = 0xF0B44C;
    pub const DUB: u32 = 0xE58A4B;
}

fn tint(base: Color, c: Color, k: f32) -> Color {
    base.mix(c, k)
}

impl View {
    /// Dessine toute la vue. `now` : le frame du moteur (la barre de passe) ;
    /// `t` : des secondes qui avancent (les clignotements) ; `msg` : le
    /// message bref de la barre d'etat.
    pub fn draw(
        &mut self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        icons: &mut IconCache,
        th: &Theme,
        ses: &Session,
        strips: &[Strip],
        now: i64,
        t: f64,
        msg: Option<&str>,
        w: f32,
        h: f32,
    ) {
        self.size = (w, h);
        self.scale = th.scale;
        self.set_strips(strips);
        self.gutter_w = if ses.scene_meta.values().any(|m| !m.name.is_empty()) {
            crate::geo::GUTTER_NAMED
        } else {
            crate::geo::GUTTER
        };
        let l = self.layout(th, w, h);
        self.clamp_scroll(ses, &l);
        // La page, un peu plus sombre que les colonnes ; chaque colonne court
        // de son en-tete au pied de sa tranche.
        let tk = Tokens::of(th);
        cv.fill_rect(0.0, 0.0, w, h, shift(tk.c.bg, -7));
        for i in 0..ses.cols.len() {
            if let Some(x) = self.col_x(&l, i).filter(|x| *x < w) {
                cv.fill_rect(x, l.header_y, l.col_w, l.status_y - l.header_y, tk.c.bg);
            }
        }
        self.draw_toolbar(cv, text, icons, th, ses, &l, t);
        self.draw_headers(cv, text, th, ses, strips, &l);
        self.draw_grid(cv, text, icons, th, ses, &l, now, t);
        self.draw_stops(cv, icons, th, ses, &l);
        self.draw_scroll(cv, th, ses, &l);
        // La ligne entre la grille et les tranches (on la tire).
        let t = (2.0 * l.s).round();
        let c = if self.hover == Hit::Seam || matches!(self.drag, Some(Drag::Seam { .. })) {
            tk.c.accent
        } else {
            shift(tk.c.bg, -19)
        };
        cv.fill_rect(0.0, l.mixer_y - t, w, t, c);
        if l.mixer_h > 0.0 {
            self.draw_mixer(cv, text, icons, th, ses, strips, &l);
        }
        self.draw_status(cv, text, th, ses, &l, msg);
        // Les onglets de la vue ancree, par-dessus le pied de la ligne
        // d'etat.
        self.dock.draw(cv, text, th, w, h, self.grabbing_handle());
        self.draw_ghost(cv, text, th, ses, strips, &l);
        // Un popover ouvert : par-dessus tout.
        if let Some(p) = self.pop.as_mut() {
            p.layout(th, text, w, h);
            p.draw(cv, th, text, icons);
        }
    }

    fn draw_toolbar(
        &self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        icons: &mut IconCache,
        th: &Theme,
        ses: &Session,
        l: &Layout,
        t: f64,
    ) {
        let s = l.s;
        cv.fill_rect(0.0, 0.0, l.w, l.header_y, th.bar);
        cv.fill_rect(0.0, l.header_y - 1.0, l.w, 1.0, th.seam);
        let by = (3.0 * s).round();
        let bh = l.header_y - 2.0 * by;
        let r = (4.0 * s).round();
        let isz = (14.0 * s).round() as u16;
        let font = th.font_small();
        let any_rec = ses.cols.iter().any(|c| c.run.rec.is_some());
        let any_dub = ses.cols.iter().any(|c| c.run.dub.is_some());
        for (tool, x, bw) in self.tools(l) {
            let hov = self.hover == Hit::Tool(tool);
            let on = match tool {
                Tool::Clock => ses.clock == ClockMode::Follow,
                Tool::Overdub => any_dub,
                Tool::ArrangeRec => ses.arr_rec,
                // Des pistes tues par la Session : le retour est possible.
                Tool::BackToArrange => !ses.hushed.is_empty(),
                _ => false,
            };
            let bg = if on {
                th.sel
            } else if hov {
                th.hover
            } else {
                th.bar
            };
            cv.fill_round_rect(x, by, bw, bh, r, bg);
            let ic = |c: Color| c;
            let fg = if on { th.text } else { th.text_dim };
            match tool {
                Tool::Clock => {
                    let label = match ses.clock {
                        ClockMode::Free => "Free",
                        ClockMode::Follow => "Follow",
                    };
                    text.draw_in(cv, font, x, by, bw, bh, label, fg, Align::Center);
                }
                Tool::Quant => {
                    text.draw_in(
                        cv,
                        font,
                        x,
                        by,
                        bw,
                        bh,
                        &format!("Q {}", ses.q.label()),
                        fg,
                        Align::Center,
                    );
                }
                Tool::Rec => {
                    text.draw_in(
                        cv,
                        font,
                        x,
                        by,
                        bw,
                        bh,
                        &format!("Rec {}", ses.rec_bars),
                        fg,
                        Align::Center,
                    );
                }
                _ => {
                    let (icon, c) = match tool {
                        Tool::Overdub => {
                            (Icon::CirclePlus, if any_dub { hex(Ink::DUB) } else { fg })
                        }
                        Tool::StopAll => (Icon::Stop, fg),
                        Tool::Panic => (Icon::Zap, fg),
                        Tool::Capture => (Icon::Camera, fg),
                        Tool::ArrangeRec => (
                            Icon::Circle,
                            if any_rec && (t * 2.0).fract() < 0.5 {
                                hex(Ink::REC)
                            } else {
                                fg
                            },
                        ),
                        Tool::BackToArrange => (
                            Icon::Reverse,
                            if ses.hushed.is_empty() {
                                fg
                            } else {
                                hex(Ink::QUEUE)
                            },
                        ),
                        _ => (Icon::Help, fg),
                    };
                    let ix = x + (bw - isz as f32) * 0.5;
                    let iy = by + (bh - isz as f32) * 0.5;
                    icons.draw(cv, icon, ix, iy, isz, ic(c), false);
                }
            }
        }
        // Le tempo, a droite des boutons.
        let tx = self
            .tools(l)
            .iter()
            .find(|t| t.0 == Tool::BackToArrange)
            .map_or(0.0, |t| t.1 + t.2 + (10.0 * s).round());
        let bpm = format!("{:.1} BPM", ses.bpm);
        text.draw_in(
            cv,
            th.font_small(),
            tx,
            by,
            (90.0 * s).round(),
            bh,
            &bpm,
            th.text_faint,
            Align::Left,
        );
    }

    fn draw_headers(
        &self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        th: &Theme,
        ses: &Session,
        strips: &[Strip],
        l: &Layout,
    ) {
        let s = l.s;
        let tk = Tokens::of(th);
        let y = l.header_y;
        let hh = l.grid_y - l.header_y;
        let f = tk.font(Role::LabelSemi);
        let small = tk.font(Role::Small);
        for (i, c) in ses.cols.iter().enumerate() {
            let Some(x) = self.col_x(l, i) else { continue };
            if x > l.w {
                break;
            }
            // La piste choisie dans REAPER s'eclaire (comme sa tranche).
            let sel = strips.get(i).is_some_and(|st| st.selected);
            let hov = self.hover == Hit::Header(i);
            let up = if sel {
                12
            } else if hov {
                6
            } else {
                1
            };
            cv.fill_rect(x, y, l.col_w, hh, shift(tk.c.bg, up));
            if sel {
                cv.fill_rect(x, y + hh - 2.0, l.col_w, (2.0 * s).round(), th.accent);
            }
            // La couleur de la piste, un trait en haut.
            let line = if c.track.color.is_some() {
                track_color(th, ses, i)
            } else {
                tk.c.dim_line
            };
            cv.fill_rect(x, y, l.col_w, (3.0 * s).round(), line);
            let name = if c.held { "—" } else { c.track.name.as_str() };
            let pad = (6.0 * s).round();
            let r = (5.0 * s).round();
            let tag = c.motion.tag();
            let tag_w = if tag.is_empty() || l.col_w < 42.0 * s {
                0.0
            } else {
                text.measure_t(small.font, tag, small.track).ceil() + pad
            };
            let room = l.col_w - 2.0 * pad - 2.0 * r - pad - tag_w;
            let fg = if c.held { tk.c.faint } else { tk.c.bright };
            let (ty, tah) = (y + (2.0 * s).round(), hh - (2.0 * s).round());
            text.draw_in_t(
                cv,
                f.font,
                x + pad,
                ty,
                room,
                tah,
                name,
                fg,
                Align::Left,
                f.track,
            );
            if tag_w > 0.0 {
                text.draw_in_t(
                    cv,
                    small.font,
                    x + pad + room,
                    ty,
                    tag_w,
                    tah,
                    tag,
                    tk.c.dim,
                    Align::Left,
                    small.track,
                );
            }
            // L'armement.
            if !c.held {
                let cx = x + l.col_w - pad - r;
                let cy = y + hh * 0.5 + 1.0;
                if c.track.armed {
                    cv.fill_circle(cx, cy, r, hex(Ink::REC));
                } else {
                    let hv = self.hover == Hit::Arm(i);
                    cv.stroke_circle(
                        cx,
                        cy,
                        r - 0.5,
                        1.0,
                        if hv { tk.c.bright } else { tk.c.faint },
                    );
                }
            }
        }
    }

    fn draw_grid(
        &self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        icons: &mut IconCache,
        th: &Theme,
        ses: &Session,
        l: &Layout,
        now: i64,
        t: f64,
    ) {
        let s = l.s;
        cv.push_clip(0.0, l.grid_y, l.w, l.grid_h);
        let font = th.font_small();
        for k in 0..=l.rows_vis {
            let scene = self.scroll_row + k;
            if scene >= ses.scenes {
                break;
            }
            let y = l.grid_y + k as f32 * l.cell_h;
            // La gouttiere : le triangle de la scene et son numero.
            let hov = self.hover == Hit::Scene(scene);
            let any = (0..ses.cols.len()).any(|c| ses.clip(c, scene).is_some());
            let fg = if hov {
                th.text
            } else if any {
                th.text_dim
            } else {
                th.text_faint
            };
            // Sa couleur : un trait au bord et le triangle teinte.
            let col = ses
                .scene_color(scene)
                .and_then(|c| cp_session::COLORS.get(c as usize - 1))
                .map(|c| rgb(c.1.0, c.1.1, c.1.2));
            if let Some(c) = col {
                cv.fill_rect(0.0, y + 1.0, (3.0 * s).round(), l.cell_h - 2.0, c);
            }
            let isz = (9.0 * s).round() as u16;
            icons.draw(
                cv,
                Icon::Play,
                (6.0 * s).round(),
                y + (l.cell_h - isz as f32) * 0.5,
                isz,
                col.filter(|_| !hov).unwrap_or(fg),
                any || col.is_some(),
            );
            // Son nom, sinon son numero.
            let (label, lc) = match ses.scene_name(scene) {
                Some(n) => (n.to_string(), if hov { th.text } else { th.text_dim }),
                None => (format!("{}", scene + 1), th.text_faint),
            };
            text.draw_in(
                cv,
                font,
                (18.0 * s).round(),
                y,
                l.gutter - (19.0 * s).round(),
                l.cell_h,
                &label,
                lc,
                Align::Left,
            );
            for (i, _) in ses.cols.iter().enumerate() {
                let Some(x) = self.col_x(l, i) else { continue };
                if x > l.w {
                    break;
                }
                self.draw_cell(
                    cv,
                    text,
                    icons,
                    th,
                    ses,
                    l,
                    i,
                    scene,
                    x,
                    y + 1.0,
                    l.col_w,
                    l.cell_h - 2.0,
                    now,
                    t,
                );
            }
        }
        cv.pop_clip();
    }

    fn draw_cell(
        &self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        icons: &mut IconCache,
        th: &Theme,
        ses: &Session,
        l: &Layout,
        col: usize,
        scene: usize,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        now: i64,
        t: f64,
    ) {
        let s = l.s;
        let st = ses.state(col, scene);
        let clip = ses.clip(col, scene);
        let tc = ses
            .cols
            .get(col)
            .and_then(|c| c.track.color)
            .map(|(r, g, b)| rgb(r, g, b));
        let filled = clip.is_some();
        let tk = Tokens::of(th);
        // Un clip prend la couleur de sa piste (ou la sienne) : a peine au
        // repos, franchement quand il joue.
        let ground = if filled { shift(tk.c.bg, 8) } else { tk.c.bg };
        let own = clip
            .and_then(|c| c.rgb())
            .map(|(r, g, b)| rgb(r, g, b))
            .or(if filled { tc } else { None });
        let mut bg = own.map_or(ground, |c| tint(ground, c, 0.14));
        let blink = (t * 1.59 * 2.0).fract() < 0.5;
        bg = match st {
            CellState::Playing => {
                own.map_or_else(|| tint(bg, hex(Ink::PLAY), 0.34), |c| tint(ground, c, 0.42))
            }
            CellState::Overdub => tint(bg, hex(Ink::DUB), 0.40),
            CellState::Recording => tint(bg, hex(Ink::REC), 0.42),
            CellState::Queued | CellState::Waiting | CellState::RecQueued | CellState::Stopping => {
                tint(bg, hex(Ink::QUEUE), 0.18)
            }
            _ => bg,
        };
        let sel = ses.sel == (col, scene) || ses.selection.contains(&(col, scene));
        let hov_cell =
            matches!(self.hover, Hit::Cell { col: c, scene: sc, .. } if c == col && sc == scene);
        if hov_cell {
            bg = bg.mix(th.text, 0.05);
        }
        let r = (3.0 * s).round();
        cv.fill_round_rect(x, y, w, h, r, bg);
        if sel {
            cv.stroke_round_rect(x + 0.5, y + 0.5, w - 1.0, h - 1.0, r, 1.0, tk.c.dim);
        }
        // Un lancement qui attend : un contour qui clignote.
        if matches!(
            st,
            CellState::Queued | CellState::Waiting | CellState::RecQueued | CellState::Stopping
        ) && blink
        {
            let c = if st == CellState::RecQueued {
                hex(Ink::REC)
            } else {
                hex(Ink::QUEUE)
            };
            cv.stroke_round_rect(x + 0.5, y + 0.5, w - 1.0, h - 1.0, r, 1.0, c);
        }
        // La bande gauche : l'icone du geste.
        let sw = (crate::geo::STRIP_W * s).round();
        let hov_strip = matches!(self.hover, Hit::Cell { col: c, scene: sc, strip: true } if c == col && sc == scene);
        if hov_strip {
            cv.fill_rect(x, y, sw, h, bg.mix(th.text, 0.10));
        }
        let isz = (9.0 * s).round() as u16;
        let ix = x + (sw - isz as f32) * 0.5;
        let iy = y + (h - isz as f32) * 0.5;
        let armed = ses.cols.get(col).is_some_and(|c| c.track.armed);
        match st {
            CellState::Empty => {
                if armed {
                    cv.stroke_circle(
                        ix + isz as f32 * 0.5,
                        iy + isz as f32 * 0.5,
                        isz as f32 * 0.4,
                        1.0,
                        hex(Ink::REC).mix(bg, 0.4),
                    );
                }
            }
            CellState::Recording => {
                let a = 0.5 + 0.5 * (t * 5.0).sin() as f32;
                cv.fill_circle(
                    ix + isz as f32 * 0.5,
                    iy + isz as f32 * 0.5,
                    isz as f32 * 0.42,
                    hex(Ink::REC).mix(bg, 0.5 - 0.5 * a),
                );
            }
            CellState::RecQueued => {
                let a = 0.5 + 0.5 * (t * 2.0).sin() as f32;
                cv.fill_circle(
                    ix + isz as f32 * 0.5,
                    iy + isz as f32 * 0.5,
                    isz as f32 * 0.38,
                    hex(Ink::REC).mix(bg, 0.7 - 0.4 * a),
                );
            }
            CellState::Playing | CellState::Overdub | CellState::Stopping => {
                icons.draw(cv, Icon::Play, ix, iy, isz, tk.c.bright, true);
            }
            CellState::Queued | CellState::Waiting => {
                icons.draw(cv, Icon::Play, ix, iy, isz, hex(Ink::QUEUE), blink);
            }
            CellState::Stopped => {
                icons.draw(cv, Icon::Play, ix, iy, isz, tk.c.label, true);
            }
        }
        let Some(c) = clip else { return };
        // Le nom et la ligne du dessous.
        let tx = x + sw;
        let tw = w - sw - (4.0 * s).round();
        let name = if c.name.is_empty() {
            match &c.kind {
                Kind::Midi(_) => "MIDI".to_string(),
                Kind::Audio(a) => std::path::Path::new(&a.path)
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default(),
            }
        } else {
            c.name.clone()
        };
        // Une case haute montre aussi sa longueur ; sinon elle est au survol.
        let two = h >= 34.0 * s;
        let (f, small) = (tk.font(Role::Label).font, tk.font(Role::Small).font);
        if two {
            let lh = h * 0.5;
            text.draw_in(cv, f, tx, y + 2.0, tw, lh, &name, tk.c.bright, Align::Left);
            let sub = match &c.kind {
                Kind::Midi(n) => {
                    format!("{} · {}", cp_session::clip::length_label(c.bars), n.len())
                }
                Kind::Audio(a) => {
                    let b = a.src_bpm.map(|b| format!("{b:.0}")).unwrap_or_default();
                    format!("{} · {b}", cp_session::clip::length_label(c.bars))
                }
            };
            text.draw_in(
                cv,
                small,
                tx,
                y + lh - 2.0,
                tw,
                lh,
                &sub,
                tk.c.dim,
                Align::Left,
            );
        } else {
            text.draw_in(cv, f, tx, y, tw, h, &name, tk.c.bright, Align::Left);
        }
        // Les passes jouees, a droite.
        let run = &ses.cols[col].run;
        if matches!(st, CellState::Playing | CellState::Overdub) && run.passes > 0 && w > 70.0 * s {
            let p = format!("x{}", run.passes + 1);
            text.draw_in(
                cv,
                small,
                x,
                y + 1.0,
                w - (5.0 * s).round(),
                if two { h * 0.5 } else { h },
                &p,
                tk.c.text,
                Align::Right,
            );
        }
        // La barre de passe.
        if matches!(
            st,
            CellState::Playing | CellState::Overdub | CellState::Stopping
        ) {
            if let Some((k, _)) = ses.progress(col, now) {
                let bh = (2.0 * s).round().max(1.0);
                let by = y + h - bh - 1.0;
                let c = own.map_or(hex(Ink::PLAY), |c| c.mix(tk.c.bright, 0.35));
                cv.fill_rect(tx, by, tw, bh, bg.mix(tk.c.bright, 0.12));
                cv.fill_rect(tx, by, (tw * k as f32).round(), bh, c);
            }
        }
        if st == CellState::Recording {
            if let Some(tk) = &run.rec {
                let k = ((now - tk.start_f) as f64 / (tk.end_f - tk.start_f).max(1) as f64)
                    .clamp(0.0, 1.0);
                let bh = (2.0 * s).round().max(1.0);
                cv.fill_rect(
                    tx,
                    y + h - bh - 1.0,
                    (tw * k as f32).round(),
                    bh,
                    hex(Ink::REC),
                );
            }
        }
    }

    fn draw_stops(
        &self,
        cv: &mut Canvas<'_>,
        icons: &mut IconCache,
        th: &Theme,
        ses: &Session,
        l: &Layout,
    ) {
        let s = l.s;
        let y = l.stop_y;
        let hh = l.scroll_y - y;
        let isz = (9.0 * s).round() as u16;
        let iy = y + (hh - isz as f32) * 0.5;
        let hv = self.hover == Hit::StopAll;
        icons.draw(
            cv,
            Icon::Stop,
            (8.0 * s).round(),
            iy,
            isz,
            if hv { th.text } else { th.text_dim },
            true,
        );
        for (i, col) in ses.cols.iter().enumerate() {
            let Some(x) = self.col_x(l, i) else { continue };
            if x > l.w {
                break;
            }
            let playing = col.run.play.is_some();
            let hv = self.hover == Hit::StopCol(i);
            let c = if hv {
                th.text
            } else if playing {
                th.text_dim
            } else {
                th.text_faint
            };
            icons.draw(
                cv,
                Icon::Stop,
                x + (l.col_w - isz as f32) * 0.5,
                iy,
                isz,
                c,
                playing,
            );
        }
    }

    fn draw_scroll(&self, cv: &mut Canvas<'_>, th: &Theme, ses: &Session, l: &Layout) {
        let cols = ses.cols.len() + 1;
        let y = l.scroll_y;
        let hh = l.seam_y - y;
        if cols <= l.cols_vis {
            return;
        }
        let track = l.w - l.gutter;
        let k = l.cols_vis as f32 / cols as f32;
        let tw = (track * k).max(20.0 * l.s);
        let tx = l.gutter + (track - tw) * (self.scroll_col as f32 / (cols - l.cols_vis) as f32);
        let r = (hh * 0.5 - 1.0).max(1.0);
        cv.fill_round_rect(tx, y + 2.0, tw, hh - 4.0, r, th.text_faint);
    }

    fn draw_status(
        &self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        th: &Theme,
        ses: &Session,
        l: &Layout,
        msg: Option<&str>,
    ) {
        let s = l.s;
        let y = l.status_y;
        let hh = l.h - y;
        cv.fill_rect(0.0, y, l.w, hh, th.bar);
        cv.fill_rect(0.0, y, l.w, 1.0, th.seam);
        let pad = (8.0 * s).round();
        // L'onglet de la vue ancree tient un bout de la ligne.
        let (rl, rr) = self.dock.reserve(l.w, l.h, s);
        let line = match msg {
            Some(m) => m.to_string(),
            None => {
                let playing = ses.cols.iter().filter(|c| c.run.play.is_some()).count();
                if playing > 0 {
                    format!("{playing} playing")
                } else {
                    String::new()
                }
            }
        };
        text.draw_in(
            cv,
            th.font_small(),
            pad + rl,
            y,
            l.w - 2.0 * pad - rl - rr,
            hh,
            &line,
            th.text_dim,
            Align::Left,
        );
    }

    /// La colonne fantome (une piste neuve) et le fantome d'un glisser.
    fn draw_ghost(
        &self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        th: &Theme,
        ses: &Session,
        strips: &[Strip],
        l: &Layout,
    ) {
        let s = l.s;
        if let Some(x) = self.col_x(l, ses.cols.len()) {
            if x < l.w {
                let hv = self.hover == Hit::Ghost;
                let c = if hv { th.text_dim } else { th.text_faint };
                let y = l.header_y + 2.0;
                let hh = l.stop_y - y - 2.0;
                cv.dash_rect(
                    x + 0.5,
                    y + 0.5,
                    l.col_w - 1.0,
                    hh - 1.0,
                    3.0 * s,
                    3.0 * s,
                    c,
                );
                text.draw_in(
                    cv,
                    th.font(),
                    x,
                    l.header_y,
                    l.col_w,
                    l.grid_y - l.header_y,
                    "+",
                    c,
                    Align::Center,
                );
            }
        }
        // Une pastille sous la souris : ce qu'on porte, et ou ca va.
        let mut label: Option<String> = None;
        if let Some(from) = self.route_drag() {
            let (mx, my) = self.mouse;
            label = Some(self.route_label(ses, th, strips, from, mx, my));
            self.draw_cable(cv, th, ses, l);
        }
        // Un bouton tenu : sa valeur, au-dessus de lui.
        if let Some((col, fx, j)) = self.knob_drag() {
            let f = strips.get(col).and_then(|st| st.fx.get(fx));
            if let (Some((f, d)), Some((dx, dy, dw, _))) = (
                f.and_then(|f| Some((f, f.dials.get(j)?))),
                self.dev_rect(th, col, fx),
            ) {
                let t = f
                    .kind
                    .map_or_else(String::new, |k| crate::dev::dial_text(k, d.p, d.v));
                let n = self.dials_shown(l, f.dials.len()).max(1) as f32;
                let cx = dx + dw * (j as f32 + 0.5) / n;
                let cy = dy + (crate::geo::DEV_HEAD * s).round();
                self.bubble(cv, text, th, l, cx, cy, &t);
            }
        }
        if let Some((col, fx, copy)) = self.fx_drag() {
            let name = strips
                .get(col)
                .and_then(|st| st.fx.get(fx))
                .map_or("FX", |f| f.name.as_str());
            label = Some(if copy {
                format!("+ {name}")
            } else {
                name.to_string()
            });
        }
        if let Some(inc) = &self.incoming {
            // Une charge d'une autre vue (un pattern) : la case ou elle
            // arriverait s'eclaire.
            if let Some((c, sc)) = inc.cell {
                if let (Some(cx), Some(cy)) = (self.col_x(l, c), self.row_y(l, sc)) {
                    let (w, h) = (l.col_w, l.cell_h - 2.0);
                    cv.fill_round_rect(cx, cy + 1.0, w, h, (3.0 * s).round(), th.accent.fade(0.3));
                    cv.stroke_round_rect(
                        cx + 0.5,
                        cy + 1.5,
                        w - 1.0,
                        h - 1.0,
                        (3.0 * s).round(),
                        (2.0 * s).round(),
                        th.accent,
                    );
                }
            }
            self.pill(cv, text, th, l, inc.x, inc.y, &inc.label);
        }
        if let Some(label) = label {
            let (mx, my) = self.mouse;
            self.pill(cv, text, th, l, mx, my, &label);
        }
        self.draw_cell_ghost(cv, text, th, ses, l);
    }

    /// Ce que ferait le cable lache la : « Kick → Compressor : Volume ».
    pub fn route_label(
        &self,
        ses: &Session,
        th: &Theme,
        strips: &[Strip],
        src: usize,
        x: f32,
        y: f32,
    ) -> String {
        let name = |c: usize| ses.cols.get(c).map_or("", |c| c.track.name.as_str());
        let from = name(src);
        match self.route_target(ses, th, src, x, y) {
            Some(Land::Fx { dest, fx, param }) => {
                let Some(f) = strips.get(dest).and_then(|st| st.fx.get(fx)) else {
                    return from.to_string();
                };
                let what = f.kind.and_then(|k| {
                    let all = cp_fxc::key::targets(k);
                    let i = param.and_then(|p| crate::dev::target_of(k, p)).unwrap_or(0);
                    all.get(i)
                });
                match what {
                    Some(t) => format!("{from} \u{2192} {}: {}", f.name, t.name),
                    None => format!("{from} \u{2192} {}", f.name),
                }
            }
            Some(Land::New { .. }) => format!("{from} \u{2192} new effect"),
            Some(Land::Send { dest }) => format!("{from} \u{2192} {}", name(dest)),
            Some(Land::Loop { .. }) => "No loop".into(),
            None => format!("{from} \u{2192}"),
        }
    }

    /// Une bulle : une valeur, centree sur `cx`, son pied en `y`.
    fn bubble(
        &self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        th: &Theme,
        l: &Layout,
        cx: f32,
        y: f32,
        t: &str,
    ) {
        let tk = Tokens::of(th);
        let f = tk.font(Role::LabelSemi);
        let w = text.measure_t(f.font, t, f.track).ceil() + tk.s(12.0);
        let h = tk.h.bubble;
        let x = (cx - w * 0.5).round().clamp(0.0, (l.w - w).max(0.0));
        let y = (y - h - tk.s(2.0)).round();
        rrect(cv, x, y, w, h, tk.r.chip, tk.c.badge);
        text.draw_in_t(
            cv,
            f.font,
            x,
            y,
            w,
            h,
            t,
            tk.c.bright,
            Align::Center,
            f.track,
        );
    }

    /// Une pastille en haut a droite de la souris : ce qu'on porte.
    fn pill(
        &self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        th: &Theme,
        l: &Layout,
        mx: f32,
        my: f32,
        label: &str,
    ) {
        let s = l.s;
        let w = text.measure(th.font_small(), label) + (14.0 * s).round();
        let h = (18.0 * s).round();
        // Elle reste dans la fenetre (a gauche de la souris pres du bord).
        let x = if mx + (8.0 * s).round() + w > l.w {
            (mx - (8.0 * s).round() - w).max(0.0)
        } else {
            mx + (8.0 * s).round()
        };
        // Au-dessus de la souris : la cible visee reste visible.
        let y = (my - h - (6.0 * s).round()).clamp(0.0, (l.h - h).max(0.0));
        cv.fill_round_rect(x, y, w, h, (3.0 * s).round(), th.panel.mix(th.text, 0.1));
        cv.stroke_round_rect(
            x + 0.5,
            y + 0.5,
            w - 1.0,
            h - 1.0,
            (3.0 * s).round(),
            1.0,
            th.accent,
        );
        text.draw_in(
            cv,
            th.font_small(),
            x,
            y,
            w,
            h,
            label,
            th.text,
            Align::Center,
        );
    }

    /// Le fantome d'une case portee.
    fn draw_cell_ghost(
        &self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        th: &Theme,
        ses: &Session,
        l: &Layout,
    ) {
        let s = l.s;
        if let Some((col, scene, copy)) = self.cell_drag() {
            let Some(clip) = ses.clip(col, scene) else {
                return;
            };
            let (mx, my) = self.mouse;
            let w = l.col_w;
            let h = l.cell_h - 2.0;
            let x = mx - w * 0.3;
            let y = my - h * 0.5;
            let bg = th.panel.mix(th.text, 0.1);
            cv.fill_round_rect(x, y, w, h, (3.0 * s).round(), bg);
            cv.stroke_round_rect(
                x + 0.5,
                y + 0.5,
                w - 1.0,
                h - 1.0,
                (3.0 * s).round(),
                1.0,
                th.text_dim,
            );
            let name = if copy {
                format!("+ {}", clip.name)
            } else {
                clip.name.clone()
            };
            text.draw_in(
                cv,
                th.font_small(),
                x + (6.0 * s).round(),
                y,
                w - (8.0 * s).round(),
                h,
                &name,
                th.text,
                Align::Left,
            );
        }
    }
}
