//! INIT DANS REAPER : la piste montree repart comme a la premiere visite de
//! la WorkStation, en UN pas d'annulation. Ce qui part, ce qui reste, ce qui
//! reprend son defaut, et pourquoi : le tableau de `cp_fxc::init`.
//!
//! L'ORDRE COMPTE :
//! 1. la vue se ferme ; ce qu'elle retient de la piste hors du projet (les
//!    places de PATCH, l'histoire de ROLL...) est mis de cote ([`Kept`]) ;
//! 2. le modele devient celui d'une piste neuve, les cles de la piste se
//!    vident, le plan d'un modele vide relache nos liens ;
//! 3. le pool de ROLL part (les liens des autres effets recales) ;
//! 4. tout lien a nous qui reste (un lien que le modele avait oublie, celui
//!    d'une banque d'avant) se relache, la valeur a sa base ;
//! 5. les effets internes qui ne servent plus partent : le JSFX Shapes, le
//!    JSFX Notes, la banque d'avant, le Mod Mix ;
//! 6. ce qui reste reprend ses defauts, APRES les liens (un lien relache
//!    remet sa base) : CP Source (ses sons par une boite `NONE`), le
//!    sequenceur, le clavier, le bridge ;
//! 7. la table de CP Source se refait (vide), le moteur du pad aussi, l'etat
//!    s'ecrit dans la piste ; le pas d'annulation se ferme.
//!
//! CE QUE CTRL+Z REND : tout ce que la piste porte, REAPER l'annule (ses
//! cles, sa chaine, l'etat de chaque effet : les points des formes, les
//! patterns, le son et la table de CP Source). Ce que la vue retient hors du
//! projet est garde en memoire ([`InitUndo`]) : quand l'etat de la piste
//! quitte, sans nous, celui qu'Init a ecrit (une annulation), il revient ;
//! quand il y retourne (un retablissement), il repart. Un geste fait apres
//! Init l'oublie (plus rien a retablir).

use std::collections::BTreeMap;

use cp_fxc::init;
use cp_fxc::model::{Pad, Track};
use cp_fxc::mods::TrackMods;
use cp_fxc::rollall::History;
use cp_fxc::rollkind::RollSets;
use cp_fxc::slots::{FxKind, bridge, kbd, keys, seq};
use cp_fxc::srcmod::TRACK_KEY as SRCMOD_KEY;
use cp_fxcview::View;
use cp_fxcview::patch::Places;
use cp_shape::Shape;
use cp_source::{LAYERS, mailbox};
use cp_sys::fxc::Tk;

use crate::App;
use crate::fxc_sync::{JS_BRIDGE, JS_KEYS, JS_SEQ, own_sliders};

/// Ce que la vue retient d'une piste hors du projet, mis de cote par Init.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Kept {
    /// PATCH : ses places tirees, ses parametres montres.
    pub pos: Option<Places>,
    pub exposed: Option<Vec<String>>,
    /// L'histoire de ROLL de la piste.
    pub hist: Option<History>,
    /// La voie ouverte de son sequenceur (GUID du sequenceur, voie).
    pub lane: Option<(String, u8)>,
    /// Les effets retires qui etaient replies.
    pub folded: Vec<String>,
    /// Le device choisi.
    pub dev: Option<String>,
    /// Les reglages de ROLL (ses trois caracteres), s'il y avait touche.
    pub roll: Option<RollSets>,
}

impl Kept {
    /// Le plus recent garde ce qu'il a ; ce qu'il n'a pas vient de l'ancien
    /// (un Init refait n'a plus rien a oublier : Ctrl+Z rend celui d'avant
    /// le premier).
    fn or(self, old: Kept) -> Kept {
        let mut folded = self.folded;
        for g in old.folded {
            if !folded.contains(&g) {
                folded.push(g);
            }
        }
        Kept {
            pos: self.pos.or(old.pos),
            exposed: self.exposed.or(old.exposed),
            hist: self.hist.or(old.hist),
            lane: self.lane.or(old.lane),
            folded,
            dev: self.dev.or(old.dev),
            roll: self.roll.or(old.roll),
        }
    }
}

