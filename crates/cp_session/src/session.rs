//! La grille et ce qui la fait jouer.
//!
//! Chaque geste devient des commandes DATEES au moteur, postees tout de
//! suite : une frontiere tombe a l'echantillon meme si le fil principal
//! s'arrete. Le battement (`tick`) ne fait que constater (une case attendue
//! qui part, une prise finie) et preparer ce qui depend de ce qui vient de
//! jouer (la passe suivante d'un one-shot, une suite de lecture).

use std::collections::HashMap;

use crate::clip::{
    Clip, Kind, Note, TempoMode, TempoWhy, bars_for, tempo_from_length, tempo_from_name,
};
use crate::time::{ClockMode, LATENCY_S, Quant, Timeline};

// ---------------------------------------------------------------------------
// Le moteur, vu de la Session
// ---------------------------------------------------------------------------

/// Un clip MIDI tel que la lane le joue.
#[derive(Clone, Debug, PartialEq)]
pub struct LaneClip {
    pub id: u64,
    /// (debut, longueur, canal, hauteur, velocite, probabilite %), en noires.
    pub notes: Vec<(f64, f64, u8, u8, u8, u8)>,
    pub len: f64,
    pub brace: (f64, f64),
    pub looped: bool,
}

/// Un fichier audio pret dans le moteur.
#[derive(Clone, Debug, PartialEq)]
pub struct AudioSrc {
    pub clip: u32,
    pub frames: i64,
    pub srate: f64,
    /// Le tempo lu dans le fichier (REAPER), s'il en declare un.
    pub file_bpm: Option<f64>,
}

/// Ou en est une prise audio.
#[derive(Clone, Debug, PartialEq)]
pub enum RecPoll {
    Recording,
    Ready(AudioSrc),
    Failed,
}

/// Ce que la Session demande au moteur (le chargeur dans REAPER, un faux
/// dans les essais). Les frames sont celles du moteur.
pub trait Engine {
    fn now(&self) -> i64;
    fn srate(&self) -> f64;
    /// Le moteur sait jouer des clips MIDI (l'extension du chargeur).
    fn has_lanes(&self) -> bool;
    /// Combien de ports.
    fn ports(&self) -> u32;
    /// Fait jouer un port dans la piste `track` (GUID).
    fn route(&mut self, port: u32, track: &str) -> bool;
    fn lane_play(&mut self, port: u32, clip: &LaneClip, from: f64, fpb: f64, at: i64) -> bool;
    fn lane_update(&mut self, port: u32, clip: &LaneClip) -> bool;
    fn lane_stop(&mut self, port: u32, at: i64) -> bool;
    /// Retire les lancements et arrets qui attendent encore.
    fn lane_cancel(&mut self, port: u32);
    fn lane_rate(&mut self, port: u32, fpb: f64, at: i64);
    /// Un fichier : `None` tant qu'il se charge.
    fn audio_src(&mut self, path: &str) -> Option<Result<AudioSrc, String>>;
    #[allow(clippy::too_many_arguments)]
    fn voice_play(
        &mut self,
        port: u32,
        src: &AudioSrc,
        start: i64,
        end: i64,
        looped: bool,
        gain: f64,
        rate: f64,
        at: i64,
    ) -> Option<u32>;
    /// Arrete une voix (`at` : a ce frame, le fondu fini ; `None` :
    /// maintenant). Une voix qui attend son depart s'annule.
    fn voice_stop(&mut self, voice: u32, at: Option<i64>, fade_s: f64);
    /// Annule un arret date pas encore atteint.
    fn voice_keep(&mut self, voice: u32);
    /// Deplace la tete d'une voix (frames de la source) : un saut croise.
    fn voice_seek(&mut self, _voice: u32, _pos: f64) {}
    /// Rend au moteur un clip dont plus personne ne veut (une prise
    /// annulee).
    fn release_clip(&mut self, _clip: u32) {}
    fn voice_rate(&mut self, voice: u32, rate: f64);
    fn midi_rec_start(&mut self, dev: i32, at: i64) -> u32;
    fn midi_rec_stop(&mut self, id: u32, at: i64);
    /// Les messages d'une prise finie (frame depuis son debut, octets) ;
    /// `None` tant qu'elle court.
    fn midi_rec_take(&mut self, id: u32) -> Option<Vec<(i64, [u8; 3])>>;
    fn audio_rec_start(&mut self, ch0: i32, ch1: i32, at: i64) -> u32;
    fn audio_rec_stop(&mut self, id: u32, at: i64);
    fn audio_rec_poll(&mut self, id: u32) -> RecPoll;
    /// La plus longue prise audio que le moteur sait garder, en frames.
    fn take_max(&self) -> i64 {
        i64::MAX / 4
    }
    /// Un clic du decompte au frame `at`, vers l'ecoute seule (jamais par
    /// une piste : il finirait dans la prise) ; rend sa voix, `None` si le
    /// son n'est pas pret.
    fn click(&mut self, _at: i64, _accent: bool) -> Option<u32> {
        None
    }
    /// Ecrit une prise sur le disque ; rend son chemin.
    fn save_take(&mut self, clip: u32, name: &str) -> Option<String>;
    /// Change la region `[start, end)` (frames de la source), la boucle et
    /// le gain d'une voix qui sonne : elle continue la ou elle en est.
    fn voice_region(&mut self, _voice: u32, _start: i64, _end: i64, _looped: bool, _gain: f64) {}
    /// Ou en est une voix qui sonne ou attend son depart (frames de la
    /// source) ; `None` si elle s'est tue.
    fn voice_pos(&mut self, _voice: u32) -> Option<f64> {
        None
    }
    /// La region `[start, end)` d'une source etiree par l'etireur de REAPER
    /// (`tempo` : 1,5 = une fois et demie plus vite), cuite une fois :
    /// `None` tant qu'elle cuit (la case joue alors en changeant de hauteur).
    fn stretched(
        &mut self,
        _src: &AudioSrc,
        _start: i64,
        _end: i64,
        _tempo: f64,
    ) -> Option<AudioSrc> {
        None
    }
}

// ---------------------------------------------------------------------------
// Les colonnes
// ---------------------------------------------------------------------------

/// Ce qu'une colonne fait a la fin d'une passe.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Motion {
    #[default]
    Stay,
    /// Une passe, puis la colonne se tait.
    OneShot,
    /// La case suivante, et revient en haut.
    MarchWrap,
    /// La case suivante, et reste sur la derniere.
    MarchStay,
    /// La case suivante, et se tait apres la derniere.
    MarchStop,
    Random,
    /// Au hasard, jamais la meme.
    ExclusiveRandom,
}

impl Motion {
    pub const ALL: [Motion; 7] = [
        Motion::Stay,
        Motion::OneShot,
        Motion::MarchWrap,
        Motion::MarchStay,
        Motion::MarchStop,
        Motion::Random,
        Motion::ExclusiveRandom,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Motion::Stay => "Stay",
            Motion::OneShot => "One shot",
            Motion::MarchWrap => "March & wrap",
            Motion::MarchStay => "March & stay",
            Motion::MarchStop => "March & stop",
            Motion::Random => "Random",
            Motion::ExclusiveRandom => "Exclusive random",
        }
    }
    /// Le petit signe de l'en-tete.
    pub fn tag(self) -> &'static str {
        match self {
            Motion::Stay => "",
            Motion::OneShot => "1x",
            Motion::MarchWrap => "M>",
            Motion::MarchStay => "M=",
            Motion::MarchStop => "M.",
            Motion::Random => "R?",
            Motion::ExclusiveRandom => "R!",
        }
    }
    pub fn key(self) -> u8 {
        Motion::ALL.iter().position(|m| *m == self).unwrap_or(0) as u8
    }
    pub fn of_key(k: u8) -> Motion {
        Motion::ALL.get(k as usize).copied().unwrap_or_default()
    }
}

/// L'entree d'une piste (son `I_RECINPUT`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Input {
    #[default]
    None,
    /// Une ou deux entrees de la carte (`ch1` < 0 : mono).
    Audio(i32, i32),
    /// Une entree MIDI (-1 : toutes).
    Midi(i32),
}

/// Une piste telle que REAPER la donne, a chaque relecture.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct TrackInfo {
    pub guid: String,
    pub name: String,
    pub color: Option<(u8, u8, u8)>,
    pub armed: bool,
    pub input: Input,
    /// La piste porte un instrument (elle avale l'audio qu'on y verse).
    pub instrument: bool,
    /// La piste de son de la colonne (une soeur creee par la Session) : les
    /// cases audio d'une piste a instrument y jouent.
    pub sound: Option<String>,
}

/// Ce qui joue (ou va partir) dans une colonne.
#[derive(Clone, Debug, PartialEq)]
pub struct Play {
    pub scene: usize,
    pub clip: u64,
    /// Le frame du depart (la frontiere).
    pub start_f: i64,
    /// La noire du depart sur la ligne de temps.
    pub start_b: f64,
    /// La position de depart dans le clip.
    pub from: f64,
    /// Ce qui boucle, en noires du clip, et la longueur du clip.
    pub span: (f64, f64),
    pub len: f64,
    /// Une case audio : sa voix, et ce qu'il faut pour la relancer.
    pub voice: Option<u32>,
    pub audio: Option<AudioPlay>,
    /// La passe pour laquelle une suite (Motion) est deja datee.
    pub motion_for: i64,
    /// Le geste qui l'a lance ([`Session::last_alive`]).
    pub by: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AudioPlay {
    pub src: AudioSrc,
    pub start: i64,
    pub end: i64,
    pub looped: bool,
    pub gain: f64,
    pub rate: f64,
    /// La passe suivante d'un one-shot deja programmee (son frame).
    pub next_pass: i64,
    /// La voix de la passe d'avant (un one-shot qui sonne encore).
    pub prev: Option<u32>,
    /// Une case etiree qui joue en attendant sa version cuite : le taux
    /// voulu.
    pub bake: Option<f64>,
}

/// Ce que l'editeur montre d'une case audio.
#[derive(Clone, Debug, PartialEq)]
pub struct AudioView {
    /// Le fichier, dans le moteur.
    pub src: AudioSrc,
    /// Les noires que dure une seconde du fichier, a la vitesse de la case.
    pub qn_per_s: f64,
    /// La voix qui joue le fichier, si la case joue.
    pub voice: Option<u32>,
}

/// Une prise en cours.
#[derive(Clone, Debug, PartialEq)]
pub struct Take {
    pub scene: usize,
    pub midi: bool,
    pub id: u32,
    pub start_f: i64,
    /// La noire du depart (une mesure de la ligne de temps).
    pub start_b: f64,
    pub end_f: i64,
    pub beats: f64,
    /// La prise a ete arretee a la main avant sa fin.
    pub cut: bool,
    /// Sans longueur (Rec sur Free) : elle court jusqu'au second clic.
    pub open: bool,
    /// Le second clic est passe : elle finit sa mesure.
    pub closing: bool,
    /// Les mesures de decompte avant son depart (0 : aucune, pas de clic).
    pub count: u32,
    /// Coupee par l'arret du transport : gardee, mais elle ne se lance pas.
    pub quiet: bool,
    /// Le geste qui l'a demandee.
    pub by: u64,
}

/// Au plus tant de mesures pour une prise MIDI sans longueur : une fin
/// lointaine, mais une fin (personne ne joue une heure par oubli dans une
/// memoire sans fond).
const MIDI_MAX_BARS: f64 = 1024.0;

/// Ce qu'une case attend ou prend, tel que l'ecran le dit
/// ([`Session::clock_of`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CellClock {
    /// Un depart date : les noires qui restent, et celles d'une mesure et
    /// d'un temps.
    In { left: f64, qpb: f64, unit: f64 },
    /// Une prise qui court : sa mesure (la premiere = 1), combien elle en
    /// fait (0 : sans longueur), et la part prise (0..1 ; d'une prise sans
    /// longueur : de sa mesure).
    Take { bar: u32, bars: u32, t: f64 },
}

impl CellClock {
    /// Ce qui s'ecrit dans la case : des mesures tant qu'il en reste plus
    /// d'une, puis les temps (4, 3, 2, 1) ; « 3/16 » pendant la prise.
    pub fn label(&self) -> String {
        match *self {
            CellClock::In { left, qpb, unit } => {
                if left > qpb + 1e-6 {
                    format!("{} bars", (left / qpb - 1e-6).ceil())
                } else {
                    format!("{}", (left / unit.max(1e-6) - 1e-6).ceil().max(1.0))
                }
            }
            CellClock::Take { bar, bars: 0, .. } => format!("{bar}"),
            CellClock::Take { bar, bars, .. } => format!("{bar}/{bars}"),
        }
    }
}

/// Le nom et la couleur d'une scene (la gouttiere les montre).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SceneMeta {
    pub name: String,
    /// Son numero ([`crate::color_rgb`]), `None` : aucune.
    pub color: Option<u8>,
}

impl SceneMeta {
    fn is_empty(&self) -> bool {
        self.name.is_empty() && self.color.is_none()
    }
}

/// Une prise MIDI qui court, vue de l'editeur ([`Session::rec_live`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RecLive {
    pub scene: usize,
    /// La prise (la premiere d'un overdub) : une autre prise, une autre vue.
    pub id: u32,
    /// La longueur de la case (noires du clip).
    pub len: f64,
    /// Ou en est la prise dans la case (noires du clip) ; rien avant son
    /// depart (elle attend sa frontiere).
    pub pos: Option<f64>,
    /// Un overdub : les notes du clip restent.
    pub dub: bool,
    /// L'entree MIDI ecoutee (-1 : toutes).
    pub dev: i32,
}

/// Un overdub : une prise par passe sur le clip MIDI qui joue.
#[derive(Clone, Debug, PartialEq)]
pub struct Overdub {
    /// Les prises en cours ou finies pas encore fondues : (id, debut, fin).
    pub takes: Vec<(u32, i64, i64)>,
    pub stopping: bool,
    /// Le clip sur lequel on enregistre, tel qu'il jouait (une prise finie
    /// apres une releve ou un arret se fond encore dans LUI).
    pub clip: Play,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct ColRun {
    pub play: Option<Play>,
    /// Un lancement qui attend sa frontiere.
    pub next: Option<Play>,
    /// Un arret qui attend sa frontiere.
    pub stop_at: Option<i64>,
    /// Une case qui attend : le transport (Follow) ou son fichier.
    pub wait: Option<usize>,
    pub rec: Option<Take>,
    /// Une prise qui attend le transport : (scene).
    pub rec_wait: Option<usize>,
    /// Le geste qui a demande `wait` ou `rec_wait`.
    pub wait_by: u64,
    pub dub: Option<Overdub>,
    /// Un overdub demande sur une case qui ne joue pas encore : il part
    /// quand elle part (sa scene).
    pub dub_wait: Option<usize>,
    /// Les passes jouees depuis le lancement.
    pub passes: u32,
}

/// Une piste que la Session a prise a l'arrangement (comme Ableton : une
/// colonne qui joue fait taire les items de sa piste jusqu'a Back to
/// Arrangement). Ce qu'il faut pour la rendre telle qu'elle etait : son mode
/// de lanes (`I_FREEMODE`) et ce que jouait chacune de ses lanes fixes.
#[derive(Clone, Debug, PartialEq)]
pub struct Hush {
    pub track: String,
    pub mode: i32,
    pub plays: Vec<i32>,
}

impl Hush {
    /// `guid=mode:p0,p1` (ce qui s'enregistre dans le projet).
    pub fn to_text(&self) -> String {
        let plays: Vec<String> = self.plays.iter().map(|p| p.to_string()).collect();
        format!("{}={}:{}", self.track, self.mode, plays.join(","))
    }

    pub fn from_text(s: &str) -> Option<Hush> {
        let (g, rest) = s.split_once('=')?;
        let (m, p) = rest.split_once(':')?;
        if g.is_empty() {
            return None;
        }
        Some(Hush {
            track: g.to_string(),
            mode: m.parse().ok()?,
            plays: p
                .split(',')
                .filter(|x| !x.is_empty())
                .filter_map(|x| x.parse().ok())
                .collect(),
        })
    }
}

/// Une colonne : une piste.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Column {
    pub track: TrackInfo,
    /// La piste a disparu mais la colonne garde des clips.
    pub held: bool,
    pub port: u32,
    /// Le port des cases audio, s'il n'est pas `port` (la piste de son).
    pub aport: u32,
    pub motion: Motion,
    pub run: ColRun,
}

