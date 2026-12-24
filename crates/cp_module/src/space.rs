//! LA BARRE D'ESPACE dans nos vues, en une phrase : « Space arrete la
//! derniere chose lancee, et la relance ». Une case, une scene entiere ou le
//! transport de REAPER, c'est pareil. Dans l'editeur, la chose est ce qu'on
//! edite : la case ouverte, ou l'arrangement.
//!
//! Avant, chaque vue laissait passer la touche et REAPER lancait son
//! transport, meme l'editeur ouvert sur une case. L'arrangement garde sa
//! touche : rien ici ne la touche.
//!
//! La decision ([`decide`]) est pure ; le reste lui dit ce qui vit et fait
//! ce qu'elle rend.

use cp_editview::keys::Bind;
use cp_session::{CellState, ClockMode};
use cp_sys::module::key_event;
use cp_sys::transport::play;
use cp_sys::ui;
use cp_sys::win::WinMsg;
use cp_ui::{Mods, vk};

use crate::modkey::reaper_mods_of;
use crate::{App, msg};

/// L'action « Transport: Play/stop » de REAPER.
const PLAY_STOP: u32 = 40044;

/// D'ou vient la touche.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum At {
    /// L'editeur, ouvert sur une case de la Session (colonne, scene).
    Cell(usize, usize),
    /// L'editeur, ouvert sur un item de l'arrangement.
    Item,
    /// Une autre de nos vues (la Session, la WorkStation, un effet, le
    /// Sampler).
    Ours,
}

/// Ce que Space a retenu : la derniere chose qui a joue.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Kept {
    #[default]
    Nothing,
    Clips,
    Transport,
}

/// Ce qui vit quand la touche tombe. Les numeros rangent les lancements :
/// le plus grand est le dernier.
#[derive(Clone, Copy, Debug)]
struct Seen {
    at: At,
    /// La Session suit le transport : il porte les cases, ils ne font qu'un.
    follow: bool,
    transport: Option<u64>,
    clips: Option<u64>,
    /// Une case attend deja le transport.
    waits: bool,
    kept: Kept,
    /// La case choisie a un clip, et on la voit.
    chosen: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Clips {
    /// Rien aux cases.
    Leave,
    /// Lance ou arrete la case editee.
    Edited,
    /// Arrete la derniere chose lancee.
    Stop,
    /// Relance ce qui est retenu.
    Again,
    /// Lance la case choisie.
    Chosen,
}

/// Ce que Space fait : aux cases, et au transport (il bascule ou non).
type Do = (Clips, bool);

fn decide(s: &Seen) -> Do {
    let still = s.transport.is_none();
    let start = match s.kept {
        Kept::Clips => Clips::Again,
        Kept::Nothing if s.chosen => Clips::Chosen,
        _ => Clips::Leave,
    };
    match s.at {
        At::Item => (Clips::Leave, true),
        // En Follow, une case ne part qu'avec le transport ; elle l'attend
        // deja : il ne manque que lui.
        At::Cell(..) if s.follow && still => {
            (if s.waits { Clips::Leave } else { Clips::Edited }, true)
        }
        At::Cell(..) => (Clips::Edited, false),
        At::Ours if s.follow => match (still, s.waits) {
            (true, false) => (start, true),
            _ => (Clips::Leave, true),
        },
        At::Ours => match (s.clips, s.transport) {
            (Some(c), t) if t.is_none_or(|t| c > t) => (Clips::Stop, false),
            (_, Some(_)) => (Clips::Leave, true),
            _ => (start, start == Clips::Leave),
        },
    }
}

/// Ce que l'App garde pour Space.
#[derive(Default)]
pub(crate) struct Space {
    /// Le transport joue : le rang de son depart parmi les lancements.
    run: Option<u64>,
    kept: Kept,
    /// Le message en cours est la repetition d'une touche (tenue) : elle ne
    /// bascule rien.
    held: bool,
}

impl Space {
    /// Chaque message, avant qu'une vue ne le prenne.
    pub(crate) fn see(&mut self, m: &WinMsg) {
        self.held =
            key_event(m).is_some_and(|k| k.message == msg::KEYDOWN && k.lp & (1 << 30) != 0);
    }
}

impl App {
    /// Une touche qu'une de nos vues a laissee passer (`r` : sa reponse au
    /// chargeur, 0 = pour REAPER) : Space, et Ctrl+Space si sa configuration
    /// n'en fait rien.
    pub(crate) fn space_key(&mut self, m: &WinMsg, r: isize) -> isize {
        let Some(k) = key_event(m).filter(|_| r == 0) else {
            return r;
        };
        if k.message != msg::KEYDOWN || k.wp as u32 != vk::SPACE {
            return r;
        }
        let md = reaper_mods_of(m);
        let ctrl = Mods {
            ctrl: true,
            ..Mods::default()
        };
        if md != Mods::default() && md != ctrl {
            return r;
        }
        // Ce que SA configuration fait de la touche dans la fenetre
        // principale : autre chose que Play/stop reste a REAPER.
        let bound = self.main_bind(vk::SPACE, md);
        let ours = matches!(
            (&bound, md == ctrl),
            (None, _) | (Some(Bind::Cmd(PLAY_STOP)), false)
        );
        if !ours {
            return r;
        }
        if md == ctrl {
            if !self.space.held {
                self.space_transport();
            }
        } else {
            self.space(At::Ours);
        }
        1
    }

