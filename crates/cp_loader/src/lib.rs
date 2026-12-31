//! `reaper_cp_studio.dll` : la petite DLL FIXE.
//!
//! REAPER la charge au demarrage et ne la recharge jamais. Elle fait donc le
//! moins possible, et ce qui doit survivre a un rechargement du module :
//! - elle tient TOUS les enregistrements aupres de REAPER (battement, actions,
//!   classe de fenetre) et les transmet au module courant. Le module ne confie
//!   jamais a REAPER un pointeur vers son propre code, qui peut disparaitre ;
//! - elle possede les fenetres : elles restent ouvertes pendant un rechargement
//!   et le nouveau code les repeint ;
//! - elle surveille `cp_module.dll` et le recharge (voir cp_hot) ;
//! - elle porte le MOTEUR AUDIO (cp_audio) : un rechargement du module ne coupe
//!   jamais le son. Le module le pilote par `HostApi::audio`.
//!
//! Le module a charger : la premiere ligne de `reaper_cp_studio.module` a cote
//! de cette DLL (ecrit par `cargo xtask install`), sinon `cp_module.dll` a cote.
//! Journal : `<ressources REAPER>/cp_studio.log` (la session precedente dans
//! `cp_studio.prev.log`).

mod dark;
pub(crate) mod places;
mod selftest;
pub(crate) mod views;

use std::ffi::{CStr, c_void};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use cp_abi::{
    BUSY, ClipInfo, FAULT, FrameInfo, HostApi, KeyEvent, LOG_ERROR, LOG_INFO, LOG_WARN, WM_CP_FRAME,
};
use cp_audio::{AudioHost, ClipH, Load};
use cp_engine::VoiceH;
use cp_hot::{Hot, Report};
use cp_sys::audio::AudioHook;
use cp_sys::host::{self, AudioLoad, Host};
use cp_sys::reaper::Reaper;
use cp_sys::win::{self, Hwnd, Paint, WinMsg, rgb};

const POLL_EVERY: Duration = Duration::from_millis(250);
const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Owner {
    Reload,
    Status,
    TestLoop,
    TestFile,
    Dark,
    Module,
}

struct Actions {
    by_cmd: Vec<(i32, Owner)>,
    by_id: Vec<(String, i32)>,
}

static REAPER: OnceLock<Reaper> = OnceLock::new();
static HOT: OnceLock<Hot> = OnceLock::new();
static HOST_API: OnceLock<&'static HostApi> = OnceLock::new();
static LOG_PATH: OnceLock<PathBuf> = OnceLock::new();
static LOG: Mutex<Option<File>> = Mutex::new(None);
static ACTIONS: Mutex<Actions> = Mutex::new(Actions {
    by_cmd: Vec::new(),
    by_id: Vec::new(),
});
static WINDOWS: Mutex<Vec<Hwnd>> = Mutex::new(Vec::new());
static LAST_POLL: Mutex<Option<Instant>> = Mutex::new(None);
static LAST_RELOAD: Mutex<Option<String>> = Mutex::new(None);
/// Les actions du module arrivees pendant qu'il etait occupe (une action
/// lancee depuis l'une de ses fenetres, une macro qui la contient) : rejouees
/// au battement suivant au lieu d'etre perdues.
static PENDING: Mutex<Vec<i32>> = Mutex::new(Vec::new());
/// Les actions natives de REAPER que le module prend (EXT 2) : elles passent
/// d'abord par lui.
static STOLEN: Mutex<Vec<i32>> = Mutex::new(Vec::new());
/// Le bouton FX des pistes passe d'abord par le module (EXT 2).
static STEAL_FX: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Un appui pris sur le bouton FX : son relachement l'est aussi.
static EAT_UP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Les fenetres a repeindre entieres : un WM_PAINT est arrive pendant que le
/// module etait occupe.
static REPAINT: Mutex<Vec<Hwnd>> = Mutex::new(Vec::new());
/// Battements du chargeur depuis le demarrage.
static TICKS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// Le moteur audio. Fil principal seulement ; pris en `try_lock` par ce que le
/// module appelle, pour qu'une reentrance ne se bloque jamais sur elle-meme.
static AUDIO: Mutex<Option<AudioHost>> = Mutex::new(None);
static TEST: Mutex<TestState> = Mutex::new(TestState {
    loop_clip: None,
    loop_voice: None,
    file_ticket: None,
    file_voice: None,
});

static SELFTEST: Mutex<Option<selftest::SelfTest>> = Mutex::new(None);

/// Les sons des actions de test.
struct TestState {
    loop_clip: Option<ClipH>,
    loop_voice: Option<VoiceH>,
    file_ticket: Option<u32>,
    file_voice: Option<VoiceH>,
}

/// Le moteur, s'il est la et libre.
/// Le clip du module, copie dans la forme du moteur.
fn midi_clip(c: &cp_sys::host::LaneClipRef<'_>) -> cp_engine::MidiClip {
    cp_engine::MidiClip {
        id: c.id,
        notes: c
            .notes
            .iter()
            .map(|n| cp_engine::MNote {
                start: n.start,
                len: n.len,
                chan: n.chan,
                pitch: n.pitch,
                vel: n.vel,
                // La probabilite voyage dans le premier octet de reserve
                // (0 : toujours ; un module plus ancien n'y ecrit rien).
                prob: if n.pad[0] == 0 { 100 } else { n.pad[0] },
            })
            .collect(),
        len: c.len,
        loop_a: c.loop_a,
        loop_b: c.loop_b,
        looped: c.looped,
    }
    .normalized()
}

fn audio<T>(default: T, f: impl FnOnce(&mut AudioHost) -> T) -> T {
    match AUDIO.try_lock() {
        Ok(mut g) => g.as_mut().map_or(default, f),
        Err(_) => default,
    }
}

pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

// ---------------------------------------------------------------------------
// Journal
// ---------------------------------------------------------------------------

fn open_log(r: &Reaper) {
    let Some(dir) = r.resource_path() else { return };
    let path = dir.join("cp_studio.log");
    let _ = fs::rename(&path, dir.join("cp_studio.prev.log"));
    if let Ok(f) = File::create(&path) {
        *lock(&LOG) = Some(f);
        let _ = LOG_PATH.set(path);
    }
}

pub(crate) fn log(level: u32, msg: &str) {
    let (h, m, s, ms) = win::local_time();
    let tag = match level {
        LOG_WARN => "attention",
        LOG_ERROR => "ERREUR",
        _ => "info",
    };
    // `try_lock` : une panique pendant une ecriture du journal ne doit pas
    // attendre le journal qu'elle tient deja.
    if let Ok(mut g) = LOG.try_lock() {
        if let Some(f) = g.as_mut() {
            let _ = writeln!(f, "[{h:02}:{m:02}:{s:02}.{ms:03}] {tag:9} {msg}");
            let _ = f.flush();
        }
    }
}

