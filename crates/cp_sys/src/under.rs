//! Effacer ce qui est sous la souris dans la fenetre principale : la touche
//! Z de Cedric, l'ancien `CP_DeleteUnderMouse.lua` (efface en aout, sa
//! touche menait depuis a un fichier absent). Dans l'ordre :
//! - une enveloppe de piste : ses points dans la zone de razor sous la
//!   souris, sinon l'enveloppe entiere ;
//! - la liste des pistes : la zone de razor de la piste sous l'heure de la
//!   souris, sinon la piste (un dossier : avec tous ses enfants) ;
//! - un item : la zone de razor de sa piste, sinon l'item.
//!
//! Un seul pas d'annulation. Aucun pointeur n'est garde : chacun vit le temps
//! de l'appel. L'ancien script testait la liste des pistes avant les
//! enveloppes ; ici l'enveloppe passe d'abord, pour qu'un Z sur le panneau
//! d'une enveloppe n'efface jamais sa piste.

use std::ffi::{CStr, CString, c_char, c_void};
use std::ptr::null_mut;

use crate::reaper::Reaper;

type P = *mut c_void;

unsafe extern "system" {
    fn GetDlgItem(h: isize, id: i32) -> isize;
}

/// Ce que Z a efface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gone {
    /// Des pistes (un dossier compte ses enfants).
    Tracks(usize),
    /// Le contenu d'une zone de razor.
    Razor,
    /// Les points d'une enveloppe dans une zone de razor.
    EnvelopePoints,
    Envelope,
    Item,
    Nothing,
}

/// Une zone de razor : debut, fin (s), GUID de l'enveloppe (vide : les
/// items de la piste).
pub type Zone = (f64, f64, String);

/// `P_RAZOREDITS` : « debut fin "GUID" » repetes (le GUID vide : les items).
pub fn parse_razor(s: &str) -> Vec<Zone> {
    let t: Vec<&str> = s.split_whitespace().collect();
    t.chunks_exact(3)
        .filter_map(|c| {
            let a = c[0].parse::<f64>().ok()?;
            let b = c[1].parse::<f64>().ok()?;
            Some((a, b, c[2].trim_matches('"').to_string()))
        })
        .collect()
}

/// La premiere zone qui couvre l'instant `t` : (debut, fin).
pub fn razor_at(z: &[Zone], t: f64) -> Option<(f64, f64)> {
    z.iter()
        .find(|(a, b, _)| *a <= t && t <= *b)
        .map(|(a, b, _)| (*a, *b))
}

/// Les zones, sans celles de la plage `a..b`, ecrites pour `P_RAZOREDITS`.
pub fn razor_without(z: &[Zone], a: f64, b: f64) -> String {
    z.iter()
        .filter(|(x, y, _)| (x - a).abs() > 1e-9 || (y - b).abs() > 1e-9)
        .map(|(x, y, g)| format!("{x} {y} \"{g}\""))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Ce qu'un item devient dans une zone `a..b` : (couper a, couper a, garder
/// quoi). `None` : il n'y touche pas.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cut {
    /// Tout l'item est dans la zone.
    Whole,
    /// La zone mord sur son debut : couper a `b`, effacer la gauche.
    Head(f64),
    /// La zone mord sur sa fin : couper a `a`, effacer la droite.
    Tail(f64),
    /// La zone est dedans : couper a `a` et a `b`, effacer le milieu.
    Middle(f64, f64),
}

pub fn cut_of(pos: f64, len: f64, a: f64, b: f64) -> Option<Cut> {
    let end = pos + len;
    if b <= pos || a >= end || b <= a {
        return None;
    }
    Some(match (a <= pos, b >= end) {
        (true, true) => Cut::Whole,
        (true, false) => Cut::Head(b),
        (false, true) => Cut::Tail(a),
        (false, false) => Cut::Middle(a, b),
    })
}

