//! Le Sampler dans REAPER : sa fenetre (arrangement, docker ou flottante),
//! le kit de la piste choisie, les depots de fichiers, l'ecoute des pads.
//!
//! - Un kit = une piste qui porte l'effet « CP Sampler »
//!   (`cp_sampler.jsfx`, installe dans `Effects/CP_Studio/`). Chaque reglage
//!   d'un pad est un parametre de l'effet : on l'ecrit, l'effet le joue.
//! - Le chemin d'un son voyage par la boite aux lettres
//!   (`cp_sampler::mailbox`) et un compteur de l'effet ; la
//!   piste garde le kit (`P_EXT:CPS_SAMPLER`).
//! - La vue suit la piste choisie (la derniere montree si aucune ne l'est).
//!   Deposer un son sur un pad d'une piste sans kit pose le kit (une piste
//!   neuve s'il n'y a pas de piste choisie). L'epingle la retient sur un kit
//!   (gardee dans le projet) : on travaille ailleurs, le kit reste.
//!
//! - Les presets (un kit entier, ou les reglages d'un pad) : la barre du
//!   haut, `sampler_presets.rs`.
//!
//! Le modele est `cp_sampler`, la vue `cp_samplerview` ; ici, le lien a
//! REAPER. Plan et etat : `ROADMAP_Sampler.md`.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use cp_abi::{
    PLACE_ARRANGE, PLACE_HELD, VIEW_DOCK, VIEW_FLOAT, VIEW_PLACED, WM_CP_ACCEL, WM_CP_FRAME,
};
use cp_gfx::IRect;
use cp_sampler::preset::{KitPreset, PadPreset};
use cp_sampler::{
    EXT_KEY, FX_ADD, FX_DESC, FX_FILE, Kit, P, PADS, flags, kid_from, note_name, param,
};
use cp_samplerview::{Act, Data, PadInfo, Phase, View};
use cp_sys::audition::Audition;
use cp_sys::fxc::Tk;
use cp_sys::module::{AudioLoad, key_event};
use cp_sys::reaper::Reaper;
use cp_sys::ui::{self, MenuEntry, MenuItem};
use cp_sys::win::{self, Hwnd, WinMsg};
use cp_ui::pop::Pop;
use cp_ui::{Button, Ev, Theme};

use crate::ask::Ask;
use crate::gtab::{LOOK, selftest};
use crate::modkey::mods_of;
use crate::{App, Place, SECTION, WinOp, hi16, lo16, msg};

#[path = "sampler_presets.rs"]
mod presets;

const TITLE: &str = "Sampler";
const IDENT: &str = "cp_studio_sampler";
/// Ce que le projet garde : la piste epinglee.
const PROJ: &str = "CP_Sampler";
/// L'instrument, ecrit dans `Effects/CP_Studio/` au premier battement.
pub(crate) const JSFX: &str = include_str!("cp_sampler.jsfx");
static INSTALLED: AtomicBool = AtomicBool::new(false);

/// Les colonnes de la forme d'onde du pad choisi, et d'une vignette de pad.
const WAVE_COLS: usize = 600;
const MINI_COLS: usize = 48;

pub(crate) struct SmWin {
    pub hwnd: Hwnd,
    pub place: Place,
    frame: crate::frame::Frame,
    theme: Theme,
    theme_key: Vec<Option<(u8, u8, u8)>>,
    tracking: bool,
    closing: bool,
    tip: Option<crate::tip::Tip>,
    /// La bulle d'avant et depuis quand elle est sous la souris.
    hover: (Option<String>, Instant),
}

/// Un son lu par le moteur pour sa forme d'onde.
struct Wave {
    ticket: u32,
    peaks: Option<Vec<(f32, f32)>>,
    mini: Option<Vec<(f32, f32)>>,
    failed: bool,
}

/// Ce que l'effet publie (ses sorties).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Outs {
    loaded: u32,
    playing: u32,
    errors: u32,
    /// Le pad en chargement et sa progression.
    loading: Option<(usize, f32)>,
    last_pad: i32,
    last_pos: f64,
    mailbox: f64,
}

pub(crate) struct SmPart {
    /// Les questions (menus) en popover : le geste a rejouer.
    pub ask: crate::ask::Asker<Act>,
    /// La categorie ouverte dans la liste des kits, dans celle des pads.
    pub bank_cat: [Option<usize>; 2],
    pub view: View,
    pub win: Option<SmWin>,
    pub place: Place,
    /// La piste montree (GUID) et la place de son effet.
    track: Option<String>,
    /// Elle est epinglee.
    pinned: bool,
    fx: Option<usize>,
    kit: Kit,
    sel: usize,
    outs: Outs,
    waves: HashMap<String, Wave>,
    aud: Audition,
    /// Le pad dont la note sonne (l'ecoute), et quand la couper si rien ne
    /// la relache.
    aud_pad: Option<usize>,
    aud_off: Option<Instant>,
    flash: Option<(String, Instant)>,
    ticks: u32,
    /// Le geste en cours sur un reglage (un pas d'annulation a sa fin).
    gesture: Option<P>,
    /// Un son pris par les fleches : le pad, depuis quand, son chargement
    /// vu ; il se joue une fois charge.
    browse_play: Option<(usize, Instant, bool)>,
    /// Le preset de kit pose, lu (son nom ; `None` : son fichier manque) :
    /// le point d'un preset modifie se mesure contre lui.
    kit_pre: Option<(String, Option<KitPreset>)>,
    /// Les presets de pad lus, par nom.
    pad_pre: HashMap<String, Option<PadPreset>>,
    /// Les sons du kit sont-ils sur le disque (par chemin) : un son absent
    /// se marque sur son pad, meme si l'effet ne tourne pas.
    exists: HashMap<String, bool>,
    /// Les kits d'usine a proposer (nom, infobulle) sur un kit sans son.
    offer: Vec<(&'static str, &'static str)>,
    /// Le projet dont les sons d'usine ont ete verifies.
    project: Option<(usize, String)>,
}

impl SmPart {
    pub fn new(r: &Reaper) -> SmPart {
        let place = Place::from_key(&r.ext_get(SECTION, "smp_place").unwrap_or_default())
            .unwrap_or(Place::Dock);
        SmPart {
            ask: Default::default(),
            bank_cat: [None; 2],
            view: View::new(),
            win: None,
            place,
            track: None,
            pinned: false,
            fx: None,
            kit: Kit::new(0),
            sel: 0,
            outs: Outs {
                last_pad: -1,
                ..Default::default()
            },
            waves: HashMap::new(),
            aud: Audition::default(),
            aud_pad: None,
            aud_off: None,
            flash: None,
            ticks: 0,
            gesture: None,
            browse_play: None,
            kit_pre: None,
            pad_pre: HashMap::new(),
            exists: HashMap::new(),
            offer: Vec::new(),
            project: None,
        }
    }

    /// Les kits d'usine a montrer : seulement si aucun pad n'a de son.
    fn kits(&self) -> &[(&'static str, &'static str)] {
        offered(&self.kit, &self.offer)
    }
}

fn offered<'a>(
    kit: &Kit,
    offer: &'a [(&'static str, &'static str)],
) -> &'a [(&'static str, &'static str)] {
    if kit.pads.iter().any(|p| p.path.is_some()) {
        &[]
    } else {
        offer
    }
}

/// Ecrit l'instrument dans `Effects/CP_Studio/` (s'il a change).
pub(crate) fn install_jsfx(r: &Reaper, host: &cp_sys::module::HostRef) {
    if INSTALLED.swap(true, Ordering::SeqCst) {
        return;
    }
    let Some(p) = r.resource_path().map(|p| p.join("Effects").join(FX_FILE)) else {
        return;
    };
    let cur = std::fs::read(&p)
        .map(|b| String::from_utf8_lossy(&b).replace('\r', ""))
        .ok();
    if cur.as_deref() == Some(JSFX) {
        return;
    }
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    match std::fs::write(&p, JSFX) {
        Ok(()) => host.info("Sampler : cp_sampler.jsfx ecrit dans Effects"),
        Err(e) => host.error(&format!("Sampler : cp_sampler.jsfx non ecrit ({e})")),
    }
}

fn item(id: u32, text: &str, checked: bool, enabled: bool) -> MenuItem<'_> {
    MenuItem {
        id,
        text,
        checked,
        enabled,
    }
}

/// Un son que REAPER sait lire (par son extension).
/// Le nom d'un fichier, sans son dossier.
fn file_name(p: &str) -> String {
    p.rsplit(['/', '\\']).next().unwrap_or(p).to_string()
}

