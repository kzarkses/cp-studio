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
//! de la session, par piste. L'instantane garde les liens de chaque bouton
//! (CP Source, le sequenceur, les formes, les macros : leurs profondeurs,
//! polarites, liens sur liens), qui suit le pad et ses axes, les sources du
//! pad ; le retour refait les liens et la table de la modulation interne de
//! CP Source (`fxc_apply`).
//!
//! UN TIRAGE SE FAIT A BLANC (`cp_fxc::rollear`) : les valeurs, puis MO, XY,
//! N et R (sur les parametres d'effets suivis et sur chaque bouton de la
//! portee) sur une copie du modele ; CP Source les joue hors ligne ; le
//! premier qui s'entend s'ecrit, d'un coup ([`App::fxc_roll_put`]). « My
//! sound » (Variation) part du DEPART que l'histoire garde, pas du tirage
//! d'avant.
//! Les effets ne s'ecoutent pas d'avance : [`App::fxc_roll_listen`] compare,
//! juste apres, la crete de la Source a celle de la piste, et retire les
//! effets qui la font taire.
//!
//! LE CARACTERE (`cp_fxc::rollkind` : Musical, Sound design, Apocalypse)
//! decide de tout le reste : la portee, les axes, jusqu'ou va chaque bouton.
//! « + 4 FX » pose aussi un lot d'effets (`fxc_batch.rs`), dans le meme pas
//! d'annulation ; leurs boutons viennent d'etre tires, ROLL les laisse. Un
//! retour dans l'histoire rend aussi le caractere du tirage, et son lot.
//!
//! Avec « Lock what I touched », un geste a la main sur des liens verrouille
//! son bouton ([`App::fxc_roll_watch`]).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Instant;

use cp_fxc::batch::{Batches, Tile};
use cp_fxc::model::{PState, Track, split_pkey};
use cp_fxc::roll::{self, Axis, Settings};
use cp_fxc::rollall::{self, Area, PadK, Snap, Sub, Undo, World, key, key::Key};
use cp_fxc::rollear::{self, Draw, Job, Player, Scene, Verdict};
use cp_fxc::rollmod;
use cp_fxc::seqclip::Pattern;
use cp_fxc::slots::{FxKind, shapes};
use cp_fxcview::panels::{SEQ, SRC, lane_base};
use cp_fxcview::{Act, Ctl, rollui};
use cp_sys::fxc::Tk;

use crate::App;

/// Un tirage qui a touche aux effets, le temps de savoir si la piste sonne
/// encore.
pub(crate) struct RollWatch {
    guid: String,
    watch: rollear::Watch,
    last: Instant,
    /// La piste d'avant le tirage, ce qu'il pouvait tirer.
    before: Snap,
    settings: Settings,
    tries: u8,
    /// Un lot d'effets (`fxc_batch.rs`) : les siens (leur numero).
    batch: Vec<u32>,
    /// Un tirage de ROLL (avec ou sans lot) ; sinon un lot seul.
    rolled: bool,
}

impl RollWatch {
    /// L'ecoute d'un lot d'effets qui vient d'arriver.
    pub(crate) fn of_batch(guid: &str, fx: Vec<u32>) -> RollWatch {
        RollWatch {
            guid: guid.to_string(),
            watch: rollear::Watch::default(),
            last: Instant::now(),
            before: Snap::default(),
            settings: Settings::default(),
            tries: 0,
            batch: fx,
            rolled: false,
        }
    }
}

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

/// Ces boutons viennent d'etre tires (un lot neuf) : ROLL les laisse.
fn leave(w: &mut World, keys: &[String]) {
    let mine = |c: &&mut rollall::Cand| keys.contains(&c.key);
    for c in w.knobs.iter_mut().filter(mine) {
        c.default_in = false;
    }
}

impl App {
    fn roll_t(&self) -> Option<Tk> {
        self.fxc.tk.filter(|&t| self.r.xc_guid(t).is_some())
    }

    /// Tout ce qu'un tirage peut prendre sur la piste montree (la recette de
    /// la vue, sur l'etat du module).
    pub(crate) fn fxc_roll_world(&self) -> World {
        self.fxc_roll_world_of(&self.fxc.t)
    }