/// Les fonctions de REAPER dont Z a besoin (signatures de
/// `reaper_plugin_functions.h`).
struct Api {
    thing: unsafe extern "C" fn(i32, i32, *mut c_char, i32) -> P,
    track_at: unsafe extern "C" fn(i32, i32, *mut i32) -> P,
    item_at: unsafe extern "C" fn(i32, i32, bool, *mut P) -> P,
    item_track: unsafe extern "C" fn(P) -> P,
    del_item: unsafe extern "C" fn(P, P) -> bool,
    del_track: unsafe extern "C" fn(P),
    tr_val: unsafe extern "C" fn(P, *const c_char) -> f64,
    tr_set: unsafe extern "C" fn(P, *const c_char, f64) -> bool,
    tr_str: unsafe extern "C" fn(P, *const c_char, *mut c_char, bool) -> bool,
    count_tracks: unsafe extern "C" fn(P) -> i32,
    get_track: unsafe extern "C" fn(P, i32) -> P,
    depth: unsafe extern "C" fn(P) -> i32,
    count_envs: unsafe extern "C" fn(P) -> i32,
    get_env: unsafe extern "C" fn(P, i32) -> P,
    env_val: unsafe extern "C" fn(P, *const c_char) -> f64,
    env_str: unsafe extern "C" fn(P, *const c_char, *mut c_char, bool) -> bool,
    env_del_range: unsafe extern "C" fn(P, f64, f64) -> bool,
    env_count: unsafe extern "C" fn(P) -> i32,
    env_chunk: unsafe extern "C" fn(P, *mut c_char, i32, bool) -> bool,
    tr_chunk: unsafe extern "C" fn(P, *mut c_char, i32, bool) -> bool,
    tr_set_chunk: unsafe extern "C" fn(P, *const c_char, bool) -> bool,
    count_items: unsafe extern "C" fn(P) -> i32,
    get_item: unsafe extern "C" fn(P, i32) -> P,
    it_val: unsafe extern "C" fn(P, *const c_char) -> f64,
    split: unsafe extern "C" fn(P, f64) -> P,
    undo_begin: unsafe extern "C" fn(P),
    undo_end: unsafe extern "C" fn(P, *const c_char, i32),
    refresh: unsafe extern "C" fn(i32),
    update: unsafe extern "C" fn(),
    adjust: unsafe extern "C" fn(bool),
    arrange: unsafe extern "C" fn(P, bool, i32, i32, *mut f64, *mut f64),
}

impl Api {
    fn load(r: &Reaper) -> Option<Api> {
        // SAFETY: chaque nom est donne avec sa signature du SDK.
        unsafe {
            Some(Api {
                thing: r.api(c"GetThingFromPoint")?,
                track_at: r.api(c"GetTrackFromPoint")?,
                item_at: r.api(c"GetItemFromPoint")?,
                item_track: r.api(c"GetMediaItem_Track")?,
                del_item: r.api(c"DeleteTrackMediaItem")?,
                del_track: r.api(c"DeleteTrack")?,
                tr_val: r.api(c"GetMediaTrackInfo_Value")?,
                tr_set: r.api(c"SetMediaTrackInfo_Value")?,
                tr_str: r.api(c"GetSetMediaTrackInfo_String")?,
                count_tracks: r.api(c"CountTracks")?,
                get_track: r.api(c"GetTrack")?,
                depth: r.api(c"GetTrackDepth")?,
                count_envs: r.api(c"CountTrackEnvelopes")?,
                get_env: r.api(c"GetTrackEnvelope")?,
                env_val: r.api(c"GetEnvelopeInfo_Value")?,
                env_str: r.api(c"GetSetEnvelopeInfo_String")?,
                env_del_range: r.api(c"DeleteEnvelopePointRange")?,
                env_count: r.api(c"CountEnvelopePoints")?,
                env_chunk: r.api(c"GetEnvelopeStateChunk")?,
                tr_chunk: r.api(c"GetTrackStateChunk")?,
                tr_set_chunk: r.api(c"SetTrackStateChunk")?,
                count_items: r.api(c"CountTrackMediaItems")?,
                get_item: r.api(c"GetTrackMediaItem")?,
                it_val: r.api(c"GetMediaItemInfo_Value")?,
                split: r.api(c"SplitMediaItem")?,
                undo_begin: r.api(c"Undo_BeginBlock2")?,
                undo_end: r.api(c"Undo_EndBlock2")?,
                refresh: r.api(c"PreventUIRefresh")?,
                update: r.api(c"UpdateArrange")?,
                adjust: r.api(c"TrackList_AdjustWindows")?,
                arrange: r.api(c"GetSet_ArrangeView2")?,
            })
        }
    }

