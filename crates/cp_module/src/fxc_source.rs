//! « CP Source » sur la piste de la WorkStation : la poser, l'allumer, lui
//! donner un son (deposer un WAV sur la fenetre, ou le fichier choisi dans le
//! navigateur). Ses reglages passent par l'onglet Source (`Ctl::Js(SRC, p)`,
//! lus avec les autres dans `fxc_read_values`) ; ce sont des reglages d'effet
//! comme les autres, donc modulables.

use cp_fxc::slots::{FxKind, is_source};
use cp_source::{Mode, mailbox, p};
use cp_sys::fxc::Tk;

use crate::App;

/// Les noms sous lesquels REAPER connait le plugin (TrackFX_AddByName).
const NAMES: [&str; 3] = [
    "CLAPi:CP Source (CP Studio)",
    "CLAPi: CP Source (CP Studio)",
    "CLAP:CP Source (CP Studio)",
];

impl App {
    fn src_t(&self) -> Option<Tk> {
        self.fxc.tk.filter(|&t| self.r.xc_guid(t).is_some())
    }

    /// Le rang de CP Source dans la chaine de la piste montree.
    pub(crate) fn fxc_source_fx(&self) -> Option<usize> {
        self.fxc.chain.fx.iter().position(|f| is_source(&f.name))
    }

    /// Pose CP Source (apres le sequenceur et les notes, la ou se pose le
    /// Sound Gen) ; le Sound Gen, s'il joue, est range (son reglage reste
    /// dans la piste). Rend son rang.
    pub(crate) fn fxc_source_add(&mut self) -> Option<usize> {
        if let Some(fx) = self.fxc_source_fx() {
            return Some(fx);
        }
        let t = self.src_t()?;
        if self.fxc.chain.find(FxKind::SoundGen).is_some() {
            self.fxc_sg_toggle();
        }
        let at = self
            .fxc
            .chain
            .fx
            .iter()
            .rposition(|f| matches!(f.kind, Some(FxKind::Seq) | Some(FxKind::Notes)))
            .map_or(0, |i| i + 1);
        for name in NAMES {
            let Some(fx) = self.fxc_insert(name, Some(at)) else {
                continue;
            };
            if is_source(&self.r.xc_fx_name(t, fx)) {
                self.fxc_count("source_add");
                self.fxc.view.show_panel("source");
                self.fxc.prefs_dirty = true;
                self.fxc_read_values(true);
                return Some(fx);
            }
            // REAPER a pris un autre effet pour ce nom : on le retire.
            self.r.xc_fx_delete(t, fx);
            self.fxc_scan_chain();
        }
        self.fxc_say("CP Source not found: restart REAPER so it scans the new plug-in");
        None
    }

    pub(crate) fn fxc_source_toggle(&mut self) {
        let (Some(t), Some(fx)) = (self.src_t(), self.fxc_source_fx()) else {
            return;
        };
        let on = self.r.xc_fx_enabled(t, fx);
        self.r.xc_fx_set_enabled(t, fx, !on);
        self.fxc_read_values(true);
    }

    /// Donne un son a CP Source (la pose d'abord s'il le faut) : le chemin
    /// part par la boite aux lettres, le plugin le lit et le garde.
    pub(crate) fn fxc_source_load(&mut self, path: &str) {
        let low = path.to_lowercase();
        if !low.ends_with(".wav") {
            self.fxc_say("CP Source plays WAV files");
            return;
        }
        let Some(fx) = self.fxc_source_add() else {
            return;
        };
        let Some(t) = self.src_t() else { return };
        let cur = mailbox::slot_of(self.r.xc_get(t, fx, mailbox::PARAM));
        let n = mailbox::next(cur);
        let written = std::fs::create_dir_all(mailbox::dir())
            .and_then(|_| std::fs::write(mailbox::path(n), path.as_bytes()));
        if written.is_err() {
            self.fxc_say("the sound could not be handed to CP Source");
            return;
        }
        self.r.xc_set(t, fx, mailbox::PARAM, mailbox::value_of(n));
        let mode = Mode::of(self.r.xc_get(t, fx, p::MODE));
        if matches!(mode, Mode::Osc | Mode::Wavetable) {
            self.r.xc_set(t, fx, p::MODE, 2.5 / 4.0);
        }
        let name = std::path::Path::new(path)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.fxc_say(format!("{name} → CP Source"));
        self.fxc_count("source_sample");
        self.fxc_read_values(true);
    }

    /// Le fichier choisi dans le navigateur.
    pub(crate) fn fxc_source_from_browser(&mut self) {
        match self.browser.selected_path_pub().filter(|p| p.is_file()) {
            Some(p) => self.fxc_source_load(&p.to_string_lossy()),
            None => self.fxc_say("select a WAV in the browser, or drop one here"),
        }
    }
}