/// L'ordre des noms comme l'explorateur : sans casse, les nombres comptes
/// comme des nombres (« Kick 2 » avant « Kick 10 »).
fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let (a, b) = (a.to_lowercase(), b.to_lowercase());
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                let mut na = String::new();
                while let Some(c) = x.peek().copied().filter(char::is_ascii_digit) {
                    na.push(c);
                    x.next();
                }
                let mut nb = String::new();
                while let Some(d) = y.peek().copied().filter(char::is_ascii_digit) {
                    nb.push(d);
                    y.next();
                }
                let (ta, tb) = (na.trim_start_matches('0'), nb.trim_start_matches('0'));
                let o = ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb));
                if o != Ordering::Equal {
                    return o;
                }
            }
            (Some(c), Some(d)) => {
                if c != d {
                    return c.cmp(&d);
                }
                x.next();
                y.next();
            }
        }
    }
}

fn is_audio(f: &str) -> bool {
    let e = std::path::Path::new(f)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    matches!(
        e.as_str(),
        "wav" | "aif" | "aiff" | "flac" | "mp3" | "ogg" | "wv" | "w64" | "caf" | "opus"
    )
}

impl App {
    fn smp_keep(&self, key: &str, value: &str) {
        if !selftest() {
            self.keep(key, value);
        }
    }

    fn smp_say(&mut self, s: impl Into<String>) {
        self.smp.flash = Some((s.into(), Instant::now()));
        self.smp.view.mark();
    }

    // -----------------------------------------------------------------------
    // Le kit de la piste
    // -----------------------------------------------------------------------

    fn smp_tk(&self) -> Option<Tk> {
        self.smp.track.as_deref().and_then(|g| self.r.xc_track(g))
    }

    /// L'effet CP Sampler de la piste (le premier).
    fn smp_find_fx(&self, t: Tk) -> Option<usize> {
        let r = self.r;
        (0..r.xc_fx_count(t)).find(|&i| {
            r.xc_fx_name(t, i).contains(FX_DESC)
                || r.xc_cfg(t, i, "fx_ident").is_some_and(|s| {
                    s.replace('\\', "/")
                        .to_lowercase()
                        .ends_with("cp_sampler.jsfx")
                })
        })
    }

    /// Les sons du kit d'une piste, par note (leurs noms : le fichier sans
    /// son dossier) : les rangs nommes de l'editeur. Vide : pas de kit.
    pub(crate) fn kit_names(&self, guid: &str) -> Vec<(i32, String)> {
        let r = self.r;
        let Some(t) = r.xc_track(guid) else {
            return Vec::new();
        };
        let Some(fx) = self.smp_find_fx(t) else {
            return Vec::new();
        };
        let Some(kit) = r.track_ext(guid, EXT_KEY).and_then(|s| Kit::from_ext(&s)) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for (i, pad) in kit.pads.iter().enumerate() {
            let Some(name) = pad.name() else { continue };
            let lo = r.xc_get_raw(t, fx, P::Key.index(i)).0.round() as i32;
            let hi = r.xc_get_raw(t, fx, P::KeyHigh.index(i)).0.round() as i32;
            for k in lo.max(0)..=hi.max(lo).min(127) {
                if !out.iter().any(|(n, _)| *n == k) {
                    out.push((k, name.clone()));
                }
            }
        }
        out.sort_by_key(|(k, _)| *k);
        out
    }

    /// Plus aucune piste montree : ce qu'on pose ensuite en fait une neuve.
    fn smp_blank(&mut self) {
        self.smp.track = None;
        self.smp_reload();
    }

    /// La piste montree, si elle a un kit.
    fn smp_shown_kit(&self) -> Option<String> {
        self.smp.fx?;
        self.smp.track.clone()
    }

    /// La piste choisie a change : son kit se relit.
    fn smp_follow(&mut self) {
        let r = self.r;
        // Une piste epinglee puis effacee : on suit la selection, et
        // « Annuler » qui la rend rend aussi l'epingle.
        let pin = r
            .proj_ext_get(PROJ, "pin")
            .filter(|g| r.xc_track(g).is_some());
        if self.smp.pinned != pin.is_some() {
            self.smp.pinned = pin.is_some();
            self.smp.view.mark();
        }
        let sel = pin.or_else(|| r.xc_selected().and_then(|t| r.xc_guid(t)));
        let want = match sel {
            Some(g) if g != "MASTER" => Some(g),
            _ => self.smp.track.clone(),
        };
        // La piste montree a disparu.
        let want = want.filter(|g| r.xc_track(g).is_some());
        if want != self.smp.track {
            self.smp.track = want;
            self.smp_reload();
        } else if let Some(t) = self.smp_tk() {
            let fx = self.smp_find_fx(t);
            if fx != self.smp.fx {
                self.smp_reload();
            }
        }
    }

    /// Epingle la piste, ou rend la vue a la piste choisie.
    fn smp_pin(&mut self, g: Option<&str>) {
        self.r.proj_ext_set(PROJ, "pin", g.unwrap_or(""));
        self.smp_follow();
        self.smp.view.mark();
    }

    /// Les kits du projet : en choisir un l'epingle.
    fn smp_track_menu(&mut self, x: f32, y: f32) {
        let r = self.r;
        let kits: Vec<(String, String)> = r
            .session_tracks(false)
            .into_iter()
            .filter(|t| {
                r.xc_track(&t.guid)
                    .is_some_and(|k| self.smp_find_fx(k).is_some())
            })
            .map(|t| (t.guid, t.name))
            .collect();
        let mut e: Vec<Option<MenuItem<'_>>> = kits
            .iter()
            .zip(1..)
            .map(|((g, n), id)| {
                let on = self.smp.track.as_ref() == Some(g);
                let n = if n.is_empty() { "Track" } else { n };
                Some(item(id, n, on, true))
            })
            .collect();
        if !e.is_empty() {
            e.push(None);
        }
        let follow = u32::MAX;
        let text = "Follow the selected track";
        e.push(Some(item(follow, text, !self.smp.pinned, true)));
        match self.smp_menu(x, y, &e) {
            0 => {}
            id if id == follow => self.smp_pin(None),
            id => {
                if let Some((g, _)) = kits.get(id as usize - 1) {
                    self.smp_pin(Some(g));
                }
            }
        }
    }

    /// Relit le kit de la piste montree : son effet, ses chemins, ses
    /// reglages.
    fn smp_reload(&mut self) {
        let r = self.r;
        self.smp.fx = None;
        self.smp.kit = Kit::new(0);
        self.smp.exists.clear();
        if let Some(t) = self.smp_tk() {
            self.smp.fx = self.smp_find_fx(t);
            let g = self.smp.track.clone().unwrap_or_default();
            if let Some(fx) = self.smp.fx {
                let saved = r.track_ext(&g, EXT_KEY).and_then(|s| Kit::from_ext(&s));
                let kid = r.xc_get_raw(t, fx, param::KIT).0 as u32;
                self.smp.kit = match saved {
                    Some(k) if k.kid == kid || kid == 0 => k,
                    // L'effet ajoute a la main, ou une piste copiee : le
                    // numero de l'effet fait foi, les chemins suivent.
                    Some(mut k) => {
                        k.kid = kid;
                        k
                    }
                    None => Kit::new(kid),
                };
                self.smp_read(true);
            }
        }
        self.smp_offer();
        self.smp_want_waves();
        self.smp.view.mark();
    }

    /// Les reglages (tous) et les sorties de l'effet.
    fn smp_read(&mut self, all: bool) {
        let (Some(t), Some(fx)) = (self.smp_tk(), self.smp.fx) else {
            return;
        };
        let r = self.r;
        if all {
            for (pad, pd) in self.smp.kit.pads.iter_mut().enumerate() {
                for p in P::ALL {
                    pd.v[p.k()] = r.xc_get_raw(t, fx, p.index(pad)).0;
                }
            }
            self.smp.kit.gain = r.xc_get_raw(t, fx, param::GAIN).0;
        }
        let get = |k: usize| r.xc_get_raw(t, fx, k).0;
        let ld = get(param::LOADING);
        let outs = Outs {
            loaded: get(param::LOADED).max(0.0) as u32,
            playing: get(param::PLAYING).max(0.0) as u32,
            errors: get(param::ERRORS).max(0.0) as u32,
            loading: (ld >= 1.0).then(|| (ld.floor() as usize - 1, (ld.fract() / 0.99) as f32)),
            last_pad: get(param::LAST_PAD) as i32,
            last_pos: get(param::LAST_POS),
            mailbox: get(param::MAILBOX),
        };
        if outs != self.smp.outs {
            self.smp.outs = outs;
            self.smp.view.mark();
        }
    }

