//! ROLL partout : la portee, le menu de chaque bouton, l'intensite et le
//! nombre, Musical, les verrous, l'histoire, le pas d'annulation, et les
//! projets d'avant.

use super::*;
use crate::model::{PState, pkey};
use crate::store;

/// Une piste de chaque sorte de bouton : deux effets (un maison, un suivi
/// d'un tiers, un libre d'un tiers), CP Source (son filtre, sa hauteur, une
/// liste, un interrupteur, un temps), le sequenceur, une macro, le pad, une
/// forme.
fn world() -> (World, Track) {
    use cp_source::p;
    let mut t = Track::default();
    t.params.insert(
        pkey("{T}", 1),
        PState {
            sel: true,
            base: 0.4,
            ..PState::default()
        },
    );
    let mut knobs = Vec::new();
    for (k, house, tracked) in [
        (pkey("{H}", 0), true, false),
        (pkey("{H}", 1), true, false),
        (pkey("{T}", 1), false, true),
        (pkey("{T}", 2), false, false),
    ] {
        let mut c = Cand::new(k.clone(), 0.5, Law::Cont);
        c.default_in = default_in(&k, house, tracked, Safe::Free);
        knobs.push(c);
    }
    for i in [
        p::CUTOFF,
        p::RESO,
        p::FILTER_TYPE,
        p::ATTACK,
        p::SCALE,
        p::LEGATO,
        cp_source::layer_param(0, cp_source::g::PITCH),
    ] {
        knobs.push(Cand::new(key::src(i), 0.5, src_law(i)));
    }
    knobs.push(Cand::new(key::seq(4), 0.2, Law::Steps(101)));
    knobs.push(Cand::new(key::seq(20 + 18), 0.0, Law::Steps(101)));
    knobs.push(Cand::new(key::mac(1), 0.3, Law::Cont));
    knobs.push(Cand::new(key::pad(PadK::Smooth), 0.0, Law::Cont));
    let sine = cp_shape::Preset::Sine.shape();
    let mut tri = cp_shape::Preset::Triangle.shape();
    tri.sync = None;
    knobs.extend(shape_cands(1, &sine, 500.0));
    knobs.extend(shape_cands(2, &tri, 500.0));
    let lanes = vec![
        Lane {
            l: 1,
            vals: vec![0.0, 2.0, 4.0, 1.0, 0.0, 3.0, 5.0, 0.0],
            lo: 0.0,
            hi: 7.0,
            dice: 0.5,
            bools: false,
            int: true,
        },
        Lane {
            l: 0,
            vals: vec![1.0, 0.0, 1.0, 1.0, 0.0, 1.0, 0.0, 1.0],
            lo: 0.0,
            hi: 0.75,
            dice: 1.0,
            bools: true,
            int: true,
        },
    ];
    let w = World {
        knobs,
        lanes,
        shapes: vec![(1, sine), (2, tri)],
        pad: Some(Pad::default()),
        chain: 2,
        sources: Vec::new(),
        beat_ms: 500.0,
    };
    (w, t)
}

/// Rien d'allume, sauf ce qu'on demande.
fn bare() -> Settings {
    let mut s = Settings::default();
    s.scope_none();
    s.subs = 0;
    s.intensity = 0.5;
    s
}

#[test]
fn every_knob_kind_has_a_key_that_reads_back() {
    for k in [
        pkey("{A-1}", 3),
        key::src(13),
        key::seq(38),
        key::step(2, 15),
        key::shape(16, ShapeK::Speed),
        key::shape(3, ShapeK::Random),
        key::points(4),
        key::mac(8),
        key::pad(PadK::FigSize),
        key::pad(PadK::Y),
    ] {
        let parsed = key::parse(&k).unwrap_or_else(|| panic!("{k}"));
        let again = match parsed {
            key::Key::Fx(g, i) => pkey(&g, i),
            key::Key::Src(p) => key::src(p),
            key::Key::Seq(p) => key::seq(p),
            key::Key::Step(l, s) => key::step(l, s),
            key::Key::Shape(n, s) => key::shape(n, s),
            key::Key::Points(n) => key::points(n),
            key::Key::Mac(n) => key::mac(n),
            key::Key::Pad(p) => key::pad(p),
        };
        assert_eq!(again, k);
        assert!(place(&k).is_some(), "{k}");
    }
    assert_eq!(key::parse("nope:1"), None);
    assert_eq!(
        place(&key::src(cp_source::p::CUTOFF)),
        Some((Area::Src, Some(Sub::Filter)))
    );
    assert_eq!(
        place(&key::src(cp_source::p::RELEASE)),
        Some((Area::Src, Some(Sub::Amp)))
    );
    assert_eq!(
        place(&key::src(cp_source::layer_param(1, cp_source::g::SHAPE))),
        Some((Area::Src, Some(Sub::Gen)))
    );
    assert_eq!(
        place(&key::src(cp_source::p::GLIDE)),
        Some((Area::Src, Some(Sub::Play)))
    );
}

