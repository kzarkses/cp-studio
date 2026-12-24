//! LES LOTS D'EFFETS dans REAPER (le modele : `cp_fxc::batch` ; la maquette
//! `FxBatch.dc.html`) : poser un lot au bout de la chaine, l'echanger contre
//! un autre, garder, revenir.
//!
//! - UN LOT = UN PAS D'ANNULATION ([`App::fxc_batch_make`], le seul qui
//!   touche la chaine). Ctrl+Z rend les effets d'avant ; le lot montre suit
//!   ce que la chaine dit ([`App::fxc_batch_show`], a chaque relecture).
//! - Sans trou ni claquement : les nouveaux arrivent contournes, se reglent,
//!   puis les anciens s'eteignent PENDANT que les nouveaux s'allument
//!   (`fxc_soft`), et seulement alors les anciens partent.
//! - Un effet qui quitte la chaine laisse son etat a l'histoire : ses
//!   valeurs, ses liens, ce que ROLL sait de lui. Il revient tel quel, sous
//!   un GUID neuf.
//! - L'oreille de ROLL ecoute aussi : la Source joue et la piste se tait, les
//!   boutons du lot se retirent, deux fois, puis reviennent a leurs valeurs
//!   de depart ([`App::fxc_batch_quiet`]).
//! - LE CARACTERE DE ROLL choisit la reserve : ce que la liste montre et que
//!   leurs marques lui laissent (`crate::fxquick::kinds_of`) ; la moitie du
//!   lot au moins fait sa couleur.
//! - ROLL peut poser un lot avec ses boutons (« + 4 FX »), dans son pas
//!   d'annulation ([`App::fxc_batch_with_roll`]) ; son histoire le ramene
//!   ([`App::fxc_batch_back`]).

use cp_fxc::batch::{self, Batches, Pick, Slot, State, Tile};
use cp_fxc::model::{pkey, split_pkey};
use cp_fxc::rollall::{self, Op};
use cp_fxc::rollkind::KINDS;
use cp_fxcview::{batch as bar, rollui};
use cp_sys::fxc::Tk;
use cp_sys::ui::MenuEntry;
use cp_ui::pop::{BatchOut, Glyph, QuickBatch, QuickTile};

use crate::App;
use crate::fxc_roll::RollWatch;

const UNDO: &str = "WorkStation: batch of FX";
const UNDO_BACK: &str = "WorkStation: back to a batch";
const UNDO_DROP: &str = "WorkStation: remove the batch";

/// Ce qu'un lot veut dans la chaine, dans l'ordre.
pub(crate) enum Want {
    /// Un effet de l'histoire : la, il reste ; parti, il revient.
    Known(Tile),
    New(Pick, bool),
}

/// Ou le lot fait entre dans l'histoire.
#[derive(Clone, Copy)]
enum Into {
    Push,
    /// Le lot present, change.
    Set,
    /// Un lot de l'histoire.
    Go(usize),
}

impl App {
    /// Les GUID de la chaine, lus dans REAPER.
    pub(crate) fn batch_chain(&self, t: Tk) -> Vec<String> {
        (0..self.r.xc_fx_count(t))
            .map(|i| self.r.xc_fx_guid(t, i).unwrap_or_default())
            .collect()
    }

    fn batch_seen(&self) -> Vec<String> {
        self.fxc.chain.fx.iter().map(|f| f.guid.clone()).collect()
    }

    /// Le lot present, ses effets et leurs GUID.
    pub(crate) fn batch_live(&self) -> Vec<(Tile, String)> {
        let chain = self.batch_seen();
        let b = self.fxc.batches.get(&self.fxc.guid);
        b.map(|b| {
            let l = b.live(&chain).into_iter();
            l.map(|(t, g)| (t, g.clone())).collect()
        })
        .unwrap_or_default()
    }