/// Ce qu'une case montre.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellState {
    Empty,
    Stopped,
    /// Attend sa frontiere.
    Queued,
    Playing,
    /// Joue, et s'arretera a la frontiere.
    Stopping,
    /// Attend le transport (Follow) ou son fichier.
    Waiting,
    /// Une prise attend sa frontiere.
    RecQueued,
    Recording,
    Overdub,
}

/// CE QUE CTRL+Z REND, le dernier d'abord.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Back {
    /// Des cases effacees ensemble (piste, scene, clip) : elles reviennent
    /// ensemble, dans les places libres.
    Cells(Vec<(String, usize, Clip)>),
    /// Un clip remplace (piste, scene, le clip) par une prise ou une copie
    /// (son numero) : il revient tant qu'elle est la.
    Under(String, usize, Clip, u64),
    /// Une scene supprimee : sa place, ses clips, son nom et sa couleur, et
    /// combien de scenes il y avait.
    Scene(usize, Vec<(String, Clip)>, Option<SceneMeta>, usize),
}

/// Combien de gestes Ctrl+Z remonte.
const BACKS: usize = 32;

/// Ce que [`Session::undo_erase`] a rendu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Undone {
    Nothing,
    Cells,
    /// Une scene : les suivantes sont redescendues.
    Scene,
}

/// Un message bref pour la barre d'etat.
#[derive(Clone, Debug, PartialEq)]
pub struct Flash(pub String);

/// Ce qu'une colonne a joue pendant Arrange Rec : de la noire `start_b` a
/// `end_b` du projet (Follow : la ligne de temps est celle du projet).
#[derive(Clone, Debug, PartialEq)]
pub struct Played {
    pub track: String,
    pub clip: Clip,
    pub from: f64,
    pub span: (f64, f64),
    pub len: f64,
    pub start_b: f64,
    pub end_b: Option<f64>,
    /// Une case audio : (debut, fin) de la region en frames de la source,
    /// son taux, la matiere qui boucle.
    pub audio: Option<(i64, i64, f64, f64, bool)>,
}

// ---------------------------------------------------------------------------
// La Session
// ---------------------------------------------------------------------------

pub struct Session {
    pub cols: Vec<Column>,
    /// Les clips, par (piste, scene).
    pub cells: HashMap<(String, usize), Clip>,
    pub scenes: usize,
    pub q: Quant,
    /// La longueur d'une prise, en mesures (0 : Free, jusqu'au second clic).
    pub rec_bars: u32,
    /// Le decompte avant une prise, en mesures (0 : la prochaine mesure).
    pub in_bars: u32,
    /// Le decompte s'entend.
    pub click: bool,
    /// Les noires d'un temps (1 en x/4, 0,5 en x/8) : un clic par temps.
    pub unit: f64,
    /// Les clics deja postes : (le frame de leur temps, leur voix).
    clicks: Vec<(i64, u32)>,
    /// Les gestes de lancement (une scene en est un), et celui en cours.
    gestures: u64,
    by: u64,
    /// Ce qui jouait en dernier, par le numero des clips : ce que Space
    /// relance.
    kept: Vec<u64>,
    pub clock: ClockMode,
    pub tl: Timeline,
    /// La case choisie (clavier).
    pub sel: (usize, usize),
    pub next_id: u64,
    /// Ce que Ctrl+Z rend, le dernier a la fin.
    pub(crate) back: Vec<Back>,
    /// La selection multiple (Ctrl+clic, Shift+clic) ; vide : la case
    /// choisie seule (`sel`, qui reste l'ancre).
    pub selection: Vec<(usize, usize)>,
    /// Le presse-papiers : (colonne, scene) relatives au coin haut-gauche.
    pub clipboard: Vec<(usize, usize, Clip)>,
    /// Les ports deja donnes : port -> piste.
    slots: Vec<Option<String>>,
    pub flash: Option<Flash>,
    /// Un compteur qui monte a chaque changement a enregistrer.
    pub dirty: u64,
    rng: u64,
    /// Les noires par minute de la ligne de temps (pour l'affichage).
    pub bpm: f64,
    /// Le frame du moteur au dernier battement.
    pub now_seen: i64,
    /// Les suites de lecture lues avant les colonnes.
    pub pending_motion: Option<String>,
    /// Des prises arretees dont personne ne veut : rendues au moteur des
    /// qu'elles sont finies (sinon elles s'y accumulent). (id, MIDI ?)
    orphans: Vec<(u32, bool)>,
    /// Arrange Rec : ce qui joue s'ecrit dans l'arrangement a l'arret du
    /// transport.
    pub arr_rec: bool,
    pub arr_log: Vec<Played>,
    /// Les pistes prises a l'arrangement (rendues par Back to Arrangement).
    pub hushed: Vec<Hush>,
    /// Back to Arrangement demande : chaque piste est rendue quand sa
    /// colonne s'est tue (a la frontiere de l'arret).
    pub returning: bool,
    /// Le nom et la couleur des scenes qui en ont.
    pub scene_meta: HashMap<usize, SceneMeta>,
}

/// Au moins tant de scenes, et une rangee vide sous la derniere pleine.
pub const MIN_SCENES: usize = 8;

impl Default for Session {
    fn default() -> Session {
        Session::new()
    }
}

impl Session {
    pub fn new() -> Session {
        Session {
            cols: Vec::new(),
            cells: HashMap::new(),
            scenes: MIN_SCENES,
            q: Quant::Bar,
            rec_bars: 1,
            in_bars: 0,
            click: true,
            unit: 1.0,
            clicks: Vec::new(),
            gestures: 0,
            by: 0,
            kept: Vec::new(),
            clock: ClockMode::Free,
            tl: Timeline::default(),
            sel: (0, 0),
            next_id: 1_000_001,
            back: Vec::new(),
            selection: Vec::new(),
            clipboard: Vec::new(),
            slots: Vec::new(),
            flash: None,
            dirty: 0,
            rng: 0x2545_F491_4F6C_DD1D,
            bpm: 120.0,
            now_seen: 0,
            pending_motion: None,
            arr_rec: false,
            arr_log: Vec::new(),
            orphans: Vec::new(),
            hushed: Vec::new(),
            returning: false,
            scene_meta: HashMap::new(),
        }
    }

    pub fn fresh_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn say(&mut self, s: impl Into<String>) {
        self.flash = Some(Flash(s.into()));
    }

    fn touch(&mut self) {
        self.dirty += 1;
        self.fit_scenes();
    }

    /// Le nombre de scenes : au moins 8, et une rangee vide en bas.
    pub fn fit_scenes(&mut self) {
        let last = self
            .cells
            .keys()
            .map(|k| k.1 + 1)
            .chain(self.scene_meta.keys().map(|s| s + 1))
            .max()
            .unwrap_or(0);
        self.scenes = self.scenes.max(MIN_SCENES).max(last + 1);
    }

    pub fn clip(&self, col: usize, scene: usize) -> Option<&Clip> {
        let c = self.cols.get(col)?;
        self.cells.get(&(c.track.guid.clone(), scene))
    }

    pub fn clip_mut(&mut self, col: usize, scene: usize) -> Option<&mut Clip> {
        let g = self.cols.get(col)?.track.guid.clone();
        self.cells.get_mut(&(g, scene))
    }

    pub fn col_of(&self, guid: &str) -> Option<usize> {
        self.cols.iter().position(|c| c.track.guid == guid)
    }

    /// Les noires d'une mesure du projet.
    pub fn qpb(&self) -> f64 {
        self.tl.qpb
    }

    // -----------------------------------------------------------------------
    // Les colonnes suivent les pistes
    // -----------------------------------------------------------------------

    /// Les pistes du projet, dans leur ordre. Une colonne garde ce qui joue
    /// d'une relecture a l'autre ; une piste disparue qui porte des clips
    /// reste, « tenue », a la fin.
    pub fn set_tracks(&mut self, e: &mut dyn Engine, tracks: Vec<TrackInfo>) {
        let mut old: Vec<Column> = std::mem::take(&mut self.cols);
        let mut cols = Vec::with_capacity(tracks.len());
        for t in tracks {
            let c = match old.iter().position(|c| c.track.guid == t.guid) {
                Some(i) => {
                    let mut c = old.swap_remove(i);
                    c.track = t;
                    c.held = false;
                    c
                }
                None => Column {
                    track: t,
                    ..Default::default()
                },
            };
            cols.push(c);
        }
        // Les pistes disparues : leurs voix se taisent, leurs prises sont
        // rendues ; leurs clips restent.
        for mut c in old {
            self.silence(e, &mut c);
            if let Some(t) = c.run.rec.take() {
                let now = e.now();
                if t.midi {
                    e.midi_rec_stop(t.id, now);
                } else {
                    e.audio_rec_stop(t.id, now);
                }
                self.orphans.push((t.id, t.midi));
            }
            if self.arr_rec {
                let b = self.tl.beat(e.now());
                close_played(&mut self.arr_log, &c.track.guid, b);
            }
            if self.cells.keys().any(|k| k.0 == c.track.guid) {
                c.held = true;
                c.run = ColRun::default();
                cols.push(c);
            } else if let Some(s) = self
                .slots
                .iter_mut()
                .find(|s| s.as_deref() == Some(&c.track.guid))
            {
                *s = None;
            }
        }
        // Les colonnes tenues dont la piste n'est plus la, a la fin.
        let held: Vec<String> = self
            .cells
            .keys()
            .map(|k| k.0.clone())
            .filter(|g| !cols.iter().any(|c: &Column| &c.track.guid == g))
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        for g in held {
            cols.push(Column {
                track: TrackInfo {
                    guid: g,
                    ..Default::default()
                },
                held: true,
                ..Default::default()
            });
        }
        self.cols = cols;
        for i in 0..self.cols.len() {
            if self.cols[i].held {
                continue;
            }
            let g = self.cols[i].track.guid.clone();
            let p = self.port_for(e, &g);
            self.cols[i].port = p;
            let sound = self.cols[i].track.sound.clone();
            self.cols[i].aport = match sound {
                Some(sg) => self.port_for(e, &sg),
                None => 0,
            };
        }
        if self.sel.0 >= self.cols.len() {
            self.sel.0 = self.cols.len().saturating_sub(1);
        }
    }

    /// Le port des cases audio d'une colonne : sa piste de son si elle en a
    /// une (une piste a instrument avalerait le son), sinon le sien.
    pub fn audio_port(&self, col: usize) -> u32 {
        self.cols
            .get(col)
            .map_or(0, |c| if c.aport != 0 { c.aport } else { c.port })
    }

    /// Le port d'une piste : le meme tant que la piste vit ; 0 = aucun.
    fn port_for(&mut self, e: &mut dyn Engine, guid: &str) -> u32 {
        let n = e.ports().max(2) as usize;
        if self.slots.len() < n {
            self.slots.resize(n, None);
        }
        if let Some(p) = self.slots.iter().position(|s| s.as_deref() == Some(guid)) {
            return p as u32;
        }
        // Le port 0 est celui du navigateur, le dernier celui du decompte
        // (jamais mis dans une piste).
        if let Some(p) = (1..n - 1).find(|&p| self.slots[p].is_none()) {
            self.slots[p] = Some(guid.to_string());
            e.route(p as u32, guid);
            return p as u32;
        }
        0
    }

    /// Les voix et la lane d'une colonne, coupees tout de suite.
    fn silence(&self, e: &mut dyn Engine, c: &mut Column) {
        if c.port == 0 {
            return;
        }
        let now = e.now();
        e.lane_cancel(c.port);
        e.lane_stop(c.port, now);
        for p in [c.run.play.take(), c.run.next.take()].into_iter().flatten() {
            if let Some(v) = p.voice {
                e.voice_stop(v, None, 0.005);
            }
            if let Some(v) = p.audio.and_then(|a| a.prev) {
                e.voice_stop(v, None, 0.005);
            }
        }
        c.run.stop_at = None;
    }

    /// Coupe une colonne tout de suite (et ferme ce qu'Arrange Rec en
    /// notait).
    fn cut_col(&mut self, e: &mut dyn Engine, i: usize) {
        if self.arr_rec {
            let b = self.tl.beat(e.now());
            let g = self.cols[i].track.guid.clone();
            close_played(&mut self.arr_log, &g, b);
        }
        let mut c = std::mem::take(&mut self.cols[i]);
        self.silence(e, &mut c);
        self.cols[i] = c;
    }

    /// Une prise arretee : ses messages ou son clip seront rendus au moteur.
    fn orphan(&mut self, id: u32, midi: bool) {
        if id != 0 {
            self.orphans.push((id, midi));
        }
    }

    // -----------------------------------------------------------------------
    // Le temps
    // -----------------------------------------------------------------------

    /// La ligne de temps de REAPER (a chaque battement) : le frame du
    /// moteur MAINTENANT, la noire du projet a ce frame, les frames par
    /// noire, les noires par mesure, le transport joue. En Free, seuls le
    /// tempo et la signature comptent.
    pub fn sync_clock(
        &mut self,
        e: &mut dyn Engine,
        now: i64,
        qn: f64,
        fpb: f64,
        qpb: f64,
        playing: bool,
    ) {
        let fpb = if fpb.is_finite() && fpb > 1.0 {
            fpb
        } else {
            self.tl.fpb
        };
        self.bpm = 60.0 * e.srate().max(1.0) / fpb;
        self.tl.qpb = if qpb > 0.0 { qpb } else { 4.0 };
        match self.clock {
            ClockMode::Follow => {
                let was = self.tl.running;
                let changed = (fpb - self.tl.fpb).abs() > 1e-6;
                let old_fpb = self.tl.fpb;
                // Le transport a saute (un deplacement, la boucle de REAPER) :
                // ce qui joue se recale sur la nouvelle position.
                let jumped = was && playing && (self.tl.beat(now) - qn).abs() > 0.05;
                // La derniere noire jouee : a l'arret, REAPER rend le curseur
                // la ou la lecture est partie.
                let last_b = self.tl.beat(now);
                self.tl.f0 = now;
                self.tl.b0 = qn;
                self.tl.fpb = fpb;
                self.tl.running = playing;
                if changed && playing {
                    self.retime(e, now, old_fpb);
                }
                if jumped {
                    self.resync(e, now, last_b);
                }
                if playing && !was {
                    self.start_waiting(e);
                }
                if !playing && was {
                    self.transport_stopped(e, last_b);
                }
            }
            ClockMode::Free => {
                if (fpb - self.tl.fpb).abs() > 1e-6 {
                    // Re-ancre la ou l'on est : rien ne saute.
                    let old_fpb = self.tl.fpb;
                    if self.tl.running {
                        let b = self.tl.beat(now);
                        self.tl.f0 = now;
                        self.tl.b0 = b;
                    }
                    self.tl.fpb = fpb;
                    if self.tl.running {
                        self.retime(e, now, old_fpb);
                    }
                }
            }
        }
    }

    /// Un autre tempo : chaque lane qui joue suit, les cases audio prennent
    /// leur nouveau taux.
    /// Un autre tempo : ce qui joue se re-ancre la ou il en est (ses fins de
    /// passe se comptent au nouveau tempo), chaque lane suit, les cases
    /// audio prennent leur nouveau taux ; un lancement qui attendait est vise
    /// de nouveau (sa frontiere n'est plus au meme frame).
    fn retime(&mut self, e: &mut dyn Engine, now: i64, old_fpb: f64) {
        let fpb = self.tl.fpb;
        let srate = e.srate();
        let tl = self.tl;
        let big = ((fpb - old_fpb) / old_fpb.max(1.0)).abs() > 1e-3;
        let mut pending = Vec::new();
        for (i, c) in self.cols.iter_mut().enumerate() {
            let port = c.port;
            if let Some(p) = c.run.play.as_mut() {
                if now > p.start_f && old_fpb > 1.0 {
                    let u = (now - p.start_f) as f64 / old_fpb;
                    p.from = crate::clip_pos(p.span, p.len, p.from, u);
                    p.start_f = now;
                    p.start_b = tl.beat(now);
                }
                let np = next_pass_end(p, fpb, now + 1);
                let pass_s = p.len * fpb / srate.max(1.0);
                match (&mut p.audio, p.voice) {
                    (Some(a), Some(v)) => {
                        if let Some(r) = rate_for_pass(a, pass_s) {
                            a.rate = r;
                            e.voice_rate(v, r);
                        }
                        if a.next_pass > i64::MIN {
                            a.next_pass = np;
                        }
                    }
                    _ => e.lane_rate(port, fpb, now),
                }
            }
            if let Some(n) = c.run.next.as_ref() {
                if big {
                    pending.push((i, n.scene));
                } else if n.audio.is_none() {
                    // Apres le lancement, au meme frame : il prend le tempo.
                    e.lane_rate(port, fpb, n.start_f);
                }
            }
        }
        for (i, scene) in pending {
            self.aim_again(e, i, scene);
        }
        // Une prise qui attend garde sa mesure : elle n'est plus au meme
        // frame.
        if big {
            for i in 0..self.cols.len() {
                if let Some(t) = self.waiting_take(i, now) {
                    self.by = t.by;
                    self.arm(e, i, t.scene, t.start_b, t.count);
                }
            }
        }
    }