#[test]
fn the_source_never_rolls_its_outputs_mailboxes_or_structure() {
    use cp_source::{N_PARAMS, OUTPUTS, g, is_mailbox, is_modulable, layer_param, p};
    for i in 0..N_PARAMS {
        if src_rollable(i) {
            assert!(is_modulable(i), "{i}");
            assert!(!is_mailbox(i) && !OUTPUTS.contains(&i), "{i}");
        }
    }
    for i in [
        layer_param(0, g::MODE),
        layer_param(2, g::MODE),
        p::A_ON,
        p::B_ON,
        p::C_ON,
        p::TRIGGER,
        p::HOLD,
        p::ENV_OUT,
    ] {
        assert!(!src_rollable(i), "{i}");
    }
    for l in 0..cp_source::LAYERS {
        assert_eq!(src_sub(cp_source::layer_on(l)), Sub::Gen);
    }
    assert!(src_rollable(p::CUTOFF) && src_rollable(p::SCALE));
}

#[test]
fn include_lock_range_and_amount_persist_with_the_track() {
    let mut t = Track::default();
    let mut s = RollSets::default();
    let k = key::src(cp_source::p::CUTOFF);
    let fx = pkey("{FX-1}", 7);
    apply(
        &Op::Include {
            key: k.clone(),
            default_in: true,
        },
        &mut t,
        &mut s,
    );
    assert!(!t.knob(&k).included(true));
    apply(&Op::Lock(k.clone()), &mut t, &mut s);
    apply(
        &Op::Range {
            key: k.clone(),
            lo: 0.8,
            hi: 0.38,
        },
        &mut t,
        &mut s,
    );
    apply(
        &Op::Amount {
            key: k.clone(),
            v: 0.61,
        },
        &mut t,
        &mut s,
    );
    // Un parametre d'effet libre qu'on met dans ROLL.
    apply(
        &Op::Include {
            key: fx.clone(),
            default_in: false,
        },
        &mut t,
        &mut s,
    );
    let n = t.knob(&k);
    assert_eq!(n.include, Some(false));
    assert!(n.lock && n.narrowed());
    assert_eq!((n.lo, n.hi), (0.38, 0.8));
    assert_eq!(n.amount, 0.6);
    assert_eq!(t.knob(&fx).include, Some(true));
    let text = store::encode(&t);
    assert!(
        text.contains("rk src:13 in=0 lock=1 lo=0.38 hi=0.8 amt=0.6"),
        "{text}"
    );
    let back = store::decode(&text).unwrap();
    assert_eq!(back.rk, t.rk);
    assert_eq!(back, t);
    // Revenu a son defaut, un bouton n'a plus de ligne.
    apply(
        &Op::Include {
            key: fx.clone(),
            default_in: false,
        },
        &mut t,
        &mut s,
    );
    assert!(!t.rk.contains_key(&fx));
    // Un effet parti emporte ses boutons, pas ceux du systeme.
    t.knob_mut(&pkey("{GONE}", 0)).lock = true;
    t.prune(&|g| g == "{FX-1}");
    assert!(t.rk.contains_key(&k) && !t.rk.contains_key(&pkey("{GONE}", 0)));
}

#[test]
fn old_projects_keep_their_tracked_params_unchanged() {
    // Le texte d'un projet d'avant ROLL partout : aucune ligne `rk`.
    let old = "cps_fxc 1\n\
pad nav=0 on=0 ws=2 wj=0.2 wjump=0 wsync=0 fm=0 fs=1 fz=0.5 zone=0,1,0,1 gr=1 gmin=0 gmax=1 slew=0 smooth=0 maxs=2 sx=0 sy=0 gran=0 grid=3 x=0.5 y=0.5 ax=0.5 ay=0.5\n\
p {A}#3 sel=1 base=0.42 range=0.8 inv=0 x=1 y=0 src=301@0.5000\n\
p {A}#5 sel=1 base=0.1 range=1 inv=1 x=1 y=1\n\
p {B}#0 sel=0 base=0.5 range=0.3 inv=0 x=1 y=1";
    let t = store::decode(old).unwrap();
    assert!(t.rk.is_empty());
    assert_eq!(store::encode(&t), old, "relu puis ecrit : le meme texte");
    let tracked: Vec<&String> = t.tracked().map(|(k, _)| k).collect();
    assert_eq!(tracked, vec!["{A}#3", "{A}#5"]);
    assert_eq!(t.params["{A}#3"].base, 0.42);
    // Leurs boutons : tires comme avant (suivis), sans rien dire.
    let s = Settings::default();
    for k in ["{A}#3", "{A}#5"] {
        assert!(t.knob(k).rolls(default_in(k, false, true, Safe::Free)));
    }
    assert!(
        !t.knob("{B}#0")
            .rolls(default_in("{B}#0", false, false, Safe::Free))
    );
    // Les reglages d'avant : Effects est l'axe B, arme comme avant.
    assert!(s.area_on(Area::Fx) && s.is_armed(Axis::Bases));
    assert!(!s.area_on(Area::Src) && !s.area_on(Area::Seq) && !s.area_on(Area::Pad));
}