/// Chaque panique du chargeur va au journal, avec sa pile : sans ca, elle ne
/// s'ecrit que sur une console que personne ne voit.
fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let bt = std::backtrace::Backtrace::force_capture();
        let th = std::thread::current();
        log(
            LOG_ERROR,
            &format!(
                "PANIQUE dans le chargeur (fil {}) : {info}\n{bt}",
                th.name().unwrap_or("?")
            ),
        );
    }));
}

fn console(msg: &str) {
    if let Some(r) = REAPER.get() {
        r.show_console_msg(msg);
    }
}

// ---------------------------------------------------------------------------
// Ce que le module peut demander
// ---------------------------------------------------------------------------

struct LoaderHost;

impl Host for LoaderHost {
    fn log(&self, level: u32, msg: &str) {
        log(level, &format!("[module] {msg}"));
    }

    fn get_func(&self, name: &CStr) -> *mut c_void {
        REAPER
            .get()
            .map_or(std::ptr::null_mut(), |r| r.get_func(name))
    }

    fn register_action(&self, id: &str, name: &str) -> i32 {
        register_action(id, name, Owner::Module)
    }

    fn create_window(&self, _kind: u32, title: &str, w: i32, h: i32) -> isize {
        let Some(r) = REAPER.get() else { return 0 };
        // Aucun verrou tenu ici : Windows envoie des messages pendant la
        // creation, et ils remontent jusqu'au module.
        match win::create_window(title, w, h, r.main_hwnd()) {
            Some(hwnd) => {
                lock(&WINDOWS).push(hwnd);
                hwnd.0
            }
            None => {
                log(
                    LOG_ERROR,
                    &format!("CreateWindowExW a echoue ({})", win::last_error()),
                );
                0
            }
        }
    }

    fn store_state(&self, data: &[u8]) {
        if let Some(h) = HOT.get() {
            h.store_state(data);
        }
    }

    fn generation(&self) -> u32 {
        HOT.get().map_or(0, |h| h.generation())
    }

    fn audio_load(&self, path: &str) -> u32 {
        audio(0, |a| a.load_file(path))
    }

    fn audio_poll(&self, ticket: u32) -> AudioLoad {
        match audio(Load::Failed("audio engine busy".into()), |a| {
            a.ticket(ticket)
        }) {
            Load::Pending => AudioLoad::Pending,
            Load::Ready(c) => AudioLoad::Ready(c.0),
            Load::Failed(e) => AudioLoad::Failed(e),
        }
    }

    fn audio_info(&self, clip: u32) -> Option<ClipInfo> {
        audio(None, |a| {
            a.clip_info(ClipH(clip)).map(|(frames, nch, srate)| {
                (
                    frames,
                    nch,
                    srate,
                    a.clip_decoded(ClipH(clip)).unwrap_or(frames),
                )
            })
        })
        .map(|(frames, nch, srate, decoded)| ClipInfo {
            frames,
            nch: nch as u32,
            srate,
            decoded,
        })
    }

    fn audio_release(&self, clip: u32) {
        audio((), |a| a.release(ClipH(clip)));
    }

    fn audio_peaks(
        &self,
        clip: u32,
        ch: Option<usize>,
        start: f64,
        fpp: f64,
        min: &mut [f32],
        max: &mut [f32],
    ) -> usize {
        audio(0, |a| a.peaks(ClipH(clip), ch, start, fpp, min, max))
    }

    fn audio_play(
        &self,
        port: u32,
        clip: u32,
        start: i64,
        end: i64,
        looped: bool,
        gain: f64,
    ) -> u32 {
        audio(None, |a| {
            a.play(port as usize, ClipH(clip), start, end, looped, gain)
        })
        .map_or(0, |v| v.0)
    }

    fn audio_stop(&self, voice: u32, fade_s: f64) {
        audio((), |a| a.stop(VoiceH(voice), fade_s));
    }

    fn audio_voice(&self, voice: u32) -> Option<(f64, i32)> {
        audio(None, |a| a.voice(VoiceH(voice)))
    }

    fn audio_set(&self, voice: u32, param: u32, value: f64) -> bool {
        let Some(p) = param_from(param) else {
            return false;
        };
        audio(false, |a| a.set(VoiceH(voice), p, value))
    }

    fn audio_srate(&self) -> f64 {
        audio(0.0, |a| a.core().srate())
    }

    fn midi_listen(&self, on: bool) {
        audio((), |a| a.midi_listen(on));
    }

    fn audio_now(&self) -> i64 {
        audio(0, |a| a.core().clock_now())
    }

    fn audio_play_at(
        &self,
        port: u32,
        clip: u32,
        start: i64,
        end: i64,
        looped: bool,
        gain: f64,
        at: Option<i64>,
    ) -> u32 {
        audio(None, |a| {
            a.play_at(port as usize, ClipH(clip), start, end, looped, gain, at)
        })
        .map_or(0, |v| v.0)
    }

    fn rec_start(&self, ch0: i32, ch1: i32, start: Option<i64>) -> u32 {
        audio(None, |a| a.rec_start(ch0, ch1, start)).unwrap_or(0)
    }

    fn rec_stop(&self, id: u32, at: Option<i64>) {
        audio((), |a| a.rec_stop(id, at));
    }

    fn rec_state(&self, id: u32) -> (i32, i64) {
        audio((cp_abi::REC_UNKNOWN, 0), |a| {
            a.poll();
            match a.rec_state(id) {
                cp_audio::RecState::Recording(n) => (cp_abi::REC_RECORDING, n as i64),
                cp_audio::RecState::Ready(c) => (cp_abi::REC_READY, c.0 as i64),
                cp_audio::RecState::Failed(_) => (cp_abi::REC_FAILED, 0),
                cp_audio::RecState::Unknown => (cp_abi::REC_UNKNOWN, 0),
            }
        })
    }

    fn midi_rec_start(&self, dev: i32, start: Option<i64>) -> u32 {
        audio(0, |a| a.midi_rec_start(dev, start))
    }

    fn midi_rec_stop(&self, id: u32, at: Option<i64>) {
        audio((), |a| a.midi_rec_stop(id, at));
    }

    fn midi_rec_take(&self, id: u32, cap: usize) -> Result<Option<Vec<cp_abi::MidiEvent>>, usize> {
        audio(Ok(None), |a| {
            a.poll();
            match a.midi_rec_take_if(id, cap) {
                Ok(None) => Ok(None),
                Ok(Some(v)) => Ok(Some(
                    v.into_iter()
                        .map(|e| cp_abi::MidiEvent {
                            frame: e.frame,
                            dev: e.dev,
                            len: e.len,
                            msg: e.msg,
                            pad: [0; 3],
                        })
                        .collect(),
                )),
                Err(n) => Err(n),
            }
        })
    }

    fn midi_notes(&self) -> Vec<u32> {
        audio(Vec::new(), |a| a.midi_notes())
    }

    fn clock_device(&self, dev: i32) {
        audio((), |a| a.set_clock_device(dev));
    }

