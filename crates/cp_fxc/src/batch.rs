//! LES LOTS D'EFFETS (la maquette `FxBatch.dc.html`) : plusieurs effets tires
//! d'un coup au bout de la chaine, un autre lot d'un clic, celui d'avant d'un
//! clic.
//!
//! - Un tirage remplace le lot, SAUF les effets gardes (leur cadenas) : ceux
//!   la restent en place, reglages compris.
//! - Une famille a la fois tant qu'il en reste : quatre effets, quatre idees.
//!   Les nouveaux se rangent dans l'ordre d'une chaine qui sonne : la couleur
//!   d'abord, l'espace a la fin.
//! - L'histoire garde les [`HISTORY`] derniers lots de la piste, pour la
//!   session. Chaque effet y garde son etat (ses reglages, ses liens) : le
//!   lot d'avant revient tel qu'on l'a quitte.
//! - « Keep » : le lot devient une part ordinaire de la chaine, le prochain
//!   s'ajoute apres.
//! - ROLL peut poser un lot avec ses boutons (« + 4 FX ») : revenir a un de
//!   ses tirages ramene le lot qu'il avait pose ([`Batches::lot_in`]).
//!
//! QUEL LOT EST LA ? Ce que la chaine dit, jamais ce qu'on croit y avoir mis :
//! Ctrl+Z defait un tirage (les effets d'avant reviennent, sous leur ancien
//! GUID), une croix en retire un. Chaque effet garde donc tous les GUID
//! qu'il a eus, et [`Batches::sync`] retrouve le lot present.
//!
//! Le modele seul : REAPER est dans `cp_module::fxc_batch`.

use std::collections::{BTreeMap, BTreeSet};

use crate::model::PState;
use crate::roll::Rng;
use crate::rollall::Knob;

/// Les lots que l'histoire garde.
pub const HISTORY: usize = 20;
/// Les effets d'un lot, au plus.
pub const MAX: usize = 8;
/// Ce qu'un tirage pose, au depart.
pub const COUNT: usize = 4;

/// Un effet que le tirage peut prendre.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pick {
    /// Son nom pour REAPER (c'est lui qui le designe).
    pub name: String,
    /// Sa famille : le tirage en change a chaque effet.
    pub fam: u8,
    /// Sa place dans une chaine qui sonne (le plus petit d'abord).
    pub rank: u8,
    /// Le caractere present est le sien ([`crate::rollfx::own`]) : la moitie
    /// d'un lot au moins vient de la.
    pub own: bool,
}

/// L'etat d'un effet, hors de la chaine : de quoi le remettre tel quel.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    /// Chaque parametre (0..1 de REAPER).
    pub vals: Vec<f64>,
    /// Ses parametres suivis (leur rang), ses liens compris.
    pub params: Vec<(usize, PState)>,
    /// Ce que ROLL sait de ses boutons.
    pub knobs: Vec<(usize, Knob)>,
    /// Contourne a la main ; hors de ROLL (son de eteint).
    pub off: bool,
    pub detached: bool,
}

/// Un effet venu d'un lot.
#[derive(Clone, Debug, PartialEq)]
pub struct Fx {
    pub pick: Pick,
    /// Ses GUID, le dernier a la fin (un effet remis en a un neuf, Ctrl+Z
    /// rend l'ancien).
    pub guids: Vec<String>,
    /// Ses valeurs de depart, avant le tirage de ses boutons.
    pub init: Vec<f64>,
    pub state: State,
}

/// Une tuile d'un lot : l'effet, et son cadenas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tile {
    pub uid: u32,
    pub lock: bool,
}

/// Ce qu'un tirage veut dans la chaine, dans l'ordre.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    /// Un effet garde : il ne bouge pas.
    Keep(Tile),
    /// Un neuf (son rang dans la reserve).
    New(usize),
}

