//! FX Constellation dans REAPER : sa fenetre (arrangement, docker ou
//! flottante), la piste suivie, ce qu'on garde, la boucle.
//!
//! - Le modele (`cp_fxc`) dit ce que la piste veut ; `fxc_sync` le lit et
//!   l'ecrit dans REAPER (la chaine, les liens, le bridge) ; `fxc_act`
//!   traduit les gestes de la vue.
//! - L'etat d'une piste vit dans le projet (ExtState de projet `CPS_FXC`,
//!   cle = GUID de la piste). Une piste qui n'en a pas adopte ses liens.
//! - Les reglages de ROLL et de la fenetre sont des preferences
//!   (ExtState `CP_Studio`, cles `fxc_*`).

use std::collections::BTreeMap;
use std::time::Instant;

use cp_abi::{
    PLACE_ARRANGE, PLACE_HELD, VIEW_DOCK, VIEW_FLOAT, VIEW_PLACED, WM_CP_ACCEL, WM_CP_FRAME,
};
use cp_fxc::links::{Chain, Plan};
use cp_fxc::model::Track;
use cp_fxc::roll::Rng;
use cp_fxc::rollkind::RollSets;
use cp_fxcview::{Act, Ctl, Data, FxRow, Js, KeyUse, View};
use cp_gfx::IRect;
use cp_sys::fxc::Tk;
use cp_sys::module::key_event;
use cp_sys::ui;
use cp_sys::win::{self, Hwnd, WinMsg};
use cp_ui::{Button, Ev, Theme};

use crate::gtab::{LOOK, selftest};
use crate::modkey::mods_of;
use crate::{App, Place, SECTION, WinOp, hi16, lo16, msg};

pub(crate) const TITLE: &str = "WorkStation";
pub(crate) const IDENT: &str = "cp_studio_fxconstellation";
/// La section de projet de l'etat des pistes.
pub(crate) const PROJ: &str = "CPS_FXC";

pub(crate) struct CWin {
    pub hwnd: Hwnd,
    pub place: Place,
    pub(crate) frame: crate::frame::Frame,
    pub(crate) theme: Theme,
    theme_key: Vec<Option<(u8, u8, u8)>>,
    tracking: bool,
    closing: bool,
    tip: Option<crate::tip::Tip>,
    hover: (Ctl, Instant),
}