    /// Un lancement qui attendait, vise de nouveau (le meme geste).
    fn aim_again(&mut self, e: &mut dyn Engine, col: usize, scene: usize) {
        self.by = self.cols[col].run.next.as_ref().map_or(self.by, |n| n.by);
        self.cancel_next(e, col);
        self.launch(e, col, scene);
    }

    /// La prise d'une colonne, tant qu'elle n'est pas partie.
    fn waiting_take(&self, col: usize, now: i64) -> Option<Take> {
        self.cols
            .get(col)?
            .run
            .rec
            .as_ref()
            .filter(|t| t.start_f > now && !t.closing)
            .cloned()
    }

    /// Apres un saut du transport : chaque clip qui joue reprend la ou il en
    /// serait s'il avait joue depuis son lancement jusqu'a la nouvelle
    /// position (un saut en arriere de son lancement : modulo sa boucle).
    fn resync(&mut self, e: &mut dyn Engine, now: i64, last_b: f64) {
        let lat = self.lat(e);
        let at = now + lat;
        let b = self.tl.beat(at);
        let fpb = self.tl.fpb;
        let srate = e.srate().max(1.0);
        let qpb = self.tl.qpb;
        // Un lancement qui attendait sa frontiere : visee de nouveau sur la
        // nouvelle position.
        let pending: Vec<(usize, usize)> = self
            .cols
            .iter()
            .enumerate()
            .filter_map(|(i, c)| c.run.next.as_ref().map(|n| (i, n.scene)))
            .collect();
        for (i, scene) in pending {
            self.aim_again(e, i, scene);
        }
        // Une prise qui attendait : il lui restait R noires, elle part a la
        // premiere mesure qui les laisse (le decompte ne recommence pas :
        // une boucle de l'arrangement plus courte que lui ne finirait
        // jamais).
        let here = self.tl.beat(now);
        let takes: Vec<(usize, Take)> = (0..self.cols.len())
            .filter_map(|i| self.waiting_take(i, now).map(|t| (i, t)))
            .collect();
        for (i, t) in takes {
            self.by = t.by;
            let sb = Timeline::entry(here + t.start_b - last_b - 0.25, qpb, 0);
            self.arm(e, i, t.scene, sb, t.count);
        }
        for i in 0..self.cols.len() {
            let port = self.cols[i].port;
            let guid = self.cols[i].track.guid.clone();
            let run = &mut self.cols[i].run;
            if run.next.is_some() || run.stop_at.is_some() {
                continue;
            }
            let Some(p) = run.play.as_mut() else { continue };
            let span = (p.span.1 - p.span.0).max(1e-9);
            let mut u = b - p.start_b;
            if u < 0.0 {
                u = u.rem_euclid(span);
            }
            let pos = crate::clip_pos(p.span, p.len, p.from, u);
            // Arrange Rec : ce qui jouait avant le saut se ferme la ; la
            // suite s'ecrit a la nouvelle position, d'ou elle reprend.
            if self.arr_rec {
                let open = self
                    .arr_log
                    .iter()
                    .rev()
                    .find(|x| x.track == guid && x.end_b.is_none())
                    .cloned();
                close_played(&mut self.arr_log, &guid, last_b);
                if let Some(mut x) = open {
                    x.from = pos;
                    x.start_b = b;
                    x.end_b = None;
                    self.arr_log.push(x);
                }
            }
            match (&p.audio, p.voice) {
                (Some(a), Some(v)) => {
                    let f = a.start as f64 + (pos - p.span.0) * fpb * a.rate * a.src.srate / srate;
                    e.voice_seek(v, f);
                }
                _ => {
                    if let Some(c) = self.cells.get(&(guid, p.scene)) {
                        e.lane_play(port, &lane_clip(c, qpb), pos, fpb, at);
                    }
                }
            }
            p.start_f = at;
            p.start_b = b;
            p.from = pos;
        }
    }

    /// Le temps n'est plus a l'arret : demarre-t-il ici, a la noire `zero` ?
    /// (Free)
    fn ensure_running(&mut self, now: i64, lat: i64, zero: f64) -> bool {
        if self.tl.running {
            return true;
        }
        match self.clock {
            ClockMode::Free => {
                self.tl.f0 = now + lat;
                self.tl.b0 = zero;
                self.tl.running = true;
                true
            }
            ClockMode::Follow => false,
        }
    }

    /// La noire ou l'horloge libre part pour ce clip : zero ; pour un clip
    /// en Phase lock pris ailleurs qu'a une mesure ronde, une noire ou il
    /// est a son debut (dans le silence, il n'y a rien sur quoi le caler).
    fn zero_for(&self, clip: &Clip) -> f64 {
        if !clip.phase_lock || clip.phase <= 1e-6 {
            return 0.0;
        }
        let (a, b) = clip.span(self.tl.qpb);
        let on = |b: f64, q: f64| q <= 0.0 || (b / q - (b / q).round()).abs() < 1e-6;
        let q = self.q.beats(self.tl.qpb);
        (0..64)
            .map(|k| clip.phase + k as f64 * (b - a).max(1e-9))
            .find(|&b| on(b, self.tl.qpb) && on(b, q))
            .unwrap_or(0.0)
    }

    /// Un geste de lancement commence : tout ce qu'il lance porte son
    /// numero.
    fn begin(&mut self) {
        self.by = self.stamp();
    }

    /// Combien de gestes jusqu'ici.
    pub fn gestures(&self) -> u64 {
        self.gestures
    }

    /// Le numero d'un geste neuf (le transport de REAPER se range parmi eux
    /// quand il part).
    pub fn stamp(&mut self) -> u64 {
        self.gestures += 1;
        self.gestures
    }

    fn lat(&self, e: &dyn Engine) -> i64 {
        (LATENCY_S * e.srate().max(1.0)) as i64
    }

    /// Plus rien ne joue ni n'attend : l'horloge libre s'arrete (le prochain
    /// lancement part tout de suite).
    fn idle_check(&mut self) {
        if self.clock == ClockMode::Free
            && self.cols.iter().all(|c| {
                c.run.play.is_none()
                    && c.run.next.is_none()
                    && c.run.rec.is_none()
                    && c.run.wait.is_none()
                    && c.run.rec_wait.is_none()
            })
        {
            self.tl.running = false;
        }
    }

    // -----------------------------------------------------------------------
    // Lancer, arreter
    // -----------------------------------------------------------------------

    /// Le geste sur une case : la lancer ; recliquee pendant qu'elle attend,
    /// l'annuler ; recliquee pendant qu'elle joue, l'arreter a la frontiere.
    pub fn click(&mut self, e: &mut dyn Engine, col: usize, scene: usize) {
        // Une frontiere passee depuis le dernier battement : constatee
        // d'abord (sinon on annulerait ce qui joue deja).
        let now = e.now();
        self.promote(e, col, now);
        let Some(c) = self.cols.get(col) else { return };
        if c.run.next.as_ref().is_some_and(|p| p.scene == scene) || c.run.wait == Some(scene) {
            self.cancel_next(e, col);
            self.say("Launch cancelled");
            return;
        }
        if c.run.play.as_ref().is_some_and(|p| p.scene == scene) && c.run.stop_at.is_none() {
            self.stop_col(e, col);
            return;
        }
        self.begin();
        self.launch(e, col, scene);
    }

    /// Lance une case a la prochaine frontiere de Q (une case qui joue deja
    /// n'est pas relancee).
    pub fn launch(&mut self, e: &mut dyn Engine, col: usize, scene: usize) -> bool {
        let Some(c) = self.cols.get(col) else {
            return false;
        };
        if c.held || c.port == 0 {
            self.say("This column has no track");
            return false;
        }
        let Some(clip) = self.cells.get(&(c.track.guid.clone(), scene)).cloned() else {
            return false;
        };
        if clip.is_empty() {
            self.say("Nothing to play in this clip");
            return false;
        }
        if clip.is_midi() && !e.has_lanes() {
            self.say("MIDI clips need REAPER to restart (new loader)");
            return false;
        }
        // Deja la, sans arret prevu : rien a faire (une scene relancee ne
        // l'arrete pas).
        if c.run.play.as_ref().is_some_and(|p| p.scene == scene)
            && c.run.stop_at.is_none()
            && c.run.next.is_none()
        {
            let by = self.by;
            if let Some(p) = self.cols[col].run.play.as_mut() {
                p.by = by;
            }
            return true;
        }
        let now = e.now();
        let lat = self.lat(e);
        let zero = self.zero_for(&clip);
        if !self.ensure_running(now, lat, zero) {
            self.cancel_next(e, col);
            self.cols[col].run.wait = Some(scene);
            self.cols[col].run.wait_by = self.by;
            return true;
        }
        let q = self.q.beats(self.tl.qpb);
        let (tb, tf) = self.tl.target(now, q, lat);
        self.launch_at(e, col, scene, clip, tb, tf)
    }

    /// Programme `clip` dans la colonne a la frontiere (tb, tf).
    fn launch_at(
        &mut self,
        e: &mut dyn Engine,
        col: usize,
        scene: usize,
        mut clip: Clip,
        tb: f64,
        tf: i64,
    ) -> bool {
        let now = e.now();
        let lat = self.lat(e);
        self.cancel_next(e, col);
        let port = self.cols[col].port;
        let vport = self.audio_port(col);
        let qpb = self.tl.qpb;
        let fpb = self.tl.fpb;
        let srate = e.srate().max(1.0);
        let mut play = Play {
            scene,
            clip: clip.id,
            start_f: tf,
            start_b: tb,
            from: 0.0,
            span: clip.span(qpb),
            len: clip.len_beats(qpb),
            voice: None,
            audio: None,
            motion_for: i64::MIN,
            by: self.by,
        };
        match &clip.kind {
            Kind::Midi(_) => {
                let lc = lane_clip(&clip, qpb);
                play.from = if clip.phase_lock {
                    let (a, b) = play.span;
                    a + (tb - clip.phase - a).rem_euclid((b - a).max(1e-9))
                } else {
                    play.span.0
                };
                if !e.lane_play(port, &lc, play.from, fpb, tf) {
                    self.say("The engine refused the clip");
                    return false;
                }
                // Une case audio qui jouait se tait a la frontiere.
                if let Some(v) = self.cols[col].run.play.as_ref().and_then(|p| p.voice) {
                    e.voice_stop(v, Some(tf), 0.005);
                }
            }
            Kind::Audio(a) => {
                let src = match e.audio_src(&a.path) {
                    None => {
                        self.cols[col].run.wait = Some(scene);
                        self.cols[col].run.wait_by = self.by;
                        return true;
                    }
                    Some(Err(err)) => {
                        self.say(format!("Cannot play {}: {err}", clip.name));
                        return false;
                    }
                    Some(Ok(s)) => s,
                };
                let (bpm, why) = source_tempo(&clip, &src, qpb, self.bpm);
                let _ = why;
                let region_s = region_seconds(a, &src);
                let mut rate = match (a.tempo, bpm) {
                    (TempoMode::None, _) | (_, None) => 1.0,
                    (_, Some(b)) => self.bpm / b,
                };
                // La passe : la plus courte longueur qui contient la region.
                if clip.bars <= 0.0 {
                    let region_beats = region_s / rate * self.bpm / 60.0;
                    clip.bars = bars_for(region_beats, clip.qpb(qpb));
                    if let Some(c) = self.clip_mut(col, scene) {
                        c.bars = clip.bars;
                    }
                    self.touch();
                }
                play.len = clip.len_beats(qpb);
                play.span = (0.0, play.len);
                let pass_s = play.len * fpb / srate;
                let mut ap = AudioPlay {
                    src: src.clone(),
                    start: (a.offs * src.srate) as i64,
                    end: if a.len > 0.0 {
                        ((a.offs + a.len) * src.srate) as i64
                    } else {
                        src.frames
                    },
                    looped: a.looped,
                    gain: a.gain,
                    rate,
                    next_pass: i64::MIN,
                    prev: None,
                    bake: None,
                };
                if a.tempo != TempoMode::None {
                    if let Some(r) = rate_for_pass(&ap, pass_s) {
                        rate = r;
                        ap.rate = r;
                    }
                }
                // Etiree : la version cuite si elle est prete ; sinon la case
                // change de hauteur le temps d'une passe.
                if a.tempo == TempoMode::Stretch && (rate - 1.0).abs() > 1e-4 {
                    match e.stretched(&src, ap.start, ap.end, rate) {
                        Some(st) => {
                            ap.src = st.clone();
                            ap.start = 0;
                            ap.end = st.frames;
                            ap.rate = 1.0;
                            rate = 1.0;
                        }
                        None => ap.bake = Some(rate),
                    }
                }
                // Un lancement tardif (dans la tolerance) entre en phase.
                let late = (now + lat - tf).max(0);
                let start = ap.start + (late as f64 * rate * ap.src.srate / srate) as i64;
                let at = tf.max(now + lat);
                let v = e.voice_play(
                    vport,
                    &ap.src.clone(),
                    start.min(ap.end - 1).max(0),
                    ap.end,
                    ap.looped,
                    ap.gain,
                    rate,
                    at,
                );
                let Some(v) = v else {
                    self.say("The engine refused the sound");
                    return false;
                };
                play.voice = Some(v);
                if !ap.looped {
                    ap.next_pass = tf + (play.len * fpb).round() as i64;
                }
                play.audio = Some(ap);
                // Ce qui jouait se tait a la frontiere.
                let old = self.cols[col]
                    .run
                    .play
                    .as_ref()
                    .map(|p| (p.voice, p.audio.is_some()));
                match old {
                    Some((Some(ov), _)) => e.voice_stop(ov, Some(tf), 0.005),
                    Some((None, false)) => {
                        e.lane_stop(port, tf);
                    }
                    _ => {}
                }
            }
        }
        // La case precedente d'un one-shot sonne peut-etre encore : elle
        // aussi se tait a la frontiere.
        if let Some(pv) = self.cols[col]
            .run
            .play
            .as_ref()
            .and_then(|p| p.audio.as_ref())
            .and_then(|a| a.prev)
        {
            e.voice_stop(pv, Some(tf), 0.005);
        }
        // Un overdub sur ce qui jouait : sa derniere prise finit a la releve.
        if let Some(d) = self.cols[col].run.dub.as_mut() {
            d.stopping = true;
            if let Some((id, _, end)) = d.takes.last_mut() {
                if *end > tf {
                    *end = tf.max(now);
                    e.midi_rec_stop(*id, *end);
                }
            }
        }
        let run = &mut self.cols[col].run;
        run.wait = None;
        run.next = Some(play);
        true
    }

    /// Retire ce qui attend sa frontiere dans la colonne : un lancement (sa
    /// voix s'annule, la lane l'oublie) et un arret. Ce qui joue continue.
    fn cancel_next(&mut self, e: &mut dyn Engine, col: usize) {
        let Some(c) = self.cols.get_mut(col) else {
            return;
        };
        c.run.wait = None;
        let had = c.run.next.is_some() || c.run.stop_at.is_some();
        if let Some(n) = c.run.next.take() {
            if let Some(v) = n.voice {
                e.voice_stop(v, None, 0.0);
            }
        }
        if had && c.port != 0 {
            e.lane_cancel(c.port);
            if let Some(p) = &c.run.play {
                if let Some(v) = p.voice {
                    e.voice_keep(v);
                }
                if let Some(pv) = p.audio.as_ref().and_then(|a| a.prev) {
                    e.voice_keep(pv);
                }
            }
        }
        c.run.stop_at = None;
    }

    /// Arrete une colonne a la prochaine frontiere de Q (tout de suite si le
    /// temps ne bat pas).
    pub fn stop_col(&mut self, e: &mut dyn Engine, col: usize) {
        let now = e.now();
        let lat = self.lat(e);
        self.cancel_next(e, col);
        let Some(c) = self.cols.get_mut(col) else {
            return;
        };
        if c.run.play.is_none() {
            return;
        }
        // Un arret n'a pas de tolerance : la prochaine frontiere.
        let at = if self.tl.running {
            let q = self.q.beats(self.tl.qpb);
            self.tl.next_after(now, q, lat)
        } else {
            now
        };
        self.stop_at_frame(e, col, at);
    }