#[test]
fn the_scope_filters_the_roll() {
    let (w, t) = world();
    let ctx = Ctx::default();
    // Rien d'allume : rien ne bouge.
    let s = bare();
    let p = plan(&w, &t, &s, &ctx, &mut Rng::new(1), false);
    assert!(p.is_empty(), "{p:?}");
    // FILTER de la Source seulement.
    let mut s = bare();
    s.toggle_sub(Sub::Filter);
    assert!(s.area_on(Area::Src), "une partie allumee allume sa zone");
    for seed in 1..40 {
        let p = plan(&w, &t, &s, &ctx, &mut Rng::new(seed), false);
        assert!(!p.knobs.is_empty());
        for (k, _) in &p.knobs {
            assert_eq!(place(k), Some((Area::Src, Some(Sub::Filter))), "{k}");
        }
        assert!(p.steps.is_empty() && p.shapes.is_empty() && p.pad.is_none());
    }
    // Effects : l'axe B. Le maison et le suivi, pas le libre d'un tiers.
    let mut s = bare();
    s.set_area(Area::Fx, true);
    assert!(s.is_armed(Axis::Bases));
    let p = plan(&w, &t, &s, &ctx, &mut Rng::new(3), false);
    let mut keys: Vec<&str> = p.knobs.iter().map(|k| k.0.as_str()).collect();
    keys.sort();
    assert_eq!(keys, vec!["{H}#0", "{H}#1", "{T}#1"]);
    // B tire seul : seulement les effets, meme si d'autres zones sont la.
    s.scope_all();
    let p = plan(&w, &t, &s, &ctx, &mut Rng::new(3), true);
    assert!(p.knobs.iter().all(|(k, _)| key::is_fx(k)));
    assert!(p.steps.is_empty() && p.shapes.is_empty() && p.pad.is_none());
    // Tout : chaque zone donne quelque chose.
    let p = plan(&w, &t, &s, &ctx, &mut Rng::new(5), false);
    let areas: std::collections::BTreeSet<Area> = p
        .knobs
        .iter()
        .filter_map(|(k, _)| place(k))
        .map(|x| x.0)
        .collect();
    for a in [Area::Fx, Area::Src, Area::Seq, Area::Mac] {
        assert!(areas.contains(&a), "{a:?}");
    }
    // Le lissage du pad n'est pas tire (`rollsafe`) : seulement sa position.
    assert!(!areas.contains(&Area::Pad));
    assert!(!p.shapes.is_empty() && p.pad.is_some());
    // Chain : les axes OR et BY, dans les deux sens.
    let mut s = bare();
    s.toggle_sub(Sub::Bypass);
    assert!(s.is_armed(Axis::Bypass) && s.area_on(Area::Chain) && !s.sub_on(Sub::Order));
    s.set_area(Area::Chain, false);
    assert!(!s.is_armed(Axis::Bypass) && !s.is_armed(Axis::Order));
    // Le compte du popover suit la portee.
    let mut s = bare();
    s.toggle_sub(Sub::Filter);
    let c = count(&w, &t, &s);
    assert_eq!(c.per_area[Area::Src.index()], 3, "Cutoff, Reso, le type");
    assert_eq!(c.total, 3);
    s.toggle_sub(Sub::Steps);
    let c = count(&w, &t, &s);
    assert_eq!(c.per_area[Area::Seq.index()], 16, "deux voies de huit pas");
    assert_eq!(c.total, 19);
}

