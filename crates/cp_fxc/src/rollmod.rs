//! ROLL et la modulation : les axes XY, MO, R et N sur chaque bouton que
//! ROLL tire (la demande du 21 decembre : « le pad XY, les formes et les
//! reglages »), pas seulement sur les parametres suivis des effets.
//!
//! LES CIBLES ([`targets`]) : un bouton de la portee (sa zone et sa partie
//! allumees ; son menu : « Roll this », pas verrouille, un montant) qui a un
//! parametre qu'un lien mene (`Cand::mkey`, la cle de « Modulate ») : un
//! reglage de CP Source (`cp_source::is_modulable` ; PITCH se mene par son
//! PITCH MOD), un bouton du sequenceur, un reglage d'une forme de la piste,
//! une macro. Jamais un bouton du pad (le pad ne se mene pas lui-meme), ni
//! une vitesse calee (elle parcourt les divisions). Les parametres d'effets
//! gardent leur pool d'avant (les suivis du pool ROLL, verrous compris :
//! `rollall::axis_pool`) et la loi d'avant : rien ne change pour qui ne
//! touche qu'aux pastilles.
//!
//! LES AXES :
//! - XY : sur les effets, de nouveaux axes aux parametres suivis (`roll::xy`,
//!   d'avant). Sur les autres boutons, XY tire aussi QUI suit le pad (P et
//!   XY a la fois : autant de boutons que « Parameters tracked », bornes par
//!   le nombre de ROLL), leurs axes et leur portee ; les autres le quittent.
//!   Un bouton mene par une source n'est pas pris ([`xy`]).
//! - MO : des liens tires depuis les modulateurs de la piste ([`ModSrc`]) :
//!   ses formes allumees (les siennes et les copies des globaux), ses
//!   sources de note si la Source est dans la portee, SEQ A / B si le
//!   sequenceur y est. Chaque cible reprise perd ses liens ; « Modulated »
//!   d'entre elles en recoivent un (parfois deux, parfois un lien sur ce
//!   lien), profondeur et polarite tirees dans la portee du bouton et son
//!   montant. Variation n'en reprend qu'une part (l'intensite
//!   fois le montant), Fresh toutes. Les limites tiennent : quatre sources
//!   par reglage, les 16 bus et les 8 voies de profondeur du Mod Mix, les 32
//!   routes internes de CP Source ([`Budget`]). Une piste sans forme en
//!   recoit une ([`wants_shape`]) si les formes sont dans la portee ([`mods`]).
//! - R : les profondeurs. La portee (le pad ou le premier lien) suit la loi
//!   d'avant (« Range span »), fois la largeur de la portee du bouton et son
//!   montant ; les autres liens et les liens sur liens, la meme loi (leur
//!   signe reste). La polarite des liens (UNI / BI) : Fresh la tire,
//!   Variation la garde ([`ranges`]).
//! - N : l'inversion, aussi sur les autres boutons suivis ([`invert`]).
//! - MUSICAL ([`crate::rollkind`]) : aucun axe ne mene une hauteur (PITCH
//!   par son PITCH MOD, une note, la transposition) : entre deux notes
//!   justes, une forme est fausse. Choisie a la main (« Roll this »), elle se
//!   mene, sa profondeur tombe alors sur un intervalle de la gamme, au plus
//!   une octave ([`depth`]), en UNI ; MO prefere les sources calees sur le
//!   tempo (et les notes, sur la Source), un seul lien par bouton.
//!
//! LE GESTE A LA MAIN ([`mod_changed`]) : avec « Lock what I touched », un
//! bouton dont on change les liens a la main se verrouille, comme un bouton
//! tourne : ni MO ni XY ne le reprennent.

use std::collections::{BTreeMap, BTreeSet};

use crate::model::{MAX_SOURCES, PState, Src, Track, split_pkey};
use crate::roll::{Rng, Settings};
use crate::rollall::{Area, Cand, Ctx, Knob, Law, Mode, World, eligible, key};
use crate::rollkind::RollKind;
use crate::slots::{Pol, mix, shapes, source_center};

// ---------------------------------------------------------------------------
// Les modulateurs
// ---------------------------------------------------------------------------

/// La famille d'un modulateur.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SrcKind {
    /// Une forme de la piste (301..316), la sienne ou la copie d'un global.
    Shape,
    /// NOTE, VEL, RAND, OCT (231..234).
    Note,
    /// SEQ A / B (221, 222).
    Seq,
}

