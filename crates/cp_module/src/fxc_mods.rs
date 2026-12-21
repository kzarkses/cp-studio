//! LES MODULATEURS dans REAPER (la WorkStation) : un modulateur appartient a
//! SA piste ; un LFO devient global sur demande ([`cp_fxc::mods`]).
//!
//! - Les modulateurs de la piste montree (`P_EXT:CPS_TMODS`) : ses LFO (les
//!   slots de SA banque `CP_Mod LFO`), ses enveloppes (ENV 1-4 du JSFX
//!   Notes), ses sources de note. Une piste neuve n'en a aucun.
//! - Les globaux vivent dans le projet (ProjExtState), relus a chaque
//!   battement lent : un projet ouvert, un autre onglet, une annulation.
//!   Une piste qui s'en sert en a une COPIE dans un slot de sa banque (la
//!   table global -> slot est dans la piste, `P_EXT:CPS_MODMAP`) ; un
//!   reglage change sur une copie passe au global, puis a toutes ses autres
//!   copies : memes reglages, meme graine, meme valeur. Seuls les globaux se
//!   synchronisent.
//! - Reprise : un slot allume d'une piste qui n'est ni a elle ni a un global
//!   devient « LFO n » ; une enveloppe ou une source de note que ses liens
//!   lisent devient a elle.
//! - Un projet d'avant (tous les modulateurs dans le projet) migre une fois
//!   ([`cp_fxc::mods::migrate_track`]).