#[test]
fn intensity_and_count_are_respected() {
    let (w, t) = world();
    let ctx = Ctx::default();
    let mut s = bare();
    s.scope_all();
    let n_in = w.knobs.iter().filter(|c| eligible(c, &t, &s)).count();
    for (count, want) in [(2, 2), (4, 4), (16, 16.min(n_in)), (0, n_in)] {
        s.count = count;
        for seed in 1..20 {
            let r = roll_knobs(&w.knobs, &t, &s, &ctx, &mut Rng::new(seed));
            assert_eq!(r.len(), want, "count {count}");
        }
    }
    // Variation : jamais plus loin que la moitie de l'intensite (un bouton
    // continu, toute sa course).
    s.count = 0;
    s.mode = Mode::Variation;
    for it in [0.1, 0.35, 0.8] {
        s.intensity = it;
        for seed in 1..60 {
            for (k, v) in roll_knobs(&w.knobs, &t, &s, &ctx, &mut Rng::new(seed)) {
                let c = w.knobs.iter().find(|c| c.key == k).unwrap();
                if c.law == Law::Cont {
                    assert!((v - c.v).abs() <= 0.5 * it + 1e-9, "{k} {} -> {v}", c.v);
                }
            }
        }
    }
    // Le montant d'un bouton reduit sa course ; zero : il ne bouge plus.
    let mut t2 = t.clone();
    let k = key::mac(1);
    t2.knob_mut(&k).amount = 0.0;
    s.intensity = 1.0;
    for seed in 1..30 {
        let r = roll_knobs(&w.knobs, &t2, &s, &ctx, &mut Rng::new(seed));
        let v = r.iter().find(|x| x.0 == k).unwrap().1;
        assert!((v - 0.3).abs() < 1e-12);
    }
    // Une intensite nulle ne bouge rien de continu.
    s.intensity = 0.0;
    for (k, v) in roll_knobs(&w.knobs, &t, &s, &ctx, &mut Rng::new(9)) {
        let c = w.knobs.iter().find(|c| c.key == k).unwrap();
        if c.law == Law::Cont {
            assert_eq!(v, c.v, "{k}");
        }
    }
    // La portee du bouton borne chaque tirage, Fresh compris.
    let mut t3 = t.clone();
    let k = key::src(cp_source::p::CUTOFF);
    t3.knob_mut(&k).lo = 0.38;
    t3.knob_mut(&k).hi = 0.8;
    s.intensity = 1.0;
    for m in MODES {
        s.mode = m;
        for seed in 1..80 {
            for (kk, v) in roll_knobs(&w.knobs, &t3, &s, &ctx, &mut Rng::new(seed)) {
                if kk == k {
                    assert!((0.38..=0.8).contains(&v), "{m:?} {v}");
                }
            }
        }
    }
}

#[test]
fn musical_snaps_to_the_real_laws() {
    use cp_source::{bins, enum_value, p};
    let ctx = Ctx::default();
    // La hauteur d'une couche (demi-tons -24..24) : sur la gamme (do majeur).
    let law = src_law(cp_source::layer_param(0, cp_source::g::PITCH));
    for i in 0..=100 {
        let v = snap(law, i as f64 / 100.0, 0.0, 1.0, true, &ctx);
        let st = (v * 48.0).round() as i32 - 24;
        assert!((v * 48.0 - (v * 48.0).round()).abs() < 1e-9);
        assert!(ctx.in_scale(st, false), "{st}");
    }
    // Hors Musical, un entier quelconque.
    let v = snap(law, 25.0 / 48.0, 0.0, 1.0, false, &ctx);
    assert_eq!((v * 48.0).round() as i32 - 24, 1);
    // Une gamme mineure de la (le sequenceur) : une note absolue.
    let am = Ctx {
        degrees: vec![0, 2, 3, 5, 7, 8, 10],
        root: 9,
        ..Ctx::default()
    };
    let law = src_law(p::DRONE_NOTE);
    for i in 0..=127 {
        let v = snap(law, i as f64 / 127.0, 0.0, 1.0, true, &am);
        let note = (v * 127.0).round() as i32;
        assert!(am.in_scale(note, true), "{note}");
    }
    // Une liste : toujours une case de `enum_value`, dans tous les modes.
    for i in [p::FILTER_TYPE, p::SCALE, p::AMP_SYNC, p::GATE_SYNC] {
        let n = bins(i).unwrap();
        let ok: Vec<f64> = (0..n).map(|k| enum_value(i, k).unwrap()).collect();
        for m in [false, true] {
            for j in 0..=50 {
                let v = snap(src_law(i), j as f64 / 50.0, 0.0, 1.0, m, &ctx);
                assert!(ok.iter().any(|o| (o - v).abs() < 1e-12), "{i} {v}");
            }
        }
        // Une portee plus etroite qu'une case : la case qui la contient.
        let v = snap(src_law(i), 0.5, 0.5, 0.5001, false, &ctx);
        assert!(ok.iter().any(|o| (o - v).abs() < 1e-12));
    }
    // Un interrupteur : 0 ou 1.
    for j in 0..=20 {
        let v = snap(src_law(p::LEGATO), j as f64 / 20.0, 0.0, 1.0, false, &ctx);
        assert!(v == 0.0 || v == 1.0);
    }
    // Les divisions d'une forme : une vraie division ; Musical, une droite ou
    // une pointee.
    for j in 0..=60 {
        let v = snap(Law::Divs, j as f64 / 60.0, 0.0, 1.0, true, &ctx);
        let k = (v * 30.0).floor() as u8;
        assert_ne!(k % 3, 2, "1/16, 1/8, 1/8 D... jamais un triolet");
        let mut sh = cp_shape::Preset::Sine.shape();
        sh.sync = Div::new(5);
        shape_apply(&mut sh, ShapeK::Speed, v);
        assert_eq!(sh.sync.map(|d| d.index()), Some(k + 1));
    }
    // Un temps (l'attaque) : une division du tempo, a 120 a la noire.
    let law = src_law(p::ATTACK);
    let divs = ctx.divisions();
    for j in 1..=40 {
        let v = snap(law, j as f64 / 40.0, 0.0, 1.0, true, &ctx);
        let secs = Time::SrcTime.secs(v);
        assert!(
            divs.iter().any(|d| (d - secs).abs() < 1e-6),
            "{secs} n'est pas une division"
        );
    }
    // La vitesse libre d'une forme : sa periode aussi.
    let v = snap(Law::Time(Time::ShapeHz), 0.4, 0.0, 1.0, true, &ctx);
    let secs = Time::ShapeHz.secs(v);
    assert!(divs.iter().any(|d| (d - secs).abs() < 1e-6), "{secs}");
    // Un tirage Musical entier ne rend que des valeurs calees.
    let (w, t) = world();
    let mut s = bare();
    s.scope_all();
    s.kind = RollKind::Musical;
    s.intensity = 1.0;
    for seed in 1..40 {
        for (k, v) in roll_knobs(&w.knobs, &t, &s, &ctx, &mut Rng::new(seed)) {
            let c = w.knobs.iter().find(|c| c.key == k).unwrap();
            assert_eq!(snap(c.law, v, 0.0, 1.0, true, &ctx), v, "{k}");
        }
    }
}

