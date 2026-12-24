//! Les axes de modulation de ROLL sur chaque sorte de bouton : XY, MO, R,
//! N ; la portee, les verrous, la portee et le montant de chaque bouton,
//! Musical, les limites du Mod Mix et de CP Source, l'histoire, le pas
//! d'annulation, les reglages par defaut.

use super::*;
use crate::model::{Pad, pkey};
use crate::rollall::{
    Cand, History, Knob, Op, PadK, ShapeK, Snap, Sub, UNDO_ROLL, Undo, apply, one_step,
    shape_cands, src_law,
};
use crate::slots::bridge;
use crate::store;
use cp_shape::jsfx::Field;

const SRC: &str = "{S}";
const SEQ: &str = "{Q}";
const SHP: &str = "{H}";
const BRI: &str = "{B}";

/// PITCH de la premiere couche (sa cle ROLL) et son PITCH MOD (la cle du
/// modele).
fn pitch() -> (usize, usize) {
    let p = cp_source::layer_param(0, cp_source::g::PITCH);
    (p, cp_source::link_target(p))
}

/// Un bouton du systeme et le parametre qu'il mene.
fn knob(k: String, v: f64, law: Law, mkey: Option<String>) -> Cand {
    let mut c = Cand::new(k, v, law);
    c.mkey = mkey;
    c
}

/// Une piste de chaque sorte de bouton : six parametres d'effets suivis,
/// CP Source (filtre, hauteur, ampli, jeu), le sequenceur (SWING et un
/// bouton de la voie MOD A), deux formes (la premiere calee), deux macros,
/// un bouton du pad ; ses modulateurs : deux formes, VEL, SEQ A.
fn world() -> (World, Track, Vec<String>) {
    use cp_source::p;
    let mut t = Track::default();
    let pool: Vec<String> = (0..6).map(|i| pkey("{A}", i)).collect();
    for k in &pool {
        t.param_mut(k).sel = true;
    }
    let mut knobs = Vec::new();
    for k in &pool {
        knobs.push(Cand::new(k.clone(), 0.5, Law::Cont));
    }
    let (pi, pm) = pitch();
    for i in [p::CUTOFF, p::RESO, p::ATTACK, p::GLIDE] {
        knobs.push(knob(key::src(i), 0.5, src_law(i), Some(pkey(SRC, i))));
    }
    knobs.push(knob(key::src(pi), 0.5, src_law(pi), Some(pkey(SRC, pm))));
    knobs.push(knob(key::seq(4), 0.2, Law::Steps(101), Some(pkey(SEQ, 4))));
    let mod_a = 20 + 22 * 7 + 18;
    knobs.push(knob(
        key::seq(mod_a),
        0.3,
        Law::Steps(101),
        Some(pkey(SEQ, mod_a)),
    ));
    let synced = cp_shape::Preset::Sine.shape();
    let mut free = cp_shape::Preset::Triangle.shape();
    free.sync = None;
    for (n, sh) in [(1, &synced), (2, &free)] {
        for mut c in shape_cands(n, sh, 500.0) {
            let f = match key::parse(&c.key) {
                Some(key::Key::Shape(_, ShapeK::Speed)) => Some(Field::Rate),
                Some(key::Key::Shape(_, ShapeK::Amount)) => Some(Field::Amount),
                Some(key::Key::Shape(_, ShapeK::Smooth)) => Some(Field::Smooth),
                _ => Some(Field::Random),
            };
            c.mkey = f.map(|f| pkey(SHP, shapes::p(n, f)));
            knobs.push(c);
        }
    }
    for n in 1..=2u8 {
        knobs.push(knob(
            key::mac(n),
            0.3,
            Law::Cont,
            Some(pkey(BRI, bridge::MACRO_IN + n as usize - 1)),
        ));
    }
    knobs.push(Cand::new(key::pad(PadK::Smooth), 0.0, Law::Cont));
    let w = World {
        knobs,
        shapes: vec![(1, synced.clone()), (2, free.clone())],
        pad: Some(Pad::default()),
        chain: 1,
        sources: vec![
            ModSrc::shape(301, &synced),
            ModSrc::shape(302, &free),
            ModSrc::note(232),
            ModSrc::seq(221),
        ],
        ..World::default()
    };
    (w, t, pool)
}

/// Toute la portee, sans P ni les axes de la chaine.
fn all() -> Settings {
    let mut s = Settings::default();
    s.scope_all();
    s
}

fn read(_: &str) -> f64 {
    0.42
}

/// Les cles du modele des boutons du systeme.
fn new_keys(w: &World) -> Vec<String> {
    w.knobs
        .iter()
        .filter(|c| c.area != Area::Fx && c.default_in && !c.mute)
        .filter_map(|c| c.mkey.clone())
        .collect()
}

fn mkey_of(w: &World, k: &str) -> String {
    w.knobs
        .iter()
        .find(|c| c.key == k)
        .and_then(|c| c.mkey.clone())
        .unwrap()
}