/// Un modulateur que MO peut poser.
#[derive(Clone, Debug, PartialEq)]
pub struct ModSrc {
    pub slot: i32,
    pub kind: SrcKind,
    /// Son neutre (sa polarite propre).
    pub center: f64,
    /// Calee sur le tempo (une forme SYNC, les voies du sequenceur).
    pub synced: bool,
}

impl ModSrc {
    /// La forme `s` du slot `code` (301..316).
    pub fn shape(code: i32, s: &cp_shape::Shape) -> ModSrc {
        ModSrc {
            slot: code,
            kind: SrcKind::Shape,
            center: source_center(code, !s.bipolar),
            synced: s.sync.is_some(),
        }
    }

    /// Une source de note (231..234).
    pub fn note(slot: i32) -> ModSrc {
        ModSrc {
            slot,
            kind: SrcKind::Note,
            center: source_center(slot, false),
            synced: false,
        }
    }

    /// Une voie du sequenceur (221, 222).
    pub fn seq(slot: i32) -> ModSrc {
        ModSrc {
            slot,
            kind: SrcKind::Seq,
            center: source_center(slot, false),
            synced: true,
        }
    }
}

/// Les modulateurs que MO peut poser : les formes, toujours ; les sources de
/// note si la Source est dans la portee ; SEQ A / B si le sequenceur y est.
pub fn mo_sources<'a>(w: &'a World, s: &Settings) -> Vec<&'a ModSrc> {
    w.sources
        .iter()
        .filter(|m| match m.kind {
            SrcKind::Shape => true,
            SrcKind::Note => s.area_on(Area::Src),
            SrcKind::Seq => s.area_on(Area::Seq),
        })
        .collect()
}

/// MO pose une forme neuve (un preset tire, `roll::roll_slot`) avant de
/// lier : la piste n'a aucune forme et les formes sont dans la portee (une
/// piste ou on ne les tire pas ne recoit pas de nouvel appareil).
pub fn wants_shape(w: &World, s: &Settings) -> bool {
    s.mod_prob > 0.0
        && s.area_on(Area::Shp)
        && w.shapes.is_empty()
        && !w.sources.iter().any(|m| m.kind == SrcKind::Shape)
}

/// Le neutre d'une source (celui de la piste, sinon celui de sa bande).
fn natural(w: &World, slot: i32) -> f64 {
    w.sources
        .iter()
        .find(|m| m.slot == slot)
        .map_or_else(|| source_center(slot, false), |m| m.center)
}

/// La polarite d'un lien : aucune si c'est celle de sa source (le lien la
/// suit, comme `Src::toggle_pol`).
fn pol_of(p: Pol, natural: f64) -> Option<Pol> {
    ((p.center() - natural).abs() > 1e-9).then_some(p)
}

// ---------------------------------------------------------------------------
// Les cibles
// ---------------------------------------------------------------------------

/// La source qu'un bouton ne peut pas recevoir : la sienne (une forme ne
/// mene pas ses reglages, une macro ni la voie MOD A / B leurs boutons).
pub fn own_source(k: &str) -> Option<i32> {
    use key::Key;
    match key::parse(k)? {
        Key::Shape(n, _) => Some(shapes::code(n)),
        Key::Mac(n) => Some(210 + n as i32),
        Key::Seq(p) if p >= 20 => match (p - 20) / 22 {
            7 => Some(221),
            8 => Some(222),
            _ => None,
        },
        _ => None,
    }
}

/// Les demi-tons par unite du parametre qu'un lien mene, si le bouton est
/// une hauteur : PITCH (par son PITCH MOD, `cp_source::pitch_mod_st`), une
/// note, la transposition (`Law::Semis`).
pub fn semis(c: &Cand) -> Option<f64> {
    use cp_source::{g, gen_of, pitch_mod_st};
    if let Some(key::Key::Src(p)) = key::parse(&c.key) {
        if gen_of(p).is_some_and(|(_, gi)| gi == g::PITCH) {
            return Some(pitch_mod_st(1.0) - pitch_mod_st(0.0));
        }
    }
    match c.law {
        Law::Semis { n, .. } => Some(n.max(2) as f64 - 1.0),
        _ => None,
    }
}

fn musical(s: &Settings) -> bool {
    s.kind == RollKind::Musical
}

