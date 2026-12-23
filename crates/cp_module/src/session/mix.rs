//! La tranche de mixage de la Session, ses gestes dans REAPER : les effets
//! (ouvrir, contourner, retirer, deplacer, copier), les envois (le panneau,
//! le menu), le sidechain porte sur un effet, le solo et le fader.
//!
//! Une rangee d'effet de la tranche n'est pas sa place dans la chaine : les
//! effets du systeme (en tete d'une piste de la WorkStation : le clavier, le
//! sequenceur, CP Source...) ne se montrent pas. Tout passe donc par
//! [`App::ses_real_fx`] (c'etait le defaut du 21 decembre : un clic sur la
//! premiere rangee ouvrait l'effet 0, un effet cache).

use cp_sessionview::route::{self, SendState};
use cp_sessionview::{Hit, Part, SoloHow, db_of, vol_of};
use cp_sys::fxc::Tk;
use cp_sys::ui::MenuItem;
use cp_ui::pop::{Out, Pop};

use super::{POP_SEND, item};
use crate::App;

/// REAPER : « Track: View routing and I/O for current/last touched track ».
const ROUTING_WINDOW: i32 = 40293;

impl App {
    /// La piste d'une colonne (une colonne tenue n'en a pas).
    pub(super) fn ses_tk(&self, col: usize) -> Option<Tk> {
        self.ses_guid(col).and_then(|g| self.r.xc_track(&g))
    }

    /// La vraie place, dans la chaine, de l'effet montre `shown`.
    pub(super) fn ses_real_fx(&self, col: usize, shown: usize) -> Option<usize> {
        self.ses
            .strip_fx
            .get(col)
            .and_then(|m| m.get(shown))
            .copied()
    }

    /// La place d'arrivee dans la chaine de la colonne (`n` effets) : avant
    /// l'effet montre `at`, ou juste apres le dernier montre (aucun : a la
    /// fin). Les effets du systeme ne bougent pas.
    fn ses_real_slot(&self, col: usize, at: Option<usize>, n: usize) -> usize {
        let map = self.ses.strip_fx.get(col);
        match at {
            Some(k) => map.and_then(|m| m.get(k)).copied().unwrap_or(n),
            None => map.and_then(|m| m.last()).map_or(n, |&k| k + 1),
        }
    }

    /// Un clic sur un effet : sa fenetre flottante s'ouvre, ou se ferme si
    /// elle l'etait (la console de REAPER).
    pub(super) fn ses_fx_open(&mut self, col: usize, fx: usize) {
        let r = self.r;
        if let (Some(t), Some(k)) = (self.ses_tk(col), self.ses_real_fx(col, fx)) {
            let open = r.xc_fx_floating(t, k);
            r.xc_fx_float(t, k, !open);
        }
    }

    /// Ctrl+clic : contourner l'effet, ou le rallumer.
    pub(super) fn ses_fx_bypass(&mut self, col: usize, fx: usize) {
        let r = self.r;
        if let (Some(t), Some(k)) = (self.ses_tk(col), self.ses_real_fx(col, fx)) {
            let on = r.xc_fx_enabled(t, k);
            r.xc_undo(
                if on {
                    "CP Session: bypass FX"
                } else {
                    "CP Session: enable FX"
                },
                || crate::fxc_soft::switch(&r, t, &[(k, !on)]),
            );
            self.ses_strips(true);
        }
    }

    /// Alt+clic : retirer l'effet (un pas d'annulation).
    pub(super) fn ses_fx_remove(&mut self, col: usize, fx: usize) {
        let r = self.r;
        if let (Some(t), Some(k)) = (self.ses_tk(col), self.ses_real_fx(col, fx)) {
            r.xc_undo("CP Session: remove FX", || {
                crate::fxc_soft::delete(&r, t, k)
            });
            self.ses_strips(true);
        }
    }

    /// Un effet porte : deplace (ou copie) avant l'effet montre `at` de la
    /// colonne `to`, dans sa chaine ou dans une autre.
    pub(super) fn ses_fx_move(
        &mut self,
        from: (usize, usize),
        to: (usize, Option<usize>),
        copy: bool,
    ) {
        let r = self.r;
        let (Some(a), Some(b), Some(k)) = (
            self.ses_tk(from.0),
            self.ses_tk(to.0),
            self.ses_real_fx(from.0, from.1),
        ) else {
            return;
        };
        let slot = self.ses_real_slot(to.0, to.1, r.xc_fx_count(b));
        r.xc_undo(
            if copy {
                "CP Session: copy FX"
            } else {
                "CP Session: move FX"
            },
            || r.xc_fx_copy_to(a, k, b, slot, !copy),
        );
        self.ses_strips(true);
    }

