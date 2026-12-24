//! La vue de FX Constellation, sans Windows.
//!
//! Une image se construit en deux temps : [`View::build`] pose tous les
//! elements (leur rectangle, leur controle, leur aspect) ; le dessin, le test
//! de la souris et les infobulles relisent la MEME liste. Un controle est
//! donc toujours la ou il est dessine.
//!
//! La vue ne change rien d'elle-meme au modele : chaque geste devient une
//! [`Act`] que le module applique (et qui revient a l'image suivante).
//!
//! ```text
//! ┌ barre de commande : preset ‹ › 💾 · snapshot ‹ › + · Lock · Single|Granular · Manual|Walk|Figures ┐
//! ├ gauche ─────┬ centre : Effects | Source | Sequencer ─────────────┬ droite : sources ─┤
//! │ pad, pied,  │  la chaine d'effets, leurs parametres               │ Track|Global|Links│
//! │ navigation, │                                                     │ tuiles, slot      │
//! │ ROLL, macros│  clavier                                            │                   │
//! └ barre d'etat : comptes · Release all links · Stop all engines · PAD ← X Y ─────────────┘
//! ```

pub mod amp;
pub mod axisui;
pub mod big;
mod build;
pub mod chordpad;
pub mod chordui;
mod damage;
mod devdisp;
pub mod device;
pub use device::solo_size;
mod draw;
pub mod kindui;
pub mod modpop;
mod osc;
pub mod panels;
pub mod patch;
mod patch_build;
mod patch_draw;
pub mod rollui;
pub mod seqpats;
pub mod shapes;
mod source;
mod start;
pub mod topbar;

pub use source::{band, band_layer};
pub use start::Blank;
pub use topbar::Tag;

/// L'effet avant lequel tombe un depot (voir [`View::drop_place`]) : le
/// premier en-tete d'effet plus bas que le point.
pub(crate) fn drop_place(items: &[Item], x: f32, y: f32) -> Option<String> {
    let list = items
        .iter()
        .rev()
        .find(|i| i.ctl == Ctl::FxList && i.r.has(x, y))?;
    items
        .iter()
        .filter_map(|i| match &i.ctl {
            Ctl::FxHead(g) if i.r.x >= list.r.x && i.r.x < list.r.right() && i.r.cy() > y => {
                Some((i.r.y, g.clone()))
            }
            _ => None,
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, g)| g)
}

#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use cp_fxc::links::Plan;
use cp_fxc::model::Track;
use cp_fxc::rollkind::RollSets;
use cp_fxc::seqclip::Take;
use cp_gfx::Color;
use cp_gfx::text::TextCache;
use cp_ui::handle::{DockTabs, HANDLE_DRAG_PX, Press};

/// Ce que la souris allume dans les onglets (`DockTabs::lit`).
type DockLit = (Option<usize>, bool, Option<usize>);
use cp_ui::pop::{Out, Pop};
use cp_ui::{Button, Ev, Mods, Theme, vk};

use crate::patch::ZONES;

pub use build::{Item, Look, Ring, live_of, note_name};

/// Un rectangle de la vue.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct R {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl R {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> R {
        R { x, y, w, h }
    }
    pub fn has(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn inset(&self, d: f32) -> R {
        R::new(
            self.x + d,
            self.y + d,
            (self.w - 2.0 * d).max(0.0),
            (self.h - 2.0 * d).max(0.0),
        )
    }
    pub fn cx(&self) -> f32 {
        self.x + self.w / 2.0
    }
    pub fn cy(&self) -> f32 {
        self.y + self.h / 2.0
    }
}

/// Un parametre montre.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ParamRow {
    /// La cle du modele (« {GUID}#indice »).
    pub key: String,
    pub index: usize,
    pub name: String,
    /// La valeur que l'effet joue (normalise), calculee par le module.
    pub live: f64,
    /// Sa valeur telle que l'effet l'affiche.
    pub text: String,
    /// 0 continu, 2 interrupteur, 3..10 crans.
    pub steps: u8,
}

/// La punaise d'un effet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pin {
    #[default]
    No,
    /// Il garde sa place quand ROLL melange la chaine.
    Here,
    /// Toujours en fin de chaine : ce qu'on ajoute se pose avant lui.
    Last,
}

/// Un effet montre.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FxRow {
    pub guid: String,
    pub name: String,
    pub enabled: bool,
    /// Son de eteint : ROLL le laisse (ses reglages, son etat, sa place).
    /// Ses modulations, ses liens et le pad n'en savent rien.
    pub detached: bool,
    /// Sa punaise.
    pub pin: Pin,
    pub params: Vec<ParamRow>,
    /// Les parametres que les mots caches retirent de la liste.
    pub hidden: usize,
    /// Un effet maison (« (FX Constellation) » dans son nom complet) : son
    /// noeud de PATCH dessine sa reponse.
    pub house: bool,
    /// Son format, tel que REAPER le prefixe (« VST3 », « JS », « CLAP »).
    pub format: String,
    /// Les vu-metres d'un effet maison (« (meter) » dans leur nom, jamais
    /// des rangees) : (rang du curseur, valeur en unites du JSFX), lus a
    /// l'image quand il est montre ; un DSP qui ne tourne plus les remet au
    /// repos.
    pub meters: Vec<(usize, f64)>,
    /// Ce qui entre dans un EQ 3 montre, lu a l'image : [`SPEC_N`] niveaux
    /// en dB, de 20 Hz a 20 kHz sur un axe logarithmique.
    pub spec: Option<std::sync::Arc<Vec<f32>>>,
    /// Une tuile du lot d'effets present (`cp_fxc::batch`) : son cadenas.
    pub tile: Option<bool>,
    /// Les caracteres de ROLL que ses marques lui donnent ; aucun : ceux de
    /// la table (`cp_fxc::rollfx`).
    pub marks: Option<u8>,
}

/// Les points du spectre derriere la courbe d'EQ 3.
pub const SPEC_N: usize = 150;

/// Les gestes de la barre des lots d'effets ([`Ctl::Batch`]).
pub mod batch {
    pub const ROLL: u8 = 0;
    pub const PREV: u8 = 1;
    pub const NEXT: u8 = 2;
    pub const KEEP: u8 = 3;
}

/// Un effet interne montre dans un onglet (le sequenceur, CP Source, le JSFX
/// des notes) : ses curseurs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Js {
    /// Valeurs brutes, normalisees, et affichees, par curseur.
    pub raw: Vec<f64>,
    pub norm: Vec<f64>,
    pub enabled: bool,
}

impl Js {
    pub fn r(&self, p: usize) -> f64 {
        self.raw.get(p).copied().unwrap_or(0.0)
    }
    pub fn n(&self, p: usize) -> f64 {
        self.norm.get(p).copied().unwrap_or(0.0)
    }
    pub fn has(&self, p: usize) -> bool {
        p < self.raw.len()
    }
}

/// Ce que le module donne a chaque image.
pub struct Data<'a> {
    /// La piste montree (aucune : « No track selected. »).
    pub track: Option<&'a str>,
    /// Elle n'a pas de WorkStation : l'etat vide a la place des panneaux
    /// ([`start`]).
    pub blank: Option<Blank>,
    /// Son numero (0 : la maitre) et sa couleur.
    pub track_num: u32,
    pub track_color: Option<Color>,
    /// La piste choisie dans REAPER, quand c'est une autre (la vue est
    /// verrouillee, ou ne suit pas la maitre).
    pub away: Option<&'a Tag>,
    /// Son GUID (PATCH y range ses places et ses parametres montres).
    pub track_guid: &'a str,
    /// La crete de sa sortie (0..1+, lineaire), lue seulement quand PATCH
    /// est montre.
    pub peak: Option<f32>,
    pub locked: bool,
    pub t: &'a Track,
    pub fx: &'a [FxRow],
    /// Les effets internes dont les reglages se menent (CP Source, le Sound
    /// Gen, le sequenceur, la banque, les macros) : jamais montres comme des
    /// rangees, ils nomment leurs reglages ([`Data::named_rows`]).
    pub inner: &'a [FxRow],
    pub plan: &'a Plan,
    /// Le bridge est sur la piste (le pad passe par des liens natifs).
    pub bridge: bool,
    /// Walk ou Figures tourne dans le bridge.
    pub engine_runs: bool,
    /// La tete de lecture de chaque forme (source 301..316 -> x, 0..1).
    pub heads: &'a BTreeMap<i32, f64>,
    pub seq: Option<&'a Js>,
    /// « CP Source » (le plugin) sur la piste : ses reglages, 0..1. Absent :
    /// l'onglet Source montre ses defauts (ON eteint) et chaque geste rend
    /// son `Ctl` habituel (le module pose alors CP Source, puis l'applique).
    pub source: Option<&'a Js>,
    /// Le nom du son de chaque couche (vide : aucun).
    pub source_samples: [&'a str; cp_source::LAYERS],
    /// La forme du son de chaque couche : la crete (0..1) par colonne, sur
    /// tout le fichier (vide : inconnue). Les barres de SAMPLE et GRAIN.
    pub source_waves: [&'a [f32]; cp_source::LAYERS],
    pub macros: [f64; 8],
    pub preset: &'a str,
    pub modified: bool,
    pub snapshot_label: String,
    pub has_preset: bool,
    /// Le fondu A → B (aucun : pas de capture A et B).
    pub morph: Option<f64>,
    pub roll: &'a RollSets,
    pub links: usize,
    /// Les parametres menes, par une source ou par le pad (`PState::led`).
    pub led: usize,
    /// La valeur vive de chaque source (0..1).
    pub src: &'a BTreeMap<i32, f64>,
    pub msg: Option<&'a str>,
    /// La note que le clavier tient.
    pub kb_note: Option<u8>,
    /// Les effets internes de la piste.
    pub guids: Guids,
    /// Les sources armees pour la capture.
    pub capture: usize,
    /// Les modulateurs de la piste montree (ses formes, ses sources de
    /// note), puis les globaux du projet (`cp_fxc::mods`). Les voies SEQ A /
    /// B n'y sont pas : elles viennent avec le sequenceur ([`Data::seq`]).
    pub mods: &'a [ModRow],
    /// L'ampli de CP Source en forme (la bande AMP, [`amp`]).
    pub amp: AmpData<'a>,
    /// Les derniers tirages de ROLL sur cette piste (la bande de l'histoire).
    pub hist: Option<&'a cp_fxc::rollall::History>,
    /// Les accords hors du sequenceur de la piste (le panneau CHORDS).
    pub chords: chordpad::ChordsData<'a>,
    /// Les lots d'effets : le rang du lot present (aucun : ils ont quitte la
    /// chaine), et combien l'histoire en garde.
    pub batch: (Option<usize>, usize),
}

/// L'ampli de CP Source tel que la piste le tient (`cp_fxc::srcamp`) : ses
/// reglages sont ceux de [`Data::source`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AmpData<'a> {
    /// L'ampli dessine (aucun : la forme generee de ses reglages).
    pub drawn: Option<&'a cp_shape::Shape>,
    /// Le preset de depart (son nom).
    pub preset: &'a str,
    /// Le tempo du projet (les temps cales).
    pub tempo: cp_fxc::srcamp::Tempo,
}

impl Default for AmpData<'_> {
    fn default() -> Self {
        AmpData {
            drawn: None,
            preset: cp_fxc::srcamp::DEFAULT_PRESET,
            tempo: cp_fxc::srcamp::Tempo::default(),
        }
    }
}

impl Data<'_> {
    /// Les rangees qui nomment un parametre (cle du modele) : celles de
    /// EFFECTS, puis les effets internes qu'aucune liste ne montre (l'onglet
    /// Links, ce qu'un slot mene).
    pub fn named_rows(&self) -> impl Iterator<Item = &FxRow> {
        self.fx.iter().chain(self.inner.iter())
    }
}

/// Un modulateur tel que la vue le montre.
#[derive(Clone, Debug, PartialEq)]
pub struct ModRow {
    /// Le global du projet qu'il est ; 0 : un modulateur de la piste.
    pub id: u32,
    pub name: String,
    /// Le rang de sa couleur (la palette des sources).
    pub color: u8,
    /// Sa source sur la piste montree : 301..316 (une forme de la piste ou
    /// la copie d'un global), 231..234 (une source de note). Aucune : un
    /// global qui n'a pas encore de copie ici.
    pub slot: Option<i32>,
    /// Sa forme : ses points, ses reglages tels que le JSFX les tient (un
    /// global sans copie : celle du projet). Aucune : une source de note.
    pub shape: Option<cp_shape::Shape>,
    /// Allumee (une forme : le curseur « On » de son slot).
    pub on: bool,
    /// Une forme qui peut suivre l'ampli de CP Source (l'ENV 1 d'avant) : si
    /// elle le suit.
    pub follow_amp: Option<bool>,
}

impl ModRow {
    pub fn global(&self) -> bool {
        self.id != 0
    }
}

/// Les GUID des effets internes de la piste (les reglages modulables).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Guids {
    /// L'ancien Sound Gen (le module le garde pour ses instantanes ; la vue
    /// ne le montre plus).
    pub sg: Option<String>,
    pub seq: Option<String>,
    pub source: Option<String>,
    /// « FX Constellation - Notes » (les sources de note).
    pub notes: Option<String>,
    /// « FX Constellation - Shapes » (les reglages des formes).
    pub shapes: Option<String>,
    pub bridge: Option<String>,
    /// « FX Constellation - Keys » (le clavier de la fenetre en MIDI).
    pub keys: Option<String>,
}

/// Les parametres du sequenceur qu'une source peut moduler : le swing, la
/// transposition, les pas des voies a valeurs et leur bas, la mutation, le
/// de et le haut de chaque voie, comment les accords partent (gratte, tenue,
/// velocite).
pub fn seq_modulable(p: usize) -> bool {
    if p == 4 || p == 9 || (251..=253).contains(&p) {
        return true;
    }
    if !(20..218).contains(&p) {
        return false;
    }
    let l = (p - 20) / 22;
    let k = (p - 20) % 22;
    let bools = panels::LANES[l].bools;
    match k {
        0..=15 | 20 => !bools,
        18 | 19 | 21 => true,
        _ => false,
    }
}

/// Ce que tient le premier bouton d'une forme ([`Ctl::ShapeKnob`] 0).
///
/// CALEE, LE BOUTON PARCOURT LES DIVISIONS (`cp_shape::rate`) et ne tient
/// aucun curseur que des sources menent : la division calee d'une boucle
/// EST sa position (`beat / division`), une division menee la ferait sauter
/// de phase a chaque pas ; le curseur « Rate » du JSFX est une frequence
/// (un lien la mene en Hz, lineaire), « Sync » une liste dans l'ordre du
/// curseur (droite, pointee, triolet par base), pas par duree ; et la copie
/// d'une forme dans CP Source ne suit pas la modulation de ses reglages. Les
/// liens poses sur la vitesse libre restent, et rejouent quand SYNC
/// s'eteint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum First {
    /// La vitesse libre d'une boucle (Hz).
    Rate,
    /// La duree libre d'une forme qui s'arrete (ms).
    Time,
    /// La division, calee.
    Div,
}

impl From<bool> for First {
    /// Une forme libre : `loops` (une boucle) donne sa vitesse, sinon sa
    /// duree.
    fn from(loops: bool) -> First {
        if loops { First::Rate } else { First::Time }
    }
}

impl First {
    /// Le premier bouton de la forme `s` (aucune : la vitesse).
    pub fn of(s: Option<&cp_shape::Shape>) -> First {
        match s {
            Some(s) if s.sync.is_some() => First::Div,
            Some(s) => s.mode.loops().into(),
            None => First::Rate,
        }
    }
}

/// Le curseur du JSFX Shapes qu'un bouton de l'editeur d'une forme tient
/// ([`Ctl::ShapeKnob`] : 0 la vitesse ou la duree, aucun cale ([`First`]),
/// 1 amount, 2 le lissage, 3 le hasard) pour la forme `slot` (301..316).
pub fn shape_knob_param(k: u8, slot: i32, first: impl Into<First>) -> Option<usize> {
    use cp_fxc::slots::shapes::{Field, p, slot as of};
    let n = of(slot)?;
    let f = match k {
        0 => match first.into() {
            First::Rate => Field::Rate,
            First::Time => Field::Time,
            First::Div => return None,
        },
        1 => Field::Amount,
        2 => Field::Smooth,
        _ => Field::Random,
    };
    Some(p(n, f))
}

