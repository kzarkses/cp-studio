//! Les popovers et les infobulles de toutes nos vues, surveilles d'un seul
//! endroit, a chaque battement.
//!
//! Un popover ne recoit que les evenements de SA fenetre : un clic dans une
//! autre vue de CP Studio ou dans REAPER ne lui arrivait jamais, et un menu
//! restait ouvert (Cedric, 2026-12-19 : « si je clique ailleurs, ça ne
//! retire pas le context menu »). Ici :
//! - un clic hors de la fenetre qui tient le popover le ferme, par un clic
//!   « dehors » donne a sa vue (le chemin normal : la vue fait son menage) ;
//! - un menu dont la souris s'est eloignee de [`FAR`] pixels pendant
//!   [`FAR_S`] secondes se ferme de meme ;
//! - le sous-menu qui attend son delai s'ouvre ([`cp_ui::pop::Pop::tick`]) ;
//! - les infobulles se cachent sur un clic ou quand la souris quitte leur
//!   vue ([`crate::tip::police`]).

use std::collections::BTreeMap;
use std::time::Instant;

use cp_sys::ui;
use cp_sys::win::Hwnd;
use cp_ui::{Button, Ev, Mods};

use crate::App;

/// La distance (pixels de la vue) au-dela de laquelle un menu se ferme.
const FAR: f32 = 160.0;
/// Le temps que la souris doit y rester.
const FAR_S: f64 = 0.35;

/// Les vues qui tiennent un popover.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum V {
    Ses,
    Fxc,
    Fxb,
    Smp,
    Hmy,
    Scp,
    Ed,
    Gt,
    Br,
    /// La fenetre d'un effet, par son rang.
    Fx(usize),
}

const ALL: [V; 9] = [
    V::Ses,
    V::Fxc,
    V::Fxb,
    V::Smp,
    V::Hmy,
    V::Scp,
    V::Ed,
    V::Gt,
    V::Br,
];

#[derive(Default)]
pub(crate) struct PopWatch {
    /// Un bouton de la souris etait tenu au battement d'avant.
    down: bool,
    /// Par fenetre : depuis quand la souris est loin de son menu.
    far: BTreeMap<isize, Instant>,
}

/// Un clic bien hors de toute vue : le popover qui le recoit se ferme.
fn outside() -> Ev {
    Ev::Down {
        x: -100_000.0,
        y: -100_000.0,
        b: Button::Left,
        dbl: false,
        mods: Mods::default(),
    }
}

/// La distance d'un point a un rectangle (0 dedans).
fn dist(r: cp_ui::pop::R, x: f32, y: f32) -> f32 {
    let dx = (r.x - x).max(x - r.right()).max(0.0);
    let dy = (r.y - y).max(y - r.bottom()).max(0.0);
    (dx * dx + dy * dy).sqrt()
}

impl App {
    /// La fenetre et le popover ouvert d'une vue.
    fn pw_pop(&mut self, v: V) -> Option<(Hwnd, &mut cp_ui::pop::Pop)> {
        match v {
            V::Ses => Some((self.ses.win.as_ref()?.hwnd, self.ses.view.pop.as_mut()?)),
            V::Fxc => Some((self.fxc.win.as_ref()?.hwnd, self.fxc.view.pop.as_mut()?)),
            V::Fxb => Some((self.fxb.win.as_ref()?.hwnd, self.fxb.view.pop.as_mut()?)),
            V::Smp => Some((self.smp.win.as_ref()?.hwnd, self.smp.view.pop.as_mut()?)),
            V::Hmy => Some((self.hmy.win.as_ref()?.hwnd, self.hmy.view.pop.as_mut()?)),
            V::Scp => Some((self.scp.front_hwnd()?, self.scp.view.pop.as_mut()?)),
            V::Ed => Some((self.ed.win.as_ref()?.hwnd, self.ed.ph.pop.as_mut()?)),
            V::Gt => Some((self.gt.win.as_ref()?.hwnd, self.gt.ph.pop.as_mut()?)),
            V::Br => Some((self.view.as_ref()?.hwnd, self.bph.pop.as_mut()?)),
            V::Fx(i) => {
                let w = self.fxw.list.get_mut(i)?;
                Some((w.hwnd, w.view.pop.as_mut()?))
            }
        }
    }