    fn space_playing(&self) -> bool {
        let ps = self.r.play_state();
        ps & (play::PLAYING | play::RECORDING) != 0 && ps & play::PAUSED == 0
    }

    /// Bascule le transport de REAPER ; s'il part, c'est la derniere chose
    /// lancee.
    fn space_transport(&mut self) {
        let was = self.space_playing();
        self.r.main_on_command(PLAY_STOP as i32);
        self.space.run = (!was).then(|| self.ses.ses.stamp());
    }

    /// A chaque battement : le transport parti entre-temps prend son rang,
    /// et ce qui vit en dernier est retenu.
    pub(crate) fn space_tick(&mut self) {
        let on = self.space_playing();
        let top = self.ses.ses.gestures();
        self.space.run = match self.space.run {
            _ if !on => None,
            // (Un autre projet recommence a compter.)
            Some(n) if n <= top => Some(n),
            _ => Some(self.ses.ses.stamp()),
        };
        let follow = self.ses.ses.clock == ClockMode::Follow;
        let clips = self.ses.ses.last_alive();
        self.space.kept = match (clips, self.space.run) {
            (_, Some(_)) if follow && self.ses.ses.has_kept() => Kept::Clips,
            (Some(c), t) if !follow && t.is_none_or(|t| c > t) => Kept::Clips,
            (_, Some(_)) => Kept::Transport,
            _ => self.space.kept,
        };
    }

    /// Space, tombee dans une de nos vues.
    pub(crate) fn space(&mut self, at: At) {
        if self.space.held {
            return;
        }
        // Fenetre fermee, la Session ne bat plus : son projet, ses pistes et
        // son horloge se relisent avant de lancer quoi que ce soit.
        let shown = self.ses_shown();
        self.ses_catch_up();
        self.space_tick();
        let s = &self.ses.ses;
        let seen = Seen {
            at,
            follow: s.clock == ClockMode::Follow,
            transport: self.space.run,
            clips: s.last_alive(),
            waits: match at {
                At::Cell(c, r) => {
                    s.waits_transport()
                        && matches!(s.state(c, r), CellState::Waiting | CellState::RecQueued)
                }
                _ => s.waits_transport(),
            },
            kept: match self.space.kept {
                Kept::Clips if !s.has_kept() => Kept::Nothing,
                k => k,
            },
            chosen: shown && s.clip(s.sel.0, s.sel.1).is_some_and(|c| !c.is_empty()),
        };
        let (clips, transport) = decide(&seen);
        self.host.info(&format!(
            "Space : {seen:?} -> {clips:?}, transport {transport}"
        ));
        self.ses_with(|s, e| match (clips, at) {
            (Clips::Edited, At::Cell(c, r)) => s.toggle_cell(e, c, r),
            (Clips::Stop, _) => s.stop_last(e),
            (Clips::Again, _) => s.relaunch(e),
            (Clips::Chosen, _) => {
                let (c, r) = s.sel;
                s.click(e, c, r);
            }
            _ => {}
        });
        if transport {
            self.space_transport();
        }
        self.ses_touched();
    }