    /// Arrete toutes les colonnes a la frontiere ; une prise qui attend
    /// encore s'annule (son decompte aussi).
    pub fn stop_all(&mut self, e: &mut dyn Engine) {
        let now = e.now();
        for i in 0..self.cols.len() {
            if let Some(t) = self.waiting_take(i, now) {
                self.drop_take(e, &t, now);
                self.cols[i].run.rec = None;
            }
            self.stop_col(e, i);
            self.cols[i].run.wait = None;
            self.cols[i].run.rec_wait = None;
        }
        self.tick_clicks(e);
    }

    /// Tout coupe, tout de suite : voix, lanes, prises, attentes.
    pub fn panic(&mut self, e: &mut dyn Engine) {
        let now = e.now();
        for i in 0..self.cols.len() {
            self.cut_col(e, i);
            let mut c = std::mem::take(&mut self.cols[i]);
            if let Some(t) = c.run.rec.take() {
                if t.midi {
                    e.midi_rec_stop(t.id, now);
                } else {
                    e.audio_rec_stop(t.id, now);
                }
                self.orphan(t.id, t.midi);
            }
            if let Some(d) = c.run.dub.take() {
                for (id, _, end) in d.takes {
                    if end > now {
                        e.midi_rec_stop(id, now);
                    }
                    self.orphan(id, true);
                }
            }
            c.run = ColRun::default();
            self.cols[i] = c;
        }
        self.tl.running = self.clock == ClockMode::Follow && self.tl.running;
        self.idle_check();
        self.tick_clicks(e);
    }

    /// Lance une scene : chaque colonne qui y a un clip le lance, les
    /// autres s'arretent (`keep_others` : elles continuent).
    pub fn launch_scene(&mut self, e: &mut dyn Engine, scene: usize, keep_others: bool) {
        self.begin();
        for i in 0..self.cols.len() {
            if self.cols[i].held {
                continue;
            }
            let has = self.clip(i, scene).is_some_and(|c| !c.is_empty());
            if has {
                self.launch(e, i, scene);
            } else if !keep_others {
                self.stop_col(e, i);
            }
        }
    }

    // -----------------------------------------------------------------------
    // Les prises
    // -----------------------------------------------------------------------

    /// La longueur d'une prise, telle qu'elle s'ecrit : « 16 », « Free ».
    pub fn rec_label(&self) -> String {
        match self.rec_bars {
            0 => "Free".into(),
            n => n.to_string(),
        }
    }

    /// Une prise dans une case d'une colonne armee. Deux reglages, sans lien :
    /// In, combien de mesures avant qu'elle parte ([`Timeline::entry`] ; tout
    /// de suite si rien ne joue et In = 0) ; Rec, combien elle en dure
    /// (0 : jusqu'au second clic). Puis le clip tourne.
    pub fn record(&mut self, e: &mut dyn Engine, col: usize, scene: usize) -> bool {
        let Some(c) = self.cols.get(col) else {
            return false;
        };
        if c.held || c.port == 0 {
            return false;
        }
        if c.run.rec.is_some() || c.run.rec_wait.is_some() {
            return self.stop_rec(e, col);
        }
        let midi = match c.track.input {
            Input::Midi(_) => true,
            Input::Audio(..) => false,
            Input::None => {
                self.say("This track has no input");
                return false;
            }
        };
        if midi && !e.has_lanes() {
            self.say("MIDI takes need REAPER to restart (new loader)");
            return false;
        }
        self.begin();
        let now = e.now();
        let lat = self.lat(e);
        if !self.ensure_running(now, lat, 0.0) {
            self.cols[col].run.rec_wait = Some(scene);
            self.cols[col].run.wait_by = self.by;
            return true;
        }
        let from = self.tl.beat(now + lat);
        self.record_from(e, col, scene, from)
    }

    /// Une prise dont le decompte se compte de la noire `from`.
    fn record_from(&mut self, e: &mut dyn Engine, col: usize, scene: usize, from: f64) -> bool {
        // Un decompte deja en cours : elles partent ensemble (deux pistes
        // armees l'une apres l'autre, un seul decompte).
        let same = self
            .cols
            .iter()
            .filter_map(|c| c.run.rec.as_ref())
            .filter(|t| t.count > 0 && !t.closing && t.start_b > from + 1e-6)
            .map(|t| t.start_b)
            .min_by(f64::total_cmp);
        let count = self.in_bars;
        let sb = match same {
            Some(b) if count > 0 => b,
            _ => Timeline::entry(from, self.tl.qpb, count),
        };
        let ok = self.arm(e, col, scene, sb, count);
        self.tick_clicks(e);
        ok
    }

    /// Demande au moteur la prise qui part a la noire `sb` (celle que la
    /// colonne attendait s'oublie).
    fn arm(&mut self, e: &mut dyn Engine, col: usize, scene: usize, sb: f64, count: u32) -> bool {
        let Some(c) = self.cols.get(col) else {
            return false;
        };
        let input = c.track.input;
        let now = e.now();
        let lat = self.lat(e);
        let qpb = self.tl.qpb;
        // Une prise ne commence jamais dans le passe : la mesure suivante.
        let mut sb = sb;
        let mut sf = self.tl.frame(sb);
        if sf < now + lat {
            sb = Timeline::entry(self.tl.beat(now + lat), qpb, 0);
            sf = self.tl.frame(sb);
        }
        let midi = matches!(input, Input::Midi(_));
        let room = if midi {
            MIDI_MAX_BARS
        } else {
            (e.take_max() as f64 / (qpb * self.tl.fpb)).floor().max(1.0)
        };
        let open = self.rec_bars == 0;
        let bars = if open {
            room
        } else {
            (self.rec_bars as f64).min(room)
        };
        if !open && bars < self.rec_bars as f64 {
            self.say(format!("Longest audio take here: {bars} bars"));
        }
        let beats = bars.min(MIDI_MAX_BARS) * qpb;
        let ef = self.tl.frame(sb + beats);
        // L'arret deja demande a ce qui joue ici (pas celui que la prise
        // d'avant avait pose a son depart).
        let run = &self.cols[col].run;
        let aimed = run.rec.as_ref().map(|t| t.start_f);
        let old_stop = run.stop_at.filter(|s| Some(*s) != aimed);
        // Celle qu'elle remplace (visee de nouveau apres un tempo, un saut).
        if let Some(t) = self.cols[col].run.rec.take() {
            self.drop_take(e, &t, now);
        }
        let id = match input {
            Input::Midi(dev) => {
                let id = e.midi_rec_start(dev, sf);
                e.midi_rec_stop(id, ef);
                id
            }
            Input::Audio(a, b) => {
                let id = e.audio_rec_start(a, b, sf);
                e.audio_rec_stop(id, ef);
                id
            }
            Input::None => 0,
        };
        if id == 0 {
            self.say("The engine refused the take");
            return false;
        }
        // Ce qui jouait dans la colonne s'arrete au debut de la prise (la
        // meme frontiere : pas de silence entre les deux), ou avant, si on le
        // lui avait deja demande.
        self.cancel_next(e, col);
        let at = old_stop.map_or(sf, |s| s.min(sf));
        let c = &mut self.cols[col];
        if let Some(p) = &c.run.play {
            match p.voice {
                Some(v) => e.voice_stop(v, Some(at), 0.005),
                None => {
                    e.lane_stop(c.port, at);
                }
            }
            c.run.stop_at = Some(at);
        }
        c.run.rec = Some(Take {
            scene,
            midi,
            id,
            start_f: sf,
            start_b: sb,
            end_f: ef,
            beats,
            cut: false,
            open,
            closing: false,
            count,
            quiet: false,
            by: self.by,
        });
        true
    }

    /// Une prise dont personne ne veut plus.
    fn drop_take(&mut self, e: &mut dyn Engine, t: &Take, now: i64) {
        if t.midi {
            e.midi_rec_stop(t.id, now);
        } else {
            e.audio_rec_stop(t.id, now);
        }
        self.orphan(t.id, t.midi);
    }

    /// Recliquee : une prise qui attend s'annule ; une prise qui court finit
    /// a la mesure (celle du dessus ; un clic juste apres la barre compte
    /// pour elle, comme un lancement). Le MIDI rend la main tout de suite ;
    /// l'audio prend sa mesure jusqu'au bout, sinon la boucle serait plus
    /// courte que sa grille.
    pub fn stop_rec(&mut self, e: &mut dyn Engine, col: usize) -> bool {
        let now = e.now();
        let Some(c) = self.cols.get_mut(col) else {
            return false;
        };
        if c.run.rec_wait.take().is_some() {
            return true;
        }
        let Some(t) = c.run.rec.clone() else {
            return false;
        };
        if now < t.start_f {
            // Pas encore partie : annulee.
            self.drop_take(e, &t, now);
            let c = &mut self.cols[col];
            c.run.rec = None;
            c.run.stop_at = None;
            if let Some(p) = &c.run.play {
                match p.voice {
                    Some(v) => e.voice_keep(v),
                    None => e.lane_cancel(c.port),
                }
            }
            self.say("Take cancelled");
            self.tick_clicks(e);
            return true;
        }
        if now >= t.end_f || t.closing {
            return true;
        }
        let el = (now - t.start_f) as f64 / self.tl.fpb;
        let beats = bars_up(el, self.tl.qpb) * self.tl.qpb;
        let whole = t.start_f + (beats * self.tl.fpb).round() as i64;
        let end = if t.midi { now } else { whole.max(now) };
        if t.midi {
            e.midi_rec_stop(t.id, end);
        } else {
            e.audio_rec_stop(t.id, end);
        }
        if let Some(t) = self.cols[col].run.rec.as_mut() {
            t.beats = beats;
            t.end_f = end;
            t.open = false;
            t.closing = true;
            t.cut = t.midi || end > whole;
        }
        true
    }

    /// L'overdub sur la colonne : les notes jouees rejoignent le clip MIDI
    /// qui tourne, passe par passe. Recliquer l'arrete.
    pub fn overdub(&mut self, e: &mut dyn Engine, col: usize) -> bool {
        let now = e.now();
        let lat = self.lat(e);
        let Some(c) = self.cols.get_mut(col) else {
            return false;
        };
        if let Some(d) = c.run.dub.as_mut() {
            d.stopping = true;
            if let Some((id, _, end)) = d.takes.last_mut() {
                if *end > now {
                    *end = now;
                    e.midi_rec_stop(*id, now);
                }
            }
            return true;
        }
        let Input::Midi(dev) = c.track.input else {
            self.say("Overdub needs a MIDI input on this track");
            return false;
        };
        let Some(p) = &c.run.play else {
            self.say("Nothing plays in this column");
            return false;
        };
        if p.audio.is_some() {
            self.say("Overdub works on MIDI clips");
            return false;
        }
        let start = now + lat;
        let end = next_pass_end(p, self.tl.fpb, start);
        let id = e.midi_rec_start(dev, start);
        if id == 0 {
            return false;
        }
        e.midi_rec_stop(id, end);
        let clip = p.clone();
        c.run.dub = Some(Overdub {
            takes: vec![(id, start, end)],
            stopping: false,
            clip,
        });
        true
    }

    // -----------------------------------------------------------------------
    // Le battement
    // -----------------------------------------------------------------------

    /// A chaque battement du fil principal.
    pub fn tick(&mut self, e: &mut dyn Engine) {
        let now = e.now();
        self.now_seen = now;
        let lat = self.lat(e);
        let fpb = self.tl.fpb;
        self.drain_orphans(e);
        for i in 0..self.cols.len() {
            let port = self.audio_port(i);
            self.promote(e, i, now);
            // --- les passes d'un one-shot audio, et le compte des passes
            let run = &mut self.cols[i].run;
            // Les passes se programment jusqu'a une releve ou un arret.
            let limit = run
                .next
                .as_ref()
                .map(|n| n.start_f)
                .into_iter()
                .chain(run.stop_at)
                .min()
                .unwrap_or(i64::MAX);
            if let Some(p) = run.play.as_mut() {
                let pass = (p.len * fpb).max(1.0);
                run.passes = ((now - p.start_f).max(0) as f64 / pass) as u32;
                if let Some(a) = p.audio.as_mut() {
                    // Les passes d'un one-shot ; un one-shot devenu boucle
                    // (l'editeur) repart une fois, a sa frontiere, puis boucle.
                    if a.next_pass > i64::MIN {
                        // Programmee un peu avant sa frontiere.
                        while a.next_pass <= now + (0.25 * e.srate()) as i64 && a.next_pass < limit
                        {
                            let at = a.next_pass.max(now + lat);
                            if let Some(v) = e.voice_play(
                                port, &a.src, a.start, a.end, a.looped, a.gain, a.rate, at,
                            ) {
                                a.prev = p.voice;
                                p.voice = Some(v);
                            }
                            if a.looped {
                                a.next_pass = i64::MIN;
                                break;
                            }
                            a.next_pass += pass.round() as i64;
                        }
                    }
                }
            }
        }
        self.tick_rest(e, now, lat);
    }

    /// Les prises arretees que personne ne veut : rendues des qu'elles
    /// sont finies.
    fn drain_orphans(&mut self, e: &mut dyn Engine) {
        let mut k = 0;
        while k < self.orphans.len() {
            let (id, midi) = self.orphans[k];
            let done = if midi {
                e.midi_rec_take(id).is_some()
            } else {
                match e.audio_rec_poll(id) {
                    RecPoll::Recording => false,
                    RecPoll::Ready(src) => {
                        e.release_clip(src.clip);
                        true
                    }
                    RecPoll::Failed => true,
                }
            };
            if done {
                self.orphans.swap_remove(k);
            } else {
                k += 1;
            }
        }
    }

    /// Ce qui a atteint sa frontiere dans une colonne : un lancement (il
    /// devient ce qui joue), un arret.
    fn promote(&mut self, e: &mut dyn Engine, i: usize, now: i64) {
        if i >= self.cols.len() {
            return;
        }
        let guid = self.cols[i].track.guid.clone();
        {
            if self.cols[i]
                .run
                .next
                .as_ref()
                .is_some_and(|n| n.start_f <= now)
            {
                let n = self.cols[i].run.next.take();
                if self.arr_rec {
                    let g = guid.clone();
                    if let Some(n) = &n {
                        let b = n.start_b;
                        close_played(&mut self.arr_log, &g, b);
                        if let Some(c) = self.cells.get(&(g.clone(), n.scene)) {
                            self.arr_log.push(Played {
                                track: g,
                                clip: c.clone(),
                                from: n.from,
                                span: n.span,
                                len: n.len,
                                start_b: b,
                                end_b: None,
                                audio: n
                                    .audio
                                    .as_ref()
                                    .map(|a| (a.start, a.end, a.src.srate, a.rate, a.looped)),
                            });
                        }
                    }
                }
                let run = &mut self.cols[i].run;
                if let Some(old) = run.play.take() {
                    // Deja date a la frontiere ; si l'arret s'est perdu, il
                    // part ici.
                    let at = n.as_ref().map_or(now, |n| n.start_f);
                    if let Some(v) = old.voice {
                        e.voice_stop(v, Some(at), 0.005);
                    }
                    if let Some(v) = old.audio.and_then(|a| a.prev) {
                        e.voice_stop(v, Some(at), 0.005);
                    }
                }
                run.play = n;
                run.stop_at = None;
                run.passes = 0;
            }
            // --- un arret atteint sa frontiere (un overdub en cours garde
            // ses prises : elles se fondent encore dans leur clip)
            if let Some(st) = self.cols[i].run.stop_at.filter(|&s| s <= now) {
                if self.arr_rec {
                    let b = self.tl.beat(st);
                    close_played(&mut self.arr_log, &guid, b);
                }
                let run = &mut self.cols[i].run;
                run.stop_at = None;
                run.play = None;
                if let Some(d) = run.dub.as_mut() {
                    d.stopping = true;
                }
            }
        }
    }

