//! ROLL partout, dans la vue (la maquette `RollAll.dc.html`, validee) :
//!
//! - le MENU DE CHAQUE BOUTON, le meme partout (un parametre d'effet, un
//!   reglage de CP Source, du sequenceur, d'une forme, une macro, un bouton
//!   du pad) : « Roll this », « Lock », « Roll range… » (deux bornes, aussi
//!   dessinees sur l'anneau du bouton), « Roll amount », puis Modulate, Link
//!   to pad X / Y, Reset ;
//! - les MARQUES des boutons : un petit de (tire par ROLL ; gris hors de la
//!   portee), un petit cadenas (verrouille), l'arc ambre de la portee ;
//! - la ZONE ROLL du Pad : le reglage a cote de ROLL, le resume de la portee
//!   (« Effects · Source · Seq », « 4 / 37 »), l'histoire des cinq derniers
//!   tirages ;
//! - le POPOVER des reglages : la portee, l'intensite, le nombre, le mode,
//!   les reglages tout faits, « Lock what I touched ».
//!
//! La vue ne change rien d'elle-meme : chaque geste rend une `Act::Roll`
//! (`cp_fxc::rollall::Op`) ou une `Act::RollBack` que le module applique.

use cp_fxc::model::Track;
use cp_fxc::rollall::{
    self, AREAS, Area, COUNTS, Cand, Knob, Lane, Law, MODES, Op, PRESETS, PadK, ShapeK, World, key,
};
use cp_fxc::rollmod::ModSrc;
use cp_fxc::rollsafe::{self, Safe};
use cp_gfx::path::Path;
use cp_gfx::text::{Align, TextCache};
use cp_gfx::{Canvas, Color};
use cp_ui::paint::{Corners, rline, rrect, rrect_c};
use cp_ui::{Button, Icon, IconCache, Tokens};

use crate::build::{B, Chip, F, Item, Look, Tone};
use crate::draw::put;
use crate::osc::Face;
use crate::panels::{LANES, SEQ, SRC, lane_base};
use crate::{Act, Ctl, Data, Drag, FxRow, Guids, Js, ModRow, PadF, R, View};

// ---------------------------------------------------------------------------
// Les cles des boutons
// ---------------------------------------------------------------------------

/// Comment les accords partent : gratte, tenue, velocite.
const CHORD_KNOBS: std::ops::RangeInclusive<usize> = 251..=253;

/// Les boutons du sequenceur que ROLL tire : SWING, TRANSP, MUT, DICE, LO,
/// HI (ou la densite) de chaque voie, et ceux des accords.
pub fn seq_knob(p: usize) -> bool {
    p == 4
        || p == 9
        || CHORD_KNOBS.contains(&p)
        || ((20..218).contains(&p) && (18..=21).contains(&((p - 20) % 22)))
}

/// Le bouton du pad d'un reglage du pad ; aucun : ROLL ne le tire pas (le
/// glissement des liens, qui les ralentirait tous d'un coup).
pub fn pad_k(f: PadF) -> Option<PadK> {
    Some(match f {
        PadF::Smooth => PadK::Smooth,
        PadF::MaxSpeed => PadK::MaxSpeed,
        PadF::WalkSpeed => PadK::WalkSpeed,
        PadF::WalkJitter => PadK::WalkJitter,
        PadF::FigSpeed => PadK::FigSpeed,
        PadF::FigSize => PadK::FigSize,
        PadF::Slew => return None,
    })
}

/// La cle ROLL du bouton d'un controle (`cp_fxc::rollall::key`) ; aucune :
/// pas un bouton que ROLL tire. `sel_slot` : la forme choisie (ses boutons).
pub fn roll_key(c: &Ctl, sel_slot: i32) -> Option<String> {
    Some(match c {
        Ctl::Knob(k) => k.clone(),
        Ctl::Js(SRC, p) if rollall::src_rollable(*p) => key::src(*p),
        Ctl::Js(SEQ, p) if seq_knob(*p) => key::seq(*p),
        Ctl::ShapeKnob(k) => key::shape(cp_fxc::slots::shapes::slot(sel_slot)?, ShapeK::of(*k)),
        Ctl::Macro(n) => key::mac(*n),
        Ctl::PadField(f) => key::pad(pad_k(*f)?),
        _ => return None,
    })
}

/// La rangee d'effet d'un parametre (cle du modele).
fn row_of<'a>(fx: &'a [FxRow], k: &str) -> Option<&'a FxRow> {
    let (g, _) = cp_fxc::model::split_pkey(k)?;
    fx.iter().find(|r| r.guid == g)
}

/// Tire quand rien n'a ete dit : un parametre d'effet suivi ou d'un effet
/// maison ; tout autre bouton.
fn default_in(d: &Data, k: &str) -> bool {
    let house = row_of(d.fx, k).is_some_and(|r| r.house);
    let tracked = d.t.params.get(k).is_some_and(|p| p.sel);
    rollall::default_in(k, house, tracked, safe_in(d, k))
}

/// La duree d'un pas du sequenceur (secondes), s'il joue : l'attaque que
/// ROLL peut tirer en depend.
fn step_secs(seq: Option<&Js>, bpm: f64) -> Option<f64> {
    let j = seq.filter(|j| j.enabled && j.has(lane_base(0) + 17) && j.r(0) >= 0.5)?;
    Some(cp_fxc::seqclip::step_seconds(
        j.r(3),
        j.r(lane_base(0) + 17),
        bpm,
    ))
}

/// La surete d'un reglage de CP Source : la coupure suit le type du filtre.
fn src_safe(j: &Js, i: usize, step: Option<f64>) -> Safe {
    use cp_source::p;
    if i == p::CUTOFF && j.has(p::FILTER_TYPE) {
        let ty = cp_source::enum_index(p::FILTER_TYPE, j.n(p::FILTER_TYPE));
        return rollsafe::cutoff(ty.unwrap_or(0));
    }
    rollsafe::src(i, step)
}

/// La surete d'un parametre d'effet : la table des effets maison, ou les
/// sorties d'un autre, reconnues a leur nom.
pub fn fx_safe(r: &FxRow, p: &crate::ParamRow) -> Safe {
    match cp_fxc::house::Kind::of_name(&r.name).filter(|_| r.house) {
        Some(k) => rollsafe::house(k, p.index),
        None => rollsafe::named(&p.name),
    }
}

/// Le dosage d'un effet qu'un lot vient de poser : assez pour l'entendre.
const BATCH_MIX: (f64, f64) = (0.35, 1.0);
/// Les reglages d'un effet tiers qu'un lot tire : tous s'il en a peu, sinon
/// quelques-uns (un egaliseur en a des centaines).
const BATCH_FEW: usize = 24;
const BATCH_SOME: usize = 8;

/// LES BOUTONS D'UN EFFET QU'UN LOT VIENT DE POSER (`cp_fxc::batch`) : tires
/// dans leur portee sure, comme ROLL en mode Fresh a pleine intensite (cales
/// si ROLL est en Musical). `read` : ses valeurs de depart. Rend (rang,
/// valeur).
pub fn batch_values(
    r: &FxRow,
    read: &dyn Fn(usize) -> f64,
    s: &cp_fxc::roll::Settings,
    ctx: &rollall::Ctx,
    rng: &mut cp_fxc::roll::Rng,
) -> Vec<(usize, f64)> {
    let mut knobs: Vec<Cand> = Vec::new();
    for p in &r.params {
        let mut safe = fx_safe(r, p);
        // Le dosage d'un effet tiers : tire aussi (ROLL le laisse).
        let word = p.name.trim().to_lowercase();
        if word.starts_with("mix") || word.starts_with("dry/wet") {
            let (lo, hi) = safe.span().unwrap_or((0.0, 1.0));
            safe = Safe::Range(lo.max(BATCH_MIX.0).min(hi), hi.min(BATCH_MIX.1));
        }
        if !safe.rolls() {
            continue;
        }
        let mut c = Cand::new(p.key.clone(), read(p.index), fx_law(p.steps)).with_safe(safe);
        c.default_in = true;
        knobs.push(c);
    }
    if !r.house && knobs.len() > BATCH_FEW {
        knobs.retain(|c| c.law == Law::Cont);
        rng.shuffle(&mut knobs);
        knobs.truncate(BATCH_SOME);
    }
    let mut set = s.clone();
    set.set_area(rollall::Area::Fx, true);
    (set.mode, set.intensity, set.count) = (rollall::Mode::Fresh, 1.0, 0);
    let t = Track::default();
    let w = World {
        knobs,
        ..World::default()
    };
    let mut out = rollall::plan(&w, &t, &set, ctx, rng, true).knobs;
    if s.mode == rollall::Mode::Musical {
        (set.mode, set.intensity) = (rollall::Mode::Musical, 0.0);
        for (k, v) in &mut out {
            if let Some(c) = w.knobs.iter().find(|c| c.key == *k) {
                let c = Cand { v: *v, ..c.clone() };
                *v = rollall::roll_value(&c, &t.knob(k), &set, ctx, rng);
            }
        }
    }
    out.into_iter()
        .filter_map(|(k, v)| Some((cp_fxc::model::split_pkey(&k)?.1, v)))
        .collect()
}

/// La surete du parametre d'effet `k` (cle du modele) ; inconnu : libre.
pub fn fx_safe_of(fx: &[FxRow], k: &str) -> Safe {
    row_of(fx, k)
        .and_then(|r| Some((r, r.params.iter().find(|p| p.key == k)?)))
        .map_or(Safe::Free, |(r, p)| fx_safe(r, p))
}

/// La surete du bouton `k` (`cp_fxc::rollsafe`), a cette image.
fn safe_in(d: &Data, k: &str) -> Safe {
    if key::is_fx(k) {
        return fx_safe_of(d.fx, k);
    }
    let step = step_secs(d.seq, d.amp.tempo.bpm);
    match (key::parse(k), d.source) {
        (Some(key::Key::Src(i)), Some(j)) => src_safe(j, i, step),
        _ => rollsafe::of_key(k, step),
    }
}

// ---------------------------------------------------------------------------
// Ce qu'un tirage peut prendre
// ---------------------------------------------------------------------------

/// Ce que le monde de ROLL lit (la vue de ses donnees, le module de son
/// etat : la meme recette).
pub struct Inputs<'a> {
    pub t: &'a Track,
    pub fx: &'a [FxRow],
    pub source: Option<&'a Js>,
    pub seq: Option<&'a Js>,
    pub mods: &'a [ModRow],
    /// Les macros (aucune : pas de bridge, rien ou les ecrire).
    pub macros: Option<[f64; 8]>,
    /// La course des bases des effets (les reglages de ROLL).
    pub span: (f64, f64),
    /// Les GUID des effets internes : le parametre que mene chaque bouton du
    /// systeme (`Cand::mkey`).
    pub guids: &'a Guids,
    /// Le tempo du projet (la duree d'un pas).
    pub bpm: f64,
}

/// La loi d'un parametre d'effet par ses crans (0 continu, 2 interrupteur).
fn fx_law(steps: u8) -> Law {
    match steps {
        0 | 1 => Law::Cont,
        2 => Law::Toggle,
        n => Law::Steps(n as usize),
    }
}

