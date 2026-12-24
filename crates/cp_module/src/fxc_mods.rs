//! LES MODULATEURS dans REAPER (la WorkStation) : des formes (`cp_shape`),
//! chacune a SA piste, dans un slot de son JSFX « FX Constellation -
//! Shapes » ([`cp_fxc::mods`]) ; une boucle devient globale sur demande.
//!
//! - Les modulateurs de la piste montree (`P_EXT:CPS_SHAPES`) : ses formes
//!   (leur nom, leur couleur, leur forme : points et reglages) et ses
//!   sources de note. Une piste neuve n'en a aucun.
//! - Les formes globales vivent dans le projet (ProjExtState), relues a
//!   chaque battement lent : un projet ouvert, un autre onglet, une
//!   annulation. Une piste qui s'en sert en a une COPIE dans un slot de son
//!   JSFX (la table global -> slot est dans la piste, `P_EXT:CPS_SHAPEMAP`) ;
//!   un reglage change sur une copie passe au global, puis a toutes ses
//!   autres copies : meme forme, meme graine, meme valeur.
//! - Reprise : un slot allume que rien ne tient devient « Shape n » ; une
//!   source de note que ses liens lisent devient a la piste.
//! - Un projet d'avant migre : ses globaux (des LFO de la banque, version 2)
//!   deviennent des formes au premier battement ; une piste, quand elle est
//!   montree (`fxc_shapes.rs`). Plus tot encore (version 1, tous les
//!   modulateurs dans le projet) : [`cp_fxc::mods_old::migrate_track`].

use cp_fxc::mods::{self, Cat, Mods, SlotMap, TrackMods};
use cp_fxc::mods_old;
use cp_fxc::slots::{Band, FxKind, band_of, shapes};
use cp_fxcview::{Ctl, ModRow};
use cp_shape::{Mode, Preset, Shape};
use cp_sys::fxc::Tk;
use cp_sys::ui::MenuEntry;

use crate::App;

impl App {
    // -----------------------------------------------------------------------
    // Lire et ecrire
    // -----------------------------------------------------------------------

    /// Les globaux du projet, relus.
    pub(crate) fn mods_load(&mut self) {
        let t = self
            .r
            .xc_proj_ext(mods::SECTION, mods::KEY)
            .unwrap_or_default();
        self.fxc.mods = Mods::from_text(&t);
    }

    /// Les globaux ecrits ; la version du modele avec eux.
    pub(crate) fn mods_save(&mut self) {
        let t = self.fxc.mods.to_text();
        self.r.xc_set_proj_ext(mods::SECTION, mods::KEY, &t);
        self.r
            .xc_set_proj_ext(mods::SECTION, mods::VERSION_KEY, mods::VERSION);
    }

    pub(crate) fn mods_map(&self, t: Tk) -> SlotMap {
        SlotMap::from_text(&self.r.xc_track_ext(t, mods::MAP_KEY).unwrap_or_default())
    }

    pub(crate) fn mods_set_map(&self, t: Tk, m: &SlotMap) {
        self.r.xc_set_track_ext(t, mods::MAP_KEY, &m.to_text());
    }

    fn own_set(&self, t: Tk, o: &TrackMods) {
        self.r.xc_set_track_ext(t, mods::TRACK_KEY, &o.to_text());
    }

    /// Les modulateurs de la piste montree, relus.
    pub(crate) fn own_load(&mut self) {
        self.fxc.own = self
            .fxc
            .tk
            .map(|t| self.own_of_track(t))
            .unwrap_or_default();
    }

    /// Les modulateurs qu'un preset emporte : ceux de la piste, et ses copies
    /// des globaux, devenues siennes (un autre projet n'a pas ces globaux).
    /// Vide : aucun.
    pub(crate) fn mods_for_preset(&self, t: Tk) -> String {
        let mut own = self.own_of_track(t);
        for (id, slot) in self.mods_map(t).pairs {
            if let Some(g) = self.fxc.mods.get(id) {
                own.add_named(slot, &g.name, g.shape.clone());
            }
        }
        own.to_text()
    }

    /// Ceux de la piste montree, ecrits (l'annulation les ramene).
    pub(crate) fn own_save(&mut self) {
        if let Some(t) = self.fxc.tk {
            self.own_set(t, &self.fxc.own);
            self.r.mark_dirty();
        }
    }

    /// La forme d'un slot telle qu'elle joue : ses points (gardes), ses
    /// reglages et son interrupteur (lus du JSFX de la piste montree). Un
    /// reglage mene (des sources, le pad) rend SA BASE (celle du modele), pas la
    /// valeur menee que le curseur porte a cet instant : une forme reecrite
    /// (un point tire, 25 fois par seconde) recrivait sinon cette valeur
    /// perimee dans le curseur mene, et la table de CP Source changeait a
    /// chaque lecture.
    fn shape_live(&self, n: usize, points_from: &Shape) -> (Shape, bool) {
        let Some(j) = self.fxc.shapes.as_ref() else {
            return (points_from.clone(), false);
        };
        let guid = self
            .fxc
            .chain
            .find(FxKind::Shapes)
            .and_then(|i| self.fxc.chain.fx.get(i))
            .map(|f| f.guid.as_str());
        let base = |p: usize| -> Option<f64> {
            let ps = self
                .fxc
                .t
                .params
                .get(&cp_fxc::model::pkey(guid?, p))
                .filter(|ps| ps.led())?;
            Some(shapes::raw(p, ps.base))
        };
        let s = cp_shape::jsfx::read(points_from, |f| {
            let p = shapes::p(n, f);
            base(p).unwrap_or_else(|| j.r(p))
        });
        (s, j.r(shapes::p(n, cp_shape::jsfx::Field::On)) > 0.5)
    }

