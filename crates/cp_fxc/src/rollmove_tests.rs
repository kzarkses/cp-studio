//! Une forme tiree BOUGE ENCORE (2026-12-24 : « pourquoi aucune des
//! modulations ne marche sur les boutons »). Le lissage, le montant et la
//! vitesse se tiraient sur toute leur course : la plupart des formes ne
//! sortaient plus qu'un filet, les liens etaient la et rien ne s'entendait.

use super::*;
use crate::rollkind::KINDS;
use cp_shape::{Clock, Preset, Runner};

const BEAT_MS: f64 = 500.0;

/// La course de ce que la forme sort, sur six tours (apres un premier) : RANDOM
/// en change le dessin a chacun.
fn sway(s: &Shape) -> f64 {
    let (sr, n) = (44_100.0, 32u32);
    let c = Clock::stopped(sr, 60_000.0 / BEAT_MS);
    let mut r = Runner::new(s.clone());
    let turn = (period_ms(s, BEAT_MS) / 1000.0 * sr / n as f64).ceil() as usize;
    let (mut lo, mut hi) = (f64::MAX, f64::MIN);
    for k in 0..(7 * turn).max(600) {
        r.block(&c, n, &[]);
        if k >= turn {
            lo = lo.min(r.output());
            hi = hi.max(r.output());
        }
    }
    hi - lo
}

fn drawn(k: RollKind, mode: Mode, seed: u64) -> Vec<Shape> {
    let list: Vec<(usize, Shape)> = (1..=3).map(|n| (n, Preset::Sine.shape())).collect();
    let w = World {
        knobs: list
            .iter()
            .flat_map(|(n, s)| shape_cands(*n, s, BEAT_MS))
            .collect(),
        shapes: list,
        beat_ms: BEAT_MS,
        ..World::default()
    };
    let mut s = Settings {
        mode,
        ..Settings::of(k)
    };
    s.scope_all();
    let t = Track::default();
    let p = plan(&w, &t, &s, &Ctx::default(), &mut Rng::new(seed), false);
    p.shapes.into_iter().map(|x| x.1).collect()
}

#[test]
fn a_drawn_shape_still_moves() {
    for k in KINDS {
        let mut all: Vec<f64> = (1..=60)
            .flat_map(|seed| drawn(k, Mode::Fresh, seed))
            .map(|s| sway(&s))
            .collect();
        all.sort_by(f64::total_cmp);
        let (low, mid) = (all[all.len() / 20], all[all.len() / 2]);
        println!(
            "{k:?} : {} formes, min {:.2}, 5 % {low:.2}, mediane {mid:.2}",
            all.len(),
            all[0]
        );
        assert!(all[0] > 0.3 && low > 0.4 && mid > 0.55, "{k:?}");
    }
}

#[test]
fn a_link_keeps_a_shape_moving() {
    use crate::model::{PState, Src, pkey};
    use crate::slots::shapes;
    // Un lien sur la vitesse, le montant, le lissage d'une forme a 1 Hz :
    // la forme bouge encore la ou il l'emmene.
    let mut sh = Preset::Sine.shape();
    (sh.sync, sh.hz) = (None, 1.0);
    for (f, k) in [
        (Field::Rate, ShapeK::Speed),
        (Field::Amount, ShapeK::Amount),
        (Field::Smooth, ShapeK::Smooth),
    ] {
        let i = shapes::p(1, f);
        let mk = pkey("{S}", i);
        let mut c = shape_cands(1, &sh, BEAT_MS)
            .into_iter()
            .find(|c| c.key == key::shape(1, k))
            .unwrap();
        c.mkey = Some(mk.clone());
        let base = crate::rollear::base_of(&c).unwrap().1;
        let w = World {
            knobs: vec![c],
            shapes: vec![(1, sh.clone())],
            beat_ms: BEAT_MS,
            ..World::default()
        };
        for depth in [0.9, -0.9] {
            let mut t = Track::default();
            t.params.insert(
                mk.clone(),
                PState {
                    sel: true,
                    base,
                    range: 0.9,
                    inv: depth < 0.0,
                    srcs: vec![Src::new(shapes::code(2), depth)],
                    ..PState::default()
                },
            );
            crate::rollmod::tame(&mut t, &BTreeMap::new(), &w, &[]);
            let p = &t.params[&mk];
            let d = p.range * if p.inv { -1.0 } else { 1.0 };
            for u in [0.0, 0.25, 0.5, 0.75, 1.0] {
                let mut s = sh.clone();
                let raw = shapes::raw(i, (p.base + (u - 0.5) * d).clamp(0.0, 1.0));
                shape_apply(&mut s, k, shapes::knob(f, raw));
                assert!(s.hz >= 0.2 && s.hz <= 31.0, "{k:?} {depth} : {} Hz", s.hz);
                assert!(sway(&s) > 0.4, "{k:?} {depth} : {}", sway(&s));
            }
        }
    }
}