    fn tick_rest(&mut self, e: &mut dyn Engine, now: i64, lat: i64) {
        self.tick_bakes(e);
        self.tick_takes(e);
        self.tick_dub_wait(e);
        self.tick_dub(e);
        self.tick_motion(e);
        self.tick_clicks(e);
        self.keep_alive();
        // --- ce qui attendait son fichier
        for i in 0..self.cols.len() {
            if let Some(s) = self.cols[i].run.wait {
                if self.tl.running {
                    let audio_ready = match self.clip(i, s).map(|c| c.kind.clone()) {
                        Some(Kind::Audio(a)) => e.audio_src(&a.path).is_some(),
                        _ => true,
                    };
                    if audio_ready {
                        self.cols[i].run.wait = None;
                        self.by = self.cols[i].run.wait_by;
                        self.launch(e, i, s);
                    }
                }
            }
        }
        let _ = (now, lat);
        self.idle_check();
    }

    /// Une case etiree qui changeait de hauteur : sa version cuite est
    /// prete, elle la remplace a la fin de la passe.
    fn tick_bakes(&mut self, e: &mut dyn Engine) {
        let now = e.now();
        let lat = self.lat(e);
        let fpb = self.tl.fpb;
        for i in 0..self.cols.len() {
            let port = self.audio_port(i);
            let run = &mut self.cols[i].run;
            if run.next.is_some() || run.stop_at.is_some() {
                continue;
            }
            let Some(p) = run.play.as_mut() else { continue };
            let Some((rate, src, start, end, looped, gain)) = p.audio.as_ref().and_then(|a| {
                a.bake
                    .map(|r| (r, a.src.clone(), a.start, a.end, a.looped, a.gain))
            }) else {
                continue;
            };
            let Some(st) = e.stretched(&src, start, end, rate) else {
                continue;
            };
            let at = next_pass_end(p, fpb, now + lat);
            if let Some(v) = e.voice_play(port, &st, 0, st.frames, looped, gain, 1.0, at) {
                if let Some(old) = p.voice {
                    e.voice_stop(old, Some(at), 0.005);
                }
                p.voice = Some(v);
                let Some(a) = p.audio.as_mut() else { continue };
                a.src = st.clone();
                a.start = 0;
                a.end = st.frames;
                a.rate = 1.0;
                a.bake = None;
            }
        }
    }

    /// Une prise posee dans sa case : le clip qu'elle remplace (une prise
    /// par-dessus) revient par Ctrl+Z.
    fn landed(&mut self, guid: String, scene: usize, old: Option<Clip>, name: &str) {
        match old {
            Some(o) => {
                let id = self.clip_at(&guid, scene).map_or(0, |c| c.id);
                self.remember(Back::Under(guid, scene, o, id));
                self.say(format!("Replaced by {name} (Ctrl+Z: the old clip)"));
            }
            None => self.say(format!("Captured into {name}")),
        }
    }

    fn clip_at(&self, guid: &str, scene: usize) -> Option<&Clip> {
        self.cells.get(&(guid.to_string(), scene))
    }

    /// L'overdub d'une case : elle joue deja, il part ; sinon elle se lance
    /// et l'overdub part avec elle.
    pub fn overdub_cell(&mut self, e: &mut dyn Engine, col: usize, scene: usize) -> bool {
        let Some(c) = self.cols.get(col) else {
            return false;
        };
        // Recliquee pendant son overdub : il s'arrete.
        if c.run.dub.as_ref().is_some_and(|d| d.clip.scene == scene) {
            return self.overdub(e, col);
        }
        if !self.clip(col, scene).is_some_and(|k| k.is_midi()) {
            self.say("Overdub works on MIDI clips");
            return false;
        }
        if !matches!(c.track.input, Input::Midi(_)) {
            self.say("Overdub needs a MIDI input on this track");
            return false;
        }
        let now = e.now();
        let playing = c
            .run
            .play
            .as_ref()
            .is_some_and(|p| p.scene == scene && now >= p.start_f);
        if playing {
            return self.overdub(e, col);
        }
        let queued = c.run.next.as_ref().is_some_and(|p| p.scene == scene)
            || c.run.play.as_ref().is_some_and(|p| p.scene == scene);
        if !queued {
            self.click(e, col, scene);
        }
        if let Some(c) = self.cols.get_mut(col) {
            c.run.dub_wait = Some(scene);
        }
        true
    }

    /// Les overdubs qui attendent leur case : ils partent avec elle (et
    /// s'oublient si une autre case la remplace).
    fn tick_dub_wait(&mut self, e: &mut dyn Engine) {
        let now = e.now();
        for i in 0..self.cols.len() {
            let Some(scene) = self.cols[i].run.dub_wait else {
                continue;
            };
            let run = &self.cols[i].run;
            let started = run
                .play
                .as_ref()
                .is_some_and(|p| p.scene == scene && now >= p.start_f);
            let coming = run.next.as_ref().is_some_and(|p| p.scene == scene)
                || run.play.as_ref().is_some_and(|p| p.scene == scene)
                || run.wait == Some(scene);
            if started {
                self.cols[i].run.dub_wait = None;
                self.overdub(e, i);
            } else if !coming {
                self.cols[i].run.dub_wait = None;
            }
        }
    }

    fn tick_takes(&mut self, e: &mut dyn Engine) {
        let now = e.now();
        let lat = self.lat(e);
        for i in 0..self.cols.len() {
            let Some(t) = self.cols[i].run.rec.clone() else {
                continue;
            };
            if now < t.end_f {
                continue;
            }
            let guid = self.cols[i].track.guid.clone();
            self.by = t.by;
            // Ou la prise a son debut dans la grille (Phase lock).
            let phase = {
                let p = t.start_b.rem_euclid(t.beats.max(1e-9));
                if p < 1e-6 || t.beats - p < 1e-6 {
                    0.0
                } else {
                    p
                }
            };
            if t.midi {
                let Some(evs) = e.midi_rec_take(t.id) else {
                    continue;
                };
                self.cols[i].run.rec = None;
                let mut notes = notes_of(&evs, self.tl.fpb, t.beats);
                for n in &mut notes {
                    n.len = n.len.min((t.beats - n.start).max(0.05));
                }
                if notes.is_empty() {
                    self.say("Nothing played");
                    continue;
                }
                let id = self.fresh_id();
                let mut clip = Clip::midi(id, t.beats / self.tl.qpb, notes);
                clip.name = format!("Take {}", t.scene + 1);
                clip.phase = phase;
                let old = self.cells.insert((guid.clone(), t.scene), clip.clone());
                self.touch();
                self.landed(guid, t.scene, old, &clip.name);
                // Le clip tourne, en phase avec la fin de la prise.
                if t.quiet {
                    continue;
                }
                if !t.cut {
                    let tb = self.tl.beat(t.end_f);
                    self.launch_at(e, i, t.scene, clip, tb, t.end_f);
                } else {
                    // Coupee a la main : la boucle part du debut de la prise
                    // (le moteur la met en phase, meme datee dans le passe).
                    let _ = lat;
                    let tb = self.tl.beat(t.start_f);
                    self.launch_at(e, i, t.scene, clip, tb, t.start_f);
                }
            } else {
                match e.audio_rec_poll(t.id) {
                    RecPoll::Recording => continue,
                    RecPoll::Failed => {
                        self.cols[i].run.rec = None;
                        self.say("The take failed");
                    }
                    RecPoll::Ready(src) => {
                        self.cols[i].run.rec = None;
                        let name = format!("{} take {}", self.cols[i].track.name, t.scene + 1);
                        let Some(path) = e.save_take(src.clip, &name) else {
                            self.say("The take could not be written");
                            continue;
                        };
                        let id = self.fresh_id();
                        let mut clip = Clip::audio(id, &path);
                        clip.bars = t.beats / self.tl.qpb;
                        clip.phase = phase;
                        // Le fichier deborde de ses mesures (coupee juste
                        // apres la barre) : la case boucle sur elles seules.
                        let secs = t.beats * 60.0 / self.bpm.max(1.0);
                        let over = src.frames as f64 / src.srate.max(1.0) > secs + 1e-3;
                        if let Kind::Audio(a) = &mut clip.kind {
                            a.src_bpm = Some(self.bpm);
                            a.looped = true;
                            if t.cut && over {
                                a.len = secs;
                            }
                        }
                        let old = self.cells.insert((guid.clone(), t.scene), clip.clone());
                        self.touch();
                        self.landed(guid, t.scene, old, &clip.name);
                        // Sans longueur, elle est allee au bout de ce que le
                        // moteur garde : elle le dit.
                        if t.open {
                            self.say(format!("Longest audio take here: {} bars", clip.bars));
                        }
                        if t.quiet {
                            continue;
                        }
                        let at = now + lat;
                        // Entre la ou en serait la boucle lancee a la fin de
                        // la prise : son debut (frame ET noire, pour Arrange
                        // Rec) est la fin de la prise, pas l'instant ou on la
                        // voit finie (30 a 90 ms plus tard).
                        let fin = if t.cut {
                            t.start_f + (t.beats * self.tl.fpb).round() as i64
                        } else {
                            t.end_f
                        };
                        let late = (at - fin).max(0);
                        let tb = self.tl.beat(at - late);
                        self.launch_at(e, i, t.scene, clip, tb, at - late);
                    }
                }
            }
        }
    }

    fn tick_dub(&mut self, e: &mut dyn Engine) {
        let now = e.now();
        for i in 0..self.cols.len() {
            let Some(mut d) = self.cols[i].run.dub.take() else {
                continue;
            };
            // Le clip qui joue est encore celui de l'overdub : sa forme la
            // plus recente (re-ancre par un tempo, un saut).
            match self.cols[i].run.play.as_ref() {
                Some(cur) if cur.scene == d.clip.scene && cur.clip == d.clip.clip => {
                    d.clip = cur.clone();
                }
                _ => d.stopping = true,
            }
            let p = d.clip.clone();
            // La prise suivante s'enchaine a la fin de la passe.
            if !d.stopping {
                if let Some(&(_, _, end)) = d.takes.last() {
                    if end <= now + (0.25 * e.srate()) as i64 {
                        let Input::Midi(dev) = self.cols[i].track.input else {
                            continue;
                        };
                        let nend = next_pass_end(&p, self.tl.fpb, end + 1);
                        let id = e.midi_rec_start(dev, end);
                        if id != 0 {
                            e.midi_rec_stop(id, nend);
                            d.takes.push((id, end, nend));
                        }
                    }
                }
            }
            // Les prises finies rejoignent le clip.
            let mut k = 0;
            let mut merged = false;
            while k < d.takes.len() {
                let (id, start, end) = d.takes[k];
                if end > now {
                    k += 1;
                    continue;
                }
                let Some(evs) = e.midi_rec_take(id) else {
                    k += 1;
                    continue;
                };
                d.takes.remove(k);
                let fpb = self.tl.fpb;
                let span = p.span;
                let len = p.len;
                let rel: Vec<(i64, [u8; 3])> = evs;
                let mut add = Vec::new();
                for n in notes_of(&rel, fpb, f64::MAX) {
                    // Les noires jouees depuis le lancement du clip.
                    let u = (start - p.start_f) as f64 / fpb + n.start;
                    let pos = crate::clip_pos(span, len, p.from, u);
                    let max = span.1 - pos;
                    add.push(Note {
                        start: pos,
                        len: n.len.min(max.max(0.01)),
                        ..n
                    });
                }
                if !add.is_empty() {
                    if let Some(c) = self.clip_mut(i, p.scene) {
                        if let Kind::Midi(notes) = &mut c.kind {
                            notes.extend(add);
                            notes.sort_by(|a, b| a.start.total_cmp(&b.start));
                            merged = true;
                        }
                    }
                }
            }
            if merged {
                let qpb = self.tl.qpb;
                if let Some(c) = self.clip(i, p.scene).cloned() {
                    e.lane_update(self.cols[i].port, &lane_clip(&c, qpb));
                }
                self.touch();
            }
            if !(d.stopping && d.takes.is_empty()) {
                self.cols[i].run.dub = Some(d);
            }
        }
    }

    fn tick_motion(&mut self, e: &mut dyn Engine) {
        let now = e.now();
        let fpb = self.tl.fpb;
        for i in 0..self.cols.len() {
            let m = self.cols[i].motion;
            if m == Motion::Stay {
                continue;
            }
            let run = &self.cols[i].run;
            let Some(p) = run.play.clone() else { continue };
            if run.next.is_some() || run.stop_at.is_some() || run.rec.is_some() {
                continue;
            }
            let end = next_pass_end(&p, fpb, now + 1);
            let span_beats = (p.span.1 - p.span.0).max(1e-9);
            let lead = (fpb * 1.0).min(span_beats * fpb * 0.5) as i64;
            if end - now > lead || p.motion_for == end {
                continue;
            }
            if let Some(pp) = self.cols[i].run.play.as_mut() {
                pp.motion_for = end;
            }
            let filled: Vec<usize> = (0..self.scenes)
                .filter(|&s| self.clip(i, s).is_some_and(|c| !c.is_empty()))
                .collect();
            let cur = p.scene;
            let after = filled.iter().copied().find(|&s| s > cur);
            let target = match m {
                Motion::Stay => None,
                Motion::OneShot => {
                    self.stop_at_frame(e, i, end);
                    continue;
                }
                Motion::MarchWrap => after.or(filled.first().copied()),
                Motion::MarchStay => after.or(Some(cur)),
                Motion::MarchStop => {
                    if after.is_none() {
                        self.stop_at_frame(e, i, end);
                        continue;
                    }
                    after
                }
                Motion::Random => {
                    if filled.is_empty() {
                        None
                    } else {
                        Some(filled[self.rand(filled.len())])
                    }
                }
                Motion::ExclusiveRandom => {
                    let others: Vec<usize> = filled.iter().copied().filter(|&s| s != cur).collect();
                    if others.is_empty() {
                        Some(cur)
                    } else {
                        Some(others[self.rand(others.len())])
                    }
                }
            };
            let Some(t) = target else { continue };
            if t == cur {
                continue;
            }
            if let Some(clip) = self.clip(i, t).cloned() {
                let tb = self.tl.beat(end);
                self.by = p.by;
                self.launch_at(e, i, t, clip, tb, end);
            }
        }
    }

    fn stop_at_frame(&mut self, e: &mut dyn Engine, col: usize, at: i64) {
        let c = &mut self.cols[col];
        if let Some(p) = &c.run.play {
            match p.voice {
                Some(v) => e.voice_stop(v, Some(at), 0.005),
                None => {
                    e.lane_stop(c.port, at);
                }
            }
            if let Some(pv) = p.audio.as_ref().and_then(|a| a.prev) {
                e.voice_stop(pv, Some(at), 0.005);
            }
            c.run.stop_at = Some(at);
        }
        if let Some(d) = c.run.dub.as_mut() {
            d.stopping = true;
            if let Some((id, _, end)) = d.takes.last_mut() {
                if *end > at {
                    *end = at;
                    e.midi_rec_stop(*id, at);
                }
            }
        }
    }

    fn rand(&mut self, n: usize) -> usize {
        // xorshift : pas besoin de mieux pour une suite de lecture.
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng = x;
        (x % n.max(1) as u64) as usize
    }

    /// Quand le transport s'arrete (Follow) : tout se tait ; ce qui jouait
    /// est oublie (comme Ableton : relancer demande un geste). Arrange Rec
    /// se ferme : son journal attend d'etre ecrit.
    fn transport_stopped(&mut self, e: &mut dyn Engine, last_b: f64) {
        if self.arr_rec {
            let b = last_b;
            for c in &self.cols {
                close_played(&mut self.arr_log, &c.track.guid, b);
            }
            self.arr_rec = false;
        }
        let now = e.now();
        for i in 0..self.cols.len() {
            let mut c = std::mem::take(&mut self.cols[i]);
            self.silence(e, &mut c);
            c.run.wait = None;
            c.run.rec_wait = None;
            // Une prise que le transport coupe : ce qu'elle a deja pris
            // reste dans sa case, sans se lancer (l'audio garde ses mesures
            // entieres). Pas encore partie, ou moins d'une mesure d'audio :
            // rien.
            if let Some(mut t) = c.run.rec.take() {
                let qpb = self.tl.qpb;
                let el = (now - t.start_f) as f64 / self.tl.fpb;
                let bars = if t.midi {
                    bars_up(el, qpb)
                } else {
                    (el / qpb).floor()
                }
                .min(t.beats / qpb);
                if now <= t.start_f || bars < 1.0 {
                    self.drop_take(e, &t, now);
                } else {
                    if t.midi {
                        e.midi_rec_stop(t.id, now);
                    } else {
                        e.audio_rec_stop(t.id, now);
                    }
                    t.beats = bars * qpb;
                    t.end_f = now;
                    t.open = false;
                    t.closing = true;
                    t.cut = true;
                    t.quiet = true;
                    c.run.rec = Some(t);
                }
            }
            if let Some(d) = c.run.dub.as_mut() {
                d.stopping = true;
                if let Some((id, _, end)) = d.takes.last_mut() {
                    if *end > now {
                        *end = now;
                        e.midi_rec_stop(*id, now);
                    }
                }
            }
            self.cols[i] = c;
        }
        self.tick_clicks(e);
    }