    /// Les lignes du panneau : les modulateurs de la piste, puis les globaux
    /// (et le slot de leur copie ici).
    pub(crate) fn mods_rows(&self) -> Vec<ModRow> {
        let map = self.fxc.tk.map(|t| self.mods_map(t)).unwrap_or_default();
        let has_source = self.fxc.chain.find(FxKind::Source).is_some();
        let own = self.fxc.own.list.iter().map(|m| {
            let (shape, on) = match (&m.shape, shapes::slot(m.slot)) {
                (Some(s), Some(n)) => {
                    let (s, on) = self.shape_live(n, s);
                    (Some(s), on)
                }
                _ => (None, true),
            };
            let sustain = shape.as_ref().is_some_and(|s| s.mode == Mode::Sustain);
            ModRow {
                id: 0,
                name: m.name.clone(),
                color: m.color,
                slot: Some(m.slot),
                shape,
                on,
                // « follow AMP » : une forme SUSTAIN de la piste quand CP
                // Source est la (l'ENV 1 d'avant la suit).
                follow_amp: (m.follow_amp || (has_source && sustain)).then_some(m.follow_amp),
            }
        });
        let globals = self.fxc.mods.list.iter().map(|m| {
            let slot = map.slot_of(m.id).map(|s| shapes::code(s as usize));
            let (shape, on) = match slot.and_then(shapes::slot) {
                Some(n) => self.shape_live(n, &m.shape),
                None => (m.shape.clone(), false),
            };
            ModRow {
                id: m.id,
                name: m.name.clone(),
                color: m.color,
                slot,
                shape: Some(shape),
                on,
                follow_amp: None,
            }
        });
        own.chain(globals).collect()
    }

    /// Les lignes du panneau, gardees pour les images.
    pub(crate) fn mods_refresh_rows(&mut self) {
        let rows = self.mods_rows();
        if rows != self.fxc.mods_rows {
            self.fxc.mods_rows = rows;
            self.fxc.view.mark();
        }
        // Le choix d'un modulateur qui n'existe plus tombe (les sources de
        // note sont toujours la).
        let sel = self.fxc.view.sel_slot;
        let gone = match band_of(sel) {
            Some(Band::Shape(_)) => !self.fxc.mods_rows.iter().any(|m| m.slot == Some(sel)),
            Some(Band::Seq(_)) => self.fxc.seq.is_none(),
            _ => false,
        };
        if gone {
            self.fxc.view.sel_slot = 0;
            self.fxc.view.mark();
        }
    }

    /// Le nom d'une source sur la piste montree (un menu, un message).
    pub(crate) fn mods_name(&self, slot: i32) -> String {
        self.fxc
            .mods_rows
            .iter()
            .find(|m| m.slot == Some(slot))
            .map(|m| m.name.clone())
            .unwrap_or_else(|| match Cat::of(slot) {
                Some(_) => mods::default_name(slot),
                None => cp_fxc::slots::long_label(slot),
            })
    }

    /// Les formes de la piste montree (les siennes et les copies des
    /// globaux) : (source, nom).
    pub(crate) fn mods_shapes(&self) -> Vec<(i32, String)> {
        let mut v: Vec<(i32, String)> = self
            .fxc
            .mods_rows
            .iter()
            .filter_map(|m| {
                m.slot
                    .filter(|s| shapes::slot(*s).is_some())
                    .map(|s| (s, m.name.clone()))
            })
            .collect();
        v.sort();
        v
    }

    /// Les modulateurs ont change : les lignes, la vue, les liens.
    pub(crate) fn mods_changed(&mut self) {
        self.mods_refresh_rows();
        self.fxc_changed();
    }

    // -----------------------------------------------------------------------
    // Creer
    // -----------------------------------------------------------------------

    /// Le « + » d'une categorie. SHAPES : la premiere place vide (les quatre
    /// toujours montrees d'abord, les suivantes apres).
    pub(crate) fn mods_add(&mut self, cat: Cat) {
        match cat {
            Cat::Shape => {
                // La place de l'AMP reste a l'ampli, tant qu'il y en a d'autres.
                let amp = self.mods_amp().filter(|a| !a.1).map(|a| a.0);
                if let Some(n) = self.mods_free_slot(false, amp) {
                    self.mods_new_shape(n);
                }
            }
            Cat::Note => {
                let missing = self.fxc.own.missing_notes();
                let pick = match missing.as_slice() {
                    [] => return,
                    [one] => *one,
                    _ => {
                        let e: Vec<MenuEntry> = missing
                            .iter()
                            .map(|&s| {
                                MenuEntry::item(s as u32, mods::NOTE_MENU[(s - 231) as usize])
                            })
                            .collect();
                        let (x, y) = self.fxc.view.mouse;
                        match self.fxc_popup(x, y, &e) as i32 {
                            s @ 231..=234 => s,
                            _ => return,
                        }
                    }
                };
                self.mods_new_note(pick);
            }
            Cat::Global => self.mods_new_global(),
            Cat::Seq => {}
        }
    }