    /// La chaine vient d'etre relue : quel lot est la, quelles rangees sont
    /// ses tuiles ; le menu d'ajout ouvert suit.
    pub(crate) fn fxc_batch_show(&mut self) {
        let chain = self.batch_seen();
        let mut at = (None, 0);
        for r in &mut self.fxc.rows {
            r.tile = None;
        }
        if let Some(b) = self.fxc.batches.get_mut(&self.fxc.guid) {
            b.sync(&chain);
            let live = b.live(&chain);
            at = ((!live.is_empty()).then_some(b.at()), b.len());
            for r in &mut self.fxc.rows {
                r.tile = live.iter().find(|l| *l.1 == r.guid).map(|l| l.0.lock);
            }
        }
        if at != self.fxc.batch_at {
            self.fxc.batch_at = at;
            self.fxc.view.mark();
        }
        if self.fxc.view.pop.as_ref().is_some_and(|p| p.is_quick()) {
            let ui = self.fxc_batch_ui();
            if let Some(p) = &mut self.fxc.view.pop {
                p.set_batch(Some(ui));
            }
            self.fxc.view.mark();
        }
    }

    /// L'etat des lots pour le menu d'ajout.
    pub(crate) fn fxc_batch_ui(&self) -> QuickBatch {
        let tiles = self
            .batch_live()
            .into_iter()
            .map(|(t, g)| {
                let name = self
                    .fxc
                    .batches
                    .get(&self.fxc.guid)
                    .and_then(|b| b.fx(t.uid))
                    .map_or("", |f| f.pick.name.as_str());
                let p = self.fxb.cat.plugins.iter().find(|p| p.name == name);
                QuickTile {
                    uid: t.uid,
                    name: p.map_or(name, |p| p.label.as_str()).to_string(),
                    glyph: p.map_or(Glyph::Plug, crate::fxquick::glyph_of),
                    ours: p.is_some_and(|p| p.house.is_some()),
                    lock: t.lock,
                    bars: self.batch_bars(&g),
                }
            })
            .collect();
        let (at, of) = self.fxc.batch_at;
        QuickBatch {
            kind: self.fxc.roll.kind().index() as u8,
            count: self.fxc.roll.batch as u8,
            knobs: self.fxc.roll.batch_knobs,
            tiles,
            at,
            of,
        }
    }

    /// Les quatre premiers boutons d'un effet, en barres.
    fn batch_bars(&self, g: &str) -> Vec<f32> {
        let (Some(t), Some(r)) = (self.fxc_t(), self.fxc.rows.iter().find(|r| r.guid == g)) else {
            return Vec::new();
        };
        let Some(fx) = self.r.xc_fx_index(t, g) else {
            return Vec::new();
        };
        let first: Vec<usize> = match cp_fxcview::device::house_kind(r) {
            Some(k) => k.spec().knobs.iter().map(|k| k.p).collect(),
            None => r.params.iter().map(|p| p.index).collect(),
        };
        first
            .into_iter()
            .take(4)
            .map(|p| match self.fxc.t.params.get(&pkey(g, p)) {
                Some(s) if s.sel => s.base as f32,
                _ => self.r.xc_get(t, fx, p) as f32,
            })
            .collect()
    }

    // -----------------------------------------------------------------------
    // Les gestes
    // -----------------------------------------------------------------------