#[test]
fn a_locked_knob_never_moves() {
    let (w, mut t) = world();
    let ctx = Ctx::default();
    let locked = [
        key::src(cp_source::p::CUTOFF),
        pkey("{T}", 1),
        key::mac(1),
        key::shape(1, ShapeK::Speed),
        key::pad(PadK::X),
    ];
    for k in &locked {
        t.knob_mut(k).lock = true;
    }
    let mut s = bare();
    s.scope_all();
    s.intensity = 1.0;
    s.mode = Mode::Fresh;
    for seed in 1..100 {
        let p = plan(&w, &t, &s, &ctx, &mut Rng::new(seed), false);
        for (k, _) in &p.knobs {
            assert!(!locked.contains(k), "{k}");
        }
        for (n, sh) in &p.shapes {
            if *n == 1 {
                let before = &w.shapes[0].1;
                assert_eq!((sh.hz, sh.sync), (before.hz, before.sync));
            }
        }
        if let Some((x, _)) = p.pad {
            assert_eq!(x, Pad::default().x);
        }
    }
    // Les axes P, XY, N, R, MO ne voient pas un parametre verrouille.
    let pool = vec![pkey("{T}", 1), pkey("{T}", 2)];
    assert_eq!(axis_pool(&pool, &t, &|_| Safe::Free), vec![pkey("{T}", 2)]);
    // Sorti de ROLL par son menu : pareil.
    t.knob_mut(&pkey("{T}", 2)).include = Some(false);
    assert!(axis_pool(&pool, &t, &|_| Safe::Free).is_empty());
}

#[test]
fn lock_what_i_touched() {
    let (w, mut t) = world();
    let ctx = Ctx::default();
    let mut s = RollSets::from(bare());
    s.scope_all();
    let k = key::src(cp_source::p::RESO);
    // Eteint : tourner un bouton ne le verrouille pas.
    assert!(!touched(&mut t, &k, &s));
    assert!(!t.knob(&k).lock);
    apply(&Op::LockTouched, &mut t, &mut s);
    assert!(s.lock_touched);
    assert!(touched(&mut t, &k, &s));
    assert!(t.knob(&k).lock);
    assert!(!touched(&mut t, &k, &s), "deja verrouille");
    for seed in 1..50 {
        let r = roll_knobs(&w.knobs, &t, &s, &ctx, &mut Rng::new(seed));
        assert!(r.iter().all(|(x, _)| *x != k));
    }
    // Jusqu'a ce qu'on le deverrouille (son menu).
    apply(&Op::Lock(k.clone()), &mut t, &mut s);
    assert!(!t.knob(&k).lock && !t.rk.contains_key(&k));
    let back = (1..50).any(|seed| {
        roll_knobs(&w.knobs, &t, &s, &ctx, &mut Rng::new(seed))
            .iter()
            .any(|(x, _)| *x == k)
    });
    assert!(back);
}