// ---------------------------------------------------------------------------
// Les cibles
// ---------------------------------------------------------------------------

#[test]
fn every_kind_of_knob_is_a_target_but_the_pad() {
    let (w, t, _) = world();
    let tg = targets(&w, &t, &all());
    let areas: BTreeSet<Area> = tg.iter().map(|x| x.area).collect();
    assert_eq!(
        areas,
        [Area::Src, Area::Seq, Area::Shp, Area::Mac]
            .into_iter()
            .collect()
    );
    // Le pad ne se mene pas lui-meme ; une vitesse calee se tait (ses vieux
    // liens partent, aucun n'arrive).
    assert!(tg.iter().all(|x| !x.key.starts_with("pad:")));
    for x in &tg {
        assert_eq!(x.mute, x.key == key::shape(1, ShapeK::Speed), "{}", x.key);
    }
    assert!(tg.iter().any(|x| x.key == key::shape(2, ShapeK::Speed)));
    // PITCH se mene par son PITCH MOD, une hauteur de 96 demi-tons.
    let (pi, pm) = pitch();
    let p = tg.iter().find(|x| x.key == key::src(pi)).unwrap();
    assert_eq!(p.mkey, pkey(SRC, pm));
    assert_eq!(p.semis, Some(96.0));
    // Leur propre source.
    let own = |k: String| tg.iter().find(|x| x.key == k).unwrap().own;
    assert_eq!(own(key::shape(2, ShapeK::Amount)), Some(302));
    assert_eq!(own(key::mac(1)), Some(211));
    assert_eq!(own(key::seq(20 + 22 * 7 + 18)), Some(221));
    assert_eq!(own(key::seq(4)), None);
}

#[test]
fn the_scope_and_the_menu_choose_the_targets() {
    let (w, mut t, _) = world();
    // Par defaut : aucune zone hors des effets.
    assert!(targets(&w, &t, &Settings::default()).is_empty());
    // Une partie eteinte (AMP) : ses boutons ne sont pas pris.
    let mut s = all();
    s.toggle_sub(Sub::Amp);
    let tg = targets(&w, &t, &s);
    assert!(!tg.iter().any(|x| x.key == key::src(cp_source::p::ATTACK)));
    assert!(tg.iter().any(|x| x.key == key::src(cp_source::p::CUTOFF)));
    // Verrouille, sorti de ROLL, montant nul : pas pris.
    let mut s = crate::rollkind::RollSets::from(all());
    let cut = key::src(cp_source::p::CUTOFF);
    let reso = key::src(cp_source::p::RESO);
    let m1 = key::mac(1);
    apply(&Op::Lock(cut.clone()), &mut t, &mut s);
    apply(
        &Op::Include {
            key: reso.clone(),
            default_in: true,
        },
        &mut t,
        &mut s,
    );
    apply(
        &Op::Amount {
            key: m1.clone(),
            v: 0.0,
        },
        &mut t,
        &mut s,
    );
    let tg = targets(&w, &t, &s);
    for k in [&cut, &reso, &m1] {
        assert!(!tg.iter().any(|x| &x.key == k), "{k}");
    }
}

// ---------------------------------------------------------------------------
// XY
// ---------------------------------------------------------------------------

#[test]
fn xy_puts_each_kind_of_knob_on_the_pad() {
    let (w, mut t, pool) = world();
    let mut s = all();
    s.random_min = 50;
    s.random_max = 50;
    let before: Vec<PState> = pool.iter().map(|k| t.params[k].clone()).collect();
    let mut rng = Rng::new(4);
    let on = xy(&mut t, &w, &s, &Ctx::default(), &mut rng, &read);
    let live = targets(&w, &t, &s).iter().filter(|x| !x.mute).count();
    assert_eq!(on.len(), live);
    for k in new_keys(&w) {
        let p = &t.params[&k];
        assert!(p.pad_drives(), "{k}");
        assert!(p.x != p.y, "exclusif : {k}");
        assert_eq!(p.base, 0.42, "le son ne saute pas : {k}");
        assert!((0.0..=1.0).contains(&p.range));
    }
    // Les parametres d'effets : rien ici (leur XY d'avant, `roll::xy`).
    let after: Vec<PState> = pool.iter().map(|k| t.params[k].clone()).collect();
    assert_eq!(before, after);
    // Le pad ne mene pas ses propres boutons.
    assert!(t.params.keys().all(|k| !k.starts_with("pad")));
}

#[test]
fn xy_takes_parameters_tracked_and_lets_the_others_go() {
    let (w, mut t, _) = world();
    let s = all();
    let mut rng = Rng::new(8);
    for _ in 0..30 {
        let on = xy(&mut t, &w, &s, &Ctx::default(), &mut rng, &read);
        assert!((3..=8).contains(&on.len()), "{}", on.len());
        let n = new_keys(&w)
            .iter()
            .filter(|k| t.params.get(*k).is_some_and(|p| p.pad_drives()))
            .count();
        assert_eq!(n, on.len(), "les autres quittent le pad");
    }
    // Le nombre de ROLL borne.
    let mut s = all();
    s.count = 2;
    let on = xy(&mut t, &w, &s, &Ctx::default(), &mut rng, &read);
    assert!(on.len() <= 2);
}