    fn clock_read(&self) -> Option<[f64; 14]> {
        audio(None, |a| {
            a.clock_read().map(|(s, q)| {
                [
                    s.bpm,
                    s.bpm_err,
                    s.bpm_short,
                    s.jitter_ms,
                    s.beats,
                    s.t_last,
                    s.pos_last,
                    s.pos_next,
                    s.spt,
                    s.flags as f64,
                    s.starts as f64,
                    s.stops as f64,
                    s.ticks as f64,
                    q,
                ]
            })
        })
    }

    fn audio_route(&self, port: u32, guid: Option<&str>) -> bool {
        audio(false, |a| a.route_port(port as usize, guid))
    }

    // --- l'extension : les lanes MIDI de la Session

    fn ports(&self) -> u32 {
        cp_engine::types::MAX_PORTS as u32
    }

    fn lane_play(
        &self,
        port: u32,
        clip: cp_sys::host::LaneClipRef<'_>,
        from: f64,
        fpb: f64,
        at: Option<i64>,
    ) -> bool {
        let c = std::sync::Arc::new(midi_clip(&clip));
        audio(false, |a| {
            a.lane(
                port as usize,
                at,
                cp_engine::LaneOp::Play { clip: c, from, fpb },
            )
        })
    }

    fn lane_update(&self, port: u32, clip: cp_sys::host::LaneClipRef<'_>) -> bool {
        let c = std::sync::Arc::new(midi_clip(&clip));
        audio(false, |a| a.lane_update(port as usize, c))
    }

    fn lane_stop(&self, port: u32, at: Option<i64>) -> bool {
        audio(false, |a| {
            a.lane(port as usize, at, cp_engine::LaneOp::Stop)
        })
    }

    fn lane_rate(&self, port: u32, fpb: f64, at: Option<i64>) -> bool {
        audio(false, |a| {
            a.lane(port as usize, at, cp_engine::LaneOp::Rate { fpb })
        })
    }

    fn lane_msg(&self, port: u32, at: Option<i64>, msg: &[u8]) -> bool {
        if msg.is_empty() || msg.len() > 3 {
            return false;
        }
        let mut m = [0u8; 3];
        m[..msg.len()].copy_from_slice(msg);
        audio(false, |a| {
            a.lane(
                port as usize,
                at,
                cp_engine::LaneOp::Msg {
                    len: msg.len() as u8,
                    msg: m,
                },
            )
        })
    }

    fn lane_query(&self, port: u32) -> Option<cp_abi::LaneInfo> {
        audio(None, |a| {
            a.lane_query(port as usize).map(|s| cp_abi::LaneInfo {
                state: s.state,
                dropped: s.dropped,
                clip: s.clip,
                pos: s.pos,
                beats: s.beats,
                frame: s.frame,
                started: s.started,
            })
        })
    }

    fn stop_at(&self, voice: u32, at: i64, fade_s: f64) -> bool {
        audio(false, |a| a.stop_at(VoiceH(voice), at, fade_s))
    }

    fn midi_sent(&self, port: u32) -> u64 {
        audio(0, |a| a.port_midi_sent(port as usize))
    }

    fn lane_cancel(&self, port: u32) -> bool {
        audio(false, |a| {
            a.lane(port as usize, None, cp_engine::LaneOp::Cancel)
        })
    }

    fn steal_action(&self, cmd: i32, on: bool) -> bool {
        if cmd <= 0 {
            return false;
        }
        let mut s = lock(&STOLEN);
        s.retain(|&c| c != cmd);
        if on {
            s.push(cmd);
        }
        true
    }

    fn steal_fx_button(&self, on: bool) -> bool {
        STEAL_FX.store(on, std::sync::atomic::Ordering::Relaxed);
        true
    }

    fn out_read(
        &self,
        ch0: i32,
        ch1: i32,
        io: &mut cp_abi::OutRead,
        l: &mut [f32],
        r: &mut [f32],
    ) -> usize {
        out_watch(ch0, ch1);
        cp_audio::outtap::read(ch0, ch1, io, l, r)
    }

    fn clip_save(&self, clip: u32, path: &str) -> bool {
        let r = audio(Err("no audio".to_string()), |a| {
            a.save_wav(ClipH(clip), std::path::Path::new(path))
        });
        if let Err(e) = &r {
            log(
                cp_abi::LOG_WARN,
                &format!("prise : {path} non ecrite ({e})"),
            );
        }
        r.is_ok()
    }

    fn audio_levels(&self, port: u32) -> Option<[f32; 2]> {
        audio(None, |a| Some(a.port_levels(port as usize)))
    }

    fn audio_stretch(&self, clip: u32, start: i64, end: i64, tempo: f64, shift: f64) -> u32 {
        audio(0, |a| a.stretch(ClipH(clip), start, end, tempo, shift))
    }

    fn audio_thumb(&self, path: &str, min: &mut [f32], max: &mut [f32]) -> i32 {
        match audio(cp_audio::Thumb::Failed, |a| a.thumb(path)) {
            cp_audio::Thumb::Pending => 0,
            cp_audio::Thumb::Failed => -1,
            cp_audio::Thumb::Ready(d) => {
                // Reechantillonne les tranches a la taille demandee.
                let n = min.len().min(max.len());
                for i in 0..n {
                    let a = i * d.len() / n.max(1);
                    let b = ((i + 1) * d.len() / n.max(1)).max(a + 1).min(d.len());
                    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
                    for e in &d[a..b] {
                        lo = lo.min(e[0]);
                        hi = hi.max(e[1]);
                    }
                    min[i] = lo;
                    max[i] = hi;
                }
                1
            }
        }
    }

    fn create_view(
        &self,
        title: &str,
        ident: &str,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        mode: i32,
    ) -> isize {
        let Some(r) = REAPER.get() else { return 0 };
        let docked = mode == cp_abi::VIEW_DOCK;
        let placed = mode == cp_abi::VIEW_PLACED;
        // Aucun verrou tenu : Windows envoie des messages pendant la creation.
        log(
            LOG_INFO,
            &format!(
                "vue : creation de {title} ({})",
                if docked {
                    "ancree"
                } else if placed {
                    "a placer"
                } else {
                    "flottante"
                }
            ),
        );
        let Some(hwnd) = win::create_view(title, x, y, w, h, r.main_hwnd(), docked || placed)
        else {
            log(
                LOG_ERROR,
                &format!("creation de la vue refusee ({})", win::last_error()),
            );
            return 0;
        };
        lock(&WINDOWS).push(hwnd);
        if docked {
            log(LOG_INFO, "vue : ajout au docker");
            r.dock_add(hwnd, title, ident);
            log(LOG_INFO, "vue : onglet active");
            r.dock_activate(hwnd);
        } else if !placed {
            win::show(hwnd);
        }
        log(LOG_INFO, "vue : prete");
        hwnd.0
    }

    fn destroy_window(&self, hwnd: isize) {
        let h = Hwnd(hwnd);
        if !lock(&WINDOWS).contains(&h) {
            return;
        }
        views::forget(h);
        places::forget(h);
        // Retirer du docker AVANT de detruire : dans l'autre sens, REAPER
        // garde une reference vers une fenetre morte.
        if let Some(r) = REAPER.get() {
            log(LOG_INFO, "vue : retrait du docker");
            r.dock_remove(h);
        }
        log(LOG_INFO, "vue : destruction");
        win::destroy_window(h);
        log(LOG_INFO, "vue : detruite");
    }

