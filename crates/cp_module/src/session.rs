//! CP Session dans REAPER : la grille des clips, a la place de
//! l'arrangement, dans un docker ou flottante.
//!
//! - Les colonnes sont les pistes montrees dans la console ; chacune joue sur
//!   son port du moteur, dans sa piste (ses effets, son volume, ses envois).
//! - Les clips vivent dans le projet (`ProjExtState`, section
//!   `CP_Session2`) ; un projet de l'ancienne Session est repris.
//! - Les clips MIDI jouent par les lanes du chargeur (l'extension) : sans
//!   elle (un chargeur plus ancien, REAPER pas redemarre), la Session le dit.
//!
//! Le modele est `cp_session`, la vue `cp_sessionview` ; ici, le lien a
//! REAPER et au moteur.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Instant;

use cp_abi::{
    LaneNote, PLACE_ARRANGE, PLACE_HELD, VIEW_DOCK, VIEW_FLOAT, VIEW_PLACED, WM_CP_ACCEL,
    WM_CP_FRAME,
};
use cp_gfx::IRect;
use cp_session::clip::{LENGTHS, length_label};
use cp_session::{
    AudioSrc, CellState, Clip, ClockMode, Engine, Hush, Input, Kind, LaneClip, Motion, Quant,
    RecPoll, Session, TempoMode, TrackInfo, Undone,
};
use cp_sessionview::{Act, Hit, Paint, Strip, View, geo};
use cp_sys::fxb::MASTER;
use cp_sys::module::{AudioLoad, HostRef, key_event};
use cp_sys::reaper::Reaper;
use cp_sys::sess::{SessTrack, input_label, midi_out_label};
use cp_sys::transport::play;
use cp_sys::ui::{self, MenuItem};
use cp_ui::pop::Pop;

use crate::ask::Ask;

pub(crate) mod key;
mod mix;
mod paint;
mod pattern;
mod takes;
mod test;

use key::POP_KEY;

/// Le popover du panneau « Region and gain » (les autres sont des questions
/// rejouees).
const POP_REGION: u32 = 2;
/// Le panneau d'un envoi (`mix`).
const POP_SEND: u32 = 3;
use cp_sys::win::{self, Hwnd, WinMsg};
use cp_ui::{Button, Ev, Theme};

use crate::gtab::{LOOK, selftest};
use crate::modkey::reaper_mods_of;
use crate::{App, Place, SECTION, WinOp, hi16, lo16, msg};

const TITLE: &str = "Session";
const IDENT: &str = "cp_studio_session";

// ---------------------------------------------------------------------------
// Le moteur, vu de la Session
// ---------------------------------------------------------------------------

/// Un fichier dans le moteur.
#[derive(Clone, Debug, Default)]
struct AudioEntry {
    ticket: u32,
    clip: u32,
    frames: i64,
    srate: f64,
    file_bpm: Option<f64>,
    err: Option<String>,
}

/// Les fichiers des cases, charges une fois ; les regions etirees, cuites
/// une fois.
#[derive(Default)]
pub(crate) struct AudioCache {
    files: HashMap<String, AudioEntry>,
    /// (clip, debut, fin, tempo en millioniemes) -> la version cuite.
    baked: HashMap<(u32, i64, i64, i64), AudioEntry>,
    /// Les deux sons du decompte (un temps, le premier), une fois ecrits.
    click: Option<[String; 2]>,
}

/// Le moteur du chargeur, tel que la Session le demande.
struct Eng<'a> {
    host: HostRef,
    r: Reaper,
    cache: &'a mut AudioCache,
}

impl Engine for Eng<'_> {
    fn now(&self) -> i64 {
        self.host.audio_now()
    }
    fn srate(&self) -> f64 {
        let s = self.host.audio_srate();
        if s > 1.0 { s } else { 48000.0 }
    }
    fn has_lanes(&self) -> bool {
        self.host.ext().is_some()
    }
    fn ports(&self) -> u32 {
        self.host.ports()
    }
    fn route(&mut self, port: u32, track: &str) -> bool {
        self.host.audio_route(port, Some(track))
    }
    fn lane_play(&mut self, port: u32, clip: &LaneClip, from: f64, fpb: f64, at: i64) -> bool {
        let notes = lane_notes(clip);
        self.host.lane_play(
            port,
            clip.id,
            &notes,
            clip.len,
            clip.brace,
            clip.looped,
            from,
            fpb,
            Some(at),
        )
    }
    fn lane_update(&mut self, port: u32, clip: &LaneClip) -> bool {
        let notes = lane_notes(clip);
        self.host
            .lane_update(port, clip.id, &notes, clip.len, clip.brace, clip.looped)
    }
    fn lane_stop(&mut self, port: u32, at: i64) -> bool {
        self.host.lane_stop(port, Some(at))
    }
    fn lane_cancel(&mut self, port: u32) {
        self.host.lane_cancel(port);
    }
    fn lane_rate(&mut self, port: u32, fpb: f64, at: i64) {
        self.host.lane_rate(port, fpb, Some(at));
    }
    fn audio_src(&mut self, path: &str) -> Option<Result<AudioSrc, String>> {
        let host = self.host;
        let e = self.cache.files.entry(path.to_string()).or_default();
        if let Some(err) = &e.err {
            return Some(Err(err.clone()));
        }
        if e.clip == 0 {
            if e.ticket == 0 {
                if !std::path::Path::new(path).is_file() {
                    e.err = Some("file not found".into());
                    return Some(Err("file not found".into()));
                }
                e.ticket = host.audio_load(path);
                e.file_bpm = self.r.file_tempo(path);
            }
            match host.audio_poll(e.ticket) {
                AudioLoad::Pending => return None,
                AudioLoad::Failed(m) => {
                    e.err = Some(m.clone());
                    return Some(Err(m));
                }
                AudioLoad::Ready(c) => {
                    e.clip = c;
                    if let Some(i) = host.audio_info(c) {
                        e.frames = i.frames;
                        e.srate = i.srate;
                    }
                }
            }
        }
        Some(Ok(AudioSrc {
            clip: e.clip,
            frames: e.frames,
            srate: if e.srate > 1.0 { e.srate } else { 48000.0 },
            file_bpm: e.file_bpm,
        }))
    }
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
    ) -> Option<u32> {
        let v = self
            .host
            .audio_play_at(port, src.clip, start, end, looped, gain, Some(at));
        if v == 0 {
            return None;
        }
        if (rate - 1.0).abs() > 1e-9 {
            // Hors vitesse 1 : l'interpolation haute qualite.
            self.host.audio_set(v, 19, 1.0);
            self.host.audio_set(v, 0, rate);
        }
        Some(v)
    }
    fn voice_stop(&mut self, voice: u32, at: Option<i64>, fade_s: f64) {
        match at {
            Some(a) => self.host.audio_stop_at(voice, a, fade_s),
            None => self.host.audio_stop(voice, fade_s),
        }
    }
    fn voice_keep(&mut self, voice: u32) {
        if self.host.ext().is_some() {
            self.host.audio_stop_at(voice, i64::MAX, 0.005);
        }
    }
    fn voice_rate(&mut self, voice: u32, rate: f64) {
        self.host.audio_set(voice, 0, rate);
    }
    fn release_clip(&mut self, clip: u32) {
        self.host.audio_release(clip);
    }
    fn voice_seek(&mut self, voice: u32, pos: f64) {
        // Param::Pos : un saut croise sur 5 ms dans le moteur.
        self.host.audio_set(voice, 7, pos.max(0.0));
    }
    fn voice_region(&mut self, voice: u32, start: i64, end: i64, looped: bool, gain: f64) {
        // Param::LoopStart, LoopEnd, Loop, Gain : la voix continue la ou
        // elle en est.
        self.host.audio_set(voice, 3, start as f64);
        self.host.audio_set(voice, 4, end as f64);
        self.host
            .audio_set(voice, 8, if looped { 1.0 } else { 0.0 });
        self.host.audio_set(voice, 1, gain);
    }
    fn voice_pos(&mut self, voice: u32) -> Option<f64> {
        // Etats du moteur : 1 attend son depart, 2 sonne (3 : son fondu de
        // sortie, 0 : libre).
        self.host
            .audio_voice(voice)
            .filter(|&(_, st)| st == 1 || st == 2)
            .map(|(p, _)| p)
    }
    fn midi_rec_start(&mut self, dev: i32, at: i64) -> u32 {
        self.host.midi_rec_start(dev, Some(at))
    }
    fn midi_rec_stop(&mut self, id: u32, at: i64) {
        self.host.midi_rec_stop(id, Some(at));
    }
    fn midi_rec_take(&mut self, id: u32) -> Option<Vec<(i64, [u8; 3])>> {
        let evs = self.host.midi_rec_take(id)?;
        Some(evs.into_iter().map(|e| (e.frame, e.msg)).collect())
    }
    fn audio_rec_start(&mut self, ch0: i32, ch1: i32, at: i64) -> u32 {
        self.host.rec_start(ch0, ch1, Some(at))
    }
    fn audio_rec_stop(&mut self, id: u32, at: i64) {
        self.host.rec_stop(id, Some(at));
    }
    fn audio_rec_poll(&mut self, id: u32) -> RecPoll {
        let (st, v) = self.host.rec_state(id);
        match st {
            cp_abi::REC_RECORDING => RecPoll::Recording,
            cp_abi::REC_READY => {
                let clip = v as u32;
                let (frames, srate) = self
                    .host
                    .audio_info(clip)
                    .map_or((0, 48000.0), |i| (i.frames, i.srate));
                RecPoll::Ready(AudioSrc {
                    clip,
                    frames,
                    srate,
                    file_bpm: None,
                })
            }
            _ => RecPoll::Failed,
        }
    }
    fn stretched(&mut self, src: &AudioSrc, start: i64, end: i64, tempo: f64) -> Option<AudioSrc> {
        let host = self.host;
        let key = (src.clip, start, end, (tempo * 1e6).round() as i64);
        let e = self.cache.baked.entry(key).or_default();
        if e.err.is_some() {
            return None;
        }
        if e.clip == 0 {
            if e.ticket == 0 {
                e.ticket = host.audio_stretch(src.clip, start, end, tempo, 1.0);
                if e.ticket == 0 {
                    e.err = Some("refused".into());
                    return None;
                }
            }
            match host.audio_poll(e.ticket) {
                AudioLoad::Pending => return None,
                AudioLoad::Failed(m) => {
                    e.err = Some(m);
                    return None;
                }
                AudioLoad::Ready(c) => {
                    e.clip = c;
                    if let Some(i) = host.audio_info(c) {
                        e.frames = i.frames;
                        e.srate = i.srate;
                    }
                }
            }
        }
        Some(AudioSrc {
            clip: e.clip,
            frames: e.frames,
            srate: if e.srate > 1.0 { e.srate } else { src.srate },
            file_bpm: None,
        })
    }
    fn take_max(&self) -> i64 {
        takes::TAKE_MAX
    }
    fn click(&mut self, at: i64, accent: bool) -> Option<u32> {
        self.click_at(at, accent)
    }
    fn save_take(&mut self, clip: u32, name: &str) -> Option<String> {
        let dir = self
            .r
            .record_path()
            .or_else(|| self.r.project_dir())
            .unwrap_or_else(std::env::temp_dir);
        let safe: String = name
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || c == ' ' || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let path: PathBuf = dir.join(format!("{} {stamp}.wav", safe.trim()));
        let p = path.to_string_lossy().to_string();
        if !self.host.clip_save(clip, &p) {
            return None;
        }
        // Le clip de la prise sert tel quel : pas de second decodage.
        let (frames, srate) = self
            .host
            .audio_info(clip)
            .map_or((0, 48000.0), |i| (i.frames, i.srate));
        self.cache.files.insert(
            p.clone(),
            AudioEntry {
                ticket: 0,
                clip,
                frames,
                srate,
                file_bpm: None,
                err: None,
            },
        );
        Some(p)
    }
}

fn lane_notes(c: &LaneClip) -> Vec<LaneNote> {
    c.notes
        .iter()
        .map(|&(start, len, chan, pitch, vel, prob)| LaneNote {
            start,
            len,
            chan,
            pitch,
            vel,
            // La probabilite : le premier octet de reserve (100 : toujours).
            pad: [prob.min(100), 0, 0, 0, 0],
        })
        .collect()
}

/// L'entree d'une piste, pour la Session.
fn input_of(v: i32) -> Input {
    if v < 0 {
        return Input::None;
    }
    if v & 4096 != 0 {
        let dev = (v >> 5) & 63;
        // 63 : toutes ; 62 : le clavier virtuel (pas une entree materielle :
        // les prises lisent toutes les entrees).
        return Input::Midi(if dev >= 62 { -1 } else { dev });
    }
    let c = v & 1023;
    if c >= 512 {
        return Input::None;
    }
    if v & 1024 != 0 {
        Input::Audio(c, c + 1)
    } else {
        Input::Audio(c, -1)
    }
}

// ---------------------------------------------------------------------------
// L'application
// ---------------------------------------------------------------------------

pub(crate) struct SWin {
    pub hwnd: Hwnd,
    pub place: Place,
    frame: crate::frame::Frame,
    theme: Theme,
    theme_key: Vec<Option<(u8, u8, u8)>>,
    tracking: bool,
    closing: bool,
    tip: Option<crate::tip::Tip>,
    hover: (Hit, Instant),
}

/// Les actions de la Session dans la liste de REAPER.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SesCmd {
    Launch,
    SceneNext,
    Scene(usize),
    StopCol,
    StopAll,
    Panic,
    Capture,
    ArrangeRec,
    Overdub,
    Up,
    Down,
    Left,
    Right,
}

/// Les declare a REAPER (une fois, au chargement du module).
pub(crate) fn register_actions(host: &HostRef) -> Vec<(i32, SesCmd)> {
    let mut v = Vec::new();
    let mut add = |id: String, name: String, c: SesCmd| {
        let k = host.register_action(&id, &name);
        if k != 0 {
            v.push((k, c));
        }
    };
    let base: [(&str, &str, SesCmd); 12] = [
        ("LAUNCH", "launch or stop the selected clip", SesCmd::Launch),
        (
            "SCENE_NEXT",
            "launch the selected scene, then select the next",
            SesCmd::SceneNext,
        ),
        ("STOP_COL", "stop the selected column", SesCmd::StopCol),
        ("STOP_ALL", "stop all clips", SesCmd::StopAll),
        ("PANIC", "panic", SesCmd::Panic),
        (
            "CAPTURE",
            "capture the playing clips into a scene",
            SesCmd::Capture,
        ),
        ("ARRANGE_REC", "Arrange Rec", SesCmd::ArrangeRec),
        ("OVERDUB", "overdub the selected column", SesCmd::Overdub),
        ("SEL_UP", "select up", SesCmd::Up),
        ("SEL_DOWN", "select down", SesCmd::Down),
        ("SEL_LEFT", "select left", SesCmd::Left),
        ("SEL_RIGHT", "select right", SesCmd::Right),
    ];
    for (id, name, c) in base {
        add(
            format!("CPSTUDIO_SES_{id}"),
            format!("CP Studio: Session - {name}"),
            c,
        );
    }
    for n in 1..=8 {
        add(
            format!("CPSTUDIO_SES_SCENE_{n}"),
            format!("CP Studio: Session - launch scene {n}"),
            SesCmd::Scene(n - 1),
        );
    }
    v
}

