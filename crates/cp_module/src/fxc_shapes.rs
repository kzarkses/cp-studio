//! LES FORMES dans REAPER (la WorkStation, 21 decembre) : le JSFX « FX
//! Constellation - Shapes » est le moteur des modulateurs d'une piste (16
//! formes, `cp_shape`).
//!
//! - Sa place : apres le clavier de la fenetre (le JSFX Keys), le
//!   sequenceur et le JSFX Notes, avant l'instrument : ses formes TRIGGER,
//!   ONE-SHOT et SUSTAIN suivent les notes qui y arrivent (celles de la
//!   piste, du clavier de la fenetre et du sequenceur), comme les sources du
//!   JSFX Notes.
//! - Une forme s'ecrit : ses reglages par les curseurs du slot (valeurs
//!   brutes, seulement ce qui differe), ses points par LE CANAL VIVANT
//!   (`cp_shape::live` : la memoire partagee gmem ; la cle de l'instance lue
//!   dans son curseur, une region donnee par le sien ; aucun fichier). Un
//!   REAPER sans gmem pour les extensions, une instance compilee avant le
//!   canal : la boite aux lettres (`cp_shape::mailbox`,
//!   `Data/CP_Studio/shapes/shape_<n>.txt` puis `n` dans « Points », relue
//!   par @slider). Le JSFX garde ses points dans son etat : un projet
//!   rouvert, une annulation les retrouvent.
//! - UN GESTE DU GRAND EDITEUR (une ecriture par image au plus) n'ecrit que
//!   ses points, par le canal ([`App::shape_draw`]) : aucun reglage relu ni
//!   recrit, aucune relecture du slot, ni la piste, ni les liens. Le
//!   relachement fait tout cela, et son pas d'annulation. Le journal dit ce
//!   que le geste a coute (une ligne « Shapes, un geste »).
//! - Chaque image lit la sortie et la tete de lecture des formes allumees
//!   (deux curseurs par forme) : le point des tuiles, la tete de l'editeur.
//! - LA MIGRATION d'une piste d'avant ([`App::fxc_shapes_migrate`]) : ses LFO
//!   (la banque `CP_Mod LFO`), ses enveloppes ENV 1-4 (le JSFX Notes) et les
//!   globaux de la piste cachee CP MOD deviennent des formes, au meme son,
//!   en un pas d'annulation ; les liens suivent ; la banque part (gardee
//!   contournee si une automation la tient). Une fois par piste : une piste
//!   migree n'a plus rien d'avant.

use cp_fxc::migrate::{CodeMap, Env, Lfo, bank_dest, is_old_code};
use cp_fxc::model::{PState, pkey, split_pkey};
use cp_fxc::mods::{self, OldEnv, OldLfo, SlotMap, TrackMods};
use cp_fxc::mods_old;
use cp_fxc::slots::{FxKind, bank, notes, shapes};
use std::time::{Duration, Instant};

use cp_shape::jsfx::{self as sj, Field};
use cp_shape::{Mode, Shape, live, mailbox, rate};
use cp_sys::fxc::{Gmem, Tk};

use crate::App;

/// La copie d'un global sur une piste : (piste, JSFX, slot 1..16).
pub(crate) type LiveCopy = (Tk, usize, usize);

/// gmem vue par le canal vivant.
struct G<'a>(&'a Gmem);

impl live::Mem for G<'_> {
    fn read(&self, i: usize) -> f64 {
        self.0.read(i)
    }
    fn write(&self, i: usize, v: f64) {
        self.0.write(i, v)
    }
}

/// CE QU'UN GESTE A COUTE (le grand editeur, le puits de l'ampli) : ses
/// ecritures, ses images, ses mouvements de souris, et le trafic vers
/// REAPER (`cp_sys::reaper::api_lookups`). Une ligne au journal a la fin.
#[derive(Debug)]
pub(crate) struct Probe {
    start: Instant,
    writes: Took,
    live: u32,
    boxed: u32,
    lookups: u64,
    end: Option<(Duration, u64)>,
    pub(crate) frames: Took,
    pub(crate) moves: Took,
}

/// Un compte de durees : combien, la somme, la pire.
#[derive(Debug, Default)]
pub(crate) struct Took {
    n: u32,
    sum: Duration,
    max: Duration,
}

impl Took {
    pub(crate) fn add(&mut self, d: Duration) {
        self.n += 1;
        self.sum += d;
        self.max = self.max.max(d);
    }

    fn say(&self) -> String {
        let ms = |d: Duration| d.as_secs_f64() * 1000.0;
        format!(
            "{} ({:.3} ms en moyenne, pire {:.3})",
            self.n,
            ms(self.sum) / self.n.max(1) as f64,
            ms(self.max)
        )
    }
}

impl Probe {
    /// Les ecritures du geste : (par le canal vivant, par la boite aux
    /// lettres).
    pub(crate) fn ways(&self) -> (u32, u32) {
        (self.live, self.boxed)
    }

    fn new() -> Probe {
        Probe {
            start: Instant::now(),
            writes: Took::default(),
            live: 0,
            boxed: 0,
            lookups: 0,
            end: None,
            frames: Took::default(),
            moves: Took::default(),
        }
    }

    /// La ligne du journal.
    fn line(&self) -> String {
        let per = self.lookups as f64 / self.writes.n.max(1) as f64;
        let end = self.end.map_or(String::new(), |(d, l)| {
            format!(
                " ; la fin {:.2} ms ({l} appels a REAPER)",
                d.as_secs_f64() * 1000.0
            )
        });
        format!(
            "Shapes, un geste de {:.2} s : {} ecritures pendant le geste, {per:.0} appels a REAPER chacune (canal vivant {}, boite aux lettres {}){end} ; {} images ; {} mouvements de la souris",
            self.start.elapsed().as_secs_f64(),
            self.writes.say(),
            self.live,
            self.boxed,
            self.frames.say(),
            self.moves.say(),
        )
    }
}

impl App {
    // -----------------------------------------------------------------------
    // Le JSFX
    // -----------------------------------------------------------------------

    /// La place du JSFX Shapes : apres le clavier, le sequenceur et le JSFX
    /// Notes (le MIDI qui les traverse), avant l'instrument.
    pub(crate) fn fxc_shapes_at(&self) -> usize {
        self.fxc
            .chain
            .fx
            .iter()
            .rposition(|f| {
                matches!(
                    f.kind,
                    Some(FxKind::Keys) | Some(FxKind::Seq) | Some(FxKind::Notes)
                )
            })
            .map_or(0, |i| i + 1)
    }

    /// Le JSFX Shapes de la piste montree (pose s'il manque, tous ses slots
    /// eteints). Rend sa place.
    pub(crate) fn fxc_ensure_shapes(&mut self) -> Option<usize> {
        if let Some(i) = self.fxc.chain.find(FxKind::Shapes) {
            return Some(i);
        }
        let at = self.fxc_shapes_at();
        let i = self.fxc_insert(shapes::ADD, Some(at))?;
        self.fxc_count("shapes");
        self.fxc_read_shapes(true);
        Some(i)
    }