/// Le parametre (cle du modele) qu'un bouton d'un effet interne tient : un
/// reglage du sequenceur ou de CP Source, un reglage de la forme choisie,
/// une macro. Le PITCH d'une couche de CP Source se module par son PITCH MOD
/// ([`cp_source::link_target`] : continu, en demi-tons). `first` : ce que
/// tient le premier bouton de la forme choisie ([`First::of`] ; un booleen
/// : elle tourne, libre).
pub fn internal_key(c: &Ctl, g: &Guids, sel_slot: i32, first: impl Into<First>) -> Option<String> {
    use cp_fxc::model::pkey;
    use cp_fxc::slots::bridge;
    let first = first.into();
    match c {
        Ctl::Js(panels::SEQ, p) => {
            if !seq_modulable(*p) {
                return None;
            }
            Some(pkey(g.seq.as_ref()?, *p))
        }
        Ctl::Js(panels::SRC, p) if cp_source::is_modulable(*p) => {
            Some(pkey(g.source.as_ref()?, cp_source::link_target(*p)))
        }
        Ctl::ShapeKnob(k) => Some(pkey(
            g.shapes.as_ref()?,
            shape_knob_param(*k, sel_slot, first)?,
        )),
        Ctl::Macro(n) => Some(pkey(g.bridge.as_ref()?, bridge::MACRO_IN + *n as usize - 1)),
        _ => None,
    }
}

impl Ctl {
    /// Le modulateur que ce controle montre (sa tuile, son point, la tete de
    /// son editeur) : le survoler allume les boutons qu'il mene.
    pub(crate) fn source(&self) -> Option<i32> {
        match self {
            Ctl::Tile(s) | Ctl::TileDot(s) | Ctl::HeadDot(s) | Ctl::AmpDot(s) => Some(*s),
            _ => None,
        }
    }
}

/// Une source peut-elle moduler ce reglage ? (Jamais ses propres reglages :
/// une forme ne mene pas sa vitesse.)
pub fn self_source(c: &Ctl, slot: i32, sel_slot: i32) -> bool {
    match c {
        Ctl::ShapeKnob(_) => slot == sel_slot,
        Ctl::Macro(n) => slot == 210 + *n as i32,
        Ctl::Js(panels::SEQ, p) => {
            let l = p.saturating_sub(20) / 22;
            (*p >= 20 && l == 7 && slot == 221) || (*p >= 20 && l == 8 && slot == 222)
        }
        _ => false,
    }
}

/// Les controles. Le module les interprete (les menus aussi).
/// Le temps qu'un point du sillage du pad reste visible.
pub const TRAIL_LIFE: Duration = Duration::from_millis(1400);
/// Le temps de l'effet d'un saut du pad.
pub const JUMP_LIFE: Duration = Duration::from_millis(800);
/// Au-dela de ce pas entre deux images (pad 0..1), le pad a saute.
const JUMP_MIN: f64 = 0.12;

/// Un saut du pad : d'ou, ou, quand.
pub(crate) type Jump = ((f64, f64), (f64, f64), Instant);

#[derive(Clone, Debug, PartialEq)]
pub enum Ctl {
    None,
    DockHandle,
    // La barre de commande.
    PresetPrev,
    PresetNext,
    PresetField,
    PresetSave,
    SnapPrev,
    SnapNext,
    SnapField,
    SnapAdd,
    Lock,
    // La piste : la precedente, la liste, la suivante, celle de REAPER.
    TrackPrev,
    TrackField,
    TrackNext,
    TrackAway,
    /// La capture : le menu de ce qu'on arme.
    Capture,
    Granular(bool),
    Nav(u8),
    Morph,
    Settings,
    Help,
    // La zone de gauche.
    Pad,
    ZoneClear,
    PadReset,
    /// Un reglage du pad (smooth, vitesse, marche, figure...).
    PadField(PadF),
    WalkJump,
    WalkSync,
    Figure(u8),
    GRange,
    GrainGrid,
    GrainRoll,
    Roll,
    RollAxis(u8),
    /// ROLL partout (`rollui`) : le reglage a cote de ROLL, le resume de la
    /// portee (ils ouvrent les reglages), un tirage de l'histoire, une
    /// rangee du menu d'un bouton (`rollui::row`), un controle des reglages
    /// (`rollui::pop`), la carte d'un popover (vrai : le menu d'un bouton ;
    /// elle garde la souris). La vue s'en charge.
    RollGear,
    RollScope,
    RollHist(u8),
    /// Une pastille de caractere, « + n FX », le petit de d'une tete de
    /// panneau (le rang de sa zone dans `rollall::AREAS`) : `kindui`.
    RollKind(u8),
    RollFx,
    RollArea(u8),
    /// Le petit carre d'un bouton (le bouton qu'il marque) : ROLL le prend
    /// ou le laisse.
    RollPick(Box<Ctl>),
    RollMenu(u8),
    RollPop(u16),
    RollCard(bool),
    Macro(u8),
    MacroDot(u8),
    // Le centre.
    Tab(u8),
    /// La liste des effets (un depot s'y pose).
    FxList,
    AddFx,
    /// Les lots d'effets (`batch`) : un geste de la barre de la chaine.
    Batch(u8),
    /// Une tuile du lot (le GUID de l'effet) : 0 son cadenas, 1 son de.
    BatchTile(String, u8),
    CollapseAll,
    UntrackAll,
    Values,
    FxHead(String),
    /// Les verbes d'un effet : 0 fenetre, 1 contourner, 2 X/Y, 3 portees,
    /// 4 bases, 5 menu, 6 retirer de la chaine, 7 son de (ROLL le tire ou
    /// le laisse), 8 sa punaise.
    FxVerb(String, u8),
    /// La poignee d'un effet (son GUID) : la tirer change sa place
    /// dans la chaine. La vue s'en charge (`Act::ReorderFx`).
    FxGrip(String),
    /// Une case de la queue d'un device : poser ce parametre (sa cle) a
    /// cette valeur (normalisee). La vue en fait un `Act::Value` sur son
    /// `Ctl::Knob` ; une source lachee dessus module le parametre.
    FxSet(String, f64),
    /// L'affichage d'un device maison (son GUID) : un clic le choisit. La vue
    /// s'en charge.
    DevBand(String),
    Sel(String),
    Knob(String),
    /// Les pastilles d'une rangee : 0 X, 1 Y, 2 N.
    Chip(String, u8),
    Src(String),
    // Le rack.
    RackTab(u8),
    Map,
    Fold,
    Tile(i32),
    TileDot(i32),
    /// Le point de la tete d'un editeur de modulateur (le panneau, PATCH, le
    /// grand editeur) : il se tire sur un bouton comme celui de sa tuile.
    HeadDot(i32),
    /// Le point de l'ampli de Source (la bande AMP, son grand editeur) : la
    /// source AMP (`mods::amp_place`), qui nait au premier lacher.
    AmpDot(i32),
    /// L'interrupteur du modulateur choisi (une forme : son curseur « On » ;
    /// une source sans slot : tous ses liens).
    SlotOn,
    /// L'editeur d'une forme : son mode (0 LOOP, 1 TRIGGER, 2 ONE-SHOT, 3
    /// SUSTAIN).
    ShapeMode(u8),
    /// Le menu des presets (les douze de `cp_shape::Preset`).
    ShapePreset,
    /// Le menu de la synchro (libre, ou une des 30 divisions).
    ShapeSync,
    /// La polarite : vrai unipolaire.
    ShapePol(bool),
    /// RATE ou TIME, AMOUNT, SMOOTH, RANDOM ([`shape_knob_param`]).
    ShapeKnob(u8),
    /// Le de : une graine neuve (de nouvelles valeurs au hasard).
    ShapeSeed,
    /// Ouvrir le grand editeur (`big`) sur la forme choisie. La vue s'en
    /// charge.
    ShapeExpand,
    /// SYNC du grand editeur : calee sur le tempo (la derniere division), ou
    /// libre.
    ShapeSyncOn,
    /// Le grand editeur : le fermer, l'outil (0 POINT, 1 BRUSH), GRID X,
    /// SNAP Y (des menus de la vue), retourner (vrai : gauche <-> droite),
    /// effacer, l'aide des gestes. La vue s'en charge.
    ShapeClose,
    ShapeTool(u8),
    ShapeGrid,
    ShapeSnap,
    ShapeFlip(bool),
    ShapeClear,
    ShapeHelp,
    /// Le dessin du grand editeur (ses gestes : la vue).
    ShapeArea,
    /// Le voile sous le grand editeur : il prend la souris.
    ShapeVeil,
    /// Suivre l'ampli de CP Source (l'ENV 1 d'avant).
    ShapeFollow,
    /// Une ligne de l'onglet Links : (parametre, rang de la source).
    LinkDepth(String, usize),
    LinkRemove(String, usize),
    /// Un lien sur un lien : (parametre, rang de la source, rang du
    /// modulateur de sa profondeur).
    DmodDepth(String, usize, usize),
    DmodRemove(String, usize, usize),
    /// La polarite d'un lien (parametre, rang de la source) : un clic
    /// bascule UNI <-> BI.
    LinkPol(String, usize),
    /// La polarite d'un lien sur un lien (parametre, rang, rang).
    DmodPol(String, usize, usize),
    /// Le popover d'un bouton module (`modpop`) : sa carte (elle garde la
    /// souris), le fermer. La vue s'en charge.
    ModPopBody,
    ModPopClose,
    /// RANGE du popover : jusqu'ou toutes les modulations du parametre
    /// emmenent le bouton ; tirer une poignee regle les montants de ce cote
    /// (des `Act::Value` de [`Ctl::LinkDepth`]).
    ModRange(String),
    /// Une puce sous un bouton module pendant qu'on porte une pastille :
    /// lachee dessus, la source module la profondeur de ce lien (parametre,
    /// rang de la source).
    DmodDrop(String, usize),
    /// Le plateau de ces puces (et le pont jusqu'au bouton) : il garde la
    /// pastille portee.
    ModTray,
    // La barre d'etat.
    Pill(u8),
    AxisKnob(u8),
    AxisDot(u8),
    StopEngines,
    ReleaseLinks,
    // Les reglages des effets internes, par leur onglet (`panels::SEQ`,
    // `SRC`, `NOTES`) et leur curseur.
    /// Un bouton : sa valeur 0..1 (normalisee).
    Js(u8, usize),
    /// Un menu : les cases du reglage (CP Source : `cp_source::enum_names`).
    JsMenu(u8, usize),
    /// Un interrupteur qu'un clic bascule (CP Source : HOLD aussi, qui
    /// reste tenu).
    JsToggle(u8, usize),
    /// Une case choisie : (onglet, curseur, case). CP Source : la case `i`
    /// de `cp_source::enum_names(p)`, ecrite `cp_source::enum_value(p, i)`.
    JsSet(u8, usize, i32),
    /// Allumer ou eteindre CP Source (absente : la poser).
    SourceOn,
    /// Le son d'une couche de CP Source : le fichier choisi dans le
    /// navigateur.
    SourceSample(u8),
    /// L'affichage d'un oscillateur (0 A, 1 B, 2 C) : il se tire.
    OscArea(u8),
    /// Une onde a cote de Shape (la couche ; 0 sinus, 1 triangle, 2 scie,
    /// 3 carre).
    OscWave(u8, u8),
    /// Les deux largeurs des oscillateurs (vrai : une carte chacun).
    OscCards(bool),
    /// Allumer ou eteindre une couche (A, B ou C : le bouton de chaque
    /// oscillateur).
    SourceLayerSwitch(u8),
    /// La tete d'une bande de la Source ([`band`]) : choisir sa couche. La
    /// vue s'en charge (le module recoit `Act::Changed`).
    SourceBand(u8),
    /// La tete d'une bande en accordeon : l'ouvrir ou la fermer (et choisir
    /// sa couche). La vue s'en charge.
    SourceFold(u8),
    /// Montrer l'onglet Source, cette bande ouverte (ENV 1 : « AMP »). La
    /// vue s'en charge.
    SourceOpen(u8),
    /// Le menu « ··· » de PLAY : Glide Mode, Priority, Phase de CP Source
    /// (trois sous-menus de `cp_source::enum_names`).
    SourceMore,
    /// Retirer CP Source de la piste (elle n'a plus de rangee dans EFFECTS ;
    /// Ctrl+Z la rend entiere).
    SourceRemove,
    /// Le puits de la bande AMP : l'ampli en forme, dessine sur place (la
    /// vue tient ses gestes, [`amp`]).
    AmpWell,
    /// Le preset de l'ampli (son menu : ADSR, Pluck, Pad, Swell, Gate).
    AmpPreset,
    /// Le grand editeur sur l'ampli. La vue s'en charge.
    AmpExpand,
    /// Revenir a l'ADSR : l'ampli dessine s'efface, les boutons restent.
    AmpReset,
    /// Les gestes du puits (une infobulle).
    AmpHelp,
    SeqAdd,
    SeqRemove,
    SeqPattern(u8),
    SeqLane(u8),
    /// Le nom d'une voie : l'ouvrir en grand, ou la replier. La vue s'en
    /// charge.
    SeqFocus(u8),
    /// L'aimant d'une voie ouverte (par 5 %). La vue s'en charge.
    SeqSnap,
    SeqLen(u8),
    SeqRail(u8),
    SeqRoll(u8),
    SeqRollAll,
    /// Les motifs de base d'une voie (`seqpats`).
    SeqPats(seqpats::P),
    /// La ligne CHORDS et ses fenetres (`chordui`).
    Chord(chordui::C),
    /// Le panneau CHORDS (`chordpad`).
    Play(chordpad::P),
    KbFold,
    Key(u8),
    /// Un global du projet sans copie sur cette piste : un clic l'y pose.
    ModTile(u32),
    /// Le « + » d'une categorie (`cp_fxc::mods::Cat::index`) : une forme
    /// (« Shape n », un sinus en boucle), une forme globale ; une source de
    /// note (la palette de PATCH : un menu s'il en manque plusieurs).
    ModAdd(u8),
    /// Le de de SHAPES : des formes neuves sur cette piste (leur dessin, leur
    /// vitesse), les places vides comprises ; les liens restent.
    ShapesRoll,
    /// Le globe de l'editeur : rendre globale la boucle choisie, ou la rendre
    /// a cette piste.
    ModGlobal,
    /// L'etat vide d'une piste sans WorkStation ([`Data::blank`]) : poser la
    /// Source ; commencer avec ses effets.
    StartSynth,
    StartFx,
    /// L'onglet d'un panneau (son rang dans [`PANELS`]).
    PanelTab(u8),
    /// Une couture de la disposition (son rang parmi celles posees).
    LSeam(u8),
    /// Le champ de recherche des parametres.
    Search,
    /// Les mots qui cachent des parametres : montrer, modifier.
    HideMenu,
    /// La barre de defilement d'une zone.
    ScrollBar(u8),
    /// Montrer le sillage du pad.
    PadTrail,
    /// Montrer les sauts du pad (position au hasard, preset).
    PadJumps,
    /// La vue de la WorkStation : 0 PANELS, 1 PATCH. La vue s'en charge.
    ViewMode(u8),
    /// PATCH : le fond du champ (un clic : rien de choisi).
    PatchField,
    /// PATCH : un noeud (son id).
    PatchNode(String),
    /// PATCH : un port d'un noeud (noeud, rang).
    PatchPort(String, u16),
    /// PATCH : un cable, et sa poignee de profondeur (l'id du cable).
    PatchCable(String),
    PatchHandle(String),
    /// PATCH : « + param » d'un noeud.
    PatchExpose(String),
    /// PATCH : choisir un modulateur dans l'inspecteur (une sortie des
    /// notes).
    PatchMod(i32),
    /// PATCH : cadrer tout le graphe, revenir a 100 %, re-ranger.
    PatchFit,
    PatchZoom,
    PatchArrange,
    /// PATCH : la Source en grand, dans PANELS.
    PatchToPanels,
    /// PATCH : retirer le cable choisi (par le chemin de toujours).
    PatchRemove,
    /// La palette : sa recherche, une famille, une rangee (famille, rang).
    PalFind,
    PalFam(u8),
    PalItem(u8, u8),
}

