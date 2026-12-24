//! LA PRISE DE SCOPE dans une chaine d'effets : un JSFX pose tout au bout
//! d'une piste le temps qu'on la regarde, et qui n'existe pour personne
//! d'autre.
//!
//! Elle est ignoree ICI, a la source : tous les comptes d'effets de cp_sys
//! passent par `chain_len` (la chaine sans la prise du bout), tous les ajouts
//! « a la fin » par `chain_slot` (juste avant elle). La WorkStation, ses
//! presets et ses rouleaux, le Sampler, les tranches de la Session ne la
//! voient donc pas, et aucun numero d'effet ne change quand elle vient ou
//! s'en va.
//!
//! Un ajout ou un retrait par l'API ne cree pas de pas d'annulation : rien
//! ici n'en ouvre, et rien n'ecrit un parametre.

use std::ffi::{CStr, CString, c_char, c_void};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::fxc::Tk;
use crate::reaper::Reaper;

type P = *mut c_void;

/// Le nom que REAPER lui donne (sa ligne `desc:`) et celui de l'ajout.
pub const TAP: &str = "CP Scope Tap";
pub const TAP_ADD: &str = "JS:CP_Studio/cp_scope_tap.jsfx";

/// Une prise existe peut-etre : sinon, aucun nom ne se lit.
static WATCH: AtomicBool = AtomicBool::new(false);

/// Dit si une prise peut etre posee quelque part (le module le sait).
pub fn chain_watch(on: bool) {
    WATCH.store(on, Ordering::Relaxed);
}

/// La paire de sorties d'un `I_DSTCHAN` : les neuf bits bas sont la sortie,
/// 1024 dit mono, 512 ReaRoute (pas une sortie de la carte).
fn out_pair(v: i32) -> (i32, i32) {
    if v < 0 || v & 512 != 0 {
        return (0, 1);
    }
    let ch = v & 511;
    (ch, if v & 1024 != 0 { -1 } else { ch + 1 })
}

impl Reaper {
    fn chain_raw(&self, tr: P) -> i32 {
        type F = unsafe extern "C" fn(P) -> i32;
        // SAFETY: int TrackFX_GetCount(MediaTrack*).
        match unsafe { self.api::<F>(c"TrackFX_GetCount") } {
            // SAFETY: la piste vient d'etre verifiee par l'appelant.
            Some(f) => unsafe { f(tr) }.max(0),
            None => 0,
        }
    }

    fn chain_is_tap(&self, tr: P, fx: i32) -> bool {
        type F = unsafe extern "C" fn(P, i32, *mut c_char, i32) -> bool;
        // SAFETY: bool TrackFX_GetFXName(MediaTrack*, int, char*, int).
        let Some(f) = (unsafe { self.api::<F>(c"TrackFX_GetFXName") }) else {
            return false;
        };
        let mut buf = [0 as c_char; 256];
        // SAFETY: piste vivante ; REAPER verifie l'indice ; 256 octets.
        if !unsafe { f(tr, fx, buf.as_mut_ptr(), 256) } {
            return false;
        }
        // SAFETY: chaine terminee par zero, dans notre tampon.
        let s = unsafe { CStr::from_ptr(buf.as_ptr()) };
        s.to_string_lossy().contains(TAP)
    }

    /// Les effets de la chaine, sans la prise posee au bout.
    pub(crate) fn chain_len(&self, tr: P) -> i32 {
        let mut n = self.chain_raw(tr);
        if WATCH.load(Ordering::Relaxed) {
            while n > 0 && self.chain_is_tap(tr, n - 1) {
                n -= 1;
            }
        }
        n
    }

