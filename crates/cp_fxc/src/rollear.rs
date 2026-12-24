//! L'OREILLE DE ROLL (2026-12-23) : un tirage se fait A BLANC, s'ecoute hors
//! ligne, et ne s'ecrit que s'il s'entend.
//!
//! - LE TIRAGE A BLANC ([`Job::draw`], pur) : les boutons, les pas, les
//!   formes, le pad (`rollall::plan`), puis MO, XY, N et R sur une copie du
//!   modele ; les profondeurs tirees restent dans la portee sure de leur
//!   bouton (`rollmod::tame`). Le module ecrit ensuite ce qui a ete choisi,
//!   d'un coup.
//! - L'ECOUTE ([`listen`]) : le vrai moteur (`cp_source::Engine`) joue le
//!   pattern du sequenceur (sinon une petite phrase), modulation interne et
//!   ampli dessine compris, et rend un niveau pondere comme l'oreille. Les
//!   notes, le sequenceur et les macros qui menent un reglage sont pris a
//!   leur base : `tame` les borne.
//! - LE CHOIX ([`search`]) : quelques tirages ecoutes ensemble, chacun sur
//!   son fil ; le premier qui tombe dans la fourchette ([`Band`]) ; a bout
//!   de temps, le plus proche. Mesure : 98 % de tirages muets avant la
//!   surete et l'oreille, aucun avec.
//! - LE DEPART ([`crate::rollall::Home`]) : Variation tourne autour du son
//!   qu'on avait, pas du tirage d'avant (qui derivait : au vingtieme, 2 %
//!   des sons s'entendaient encore). Un geste, un retour dans l'histoire ou
//!   une annulation fait du son present le nouveau depart ([`same`]).
//! - LE SECOURS ([`rescue`]) : une piste deja muette (un vieux tirage a mis
//!   un niveau a zero) : ses reglages hors de leur portee sure reviennent
//!   d'abord a leur defaut.
//! - APRES COUP ([`Watch`]) : les effets ne s'ecoutent pas d'avance. Si la
//!   Source sonne et que la piste se tait, ils se retirent.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use cp_shape::Shape;
use cp_source::modu::{ROUTES, Table};
use cp_source::{Engine, N_PARAMS, PARAMS, Sample, Transport, p};

use crate::links::{self, Chain};
use crate::model::{PState, Track, split_pkey};
use crate::roll::{Axis, Rng, Settings};
use crate::rollall::{self, Area, Cand, Ctx, Mode, Plan, Snap, Sub, World, key};
use crate::rollkind::RollKind;
use crate::rollmod::{self, Mo, ModSrc};
use crate::rollsafe;
use crate::seqclip::{self, Pattern};
use crate::slots::shapes;
use crate::srcmod;

// ---------------------------------------------------------------------------
// Le tirage a blanc
// ---------------------------------------------------------------------------

/// Ce qu'un tirage lit.
pub struct Job<'a> {
    /// Le monde de depart (celui d'ou les boutons partent).
    pub w: &'a World,
    pub t: &'a Track,
    /// Les parametres d'effets que les axes peuvent prendre
    /// (`rollall::axis_pool`).
    pub pool: &'a [String],
    pub s: &'a Settings,
    pub ctx: &'a Ctx,
    /// Les boutons, les pas, les formes, le pad (B et la portee).
    pub values: bool,
    /// Seulement les effets.
    pub fx_only: bool,
    /// Les axes MO, XY, N, R joues par ce tirage.
    pub axes: &'a [Axis],
    /// La valeur des parametres que la modulation peut prendre et que le
    /// tirage n'ecrit pas (cle du modele).
    pub reads: &'a BTreeMap<String, f64>,
}

/// Un tirage fait, pas encore ecrit.
#[derive(Clone, Debug, PartialEq)]
pub struct Draw {
    pub plan: Plan,
    /// Le monde apres lui.
    pub world: World,
    /// Le modele apres MO, XY, N et R.
    pub t: Track,
    pub mo: Mo,
}