/// Ce que FX Constellation tient.
pub(crate) struct CPart {
    pub view: View,
    pub win: Option<CWin>,
    pub place: Place,
    /// La piste montree, son GUID.
    pub(crate) tk: Option<Tk>,
    pub(crate) guid: String,
    pub(crate) locked: bool,
    /// Le modele de la piste montree.
    pub(crate) t: Track,
    pub(crate) dirty_at: Option<Instant>,
    pub(crate) chain: Chain,
    /// La signature de la chaine (noms et nombres de parametres).
    pub(crate) sig: String,
    pub(crate) rows: Vec<FxRow>,
    /// Les effets internes dont les reglages se menent (CP Source, le Sound
    /// Gen, le sequenceur, la banque, le bridge) : jamais des rangees, ils
    /// nomment leurs reglages (l'onglet Links, un slot, l'en-tete d'un menu).
    pub(crate) inner_rows: Vec<FxRow>,
    pub(crate) plan: Plan,
    /// « FX Constellation - Shapes » : ses curseurs (les reglages des
    /// formes, leur sortie, leur tete).
    pub(crate) shapes: Option<Js>,
    /// La tete de lecture de chaque forme allumee (source -> 0..1).
    pub(crate) heads: BTreeMap<i32, f64>,
    /// La derniere boite aux lettres des formes ecrite.
    pub(crate) shape_box: u32,
    /// Le menage des boites des formes deja fait dans cette session.
    pub(crate) shape_swept: bool,
    /// Ce que le geste de forme en cours coute (le journal, a la fin).
    pub(crate) probe: Option<crate::fxc_shapes::Probe>,
    /// Les copies du global tire pendant le geste en cours (son numero,
    /// piste, JSFX, slot) : cherchees une fois par geste.
    pub(crate) live_copies: Option<(u32, Vec<crate::fxc_shapes::LiveCopy>)>,
    /// La modulation interne de CP Source (`fxc_srcmod.rs`) : sa table est a
    /// refaire, celle que la piste garde (son GUID, le texte), la derniere
    /// boite du repli, le manque de place deja dit.
    pub(crate) srcmod_dirty: bool,
    pub(crate) srcmod_text: Option<(String, String)>,
    pub(crate) srcmod_box: u32,
    pub(crate) srcmod_full_said: bool,
    /// La memoire partagee des tables (`cp_source::modlive`) ; sans elle, la
    /// derniere boite ecrite en fichier et ce qu'elle tient (GUID de la
    /// piste, empreinte) ; le texte de la piste et les profondeurs a revoir
    /// (un geste les a remis).
    pub(crate) srcmod_shm: Option<cp_sys::shm::Shared>,
    pub(crate) srcmod_file: Option<u32>,
    pub(crate) srcmod_file_text: Option<(String, u64)>,
    pub(crate) srcmod_dirty_after: bool,
    /// L'ampli dessine pendant un geste du puits (la piste ne le garde qu'au
    /// relachement ; la table le prend d'ici).
    pub(crate) amp_live: Option<cp_shape::Shape>,
    /// L'ampli de CP Source en forme (`fxc_srcamp.rs`) : le texte de l'ampli
    /// dessine de la piste (tel que lu), sa forme, son preset de depart, le
    /// tempo du projet.
    pub(crate) amp_text: String,
    pub(crate) amp_drawn: Option<cp_shape::Shape>,
    pub(crate) amp_preset: String,
    pub(crate) amp_tempo: cp_fxc::srcamp::Tempo,
    /// La piste montree porte des modulateurs d'avant (la banque, les
    /// enveloppes ENV 1-4) : la migration vers les formes attend (que
    /// REAPER s'arrete de jouer).
    pub(crate) shape_migrate: bool,
    pub(crate) sg: Option<Js>,
    pub(crate) seq: Option<Js>,
    /// « CP Source » sur la piste : ses reglages, et le nom de son son.
    pub(crate) source: Option<Js>,
    pub(crate) source_samples: [String; cp_source::LAYERS],
    /// Le chemin du son de chaque couche (lu dans la boite aux lettres que
    /// le plugin garde) et sa forme : la crete par colonne, 0..1.
    pub(crate) source_paths: [String; cp_source::LAYERS],
    pub(crate) source_waves: [Vec<f32>; cp_source::LAYERS],
    /// Les formes deja lues, par chemin (un fichier ne se relit pas).
    pub(crate) wave_cache: BTreeMap<String, Vec<f32>>,
    /// « FX Constellation - Notes » : ses curseurs (bruts, et la position de
    /// chaque bouton : la loi de CP Source pour les temps des enveloppes).
    pub(crate) notes: Option<Js>,
    /// La piste montree porte un Sound Gen et pas CP Source : la conversion
    /// attend (que REAPER s'arrete de jouer).
    pub(crate) sg_convert: bool,
    pub(crate) macros: [f64; 8],
    pub(crate) src: BTreeMap<i32, f64>,
    /// Les reglages de ROLL : ceux de ses trois caracteres et le present.
    pub(crate) roll: RollSets,
    pub(crate) rng: Rng,
    /// Les derniers tirages de ROLL, par piste (GUID) : la bande de
    /// l'histoire, le temps de la session (`fxc_roll.rs`).
    pub(crate) hist: BTreeMap<String, cp_fxc::rollall::History>,
    /// Le dernier tirage, tant qu'on ecoute si ses effets font taire la
    /// piste ; les sons deja decodes pour l'oreille, par chemin.
    pub(crate) roll_watch: Option<crate::fxc_roll::RollWatch>,
    /// Les lots d'effets de chaque piste (`fxc_batch.rs`), ou le dernier
    /// tirage a pioche (les noms des effets ; vide : les notres), et l'etat
    /// montre.
    pub(crate) batches: BTreeMap<String, cp_fxc::batch::Batches>,
    pub(crate) batch_pool: Vec<String>,
    pub(crate) batch_at: (Option<usize>, usize),
    /// CHORDS (`fxc_chords.rs`) : la piste Global, ce qui sonne, REC.
    pub(crate) chords: crate::fxc_chords::Chords,
    /// La piste et l'instant du dernier tirage, tant qu'aucun geste n'a
    /// suivi : CP Source ne dit ses valeurs neuves qu'un bloc plus tard.
    pub(crate) roll_at: Option<(String, Instant)>,
    pub(crate) roll_sounds: BTreeMap<String, Option<std::sync::Arc<cp_source::Sample>>>,
    /// Les liens sont a refaire (la passe attend que la souris soit levee
    /// pour ce qui restructure la chaine).
    pub(crate) links_dirty: bool,
    pub(crate) flash: Option<(String, Instant)>,
    pub(crate) ticks: u32,
    /// Ce que le bridge a recu (pour n'ecrire que ce qui change).
    pub(crate) eng_cache: Vec<f64>,
    /// La valeur de chaque parametre d'effet a sa premiere vue : celle qu'il
    /// avait en arrivant sur la piste quand la WorkStation la montrait, sinon
    /// a la premiere visite de la piste. Le double-clic y revient quand
    /// l'effet ne dit pas son defaut (un VST, un CLAP : REAPER ne le donne
    /// pas). Gardee d'une piste a l'autre (la cle porte le GUID de l'effet) :
    /// revenir sur une piste ne la remplace pas par un reglage tourne depuis.
    pub(crate) scan: BTreeMap<String, f64>,
    /// Le compteur « Alive » des vu-metres d'un effet maison (par GUID) et
    /// quand il a bouge : un DSP qui ne tourne plus (contourne, transport
    /// arrete) remet ses vu-metres au repos.
    pub(crate) alive: BTreeMap<String, (f64, Instant)>,
    /// Du son traverse l'EQ 3 montre : son spectre bouge.
    pub(crate) eq_live: bool,
    /// Les curseurs des JSFX de la chaine (par `fx_ident`), lus une fois : le
    /// defaut d'un de leurs boutons.
    pub(crate) js_sliders: BTreeMap<String, Vec<cp_fxc::jsfx::Slider>>,
    /// Les noms des parametres, par effet (GUID, nombre de parametres).
    pub(crate) names: BTreeMap<(String, usize), Vec<(String, u8)>>,
    pub(crate) kb_note: Option<u8>,
    pub(crate) morph: f64,
    /// Un refus de restructurer, retenu par piste (pas redemande).
    pub(crate) refused: BTreeMap<String, String>,
    /// Le preset de la piste, lu (ses snapshots).
    pub(crate) preset: Option<cp_fxc::preset::Preset>,
    pub(crate) preset_modified: bool,
    pub(crate) prefs_dirty: bool,
    /// L'auto-test : des compteurs.
    pub(crate) stats: BTreeMap<&'static str, u32>,
    /// Le point que le pad lisse rattrape.
    pub(crate) pad_target: Option<(f64, f64)>,
    /// Les liens que nous avons ecrits (par cle), pour les relacher meme
    /// quand le modele les a oublies.
    pub(crate) linked: std::collections::BTreeSet<String>,
    /// La base que chaque lien avait a notre derniere ecriture (une base
    /// changee hors de FX Constellation se reprend).
    pub(crate) seen_base: BTreeMap<String, f64>,
    /// La piste montree garde une cle de la WorkStation
    /// (`cp_fxc::init::work_keys`), relue avec sa chaine.
    pub(crate) kept: bool,
    /// L'etat ecrit en dernier dans la piste (une annulation le change).
    pub(crate) last_saved: String,
    /// La capture en enveloppes.
    pub(crate) capture: crate::fxc_capture::Capture,
    /// Les parametres sur lesquels REAPER refuse un lien (des reglages
    /// discrets de certains effets) : ni suivis, ni tires par ROLL.
    pub(crate) unlinkable: std::collections::BTreeSet<String>,
    /// L'etat d'une piste qu'on n'a pas pu ecrire (son projet n'etait plus
    /// au premier plan) : GUID -> etat, ecrit des que la piste revient.
    pub(crate) unsaved: std::collections::BTreeMap<String, String>,
    /// Nous rendons la souris nous-memes (pas une perte).
    pub(crate) releasing: bool,
    /// Les mots qui cachent un parametre (« MIDI »…) : un parametre dont le
    /// nom en contient un n'est pas montre, sauf s'il est suivi.
    pub(crate) hide_words: Vec<String>,
    /// La liste des reglages : chaque mot et s'il est coche (un mot
    /// decoche reste dans la liste sans rien cacher).
    pub(crate) hide_list: Vec<(String, bool)>,
    /// Les questions (menus, noms, confirmations en popover) : le geste a
    /// rejouer quand la reponse arrive.
    pub(crate) ask: crate::ask::Asker<cp_fxcview::Act>,
    /// La categorie ouverte dans la liste des presets.
    pub(crate) bank_cat: Option<usize>,
    /// FX Constellation suit la maitre quand elle seule est choisie
    /// (reglage, eteint par defaut : un clic sur sa tranche y posait tout
    /// sans qu'on le voie, le 2026-11-25).
    pub(crate) follow_master: bool,
    /// La section des reglages ouverte en dernier.
    pub(crate) settings_section: usize,
    /// Montrer aussi les parametres caches.
    pub(crate) show_hidden: bool,
    /// L'image d'avant (le pas du pad lisse se mesure).
    pub(crate) last_frame: Option<std::time::Instant>,
    /// Le pad a bouge seul recemment : les images tournent jusque-la.
    pub(crate) anim_until: Option<std::time::Instant>,
    /// Les sources montrees, lissees entre deux blocs audio.
    pub(crate) smooth: crate::fxc_smooth::Smooth,
    /// Les globaux du projet, les modulateurs de la piste montree, et
    /// leurs lignes pour le panneau.
    pub(crate) mods: cp_fxc::mods::Mods,
    pub(crate) own: cp_fxc::mods::TrackMods,
    pub(crate) mods_rows: Vec<cp_fxcview::ModRow>,
    /// La crete de la sortie de la piste (PATCH : le vu-metre de OUT).
    pub(crate) peak: f32,
    /// Le dernier Init (sa piste, l'etat qu'il a ecrit, ce que la vue a
    /// oublie) : une annulation le rend a la vue (`fxc_init.rs`).
    pub(crate) init_undo: Option<crate::fxc_init::InitUndo>,
    /// Ce que la barre dit de la piste, et de quoi en changer
    /// (`fxc_track.rs`).
    pub(crate) nav: crate::fxc_track::Nav,
}

/// Les mots caches par defaut : ceux de l'ancienne version.
pub(crate) const HIDE_DEFAULT: &str = "MIDI,CC,midi,Program,Bank,Channel,Dry,delta,bypass,mix,LFO,SLOT,Mute,Input,Output,InOut,wet,param";

/// Les mots qui cachent, d'une liste separee par des virgules (un mot
/// precede de « ! » est decoche : il ne cache rien).
pub(crate) fn hide_words(s: &str) -> Vec<String> {
    hide_list(s)
        .into_iter()
        .filter(|w| w.1)
        .map(|w| w.0)
        .collect()
}

