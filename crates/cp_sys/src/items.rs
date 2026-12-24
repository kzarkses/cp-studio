//! Les items du projet par leur GUID (jamais un pointeur garde : un item
//! efface ou un rechargement du module ne laisse rien de pendant) : l'audio
//! d'un item, ses donnees privees (`P_EXT`), et l'item MIDI de Guitar Tab
//! (le creer, lire et reecrire ses notes, son empreinte).

use std::ffi::{CStr, CString, c_char, c_void};
use std::ptr::null_mut;

use crate::reaper::Reaper;
use crate::tab::ItemAudio;

type P = *mut c_void;

/// Une note d'un item MIDI, en noires du projet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QnNote {
    pub qn0: f64,
    pub qn1: f64,
    pub pitch: i32,
    pub chan: i32,
    pub vel: i32,
}

type GetStr = unsafe extern "C" fn(P, *const c_char, *mut c_char, bool) -> bool;

/// Un evenement de canal ecrit avec les notes (noires du projet, plus
/// `tick` tics du MIDI) : `status` 0xE0 (pitch bend, `d1` poids faible, `d2`
/// poids fort) ou 0xB0 (CC `d1`, valeur `d2`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChanEv {
    pub qn: f64,
    pub tick: i32,
    pub chan: i32,
    pub status: i32,
    pub d1: i32,
    pub d2: i32,
}

/// Les CC que l'ecriture d'une tablature remplace : la pedale legato et le
/// reglage de l'etendue des pitch bends (RPN 0).
const TAB_CCS: [i32; 5] = [68, 101, 100, 6, 38];

/// Comment un lasso change la selection d'items.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelMode {
    /// Seuls les items touches.
    Replace,
    /// En plus de la selection.
    Add,
    /// Chacun inverse.
    Toggle,
}