    /// Un slot libre pour une forme de la piste montree, ou pour la copie d'un
    /// global (`mods::free_slot`). Rien n'est pose : sans JSFX Shapes, aucun
    /// n'est allume. `last` : une place a ne prendre qu'en dernier.
    fn mods_free_slot(&mut self, global: bool, last: Option<u8>) -> Option<u8> {
        let t = self.fxc.tk?;
        let map = self.mods_map(t);
        let lit = self
            .shapes_fx_of(t)
            .map(|fx| self.shapes_lit(t, fx))
            .unwrap_or_default();
        let linked = mods::used_sources(&self.fxc.t);
        self.own_load();
        let free = |lit: &[u8]| mods::free_slot(&self.fxc.own, &map, lit, &linked, global);
        let kept: Vec<u8> = lit.iter().copied().chain(last).collect();
        let s = free(&kept).or_else(|| free(&lit));
        if s.is_none() {
            self.fxc_say("Sixteen shapes already on this track");
        }
        s
    }

    /// Une place de SHAPES que rien ne tient (`slot` : 301..316) ? Le panneau
    /// en montre toujours (`mods::idle_slots`) ; rien ne vit sur la piste.
    pub(crate) fn mods_idle(&self, slot: i32) -> bool {
        self.fxc.tk.is_some() && shapes::slot(slot).is_some() && !self.mods_here(slot)
    }

    /// LA SOURCE AMP de la piste montree (`mods::amp_place`) : (sa place,
    /// elle existe). Rien sans CP Source.
    pub(crate) fn mods_amp(&self) -> Option<(u8, bool)> {
        let t = self.fxc.tk?;
        self.fxc.chain.find(FxKind::Source)?;
        let map = self.mods_map(t);
        let (mut own, mut copies) = (Vec::new(), Vec::new());
        for n in 1..=shapes::SLOTS as u8 {
            if map.id_of(n).is_some() {
                copies.push(n);
            } else if let Some(m) = self.fxc.own.get(shapes::code(n as usize)) {
                own.push((n, m.follow_amp));
            }
        }
        mods::amp_place(&own, &copies)
    }

    /// Une forme neuve dans la place `n`, choisie : son editeur s'ouvre. Un
    /// pas d'annulation.
    pub(crate) fn mods_new_shape(&mut self, n: u8) {
        self.fxc_in_one_step("WorkStation: add shape", |app| {
            if app.mods_wake(n) {
                app.fxc.view.sel_slot = shapes::code(n as usize);
            }
        });
    }

    /// La forme de la place `n` (1..16) nait : un sinus en boucle, « Shape
    /// n », allumee, le JSFX Shapes pose s'il manque. La place de l'AMP :
    /// l'ampli de CP Source, qu'elle suit. Faux : elle n'a pas pu.
    pub(crate) fn mods_wake(&mut self, n: u8) -> bool {
        let (Some(t), Some(fx)) = (self.fxc.tk, self.fxc_ensure_shapes()) else {
            return false;
        };
        if self.mods_amp() == Some((n, false)) {
            if let Some(shape) = self.amp_target(t, true) {
                self.shape_put(t, fx, n as usize, &shape, true, Some(true));
                self.own_load();
                self.fxc.own.add_amp(n, shape);
                self.own_save();
                self.fxc_count("mod_amp");
                self.mods_changed();
                return true;
            }
        }
        let mut shape = Preset::Sine.shape();
        // Une graine a elle : deux formes au hasard ne tirent pas pareil.
        shape.seed = self.fxc.rng.int(1, cp_shape::model::SEED_MAX as i64) as u32;
        self.shape_put(t, fx, n as usize, &shape, true, Some(true));
        self.own_load();
        self.fxc.own.add_shape(n, shape);
        self.own_save();
        self.fxc_count("mod_shape");
        self.mods_changed();
        true
    }

    /// Une source de note posee sur la piste (la palette de PATCH), choisie.
    fn mods_new_note(&mut self, slot: i32) {
        if self.fxc.tk.is_none() {
            return;
        }
        self.fxc_in_one_step("WorkStation: add note source", |app| {
            app.mods_own_note(slot);
        });
        self.fxc.view.sel_slot = slot;
    }

    /// Une source de note devient a la piste (son premier usage : un lien, un
    /// reglage, un nom) : le JSFX Notes reste, le plan le pose s'il manque.
    pub(crate) fn mods_own_note(&mut self, slot: i32) {
        if self.fxc.tk.is_none() || self.fxc.own.has(slot) {
            return;
        }
        self.own_load();
        if !self.fxc.own.add_note(slot) {
            return;
        }
        self.own_save();
        self.fxc_count("mod_note");
        self.mods_changed();
    }