#[test]
fn xy_keeps_away_from_led_locked_and_scoped_out_knobs() {
    let (w, mut t, _) = world();
    let mut s = all();
    s.random_min = 50;
    s.random_max = 50;
    let cut = mkey_of(&w, &key::src(cp_source::p::CUTOFF));
    let reso = mkey_of(&w, &key::src(cp_source::p::RESO));
    let m2 = mkey_of(&w, &key::mac(2));
    // Mene par une forme : pas pris.
    t.param_mut(&cut).sel = true;
    t.param_mut(&cut).srcs = vec![Src::new(302, 0.3)];
    // Verrouille sur le pad : il y reste, ses axes aussi.
    {
        let p = t.param_mut(&reso);
        p.sel = true;
        p.srcs.clear();
        (p.x, p.y) = (true, true);
    }
    t.knob_mut(&key::src(cp_source::p::RESO)).lock = true;
    // Les macros hors de la portee : la sienne reste sur le pad.
    s.set_area(Area::Mac, false);
    {
        let p = t.param_mut(&m2);
        p.sel = true;
        (p.x, p.y) = (true, true);
    }
    let before = t.params.clone();
    let mut rng = Rng::new(2);
    xy(&mut t, &w, &s, &Ctx::default(), &mut rng, &read);
    for k in [&cut, &reso, &m2] {
        assert_eq!(t.params[k], before[k], "{k}");
    }
}

#[test]
fn xy_range_stays_in_the_knob_range_and_amount() {
    let (w, mut t, _) = world();
    let mut s = all();
    s.random_min = 50;
    s.random_max = 50;
    for c in &w.knobs {
        let k = t.knob_mut(&c.key);
        k.lo = 0.2;
        k.hi = 0.6;
        k.amount = 0.5;
    }
    let mut rng = Rng::new(5);
    for _ in 0..20 {
        xy(&mut t, &w, &s, &Ctx::default(), &mut rng, &read);
        for k in new_keys(&w) {
            assert!(t.params[&k].range <= 0.2 + 1e-9, "{k}");
        }
    }
}

// ---------------------------------------------------------------------------
// MO
// ---------------------------------------------------------------------------

fn musical_mo() -> Settings {
    Settings {
        kind: RollKind::Musical,
        ..mo(Mode::Variation)
    }
}

fn mo(mode: Mode) -> Settings {
    Settings {
        mod_prob: 1.0,
        mode,
        intensity: 1.0,
        ..all()
    }
}

#[test]
fn mo_links_each_kind_of_knob_within_its_range_and_amount() {
    let (w, mut t, pool) = world();
    for c in &w.knobs {
        let k = t.knob_mut(&c.key);
        k.lo = 0.1;
        k.hi = 0.5;
        k.amount = 0.5;
    }
    let s = mo(Mode::Fresh);
    let mut rng = Rng::new(11);
    let out = mods(&mut t, &pool, &w, &s, &Ctx::default(), &mut rng, &read);
    assert!(!out.empty);
    let all_keys: Vec<String> = pool.iter().cloned().chain(new_keys(&w)).collect();
    assert_eq!(out.linked.len(), all_keys.len(), "Modulated 100 %");
    for k in &all_keys {
        let p = &t.params[k];
        assert!(p.sel && !p.srcs.is_empty(), "{k}");
        // La premiere profondeur est la portee : dans 0,4 x 0,5.
        assert!(p.span(0, 1.0).abs() <= 0.2 + 1e-9, "{k}");
        for l in p.srcs.iter().skip(1) {
            assert!(l.depth.abs() <= 0.2 + 1e-9, "{k}");
        }
        for l in &p.srcs {
            assert!(w.sources.iter().any(|m| m.slot == l.slot), "{k}");
        }
    }
    // Un bouton du systeme mene quitte le pad et part de sa valeur.
    for k in new_keys(&w) {
        let p = &t.params[&k];
        assert!(!p.x && !p.y, "{k}");
        assert_eq!(p.base, 0.42);
    }
    // Jamais sa propre source.
    let own = |k: String, slot: i32| {
        let mk = mkey_of(&w, &k);
        assert!(t.params[&mk].srcs.iter().all(|l| l.slot != slot), "{k}");
    };
    own(key::shape(2, ShapeK::Amount), 302);
    own(key::mac(1), 211);
    own(key::seq(20 + 22 * 7 + 18), 221);
    // Les sources posees, a allumer.
    assert!(
        out.slots
            .iter()
            .all(|s| w.sources.iter().any(|m| m.slot == *s))
    );
}