/// Les reglages du pad qu'un bouton tourne.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PadF {
    Smooth,
    MaxSpeed,
    WalkSpeed,
    WalkJitter,
    FigSpeed,
    FigSize,
    /// Le glissement des liens (0..2 s), dans tous les modes du pad.
    Slew,
}

/// La position (0..1) du bouton d'un reglage du pad. Le module tient la loi
/// inverse (`Act::Value`) ; le double-clic y pose le reglage d'un pad neuf.
pub fn pad_knob(f: PadF, p: &cp_fxc::model::Pad) -> f64 {
    match f {
        PadF::Smooth => p.smooth,
        PadF::MaxSpeed => (p.max_speed - 0.1) / 9.9,
        PadF::WalkSpeed => (p.walk_speed - 0.1) / 9.9,
        PadF::WalkJitter => p.walk_jitter,
        PadF::FigSpeed => (p.fig_speed - 0.01) / 9.99,
        PadF::FigSize => (p.fig_size - 0.1) / 0.9,
        PadF::Slew => (p.link_slew / 2.0).clamp(0.0, 1.0).sqrt(),
    }
}

/// Ce qui distingue une image du popover d'une autre : sa marque et ses
/// rectangles.
type PopKey = (u32, Vec<(f32, f32, f32, f32)>);

/// Ce que la vue demande au module.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    /// Le mode Map : un clic sur un bouton lie la source choisie, ou la
    /// delie si elle le mene deja.
    MapToggle(Ctl),
    /// Ce qu'un popover rend : (son contexte, le resultat).
    Pop(u32, Out),
    /// Un clic sur un controle (bouton, pastille, puce).
    Click(Ctl, Mods),
    /// Changer de piste, d'autant : `wrap`, la derniere mene a la premiere
    /// (une touche ; la molette, elle, s'arrete aux bouts).
    TrackStep {
        by: i32,
        wrap: bool,
    },
    /// Double-clic sur le nom de la piste : la renommer.
    TrackName,
    /// Un menu a ouvrir pour ce controle, a ce point de l'ecran (vue).
    Menu(Ctl, f32, f32),
    /// Une valeur 0..1 (bouton tourne, curseur).
    Value(Ctl, f64),
    /// Plusieurs reglages d'un meme geste (le debut d'un son et sa longueur).
    Values(Vec<(Ctl, f64)>),
    /// Une profondeur signee (Alt + glisser sur un bouton module).
    Depth(Ctl, f64),
    /// La fin d'un geste sur ce controle.
    End(Ctl),
    /// Double-clic : le controle revient a son defaut (tout bouton : celui
    /// de son effet ; une profondeur : zero ; la course du pad : entiere).
    /// Le module connait les defauts.
    Reset(Ctl),
    /// Une pastille de source lachee sur un controle.
    Drop(i32, Ctl),
    PadPress(f64, f64),
    PadDrag(f64, f64),
    PadRelease,
    /// Une zone tiree au clic droit (x0, x1, y0, y1).
    Zone([f64; 4]),
    /// L'etendue « Range » du pad (bas, haut).
    Range(f64, f64),
    /// Un pas peint : (voie, pas, valeur 0..1).
    Step(Ctl, u8, f64),
    /// Une note du clavier, enfoncee ou relachee.
    Note(u8, bool),
    /// Tirer l'onglet de la vue (le deplacer de docker).
    DockGrab,
    DockSwitch(usize),
    /// La croix d'un onglet du docker (ou le bouton du milieu sur lui) :
    /// fermer sa vue.
    DockClose(usize),
    ViewMenu(f32, f32),
    /// Un effet tire par sa poignee ou son en-tete : sa nouvelle place dans
    /// la chaine, avant cet effet (aucun : au bout).
    ReorderFx(String, Option<String>),
    /// Le meme geste avec Ctrl : une copie, a cette place.
    CopyFx(String, Option<String>),
    /// Rien a faire de plus que redessiner.
    Changed,
    /// Copier ce texte dans le presse-papiers (la recherche).
    Clip(String),
    /// Coller le presse-papiers dans la recherche.
    Paste,
    /// ROLL partout : le menu d'un bouton ou les reglages de ROLL ont change
    /// quelque chose (`cp_fxc::rollall::apply`).
    Roll(cp_fxc::rollall::Op),
    /// Revenir au tirage `i` de l'histoire (son instantane, un pas
    /// d'annulation).
    RollBack(usize),
    /// Tirer un axe de ROLL seul, tout de suite (son rang dans `AXES`).
    RollAxis(u8),
    /// Le grand editeur ecrit la forme `slot` : ses points et son point
    /// SUSTAIN (par `cp_shape::edit`) ; `true` : la fin d'un geste, le pas
    /// d'annulation (sinon une ecriture du geste en cours, que le son suit).
    ShapeDraw(i32, Box<cp_shape::Shape>, bool),
    /// La suite d'accords du pattern courant devient celle-ci.
    Chords(Box<cp_fxc::chords::Prog>),
    /// Un motif de base pose sur une voie : ses pas, sa longueur.
    SeqMotif(u8, Box<cp_fxc::seqpat::Motif>),
    /// Le rythme en coups du pattern courant devient celui-ci ; `true` : la
    /// fin d'un geste, le pas d'annulation (sinon une ecriture du geste en
    /// cours, que le son suit).
    SeqHits(Box<cp_fxc::chords::Rhythm>, bool),
    /// Faire entendre un accord (le panneau CHORDS), ou le relacher.
    Hear(chordpad::Hear),
}

/// Une touche : a nous, du texte, ou a REAPER.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyUse {
    Eat,
    /// Du texte (la recherche) : la fenetre le recoit en WM_CHAR.
    Text,
    NotMine,
}

/// Ce que fait un point qu'on relache sans l'avoir tire.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Tap {
    /// Le point d'une tete : sa source est deja choisie (un clic ne ferme pas
    /// l'editeur qu'on regarde).
    Nothing,
    /// La source se choisit, comme par un clic sur sa tuile.
    Pick,
    /// Le second clic d'un double : le grand editeur de la forme, comme sur
    /// sa tuile (au relachement : un second appui peut encore tirer).
    Expand,
}

/// Le geste en cours.
#[derive(Clone, Debug, PartialEq)]
enum Drag {
    /// Une couture de la disposition, tiree.
    LSeam {
        seam: cp_ui::layout::Seam,
        off: f32,
    },
    /// L'onglet d'un panneau : un clic le montre, un glisser le deplace.
    PanelTab {
        panel: u8,
        x0: f32,
        y0: f32,
        moved: bool,
    },
    /// Un bouton : sa valeur et sa profondeur au depart.
    Knob {
        ctl: Ctl,
        y0: f32,
        v0: f64,
        depth0: f64,
        alt: bool,
        fine: bool,
        moved: bool,
        bipolar: bool,
    },
    /// Un curseur horizontal (le fondu, la largeur).
    /// Relatif : un clic ne change rien, le glisser part de la valeur
    /// (Shift : dix fois plus fin, sans saut).
    Fader {
        ctl: Ctl,
        r: R,
        x0: f32,
        v0: f64,
        fine: bool,
    },
    /// Le bas ou le haut de l'etendue « Range » (0 bas, 1 haut, 2 les deux) ;
    /// Shift : dix fois plus fin, sans saut.
    Range {
        r: R,
        which: u8,
        x0: f32,
        lo0: f64,
        hi0: f64,
        fine: bool,
    },
    /// Le pad : le point du depart et la souris qui l'a pris ; Shift : dix
    /// fois plus fin, sans saut.
    Pad {
        r: R,
        p0: (f64, f64),
        at: (f32, f32),
        fine: bool,
    },
    Zone {
        r: R,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
    },
    /// L'affichage d'un oscillateur.
    Osc(osc::AreaDrag),
    /// Une pastille de source qu'on tire.
    Source {
        slot: i32,
        x0: f32,
        y0: f32,
        moved: bool,
        tap: Tap,
    },
    /// Des pas peints (voie de sequenceur ou pas d'un slot STEP).
    Paint {
        ctl: Ctl,
        r: R,
        n: u8,
        last: Option<(u8, f64)>,
        /// Une voie a interrupteurs pose l'inverse du premier pas touche.
        fill: Option<f64>,
        /// Une voie ouverte : sa regle (dans la fenetre), son aimant.
        ruler: Option<panels::Ruler>,
        snap: bool,
        /// Shift : le geste fin, relatif (y et valeur de depart).
        fine: Option<(f32, f64)>,
        /// La valeur posee au dernier pas (brute).
        pen: f64,
        /// Alt : la gomme. Une valeur revient a son defaut, un interrupteur
        /// s'eteint.
        erase: bool,
    },
    /// Un clic qui attend son relachement (boutons).
    Press {
        ctl: Ctl,
        mods: Mods,
    },
    Handle {
        x0: f32,
        y0: f32,
    },
    /// La puce d'un pattern du sequenceur : un clic le joue ; au-dela de
    /// 4 px, on le porte hors de la fenetre (le glisser commun : une case
    /// libre de la Session en fait un clip MIDI).
    Pattern {
        ks: Vec<u8>,
        /// Celui qu'un simple clic joue (aucun : la pastille d'un clip).
        play: Option<u8>,
        take: Take,
        x0: f32,
        y0: f32,
        moved: bool,
    },
    Key(u8),
    /// Le curseur d'une barre de defilement : (zone, y de depart, defilement
    /// de depart, contenu par pixel de piste).
    Scroll {
        z: u8,
        y0: f32,
        s0: f32,
        k: f32,
    },
    /// PATCH : un noeud tire (d'ou, sa place de depart).
    PatchNode {
        id: String,
        x0: f32,
        y0: f32,
        nx: f32,
        ny: f32,
        moved: bool,
    },
    /// PATCH : un lien tire d'une sortie de source.
    PatchLink {
        slot: i32,
        node: String,
        from: (f32, f32),
        x0: f32,
        y0: f32,
        moved: bool,
    },
    /// PATCH : la poignee de profondeur d'un cable (Shift : fin).
    PatchDepth {
        id: String,
        ctl: Ctl,
        y0: f32,
        d0: f64,
        moved: bool,
        fine: bool,
    },
    /// PATCH : la main (le bouton du milieu).
    PatchPan {
        x0: f32,
        y0: f32,
        p0: (f32, f32),
    },
    /// Un geste dans le dessin du grand editeur (son brouillon : `big`).
    Shape(big::G),
    /// Un montant du popover d'un bouton module : absolu (le clic pose la
    /// valeur sous la souris) ; Shift, fin et relatif (x et valeur de
    /// depart, -1..1).
    Amount {
        ctl: Ctl,
        r: R,
        fine: Option<(f32, f64)>,
    },
    /// RANGE du popover : une poignee tiree (vrai : celle du haut) ; les
    /// profondeurs et neutres des modulations au depart.
    ModRange {
        key: String,
        r: R,
        hi: bool,
        base: f64,
        spans: Vec<(f64, f64)>,
        x0: f32,
        moved: bool,
    },
    /// Un geste dans le puits de l'ampli (son brouillon : `amp`).
    Amp(amp::Grab),
    /// Un curseur de ROLL (une borne de la portee d'un bouton, son montant,
    /// l'intensite).
    RollSlide {
        what: rollui::Slide,
        r: R,
        /// Maj a l'appui : fin et relatif (x et valeur de depart).
        fine: Option<(f32, f64)>,
    },
    /// La pastille d'un axe de ROLL, tiree : son reglage.
    Axis(axisui::AxisDrag),
    /// Une pastille de caractere, ou « + n FX ».
    Kind(kindui::KindDrag),
    /// Un accord de la ligne CHORDS, ou son bord.
    Chord(chordui::ChordDrag),
    /// Un geste du panneau CHORDS.
    Play(chordpad::G),
    /// Un effet tire dans la chaine par sa poignee ou son en-tete (`head` :
    /// sans bouger, c'est un clic) : lequel, d'ou, les bords de la liste.
    Grip {
        guid: String,
        head: bool,
        x0: f32,
        y0: f32,
        pool: (f32, f32),
        moved: bool,
    },
}

impl View {
    /// La disposition posee dans la taille de la derniere image.
    pub fn solve_now(&self) -> cp_ui::layout::Solved {
        crate::build::ws_solve(self, self.size.0, self.size.1)
    }

    /// Montre un panneau (le rouvre s'il etait ferme).
    pub fn show_panel(&mut self, name: &str) {
        if !self.layout.has(name) {
            self.layout.add(name, None);
        } else {
            self.layout.activate(name);
        }
        self.mark();
    }
}

/// L'etat propre de la vue (rien de ce qu'elle montre du modele).
pub struct View {
    pub dock: DockTabs,
    pub scale: f32,
    dirty: bool,
    /// L'onglet du centre : 0 Parameters, 1 Sound Gen, 2 Seq.
    pub tab: u8,
    /// L'onglet du rack : 0 Track, 1 Global, 2 Links.
    pub rack_tab: u8,
    pub rack_fold: bool,
    /// Le mode Map (a la Bitwig) : tirer un bouton regle la profondeur de la
    /// source choisie. Jamais garde.
    pub map: bool,
    /// La source choisie dans le rack (0 : aucune ; le module la remet a 0
    /// quand la piste change). L'editeur ne montre qu'un modulateur qui
    /// existe et qui est choisi.
    pub sel_slot: i32,
    /// Les defilements : 0 les effets, 1 les modulateurs, 2 la
    /// Constellation, 3 la Source, 4 le sequenceur, 5 les macros ; PATCH :
    /// 7 la palette, 8 l'inspecteur (6, le champ, ne defile pas).
    pub scroll: [f32; ZONES],
    /// La disposition des panneaux (la WorkStation) : celle de la classe de
    /// taille courante. Chaque classe garde la sienne ([`View::layouts`]).
    pub layout: cp_ui::layout::Layout,
    /// Les dispositions des trois classes de taille (petite, moyenne,
    /// large) ; celle de la classe courante vit dans `layout`.
    pub layouts: [cp_ui::layout::Layout; 3],
    pub layout_class: usize,
    /// La ou tomberait l'onglet qu'on tire.
    pub drop_preview: Option<R>,
    pub show_values: bool,
    pub kb_open: bool,
    /// Les bandes de la Source ouvertes quand elle se range en accordeon
    /// (un bit par bande, [`band`]).
    pub src_open: u8,
    /// Les oscillateurs en cartes (une petite largeur chacun) plutot qu'en
    /// lignes.
    pub osc_cards: bool,
    /// La recherche des parametres, et si elle a le clavier.
    pub search: cp_ui::TextField,
    pub search_focus: bool,
    /// Les parametres caches par leur nom sont montres.
    pub show_hidden: bool,
    /// Les effets replies (GUID).
    pub folded: std::collections::BTreeSet<String>,
    /// Ce que la souris survole.
    pub hover: Ctl,
    pub mouse: (f32, f32),
    drag: Option<Drag>,
    /// La main (bouton du milieu) : la zone, d'ou, son defilement d'alors.
    hand: Option<(usize, f32, f32)>,
    /// La derniere liste construite (le test de la souris la relit).
    items: Vec<Item>,
    size: (f32, f32),
    /// La source qu'on tire (dessinee par-dessus tout) et son point.
    pub carry: Option<(i32, f32, f32)>,
    pub zone_preview: Option<R>,
    /// Ce qu'une autre vue tire au-dessus de celle-ci (le glisser commun :
    /// des effets du navigateur) : son point dans la fenetre. La colonne et
    /// la place du lacher s'allument.
    pub ext_drop: Option<(f32, f32)>,
    /// La derniere image montrait une piste sans WorkStation
    /// ([`Data::blank`]).
    blank: bool,
    /// Un popover ouvert (menu, saisie d'un nom, confirmation, reglages) :
    /// il prend la souris et le clavier, il se dessine par-dessus.
    pub pop: Option<Pop>,
    /// (marque, rectangles) du popover a la derniere image, et s'il a
    /// change depuis (toute l'image se repeint).
    pop_drawn: Option<PopKey>,
    pop_changed: bool,
    /// La hauteur de contenu de chaque zone qui defile (pour borner).
    content_h: [f32; ZONES],
    /// Les actions en plus de celle que rend un evenement (les pas sautes
    /// d'une peinture, la fin d'un geste interrompu) : le module les vide.
    pending: Vec<Act>,
    /// L'image d'avant (pour ne repeindre que ce qui change).
    pub(crate) prev: Vec<Item>,
    pub(crate) prev_hover: Ctl,
    drawn_hover: Ctl,
    pub(crate) prev_overlay: bool,
    drawn_overlay: bool,
    pub(crate) prev_dock_hot: DockLit,
    drawn_dock_hot: DockLit,
    /// Le sillage du pad : ses dernieres positions, quoi qui le bouge
    /// (x, y, quand, debut d'un trait).
    pub(crate) trail: std::collections::VecDeque<(f64, f64, Instant, bool)>,
    /// Les sauts du pad (d'ou, ou, quand).
    pub(crate) jumps: Vec<Jump>,
    /// Le pad a l'image d'avant.
    last_pad: Option<(f64, f64)>,
    /// Montrer le sillage, et les sauts (reglages de la fenetre).
    pub pad_trail: bool,
    pub pad_jumps: bool,
    /// La voie du sequenceur ouverte en grand, par piste : (GUID du
    /// sequenceur, voie), la plus recente a la fin ([`SEQ_FOCUS_MAX`] au
    /// plus).
    pub seq_focus: Vec<(String, u8)>,
    /// L'aimant des voies ouvertes (par 5 % ; Shift : fin).
    pub seq_snap: bool,
    /// Le sequenceur de la piste montree (la cle de `seq_focus`).
    seq_key: String,
    /// Le pas survole d'une voie du sequenceur (la bulle le suit).
    hover_step: Option<u8>,
    /// La molette sur un pas : ce qui reste d'un cran, ou, et le dernier
    /// cran (la valeur lue, celle ecrite : deux crans dans la meme image
    /// s'ajoutent, la voie n'est relue qu'a la suivante).
    wheel_acc: f32,
    /// La molette sur la piste : ce qui reste d'un cran.
    track_acc: f32,
    wheel_at: Option<(u8, u8)>,
    wheel_last: Option<(f64, f64)>,
    /// Une voie vient de s'ouvrir : le panneau defile jusqu'a elle.
    reveal: bool,
    /// La prochaine image est repeinte en entier (taille, theme).
    full: bool,
    pub(crate) full_now: bool,
    /// PATCH : la WorkStation en graphe (son etat propre).
    pub patch: patch::Patch,
    /// Le grand editeur d'une forme, par-dessus (PANELS ou PATCH).
    pub big: big::Big,
    /// Le popover d'un bouton module (la maquette ModPopup), ouvert.
    pub(crate) modpop: Option<modpop::ModPop>,
    /// Le bouton module survole et depuis quand (il s'ouvre en popover au
    /// bout de [`modpop::DWELL`]).
    pub(crate) dwell: Option<(Ctl, Instant)>,
    /// Le popover avant le dernier clic, et ou (un double-clic le rend tel
    /// qu'il etait : le premier clic ne l'a pas change pour de bon).
    pub(crate) pop_undo: Option<(Ctl, Option<modpop::ModPop>)>,
    /// Le bouton module sous la pastille portee : ses puces sont posees.
    pub(crate) tray: Option<Ctl>,
    /// Ce que dit la pastille portee (aucun : le nom de sa source).
    pub(crate) carry_hint: String,
    /// Le puits de la bande AMP (ses gestes, son dessin).
    pub amp: amp::AmpView,
    /// ROLL partout : le menu d'un bouton, le popover des reglages.
    pub(crate) roll: rollui::RollUi,
    /// La ligne CHORDS du sequenceur.
    pub chord: chordui::ChordUi,
    pub pats: seqpats::Pats,
    /// Le panneau CHORDS.
    pub play: chordpad::PadUi,
    /// Les devices maison du panneau Effects (le choisi, la poignee tiree,
    /// leurs affichages).
    pub dev: device::Devs,
    /// Un effet maison seul dans sa fenetre ([`View::solo`]).
    pub(crate) solo: bool,
}

