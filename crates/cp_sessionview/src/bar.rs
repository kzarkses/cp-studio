//! La barre du haut. Trois groupes : jouer a gauche, les reglages au milieu,
//! le reste a droite (« ... »).
//!
//! La Session vit surtout ancree sur le cote, large de 400 pixels : ce qui ne
//! tient pas s'en va dans « ... », le plus rare d'abord, et rien ne se
//! chevauche. Les gestes rares ne se montrent que si la barre respire encore.

use cp_gfx::text::{Align, TextCache};
use cp_gfx::{Canvas, hex};
use cp_session::{ClockMode, Session};
use cp_ui::paint::rrect;
use cp_ui::tokens::{Role, shift};
use cp_ui::{Icon, IconCache, Theme, Tokens};

use crate::draw::Ink;
use crate::{Hit, Layout, Tool, View};

const ICON: f32 = 24.0;
const GAP: f32 = 2.0;
const CHIP_GAP: f32 = 4.0;
/// Entre deux groupes, un trait au milieu.
const GROUP: f32 = 13.0;
const EDGE: f32 = 6.0;
/// Le vide que les gestes rares doivent laisser.
const AIR: f32 = 120.0;
const TEMPO: f32 = 66.0;

/// La barre, posee.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bar {
    /// (bouton, x, largeur).
    pub on: Vec<(Tool, f32, f32)>,
    /// Ce qui n'a pas tenu, pour « ... ».
    pub off: Vec<Tool>,
    seps: Vec<f32>,
    tempo: Option<f32>,
}

fn width(t: Tool) -> f32 {
    match t {
        Tool::Quant => 54.0,
        Tool::In => 38.0,
        Tool::Rec => 52.0,
        Tool::Clock => 50.0,
        _ => ICON,
    }
}

impl View {
    pub fn bar(&self, ses: &Session, l: &Layout) -> Bar {
        let px = |v: f32| (v * l.s).round();
        let mut play = vec![
            Tool::StopAll,
            Tool::ArrangeRec,
            Tool::Overdub,
            Tool::Capture,
            Tool::Panic,
        ];
        let mut set = vec![Tool::Quant, Tool::In, Tool::Rec, Tool::Clock];
        let mut b = Bar::default();
        // A droite : « ... », et le retour a l'arrangement quand la Session
        // tient des pistes.
        let mut right = l.w - px(EDGE) - px(ICON);
        b.on.push((Tool::More, right, px(ICON)));
        if !ses.hushed.is_empty() {
            right -= px(ICON) + px(GAP);
            b.on.push((Tool::BackToArrange, right, px(ICON)));
        }
        let room = right - px(EDGE) - px(8.0);
        let group = |v: &[Tool], gap: f32| -> f32 {
            let w: f32 = v.iter().map(|t| px(width(*t))).sum();
            w + px(gap) * v.len().saturating_sub(1) as f32
        };
        let need = |play: &[Tool], set: &[Tool]| {
            let sep = !play.is_empty() && !set.is_empty();
            group(play, GAP) + group(set, CHIP_GAP) + if sep { px(GROUP) } else { 0.0 }
        };
        // Le plus rare s'en va d'abord.
        for (t, air) in [
            (Tool::Panic, AIR),
            (Tool::Capture, AIR),
            (Tool::Clock, 0.0),
            (Tool::Overdub, 0.0),
            (Tool::In, 0.0),
            (Tool::Rec, 0.0),
            (Tool::ArrangeRec, 0.0),
            (Tool::Quant, 0.0),
            (Tool::StopAll, 0.0),
        ] {
            if need(&play, &set) + px(air) > room {
                play.retain(|x| *x != t);
                set.retain(|x| *x != t);
                b.off.insert(0, t);
            }
        }
        let mut x = px(EDGE);
        for (v, gap) in [(&play, GAP), (&set, CHIP_GAP)] {
            if v.is_empty() {
                continue;
            }
            if x > px(EDGE) {
                b.seps.push((x + px(GROUP) * 0.5).floor());
                x += px(GROUP);
            }
            for &t in v {
                b.on.push((t, x, px(width(t))));
                x += px(width(t)) + px(gap);
            }
            x -= px(gap);
        }
        // Le tempo : seulement s'il reste vraiment de la place (CP Transport
        // le dit deja).
        if x + px(12.0 + TEMPO + AIR) <= right {
            b.tempo = Some(x + px(12.0));
        }
        b
    }

    /// Les boutons montres : (bouton, x, largeur).
    pub fn tools(&self, ses: &Session, l: &Layout) -> Vec<(Tool, f32, f32)> {
        self.bar(ses, l).on
    }