    /// Le kit de la piste, pose s'il n'existe pas : l'effet (en tete de
    /// chaine : un instrument), son numero, sa boite. Une piste neuve si
    /// aucune n'est montree.
    fn smp_ensure_kit(&mut self) -> Option<(Tk, usize)> {
        let r = self.r;
        install_jsfx(&r, &self.host);
        let t = match self.smp_tk() {
            Some(t) => t,
            None => {
                let t = r.xc_insert_track_end()?;
                r.xc_set_track_name(t, "Kit");
                // Jouable tout de suite d'un clavier ou d'un controleur : toutes
                // les entrees MIDI, l'ecoute, et l'armement qui suit la
                // selection de la piste (comme un instrument neuf de REAPER).
                r.xc_set_track_value(t, "I_RECINPUT", (4096 | (63 << 5)) as f64);
                r.xc_set_track_value(t, "I_RECMON", 1.0);
                r.xc_set_track_value(t, "B_AUTO_RECARM", 1.0);
                r.xc_set_track_value(t, "I_RECARM", 1.0);
                self.smp.track = r.xc_guid(t);
                t
            }
        };
        if let Some(fx) = self.smp.fx.filter(|&f| f < r.xc_fx_count(t)) {
            return Some((t, fx));
        }
        // Apres les effets du systeme en tete de chaine (le sequenceur de FX
        // Constellation joue AVANT l'instrument), avant tout le reste.
        let at = (0..r.xc_fx_count(t))
            .take_while(|&i| cp_fxlist::is_internal(&r.xc_fx_name(t, i)))
            .count();
        let fx = self.fxc_quiet_add(t, FX_ADD, Some(at))?;
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |d| d.as_nanos() as u64);
        let kid = kid_from(seed ^ u64::from(self.smp.ticks));
        r.xc_set_raw(t, fx, param::KIT, kid as f64);
        self.smp.fx = Some(fx);
        let paths: Vec<Option<String>> = self.smp.kit.pads.iter().map(|p| p.path.clone()).collect();
        self.smp.kit = Kit::new(kid);
        for (i, p) in paths.into_iter().enumerate() {
            self.smp.kit.pads[i].path = p;
        }
        self.smp_read(true);
        Some((t, fx))
    }

    /// Ecrit ce que la piste garde et la boite aux lettres, puis monte le
    /// compteur : l'effet relit la boite a son prochain bloc.
    fn smp_publish(&mut self) {
        let (Some(t), Some(fx)) = (self.smp_tk(), self.smp.fx) else {
            return;
        };
        let r = self.r;
        let g = self.smp.track.clone().unwrap_or_default();
        r.set_track_ext(&g, EXT_KEY, &self.smp.kit.to_ext());
        // Les sons d'usine, avant que l'effet les cherche.
        self.smp_make_factory(self.smp.kit.pads.iter().filter_map(|p| p.path.as_deref()));
        let bank = r.xc_get_raw(t, fx, param::BANK).0.max(0.0) as usize;
        let rev = r.xc_get_raw(t, fx, param::REV).0.max(0.0) as u32;
        let dir = r
            .resource_path()
            .map(|p| p.join("Data").join("CP_Studio").join("sampler"));
        let next = match dir.map(|d| cp_sampler::mailbox::post(&d, &self.smp.kit, bank, rev)) {
            Some(Ok(n)) => n,
            e => {
                self.host
                    .error(&format!("Sampler : boite non ecrite ({e:?})"));
                rev + 1
            }
        };
        r.xc_set_raw(t, fx, param::REV, f64::from(next));
        self.smp_want_waves();
        self.smp.view.mark();
    }

    /// Ecrit un reglage d'un pad sur l'effet (et dans le modele).
    fn smp_set(&mut self, pad: usize, p: P, v: f64) {
        let v = p.clamp(v);
        self.smp.kit.pads[pad].v[p.k()] = v;
        if let (Some(t), Some(fx)) = (self.smp_tk(), self.smp.fx) {
            self.r.xc_set_raw(t, fx, p.index(pad), v);
        }
        self.smp.view.mark();
    }

    /// Des sons poses a partir du pad `first` (un par pad, les suivants
    /// ensuite).
    fn smp_load(&mut self, first: usize, files: Vec<String>) {
        let files: Vec<String> = files.into_iter().filter(|f| is_audio(f)).collect();
        if files.is_empty() {
            self.smp_say("No audio file");
            return;
        }
        let r = self.r;
        r.undo_begin();
        if self.smp_ensure_kit().is_none() {
            r.undo_end("CP Sampler: load a sound", -1);
            self.smp_say("The kit could not be created");
            return;
        }
        let mut n = 0;
        for (k, f) in files.into_iter().enumerate() {
            let pad = first + k;
            if pad >= PADS {
                break;
            }
            self.smp.kit.pads[pad].path = Some(presets::sample_path(&r, f));
            // Un son neuf : toute sa longueur.
            self.smp_set(pad, P::Start, 0.0);
            self.smp_set(pad, P::End, 1.0);
            n += 1;
        }
        self.smp_publish();
        r.undo_end(
            if n == 1 {
                "CP Sampler: load a sound"
            } else {
                "CP Sampler: load sounds"
            },
            -1,
        );
        self.smp.sel = first.min(PADS - 1);
    }

    // -----------------------------------------------------------------------
    // Les formes d'onde
    // -----------------------------------------------------------------------

    /// Chaque son des pads se lit une fois par le moteur, pour ses pics ; et
    /// on sait s'il est sur le disque.
    fn smp_want_waves(&mut self) {
        let paths: Vec<String> = self
            .smp
            .kit
            .pads
            .iter()
            .filter_map(|p| p.path.clone())
            .collect();
        for p in &paths {
            if !self.smp.exists.contains_key(p) {
                let ok = presets::sample_exists(&self.r, p);
                self.smp.exists.insert(p.clone(), ok);
            }
        }
        for p in paths {
            if !self.smp.waves.contains_key(&p) {
                // Le moteur veut un chemin entier.
                let file = presets::sample_file(&self.r, &p)
                    .map_or_else(|| p.clone(), |f| f.to_string_lossy().into_owned());
                let ticket = self.host.audio_load(&file);
                self.smp.waves.insert(
                    p,
                    Wave {
                        ticket,
                        peaks: None,
                        mini: None,
                        failed: ticket == 0,
                    },
                );
            }
        }
    }

    /// Les sons lus : leurs pics, puis le moteur les rend.
    fn smp_poll_waves(&mut self) {
        let pending: Vec<(String, u32)> = self
            .smp
            .waves
            .iter()
            .filter(|(_, w)| w.peaks.is_none() && !w.failed)
            .map(|(p, w)| (p.clone(), w.ticket))
            .collect();
        for (path, ticket) in pending {
            match self.host.audio_poll(ticket) {
                AudioLoad::Pending => {}
                AudioLoad::Failed(_) => {
                    if let Some(w) = self.smp.waves.get_mut(&path) {
                        w.failed = true;
                    }
                }
                AudioLoad::Ready(clip) => {
                    let Some(info) = self.host.audio_info(clip) else {
                        continue;
                    };
                    // Les pics de tout le fichier : il doit etre decode.
                    if info.decoded < info.frames {
                        continue;
                    }
                    let frames = info.frames.max(1) as f64;
                    let cols = |n: usize| -> Vec<(f32, f32)> {
                        let mut mn = vec![0.0f32; n];
                        let mut mx = vec![0.0f32; n];
                        let got = self.host.audio_peaks(
                            clip,
                            None,
                            0.0,
                            frames / n as f64,
                            &mut mn,
                            &mut mx,
                        );
                        mn.iter()
                            .zip(&mx)
                            .take(got)
                            .map(|(a, b)| (*a, *b))
                            .collect()
                    };
                    let peaks = cols(WAVE_COLS);
                    let mini = cols(MINI_COLS);
                    self.host.audio_release(clip);
                    if let Some(w) = self.smp.waves.get_mut(&path) {
                        w.peaks = Some(peaks);
                        w.mini = Some(mini);
                    }
                    self.smp.view.mark();
                }
            }
        }
    }

    // -----------------------------------------------------------------------
    // Les gestes
    // -----------------------------------------------------------------------

    fn smp_act(&mut self, acts: Vec<Act>) {
        for a in acts {
            if let Act::Pop(ctx, out) = a {
                if let cp_ui::pop::Out::Bank(b) = out {
                    self.smp_bank_out(ctx, b);
                } else if out == cp_ui::pop::Out::Closed {
                    self.smp.ask.cancel();
                } else if let Some(g) = self.smp.ask.answer(&out) {
                    self.smp_act(vec![g]);
                }
                self.smp.view.mark();
                continue;
            }
            let top = self.smp.ask.begin(&a);
            self.smp_act_one(a);
            self.smp.ask.end(top);
        }
    }

    fn smp_act_one(&mut self, a: Act) {
        let r = self.r;
        match a {
            Act::Pop(..) => {}
            Act::Select(i) => {
                if i < PADS && i != self.smp.sel {
                    self.smp.sel = i;
                    self.smp.view.mark();
                }
            }
            Act::Play(i) => self.smp_play(i),
            Act::Release(i) => {
                if self.smp.aud_pad == Some(i) {
                    self.smp_audition_off();
                }
            }
            Act::Swap(a, b) => {
                if self.smp.fx.is_none() {
                    return;
                }
                r.undo_begin();
                let w = self.smp.kit.swap(a, b);
                if let (Some(t), Some(fx)) = (self.smp_tk(), self.smp.fx) {
                    for (k, v) in w {
                        r.xc_set_raw(t, fx, k, v);
                    }
                }
                self.smp_publish();
                r.undo_end("CP Sampler: swap two pads", -1);
                self.smp.sel = b;
            }
            Act::Set { pad, p, v, phase } => {
                if self.smp.fx.is_none() || pad >= PADS {
                    return;
                }
                self.smp_set(pad, p, v);
                match phase {
                    Phase::Begin => self.smp.gesture = Some(p),
                    Phase::Move => {}
                    Phase::End => {
                        self.smp.gesture = None;
                        r.undo_point(&format!("CP Sampler: pad {} {}", pad + 1, label(p)));
                    }
                }
            }
            Act::Toggle(pad, f) => {
                if self.smp.fx.is_none() || pad >= PADS {
                    return;
                }
                let cur = self.smp.kit.pads[pad].flags();
                self.smp_set(pad, P::Flags, f64::from(cur ^ f));
                r.undo_point(&format!("CP Sampler: pad {} {}", pad + 1, flag_label(f)));
            }
            Act::Menu { pad, x, y } => self.smp_pad_menu(pad, x, y),
            Act::CopyPad(a, b) => {
                if self.smp.fx.is_none() {
                    return;
                }
                r.undo_begin();
                let w = self.smp.kit.copy(a, b);
                if let (Some(t), Some(fx)) = (self.smp_tk(), self.smp.fx) {
                    for (k, v) in w {
                        r.xc_set_raw(t, fx, k, v);
                    }
                }
                self.smp_publish();
                r.undo_end("CP Sampler: copy a pad", -1);
            }
            Act::ClearPad(pad) => {
                if self.smp.kit.pads[pad].path.is_some() {
                    r.undo_begin();
                    self.smp.kit.pads[pad].path = None;
                    self.smp_publish();
                    r.undo_end("CP Sampler: clear a pad", -1);
                }
            }
            Act::ChokeMenu { pad, x, y } => {
                let cur = self.smp.kit.pads[pad].get(P::Choke).round() as u32;
                let mut items = vec![Some(item(100, "Choke off", cur == 0, true))];
                let labels: Vec<String> = (1..=8).map(|g| format!("Choke group {g}")).collect();
                for (g, l) in labels.iter().enumerate() {
                    items.push(Some(item(101 + g as u32, l, cur == g as u32 + 1, true)));
                }
                let id = self.smp_menu(x, y, &items);
                if (100..=108).contains(&id) {
                    self.smp_set(pad, P::Choke, f64::from(id - 100));
                    r.undo_point(&format!("CP Sampler: pad {} choke", pad + 1));
                }
            }
            Act::OutMenu { pad, x, y } => {
                let cur = self.smp.kit.pads[pad].get(P::Out).round() as u32;
                let labels: Vec<String> = (0..8)
                    .map(|o| format!("Out {}/{}", 2 * o + 1, 2 * o + 2))
                    .collect();
                let items: Vec<Option<MenuItem<'_>>> = labels
                    .iter()
                    .enumerate()
                    .map(|(o, l)| Some(item(200 + o as u32, l, cur == o as u32, true)))
                    .collect();
                let id = self.smp_menu(x, y, &items);
                if (200..208).contains(&id) {
                    self.smp_set(pad, P::Out, f64::from(id - 200));
                    r.undo_point(&format!("CP Sampler: pad {} output", pad + 1));
                }
            }
            Act::Help { x, y } => self.smp_help(x, y),
            Act::Pin => {
                let g = self.smp.track.clone().filter(|_| !self.smp.pinned);
                self.smp_pin(g.as_deref());
            }
            Act::TrackMenu { x, y } => self.smp_track_menu(x, y),
            Act::Browse { pad, dir } => self.smp_browse(pad, dir),
            Act::LoadKit(i) => {
                if let Some(&(name, _)) = self.smp.kits().get(i) {
                    self.smp_preset_load(cp_samplerview::Level::Kit, name);
                }
            }
            Act::DockGrab => {
                if let Some(h) = self.smp.win.as_ref().map(|w| w.hwnd) {
                    self.dock_grab(h);
                }
            }
            Act::DockSwitch(i) => {
                if let Some(h) = self.smp.win.as_ref().map(|w| w.hwnd) {
                    self.dock_switch(h, i);
                }
            }
            Act::DockClose(i) => {
                if let Some(h) = self.smp.win.as_ref().map(|w| w.hwnd) {
                    self.dock_close(h, i);
                }
            }
            Act::ViewMenu { x, y } => {
                let e = self.smp_place_entries();
                let id = self.smp_tree(x, y, &e);
                self.smp_place_pick(id);
            }
            a @ (Act::PresetStep(..)
            | Act::PresetSave(_)
            | Act::PresetMenu { .. }
            | Act::PresetContext { .. }) => self.smp_preset_act(a),
        }
    }

    /// Le son d'avant ou d'apres du dossier du son du pad (dans l'ordre des
    /// noms, les nombres comptes comme des nombres ; le dossier boucle),
    /// pose sur le meme pad, puis joue des qu'il est charge.
    fn smp_browse(&mut self, pad: usize, dir: i32) {
        let Some(cur) = self.smp.kit.pads.get(pad).and_then(|p| p.path.clone()) else {
            return;
        };
        let path = presets::sample_file(&self.r, &cur).unwrap_or_else(|| cur.clone().into());
        let Some(folder) = path.parent() else { return };
        let mut files: Vec<String> = std::fs::read_dir(folder)
            .map(|rd| {
                rd.filter_map(|e| e.ok())
                    .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
                    .map(|e| e.path().to_string_lossy().into_owned())
                    .filter(|f| is_audio(f))
                    .collect()
            })
            .unwrap_or_default();
        if files.is_empty() {
            self.smp_say("No sound in this folder");
            return;
        }
        files.sort_by(|a, b| natural_cmp(&file_name(a), &file_name(b)));
        let me = file_name(&cur).to_lowercase();
        let n = files.len() as i32;
        let next = match files.iter().position(|f| file_name(f).to_lowercase() == me) {
            Some(i) => (i as i32 + dir).rem_euclid(n) as usize,
            // Le son n'y est plus : le premier (ou le dernier).
            None => {
                if dir > 0 {
                    0
                } else {
                    n as usize - 1
                }
            }
        };
        let f = files[next].clone();
        if file_name(&f).to_lowercase() == me {
            return;
        }
        self.smp_load(pad, vec![f]);
        self.smp.browse_play = Some((pad, Instant::now(), false));
    }

    /// Un pad joue : sa note passe par la piste (ses effets, l'instrument),
    /// tenue jusqu'au relacher.
    fn smp_play(&mut self, i: usize) {
        if i >= PADS {
            return;
        }
        self.smp.sel = i;
        self.smp.view.mark();
        let Some(track) = self.smp.track.clone().filter(|_| self.smp.fx.is_some()) else {
            return;
        };
        let pad = &self.smp.kit.pads[i];
        if pad.path.is_none() {
            return;
        }
        let note = if pad.chromatic() {
            pad.get(P::Root)
        } else {
            pad.get(P::Key)
        } as i32;
        self.smp.aud.start(&self.r, &track, note, 0, 110);
        self.smp.aud_pad = Some(i);
        // Une note jamais relachee (la souris perdue) se coupe seule.
        self.smp.aud_off = Some(Instant::now() + std::time::Duration::from_secs(20));
    }

    fn smp_audition_off(&mut self) {
        self.smp.aud.stop();
        self.smp.aud_pad = None;
        self.smp.aud_off = None;
    }

    fn smp_pad_menu(&mut self, pad: usize, x: f32, y: f32) {
        let p = &self.smp.kit.pads[pad];
        let loaded = p.path.is_some();
        let chrom = p.chromatic();
        let items = [
            Some(item(
                1,
                "Chromatic (one sound across the keyboard)",
                chrom,
                loaded,
            )),
            None,
            Some(item(2, "Clear the pad", false, loaded)),
        ];
        let id = self.smp_menu(x, y, &items);
        let r = self.r;
        match id {
            1 => {
                let key = (cp_sampler::BASE_NOTE as usize + pad) as f64;
                r.undo_begin();
                if chrom {
                    self.smp_set(pad, P::Key, key);
                    self.smp_set(pad, P::KeyHigh, key);
                    self.smp_set(pad, P::Root, key);
                } else {
                    self.smp_set(pad, P::Key, 0.0);
                    self.smp_set(pad, P::KeyHigh, 127.0);
                    self.smp_set(pad, P::Root, 60.0);
                }
                r.undo_end("CP Sampler: chromatic pad", -1);
            }
            2 => {
                r.undo_begin();
                self.smp.kit.pads[pad].path = None;
                self.smp_publish();
                r.undo_end("CP Sampler: clear a pad", -1);
            }
            _ => {}
        }
    }

    fn smp_help(&mut self, x: f32, y: f32) {
        let lines = [
            "Pin: stay on this kit whatever track you select",
            "Pad: play it (hold for held pads)",
            "Drag a pad onto another: swap them (Ctrl: copy)",
            "Alt+click a pad: clear it",
            "Right-click a pad: chromatic, clear",
            "Drop audio files on a pad: load them (the next pads too)",
            "Knob: drag up/down (Shift: fine), double-click: default",
            "Waveform handles: start and end of the sound",
            "‹ ›: previous, next preset (KIT: the whole kit, PAD: the selected pad)",
            "Preset name: the list, save as, save with the sample",
            "Right-click a preset: rename, delete",
            "Save icon: save over your preset (or name a new one)",
        ];
        let e: Vec<cp_ui::pop::Entry> = lines
            .iter()
            .map(|l| {
                let (g, what) = l.split_once(": ").unwrap_or(("", l));
                cp_ui::pop::Entry::item(0, what).hint(g)
            })
            .collect();
        self.smp.view.open_pop(Pop::menu(0, e, x, y));
        self.smp_kick();
    }

    /// Un menu en popover : 0 tant que le choix n'est pas fait.
    fn smp_menu(&mut self, x: f32, y: f32, items: &[Option<MenuItem<'_>>]) -> u32 {
        let e = ui::flat_to_tree(items);
        self.smp_tree(x, y, &e)
    }

    fn smp_tree(&mut self, x: f32, y: f32, e: &[MenuEntry]) -> u32 {
        match self.smp.ask.pick(e) {
            Ask::Ready(id) => id,
            Ask::Open => {
                let pe = e.iter().map(MenuEntry::to_pop).collect();
                self.smp.view.open_pop(Pop::menu(0, pe, x, y));
                self.smp_kick();
                0
            }
            Ask::Skip => 0,
        }
    }

    // -----------------------------------------------------------------------
    // La fenetre
    // -----------------------------------------------------------------------

    pub(crate) fn smp_toggle(&mut self) {
        if self.smp.win.as_ref().is_some_and(|w| ui::is_shown(w.hwnd)) && !self.smp_hidden_in_band()
        {
            self.queue(WinOp::SmpClose);
        } else {
            self.queue(WinOp::SmpOpen);
        }
    }

    fn smp_hidden_in_band(&self) -> bool {
        self.smp
            .win
            .as_ref()
            .is_some_and(|w| w.place == Place::Arrange)
            && !self.smp_in_band()
    }

    pub(crate) fn smp_in_band(&self) -> bool {
        let Some(w) = &self.smp.win else { return false };
        let (st, h) = self.host.place_state(PLACE_ARRANGE);
        st == PLACE_HELD && h == Some(w.hwnd)
    }

    pub(crate) fn smp_open(&mut self) {
        install_jsfx(&self.r, &self.host);
        if let Some(w) = &self.smp.win {
            let h = w.hwnd;
            match w.place {
                Place::Dock => self.r.dock_activate(h),
                Place::Float => win::show(h),
                Place::Arrange => {
                    if !self.smp_in_band() && self.host.place_take(PLACE_ARRANGE, Some(h), true) {
                        self.smp_render(true);
                    }
                }
            }
            ui::set_focus(h);
            self.smp_follow();
            self.smp_render(true);
            return;
        }
        let place = self.smp.place;
        let mode = match place {
            Place::Arrange => VIEW_PLACED,
            Place::Dock => VIEW_DOCK,
            Place::Float => VIEW_FLOAT,
        };
        let Some(hwnd) = self.host.create_view(TITLE, IDENT, -1, -1, 820, 520, mode) else {
            self.host
                .error("la fenetre du Sampler n'a pas pu etre creee");
            return;
        };
        if place == Place::Arrange && !self.host.place_take(PLACE_ARRANGE, Some(hwnd), false) {
            self.host.destroy_window(hwnd);
            self.smp.place = Place::Dock;
            self.smp_open();
            return;
        }
        self.smp_offer();
        self.smp_adopt(hwnd);
        if place == Place::Arrange {
            self.host.place_take(PLACE_ARRANGE, Some(hwnd), true);
            self.smp_render(true);
        }
        ui::set_focus(hwnd);
        self.smp_keep("smp_open", "1");
    }

    pub(crate) fn smp_adopt(&mut self, hwnd: Hwnd) {
        let scale = ui::dpi(hwnd) as f32 / 96.0;
        let r = self.r;
        self.smp.win = Some(SmWin {
            hwnd,
            place: self.smp.place,
            frame: crate::frame::Frame::default(),
            theme: self.reaper_theme(scale),
            theme_key: LOOK.iter().map(|k| r.theme_color(k)).collect(),
            tracking: false,
            closing: false,
            tip: None,
            hover: (None, Instant::now()),
        });
        cp_sys::shell::accept_files(hwnd, true);
        self.smp_follow();
        self.smp.view.mark();
        self.smp_render(true);
    }

    pub(crate) fn smp_shutdown(&mut self) {
        let h = self.smp.win.as_ref().map_or(0, |w| w.hwnd.0);
        if let Some(w) = &self.smp.win {
            self.host.frames(w.hwnd, false);
        }
        self.smp_audition_off();
        self.r.ext_set(SECTION, "smp_hwnd", &h.to_string(), false);
    }

    pub(crate) fn smp_close(&mut self, user: bool) {
        let in_band = self.smp_in_band();
        self.smp_audition_off();
        if let Some(w) = &mut self.smp.win {
            w.closing = true;
            let h = w.hwnd;
            if in_band {
                self.host.place_take(PLACE_ARRANGE, None, false);
            }
            self.host.destroy_window(h);
        }
        self.smp.win = None;
        if user {
            self.smp_keep("smp_open", "0");
        }
    }

    pub(crate) fn smp_set_place(&mut self, p: Place) {
        let reopen = self.smp.win.as_ref().is_some_and(|w| w.place != p);
        self.smp.place = p;
        self.smp_keep("smp_place", p.key());
        if reopen {
            self.smp_close(false);
        }
        self.smp_open();
    }

    /// Les choix de place de la fenetre (et la poignee du docker).
    pub(crate) fn smp_place_entries(&self) -> Vec<MenuEntry> {
        let p = self.smp.place;
        let open = self.smp.win.is_some();
        let items = [
            Some(item(1, "Show in arrange view", p == Place::Arrange, true)),
            Some(item(2, "Dock in docker", p == Place::Dock, true)),
            Some(item(3, "Floating window", p == Place::Float, true)),
            None,
            Some(item(
                20,
                "Docker handle: auto",
                self.handle_mode() == 0,
                true,
            )),
            Some(item(
                21,
                "Docker handle: always",
                self.handle_mode() == 1,
                true,
            )),
            Some(item(
                22,
                "Docker handle: never",
                self.handle_mode() == 2,
                true,
            )),
            None,
            Some(item(4, "Close the Sampler", false, open)),
        ];
        ui::flat_to_tree(&items)
    }

    pub(crate) fn smp_place_pick(&mut self, id: u32) {
        match id {
            k @ 20..=22 => self.set_handle_mode((k - 20) as u8),
            1 => self.queue(WinOp::SmpPlace(Place::Arrange)),
            2 => self.queue(WinOp::SmpPlace(Place::Dock)),
            3 => self.queue(WinOp::SmpPlace(Place::Float)),
            4 => self.queue(WinOp::SmpClose),
            _ => {}
        }
    }

    fn smp_theme(&self) -> Theme {
        self.smp
            .win
            .as_ref()
            .map_or_else(|| Theme::dark(1.0), |w| w.theme.clone())
    }

    fn smp_want_frames(&mut self, on: bool) {
        if let Some(w) = &mut self.smp.win {
            if on {
                w.frame.wake();
            }
            if w.frame.frames_on != on {
                w.frame.frames_on = on;
                self.host.frames(w.hwnd, on);
            }
        }
    }

    pub(crate) fn smp_kick(&mut self) {
        let on = self.smp.win.as_ref().is_some_and(|w| w.frame.frames_on);
        if !on {
            self.smp_render(false);
        }
        self.smp_want_frames(true);
    }

    /// Quelque chose bouge seul (un pad joue, un son se charge) : les images
    /// tournent, et les sorties de l'effet se lisent a chaque image.
    fn smp_moving(&self) -> bool {
        self.smp.outs.playing != 0 || self.smp.outs.loading.is_some() || self.smp.view.holding()
    }

    /// Le nom de la piste du kit ; `None` : pas de kit.
    fn smp_track_name(&self) -> Option<String> {
        self.smp
            .track
            .as_deref()
            .filter(|_| self.smp.fx.is_some())
            .and_then(|g| self.r.xc_track(g))
            .map(|t| self.r.xc_track_name(t).0)
    }

    pub(crate) fn smp_render(&mut self, force: bool) {
        if self.smp.win.is_none() {
            return;
        }
        let pre = self.smp_preset_info();
        let track_name = self.smp_track_name();
        let Some(w) = self.smp.win.as_mut() else {
            return;
        };
        if !win::is_window(w.hwnd) {
            return;
        }
        let rc = ui::client_rect(w.hwnd);
        let (cw, ch) = (rc.right - rc.left, rc.bottom - rc.top);
        if cw <= 0 || ch <= 0 {
            return;
        }
        let scale = ui::dpi(w.hwnd) as f32 / 96.0;
        if (scale - w.theme.scale).abs() > 0.01 {
            let th = self.reaper_theme(scale);
            let Some(w) = self.smp.win.as_mut() else {
                return;
            };
            w.theme = th;
            self.smp.view.mark();
        }
        let Some(w) = self.smp.win.as_mut() else {
            return;
        };
        if w.frame.resize(cw, ch) || force {
            self.smp.view.mark();
        }
        if !self.smp.view.dirty() {
            w.frame.show(w.hwnd, &[], &[]);
            return;
        }
        self.smp.view.clean();
        let damage = vec![IRect::new(0, 0, cw, ch)];
        let msg = self.smp.flash.as_ref().map(|f| f.0.clone());
        // Champ par champ : la fenetre (`w`) reste empruntee a cote.
        let (view, kit, waves, outs, sel, exists) = (
            &mut self.smp.view,
            &self.smp.kit,
            &self.smp.waves,
            &self.smp.outs,
            self.smp.sel,
            &self.smp.exists,
        );
        let kits = offered(kit, &self.smp.offer);
        let shown = Shown::of(kit, outs);
        let infos = shown.infos(kit, outs, waves, exists);
        let pad = &kit.pads[sel];
        let wave = pad
            .path
            .as_ref()
            .and_then(|p| waves.get(p))
            .and_then(|w| w.peaks.as_deref());
        let play_pos = (outs.last_pad == sel as i32 && outs.playing & (1 << sel) != 0)
            .then_some(outs.last_pos);
        let d = Data {
            track: track_name.as_deref(),
            pinned: self.smp.pinned,
            pads: &infos,
            sel,
            pad,
            wave,
            play_pos,
            msg: msg.as_deref(),
            presets: pre.view(),
            kits,
        };
        let (text, icons, th) = (&mut self.text, &mut self.icons, &w.theme);
        w.frame.paint(&damage, &mut self.scratch, |cv| {
            view.draw(cv, text, icons, th, &d, cw as f32, ch as f32);
        });
        w.frame.show(w.hwnd, &damage, &[]);
    }

    /// Un evenement pour la vue ; ce qu'elle rend s'execute.
    pub(crate) fn smp_feed(&mut self, ev: Ev) {
        let th = self.smp_theme();
        let msg = self.smp.flash.as_ref().map(|f| f.0.clone());
        let pre = self.smp_preset_info();
        let acts = {
            let SmPart {
                view,
                kit,
                waves,
                outs,
                sel,
                exists,
                offer,
                ..
            } = &mut self.smp;
            let shown = Shown::of(kit, outs);
            let infos = shown.infos(kit, outs, waves, exists);
            let pad = &kit.pads[*sel];
            let wave = pad
                .path
                .as_ref()
                .and_then(|p| waves.get(p))
                .and_then(|w| w.peaks.as_deref());
            let d = Data {
                track: None,
                pinned: false,
                pads: &infos,
                sel: *sel,
                pad,
                wave,
                play_pos: None,
                msg: msg.as_deref(),
                presets: pre.view(),
                kits: offered(kit, offer),
            };
            view.event(&d, &th, &ev)
        };
        if !acts.is_empty() {
            self.smp_act(acts);
        }
        self.smp_kick();
    }

    fn smp_tip(&mut self) {
        let holding = self.smp.view.holding();
        let text = if holding {
            None
        } else {
            let pre = self.smp_preset_info();
            let track = self.smp_track_name();
            let SmPart {
                view,
                kit,
                waves,
                outs,
                sel,
                exists,
                ..
            } = &self.smp;
            let shown = Shown::of(kit, outs);
            let infos = shown.infos(kit, outs, waves, exists);
            let d = Data {
                track: track.as_deref(),
                pinned: self.smp.pinned,
                pads: &infos,
                sel: *sel,
                pad: &kit.pads[*sel],
                wave: None,
                play_pos: None,
                msg: None,
                presets: pre.view(),
                kits: self.smp.kits(),
            };
            view.tip(&d)
        };
        let Some(w) = self.smp.win.as_mut() else {
            return;
        };
        if text != w.hover.0 {
            w.hover = (text, Instant::now());
            if let Some(t) = &mut w.tip {
                t.hide();
            }
            return;
        }
        let shown = w.tip.as_ref().is_some_and(|t| t.is_shown());
        let Some(text) = w.hover.0.clone() else {
            return;
        };
        if shown || w.hover.1.elapsed().as_secs_f64() < 0.6 {
            return;
        }
        let (sx, sy) = ui::cursor_pos();
        if w.tip.is_none() {
            w.tip = crate::tip::Tip::new(w.hwnd);
        }
        if let Some(t) = &mut w.tip {
            t.show(
                &text,
                sx + 12,
                sy + 20,
                &w.theme,
                &mut self.text,
                &mut self.scratch,
            );
        }
    }

    pub(crate) fn smp_tick(&mut self) {
        self.smp.ticks = self.smp.ticks.wrapping_add(1);
        if self.smp.ticks == 1 {
            install_jsfx(&self.r, &self.host);
        }
        self.smp.aud.tick();
        if self.smp.aud_off.is_some_and(|t| Instant::now() >= t) {
            self.smp_audition_off();
        }
        // Un projet ouvert : ses sons d'usine sont-ils la ?
        if self.smp.ticks % 30 == 20 {
            self.smp_factory_watch();
        }
        // Le son pris par les fleches : joue une fois charge (ou au bout
        // d'une seconde et demie).
        if let Some((pad, t0, seen)) = self.smp.browse_play {
            self.smp_read(false);
            let loading = self.smp.outs.loading.is_some_and(|l| l.0 == pad);
            let seen = seen || loading;
            let late = t0.elapsed().as_secs_f64() > 1.5;
            if (seen && !loading) || late {
                self.smp.browse_play = None;
                self.smp_audition_off();
                self.smp_play(pad);
                self.smp.aud_off = Some(Instant::now() + std::time::Duration::from_millis(1500));
            } else {
                self.smp.browse_play = Some((pad, t0, seen));
            }
        }
        if self
            .smp
            .flash
            .as_ref()
            .is_some_and(|f| f.1.elapsed().as_secs_f64() > 2.5)
        {
            self.smp.flash = None;
            self.smp.view.mark();
        }
        let Some(hwnd) = self.smp.win.as_ref().map(|w| w.hwnd) else {
            return;
        };
        if !ui::is_shown(hwnd) {
            return;
        }
        if self.smp.gesture.is_none() && !self.smp.view.holding() {
            self.smp_follow();
            // Les reglages (l'automation, FX Constellation, l'annulation les
            // changent aussi), trois fois par seconde.
            if self.smp.ticks % 10 == 0 {
                let before: Vec<[f64; cp_sampler::PER_PAD]> =
                    self.smp.kit.pads.iter().map(|p| p.v).collect();
                let gain = self.smp.kit.gain;
                self.smp_read(true);
                if self.smp.kit.pads.iter().map(|p| p.v).collect::<Vec<_>>() != before
                    || self.smp.kit.gain != gain
                {
                    self.smp.view.mark();
                }
                // Un son absent revient-il (un disque rebranche) ?
                if self.smp.ticks % 90 == 0 && self.smp.exists.values().any(|v| !v) {
                    let r = self.r;
                    let mut changed = false;
                    for (p, ok) in self.smp.exists.iter_mut().filter(|(_, ok)| !**ok) {
                        if presets::sample_exists(&r, p) {
                            *ok = true;
                            changed = true;
                        }
                    }
                    if changed {
                        self.smp.view.mark();
                    }
                }
                // Une annulation ramene la piste : ses chemins aussi.
                let g = self.smp.track.clone().unwrap_or_default();
                if let Some(k) = self
                    .r
                    .track_ext(&g, EXT_KEY)
                    .and_then(|s| Kit::from_ext(&s))
                {
                    if k.kid == self.smp.kit.kid {
                        let mut changed = false;
                        for (i, p) in k.pads.iter().enumerate() {
                            if p.path != self.smp.kit.pads[i].path {
                                self.smp.kit.pads[i].path = p.path.clone();
                                changed = true;
                            }
                            if p.preset != self.smp.kit.pads[i].preset {
                                self.smp.kit.pads[i].preset = p.preset.clone();
                                self.smp.view.mark();
                            }
                        }
                        if k.preset != self.smp.kit.preset {
                            self.smp.kit.preset = k.preset;
                            self.smp.view.mark();
                        }
                        if changed {
                            self.smp_want_waves();
                            self.smp.view.mark();
                        }
                    }
                }
            }
        }
        self.smp_poll_waves();
        if self.smp.ticks % 10 == 0 {
            let key: Vec<_> = LOOK.iter().map(|k| self.r.theme_color(k)).collect();
            if let Some(w) = &self.smp.win {
                if w.theme_key != key {
                    let sc = w.theme.scale;
                    let th = self.reaper_theme(sc);
                    if let Some(w) = &mut self.smp.win {
                        w.theme = th;
                        w.theme_key = key;
                    }
                    self.smp.view.mark();
                }
            }
        }
        self.smp_tip();
        // Ce qui bouge seul se lit a l'image (fluide tout le temps) ; sinon
        // les sorties au battement.
        self.smp_read(false);
        if self.smp_moving() {
            self.smp_want_frames(true);
        } else {
            self.smp_render(false);
        }
    }

    pub(crate) fn smp_wnd(&mut self, m: &WinMsg) -> Option<isize> {
        let hwnd = self.smp.win.as_ref()?.hwnd;
        if m.hwnd != hwnd {
            return None;
        }
        let (x, y) = (lo16(m.lp), hi16(m.lp));
        let md = mods_of(m);
        match m.msg {
            cp_sys::shell::WM_DROPFILES => {
                let (files, dx, dy) = cp_sys::shell::take_drop(m.wp);
                let pad = self
                    .smp
                    .view
                    .pad_at(dx as f32, dy as f32)
                    .unwrap_or(self.smp.sel);
                self.smp_load(pad, files);
                self.smp_kick();
                Some(0)
            }
            WM_CP_FRAME => {
                self.smp_read(false);
                if self.smp_moving() {
                    self.smp.view.mark();
                }
                self.smp_render(false);
                let idle = self.smp.win.as_ref().is_none_or(|w| w.frame.idle());
                if !self.smp_moving() && idle {
                    self.smp_want_frames(false);
                }
                Some(0)
            }
            WM_CP_ACCEL => {
                let Some(k) = key_event(m) else {
                    return Some(0);
                };
                let vk = k.wp as u32;
                // Un popover ouvert prend ses touches ; sinon les fleches
                // choisissent un pad, le reste va a REAPER.
                use cp_ui::pop::KeyRoute;
                let route = self.smp.view.key_route(vk, md);
                let typing = self.smp.view.pop.as_ref().is_some_and(|p| p.wants_text());
                Some(match (k.message, route) {
                    // Le nom d'un preset se tape : le caractere va a la
                    // fenetre (WM_CHAR), jamais a REAPER.
                    (msg::CHAR | msg::SYSCHAR, _) => {
                        if typing {
                            -1
                        } else {
                            0
                        }
                    }
                    (_, KeyRoute::Pass) => 0,
                    (_, KeyRoute::Text) => -1,
                    (msg::KEYDOWN | msg::SYSKEYDOWN, KeyRoute::Eat) => {
                        self.last_mods = md;
                        self.smp_feed(Ev::Key {
                            vk,
                            mods: md,
                            text: None,
                        });
                        1
                    }
                    (_, KeyRoute::Eat) => 1,
                })
            }
            msg::GETDLGCODE => Some(0x0004 | 0x0080 | 0x0001),
            // Une touche rendue a la fenetre (une saisie ouverte) : la
            // fleche, Retour arriere... puis son caractere.
            msg::KEYDOWN | msg::SYSKEYDOWN if self.smp.view.pop.is_some() => {
                self.smp_feed(Ev::Key {
                    vk: m.wp as u32,
                    mods: md,
                    text: None,
                });
                Some(0)
            }
            msg::CHAR => {
                if let Some(c) = char::from_u32(m.wp as u32) {
                    self.smp_feed(Ev::Char(c));
                }
                Some(0)
            }
            msg::SIZE => {
                self.smp.view.mark();
                self.smp_render(true);
                Some(0)
            }
            msg::PAINT => {
                drop(win::Paint::begin(hwnd));
                let shown = self.smp.win.as_mut().is_some_and(|w| w.frame.repaint(hwnd));
                if !shown {
                    self.smp_render(true);
                }
                Some(0)
            }
            msg::ERASEBKGND => Some(1),
            msg::SETCURSOR if (m.lp & 0xFFFF) == 1 => {
                Self::mouse_over(hwnd)?;
                ui::set_pointer(self.smp.view.cursor());
                Some(1)
            }
            msg::MOUSEMOVE => {
                if let Some(w) = &mut self.smp.win {
                    if !w.tracking {
                        w.tracking = true;
                        ui::track_leave(hwnd);
                    }
                }
                self.smp_feed(Ev::Move { x, y, mods: md });
                Some(0)
            }
            msg::MOUSELEAVE => {
                if let Some(w) = &mut self.smp.win {
                    w.tracking = false;
                }
                if !self.smp.view.holding() {
                    self.smp_feed(Ev::Leave);
                }
                Some(0)
            }
            msg::LBUTTONDOWN
            | msg::LBUTTONDBLCLK
            | msg::RBUTTONDOWN
            | msg::RBUTTONDBLCLK
            | msg::MBUTTONDOWN
            | msg::MBUTTONDBLCLK => {
                ui::set_focus(hwnd);
                ui::capture(hwnd);
                let b = match m.msg {
                    msg::LBUTTONDOWN | msg::LBUTTONDBLCLK => Button::Left,
                    msg::RBUTTONDOWN | msg::RBUTTONDBLCLK => Button::Right,
                    _ => Button::Middle,
                };
                self.last_mods = md;
                if let Some(w) = &mut self.smp.win {
                    if let Some(t) = &mut w.tip {
                        t.hide();
                    }
                }
                self.smp_feed(Ev::Down {
                    x,
                    y,
                    b,
                    dbl: matches!(
                        m.msg,
                        msg::LBUTTONDBLCLK | msg::RBUTTONDBLCLK | msg::MBUTTONDBLCLK
                    ),
                    mods: md,
                });
                Some(0)
            }
            msg::LBUTTONUP | msg::RBUTTONUP | msg::MBUTTONUP => {
                if ui::has_capture(hwnd) {
                    ui::release_capture();
                }
                let b = match m.msg {
                    msg::LBUTTONUP => Button::Left,
                    msg::RBUTTONUP => Button::Right,
                    _ => Button::Middle,
                };
                self.smp_feed(Ev::Up { x, y, b, mods: md });
                Some(0)
            }
            msg::CAPTURECHANGED => {
                // La souris perdue en plein geste : la note se coupe.
                if self.smp.aud_pad.is_some() {
                    self.smp_audition_off();
                }
                None
            }
            msg::MOUSEWHEEL | msg::MOUSEHWHEEL => {
                let (cx, cy) = ui::screen_to_client(hwnd, x as i32, y as i32);
                let d = ((m.wp >> 16) & 0xFFFF) as u16 as i16 as f32 / 120.0;
                let (dx, dy) = if m.msg == msg::MOUSEWHEEL {
                    (0.0, d)
                } else {
                    (d, 0.0)
                };
                self.smp_feed(Ev::Wheel {
                    x: cx as f32,
                    y: cy as f32,
                    dx,
                    dy,
                    mods: md,
                });
                Some(0)
            }
            msg::CLOSE => {
                self.queue(WinOp::SmpClose);
                Some(0)
            }
            msg::DESTROY => {
                let ours = self.smp.win.as_ref().is_some_and(|w| w.closing);
                if !ours {
                    self.smp.win = None;
                }
                None
            }
            _ => None,
        }
    }

    /// Pour l'auto-test et le journal : ce que montre le Sampler.
    pub(crate) fn smp_state_line(&self) -> String {
        format!(
            "open={} track={} fx={} kid={} sel={} loaded={} playing={} errors={} mailbox={} paths={}",
            self.smp.win.is_some() as u8,
            self.smp.track.as_deref().unwrap_or("-"),
            self.smp.fx.map_or(-1, |f| f as i32),
            self.smp.kit.kid,
            self.smp.sel,
            self.smp.outs.loaded,
            self.smp.outs.playing,
            self.smp.outs.errors,
            self.smp.outs.mailbox,
            self.smp
                .kit
                .pads
                .iter()
                .filter(|p| p.path.is_some())
                .count()
        )
    }
}