    fn frames(&self, hwnd: isize, on: bool) {
        // Pas de ligne par demande : une vue animee en fait des dizaines par
        // seconde, et le journal en etait noye.
        if lock(&WINDOWS).contains(&Hwnd(hwnd)) {
            views::frames(Hwnd(hwnd), on);
        } else {
            log(
                LOG_WARN,
                &format!("cadence demandee pour une fenetre inconnue ({hwnd:#x}) : ignoree"),
            );
        }
    }

    fn frame_info(&self) -> FrameInfo {
        views::frame_info()
    }

    fn place_take(&self, place: u32, hwnd: isize, show: bool) -> bool {
        let Some(r) = REAPER.get() else { return false };
        if hwnd != 0 && !lock(&WINDOWS).contains(&Hwnd(hwnd)) {
            log(
                LOG_WARN,
                "place demandee pour une fenetre inconnue : refusee",
            );
            return false;
        }
        places::take(r, place, Hwnd(hwnd), show)
    }

    fn place_state(&self, place: u32) -> (i32, isize) {
        places::state(place)
    }

    fn set_keyless(&self, hwnd: isize, on: bool) {
        if lock(&WINDOWS).contains(&Hwnd(hwnd)) {
            views::set_keyless(Hwnd(hwnd), on);
        }
    }

    fn audio_input(&self, ch0: i32, ch1: i32, out: &mut [f32]) -> usize {
        capture_watch(ch0, ch1);
        cp_audio::capture::read(ch0, ch1, out)
    }
}

/// Les sorties lues par Scope, depuis quand elles se comptent, et si le
/// journal les a dites.
static OUT: Mutex<Option<(i32, i32, Instant, bool)>> = Mutex::new(None);

/// Le nombre de sorties de la carte, relu quand la paire change puis chaque
/// seconde (la carte se ferme et se rouvre sans prevenir) ; ce que le crochet
/// en copie, dit une fois au journal.
fn out_watch(ch0: i32, ch1: i32) {
    let Some(r) = REAPER.get() else { return };
    let mut g = lock(&OUT);
    match g.as_mut() {
        Some(c) if c.0 == ch0 && c.1 == ch1 => {
            if ch0 < 0 || c.2.elapsed() < Duration::from_secs(1) {
                return;
            }
            c.2 = Instant::now();
            let card = AudioHook::refresh_outputs(r);
            if std::mem::replace(&mut c.3, true) {
                return;
            }
            let (ok, none, peak) = cp_audio::outtap::take_stats();
            let told = AudioHook::announced().map_or(-1, |a| a.1);
            log(
                if ok == 0 && none > 0 {
                    LOG_WARN
                } else {
                    LOG_INFO
                },
                &format!(
                    "scope : sorties {ch0}/{ch1}, {ok} bloc(s) copies, {none} sans sortie, crete {peak:.4} ; la carte a {card} sorties, le crochet en annonce {told}"
                ),
            );
        }
        _ => {
            *g = Some((ch0, ch1, Instant::now(), false));
            if ch0 >= 0 {
                AudioHook::refresh_outputs(r);
                cp_audio::outtap::take_stats();
            }
        }
    }
}

/// L'entree suivie par l'accordeur, depuis quand, et si le journal l'a dite.
static CAPTURE: Mutex<Option<(i32, i32, Instant, bool)>> = Mutex::new(None);

/// A chaque lecture de l'entree : relit les entrees de la carte quand l'entree
/// change, et dit au journal, deux secondes apres, ce que le crochet en recoit.
fn capture_watch(ch0: i32, ch1: i32) {
    let Some(r) = REAPER.get() else { return };
    let mut g = lock(&CAPTURE);
    let same = g.as_ref().is_some_and(|c| c.0 == ch0 && c.1 == ch1);
    if !same {
        *g = Some((ch0, ch1, Instant::now(), ch0 < 0));
        if ch0 >= 0 {
            AudioHook::refresh_inputs(r);
            cp_audio::capture::take_stats();
        }
        return;
    }
    let Some(c) = g.as_mut() else { return };
    if c.3 || c.2.elapsed() < Duration::from_secs(2) {
        return;
    }
    c.3 = true;
    let card = AudioHook::refresh_inputs(r);
    let (ok, none, peak) = cp_audio::capture::take_stats();
    let (inn, outn, gb) = AudioHook::announced().unwrap_or((-1, -1, false));
    let db = if peak > 0.0 {
        format!("{:.0} dB", 20.0 * peak.log10())
    } else {
        "silence".into()
    };
    log(
        if ok == 0 { LOG_WARN } else { LOG_INFO },
        &format!(
            "accordeur : entree {}{} ; la carte a {card} entrees, le crochet en annonce {inn} (sorties {outn}, GetBuffer {}) ; {ok} blocs lus, {none} sans entree ; crete {db}",
            ch0 + 1,
            if ch1 >= 0 {
                format!("/{}", ch1 + 1)
            } else {
                String::new()
            },
            if gb { "oui" } else { "NON" },
        ),
    );
}

/// Une touche du crochet clavier, demandee au module. Rend le code du crochet.
fn ask_module_key(h: Hwnd, ev: &KeyEvent) -> i32 {
    let Some(hot) = HOT.get() else { return 0 };
    let mut out: isize = 0;
    let lp = ev as *const KeyEvent as isize;
    let sane = hot.fault().is_none();
    match hot.call(|api| (api.wnd_proc)(h.0, views::ACCEL_MSG, ev.message as usize, lp, &mut out)) {
        Some(1) => out as i32,
        Some(FAULT) => {
            check_fault(sane, "touche");
            0
        }
        _ => 0,
    }
}

/// La coche d'une action du module (ou du mode sombre).
fn toggle_state(cmd: i32) -> i32 {
    let owner = lock(&ACTIONS)
        .by_cmd
        .iter()
        .find(|&&(c, _)| c == cmd)
        .map(|e| e.1);
    if owner == Some(Owner::Dark) {
        return dark::is_on() as i32;
    }
    if owner != Some(Owner::Module) {
        return -1;
    }
    let hot = HOT.get();
    let sane = hot.is_some_and(|h| h.fault().is_none());
    // REAPER n'entend que 1, 0 ou -1 (pas de coche).
    match hot.and_then(|h| h.call(|api| (api.toggle_state)(cmd))) {
        Some(v @ (0 | 1)) => v,
        Some(FAULT) => {
            check_fault(sane, "coche d'une action");
            -1
        }
        _ => -1,
    }
}

fn param_from(n: u32) -> Option<cp_engine::Param> {
    use cp_engine::Param::*;
    const ALL: [cp_engine::Param; 24] = [
        Rate, Gain, Pan, LoopStart, LoopEnd, FadeIn, FadeOut, Pos, Loop, Env, Attack, Decay,
        Sustain, Release, ACurve, DCurve, RCurve, Gate, EnvPts, Interp, Reverse, Tempo, Shift,
        LoopXfade,
    ];
    ALL.iter().copied().find(|p| *p as u32 == n)
}

