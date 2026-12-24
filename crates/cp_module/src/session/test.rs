//! L'auto-test (la phase Session de `reaper-test`) : un clic sur un effet
//! ouvre SA fenetre, un bouton s'y tourne a la souris en un seul pas ; le
//! master et les couleurs, relus dans REAPER.

use cp_fxc::model::pkey;
use cp_fxcview::Ctl;
use cp_session::{CellState, Quant, color_id, color_rgb};
use cp_sessionview::{Act, Paint};
use cp_sys::fxb::MASTER;
use cp_sys::win;
use cp_ui::{Button, Ev, Mods};

use crate::App;
use crate::color::swatch_of;

/// L'annulation de REAPER.
const UNDO: i32 = 40029;

impl App {
    /// `what` : « a|b|c <source> <piste> <autre> » (les pistes de l'essai du
    /// sidechain : la deuxieme porte un Compressor, la derniere ReaComp).
    pub(super) fn ses_win_selftest(&mut self, what: &str) -> String {
        let r = self.r;
        let w: Vec<&str> = what.split_whitespace().collect();
        let [step, _, bass, pad] = w[..] else {
            return "win args=0".into();
        };
        self.ses_refresh_tracks();
        self.ses_strips(true);
        let (Some(cb), Some(cp)) = (self.ses.ses.col_of(bass), self.ses.ses.col_of(pad)) else {
            return "win cols=0".into();
        };
        let Some((t, d)) = self.dev_now(cb, 0) else {
            return "win dev=0".into();
        };
        let bit = |b: bool| u8::from(b);
        let at = |a: &App| a.fxw_at(bass, &d.id);
        let floats = |g: &str| r.xc_track(g).is_some_and(|t| r.xc_fx_floating(t, 0));
        match step {
            "a" => {
                self.ses_act(Act::OpenFx { col: cb, fx: 0 });
                self.ses_act(Act::OpenFx { col: cp, fx: 0 });
                let theirs = floats(pad) && self.fxw_at(pad, &d.id).is_none();
                format!(
                    "win theirs={} master={} color={}",
                    bit(theirs),
                    bit(self.ses_master_selftest()),
                    bit(self.ses_color_selftest(cb, bass)),
                )
            }
            "b" => {
                let Some(i) = at(self) else {
                    return "win open=0".into();
                };
                let h = self.fxw.list[i].hwnd;
                // Une seule fenetre : celle de REAPER reste fermee.
                let open = win::is_window(h) && cp_sys::ui::is_shown(h) && !floats(bass);
                // Un bouton, a la souris : trois mouvements, un pas.
                let knob = Ctl::Knob(pkey(&d.id, 0));
                let Some((x, y)) = self.fxw.list[i].view.spot(&knob) else {
                    return format!("win open={} knob=0", bit(open));
                };
                let mods = Mods::default();
                let b = Button::Left;
                let was = r.xc_get(t, d.fx, 0);
                let down = Ev::Down {
                    x,
                    y,
                    b,
                    dbl: false,
                    mods,
                };
                self.fxw_feed(i, down);
                let to = if was > 0.5 { 1.0 } else { -1.0 };
                for k in 1..=3 {
                    let y = y + to * 12.0 * k as f32;
                    self.fxw_feed(i, Ev::Move { x, y, mods });
                }
                let y = y + to * 36.0;
                self.fxw_feed(i, Ev::Up { x, y, b, mods });
                let v = r.xc_get(t, d.fx, 0);
                let label = r.xc_undo_label();
                r.main_on_command(UNDO);
                let back = r.xc_get(t, d.fx, 0);
                let knob = (v - was).abs() > 0.05 && (back - was).abs() < 1e-3;
                // Les deux se ferment du meme clic.
                self.ses_act(Act::OpenFx { col: cb, fx: 0 });
                self.ses_act(Act::OpenFx { col: cp, fx: 0 });
                format!(
                    "win open={} knob={} | {was:.3} -> {v:.3} -> {back:.3} « {label} »",
                    bit(open),
                    bit(knob),
                )
            }
            _ => format!("win closed={}", bit(at(self).is_none() && !floats(pad))),
        }
    }