#[test]
fn mo_draws_notes_and_seq_only_when_their_area_is_in_scope() {
    let (w, mut t, pool) = world();
    let mut s = mo(Mode::Fresh);
    s.set_area(Area::Src, false);
    s.set_area(Area::Seq, false);
    let mut rng = Rng::new(3);
    for _ in 0..20 {
        mods(&mut t, &pool, &w, &s, &Ctx::default(), &mut rng, &read);
        for p in t.params.values() {
            for l in &p.srcs {
                assert!(shapes::slot(l.slot).is_some(), "{}", l.slot);
                for d in &l.dmods {
                    assert!(shapes::slot(d.slot).is_some());
                }
            }
        }
    }
    // Allumees, elles servent.
    let s = mo(Mode::Fresh);
    let mut seen = BTreeSet::new();
    for _ in 0..20 {
        mods(&mut t, &pool, &w, &s, &Ctx::default(), &mut rng, &read);
        seen.extend(
            t.params
                .values()
                .flat_map(|p| p.srcs.iter().map(|l| l.slot)),
        );
    }
    assert!(seen.contains(&232) && seen.contains(&221), "{seen:?}");
}

#[test]
fn mo_never_touches_a_locked_knob() {
    let (w, mut t, pool) = world();
    let cut = key::src(cp_source::p::CUTOFF);
    let mc = mkey_of(&w, &cut);
    let m1 = mkey_of(&w, &key::mac(1));
    // Verrouille avec un lien : il le garde ; verrouille sans lien : il
    // n'en recoit pas. Un parametre d'effet verrouille : hors du pool.
    t.param_mut(&mc).sel = true;
    t.param_mut(&mc).srcs = vec![Src::new(302, -0.25)];
    t.knob_mut(&cut).lock = true;
    t.knob_mut(&key::mac(1)).lock = true;
    t.knob_mut(&pool[0]).lock = true;
    t.param_mut(&pool[0]).srcs = vec![Src::new(301, 0.5)];
    let pool = crate::rollall::axis_pool(&pool, &t, &|_| crate::rollsafe::Safe::Free);
    let before = t.params.clone();
    let mut rng = Rng::new(6);
    for _ in 0..20 {
        mods(
            &mut t,
            &pool,
            &w,
            &mo(Mode::Fresh),
            &Ctx::default(),
            &mut rng,
            &read,
        );
        ranges(
            &mut t,
            &pool,
            &w,
            &mo(Mode::Fresh),
            &Ctx::default(),
            &mut rng,
        );
        invert(&mut t, &w, &mo(Mode::Fresh), &mut rng);
        xy(
            &mut t,
            &w,
            &mo(Mode::Fresh),
            &Ctx::default(),
            &mut rng,
            &read,
        );
    }
    assert_eq!(t.params[&mc], before[&mc]);
    assert!(!t.params.contains_key(&m1));
    let a0 = pkey("{A}", 0);
    assert_eq!(t.params[&a0], before[&a0]);
}

#[test]
fn mo_variation_rewires_a_part_fresh_all() {
    let (w, mut t, pool) = world();
    let mut s = mo(Mode::Variation);
    s.intensity = 0.0;
    let mut rng = Rng::new(1);
    let out = mods(&mut t, &pool, &w, &s, &Ctx::default(), &mut rng, &read);
    assert!(out.rolled.is_empty(), "intensite nulle : rien");
    s.intensity = 0.3;
    let mut n = 0;
    for _ in 0..40 {
        n += mods(&mut t, &pool, &w, &s, &Ctx::default(), &mut rng, &read)
            .rolled
            .len();
    }
    let total = 40 * (pool.len() + new_keys(&w).len());
    let part = n as f64 / total as f64;
    assert!((0.2..0.4).contains(&part), "{part}");
    let out = mods(
        &mut t,
        &pool,
        &w,
        &mo(Mode::Fresh),
        &Ctx::default(),
        &mut rng,
        &read,
    );
    // (Et la vitesse calee, dont les vieux liens partent.)
    assert_eq!(out.rolled.len(), pool.len() + new_keys(&w).len() + 1);
    // Le nombre de ROLL borne.
    let mut s = mo(Mode::Fresh);
    s.count = 4;
    let out = mods(&mut t, &pool, &w, &s, &Ctx::default(), &mut rng, &read);
    assert_eq!(out.rolled.len(), 4);
}

#[test]
fn mo_without_modulator_says_so_and_unlinks() {
    let (mut w, mut t, pool) = world();
    w.sources.clear();
    w.shapes.clear();
    let mc = mkey_of(&w, &key::src(cp_source::p::CUTOFF));
    // Lie a la main (le lacher pose un reglage sans le pad).
    {
        let p = t.param_mut(&mc);
        p.sel = true;
        (p.x, p.y) = (false, false);
        p.srcs = vec![Src::new(302, 0.5)];
    }
    let mut rng = Rng::new(1);
    let out = mods(
        &mut t,
        &pool,
        &w,
        &mo(Mode::Fresh),
        &Ctx::default(),
        &mut rng,
        &read,
    );
    assert!(out.empty && out.linked.is_empty());
    assert!(t.params[&mc].srcs.is_empty() && !t.params[&mc].sel);
    // Une piste sans forme en recoit une si les formes sont dans la portee.
    assert!(wants_shape(&w, &mo(Mode::Fresh)));
    let mut s = mo(Mode::Fresh);
    s.set_area(Area::Shp, false);
    assert!(!wants_shape(&w, &s));
    s.set_area(Area::Shp, true);
    s.mod_prob = 0.0;
    assert!(!wants_shape(&w, &s));
    let (w2, _, _) = world();
    assert!(!wants_shape(&w2, &mo(Mode::Fresh)));
}