impl Job<'_> {
    pub fn draw(&self, rng: &mut Rng) -> Draw {
        let s = self.s;
        let plan = if self.values {
            rollall::plan(self.w, self.t, s, self.ctx, rng, self.fx_only)
        } else {
            Plan::default()
        };
        let world = after(self.w, &plan, s.kind);
        let mut t = self.t.clone();
        let own: BTreeMap<&str, f64> = world.knobs.iter().filter_map(base_of).collect();
        // La base d'un parametre deja mene suit son bouton (l'ecriture la
        // posera pareil).
        let fast = speeds(&world);
        for (k, ps) in t.params.iter_mut().filter(|(_, ps)| ps.sel) {
            if let Some(v) = own.get(k.as_str()) {
                rebase(ps, *v, fast.contains(&k.as_str()));
            }
        }
        if let Some((x, y)) = plan.pad {
            (t.pad.x, t.pad.y) = t.pad.clamp_to_zone(x, y);
            (t.pad.ax, t.pad.ay) = (t.pad.x, t.pad.y);
        }
        let read = |k: &str| {
            own.get(k)
                .or_else(|| self.reads.get(k))
                .copied()
                .unwrap_or(0.5)
        };
        let before = t.params.clone();
        let on = |a: Axis| self.axes.contains(&a);
        let mut mo = Mo::default();
        if on(Axis::Mods) && s.mod_prob > 0.0 {
            mo = rollmod::mods(&mut t, self.pool, &world, s, self.ctx, rng, &read);
        }
        if on(Axis::Xy) {
            crate::roll::xy(&mut t, self.pool, s.exclusive_xy, rng);
            rollmod::xy(&mut t, &world, s, self.ctx, rng, &read);
        }
        if on(Axis::Invert) {
            crate::roll::invert(&mut t, self.pool, rng);
            rollmod::invert(&mut t, &world, s, rng);
        }
        if on(Axis::Ranges) {
            rollmod::ranges(&mut t, self.pool, &world, s, self.ctx, rng);
        }
        // Un lien qui dormait (le filtre rallume, une forme redevenue libre)
        // se borne comme un neuf, et celui d'une vitesse tiree la suit.
        let woken: Vec<&str> = (self.w.knobs.iter().zip(&world.knobs))
            .filter(|(a, b)| !b.mute && (a.mute || (a.v != b.v && speed_key(b).is_some())))
            .filter_map(|(_, b)| b.mkey.as_deref())
            .collect();
        rollmod::tame(&mut t, &before, &world, &woken);
        Draw { plan, world, t, mo }
    }
}

/// Le parametre de la vitesse libre d'une forme, si `c` est son bouton.
fn speed_key(c: &Cand) -> Option<&str> {
    use crate::rollall::ShapeK;
    let speed = matches!(key::parse(&c.key), Some(key::Key::Shape(_, ShapeK::Speed)));
    c.mkey.as_deref().filter(|_| speed && !c.mute)
}

fn speeds(w: &World) -> Vec<&str> {
    w.knobs.iter().filter_map(speed_key).collect()
}

/// La base d'un parametre mene passe a `v`. Une vitesse (`speed`) emmene la
/// profondeur de ses liens en proportion : son curseur est droit jusqu'a
/// 1 kHz, un lien fait pour 20 Hz arreterait une forme passee a 0,5 Hz.
fn rebase(ps: &mut PState, v: f64, speed: bool) {
    let f = if ps.base > 1e-9 { v / ps.base } else { 1.0 };
    if speed && (f - 1.0).abs() > 1e-6 {
        rollmod::scale(ps, f);
    }
    ps.base = v;
}

/// LE DE DE SHAPES a donne ces formes (`list`, a ecrire apres) : les liens de
/// leur vitesse la suivent et la laissent bouger, les autres restent.
pub fn follow_speeds(t: &mut Track, w: &World, list: &[(usize, Shape)]) {
    let mut w = w.clone();
    for (n, s) in list {
        put_shape(&mut w, *n, s);
    }
    let on = |c: &&Cand| match key::parse(&c.key) {
        Some(key::Key::Shape(n, _)) => list.iter().any(|x| x.0 == n),
        _ => false,
    };
    let mut keys = Vec::new();
    for c in w.knobs.iter().filter(on) {
        let (Some(k), Some((_, v))) = (speed_key(c), base_of(c)) else {
            continue;
        };
        if let Some(ps) = t.params.get_mut(k).filter(|p| p.sel) {
            rebase(ps, v, true);
            keys.push(k);
        }
    }
    let before = t.params.clone();
    rollmod::tame(t, &before, &w, &keys);
}

/// Le parametre que ce bouton ecrit lui-meme et que les liens menent, et sa
/// valeur (ni PITCH, mene par son PITCH MOD, ni une forme, a sa propre loi).
pub fn drives(c: &Cand) -> Option<(&str, f64)> {
    let mk = c.mkey.as_deref()?;
    let own = split_pkey(mk)?.1;
    match key::parse(&c.key)? {
        key::Key::Fx(..) | key::Key::Mac(_) => Some((mk, c.v)),
        key::Key::Src(i) | key::Key::Seq(i) if i == own => Some((mk, c.v)),
        _ => None,
    }
}

