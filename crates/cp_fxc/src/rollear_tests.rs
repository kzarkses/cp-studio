//! L'oreille : un tirage s'entend, celui d'apres aussi, un depart tient, une
//! piste muette se releve.

use super::*;
use crate::model::PState;
use crate::rollall::Lane;
use crate::rollsafe::Safe;
use cp_source::{g, gen_of, layer_param, x, x_of};

/// Les reglages du jour de la plainte (tout, Fresh, a fond, tous les
/// boutons) : Apocalypse, chaque zone et chaque partie.
fn everything() -> Settings {
    let mut s = Settings::of(RollKind::Apocalypse);
    s.scope_all();
    s
}

/// Ce qui s'entend de la couche A en OSC (la vue le dit au vrai monde).
fn heard(i: usize) -> bool {
    match (gen_of(i), x_of(i)) {
        (Some((l, gi)), _) => {
            l == 0 && matches!(gi, g::SHAPE | g::VOICES | g::DETUNE | g::PITCH | g::LEVEL)
        }
        (_, Some((l, k))) => l == 0 && k <= x::BASE && k != x::PITCH_MOD,
        _ => true,
    }
}

/// CP Source neuve et un sequenceur neuf en 1/16 : ses boutons, ses pas.
fn world(vals: &[f64; N_PARAMS], pat: &Pattern) -> World {
    let mut w = World::default();
    for i in (0..N_PARAMS).filter(|&i| rollall::src_rollable(i) && heard(i)) {
        let c = Cand::new(key::src(i), vals[i], rollall::src_law(i));
        w.knobs.push(c.with_safe(rollsafe::src(i, Some(0.125))));
    }
    const MIN: [f64; 9] = [0.0, -7.0, -2.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0];
    const MAX: [f64; 9] = [1.0, 14.0, 2.0, 127.0, 100.0, 100.0, 1.0, 1.0, 1.0];
    for l in 0..9 {
        let of = |i: usize| pat.get(i);
        let b = 20 + 22 * l;
        let n = |v: f64| (v - MIN[l]) / (MAX[l] - MIN[l]);
        for (k, v) in [
            (18, of(seqclip::at::mutation(l)) / 100.0),
            (19, of(seqclip::at::dice(l)) / 100.0),
            (20, n(of(seqclip::at::lo(l)))),
            (21, n(of(seqclip::at::hi(l)))),
        ] {
            w.knobs
                .push(Cand::new(key::seq(b + k), v, rollall::Law::Cont));
        }
        w.lanes.push(Lane {
            l,
            vals: (0..16).map(|k| of(seqclip::at::step(l, k))).collect(),
            lo: of(seqclip::at::lo(l)),
            hi: of(seqclip::at::hi(l)),
            dice: of(seqclip::at::dice(l)) / 100.0,
            bools: l == 0 || l == 6,
            int: l < 7,
        });
    }
    w
}

fn scene(w: &World) -> Scene {
    let mut v: [f64; N_PARAMS] = std::array::from_fn(|i| PARAMS[i].1);
    for c in &w.knobs {
        if let Some(key::Key::Src(i)) = key::parse(&c.key) {
            v[i] = c.v;
        }
    }
    let mut p = Pattern::defaults();
    for q in &w.lanes {
        for (k, x) in q.vals.iter().enumerate() {
            p.set(seqclip::at::step(q.l, k), *x);
        }
    }
    let mut sc = Scene::new(v);
    sc.seq = Some(p);
    sc
}

fn new_world() -> World {
    let v: [f64; N_PARAMS] = std::array::from_fn(|i| PARAMS[i].1);
    world(&v, &Pattern::defaults())
}

fn one(w: &World, t: &Track, s: &Settings, rng: &mut Rng) -> Draw {
    Job {
        w,
        t,
        pool: &[],
        s,
        ctx: &Ctx::default(),
        values: true,
        fx_only: false,
        axes: &[],
        reads: &BTreeMap::new(),
    }
    .draw(rng)
}