pub(crate) struct SPart {
    /// Les questions (menus, noms) en popover : le geste a rejouer.
    pub ask: crate::ask::Asker<Act>,
    /// La case dont le panneau « Region and gain » est ouvert.
    region: Option<(usize, usize)>,
    /// L'envoi (colonne, rang) dont le panneau est ouvert.
    send_pop: Option<(usize, usize)>,
    /// Le panneau d'une ecoute (`key`), s'il est ouvert.
    key_pop: Option<key::KeyPop>,
    /// Un geste qui dure : son pas d'annulation, ouvert.
    edit: Option<&'static str>,
    pub ses: Session,
    pub view: View,
    pub win: Option<SWin>,
    pub place: Place,
    cache: AudioCache,
    strips: Vec<Strip>,
    /// Par tranche, la vraie place de chaque effet montre (les effets du
    /// systeme -- FX Constellation, ses sources -- ne se montrent pas).
    strip_fx: Vec<Vec<usize>>,
    /// Les memes tranches dans REAPER : ce que chaque effet est et ecoute ;
    /// ou va le son de chaque colonne.
    at: Vec<key::ColAt>,
    feeds: Vec<Vec<usize>>,
    /// Le reglage qui suit l'audio dans un effet (sa recherche est longue) :
    /// son GUID, le compteur du projet, ce qu'on a trouve.
    follow: HashMap<String, (i32, Option<(usize, i32)>)>,
    /// Les effets plies (lus du projet au premier besoin).
    folds: Option<HashSet<String>>,
    /// Les tiers a entree laterale deja vus (leur nom de REAPER).
    ears: std::collections::BTreeSet<String>,
    /// Les hauteurs relues d'avant la tranche en mini-appareils : relevees
    /// une fois, a noter.
    raised: bool,
    /// Le projet lu (son onglet, son fichier).
    proj: Option<(usize, String)>,
    state_seen: i32,
    saved: u64,
    dirty_at: Option<Instant>,
    flash: Option<(String, Instant)>,
    t0: Instant,
    ticks: u32,
    /// Les noms des entrees et sorties (relus de temps en temps).
    ins_audio: Vec<String>,
    ins_midi: Vec<(i32, String)>,
    outs_midi: Vec<(i32, String)>,
    /// La case ouverte dans l'editeur.
    pub editing: Option<(String, usize)>,
    /// L'entree de chaque colonne (`I_RECINPUT`), le dernier message MIDI
    /// lu de l'historique de REAPER, l'heure de la derniere retombee.
    in_raw: Vec<i32>,
    /// Le master se montre, sous les scenes (garde).
    pub master: bool,
    midi_seq: i32,
    midi_t: Instant,
    /// Les departs deja vus (piste, frame, clip) : un depart neuf reprend la
    /// piste a l'arrangement, une seule fois.
    hush_seen: HashSet<(String, i64, u64)>,
}

impl SPart {
    pub fn new(r: &Reaper) -> SPart {
        let place = Place::from_key(&r.ext_get(SECTION, "ses_place").unwrap_or_default())
            .unwrap_or(Place::Arrange);
        let mut view = View::new();
        if let Some(h) = r
            .ext_get(SECTION, "ses_mixer")
            .and_then(|v| v.parse::<f32>().ok())
        {
            view.mixer_h = h.max(0.0);
        }
        let num = |k: &str| r.ext_get(SECTION, k).and_then(|v| v.parse::<f32>().ok());
        if let Some(h) = num("ses_fxh") {
            view.fx_h = h.max(0.0);
        }
        if let Some(h) = num("ses_sendh") {
            view.sends_h = h.max(0.0);
        }
        // Des hauteurs d'avant les mini-appareils (une ligne par effet) : une
        // fois, au moins celles d'aujourd'hui ; ensuite, celles qu'on tire.
        let raised = r.ext_get(SECTION, "ses_strip").as_deref() != Some("2");
        if raised {
            view.mixer_h = view.mixer_h.max(geo::MIXER);
            view.fx_h = view.fx_h.max(geo::FX_H);
            view.sends_h = view.sends_h.max(geo::SENDS_H);
        }
        SPart {
            ses: Session::new(),
            view,
            win: None,
            place,
            cache: AudioCache::default(),
            strips: Vec::new(),
            master: r.ext_get(SECTION, "ses_master").as_deref() != Some("0"),
            strip_fx: Vec::new(),
            at: Vec::new(),
            feeds: Vec::new(),
            follow: HashMap::new(),
            folds: None,
            ears: r
                .ext_get(SECTION, "ses_ears")
                .unwrap_or_default()
                .split('\t')
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect(),
            raised,
            ask: Default::default(),
            region: None,
            send_pop: None,
            key_pop: None,
            edit: None,
            proj: None,
            state_seen: i32::MIN,
            saved: 0,
            dirty_at: None,
            flash: None,
            t0: Instant::now(),
            ticks: 0,
            in_raw: Vec::new(),
            midi_seq: 0,
            midi_t: Instant::now(),
            ins_audio: Vec::new(),
            ins_midi: Vec::new(),
            outs_midi: Vec::new(),
            editing: None,
            hush_seen: HashSet::new(),
        }
    }
}

impl App {
    fn ses_keep(&self, key: &str, value: &str) {
        if !selftest() {
            self.keep(key, value);
        }
    }

    /// Le moteur et la Session, ensemble (une methode du modele qui commande
    /// le moteur).
    pub(crate) fn ses_with<T>(&mut self, f: impl FnOnce(&mut Session, &mut dyn Engine) -> T) -> T {
        let mut e = Eng {
            host: self.host,
            r: self.r,
            cache: &mut self.ses.cache,
        };
        f(&mut self.ses.ses, &mut e)
    }

    pub(crate) fn ses_say(&mut self, s: impl Into<String>) {
        self.ses.flash = Some((s.into(), Instant::now()));
        self.ses.view.mark();
    }

    // -----------------------------------------------------------------------
    // Le projet
    // -----------------------------------------------------------------------

    /// Le projet a change (un autre onglet, un autre fichier) : tout ce qui
    /// joue se tait, la grille se relit.
    fn ses_project(&mut self) {
        let id = self.r.project_id();
        if self.ses.proj.as_ref() == Some(&id) {
            return;
        }
        if self.ses.proj.is_some() {
            self.ses_with(|s, e| s.panic(e));
            self.ses_save_now();
        }
        self.ses.proj = Some(id);
        self.ses.folds = None;
        let r = self.r;
        let mut s = Session::new();
        let has_new = r.proj_ext_get(cp_session::SECTION, "grid").is_some()
            || r.proj_ext_get(cp_session::SECTION, "cfg").is_some();
        s.load(&|k| r.proj_ext_get(cp_session::SECTION, k));
        // L'ancienne Session : ses cases, par le GUID de la piste de chaque
        // colonne.
        let mut imported = 0;
        if !has_new {
            if let Some(old) = r.proj_ext_get("CP_Session", "grid") {
                imported = s.import_old(&old, &|t| {
                    r.proj_ext_get("CP_Loop", &format!("dest{t}"))
                        .filter(|g| !g.is_empty())
                });
            }
        }
        self.ed.hist.clear();
        // Ce qui jouait (ports, voix) reste au moteur ; la nouvelle grille
        // ne joue rien.
        let tracks = self.ses_tracks();
        let mut e = Eng {
            host: self.host,
            r: self.r,
            cache: &mut self.ses.cache,
        };
        s.set_tracks(&mut e, tracks);
        s.apply_pending_motion();
        self.ses.ses = s;
        self.ses.saved = self.ses.ses.dirty;
        if imported > 0 {
            self.ses_say(format!("{imported} clips taken from the old Session"));
            self.ses.saved = u64::MAX;
            self.ses.dirty_at = Some(Instant::now());
        }
        self.ses.view.mark();
    }

    /// Les pistes qui sont des colonnes : celles que la console montre (pas
    /// les pistes de son de la Session).
    fn ses_tracks(&mut self) -> Vec<TrackInfo> {
        let all = self.r.session_tracks(false);
        // Les pistes de son : marquees « session:sound:<piste> ».
        let sounds: HashMap<String, String> = all
            .iter()
            .filter_map(|t| {
                let m = t.mark.as_deref()?.strip_prefix("session:sound:")?;
                Some((m.to_string(), t.guid.clone()))
            })
            .collect();
        all.into_iter()
            .filter(|t| {
                t.show
                    && !t
                        .mark
                        .as_deref()
                        .is_some_and(|m| m.starts_with("session:sound"))
            })
            .map(|t| TrackInfo {
                sound: sounds.get(&t.guid).cloned(),
                guid: t.guid,
                name: if t.name.is_empty() {
                    format!("Track {}", t.index + 1)
                } else {
                    t.name
                },
                color: t.color,
                armed: t.armed,
                input: input_of(t.input),
                instrument: t.instrument,
            })
            .collect()
    }

    /// Une colonne dont la piste porte un instrument et qui a des cases
    /// audio : une piste de son, soeur juste apres elle (l'instrument
    /// avalerait le son ; dans un dossier, l'enfant passerait par lui).
    fn ses_sound_tracks(&mut self) {
        let need: Vec<(String, String)> = self
            .ses
            .ses
            .cols
            .iter()
            .filter(|c| !c.held && c.track.instrument && c.track.sound.is_none())
            .filter(|c| {
                self.ses
                    .ses
                    .cells
                    .iter()
                    .any(|(k, v)| k.0 == c.track.guid && !v.is_midi())
            })
            .map(|c| (c.track.guid.clone(), c.track.name.clone()))
            .collect();
        if need.is_empty() {
            return;
        }
        let r = self.r;
        r.undo_begin();
        for (g, name) in need {
            let all = r.session_tracks(false);
            let Some(t) = all.iter().find(|t| t.guid == g) else {
                continue;
            };
            // Juste apres la piste (et apres ses enfants, si c'est un
            // dossier : la soeur ne doit pas y entrer).
            let mut idx = t.index + 1;
            if t.depth > 0 {
                let mut d = t.depth;
                for x in all.iter().skip((t.index + 1) as usize) {
                    idx = x.index + 1;
                    d += x.depth;
                    if d <= 0 {
                        break;
                    }
                }
            }
            if let Some(s) = r.insert_track(idx, &format!("{name} audio")) {
                r.set_track_ext(&s, "CP", &format!("session:sound:{g}"));
                self.host.info(&format!(
                    "Session : piste de son pour « {name} » (elle porte un instrument)"
                ));
            }
        }
        r.undo_end("CP Session: sound track", -1);
    }

    /// Les tranches, dans l'ordre des colonnes. `fx` : leurs effets aussi
    /// (d'office quand les colonnes ont change).
    fn ses_strips(&mut self, fx: bool) {
        let guids = self.ses_strip_guids();
        let same = self.ses.at.len() == guids.len()
            && (guids.iter().zip(&self.ses.at)).all(|(g, a)| self.r.xc_track(g) == a.t);
        let fx = fx || !same;
        let master = self.ses.master.then(|| self.r.session_master(fx)).flatten();
        let tr: HashMap<String, SessTrack> = self
            .r
            .session_tracks(fx)
            .into_iter()
            .chain(master)
            .map(|t| (t.guid.clone(), t))
            .collect();
        // Les effets d'abord : les envois disent lequel les ecoute.
        let rows = if fx { self.ses_rows(&tr) } else { Vec::new() };
        for (i, row) in rows.into_iter().enumerate() {
            match self.ses.strips.get_mut(i) {
                Some(s) => s.fx = row,
                None => self.ses.strips.push(Strip {
                    fx: row,
                    ..Strip::default()
                }),
            }
        }
        let mut strips = Vec::with_capacity(guids.len());
        let mut ins = Vec::with_capacity(guids.len());
        for (i, g) in guids.iter().enumerate() {
            let Some(t) = tr.get(g) else {
                strips.push(Strip::default());
                ins.push(-1);
                continue;
            };
            let old = self.ses.strips.get(i);
            if g == MASTER {
                ins.push(-1);
                strips.push(Strip {
                    master: true,
                    vol: t.vol,
                    pan: t.pan,
                    mute: t.mute,
                    auto: t.auto,
                    meter: t.peak,
                    selected: t.selected,
                    fx: old.map(|s| s.fx.clone()).unwrap_or_default(),
                    ..Strip::default()
                });
                continue;
            }
            ins.push(t.input);
            // Les envois : ou ils vont, leur niveau, l'effet qui les ecoute.
            let sends = (self.r.xc_track(g))
                .map(|tk| self.ses_send_rows(tk))
                .unwrap_or_default();
            strips.push(Strip {
                master: false,
                sends,
                vol: t.vol,
                pan: t.pan,
                mute: t.mute,
                solo: t.solo,
                auto: t.auto,
                input: input_label(t.input, &self.ses.ins_audio, &self.ses.ins_midi),
                midi_out: midi_out_label(t.midi_out, &self.ses.outs_midi),
                monitor: t.monitor,
                meter: t.peak,
                midi_in: t.input >= 0 && t.input & 4096 != 0,
                selected: t.selected,
                midi: old.map_or(0.0, |s| s.midi),
                fx: old.map(|s| s.fx.clone()).unwrap_or_default(),
                feeds: self.ses.feeds.get(i).cloned().unwrap_or_default(),
            });
        }
        self.ses.strips = strips;
        self.ses.in_raw = ins;
        let peaks = tr.into_iter().map(|(g, t)| (g, t.peak)).collect();
        self.ses_live(&peaks);
    }

    /// Ce qui arrive sur les entrees MIDI (claviers, clavier virtuel), lu
    /// de l'historique de REAPER : le temoin de chaque colonne dont
    /// l'entree le prend s'allume (la velocite), puis retombe.
    fn ses_midi_act(&mut self) {
        let now = Instant::now();
        let dt = now.duration_since(self.ses.midi_t).as_secs_f32().min(0.5);
        self.ses.midi_t = now;
        let (seq, evs) = self.r.recent_midi_input(self.ses.midi_seq);
        self.ses.midi_seq = seq;
        let fall = (-dt / 0.2).exp();
        let ses = &mut self.ses;
        let mut changed = false;
        for (i, st) in ses.strips.iter_mut().enumerate() {
            let mut v = if st.midi > 0.005 { st.midi * fall } else { 0.0 };
            if st.midi_in {
                let inp = ses.in_raw.get(i).copied().unwrap_or(-1);
                for (dev, m) in &evs {
                    if !midi_input_takes(inp, *dev, m[0]) {
                        continue;
                    }
                    v = v.max(match m[0] & 0xF0 {
                        0x90 if m[2] > 0 => m[2] as f32 / 127.0,
                        0xB0 | 0xD0 | 0xE0 => 0.25,
                        _ => 0.0,
                    });
                }
            }
            if (v - st.midi).abs() > 1e-4 {
                st.midi = v;
                changed = true;
            }
        }
        if changed {
            ses.view.mark();
        }
    }

    fn ses_save_now(&mut self) {
        if selftest() && self.ses.proj.as_ref().is_some_and(|p| p.1.is_empty()) {
            // L'auto-test ecrit aussi (un projet sans nom).
        }
        for (k, v) in self.ses.ses.save() {
            self.r.proj_ext_set(cp_session::SECTION, k, &v);
        }
        self.r.mark_dirty();
        self.ses.saved = self.ses.ses.dirty;
        self.ses.dirty_at = None;
    }

    // -----------------------------------------------------------------------
    // Le battement
    // -----------------------------------------------------------------------

    /// L'horloge de la Session suit REAPER : le tempo, la signature, et en
    /// Follow la position du transport.
    fn ses_clock(&mut self) {
        let r = self.r;
        let h = self.host;
        let ps = r.play_state();
        let playing = ps & play::PLAYING != 0 && ps & play::PAUSED == 0;
        // Le frame du moteur et la position du bloc qu'il prepare, lus
        // ensemble (le meme bloc).
        let mut now = h.audio_now();
        let mut pos = 0.0;
        for _ in 0..3 {
            pos = if playing {
                r.play_position2()
            } else {
                r.cursor_position()
            };
            let n2 = h.audio_now();
            if n2 == now {
                break;
            }
            now = n2;
        }
        let qn = r.time_to_qn(pos);
        let (_, (num, den), bpm) = r.measure_at(pos);
        let rate = if playing {
            r.play_rate().max(0.01)
        } else {
            1.0
        };
        let srate = {
            let s = h.audio_srate();
            if s > 1.0 { s } else { 48000.0 }
        };
        let fpb = srate * 60.0 / (bpm.max(1.0) * rate);
        let qpb = num as f64 * 4.0 / den.max(1) as f64;
        self.ses.ses.unit = 4.0 / den.max(1) as f64;
        self.ses_with(|s, e| s.sync_clock(e, now, qn, fpb, qpb, playing));
    }