/// Le nom d'un reglage, pour l'annulation.
fn label(p: P) -> &'static str {
    match p {
        P::Key => "note",
        P::KeyHigh => "top note",
        P::Root => "root",
        P::Volume => "volume",
        P::Pan => "pan",
        P::Tune => "tune",
        P::Start => "start",
        P::End => "end",
        P::Attack => "attack",
        P::Decay => "decay",
        P::Sustain => "sustain",
        P::Release => "release",
        P::Choke => "choke",
        P::Out => "output",
        P::Flags => "mode",
    }
}

fn flag_label(f: u32) -> &'static str {
    match f {
        flags::REVERSE => "reverse",
        flags::GATE => "hold",
        flags::LOOP => "loop",
        flags::MUTE => "mute",
        flags::SOLO => "solo",
        _ => "mode",
    }
}

/// Ce que la grille montre de chaque pad (les textes vivent ici, la vue les
/// emprunte).
struct Shown {
    names: Vec<Option<String>>,
    notes: Vec<String>,
}

impl Shown {
    fn of(kit: &Kit, _outs: &Outs) -> Shown {
        Shown {
            names: kit.pads.iter().map(|p| p.name()).collect(),
            notes: kit
                .pads
                .iter()
                .map(|p| {
                    let lo = p.get(P::Key).round() as i32;
                    if p.chromatic() {
                        format!(
                            "{}-{}",
                            note_name(lo),
                            note_name(p.get(P::KeyHigh).round() as i32)
                        )
                    } else {
                        note_name(lo)
                    }
                })
                .collect(),
        }
    }