    // -----------------------------------------------------------------------
    // Les envois
    // -----------------------------------------------------------------------

    /// L'envoi `k` de la colonne, lu dans REAPER.
    fn ses_send_state(&self, col: usize, k: usize) -> Option<SendState> {
        let r = self.r;
        let t = self.ses_tk(col)?;
        let sd = r.xc_sends(t).into_iter().nth(k)?;
        let get = |key: &std::ffi::CStr| r.xc_send_get(t, k, key);
        Some(SendState {
            dest: r.xc_track_name(sd.dest).0,
            vol: sd.vol,
            pan: get(c"D_PAN"),
            mute: sd.mute,
            phase: get(c"B_PHASE") != 0.0,
            mono: get(c"B_MONO") != 0.0,
            midi_flags: get(c"I_MIDIFLAGS") as i32,
            mode: get(c"I_SENDMODE") as i32,
            src: get(c"I_SRCCHAN") as i32,
            dst: get(c"I_DSTCHAN") as i32,
            src_n: r.xc_track_value(t, "I_NCHAN") as i32,
            dst_n: r.xc_track_value(sd.dest, "I_NCHAN") as i32,
        })
    }

    /// Un clic sur un envoi : son panneau (le notre, pas la fenetre de
    /// routage de REAPER : elle montre toute la piste et ne s'ouvre pas sur
    /// un envoi ; elle reste au menu de l'envoi).
    pub(super) fn ses_send_open(&mut self, col: usize, k: usize, x: f32, y: f32) {
        let Some(st) = self.ses_send_state(col, k) else {
            return;
        };
        self.ses.send_pop = Some((col, k));
        self.ses.view.open_pop(Pop::panel(
            POP_SEND,
            route::send_panel(&st),
            x + 12.0,
            y + 12.0,
        ));
        self.ses.view.pop_from = Some(Hit::Strip(col, Part::Send(k)));
        self.ses_kick();
    }

    /// Un geste du panneau d'un envoi : il s'applique tout de suite, le
    /// panneau se relit.
    pub(super) fn ses_send_out(&mut self, out: Out) {
        let Some((col, k)) = self.ses.send_pop else {
            return;
        };
        if out == Out::Closed {
            self.ses.send_pop = None;
            return;
        }
        let r = self.r;
        let (Some(t), Some(st)) = (self.ses_tk(col), self.ses_send_state(col, k)) else {
            return;
        };
        let e = route::send_edit(&st, &out);
        if e.set.is_empty() {
            return;
        }
        let apply = || {
            for (key, v) in &e.set {
                r.xc_send_set(t, k, key, *v);
            }
            if let (Some(n), Some(d)) = (e.dest_nchan, r.xc_sends(t).get(k).map(|s| s.dest)) {
                r.xc_set_track_value(d, "I_NCHAN", n as f64);
            }
        };
        if e.done {
            r.xc_undo("CP Session: send", apply);
        } else {
            apply();
        }
        self.ses_strips(false);
        if let Some(st) = self.ses_send_state(col, k) {
            if let Some(p) = self.ses.view.pop.as_mut() {
                p.set_panel(route::send_panel(&st));
            }
        }
        self.ses.view.mark();
    }

    /// Le menu d'un envoi (clic droit).
    pub(super) fn ses_send_menu(&mut self, col: usize, k: usize, x: f32, y: f32) {
        let r = self.r;
        let Some(st) = self.ses_send_state(col, k) else {
            return;
        };
        let items: [Option<MenuItem<'_>>; 6] = [
            Some(item(1, "Settings…", false, true)),
            Some(item(2, "Mute", st.mute, true)),
            Some(item(3, "0 dB", false, true)),
            Some(item(4, "Remove", false, true)),
            None,
            Some(item(5, "REAPER routing window…", false, true)),
        ];
        let Some(t) = self.ses_tk(col) else { return };
        match self.ses_menu(x, y, &items) {
            1 => self.ses_send_open(col, k, x, y),
            2 => {
                r.xc_undo("CP Session: send mute", || {
                    r.xc_send_set(t, k, c"B_MUTE", if st.mute { 0.0 } else { 1.0 })
                });
            }
            3 => {
                r.xc_undo("CP Session: send volume", || {
                    r.xc_send_set(t, k, c"D_VOL", 1.0)
                });
            }
            4 => {
                r.xc_undo("CP Session: remove send", || r.xc_send_remove(t, k));
            }
            5 => {
                if let Some(g) = self.ses_guid(col) {
                    r.select_only_track(&g);
                    r.main_on_command(ROUTING_WINDOW);
                }
            }
            _ => {}
        }
        self.ses_strips(false);
    }

