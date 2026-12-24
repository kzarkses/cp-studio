//! Les pas de l'auto-test de Scope (l'action `CPSTUDIO_SCOPE_SELFTEST`, qui
//! n'existe que pendant l'auto-test) : le chargeur demande par
//! `selftest_scp_step`, la reponse est dans `selftest_scp` (« cle=valeur »).

use cp_sys::fxtap::TAP;
use cp_sys::ui;

use super::feed::{Clock, Meter};
use crate::{App, Place, SECTION, WinOp};

/// Ce que l'auto-test compte.
#[derive(Default)]
pub(super) struct Probe {
    /// Les lectures d'une image : temps en tout (ms), nombre, la pire.
    pub cost: (f64, u32, f64),
    /// L'instance d'EQ 3 demandee a chaque battement.
    pub eq: Option<(String, usize)>,
}

impl Probe {
    pub fn add(&mut self, ms: f64) {
        self.cost.0 += ms;
        self.cost.1 += 1;
        self.cost.2 = self.cost.2.max(ms);
    }
}

fn level(name: &str, m: &mut Meter) -> String {
    let rms = (m.sum / (2.0 * m.n.max(1) as f64)).sqrt();
    let s = format!(
        "{name}_n={} {name}_rms={rms:.4} {name}_peak={:.4} {name}_gaps={}",
        m.n, m.peak, m.gaps
    );
    *m = Meter::default();
    s
}

impl App {
    pub(crate) fn scp_selftest(&mut self) {
        let step = self.ext("selftest_scp_step").unwrap_or_default();
        let mut w = step.split_whitespace();
        let cmd = w.next().unwrap_or("");
        let args: Vec<&str> = w.collect();
        let out = match cmd {
            "open" => {
                self.scp.place = match args.first() {
                    Some(&"float") => Place::Float,
                    _ => Place::Dock,
                };
                self.queue(WinOp::ScpOpen);
                "ok=1".into()
            }
            "close" => {
                self.queue(WinOp::ScpClose);
                "ok=1".into()
            }
            "full" => {
                self.queue(WinOp::ScpFull(args.first() == Some(&"1")));
                "ok=1".into()
            }
            "watch" => {
                self.scp.chips_of = None;
                self.scp_chips();
                let ids: Vec<u32> = args
                    .iter()
                    .filter_map(|g| self.scp.guids.iter().position(|x| x == g))
                    .map(|i| self.scp.chips[i].id)
                    .collect();
                self.scp_watch(&ids);
                format!("ids={} watch={}", ids.len(), self.scp.watch.len())
            }
            "eq" => {
                self.scp.probe.eq = args
                    .first()
                    .zip(args.get(1).and_then(|v| v.parse().ok()))
                    .map(|(g, k)| (g.to_string(), k));
                "ok=1".into()
            }
            "fx" => self.scp_test_fx(args.first().copied().unwrap_or("")),
            _ => self.scp_test_state(),
        };
        self.r.ext_set(SECTION, "selftest_scp", &out, false);
    }

    /// Les fenetres, les niveaux recus depuis la derniere question.
    fn scp_test_state(&mut self) -> String {
        let rect = |h| {
            let r = ui::window_rect(h);
            format!("{},{},{},{}", r.left, r.top, r.right, r.bottom)
        };
        let p = &self.scp;
        let base = p.win.as_ref().map(|w| w.hwnd);
        let screen = base.and_then(ui::screen_of).map_or(String::new(), |s| {
            format!("{},{},{},{}", s.0, s.1, s.0 + s.2, s.1 + s.3)
        });
        let clock = match self.scp_clock() {
            Clock::Project { .. } => "project",
            Clock::Session { .. } => "session",
            Clock::Still => "still",
        };
        let c = p.probe.cost;
        let mut s = format!(
            "open={} shown={} full={} rect={} dock={} front={} screen={screen} knows={} \
             chips={} watch={} put={} gone={} clock={clock} cost={:.3} worst={:.3} reads={}",
            base.is_some() as u8,
            base.is_some_and(ui::is_shown) as u8,
            p.full.is_some() as u8,
            base.map_or(String::new(), rect),
            base.and_then(|h| self.r.dock_of(h)).unwrap_or(-1),
            p.front_hwnd().map_or(String::new(), rect),
            p.snd.knows.map_or(-1, i32::from),
            p.chips.len(),
            p.watch.len(),
            p.tap.count.0,
            p.tap.count.1,
            c.0 / c.1.max(1) as f64,
            c.2,
            c.1,
        );
        self.scp.probe.cost = Default::default();
        let snd = &mut self.scp.snd;
        s += &format!(" {}", level("master", &mut snd.master.meter));
        for (k, t) in snd.tracks.iter_mut().enumerate() {
            s += &format!(" {}", level(&format!("t{k}"), &mut t.line.meter));
        }
        s += &format!(" {}", level("eq", snd.eq_meter()));
        s
    }

    /// Ce que nos vues voient de la chaine de cette piste.
    fn scp_test_fx(&mut self, guid: &str) -> String {
        let r = self.r;
        let Some(t) = r.xc_track(guid) else {
            return "none=1".into();
        };
        let (at, raw) = r.taps(t);
        let names: Vec<String> = (0..r.xc_fx_count(t)).map(|i| r.xc_fx_name(t, i)).collect();
        let short = cp_sys::sess::short_fx(TAP);
        let strip = (r.session_tracks(true).into_iter())
            .find(|x| x.guid == guid)
            .map(|x| x.fx)
            .unwrap_or_default();
        let chunk = r.xc_chunk(t).unwrap_or_default();
        let kept = cp_fxc::chain::chain_lines(&chunk).join("\n");
        format!(
            "taps={} last={} raw={raw} seen={} named={} strip={} strip_tap={} chunk_tap={} \
             kept_tap={} key={} undo={} redo={}",
            at.len(),
            (at.last().is_some_and(|i| i + 1 == raw)) as u8,
            names.len(),
            names.iter().any(|n| n.contains(TAP)) as u8,
            strip.len(),
            strip.iter().any(|f| f.0.contains(&short)) as u8,
            chunk.contains("cp_scope_tap") as u8,
            kept.contains("cp_scope_tap") as u8,
            r.tap_key(t).unwrap_or(-1.0),
            r.xc_undo_label().replace(' ', "_"),
            r.xc_redo_label().replace(' ', "_"),
        )
    }
}