#[test]
fn mo_keeps_to_the_mod_mix_and_the_source_limits() {
    let (mut w, mut t, pool) = world();
    // Quarante reglages de CP Source de plus, que des formes : au plus 32
    // routes internes.
    for i in 40..80 {
        w.knobs
            .push(knob(key::src(i), 0.5, Law::Cont, Some(pkey(SRC, 1000 + i))));
    }
    w.sources.retain(|m| m.kind == SrcKind::Shape);
    let mut rng = Rng::new(21);
    for _ in 0..30 {
        mods(
            &mut t,
            &pool,
            &w,
            &mo(Mode::Fresh),
            &Ctx::default(),
            &mut rng,
            &read,
        );
        let b = budget(&t, Some(SRC));
        let used = 32 - b.routes;
        assert!(used <= 32);
        let tracked = t.params.values().filter(|p| p.sel);
        assert!(tracked.clone().filter(|p| wants_bus(p)).count() <= mix::BUSES);
        assert!(t.depth_voices() <= mix::VOICES);
        for p in tracked {
            assert!(p.srcs.len() <= MAX_SOURCES);
        }
        // Le compte des routes internes, a la main.
        let n: usize = t
            .params
            .iter()
            .filter(|(k, p)| p.sel && k.starts_with(SRC))
            .map(|(_, p)| p.srcs.iter().map(shape_links).sum::<usize>())
            .sum();
        assert!(n <= cp_source::modu::ROUTES, "{n}");
    }
    // Une piste deja pleine : ni deuxieme lien ni lien sur lien.
    let (w, mut t, pool) = world();
    for i in 0..mix::BUSES {
        let p = t.param_mut(&pkey("{Z}", i));
        p.sel = true;
        p.srcs = vec![Src::new(301, 0.2), Src::new(302, 0.2)];
    }
    for i in 0..mix::VOICES {
        let p = t.param_mut(&pkey("{Z}", i));
        p.srcs[0].dmods.push(Src::new(302, 0.1));
    }
    let mut rng = Rng::new(4);
    for _ in 0..20 {
        mods(
            &mut t,
            &pool,
            &w,
            &mo(Mode::Fresh),
            &Ctx::default(),
            &mut rng,
            &read,
        );
        for (k, p) in &t.params {
            if !k.starts_with("{Z}") {
                assert!(p.srcs.len() <= 1, "{k}");
                assert!(p.srcs.iter().all(|l| l.dmods.is_empty()), "{k}");
            }
        }
    }
}

#[test]
fn mo_sometimes_adds_a_second_link_and_a_depth_modulation() {
    let (w, mut t, pool) = world();
    let mut rng = Rng::new(13);
    let (mut two, mut dm) = (false, false);
    for _ in 0..40 {
        let mut t2 = t.clone();
        mods(
            &mut t2,
            &pool,
            &w,
            &mo(Mode::Fresh),
            &Ctx::default(),
            &mut rng,
            &read,
        );
        two |= t2.params.values().any(|p| p.srcs.len() == 2);
        dm |= t2
            .params
            .values()
            .any(|p| p.srcs.iter().any(|l| !l.dmods.is_empty()));
        t = t2;
    }
    assert!(two && dm);
}

// ---------------------------------------------------------------------------
// Musical
// ---------------------------------------------------------------------------