    /// Ce qui n'a pas tenu dans la barre.
    pub fn tools_off(&self, ses: &Session, th: &Theme) -> Vec<Tool> {
        let l = self.layout(th, self.size.0, self.size.1);
        self.bar(ses, &l).off
    }

    pub(crate) fn draw_toolbar(
        &self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        icons: &mut IconCache,
        th: &Theme,
        ses: &Session,
        l: &Layout,
        t: f64,
    ) {
        let tk = Tokens::of(th);
        let px = |v: f32| (v * l.s).round();
        cv.fill_rect(0.0, 0.0, l.w, l.header_y, th.bar);
        cv.fill_rect(0.0, l.header_y - 1.0, l.w, 1.0, th.seam);
        let by = px(4.0);
        let bh = l.header_y - 1.0 - 2.0 * by;
        let bar = self.bar(ses, l);
        for x in &bar.seps {
            cv.fill_rect(*x, by + px(3.0), 1.0, bh - px(6.0), tk.c.dim_line);
        }
        let small = tk.font(Role::Small);
        let blink = (t * 2.0).fract() < 0.5;
        let any_rec = ses.cols.iter().any(|c| c.run.rec.is_some());
        let any_dub = ses.cols.iter().any(|c| c.run.dub.is_some());
        for &(tool, x, bw) in &bar.on {
            let hot = self.hover == Hit::Tool(tool);
            let on = match tool {
                Tool::Clock => ses.clock == ClockMode::Follow,
                Tool::Overdub => any_dub,
                Tool::ArrangeRec => ses.arr_rec,
                Tool::BackToArrange => true,
                _ => false,
            };
            let ink = match (on, hot) {
                (_, true) => tk.c.bright,
                (true, _) => tk.c.text,
                _ => tk.c.dim,
            };
            // Un reglage : une pastille ; un geste : son icone seule.
            let label = match tool {
                Tool::Clock => Some(match ses.clock {
                    ClockMode::Free => "Free".to_string(),
                    ClockMode::Follow => "Follow".to_string(),
                }),
                Tool::Quant => Some(format!("Q {}", ses.q.label())),
                Tool::In => Some(format!("In {}", ses.in_bars)),
                Tool::Rec => Some(format!("Rec {}", ses.rec_label())),
                _ => None,
            };
            let bg = if hot {
                Some(tk.hover(tk.c.raised))
            } else if on {
                Some(tk.c.raised)
            } else {
                label.as_ref().map(|_| shift(tk.c.bg, -7))
            };
            if let Some(c) = bg {
                rrect(cv, x, by, bw, bh, tk.r.chip, c);
            }
            if let Some(s) = label {
                let c = if hot { tk.c.bright } else { tk.c.label };
                text.draw_in_t(
                    cv,
                    small.font,
                    x,
                    by,
                    bw,
                    bh,
                    &s,
                    c,
                    Align::Center,
                    small.track,
                );
                continue;
            }
            // Ecrire dans l'arrangement : le rond rouge d'un enregistrement.
            if tool == Tool::ArrangeRec {
                let c = match (on, any_rec && blink) {
                    (_, true) | (true, _) => hex(Ink::REC),
                    _ if hot => hex(Ink::REC),
                    _ => hex(Ink::REC).mix(th.bar, 0.45),
                };
                cv.fill_circle(x + bw * 0.5, by + bh * 0.5, 4.5 * l.s, c);
                continue;
            }
            let (icon, c) = match tool {
                Tool::Overdub => (Icon::CirclePlus, if on { hex(Ink::DUB) } else { ink }),
                Tool::StopAll => (Icon::Stop, ink),
                Tool::Panic => (Icon::Zap, ink),
                Tool::Capture => (Icon::Camera, ink),
                Tool::BackToArrange => (Icon::Reverse, hex(Ink::QUEUE)),
                _ => (Icon::Ellipsis, ink),
            };
            let z = px(13.0);
            let (ix, iy) = (x + ((bw - z) * 0.5).round(), by + ((bh - z) * 0.5).round());
            icons.draw(cv, icon, ix, iy, z as u16, c, false);
        }
        if let Some(x) = bar.tempo {
            let s = format!("{:.1} BPM", ses.bpm);
            let w = px(TEMPO);
            text.draw_in_t(
                cv,
                small.font,
                x,
                by,
                w,
                bh,
                &s,
                tk.c.faint,
                Align::Left,
                small.track,
            );
        }
    }
}
