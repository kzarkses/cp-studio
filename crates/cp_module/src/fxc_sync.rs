//! FX Constellation et REAPER : les JSFX installes, la chaine lue, les
//! valeurs, les liens ecrits (seulement ce qui differe), les effets internes
//! poses et retires (les liens recales par GUID autour), le moteur du pad.

use std::collections::BTreeMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use cp_fxc::adopt::{ReadLink, adopt};
use cp_fxc::jsfx::Slider;
use cp_fxc::links::{Chain, ChainFx, Ctx, LSrc, Link, Raw, Unit, plan};
use cp_fxc::model::{Nav, pkey, split_pkey};
use cp_fxc::order::{Held, MixWrites, Put, bus_now, link_puts, mix_writes};
use cp_fxc::slots::{
    FxKind, bank, bridge, fx_kind, kbd, keys, mix, notes, seq, sg, shapes, short_fx_name,
    source_modulable,
};
use cp_fxcview::{FxRow, Js, ParamRow};
use cp_sys::fxc::Tk;
use cp_sys::reaper::Reaper;

use crate::App;
use crate::fxc_smooth::PHASE_KEY;
use cp_sys::module::HostRef;

/// Les JSFX de FX Constellation, tels que CP Studio les garde. La banque
/// `CP_Mod LFO` / `CP_Mod MIDI` et le Sound Gen restent installes : un projet
/// d'avant les charge, et ses modulateurs migrent vers les formes.
pub(crate) const FILES: [(&str, &str); 9] = [
    (
        "FX Constellation Bridge.jsfx",
        include_str!("fxc_jsfx/FX Constellation Bridge.jsfx"),
    ),
    ("CP_Mod LFO.jsfx", include_str!("fxc_jsfx/CP_Mod LFO.jsfx")),
    (
        "CP_Mod MIDI.jsfx",
        include_str!("fxc_jsfx/CP_Mod MIDI.jsfx"),
    ),
    (
        "FX Constellation - Mod Mix.jsfx",
        include_str!("fxc_jsfx/FX Constellation - Mod Mix.jsfx"),
    ),
    (
        "FX Constellation - Notes.jsfx",
        include_str!("fxc_jsfx/FX Constellation - Notes.jsfx"),
    ),
    (
        "FX Constellation - Keys.jsfx",
        include_str!("fxc_jsfx/FX Constellation - Keys.jsfx"),
    ),
    (
        "FX Constellation - Sequencer.jsfx",
        include_str!("fxc_jsfx/FX Constellation - Sequencer.jsfx"),
    ),
    (
        "FX Constellation - Sound Generator.jsfx",
        include_str!("fxc_jsfx/FX Constellation - Sound Generator.jsfx"),
    ),
    (
        "FX Constellation - Shapes.jsfx",
        include_str!("fxc_jsfx/FX Constellation - Shapes.jsfx"),
    ),
];

static INSTALLED: AtomicBool = AtomicBool::new(false);

/// Ce qui bouge seul dans le Sound Gen d'une piste d'avant sa conversion
/// (les enveloppes, la position de lecture : la lecture d'avant, gardee pour
/// ses sources 201..204) et dans le sequenceur (le pas, les sorties) : relu
/// a chaque image, le reste au battement.
const SG_OUTS: [usize; 5] = [31, 52, 63, 68, 73];
const SEQ_OUTS: [usize; 11] = [
    12,
    13,
    14,
    15,
    16,
    17,
    18,
    219,
    220,
    221,
    cp_fxc::slots::seq::CHORD_AT,
];

/// Ecrit les JSFX dans `Effects` s'ils manquent ou different (une fois par
/// session). REAPER les compile au chargement d'un projet.
pub(crate) fn install_jsfx(r: &Reaper, host: &HostRef) {
    if INSTALLED.swap(true, Ordering::SeqCst) {
        return;
    }
    let Some(dir) = r.resource_path().map(|p| p.join("Effects")) else {
        return;
    };
    crate::house::install(&dir, host, r);
    for (name, src) in FILES {
        let p = dir.join(name);
        let cur = std::fs::read(&p)
            .map(|b| String::from_utf8_lossy(&b).replace('\r', ""))
            .ok();
        if cur.as_deref() == Some(src) {
            continue;
        }
        match std::fs::write(&p, src) {
            Ok(()) => host.info(&format!("FX Constellation : {name} ecrit dans Effects")),
            Err(e) => host.error(&format!("FX Constellation : {name} non ecrit ({e})")),
        }
    }
}

/// Les fichiers des JSFX dont la WorkStation tourne les boutons.
pub(crate) const JS_SEQ: &str = "FX Constellation - Sequencer.jsfx";
#[cfg(test)]
pub(crate) const JS_NOTES: &str = "FX Constellation - Notes.jsfx";
pub(crate) const JS_BRIDGE: &str = "FX Constellation Bridge.jsfx";
pub(crate) const JS_KEYS: &str = "FX Constellation - Keys.jsfx";
#[cfg(test)]
pub(crate) const JS_LFO: &str = "CP_Mod LFO.jsfx";
#[cfg(test)]
pub(crate) const JS_SHAPES: &str = "FX Constellation - Shapes.jsfx";

/// Les curseurs d'un JSFX que CP Studio garde (ceux de FX Constellation, les
/// effets maison), lus une fois dans leur texte ; `file` : le nom du
/// fichier, avec ou sans `.jsfx`. Vide : pas un des notres.
pub(crate) fn own_sliders(file: &str) -> &'static [Slider] {
    static ALL: OnceLock<Vec<(&'static str, Vec<Slider>)>> = OnceLock::new();
    let all = ALL.get_or_init(|| {
        FILES
            .iter()
            .chain(crate::house::HOUSE.iter())
            .map(|(n, src)| (*n, cp_fxc::jsfx::sliders(src)))
            .collect()
    });
    let f = file.trim();
    all.iter()
        .find(|(n, _)| {
            n.eq_ignore_ascii_case(f)
                || n.strip_suffix(".jsfx")
                    .is_some_and(|b| b.eq_ignore_ascii_case(f))
        })
        .map_or(&[], |(_, s)| s.as_slice())
}

/// Le curseur du parametre `p` d'un JSFX de FX Constellation (numerotes sans
/// trou, un test le verifie).
pub(crate) fn own_slider(file: &str, p: usize) -> Option<&'static Slider> {
    cp_fxc::jsfx::param(own_sliders(file), p, "")
}

/// Le texte d'un JSFX d'apres son identifiant (`fx_ident` : son chemin,
/// entier ou sous le dossier `Effects` ; un JSFX de REAPER n'a souvent pas
/// d'extension).
fn js_text(r: &Reaper, ident: &str) -> Option<String> {
    let id = std::path::Path::new(ident);
    let mut at = Vec::new();
    if id.is_absolute() {
        at.push(id.to_path_buf());
    } else if let Some(res) = r.resource_path() {
        let e = res.join("Effects").join(ident);
        if e.extension().is_none() {
            at.push(e.with_extension("jsfx"));
        }
        at.push(e);
    }
    at.into_iter()
        .filter(|p| p.is_file())
        .find_map(|p| std::fs::read_to_string(p).ok())
}

/// La valeur jouee `v` (normalisee de REAPER) d'un reglage d'un effet
/// interne, posee dans la copie que la vue dessine : `raw` et `norm` comme
/// une lecture les aurait donnes (CP Source : 0..1 ; le sequenceur : les
/// unites de son curseur ; une enveloppe des notes : des secondes, et la
/// position du bouton). Vrai si la copie a change.
pub(crate) fn put_live(kind: FxKind, j: &mut Js, p: usize, v: f64) -> bool {
    if p >= j.raw.len() || p >= j.norm.len() {
        return false;
    }
    let (raw, norm) = match kind {
        FxKind::Source => (v, v),
        FxKind::Seq => match own_slider(JS_SEQ, p).and_then(|s| s.value(v)) {
            Some(raw) => (raw, v),
            None => return false,
        },
        FxKind::Notes if notes::env_of(p).is_some() => {
            let raw = notes::env_from_norm(p, v);
            (raw, notes::env_knob(p, raw))
        }
        // Un reglage de forme : les unites du curseur (lineaire).
        FxKind::Shapes if shapes::modulable(p) => (shapes::raw(p, v), v),
        _ => return false,
    };
    let moved = (j.raw[p] - raw).abs() > 1e-9 || (j.norm[p] - norm).abs() > 1e-9;
    j.raw[p] = raw;
    j.norm[p] = norm;
    moved
}

/// Les curseurs courbes du Sound Gen (lu pour sa conversion) : `:log` (le
/// brut est ln v) et `:sqr` (le brut est signe·√|v|).
pub(crate) fn sg_shape(p: usize) -> u8 {
    match p {
        2 | 7 | 21 | 27 | 42 => 1,
        11 | 12 | 14 | 47 | 59 | 60 | 62 | 64 | 65 | 67 | 69 | 70 | 72 | 74 | 75 | 77 | 78 | 80
        | 81 | 83 | 84 => 2,
        _ => 0,
    }
}

fn unshape(shape: u8, v: f64) -> f64 {
    match shape {
        1 => v.exp(),
        2 => v * v.abs(),
        _ => v,
    }
}

/// L'inverse de [`unshape`] : la valeur qu'on ecrit pour `v` (unites du
/// JSFX).
pub(crate) fn reshape(shape: u8, v: f64) -> f64 {
    match shape {
        1 => v.max(1e-12).ln(),
        2 => v.signum() * v.abs().sqrt(),
        _ => v,
    }
}

fn parse(s: Option<String>) -> Option<f64> {
    s.and_then(|v| v.trim().parse::<f64>().ok())
}

/// Le nom d'un effet interne dont les reglages se menent, tel que l'onglet
/// Links le dit (« Shape · Source ») ; aucun : ce n'est pas une destination
/// cachee (un effet de l'utilisateur a sa rangee).
/// Le format d'un effet tel que REAPER le prefixe (« VST3: Pro-Q 3 » :
/// « VST3 ») ; vide sans prefixe.
pub(crate) fn fx_format(full: &str) -> String {
    match full.split_once(": ") {
        Some((pre, _)) if pre.len() <= 6 && !pre.contains(' ') => {
            let p = pre.trim_end_matches('i');
            match p {
                "JS" | "VST" | "VST3" | "CLAP" | "AU" | "DX" | "LV2" => p.to_string(),
                _ => pre.to_string(),
            }
        }
        _ => String::new(),
    }
}

fn inner_name(k: FxKind) -> Option<&'static str> {
    match k {
        FxKind::Source => Some("Source"),
        FxKind::SoundGen => Some("Sound Gen"),
        FxKind::Seq => Some("Sequencer"),
        FxKind::Bank => Some("Modulators"),
        FxKind::Shapes => Some("Shapes"),
        FxKind::Bridge => Some("Macros"),
        // Les reglages des enveloppes ENV 1-4.
        FxKind::Notes => Some("Envelopes"),
        FxKind::Mix | FxKind::Keys | FxKind::Protected | FxKind::User => None,
    }
}

/// Un lien tel qu'il est dans REAPER.
#[derive(Clone, Debug, Default)]
pub(crate) struct Cur {
    active: bool,
    effect: i32,
    param: i32,
    msg: i32,
    msg2: i32,
    offset: f64,
    scale: f64,
    baseline: f64,
    mod_active: bool,
}

impl Cur {
    pub(crate) fn active(&self) -> bool {
        self.active
    }

    /// L'effet et le curseur qu'il lit (-100 : un CC).
    pub(crate) fn at(&self) -> (i32, i32) {
        (self.effect, self.param)
    }
}

impl App {
    fn fxc_tk(&self) -> Option<Tk> {
        self.fxc.tk.filter(|&t| self.r.xc_guid(t).is_some())
    }

    // -----------------------------------------------------------------------
    // La chaine
    // -----------------------------------------------------------------------

    pub(crate) fn fxc_quick_sig(&self, t: Tk) -> String {
        let n = self.r.xc_fx_count(t);
        let mut s = format!("{n};");
        for i in 0..n {
            s.push_str(&self.r.xc_fx_guid(t, i).unwrap_or_default());
            s.push('|');
            s.push_str(&self.r.xc_fx_name(t, i));
            s.push(';');
        }
        s
    }