thread_local! {
    /// GUID d'item -> son pointeur, verifie a chaque usage (fil principal).
    static ITEMS: std::cell::RefCell<std::collections::HashMap<String, usize>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

impl Reaper {
    fn f<F: Copy>(&self, name: &CStr) -> Option<F> {
        // SAFETY: les appelants nomment une fonction du SDK avec sa signature.
        unsafe { self.api::<F>(name) }
    }

    /// Lit (ou ecrit) une chaine d'un item : « GUID », « P_EXT:cle »...
    fn item_str(&self, item: P, key: &str, set: Option<&str>) -> Option<String> {
        let gs: GetStr = self.f(c"GetSetMediaItemInfo_String")?;
        let k = CString::new(key).ok()?;
        // Un GUID tient en 39 octets ; le reste (P_EXT, noms) en 8 Ko.
        let mut buf = vec![0u8; if key == "GUID" { 64 } else { 8192 }];
        if let Some(v) = set {
            let c = CString::new(v.replace('\0', " ")).ok()?;
            let b = c.as_bytes_with_nul();
            if b.len() > buf.len() {
                buf.resize(b.len(), 0);
            }
            buf[..b.len()].copy_from_slice(b);
        }
        // SAFETY: item vivant (vient de REAPER, a ce battement), tampon assez
        // grand pour une lecture (8 Ko) ou contenant la valeur a ecrire.
        let ok = unsafe {
            gs(
                item,
                k.as_ptr(),
                buf.as_mut_ptr() as *mut c_char,
                set.is_some(),
            )
        };
        if !ok {
            return None;
        }
        // SAFETY: chaine terminee par zero dans le tampon.
        Some(
            unsafe { CStr::from_ptr(buf.as_ptr() as *const c_char) }
                .to_string_lossy()
                .into_owned(),
        )
    }

    /// L'item d'un GUID (parcourt le projet ; quelques milliers d'items se
    /// parcourent en bien moins d'une milliseconde).
    fn item_of(&self, guid: &str) -> Option<P> {
        type Count = unsafe extern "C" fn(P) -> i32;
        type Get = unsafe extern "C" fn(P, i32) -> P;
        type Valid = unsafe extern "C" fn(P, P, *const c_char) -> bool;
        // Le dernier pointeur connu de ce GUID, s'il est toujours un item du
        // projet et toujours le sien (REAPER reutilise les adresses) : la
        // recherche coutait un parcours de tout le projet a chaque appel.
        let known = ITEMS.with(|m| m.borrow().get(guid).copied());
        if let (Some(p), Some(valid)) = (known, self.f::<Valid>(c"ValidatePtr2")) {
            let it = p as P;
            // SAFETY: projet nul = courant ; ValidatePtr2 accepte tout pointeur.
            if unsafe { valid(null_mut(), it, c"MediaItem*".as_ptr()) }
                && self.item_str(it, "GUID", None).as_deref() == Some(guid)
            {
                return Some(it);
            }
        }
        let count: Count = self.f(c"CountMediaItems")?;
        let get: Get = self.f(c"GetMediaItem")?;
        // SAFETY: projet nul = courant.
        let n = unsafe { count(null_mut()) };
        let mut found = None;
        ITEMS.with(|m| {
            let mut m = m.borrow_mut();
            if m.len() > 4096 {
                m.clear();
            }
            for i in 0..n {
                // SAFETY: indice dans les bornes rendues par REAPER.
                let it = unsafe { get(null_mut(), i) };
                if it.is_null() {
                    continue;
                }
                if let Some(g) = self.item_str(it, "GUID", None) {
                    if g == guid {
                        found = Some(it);
                    }
                    // Au passage, tous les items du projet (le prochain
                    // appel, pour un autre, est direct).
                    m.insert(g, it as usize);
                }
            }
        });
        found
    }

    pub fn item_exists(&self, guid: &str) -> bool {
        self.item_of(guid).is_some()
    }

    /// Le GUID du premier item choisi.
    pub fn selected_item_guid(&self) -> Option<String> {
        type SelItem = unsafe extern "C" fn(P, i32) -> P;
        let si: SelItem = self.f(c"GetSelectedMediaItem")?;
        // SAFETY: projet nul = courant.
        let it = unsafe { si(null_mut(), 0) };
        (!it.is_null())
            .then(|| self.item_str(it, "GUID", None))
            .flatten()
    }

    /// L'empreinte de la selection d'items (leur nombre, leurs pointeurs) :
    /// lue a chaque battement sans rien copier. Choisir un item ne bouge pas
    /// le compteur du projet.
    pub fn item_selection_sig(&self) -> u64 {
        type Count = unsafe extern "C" fn(P) -> i32;
        type SelItem = unsafe extern "C" fn(P, i32) -> P;
        let (Some(c), Some(g)) = (
            self.f::<Count>(c"CountSelectedMediaItems"),
            self.f::<SelItem>(c"GetSelectedMediaItem"),
        ) else {
            return 0;
        };
        // SAFETY: projet nul = courant ; fil principal.
        let n = unsafe { c(null_mut()) };
        let mut h: u64 = 0xcbf2_9ce4_8422_2325 ^ n as u64;
        for k in 0..n.max(0) {
            // SAFETY: 0 <= k < n.
            let p = unsafe { g(null_mut(), k) } as usize as u64;
            h = (h ^ p).wrapping_mul(0x0100_0000_01b3);
        }
        h
    }

    /// Les GUID des items choisis.
    pub fn selected_item_guids(&self) -> Vec<String> {
        type Count = unsafe extern "C" fn(P) -> i32;
        type SelItem = unsafe extern "C" fn(P, i32) -> P;
        let (Some(c), Some(g)) = (
            self.f::<Count>(c"CountSelectedMediaItems"),
            self.f::<SelItem>(c"GetSelectedMediaItem"),
        ) else {
            return Vec::new();
        };
        // SAFETY: projet nul = courant ; fil principal.
        let n = unsafe { c(null_mut()) };
        (0..n.max(0))
            .filter_map(|k| {
                // SAFETY: 0 <= k < n.
                let it = unsafe { g(null_mut(), k) };
                (!it.is_null())
                    .then(|| self.item_str(it, "GUID", None))
                    .flatten()
            })
            .collect()
    }

    /// Choisit des items par leur GUID, comme le lasso de l'arrangement :
    /// seuls eux, en plus de la selection, ou chacun inverse.
    pub fn select_items(&self, guids: &[String], mode: SelMode) {
        type Sel = unsafe extern "C" fn(P, bool);
        type IsSel = unsafe extern "C" fn(P) -> bool;
        type Cmd = unsafe extern "C" fn(i32, i32);
        type Upd = unsafe extern "C" fn();
        let (Some(s), Some(is), Some(c)) = (
            self.f::<Sel>(c"SetMediaItemSelected"),
            self.f::<IsSel>(c"IsMediaItemSelected"),
            self.f::<Cmd>(c"Main_OnCommand"),
        ) else {
            return;
        };
        if mode == SelMode::Replace {
            // SAFETY: fil principal ; 40289 = Item : enlever toute selection.
            unsafe { c(40289, 0) };
        }
        for g in guids {
            if let Some(it) = self.item_of(g) {
                // SAFETY: item vivant (valide a l'instant par `item_of`).
                unsafe {
                    let on = mode != SelMode::Toggle || !is(it);
                    s(it, on);
                }
            }
        }
        if let Some(u) = self.f::<Upd>(c"UpdateArrange") {
            // SAFETY: fil principal.
            unsafe { u() };
        }
    }

    /// Une action d'items (inverser la prise, normaliser...) sur ceux-la
    /// seuls : la selection de l'arrangement revient comme elle etait.
    pub fn act_on_items(&self, guids: &[String], cmd: i32) {
        let was = self.selected_item_guids();
        self.select_items(guids, SelMode::Replace);
        self.main_on_command(cmd);
        if was != guids {
            self.select_items(&was, SelMode::Replace);
        }
    }

    /// Une donnee privee d'un item (`P_EXT:<cle>`), lue ou ecrite.
    pub fn item_ext(&self, guid: &str, key: &str) -> Option<String> {
        let it = self.item_of(guid)?;
        self.item_str(it, &format!("P_EXT:{key}"), None)
            .filter(|s| !s.is_empty())
    }

    pub fn set_item_ext(&self, guid: &str, key: &str, value: &str) -> bool {
        let Some(it) = self.item_of(guid) else {
            return false;
        };
        self.item_str(it, &format!("P_EXT:{key}"), Some(value))
            .is_some()
    }

    /// L'audio d'un item par son GUID (relu : il a pu bouger).
    pub fn item_audio(&self, guid: &str) -> Option<ItemAudio> {
        type ActTake = unsafe extern "C" fn(P) -> P;
        type TakeSrc = unsafe extern "C" fn(P) -> P;
        type SrcName = unsafe extern "C" fn(P, *mut c_char, i32);
        type GetVal = unsafe extern "C" fn(P, *const c_char) -> f64;
        type TakeName = unsafe extern "C" fn(P) -> *const c_char;
        type ItemTrack = unsafe extern "C" fn(P) -> P;
        type TrStr = unsafe extern "C" fn(P, *const c_char, *mut c_char, bool) -> bool;
        let item = self.item_of(guid)?;
        let at: ActTake = self.f(c"GetActiveTake")?;
        let ts: TakeSrc = self.f(c"GetMediaItemTake_Source")?;
        let sn: SrcName = self.f(c"GetMediaSourceFileName")?;
        let gi: GetVal = self.f(c"GetMediaItemInfo_Value")?;
        let gt: GetVal = self.f(c"GetMediaItemTakeInfo_Value")?;
        let tn: TakeName = self.f(c"GetTakeName")?;
        let it: ItemTrack = self.f(c"GetMediaItem_Track")?;
        let gtr: GetVal = self.f(c"GetMediaTrackInfo_Value")?;
        let trs: TrStr = self.f(c"GetSetMediaTrackInfo_String")?;
        // SAFETY: pointeurs rendus par REAPER a l'instant, verifies non nuls ;
        // tampons de 4096 octets annonces.
        unsafe {
            let take = at(item);
            if take.is_null() {
                return None;
            }
            let src = ts(take);
            if src.is_null() {
                return None;
            }
            let mut buf = vec![0u8; 4096];
            sn(src, buf.as_mut_ptr() as *mut c_char, 4096);
            let path = CStr::from_ptr(buf.as_ptr() as *const c_char)
                .to_string_lossy()
                .into_owned();
            if path.is_empty() {
                return None;
            }
            let np = tn(take);
            let name = if np.is_null() {
                String::new()
            } else {
                CStr::from_ptr(np).to_string_lossy().into_owned()
            };
            let tr = it(item);
            let (track, track_name) = if tr.is_null() {
                (0, String::new())
            } else {
                let mut nb = vec![0u8; 512];
                trs(
                    tr,
                    c"P_NAME".as_ptr(),
                    nb.as_mut_ptr() as *mut c_char,
                    false,
                );
                (
                    gtr(tr, c"IP_TRACKNUMBER".as_ptr()) as i32,
                    CStr::from_ptr(nb.as_ptr() as *const c_char)
                        .to_string_lossy()
                        .into_owned(),
                )
            };
            let rate = gt(take, c"D_PLAYRATE".as_ptr());
            Some(ItemAudio {
                path,
                pos: gi(item, c"D_POSITION".as_ptr()),
                len: gi(item, c"D_LENGTH".as_ptr()),
                offs: gt(take, c"D_STARTOFFS".as_ptr()),
                rate: if rate > 0.0 { rate } else { 1.0 },
                name,
                track,
                track_name,
            })
        }
    }

    /// La prise MIDI active d'un item.
    fn midi_take(&self, guid: &str) -> Option<P> {
        type ActTake = unsafe extern "C" fn(P) -> P;
        type IsMidi = unsafe extern "C" fn(P, bool) -> bool;
        let item = self.item_of(guid)?;
        let at: ActTake = self.f(c"GetActiveTake")?;
        let im: IsMidi = self.f(c"TakeIsMIDI")?;
        // SAFETY: item vivant ; prise verifiee non nulle.
        unsafe {
            let t = at(item);
            (!t.is_null() && im(t, false)).then_some(t)
        }
    }

    /// Une piste neuve sous la piste `after` (1..), nommee, avec un item MIDI
    /// vide de `t0` a `t1`. Rend le GUID de l'item.
    pub fn create_midi_item(&self, after: i32, name: &str, t0: f64, t1: f64) -> Option<String> {
        type Ins = unsafe extern "C" fn(i32, bool);
        type GetTrack = unsafe extern "C" fn(P, i32) -> P;
        type NewMidi = unsafe extern "C" fn(P, f64, f64, *const bool) -> P;
        type ActTake = unsafe extern "C" fn(P) -> P;
        let ins: Ins = self.f(c"InsertTrackAtIndex")?;
        let gtr: GetTrack = self.f(c"GetTrack")?;
        let trs: GetStr = self.f(c"GetSetMediaTrackInfo_String")?;
        let tks: GetStr = self.f(c"GetSetMediaItemTakeInfo_String")?;
        let nm: NewMidi = self.f(c"CreateNewMIDIItemInProj")?;
        let at: ActTake = self.f(c"GetActiveTake")?;
        let cname = CString::new(name.replace('\0', " ")).ok()?;
        // SAFETY: appels du SDK sur le fil principal ; la piste et l'item sont
        // verifies non nuls ; tampons termines par zero.
        unsafe {
            let idx = after.max(0);
            ins(idx, true);
            let tr = gtr(null_mut(), idx);
            if tr.is_null() {
                return None;
            }
            let mut nb = cname.as_bytes_with_nul().to_vec();
            trs(tr, c"P_NAME".as_ptr(), nb.as_mut_ptr() as *mut c_char, true);
            let item = nm(tr, t0, t1.max(t0 + 0.01), std::ptr::null());
            if item.is_null() {
                return None;
            }
            let take = at(item);
            if !take.is_null() {
                let mut nb = cname.as_bytes_with_nul().to_vec();
                tks(
                    take,
                    c"P_NAME".as_ptr(),
                    nb.as_mut_ptr() as *mut c_char,
                    true,
                );
            }
            self.item_str(item, "GUID", None)
        }
    }

    /// Les notes d'un item MIDI, en noires du projet.
    pub fn midi_notes(&self, guid: &str) -> Option<Vec<QnNote>> {
        type Count = unsafe extern "C" fn(P, *mut i32, *mut i32, *mut i32) -> i32;
        type GetNote = unsafe extern "C" fn(
            P,
            i32,
            *mut bool,
            *mut bool,
            *mut f64,
            *mut f64,
            *mut i32,
            *mut i32,
            *mut i32,
        ) -> bool;
        type ToQn = unsafe extern "C" fn(P, f64) -> f64;
        let take = self.midi_take(guid)?;
        let count: Count = self.f(c"MIDI_CountEvts")?;
        let get: GetNote = self.f(c"MIDI_GetNote")?;
        let qn: ToQn = self.f(c"MIDI_GetProjQNFromPPQPos")?;
        let mut out = Vec::new();
        // SAFETY: prise MIDI vivante ; sorties a nous.
        unsafe {
            let mut n = 0i32;
            count(take, &mut n, null_mut(), null_mut());
            for i in 0..n {
                let (mut s, mut m, mut a, mut b, mut c, mut p, mut v) =
                    (false, false, 0f64, 0f64, 0i32, 0i32, 0i32);
                if get(
                    take, i, &mut s, &mut m, &mut a, &mut b, &mut c, &mut p, &mut v,
                ) && !m
                {
                    out.push(QnNote {
                        qn0: qn(take, a),
                        qn1: qn(take, b),
                        pitch: p,
                        chan: c,
                        vel: v,
                    });
                }
            }
        }
        Some(out)
    }

    /// Les pitch bends d'un item MIDI : (noires du projet, canal, valeur
    /// -8192..8191).
    pub fn midi_bends(&self, guid: &str) -> Option<Vec<(f64, i32, i32)>> {
        type Count = unsafe extern "C" fn(P, *mut i32, *mut i32, *mut i32) -> i32;
        type GetCc = unsafe extern "C" fn(
            P,
            i32,
            *mut bool,
            *mut bool,
            *mut f64,
            *mut i32,
            *mut i32,
            *mut i32,
            *mut i32,
        ) -> bool;
        type ToQn = unsafe extern "C" fn(P, f64) -> f64;
        let take = self.midi_take(guid)?;
        let count: Count = self.f(c"MIDI_CountEvts")?;
        let get: GetCc = self.f(c"MIDI_GetCC")?;
        let qn: ToQn = self.f(c"MIDI_GetProjQNFromPPQPos")?;
        let mut out = Vec::new();
        // SAFETY: prise MIDI vivante ; sorties a nous.
        unsafe {
            let mut n = 0i32;
            count(take, null_mut(), &mut n, null_mut());
            for i in 0..n {
                let (mut s, mut m, mut pos) = (false, false, 0f64);
                let (mut st, mut ch, mut d1, mut d2) = (0i32, 0i32, 0i32, 0i32);
                if get(
                    take, i, &mut s, &mut m, &mut pos, &mut st, &mut ch, &mut d1, &mut d2,
                ) && !m
                    && st == 0xE0
                {
                    out.push((qn(take, pos), ch, ((d2 << 7) | d1) - 8192));
                }
            }
        }
        Some(out)
    }

    /// Remplace toutes les notes d'un item MIDI, ses pitch bends et ses
    /// pedales legato (`evs`) ; `bend_range` : l'etendue des pitch bends
    /// (demi-tons), annoncee sur chaque canal avant sa premiere note (RPN 0).
    /// Un pas d'annulation nomme `undo` (aucun s'il est vide).
    pub fn set_midi_notes(
        &self,
        guid: &str,
        notes: &[QnNote],
        evs: &[ChanEv],
        bend_range: i32,
        undo: &str,
    ) -> bool {
        type GetCc = unsafe extern "C" fn(
            P,
            i32,
            *mut bool,
            *mut bool,
            *mut f64,
            *mut i32,
            *mut i32,
            *mut i32,
            *mut i32,
        ) -> bool;
        type DelCc = unsafe extern "C" fn(P, i32) -> bool;
        type InsCc = unsafe extern "C" fn(P, bool, bool, f64, i32, i32, i32, i32) -> bool;
        type Count = unsafe extern "C" fn(P, *mut i32, *mut i32, *mut i32) -> i32;
        type Del = unsafe extern "C" fn(P, i32) -> bool;
        type FromQn = unsafe extern "C" fn(P, f64) -> f64;
        type InsNote =
            unsafe extern "C" fn(P, bool, bool, f64, f64, i32, i32, i32, *const bool) -> bool;
        type Sort = unsafe extern "C" fn(P) -> bool;
        type UndoBegin = unsafe extern "C" fn(P);
        type UndoEnd = unsafe extern "C" fn(P, *const c_char, i32);
        type Update = unsafe extern "C" fn();
        let Some(take) = self.midi_take(guid) else {
            return false;
        };
        let (Some(count), Some(del), Some(ppq), Some(ins), Some(sort)) = (
            self.f::<Count>(c"MIDI_CountEvts"),
            self.f::<Del>(c"MIDI_DeleteNote"),
            self.f::<FromQn>(c"MIDI_GetPPQPosFromProjQN"),
            self.f::<InsNote>(c"MIDI_InsertNote"),
            self.f::<Sort>(c"MIDI_Sort"),
        ) else {
            return false;
        };
        let (Some(get_cc), Some(del_cc), Some(ins_cc)) = (
            self.f::<GetCc>(c"MIDI_GetCC"),
            self.f::<DelCc>(c"MIDI_DeleteCC"),
            self.f::<InsCc>(c"MIDI_InsertCC"),
        ) else {
            return false;
        };
        // Sans nom : sans pas d'annulation (un entretien, qu'annuler referait
        // aussitot).
        let (ub, ue) = if undo.is_empty() {
            (None, None)
        } else {
            (
                self.f::<UndoBegin>(c"Undo_BeginBlock2"),
                self.f::<UndoEnd>(c"Undo_EndBlock2"),
            )
        };
        let upd = self.f::<Update>(c"UpdateArrange");
        let label = CString::new(undo).unwrap_or_default();
        // SAFETY: prise MIDI vivante ; appels du SDK sur le fil principal.
        unsafe {
            if let Some(f) = ub {
                f(null_mut());
            }
            let mut n = 0i32;
            count(take, &mut n, null_mut(), null_mut());
            for i in (0..n).rev() {
                del(take, i);
            }
            // Les pitch bends et les CC de la tablature d'avant.
            let mut nc = 0i32;
            count(take, null_mut(), &mut nc, null_mut());
            for i in (0..nc).rev() {
                let (mut s, mut m, mut pos) = (false, false, 0f64);
                let (mut st, mut ch, mut d1, mut d2) = (0i32, 0i32, 0i32, 0i32);
                if get_cc(
                    take, i, &mut s, &mut m, &mut pos, &mut st, &mut ch, &mut d1, &mut d2,
                ) && (st == 0xE0 || (st == 0xB0 && TAB_CCS.contains(&d1)))
                {
                    del_cc(take, i);
                }
            }
            let nosort = true;
            let mut first: [Option<f64>; 16] = [None; 16];
            for nt in notes {
                let a = ppq(take, nt.qn0);
                let b = ppq(take, nt.qn1).max(a + 1.0);
                let ch = nt.chan.clamp(0, 15);
                let f = &mut first[ch as usize];
                *f = Some(f.map_or(a, |x| x.min(a)));
                ins(
                    take,
                    false,
                    false,
                    a,
                    b,
                    ch,
                    nt.pitch.clamp(0, 127),
                    nt.vel.clamp(1, 127),
                    &nosort,
                );
            }
            // L'etendue des pitch bends (RPN 0), un peu avant la premiere note
            // de chaque canal.
            if !evs.is_empty() {
                for (ch, f) in first.iter().enumerate() {
                    let Some(a) = *f else { continue };
                    let at = (a.round() - 8.0).max(0.0);
                    for (k, (cc, v)) in [(101, 0), (100, 0), (6, bend_range.clamp(1, 24)), (38, 0)]
                        .into_iter()
                        .enumerate()
                    {
                        ins_cc(take, false, false, at + k as f64, 0xB0, ch as i32, cc, v);
                    }
                }
            }
            for e in evs {
                let at = (ppq(take, e.qn).round() + e.tick as f64).max(0.0);
                ins_cc(
                    take,
                    false,
                    false,
                    at,
                    e.status,
                    e.chan.clamp(0, 15),
                    e.d1.clamp(0, 127),
                    e.d2.clamp(0, 127),
                );
            }
            sort(take);
            if let Some(f) = ue {
                // 4 = UNDO_STATE_ITEMS.
                f(null_mut(), label.as_ptr(), 4);
            }
            if let Some(f) = upd {
                f();
            }
        }
        true
    }

    /// L'empreinte d'un item MIDI (notes et CC : un bend change compte) :
    /// elle change a chaque modification (dans REAPER ou par nous).
    pub fn midi_hash(&self, guid: &str) -> Option<String> {
        type Hash = unsafe extern "C" fn(P, bool, *mut c_char, i32) -> bool;
        let take = self.midi_take(guid)?;
        let h: Hash = self.f(c"MIDI_GetHash")?;
        let mut buf = vec![0u8; 128];
        // SAFETY: prise vivante, tampon de 128 octets annonce.
        unsafe {
            if !h(take, false, buf.as_mut_ptr() as *mut c_char, 128) {
                return None;
            }
            Some(
                CStr::from_ptr(buf.as_ptr() as *const c_char)
                    .to_string_lossy()
                    .into_owned(),
            )
        }
    }

    /// Le nom de la piste d'un item.
    pub fn item_track_name(&self, guid: &str) -> Option<String> {
        type ItemTrack = unsafe extern "C" fn(P) -> P;
        let item = self.item_of(guid)?;
        let it: ItemTrack = self.f(c"GetMediaItem_Track")?;
        let trs: GetStr = self.f(c"GetSetMediaTrackInfo_String")?;
        // SAFETY: item vivant ; tampon de 512 octets.
        unsafe {
            let tr = it(item);
            if tr.is_null() {
                return None;
            }
            let mut nb = vec![0u8; 512];
            trs(
                tr,
                c"P_NAME".as_ptr(),
                nb.as_mut_ptr() as *mut c_char,
                false,
            );
            Some(
                CStr::from_ptr(nb.as_ptr() as *const c_char)
                    .to_string_lossy()
                    .into_owned(),
            )
        }
    }

    /// Une position en noires vers le temps du projet.
    pub fn qn_to_time(&self, qn: f64) -> f64 {
        type F = unsafe extern "C" fn(P, f64) -> f64;
        match self.f::<F>(c"TimeMap2_QNToTime") {
            // SAFETY: projet nul = courant.
            Some(f) => unsafe { f(null_mut(), qn) },
            None => qn * 60.0 / self.master_tempo(),
        }
    }

    /// Le curseur d'edition, la lecture laissee ou elle est (`seek` faux) ou
    /// emmenee avec lui (`seek` vrai). La vue ne bouge pas.
    pub fn set_edit_cursor_ex(&self, t: f64, seek: bool) {
        type F = unsafe extern "C" fn(f64, bool, bool);
        if let Some(f) = self.f::<F>(c"SetEditCurPos") {
            // SAFETY: fil principal.
            unsafe { f(t.max(0.0), false, seek) };
        }
    }

    /// Le curseur d'edition (la lecture le suit si elle tourne).
    pub fn set_edit_cursor(&self, t: f64) {
        type F = unsafe extern "C" fn(f64, bool, bool);
        if let Some(f) = self.f::<F>(c"SetEditCurPos") {
            // SAFETY: fil principal.
            unsafe { f(t.max(0.0), false, true) };
        }
    }

    // -----------------------------------------------------------------------
    // L'editeur : un item ouvert (MIDI ou audio)
    // -----------------------------------------------------------------------

    /// Ce que l'editeur lit d'un item : sa place, son gain, ses fondus, sa
    /// prise active.
    pub fn item_info(&self, guid: &str) -> Option<ItemInfo> {
        type GetVal = unsafe extern "C" fn(P, *const c_char) -> f64;
        type ActTake = unsafe extern "C" fn(P) -> P;
        type IsMidi = unsafe extern "C" fn(P, bool) -> bool;
        type TrackOf = unsafe extern "C" fn(P) -> P;
        type GetSrc = unsafe extern "C" fn(P) -> P;
        type Section = unsafe extern "C" fn(P, *mut f64, *mut f64, *mut bool) -> bool;
        let item = self.item_of(guid)?;
        let gi: GetVal = self.f(c"GetMediaItemInfo_Value")?;
        let gt: GetVal = self.f(c"GetMediaItemTakeInfo_Value")?;
        let at: ActTake = self.f(c"GetActiveTake")?;
        let im: IsMidi = self.f(c"TakeIsMIDI")?;
        let tr_of: TrackOf = self.f(c"GetMediaItem_Track")?;
        let tks: GetStr = self.f(c"GetSetMediaItemTakeInfo_String")?;
        let trs: GetStr = self.f(c"GetSetMediaTrackInfo_String")?;
        // SAFETY: item vivant ; prise et piste verifiees non nulles ; tampons
        // termines par zero.
        unsafe {
            let take = at(item);
            if take.is_null() {
                return None;
            }
            let mut nb = vec![0u8; 512];
            tks(
                take,
                c"P_NAME".as_ptr(),
                nb.as_mut_ptr() as *mut c_char,
                false,
            );
            let name = CStr::from_ptr(nb.as_ptr() as *const c_char)
                .to_string_lossy()
                .into_owned();
            let tr = tr_of(item);
            let mut tb = vec![0u8; 128];
            if !tr.is_null() {
                trs(tr, c"GUID".as_ptr(), tb.as_mut_ptr() as *mut c_char, false);
            }
            let track = CStr::from_ptr(tb.as_ptr() as *const c_char)
                .to_string_lossy()
                .into_owned();
            let rate = gt(take, c"D_PLAYRATE".as_ptr());
            // Une prise a l'envers est une source « section » retournee.
            let mut reverse = false;
            if let (Some(gs), Some(sec)) = (
                self.f::<GetSrc>(c"GetMediaItemTake_Source"),
                self.f::<Section>(c"PCM_Source_GetSectionInfo"),
            ) {
                let src = gs(take);
                let (mut o, mut l) = (0f64, 0f64);
                if !src.is_null() {
                    sec(src, &mut o, &mut l, &mut reverse);
                }
            }
            Some(ItemInfo {
                pos: gi(item, c"D_POSITION".as_ptr()),
                len: gi(item, c"D_LENGTH".as_ptr()),
                vol: gi(item, c"D_VOL".as_ptr()),
                fade_in: gi(item, c"D_FADEINLEN".as_ptr()),
                fade_out: gi(item, c"D_FADEOUTLEN".as_ptr()),
                name,
                midi: im(take, false),
                pitch: gt(take, c"D_PITCH".as_ptr()),
                rate: if rate > 0.0 { rate } else { 1.0 },
                offs: gt(take, c"D_STARTOFFS".as_ptr()),
                pan: gt(take, c"D_PAN".as_ptr()),
                reverse,
                track,
            })
        }
    }

    /// Toutes les notes d'une prise MIDI, muettes et choisies comprises.
    pub fn ed_notes(&self, guid: &str) -> Option<Vec<EdNote>> {
        type Count = unsafe extern "C" fn(P, *mut i32, *mut i32, *mut i32) -> i32;
        type GetNote = unsafe extern "C" fn(
            P,
            i32,
            *mut bool,
            *mut bool,
            *mut f64,
            *mut f64,
            *mut i32,
            *mut i32,
            *mut i32,
        ) -> bool;
        type ToQn = unsafe extern "C" fn(P, f64) -> f64;
        let take = self.midi_take(guid)?;
        let count: Count = self.f(c"MIDI_CountEvts")?;
        let get: GetNote = self.f(c"MIDI_GetNote")?;
        let qn: ToQn = self.f(c"MIDI_GetProjQNFromPPQPos")?;
        let mut out = Vec::new();
        // SAFETY: prise MIDI vivante ; sorties a nous.
        unsafe {
            let mut n = 0i32;
            count(take, &mut n, null_mut(), null_mut());
            for i in 0..n {
                let (mut s, mut m, mut a, mut b, mut c, mut p, mut v) =
                    (false, false, 0f64, 0f64, 0i32, 0i32, 0i32);
                if get(
                    take, i, &mut s, &mut m, &mut a, &mut b, &mut c, &mut p, &mut v,
                ) {
                    out.push(EdNote {
                        qn0: qn(take, a),
                        qn1: qn(take, b),
                        pitch: p,
                        chan: c,
                        vel: v,
                        sel: s,
                        mute: m,
                    });
                }
            }
        }
        Some(out)
    }

    /// Tous les evenements de canal d'une prise MIDI (CC, pitch bends...),
    /// muets et choisis compris.
    pub fn ed_events(&self, guid: &str) -> Option<Vec<EdEv>> {
        type Count = unsafe extern "C" fn(P, *mut i32, *mut i32, *mut i32) -> i32;
        type GetCc = unsafe extern "C" fn(
            P,
            i32,
            *mut bool,
            *mut bool,
            *mut f64,
            *mut i32,
            *mut i32,
            *mut i32,
            *mut i32,
        ) -> bool;
        type ToQn = unsafe extern "C" fn(P, f64) -> f64;
        let take = self.midi_take(guid)?;
        let count: Count = self.f(c"MIDI_CountEvts")?;
        let get: GetCc = self.f(c"MIDI_GetCC")?;
        let qn: ToQn = self.f(c"MIDI_GetProjQNFromPPQPos")?;
        let mut out = Vec::new();
        // SAFETY: prise MIDI vivante ; sorties a nous.
        unsafe {
            let mut n = 0i32;
            count(take, null_mut(), &mut n, null_mut());
            for i in 0..n {
                let (mut s, mut m, mut pos) = (false, false, 0f64);
                let (mut st, mut ch, mut d1, mut d2) = (0i32, 0i32, 0i32, 0i32);
                if get(
                    take, i, &mut s, &mut m, &mut pos, &mut st, &mut ch, &mut d1, &mut d2,
                ) {
                    out.push(EdEv {
                        qn: qn(take, pos),
                        chan: ch,
                        status: st,
                        d1,
                        d2,
                        sel: s,
                        mute: m,
                    });
                }
            }
        }
        Some(out)
    }

    /// Remplace toutes les notes d'une prise MIDI. Avec `evs`, les pitch
    /// bends et les pedales legato (CC 68) aussi : ils suivent leurs notes ;
    /// les autres CC restent. Un pas d'annulation.
    pub fn set_ed_notes(
        &self,
        guid: &str,
        notes: &[EdNote],
        evs: Option<&[EdEv]>,
        undo: &str,
    ) -> bool {
        type Count = unsafe extern "C" fn(P, *mut i32, *mut i32, *mut i32) -> i32;
        type GetCc = unsafe extern "C" fn(
            P,
            i32,
            *mut bool,
            *mut bool,
            *mut f64,
            *mut i32,
            *mut i32,
            *mut i32,
            *mut i32,
        ) -> bool;
        type DelCc = unsafe extern "C" fn(P, i32) -> bool;
        type InsCc = unsafe extern "C" fn(P, bool, bool, f64, i32, i32, i32, i32) -> bool;
        type Del = unsafe extern "C" fn(P, i32) -> bool;
        type FromQn = unsafe extern "C" fn(P, f64) -> f64;
        type InsNote =
            unsafe extern "C" fn(P, bool, bool, f64, f64, i32, i32, i32, *const bool) -> bool;
        type Sort = unsafe extern "C" fn(P) -> bool;
        type UndoBegin = unsafe extern "C" fn(P);
        type UndoEnd = unsafe extern "C" fn(P, *const c_char, i32);
        type Update = unsafe extern "C" fn();
        let Some(take) = self.midi_take(guid) else {
            return false;
        };
        let (Some(count), Some(del), Some(ppq), Some(ins), Some(sort)) = (
            self.f::<Count>(c"MIDI_CountEvts"),
            self.f::<Del>(c"MIDI_DeleteNote"),
            self.f::<FromQn>(c"MIDI_GetPPQPosFromProjQN"),
            self.f::<InsNote>(c"MIDI_InsertNote"),
            self.f::<Sort>(c"MIDI_Sort"),
        ) else {
            return false;
        };
        let ub = self.f::<UndoBegin>(c"Undo_BeginBlock2");
        let ue = self.f::<UndoEnd>(c"Undo_EndBlock2");
        let upd = self.f::<Update>(c"UpdateArrange");
        let label = CString::new(undo).unwrap_or_default();
        // SAFETY: prise MIDI vivante ; appels du SDK sur le fil principal.
        unsafe {
            if let Some(f) = ub {
                f(null_mut());
            }
            let mut n = 0i32;
            count(take, &mut n, null_mut(), null_mut());
            for i in (0..n).rev() {
                del(take, i);
            }
            let nosort = true;
            for nt in notes {
                let a = ppq(take, nt.qn0);
                let b = ppq(take, nt.qn1).max(a + 1.0);
                ins(
                    take,
                    nt.sel,
                    nt.mute,
                    a,
                    b,
                    nt.chan.clamp(0, 15),
                    nt.pitch.clamp(0, 127),
                    nt.vel.clamp(1, 127),
                    &nosort,
                );
            }
            let cc = (
                self.f::<GetCc>(c"MIDI_GetCC"),
                self.f::<DelCc>(c"MIDI_DeleteCC"),
                self.f::<InsCc>(c"MIDI_InsertCC"),
            );
            if let (Some(evs), (Some(get_cc), Some(del_cc), Some(ins_cc))) = (evs, cc) {
                let mut nc = 0i32;
                count(take, null_mut(), &mut nc, null_mut());
                for i in (0..nc).rev() {
                    let (mut s, mut m, mut pos) = (false, false, 0f64);
                    let (mut st, mut ch, mut d1, mut d2) = (0i32, 0i32, 0i32, 0i32);
                    if get_cc(
                        take, i, &mut s, &mut m, &mut pos, &mut st, &mut ch, &mut d1, &mut d2,
                    ) && (st == 0xE0 || (st == 0xB0 && d1 == 68))
                    {
                        del_cc(take, i);
                    }
                }
                for e in evs {
                    ins_cc(
                        take,
                        e.sel,
                        e.mute,
                        ppq(take, e.qn).round().max(0.0),
                        e.status,
                        e.chan.clamp(0, 15),
                        e.d1.clamp(0, 127),
                        e.d2.clamp(0, 127),
                    );
                }
            }
            sort(take);
            if let Some(f) = ue {
                // 4 = UNDO_STATE_ITEMS.
                f(null_mut(), label.as_ptr(), 4);
            }
            if let Some(f) = upd {
                f();
            }
        }
        true
    }

    /// Les cretes (min, max) de la prise active d'un item de `t0` a `t1`
    /// (temps du projet), en `cols` colonnes ; les canaux confondus.
    pub fn take_peaks(&self, guid: &str, t0: f64, t1: f64, cols: usize) -> Option<Vec<(f32, f32)>> {
        type ActTake = unsafe extern "C" fn(P) -> P;
        type Peaks = unsafe extern "C" fn(P, f64, f64, i32, i32, i32, *mut f64) -> i32;
        type GetSrc = unsafe extern "C" fn(P) -> P;
        type Nch = unsafe extern "C" fn(P) -> i32;
        if cols == 0 || t1 <= t0 {
            return None;
        }
        let item = self.item_of(guid)?;
        let at: ActTake = self.f(c"GetActiveTake")?;
        let pk: Peaks = self.f(c"GetMediaItemTake_Peaks")?;
        let gs: GetSrc = self.f(c"GetMediaItemTake_Source")?;
        let nc: Nch = self.f(c"GetMediaSourceNumChannels")?;
        let cols = cols.min(16384);
        // SAFETY: item vivant ; tampon de 2 x canaux x colonnes doubles.
        unsafe {
            let take = at(item);
            if take.is_null() {
                return None;
            }
            let src = gs(take);
            let nch = if src.is_null() {
                1
            } else {
                nc(src).clamp(1, 2)
            } as usize;
            let rate = cols as f64 / (t1 - t0);
            let mut buf = vec![0f64; nch * cols * 2];
            let r = pk(take, rate, t0, nch as i32, cols as i32, 0, buf.as_mut_ptr());
            let got = (r & 0xFFFFF) as usize;
            if r <= 0 || got == 0 {
                return None;
            }
            let got = got.min(cols);
            let mut out = vec![(0f32, 0f32); cols];
            for (k, o) in out.iter_mut().enumerate().take(got) {
                let mut hi = f64::NEG_INFINITY;
                let mut lo = f64::INFINITY;
                for c in 0..nch {
                    hi = hi.max(buf[k * nch + c]);
                    lo = lo.min(buf[nch * cols + k * nch + c]);
                }
                *o = (lo as f32, hi as f32);
            }
            Some(out)
        }
    }
}

/// Une note d'une prise MIDI, telle que l'editeur la lit et l'ecrit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EdNote {
    pub qn0: f64,
    pub qn1: f64,
    pub pitch: i32,
    pub chan: i32,
    pub vel: i32,
    pub sel: bool,
    pub mute: bool,
}

/// Un evenement de canal d'une prise MIDI (noires du projet) : `status`
/// 0xB0 (CC `d1`, valeur `d2`), 0xE0 (pitch bend, `d1` poids faible)...
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EdEv {
    pub qn: f64,
    pub chan: i32,
    pub status: i32,
    pub d1: i32,
    pub d2: i32,
    pub sel: bool,
    pub mute: bool,
}

/// Ce que l'editeur lit d'un item (temps en secondes du projet).
#[derive(Clone, Debug, PartialEq)]
pub struct ItemInfo {
    pub pos: f64,
    pub len: f64,
    /// Le volume de l'item (lineaire).
    pub vol: f64,
    pub fade_in: f64,
    pub fade_out: f64,
    /// La prise active.
    pub name: String,
    pub midi: bool,
    pub pitch: f64,
    pub rate: f64,
    pub offs: f64,
    /// La prise active : -1 (gauche) .. 1 (droite), et si elle est a
    /// l'envers.
    pub pan: f64,
    pub reverse: bool,
    /// Le GUID de la piste.
    pub track: String,
}