/// Les pistes dont la vue retient la voie ouverte.
pub const SEQ_FOCUS_MAX: usize = 64;

impl Default for View {
    fn default() -> View {
        View::new()
    }
}

impl View {
    /// La vue d'UN effet maison dans sa fenetre (`device::solo`) : son
    /// affichage, ses boutons, rien de la WorkStation autour.
    pub fn solo() -> View {
        View {
            solo: true,
            ..View::new()
        }
    }

    pub fn new() -> View {
        View {
            dock: DockTabs::new("FX Constellation"),
            scale: 1.0,
            dirty: true,
            tab: 0,
            rack_tab: 0,
            rack_fold: false,
            map: false,
            sel_slot: 0,
            scroll: [0.0; ZONES],
            layout: cp_ui::layout::Layout::workstation_for(1),
            layouts: [0, 1, 2].map(cp_ui::layout::Layout::workstation_for),
            layout_class: 1,
            drop_preview: None,
            show_values: true,
            kb_open: false,
            src_open: 0,
            osc_cards: false,
            search: cp_ui::TextField::default(),
            search_focus: false,
            show_hidden: false,
            folded: Default::default(),
            hover: Ctl::None,
            mouse: (-1.0, -1.0),
            drag: None,
            hand: None,
            items: Vec::new(),
            size: (0.0, 0.0),
            carry: None,
            zone_preview: None,
            ext_drop: None,
            blank: false,
            pop: None,
            pop_drawn: None,
            pop_changed: false,
            content_h: [0.0; ZONES],
            pending: Vec::new(),
            prev: Vec::new(),
            prev_hover: Ctl::None,
            drawn_hover: Ctl::None,
            prev_overlay: false,
            drawn_overlay: false,
            prev_dock_hot: DockLit::default(),
            drawn_dock_hot: DockLit::default(),
            full: true,
            full_now: true,
            trail: Default::default(),
            jumps: Vec::new(),
            last_pad: None,
            pad_trail: true,
            pad_jumps: true,
            seq_focus: Vec::new(),
            seq_snap: true,
            seq_key: String::new(),
            hover_step: None,
            wheel_acc: 0.0,
            track_acc: 0.0,
            wheel_at: None,
            wheel_last: None,
            reveal: false,
            patch: patch::Patch::default(),
            big: big::Big::default(),
            modpop: None,
            dwell: None,
            pop_undo: None,
            tray: None,
            carry_hint: String::new(),
            amp: amp::AmpView::default(),
            roll: rollui::RollUi::default(),
            chord: chordui::ChordUi::default(),
            pats: seqpats::Pats::default(),
            play: chordpad::PadUi::default(),
            dev: device::Devs::default(),
            solo: false,
        }
    }

    /// La voie du sequenceur ouverte en grand sur la piste montree.
    pub fn focused_lane(&self) -> Option<u8> {
        self.seq_focus
            .iter()
            .find(|(k, _)| *k == self.seq_key)
            .map(|(_, l)| *l)
    }

    /// Ouvre la voie `l` en grand (une seule a la fois), ou la replie si
    /// elle l'etait. Chaque piste garde la sienne.
    pub fn toggle_focus(&mut self, l: u8) {
        let was = self.focused_lane();
        let key = self.seq_key.clone();
        self.seq_focus.retain(|(k, _)| *k != key);
        if was != Some(l) {
            self.reveal = true;
            self.seq_focus.push((key, l));
            if self.seq_focus.len() > SEQ_FOCUS_MAX {
                self.seq_focus.remove(0);
            }
        }
        self.mark();
    }

    /// La prochaine image se repeint en entier (la taille, le theme ont
    /// change).
    pub fn mark_full(&mut self) {
        self.full = true;
        self.dirty = true;
    }

    /// Les actions en attente (a jouer apres celle de l'evenement).
    pub fn take_pending(&mut self) -> Vec<Act> {
        std::mem::take(&mut self.pending)
    }

    /// Le geste en cours s'arrete sans relachement (la fenetre a perdu la
    /// souris) : il se termine comme un relachement, rien ne reste coince
    /// (une note tenue, HOLD, le pad).
    pub fn cancel(&mut self) {
        let Some(d) = self.drag.take() else {
            return;
        };
        self.zone_preview = None;
        self.carry = None;
        let a = match d {
            Drag::Knob {
                ctl, moved: true, ..
            } => Some(Act::End(ctl)),
            Drag::Fader { ctl, .. } | Drag::Paint { ctl, .. } => Some(Act::End(ctl)),
            Drag::Range { .. } => Some(Act::End(Ctl::GRange)),
            Drag::Pad { .. } => Some(Act::PadRelease),
            Drag::Key(n) => Some(Act::Note(n, false)),
            Drag::LSeam { .. } => Some(Act::Changed),
            Drag::PatchDepth {
                ctl, moved: true, ..
            } => Some(Act::End(ctl)),
            Drag::Shape(_) => self.big_end(),
            Drag::Amount { ctl, .. } => Some(Act::End(ctl)),
            Drag::ModRange {
                key, moved: true, ..
            } => Some(Act::End(Ctl::ModRange(key))),
            Drag::Amp(g) => self.amp_end(g),
            Drag::Play(g) => self.play_cancel(g),
            _ => None,
        };
        self.amp.hold_v = None;
        self.patch.link = None;
        self.tray = None;
        self.big_back();
        self.pending.extend(a);
        self.mark();
    }

    /// INIT : tout ce qui est ouvert se ferme (un popover, la fenetre d'un
    /// bouton module, le menu et les reglages de ROLL, le grand editeur, le
    /// puits de l'ampli, ce qu'on tire, le choix de PATCH), plus rien n'est
    /// choisi (le modulateur, le device ; la couche de la Source revient a
    /// A : B et C s'eteignent), le mode Map s'eteint. Aucun geste ne se
    /// termine (rien n'est rejoue) ; les preferences de la vue
    /// (dispositions, outils du grand editeur) restent.
    pub fn shut(&mut self) {
        self.drag = None;
        self.hand = None;
        self.pop = None;
        self.modpop = None;
        self.dwell = None;
        self.pop_undo = None;
        self.tray = None;
        self.roll.menu = None;
        self.roll.settings = false;
        self.chord_close();
        self.pats_close();
        self.carry = None;
        self.carry_hint.clear();
        self.zone_preview = None;
        self.drop_preview = None;
        self.map = false;
        self.sel_slot = 0;
        self.dev.sel = None;
        self.dev.grip = None;
        self.patch.sel = None;
        self.patch.pick = None;
        self.patch.link = None;
        self.patch.want = None;
        self.amp_forget();
        self.close_big();
        self.mark_full();
    }

    pub fn mark(&mut self) {
        self.dirty = true;
    }

    pub fn take_dirty(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }

    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// Le curseur de defilement de cette zone est tire.
    pub(crate) fn scrolling(&self, z: u8) -> bool {
        matches!(self.drag, Some(Drag::Scroll { z: k, .. }) if k == z)
    }

    /// La geometrie du popover (les vraies largeurs de texte), apres
    /// [`View::layout`] et avant le dessin.
    pub fn layout_pop(&mut self, th: &Theme, text: &mut TextCache) {
        let (w, h) = self.size;
        let key = self.pop.as_mut().map(|p| {
            p.layout(th, text, w, h);
            let rs = p.rects().iter().map(|r| (r.x, r.y, r.w, r.h)).collect();
            (p.stamp(), rs)
        });
        self.pop_changed = key != self.pop_drawn;
        self.pop_drawn = key;
    }

    /// Ouvre un popover (il remplace celui qui l'etait) ; le geste en cours
    /// s'arrete.
    pub fn open_pop(&mut self, p: Pop) {
        self.drag = None;
        self.carry = None;
        self.modpop = None;
        self.roll.menu = None;
        self.zone_preview = None;
        self.pop = Some(p);
        self.mark();
    }

    /// Un evenement pour le popover ouvert : ce qu'il rend devient une
    /// [`Act::Pop`] ; ferme, il se retire.
    fn pop_event(&mut self, ev: &Ev) -> Option<Act> {
        let p = self.pop.as_mut()?;
        let before = p.stamp();
        let out = p.event(ev);
        let ctx = p.ctx;
        if p.stamp() != before {
            self.mark();
        }
        let o = out?;
        if o.closes() {
            self.pop = None;
        }
        self.mark();
        // Le choix d'un parametre de PATCH : la vue s'en charge.
        if ctx == patch::POP_PATCH {
            return self.patch_pop_out(o);
        }
        // GRID X, SNAP Y du grand editeur : la vue aussi.
        if ctx == big::POP_GRID || ctx == big::POP_SNAP {
            return self.big_pop_out(ctx, o);
        }
        Some(Act::Pop(ctx, o))
    }

    /// Colle un texte dans la recherche (une ligne).
    pub fn paste(&mut self, s: &str) {
        if let Some(p) = self.pop.as_mut() {
            if p.wants_text() {
                p.paste(s);
                self.mark();
            }
            return;
        }
        let one = s.lines().next().unwrap_or("");
        if self.chord_text(one) {
            return;
        }
        if self.patch.on && self.patch.find_focus {
            self.patch.find.insert(one);
            self.mark();
            return;
        }
        if self.search.insert(one) == cp_ui::textfield::Edit::Changed {
            self.scroll[0] = 0.0;
        }
        self.mark();
    }

    /// La place d'un depot venu d'une autre vue, au point (x, y) : l'effet
    /// avant lequel il va (aucun : a la fin).
    pub fn drop_place(&self, x: f32, y: f32) -> Option<String> {
        drop_place(&self.items, x, y)
    }

    /// Une pastille de source est tiree (le module garde les images).
    pub fn carrying(&self) -> bool {
        self.carry.is_some()
    }

    /// Les patterns portes (0..15) et ce que leur clip en prend, une fois le
    /// seuil passe : le module les promene vers les autres vues (`carry`).
    pub fn pattern_carry(&self) -> Option<(&[u8], Take)> {
        match &self.drag {
            Some(Drag::Pattern {
                ks,
                take,
                moved: true,
                ..
            }) => Some((ks, *take)),
            _ => None,
        }
    }

    /// Un appui sur ce qui se porte en clip.
    fn pattern_down(&mut self, ks: Vec<u8>, play: Option<u8>, take: Take, x: f32, y: f32) {
        self.drag = Some(Drag::Pattern {
            ks,
            play,
            take,
            x0: x,
            y0: y,
            moved: false,
        });
    }

    /// Le sillage et les sauts du pad, quoi qui le bouge (la souris, la
    /// marche, une figure, une source, une position au hasard) : ils
    /// s'effacent seuls ([`TRAIL_LIFE`], [`JUMP_LIFE`]).
    fn pad_fx(&mut self, d: &Data) {
        let now = Instant::now();
        let p = (d.t.pad.x, d.t.pad.y);
        let by_hand = matches!(self.drag, Some(Drag::Pad { .. }));
        if let Some(q) = self.last_pad {
            let dist = ((p.0 - q.0).powi(2) + (p.1 - q.1).powi(2)).sqrt();
            if dist > JUMP_MIN && !by_hand {
                // Un saut : son effet ; le sillage repart d'ici.
                if self.pad_jumps {
                    self.jumps.push((q, p, now));
                }
                if self.pad_trail {
                    self.trail.push_back((p.0, p.1, now, true));
                }
            } else if dist > 0.003 && self.pad_trail {
                if self.trail.is_empty() {
                    self.trail.push_back((q.0, q.1, now, true));
                }
                self.trail.push_back((p.0, p.1, now, false));
            }
        }
        self.last_pad = Some(p);
        self.trail.retain(|t| now.duration_since(t.2) < TRAIL_LIFE);
        while self.trail.len() > 160 {
            self.trail.pop_front();
        }
        self.jumps.retain(|j| now.duration_since(j.2) < JUMP_LIFE);
        if !self.pad_trail {
            self.trail.clear();
        }
        if !self.pad_jumps {
            self.jumps.clear();
        }
    }

    /// Un sillage ou un saut s'efface encore : les images doivent tourner.
    pub fn pad_fx_alive(&self) -> bool {
        !self.trail.is_empty() || !self.jumps.is_empty()
    }

    /// Ce bouton peut-il recevoir la source choisie (le mode Map) ?
    pub(crate) fn linkable(&self, c: &Ctl) -> bool {
        match c {
            Ctl::Knob(_) | Ctl::Macro(_) => true,
            Ctl::Js(panels::SEQ, p) => seq_modulable(*p),
            Ctl::Js(panels::SRC, p) => cp_source::is_modulable(*p),
            Ctl::Js(..) => false,
            Ctl::ShapeKnob(_) => !self_source(c, self.sel_slot, self.sel_slot),
            _ => false,
        }
    }