    /// Une chaine d'une piste (`P_RAZOREDITS`...).
    unsafe fn track_str(&self, tr: P, key: &CStr) -> String {
        let mut buf = vec![0u8; 1 << 16];
        // SAFETY: piste vivante (appelant) ; tampon de 64 Ko, la longueur
        // que REAPER suppose pour une chaine lue.
        let ok = unsafe { (self.tr_str)(tr, key.as_ptr(), buf.as_mut_ptr() as *mut c_char, false) };
        if !ok {
            return String::new();
        }
        let n = buf.iter().position(|&b| b == 0).unwrap_or(0);
        String::from_utf8_lossy(&buf[..n]).into_owned()
    }

    unsafe fn env_guid(&self, env: P) -> String {
        let mut buf = [0u8; 64];
        // SAFETY: enveloppe vivante ; tampon de 64 octets pour un GUID.
        let ok = unsafe {
            (self.env_str)(
                env,
                c"GUID".as_ptr(),
                buf.as_mut_ptr() as *mut c_char,
                false,
            )
        };
        if !ok {
            return String::new();
        }
        let n = buf.iter().position(|&b| b == 0).unwrap_or(0);
        String::from_utf8_lossy(&buf[..n]).into_owned()
    }

    /// Un etat (piste ou enveloppe), quelle que soit sa taille.
    unsafe fn chunk(
        &self,
        f: unsafe extern "C" fn(P, *mut c_char, i32, bool) -> bool,
        p: P,
    ) -> Option<String> {
        let mut cap: usize = 1 << 20;
        loop {
            let mut buf = vec![0u8; cap];
            // SAFETY: objet vivant ; tampon de `cap` octets ; false = l'etat
            // complet.
            let ok = unsafe { f(p, buf.as_mut_ptr() as *mut c_char, cap as i32, false) };
            let n = buf.iter().position(|&b| b == 0).unwrap_or(cap);
            if ok && n + 1 < cap {
                return Some(String::from_utf8_lossy(&buf[..n]).into_owned());
            }
            if cap >= 1 << 28 {
                return None;
            }
            cap *= 4;
        }
    }

    /// Le contenu d'une zone `a..b` d'une piste : les points de ses
    /// enveloppes, les items coupes et effaces ; la zone retiree.
    unsafe fn delete_zone(&self, tr: P, a: f64, b: f64) {
        // SAFETY: piste vivante (appelant) ; chaque objet lu ici l'est le
        // temps de l'appel, sur le fil principal.
        unsafe {
            for k in 0..(self.count_envs)(tr) {
                let env = (self.get_env)(tr, k);
                if !env.is_null() {
                    (self.env_del_range)(env, a, b);
                }
            }
            // Les items, de la fin vers le debut : un effacement ne decale
            // pas ceux qui restent a voir.
            let n = (self.count_items)(tr);
            for i in (0..n).rev() {
                let it = (self.get_item)(tr, i);
                if it.is_null() {
                    continue;
                }
                let pos = (self.it_val)(it, c"D_POSITION".as_ptr());
                let len = (self.it_val)(it, c"D_LENGTH".as_ptr());
                match cut_of(pos, len, a, b) {
                    None => {}
                    Some(Cut::Whole) => {
                        (self.del_item)(tr, it);
                    }
                    Some(Cut::Head(t)) => {
                        // L'item garde la gauche : c'est elle qui part.
                        if !(self.split)(it, t).is_null() {
                            (self.del_item)(tr, it);
                        }
                    }
                    Some(Cut::Tail(t)) => {
                        let right = (self.split)(it, t);
                        if !right.is_null() {
                            (self.del_item)(tr, right);
                        }
                    }
                    Some(Cut::Middle(x, y)) => {
                        let mid = (self.split)(it, x);
                        if !mid.is_null() && !(self.split)(mid, y).is_null() {
                            (self.del_item)(tr, mid);
                        }
                    }
                }
            }
            let zones = parse_razor(&self.track_str(tr, c"P_RAZOREDITS"));
            if let Ok(c) = CString::new(razor_without(&zones, a, b)) {
                let mut v = c.into_bytes_with_nul();
                (self.tr_str)(
                    tr,
                    c"P_RAZOREDITS".as_ptr(),
                    v.as_mut_ptr() as *mut c_char,
                    true,
                );
            }
        }
    }