    /// Un geste du menu d'ajout (il reste ouvert).
    pub(crate) fn fxc_batch_out(&mut self, b: BatchOut) {
        match b {
            BatchOut::Roll(ids) => {
                self.batch_pool(&ids);
                self.fxc_batch_roll();
            }
            BatchOut::One(uid, ids) => {
                self.batch_pool(&ids);
                self.fxc_batch_one(uid);
            }
            BatchOut::Into(id) => self.fxc_batch_into(id),
            BatchOut::Lock(uid) => self.fxc_batch_lock(uid),
            BatchOut::Remove(uid) => {
                if let Some((_, g)) = self.batch_live().into_iter().find(|t| t.0.uid == uid) {
                    self.fxc_fx_verb(&g, 6);
                }
            }
            BatchOut::Kind(k) => {
                if let Some(k) = KINDS.get(k as usize) {
                    self.fxc_roll_op(&Op::Kind(*k));
                    self.fxc_batch_show();
                }
            }
            BatchOut::Count(n) => {
                self.fxc.roll.batch = (n as usize).clamp(1, batch::MAX);
                self.fxc.prefs_dirty = true;
                self.fxc.view.mark();
            }
            BatchOut::Knobs(on) => {
                self.fxc.roll.batch_knobs = on;
                self.fxc.prefs_dirty = true;
            }
            BatchOut::Go(d) => self.fxc_batch_go(d),
            BatchOut::Drop => self.fxc_batch_drop(),
            BatchOut::Keep => self.fxc_batch_keep(),
        }
    }

    /// Un geste de la barre de la chaine.
    pub(crate) fn fxc_batch_bar(&mut self, k: u8) {
        match k {
            bar::ROLL => self.fxc_batch_roll(),
            bar::PREV => self.fxc_batch_go(-1),
            bar::NEXT => self.fxc_batch_go(1),
            _ => self.fxc_batch_keep(),
        }
    }

    /// Un verbe d'une tuile, dans la chaine.
    pub(crate) fn fxc_batch_tile(&mut self, g: &str, k: u8) {
        let Some((t, _)) = self.batch_live().into_iter().find(|t| t.1 == g) else {
            return;
        };
        match k {
            0 => self.fxc_batch_lock(t.uid),
            _ => self.fxc_batch_one(t.uid),
        }
    }

    /// Le menu du de : combien, le caractere, leurs boutons, l'histoire.
    pub(crate) fn fxc_batch_menu(&mut self, x: f32, y: f32) {
        let n = self.fxc.roll.batch;
        let mut e: Vec<MenuEntry> = (1..=batch::MAX)
            .map(|k| {
                let s = if k == 1 { "" } else { "s" };
                MenuEntry::check(k as u32, format!("{k} effect{s}"), k == n)
            })
            .collect();
        e.push(MenuEntry::Sep);
        let kind = self.fxc.roll.kind();
        e.extend(KINDS.map(|k| MenuEntry::check(30 + k.index() as u32, k.label(), k == kind)));
        e.push(MenuEntry::Sep);
        e.push(MenuEntry::check(
            20,
            "Roll their knobs",
            self.fxc.roll.batch_knobs,
        ));
        e.push(MenuEntry::item(21, "Draw from our effects"));
        if self.fxc.batch_at.1 > 0 {
            e.push(MenuEntry::Sep);
            e.push(MenuEntry::item(22, "Keep this batch"));
            e.push(MenuEntry::item(23, "Remove this batch"));
        }
        match self.fxc_popup(x, y, &e) {
            k @ 1..=8 => self.fxc_batch_out(BatchOut::Count(k as u8)),
            20 => self.fxc_batch_out(BatchOut::Knobs(!self.fxc.roll.batch_knobs)),
            21 => self.fxc.batch_pool.clear(),
            22 => self.fxc_batch_keep(),
            23 => self.fxc_batch_drop(),
            k @ 30..=32 => self.fxc_batch_out(BatchOut::Kind((k - 30) as u8)),
            _ => {}
        }
    }

    /// Ce que le menu montrait devient la reserve (la barre de la chaine y
    /// pioche aussi).
    fn batch_pool(&mut self, ids: &[u32]) {
        let cat = &self.fxb.cat;
        self.fxc.batch_pool = ids
            .iter()
            .filter_map(|&id| crate::fxquick::quick_plugin(cat, id))
            .map(|i| cat.plugins[i].name.clone())
            .collect();
    }