    /// Le geste en cours touche-t-il ce controle ?
    pub fn gesture_on(&self, c: &Ctl) -> bool {
        match &self.drag {
            Some(Drag::Knob { ctl, .. })
            | Some(Drag::Fader { ctl, .. })
            | Some(Drag::Paint { ctl, .. }) => ctl == c,
            Some(Drag::Osc(d)) => self.osc_turns(d, c),
            Some(Drag::Pad { .. }) => *c == Ctl::Pad,
            _ => false,
        }
    }

    /// Construit les elements de l'image (et les garde pour la souris).
    pub fn layout(&mut self, d: &Data, th: &Theme, w: f32, h: f32) {
        if (th.scale - self.scale).abs() > 1e-3 || (w, h) != self.size {
            self.full = true;
        }
        self.scale = th.scale;
        self.size = (w, h);
        self.seq_key = d.guids.seq.clone().unwrap_or_default();
        // La classe de taille change : chacune garde sa disposition.
        let class = cp_ui::layout::ws_class(w / th.scale.max(0.1));
        if class != self.layout_class {
            self.layouts[self.layout_class.min(2)] = self.layout.clone();
            self.layout = self.layouts[class].clone();
            self.layout_class = class;
            self.full = true;
        }
        // Une piste sans WorkStation : rien de l'autre piste ne reste ouvert
        // par-dessus, ni le clavier pris.
        let blank = d.blank.is_some();
        if blank != self.blank {
            self.blank = blank;
            self.full = true;
            if blank {
                self.close_big();
                self.close_mod_pop();
                self.roll_close();
                self.chord_close();
                self.pats_close();
                self.patch.find_focus = false;
            }
        }
        self.pad_fx(d);
        if self.patch.on && d.track.is_some() && !blank {
            self.patch_prepare(d, th, w, h);
        }
        self.big_prepare(d, th, w, h);
        self.modpop_prepare(d);
        self.roll_prepare(d);
        self.chord_prepare(d);
        self.pats_prepare(d);
        self.play_prepare(d);
        let (items, content) = build::build(self, d, th, w, h);
        self.prev = std::mem::replace(&mut self.items, items);
        self.content_h = content;
        // Seules les zones montrees se bornent : celles de l'autre vue
        // gardent leur defilement (PANELS et PATCH ne se volent rien).
        for z in 0..ZONES {
            let shown = self.items.iter().any(|i| i.look == Look::Clip(z as u8));
            if z != patch::FIELD as usize && shown {
                self.clamp_scroll(z);
            }
        }
        // Une voie qu'on vient d'ouvrir se montre entiere : le sequenceur
        // defile jusqu'a elle.
        if std::mem::take(&mut self.reveal) && self.reveal_lane() {
            let (items, content) = build::build(self, d, th, w, h);
            self.items = items;
            self.content_h = content;
            self.clamp_scroll(4);
        }
        self.prev_hover = std::mem::replace(&mut self.drawn_hover, self.hover.clone());
        // Une recherche qui n'a plus de champ (la fenetre trop etroite) rend
        // le clavier.
        if self.search_focus && !self.items.iter().any(|i| i.ctl == Ctl::Search) {
            self.search_focus = false;
        }
        // Le popover d'un bouton module : ferme si l'image ne l'a pas pose.
        self.modpop_after(d, th);
        self.roll_after();
        self.chord_after();
        self.pats_after();
        let ov = self.overlay();
        self.prev_overlay = std::mem::replace(&mut self.drawn_overlay, ov);
        self.prev_dock_hot = std::mem::replace(&mut self.drawn_dock_hot, self.dock.lit());
        self.full_now = std::mem::take(&mut self.full);
    }

    pub fn items(&self) -> &[Item] {
        &self.items
    }

    /// Fait defiler le sequenceur pour montrer sa voie ouverte entiere ;
    /// vrai s'il a bouge.
    fn reveal_lane(&mut self) -> bool {
        let lane = self
            .focused_lane()
            .and_then(|l| self.rect_of(&Ctl::SeqLane(l)));
        let zone = self
            .items
            .iter()
            .find(|i| i.look == Look::Clip(4))
            .map(|i| i.r);
        let (Some(lr), Some(z)) = (lane, zone) else {
            return false;
        };
        let m = 4.0 * self.scale;
        let mut dy = 0.0;
        if lr.bottom() + m > z.bottom() {
            dy = lr.bottom() + m - z.bottom();
        }
        if lr.y - dy - m < z.y {
            dy = lr.y - m - z.y;
        }
        let before = self.scroll[4];
        self.scroll[4] += dy;
        self.clamp_scroll(4);
        (self.scroll[4] - before).abs() >= 1.0
    }

    fn clamp_scroll(&mut self, z: usize) {
        let view_h = self.zone_h(z);
        let max = (self.content_h[z] - view_h).max(0.0);
        self.scroll[z] = self.scroll[z].clamp(0.0, max);
    }

    fn zone_h(&self, z: usize) -> f32 {
        self.items
            .iter()
            .find(|i| matches!(i.look, Look::Clip(k) if k as usize == z))
            .map_or(0.0, |i| i.r.h)
    }

    /// Le controle sous le point (le dernier pose gagne).
    pub fn hit(&self, x: f32, y: f32) -> Ctl {
        if self
            .dock
            .at(self.size.0, self.size.1, self.scale, x, y)
            .is_some()
        {
            return Ctl::DockHandle;
        }
        self.item_at(x, y).map_or(Ctl::None, |i| i.ctl.clone())
    }

    /// Le curseur d'une couture : celle qu'on tire (la souris a pu la
    /// quitter, un panneau est a son minimum), sinon celle sous la souris
    /// (`over` : [`View::hit`]).
    pub fn seam_pointer(&self, over: &Ctl) -> Option<cp_ui::Pointer> {
        let row = match &self.drag {
            Some(Drag::LSeam { seam, .. }) => seam.dir == cp_ui::layout::Dir::Row,
            Some(_) => return None,
            None => match self.look_of(over)? {
                Look::Seam { row, .. } => *row,
                _ => return None,
            },
        };
        Some(if row {
            cp_ui::Pointer::ResizeWE
        } else {
            cp_ui::Pointer::ResizeNS
        })
    }

    /// Cette couture est tiree, ou sous la souris (hors de tout geste).
    pub(crate) fn seam_lit(&self, i: u8, s: &cp_ui::layout::Seam) -> bool {
        match &self.drag {
            Some(Drag::LSeam { seam, .. }) => seam.path == s.path && seam.i == s.i,
            Some(_) => false,
            None => self.hover == Ctl::LSeam(i),
        }
    }

    /// Le curseur sur les onglets (la fleche sur une croix).
    pub fn tab_pointer(&self, x: f32, y: f32) -> cp_ui::Pointer {
        self.dock
            .pointer(self.size.0, self.size.1, self.scale, x, y)
    }

    fn item_at(&self, x: f32, y: f32) -> Option<&Item> {
        // Une zone qui defile coupe ce qui depasse : un element hors de sa
        // zone visible ne se touche pas.
        let clips: Vec<(u8, R)> = self
            .items
            .iter()
            .filter_map(|i| match i.look {
                Look::Clip(z) => Some((z, i.r)),
                _ => None,
            })
            .collect();
        self.items.iter().rev().find(|i| {
            i.ctl != Ctl::None
                && i.r.has(x, y)
                && i.clip
                    .is_none_or(|z| clips.iter().any(|(k, r)| *k == z && r.has(x, y)))
                && patch_draw::touches(i, x, y, self.scale)
        })
    }

    /// La zone qui defile sous le point.
    fn scroll_zone_at(&self, x: f32, y: f32) -> Option<u8> {
        self.items.iter().rev().find_map(|i| match i.look {
            Look::Clip(z) if i.r.has(x, y) => Some(z),
            _ => None,
        })
    }

    /// Le texte d'aide d'un controle (les infobulles).
    pub fn label(&self, c: &Ctl) -> String {
        // Le bouton dont la fenetre est ouverte : elle dit tout.
        if self.modpop.as_ref().is_some_and(|m| &m.ctl == c) {
            return String::new();
        }
        self.items
            .iter()
            .rev()
            .find(|i| &i.ctl == c)
            .map(|i| i.tip.clone())
            .unwrap_or_default()
    }

    pub fn key_use(&self, vk_code: u32, m: Mods) -> KeyUse {
        if let Some(p) = &self.pop {
            return match p.key_route(vk_code, m) {
                cp_ui::pop::KeyRoute::Eat => KeyUse::Eat,
                cp_ui::pop::KeyRoute::Text => KeyUse::Text,
                cp_ui::pop::KeyRoute::Pass => KeyUse::NotMine,
            };
        }
        if self.track_key(vk_code, m).is_some() {
            return KeyUse::Eat;
        }
        // Le grand editeur : Echap le ferme ; le reste va a REAPER (rien ne
        // touche a ce qui est dessous : PATCH et ses touches).
        if self.big.is_open() {
            return if vk_code == vk::ESCAPE {
                KeyUse::Eat
            } else {
                KeyUse::NotMine
            };
        }
        let typing = self.typing();
        // Un accord ne prend pas d'espace : elle reste au transport.
        if self.chord.typing && vk_code == vk::SPACE {
            return KeyUse::NotMine;
        }
        if vk_code == vk::ESCAPE && self.chord.open.is_some() {
            return KeyUse::Eat;
        }
        // Echap ferme le popover d'un bouton module, le menu d'un bouton, les
        // reglages de ROLL.
        if !typing
            && vk_code == vk::ESCAPE
            && (self.modpop.is_some() || self.roll.menu.is_some() || self.roll.settings)
        {
            return KeyUse::Eat;
        }
        if !typing && self.patch.on && self.patch_wants_key(vk_code) && !m.ctrl && !m.alt {
            return KeyUse::Eat;
        }
        if typing {
            return match vk_code {
                vk::ESCAPE | vk::RETURN | vk::TAB => KeyUse::Eat,
                // AltGr (Ctrl + Alt) : un caractere (@, #, [, ]...).
                _ if m.ctrl && m.alt && !m.win => KeyUse::Text,
                // Les raccourcis d'un champ : a nous, jamais a REAPER (Ctrl+Z
                // n'annule pas le projet pendant qu'on tape).
                _ if m.ctrl
                    && !m.alt
                    && !m.win
                    && matches!(
                        vk_code,
                        vk::LEFT
                            | vk::RIGHT
                            | vk::HOME
                            | vk::END
                            | vk::BACK
                            | vk::DELETE
                            | 0x41
                            | 0x43
                            | 0x56
                            | 0x58
                            | 0x5A
                    ) =>
                {
                    KeyUse::Eat
                }
                _ if m.ctrl || m.alt || m.win => KeyUse::NotMine,
                vk::LEFT | vk::RIGHT | vk::HOME | vk::END | vk::BACK | vk::DELETE => KeyUse::Eat,
                _ => KeyUse::Text,
            };
        }
        if vk_code == vk::ESCAPE && (self.map || self.carry.is_some()) {
            KeyUse::Eat
        } else {
            KeyUse::NotMine
        }
    }

    /// Un champ de la vue a le clavier.
    pub fn typing(&self) -> bool {
        self.search_focus || self.chord.typing || (self.patch.on && self.patch.find_focus)
    }

    /// Un caractere tape : la recherche, si elle a le clavier.
    pub fn char(&mut self, c: char) -> Option<Act> {
        if self.pop.is_some() {
            return self.pop_event(&Ev::Char(c));
        }
        if self.patch.on && self.patch.find_focus && !c.is_control() {
            self.patch.find.char(c);
            self.mark();
            return Some(Act::Changed);
        }
        if !c.is_control() && self.chord_text(c.encode_utf8(&mut [0; 4])) {
            return Some(Act::Changed);
        }
        if !self.search_focus || c.is_control() {
            return None;
        }
        if self.search.char(c) == cp_ui::textfield::Edit::Changed {
            self.scroll[0] = 0.0;
        }
        self.mark();
        Some(Act::Changed)
    }

    /// Echap : la recherche, la pastille tiree, puis le mode Map.
    pub fn key(&mut self, vk_code: u32, m: Mods) -> Option<Act> {
        if let Some(p) = &self.pop {
            if p.wants_text() && m.ctrl && !m.alt {
                match vk_code {
                    0x43 => {
                        let s = p.selected_text();
                        return (!s.is_empty()).then_some(Act::Clip(s));
                    }
                    0x56 => return Some(Act::Paste),
                    _ => {}
                }
            }
            return self.pop_event(&Ev::Key {
                vk: vk_code,
                mods: m,
                text: None,
            });
        }
        // Changer de piste : aussi depuis une piste sans WorkStation.
        if let Some(by) = self.track_key(vk_code, m) {
            return Some(Act::TrackStep { by, wrap: true });
        }
        if self.blank {
            return None;
        }
        if self.big.is_open() {
            if vk_code != vk::ESCAPE {
                return None;
            }
            self.close_big();
            return Some(Act::Changed);
        }
        if let Some(a) = self.chord_key(vk_code, m) {
            return a;
        }
        if self.pats_key(vk_code) {
            return Some(Act::Changed);
        }
        let typing = self.typing();
        if !typing && vk_code == vk::ESCAPE && self.modpop.is_some() {
            self.close_mod_pop();
            return Some(Act::Changed);
        }
        if !typing && vk_code == vk::ESCAPE && self.roll_close() {
            return Some(Act::Changed);
        }
        if self.patch.on && self.patch.find_focus {
            let f = &mut self.patch.find;
            match vk_code {
                vk::ESCAPE => {
                    if f.text.is_empty() {
                        self.patch.find_focus = false;
                    }
                    f.clear();
                }
                vk::RETURN | vk::TAB => self.patch.find_focus = false,
                0x43 if m.ctrl => {
                    let s = f.selected().to_string();
                    return (!s.is_empty()).then_some(Act::Clip(s));
                }
                0x56 if m.ctrl => return Some(Act::Paste),
                0x5A if m.ctrl => return None,
                k => {
                    f.key(k, m);
                }
            }
            self.mark();
            return Some(Act::Changed);
        }
        if self.patch.on && !self.search_focus {
            if let Some(a) = self.patch_key(vk_code) {
                return Some(a);
            }
        }
        if self.search_focus {
            match vk_code {
                vk::ESCAPE => {
                    if self.search.text.is_empty() {
                        self.search_focus = false;
                    }
                    self.search.clear();
                }
                vk::RETURN | vk::TAB => self.search_focus = false,
                0x43 if m.ctrl => {
                    let s = self.search.selected().to_string();
                    return (!s.is_empty()).then_some(Act::Clip(s));
                }
                0x58 if m.ctrl => {
                    let s = self.search.selected().to_string();
                    if s.is_empty() {
                        return None;
                    }
                    self.search.insert("");
                    self.scroll[0] = 0.0;
                    self.mark();
                    return Some(Act::Clip(s));
                }
                0x56 if m.ctrl => return Some(Act::Paste),
                0x5A if m.ctrl => return None,
                k => {
                    if self.search.key(k, m) == cp_ui::textfield::Edit::Changed {
                        self.scroll[0] = 0.0;
                    }
                }
            }
            self.mark();
            return Some(Act::Changed);
        }
        if vk_code != vk::ESCAPE {
            return None;
        }
        if self.carry.take().is_some() {
            self.drag = None;
            self.tray = None;
            self.big_back();
        } else if self.map {
            self.map = false;
        } else {
            return None;
        }
        self.mark();
        Some(Act::Changed)
    }

    /// Alt + fleche gauche ou droite : la piste precedente, la suivante (pas
    /// pendant qu'on tape).
    fn track_key(&self, vk_code: u32, m: Mods) -> Option<i32> {
        if self.solo || self.typing() || !m.alt || m.ctrl || m.shift || m.win {
            return None;
        }
        match vk_code {
            vk::LEFT => Some(-1),
            vk::RIGHT => Some(1),
            _ => None,
        }
    }

    fn look_of(&self, c: &Ctl) -> Option<&Look> {
        self.items
            .iter()
            .rev()
            .find(|i| &i.ctl == c)
            .map(|i| &i.look)
    }

