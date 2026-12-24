//! Le transport de REAPER vu d'une extension : l'etat de lecture, la position,
//! le tempo, la signature, la vitesse, l'etat des actions, et la liste des
//! actions de REAPER (choisir une action).

use std::ffi::{CStr, c_char, c_void};
use std::ptr::null_mut;

use crate::reaper::Reaper;

type P = *mut c_void;

/// Les bits de `GetPlayState`.
pub mod play {
    pub const PLAYING: i32 = 1;
    pub const PAUSED: i32 = 2;
    pub const RECORDING: i32 = 4;
}

/// Les modes de `format_timestr_pos`.
pub mod fmt {
    pub const TIME: i32 = 0;
    pub const BEATS: i32 = 2;
}

impl Reaper {
    fn call0<T: Default>(&self, name: &CStr) -> T {
        type F<T> = unsafe extern "C" fn() -> T;
        // SAFETY: les appelants nomment une fonction sans argument qui rend T.
        match unsafe { self.api::<F<T>>(name) } {
            // SAFETY: appel sans argument, fil principal.
            Some(f) => unsafe { f() },
            None => T::default(),
        }
    }

    /// Les bits de [`play`] (0 = arrete).
    pub fn play_state(&self) -> i32 {
        self.call0::<i32>(c"GetPlayState")
    }

    /// Ce qu'on ENTEND (la latence de sortie deduite), comme le transport de
    /// REAPER.
    pub fn play_position(&self) -> f64 {
        self.call0::<f64>(c"GetPlayPosition")
    }

    /// Le bloc que REAPER calcule (sans la latence de sortie).
    pub fn play_position2(&self) -> f64 {
        self.call0::<f64>(c"GetPlayPosition2")
    }

    /// Le zoom de l'arrangement : pixels par seconde.
    pub fn hzoom(&self) -> f64 {
        self.call0::<f64>(c"GetHZoomLevel")
    }

    /// Ce que l'arrangement montre : (debut, fin) en secondes.
    pub fn arrange_view(&self) -> Option<(f64, f64)> {
        type F = unsafe extern "C" fn(*mut c_void, bool, i32, i32, *mut f64, *mut f64);
        // SAFETY: void GetSet_ArrangeView2(ReaProject*, bool isSet, int
        // screen_x_start, int screen_x_end, double* start, double* end) ;
        // projet nul = courant ; 0, 0 = toute la largeur.
        let f = unsafe { self.api::<F>(c"GetSet_ArrangeView2") }?;
        let (mut a, mut b) = (0.0f64, 0.0f64);
        // SAFETY: voir ci-dessus ; `a` et `b` vivent pendant l'appel.
        unsafe { f(std::ptr::null_mut(), false, 0, 0, &mut a, &mut b) };
        (b > a).then_some((a, b))
    }

    /// Montre `start..end` (s) dans l'arrangement : son zoom et son
    /// defilement a la fois.
    pub fn set_arrange_view(&self, start: f64, end: f64) {
        type F = unsafe extern "C" fn(*mut c_void, bool, i32, i32, *mut f64, *mut f64);
        // SAFETY: voir `arrange_view` ; isSet = vrai.
        let Some(f) = (unsafe { self.api::<F>(c"GetSet_ArrangeView2") }) else {
            return;
        };
        let (mut a, mut b) = (start, end);
        if b > a {
            // SAFETY: voir ci-dessus.
            unsafe { f(std::ptr::null_mut(), true, 0, 0, &mut a, &mut b) };
        }
    }