    /// La reserve du tirage : la derniere, sinon les notres ; dedans, ceux que
    /// le caractere de ROLL peut tirer.
    fn batch_picks(&mut self) -> Vec<Pick> {
        self.fxb_load();
        let names: std::collections::HashSet<&str> =
            self.fxc.batch_pool.iter().map(String::as_str).collect();
        let kind = self.fxc.roll.kind();
        let st = &self.fxb.st;
        self.fxb
            .cat
            .plugins
            .iter()
            .filter(|p| match names.is_empty() {
                true => p.house.is_some(),
                false => names.contains(p.name.as_str()),
            })
            .filter(|p| crate::fxquick::kinds_of(st, p) & kind.bit() != 0)
            .filter_map(|p| crate::fxquick::batch_pick(st, p, kind))
            .collect()
    }

    /// UN LOT NEUF : il remplace celui qui est la, sauf les effets gardes.
    pub(crate) fn fxc_batch_roll(&mut self) {
        if self.fxc_t().is_none() {
            return;
        }
        match self.batch_want() {
            Ok(want) => {
                self.fxc_batch_make(want, Into::Push, UNDO);
                self.fxc_count("batch");
            }
            Err(why) => self.fxc_say(why),
        }
    }

    /// Le lot qu'un tirage veut ; sinon, pourquoi il n'y a rien de neuf.
    pub(crate) fn batch_want(&mut self) -> Result<Vec<Want>, String> {
        let pool = self.batch_picks();
        let was: Vec<Tile> = self.batch_live().into_iter().map(|t| t.0).collect();
        let n = self.fxc.roll.batch;
        let none = Batches::default();
        let b = self.fxc.batches.get(&self.fxc.guid).unwrap_or(&none);
        let want: Vec<Want> = b
            .roll(&was, &pool, n, &mut self.fxc.rng)
            .into_iter()
            .map(|s| match s {
                Slot::Keep(t) => Want::Known(t),
                Slot::New(i) => Want::New(pool[i].clone(), false),
            })
            .collect();
        if !want.iter().any(|w| matches!(w, Want::New(..))) {
            // Tout est garde (ou la reserve est vide) : rien de neuf.
            let kind = self.fxc.roll.kind().label();
            return Err(match pool.is_empty() {
                true => format!("No {kind} FX in this list"),
                false => "Every FX of the batch is locked".into(),
            });
        }
        Ok(want)
    }

    /// Le lot de « + 4 FX », dans le pas d'annulation de ROLL. Rend les
    /// numeros des effets neufs.
    pub(crate) fn fxc_batch_with_roll(&mut self, t: Tk, want: Vec<Want>) -> Vec<u32> {
        let track = self.fxc.guid.clone();
        let mut b = self.fxc.batches.remove(&track).unwrap_or_default();
        let fresh = self.fxc_batch_body(t, &track, &mut b, want, Into::Push);
        self.fxc.batches.insert(track, b);
        self.fxc_batch_show();
        self.fxc_count("batch");
        fresh
    }

    /// Le lot d'un tirage de ROLL revient (vide : le lot present part), dans
    /// le pas d'annulation du retour.
    pub(crate) fn fxc_batch_back(&mut self, t: Tk, lot: Vec<Tile>) {
        let track = self.fxc.guid.clone();
        self.fxb_load();
        let mut b = self.fxc.batches.remove(&track).unwrap_or_default();
        let how = match b.find(&lot) {
            Some(i) if !lot.is_empty() => Into::Go(i),
            _ if lot.is_empty() => Into::Set,
            _ => Into::Push,
        };
        let want = lot.into_iter().map(Want::Known).collect();
        self.fxc_batch_body(t, &track, &mut b, want, how);
        self.fxc.batches.insert(track, b);
        self.fxc_batch_show();
    }

    /// Les tuiles presentes.
    pub(crate) fn batch_tiles(&self) -> Vec<Tile> {
        self.batch_live().into_iter().map(|t| t.0).collect()
    }