    /// Le transport part (Follow) : les cases et les prises qui attendaient
    /// se programment.
    fn start_waiting(&mut self, e: &mut dyn Engine) {
        let from = self.tl.beat(e.now() + self.lat(e));
        // Le transport part d'une barre et on le voit un battement plus
        // tard : le decompte se compte de cette barre, pas de la suivante.
        let bar = (from / self.tl.qpb).floor() * self.tl.qpb;
        let from = if self.in_bars > 0 && from - bar <= 0.25 {
            bar
        } else {
            from
        };
        for i in 0..self.cols.len() {
            self.by = self.cols[i].run.wait_by;
            if let Some(s) = self.cols[i].run.wait.take() {
                self.launch(e, i, s);
            }
            if let Some(s) = self.cols[i].run.rec_wait.take() {
                self.record_from(e, i, s, from);
            }
        }
    }

    // -----------------------------------------------------------------------
    // Le decompte
    // -----------------------------------------------------------------------

    /// Les clics des decomptes en cours, postes une seconde a l'avance (un
    /// fil principal en retard ne les deplace pas). Tout se deduit des prises
    /// qui attendent : une prise annulee ou deplacee emporte les siens, deux
    /// prises qui partent ensemble n'en font qu'un.
    fn tick_clicks(&mut self, e: &mut dyn Engine) {
        let now = e.now();
        let sr = e.srate().max(1.0);
        // Un clic en retard de moins que cela sonne encore (le transport vu
        // un battement apres son depart).
        let late = (0.08 * sr) as i64;
        let same = |a: i64, b: i64| (a - b).abs() < (sr * 0.001) as i64;
        let mut want: Vec<(i64, bool)> = Vec::new();
        if self.click && self.tl.running {
            let qpb = self.tl.qpb;
            let unit = if self.unit > 1e-3 { self.unit } else { 1.0 };
            for t in self.cols.iter().filter_map(|c| c.run.rec.as_ref()) {
                if t.count == 0 || t.start_f <= now {
                    continue;
                }
                let n = (t.count as f64 * qpb / unit).round() as i64;
                for k in 1..=n {
                    // Du depart de la prise, qui ne bouge pas : la ligne de
                    // temps se re-ancre a chaque battement (Follow).
                    let back = k as f64 * unit;
                    let f = t.start_f - (back * self.tl.fpb).round() as i64;
                    if f < now - late {
                        break;
                    }
                    if f <= now + sr as i64 && !want.iter().any(|w| same(w.0, f)) {
                        let bars = back / qpb;
                        want.push((f, (bars - bars.round()).abs() < 1e-6));
                    }
                }
            }
        }
        self.clicks.retain(|&(f, v)| {
            if f > now && !want.iter().any(|w| same(w.0, f)) {
                e.voice_stop(v, None, 0.0);
                return false;
            }
            f > now - sr as i64
        });
        want.sort_unstable();
        let near = (0.04 * sr) as i64;
        for (f, accent) in want {
            // Deja poste ; ou deja entendu, sa prise a peine deplacee.
            if self
                .clicks
                .iter()
                .any(|c| same(c.0, f) || (c.0 <= now && (c.0 - f).abs() < near))
            {
                continue;
            }
            if let Some(v) = e.click(f.max(now + self.lat(e) / 4), accent) {
                self.clicks.push((f, v));
            }
        }
    }

    /// Les clics postes et pas encore oublies (l'auto-test).
    pub fn clicks_posted(&self) -> usize {
        self.clicks.len()
    }

    // -----------------------------------------------------------------------
    // La derniere chose lancee (Space)
    // -----------------------------------------------------------------------