/// Un bouton que les axes de modulation prennent.
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    /// Sa cle ROLL (son menu, son verrou).
    pub key: String,
    /// Le parametre qu'un lien mene (cle du modele).
    pub mkey: String,
    pub area: Area,
    pub knob: Knob,
    pub semis: Option<f64>,
    pub own: Option<i32>,
    /// Sans effet (`Cand::mute`) : ses liens partent, aucun n'arrive.
    pub mute: bool,
}

/// Les boutons du systeme que les axes de modulation prennent : dans la
/// portee, tires par leur menu (ni verrouilles, ni sortis), un montant, une
/// destination. Musical laisse les hauteurs, sauf choisies a la main. Les
/// parametres d'effets n'y sont pas (leur pool d'avant).
pub fn targets(w: &World, t: &Track, s: &Settings) -> Vec<Target> {
    w.knobs
        .iter()
        .filter(|c| c.area != Area::Fx && eligible(c, t, s))
        .filter_map(|c| {
            let mkey = c.mkey.clone()?;
            let knob = t.knob(&c.key);
            let semis = semis(c);
            if musical(s) && semis.is_some() && knob.include != Some(true) {
                return None;
            }
            (knob.amount > 1e-9).then(|| Target {
                key: c.key.clone(),
                mkey,
                area: c.area,
                knob,
                semis,
                own: own_source(&c.key),
                mute: c.mute,
            })
        })
        .collect()
}

/// Les parametres d'effets suivis du pool (`rollall::axis_pool`) : la cible
/// d'avant ; un montant nul les laisse.
fn fx_targets(pool: &[String], t: &Track) -> Vec<Target> {
    pool.iter()
        .filter(|k| t.params.get(*k).is_some_and(|p| p.sel))
        .filter_map(|k| {
            let knob = t.knob(k);
            (knob.amount > 1e-9).then(|| Target {
                key: k.clone(),
                mkey: k.clone(),
                area: Area::Fx,
                knob,
                semis: None,
                own: None,
                mute: false,
            })
        })
        .collect()
}

/// Le GUID de CP Source (celui des cles de ses reglages) : ses routes
/// internes se comptent.
fn source_guid(w: &World) -> Option<String> {
    w.knobs
        .iter()
        .filter(|c| c.area == Area::Src)
        .find_map(|c| split_pkey(c.mkey.as_deref()?).map(|(g, _)| g.to_string()))
}

// ---------------------------------------------------------------------------
// Les profondeurs
// ---------------------------------------------------------------------------

/// La grandeur d'une profondeur tiree, en unites du geste (comme
/// `PState::range`) : la loi d'avant de R (dans « Range span » des
/// reglages), fois la largeur de la portee du bouton et son montant. Musical
/// cale une hauteur (`semis` : les demi-tons par unite du parametre mene)
/// sur un intervalle de la gamme ([`snap_depth`]) ; `g` : la course du geste
/// (`Pad::gesture_range`), ce qui joue est la profondeur fois `g`.
pub fn depth(k: &Knob, s: &Settings, semis: Option<f64>, g: f64, ctx: &Ctx, rng: &mut Rng) -> f64 {
    let (lo, hi) = (s.range_min.min(s.range_max), s.range_min.max(s.range_max));
    let u = lo + rng.f() * (hi - lo);
    let cap = (k.hi - k.lo).abs() * k.amount.clamp(0.0, 1.0);
    match semis {
        Some(st) if musical(s) && st > 0.0 => {
            let g = if g.abs() < 1e-9 { 1.0 } else { g.abs() };
            snap_depth(u, st, cap * g, ctx) / g
        }
        _ => u * cap,
    }
}

/// Une profondeur de hauteur calee (ce qui joue, en unites du parametre) :
/// `u` (0..1) parcourt les intervalles de la gamme jusqu'a l'octave, ou
/// jusqu'a la portee `cap` si elle est plus petite ; `st` : les demi-tons
/// par unite. Une portee plus etroite que le premier intervalle le garde
/// (au moins un degre : Musical ne joue jamais hors de la gamme).
pub fn snap_depth(u: f64, st: f64, cap: f64, ctx: &Ctx) -> f64 {
    let ivs: Vec<f64> = (1..=12)
        .filter(|&i| i == 12 || ctx.in_scale(i, false))
        .map(|i| i as f64 / st)
        .filter(|d| *d <= 1.0 + 1e-9)
        .collect();
    let Some(&first) = ivs.first() else {
        return (u * cap).clamp(0.0, 1.0);
    };
    let fit: Vec<f64> = ivs.iter().copied().filter(|d| *d <= cap + 1e-9).collect();
    let Some(&top) = fit.last() else {
        return first;
    };
    let want = u.clamp(0.0, 1.0) * top;
    fit.into_iter()
        .min_by(|a, b| (a - want).abs().total_cmp(&(b - want).abs()))
        .unwrap_or(first)
}