    /// Relit la chaine de la piste (effets, genres, parametres, pools).
    pub(crate) fn fxc_scan_chain(&mut self) {
        let Some(t) = self.fxc_tk() else {
            self.fxc.chain = Chain::default();
            self.fxc.rows.clear();
            self.fxc.inner_rows.clear();
            return;
        };
        let r = self.r;
        let n = r.xc_fx_count(t);
        let before = self.fxc.chain.fx.len();
        let mut fx = Vec::with_capacity(n);
        for i in 0..n {
            let name = r.xc_fx_name(t, i);
            fx.push(ChainFx {
                guid: r.xc_fx_guid(t, i).unwrap_or_default(),
                kind: Some(fx_kind(&name)),
                nparams: r.xc_param_count(t, i),
                name,
            });
        }
        let detached: Vec<String> = r
            .xc_track_ext(t, keys::DETACHED)
            .unwrap_or_default()
            .split_whitespace()
            .map(str::to_string)
            .collect();
        let _ = before;
        self.fxc.sig = self.fxc_quick_sig(t);
        self.fxc.chain = Chain { fx };
        self.fxc.kept = self.fxc_kept_on(t);
        // Les rangees : les effets de l'utilisateur.
        let mut rows = Vec::new();
        for (i, f) in self.fxc.chain.fx.clone().iter().enumerate() {
            if f.kind != Some(FxKind::User) {
                continue;
            }
            let key = self.fxc_param_names(t, i, f);
            let names = &self.fxc.names[&key];
            let tail = f.nparams.saturating_sub(3);
            let words = &self.fxc.hide_words;
            let show_hidden = self.fxc.show_hidden;
            let model = &self.fxc.t;
            let mut hidden = 0usize;
            let house = f.name.contains("(FX Constellation)");
            // Les vu-metres d'un effet maison : lus a l'image, jamais des
            // rangees. La cle (`cp_fxc::key`) est a la tranche de la Session.
            let meters: Vec<(usize, f64)> = if house {
                names
                    .iter()
                    .enumerate()
                    .filter(|(_, (nm, _))| {
                        nm.to_lowercase().contains("(meter)") && !cp_fxc::key::is_key(nm)
                    })
                    .map(|(k, _)| (k, 0.0))
                    .collect()
            } else {
                Vec::new()
            };
            let params = names
                .iter()
                .enumerate()
                .filter(|(k, (nm, _))| {
                    // Les parametres que REAPER ajoute a tout effet, les
                    // vu-metres, et la cle d'un effet maison.
                    !(*k >= tail && matches!(nm.as_str(), "Bypass" | "Wet" | "Delta"))
                        && !nm.to_lowercase().contains("(meter)")
                        && !(house && cp_fxc::key::is_key(nm))
                })
                .filter(|(k, (nm, _))| {
                    // Un mot cache retire le parametre (jamais un suivi).
                    if show_hidden || !words.iter().any(|w| nm.contains(w.as_str())) {
                        return true;
                    }
                    let kept = model
                        .params
                        .get(&pkey(&f.guid, *k))
                        .is_some_and(|p| p.sel || !p.srcs.is_empty());
                    if !kept {
                        hidden += 1;
                    }
                    kept
                })
                .map(|(k, (nm, steps))| ParamRow {
                    key: pkey(&f.guid, k),
                    index: k,
                    name: nm.clone(),
                    live: 0.0,
                    text: String::new(),
                    steps: *steps,
                })
                .collect();
            rows.push(FxRow {
                guid: f.guid.clone(),
                name: short_fx_name(&f.name),
                enabled: r.xc_fx_enabled(t, i),
                detached: detached.contains(&f.guid),
                pin: self.fxc_pin_of(t, &f.guid),
                params,
                hidden,
                // Un effet maison : « CP - Filter (FX Constellation) ».
                house,
                format: fx_format(&f.name),
                meters,
                spec: None,
                tile: None,
                marks: cp_fxc::house::Kind::of_name(&f.name)
                    .filter(|_| house)
                    .and_then(|k| crate::fxquick::marks_of(&self.fxb.st, k)),
            });
        }
        self.fxc.rows = rows;
        // Les effets internes dont les reglages se menent (CP Source...) :
        // aucune liste ne les montre, mais leurs reglages se nomment
        // (l'onglet Links, ce qu'un slot mene, l'en-tete d'un menu).
        let mut inner = Vec::new();
        for (i, f) in self.fxc.chain.fx.clone().iter().enumerate() {
            let Some(name) = f.kind.and_then(inner_name) else {
                continue;
            };
            let key = self.fxc_param_names(t, i, f);
            let params = self.fxc.names[&key]
                .iter()
                .enumerate()
                .map(|(k, (nm, steps))| ParamRow {
                    key: pkey(&f.guid, k),
                    index: k,
                    name: nm.clone(),
                    live: 0.0,
                    text: String::new(),
                    steps: *steps,
                })
                .collect();
            inner.push(FxRow {
                guid: f.guid.clone(),
                name: name.to_string(),
                enabled: r.xc_fx_enabled(t, i),
                detached: false,
                pin: Default::default(),
                params,
                hidden: 0,
                house: false,
                format: String::new(),
                meters: Vec::new(),
                spec: None,
                tile: None,
                marks: None,
            });
        }
        self.fxc.inner_rows = inner;
        self.fxc_batch_show();
        // Le modele oublie les effets partis.
        let alive: Vec<String> = self.fxc.chain.fx.iter().map(|f| f.guid.clone()).collect();
        self.fxc.t.prune(&|g| alive.iter().any(|a| a == g));
        self.fxc_calm_mailboxes();
        self.fxc_read_values(true);
        self.fxc.view.mark();
    }

    /// Les boites aux lettres de CP Source ne se suivent jamais (un reste du
    /// temps ou elle etait listee et tiree par ROLL) : calmees dans le
    /// modele, leur lien se relache a la passe suivante.
    pub(crate) fn fxc_calm_mailboxes(&mut self) {
        let Some(g) = self
            .fxc
            .chain
            .find(FxKind::Source)
            .and_then(|i| self.fxc.chain.fx.get(i))
            .map(|f| f.guid.clone())
        else {
            return;
        };
        if self.fxc.t.calm_source_mailboxes(&g) > 0 {
            self.fxc.dirty_at = Some(std::time::Instant::now());
            self.fxc.links_dirty = true;
        }
    }

    /// Les noms des parametres de l'effet `i` (et s'ils sont des
    /// interrupteurs), lus une fois par effet : la cle de `fxc.names`.
    fn fxc_param_names(&mut self, t: Tk, i: usize, f: &ChainFx) -> (String, usize) {
        let key = (f.guid.clone(), f.nparams);
        if !self.fxc.names.contains_key(&key) {
            let r = self.r;
            let v = (0..f.nparams)
                .map(|k| {
                    let steps = if r.xc_is_toggle(t, i, k) { 2 } else { 0 };
                    (r.xc_param_name(t, i, k), steps)
                })
                .collect();
            self.fxc.names.insert(key.clone(), v);
        }
        key
    }

