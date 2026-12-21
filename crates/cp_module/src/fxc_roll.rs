//! ROLL partout dans REAPER (le modele : `cp_fxc::rollall` ; la vue :
//! `cp_fxcview::rollui`) : ce qu'un tirage peut prendre sur la piste, ses
//! ecritures, l'instantane de chaque tirage et le retour a l'un d'eux.
//!
//! L'HISTOIRE revient par un INSTANTANE (`rollall::Snap`) de tout ce que ROLL
//! peut toucher, pris a chaque tirage : chaque bouton (les effets, CP Source,
//! le sequenceur et ses pas, les macros, le pad), le modele de la piste (les
//! parametres suivis, leurs bases et portees), les formes, l'ordre et les
//! contournements de la chaine. Pas l'annulation de REAPER : elle defait
//! aussi les gestes faits entre deux tirages, et ne revient plus en avant
//! des qu'un nouveau geste est fait. Revenir a un tirage reecrit ce qui
//! differe, en UN pas d'annulation (Ctrl+Z le defait) ; ce que ROLL sait de
//! chaque bouton (verrous, portees) reste tel quel. L'histoire vit le temps
//! de la session, par piste.

use std::collections::BTreeMap;

use cp_fxc::rollall::{self, PadK, Snap, Undo, World, key, key::Key};
use cp_fxc::slots::{FxKind, shapes};
use cp_fxcview::panels::{SEQ, SRC, lane_base};
use cp_fxcview::{Ctl, rollui};
use cp_sys::fxc::Tk;

use crate::App;

impl Undo for App {
    fn undo_begin(&mut self) {
        self.r.xc_undo_begin();
    }
    fn undo_end(&mut self, label: &str) {
        self.r.xc_undo_end(label);
    }
}

/// Les valeurs d'un monde : chaque bouton (ceux des formes vivent dans les
/// formes), chaque pas (brut), la position du pad.
fn world_vals(w: &World) -> BTreeMap<String, f64> {
    let mut m: BTreeMap<String, f64> = w
        .knobs
        .iter()
        .filter(|c| !matches!(key::parse(&c.key), Some(Key::Shape(..))))
        .map(|c| (c.key.clone(), c.v))
        .collect();
    for l in &w.lanes {
        for (k, v) in l.vals.iter().enumerate() {
            m.insert(key::step(l.l, k), *v);
        }
    }
    if let Some(p) = &w.pad {
        m.insert(key::pad(PadK::X), p.x);
        m.insert(key::pad(PadK::Y), p.y);
    }
    m
}

impl App {
    fn roll_t(&self) -> Option<Tk> {
        self.fxc.tk.filter(|&t| self.r.xc_guid(t).is_some())
    }

    /// Tout ce qu'un tirage peut prendre sur la piste montree (la recette de
    /// la vue, sur l'etat du module).
    pub(crate) fn fxc_roll_world(&self) -> World {
        let p = &self.fxc;
        let s = &p.roll;
        let span = (s.base_min.min(s.base_max), s.base_min.max(s.base_max));
        let bridge = p.chain.find(FxKind::Bridge).is_some();
        rollui::world(
            &rollui::Inputs {
                t: &p.t,
                fx: &p.rows,
                source: p.source.as_ref(),
                seq: p.seq.as_ref(),
                mods: &p.mods_rows,
                macros: bridge.then_some(p.macros),
                span,
            },
            &|k| p.unlinkable.contains(k),
        )
    }

    /// Ce que Musical sait : la gamme du sequenceur (ou de CP Source), le
    /// tempo du projet.
    pub(crate) fn fxc_roll_ctx(&self) -> rollall::Ctx {
        let (num, den, bpm) = self.r.time_sig_at(0.0);
        rollui::ctx_of(
            self.fxc.seq.as_ref(),
            self.fxc.source.as_ref(),
            bpm.max(1.0),
            cp_shape::Clock::bar_of(num as f64, den as f64),
        )
    }

