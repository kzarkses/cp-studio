//! La barre du haut. Trois groupes : jouer a gauche, les reglages au milieu,
//! le reste a droite (« ... »). Ses mesures et ses cases sont celles de la
//! WorkStation ([`cp_ui::topbar`]) : cote a cote, c'est la meme barre.
//!
//! La Session vit surtout ancree sur le cote, large de 400 pixels : ce qui ne
//! tient pas s'en va dans « ... », le plus rare d'abord, et rien ne se
//! chevauche. Les gestes rares ne se montrent que si la barre respire encore ;
//! le titre, que s'il tient apres eux.

use cp_gfx::text::{Align, TextCache};
use cp_gfx::{Canvas, hex};
use cp_session::{ClockMode, Session};
use cp_ui::paint::rrect;
use cp_ui::pop::R;
use cp_ui::topbar::{self, Cell, TopBar};
use cp_ui::{Icon, IconCache, Theme, Tokens};

use crate::draw::Ink;
use crate::{Hit, Layout, Tool, View};

const ICON: f32 = topbar::CELL;
const TITLE: &str = "Session";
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
    /// Le titre a sa place.
    pub title: bool,
    tempo: Option<f32>,
}

fn width(t: Tool) -> f32 {
    match t {
        Tool::Quant => 60.0,
        Tool::In => 40.0,
        Tool::Rec => 56.0,
        Tool::Clock => 48.0,
        _ => ICON,
    }
}

impl View {
    pub fn bar(&self, ses: &Session, l: &Layout) -> Bar {
        let px = |v: f32| (v * l.s).round();
        let m = TopBar::at(l.s);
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
        let mut right = l.w - m.edge - m.cell;
        b.on.push((Tool::More, right, m.cell));
        let back = m.cell + m.step;
        if !ses.hushed.is_empty() {
            right -= back;
            b.on.push((Tool::BackToArrange, right, m.cell));
        }
        let room = right - m.edge - m.gap;
        let group = |v: &[Tool]| -> f32 {
            let w: f32 = v.iter().map(|t| px(width(*t))).sum();
            w + m.step * v.len().saturating_sub(1) as f32
        };
        let need = |play: &[Tool], set: &[Tool]| {
            let sep = !play.is_empty() && !set.is_empty();
            group(play) + group(set) + if sep { m.wide } else { 0.0 }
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
        // Le titre, avec ce qui reste quand tous les outils courants sont la.
        // La place du retour a l'arrangement est
        // gardee : son bouton ne fait pas sauter la barre en arrivant.
        let free = room - need(&play, &set) - if ses.hushed.is_empty() { back } else { 0.0 };
        let rare = |t: &Tool| matches!(t, Tool::Panic | Tool::Capture);
        b.title = b.off.iter().all(rare) && m.title_w(TITLE) <= free;
        let mut x = m.edge + if b.title { m.title_w(TITLE) } else { 0.0 };
        let mut first = true;
        for v in [&play, &set] {
            if v.is_empty() {
                continue;
            }
            if !std::mem::take(&mut first) {
                x += m.wide;
            }
            for &t in v {
                b.on.push((t, x, px(width(t))));
                x += px(width(t)) + m.step;
            }
            x -= m.step;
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
        let m = TopBar::at(l.s);
        topbar::ground(cv, &tk, R::new(0.0, 0.0, l.w, l.header_y));
        let (by, bh) = (m.y(0), m.cell);
        let bar = self.bar(ses, l);
        if bar.title {
            let r = R::new(m.edge, by, m.title_w(TITLE), bh);
            topbar::title(cv, text, &tk, r, TITLE);
        }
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
            // Un geste, une valeur : une case ; « ... » : son icone seule. La
            // premiere allumee se pose un cran plus haut.
            let kind = match tool {
                Tool::More => Cell::Plain,
                _ => Cell::Group,
            };
            let r = R::new(x, by, bw, bh);
            let mut ink = topbar::cell(cv, &tk, r, kind, hot);
            if on && !hot {
                rrect(cv, x, by, bw, bh, tk.r.ctl, tk.c.raised);
                ink = tk.c.bright;
            }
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
            if let Some(s) = label {
                topbar::label(cv, text, &tk, r, &s, ink, Align::Center);
                continue;
            }
            // Ecrire dans l'arrangement : le rond rouge d'un enregistrement.
            if tool == Tool::ArrangeRec {
                let c = match (on, any_rec && blink) {
                    (_, true) | (true, _) => hex(Ink::REC),
                    _ if hot => hex(Ink::REC),
                    _ => hex(Ink::REC).mix(tk.c.panel, 0.35),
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
            topbar::icon(cv, icons, &tk, r, icon, c);
        }
        if let Some(x) = bar.tempo {
            let s = format!("{:.1} BPM", ses.bpm);
            let r = R::new(x, by, (TEMPO * l.s).round(), bh);
            topbar::label(cv, text, &tk, r, &s, tk.c.faint, Align::Left);
        }
    }
}