/// L'Init qu'une annulation peut defaire (une piste, le dernier).
pub(crate) struct InitUndo {
    pub guid: String,
    /// L'etat qu'Init a ecrit dans la piste.
    pub after: String,
    /// Annule (un retablissement le refait).
    pub undone: bool,
    pub kept: Kept,
}

/// Retire de la vue ce qu'elle retient de la piste `guid` : PATCH, son
/// histoire de ROLL, la voie ouverte de son sequenceur (`seq`), les replis
/// des effets qui partent (`gone`), le device choisi.
pub(crate) fn forget(
    v: &mut View,
    hist: &mut BTreeMap<String, History>,
    guid: &str,
    seq: Option<&str>,
    gone: &[String],
) -> Kept {
    let (pos, exposed) = v.patch.take_track(guid);
    let lane = seq.and_then(|g| {
        let i = v.seq_focus.iter().position(|(k, _)| k == g)?;
        Some(v.seq_focus.remove(i))
    });
    let folded = gone
        .iter()
        .filter(|g| v.folded.remove(*g))
        .cloned()
        .collect();
    v.mark_full();
    Kept {
        pos,
        exposed,
        hist: hist.remove(guid),
        lane,
        folded,
        dev: v.dev.sel.take(),
        roll: None,
    }
}

/// Rend a la vue ce que [`forget`] avait retire.
pub(crate) fn restore(v: &mut View, hist: &mut BTreeMap<String, History>, guid: &str, k: &Kept) {
    v.patch.give_track(guid, k.pos.clone(), k.exposed.clone());
    if let Some(l) = &k.lane {
        v.seq_focus.retain(|(g, _)| *g != l.0);
        v.seq_focus.push(l.clone());
    }
    v.folded.extend(k.folded.iter().cloned());
    if k.dev.is_some() {
        v.dev.sel = k.dev.clone();
    }
    if let Some(h) = &k.hist {
        hist.insert(guid.to_string(), h.clone());
    }
    v.mark_full();
}