/// La vitesse la ou le lien l'emmene : la plus lente, la plus rapide (Hz).
fn reach_hz(p: &crate::model::PState, i: usize) -> (f64, f64) {
    use crate::slots::shapes;
    let d = p.range.abs() / 2.0;
    let at = |x: f64| shapes::raw(i, x.clamp(0.0, 1.0));
    (at(p.base - d), at(p.base + d))
}

#[test]
fn a_sleeping_link_does_not_stop_a_shape() {
    use crate::model::{PState, Src, pkey};
    use crate::slots::shapes;
    // Calee, un vieux lien a fond dort sur sa vitesse libre. Le tirage la
    // rend libre : il se reveille borne, la forme tourne (elle tombait a
    // 0,01 Hz et y restait, tirage apres tirage).
    let i = shapes::p(1, Field::Rate);
    let mk = pkey("{S}", i);
    let sh = Preset::Sine.shape();
    assert!(sh.sync.is_some());
    let mut knobs = shape_cands(1, &sh, BEAT_MS);
    knobs[0].mkey = Some(mk.clone());
    assert!(knobs[0].mute && crate::rollear::base_of(&knobs[0]).is_none());
    let w = World {
        knobs,
        shapes: vec![(1, sh)],
        beat_ms: BEAT_MS,
        ..World::default()
    };
    let mut t = Track::default();
    t.params.insert(
        mk.clone(),
        PState {
            sel: true,
            base: shapes::norm(i, 0.1),
            range: 0.9,
            srcs: vec![Src::new(shapes::code(2), 0.9)],
            ..PState::default()
        },
    );
    let mut s = Settings::of(RollKind::Apocalypse);
    s.scope_all();
    let mut free = 0;
    for seed in 1..=60 {
        let d = crate::rollear::Job {
            w: &w,
            t: &t,
            pool: &[],
            s: &s,
            ctx: &Ctx::default(),
            values: true,
            fx_only: false,
            axes: &[],
            reads: &BTreeMap::new(),
        }
        .draw(&mut Rng::new(seed));
        let Some((_, to)) = d.plan.shapes.first().filter(|x| x.1.sync.is_none()) else {
            continue;
        };
        free += 1;
        let p = &d.t.params[&mk];
        let (lo, hi) = reach_hz(p, i);
        assert!((shapes::raw(i, p.base) - to.hz).abs() < 1e-6 * to.hz);
        assert!(
            lo > 0.02 && hi < (2.1 * to.hz).max(31.0),
            "{lo}..{hi} : {}",
            to.hz
        );
    }
    assert!(free > 20, "{free}");
}

#[test]
fn a_link_follows_the_speed_it_leads() {
    use crate::model::{PState, Src, pkey};
    use crate::rollear::{follow_speeds, shape_at_base};
    use crate::slots::shapes;
    let i = shapes::p(1, Field::Rate);
    let mk = pkey("{S}", i);
    let mut sh = Preset::Sine.shape();
    (sh.sync, sh.hz) = (None, 20.0);
    let mut knobs = shape_cands(1, &sh, BEAT_MS);
    knobs[0].mkey = Some(mk.clone());
    let w = World {
        knobs,
        shapes: vec![(1, sh.clone())],
        beat_ms: BEAT_MS,
        ..World::default()
    };
    let mut t = Track::default();
    t.params.insert(
        mk.clone(),
        PState {
            sel: true,
            base: shapes::norm(i, 20.0),
            range: 0.02,
            srcs: vec![Src::new(shapes::code(2), 0.02)],
            ..PState::default()
        },
    );
    // 10 a 30 Hz autour de 20 : 0,25 a 0,75 autour de 0,5 ; et retour.
    for (hz, lo, hi) in [(0.5, 0.25, 0.75), (20.0, 10.0, 30.0)] {
        let mut to = sh.clone();
        to.hz = hz;
        follow_speeds(&mut t, &w, &[(1, to)]);
        let (a, b) = reach_hz(&t.params[&mk], i);
        assert!(
            (a - lo).abs() < 0.03 * hz && (b - hi).abs() < 0.03 * hz,
            "{hz} : {a}..{b}"
        );
    }
    // Calee, l'image lit la vitesse ou son lien l'emmene : la forme garde sa
    // base.
    let mut live = Preset::Sine.shape();
    live.hz = 0.01;
    let at = shape_at_base(&t, "{S}", 1, &live);
    assert!(
        (at.hz - 20.0).abs() < 1e-6 && at.sync == live.sync,
        "{}",
        at.hz
    );
}