/// Chaque mot de la liste, et s'il est coche.
pub(crate) fn hide_list(s: &str) -> Vec<(String, bool)> {
    s.split(',')
        .map(|w| w.trim())
        .filter(|w| !w.is_empty() && *w != "!")
        .map(|w| match w.strip_prefix('!') {
            Some(off) => (off.trim().to_string(), false),
            None => (w.to_string(), true),
        })
        .collect()
}

/// La liste ecrite (`hide_list` la relit).
pub(crate) fn hide_text(l: &[(String, bool)]) -> String {
    l.iter()
        .map(|(w, on)| if *on { w.clone() } else { format!("!{w}") })
        .collect::<Vec<_>>()
        .join(",")
}

impl CPart {
    pub fn new(r: &cp_sys::reaper::Reaper) -> CPart {
        let hide_src = r
            .ext_get(SECTION, "fxc_hide")
            .or_else(|| r.ext_get("CP_FXConstellation", "filter_keywords"))
            .unwrap_or_else(|| HIDE_DEFAULT.to_string());
        let place = Place::from_key(&r.ext_get(SECTION, "fxc_place").unwrap_or_default())
            .unwrap_or(Place::Float);
        let mut view = View::new();
        let roll = r
            .ext_get(SECTION, "fxc_roll")
            .map(|s| crate::fxc_act::decode_roll(&s))
            .unwrap_or_default();
        if let Some(s) = r.ext_get(SECTION, "fxc_view") {
            crate::fxc_act::decode_view(&s, &mut view);
        }
        view.show_hidden = r.ext_get(SECTION, "fxc_show_hidden").as_deref() == Some("1");
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(7, |d| d.as_nanos() as u64);
        CPart {
            view,
            win: None,
            place,
            tk: None,
            guid: String::new(),
            locked: false,
            t: Track::default(),
            dirty_at: None,
            chain: Chain::default(),
            sig: String::new(),
            rows: Vec::new(),
            inner_rows: Vec::new(),
            plan: Plan::default(),
            shapes: None,
            heads: BTreeMap::new(),
            // Une boite par session et par ecriture : le compte part d'une
            // valeur qui change d'une session a l'autre.
            shape_swept: false,
            probe: None,
            live_copies: None,
            shape_box: (std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(1, |d| d.as_secs())
                % 900_000) as u32,
            srcmod_dirty: false,
            srcmod_text: None,
            // Comme celle des formes : une valeur qui change d'une session a
            // l'autre (la boite du plugin n'est jamais la meme).
            srcmod_box: (std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(1, |d| d.as_secs())
                % 4000) as u32,
            srcmod_full_said: false,
            srcmod_shm: None,
            srcmod_file: None,
            srcmod_file_text: None,
            srcmod_dirty_after: false,
            amp_live: None,
            amp_text: String::new(),
            amp_drawn: None,
            amp_preset: cp_fxc::srcamp::DEFAULT_PRESET.into(),
            amp_tempo: cp_fxc::srcamp::Tempo::default(),
            shape_migrate: false,
            sg: None,
            seq: None,
            source: None,
            source_samples: Default::default(),
            source_paths: Default::default(),
            source_waves: Default::default(),
            wave_cache: BTreeMap::new(),
            notes: None,
            sg_convert: false,
            macros: [0.0; 8],
            src: BTreeMap::new(),
            roll,
            rng: Rng::new(seed),
            hist: BTreeMap::new(),
            roll_watch: None,
            batches: BTreeMap::new(),
            batch_pool: Vec::new(),
            batch_at: (None, 0),
            chords: Default::default(),
            roll_at: None,
            roll_sounds: BTreeMap::new(),
            links_dirty: false,
            flash: None,
            ticks: 0,
            eng_cache: Vec::new(),
            scan: BTreeMap::new(),
            alive: BTreeMap::new(),
            eq_live: false,
            js_sliders: BTreeMap::new(),
            names: BTreeMap::new(),
            kb_note: None,
            morph: 0.0,
            refused: BTreeMap::new(),
            preset: None,
            preset_modified: false,
            prefs_dirty: false,
            stats: BTreeMap::new(),
            pad_target: None,
            linked: Default::default(),
            seen_base: BTreeMap::new(),
            kept: false,
            last_saved: String::new(),
            capture: Default::default(),
            unlinkable: Default::default(),
            unsaved: Default::default(),
            releasing: false,
            hide_words: hide_words(&hide_src),
            hide_list: hide_list(&hide_src),
            ask: Default::default(),
            bank_cat: None,
            follow_master: r.ext_get(SECTION, "fxc_follow_master").as_deref() == Some("1"),
            settings_section: crate::fxc_settings::SECTION_PARAMS,
            show_hidden: r.ext_get(SECTION, "fxc_show_hidden").as_deref() == Some("1"),
            last_frame: None,
            anim_until: None,
            smooth: Default::default(),
            mods: Default::default(),
            own: Default::default(),
            mods_rows: Vec::new(),
            peak: 0.0,
            init_undo: None,
            nav: Default::default(),
        }
    }
}

impl App {
    pub(crate) fn fxc_keep(&self, key: &str, value: &str) {
        if !selftest() {
            self.keep(key, value);
        }
    }

    pub(crate) fn fxc_say(&mut self, s: impl Into<String>) {
        let s = s.into();
        self.host.info(&format!("FX Constellation : {s}"));
        self.fxc.flash = Some((s, Instant::now()));
        self.fxc.view.mark();
    }

    pub(crate) fn fxc_count(&mut self, k: &'static str) {
        *self.fxc.stats.entry(k).or_insert(0) += 1;
    }

    /// Le modele a change : la vue, la sauvegarde, les liens.
    pub(crate) fn fxc_changed(&mut self) {
        self.fxc.dirty_at = Some(Instant::now());
        self.fxc.links_dirty = true;
        self.fxc.view.mark();
    }

    // -----------------------------------------------------------------------
    // La piste suivie et ce qu'on garde
    // -----------------------------------------------------------------------

    /// Ecrit l'etat de la piste montree dans la piste (`P_EXT:CPS_FXC`) :
    /// l'annulation de REAPER le ramene avec le reste. Un etat trop long
    /// (48 Ko) va dans le projet, sans annulation.
    pub(crate) fn fxc_save_now(&mut self) {
        self.fxc.dirty_at = None;
        if self.fxc.guid.is_empty() {
            return;
        }
        let s = cp_fxc::store::encode(&self.fxc.t);
        if s == self.fxc.last_saved {
            return;
        }
        // La piste doit etre du projet au premier plan : un autre onglet de
        // projet vient d'etre choisi, elle n'y est plus ; l'etat attend
        // qu'elle revienne (jamais ecrit dans le mauvais projet). La maitre
        // n'attend pas : chaque projet a la sienne, son GUID ne la designe
        // pas.
        let guid = self.fxc.guid.clone();
        // Un geste apres Init : il ne se retablira plus.
        self.fxc_init_forget_undo(&guid);
        let here = self.fxc.tk.filter(|&t| self.r.xc_guid(t).is_some());
        if let Some(t) = here {
            self.fxc_write_state(t, &guid, &s);
            self.fxc.unsaved.remove(&guid);
        } else if guid != "MASTER" {
            if self.fxc.unsaved.len() >= 32 {
                if let Some(k) = self.fxc.unsaved.keys().next().cloned() {
                    self.fxc.unsaved.remove(&k);
                }
            }
            self.fxc.unsaved.insert(guid, s.clone());
        }
        self.fxc.last_saved = s;
    }