impl App {
    /// INIT (voir le module) : la piste montree comme a la premiere visite.
    pub(crate) fn fxc_init(&mut self) {
        if !crate::gtab::selftest()
            && !self.fxc_confirm("Init this track? (Undo restores it all)", "Init", true)
        {
            return;
        }
        let Some(t) = self.fxc.tk.filter(|&t| self.r.xc_guid(t).is_some()) else {
            return;
        };
        let r = self.r;
        let guid = self.fxc.guid.clone();
        self.fxc_keyboard_release();
        // Une capture du pad en cours se ferme (comme en quittant la piste).
        self.fxc_capture_end();
        self.fxc.capture = Default::default();
        // 1. La vue. Le pool de ROLL : les effets de l'utilisateur hors de
        //    DETACHED (ceux qui partent), lus sur la chaine telle qu'elle est.
        self.fxc_scan_chain();
        let detached: Vec<String> = self
            .fxc
            .rows
            .iter()
            .filter(|x| x.detached)
            .map(|x| x.guid.clone())
            .collect();
        let gone = cp_fxc::roll::pool_fx(&self.fxc.chain, &detached);
        let seq_guid = self
            .fxc
            .chain
            .find(FxKind::Seq)
            .map(|i| self.fxc.chain.fx[i].guid.clone());
        let old = self
            .fxc
            .init_undo
            .take()
            .filter(|u| u.guid == guid && !u.undone);
        let mut kept = forget(
            &mut self.fxc.view,
            &mut self.fxc.hist,
            &guid,
            seq_guid.as_deref(),
            &gone,
        );
        kept.roll = self.fxc_init_roll();
        let kept = match old {
            Some(o) => kept.or(o.kept),
            None => kept,
        };
        self.fxc.view.shut();
        self.fxc.prefs_dirty = true;

        r.xc_undo_begin();
        // 2. Le modele d'une piste neuve ; les cles de la piste ; nos liens.
        self.fxc.t = Track::default();
        self.fxc.own = TrackMods::default();
        self.fxc.pad_target = None;
        self.fxc.preset = None;
        self.fxc.preset_modified = false;
        self.fxc.morph = 0.0;
        self.fxc.eng_cache.clear();
        self.fxc.shape_migrate = false;
        self.fxc.srcmod_full_said = false;
        for k in init::CLEARED_KEYS {
            if r.xc_track_ext(t, k).is_some_and(|v| !v.is_empty()) {
                r.xc_set_track_ext(t, k, "");
            }
        }
        self.fxc_apply();
        // 3. Le pool de ROLL.
        let snap = self.fxc_snapshot_links(t);
        for i in (0..r.xc_fx_count(t)).rev() {
            if r.xc_fx_guid(t, i).is_some_and(|g| gone.contains(&g)) {
                r.xc_fx_delete(t, i);
            }
        }
        self.fxc_repair_links(t, &snap);
        self.fxc_scan_chain();
        // 4. Chaque lien a nous qui reste.
        self.fxc_init_release(t);
        // 5. Les effets internes qui ne servent plus.
        self.fxc_init_shapes(t);
        self.fxc_init_notes(t);
        self.fxc_retire_old_bank(t);
        self.fxc_apply();
        for _ in 0..4 {
            if !self.fxc_restructure() {
                break;
            }
            self.fxc_apply();
        }
        // 6. Les defauts de ce qui reste.
        self.fxc_init_source(t);
        self.fxc_init_seq(t);
        self.fxc_init_keys(t);
        self.fxc_init_bridge(t);
        for (key, list) in [
            (keys::LAST, self.fxc_last_of(t)),
            (keys::PIN, self.fxc_pinned_here(t)),
        ] {
            let alive: Vec<String> = list
                .iter()
                .filter(|g| r.xc_fx_index(t, g).is_some())
                .cloned()
                .collect();
            if alive.len() != list.len() {
                r.xc_set_track_ext(t, key, &alive.join(" "));
            }
        }
        // 7. La table de CP Source (vide), le moteur du pad, l'etat.
        self.fxc.srcmod_dirty = true;
        self.fxc_apply();
        self.fxc_push_engine();
        self.fxc_save_now();
        r.xc_undo_end("WorkStation: Init");

        self.fxc_read_values(true);
        self.own_load();
        self.mods_refresh_rows();
        self.fxc_amp_read();
        self.fxc.init_undo = Some(InitUndo {
            guid,
            after: self.fxc.last_saved.clone(),
            undone: false,
            kept,
        });
        self.fxc_count("init");
        self.fxc_changed();
        self.fxc.view.mark_full();
    }

    /// Les trois caracteres de ROLL comme au premier jour ; rend les siens,
    /// s'ils ne l'etaient pas.
    fn fxc_init_roll(&mut self) -> Option<RollSets> {
        let fresh = self.fxc.roll.fresh();
        (fresh != self.fxc.roll).then(|| std::mem::replace(&mut self.fxc.roll, fresh))
    }

    /// Relache chaque lien a nous de la piste (la valeur a sa base). Rend
    /// leur nombre.
    fn fxc_init_release(&mut self, t: Tk) -> usize {
        let r = self.r;
        let mut n = 0;
        for fx in 0..r.xc_fx_count(t) {
            for p in 0..r.xc_param_count(t, fx) {
                let c = self.fxc_cur(t, fx, p);
                if self.fxc_owned(&c) {
                    self.fxc_release(t, fx, p, true);
                    n += 1;
                }
            }
        }
        self.fxc.linked.clear();
        self.fxc.seen_base.clear();
        if n > 0 {
            self.fxc_count("init_release");
        }
        n
    }

    /// Le JSFX Shapes part avec les formes ; une automation le garde : ses
    /// slots allumes s'eteignent, a leur forme neuve.
    fn fxc_init_shapes(&mut self, t: Tk) {
        let Some(fx) = self.fxc.chain.find(FxKind::Shapes) else {
            return;
        };
        if self.fxc_retire(fx).is_ok() {
            self.fxc.shapes = None;
            self.fxc.heads.clear();
            return;
        }
        let Some(fx) = self.fxc.chain.find(FxKind::Shapes) else {
            return;
        };
        for n in self.shapes_lit(t, fx) {
            self.shape_put(t, fx, n as usize, &Shape::default(), true, Some(false));
        }
        self.fxc_read_shapes(true);
    }