use cp_fxc::mods::{
    self, Cat, Mods, SETTINGS, SlotMap, TrackMods, fresh_vals, seed_param, slot_params,
};
use cp_fxc::slots::{Band, FxKind, band_of, bank};
use cp_fxcview::{Ctl, ModRow};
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

    /// Les globaux ecrits ; la version du modele avec eux (une liste sans
    /// version serait migree, et ses globaux perdus).
    fn mods_save(&mut self) {
        let t = self.fxc.mods.to_text();
        self.r.xc_set_proj_ext(mods::SECTION, mods::KEY, &t);
        self.r
            .xc_set_proj_ext(mods::SECTION, mods::VERSION_KEY, mods::VERSION);
    }

    fn mods_map(&self, t: Tk) -> SlotMap {
        SlotMap::from_text(&self.r.xc_track_ext(t, mods::MAP_KEY).unwrap_or_default())
    }

    fn mods_set_map(&self, t: Tk, m: &SlotMap) {
        self.r.xc_set_track_ext(t, mods::MAP_KEY, &m.to_text());
    }

    fn own_of(&self, t: Tk) -> TrackMods {
        TrackMods::from_text(&self.r.xc_track_ext(t, mods::TRACK_KEY).unwrap_or_default())
    }

    fn own_set(&self, t: Tk, o: &TrackMods) {
        self.r.xc_set_track_ext(t, mods::TRACK_KEY, &o.to_text());
    }

    /// Les modulateurs de la piste montree, relus.
    pub(crate) fn own_load(&mut self) {
        self.fxc.own = self.fxc.tk.map(|t| self.own_of(t)).unwrap_or_default();
    }

    /// Ceux de la piste montree, ecrits (l'annulation les ramene).
    fn own_save(&mut self) {
        if let Some(t) = self.fxc.tk {
            self.own_set(t, &self.fxc.own);
            self.r.mark_dirty();
        }
    }

    fn mods_bank_of(&self, t: Tk) -> Option<usize> {
        self.r.xc_fx_find(t, bank::LFO_NAME)
    }

    /// Les slots allumes d'une banque.
    fn mods_lit(&self, t: Tk, fx: usize) -> Vec<u8> {
        (1..=8u8)
            .filter(|&s| self.r.xc_get(t, fx, bank::on(s as usize)) > 0.5)
            .collect()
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

    /// Ecrit des reglages dans un slot, et sa graine (0 : celle du slot).
    fn mods_write(&self, t: Tk, fx: usize, slot: u8, seed: u32, vals: &[f64; SETTINGS]) {
        for (k, p) in slot_params(slot as usize).iter().enumerate() {
            self.r.xc_set(t, fx, *p, vals[k]);
        }
        self.r
            .xc_set_raw(t, fx, seed_param(slot as usize), seed as f64);
    }

    /// Les lignes du panneau : les modulateurs de la piste, puis les globaux
    /// (et le slot de leur copie ici).
    pub(crate) fn mods_rows(&self) -> Vec<ModRow> {
        let map = self.fxc.tk.map(|t| self.mods_map(t)).unwrap_or_default();
        let own = self.fxc.own.list.iter().map(|m| ModRow {
            id: 0,
            name: m.name.clone(),
            color: m.color,
            slot: Some(m.slot),
        });
        let globals = self.fxc.mods.list.iter().map(|m| ModRow {
            id: m.id,
            name: m.name.clone(),
            color: m.color,
            slot: map.slot_of(m.id).map(i32::from),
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
        // Le choix d'un modulateur qui n'existe plus tombe.
        let sel = self.fxc.view.sel_slot;
        let gone = match band_of(sel) {
            Some(Band::Lfo(_)) | Some(Band::Env(_)) | Some(Band::Note(_)) => {
                !self.fxc.mods_rows.iter().any(|m| m.slot == Some(sel))
            }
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

    /// Les LFO de la piste montree (les siens et les copies des globaux) :
    /// (slot, nom).
    pub(crate) fn mods_lfos(&self) -> Vec<(i32, String)> {
        let mut v: Vec<(i32, String)> = self
            .fxc
            .mods_rows
            .iter()
            .filter_map(|m| {
                m.slot
                    .filter(|s| (1..=8).contains(s))
                    .map(|s| (s, m.name.clone()))
            })
            .collect();
        v.sort();
        v
    }

    /// Les modulateurs ont change : les lignes, la vue, les liens.
    fn mods_changed(&mut self) {
        self.mods_refresh_rows();
        self.fxc_changed();
    }

    // -----------------------------------------------------------------------
    // Creer
    // -----------------------------------------------------------------------

    /// Le « + » d'une categorie.
    pub(crate) fn mods_add(&mut self, cat: Cat) {
        match cat {
            Cat::Lfo => self.mods_new_lfo(),
            Cat::Env => self.mods_new_env(),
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

    /// Un slot libre de la banque de la piste montree (la banque posee au
    /// besoin) : ni a elle, ni a un global, ni allume ; un slot que des
    /// liens lisent encore en dernier.
    fn mods_free_slot(&mut self) -> Option<(Tk, usize, u8)> {
        let t = self.fxc.tk?;
        let fx = self.fxc_ensure_bank()?;
        let map = self.mods_map(t);
        let lit = self.mods_lit(t, fx);
        let linked = mods::used_sources(&self.fxc.t);
        match mods::free_slot(&self.fxc.own, &map, &lit, &linked) {
            Some(s) => Some((t, fx, s)),
            None => {
                self.fxc_say("Eight LFOs already on this track");
                None
            }
        }
    }

    /// « LFO n » : un sinus neuf dans un slot libre, choisi.
    fn mods_new_lfo(&mut self) {
        let Some((t, fx, s)) = self.mods_free_slot() else {
            return;
        };
        self.mods_write(t, fx, s, 0, &fresh_vals());
        self.own_load();
        self.fxc.own.add_lfo(s);
        self.own_save();
        self.fxc_refresh_js(FxKind::Bank);
        self.fxc.view.sel_slot = s as i32;
        self.fxc_count("mod_lfo");
        self.mods_changed();
    }

    /// La prochaine enveloppe : le JSFX Notes se pose s'il manque (le plan,
    /// `Ctx::keep_notes`).
    fn mods_new_env(&mut self) {
        if self.fxc.tk.is_none() {
            return;
        }
        self.own_load();
        let Some(s) = self.fxc.own.add_env() else {
            return;
        };
        self.own_save();
        self.fxc.view.sel_slot = s;
        self.fxc_count("mod_env");
        self.mods_changed();
    }

    pub(crate) fn mods_new_note(&mut self, slot: i32) {
        if self.fxc.tk.is_none() {
            return;
        }
        self.own_load();
        if !self.fxc.own.add_note(slot) {
            return;
        }
        self.own_save();
        self.fxc.view.sel_slot = slot;
        self.fxc_count("mod_note");
        self.mods_changed();
    }

    /// « Global n » : un LFO global neuf, pose ici et choisi.
    fn mods_new_global(&mut self) {
        self.mods_load();
        let name = self.fxc.mods.next_name("Global");
        let id = self.fxc.mods.add(&name);
        self.mods_save();
        match self.mods_place(id) {
            Some(s) => self.fxc.view.sel_slot = s as i32,
            // Pas de place ici : il reste dans le projet (les autres pistes
            // le voient).
            None => self.mods_refresh_rows(),
        }
        self.fxc_count("mod_global");
        self.mods_changed();
    }

    /// La copie du global `id` sur la piste montree : son slot (pose si
    /// besoin, avec les reglages du global et sa graine).
    pub(crate) fn mods_place(&mut self, id: u32) -> Option<u8> {
        let t = self.fxc.tk?;
        let vals = self.fxc.mods.get(id)?.vals;
        let mut map = self.mods_map(t);
        if let Some(s) = map.slot_of(id) {
            return Some(s);
        }
        let (t, fx, slot) = self.mods_free_slot()?;
        map.pairs.push((id, slot));
        self.mods_write(t, fx, slot, id, &vals);
        self.mods_set_map(t, &map);
        self.r.mark_dirty();
        self.fxc_refresh_js(FxKind::Bank);
        self.mods_refresh_rows();
        Some(slot)
    }

    // -----------------------------------------------------------------------
    // Global, local, retirer, renommer, eteindre
    // -----------------------------------------------------------------------

    /// Le globe de l'editeur : le LFO choisi devient global, ou un global
    /// revient a cette piste.
    pub(crate) fn mods_toggle_global(&mut self) {
        let Some(t) = self.fxc.tk else { return };
        let Some(Band::Lfo(s)) = band_of(self.fxc.view.sel_slot) else {
            return;
        };
        match self.mods_map(t).id_of(s) {
            Some(id) => self.mods_make_local(id),
            None => self.mods_make_global(s),
        }
    }

    /// Un LFO de la piste devient global : un modulateur du projet avec son
    /// nom et ses reglages, dont ce slot est la premiere copie (ses liens ne
    /// bougent pas).
    fn mods_make_global(&mut self, s: u8) {
        let Some(t) = self.fxc.tk else { return };
        let Some(fx) = self.mods_bank_of(t) else {
            return;
        };
        self.own_load();
        let Some(name) = self.fxc.own.get(s as i32).map(|m| m.name.clone()) else {
            return;
        };
        self.mods_load();
        let unique = self.fxc.mods.unique_name(&name);
        let id = self.fxc.mods.add(&unique);
        let vals = self.mods_read(t, fx, s);
        if let Some(m) = self.fxc.mods.get_mut(id) {
            m.vals = vals;
        }
        self.mods_save();
        self.fxc.own.remove(s as i32);
        self.own_save();
        let mut map = self.mods_map(t);
        map.pairs.push((id, s));
        self.mods_set_map(t, &map);
        self.r.xc_set_raw(t, fx, seed_param(s as usize), id as f64);
        self.fxc_count("mod_make_global");
        self.mods_changed();
    }

    /// Un global revient a sa piste : il quitte le projet, et chaque piste
    /// qui en avait une copie la garde comme un LFO a elle (meme slot, meme
    /// nom ; ses liens ne bougent pas).
    fn mods_make_local(&mut self, id: u32) {
        self.mods_load();
        let Some(name) = self.fxc.mods.get(id).map(|m| m.name.clone()) else {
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
            let mut own = self.own_of(t);
            own.add_named(s, &name);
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

    /// Retire un modulateur de la piste : ses liens se relachent, son slot
    /// s'eteint (un LFO), il disparait.
    fn mods_remove_own(&mut self, slot: i32) {
        let Some(t) = self.fxc.tk else { return };
        mods::release(&mut self.fxc.t, slot);
        if let (Some(Band::Lfo(s)), Some(fx)) = (band_of(slot), self.mods_bank_of(t)) {
            self.r.xc_set(t, fx, bank::on(s as usize), 0.0);
            self.fxc_refresh_js(FxKind::Bank);
        }
        self.own_load();
        self.fxc.own.remove(slot);
        self.own_save();
        if self.fxc.view.sel_slot == slot {
            self.fxc.view.sel_slot = 0;
        }
        self.fxc_count("mod_remove");
        self.mods_changed();
    }

    /// Retire un global du projet : sur chaque piste qui en a une copie,
    /// ses liens se relachent et son slot s'eteint.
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
            if let Some(fx) = self.mods_bank_of(t) {
                self.r.xc_set(t, fx, bank::on(s as usize), 0.0);
            }
            self.mods_set_map(t, &map);
            self.mods_release_on(t, s as i32);
        }
        self.fxc.mods.remove(id);
        self.mods_save();
        self.r.mark_dirty();
        self.fxc_refresh_js(FxKind::Bank);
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

    /// L'interrupteur d'une source sans slot (enveloppe, note, sequenceur) :
    /// tous ses liens se coupent, ou reprennent.
    pub(crate) fn mods_power(&mut self, slot: i32) {
        let off = !mods::muted(&self.fxc.t, slot);
        if mods::set_muted(&mut self.fxc.t, slot, off) > 0 {
            self.fxc_changed();
        }
    }

    /// Le menu d'une tuile : `slot` (un modulateur de la piste, une copie
    /// d'un global) ou `id` (un global pas encore ici).
    pub(crate) fn mods_menu(&mut self, slot: Option<i32>, id: Option<u32>, x: f32, y: f32) {
        let Some(t) = self.fxc.tk else { return };
        let gid = id.or_else(|| {
            slot.and_then(|s| u8::try_from(s).ok())
                .filter(|s| (1..=8).contains(s))
                .and_then(|s| self.mods_map(t).id_of(s))
        });
        let name = match (gid, slot) {
            (Some(g), _) => self.fxc.mods.get(g).map(|m| m.name.clone()),
            (None, Some(s)) => self.fxc.own.get(s).map(|m| m.name.clone()),
            _ => None,
        };
        let Some(name) = name else { return };
        let notes_fx = self.fxc.chain.find(FxKind::Notes);
        let mut e = vec![MenuEntry::off(name.clone()), MenuEntry::item(1, "Rename…")];
        match (gid, slot.and_then(band_of)) {
            (Some(_), Some(_)) => e.push(MenuEntry::item(2, "Make local")),
            (None, Some(Band::Lfo(_))) => e.push(MenuEntry::item(3, "Make global")),
            (None, Some(Band::Note(k))) if notes_fx.is_some() => {
                e.extend(self.mods_note_entries(k));
            }
            _ => {}
        }
        e.push(MenuEntry::Sep);
        e.push(MenuEntry::item(9, "Remove"));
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
                if let Some(Band::Lfo(s)) = slot.and_then(band_of) {
                    self.mods_make_global(s);
                }
            }
            9 => match (gid, slot) {
                (Some(g), _) => {
                    // Un global se retire de chaque piste qui s'en sert.
                    let q = format!("Remove {name} from every track? Its links are released");
                    if self.fxc_confirm(&q, "Remove", true) {
                        self.mods_delete(g);
                    }
                }
                (None, Some(s)) => self.mods_remove_own(s),
                _ => {}
            },
            i @ 10..=29 => {
                if let Some(Band::Note(k)) = slot.and_then(band_of) {
                    self.mods_note_pick(k, i);
                }
            }
            _ => {}
        }
    }

    /// Le reglage d'une source de note : l'etendue des notes (NOTE) et son
    /// glisse (10.. et 20..).
    fn mods_note_entries(&self, k: u8) -> Vec<MenuEntry> {
        let (Some(t), Some(fx)) = (self.fxc.tk, self.fxc.chain.find(FxKind::Notes)) else {
            return Vec::new();
        };
        let lo = self.r.xc_get_raw(t, fx, 4).0.round() as i64;
        let hi = self.r.xc_get_raw(t, fx, 5).0.round() as i64;
        let gl = self.r.xc_get_raw(t, fx, 6 + (k - 1) as usize).0.round() as i64;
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

    fn mods_note_pick(&mut self, k: u8, id: u32) {
        let (Some(t), Some(fx)) = (self.fxc.tk, self.fxc.chain.find(FxKind::Notes)) else {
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

    /// LA MIGRATION d'un projet d'avant (une fois) : chaque copie d'un
    /// modulateur du projet devient un LFO de sa piste, dans le meme slot ;
    /// la liste ne garde que les globaux repris de la banque CP MOD. Un
    /// projet sans liste n'a rien a migrer (rien n'y est ecrit).
    fn mods_migrate(&mut self) {
        if self
            .r
            .xc_proj_ext(mods::SECTION, mods::VERSION_KEY)
            .as_deref()
            == Some(mods::VERSION)
        {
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
        let table = self
            .r
            .xc_proj_ext(mods::SECTION, mods::GLOBAL_KEY)
            .unwrap_or_default();
        let globals: Vec<u32> = mods::parse_globals(&table).iter().map(|p| p.1).collect();
        let mut n = 0;
        for i in 0..self.r.xc_track_count() {
            let Some(t) = self.r.xc_track_index(i) else {
                continue;
            };
            let mut own = self.own_of(t);
            let mut map = self.mods_map(t);
            // Les sources que la piste lit : son modele garde.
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
            let m = mods::migrate_track(&list, &globals, &mut own, &mut map, &used);
            if m.changed {
                self.own_set(t, &own);
                self.mods_set_map(t, &map);
                n += 1;
            }
            if let (false, Some(fx)) = (m.off.is_empty(), self.mods_bank_of(t)) {
                for s in m.off {
                    self.r.xc_set(t, fx, bank::on(s as usize), 0.0);
                }
            }
        }
        mods::migrate_project(&mut list, &globals);
        self.fxc.mods = list;
        self.mods_save();
        self.r.mark_dirty();
        self.own_load();
        self.host.info(&format!(
            "FX Constellation : modulateurs rendus a leur piste ({n} piste(s)), {} global(aux)",
            self.fxc.mods.list.len()
        ));
    }

    /// LA REPRISE DE LA BANQUE GLOBALE D'AVANT (la piste cachee CP MOD) :
    /// chaque slot global que la piste montree lit devient un global du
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
            .xc_proj_ext(mods::SECTION, mods::GLOBAL_KEY)
            .unwrap_or_default();
        let mut pairs: Vec<(i32, u32)> = mods::parse_globals(&table)
            .into_iter()
            .filter(|(_, id)| self.fxc.mods.get(*id).is_some())
            .collect();
        let mut moved = 0;
        for g in globals {
            let gi = (g - 100) as u8;
            let id = match pairs.iter().find(|p| p.0 == g) {
                Some(&(_, id)) => id,
                None => {
                    let name = self.fxc.mods.next_name("Global");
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
                continue;
            };
            moved += self.fxc.t.retarget_slot(g, s as i32);
        }
        self.r
            .xc_set_proj_ext(mods::SECTION, mods::GLOBAL_KEY, &mods::globals_text(&pairs));
        if moved > 0 {
            self.mods_changed();
        }
    }

    /// LE BATTEMENT DES MODULATEURS (lent, hors geste) : la migration, les
    /// globaux et ceux de la piste relus, la reprise, puis un reglage change
    /// sur la copie d'un global passe au global et a toutes ses copies.
    pub(crate) fn mods_tick(&mut self) {
        self.mods_migrate();
        self.mods_load();
        self.own_load();
        self.mods_adopt_global();
        let Some(t) = self.fxc.tk else {
            self.mods_refresh_rows();
            return;
        };
        let fx = self.mods_bank_of(t);
        let mut map = self.mods_map(t);
        // Une copie d'un global disparu s'oublie (son slot, allume, est
        // repris).
        let n = map.pairs.len();
        map.pairs.retain(|p| self.fxc.mods.get(p.0).is_some());
        if map.pairs.len() != n {
            self.mods_set_map(t, &map);
            self.r.mark_dirty();
        }
        // Reprise : un slot allume sans modulateur devient « LFO n » ; une
        // enveloppe ou une source de note lue par des liens, a la piste.
        let lit = fx.map(|f| self.mods_lit(t, f)).unwrap_or_default();
        let used = mods::used_sources(&self.fxc.t);
        if self.fxc.own.adopt(&lit, &map, &used) {
            self.own_save();
            self.fxc_changed();
        }
        self.mods_refresh_rows();
        let Some(fx) = fx else { return };
        // Un reglage change sur une copie d'ici : le global le prend, ses
        // autres copies aussi.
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
            Ctl::Tile(s) => self.fxc.mods_rows.iter().any(|m| m.slot == Some(*s)),
            _ => false,
        }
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