/// Idempotent par identifiant : apres un rechargement, le module retrouve le
/// meme numero de commande (REAPER garde l'action, et les raccourcis de
/// Cedric dessus).
fn register_action(id: &str, name: &str, owner: Owner) -> i32 {
    {
        let mut a = lock(&ACTIONS);
        if let Some(&(_, cmd)) = a.by_id.iter().find(|(i, _)| i == id) {
            if let Some(e) = a.by_cmd.iter_mut().find(|(c, _)| *c == cmd) {
                e.1 = owner;
            }
            return cmd;
        }
    }
    let Some(r) = REAPER.get() else { return 0 };
    let cmd = r.register_action(id, name);
    if cmd == 0 {
        log(LOG_ERROR, &format!("action refusee par REAPER : {id}"));
        return 0;
    }
    let mut a = lock(&ACTIONS);
    a.by_id.push((id.to_string(), cmd));
    a.by_cmd.push((cmd, owner));
    cmd
}

// ---------------------------------------------------------------------------
// Rechargement
// ---------------------------------------------------------------------------

fn invalidate_all() {
    let ws = lock(&WINDOWS).clone();
    for h in ws {
        win::invalidate(h);
    }
}

pub(crate) fn reload(force: bool) -> Option<Result<Report, String>> {
    let (hot, api) = (HOT.get()?, HOST_API.get()?);
    let r = hot.poll(Instant::now(), api, force)?;
    match &r {
        Ok(rep) => {
            let (h, m, s, _) = win::local_time();
            let line = format!(
                "generation {} a {h:02}:{m:02}:{s:02}, {} ms, etat {}{}",
                rep.generation,
                rep.elapsed.as_millis(),
                if rep.state_saved {
                    "transmis"
                } else {
                    "repris du dernier rangement"
                },
                if rep.init_ok { "" } else { ", INIT EN ECHEC" },
            );
            log(LOG_INFO, &format!("module charge : {line}"));
            *lock(&LAST_RELOAD) = Some(line);
            invalidate_all();
        }
        Err(e) => log(
            LOG_ERROR,
            &format!("rechargement refuse, l'ancien module reste : {e}"),
        ),
    }
    Some(r)
}

fn check_fault(before: bool, what: &str) {
    if let Some(hot) = HOT.get() {
        if before && hot.fault().is_some() {
            log(
                LOG_ERROR,
                &format!("module mis de cote ({what}) jusqu'a la prochaine construction"),
            );
            // Un module tombe ne laisse jamais REAPER sans arrangement ni
            // transport.
            places::release_all();
            invalidate_all();
        }
    }
}

/// Dit au journal, une fois par fil audio (une seconde environ apres son
/// premier bloc), s'il se tient loin du premier coeur.
fn say_audio_thread() {
    static SAID: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let Some(p) = cp_audio::place::placed().filter(|p| p.blocks > 500) else {
        return;
    };
    if SAID.swap(p.thread, std::sync::atomic::Ordering::Relaxed) == p.thread {
        return;
    }
    log(
        if p.ok { LOG_INFO } else { LOG_WARN },
        &format!(
            "fil audio {} : {} ({} processeurs sur {}) ; {} blocs, {} sur le coeur 0",
            p.thread,
            if p.ok {
                "loin du coeur 0"
            } else {
                "Windows REFUSE de le placer"
            },
            p.kept.0,
            p.kept.1,
            p.blocks,
            p.on_first
        ),
    );
}

/// Le gardien d'Audio Check veut la carte un instant : REAPER la lui prete,
/// sauf s'il joue ou enregistre (voir [`cp_sys::release`]).
fn lend_card(now: Instant) {
    struct Lend {
        host: cp_sys::release::Host,
        /// Le son de REAPER etait ouvert : a rouvrir.
        was: bool,
        /// La reprise : son debut, le dernier essai. Un projet qui se charge,
        /// une boite ouverte : REAPER ne rouvre rien, on insiste.
        back: Option<(Instant, Instant)>,
    }
    const EVERY: Duration = Duration::from_secs(1);
    const GIVE_UP: Duration = Duration::from_secs(120);
    static LEND: Mutex<Option<Lend>> = Mutex::new(None);
    let Some(r) = REAPER.get() else { return };
    let mut l = lock(&LEND);
    if l.is_none() {
        *l = cp_sys::release::Host::new().map(|host| Lend {
            host,
            was: false,
            back: None,
        });
    }
    let Some(l) = l.as_mut() else { return };
    let busy = || r.play_state() != 0 || audio(true, |a| a.stats().active_voices > 0);
    match l.host.step(now, busy) {
        Some(cp_sys::release::Act::Quit) => {
            // Pretee avant d'etre reprise : elle reste a rouvrir.
            l.was = cp_sys::audio::device_running(r) || l.back.take().is_some();
            cp_sys::audio::device_open(r, false);
            l.host.freed();
            log(LOG_INFO, "carte son pretee au gardien");
        }
        Some(cp_sys::release::Act::Init) if l.was => {
            cp_sys::audio::device_open(r, true);
            l.back = Some((now, now));
        }
        _ => {}
    }
    let Some((from, last)) = l.back else { return };
    let waited = now.duration_since(from);
    if cp_sys::audio::device_running(r) {
        log(
            LOG_INFO,
            &format!("carte son reprise en {:.1} s", waited.as_secs_f32()),
        );
        l.back = None;
    } else if waited > GIVE_UP {
        log(LOG_ERROR, "carte son : REAPER ne la reprend pas");
        l.back = None;
    } else if now.duration_since(last) >= EVERY {
        cp_sys::audio::device_open(r, true);
        l.back = Some((from, now));
    }
}

fn on_timer() {
    let now = Instant::now();
    lend_card(now);
    let due = {
        let mut lp = lock(&LAST_POLL);
        let due = lp.is_none_or(|t| now.duration_since(t) >= POLL_EVERY);
        if due {
            *lp = Some(now);
        }
        due
    };
    if due {
        reload(false);
        say_audio_thread();
    }
    audio((), |a| a.poll());
    let ticks = TICKS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    if let Some(r) = REAPER.get() {
        places::guard(r);
        // Le mode sombre garde, une fois REAPER construit.
        if ticks == 20 {
            dark::restore(r);
        }
    }
    test_file_poll();
    selftest_tick();
    if let Some(hot) = HOT.get() {
        // Les actions reportees, hors de tout message du module.
        // Les fenetres qu'un module occupe n'a pas pu peindre.
        let repaint: Vec<Hwnd> = std::mem::take(&mut *lock(&REPAINT));
        for h in repaint.into_iter().filter(|&h| win::is_window(h)) {
            win::invalidate(h);
        }
        let pending: Vec<i32> = std::mem::take(&mut *lock(&PENDING));
        for cmd in pending {
            let sane = hot.fault().is_none();
            if hot.call(|api| (api.on_action)(cmd)) == Some(FAULT) {
                check_fault(sane, "action reportee");
            }
        }
        let sane = hot.fault().is_none();
        hot.call(|api| (api.tick)());
        check_fault(sane, "battement");
    }
}