    /// Le JSFX Notes part (ses sources de note ne sont plus a la piste) ;
    /// une automation le garde : ses sources reprennent leurs defauts.
    fn fxc_init_notes(&mut self, t: Tk) {
        let Some(fx) = self.fxc.chain.find(FxKind::Notes) else {
            return;
        };
        if self.fxc_retire(fx).is_ok() {
            self.fxc.notes = None;
            return;
        }
        let r = self.r;
        if let Some(fx) = self.fxc.chain.find(FxKind::Notes) {
            for (p, v) in init::notes_writes(&|p| r.xc_get_raw(t, fx, p).0) {
                r.xc_set_raw(t, fx, p, v);
            }
        }
    }

    /// CP Source a sa naissance : allumee, ses reglages a leur defaut, ses
    /// sons retires (une boite `NONE` pour chaque couche qui en a un). Sans
    /// CP Source, la table qu'elle tenait s'oublie.
    fn fxc_init_source(&mut self, t: Tk) {
        let r = self.r;
        let Some(fx) = self.fxc.chain.find(FxKind::Source) else {
            if r.xc_track_ext(t, SRCMOD_KEY).is_some_and(|v| !v.is_empty()) {
                r.xc_set_track_ext(t, SRCMOD_KEY, "");
            }
            self.fxc.srcmod_text = None;
            return;
        };
        if !r.xc_fx_enabled(t, fx) {
            r.xc_fx_set_enabled(t, fx, true);
        }
        // Tous ecrits, meme ceux qui semblent deja a leur defaut : un reglage
        // de plugin CLAP ecrit a l'instant (un lien relache vient de remettre
        // sa base) se relit encore a son ancienne valeur. La meme valeur
        // ecrite ne change rien (un Init refait non plus).
        for (p, v) in init::source_defaults() {
            if crate::fxc_source::source_knows(&r, t, fx, p) {
                r.xc_set(t, fx, p, v);
            }
        }
        let sounding: Vec<usize> = (0..LAYERS)
            .filter(|&l| {
                let name = r.xc_format(t, fx, mailbox::PARAMS[l]);
                !name.is_empty() && name != "-"
            })
            .collect();
        if sounding.is_empty() {
            return;
        }
        let cur = mailbox::PARAMS
            .iter()
            .map(|&i| mailbox::slot_of(r.xc_get(t, fx, i)))
            .max()
            .unwrap_or(0);
        let n = mailbox::next(cur);
        let written = std::fs::create_dir_all(mailbox::dir())
            .and_then(|_| std::fs::write(mailbox::path(n), mailbox::NONE));
        if written.is_err() {
            self.host
                .error("CP Source : boite aux lettres d'Init non ecrite (les sons restent)");
            return;
        }
        for l in sounding {
            r.xc_set(t, fx, mailbox::PARAMS[l], mailbox::value_of(n));
        }
        self.fxc_count("init_sounds");
    }

    /// Le sequenceur a ses defauts : allume, ses curseurs, un seul pattern
    /// (la demande « tout effacer » s'il en faut).
    fn fxc_init_seq(&mut self, t: Tk) {
        let Some(fx) = self.fxc.chain.find(FxKind::Seq) else {
            return;
        };
        let r = self.r;
        if !r.xc_fx_enabled(t, fx) {
            r.xc_fx_set_enabled(t, fx, true);
        }
        for (p, v) in init::seq_writes(own_sliders(JS_SEQ), &|p| r.xc_get_raw(t, fx, p).0) {
            r.xc_set_raw(t, fx, p, v);
        }
        let pat = r.xc_get_raw(t, fx, seq::PAT).0;
        let mask = r.xc_get_raw(t, fx, seq::MASK).0;
        // Le rythme en coups n'a pas de curseur a remettre.
        if init::seq_reset_patterns(pat, mask) || self.fxc.chords.rhythm.is_some() {
            self.fxc_seq_request(seq::OP_RESET, 0);
        }
        self.fxc_refresh_js(FxKind::Seq);
    }