/// La plainte, en test : trente tirages de suite, tout, a fond. Sans l'oreille
/// la moitie se perd ; avec elle, chacun s'entend.
#[test]
fn thirty_rolls_of_everything_are_all_heard() {
    let (s, t) = (everything(), Track::default());
    let start = new_world();
    let band = Band::of(listen(&fresh_scene(&scene(&start))), listen(&scene(&start)));
    let (mut n, mut tries) = (0, 0);
    for seed in 0..4 {
        let (mut w, mut rng) = (start.clone(), Rng::new(seed + 11));
        for k in 0..30 {
            let (d, f) = search(band, Duration::from_secs(20), || {
                let d = one(&w, &t, &s, &mut rng);
                let sc = scene(&d.world);
                (d, Some(sc))
            });
            assert!(f.ok, "tirage {k} (graine {seed}) : {f:?} hors de {band:?}");
            n += 1;
            tries += f.tries;
            w = d.world;
        }
    }
    assert!(tries < 4 * n, "{tries} essais pour {n} tirages");
}

/// Un tirage doux n'ouvre pas la porte a un plus doux : la fourchette reste
/// celle du dernier son fait a la main, qu'on tire neuf ou autour du depart.
#[test]
fn a_quiet_roll_does_not_lower_the_next_one() {
    let eq = |a: &Snap, b: &Snap| same(a, b, &|_| false);
    let snap = |v: f64| Snap {
        vals: BTreeMap::from([(key::src(p::CUTOFF), v)]),
        ..Snap::default()
    };
    let mut h = rollall::History::default();
    let hand = Band {
        lo: -26.0,
        hi: -7.0,
    };
    for around in [false, true] {
        h.begin(snap(0.5), around, &eq);
        assert_eq!(h.band(hand), hand);
        h.done(snap(0.6));
        for k in 0..12 {
            let v = 0.6 + 0.01 * k as f64;
            h.begin(snap(v), around, &eq);
            let low = Band {
                lo: -30.0 - k as f64,
                hi: -7.0,
            };
            assert_eq!(h.band(low), hand, "tirage {k}");
            h.done(snap(v + 0.01));
        }
        // Un geste a la main : son niveau compte.
        let soft = Band {
            lo: -34.0,
            hi: -7.0,
        };
        h.begin(snap(0.1), around, &eq);
        assert_eq!(h.band(soft), soft);
        h = rollall::History::default();
    }
}

/// Sans l'oreille, les portees sures suffisent deja a la plupart des
/// tirages : elle n'a qu'un ou deux essais a faire.
#[test]
fn the_safe_ranges_alone_keep_most_rolls() {
    let (s, t) = (everything(), Track::default());
    let start = new_world();
    let band = Band::of(listen(&fresh_scene(&scene(&start))), listen(&scene(&start)));
    let mut rng = Rng::new(3);
    let mut w = start;
    let mut ok = 0;
    for _ in 0..80 {
        w = one(&w, &t, &s, &mut rng).world;
        ok += usize::from(band.miss(listen(&scene(&w))) <= 0.0);
    }
    assert!(ok >= 40, "{ok} sur 80");
}

/// Les niveaux, l'ampli, PLAY, le pad : ROLL ne les touche plus.
#[test]
fn everything_leaves_the_levels_alone() {
    let (s, t) = (everything(), Track::default());
    let w = new_world();
    let mut rng = Rng::new(5);
    for _ in 0..20 {
        let d = one(&w, &t, &s, &mut rng);
        for (k, _) in &d.plan.knobs {
            assert!(rollsafe::of_key(k, None).rolls(), "{k}");
        }
        assert!(!d.plan.knobs.is_empty());
    }
    // Coche a la main, Level se tire, dans une portee qui sonne.
    let mut t = Track::default();
    let k = key::src(p::LEVEL);
    t.knob_mut(&k).include = Some(true);
    for _ in 0..20 {
        let d = one(&w, &t, &s, &mut rng);
        let v = d.plan.knobs.iter().find(|x| x.0 == k).expect("Level").1;
        assert!((0.45..=0.85).contains(&v), "{v}");
    }
}