#[test]
fn musical_snaps_pitch_depths_to_the_scale() {
    let (w, mut t, pool) = world();
    let (pi, _) = pitch();
    let mp = mkey_of(&w, &key::src(pi));
    let major = [2, 4, 5, 7, 9, 11, 12];
    let mut rng = Rng::new(17);
    // D'office, aucune forme ne mene une hauteur ; choisie a la main, si.
    assert!(
        !targets(&w, &t, &musical_mo())
            .iter()
            .any(|x| x.semis.is_some())
    );
    t.knob_mut(&key::src(pi)).include = Some(true);
    let mut seen = BTreeSet::new();
    for _ in 0..60 {
        mods(
            &mut t,
            &pool,
            &w,
            &musical_mo(),
            &Ctx::default(),
            &mut rng,
            &read,
        );
        let p = &t.params[&mp];
        let st = p.range * 96.0;
        let r = st.round();
        assert!((st - r).abs() < 1e-6, "{st}");
        assert!(major.contains(&(r as i32)), "{r}");
        seen.insert(r as i32);
        // UNI : la hauteur part de la base, sur un degre.
        let l = &p.srcs[0];
        let nat = w.sources.iter().find(|m| m.slot == l.slot).unwrap().center;
        assert_eq!(l.pol.map_or(nat, |p| p.center()), 0.0);
        // Musical : un lien, calee sur le tempo (la forme calee, SEQ A).
        assert_eq!(p.srcs.len(), 1);
        assert!([301, 221].contains(&l.slot), "{}", l.slot);
    }
    assert!(seen.len() >= 4, "{seen:?}");
    // R aussi, et la gamme du sequenceur (une pentatonique mineure).
    let ctx = Ctx {
        degrees: vec![0, 3, 5, 7, 10],
        ..Ctx::default()
    };
    for _ in 0..40 {
        ranges(&mut t, &pool, &w, &musical_mo(), &ctx, &mut rng);
        let st = (t.params[&mp].range * 96.0).round() as i32;
        assert!([3, 5, 7, 10, 12].contains(&st), "{st}");
    }
    // Une portee plus etroite que l'octave : les degres dedans.
    assert_eq!(
        snap_depth(1.0, 96.0, 5.5 / 96.0, &Ctx::default()),
        5.0 / 96.0
    );
    assert_eq!(snap_depth(0.0, 96.0, 1.0, &Ctx::default()), 2.0 / 96.0);
    // Plus etroite que le premier degre : il reste.
    assert_eq!(snap_depth(0.5, 96.0, 0.001, &Ctx::default()), 2.0 / 96.0);
    // La transposition (48 demi-tons) et une note (127).
    assert_eq!(snap_depth(1.0, 48.0, 1.0, &Ctx::default()), 12.0 / 48.0);
    // Hors de Musical, rien ne se cale.
    let k = Knob::default();
    let mut rng = Rng::new(2);
    let d = depth(
        &k,
        &mo(Mode::Fresh),
        Some(96.0),
        1.0,
        &Ctx::default(),
        &mut rng,
    );
    assert!(((d * 96.0) - (d * 96.0).round()).abs() > 1e-6);
}

// ---------------------------------------------------------------------------
// R et N
// ---------------------------------------------------------------------------

#[test]
fn r_rolls_link_depths_and_polarities_by_mode() {
    let (w, mut t, pool) = world();
    let mc = mkey_of(&w, &key::src(cp_source::p::CUTOFF));
    let mut l1 = Src::new(302, -0.3);
    l1.dmods.push(Src::new(301, 0.25));
    {
        let p = t.param_mut(&mc);
        p.sel = true;
        p.range = 0.5;
        p.srcs = vec![Src::new(301, 0.5), l1];
        p.srcs[0].pol = Some(Pol::Uni);
    }
    let mut rng = Rng::new(9);
    // Variation : les profondeurs changent, signes et polarites restent.
    let s = all();
    ranges(&mut t, &pool, &w, &s, &Ctx::default(), &mut rng);
    let p = &t.params[&mc];
    assert_ne!(p.srcs[1].depth, -0.3);
    assert!(p.srcs[1].depth < 0.0);
    assert_ne!(p.srcs[1].dmods[0].depth, 0.25);
    assert!(p.srcs[1].dmods[0].depth > 0.0);
    assert_eq!(p.srcs[0].pol, Some(Pol::Uni));
    assert_eq!(p.srcs[1].pol, None);
    // Fresh : les polarites aussi.
    let mut s = all();
    s.mode = Mode::Fresh;
    let mut pols = BTreeSet::new();
    for _ in 0..20 {
        ranges(&mut t, &pool, &w, &s, &Ctx::default(), &mut rng);
        let p = &t.params[&mc];
        pols.insert(format!("{:?}{:?}", p.srcs[0].pol, p.srcs[1].pol));
    }
    assert!(pols.len() >= 3, "{pols:?}");
}

#[test]
fn n_flips_the_tracked_system_knobs() {
    let (w, mut t, _) = world();
    let s = all();
    let mc = mkey_of(&w, &key::mac(2));
    t.param_mut(&mc).sel = true;
    let mut rng = Rng::new(3);
    let mut seen = BTreeSet::new();
    for _ in 0..20 {
        invert(&mut t, &w, &s, &mut rng);
        seen.insert(t.params[&mc].inv);
    }
    assert_eq!(seen.len(), 2);
    // Un bouton qui n'est pas suivi : rien.
    assert!(!t.params.contains_key(&mkey_of(&w, &key::mac(1))));
}

// ---------------------------------------------------------------------------
// Les reglages par defaut, les projets d'avant
// ---------------------------------------------------------------------------