    /// Ecrit l'etat d'une piste du projet au premier plan.
    pub(crate) fn fxc_write_state(&self, t: Tk, guid: &str, s: &str) {
        if s.len() < 48_000 {
            self.r.xc_set_track_ext(t, PROJ, s);
            if self.r.xc_proj_ext(PROJ, guid).is_some() {
                self.r.xc_set_proj_ext(PROJ, guid, "");
            }
        } else {
            self.r.xc_set_track_ext(t, PROJ, "");
            self.r.xc_set_proj_ext(PROJ, guid, s);
        }
    }

    /// Les etats en attente dont la piste est revenue s'ecrivent.
    pub(crate) fn fxc_flush_unsaved(&mut self) {
        if self.fxc.unsaved.is_empty() {
            return;
        }
        let keys: Vec<String> = self.fxc.unsaved.keys().cloned().collect();
        for g in keys {
            if let Some(t) = self.r.xc_track(&g) {
                let s = self.fxc.unsaved.remove(&g).unwrap_or_default();
                self.fxc_write_state(t, &g, &s);
            }
        }
    }

    /// L'etat garde de la piste : la piste d'abord, puis le projet.
    pub(crate) fn fxc_stored(&self, t: Tk) -> Option<String> {
        self.fxc_stored_at(t, &self.fxc.guid)
    }

    /// L'etat garde d'une piste quelconque (`guid` : le sien).
    pub(crate) fn fxc_stored_at(&self, t: Tk, guid: &str) -> Option<String> {
        self.r
            .xc_track_ext(t, PROJ)
            .filter(|s| !s.is_empty())
            .or_else(|| self.r.xc_proj_ext(PROJ, guid).filter(|s| !s.is_empty()))
    }

    /// L'etat de la piste a change sans nous (une annulation, un autre
    /// projet) : le modele le reprend. Un etat disparu (une annulation
    /// d'avant sa premiere ecriture) : le modele se refait des liens, comme
    /// a la premiere visite. Un Init annule rend a la vue ce qu'il avait
    /// oublie (`fxc_init.rs`).
    pub(crate) fn fxc_reload_if_changed(&mut self) {
        let Some(t) = self.fxc.tk.filter(|&t| self.r.xc_guid(t).is_some()) else {
            return;
        };
        let s = self.fxc_stored(t).unwrap_or_default();
        if s == self.fxc.last_saved {
            return;
        }
        if s.is_empty() {
            self.fxc_scan_chain();
            self.fxc.t = Track::default();
            if self.fxc_adopt() > 0 {
                self.fxc.dirty_at = Some(Instant::now());
            }
        } else {
            let Some(st) = cp_fxc::store::decode(&s) else {
                return;
            };
            self.fxc.t = st;
        }
        self.fxc.pad_target = None;
        self.fxc.last_saved = s.clone();
        self.fxc.eng_cache.clear();
        self.fxc_read_preset();
        self.fxc.links_dirty = true;
        self.fxc.view.mark();
        self.fxc_count("reload");
        self.fxc_init_follow(&s);
    }

    pub(crate) fn fxc_save_prefs(&mut self) {
        self.fxc.prefs_dirty = false;
        let r = crate::fxc_act::encode_roll(&self.fxc.roll);
        self.fxc_keep("fxc_roll", &r);
        let v = crate::fxc_act::encode_view(&self.fxc.view);
        self.fxc_keep("fxc_view", &v);
    }

    /// La piste a montrer : celle qu'on tient, sinon la piste choisie.
    fn fxc_follow(&mut self) {
        let cur = self.fxc.tk.filter(|&t| self.r.xc_guid(t).is_some());
        if self.fxc.locked && cur.is_some() {
            return;
        }
        if self.fxc.locked && cur.is_none() {
            self.fxc.locked = false;
        }
        let want = self.r.xc_selected();
        // (Changer de piste depuis la vue : `fxc_go`, qui choisit aussi dans
        // REAPER ; ce battement n'y trouve alors rien a faire.)
        let want_guid = want.and_then(|t| self.r.xc_guid(t)).unwrap_or_default();
        // La maitre seule choisie : on reste ou l'on est, sauf si le reglage
        // demande de la suivre.
        if want_guid == "MASTER" && !self.fxc.follow_master {
            return;
        }
        if want_guid == self.fxc.guid && cur.is_some() {
            return;
        }
        self.fxc_arrive(want, want_guid);
    }

    /// Change de piste : garde l'ancienne, lit la nouvelle.
    pub(crate) fn fxc_arrive(&mut self, tk: Option<Tk>, guid: String) {
        if self.fxc.dirty_at.is_some() {
            self.fxc_save_now();
        }
        self.fxc_keyboard_release();
        self.fxc.tk = tk;
        self.fxc.guid = guid;
        self.fxc_track_watch();
        // Un geste de forme ne passe pas d'une piste a l'autre.
        self.fxc.amp_live = None;
        self.fxc.live_copies = None;
        self.fxc.probe = None;
        self.fxc.smooth.clear();
        self.fxc.sig.clear();
        self.fxc.eng_cache.clear();
        self.fxc.linked.clear();
        self.fxc.seen_base.clear();
        self.fxc.last_saved.clear();
        // Un passage en cours se ferme sur l'ancienne piste.
        self.fxc_capture_end();
        self.fxc.capture = Default::default();
        self.fxc.preset = None;
        self.fxc.preset_modified = false;
        self.fxc.view.carry = None;
        // La fenetre d'un bouton module est celle d'une piste.
        self.fxc.view.close_mod_pop();
        self.fxc.view.scroll[0] = 0.0;
        // Le choix d'un modulateur est celui d'une piste : rien de choisi en
        // arrivant (jamais l'editeur d'un slot de l'autre piste).
        self.fxc.view.sel_slot = 0;
        self.fxc.pad_target = None;
        self.fxc.rows.clear();
        self.fxc.inner_rows.clear();
        self.fxc.plan = Plan::default();
        self.fxc_flush_unsaved();
        // Ses modulateurs (le JSFX des formes de l'autre piste s'oublie).
        self.fxc.shapes = None;
        self.fxc.heads.clear();
        self.own_load();
        self.mods_refresh_rows();
        // L'ampli de la piste (son dessin, son preset) ; le grand editeur
        // ouvert sur celui de l'autre piste se ferme.
        if self.fxc.view.big.slot == cp_fxcview::amp::AMP_SLOT {
            self.fxc.view.close_big();
        }
        self.fxc.view.amp_forget();
        self.fxc_amp_read();
        let Some(t) = tk else {
            self.fxc.t = Track::default();
            self.fxc.view.mark();
            return;
        };
        self.fxc_scan_chain();
        self.mods_refresh_rows();
        let raw_state = self.fxc_stored(t);
        let stored = raw_state.as_deref().and_then(cp_fxc::store::decode);
        match stored {
            Some(st) => {
                self.fxc.t = st;
                self.fxc.last_saved = raw_state.unwrap_or_default();
            }
            None => {
                // Une piste jamais vue : son pad vient du bridge, ses
                // parametres de ses liens.
                self.fxc.t = Track::default();
                let n = self.fxc_adopt();
                if n > 0 {
                    self.host.info(&format!(
                        "FX Constellation : {n} parametre(s) adopte(s) de leurs liens"
                    ));
                    self.fxc.dirty_at = Some(Instant::now());
                }
            }
        }
        // Ses formes, lues avant que les liens ne s'ecrivent (et apres le
        // modele, qui tient la base d'un reglage mene) : sans elles, tout
        // slot passe pour eteint, et CP Source recevait une table vide, puis
        // la vraie (un trou de modulation, et un pas d'annulation de trop).
        self.fxc_read_shapes(true);
        self.mods_refresh_rows();
        // Un Init de cette piste annule pendant qu'une autre etait montree :
        // la vue retrouve ce qu'il avait oublie.
        let state = self.fxc.last_saved.clone();
        self.fxc_init_follow(&state);
        // Le modele de cette piste est la : ce que CP Source ne laisse pas
        // mener.
        self.fxc_calm_mailboxes();
        self.fxc_read_preset();
        let _ = t;
        // Un Sound Gen sans CP Source : la piste se convertit (apres
        // l'adoption, quand REAPER ne joue pas ; `fxc_sync_tick`).
        use cp_fxc::slots::FxKind;
        let c = &self.fxc.chain;
        self.fxc.sg_convert =
            c.find(FxKind::SoundGen).is_some() && c.find(FxKind::Source).is_none();
        // Des modulateurs d'avant (la banque, ENV 1-4) : la piste migre vers
        // ses formes (apres la conversion du Sound Gen, REAPER a l'arret).
        self.fxc_migrate_flag();
        self.fxc.links_dirty = true;
        self.fxc.view.mark();
    }