    /// Un evenement de la souris ou du clavier.
    pub fn event(&mut self, ev: &Ev) -> Option<Act> {
        if self.pop.is_some() {
            match *ev {
                // Le presse-papiers d'une saisie passe par `key`.
                Ev::Key { vk, mods, .. } => return self.key(vk, mods),
                Ev::Move { x, y, .. } => self.mouse = (x, y),
                // Le premier clic d'un double-clic sur le nom de la piste a
                // ouvert la liste : le second la referme et renomme.
                Ev::Down {
                    x,
                    y,
                    b: Button::Left,
                    dbl: true,
                    ..
                } if self.pop.as_ref().is_some_and(Pop::is_tracks)
                    && self.hit(x, y) == Ctl::TrackField =>
                {
                    self.pop = None;
                    self.mark();
                    return Some(Act::TrackName);
                }
                _ => {}
            }
            return self.pop_event(ev);
        }
        let (w, h) = self.size;
        // Une fermeture armee sur les onglets : son lacher leur revient (la
        // vue se ferme s'il tombe sur la meme cible).
        if let Ev::Up { x, y, b, .. } = *ev {
            if self.dock.armed_by(b) {
                self.mark();
                return self
                    .dock
                    .release(b, w, h, self.scale, x, y)
                    .map(Act::DockClose);
            }
        }
        // Le bouton du milieu : la main fait defiler la zone sous elle.
        match *ev {
            Ev::Down {
                x,
                y,
                b: Button::Middle,
                ..
            } => {
                // Sur un onglet : sa fermeture, au lacher (la main ne part
                // pas d'un onglet).
                if self
                    .dock
                    .down(Button::Middle, w, h, self.scale, x, y)
                    .is_some()
                {
                    self.mark();
                    return None;
                }
                // Le grand editeur ouvert : rien ne defile dessous.
                if self.big.is_open() {
                    return None;
                }
                if self.patch.on && self.patch_hand(x, y, Button::Middle) {
                    return None;
                }
                self.hand = self
                    .scroll_zone_at(x, y)
                    .map(|z| (z as usize, y, self.scroll[z as usize]));
                return None;
            }
            Ev::Up {
                b: Button::Middle, ..
            } => {
                self.hand = None;
                if matches!(self.drag, Some(Drag::PatchPan { .. })) {
                    self.drag = None;
                }
                return None;
            }
            Ev::Move { y, .. } if self.hand.is_some() => {
                if let Some((z, y0, s0)) = self.hand {
                    self.scroll[z] = s0 - (y - y0);
                    self.clamp_scroll(z);
                    self.mark();
                }
                return None;
            }
            _ => {}
        }
        match *ev {
            Ev::Move { x, y, mods } => {
                self.mouse = (x, y);
                if self.dock.track(w, h, self.scale, x, y) {
                    self.mark();
                }
                if self.drag.is_some() {
                    return self.drag_move(x, y, mods);
                }
                let c = self.hit(x, y);
                // Le pas survole d'une voie : la bulle et le pas eclaire le
                // suivent.
                let step = self.lane_step_at(&c, x);
                if c != self.hover || step != self.hover_step {
                    let moved_on = c != self.hover;
                    self.hover = c;
                    self.hover_step = step;
                    // Un bouton module : son arret ouvre sa fenetre.
                    if moved_on {
                        self.modpop_hover();
                    }
                    self.mark();
                }
                // Le dessin du grand editeur : le point, le losange, la case
                // du pinceau sous la souris.
                if self.big.is_open() {
                    self.big_hover(x, y, mods);
                }
                // Le puits de l'ampli : le point ou le losange vise.
                if self.hover == Ctl::AmpWell || self.amp.hot.is_some() {
                    self.amp_hover(x, y);
                }
                None
            }
            Ev::Leave => {
                if self.dock.leave() {
                    self.mark();
                }
                self.mouse = (-1.0, -1.0);
                self.dwell = None;
                if self.drag.is_none() && self.hover != Ctl::None {
                    self.hover = Ctl::None;
                    self.mark();
                }
                // Le dessin du grand editeur : plus rien de vise.
                if self.drag.is_none() && self.big.is_open() {
                    self.big_hover(-1.0, -1.0, Mods::default());
                }
                if self.drag.is_none() && self.amp.hot.is_some() {
                    self.amp_hover(-1.0, -1.0);
                }
                None
            }
            Ev::Down { x, y, b, dbl, mods } => {
                self.mouse = (x, y);
                self.down(x, y, b, dbl, mods)
            }
            Ev::Up { x, y, b, mods } => self.up(x, y, b, mods),
            Ev::Wheel { x, y, dx, dy, mods } => self.wheel(x, y, dx, dy, mods),
            Ev::Key { vk, mods, .. } => self.key(vk, mods),
            Ev::Char(c) => self.char(c),
        }
    }

    fn down(&mut self, x: f32, y: f32, b: Button, dbl: bool, mods: Mods) -> Option<Act> {
        let (w, h) = self.size;
        if self.drag.is_some() && self.carry.is_none() {
            if b != Button::Left {
                return None;
            }
            self.cancel();
        }
        let c = self.hit(x, y);
        // Un effet seul : le clic droit ouvre son menu, partout.
        if self.solo && b == Button::Right {
            let c = match c {
                Ctl::FxSet(k, _) => Ctl::Knob(k),
                c => c,
            };
            return Some(Act::Menu(c, x, y));
        }
        // La fenetre d'un accord, ouverte : elle garde l'appui ou se ferme.
        if let Some(a) = self.chord_veil(&c, b) {
            return a;
        }
        if let Some(a) = self.pats_veil(&c, b) {
            return a;
        }
        // ROLL partout : ses popovers prennent l'appui ; un clic droit sur un
        // bouton ouvre son menu.
        if let Some(a) = self.axis_press(&c, x, y, b, dbl, mods) {
            return a;
        }
        if let Some(a) = self.roll_down(&c, x, y, b, dbl) {
            return a;
        }
        // Le popover d'un bouton module : un appui dedans l'epingle, ailleurs
        // le ferme (l'appui continue son chemin).
        self.modpop_press(&c, x, y, dbl);
        if self.search_focus && c != Ctl::Search {
            self.search_focus = false;
            self.mark();
        }
        if self.patch.find_focus && c != Ctl::PalFind {
            self.patch.find_focus = false;
            self.mark();
        }
        if let Some(a) = self.chord_press(&c, (x, y), b, mods) {
            return a;
        }
        if let Some(a) = self.play_press(&c, x, y, b, mods) {
            return a;
        }
        // Le grand editeur : son dessin, son voile ; une tuile de forme
        // double-cliquee l'ouvre.
        if let Some(a) = self.big_press(x, y, b, dbl, mods, &c) {
            return a;
        }
        // Le puits de l'ampli : ses gestes (il n'a pas de menu).
        if c == Ctl::AmpWell {
            return match b {
                Button::Left => self.amp_down(x, y, dbl, mods),
                _ => None,
            };
        }
        if c == Ctl::DockHandle {
            if b == Button::Right {
                return Some(Act::ViewMenu(x, y));
            }
            match self.dock.down(b, w, h, self.scale, x, y) {
                Some(Press::Switch(i)) => return Some(Act::DockSwitch(i)),
                // Armee : la vue se ferme au lacher sur la croix.
                Some(Press::Close(_)) => {
                    self.mark();
                    return None;
                }
                _ => {}
            }
            self.drag = Some(Drag::Handle { x0: x, y0: y });
            return None;
        }
        // Une pastille qu'on porte (clic, deplacement, clic) se pose ici.
        if let Some((slot, _, _)) = self.carry {
            if b == Button::Left {
                self.drag = None;
                return self.drop_carried(slot, c);
            }
        }
        if b == Button::Right && self.patch.on {
            if let Some(m) = self.patch_menu_ctl(&c) {
                return m.map(|m| Act::Menu(m, x, y));
            }
        }
        if b == Button::Left && self.patch.on {
            if c == Ctl::PalFind {
                self.patch.find_focus = true;
                if dbl {
                    self.patch.find.select_all();
                }
                self.mark();
                return Some(Act::Changed);
            }
            if let Some(a) = self.patch_down(x, y, dbl, mods, &c) {
                return a;
            }
        }
        if b == Button::Right {
            return match c {
                Ctl::Pad => {
                    let r = self.rect_of(&Ctl::Pad)?;
                    self.drag = Some(Drag::Zone {
                        r,
                        x0: x,
                        y0: y,
                        x1: x,
                        y1: y,
                    });
                    None
                }
                Ctl::None => None,
                // Un device : la poignee et l'affichage ouvrent le menu de
                // l'effet ; une case de sa queue, celui de son parametre.
                Ctl::FxGrip(g) | Ctl::DevBand(g) => Some(Act::Menu(Ctl::FxHead(g), x, y)),
                Ctl::FxSet(k, _) => Some(Act::Menu(Ctl::Knob(k), x, y)),
                // Le point d'une source, sur sa tuile ou dans la tete de son
                // editeur : le menu de sa tuile.
                Ctl::TileDot(s) | Ctl::HeadDot(s) | Ctl::AmpDot(s) => {
                    Some(Act::Menu(Ctl::Tile(s), x, y))
                }
                c => Some(Act::Menu(c, x, y)),
            };
        }
        if b != Button::Left {
            return None;
        }
        // Un appui sur la tete, l'affichage, la poignee ou une case d'un
        // device le choisit (jamais un bouton : la bande ne bouge pas sous
        // un geste).
        self.dev_pick(&c);
        // L'element sous la souris : son aspect et sa place (un meme
        // controle peut etre pose deux fois, le montant d'un lien dans le
        // popover d'un bouton et dans le panneau de sa source).
        let (hit_r, look) = match self.item_at(x, y) {
            Some(i) if i.ctl == c => (Some(i.r), Some(i.look.clone())),
            _ => (None, self.look_of(&c).cloned()),
        };
        match (&c, look) {
            (Ctl::None, _) => None,
            // Le popover : sa carte et le plateau des puces gardent la
            // souris ; un montant, RANGE.
            (Ctl::ModPopBody | Ctl::ModTray, _) => None,
            // Alt + clic sur un montant, ou qu'il soit pose : la modulation
            // part (sa croix, sans la viser).
            (Ctl::LinkDepth(k, i), _) if mods.alt => {
                Some(Act::Click(Ctl::LinkRemove(k.clone(), *i), Mods::default()))
            }
            (Ctl::DmodDepth(k, i, j), _) if mods.alt => Some(Act::Click(
                Ctl::DmodRemove(k.clone(), *i, *j),
                Mods::default(),
            )),
            (_, Some(Look::Amount { .. } | Look::ModRange(_))) => {
                let r = hit_r.or_else(|| self.rect_of(&c))?;
                self.modpop_down(&c, r, x, dbl, mods.shift).flatten()
            }
            (Ctl::PanelTab(i), _) => {
                self.drag = Some(Drag::PanelTab {
                    panel: *i,
                    x0: x,
                    y0: y,
                    moved: false,
                });
                None
            }
            (Ctl::LSeam(i), _) => {
                if let Some(seam) = self.solve_now().seams.get(*i as usize).cloned() {
                    if dbl {
                        self.layout.even_seam(&seam);
                        self.mark();
                        return Some(Act::Changed);
                    }
                    // La souris tient la couture la ou elle l'a prise.
                    let off = if seam.dir == cp_ui::layout::Dir::Row {
                        x - seam.rect.x
                    } else {
                        y - seam.rect.y
                    };
                    self.drag = Some(Drag::LSeam { seam, off });
                    self.mark();
                }
                None
            }
            (Ctl::Search, _) => {
                self.search_focus = true;
                if dbl {
                    self.search.select_all();
                } else {
                    let t = self.search.text.clone();
                    self.search.set(&t);
                }
                self.mark();
                Some(Act::Changed)
            }
            (Ctl::ScrollBar(z), Some(Look::Scroll { pos, len, .. })) => {
                let r = self.rect_of(&c)?;
                let z = *z;
                let view_h = self.zone_h(z as usize).max(1.0);
                let content = self.content_h[z as usize];
                let room = (r.h - len).max(1.0);
                let k = (content - view_h).max(0.0) / room;
                // Hors du curseur : il saute la ou l'on clique.
                if y < r.y + pos || y > r.y + pos + len {
                    let t = ((y - r.y - len / 2.0) / room).clamp(0.0, 1.0);
                    self.scroll[z as usize] = t * (content - view_h).max(0.0);
                    self.clamp_scroll(z as usize);
                }
                self.drag = Some(Drag::Scroll {
                    z,
                    y0: y,
                    s0: self.scroll[z as usize],
                    k,
                });
                self.mark();
                Some(Act::Changed)
            }
            (Ctl::Pad, look) => {
                let r = self.rect_of(&Ctl::Pad)?;
                let mut p0 = pad_point(r, x, y);
                if let Some(Look::Pad(l)) = look {
                    // Alt enleve la zone, comme tout ce qu'on a pose.
                    if mods.alt && l.zone.is_some() {
                        return Some(Act::Click(Ctl::ZoneClear, Mods::default()));
                    }
                    // Shift part d'ou en est le point.
                    if mods.shift {
                        p0 = (l.x, l.y);
                    }
                }
                self.drag = Some(Drag::Pad {
                    r,
                    p0,
                    at: (x, y),
                    fine: mods.shift,
                });
                Some(Act::PadPress(p0.0, p0.1))
            }
            (
                c @ (Ctl::TileDot(_)
                | Ctl::HeadDot(_)
                | Ctl::AmpDot(_)
                | Ctl::MacroDot(_)
                | Ctl::AxisDot(_)),
                _,
            ) => {
                let slot = match c {
                    Ctl::TileDot(s) | Ctl::HeadDot(s) | Ctl::AmpDot(s) => *s,
                    Ctl::MacroDot(n) => 210 + *n as i32,
                    Ctl::AxisDot(0) => -1,
                    _ => -2,
                };
                self.drag = Some(Drag::Source {
                    slot,
                    x0: x,
                    y0: y,
                    moved: false,
                    tap: match c {
                        Ctl::TileDot(s) | Ctl::HeadDot(s)
                            if dbl && !mods.alt && cp_fxc::slots::shapes::slot(*s).is_some() =>
                        {
                            Tap::Expand
                        }
                        Ctl::HeadDot(_) | Ctl::AmpDot(_) => Tap::Nothing,
                        _ => Tap::Pick,
                    },
                });
                None
            }
            (
                _,
                Some(Look::Knob {
                    v,
                    depth,
                    bipolar,
                    enabled,
                    ..
                }),
            ) => {
                if !enabled {
                    return None;
                }
                // Le double-clic : le defaut (Alt et Shift gardent leurs
                // gestes, la profondeur et le reglage fin).
                if dbl && !mods.alt && !mods.shift {
                    // Le premier clic n'a pas change la fenetre pour de bon.
                    self.modpop_reset(&c);
                    return Some(Act::Reset(c));
                }
                // Un bouton de l'ampli : le puits ne se recadre pas pendant
                // le geste.
                self.amp_knob_down(&c);
                self.drag = Some(Drag::Knob {
                    ctl: c,
                    y0: y,
                    v0: v,
                    depth0: depth,
                    alt: mods.alt,
                    fine: mods.shift,
                    moved: false,
                    bipolar,
                });
                None
            }
            (Ctl::OscArea(l), _) => self.osc_down(*l as usize, x, dbl, mods),
            (Ctl::FxGrip(g) | Ctl::FxHead(g), _) => {
                let pool = device::list_span(&self.items).unwrap_or((0.0, w));
                self.drag = Some(Drag::Grip {
                    guid: g.clone(),
                    head: matches!(c, Ctl::FxHead(_)),
                    x0: x,
                    y0: y,
                    pool,
                    moved: false,
                });
                None
            }
            (
                _,
                Some(
                    Look::Fader {
                        v, enabled: true, ..
                    }
                    | Look::Slider { v, enabled: true },
                ),
            ) => {
                let r = hit_r.or_else(|| self.rect_of(&c))?;
                if dbl {
                    return Some(Act::Reset(c));
                }
                self.drag = Some(Drag::Fader {
                    ctl: c.clone(),
                    r,
                    x0: x,
                    v0: v,
                    fine: mods.shift,
                });
                None
            }
            (Ctl::GRange, Some(Look::Range { lo, hi })) => {
                // Le double-clic : toute la course, comme un bouton revient a
                // son defaut.
                if dbl {
                    return Some(Act::Reset(c));
                }
                let r = self.rect_of(&c)?;
                let v = fader_value(r, x);
                let which = if (v - lo).abs() < 0.04 {
                    0
                } else if (v - hi).abs() < 0.04 {
                    1
                } else if v > lo && v < hi {
                    2
                } else if v < lo {
                    0
                } else {
                    1
                };
                // Un bout vient sous la souris ; avec Shift il part d'ou il
                // est.
                let (lo0, hi0) = match which {
                    0 if !mods.shift => (v.min(hi), hi),
                    1 if !mods.shift => (lo, v.max(lo)),
                    _ => (lo, hi),
                };
                self.drag = Some(Drag::Range {
                    r,
                    which,
                    x0: x,
                    lo0,
                    hi0,
                    fine: mods.shift,
                });
                None
            }
            // Une voie ouverte : sa regle (une rangee par degre, l'aimant),
            // Shift fin ; le double-clic remet le pas a son defaut, Alt
            // gomme.
            (Ctl::SeqLane(l), Some(Look::SeqLane(lk))) => {
                let r = self.rect_of(&c)?;
                let n = lk.vals.len().max(1) as u8;
                let k = step_at(r, n, x);
                if dbl && !lk.bools && !mods.alt {
                    return Some(step_reset(*l, k));
                }
                let cur = lk.vals.get(k as usize).copied().unwrap_or(0.0);
                let fill = paint_fill(lk.bools, cur, mods.alt);
                self.drag = Some(Drag::Paint {
                    ctl: c.clone(),
                    r,
                    n,
                    last: None,
                    fill,
                    ruler: (!lk.bools).then(|| lk.ruler.moved(r.y)),
                    snap: self.seq_snap,
                    fine: mods.shift.then_some((y, cur)),
                    pen: cur,
                    erase: mods.alt && !lk.bools,
                });
                self.paint(x, y, mods.shift)
            }
            (Ctl::SeqLane(_), Some(Look::Steps { n, vals, bools, .. })) => {
                let r = self.rect_of(&c)?;
                let k = step_at(r, n, x);
                if let (Ctl::SeqLane(l), true, false) = (&c, dbl && !mods.alt, bools) {
                    return Some(step_reset(*l, k));
                }
                let cur = vals.get(k as usize).copied().unwrap_or(0.0);
                let fill = paint_fill(bools, cur, mods.alt);
                self.drag = Some(Drag::Paint {
                    ctl: c.clone(),
                    r,
                    n,
                    last: None,
                    fill,
                    ruler: None,
                    snap: false,
                    fine: None,
                    pen: 0.0,
                    erase: mods.alt && !bools,
                });
                self.paint(x, y, mods.shift)
            }
            (Ctl::Key(n), _) => {
                self.drag = Some(Drag::Key(*n));
                Some(Act::Note(*n, true))
            }
            (Ctl::SeqPattern(k), _) => {
                let take = Take {
                    chords: false,
                    looped: true,
                };
                self.pattern_down(vec![*k], Some(*k), take, x, y);
                None
            }
            _ => {
                self.drag = Some(Drag::Press { ctl: c, mods });
                None
            }
        }
    }