    /// « Global n » : une boucle globale neuve, posee ici et choisie.
    fn mods_new_global(&mut self) {
        self.mods_load();
        let name = self.fxc.mods.next_name("Global");
        let id = self.fxc.mods.add(&name);
        self.mods_save();
        match self.mods_place(id) {
            Some(s) => self.fxc.view.sel_slot = shapes::code(s as usize),
            // Pas de place ici : elle reste dans le projet (les autres pistes
            // la voient).
            None => self.mods_refresh_rows(),
        }
        self.fxc_count("mod_global");
        self.mods_changed();
    }

    /// La copie du global `id` sur la piste montree : son slot (pose si
    /// besoin, avec la forme du global et sa graine).
    pub(crate) fn mods_place(&mut self, id: u32) -> Option<u8> {
        let t = self.fxc.tk?;
        let shape = self.fxc.mods.get(id)?.shape.clone();
        let mut map = self.mods_map(t);
        if let Some(s) = map.slot_of(id) {
            return Some(s);
        }
        let slot = self.mods_free_slot(true, None)?;
        let fx = self.fxc_ensure_shapes()?;
        map.pairs.push((id, slot));
        self.shape_put(t, fx, slot as usize, &shape, true, Some(true));
        self.mods_set_map(t, &map);
        self.r.mark_dirty();
        self.mods_refresh_rows();
        Some(slot)
    }

    /// Les copies d'un global (sauf sur `skip`) : (piste, JSFX, slot 1..16).
    pub(crate) fn mods_copies(
        &self,
        id: u32,
        skip: Option<Tk>,
    ) -> Vec<crate::fxc_shapes::LiveCopy> {
        (0..self.r.xc_track_count())
            .filter_map(|i| self.r.xc_track_index(i))
            .filter(|&t2| Some(t2) != skip)
            .filter_map(|t2| {
                let n = self.mods_map(t2).slot_of(id)?;
                Some((t2, self.shapes_fx_of(t2)?, n as usize))
            })
            .collect()
    }

    /// La forme d'un global change : chacune de ses copies, sur chaque piste
    /// (sauf `skip`, deja ecrite), la prend (ses points si `points`).
    pub(crate) fn mods_spread(&mut self, id: u32, s: &Shape, points: bool, skip: Option<Tk>) {
        for (t2, fx, n) in self.mods_copies(id, skip) {
            self.shape_put(t2, fx, n, s, points, None);
        }
        self.r.mark_dirty();
    }

    // -----------------------------------------------------------------------
    // Global, local, retirer, renommer, eteindre
    // -----------------------------------------------------------------------

    /// Le globe de l'editeur : la boucle choisie devient globale, ou un
    /// global revient a cette piste.
    pub(crate) fn mods_toggle_global(&mut self) {
        let Some(t) = self.fxc.tk else { return };
        let code = self.fxc.view.sel_slot;
        let Some(n) = shapes::slot(code) else {
            return;
        };
        match self.mods_map(t).id_of(n as u8) {
            Some(id) => self.mods_make_local(id),
            None => self.mods_make_global(n as u8),
        }
    }

    /// Une boucle de la piste devient globale : une forme du projet avec son
    /// nom et sa forme (sa graine : son numero), dont ce slot est la premiere
    /// copie (ses liens ne bougent pas). Une forme qui suit les notes reste
    /// a sa piste.
    fn mods_make_global(&mut self, n: u8) {
        let Some(t) = self.fxc.tk else { return };
        let Some(fx) = self.shapes_fx_of(t) else {
            return;
        };
        self.own_load();
        let code = shapes::code(n as usize);
        let Some(own) = self.fxc.own.get(code).cloned() else {
            return;
        };
        let Some(pts) = own.shape.as_ref() else {
            return;
        };
        let s = self.shape_get(t, fx, n as usize, pts);
        if s.mode != Mode::Loop {
            self.fxc_say("Only a loop can become global (it follows this track's notes)");
            return;
        }
        self.mods_load();
        let unique = self.fxc.mods.unique_name(&own.name);
        let id = self.fxc.mods.add(&unique);
        let mut g = mods::as_global(s, id);
        g.seed = id;
        if let Some(m) = self.fxc.mods.get_mut(id) {
            m.shape = g.clone();
        }
        self.mods_save();
        self.fxc.own.remove(code);
        self.own_save();
        let mut map = self.mods_map(t);
        map.pairs.push((id, n));
        self.mods_set_map(t, &map);
        self.shape_put(t, fx, n as usize, &g, false, None);
        self.fxc_count("mod_make_global");
        self.mods_changed();
    }

    /// Un global revient a sa piste : il quitte le projet, et chaque piste
    /// qui en avait une copie la garde comme une forme a elle (meme slot,
    /// meme nom ; ses liens ne bougent pas).
    fn mods_make_local(&mut self, id: u32) {
        self.mods_load();
        let Some(g) = self.fxc.mods.get(id).cloned() else {
            return;
        };
        for i in 0..self.r.xc_track_count() {
            let Some(t) = self.r.xc_track_index(i) else {
                continue;
            };
            let mut map = self.mods_map(t);
            let Some(s) = map.forget(id) else {
                continue;
            };
            let mut own = self.own_of_track(t);
            own.add_named(s, &g.name, g.shape.clone());
            self.own_set(t, &own);
            self.mods_set_map(t, &map);
        }
        self.fxc.mods.remove(id);
        self.mods_save();
        self.r.mark_dirty();
        self.own_load();
        self.fxc_count("mod_make_local");
        self.mods_changed();
    }