#[test]
fn steps_shapes_and_the_pad_follow_their_laws() {
    let (w, t) = world();
    let mut s = bare();
    s.scope_all();
    s.intensity = 1.0;
    s.mode = Mode::Fresh;
    for seed in 1..60 {
        for (l, k, v) in roll_steps(&w.lanes, &s, &Ctx::default(), &mut Rng::new(seed)) {
            let lane = w.lanes.iter().find(|x| x.l == l).unwrap();
            assert!(k < lane.vals.len());
            if lane.bools {
                assert!(v == 0.0 || v == 1.0);
            } else {
                assert!((lane.lo..=lane.hi).contains(&v) && v.fract() == 0.0, "{v}");
            }
        }
    }
    // DICE a zero : la voie reste.
    let mut still = w.lanes.clone();
    for l in &mut still {
        l.dice = 0.0;
    }
    assert!(roll_steps(&still, &s, &Ctx::default(), &mut Rng::new(4)).is_empty());
    // Les points : les deux bouts restent, les autres bougent.
    let mut sh = cp_shape::Preset::Triangle.shape();
    let before = sh.points().to_vec();
    let around = Settings {
        mode: Mode::Variation,
        ..s.clone()
    };
    assert!(roll_points(&mut sh, &around, &mut Rng::new(2)));
    let after = sh.points();
    assert_eq!(after.len(), before.len());
    assert_eq!(after[0].y, before[0].y);
    assert_eq!(after[after.len() - 1].y, before[before.len() - 1].y);
    // Un bouton de forme se relit a sa place.
    for (sk, v) in [
        (ShapeK::Amount, 0.25),
        (ShapeK::Smooth, 0.5),
        (ShapeK::Random, 0.75),
    ] {
        let mut sh = cp_shape::Preset::Sine.shape();
        shape_apply(&mut sh, sk, v);
        let c = shape_cands(1, &sh, 500.0);
        let got = c.iter().find(|c| c.key == key::shape(1, sk)).unwrap().v;
        assert!((got - v).abs() < 1e-9, "{sk:?}");
    }
    // Le pad reste dans sa zone.
    let mut w2 = w.clone();
    w2.pad = Some(Pad {
        zone: [0.2, 0.4, 0.6, 0.9],
        ..Pad::default()
    });
    for seed in 1..40 {
        let pl = plan(&w2, &t, &s, &Ctx::default(), &mut Rng::new(seed), false);
        let (x, y) = pl.pad.unwrap();
        assert!((0.2..=0.4).contains(&x) && (0.6..=0.9).contains(&y));
    }
    // Les boutons du pad, leur loi dans les deux sens.
    let mut p = Pad::default();
    for k in PAD_KS {
        pad_set(&mut p, k, 0.3);
        assert!((pad_get(&p, k) - 0.3).abs() < 1e-9, "{k:?}");
    }
}

#[test]
fn the_popover_sets_the_present_kind_only() {
    let (mut t, mut s) = (Track::default(), RollSets::default());
    let was = s.clone();
    apply(&Op::Intensity(0.427), &mut t, &mut s);
    apply(&Op::Count(8), &mut t, &mut s);
    apply(&Op::Mode(Mode::Fresh), &mut t, &mut s);
    assert_eq!((s.intensity, s.count, s.mode), (0.43, 8, Mode::Fresh));
    apply(&Op::None, &mut t, &mut s);
    assert!(AREAS.iter().all(|a| !s.area_on(*a)));
    apply(&Op::Area(Area::Mac), &mut t, &mut s);
    assert!(s.area_on(Area::Mac));
    apply(&Op::All, &mut t, &mut s);
    assert!(AREAS.iter().all(|a| s.area_on(*a)));
    // Une zone sans partie allumee : l'allumer les allume toutes ; une partie
    // d'une zone eteinte : elle seule.
    apply(&Op::Sub(Sub::Lanes), &mut t, &mut s);
    apply(&Op::Sub(Sub::Steps), &mut t, &mut s);
    apply(&Op::Area(Area::Seq), &mut t, &mut s);
    apply(&Op::Area(Area::Seq), &mut t, &mut s);
    assert!(s.sub_on(Sub::Lanes) && s.sub_on(Sub::Steps));
    // Les effets neufs : combien, aucun.
    apply(&Op::FxCount(6), &mut t, &mut s);
    assert_eq!((s.fx_on, s.batch), (true, 6));
    apply(&Op::FxCount(0), &mut t, &mut s);
    assert_eq!((s.fx_on, s.batch), (false, 6));
    apply(&Op::FxOn, &mut t, &mut s);
    assert!(s.fx_on);
    // Les autres caracteres n'ont pas bouge ; le present revient a l'origine.
    for k in [RollKind::Design, RollKind::Apocalypse] {
        assert_eq!(s.set(k), was.set(k));
    }
    apply(&Op::Kind(RollKind::Design), &mut t, &mut s);
    assert_eq!((s.kind(), s.intensity), (RollKind::Design, 0.8));
    apply(&Op::KindAmount(RollKind::Apocalypse, 0.5), &mut t, &mut s);
    assert_eq!(s.kind(), RollKind::Design);
    assert_eq!(s.set(RollKind::Apocalypse).intensity, 0.5);
    apply(&Op::KindReset(RollKind::Musical), &mut t, &mut s);
    assert_eq!(s.set(RollKind::Musical), was.set(RollKind::Musical));
}