/// Le type du filtre tire sa coupure avec lui ; coupure verrouillee, un type
/// qui ferait taire le son n'est pas pris.
#[test]
fn the_cutoff_follows_the_filter_type() {
    let w = new_world();
    let s = everything();
    let (tk, ck) = (key::src(p::FILTER_TYPE), key::src(p::CUTOFF));
    let of = |d: &Draw, k: &str| d.world.knobs.iter().find(|c| c.key == k).unwrap().v;
    let ty = |d: &Draw| cp_source::enum_index(p::FILTER_TYPE, of(d, &tk)).unwrap();
    let mut rng = Rng::new(4);
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..200 {
        let d = one(&w, &Track::default(), &s, &mut rng);
        seen.insert(ty(&d));
        if let Some((lo, hi)) = rollsafe::cutoff(ty(&d)).span() {
            let v = of(&d, &ck);
            assert!(v >= lo - 1e-9 && v <= hi + 1e-9, "{} : {v}", ty(&d));
        }
    }
    assert_eq!(seen.len(), 6, "tous les types");
    let mut t = Track::default();
    t.knob_mut(&ck).lock = true;
    for _ in 0..200 {
        let d = one(&w, &t, &s, &mut rng);
        assert!(!matches!(ty(&d), 2 | 3), "la coupure est en haut");
    }
}

/// Une longue attaque voulue survit a Variation ; Fresh la ramene.
#[test]
fn a_hand_made_pad_keeps_its_attack_in_variation() {
    let mut w = new_world();
    let k = key::src(p::ATTACK);
    for c in w.knobs.iter_mut().filter(|c| c.key == k) {
        c.v = 0.6;
    }
    let t = Track::default();
    let mut s = everything();
    s.mode = Mode::Variation;
    s.intensity = 0.3;
    let mut rng = Rng::new(9);
    let at = |d: &Draw| d.plan.knobs.iter().find(|x| x.0 == k).unwrap().1;
    for _ in 0..30 {
        let v = at(&one(&w, &t, &s, &mut rng));
        assert!(v > 0.4 && v <= 0.6 + 1e-9, "{v}");
    }
    s.mode = Mode::Fresh;
    s.intensity = 1.0;
    let v = at(&one(&w, &t, &s, &mut rng));
    assert!(v < 0.3, "{v}");
}

/// Le depart : le meme son vingt tirages plus tard, et ce qui est verrouille
/// entre-temps garde sa valeur du moment.
#[test]
fn variation_turns_around_the_home() {
    let mut s = everything();
    s.mode = Mode::Variation;
    s.intensity = 0.2;
    let mut t = Track::default();
    let first = new_world();
    let vals = |w: &World| -> BTreeMap<String, f64> {
        w.knobs.iter().map(|c| (c.key.clone(), c.v)).collect()
    };
    let home = Snap {
        vals: vals(&first),
        model: crate::store::encode(&t),
        ..Snap::default()
    };
    let mut rng = Rng::new(21);
    let mut w = first.clone();
    for _ in 0..20 {
        let (w0, t0) = at_home(&w, &t, &s, &home, &|_| false);
        w = one(&w0, &t0, &s, &mut rng).world;
        for (a, b) in w.knobs.iter().zip(&first.knobs) {
            let room = b.safe.map_or(1.0, |(lo, hi)| (hi - lo).max(0.0));
            assert!(
                (a.v - b.v).abs() <= 0.1 * room.max(0.2) + 0.08,
                "{} : {} loin de {}",
                a.key,
                a.v,
                b.v
            );
        }
    }
    let k = key::src(p::CUTOFF);
    w.knobs.iter_mut().find(|c| c.key == k).unwrap().v = 0.44;
    t.knob_mut(&k).lock = true;
    let (w0, _) = at_home(&w, &t, &s, &home, &|_| false);
    assert_eq!(w0.knobs.iter().find(|c| c.key == k).unwrap().v, 0.44);
}