    /// Un endroit ou la souris touche ce controle ; `None` : cache, ou hors
    /// de sa zone qui defile.
    pub fn spot(&self, c: &Ctl) -> Option<(f32, f32)> {
        self.items
            .iter()
            .filter(|i| &i.ctl == c)
            .map(|i| (i.r.cx(), i.r.cy()))
            .find(|&(x, y)| self.hit(x, y) == *c)
    }

    fn rect_of(&self, c: &Ctl) -> Option<R> {
        self.items.iter().rev().find(|i| &i.ctl == c).map(|i| i.r)
    }

    fn paint(&mut self, x: f32, y: f32, shift: bool) -> Option<Act> {
        let Some(Drag::Paint {
            ctl,
            r,
            n,
            last,
            fill,
            ruler,
            snap,
            fine,
            pen,
            erase,
        }) = self.drag.clone()
        else {
            return None;
        };
        let k = step_at(r, n, x);
        // La valeur : une bascule pose celle du premier pas ; une voie
        // ouverte, sa regle (Shift : quatre fois plus fin, relatif, sans
        // saut quand on l'appuie en plein geste) ; sinon la hauteur dans la
        // case.
        let (v, raw, fine) = match (fill, ruler) {
            (Some(f), _) => (f, f, None),
            (None, Some(ru)) => {
                let fine = if shift {
                    Some(fine.unwrap_or((y, pen)))
                } else {
                    None
                };
                let raw = match fine {
                    Some((y0, r0)) => {
                        let mut per = ru.px_per_unit() * 4.0;
                        if ru.unit > 0.0 {
                            per = per.min(48.0 * self.scale);
                        }
                        ru.quant(r0 + ((y0 - y) / per.max(0.5)) as f64, false)
                    }
                    None => ru.raw_at(y, snap),
                };
                (ru.norm(raw), raw, fine)
            }
            (None, None) => {
                let v = (1.0 - ((y - r.y) / r.h.max(1.0)).clamp(0.0, 1.0)) as f64;
                (v, v, None)
            }
        };
        let put = |j: u8, v: f64| match ctl {
            Ctl::SeqLane(l) if erase => step_reset(l, j),
            _ => Act::Step(ctl.clone(), j, v),
        };
        let same = last == Some((k, v));
        // Une souris rapide saute des pas : ceux d'entre deux prennent la
        // valeur de la droite qui relie les deux points (calee comme le
        // reste du geste).
        if let (Some((k0, v0)), false) = (last, same) {
            let (a, b) = (k0.min(k), k0.max(k));
            for j in a + 1..b {
                let t = (j as f64 - k0 as f64) / (k as f64 - k0 as f64);
                let vj = match ruler.filter(|_| fill.is_none()) {
                    Some(ru) => ru.norm(ru.quant(pen + (raw - pen) * t, snap && fine.is_none())),
                    None => v0 + (v - v0) * t,
                };
                self.pending.push(put(j, vj));
            }
        }
        let act = (!same).then(|| put(k, v));
        self.drag = Some(Drag::Paint {
            ctl,
            r,
            n,
            last: Some((k, v)),
            fill,
            ruler,
            snap,
            fine,
            pen: raw,
            erase,
        });
        act
    }

    /// Le pas d'une voie du sequenceur sous l'abscisse `x` (le controle
    /// `c` sous la souris).
    fn lane_step_at(&self, c: &Ctl, x: f32) -> Option<u8> {
        if !matches!(c, Ctl::SeqLane(_)) {
            return None;
        }
        let it = self.items.iter().rev().find(|i| &i.ctl == c)?;
        let n = match &it.look {
            Look::SeqLane(lk) => lk.vals.len().max(1) as u8,
            Look::Steps { n, .. } => *n,
            _ => return None,
        };
        Some(step_at(it.r, n, x))
    }

    /// Les clics que la vue tient seule dans le sequenceur : ouvrir une
    /// voie, l'aimant ; vrai si c'en etait un.
    fn seq_click(&mut self, c: &Ctl) -> bool {
        match *c {
            Ctl::SeqFocus(l) => self.toggle_focus(l),
            Ctl::SeqSnap => self.seq_snap = !self.seq_snap,
            _ => return false,
        }
        true
    }

    fn drag_move(&mut self, x: f32, y: f32, mods: Mods) -> Option<Act> {
        if let Some(a) = self.patch_drag_move(x, y, mods) {
            return a;
        }
        if let Some(a) = self.modpop_drag(x, mods.shift) {
            return a;
        }
        let d = self.drag.clone()?;
        match d {
            Drag::Knob {
                ctl,
                y0,
                v0,
                depth0,
                alt,
                fine,
                moved,
                bipolar,
            } => {
                let dy = y0 - y;
                if !moved && dy.abs() < 2.0 {
                    return None;
                }
                let k = (if fine { 0.0004 } else { 0.004 } / self.scale.max(0.5)) as f64;
                let v = (v0 + dy as f64 * k).clamp(0.0, 1.0);
                let dp = (depth0 + dy as f64 * k).clamp(-1.0, 1.0);
                // Shift appuye ou relache en plein geste : on repart d'ici,
                // la valeur ne saute pas.
                let (y0, v0, depth0, fine) = if mods.shift != fine {
                    (y, v, dp, mods.shift)
                } else {
                    (y0, v0, depth0, fine)
                };
                self.drag = Some(Drag::Knob {
                    ctl: ctl.clone(),
                    y0,
                    v0,
                    depth0,
                    alt,
                    fine,
                    moved: true,
                    bipolar,
                });
                self.mark();
                if alt || self.map {
                    Some(Act::Depth(ctl, dp))
                } else {
                    Some(Act::Value(ctl, v))
                }
            }
            Drag::Osc(dg) => self.osc_move(dg, x, mods),
            Drag::Fader {
                ctl,
                r,
                x0,
                v0,
                fine,
            } => {
                let k = if fine { 0.1 } else { 1.0 };
                let v = (v0 + ((x - x0) / r.w.max(1.0)) as f64 * k).clamp(0.0, 1.0);
                let (x0, v0, fine) = if mods.shift != fine {
                    (x, v, mods.shift)
                } else {
                    (x0, v0, fine)
                };
                self.drag = Some(Drag::Fader {
                    ctl: ctl.clone(),
                    r,
                    x0,
                    v0,
                    fine,
                });
                Some(Act::Value(ctl, v))
            }
            Drag::Range {
                r,
                which,
                x0,
                lo0,
                hi0,
                fine,
            } => {
                let k = if fine { 0.1 } else { 1.0 };
                let dv = ((x - x0) / r.w.max(1.0)) as f64 * k;
                let (lo, hi) = match which {
                    0 => ((lo0 + dv).clamp(0.0, hi0), hi0),
                    1 => (lo0, (hi0 + dv).clamp(lo0, 1.0)),
                    _ => {
                        let span = hi0 - lo0;
                        let lo = (lo0 + dv).clamp(0.0, 1.0 - span);
                        (lo, lo + span)
                    }
                };
                if mods.shift != fine {
                    self.drag = Some(Drag::Range {
                        r,
                        which,
                        x0: x,
                        lo0: lo,
                        hi0: hi,
                        fine: mods.shift,
                    });
                }
                Some(Act::Range(lo, hi))
            }
            Drag::Pad { r, p0, at, fine } => {
                let k = if fine { 0.1 } else { 1.0 };
                let px = (p0.0 + ((x - at.0) / r.w.max(1.0)) as f64 * k).clamp(0.0, 1.0);
                let py = (p0.1 - ((y - at.1) / r.h.max(1.0)) as f64 * k).clamp(0.0, 1.0);
                if mods.shift != fine {
                    self.drag = Some(Drag::Pad {
                        r,
                        p0: (px, py),
                        at: (x, y),
                        fine: mods.shift,
                    });
                }
                Some(Act::PadDrag(px, py))
            }
            Drag::Zone { r, x0, y0, .. } => {
                self.drag = Some(Drag::Zone {
                    r,
                    x0,
                    y0,
                    x1: x,
                    y1: y,
                });
                let (a, b) = (x0.min(x).max(r.x), x0.max(x).min(r.right()));
                let (c, e) = (y0.min(y).max(r.y), y0.max(y).min(r.bottom()));
                self.zone_preview = Some(R::new(a, c, b - a, e - c));
                self.mark();
                Some(Act::Changed)
            }
            Drag::Source {
                slot,
                x0,
                y0,
                moved,
                tap,
            } => {
                if !moved && (x - x0).abs() + (y - y0).abs() < 4.0 {
                    return None;
                }
                if !moved {
                    self.big_away();
                }
                self.drag = Some(Drag::Source {
                    slot,
                    x0,
                    y0,
                    moved: true,
                    tap,
                });
                self.carry = Some((slot, x, y));
                self.hover = self.hit(x, y);
                // Un bouton module sous la pastille : ses puces.
                self.tray_follow();
                self.mark();
                Some(Act::Changed)
            }
            Drag::LSeam { seam, off } => {
                let pos = if seam.dir == cp_ui::layout::Dir::Row {
                    x
                } else {
                    y
                } - off;
                self.layout.drag_seam(&seam, pos);
                self.mark();
                Some(Act::Changed)
            }
            Drag::PanelTab {
                panel,
                x0,
                y0,
                moved,
            } => {
                let far = (x - x0).abs() + (y - y0).abs() > 6.0 * self.scale;
                if moved || far {
                    self.drag = Some(Drag::PanelTab {
                        panel,
                        x0,
                        y0,
                        moved: true,
                    });
                    let s = self.solve_now();
                    self.drop_preview = s.group_at(x, y).map(|g| {
                        let z = cp_ui::layout::zone_at(g, x, y);
                        let c = g.content;
                        let r = match z {
                            cp_ui::layout::Zone::Center => g.rect,
                            cp_ui::layout::Zone::Left => {
                                cp_ui::pop::R::new(c.x, c.y, c.w * 0.5, c.h)
                            }
                            cp_ui::layout::Zone::Right => {
                                cp_ui::pop::R::new(c.x + c.w * 0.5, c.y, c.w * 0.5, c.h)
                            }
                            cp_ui::layout::Zone::Top => {
                                cp_ui::pop::R::new(c.x, c.y, c.w, c.h * 0.5)
                            }
                            cp_ui::layout::Zone::Bottom => {
                                cp_ui::pop::R::new(c.x, c.y + c.h * 0.5, c.w, c.h * 0.5)
                            }
                        };
                        R::new(r.x, r.y, r.w, r.h)
                    });
                    self.mark();
                }
                None
            }
            Drag::Paint { .. } => self.paint(x, y, mods.shift),
            Drag::Handle { x0, y0 } => {
                if (x - x0).abs() + (y - y0).abs() > HANDLE_DRAG_PX * self.scale {
                    self.drag = None;
                    return Some(Act::DockGrab);
                }
                None
            }
            Drag::Key(n) => {
                if let Ctl::Key(m) = self.hit(x, y) {
                    if m != n {
                        self.drag = Some(Drag::Key(m));
                        return Some(Act::Note(m, true));
                    }
                }
                None
            }
            Drag::Pattern {
                ks,
                play,
                take,
                x0,
                y0,
                moved,
            } => {
                if !moved && (x - x0).abs().max((y - y0).abs()) <= 4.0 * self.scale {
                    return None;
                }
                self.drag = Some(Drag::Pattern {
                    ks,
                    play,
                    take,
                    x0,
                    y0,
                    moved: true,
                });
                self.mark();
                Some(Act::Changed)
            }
            Drag::Press { .. } => None,
            Drag::Grip {
                guid,
                head,
                x0,
                y0,
                pool,
                moved,
            } => {
                if !moved && (y - y0).abs() < 4.0 * self.scale {
                    return None;
                }
                self.drag = Some(Drag::Grip {
                    guid: guid.clone(),
                    head,
                    x0,
                    y0,
                    pool,
                    moved: true,
                });
                self.dev.grip = Some((guid, y));
                self.mark();
                Some(Act::Changed)
            }
            Drag::Shape(g) => self.big_drag(g, x, y, mods),
            Drag::Amp(g) => self.amp_drag(g, x, y, mods),
            // PATCH : ses gestes passent par `patch_drag_move`.
            Drag::PatchNode { .. }
            | Drag::PatchLink { .. }
            | Drag::PatchDepth { .. }
            | Drag::PatchPan { .. } => None,
            // Le popover : par `modpop_drag`.
            Drag::Amount { .. } | Drag::ModRange { .. } => None,
            Drag::Scroll { z, y0, s0, k } => {
                self.scroll[z as usize] = s0 + (y - y0) * k;
                self.clamp_scroll(z as usize);
                self.mark();
                Some(Act::Changed)
            }
            Drag::RollSlide { what, r, fine } => self.roll_slide(what, r, x, fine),
            Drag::Axis(g) => self.axis_drag(g, x, y, mods),
            Drag::Kind(g) => self.kind_drag(g, x, mods),
            Drag::Chord(g) => self.chord_drag(g, x, y, mods),
            Drag::Play(g) => self.play_drag(g, x, y, mods),
        }
    }

