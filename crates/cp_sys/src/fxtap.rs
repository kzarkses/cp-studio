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
//! Elle se pose et s'enleve par le texte de la piste (`taptext`) : l'API des
//! effets ajoute un pas d'annulation a chaque ajout et a chaque retrait.
//! Rien n'ecrit un parametre.

use std::ffi::{CStr, CString, c_char, c_void};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::fxc::Tk;
use crate::reaper::Reaper;
use crate::taptext;

type P = *mut c_void;

/// Le nom que REAPER lui donne (sa ligne `desc:`).
pub const TAP: &str = "CP Scope Tap";
pub use crate::taptext::FILE as TAP_FILE;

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
        // SAFETY: bool ValidatePtr2(ReaProject*, void*, const char*).
        let Some(valid) = (unsafe { self.api::<Valid>(c"ValidatePtr2") }) else {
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
            if (0..self.chain_raw(tr)).any(|i| self.chain_is_tap(tr, i)) {
                let _ = self.tap_put_raw(tr, false);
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

    /// Pose la prise au bout de la chaine (une seule), ou l'enleve. Par le
    /// texte de la piste : aucun pas d'annulation, « Refaire » reste, le son
    /// ne bronche pas (`taptext`). Si quoi que ce soit manque apres coup, la
    /// piste reprend le texte qu'elle avait. `Err` : rien n'a change.
    pub fn tap_put(&self, t: Tk, on: bool) -> Result<(), &'static str> {
        let tr = self.xp(t).ok_or("no track")?;
        chain_watch(true);
        self.tap_put_raw(tr, on)?;
        let n = self.chain_raw(tr);
        if !on || (n > 0 && self.chain_is_tap(tr, n - 1)) {
            return Ok(());
        }
        // Un effet « manquant » : le fichier de la prise n'est pas la.
        self.tap_put_raw(tr, false)?;
        Err("its effect is missing")
    }

    fn tap_put_raw(&self, tr: P, on: bool) -> Result<(), &'static str> {
        let before = self.tap_text(tr).ok_or("no text")?;
        let live: Vec<bool> = (0..self.chain_raw(tr))
            .map(|i| self.chain_runs(tr, i))
            .collect();
        let guid = if on {
            Some(self.xc_new_guid().ok_or("no guid")?)
        } else {
            None
        };
        let text = taptext::put(&before, &live, guid.as_deref()).ok_or("text not understood")?;
        let ok = self.tap_write(tr, &text);
        let after = self.tap_text(tr).unwrap_or_default();
        if ok && taptext::kept(&before, &after, &live) {
            return Ok(());
        }
        self.tap_write(tr, &before);
        Err("an effect came back incomplete, the track is as it was")
    }

    /// L'effet tourne : REAPER sait d'ou il vient. Hors ligne ou manquant,
    /// `fx_ident` est vide ; un conteneur ne se juge pas (ce qu'il porte peut
    /// etre hors ligne).
    fn chain_runs(&self, tr: P, fx: i32) -> bool {
        type F = unsafe extern "C" fn(P, i32, *const c_char, *mut c_char, i32) -> bool;
        // SAFETY: bool TrackFX_GetNamedConfigParm(MediaTrack*, int, const
        // char*, char*, int).
        let Some(f) = (unsafe { self.api::<F>(c"TrackFX_GetNamedConfigParm") }) else {
            return false;
        };
        let mut buf = [0 as c_char; 2048];
        // SAFETY: piste vivante ; REAPER verifie l'indice ; 2048 octets.
        if !unsafe { f(tr, fx, c"fx_ident".as_ptr(), buf.as_mut_ptr(), 2048) } {
            return false;
        }
        // SAFETY: chaine terminee par zero, dans notre tampon.
        let s = unsafe { CStr::from_ptr(buf.as_ptr()) }.to_bytes();
        !s.is_empty() && !s.starts_with(b"__builtin")
    }

    /// Le texte de la piste, a l'octet pres (`None` : pas de l'UTF-8, on n'y
    /// toucherait pas sans l'abimer).
    fn tap_text(&self, tr: P) -> Option<String> {
        type F = unsafe extern "C" fn(P, *mut c_char, i32, bool) -> bool;
        // SAFETY: bool GetTrackStateChunk(MediaTrack*, char*, int, bool).
        let f: F = unsafe { self.api(c"GetTrackStateChunk") }?;
        let mut cap: usize = 1 << 20;
        while cap <= 1 << 28 {
            let mut buf = vec![0u8; cap];
            // SAFETY: piste vivante ; tampon de `cap` octets ; false = l'etat
            // complet.
            let ok = unsafe { f(tr, buf.as_mut_ptr() as *mut c_char, cap as i32, false) };
            let n = buf.iter().position(|&b| b == 0).unwrap_or(cap);
            if ok && n + 1 < cap {
                buf.truncate(n);
                return String::from_utf8(buf).ok();
            }
            cap *= 4;
        }
        None
    }

    fn tap_write(&self, tr: P, text: &str) -> bool {
        type F = unsafe extern "C" fn(P, *const c_char, bool) -> bool;
        // SAFETY: bool SetTrackStateChunk(MediaTrack*, const char*, bool).
        let f: Option<F> = unsafe { self.api(c"SetTrackStateChunk") };
        let (Some(f), Ok(c)) = (f, CString::new(text)) else {
            return false;
        };
        // SAFETY: piste vivante ; chaine terminee par zero.
        unsafe { f(tr, c.as_ptr(), false) }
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
