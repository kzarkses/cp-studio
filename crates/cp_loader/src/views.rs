//! Les vues : la cadence de l'ecran, et le clavier des fenetres ancrees.
//!
//! LA CADENCE. Un fil attend chaque retour de balayage de l'ecran (par le
//! pilote : `D3DKMTWaitForVerticalBlankEvent`, jamais `DwmFlush`, qui attend
//! sans fin quand rien ne change a l'ecran) et
//! depose un WM_CP_FRAME a chaque vue qui en veut. Une vue qui n'a pas fini
//! l'image precedente n'en recoit pas de nouvelle : la file ne s'emballe
//! jamais, et l'image sautee est COMPTEE (`missed`). Le dessin se fait donc
//! juste apres une composition, et l'image part a la suivante : une image de
//! latence au plus.
//!
//! LE CLAVIER (les « portes » de l'ancienne suite, ici en un seul endroit) :
//! - chaque touche passe d'abord par le crochet « accelerator » de REAPER ;
//!   si elle vise une de nos vues (ou un de ses enfants), le module decide :
//!   la manger, la laisser a REAPER (ses raccourcis), ou la recevoir
//!   normalement (texte) ;
//! - REAPER reprend le focus juste apres un clic dans une vue ancree : une
//!   touche qui vise alors REAPER nous revient quand meme si le DERNIER CLIC
//!   etait chez nous (crochet souris du fil principal) et que le focus n'est pas
//!   dans un champ de texte ;
//! - une touche que l'utilisateur a declaree GLOBALE dans REAPER (Ctrl+Z dans
//!   sa configuration) partait avant ce crochet, sans nous : REAPER demande d'abord
//!   (`hwnd_info`) si la fenetre la veut. La vue y repond en la prenant ; ce
//!   qu'elle ne prend pas reste global.

use std::sync::{Condvar, Mutex, OnceLock};
use std::thread::JoinHandle;

use cp_abi::{FrameInfo, KEY_GLOBAL, KEY_REDIRECTED, KeyEvent, WM_CP_ACCEL, WM_CP_FRAME};
use cp_sys::rui::{Msg, accel};
use cp_sys::ui;
use cp_sys::win::{self, Hwnd};

use crate::lock;

// ---------------------------------------------------------------------------
// La cadence
// ---------------------------------------------------------------------------

#[derive(Default)]
struct Clock {
    want: Vec<Hwnd>,
    /// LA PART DU FIL PRINCIPAL. Une vue qui a mis D a dessiner n'a pas
    /// d'image avant D de repos : nos images ne prennent jamais plus de la
    /// moitie du fil principal de REAPER. Sans ce garde, une grande vue ancree
    /// dont l'image coutait plus d'une periode recevait ses images sans fin ;
    /// Windows ne donne ses minuteries que quand la file est vide, et REAPER
    /// ne battait plus (gele, 32 s mesurees).
    ready_at: Vec<(Hwnd, i64)>,
    /// Images retenues par ce garde.
    pub throttled: u64,
    /// Les vues qui n'ont pas fini leur image, et l'instant de la
    /// composition qui l'a declenchee.
    pending: Vec<(Hwnd, i64)>,
    info: FrameInfo,
    stop: bool,
}

static CLOCK: Mutex<Clock> = Mutex::new(Clock {
    want: Vec::new(),
    ready_at: Vec::new(),
    throttled: 0,
    pending: Vec::new(),
    info: FrameInfo {
        count: 0,
        vblank_qpc: 0,
        period_qpc: 0,
        qpc_freq: 0,
        missed: 0,
    },
    stop: false,
});
static WAKE: Condvar = Condvar::new();

/// Ce que coute chaque image, mesure par le chargeur : le RETARD (de la
/// composition de l'ecran au traitement du message par la fenetre : le fil
/// principal etait-il occupe ?) et le DESSIN (le temps passe dans le module).
#[derive(Clone, Copy, Debug, Default)]
pub struct FrameCost {
    pub frames: u64,
    pub max_late_ms: f64,
    pub max_draw_ms: f64,
    pub sum_draw_ms: f64,
    pub late_over_period: u64,
}

static COST: Mutex<FrameCost> = Mutex::new(FrameCost {
    frames: 0,
    max_late_ms: 0.0,
    max_draw_ms: 0.0,
    sum_draw_ms: 0.0,
    late_over_period: 0,
});