    fn ses_shown(&self) -> bool {
        self.ses_hwnd().is_some_and(ui::is_shown)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const C: At = At::Cell(0, 0);
    const F: Seen = Seen {
        at: At::Ours,
        follow: false,
        transport: None,
        clips: None,
        waits: false,
        kept: Kept::Nothing,
        chosen: false,
    };
    const T: (Clips, bool) = (Clips::Leave, true);

    /// Toute la regle, une ligne par cas.
    #[test]
    fn space_en_table() {
        use Clips::*;
        let table: &[(&str, Seen, Do)] = &[
            // L'editeur.
            ("un item : le transport", Seen { at: At::Item, ..F }, T),
            (
                "un item, des cases jouent : le transport quand meme",
                Seen {
                    at: At::Item,
                    clips: Some(3),
                    ..F
                },
                T,
            ),
            ("une case : elle", Seen { at: C, ..F }, (Edited, false)),
            (
                "une case, tout joue : elle seule",
                Seen {
                    at: C,
                    clips: Some(9),
                    transport: Some(10),
                    kept: Kept::Transport,
                    ..F
                },
                (Edited, false),
            ),
            (
                "une case, Follow a l'arret : elle, avec le transport",
                Seen {
                    at: C,
                    follow: true,
                    ..F
                },
                (Edited, true),
            ),
            (
                "une case qui attend deja le transport : il part",
                Seen {
                    at: C,
                    follow: true,
                    waits: true,
                    ..F
                },
                T,
            ),
            (
                "une case, Follow, le transport joue : elle seule",
                Seen {
                    at: C,
                    follow: true,
                    transport: Some(1),
                    clips: Some(2),
                    ..F
                },
                (Edited, false),
            ),
            // Quelque chose joue : la derniere chose lancee s'arrete.
            (
                "une case joue",
                Seen {
                    clips: Some(4),
                    ..F
                },
                (Stop, false),
            ),
            (
                "le transport joue",
                Seen {
                    transport: Some(4),
                    ..F
                },
                T,
            ),
            (
                "les deux, la case en dernier",
                Seen {
                    clips: Some(5),
                    transport: Some(4),
                    ..F
                },
                (Stop, false),
            ),
            (
                "les deux, le transport en dernier",
                Seen {
                    clips: Some(3),
                    transport: Some(4),
                    ..F
                },
                T,
            ),
            (
                "ce qui joue passe avant ce qui est retenu ou choisi",
                Seen {
                    clips: Some(3),
                    kept: Kept::Transport,
                    chosen: true,
                    ..F
                },
                (Stop, false),
            ),
            // Rien ne joue : la derniere chose revient.
            (
                "des cases retenues",
                Seen {
                    kept: Kept::Clips,
                    ..F
                },
                (Again, false),
            ),
            (
                "retenues avant la case choisie",
                Seen {
                    kept: Kept::Clips,
                    chosen: true,
                    ..F
                },
                (Again, false),
            ),
            (
                "le transport retenu, meme avec une case choisie",
                Seen {
                    kept: Kept::Transport,
                    chosen: true,
                    ..F
                },
                T,
            ),
            // Rien de retenu.
            (
                "la case choisie",
                Seen { chosen: true, ..F },
                (Chosen, false),
            ),
            ("rien du tout : le transport", F, T),
            // Follow : les cases et le transport ne font qu'un.
            (
                "Follow, tout joue : le transport arrete tout",
                Seen {
                    follow: true,
                    transport: Some(1),
                    clips: Some(2),
                    ..F
                },
                T,
            ),
            (
                "Follow, a l'arret : les cases reviennent avec lui",
                Seen {
                    follow: true,
                    kept: Kept::Clips,
                    ..F
                },
                (Again, true),
            ),
            (
                "Follow, une case attend : il part, rien d'autre",
                Seen {
                    follow: true,
                    waits: true,
                    clips: Some(2),
                    kept: Kept::Clips,
                    ..F
                },
                T,
            ),
            (
                "Follow, il jouait seul : il repart seul",
                Seen {
                    follow: true,
                    kept: Kept::Transport,
                    chosen: true,
                    ..F
                },
                T,
            ),
            (
                "Follow, rien de retenu : la case choisie, avec lui",
                Seen {
                    follow: true,
                    chosen: true,
                    ..F
                },
                (Chosen, true),
            ),
        ];
        for (name, seen, want) in table {
            assert_eq!(decide(seen), *want, "{name}");
        }
    }

    /// Ce qu'on arrete revient au Space d'apres : la phrase tient.
    #[test]
    fn deux_fois_space_rend_ce_qui_jouait() {
        for follow in [false, true] {
            for kept in [Kept::Clips, Kept::Transport] {
                let on = Seen {
                    follow,
                    transport: (follow || kept == Kept::Transport).then_some(1),
                    clips: (kept == Kept::Clips).then_some(2),
                    ..F
                };
                let (c, t) = decide(&on);
                assert!(t || c == Clips::Stop, "{on:?} : rien ne s'arrete");
                let (c, t) = decide(&Seen { follow, kept, ..F });
                assert_eq!(c == Clips::Again, kept == Kept::Clips);
                assert_eq!(t, follow || kept == Kept::Transport);
            }
        }
    }
}