/// Les lots d'une piste.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Batches {
    fx: BTreeMap<u32, Fx>,
    lots: Vec<Vec<Tile>>,
    at: usize,
    next: u32,
    /// Les lots changes sur place (une tuile tiree seule, une croix), tels
    /// qu'ils etaient, avec leur rang : Ctrl+Z les ramene.
    was: Vec<(usize, Vec<Tile>)>,
    /// Le lot a ete retire ([`Batches::drop_all`]) : plus d'histoire, sauf si
    /// Ctrl+Z le ramene.
    gone: bool,
    /// Les effets que l'histoire de ROLL peut ramener : gardes, meme quand
    /// plus aucun lot ne les tient.
    pinned: BTreeSet<u32>,
}

impl Batches {
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Combien de lots l'histoire garde.
    pub fn len(&self) -> usize {
        if self.gone { 0 } else { self.lots.len() }
    }

    /// Le lot quitte la chaine, l'histoire se vide (Ctrl+Z rend les deux).
    pub fn drop_all(&mut self) {
        self.gone = true;
    }

    /// Le rang du lot d'aujourd'hui (0 d'abord).
    pub fn at(&self) -> usize {
        self.at
    }

    pub fn fx(&self, uid: u32) -> Option<&Fx> {
        self.fx.get(&uid)
    }

    pub fn fx_mut(&mut self, uid: u32) -> Option<&mut Fx> {
        self.fx.get_mut(&uid)
    }

    /// Le lot `i`, entier (ses effets sont peut-etre partis de la chaine).
    pub fn lot(&self, i: usize) -> &[Tile] {
        self.lots.get(i).map_or(&[], Vec::as_slice)
    }

