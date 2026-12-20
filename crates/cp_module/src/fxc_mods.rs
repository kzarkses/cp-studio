//! LES MODULATEURS DU PROJET dans REAPER (la WorkStation) : un seul modele,
//! ni piste ni global ([`cp_fxc::mods`]).
//!
//! - La liste vit dans le projet (ProjExtState), relue a chaque battement
//!   lent : un projet ouvert, un autre onglet, une annulation.
//! - Sur la piste montree, chaque modulateur qu'on y utilise a une COPIE
//!   dans un slot de la banque `CP_Mod LFO` (posee au premier besoin) ; la
//!   table modulateur -> slot est dans la piste (`P_EXT:CPS_MODMAP`).
//! - Un reglage change sur une copie (un geste, une saisie) passe au
//!   modulateur, puis a toutes ses autres copies, sur toutes les pistes :
//!   meme reglages, meme graine, meme valeur.
//! - Reprise : un slot allume d'une piste qui n'est a aucun modulateur en
//!   devient un (ses liens ne changent pas : ils lisent le meme slot).

use cp_fxc::mods::{self, Mods, SETTINGS, SlotMap, seed_param, slot_params};
use cp_fxc::slots::{FxKind, bank};
use cp_fxcview::ModRow;
use cp_sys::fxc::Tk;

use crate::App;

impl App {
    /// La liste du projet, relue.
    pub(crate) fn mods_load(&mut self) {
        let t = self
            .r
            .xc_proj_ext(mods::SECTION, mods::KEY)
            .unwrap_or_default();
        self.fxc.mods = Mods::from_text(&t);
    }

    fn mods_save(&mut self) {
        let t = self.fxc.mods.to_text();
        self.r.xc_set_proj_ext(mods::SECTION, mods::KEY, &t);
    }

    fn mods_map(&self, t: Tk) -> SlotMap {
        SlotMap::from_text(&self.r.xc_track_ext(t, mods::MAP_KEY).unwrap_or_default())
    }

    fn mods_set_map(&self, t: Tk, m: &SlotMap) {
        self.r.xc_set_track_ext(t, mods::MAP_KEY, &m.to_text());
    }

    fn mods_bank_of(&self, t: Tk) -> Option<usize> {
        self.r.xc_fx_find(t, bank::LFO_NAME)
    }

    /// Les reglages d'un slot, en normalises ; un reglage module (un lien
    /// sur lui) se lit a sa base, pas a sa valeur du moment.
    fn mods_read(&self, t: Tk, fx: usize, slot: u8) -> [f64; SETTINGS] {
        let mut v = [0.0; SETTINGS];
        for (k, p) in slot_params(slot as usize).iter().enumerate() {
            let modded = self
                .r
                .xc_cfg(t, fx, &format!("param.{p}.mod.active"))
                .is_some_and(|s| s.trim() == "1");
            let base = modded
                .then(|| self.r.xc_cfg(t, fx, &format!("param.{p}.mod.baseline")))
                .flatten()
                .and_then(|s| s.trim().parse::<f64>().ok());
            v[k] = base.unwrap_or_else(|| self.r.xc_get(t, fx, *p));
        }
        v
    }

    fn mods_write(&self, t: Tk, fx: usize, slot: u8, id: u32, vals: &[f64; SETTINGS]) {
        for (k, p) in slot_params(slot as usize).iter().enumerate() {
            self.r.xc_set(t, fx, *p, vals[k]);
        }
        self.r
            .xc_set_raw(t, fx, seed_param(slot as usize), id as f64);
    }

    /// Les lignes du panneau : chaque modulateur et son slot sur la piste
    /// montree.
    pub(crate) fn mods_rows(&self) -> Vec<ModRow> {
        let map = self.fxc.tk.map(|t| self.mods_map(t)).unwrap_or_default();
        self.fxc
            .mods
            .list
            .iter()
            .map(|m| ModRow {
                id: m.id,
                name: m.name.clone(),
                color: m.color,
                slot: map.slot_of(m.id),
            })
            .collect()
    }

    /// Les lignes du panneau, gardees pour les images.
    pub(crate) fn mods_refresh_rows(&mut self) {
        let rows = self.mods_rows();
        if rows != self.fxc.mods_rows {
            self.fxc.mods_rows = rows;
            self.fxc.view.mark();
        }
    }

    /// Un modulateur neuf, pose sur la piste montree et choisi.
    pub(crate) fn mods_new(&mut self) {
        self.mods_load();
        let name = self.fxc.mods.unique_name("LFO");
        let id = self.fxc.mods.add(&name);
        self.mods_save();
        match self.mods_place(id) {
            Some(s) => self.fxc.view.sel_slot = s as i32,
            None => {
                // Pas de place sur cette piste : il reste dans le projet.
                self.fxc_say("Eight modulators already on this track");
            }
        }
        self.mods_refresh_rows();
        self.fxc_changed();
    }