    /// Retire un modulateur de la piste, en un pas d'annulation : ses liens se
    /// relachent, son slot s'eteint (une forme), il disparait (une des quatre
    /// premieres redevient une place vide) ; une source de note reste au
    /// panneau, sans lien ni effet.
    fn mods_remove_own(&mut self, slot: i32) {
        let label = match band_of(slot) {
            Some(Band::Note(_)) => "WorkStation: release links",
            _ => "WorkStation: remove shape",
        };
        self.fxc_in_one_step(label, |app| app.mods_remove_own_in(slot));
    }

    fn mods_remove_own_in(&mut self, slot: i32) {
        let Some(t) = self.fxc.tk else { return };
        mods::release(&mut self.fxc.t, slot);
        if let (Some(n), Some(fx)) = (shapes::slot(slot), self.shapes_fx_of(t)) {
            if let Some(g) = self.fxc.chain.fx.get(fx).map(|f| f.guid.clone()) {
                mods::release_settings(&mut self.fxc.t, &g, n);
            }
            self.r
                .xc_set_raw(t, fx, shapes::p(n, cp_shape::jsfx::Field::On), 0.0);
            self.fxc_read_shapes(true);
        }
        self.own_load();
        self.fxc.own.remove(slot);
        self.own_save();
        self.fxc_count("mod_remove");
        self.mods_changed();
    }

    /// Retire un global du projet : sur chaque piste qui en a une copie, ses
    /// liens se relachent et son slot s'eteint.
    fn mods_delete(&mut self, id: u32) {
        self.mods_load();
        for i in 0..self.r.xc_track_count() {
            let Some(t) = self.r.xc_track_index(i) else {
                continue;
            };
            let mut map = self.mods_map(t);
            let Some(s) = map.forget(id) else {
                continue;
            };
            if let Some(fx) = self.shapes_fx_of(t) {
                self.r
                    .xc_set_raw(t, fx, shapes::p(s as usize, cp_shape::jsfx::Field::On), 0.0);
            }
            self.mods_set_map(t, &map);
            self.mods_release_on(t, shapes::code(s as usize));
        }
        self.fxc.mods.remove(id);
        self.mods_save();
        self.r.mark_dirty();
        self.fxc_read_shapes(true);
        self.fxc_count("mod_delete");
        self.mods_changed();
    }

    /// Relache les liens d'une source sur une piste : la piste montree par
    /// son modele, une autre par son etat garde (ses liens dans REAPER se
    /// relachent quand elle est montree).
    fn mods_release_on(&mut self, t: Tk, slot: i32) {
        let Some(g) = self.r.xc_guid(t) else { return };
        if self.fxc.tk == Some(t) {
            mods::release(&mut self.fxc.t, slot);
            return;
        }
        let Some(mut st) = self
            .fxc_stored_at(t, &g)
            .as_deref()
            .and_then(cp_fxc::store::decode)
        else {
            return;
        };
        if mods::release(&mut st, slot) > 0 {
            self.fxc_write_state(t, &g, &cp_fxc::store::encode(&st));
        }
    }

    fn mods_rename_own(&mut self, slot: i32, name: &str) {
        self.mods_own_note(slot);
        self.own_load();
        if self.fxc.own.rename(slot, name) {
            self.own_save();
            self.mods_changed();
        }
    }

    fn mods_rename(&mut self, id: u32, name: &str) {
        self.mods_load();
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        if let Some(m) = self.fxc.mods.get_mut(id) {
            m.name = name.to_string();
        }
        self.mods_save();
        self.mods_changed();
    }

    /// L'interrupteur du modulateur choisi : une forme, son curseur « On »
    /// (une copie d'un global aussi : la piste n'entend plus sa copie) ; une
    /// source sans slot (note, voie du sequenceur), tous ses liens.
    pub(crate) fn mods_power(&mut self, slot: i32) {
        if let (Some(n), Some(t)) = (shapes::slot(slot), self.fxc.tk) {
            let Some(fx) = self.shapes_fx_of(t) else {
                return;
            };
            let p = shapes::p(n, cp_shape::jsfx::Field::On);
            let on = self.r.xc_get_raw(t, fx, p).0 > 0.5;
            self.r.xc_set_raw(t, fx, p, if on { 0.0 } else { 1.0 });
            self.fxc_read_shapes(true);
            self.mods_refresh_rows();
            self.fxc.view.mark();
            return;
        }
        let off = !mods::muted(&self.fxc.t, slot);
        if mods::set_muted(&mut self.fxc.t, slot, off) > 0 {
            self.fxc_changed();
        }
    }