    /// Les gestes dont quelque chose vit dans une colonne (joue sans arret
    /// prevu, attend sa frontiere, prend) : (geste, scene, une prise).
    fn alive(r: &ColRun) -> impl Iterator<Item = (u64, usize, bool)> + '_ {
        let play = r
            .play
            .as_ref()
            .filter(|_| r.stop_at.is_none())
            .map(|p| (p.by, p.scene, false));
        let next = r.next.as_ref().map(|p| (p.by, p.scene, false));
        let wait = r.wait.map(|s| (r.wait_by, s, false));
        let rec = r.rec.as_ref().map(|t| (t.by, t.scene, true));
        let rec_wait = r.rec_wait.map(|s| (r.wait_by, s, true));
        [play, next, wait, rec, rec_wait].into_iter().flatten()
    }

    /// Le dernier geste dont quelque chose vit encore.
    pub fn last_alive(&self) -> Option<u64> {
        self.cols
            .iter()
            .flat_map(|c| Self::alive(&c.run))
            .map(|a| a.0)
            .max()
    }

    /// Une case ou une prise attend le transport (Follow, a l'arret).
    pub fn waits_transport(&self) -> bool {
        self.clock == ClockMode::Follow
            && !self.tl.running
            && self
                .cols
                .iter()
                .any(|c| c.run.wait.is_some() || c.run.rec_wait.is_some())
    }

    /// Retient ce qui vit, pour Space : le dernier geste ; quand la Session
    /// suit le transport, tout ce qu'il porte (il les arrete et les relance
    /// ensemble). Plus rien ne vit : ce qui vivait reste retenu.
    fn keep_alive(&mut self) {
        let follow = self.clock == ClockMode::Follow;
        if follow && !self.tl.running {
            return;
        }
        let last = self.last_alive();
        if last.is_none() && !follow {
            return;
        }
        let mut kept = Vec::new();
        for (i, c) in self.cols.iter().enumerate() {
            for (by, scene, take) in Self::alive(&c.run) {
                if !take && (follow || Some(by) == last) {
                    kept.extend(self.clip(i, scene).map(|k| k.id));
                }
            }
        }
        // Une prise seule n'a pas encore de clip a retenir.
        if !kept.is_empty() || follow {
            self.kept = kept;
        }
    }

    /// Les cases retenues, la ou elles sont maintenant.
    fn kept_cells(&self) -> Vec<(usize, usize)> {
        let mut v: Vec<(usize, usize)> = self
            .cells
            .iter()
            .filter(|(_, c)| self.kept.contains(&c.id) && !c.is_empty())
            .filter_map(|((g, s), _)| Some((self.col_of(g)?, *s)))
            .collect();
        v.sort_unstable();
        v
    }

    /// Space aurait-il des cases a relancer ?
    pub fn has_kept(&self) -> bool {
        !self.kept_cells().is_empty()
    }

    /// Arrete la derniere chose lancee (une scene entiere si c'en est une) :
    /// comme un clic sur chacune de ses cases.
    pub fn stop_last(&mut self, e: &mut dyn Engine) {
        self.keep_alive();
        let Some(last) = self.last_alive() else {
            return;
        };
        for i in 0..self.cols.len() {
            let r = &self.cols[i].run;
            let next = r.next.as_ref().is_some_and(|p| p.by == last);
            let wait = r.wait.is_some() && r.wait_by == last;
            let play = r.play.as_ref().is_some_and(|p| p.by == last) && r.stop_at.is_none();
            let rec = r.rec.as_ref().is_some_and(|t| t.by == last)
                || (r.rec_wait.is_some() && r.wait_by == last);
            if rec {
                self.stop_rec(e, i);
            }
            if next || wait {
                self.cancel_next(e, i);
            } else if play {
                self.stop_col(e, i);
            }
        }
    }

    /// Relance ce que Space a retenu, d'un seul geste.
    pub fn relaunch(&mut self, e: &mut dyn Engine) {
        self.begin();
        for (col, scene) in self.kept_cells() {
            self.launch(e, col, scene);
        }
    }

    /// Le geste sur la case qu'on edite : une prise finit, sinon un clic.
    pub fn toggle_cell(&mut self, e: &mut dyn Engine, col: usize, scene: usize) {
        let Some(c) = self.cols.get(col) else { return };
        let taking =
            c.run.rec_wait == Some(scene) || c.run.rec.as_ref().is_some_and(|t| t.scene == scene);
        if taking {
            self.stop_rec(e, col);
        } else {
            self.click(e, col, scene);
        }
    }

    // -----------------------------------------------------------------------
    // Ce qu'une case montre
    // -----------------------------------------------------------------------

    pub fn state(&self, col: usize, scene: usize) -> CellState {
        let Some(c) = self.cols.get(col) else {
            return CellState::Empty;
        };
        let r = &c.run;
        if let Some(t) = &r.rec {
            if t.scene == scene {
                return if t.start_f > self.now_seen {
                    CellState::RecQueued
                } else {
                    CellState::Recording
                };
            }
        }
        if r.rec_wait == Some(scene) {
            return CellState::RecQueued;
        }
        if r.wait == Some(scene) {
            return CellState::Waiting;
        }
        if r.next.as_ref().is_some_and(|n| n.scene == scene) {
            return CellState::Queued;
        }
        if r.play.as_ref().is_some_and(|p| p.scene == scene) {
            if r.dub.is_some() {
                return CellState::Overdub;
            }
            return if r.stop_at.is_some() {
                CellState::Stopping
            } else {
                CellState::Playing
            };
        }
        if self.clip(col, scene).is_some() {
            CellState::Stopped
        } else {
            CellState::Empty
        }
    }

    /// Ce qu'une case attend ou prend a `now`, en mesures : le compte a
    /// rebours d'un depart, ou en est une prise.
    pub fn clock_of(&self, col: usize, scene: usize, now: i64) -> Option<CellClock> {
        let r = &self.cols.get(col)?.run;
        let qpb = self.tl.qpb.max(1e-6);
        let left = |f: i64| CellClock::In {
            left: ((f - now) as f64 / self.tl.fpb.max(1.0)).max(0.0),
            qpb,
            unit: if self.unit > 1e-3 { self.unit } else { 1.0 },
        };
        if let Some(t) = r.rec.as_ref().filter(|t| t.scene == scene) {
            if now < t.start_f {
                return Some(left(t.start_f));
            }
            let el = (now - t.start_f) as f64 / self.tl.fpb.max(1.0);
            let bar = (el / qpb + 1e-6).floor();
            let bars = if t.open { 0.0 } else { (t.beats / qpb).round() };
            return Some(CellClock::Take {
                bar: if t.open {
                    bar + 1.0
                } else {
                    (bar + 1.0).min(bars)
                } as u32,
                bars: bars as u32,
                t: if t.open {
                    el / qpb - bar
                } else {
                    el / t.beats.max(1e-6)
                }
                .clamp(0.0, 1.0),
            });
        }
        let n = r.next.as_ref().filter(|n| n.scene == scene)?;
        (n.start_f > now).then(|| left(n.start_f))
    }

    /// Les colonnes qui sonnent a `now` (une case qui joue, une prise en
    /// cours) : (piste, frame de depart, clip ou prise). Un couple (depart,
    /// clip) neuf est un lancement neuf (un clip relance juste apres une
    /// frontiere compte pour elle : meme depart que le precedent).
    pub fn sounding(&self, now: i64) -> Vec<(String, i64, u64)> {
        let mut v = Vec::new();
        for c in &self.cols {
            if c.held || c.track.guid.is_empty() {
                continue;
            }
            let r = &c.run;
            let play = r
                .play
                .as_ref()
                .filter(|p| p.start_f <= now)
                .map(|p| (p.start_f, p.clip));
            let rec = r
                .rec
                .as_ref()
                .filter(|t| t.start_f <= now)
                .map(|t| (t.start_f, u64::from(t.id) | 1 << 63));
            if let Some((f, id)) = play.or(rec) {
                v.push((c.track.guid.clone(), f, id));
            }
        }
        v
    }

    /// La piste est-elle prise a l'arrangement ?
    pub fn is_hushed(&self, guid: &str) -> bool {
        self.hushed.iter().any(|h| h.track == guid)
    }

    /// Ou en est la passe de ce qui joue dans la colonne (0..1), et la
    /// position dans le clip.
    pub fn progress(&self, col: usize, now: i64) -> Option<(f64, f64)> {
        let p = self.cols.get(col)?.run.play.as_ref()?;
        if now < p.start_f {
            return None;
        }
        let u = (now - p.start_f) as f64 / self.tl.fpb;
        let pos = crate::clip_pos(p.span, p.len, p.from, u);
        let (a, b) = p.span;
        Some((((pos - a) / (b - a).max(1e-9)).clamp(0.0, 1.0), pos))
    }

    /// La prise MIDI qui court dans une colonne, telle que l'editeur la
    /// montre en direct : une prise dans une case, ou l'overdub du clip qui
    /// joue (ses notes restent, les neuves s'y ajoutent).
    pub fn rec_live(&self, col: usize, now: i64) -> Option<RecLive> {
        let c = self.cols.get(col)?;
        let Input::Midi(dev) = c.track.input else {
            return None;
        };
        let fpb = self.tl.fpb.max(1.0);
        if let Some(t) = c.run.rec.as_ref().filter(|t| t.midi) {
            let pos = (now >= t.start_f && now < t.end_f)
                .then(|| ((now - t.start_f) as f64 / fpb).clamp(0.0, t.beats));
            // Sans longueur : la case s'allonge d'une mesure a la fois.
            let qpb = self.tl.qpb.max(1e-6);
            let len = if t.open {
                ((pos.unwrap_or(0.0) / qpb + 1e-6).floor() + 1.0) * qpb
            } else {
                t.beats
            };
            return Some(RecLive {
                scene: t.scene,
                id: t.id,
                len,
                pos,
                dub: false,
                dev,
            });
        }
        let d = c.run.dub.as_ref().filter(|d| !d.stopping)?;
        let p = &d.clip;
        let pos = (now >= p.start_f).then(|| {
            let u = (now - p.start_f) as f64 / fpb;
            crate::clip_pos(p.span, p.len, p.from, u)
        });
        Some(RecLive {
            scene: p.scene,
            id: d.takes.first().map_or(0, |t| t.0),
            len: p.len,
            pos,
            dub: true,
            dev,
        })
    }

    // -----------------------------------------------------------------------
    // Editer la grille
    // -----------------------------------------------------------------------

    /// Pose un clip dans une case (le remplace s'il y en avait un).
    pub fn put(&mut self, col: usize, scene: usize, clip: Clip) {
        let Some(c) = self.cols.get(col) else { return };
        let g = c.track.guid.clone();
        self.cells.insert((g, scene), clip);
        self.touch();
    }

    /// Un clip MIDI vide de la longueur par defaut (le clic sur une case
    /// vide l'ouvre dans l'editeur).
    pub fn new_midi(&mut self, col: usize, scene: usize, bars: f64) -> Option<u64> {
        self.cols.get(col)?;
        let id = self.fresh_id();
        let mut c = Clip::midi(id, bars, Vec::new());
        c.name = format!("Clip {}", scene + 1);
        self.put(col, scene, c);
        Some(id)
    }

    /// Efface une case (Ctrl+Z la rend). Ce qui y jouait se tait.
    pub fn erase(&mut self, e: &mut dyn Engine, col: usize, scene: usize) {
        let Some(c) = self.cols.get(col) else { return };
        let g = c.track.guid.clone();
        self.unplay(e, col, scene);
        if let Some(clip) = self.cells.remove(&(g.clone(), scene)) {
            self.remember(Back::Cells(vec![(g, scene, clip)]));
            self.touch();
        }
    }

    /// Ctrl+Z : rend ce que le dernier geste a enleve (des cases, un clip
    /// remplace, une scene) ; encore, le geste d'avant. Ce qui n'a plus sa
    /// place attend.
    pub fn undo_erase(&mut self) -> Undone {
        for k in (0..self.back.len()).rev() {
            let ok = match &self.back[k] {
                Back::Cells(v) => v
                    .iter()
                    .any(|(g, s, _)| !self.cells.contains_key(&(g.clone(), *s))),
                Back::Under(g, s, _, id) => self.clip_at(g, *s).is_some_and(|c| c.id == *id),
                Back::Scene(..) => true,
            };
            if !ok {
                continue;
            }
            let done = match self.back.remove(k) {
                Back::Cells(v) => {
                    for (g, s, c) in v {
                        self.cells.entry((g, s)).or_insert(c);
                    }
                    Undone::Cells
                }
                Back::Under(g, s, c, _) => {
                    self.cells.insert((g, s), c);
                    Undone::Cells
                }
                Back::Scene(at, row, meta, n) => {
                    self.renumber(|s| Some(if s >= at { s + 1 } else { s }));
                    self.scenes = self.scenes.max(n);
                    for (g, c) in row {
                        self.cells.insert((g, at), c);
                    }
                    if let Some(m) = meta {
                        self.scene_meta.insert(at, m);
                    }
                    self.sel.1 = at;
                    self.selection.clear();
                    Undone::Scene
                }
            };
            self.touch();
            return done;
        }
        Undone::Nothing
    }

    fn remember(&mut self, b: Back) {
        if self.back.len() >= BACKS {
            self.back.remove(0);
        }
        self.back.push(b);
    }

    // -----------------------------------------------------------------------
    // La selection, le presse-papiers, les scenes
    // -----------------------------------------------------------------------

    /// Les cases choisies : la selection multiple, sinon la case choisie.
    pub fn sel_cells(&self) -> Vec<(usize, usize)> {
        if self.selection.is_empty() {
            vec![self.sel]
        } else {
            self.selection.clone()
        }
    }

    /// Un clic : une seule case.
    pub fn select_one(&mut self, col: usize, scene: usize) {
        self.sel = (col, scene);
        self.selection.clear();
    }

    /// Ctrl+clic : la case entre dans la selection, ou en sort.
    pub fn select_toggle(&mut self, col: usize, scene: usize) {
        if self.selection.is_empty() {
            self.selection.push(self.sel);
        }
        match self.selection.iter().position(|&c| c == (col, scene)) {
            Some(i) => {
                self.selection.remove(i);
            }
            None => self.selection.push((col, scene)),
        }
        self.sel = (col, scene);
    }

    /// Shift+clic : le rectangle de l'ancre (la case choisie) a celle-ci.
    pub fn select_range(&mut self, col: usize, scene: usize) {
        let (a, b) = self.sel;
        let (c0, c1) = (a.min(col), a.max(col));
        let (s0, s1) = (b.min(scene), b.max(scene));
        self.selection = (c0..=c1)
            .flat_map(|c| (s0..=s1).map(move |s| (c, s)))
            .collect();
    }

    /// Ctrl+C : les clips choisis vont au presse-papiers (leur place les
    /// uns par rapport aux autres gardee). Rend combien.
    pub fn copy_sel(&mut self) -> usize {
        let cells = self.sel_cells();
        let c0 = cells.iter().map(|c| c.0).min().unwrap_or(0);
        let s0 = cells.iter().map(|c| c.1).min().unwrap_or(0);
        let board: Vec<(usize, usize, Clip)> = cells
            .iter()
            .filter_map(|&(c, s)| self.clip(c, s).map(|k| (c - c0, s - s0, k.clone())))
            .collect();
        if !board.is_empty() {
            self.clipboard = board;
        }
        self.clipboard.len()
    }

    /// Ctrl+V : le presse-papiers a partir de la case `at` (son coin
    /// haut-gauche) ; une case pleine est remplacee, et ce qui y jouait se
    /// tait. Rend combien.
    pub fn paste(&mut self, e: &mut dyn Engine, at: (usize, usize)) -> usize {
        let items = self.clipboard.clone();
        let mut n = 0;
        let mut placed = Vec::new();
        for (dc, ds, mut clip) in items {
            let (c, s) = (at.0 + dc, at.1 + ds);
            if c >= self.cols.len() || self.cols[c].held {
                continue;
            }
            if self.playing_at(c, s) {
                self.cut_col(e, c);
            }
            clip.id = self.fresh_id();
            self.put(c, s, clip);
            placed.push((c, s));
            n += 1;
        }
        if n > 0 {
            self.fit_scenes();
            self.selection = placed;
        }
        n
    }

    /// Ctrl+D : les clips choisis, recopies juste sous la selection. La
    /// copie devient la selection.
    pub fn duplicate_sel(&mut self, e: &mut dyn Engine) -> usize {
        let cells = self.sel_cells();
        let saved = self.clipboard.clone();
        if self.copy_sel() == 0 || cells.iter().all(|&(c, s)| self.clip(c, s).is_none()) {
            self.clipboard = saved;
            return 0;
        }
        let c0 = cells.iter().map(|c| c.0).min().unwrap_or(0);
        let s0 = cells.iter().map(|c| c.1).min().unwrap_or(0);
        let s1 = cells.iter().map(|c| c.1).max().unwrap_or(0);
        let n = self.paste(e, (c0, s1 + 1));
        self.clipboard = saved;
        let h = s1 - s0 + 1;
        self.sel = (self.sel.0, self.sel.1 + h);
        n
    }

    /// Suppr : efface les cases choisies (Ctrl+Z les rend ensemble).
    pub fn erase_sel(&mut self, e: &mut dyn Engine) -> usize {
        let mut group = Vec::new();
        for (c, s) in self.sel_cells() {
            if self.cols.get(c).is_none() {
                continue;
            }
            self.unplay(e, c, s);
            let g = self.cols[c].track.guid.clone();
            if let Some(clip) = self.cells.remove(&(g.clone(), s)) {
                group.push((g, s, clip));
            }
        }
        let n = group.len();
        if n > 0 {
            self.remember(Back::Cells(group));
            self.touch();
        }
        n
    }

    /// Une case joue ou attend de jouer.
    fn playing_at(&self, col: usize, scene: usize) -> bool {
        self.cols.get(col).is_some_and(|c| {
            c.run.play.as_ref().is_some_and(|p| p.scene == scene)
                || c.run.next.as_ref().is_some_and(|p| p.scene == scene)
        })
    }

    /// Cette case ne joue plus et n'attend plus, tout de suite (le chemin de
    /// toujours : la voix fond, la lane rend ses notes). Le reste de la
    /// colonne continue : ce qui joue pendant qu'elle attendait, ou ce qui
    /// attendait pendant qu'elle jouait.
    fn unplay(&mut self, e: &mut dyn Engine, col: usize, scene: usize) {
        let now = e.now();
        self.promote(e, col, now);
        let Some(c) = self.cols.get(col) else { return };
        let queued = c.run.next.as_ref().map(|n| (n.scene, n.start_b, n.start_f));
        if c.run.wait == Some(scene) || queued.is_some_and(|q| q.0 == scene) {
            self.cancel_next(e, col);
        }
        if !self.playing_at(col, scene) {
            return;
        }
        self.cut_col(e, col);
        // Une autre case attendait sa frontiere : elle l'attend encore.
        if let Some((s, tb, tf)) = queued.filter(|q| q.0 != scene) {
            if let Some(clip) = self.clip(col, s).cloned() {
                self.launch_at(e, col, s, clip, tb, tf);
            }
        }
    }

    /// Plus rien ne s'enregistre dans cette case : une prise qui attend
    /// s'annule, une prise ou un overdub en cours s'arrete et n'est pas
    /// garde.
    fn untake(&mut self, e: &mut dyn Engine, col: usize, scene: usize) {
        let now = e.now();
        let Some(c) = self.cols.get_mut(col) else {
            return;
        };
        let run = &mut c.run;
        for w in [&mut run.rec_wait, &mut run.dub_wait] {
            if *w == Some(scene) {
                *w = None;
            }
        }
        if run.dub.as_ref().is_some_and(|d| d.clip.scene == scene) {
            for (id, _, end) in run.dub.take().map_or(Vec::new(), |d| d.takes) {
                if end > now {
                    e.midi_rec_stop(id, now);
                }
                self.orphan(id, true);
            }
        }
        let rec = self.cols[col].run.rec.as_ref();
        let Some((start, id, midi)) = rec
            .filter(|t| t.scene == scene)
            .map(|t| (t.start_f, t.id, t.midi))
        else {
            return;
        };
        if now < start {
            // Pas encore partie : annulee, ce qui jouait continue.
            self.stop_rec(e, col);
            return;
        }
        if midi {
            e.midi_rec_stop(id, now);
        } else {
            e.audio_rec_stop(id, now);
        }
        self.orphan(id, midi);
        self.cols[col].run.rec = None;
    }

    /// Renumerote les scenes (cases, ce qui joue, s'enregistre ou attend, la
    /// selection) : `f(scene)` rend la nouvelle place, `None` : la scene
    /// disparait.
    fn renumber(&mut self, f: impl Fn(usize) -> Option<usize>) {
        let cells = std::mem::take(&mut self.cells);
        self.cells = cells
            .into_iter()
            .filter_map(|((g, s), c)| f(s).map(|t| ((g, t), c)))
            .collect();
        let meta = std::mem::take(&mut self.scene_meta);
        self.scene_meta = meta
            .into_iter()
            .filter_map(|(s, m)| f(s).map(|t| (t, m)))
            .collect();
        for c in &mut self.cols {
            if let Some(p) = c.run.play.as_mut() {
                if let Some(t) = f(p.scene) {
                    p.scene = t;
                }
            }
            if let Some(p) = c.run.next.as_mut() {
                if let Some(t) = f(p.scene) {
                    p.scene = t;
                }
            }
            if let Some(d) = c.run.dub.as_mut() {
                if let Some(t) = f(d.clip.scene) {
                    d.clip.scene = t;
                }
            }
            if let Some(r) = c.run.rec.as_mut() {
                if let Some(t) = f(r.scene) {
                    r.scene = t;
                }
            }
            let run = &mut c.run;
            for w in [&mut run.wait, &mut run.rec_wait, &mut run.dub_wait] {
                *w = w.and_then(&f);
            }
        }
        if let Some(t) = f(self.sel.1) {
            self.sel.1 = t;
        }
        self.selection = self
            .selection
            .iter()
            .filter_map(|&(c, s)| f(s).map(|t| (c, t)))
            .collect();
        self.touch();
    }

    /// Une scene s'ouvre en `at` hors de Ctrl+Z : ce qu'il rendra descend
    /// avec les siennes. Avant une scene supprimee, les places se comptaient
    /// avec elle.
    fn shift_back(&mut self, mut at: usize) {
        let down = |s: &mut usize, at: usize| *s += (*s >= at) as usize;
        for b in self.back.iter_mut().rev() {
            match b {
                Back::Cells(v) => v.iter_mut().for_each(|c| down(&mut c.1, at)),
                Back::Under(_, s, ..) => down(s, at),
                Back::Scene(s, ..) => {
                    let below = at > *s;
                    down(s, at);
                    at += below as usize;
                }
            }
        }
    }

    /// Le nom d'une scene (rien : son numero).
    pub fn scene_name(&self, s: usize) -> Option<&str> {
        self.scene_meta
            .get(&s)
            .map(|m| m.name.as_str())
            .filter(|n| !n.is_empty())
    }

    /// La couleur d'une scene (son numero : [`crate::color_rgb`]).
    pub fn scene_color(&self, s: usize) -> Option<u8> {
        self.scene_meta.get(&s).and_then(|m| m.color)
    }

    /// Nomme une scene (vide : son numero revient).
    pub fn set_scene_name(&mut self, s: usize, name: &str) {
        let name: String = name
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect::<String>()
            .trim()
            .to_string();
        let m = self.scene_meta.entry(s).or_default();
        m.name = name;
        if m.is_empty() {
            self.scene_meta.remove(&s);
        }
        self.touch();
    }

    /// Colore une scene (rien : aucune couleur).
    pub fn set_scene_color(&mut self, s: usize, color: Option<u8>) {
        let m = self.scene_meta.entry(s).or_default();
        m.color = color.filter(|c| crate::color_ok(*c));
        if m.is_empty() {
            self.scene_meta.remove(&s);
        }
        self.touch();
    }

    /// Une scene vide inseree a la place `at` (les suivantes descendent,
    /// ce qui y joue ou s'y enregistre avec elles).
    pub fn insert_scene(&mut self, at: usize) {
        self.renumber(|s| Some(if s >= at { s + 1 } else { s }));
        self.shift_back(at);
        self.scenes += 1;
    }

    /// La scene `s` recopiee juste sous elle.
    pub fn duplicate_scene(&mut self, s: usize) {
        self.insert_scene(s + 1);
        let row: Vec<(String, Clip)> = self
            .cells
            .iter()
            .filter(|((_, k), _)| *k == s)
            .map(|((g, _), c)| (g.clone(), c.clone()))
            .collect();
        for (g, mut c) in row {
            c.id = self.fresh_id();
            self.cells.insert((g, s + 1), c);
        }
        if let Some(m) = self.scene_meta.get(&s).cloned() {
            self.scene_meta.insert(s + 1, m);
        }
        self.sel.1 = s + 1;
        self.selection.clear();
        self.touch();
    }

    /// Supprime la scene `s` : ses clips partent, ce qui y joue ou s'y
    /// enregistre s'arrete, les suivantes remontent (ce qui y joue continue).
    /// Ctrl+Z la rend entiere, a sa place.
    pub fn delete_scene(&mut self, e: &mut dyn Engine, s: usize) {
        if s >= self.scenes {
            return;
        }
        for c in 0..self.cols.len() {
            self.untake(e, c, s);
            self.unplay(e, c, s);
        }
        let guids: Vec<String> = self
            .cells
            .keys()
            .filter(|k| k.1 == s)
            .map(|k| k.0.clone())
            .collect();
        let row: Vec<(String, Clip)> = guids
            .into_iter()
            .filter_map(|g| self.cells.remove(&(g.clone(), s)).map(|c| (g, c)))
            .collect();
        let meta = self.scene_meta.remove(&s);
        // Une rangee vide sous tout le reste : rien ne bouge, rien a rendre.
        let below = self
            .cells
            .keys()
            .map(|k| k.1)
            .chain(self.scene_meta.keys().copied());
        if !row.is_empty() || meta.is_some() || below.max().is_some_and(|m| m > s) {
            self.remember(Back::Scene(s, row, meta, self.scenes));
        }
        self.renumber(|k| match k.cmp(&s) {
            std::cmp::Ordering::Less => Some(k),
            std::cmp::Ordering::Equal => None,
            std::cmp::Ordering::Greater => Some(k - 1),
        });
        self.scenes = self.scenes.saturating_sub(1);
        self.fit_scenes();
        self.sel.1 = self.sel.1.min(self.scenes - 1);
    }

    /// Deplace (ou copie) une case. Une case pleine a l'arrivee : les deux
    /// s'echangent (une copie la remplace, Ctrl+Z la rend). Un clip
    /// deplace dans sa colonne continue de jouer ; dans une autre, il
    /// arrive arrete.
    pub fn move_cell(
        &mut self,
        e: &mut dyn Engine,
        from: (usize, usize),
        to: (usize, usize),
        copy: bool,
    ) {
        if from == to {
            return;
        }
        let (Some(a), Some(b)) = (self.cols.get(from.0), self.cols.get(to.0)) else {
            return;
        };
        let (ga, gb) = (a.track.guid.clone(), b.track.guid.clone());
        let Some(src) = self.cells.get(&(ga.clone(), from.1)).cloned() else {
            return;
        };
        if copy {
            let mut c = src;
            let id = self.fresh_id();
            c.id = id;
            if let Some(old) = self.cells.insert((gb.clone(), to.1), c) {
                self.remember(Back::Under(gb, to.1, old, id));
            }
            // Une case remplacee pendant qu'elle joue ou attend : sa colonne
            // se tait (ce qui sonnait n'est plus dans la grille).
            let hit = {
                let r = &self.cols[to.0].run;
                r.play.as_ref().is_some_and(|p| p.scene == to.1)
                    || r.next.as_ref().is_some_and(|p| p.scene == to.1)
            };
            if hit {
                self.cut_col(e, to.0);
            }
            self.touch();
            return;
        }
        let dst = self.cells.remove(&(gb.clone(), to.1));
        self.cells.remove(&(ga.clone(), from.1));
        self.cells.insert((gb.clone(), to.1), src);
        let swapped = dst.is_some();
        if let Some(d) = dst {
            self.cells.insert((ga.clone(), from.1), d);
        }
        // Ce qui joue (ou attend) suit sa case dans sa colonne ; une case
        // partie dans une autre colonne y arrive arretee.
        let same = from.0 == to.0;
        let map = |col: usize, s: usize| -> Option<usize> {
            if same {
                if s == from.1 {
                    Some(to.1)
                } else if s == to.1 && swapped {
                    Some(from.1)
                } else {
                    Some(s)
                }
            } else if (col == from.0 && s == from.1) || (col == to.0 && s == to.1 && swapped) {
                None
            } else {
                Some(s)
            }
        };
        let cols: Vec<usize> = if same {
            vec![from.0]
        } else {
            vec![from.0, to.0]
        };
        for col in cols {
            let mut gone = false;
            let run = &mut self.cols[col].run;
            for p in [run.play.as_mut(), run.next.as_mut()].into_iter().flatten() {
                match map(col, p.scene) {
                    Some(s) => p.scene = s,
                    None => gone = true,
                }
            }
            if let Some(d) = run.dub.as_mut() {
                match map(col, d.clip.scene) {
                    Some(s) => d.clip.scene = s,
                    None => gone = true,
                }
            }
            if gone {
                self.cut_col(e, col);
            }
        }
        self.touch();
    }

    /// Le clip d'une case a change (l'editeur, un menu) : s'il joue, la lane
    /// prend ses nouvelles notes sans relance.
    pub fn clip_changed(&mut self, e: &mut dyn Engine, col: usize, scene: usize) {
        self.touch();
        let Some(c) = self.cols.get(col) else { return };
        // Un clip MIDI qui attend sa frontiere : reprogramme avec ses
        // nouvelles notes, a la meme frontiere.
        if let Some(n) = c
            .run
            .next
            .as_ref()
            .filter(|n| n.scene == scene && n.audio.is_none())
        {
            let (tb, tf) = (n.start_b, n.start_f);
            if let Some(clip) = self.clip(col, scene).cloned() {
                self.cancel_next(e, col);
                self.launch_at(e, col, scene, clip, tb, tf);
            }
            return;
        }
        let Some(c) = self.cols.get(col) else { return };
        let Some(p) = &c.run.play else { return };
        if p.scene != scene || p.audio.is_some() {
            return;
        }
        let port = c.port;
        if let Some(clip) = self.clip(col, scene).cloned() {
            let qpb = self.tl.qpb;
            e.lane_update(port, &lane_clip(&clip, qpb));
            if let Some(pp) = self.cols[col].run.play.as_mut() {
                pp.span = clip.span(qpb);
                pp.len = clip.len_beats(qpb);
            }
        }
    }

    /// Ce que l'editeur montre d'une case audio : son fichier, la vitesse a
    /// laquelle elle le joue, et la voix qui le joue. `None` tant que le
    /// fichier se charge (le demander le charge).
    pub fn audio_view(
        &mut self,
        e: &mut dyn Engine,
        col: usize,
        scene: usize,
    ) -> Option<AudioView> {
        let clip = self.clip(col, scene)?.clone();
        let Kind::Audio(a) = &clip.kind else {
            return None;
        };
        let src = e.audio_src(&a.path)?.ok()?;
        // La voix qui joue le fichier d'origine (une version cuite par
        // l'etireur n'est pas le fichier : sa vitesse est 1).
        let playing = self
            .cols
            .get(col)?
            .run
            .play
            .as_ref()
            .filter(|p| p.scene == scene)
            .and_then(|p| Some((p.voice?, p.audio.as_ref()?)))
            .filter(|(_, ap)| ap.src.clip == src.clip)
            .map(|(v, ap)| (v, ap.rate));
        let rate = match playing {
            Some((_, r)) => r,
            None => {
                let (bpm, _) = source_tempo(&clip, &src, self.tl.qpb, self.bpm);
                match (a.tempo, bpm) {
                    (TempoMode::None, _) | (_, None) => 1.0,
                    (_, Some(b)) => self.bpm / b,
                }
            }
        };
        Some(AudioView {
            src,
            qn_per_s: self.bpm / 60.0 / rate.max(1e-6),
            voice: playing.map(|p| p.0),
        })
    }

    /// Une case audio a change (sa region, sa boucle, son gain) : sa passe
    /// suit la region. Si elle joue, sa voix suit tout de suite, a la meme
    /// place dans la mesure : la boucle reste calee sur la grille. Une case
    /// etiree garde sa version cuite jusqu'a son prochain lancement.
    pub fn audio_changed(&mut self, e: &mut dyn Engine, col: usize, scene: usize) {
        self.touch();
        let Some(view) = self.audio_view(e, col, scene) else {
            return;
        };
        let Some(clip) = self.clip(col, scene).cloned() else {
            return;
        };
        let Kind::Audio(a) = &clip.kind else { return };
        let qpb = clip.qpb(self.tl.qpb);
        let sr = view.src.srate.max(1.0);
        let frames = view.src.frames.max(1);
        let start = ((a.offs * sr) as i64).clamp(0, frames - 1);
        let end = if a.len > 0.0 {
            (((a.offs + a.len) * sr) as i64).clamp(start + 1, frames)
        } else {
            frames
        };
        // La passe : la plus courte longueur qui contient la region.
        let region_b = (end - start) as f64 / sr * view.qn_per_s;
        let bars = bars_for(region_b, qpb);
        if let Some(c) = self.clip_mut(col, scene) {
            c.bars = bars;
        }
        let Some(v) = view.voice else { return };
        let fpb = self.tl.fpb;
        let now = e.now();
        let now_b = self.tl.beat(now);
        let out_sr = e.srate().max(1.0);
        let Some(p) = self.cols[col].run.play.as_mut() else {
            return;
        };
        let Some(ap) = p.audio.as_mut() else { return };
        // La place dans la passe, puis la passe neuve, a partir de maintenant.
        let u = (now - p.start_f).max(0) as f64 / fpb.max(1.0);
        let pos = crate::clip_pos(p.span, p.len, p.from, u);
        let len = bars * qpb;
        p.from = pos.rem_euclid(len.max(1e-9));
        p.start_f = now;
        p.start_b = now_b;
        p.len = len;
        p.span = (0.0, len);
        let was_looped = ap.looped;
        ap.start = start;
        ap.end = end;
        ap.gain = a.gain;
        ap.looped = a.looped;
        let here = e.voice_pos(v);
        if here.is_some() {
            e.voice_region(v, start, end, a.looped, a.gain);
        }
        // Une boucle repart a sa place dans la mesure (un saut croise, et
        // seulement s'il en faut un).
        if let (Some(here), true) = (here, a.looped) {
            let spb = fpb * ap.rate * sr / out_sr;
            let want = start as f64 + (p.from * spb).rem_euclid((end - start) as f64);
            if (want - here).abs() > 0.01 * sr {
                e.voice_seek(v, want);
            }
        }
        let np = next_pass_end(p, fpb, now + 1);
        if let Some(ap) = p.audio.as_mut() {
            match (was_looped, a.looped) {
                // Devenue one-shot : ses passes se programment.
                (true, false) => ap.next_pass = np,
                // Un one-shot qui sonne encore boucle sur place ; fini, il
                // repart a la passe suivante.
                (false, true) if here.is_some() => ap.next_pass = i64::MIN,
                (false, false) => ap.next_pass = np,
                _ => {}
            }
        }
    }

    /// Capture la scene : les clips qui jouent (pas ceux qu'on enregistre)
    /// sont copies dans la premiere rangee entierement vide sous la case
    /// choisie (en revenant en haut). Rien n'est ecrase ; rien ne se
    /// relance.
    pub fn capture_scene(&mut self) -> Option<usize> {
        let playing: Vec<(usize, usize)> = self
            .cols
            .iter()
            .enumerate()
            .filter(|(_, c)| c.run.rec.is_none())
            .filter_map(|(i, c)| c.run.play.as_ref().map(|p| (i, p.scene)))
            .filter(|(_, s)| *s != usize::MAX)
            .collect();
        if playing.is_empty() {
            self.say("Nothing plays");
            return None;
        }
        let n = self.scenes + 1;
        let row = (1..=n)
            .map(|k| (self.sel.1 + k) % n)
            .find(|&s| (0..self.cols.len()).all(|c| self.clip(c, s).is_none()))?;
        for (c, s) in playing {
            if let Some(mut clip) = self.clip(c, s).cloned() {
                clip.id = self.fresh_id();
                self.put(c, row, clip);
            }
        }
        self.say(format!("Scene captured into row {}", row + 1));
        Some(row)
    }
}