fn status_text() -> String {
    let mut s = String::from("CP Studio status\n");
    s += &format!("  loader: {VERSION} (ABI {})\n", cp_abi::ABI);
    if let Some(hot) = HOT.get() {
        let src = hot.source();
        s += &format!(
            "  module source: {} ({})\n",
            src.display(),
            if src.exists() { "found" } else { "MISSING" }
        );
        s += &format!("  generation: {}\n", hot.generation());
        let st = match hot.fault() {
            Some(f) => format!("faulted: {f}"),
            None if hot.is_loaded() => "running".into(),
            None => "not loaded".into(),
        };
        s += &format!("  state: {st}\n");
    }
    if let Some(l) = lock(&LAST_RELOAD).as_ref() {
        s += &format!("  last reload: {l}\n");
    }
    s += &format!("  windows: {}\n", lock(&WINDOWS).len());
    if let Some(st) = audio(None, |a| Some(a.stats())) {
        s += &format!(
            "  audio: {} Hz, {} blocks of {}, hook {}, ports open {}\n",
            st.srate,
            st.blocks,
            st.last_block,
            if st.hook { "on" } else { "OFF" },
            st.ports_open
        );
        s += &format!(
            "  audio pulls: {} calls, over {} / under {}, rewinds {} / skips {}, busy renders {}, lost commands {}\n",
            st.calls,
            st.over_pulls,
            st.under_pulls,
            st.rewinds,
            st.skips,
            st.busy_renders,
            st.dropped_commands
        );
        if let Some(p) = cp_audio::place::placed() {
            s += &format!(
                "  audio thread: {} ({} of {} processors), {} blocks, {} on core 0\n",
                if p.ok {
                    "away from core 0"
                } else {
                    "NOT placed"
                },
                p.kept.0,
                p.kept.1,
                p.blocks,
                p.on_first
            );
        }
        s += &format!(
            "  audio load: {:.3} % of the audio thread, {} voices, {} clips ({:.1} MB), {} decoding\n",
            st.load_percent(),
            st.active_voices,
            st.clips,
            st.bytes as f64 / 1e6,
            st.decoding
        );
        s += &format!(
            "  streamed files: {}, blocks without their page: {}\n",
            st.streams, st.stream_misses
        );
    }
    if let Some(p) = LOG_PATH.get() {
        s += &format!("  log: {}\n", p.display());
    }
    s
}

/// Une action native que le module a prise : il la traite (1) ou la laisse
/// a REAPER (0, et aussi s'il est occupe, absent ou en faute).
fn stolen_action(cmd: i32) -> bool {
    if !lock(&STOLEN).contains(&cmd) {
        return false;
    }
    let hot = HOT.get();
    let sane = hot.is_some_and(|h| h.fault().is_none());
    match hot.and_then(|h| h.call(|api| (api.on_action)(cmd))) {
        Some(FAULT) => {
            check_fault(sane, "action prise");
            false
        }
        Some(1) => true,
        _ => false,
    }
}

/// Le numero de piste d'une boite « Add FX to Track 3 "Basse" » (0 : la
/// maitre). Aucun : une autre boite, ou une chaine que le navigateur ne
/// remplit pas (entree, monitoring, prise).
fn add_fx_target(title: &str) -> Option<i32> {
    let rest = title.strip_prefix("Add FX to")?;
    let rest = rest.trim_start_matches([':', ' ']);
    let low = rest.to_ascii_lowercase();
    if ["input", "monitor", "item", "take", "record"]
        .iter()
        .any(|w| low.contains(w))
    {
        return None;
    }
    if low.starts_with("master") {
        return Some(0);
    }
    let digits: String = rest
        .strip_prefix("Track ")?
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits
        .parse::<i32>()
        .ok()
        .filter(|&n| n > 0 && n <= cp_abi::ADD_FX_MAX_TRACK)
}

/// Les titres de boites « Add FX » deja ecrits au journal.
static ADD_FX_SEEN: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// La derniere boite prise, et quand (deux crochets la voient).
static ADD_FX_LAST: Mutex<Option<(isize, Instant)>> = Mutex::new(None);

/// Une fenetre s'active : si c'est la boite « Add FX to ... » de REAPER et
/// que le module la prend, elle se ferme (comme « Cancel ») et le
/// navigateur d'effets s'ouvre pour la meme piste.
pub(crate) fn add_fx_window(h: Hwnd) {
    use std::sync::atomic::Ordering::Relaxed;
    if !STEAL_FX.load(Relaxed) {
        return;
    }
    let title = cp_sys::ui::window_text(h);
    if !title.starts_with("Add FX") || !cp_sys::ui::is_visible(h) {
        return;
    }
    {
        let last = lock(&ADD_FX_LAST);
        if last.is_some_and(|(w, t)| w == h.0 && t.elapsed().as_secs_f64() < 0.5) {
            return;
        }
    }
    let target = add_fx_target(&title);
    {
        let mut seen = lock(&ADD_FX_SEEN);
        if seen.len() < 20 && !seen.contains(&title) {
            seen.push(title.clone());
            log(
                LOG_INFO,
                &format!("boite de REAPER « {title} » : piste {target:?}"),
            );
        }
    }
    let Some(n) = target else { return };
    let hot = HOT.get();
    let sane = hot.is_some_and(|h| h.fault().is_none());
    let code = cp_abi::ACTION_ADD_FX_TO - n;
    match hot.and_then(|hh| hh.call(|api| (api.on_action)(code))) {
        Some(FAULT) => check_fault(sane, "boite Add FX"),
        Some(1) => {
            const WM_COMMAND: u32 = 0x0111;
            const IDCANCEL: usize = 2;
            *lock(&ADD_FX_LAST) = Some((h.0, Instant::now()));
            cp_sys::ui::show_window(h, false);
            win::post_message(h, WM_COMMAND, IDCANCEL, 0);
        }
        _ => {}
    }
}

/// Le crochet souris : le clavier suit le dernier clic (`views`), et le
/// bouton FX d'une piste passe d'abord par le module. Vrai : le message est
/// pris.
fn on_mouse(h: Hwnd, msg: u32, x: i32, y: i32) -> bool {
    use std::sync::atomic::Ordering::Relaxed;
    views::on_mouse(h, msg);
    const DOWN: u32 = 0x201;
    const DBL: u32 = 0x203;
    const UP: u32 = 0x202;
    if msg == UP {
        return EAT_UP.swap(false, Relaxed);
    }
    if (msg != DOWN && msg != DBL) || !STEAL_FX.load(Relaxed) {
        return false;
    }
    let Some(r) = REAPER.get() else { return false };
    let (_, info) = r.thing_at(x, y);
    if info != "tcp.fx" && info != "mcp.fx" {
        return false;
    }
    let hot = HOT.get();
    let sane = hot.is_some_and(|h| h.fault().is_none());
    let took = match hot.and_then(|h| h.call(|api| (api.on_action)(cp_abi::ACTION_FX_BUTTON))) {
        Some(FAULT) => {
            check_fault(sane, "bouton FX");
            false
        }
        Some(1) => true,
        _ => false,
    };
    if took {
        EAT_UP.store(true, Relaxed);
    }
    took
}