    fn infos<'a>(
        &'a self,
        kit: &Kit,
        outs: &Outs,
        waves: &'a HashMap<String, Wave>,
        exists: &HashMap<String, bool>,
    ) -> Vec<PadInfo<'a>> {
        (0..PADS)
            .map(|i| {
                let bit = 1u32 << i;
                let path = kit.pads[i].path.as_deref();
                PadInfo {
                    name: self.names[i].as_deref(),
                    note: self.notes[i].clone(),
                    loaded: outs.loaded & bit != 0 || (path.is_some() && outs.errors & bit == 0),
                    playing: outs.playing & bit != 0,
                    // L'effet n'a pas pu le lire, ou il n'est pas sur le
                    // disque (un preset qui vient d'ailleurs) : son chemin
                    // reste, le pad le dit.
                    error: outs.errors & bit != 0
                        || path.is_some_and(|p| exists.get(p) == Some(&false)),
                    loading: outs.loading.filter(|l| l.0 == i).map(|l| l.1),
                    mini: path
                        .and_then(|p| waves.get(p))
                        .and_then(|w| w.mini.as_deref()),
                    flags: kit.pads[i].flags(),
                }
            })
            .collect()
    }
}

// ---------------------------------------------------------------------------
// L'auto-test (dans le vrai REAPER, par pas ; le chargeur nomme le pas)
// ---------------------------------------------------------------------------