    /// Le global derriere une tuile, et son nom ; `None` : rien ici (une
    /// place vide).
    fn mods_named(&self, slot: Option<i32>, id: Option<u32>) -> Option<(Option<u32>, String)> {
        let t = self.fxc.tk?;
        let gid = id.or_else(|| {
            slot.and_then(shapes::slot)
                .and_then(|n| self.mods_map(t).id_of(n as u8))
        });
        let name = match (gid, slot) {
            (Some(g), _) => self.fxc.mods.get(g).map(|m| m.name.clone()),
            (None, Some(s)) if self.mods_here(s) => Some(self.mods_name(s)),
            _ => None,
        }?;
        Some((gid, name))
    }

    /// Enleve le modulateur d'une tuile (« Remove » de son menu, Alt +
    /// clic). Un global se retire de chaque piste qui s'en sert : il
    /// demande d'abord.
    pub(crate) fn mods_erase(&mut self, slot: Option<i32>, id: Option<u32>) {
        match (self.mods_named(slot, id), slot) {
            (Some((Some(g), name)), _) => {
                let q = format!("Remove {name} from every track? Its links are released");
                if self.fxc_confirm(&q, "Remove", true) {
                    self.mods_delete(g);
                }
            }
            // Une source de note sans lien n'a rien a rendre.
            (Some((None, _)), Some(s))
                if self.fxc.own.has(s) || !matches!(band_of(s), Some(Band::Note(_))) =>
            {
                self.mods_remove_own(s)
            }
            _ => {}
        }
    }

    /// Le menu d'une tuile : `slot` (un modulateur de la piste, une copie
    /// d'un global) ou `id` (un global pas encore ici).
    pub(crate) fn mods_menu(&mut self, slot: Option<i32>, id: Option<u32>, x: f32, y: f32) {
        let Some((gid, name)) = self.mods_named(slot, id) else {
            return;
        };
        let note = gid.is_none() && matches!(slot.and_then(band_of), Some(Band::Note(_)));
        let loops = slot
            .and_then(|s| self.fxc.mods_rows.iter().find(|m| m.slot == Some(s)))
            .and_then(|m| m.shape.as_ref())
            .is_some_and(|s| s.mode == Mode::Loop);
        let mut e = vec![MenuEntry::off(name.clone()), MenuEntry::item(1, "Rename…")];
        if loops && gid.is_none() {
            e.push(MenuEntry::item(4, "Roll"));
        }
        match (gid, slot.and_then(band_of)) {
            (Some(_), Some(_)) => e.push(MenuEntry::item(2, "Make local")),
            (None, Some(Band::Shape(_))) if loops => e.push(MenuEntry::item(3, "Make global")),
            (None, Some(Band::Note(k))) => e.extend(self.mods_note_entries(k)),
            _ => {}
        }
        e.push(MenuEntry::Sep);
        e.push(if !note {
            MenuEntry::item(9, "Remove")
        } else if slot.is_some_and(|s| self.fxc.own.has(s)) {
            // Une source de note reste au panneau : ses liens partent, et son
            // effet s'il ne sert plus.
            MenuEntry::item(9, "Release links")
        } else {
            MenuEntry::off("Release links")
        });
        match self.fxc_popup(x, y, &e) {
            1 => {
                if let Some(n) = self.fxc_ask("Rename", "Name", &name) {
                    match (gid, slot) {
                        (Some(g), _) => self.mods_rename(g, &n),
                        (None, Some(s)) => self.mods_rename_own(s, &n),
                        _ => {}
                    }
                }
            }
            2 => {
                if let Some(g) = gid {
                    self.mods_make_local(g);
                }
            }
            3 => {
                if let Some(n) = slot.and_then(shapes::slot) {
                    self.mods_make_global(n as u8);
                }
            }
            4 => self.fxc_shapes_dice(slot.and_then(shapes::slot)),
            9 => self.mods_erase(slot, id),
            i @ 10..=29 => {
                if let Some(Band::Note(k)) = slot.and_then(band_of) {
                    self.fxc_in_one_step("WorkStation: note source", |app| {
                        app.mods_note_pick(k, i)
                    });
                }
            }
            _ => {}
        }
    }

    /// Le reglage d'une source de note : l'etendue des notes (NOTE) et son
    /// glisse (10.. et 20..). Sans JSFX Notes : ses defauts.
    fn mods_note_entries(&self, k: u8) -> Vec<MenuEntry> {
        use cp_fxc::slots::notes::{LO, NOTE_SET_DEFAULTS};
        let get = |p: usize| -> i64 {
            match (self.fxc.tk, self.fxc.chain.find(FxKind::Notes)) {
                (Some(t), Some(fx)) => self.r.xc_get_raw(t, fx, LO + p).0,
                _ => NOTE_SET_DEFAULTS[p],
            }
            .round() as i64
        };
        let (lo, hi, gl) = (get(0), get(1), get(2 + (k - 1) as usize));
        vec![
            MenuEntry::Sub(
                "Range".into(),
                NOTE_RANGES
                    .iter()
                    .enumerate()
                    .map(|(i, (a, b, l))| MenuEntry::check(10 + i as u32, *l, lo == *a && hi == *b))
                    .collect(),
            ),
            MenuEntry::Sub(
                "Glide".into(),
                NOTE_GLIDES
                    .iter()
                    .enumerate()
                    .map(|(i, (ms, l))| MenuEntry::check(20 + i as u32, *l, gl == *ms))
                    .collect(),
            ),
        ]
    }