    /// Le GUID de l'effet `uid` dans la chaine `chain` (aucun : il n'y est
    /// pas).
    pub fn guid_in<'a>(&self, uid: u32, chain: &'a [String]) -> Option<&'a String> {
        let f = self.fx.get(&uid)?;
        chain.iter().find(|g| f.guids.contains(g))
    }

    /// Les tuiles du lot d'aujourd'hui qui sont dans la chaine, dans l'ordre
    /// du lot, chacune avec son GUID.
    pub fn live<'a>(&self, chain: &'a [String]) -> Vec<(Tile, &'a String)> {
        if self.gone {
            return Vec::new();
        }
        self.lot(self.at)
            .iter()
            .filter_map(|t| Some((*t, self.guid_in(t.uid, chain)?)))
            .collect()
    }

    /// La chaine a change sans nous (Ctrl+Z, une croix) : le lot present est
    /// celui dont tous les effets y sont, le plus proche d'abord. Vrai : un
    /// autre lot.
    pub fn sync(&mut self, chain: &[String]) -> bool {
        let whole =
            |l: &[Tile]| !l.is_empty() && l.iter().all(|t| self.guid_in(t.uid, chain).is_some());
        if self.lots.is_empty() {
            return false;
        }
        // Un lot change sur place : la version que la chaine montre.
        let (at, now) = (self.at, self.lot(self.at));
        let here = whole(now);
        let old = self.was.iter().rposition(|(i, l)| {
            whole(l)
                && if here {
                    *i == at && l.len() > now.len()
                } else {
                    true
                }
        });
        if here && old.is_none() {
            return std::mem::take(&mut self.gone);
        }
        let near = (0..self.lots.len())
            .filter(|&i| whole(&self.lots[i]))
            .min_by_key(|&i| i.abs_diff(self.at));
        match near.filter(|_| !here) {
            None if old.is_some() => {
                let (i, l) = &mut self.was[old.unwrap_or_default()];
                std::mem::swap(l, &mut self.lots[*i]);
                self.at = *i;
                self.gone = false;
                true
            }
            Some(i) => {
                self.at = i;
                self.gone = false;
                true
            }
            None => false,
        }
    }

    /// Un autre lot d'aujourd'hui : les tuiles de celui-ci qu'on a retirees a
    /// la main le quittent (toutes parties : un tirage defait, il reste).
    pub fn leave(&mut self, chain: &[String]) {
        let live: Vec<Tile> = self.live(chain).into_iter().map(|t| t.0).collect();
        if !live.is_empty() && live.len() < self.lot(self.at).len() {
            self.swap_in(live);
        }
    }

    /// Le lot d'aujourd'hui devient `lot` ; l'ancien reste a portee de Ctrl+Z.
    fn swap_in(&mut self, lot: Vec<Tile>) {
        let was = std::mem::replace(&mut self.lots[self.at], lot);
        self.was.push((self.at, was));
        if self.was.len() > HISTORY {
            self.was.remove(0);
        }
    }

    /// Un effet neuf : son numero.
    pub fn born(&mut self, pick: Pick, guid: String, init: Vec<f64>) -> u32 {
        self.next += 1;
        self.fx.insert(
            self.next,
            Fx {
                pick,
                guids: vec![guid],
                init: init.clone(),
                state: State {
                    vals: init,
                    ..State::default()
                },
            },
        );
        self.next
    }

    /// Un lot neuf, au bout de l'histoire ; il devient celui d'aujourd'hui.
    pub fn push(&mut self, lot: Vec<Tile>) {
        if std::mem::take(&mut self.gone) {
            self.lots.clear();
            self.was.clear();
        }
        self.lots.push(lot);
        let old = self.lots.len().saturating_sub(HISTORY);
        self.lots.drain(..old);
        self.was.retain(|(i, _)| *i >= old);
        for (i, _) in &mut self.was {
            *i -= old;
        }
        self.at = self.lots.len() - 1;
        self.tidy();
    }

    /// Le lot d'aujourd'hui, change sur place (une tuile tiree seule, un
    /// effet ajoute a la main).
    pub fn set(&mut self, lot: Vec<Tile>) {
        if self.lots.is_empty() || self.gone {
            return self.push(lot);
        }
        self.swap_in(lot);
        self.tidy();
    }

    /// Les effets que l'histoire de ROLL tient (tous, a chaque fois).
    pub fn pin(&mut self, uids: BTreeSet<u32>) {
        self.pinned = uids;
    }

    /// « Keep » : le lot present devient une part ordinaire de la chaine ;
    /// l'histoire des lots repart de zero (celle de ROLL garde les siens).
    pub fn keep(&mut self, chain: &[String]) {
        let now: Vec<u32> = self.live(chain).iter().map(|t| t.0.uid).collect();
        self.lots.clear();
        self.was.clear();
        (self.at, self.gone) = (0, false);
        self.fx.retain(|u, _| !now.contains(u));
        self.tidy();
    }

    /// Les effets de lots que nomme `order` (les GUID d'un instantane de
    /// ROLL), dans son ordre, avec leur dernier cadenas.
    pub fn lot_in(&self, order: &[String]) -> Vec<Tile> {
        let lock = |u: u32| {
            let now = self.lot(self.at).iter();
            let all = now.chain(self.lots.iter().rev().flatten());
            let mut all = all.chain(self.was.iter().rev().flat_map(|w| &w.1));
            all.find(|t| t.uid == u).is_some_and(|t| t.lock)
        };
        order
            .iter()
            .filter_map(|g| self.fx.iter().find(|(_, f)| f.guids.contains(g)))
            .map(|(&uid, _)| Tile {
                uid,
                lock: lock(uid),
            })
            .collect()
    }

    /// Le lot de l'histoire fait des memes effets.
    pub fn find(&self, lot: &[Tile]) -> Option<usize> {
        (0..self.lots.len())
            .rev()
            .find(|&i| same(&self.lots[i], lot))
    }

    /// Les effets de `order` qui ont un autre GUID dans `chain` (partis puis
    /// revenus, ou rendus par Ctrl+Z) : (l'ancien, le present).
    pub fn renamed(&self, order: &[String], chain: &[String]) -> Vec<(String, String)> {
        order
            .iter()
            .filter(|g| !chain.contains(g))
            .filter_map(|g| {
                let (uid, _) = self.fx.iter().find(|(_, f)| f.guids.contains(g))?;
                Some((g.clone(), self.guid_in(*uid, chain)?.clone()))
            })
            .collect()
    }

    /// Aller au lot `i`.
    pub fn go(&mut self, i: usize) {
        self.at = i.min(self.lots.len().saturating_sub(1));
        self.gone = false;
    }

    /// Le cadenas d'une tuile du lot d'aujourd'hui ; aucune : faux.
    pub fn lock(&mut self, uid: u32) -> bool {
        let at = self.at;
        let l = self.lots.get_mut(at).into_iter().flatten();
        match l.into_iter().find(|t| t.uid == uid) {
            Some(t) => {
                t.lock = !t.lock;
                true
            }
            None => false,
        }
    }

    /// Les effets qu'aucun lot ne tient ne se gardent pas.
    fn tidy(&mut self) {
        let (lots, was) = (&self.lots, &self.was);
        let pinned = &self.pinned;
        let kept = |u: u32| {
            let mut all = lots.iter().chain(was.iter().map(|w| &w.1)).flatten();
            pinned.contains(&u) || all.any(|t| t.uid == u)
        };
        self.fx.retain(|u, _| kept(*u));
    }

    /// UN TIRAGE : `n` effets, les gardes de `was` (le lot present) compris.
    /// Un garde garde sa place, les neufs prennent les autres ; la moitie des
    /// neufs au moins est propre au caractere (`Pick::own`).
    pub fn roll(&self, was: &[Tile], pool: &[Pick], n: usize, rng: &mut Rng) -> Vec<Slot> {
        let name = |t: &Tile| self.fx.get(&t.uid).map(|f| f.pick.clone());
        let keep: Vec<Tile> = was.iter().copied().filter(|t| t.lock).collect();
        let n = n.clamp(1, MAX).max(keep.len());
        let near: Vec<Pick> = was.iter().filter_map(name).collect();
        let mut got: Vec<Pick> = keep.iter().filter_map(name).collect();
        let mut add = Vec::new();
        let half = (n - keep.len()).div_ceil(2);
        while keep.len() + add.len() < n {
            let own = add.len() < half
                && pool
                    .iter()
                    .any(|p| p.own && !got.iter().any(|g| g.name == p.name));
            let Some(i) = draw(pool, &got, &near, own, rng) else {
                break;
            };
            got.push(pool[i].clone());
            add.push(i);
        }
        add.sort_by_key(|&i| pool[i].rank);
        let total = keep.len() + add.len();
        let mut out: Vec<Option<Slot>> = vec![None; total];
        let mut late = Vec::new();
        for (i, t) in was.iter().enumerate().filter(|(_, t)| t.lock) {
            match out.get_mut(i) {
                Some(o) => *o = Some(Slot::Keep(*t)),
                None => late.push(Slot::Keep(*t)),
            }
        }
        let mut rest = late.into_iter().chain(add.into_iter().map(Slot::New));
        out.into_iter()
            .filter_map(|o| o.or_else(|| rest.next()))
            .collect()
    }
}