    fn up(&mut self, x: f32, y: f32, b: Button, mods: Mods) -> Option<Act> {
        let d = self.drag.take();
        self.zone_preview = None;
        if self.amp.hold_v.take().is_some() {
            self.mark();
        }
        if let Some(dd) = &d {
            if let Some(a) = self.patch_up(dd, x, y) {
                return a;
            }
            if let Some(a) = self.modpop_up(dd) {
                return a;
            }
        }
        match d {
            Some(Drag::Knob {
                ctl, moved, alt, ..
            }) => {
                if moved {
                    Some(Act::End(ctl))
                } else if alt || mods.alt || mods.shift {
                    Some(Act::Click(ctl, mods))
                } else if self.map && self.linkable(&ctl) {
                    Some(Act::MapToggle(ctl))
                } else if let Some(a) = self.key_back(&ctl) {
                    Some(a)
                } else {
                    // Un clic sur un bouton module : sa fenetre (un effet
                    // seul n'en a pas : ses modulations se reglent dans la
                    // WorkStation).
                    if !self.solo {
                        self.modpop_click(&ctl);
                    }
                    None
                }
            }
            Some(Drag::Osc(dg)) => self.osc_up(&dg),
            Some(Drag::Fader { ctl, .. }) => Some(Act::End(ctl)),
            Some(Drag::Range { .. }) => Some(Act::End(Ctl::GRange)),
            Some(Drag::Pad { .. }) => Some(Act::PadRelease),
            Some(Drag::Zone { r, x0, y0, .. }) if b == Button::Right => {
                let f = |v: f32, a: f32, l: f32| ((v - a) / l.max(1.0)).clamp(0.0, 1.0) as f64;
                let (xa, xb) = (f(x0.min(x), r.x, r.w), f(x0.max(x), r.x, r.w));
                // y vers le haut.
                let (ya, yb) = (1.0 - f(y0.max(y), r.y, r.h), 1.0 - f(y0.min(y), r.y, r.h));
                self.mark();
                Some(Act::Zone([xa, xb, ya, yb]))
            }
            Some(Drag::Source {
                slot, moved, tap, ..
            }) => {
                if !moved {
                    self.carry = None;
                    match tap {
                        Tap::Expand if !self.big_open() => {
                            self.open_big(slot);
                            return Some(Act::Changed);
                        }
                        Tap::Expand | Tap::Nothing => return None,
                        Tap::Pick => {}
                    }
                    // Un clic sur une pastille : la source se choisit.
                    return Some(Act::Click(
                        match slot {
                            -1 => Ctl::AxisDot(0),
                            -2 => Ctl::AxisDot(1),
                            s if s > 210 && s < 219 => Ctl::MacroDot((s - 210) as u8),
                            s => Ctl::Tile(s),
                        },
                        mods,
                    ));
                }
                let c = self.hit(x, y);
                self.drop_carried(slot, c)
            }
            Some(Drag::LSeam { .. }) => {
                self.mark();
                Some(Act::Changed)
            }
            Some(Drag::PanelTab { panel, moved, .. }) => {
                let name =
                    crate::build::PANELS[(panel as usize).min(crate::build::PANELS.len() - 1)].0;
                self.drop_preview = None;
                if !moved {
                    self.layout.activate(name);
                } else {
                    let s = self.solve_now();
                    if let Some(g) = s.group_at(x, y) {
                        let z = cp_ui::layout::zone_at(g, x, y);
                        if let Some(onto) = g.panels.get(g.active).cloned() {
                            self.layout.move_panel(name, &onto, z);
                        }
                    }
                }
                self.mark();
                Some(Act::Changed)
            }
            Some(Drag::Paint { ctl, .. }) => Some(Act::End(ctl)),
            // Porte, le pattern part avec le glisser commun (le module) ;
            // sinon, un clic : il joue.
            Some(Drag::Pattern { play, moved, .. }) => {
                self.mark();
                let Some(k) = play.filter(|_| !moved) else {
                    return Some(Act::Changed);
                };
                self.play.multi.clear();
                self.play.sel = None;
                Some(Act::Click(Ctl::SeqPattern(k), mods))
            }
            Some(Drag::Grip {
                guid,
                head,
                x0,
                y0,
                pool,
                moved,
            }) => {
                self.dev.grip = None;
                self.mark();
                if moved {
                    return self.grip_drop(&guid, pool, y, mods.ctrl);
                }
                // Un clic sur l'en-tete (la souris n'a pas glisse a cote) :
                // Alt le retire, Maj le contourne, seul il replie.
                let still = (x - x0).abs().max((y - y0).abs()) < 4.0 * self.scale;
                let c = match (head && still, mods) {
                    (false, _) => return Some(Act::Changed),
                    (_, Mods { alt: true, .. }) => Ctl::FxVerb(guid, 6),
                    (_, Mods { shift: true, .. }) => Ctl::FxVerb(guid, 1),
                    _ => Ctl::FxHead(guid),
                };
                Some(Act::Click(c, mods))
            }
            Some(Drag::Shape(_)) => self.big_end(),
            Some(Drag::Amp(g)) => self.amp_end(g),
            Some(Drag::Scroll { .. }) => {
                self.mark();
                Some(Act::Changed)
            }
            Some(Drag::Key(n)) => Some(Act::Note(n, false)),
            Some(Drag::RollSlide { .. }) => Some(Act::Changed),
            Some(Drag::Kind(g)) => self.kind_up(g),
            Some(Drag::Chord(g)) => self.chord_up(g),
            Some(Drag::Play(g)) => self.play_up(g),
            Some(Drag::Axis(g)) if g.moved => Some(Act::Changed),
            Some(Drag::Axis(g)) => Some(Act::Click(Ctl::RollAxis(g.axis), mods)),
            Some(Drag::Press { ctl, mods }) => {
                let here = self.hit(x, y);
                // Une rangee de la palette lachee sur le champ : comme un
                // clic.
                let dropped = matches!(ctl, Ctl::PalItem(..))
                    && self.patch.on
                    && self.patch.cam.field.has(x, y);
                if here != ctl && !dropped {
                    return None;
                }
                if ctl == Ctl::ModPopClose {
                    self.close_mod_pop();
                    return None;
                }
                if let Some(a) = self.big_click(&ctl) {
                    return a;
                }
                if let Some(a) = self.patch_click(&ctl, mods) {
                    return a;
                }
                if let Some(a) = self.chord_click(&ctl) {
                    return a;
                }
                if let Some(a) = self.play_click(&ctl) {
                    return a;
                }
                if self.source_click(&ctl) || self.seq_click(&ctl) || self.pats_click(&ctl) {
                    self.mark();
                    return Some(Act::Changed);
                }
                if let Some(a) = self.dev_click(&ctl) {
                    return a;
                }
                Some(Act::Click(ctl, mods))
            }
            _ => None,
        }
    }

    /// Un appui qui choisit un device : sa tete, son affichage, sa poignee,
    /// une case de sa queue.
    fn dev_pick(&mut self, c: &Ctl) {
        let g = match c {
            Ctl::FxHead(g) | Ctl::DevBand(g) | Ctl::FxGrip(g) => g.as_str(),
            Ctl::FxSet(k, _) => cp_fxc::model::split_pkey(k).map_or("", |(g, _)| g),
            _ => return,
        };
        if !g.is_empty() && self.dev.sel.as_deref() != Some(g) {
            self.dev.sel = Some(g.to_string());
            self.mark();
        }
    }

    /// Les clics des devices que la vue tient : une case de la queue pose
    /// sa valeur (une valeur, puis la fin du geste : un pas d'annulation) ;
    /// l'affichage est deja choisi.
    fn dev_click(&mut self, c: &Ctl) -> Option<Option<Act>> {
        match c {
            Ctl::FxSet(k, v) => {
                self.pending.push(Act::End(Ctl::Knob(k.clone())));
                Some(Some(Act::Value(Ctl::Knob(k.clone()), *v)))
            }
            Ctl::DevBand(_) => {
                self.mark();
                Some(Some(Act::Changed))
            }
            _ => None,
        }
    }

    /// Une poignee lachee : la place que montre le trait (rien si l'effet ne
    /// bouge pas).
    fn grip_drop(&mut self, guid: &str, pool: (f32, f32), y: f32, copy: bool) -> Option<Act> {
        let (before, _) = device::grip_target(&self.items, guid, pool, y, copy);
        if copy {
            return Some(Act::CopyFx(guid.to_string(), before));
        }
        // L'ordre des cartes de la liste, par leurs en-tetes.
        let mut heads: Vec<(f32, String)> = self
            .items
            .iter()
            .filter_map(|i| match &i.ctl {
                Ctl::FxHead(g) if i.r.x >= pool.0 - 0.5 && i.r.x < pool.1 => {
                    Some((i.r.y, g.clone()))
                }
                _ => None,
            })
            .collect();
        heads.sort_by(|a, b| a.0.total_cmp(&b.0));
        heads.dedup_by(|a, b| a.1 == b.1);
        let at = heads.iter().position(|(_, g)| g == guid)?;
        let next = heads.get(at + 1).map(|(_, g)| g.clone());
        if before.as_deref() == Some(guid) || before == next {
            return Some(Act::Changed);
        }
        Some(Act::ReorderFx(guid.to_string(), before))
    }

    /// Les clics de la Source que la vue tient seule (choisir une couche,
    /// ouvrir une bande) ; vrai si c'en etait un.
    fn source_click(&mut self, c: &Ctl) -> bool {
        match *c {
            Ctl::OscCards(on) => self.osc_cards = on,
            Ctl::SourceFold(id) => self.src_open ^= 1 << id.min(7),
            Ctl::SourceOpen(id) => {
                self.src_open |= 1 << id.min(7);
                self.show_panel("source");
            }
            _ => return false,
        }
        true
    }

    fn wheel(&mut self, x: f32, y: f32, dx: f32, dy: f32, mods: Mods) -> Option<Act> {
        let c = self.hit(x, y);
        // L'aspect de l'element sous la souris (un controle pose deux fois
        // : voir `down`).
        let under = self
            .item_at(x, y)
            .filter(|i| i.ctl == c)
            .map(|i| i.look.clone());
        // Le popover d'un bouton module : un montant tourne d'un cran, rien
        // ne defile dessous.
        if let Some(Look::Amount {
            v, enabled: true, ..
        }) = under.clone()
        {
            let k: f64 = if mods.shift || mods.ctrl { 0.01 } else { 0.04 };
            let a = (((v + dy as f64 * k).clamp(-1.0, 1.0)) * 100.0).round() / 100.0;
            return Some(Act::Value(c, (a + 1.0) / 2.0));
        }
        if self.modpop.as_ref().is_some_and(|m| m.card.has(x, y)) {
            return None;
        }
        // Les popovers de ROLL : rien ne defile dessous.
        if matches!(c, Ctl::RollCard(_) | Ctl::RollMenu(_) | Ctl::RollPop(_))
            || matches!(c, Ctl::Chord(k) if k.floats())
            || matches!(c, Ctl::SeqPats(k) if k.floats())
        {
            return None;
        }
        // La piste de la barre : une piste par cran, elle s'arrete aux bouts
        // (les crans d'un pave tactile s'additionnent).
        if matches!(c, Ctl::TrackPrev | Ctl::TrackField | Ctl::TrackNext) {
            self.track_acc += dy;
            let by = -self.track_acc.trunc();
            self.track_acc += by;
            return (by != 0.0).then_some(Act::TrackStep {
                by: by as i32,
                wrap: false,
            });
        }
        // Le grand editeur ouvert : seuls ses boutons tournent, rien ne
        // defile dessous.
        if self.big.is_open() && !matches!(self.look_of(&c), Some(Look::Knob { .. })) {
            return None;
        }
        // Le champ de PATCH : la main et le zoom (un bouton tourne garde sa
        // molette).
        if self.patch.on
            && self.patch.cam.field.has(x, y)
            && !matches!(self.look_of(&c), Some(Look::Knob { .. }))
        {
            return self.patch_wheel(x, y, dx, dy, mods);
        }
        // Un pas d'une voie ouverte : un degre, une unite par cran (Shift :
        // fin sur une voie continue). Les crans d'un pave tactile
        // s'additionnent.
        if let (Ctl::SeqLane(l), Some(Look::SeqLane(lk))) = (c.clone(), self.look_of(&c).cloned()) {
            if !lk.bools {
                let r = self.rect_of(&c)?;
                let n = lk.vals.len().max(1) as u8;
                let k = step_at(r, n, x);
                if self.wheel_at != Some((l, k)) {
                    self.wheel_at = Some((l, k));
                    self.wheel_acc = 0.0;
                    self.wheel_last = None;
                }
                self.wheel_acc += dy;
                let turns = self.wheel_acc.trunc();
                self.wheel_acc -= turns;
                if turns == 0.0 {
                    return None;
                }
                let seen = lk.vals.get(k as usize).copied().unwrap_or(0.0);
                let cur = match self.wheel_last {
                    Some((s, wrote)) if s == seen => wrote,
                    _ => seen,
                };
                let raw = lk.ruler.wheeled(cur, turns as f64, mods.shift);
                self.wheel_last = Some((seen, raw));
                return Some(Act::Step(c.clone(), k, lk.ruler.norm(raw)));
            }
        }
        if let Some(Look::Knob {
            v,
            depth,
            enabled: true,
            ..
        }) = self.look_of(&c).cloned()
        {
            // Shift : fin, comme partout (Ctrl l'est aussi, l'ancien geste).
            let fine = mods.shift || mods.ctrl;
            let k: f64 = if fine { 0.005 } else { 0.02 };
            let k = match osc::notch(&c) {
                // Un reglage par pas : un pas par cran.
                Some((q, f)) if !mods.alt && !self.map => {
                    if fine {
                        f
                    } else {
                        q
                    }
                }
                _ => k,
            };
            if mods.alt || self.map {
                return Some(Act::Depth(c, (depth + dy as f64 * k).clamp(-1.0, 1.0)));
            }
            return Some(Act::Value(c, (v + dy as f64 * k).clamp(0.0, 1.0)));
        }
        // Un curseur horizontal : un cran aussi.
        if let Some(
            Look::Fader {
                v, enabled: true, ..
            }
            | Look::Slider { v, enabled: true },
        ) = under.or_else(|| self.look_of(&c).cloned())
        {
            let k: f64 = if mods.shift || mods.ctrl { 0.005 } else { 0.02 };
            return Some(Act::Value(c, (v + dy as f64 * k).clamp(0.0, 1.0)));
        }
        let z = self.scroll_zone_at(x, y)? as usize;
        self.scroll[z] -= dy * 48.0 * self.scale;
        self.clamp_scroll(z);
        self.mark();
        Some(Act::Changed)
    }
}

/// Le double-clic sur un pas : son defaut, comme un bouton (le module lit
/// celui du curseur du JSFX).
fn step_reset(l: u8, k: u8) -> Act {
    Act::Reset(Ctl::Js(
        panels::SEQ,
        panels::lane_base(l as usize) + k as usize,
    ))
}

/// Ce que pose une voie a interrupteurs : l'inverse du premier pas touche,
/// eteint avec Alt. Une voie a valeurs suit la souris (Alt : son defaut,
/// quelle que soit la hauteur).
fn paint_fill(bools: bool, cur: f64, alt: bool) -> Option<f64> {
    match (bools, alt) {
        (_, true) => Some(0.0),
        (true, _) => Some(if cur > 0.5 { 0.0 } else { 1.0 }),
        _ => None,
    }
}

/// Le pas sous l'abscisse.
pub(crate) fn step_at(r: R, n: u8, x: f32) -> u8 {
    let cw = r.w / n.max(1) as f32;
    (((x - r.x) / cw.max(0.1)).floor() as i32).clamp(0, n.max(1) as i32 - 1) as u8
}

/// Une longueur de 1 a 16 pas sur un curseur : chaque longueur a la meme
/// largeur.
pub fn len_of(v: f64) -> f64 {
    ((v * 16.0).floor() + 1.0).clamp(1.0, 16.0)
}

/// Le point du pad (y vers le haut).
fn pad_point(r: R, x: f32, y: f32) -> (f64, f64) {
    (
        ((x - r.x) / r.w.max(1.0)).clamp(0.0, 1.0) as f64,
        (1.0 - (y - r.y) / r.h.max(1.0)).clamp(0.0, 1.0) as f64,
    )
}

fn fader_value(r: R, x: f32) -> f64 {
    ((x - r.x) / r.w.max(1.0)).clamp(0.0, 1.0) as f64
}

/// Une couleur 8 bits en couleur de dessin.
pub fn col(c: (u8, u8, u8)) -> Color {
    cp_gfx::rgb(c.0, c.1, c.2)
}