#[test]
fn a_touch_an_undo_or_a_link_is_a_new_home() {
    let mut t = Track::default();
    t.params.insert(
        "{A}#1".into(),
        PState {
            sel: true,
            base: 0.4,
            ..PState::default()
        },
    );
    let left = Snap {
        vals: [("src:13", 0.5), ("{B}#2", 0.3), ("seq:step:0:1", 1.0)]
            .map(|(k, v)| (k.to_string(), v))
            .into(),
        model: crate::store::encode(&t),
        ..Snap::default()
    };
    let loose = |k: &str| k.starts_with("{B}");
    let mut now = left.clone();
    assert!(same(&now, &left, &loose));
    // Un arrondi de relecture, un parametre qui bouge seul : pas un geste.
    now.vals.insert("src:13".into(), 0.5001);
    now.vals.insert("{B}#2".into(), 0.9);
    assert!(same(&now, &left, &loose));
    now.vals.insert("src:13".into(), 0.52);
    assert!(!same(&now, &left, &loose));
    // Un lien change ; un verrou, non.
    let mut now = left.clone();
    t.knob_mut("src:13").lock = true;
    now.model = crate::store::encode(&t);
    assert!(same(&now, &left, &loose));
    t.params.get_mut("{A}#1").unwrap().range = 0.2;
    now.model = crate::store::encode(&t);
    assert!(!same(&now, &left, &loose));
    // Un effet deplace.
    let mut now = left.clone();
    now.order = vec!["{A}".into()];
    assert!(!same(&now, &left, &loose));
}

/// Ses pistes d'aujourd'hui : un vieux tirage a mis les niveaux a zero, une
/// attaque de trois secondes, un pattern vide. Le tirage suivant s'entend.
#[test]
fn a_dead_track_comes_back() {
    let mut w = new_world();
    for c in &mut w.knobs {
        c.v = match key::parse(&c.key) {
            Some(key::Key::Src(p::LEVEL)) => 0.0,
            Some(key::Key::Src(i)) if i == layer_param(0, g::LEVEL) => 0.02,
            Some(key::Key::Src(p::ATTACK)) => 0.9,
            Some(key::Key::Src(p::AMP_DELAY)) => 0.8,
            _ => c.v,
        };
    }
    for q in w.lanes.iter_mut().filter(|q| q.l == seqclip::TRIG) {
        q.vals.fill(0.0);
    }
    let dead = scene(&w);
    let fresh = listen(&fresh_scene(&dead));
    assert!(Band::lost(fresh, listen(&dead)));
    let (s, t) = (everything(), Track::default());
    let up = rescue(&w, &t, &s);
    let db = listen(&scene(&up));
    assert!(!Band::lost(fresh, db), "{db} contre {fresh}");
    let band = Band::of(fresh, listen(&dead));
    let mut rng = Rng::new(2);
    let (_, f) = search(band, Duration::from_secs(20), || {
        let d = one(&up, &t, &s, &mut rng);
        let sc = scene(&d.world);
        (d, Some(sc))
    });
    assert!(f.ok, "{f:?}");
    // Un niveau verrouille reste, meme a zero : l'utilisateur l'a dit.
    let mut t = Track::default();
    let k = key::src(p::LEVEL);
    t.knob_mut(&k).lock = true;
    let up = rescue(&w, &t, &s);
    assert_eq!(up.knobs.iter().find(|c| c.key == k).unwrap().v, 0.0);
}

/// Un lien tire ne sort pas son bouton de sa portee sure.
#[test]
fn a_rolled_link_stays_in_the_safe_range() {
    let mk = "{S}#13";
    let mut w = World::default();
    let mut c = Cand::new(key::src(p::CUTOFF), 0.5, rollall::Law::Cont);
    c.mkey = Some(mk.into());
    w.knobs.push(c);
    w.sources = vec![ModSrc::seq(221)];
    let (lo, hi) = rollsafe::src(p::CUTOFF, None).span().unwrap();
    for (depth, center) in [(1.0, 0.0), (-1.0, 0.0), (0.8, 0.5), (-0.05, 0.0)] {
        let mut t = Track::default();
        let mut src = crate::model::Src::new(221, depth);
        src.pol = Some(if center == 0.0 {
            crate::slots::Pol::Uni
        } else {
            crate::slots::Pol::Bi
        });
        t.params.insert(
            mk.into(),
            PState {
                sel: true,
                base: 0.5,
                range: f64::abs(depth),
                inv: depth < 0.0,
                x: false,
                y: false,
                srcs: vec![src],
            },
        );
        rollmod::tame(&mut t, &BTreeMap::new(), &w, &[]);
        let q = &t.params[mk];
        let g = t.pad.gesture_range;
        for v in [0.0, 1.0] {
            let at = q.base + (v - center) * q.span_eff(0, g);
            assert!(
                at >= lo - 1e-9 && (at <= hi + 1e-9 || hi >= 1.0),
                "{depth} {center} : {at}"
            );
        }
        assert!(q.range > 0.01, "le lien vit encore : {depth}");
    }
}