    /// Le decompte, puis Space : `step` par `step`, sur « CPS test synth »
    /// (sa case 0 porte un clip MIDI). Rien n'y est joue : la prise finit
    /// vide, et le dit.
    pub(super) fn ses_take_selftest(&mut self, step: &str) -> String {
        let r = self.r;
        const SCENE: usize = 6;
        let col = |a: &App| {
            let c = &a.ses.ses.cols;
            c.iter().position(|c| c.track.name == "CPS test synth")
        };
        let Some(cs) = col(self) else {
            return "take cols=0".into();
        };
        let bit = |b: bool| u8::from(b);
        let runs = r.play_state() & cp_sys::transport::play::PLAYING != 0;
        let on = |a: &App| a.ses.ses.state(cs, 0) == CellState::Playing;
        let bar = self.ses.ses.qpb() * self.ses.ses.tl.fpb;
        match step {
            // Les sons du clic se chargent ; la piste prend du MIDI.
            "warm" => {
                let g = self.ses.ses.cols[cs].track.guid.clone();
                r.set_track_value(&g, "I_RECINPUT", (4096 | (63 << 5)) as f64);
                self.ses_refresh_tracks();
                self.ses_with(|s, e| s.panic(e));
                let s = &mut self.ses.ses;
                (s.clock, s.q) = (cp_session::ClockMode::Free, Quant::Off);
                (s.in_bars, s.rec_bars, s.click) = (1, 1, true);
                self.ses_click_warm();
                "take ok=1".into()
            }
            "go" => {
                let now = self.host.audio_now();
                self.ses_with(|s, e| s.record(e, cs, SCENE));
                let t = self.ses.ses.cols[cs].run.rec.clone();
                let wait = t.map_or(-1, |t| t.start_f - now);
                // Une mesure, et la latence du geste (20 ms, un bloc).
                let late = wait as f64 - bar;
                let ok = late >= 0.0 && late < 0.06 * self.host.audio_srate();
                format!("take ok={} | attente {wait} mesure {bar:.0}", bit(ok))
            }
            // Au milieu du decompte : les clics sonnent sur leur port, le
            // master ne les voit pas passer.
            "hear" => {
                let port = self.host.ports().saturating_sub(1);
                let lv = self.host.audio_levels(port);
                let master = r.track_peak(MASTER);
                let n = self.ses.ses.clicks_posted();
                let waits = self.ses.ses.state(cs, SCENE) == CellState::RecQueued;
                format!(
                    "take ok={} master={} | {n} clics, port {port} {:.3}, master {master:.4}",
                    bit(waits && n >= 2 && lv[0].max(lv[1]) > 0.01),
                    bit(master < 1e-3),
                    lv[0].max(lv[1]),
                )
            }
            "done" => {
                let over = self.ses.ses.cols[cs].run.rec.is_none();
                self.space(crate::space::At::Cell(cs, 0));
                format!("take ok={}", bit(over))
            }
            // Space, trois fois : la case, son arret, son retour ; jamais le
            // transport.
            "stop" => {
                let was = on(self);
                self.space(crate::space::At::Ours);
                format!("take ok={}", bit(was && !runs))
            }
            "again" => {
                let off = !on(self);
                self.space(crate::space::At::Ours);
                format!("take ok={}", bit(off && !runs))
            }
            _ => {
                let back = on(self);
                self.ses_with(|s, e| s.panic(e));
                let s = &mut self.ses.ses;
                (s.in_bars, s.rec_bars) = (0, 1);
                format!("take ok={}", bit(back && !runs))
            }
        }
    }

    /// Le master : sa tranche, son volume, son bouton M ; tout revient.
    fn ses_master_selftest(&mut self) -> bool {
        let r = self.r;
        let n = self.ses.ses.cols.len();
        let read = |k: &str| r.track_value(MASTER, k).unwrap_or(-1.0);
        let shown = |a: &App| a.ses.strips.get(n).is_some_and(|s| s.master);
        let was = shown(self);
        self.ses_master_show(true);
        let (vol, mute) = (read("D_VOL"), read("B_MUTE"));
        self.ses_act(Act::SetVol {
            col: n,
            vol: 0.5,
            done: true,
        });
        let set = (read("D_VOL") - 0.5).abs() < 1e-6 && (self.ses.strips[n].vol - 0.5).abs() < 1e-6;
        r.set_track_value(MASTER, "D_VOL", vol);
        // Deux fois : il revient a ce qu'il etait (l'essai est muet).
        self.ses_act(Act::Mute(n));
        let other = read("B_MUTE");
        self.ses_act(Act::Mute(n));
        let m = other != mute && read("B_MUTE") == mute;
        self.ses_master_show(false);
        let gone = self.ses.strips.len() == n;
        self.ses_master_show(was);
        set && m && gone && shown(self) == was
    }

    /// Une piste coloree d'un clic, un seul pas ; une scene aussi.
    fn ses_color_selftest(&mut self, col: usize, g: &str) -> bool {
        let r = self.r;
        let chip =
            |r: &cp_sys::reaper::Reaper| r.track_value(g, "I_CUSTOMCOLOR").and_then(swatch_of);
        r.select_only_track(g);
        let was = chip(&r);
        self.ses_paint(Paint::Track(col), Some(14));
        let on =
            chip(&r) == Some(14) && self.ses.ses.cols[col].track.color == color_rgb(color_id(14));
        r.main_on_command(UNDO);
        let back = chip(&r) == was;
        let old = self.ses.ses.scene_color(3);
        self.ses_paint(Paint::Scene(3), Some(20));
        let scene = self.ses.ses.scene_color(3) == Some(color_id(20));
        self.ses.ses.set_scene_color(3, old);
        on && back && scene
    }
}