/// L'etat d'une piste pour l'histoire : des valeurs, que les ecritures
/// changent.
fn snap_of(vals: &BTreeMap<String, f64>) -> Snap {
    Snap {
        vals: vals.clone(),
        model: format!("{}", vals.len()),
        ..Snap::default()
    }
}

#[test]
fn the_history_goes_back_to_any_roll() {
    let (w, t) = world();
    let ctx = Ctx::default();
    let mut s = bare();
    s.scope_all();
    s.intensity = 0.8;
    let mut now: BTreeMap<String, f64> = w.knobs.iter().map(|c| (c.key.clone(), c.v)).collect();
    let start = now.clone();
    let mut h = History::default();
    let mut states = Vec::new();
    for seed in 1..=7 {
        let before = snap_of(&now);
        let p = plan(&w, &t, &s, &ctx, &mut Rng::new(seed), false);
        for (k, v) in &p.knobs {
            now.insert(k.clone(), *v);
        }
        h.push(Some(before), snap_of(&now));
        states.push(now.clone());
    }
    // Les cinq derniers, numerotes depuis l'etat de depart (#0).
    assert_eq!(h.entries.len(), HISTORY);
    let ns: Vec<u32> = h.entries.iter().map(|e| e.n).collect();
    assert_eq!(ns, vec![3, 4, 5, 6, 7]);
    assert_eq!(h.cur, 4);
    assert_ne!(states[2], start);
    // Revenir au tirage #4 : ses valeurs, exactement.
    let target = h.pick(1).unwrap().clone();
    for (k, v) in writes(&now, &target) {
        now.insert(k, v);
    }
    assert_eq!(now, states[3]);
    assert_eq!(h.current().unwrap().n, 4);
    // Puis en avant, vers #7.
    let target = h.pick(4).unwrap().clone();
    for (k, v) in writes(&now, &target) {
        now.insert(k, v);
    }
    assert_eq!(now, states[6]);
    // Rien a ecrire pour rester ou l'on est.
    assert!(writes(&now, &target).is_empty());
    // Un tirage fait depuis #5 oublie #6 et #7.
    h.pick(2);
    h.push(None, snap_of(&start));
    let ns: Vec<u32> = h.entries.iter().map(|e| e.n).collect();
    assert_eq!(ns, vec![3, 4, 5, 8]);
    assert_eq!(h.cur, 3);
    // Les barres de chaque tirage different.
    assert_ne!(h.finger(0), h.finger(3));
}

/// Un REAPER qui compte ses pas d'annulation.
#[derive(Default)]
struct Rec {
    open: usize,
    steps: Vec<String>,
    writes: Vec<(String, usize)>,
}

impl Undo for Rec {
    fn undo_begin(&mut self) {
        self.open += 1;
    }
    fn undo_end(&mut self, label: &str) {
        self.open -= 1;
        if self.open == 0 {
            self.steps.push(label.to_string());
        }
    }
}

#[test]
fn a_roll_is_one_undo_step() {
    let (w, t) = world();
    let mut s = bare();
    s.scope_all();
    s.intensity = 1.0;
    let p = plan(&w, &t, &s, &Ctx::default(), &mut Rng::new(12), false);
    assert!(!p.knobs.is_empty() && !p.shapes.is_empty() && p.pad.is_some());
    let mut r = Rec::default();
    one_step(&mut r, UNDO_ROLL, |r| {
        for (k, _) in &p.knobs {
            let open = r.open;
            r.writes.push((k.clone(), open));
        }
        for (n, _) in &p.shapes {
            let open = r.open;
            r.writes.push((format!("shape {n}"), open));
        }
        for (l, k, _) in &p.steps {
            let open = r.open;
            r.writes.push((key::step(*l, *k), open));
        }
    });
    assert_eq!(r.steps, vec![UNDO_ROLL.to_string()]);
    assert!(r.writes.iter().all(|(_, open)| *open == 1));
    // Revenir a un tirage : un pas aussi.
    one_step(&mut r, UNDO_BACK, |_| {});
    assert_eq!(r.steps.len(), 2);
}