pub fn cost() -> FrameCost {
    *lock(&COST)
}

pub fn reset_cost() {
    *lock(&COST) = FrameCost::default();
}

/// Une image traitee : `late` de la composition au debut du traitement,
/// `draw` le temps du module (en compteur).
pub fn record(h: Hwnd, late_qpc: i64, draw_qpc: i64) {
    let (freq, period) = {
        let mut c = lock(&CLOCK);
        // Le repos du fil principal : au moins le temps du dessin.
        let now = ui::qpc();
        c.ready_at.retain(|p| p.0 != h);
        c.ready_at.push((h, now + draw_qpc));
        (c.info.qpc_freq.max(1), c.info.period_qpc)
    };
    let ms = |q: i64| q as f64 * 1000.0 / freq as f64;
    let mut k = lock(&COST);
    k.frames += 1;
    k.max_late_ms = k.max_late_ms.max(ms(late_qpc));
    k.max_draw_ms = k.max_draw_ms.max(ms(draw_qpc));
    k.sum_draw_ms += ms(draw_qpc);
    if period > 0 && late_qpc + draw_qpc > period {
        k.late_over_period += 1;
    }
}
static THREAD: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);

fn clock_thread() {
    let freq = ui::qpc_freq();
    let mut last = 0i64;
    // Le vrai retour de balayage (pas DwmFlush : sur un ecran ou rien ne
    // change, DWM ne compose rien et DwmFlush attendait sans fin ; la fenetre
    // attendait l'horloge pour se redessiner, et rien ne bougeait plus).
    let mut vb = ui::VBlank::open();
    loop {
        {
            let mut c = lock(&CLOCK);
            while !c.stop && c.want.is_empty() {
                c = WAKE.wait(c).unwrap_or_else(|e| e.into_inner());
            }
            if c.stop {
                return;
            }
        }
        let t_before = ui::qpc();
        let waited = match &vb {
            Some(v) => v.wait(),
            None => false,
        };
        if !waited {
            // Le pilote refuse (mode d'ecran change) : on rouvre, et en
            // attendant une minuterie tient la cadence. L'horloge ne s'arrete
            // JAMAIS.
            vb = ui::VBlank::open();
            std::thread::sleep(std::time::Duration::from_millis(8));
        }
        let mut now = ui::qpc();
        // Une attente qui rend tout de suite ne fait jamais cadencer a plus
        // de 250 Hz.
        if (now - t_before) * 1000 < freq * 2 && last != 0 && (now - last) * 1000 < freq * 4 {
            std::thread::sleep(std::time::Duration::from_millis(2));
            now = ui::qpc();
        }
        let mut c = lock(&CLOCK);
        if c.stop {
            return;
        }
        if last != 0 {
            let d = now - last;
            let p = c.info.period_qpc;
            // Une moyenne glissante, qui ignore les trous (une image sautee
            // par DWM lui-meme).
            if p == 0 {
                c.info.period_qpc = d;
            } else if d < p * 3 / 2 {
                c.info.period_qpc = (p * 15 + d) / 16;
            }
        }
        last = now;
        c.info.count += 1;
        c.info.vblank_qpc = now;
        c.info.qpc_freq = freq;
        let count = c.info.count;
        let want = c.want.clone();
        for h in want {
            if c.pending.iter().any(|p| p.0 == h) {
                c.info.missed += 1;
                continue;
            }
            if c.ready_at.iter().any(|&(w, t)| w == h && now < t) {
                c.throttled += 1;
                continue;
            }
            if win::post_message(h, WM_CP_FRAME, count as usize, 0) {
                c.pending.push((h, now));
            }
        }
    }
}

pub fn frames(h: Hwnd, on: bool) {
    {
        let mut c = lock(&CLOCK);
        c.want.retain(|&x| x != h);
        c.pending.retain(|p| p.0 != h);
        if on {
            c.want.push(h);
        }
        c.stop = false;
    }
    let mut t = lock(&THREAD);
    if on && t.is_none() {
        *t = std::thread::Builder::new()
            .name("cp_frame_clock".into())
            .spawn(clock_thread)
            .ok();
    }
    WAKE.notify_all();
}