    pub(crate) fn ses_tick(&mut self) {
        self.ses.ticks = self.ses.ticks.wrapping_add(1);
        let open = self.ses.win.is_some();
        // La Session joue meme fenetre fermee (des clips lances) : son
        // battement continue tant que quelque chose vit.
        let alive = open || self.ses_alive();
        if !alive {
            return;
        }
        self.ses_project();
        // Les pistes : a chaque changement du projet, et une fois par seconde.
        let sc = self.r.state_count();
        if sc != self.ses.state_seen || self.ses.ticks % 30 == 0 {
            self.ses.state_seen = sc;
            self.ses_sound_tracks();
            let tr = self.ses_tracks();
            self.ses_with(|s, e| {
                s.set_tracks(e, tr);
                s.apply_pending_motion();
            });
            if self.ses.ticks % 90 == 0 || self.ses.ins_audio.is_empty() {
                self.ses.ins_audio = self.r.audio_inputs();
                self.ses.ins_midi = self.r.midi_inputs();
                self.ses.outs_midi = self.r.midi_outputs();
            }
            self.ses.view.mark();
        }
        self.ses_clock();
        self.ses_click_warm();
        self.ses_with(|s, e| s.tick(e));
        self.ses_live_len();
        self.ses_hush();
        // Arrange Rec fini (le transport s'est arrete) : ce qui a joue
        // s'ecrit dans l'arrangement.
        if !self.ses.ses.arr_rec && !self.ses.ses.arr_log.is_empty() {
            self.host.info(&format!(
                "Session : Arrange Rec fini, {} entree(s) : {:?}",
                self.ses.ses.arr_log.len(),
                self.ses
                    .ses
                    .arr_log
                    .iter()
                    .map(|p| (p.start_b, p.end_b))
                    .collect::<Vec<_>>()
            ));
        }
        let log = self.ses.ses.take_arrange();
        if !log.is_empty() {
            self.ses_write_arrange(log);
        }
        if let Some(f) = self.ses.ses.flash.take() {
            self.ses_say(f.0);
        }
        // L'enregistrement dans le projet, un peu apres le dernier changement.
        if self.ses.ses.dirty != self.ses.saved {
            let t = *self.ses.dirty_at.get_or_insert_with(Instant::now);
            if t.elapsed().as_secs_f64() > 0.4 {
                self.ses_save_now();
            }
        }
        if let Some((_, t)) = &self.ses.flash {
            if t.elapsed().as_secs_f64() > 2.5 {
                self.ses.flash = None;
                self.ses.view.mark();
            }
        }
        if !open {
            return;
        }
        // Les tranches : les vumetres a chaque battement, les effets moins
        // souvent.
        let fx = self.ses.ticks % 15 == 0 || self.ses.strips.len() != self.ses_strip_guids().len();
        self.ses_strips(fx);
        self.ses_edit_guard();
        self.ses_midi_act();
        if self.ses.ticks % 10 == 0 {
            if std::mem::take(&mut self.ses.raised) {
                self.ses_keep("ses_strip", "2");
            }
            let key: Vec<_> = LOOK.iter().map(|k| self.r.theme_color(k)).collect();
            if let Some(w) = &self.ses.win {
                if w.theme_key != key {
                    let sc = w.theme.scale;
                    let th = self.reaper_theme(sc);
                    if let Some(w) = &mut self.ses.win {
                        w.theme = th;
                        w.theme_key = key;
                    }
                    self.ses.view.mark();
                }
            }
            let mh = format!("{}", self.ses.view.mixer_h.round());
            if self.r.ext_get(SECTION, "ses_mixer").as_deref() != Some(mh.as_str()) {
                self.ses_keep("ses_mixer", &mh);
            }
            for (k, v) in [
                ("ses_fxh", self.ses.view.fx_h),
                ("ses_sendh", self.ses.view.sends_h),
            ] {
                let t = format!("{}", v.round());
                if self.r.ext_get(SECTION, k).as_deref() != Some(t.as_str()) {
                    self.ses_keep(k, &t);
                }
            }
        }
        self.ses_tip();
        let shown = self.ses.win.as_ref().is_some_and(|w| ui::is_shown(w.hwnd));
        if !shown {
            return;
        }
        // Ce qui joue, et des vumetres qui bougent : les images tournent a la
        // cadence de l'ecran (le battement de REAPER n'en donne que 30).
        if self.ses_animating() || self.ses_meters_live() {
            self.ses_want_frames(true);
        } else {
            self.ses.view.mark();
            self.ses_render(false);
        }
    }

    /// Des vumetres bougent : le transport joue, une crete ou un temoin
    /// MIDI retombe.
    fn ses_meters_live(&self) -> bool {
        self.r.play_state() & (play::PLAYING | play::RECORDING) != 0
            || self.ses.strips.iter().any(|s| {
                let keyed =
                    |f: &cp_sessionview::FxRow| f.key.as_ref().is_some_and(|k| k.level > 0.004);
                s.meter[0] > 1e-4 || s.meter[1] > 1e-4 || s.midi > 0.0 || s.fx.iter().any(keyed)
            })
    }

    /// Une image : ce qui bouge seul, relu -- les cretes, les boutons des
    /// effets, ou en est chaque ecoute (le reste des tranches au battement).
    fn ses_frame_meters(&mut self) {
        self.ses_midi_act();
        let peaks: HashMap<String, [f32; 2]> = self.r.session_peaks().into_iter().collect();
        let mut changed = false;
        for (i, g) in self.ses_strip_guids().iter().enumerate() {
            let Some(st) = self.ses.strips.get_mut(i) else {
                break;
            };
            let m = peaks.get(g).copied().unwrap_or([0.0; 2]);
            if m != st.meter {
                st.meter = m;
                changed = true;
            }
        }
        if changed {
            self.ses.view.mark();
        }
        self.ses_live(&peaks);
    }

    /// Quelque chose joue, attend ou enregistre.
    fn ses_alive(&self) -> bool {
        self.ses.ses.cols.iter().any(|c| {
            c.run.play.is_some()
                || c.run.next.is_some()
                || c.run.rec.is_some()
                || c.run.wait.is_some()
                || c.run.rec_wait.is_some()
        })
    }

    fn ses_animating(&self) -> bool {
        self.ses_alive() || self.ses.view.dragging()
    }