/// La scene d'un tirage suit ses liens : une forme sur la coupure entre dans
/// la table du moteur ; un reglage mene joue autour de sa base.
#[test]
fn the_scene_plays_the_links_of_the_roll() {
    use crate::links::ChainFx;
    use crate::slots::{FxKind, shapes};
    let fx = |g: &str, k: FxKind, n: usize| ChainFx {
        guid: g.into(),
        name: g.into(),
        kind: Some(k),
        nparams: n,
    };
    let w = new_world();
    let now = scene(&w);
    let sine = cp_shape::Preset::Sine.shape();
    let player = Player {
        now: now.clone(),
        source: "{S}".into(),
        chain: Chain {
            fx: vec![
                fx("{L}", FxKind::Shapes, 400),
                fx("{S}", FxKind::Source, N_PARAMS),
            ],
        },
        ctx: Default::default(),
        shapes: [(1, sine)].into(),
        amp: None,
    };
    let mut t = Track::default();
    assert!(player.scene(&w, &t, &[], false).same(&now));
    let mk = format!("{{S}}#{}", p::CUTOFF);
    t.params.insert(
        mk,
        PState {
            sel: true,
            base: 0.6,
            srcs: vec![crate::model::Src::new(shapes::code(1), 0.3)],
            ..PState::default()
        },
    );
    let sc = player.scene(&World::default(), &t, &[], false);
    assert!(!sc.table.is_empty(), "la forme joue dans le moteur");
    assert_eq!(sc.vals[p::CUTOFF], 0.6);
    // Un pattern vide que ROLL ne tire pas : la petite phrase.
    let mut w = w;
    for q in w.lanes.iter_mut().filter(|q| q.l == seqclip::TRIG) {
        q.vals.fill(0.0);
    }
    assert!(player.scene(&w, &t, &[], false).seq.is_none());
    assert!(player.scene(&w, &t, &[], true).seq.is_some());
}

/// Un reglage de forme mene : sa forme se lit a sa base, et un tirage donne
/// a cette base la valeur tiree.
#[test]
fn a_led_shape_knob_rolls_its_base() {
    use crate::slots::shapes;
    use cp_shape::jsfx::Field;
    let mut sh = cp_shape::Preset::Sine.shape();
    sh.amount = 0.9;
    let pi = shapes::p(1, Field::Amount);
    let mk = crate::model::pkey("{L}", pi);
    let mut t = Track::default();
    t.params.insert(
        mk.clone(),
        PState {
            sel: true,
            base: shapes::norm(pi, 0.4),
            srcs: vec![crate::model::Src::new(shapes::code(2), 0.3)],
            ..PState::default()
        },
    );
    let at = shape_at_base(&t, "{L}", 1, &sh);
    assert!((at.amount - 0.4).abs() < 1e-6, "{}", at.amount);
    assert_eq!(shape_at_base(&Track::default(), "{L}", 1, &sh), sh);
    let mut w = World::default();
    for mut c in rollall::shape_cands(1, &at, 500.0) {
        if c.key == key::shape(1, rollall::ShapeK::Amount) {
            c.mkey = Some(mk.clone());
        }
        w.knobs.push(c);
    }
    w.shapes.push((1, at));
    let d = one(&w, &t, &everything(), &mut Rng::new(6));
    let drawn = d.world.shapes[0].1.amount;
    assert!((drawn - 0.4).abs() > 1e-3, "tire");
    assert!((d.t.params[&mk].base - shapes::norm(pi, drawn)).abs() < 1e-9);
}