/// Un tirage qui a pose un lot (« + 4 FX ») le ramene ; un lot pose a la main
/// reste quand on revient dans l'histoire de ROLL.
#[test]
fn a_roll_brings_its_batch_back() {
    use crate::batch::{Pick, Tile};
    let mut b = Batches::default();
    let born = |b: &mut Batches, g: &str| -> Tile {
        let pick = Pick {
            name: g.into(),
            fam: 0,
            rank: 0,
            own: false,
        };
        let uid = b.born(pick, g.into(), vec![0.5]);
        Tile { uid, lock: false }
    };
    let snap = |order: &[&str]| Snap {
        order: order.iter().map(|g| g.to_string()).collect(),
        vals: order.iter().map(|g| (pkey(g, 2), 0.3)).collect(),
        model: format!("p {}", order.join(" ")),
        ..Snap::default()
    };
    let mut h = History::default();
    // #0 : sa piste ; #1 : ROLL sans lot ; #2 et #3 : ROLL et son lot.
    h.push(Some(snap(&["{q}"])), snap(&["{q}"]));
    h.sign(RollKind::Musical, None);
    let hand = vec![born(&mut b, "{h}")];
    b.push(hand.clone());
    assert_eq!(h.lot_back(0, &b, &hand), None, "le sien reste");
    let one = vec![born(&mut b, "{a}"), born(&mut b, "{b}")];
    b.push(one.clone());
    h.push(None, snap(&["{q}", "{a}", "{b}"]));
    h.sign(RollKind::Design, Some(one.clone()));
    let two = vec![born(&mut b, "{c}")];
    b.push(two.clone());
    h.push(None, snap(&["{q}", "{c}"]));
    h.sign(RollKind::Apocalypse, Some(two.clone()));
    assert_eq!(h.lot_back(2, &b, &two), Some(one.clone()));
    assert_eq!(h.lot_back(3, &b, &two), None, "il est la");
    assert_eq!(h.lot_back(0, &b, &two), Some(Vec::new()), "le lot part");
    assert_eq!(h.lot_back(2, &b, &hand), Some(one.clone()));
    assert_eq!(h.pins(&b).len(), 3, "le lot fait a la main n'y est pas");
    // Revenus sous des GUID neufs : l'instantane parle des memes.
    b.fx_mut(one[0].uid).unwrap().guids.push("{z}".into());
    let chain: Vec<String> = ["{q}", "{z}", "{b}"].map(String::from).to_vec();
    let mut s = h.entries[2].snap.clone();
    s.rename(&b.renamed(&s.order.clone(), &chain));
    assert_eq!(s.order, chain);
    assert_eq!(s.model, "p {q} {z} {b}");
    assert!(s.vals.contains_key("{z}#2") && !s.vals.contains_key("{a}#2"));
    h.put(2, s.clone());
    assert_eq!(h.entries[2].snap, s);
}

/// Un dessin neuf : valide, une boucle qui se referme, et qui bouge.
#[test]
fn a_new_shape_is_a_new_drawing() {
    let mut rng = Rng::new(4);
    let mut seen = std::collections::BTreeSet::new();
    let (mut steps, mut curves) = (0, 0);
    for _ in 0..400 {
        let mut s = cp_shape::Preset::Sine.shape();
        new_points(&mut s, &mut rng);
        let p = s.points();
        assert!(p.len() >= 4 && p[0].x == 0.0 && p[p.len() - 1].x == 1.0);
        assert!(p.windows(2).all(|w| w[0].x < w[1].x));
        assert!(p.iter().all(|q| (0.0..=1.0).contains(&q.y)));
        let ys = p.iter().map(|q| q.y);
        let (lo, hi) = (ys.clone().fold(1.0, f64::min), ys.fold(0.0, f64::max));
        assert!(hi - lo >= 0.12, "{lo} {hi}");
        if p[0].seg == cp_shape::Seg::Step {
            steps += 1;
        } else {
            curves += 1;
            assert!((p[0].y - p[p.len() - 1].y).abs() < 1e-9, "la boucle saute");
        }
        seen.insert(format!("{p:?}"));
    }
    assert!(seen.len() > 390 && steps > 80 && curves > 150);
    // Le de : une forme verrouillee, ou qui n'est pas une boucle, reste ;
    // Musical la cale.
    let mut t = Track::default();
    t.knob_mut(&key::points(1)).lock = true;
    t.knob_mut(&key::shape(1, ShapeK::Speed)).lock = true;
    let list = vec![
        (1, cp_shape::Preset::Sine.shape()),
        (2, cp_shape::Preset::Sine.shape()),
        (3, cp_shape::Preset::Adsr.shape()),
    ];
    let out = new_shapes(&list, &t, RollKind::Musical, 500.0, &mut rng);
    assert_eq!(out.iter().map(|x| x.0).collect::<Vec<_>>(), [2]);
    assert!(out[0].1.sync.is_some());
}