    /// Le defaut normalise du parametre `p` d'un JSFX de la chaine : celui de
    /// son curseur, que l'interface de REAPER remet (son fichier, lu une fois
    /// par session ; sinon le texte que CP Studio garde des siens). Aucun :
    /// pas un JSFX, un parametre que REAPER ajoute (Wet, Bypass), une forme
    /// de curseur dont la loi n'est pas connue.
    pub(crate) fn fxc_js_default(&mut self, t: Tk, fx: usize, p: usize) -> Option<f64> {
        let r = self.r;
        let ty = r.xc_cfg(t, fx, "fx_type").unwrap_or_default();
        if !ty.trim().to_ascii_uppercase().starts_with("JS") {
            return None;
        }
        let ident = r.xc_cfg(t, fx, "fx_ident")?;
        if !self.fxc.js_sliders.contains_key(&ident) {
            let base = ident.rsplit(['/', '\\']).next().unwrap_or(&ident);
            let sl = js_text(&r, &ident)
                .map(|s| cp_fxc::jsfx::sliders(&s))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| own_sliders(base).to_vec());
            if self.fxc.js_sliders.len() >= 64 {
                self.fxc.js_sliders.clear();
            }
            self.fxc.js_sliders.insert(ident.clone(), sl);
        }
        let name = r.xc_param_name(t, fx, p);
        cp_fxc::jsfx::param(self.fxc.js_sliders.get(&ident)?, p, &name)?.norm_default()
    }

    // -----------------------------------------------------------------------
    // Les valeurs
    // -----------------------------------------------------------------------

    pub(crate) fn fxc_read_js(
        &self,
        t: Tk,
        fx: usize,
        shaped: bool,
        full: bool,
        prev: Option<&Js>,
        outs: &[usize],
    ) -> Js {
        let r = self.r;
        let np = r.xc_param_count(t, fx);
        let mut j = prev.cloned().unwrap_or_default();
        if j.raw.len() != np {
            j.raw = vec![0.0; np];
            j.norm = vec![0.0; np];
        }
        j.enabled = r.xc_fx_enabled(t, fx);
        let read = |p: usize, j: &mut Js| {
            let (v, _, _) = r.xc_get_raw(t, fx, p);
            j.raw[p] = if shaped { unshape(sg_shape(p), v) } else { v };
            j.norm[p] = r.xc_get(t, fx, p);
        };
        if full {
            for p in 0..np {
                read(p, &mut j);
            }
        } else {
            for &p in outs {
                if p < np {
                    read(p, &mut j);
                }
            }
        }
        j
    }

    /// CP Source : chaque reglage va de 0 a 1 (le brut est le normalise).
    /// `outs` : ses sorties seules (`cp_source::OUTPUTS`, a chaque image),
    /// sinon tout le reste (au battement) ; une premiere lecture prend tout.
    /// Ses reglages a elle seulement (`source_knows`).
    pub(crate) fn fxc_read_source(&self, t: Tk, fx: usize, prev: Option<&Js>, outs: bool) -> Js {
        let r = self.r;
        let last = cp_source::N_PARAMS - 1;
        let own = match crate::fxc_source::source_knows(&r, t, fx, last) {
            true => cp_source::N_PARAMS,
            false => cp_source::modu::END,
        };
        let np = r.xc_param_count(t, fx).min(own);
        let mut j = prev.cloned().unwrap_or_default();
        let all = j.raw.len() != np;
        if all {
            j.raw = vec![0.0; np];
            j.norm = vec![0.0; np];
        }
        if all || !outs {
            j.enabled = r.xc_fx_enabled(t, fx);
        }
        for p in 0..np {
            if all || cp_source::is_output(p) == outs {
                let v = r.xc_get(t, fx, p);
                j.raw[p] = v;
                j.norm[p] = v;
            }
        }
        j
    }

    /// Le JSFX Notes : ses curseurs bruts (secondes pour les enveloppes) et
    /// la position de chaque bouton (`notes::env_knob` : la loi de CP Source
    /// pour les temps, sinon le normalise de REAPER). `full` : tout, sinon
    /// ses sorties seules (les sources de note, les enveloppes).
    pub(crate) fn fxc_read_notes(&self, t: Tk, fx: usize, prev: Option<&Js>, full: bool) -> Js {
        let r = self.r;
        let np = r.xc_param_count(t, fx);
        let mut j = prev.cloned().unwrap_or_default();
        let all = full || j.raw.len() != np;
        if j.raw.len() != np {
            j.raw = vec![0.0; np];
            j.norm = vec![0.0; np];
        }
        if all {
            j.enabled = r.xc_fx_enabled(t, fx);
        }
        let read = |p: usize, j: &mut Js| {
            let v = r.xc_get_raw(t, fx, p).0;
            j.raw[p] = v;
            j.norm[p] = if notes::env_of(p).is_some() {
                notes::env_knob(p, v)
            } else {
                r.xc_get(t, fx, p)
            };
        };
        if all {
            for p in 0..np {
                read(p, &mut j);
            }
        } else {
            for p in (0..4).chain(notes::ENV_OUT).filter(|&p| p < np) {
                read(p, &mut j);
            }
        }
        j
    }

    /// La forme du son de chaque couche de CP Source : son chemin est dans la
    /// boite aux lettres que le plugin a lue (`slot_<n>.txt`), relu quand la
    /// boite ou le nom du son change ; le WAV se lit une fois par chemin
    /// (jamais a l'image).
    fn fxc_update_waves(&mut self, t: Tk, sfx: Option<usize>) {
        use cp_source::mailbox;
        for l in 0..cp_source::LAYERS {
            let name = self.fxc.source_samples[l].clone();
            let slot = match sfx {
                Some(fx) if !name.is_empty() => {
                    mailbox::slot_of(self.r.xc_get(t, fx, mailbox::PARAMS[l]))
                }
                _ => 0,
            };
            let key = format!("{slot}|{name}");
            if key == self.fxc.source_paths[l] {
                continue;
            }
            self.fxc.source_paths[l] = key;
            // Une boite `NONE` (Init) n'est pas un chemin.
            let path = if slot == 0 {
                String::new()
            } else {
                std::fs::read_to_string(mailbox::path(slot))
                    .ok()
                    .and_then(|s| mailbox::request(&s).map(str::to_string))
                    .unwrap_or_default()
            };
            let wave = if path.is_empty() {
                Vec::new()
            } else if let Some(w) = self.fxc.wave_cache.get(&path) {
                w.clone()
            } else {
                let w = crate::fxc_source::wave_peaks(&path);
                if self.fxc.wave_cache.len() >= 32 {
                    self.fxc.wave_cache.clear();
                }
                self.fxc.wave_cache.insert(path, w.clone());
                w
            };
            if wave != self.fxc.source_waves[l] {
                self.fxc.source_waves[l] = wave;
                self.fxc.view.mark();
            }
        }
    }

    /// Lit ce que la vue montre ; `full` : tout (sinon les sorties seules).
    /// La vue n'est marquee que si quelque chose a change (une automation,
    /// un reglage fait ailleurs, une source qui bouge).
    pub(crate) fn fxc_read_values(&mut self, full: bool) {
        let Some(t) = self.fxc_tk() else { return };
        let r = self.r;
        let chain = self.fxc.chain.clone();
        let before = (
            self.fxc.shapes.clone(),
            self.fxc.sg.clone(),
            self.fxc.seq.clone(),
            self.fxc.macros,
            self.fxc.source.clone(),
            self.fxc.source_samples.clone(),
            self.fxc.notes.clone(),
        );
        // Les formes : tout au battement entier, les sorties sinon.
        self.fxc_read_shapes(full);
        // L'ampli dessine de CP Source, son preset, le tempo (une annulation
        // les change sans le dire).
        if full {
            self.fxc_amp_read();
        }
        self.fxc.sg = chain.find(FxKind::SoundGen).map(|fx| {
            let prev = self.fxc.sg.take();
            let f = full || prev.is_none();
            self.fxc_read_js(t, fx, true, f, prev.as_ref(), &SG_OUTS)
        });
        self.fxc.seq = chain.find(FxKind::Seq).map(|fx| {
            let prev = self.fxc.seq.take();
            let f = full || prev.is_none();
            let mut j = self.fxc_read_js(t, fx, false, f, prev.as_ref(), &SEQ_OUTS);
            if f {
                self.fxc_seq_shared(&mut j);
            }
            j
        });
        // CP Source : ses reglages (0..1) au battement (ses sorties a chaque
        // image) et le nom de son son.
        let sfx = chain.find(FxKind::Source);
        self.fxc.source = sfx.map(|fx| {
            let prev = self.fxc.source.take();
            self.fxc_read_source(t, fx, prev.as_ref(), false)
        });
        // Le nom du son de chaque couche (le plugin le dit par le texte de sa
        // boite aux lettres).
        self.fxc.source_samples = std::array::from_fn(|l| {
            sfx.map(|fx| r.xc_format(t, fx, cp_source::mailbox::PARAMS[l]))
                .filter(|s| s != "-")
                .unwrap_or_default()
        });
        self.fxc_update_waves(t, sfx);
        // Le JSFX Notes : ses sources de note et ses enveloppes ENV 1-4.
        self.fxc.notes = chain.find(FxKind::Notes).map(|fx| {
            let prev = self.fxc.notes.take();
            self.fxc_read_notes(t, fx, prev.as_ref(), true)
        });
        // Les macros et la position du pad.
        if let Some(bfx) = chain.find(FxKind::Bridge) {
            for (n, m) in self.fxc.macros.iter_mut().enumerate() {
                *m = r.xc_get_raw(t, bfx, bridge::MACRO_IN + n).0;
            }
        }
        let moved = self.fxc_collect_src(t);
        // Un reglage interne mene garde sa valeur calculee a l'image (la
        // lecture de REAPER, d'un bloc audio passe, la ferait sauter a
        // chaque battement).
        self.fxc_relive_inner();
        let mut changed = before
            != (
                self.fxc.shapes.clone(),
                self.fxc.sg.clone(),
                self.fxc.seq.clone(),
                self.fxc.macros,
                self.fxc.source.clone(),
                self.fxc.source_samples.clone(),
                self.fxc.notes.clone(),
            );
        changed |= moved;
        // Les parametres : la valeur jouee.
        // Les rangees a l'ecran et les parametres suivis souvent ; les
        // autres une fois par seconde (une chaine peut en avoir des
        // milliers).
        let visible: std::collections::HashSet<&str> = self
            .fxc
            .view
            .items()
            .iter()
            .filter_map(|i| match &i.ctl {
                cp_fxcview::Ctl::Knob(k) => Some(k.as_str()),
                _ => None,
            })
            .collect();
        // Les devices maison montres (leur affichage) : tous leurs
        // parametres a l'image (l'affichage les dessine tous), et leurs
        // vu-metres.
        let devices: std::collections::HashSet<&str> = self
            .fxc
            .view
            .items()
            .iter()
            .filter_map(|i| match &i.ctl {
                cp_fxcview::Ctl::DevBand(g) => Some(g.as_str()),
                _ => None,
            })
            .collect();
        let text_tick = full || self.fxc.ticks % 10 == 0;
        let all = full || self.fxc.ticks % 30 == 0;
        let dests: std::collections::HashSet<(usize, usize)> = self
            .fxc
            .plan
            .links
            .iter()
            .map(|l| (l.fx, l.param))
            .collect();
        // La valeur de chaque parametre a sa premiere vue (le defaut d'un
        // effet qui ne dit pas le sien) : gardee d'une piste a l'autre, bornee.
        if self.fxc.scan.len() > 200_000 {
            self.fxc.scan.clear();
        }
        let mut rows = std::mem::take(&mut self.fxc.rows);
        for row in rows.iter_mut() {
            let Some(fx) = chain.index_of(&row.guid) else {
                continue;
            };
            let en = r.xc_fx_enabled(t, fx);
            changed |= en != row.enabled;
            row.enabled = en;
            let device = devices.contains(row.guid.as_str());
            if device && !row.meters.is_empty() {
                let kind = cp_fxc::house::Kind::of_name(&row.name);
                let mut seen = self.fxc.alive.get(&row.guid).copied();
                let vals = crate::fxwin::read_meters(&r, (t, fx), kind, &row.meters, &mut seen);
                if let Some(e) = seen {
                    self.fxc.alive.insert(row.guid.clone(), e);
                }
                if vals != row.meters {
                    row.meters = vals;
                    changed = true;
                }
            }
            for p in row.params.iter_mut() {
                let tracked = self.fxc.t.params.get(&p.key).is_some_and(|s| s.sel);
                let shown = visible.contains(p.key.as_str()) || device;
                if !(all || tracked || shown) {
                    continue;
                }
                let text_too = text_tick && (shown || full);
                let read = r.xc_get(t, fx, p.index);
                self.fxc.scan.entry(p.key.clone()).or_insert(read);
                let live = self.fxc_live(&p.key, read, dests.contains(&(fx, p.index)));
                changed |= (live - p.live).abs() > 1e-6;
                p.live = live;
                if text_too {
                    let text = r
                        .xc_format_at(t, fx, p.index, p.live)
                        .unwrap_or_else(|| r.xc_format(t, fx, p.index));
                    if text != p.text {
                        p.text = text;
                        changed = true;
                    }
                }
            }
        }
        self.fxc.rows = rows;
        if changed {
            self.fxc.view.mark();
        }
    }

    /// Une source lue hors d'une image, lissee comme les autres.
    fn fxc_src_feed(&mut self, k: i32, raw: f64) {
        let now = self.fxc.smooth.now();
        let v = self.fxc.smooth.feed(k, raw, now, false);
        self.fxc.src.insert(k, v);
    }

    /// Les sources, vives, depuis ce qui vient d'etre lu (et le bridge, les
    /// notes) ; vrai si l'une a bouge.
    fn fxc_collect_src(&mut self, t: Tk) -> bool {
        let r = self.r;
        let chain = &self.fxc.chain;
        let mut src = BTreeMap::new();
        // Les formes allumees : leur sortie, et leur tete (lissee pour
        // l'ecran, comme une phase : elle reboucle).
        let mut heads = BTreeMap::new();
        if let Some(j) = &self.fxc.shapes {
            let now = self.fxc.smooth.now();
            for n in 1..=shapes::SLOTS {
                if j.r(shapes::p(n, shapes::Field::On)) < 0.5 {
                    continue;
                }
                let code = shapes::code(n);
                src.insert(code, j.r(shapes::out(n)));
                let ph = j.r(shapes::p(n, shapes::Field::Phase));
                heads.insert(code, self.fxc.smooth.feed(PHASE_KEY + code, ph, now, true));
            }
        }
        if heads != self.fxc.heads {
            self.fxc.heads = heads;
        }
        // Les enveloppes ENV 1-4 : le JSFX Notes ; un Sound Gen d'avant les
        // porte tant que la piste n'a pas de JSFX Notes a enveloppes.
        let env_notes = self.fxc.notes.as_ref().filter(|j| j.has(notes::ENV_OUT[3]));
        if let Some(j) = env_notes {
            for (i, p) in notes::ENV_OUT.iter().enumerate() {
                src.insert(201 + i as i32, j.r(*p));
            }
        } else if let Some(j) = &self.fxc.sg {
            for (i, p) in sg::ENV_OUT.iter().enumerate() {
                src.insert(201 + i as i32, j.r(*p));
            }
        }
        if let Some(j) = &self.fxc.seq {
            src.insert(221, j.r(seq::MOD_OUT[0]));
            src.insert(222, j.r(seq::MOD_OUT[1]));
        }
        if let Some(bfx) = chain.find(FxKind::Bridge) {
            for n in 0..8 {
                src.insert(
                    211 + n as i32,
                    r.xc_get_raw(t, bfx, bridge::MACRO_OUT + n).0,
                );
            }
            src.insert(-1, r.xc_get_raw(t, bfx, bridge::X_OUT).0);
            src.insert(-2, r.xc_get_raw(t, bfx, bridge::Y_OUT).0);
        }
        if let Some(j) = &self.fxc.notes {
            for k in 0..4 {
                src.insert(231 + k as i32, j.r(k));
            }
        }
        // Lissees pour l'ecran (la position du pad reste celle du modele).
        let now = self.fxc.smooth.now();
        for (k, v) in src.iter_mut() {
            if !matches!(*k, -2..=-1) {
                *v = self.fxc.smooth.feed(*k, *v, now, false);
            }
        }
        let moved = src.len() != self.fxc.src.len()
            || src
                .iter()
                .zip(self.fxc.src.iter())
                .any(|((ka, a), (kb, b))| ka != kb || (a - b).abs() > 1e-6);
        self.fxc.src = src;
        moved
    }

    /// Une image : les sorties des sources seules (LFO, banque globale,
    /// enveloppes du Sound Gen, sequenceur, macros, notes), puis les valeurs
    /// jouees qu'elles menent. Le battement (30 Hz) relit le reste ; les
    /// sources bougent a la cadence de l'ecran, comme pendant un geste.
    pub(crate) fn fxc_frame_sources(&mut self) {
        let Some(t) = self.fxc_tk() else { return };
        self.fxc_eq_spec();
        self.fxc_read_shapes(false);
        if let Some(fx) = self.fxc.chain.find(FxKind::SoundGen) {
            let prev = self.fxc.sg.take();
            let full = prev.is_none();
            self.fxc.sg = Some(self.fxc_read_js(t, fx, true, full, prev.as_ref(), &SG_OUTS));
        }
        if let Some(fx) = self.fxc.chain.find(FxKind::Seq) {
            let prev = self.fxc.seq.take();
            let full = prev.is_none();
            let mut j = self.fxc_read_js(t, fx, false, full, prev.as_ref(), &SEQ_OUTS);
            if full {
                self.fxc_seq_shared(&mut j);
            }
            // La tete de la ligne CHORDS glisse, au pixel.
            if prev.is_some_and(|p| self.fxc.view.chord_moves(&p, &j)) {
                self.fxc.view.mark();
            }
            self.fxc.seq = Some(j);
            self.chords_frame();
        }
        if let Some(fx) = self.fxc.chain.find(FxKind::Notes) {
            let prev = self.fxc.notes.take();
            self.fxc.notes = Some(self.fxc_read_notes(t, fx, prev.as_ref(), false));
        }
        // CP Source : ses sorties (les voix qui sonnent, l'enveloppe d'ampli)
        // allument PLAY et la ligne de l'AMP.
        if let Some(fx) = self.fxc.chain.find(FxKind::Source) {
            let outs = |j: &Js| cp_source::OUTPUTS.map(|p| j.n(p));
            let before = self.fxc.source.as_ref().map(outs);
            let prev = self.fxc.source.take();
            let j = self.fxc_read_source(t, fx, prev.as_ref(), true);
            let moved = before.is_none_or(|b| {
                b.iter()
                    .zip(outs(&j).iter())
                    .any(|(a, c)| (a - c).abs() > 1e-4)
            });
            self.fxc.source = Some(j);
            if moved {
                self.fxc.view.mark();
            }
        }
        if self.fxc_collect_src(t) {
            self.fxc_relive();
            self.fxc.view.mark();
        }
        // Les reglages des effets internes que des sources menent : leur
        // valeur jouee, a chaque image (une base tournee a la main s'y voit
        // aussi tout de suite).
        if self.fxc_relive_inner() {
            self.fxc.view.mark();
        }
        // PATCH : le vu-metre de OUT (un pas d'un demi-dB suffit a
        // repeindre).
        if self.fxc.view.patch_on() {
            let pk = self.r.track_peak(&self.fxc.guid);
            let db = |v: f32| (20.0 * v.max(1e-6).log10() * 2.0).round();
            if db(pk) != db(self.fxc.peak) {
                self.fxc.view.mark();
            }
            self.fxc.peak = pk;
        }
    }

    /// Ce qui entre dans l'EQ 3 montre (le premier), derriere sa courbe.
    pub(crate) fn fxc_eq_spec(&mut self) {
        let eq = |f: &&cp_fxcview::FxRow| {
            cp_fxc::house::Kind::of_name(&f.name) == Some(cp_fxc::house::Kind::Eq3)
        };
        self.fxc.eq_live = false;
        if !self.fxc.rows.iter().any(|f| eq(&f)) {
            return;
        }
        let shown = |g: &str| {
            self.fxc.view.items().iter().any(|i| {
                matches!(&i.ctl, cp_fxcview::Ctl::DevBand(d) if d == g)
                    && matches!(i.look, cp_fxcview::Look::Device { small: false, .. })
            })
        };
        let mut rows = self.fxc.rows.iter().filter(eq);
        let first = rows.find(|f| shown(&f.guid)).map(|f| f.guid.clone());
        let mut spec = None;
        let at = first.as_ref().and_then(|g| self.fxc.chain.index_of(g));
        if let (Some(g), Some(at)) = (&first, at) {
            let track = self.fxc.guid.clone();
            (spec, self.fxc.eq_live) = self.mini_eq(&track, g, at);
        }
        for f in &mut self.fxc.rows {
            let s = spec.as_ref().filter(|_| first.as_ref() == Some(&f.guid));
            if f.spec.as_ref().map(std::sync::Arc::as_ptr) != s.map(std::sync::Arc::as_ptr) {
                f.spec = s.cloned();
                self.fxc.view.mark();
            }
        }
    }

    /// Quelque chose de la fenetre peut-il bouger seul (une source posee, le
    /// pad qui marche) ? Les images tournent alors sans arret.
    pub(crate) fn fxc_moving(&self) -> bool {
        let c = &self.fxc.chain;
        // PATCH : le vu-metre de OUT bouge tant que la piste sonne.
        (self.fxc.view.patch_on() && self.fxc.peak > 1e-4)
            || self.fxc.eq_live
            || self.fxc_animating()
            || !self.fxc.heads.is_empty()
            || c.find(FxKind::SoundGen).is_some()
            || c.find(FxKind::Source).is_some()
            || c.find(FxKind::Seq).is_some()
            || c.find(FxKind::Notes).is_some()
            || c.find(FxKind::Bridge).is_some() && !self.fxc.plan.links.is_empty()
    }

    /// Relit un seul effet interne (le geste qui le regle tourne a la
    /// cadence de la souris : pas toute la chaine a chaque mouvement).
    pub(crate) fn fxc_refresh_js(&mut self, kind: FxKind) {
        let Some(t) = self.fxc_tk() else { return };
        let Some(fx) = self.fxc.chain.find(kind) else {
            return;
        };
        match kind {
            FxKind::SoundGen => {
                let prev = self.fxc.sg.take();
                let j = self.fxc_read_js(t, fx, true, true, prev.as_ref(), &SG_OUTS);
                for (i, p) in sg::ENV_OUT.iter().enumerate() {
                    self.fxc_src_feed(201 + i as i32, j.r(*p));
                }
                self.fxc.sg = Some(j);
            }
            FxKind::Seq => {
                let prev = self.fxc.seq.take();
                let mut j = self.fxc_read_js(t, fx, false, true, prev.as_ref(), &SEQ_OUTS);
                self.fxc_seq_shared(&mut j);
                self.fxc_src_feed(221, j.r(seq::MOD_OUT[0]));
                self.fxc_src_feed(222, j.r(seq::MOD_OUT[1]));
                self.fxc.seq = Some(j);
            }
            FxKind::Shapes => {
                let _ = fx;
                self.fxc_read_shapes(true);
                self.fxc_collect_src(t);
                self.mods_refresh_rows();
            }
            FxKind::Notes => {
                let prev = self.fxc.notes.take();
                let j = self.fxc_read_notes(t, fx, prev.as_ref(), true);
                if j.has(notes::ENV_OUT[3]) {
                    for (i, p) in notes::ENV_OUT.iter().enumerate() {
                        self.fxc_src_feed(201 + i as i32, j.r(*p));
                    }
                }
                self.fxc.notes = Some(j);
            }
            FxKind::Source => {
                let prev = self.fxc.source.take();
                self.fxc.source = Some(self.fxc_read_source(t, fx, prev.as_ref(), false));
            }
            _ => {}
        }
        // Ce que des sources menent reste a sa valeur jouee.
        self.fxc_relive_inner();
        self.fxc.view.mark();
    }

    /// Le pad bouge-t-il sans la souris (marche, figure, axe mene, pad
    /// lisse qui rattrape) ?
    pub(crate) fn fxc_animating(&self) -> bool {
        let p = &self.fxc.t.pad;
        (p.nav_on && p.nav != Nav::Manual && !p.granular)
            || self.fxc.plan.pad_link_x
            || self.fxc.plan.pad_link_y
            || self.fxc.pad_target.is_some()
    }

    /// Une image de l'ecran : ce qui bouge seul (le pad en marche, lu sur le
    /// bridge ; le pad lisse) avance d'une image, et les boutons qu'il mene
    /// suivent. Rend vrai tant que ca bouge.
    pub(crate) fn fxc_animate(&mut self) -> bool {
        let now = std::time::Instant::now();
        let dt = self
            .fxc
            .last_frame
            .map_or(1.0 / 60.0, |t| (now - t).as_secs_f64())
            .clamp(0.001, 0.05);
        self.fxc.last_frame = Some(now);
        if !self.fxc_animating() {
            self.fxc.last_frame = None;
            return false;
        }
        let Some(t) = self.fxc_tk() else {
            return false;
        };
        let mut moved = false;
        // Le pad lisse rattrape la souris, au pas de l'image.
        if let Some(tg) = self.fxc.pad_target {
            let (lx, ly) = (self.fxc.plan.pad_link_x, self.fxc.plan.pad_link_y);
            let p = &self.fxc.t.pad;
            if (lx && ly) || p.granular || p.smooth <= 0.0 {
                self.fxc.pad_target = None;
            } else {
                let (x, y) = cp_fxc::pad::smooth_step((p.x, p.y), tg, p, dt);
                self.fxc_pad_to(x, y);
                let ex = if lx { 0.0 } else { (x - tg.0).abs() };
                let ey = if ly { 0.0 } else { (y - tg.1).abs() };
                if ex + ey < 0.001 {
                    self.fxc.pad_target = None;
                }
                moved = true;
            }
        }
        // La marche, la figure, un axe mene : la position que joue le
        // bridge (il la calcule dans le fil audio).
        let p = &self.fxc.t.pad;
        let runs = p.nav_on && p.nav != Nav::Manual && !p.granular;
        let (lx, ly) = (self.fxc.plan.pad_link_x, self.fxc.plan.pad_link_y);
        if runs || lx || ly {
            if let Some(b) = self.fxc.chain.find(FxKind::Bridge) {
                let x = self.r.xc_get_raw(t, b, bridge::X_OUT).0.clamp(0.0, 1.0);
                let y = self.r.xc_get_raw(t, b, bridge::Y_OUT).0.clamp(0.0, 1.0);
                let pad = &mut self.fxc.t.pad;
                if (x - pad.x).abs() > 1e-4 || (y - pad.y).abs() > 1e-4 {
                    if runs || lx {
                        pad.x = x;
                    }
                    if runs || ly {
                        pad.y = y;
                    }
                    self.fxc.src.insert(-1, x);
                    self.fxc.src.insert(-2, y);
                    moved = true;
                }
            }
        }
        if moved {
            self.fxc.anim_until = Some(now + std::time::Duration::from_millis(600));
            self.fxc_relive();
            self.fxc.view.mark();
        }
        // Tant que ca bouge (et un peu apres : le bridge n'avance qu'a chaque
        // bloc audio), ou que le pad rattrape la souris.
        self.fxc.pad_target.is_some() || self.fxc.anim_until.is_some_and(|t| now < t)
    }

    /// Les valeurs jouees des parametres a nous, recalculees depuis le
    /// modele (sans relire l'effet) : le pad vient de bouger.
    pub(crate) fn fxc_relive(&mut self) {
        let dests: std::collections::HashSet<(usize, usize)> = self
            .fxc
            .plan
            .links
            .iter()
            .map(|l| (l.fx, l.param))
            .collect();
        let mut rows = std::mem::take(&mut self.fxc.rows);
        for row in rows.iter_mut() {
            let Some(fx) = self.fxc.chain.index_of(&row.guid) else {
                continue;
            };
            for p in row.params.iter_mut() {
                let linked = dests.contains(&(fx, p.index));
                if linked && self.fxc.t.params.get(&p.key).is_some_and(|s| s.sel) {
                    p.live = self.fxc_live(&p.key, p.live, true);
                }
            }
        }
        self.fxc.rows = rows;
    }

    /// Les reglages des effets internes que des sources menent (CP Source,
    /// le sequenceur, les enveloppes des notes, les macros, les reglages d'un
    /// LFO) : leur valeur jouee, recalculee depuis les sources comme celle
    /// des rangees d'EFFECTS ([`App::fxc_live`]), posee dans la copie que la
    /// vue dessine. Seuls les liens du plan vers ces effets sont visites (une
    /// poignee), sans rien relire dans REAPER : c'est le cout d'une image.
    /// Sans cela, ce que la vue tire de ces copies (les dessins des bandes de
    /// la Source, la courbe d'une enveloppe, les valeurs au survol, celles
    /// d'un LFO) n'avancait qu'a la relecture du battement : 30 Hz, 2 Hz pour
    /// le sequenceur et les reglages d'un LFO. Vrai si une valeur a change.
    pub(crate) fn fxc_relive_inner(&mut self) -> bool {
        const KINDS: [FxKind; 5] = [
            FxKind::Source,
            FxKind::Seq,
            FxKind::Notes,
            FxKind::Bridge,
            FxKind::Shapes,
        ];
        if self.fxc.plan.links.is_empty() {
            return false;
        }
        let c = &self.fxc.chain;
        let at = KINDS.map(|k| c.find(k));
        let mut lives: Vec<(FxKind, usize, f64)> = Vec::new();
        for l in &self.fxc.plan.links {
            let Some(k) = at.iter().position(|a| *a == Some(l.fx)) else {
                continue;
            };
            let Some(f) = c.fx.get(l.fx) else {
                continue;
            };
            let key = pkey(&f.guid, l.param);
            if !self.fxc.t.params.get(&key).is_some_and(|ps| ps.sel) {
                continue;
            }
            lives.push((KINDS[k], l.param, self.fxc_live(&key, 0.0, true)));
        }
        let mut moved = false;
        for (kind, p, v) in lives {
            moved |= match kind {
                FxKind::Source => self
                    .fxc
                    .source
                    .as_mut()
                    .is_some_and(|j| put_live(kind, j, p, v)),
                FxKind::Seq => self
                    .fxc
                    .seq
                    .as_mut()
                    .is_some_and(|j| put_live(kind, j, p, v)),
                FxKind::Notes => self
                    .fxc
                    .notes
                    .as_mut()
                    .is_some_and(|j| put_live(kind, j, p, v)),
                FxKind::Bridge => match p.checked_sub(bridge::MACRO_IN).filter(|m| *m < 8) {
                    Some(m) => {
                        let was = std::mem::replace(&mut self.fxc.macros[m], v);
                        (was - v).abs() > 1e-9
                    }
                    None => false,
                },
                FxKind::Shapes => self
                    .fxc
                    .shapes
                    .as_mut()
                    .is_some_and(|j| put_live(kind, j, p, v)),
                _ => false,
            };
        }
        moved
    }

    /// La valeur qu'un parametre joue : un lien rend sa base a
    /// `GetParamNormalized`, la modulation se recalcule depuis ses sources.
    pub(crate) fn fxc_live(&self, key: &str, read: f64, has_link: bool) -> f64 {
        let Some(ps) = self.fxc.t.params.get(key) else {
            return read;
        };
        if !ps.sel {
            return read;
        }
        let pad = &self.fxc.t.pad;
        let g = pad.gesture_range;
        if !has_link {
            return read;
        }
        if ps.srcs.is_empty() {
            return cp_fxc::pad::pad_value(ps.base, ps.span(0, g), ps.x, ps.y, pad);
        }
        let mut sum = 0.0;
        for (i, s) in ps.srcs.iter().enumerate() {
            let Some(v) = self.fxc.src.get(&s.slot) else {
                continue;
            };
            let uni = shapes::slot(s.slot).is_some_and(|n| {
                self.fxc
                    .shapes
                    .as_ref()
                    .is_some_and(|j| j.r(shapes::p(n, shapes::Field::Polarity)) < 0.5)
            });
            let c = s
                .pol
                .map_or(cp_fxc::slots::source_center(s.slot, uni), |p| p.center());
            sum += self.fxc_depth_live(ps.span_eff(i, g), s, g) * (v - c);
        }
        if self.fxc.plan.bus_of.contains_key(key) {
            if !self.fxc.plan.standby.contains(key)
                && !pad.granular
                && (ps.x || ps.y)
                && ps.srcs.len() < 4
            {
                sum += ps.span(0, g) * cp_fxc::pad::pad_delta(ps.x, ps.y, pad);
            }
            sum = sum.clamp(-1.0, 1.0);
        }
        (ps.base + sum).clamp(0.0, 1.0)
    }

    /// La profondeur jouee d'un lien : la sienne, et ce que ses modulateurs
    /// y ajoutent (en profondeur).
    fn fxc_depth_live(&self, base: f64, s: &cp_fxc::model::Src, g: f64) -> f64 {
        if s.off {
            return 0.0;
        }
        let mut d = base;
        for dm in &s.dmods {
            let Some(v) = self.fxc.src.get(&dm.slot) else {
                continue;
            };
            let c = dm
                .pol
                .map_or(cp_fxc::slots::source_center(dm.slot, false), |p| p.center());
            let amt = if dm.off { 0.0 } else { dm.depth * g };
            d += self.fxc_depth_live(amt, dm, g) * (v - c);
        }
        d
    }

    // -----------------------------------------------------------------------
    // La banque globale (piste CP MOD)
    // -----------------------------------------------------------------------

    /// La piste CP MOD et sa banque, si elles existent.
    pub(crate) fn fxc_global_bank(&self) -> Option<(Tk, usize)> {
        let mt = self.r.xc_find_track_named(bank::MOD_TRACK)?;
        let n = self.r.xc_fx_count(mt);
        (0..n)
            .find(|&i| self.r.xc_fx_name(mt, i).contains(bank::MIDI_NAME))
            .map(|i| (mt, i))
    }

    /// Cree la piste CP MOD (cachee, sans envoi au master) et sa banque.
    pub(crate) fn fxc_ensure_global_bank(&mut self) -> Option<(Tk, usize)> {
        if let Some(g) = self.fxc_global_bank() {
            return Some(g);
        }
        let mt = match self.r.xc_find_track_named(bank::MOD_TRACK) {
            Some(t) => t,
            None => {
                let t = self.r.xc_insert_track_end()?;
                self.r.xc_set_track_name(t, bank::MOD_TRACK);
                self.r.xc_set_track_value(t, "B_SHOWINTCP", 0.0);
                self.r.xc_set_track_value(t, "B_SHOWINMIXER", 0.0);
                self.r.xc_set_track_value(t, "B_MAINSEND", 0.0);
                t
            }
        };
        let i = self.fxc_quiet_add(mt, bank::MIDI_ADD, None)?;
        self.fxc_count("global_bank");
        Some((mt, i))
    }

    /// La piste montree recoit la banque globale (un envoi MIDI seul) ; un
    /// envoi neuf fait re-emettre les valeurs.
    pub(crate) fn fxc_ensure_global_send(&mut self) {
        let Some(t) = self.fxc_tk() else { return };
        let Some((mt, fx)) = self.fxc_ensure_global_bank() else {
            return;
        };
        if mt == t {
            return;
        }
        if self.r.xc_ensure_midi_send(mt, t) {
            // Toute ecriture d'un curseur fait re-emettre les 8 valeurs.
            let v = self.r.xc_get_raw(mt, fx, bank::on(1)).0;
            self.r.xc_set_raw(mt, fx, bank::on(1), v);
        }
    }

    // -----------------------------------------------------------------------
    // Poser et retirer un effet interne
    // -----------------------------------------------------------------------

    /// Ajoute un effet sans que sa fenetre ne s'ouvre ; rend sa place.
    pub(crate) fn fxc_quiet_add(&mut self, t: Tk, name: &str, at: Option<usize>) -> Option<usize> {
        let old = self.r.config_int("fxfloat_focus");
        if let Some(v) = old {
            self.r.set_config_int("fxfloat_focus", v & !1);
        }
        let i = self.r.xc_fx_add(t, name, at);
        if let Some(v) = old {
            self.r.set_config_int("fxfloat_focus", v);
        }
        if let Some(i) = i {
            self.r.xc_fx_float(t, i, false);
        }
        i
    }

    /// Les liens de la piste, par GUID (avant de changer la chaine).
    pub(crate) fn fxc_snapshot_links(&self, t: Tk) -> Vec<(String, usize, String)> {
        let r = self.r;
        let n = r.xc_fx_count(t);
        let guids: Vec<String> = (0..n)
            .map(|i| r.xc_fx_guid(t, i).unwrap_or_default())
            .collect();
        let mut out = Vec::new();
        for (i, g) in guids.iter().enumerate() {
            for p in 0..r.xc_param_count(t, i) {
                if r.xc_cfg(t, i, &format!("param.{p}.plink.active"))
                    .as_deref()
                    != Some("1")
                {
                    continue;
                }
                let e = parse(r.xc_cfg(t, i, &format!("param.{p}.plink.effect"))).unwrap_or(-1.0)
                    as i64;
                if e >= 0 && (e as usize) < n {
                    out.push((g.clone(), p, guids[e as usize].clone()));
                }
            }
        }
        out
    }

    pub(crate) fn fxc_repair_links(&self, t: Tk, snap: &[(String, usize, String)]) {
        let r = self.r;
        for (g, p, src) in snap {
            let (Some(i), Some(s)) = (r.xc_fx_index(t, g), r.xc_fx_index(t, src)) else {
                continue;
            };
            let key = format!("param.{p}.plink.effect");
            let cur = parse(r.xc_cfg(t, i, &key)).unwrap_or(-1.0) as i64;
            if cur != s as i64 {
                r.xc_set_cfg(t, i, &key, &s.to_string());
            }
        }
    }

    /// Ajoute un effet interne a la place `at`, les liens recales.
    pub(crate) fn fxc_insert(&mut self, name: &str, at: Option<usize>) -> Option<usize> {
        let t = self.fxc_tk()?;
        let snap = self.fxc_snapshot_links(t);
        let i = self.fxc_quiet_add(t, name, at);
        self.fxc_repair_links(t, &snap);
        self.fxc_scan_chain();
        self.fxc.links_dirty = true;
        i
    }

    /// Retire un effet interne, sauf si quelque chose mourrait avec lui
    /// (une enveloppe, un reglage module, un lien dont il est la source).
    pub(crate) fn fxc_retire(&mut self, fx: usize) -> Result<(), String> {
        let t = self.fxc_tk().ok_or("no track")?;
        let r = self.r;
        let np = r.xc_param_count(t, fx);
        for p in 0..np {
            if r.xc_has_envelope(t, fx, p) {
                return Err("it has automation".into());
            }
            if r.xc_cfg(t, fx, &format!("param.{p}.plink.active"))
                .as_deref()
                == Some("1")
                && fx_kind(&r.xc_fx_name(t, fx)) != FxKind::Mix
            {
                return Err("one of its controls is modulated".into());
            }
        }
        let n = r.xc_fx_count(t);
        for i in (0..n).filter(|&i| i != fx) {
            for p in 0..r.xc_param_count(t, i) {
                if r.xc_cfg(t, i, &format!("param.{p}.plink.active"))
                    .as_deref()
                    == Some("1")
                    && parse(r.xc_cfg(t, i, &format!("param.{p}.plink.effect"))).map(|e| e as i64)
                        == Some(fx as i64)
                {
                    return Err("it drives a link".into());
                }
            }
        }
        let guid = r.xc_fx_guid(t, fx).unwrap_or_default();
        let snap: Vec<_> = self
            .fxc_snapshot_links(t)
            .into_iter()
            .filter(|(g, _, s)| *g != guid && *s != guid)
            .collect();
        // Un instrument qui sonne s'eteint d'abord ; les autres JSFX du
        // systeme n'ont pas de son.
        let gone = match fx_kind(&r.xc_fx_name(t, fx)) {
            FxKind::Source | FxKind::SoundGen => crate::fxc_soft::delete(&r, t, fx),
            _ => r.xc_fx_delete(t, fx),
        };
        if !gone || r.xc_fx_count(t) != n - 1 {
            return Err("REAPER did not remove it".into());
        }
        self.fxc_repair_links(t, &snap);
        self.fxc_scan_chain();
        self.fxc.links_dirty = true;
        Ok(())
    }

    /// Le bridge (le pad et les macros), pose a la fin de la chaine.
    pub(crate) fn fxc_ensure_bridge(&mut self) -> Option<usize> {
        if let Some(i) = self.fxc.chain.find(FxKind::Bridge) {
            // Un bridge d'avant sert tel qu'il est : le pad des 6 curseurs,
            // les macros des 22, le moteur des 31, la zone des 35. Le refaire
            // perdrait ses enveloppes et ses liens.
            return Some(i);
        }
        let t = self.fxc_tk()?;
        let at = self.r.xc_fx_count(t);
        let i = self.fxc_insert(bridge::ADD, Some(at))?;
        // Un bridge neuf : au centre, la zone entiere.
        self.r.xc_set_raw(t, i, bridge::X_POS, self.fxc.t.pad.x);
        self.r.xc_set_raw(t, i, bridge::Y_POS, self.fxc.t.pad.y);
        self.fxc.eng_cache.clear();
        self.fxc_count("bridge");
        Some(i)
    }

    // -----------------------------------------------------------------------
    // L'adoption
    // -----------------------------------------------------------------------

    /// L'unite d'un reglage ([`cp_fxc::links::Unit`]).
    fn fxc_unit(&self, t: Tk, fx: usize, p: usize) -> Unit {
        let (lo, hi, mid) = self.r.xc_span(t, fx, p);
        Unit::new(lo, hi, mid)
    }

    /// ECRIT LA BASE d'un lien, donnee en 0..1. ⚠ Le seul endroit qui
    /// l'ecrive : REAPER l'attend dans l'unite du reglage.
    pub(crate) fn fxc_put_base(&self, t: Tk, fx: usize, p: usize, v: f64) {
        let v = self.fxc_unit(t, fx, p).raw(v);
        self.r.xc_set_cfg(
            t,
            fx,
            &format!("param.{p}.mod.baseline"),
            &format!("{v:.9}"),
        );
    }

    /// La base que porte un lien, en 0..1 ([`cp_fxc::links::exact_base`]).
    pub(crate) fn fxc_base(&self, t: Tk, fx: usize, p: usize) -> Option<f64> {
        let read = parse(self.r.xc_cfg(t, fx, &format!("param.{p}.mod.baseline")))?;
        let f = self.fxc.chain.fx.get(fx).filter(|_| self.fxc.tk == Some(t));
        let k = f.map(|f| pkey(&f.guid, p));
        let k = k.as_ref();
        let model = k.and_then(|k| self.fxc.t.params.get(k)).map(|x| x.base);
        let seen = k.and_then(|k| self.fxc.seen_base.get(k)).copied();
        Some(cp_fxc::links::exact_base(
            read,
            &self.fxc_unit(t, fx, p),
            model.into_iter().chain(seen),
        ))
    }

    /// Lit un lien.
    pub(crate) fn fxc_cur(&self, t: Tk, fx: usize, p: usize) -> Cur {
        let r = self.r;
        let k = |s: &str| format!("param.{p}.{s}");
        let active = r.xc_cfg(t, fx, &k("plink.active")).as_deref() == Some("1");
        if !active {
            return Cur {
                mod_active: r.xc_cfg(t, fx, &k("mod.active")).as_deref() == Some("1"),
                ..Cur::default()
            };
        }
        Cur {
            active,
            effect: parse(r.xc_cfg(t, fx, &k("plink.effect"))).unwrap_or(-1.0) as i32,
            param: parse(r.xc_cfg(t, fx, &k("plink.param"))).unwrap_or(-1.0) as i32,
            msg: parse(r.xc_cfg(t, fx, &k("plink.midi_msg"))).unwrap_or(-1.0) as i32,
            msg2: parse(r.xc_cfg(t, fx, &k("plink.midi_msg2"))).unwrap_or(-1.0) as i32,
            offset: parse(r.xc_cfg(t, fx, &k("plink.offset"))).unwrap_or(0.0),
            scale: parse(r.xc_cfg(t, fx, &k("plink.scale"))).unwrap_or(1.0),
            baseline: self.fxc_base(t, fx, p).unwrap_or(0.0),
            mod_active: r.xc_cfg(t, fx, &k("mod.active")).as_deref() == Some("1"),
        }
    }

    fn cur_src(c: &Cur) -> LSrc {
        if c.effect == -100 {
            // Seule la paire 14 bits d'un CC 16..23 vient de la banque
            // globale ; un autre lien MIDI (un bouton materiel) n'est pas une
            // de nos sources (255 : rien).
            let ours = c.msg == 176 && (128 + 16..=128 + 23).contains(&c.msg2);
            LSrc::Midi {
                cc: if ours { (c.msg2 - 128) as u8 } else { 255 },
            }
        } else {
            LSrc::Fx {
                fx: c.effect.max(0) as usize,
                param: c.param.max(0) as usize,
            }
        }
    }

    /// Refait le modele de la piste depuis ses liens et son bridge.
    pub(crate) fn fxc_adopt(&mut self) -> usize {
        let Some(t) = self.fxc_tk() else { return 0 };
        let r = self.r;
        let chain = self.fxc.chain.clone();
        let mut links = Vec::new();
        for (i, f) in chain.fx.iter().enumerate() {
            let k = f.kind.unwrap_or(FxKind::User);
            let range: Vec<usize> = match k {
                FxKind::User | FxKind::SoundGen | FxKind::Seq => (0..f.nparams).collect(),
                // CP Source, cachee mais menee : ses reglages, jamais ses
                // boites aux lettres.
                FxKind::Source => (0..f.nparams).filter(|&p| source_modulable(p)).collect(),
                // Le JSFX Notes : les reglages de ses enveloppes.
                FxKind::Notes => (0..f.nparams)
                    .filter(|&p| notes::is_env_setting(p))
                    .collect(),
                FxKind::Mix => (16..80)
                    .chain(mix::dm_in(1)..=mix::dm_in(mix::VOICES))
                    .collect(),
                FxKind::Bridge => [bridge::X_POS, bridge::Y_POS]
                    .into_iter()
                    .chain(bridge::MACRO_IN..bridge::MACRO_IN + 8)
                    .filter(|&p| p < f.nparams)
                    .collect(),
                FxKind::Bank => (1..=8)
                    .flat_map(|i| [bank::rate(i), bank::phase(i), bank::curve(i), bank::slew(i)])
                    .filter(|&p| p < f.nparams)
                    .collect(),
                _ => continue,
            };
            for p in range {
                let c = self.fxc_cur(t, i, p);
                if !c.active {
                    continue;
                }
                links.push(ReadLink {
                    fx: i,
                    param: p,
                    src: Self::cur_src(&c),
                    offset: c.offset,
                    scale: c.scale,
                    baseline: c.baseline,
                });
            }
        }
        let raw = |fx: usize, p: usize| r.xc_get_raw(t, fx, p).0;
        // Les polarites : celles des formes, et des banques d'avant (lues sur
        // leurs curseurs : une piste d'avant s'adopte avant de migrer).
        let bank_uni = |bt: Tk, fx: Option<usize>| -> [bool; 8] {
            std::array::from_fn(|i| {
                fx.is_some_and(|fx| r.xc_get_raw(bt, fx, bank::uni(i + 1)).0 > 0.5)
            })
        };
        let gb = self.fxc_global_bank();
        let unis = cp_fxc::adopt::Unis {
            bank: bank_uni(t, chain.find(FxKind::Bank)),
            gbank: gb.map_or([false; 8], |(mt, fx)| bank_uni(mt, Some(fx))),
            shapes: self.fxc_shape_unis(),
        };
        let n = adopt(&mut self.fxc.t, &chain, &links, &raw, &unis);
        // Le pad : ce que le bridge tient.
        if let Some(bfx) = chain.find(FxKind::Bridge) {
            let np = r.xc_param_count(t, bfx);
            let pad = &mut self.fxc.t.pad;
            pad.x = r.xc_get_raw(t, bfx, bridge::X_OUT).0.clamp(0.0, 1.0);
            pad.y = r.xc_get_raw(t, bfx, bridge::Y_OUT).0.clamp(0.0, 1.0);
            if np >= 31 {
                let mode = r.xc_get_raw(t, bfx, bridge::ENG_MODE).0.round() as i64;
                if mode > 0 {
                    pad.nav = Nav::from_i(mode);
                    pad.nav_on = true;
                }
                pad.walk_speed = r.xc_get_raw(t, bfx, bridge::WALK_RATE).0.clamp(0.1, 20.0);
                pad.walk_jitter = r.xc_get_raw(t, bfx, bridge::WALK_JIT).0.clamp(0.0, 1.0);
                pad.walk_jump = r.xc_get_raw(t, bfx, bridge::WALK_JUMP).0 > 0.5;
                pad.walk_sync = r
                    .xc_get_raw(t, bfx, bridge::WALK_SYNC)
                    .0
                    .round()
                    .clamp(0.0, 5.0) as u8;
                pad.fig_mode = r
                    .xc_get_raw(t, bfx, bridge::FIG_MODE)
                    .0
                    .round()
                    .clamp(0.0, 5.0) as u8;
                pad.fig_speed = r.xc_get_raw(t, bfx, bridge::FIG_RATE).0.clamp(0.01, 10.0);
                pad.fig_size = r.xc_get_raw(t, bfx, bridge::FIG_SIZE).0.clamp(0.1, 1.0);
            }
            if np >= 35 {
                for (k, z) in pad.zone.iter_mut().enumerate() {
                    *z = r.xc_get_raw(t, bfx, bridge::ZONE + k).0.clamp(0.0, 1.0);
                }
            }
        }
        n
    }

    // -----------------------------------------------------------------------
    // Les liens
    // -----------------------------------------------------------------------

    /// Mene le lien `c` (ce que REAPER tient) a `l` : ce qui differe, dans
    /// l'ordre ou aucun etat du milieu ne s'entend (`cp_fxc::order`).
    fn fxc_write_link(&self, t: Tk, l: &Link, c: &Cur, same_src: bool) {
        let r = self.r;
        let set = |s: &str, v: &str| {
            r.xc_set_cfg(t, l.fx, &format!("param.{}.{s}", l.param), v);
        };
        let held = c.active.then(|| Held {
            src: if same_src { l.src } else { Self::cur_src(c) },
            offset: c.offset,
            scale: c.scale,
            baseline: c.baseline,
            on: c.mod_active,
        });
        for put in link_puts(held.as_ref(), l) {
            match put {
                Put::Src(LSrc::Fx { fx, param }) => {
                    set("plink.effect", &fx.to_string());
                    set("plink.param", &param.to_string());
                }
                Put::Src(LSrc::Midi { cc }) => {
                    set("plink.effect", "-100");
                    set("plink.midi_bus", "0");
                    set("plink.midi_chan", "1");
                    set("plink.midi_msg", "176");
                    set("plink.midi_msg2", &(128 + cc as i32).to_string());
                }
                Put::Offset(v) => set("plink.offset", &format!("{v:.9}")),
                Put::Scale(v) => set("plink.scale", &format!("{v:.9}")),
                Put::Baseline(v) => self.fxc_put_base(t, l.fx, l.param, v),
                Put::On => {
                    set("mod.active", "1");
                    set("plink.active", "1");
                }
            }
        }
    }

    /// Relache un lien a nous : la valeur revient a sa base.
    pub(crate) fn fxc_release(&self, t: Tk, fx: usize, p: usize, reset: bool) {
        let r = self.r;
        let k = |s: &str| format!("param.{p}.{s}");
        let base = self.fxc_base(t, fx, p);
        r.xc_set_cfg(t, fx, &k("plink.active"), "0");
        r.xc_set_cfg(t, fx, &k("plink.effect"), "-1");
        let lfo = r.xc_cfg(t, fx, &k("lfo.active")).as_deref() == Some("1");
        let acs = r.xc_cfg(t, fx, &k("acs.active")).as_deref() == Some("1");
        if !lfo && !acs {
            r.xc_set_cfg(t, fx, &k("mod.active"), "0");
        }
        if reset {
            if let Some(b) = base {
                r.xc_set(t, fx, p, b);
            }
        }
    }

    /// Le lien existant est-il a nous ?
    pub(crate) fn fxc_owned(&self, c: &Cur) -> bool {
        if !c.active {
            return false;
        }
        if c.effect == -100 {
            return c.msg == 176 && cp_fxc::links::owned(None, Some(c.msg2));
        }
        cp_fxc::links::owned(
            (c.effect >= 0).then(|| self.fxc.chain.kind(c.effect as usize)),
            None,
        )
    }

    /// Le lien `c` lit-il deja la source de `l` ?
    fn holds(c: &Cur, l: &Link) -> bool {
        c.active
            && match l.src {
                LSrc::Fx { fx, param } => c.effect == fx as i32 && c.param == param as i32,
                LSrc::Midi { cc } => {
                    c.effect == -100 && (c.msg2 == 128 + cc as i32 || c.msg2 == cc as i32)
                }
            }
    }

    /// Ecrit un lien du plan s'il differe ; reprend la base que quelqu'un
    /// d'autre a changee.
    fn fxc_put_link(&mut self, t: Tk, chain: &Chain, l: &mut Link) {
        let r = self.r;
        let gk = chain.fx.get(l.fx).map(|f| pkey(&f.guid, l.param));
        if let Some(k) = &gk {
            self.fxc.linked.insert(k.clone());
        }
        let c = self.fxc_cur(t, l.fx, l.param);
        let same_src = Self::holds(&c, l);
        // La base d'un parametre, changee hors de FX Constellation (sa
        // fenetre, un autre script) depuis notre derniere ecriture, et
        // pas par le modele : le lien a raison, le modele la reprend.
        // Le lien porte-t-il la base du parametre (pas une entree de bus,
        // une voie, un axe du pad) ?
        let base_key = gk.as_ref().filter(|k| {
            self.fxc
                .t
                .params
                .get(*k)
                .is_some_and(|ps| (ps.base - l.baseline).abs() < 1e-9)
        });
        if let (Some(k), true) = (base_key, same_src && c.mod_active) {
            if let Some(&seen) = self.fxc.seen_base.get(k) {
                if (c.baseline - seen).abs() > 1e-6 && (l.baseline - seen).abs() < 1e-9 {
                    self.fxc.t.param_mut(k).base = c.baseline.clamp(0.0, 1.0);
                    l.baseline = c.baseline;
                    self.fxc.dirty_at = Some(std::time::Instant::now());
                }
            }
        }
        let same = same_src
            && c.mod_active
            && (c.offset - l.offset).abs() < 1e-6
            && (c.scale - l.scale).abs() < 1e-6
            && (c.baseline - l.baseline).abs() < 1e-6;
        if !same {
            self.fxc_write_link(t, l, &c, same_src);
            self.fxc_count("link_write");
            // REAPER refuse un lien sur certains reglages : relu, et un
            // refus rend le parametre « non modulable » (plus suivi).
            if !self.fxc_cur(t, l.fx, l.param).active {
                if let Some(k) = gk.as_ref().filter(|k| self.fxc.t.params.contains_key(*k)) {
                    self.fxc.unlinkable.insert(k.clone());
                    if let Some(ps) = self.fxc.t.params.get_mut(k) {
                        ps.sel = false;
                        ps.srcs.clear();
                    }
                    let name = r.xc_param_name(t, l.fx, l.param);
                    self.fxc_say(format!("{name}: REAPER refuses to modulate it"));
                    self.fxc.links_dirty = true;
                    self.fxc.dirty_at = Some(std::time::Instant::now());
                }
            }
        }
        // La base telle que le lien la porte maintenant (ecrite ou vue).
        if let Some(k) = base_key {
            // Changee de moins que REAPER n'en dit : ecrite quand meme.
            let near = self.fxc.seen_base.get(k);
            if same && near.is_some_and(|s| (s - l.baseline).abs() > 1e-9) {
                self.fxc_put_base(t, l.fx, l.param, l.baseline);
            }
            self.fxc.seen_base.insert(k.clone(), l.baseline);
        }
    }

    /// Calcule le plan et l'ecrit (seulement ce qui differe).
    pub(crate) fn fxc_apply(&mut self) {
        let Some(t) = self.fxc_tk() else { return };
        let r = self.r;
        let chain = self.fxc.chain.clone();
        let mut ctx = Ctx::default();
        // Les banques d'avant (une piste qui n'a pas encore migre).
        if let Some(fx) = chain.find(FxKind::Bank) {
            ctx.uni = std::array::from_fn(|i| r.xc_get_raw(t, fx, bank::uni(i + 1)).0 > 0.5);
        }
        if let Some((mt, fx)) = self.fxc_global_bank() {
            ctx.guni = std::array::from_fn(|i| r.xc_get_raw(mt, fx, bank::uni(i + 1)).0 > 0.5);
        }
        ctx.suni = self.fxc_shape_unis();
        // Les sources de note de la piste gardent le JSFX Notes (et le
        // posent), meme sans lien.
        ctx.keep_notes = self.fxc.own.wants_notes();
        // Les bus deja tenus (relus des liens).
        if let Some(m) = chain.find(FxKind::Mix) {
            for k in self.fxc.t.params.keys() {
                let Some((g, i)) = split_pkey(k) else {
                    continue;
                };
                let Some(fx) = chain.index_of(g) else {
                    continue;
                };
                let c = self.fxc_cur(t, fx, i);
                if c.active && c.effect == m as i32 && (c.param as usize) < mix::BUSES {
                    ctx.prev_bus.insert(k.clone(), c.param as usize + 1);
                }
            }
        }
        let p = plan(&self.fxc.t, &chain, &ctx);
        if p.wants_global {
            self.fxc_ensure_global_send();
        }
        let mut p = p;
        let wanted: std::collections::BTreeSet<(usize, usize)> =
            p.links.iter().map(|l| (l.fx, l.param)).collect();
        // Le Mod Mix d'abord (ses profondeurs, ses entrees), puis les liens
        // qui le lisent : un reglage ne se branche jamais sur un bus a moitie
        // regle, et n'en quitte un qu'avant qu'il s'eteigne.
        let mix_fx = chain.find(FxKind::Mix);
        let moved = p
            .links
            .iter()
            .filter(|l| Some(l.fx) == mix_fx)
            .filter(|l| {
                let c = self.fxc_cur(t, l.fx, l.param);
                !(Self::holds(&c, l) && c.mod_active)
            })
            .map(|l| l.param)
            .collect();
        let writes = mix_fx.map_or_else(MixWrites::default, |m| {
            mix_writes(&p, m, &moved, |k| r.xc_get_raw(t, m, k).0)
        });
        let put = |raws: &[Raw]| {
            for w in raws {
                r.xc_set_raw(t, w.fx, w.param, w.value);
            }
        };
        put(&writes.mute);
        put(&writes.set);
        let mut links = std::mem::take(&mut p.links);
        for l in links.iter_mut().filter(|l| Some(l.fx) == mix_fx) {
            self.fxc_put_link(t, &chain, l);
        }
        put(&writes.open);
        p.links = links;
        // Un bus qu'un reglage prend a l'instant : sa sortie dit deja la
        // somme, avant que le Mod Mix ait tourne.
        let taken = |k: &String, b: &usize| ctx.prev_bus.get(k) != Some(b);
        for (_, &b) in p.bus_of.iter().filter(|(k, b)| taken(k, b)) {
            if let Some(m) = mix_fx {
                let v = bus_now(&p, m, b, |s| match *s {
                    LSrc::Fx { fx, param } => Some(r.xc_get_raw(t, fx, param).0),
                    LSrc::Midi { .. } => None,
                });
                r.xc_set_raw(t, m, mix::out(b), v);
            }
        }
        let mut links = std::mem::take(&mut p.links);
        for l in links.iter_mut().filter(|l| Some(l.fx) != mix_fx) {
            self.fxc_put_link(t, &chain, l);
        }
        p.links = links;
        // Ce qui n'est plus voulu : les parametres du modele, et tout lien
        // que nous avons ecrit (le modele a pu les oublier : Init, un
        // preset).
        let mut keys: Vec<String> = self.fxc.t.params.keys().cloned().collect();
        keys.extend(self.fxc.linked.iter().cloned());
        keys.sort();
        keys.dedup();
        for k in &keys {
            let Some((g, i)) = split_pkey(k) else {
                continue;
            };
            let Some(fx) = chain.index_of(g) else {
                continue;
            };
            if wanted.contains(&(fx, i)) {
                continue;
            }
            let c = self.fxc_cur(t, fx, i);
            if self.fxc_owned(&c) {
                self.fxc_release(t, fx, i, true);
                self.fxc_count("link_release");
            }
            self.fxc.linked.remove(k);
            self.fxc.seen_base.remove(k);
        }
        put(&writes.free);
        if let Some(m) = mix_fx {
            for pi in (16..80).chain(mix::dm_in(1)..=mix::dm_in(mix::VOICES)) {
                if wanted.contains(&(m, pi)) {
                    continue;
                }
                if r.xc_cfg(t, m, &format!("param.{pi}.plink.active"))
                    .as_deref()
                    == Some("1")
                {
                    self.fxc_release(t, m, pi, false);
                }
            }
        }
        if let Some(b) = chain.find(FxKind::Bridge) {
            for pi in [bridge::X_POS, bridge::Y_POS] {
                if wanted.contains(&(b, pi)) {
                    continue;
                }
                let c = self.fxc_cur(t, b, pi);
                if self.fxc_owned(&c) {
                    self.fxc_release(t, b, pi, false);
                }
            }
        }
        // Le lissage du bridge.
        if let Some(b) = chain.find(FxKind::Bridge) {
            let want = (self.fxc.t.pad.link_slew / 2.0).clamp(0.0, 1.0);
            if (r.xc_get(t, b, bridge::SLEW) - want).abs() > 1e-4 {
                r.xc_set(t, b, bridge::SLEW, want);
            }
        }
        self.fxc.plan = p;
        // La modulation interne de CP Source suit le plan.
        self.fxc_srcmod();
    }

    /// Ce qui pose ou retire un effet interne : jamais pendant un geste.
    pub(crate) fn fxc_restructure(&mut self) -> bool {
        let p = self.fxc.plan.clone();
        let guid = self.fxc.guid.clone();
        // Ce qui manque se pose tout de suite ; ce qui ne sert plus se tait
        // deja, et ne part qu'a l'arret : retirer un effet refait la chaine
        // de la piste, et peut s'entendre.
        let still = self.r.xc_play_state() & 5 == 0;
        if p.mix_missing && !self.fxc.refused.contains_key(&format!("{guid}|mix")) {
            let chain = &self.fxc.chain;
            if let Some(i) = chain.find(FxKind::Mix) {
                // Trop court : refait.
                if let Err(e) = self.fxc_retire(i) {
                    self.fxc.refused.insert(format!("{guid}|mix"), e.clone());
                    self.fxc_say(format!("Extra sources stand by: {e}"));
                    return false;
                }
            }
            self.fxc_insert(mix::ADD, Some(0));
            self.fxc_count("mix");
            return true;
        }
        if p.mix_unused && still && !self.fxc.refused.contains_key(&format!("{guid}|mix_unused")) {
            if let Some(i) = self.fxc.chain.find(FxKind::Mix) {
                if let Err(e) = self.fxc_retire(i) {
                    self.fxc.refused.insert(format!("{guid}|mix_unused"), e);
                } else {
                    self.fxc_count("mix_retire");
                    return true;
                }
            }
        }
        if p.shapes_missing && !self.fxc.refused.contains_key(&format!("{guid}|shapes")) {
            if self.fxc_ensure_shapes().is_none() {
                self.fxc
                    .refused
                    .insert(format!("{guid}|shapes"), "not added".into());
            }
            return true;
        }
        if p.notes_missing && !self.fxc.refused.contains_key(&format!("{guid}|notes")) {
            self.fxc_ensure_notes();
            self.fxc_count("notes");
            return true;
        }
        if p.notes_short
            && !self
                .fxc
                .refused
                .contains_key(&format!("{guid}|notes_short"))
        {
            // Une instance d'avant le bloc ENV 1-4 : refaite, comme le Mod
            // Mix (ses reglages de note restent).
            return self.fxc_rebuild_notes();
        }
        if p.notes_unused
            && still
            && !self
                .fxc
                .refused
                .contains_key(&format!("{guid}|notes_unused"))
            && !self.fxc_notes_tuned()
        {
            if let (Some(t), Some(i)) = (self.fxc_tk(), self.fxc.chain.find(FxKind::Notes)) {
                let park = self.fxc_notes_park(t, i);
                match self.fxc_retire(i) {
                    Ok(()) => {
                        self.r.xc_set_track_ext(t, notes::PARK, &park);
                        return true;
                    }
                    Err(e) => {
                        self.fxc.refused.insert(format!("{guid}|notes_unused"), e);
                    }
                }
            }
        }
        false
    }

    /// Ce que la piste garde du JSFX Notes qu'on retire (`notes::PARK`).
    fn fxc_notes_park(&self, t: Tk, i: usize) -> String {
        let np = self.r.xc_param_count(t, i);
        (0..notes::PARK_LEN)
            .filter_map(notes::parked)
            .filter(|&k| k < np)
            .map(|k| format!("{:.6}", self.r.xc_get_raw(t, i, k).0))
            .collect::<Vec<_>>()
            .join(",")
    }

    /// La place du JSFX Notes : apres le clavier et le sequenceur (le MIDI
    /// qui les traverse), avant l'instrument.
    pub(crate) fn fxc_notes_at(&self) -> usize {
        self.fxc
            .chain
            .fx
            .iter()
            .rposition(|f| matches!(f.kind, Some(FxKind::Keys) | Some(FxKind::Seq)))
            .map_or(0, |i| i + 1)
    }

    /// Le JSFX Notes de la piste (pose s'il manque, ses reglages ranges
    /// rendus). Rend sa place.
    pub(crate) fn fxc_ensure_notes(&mut self) -> Option<usize> {
        if let Some(i) = self.fxc.chain.find(FxKind::Notes) {
            return Some(i);
        }
        let at = self.fxc_notes_at();
        let i = self.fxc_insert(notes::ADD, Some(at))?;
        if let Some(t) = self.fxc_tk() {
            if let Some(park) = self.r.xc_track_ext(t, notes::PARK) {
                for (k, v) in park.split(',').enumerate() {
                    if let (Ok(v), Some(p)) = (v.trim().parse::<f64>(), notes::parked(k)) {
                        self.r.xc_set_raw(t, i, p, v);
                    }
                }
                self.r.xc_set_track_ext(t, notes::PARK, "");
            }
        }
        self.fxc_refresh_js(FxKind::Notes);
        Some(i)
    }

    /// Un JSFX Notes d'avant le bloc des enveloppes (13 curseurs) : retire
    /// (ses reglages de note gardes), puis pose neuf. Ses liens a nous (les
    /// sources de note) se relachent d'abord ; le plan les refait.
    pub(crate) fn fxc_rebuild_notes(&mut self) -> bool {
        let guid = self.fxc.guid.clone();
        let (Some(t), Some(i)) = (self.fxc_tk(), self.fxc.chain.find(FxKind::Notes)) else {
            return false;
        };
        let park = self.fxc_notes_park(t, i);
        let r = self.r;
        for fx in 0..r.xc_fx_count(t) {
            for p in 0..r.xc_param_count(t, fx) {
                let c = self.fxc_cur(t, fx, p);
                if c.active && c.effect == i as i32 {
                    self.fxc_release(t, fx, p, false);
                }
            }
        }
        if let Err(e) = self.fxc_retire(i) {
            self.fxc_say(format!("ENV 1-4 wait: the Notes JSFX stays ({e})"));
            self.fxc.refused.insert(format!("{guid}|notes_short"), e);
            return false;
        }
        r.xc_set_track_ext(t, notes::PARK, &park);
        self.fxc_ensure_notes();
        self.fxc_count("notes_rebuild");
        self.fxc.links_dirty = true;
        true
    }

    /// Un reglage des sources de note du JSFX Notes s'ecarte-t-il de son
    /// defaut (l'etendue, un glisse) ? Il garde son JSFX, meme sans lien. Ses
    /// enveloppes ENV 1-4 d'avant sont des formes : elles ne comptent plus.
    fn fxc_notes_tuned(&self) -> bool {
        let Some(j) = self.fxc.notes.as_ref() else {
            return false;
        };
        notes::NOTE_SET_DEFAULTS
            .iter()
            .enumerate()
            .any(|(k, d)| j.has(notes::LO + k) && (j.r(notes::LO + k) - d).abs() > 1e-6)
    }

    // -----------------------------------------------------------------------
    // Le moteur du pad (dans le bridge)
    // -----------------------------------------------------------------------

    pub(crate) fn fxc_push_engine(&mut self) {
        let Some(t) = self.fxc_tk() else { return };
        let Some(bfx) = self.fxc.chain.find(FxKind::Bridge) else {
            return;
        };
        let np = self.r.xc_param_count(t, bfx);
        if np < bridge::ZONE {
            return;
        }
        let p = &self.fxc.t.pad;
        let run = p.nav_on && p.nav != Nav::Manual && !p.granular;
        let mode = if run { p.nav as u8 as f64 } else { 0.0 };
        let mask = if run {
            (!self.fxc.plan.pad_link_x) as u8 as f64
                + 2.0 * (!self.fxc.plan.pad_link_y) as u8 as f64
        } else {
            0.0
        };
        let z = p.zone_ordered();
        let want = [
            mode,
            mask,
            p.walk_speed.min(20.0),
            p.walk_jitter,
            p.walk_jump as u8 as f64,
            p.walk_sync as f64,
            p.fig_mode as f64,
            p.fig_speed.min(10.0),
            p.fig_size,
            z[0],
            z[1],
            z[2],
            z[3],
        ];
        // Un bridge sans zone (31 curseurs) : le moteur seulement.
        let want = &want[..if np >= bridge::COUNT { want.len() } else { 9 }];
        if self.fxc.eng_cache.len() != want.len() {
            self.fxc.eng_cache = (0..want.len())
                .map(|k| self.r.xc_get_raw(t, bfx, bridge::ENG_MODE + k).0)
                .collect();
        }
        for (k, v) in want.iter().enumerate() {
            if (self.fxc.eng_cache[k] - v).abs() > 1e-6 {
                self.r.xc_set_raw(t, bfx, bridge::ENG_MODE + k, *v);
                self.fxc.eng_cache[k] = *v;
            }
        }
    }

    /// Le battement : la chaine, les valeurs, le moteur, les liens.
    pub(crate) fn fxc_sync_tick(&mut self, down: bool) {
        let Some(t) = self.fxc_tk() else {
            if self.fxc.tk.is_some() {
                if self.fxc.dirty_at.is_some() {
                    self.fxc_save_now();
                }
                self.fxc.tk = None;
                self.fxc.view.mark();
            }
            return;
        };
        if self.fxc.ticks % 6 == 0 && !down {
            let s = self.fxc_quick_sig(t);
            if s != self.fxc.sig {
                self.fxc_scan_chain();
                self.fxc.links_dirty = true;
            }
        }
        let full = self.fxc.ticks % 15 == 0;
        // Le pad lisse rattrape la souris.
        let frames = self.fxc.win.as_ref().is_some_and(|w| w.frame.frames_on);
        if let Some(tg) = self.fxc.pad_target.filter(|_| !frames) {
            let (lx, ly) = (self.fxc.plan.pad_link_x, self.fxc.plan.pad_link_y);
            let p = &self.fxc.t.pad;
            if (lx && ly) || p.granular || p.smooth <= 0.0 {
                self.fxc.pad_target = None;
            } else {
                let (x, y) = cp_fxc::pad::smooth_step((p.x, p.y), tg, p, 1.0 / 30.0);
                self.fxc_pad_to(x, y);
                let ex = if lx { 0.0 } else { (x - tg.0).abs() };
                let ey = if ly { 0.0 } else { (y - tg.1).abs() };
                if ex + ey < 0.001 {
                    self.fxc.pad_target = None;
                }
                self.fxc.view.mark();
            }
        }
        if self.fxc.ticks % 30 == 0 && !down {
            self.chords_scan();
        }
        // Une fenetre cachee n'a plus d'images : l'accord qu'on ecoute se
        // tait quand meme.
        self.chords_hush();
        self.fxc_read_values(full);
        // Un Sound Gen sur la piste ou la WorkStation vient d'arriver : la
        // conversion, REAPER a l'arret (un changement de chaine en jouant
        // s'entendrait).
        if self.fxc.sg_convert && !down && self.r.xc_play_state() & 5 == 0 {
            self.fxc.sg_convert = false;
            let also = self.fxc_preset_sources();
            self.fxc_convert_sg(true, &also);
        }
        // Des modulateurs d'avant : la migration vers les formes, REAPER a
        // l'arret (apres la conversion du Sound Gen, qui fait ses ENV).
        if self.fxc.shape_migrate
            && !self.fxc.sg_convert
            && !down
            && self.r.xc_play_state() & 5 == 0
        {
            self.fxc_shapes_migrate(true);
        }
        // Les formes qui suivent l'ampli de CP Source.
        if !down {
            self.fxc_follow_amp(false);
        }
        self.fxc_push_engine();
        // Le pad suit le bridge quand il marche ou qu'un axe est mene.
        let p = &self.fxc.t.pad;
        let runs = p.nav_on && p.nav != Nav::Manual && !p.granular;
        let (lx, ly) = (self.fxc.plan.pad_link_x, self.fxc.plan.pad_link_y);
        if !down && (runs || lx || ly) {
            // Seuls les axes que le bridge mene (tous s'il marche) : un axe
            // libre que le pad lisse rattrape n'est pas ecrase.
            let x = if runs || lx {
                self.fxc.src.get(&-1).copied().unwrap_or(p.x)
            } else {
                p.x
            };
            let y = if runs || ly {
                self.fxc.src.get(&-2).copied().unwrap_or(p.y)
            } else {
                p.y
            };
            if (x - p.x).abs() > 0.0005 || (y - p.y).abs() > 0.0005 {
                self.fxc.t.pad.x = x;
                self.fxc.t.pad.y = y;
                self.fxc.anim_until =
                    Some(std::time::Instant::now() + std::time::Duration::from_millis(600));
            }
        }
        if self.fxc.links_dirty {
            self.fxc.links_dirty = false;
            self.fxc_apply();
            if !down && self.fxc_restructure() {
                self.fxc_apply();
            }
        } else if self.fxc.srcmod_dirty || full || (!down && self.fxc.srcmod_dirty_after) {
            // Une forme recrite (le grand editeur, une forme qui suit
            // l'ampli, une automation de ses reglages) : la table de CP
            // Source suit (rien ne s'ecrit si elle n'a pas change). Un geste
            // fini : ses profondeurs et le texte que la piste garde.
            self.fxc_srcmod();
        } else if !down && self.fxc.ticks % 10 == 5 {
            // Ce que le plan demande a la chaine et qu'un geste a retarde.
            let p = &self.fxc.plan;
            if (p.mix_missing
                || p.mix_unused
                || p.notes_missing
                || p.notes_unused
                || p.notes_short
                || p.shapes_missing)
                && self.fxc_restructure()
            {
                self.fxc_apply();
            }
        }
        // Ce qui bouge seul se dessine a chaque image (`fxc_frame_sources`) ;
        // le battement ne marque la vue que si sa lecture a change quelque
        // chose (une image sur deux d'un battement a 30 Hz, c'etait 15 images
        // par seconde des qu'on lachait la souris).
    }

    // -----------------------------------------------------------------------
    // Le clavier de la fenetre : du vrai MIDI, par le JSFX Keys en tete
    // -----------------------------------------------------------------------

    /// Le JSFX Keys, en tete de la chaine (avant le sequenceur) : pose a la
    /// premiere touche. Rend sa place.
    pub(crate) fn fxc_ensure_keys(&mut self) -> Option<usize> {
        if let Some(i) = self.fxc.chain.find(FxKind::Keys) {
            return Some(i);
        }
        let i = self.fxc_insert(kbd::ADD, Some(0))?;
        if let Some(t) = self.fxc_tk() {
            // Son canal, s'il a ete range.
            if let Some(ch) = self
                .r
                .xc_track_ext(t, kbd::PARK)
                .and_then(|s| s.trim().parse::<f64>().ok())
            {
                self.r.xc_set_raw(t, i, kbd::CHAN, ch.clamp(1.0, 16.0));
            }
        }
        self.fxc_count("keys");
        Some(i)
    }

    /// Une touche tenue (`Some`) ou lachee : les curseurs du JSFX Keys, qui
    /// en font une note MIDI. Lacher ne pose jamais le JSFX.
    pub(crate) fn fxc_keyboard(&mut self, note: Option<u8>) {
        let Some(t) = self.fxc_tk() else { return };
        let fx = match note {
            Some(_) => self.fxc_ensure_keys(),
            None => self.fxc.chain.find(FxKind::Keys),
        };
        if let Some(fx) = fx {
            let r = self.r;
            match note {
                Some(n) => {
                    r.xc_set_raw(t, fx, kbd::VEL, 100.0);
                    r.xc_set_raw(t, fx, kbd::NOTE, n as f64);
                    r.xc_set_raw(t, fx, kbd::GATE, 1.0);
                }
                None => {
                    r.xc_set_raw(t, fx, kbd::GATE, 0.0);
                }
            }
        }
        self.fxc.kb_note = note;
        self.fxc.view.mark();
    }

    /// Une touche du clavier de la fenetre : tenue tant qu'on appuie (un
    /// glisser change la note sous la porte : la fin de l'ancienne, puis la
    /// nouvelle). CP Source en bourdon (Drone Pitch = Keys) la suit.
    pub(crate) fn fxc_key_gesture(&mut self, n: u8, on: bool) {
        if on {
            if let Some(t) = self.fxc_tk() {
                self.fxc_play_live(t);
            }
            self.fxc_keyboard(Some(n));
        } else {
            self.fxc_keyboard_release();
        }
    }

    pub(crate) fn fxc_keyboard_release(&mut self) {
        if self.fxc.kb_note.is_some() {
            self.fxc_keyboard(None);
        }
    }
}