    // -----------------------------------------------------------------------
    // La fenetre
    // -----------------------------------------------------------------------

    pub(crate) fn fxc_toggle(&mut self) {
        if self.fxc.win.as_ref().is_some_and(|w| ui::is_shown(w.hwnd)) && !self.fxc_hidden_in_band()
        {
            self.queue(WinOp::FxcClose);
        } else {
            self.queue(WinOp::FxcOpen);
        }
    }

    fn fxc_hidden_in_band(&self) -> bool {
        self.fxc
            .win
            .as_ref()
            .is_some_and(|w| w.place == Place::Arrange)
            && !self.fxc_in_band()
    }

    pub(crate) fn fxc_in_band(&self) -> bool {
        let Some(w) = &self.fxc.win else { return false };
        let (st, h) = self.host.place_state(PLACE_ARRANGE);
        st == PLACE_HELD && h == Some(w.hwnd)
    }

    pub(crate) fn fxc_open(&mut self) {
        crate::fxc_sync::install_jsfx(&self.r, &self.host);
        if let Some(w) = &self.fxc.win {
            let h = w.hwnd;
            match w.place {
                Place::Dock => self.r.dock_activate(h),
                Place::Float => win::show(h),
                Place::Arrange => {
                    if !self.fxc_in_band() && self.host.place_take(PLACE_ARRANGE, Some(h), true) {
                        self.fxc_render(true);
                    }
                }
            }
            ui::set_focus(h);
            self.fxc_render(true);
            return;
        }
        let place = self.fxc.place;
        let mode = match place {
            Place::Arrange => VIEW_PLACED,
            Place::Dock => VIEW_DOCK,
            Place::Float => VIEW_FLOAT,
        };
        let Some(hwnd) = self.host.create_view(TITLE, IDENT, -1, -1, 1400, 800, mode) else {
            self.host
                .error("la fenetre de FX Constellation n'a pas pu etre creee");
            return;
        };
        if place == Place::Arrange && !self.host.place_take(PLACE_ARRANGE, Some(hwnd), false) {
            self.host.destroy_window(hwnd);
            self.fxc.place = Place::Float;
            self.fxc_open();
            return;
        }
        self.fxc_adopt_window(hwnd);
        if place == Place::Arrange {
            self.host.place_take(PLACE_ARRANGE, Some(hwnd), true);
            self.fxc_render(true);
        }
        ui::set_focus(hwnd);
        self.fxc_keep("fxc_open", "1");
    }

    pub(crate) fn fxc_adopt_window(&mut self, hwnd: Hwnd) {
        let scale = ui::dpi(hwnd) as f32 / 96.0;
        let r = self.r;
        self.fxc.win = Some(CWin {
            hwnd,
            place: self.fxc.place,
            frame: crate::frame::Frame::default(),
            theme: self.reaper_theme(scale),
            theme_key: LOOK.iter().map(|k| r.theme_color(k)).collect(),
            tracking: false,
            closing: false,
            tip: None,
            hover: (Ctl::None, Instant::now()),
        });
        // Un WAV depose sur la fenetre va a CP Source.
        cp_sys::shell::accept_files(hwnd, true);
        self.fxc_follow();
        self.fxc.view.mark();
        self.fxc_render(true);
    }

    pub(crate) fn fxc_shutdown(&mut self) {
        let h = self.fxc.win.as_ref().map_or(0, |w| w.hwnd.0);
        if let Some(w) = &self.fxc.win {
            self.host.frames(w.hwnd, false);
        }
        self.r.ext_set(SECTION, "fxc_hwnd", &h.to_string(), false);
        self.fxc_keyboard_release();
        if self.fxc.dirty_at.is_some() {
            self.fxc_save_now();
        }
        if self.fxc.prefs_dirty {
            self.fxc_save_prefs();
        }
    }

    pub(crate) fn fxc_close(&mut self, user: bool) {
        self.chords_hear(cp_fxcview::chordpad::Hear::Off);
        let in_band = self.fxc_in_band();
        self.fxc_keyboard_release();
        self.fxc_capture_end();
        if let Some(w) = &mut self.fxc.win {
            w.closing = true;
            let h = w.hwnd;
            if in_band {
                self.host.place_take(PLACE_ARRANGE, None, false);
            }
            self.host.destroy_window(h);
        }
        self.fxc.win = None;
        if user {
            self.fxc_keep("fxc_open", "0");
        }
        if self.fxc.dirty_at.is_some() {
            self.fxc_save_now();
        }
        if self.fxc.prefs_dirty {
            self.fxc_save_prefs();
        }
    }

    pub(crate) fn fxc_set_place(&mut self, p: Place) {
        let reopen = self.fxc.win.as_ref().is_some_and(|w| w.place != p);
        self.fxc.place = p;
        self.fxc_keep("fxc_place", p.key());
        if reopen {
            self.fxc_close(false);
        }
        self.fxc_open();
    }

    /// Les choix de place de la fenetre.
    pub(crate) fn fxc_place_entries(&self) -> Vec<cp_sys::ui::MenuEntry> {
        use cp_sys::ui::MenuEntry;
        let p = self.fxc.place;
        vec![
            MenuEntry::check(1, "Show in arrange view", p == Place::Arrange),
            MenuEntry::check(2, "Dock in docker", p == Place::Dock),
            MenuEntry::check(3, "Floating window", p == Place::Float),
            MenuEntry::Sep,
            MenuEntry::Item {
                id: 4,
                text: "Close FX Constellation".into(),
                checked: false,
                enabled: self.fxc.win.is_some(),
            },
        ]
    }

    pub(crate) fn fxc_place_pick(&mut self, id: u32) {
        match id {
            1 => self.queue(WinOp::FxcPlace(Place::Arrange)),
            2 => self.queue(WinOp::FxcPlace(Place::Dock)),
            3 => self.queue(WinOp::FxcPlace(Place::Float)),
            4 => self.queue(WinOp::FxcClose),
            _ => {}
        }
    }

    /// La place de la fenetre, en popover (le choix rejoue le geste).
    pub(crate) fn fxc_place_menu(&mut self, x: f32, y: f32) {
        let e = self.fxc_place_entries();
        let id = self.fxc_popup(x, y, &e);
        self.fxc_place_pick(id);
    }

    pub(crate) fn fxc_theme(&self) -> Theme {
        self.fxc
            .win
            .as_ref()
            .map_or_else(|| Theme::dark(1.0), |w| w.theme.clone())
    }

    fn fxc_want_frames(&mut self, on: bool) {
        if let Some(w) = &mut self.fxc.win {
            if on {
                w.frame.wake();
            }
            if w.frame.frames_on != on {
                w.frame.frames_on = on;
                self.host.frames(w.hwnd, on);
            }
        }
    }