    /// Le JSFX Shapes d'une piste (la montree par sa chaine lue).
    pub(crate) fn shapes_fx_of(&self, t: Tk) -> Option<usize> {
        if self.fxc.tk == Some(t) {
            return self.fxc.chain.find(FxKind::Shapes);
        }
        self.r.xc_fx_find(t, shapes::NAME)
    }

    /// Les slots allumes (1..16) du JSFX d'une piste.
    pub(crate) fn shapes_lit(&self, t: Tk, fx: usize) -> Vec<u8> {
        (1..=shapes::SLOTS as u8)
            .filter(|&n| self.r.xc_get_raw(t, fx, shapes::p(n as usize, Field::On)).0 > 0.5)
            .collect()
    }

    /// Relit le JSFX Shapes de la piste montree : tout (`full`), sinon la
    /// sortie et la tete des slots allumes. Rend vrai si une valeur bouge.
    pub(crate) fn fxc_read_shapes(&mut self, full: bool) -> bool {
        let (Some(t), Some(fx)) = (self.fxc.tk, self.fxc.chain.find(FxKind::Shapes)) else {
            let had = self.fxc.shapes.is_some();
            self.fxc.shapes = None;
            return had;
        };
        let prev = self.fxc.shapes.take();
        let outs: Vec<usize> = (1..=shapes::SLOTS)
            .filter(|&n| {
                prev.as_ref()
                    .is_none_or(|j| j.r(shapes::p(n, Field::On)) > 0.5)
            })
            .flat_map(|n| [shapes::out(n), shapes::p(n, Field::Phase)])
            .collect();
        let j = self.fxc_read_js(t, fx, false, full || prev.is_none(), prev.as_ref(), &outs);
        let moved = prev.as_ref() != Some(&j);
        self.fxc.shapes = Some(j);
        moved
    }

    /// Relit les curseurs du slot `n` seul (une forme vient d'y etre
    /// ecrite, les autres n'ont pas bouge) : 26 appels a REAPER au lieu de
    /// 418 a chaque ecriture d'un geste (25 par seconde). Une premiere
    /// lecture, ou un JSFX d'une autre taille : tout.
    fn fxc_read_shape_slot(&mut self, fx: usize, n: usize) {
        let Some(t) = self.fxc.tk else { return };
        let np = self.r.xc_param_count(t, fx);
        match self.fxc.shapes.take() {
            Some(prev) if prev.raw.len() == np => {
                let ps: Vec<usize> = Field::ALL.iter().map(|&f| shapes::p(n, f)).collect();
                let j = self.fxc_read_js(t, fx, false, false, Some(&prev), &ps);
                self.fxc.shapes = Some(j);
            }
            _ => {
                self.fxc_read_shapes(true);
            }
        }
    }