/// L'image a ete traitee : la vue peut en recevoir une autre. Rend l'instant
/// de la composition qui l'a declenchee.
pub fn frame_done(h: Hwnd) -> i64 {
    let mut c = lock(&CLOCK);
    let posted = c
        .pending
        .iter()
        .find(|p| p.0 == h)
        .map_or(c.info.vblank_qpc, |p| p.1);
    c.pending.retain(|p| p.0 != h);
    posted
}

pub fn frame_info() -> FrameInfo {
    lock(&CLOCK).info
}

/// Images retenues par le garde de la part du fil principal.
pub fn throttled() -> u64 {
    lock(&CLOCK).throttled
}

pub fn forget(h: Hwnd) {
    let mut c = lock(&CLOCK);
    c.ready_at.retain(|p| p.0 != h);
    c.want.retain(|&x| x != h);
    c.pending.retain(|p| p.0 != h);
}

pub fn stop_clock() {
    lock(&CLOCK).stop = true;
    WAKE.notify_all();
    if let Some(t) = lock(&THREAD).take() {
        let _ = t.join();
    }
}

// ---------------------------------------------------------------------------
// Le clavier
// ---------------------------------------------------------------------------

/// La vue du dernier clic (0 = le dernier clic etait ailleurs).
static CLAIM: Mutex<isize> = Mutex::new(0);
/// Les vues qui ne prennent jamais le clavier (le transport) : un clic n'y
/// revendique rien, et REAPER garde ses raccourcis (Espace apres un clic sur
/// Loop).
static KEYLESS: Mutex<Vec<isize>> = Mutex::new(Vec::new());

pub fn set_keyless(h: Hwnd, on: bool) {
    let mut k = lock(&KEYLESS);
    k.retain(|&x| x != h.0);
    if on {
        k.push(h.0);
    }
}

fn is_keyless(h: Hwnd) -> bool {
    lock(&KEYLESS).contains(&h.0)
}
/// Les vues, pour savoir a qui appartient une fenetre.
static VIEWS: OnceLock<fn() -> Vec<Hwnd>> = OnceLock::new();
/// Appel du module : (vue, touche) -> code du crochet.
static ASK: OnceLock<fn(Hwnd, &KeyEvent) -> i32> = OnceLock::new();

pub fn init_keys(views: fn() -> Vec<Hwnd>, ask: fn(Hwnd, &KeyEvent) -> i32) {
    let _ = VIEWS.set(views);
    let _ = ASK.set(ask);
}

/// La vue qui contient `h` (elle-meme ou un de ses enfants).
fn owner_view(h: Hwnd) -> Option<Hwnd> {
    if h.0 == 0 {
        return None;
    }
    let views = VIEWS.get()?();
    views.into_iter().find(|&v| v == h || ui::is_child(v, h))
}

/// Pose la revendication du clavier (l'auto-test, qui ne clique pas).
pub fn set_claim(h: Hwnd) {
    *lock(&CLAIM) = h.0;
}

/// Crochet souris : le dernier clic decide a qui va le clavier.
pub fn on_mouse(h: Hwnd, msg: u32) {
    const DOWNS: [u32; 6] = [0x201, 0x204, 0x207, 0xA1, 0xA4, 0xA7];
    if DOWNS.contains(&msg) {
        *lock(&CLAIM) = owner_view(h).filter(|&v| !is_keyless(v)).map_or(0, |v| v.0);
    }
}

fn is_text_field(h: Hwnd) -> bool {
    let c = ui::class_name(h).to_ascii_lowercase();
    c == "edit" || c.starts_with("richedit") || c == "combobox"
}

/// La vue a qui va une touche adressee a `h`, et si elle nous revient d'une
/// autre fenetre (le dernier clic etait chez nous).
fn key_target(h: Hwnd) -> Option<(Hwnd, bool)> {
    if let Some(v) = owner_view(h).filter(|&v| !is_keyless(v)) {
        return Some((v, false));
    }
    let claim = Hwnd(*lock(&CLAIM));
    let ok = claim.0 != 0 && win::is_window(claim) && ui::is_shown(claim) && !is_text_field(h);
    ok.then_some((claim, true))
}