/// Les voies du sequenceur et leurs boutons (leurs lois : `panels::LANES`).
fn seq_world(j: &Js, knobs: &mut Vec<Cand>, lanes: &mut Vec<Lane>) {
    let knob = |p: usize, law: Law| Cand::new(key::seq(p), j.n(p), law);
    if j.has(4) {
        knobs.push(knob(4, Law::Steps(101)));
    }
    if j.has(9) {
        knobs.push(knob(
            9,
            Law::Semis {
                n: 49,
                st0: -24,
                abs: false,
            },
        ));
    }
    // Les accords eteints ne se tirent pas : on ne les entend pas.
    if j.has(*CHORD_KNOBS.end()) && crate::chordpad::flags(j) & cp_fxc::slots::seq::PLAYER_ON != 0 {
        knobs.extend(CHORD_KNOBS.map(|p| knob(p, Law::Cont)));
    }
    for (l, lane) in LANES.iter().enumerate() {
        let b = lane_base(l);
        if !j.has(b + 21) {
            continue;
        }
        let span = Law::Steps(((lane.max - lane.min).round() as usize + 1).max(2));
        knobs.push(knob(b + 18, Law::Steps(101)));
        knobs.push(knob(b + 19, Law::Steps(101)));
        if lane.bools {
            knobs.push(knob(b + 21, Law::Cont));
        } else {
            let law = if lane.int { span } else { Law::Cont };
            knobs.push(knob(b + 20, law));
            knobs.push(knob(b + 21, law));
        }
        let len = j.r(b + 16).round().clamp(1.0, 16.0) as usize;
        let (lo, hi) = if lane.bools {
            (0.0, j.r(b + 21))
        } else {
            (j.r(b + 20), j.r(b + 21))
        };
        lanes.push(Lane {
            l,
            vals: (0..len).map(|k| j.r(b + k)).collect(),
            lo,
            hi,
            dice: (j.r(b + 19) / 100.0).clamp(0.0, 1.0),
            bools: lane.bools,
            int: lane.int,
        });
    }
}

/// Le parametre (cle du modele) que mene le bouton du systeme `k` : celui
/// de « Modulate » ([`crate::internal_key`]) ; `shape` : la forme du slot
/// d'un bouton de forme (calee, sa vitesse ne se mene pas).
fn model_key(k: &str, g: &Guids, shape: Option<&cp_shape::Shape>) -> Option<String> {
    use key::Key;
    let (c, sel) = match key::parse(k)? {
        Key::Src(p) => (Ctl::Js(SRC, p), 0),
        Key::Seq(p) => (Ctl::Js(SEQ, p), 0),
        Key::Shape(n, sk) => (Ctl::ShapeKnob(sk as u8), cp_fxc::slots::shapes::code(n)),
        Key::Mac(n) => (Ctl::Macro(n), 0),
        _ => return None,
    };
    crate::internal_key(&c, g, sel, crate::First::of(shape))
}

/// L'inverse de [`model_key`] : la cle ROLL du bouton qui mene le parametre
/// `mkey` (un parametre d'effet : la sienne ; le PITCH MOD d'une couche : son
/// PITCH). Aucune : pas un bouton que ROLL tire (un pas, une enveloppe).
pub fn roll_key_of(mkey: &str, g: &Guids) -> Option<String> {
    use cp_fxc::slots::{bridge, shapes};
    use cp_shape::jsfx::Field;
    let (guid, i) = cp_fxc::model::split_pkey(mkey)?;
    let is = |o: &Option<String>| o.as_deref() == Some(guid);
    if is(&g.source) {
        let p = (0..cp_source::LAYERS)
            .map(|l| cp_source::layer_param(l, cp_source::g::PITCH))
            .find(|&p| cp_source::link_target(p) == i)
            .unwrap_or(i);
        return rollall::src_rollable(p).then(|| key::src(p));
    }
    if is(&g.seq) {
        return seq_knob(i).then(|| key::seq(i));
    }
    if is(&g.shapes) {
        let (n, f) = shapes::field_of(i)?;
        let sk = match f {
            Field::Rate | Field::Time => ShapeK::Speed,
            Field::Amount => ShapeK::Amount,
            Field::Smooth => ShapeK::Smooth,
            Field::Random => ShapeK::Random,
            _ => return None,
        };
        return Some(key::shape(n + 1, sk));
    }
    if is(&g.bridge) {
        let k = i.checked_sub(bridge::MACRO_IN).filter(|k| *k < 8)?;
        return Some(key::mac(k as u8 + 1));
    }
    if [&g.sg, &g.notes, &g.keys].into_iter().any(is) {
        return None;
    }
    key::is_fx(mkey).then(|| mkey.to_string())
}

/// Tout ce qu'un tirage peut prendre sur la piste. `skip` : des parametres
/// que ROLL ne touche pas (ceux qu'aucun lien ne peut mener). Chaque bouton
/// du systeme porte le parametre qu'il mene ; les modulateurs de la piste
/// (ses formes allumees, les siennes et les copies des globaux, ses sources
/// de note, SEQ A / B) sont ceux que MO pose.
pub fn world(i: &Inputs, skip: &dyn Fn(&str) -> bool) -> World {
    let mut w = World::default();
    for r in i.fx.iter().filter(|r| !r.detached) {
        w.chain += 1;
        for p in r.params.iter().filter(|p| !skip(&p.key)) {
            let ps = i.t.params.get(&p.key);
            let tracked = ps.is_some_and(|s| s.sel);
            let v = match ps {
                Some(s) if s.sel => s.base,
                _ => p.live,
            };
            let safe = fx_safe(r, p);
            let mut c = Cand::new(p.key.clone(), v, fx_law(p.steps)).with_safe(safe);
            c.default_in = rollall::default_in(&p.key, r.house, tracked, safe);
            c.span = i.span;
            w.knobs.push(c);
        }
    }
    let fx_end = w.knobs.len();
    if let Some(j) = i.source {
        // Ce qui s'entend : ni un oscillateur eteint, ni un reglage sans effet
        // dans son mode (sauf choisi a la main) ; un tirage ne se perd pas.
        let guid = i.guids.source.as_deref();
        let step = step_secs(i.seq, i.bpm);
        for p in 0..cp_source::N_PARAMS {
            if rollall::src_rollable(p)
                && j.has(p)
                && (crate::osc::rolls(j, i.t, guid, p)
                    || i.t.knob(&key::src(p)).include == Some(true))
            {
                let c = Cand::new(key::src(p), j.n(p), rollall::src_law(p));
                w.knobs.push(c.with_safe(src_safe(j, p, step)));
            }
        }
    }
    if let Some(j) = i.seq {
        seq_world(j, &mut w.knobs, &mut w.lanes);
        if j.has(cp_fxc::slots::seq::MOD_OUT[1]) {
            w.sources.push(ModSrc::seq(221));
            w.sources.push(ModSrc::seq(222));
        }
    }
    for m in i.mods.iter().filter(|m| !m.global()) {
        let (Some(slot), Some(sh)) = (m.slot, m.shape.as_ref()) else {
            continue;
        };
        let Some(n) = cp_fxc::slots::shapes::slot(slot) else {
            continue;
        };
        let sh = match i.guids.shapes.as_deref() {
            Some(g) => cp_fxc::rollear::shape_at_base(i.t, g, n, sh),
            None => sh.clone(),
        };
        w.knobs.extend(rollall::shape_cands(n, &sh));
        w.shapes.push((n, sh));
    }
    for m in i.mods {
        match (m.slot, m.shape.as_ref()) {
            (Some(code), Some(sh)) if m.on && cp_fxc::slots::shapes::slot(code).is_some() => {
                w.sources.push(ModSrc::shape(code, sh));
            }
            (Some(code), None) if (231..=234).contains(&code) => {
                w.sources.push(ModSrc::note(code));
            }
            _ => {}
        }
    }
    if let Some(m) = i.macros {
        for (k, v) in m.iter().enumerate() {
            w.knobs
                .push(Cand::new(key::mac(k as u8 + 1), *v, Law::Cont));
        }
    }
    for c in &mut w.knobs[fx_end..] {
        let shape = match key::parse(&c.key) {
            Some(key::Key::Shape(n, _)) => i
                .mods
                .iter()
                .find(|m| m.slot == Some(cp_fxc::slots::shapes::code(n)))
                .and_then(|m| m.shape.as_ref()),
            _ => None,
        };
        c.mkey = model_key(&c.key, i.guids, shape).filter(|k| !skip(k));
        // Mene, un bouton part de sa base : l'image montre ou sa source
        // l'emmene, et ROLL prendrait un instant du LFO pour son reglage.
        let ps = c.mkey.as_ref().and_then(|k| i.t.params.get(k));
        if let Some(b) = ps.filter(|p| p.sel).map(|p| p.base) {
            if cp_fxc::rollear::drives(c).is_some() {
                c.v = b.clamp(0.0, 1.0);
            }
        }
    }
    let p = &i.t.pad;
    let pads: &[PadK] = match p.nav {
        cp_fxc::model::Nav::Manual => &[PadK::Smooth, PadK::MaxSpeed],
        cp_fxc::model::Nav::Walk if p.walk_sync == 0 => &[PadK::WalkSpeed, PadK::WalkJitter],
        cp_fxc::model::Nav::Walk => &[],
        cp_fxc::model::Nav::Figures => &[PadK::FigSpeed, PadK::FigSize],
    };
    for k in pads {
        w.knobs
            .push(Cand::new(key::pad(*k), rollall::pad_get(p, *k), Law::Cont));
    }
    w.pad = Some(p.clone());
    w
}

/// Le monde des donnees d'une image.
pub fn world_of(d: &Data) -> World {
    let span = (
        d.roll.base_min.min(d.roll.base_max),
        d.roll.base_min.max(d.roll.base_max),
    );
    world(
        &Inputs {
            t: d.t,
            fx: d.fx,
            source: d.source,
            seq: d.seq,
            mods: d.mods,
            macros: d.bridge.then_some(d.macros),
            span,
            guids: &d.guids,
            bpm: d.amp.tempo.bpm,
        },
        &|_| false,
    )
}

/// Ce que Musical sait de la piste : la gamme et la tonique du sequenceur
/// (sinon celles de CP Source, sinon do majeur), le tempo.
pub fn ctx_of(seq: Option<&Js>, source: Option<&Js>, bpm: f64, bar: f64) -> rollall::Ctx {
    let mut c = rollall::Ctx {
        bpm,
        bar,
        ..rollall::Ctx::default()
    };
    if let Some(j) = seq.filter(|j| j.has(7)) {
        c.degrees = crate::panels::scale_degrees(j.r(7).round().max(0.0) as usize);
        c.root = j.r(6).round() as i32;
    } else if let Some(j) = source {
        use cp_source::{enum_index, p};
        let sc = enum_index(p::SCALE, j.n(p::SCALE)).unwrap_or(0);
        if sc >= 2 {
            c.degrees = crate::panels::scale_degrees(sc - 1);
            c.root = enum_index(p::SCALE_ROOT, j.n(p::SCALE_ROOT)).unwrap_or(0) as i32;
        }
    }
    c
}

// ---------------------------------------------------------------------------
// L'etat de la vue
// ---------------------------------------------------------------------------

/// Les rangees du menu d'un bouton (`Ctl::RollMenu`).
pub mod row {
    pub const ROLL: u8 = 0;
    pub const LOCK: u8 = 1;
    pub const RANGE: u8 = 2;
    pub const RANGE_EDIT: u8 = 3;
    pub const AMOUNT: u8 = 4;
    pub const MODULATE: u8 = 5;
    pub const PAD_X: u8 = 6;
    pub const PAD_Y: u8 = 7;
    pub const RESET: u8 = 8;
}

/// Les controles du popover des reglages (`Ctl::RollPop`).
pub mod pop {
    pub const CLOSE: u16 = 0;
    pub const ALL: u16 = 1;
    pub const NONE: u16 = 2;
    /// + le rang de la zone.
    pub const AREA: u16 = 10;
    /// + le rang de la partie (`rollall::SUBS`).
    pub const SUB: u16 = 20;
    pub const INTENSITY: u16 = 40;
    /// + le rang du nombre (`rollall::COUNTS`).
    pub const COUNT: u16 = 50;
    /// + le rang du mode.
    pub const MODE: u16 = 60;
    /// + le rang du reglage tout fait.
    pub const PRESET: u16 = 70;
    pub const LOCK_TOUCHED: u16 = 80;
}

/// Le menu d'un bouton, ouvert.
#[derive(Clone, Debug, PartialEq)]
pub struct KnobMenu {
    pub ctl: Ctl,
    pub key: String,
    /// La case du bouton (le menu se pose dessous, ou dessus).
    pub at: R,
    /// « Roll range… » ouvert : ses deux bornes.
    pub range_open: bool,
    /// Ce que l'image d'avant savait (refait a chaque image) : tire quand
    /// rien n'est dit, le parametre que Modulate ouvre, ce que ROLL sait du
    /// bouton.
    pub default_in: bool,
    pub mod_key: Option<String>,
    pub knob: Knob,
    /// Sa portee sure (`cp_fxc::rollsafe`), tant qu'aucune n'est choisie.
    pub safe: Option<(f64, f64)>,
}