    /// Le menage des boites, une fois par session : un fichier de plus d'une
    /// heure n'est plus lu par personne (chaque JSFX garde ses points dans
    /// son etat ; une boite ne sert que le temps d'etre lue).
    fn shape_sweep(&mut self, res: &std::path::Path) {
        if self.fxc.shape_swept {
            return;
        }
        self.fxc.shape_swept = true;
        let Ok(rd) = std::fs::read_dir(mailbox::dir(res)) else {
            return;
        };
        let old = std::time::Duration::from_secs(3600);
        for e in rd.flatten() {
            let name = e.file_name();
            let name = name.to_string_lossy();
            if !(name.starts_with("shape_") && name.ends_with(".txt")) {
                continue;
            }
            let stale = e
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|age| age > old);
            if stale {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }

    /// La boite aux lettres suivante : jamais 0, jamais la valeur courante
    /// du slot (une meme valeur ne relit rien).
    fn shape_box(&mut self, cur: u32) -> u32 {
        loop {
            let n = mailbox::next(self.fxc.shape_box);
            self.fxc.shape_box = n;
            if n != cur {
                return n;
            }
        }
    }

    /// La base (normalisee) d'un reglage d'un slot que des liens menent :
    /// le lien la porte ; rien s'il n'est pas mene.
    fn shape_base(&self, t: Tk, fx: usize, p: usize) -> Option<f64> {
        let modded = self
            .r
            .xc_cfg(t, fx, &format!("param.{p}.mod.active"))
            .is_some_and(|s| s.trim() == "1");
        modded.then(|| self.fxc_base(t, fx, p)).flatten()
    }

    /// Un reglage d'un slot que des liens menent : sa base (le lien la
    /// porte), sinon sa valeur.
    fn shape_raw(&self, t: Tk, fx: usize, p: usize) -> f64 {
        match self.shape_base(t, fx, p) {
            Some(b) => shapes::raw(p, b),
            None => self.r.xc_get_raw(t, fx, p).0,
        }
    }

    /// La forme du slot `n` : ses reglages lus (a leur base s'ils sont
    /// menes), ses points ceux de `points_from` (le JSFX ne les rend pas).
    pub(crate) fn shape_get(&self, t: Tk, fx: usize, n: usize, points_from: &Shape) -> Shape {
        sj::read(points_from, |f| self.shape_raw(t, fx, shapes::p(n, f)))
    }

    /// LE CANAL VIVANT : les points de `s` dans le slot `n` (1..16) du JSFX
    /// `fx` de la piste `t`, par gmem (`cp_shape::live`) : la cle de
    /// l'instance (son curseur), sa region (son curseur ; une neuve si elle
    /// n'est plus a elle : un effet duplique, un projet rouvert, une region
    /// reprise), puis le slot. Deux lectures de curseur, aucun fichier.
    /// Faux : pas de canal (un REAPER sans gmem pour les extensions, une
    /// instance compilee avant lui, sans cle).
    fn shape_send_live(&mut self, t: Tk, fx: usize, n: usize, s: &Shape) -> bool {
        let r = self.r;
        let Some(key) = live::is_key(r.xc_get_raw(t, fx, sj::KEY).0) else {
            return false;
        };
        let Some(g) = r.xc_gmem(live::NAME_Z) else {
            return false;
        };
        let m = G(g);
        let region = match live::is_region(r.xc_get_raw(t, fx, sj::REGION).0) {
            Some(rg) if live::owned(&m, rg, key) => rg,
            _ => {
                let rg = live::claim(&m, key);
                r.xc_set_raw(t, fx, sj::REGION, rg as f64);
                rg
            }
        };
        live::put(&m, region, n - 1, key, s);
        if let Some(p) = self.fxc.probe.as_mut() {
            p.live += 1;
        }
        true
    }

    /// LA BOITE AUX LETTRES (sans canal vivant) : le texte de la forme dans
    /// un fichier neuf, son numero dans le curseur « Points » (le JSFX la
    /// relit dans @slider), l'ancienne boite du slot effacee.
    fn shape_box_put(&mut self, t: Tk, fx: usize, n: usize, s: &Shape) {
        let r = self.r;
        let pp = shapes::p(n, Field::Points);
        let cur = r.xc_get_raw(t, fx, pp).0.round().max(0.0) as u32;
        let k = self.shape_box(cur);
        let res = r.resource_path();
        let wrote = res.as_ref().is_some_and(|res| {
            let _ = std::fs::create_dir_all(mailbox::dir(res));
            self.shape_sweep(res);
            std::fs::write(mailbox::path(res, k), mailbox::text(s)).is_ok()
        });
        if wrote {
            r.xc_set_raw(t, fx, pp, k as f64);
            // L'ancienne boite du slot ne sert plus : le JSFX garde ses
            // points dans son etat (@serialize) et lit la nouvelle. Sans ce
            // menage, un geste laisserait un fichier par image.
            if let Some(res) = res.as_ref().filter(|_| cur != 0 && cur != k) {
                let _ = std::fs::remove_file(mailbox::path(res, cur));
            }
            if let Some(p) = self.fxc.probe.as_mut() {
                p.boxed += 1;
            }
        } else {
            self.host
                .error("FX Constellation : boite aux lettres des formes non ecrite");
        }
    }

    /// Les points d'une forme, par le canal vivant, sinon la boite aux
    /// lettres.
    fn shape_points(&mut self, t: Tk, fx: usize, n: usize, s: &Shape) {
        if !self.shape_send_live(t, fx, n, s) {
            self.shape_box_put(t, fx, n, s);
        }
    }

    /// ECRIT une forme dans le slot `n` (1..16) : ses reglages (seulement ce
    /// qui differe), ses points par le canal vivant (`points`), son
    /// interrupteur (`on`).
    ///
    /// UN REGLAGE QUE DES SOURCES MENENT se compare a sa BASE et s'ecrit dans
    /// son lien (`mod.baseline`), jamais dans le curseur : celui-ci porte la
    /// valeur menee, qui bouge a chaque bloc. Avant, chaque ecriture d'un
    /// geste (25 par seconde) la trouvait differente et y recrivait une valeur
    /// menee perimee : l'amount ou la vitesse menes sautaient.
    pub(crate) fn shape_put(
        &mut self,
        t: Tk,
        fx: usize,
        n: usize,
        s: &Shape,
        points: bool,
        on: Option<bool>,
    ) {
        let r = self.r;
        let guid = (self.fxc.tk == Some(t))
            .then(|| self.fxc.chain.fx.get(fx).map(|f| f.guid.clone()))
            .flatten();
        for f in sj::SETTINGS {
            let p = shapes::p(n, f);
            let v = sj::value(s, f);
            match self.shape_base(t, fx, p) {
                Some(b) => {
                    let nb = shapes::norm(p, v);
                    if (b - nb).abs() > 1e-8 {
                        self.fxc_put_base(t, fx, p, nb);
                        // Le modele de la piste montree suit son lien.
                        if let Some(k) = guid.as_ref().map(|g| pkey(g, p)) {
                            if let Some(ps) = self.fxc.t.params.get_mut(&k) {
                                ps.base = nb;
                            }
                            self.fxc.seen_base.insert(k, nb);
                        }
                    }
                }
                None => {
                    if (r.xc_get_raw(t, fx, p).0 - v).abs() > 1e-9 {
                        r.xc_set_raw(t, fx, p, v);
                    }
                }
            }
        }
        if points {
            self.shape_points(t, fx, n, s);
            // REAPER ne sait pas qu'un effet a change si aucun de ses
            // curseurs n'est ecrit : les points passes par gmem, le pas
            // d'annulation gardait l'etat d'avant, et Ctrl+Z ne rendait rien.
            // Un curseur reecrit a sa valeur le lui dit.
            let rg = r.xc_get_raw(t, fx, sj::REGION).0;
            r.xc_set_raw(t, fx, sj::REGION, rg);
        }
        if let Some(o) = on {
            r.xc_set_raw(t, fx, shapes::p(n, Field::On), o as u8 as f64);
        }
        if self.fxc.tk == Some(t) {
            self.fxc_read_shape_slot(fx, n);
        }
        // Sa copie dans CP Source (la modulation interne) suit.
        self.srcmod_patch(t, n, s);
    }

    /// Les polarites des formes de la piste montree (vrai : unipolaire).
    pub(crate) fn fxc_shape_unis(&self) -> [bool; shapes::SLOTS] {
        std::array::from_fn(|i| {
            self.fxc
                .shapes
                .as_ref()
                .is_some_and(|j| j.r(shapes::p(i + 1, Field::Polarity)) < 0.5)
        })
    }

    // -----------------------------------------------------------------------
    // L'editeur compact
    // -----------------------------------------------------------------------

    /// La forme choisie : (piste, effet, slot 1..16, forme telle qu'elle
    /// joue, global qu'elle copie).
    pub(crate) fn sel_shape(&self) -> Option<(Tk, usize, usize, Shape, Option<u32>)> {
        let t = self.fxc.tk?;
        let code = self.fxc.view.sel_slot;
        let n = shapes::slot(code)?;
        let fx = self.fxc.chain.find(FxKind::Shapes)?;
        let row = self.fxc.mods_rows.iter().find(|m| m.slot == Some(code))?;
        let s = row.shape.clone()?;
        Some((t, fx, n, s, row.global().then_some(row.id)))
    }

    /// UN GESTE DE L'EDITEUR sur la forme choisie : `f` la change (vrai : un
    /// dessin neuf, la forme cesse de suivre l'ampli) ; la forme s'ecrit
    /// (ses points si `points`), et la garde la suit : la piste, ou le global
    /// et toutes ses copies.
    pub(crate) fn shape_edit(&mut self, points: bool, f: impl FnOnce(&mut Shape) -> bool) {
        let Some((t, fx, n, mut s, gid)) = self.sel_shape() else {
            return;
        };
        let drawn = f(&mut s);
        if gid.is_some() && s.mode != Mode::Loop {
            self.fxc_say("A global shape loops: every track plays it in time");
            s.mode = Mode::Loop;
        }
        s.validate();
        self.shape_put(t, fx, n, &s, points, None);
        let code = shapes::code(n);
        match gid {
            Some(id) => {
                self.mods_load();
                if let Some(m) = self.fxc.mods.get_mut(id) {
                    m.shape = s.clone();
                }
                self.mods_save();
                self.mods_spread(id, &s, points, Some(t));
            }
            // La piste garde la forme quand ses points changent (ou qu'elle
            // cesse de suivre l'ampli) ; un reglage seul vit dans le curseur
            // (pas d'ecriture de la piste a chaque mouvement de la souris).
            None if points || drawn => {
                self.own_load();
                self.fxc.own.set_shape(code, s, drawn);
                self.own_save();
            }
            None => {}
        }
        self.mods_refresh_rows();
        // La polarite change le neutre des liens.
        self.fxc_changed();
    }

    /// LE GRAND EDITEUR ecrit la forme `slot` (la choisie) : ses points et
    /// son point SUSTAIN, faits par `cp_shape::edit` dans la vue, par le
    /// chemin de toujours (la boite aux lettres, la piste ou le global). La
    /// fin d'un geste (`end`) est un pas d'annulation de REAPER : Ctrl+Z rend
    /// la forme d'avant le geste (le JSFX garde ses points dans son etat, la
    /// piste sa liste). Les ecritures du geste en cours n'en font pas : le
    /// son suit, l'annulation ne retient que le geste entier.
    pub(crate) fn shape_draw(&mut self, slot: i32, s: &Shape, end: bool) {
        let t0 = Instant::now();
        let l0 = cp_sys::reaper::api_lookups();
        if !end && self.fxc.probe.is_none() {
            self.fxc.probe = Some(Probe::new());
        }
        if slot == cp_fxcview::amp::AMP_SLOT {
            // L'ampli de CP Source (le puits de la bande AMP, le grand
            // editeur ouvert sur lui).
            self.amp_draw(s, end);
        } else if slot == self.fxc.view.sel_slot && self.sel_shape().is_some() {
            if end {
                let r = self.r;
                r.xc_undo_begin();
                self.shape_edit(true, |cur| {
                    cur.set_points(s.points());
                    cur.sus = s.sus.min(cur.len().saturating_sub(1));
                    true
                });
                self.srcmod_sync(true);
                r.xc_undo_end("WorkStation: edit shape");
                self.fxc_count("shape_draw");
            } else {
                self.shape_draw_live(s);
            }
        }
        let (d, l) = (t0.elapsed(), cp_sys::reaper::api_lookups() - l0);
        if end {
            self.fxc.live_copies = None;
            if let Some(mut p) = self.fxc.probe.take() {
                p.end = Some((d, l));
                self.host.info(&p.line());
            }
        } else if let Some(p) = self.fxc.probe.as_mut() {
            p.writes.add(d);
            p.lookups += l;
        }
    }

    /// UNE ECRITURE PENDANT UN GESTE (une par image au plus) : les points
    /// seuls, par le canal vivant ; les reglages n'ont pas change (ni relus
    /// ni recrits), le slot ne se relit pas, ni la piste ni les liens ne
    /// s'ecrivent (le relachement le fait, et son pas d'annulation). La
    /// ligne du modulateur suit (la table de CP Source la lit), et les
    /// copies d'un global sur les autres pistes (leur liste faite une fois
    /// par geste).
    fn shape_draw_live(&mut self, s: &Shape) {
        let Some((t, fx, n, mut cur, gid)) = self.sel_shape() else {
            return;
        };
        cur.set_points(s.points());
        cur.sus = s.sus.min(cur.len().saturating_sub(1));
        cur.validate();
        self.shape_points(t, fx, n, &cur);
        if let Some(id) = gid {
            let copies = match self.fxc.live_copies.take() {
                Some((i, c)) if i == id => c,
                _ => self.mods_copies(id, Some(t)),
            };
            for &(t2, fx2, n2) in &copies {
                self.shape_points(t2, fx2, n2, &cur);
            }
            self.fxc.live_copies = Some((id, copies));
        }
        let code = shapes::code(n);
        if let Some(row) = self.fxc.mods_rows.iter_mut().find(|m| m.slot == Some(code)) {
            row.shape = Some(cur);
        }
        // La table de CP Source suit au battement.
        self.fxc.srcmod_dirty = true;
    }

    /// SYNC du grand editeur : la forme se cale sur le tempo (la division la
    /// plus proche de sa vitesse, ou de sa duree, au tempo du moment), ou
    /// redevient libre (la vitesse, ou la duree, de sa division) : la forme
    /// garde son allure (`cp_shape::rate`).
    pub(crate) fn shape_sync_toggle(&mut self) {
        let tempo = self.fxc.amp_tempo;
        self.shape_edit(false, |s| {
            if s.sync.is_some() {
                rate::sync_off(s, tempo.bpm, tempo.bar);
            } else {
                rate::sync_on(s, tempo.bpm, tempo.bar);
            }
            // Comme le menu de la synchro : un reglage que l'ampli ne tient
            // plus.
            true
        });
    }

    /// Le menu des presets : les douze, celui de la forme coche.
    pub(crate) fn shape_preset_menu(&mut self, x: f32, y: f32) {
        use cp_sys::ui::MenuEntry;
        let Some((_, _, _, s, gid)) = self.sel_shape() else {
            return;
        };
        let cur = cp_fxcview::shapes::preset_of(&s);
        let e: Vec<MenuEntry> = cp_shape::Preset::ALL
            .iter()
            .enumerate()
            .map(|(i, p)| {
                // Une forme globale tourne : ses presets sont des boucles.
                let ok = gid.is_none() || p.mode() == Mode::Loop;
                let mut m = MenuEntry::check(1 + i as u32, p.name(), cur == Some(*p));
                if !ok {
                    m = MenuEntry::off(p.name());
                }
                m
            })
            .collect();
        let k = self.fxc_popup(x, y, &e);
        if let Some(p) = (k as usize)
            .checked_sub(1)
            .and_then(|i| cp_shape::Preset::ALL.get(i).copied())
        {
            self.shape_edit(true, |s| {
                p.apply(s);
                true
            });
            self.fxc_count("shape_preset");
        }
    }

    /// Le menu de la synchro : libre, ou une des 30 divisions. Libre : la
    /// vitesse (ou la duree) de la division d'avant.
    pub(crate) fn shape_sync_menu(&mut self, x: f32, y: f32) {
        use cp_sys::ui::MenuEntry;
        let Some((_, _, _, s, _)) = self.sel_shape() else {
            return;
        };
        let cur = s.sync.map_or(0, |d| d.index() as u32);
        let mut e = vec![MenuEntry::check(100, "Free", cur == 0), MenuEntry::Sep];
        // Une rangee par base (droite, pointee, triolet).
        for b in 0..10u32 {
            let subs: Vec<MenuEntry> = (0..3u32)
                .map(|k| {
                    let i = 1 + 3 * b + k;
                    MenuEntry::check(100 + i, rate::DIV_LABELS[i as usize], cur == i)
                })
                .collect();
            e.push(MenuEntry::Sub(
                rate::DIV_LABELS[(1 + 3 * b) as usize].to_string(),
                subs,
            ));
        }
        let k = self.fxc_popup(x, y, &e);
        if (100..=130).contains(&k) {
            let d = cp_shape::Div::new((k - 100) as u8);
            let tempo = self.fxc.amp_tempo;
            self.shape_edit(false, |s| {
                match d {
                    Some(d) => s.sync = Some(d),
                    None => rate::sync_off(s, tempo.bpm, tempo.bar),
                }
                // Une forme qui suit l'ampli tient sa synchro de lui.
                true
            });
        }
    }

    /// Un bouton de l'editeur tourne (sa position 0..1) : RATE ou TIME,
    /// AMOUNT, SMOOTH, RANDOM. CALEE, RATE (ou TIME) parcourt les trente
    /// divisions de la plus lente a la plus rapide : la position tombe sur
    /// la plus proche, un geste saute de division en division
    /// (`cp_shape::rate::div_at`, la mesure du projet).
    pub(crate) fn shape_knob(&mut self, k: u8, v: f64) {
        let bar = self.fxc.amp_tempo.bar;
        self.shape_edit(false, |s| {
            if k == 0 && s.sync.is_some() {
                let d = rate::div_at(v, bar);
                let moved = s.sync != Some(d);
                s.sync = Some(d);
                // Une forme qui suit l'ampli tient sa synchro de lui : une
                // autre division le quitte.
                return moved;
            }
            let f = match k {
                0 if s.mode.loops() => Field::Rate,
                0 => Field::Time,
                1 => Field::Amount,
                2 => Field::Smooth,
                _ => Field::Random,
            };
            let raw = shapes::from_knob(f, v);
            match f {
                Field::Rate => s.hz = raw,
                Field::Time => s.ms = raw,
                Field::Amount => s.amount = raw,
                Field::Smooth => s.smooth = raw,
                _ => s.random = raw,
            }
            // La duree d'une forme qui suit l'ampli vient de lui.
            f == Field::Time
        });
    }

    /// Le defaut d'un bouton de l'editeur (le double-clic) : celui d'une
    /// forme neuve ; calee, RATE (ou TIME) revient a la division par defaut
    /// (une mesure).
    pub(crate) fn shape_knob_reset(&mut self, k: u8) {
        let d = Shape::default();
        let env = cp_shape::Preset::Adsr.shape();
        self.shape_edit(false, |s| {
            if k == 0 && s.sync.is_some() {
                let moved = s.sync != Some(rate::DEFAULT);
                s.sync = Some(rate::DEFAULT);
                return moved;
            }
            match k {
                0 if s.mode.loops() => s.hz = d.hz,
                0 => s.ms = env.ms,
                1 => s.amount = 1.0,
                2 => s.smooth = 0.0,
                _ => s.random = 0.0,
            }
            k == 0 && !s.mode.loops()
        });
    }

    /// Le de : une graine neuve (de nouvelles valeurs au hasard). Une forme
    /// globale garde la sienne (son numero) : chaque copie tire pareil.
    pub(crate) fn shape_dice(&mut self) {
        if self.sel_shape().is_some_and(|s| s.4.is_some()) {
            self.fxc_say("A global keeps its seed: every track draws the same values");
            return;
        }
        let seed = self.fxc.rng.int(1, cp_shape::model::SEED_MAX as i64) as u32;
        self.shape_edit(false, |s| {
            s.seed = seed;
            false
        });
        if self.sel_shape().is_some_and(|x| x.3.random <= 0.0) {
            self.fxc_say("New seed: raise RANDOM to hear it");
        }
    }

    /// « follow AMP » : la forme (l'ENV 1 d'avant) suit l'ampli de CP
    /// Source, ou cesse de le suivre.
    pub(crate) fn shape_follow_toggle(&mut self) {
        let code = self.fxc.view.sel_slot;
        self.own_load();
        let Some(m) = self.fxc.own.get_mut(code) else {
            return;
        };
        m.follow_amp = !m.follow_amp;
        let on = m.follow_amp;
        self.own_save();
        if on {
            self.fxc_follow_amp(true);
        }
        self.mods_refresh_rows();
        self.fxc.view.mark();
    }

    /// LES FORMES QUI SUIVENT L'AMPLI : leurs points, leur duree, leur
    /// synchro et leur mode refaits de l'ampli de CP Source (DLY, A, H, D, S,
    /// R, SYNC ; un reglage de l'ampli qu'une source mene : sa base) tant que
    /// l'utilisateur ne les redessine pas. Rien ne s'ecrit si rien ne change.
    /// `now` : sans attendre la lecture du battement.
    pub(crate) fn fxc_follow_amp(&mut self, now: bool) {
        let (Some(t), Some(fx)) = (self.fxc.tk, self.fxc.chain.find(FxKind::Shapes)) else {
            return;
        };
        let followers: Vec<(i32, Shape)> = self
            .fxc
            .own
            .list
            .iter()
            .filter(|m| m.follow_amp)
            .filter_map(|m| m.shape.clone().map(|s| (m.slot, s)))
            .collect();
        if followers.is_empty() {
            return;
        }
        let Some(target) = self.amp_target(t, now) else {
            return;
        };
        let mut wrote = false;
        for (code, cur) in followers {
            let Some(n) = shapes::slot(code) else {
                continue;
            };
            let mut s = self.shape_get(t, fx, n, &cur);
            s.set_points(target.points());
            s.sus = target.sus;
            s.mode = target.mode;
            s.ms = target.ms;
            s.sync = target.sync;
            s.validate();
            if s == cur {
                continue;
            }
            let points = s.points() != cur.points() || s.sus != cur.sus;
            self.shape_put(t, fx, n, &s, points, None);
            self.fxc.own.set_shape(code, s, false);
            wrote = true;
        }
        if wrote {
            self.own_save();
            self.mods_refresh_rows();
            self.fxc_count("amp_follow");
        }
    }

    /// L'ampli de CP Source en forme (`srcamp::follow`), un reglage qu'une
    /// source mene a sa base. `now` : relu, sans attendre le battement.
    pub(crate) fn amp_target(&self, t: Tk, now: bool) -> Option<Shape> {
        let sfx = self.fxc.chain.find(FxKind::Source)?;
        let r = self.r;
        let mut src: Vec<f64> = match (&self.fxc.source, now) {
            (Some(j), false) => j.norm.clone(),
            _ => (0..cp_source::p::AMP_SYNC + 1)
                .map(|p| r.xc_get(t, sfx, p))
                .collect(),
        };
        let sguid = self.fxc.chain.fx[sfx].guid.clone();
        for p in cp_source::AMP_ENV {
            if let Some(ps) = self
                .fxc
                .t
                .params
                .get(&pkey(&sguid, p))
                .filter(|ps| ps.led())
            {
                if let Some(v) = src.get_mut(p) {
                    *v = ps.base;
                }
            }
        }
        let (num, den, tempo) = r.time_sig_at(0.0);
        let bar = cp_shape::Clock::bar_of(num as f64, den as f64);
        // L'ampli dessine de CP Source, ses reglages en raccourcis ; sinon la
        // forme generee (la loi de l'ampli).
        let drawn = self.srcmod_amp(t);
        Some(cp_fxc::srcamp::follow(&src, drawn.as_ref(), bar, tempo))
    }

    // -----------------------------------------------------------------------
    // La migration d'une piste d'avant
    // -----------------------------------------------------------------------

    /// La piste montree a-t-elle des modulateurs d'avant (une banque, des
    /// liens sur des numeros d'avant, sa liste d'avant) ?
    pub(crate) fn fxc_has_old_mods(&self) -> bool {
        let Some(t) = self.fxc.tk else { return false };
        // Une banque contournee (gardee par une automation apres une
        // migration) ne compte plus ; une banque qui joue, oui.
        let live_bank = self
            .fxc
            .chain
            .find(FxKind::Bank)
            .is_some_and(|i| self.r.xc_fx_enabled(t, i));
        live_bank
            || mods::used_sources(&self.fxc.t)
                .iter()
                .any(|&c| is_old_code(c))
            || self
                .r
                .xc_track_ext(t, mods_old::TRACK_KEY)
                .is_some_and(|s| !s.trim().is_empty())
            || self
                .r
                .xc_track_ext(t, mods_old::MAP_KEY)
                .is_some_and(|s| !s.trim().is_empty())
    }

    /// LA MIGRATION DE LA PISTE MONTREE vers ses formes, au meme son, en un
    /// pas d'annulation (le sien si `own_undo`). Rend vrai si quelque chose
    /// a change ; une piste sans rien d'avant ne change pas (idempotente).
    pub(crate) fn fxc_shapes_migrate(&mut self, own_undo: bool) -> bool {
        self.fxc.shape_migrate = false;
        let Some(t) = self.fxc.tk.filter(|&t| self.r.xc_guid(t).is_some()) else {
            return false;
        };
        if !self.fxc_has_old_mods() {
            return false;
        }
        let r = self.r;
        if own_undo {
            r.xc_undo_begin();
        }
        let done = self.fxc_shapes_migrate_body(t);
        if own_undo {
            r.xc_undo_end("WorkStation: modulators → shapes");
        }
        done
    }

    fn fxc_shapes_migrate_body(&mut self, t: Tk) -> bool {
        let r = self.r;
        let (num, den, tempo) = r.time_sig_at(0.0);
        let bar = cp_shape::Clock::bar_of(num as f64, den as f64);
        let used = mods::used_sources(&self.fxc.t);
        let old_own = mods_old::TrackMods::from_text(
            &r.xc_track_ext(t, mods_old::TRACK_KEY).unwrap_or_default(),
        );
        let old_map = SlotMap::from_text(&r.xc_track_ext(t, mods_old::MAP_KEY).unwrap_or_default());
        self.mods_load();
        // 1. Les LFO de la banque : allumes, a la piste, copies d'un global,
        //    ou lus par un lien (eteints : ils restent eteints).
        let bank_fx = self.fxc.chain.find(FxKind::Bank);
        let mut slots: Vec<u8> = Vec::new();
        if let Some(fx) = bank_fx {
            slots.extend((1..=8u8).filter(|&s| r.xc_get_raw(t, fx, bank::on(s as usize)).0 > 0.5));
        }
        slots.extend(old_own.lfo_slots());
        slots.extend(
            old_map
                .pairs
                .iter()
                .map(|p| p.1)
                .filter(|s| (1..=8).contains(s)),
        );
        slots.extend(
            used.iter()
                .filter(|c| (1..=8).contains(*c))
                .map(|c| *c as u8),
        );
        slots.sort();
        slots.dedup();
        // IDEMPOTENTE : un slot deja repris (la table de la piste le mene a
        // une forme qu'elle tient encore) ne se reprend pas.
        let done = CodeMap::from_text(&r.xc_track_ext(t, mods::CODES_KEY).unwrap_or_default());
        let own_now = self.own_of_track(t);
        let map_now = self.mods_map(t);
        let held = |old: i32| {
            let to = done.map(old);
            to != old
                && shapes::slot(to)
                    .is_some_and(|n| own_now.has(to) || map_now.id_of(n as u8).is_some())
        };
        slots.retain(|s| !held(*s as i32));
        let raw_lfo = |fx: usize, i: usize, mt: Tk| -> (Lfo, bool) {
            let np = r.xc_param_count(mt, fx);
            let g = |p: usize, d: f64| if p < np { r.xc_get_raw(mt, fx, p).0 } else { d };
            let words = [0, 1, 2, 3].map(|k| g(bank::steps(i, k), 8_255_455.0));
            let seed = g(mods_old::seed_param(i), 0.0).round().max(0.0) as u32;
            let on = g(bank::on(i), 0.0) > 0.5;
            (
                Lfo {
                    on,
                    shape: g(bank::shape(i), 0.0).round().clamp(0.0, 7.0) as u8,
                    hz: g(bank::rate(i), 1.0),
                    sync: g(bank::sync(i), 0.0).round().clamp(0.0, 10.0) as u8,
                    phase: g(bank::phase(i), 0.0),
                    slew: g(bank::slew(i), 0.0),
                    curve: g(bank::curve(i), 0.0),
                    mode: g(bank::mode(i), 0.0).round().clamp(0.0, 2.0) as u8,
                    uni: g(bank::uni(i), 0.0) > 0.5,
                    sh: g(bank::sh(i), 0.0).round().clamp(0.0, 8.0) as u8,
                    steps: bank::unpack_steps(words),
                    len: g(bank::len(i), 16.0).round().clamp(1.0, 16.0) as u8,
                    seed: if seed > 0 { seed } else { i as u32 },
                },
                on,
            )
        };
        let mut lfos: Vec<(OldLfo, bool)> = Vec::new();
        for s in slots {
            let (lfo, on) = match bank_fx {
                Some(fx) => raw_lfo(fx, s as usize, t),
                None => (Lfo::default(), false),
            };
            lfos.push((
                OldLfo {
                    slot: s,
                    lfo,
                    name: old_own.get(s as i32).map(|m| m.name.clone()),
                    global: old_map
                        .id_of(s)
                        .filter(|id| self.fxc.mods.get(*id).is_some()),
                },
                on,
            ));
        }
        // 2. Les globaux de la piste cachee CP MOD (101..108) que la piste
        //    lit : un global du projet chacun (le meme pour toutes les
        //    pistes : la table `global` du projet).
        let gused: Vec<i32> = used
            .iter()
            .copied()
            .filter(|c| (101..=108).contains(c))
            .collect();
        if !gused.is_empty() {
            if let Some((mt, gfx)) = self.fxc_global_bank() {
                let table = r
                    .xc_proj_ext(mods::SECTION, mods::GLOBAL_KEY)
                    .unwrap_or_default();
                let mut pairs: Vec<(i32, u32)> = mods_old::parse_globals(&table)
                    .into_iter()
                    .filter(|(_, id)| self.fxc.mods.get(*id).is_some())
                    .collect();
                for g in gused {
                    let gi = (g - 100) as usize;
                    let id = match pairs.iter().find(|p| p.0 == g) {
                        Some(&(_, id)) => id,
                        None => {
                            let name = self.fxc.mods.next_name("Global");
                            let id = self.fxc.mods.add(&name);
                            let (mut lfo, _) = raw_lfo(gfx, gi, mt);
                            lfo.mode = 0;
                            lfo.seed = id;
                            let c = cp_fxc::migrate::lfo_shape(&lfo, bar);
                            if let Some(m) = self.fxc.mods.get_mut(id) {
                                m.shape = mods::as_global(c.shape, id);
                            }
                            pairs.push((g, id));
                            id
                        }
                    };
                    lfos.push((
                        OldLfo {
                            slot: g as u8,
                            lfo: Lfo::default(),
                            name: None,
                            global: Some(id),
                        },
                        true,
                    ));
                }
                r.xc_set_proj_ext(
                    mods::SECTION,
                    mods::GLOBAL_KEY,
                    &mods_old::globals_text(&pairs),
                );
                self.mods_save();
            }
        }
        // 3. Les enveloppes : lues par un lien, ou a la piste.
        let notes_fx = self
            .fxc
            .chain
            .find(FxKind::Notes)
            .filter(|&i| r.xc_param_count(t, i) > notes::ENV_OUT[3]);
        let has_source = self.fxc.chain.find(FxKind::Source).is_some();
        let mut ens: Vec<u8> = used
            .iter()
            .filter(|c| (201..=204).contains(*c))
            .map(|c| (c - 200) as u8)
            .collect();
        ens.extend(
            old_own
                .list
                .iter()
                .filter(|m| (201..=204).contains(&m.slot))
                .map(|m| (m.slot - 200) as u8),
        );
        ens.sort();
        ens.dedup();
        ens.retain(|n| !held(200 + *n as i32));
        let envs: Vec<OldEnv> = ens
            .iter()
            .map(|&n| {
                let e = (n - 1) as usize;
                let v: Vec<f64> = (0..notes::E_OUT)
                    .map(|k| match notes_fx {
                        Some(fx) => r.xc_get_raw(t, fx, notes::env_p(e, k)).0,
                        None => cp_fxcview::panels::env_default(e, k),
                    })
                    .collect();
                OldEnv {
                    n,
                    env: Env::from_raw(&v),
                    name: old_own.get(200 + n as i32).map(|m| m.name.clone()),
                    follow_amp: n == 1 && has_source,
                }
            })
            .collect();
        // Les sources de note d'avant restent (leurs noms).
        let note_names: Vec<(i32, String)> = old_own
            .list
            .iter()
            .filter(|m| (231..=234).contains(&m.slot))
            .map(|m| (m.slot, m.name.clone()))
            .collect();
        if lfos.is_empty() && envs.is_empty() && note_names.is_empty() {
            // Rien a reprendre : la banque seule (eteinte), la liste vide.
            self.fxc_retire_old_bank(t);
            r.xc_set_track_ext(t, mods_old::TRACK_KEY, "");
            r.xc_set_track_ext(t, mods_old::MAP_KEY, "");
            return false;
        }
        // Les GUID d'avant la pose (les places bougent).
        let bank_guid = bank_fx
            .and_then(|i| self.fxc.chain.fx.get(i))
            .map(|f| f.guid.clone());
        let notes_guid = notes_fx
            .and_then(|i| self.fxc.chain.fx.get(i))
            .map(|f| f.guid.clone());
        // 4. Les formes : dans le JSFX Shapes (pose), ses slots libres.
        let Some(_) = self.fxc_ensure_shapes() else {
            self.fxc_say("Modulators wait: the Shapes effect could not be added");
            return false;
        };
        let fx = self.fxc.chain.find(FxKind::Shapes).unwrap_or(0);
        self.own_load();
        let map = self.mods_map(t);
        let busy = self.shapes_lit(t, fx);
        let res = mods::to_shapes(
            &lfos,
            &envs,
            &note_names,
            &self.fxc.mods,
            &self.fxc.own,
            &map,
            &busy,
            bar,
            tempo,
        );
        for (n, s, on) in &res.write {
            self.shape_put(t, fx, *n as usize, s, true, Some(*on));
        }
        self.fxc.own = res.own.clone();
        self.own_save();
        self.mods_set_map(t, &res.map);
        // Une source reprise ici remplace sa paire d'avant (sa forme d'alors
        // n'est plus tenue) : la table ne garde jamais un slot perime.
        let mut codes = CodeMap::from_text(&r.xc_track_ext(t, mods::CODES_KEY).unwrap_or_default());
        for &(a, b) in &res.codes.pairs {
            codes.set(a, b);
        }
        r.xc_set_track_ext(t, mods::CODES_KEY, &codes.to_text());
        // 5. Le modele : les liens suivent la table ; les reglages de la
        //    banque menes passent a leur forme (vitesse, lissage) ; ceux qui
        //    n'ont pas d'equivalent (phase, courbe, temps d'une enveloppe)
        //    se relachent, dits.
        let moved = res.codes.apply(&mut self.fxc.t);
        let mut lost: Vec<String> = Vec::new();
        let shapes_guid = self.fxc.chain.fx[fx].guid.clone();
        let keys: Vec<String> = self.fxc.t.params.keys().cloned().collect();
        for k in keys {
            let Some((g, p)) = split_pkey(&k) else {
                continue;
            };
            let led = self.fxc.t.params.get(&k).is_some_and(PState::led);
            if Some(g) == bank_guid.as_deref() {
                let ps = self.fxc.t.params.remove(&k);
                if !led {
                    continue;
                }
                let Some(mut ps) = ps else { continue };
                match bank_dest(p, ps.base) {
                    Some((s, f, base)) => {
                        let to = res.codes.map(s as i32);
                        match shapes::slot(to) {
                            Some(n) => {
                                ps.base = base;
                                self.fxc
                                    .t
                                    .params
                                    .insert(pkey(&shapes_guid, shapes::p(n, f)), ps);
                            }
                            None => lost
                                .push(format!("LFO {s}: its modulated {} is released", f.label())),
                        }
                    }
                    None => lost.push("an LFO phase or curve was modulated: released".into()),
                }
            } else if Some(g) == notes_guid.as_deref() && notes::is_env_setting(p) && led {
                self.fxc.t.params.remove(&k);
                if let Some((e, _)) = notes::env_of(p) {
                    lost.push(format!(
                        "ENV {}: a modulated time is released (the shape draws it)",
                        e + 1
                    ));
                }
            }
        }
        r.xc_set_track_ext(t, mods_old::TRACK_KEY, "");
        r.xc_set_track_ext(t, mods_old::MAP_KEY, "");
        // 6. Les liens se refont sur les sorties des formes ; ceux de la
        //    banque se relachent ; puis elle part.
        self.fxc_changed();
        self.fxc_apply();
        self.fxc_retire_old_bank(t);
        if self.fxc_restructure() {
            self.fxc_apply();
        }
        self.fxc_read_values(true);
        self.mods_refresh_rows();
        self.fxc_save_now();
        self.fxc_count("shapes_migrate");
        let mut log = format!(
            "FX Constellation : modulateurs repris en formes ({} forme(s), {moved} lien(s) recale(s))",
            res.write.len()
        );
        for a in res.approx.iter().chain(lost.iter()) {
            log.push_str(&format!("\n  - {a}"));
        }
        self.host.info(&log);
        let n = res.approx.len() + lost.len();
        if n == 0 {
            self.fxc_say("Modulators → shapes (Ctrl+Z undoes)");
        } else {
            self.fxc_say(format!(
                "Modulators → shapes (Ctrl+Z undoes) · {n} approximate, see the log"
            ));
        }
        true
    }

    /// La banque d'avant quitte la piste : ses liens a nous se relachent ;
    /// une automation (ou un lien qui n'est pas a nous) la garde, contournee.
    pub(crate) fn fxc_retire_old_bank(&mut self, t: Tk) {
        let Some(fx) = self.fxc.chain.find(FxKind::Bank) else {
            return;
        };
        for p in 0..self.r.xc_param_count(t, fx) {
            let c = self.fxc_cur(t, fx, p);
            if self.fxc_owned(&c) {
                self.fxc_release(t, fx, p, false);
            }
        }
        if let Err(e) = self.fxc_retire(fx) {
            if let Some(i) = self.fxc.chain.find(FxKind::Bank) {
                self.r.xc_fx_set_enabled(t, i, false);
            }
            self.host.info(&format!(
                "FX Constellation : la banque d'avant reste, contournee ({e})"
            ));
        }
    }

    // -----------------------------------------------------------------------
    // Les snapshots
    // -----------------------------------------------------------------------

    /// UN SNAPSHOT D'AVANT LES FORMES sur une piste migree : ses sources
    /// (LFO 1..8, ENV 201..204) se recalent par la table de la piste
    /// (`mods::CODES_KEY`), les reglages de la banque menes passent a ceux
    /// des formes (vitesse, lissage), ceux des enveloppes se relachent ; les
    /// reglages de sa banque deviennent les formes qui ont pris ses slots.
    /// Une piste qui n'a pas migre (sa banque est la) le prend tel quel.
    pub(crate) fn fxc_snapshot_to_shapes(&mut self, t: Tk, s: &mut cp_fxc::preset::Snapshot) {
        if self.fxc.chain.find(FxKind::Bank).is_some() {
            return;
        }
        let codes =
            CodeMap::from_text(&self.r.xc_track_ext(t, mods::CODES_KEY).unwrap_or_default());
        if codes.pairs.is_empty() {
            return;
        }
        for ps in s.params.values_mut() {
            codes.apply_state(ps);
        }
        let mut int = std::collections::BTreeMap::new();
        for ((k, p), mut ps) in std::mem::take(&mut s.internal) {
            codes.apply_state(&mut ps);
            match k.as_str() {
                "bank" => {
                    if let Some((slot, f, base)) = bank_dest(p, ps.base) {
                        if let Some(n) = shapes::slot(codes.map(slot as i32)) {
                            ps.base = base;
                            int.insert(("shapes".to_string(), shapes::p(n, f)), ps);
                        }
                    }
                }
                "notes" if notes::is_env_setting(p) => {}
                _ => {
                    int.insert((k, p), ps);
                }
            }
        }
        s.internal = int;
        let (Some(vals), Some(fx)) = (s.bank.take(), self.fxc.chain.find(FxKind::Shapes)) else {
            return;
        };
        let (num, den, _) = self.r.time_sig_at(0.0);
        let bar = cp_shape::Clock::bar_of(num as f64, den as f64);
        let map = self.mods_map(t);
        self.own_load();
        for &(old, new) in &codes.pairs {
            let (Ok(i), Some(n)) = (usize::try_from(old), shapes::slot(new)) else {
                continue;
            };
            if !(1..=8).contains(&i) || map.id_of(n as u8).is_some() {
                continue;
            }
            let mut v = [0.0; mods_old::SETTINGS];
            for (k, p) in mods_old::slot_params(i).iter().enumerate() {
                v[k] = vals.get(*p).copied().unwrap_or(0.0);
            }
            let seed = vals
                .get(mods_old::seed_param(i))
                .map_or(0, |x| (x * 1e6).round().max(0.0) as u32);
            let lfo = Lfo::from_norm(&v, if seed > 0 { seed } else { i as u32 });
            let sh = cp_fxc::migrate::lfo_shape(&lfo, bar).shape;
            self.shape_put(t, fx, n, &sh, true, Some(lfo.on));
            self.fxc.own.set_shape(new, sh, true);
        }
        self.own_save();
        self.mods_refresh_rows();
    }

    /// Les formes d'un snapshot : celles que la piste tient (les siennes, les
    /// copies des globaux) reprennent leurs points et leurs reglages.
    pub(crate) fn fxc_snapshot_shapes(
        &mut self,
        t: Tk,
        list: &std::collections::BTreeMap<i32, String>,
    ) {
        if list.is_empty() {
            return;
        }
        let Some(fx) = self.fxc.chain.find(FxKind::Shapes) else {
            return;
        };
        let map = self.mods_map(t);
        self.own_load();
        self.mods_load();
        let mut globals = false;
        for (code, line) in list {
            let (Some(n), Some(sh)) = (shapes::slot(*code), mods::shape_of_line(line)) else {
                continue;
            };
            match map.id_of(n as u8) {
                Some(id) => {
                    let g = mods::as_global(sh, id);
                    if let Some(m) = self.fxc.mods.get_mut(id) {
                        m.shape = g.clone();
                    }
                    self.mods_spread(id, &g, true, None);
                    globals = true;
                }
                None if self.fxc.own.has(*code) => {
                    self.shape_put(t, fx, n, &sh, true, None);
                    self.fxc.own.set_shape(*code, sh, true);
                }
                None => {}
            }
        }
        if globals {
            self.mods_save();
        }
        self.own_save();
        self.mods_refresh_rows();
    }

    /// Les modulateurs d'une piste a migrer plus tard (une autre que la
    /// montree) n'ont rien a faire ici : ils migrent quand elle est montree.
    pub(crate) fn fxc_migrate_flag(&mut self) {
        self.fxc.shape_migrate = self.fxc_has_old_mods();
    }

    /// La forme d'un slot allume qu'aucun modulateur de la piste ne tient (une
    /// chaine collee, un preset d'avant qu'il ne porte les formes) : ses
    /// reglages des curseurs, ses points de l'etat que l'effet garde
    /// (`shape_points_kept`).
    pub(crate) fn shape_of_slot(&self, t: Tk, fx: usize, n: u8, kept: &[Option<Shape>]) -> Shape {
        let from = kept
            .get(n as usize - 1)
            .cloned()
            .flatten()
            .unwrap_or_default();
        self.shape_get(t, fx, n as usize, &from)
    }

    /// Les points que le JSFX Shapes garde dans le projet, par slot : le
    /// chunk de la piste, lu une fois (une reprise est rare).
    pub(crate) fn shape_points_kept(&self, t: Tk, fx: usize) -> Vec<Option<Shape>> {
        let guid = self.r.xc_fx_guid(t, fx).unwrap_or_default();
        self.r
            .xc_chunk(t)
            .and_then(|c| cp_fxc::chain::js_ser(&cp_fxc::chain::chain_lines(&c), &guid))
            .map(|ser| sj::points_of_ser(&ser))
            .unwrap_or_default()
    }

    /// Les modulateurs de la piste montree, relus (pour un appel qui n'a
    /// que la piste).
    pub(crate) fn own_of_track(&self, t: Tk) -> TrackMods {
        TrackMods::from_text(&self.r.xc_track_ext(t, mods::TRACK_KEY).unwrap_or_default())
    }
}