    /// L'enveloppe de `tr` sous l'ordonnee `y` (ecran), d'apres la place de
    /// sa ligne dans la vue des pistes.
    unsafe fn env_at(&self, main: isize, tr: P, y: i32) -> Option<P> {
        // SAFETY: fenetre principale vivante ; GetDlgItem rend 0 sinon.
        let tv = unsafe { GetDlgItem(main, 1000) };
        if tv == 0 {
            return None;
        }
        let (_, cy) = crate::ui::screen_to_client(crate::win::Hwnd(tv), 0, y);
        // SAFETY: piste vivante (appelant).
        unsafe {
            let ty = (self.tr_val)(tr, c"I_TCPY".as_ptr()) as i32;
            for k in 0..(self.count_envs)(tr) {
                let env = (self.get_env)(tr, k);
                if env.is_null() {
                    continue;
                }
                let ey = ty + (self.env_val)(env, c"I_TCPY".as_ptr()) as i32;
                let eh = (self.env_val)(env, c"I_TCPH".as_ptr()) as i32;
                if eh > 0 && cy >= ey && cy < ey + eh {
                    return Some(env);
                }
            }
        }
        None
    }

    /// L'instant (s) sous l'abscisse `x` (ecran) de la vue des pistes.
    unsafe fn time_at(&self, main: isize, x: i32) -> Option<f64> {
        // SAFETY: fenetre principale vivante ; GetDlgItem rend 0 sinon.
        let tv = unsafe { GetDlgItem(main, 1000) };
        if tv == 0 {
            return None;
        }
        let (cx, _) = crate::ui::screen_to_client(crate::win::Hwnd(tv), x, 0);
        let (mut a, mut b) = (0f64, 0f64);
        // SAFETY: lecture de la vue ; `a`, `b` vivent pendant l'appel.
        unsafe { (self.arrange)(null_mut(), false, cx, cx + 1, &mut a, &mut b) };
        Some(a.max(0.0))
    }

    /// Une piste, et un dossier avec tous ses enfants. Une piste qui ferme
    /// des dossiers rend sa fermeture a celle d'avant.
    unsafe fn delete_track(&self, tr: P) -> usize {
        // SAFETY: piste vivante (appelant) ; les index sont relus a chaque
        // pas (fil principal, rien d'autre ne touche les pistes).
        unsafe {
            let idx = (self.tr_val)(tr, c"IP_TRACKNUMBER".as_ptr()) as i32 - 1;
            let fd = (self.tr_val)(tr, c"I_FOLDERDEPTH".as_ptr()) as i32;
            let mut list = vec![tr];
            if fd > 0 {
                let d0 = (self.depth)(tr);
                for i in idx + 1..(self.count_tracks)(null_mut()) {
                    let t = (self.get_track)(null_mut(), i);
                    if t.is_null() || (self.depth)(t) <= d0 {
                        break;
                    }
                    list.push(t);
                }
                // Le dernier enfant fermait le dossier et peut-etre d'autres
                // au-dessus : ce qu'il fermait en plus passe a la piste d'avant.
                let last = *list.last().unwrap_or(&tr);
                let ld = (self.tr_val)(last, c"I_FOLDERDEPTH".as_ptr()) as i32;
                let extra = ld + (self.depth)(last) - d0;
                if extra < 0 && idx > 0 {
                    let prev = (self.get_track)(null_mut(), idx - 1);
                    if !prev.is_null() {
                        let pd = (self.tr_val)(prev, c"I_FOLDERDEPTH".as_ptr());
                        (self.tr_set)(prev, c"I_FOLDERDEPTH".as_ptr(), pd + extra as f64);
                    }
                }
            } else if fd < 0 && idx > 0 {
                let prev = (self.get_track)(null_mut(), idx - 1);
                if !prev.is_null() {
                    let pd = (self.tr_val)(prev, c"I_FOLDERDEPTH".as_ptr());
                    (self.tr_set)(prev, c"I_FOLDERDEPTH".as_ptr(), pd + fd as f64);
                }
            }
            let n = list.len();
            for t in list.into_iter().rev() {
                (self.del_track)(t);
            }
            n
        }
    }