    /// Le clavier a ses defauts, la porte d'abord (une autre hauteur sous
    /// une porte tenue serait une note).
    fn fxc_init_keys(&mut self, t: Tk) {
        let Some(fx) = self.fxc.chain.find(FxKind::Keys) else {
            return;
        };
        let r = self.r;
        let mut w = init::slider_writes(own_sliders(JS_KEYS), &|_| false, &|p| {
            r.xc_get_raw(t, fx, p).0
        });
        w.sort_by_key(|(p, _)| *p != kbd::GATE);
        for (p, v) in w {
            r.xc_set_raw(t, fx, p, v);
        }
    }

    /// Le bridge : les macros a leur defaut, le pad au centre.
    fn fxc_init_bridge(&mut self, t: Tk) {
        let Some(b) = self.fxc.chain.find(FxKind::Bridge) else {
            return;
        };
        let r = self.r;
        for (p, v) in init::macro_writes(own_sliders(JS_BRIDGE), &|p| r.xc_get_raw(t, b, p).0) {
            r.xc_set_raw(t, b, p, v);
        }
        let d = Pad::default();
        for (p, v) in [(bridge::X_POS, d.x), (bridge::Y_POS, d.y)] {
            if (r.xc_get_raw(t, b, p).0 - v).abs() > 1e-9 {
                r.xc_set_raw(t, b, p, v);
            }
        }
    }

    /// L'etat de la piste montree vient de changer sans nous (`state` : le
    /// nouveau) : un Init annule rend a la vue ce qu'il avait oublie, un
    /// Init retabli l'oublie de nouveau.
    pub(crate) fn fxc_init_follow(&mut self, state: &str) {
        let guid = self.fxc.guid.clone();
        let Some(u) = self.fxc.init_undo.as_mut().filter(|u| u.guid == guid) else {
            return;
        };
        let back = state != u.after;
        if back == u.undone {
            return;
        }
        u.undone = back;
        let k = u.kept.clone();
        if back {
            restore(&mut self.fxc.view, &mut self.fxc.hist, &guid, &k);
            if let Some(s) = &k.roll {
                self.fxc.roll = s.clone();
            }
            self.fxc_count("init_undone");
        } else {
            let seq = k.lane.as_ref().map(|l| l.0.clone());
            forget(
                &mut self.fxc.view,
                &mut self.fxc.hist,
                &guid,
                seq.as_deref(),
                &k.folded,
            );
            self.fxc_init_roll();
        }
        self.fxc.prefs_dirty = true;
    }