    /// Le meme, avec un autre modele (celui que P vient de tirer).
    fn fxc_roll_world_of(&self, t: &Track) -> World {
        let p = &self.fxc;
        let s = &p.roll;
        let span = (s.base_min.min(s.base_max), s.base_min.max(s.base_max));
        let bridge = p.chain.find(FxKind::Bridge).is_some();
        let guids = self.fxc_guids();
        rollui::world(
            &rollui::Inputs {
                kind: s.kind,
                t,
                fx: &p.rows,
                source: p.source.as_ref(),
                seq: p.seq.as_ref(),
                mods: &p.mods_rows,
                macros: bridge.then_some(p.macros),
                span,
                guids: &guids,
                bpm: p.amp_tempo.bpm,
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

    /// Tous les axes armes et toute la portee (ou un seul axe), en UN pas
    /// d'annulation ; le tirage entre dans l'histoire de la piste.
    pub(crate) fn fxc_roll(&mut self, only: Option<Axis>) {
        let Some(t) = self.fxc_t() else { return };
        let guid = self.fxc.guid.clone();
        // Deux tirages coup sur coup : CP Source ne dit pas encore ce que le
        // premier lui a ecrit ; la piste est comme il l'a laissee.
        let known = self
            .fxc
            .roll_at
            .take()
            .filter(|(g, at)| *g == guid && at.elapsed().as_millis() < 700)
            .filter(|_| self.r.xc_undo_label() == rollall::UNDO_ROLL)
            .and_then(|_| Some(self.fxc.hist.get(&guid)?.current()?.snap.clone()));
        let before = known.clone().unwrap_or_else(|| self.fxc_roll_snap(None));
        let s = (*self.fxc.roll).clone();
        let around = only.is_none() && rollear::around(s.mode);
        let loose = self.fxc_roll_loose();
        let h = self.fxc.hist.entry(guid.clone()).or_default();
        let hands = h.current().and_then(|e| {
            let d = rollear::differs(&before, &e.snap, &|k| loose.contains(k))?;
            Some(format!("ROLL : depuis #{}, {d}", e.n))
        });
        let home = h.begin(before.clone(), around, &|a, b| {
            rollear::same(a, b, &|k| loose.contains(k))
        });
        if let Some(d) = hands {
            self.host.info(&format!("FX Constellation : {d}"));
        }
        // « + 4 FX » : un lot neuf avec les boutons.
        let want = match only.is_none() && s.fx_on {
            true => self
                .batch_want()
                .map_err(|why| self.fxc_say(why))
                .unwrap_or_default(),
            false => Vec::new(),
        };
        let lot = !want.is_empty();
        self.fxc.roll_watch = None;
        let (fresh, after) = rollall::one_step(self, rollall::UNDO_ROLL, |app| {
            let fresh = match lot {
                true => app.fxc_batch_with_roll(t, want),
                false => Vec::new(),
            };
            let after = app.fxc_roll_body(t, only, home.as_ref(), known.as_ref(), &fresh);
            (fresh, after)
        });
        let lot = lot.then(|| self.batch_tiles());
        self.fxc.roll_at = Some((guid.clone(), Instant::now()));
        // Un tirage qui a change les effets : la piste sonne-t-elle encore ?
        let fx = |s: &Snap| -> Vec<(String, f64)> {
            let it = s.vals.iter().filter(|(k, _)| key::is_fx(k));
            it.map(|(k, v)| (k.clone(), *v)).collect()
        };
        let touched = before.order != after.order
            || before.bypassed != after.bypassed
            || fx(&before) != fx(&after)
            || only.is_none() && s.mod_prob > 0.0;
        if touched && !after.order.is_empty() && self.fxc.source.is_some() {
            self.fxc.roll_watch = Some(RollWatch {
                guid: guid.clone(),
                watch: rollear::Watch::default(),
                last: Instant::now(),
                before,
                settings: s,
                tries: 0,
                batch: fresh,
                rolled: true,
            });
        }
        let kind = self.fxc.roll.kind();
        let h = self.fxc.hist.entry(guid).or_default();
        h.done(after);
        h.sign(kind, lot);
        self.fxc.view.mark();
    }

    /// Un tirage (dans le pas d'annulation ouvert), autour de `home` s'il en
    /// a un ; `known` : ce que le tirage d'il y a un instant a laisse ;
    /// `lot` : les effets que ce tirage vient de poser (leurs boutons sont
    /// deja tires). Rend son instantane.
    fn fxc_roll_body(
        &mut self,
        t: Tk,
        only: Option<Axis>,
        home: Option<&Snap>,
        known: Option<&Snap>,
        lot: &[u32],
    ) -> Snap {
        let mut s = (*self.fxc.roll).clone();
        let lot = self.batch_keys(lot);
        let armed: Vec<Axis> = roll::AXES
            .into_iter()
            .filter(|&a| only.map_or(s.is_armed(a), |o| o == a))
            .collect();
        let on = |a: Axis| armed.contains(&a);
        let fx_only = only == Some(Axis::Bases);
        if fx_only {
            s.set_area(Area::Fx, true);
        }
        let values = only.is_none() || fx_only;
        let (pool, fxs) = self.fxc_pool();
        // Un parametre verrouille, ou sorti de ROLL par son menu : aucun axe
        // ne le touche.
        let rows = &self.fxc.rows;
        let safe = |k: &str| rollui::axis_safe_of(s.kind, rows, k);
        let pool = rollall::axis_pool(&pool, &self.fxc.t, &safe);
        // MO sur une piste sans forme : elle en recoit une, si les formes
        // sont dans la portee. A 0 (son defaut), il ne lie rien, et le dit.
        if on(Axis::Mods) && s.mod_prob <= 0.0 {
            self.fxc_say("MO is at 0 %: drag its button");
        } else if s.idle(Axis::Ranges) && on(Axis::Ranges) {
            self.fxc_say("R is at 0: linked knobs will not move");
        }
        if on(Axis::Mods) && s.mod_prob > 0.0 && rollmod::wants_shape(&self.fxc_roll_world(), &s) {
            self.fxc_roll_wake(&s);
        }
        // LES QUATRE PLACES DE SHAPES se tirent aussi : celles qui attendent
        // naissent (la fenetre les montre, ROLL ne peut pas les ignorer).
        if values && !fx_only && s.scope_on(Area::Shp, Some(Sub::Points)) {
            self.fxc_roll_wake(&s);
        }
        let fresh = |mut w: World| {
            for c in w.knobs.iter_mut().filter(|c| c.area == Area::Src) {
                if let Some(v) = known.and_then(|k| k.vals.get(&c.key)) {
                    c.v = *v;
                }
            }
            leave(&mut w, &lot);
            w
        };
        let was = fresh(self.fxc_roll_world());
        // P d'abord : ce qui est suivi decide de ce que les autres axes
        // prennent.
        let mut model = self.fxc.t.clone();
        if on(Axis::Params) {
            roll::select(&mut model, &pool, &s, &mut self.fxc.rng);
            for k in &pool {
                if model
                    .params
                    .get(k)
                    .is_some_and(|p| p.sel && p.srcs.is_empty())
                    && !self.fxc.t.params.get(k).is_some_and(|p| p.sel)
                {
                    model.param_mut(k).base = self.fxc_read_norm(k);
                }
            }
        }
        let axes: Vec<Axis> = [Axis::Mods, Axis::Xy, Axis::Invert, Axis::Ranges]
            .into_iter()
            .filter(|a| on(*a))
            .collect();
        let mut w = fresh(self.fxc_roll_world_of(&model));
        if let Some(h) = home {
            let p = on(Axis::Params);
            let links = |k: &str| !axes.is_empty() && !(p && pool.iter().any(|x| x == k));
            (w, model) = rollear::at_home(&w, &model, &s, h, &links);
        }
        let ctx = self.fxc_roll_ctx();
        let reads = self.fxc_roll_reads(&w, &model, &s);
        // L'OREILLE : la piste telle qu'elle est, et ce qu'un tirage doit
        // rendre.
        let ear = (values || !axes.is_empty())
            .then(|| self.fxc_roll_player(t))
            .flatten()
            .map(|p| {
                let start = p.scene(&w, &model, &[], false);
                let (band, lost) = rollear::judge(&start);
                let h = self.fxc.hist.entry(self.fxc.guid.clone()).or_default();
                (p, start, h.band(band), lost)
            });
        if values && ear.as_ref().is_some_and(|e| e.3) {
            w = rollear::rescue(&w, &model, &s);
        }
        let steps = values && s.scope_on(Area::Seq, Some(Sub::Steps));
        let job = Job {
            w: &w,
            t: &model,
            pool: &pool,
            s: &s,
            ctx: &ctx,
            values,
            fx_only,
            axes: &axes,
            reads: &reads,
        };
        let rng = &mut self.fxc.rng;
        let d = match &ear {
            Some((p, start, band, _)) => {
                let (d, f) = rollear::search(*band, rollear::BUDGET, || {
                    let d = job.draw(rng);
                    let sc = p.scene(&d.world, &d.t, &d.mo.slots, steps);
                    (d, (!sc.same(start)).then_some(sc))
                });
                self.host.info(&format!(
                    "FX Constellation : ROLL, {} essai(s), {}",
                    f.tries,
                    f.db.map_or("rien a ecouter".into(), |x| format!(
                        "{x:.0} dB ({:.0} a {:.0})",
                        band.lo, band.hi
                    ))
                ));
                if f.db.is_some_and(|x| x < band.lo - 14.0) {
                    self.fxc_say("Still quiet: something locked or out of scope mutes it");
                }
                d
            }
            None => job.draw(rng),
        };
        let wrote = self.fxc_roll_put(t, &was, &d);
        if !wrote.is_empty() || !d.plan.is_empty() {
            self.fxc_count("roll_all");
        }
        if on(Axis::Bypass) {
            let en = roll::bypass(fxs.len(), s.bypass_pct, &mut self.fxc.rng);
            let set: Vec<(usize, bool)> = fxs
                .iter()
                .zip(en)
                .filter_map(|(g, e)| Some((self.fxc.chain.index_of(g)?, e)))
                .collect();
            crate::fxc_soft::switch(&self.r, t, &set);
        }
        if on(Axis::Order) && fxs.len() > 1 {
            self.fxc_shuffle(&fxs);
        }
        if self.fxc.t.tracked_count() > 0 && !self.fxc.t.pad.granular {
            self.fxc_ensure_bridge();
        }
        self.fxc_count("roll");
        self.fxc_roll_settle();
        let wrote: Vec<String> = wrote.into_iter().chain(lot).collect();
        let mut after = self.fxc_roll_after(&wrote);
        // Ce que CP Source ne dit pas encore.
        for c in d.world.knobs.iter().filter(|c| c.area == Area::Src) {
            after.vals.insert(c.key.clone(), c.v);
        }
        after
    }

    /// Les liens, la chaine qu'ils demandent (un bus pose ou retire) et
    /// l'etat, dans le meme pas d'annulation.
    pub(crate) fn fxc_roll_settle(&mut self) {
        self.fxc_scan_chain();
        self.fxc_changed();
        self.fxc_apply();
        if self.fxc_restructure() {
            self.fxc_apply();
        }
        self.fxc_save_now();
        // Un reglage dont le lien vient de partir vaut sa base : la lecture
        // d'avant tenait encore ce que sa source lui faisait jouer.
        self.fxc_refresh_js(FxKind::Seq);
        self.fxc_read_shapes(true);
        self.mods_refresh_rows();
        if let (Some(t), Some(b)) = (self.roll_t(), self.fxc.chain.find(FxKind::Bridge)) {
            for (n, m) in self.fxc.macros.iter_mut().enumerate() {
                *m = self
                    .r
                    .xc_get_raw(t, b, cp_fxc::slots::bridge::MACRO_IN + n)
                    .0;
            }
        }
    }

    /// Les parametres que la piste mene.
    fn fxc_roll_led(&self) -> impl Iterator<Item = &String> {
        let all = self.fxc.t.params.iter();
        all.filter(|(_, p)| p.sel).map(|(k, _)| k)
    }

    /// L'instantane d'apres : relu, un effet range ce qu'on lui ecrit a ses
    /// crans (`wrote` : les reglages ecrits, ou que leur lien a quittes).
    fn fxc_roll_after(&mut self, wrote: &[String]) -> Snap {
        for k in wrote.iter().filter(|k| key::is_fx(k)) {
            if self.fxc.t.params.get(k).is_some_and(|p| p.sel) {
                continue;
            }
            let v = self.fxc_read_norm(k);
            let mut rows = self.fxc.rows.iter_mut().flat_map(|r| r.params.iter_mut());
            if let Some(p) = rows.find(|p| p.key == *k) {
                p.live = v;
            }
        }
        self.fxc_roll_snap(None)
    }

    /// ECRIT UN TIRAGE sur la piste, qui est comme `was`. Les valeurs
    /// d'abord, par le modele d'avant (un reglage encore mene recoit sa
    /// base : son lien, en partant, la rend), puis les liens. Rend les cles
    /// ecrites.
    fn fxc_roll_put(&mut self, t: Tk, was: &World, d: &Draw) -> Vec<String> {
        let (now, want) = (world_vals(was), world_vals(&d.world));
        let pad = [key::pad(PadK::X), key::pad(PadK::Y)];
        let wrote: Vec<String> = want
            .iter()
            .filter(|(k, v)| now.get(*k).is_none_or(|x| (x - **v).abs() > 1e-9))
            .map(|(k, _)| k.clone())
            .collect();
        for k in wrote.iter().filter(|k| !pad.contains(k)) {
            self.fxc_roll_write(t, k, want[k]);
        }
        if wrote.iter().any(|k| pad.contains(k)) {
            self.fxc_roll_pad(want[&pad[0]], want[&pad[1]]);
        }
        self.fxc_refresh_js(FxKind::Seq);
        // Un reglage de forme encore mene : sa base aussi.
        let led: Vec<(String, f64)> = d
            .world
            .knobs
            .iter()
            .filter(|c| c.area == Area::Shp)
            .filter_map(rollear::base_of)
            .filter(|(k, v)| {
                let p = self.fxc.t.params.get(*k).filter(|p| p.sel);
                p.is_some_and(|p| (p.base - v).abs() > 1e-9)
            })
            .map(|(k, v)| (k.to_string(), v))
            .collect();
        for (k, v) in led {
            self.fxc_set_base(&k, v);
        }
        let shapes: Vec<(usize, cp_shape::Shape)> = d
            .world
            .shapes
            .iter()
            .filter(|s| !was.shapes.contains(s))
            .cloned()
            .collect();
        if !shapes.is_empty() {
            self.fxc_roll_shapes(t, &shapes);
        }
        // Un effet que son lien quitte se relit aussi : il reprend sa base.
        let freed = self.fxc_roll_led();
        let freed = freed.filter(|k| !d.t.params.get(*k).is_some_and(|p| p.sel));
        let wrote: Vec<String> = wrote.into_iter().chain(freed.cloned()).collect();
        self.fxc.t.params = d.t.params.clone();
        for slot in &d.mo.slots {
            self.fxc_arm(*slot);
        }
        if d.mo.empty {
            self.fxc_say("MO: no shape to link on this track");
        }
        wrote
    }

    /// Ce qui bouge sans qu'on y touche : les pas d'une voie qui mute, le
    /// pad qui marche, un parametre d'un effet d'un autre que rien ne suit.
    pub(crate) fn fxc_roll_loose(&self) -> BTreeSet<String> {
        let p = &self.fxc;
        let mut out = BTreeSet::new();
        for r in p.rows.iter().filter(|r| !r.house) {
            let free = |k: &str| !p.t.params.get(k).is_some_and(|s| s.sel);
            out.extend(r.params.iter().map(|x| x.key.clone()).filter(|k| free(k)));
        }
        if let Some(j) = &p.seq {
            for l in (0..9).filter(|&l| j.r(lane_base(l) + 18) > 0.0) {
                out.extend((0..16).map(|k| key::step(l, k)));
            }
        }
        let walks = p.t.pad.nav_on && p.t.pad.nav != cp_fxc::model::Nav::Manual;
        if walks || p.plan.pad_link_x || p.plan.pad_link_y {
            out.extend([key::pad(PadK::X), key::pad(PadK::Y)]);
        }
        out
    }

    // -----------------------------------------------------------------------
    // L'oreille
    // -----------------------------------------------------------------------

    /// Le son du fichier `path`, decode (garde) ; aucun : illisible, ou trop
    /// long pour l'attendre pendant un clic.
    fn fxc_roll_sound(&mut self, path: &str) -> Option<Arc<cp_source::Sample>> {
        const BYTES: u64 = 48 << 20;
        if !self.fxc.roll_sounds.contains_key(path) {
            if self.fxc.roll_sounds.len() >= 6 {
                self.fxc.roll_sounds.clear();
            }
            let s = std::fs::metadata(path)
                .is_ok_and(|m| m.len() <= BYTES)
                .then(|| std::fs::read(path).ok())
                .flatten()
                .and_then(|b| cp_source::Sample::from_wav(&b))
                .map(Arc::new);
            self.fxc.roll_sounds.insert(path.to_string(), s);
        }
        self.fxc.roll_sounds.get(path).cloned().flatten()
    }

    /// La piste, pour l'oreille : CP Source telle qu'elle est reglee (un
    /// reglage mene : sa base), ses sons, ses formes, le pattern du
    /// sequenceur. Aucune : pas de Source, ou un son qu'on ne peut pas lire
    /// (rien a juger).
    pub(crate) fn fxc_roll_player(&mut self, t: Tk) -> Option<Player> {
        use cp_source::{LAYERS, N_PARAMS, PARAMS, is_output, mailbox, modu};
        let sfx = self.fxc.chain.find(FxKind::Source)?;
        let source = self.fxc.chain.fx.get(sfx)?.guid.clone();
        let j = self.fxc.source.as_ref().filter(|j| j.enabled)?;
        // Ses boites aux lettres, ses sorties, ses profondeurs : pas des
        // reglages.
        let skip = |i: usize| {
            is_output(i) || mailbox::PARAMS.contains(&i) || (modu::MAILBOX..modu::END).contains(&i)
        };
        let mut vals: [f64; N_PARAMS] = std::array::from_fn(|i| match j.has(i) && !skip(i) {
            true => j.n(i),
            false => PARAMS[i].1,
        });
        for (k, ps) in self.fxc.t.params.iter().filter(|(_, ps)| ps.sel) {
            match split_pkey(k) {
                Some((g, i)) if g == source && i < N_PARAMS => vals[i] = ps.base,
                _ => {}
            }
        }
        let mut now = Scene::new(vals);
        for l in 0..LAYERS {
            let slot = mailbox::slot_of(self.r.xc_get(t, sfx, mailbox::PARAMS[l]));
            if slot == 0 || self.fxc.source_samples[l].is_empty() {
                continue;
            }
            let path = std::fs::read_to_string(mailbox::path(slot)).ok()?;
            if let Some(p) = mailbox::request(&path) {
                now.samples[l] = Some(self.fxc_roll_sound(p)?);
            }
        }
        now.seq = self
            .fxc
            .seq
            .as_ref()
            .filter(|j| j.enabled && j.r(0) >= 0.5 && j.has(Pattern::param_of(206)))
            .map(|j| Pattern::from_params(|p| j.r(p)));
        now.bpm = self.fxc.amp_tempo.bpm;
        now.bar = self.fxc.amp_tempo.bar;
        let playing = (1..=shapes::SLOTS)
            .filter_map(|n| Some((n, self.srcmod_shape(n)?)))
            .collect();
        Some(Player {
            now,
            source,
            chain: self.fxc.chain.clone(),
            ctx: cp_fxc::links::Ctx {
                suni: self.fxc_shape_unis(),
                ..Default::default()
            },
            shapes: playing,
            amp: self.srcmod_amp(t),
        })
    }

    /// A chaque image : la piste sonne-t-elle encore apres le dernier tirage
    /// ? La Source joue et la piste se tait : les effets se retirent, deux
    /// fois ; puis ceux d'avant reviennent ; puis leurs sorties a leur
    /// portee sure. Un geste sur la fenetre arrete la surveillance.
    pub(crate) fn fxc_roll_listen(&mut self) {
        let Some(mut rw) = self.fxc.roll_watch.take() else {
            return;
        };
        if rw.guid != self.fxc.guid || self.fxc.view.dragging() {
            return;
        }
        // Curseur presque ferme : sa crete ne dit plus rien.
        let Some(gain) = self.r.track_open(&rw.guid).filter(|g| *g > 0.02) else {
            return;
        };
        let now = Instant::now();
        let dt = now.duration_since(rw.last).as_secs_f64();
        rw.last = now;
        let src = self
            .fxc
            .source
            .as_ref()
            .map_or(0.0, |j| j.n(cp_source::p::PEAK_OUT));
        let trk = self.r.track_peak(&rw.guid) as f64 / gain;
        match rw.watch.tick(dt, src, trk) {
            Verdict::Wait => self.fxc.roll_watch = Some(rw),
            Verdict::Fine => {}
            Verdict::Lost => self.fxc_roll_fix(rw),
        }
    }

    /// Les effets du dernier tirage font taire la piste : un pas de plus de
    /// [`App::fxc_roll_listen`], dans l'histoire a la place du tirage.
    fn fxc_roll_fix(&mut self, mut rw: RollWatch) {
        let Some(t) = self.roll_t() else { return };
        rw.tries += 1;
        if !rw.rolled {
            if self.fxc_batch_quiet(&rw.batch, rw.tries) {
                rw.watch = rollear::Watch::default();
                rw.last = Instant::now();
                self.fxc.roll_watch = Some(rw);
            }
            return;
        }
        let again = rw.tries <= 2 && (rw.settings.area_on(Area::Fx) || !rw.batch.is_empty());
        if !again {
            rw.tries = rw.tries.max(3);
        }
        if rw.tries > 4 {
            self.fxc_say("Something mutes this track after the Source");
            return;
        }
        let tries = rw.tries;
        let lot = self.batch_keys(&rw.batch);
        let after = rollall::one_step(self, rollall::UNDO_ROLL, |app| {
            // Ses effets neufs se retirent avec les autres.
            if !lot.is_empty() {
                app.fxc_batch_again(t, &rw.batch, tries);
                app.fxc_read_values(true);
            }
            if tries == 3 {
                let snap = app.fxc_roll_fx_of(&rw.before);
                let led = app.fxc_roll_led().cloned().chain(lot).collect::<Vec<_>>();
                app.fxc_roll_restore(t, &snap);
                return app.fxc_roll_after(&led);
            }
            let mut was = app.fxc_roll_world();
            leave(&mut was, &lot);
            let plan = if again {
                // Depuis les effets d'avant le tirage.
                let mut w = was.clone();
                for c in w.knobs.iter_mut().filter(|c| key::is_fx(&c.key)) {
                    if let Some(v) = rw.before.vals.get(&c.key) {
                        c.v = *v;
                    }
                }
                let ctx = app.fxc_roll_ctx();
                let rng = &mut app.fxc.rng;
                rollall::plan(&w, &app.fxc.t, &rw.settings, &ctx, rng, true)
            } else {
                rollall::Plan {
                    knobs: rollear::rescue_fx(&was, &app.fxc.t),
                    ..rollall::Plan::default()
                }
            };
            let mut keys: Vec<String> = plan.knobs.iter().map(|k| k.0.clone()).collect();
            keys.extend(lot);
            for (k, v) in &plan.knobs {
                app.fxc_roll_write(t, k, *v);
            }
            app.fxc_roll_settle();
            app.fxc_roll_after(&keys)
        });
        self.fxc
            .hist
            .entry(rw.guid.clone())
            .or_default()
            .amend(after);
        self.fxc_count("roll_fx_again");
        self.fxc_say("The effects went silent: rolled again");
        rw.watch = rollear::Watch::default();
        rw.last = Instant::now();
        self.fxc.roll_watch = Some(rw);
        self.fxc.view.mark();
    }

    /// La piste d'aujourd'hui avec les effets de `before` : leurs valeurs,
    /// leurs liens, leur ordre, leurs contournements.
    fn fxc_roll_fx_of(&self, before: &Snap) -> Snap {
        let mut s = self.fxc_roll_snap(None);
        for (k, v) in s.vals.iter_mut().filter(|(k, _)| key::is_fx(k)) {
            if let Some(x) = before.vals.get(k) {
                *v = *x;
            }
        }
        if let Some(old) = cp_fxc::store::decode(&before.model) {
            let fxs = &before.order;
            let mine = |k: &str| split_pkey(k).is_some_and(|(g, _)| fxs.iter().any(|f| f == g));
            let mut m = self.fxc.t.clone();
            m.params.retain(|k, _| !mine(k));
            m.params
                .extend(old.params.into_iter().filter(|(k, _)| mine(k)));
            s.model = cp_fxc::store::encode(&m);
        }
        s.order = before.order.clone();
        s.bypassed = before.bypassed.clone();
        s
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
        let g = self.fxc_guids().shapes;
        self.fxc
            .mods_rows
            .iter()
            .filter(|m| !m.global())
            .filter_map(|m| {
                let (code, sh) = (m.slot?, m.shape.as_ref()?);
                let n = shapes::slot(code)?;
                let line = match &g {
                    Some(g) => rollear::shape_at_base(&self.fxc.t, g, n, sh),
                    None => sh.clone(),
                };
                Some((code, cp_fxc::mods::shape_line(&line)))
            })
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

    /// Revenir au tirage `i` de l'histoire de la piste : son instantane, le
    /// lot d'effets qu'il avait, en un pas d'annulation ; le caractere qui
    /// l'a fait redevient le present.
    pub(crate) fn fxc_roll_back(&mut self, i: usize) {
        let Some(t) = self.roll_t() else { return };
        let guid = self.fxc.guid.clone();
        let (_, pool) = self.fxc_pool();
        let live = self.batch_live();
        let tiles: Vec<Tile> = live.iter().map(|l| l.0).collect();
        let none = Batches::default();
        let b = self.fxc.batches.get(&guid).unwrap_or(&none);
        let Some(h) = self.fxc.hist.get_mut(&guid) else {
            return;
        };
        let lot = h.lot_back(i, b, &tiles).map(|mut l| {
            // Une tuile detachee n'est plus a ROLL : elle reste.
            let out = live.iter().filter(|(_, g)| !pool.contains(g));
            l.extend(
                out.map(|x| x.0)
                    .filter(|t| !l.iter().any(|x| x.uid == t.uid))
                    .collect::<Vec<_>>(),
            );
            l
        });
        let Some(mut snap) = h.pick(i).cloned() else {
            return;
        };
        let (n, kind) = h.current().map_or((0, None), |e| (e.n, e.kind));
        self.fxc.roll_watch = None;
        let snap = rollall::one_step(self, rollall::UNDO_BACK, |app| {
            if let Some(l) = lot {
                app.fxc_batch_back(t, l);
            }
            // Un effet remis a un GUID neuf : l'instantane parle de lui.
            if let Some(b) = app.fxc.batches.get(&guid) {
                let list = b.renamed(&snap.order, &app.batch_chain(t));
                snap.rename(&list);
            }
            app.fxc_roll_restore(t, &snap);
            snap
        });
        // Choisi : « My sound » repart de lui.
        if let Some(h) = self.fxc.hist.get_mut(&guid) {
            h.put(i, snap);
            h.start_here();
        }
        if kind.is_some_and(|k| self.fxc.roll.choose(k)) {
            self.fxc.prefs_dirty = true;
        }
        self.fxc.view.mark();
        self.fxc_count("roll_back");
        self.fxc_say(format!("back to roll #{n}"));
    }

    fn fxc_roll_restore(&mut self, t: Tk, snap: &Snap) {
        // Les valeurs d'avant le retour (le modele n'est pas encore remis).
        let now = world_vals(&self.fxc_roll_world());
        // Les valeurs avant le modele : un reglage encore mene recoit sa
        // base, que son lien rend en partant (ecrite apres, elle etait
        // perdue). Le pad apres : sa place est dans le modele.
        let (pad, vals): (Vec<_>, Vec<_>) = rollall::writes(&now, snap)
            .into_iter()
            .partition(|(k, _)| matches!(key::parse(k), Some(Key::Pad(_))));
        for (k, v) in vals {
            self.fxc_roll_write(t, &k, v);
        }
        // Le modele : les parametres suivis, leurs bases, le pad ; ce que
        // ROLL sait de chaque bouton reste (des reglages, pas un tirage).
        if let Some(mut m) = cp_fxc::store::decode(&snap.model) {
            m.rk = std::mem::take(&mut self.fxc.t.rk);
            self.fxc.t = m;
        }
        for (k, v) in pad {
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
        let set: Vec<(usize, bool)> = fxs
            .iter()
            .filter_map(|g| Some((self.fxc.chain.index_of(g)?, !snap.bypassed.contains(g))))
            .collect();
        crate::fxc_soft::switch(&self.r, t, &set);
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

    /// La valeur de chaque parametre que la modulation peut prendre (la base
    /// d'un bouton qui commence a suivre le pad ou une source).
    fn fxc_roll_reads(&self, w: &World, t: &Track, s: &Settings) -> BTreeMap<String, f64> {
        rollmod::targets(w, t, s)
            .into_iter()
            .map(|x| {
                let v = self.fxc_read_norm(&x.mkey);
                (x.mkey, v)
            })
            .collect()
    }

    /// Les places vides de SHAPES (celles que la fenetre montre) recoivent
    /// chacune une boucle tiree (`roll::roll_slot`, les reglages de MO, puis
    /// un dessin a elle). Rend combien sont nees.
    fn fxc_roll_wake(&mut self, s: &Settings) -> usize {
        let Some(t) = self.roll_t() else { return 0 };
        let map = self.mods_map(t);
        self.own_load();
        let slots = 1..=shapes::SLOTS;
        let own: Vec<u8> = slots
            .clone()
            .filter(|&n| self.fxc.own.has(shapes::code(n)) && map.id_of(n as u8).is_none())
            .map(|n| n as u8)
            .collect();
        let copies: Vec<u8> = slots
            .filter(|&n| map.id_of(n as u8).is_some())
            .map(|n| n as u8)
            .collect();
        // (La place de l'AMP reste a l'ampli de CP Source.)
        let amp = self.mods_amp().filter(|a| !a.1).map(|a| a.0);
        let mut idle = cp_fxc::mods::idle_slots(&own, &copies);
        idle.retain(|&n| Some(n) != amp);
        if idle.is_empty() || self.fxc_ensure_shapes().is_none() {
            return 0;
        }
        for &n in &idle {
            let rr = roll::roll_slot(s, &mut self.fxc.rng);
            self.fxc_roll_shape(n, &rr);
            self.fxc_count("roll_new_shape");
        }
        idle.len()
    }

    /// LE DE DE SHAPES : des formes neuves, sans toucher au son ni aux liens
    /// (ceux d'une vitesse tiree la suivent).
    /// `only` : une seule (le menu de sa tuile), sinon toutes, les places
    /// vides comprises. Un pas d'annulation.
    pub(crate) fn fxc_shapes_dice(&mut self, only: Option<usize>) {
        let s = (*self.fxc.roll).clone();
        self.fxc_in_one_step("WorkStation: roll shapes", |app| {
            if only.is_none() {
                app.fxc_roll_wake(&s);
            }
            let Some(t) = app.roll_t() else { return };
            let w = app.fxc_roll_world();
            let (mut list, beat) = (w.shapes.clone(), w.beat_ms);
            list.retain(|(n, _)| only.is_none_or(|o| o == *n));
            let list = rollall::new_shapes(&list, &app.fxc.t, s.kind, beat, &mut app.fxc.rng);
            rollear::follow_speeds(&mut app.fxc.t, &w, &list);
            app.fxc_roll_shapes(t, &list);
        });
        self.fxc.view.mark();
    }

    /// Un geste qui peut changer des liens a la main (« Lock what I
    /// touched » allume) : les parametres d'avant, a comparer apres.
    pub(crate) fn fxc_roll_watch(&self, a: &Act) -> Option<BTreeMap<String, PState>> {
        if !self.fxc.roll.lock_touched {
            return None;
        }
        let links = match a {
            Act::Drop(..) | Act::MapToggle(_) | Act::Depth(..) => true,
            Act::Value(c, _) | Act::Reset(c) => {
                matches!(c, Ctl::LinkDepth(..) | Ctl::DmodDepth(..))
            }
            Act::Click(c, _) => matches!(
                c,
                Ctl::Sel(_)
                    | Ctl::Knob(_)
                    | Ctl::Chip(..)
                    | Ctl::Src(_)
                    | Ctl::LinkRemove(..)
                    | Ctl::DmodRemove(..)
                    | Ctl::LinkPol(..)
                    | Ctl::DmodPol(..)
            ),
            Act::Menu(c, ..) => {
                matches!(c, Ctl::Knob(_) | Ctl::Src(_) | Ctl::Sel(_) | Ctl::Chip(..))
            }
            _ => false,
        };
        links.then(|| self.fxc.t.params.clone())
    }

    /// Apres un geste a la main : chaque bouton dont les liens ont change se
    /// verrouille (« Lock what I touched »), MO et XY ne le reprennent plus.
    pub(crate) fn fxc_roll_touched_links(&mut self, before: &BTreeMap<String, PState>) {
        let changed = rollmod::mod_changed(before, &self.fxc.t.params);
        if changed.is_empty() {
            return;
        }
        let g = self.fxc_guids();
        let mut any = false;
        for k in changed.iter().filter_map(|m| rollui::roll_key_of(m, &g)) {
            any |= rollall::touched(&mut self.fxc.t, &k, &self.fxc.roll);
        }
        if any {
            self.fxc.dirty_at = Some(std::time::Instant::now());
            self.fxc.view.mark();
        }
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