/// UNE TOUCHE GLOBALE, demandee a la vue avant que REAPER ne la prenne. Elle
/// la traite tout de suite (pas de question a part, que chaque vue pourrait
/// oublier) ; la reponse attend que la meme touche repasse par le crochet
/// « accelerator », qui ne la redemande pas.
#[derive(Default)]
struct Early {
    /// La touche deja traitee, et la reponse de la vue.
    done: Option<(KeyId, i32)>,
    /// Son code tant qu'elle est enfoncee : ses caracteres et son
    /// relachement suivent le meme chemin.
    held: Option<usize>,
}

/// Ce qui distingue un message d'un autre.
type KeyId = (isize, u32, usize, isize, u32);

fn key_id(m: &Msg) -> KeyId {
    (m.hwnd, m.message, m.wp, m.lp, m.time)
}

impl Early {
    /// La question de REAPER : vrai, la touche nous reste. `ask` rend le code
    /// de la vue (0 : elle n'en fait rien, le raccourci global part).
    fn wants(&mut self, m: &Msg, ask: impl FnOnce() -> i32) -> bool {
        const DOWNS: [u32; 2] = [0x100, 0x104];
        const UPS: [u32; 2] = [0x101, 0x105];
        if DOWNS.contains(&m.message) {
            // La meme question deux fois : une seule fois traitee.
            let code = match self.done {
                Some((id, c)) if id == key_id(m) => c,
                _ => ask(),
            };
            self.done = (code != accel::NOT_OURS).then_some((key_id(m), code));
            self.held = (code != accel::NOT_OURS).then_some(m.wp);
            return self.held.is_some();
        }
        let ours = self.held.is_some();
        if UPS.contains(&m.message) && self.held == Some(m.wp) {
            self.held = None;
        }
        ours
    }

    /// Le crochet « accelerator » : la reponse deja donnee, une fois.
    fn take(&mut self, m: &Msg) -> Option<i32> {
        self.done
            .take_if(|(id, _)| *id == key_id(m))
            .map(|(_, c)| c)
    }
}

static EARLY: Mutex<Early> = Mutex::new(Early {
    done: None,
    held: None,
});
/// Les touches globales deja signalees au journal.
static TOLD: Mutex<Vec<usize>> = Mutex::new(Vec::new());

fn key_event_of(m: &Msg, flags: u32) -> KeyEvent {
    KeyEvent {
        message: m.message,
        wp: m.wp,
        lp: m.lp,
        redirected: flags,
    }
}

/// REAPER va prendre une touche globale : vrai si une de nos vues la prend.
pub fn on_global_key(m: &Msg) -> bool {
    if !KEYS.contains(&m.message) {
        return false;
    }
    let (Some((target, redirected)), Some(ask)) = (key_target(Hwnd(m.hwnd)), ASK.get()) else {
        return false;
    };
    let flags = KEY_GLOBAL | if redirected { KEY_REDIRECTED } else { 0 };
    // Jamais de verrou pendant l'appel au module : il rappelle l'hote.
    let mut e = std::mem::take(&mut *lock(&EARLY));
    let ours = e.wants(m, || ask(target, &key_event_of(m, flags)));
    *lock(&EARLY) = e;
    if ours && !lock(&TOLD).contains(&m.wp) {
        lock(&TOLD).push(m.wp);
        crate::log(
            cp_abi::LOG_INFO,
            &format!(
                "clavier : une touche globale de REAPER (code {}) prise par une de nos vues",
                m.wp
            ),
        );
    }
    ours
}

const KEYS: [u32; 6] = [0x100, 0x101, 0x102, 0x104, 0x105, 0x106];

/// Le crochet « accelerator ».
pub fn on_key(m: &mut Msg) -> i32 {
    if !KEYS.contains(&m.message) {
        return accel::NOT_OURS;
    }
    let early = lock(&EARLY).take(m);
    let Some((target, redirected)) = key_target(Hwnd(m.hwnd)) else {
        // Traitee pendant la question : son geste a pu fermer sa vue.
        return early.map_or(accel::NOT_OURS, |_| accel::EAT);
    };
    let Some(ask) = ASK.get() else {
        return accel::NOT_OURS;
    };
    let r = early.unwrap_or_else(|| {
        let flags = if redirected { KEY_REDIRECTED } else { 0 };
        ask(target, &key_event_of(m, flags))
    });
    if r == accel::PASS_TO_WINDOW && redirected {
        // Readressee : Windows la traduira (WM_CHAR) et la livrera a la vue.
        m.hwnd = target.0;
    }
    if r == accel::PASS_TO_WINDOW && crate::places::is_placed(target) {
        // Une vue posee a la place de l'arrangement est une fille directe de
        // la fenetre principale, la ou REAPER range ses propres panneaux : il
        // ne lui rend pas ses touches (mesure dans l'ancienne suite). On la
        // livre nous-memes (WM_CHAR compris), puis on la mange pour REAPER.
        let mut copy = *m;
        copy.hwnd = target.0;
        cp_sys::rui::deliver(&copy);
        return accel::EAT;
    }
    r
}

