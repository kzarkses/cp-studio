//! Le son en petit dans les autres fenetres : le master dans la barre de
//! transport et dans la tranche Master de Session, et ce qui entre dans un
//! EQ 3 derriere sa courbe.
//!
//! Chacune demande sa source a l'image (`scope.rs` ne la nourrit que si on la
//! demande) et dit si elle vit encore : au repos, plus aucune image.

use std::sync::Arc;
use std::time::{Duration, Instant};

use cp_scope::Source;
use cp_scope::mini::Mini;

use crate::App;

/// Le rythme d'une petite vue.
#[derive(Default)]
struct Pace {
    last: Option<Instant>,
    /// La derniere fois que le nombre (LUFS) a ete relu.
    read: Option<Instant>,
    live: bool,
}

/// La sonie se relit quatre fois par seconde : un nombre qui tourne a chaque
/// image ne se lit pas.
const READ: Duration = Duration::from_millis(250);

impl Pace {
    /// Avance `mini` et la sonie ; vrai s'il y a quelque chose a redessiner.
    fn step(
        &mut self,
        src: Option<&Source>,
        mini: &mut Mini,
        lufs: Option<&mut Option<f32>>,
    ) -> bool {
        let now = Instant::now();
        let dt = self.last.map_or(0.0, |l| (now - l).as_secs_f32());
        self.last = Some(now);
        let Some(src) = src else {
            self.live = false;
            return false;
        };
        let mut moved = mini.advance(src, dt.min(0.1));
        self.live = moved || !src.at_rest();
        if let Some(l) = lufs {
            if self.read.is_none_or(|t| now - t >= READ) || !self.live {
                self.read = Some(now);
                let v = src.short_lufs().map(|v| (v * 10.0).round() / 10.0);
                moved |= v != *l;
                *l = v;
            }
        }
        moved
    }
}

/// Le spectre qui entre dans un EQ 3 montre. Un seul a la fois : le premier
/// arrive le garde tant qu'il le demande.
struct Eq {
    track: String,
    fx: String,
    mini: Mini,
    pace: Pace,
    spec: Option<Arc<Vec<f32>>>,
}

#[derive(Default)]
pub(crate) struct Minis {
    tp: Pace,
    ses: Pace,
    eq: Option<Eq>,
}

impl App {
    /// Montre-t-on le son du master dans la barre de transport, dans Session ?
    pub(crate) fn minis_load(&mut self) {
        let on = |k: &str| self.r.ext_get(crate::SECTION, k).as_deref() != Some("0");
        let (tp, ses) = (on("transport_scope"), on("ses_scope"));
        self.tp.t.scope = tp.then(Default::default);
        self.ses.view.scope = ses.then(Default::default);
    }

    pub(crate) fn mini_transport_show(&mut self, on: bool) {
        self.tp.t.scope = on.then(Default::default);
        self.tp.t.mark();
        self.keep("transport_scope", if on { "1" } else { "0" });
    }

    pub(crate) fn mini_session_show(&mut self, on: bool) {
        self.ses.view.scope = on.then(Default::default);
        self.ses.view.mark();
        self.keep("ses_scope", if on { "1" } else { "0" });
    }

    /// La barre de transport : vrai si son petit Scope est a repeindre.
    pub(crate) fn mini_transport(&mut self) -> bool {
        let Some(mut sc) = self.tp.t.scope.take() else {
            self.minis.tp.live = false;
            return false;
        };
        let mut pace = std::mem::take(&mut self.minis.tp);
        let moved = pace.step(self.scp_master(), &mut sc.mini, Some(&mut sc.lufs));
        self.minis.tp = pace;
        self.tp.t.scope = Some(sc);
        moved
    }

    /// Vit-il encore (les images continuent) ?
    pub(crate) fn mini_transport_live(&self) -> bool {
        self.minis.tp.live
    }

    /// La tranche Master de Session, quand elle est montree.
    pub(crate) fn mini_session(&mut self) {
        if self.ses.view.master_col().is_none() {
            self.minis.ses.live = false;
            return;
        }
        let Some(mut sc) = self.ses.view.scope.take() else {
            self.minis.ses.live = false;
            return;
        };
        let mut pace = std::mem::take(&mut self.minis.ses);
        let moved = pace.step(self.scp_master(), &mut sc.mini, Some(&mut sc.lufs));
        self.minis.ses = pace;
        self.ses.view.scope = Some(sc);
        if moved {
            self.ses.view.mark();
        }
    }

    pub(crate) fn mini_session_live(&self) -> bool {
        self.minis.ses.live
    }

    /// Ce qui entre dans l'EQ 3 `fx` de la piste `track` (leurs GUID) : son
    /// spectre, et s'il vit encore.
    pub(crate) fn mini_eq(&mut self, track: &str, fx: &str) -> (Option<Arc<Vec<f32>>>, bool) {
        let mut e = match self.minis.eq.take() {
            Some(e) if e.track == track && e.fx == fx => e,
            Some(e)
                if e.pace
                    .last
                    .is_some_and(|l| l.elapsed() < Duration::from_millis(400)) =>
            {
                self.minis.eq = Some(e);
                return (None, false);
            }
            _ => Eq {
                track: track.into(),
                fx: fx.into(),
                mini: Mini::default(),
                pace: Pace::default(),
                spec: None,
            },
        };
        let moved = e.pace.step(self.scp_eq(track, fx), &mut e.mini, None);
        if moved {
            let mut v = vec![0.0; cp_fxcview::SPEC_N];
            e.mini.curve(20.0, 20_000.0, &mut v);
            e.spec = Some(Arc::new(v));
        }
        let out = (e.spec.clone(), e.pace.live);
        self.minis.eq = Some(e);
        out
    }

    // BOUCHONS (a la fusion : `scope.rs`).
    fn scp_master(&mut self) -> Option<&Source> {
        None
    }
    fn scp_eq(&mut self, _track: &str, _fx: &str) -> Option<&Source> {
        None
    }
    pub(crate) fn scp_show_master(&mut self) {}
}