#[test]
fn a_modulated_depth_stays_in_the_safe_range() {
    use crate::model::{PState, Src, pkey};
    use crate::rollear::base_of;
    use crate::slots::{Pol, shapes};
    // Un lien minuscule sur le lissage d'une forme rapide, sa profondeur
    // modulee : elle s'ajoute a la sienne, les deux se bornent ensemble.
    let i = shapes::p(1, Field::Smooth);
    let mk = pkey("{S}", i);
    let mut sh = Preset::Sine.shape();
    (sh.sync, sh.hz, sh.smooth) = (None, 200.0, 0.1);
    let mut c = shape_cands(1, &sh, BEAT_MS)
        .into_iter()
        .find(|c| c.key == key::shape(1, ShapeK::Smooth))
        .unwrap();
    c.mkey = Some(mk.clone());
    let base = base_of(&c).unwrap().1;
    let w = World {
        knobs: vec![c],
        shapes: vec![(1, sh.clone())],
        beat_ms: BEAT_MS,
        ..World::default()
    };
    let ps = |deep: f64| {
        let mut l = Src::new(shapes::code(2), 0.0001);
        let mut d = Src::new(shapes::code(3), deep);
        (l.pol, d.pol) = (Some(Pol::Uni), Some(Pol::Uni));
        d.dmods.push(Src::new(shapes::code(4), 0.3));
        d.dmods[0].pol = Some(Pol::Uni);
        l.dmods.push(d);
        PState {
            sel: true,
            base,
            range: 0.0001,
            srcs: vec![l],
            ..PState::default()
        }
    };
    let most = smooth_max(&sh, BEAT_MS);
    for deep in [0.2, -0.2] {
        let mut t = Track::default();
        t.params.insert(mk.clone(), ps(deep));
        crate::rollmod::tame(&mut t, &BTreeMap::new(), &w, &[]);
        let p = &t.params[&mk];
        let (d, e) = (&p.srcs[0].dmods[0], &p.srcs[0].dmods[0].dmods[0]);
        let one = if p.inv { -p.range } else { p.range };
        // Ce que le lissage atteint, chaque source a ses deux bouts.
        let top = (0..8)
            .map(|k| [k & 1, k >> 1 & 1, k >> 2].map(|b| b as f64))
            .map(|[a, b, c]| base + a * (one + b * (d.depth + c * e.depth)))
            .fold(0.0, f64::max);
        let top = shapes::raw(i, top.min(1.0));
        assert!(top <= most * 1.01, "{deep} : {top} ms, au plus {most}");
        assert!(d.depth.abs() > 0.0 && e.depth.abs() > 0.0);
    }
}

#[test]
fn what_he_set_by_hand_stays() {
    // Variation garde un long lissage deja la ; un lissage verrouille ne
    // bouge pas, meme en Fresh.
    let mut sh = Preset::Sine.shape();
    (sh.sync, sh.hz, sh.smooth) = (None, 4.0, 900.0);
    let w = World {
        knobs: shape_cands(1, &sh, BEAT_MS),
        shapes: vec![(1, sh.clone())],
        beat_ms: BEAT_MS,
        ..World::default()
    };
    let mut t = Track::default();
    t.knob_mut(&key::shape(1, ShapeK::Smooth)).lock = true;
    let mut s = Settings::of(RollKind::Design);
    s.scope_all();
    s.mode = Mode::Fresh;
    for seed in 1..30 {
        let p = plan(&w, &t, &s, &Ctx::default(), &mut Rng::new(seed), false);
        assert!(p.shapes.iter().all(|x| x.1.smooth == 900.0));
    }
    s.mode = Mode::Variation;
    let far = (1..30)
        .flat_map(|q| {
            let mut r = Rng::new(q);
            plan(&w, &Track::default(), &s, &Ctx::default(), &mut r, false).shapes
        })
        .map(|x| x.1.smooth)
        .fold(0.0, f64::max);
    assert!(far > 600.0, "{far}");
}

#[test]
fn a_closed_filter_takes_no_link() {
    use crate::model::pkey;
    use crate::rollsafe::FILTER_KNOBS;
    use cp_source::p;
    let cand = |i: usize, v: f64| {
        let mut c = Cand::new(key::src(i), v, src_law(i));
        c.mkey = Some(pkey("{C}", i));
        c
    };
    let off = 5.5 / 6.0;
    for (ty, want) in [(off, false), (0.0, true)] {
        let mut w = World {
            knobs: FILTER_KNOBS.iter().map(|i| cand(*i, 0.5)).collect(),
            sources: vec![crate::rollmod::ModSrc::note(231)],
            ..World::default()
        };
        w.knobs.push(cand(p::FILTER_TYPE, 0.0));
        let plan = Plan {
            knobs: vec![(key::src(p::FILTER_TYPE), ty)],
            ..Plan::default()
        };
        let w = crate::rollear::after(&w, &plan, RollKind::Apocalypse);
        let mut s = Settings::of(RollKind::Apocalypse);
        s.scope_all();
        s.mod_prob = 1.0;
        let mut t = Track::default();
        // Un vieux lien sur la coupure : il part aussi.
        let ps = t.param_mut(&pkey("{C}", p::CUTOFF));
        ps.sel = true;
        ps.srcs = vec![crate::model::Src::new(232, 0.5)];
        let (ctx, mut rng) = (Ctx::default(), Rng::new(3));
        crate::rollmod::mods(&mut t, &[], &w, &s, &ctx, &mut rng, &|_| 0.5);
        crate::rollmod::xy(&mut t, &w, &s, &ctx, &mut rng, &|_| 0.5);
        for i in FILTER_KNOBS {
            let led = t.params.get(&pkey("{C}", i)).is_some_and(|p| p.led());
            assert_eq!(led, want, "{i} {ty}");
        }
    }
}