    /// Les boutons, les pas, les formes et le pad d'un tirage, ecrits. Rend
    /// les valeurs du monde apres le tirage.
    pub(crate) fn fxc_roll_plan(
        &mut self,
        t: Tk,
        s: &cp_fxc::roll::Settings,
        fx_only: bool,
    ) -> BTreeMap<String, f64> {
        let w = self.fxc_roll_world();
        let mut vals = world_vals(&w);
        let ctx = self.fxc_roll_ctx();
        let plan = rollall::plan(&w, &self.fxc.t, s, &ctx, &mut self.fxc.rng, fx_only);
        for (k, v) in &plan.knobs {
            self.fxc_roll_write(t, k, *v);
            vals.insert(k.clone(), *v);
        }
        for (l, k, v) in &plan.steps {
            self.fxc_roll_write(t, &key::step(*l, *k), *v);
            vals.insert(key::step(*l, *k), *v);
        }
        if !plan.steps.is_empty() {
            self.fxc_refresh_js(FxKind::Seq);
        }
        if !plan.shapes.is_empty() {
            self.fxc_roll_shapes(t, &plan.shapes);
        }
        if let Some((x, y)) = plan.pad {
            self.fxc_roll_pad(x, y);
            vals.insert(key::pad(PadK::X), self.fxc.t.pad.x);
            vals.insert(key::pad(PadK::Y), self.fxc.t.pad.y);
        }
        if !plan.is_empty() {
            self.fxc_count("roll_all");
        }
        vals
    }

    /// Le pad a ce point (son ancre suit). Ses deux axes menes par des
    /// sources : il ne bouge pas (sans le dire a chaque tirage).
    fn fxc_roll_pad(&mut self, x: f64, y: f64) {
        if self.fxc.plan.pad_link_x && self.fxc.plan.pad_link_y {
            return;
        }
        self.fxc.pad_target = None;
        self.fxc.t.pad.ax = x;
        self.fxc.t.pad.ay = y;
        self.fxc_pad_to(x, y);
        self.fxc_changed();
    }

    /// Une valeur de bouton ecrite par le chemin de son geste (un reglage
    /// mene garde ses sources : sa base change) ; un pas, brut.
    pub(crate) fn fxc_roll_write(&mut self, t: Tk, k: &str, v: f64) {
        let c = match key::parse(k) {
            Some(Key::Fx(..)) => Ctl::Knob(k.to_string()),
            Some(Key::Src(p)) => Ctl::Js(SRC, p),
            Some(Key::Seq(p)) => Ctl::Js(SEQ, p),
            Some(Key::Mac(n)) => Ctl::Macro(n),
            Some(Key::Pad(PadK::X)) => {
                let y = self.fxc.t.pad.y;
                self.fxc_roll_pad(v, y);
                return;
            }
            Some(Key::Pad(PadK::Y)) => {
                let x = self.fxc.t.pad.x;
                self.fxc_roll_pad(x, v);
                return;
            }
            Some(Key::Pad(pk)) => {
                rollall::pad_set(&mut self.fxc.t.pad, pk, v);
                self.fxc_changed();
                return;
            }
            Some(Key::Step(l, s)) => {
                if let Some(fx) = self.fxc.chain.find(FxKind::Seq) {
                    self.r.xc_set_raw(t, fx, lane_base(l) + s, v);
                }
                return;
            }
            _ => return,
        };
        self.fxc_value(c, v);
    }

    /// Les formes tirees (points, vitesse, reglages), ecrites dans leur slot.
    /// Une copie d'un global n'est pas a la piste : elle reste.
    fn fxc_roll_shapes(&mut self, t: Tk, list: &[(usize, cp_shape::Shape)]) {
        let Some(fx) = self.fxc.chain.find(FxKind::Shapes) else {
            return;
        };
        let map = self.mods_map(t);
        self.own_load();
        for (n, sh) in list {
            let code = shapes::code(*n);
            if map.id_of(*n as u8).is_some() || !self.fxc.own.has(code) {
                continue;
            }
            self.shape_put(t, fx, *n, sh, true, None);
            self.fxc.own.set_shape(code, sh.clone(), true);
        }
        self.own_save();
        self.mods_refresh_rows();
    }

    /// Les formes de la piste, en lignes (celles d'un instantane).
    fn fxc_roll_shape_lines(&self) -> BTreeMap<i32, String> {
        self.fxc
            .mods_rows
            .iter()
            .filter(|m| !m.global())
            .filter_map(|m| Some((m.slot?, cp_fxc::mods::shape_line(m.shape.as_ref()?))))
            .filter(|(code, _)| shapes::slot(*code).is_some())
            .collect()
    }