    /// Les cles des parametres de ces effets (par leur numero).
    pub(crate) fn batch_keys(&self, uids: &[u32]) -> Vec<String> {
        let live = self.batch_live();
        let mine = |g: &str| live.iter().any(|(t, x)| x == g && uids.contains(&t.uid));
        let rows = self.fxc.rows.iter().filter(|r| mine(&r.guid));
        rows.flat_map(|r| r.params.iter().map(|p| p.key.clone()))
            .collect()
    }

    /// Une seule tuile, retiree au sort sur place.
    fn fxc_batch_one(&mut self, uid: u32) {
        let pool = self.batch_picks();
        let was = self.batch_live();
        let Some(b) = self.fxc.batches.get(&self.fxc.guid) else {
            return;
        };
        let got: Vec<Pick> = was
            .iter()
            .filter_map(|t| Some(b.fx(t.0.uid)?.pick.clone()))
            .collect();
        // La moitie du lot au moins fait la couleur du caractere : les autres
        // y suffisent-ils ?
        let own = |n: &str| pool.iter().any(|p| p.own && p.name == n);
        let rest = was.iter().filter(|t| t.0.uid != uid);
        let rest = rest.filter(|t| b.fx(t.0.uid).is_some_and(|f| own(&f.pick.name)));
        let short = rest.count() < was.len().div_ceil(2)
            && pool
                .iter()
                .any(|p| p.own && !got.iter().any(|g| g.name == p.name));
        let Some(i) = batch::draw(&pool, &got, &[], short, &mut self.fxc.rng) else {
            self.fxc_say("No other FX in this list");
            return;
        };
        let want = was
            .iter()
            .map(|(t, _)| match t.uid == uid {
                true => Want::New(pool[i].clone(), false),
                false => Want::Known(*t),
            })
            .collect();
        self.fxc_batch_make(want, Into::Set, UNDO);
    }

    /// Un effet choisi entre dans le lot, garde.
    fn fxc_batch_into(&mut self, id: u32) {
        let Some(i) = crate::fxquick::quick_plugin(&self.fxb.cat, id) else {
            return;
        };
        let kind = self.fxc.roll.kind();
        let p = &self.fxb.cat.plugins[i];
        let Some(pick) = crate::fxquick::batch_pick(&self.fxb.st, p, kind) else {
            self.fxc_say("Only effects go into a batch");
            return;
        };
        let was = self.batch_live();
        if was.len() >= batch::MAX {
            self.fxc_say("A batch holds 8 FX");
            return;
        }
        let mut want: Vec<Want> = was.iter().map(|t| Want::Known(t.0)).collect();
        want.push(Want::New(pick, true));
        let how = if was.is_empty() {
            Into::Push
        } else {
            Into::Set
        };
        self.fxc_batch_make(want, how, UNDO);
    }

    fn fxc_batch_lock(&mut self, uid: u32) {
        let g = self.fxc.guid.clone();
        if self.fxc.batches.get_mut(&g).is_some_and(|b| b.lock(uid)) {
            self.fxc_batch_show();
            self.fxc.view.mark();
        }
    }

    /// Le lot d'avant ou d'apres ; aucun present (Ctrl+Z l'a retire) : celui
    /// qu'on a quitte.
    fn fxc_batch_go(&mut self, d: i32) {
        let live = !self.batch_live().is_empty();
        let Some(b) = self.fxc.batches.get(&self.fxc.guid) else {
            return;
        };
        let i = b.at() as i32 + if live { d } else { 0 };
        if i < 0 || i as usize >= b.len() {
            return;
        }
        let want = b.lot(i as usize).iter().map(|t| Want::Known(*t)).collect();
        self.fxc_batch_make(want, Into::Go(i as usize), UNDO_BACK);
    }

    /// Le lot quitte la chaine.
    fn fxc_batch_drop(&mut self) {
        if self.batch_live().is_empty() {
            self.fxc.batches.remove(&self.fxc.guid);
            self.fxc_batch_show();
            return;
        }
        self.fxc_batch_make(Vec::new(), Into::Set, UNDO_DROP);
    }