    /// La division de la grille du projet, en rondes (0.25 : la noire),
    /// telle que la regle la fenetre « Grid » de REAPER.
    pub fn project_grid(&self) -> Option<f64> {
        type F = unsafe extern "C" fn(*mut c_void, bool, *mut f64, *mut i32, *mut f64) -> i32;
        // SAFETY: int GetSetProjectGrid(ReaProject*, bool set, double*
        // division, int* swingmode, double* swingamt) ; projet nul = courant,
        // lecture seule (set = false), pointeurs optionnels nuls.
        let f = unsafe { self.api::<F>(c"GetSetProjectGrid") }?;
        let mut div = 0.0f64;
        // SAFETY: voir ci-dessus ; `div` vit pendant l'appel.
        unsafe {
            f(
                std::ptr::null_mut(),
                false,
                &mut div,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        (div > 0.0).then_some(div)
    }

    /// Pose la division de la grille du projet (en rondes), son swing
    /// laisse tel quel.
    pub fn set_project_grid(&self, div: f64) {
        type F = unsafe extern "C" fn(*mut c_void, bool, *mut f64, *mut i32, *mut f64) -> i32;
        // SAFETY: voir `project_grid` ; set = vrai, swing nul = inchange.
        let Some(f) = (unsafe { self.api::<F>(c"GetSetProjectGrid") }) else {
            return;
        };
        if div > 0.0 {
            let mut d = div;
            // SAFETY: `d` vit pendant l'appel.
            unsafe {
                f(
                    std::ptr::null_mut(),
                    true,
                    &mut d,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                )
            };
        }
    }

    /// Le compteur de changements du projet : il bouge a chaque
    /// modification (et a chaque annulation). Tant qu'il ne bouge pas, rien
    /// n'est a relire.
    pub fn state_count(&self) -> i32 {
        type F = unsafe extern "C" fn(*mut c_void) -> i32;
        // SAFETY: int GetProjectStateChangeCount(ReaProject*), nul = courant.
        match unsafe { self.api::<F>(c"GetProjectStateChangeCount") } {
            // SAFETY: fil principal.
            Some(f) => unsafe { f(std::ptr::null_mut()) },
            None => -1,
        }
    }

    pub fn cursor_position(&self) -> f64 {
        self.call0::<f64>(c"GetCursorPosition")
    }

    /// Une position mise en forme par REAPER (`fmt::BEATS` : « 12.3.45 »).
    pub fn format_time(&self, pos: f64, mode: i32) -> String {
        type F = unsafe extern "C" fn(f64, *mut c_char, i32, i32);
        // SAFETY: void format_timestr_pos(double, char*, int, int).
        let Some(f) = (unsafe { self.api::<F>(c"format_timestr_pos") }) else {
            return String::new();
        };
        let mut buf = [0u8; 64];
        // SAFETY: tampon de 64 octets annonce comme tel.
        unsafe { f(pos, buf.as_mut_ptr() as *mut c_char, 64, mode) };
        let end = buf.iter().position(|&b| b == 0).unwrap_or(0);
        String::from_utf8_lossy(&buf[..end]).into_owned()
    }

    /// (numerateur, denominateur, tempo) en `pos`.
    pub fn time_sig_at(&self, pos: f64) -> (i32, i32, f64) {
        type F = unsafe extern "C" fn(P, f64, *mut i32, *mut i32, *mut f64);
        // SAFETY: void TimeMap_GetTimeSigAtTime(ReaProject*, double, int*,
        // int*, double*).
        let Some(f) = (unsafe { self.api::<F>(c"TimeMap_GetTimeSigAtTime") }) else {
            return (4, 4, self.master_tempo());
        };
        let (mut n, mut d, mut t) = (4, 4, 120.0);
        // SAFETY: trois sorties a nous ; projet nul = le projet courant.
        unsafe { f(null_mut(), pos, &mut n, &mut d, &mut t) };
        (n, d, t)
    }

    /// Le tempo du projet (`undo` : un point d'annulation, a la fin d'un
    /// geste seulement).
    pub fn set_bpm(&self, bpm: f64, undo: bool) {
        type F = unsafe extern "C" fn(P, f64, bool);
        // SAFETY: void SetCurrentBPM(ReaProject*, double, bool wantUndo).
        if let Some(f) = unsafe { self.api::<F>(c"SetCurrentBPM") } {
            // SAFETY: projet nul = courant.
            unsafe { f(null_mut(), bpm.clamp(1.0, 960.0), undo) };
        }
    }

    pub fn play_rate(&self) -> f64 {
        type F = unsafe extern "C" fn(P) -> f64;
        // SAFETY: double Master_GetPlayRate(ReaProject*).
        match unsafe { self.api::<F>(c"Master_GetPlayRate") } {
            // SAFETY: projet nul = courant.
            Some(f) => unsafe { f(null_mut()) },
            None => 1.0,
        }
    }

    pub fn set_play_rate(&self, r: f64) {
        type F = unsafe extern "C" fn(f64);
        // SAFETY: void CSurf_OnPlayRateChange(double playrate).
        if let Some(f) = unsafe { self.api::<F>(c"CSurf_OnPlayRateChange") } {
            // SAFETY: fil principal.
            unsafe { f(r.clamp(0.25, 4.0)) };
        }
    }

    /// L'etat d'une action a bascule de la section principale : 1, 0, ou -1.
    pub fn toggle_state(&self, cmd: i32) -> i32 {
        type F = unsafe extern "C" fn(i32) -> i32;
        // SAFETY: int GetToggleCommandState(int command_id).
        match unsafe { self.api::<F>(c"GetToggleCommandState") } {
            // SAFETY: fil principal.
            Some(f) => unsafe { f(cmd) },
            None => -1,
        }
    }

    /// La boucle de lecture (« repeat ») est-elle allumee ?
    pub fn repeat(&self) -> bool {
        type F = unsafe extern "C" fn(i32) -> i32;
        // SAFETY: int GetSetRepeat(int val) ; -1 = lire.
        match unsafe { self.api::<F>(c"GetSetRepeat") } {
            // SAFETY: fil principal.
            Some(f) => (unsafe { f(-1) }) > 0,
            None => false,
        }
    }

    /// Les bornes de la boucle de lecture (secondes) ; rien si elle est vide.
    pub fn loop_range(&self) -> Option<(f64, f64)> {
        type F = unsafe extern "C" fn(P, bool, bool, *mut f64, *mut f64, bool);
        // SAFETY: void GetSet_LoopTimeRange2(ReaProject* proj, bool isSet,
        // bool isLoop, double* startOut, double* endOut, bool allowautoseek).
        let f = unsafe { self.api::<F>(c"GetSet_LoopTimeRange2") }?;
        let (mut a, mut b) = (0.0, 0.0);
        // SAFETY: projet courant, lecture seule, deux doubles a nous.
        unsafe { f(null_mut(), false, true, &mut a, &mut b, false) };
        (b > a).then_some((a, b))
    }

    /// Le nom d'une action de la section principale.
    pub fn command_text(&self, cmd: i32) -> String {
        type F = unsafe extern "C" fn(i32, P) -> *const c_char;
        // SAFETY: const char* kbd_getTextFromCmd(int, KbdSectionInfo*).
        let Some(f) = (unsafe { self.api::<F>(c"kbd_getTextFromCmd") }) else {
            return String::new();
        };
        // SAFETY: section nulle = principale ; chaine tenue par REAPER.
        let p = unsafe { f(cmd, null_mut()) };
        if p.is_null() {
            return String::new();
        }
        // SAFETY: chaine terminee par zero.
        unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
    }

    /// Les raccourcis PAR DEFAUT d'une section d'actions de REAPER (32060 :
    /// l'editeur MIDI) : (touche, action, drapeaux), tels que REAPER les
    /// tient dans sa `KbdSectionInfo`.
    pub fn section_default_keys(&self, section: i32) -> Vec<(u32, u32, u32)> {
        /// `KbdKeyBindingInfo` (reaper_plugin.h).
        #[repr(C)]
        struct Binding {
            key: i32,
            cmd: i32,
            flags: i32,
        }
        /// Le debut de `KbdSectionInfo` (reaper_plugin.h), jusqu'aux defauts.
        #[repr(C)]
        struct Head {
            unique_id: i32,
            name: *const c_char,
            action_list: P,
            action_list_cnt: i32,
            def_keys: *const Binding,
            def_keys_cnt: i32,
        }
        type F = unsafe extern "C" fn(i32) -> P;
        // SAFETY: KbdSectionInfo* SectionFromUniqueID(int uniqueID).
        let Some(f) = (unsafe { self.api::<F>(c"SectionFromUniqueID") }) else {
            return Vec::new();
        };
        // SAFETY: fil principal ; la section est tenue par REAPER.
        let p = unsafe { f(section) } as *const Head;
        if p.is_null() {
            return Vec::new();
        }
        // SAFETY: `p` pointe sur une KbdSectionInfo, dont `Head` reprend le
        // debut champ pour champ (repr(C), memes alignements).
        let h = unsafe { &*p };
        if h.unique_id != section || h.def_keys.is_null() || !(0..100_000).contains(&h.def_keys_cnt)
        {
            return Vec::new();
        }
        // SAFETY: REAPER annonce `def_keys_cnt` liaisons a `def_keys`.
        let keys = unsafe { std::slice::from_raw_parts(h.def_keys, h.def_keys_cnt as usize) };
        keys.iter()
            .map(|b| (b.key as u32, b.cmd as u32, b.flags as u32))
            .collect()
    }

    /// Le nom d'une action d'une section (32060 : l'editeur MIDI).
    pub fn section_command_text(&self, section: i32, cmd: i32) -> String {
        type S = unsafe extern "C" fn(i32) -> P;
        type F = unsafe extern "C" fn(i32, P) -> *const c_char;
        // SAFETY: SectionFromUniqueID ; kbd_getTextFromCmd(int, KbdSectionInfo*).
        let (Some(s), Some(f)) = (unsafe { self.api::<S>(c"SectionFromUniqueID") }, unsafe {
            self.api::<F>(c"kbd_getTextFromCmd")
        }) else {
            return String::new();
        };
        // SAFETY: fil principal ; chaine tenue par REAPER.
        let p = unsafe { f(cmd, s(section)) };
        if p.is_null() {
            return String::new();
        }
        // SAFETY: chaine terminee par zero.
        unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
    }

    /// Le nom stable d'une action (« _RS... », « _SWS_... ») ; `None` pour une
    /// action native (son numero est stable).
    pub fn command_name(&self, cmd: i32) -> Option<String> {
        type F = unsafe extern "C" fn(i32) -> *const c_char;
        // SAFETY: const char* ReverseNamedCommandLookup(int).
        let f = unsafe { self.api::<F>(c"ReverseNamedCommandLookup") }?;
        // SAFETY: fil principal ; chaine tenue par REAPER.
        let p = unsafe { f(cmd) };
        if p.is_null() {
            return None;
        }
        // SAFETY: chaine terminee par zero.
        let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
        (!s.is_empty()).then(|| format!("_{s}"))
    }

    /// La liste des actions de REAPER, pour en choisir une : `PromptForAction`.
    /// `mode` 1 ouvre la session, 0 la lit (l'action choisie, 0 si rien encore,
    /// -1 si la liste est fermee), -1 la termine.
    pub fn prompt_for_action(&self, mode: i32) -> i32 {
        type F = unsafe extern "C" fn(i32, i32, i32) -> i32;
        // SAFETY: int PromptForAction(int session_mode, int init_id,
        // int section_id).
        match unsafe { self.api::<F>(c"PromptForAction") } {
            // SAFETY: fil principal ; section 0 = principale.
            Some(f) => unsafe { f(mode, 0, 0) },
            None => -1,
        }
    }
}