    /// L'instantane de la piste : ses valeurs (`vals`, sinon lues), son
    /// modele, ses formes, sa chaine.
    pub(crate) fn fxc_roll_snap(&self, vals: Option<BTreeMap<String, f64>>) -> Snap {
        let vals = vals.unwrap_or_else(|| world_vals(&self.fxc_roll_world()));
        let (_, order) = self.fxc_pool();
        let bypassed = match self.roll_t() {
            Some(t) => order
                .iter()
                .filter(|g| {
                    self.fxc
                        .chain
                        .index_of(g)
                        .is_some_and(|i| !self.r.xc_fx_enabled(t, i))
                })
                .cloned()
                .collect(),
            None => Vec::new(),
        };
        Snap {
            vals,
            model: cp_fxc::store::encode(&self.fxc.t),
            shapes: self.fxc_roll_shape_lines(),
            order,
            bypassed,
        }
    }

    /// Revenir au tirage `i` de l'histoire de la piste : son instantane, en
    /// un pas d'annulation.
    pub(crate) fn fxc_roll_back(&mut self, i: usize) {
        let Some(t) = self.roll_t() else { return };
        let guid = self.fxc.guid.clone();
        let Some(h) = self.fxc.hist.get_mut(&guid) else {
            return;
        };
        let Some(snap) = h.pick(i).cloned() else {
            return;
        };
        let n = h.current().map_or(0, |e| e.n);
        rollall::one_step(self, rollall::UNDO_BACK, |app| {
            app.fxc_roll_restore(t, &snap)
        });
        self.fxc_count("roll_back");
        self.fxc_say(format!("back to roll #{n}"));
    }

    fn fxc_roll_restore(&mut self, t: Tk, snap: &Snap) {
        // Les valeurs d'avant le retour (le modele n'est pas encore remis).
        let now = world_vals(&self.fxc_roll_world());
        // Le modele : les parametres suivis, leurs bases, le pad ; ce que
        // ROLL sait de chaque bouton reste (des reglages, pas un tirage).
        if let Some(mut m) = cp_fxc::store::decode(&snap.model) {
            m.rk = std::mem::take(&mut self.fxc.t.rk);
            self.fxc.t = m;
        }
        for (k, v) in rollall::writes(&now, snap) {
            self.fxc_roll_write(t, &k, v);
        }
        self.fxc_refresh_js(FxKind::Seq);
        // Les formes qui ont change.
        let cur = self.fxc_roll_shape_lines();
        let changed: BTreeMap<i32, String> = snap
            .shapes
            .iter()
            .filter(|(c, l)| cur.get(c) != Some(l))
            .map(|(c, l)| (*c, l.clone()))
            .collect();
        self.fxc_snapshot_shapes(t, &changed);
        // La chaine : les contournements, puis l'ordre du pool.
        let (_, fxs) = self.fxc_pool();
        for g in &fxs {
            if let Some(i) = self.fxc.chain.index_of(g) {
                let on = !snap.bypassed.contains(g);
                if self.r.xc_fx_enabled(t, i) != on {
                    self.r.xc_fx_set_enabled(t, i, on);
                }
            }
        }
        let mut order: Vec<String> = snap
            .order
            .iter()
            .filter(|g| fxs.contains(g))
            .cloned()
            .collect();
        let rest: Vec<String> = fxs.iter().filter(|g| !order.contains(g)).cloned().collect();
        order.extend(rest);
        if order != fxs {
            self.fxc_put_order(&fxs, &order);
        }
        self.fxc_scan_chain();
        self.fxc_changed();
        self.fxc_apply();
        if self.fxc_restructure() {
            self.fxc_apply();
        }
        self.fxc_save_now();
    }

    /// Un bouton tourne a la main : « Lock what I touched » le verrouille.
    pub(crate) fn fxc_roll_touched(&mut self, c: &Ctl) {
        let Some(k) = rollui::roll_key(c, self.fxc.view.sel_slot) else {
            return;
        };
        if rollall::touched(&mut self.fxc.t, &k, &self.fxc.roll) {
            self.fxc.dirty_at = Some(std::time::Instant::now());
            self.fxc.view.mark();
        }
    }

    /// Un changement du menu d'un bouton ou des reglages de ROLL.
    pub(crate) fn fxc_roll_op(&mut self, op: &rollall::Op) {
        match rollall::apply(op, &mut self.fxc.t, &mut self.fxc.roll) {
            // L'etat de la piste se garde (rien a refaire dans les liens).
            rollall::Changed::Track => self.fxc.dirty_at = Some(std::time::Instant::now()),
            rollall::Changed::Settings => self.fxc.prefs_dirty = true,
        }
        self.fxc.view.mark();
    }
}