#[test]
fn default_settings_leave_the_new_knobs_and_the_old_law() {
    let (w, mut t, pool) = world();
    let mc = mkey_of(&w, &key::src(cp_source::p::CUTOFF));
    {
        let p = t.param_mut(&mc);
        p.sel = true;
        (p.x, p.y) = (true, false);
    }
    t.param_mut(&pool[1]).srcs = vec![Src::new(301, 0.5)];
    let s = Settings::default();
    let before = t.clone();
    let ctx = Ctx::default();
    let mut rng = Rng::new(31);
    // Les axes de modulation sur les boutons du systeme : rien (aucune
    // zone allumee) ; MO est desarme et « Modulated » a 0.
    xy(&mut t, &w, &s, &ctx, &mut rng, &read);
    invert(&mut t, &w, &s, &mut rng);
    assert_eq!(
        mods(&mut t, &pool, &w, &s, &ctx, &mut rng, &read),
        Mo::default()
    );
    assert_eq!(t, before);
    // R : les parametres d'effets recoivent exactement la loi d'avant.
    let mut old = t.clone();
    let mut r1 = Rng::new(77);
    let mut r2 = Rng::new(77);
    crate::roll::ranges(&mut old, &pool, &s, &mut r1);
    ranges(&mut t, &pool, &w, &s, &ctx, &mut r2);
    assert_eq!(t, old);
    // Un projet d'avant (sans ligne `rk`) se relit tel quel.
    let back = store::decode(&store::encode(&before)).unwrap();
    assert!(back.rk.is_empty());
    assert_eq!(back.params, before.params);
}

// ---------------------------------------------------------------------------
// L'histoire, le pas d'annulation
// ---------------------------------------------------------------------------

#[test]
fn the_history_brings_back_links_dmods_and_the_pad() {
    let (w, mut t, pool) = world();
    // L'etat de chaque sorte : un lien sur CP Source (UNI, contourne), un
    // lien sur un lien, la macro sur le pad, un axe du pad mene.
    let mc = mkey_of(&w, &key::src(cp_source::p::CUTOFF));
    let mut l = Src::new(301, 0.5);
    l.pol = Some(Pol::Uni);
    l.dmods.push(Src::new(302, -0.25));
    {
        let p = t.param_mut(&mc);
        p.sel = true;
        p.base = 0.3;
        p.range = 0.5;
        p.srcs = vec![l, Src::new(232, 0.125)];
        p.srcs[1].off = true;
    }
    let m2 = mkey_of(&w, &key::mac(2));
    {
        let p = t.param_mut(&m2);
        p.sel = true;
        (p.x, p.y) = (false, true);
        p.range = 0.375;
    }
    t.pad.src_x = 302;
    let snap = |t: &Track| Snap {
        model: store::encode(t),
        ..Snap::default()
    };
    let first = snap(&t);
    let mut h = History::default();
    let mut rng = Rng::new(12);
    let s = mo(Mode::Fresh);
    mods(&mut t, &pool, &w, &s, &Ctx::default(), &mut rng, &read);
    xy(&mut t, &w, &s, &Ctx::default(), &mut rng, &read);
    h.push(Some(first.clone()), snap(&t));
    assert_ne!(
        t.params[&mc],
        store::decode(&first.model).unwrap().params[&mc]
    );
    // Revenir au premier : ses liens, ses liens sur liens, le pad.
    let back = store::decode(&h.pick(0).unwrap().model).unwrap();
    let orig = store::decode(&first.model).unwrap();
    assert_eq!(back.params[&mc], orig.params[&mc]);
    assert_eq!(back.params[&mc].srcs[0].dmods[0].slot, 302);
    assert_eq!(back.params[&mc].srcs[0].pol, Some(Pol::Uni));
    assert!(back.params[&mc].srcs[1].off);
    assert_eq!(back.params[&m2], orig.params[&m2]);
    assert!(back.params[&m2].pad_drives() && back.params[&m2].y);
    assert_eq!(back.pad.src_x, 302);
}

#[derive(Default)]
struct Steps {
    open: usize,
    labels: Vec<String>,
}

impl Undo for Steps {
    fn undo_begin(&mut self) {
        self.open += 1;
    }
    fn undo_end(&mut self, label: &str) {
        self.labels.push(label.to_string());
    }
}

#[test]
fn a_whole_modulation_roll_is_one_undo_step() {
    let (w, mut t, pool) = world();
    let mut u = Steps::default();
    let s = mo(Mode::Fresh);
    let mut rng = Rng::new(5);
    one_step(&mut u, UNDO_ROLL, |_| {
        mods(&mut t, &pool, &w, &s, &Ctx::default(), &mut rng, &read);
        xy(&mut t, &w, &s, &Ctx::default(), &mut rng, &read);
        invert(&mut t, &w, &s, &mut rng);
        ranges(&mut t, &pool, &w, &s, &Ctx::default(), &mut rng);
    });
    assert_eq!(u.open, 1);
    assert_eq!(u.labels, vec![UNDO_ROLL.to_string()]);
}

// ---------------------------------------------------------------------------
// Les formes : retaillees et reliees dans le meme tirage
// ---------------------------------------------------------------------------