/// Deux lots des memes effets (l'ordre et les cadenas ne comptent pas).
pub fn same(a: &[Tile], b: &[Tile]) -> bool {
    let ids = |l: &[Tile]| l.iter().map(|t| t.uid).collect::<BTreeSet<u32>>();
    ids(a) == ids(b)
}

/// Un effet de la reserve : d'une famille que `got` n'a pas, et pas un du lot
/// d'avant (`near`) ; a defaut, un neuf ; a defaut, n'importe lequel. `own` :
/// parmi ceux du caractere.
pub fn draw(pool: &[Pick], got: &[Pick], near: &[Pick], own: bool, rng: &mut Rng) -> Option<usize> {
    let has = |l: &[Pick], p: &Pick| l.iter().any(|g| g.name == p.name);
    let fam = |p: &Pick| got.iter().any(|g| g.fam == p.fam);
    let tests: [&dyn Fn(&Pick) -> bool; 4] = [
        &|p| !has(got, p) && !has(near, p) && !fam(p),
        &|p| !has(got, p) && !has(near, p),
        &|p| !has(got, p),
        &|_| true,
    ];
    for t in tests {
        let ok: Vec<usize> = (0..pool.len())
            .filter(|&i| (!own || pool[i].own) && t(&pool[i]))
            .collect();
        if !ok.is_empty() {
            return Some(ok[rng.int(0, ok.len() as i64 - 1) as usize]);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pool(n: usize, fams: u8) -> Vec<Pick> {
        (0..n)
            .map(|i| Pick {
                name: format!("fx{i}"),
                fam: i as u8 % fams,
                rank: 9 - i as u8 % fams,
                own: i % 3 == 0,
            })
            .collect()
    }

    /// Pose un tirage comme le module le fait ; rend la chaine.
    fn put(b: &mut Batches, slots: &[Slot], pool: &[Pick], chain: &mut Vec<String>, k: &mut u32) {
        let was: Vec<String> = b.live(chain).into_iter().map(|t| t.1.clone()).collect();
        let mut lot = Vec::new();
        let mut held = Vec::new();
        for s in slots {
            match s {
                Slot::Keep(t) => {
                    held.push(b.guid_in(t.uid, chain).unwrap().clone());
                    lot.push(*t);
                }
                Slot::New(i) => {
                    *k += 1;
                    let g = format!("{{{k}}}");
                    chain.push(g.clone());
                    let uid = b.born(pool[*i].clone(), g, vec![0.5]);
                    lot.push(Tile { uid, lock: false });
                }
            }
        }
        chain.retain(|g| !was.contains(g) || held.contains(g));
        b.push(lot);
    }

    #[test]
    fn four_effects_are_four_families_in_the_order_of_a_chain() {
        let p = pool(32, 9);
        let mut rng = Rng::new(3);
        for _ in 0..200 {
            let l = Batches::default().roll(&[], &p, 4, &mut rng);
            let ix: Vec<usize> = l
                .iter()
                .map(|s| match s {
                    Slot::New(i) => *i,
                    Slot::Keep(_) => unreachable!(),
                })
                .collect();
            let mut f: Vec<u8> = ix.iter().map(|&i| p[i].fam).collect();
            f.sort();
            f.dedup();
            assert_eq!((ix.len(), f.len()), (4, 4));
            assert!(ix.windows(2).all(|w| p[w[0]].rank <= p[w[1]].rank));
        }
    }

    #[test]
    fn a_kept_tile_keeps_its_place_and_nothing_else_comes_back() {
        let p = pool(32, 9);
        let mut rng = Rng::new(11);
        let (mut b, mut chain, mut k) = (Batches::default(), Vec::new(), 0);
        let first = b.roll(&[], &p, 4, &mut rng);
        put(&mut b, &first, &p, &mut chain, &mut k);
        let kept = b.live(&chain)[2].0;
        assert!(b.lock(kept.uid));
        for _ in 0..50 {
            let was: Vec<Tile> = b.live(&chain).into_iter().map(|t| t.0).collect();
            let names: Vec<String> = was
                .iter()
                .map(|t| b.fx(t.uid).unwrap().pick.name.clone())
                .collect();
            let l = b.roll(&was, &p, 4, &mut rng);
            assert_eq!(l[2], Slot::Keep(Tile { lock: true, ..kept }));
            for s in &l {
                if let Slot::New(i) = s {
                    assert!(!names.contains(&p[*i].name), "le meme deux fois de suite");
                }
            }
            put(&mut b, &l, &p, &mut chain, &mut k);
            assert_eq!(chain.len(), 4);
        }
        assert_eq!(b.len(), HISTORY);
        // Moins d'effets qu'on n'en garde : les gardes restent tous.
        let was: Vec<Tile> = b
            .live(&chain)
            .into_iter()
            .map(|t| Tile { lock: true, ..t.0 })
            .collect();
        assert_eq!(b.roll(&was, &p, 1, &mut rng).len(), 4);
        // Un garde plus loin que le nombre voulu rentre dedans.
        let two = b.roll(&was[..3], &p, 2, &mut rng);
        assert_eq!(two.len(), 3);
        let far = [
            was[0],
            Tile {
                lock: false,
                ..was[1]
            },
            was[3],
        ];
        let l = b.roll(&far, &p, 2, &mut rng);
        assert_eq!(l, vec![Slot::Keep(was[0]), Slot::Keep(was[3])]);
    }

    #[test]
    fn a_small_pool_still_gives_what_it_can() {
        let mut rng = Rng::new(5);
        let b = Batches::default();
        assert!(b.roll(&[], &[], 4, &mut rng).is_empty());
        assert_eq!(b.roll(&[], &pool(1, 1), 3, &mut rng).len(), 3);
        // Deux familles : quatre effets differents quand meme.
        let l = b.roll(&[], &pool(4, 2), 4, &mut rng);
        let mut s: Vec<String> = l.iter().map(|x| format!("{x:?}")).collect();
        s.sort();
        s.dedup();
        assert_eq!(s.len(), 4);
    }

    #[test]
    fn undo_and_the_cross_are_read_from_the_chain() {
        let p = pool(32, 9);
        let mut rng = Rng::new(8);
        let (mut b, mut chain, mut k) = (Batches::default(), Vec::new(), 0);
        let mut seen = vec![chain.clone()];
        for _ in 0..3 {
            let was: Vec<Tile> = b.live(&chain).into_iter().map(|t| t.0).collect();
            let l = b.roll(&was, &p, 4, &mut rng);
            put(&mut b, &l, &p, &mut chain, &mut k);
            seen.push(chain.clone());
        }
        assert_eq!((b.at(), b.len()), (2, 3));
        assert!(!b.sync(&chain));
        // Ctrl+Z : le lot d'avant, puis celui d'avant, puis plus rien.
        assert!(b.sync(&seen[2]) && b.at() == 1);
        assert!(b.sync(&seen[1]) && b.at() == 0);
        assert!(!b.sync(&seen[0]));
        assert!(b.live(&seen[0]).is_empty());
        b.leave(&seen[0]);
        assert_eq!(b.lot(0).len(), 4, "un lot defait reste dans l'histoire");
        // Retabli.
        assert!(b.sync(&seen[3]) && b.at() == 2);
        // Une croix : la tuile part, les autres restent.
        chain.remove(1);
        assert!(!b.sync(&chain));
        assert_eq!(b.live(&chain).len(), 3);
        b.leave(&chain);
        assert_eq!(b.lot(2).len(), 3);
        // Un effet remis sous un autre GUID, puis Ctrl+Z.
        let uid = b.lot(1)[0].uid;
        b.fx_mut(uid).unwrap().guids.push("{neuf}".into());
        let mut again = seen[2].clone();
        let old = b.guid_in(uid, &seen[2]).unwrap().clone();
        *again.iter_mut().find(|g| **g == old).unwrap() = "{neuf}".into();
        assert!(b.sync(&again) && b.at() == 1);
        assert_eq!(b.live(&again)[0].1, "{neuf}");
    }

    #[test]
    fn a_dropped_lot_comes_back_with_undo_only() {
        let p = pool(32, 9);
        let mut rng = Rng::new(2);
        let (mut b, mut chain, mut k) = (Batches::default(), Vec::new(), 0);
        for _ in 0..2 {
            let was: Vec<Tile> = b.live(&chain).into_iter().map(|t| t.0).collect();
            let l = b.roll(&was, &p, 3, &mut rng);
            put(&mut b, &l, &p, &mut chain, &mut k);
        }
        b.drop_all();
        assert!(!b.sync(&[]) && b.is_empty() && b.live(&chain).is_empty());
        // Ctrl+Z : le lot et l'histoire.
        assert!(b.sync(&chain));
        assert_eq!((b.at(), b.len(), b.live(&chain).len()), (1, 2, 3));
        // Retire pour de bon : le prochain est le premier.
        b.drop_all();
        let l = b.roll(&[], &p, 3, &mut rng);
        let mut other = Vec::new();
        put(&mut b, &l, &p, &mut other, &mut k);
        assert_eq!((b.at(), b.len(), b.fx.len()), (0, 1, 3));
    }

    #[test]
    fn undo_gives_back_a_tile_rolled_alone() {
        let p = pool(32, 9);
        let mut rng = Rng::new(3);
        let (mut b, mut chain, mut k) = (Batches::default(), Vec::new(), 0);
        let l = b.roll(&[], &p, 3, &mut rng);
        put(&mut b, &l, &p, &mut chain, &mut k);
        let (before, lot) = (chain.clone(), b.lot(0).to_vec());
        // La tuile du milieu se retire seule ; puis un effet entre.
        let uid = b.born(p[9].clone(), "alone".into(), vec![]);
        chain[1] = "alone".into();
        let mut one = lot.clone();
        one[1] = Tile { uid, lock: false };
        b.set(one.clone());
        let more = b.born(p[10].clone(), "more".into(), vec![]);
        one.push(Tile {
            uid: more,
            lock: true,
        });
        let alone = chain.clone();
        chain.push("more".into());
        b.set(one.clone());
        assert!(!b.sync(&chain));
        assert_eq!(b.live(&chain).len(), 4);
        // Ctrl+Z, Ctrl+Z ; Ctrl+Y, Ctrl+Y.
        assert!(b.sync(&alone));
        assert_eq!(b.live(&alone).len(), 3);
        assert!(b.sync(&before));
        assert_eq!((b.lot(0), b.len()), (lot.as_slice(), 1));
        assert!(b.sync(&alone));
        assert_eq!(b.live(&alone).len(), 3);
        assert!(b.sync(&chain));
        assert_eq!(b.lot(0), one.as_slice());
    }

    /// ROLL et ses lots : revenir a un tirage retrouve le sien, meme apres
    /// Keep ou une corbeille ; un effet remis porte un GUID neuf.
    #[test]
    fn a_roll_finds_its_lot_again() {
        let p = pool(32, 9);
        let mut rng = Rng::new(21);
        let (mut b, mut chain, mut k) = (Batches::default(), Vec::new(), 0);
        chain.push("{mine}".to_string());
        let start = chain.clone();
        let mut orders = Vec::new();
        for _ in 0..2 {
            let was: Vec<Tile> = b.live(&chain).into_iter().map(|t| t.0).collect();
            let l = b.roll(&was, &p, 3, &mut rng);
            put(&mut b, &l, &p, &mut chain, &mut k);
            orders.push(chain.clone());
        }
        let ids = |l: &[Tile]| l.iter().map(|t| t.uid).collect::<Vec<u32>>();
        let (a, z) = (b.lot(0).to_vec(), b.lot(1).to_vec());
        assert_eq!(ids(&b.lot_in(&orders[0])), ids(&a));
        assert_eq!(b.find(&b.lot_in(&orders[1])), Some(1));
        assert!(b.lot_in(&start).is_empty(), "les siens n'y sont pas");
        // Keep : le premier lot revient quand meme, le garde est ordinaire.
        b.pin(ids(&a).into_iter().chain(ids(&z)).collect());
        b.keep(&chain);
        assert!(b.is_empty() && b.live(&chain).is_empty());
        assert_eq!(ids(&b.lot_in(&orders[0])), ids(&a));
        assert!(b.lot_in(&orders[1]).is_empty());
        // Remis : son instantane le retrouve sous son nouveau nom.
        let old = orders[0][1].clone();
        b.fx_mut(a[0].uid).unwrap().guids.push("{new}".into());
        chain.push("{new}".into());
        assert_eq!(b.renamed(&orders[0], &chain), [(old, "{new}".to_string())]);
    }

    #[test]
    fn only_what_a_lot_holds_is_kept() {
        let p = pool(32, 9);
        let mut rng = Rng::new(21);
        let (mut b, mut chain, mut k) = (Batches::default(), Vec::new(), 0);
        for _ in 0..60 {
            let was: Vec<Tile> = b.live(&chain).into_iter().map(|t| t.0).collect();
            let l = b.roll(&was, &p, 8, &mut rng);
            put(&mut b, &l, &p, &mut chain, &mut k);
        }
        assert_eq!((b.len(), b.fx.len()), (HISTORY, 8 * HISTORY));
    }
}