    /// La copie de `id` sur la piste montree : son slot (pose si besoin,
    /// avec les reglages du modulateur et sa graine).
    pub(crate) fn mods_place(&mut self, id: u32) -> Option<u8> {
        let t = self.fxc.tk?;
        let vals = self.fxc.mods.get(id)?.vals;
        let mut map = self.mods_map(t);
        if let Some(s) = map.slot_of(id) {
            return Some(s);
        }
        let fx = self.fxc_ensure_bank()?;
        // Un slot allume que la piste utilise deja (un LFO a elle) n'est
        // jamais pris.
        let busy: Vec<u8> = (1..=8u8)
            .filter(|&s| map.id_of(s).is_none() && self.r.xc_get(t, fx, bank::on(s as usize)) > 0.5)
            .collect();
        let slot = map.place(id, &busy)?;
        self.mods_write(t, fx, slot, id, &vals);
        self.mods_set_map(t, &map);
        self.r.mark_dirty();
        self.fxc_refresh_js(FxKind::Bank);
        self.mods_refresh_rows();
        Some(slot)
    }

    /// Le modulateur d'un slot de la piste montree.
    pub(crate) fn mods_id_of_slot(&self, slot: i32) -> Option<u32> {
        let t = self.fxc.tk?;
        let s = u8::try_from(slot).ok().filter(|s| (1..=8).contains(s))?;
        self.mods_map(t).id_of(s)
    }

    pub(crate) fn mods_rename(&mut self, id: u32, name: &str) {
        self.mods_load();
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        if let Some(m) = self.fxc.mods.get_mut(id) {
            m.name = name.to_string();
        }
        self.mods_save();
        self.mods_refresh_rows();
        self.fxc_changed();
    }

    /// Retire la copie de la piste montree (le slot s'eteint ; ses liens
    /// restent, immobiles).
    pub(crate) fn mods_take_off(&mut self, id: u32) {
        let Some(t) = self.fxc.tk else { return };
        let mut map = self.mods_map(t);
        if let (Some(s), Some(fx)) = (map.forget(id), self.mods_bank_of(t)) {
            self.r.xc_set(t, fx, bank::on(s as usize), 0.0);
            self.mods_set_map(t, &map);
            self.r.mark_dirty();
        }
        self.fxc_refresh_js(FxKind::Bank);
        self.mods_refresh_rows();
        self.fxc_changed();
    }

    /// Efface un modulateur du projet : chaque copie s'eteint.
    pub(crate) fn mods_delete(&mut self, id: u32) {
        self.mods_load();
        for i in 0..self.r.xc_track_count() {
            let Some(t) = self.r.xc_track_index(i) else {
                continue;
            };
            let mut map = self.mods_map(t);
            if let Some(s) = map.forget(id) {
                if let Some(fx) = self.mods_bank_of(t) {
                    self.r.xc_set(t, fx, bank::on(s as usize), 0.0);
                }
                self.mods_set_map(t, &map);
            }
        }
        self.fxc.mods.remove(id);
        self.mods_save();
        self.r.mark_dirty();
        self.fxc_refresh_js(FxKind::Bank);
        self.mods_refresh_rows();
        self.fxc_changed();
    }