// ---------------------------------------------------------------------------
// Les limites
// ---------------------------------------------------------------------------

/// Ce qu'il reste sur la piste.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    /// Les bus de somme du Mod Mix : un reglage a deux sources ou plus, ou
    /// a un lien sur un lien, en prend un.
    pub buses: usize,
    /// Ses voies de profondeur : une par lien sur un lien.
    pub voices: usize,
    /// Les routes internes de CP Source : une forme vers un de ses
    /// reglages, ou vers la profondeur d'une telle route.
    pub routes: usize,
}

fn wants_bus(p: &PState) -> bool {
    p.srcs.len() >= 2 || p.srcs.iter().any(|s| !s.dmods.is_empty())
}

fn shape_links(s: &Src) -> usize {
    usize::from(shapes::slot(s.slot).is_some()) + s.dmods.iter().map(shape_links).sum::<usize>()
}

/// Ce qu'il reste sur la piste `t` (`source` : le GUID de CP Source). Le
/// compte est large : une route interne n'a pas toujours besoin d'un bus.
pub fn budget(t: &Track, source: Option<&str>) -> Budget {
    let tracked = || t.params.iter().filter(|(_, p)| p.sel);
    let buses = tracked().filter(|(_, p)| wants_bus(p)).count();
    let routes: usize = tracked()
        .filter(|(k, _)| source.is_some_and(|g| split_pkey(k).is_some_and(|(kg, _)| kg == g)))
        .map(|(_, p)| p.srcs.iter().map(shape_links).sum::<usize>())
        .sum();
    Budget {
        buses: mix::BUSES.saturating_sub(buses),
        voices: mix::VOICES.saturating_sub(t.depth_voices()),
        routes: cp_source::modu::ROUTES.saturating_sub(routes),
    }
}

// ---------------------------------------------------------------------------
// XY
// ---------------------------------------------------------------------------

/// Les axes du pad d'un parametre (exclusifs : X ou Y ; sinon X, Y ou les
/// deux), la loi de `roll::xy`.
pub fn pick_axes(p: &mut PState, exclusive: bool, rng: &mut Rng) {
    if exclusive {
        let x = rng.chance(0.5);
        p.x = x;
        p.y = !x;
    } else {
        match rng.int(0, 2) {
            0 => (p.x, p.y) = (true, false),
            1 => (p.x, p.y) = (false, true),
            _ => (p.x, p.y) = (true, true),
        }
    }
}