    /// Une enveloppe entiere : ses points, puis son bloc dans l'etat de la
    /// piste (sans lui, REAPER ne l'a plus).
    unsafe fn delete_envelope(&self, tr: P, env: P) -> bool {
        // SAFETY: piste et enveloppe vivantes (appelant).
        unsafe {
            let n = (self.env_count)(env);
            if n > 0 {
                (self.env_del_range)(env, -1.0e9, 1.0e12);
            }
            let (Some(e), Some(t)) = (
                self.chunk(self.env_chunk, env),
                self.chunk(self.tr_chunk, tr),
            ) else {
                return n > 0;
            };
            let e = e.trim_end();
            if e.is_empty() || !t.contains(e) {
                return n > 0;
            }
            let out = t.replacen(e, "", 1);
            match CString::new(out) {
                Ok(c) => (self.tr_set_chunk)(tr, c.as_ptr(), false) || n > 0,
                Err(_) => n > 0,
            }
        }
    }
}

/// Ce que Z vise, trouve avant d'ouvrir le pas d'annulation (rien vise :
/// aucun pas).
enum Target {
    EnvPoints(P, f64, f64),
    Envelope(P, P),
    Zone(P, f64, f64),
    Track(P),
    Item(P, P),
}

impl Reaper {
    /// Efface ce qui est sous la souris dans la fenetre principale (voir le
    /// haut du fichier). Rend ce qui est parti.
    pub fn delete_under_mouse(&self) -> Gone {
        let Some(api) = Api::load(self) else {
            return Gone::Nothing;
        };
        let (x, y) = crate::ui::cursor_pos();
        let main = self.main_hwnd().0;
        // SAFETY: fil principal ; chaque pointeur rendu par REAPER est
        // utilise tout de suite, dans cet appel.
        unsafe {
            let mut buf = [0u8; 256];
            let _ = (api.thing)(x, y, buf.as_mut_ptr() as *mut c_char, 256);
            let n = buf.iter().position(|&b| b == 0).unwrap_or(0);
            let info = String::from_utf8_lossy(&buf[..n]).into_owned();
            let mut kind = 0i32;
            let tr = (api.track_at)(x, y, &mut kind);
            let t = api.time_at(main, x);
            let zone_at = |tr: P| -> Option<(f64, f64)> {
                let zones = parse_razor(&api.track_str(tr, c"P_RAZOREDITS"));
                t.and_then(|t| razor_at(&zones, t))
            };
            let target = 'g: {
                // Une enveloppe de piste.
                if !tr.is_null() && kind == 1 {
                    let Some(env) = api.env_at(main, tr, y) else {
                        break 'g None;
                    };
                    let zones = parse_razor(&api.track_str(tr, c"P_RAZOREDITS"));
                    let g = api.env_guid(env);
                    let here = t.and_then(|t| {
                        zones
                            .iter()
                            .find(|(a, b, eg)| *a <= t && t <= *b && (eg.is_empty() || *eg == g))
                            .map(|(a, b, _)| (*a, *b))
                    });
                    break 'g Some(match here {
                        Some((a, b)) => Target::EnvPoints(env, a, b),
                        None => Target::Envelope(tr, env),
                    });
                }
                // La liste des pistes.
                if !tr.is_null() && info.starts_with("tcp") {
                    break 'g Some(match zone_at(tr) {
                        Some((a, b)) => Target::Zone(tr, a, b),
                        None => Target::Track(tr),
                    });
                }
                // Un item.
                let mut take: P = null_mut();
                let it = (api.item_at)(x, y, false, &mut take);
                if it.is_null() {
                    break 'g None;
                }
                let itr = (api.item_track)(it);
                if itr.is_null() {
                    break 'g None;
                }
                Some(match zone_at(itr) {
                    Some((a, b)) => Target::Zone(itr, a, b),
                    None => Target::Item(itr, it),
                })
            };
            let Some(target) = target else {
                return Gone::Nothing;
            };
            (api.undo_begin)(null_mut());
            (api.refresh)(1);
            let gone = match target {
                Target::EnvPoints(env, a, b) => {
                    (api.env_del_range)(env, a, b);
                    Gone::EnvelopePoints
                }
                Target::Envelope(tr, env) => {
                    if api.delete_envelope(tr, env) {
                        Gone::Envelope
                    } else {
                        Gone::Nothing
                    }
                }
                Target::Zone(tr, a, b) => {
                    api.delete_zone(tr, a, b);
                    Gone::Razor
                }
                Target::Track(tr) => Gone::Tracks(api.delete_track(tr)),
                Target::Item(tr, it) => {
                    if (api.del_item)(tr, it) {
                        Gone::Item
                    } else {
                        Gone::Nothing
                    }
                }
            };
            let label: &CStr = match gone {
                Gone::Tracks(1) => c"CP Studio: delete the track under the mouse",
                Gone::Tracks(_) => c"CP Studio: delete the folder under the mouse",
                Gone::Razor => c"CP Studio: delete the razor edit under the mouse",
                Gone::EnvelopePoints => c"CP Studio: delete the envelope points under the mouse",
                Gone::Envelope => c"CP Studio: delete the envelope under the mouse",
                Gone::Item => c"CP Studio: delete the item under the mouse",
                Gone::Nothing => c"CP Studio: delete under the mouse",
            };
            (api.refresh)(-1);
            (api.update)();
            (api.adjust)(false);
            (api.undo_end)(null_mut(), label.as_ptr(), -1);
            gone
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_zones_de_razor_se_lisent_et_se_retirent() {
        let s = r#"1.5 3 "" 1.5 3 "{AB-CD}" 6 8 """#;
        let z = parse_razor(s);
        assert_eq!(z.len(), 3);
        assert_eq!(z[1], (1.5, 3.0, "{AB-CD}".to_string()));
        assert_eq!(razor_at(&z, 2.0), Some((1.5, 3.0)));
        assert_eq!(razor_at(&z, 4.0), None);
        assert_eq!(razor_at(&z, 8.0), Some((6.0, 8.0)));
        let rest = razor_without(&z, 1.5, 3.0);
        assert_eq!(rest, r#"6 8 """#);
        assert_eq!(parse_razor(&rest), vec![(6.0, 8.0, String::new())]);
        assert!(parse_razor("").is_empty());
    }

    #[test]
    fn un_item_dans_une_zone() {
        // Item de 2 a 6.
        assert_eq!(cut_of(2.0, 4.0, 1.0, 7.0), Some(Cut::Whole));
        assert_eq!(cut_of(2.0, 4.0, 1.0, 3.0), Some(Cut::Head(3.0)));
        assert_eq!(cut_of(2.0, 4.0, 5.0, 7.0), Some(Cut::Tail(5.0)));
        assert_eq!(cut_of(2.0, 4.0, 3.0, 4.0), Some(Cut::Middle(3.0, 4.0)));
        assert_eq!(cut_of(2.0, 4.0, 6.0, 7.0), None);
        assert_eq!(cut_of(2.0, 4.0, 0.0, 2.0), None);
    }
}