fn on_command(cmd: i32) -> bool {
    let owner = lock(&ACTIONS)
        .by_cmd
        .iter()
        .find(|(c, _)| *c == cmd)
        .map(|e| e.1);
    match owner {
        None => stolen_action(cmd),
        Some(Owner::Reload) => {
            let msg = match reload(true) {
                Some(Ok(r)) => {
                    format!("CP Studio: module reloaded (generation {})\n", r.generation)
                }
                Some(Err(e)) => format!("CP Studio: reload refused, previous module kept: {e}\n"),
                None => "CP Studio: reload deferred (module busy)\n".into(),
            };
            console(&msg);
            true
        }
        Some(Owner::Status) => {
            console(&status_text());
            true
        }
        Some(Owner::TestLoop) => {
            test_loop_toggle();
            true
        }
        Some(Owner::TestFile) => {
            test_file_start();
            true
        }
        Some(Owner::Dark) => {
            if let Some(r) = REAPER.get() {
                dark::set(r, !dark::is_on(), true);
            }
            true
        }
        Some(Owner::Module) => {
            let hot = HOT.get();
            let sane = hot.is_some_and(|h| h.fault().is_none());
            match hot.and_then(|h| h.call(|api| (api.on_action)(cmd))) {
                Some(FAULT) => check_fault(sane, "action"),
                Some(BUSY) => {
                    let mut p = lock(&PENDING);
                    if p.len() < 16 {
                        p.push(cmd);
                    }
                    log(
                        LOG_INFO,
                        "action du module reportee au battement (module occupe)",
                    );
                }
                Some(_) => {}
                None => log(
                    LOG_WARN,
                    "action du module ignoree : module absent ou en faute",
                ),
            }
            true
        }
    }
}

// ---------------------------------------------------------------------------
// Les sons de test
// ---------------------------------------------------------------------------

pub(crate) fn module_generation() -> u32 {
    HOT.get().map_or(0, |h| h.generation())
}

pub(crate) fn views_count() -> usize {
    lock(&WINDOWS).len()
}

pub(crate) fn first_view() -> Option<Hwnd> {
    view_titled("CP Browser")
}

/// Une de nos fenetres, par son titre.
pub(crate) fn view_titled(title: &str) -> Option<Hwnd> {
    let ws = lock(&WINDOWS).clone();
    ws.into_iter()
        .find(|&h| cp_sys::ui::window_text(h) == title)
}

fn selftest_tick() {
    let mut g = lock(&SELFTEST);
    let Some(st) = g.as_mut() else { return };
    let done = if st.wants_audio() {
        audio(false, |a| st.tick(a));
        false
    } else {
        // Hors du verrou du moteur : l'interface appelle le module, qui
        // appelle le moteur.
        let mut taken = g.take();
        drop(g);
        let done = taken.as_mut().is_some_and(|s| s.tick_ui());
        g = lock(&SELFTEST);
        *g = taken;
        done
    };
    let Some(st) = g.as_mut() else { return };
    if done {
        let quit = st.quit_after();
        *g = None;
        drop(g);
        if quit {
            // Pas de « Quit » : le projet sans nom que le test a modifie
            // ouvrirait la question « enregistrer ? » (mesure du 2026-11-28),
            // et une sortie propre reecrirait reaper.ini avec l'etat que le
            // test laisse (docks, fenetres). `cargo xtask reaper-test` arrete
            // REAPER des que le verdict est ecrit.
            log(LOG_INFO, "[selftest] fini : l'outil arrete REAPER");
        }
    }
}

/// Lance la boucle de test, ou l'arrete (fondu de 20 ms).
fn test_loop_toggle() {
    let mut t = lock(&TEST);
    let msg = audio("CP Studio: audio engine not available\n".to_string(), |a| {
        if let Some(v) = t.loop_voice.take() {
            a.stop(v, 0.02);
            return "CP Studio: test loop stopped\n".into();
        }
        let clip = match t.loop_clip.filter(|c| a.clip_info(*c).is_some()) {
            Some(c) => c,
            None => {
                let sr = a.core().srate();
                let (s, _) = cp_audio::testloop::synth(sr);
                match a.load_samples(s, 2, sr) {
                    Ok(c) => c,
                    Err(e) => return format!("CP Studio: test loop refused: {e}\n"),
                }
            }
        };
        t.loop_clip = Some(clip);
        match a.play(0, clip, 0, 0, true, 1.0) {
            Some(v) => {
                t.loop_voice = Some(v);
                format!(
                    "CP Studio: test loop playing ({} Hz). Run the action again to stop it.\n",
                    a.core().srate()
                )
            }
            None => "CP Studio: test loop refused by the engine\n".into(),
        }
    });
    drop(t);
    log(LOG_INFO, msg.trim_end());
    console(&msg);
}

/// Demande un fichier et le joue une fois, par le decodeur et le moteur.
fn test_file_start() {
    let Some(r) = REAPER.get() else { return };
    let Some(path) = r.ask_file_to_read("CP Studio: play an audio file", "wav") else {
        return;
    };
    let mut t = lock(&TEST);
    if let Some(v) = t.file_voice.take() {
        audio((), |a| a.stop(v, 0.01));
    }
    t.file_ticket = audio(None, |a| Some(a.load_file(&path)));
    log(LOG_INFO, &format!("fichier de test demande : {path}"));
}

fn test_file_poll() {
    let mut t = lock(&TEST);
    let Some(ticket) = t.file_ticket else { return };
    let state = audio(Load::Pending, |a| a.ticket(ticket));
    match state {
        Load::Pending => {}
        Load::Ready(c) => {
            t.file_ticket = None;
            let v = audio(None, |a| {
                let v = a.play(0, c, 0, 0, false, 1.0);
                // Le clip part du vivier des que la voix l'a fini.
                a.release(c);
                v
            });
            t.file_voice = v;
            console(if v.is_some() {
                "CP Studio: playing the file\n"
            } else {
                "CP Studio: the engine refused to play the file\n"
            });
        }
        Load::Failed(e) => {
            t.file_ticket = None;
            log(LOG_WARN, &format!("fichier de test refuse : {e}"));
            console(&format!("CP Studio: cannot play this file: {e}\n"));
        }
    }
}

// ---------------------------------------------------------------------------
// Fenetres
// ---------------------------------------------------------------------------