    /// Un choix de ce menu : le JSFX Notes se pose s'il manque.
    fn mods_note_pick(&mut self, k: u8, id: u32) {
        self.mods_own_note(230 + k as i32);
        let (Some(t), Some(fx)) = (self.fxc.tk, self.fxc_ensure_notes()) else {
            return;
        };
        match id {
            i @ 10..=14 => {
                let (a, b, _) = NOTE_RANGES[(i - 10) as usize];
                self.r.xc_set_raw(t, fx, 4, a as f64);
                self.r.xc_set_raw(t, fx, 5, b as f64);
            }
            i @ 20..=25 => {
                self.r.xc_set_raw(
                    t,
                    fx,
                    6 + (k - 1) as usize,
                    NOTE_GLIDES[(i - 20) as usize].0 as f64,
                );
            }
            _ => {}
        }
    }

    // -----------------------------------------------------------------------
    // Le battement
    // -----------------------------------------------------------------------

    /// LA MIGRATION DU PROJET (une fois) : un projet de la version 1 (tous
    /// les modulateurs dans le projet) rend chaque copie a sa piste (la
    /// liste d'avant, `CPS_TMODS`, que la migration de la piste reprend) ;
    /// les globaux d'avant les formes (version 2) deviennent des formes.
    fn mods_migrate(&mut self) {
        let v = self.r.xc_proj_ext(mods::SECTION, mods::VERSION_KEY);
        if v.as_deref() == Some(mods::VERSION) {
            return;
        }
        let text = self
            .r
            .xc_proj_ext(mods::SECTION, mods::KEY)
            .unwrap_or_default();
        if text.trim().is_empty() {
            return;
        }
        let mut list = Mods::from_text(&text);
        if v.is_none() {
            // Version 1.
            let table = self
                .r
                .xc_proj_ext(mods::SECTION, mods::GLOBAL_KEY)
                .unwrap_or_default();
            let globals: Vec<u32> = mods_old::parse_globals(&table)
                .iter()
                .map(|p| p.1)
                .collect();
            for i in 0..self.r.xc_track_count() {
                let Some(t) = self.r.xc_track_index(i) else {
                    continue;
                };
                let mut own = mods_old::TrackMods::from_text(
                    &self
                        .r
                        .xc_track_ext(t, mods_old::TRACK_KEY)
                        .unwrap_or_default(),
                );
                let mut map = SlotMap::from_text(
                    &self
                        .r
                        .xc_track_ext(t, mods_old::MAP_KEY)
                        .unwrap_or_default(),
                );
                let used = if self.fxc.tk == Some(t) {
                    mods::used_sources(&self.fxc.t)
                } else {
                    self.r
                        .xc_guid(t)
                        .and_then(|g| self.fxc_stored_at(t, &g))
                        .as_deref()
                        .and_then(cp_fxc::store::decode)
                        .map(|st| mods::used_sources(&st))
                        .unwrap_or_default()
                };
                let m = mods_old::migrate_track(&list, &globals, &mut own, &mut map, &used);
                if m.changed {
                    self.r
                        .xc_set_track_ext(t, mods_old::TRACK_KEY, &own.to_text());
                    self.r
                        .xc_set_track_ext(t, mods_old::MAP_KEY, &map.to_text());
                }
                if let (false, Some(fx)) = (
                    m.off.is_empty(),
                    self.r.xc_fx_find(t, cp_fxc::slots::bank::LFO_NAME),
                ) {
                    for s in m.off {
                        self.r
                            .xc_set(t, fx, cp_fxc::slots::bank::on(s as usize), 0.0);
                    }
                }
            }
            mods_old::migrate_project(&mut list, &globals);
        }
        // Les globaux d'avant les formes : des formes.
        let (num, den, _) = self.r.time_sig_at(0.0);
        let bar = cp_shape::Clock::bar_of(num as f64, den as f64);
        let notes = list.convert_old(bar);
        self.fxc.mods = list;
        self.mods_save();
        self.r.mark_dirty();
        let mut log = format!(
            "FX Constellation : {} global(aux) repris en formes",
            notes.len()
        );
        for (id, a) in notes {
            for l in a {
                log.push_str(&format!("\n  - global {id}: {l}"));
            }
        }
        self.host.info(&log);
    }