    /// Le lot reste ; le prochain s'ajoute apres.
    fn fxc_batch_keep(&mut self) {
        let chain = self.batch_seen();
        let hist = self.fxc.hist.get(&self.fxc.guid);
        if let Some(b) = self.fxc.batches.get_mut(&self.fxc.guid) {
            // L'histoire de ROLL peut encore ramener les siens.
            b.pin(hist.map(|h| h.pins(b)).unwrap_or_default());
            b.keep(&chain);
        }
        self.fxc_batch_show();
        self.fxc.view.mark();
    }

    // -----------------------------------------------------------------------
    // La chaine
    // -----------------------------------------------------------------------

    /// REFAIT LE LOT dans la chaine, en un pas d'annulation : ce qui n'est
    /// plus voulu part (son etat reste a l'histoire), ce qui manque se pose
    /// a sa place, le reste ne bouge pas.
    fn fxc_batch_make(&mut self, want: Vec<Want>, how: Into, label: &str) {
        let Some(t) = self.fxc_t() else { return };
        let track = self.fxc.guid.clone();
        self.fxb_load();
        let mut b = self.fxc.batches.remove(&track).unwrap_or_default();
        self.fxc.roll_watch = None;
        self.fxc.roll_at = None;
        let fresh = rollall::one_step(self, label, |app| {
            app.fxc_batch_body(t, &track, &mut b, want, how)
        });
        self.fxc.batches.insert(track.clone(), b);
        self.fxc_batch_show();
        // L'oreille : le lot fait-il taire la Source ?
        if !fresh.is_empty() && self.fxc.source.is_some() {
            self.fxc.roll_watch = Some(RollWatch::of_batch(&track, fresh));
        }
        self.fxc.view.mark();
    }