fn paint_placeholder(h: Hwnd) {
    let Some(p) = Paint::begin(h) else { return };
    let (w, hh) = p.size();
    p.fill(0, 0, w, hh, rgb(28, 28, 32));
    p.text(24, 20, "CP Studio", rgb(230, 230, 235));
    let line = match HOT.get() {
        Some(hot) => match hot.fault() {
            Some(f) => format!("Module stopped: {f}. Waiting for the next build."),
            None if hot.is_loaded() => "Module busy...".into(),
            None => "Module not loaded. Waiting for a build.".into(),
        },
        None => "Loader not initialised.".into(),
    };
    p.text(24, 48, &line, rgb(200, 160, 120));
}

fn wnd_proc(m: &WinMsg) -> isize {
    if m.msg == win::WM_NCDESTROY {
        lock(&WINDOWS).retain(|h| *h != m.hwnd);
        views::forget(m.hwnd);
        places::forget(m.hwnd);
    }
    let frame_vblank = if m.msg == WM_CP_FRAME {
        Some(views::frame_done(m.hwnd))
    } else {
        None
    };
    if let Some(hot) = HOT.get() {
        let sane = hot.fault().is_none();
        let mut out: isize = 0;
        let t0 = cp_sys::ui::qpc();
        let r = hot.call(|api| (api.wnd_proc)(m.hwnd.0, m.msg, m.wp, m.lp, &mut out));
        if let Some(vb) = frame_vblank {
            views::record(m.hwnd, t0 - vb, cp_sys::ui::qpc() - t0);
        }
        match r {
            Some(1) => return out,
            Some(FAULT) => check_fault(sane, "fenetre"),
            Some(BUSY) if m.msg == win::WM_PAINT => {
                // Le module est occupe (un menu, une boite modale) : rien ne
                // se peint par-dessus son image, qui ne redessine ensuite que
                // ce qui change chez lui. On valide la zone et il la repeint
                // entiere au prochain battement.
                let mut v = lock(&REPAINT);
                if !v.contains(&m.hwnd) {
                    v.push(m.hwnd);
                }
                return win::def_window_proc(m);
            }
            _ => {}
        }
    }
    match m.msg {
        win::WM_PAINT => {
            paint_placeholder(m.hwnd);
            0
        }
        win::WM_ERASEBKGND => 1,
        _ => win::def_window_proc(m),
    }
}

// ---------------------------------------------------------------------------
// Entree et sortie
// ---------------------------------------------------------------------------

fn module_source(plugins: &Path) -> PathBuf {
    let cfg = plugins.join("reaper_cp_studio.module");
    if let Ok(text) = fs::read_to_string(&cfg) {
        if let Some(line) = text.lines().map(str::trim).find(|l| !l.is_empty()) {
            return PathBuf::from(line);
        }
    }
    plugins.join("cp_module.dll")
}

fn on_load(instance: isize, r: Reaper) -> bool {
    let _ = REAPER.set(r);
    open_log(&r);
    install_panic_hook();
    log(
        LOG_INFO,
        &format!("chargeur {VERSION} demarre (ABI {})", cp_abi::ABI),
    );
    let Some(dll) = win::module_path(instance) else {
        log(LOG_ERROR, "chemin du chargeur introuvable");
        return false;
    };
    let plugins = dll.parent().map(Path::to_path_buf).unwrap_or_default();
    let src = module_source(&plugins);
    let shadow = std::env::temp_dir().join("cp_studio_hot");
    let cleaned = cp_hot::clean_shadow_dir(&shadow);
    log(
        LOG_INFO,
        &format!(
            "module surveille : {} ({cleaned} copies anciennes effacees)",
            src.display()
        ),
    );
    let srate = cp_sys::audio::device_srate(&r).unwrap_or(0.0);
    *lock(&AUDIO) = Some(AudioHost::new(Some(r), srate));
    log(
        LOG_INFO,
        &format!(
            "moteur audio pret ({} Hz annonces par le peripherique, crochet {})",
            srate,
            if audio(false, |a| a.stats().hook) {
                "pose"
            } else {
                "REFUSE"
            }
        ),
    );
    *lock(&SELFTEST) = selftest::requested();
    if lock(&SELFTEST).is_some() {
        log(LOG_INFO, "[selftest] demande par CP_STUDIO_SELFTEST");
    }
    let _ = HOT.set(Hot::new(src, shadow));
    let _ = HOST_API.set(host::install(Box::new(LoaderHost)));
    if let Err(e) = win::register_class(instance, wnd_proc) {
        log(LOG_ERROR, &e);
    }
    register_action(
        "CPSTUDIO_RELOAD",
        "CP Studio: Reload module now",
        Owner::Reload,
    );
    register_action("CPSTUDIO_STATUS", "CP Studio: Show status", Owner::Status);
    register_action(
        "CPSTUDIO_TEST_LOOP",
        "CP Studio: Play/stop the test loop",
        Owner::TestLoop,
    );
    register_action(
        "CPSTUDIO_TEST_FILE",
        "CP Studio: Play an audio file (engine test)",
        Owner::TestFile,
    );
    register_action(
        "CPSTUDIO_DARK",
        "CP Studio: Dark title bars and menus (on/off)",
        Owner::Dark,
    );
    if !r.register_command_hook(on_command) {
        log(LOG_ERROR, "hookcommand2 refuse");
    }
    if !r.register_timer(on_timer) {
        log(LOG_ERROR, "timer refuse");
    }
    views::init_keys(|| lock(&WINDOWS).clone(), ask_module_key);
    if !r.register_accelerator(views::on_key) {
        log(LOG_ERROR, "crochet clavier refuse");
    }
    if !r.register_global_keys(views::on_global_key) {
        log(
            LOG_ERROR,
            "raccourcis globaux : REAPER ne demande pas (7.23 au moins)",
        );
    }
    // La boite « Add FX to ... » de REAPER : vue quand elle se montre ou
    // change de titre (le crochet d'activation ne la voyait pas).
    if !cp_sys::rui::install_show_hook(add_fx_window) {
        log(LOG_ERROR, "crochet WinEvent refuse");
    }
    if !cp_sys::rui::install_mouse_hook(on_mouse) {
        log(LOG_ERROR, "crochet souris refuse");
    }
    if !r.register_toggle_state(toggle_state) {
        log(LOG_ERROR, "toggleaction refuse");
    }
    reload(true);
    true
}

fn on_unload() {
    // Le son d'abord : crochet retire, apercus arretes, sources liberees.
    if let Some(mut a) = lock(&AUDIO).take() {
        a.shutdown();
    }
    if let Some(r) = REAPER.get() {
        r.unregister_timer();
        r.unregister_command_hook();
        r.unregister_accelerator();
        r.unregister_global_keys();
        r.unregister_toggle_state();
    }
    cp_sys::rui::remove_mouse_hook();
    cp_sys::rui::remove_show_hook();
    dark::shutdown();
    views::stop_clock();
    // REAPER retrouve son arrangement et son transport avant que nos
    // fenetres ne meurent.
    places::release_all();
    if let Some(hot) = HOT.get() {
        hot.unload();
    }
    let ws = lock(&WINDOWS).clone();
    for h in ws {
        win::destroy_window(h);
    }
    log(LOG_INFO, "chargeur arrete");
}

cp_sys::export_reaper_plugin!(on_load, on_unload);