/// Le parametre qu'un lien sur ce bouton mene, et la base que sa valeur lui
/// donne : [`drives`], ou un reglage de forme (son bouton est
/// logarithmique, son curseur lineaire).
pub fn base_of(c: &Cand) -> Option<(&str, f64)> {
    if !matches!(key::parse(&c.key), Some(key::Key::Shape(..))) {
        return drives(c);
    }
    if c.mute {
        return None; // calee : sa valeur est une division
    }
    let mk = c.mkey.as_deref()?;
    let p = split_pkey(mk)?.1;
    let f = shapes::field_of(p)?.1;
    Some((mk, shapes::norm(p, shapes::from_knob(f, c.v))))
}

/// La forme du slot `n` telle qu'elle est REGLEE : un reglage mene (l'effet
/// Shapes `fx`) lit sa source, il reprend sa base.
pub fn shape_at_base(t: &Track, fx: &str, n: usize, s: &Shape) -> Shape {
    use crate::rollall::ShapeK;
    use cp_shape::jsfx::Field;
    let speed = match s.mode.loops() {
        true => Field::Rate,
        false => Field::Time,
    };
    let mut out = s.clone();
    for (f, k) in [
        (speed, ShapeK::Speed),
        (Field::Amount, ShapeK::Amount),
        (Field::Smooth, ShapeK::Smooth),
        (Field::Random, ShapeK::Random),
    ] {
        let p = shapes::p(n, f);
        let led = t.params.get(&crate::model::pkey(fx, p)).filter(|x| x.sel);
        let Some(v) = led.map(|ps| shapes::raw(p, ps.base)) else {
            continue;
        };
        // Calee, sa vitesse libre dort : elle garde sa base aussi (l'image ou
        // son lien l'emmene deviendrait sa vitesse).
        match f {
            Field::Rate => out.hz = v,
            Field::Time => out.ms = v,
            _ => rollall::shape_apply(&mut out, k, shapes::knob(f, v)),
        }
    }
    out
}

/// Le monde apres ce plan, tire par ce caractere.
pub fn after(w: &World, plan: &Plan, kind: RollKind) -> World {
    let mut out = w.clone();
    let vals: BTreeMap<&str, f64> = plan.knobs.iter().map(|(k, v)| (k.as_str(), *v)).collect();
    for c in &mut out.knobs {
        if let Some(v) = vals.get(c.key.as_str()) {
            c.v = *v;
        }
    }
    // La coupure sure suit le type du filtre.
    let ty = out.knobs.iter().find(|c| c.key == key::src(p::FILTER_TYPE));
    let ty = ty.map(|c| c.v);
    if let Some(i) = ty.and_then(|v| cp_source::enum_index(p::FILTER_TYPE, v)) {
        for c in out
            .knobs
            .iter_mut()
            .filter(|c| c.key == key::src(p::CUTOFF))
        {
            c.safe = kind.cutoff(i).span();
        }
    }
    // Le filtre tire sur OFF (ou rallume) : ses boutons se taisent, ou
    // reparlent.
    if let Some(off) = ty.map(rollsafe::filter_off) {
        for i in rollsafe::FILTER_KNOBS {
            for c in out.knobs.iter_mut().filter(|c| c.key == key::src(i)) {
                c.mute = off;
            }
        }
    }
    for &(l, k, v) in &plan.steps {
        if let Some(x) = out
            .lanes
            .iter_mut()
            .find(|q| q.l == l)
            .and_then(|q| q.vals.get_mut(k))
        {
            *x = v;
        }
    }
    for (n, s) in &plan.shapes {
        put_shape(&mut out, *n, s);
    }
    if let (Some(q), Some((x, y))) = (out.pad.as_mut(), plan.pad) {
        (q.x, q.y) = (x, y);
    }
    out
}

/// La forme du slot `n` du monde : elle, ses boutons, le modulateur qu'elle
/// est.
fn put_shape(w: &mut World, n: usize, s: &Shape) {
    if let Some(x) = w.shapes.iter_mut().find(|x| x.0 == n) {
        x.1 = s.clone();
    }
    for c in rollall::shape_cands(n, s, w.beat_ms) {
        if let Some(k) = w.knobs.iter_mut().find(|k| k.key == c.key) {
            (k.v, k.law, k.safe, k.mute) = (c.v, c.law, c.safe, c.mute);
        }
    }
    let code = shapes::code(n);
    if let Some(m) = w.sources.iter_mut().find(|m| m.slot == code) {
        *m = ModSrc::shape(code, s);
    }
}

// ---------------------------------------------------------------------------
// Le depart
// ---------------------------------------------------------------------------

/// L'ecart sous lequel une valeur relue est celle qui a ete ecrite.
const SAME: f64 = 0.004;
/// Celle d'un effet : son curseur a des crans.
const SAME_FX: f64 = 0.012;