/// Le message que le module recoit pour une touche du crochet.
pub const ACCEL_MSG: u32 = WM_CP_ACCEL;

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(message: u32, wp: usize, time: u32) -> Msg {
        Msg {
            hwnd: 7,
            message,
            wp,
            lp: 1,
            time,
            pt_x: 0,
            pt_y: 0,
            private: 0,
        }
    }

    /// Ce que REAPER fait d'une touche, d'apres le SDK (la question 1 de
    /// `hwnd_info`) : un raccourci global part SANS les crochets, sauf si la
    /// fenetre le refuse ; le reste passe par le crochet « accelerator ». Rend (le
    /// raccourci global est parti, ce que le crochet a rendu).
    fn reaper(
        e: &mut Early,
        m: &Msg,
        global: bool,
        view: &mut dyn FnMut() -> i32,
    ) -> (bool, Option<i32>) {
        if global && !e.wants(m, &mut *view) {
            return (true, None);
        }
        let r = e.take(m).unwrap_or_else(&mut *view);
        (false, Some(r))
    }

    #[test]
    fn une_touche_globale_que_la_vue_prend_ne_part_pas_dans_reaper() {
        let mut e = Early::default();
        let mut n = 0;
        // Ctrl+Z global : la vue le prend, une seule fois.
        let z = msg(0x100, 0x5A, 10);
        assert_eq!(
            reaper(&mut e, &z, true, &mut || {
                n += 1;
                accel::EAT
            }),
            (false, Some(accel::EAT))
        );
        assert_eq!(n, 1);
        // Son relachement ne part pas non plus en global.
        assert!(e.wants(&msg(0x101, 0x5A, 11), || unreachable!()));
        assert!(!e.wants(&msg(0x101, 0x5A, 12), || unreachable!()));
        // La repetition, dans le meme instant : un autre geste.
        for _ in 0..3 {
            reaper(&mut e, &z, true, &mut || {
                n += 1;
                accel::EAT
            });
        }
        assert_eq!(n, 4);
    }

    #[test]
    fn une_touche_globale_dont_la_vue_ne_fait_rien_reste_a_reaper() {
        let mut e = Early::default();
        let m = msg(0x100, 0x77, 10);
        assert_eq!(
            reaper(&mut e, &m, true, &mut || accel::NOT_OURS),
            (true, None)
        );
        // Une touche ordinaire ensuite : le chemin de toujours.
        let q = msg(0x100, 0x51, 11);
        assert_eq!(
            reaper(&mut e, &q, false, &mut || accel::EAT),
            (false, Some(accel::EAT))
        );
    }

    #[test]
    fn un_caractere_tape_dans_un_champ_va_au_champ() {
        // « z » est global chez lui : dans une recherche, il s'ecrit.
        let mut e = Early::default();
        let m = msg(0x100, 0x5A, 10);
        assert_eq!(
            reaper(&mut e, &m, true, &mut || accel::PASS_TO_WINDOW),
            (false, Some(accel::PASS_TO_WINDOW))
        );
        assert!(e.wants(&msg(0x102, 0x7A, 10), || unreachable!()));
    }

    #[test]
    fn la_question_posee_deux_fois_ne_traite_qu_une_fois() {
        let mut e = Early::default();
        let m = msg(0x100, 0x5A, 10);
        let mut n = 0;
        for _ in 0..2 {
            assert!(e.wants(&m, || {
                n += 1;
                accel::EAT
            }));
        }
        assert_eq!((n, e.take(&m)), (1, Some(accel::EAT)));
    }
}