/// Le nom d'un fichier de preset sur le disque.
pub(crate) fn preset_dir(r: &Reaper) -> Option<std::path::PathBuf> {
    r.resource_path()
        .map(|p| p.join("CP_Studio").join("FX Constellation"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fxc_act::knob_default;
    use cp_fxcview::panels::{SEQ, SRC};
    use cp_fxcview::{Ctl, PadF};

    #[test]
    fn every_jsfx_kept_by_cp_studio_gives_its_sliders() {
        for (name, _) in FILES.iter().chain(crate::house::HOUSE.iter()) {
            // Le texte d'un .jsfx-inc n'a pas de curseur.
            if name.ends_with(".jsfx") {
                assert!(!own_sliders(name).is_empty(), "{name}");
            }
        }
        // Le nom d'un fichier, sans extension, d'une autre casse.
        assert_eq!(
            own_sliders("fx constellation - sequencer").len(),
            own_sliders(JS_SEQ).len()
        );
        assert!(own_sliders("Un JSFX de quelqu'un d'autre").is_empty());
        // Les JSFX de FX Constellation sont numerotes sans trou : le
        // parametre p est le curseur p + 1.
        for f in [JS_SEQ, JS_NOTES, JS_BRIDGE, JS_LFO, JS_SHAPES] {
            let sl = own_sliders(f);
            assert!(sl.iter().enumerate().all(|(i, s)| s.n == i + 1), "{f}");
        }
    }

    #[test]
    fn every_knob_of_the_workstation_has_a_default() {
        use cp_source::{PARAMS, p};
        let near = |a: Option<f64>, b: f64| a.is_some_and(|a| (a - b).abs() < 1e-9);
        // CP Source : sa table.
        assert!(near(
            knob_default(&Ctl::Js(SRC, p::CUTOFF)),
            PARAMS[p::CUTOFF].1
        ));
        // Le sequenceur : le swing a 0 %, la transposition au milieu.
        assert!(near(knob_default(&Ctl::Js(SEQ, 4)), 0.0));
        assert!(near(knob_default(&Ctl::Js(SEQ, 9)), 0.5));
        // Les macros : 0.
        assert!(near(knob_default(&Ctl::Macro(1)), 0.0));
        assert!(near(knob_default(&Ctl::Macro(8)), 0.0));
        // Une forme : amount entier, sans lissage ni hasard (RATE ou TIME
        // suivent son mode : `shape_knob_reset`).
        assert!(near(knob_default(&Ctl::ShapeKnob(1)), 1.0));
        assert!(near(knob_default(&Ctl::ShapeKnob(2)), 0.0));
        assert!(near(knob_default(&Ctl::ShapeKnob(3)), 0.0));
        assert_eq!(knob_default(&Ctl::ShapeKnob(0)), None);
        // Les curseurs du JSFX des formes : leur defaut est celui que
        // cp_shape annonce.
        for (p, s) in own_sliders(JS_SHAPES).iter().enumerate() {
            if let Some((_, f)) = shapes::field_of(p) {
                assert_eq!(s.def, f.default_value(), "{p}");
            }
        }
        // Le pad : celui d'un pad neuf.
        let d = cp_fxc::model::Pad::default();
        assert!(near(
            knob_default(&Ctl::PadField(PadF::MaxSpeed)),
            (d.max_speed - 0.1) / 9.9
        ));
        assert!(near(knob_default(&Ctl::PadField(PadF::Smooth)), d.smooth));
        assert!(near(knob_default(&Ctl::AxisKnob(1)), 0.5));
        // Une profondeur : zero.
        assert!(near(
            knob_default(&Ctl::DmodDepth(String::new(), 0, 0)),
            0.5
        ));
        // Un parametre d'effet : le module le cherche dans la chaine.
        assert_eq!(knob_default(&Ctl::Knob("{A}#1".into())), None);
    }

    #[test]
    fn a_played_value_lands_where_a_read_would_put_it() {
        // CP Source : 0..1, brut et normalise.
        let mut j = Js {
            raw: vec![0.0; 8],
            norm: vec![0.0; 8],
            enabled: true,
        };
        assert!(put_live(FxKind::Source, &mut j, 3, 0.25));
        assert_eq!((j.raw[3], j.norm[3]), (0.25, 0.25));
        assert!(!put_live(FxKind::Source, &mut j, 3, 0.25), "rien de neuf");
        assert!(
            !put_live(FxKind::Source, &mut j, 99, 0.25),
            "hors de la copie"
        );
        // Le sequenceur : les unites de son curseur (le swing 0..100, la
        // transposition -24..24).
        let mut s = Js {
            raw: vec![0.0; 250],
            norm: vec![0.0; 250],
            enabled: true,
        };
        assert!(put_live(FxKind::Seq, &mut s, 4, 0.25));
        assert!((s.raw[4] - 25.0).abs() < 1e-9);
        assert!(put_live(FxKind::Seq, &mut s, 9, 0.75));
        assert!((s.raw[9] - 12.0).abs() < 1e-9);
        // Une enveloppe : des secondes, et la position du bouton comme
        // `fxc_read_notes` la calcule.
        let mut n = Js {
            raw: vec![0.0; notes::COUNT_ENV],
            norm: vec![0.0; notes::COUNT_ENV],
            enabled: true,
        };
        let dec = notes::env_p(2, notes::E_DECAY);
        assert!(put_live(FxKind::Notes, &mut n, dec, 0.5));
        let secs = notes::env_from_norm(dec, 0.5);
        assert!((n.raw[dec] - secs).abs() < 1e-12);
        assert!((n.norm[dec] - notes::env_knob(dec, secs)).abs() < 1e-12);
        // Une forme : les unites de son curseur (la vitesse, lineaire sur
        // 0,01..1000 Hz) ; ni son mode ni ses sorties.
        let mut h = Js {
            raw: vec![0.0; shapes::COUNT],
            norm: vec![0.0; shapes::COUNT],
            enabled: true,
        };
        let rate = shapes::p(3, shapes::Field::Rate);
        assert!(put_live(FxKind::Shapes, &mut h, rate, 0.5));
        assert!((h.raw[rate] - (0.01 + 0.5 * 999.99)).abs() < 1e-12);
        assert!(!put_live(FxKind::Shapes, &mut h, rate, 0.5), "rien de neuf");
        assert!(!put_live(
            FxKind::Shapes,
            &mut h,
            shapes::p(3, shapes::Field::Mode),
            0.5
        ));
        assert!(!put_live(FxKind::Shapes, &mut h, shapes::out(3), 0.5));
    }
}