    /// LA REPRISE DE LA BANQUE GLOBALE D'AVANT (la piste cachee CP MOD) :
    /// chaque slot global que la piste montree lit devient un modulateur du
    /// projet (le meme pour toutes les pistes : la table `global` du
    /// projet), recopie dans la banque de la piste ; ses liens lisent la
    /// copie (des liens natifs, plus le MIDI). Une piste a la fois, quand
    /// elle est montree.
    fn mods_adopt_global(&mut self) {
        let globals = self.fxc.t.global_slots();
        if globals.is_empty() {
            return;
        }
        let Some((gt, gfx)) = self.fxc.gbank_at else {
            return;
        };
        let table = self
            .r
            .xc_proj_ext(mods::SECTION, "global")
            .unwrap_or_default();
        let mut pairs: Vec<(i32, u32)> = table
            .split(',')
            .filter_map(|p| {
                let (a, b) = p.split_once(':')?;
                Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
            })
            .filter(|(_, id)| self.fxc.mods.get(*id).is_some())
            .collect();
        let mut moved = 0;
        for g in globals {
            let gi = (g - 100) as u8;
            let id = match pairs.iter().find(|p| p.0 == g) {
                Some(&(_, id)) => id,
                None => {
                    let shape = (self
                        .r
                        .xc_get_raw(gt, gfx, bank::shape(gi as usize))
                        .0
                        .round() as usize)
                        .min(bank::SHAPES.len() - 1);
                    let name = self.fxc.mods.unique_name(bank::SHAPES[shape]);
                    let id = self.fxc.mods.add(&name);
                    let mut v = [0.0; SETTINGS];
                    for (k, p) in slot_params(gi as usize).iter().enumerate() {
                        v[k] = self.r.xc_get(gt, gfx, *p);
                    }
                    if let Some(m) = self.fxc.mods.get_mut(id) {
                        m.vals = v;
                    }
                    pairs.push((g, id));
                    self.mods_save();
                    id
                }
            };
            let Some(s) = self.mods_place(id) else {
                self.fxc_say("Eight modulators already on this track: a global LFO stays global");
                continue;
            };
            moved += self.fxc.t.retarget_slot(g, s as i32);
        }
        let txt: Vec<String> = pairs.iter().map(|(g, id)| format!("{g}:{id}")).collect();
        self.r
            .xc_set_proj_ext(mods::SECTION, "global", &txt.join(","));
        if moved > 0 {
            self.fxc_changed();
            self.mods_refresh_rows();
        }
    }

    /// LE BATTEMENT DES COPIES (lent, hors geste) : la liste relue, la
    /// reprise des slots de la piste montree, puis un reglage change sur
    /// une copie passe au modulateur et a toutes ses autres copies.
    pub(crate) fn mods_tick(&mut self) {
        self.mods_load();
        self.mods_refresh_rows();
        self.mods_adopt_global();
        let Some(t) = self.fxc.tk else { return };
        let Some(fx) = self.mods_bank_of(t) else {
            return;
        };
        let mut map = self.mods_map(t);
        let mut changed_list = false;
        // Reprise : un slot allume sans modulateur en devient un.
        for s in 1..=8u8 {
            if map.id_of(s).is_some() || self.r.xc_get(t, fx, bank::on(s as usize)) < 0.5 {
                continue;
            }
            let shape = (self.r.xc_get_raw(t, fx, bank::shape(s as usize)).0.round() as usize)
                .min(bank::SHAPES.len() - 1);
            let name = self.fxc.mods.unique_name(bank::SHAPES[shape]);
            let id = self.fxc.mods.add(&name);
            let vals = self.mods_read(t, fx, s);
            if let Some(m) = self.fxc.mods.get_mut(id) {
                m.vals = vals;
            }
            map.pairs.push((id, s));
            self.r.xc_set_raw(t, fx, seed_param(s as usize), id as f64);
            changed_list = true;
        }
        if changed_list {
            self.mods_set_map(t, &map);
            self.mods_save();
            self.r.mark_dirty();
            self.mods_refresh_rows();
        }
        // Un reglage change sur une copie d'ici : le modulateur le prend,
        // ses autres copies aussi.
        let mut moved: Vec<(u32, [f64; SETTINGS])> = Vec::new();
        for &(id, s) in &map.pairs {
            // D'abord les valeurs seules (un appel chacune) ; la lecture
            // fine (la base d'un reglage module) seulement si elles bougent.
            let stored = self.fxc.mods.get(id).map(|m| m.vals);
            let quick: Vec<f64> = slot_params(s as usize)
                .iter()
                .map(|p| self.r.xc_get(t, fx, *p))
                .collect();
            if stored.is_some_and(|st| st.iter().zip(&quick).all(|(a, b)| (a - b).abs() <= 1e-6)) {
                continue;
            }
            let v = self.mods_read(t, fx, s);
            let Some(m) = self.fxc.mods.get_mut(id) else {
                continue;
            };
            if m.vals
                .iter()
                .zip(v.iter())
                .any(|(a, b)| (a - b).abs() > 1e-6)
            {
                m.vals = v;
                moved.push((id, v));
            }
        }
        if moved.is_empty() {
            if changed_list {
                self.fxc.view.mark();
            }
            return;
        }
        self.mods_save();
        for i in 0..self.r.xc_track_count() {
            let Some(t2) = self.r.xc_track_index(i) else {
                continue;
            };
            if t2 == t {
                continue;
            }
            let map2 = self.mods_map(t2);
            if map2.pairs.is_empty() {
                continue;
            }
            let Some(fx2) = self.mods_bank_of(t2) else {
                continue;
            };
            for (id, v) in &moved {
                if let Some(s2) = map2.slot_of(*id) {
                    self.mods_write(t2, fx2, s2, *id, v);
                }
            }
        }
        self.r.mark_dirty();
    }
}