/// L'histoire et le depart : il reste le meme de tirage en tirage, l'histoire
/// le garde ; un geste, une annulation, un clic le changent.
#[test]
fn the_history_keeps_the_home() {
    use crate::rollall::{HISTORY, History};
    let snap = |v: f64| Snap {
        vals: [("src:13".to_string(), v)].into(),
        ..Snap::default()
    };
    let eq = |a: &Snap, b: &Snap| same(a, b, &|_| false);
    let mut h = History::default();
    let mut now = snap(0.5);
    for k in 1..=9 {
        assert_eq!(h.begin(now, true, &eq), Some(snap(0.5)), "tirage {k}");
        now = snap(0.5 + k as f64 / 100.0);
        h.done(now.clone());
        assert!(h.entries.len() <= HISTORY);
        assert_eq!(h.entries[0].n, 0, "le depart ne part pas");
        assert_eq!(h.current().unwrap().n, k);
    }
    // Un geste : le son fait a la main entre dans l'histoire, et le depart.
    assert_eq!(h.begin(snap(0.2), true, &eq), Some(snap(0.2)));
    assert_eq!(h.current().unwrap().snap, snap(0.2));
    h.done(snap(0.3));
    // Annule : l'etat d'avant est retrouve, pas ajoute.
    let n = h.entries.len();
    assert_eq!(h.begin(snap(0.2), true, &eq), Some(snap(0.2)));
    h.done(snap(0.35));
    assert_eq!(h.entries.len(), n);
    // Un clic : ce tirage est le depart.
    let i = h.entries.len() - 1;
    h.pick(i);
    h.start_here();
    assert_eq!(h.begin(snap(0.35), true, &eq), Some(snap(0.35)));
    h.done(snap(0.4));
    // Corrige apres coup : ce n'est pas un geste.
    h.amend(snap(0.45));
    assert_eq!(h.begin(snap(0.45), true, &eq), Some(snap(0.35)));
    h.done(snap(0.5));
    // Fresh : pas de depart ; le son qu'il laisse est celui d'apres.
    assert_eq!(h.begin(snap(0.5), false, &eq), None);
    h.done(snap(0.9));
    assert_eq!(h.begin(snap(0.9), true, &eq), Some(snap(0.9)));
}

#[test]
fn the_watch_tells_a_dead_chain_from_a_stopped_song() {
    let run = |src: &dyn Fn(f64) -> f64, trk: &dyn Fn(f64) -> f64| {
        let mut w = Watch::default();
        for k in 0..600 {
            let t = k as f64 / 60.0;
            match w.tick(1.0 / 60.0, src(t), trk(t)) {
                Verdict::Wait => {}
                v => return (v, t),
            }
        }
        (Verdict::Wait, 10.0)
    };
    // La Source sonne, la piste non : perdue, en moins d'une seconde.
    let (v, t) = run(&|_| 0.3, &|_| 0.0);
    assert_eq!(v, Verdict::Lost);
    assert!(t < 1.0, "{t}");
    // Le son d'avant qui sonne encore ne la sauve pas.
    assert_eq!(
        run(&|_| 0.3, &|t| if t < 0.2 { 0.5 } else { 0.001 }).0,
        Verdict::Lost
    );
    assert_eq!(run(&|_| 0.3, &|_| 0.2).0, Verdict::Fine);
    // Rien ne joue : rien a dire.
    assert_eq!(run(&|_| 0.0, &|_| 0.0).0, Verdict::Fine);
}

/// Un effet hors de sa portee sure y revient ; un verrou l'en empeche.
#[test]
fn the_last_resort_for_effects() {
    let mut w = World::default();
    let c = |k: &str, v: f64, s: Safe| Cand::new(k, v, rollall::Law::Cont).with_safe(s);
    w.knobs = vec![
        c("{G}#0", 0.0, Safe::Never(0.7, 0.9)),
        c("{G}#1", 0.5, Safe::Range(0.3, 0.7)),
        c("{G}#2", 0.1, Safe::Never(0.7, 0.9)),
    ];
    let mut t = Track::default();
    t.knob_mut("{G}#2").lock = true;
    assert_eq!(rescue_fx(&w, &t), vec![("{G}#0".to_string(), 0.7)]);
}