impl KnobMenu {
    /// La portee des tirages : la sienne, choisie, ou la sure.
    fn span(&self) -> (f64, f64) {
        match self.safe {
            Some(s) if !self.knob.narrowed() => s,
            _ => (self.knob.lo, self.knob.hi),
        }
    }
}

/// Ce que la vue tient de ROLL.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RollUi {
    pub menu: Option<KnobMenu>,
    /// Le popover des reglages.
    pub settings: bool,
    /// L'intensite a l'image d'avant (le curseur part d'elle).
    intensity: f64,
    /// La carte d'un axe (`axisui`), et le reglage de chacun a l'image
    /// d'avant (le geste part de lui).
    pub axis: Option<crate::axisui::AxisCard>,
    pub(crate) dials: [Option<cp_fxc::roll::Dial>; 8],
}

/// Un curseur tire (`Drag::RollSlide`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Slide {
    /// Une borne de la portee (0 bas, 1 haut), l'autre a sa place.
    Range {
        which: u8,
        other: f64,
    },
    Amount,
    Intensity,
    /// Le reglage d'un axe (0 sa borne basse, 1 la haute, 2 sa part).
    Axis {
        a: cp_fxc::roll::Axis,
        which: u8,
        other: f64,
    },
}

/// La position (0..1) d'un point sur un curseur horizontal.
pub(crate) fn along(r: R, x: f32) -> f64 {
    ((x - r.x) / r.w.max(1.0)).clamp(0.0, 1.0) as f64
}

impl View {
    /// Ouvre ou ferme les reglages de ROLL (le reglage a cote de ROLL, le
    /// resume de la portee, le menu de ROLL).
    pub fn toggle_roll_settings(&mut self) {
        self.roll.settings = !self.roll.settings;
        self.mark();
    }

    pub fn open_roll_settings(&mut self) {
        self.roll.settings = true;
        self.roll.menu = None;
        self.mark();
    }

    /// Le menu d'un bouton est ouvert (sa cle).
    pub fn roll_menu_key(&self) -> Option<&str> {
        self.roll.menu.as_ref().map(|m| m.key.as_str())
    }

    /// Ouvre le menu du bouton `c` pose en `r`.
    pub(crate) fn open_knob_menu(&mut self, c: &Ctl, r: R) -> bool {
        let Some(k) = roll_key(c, self.sel_slot) else {
            return false;
        };
        self.modpop = None;
        self.roll.menu = Some(KnobMenu {
            ctl: c.clone(),
            key: k,
            at: r,
            range_open: false,
            default_in: true,
            mod_key: None,
            knob: Knob::default(),
            safe: None,
        });
        self.mark();
        true
    }

    /// Ferme ce qui est ouvert (le menu d'abord) ; vrai s'il y avait
    /// quelque chose.
    pub(crate) fn roll_close(&mut self) -> bool {
        if self.roll.axis.take().is_some() {
            self.mark();
            return true;
        }
        if self.roll.menu.take().is_some() {
            self.mark();
            return true;
        }
        if std::mem::take(&mut self.roll.settings) {
            self.mark();
            return true;
        }
        false
    }

    /// Avant l'image : ce que le menu doit savoir du modele.
    pub(crate) fn roll_prepare(&mut self, d: &Data) {
        self.roll.intensity = d.roll.intensity;
        self.roll.dials = cp_fxc::roll::AXES.map(|a| d.roll.dial(a));
        if d.track.is_none() {
            self.roll.menu = None;
            self.roll.axis = None;
            return;
        }
        let sel = self.sel_slot;
        let Some(m) = self.roll.menu.as_mut() else {
            return;
        };
        m.default_in = default_in(d, &m.key);
        m.knob = d.t.knob(&m.key);
        m.safe = safe_in(d, &m.key).span();
        let loops = d
            .mods
            .iter()
            .find(|x| x.slot == Some(sel))
            .and_then(|x| x.shape.as_ref())
            .is_none_or(|s| s.mode.loops());
        m.mod_key = match &m.ctl {
            Ctl::Knob(k) => Some(k.clone()),
            c => crate::internal_key(c, &d.guids, sel, loops),
        };
    }

    /// Apres l'image : un menu dont le bouton n'est plus la se ferme.
    pub(crate) fn roll_after(&mut self) {
        let gone = self
            .roll
            .menu
            .as_ref()
            .is_some_and(|m| !self.items.iter().any(|i| i.ctl == m.ctl));
        if gone {
            self.roll.menu = None;
            self.mark();
        }
        let gone =
            |c: crate::axisui::AxisCard| !self.items.iter().any(|i| i.ctl == Ctl::RollAxis(c.axis));
        if self.roll.axis.is_some_and(gone) {
            self.roll.axis = None;
            self.mark();
        }
    }

    /// Un appui : les popovers de ROLL le prennent (une rangee, un
    /// curseur, leur carte), le menu d'un bouton se ferme ailleurs, un clic
    /// droit sur un bouton l'ouvre. `None` : pas pour ROLL.
    pub(crate) fn roll_down(&mut self, c: &Ctl, x: f32, y: f32, b: Button) -> Option<Option<Act>> {
        let on_menu = matches!(c, Ctl::RollMenu(_))
            || matches!(c, Ctl::JsSet(SRC, i, _) if cp_source::fm_of(*i).is_some())
            || (matches!(c, Ctl::RollCard(true)) && self.roll.menu.is_some());
        if self.roll.menu.is_some() && !on_menu {
            // Un appui hors du menu le ferme, et s'arrete la.
            self.roll.menu = None;
            self.mark();
            return Some(Some(Act::Changed));
        }
        match c {
            // Le petit carre : un clic bascule ; le clic droit est celui de
            // son bouton (son menu).
            Ctl::RollPick(k) if b == Button::Left => {
                let key = roll_key(k, self.sel_slot)?;
                let look = self.items.iter().rev().find(|i| &i.ctl == c)?;
                let Look::Roll(l) = &look.look else {
                    return Some(None);
                };
                let RLook::Pick { on, natural, .. } = **l else {
                    return Some(None);
                };
                Some(Some(Act::Roll(Op::Pick { key, on, natural })))
            }
            Ctl::RollPick(k) if b == Button::Right => {
                let k = (**k).clone();
                self.roll_down(&k, x, y, b)
                    .or(Some(Some(Act::Menu(k, x, y))))
            }
            Ctl::RollCard(_) => Some(None),
            Ctl::RollMenu(i) if b == Button::Left => Some(self.menu_press(*i, x)),
            Ctl::RollMenu(_) => Some(None),
            Ctl::RollPop(i) if b == Button::Left => Some(self.pop_press(*i, x)),
            Ctl::RollPop(_) => Some(None),
            Ctl::RollGear | Ctl::RollScope if b == Button::Left => {
                self.toggle_roll_settings();
                Some(Some(Act::Changed))
            }
            Ctl::RollHist(i) if b == Button::Left => Some(Some(Act::RollBack(*i as usize))),
            Ctl::OscArea(l) if b == Button::Right => {
                let k = self.osc_main(*l as usize)?;
                self.roll_down(&k, x, y, b)
                    .or(Some(Some(Act::Menu(k, x, y))))
            }
            _ if b == Button::Right && !self.patch.on => {
                // Le bouton de ce controle (une rangee peut le poser avec
                // d'autres elements du meme controle).
                let r = self
                    .items
                    .iter()
                    .rev()
                    .find(|i| &i.ctl == c && matches!(i.look, Look::Knob { .. }))?
                    .r;
                let _ = (x, y);
                self.open_knob_menu(c, r).then_some(Some(Act::Changed))
            }
            _ => None,
        }
    }

    fn menu_press(&mut self, i: u8, x: f32) -> Option<Act> {
        let m = self.roll.menu.clone()?;
        let (mx, my) = self.mouse;
        let close = |v: &mut View| {
            v.roll.menu = None;
            v.mark();
        };
        match i {
            row::ROLL => Some(Act::Roll(Op::Include {
                key: m.key,
                default_in: m.default_in,
            })),
            row::LOCK => Some(Act::Roll(Op::Lock(m.key))),
            row::RANGE => {
                if let Some(mm) = self.roll.menu.as_mut() {
                    mm.range_open = !mm.range_open;
                }
                self.mark();
                Some(Act::Changed)
            }
            row::RANGE_EDIT => {
                let r = self.rect_of(&Ctl::RollMenu(row::RANGE_EDIT))?;
                let t = along(r, x);
                let (lo, hi) = m.span();
                let which = u8::from((t - lo).abs() > (t - hi).abs());
                let other = if which == 0 { hi } else { lo };
                self.drag = Some(Drag::RollSlide {
                    what: Slide::Range { which, other },
                    r,
                    fine: None,
                });
                Some(range_op(&m.key, which, other, t, m.safe.is_some()))
            }
            row::AMOUNT => {
                let r = self.rect_of(&Ctl::RollMenu(row::AMOUNT))?;
                self.drag = Some(Drag::RollSlide {
                    what: Slide::Amount,
                    r,
                    fine: None,
                });
                Some(Act::Roll(Op::Amount {
                    key: m.key,
                    v: along(r, x),
                }))
            }
            row::MODULATE => {
                let k = m.mod_key?;
                close(self);
                Some(Act::Menu(Ctl::Src(k), mx, my))
            }
            row::PAD_X | row::PAD_Y => {
                if !self.pad_linkable(&m.ctl) {
                    return None;
                }
                close(self);
                Some(Act::Drop(if i == row::PAD_X { -1 } else { -2 }, m.ctl))
            }
            row::RESET => {
                close(self);
                Some(Act::Reset(m.ctl))
            }
            _ => None,
        }
    }

    /// Un bouton que le pad peut mener (Link to pad X / Y).
    fn pad_linkable(&self, c: &Ctl) -> bool {
        match c {
            Ctl::Knob(_) | Ctl::Macro(_) | Ctl::ShapeKnob(_) => true,
            Ctl::Js(SEQ, p) => crate::seq_modulable(*p),
            Ctl::Js(SRC, p) => cp_source::is_modulable(*p),
            _ => false,
        }
    }

    fn pop_press(&mut self, i: u16, x: f32) -> Option<Act> {
        use rollall::SUBS;
        let op = match i {
            pop::CLOSE => {
                self.roll.settings = false;
                self.mark();
                return Some(Act::Changed);
            }
            pop::ALL => Op::All,
            pop::NONE => Op::None,
            pop::INTENSITY => {
                let r = self.rect_of(&Ctl::RollPop(pop::INTENSITY))?;
                self.drag = Some(Drag::RollSlide {
                    what: Slide::Intensity,
                    r,
                    fine: None,
                });
                Op::Intensity(along(r, x))
            }
            pop::LOCK_TOUCHED => Op::LockTouched,
            i if (pop::AREA..pop::AREA + 7).contains(&i) => {
                Op::Area(AREAS[(i - pop::AREA) as usize])
            }
            i if (pop::SUB..pop::SUB + SUBS.len() as u16).contains(&i) => {
                Op::Sub(SUBS[(i - pop::SUB) as usize])
            }
            i if (pop::COUNT..pop::COUNT + 5).contains(&i) => {
                Op::Count(COUNTS[(i - pop::COUNT) as usize])
            }
            i if (pop::MODE..pop::MODE + 3).contains(&i) => {
                Op::Mode(MODES[(i - pop::MODE) as usize])
            }
            i if (pop::PRESET..pop::PRESET + 3).contains(&i) => {
                Op::Preset(PRESETS[(i - pop::PRESET) as usize])
            }
            _ => return None,
        };
        Some(Act::Roll(op))
    }