#[test]
fn a_roll_reshapes_a_shape_and_rewires_it() {
    let (w, mut t, pool) = world();
    let mut s = mo(Mode::Fresh);
    s.count = 0;
    let mut rng = Rng::new(3);
    let plan = crate::rollall::plan(&w, &t, &s, &Ctx::default(), &mut rng, false);
    assert!(
        plan.shapes.iter().any(|(n, _)| *n == 2),
        "la forme 2 retaillee"
    );
    mods(&mut t, &pool, &w, &s, &Ctx::default(), &mut rng, &read);
    let fed: BTreeSet<i32> = t
        .params
        .values()
        .flat_map(|p| p.srcs.iter().map(|l| l.slot))
        .collect();
    assert!(fed.contains(&302), "et reliee : {fed:?}");
    // Ses propres reglages ne la recoivent jamais ; ceux de l'autre, si.
    let rate2 = mkey_of(&w, &key::shape(2, ShapeK::Speed));
    assert!(t.params[&rate2].srcs.iter().all(|l| l.slot != 302));
}

// ---------------------------------------------------------------------------
// Le geste a la main
// ---------------------------------------------------------------------------

#[test]
fn a_hand_gesture_on_links_is_seen_a_base_is_not() {
    let (w, mut t, _) = world();
    let mc = mkey_of(&w, &key::src(cp_source::p::CUTOFF));
    let before = t.params.clone();
    // Une base tournee : pas un geste de modulation.
    t.param_mut(&pkey("{A}", 0)).base = 0.9;
    // Un parametre lu mais pas suivi : rien.
    t.param_mut(&pkey("{A}", 99));
    assert!(mod_changed(&before, &t.params).is_empty());
    // Un lien pose, sa polarite, un lien sur ce lien, un axe du pad.
    t.param_mut(&mc).add_source(301).unwrap();
    assert_eq!(mod_changed(&before, &t.params), vec![mc.clone()]);
    let b2 = t.params.clone();
    t.param_mut(&mc).srcs[0].toggle_pol(0.5);
    assert_eq!(mod_changed(&b2, &t.params), vec![mc.clone()]);
    let b3 = t.params.clone();
    t.param_mut(&mc).srcs[0].dmods.push(Src::new(302, 0.25));
    assert_eq!(mod_changed(&b3, &t.params), vec![mc.clone()]);
    let b4 = t.params.clone();
    t.param_mut(&pkey("{A}", 2)).x = false;
    assert_eq!(mod_changed(&b4, &t.params), vec![pkey("{A}", 2)]);
    // Retire : vu aussi.
    let b5 = t.params.clone();
    t.param_mut(&mc).srcs.clear();
    t.param_mut(&mc).sel = false;
    assert_eq!(mod_changed(&b5, &t.params), vec![mc]);
}

/// R a 0-0 (sa pastille tiree tout a gauche) relie sans rien faire bouger :
/// c'est permis, et la pastille le dit (`Settings::idle`). Au-dessus, chaque
/// bouton relie bouge.
#[test]
fn a_zero_range_links_nothing_that_moves_and_says_so() {
    let mut s = all();
    s.mode = Mode::Fresh;
    s.armed = [true; 8];
    s.mod_prob = 0.71;
    (s.range_min, s.range_max) = (0.0, 0.0);
    let run = |s: &Settings, seed: u64| {
        let (w, mut t, pool) = world();
        let mut rng = Rng::new(seed);
        let c = Ctx::default();
        mods(&mut t, &pool, &w, s, &c, &mut rng, &read);
        xy(&mut t, &w, s, &c, &mut rng, &read);
        ranges(&mut t, &pool, &w, s, &c, &mut rng);
        let on: Vec<PState> = t.params.values().filter(|p| p.sel).cloned().collect();
        let pad = on.iter().filter(|p| p.srcs.is_empty() && (p.x || p.y));
        let led = on.iter().filter(|p| !p.srcs.is_empty());
        (pad.count(), led.count(), on)
    };
    // Des liens, tous nuls : c'est ce que R a 0 demande.
    let (pad, led, on) = run(&s, 3);
    assert!(pad > 0 && led > 0);
    assert!(on.iter().all(|p| p.range == 0.0));
    use crate::roll::Axis;
    assert!(s.idle(Axis::Ranges) && !s.idle(Axis::Mods) && !s.idle(Axis::Bases));
    s.set_dial(Axis::Ranges, 0.2, 1.0);
    assert!(!s.idle(Axis::Ranges));
    let (mut pads, mut leds) = (0, 0);
    for seed in 0..60 {
        let (pad, led, on) = run(&s, seed);
        (pads, leds) = (pads + pad, leds + led);
        for p in &on {
            assert!(p.range > 0.0, "{}", p.range);
        }
    }
    assert!(pads > 60 && leds > 60, "{pads} {leds}");
    // Les pastilles descendent jusqu'a zero ; eteintes, rien a signaler.
    s.set_dial(Axis::Ranges, 0.0, 0.0);
    s.set_dial(Axis::Mods, 0.0, 0.0);
    assert_eq!((s.range_max, s.mod_prob), (0.0, 0.0));
    assert!(s.idle(Axis::Ranges) && s.idle(Axis::Mods));
    s.arm(Axis::Ranges, false);
    assert!(!s.idle(Axis::Ranges));
}