    pub(crate) fn fxc_kick(&mut self) {
        let on = self.fxc.win.as_ref().is_some_and(|w| w.frame.frames_on);
        if !on {
            self.fxc_render(false);
        }
        self.fxc_want_frames(true);
    }

    /// La piste montree n'a pas de WorkStation : ni etat, ni cle, ni effet a
    /// nous, et rien n'attend d'etre ecrit. L'image montre alors un etat vide
    /// (« Synth », « Effects ») ; tout ce qui change le modele, un effet
    /// lache, un preset charge valent choix. Sans rien lire dans REAPER :
    /// demande a chaque image.
    pub(crate) fn fxc_blank(&self) -> bool {
        let p = &self.fxc;
        p.tk.is_some()
            && !p.kept
            && p.last_saved.is_empty()
            && p.dirty_at.is_none()
            && !p.chain.has_ours()
    }

    /// Une cle de la WorkStation sur cette piste (un etat qu'on ne sait pas
    /// lire compte : jamais une piste travaillee dans l'etat vide).
    pub(crate) fn fxc_kept_on(&self, t: Tk) -> bool {
        self.fxc_stored(t).is_some()
            || cp_fxc::init::work_keys()
                .any(|k| self.r.xc_track_ext(t, k).is_some_and(|v| !v.is_empty()))
    }

    /// Les donnees de l'image.
    pub(crate) fn fxc_layout(&mut self, w: f32, h: f32) {
        let th = self.fxc_theme();
        let blank = self.fxc_blank().then(|| cp_fxcview::Blank {
            color: self.fxc.nav.shown.as_ref().and_then(|t| t.color),
        });
        let msg = self.fxc.flash.as_ref().map(|f| f.0.clone());
        let mut view = std::mem::take(&mut self.fxc.view);
        let p = &self.fxc;
        let snap_label = match &p.preset {
            None => "snapshots".to_string(),
            Some(pr) => {
                if !p.t.snapshot.is_empty() && pr.snapshots.contains_key(&p.t.snapshot) {
                    p.t.snapshot.clone()
                } else if pr.snapshots.is_empty() {
                    "no snapshot".into()
                } else {
                    format!("{} snapshots", pr.snapshots.len())
                }
            }
        };
        let morph = (p.t.morph_a.is_some() && p.t.morph_b.is_some()).then_some(p.morph);
        let led = p.t.params.values().filter(|s| s.led()).count();
        let tag = p.tk.and(p.nav.shown.as_ref());
        let d = Data {
            track: tag.map(|t| t.name.as_str()),
            track_num: tag.map_or(0, |t| t.num),
            track_color: tag.and_then(|t| t.color),
            away: p.nav.away.as_ref(),
            blank,
            track_guid: &p.guid,
            // La crete de la sortie : lue seulement pour PATCH.
            peak: view.patch_on().then_some(p.peak),
            locked: p.locked,
            t: &p.t,
            fx: &p.rows,
            inner: &p.inner_rows,
            plan: &p.plan,
            bridge: p.chain.find(cp_fxc::slots::FxKind::Bridge).is_some(),
            engine_runs: p.t.pad.nav_on && p.t.pad.nav != cp_fxc::model::Nav::Manual,
            heads: &p.heads,
            seq: p.seq.as_ref(),
            source: p.source.as_ref(),
            source_samples: [
                &p.source_samples[0],
                &p.source_samples[1],
                &p.source_samples[2],
            ],
            source_waves: [&p.source_waves[0], &p.source_waves[1], &p.source_waves[2]],
            macros: p.macros,
            preset: &p.t.preset,
            modified: p.preset_modified,
            snapshot_label: snap_label,
            has_preset: p.preset.is_some(),
            morph,
            roll: &p.roll,
            links: p.plan.links.len(),
            led,
            src: &p.src,
            msg: msg.as_deref(),
            kb_note: p.kb_note,
            guids: self.fxc_guids(),
            capture: self.fxc.capture.armed.len(),
            mods: &p.mods_rows,
            amp: cp_fxcview::AmpData {
                drawn: p.amp_drawn.as_ref(),
                preset: &p.amp_preset,
                tempo: p.amp_tempo,
            },
            hist: p.hist.get(&p.guid),
            batch: p.batch_at,
            chords: p.chords.data(&p.guid),
        };
        view.layout(&d, &th, w, h);
        self.fxc.view = view;
    }

    pub(crate) fn fxc_render(&mut self, force: bool) {
        let Some(w) = self.fxc.win.as_mut() else {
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
            let Some(w) = self.fxc.win.as_mut() else {
                return;
            };
            w.theme = th;
            self.fxc.view.mark_full();
        }
        let Some(w) = self.fxc.win.as_mut() else {
            return;
        };
        if w.frame.resize(cw, ch) || force {
            self.fxc.view.mark_full();
        }
        if !self.fxc.view.take_dirty() {
            w.frame.show(w.hwnd, &[], &[]);
            return;
        }
        let t0 = Instant::now();
        self.fxc_layout(cw as f32, ch as f32);
        let th = self.fxc_theme();
        self.fxc.view.layout_pop(&th, &mut self.text);
        // Seuls les elements qui ont change se repeignent (le pad qui bouge
        // ne coute que le pad).
        let damage: Vec<IRect> = match self.fxc.view.damage() {
            None => vec![IRect::new(0, 0, cw, ch)],
            Some(rs) => rs
                .iter()
                .map(|r| {
                    let (x0, y0) = (r.x.floor() as i32, r.y.floor() as i32);
                    let (x1, y1) = ((r.x + r.w).ceil() as i32, (r.y + r.h).ceil() as i32);
                    IRect::new(x0, y0, x1 - x0, y1 - y0)
                })
                .collect(),
        };
        self.fxc_count(
            if damage.len() == 1 && damage[0] == IRect::new(0, 0, cw, ch) {
                "frame_full"
            } else {
                "frame_part"
            },
        );
        let Some(w) = self.fxc.win.as_mut() else {
            return;
        };
        if damage.is_empty() {
            w.frame.show(w.hwnd, &[], &[]);
            return;
        }
        let view = &self.fxc.view;
        let (text, icons, th) = (&mut self.text, &mut self.icons, &w.theme);
        w.frame.paint(&damage, &mut self.scratch, |cv| {
            view.draw(cv, text, icons, th);
        });
        w.frame.show(w.hwnd, &damage, &[]);
        // Un geste de forme : ce que chaque image coute (le journal).
        if let Some(p) = self.fxc.probe.as_mut() {
            p.frames.add(t0.elapsed());
        }
    }

    pub(crate) fn fxc_feed(&mut self, ev: Ev) {
        let a = self.fxc.view.event(&ev);
        if let Some(a) = a {
            self.fxc_act(a);
        }
        for a in self.fxc.view.take_pending() {
            self.fxc_act(a);
        }
        self.fxc_kick();
    }