const TEST_TRACK: &str = "CPS sampler test";

impl App {
    /// « run » : une piste neuve, un kit, le son de test sur le pad 1 ;
    /// « state » : ce que l'effet publie (sa boite lue, le pad charge) ;
    /// « play » / « peak » : le pad joue par la piste, la crete mesuree ;
    /// « clean » : la piste retiree.
    pub(crate) fn smp_selftest(&mut self) {
        let r = self.r;
        let step = r.ext_get(SECTION, "selftest_smp_step").unwrap_or_default();
        // La piste d'essai, quoi que la selection ait fait entre deux etapes.
        if let Some(t) = r.xc_find_track_named(TEST_TRACK) {
            let g = r.xc_guid(t);
            if g != self.smp.track {
                self.smp.track = g;
                self.smp_reload();
            }
        }
        let out = match step.as_str() {
            "run" => self.smp_selftest_run(),
            s if s.starts_with("kit") || s.starts_with("undo") => self.smp_selftest_kit(s),
            "state" => {
                self.smp_read(true);
                let rev = match (self.smp_tk(), self.smp.fx) {
                    (Some(t), Some(fx)) => r.xc_get_raw(t, fx, param::REV).0,
                    _ => -1.0,
                };
                format!(
                    "state loaded={} seen={} rev={} errors={} {}",
                    self.smp.outs.loaded,
                    self.smp.outs.mailbox,
                    rev,
                    self.smp.outs.errors,
                    self.smp_state_line()
                )
            }
            "play" => {
                self.smp_play(0);
                format!("play pad=0 aud={}", self.smp.aud_pad.is_some() as u8)
            }
            "peak" => {
                let g = self.smp.track.clone().unwrap_or_default();
                let pk = r.track_peak(&g);
                self.smp_read(false);
                let playing = self.smp.outs.playing;
                self.smp_audition_off();
                format!("peak track={pk:.4} playing={playing}")
            }
            "clean" => {
                self.smp_close(false);
                let mut n = 0;
                while let Some(t) = r.xc_find_track_named(TEST_TRACK) {
                    match r.xc_guid(t) {
                        Some(g) if r.delete_track(&g) => n += 1,
                        _ => break,
                    }
                    if n > 4 {
                        break;
                    }
                }
                self.smp.track = None;
                self.smp_reload();
                format!("cleaned {n}")
            }
            _ => "unknown step".to_string(),
        };
        r.ext_set(SECTION, "selftest_smp", &out, false);
    }

