//! « CP Source » sur la piste de la WorkStation : la poser, l'allumer, lui
//! donner un son (deposer un WAV sur la fenetre, ou le fichier choisi dans le
//! navigateur). Ses reglages passent par l'onglet Source (`Ctl::Js(SRC, p)`,
//! lus avec les autres dans `fxc_read_values`) ; ce sont des reglages d'effet
//! comme les autres, donc modulables.

use cp_fxc::slots::{FxKind, is_source};
use cp_source::{LAYERS, Mode, g, layer_on, layer_param, mailbox};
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

    /// Les couches presentes (A toujours ; B et C allumees).
    fn fxc_source_layers(&self, t: Tk, fx: usize) -> Vec<usize> {
        (0..LAYERS)
            .filter(|&l| layer_on(l).is_none_or(|i| self.r.xc_get(t, fx, i) >= 0.5))
            .collect()
    }

    /// « + Layer » allume la couche suivante ; « x » eteint B ou C.
    pub(crate) fn fxc_source_layer(&mut self, off: Option<usize>) {
        let (Some(t), Some(fx)) = (self.src_t(), self.fxc_source_fx()) else {
            return;
        };
        match off {
            Some(l) => {
                if let Some(i) = layer_on(l) {
                    self.r.xc_set(t, fx, i, 0.0);
                }
            }
            None => {
                let have = self.fxc_source_layers(t, fx);
                match (1..LAYERS).find(|l| !have.contains(l)) {
                    Some(l) => {
                        if let Some(i) = layer_on(l) {
                            self.r.xc_set(t, fx, i, 1.0);
                        }
                        self.fxc_count("source_layer");
                    }
                    None => self.fxc_say("three layers already"),
                }
            }
        }
        self.fxc_read_values(true);
    }

    /// Donne un son a CP Source : a la premiere couche en SAMPLE ou GRAIN,
    /// sinon a A (qui passe en SAMPLE).
    pub(crate) fn fxc_source_load(&mut self, path: &str) {
        let layer = match (self.src_t(), self.fxc_source_fx()) {
            (Some(t), Some(fx)) => self
                .fxc_source_layers(t, fx)
                .into_iter()
                .find(|&l| {
                    matches!(
                        Mode::of(self.r.xc_get(t, fx, layer_param(l, g::MODE))),
                        Mode::Sample | Mode::Granular
                    )
                })
                .unwrap_or(0),
            _ => 0,
        };
        self.fxc_source_load_into(layer, path);
    }

    /// Donne un son a une couche (pose CP Source d'abord s'il le faut) : le
    /// chemin part par la boite aux lettres, le plugin le lit et le garde.
    pub(crate) fn fxc_source_load_into(&mut self, layer: usize, path: &str) {
        let low = path.to_lowercase();
        if !low.ends_with(".wav") {
            self.fxc_say("CP Source plays WAV files");
            return;
        }
        let Some(fx) = self.fxc_source_add() else {
            return;
        };
        let Some(t) = self.src_t() else { return };
        let layer = layer.min(LAYERS - 1);
        // Une boite neuve, plus loin que celles des trois couches.
        let cur = mailbox::PARAMS
            .iter()
            .map(|&i| mailbox::slot_of(self.r.xc_get(t, fx, i)))
            .max()
            .unwrap_or(0);
        let n = mailbox::next(cur);
        let written = std::fs::create_dir_all(mailbox::dir())
            .and_then(|_| std::fs::write(mailbox::path(n), path.as_bytes()));
        if written.is_err() {
            self.fxc_say("the sound could not be handed to CP Source");
            return;
        }
        self.r
            .xc_set(t, fx, mailbox::PARAMS[layer], mailbox::value_of(n));
        let mi = layer_param(layer, g::MODE);
        let mode = Mode::of(self.r.xc_get(t, fx, mi));
        if matches!(mode, Mode::Osc | Mode::Wavetable) {
            self.r.xc_set(t, fx, mi, 2.5 / 4.0);
        }
        let name = std::path::Path::new(path)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.fxc_say(format!("{name} → CP Source"));
        self.fxc_count("source_sample");
        self.fxc_read_values(true);
    }

    /// Le fichier choisi dans le navigateur, pour une couche.
    pub(crate) fn fxc_source_from_browser(&mut self, layer: usize) {
        match self.browser.selected_path_pub().filter(|p| p.is_file()) {
            Some(p) => self.fxc_source_load_into(layer, &p.to_string_lossy()),
            None => self.fxc_say("select a WAV in the browser, or drop one here"),
        }
    }
}