    fn fxc_tip(&mut self) {
        let h = self.fxc.view.hover.clone();
        let dragging = self.fxc.view.dragging();
        let Some(w) = self.fxc.win.as_mut() else {
            return;
        };
        if h != w.hover.0 {
            w.hover = (h, Instant::now());
            if let Some(t) = &mut w.tip {
                t.hide();
            }
            return;
        }
        let shown = w.tip.as_ref().is_some_and(|t| t.is_shown());
        if dragging && shown {
            if let Some(t) = &mut w.tip {
                t.hide();
            }
        }
        if shown || dragging || w.hover.1.elapsed().as_secs_f64() < 0.6 {
            return;
        }
        let text = self.fxc.view.label(&h);
        if text.is_empty() {
            return;
        }
        let (sx, sy) = ui::cursor_pos();
        let Some(w) = self.fxc.win.as_mut() else {
            return;
        };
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

    pub(crate) fn fxc_tick(&mut self) {
        self.fxc.ticks = self.fxc.ticks.wrapping_add(1);
        // Un module recharge pose ses JSFX tout de suite (pas a la prochaine
        // ouverture) : un effet remis sur une piste prend le code neuf.
        if self.fxc.ticks == 1 {
            crate::fxc_sync::install_jsfx(&self.r, &self.host);
        }
        if self
            .fxc
            .dirty_at
            .is_some_and(|t| t.elapsed().as_secs_f64() > 0.1)
            && !self.fxc.view.dragging()
        {
            self.fxc_save_now();
        }
        if self.fxc.ticks % 15 == 0 {
            self.fxc_flush_unsaved();
        }
        if self.fxc.prefs_dirty && self.fxc.ticks % 30 == 0 {
            self.fxc_save_prefs();
        }
        if self
            .fxc
            .flash
            .as_ref()
            .is_some_and(|f| f.1.elapsed().as_secs_f64() > 3.0)
        {
            self.fxc.flash = None;
            self.fxc.view.mark();
        }
        let Some(hwnd) = self.fxc.win.as_ref().map(|w| w.hwnd) else {
            return;
        };
        if !ui::is_shown(hwnd) {
            return;
        }
        let down = self.fxc.view.dragging();
        if self.fxc.ticks % 3 == 0 && !down {
            self.fxc_follow();
            self.fxc_track_watch();
        }
        // Le popover d'un bouton module : s'ouvrir au survol, se fermer de
        // lui-meme ; ses valeurs dans les unites de l'effet.
        self.fxc.view.tick(Instant::now());
        self.fxc_modpop_texts();
        // Les modulateurs : la migration, la reprise, les copies des globaux.
        if self.fxc.ticks % 6 == 0 && !down {
            self.mods_tick();
        }
        // Les effets colles en fin de chaine y reviennent (jamais pendant un
        // geste, ni bouton tenu : on ne restructure pas une chaine sous la
        // souris).
        if self.fxc.ticks % 10 == 3 && !down && !ui::mouse_held() {
            self.fxc_keep_last();
        }
        if self.fxc.ticks % 10 == 7 && !down && self.fxc.dirty_at.is_none() {
            self.fxc_reload_if_changed();
        }
        self.fxc_sync_tick(down);
        self.fxc_capture_tick();
        // Une source posee (LFO, sequenceur, enveloppe, macro menee) ou le
        // pad qui marche : les images tournent a la cadence de l'ecran, que
        // la souris touche la fenetre ou non.
        if !self.fxc.win.as_ref().is_some_and(|w| w.frame.frames_on) {
            self.fxc_eq_spec();
        }
        if self.fxc_moving() {
            self.fxc_want_frames(true);
        }
        if self.fxc.ticks % 10 == 0 {
            let key: Vec<_> = LOOK.iter().map(|k| self.r.theme_color(k)).collect();
            if let Some(w) = &self.fxc.win {
                if w.theme_key != key {
                    let sc = w.theme.scale;
                    let th = self.reaper_theme(sc);
                    if let Some(w) = &mut self.fxc.win {
                        w.theme = th;
                        w.theme_key = key;
                    }
                    self.fxc.view.mark_full();
                }
            }
        }
        self.fxc_tip();
        // Les images tournent : la suivante dessine ce que le battement a lu.
        if !self.fxc.win.as_ref().is_some_and(|w| w.frame.frames_on) {
            self.fxc_render(false);
        }
    }

    pub(crate) fn fxc_wnd(&mut self, m: &WinMsg) -> Option<isize> {
        let hwnd = self.fxc.win.as_ref()?.hwnd;
        if m.hwnd != hwnd {
            return None;
        }
        let (x, y) = (lo16(m.lp), hi16(m.lp));
        let md = mods_of(m);
        match m.msg {
            WM_CP_FRAME => {
                let shown = ui::is_shown(hwnd);
                let anim = shown && self.fxc_animate();
                // Les sources, lues a chaque image (pas au battement).
                if shown {
                    self.fxc_frame_sources();
                    self.fxc_roll_listen();
                }
                if self.fxc.view.dragging() {
                    self.fxc.view.mark();
                }
                // Le grand editeur : une ecriture retenue d'un geste (la
                // souris s'est arretee) part a la cadence de l'ecran.
                if let Some(a) = self.fxc.view.shape_flush(Instant::now()) {
                    self.fxc_act(a);
                }
                self.fxc_render(false);
                let idle = self.fxc.win.as_ref().is_none_or(|w| w.frame.idle());
                let moving = shown && (self.fxc_moving() || self.fxc.view.pad_fx_alive());
                if !self.fxc.view.dragging() && idle && !anim && !moving {
                    self.fxc_want_frames(false);
                }
                Some(0)
            }
            WM_CP_ACCEL => {
                let Some(k) = key_event(m) else {
                    return Some(0);
                };
                let vk = k.wp as u32;
                let usage = self.fxc.view.key_use(vk, md);
                Some(match k.message {
                    msg::KEYDOWN | msg::SYSKEYDOWN => match usage {
                        KeyUse::Eat => {
                            self.fxc_feed(Ev::Key {
                                vk,
                                mods: md,
                                text: None,
                            });
                            1
                        }
                        KeyUse::Text => -1,
                        KeyUse::NotMine => 0,
                    },
                    // La recherche a le clavier : le caractere va a la
                    // fenetre (WM_CHAR).
                    msg::CHAR | msg::SYSCHAR => {
                        let typing = self.fxc.view.typing()
                            || self.fxc.view.pop.as_ref().is_some_and(|p| p.wants_text());
                        if typing { -1 } else { 0 }
                    }
                    msg::KEYUP | msg::SYSKEYUP => match usage {
                        KeyUse::Eat => 1,
                        KeyUse::Text => -1,
                        KeyUse::NotMine => 0,
                    },
                    _ => 0,
                })
            }
            msg::GETDLGCODE => Some(0x0004 | 0x0080 | 0x0001),
            msg::KEYDOWN | msg::SYSKEYDOWN => {
                self.fxc_feed(Ev::Key {
                    vk: m.wp as u32,
                    mods: md,
                    text: None,
                });
                Some(0)
            }
            msg::CHAR => {
                if let Some(c) = char::from_u32(m.wp as u32) {
                    self.fxc_feed(Ev::Char(c));
                }
                Some(0)
            }
            msg::SIZE => {
                self.fxc.view.mark();
                self.fxc_render(true);
                Some(0)
            }
            msg::PAINT => {
                drop(win::Paint::begin(hwnd));
                let shown = self.fxc.win.as_mut().is_some_and(|w| w.frame.repaint(hwnd));
                if !shown {
                    self.fxc_render(true);
                }
                Some(0)
            }
            msg::ERASEBKGND => Some(1),
            msg::SETCURSOR if (m.lp & 0xFFFF) == 1 => {
                let (cx, cy) = Self::mouse_over(hwnd)?;
                let over = self.fxc.view.hit(cx, cy);
                let seam = self.fxc.view.seam_pointer(&over);
                let p = match over {
                    _ if seam.is_some() => seam?,
                    Ctl::DockHandle => self.fxc.view.tab_pointer(cx, cy),
                    Ctl::ShapeArea => self.fxc.view.big_pointer(md),
                    Ctl::AmpWell => self.fxc.view.amp_pointer(md),
                    Ctl::OscArea(_) => cp_ui::Pointer::ResizeWE,
                    Ctl::TileDot(_)
                    | Ctl::HeadDot(_)
                    | Ctl::AmpDot(_)
                    | Ctl::MacroDot(_)
                    | Ctl::AxisDot(_) => cp_ui::Pointer::HandScroll,
                    _ => return None,
                };
                ui::set_pointer(p);
                Some(1)
            }
            msg::MOUSEMOVE => {
                if let Some(w) = &mut self.fxc.win {
                    if !w.tracking {
                        w.tracking = true;
                        ui::track_leave(hwnd);
                    }
                }
                let t0 = Instant::now();
                self.fxc_feed(Ev::Move { x, y, mods: md });
                if let Some(p) = self.fxc.probe.as_mut() {
                    p.moves.add(t0.elapsed());
                }
                // Le glisser commun : un pattern porte hors de la fenetre
                // allume la case de la Session ou il tomberait.
                if let Some((ks, take)) = self.fxc.view.pattern_carry() {
                    let ks = ks.to_vec();
                    let (sx, sy) = ui::client_to_screen(hwnd, x as i32, y as i32);
                    let track = self.fxc.guid.clone();
                    self.carry_move(crate::carry::Payload::Pattern { track, ks, take }, sx, sy);
                } else if self.carrying_pattern() {
                    self.carry_cancel();
                }
                Some(0)
            }
            msg::MOUSELEAVE => {
                if let Some(w) = &mut self.fxc.win {
                    w.tracking = false;
                }
                if !self.fxc.view.dragging() {
                    self.fxc_feed(Ev::Leave);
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
                if let Some(w) = &mut self.fxc.win {
                    if let Some(t) = &mut w.tip {
                        t.hide();
                    }
                }
                self.fxc_feed(Ev::Down {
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
                let b = match m.msg {
                    msg::LBUTTONUP => Button::Left,
                    msg::RBUTTONUP => Button::Right,
                    _ => Button::Middle,
                };
                let pattern = self.fxc.view.pattern_carry().map(|(k, t)| (k.to_vec(), t));
                self.fxc_feed(Ev::Up { x, y, b, mods: md });
                // Un pattern lache : la vue dessous le prend (une case de la
                // Session, une piste de l'arrangement) ; lache dans la
                // fenetre, il ne part pas ; ailleurs, on dit ou le poser.
                if let Some((ks, take)) = pattern {
                    let (sx, sy) = ui::cursor_pos();
                    if !self.carry_drop(sx, sy) {
                        self.carry_cancel();
                        if !ui::is_within(hwnd, ui::window_at(sx, sy))
                            && self.chords_drop(&ks, take, md.shift).is_none()
                        {
                            self.fxc_say("Drop it on a track or in the Session");
                        }
                    }
                }
                if !self.fxc.view.dragging() && ui::has_capture(hwnd) {
                    self.fxc.releasing = true;
                    ui::release_capture();
                    self.fxc.releasing = false;
                }
                Some(0)
            }
            // La souris part ailleurs pendant un geste (un menu, une autre
            // fenetre, Alt+Tab) : le geste finit, rien ne reste tenu.
            0x0215 if !self.fxc.releasing && m.lp != hwnd.0 => {
                if self.carrying_pattern() {
                    self.carry_cancel();
                }
                if self.fxc.view.dragging() {
                    self.fxc.view.cancel();
                    for a in self.fxc.view.take_pending() {
                        self.fxc_act(a);
                    }
                    self.fxc_kick();
                }
                Some(0)
            }
            msg::MOUSEWHEEL | msg::MOUSEHWHEEL => {
                let (cx, cy) = ui::screen_to_client(hwnd, x as i32, y as i32);
                let d = ((m.wp >> 16) & 0xFFFF) as u16 as i16 as f32 / 120.0;
                let (dx, dy) = if m.msg == msg::MOUSEWHEEL {
                    (0.0, d)
                } else {
                    (d, 0.0)
                };
                self.fxc_feed(Ev::Wheel {
                    x: cx as f32,
                    y: cy as f32,
                    dx,
                    dy,
                    mods: md,
                });
                Some(0)
            }
            msg::CLOSE => {
                self.queue(WinOp::FxcClose);
                Some(0)
            }
            cp_sys::shell::WM_DROPFILES => {
                let (files, x, y) = cp_sys::shell::take_drop(m.wp);
                if let Some(f) = files.into_iter().next() {
                    // Sur un oscillateur : a lui.
                    match self.fxc.view.osc_at(x as f32, y as f32) {
                        Some(l) => self.fxc_source_load_into(l, &f),
                        None => self.fxc_source_load(&f),
                    }
                }
                Some(0)
            }
            msg::DESTROY => {
                let ours = self.fxc.win.as_ref().is_some_and(|w| w.closing);
                if !ours {
                    self.fxc.win = None;
                }
                None
            }
            _ => None,
        }
    }

    /// Les GUID des effets internes de la piste.
    pub(crate) fn fxc_guids(&self) -> cp_fxcview::Guids {
        use cp_fxc::slots::FxKind;
        let c = &self.fxc.chain;
        let g = |k| c.find(k).and_then(|i| c.fx.get(i)).map(|f| f.guid.clone());
        cp_fxcview::Guids {
            sg: g(FxKind::SoundGen),
            seq: g(FxKind::Seq),
            source: g(FxKind::Source),
            notes: g(FxKind::Notes),
            shapes: g(FxKind::Shapes),
            bridge: g(FxKind::Bridge),
            keys: g(FxKind::Keys),
        }
    }

    /// Les effets internes dont un snapshot garde les reglages menes.
    pub(crate) fn fxc_internals(&self) -> cp_fxc::preset::Internals {
        use cp_fxc::slots::FxKind;
        let g = self.fxc_guids();
        let c = &self.fxc.chain;
        cp_fxc::preset::Internals {
            sg: g.sg,
            seq: g.seq,
            source: g.source,
            notes: g.notes,
            // La banque d'avant (un snapshot d'avant la cite).
            bank: c
                .find(FxKind::Bank)
                .and_then(|i| c.fx.get(i))
                .map(|f| f.guid.clone()),
            bridge: g.bridge,
            shapes: g.shapes,
        }
    }

    /// Pour l'auto-test et le journal : ce que montre la fenetre.
    pub(crate) fn fxc_state_line(&self) -> String {
        let p = &self.fxc;
        format!(
            "open={} track={} tracked={} links={} fx={} shapes={} mix={} sg={} src={} notes={} seq={} pad={:.2},{:.2} nav={} stats={:?}",
            p.win.is_some() as u8,
            if p.guid.is_empty() { "-" } else { &p.guid },
            p.t.tracked_count(),
            p.plan.links.len(),
            p.rows.len(),
            p.shapes.is_some() as u8,
            p.chain.find(cp_fxc::slots::FxKind::Mix).is_some() as u8,
            p.sg.as_ref().is_some_and(|j| j.enabled) as u8,
            p.source.as_ref().is_some_and(|j| j.enabled) as u8,
            p.notes.is_some() as u8,
            p.seq.is_some() as u8,
            p.t.pad.x,
            p.t.pad.y,
            p.t.pad.nav as u8,
            p.stats
        )
    }

    pub(crate) fn fxc_act_dock(&mut self, a: &Act) -> bool {
        let Some(h) = self.fxc.win.as_ref().map(|w| w.hwnd) else {
            return false;
        };
        match a {
            Act::DockGrab => self.dock_grab(h),
            Act::DockSwitch(i) => self.dock_switch(h, *i),
            Act::DockClose(i) => self.dock_close(h, *i),
            Act::ViewMenu(x, y) => self.fxc_place_menu(*x, *y),
            _ => return false,
        }
        true
    }
}
