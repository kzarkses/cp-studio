//! LA BANDE AMP DANS REAPER (21 decembre, la maquette validee
//! `SourceAmpShape.dc.html`) : l'ampli de CP Source en forme, que la vue
//! montre et dessine (`cp_fxcview::amp`, le modele `cp_fxc::srcamp`).
//!
//! - L'ampli dessine de la piste (`P_EXT:CPS_SRCAMP`, le texte d'une forme),
//!   son preset de depart (`P_EXT:CPS_SRCAMP_PRESET`) et le tempo sont lus en
//!   arrivant sur une piste et au battement entier (une annulation les change
//!   sans le dire) ; la vue les recoit dans `Data::amp`.
//! - Un dessin (le puits, le grand editeur ouvert sur l'ampli :
//!   `Act::ShapeDraw(AMP_SLOT, ..)`) : la forme part dans la table de la
//!   modulation interne ([`App::srcmod_set_amp`], la boite aux lettres de CP
//!   Source ; les formes qui suivent l'ampli la prennent) ; ses points cles
//!   tires tournent les boutons qui les portent (`srcamp::knobs_of`). Pendant
//!   un geste, une fois par image au plus, et seulement la table (la forme
//!   tiree tenue en memoire, `amp_live`) ; au relachement, la piste la garde,
//!   les formes qui suivent l'ampli la prennent, un pas d'annulation.
//! - Revenir a l'ADSR : le dessin s'efface, les boutons restent.
//! - Un preset : ses boutons, sa forme dessinee (Swell) ou aucune, son nom ;
//!   un pas d'annulation.

use cp_fxc::model::pkey;
use cp_fxc::slots::FxKind;
use cp_fxc::srcamp::{self, Knobs, Stage, Tempo};
use cp_fxc::srcmod::AMP_KEY;
use cp_fxcview::Ctl;
use cp_fxcview::panels::SRC;
use cp_shape::Shape;
use cp_sys::ui::MenuEntry;

use crate::App;

impl App {
    /// Relit l'ampli dessine de la piste montree, son preset de depart et le
    /// tempo du projet ; la vue est marquee si quelque chose a change.
    pub(crate) fn fxc_amp_read(&mut self) {
        let r = self.r;
        let (text, preset) = match self.fxc.tk {
            Some(t) => (
                r.xc_track_ext(t, AMP_KEY).unwrap_or_default(),
                r.xc_track_ext(t, srcamp::PRESET_KEY)
                    .filter(|s| srcamp::preset(s).is_some())
                    .unwrap_or_else(|| srcamp::DEFAULT_PRESET.into()),
            ),
            None => (String::new(), srcamp::DEFAULT_PRESET.into()),
        };
        let mut changed = false;
        if text != self.fxc.amp_text {
            self.fxc.amp_drawn = Shape::from_text(&text)
                .filter(|_| !text.trim().is_empty())
                .map(|s| srcamp::normalize(&s));
            self.fxc.amp_text = text;
            changed = true;
        }
        if preset != self.fxc.amp_preset {
            self.fxc.amp_preset = preset;
            changed = true;
        }
        let (num, den, bpm) = r.time_sig_at(0.0);
        let tempo = Tempo {
            bpm: bpm.max(1.0),
            bar: cp_shape::Clock::bar_of(num as f64, den as f64),
        };
        if tempo != self.fxc.amp_tempo {
            self.fxc.amp_tempo = tempo;
            changed = true;
        }
        if changed {
            self.fxc.view.mark();
        }
    }

    /// Les boutons de l'ampli tels que la bande les montre : ceux qu'une
    /// source ou le pad mene, leur base ; CP Source absente, ses defauts.
    fn amp_knobs(&self) -> Knobs {
        let sguid = self
            .fxc
            .chain
            .find(FxKind::Source)
            .map(|i| self.fxc.chain.fx[i].guid.clone());
        Knobs::of(|i| {
            if let Some(ps) = sguid
                .as_ref()
                .and_then(|g| self.fxc.t.params.get(&pkey(g, i)))
                .filter(|ps| ps.led())
            {
                return ps.base;
            }
            match &self.fxc.source {
                Some(j) => j.n(i),
                None => cp_source::PARAMS.get(i).map_or(0.0, |d| d.1),
            }
        })
    }