    /// LE BATTEMENT DES MODULATEURS (lent, hors geste) : la migration du
    /// projet, les globaux et ceux de la piste relus, la reprise, puis une
    /// forme changee sur la copie d'un global passe au global et a toutes
    /// ses copies ; les formes qui suivent l'ampli le suivent.
    pub(crate) fn mods_tick(&mut self) {
        self.mods_migrate();
        self.mods_load();
        self.own_load();
        let Some(t) = self.fxc.tk else {
            self.mods_refresh_rows();
            return;
        };
        // Une annulation vient de changer la chaine : elle se relit, et l'etat
        // de la piste avec, avant toute reprise. Sinon les curseurs d'un
        // autre effet passaient pour des slots allumes, et le modele d'avant
        // se gardait par-dessus celui que l'annulation ramene.
        if self.fxc_quick_sig(t) != self.fxc.sig {
            self.fxc_scan_chain();
            self.fxc.links_dirty = true;
            if self.fxc.dirty_at.is_none() {
                self.fxc_reload_if_changed();
            }
            self.fxc_read_shapes(true);
        }
        let fx = self.shapes_fx_of(t);
        let mut map = self.mods_map(t);
        // Une copie d'un global disparu s'oublie (son slot, allume, est
        // repris).
        let n = map.pairs.len();
        map.pairs.retain(|p| self.fxc.mods.get(p.0).is_some());
        if map.pairs.len() != n {
            self.mods_set_map(t, &map);
            self.r.mark_dirty();
        }
        // Reprise : un slot allume sans modulateur devient « Shape n » ; une
        // source de note lue par des liens, a la piste. Pas tant qu'une
        // migration attend (ses slots seraient pris).
        if !self.fxc.shape_migrate {
            let lit = fx.map(|f| self.shapes_lit(t, f)).unwrap_or_default();
            let used = mods::used_sources(&self.fxc.t);
            let kept = std::cell::OnceCell::new();
            let shape_of = |s: u8| match fx {
                Some(f) => {
                    let kept = kept.get_or_init(|| self.shape_points_kept(t, f));
                    self.shape_of_slot(t, f, s, kept)
                }
                None => Shape::default(),
            };
            let mut own = self.fxc.own.clone();
            if own.adopt(&lit, &map, &used, &shape_of) {
                self.fxc.own = own;
                self.own_save();
                self.fxc_changed();
            }
        }
        self.mods_refresh_rows();
        let Some(fx) = fx else { return };
        // Une copie changee ici : le global la prend, ses autres copies
        // aussi.
        let mut moved: Vec<(u32, Shape)> = Vec::new();
        for &(id, s) in &map.pairs {
            let Some(g) = self.fxc.mods.get(id).map(|m| m.shape.clone()) else {
                continue;
            };
            let cur = self.shape_get(t, fx, s as usize, &g);
            if !same(&cur, &g) {
                if let Some(m) = self.fxc.mods.get_mut(id) {
                    m.shape = cur.clone();
                }
                moved.push((id, cur));
            }
        }
        if !moved.is_empty() {
            self.mods_save();
            for (id, s) in moved {
                for i in 0..self.r.xc_track_count() {
                    let Some(t2) = self.r.xc_track_index(i) else {
                        continue;
                    };
                    if t2 == t {
                        continue;
                    }
                    let Some(n) = self.mods_map(t2).slot_of(id) else {
                        continue;
                    };
                    if let Some(fx2) = self.shapes_fx_of(t2) {
                        self.shape_put(t2, fx2, n as usize, &s, false, None);
                    }
                }
            }
            self.r.mark_dirty();
            self.mods_refresh_rows();
        }
    }

    /// Un clic sur une tuile : la choisir, ou ne plus rien choisir.
    pub(crate) fn mods_pick(&mut self, slot: i32) {
        let v = &mut self.fxc.view;
        v.sel_slot = if v.sel_slot == slot { 0 } else { slot };
        v.mark();
    }

    /// Le controle d'une tuile a-t-il un menu de modulateur ?
    pub(crate) fn mods_has_menu(&self, c: &Ctl) -> bool {
        match c {
            Ctl::ModTile(_) => true,
            Ctl::Tile(s) => self.mods_here(*s),
            _ => false,
        }
    }

    /// La source `slot` est-elle un modulateur de la piste montree (une de ses
    /// formes, la copie d'un global, une source de note : toujours la) ?
    fn mods_here(&self, slot: i32) -> bool {
        matches!(band_of(slot), Some(Band::Note(_)))
            || self.fxc.mods_rows.iter().any(|m| m.slot == Some(slot))
    }
}

/// L'etendue des notes d'une source de note : (bas, haut, nom).
const NOTE_RANGES: [(i64, i64, &str); 5] = [
    (24, 96, "C1 - C7"),
    (36, 84, "C2 - C6"),
    (48, 72, "C3 - C5"),
    (12, 108, "C0 - C8"),
    (0, 127, "Full 0 - 127"),
];

/// Le glisse d'une source de note : (ms, nom).
const NOTE_GLIDES: [(i64, &str); 6] = [
    (0, "Off"),
    (10, "10 ms"),
    (30, "30 ms"),
    (100, "100 ms"),
    (300, "300 ms"),
    (1000, "1 s"),
];

/// Deux formes sont-elles les memes, a l'arrondi d'un curseur pres ?
fn same(a: &Shape, b: &Shape) -> bool {
    let near = |x: f64, y: f64| (x - y).abs() <= 1e-9 * x.abs().max(y.abs()).max(1.0);
    a.mode == b.mode
        && a.sync == b.sync
        && a.bipolar == b.bipolar
        && a.seed == b.seed
        && near(a.hz, b.hz)
        && near(a.ms, b.ms)
        && near(a.amount, b.amount)
        && near(a.smooth, b.smooth)
        && near(a.random, b.random)
        && a.points() == b.points()
}