    /// Rend les effets neufs.
    fn fxc_batch_body(
        &mut self,
        t: Tk,
        track: &str,
        b: &mut Batches,
        want: Vec<Want>,
        how: Into,
    ) -> Vec<u32> {
        let r = self.r;
        let chain = self.batch_chain(t);
        let was: Vec<(Tile, String)> = b
            .live(&chain)
            .into_iter()
            .map(|(t, g)| (t, g.clone()))
            .collect();
        let stays = |uid: u32| {
            want.iter()
                .any(|w| matches!(w, Want::Known(k) if k.uid == uid))
        };
        let out: Vec<(Tile, String)> = was.iter().filter(|w| !stays(w.0.uid)).cloned().collect();
        for (tile, g) in &out {
            let st = self.batch_state(t, g);
            if let Some(f) = b.fx_mut(tile.uid) {
                f.state = st;
            }
        }
        b.leave(&chain);
        let links = self.fxc_snapshot_links(t);
        // Le lot se tient ou il etait, sinon au bout (avant une punaise).
        let first = was
            .iter()
            .filter_map(|w| r.xc_fx_index(t, &w.1))
            .min()
            .or_else(|| self.fxc_last_index(track));
        let mut pos = first;
        let mut lot = Vec::new();
        let mut fresh = Vec::new();
        let mut came: Vec<(u32, String)> = Vec::new();
        let mut failed = Vec::new();
        for w in want {
            let (known, pick, lock) = match w {
                Want::Known(k) => {
                    let here = b.guid_in(k.uid, &chain).cloned();
                    if let Some(i) = here.and_then(|g| r.xc_fx_index(t, &g)) {
                        pos = Some(i + 1);
                        lot.push(k);
                        continue;
                    }
                    let Some(f) = b.fx(k.uid) else { continue };
                    (Some(k), f.pick.clone(), k.lock)
                }
                Want::New(p, lock) => (None, p, lock),
            };
            let i = match r.fx_add(track, &pick.name, pos) {
                Ok(i) => i.max(0) as usize,
                Err(_) => {
                    failed.push(pick.name);
                    continue;
                }
            };
            // Muet le temps de se regler.
            r.xc_fx_set_enabled(t, i, false);
            let Some(g) = r.xc_fx_guid(t, i) else {
                continue;
            };
            pos = Some(i + 1);
            let tile = match known {
                Some(k) => {
                    if let Some(f) = b.fx_mut(k.uid) {
                        f.guids.push(g.clone());
                    }
                    k
                }
                None => {
                    let n = r.xc_param_count(t, i);
                    let init = (0..n).map(|k| r.xc_get(t, i, k)).collect();
                    let uid = b.born(pick, g.clone(), init);
                    fresh.push(uid);
                    Tile { uid, lock }
                }
            };
            came.push((tile.uid, g));
            lot.push(tile);
        }
        // Les reglages : ceux de l'histoire, ou un tirage.
        self.fxc_scan_chain();
        let mut on = Vec::new();
        for (uid, g) in &came {
            let Some(i) = r.xc_fx_index(t, g) else {
                continue;
            };
            if fresh.contains(uid) {
                if self.fxc.roll.batch_knobs {
                    self.batch_draw(t, b, *uid, g);
                }
                on.push(i);
                continue;
            }
            let st = b.fx(*uid).map(|f| f.state.clone()).unwrap_or_default();
            self.batch_restore(t, i, g, &st);
            if !st.off {
                on.push(i);
            }
        }
        // Les anciens s'eteignent pendant que les nouveaux s'allument.
        let mut set: Vec<(usize, bool)> = out
            .iter()
            .filter_map(|(_, g)| Some((r.xc_fx_index(t, g)?, false)))
            .collect();
        set.extend(on.into_iter().map(|i| (i, true)));
        crate::fxc_soft::switch(&r, t, &set);
        for (_, g) in &out {
            if let Some(i) = r.xc_fx_index(t, g) {
                r.xc_fx_delete(t, i);
            }
        }
        self.fxc_repair_links(t, &links);
        let hist = self.fxc.hist.get(track);
        b.pin(hist.map(|h| h.pins(b)).unwrap_or_default());
        match how {
            Into::Push => b.push(lot),
            Into::Go(i) => b.go(i),
            Into::Set if lot.is_empty() => b.drop_all(),
            Into::Set => b.set(lot),
        }
        self.fxc_roll_settle();
        if !failed.is_empty() {
            self.fxc_say(format!("Could not add {}", failed.join(", ")));
        }
        fresh
    }

    /// L'etat d'un effet qui part ; ses liens quittent le modele avec lui.
    fn batch_state(&mut self, t: Tk, g: &str) -> State {
        let r = self.r;
        let Some(i) = r.xc_fx_index(t, g) else {
            return State::default();
        };
        let mine = |k: &str| split_pkey(k).filter(|(x, _)| *x == g).map(|(_, p)| p);
        let m = &mut self.fxc.t;
        let mut st = State {
            vals: (0..r.xc_param_count(t, i))
                .map(|k| r.xc_get(t, i, k))
                .collect(),
            params: m
                .params
                .iter()
                .filter_map(|(k, s)| Some((mine(k)?, s.clone())))
                .collect(),
            knobs: m
                .rk
                .iter()
                .filter_map(|(k, s)| Some((mine(k)?, s.clone())))
                .collect(),
            off: !r.xc_fx_enabled(t, i),
            detached: self.fxc.rows.iter().any(|x| x.guid == g && x.detached),
        };
        // Mene, un reglage vaut sa base (sa lecture est celle d'un instant).
        for (p, s) in st.params.iter().filter(|(_, s)| s.sel) {
            if let Some(v) = st.vals.get_mut(*p) {
                *v = s.base;
            }
        }
        m.params.retain(|k, _| mine(k).is_none());
        m.rk.retain(|k, _| mine(k).is_none());
        st
    }