    /// Un curseur de ROLL tire ; `fine` (Maj a l'appui) : relatif et dix
    /// fois plus fin, depuis (x, valeur).
    pub(crate) fn roll_slide(
        &mut self,
        what: Slide,
        r: R,
        x: f32,
        fine: Option<(f32, f64)>,
    ) -> Option<Act> {
        let t = match fine {
            Some((x0, v0)) => (v0 + ((x - x0) / r.w.max(1.0)) as f64 * 0.1).clamp(0.0, 1.0),
            None => along(r, x),
        };
        Some(match what {
            Slide::Range { which, other } => {
                let m = self.roll.menu.as_ref()?;
                range_op(&m.key, which, other, t, m.safe.is_some())
            }
            Slide::Amount => Act::Roll(Op::Amount {
                key: self.roll.menu.as_ref()?.key.clone(),
                v: t,
            }),
            Slide::Intensity => Act::Roll(Op::Intensity(t)),
            Slide::Axis { a, which, other } => crate::axisui::dial_op(a, which, other, t),
        })
    }
}

/// Une borne tiree : elle ne passe pas l'autre (2 % entre elles).
/// `safe` : ce bouton a une portee sure. Ouvrir la sienne en entier est
/// alors un choix : elle se garde un rien plus courte que la course, pour ne
/// pas se lire « jamais choisie ».
fn range_op(k: &str, which: u8, other: f64, t: f64, safe: bool) -> Act {
    let (lo, mut hi) = if which == 0 {
        (t.min(other - 0.02).max(0.0), other)
    } else {
        (other, t.max(other + 0.02).min(1.0))
    };
    if safe && lo <= 0.001 && hi >= 0.999 {
        hi = 0.998;
    }
    Act::Roll(Op::Range {
        key: k.to_string(),
        lo,
        hi,
    })
}

// ---------------------------------------------------------------------------
// Ce qui se dessine
// ---------------------------------------------------------------------------

/// Ce qui se dessine a gauche d'une rangee de menu.
#[derive(Clone, Debug, PartialEq)]
pub enum Left {
    None,
    /// Une case a cocher (allumee : l'accent).
    Check(bool),
    Glyph(Icon, Color),
    /// Un cadenas.
    Lock(Color),
    /// Le petit arc ambre de la portee.
    Arc,
    /// Le point d'un axe du pad.
    Dot(Color),
}

/// Ce qui se dessine a droite.
#[derive(Clone, Debug, PartialEq)]
pub enum Right {
    None,
    Dice(Color),
    Chevron,
}

/// Les sortes de curseur.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SliderKind {
    /// La portee : l'ambre entre deux poignees, la valeur du bouton.
    Range,
    /// Le montant : l'accent jusqu'au pouce.
    Amount,
    /// L'intensite : l'accent, trois reperes, la poignee.
    Intensity,
}

/// L'aspect des elements de ROLL (`Look::Roll`).
#[derive(Clone, Debug, PartialEq)]
pub enum RLook {
    /// L'arc de la portee d'un bouton (la meme case que lui ; `rings` : les
    /// anneaux de modulation qu'il contourne) ; `bar` : un nombre, sa portee
    /// se dessine sur sa course.
    Mark {
        size: f32,
        bar: bool,
        mini: bool,
        range: (f64, f64),
        edit: bool,
        rings: usize,
    },
    /// LE PETIT CARRE d'un bouton, a lui seul un controle (`Ctl::RollPick`)
    /// : plein, le prochain tirage le prend ; vide, il le laisse ; un
    /// cadenas, jamais. Un clic bascule. `quiet` : un petit bouton sans nom
    /// (une rangee, une voie) ne montre son carre vide qu'au survol.
    Pick {
        on: bool,
        lock: bool,
        natural: bool,
        mini: bool,
        quiet: bool,
    },
    /// La carte d'un popover : sa bande de titre, son pied, le bec a gauche
    /// (`caret` : sa hauteur dans la carte).
    Card {
        head: f32,
        foot: f32,
        caret: Option<f32>,
    },
    /// Une rangee de menu.
    Row {
        left: Left,
        label: String,
        hint: String,
        right: Right,
        lit: bool,
        enabled: bool,
    },
    Slider {
        kind: SliderKind,
        lo: f64,
        hi: f64,
        mark: Option<f64>,
    },
    /// Un bouton de texte discret (All, None).
    TextBtn(String),
    /// L'interrupteur de « Lock what I touched ».
    Switch { on: bool, label: String },
    /// Le resume de la portee : son texte, « 4 / 37 ».
    Summary {
        text: String,
        pill: String,
        lit: bool,
    },
    /// Un tirage de l'histoire : son numero, ses barres ; `cur` : celui ou
    /// l'on est ; `empty` : une place pas encore prise ; `home` : le depart
    /// de Variation (son point).
    Hist {
        n: String,
        bars: [f32; 8],
        cur: bool,
        empty: bool,
        home: bool,
    },
    /// Le pied du popover : « Each ROLL is one undo step », Ctrl+Z.
    Foot,
    /// La pastille d'un axe (`axisui`) : son nom, son reglage ecrit et trace,
    /// armee, sa carte ouverte.
    Axis {
        label: &'static str,
        value: String,
        dial: Option<cp_fxc::roll::Dial>,
        on: bool,
        lit: bool,
        /// Arme, a zero : ROLL n'en fera rien.
        idle: bool,
    },
    /// Le de d'un effet (`Ctl::FxVerb(_, 7)`) : le petit carre de ses
    /// boutons, pour tout l'effet.
    FxDice { on: bool },
}

pub(crate) fn roll_item(b: &mut B, r: R, ctl: Ctl, l: RLook, tip: &str) {
    b.push(r, ctl, Look::Roll(Box::new(l)), tip);
}

/// Le de de la maquette (une case, quatre points).
fn dice(cv: &mut Canvas<'_>, x: f32, y: f32, sz: f32, c: Color, fill: Option<Color>) {
    let k = sz / 10.0;
    if let Some(f) = fill {
        rrect(cv, x + 1.0 * k, y + 1.0 * k, 8.0 * k, 8.0 * k, 1.5 * k, f);
    }
    rline(
        cv,
        x + 1.5 * k,
        y + 1.5 * k,
        7.0 * k,
        7.0 * k,
        1.2 * k,
        1.2 * k,
        c,
    );
    for (a, b) in [(3.6, 3.6), (6.4, 6.4), (6.4, 3.6), (3.6, 6.4)] {
        cv.fill_circle(x + a * k, y + b * k, 0.75 * k, c);
    }
}

/// Le cadenas de la maquette.
fn lock(cv: &mut Canvas<'_>, x: f32, y: f32, sz: f32, c: Color, fill: Option<Color>) {
    let k = sz / 10.0;
    if let Some(f) = fill {
        rrect(cv, x + 1.5 * k, y + 4.0 * k, 7.0 * k, 5.2 * k, 1.0 * k, f);
    }
    let mut p = Path::new();
    p.move_to(x + 3.0 * k, y + 4.5 * k);
    p.line_to(x + 3.0 * k, y + 3.2 * k);
    p.cubic_to(
        x + 3.0 * k,
        y + 0.6 * k,
        x + 7.0 * k,
        y + 0.6 * k,
        x + 7.0 * k,
        y + 3.2 * k,
    );
    p.line_to(x + 7.0 * k, y + 4.5 * k);
    cv.stroke_path(&p, 1.2 * k, c);
    rline(
        cv,
        x + 2.0 * k,
        y + 4.5 * k,
        6.0 * k,
        4.2 * k,
        0.6 * k,
        1.2 * k,
        c,
    );
}

/// Le point d'un bouton tourne pour la valeur `v` (270 degres, l'ecart en
/// bas : celui de `draw`).
fn knob_pt(cx: f32, cy: f32, r: f32, v: f64) -> (f32, f32) {
    let a = (-135.0 + 270.0 * v.clamp(0.0, 1.0)) as f32 * std::f32::consts::PI / 180.0;
    (cx + r * a.sin(), cy - r * a.cos())
}

#[allow(clippy::too_many_arguments)]
fn arc(cv: &mut Canvas<'_>, cx: f32, cy: f32, r: f32, v0: f64, v1: f64, w: f32, c: Color) {
    let (a, b) = (v0.min(v1), v0.max(v1));
    if b - a < 1e-4 {
        return;
    }
    let n = ((b - a) * 48.0).ceil().clamp(3.0, 96.0) as usize;
    let mut p = Path::new();
    for i in 0..=n {
        let (x, y) = knob_pt(cx, cy, r, a + (b - a) * i as f64 / n as f64);
        if i == 0 {
            p.move_to(x, y);
        } else {
            p.line_to(x, y);
        }
    }
    cv.stroke_path(&p, w, c);
}