    fn smp_selftest_run(&mut self) -> String {
        let r = self.r;
        let wav = r
            .ext_get(SECTION, "selftest_session_wav")
            .unwrap_or_default();
        if wav.is_empty() {
            return "run no-wav".into();
        }
        self.smp_open();
        let Some(t) = r.xc_insert_track_end() else {
            return "run no-track".into();
        };
        r.xc_set_track_name(t, TEST_TRACK);
        self.smp.track = r.xc_guid(t);
        self.smp.fx = None;
        self.smp.kit = Kit::new(0);
        self.smp_load(0, vec![wav.clone()]);
        let Some(fx) = self.smp.fx else {
            return "run no-fx".into();
        };
        let g = self.smp.track.clone().unwrap_or_default();
        let params = r.xc_param_count(t, fx);
        let kid = r.xc_get_raw(t, fx, param::KIT).0 as u32;
        let pext = r
            .track_ext(&g, EXT_KEY)
            .and_then(|s| Kit::from_ext(&s))
            .is_some_and(|k| k.kid == kid && k.pads[0].path.as_deref() == Some(wav.as_str()));
        let mb = r
            .resource_path()
            .map(|p| {
                p.join("Data")
                    .join("CP_Studio")
                    .join("sampler")
                    .join(format!("{kid}.txt"))
            })
            .and_then(|p| std::fs::read_to_string(p).ok())
            .is_some_and(|s| s == format!("0 {wav}\n"));
        let rev = r.xc_get_raw(t, fx, param::REV).0;
        let name = r.xc_fx_name(t, fx);
        format!(
            "run fx={fx} params={params} kid={kid} kid_ok={} pext={} mailbox={} rev={rev} name={}",
            (kid == self.smp.kit.kid && kid != 0) as u8,
            pext as u8,
            mb as u8,
            name.replace(' ', "_")
        )
    }
}

#[cfg(test)]
mod tests {
    use super::natural_cmp;

    #[test]
    fn l_ordre_des_noms_compte_les_nombres() {
        let mut v = vec!["Kick 10.wav", "kick 2.wav", "Kick 1.wav", "Clap.wav"];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(v, ["Clap.wav", "Kick 1.wav", "kick 2.wav", "Kick 10.wav"]);
    }
}