    /// Un evenement par la porte d'entree normale de la vue.
    fn pw_feed(&mut self, v: V, ev: Ev) {
        match v {
            V::Ses => self.ses_feed(ev),
            V::Fxc => self.fxc_feed(ev),
            V::Fxb => self.fxb_feed(ev),
            V::Smp => self.smp_feed(ev),
            V::Hmy => self.hmy_feed(ev),
            V::Scp => self.scp_feed(ev),
            V::Ed => self.ed_feed(ev),
            V::Gt => self.gtab_feed(ev),
            V::Br => self.feed(ev),
            V::Fx(i) => self.fxw_feed(i, ev),
        }
    }

    /// A redessiner (un sous-menu vient de s'ouvrir).
    fn pw_redraw(&mut self, v: V) {
        match v {
            V::Ses => {
                self.ses.view.mark();
                self.ses_kick();
            }
            V::Fxc => {
                self.fxc.view.mark();
                self.fxc_kick();
            }
            V::Fxb => {
                self.fxb.view.mark();
                self.fxb_kick();
            }
            V::Smp => {
                self.smp.view.mark();
                self.smp_kick();
            }
            V::Hmy => {
                self.hmy.view.mark();
                self.hmy_kick();
            }
            V::Scp => {
                self.scp.view.mark();
                self.scp_kick();
            }
            V::Ed => {
                self.ed.ed.mark();
                self.ed_kick();
            }
            V::Gt => {
                self.gt.arr.mark();
                self.gtab_kick();
            }
            V::Br => {
                self.browser.mark();
                self.want_frames();
            }
            V::Fx(i) => {
                self.fxw.list[i].view.mark();
                self.fxw_kick(i);
            }
        }
    }

    /// A chaque battement.
    pub(crate) fn pop_watch(&mut self) {
        let held = ui::mouse_held();
        let pressed = ui::mouse_pressed();
        let click = (held && !self.pw.down) || (pressed && !held);
        self.pw.down = held;
        let (cx, cy) = ui::cursor_pos();
        let under = ui::window_at(cx, cy);
        crate::tip::police(click, under);
        let was = std::mem::take(&mut self.pw.far);
        let fx = (0..self.fxw.list.len()).map(V::Fx);
        for v in ALL.into_iter().chain(fx) {
            let Some((h, pop)) = self.pw_pop(v) else {
                continue;
            };
            let opened = pop.tick();
            // Un clic dans une autre fenetre (une autre vue, REAPER).
            let mut close = click && !ui::is_within(h, under);
            // Un menu que la souris a quitte de loin, assez longtemps (pas
            // pendant un bouton tenu : un glisser peut sortir du menu).
            let far = pop.is_menu()
                && !held
                && pop.bounds().is_some_and(|b| {
                    let (ox, oy) = ui::client_to_screen(h, 0, 0);
                    dist(b, (cx - ox) as f32, (cy - oy) as f32) > FAR
                });
            if far {
                let since = was.get(&h.0).copied().unwrap_or_else(Instant::now);
                close |= since.elapsed().as_secs_f64() >= FAR_S;
                if !close {
                    self.pw.far.insert(h.0, since);
                }
            }
            if close {
                self.pw_feed(v, outside());
            } else if opened {
                self.pw_redraw(v);
            }
        }
        // Le menu du transport, pose sur l'ecran (il ferme seul sur un clic
        // dehors : il tient la souris) : son sous-menu qui attend.
        if self.tp.sp.ph.pop.as_mut().is_some_and(|p| p.tick()) {
            self.transport_pop_render();
        }
    }
}