    /// Le `instantiate` d'un ajout a la place `at` (aucune : a la fin), la
    /// prise restant au bout.
    pub(crate) fn chain_slot(&self, tr: P, at: Option<usize>) -> i32 {
        let place = |k: i32| -1000 - k.min(4000);
        if !WATCH.load(Ordering::Relaxed) {
            return at.map_or(-1, |k| place(k.min(4000) as i32));
        }
        let (n, raw) = (self.chain_len(tr), self.chain_raw(tr));
        match at {
            None if n == raw => -1,
            None => place(n),
            Some(k) if n < raw => place((k.min(4000) as i32).min(n)),
            Some(k) => place(k.min(4000) as i32),
        }
    }

    /// Les prises de la piste : leurs places, et la longueur de la chaine
    /// entiere.
    pub fn taps(&self, t: Tk) -> (Vec<usize>, usize) {
        let Some(tr) = self.xp(t) else {
            return (Vec::new(), 0);
        };
        let n = self.chain_raw(tr);
        let at = (0..n).filter(|&i| self.chain_is_tap(tr, i));
        (at.map(|i| i as usize).collect(), n as usize)
    }

    /// L'identite que la prise du bout s'est donnee, relue dans son curseur
    /// (0 : elle n'a pas encore tourne). `None` : la piste n'en porte pas.
    pub fn tap_key(&self, t: Tk) -> Option<f64> {
        let tr = self.xp(t)?;
        let n = self.chain_raw(tr);
        (n > 0 && self.chain_is_tap(tr, n - 1)).then(|| self.xc_get_raw(t, n as usize - 1, 0).0)
    }

    /// Ote les prises de ces pistes d'un projet qui n'est peut-etre plus
    /// devant : un autre onglet. Un projet ferme, une piste partie : rien.
    pub fn taps_clear_in(&self, project: usize, tracks: &[Tk]) {
        type Valid = unsafe extern "C" fn(P, P, *const c_char) -> bool;
        type Delete = unsafe extern "C" fn(P, i32) -> bool;
        // SAFETY: bool ValidatePtr2(ReaProject*, void*, const char*) ;
        // bool TrackFX_Delete(MediaTrack*, int).
        let fns = unsafe {
            (
                self.api::<Valid>(c"ValidatePtr2"),
                self.api::<Delete>(c"TrackFX_Delete"),
            )
        };
        let (Some(valid), Some(delete)) = fns else {
            return;
        };
        let p = project as P;
        // SAFETY: ValidatePtr2 accepte tout pointeur (sans le suivre) ; un
        // projet se cherche parmi ceux qui sont ouverts.
        if p.is_null() || !unsafe { valid(null_mut(), p, c"ReaProject*".as_ptr()) } {
            return;
        }
        for t in tracks {
            let tr = t.raw() as P;
            // SAFETY: le projet est ouvert ; la piste y est cherchee.
            if tr.is_null() || !unsafe { valid(p, tr, c"MediaTrack*".as_ptr()) } {
                continue;
            }
            for i in (0..self.chain_raw(tr)).rev() {
                if self.chain_is_tap(tr, i) {
                    // SAFETY: piste vivante, effet qui existe.
                    unsafe { delete(tr, i) };
                }
            }
        }
    }

    /// Ce que la piste garde du son de ses effets : le volume qu'on entend
    /// (son enveloppe comprise), 0 si elle est muette. Lu, jamais ecrit.
    pub fn heard_gain(&self, t: Tk) -> f64 {
        type VolPan = unsafe extern "C" fn(P, *mut f64, *mut f64) -> bool;
        type Mute = unsafe extern "C" fn(P, *mut bool) -> bool;
        let Some(tr) = self.xp(t) else {
            return 0.0;
        };
        // SAFETY: bool GetTrackUIVolPan(MediaTrack*, double*, double*) ;
        // bool GetTrackUIMute(MediaTrack*, bool*).
        let fns = unsafe {
            (
                self.api::<VolPan>(c"GetTrackUIVolPan"),
                self.api::<Mute>(c"GetTrackUIMute"),
            )
        };
        let (mut vol, mut pan, mut mute) = (1.0f64, 0.0f64, false);
        if let Some(f) = fns.0 {
            // SAFETY: piste vivante, sorties a nous.
            unsafe { f(tr, &mut vol, &mut pan) };
        }
        if let Some(f) = fns.1 {
            // SAFETY: idem.
            unsafe { f(tr, &mut mute) };
        }
        if mute { 0.0 } else { vol.max(0.0) }
    }

