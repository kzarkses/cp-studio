//! CP Harmony dans REAPER : sa fenetre (arrangement, docker ou flottante),
//! le clavier MIDI en direct, le son, et ce que le projet garde.
//!
//! - Un accord joue au clavier (trois notes tenues ou plus) devient l'accord
//!   de la carte ; en Melody, chaque note jouee s'ajoute a la melodie. Les
//!   notes viennent du chargeur (`midi_listen` / `midi_notes`), partagees
//!   avec la saisie pas a pas de l'editeur.
//! - Le son : des cordes pincees (`cp_harmony::pluck`) ecrites une fois en
//!   WAV dans `Data/CP_Studio/harmony/`, chargees dans le moteur, jouees sur
//!   le port 0 (la sortie de la carte, celle de l'apercu du navigateur). Une
//!   suite se programme au fur et a mesure (un quart de seconde d'avance).
//! - Le tableau (Played, Ideas, Song), la melodie et les reglages vivent
//!   dans le projet (`ProjExtState` « CP_Harmony »). L'annulation est a
//!   l'outil : Ctrl+Z dans sa fenetre.
//!
//! Le cerveau est `cp_harmony`, la vue `cp_harmonyview` ; ici, le lien a
//! REAPER. Plan et etat : `ROADMAP_Harmony.md`.

mod ear;
mod send;

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Instant;

use cp_abi::{
    PLACE_ARRANGE, PLACE_HELD, VIEW_DOCK, VIEW_FLOAT, VIEW_PLACED, WM_CP_ACCEL, WM_CP_FRAME,
};
use cp_gfx::IRect;
use cp_gfx::layers::Stroke;
use cp_harmony::brain::{Home, Reading, journey, propose, scored, tk_of, uniq_readings};
use cp_harmony::melody::{Harmony, MelNote, Pin, harmonize};
use cp_harmony::theory::{Chord, Key, Q};
use cp_harmony::voicing::{chain, voicings};
use cp_harmony::{Board, Cycle, Hint, MOODS, Played, Step, Style, Voicing, detect, pluck};
use cp_harmonyview::{Act, Data, MapKind, Mode, Playing, View};
use cp_sys::module::{AudioLoad, key_event};
use cp_sys::reaper::Reaper;
use cp_sys::ui::{self, MenuEntry, MenuItem};
use cp_sys::win::{self, Hwnd, WinMsg};
use cp_ui::pop::KeyRoute;
use cp_ui::{Button, Ev, Theme};

use crate::gtab::{LOOK, selftest};
use crate::modkey::mods_of;
use crate::{App, Place, SECTION, WinOp, hi16, lo16, msg};

const TITLE: &str = "Harmony";
const IDENT: &str = "cp_studio_harmony";
/// La section du projet.
const PROJ: &str = "CP_Harmony";
/// La melodie d'exemple de la maquette (hauteur, duree en temps).
const EXAMPLE: [(u8, f64); 17] = [
    (76, 3.0),
    (74, 1.0),
    (72, 2.0),
    (71, 1.0),
    (69, 1.0),
    (67, 3.0),
    (69, 1.0),
    (71, 2.0),
    (74, 2.0),
    (72, 3.0),
    (76, 1.0),
    (77, 2.0),
    (76, 1.0),
    (74, 1.0),
    (76, 2.0),
    (67, 2.0),
    (69, 4.0),
];

pub(crate) struct HmWin {
    pub hwnd: Hwnd,
    pub place: Place,
    frame: crate::frame::Frame,
    theme: Theme,
    theme_key: Vec<Option<(u8, u8, u8)>>,
    tracking: bool,
    closing: bool,
    tip: Option<crate::tip::Tip>,
    hover: (Option<String>, Instant),
}

/// Ce qui se joue et se montre.
#[derive(Clone)]
struct State {
    mode: Mode,
    style: Style,
    map: MapKind,
    cur: Chord,
    ctx: Key,
    /// La tonalite d'avant l'epingle.
    ctx0: Key,
    hint: Option<Hint>,
    pin: Option<Hint>,
    vs: Vec<Voicing>,
    vi: usize,
    reads: Vec<Reading>,
    home: Home,
    props: Vec<cp_harmony::Proposal>,
    pv: Vec<Option<Voicing>>,
    dest: Option<Key>,
    cycle: Option<Cycle>,
    paths: Vec<Vec<cp_harmony::Proposal>>,
    board: Board,
    hear: bool,
    mel: Vec<(Option<u8>, f64)>,
    rhythm: f64,
    dur: f64,
    mood: usize,
    pins: Vec<Pin>,
    slot: usize,
    harmony: Option<Harmony>,
    rv: Vec<Option<Voicing>>,
    /// La guitare : l'entree ecoutee (vide : aucune), l'ecoute voulue, du
    /// son qui arrive.
    guitar: String,
    listen: bool,
    sound_in: bool,
}

/// Ce que l'annulation ramene.
#[derive(Clone)]
struct Snap {
    board: Board,
    cur: Chord,
    ctx: Key,
    hint: Option<Hint>,
    voicing: Option<Voicing>,
    mel: Vec<(Option<u8>, f64)>,
    pins: Vec<Pin>,
    rhythm: f64,
}

/// Un accord d'une suite a jouer : (accord, temps, son numero dans une
/// idee, sa section, la melodie qui part avec lui).
type Item = (Chord, f64, Option<u32>, Option<usize>, Vec<MelNote>);
/// Ce qui s'allume de `a` a `b` secondes : (a, b, accord d'idee, section,
/// accord joue).
type MarkAt = (f64, f64, Option<u32>, Option<usize>, Option<u32>);

/// Une note programmee.
#[derive(Clone, Copy, Debug)]
struct SNote {
    at: i64,
    p: u8,
    gain: f64,
    /// Frames ; 0 : elle sonne jusqu'au bout.
    len: i64,
}

/// Ce qui joue a un moment (pour l'allumer).
#[derive(Clone, Copy, Debug)]
struct Mark {
    a: i64,
    b: i64,
    step: Option<u32>,
    section: Option<usize>,
    played: Option<u32>,
}

/// Les deux sons d'une note : la corde et sa salle (clip, frames).
#[derive(Clone, Copy, Debug, Default)]
struct NoteClips {
    dry: Option<(u32, i64)>,
    wet: Option<(u32, i64)>,
}

/// Le fil qui ecrit les sons qui manquent (la premiere fois : une seconde
/// ou deux de calcul, hors du fil de REAPER).
struct SoundJob {
    handle: Option<JoinHandle<Result<(), String>>>,
    cancel: Arc<AtomicBool>,
}

/// Le son de l'outil.
#[derive(Default)]
struct Snd {
    made: bool,
    sr: f64,
    dir: Option<PathBuf>,
    job: Option<SoundJob>,
    /// Les chargements a demander : (note, salle ?) ; le moteur ne garde
    /// que ses 64 derniers tickets, on en tient 24 au plus.
    queue: Vec<(u8, bool)>,
    /// Les chargements en cours : (note, salle ?, ticket).
    tickets: Vec<(u8, bool, u32)>,
    /// Les notes dont la corde ou la salle est chargee.
    loading: HashMap<u8, NoteClips>,
    /// Les notes pretes (corde et salle).
    clips: HashMap<u8, NoteClips>,
    /// Les voix lancees : (voix, salle ?).
    voices: Vec<(u32, bool)>,
    sched: Vec<SNote>,
    next: usize,
    marks: Vec<Mark>,
    /// La melodie qui joue : (frame du temps 0, frames par temps).
    mel: Option<(i64, f64)>,
    end: i64,
}

pub(crate) struct HmPart {
    pub view: View,
    pub win: Option<HmWin>,
    pub place: Place,
    st: State,
    undo: Vec<Snap>,
    snd: Snd,
    /// Les notes tenues au clavier, et la derniere enfoncee.
    held: BTreeSet<u8>,
    midi_at: Option<Instant>,
    midi_names: String,
    /// L'ecoute au survol : l'accord sous la souris, depuis quand, joue ?
    hover: Option<(Chord, Instant, bool)>,
    flash: Option<(String, Instant)>,
    /// Le projet dont le tableau est charge.
    project: Option<(usize, String)>,
    ticks: u32,
    last_frame: Instant,
    /// Ce qui etait allume a la derniere image.
    lit: Playing,
    /// L'ecoute de la guitare.
    ear: ear::Listen,
    /// La derniere ecriture dans Guitar Tab.
    sent: Option<send::Sent>,
}

fn default_state() -> State {
    let cur = Chord::new(0, Q::Maj7, false);
    let home = Home {
        tk: Key::C,
        func: cp_harmony::Func::T,
        role: "I",
        key: Key::C,
    };
    State {
        mode: Mode::Chords,
        style: Style::Jazz,
        map: MapKind::Orbit,
        cur,
        ctx: Key::C,
        ctx0: Key::C,
        hint: Some(Hint {
            key: Key::C,
            role: "I".into(),
        }),
        pin: None,
        vs: voicings(&cur, None),
        vi: 0,
        reads: Vec::new(),
        home,
        props: Vec::new(),
        pv: Vec::new(),
        dest: None,
        cycle: None,
        paths: Vec::new(),
        board: Board::default(),
        hear: true,
        mel: EXAMPLE.iter().map(|&(p, d)| (Some(p), d)).collect(),
        rhythm: 4.0,
        dur: 1.0,
        mood: 1,
        pins: Vec::new(),
        slot: 0,
        harmony: None,
        rv: Vec::new(),
        guitar: String::new(),
        listen: true,
        sound_in: false,
    }
}

impl HmPart {
    pub fn new(r: &Reaper) -> HmPart {
        let place = Place::from_key(&r.ext_get(SECTION, "hmy_place").unwrap_or_default())
            .unwrap_or(Place::Arrange);
        let mut st = default_state();
        st.hear = r.ext_get(SECTION, "hmy_hear").as_deref() != Some("0");
        let ear = ear::Listen::new(r);
        st.listen = ear.on;
        HmPart {
            view: View::new(),
            win: None,
            place,
            st,
            undo: Vec::new(),
            snd: Snd::default(),
            held: BTreeSet::new(),
            midi_at: None,
            midi_names: String::new(),
            hover: None,
            flash: None,
            project: None,
            ticks: 0,
            last_frame: Instant::now(),
            lit: Playing::default(),
            ear,
            sent: None,
        }
    }