/// La piste est-elle restee telle que le tirage l'a laissee ? Ce qui bouge
/// seul ne compte pas : le pad en marche, les pas d'une voie qui mute, un
/// parametre d'un autre effet que rien ne suit (`loose`).
pub fn same(now: &Snap, left: &Snap, loose: &dyn Fn(&str) -> bool) -> bool {
    differs(now, left, loose).is_none()
}

/// Ce qui a bouge en premier, nomme ; rien : la piste est comme `left`.
pub fn differs(now: &Snap, left: &Snap, loose: &dyn Fn(&str) -> bool) -> Option<String> {
    let moved = now.vals.iter().find_map(|(k, v)| {
        let x = left.vals.get(k).filter(|_| !loose(k))?;
        let far = match key::parse(k) {
            Some(key::Key::Step(..)) => 0.02,
            Some(key::Key::Fx(..)) => SAME_FX,
            _ => SAME,
        };
        ((x - v).abs() > far).then(|| format!("{k} {x:.4}>{v:.4}"))
    });
    if moved.is_some() {
        return moved;
    }
    if now.order != left.order {
        return Some("order".into());
    }
    if now.bypassed != left.bypassed {
        return Some("bypass".into());
    }
    if now.shapes != left.shapes {
        let at = |s: &Snap, c: &i32| s.shapes.get(c).cloned().unwrap_or_default();
        let mut all = now.shapes.keys().chain(left.shapes.keys());
        let c = all.find(|c| at(now, c) != at(left, c))?;
        return Some(format!("shape {c} {}>{}", at(left, c), at(now, c)));
    }
    let model = |s: &Snap| -> BTreeMap<String, String> {
        let t = crate::store::decode(&s.model).unwrap_or_default();
        t.params
            .into_iter()
            .filter(|(_, p)| p.sel || !p.srcs.is_empty())
            .map(|(k, mut p)| {
                p.base = 0.0;
                let line = crate::store::encode_param(&k, &p);
                (k, line)
            })
            .collect()
    };
    let (a, b) = (model(left), model(now));
    let mut all = a.keys().chain(b.keys());
    let k = all.find(|k| a.get(*k) != b.get(*k))?;
    let say = |m: &BTreeMap<String, String>| m.get(k).cloned().unwrap_or("-".into());
    Some(format!("link {}>{}", say(&a), say(&b)))
}

/// Le monde et le modele du depart : ce que ROLL peut prendre y revient (le
/// reste, un bouton verrouille ou hors de la portee, garde sa valeur
/// d'aujourd'hui).
pub fn at_home(
    w: &World,
    t: &Track,
    s: &Settings,
    home: &Snap,
    links: &dyn Fn(&str) -> bool,
) -> (World, Track) {
    let mut out = w.clone();
    for c in &mut out.knobs {
        let shape = matches!(key::parse(&c.key), Some(key::Key::Shape(..)));
        if !shape && rollall::eligible(c, t, s) {
            if let Some(v) = home.vals.get(&c.key) {
                c.v = v.clamp(0.0, 1.0);
            }
        }
    }
    if s.scope_on(Area::Seq, Some(Sub::Steps)) {
        for q in &mut out.lanes {
            for (k, v) in q.vals.iter_mut().enumerate() {
                if let Some(x) = home.vals.get(&key::step(q.l, k)) {
                    *v = *x;
                }
            }
        }
    }
    if s.area_on(Area::Shp) {
        for n in out.shapes.iter().map(|x| x.0).collect::<Vec<_>>() {
            if let Some(sh) = home
                .shapes
                .get(&shapes::code(n))
                .and_then(|l| crate::mods::shape_of_line(l))
            {
                put_shape(&mut out, n, &sh);
            }
        }
    }
    let mut t2 = t.clone();
    if s.area_on(Area::Pad) {
        for (k, v) in [
            (rollall::PadK::X, &mut t2.pad.x),
            (rollall::PadK::Y, &mut t2.pad.y),
        ] {
            let k = key::pad(k);
            if t.knob(&k).taken(true, true) {
                if let Some(x) = home.vals.get(&k) {
                    *v = *x;
                }
            }
        }
        (t2.pad.ax, t2.pad.ay) = (t2.pad.x, t2.pad.y);
        if let Some(q) = out.pad.as_mut() {
            (q.x, q.y) = (t2.pad.x, t2.pad.y);
        }
    }
    if let Some(h) = crate::store::decode(&home.model) {
        // Les liens d'un bouton que MO, XY ou R peuvent reprendre.
        let free: Vec<&str> = out
            .knobs
            .iter()
            .filter(|c| rollall::eligible(c, t, s))
            .filter_map(|c| c.mkey.as_deref())
            .filter(|k| links(k))
            .collect();
        for k in free {
            match h.params.get(k) {
                Some(p) => {
                    t2.params.insert(k.to_string(), p.clone());
                }
                None => {
                    t2.params.remove(k);
                }
            }
        }
    }
    (out, t2)
}