    /// Les sorties de la carte ou va la piste maitre : (gauche, droite), la
    /// droite a -1 pour une sortie mono ; les deux premieres si elle n'en a
    /// pas.
    pub fn master_outs(&self) -> (i32, i32) {
        type Master = unsafe extern "C" fn(P) -> P;
        type Num = unsafe extern "C" fn(P, i32) -> i32;
        type Info = unsafe extern "C" fn(P, i32, i32, *const c_char) -> f64;
        const HARDWARE: i32 = 1;
        // SAFETY: MediaTrack* GetMasterTrack(ReaProject*) ; int
        // GetTrackNumSends(MediaTrack*, int) ; double
        // GetTrackSendInfo_Value(MediaTrack*, int, int, const char*).
        let fns = unsafe {
            (
                self.api::<Master>(c"GetMasterTrack"),
                self.api::<Num>(c"GetTrackNumSends"),
                self.api::<Info>(c"GetTrackSendInfo_Value"),
            )
        };
        let (Some(master), Some(num), Some(info)) = fns else {
            return (0, 1);
        };
        // SAFETY: projet nul = courant ; la maitre existe toujours ; l'envoi
        // 0 existe.
        let v = unsafe {
            let tr = master(null_mut());
            if tr.is_null() || num(tr, HARDWARE) < 1 {
                return (0, 1);
            }
            info(tr, HARDWARE, 0, c"I_DSTCHAN".as_ptr())
        };
        out_pair(v as i32)
    }

    /// Pose la prise au bout de la chaine, sans ouvrir sa fenetre ; rend sa
    /// place.
    pub fn tap_add(&self, t: Tk) -> Option<usize> {
        type F = unsafe extern "C" fn(P, *const c_char, bool, i32) -> i32;
        let tr = self.xp(t)?;
        // SAFETY: int TrackFX_AddByName(MediaTrack*, const char*, bool, int).
        let f: F = unsafe { self.api(c"TrackFX_AddByName") }?;
        let c = CString::new(TAP_ADD).ok()?;
        chain_watch(true);
        // « Auto-float newly created FX windows » ouvrirait sa fenetre DANS
        // l'appel.
        let float = self.config_int("fxfloat_focus").filter(|&v| v != 0);
        if float.is_some() {
            self.set_config_int("fxfloat_focus", 0);
        }
        // SAFETY: piste vivante ; nom termine par zero ; -1 = a la fin.
        let k = unsafe { f(tr, c.as_ptr(), false, -1) };
        if let Some(v) = float {
            self.set_config_int("fxfloat_focus", v);
        }
        (k >= 0).then_some(k as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::out_pair;

    /// Un compte d'effets pris ailleurs verrait la prise : la WorkStation, le
    /// Sampler, les tranches en auraient une de plus.
    #[test]
    fn un_seul_endroit_compte_les_effets() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.extension().is_none_or(|x| x != "rs") || p.ends_with("fxtap.rs") {
                continue;
            }
            let t = std::fs::read_to_string(&p).unwrap();
            assert!(!t.contains("TrackFX_GetCount"), "{}", p.display());
        }
    }

    #[test]
    fn la_paire_de_sorties_de_la_maitre() {
        assert_eq!(out_pair(0), (0, 1));
        assert_eq!(out_pair(2), (2, 3));
        assert_eq!(out_pair(1024 + 5), (5, -1));
        // ReaRoute, une valeur folle : les deux premieres.
        assert_eq!(out_pair(512 + 3), (0, 1));
        assert_eq!(out_pair(-1), (0, 1));
    }
}