/// XY sur les boutons du systeme : qui suit le pad (autant que « Parameters
/// tracked », bornes par le nombre de ROLL), ses axes, sa portee ; les
/// autres boutons de la portee le quittent. Un bouton mene par une source
/// n'est pas pris (XY d'avant non plus). `read` : la valeur d'un parametre
/// (la base d'un bouton qui commence a suivre le pad : le son ne saute pas).
/// Rend les boutons qui suivent le pad.
pub fn xy(
    t: &mut Track,
    w: &World,
    s: &Settings,
    ctx: &Ctx,
    rng: &mut Rng,
    read: &dyn Fn(&str) -> f64,
) -> Vec<String> {
    let mut tg: Vec<Target> = targets(w, t, s)
        .into_iter()
        .filter(|x| t.params.get(&x.mkey).is_none_or(|p| p.srcs.is_empty()))
        .collect();
    if tg.is_empty() {
        return Vec::new();
    }
    let live = tg.iter().filter(|x| !x.mute).count();
    let hi = s.random_max.min(live).max(1);
    let lo = s.random_min.min(hi).max(1);
    let mut n = rng.int(lo as i64, hi as i64) as usize;
    if s.count > 0 {
        n = n.min(s.count);
    }
    n = n.min(live);
    rng.shuffle(&mut tg);
    // Les boutons sans effet en dernier : jamais pris.
    tg.sort_by_key(|x| x.mute);
    let g = t.pad.gesture_range;
    let mut out = Vec::new();
    for (i, x) in tg.iter().enumerate() {
        if i < n {
            let base = read(&x.mkey);
            let r = depth(&x.knob, s, x.semis, g, ctx, rng);
            let ps = t.param_mut(&x.mkey);
            if !ps.sel {
                ps.base = base.clamp(0.0, 1.0);
            }
            ps.sel = true;
            pick_axes(ps, s.exclusive_xy, rng);
            ps.range = r.clamp(0.0, 1.0);
            out.push(x.key.clone());
        } else if let Some(ps) = t.params.get_mut(&x.mkey) {
            if ps.sel && ps.srcs.is_empty() {
                ps.sel = false;
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// N
// ---------------------------------------------------------------------------

/// N sur les boutons du systeme suivis (le pad ou des sources) : l'inversion
/// tiree a pile ou face.
pub fn invert(t: &mut Track, w: &World, s: &Settings, rng: &mut Rng) {
    for x in targets(w, t, s) {
        if t.params.get(&x.mkey).is_some_and(|p| p.sel) {
            t.param_mut(&x.mkey).inv = rng.chance(0.5);
        }
    }
}

// ---------------------------------------------------------------------------
// R
// ---------------------------------------------------------------------------

/// La profondeur des liens apres le premier, et des liens sur liens, tiree
/// (leur signe reste) ; leur polarite selon le mode.
#[allow(clippy::too_many_arguments)]
fn redepth(
    l: &mut Src,
    x: &Target,
    w: &World,
    s: &Settings,
    ctx: &Ctx,
    g: f64,
    rng: &mut Rng,
    first: bool,
) {
    if !first {
        let sign = if l.depth < 0.0 { -1.0 } else { 1.0 };
        l.depth = (sign * depth(&x.knob, s, x.semis, g, ctx, rng)).clamp(-1.0, 1.0);
    }
    if musical(s) && x.semis.is_some() {
        l.pol = pol_of(Pol::Uni, natural(w, l.slot));
    } else if s.mode == Mode::Fresh {
        let p = if rng.chance(0.5) { Pol::Uni } else { Pol::Bi };
        l.pol = pol_of(p, natural(w, l.slot));
    }
    for d in &mut l.dmods {
        let y = Target {
            semis: None,
            ..x.clone()
        };
        redepth(d, &y, w, s, ctx, g, rng, false);
    }
}

/// R : les profondeurs. Les parametres d'effets suivis du pool (`pool`) et
/// les boutons du systeme suivis de la portee : la portee (le pad ou le
/// premier lien) par la loi d'avant fois la portee du bouton et son montant
/// ([`depth`]) ; les autres liens et les liens sur liens par la meme loi ;
/// la polarite des liens selon le mode. Sans lien multiple et hors de Fresh,
/// un parametre d'effet recoit exactement ce que R d'avant lui donnait.
pub fn ranges(t: &mut Track, pool: &[String], w: &World, s: &Settings, ctx: &Ctx, rng: &mut Rng) {
    let mut tg = fx_targets(pool, t);
    tg.extend(
        targets(w, t, s)
            .into_iter()
            .filter(|x| t.params.get(&x.mkey).is_some_and(|p| p.sel)),
    );
    let g = t.pad.gesture_range;
    for x in &tg {
        let r = depth(&x.knob, s, x.semis, g, ctx, rng);
        let ps = t.param_mut(&x.mkey);
        ps.range = r.clamp(0.0, 1.0);
        for (i, l) in ps.srcs.iter_mut().enumerate() {
            redepth(l, x, w, s, ctx, g, rng, i == 0);
        }
    }
}

// ---------------------------------------------------------------------------
// La portee sure des profondeurs
// ---------------------------------------------------------------------------

/// Jusqu'ou les liens (ou le pad) menent ce parametre au-dessous et
/// au-dessus de sa base : (dessous, dessus), tous les deux positifs. Un lien
/// dont la profondeur est modulee compte jusqu'ou elle va : elle S'AJOUTE a la
/// sienne, un lien de 0,0003 en faisait un de 0,1 (un lissage de 0,1 ms monte
/// a 330 ms, mesure du 2026-12-24).
fn reach(p: &PState, t: &Track, w: &World) -> (f64, f64) {
    let g = t.pad.gesture_range;
    let (mut dn, mut up) = (0.0, 0.0);
    let mut add = |span: f64, c: f64| {
        for d in [-c * span, (1.0 - c) * span] {
            dn += (-d).max(0.0);
            up += d.max(0.0);
        }
    };
    if p.srcs.is_empty() {
        let a = match (p.x, p.y) {
            (true, true) => (t.pad.ax + t.pad.ay) / 2.0,
            (true, false) => t.pad.ax,
            (false, true) => t.pad.ay,
            _ => return (0.0, 0.0),
        };
        add(p.span(0, g), a);
    }
    let center = |slot: i32, pol: Option<Pol>| pol.map_or_else(|| natural(w, slot), Pol::center);
    for (i, s) in p.srcs.iter().enumerate().filter(|(_, s)| !s.off) {
        let (lo, hi, _) = crate::links::depth_reach(s, p.span_eff(i, g), g, &center, &|_| None);
        let c = center(s.slot, s.pol);
        let at = [-c * lo, -c * hi, (1.0 - c) * lo, (1.0 - c) * hi];
        dn -= at.iter().copied().fold(0.0, f64::min);
        up += at.iter().copied().fold(0.0, f64::max);
    }
    (dn, up)
}

/// Toutes les profondeurs d'un parametre fois `f`, celles qui modulent une
/// profondeur comprises : sa course entiere change en proportion.
pub(crate) fn scale(p: &mut PState, f: f64) {
    p.range = (p.range * f).min(1.0);
    p.srcs.iter_mut().for_each(|s| scale_src(s, f));
}

fn scale_src(s: &mut Src, f: f64) {
    s.depth = (s.depth * f).clamp(-1.0, 1.0);
    s.dmods.iter_mut().for_each(|d| scale_src(d, f));
}

/// La portee sure d'un bouton, en unites du parametre qu'un lien mene : un
/// bouton de forme est courbe, son curseur est droit. Autour d'une vitesse,
/// un lien la mene du quart au double au moins : jamais arretee, ni lancee
/// dans l'audio.
fn param_span(c: &Cand, base: f64, (lo, hi): (f64, f64)) -> (f64, f64) {
    let Some(key::Key::Shape(..)) = key::parse(&c.key) else {
        return (lo, hi);
    };
    let at = c.mkey.as_deref().and_then(split_pkey);
    let Some((p, f)) = at.and_then(|(_, p)| Some((p, shapes::field_of(p)?.1))) else {
        return (lo, hi);
    };
    let n = |v: f64| shapes::norm(p, shapes::from_knob(f, v));
    match f {
        cp_shape::jsfx::Field::Rate => (
            (base / 4.0).max(n(lo).min(base)),
            n(hi).max((2.0 * base).min(1.0)),
        ),
        _ => (n(lo), n(hi)),
    }
}

/// Les profondeurs qu'un tirage vient de changer (`before` : les parametres
/// d'avant) gardent leur bouton dans sa portee sure : un lien ne ferme pas
/// la coupure ni n'allonge l'attaque plus que le tirage n'en a le droit. Un
/// lien qui n'a de place que de l'autre cote se retourne. Un bout de la
/// course (0 ou 1) se borne tout seul ; une hauteur ne fait pas taire.
/// `woken` : les parametres que leur reglage laissait dormir et que le tirage
/// a reveilles, bornes meme si leurs liens n'ont pas change.
pub fn tame(t: &mut Track, before: &BTreeMap<String, PState>, w: &World, woken: &[&str]) {
    let mut keys = mod_changed(before, &t.params);
    for k in woken {
        if !keys.iter().any(|x| x == k) {
            keys.push(k.to_string());
        }
    }
    for k in keys {
        let Some(c) = w.knobs.iter().find(|c| c.mkey.as_deref() == Some(&k)) else {
            continue;
        };
        let Some((lo, hi)) = c.safe.filter(|_| !t.knob(&c.key).narrowed()) else {
            continue;
        };
        let Some(p) = t.params.get(&k).filter(|_| semis(c).is_none()) else {
            continue;
        };
        let mut p = p.clone();
        let (lo, hi) = param_span(c, p.base, (lo, hi));
        let room_dn = if lo <= 0.0 {
            1.0
        } else {
            (p.base - lo).max(0.0)
        };
        let room_up = if hi >= 1.0 {
            1.0
        } else {
            (hi - p.base).max(0.0)
        };
        let fit = |p: &PState| {
            let (dn, up) = reach(p, t, w);
            let f = |room: f64, x: f64| if x > room { room / x } else { 1.0 };
            f(room_dn, dn).min(f(room_up, up))
        };
        let mut f = fit(&p);
        if f < 0.25 && p.srcs.len() <= 1 {
            let mut q = p.clone();
            q.inv = !q.inv;
            if let Some(s) = q.srcs.first_mut() {
                scale_src(s, -1.0);
            }
            let g = fit(&q);
            if g > f {
                (p, f) = (q, g);
            }
        }
        if f < 1.0 {
            scale(&mut p, f);
        }
        t.params.insert(k, p);
    }
}

// ---------------------------------------------------------------------------
// MO
// ---------------------------------------------------------------------------

/// Ce que MO a fait.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mo {
    /// Les sources posees (le module les allume).
    pub slots: Vec<i32>,
    /// Les cibles reprises (leurs liens retires), celles qui en ont recu.
    pub rolled: Vec<String>,
    pub linked: Vec<String>,
    /// Des cibles reprises et aucun modulateur a poser.
    pub empty: bool,
}

/// Un modulateur pour la cible `x` : ni le sien, ni ceux de `not` ; une
/// forme seulement si `shapes_ok` (les routes internes de CP Source).
/// Musical prefere les sources calees sur le tempo (et les notes, sur la
/// Source, hors des hauteurs).
fn pick(
    srcs: &[&ModSrc],
    x: &Target,
    not: &[i32],
    shapes_ok: bool,
    s: &Settings,
    rng: &mut Rng,
) -> Option<i32> {
    let ok: Vec<&ModSrc> = srcs
        .iter()
        .copied()
        .filter(|m| Some(m.slot) != x.own && !not.contains(&m.slot))
        .filter(|m| shapes_ok || m.kind != SrcKind::Shape)
        .collect();
    let fav: Vec<&ModSrc> = if musical(s) {
        ok.iter()
            .copied()
            .filter(|m| {
                m.synced || (m.kind == SrcKind::Note && x.area == Area::Src && x.semis.is_none())
            })
            .collect()
    } else {
        Vec::new()
    };
    let pool = if fav.is_empty() { ok } else { fav };
    if pool.is_empty() {
        return None;
    }
    Some(pool[rng.int(0, pool.len() as i64 - 1) as usize].slot)
}

/// Un lien neuf de `slot` vers `x` : sa profondeur ([`depth`]) et son signe
/// tires ; sa polarite : tiree, sauf en Musical (UNI sur une hauteur, celle
/// de la source sinon).
#[allow(clippy::too_many_arguments)]
fn new_link(
    slot: i32,
    x: &Target,
    w: &World,
    s: &Settings,
    ctx: &Ctx,
    g: f64,
    rng: &mut Rng,
) -> Src {
    let m = depth(&x.knob, s, x.semis, g, ctx, rng);
    let sign = if rng.chance(0.5) { -1.0 } else { 1.0 };
    let mut l = Src::new(slot, sign * m);
    l.pol = match (musical(s), x.semis.is_some()) {
        (true, true) => pol_of(Pol::Uni, natural(w, slot)),
        (true, false) => None,
        _ => {
            let p = if rng.chance(0.5) { Pol::Uni } else { Pol::Bi };
            pol_of(p, natural(w, slot))
        }
    };
    l
}

/// MO : des liens tires sur les parametres d'effets suivis du pool (`pool`,
/// comme avant) et les boutons du systeme de la portee. Chaque cible reprise
/// (toutes en Fresh ; en Variation, chacune a la chance de l'intensite fois
/// son montant) perd ses liens, puis en recoit un avec la
/// chance « Modulated » ; un deuxieme (un bus) ou un lien sur ce lien (une
/// voie de profondeur) parfois, hors de Musical. Un bouton du systeme qui
/// recoit un lien quitte le pad (une source le mene) ; un parametre d'effet
/// garde ses axes (comme avant). `read` : la valeur d'un parametre (la base
/// d'un bouton qui n'etait pas suivi).
#[allow(clippy::too_many_arguments)]
pub fn mods(
    t: &mut Track,
    pool: &[String],
    w: &World,
    s: &Settings,
    ctx: &Ctx,
    rng: &mut Rng,
    read: &dyn Fn(&str) -> f64,
) -> Mo {
    let mut out = Mo::default();
    if s.mod_prob <= 0.0 {
        return out;
    }
    let srcs = mo_sources(w, s);
    let mut tg = fx_targets(pool, t);
    tg.extend(targets(w, t, s));
    rng.shuffle(&mut tg);
    if s.count > 0 {
        tg.truncate(s.count);
    }
    if s.mode != Mode::Fresh {
        tg.retain(|x| rng.chance((s.intensity * x.knob.amount).clamp(0.0, 1.0)));
    }
    // Chaque cible reprise perd ses liens (et leurs liens sur liens) ; un
    // bouton du systeme qui ne suit pas le pad n'est plus suivi.
    for x in &tg {
        if let Some(ps) = t.params.get_mut(&x.mkey) {
            ps.srcs.clear();
            if x.area != Area::Fx {
                ps.sel = ps.sel && (ps.x || ps.y);
            }
        }
        out.rolled.push(x.key.clone());
    }
    if srcs.is_empty() {
        out.empty = !tg.is_empty();
        return out;
    }
    let g = t.pad.gesture_range;
    let sg = source_guid(w);
    let mut b = budget(t, sg.as_deref());
    for x in tg.iter().filter(|x| !x.mute) {
        if !rng.chance(s.mod_prob) {
            continue;
        }
        let to_src = x.area == Area::Src;
        let shape = |slot: i32| shapes::slot(slot).is_some();
        let Some(first) = pick(&srcs, x, &[], !to_src || b.routes > 0, s, rng) else {
            continue;
        };
        let l0 = new_link(first, x, w, s, ctx, g, rng);
        let base = (x.area != Area::Fx).then(|| read(&x.mkey));
        let ps = t.param_mut(&x.mkey);
        if let Some(v) = base {
            if !ps.sel && ps.srcs.is_empty() {
                ps.base = v.clamp(0.0, 1.0);
            }
            ps.x = false;
            ps.y = false;
        }
        ps.sel = true;
        ps.range = l0.depth.abs().min(1.0);
        ps.inv = l0.depth < 0.0;
        ps.srcs = vec![l0];
        if to_src && shape(first) {
            b.routes = b.routes.saturating_sub(1);
        }
        out.slots.push(first);
        out.linked.push(x.key.clone());
        if musical(s) {
            continue;
        }
        // Un deuxieme lien : un bus de somme.
        let mut bus = false;
        if b.buses > 0 && rng.chance(0.25 * s.intensity) {
            if let Some(sl) = pick(&srcs, x, &[first], !to_src || b.routes > 0, s, rng) {
                let l1 = new_link(sl, x, w, s, ctx, g, rng);
                t.param_mut(&x.mkey).srcs.push(l1);
                b.buses -= 1;
                bus = true;
                if to_src && shape(sl) {
                    b.routes = b.routes.saturating_sub(1);
                }
                out.slots.push(sl);
            }
        }
        // Un lien sur le premier lien : une voie de profondeur (et un bus).
        if b.voices > 0 && (bus || b.buses > 0) && rng.chance(0.15 * s.intensity) {
            if let Some(sl) = pick(&srcs, x, &[first], !to_src || b.routes > 0, s, rng) {
                let y = Target {
                    semis: None,
                    ..x.clone()
                };
                let d = new_link(sl, &y, w, s, ctx, g, rng);
                if let Some(l) = t.param_mut(&x.mkey).srcs.first_mut() {
                    if l.dmods.len() < MAX_SOURCES {
                        l.dmods.push(d);
                        b.voices -= 1;
                        if !bus {
                            b.buses -= 1;
                        }
                        if to_src && shape(sl) {
                            b.routes = b.routes.saturating_sub(1);
                        }
                        out.slots.push(sl);
                    }
                }
            }
        }
    }
    out.slots.sort();
    out.slots.dedup();
    out
}

// ---------------------------------------------------------------------------
// Le geste a la main
// ---------------------------------------------------------------------------

/// La modulation d'un parametre, sans sa base : rien (ni suivi ni lien), ou
/// le pad suivi, ses axes, l'inversion, la portee, les liens.
fn mod_view(p: Option<&PState>) -> Option<(bool, bool, bool, u64, &[Src])> {
    let p = p.filter(|p| p.sel || !p.srcs.is_empty())?;
    Some((p.x, p.y, p.inv, p.range.to_bits(), p.srcs.as_slice()))
}

/// Les parametres dont la modulation a change entre deux etats du modele :
/// un lien pose ou retire, sa profondeur, sa polarite, son contournement, un
/// lien sur un lien, le pad suivi, ses axes, l'inversion. La base n'en est
/// pas (un bouton tourne : `rollall::touched`).
pub fn mod_changed(
    before: &BTreeMap<String, PState>,
    after: &BTreeMap<String, PState>,
) -> Vec<String> {
    let keys: BTreeSet<&String> = before.keys().chain(after.keys()).collect();
    keys.into_iter()
        .filter(|k| mod_view(before.get(*k)) != mod_view(after.get(*k)))
        .cloned()
        .collect()
}

#[cfg(test)]
#[path = "rollmod_tests.rs"]
mod tests;