    /// L'AMPLI DESSINE (voir le module) ; `end` : la fin d'un geste, son pas
    /// d'annulation.
    pub(crate) fn amp_draw(&mut self, s: &Shape, end: bool) {
        let s = srcamp::normalize(s);
        let r = self.r;
        if end {
            r.xc_undo_begin();
        }
        // Les points cles tires : leurs boutons tournent (rien ne s'ecrit
        // pour une etape qui n'a pas bouge).
        let cur = self.amp_knobs();
        let k = srcamp::knobs_of(&s, &cur, self.fxc.amp_tempo);
        for st in Stage::ALL {
            if k.get(st) != cur.get(st) {
                self.fxc_value(Ctl::Js(SRC, st.param()), k.get(st));
            }
        }
        if end {
            self.fxc.amp_live = None;
            self.srcmod_set_amp(Some(&s));
            self.srcmod_sync(true);
            r.xc_undo_end("WorkStation: draw the AMP");
            self.fxc_count("amp_draw");
        } else {
            // Pendant le geste : la table de CP Source seule (au battement),
            // la vue montre la forme tiree ; ni la piste ni les formes qui
            // suivent l'ampli (le relachement).
            self.fxc.amp_live = Some(s.clone());
            self.fxc.amp_drawn = Some(s);
            self.fxc.srcmod_dirty = true;
            self.fxc.view.mark();
        }
    }

    /// Revenir a l'ADSR : l'ampli dessine s'efface, les boutons gardent leurs
    /// valeurs (un pas d'annulation).
    pub(crate) fn amp_reset(&mut self) {
        if self.fxc.amp_drawn.is_none() {
            return;
        }
        let r = self.r;
        r.xc_undo_begin();
        self.srcmod_set_amp(None);
        self.srcmod_sync(true);
        r.xc_undo_end("WorkStation: AMP back to ADSR");
        self.fxc_count("amp_reset");
    }

    /// Le menu des presets de l'ampli (celui de la piste coche).
    pub(crate) fn amp_preset_menu(&mut self, x: f32, y: f32) {
        let cur = self.fxc.amp_preset.clone();
        let e: Vec<MenuEntry> = srcamp::PRESETS
            .iter()
            .enumerate()
            .map(|(i, p)| MenuEntry::check(1 + i as u32, p.name, p.name == cur))
            .collect();
        let k = self.fxc_popup(x, y, &e);
        if let Some(pr) = (k as usize)
            .checked_sub(1)
            .and_then(|i| srcamp::PRESETS.get(i))
        {
            self.amp_preset(pr);
        }
    }

    /// UN PRESET : ses boutons (la synchro reste), sa forme dessinee ou
    /// aucune, son nom ; un pas d'annulation.
    pub(crate) fn amp_preset(&mut self, pr: &srcamp::Preset) {
        let Some(t) = self.fxc.tk else { return };
        let r = self.r;
        r.xc_undo_begin();
        let sync = self.amp_knobs().sync;
        for st in Stage::ALL {
            self.fxc_value(Ctl::Js(SRC, st.param()), pr.v[st as usize]);
        }
        let drawn = pr.shape(sync, self.fxc.amp_tempo);
        self.srcmod_set_amp(drawn.as_ref());
        r.xc_set_track_ext(t, srcamp::PRESET_KEY, pr.name);
        self.fxc.amp_preset = pr.name.to_string();
        self.srcmod_sync(true);
        r.xc_undo_end("WorkStation: AMP preset");
        self.fxc_refresh_js(FxKind::Source);
        self.fxc_count("amp_preset");
    }
}