    /// Un nouvel etat ecrit par nous (un geste) : l'Init de cette piste ne
    /// se retablira plus.
    pub(crate) fn fxc_init_forget_undo(&mut self, guid: &str) {
        if self.fxc.init_undo.as_ref().is_some_and(|u| u.guid == guid) {
            self.fxc.init_undo = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cp_fxc::rollall::Snap;

    fn snap(n: f64) -> Snap {
        Snap {
            vals: [("src:13".to_string(), n)].into_iter().collect(),
            model: String::new(),
            shapes: BTreeMap::new(),
            order: Vec::new(),
            bypassed: Vec::new(),
        }
    }

    /// Ce que la vue retient de la piste part, celui des autres pistes
    /// reste ; ce qui est rendu est exactement ce qui etait la.
    #[test]
    fn init_forgets_the_track_in_the_view_and_undo_gives_it_back() {
        let mut v = View::new();
        let mut hist: BTreeMap<String, History> = BTreeMap::new();
        v.patch.track = "{T1}".into();
        v.patch.place("src", 10.0, 232.0);
        v.patch.expose("{FX}#3");
        v.patch.track = "{T2}".into();
        v.patch.place("src", 1.0, 2.0);
        v.patch.track = "{T1}".into();
        v.seq_focus = vec![("{SEQ1}".into(), 2), ("{SEQ2}".into(), 4)];
        v.folded.insert("{FX}".into());
        v.folded.insert("{KEPT}".into());
        v.dev.sel = Some("{FX}".into());
        hist.entry("{T1}".into()).or_default().push(None, snap(0.2));
        hist.entry("{T2}".into()).or_default().push(None, snap(0.7));
        let (pos0, exp0) = (v.patch.pos.clone(), v.patch.exposed.clone());
        let (focus0, folded0, hist0) = (v.seq_focus.clone(), v.folded.clone(), hist.clone());

        let k = forget(&mut v, &mut hist, "{T1}", Some("{SEQ1}"), &["{FX}".into()]);
        assert!(v.patch.positions().is_empty() && v.patch.exposed_keys().is_empty());
        assert_eq!(v.patch.pos.len(), 1);
        assert_eq!(v.seq_focus, vec![("{SEQ2}".to_string(), 4)]);
        assert!(!v.folded.contains("{FX}") && v.folded.contains("{KEPT}"));
        assert!(v.dev.sel.is_none());
        assert!(!hist.contains_key("{T1}") && hist.contains_key("{T2}"));
        assert_eq!(k.lane, Some(("{SEQ1}".to_string(), 2)));
        assert_eq!(k.folded, vec!["{FX}".to_string()]);

        // Un Init refait n'a plus rien a oublier : il garde le premier.
        let again = forget(&mut v, &mut hist, "{T1}", Some("{SEQ1}"), &[]);
        assert_eq!(again, Kept::default());
        let k = again.or(k);

        restore(&mut v, &mut hist, "{T1}", &k);
        let sorted = |mut l: Vec<(String, Places)>| {
            l.sort_by(|a, b| a.0.cmp(&b.0));
            l
        };
        assert_eq!(sorted(v.patch.pos.clone()), sorted(pos0));
        assert_eq!(v.patch.exposed, exp0);
        let mut f = v.seq_focus.clone();
        let mut f0 = focus0;
        f.sort();
        f0.sort();
        assert_eq!(f, f0);
        assert_eq!(v.folded, folded0);
        assert_eq!(v.dev.sel.as_deref(), Some("{FX}"));
        assert_eq!(hist, hist0);
    }

    /// Les curseurs de nos JSFX qu'Init remet : le sequenceur (ses
    /// internes jamais), le clavier, les macros du bridge ; une piste deja
    /// neuve ne recoit rien.
    #[test]
    fn our_jsfx_go_back_to_the_defaults_written_in_their_text() {
        let seq_sl = own_sliders(JS_SEQ);
        assert_eq!(seq_sl.len(), 256);
        let def = |sl: &[cp_fxc::jsfx::Slider], p: usize| sl[p].def;
        assert!(init::seq_writes(seq_sl, &|p| def(seq_sl, p)).is_empty());
        // Un pattern joue : une longueur, un pas, la gamme.
        let played = |p: usize| match p {
            36 => 8.0,
            42 => 5.0,
            7 => 9.0,
            _ => def(seq_sl, p),
        };
        let w = init::seq_writes(seq_sl, &played);
        assert_eq!(w, vec![(7, 2.0), (36, 16.0), (42, 0.0)]);
        // Le pattern courant, son masque, la demande : jamais ecrits.
        let w = init::seq_writes(seq_sl, &|p| def(seq_sl, p) + 1.0);
        for p in [seq::PAT, seq::MASK, seq::REQ] {
            assert!(!w.iter().any(|(k, _)| *k == p), "{p}");
        }
        // Le clavier : le canal 1, la porte fermee.
        let keys = own_sliders(JS_KEYS);
        assert_eq!(keys.len(), kbd::COUNT);
        let w = init::slider_writes(keys, &|_| false, &|p| match p {
            kbd::CHAN => 5.0,
            kbd::GATE => 1.0,
            _ => def(keys, p),
        });
        assert_eq!(w, vec![(kbd::GATE, 0.0), (kbd::CHAN, 1.0)]);
        // Les macros du bridge : a zero, rien d'autre.
        let br = own_sliders(JS_BRIDGE);
        let w = init::macro_writes(br, &|p| def(br, p) + 0.25);
        assert_eq!(w.len(), 8);
        assert!(
            w.iter()
                .all(|(p, v)| (bridge::MACRO_IN..bridge::MACRO_IN + 8).contains(p) && *v == 0.0)
        );
    }
}
