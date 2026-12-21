//! « CP Source » sur la piste de la WorkStation : la poser (le premier geste
//! sur l'onglet Source la pose, puis s'applique), l'allumer, lui donner un
//! son (deposer un WAV sur la fenetre, ou le fichier choisi dans le
//! navigateur), la retirer. C'est un instrument du systeme
//! (`FxKind::Source`) : aucune liste d'effets ne la montre, ROLL ne la
//! touche pas, Init la garde (a ses defauts, sans son). Ses reglages passent
//! par l'onglet Source (`Ctl::Js(SRC, p)`, lus au battement, ses sorties a
//! chaque image) et restent modulables (le plan, l'adoption, les snapshots
//! par genre). Une piste du Sound Gen se convertit (`fxc_convert`).

use cp_fxc::model::split_pkey;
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
        self.fxc.chain.find(FxKind::Source)
    }

    /// Pose CP Source apres le clavier, le sequenceur et les notes (le MIDI
    /// qui les traverse arrive a l'instrument). Rend son rang.
    pub(crate) fn fxc_source_add(&mut self) -> Option<usize> {
        if let Some(fx) = self.fxc_source_fx() {
            return Some(fx);
        }
        let at = self
            .fxc
            .chain
            .fx
            .iter()
            .rposition(|f| {
                matches!(
                    f.kind,
                    Some(FxKind::Keys) | Some(FxKind::Seq) | Some(FxKind::Notes)
                )
            })
            .map_or(0, |i| i + 1);
        let fx = self.fxc_source_insert(at)?;
        self.fxc.view.show_panel("source");
        self.fxc.prefs_dirty = true;
        self.fxc_read_values(true);
        Some(fx)
    }

    /// Pose le plugin a la place `at` (sous l'un des noms que REAPER lui
    /// connait). Rend son rang ; aucun : le plugin n'est pas installe (ou
    /// REAPER ne l'a pas encore vu), c'est dit.
    pub(crate) fn fxc_source_insert(&mut self, at: usize) -> Option<usize> {
        let t = self.src_t()?;
        for name in NAMES {
            let Some(fx) = self.fxc_insert(name, Some(at)) else {
                continue;
            };
            if is_source(&self.r.xc_fx_name(t, fx)) {
                self.fxc_count("source_add");
                return Some(fx);
            }
            // REAPER a pris un autre effet pour ce nom : on le retire.
            self.r.xc_fx_delete(t, fx);
            self.fxc_scan_chain();
        }
        self.fxc_say("Source not found: restart REAPER so it scans the new plug-in");
        None
    }

    /// Retire CP Source de la piste (EFFECTS ne la montre plus : c'est ici
    /// qu'elle part). Un seul pas d'annulation : Ctrl+Z la rend entiere,
    /// reglages, sons et liens. Ses liens a nous partent avec elle ; une
    /// automation, ou un lien qui n'est pas a nous, la garde.
    pub(crate) fn fxc_source_remove(&mut self) {
        let (Some(_), Some(fx)) = (self.src_t(), self.fxc_source_fx()) else {
            return;
        };
        let guid = self.fxc.chain.fx[fx].guid.clone();
        let mine = |k: &str| split_pkey(k).is_some_and(|(g, _)| g == guid);
        let links = self
            .fxc
            .t
            .params
            .iter()
            .filter(|(k, ps)| mine(k) && ((ps.sel && !ps.srcs.is_empty()) || ps.pad_drives()))
            .count();
        let sounds = self
            .fxc
            .source_samples
            .iter()
            .filter(|s| !s.is_empty())
            .count();
        if links + sounds > 0
            && !crate::gtab::selftest()
            && !self.fxc_confirm(
                "Remove the Source, its sounds and links? (Undo restores them)",
                "Remove",
                true,
            )
        {
            return;
        }
        self.r.xc_undo_begin();
        // Ses liens d'abord : un effet module ne se retire pas.
        let kept = self.fxc.t.params.clone();
        self.fxc.t.params.retain(|k, _| !mine(k));
        self.fxc_apply();
        let gone = match self.fxc_source_fx() {
            Some(fx) => self.fxc_retire(fx),
            None => Ok(()),
        };
        match gone {
            Ok(()) => {
                self.fxc_count("source_remove");
                self.fxc_say("Source removed (Ctrl+Z brings it back)");
            }
            Err(e) => {
                // Elle reste : ses liens reviennent.
                self.fxc.t.params = kept;
                self.fxc_say(format!("The Source stays: {e}"));
            }
        }
        self.fxc_changed();
        self.fxc_apply();
        if self.fxc_restructure() {
            self.fxc_apply();
        }
        self.fxc_read_values(true);
        // L'etat dans le meme pas d'annulation.
        self.fxc_save_now();
        self.r.xc_undo_end("WorkStation: remove the Source");
    }

    /// ON : allume ou eteint CP Source ; absente, le geste la pose (allumee).
    pub(crate) fn fxc_source_toggle(&mut self) {
        if self.fxc_source_fx().is_none() {
            self.fxc_source_add();
            return;
        }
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

    /// « + Layer » allume la couche suivante (posant CP Source d'abord s'il
    /// le faut) ; « x » eteint B ou C.
    pub(crate) fn fxc_source_layer(&mut self, off: Option<usize>) {
        if off.is_none() && self.fxc_source_fx().is_none() {
            self.fxc_source_add();
        }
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
            self.fxc_say("The Source plays WAV files");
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
            self.fxc_say("the sound could not be handed to the Source");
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
        self.fxc_say(format!("{name} → Source"));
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

/// La forme d'un WAV pour la vue : la crete de chaque colonne (256 sur tout
/// le fichier), rapportee a la plus haute (0..1). Vide : pas un WAV lisible
/// (ou plus de 512 Mo). Lu sur le fil principal, une fois par chemin.
pub(crate) fn wave_peaks(path: &str) -> Vec<f32> {
    const COLS: usize = 256;
    let small = std::fs::metadata(path).is_ok_and(|m| m.len() <= 512 << 20);
    let Some(s) = small
        .then(|| std::fs::read(path).ok())
        .flatten()
        .and_then(|b| cp_source::Sample::from_wav(&b))
    else {
        return Vec::new();
    };
    peaks_of(&s.data, s.channels.max(1), COLS)
}

/// Les cretes de `cols` colonnes d'un son entrelace, rapportees a la plus
/// haute.
fn peaks_of(data: &[f32], channels: usize, cols: usize) -> Vec<f32> {
    let frames = data.len() / channels;
    if frames == 0 || cols == 0 {
        return Vec::new();
    }
    let mut out = vec![0f32; cols];
    for (f, fr) in data.chunks_exact(channels).enumerate() {
        let c = f * cols / frames;
        let m = fr.iter().fold(0f32, |a, x| a.max(x.abs()));
        if m > out[c] {
            out[c] = m;
        }
    }
    let top = out.iter().copied().fold(0f32, f32::max);
    if top > 1e-9 {
        for v in out.iter_mut() {
            *v = (*v / top).min(1.0);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use cp_fxc::slots::{FxKind, fx_kind, is_source};

    #[test]
    fn the_wave_of_a_sound_is_its_peak_per_column() {
        // Stereo : une montee lineaire sur le canal gauche, le droit plus
        // fort dans la derniere moitie.
        let n = 1000;
        let data: Vec<f32> = (0..n)
            .flat_map(|i| {
                let l = i as f32 / n as f32;
                let r = if i >= n / 2 { 2.0 } else { 0.0 };
                [l, -r]
            })
            .collect();
        let p = super::peaks_of(&data, 2, 10);
        assert_eq!(p.len(), 10);
        // La moitie gauche : la rampe, rapportee a la crete (2).
        assert!((p[0] - 0.099 / 2.0).abs() < 1e-3, "{p:?}");
        assert!((p[4] - 0.499 / 2.0).abs() < 1e-3, "{p:?}");
        // La droite : la crete.
        assert!(p[5..].iter().all(|v| (*v - 1.0).abs() < 1e-6), "{p:?}");
        assert!(super::peaks_of(&[], 1, 10).is_empty());
        assert!(super::wave_peaks("Z:/nowhere/none.wav").is_empty());
    }

    #[test]
    fn cp_source_is_a_hidden_system_instrument() {
        // Les noms sous lesquels on la pose, ceux que REAPER rend, et le nom
        // court des tranches de la Session.
        let shown = [
            "CLAPi: CP Source (CP Studio)",
            "CLAP: CP Source (CP Studio)",
            "CP Source",
        ];
        let short = cp_sys::sess::short_fx("CLAPi: CP Source (CP Studio)");
        for n in super::NAMES
            .iter()
            .chain(shown.iter())
            .copied()
            .chain([short.as_str()])
        {
            // Aucune liste a nous (le catalogue, la chaine du navigateur,
            // Guitar Tab, la Session), le de ne la tire ni ne la retire.
            assert!(cp_fxlist::is_internal(n), "{n}");
            assert!(crate::fxb::is_core(n), "{n}");
            // Son genre : cachee, mais modulable (jamais « protegee »).
            assert_eq!(fx_kind(n), FxKind::Source, "{n}");
            assert!(is_source(n), "{n}");
        }
        // La liste d'une chaine (le navigateur, Guitar Tab, la Session) la
        // saute et garde la vraie place des autres.
        let chain: Vec<(String, bool)> = [
            "JS: FX Constellation - Sequencer",
            "CLAPi: CP Source (CP Studio)",
            "VST3: Pro-Q 3 (FabFilter)",
        ]
        .iter()
        .map(|n| (n.to_string(), true))
        .collect();
        let (list, at) = crate::fxb::shown_fx(&chain);
        assert_eq!(list, vec![("VST3: Pro-Q 3 (FabFilter)".to_string(), true)]);
        assert_eq!(at, vec![2]);
    }
}