    /// La sortie de `col` lachee sur l'effet montre `fx` de `dest` : un
    /// envoi 1/2 -> 3/4 sans MIDI, la piste d'arrivee a 4 canaux, les
    /// entrees 3/4 de l'effet sur ces canaux s'il en a (un pas d'annulation).
    pub(super) fn ses_sidechain(&mut self, col: usize, dest: usize, fx: usize) {
        let r = self.r;
        let (Some(a), Some(b), Some(k)) = (
            self.ses_tk(col),
            self.ses_tk(dest),
            self.ses_real_fx(dest, fx),
        ) else {
            return;
        };
        let name = self
            .ses
            .strips
            .get(dest)
            .and_then(|s| s.fx.get(fx))
            .map_or_else(|| r.xc_fx_name(b, k), |f| f.0.clone());
        let plan = route::sidechain(
            r.xc_track_value(b, "I_NCHAN") as i32,
            r.xc_fx_io(b, k).map(|io| io.0),
        );
        let made = r.xc_undo("CP Session: sidechain", || {
            let i = r.xc_send_add(a, b)?;
            r.xc_send_set(a, i, c"I_SRCCHAN", plan.src_chan as f64);
            r.xc_send_set(a, i, c"I_DSTCHAN", plan.dst_chan as f64);
            r.xc_send_set(a, i, c"I_MIDIFLAGS", plan.midi_flags as f64);
            if let Some(n) = plan.nchan {
                r.xc_set_track_value(b, "I_NCHAN", n as f64);
            }
            for &(pin, mask) in &plan.pins {
                r.xc_fx_set_pin(b, k, false, pin, mask);
            }
            Some(i)
        });
        let to = self
            .ses
            .ses
            .cols
            .get(dest)
            .map_or(String::new(), |c| c.track.name.clone());
        self.ses_say(match (made, plan.hears()) {
            (None, _) => "No send".to_string(),
            (Some(_), true) => format!("Sidechain \u{2192} {name} ({to} 3/4)"),
            (Some(_), false) => {
                format!("Send \u{2192} {to} 3/4 · {name} has no sidechain input")
            }
        });
        self.ses_strips(true);
    }

    /// Solo, comme le bouton de REAPER : en place par defaut (son reglage
    /// « soloip »), Alt sans tenir compte du routage, Ctrl toutes les
    /// pistes, Ctrl+Alt exclusif.
    pub(super) fn ses_solo(&mut self, col: usize, how: SoloHow) {
        let r = self.r;
        let Some(g) = self.ses_guid(col) else { return };
        let solo = r.track_value(&g, "I_SOLO").unwrap_or(0.0) != 0.0;
        let in_place = r.config_int("soloip").is_none_or(|v| v != 0);
        let on = if how == SoloHow::IgnoreRouting || !in_place {
            1.0
        } else {
            2.0
        };
        match how {
            SoloHow::Toggle | SoloHow::IgnoreRouting => {
                r.set_track_value(&g, "I_SOLO", if solo { 0.0 } else { on });
            }
            SoloHow::All => r.set_all_tracks_value("I_SOLO", if solo { 0.0 } else { on }),
            SoloHow::Exclusive => {
                r.set_all_tracks_value("I_SOLO", 0.0);
                r.set_track_value(&g, "I_SOLO", on);
            }
        }
        r.undo_point("CP Session: solo");
        self.ses_strips(false);
    }

    /// Le menu du fader (clic droit) : 0 dB, le silence, une valeur saisie.
    pub(super) fn ses_fader_menu(&mut self, col: usize, x: f32, y: f32) {
        let r = self.r;
        let Some(g) = self.ses_guid(col) else { return };
        let vol = r.track_value(&g, "D_VOL").unwrap_or(1.0);
        let items: [Option<MenuItem<'_>>; 4] = [
            Some(item(1, "0 dB", false, true)),
            Some(item(2, "-6 dB", false, true)),
            Some(item(3, "Silence (-inf)", false, true)),
            Some(item(4, "Type a value…", false, true)),
        ];
        let v = match self.ses_menu(x, y, &items) {
            1 => Some(1.0),
            2 => Some(vol_of(-6.0)),
            3 => Some(0.0),
            4 => {
                let cur = format!("{:.1}", db_of(vol).max(-150.0));
                self.ses_ask("Volume (dB)", &cur).and_then(|t| {
                    let t = t.trim().trim_end_matches("dB").trim().replace(',', ".");
                    if t.eq_ignore_ascii_case("-inf") {
                        return Some(0.0);
                    }
                    t.parse::<f64>().ok().map(|d| vol_of(d.clamp(-150.0, 12.0)))
                })
            }
            _ => None,
        };
        if let Some(v) = v {
            r.set_track_value(&g, "D_VOL", v);
            r.undo_point("CP Session: volume");
            self.ses_strips(false);
        }
    }
}