// ---------------------------------------------------------------------------
// Les calculs
// ---------------------------------------------------------------------------

/// Ferme ce que la piste jouait (a la noire `b`).
fn close_played(log: &mut [Played], track: &str, b: f64) {
    for p in log.iter_mut().rev() {
        if p.track == track && p.end_b.is_none() {
            p.end_b = Some(b.max(p.start_b));
        }
    }
}

impl Session {
    /// Arrange Rec commence : le journal repart, et ce qui joue DEJA y
    /// entre a partir de maintenant, a sa place dans le clip (il n'y
    /// entrait qu'a son prochain lancement).
    pub fn arrange_start(&mut self, now: i64) {
        self.arr_rec = true;
        self.arr_log.clear();
        let fpb = self.tl.fpb.max(1.0);
        let b = self.tl.beat(now);
        for c in &self.cols {
            let Some(p) = &c.run.play else { continue };
            if now < p.start_f {
                continue;
            }
            let Some(clip) = self.cells.get(&(c.track.guid.clone(), p.scene)) else {
                continue;
            };
            let u = (now - p.start_f) as f64 / fpb;
            self.arr_log.push(Played {
                track: c.track.guid.clone(),
                clip: clip.clone(),
                from: crate::clip_pos(p.span, p.len, p.from, u),
                span: p.span,
                len: p.len,
                start_b: b,
                end_b: None,
                audio: p
                    .audio
                    .as_ref()
                    .map(|a| (a.start, a.end, a.src.srate, a.rate, a.looped)),
            });
        }
    }

    /// Le journal d'Arrange Rec, une fois le transport arrete : ce qui a
    /// joue, ferme. Vide tant qu'Arrange Rec tourne.
    pub fn take_arrange(&mut self) -> Vec<Played> {
        if self.arr_rec || self.arr_log.is_empty() {
            return Vec::new();
        }
        std::mem::take(&mut self.arr_log)
            .into_iter()
            .filter(|p| p.end_b.is_some_and(|e| e > p.start_b + 1e-6))
            .collect()
    }
}

/// Les notes que joue un clip pendant `dur` noires, a partir de la position
/// `from` (la premiere passe jusqu'a la fin de la zone qui boucle, puis la
/// zone), en noires depuis son lancement. Une note coupee par la fin.
pub fn unfold(c: &Clip, from: f64, span: (f64, f64), dur: f64) -> Vec<Note> {
    let (a, b) = span;
    let mut out = Vec::new();
    let mut u = 0.0;
    let mut p = from;
    let mut guard = 0;
    while u < dur && guard < 100_000 {
        guard += 1;
        let seg = (b - p).max(0.0);
        if seg <= 1e-9 {
            if b - a <= 1e-9 {
                break;
            }
            p = a;
            continue;
        }
        for n in c.notes() {
            if n.mute || n.start < p - 1e-9 || n.start >= b - 1e-9 {
                continue;
            }
            let s = u + (n.start - p);
            if s >= dur {
                continue;
            }
            let end = (n.start + n.len).min(b);
            let len = (end - n.start).min(dur - s);
            if len > 1e-6 {
                out.push(Note {
                    start: s,
                    len,
                    ..*n
                });
            }
        }
        u += seg;
        p = a;
    }
    out.sort_by(|x, y| x.start.total_cmp(&y.start));
    out
}

/// Le clip tel que la lane le joue (la lane tire les notes probables a
/// chaque passe).
pub fn lane_clip(c: &Clip, qpb: f64) -> LaneClip {
    let len = c.len_beats(qpb);
    LaneClip {
        id: c.id,
        notes: c
            .notes()
            .iter()
            .filter(|n| n.start < len && !n.mute)
            .map(|n| (n.start, n.len, n.chan, n.pitch, n.vel, n.prob))
            .collect(),
        len,
        brace: c.span(qpb),
        looped: true,
    }
}

/// La region d'une case audio, en secondes.
fn region_seconds(a: &crate::clip::Audio, src: &AudioSrc) -> f64 {
    let total = src.frames as f64 / src.srate.max(1.0);
    let len = if a.len > 0.0 { a.len } else { total - a.offs };
    len.clamp(0.0, (total - a.offs).max(0.0))
}

/// Le tempo d'une source, et d'ou il vient.
pub fn source_tempo(c: &Clip, src: &AudioSrc, qpb: f64, project: f64) -> (Option<f64>, TempoWhy) {
    let Kind::Audio(a) = &c.kind else {
        return (None, TempoWhy::Unknown);
    };
    if let Some(b) = a.src_bpm {
        return (Some(b), TempoWhy::Set);
    }
    if let Some(b) = src.file_bpm {
        return (Some(b), TempoWhy::File);
    }
    let name = std::path::Path::new(&a.path)
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let secs = region_seconds(a, src);
    if let Some(b) = tempo_from_name(&name) {
        // « Assez long pour ETRE une boucle a ce tempo » : un kick de 0,3 s
        // nomme 128 n'est pas repitche.
        if secs * b / 60.0 >= 0.9 {
            return (Some(b), TempoWhy::Name);
        }
    }
    if let Some(b) = tempo_from_length(secs, qpb, project) {
        return (Some(b), TempoWhy::Guess);
    }
    (None, TempoWhy::Unknown)
}

/// Le taux qui fait remplir EXACTEMENT la passe a la region, si elle en est
/// a 2 % pres (au-dela, c'est une queue, pas une erreur de longueur).
fn rate_for_pass(a: &AudioPlay, pass_s: f64) -> Option<f64> {
    let region_s = (a.end - a.start) as f64 / a.src.srate.max(1.0);
    if region_s <= 0.0 || pass_s <= 0.0 {
        return None;
    }
    let played = region_s / a.rate;
    if ((played - pass_s) / pass_s).abs() <= 0.02 {
        Some(region_s / pass_s)
    } else {
        None
    }
}

/// Les mesures d'une prise arretee apres `el` noires : celle du dessus ; un
/// arret juste apres une barre (la tolerance d'un lancement) compte pour elle.
fn bars_up(el: f64, qpb: f64) -> f64 {
    let tol = (qpb / 8.0).min(0.25);
    ((el - tol) / qpb).ceil().max(1.0)
}

/// La fin de la passe en cours (ou de la suivante) apres le frame `after`.
fn next_pass_end(p: &Play, fpb: f64, after: i64) -> i64 {
    let first = (p.span.1 - p.from).max(0.0);
    let span = (p.span.1 - p.span.0).max(1e-9);
    let first_end = p.start_f + (first * fpb).round() as i64;
    if after <= first_end {
        return first_end;
    }
    let k = ((after - first_end) as f64 / (span * fpb)).ceil();
    first_end + (k * span * fpb).round() as i64
}

/// Les notes d'une prise (frames depuis son debut) : un debut et sa fin
/// font une note ; une note encore tenue finit a `beats`. Le canal 16 est
/// celui des apercus (jamais pris).
pub fn notes_of(evs: &[(i64, [u8; 3])], fpb: f64, beats: f64) -> Vec<Note> {
    let mut open: HashMap<(u8, u8), (f64, u8)> = HashMap::new();
    let mut out = Vec::new();
    let mut last = 0.0f64;
    for &(f, m) in evs {
        let st = m[0] & 0xF0;
        let ch = m[0] & 0x0F;
        if ch == 15 {
            continue;
        }
        let b = f as f64 / fpb;
        last = last.max(b);
        let on = st == 0x90 && m[2] > 0;
        let off = st == 0x80 || (st == 0x90 && m[2] == 0);
        if on {
            // Une hauteur rejouee ferme la precedente.
            if let Some((s, v)) = open.remove(&(ch, m[1])) {
                out.push(note(s, b, m[1], v, ch));
            }
            open.insert((ch, m[1]), (b, m[2]));
        } else if off {
            if let Some((s, v)) = open.remove(&(ch, m[1])) {
                out.push(note(s, b, m[1], v, ch));
            }
        }
    }
    let end = if beats.is_finite() { beats } else { last };
    for ((ch, p), (s, v)) in open {
        out.push(note(s, end.max(s + 0.05), p, v, ch));
    }
    out.retain(|n| n.start < end.max(1e-9) || !beats.is_finite());
    out.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.pitch.cmp(&b.pitch)));
    out
}

fn note(s: f64, e: f64, pitch: u8, vel: u8, chan: u8) -> Note {
    let len = e - s;
    Note {
        start: s.max(0.0),
        len: if len < 0.02 { 0.05 } else { len },
        pitch,
        vel: vel.max(1),
        chan,
        prob: 100,
        mute: false,
    }
}