    /// Un effet de l'histoire, remis tel qu'il est parti (`i` : sa place).
    fn batch_restore(&mut self, t: Tk, i: usize, g: &str, st: &State) {
        let r = self.r;
        let n = r.xc_param_count(t, i).min(st.vals.len());
        // Des trois derniers (Bypass, Wet, Delta), qui sont a REAPER, le Wet
        // seul revient.
        let ours = n.saturating_sub(3);
        for (k, v) in st.vals.iter().enumerate().take(n) {
            if k >= ours && r.xc_param_name(t, i, k) != "Wet" {
                continue;
            }
            if (r.xc_get(t, i, k) - v).abs() > 1e-9 {
                r.xc_set(t, i, k, *v);
            }
        }
        let m = &mut self.fxc.t;
        for (p, s) in &st.params {
            m.params.insert(pkey(g, *p), s.clone());
        }
        for (p, k) in &st.knobs {
            m.rk.insert(pkey(g, *p), k.clone());
        }
        if st.detached {
            self.fxc_set_detached(g, true);
        }
    }

    /// Les boutons d'un effet neuf, tires depuis ses valeurs de depart.
    fn batch_draw(&mut self, t: Tk, b: &Batches, uid: u32, g: &str) {
        let r = self.r;
        let ctx = self.fxc_roll_ctx();
        let s = (*self.fxc.roll).clone();
        let (Some(i), Some(f)) = (r.xc_fx_index(t, g), b.fx(uid)) else {
            return;
        };
        let Some(row) = self.fxc.rows.iter().find(|x| x.guid == g) else {
            return;
        };
        let read = |p: usize| f.init.get(p).copied().unwrap_or(0.5);
        for (p, v) in rollui::batch_values(row, &read, &s, &ctx, &mut self.fxc.rng) {
            r.xc_set(t, i, p, v);
        }
    }

    /// LE LOT FAIT TAIRE LA PISTE (`fxc_roll_listen`) : ses effets neufs se
    /// retirent au sort, deux fois ; puis leurs valeurs de depart. Faux :
    /// plus rien a essayer.
    pub(crate) fn fxc_batch_quiet(&mut self, fx: &[u32], tries: u8) -> bool {
        let Some(t) = self.fxc_t() else { return false };
        if tries > 3 {
            self.fxc_say("Something mutes this track after the Source");
            return false;
        }
        let live = self.batch_live();
        if !live.iter().any(|(k, _)| fx.contains(&k.uid) && !k.lock) {
            return false;
        }
        rollall::one_step(self, UNDO, |app| app.fxc_batch_again(t, fx, tries));
        self.fxc_say("The batch went silent: rolled again");
        self.fxc_batch_show();
        self.fxc.view.mark();
        true
    }

    /// Les effets neufs `fx` retires au sort (dans le pas d'annulation
    /// ouvert) ; au troisieme essai, leurs valeurs de depart.
    pub(crate) fn fxc_batch_again(&mut self, t: Tk, fx: &[u32], tries: u8) {
        let track = self.fxc.guid.clone();
        let live = self.batch_live();
        let Some(b) = self.fxc.batches.remove(&track) else {
            return;
        };
        let mine = |k: &Tile| fx.contains(&k.uid) && !k.lock;
        for (k, g) in live.iter().filter(|(k, _)| mine(k)) {
            let Some(i) = self.r.xc_fx_index(t, g) else {
                continue;
            };
            if tries < 3 && self.fxc.roll.batch_knobs {
                self.batch_draw(t, &b, k.uid, g);
            } else if let Some(f) = b.fx(k.uid) {
                let n = f.init.len().saturating_sub(3);
                for (p, v) in f.init.iter().enumerate().take(n) {
                    self.r.xc_set(t, i, p, *v);
                }
            }
        }
        self.fxc.batches.insert(track, b);
        self.fxc_count("batch_again");
    }
}