    /// La fenetre est ouverte : elle ecoute le clavier MIDI.
    pub fn listening(&self) -> bool {
        self.win.is_some()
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

/// Le texte de la melodie : « 76:3;74:1;-:2 ».
fn mel_text(mel: &[(Option<u8>, f64)]) -> String {
    mel.iter()
        .map(|(p, d)| format!("{}:{d}", p.map_or("-".to_string(), |p| p.to_string())))
        .collect::<Vec<_>>()
        .join(";")
}

fn mel_from(s: &str) -> Vec<(Option<u8>, f64)> {
    s.split(';')
        .filter_map(|x| {
            let (p, d) = x.split_once(':')?;
            let d: f64 = d.parse().ok()?;
            (d > 0.0).then_some((p.parse::<u8>().ok(), d))
        })
        .collect()
}

impl State {
    /// Les lectures, les propositions, les doigtes, les chemins.
    fn recompute(&mut self) {
        let all = scored(&self.cur, self.ctx, self.hint.as_ref(), self.pin.as_ref());
        self.home = match all.first() {
            Some(r) => Home {
                tk: tk_of(r.key, r.role),
                func: r.role.func,
                role: r.role.name,
                key: r.key,
            },
            None => Home {
                tk: Key::major(self.cur.root),
                func: cp_harmony::Func::T,
                role: "",
                key: self.ctx,
            },
        };
        self.reads = uniq_readings(&all).into_iter().take(4).collect();
        self.props = propose(
            &self.cur,
            self.ctx,
            self.hint.as_ref(),
            self.pin.as_ref(),
            self.style,
        );
        self.props.truncate(16);
        let v = self.vs.get(self.vi).cloned();
        self.pv = self
            .props
            .iter()
            .take(8)
            .map(|p| voicings(&p.chord, v.as_ref()).into_iter().next())
            .collect();
        self.paths = match (self.dest, self.cycle) {
            (Some(k), _) => journey(&self.cur, self.ctx, self.hint.as_ref(), k, self.style),
            (None, Some(c)) => vec![c.path(&self.cur, self.ctx)],
            _ => Vec::new(),
        };
    }

    fn voicing(&self) -> Option<&Voicing> {
        self.vs.get(self.vi)
    }

    /// La melodie harmonisee, et les doigtes de la route choisie.
    fn mel_changed(&mut self) {
        let n = self.harmony.as_ref().map_or(0, |h| h.slots.len());
        self.harmony = harmonize(&self.mel, self.rhythm, &self.pins);
        let m = self.harmony.as_ref().map_or(0, |h| h.slots.len());
        if m != n {
            self.pins.retain(|p| p.1 < m);
        }
        self.slot = self.slot.min(m.saturating_sub(1));
        self.route_voicings();
    }

    fn route_voicings(&mut self) {
        self.rv = self
            .harmony
            .as_ref()
            .and_then(|h| h.routes.get(self.mood))
            .map(|r| {
                let cs: Vec<Chord> = r.chords.iter().map(|c| c.chord).collect();
                chain(&cs, None)
            })
            .unwrap_or_default();
    }

    fn snap(&self) -> Snap {
        Snap {
            board: self.board.clone(),
            cur: self.cur,
            ctx: self.ctx,
            hint: self.hint.clone(),
            voicing: self.voicing().cloned(),
            mel: self.mel.clone(),
            pins: self.pins.clone(),
            rhythm: self.rhythm,
        }
    }
}

impl App {
    fn hmy_keep(&self, key: &str, value: &str) {
        if !selftest() {
            self.keep(key, value);
        }
    }

    fn hmy_say(&mut self, s: impl Into<String>) {
        self.hmy.flash = Some((s.into(), Instant::now()));
        self.hmy.view.mark();
    }

    // -----------------------------------------------------------------------
    // Le projet
    // -----------------------------------------------------------------------

    /// Ecrit le tableau, la melodie et les reglages dans le projet.
    fn hmy_save(&self) {
        let r = self.r;
        let st = &self.hmy.st;
        r.proj_ext_set(PROJ, "board", &st.board.to_text());
        r.proj_ext_set(PROJ, "melody", &mel_text(&st.mel));
        r.proj_ext_set(
            PROJ,
            "cfg",
            &format!(
                "style={};map={};mode={};rhythm={};mood={}",
                if st.style == Style::Pop {
                    "pop"
                } else {
                    "jazz"
                },
                st.map.id(),
                if st.mode == Mode::Melody {
                    "melody"
                } else {
                    "chords"
                },
                st.rhythm,
                MOODS.get(st.mood).map_or("jazz", |m| m.id)
            ),
        );
        r.mark_dirty();
    }

    /// Relit ce que le projet garde (a l'ouverture, et quand le projet
    /// change).
    fn hmy_load(&mut self) {
        let r = self.r;
        let mut st = default_state();
        st.hear = self.hmy.st.hear;
        if let Some(b) = r
            .proj_ext_get(PROJ, "board")
            .and_then(|t| Board::from_text(&t))
        {
            st.board = b;
        }
        if let Some(m) = r.proj_ext_get(PROJ, "melody") {
            st.mel = mel_from(&m);
        }
        if let Some(cfg) = r.proj_ext_get(PROJ, "cfg") {
            for kv in cfg.split(';') {
                match kv.split_once('=') {
                    Some(("style", v)) => {
                        st.style = if v == "pop" { Style::Pop } else { Style::Jazz }
                    }
                    Some(("map", v)) => st.map = MapKind::from_id(v),
                    Some(("mode", v)) => {
                        st.mode = if v == "melody" {
                            Mode::Melody
                        } else {
                            Mode::Chords
                        }
                    }
                    Some(("rhythm", v)) => st.rhythm = v.parse().unwrap_or(4.0),
                    Some(("mood", v)) => {
                        st.mood = cp_harmony::Mood::by_id(v).unwrap_or(1);
                    }
                    _ => {}
                }
            }
        }
        // On repart du dernier accord joue.
        if let Some(p) = st.board.played.last() {
            st.cur = p.chord;
            st.ctx = p.ctx;
            st.ctx0 = p.ctx;
            st.hint = p.hint.clone();
            st.vs = voicings(&p.chord, None);
            if let Some(f) = p.frets {
                let v = Voicing::from_frets(f);
                if let Some(k) = st.vs.iter().position(|x| x.frets == f) {
                    st.vi = k;
                } else {
                    st.vs.insert(0, v);
                }
            }
        }
        st.recompute();
        st.mel_changed();
        self.hmy.st = st;
        self.hmy.undo.clear();
        self.hmy.view.forget_selection();
        self.hmy.project = Some(r.project_id());
        self.hmy.view.mark();
    }

    // -----------------------------------------------------------------------
    // Les changements
    // -----------------------------------------------------------------------

    fn hmy_snap(&mut self) {
        let s = self.hmy.st.snap();
        self.hmy.undo.push(s);
        if self.hmy.undo.len() > 200 {
            self.hmy.undo.remove(0);
        }
    }

    fn hmy_undo(&mut self) {
        let Some(s) = self.hmy.undo.pop() else {
            self.hmy_say("Nothing to undo");
            return;
        };
        let st = &mut self.hmy.st;
        let mel_changed = st.mel != s.mel || st.pins != s.pins || st.rhythm != s.rhythm;
        st.board = s.board;
        st.cur = s.cur;
        st.ctx = s.ctx;
        st.ctx0 = s.ctx;
        st.hint = s.hint;
        st.pin = None;
        st.vs = voicings(&s.cur, None);
        st.vi = 0;
        if let Some(v) = s.voicing {
            match st.vs.iter().position(|x| x.frets == v.frets) {
                Some(k) => st.vi = k,
                None => st.vs.insert(0, v),
            }
        }
        st.mel = s.mel;
        st.pins = s.pins;
        st.rhythm = s.rhythm;
        st.recompute();
        if mel_changed {
            st.mel_changed();
        }
        self.hmy.view.forget_selection();
        self.hmy_save();
        self.hmy.view.mark();
    }

    /// Joue un accord : il devient celui de la carte et entre dans Played.
    /// `after` : la tonalite ou l'on sera (sinon sa meilleure lecture ici).
    fn hmy_commit(
        &mut self,
        c: Chord,
        after: Option<Key>,
        hint: Option<Hint>,
        label: &str,
        silent: bool,
    ) {
        let st = &mut self.hmy.st;
        let prev = st.voicing().cloned();
        let vs = voicings(&c, prev.as_ref());
        let (ctx, hint) = match after {
            Some(k) => (k, hint),
            None => match scored(&c, st.ctx, None, None).first() {
                Some(r) => (
                    r.key,
                    Some(Hint {
                        key: r.key,
                        role: r.role.name.to_string(),
                    }),
                ),
                None => (st.ctx, None),
            },
        };
        st.cur = c;
        st.ctx = ctx;
        st.ctx0 = ctx;
        st.hint = hint.clone();
        st.pin = None;
        st.vs = vs;
        st.vi = 0;
        st.recompute();
        let frets = st.voicing().map(|v| v.frets);
        let h = st.home;
        st.board.play(Played {
            id: 0,
            chord: c,
            ctx,
            hint,
            tk: h.tk,
            func: h.func,
            label: if label.is_empty() {
                h.role.to_string()
            } else {
                label.to_string()
            },
            frets,
        });
        if !silent {
            if let Some(p) = self.hmy.st.voicing().map(|v| v.pitches.clone()) {
                self.hmy_strum(&p, 0.55, 0.022);
            }
        }
        self.hmy.view.mark();
    }

    // -----------------------------------------------------------------------
    // Le son
    // -----------------------------------------------------------------------

    /// Prepare les cordes : ecrites une fois (par un fil a part), chargees
    /// dans le moteur.
    fn hmy_sound_prepare(&mut self) {
        if self.hmy.snd.made {
            return;
        }
        let sr = {
            let s = self.host.audio_srate();
            if s > 1000.0 { s } else { 48000.0 }
        };
        self.hmy.snd.made = true;
        self.hmy.snd.sr = sr;
        let Some(dir) = self
            .r
            .resource_path()
            .map(|p| p.join("Data").join("CP_Studio").join("harmony"))
        else {
            return;
        };
        let _ = std::fs::create_dir_all(&dir);
        self.hmy.snd.dir = Some(dir.clone());
        let (ds, ws) = pluck::wav_sizes(sr);
        let size_ok = |p: PathBuf, n: u64| std::fs::metadata(p).is_ok_and(|md| md.len() == n);
        let missing: Vec<u8> = (pluck::LOW..=pluck::HIGH)
            .filter(|&m| {
                !(size_ok(snd_path(&dir, sr, m, false), ds)
                    && size_ok(snd_path(&dir, sr, m, true), ws))
            })
            .collect();
        if missing.is_empty() {
            self.hmy_sound_load();
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let c2 = cancel.clone();
        let handle = std::thread::Builder::new()
            .name("cp_harmony_sound".into())
            .spawn(move || write_sounds(&dir, sr, &missing, &c2))
            .ok();
        if handle.is_none() {
            self.host.error("Harmony : le fil des sons n'a pas demarre");
            return;
        }
        self.hmy.snd.job = Some(SoundJob { handle, cancel });
    }

    /// Met en file les deux sons de chaque note.
    fn hmy_sound_load(&mut self) {
        self.hmy.snd.queue = (pluck::LOW..=pluck::HIGH)
            .rev()
            .flat_map(|m| [(m, true), (m, false)])
            .collect();
        self.hmy_sound_feed();
    }

    /// Demande au moteur les sons de la file, 24 en cours au plus.
    fn hmy_sound_feed(&mut self) {
        let Some(dir) = self.hmy.snd.dir.clone() else {
            return;
        };
        let sr = self.hmy.snd.sr;
        while self.hmy.snd.tickets.len() < 24 {
            let Some((m, wet)) = self.hmy.snd.queue.pop() else {
                break;
            };
            let t = self
                .host
                .audio_load(&snd_path(&dir, sr, m, wet).to_string_lossy());
            if t != 0 {
                self.hmy.snd.tickets.push((m, wet, t));
            }
        }
    }

    fn hmy_sound_poll(&mut self) {
        // Le fil a fini d'ecrire : les sons se chargent.
        let done = self
            .hmy
            .snd
            .job
            .as_ref()
            .is_some_and(|j| j.handle.as_ref().is_none_or(|h| h.is_finished()));
        if done {
            let out = self
                .hmy
                .snd
                .job
                .take()
                .and_then(|mut j| j.handle.take())
                .and_then(|h| h.join().ok());
            match out {
                Some(Ok(())) => self.hmy_sound_load(),
                Some(Err(e)) => self.host.error(&format!("Harmony : sons non ecrits ({e})")),
                None => self.host.error("Harmony : le fil des sons s'est arrete"),
            }
        }
        self.hmy_sound_feed();
        if self.hmy.snd.tickets.is_empty() {
            return;
        }
        let pending = std::mem::take(&mut self.hmy.snd.tickets);
        for (m, wet, t) in pending {
            match self.host.audio_poll(t) {
                AudioLoad::Pending => self.hmy.snd.tickets.push((m, wet, t)),
                AudioLoad::Failed(e) => self
                    .host
                    .error(&format!("Harmony : son {m} non charge ({e})")),
                AudioLoad::Ready(clip) => {
                    let frames = self.host.audio_info(clip).map_or(0, |i| i.frames);
                    let snd = &mut self.hmy.snd;
                    let nc = snd.loading.entry(m).or_default();
                    if wet {
                        nc.wet = Some((clip, frames));
                    } else {
                        nc.dry = Some((clip, frames));
                    }
                    if nc.dry.is_some() && nc.wet.is_some() {
                        let nc = *nc;
                        snd.loading.remove(&m);
                        snd.clips.insert(m, nc);
                    }
                }
            }
        }
    }

    /// Coupe tout ce qui sonne et tout ce qui etait programme.
    fn hmy_stop(&mut self) {
        // La corde se tait vite ; la salle s'eteint plus doucement (dans la
        // maquette elle venait apres le volume des notes).
        for (v, wet) in self.hmy.snd.voices.drain(..) {
            self.host.audio_stop(v, if wet { 0.8 } else { 0.04 });
        }
        self.hmy.snd.sched.clear();
        self.hmy.snd.next = 0;
        self.hmy.snd.marks.clear();
        self.hmy.snd.mel = None;
        self.hmy.snd.end = 0;
    }

    /// Lance ce qui doit sonner dans le prochain quart de seconde.
    fn hmy_pump(&mut self) {
        if self.hmy.snd.next >= self.hmy.snd.sched.len() {
            return;
        }
        // L'apercu sort la ou sort celui du navigateur.
        crate::preview_route(self.host, &self.r);
        let snd = &mut self.hmy.snd;
        let now = self.host.audio_now();
        let ahead = (snd.sr * 0.25) as i64;
        while snd.next < snd.sched.len() && snd.sched[snd.next].at <= now + ahead {
            let n = snd.sched[snd.next];
            snd.next += 1;
            let mut p = n.p;
            while p < pluck::LOW {
                p += 12;
            }
            while p > pluck::HIGH {
                p -= 12;
            }
            let Some(&nc) = snd.clips.get(&p) else {
                continue;
            };
            let at = n.at.max(now);
            // La corde (ecrite plus fort, jouee d'autant plus bas) et sa
            // salle, a la meme frame ; a la fin de sa duree la corde se tait
            // en 0,12 s, la salle en 0,9 s.
            let parts = [
                (false, nc.dry, pluck::DRY_GAIN, 0.12),
                (true, nc.wet, pluck::WET_GAIN, 0.9),
            ];
            for (wet, clip, k, fade) in parts {
                let Some((clip, frames)) = clip else { continue };
                let v = self
                    .host
                    .audio_play_at(0, clip, 0, frames, false, n.gain / k, Some(at));
                if v != 0 {
                    if n.len > 0 {
                        self.host.audio_stop_at(v, at + n.len, fade);
                    }
                    snd.voices.push((v, wet));
                }
            }
        }
        if snd.voices.len() > 256 {
            snd.voices.drain(..128);
        }
    }

    /// Programme des notes (secondes depuis maintenant) ; ce qui sonnait se
    /// coupe.
    fn hmy_schedule(
        &mut self,
        notes: Vec<(u8, f64, f64, f64)>,
        marks: Vec<MarkAt>,
        mel: Option<f64>,
    ) {
        self.hmy_sound_prepare();
        self.hmy_sound_poll();
        self.hmy_stop();
        let sr = self.hmy.snd.sr;
        let t0 = self.host.audio_now() + (sr * 0.03) as i64;
        let fr = |s: f64| (s * sr) as i64;
        let mut sched: Vec<SNote> = notes
            .iter()
            .map(|&(p, at, gain, len)| SNote {
                at: t0 + fr(at),
                p,
                gain,
                len: fr(len),
            })
            .collect();
        sched.sort_by_key(|n| n.at);
        let end = sched
            .iter()
            .map(|n| n.at + if n.len > 0 { n.len } else { fr(1.0) })
            .max()
            .unwrap_or(t0);
        let snd = &mut self.hmy.snd;
        snd.sched = sched;
        snd.next = 0;
        snd.marks = marks
            .iter()
            .map(|&(a, b, step, section, played)| Mark {
                a: t0 + fr(a),
                b: t0 + fr(b),
                step,
                section,
                played,
            })
            .collect();
        snd.mel = mel.map(|spb| (t0, spb * sr));
        snd.end = end.max(snd.marks.iter().map(|m| m.b).max().unwrap_or(0));
        self.hmy_pump();
        self.hmy_want_frames(true);
    }

    /// Un accord gratte maintenant.
    fn hmy_strum(&mut self, pitches: &[u8], vel: f64, spread: f64) {
        let mut ps = pitches.to_vec();
        ps.sort_unstable();
        let notes = ps
            .iter()
            .enumerate()
            .map(|(i, &p)| {
                (
                    p,
                    i as f64 * spread,
                    vel * if i == 0 { 1.0 } else { 0.85 },
                    0.0,
                )
            })
            .collect();
        self.hmy_schedule(notes, Vec::new(), None);
    }

    /// Une suite d'accords (chacun pres du precedent), a 100 a la noire.
    fn hmy_play_steps(&mut self, items: Vec<Item>) {
        let bt = 60.0 / 100.0;
        let chords: Vec<Chord> = items.iter().map(|i| i.0).collect();
        let vs = chain(&chords, self.hmy.st.voicing());
        let mut notes = Vec::new();
        let mut marks = Vec::new();
        let mut t = 0.0;
        for (k, (_, beats, step, section, mel)) in items.iter().enumerate() {
            let len = beats * bt;
            if let Some(v) = &vs[k] {
                let mut ps = v.pitches.clone();
                ps.sort_unstable();
                for (i, &p) in ps.iter().enumerate() {
                    notes.push((
                        p,
                        t + i as f64 * 0.022,
                        0.5 * if i == 0 { 1.0 } else { 0.85 },
                        (len - 0.04).max(0.05),
                    ));
                }
            }
            for n in mel {
                notes.push((n.p, t + n.s * bt, 0.78, (n.d * bt - 0.03).max(0.05)));
            }
            marks.push((t, t + len, *step, *section, None));
            t += len;
        }
        self.hmy_schedule(notes, marks, None);
    }

    fn hmy_play_idea(&mut self, id: u32, section: Option<usize>) -> Vec<Item> {
        let Some(i) = self.hmy.st.board.idea(id) else {
            return Vec::new();
        };
        i.steps
            .iter()
            .enumerate()
            .map(|(k, s)| {
                (
                    s.chord,
                    f64::from(s.beats),
                    Some(s.id),
                    section,
                    if k == 0 { i.melody.clone() } else { Vec::new() },
                )
            })
            .collect()
    }

    /// La melodie et la route de l'humeur choisie, a 84 a la noire.
    fn hmy_play_melody(&mut self) {
        let st = &self.hmy.st;
        let Some(h) = &st.harmony else { return };
        let Some(r) = h.routes.get(st.mood) else {
            return;
        };
        let bt = 60.0 / 84.0;
        let mut notes = Vec::new();
        for n in &h.notes {
            notes.push((n.p, n.s * bt, 0.8, (n.d * bt - 0.03).max(0.05)));
        }
        for (i, sl) in h.slots.iter().enumerate() {
            if let Some(Some(v)) = st.rv.get(i) {
                let mut ps = v.pitches.clone();
                ps.sort_unstable();
                for (k, &p) in ps.iter().enumerate() {
                    notes.push((
                        p,
                        sl.s * bt + k as f64 * 0.03,
                        0.33,
                        ((sl.e - sl.s) * bt - 0.03).max(0.05),
                    ));
                }
            }
            let _ = r;
        }
        let marks = vec![(0.0, h.total * bt, None, None, None)];
        self.hmy_schedule(notes, marks, Some(bt));
    }

    /// Ce qui est allume, et ou en est la melodie.
    fn hmy_playing(&self) -> (Playing, Option<f64>) {
        let snd = &self.hmy.snd;
        if snd.end == 0 {
            return (Playing::default(), None);
        }
        let now = self.host.audio_now();
        if now > snd.end {
            return (Playing::default(), None);
        }
        let mut p = Playing::default();
        if let Some(m) = snd.marks.iter().find(|m| now >= m.a && now < m.b) {
            p.step = m.step;
            p.section = m.section;
            p.played = m.played;
        }
        let head = snd
            .mel
            .map(|(t0, fpb)| ((now - t0) as f64 / fpb.max(1.0)).max(0.0));
        (p, head)
    }

    fn hmy_sounding(&self) -> bool {
        self.hmy.snd.end != 0 && self.host.audio_now() <= self.hmy.snd.end
    }

    // -----------------------------------------------------------------------
    // Les gestes
    // -----------------------------------------------------------------------

    fn hmy_act(&mut self, acts: Vec<Act>) {
        let mut save = false;
        for a in acts {
            save |= self.hmy_act_one(a);
        }
        if save {
            self.hmy_save();
        }
        self.hmy.view.mark();
    }

    /// Rend vrai si ce que le projet garde a change.
    fn hmy_act_one(&mut self, a: Act) -> bool {
        match a {
            // Les onglets du docker.
            Act::DockGrab => {
                if let Some(h) = self.hmy.win.as_ref().map(|w| w.hwnd) {
                    self.dock_grab(h);
                }
                false
            }
            Act::DockSwitch(i) => {
                if let Some(h) = self.hmy.win.as_ref().map(|w| w.hwnd) {
                    self.dock_switch(h, i);
                }
                false
            }
            Act::DockClose(i) => {
                if let Some(h) = self.hmy.win.as_ref().map(|w| w.hwnd) {
                    self.dock_close(h, i);
                }
                false
            }
            Act::ViewMenu { x, y } => {
                let e: Vec<_> = self
                    .hmy_place_entries()
                    .iter()
                    .map(MenuEntry::to_pop)
                    .collect();
                self.hmy.view.open_place_menu(e, x, y);
                false
            }
            Act::PlacePick(id) => {
                self.hmy_place_pick(id);
                false
            }
            Act::Mode(m) => {
                self.hmy_stop();
                self.hmy.st.mode = m;
                true
            }
            Act::Style(s) => {
                self.hmy.st.style = s;
                self.hmy.st.recompute();
                true
            }
            Act::Map(m) => {
                self.hmy.st.map = m;
                true
            }
            Act::Commit(p) => {
                self.hmy_snap();
                let (c, after, hint, label) = (p.chord, p.after, p.hint(), p.label.clone());
                self.hmy_commit(c, Some(after), Some(hint), &label, false);
                true
            }
            Act::CommitPath(ps) => {
                self.hmy_snap();
                for p in &ps {
                    self.hmy_commit(p.chord, Some(p.after), Some(p.hint()), &p.label, true);
                }
                let n = self.hmy.st.board.played.len();
                let items = self.hmy.st.board.played[n.saturating_sub(ps.len())..]
                    .iter()
                    .map(|p| (p.chord, 2.0, None, None, Vec::new()))
                    .collect();
                self.hmy_play_steps(items);
                true
            }
            Act::Explore(s) => {
                self.hmy_snap();
                self.hmy_commit(s.chord, s.after, s.hint.clone(), &s.label, false);
                true
            }
            Act::Choose(c) => {
                self.hmy_snap();
                self.hmy_commit(c, None, None, "", false);
                true
            }
            Act::Hear(c) => {
                let v = voicings(&c, self.hmy.st.voicing()).into_iter().next();
                if let Some(v) = v {
                    self.hmy_strum(&v.pitches, 0.5, 0.022);
                }
                false
            }
            Act::Replay => {
                if let Some(p) = self.hmy.st.voicing().map(|v| v.pitches.clone()) {
                    self.hmy_strum(&p, 0.55, 0.022);
                }
                false
            }
            Act::Pin(h) => {
                let st = &mut self.hmy.st;
                match h {
                    Some(h) => {
                        st.ctx = h.key;
                        st.pin = Some(h);
                    }
                    None => {
                        st.pin = None;
                        st.ctx = st.ctx0;
                    }
                }
                st.recompute();
                if let Some(p) = self.hmy.st.voicing().map(|v| v.pitches.clone()) {
                    self.hmy_strum(&p, 0.45, 0.022);
                }
                false
            }
            Act::Voicing(d) => {
                let st = &mut self.hmy.st;
                let n = st.vs.len();
                if n == 0 {
                    return false;
                }
                st.vi = (st.vi as i32 + d).rem_euclid(n as i32) as usize;
                let f = st.vs[st.vi].frets;
                if let Some(last) = st.board.played.last_mut() {
                    if last.chord.same(&st.cur) {
                        last.frets = Some(f);
                    }
                }
                st.recompute();
                if let Some(p) = self.hmy.st.voicing().map(|v| v.pitches.clone()) {
                    self.hmy_strum(&p, 0.55, 0.022);
                }
                true
            }
            Act::Dest(k) => {
                let st = &mut self.hmy.st;
                st.dest = k;
                st.cycle = None;
                st.recompute();
                false
            }
            Act::Cycle(c) => {
                let st = &mut self.hmy.st;
                st.cycle = c;
                st.dest = None;
                st.recompute();
                false
            }
            Act::ListenPath(i) => {
                let st = &self.hmy.st;
                if let Some(p) = st.paths.get(i) {
                    let mut items = vec![(st.cur, 2.0, None, None, Vec::new())];
                    items.extend(p.iter().map(|x| (x.chord, 2.0, None, None, Vec::new())));
                    self.hmy_play_steps(items);
                }
                false
            }
            Act::Listen => {
                self.hmy_listen_toggle();
                false
            }
            Act::SendIdea(i) => {
                self.hmy.sent = self.hmy_send(Some(i));
                false
            }
            Act::SendSong => {
                self.hmy.sent = self.hmy_send(None);
                false
            }
            Act::HearToggle => {
                self.hmy.st.hear = !self.hmy.st.hear;
                self.hmy_keep("hmy_hear", if self.hmy.st.hear { "1" } else { "0" });
                false
            }
            Act::Undo => {
                self.hmy_undo();
                false
            }
            Act::Keep(ids) => {
                self.hmy_snap();
                match self.hmy.st.board.keep(&ids) {
                    Some(id) => {
                        let l = self.hmy.st.board.idea(id).map_or('?', |i| i.letter);
                        self.hmy_say(format!("Kept as idea {l}"));
                        true
                    }
                    None => {
                        self.hmy.undo.pop();
                        false
                    }
                }
            }
            Act::RemovePlayed(ids) => {
                self.hmy_snap();
                self.hmy.st.board.remove_played(&ids)
            }
            Act::RemoveSteps { idea, ids } => {
                self.hmy_snap();
                !self.hmy.st.board.take_steps(idea, &ids).is_empty()
            }
            Act::Insert { idea, idx, steps } => {
                self.hmy_snap();
                self.hmy.st.board.insert(idea, idx, steps)
            }
            Act::MoveSteps { from, ids, to, idx } => {
                self.hmy_snap();
                self.hmy.st.board.move_steps(from, &ids, to, idx)
            }
            Act::Replace { idea, step, with } => {
                self.hmy_snap();
                self.hmy.st.board.replace(idea, step, *with)
            }
            Act::Swap { idea, a, b } => {
                self.hmy_snap();
                self.hmy.st.board.swap(idea, a, b)
            }
            Act::NewIdea {
                steps,
                from,
                song_at,
            } => {
                self.hmy_snap();
                let b = &mut self.hmy.st.board;
                let steps = match &from {
                    Some((f, ids)) => {
                        let moved = b.take_steps(*f, ids);
                        if moved.is_empty() { steps } else { moved }
                    }
                    None => steps,
                };
                let id = b.new_idea(steps, "Idea", Vec::new());
                if let Some(k) = song_at {
                    b.add_section(id, k);
                }
                let l = b.idea(id).map_or('?', |i| i.letter);
                self.hmy_say(format!("New idea {l}"));
                true
            }
            Act::SetBeats { idea, ids, beats } => {
                self.hmy_snap();
                self.hmy.st.board.set_beats(idea, &ids, beats)
            }
            Act::Rename { idea, name } => {
                self.hmy_snap();
                self.hmy.st.board.rename(idea, &name)
            }
            Act::DupIdea(i) => {
                self.hmy_snap();
                self.hmy.st.board.dup_idea(i).is_some()
            }
            Act::DeleteIdea(i) => {
                self.hmy_snap();
                let l = self.hmy.st.board.idea(i).map_or('?', |x| x.letter);
                let done = self.hmy.st.board.delete_idea(i);
                if done {
                    self.hmy_say(format!("Idea {l} deleted · Ctrl+Z to undo"));
                }
                done
            }
            Act::MoveIdea { from, to } => {
                self.hmy_snap();
                self.hmy.st.board.move_idea(from, to)
            }
            Act::AddSection { idea, idx } => {
                self.hmy_snap();
                self.hmy.st.board.add_section(idea, idx)
            }
            Act::MoveSection { from, to, copy } => {
                self.hmy_snap();
                self.hmy.st.board.move_section(from, to, copy)
            }
            Act::RemoveSection(i) => {
                self.hmy_snap();
                self.hmy.st.board.remove_section(i)
            }
            Act::PlayIdea(id) => {
                let items = self.hmy_play_idea(id, None);
                self.hmy_play_steps(items);
                false
            }
            Act::PlaySong(from) => {
                let song: Vec<(usize, u32)> = self
                    .hmy
                    .st
                    .board
                    .song
                    .iter()
                    .enumerate()
                    .skip(from)
                    .map(|(k, s)| (k, s.idea))
                    .collect();
                let mut items = Vec::new();
                for (k, id) in song {
                    items.extend(self.hmy_play_idea(id, Some(k)));
                }
                if items.is_empty() {
                    self.hmy_say("Drag ideas into the song first");
                } else {
                    self.hmy_play_steps(items);
                }
                false
            }
            Act::ClearAll => {
                self.hmy_snap();
                self.hmy.st.board.clear();
                self.hmy_say("Cleared · Ctrl+Z to undo");
                true
            }
            Act::AddNote(p) => {
                self.hmy_snap();
                let st = &mut self.hmy.st;
                st.mel.push((Some(p), st.dur));
                st.slot = usize::MAX;
                st.mel_changed();
                self.hmy_strum(&[p], 0.7, 0.0);
                true
            }
            Act::Rest => {
                self.hmy_snap();
                let st = &mut self.hmy.st;
                st.mel.push((None, st.dur));
                st.mel_changed();
                true
            }
            Act::MuteNote(i) => {
                let st = &self.hmy.st;
                let k = (0..st.mel.len()).filter(|&k| st.mel[k].0.is_some()).nth(i);
                let Some(k) = k else {
                    return false;
                };
                self.hmy_snap();
                let st = &mut self.hmy.st;
                st.mel[k].0 = None;
                st.mel_changed();
                true
            }
            Act::BackNote => {
                if self.hmy.st.mel.is_empty() {
                    return false;
                }
                self.hmy_snap();
                let st = &mut self.hmy.st;
                st.mel.pop();
                st.mel_changed();
                true
            }
            Act::ClearMelody => {
                self.hmy_snap();
                let st = &mut self.hmy.st;
                st.mel.clear();
                st.pins.clear();
                st.mel_changed();
                true
            }
            Act::Example => {
                self.hmy_snap();
                let st = &mut self.hmy.st;
                st.mel = EXAMPLE.iter().map(|&(p, d)| (Some(p), d)).collect();
                st.pins.clear();
                st.mel_changed();
                true
            }
            Act::Duration(d) => {
                self.hmy.st.dur = d;
                false
            }
            Act::Rhythm(r) => {
                self.hmy_snap();
                let st = &mut self.hmy.st;
                st.rhythm = r;
                st.pins.clear();
                st.mel_changed();
                true
            }
            Act::PlayMelody => {
                self.hmy_play_melody();
                false
            }
            Act::Mood { mood, play } => {
                let st = &mut self.hmy.st;
                st.mood = mood.min(MOODS.len() - 1);
                st.route_voicings();
                if play {
                    self.hmy_play_melody();
                }
                true
            }
            Act::PinChord { slot, chord } => {
                self.hmy_snap();
                let st = &mut self.hmy.st;
                let m = st.mood;
                let cur = st
                    .harmony
                    .as_ref()
                    .and_then(|h| h.routes.get(m))
                    .and_then(|r| r.chords.get(slot))
                    .map(|c| c.chord);
                let pinned = st.pins.iter().position(|p| p.0 == m && p.1 == slot);
                match pinned {
                    Some(k) if st.pins[k].2.same(&chord) => {
                        st.pins.remove(k);
                    }
                    Some(k) => st.pins[k].2 = chord,
                    None => {
                        if cur.is_none_or(|c| !c.same(&chord)) || pinned.is_none() {
                            st.pins.push((m, slot, chord));
                        }
                    }
                }
                st.slot = slot;
                st.mel_changed();
                if let Some(Some(v)) = self.hmy.st.rv.get(slot).cloned() {
                    self.hmy_strum(&v.pitches, 0.45, 0.022);
                }
                true
            }
            Act::Slot(i) => {
                self.hmy.st.slot = i;
                if let Some(Some(v)) = self.hmy.st.rv.get(i).cloned() {
                    self.hmy_strum(&v.pitches, 0.5, 0.022);
                }
                false
            }
            Act::KeepRoute => {
                let st = &self.hmy.st;
                let Some(h) = &st.harmony else { return false };
                let Some(r) = h.routes.get(st.mood) else {
                    return false;
                };
                let beats = st.rhythm.round().clamp(1.0, 32.0) as u8;
                let steps: Vec<Step> = r
                    .chords
                    .iter()
                    .map(|c| Step {
                        id: 0,
                        chord: c.chord,
                        beats,
                        tk: c.tk,
                        func: c.func,
                        label: MOODS[st.mood].name.to_string(),
                        after: Some(r.key),
                        hint: None,
                    })
                    .collect();
                let mel = h.notes.clone();
                let name = MOODS[st.mood].name;
                self.hmy_snap();
                let id = self.hmy.st.board.new_idea(steps, name, mel);
                let l = self.hmy.st.board.idea(id).map_or('?', |i| i.letter);
                self.hmy_say(format!("Kept as idea {l}, with its melody"));
                true
            }
        }
    }

    // -----------------------------------------------------------------------
    // Le clavier MIDI
    // -----------------------------------------------------------------------

    /// Les notes arrivees : un accord tenu devient celui de la carte ; en
    /// Melody, chaque note s'ajoute.
    fn hmy_midi(&mut self) {
        let ev = self.midi_ev.clone();
        let melody = self.hmy.st.mode == Mode::Melody;
        let mut acts = Vec::new();
        for e in ev {
            let (st, note, vel) = (
                (e & 0xF0) as u8,
                ((e >> 8) & 0x7F) as u8,
                ((e >> 16) & 0x7F) as u8,
            );
            if st == 0x90 && vel > 0 {
                self.hmy.held.insert(note);
                if melody {
                    acts.push(Act::AddNote(note));
                } else {
                    self.hmy.midi_at = Some(Instant::now());
                }
            } else if st == 0x80 || st == 0x90 {
                self.hmy.held.remove(&note);
            }
        }
        if !acts.is_empty() {
            self.hmy_act(acts);
        }
        if let Some(t) = self.hmy.midi_at {
            if t.elapsed().as_millis() >= 70 {
                self.hmy.midi_at = None;
                let ps: Vec<u8> = self.hmy.held.iter().copied().collect();
                let sharp = self.hmy.st.home.key.sharp();
                if let Some(c) = detect::recognize(&ps, sharp) {
                    if !c.same(&self.hmy.st.cur) {
                        self.hmy_snap();
                        self.hmy_commit(c, None, None, "", true);
                        self.hmy_save();
                        self.hmy_kick();
                    }
                }
            }
        }
    }

    // -----------------------------------------------------------------------
    // La fenetre
    // -----------------------------------------------------------------------

    /// Une autre vue envoie une melodie (la boucle du sequenceur) : elle
    /// prend la place de celle qu'on harmonise (Ctrl+Z la rend), la fenetre
    /// s'ouvre dessus.
    pub(crate) fn hmy_take_melody(&mut self, mel: Vec<(Option<u8>, f64)>) {
        if mel.iter().any(|n| n.0.is_some()) && mel != self.hmy.st.mel {
            self.hmy_snap();
            let st = &mut self.hmy.st;
            st.mel = mel;
            st.pins.clear();
            st.slot = 0;
            st.mel_changed();
        }
        self.hmy_act(vec![Act::Mode(Mode::Melody)]);
        self.queue(WinOp::HmyOpen);
    }

    pub(crate) fn hmy_toggle(&mut self) {
        if self.hmy.win.as_ref().is_some_and(|w| ui::is_shown(w.hwnd)) && !self.hmy_hidden_in_band()
        {
            self.queue(WinOp::HmyClose);
        } else {
            self.queue(WinOp::HmyOpen);
        }
    }

    fn hmy_hidden_in_band(&self) -> bool {
        self.hmy
            .win
            .as_ref()
            .is_some_and(|w| w.place == Place::Arrange)
            && !self.hmy_in_band()
    }

    pub(crate) fn hmy_in_band(&self) -> bool {
        let Some(w) = &self.hmy.win else { return false };
        let (st, h) = self.host.place_state(PLACE_ARRANGE);
        st == PLACE_HELD && h == Some(w.hwnd)
    }

    pub(crate) fn hmy_open(&mut self) {
        if let Some(w) = &self.hmy.win {
            let h = w.hwnd;
            match w.place {
                Place::Dock => self.r.dock_activate(h),
                Place::Float => win::show(h),
                Place::Arrange => {
                    if !self.hmy_in_band() && self.host.place_take(PLACE_ARRANGE, Some(h), true) {
                        self.hmy_render(true);
                    }
                }
            }
            ui::set_focus(h);
            self.hmy_render(true);
            return;
        }
        let place = self.hmy.place;
        let mode = match place {
            Place::Arrange => VIEW_PLACED,
            Place::Dock => VIEW_DOCK,
            Place::Float => VIEW_FLOAT,
        };
        let Some(hwnd) = self.host.create_view(TITLE, IDENT, -1, -1, 1100, 720, mode) else {
            self.host
                .error("la fenetre de Harmony n'a pas pu etre creee");
            return;
        };
        if place == Place::Arrange && !self.host.place_take(PLACE_ARRANGE, Some(hwnd), false) {
            self.host.destroy_window(hwnd);
            self.hmy.place = Place::Dock;
            self.hmy_open();
            return;
        }
        self.hmy_adopt(hwnd);
        if place == Place::Arrange {
            self.host.place_take(PLACE_ARRANGE, Some(hwnd), true);
            self.hmy_render(true);
        }
        ui::set_focus(hwnd);
        self.hmy_keep("hmy_open", "1");
    }

    pub(crate) fn hmy_adopt(&mut self, hwnd: Hwnd) {
        let scale = ui::dpi(hwnd) as f32 / 96.0;
        let r = self.r;
        self.hmy.win = Some(HmWin {
            hwnd,
            place: self.hmy.place,
            frame: crate::frame::Frame::default(),
            theme: self.reaper_theme(scale),
            theme_key: LOOK.iter().map(|k| r.theme_color(k)).collect(),
            tracking: false,
            closing: false,
            tip: None,
            hover: (None, Instant::now()),
        });
        self.hmy_load();
        self.hmy_sound_prepare();
        self.midi_listen_sync(false);
        self.hmy.view.mark();
        self.hmy_render(true);
    }

    pub(crate) fn hmy_shutdown(&mut self) {
        let h = self.hmy.win.as_ref().map_or(0, |w| w.hwnd.0);
        if let Some(w) = &self.hmy.win {
            self.host.frames(w.hwnd, false);
        }
        self.hmy_stop();
        self.hmy_ear_stop();
        // Le fil des sons s'arrete avant le module (aucun fil ne lui
        // survit).
        if let Some(mut j) = self.hmy.snd.job.take() {
            j.cancel.store(true, Ordering::Relaxed);
            if let Some(h) = j.handle.take() {
                let _ = h.join();
            }
        }
        self.r.ext_set(SECTION, "hmy_hwnd", &h.to_string(), false);
    }

    pub(crate) fn hmy_close(&mut self, user: bool) {
        let in_band = self.hmy_in_band();
        self.hmy_stop();
        self.hmy_ear_stop();
        if let Some(w) = &mut self.hmy.win {
            w.closing = true;
            let h = w.hwnd;
            if in_band {
                self.host.place_take(PLACE_ARRANGE, None, false);
            }
            self.host.destroy_window(h);
        }
        self.hmy.win = None;
        self.midi_listen_sync(false);
        if user {
            self.hmy_keep("hmy_open", "0");
        }
    }

    pub(crate) fn hmy_set_place(&mut self, p: Place) {
        let reopen = self.hmy.win.as_ref().is_some_and(|w| w.place != p);
        self.hmy.place = p;
        self.hmy_keep("hmy_place", p.key());
        if reopen {
            self.hmy_close(false);
        }
        self.hmy_open();
    }

    /// Les choix de place de la fenetre (et la poignee du docker).
    pub(crate) fn hmy_place_entries(&self) -> Vec<MenuEntry> {
        let p = self.hmy.place;
        let open = self.hmy.win.is_some();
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
            Some(item(4, "Close Harmony", false, open)),
        ];
        ui::flat_to_tree(&items)
    }

    pub(crate) fn hmy_place_pick(&mut self, id: u32) {
        match id {
            k @ 20..=22 => self.set_handle_mode((k - 20) as u8),
            1 => self.queue(WinOp::HmyPlace(Place::Arrange)),
            2 => self.queue(WinOp::HmyPlace(Place::Dock)),
            3 => self.queue(WinOp::HmyPlace(Place::Float)),
            4 => self.queue(WinOp::HmyClose),
            _ => {}
        }
    }

    fn hmy_theme(&self) -> Theme {
        self.hmy
            .win
            .as_ref()
            .map_or_else(|| Theme::dark(1.0), |w| w.theme.clone())
    }

    fn hmy_want_frames(&mut self, on: bool) {
        if let Some(w) = &mut self.hmy.win {
            if on {
                w.frame.wake();
            }
            if w.frame.frames_on != on {
                w.frame.frames_on = on;
                self.host.frames(w.hwnd, on);
            }
            if on {
                self.hmy.last_frame = Instant::now();
            }
        }
    }

    pub(crate) fn hmy_kick(&mut self) {
        let on = self.hmy.win.as_ref().is_some_and(|w| w.frame.frames_on);
        if !on {
            self.hmy_render(false);
        }
        self.hmy_want_frames(true);
    }

    /// Quelque chose bouge seul : les images tournent.
    fn hmy_moving(&self) -> bool {
        self.hmy_sounding() || self.hmy.view.holding()
    }

    pub(crate) fn hmy_render(&mut self, force: bool) {
        let (playing, playhead) = self.hmy_playing();
        let Some(w) = self.hmy.win.as_mut() else {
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
            let Some(w) = self.hmy.win.as_mut() else {
                return;
            };
            w.theme = th;
            self.hmy.view.mark();
        }
        let msg = self.hmy.flash.as_ref().map(|f| f.0.clone());
        let can_undo = !self.hmy.undo.is_empty();
        let HmPart {
            view,
            st,
            midi_names,
            win,
            lit,
            ..
        } = &mut self.hmy;
        let Some(w) = win.as_mut() else {
            return;
        };
        if w.frame.resize(cw, ch) || force {
            view.mark();
        }
        // Ce qui est allume change (un accord, une section) : l'image se
        // refait. Sinon la lecture ne redessine rien.
        if playing != *lit {
            *lit = playing;
            view.mark();
        }
        if view.dirty() {
            // Seules les zones qui changent se redessinent et partent a
            // l'ecran (un survol : deux cibles, pas la fenetre).
            let damage: Vec<IRect> = view
                .take_damage(cw as f32, ch as f32)
                .iter()
                .map(|r| {
                    let (x0, y0) = (r.x.floor() as i32, r.y.floor() as i32);
                    let (x1, y1) = (r.right().ceil() as i32, r.bottom().ceil() as i32);
                    IRect::new(x0, y0, x1 - x0, y1 - y0)
                })
                .collect();
            let d = data(st, playing, midi_names, can_undo, msg.as_deref());
            let (text, icons, th) = (&mut self.text, &mut self.icons, &w.theme);
            w.frame.paint(&damage, &mut self.scratch, |cv| {
                view.draw(cv, text, icons, th, &d, cw as f32, ch as f32);
            });
            let strokes = hmy_strokes(view, playhead);
            w.frame.show(w.hwnd, &damage, &strokes);
        } else {
            let strokes = hmy_strokes(view, playhead);
            w.frame.show(w.hwnd, &[], &strokes);
        }
    }

    /// Un evenement pour la vue ; ce qu'elle rend s'execute.
    pub(crate) fn hmy_feed(&mut self, ev: Ev) {
        let th = self.hmy_theme();
        let (playing, _) = self.hmy_playing();
        let can_undo = !self.hmy.undo.is_empty();
        let acts = {
            let HmPart {
                view,
                st,
                midi_names,
                ..
            } = &mut self.hmy;
            let d = data(st, playing, midi_names, can_undo, None);
            view.event(&d, &th, &ev)
        };
        if !acts.is_empty() {
            self.hmy_act(acts);
        }
        self.hmy_kick();
    }

    fn hmy_tip(&mut self) {
        let text = {
            let HmPart {
                view,
                st,
                midi_names,
                ..
            } = &self.hmy;
            let d = data(st, Playing::default(), midi_names, true, None);
            view.tip(&d)
        };
        let Some(w) = self.hmy.win.as_mut() else {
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

    /// L'ecoute au survol : un accord sous la souris depuis 300 ms sonne.
    fn hmy_hover_hear(&mut self) {
        if !self.hmy.st.hear {
            self.hmy.hover = None;
            return;
        }
        let c = {
            let HmPart {
                view,
                st,
                midi_names,
                ..
            } = &self.hmy;
            let d = data(st, Playing::default(), midi_names, true, None);
            view.hover_chord(&d)
        };
        match (c, self.hmy.hover) {
            (None, _) => self.hmy.hover = None,
            (Some(c), Some((h, t, played))) if h.same(&c) => {
                if !played && t.elapsed().as_millis() >= 300 {
                    self.hmy.hover = Some((h, t, true));
                    let v = voicings(&c, self.hmy.st.voicing()).into_iter().next();
                    if let Some(v) = v {
                        self.hmy_strum(&v.pitches, 0.3, 0.03);
                    }
                }
            }
            (Some(c), _) => self.hmy.hover = Some((c, Instant::now(), false)),
        }
    }

    pub(crate) fn hmy_tick(&mut self) {
        self.hmy.ticks = self.hmy.ticks.wrapping_add(1);
        if self
            .hmy
            .flash
            .as_ref()
            .is_some_and(|f| f.1.elapsed().as_secs_f64() > 2.5)
        {
            self.hmy.flash = None;
            self.hmy.view.mark();
        }
        let Some(hwnd) = self.hmy.win.as_ref().map(|w| w.hwnd) else {
            return;
        };
        self.hmy_sound_poll();
        self.hmy_pump();
        self.hmy_midi();
        self.hmy_ear_poll();
        // Un autre projet : son tableau.
        if self.hmy.ticks % 15 == 0 {
            let id = self.r.project_id();
            if self.hmy.project.as_ref() != Some(&id) {
                self.hmy_stop();
                self.hmy_load();
            }
        }
        if self.hmy.ticks % 60 == 1 {
            let names: Vec<String> = self.r.midi_inputs().into_iter().map(|x| x.1).collect();
            let s = names.join(", ");
            if s != self.hmy.midi_names {
                self.hmy.midi_names = s;
                self.midi_listen_sync(true);
                self.hmy.view.mark();
            }
        }
        if !ui::is_shown(hwnd) {
            return;
        }
        if self.hmy.ticks % 10 == 0 {
            let key: Vec<_> = LOOK.iter().map(|k| self.r.theme_color(k)).collect();
            if let Some(w) = &self.hmy.win {
                if w.theme_key != key {
                    let sc = w.theme.scale;
                    let th = self.reaper_theme(sc);
                    if let Some(w) = &mut self.hmy.win {
                        w.theme = th;
                        w.theme_key = key;
                    }
                    self.hmy.view.mark();
                }
            }
        }
        self.hmy_hover_hear();
        self.hmy_tip();
        if self.hmy_moving() || self.hmy.view.advance(0.0) {
            self.hmy_want_frames(true);
        } else {
            self.hmy_render(false);
        }
    }

    pub(crate) fn hmy_wnd(&mut self, m: &WinMsg) -> Option<isize> {
        let hwnd = self.hmy.win.as_ref()?.hwnd;
        if m.hwnd != hwnd {
            return None;
        }
        let (x, y) = (lo16(m.lp), hi16(m.lp));
        let md = mods_of(m);
        match m.msg {
            WM_CP_FRAME => {
                let dt = self.hmy.last_frame.elapsed().as_secs_f32();
                self.hmy.last_frame = Instant::now();
                let moving_view = self.hmy.view.advance(dt);
                self.hmy_pump();
                // Une ecoute de la guitare attend son son : on lit a l'image.
                let waiting = self.hmy.ear.ear.as_ref().is_some_and(|e| e.waiting());
                if waiting {
                    self.hmy_ear_poll();
                }
                let sounding = self.hmy_sounding();
                self.hmy_render(false);
                let idle = self.hmy.win.as_ref().is_none_or(|w| w.frame.idle());
                if !moving_view && !sounding && !waiting && !self.hmy.view.holding() && idle {
                    self.hmy_want_frames(false);
                    // La derniere image : ce qui s'eteint, la tete de
                    // lecture qui part (rien si rien n'a change).
                    self.hmy_render(false);
                }
                Some(0)
            }
            WM_CP_ACCEL => {
                let Some(k) = key_event(m) else {
                    return Some(0);
                };
                let vk = k.wp as u32;
                let route = self.hmy.view.key_route(vk, md);
                Some(match k.message {
                    msg::KEYDOWN | msg::SYSKEYDOWN => match route {
                        KeyRoute::Eat => {
                            self.last_mods = md;
                            self.hmy_feed(Ev::Key {
                                vk,
                                mods: md,
                                text: None,
                            });
                            1
                        }
                        KeyRoute::Text => -1,
                        KeyRoute::Pass => 0,
                    },
                    msg::CHAR | msg::SYSCHAR => {
                        if self.hmy.view.pop.as_ref().is_some_and(|p| p.wants_text()) {
                            -1
                        } else {
                            0
                        }
                    }
                    _ => match route {
                        KeyRoute::Eat => 1,
                        KeyRoute::Text => -1,
                        KeyRoute::Pass => 0,
                    },
                })
            }
            msg::KEYDOWN | msg::SYSKEYDOWN => {
                self.hmy_feed(Ev::Key {
                    vk: m.wp as u32,
                    mods: md,
                    text: None,
                });
                Some(0)
            }
            msg::CHAR => {
                if let Some(c) = char::from_u32(m.wp as u32) {
                    self.hmy_feed(Ev::Char(c));
                }
                Some(0)
            }
            msg::GETDLGCODE => Some(0x0004 | 0x0080 | 0x0001),
            msg::SIZE => {
                self.hmy.view.mark();
                self.hmy_render(true);
                Some(0)
            }
            msg::PAINT => {
                drop(win::Paint::begin(hwnd));
                let shown = self.hmy.win.as_mut().is_some_and(|w| w.frame.repaint(hwnd));
                if !shown {
                    self.hmy_render(true);
                }
                Some(0)
            }
            msg::ERASEBKGND => Some(1),
            msg::SETCURSOR if (m.lp & 0xFFFF) == 1 => {
                Self::mouse_over(hwnd)?;
                ui::set_pointer(self.hmy.view.cursor());
                Some(1)
            }
            msg::MOUSEMOVE => {
                if let Some(w) = &mut self.hmy.win {
                    if !w.tracking {
                        w.tracking = true;
                        ui::track_leave(hwnd);
                    }
                }
                self.hmy_feed(Ev::Move { x, y, mods: md });
                Some(0)
            }
            msg::MOUSELEAVE => {
                if let Some(w) = &mut self.hmy.win {
                    w.tracking = false;
                }
                if !self.hmy.view.holding() {
                    self.hmy_feed(Ev::Leave);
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
                if let Some(w) = &mut self.hmy.win {
                    if let Some(t) = &mut w.tip {
                        t.hide();
                    }
                }
                self.hmy_feed(Ev::Down {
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
                self.hmy_feed(Ev::Up { x, y, b, mods: md });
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
                self.hmy_feed(Ev::Wheel {
                    x: cx as f32,
                    y: cy as f32,
                    dx,
                    dy,
                    mods: md,
                });
                Some(0)
            }
            msg::CLOSE => {
                self.queue(WinOp::HmyClose);
                Some(0)
            }
            msg::DESTROY => {
                let ours = self.hmy.win.as_ref().is_some_and(|w| w.closing);
                if !ours {
                    self.hmy.win = None;
                }
                None
            }
            _ => None,
        }
    }

    /// Le chargeur ecoute les claviers tant que l'editeur (saisie pas a
    /// pas) ou Harmony en a besoin ; `force` : les entrees ont change.
    pub(crate) fn midi_listen_sync(&mut self, force: bool) {
        let want = self.ed.ed.step_input || self.ed.live.is_some() || self.hmy.listening();
        if want != self.midi_on || (force && want) {
            self.host.midi_listen(want);
            self.midi_on = want;
        }
    }

    /// Pour l'auto-test et le journal : ce que montre Harmony.
    pub(crate) fn hmy_state_line(&self) -> String {
        let st = &self.hmy.st;
        format!(
            "open={} cur={} ctx={} props={} played={} ideas={} song={} clips={} snd={}/{}/{} mode={:?}",
            self.hmy.win.is_some() as u8,
            st.cur.name(),
            st.ctx.name(),
            st.props.len(),
            st.board.played.len(),
            st.board.ideas.len(),
            st.board.song.len(),
            self.hmy.snd.clips.len(),
            self.hmy.snd.job.is_some() as u8,
            self.hmy.snd.tickets.len() + self.hmy.snd.queue.len(),
            self.hmy.snd.loading.len(),
            st.mode
        )
    }

    // -----------------------------------------------------------------------
    // L'auto-test (dans le vrai REAPER, par pas)
    // -----------------------------------------------------------------------

    /// « run » : ouvre l'outil, joue Fm7 (ii de E♭) par la carte, garde une
    /// idee, la met dans le morceau ; « state » : le tableau relu du projet,
    /// les cordes chargees ; « play » : un accord par le moteur ; « clean ».
    pub(crate) fn hmy_selftest(&mut self) {
        let r = self.r;
        let step = r.ext_get(SECTION, "selftest_hmy_step").unwrap_or_default();
        let out = match step.as_str() {
            "run" => {
                self.hmy_open();
                self.hmy_sound_prepare();
                let fm = self
                    .hmy
                    .st
                    .props
                    .iter()
                    .find(|p| p.chord.name() == "Fm7")
                    .cloned();
                let label = fm.as_ref().map_or("-".to_string(), |p| p.label.clone());
                if let Some(p) = fm {
                    self.hmy_act(vec![Act::Commit(Box::new(p))]);
                }
                self.hmy_act(vec![Act::Keep(Vec::new())]);
                let id = self.hmy.st.board.ideas.last().map_or(0, |i| i.id);
                self.hmy_act(vec![Act::AddSection { idea: id, idx: 0 }]);
                format!(
                    "run fm7={} {}",
                    label.replace(' ', "_"),
                    self.hmy_state_line()
                )
            }
            "state" => {
                self.hmy_sound_poll();
                let saved = r
                    .proj_ext_get(PROJ, "board")
                    .and_then(|t| Board::from_text(&t))
                    .is_some_and(|b| b == self.hmy.st.board);
                self.hmy_load();
                format!(
                    "state saved={} reloaded_cur={} {}",
                    saved as u8,
                    self.hmy.st.cur.name(),
                    self.hmy_state_line()
                )
            }
            "perf" => {
                // Dans la vraie fenetre : une image entiere (Orbit, puis
                // Tonnetz), et la souris qui traverse la carte.
                let Some(hwnd) = self.hmy.win.as_ref().map(|w| w.hwnd) else {
                    return r.ext_set(SECTION, "selftest_hmy", "perf closed", false);
                };
                let rc = ui::client_rect(hwnd);
                let (w, h) = ((rc.right - rc.left) as f32, (rc.bottom - rc.top) as f32);
                let full = |app: &mut App| {
                    app.hmy.view.mark();
                    let t = Instant::now();
                    app.hmy_render(false);
                    t.elapsed().as_secs_f64() * 1000.0
                };
                let orbit = full(self);
                let mut hov: Vec<f64> = Vec::new();
                let mut worst = (0.0f64, String::new());
                for k in 0..60 {
                    let x = w * 0.05 + k as f32 * w * 0.011;
                    let y = h * (0.3 + 0.04 * (k % 7) as f32);
                    let t = Instant::now();
                    let before = self.hmy.view.hover_name();
                    let th = self.hmy_theme();
                    let d = {
                        let HmPart {
                            view,
                            st,
                            midi_names,
                            ..
                        } = &mut self.hmy;
                        let d = data(st, Playing::default(), midi_names, true, None);
                        view.event(
                            &d,
                            &th,
                            &Ev::Move {
                                x,
                                y,
                                mods: cp_ui::Mods::default(),
                            },
                        );
                        view.damage_area(w, h)
                    };
                    self.hmy_render(false);
                    let ms = t.elapsed().as_secs_f64() * 1000.0;
                    if ms > worst.0 {
                        worst = (
                            ms,
                            format!(
                                "{}->{}:{:.0}%",
                                before,
                                self.hmy.view.hover_name(),
                                d / (w * h) * 100.0
                            ),
                        );
                    }
                    hov.push(ms);
                }
                // Le chemin entier d'un evenement (la vue, les gestes, l'horloge
                // d'images qui repart apres un repos).
                let mut feed = Vec::new();
                for k in 0..30 {
                    if k % 10 == 0 {
                        self.hmy_want_frames(false);
                    }
                    let t = Instant::now();
                    self.hmy_feed(Ev::Move {
                        x: w * 0.1 + k as f32 * w * 0.02,
                        y: h * 0.5,
                        mods: cp_ui::Mods::default(),
                    });
                    feed.push((k, t.elapsed().as_secs_f64() * 1000.0));
                }
                let t = Instant::now();
                self.hmy_want_frames(false);
                self.hmy_want_frames(true);
                let clock = t.elapsed().as_secs_f64() * 1000.0;
                let fmax = feed
                    .iter()
                    .fold((0, 0.0f64), |a, v| if v.1 > a.1 { *v } else { a });
                self.hmy_act(vec![Act::Map(MapKind::Tonnetz)]);
                let tz = full(self);
                self.hmy_act(vec![Act::Map(MapKind::Orbit)]);
                full(self);
                let avg = hov.iter().sum::<f64>() / hov.len() as f64;
                let max = hov.iter().fold(0.0f64, |a, v| a.max(*v));
                format!(
                    "perf size={}x{} orbit={orbit:.2} tonnetz={tz:.2} hover_avg={avg:.2} hover_max={max:.2} worst={} feed_max={:.2}@{} clock={clock:.2}",
                    w as i32,
                    h as i32,
                    worst.1.replace(' ', ""),
                    fmax.1,
                    fmax.0
                )
            }
            "ear" => {
                // Un accord gratte (cordes pincees de synthese, 6 ms par
                // corde) entre dans l'oreille par le meme chemin que
                // l'entree : la carte doit passer a cet accord, avec ce
                // doigte. Puis une note en mode Melody.
                let sr = {
                    let s = self.host.audio_srate();
                    if s > 1000.0 { s } else { 48000.0 }
                };
                let c = Chord::new(10, Q::Maj7, false);
                let v = voicings(&c, None).into_iter().next();
                let Some(v) = v else {
                    return r.ext_set(SECTION, "selftest_hmy", "ear no-voicing", false);
                };
                let mut ps = v.pitches.clone();
                ps.sort_unstable();
                let t0 = 0.05;
                let mut x = vec![0.0f32; (sr * 0.6) as usize];
                for (i, &m) in ps.iter().enumerate() {
                    let s0 = ((t0 + i as f64 * 0.006) * sr) as usize;
                    for (k, s) in pluck::pluck(m, sr).iter().enumerate() {
                        if s0 + k >= x.len() {
                            break;
                        }
                        x[s0 + k] += *s as f32 * 0.7;
                    }
                }
                self.hmy.ear.ear = Some(cp_harmony::listen::Ear::new(sr));
                let before = self.hmy.st.board.played.len();
                let mut fed = 0usize;
                let mut delay = -1.0;
                for chunk in x.chunks(256) {
                    self.hmy_hear(chunk);
                    fed += chunk.len();
                    if delay < 0.0 && self.hmy.st.cur.same(&c) {
                        delay = (fed as f64 / sr - t0) * 1000.0;
                    }
                }
                let line = format!(
                    "ear cur={} frets={} want={} played={} delay_ms={delay:.0}",
                    self.hmy.st.cur.name(),
                    self.hmy.st.voicing().map_or("-".into(), |v| v.text()),
                    v.text(),
                    self.hmy.st.board.played.len() - before,
                );
                // Une note, en mode Melody.
                self.hmy.st.mode = Mode::Melody;
                self.hmy.ear.ear = Some(cp_harmony::listen::Ear::new(sr));
                let n0 = self.hmy.st.mel.len();
                let mut y = vec![0.0f32; (sr * 0.4) as usize];
                let s0 = (0.05 * sr) as usize;
                for (k, s) in pluck::pluck(67, sr).iter().enumerate() {
                    if s0 + k >= y.len() {
                        break;
                    }
                    y[s0 + k] = *s as f32 * 0.7;
                }
                for chunk in y.chunks(256) {
                    self.hmy_hear(chunk);
                }
                let note = if self.hmy.st.mel.len() == n0 + 1 {
                    self.hmy
                        .st
                        .mel
                        .last()
                        .and_then(|n| n.0)
                        .map_or(0, i32::from)
                } else {
                    -1
                };
                self.hmy.st.mode = Mode::Chords;
                self.hmy.ear.ear = None;
                format!("{line} note={note}")
            }
            "send" => {
                // Le morceau (une section, de l'etape « run ») ecrit dans
                // Guitar Tab ; Guitar Tab le relit : transcrit, depuis le
                // MIDI, autant de notes.
                let before = r.regions().len();
                let Some(s) = self.hmy_send(None) else {
                    return r.ext_set(SECTION, "selftest_hmy", "send none", false);
                };
                let notes = s
                    .midi
                    .as_ref()
                    .and_then(|m| r.midi_notes(m))
                    .map_or(0, |n| n.len());
                self.gtab_sync();
                let (ready, doc) = self.gtab_item_tab(&s.item).unwrap_or((false, 0));
                let line = format!(
                    "send notes={notes} written={} gt_ready={} gt_doc={doc} regions={} file={}",
                    s.notes,
                    ready as u8,
                    r.regions().len() - before,
                    s.path.exists() as u8
                );
                self.hmy.sent = Some(s);
                line
            }
            "play" => {
                self.hmy_sound_poll();
                // Rejouer coupe ce qui sonnait : les voix sont celles de
                // l'accord (corde et salle de chaque note).
                self.hmy_act(vec![Act::Replay]);
                let wet = self.hmy.snd.voices.iter().filter(|v| v.1).count();
                format!(
                    "play voices={} wet={} clips={}",
                    self.hmy.snd.voices.len(),
                    wet,
                    self.hmy.snd.clips.len()
                )
            }
            "clean" => {
                // Ce que l'ecriture a pose s'en va (items, pistes, regions,
                // fichier).
                if let Some(s) = self.hmy.sent.take() {
                    r.delete_item(&s.item);
                    if let Some(m) = &s.midi {
                        r.delete_item(m);
                    }
                    for i in &s.regions {
                        r.delete_region(*i);
                    }
                    for t in &s.tracks {
                        r.delete_track(t);
                    }
                    let _ = std::fs::remove_file(&s.path);
                }
                self.hmy_close(false);
                r.proj_ext_set(PROJ, "board", "");
                r.proj_ext_set(PROJ, "melody", "");
                r.proj_ext_set(PROJ, "cfg", "");
                "cleaned".to_string()
            }
            _ => "unknown step".to_string(),
        };
        r.ext_set(SECTION, "selftest_hmy", &out, false);
    }
}

/// Ce que la vue montre.
/// Le fichier d'un son : la corde ou la salle de la note `m` a `sr` Hz.
fn snd_path(dir: &Path, sr: f64, m: u8, wet: bool) -> PathBuf {
    dir.join(format!(
        "h{}_{}_{m}_{}.wav",
        pluck::VERSION,
        sr as u32,
        if wet { "wet" } else { "dry" }
    ))
}

/// Ecrit les sons des notes `missing` (dans un fil a part), puis efface un
/// par un les sons de la premiere version (pluck_<sr>_<note>.wav).
fn write_sounds(dir: &Path, sr: f64, missing: &[u8], cancel: &AtomicBool) -> Result<(), String> {
    let room = pluck::Room::new(sr);
    for &m in missing {
        if cancel.load(Ordering::Relaxed) {
            return Err("cancelled".into());
        }
        let v = pluck::voice(m, &room);
        let dry = pluck::wav16(&v.dry, 1, sr as u32, pluck::DRY_GAIN);
        let wet = pluck::wav16(&v.wet, 2, sr as u32, pluck::WET_GAIN);
        std::fs::write(snd_path(dir, sr, m, false), dry).map_err(|e| e.to_string())?;
        std::fs::write(snd_path(dir, sr, m, true), wet).map_err(|e| e.to_string())?;
    }
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            let old = name
                .strip_prefix("pluck_")
                .and_then(|x| x.strip_suffix(".wav"))
                .is_some_and(|x| {
                    let mut it = x.split('_');
                    let ok = |p: Option<&str>| {
                        p.is_some_and(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
                    };
                    ok(it.next()) && ok(it.next()) && it.next().is_none()
                });
            if old {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    Ok(())
}

/// La tete de lecture de la melodie, en trait par-dessus l'image.
fn hmy_strokes(view: &View, playhead: Option<f64>) -> Vec<Stroke> {
    playhead
        .and_then(|b| view.playhead_stroke(b))
        .map(|(r, c)| Stroke {
            r: IRect::new(r.x as i32, r.y as i32, r.w as i32, r.h.ceil() as i32),
            c,
        })
        .into_iter()
        .collect()
}

fn data<'a>(
    st: &'a State,
    playing: Playing,
    midi: &'a str,
    can_undo: bool,
    msg: Option<&'a str>,
) -> Data<'a> {
    Data {
        mode: st.mode,
        style: st.style,
        map: st.map,
        cur: st.cur,
        home: st.home,
        readings: &st.reads,
        pin: st.pin.as_ref(),
        voicing: st.vs.get(st.vi),
        vpos: (st.vi, st.vs.len()),
        props: &st.props,
        prop_voicings: &st.pv,
        dest: st.dest,
        cycle: st.cycle,
        paths: &st.paths,
        board: &st.board,
        playing,
        hear: st.hear,
        midi,
        guitar: &st.guitar,
        listen: st.listen,
        sound_in: st.sound_in,
        can_undo,
        msg,
        mel: &st.mel,
        rhythm: st.rhythm,
        dur: st.dur,
        harmony: st.harmony.as_ref(),
        mood: st.mood,
        pins: &st.pins,
        slot: st.slot,
        route_voicings: &st.rv,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_melodie_se_relit() {
        let m = vec![(Some(76), 3.0), (None, 1.0), (Some(69), 0.5)];
        assert_eq!(mel_from(&mel_text(&m)), m);
        assert!(mel_from("x").is_empty());
    }
}