/// Dessine un element de ROLL.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw(
    cv: &mut Canvas<'_>,
    text: &mut TextCache,
    icons: &mut IconCache,
    tk: &Tokens,
    r: R,
    l: &RLook,
    hov: bool,
) {
    let c = &tk.c;
    let s = tk.scale;
    match l {
        RLook::Pick {
            on,
            lock: lk,
            mini,
            quiet,
            ..
        } => {
            let sz = if *mini { tk.s(8.0) } else { tk.s(9.0) };
            let (x, y) = (r.cx() - sz / 2.0, r.cy() - sz / 2.0);
            let fill = mini.then_some(c.panel);
            if hov {
                rrect(
                    cv,
                    x - tk.s(3.0),
                    y - tk.s(3.0),
                    sz + tk.s(6.0),
                    sz + tk.s(6.0),
                    tk.r.cell,
                    c.raised,
                );
            }
            if *lk {
                lock(cv, x, y, sz, c.text, fill);
            } else if *on {
                dice(cv, x, y, sz, if hov { c.bright } else { c.accent }, fill);
            } else if hov || !*quiet {
                let col = if hov { c.text } else { c.tick.fade(0.75) };
                rline(cv, x + 0.5, y + 0.5, sz - 1.0, sz - 1.0, 1.5 * s, 1.0, col);
            }
        }
        RLook::Mark {
            bar: true,
            range: (lo, hi),
            ..
        } => {
            let (x0, w) = (r.x + tk.s(6.0), r.w - tk.s(12.0));
            let y = r.bottom() - 1.5 * s;
            let at = |v: f64| x0 + w * v.clamp(0.0, 1.0) as f32;
            cv.fill_rect(at(*lo), y - 0.75 * s, at(*hi) - at(*lo), 1.5 * s, c.warn);
        }
        RLook::Mark {
            size,
            mini,
            range: (lo, hi),
            edit,
            rings,
            ..
        } => {
            // La geometrie du bouton (celle de `draw`).
            let ks = if *mini {
                size.min(r.w).min(r.h)
            } else {
                size.min(r.w).min(r.h - tk.s(16.0)).min(tk.s(32.0))
            }
            .max(tk.s(12.0));
            let cx = r.cx();
            let cy = if *mini {
                r.cy()
            } else {
                r.y + tk.s(2.0) + ks / 2.0 + tk.s(5.0)
            };
            let rt = ks / 2.0 - tk.s(2.0);
            let ra = rt + tk.s(4.0) + *rings as f32 * 3.0 * s;
            let w = if *edit { 2.5 * s } else { 1.6 * s };
            let col = if *edit { c.warn } else { c.warn.fade(0.8) };
            arc(cv, cx, cy, ra, *lo, *hi, w, col);
            for v in [*lo, *hi] {
                let (x0, y0) = knob_pt(cx, cy, ra - 2.5 * s, v);
                let (x1, y1) = knob_pt(cx, cy, ra + 2.5 * s, v);
                cv.line(x0, y0, x1, y1, 1.5 * s, c.warn);
            }
        }
        RLook::Card { head, foot, caret } => {
            let rr = tk.r.panel;
            rrect(cv, r.x, r.y, r.w, r.h, rr, c.panel);
            if *head > 0.0 {
                rrect_c(
                    cv,
                    r.x + 1.0,
                    r.y + 1.0,
                    r.w - 2.0,
                    *head,
                    rr - 1.0,
                    Corners::TOP,
                    c.bar,
                );
                cv.fill_rect(r.x + 1.0, r.y + *head, r.w - 2.0, 1.0, c.seam);
            }
            if *foot > 0.0 {
                let fy = r.bottom() - 1.0 - *foot;
                rrect_c(
                    cv,
                    r.x + 1.0,
                    fy,
                    r.w - 2.0,
                    *foot,
                    rr - 1.0,
                    Corners::BOTTOM,
                    c.bar,
                );
                cv.fill_rect(r.x + 1.0, fy, r.w - 2.0, 1.0, c.seam);
            }
            rline(cv, r.x, r.y, r.w, r.h, rr, 1.0, c.seam);
            if let Some(cy) = caret {
                let k = tk.s(6.0);
                let y = (r.y + cy).round() + 0.5;
                let x = r.x + 0.5;
                let mut p = Path::new();
                p.move_to(x, y - k - 0.5);
                p.line_to(x - k, y);
                p.line_to(x, y + k + 0.5);
                p.close();
                cv.fill_path(&p, c.panel);
                cv.line(x, y - k, x - k, y, 1.0, c.seam);
                cv.line(x - k, y, x, y + k, 1.0, c.seam);
            }
        }
        RLook::Row {
            left,
            label,
            hint,
            right,
            lit,
            enabled,
        } => {
            if (hov && *enabled) || *lit {
                rrect(cv, r.x, r.y, r.w, r.h, tk.r.ctl, c.raised);
            }
            let fg = if *enabled { c.text } else { c.disabled };
            let ix = r.x + tk.s(8.0);
            let iw = tk.s(14.0);
            let ic = R::new(ix, r.y, iw, r.h);
            match left {
                Left::None => {}
                Left::Check(on) => {
                    let b = tk.s(14.0);
                    let (bx, by) = (ic.cx() - b / 2.0, (r.cy() - b / 2.0).round());
                    if *on {
                        rrect(cv, bx, by, b, b, tk.r.cell, c.accent);
                        let k = b / 12.0;
                        let mut p = Path::new();
                        p.move_to(bx + 2.5 * k, by + 6.5 * k);
                        p.line_to(bx + 4.8 * k, by + 8.8 * k);
                        p.line_to(bx + 9.5 * k, by + 3.5 * k);
                        cv.stroke_path(&p, 1.8 * k, c.on_accent);
                    } else {
                        rline(cv, bx, by, b, b, tk.r.cell, 1.0, c.tick);
                    }
                }
                Left::Glyph(i, col) => {
                    let sz = tk.icon.md;
                    icons.draw(
                        cv,
                        *i,
                        (ic.cx() - sz as f32 / 2.0).round(),
                        (ic.cy() - sz as f32 / 2.0).round(),
                        sz,
                        *col,
                        false,
                    );
                }
                Left::Lock(col) => {
                    let sz = tk.s(11.0);
                    lock(cv, ic.cx() - sz / 2.0, ic.cy() - sz / 2.0, sz, *col, None);
                }
                Left::Arc => {
                    let (cx, cy) = (ic.cx(), ic.cy() + tk.s(3.0));
                    let rr = tk.s(6.0);
                    let mut p = Path::new();
                    for i in 0..=16 {
                        let a = std::f32::consts::PI * (1.0 + i as f32 / 16.0);
                        let (x, y) = (cx + rr * a.cos(), cy + rr * a.sin());
                        if i == 0 {
                            p.move_to(x, y);
                        } else {
                            p.line_to(x, y);
                        }
                    }
                    cv.stroke_path(&p, 1.6 * s, c.warn);
                }
                Left::Dot(col) => {
                    cv.fill_circle(ic.cx(), ic.cy(), tk.s(3.5), *col);
                }
            }
            let tx = ix + iw + tk.s(8.0);
            let mut right_w = 0.0;
            match right {
                Right::None => {}
                Right::Dice(col) => {
                    let sz = tk.s(10.0);
                    right_w = sz + tk.s(8.0);
                    dice(
                        cv,
                        r.right() - tk.s(8.0) - sz,
                        r.cy() - sz / 2.0,
                        sz,
                        *col,
                        None,
                    );
                }
                Right::Chevron => {
                    right_w = tk.s(16.0);
                    let sz = tk.icon.sm;
                    icons.draw(
                        cv,
                        Icon::ChevronRight,
                        (r.right() - tk.s(8.0) - sz as f32).round(),
                        (r.cy() - sz as f32 / 2.0).round(),
                        sz,
                        c.dim,
                        false,
                    );
                }
            }
            put(
                text,
                cv,
                tk.font(F::Body),
                tx,
                r.y,
                (r.right() - tx - right_w).max(0.0),
                r.h,
                label,
                fg,
                Align::Left,
            );
            if !hint.is_empty() {
                put(
                    text,
                    cv,
                    tk.font(F::Small),
                    tx,
                    r.y,
                    (r.right() - tx - tk.s(8.0) - right_w).max(0.0),
                    r.h,
                    hint,
                    c.dim,
                    Align::Right,
                );
            }
        }
        RLook::Slider { kind, lo, hi, mark } => {
            let t6 = tk.s(6.0);
            let ty = (r.cy() - t6 / 2.0).round();
            rrect(cv, r.x, ty, r.w, t6, t6 / 2.0, c.field);
            let at = |v: f64| r.x + r.w * v.clamp(0.0, 1.0) as f32;
            match kind {
                SliderKind::Range => {
                    let (a, b) = (at(*lo), at(*hi));
                    rrect(cv, a, ty, (b - a).max(1.0), t6, t6 / 2.0, c.warn.fade(0.7));
                    if let Some(v) = mark {
                        let x = at(*v);
                        cv.fill_rect(
                            (x - s).round(),
                            r.cy() - tk.s(6.0),
                            (2.0 * s).max(1.0),
                            tk.s(12.0),
                            c.accent,
                        );
                    }
                    let (hw, hh) = (tk.s(8.0), tk.s(16.0));
                    for x in [a, b] {
                        rrect(
                            cv,
                            (x - hw / 2.0).round(),
                            (r.cy() - hh / 2.0).round(),
                            hw,
                            hh,
                            tk.r.cell,
                            c.text_hi,
                        );
                        rline(
                            cv,
                            (x - hw / 2.0).round(),
                            (r.cy() - hh / 2.0).round(),
                            hw,
                            hh,
                            tk.r.cell,
                            1.0,
                            c.seam,
                        );
                    }
                }
                SliderKind::Amount | SliderKind::Intensity => {
                    let x = at(*hi);
                    if x - r.x >= 1.0 {
                        rrect(cv, r.x, ty, x - r.x, t6, t6 / 2.0, c.accent);
                    }
                    if *kind == SliderKind::Intensity {
                        for q in [0.25, 0.5, 0.75] {
                            cv.fill_rect(
                                at(q).round(),
                                r.cy() - tk.s(5.0),
                                1.0,
                                tk.s(10.0),
                                c.tick,
                            );
                        }
                    }
                    let (hw, hh) = if *kind == SliderKind::Intensity {
                        (tk.s(8.0), tk.s(16.0))
                    } else {
                        (tk.s(6.0), tk.s(14.0))
                    };
                    rrect(
                        cv,
                        (x - hw / 2.0).round(),
                        (r.cy() - hh / 2.0).round(),
                        hw,
                        hh,
                        tk.r.cell,
                        c.text_hi,
                    );
                }
            }
        }
        RLook::FxDice { on } => {
            if hov {
                rrect(cv, r.x, r.y, r.w, r.h, tk.r.ctl, c.raised);
            }
            let sz = tk.s(11.0);
            let (x, y) = ((r.cx() - sz / 2.0).round(), (r.cy() - sz / 2.0).round());
            if *on {
                let col = if hov { c.accent_hover } else { c.accent };
                dice(cv, x, y, sz, col, None);
            } else {
                let col = if hov { c.text } else { c.tick };
                rline(cv, x + 0.5, y + 0.5, sz - 1.0, sz - 1.0, 1.5 * s, 1.0, col);
            }
        }
        RLook::Axis {
            label,
            value,
            dial,
            on,
            lit,
            idle,
        } => {
            crate::axisui::draw_chip(cv, text, tk, r, hov, label, value, *dial, *on, *lit, *idle);
        }
        RLook::TextBtn(label) => {
            if hov {
                rrect(cv, r.x, r.y, r.w, r.h, tk.r.cell, c.raised);
            }
            put(
                text,
                cv,
                tk.font(F::Small),
                r.x,
                r.y,
                r.w,
                r.h,
                label,
                c.text,
                Align::Center,
            );
        }
        RLook::Switch { on, label } => {
            let (w, h) = (tk.s(28.0), tk.s(16.0));
            let y = (r.cy() - h / 2.0).round();
            rrect(
                cv,
                r.x,
                y,
                w,
                h,
                h / 2.0,
                if *on { c.accent } else { c.field },
            );
            rline(cv, r.x, y, w, h, h / 2.0, 1.0, c.seam);
            let d = tk.s(10.0);
            let kx = if *on {
                r.x + w - d - tk.s(3.0)
            } else {
                r.x + tk.s(3.0)
            };
            cv.fill_circle(kx + d / 2.0, y + h / 2.0, d / 2.0, c.bright);
            let lx = r.x + w + tk.s(8.0);
            let sz = tk.s(10.0);
            lock(cv, lx, r.cy() - sz / 2.0, sz, c.text, None);
            let tx = lx + sz + tk.s(8.0);
            put(
                text,
                cv,
                tk.font(F::Body),
                tx,
                r.y,
                (r.right() - tx).max(0.0),
                r.h,
                label,
                if hov { c.bright } else { c.text },
                Align::Left,
            );
        }
        RLook::Summary { text: t, pill, lit } => {
            let rr = tk.r.ctl;
            rrect(
                cv,
                r.x,
                r.y,
                r.w,
                r.h,
                rr,
                if hov { tk.hover(c.field) } else { c.field },
            );
            rline(
                cv,
                r.x,
                r.y,
                r.w,
                r.h,
                rr,
                1.0,
                if *lit { c.accent } else { c.seam },
            );
            let sz = tk.icon.md;
            icons.draw(
                cv,
                Icon::Grid,
                (r.x + tk.s(8.0)).round(),
                (r.cy() - sz as f32 / 2.0).round(),
                sz,
                c.dim,
                false,
            );
            let f = tk.font(F::Small);
            let pw = (text.measure_t(f.font, pill, f.track) + 2.0 * tk.s(6.0)).ceil();
            let (ph, px) = (tk.s(16.0), r.right() - tk.s(5.0) - pw);
            rrect(
                cv,
                px,
                (r.cy() - ph / 2.0).round(),
                pw,
                ph,
                ph / 2.0,
                c.panel,
            );
            put(
                text,
                cv,
                f,
                px,
                (r.cy() - ph / 2.0).round(),
                pw,
                ph,
                pill,
                c.value,
                Align::Center,
            );
            let tx = r.x + tk.s(8.0) + sz as f32 + tk.s(6.0);
            put(
                text,
                cv,
                tk.font(F::Label),
                tx,
                r.y,
                (px - tk.s(6.0) - tx).max(0.0),
                r.h,
                t,
                c.text,
                Align::Left,
            );
        }
        RLook::Hist {
            n,
            bars,
            cur,
            empty,
            home,
        } => {
            let rr = tk.r.ctl;
            let bg = if *cur {
                c.raised
            } else if hov && !*empty {
                tk.hover(c.field)
            } else {
                c.field
            };
            rrect(cv, r.x, r.y, r.w, r.h, rr, bg);
            rline(
                cv,
                r.x,
                r.y,
                r.w,
                r.h,
                rr,
                1.0,
                if *cur { c.accent } else { c.seam },
            );
            if *empty {
                return;
            }
            // Les barres : 8 de 3 px, 1 entre, dans 34 x 16.
            let (bw, gap) = (tk.s(3.0), tk.s(1.1));
            let total = 8.0 * bw + 7.0 * gap;
            let x0 = r.cx() - total / 2.0;
            let base = r.y + tk.s(18.0);
            let col = if *cur { c.accent } else { c.tick };
            for (j, v) in bars.iter().enumerate() {
                let hh = tk.s(2.0) + v.clamp(0.0, 1.0) * tk.s(12.0);
                cv.fill_rect(x0 + j as f32 * (bw + gap), base - hh, bw, hh, col);
            }
            put(
                text,
                cv,
                tk.font(F::Tiny),
                r.x,
                base + tk.s(1.0),
                r.w,
                tk.s(12.0),
                n,
                if *cur { c.bright } else { c.dim },
                Align::Center,
            );
            if *home {
                let d = tk.s(4.0);
                let m = tk.s(4.0);
                rrect(cv, r.x + m, r.y + m, d, d, d / 2.0, c.accent);
            }
        }
        RLook::Foot => {
            let sz = tk.icon.md;
            icons.draw(
                cv,
                Icon::RotateCcw,
                (r.x + tk.s(10.0)).round(),
                (r.cy() - sz as f32 / 2.0).round(),
                sz,
                c.dim,
                false,
            );
            let tx = r.x + tk.s(10.0) + sz as f32 + tk.s(6.0);
            put(
                text,
                cv,
                tk.font(F::Label),
                tx,
                r.y,
                r.w,
                r.h,
                "Each ROLL is one undo step",
                c.dim,
                Align::Left,
            );
            let f = tk.font(F::Small);
            let kw = (text.measure_t(f.font, "Ctrl+Z", f.track) + 2.0 * tk.s(5.0)).ceil();
            let kh = tk.s(16.0);
            let (kx, ky) = (r.right() - tk.s(10.0) - kw, (r.cy() - kh / 2.0).round());
            rrect(cv, kx, ky, kw, kh, tk.r.cell, c.raised);
            rline(cv, kx, ky, kw, kh, tk.r.cell, 1.0, c.seam);
            put(
                text,
                cv,
                f,
                kx,
                ky,
                kw,
                kh,
                "Ctrl+Z",
                c.bright,
                Align::Center,
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Les marques des boutons
// ---------------------------------------------------------------------------

/// Pose les marques de ROLL apres chaque bouton que ROLL peut tirer (dans sa
/// zone, dessinees juste apres lui) : l'arc de sa portee, son petit carre.
pub(crate) fn marks(items: &mut Vec<Item>, v: &View, d: &Data, tk: &Tokens) {
    let mut out: Vec<Item> = Vec::with_capacity(items.len() + 64);
    for it in items.drain(..) {
        let key = roll_key(&it.ctl, v.sel_slot);
        let knob = match &it.look {
            Look::Knob {
                size,
                label,
                rings,
                enabled: true,
                face,
                ..
            } => Some((*size, label.is_empty(), rings.len(), *face)),
            _ => None,
        };
        let (Some(k), Some((size, mini, rings, face))) = (key, knob) else {
            out.push(it);
            continue;
        };
        // Un effet que ROLL laisse (son de eteint) : rien a montrer.
        let place = rollall::place(&k).filter(|_| !row_of(d.fx, &k).is_some_and(|r| r.detached));
        let Some((area, sub)) = place else {
            out.push(it);
            continue;
        };
        let (r, clip, ctl) = (it.r, it.clip, it.ctl.clone());
        out.push(it);
        let kn = d.t.knob(&k);
        let edit = v.roll.menu.as_ref().filter(|m| m.key == k && m.range_open);
        let span = edit.map_or((kn.lo, kn.hi), KnobMenu::span);
        let edit = edit.is_some();
        if kn.narrowed() || edit {
            out.push(Item {
                r,
                ctl: Ctl::None,
                look: Look::Roll(Box::new(RLook::Mark {
                    size,
                    bar: face != Face::Dial,
                    mini,
                    range: span,
                    edit,
                    rings,
                })),
                tip: String::new(),
                clip,
            });
        }
        // Une note tient tout son creux : son menu suffit.
        if face == Face::Note {
            continue;
        }
        let num = face == Face::Num;
        let (scope, def) = (d.roll.scope_on(area, sub), default_in(d, &k));
        let on = kn.taken(scope, def);
        let left = matches!(key::parse(&k), Some(key::Key::Mac(_)));
        let pick = Ctl::RollPick(Box::new(ctl.clone()));
        out.push(Item {
            r: match num {
                true => R::new(
                    r.right() - tk.s(13.0),
                    r.y - tk.s(1.0),
                    tk.s(14.0),
                    tk.s(14.0),
                ),
                false => pick_rect(tk, r, mini, left),
            },
            look: Look::Roll(Box::new(RLook::Pick {
                on,
                lock: kn.lock,
                natural: scope && def,
                mini: mini || num,
                quiet: (mini || num) && v.hover != ctl,
            })),
            tip: match (kn.lock, on) {
                (true, _) => "Locked: ROLL never touches it · click: unlock".into(),
                (_, true) => "ROLL takes this knob · click: leave it out".into(),
                _ => "ROLL leaves this knob alone · click: take it".to_string(),
            },
            ctl: pick,
            clip,
        });
    }
    *items = out;
}

/// Le petit carre d'un bouton pose dans `r` et sa cible (3 px autour) : son
/// coin du haut a droite (a gauche pour une macro, sa pastille est a
/// droite) ; a cheval sur le coin d'un petit bouton sans nom.
fn pick_rect(tk: &Tokens, r: R, mini: bool, left: bool) -> R {
    let (sz, x, y) = if mini {
        (tk.s(8.0), r.right() - tk.s(5.0), r.y - tk.s(3.0))
    } else if left {
        (tk.s(9.0), r.x + tk.s(3.0), r.y + tk.s(1.0))
    } else {
        (tk.s(9.0), r.right() - tk.s(12.0), r.y + tk.s(1.0))
    };
    let m = tk.s(3.0);
    R::new(x - m, y - m, sz + 2.0 * m, sz + 2.0 * m)
}

// ---------------------------------------------------------------------------
// La zone ROLL du Pad
// ---------------------------------------------------------------------------

/// Le resume de la portee : les zones allumees (« Effects · Source · Seq »)
/// et « par tirage / dans la portee ».
pub fn summary(d: &Data) -> (String, String) {
    let w = world_of(d);
    let n = rollall::count(&w, d.t, d.roll);
    let on: Vec<&str> = AREAS
        .iter()
        .filter(|a| d.roll.area_on(**a) && n.per_area[a.index()] > 0)
        .map(|a| a.short())
        .collect();
    let text = if on.is_empty() {
        "Nothing in scope".to_string()
    } else {
        on.join(" · ")
    };
    (text, format!("{} / {}", n.per_roll(d.roll), n.total))
}

/// ROLL et son reglage, les huit axes, le resume, l'histoire ; rend le bas.
pub(crate) fn pad_area(b: &mut B, v: &View, d: &Data, ix: f32, iw: f32, y: f32) -> f32 {
    let tk = b.tk;
    let gap = tk.sp.x6;
    let mut y = y;
    // ROLL : 30 px d'accent ; son reglage, une case de 30 a cote.
    let rollh = tk.h.xl;
    let gw = rollh;
    b.button_ex(
        R::new(ix, y, iw - gw - tk.sp.x4, rollh),
        Ctl::Roll,
        "ROLL",
        None,
        true,
        true,
        Tone::Accent,
        &format!(
            "Roll what is in scope ({} of 8 axes armed) · one undo step\nRight-click: roll now, settings, presets",
            d.roll.armed_count()
        ),
    );
    b.button(
        R::new(ix + iw - gw, y, gw, rollh),
        Ctl::RollGear,
        "",
        Some(Icon::SlidersVertical),
        v.roll.settings,
        "ROLL settings: scope, intensity, count, mode",
    );
    y += rollh + gap;
    // Les huit axes, en deux rangees de quatre.
    let ag = tk.sp.x3;
    let aw = ((iw - 3.0 * ag) / 4.0).floor();
    let ah = tk.s(26.0);
    for i in 0..cp_fxc::roll::AXES.len() {
        let r = R::new(
            ix + (aw + ag) * (i % 4) as f32,
            y + (ah + ag) * (i / 4) as f32,
            aw,
            ah,
        );
        crate::axisui::chip(b, v, d, r, i);
    }
    y += 2.0 * ah + ag + gap;
    // Le resume de la portee : un clic ouvre les reglages.
    let (t, pill) = summary(d);
    let sh = tk.s(26.0);
    roll_item(
        b,
        R::new(ix, y, iw, sh),
        Ctl::RollScope,
        RLook::Summary {
            text: t,
            pill,
            lit: v.roll.settings,
        },
        "What ROLL touches · click: the settings",
    );
    y += sh + gap;
    // L'histoire : les cinq derniers tirages.
    let hh = tk.s(14.0);
    b.text(
        R::new(ix, y, iw / 2.0, hh),
        "HISTORY",
        F::CapsSm,
        tk.c.dim,
        Align::Left,
    );
    let cur = d
        .hist
        .and_then(|h| h.current())
        .map(|e| format!("#{}", e.n));
    if let Some(n) = &cur {
        b.text(
            R::new(ix + iw / 2.0, y, iw / 2.0, hh),
            n,
            F::Small,
            tk.c.dim,
            Align::Right,
        );
    }
    y += hh + tk.sp.x4;
    let n = rollall::HISTORY;
    let hg = tk.sp.x4;
    let ew = ((iw - hg * (n as f32 - 1.0)) / n as f32).floor();
    let eh = tk.s(34.0);
    for i in 0..n {
        let r = R::new(ix + (ew + hg) * i as f32, y, ew, eh);
        let e = d.hist.and_then(|h| h.entries.get(i).map(|e| (h, e)));
        match e {
            Some((h, e)) => {
                let now = h.cur == i;
                let home = h.home.as_ref().is_some_and(|x| x.n == e.n);
                roll_item(
                    b,
                    r,
                    Ctl::RollHist(i as u8),
                    RLook::Hist {
                        n: format!("#{}", e.n),
                        bars: h.finger(i),
                        cur: now,
                        empty: false,
                        home,
                    },
                    &match (now, home) {
                        (_, true) => format!("#{} · the start: Variation turns around it", e.n),
                        (true, _) => format!("#{} · now · click: start from it", e.n),
                        _ => format!("#{} · click: back to it, start from it", e.n),
                    },
                );
            }
            None => roll_item(
                b,
                r,
                Ctl::None,
                RLook::Hist {
                    n: String::new(),
                    bars: [0.0; 8],
                    cur: false,
                    empty: true,
                    home: false,
                },
                "",
            ),
        }
    }
    y + eh
}

// ---------------------------------------------------------------------------
// Les popovers
// ---------------------------------------------------------------------------

/// Les popovers ouverts, par-dessus tout : les reglages, puis le menu d'un
/// bouton.
pub(crate) fn overlay(b: &mut B, v: &View, d: &Data, w: f32, h: f32) {
    if d.track.is_none() {
        return;
    }
    if v.roll.settings {
        settings(b, d, w, h);
    }
    if let Some(m) = &v.roll.menu {
        knob_menu(b, v, d, m, w, h);
    }
    if let Some(m) = &v.roll.axis {
        crate::axisui::card(b, d, m, w, h);
    }
}

/// Le nom, le groupe et la valeur d'un bouton (l'en-tete de son menu).
fn knob_names(b: &B, d: &Data, m: &KnobMenu) -> (String, String, String) {
    let (label, value, tip) = b
        .items
        .iter()
        .rev()
        .find(|i| i.ctl == m.ctl)
        .map(|i| match &i.look {
            Look::Knob { label, value, .. } => (label.clone(), value.clone(), i.tip.clone()),
            _ => Default::default(),
        })
        .unwrap_or_default();
    // Un petit bouton sans nom : le premier mot de son infobulle (« MUT »).
    let name = if label.is_empty() {
        tip.split([' ', '·', '\n'])
            .find(|w| !w.is_empty())
            .unwrap_or("")
            .to_string()
    } else {
        label
    };
    let group = match rollall::place(&m.key) {
        Some((Area::Fx, _)) => row_of(d.fx, &m.key).map_or("Effect".into(), |r| r.name.clone()),
        Some((Area::Src, Some(s))) => format!("Source · {}", s.label()),
        Some((Area::Seq, _)) => match rollall::key::parse(&m.key) {
            Some(rollall::key::Key::Seq(p)) if CHORD_KNOBS.contains(&p) => "Chords".into(),
            Some(rollall::key::Key::Seq(p)) if p >= 20 => {
                format!("Seq {}", LANES[((p - 20) / 22).min(8)].name)
            }
            _ => "Sequencer".into(),
        },
        Some((Area::Shp, _)) => d
            .mods
            .iter()
            .find(|x| x.slot == Some(300 + shape_n(&m.key) as i32))
            .map_or("Shape".into(), |x| x.name.clone()),
        Some((a, _)) => a.label().to_string(),
        None => String::new(),
    };
    (name.to_uppercase(), group, value)
}

fn shape_n(k: &str) -> usize {
    match rollall::key::parse(k) {
        Some(rollall::key::Key::Shape(n, _)) => n,
        _ => 0,
    }
}

/// Les rangees du menu d'un bouton, dans l'ordre (le meme pour chaque
/// sorte de bouton).
pub const MENU_ROWS: [&str; 8] = [
    "Roll this",
    "Lock",
    "Roll range…",
    "Roll amount",
    "Modulate",
    "Link to pad X",
    "Link to pad Y",
    "Reset",
];

fn knob_menu(b: &mut B, v: &View, d: &Data, m: &KnobMenu, w: f32, h: f32) {
    let tk = b.tk;
    let c = tk.c;
    let (name, group, value) = knob_names(b, d, m);
    let kn = &m.knob;
    let span = m.span();
    let inc = kn.included(m.default_in);
    let (area, sub) = rollall::place(&m.key).unwrap_or((Area::Fx, None));
    let in_scope = d.roll.scope_on(area, sub);
    let pad = tk.s(4.0);
    let rh = tk.s(26.0);
    // La FM d'une couche : d'ou elle vient, comment elle agit.
    let fm = match m.ctl {
        Ctl::Js(SRC, i) => cp_source::x_of(i)
            .filter(|(_, k)| *k == cp_source::x::FM)
            .map(|(l, _)| l)
            .zip(d.source)
            .filter(|(l, j)| j.has(cp_source::fm_type(*l))),
        _ => None,
    };
    let mw = tk.s(if fm.is_some() { 264.0 } else { 224.0 });
    let sep = tk.s(7.0);
    let edit_h = if m.range_open { tk.s(39.0) } else { 0.0 };
    let fm_h = if fm.is_some() { 2.0 * rh + sep } else { 0.0 };
    let mh = 2.0 * pad + rh + tk.s(3.0) + fm_h + 4.0 * rh + edit_h + sep + 3.0 * rh + sep + rh;
    // Dessous le bouton, sinon dessus ; toujours dans la fenetre.
    let x = m.at.x.clamp(tk.s(4.0), (w - mw - tk.s(4.0)).max(tk.s(4.0)));
    let mut y = m.at.bottom() + tk.s(4.0);
    if y + mh > h - tk.s(4.0) {
        y = (m.at.y - mh - tk.s(4.0)).max(tk.s(4.0));
    }
    let card = R::new(x, y, mw, mh);
    b.push(
        R::new(
            card.x - tk.s(12.0),
            card.y - tk.s(12.0),
            card.w + tk.s(24.0),
            card.h + tk.s(24.0),
        ),
        Ctl::None,
        Look::PopShadow { card },
        "",
    );
    roll_item(
        b,
        card,
        Ctl::RollCard(true),
        RLook::Card {
            head: 0.0,
            foot: 0.0,
            caret: None,
        },
        "",
    );
    let (ix, iw) = (card.x + pad, card.w - 2.0 * pad);
    let mut y = card.y + pad;
    // L'en-tete : le nom, son groupe, sa valeur.
    let nw = (tk.text_w(F::LabelBold, &name) + 2.0).ceil();
    b.text(
        R::new(ix + tk.s(8.0), y, nw, rh),
        &name,
        F::LabelBold,
        c.bright,
        Align::Left,
    );
    let vw = (tk.text_w(F::Label, &value) + 2.0).ceil();
    b.text(
        R::new(ix + iw - tk.s(6.0) - vw, y, vw, rh),
        &value,
        F::Label,
        c.value,
        Align::Right,
    );
    let gx = ix + tk.s(8.0) + nw + tk.s(6.0);
    b.text(
        R::new(gx, y, (ix + iw - tk.s(12.0) - vw - gx).max(0.0), rh),
        &group,
        F::Label,
        c.dim,
        Align::Left,
    );
    y += rh;
    b.push(R::new(ix, y, iw, 1.0), Ctl::None, Look::Sep, "");
    y += tk.s(3.0);
    if let Some((l, j)) = fm {
        fm_rows(b, j, l, R::new(ix, y, iw, rh));
        y += fm_h;
    }
    let rowr = |y: f32| R::new(ix, y, iw, rh);
    let menu_row = |b: &mut B, y: f32, id: u8, l: RLook, tip: &str| {
        roll_item(b, rowr(y), Ctl::RollMenu(id), l, tip);
    };
    let dice_c = if inc && !kn.lock {
        if in_scope { c.accent } else { c.tick }
    } else {
        c.dim_line
    };
    menu_row(
        b,
        y,
        row::ROLL,
        RLook::Row {
            left: Left::Check(inc),
            label: MENU_ROWS[0].into(),
            hint: String::new(),
            right: Right::Dice(dice_c),
            lit: false,
            enabled: !kn.lock,
        },
        if in_scope {
            "Part of the rolls"
        } else {
            "Part of the rolls (its area is out of scope: see the ROLL settings)"
        },
    );
    y += rh;
    menu_row(
        b,
        y,
        row::LOCK,
        RLook::Row {
            left: Left::Lock(if kn.lock { c.bright } else { c.dim }),
            label: MENU_ROWS[1].into(),
            hint: if kn.lock {
                "never rolled".into()
            } else {
                String::new()
            },
            right: Right::None,
            lit: kn.lock,
            enabled: true,
        },
        "Never rolled, whatever the scope",
    );
    y += rh;
    menu_row(
        b,
        y,
        row::RANGE,
        RLook::Row {
            left: Left::Arc,
            label: MENU_ROWS[2].into(),
            hint: format!("{:.0}–{:.0} %", span.0 * 100.0, span.1 * 100.0),
            right: Right::None,
            lit: m.range_open,
            enabled: true,
        },
        "The rolls stay between these two bounds",
    );
    y += rh;
    if m.range_open {
        let ex = ix + tk.s(30.0);
        let ew = iw - tk.s(30.0) - tk.s(8.0);
        let knob_v = b
            .items
            .iter()
            .rev()
            .find(|i| i.ctl == m.ctl)
            .and_then(|i| match i.look {
                Look::Knob { v, .. } => Some(v),
                _ => None,
            });
        roll_item(
            b,
            R::new(ex, y, ew, tk.s(20.0)),
            Ctl::RollMenu(row::RANGE_EDIT),
            RLook::Slider {
                kind: SliderKind::Range,
                lo: span.0,
                hi: span.1,
                mark: knob_v,
            },
            "Drag a bound",
        );
        let ly = y + tk.s(22.0);
        b.text(
            R::new(ex, ly, ew / 2.0, tk.s(13.0)),
            &format!("{:.0} %", span.0 * 100.0),
            F::Small,
            c.text,
            Align::Left,
        );
        b.text(
            R::new(ex + ew / 2.0, ly, ew / 2.0, tk.s(13.0)),
            &format!("{:.0} %", span.1 * 100.0),
            F::Small,
            c.text,
            Align::Right,
        );
        y += edit_h;
    }
    // Le montant : un curseur dans la rangee.
    roll_item(
        b,
        rowr(y),
        Ctl::None,
        RLook::Row {
            left: Left::Glyph(Icon::Bars, c.dim),
            label: MENU_ROWS[3].into(),
            hint: format!("{:.0} %", kn.amount * 100.0),
            right: Right::None,
            lit: false,
            enabled: true,
        },
        "",
    );
    let sx = ix
        + tk.s(8.0)
        + tk.s(14.0)
        + tk.s(8.0)
        + (tk.text_w(F::Body, MENU_ROWS[3]) + 2.0).ceil()
        + tk.s(8.0);
    let sw = (ix + iw - tk.s(8.0) - tk.s(32.0) - sx).max(tk.s(20.0));
    roll_item(
        b,
        R::new(sx, y + (rh - tk.s(16.0)) / 2.0, sw, tk.s(16.0)),
        Ctl::RollMenu(row::AMOUNT),
        RLook::Slider {
            kind: SliderKind::Amount,
            lo: 0.0,
            hi: kn.amount,
            mark: None,
        },
        "How far this knob moves, relative to the intensity: drag",
    );
    y += rh;
    b.push(
        R::new(ix + tk.s(4.0), y + tk.s(3.0), iw - tk.s(8.0), 1.0),
        Ctl::None,
        Look::Sep,
        "",
    );
    y += sep;
    let can_mod = m.mod_key.is_some();
    let can_pad = v.pad_linkable(&m.ctl);
    menu_row(
        b,
        y,
        row::MODULATE,
        RLook::Row {
            left: Left::Glyph(Icon::ShapeSine, c.dim),
            label: MENU_ROWS[4].into(),
            hint: String::new(),
            right: Right::Chevron,
            lit: false,
            enabled: can_mod,
        },
        "Link it to a modulation",
    );
    y += rh;
    for (id, label, slot) in [
        (row::PAD_X, MENU_ROWS[5], -1),
        (row::PAD_Y, MENU_ROWS[6], -2),
    ] {
        menu_row(
            b,
            y,
            id,
            RLook::Row {
                left: Left::Dot(crate::build::src_color(b.th, slot)),
                label: label.into(),
                hint: String::new(),
                right: Right::None,
                lit: false,
                enabled: can_pad,
            },
            if slot == -1 {
                "The pad drives this knob on its X axis"
            } else {
                "The pad drives this knob on its Y axis"
            },
        );
        y += rh;
    }
    b.push(
        R::new(ix + tk.s(4.0), y + tk.s(3.0), iw - tk.s(8.0), 1.0),
        Ctl::None,
        Look::Sep,
        "",
    );
    y += sep;
    menu_row(
        b,
        y,
        row::RESET,
        RLook::Row {
            left: Left::Glyph(Icon::RotateCcw, c.dim),
            label: MENU_ROWS[7].into(),
            hint: "Double-click".into(),
            right: Right::None,
            lit: false,
            enabled: true,
        },
        "Its default value",
    );
}

/// Les deux rangees de la FM d'une couche, en tete de son menu : sa source
/// et sa sorte. Un clic s'entend tout de suite, le menu reste ouvert.
fn fm_rows(b: &mut B, j: &Js, l: usize, r: R) {
    use cp_source::{FmFrom, FmType, fm_from, fm_type};
    let tk = b.tk;
    let me = ["A", "B", "C"][l.min(2)];
    let from = [
        format!("Oscillator A{}", if l == 0 { ", itself" } else { "" }),
        format!("Oscillator B{}", if l == 1 { ", itself" } else { "" }),
        format!("Oscillator C{}", if l == 2 { ", itself" } else { "" }),
        "White noise".to_string(),
    ];
    let from: Vec<&str> = from.iter().map(|s| s.as_str()).collect();
    let bend = "\nIts pitch stays put";
    let how = [
        format!("Moves the phase of {me}, as a DX7 does{bend}"),
        format!("Moves the frequency of {me}, through zero{bend}"),
        format!(
            "Moves the frequency of {me} in octaves, as a modular does\nIts pitch rises with the amount"
        ),
        format!("{me} times its source"),
        format!("The source opens and closes {me}"),
    ];
    let how: Vec<&str> = how.iter().map(|s| s.as_str()).collect();
    let cur_from = FmFrom::ALL
        .iter()
        .position(|f| *f == FmFrom::of(j.n(fm_from(l))))
        .unwrap_or(0);
    let cur_type = FmType::ALL
        .iter()
        .position(|t| *t == FmType::of(j.n(fm_type(l))))
        .unwrap_or(0);
    let lw = tk.s(38.0);
    let rows = [
        (
            "From",
            fm_from(l),
            &cp_source::FM_FROM_NAMES[..],
            cur_from,
            &from,
        ),
        (
            "Type",
            fm_type(l),
            &cp_source::FM_TYPE_NAMES[..],
            cur_type,
            &how,
        ),
    ];
    let mut y = r.y;
    for (name, i, names, cur, tips) in rows {
        let x = r.x + tk.s(8.0);
        b.text(R::new(x, y, lw, r.h), name, F::Label, tk.c.dim, Align::Left);
        let parts: Vec<(Option<Icon>, &str)> = names.iter().map(|n| (None, *n)).collect();
        b.seg_ic(
            R::new(
                x + lw,
                y + tk.s(2.0),
                r.w - lw - tk.s(12.0),
                r.h - tk.s(4.0),
            ),
            &parts,
            cur,
            |k| Ctl::JsSet(SRC, i, k as i32),
            tips,
        );
        y += r.h;
    }
    b.push(
        R::new(r.x + tk.s(4.0), y + tk.s(3.0), r.w - tk.s(8.0), 1.0),
        Ctl::None,
        Look::Sep,
        "",
    );
}

/// Le popover des reglages, a droite du reglage de ROLL (son bec vers lui).
fn settings(b: &mut B, d: &Data, w: f32, h: f32) {
    use rollall::SUBS;
    let tk = b.tk;
    let c = tk.c;
    let s = d.roll;
    let pw = tk.s(404.0);
    let (head, foot) = (tk.s(30.0), tk.s(30.0));
    let (px, py) = (tk.s(10.0), tk.s(8.0));
    let gap = tk.s(12.0);
    let ar = tk.s(26.0);
    let ph = head
        + py
        + tk.s(18.0)
        + tk.s(2.0)
        + 7.0 * ar
        + gap
        + tk.s(16.0 + 3.0 + 22.0 + 3.0 + 13.0)
        + gap
        + tk.s(16.0 + 3.0 + 22.0)
        + gap
        + tk.s(16.0 + 3.0 + 24.0)
        + gap
        + tk.s(16.0 + 3.0 + 26.0)
        + gap
        + tk.s(24.0)
        + tk.s(10.0)
        + foot;
    // Le reglage de ROLL (ou le resume) : le popover a sa droite.
    let anchor = b
        .items
        .iter()
        .rev()
        .find(|i| i.ctl == Ctl::RollGear || i.ctl == Ctl::Roll)
        .map(|i| i.r);
    let (x, y, caret) = match anchor {
        Some(a) => {
            let x = (a.right() + tk.s(14.0)).min((w - pw - tk.s(6.0)).max(tk.s(6.0)));
            let y = (a.cy() - tk.s(360.0)).clamp(tk.s(6.0), (h - ph - tk.s(6.0)).max(tk.s(6.0)));
            let cy = a.cy() - y;
            let caret = (x > a.right() && cy > tk.s(12.0) && cy < ph - tk.s(12.0)).then_some(cy);
            (x, y, caret)
        }
        None => (((w - pw) / 2.0).max(0.0), ((h - ph) / 2.0).max(0.0), None),
    };
    let card = R::new(x.round(), y.round(), pw, ph.round());
    b.push(
        R::new(
            card.x - tk.s(12.0),
            card.y - tk.s(12.0),
            card.w + tk.s(24.0),
            card.h + tk.s(24.0),
        ),
        Ctl::None,
        Look::PopShadow { card },
        "",
    );
    roll_item(
        b,
        card,
        Ctl::RollCard(false),
        RLook::Card { head, foot, caret },
        "",
    );
    // La bande de titre : le de, ROLL, settings, fermer.
    let mut hx = card.x + tk.s(10.0);
    b.glyph(R::new(hx, card.y, tk.s(12.0), head), Icon::Dices, c.accent);
    hx += tk.s(12.0) + tk.s(6.0);
    let rw = (tk.text_w(F::LabelBold, "ROLL") + 2.0).ceil();
    b.text(
        R::new(hx, card.y, rw, head),
        "ROLL",
        F::LabelBold,
        c.bright,
        Align::Left,
    );
    hx += rw + tk.s(6.0);
    b.text(
        R::new(hx, card.y, tk.s(80.0), head),
        "settings",
        F::Label,
        c.dim,
        Align::Left,
    );
    let cb = tk.s(22.0);
    b.button_ex(
        R::new(
            card.right() - tk.s(4.0) - cb,
            card.y + (head - cb) / 2.0,
            cb,
            cb,
        ),
        Ctl::RollPop(pop::CLOSE),
        "",
        Some(Icon::X),
        false,
        true,
        Tone::Quiet,
        "Close",
    );
    let (ix, iw) = (card.x + px, card.w - 2.0 * px);
    let mut y = card.y + head + py;
    let count = rollall::count(&world_of(d), d.t, s);
    // SCOPE : All, None ; une rangee par zone.
    let sh = tk.s(18.0);
    b.text(
        R::new(ix, y, iw / 2.0, sh),
        "SCOPE",
        F::CapsSm,
        c.dim,
        Align::Left,
    );
    let tbw = tk.s(32.0);
    roll_item(
        b,
        R::new(ix + iw - tbw, y, tbw, sh),
        Ctl::RollPop(pop::NONE),
        RLook::TextBtn("None".into()),
        "Clear the scope",
    );
    roll_item(
        b,
        R::new(ix + iw - 2.0 * tbw, y, tbw, sh),
        Ctl::RollPop(pop::ALL),
        RLook::TextBtn("All".into()),
        "Everything in scope",
    );
    y += sh + tk.s(2.0);
    for (i, a) in AREAS.iter().enumerate() {
        let on = s.area_on(*a);
        let n = count.per_area[a.index()];
        roll_item(
            b,
            R::new(ix, y + (ar - tk.s(24.0)) / 2.0, tk.s(104.0), tk.s(24.0)),
            Ctl::RollPop(pop::AREA + i as u16),
            RLook::Row {
                left: Left::Check(on),
                label: a.label().into(),
                hint: String::new(),
                right: Right::None,
                lit: false,
                enabled: true,
            },
            a.tip(),
        );
        let mut sx = ix + tk.s(104.0) + tk.s(6.0);
        for sb in a.subs() {
            let cw = b.chip_w_pad(sb.label(), F::SmallBold, 7.0);
            let si = SUBS.iter().position(|x| x == sb).unwrap_or(0);
            b.chip_k(
                R::new(sx, y + (ar - tk.s(20.0)) / 2.0, cw, tk.s(20.0)),
                Ctl::RollPop(pop::SUB + si as u16),
                sb.label(),
                s.sub_on(*sb),
                on,
                Chip::Axis,
                sb.tip(),
            );
            sx += cw + tk.s(3.0);
        }
        b.text(
            R::new(ix + iw - tk.s(36.0), y, tk.s(36.0), ar),
            &if on && n > 0 {
                n.to_string()
            } else {
                "–".to_string()
            },
            F::Small,
            c.dim,
            Align::Right,
        );
        y += ar;
    }
    y += gap;
    // INTENSITY.
    let lh = tk.s(16.0);
    let head_row = |b: &mut B, y: f32, l: &str, right: &str, bright: bool| {
        b.text(
            R::new(ix, y, iw / 2.0, lh),
            l,
            F::CapsSm,
            c.dim,
            Align::Left,
        );
        if !right.is_empty() {
            b.text(
                R::new(ix + iw / 2.0, y, iw / 2.0, lh),
                right,
                if bright { F::Label } else { F::Small },
                if bright { c.bright } else { c.dim },
                Align::Right,
            );
        }
    };
    let it = s.intensity;
    head_row(
        b,
        y,
        "INTENSITY",
        &if it >= 0.995 {
            "Full random".to_string()
        } else {
            format!("{:.0} %", it * 100.0)
        },
        true,
    );
    y += lh + tk.s(3.0);
    roll_item(
        b,
        R::new(ix, y, iw, tk.s(22.0)),
        Ctl::RollPop(pop::INTENSITY),
        RLook::Slider {
            kind: SliderKind::Intensity,
            lo: 0.0,
            hi: it,
            mark: None,
        },
        "How far a roll moves from the current value: drag",
    );
    y += tk.s(22.0) + tk.s(3.0);
    b.text(
        R::new(ix, y, iw / 2.0, tk.s(13.0)),
        "Nudge",
        F::Small,
        c.dim,
        Align::Left,
    );
    b.text(
        R::new(ix + iw / 2.0, y, iw / 2.0, tk.s(13.0)),
        "Full random",
        F::Small,
        c.dim,
        Align::Right,
    );
    y += tk.s(13.0) + gap;
    // PER ROLL.
    head_row(b, y, "PER ROLL", &format!("of {}", count.total), false);
    y += lh + tk.s(3.0);
    let labels: Vec<String> = COUNTS
        .iter()
        .map(|n| {
            if *n == 0 {
                "ALL".to_string()
            } else {
                n.to_string()
            }
        })
        .collect();
    let parts: Vec<(Option<Icon>, &str)> = labels.iter().map(|l| (None, l.as_str())).collect();
    let cur = COUNTS.iter().position(|n| *n == s.count).unwrap_or(4);
    let tips: Vec<String> = COUNTS
        .iter()
        .map(|n| {
            if *n == 0 {
                "Every knob in scope".to_string()
            } else {
                format!("{n} knobs per roll")
            }
        })
        .collect();
    let tips: Vec<&str> = tips.iter().map(|t| t.as_str()).collect();
    b.seg_ic(
        R::new(ix, y, iw, tk.s(22.0)),
        &parts,
        cur,
        |i| Ctl::RollPop(pop::COUNT + i as u16),
        &tips,
    );
    y += tk.s(22.0) + gap;
    // MODE.
    head_row(b, y, "MODE", "", false);
    y += lh + tk.s(3.0);
    let icons = [Icon::Activity, Icon::Shuffle, Icon::Music];
    let parts: Vec<(Option<Icon>, &str)> = MODES
        .iter()
        .zip(icons)
        .map(|(m, i)| (Some(i), m.label()))
        .collect();
    let tips: Vec<&str> = MODES.iter().map(|m| m.tip()).collect();
    let cur = MODES.iter().position(|m| *m == s.mode).unwrap_or(0);
    b.seg_ic(
        R::new(ix, y, iw, tk.s(24.0)),
        &parts,
        cur,
        |i| Ctl::RollPop(pop::MODE + i as u16),
        &tips,
    );
    y += tk.s(24.0) + gap;
    // PROTECT MY SOUND : les reglages tout faits.
    let cur = rollall::preset_of(s);
    head_row(
        b,
        y,
        "PROTECT MY SOUND",
        if cur.is_none() { "Custom" } else { "" },
        false,
    );
    y += lh + tk.s(3.0);
    let pg = tk.s(4.0);
    let bw = ((iw - 2.0 * pg) / 3.0).floor();
    for (i, (p, ic)) in PRESETS
        .iter()
        .zip([Icon::ShapeSine, Icon::Zap, Icon::Dices])
        .enumerate()
    {
        b.button(
            R::new(ix + (bw + pg) * i as f32, y, bw, tk.s(26.0)),
            Ctl::RollPop(pop::PRESET + i as u16),
            p.label(),
            Some(ic),
            cur == Some(*p),
            p.tip(),
        );
    }
    y += tk.s(26.0) + gap;
    roll_item(
        b,
        R::new(ix, y, iw, tk.s(24.0)),
        Ctl::RollPop(pop::LOCK_TOUCHED),
        RLook::Switch {
            on: s.lock_touched,
            label: "Lock what I touched".into(),
        },
        "A knob turned by hand locks itself: ROLL leaves it alone",
    );
    roll_item(
        b,
        R::new(card.x, card.bottom() - foot - 1.0, card.w, foot),
        Ctl::None,
        RLook::Foot,
        "",
    );
}