    fn ses_tip(&mut self) {
        let h = self.ses.view.hover;
        let dragging = self.ses.view.dragging();
        let Some(w) = self.ses.win.as_mut() else {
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
        let Some(text) = self.ses.view.label(&self.ses.ses, &self.ses.strips, h) else {
            return;
        };
        let (sx, sy) = ui::cursor_pos();
        let Some(w) = self.ses.win.as_mut() else {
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

    // -----------------------------------------------------------------------
    // Les gestes
    // -----------------------------------------------------------------------

    fn ses_act(&mut self, a: Act) {
        if let Act::Pop(ctx, out) = a {
            if ctx == POP_REGION {
                self.ses_region_out(out);
            } else if ctx == POP_SEND {
                self.ses_send_out(out);
            } else if ctx == POP_KEY {
                self.ses_key_out(out);
            } else if let cp_ui::pop::Out::Quick(q) = &out {
                // Une etoile, l'ordre, la taille du menu rapide : il reste
                // ouvert.
                self.fx_quick_keep(q);
            } else if out == cp_ui::pop::Out::Closed {
                self.ses.ask.cancel();
            } else if let Some(g) = self.ses.ask.answer(&out) {
                // La reponse a une question : le geste se rejoue.
                self.ses_act(g);
            }
            self.ses.view.mark();
            return;
        }
        let top = self.ses.ask.begin(&a);
        self.ses_act_one(a);
        self.ses.ask.end(top);
    }

    fn ses_act_one(&mut self, a: Act) {
        let r = self.r;
        match a {
            Act::Pop(..) => {}
            Act::Click { col, scene } => self.ses_with(|s, e| s.click(e, col, scene)),
            Act::Record { col, scene } => {
                self.ses_with(|s, e| {
                    s.record(e, col, scene);
                });
            }
            Act::StopRec(col) => {
                self.ses_with(|s, e| {
                    s.stop_rec(e, col);
                });
            }
            Act::Open { col, scene } => self.ses_open_cell(col, scene),
            Act::Erase { col, scene } => {
                self.ses_with(|s, e| s.erase(e, col, scene));
            }
            Act::UndoErase => match self.ses.ses.undo_erase() {
                Undone::Nothing => self.ses_say("Nothing to restore"),
                Undone::Cells => {}
                Undone::Scene => self.ses_scenes_moved(),
            },
            Act::Move { from, to, copy } => self.ses_with(|s, e| s.move_cell(e, from, to, copy)),
            Act::DropOut { col, scene, copy } => self.ses_to_arrange(col, scene, copy),
            Act::DropGhost { col, scene } => {
                if let Some(g) = self.ses_new_track(None) {
                    let clip = self.ses.ses.clip(col, scene).cloned();
                    self.ses_refresh_tracks();
                    if let (Some(mut c), Some(to)) = (clip, self.ses.ses.col_of(&g)) {
                        c.id = self.ses.ses.fresh_id();
                        self.ses.ses.put(to, scene, c);
                    }
                }
            }
            Act::CellMenu { col, scene, x, y } => self.ses_cell_menu(col, scene, x, y),
            Act::HeaderMenu { col, x, y } => self.ses_header_menu(col, x, y),
            Act::SelectTrack(col) => {
                if let Some(g) = self.ses_strip_guids().get(col) {
                    r.select_only_track(g);
                }
                if col < self.ses.ses.cols.len() {
                    self.ses.ses.sel.0 = col;
                }
            }
            Act::ToggleTrack(col) => {
                if let Some(t) = self.ses_tk(col) {
                    let on = r.xc_track_value(t, "I_SELECTED") != 0.0;
                    r.xc_set_track_value(t, "I_SELECTED", if on { 0.0 } else { 1.0 });
                }
                self.ses_strips(false);
            }
            Act::Rename(col) => self.ses_rename_track(col),
            Act::MoveTrack { from, to } => self.ses_move_track(from, to),
            Act::Arm { col, add } => self.ses_arm(col, add),
            Act::Scene { scene, keep } => {
                self.ses_with(|s, e| s.launch_scene(e, scene, keep));
                self.ses.ses.sel.1 = scene;
                // Maj+Entree : la scene suivante est choisie.
                let n = self.ses.ses.scenes;
                if keep || self.last_mods.shift {
                    self.ses.ses.sel.1 = (scene + 1).min(n.saturating_sub(1));
                }
            }
            Act::StopCol(col) => self.ses_with(|s, e| s.stop_col(e, col)),
            Act::StopAll => self.ses_with(|s, e| s.stop_all(e)),
            Act::Panic => self.ses_with(|s, e| s.panic(e)),
            Act::Capture => {
                self.ses.ses.capture_scene();
            }
            Act::ToggleClock => {
                self.ses_with(|s, e| s.panic(e));
                self.ses.ses.clock = match self.ses.ses.clock {
                    ClockMode::Free => ClockMode::Follow,
                    ClockMode::Follow => ClockMode::Free,
                };
                self.ses.ses.tl.running = false;
                self.ses.ses.dirty += 1;
            }
            Act::QuantMenu { x, y } => self.ses_quant_menu(x, y),
            Act::InMenu { x, y } => self.ses_in_menu(x, y),
            Act::RecMenu { x, y } => self.ses_rec_menu(x, y),
            Act::Overdub(col) => {
                let col = if self
                    .ses
                    .ses
                    .cols
                    .get(col)
                    .is_some_and(|c| c.run.play.is_some())
                {
                    col
                } else {
                    // La premiere colonne MIDI qui joue.
                    self.ses
                        .ses
                        .cols
                        .iter()
                        .position(|c| {
                            c.run.play.as_ref().is_some_and(|p| p.audio.is_none())
                                && matches!(c.track.input, Input::Midi(_))
                        })
                        .unwrap_or(col)
                };
                self.ses_with(|s, e| {
                    s.overdub(e, col);
                });
            }
            Act::ArrangeRec => self.ses_arrange_rec(),
            Act::BackToArrange => self.ses_back_to_arrange(),
            Act::Help { x, y } => self.ses_help(x, y),
            Act::MoreMenu { x, y } => self.ses_more_menu(x, y),
            Act::MasterMenu { x, y } => self.ses_master_menu(x, y),
            Act::Colors { what, x, y } => self.ses_color_menu(what, x, y),
            Act::NewTrack => {
                self.ses_new_track(None);
                self.ses_refresh_tracks();
            }
            Act::NewMenu { x, y } => self.ses_new_menu(x, y),
            Act::Select { col, scene } => {
                self.ses.ses.select_one(col, scene);
            }
            Act::SelToggle { col, scene } => self.ses.ses.select_toggle(col, scene),
            Act::SelRange { col, scene } => self.ses.ses.select_range(col, scene),
            Act::Copy => {
                let n = self.ses.ses.copy_sel();
                self.ses_say(format!("{n} clip(s) copied"));
            }
            Act::Paste => {
                let at = self.ses.ses.sel;
                let n = self.ses_with(|s, e| s.paste(e, at));
                if n == 0 {
                    self.ses_say("Nothing to paste");
                }
            }
            Act::Duplicate => {
                let n = self.ses_with(|s, e| s.duplicate_sel(e));
                if n == 0 {
                    self.ses_say("Nothing to duplicate");
                }
            }
            Act::EraseSel => {
                self.ses_with(|s, e| s.erase_sel(e));
            }
            Act::InsertScene(at) => {
                self.ses.ses.insert_scene(at);
                self.ses_scenes_moved();
            }
            Act::DuplicateScene(s) => {
                self.ses.ses.duplicate_scene(s);
                self.ses_scenes_moved();
            }
            Act::DeleteScene(s) => {
                self.ses_with(|ses, e| ses.delete_scene(e, s));
                self.ses_scenes_moved();
            }
            Act::PanMenu { col, x, y } => {
                let items = [
                    Some(item(1, "Center", false, true)),
                    None,
                    Some(item(2, "Hard left", false, true)),
                    Some(item(3, "Hard right", false, true)),
                ];
                let pan = match self.ses_menu(x, y, &items) {
                    1 => Some(0.0),
                    2 => Some(-1.0),
                    3 => Some(1.0),
                    _ => None,
                };
                if let Some(pan) = pan {
                    self.ses_act(Act::SetPan {
                        col,
                        pan,
                        done: true,
                    });
                }
            }
            Act::SceneMenu { scene, x, y } => {
                let mut e =
                    ui::flat_to_tree(&[Some(item(5, "Rename the scene", false, true)), None]);
                e.extend(self.ses_color_rows(Paint::Scene(scene)));
                e.extend(ui::flat_to_tree(&[
                    None,
                    Some(item(1, "Insert a scene above", false, true)),
                    Some(item(2, "Insert a scene below", false, true)),
                    Some(item(3, "Duplicate the scene", false, true)),
                    None,
                    Some(item(4, "Delete the scene", false, true)),
                ]));
                let a = match self.ses_tree(x, y, &e) {
                    1 => Some(Act::InsertScene(scene)),
                    2 => Some(Act::InsertScene(scene + 1)),
                    3 => Some(Act::DuplicateScene(scene)),
                    4 => Some(Act::DeleteScene(scene)),
                    5 => {
                        let cur = self.ses.ses.scene_name(scene).unwrap_or("").to_string();
                        if let Some(v) = self.ses_ask("Scene name", &cur) {
                            self.ses.ses.set_scene_name(scene, &v);
                            self.ses.view.mark();
                        }
                        None
                    }
                    k => {
                        self.ses_color_pick(Paint::Scene(scene), k);
                        None
                    }
                };
                if let Some(a) = a {
                    self.ses_act(a);
                }
            }
            Act::Hint(m) => self.ses_say(m),
            Act::DockGrab => {
                if let Some(h) = self.ses.win.as_ref().map(|w| w.hwnd) {
                    self.dock_grab(h);
                }
            }
            Act::DockSwitch(i) => {
                if let Some(h) = self.ses.win.as_ref().map(|w| w.hwnd) {
                    self.dock_switch(h, i);
                }
            }
            Act::DockClose(i) => {
                if let Some(h) = self.ses.win.as_ref().map(|w| w.hwnd) {
                    self.dock_close(h, i);
                }
            }
            Act::ViewMenu { x, y } => {
                let e = self.ses_place_entries();
                let id = self.ses_tree(x, y, &e);
                self.ses_place_pick(id);
            }
            Act::SetVol { col, vol, done } => {
                if let Some(g) = self.ses_guid(col) {
                    r.set_track_value(&g, "D_VOL", vol);
                    if done {
                        r.undo_point("CP Session: volume");
                    }
                }
                self.ses_strips(false);
            }
            Act::SetPan { col, pan, done } => {
                if let Some(g) = self.ses_guid(col) {
                    r.set_track_value(&g, "D_PAN", pan);
                    if done {
                        r.undo_point("CP Session: pan");
                    }
                }
                self.ses_strips(false);
            }
            Act::Mute(col) => {
                if let Some(g) = self.ses_guid(col) {
                    let m = r.track_value(&g, "B_MUTE").unwrap_or(0.0);
                    r.set_track_value(&g, "B_MUTE", if m != 0.0 { 0.0 } else { 1.0 });
                    r.undo_point("CP Session: mute");
                }
                self.ses_strips(false);
            }
            Act::Solo { col, how } => self.ses_solo(col, how),
            Act::FaderMenu { col, x, y } => self.ses_fader_menu(col, x, y),
            Act::AutoMenu { col, x, y } => self.ses_auto_menu(col, x, y),
            Act::InputMenu { col, x, y } => self.ses_input_menu(col, x, y),
            Act::MidiOutMenu { col, x, y } => self.ses_midi_out_menu(col, x, y),
            Act::Monitor(col) => {
                if let Some(g) = self.ses_guid(col) {
                    let m = r.track_value(&g, "I_RECMON").unwrap_or(0.0) as i32;
                    r.set_track_value(&g, "I_RECMON", ((m + 1) % 3) as f64);
                    r.undo_point("CP Session: monitoring");
                }
                self.ses_strips(false);
            }
            Act::OpenFx { col, fx } => self.ses_fx_open(col, fx),
            Act::FxBypass { col, fx } => self.ses_fx_bypass(col, fx),
            Act::FxRemove { col, fx } => self.ses_fx_remove(col, fx),
            Act::FxMove { from, to, copy } => self.ses_fx_move(from, to, copy),
            Act::FxKnob {
                col,
                fx,
                p,
                v,
                done,
            } => self.ses_fx_knob(col, fx, p, v, done),
            Act::FxFold { col, fx, fold } => self.ses_fx_fold(col, fx, fold),
            Act::KeyOpen { col, fx } => self.ses_key_open(col, fx, false),
            Act::KeyAmount { col, fx, v, done } => self.ses_key_amount(col, fx, v, done),
            Act::KeyRemove { col, fx } => self.ses_key_remove(col, fx),
            Act::SendOpen { col, k, x, y } => {
                // Un effet l'ecoute : son panneau (celui de l'envoi reste au
                // clic droit).
                let key = (self.ses.strips.get(col))
                    .and_then(|s| s.sends.get(k))
                    .and_then(|s| s.key);
                match key {
                    Some((c, fx)) => self.ses_key_open(c, fx, false),
                    None => self.ses_send_open(col, k, x, y),
                }
            }
            Act::SendMenu { col, k, x, y } => self.ses_send_menu(col, k, x, y),
            Act::Sidechain {
                col,
                dest,
                fx,
                param,
            } => self.ses_sidechain(col, dest, fx, param),
            Act::SidechainNew { col, dest } => self.ses_sidechain_new(col, dest),
            Act::FxMenu { col, fx, x, y } => self.ses_fx_menu(col, fx, x, y),
            Act::OpenChain(col) => {
                if let Some(g) = self.ses_guid(col) {
                    r.select_only_track(&g);
                    r.track_fx_chain(&g);
                }
            }
            Act::SendVol { col, k, vol, done } => {
                if let Some(tk) = self.ses_guid(col).and_then(|g| r.xc_track(&g)) {
                    r.xc_send_set(tk, k, c"D_VOL", vol);
                    if done {
                        r.undo_point("CP Session: send volume");
                    }
                    self.ses_strips(false);
                }
            }
            Act::SendMute { col, k } => {
                if let Some(tk) = self.ses_guid(col).and_then(|g| r.xc_track(&g)) {
                    let m = r.xc_sends(tk).get(k).is_some_and(|s| s.mute);
                    r.xc_send_set(tk, k, c"B_MUTE", if m { 0.0 } else { 1.0 });
                    r.undo_point("CP Session: send mute");
                    self.ses_strips(false);
                }
            }
            Act::SendRemove { col, k } => self.ses_send_remove(col, k),
            Act::AddSend { col, x, y } => self.ses_add_send(col, x, y),
            Act::OverdubCell { col, scene } => {
                self.ses_with(|s, e| s.overdub_cell(e, col, scene));
            }
            Act::SendTo { col, dest } => {
                let tk = |c: usize| self.ses_guid(c).and_then(|g| r.xc_track(&g));
                if let (Some(a), Some(b)) = (tk(col), tk(dest)) {
                    if r.xc_send_add(a, b).is_some() {
                        r.undo_point("CP Session: add send");
                        self.ses_strips(false);
                    } else {
                        self.ses_say("No send");
                    }
                }
            }
            Act::AddFx(col) => {
                if let Some(g) = self.ses_guid(col) {
                    let d = self.fx_shelf_data();
                    let entries = crate::fxquick::quick_entries(&d);
                    let id = match self.ses.ask.pick(&entries) {
                        Ask::Ready(id) => id,
                        Ask::Open => {
                            let (x, y) = self.ses.view.mouse;
                            self.ses.view.open_pop(Pop::shelf(0, d, x, y));
                            self.ses_kick();
                            0
                        }
                        Ask::Skip => 0,
                    };
                    if id != 0 {
                        self.fx_quick_pick(id, &g);
                        self.ses_strips(true);
                    }
                }
            }
        }
        self.ses.view.mark();
    }

    /// La piste de la colonne sous un point de l'ecran, si la Session est
    /// la (un effet lache depuis le navigateur d'effets).
    pub(crate) fn ses_track_at_screen(&self, sx: i32, sy: i32) -> Option<String> {
        let w = self.ses.win.as_ref()?;
        if !ui::is_shown(w.hwnd) {
            return None;
        }
        let (cx, cy) = ui::screen_to_client(w.hwnd, sx, sy);
        let rc = ui::client_rect(w.hwnd);
        if cx < 0 || cy < 0 || cx >= rc.right - rc.left || cy >= rc.bottom - rc.top {
            return None;
        }
        let col = match self
            .ses
            .view
            .hit(&self.ses.ses, &w.theme, cx as f32, cy as f32)
        {
            Hit::Cell { col, .. }
            | Hit::Header(col)
            | Hit::Tint(col)
            | Hit::Arm(col)
            | Hit::StopCol(col)
            | Hit::Strip(col, _) => col,
            _ => return None,
        };
        self.ses_guid(col)
    }

    /// Un envoi neuf de la colonne vers une piste choisie dans la liste
    /// (toutes les pistes du projet, sauf elle et la piste cachee de FX
    /// Constellation).
    fn ses_add_send(&mut self, col: usize, x: f32, y: f32) {
        let r = self.r;
        let Some(src) = self.ses_guid(col).and_then(|g| r.xc_track(&g)) else {
            return;
        };
        let dests: Vec<(cp_sys::fxc::Tk, String)> = (0..r.xc_track_count())
            .filter_map(|i| r.xc_track_index(i))
            .filter(|&t| t != src)
            .map(|t| (t, r.xc_track_name(t).0))
            .filter(|(_, n)| n != "CP MOD")
            .collect();
        if dests.is_empty() {
            self.ses_say("No other track");
            return;
        }
        let names: Vec<String> = dests
            .iter()
            .enumerate()
            .map(|(i, (_, n))| {
                if n.is_empty() {
                    format!("Track {}", i + 1)
                } else {
                    n.clone()
                }
            })
            .collect();
        let items: Vec<Option<MenuItem<'_>>> = names
            .iter()
            .enumerate()
            .map(|(i, n)| Some(item(i as u32 + 1, n, false, true)))
            .collect();
        let id = self.ses_menu(x, y, &items) as usize;
        if id == 0 {
            return;
        }
        if let Some((dst, _)) = dests.get(id - 1) {
            if r.xc_send_add(src, *dst).is_some() {
                r.undo_point("CP Session: add send");
                self.ses_strips(false);
            }
        }
    }

    fn ses_guid(&self, col: usize) -> Option<String> {
        if self.ses.master && col == self.ses.ses.cols.len() {
            return Some(MASTER.into());
        }
        let c = self.ses.ses.cols.get(col)?;
        (!c.held).then(|| c.track.guid.clone())
    }

    /// Les pistes des tranches : celles des colonnes, puis le master.
    fn ses_strip_guids(&self) -> Vec<String> {
        let cols = self.ses.ses.cols.iter().map(|c| c.track.guid.clone());
        cols.chain(self.ses.master.then(|| MASTER.into())).collect()
    }

    pub(crate) fn ses_refresh_tracks(&mut self) {
        let tr = self.ses_tracks();
        self.ses_with(|s, e| s.set_tracks(e, tr));
        self.ses.state_seen = self.r.state_count();
    }

    /// Une piste neuve, a la fin du projet. Rend son GUID.
    fn ses_new_track(&mut self, name: Option<&str>) -> Option<String> {
        let r = self.r;
        let n = r.session_tracks(false).len() as i32;
        r.undo_begin();
        let g = r.insert_track(n, name.unwrap_or(""));
        r.undo_end("CP Session: new track", -1);
        g
    }

    /// Le clic droit de « + » : une piste vide, ou une piste avec un kit
    /// (d'usine ou a l'utilisateur), choisie et jouable tout de suite.
    fn ses_new_menu(&mut self, x: f32, y: f32) {
        let kits = self.smp_kit_names();
        let user = kits.iter().filter(|(_, f)| !f).count();
        let mut sub = Vec::new();
        for (i, (n, _)) in kits.iter().enumerate() {
            if i == user && user > 0 {
                sub.push(ui::MenuEntry::Sep);
            }
            sub.push(ui::MenuEntry::item(100 + i as u32, n.clone()));
        }
        let mut e = vec![ui::MenuEntry::item(1, "New track")];
        if !sub.is_empty() {
            e.push(ui::MenuEntry::Sub("Drum kit".into(), sub));
        }
        match self.ses_tree(x, y, &e) {
            1 => {
                self.ses_new_track(None);
                self.ses_refresh_tracks();
            }
            id if id >= 100 => {
                let Some((name, _)) = kits.get((id - 100) as usize) else {
                    return;
                };
                match self.smp_new_kit_track(name) {
                    Some(g) => {
                        self.r.select_only_track(&g);
                        self.ses_refresh_tracks();
                    }
                    None => self.ses_say("The kit could not be created"),
                }
            }
            _ => {}
        }
    }

    fn ses_rename_track(&mut self, col: usize) {
        let Some(g) = self.ses_guid(col) else { return };
        let cur = self.ses.ses.cols[col].track.name.clone();
        if let Some(v) = self.ses_ask("Rename track", &cur) {
            let r = self.r;
            r.undo_begin();
            r.set_track_name(&g, v.trim());
            r.undo_end("CP Session: rename track", -1);
            self.ses_refresh_tracks();
        }
    }

    fn ses_move_track(&mut self, from: usize, to: usize) {
        let (Some(g), Some(t)) = (self.ses_guid(from), self.ses_guid(to)) else {
            return;
        };
        let r = self.r;
        let all = r.session_tracks(false);
        let Some(ti) = all.iter().find(|x| x.guid == t).map(|x| x.index) else {
            return;
        };
        let before = if to > from { ti + 1 } else { ti };
        r.undo_begin();
        r.reorder_tracks(&[g], before);
        r.undo_end("CP Session: move track", -1);
        self.ses_refresh_tracks();
    }

    /// L'armement : un clic arme seulement cette piste, avec l'ecoute de
    /// son entree ; Ctrl garde les autres ; une piste armee se desarme.
    fn ses_arm(&mut self, col: usize, add: bool) {
        let Some(g) = self.ses_guid(col) else { return };
        let r = self.r;
        let armed = r.track_value(&g, "I_RECARM").unwrap_or(0.0) != 0.0;
        if armed {
            r.set_track_value(&g, "I_RECARM", 0.0);
        } else {
            // Seule parmi les colonnes (Ctrl+Alt) : les pistes hors de la
            // Session (une guitare jouee en direct) restent armees.
            if !add {
                for c in &self.ses.ses.cols {
                    r.set_track_value(&c.track.guid, "I_RECARM", 0.0);
                }
            }
            r.set_track_value(&g, "I_RECARM", 1.0);
            if r.track_value(&g, "I_RECMON").unwrap_or(0.0) == 0.0 {
                r.set_track_value(&g, "I_RECMON", 1.0);
            }
            // Une piste sans entree : toutes les entrees MIDI.
            if r.track_value(&g, "I_RECINPUT").unwrap_or(-1.0) < 0.0 {
                r.set_track_value(&g, "I_RECINPUT", (4096 | (63 << 5)) as f64);
            }
        }
        self.ses_refresh_tracks();
        self.ses_strips(false);
    }

    /// Ouvre une case dans l'editeur ; une case vide recoit un clip MIDI de
    /// la longueur de Rec (quatre mesures quand elle est sur Free).
    fn ses_open_cell(&mut self, col: usize, scene: usize) {
        if self.ses.ses.cols.get(col).is_none_or(|c| c.held) {
            return;
        }
        if self.ses.ses.clip(col, scene).is_none() {
            let bars = match self.ses.ses.rec_bars {
                0 => 4.0,
                n => n as f64,
            };
            self.ses.ses.new_midi(col, scene, bars);
        }
        self.ses.ses.sel = (col, scene);
        let Some(clip) = self.ses.ses.clip(col, scene).cloned() else {
            return;
        };
        match &clip.kind {
            Kind::Midi(_) => {
                let g = self.ses.ses.cols[col].track.guid.clone();
                self.ed_open_cell(&g, scene, &clip);
            }
            Kind::Audio(_) => {
                let g = self.ses.ses.cols[col].track.guid.clone();
                self.ed_open_audio_cell(&g, scene, &clip);
            }
        }
    }

    /// Les scenes ont ete renumerotees : une case ouverte dans l'editeur
    /// ne designe plus la bonne place, elle se ferme.
    fn ses_scenes_moved(&mut self) {
        if self.ses.editing.take().is_some() {
            self.ed.ed.close();
        }
        self.ses.view.mark();
    }

    /// L'editeur a change la longueur d'une case MIDI (noires) : sa passe,
    /// entendue tout de suite si elle joue. Une boucle qui finissait avec le
    /// clip finit avec lui.
    pub(crate) fn ses_cell_len(&mut self, guid: &str, scene: usize, beats: f64) {
        let Some(col) = self.ses.ses.col_of(guid) else {
            return;
        };
        let qpb = self.ses.ses.tl.qpb;
        match self.ses.ses.clip_mut(col, scene) {
            Some(c) => {
                let old = c.len_beats(qpb);
                c.bars = (beats / c.qpb(qpb)).max(1.0 / 16.0);
                let len = c.len_beats(qpb);
                if c.loop_b > c.loop_a + 1e-9 && c.loop_b >= old - 1e-9 {
                    c.loop_b = len;
                }
                if c.loop_a >= len - 1e-9 {
                    c.loop_a = 0.0;
                    c.loop_b = 0.0;
                }
            }
            None => return,
        }
        self.ses_with(|s, e| s.clip_changed(e, col, scene));
        self.ses.view.mark();
    }

    /// L'editeur a pose le debut de la boucle d'une case MIDI (noires ; 0 :
    /// tout le clip boucle) : la premiere passe joue depuis le debut, puis la
    /// boucle tourne jusqu'a la fin du clip. Entendu des la passe suivante.
    pub(crate) fn ses_cell_loop(&mut self, guid: &str, scene: usize, a: f64) {
        let Some(col) = self.ses.ses.col_of(guid) else {
            return;
        };
        let qpb = self.ses.ses.tl.qpb;
        match self.ses.ses.clip_mut(col, scene) {
            Some(c) => {
                let len = c.len_beats(qpb);
                if a > 1e-9 && a < len - 1e-9 {
                    c.loop_a = a;
                    c.loop_b = len;
                } else {
                    c.loop_a = 0.0;
                    c.loop_b = 0.0;
                }
            }
            None => return,
        }
        self.ses_with(|s, e| s.clip_changed(e, col, scene));
        self.ses.view.mark();
    }

    /// Remet une case dans un etat d'avant (l'annulation de l'editeur) ; ce
    /// qui joue l'entend tout de suite.
    pub(crate) fn ses_set_cell(
        &mut self,
        guid: &str,
        scene: usize,
        state: &crate::cellhist::CellState,
    ) {
        let Some(col) = self.ses.ses.col_of(guid) else {
            return;
        };
        match self.ses.ses.clip_mut(col, scene) {
            Some(c) => state.put(c),
            None => return,
        }
        if state.is_audio() {
            self.ses_with(|s, e| s.audio_changed(e, col, scene));
        } else {
            self.ses_with(|s, e| s.clip_changed(e, col, scene));
        }
        self.ses.view.mark();
    }

    /// L'editeur a change une case audio : sa region (secondes du
    /// fichier), son gain, sa boucle. Si elle joue, sa voix suit tout de
    /// suite.
    pub(crate) fn ses_cell_audio(
        &mut self,
        guid: &str,
        scene: usize,
        offs: f64,
        len: f64,
        gain: f64,
        looped: bool,
    ) {
        let Some(col) = self.ses.ses.col_of(guid) else {
            return;
        };
        match self.ses.ses.clip_mut(col, scene).map(|c| &mut c.kind) {
            Some(Kind::Audio(a)) => {
                a.offs = offs;
                a.len = len;
                a.gain = gain;
                a.looped = looped;
            }
            _ => return,
        }
        self.ses_with(|s, e| s.audio_changed(e, col, scene));
        self.ses.view.mark();
    }

    /// L'editeur a change les notes d'une case.
    pub(crate) fn ses_cell_notes(
        &mut self,
        guid: &str,
        scene: usize,
        notes: Vec<cp_session::Note>,
    ) {
        let Some(col) = self.ses.ses.col_of(guid) else {
            return;
        };
        if let Some(c) = self.ses.ses.clip_mut(col, scene) {
            c.kind = Kind::Midi(notes);
        } else {
            return;
        }
        self.ses_with(|s, e| s.clip_changed(e, col, scene));
        self.ses.view.mark();
    }

    /// Ou en est le clip d'une case dans sa lane (pour la tete de l'editeur).
    pub(crate) fn ses_cell_pos(&self, guid: &str, scene: usize) -> Option<f64> {
        let col = self.ses.ses.col_of(guid)?;
        let p = self.ses.ses.cols[col].run.play.as_ref()?;
        if p.scene != scene {
            return None;
        }
        self.ses
            .ses
            .progress(col, self.host.audio_now())
            .map(|(_, pos)| pos)
    }

    /// Des fichiers deposes sur la grille : le premier dans la case visee,
    /// les autres dans les cases vides en dessous. Sur la colonne fantome :
    /// une piste neuve.
    fn ses_drop(&mut self, files: Vec<String>, x: f32, y: f32) {
        let audio: Vec<String> = files
            .into_iter()
            .filter(|f| {
                let e = std::path::Path::new(f)
                    .extension()
                    .map(|e| e.to_string_lossy().to_lowercase())
                    .unwrap_or_default();
                matches!(
                    e.as_str(),
                    "wav"
                        | "aif"
                        | "aiff"
                        | "flac"
                        | "mp3"
                        | "ogg"
                        | "m4a"
                        | "wv"
                        | "w64"
                        | "caf"
                        | "opus"
                        | "aac"
                )
            })
            .collect();
        if audio.is_empty() {
            return;
        }
        let th = self.ses_theme();
        let hit = self.ses.view.hit(&self.ses.ses, &th, x, y);
        let (col, scene) = match hit {
            Hit::Cell { col, scene, .. } => (col, scene),
            Hit::Ghost | Hit::None => {
                let name = std::path::Path::new(&audio[0])
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string());
                let Some(g) = self.ses_new_track(name.as_deref()) else {
                    return;
                };
                self.ses_refresh_tracks();
                let Some(c) = self.ses.ses.col_of(&g) else {
                    return;
                };
                (c, 0)
            }
            _ => return,
        };
        // Le passage choisi dans le navigateur (le glisser le garde).
        let section = crate::DROP_SECTION.lock().ok().and_then(|mut s| s.take());
        let mut s = scene;
        for (k, f) in audio.iter().enumerate() {
            if k > 0 {
                while self.ses.ses.clip(col, s).is_some() {
                    s += 1;
                }
            }
            let id = self.ses.ses.fresh_id();
            let mut clip = Clip::audio(id, f);
            if let (Some((p, a, b)), Kind::Audio(au)) = (&section, &mut clip.kind) {
                if p == f && b > a {
                    au.offs = *a;
                    au.len = b - a;
                }
            }
            self.ses.ses.put(col, s, clip);
            // Charge tout de suite (le lancement n'attendra pas).
            let mut e = Eng {
                host: self.host,
                r: self.r,
                cache: &mut self.ses.cache,
            };
            let _ = e.audio_src(f);
            s += 1;
        }
        self.ses.ses.sel = (col, scene);
        self.ses.view.mark();
    }

    // -----------------------------------------------------------------------
    // Vers l'arrangement
    // -----------------------------------------------------------------------

    /// Une case glissee dans l'arrangement : un item sur la piste sous la
    /// souris (sinon celle de la colonne), au curseur d'edition cale par le
    /// magnetisme.
    fn ses_to_arrange(&mut self, col: usize, scene: usize, _copy: bool) {
        let Some(clip) = self.ses.ses.clip(col, scene).cloned() else {
            return;
        };
        let r = self.r;
        let track = match r.track_under_mouse() {
            Some(t) => t,
            None => match self.ses_guid(col) {
                Some(g) => g,
                None => return,
            },
        };
        let pos = r.snap_time(
            r.position_under_mouse()
                .unwrap_or_else(|| r.cursor_position()),
        );
        r.undo_begin();
        let ok = match &clip.kind {
            Kind::Audio(a) => r.insert_audio_item(&track, &a.path, pos).is_some(),
            Kind::Midi(notes) => {
                let qpb = self.ses.ses.qpb();
                let len = clip.len_beats(qpb);
                let q0 = r.time_to_qn(pos);
                let t1 = r.qn_to_time(q0 + len);
                match r.create_midi_item_on(&track, &clip.name, pos, t1) {
                    Some(item) => {
                        let ns: Vec<cp_sys::items::EdNote> = notes
                            .iter()
                            .filter(|n| n.start < len)
                            .map(|n| cp_sys::items::EdNote {
                                qn0: q0 + n.start,
                                qn1: q0 + (n.start + n.len).min(len),
                                pitch: n.pitch as i32,
                                chan: n.chan as i32,
                                vel: n.vel as i32,
                                sel: false,
                                mute: false,
                            })
                            .collect();
                        r.set_ed_notes(&item, &ns, None, "")
                    }
                    None => false,
                }
            }
        };
        r.undo_end("CP Session: clip to the arrangement", -1);
        if !ok {
            self.ses_say("The clip could not be placed");
        }
    }

    /// Arrange Rec : en Follow, le transport part (il enregistre si une
    /// piste est armee) ; ce que la Session joue est note, puis ecrit dans
    /// l'arrangement quand le transport s'arrete. Recliquer l'arrete.
    fn ses_arrange_rec(&mut self) {
        let r = self.r;
        let ps = r.play_state();
        if self.ses.ses.arr_rec && ps & play::PLAYING != 0 {
            r.main_on_command(1016);
            return;
        }
        if self.ses.ses.clock != ClockMode::Follow {
            self.ses_with(|s, e| s.panic(e));
            self.ses.ses.clock = ClockMode::Follow;
            self.ses.ses.dirty += 1;
        }
        let now = self.host.audio_now();
        self.ses.ses.arrange_start(now);
        if ps & play::PLAYING == 0 {
            let armed = self.ses.ses.cols.iter().any(|c| c.track.armed);
            r.main_on_command(if armed { 1013 } else { 1007 });
        }
        self.ses_say("Arrange Rec: what the Session plays goes into the arrangement");
    }

    /// Le journal d'Arrange Rec ecrit : un item par clip joue, sur sa piste,
    /// la ou il a joue. Le MIDI deplie passe par passe ; l'audio, un item
    /// par passe (la region, a son taux). Un pas d'annulation.
    fn ses_write_arrange(&mut self, log: Vec<cp_session::Played>) {
        let r = self.r;
        r.undo_begin();
        let mut n = 0;
        for p in log {
            let Some(end) = p.end_b else { continue };
            let dur = end - p.start_b;
            let t0 = r.qn_to_time(p.start_b);
            let t1 = r.qn_to_time(end);
            match &p.clip.kind {
                Kind::Midi(_) => {
                    let Some(item) = r.create_midi_item_on(&p.track, &p.clip.name, t0, t1) else {
                        continue;
                    };
                    let notes: Vec<cp_sys::items::EdNote> =
                        cp_session::unfold(&p.clip, p.from, p.span, dur)
                            .into_iter()
                            .map(|x| cp_sys::items::EdNote {
                                qn0: p.start_b + x.start,
                                qn1: p.start_b + x.start + x.len,
                                pitch: x.pitch as i32,
                                chan: x.chan as i32,
                                vel: x.vel as i32,
                                sel: false,
                                mute: false,
                            })
                            .collect();
                    r.set_ed_notes(&item, &notes, None, "");
                    n += 1;
                }
                Kind::Audio(a) => {
                    let Some((s0, s1, sr, rate, _)) = p.audio else {
                        continue;
                    };
                    // Une colonne a instrument joue son audio sur sa piste de
                    // son : c'est la qu'il s'ecrit.
                    let dest = self
                        .ses
                        .ses
                        .cols
                        .iter()
                        .find(|c| c.track.guid == p.track)
                        .and_then(|c| c.track.sound.clone())
                        .unwrap_or_else(|| p.track.clone());
                    let region = (s1 - s0) as f64 / sr.max(1.0) / rate.max(1e-6);
                    // Pris en cours de passe (Arrange Rec lance pendant
                    // qu'il jouait, un verrou de phase) : le premier morceau
                    // part de la ou en etait la matiere.
                    let mut k = 0.0;
                    if p.from > 1e-6 && p.from < p.len {
                        let lead = p.len - p.from;
                        let q1 = (p.start_b + lead).min(end);
                        let (a0, a1) = (t0, r.qn_to_time(q1));
                        let off_real = r.qn_to_time(p.start_b + p.from) - t0;
                        if let Some(item) = r.insert_audio_item(&dest, &a.path, a0) {
                            let left = (region - off_real).max(0.001);
                            r.set_item_value(&item, "D_LENGTH", (a1 - a0).min(left).max(0.001));
                            r.set_active_take_value(
                                &item,
                                "D_STARTOFFS",
                                s0 as f64 / sr.max(1.0) + off_real * rate,
                            );
                            r.set_active_take_value(&item, "D_PLAYRATE", rate);
                            r.set_item_value(&item, "D_VOL", a.gain);
                            n += 1;
                        }
                        k = lead;
                    }
                    while k < dur - 1e-6 {
                        let q0 = p.start_b + k;
                        let q1 = (q0 + p.len).min(end);
                        let (a0, a1) = (r.qn_to_time(q0), r.qn_to_time(q1));
                        if let Some(item) = r.insert_audio_item(&dest, &a.path, a0) {
                            r.set_item_value(&item, "D_LENGTH", (a1 - a0).min(region).max(0.001));
                            r.set_active_take_value(&item, "D_STARTOFFS", s0 as f64 / sr.max(1.0));
                            r.set_active_take_value(&item, "D_PLAYRATE", rate);
                            r.set_item_value(&item, "D_VOL", a.gain);
                            n += 1;
                        }
                        k += p.len.max(1e-3);
                    }
                }
            }
        }
        r.undo_end("CP Session: Arrange Rec", -1);
        r.refresh_arrange();
        self.ses_say(format!("Arrange Rec: {n} item(s) written"));
    }

    /// Back to Arrangement : la Session s'arrete (a la frontiere), et chaque
    /// piste prise est rendue a ses items quand sa colonne s'est tue.
    fn ses_back_to_arrange(&mut self) {
        self.ses_with(|s, e| s.stop_all(e));
        self.ses.ses.returning = true;
        self.ses_hush();
        self.ses_say("Back to the arrangement");
    }

    // -----------------------------------------------------------------------
    // L'arrangement sous la Session
    // -----------------------------------------------------------------------

    /// Comme Ableton : une colonne qui part fait taire l'arrangement de sa
    /// piste (lanes fixes, aucune ne joue) ; il reste tu apres l'arret, jusqu'a
    /// Back to Arrangement, qui rend chaque piste telle qu'elle etait quand
    /// sa colonne s'est tue. Une piste que Cedric rend lui-meme (une lane
    /// rallumee, son mode change, une annulation) n'est plus tenue ; seul un
    /// lancement neuf la reprend.
    fn ses_hush(&mut self) {
        let now = self.ses.ses.now_seen;
        let sounding = self.ses.ses.sounding(now);
        let mut take: Vec<String> = Vec::new();
        for (g, f, id) in &sounding {
            if self.ses.hush_seen.insert((g.clone(), *f, *id)) {
                // Un lancement neuf : la Session reprend la main.
                self.ses.ses.returning = false;
                if !self.ses.ses.is_hushed(g) && !take.contains(g) {
                    take.push(g.clone());
                }
            }
        }
        self.ses.hush_seen.retain(|k| {
            sounding
                .iter()
                .any(|(g, f, id)| (g, f, id) == (&k.0, &k.1, &k.2))
        });
        let r = self.r;
        let mut give = Vec::new();
        if self.ses.ses.returning {
            let all = std::mem::take(&mut self.ses.ses.hushed);
            for h in all {
                if sounding.iter().any(|s| s.0 == h.track) {
                    self.ses.ses.hushed.push(h);
                } else {
                    give.push(h);
                }
            }
            if self.ses.ses.hushed.is_empty() {
                self.ses.ses.returning = false;
            }
        }
        if self.ses.ticks % 15 == 0 && !self.ses.ses.hushed.is_empty() {
            let before = self.ses.ses.hushed.len();
            self.ses.ses.hushed.retain(|h| still_hushed(&r, &h.track));
            if self.ses.ses.hushed.len() != before {
                self.ses.ses.dirty += 1;
                self.ses.view.mark();
            }
        }
        if take.is_empty() && give.is_empty() {
            return;
        }
        r.undo_begin();
        for h in &give {
            give_back(&r, h);
        }
        for g in &take {
            if let Some(h) = hush_track(&r, g) {
                self.ses.ses.hushed.push(h);
            }
        }
        r.undo_end(
            if give.is_empty() {
                "CP Session: the Session takes the track"
            } else {
                "CP Session: Back to Arrangement"
            },
            1,
        );
        self.ses.ses.dirty += 1;
        self.ses.view.mark();
        r.refresh_arrange();
    }

    // -----------------------------------------------------------------------
    // Les menus
    // -----------------------------------------------------------------------

    /// Un menu en popover : 0 tant que le choix n'est pas fait (le geste
    /// s'arrete) ; le choix rejoue le geste et rend ici son numero
    /// (`crate::ask`).
    fn ses_menu(&mut self, x: f32, y: f32, items: &[Option<MenuItem<'_>>]) -> u32 {
        let e = ui::flat_to_tree(items);
        self.ses_tree(x, y, &e)
    }

    fn ses_tree(&mut self, x: f32, y: f32, e: &[ui::MenuEntry]) -> u32 {
        match self.ses.ask.pick(e) {
            Ask::Ready(id) => id,
            Ask::Open => {
                let pe = e.iter().map(ui::MenuEntry::to_pop).collect();
                self.ses.view.open_pop(Pop::menu(0, pe, x, y));
                self.ses_kick();
                0
            }
            Ask::Skip => 0,
        }
    }

    /// Un nom (ou une valeur), en popover : meme rejeu que les menus.
    fn ses_ask(&mut self, title: &str, cur: &str) -> Option<String> {
        match self.ses.ask.text() {
            Ask::Ready(v) => Some(v),
            Ask::Open => {
                let (x, y) = self.ses.view.mouse;
                self.ses.view.open_pop(Pop::ask(0, title, cur, "OK", x, y));
                self.ses_kick();
                None
            }
            Ask::Skip => None,
        }
    }

    /// La duree de la source d'un clip audio (s), si elle est chargee.
    fn ses_source_len(&self, path: &str) -> Option<f64> {
        self.ses
            .cache
            .files
            .get(path)
            .filter(|e| e.srate > 0.0 && e.frames > 0)
            .map(|e| e.frames as f64 / e.srate)
    }

    /// Le panneau « Region and gain » d'une case audio : trois curseurs qui
    /// s'appliquent en direct (plus trois champs a virgules).
    fn ses_region_panel(&self, col: usize, scene: usize) -> Option<cp_ui::pop::Panel> {
        use cp_ui::pop::{Panel, Row, Section};
        let clip = self.ses.ses.clip(col, scene)?;
        let Kind::Audio(a) = &clip.kind else {
            return None;
        };
        let dur = self
            .ses_source_len(&a.path)
            .unwrap_or((a.offs + a.len).max(30.0));
        let gdb = if a.gain > 1e-6 {
            20.0 * a.gain.log10()
        } else {
            -60.0
        };
        Some(Panel {
            title: "Region and gain".into(),
            icon: cp_ui::Icon::AudioLines,
            sections: vec![Section {
                label: clip.name.clone(),
                icon: cp_ui::Icon::AudioLines,
                rows: vec![
                    Row::Slider {
                        id: 1,
                        label: "Start".into(),
                        v: (a.offs / dur).clamp(0.0, 1.0),
                        text: format!("{:.2} s", a.offs),
                    },
                    Row::Slider {
                        id: 2,
                        label: "Length".into(),
                        v: (a.len / dur).clamp(0.0, 1.0),
                        text: if a.len <= 0.0 {
                            "to the end".into()
                        } else {
                            format!("{:.2} s", a.len)
                        },
                    },
                    Row::Slider {
                        id: 3,
                        label: "Gain".into(),
                        v: ((gdb + 60.0) / 84.0).clamp(0.0, 1.0),
                        text: format!("{gdb:+.1} dB"),
                    },
                ],
            }],
        })
    }

    fn ses_region_open(&mut self, col: usize, scene: usize) {
        let Some(p) = self.ses_region_panel(col, scene) else {
            return;
        };
        let (x, y) = self.ses.view.mouse;
        self.ses.region = Some((col, scene));
        self.ses
            .view
            .open_pop(Pop::panel(POP_REGION, p, x + 300.0, y));
        self.ses_kick();
    }

    fn ses_region_out(&mut self, out: cp_ui::pop::Out) {
        use cp_ui::pop::Out;
        let Some((col, scene)) = self.ses.region else {
            return;
        };
        let Out::Slide { id, v, done } = out else {
            if out == Out::Closed {
                self.ses.region = None;
            }
            return;
        };
        let dur = match self.ses.ses.clip(col, scene).map(|c| &c.kind) {
            Some(Kind::Audio(a)) => self
                .ses_source_len(&a.path)
                .unwrap_or((a.offs + a.len).max(30.0)),
            _ => return,
        };
        if let Some(c) = self.ses.ses.clip_mut(col, scene) {
            if let Kind::Audio(a) = &mut c.kind {
                match id {
                    1 => a.offs = (v * dur * 100.0).round() / 100.0,
                    2 => a.len = (v * dur * 100.0).round() / 100.0,
                    _ => a.gain = 10f64.powf((v * 84.0 - 60.0).clamp(-60.0, 24.0) / 20.0),
                }
                // La passe se recalcule sur la region.
                c.bars = 0.0;
            }
        }
        if done {
            self.ses_with(|s, e| s.clip_changed(e, col, scene));
        }
        let p = self.ses_region_panel(col, scene);
        if let (Some(p), Some(pop)) = (p, self.ses.view.pop.as_mut()) {
            pop.set_panel(p);
        }
        self.ses.view.mark();
    }

    fn ses_cell_menu(&mut self, col: usize, scene: usize, x: f32, y: f32) {
        let Some(clip) = self.ses.ses.clip(col, scene).cloned() else {
            // Une case vide : un clip neuf, ou y coller.
            let can = !self.ses.ses.clipboard.is_empty();
            let items = [
                Some(item(1, "New MIDI clip", false, true)),
                Some(item(2, "Paste", false, can)),
            ];
            match self.ses_menu(x, y, &items) {
                1 => self.ses_open_cell(col, scene),
                2 => {
                    self.ses.ses.select_one(col, scene);
                    self.ses_with(|s, e| s.paste(e, (col, scene)));
                }
                _ => {}
            }
            return;
        };
        let audio = !clip.is_midi();
        let track = self.ses.ses.cols.get(col).map(|c| &c.track);
        let armed = track.is_some_and(|t| t.armed);
        let midi_in = track.is_some_and(|t| matches!(t.input, cp_session::Input::Midi(_)));
        let (tempo, looped) = match &clip.kind {
            Kind::Audio(a) => (a.tempo, a.looped),
            Kind::Midi(_) => (TempoMode::Repitch, true),
        };
        let len_txt = format!("Length: {} bar(s)...", length_label(clip.bars));
        let mut e = ui::flat_to_tree(&[
            Some(item(1, "Edit in the Editor", false, true)),
            Some(item(2, "Rename clip...", false, true)),
            None,
        ]);
        e.extend(self.ses_color_rows(Paint::Cell { col, scene }));
        e.extend(ui::flat_to_tree(&[
            None,
            Some(item(4, &len_txt, false, true)),
            Some(item(5, "Time signature...", false, true)),
            None,
            Some(item(
                10,
                "Tempo: repitch",
                audio && tempo == TempoMode::Repitch,
                audio,
            )),
            Some(item(
                11,
                "Tempo: stretch",
                audio && tempo == TempoMode::Stretch,
                audio,
            )),
            Some(item(
                12,
                "Tempo: don't follow",
                audio && tempo == TempoMode::None,
                audio,
            )),
            Some(item(13, "Source tempo...", false, audio)),
            Some(item(16, "Region and gain...", false, audio)),
            Some(item(
                14,
                "Playback: one-shot each pass",
                audio && !looped,
                audio,
            )),
            Some(item(
                15,
                "Playback: loop the material",
                audio && looped,
                audio,
            )),
            None,
            Some(item(20, "Launch from the start", !clip.phase_lock, true)),
            Some(item(
                21,
                "Launch in phase (phase lock)",
                clip.phase_lock,
                true,
            )),
            None,
            Some(item(
                40,
                "Record over it (Alt+click its strip)",
                false,
                armed,
            )),
            Some(item(
                41,
                "Overdub (Ctrl+click its strip)",
                false,
                !audio && midi_in,
            )),
            None,
            Some(item(30, "Stop this track", false, true)),
            Some(item(31, "Clear cell", false, true)),
        ]));
        let k = self.ses_tree(x, y, &e);
        let mut changed = true;
        match k {
            1 => {
                self.ses_open_cell(col, scene);
                changed = false;
            }
            2 => {
                if let Some(v) = self.ses_ask("Rename clip", &clip.name) {
                    if let Some(c) = self.ses.ses.clip_mut(col, scene) {
                        c.name = v.trim().to_string();
                    }
                }
            }
            4 => {
                let labels: Vec<String> = LENGTHS.iter().map(|&b| length_label(b)).collect();
                let items: Vec<Option<MenuItem<'_>>> = labels
                    .iter()
                    .enumerate()
                    .map(|(i, l)| {
                        Some(item(
                            i as u32 + 1,
                            l,
                            (LENGTHS[i] - clip.bars).abs() < 1e-9,
                            true,
                        ))
                    })
                    .collect();
                let c = self.ses_menu(x, y, &items);
                if c > 0 {
                    if let Some(cl) = self.ses.ses.clip_mut(col, scene) {
                        cl.bars = LENGTHS[(c - 1) as usize];
                    }
                }
            }
            5 => {
                let sigs: [(u32, u32); 7] =
                    [(2, 4), (3, 4), (4, 4), (5, 4), (6, 8), (7, 8), (12, 8)];
                let labels: Vec<String> = sigs.iter().map(|(n, d)| format!("{n}/{d}")).collect();
                let mut items: Vec<Option<MenuItem<'_>>> = vec![
                    Some(item(100, "Follow the project", clip.sig.is_none(), true)),
                    None,
                ];
                for (i, l) in labels.iter().enumerate() {
                    items.push(Some(item(i as u32 + 1, l, clip.sig == Some(sigs[i]), true)));
                }
                let c = self.ses_menu(x, y, &items);
                if c > 0 {
                    if let Some(cl) = self.ses.ses.clip_mut(col, scene) {
                        cl.sig = (c != 100).then(|| sigs[(c - 1) as usize]);
                    }
                }
            }
            10..=12 => {
                if let Some(Kind::Audio(a)) = self.ses.ses.clip_mut(col, scene).map(|c| &mut c.kind)
                {
                    a.tempo = match k {
                        10 => TempoMode::Repitch,
                        11 => TempoMode::Stretch,
                        _ => TempoMode::None,
                    };
                }
            }
            13 => {
                let cur = match &clip.kind {
                    Kind::Audio(a) => a.src_bpm.map(|b| format!("{b}")).unwrap_or_default(),
                    _ => String::new(),
                };
                let cur = if cur.is_empty() { "0".to_string() } else { cur };
                if let Some(v) = self.ses_ask("Source tempo (BPM; 0: find it)", &cur) {
                    let b = v
                        .trim()
                        .parse::<f64>()
                        .ok()
                        .filter(|b| (20.0..=400.0).contains(b));
                    if let Some(Kind::Audio(a)) =
                        self.ses.ses.clip_mut(col, scene).map(|c| &mut c.kind)
                    {
                        a.src_bpm = b;
                    }
                    if let Some(c) = self.ses.ses.clip_mut(col, scene) {
                        // La passe se recalcule.
                        c.bars = 0.0;
                    }
                }
            }
            16 => {
                // Trois curseurs en direct (plus de champs a virgules).
                self.ses_region_open(col, scene);
                changed = false;
            }
            14 | 15 => {
                if let Some(Kind::Audio(a)) = self.ses.ses.clip_mut(col, scene).map(|c| &mut c.kind)
                {
                    a.looped = k == 15;
                }
            }
            20 | 21 => {
                if let Some(c) = self.ses.ses.clip_mut(col, scene) {
                    c.phase_lock = k == 21;
                }
            }
            30 => {
                self.ses_with(|s, e| s.stop_col(e, col));
                changed = false;
            }
            31 => {
                self.ses_with(|s, e| s.erase(e, col, scene));
                changed = false;
            }
            40 => {
                self.ses_with(|s, e| {
                    s.record(e, col, scene);
                });
                changed = false;
            }
            41 => {
                self.ses_with(|s, e| s.overdub_cell(e, col, scene));
                changed = false;
            }
            k => {
                self.ses_color_pick(Paint::Cell { col, scene }, k);
                changed = false;
            }
        }
        if changed {
            self.ses_with(|s, e| s.clip_changed(e, col, scene));
        }
    }

    fn ses_header_menu(&mut self, col: usize, x: f32, y: f32) {
        let Some(c) = self.ses.ses.cols.get(col).cloned() else {
            return;
        };
        if c.held {
            // Une colonne sans piste : ses clips vont sur une piste choisie.
            let tracks = self.ses_tracks();
            let names: Vec<String> = tracks.iter().map(|t| t.name.clone()).collect();
            let mut items = vec![Some(item(0, "Give these clips a track:", false, false))];
            for (i, n) in names.iter().enumerate() {
                items.push(Some(item(i as u32 + 1, n, false, true)));
            }
            let k = self.ses_menu(x, y, &items);
            if k > 0 {
                let to = tracks[(k - 1) as usize].guid.clone();
                let keys: Vec<(String, usize)> = self
                    .ses
                    .ses
                    .cells
                    .keys()
                    .filter(|k| k.0 == c.track.guid)
                    .cloned()
                    .collect();
                for key in keys {
                    if let Some(clip) = self.ses.ses.cells.remove(&key) {
                        let mut s = key.1;
                        while self.ses.ses.cells.contains_key(&(to.clone(), s)) {
                            s += 1;
                        }
                        self.ses.ses.cells.insert((to.clone(), s), clip);
                    }
                }
                self.ses.ses.dirty += 1;
                self.ses_refresh_tracks();
            }
            return;
        }
        let mut e = ui::flat_to_tree(&[Some(item(1, "Rename track...", false, true)), None]);
        e.extend(self.ses_color_rows(Paint::Track(col)));
        let mut items = vec![None];
        for (i, m) in Motion::ALL.iter().enumerate() {
            items.push(Some(item(10 + i as u32, m.label(), c.motion == *m, true)));
        }
        items.push(None);
        items.push(Some(item(2, "Hide this column", false, true)));
        items.push(Some(item(3, "Show every hidden column", false, true)));
        items.push(Some(item(4, "Delete this track", false, true)));
        e.extend(ui::flat_to_tree(&items));
        let k = self.ses_tree(x, y, &e);
        let r = self.r;
        match k {
            1 => self.ses_rename_track(col),
            2 => {
                r.undo_begin();
                r.set_track_value(&c.track.guid, "B_SHOWINMIXER", 0.0);
                r.undo_end("CP Session: hide column", -1);
                self.ses_refresh_tracks();
            }
            3 => {
                r.undo_begin();
                r.set_all_tracks_value("B_SHOWINMIXER", 1.0);
                r.undo_end("CP Session: show every column", -1);
                self.ses_refresh_tracks();
            }
            4 => {
                self.ses_with(|s, e| s.stop_col(e, col));
                r.undo_begin();
                r.delete_track(&c.track.guid);
                r.undo_end("CP Session: delete track", -1);
                self.ses_refresh_tracks();
            }
            k @ 10..=16 => {
                if let Some(cc) = self.ses.ses.cols.get_mut(col) {
                    cc.motion = Motion::ALL[(k - 10) as usize];
                }
                self.ses.ses.dirty += 1;
            }
            k => self.ses_color_pick(Paint::Track(col), k),
        }
    }

    fn ses_quant_menu(&mut self, x: f32, y: f32) {
        let q = self.ses.ses.q;
        let items: Vec<Option<MenuItem<'_>>> = Quant::ALL
            .iter()
            .enumerate()
            .map(|(i, v)| Some(item(i as u32 + 1, v.label(), q == *v, true)))
            .collect();
        let k = self.ses_menu(x, y, &items);
        if k > 0 {
            self.ses.ses.q = Quant::ALL[(k - 1) as usize];
            self.ses.ses.dirty += 1;
        }
    }

    fn ses_auto_menu(&mut self, col: usize, x: f32, y: f32) {
        let Some(g) = self.ses_guid(col) else { return };
        let r = self.r;
        let cur = r.track_value(&g, "I_AUTOMODE").unwrap_or(0.0) as i32;
        let names = [
            "Trim/Read",
            "Read",
            "Touch",
            "Write",
            "Latch",
            "Latch Preview",
        ];
        let items: Vec<Option<MenuItem<'_>>> = names
            .iter()
            .enumerate()
            .map(|(i, n)| Some(item(i as u32 + 1, n, cur == i as i32, true)))
            .collect();
        let k = self.ses_menu(x, y, &items);
        if k > 0 {
            r.set_track_value(&g, "I_AUTOMODE", (k - 1) as f64);
            r.undo_point("CP Session: automation mode");
            self.ses_strips(false);
        }
    }

    fn ses_input_menu(&mut self, col: usize, x: f32, y: f32) {
        let Some(g) = self.ses_guid(col) else { return };
        let r = self.r;
        let cur = r.track_value(&g, "I_RECINPUT").unwrap_or(-1.0) as i32;
        let ins = r.audio_inputs();
        let mids = r.midi_inputs();
        let mut vals: Vec<i32> = vec![-1];
        let mut labels: Vec<String> = vec!["No input".into()];
        for (i, n) in ins.iter().enumerate() {
            vals.push(i as i32);
            labels.push(format!("Audio: {n}"));
        }
        for i in (0..ins.len()).step_by(2) {
            if i + 1 < ins.len() {
                vals.push(1024 | i as i32);
                labels.push(format!("Audio stereo: {} / {}", ins[i], ins[i + 1]));
            }
        }
        vals.push(4096 | (63 << 5));
        labels.push("MIDI: all inputs".into());
        for (d, n) in &mids {
            vals.push(4096 | (d << 5));
            labels.push(format!("MIDI: {n}"));
        }
        vals.push(4096 | (62 << 5));
        labels.push("MIDI: virtual keyboard".into());
        let items: Vec<Option<MenuItem<'_>>> = labels
            .iter()
            .enumerate()
            .map(|(i, l)| Some(item(i as u32 + 1, l, vals[i] == cur, true)))
            .collect();
        let k = self.ses_menu(x, y, &items);
        if k > 0 {
            r.set_track_value(&g, "I_RECINPUT", vals[(k - 1) as usize] as f64);
            r.undo_point("CP Session: input");
            self.ses_refresh_tracks();
            self.ses_strips(false);
        }
    }

    fn ses_midi_out_menu(&mut self, col: usize, x: f32, y: f32) {
        let Some(g) = self.ses_guid(col) else { return };
        let r = self.r;
        let cur = r.track_value(&g, "I_MIDIHWOUT").unwrap_or(-1.0) as i32;
        let outs = r.midi_outputs();
        let mut vals = vec![-1];
        let mut labels = vec!["No MIDI output".to_string()];
        for (d, n) in &outs {
            vals.push(d << 5);
            labels.push(n.clone());
        }
        let items: Vec<Option<MenuItem<'_>>> = labels
            .iter()
            .enumerate()
            .map(|(i, l)| Some(item(i as u32 + 1, l, vals[i] == cur, true)))
            .collect();
        let k = self.ses_menu(x, y, &items);
        if k > 0 {
            r.set_track_value(&g, "I_MIDIHWOUT", vals[(k - 1) as usize] as f64);
            r.undo_point("CP Session: MIDI output");
            self.ses_strips(false);
        }
    }

    fn ses_fx_menu(&mut self, col: usize, shown: usize, x: f32, y: f32) {
        let Some(g) = self.ses_guid(col) else { return };
        // La rangee montree -> la vraie place dans la chaine.
        let Some(fx) = self.ses_real_fx(col, shown) else {
            return;
        };
        let row = (self.ses.strips.get(col)).and_then(|s| s.fx.get(shown));
        let on = row.is_some_and(|f| f.on);
        let hears = row.is_some_and(|f| f.ears != cp_sessionview::Ears::None || f.key.is_some());
        let keyed = row.is_some_and(|f| f.key.is_some());
        let items = [
            Some(item(1, "Open", false, true)),
            Some(item(2, "Bypass", !on, true)),
            Some(item(3, "Delete", false, true)),
            None,
            Some(item(5, "Sidechain", keyed, hears)),
            None,
            Some(item(4, "Open this track's FX chain", false, true)),
        ];
        let r = self.r;
        match self.ses_menu(x, y, &items) {
            1 => match self.dev_now(col, shown) {
                Some((_, d)) if d.kind.is_some() => self.fxw_show(&g, &d.id),
                _ => r.track_fx_show(&g, fx as i32),
            },
            2 => return self.ses_fx_bypass(col, shown),
            3 => return self.ses_fx_remove(col, shown),
            4 => r.track_fx_chain(&g),
            5 => return self.ses_key_open(col, shown, false),
            _ => {}
        }
        self.ses_strips(true);
    }

    fn ses_help(&mut self, x: f32, y: f32) {
        let lines = [
            "Right click, C, or a track's color line: colors",
            "Cell, left strip: launch / stop / record (armed track)",
            "Space: stop the last thing you launched, start it again",
            "Ctrl+Space: REAPER's transport, always",
            "Q: when a launched clip starts",
            "In: bars counted before a take (0: the next bar)",
            "Rec: how long a take lasts (Free: until you click again)",
            "Cell: click to edit, drag to move (Ctrl: copy), Alt+click: erase",
            "Drag a cell out of the window: into the arrangement",
            "Scene, click: launch the row (Ctrl: keep the others)",
            "Scene, Alt+click: delete it (Ctrl+Z: bring it back)",
            "Effect, click on its name: open its window",
            "Effect, click on its sign: fold or open its knobs",
            "Effect knob, drag: turn (Shift: fine); double-click: default",
            "Effect, Ctrl+click: bypass; Alt+click: remove",
            "Effect, drag: move it (Ctrl: copy)",
            "Send, click: settings; Ctrl+click: mute; Alt+click: remove",
            "Send or output, drag onto a track: a send",
            "Send or output, drag onto an effect: it listens (sidechain)",
            "Send or output, drag onto +: a compressor that ducks",
            "Under an effect, drag: how much; Alt+click: stop listening",
            "In its panel, Ctrl+click Amount: the other way",
            "Wheel: scenes; Alt: columns; Shift, Ctrl: zoom",
            "Arrows: choose a cell; Enter: launch; Shift+Enter: scene and next",
            "Ctrl+Enter: scene, keep the others; Delete: erase; Ctrl+Z: restore",
            "Ctrl+Shift+I: capture the playing clips into an empty scene",
            "Drop audio files on a cell, or on + for a new track",
        ];
        // Les gestes, en popover : « geste : effet » -> l'effet, le geste a
        // droite.
        let e: Vec<cp_ui::pop::Entry> = lines
            .iter()
            .map(|l| {
                let (g, what) = l.split_once(": ").unwrap_or(("", l));
                cp_ui::pop::Entry::item(0, what).hint(g)
            })
            .collect();
        self.ses.view.open_pop(Pop::menu(0, e, x, y));
        self.ses_kick();
    }

    fn ses_theme(&self) -> Theme {
        self.ses
            .win
            .as_ref()
            .map_or_else(|| Theme::dark(1.0), |w| w.theme.clone())
    }

    // -----------------------------------------------------------------------
    // La fenetre
    // -----------------------------------------------------------------------

    pub(crate) fn ses_start(&mut self) {
        self.queue(WinOp::SesOpen);
    }

    /// Une action de la Session : le geste du clavier ou de la barre
    /// qu'elle remplace, la fenetre ouverte ou non (REAPER sait apprendre
    /// une action en MIDI : une pedale, un controleur).
    pub(crate) fn ses_command(&mut self, c: SesCmd) {
        use cp_ui::vk;
        let th = self.ses_theme();
        let shift = cp_ui::Mods {
            shift: true,
            ..Default::default()
        };
        let key = |me: &mut Self, k: u32, m: cp_ui::Mods| me.ses.view.key(&me.ses.ses, &th, k, m);
        let act = match c {
            SesCmd::Launch => key(self, vk::RETURN, cp_ui::Mods::default()),
            SesCmd::SceneNext => key(self, vk::RETURN, shift),
            SesCmd::Scene(n) => Some(Act::Scene {
                scene: n,
                keep: false,
            }),
            SesCmd::StopCol => Some(Act::StopCol(self.ses.ses.sel.0)),
            SesCmd::StopAll => Some(Act::StopAll),
            SesCmd::Panic => Some(Act::Panic),
            SesCmd::Capture => Some(Act::Capture),
            SesCmd::ArrangeRec => Some(Act::ArrangeRec),
            SesCmd::Overdub => Some(Act::Overdub(self.ses.ses.sel.0)),
            SesCmd::Up => key(self, vk::UP, cp_ui::Mods::default()),
            SesCmd::Down => key(self, vk::DOWN, cp_ui::Mods::default()),
            SesCmd::Left => key(self, vk::LEFT, cp_ui::Mods::default()),
            SesCmd::Right => key(self, vk::RIGHT, cp_ui::Mods::default()),
        };
        if let Some(a) = act {
            self.ses_act(a);
        }
        self.ses.view.mark();
        self.ses_kick();
    }

    pub(crate) fn ses_in_band(&self) -> bool {
        let Some(w) = &self.ses.win else { return false };
        let (st, h) = self.host.place_state(PLACE_ARRANGE);
        st == PLACE_HELD && h == Some(w.hwnd)
    }

    pub(crate) fn ses_open(&mut self) {
        if let Some(w) = &self.ses.win {
            match w.place {
                Place::Dock => self.r.dock_activate(w.hwnd),
                Place::Float => win::show(w.hwnd),
                Place::Arrange => {
                    let h = w.hwnd;
                    if !self.ses_in_band() && self.host.place_take(PLACE_ARRANGE, Some(h), true) {
                        self.ses_render(true);
                    }
                }
            }
            return;
        }
        let place = self.ses.place;
        let mode = match place {
            Place::Arrange => VIEW_PLACED,
            Place::Dock => VIEW_DOCK,
            Place::Float => VIEW_FLOAT,
        };
        let Some(hwnd) = self.host.create_view(TITLE, IDENT, -1, -1, 900, 640, mode) else {
            self.host
                .error("la fenetre de la Session n'a pas pu etre creee");
            return;
        };
        if place == Place::Arrange && !self.host.place_take(PLACE_ARRANGE, Some(hwnd), false) {
            self.host.destroy_window(hwnd);
            self.ses.place = Place::Dock;
            self.ses_open();
            return;
        }
        self.ses_adopt(hwnd);
        if place == Place::Arrange {
            self.host.place_take(PLACE_ARRANGE, Some(hwnd), true);
            self.ses_render(true);
        }
        self.ses_keep("ses_open", "1");
        if self.host.ext().is_none() {
            self.ses_say("MIDI clips need REAPER to restart (new loader)");
        }
    }

    pub(crate) fn ses_adopt(&mut self, hwnd: Hwnd) {
        let scale = ui::dpi(hwnd) as f32 / 96.0;
        let r = self.r;
        self.ses.win = Some(SWin {
            hwnd,
            place: self.ses.place,
            frame: crate::frame::Frame::default(),
            theme: self.reaper_theme(scale),
            theme_key: LOOK.iter().map(|k| r.theme_color(k)).collect(),
            tracking: false,
            closing: false,
            tip: None,
            hover: (Hit::None, Instant::now()),
        });
        cp_sys::shell::accept_files(hwnd, true);
        self.ses.state_seen = i32::MIN;
        self.ses.view.mark();
        self.ses_tick();
        self.ses_render(true);
    }

    pub(crate) fn ses_shutdown(&mut self) {
        self.ses_key_close();
        self.ses_edit_end();
        let h = self.ses.win.as_ref().map_or(0, |w| w.hwnd.0);
        if let Some(w) = &self.ses.win {
            self.host.frames(w.hwnd, false);
        }
        self.r.ext_set(SECTION, "ses_hwnd", &h.to_string(), false);
        if self.ses.ses.dirty != self.ses.saved {
            self.ses_save_now();
        }
        // Ce qui joue s'arrete : le module suivant repart d'une grille
        // relue (les voix et les lanes ne lui appartiendraient plus).
        self.ses_with(|s, e| s.panic(e));
    }

    pub(crate) fn ses_close(&mut self, user: bool) {
        self.ses_key_close();
        self.ses_edit_end();
        let in_band = self.ses_in_band();
        if let Some(w) = &mut self.ses.win {
            w.closing = true;
            let h = w.hwnd;
            if in_band {
                self.host.place_take(PLACE_ARRANGE, None, false);
            }
            self.host.destroy_window(h);
        }
        self.ses.win = None;
        if user {
            self.ses_keep("ses_open", "0");
        }
    }

    pub(crate) fn ses_set_place(&mut self, p: Place) {
        let reopen = self.ses.win.as_ref().is_some_and(|w| w.place != p);
        self.ses.place = p;
        self.ses_keep("ses_place", p.key());
        if reopen {
            self.ses_close(false);
        }
        self.ses_open();
    }

    pub(crate) fn ses_place_entries(&self) -> Vec<ui::MenuEntry> {
        let p = self.ses.place;
        let open = self.ses.win.is_some();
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
            Some(item(4, "Close the Session", false, open)),
        ];
        ui::flat_to_tree(&items)
    }

    pub(crate) fn ses_place_pick(&mut self, id: u32) {
        match id {
            k @ 20..=22 => self.set_handle_mode((k - 20) as u8),
            1 => self.queue(WinOp::SesPlace(Place::Arrange)),
            2 => self.queue(WinOp::SesPlace(Place::Dock)),
            3 => self.queue(WinOp::SesPlace(Place::Float)),
            4 => self.queue(WinOp::SesClose),
            _ => {}
        }
    }

    fn ses_want_frames(&mut self, on: bool) {
        if let Some(w) = &mut self.ses.win {
            if on {
                w.frame.wake();
            }
            if w.frame.frames_on != on {
                w.frame.frames_on = on;
                self.host.frames(w.hwnd, on);
            }
        }
    }

    pub(crate) fn ses_kick(&mut self) {
        let on = self.ses.win.as_ref().is_some_and(|w| w.frame.frames_on);
        if !on {
            self.ses_render(false);
        }
        self.ses_want_frames(true);
    }

    pub(crate) fn ses_render(&mut self, force: bool) {
        let Some(w) = self.ses.win.as_mut() else {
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
            let Some(w) = self.ses.win.as_mut() else {
                return;
            };
            w.theme = th;
            self.ses.view.mark();
        }
        let Some(w) = self.ses.win.as_mut() else {
            return;
        };
        if w.frame.resize(cw, ch) || force {
            self.ses.view.mark();
        }
        if !self.ses.view.take_dirty() {
            w.frame.show(w.hwnd, &[], &[]);
            return;
        }
        let damage = vec![IRect::new(0, 0, cw, ch)];
        let now = self.host.audio_now();
        let t = self.ses.t0.elapsed().as_secs_f64();
        let msg = self.ses.flash.as_ref().map(|f| f.0.clone());
        let (view, ses, strips) = (&mut self.ses.view, &self.ses.ses, &self.ses.strips);
        let (text, icons, th) = (&mut self.text, &mut self.icons, &w.theme);
        w.frame.paint(&damage, &mut self.scratch, |cv| {
            view.draw(
                cv,
                text,
                icons,
                th,
                ses,
                strips,
                now,
                t,
                msg.as_deref(),
                cw as f32,
                ch as f32,
            );
        });
        w.frame.show(w.hwnd, &damage, &[]);
    }

    pub(crate) fn ses_feed(&mut self, ev: Ev) {
        let th = self.ses_theme();
        let a = self
            .ses
            .view
            .event(&self.ses.ses, &self.ses.strips, &th, &ev);
        if let Some(a) = a {
            self.ses_act(a);
        }
        self.ses_kick();
    }

    pub(crate) fn ses_wnd(&mut self, m: &WinMsg) -> Option<isize> {
        let hwnd = self.ses.win.as_ref()?.hwnd;
        if m.hwnd != hwnd {
            return None;
        }
        let (x, y) = (lo16(m.lp), hi16(m.lp));
        let md = reaper_mods_of(m);
        match m.msg {
            cp_sys::shell::WM_DROPFILES => {
                let (files, dx, dy) = cp_sys::shell::take_drop(m.wp);
                self.ses_drop(files, dx as f32, dy as f32);
                self.ses_kick();
                Some(0)
            }
            WM_CP_FRAME => {
                let meters = self.ses_meters_live() && ui::is_shown(hwnd);
                if meters {
                    self.ses_frame_meters();
                }
                if self.ses_animating() {
                    self.ses.view.mark();
                }
                self.ses_render(false);
                let idle = self.ses.win.as_ref().is_none_or(|w| w.frame.idle());
                if !self.ses_animating() && !meters && idle {
                    self.ses_want_frames(false);
                }
                Some(0)
            }
            WM_CP_ACCEL => {
                let Some(k) = key_event(m) else {
                    return Some(0);
                };
                let vk = k.wp as u32;
                // Un popover ouvert : la meme regle que les autres vues.
                if let Some(route) = self.ses.view.pop.as_ref().map(|p| p.key_route(vk, md)) {
                    use cp_ui::pop::KeyRoute;
                    let down = matches!(k.message, msg::KEYDOWN | msg::SYSKEYDOWN);
                    let chr = matches!(k.message, msg::CHAR | msg::SYSCHAR);
                    return Some(match route {
                        KeyRoute::Eat if down => {
                            if md.ctrl && vk == 0x56 {
                                if let Some(t) = ui::clipboard_text(hwnd) {
                                    self.ses.view.paste(&t);
                                }
                            } else {
                                let th = self.ses_theme();
                                if let Some(a) = self.ses.view.key(&self.ses.ses, &th, vk, md) {
                                    self.ses_act(a);
                                }
                            }
                            self.ses_kick();
                            1
                        }
                        KeyRoute::Eat => 1,
                        KeyRoute::Text => -1,
                        KeyRoute::Pass
                            if chr
                                && self.ses.view.pop.as_ref().is_some_and(|p| p.wants_text()) =>
                        {
                            -1
                        }
                        KeyRoute::Pass => 0,
                    });
                }
                Some(match k.message {
                    msg::KEYDOWN | msg::SYSKEYDOWN => {
                        let th = self.ses_theme();
                        match self.ses.view.key(&self.ses.ses, &th, vk, md) {
                            Some(a) => {
                                self.last_mods = md;
                                self.ses_act(a);
                                self.ses_kick();
                                1
                            }
                            None => 0,
                        }
                    }
                    _ => 0,
                })
            }
            msg::CHAR => {
                if let Some(c) = char::from_u32(m.wp as u32) {
                    if let Some(a) = self.ses.view.char(c) {
                        self.ses_act(a);
                    }
                    self.ses_kick();
                }
                Some(0)
            }
            msg::SIZE => {
                self.ses.view.mark();
                self.ses_render(true);
                Some(0)
            }
            msg::PAINT => {
                drop(win::Paint::begin(hwnd));
                let shown = self.ses.win.as_mut().is_some_and(|w| w.frame.repaint(hwnd));
                if !shown {
                    self.ses_render(true);
                }
                Some(0)
            }
            msg::ERASEBKGND => Some(1),
            msg::GETDLGCODE => Some(0x0004 | 0x0080 | 0x0001),
            // L'onglet de la vue ancree : le curseur de REAPER pour
            // deplacer ; ailleurs, celui de la fenetre.
            msg::SETCURSOR if (m.lp & 0xFFFF) == 1 => {
                let (cx, cy) = Self::mouse_over(hwnd)?;
                let th = self.ses_theme();
                if self.ses.view.on_tab(cx, cy) {
                    ui::set_pointer(self.ses.view.tab_pointer(cx, cy));
                    Some(1)
                } else if let Some(p) = self.ses.view.pointer(&self.ses.ses, &th, cx, cy) {
                    ui::set_pointer(p);
                    Some(1)
                } else {
                    None
                }
            }
            msg::MOUSEMOVE => {
                if let Some(w) = &mut self.ses.win {
                    if !w.tracking {
                        w.tracking = true;
                        ui::track_leave(hwnd);
                    }
                }
                self.ses_feed(Ev::Move { x, y, mods: md });
                Some(0)
            }
            msg::MOUSELEAVE => {
                if let Some(w) = &mut self.ses.win {
                    w.tracking = false;
                }
                if !self.ses.view.dragging() {
                    self.ses_feed(Ev::Leave);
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
                self.ses_feed(Ev::Down {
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
                self.ses_feed(Ev::Up { x, y, b, mods: md });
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
                self.ses_feed(Ev::Wheel {
                    x: cx as f32,
                    y: cy as f32,
                    dx,
                    dy,
                    mods: md,
                });
                Some(0)
            }
            msg::CLOSE => {
                self.queue(WinOp::SesClose);
                Some(0)
            }
            msg::DESTROY => {
                let ours = self.ses.win.as_ref().is_some_and(|w| w.closing);
                if !ours {
                    self.ses.win = None;
                }
                None
            }
            _ => None,
        }
    }

    /// L'auto-test, en deux temps (l'action appelee deux fois par le
    /// chargeur) : 1) un clip MIDI dans la piste « CPS test synth », une
    /// case audio dans « CPS test audio », lances ; 2) ce qui a sonne, puis
    /// tout s'arrete.
    pub(crate) fn ses_selftest(&mut self) {
        let r = self.r;
        let prev = r.ext_get(SECTION, "selftest_session").unwrap_or_default();
        // L'arrangement sous la Session : les pistes nommees prises (comme
        // un lancement), puis rendues (Back to Arrangement, rien ne joue).
        let lanes = |g: &str| -> String {
            let plays: Vec<String> = (0..lane_count(&r, g))
                .map(|k| lane_plays(&r, g, k).to_string())
                .collect();
            format!(
                "{}/{}",
                r.track_value(g, "I_FREEMODE").unwrap_or(-1.0),
                plays.join(",")
            )
        };
        if let Some(gs) = prev.strip_prefix("hush ") {
            let mut out = String::from("hushed");
            for g in gs.split_whitespace() {
                if let Some(h) = hush_track(&r, g) {
                    self.ses.ses.hushed.push(h);
                }
                out.push_str(&format!(" {}", lanes(g)));
            }
            self.ses.ses.dirty += 1;
            r.ext_set(SECTION, "selftest_session", &out, false);
            return;
        }
        if let Some(what) = prev.strip_prefix("key ") {
            let out = self.ses_key_selftest(what);
            r.ext_set(SECTION, "selftest_session", &out, false);
            return;
        }
        if let Some(what) = prev.strip_prefix("undo ") {
            let out = self.ed_undo_selftest(what);
            r.ext_set(SECTION, "selftest_session", &out, false);
            return;
        }
        if let Some(what) = prev.strip_prefix("win ") {
            let out = self.ses_win_selftest(what);
            r.ext_set(SECTION, "selftest_session", &out, false);
            return;
        }
        if let Some(step) = prev.strip_prefix("take ") {
            let out = self.ses_take_selftest(step);
            r.ext_set(SECTION, "selftest_session", &out, false);
            return;
        }
        if prev.starts_with("give") {
            let gs: Vec<String> = self
                .ses
                .ses
                .hushed
                .iter()
                .map(|h| h.track.clone())
                .collect();
            self.ses_back_to_arrange();
            let mut out = format!("given left={}", self.ses.ses.hushed.len());
            for g in &gs {
                out.push_str(&format!(" {}", lanes(g)));
            }
            r.ext_set(SECTION, "selftest_session", &out, false);
            return;
        }
        // 3) Arrange Rec : le transport joue, la case du synthe joue ; 4)
        // l'arret ; 5) ce qui a ete ecrit dans l'arrangement.
        if prev.starts_with("report") {
            let Some(cs) = self
                .ses
                .ses
                .cols
                .iter()
                .position(|c| c.track.name == "CPS test synth")
            else {
                r.ext_set(SECTION, "selftest_session", "arr_done items=-1", false);
                return;
            };
            self.ses.ses.q = Quant::Off;
            // Depuis le debut du projet, sans la boucle de REAPER (rendue a
            // la fin).
            let rep = r.repeat();
            r.ext_set(
                SECTION,
                "selftest_session_repeat",
                if rep { "1" } else { "0" },
                false,
            );
            if rep {
                r.main_on_command(crate::tview::cmd::REPEAT);
            }
            r.set_edit_cursor(0.0);
            self.ses_arrange_rec();
            self.ses_with(|s, e| {
                s.launch(e, cs, 0);
            });
            let c = &self.ses.ses.cols[cs];
            self.host.info(&format!(
                "Session (auto-test) : Arrange Rec lance ; horloge {:?} arr_rec {} attente {:?} suivante {} transport {}",
                self.ses.ses.clock,
                self.ses.ses.arr_rec,
                c.run.wait,
                c.run.next.is_some(),
                r.play_state()
            ));
            r.ext_set(SECTION, "selftest_session", "arr_started", false);
            return;
        }
        if prev.starts_with("arr_started") {
            let s = &self.ses.ses;
            self.host.info(&format!(
                "Session (auto-test) : avant l'arret ; journal {} ; joue {:?} ; temps {:?}",
                s.arr_log.len(),
                s.cols
                    .iter()
                    .map(|c| c.run.play.as_ref().map(|p| p.start_b))
                    .collect::<Vec<_>>(),
                s.tl
            ));
            r.main_on_command(1016);
            r.ext_set(SECTION, "selftest_session", "arr_stopped", false);
            return;
        }
        if prev.starts_with("arr_stopped") {
            if r.ext_get(SECTION, "selftest_session_repeat").as_deref() == Some("1") && !r.repeat()
            {
                r.main_on_command(crate::tview::cmd::REPEAT);
            }
            let snap = r.snapshot_tracks(&[], &[], &|_| true);
            let synth = snap.iter().find(|t| t.name == "CPS test synth");
            let items = synth.map_or(0, |t| t.items.len());
            let notes = synth
                .and_then(|t| t.items.first())
                .and_then(|it| r.ed_notes(&it.guid))
                .map_or(0, |n| n.len());
            // Alt + clic sur une scene : elle part avec ses clips ; Ctrl+Z la
            // rend entiere.
            let ids = |a: &App| -> Vec<(String, usize, u64)> {
                let c = a.ses.ses.cells.iter();
                let mut v: Vec<_> = c.map(|((g, s), c)| (g.clone(), *s, c.id)).collect();
                v.sort();
                v
            };
            let was = (self.ses.ses.scenes, ids(self));
            self.ses_act(Act::DeleteScene(0));
            let gone = !was.1.is_empty() && !ids(self).iter().any(|c| was.1[0].2 == c.2);
            self.ses_act(Act::UndoErase);
            let scene = gone && was == (self.ses.ses.scenes, ids(self));
            r.ext_set(
                SECTION,
                "selftest_session",
                &format!("arr_done items={items} notes={notes} scene={}", scene as u8),
                false,
            );
            return;
        }
        let first = !prev.starts_with("launched");
        if first {
            self.ses.proj = None;
            self.ses_project();
        }
        self.ses_refresh_tracks();
        let find = |s: &Session, name: &str| s.cols.iter().position(|c| c.track.name == name);
        let (Some(cs), Some(ca)) = (
            find(&self.ses.ses, "CPS test synth"),
            find(&self.ses.ses, "CPS test audio"),
        ) else {
            r.ext_set(SECTION, "selftest_session", "report pistes=absentes", false);
            return;
        };
        if first {
            let notes: Vec<cp_session::Note> = (0..8)
                .map(|k| cp_session::Note {
                    start: k as f64 * 0.5,
                    len: 0.4,
                    pitch: 60 + (k % 4) as u8 * 4,
                    vel: 110,
                    chan: 0,
                    prob: 100,
                    mute: false,
                })
                .collect();
            let id = self.ses.ses.fresh_id();
            self.ses.ses.put(cs, 0, Clip::midi(id, 1.0, notes));
            let wav = r
                .ext_get(SECTION, "selftest_session_wav")
                .unwrap_or_default();
            let id = self.ses.ses.fresh_id();
            let mut c = Clip::audio(id, &wav);
            c.bars = 1.0;
            if let Kind::Audio(a) = &mut c.kind {
                a.tempo = TempoMode::None;
                a.looped = true;
            }
            self.ses.ses.put(ca, 0, c);
            // Le fichier se charge d'abord ; le lancement attend.
            self.ses.ses.q = Quant::Off;
            self.ses_with(|s, e| {
                s.launch(e, cs, 0);
                s.launch(e, ca, 0);
            });
            r.ext_set(SECTION, "selftest_session", "launched", false);
            return;
        }
        let ps = self.ses.ses.cols[cs].port;
        let pa = self.ses.ses.cols[ca].port;
        let lane = self.host.lane_query(ps);
        let sent = self.host.midi_sent(ps);
        let gs = self.ses.ses.cols[cs].track.guid.clone();
        let ga = self.ses.ses.cols[ca].track.guid.clone();
        let synth = r.track_peak(&gs);
        let lv = self.host.audio_levels(pa);
        let audio = r.track_peak(&ga).max(lv[0]).max(lv[1]);
        let line = self.ses_state_line();
        self.ses_with(|s, e| s.panic(e));
        let stopped = self.ses.ses.cols.iter().all(|c| c.run.play.is_none());
        r.ext_set(
            SECTION,
            "selftest_session",
            &format!(
                "report lanes={} lane_state={} midi_sent={} synth_peak={:.4} audio_peak={:.4} stopped={} {}",
                self.host.ext().is_some() as u8,
                lane.map_or(-1, |l| l.state),
                sent,
                synth,
                audio,
                stopped as u8,
                line
            ),
            false,
        );
    }

    /// L'etat de la Session pour l'auto-test (une ligne).
    pub(crate) fn ses_state_line(&self) -> String {
        let s = &self.ses.ses;
        let cells: Vec<String> = s
            .cols
            .iter()
            .enumerate()
            .flat_map(|(i, _)| {
                (0..s.scenes).filter_map(move |k| {
                    let st = s.state(i, k);
                    (st != CellState::Empty).then(|| format!("{i}:{k}:{st:?}"))
                })
            })
            .collect();
        format!(
            "cols={} clips={} lanes={} cells={}",
            s.cols.len(),
            s.cells.len(),
            self.host.ext().is_some() as u8,
            cells.join(",")
        )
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

// ---------------------------------------------------------------------------
// Taire l'arrangement d'une piste, le rendre
// ---------------------------------------------------------------------------

/// Les lanes fixes d'une piste (au moins une).
fn lane_count(r: &Reaper, g: &str) -> usize {
    r.track_value(g, "I_NUMFIXEDLANES").unwrap_or(1.0).max(1.0) as usize
}

fn lane_plays(r: &Reaper, g: &str, k: usize) -> i32 {
    r.track_value(g, &format!("C_LANEPLAYS:{k}")).unwrap_or(0.0) as i32
}

/// Tait l'arrangement d'une piste : lanes fixes, aucune ne joue (mesure du
/// 2026-11-24 : la piste se tait, son apercu et ses notes passent). Rend ce
/// qu'il faut pour la rendre telle qu'elle etait.
fn hush_track(r: &Reaper, g: &str) -> Option<Hush> {
    let mode = r.track_value(g, "I_FREEMODE")? as i32;
    let plays = if mode == 2 {
        (0..lane_count(r, g)).map(|k| lane_plays(r, g, k)).collect()
    } else {
        Vec::new()
    };
    if mode != 2 {
        r.set_track_value(g, "I_FREEMODE", 2.0);
    }
    for k in 0..lane_count(r, g) {
        r.set_track_value(g, &format!("C_LANEPLAYS:{k}"), 0.0);
    }
    Some(Hush {
        track: g.to_string(),
        mode,
        plays,
    })
}

/// La piste rendue a ses items : ses lanes comme elles jouaient, son mode.
fn give_back(r: &Reaper, h: &Hush) {
    let g = &h.track;
    if r.track_value(g, "I_FREEMODE").is_none() {
        return;
    }
    let n = lane_count(r, g);
    for k in 0..n {
        let p = if h.mode == 2 {
            h.plays.get(k).copied().unwrap_or(0)
        } else if n == 1 {
            1
        } else {
            // Plusieurs lanes nees pendant la Session : toutes jouent (1
            // serait « seule », les autres se tairaient).
            2
        };
        r.set_track_value(g, &format!("C_LANEPLAYS:{k}"), p as f64);
    }
    if h.mode != 2 {
        r.set_track_value(g, "I_FREEMODE", h.mode as f64);
    }
}

/// L'arrangement de la piste est-il encore tu (lanes fixes, aucune ne joue) ?
fn still_hushed(r: &Reaper, g: &str) -> bool {
    let Some(mode) = r.track_value(g, "I_FREEMODE") else {
        return false;
    };
    mode as i32 == 2 && (0..lane_count(r, g)).all(|k| lane_plays(r, g, k) == 0)
}

/// L'entree d'une piste (`I_RECINPUT`) prend-elle ce message de l'entree
/// MIDI `dev` ? (63 : toutes les entrees ; canal 0 : tous les canaux.)
fn midi_input_takes(inp: i32, dev: i32, status: u8) -> bool {
    if inp < 0 || inp & 4096 == 0 {
        return false;
    }
    let ch = inp & 31;
    let d = (inp >> 5) & 63;
    (d == 63 || d == dev) && (ch == 0 || ch == (status & 0x0F) as i32 + 1)
}