// ---------------------------------------------------------------------------
// Le secours
// ---------------------------------------------------------------------------

/// Une piste muette : les reglages de CP Source hors de leur portee sure
/// reviennent a leur defaut, les pas du sequenceur dans leurs bornes, un
/// TRIG vide un pas sur deux. Rien de verrouille, rien d'une zone eteinte.
pub fn rescue(w: &World, t: &Track, s: &Settings) -> World {
    let mut out = w.clone();
    let on = |a: Area| s.area_on(a);
    for c in &mut out.knobs {
        if t.knob(&c.key).lock || !on(c.area) {
            continue;
        }
        let Some((lo, hi)) = c.safe else { continue };
        if c.v >= lo - 1e-9 && c.v <= hi + 1e-9 {
            continue;
        }
        match key::parse(&c.key) {
            Some(key::Key::Src(i)) => c.v = PARAMS[i].1.clamp(lo, hi),
            Some(key::Key::Seq(_)) => c.v = c.v.clamp(lo, hi),
            _ => {}
        }
    }
    if on(Area::Seq) {
        for q in &mut out.lanes {
            if let Some((lo, hi)) = rollsafe::lane(q.l) {
                q.vals.iter_mut().for_each(|v| *v = v.clamp(lo, hi));
            }
            if q.l == seqclip::TRIG && q.vals.iter().all(|v| *v < 0.5) {
                q.vals
                    .iter_mut()
                    .enumerate()
                    .for_each(|(k, v)| *v = f64::from(k % 2 == 0));
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// L'ecoute
// ---------------------------------------------------------------------------

/// Ce que l'oreille joue : CP Source reglee, sa modulation interne, les
/// notes.
#[derive(Clone)]
pub struct Scene {
    pub vals: [f64; N_PARAMS],
    pub samples: [Option<Arc<Sample>>; cp_source::LAYERS],
    pub table: Table,
    pub depths: [f64; ROUTES],
    /// Le pattern du sequenceur, s'il joue (sinon une petite phrase).
    pub seq: Option<Pattern>,
    pub bpm: f64,
    pub bar: f64,
}

impl Scene {
    pub fn new(vals: [f64; N_PARAMS]) -> Scene {
        Scene {
            vals,
            samples: Default::default(),
            table: Table::default(),
            depths: [0.5; ROUTES],
            seq: None,
            bpm: 120.0,
            bar: 4.0,
        }
    }

    /// Le meme son a entendre ?
    pub fn same(&self, o: &Scene) -> bool {
        self.vals == o.vals
            && self.table == o.table
            && self.depths == o.depths
            && self.seq == o.seq
            && self.bpm == o.bpm
    }

    /// Les notes jouees (debut, fin en secondes ; touche ; velocite), et la
    /// duree a ecouter : a partir de la premiere note, une seconde et demie au
    /// plus.
    fn notes(&self) -> (Vec<(f64, f64, u8, u8)>, f64) {
        const LONG: f64 = 1.5;
        let q = 60.0 / self.bpm.clamp(20.0, 400.0);
        let Some(p) = &self.seq else {
            let n = [(60, 0.0), (60, 0.25), (67, 0.5), (48, 0.75)];
            return (n.iter().map(|&(k, t)| (t, t + 0.2, k, 100)).collect(), 1.0);
        };
        let r = seqclip::render(p, 0);
        let first = r.notes.iter().map(|n| n.start).fold(f64::MAX, f64::min);
        let mut out: Vec<(f64, f64, u8, u8)> = r
            .notes
            .iter()
            .filter(|n| n.prob >= 25)
            .map(|n| {
                let a = (n.start - first) * q;
                (a, a + n.len.max(0.01) * q, n.pitch, n.vel)
            })
            .filter(|n| n.0 < LONG)
            .collect();
        out.sort_by(|a, b| a.0.total_cmp(&b.0));
        let end = (r.beats * q).clamp(0.5, LONG);
        (out, end)
    }
}

/// Ce qu'il faut de la piste pour jouer un tirage hors ligne.
pub struct Player {
    /// La piste telle qu'elle est (un reglage mene : sa base).
    pub now: Scene,
    /// Le GUID de CP Source, la chaine, ce que le plan des liens en sait.
    pub source: String,
    pub chain: Chain,
    pub ctx: links::Ctx,
    /// Les formes qui jouent (slot 1..16), les copies des globaux comprises.
    pub shapes: BTreeMap<usize, Shape>,
    pub amp: Option<Shape>,
}

impl Player {
    /// LA SCENE d'un monde et de son modele. `armed` : les formes que MO
    /// allume. `steps` : les pas sont tires, un pattern vide est donc un
    /// tirage muet ; sinon l'utilisateur joue autrement (un clip, le
    /// clavier), la petite phrase le remplace.
    pub fn scene(&self, w: &World, t: &Track, armed: &[i32], steps: bool) -> Scene {
        let mut sc = self.now.clone();
        for (k, ps) in t.params.iter().filter(|(_, ps)| ps.sel) {
            match split_pkey(k) {
                Some((g, i)) if g == self.source && i < N_PARAMS => sc.vals[i] = ps.base,
                _ => {}
            }
        }
        for c in &w.knobs {
            match (key::parse(&c.key), sc.seq.as_mut()) {
                (Some(key::Key::Src(i)), _) => sc.vals[i] = c.v,
                (Some(key::Key::Seq(4)), Some(q)) => q.set(seqclip::at::SWING, c.v * 100.0),
                (Some(key::Key::Seq(9)), Some(q)) => {
                    q.set(seqclip::at::TRANSP, (c.v * 48.0).round() - 24.0);
                }
                _ => {}
            }
        }
        if let Some(q) = sc.seq.as_mut() {
            for l in &w.lanes {
                for (k, v) in l.vals.iter().enumerate() {
                    q.set(seqclip::at::step(l.l, k), *v);
                }
            }
            if !steps && seqclip::render(q, 0).notes.is_empty() {
                sc.seq = None;
            }
        }
        let shape = |n: usize| {
            let on = self.shapes.contains_key(&n) || armed.contains(&shapes::code(n));
            let own = w.shapes.iter().find(|s| s.0 == n).map(|s| &s.1);
            own.filter(|_| on).or_else(|| self.shapes.get(&n)).cloned()
        };
        if let Some(fx) = self.chain.index_of(&self.source) {
            let plan = links::plan(t, &self.chain, &self.ctx);
            let b = srcmod::build(&plan.internal, fx, &shape, self.amp.as_ref());
            (sc.table, sc.depths) = (b.table, b.depths);
        }
        sc
    }
}

/// La ponderation K (BS.1770) a 48 kHz, puis plus rien au-dessus de 12 kHz :
/// ce que l'oreille entend d'un son.
struct Weigh([[f64; 2]; 3]);

const WEIGH: [[f64; 5]; 3] = [
    [
        1.53512485958697,
        -2.69169618940638,
        1.19839281085285,
        -1.69065929318241,
        0.73248077421585,
    ],
    [1.0, -2.0, 1.0, -1.99004745483398, 0.99007225036621],
    [
        0.292893218813452,
        0.585786437626905,
        0.292893218813452,
        0.0,
        0.171572875253810,
    ],
];

impl Weigh {
    fn step(&mut self, x: f64) -> f64 {
        let mut x = x;
        for (c, z) in WEIGH.iter().zip(self.0.iter_mut()) {
            let y = c[0] * x + z[0];
            z[0] = c[1] * x - c[3] * y + z[1];
            z[1] = c[2] * x - c[4] * y;
            x = y;
        }
        x
    }
}

const SR: f64 = 48000.0;
const BLOCK: usize = 96;
/// Les blocs d'une fenetre de mesure (50 ms).
const WIN: usize = 25;
/// Le silence, en decibels.
pub const SILENT: f64 = -120.0;

/// Le niveau d'une scene, en decibels ponderes : la moyenne de son tiers le
/// plus fort (un pattern clairseme n'est pas un son faible).
pub fn listen(sc: &Scene) -> f64 {
    let (notes, dur) = sc.notes();
    if notes.is_empty() {
        return SILENT;
    }
    let mut e = Engine::new(SR);
    let mut vals = sc.vals;
    // Le surechantillonnage ne change pas le niveau.
    if cp_source::enum_index(p::ANTI_ALIAS, vals[p::ANTI_ALIAS]) == Some(2) {
        vals[p::ANTI_ALIAS] = cp_source::enum_value(p::ANTI_ALIAS, 1).unwrap_or(0.5);
    }
    e.init_params(&vals);
    for (l, s) in sc.samples.iter().enumerate() {
        if let Some(s) = s {
            e.set_sample(l, Some(s.clone()));
        }
    }
    if !sc.table.is_empty() {
        e.set_mod_table(&sc.table);
        e.init_depths(&sc.depths);
    }
    let blocks = (dur * SR / BLOCK as f64) as usize;
    let at = |t: f64| (t * SR / BLOCK as f64).round() as usize;
    let (mut l, mut r) = ([0f32; BLOCK], [0f32; BLOCK]);
    let (mut wl, mut wr) = (Weigh([[0.0; 2]; 3]), Weigh([[0.0; 2]; 3]));
    let mut wins = vec![0.0f64; blocks.div_ceil(WIN).max(1)];
    for b in 0..blocks {
        let beats = b as f64 * BLOCK as f64 / SR * sc.bpm / 60.0;
        e.set_transport(Transport {
            tempo: sc.bpm,
            playing: true,
            beats: Some(beats),
            bar_start: Some((beats / sc.bar.max(0.25)).floor() * sc.bar),
            tsig: (4, 4),
        });
        for n in &notes {
            if at(n.1).max(at(n.0) + 1) == b {
                e.note_off(n.2);
            }
        }
        for n in &notes {
            if at(n.0) == b {
                e.note_on(n.2, n.3 as f32 / 127.0);
            }
        }
        l.fill(0.0);
        r.fill(0.0);
        e.process(&mut l, &mut r);
        let sum: f64 = l
            .iter()
            .zip(&r)
            .map(|(a, c)| wl.step(*a as f64).powi(2) + wr.step(*c as f64).powi(2))
            .sum();
        wins[b / WIN] += sum / (2 * BLOCK * WIN) as f64;
    }
    wins.sort_by(|a, b| b.total_cmp(a));
    let n = wins.len().div_ceil(3);
    let mean = wins[..n].iter().sum::<f64>() / n as f64;
    if mean.is_finite() {
        10.0 * (mean + 1e-12).log10()
    } else {
        SILENT
    }
}

/// La fourchette d'un son qu'on garde, en decibels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Band {
    pub lo: f64,
    pub hi: f64,
}

/// En dessous du depart (ou du son neuf), un tirage est perdu ; au-dessus,
/// il fait sursauter.
const UNDER: f64 = 10.0;
const OVER: f64 = 9.0;
/// Un depart sous ce niveau (sous le son neuf) est muet.
const LOST: f64 = 24.0;

impl Band {
    /// `fresh` : le son neuf aux niveaux de la piste ; `home` : le depart.
    /// Un depart doux ou fort, voulu, elargit la fourchette ; un depart muet
    /// ne compte pas.
    pub fn of(fresh: f64, home: f64) -> Band {
        let (mut lo, mut hi) = (fresh - UNDER, fresh + OVER);
        if !Band::lost(fresh, home) {
            lo = lo.min(home - UNDER / 2.0);
            hi = hi.max(home + OVER / 2.0);
        }
        Band { lo, hi }
    }

    /// Le depart est-il muet ?
    pub fn lost(fresh: f64, home: f64) -> bool {
        home < fresh - LOST
    }

    /// De combien ce niveau sort de la fourchette (0 : dedans).
    pub fn miss(&self, db: f64) -> f64 {
        (self.lo - db).max(db - self.hi).max(0.0)
    }
}

/// La fourchette d'un tirage qui part de `sc`, et s'il en part muet.
pub fn judge(sc: &Scene) -> (Band, bool) {
    let f = fresh_scene(sc);
    let (fresh, home) = std::thread::scope(|s| {
        let h = s.spawn(|| listen(&f));
        let home = listen(sc);
        (h.join().unwrap_or(SILENT), home)
    });
    (Band::of(fresh, home), Band::lost(fresh, home))
}

/// Le son neuf aux niveaux de `sc` (Level et le niveau de ses couches ;
/// eteints ou presque, ceux du defaut) : la reference d'une piste.
pub fn fresh_scene(sc: &Scene) -> Scene {
    let mut v: [f64; N_PARAMS] = std::array::from_fn(|i| PARAMS[i].1);
    if sc.vals[p::LEVEL] > 0.2 {
        v[p::LEVEL] = sc.vals[p::LEVEL];
    }
    Scene::new(v)
}

// ---------------------------------------------------------------------------
// Le choix
// ---------------------------------------------------------------------------

/// Les tirages ecoutes ensemble.
const WIDE: usize = 3;
/// Les tirages essayes, au plus, et le temps que ca peut prendre.
pub const TRIES: usize = 15;
pub const BUDGET: Duration = Duration::from_millis(90);

/// Le tirage garde.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Found {
    /// Son niveau (aucun : rien a ecouter).
    pub db: Option<f64>,
    pub tries: usize,
    /// Dans la fourchette.
    pub ok: bool,
}

/// Le premier tirage qui s'entend. `make` en fait un (sur le fil
/// principal) et la scene a ecouter (aucune : rien n'y change, il est bon) ;
/// l'ecoute se partage entre des fils. Au bout de [`TRIES`] ou de
/// [`BUDGET`], le plus proche de la fourchette.
pub fn search<T>(
    band: Band,
    budget: Duration,
    mut make: impl FnMut() -> (T, Option<Scene>),
) -> (T, Found) {
    let t0 = Instant::now();
    let mut best: Option<(T, f64, f64)> = None;
    let mut tries = 0;
    loop {
        let mut round = Vec::with_capacity(WIDE);
        for _ in 0..WIDE {
            let (x, sc) = make();
            let Some(sc) = sc else {
                return (
                    x,
                    Found {
                        db: None,
                        tries: tries + 1,
                        ok: true,
                    },
                );
            };
            round.push((x, sc));
        }
        let dbs: Vec<f64> = std::thread::scope(|s| {
            let hs: Vec<_> = round
                .iter()
                .map(|(_, sc)| s.spawn(move || listen(sc)))
                .collect();
            hs.into_iter().map(|h| h.join().unwrap_or(SILENT)).collect()
        });
        for ((x, _), db) in round.into_iter().zip(dbs) {
            tries += 1;
            let miss = band.miss(db);
            if best.as_ref().is_none_or(|b| miss < b.1) {
                best = Some((x, miss, db));
            }
            if miss <= 0.0 {
                break;
            }
        }
        let done = best.as_ref().is_some_and(|b| b.1 <= 0.0);
        if done || tries >= TRIES || t0.elapsed() >= budget {
            if let Some((x, miss, db)) = best {
                return (
                    x,
                    Found {
                        db: Some(db),
                        tries,
                        ok: miss <= 0.0,
                    },
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Apres coup : les effets
// ---------------------------------------------------------------------------

/// Ce que la surveillance demande.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Rien encore.
    Wait,
    /// La piste s'entend (ou il n'y a plus rien a surveiller).
    Fine,
    /// La Source sonne, la piste se tait.
    Lost,
}

/// La piste juste apres un tirage : la crete de la Source contre celle de la
/// piste (avant son curseur), le temps que les effets se posent.
#[derive(Clone, Debug, PartialEq)]
pub struct Watch {
    /// Le temps passe depuis le tirage, celui ou la Source sonnait
    /// (secondes).
    at: f64,
    heard: f64,
    src: f64,
    trk: f64,
}

/// Le passage d'un tirage : ce qui sonnait encore d'avant.
const SETTLE: f64 = 0.35;
/// Combien la Source doit sonner avant de juger.
const HEARD: f64 = 0.45;
/// La Source sonne-t-elle ? (-40 dB)
const PLAYS: f64 = 0.01;
/// Au-dela, plus rien a dire (la lecture s'est arretee).
const GIVE_UP: f64 = 6.0;
/// La piste est perdue a 30 dB sous la Source.
const GONE: f64 = 0.0316;

impl Default for Watch {
    fn default() -> Watch {
        Watch {
            at: 0.0,
            heard: 0.0,
            src: 0.0,
            trk: 0.0,
        }
    }
}

impl Watch {
    /// Un battement : `dt` secondes, la crete de la Source, celle de la piste
    /// ramenee a un curseur a 0 dB.
    pub fn tick(&mut self, dt: f64, src: f64, trk: f64) -> Verdict {
        self.at += dt.clamp(0.0, 0.25);
        if self.at < SETTLE {
            return Verdict::Wait;
        }
        self.src = self.src.max(src);
        self.trk = self.trk.max(trk);
        if src > PLAYS {
            self.heard += dt.clamp(0.0, 0.25);
        }
        if self.src > PLAYS && self.trk > self.src * GONE {
            return Verdict::Fine;
        }
        if self.heard >= HEARD {
            Verdict::Lost
        } else if self.at > GIVE_UP {
            Verdict::Fine
        } else {
            Verdict::Wait
        }
    }
}

/// Les reglages d'effets hors de leur portee sure, ramenes a son bord : le
/// dernier recours d'une piste que ses effets font taire.
pub fn rescue_fx(w: &World, t: &Track) -> Vec<(String, f64)> {
    w.knobs
        .iter()
        .filter(|c| c.area == Area::Fx && !t.knob(&c.key).lock)
        .filter_map(|c| {
            let (lo, hi) = c.safe?;
            let v = c.v.clamp(lo, hi);
            ((v - c.v).abs() > 1e-9).then(|| (c.key.clone(), v))
        })
        .collect()
}

/// Ce mode tourne-t-il autour du depart ?
pub fn around(m: Mode) -> bool {
    m == Mode::Variation
}

#[cfg(test)]
#[path = "rollear_tests.rs"]
mod tests;
