//! Les tests du modele, du coureur, des presets, de l'edition, du texte.
//! L'exactitude du JSFX contre le coureur : `tests/jsfx_exact.rs`.

use std::f64::consts::PI;

use crate::edit::{CHROMATIC, MAJOR, MINOR, mask_of};
use crate::jsfx::{self, Field};
use crate::mailbox;
use crate::model::{Draw, HASH_P, eval};
use crate::*;

const SR: f64 = 48000.0;

fn near(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

fn clock(playing: bool, beat: f64) -> Clock {
    Clock {
        srate: SR,
        tempo: 120.0,
        bar: 4.0,
        playing,
        beat,
    }
}

/// Un coureur qui avance `n` echantillons par blocs de `block`, transport
/// a l'arret ; rend la sortie.
fn run_stopped(r: &mut Runner, n: u32, block: u32) -> f64 {
    let mut left = n;
    while left > 0 {
        let k = left.min(block);
        r.block(&clock(false, 0.0), k, &[]);
        left -= k;
    }
    r.output()
}

// ---------------------------------------------------------------------------
// Les segments
// ---------------------------------------------------------------------------

#[test]
fn every_curve_goes_from_0_to_1_and_never_turns_back() {
    for k in [
        -32.0, -11.5, -5.0, -1.8, -0.0005, 0.0, 0.0005, 0.3, 1.8, 7.0, 32.0,
    ] {
        let s = Seg::Curve(k);
        assert_eq!(s.f(0.0), 0.0, "k {k}");
        assert!(near(s.f(1.0), 1.0, 1e-12), "k {k}");
        let mut prev = 0.0;
        for i in 1..=1000 {
            let v = s.f(i as f64 / 1000.0);
            assert!(v >= prev, "k {k} t {i} : {v} < {prev}");
            prev = v;
        }
    }
    for u in [-1.0, -0.5, 0.0, 0.25, 1.0] {
        let s = Seg::Sine(u);
        assert!(
            near(s.f(0.0), 0.0, 1e-12) && near(s.f(1.0), 1.0, 1e-12),
            "u {u}"
        );
        let mut prev = 0.0;
        for i in 1..=1000 {
            let v = s.f(i as f64 / 1000.0);
            assert!(v >= prev - 1e-15, "u {u}");
            prev = v;
        }
    }
    // La tension negative part vite (au quart du temps, plus du quart du
    // chemin), comme l'arc u = -1.
    assert!(Seg::Curve(-4.0).f(0.25) > 0.5);
    assert!(Seg::Curve(4.0).f(0.25) < 0.1);
    assert!(Seg::Sine(-1.0).f(0.25) > 0.25 && Seg::Sine(1.0).f(0.25) < 0.25);
    assert!(near(Seg::Sine(0.0).f(0.5), 0.5, 1e-12));
}

#[test]
fn the_inverse_finds_back_the_time() {
    for s in [
        Seg::Curve(-11.5),
        Seg::Curve(-2.0),
        Seg::LINE,
        Seg::Curve(3.0),
        Seg::Sine(-1.0),
        Seg::Sine(0.0),
        Seg::Sine(0.6),
    ] {
        // Un arc de sinus finit a plat : son inverse y est mal conditionne
        // (l'ecart en t, pas en valeur).
        let tol = if matches!(s, Seg::Sine(_)) {
            1e-7
        } else {
            1e-9
        };
        for i in 0..=20 {
            let t = i as f64 / 20.0;
            let back = s.inv(s.f(t)).unwrap();
            assert!(near(back, t, tol), "{s:?} t {t} -> {back}");
            assert!(near(s.f(back), s.f(t), 1e-12));
        }
    }
    assert_eq!(Seg::Step.inv(0.5), None);
}

#[test]
fn a_cut_curve_is_the_same_curve() {
    // Le morceau [a, 1] d'une courbe k est la courbe k (1 - a), remise de 0
    // a 1 : la decoupe est exacte.
    for k in [-9.0, -2.0, 0.7, 5.0] {
        for a in [0.1, 0.37, 0.8] {
            let (s0, s1) = Seg::Curve(k).split(a);
            let fa = Seg::Curve(k).f(a);
            for i in 0..=10 {
                let t = i as f64 / 10.0;
                let whole = Seg::Curve(k).f(a + (1.0 - a) * t);
                let part = fa + (1.0 - fa) * s1.f(t);
                assert!(near(whole, part, 1e-12), "k {k} a {a} t {t}");
                let whole0 = Seg::Curve(k).f(a * t);
                assert!(near(whole0, fa * s0.f(t), 1e-12));
            }
        }
    }
}

// ---------------------------------------------------------------------------
// La forme
// ---------------------------------------------------------------------------

#[test]
fn the_sine_preset_is_a_true_sine() {
    let s = Preset::Sine.shape();
    let mut worst: f64 = 0.0;
    for i in 0..=4000 {
        let x = i as f64 / 4000.0;
        let want = 0.5 + 0.5 * (2.0 * PI * x).sin();
        worst = worst.max((s.value_at(x) - want).abs());
    }
    assert!(worst < 1e-12, "ecart {worst}");
}

#[test]
fn the_classics_have_their_shape() {
    let v = |p: Preset, x: f64| p.shape().value_at(x);
    // Triangle : 0,5 -> 1 -> 0 -> 0,5 (la maquette).
    assert!(near(v(Preset::Triangle, 0.25), 1.0, 1e-12));
    assert!(near(v(Preset::Triangle, 0.5), 0.5, 1e-12));
    assert!(near(v(Preset::Triangle, 0.75), 0.0, 1e-12));
    // Saw descend, Ramp monte.
    assert!(near(v(Preset::Saw, 0.3), 0.7, 1e-12));
    assert!(near(v(Preset::Ramp, 0.3), 0.3, 1e-12));
    // Square : 1 puis 0, le front a 0,5.
    assert_eq!(v(Preset::Square, 0.499), 1.0);
    assert_eq!(v(Preset::Square, 0.5), 0.0);
    // Trance gate : 16 marches de la maquette.
    let pat = [
        1., 0., 1., 1., 0., 1., 0., 1., 1., 0., 1., 1., 0., 1., 1., 0.,
    ];
    for (i, &b) in pat.iter().enumerate() {
        assert_eq!(v(Preset::TranceGate, (i as f64 + 0.5) / 16.0), b, "pas {i}");
    }
    // L'ADSR : 0, crete a 0,12, palier 0,6 au point SUSTAIN (0,4), 0 au bout.
    let adsr = Preset::Adsr.shape();
    assert_eq!(adsr.mode, Mode::Sustain);
    assert_eq!(adsr.sus, 2);
    assert!(near(adsr.sus_x(), 0.4, 0.0));
    assert!(near(adsr.value_at(0.12), 1.0, 1e-12));
    assert!(near(adsr.value_at(0.4), 0.6, 1e-12));
    assert!(near(adsr.value_at(1.0), 0.0, 1e-12));
    // Pluck : crete tres tot, Swell : monte lentement puis tient.
    assert!(near(v(Preset::Pluck, 0.03), 1.0, 1e-12));
    assert!(v(Preset::Swell, 0.375) < 0.25);
    assert_eq!(v(Preset::Swell, 0.9), 1.0);
}

#[test]
fn every_preset_is_valid_and_named_once() {
    let mut names = Vec::new();
    for p in Preset::ALL {
        let mut s = p.shape();
        let before = s.clone();
        s.validate();
        assert_eq!(s, before, "{} n'etait pas valide", p.name());
        assert_eq!(Preset::from_name(p.name()), Some(p));
        assert!(!names.contains(&p.name()));
        names.push(p.name());
        assert_eq!(s.mode, p.mode());
        // Une enveloppe est unipolaire, une boucle est calee sur la mesure.
        if !p.mode().loops() {
            assert!(!s.bipolar && s.sync.is_none(), "{}", p.name());
        } else {
            assert_eq!(s.sync, Some(Div::BAR), "{}", p.name());
        }
    }
    assert_eq!(names.len(), 12);
    // Un preset pose garde la vitesse, la polarite, amount, la graine.
    let mut s = Preset::Sine.shape();
    s.hz = 3.0;
    s.bipolar = false;
    s.amount = 0.4;
    s.seed = 77;
    s.sync = None;
    Preset::Adsr.apply(&mut s);
    assert_eq!(
        (s.hz, s.bipolar, s.amount, s.seed, s.sync),
        (3.0, false, 0.4, 77, None)
    );
    assert_eq!((s.mode, s.sus, s.len()), (Mode::Sustain, 2, 4));
    // D'une boucle a une enveloppe : unipolaire, a sa duree a elle ; d'une
    // enveloppe a une autre, la duree reglee reste ; de retour a une boucle,
    // la mesure.
    let mut s = Preset::Sine.shape();
    s.amount = 0.4;
    assert!(s.bipolar && s.sync.is_some());
    Preset::Adsr.apply(&mut s);
    assert_eq!((s.bipolar, s.sync, s.ms), (false, None, 1000.0));
    assert_eq!((s.amount, s.value_at(0.0)), (0.4, 0.0));
    s.ms = 80.0;
    s.bipolar = true;
    Preset::Pluck.apply(&mut s);
    assert_eq!((s.bipolar, s.sync, s.ms), (false, None, 80.0));
    Preset::Triangle.apply(&mut s);
    assert_eq!((s.bipolar, s.sync), (true, Some(Div::BAR)));
    // D'une boucle a une autre, rien ne bouge.
    s.bipolar = false;
    s.sync = None;
    Preset::Saw.apply(&mut s);
    assert_eq!((s.bipolar, s.sync), (false, None));
}

#[test]
fn a_shape_is_brought_back_to_what_it_can_be() {
    let mut s = Shape::from_points(&[
        Point::curve(0.2, 1.5, 99.0),
        Point::sine(0.9, -0.2, 7.0),
        Point::line(0.5, f64::NAN),
        Point::new(1.3, 0.4, Seg::Step),
    ]);
    let p = s.points();
    assert_eq!(p.len(), 4);
    assert_eq!((p[0].x, p[0].y, p[0].seg), (0.0, 1.0, Seg::Curve(K_MAX_T)));
    assert_eq!((p[1].x, p[1].y, p[1].seg), (0.9, 0.0, Seg::Sine(1.0)));
    // x croissants : le troisieme ne recule pas.
    assert_eq!((p[2].x, p[2].y), (0.9, 0.0));
    assert_eq!(p[3].x, 1.0);
    s.sus = 40;
    s.hz = 5000.0;
    s.ms = -5.0;
    s.random = 2.0;
    s.phase = 2.25;
    s.seed = u32::MAX;
    s.validate();
    assert_eq!(s.sus, 3);
    assert_eq!((s.hz, s.ms, s.random, s.phase), (1000.0, 1.0, 1.0, 0.25));
    s.hz = 0.001;
    s.validate();
    assert_eq!(s.hz, 0.01);
    assert_eq!(s.seed, 1_000_000);
    // Moins de deux points : une droite.
    let one = Shape::from_points(&[Point::line(0.3, 0.8)]);
    assert_eq!(one.len(), 2);
    assert_eq!(one.value_at(0.5), 0.8);
    assert_eq!(Shape::from_points(&[]).value_at(0.1), 0.5);
}

const K_MAX_T: f64 = crate::model::K_MAX;

#[test]
fn the_segment_is_the_first_that_ends_after_x() {
    // Un saut vertical : deux points au meme x.
    let s = Shape::from_points(&[
        Point::line(0.0, 0.0),
        Point::line(0.5, 1.0),
        Point::step(0.5, 0.2),
        Point::line(1.0, 0.9),
    ]);
    assert!(near(s.value_at(0.25), 0.5, 1e-12));
    assert!(near(s.value_at(0.4999999), 0.9999998, 1e-9));
    assert_eq!(s.value_at(0.5), 0.2, "au x du saut : apres le saut");
    assert_eq!(s.value_at(0.99), 0.2, "une marche tient");
    assert_eq!(s.value_at(1.0), 0.9, "le bout");
    assert_eq!(s.value_at(-1.0), 0.0);
    assert_eq!(s.value_at(2.0), 0.9);
}

// ---------------------------------------------------------------------------
// Le hasard
// ---------------------------------------------------------------------------

#[test]
fn the_hash_is_exact_and_looks_random() {
    // Toujours le meme nombre, de 0 a 1.
    assert_eq!(hash(27.0, 0.0, 5.0, 3.0), hash(27.0, 0.0, 5.0, 3.0));
    let n = 20000;
    let mut sum = 0.0;
    let mut sq = 0.0;
    let mut lag = 0.0;
    let mut prev = hash(27.0, 0.0, -1.0, 0.0);
    for c in 0..n {
        let h = hash(27.0, 0.0, c as f64, 0.0);
        assert!((0.0..1.0).contains(&h));
        sum += h;
        sq += h * h;
        lag += (h - 0.5) * (prev - 0.5);
        prev = h;
    }
    let mean = sum / n as f64;
    let var = sq / n as f64 - mean * mean;
    let corr = lag / n as f64 / var;
    assert!(near(mean, 0.5, 0.01), "moyenne {mean}");
    assert!(near(var, 1.0 / 12.0, 0.004), "variance {var}");
    assert!(
        corr.abs() < 0.03,
        "correlation d'un cycle au suivant {corr}"
    );
    // Les points d'un meme cycle, les notes, les graines : independants.
    let a: Vec<f64> = (0..8).map(|j| hash(1.0, 0.0, 0.0, j as f64)).collect();
    assert!(a.windows(2).all(|w| w[0] != w[1]));
    assert_ne!(hash(1.0, 0.0, 3.0, 0.0), hash(2.0, 0.0, 3.0, 0.0));
    assert_ne!(hash(1.0, 1.0, 3.0, 0.0), hash(1.0, 2.0, 3.0, 0.0));
    // Toute graine varie, les petites aussi : la moyenne au milieu, et des
    // valeurs aux deux bouts.
    for seed in 0..40 {
        let v: Vec<f64> = (0..256)
            .map(|k| hash(seed as f64, 0.0, (k / 8) as f64, (k % 8) as f64))
            .collect();
        let mean = v.iter().sum::<f64>() / 256.0;
        let (low, high) = (
            v.iter().filter(|x| **x < 0.25).count(),
            v.iter().filter(|x| **x > 0.75).count(),
        );
        assert!((0.38..0.62).contains(&mean), "{seed} : {mean}");
        assert!(low > 25 && high > 25, "{seed} : {low} {high}");
    }
    // Un cycle negatif (avant le debut du projet) et un tres grand.
    for c in [-1.0, -1e6, 3e9] {
        assert!((0.0..1.0).contains(&hash(5.0, 0.0, c, 0.0)), "{c}");
    }
    // Les entiers restent exacts : le plus grand produit est sous 2^53.
    const { assert!((HASH_P - 1.0) * (HASH_P - 1.0) + 2.0 * HASH_P < 9007199254740992.0) };
}

#[test]
fn a_closed_loop_stays_continuous_from_one_cycle_to_the_next() {
    let mut s = Preset::RandomSmooth.shape();
    s.seed = 9;
    assert!(s.closed());
    for c in 0..50 {
        let end = s.value_in(1.0 - 1e-9, 0.0, c as f64);
        let start = s.value_in(0.0, 0.0, c as f64 + 1.0);
        assert!(near(end, start, 1e-6), "cycle {c} : {end} / {start}");
    }
    // Et les cycles different.
    assert_ne!(s.value_in(0.0, 0.0, 1.0), s.value_in(0.0, 0.0, 2.0));
    // Sans hasard, le dessin.
    s.random = 0.0;
    assert_eq!(s.value_in(0.3, 4.0, 17.0), s.value_at(0.3));
}

// ---------------------------------------------------------------------------
// Le coureur
// ---------------------------------------------------------------------------

#[test]
fn a_free_loop_runs_at_its_rate() {
    let mut s = Preset::Ramp.shape();
    s.sync = None;
    s.hz = 1.0;
    let mut r = Runner::new(s.clone());
    // 0,25 s : 12000 echantillons, un pas de la grille.
    let v = run_stopped(&mut r, 12000, 512);
    assert!(near(v, 0.25, 1e-9), "{v}");
    assert!(near(r.phase(), 0.25, 1e-9));
    // Une seconde et quart : le cycle a recommence.
    let v = run_stopped(&mut r, 48000, 512);
    assert!(near(v, 0.25, 1e-9), "{v}");
    // Bipolaire et amount : autour de 0,5.
    s.amount = 0.5;
    r.set_shape(s);
    let v = run_stopped(&mut r, 12000, 512);
    assert!(near(v, 0.5 + (0.5 - 0.5) * 0.5, 1e-9), "{v}");
}

#[test]
fn a_synced_loop_is_the_beat_itself() {
    // Deux pistes : l'une tourne depuis longtemps a l'arret, l'autre nait ;
    // en marche, la meme position les met a la meme valeur.
    let mut s = Preset::Sine.shape();
    s.sync = Some(Div::QUARTER);
    let mut old = Runner::new(s.clone());
    run_stopped(&mut old, 37_000, 333);
    let mut young = Runner::new(s.clone());
    let bps = 120.0 / (60.0 * SR);
    let mut beat = 3.0;
    for _ in 0..200 {
        old.block(&clock(true, beat), 480, &[]);
        young.block(&clock(true, beat), 480, &[]);
        beat += 480.0 * bps;
        assert_eq!(old.output(), young.output());
    }
    // Calee a la noire : au temps 3,25 (un quart de noire), le quart du
    // cycle.
    let mut r = Runner::new(s.clone());
    r.block(&clock(true, 3.0), 6000, &[]);
    assert!(near(r.phase(), 0.25, 1e-9), "{}", r.phase());
    assert!(near(r.output(), 1.0, 1e-9));
    // Pointee, triolet, mesure de 3 noires.
    assert_eq!(Div::from_name("1/4 D").unwrap().beats(4.0), 1.5);
    assert!(near(
        Div::from_name("1/8 T").unwrap().beats(4.0),
        1.0 / 3.0,
        1e-15
    ));
    assert_eq!(Div::BAR.beats(Clock::bar_of(3.0, 4.0)), 3.0);
    assert_eq!(Div::from_name("8 bars T").unwrap().beats(4.0), 64.0 / 3.0);
    assert_eq!(Div::new(1).unwrap().beats(4.0), 0.0625);
    // A l'arret, une boucle calee tourne librement au tempo.
    let mut r = Runner::new(s);
    let v = run_stopped(&mut r, 6000, 512);
    assert!(near(r.phase(), 0.25, 1e-9) && near(v, 1.0, 1e-9));
}

#[test]
fn a_free_loop_restarts_at_play() {
    let mut s = Preset::Ramp.shape();
    s.sync = None;
    let mut r = Runner::new(s);
    run_stopped(&mut r, 20_000, 512);
    r.block(&clock(true, 0.0), 4800, &[]);
    assert!(near(r.phase(), 0.1, 1e-9), "{}", r.phase());
}

#[test]
fn trigger_restarts_at_each_note() {
    let mut s = Preset::Ramp.shape();
    s.mode = Mode::Trigger;
    s.sync = None;
    s.hz = 2.0;
    let mut r = Runner::new(s);
    run_stopped(&mut r, 7000, 512);
    // La note au 100e echantillon du bloc : 4800 - 100 = 4700 apres elle.
    r.block(&clock(false, 0.0), 4800, &[(100, Edge::Strike)]);
    let want = 2.0 * (4800.0 - 100.0) / SR;
    assert!(near(r.phase(), want, 1e-9), "{} / {want}", r.phase());
}

#[test]
fn one_shot_runs_once_and_holds_its_end() {
    let mut s = Preset::Swell.shape();
    s.ms = 100.0; // 4800 echantillons
    let mut r = Runner::new(s.clone());
    // Avant la note : le depart.
    run_stopped(&mut r, 1024, 512);
    assert_eq!(r.output(), 0.0);
    assert_eq!(r.state(), State::Rest);
    r.block(&clock(false, 0.0), 2400, &[(0, Edge::Strike)]);
    assert!(near(r.phase(), 0.5, 1e-9));
    assert!(near(r.output(), s.value_at(0.5), 1e-12));
    run_stopped(&mut r, 9600, 512);
    assert_eq!(r.state(), State::End);
    assert_eq!(r.output(), 1.0);
    // Le relacher n'y fait rien.
    r.release();
    assert_eq!(r.state(), State::End);
}

fn adsr(ms: f64) -> Shape {
    let mut s = Preset::Adsr.shape();
    s.ms = ms;
    s
}

#[test]
fn sustain_holds_while_the_note_lasts_then_plays_the_rest() {
    let s = adsr(1000.0); // la course : 48000 echantillons ; SUSTAIN a 0,4
    let mut r = Runner::new(s.clone());
    r.block(&clock(false, 0.0), 512, &[(0, Edge::Strike)]);
    run_stopped(&mut r, 48000, 512);
    assert_eq!(r.state(), State::Hold);
    assert!(near(r.output(), 0.6, 1e-12), "{}", r.output());
    assert!(near(r.phase(), 0.4, 0.0));
    // Le relacher : la fin, depuis 0,4, au meme pas (0,6 s de 48000).
    r.block(&clock(false, 0.0), 4800, &[(0, Edge::Release)]);
    assert_eq!(r.state(), State::Release);
    assert!(near(r.phase(), 0.5, 1e-9));
    assert!(near(r.output(), s.value_at(0.5), 1e-12));
    run_stopped(&mut r, 48000, 512);
    assert_eq!(r.state(), State::End);
    assert_eq!(r.output(), 0.0);
}

#[test]
fn an_early_release_plays_the_rest_from_the_level_reached() {
    let s = adsr(1000.0);
    let mut r = Runner::new(s.clone());
    // Relache au milieu de l'attaque (0,06 : 2880 echantillons).
    r.block(&clock(false, 0.0), 2880, &[(0, Edge::Strike)]);
    let l = r.output();
    assert!(near(l, s.value_at(0.06), 1e-12));
    r.block(&clock(false, 0.0), 32, &[(0, Edge::Release)]);
    // La fin, mise a l'echelle : elle part de l (pas du palier 0,6).
    let x = r.phase();
    let want = s.value_at(x) * l / 0.6;
    assert!(near(r.output(), want, 1e-12), "{} / {want}", r.output());
    // Toujours sous le niveau atteint, jusqu'a 0.
    let mut prev = r.output();
    for _ in 0..100 {
        run_stopped(&mut r, 512, 512);
        assert!(r.output() <= prev + 1e-15);
        prev = r.output();
    }
    assert_eq!(r.output(), 0.0);
}

#[test]
fn the_sustain_point_at_either_end() {
    // Au premier point : tenu des la note.
    let mut s = adsr(100.0);
    s.sus = 0;
    let mut r = Runner::new(s.clone());
    r.block(&clock(false, 0.0), 512, &[(0, Edge::Strike)]);
    assert_eq!(r.state(), State::Hold);
    assert_eq!(r.output(), 0.0);
    r.block(&clock(false, 0.0), 2400, &[(0, Edge::Release)]);
    assert!(near(r.phase(), 0.5, 1e-9));
    // Au dernier : la course entiere, tenue au bout ; le relacher finit.
    s.sus = 3;
    let mut r = Runner::new(s);
    r.block(&clock(false, 0.0), 512, &[(0, Edge::Strike)]);
    run_stopped(&mut r, 9600, 512);
    assert_eq!(r.state(), State::Hold);
    r.release();
    assert_eq!(r.state(), State::End);
    run_stopped(&mut r, 512, 512);
    assert_eq!(r.output(), 0.0);
}

#[test]
fn a_new_note_starts_from_the_current_level() {
    // L'ADSR tient 0,6 ; une note neuve repart de 0,6 sur l'attaque (pas de
    // retour a 0), comme l'ampli de CP Source.
    let s = adsr(1000.0);
    let mut r = Runner::new(s.clone());
    r.block(&clock(false, 0.0), 512, &[(0, Edge::Strike)]);
    run_stopped(&mut r, 48000, 512);
    assert!(near(r.output(), 0.6, 1e-12));
    r.block(&clock(false, 0.0), 32, &[(0, Edge::Strike)]);
    let first = s.points()[0].seg;
    let t0 = first.inv(0.6).unwrap();
    let x0 = 0.12 * t0;
    let step = 1.0 / 48000.0;
    assert!(
        near(r.phase(), x0 + 32.0 * step, 1e-12),
        "{} / {}",
        r.phase(),
        x0
    );
    // Aucun saut : d'un pas de la grille au suivant, peu de chemin.
    assert!(r.output() > 0.6 && r.output() < 0.62, "{}", r.output());
    // Une forme qui finit en haut (Swell, 1) repart de 0 : 1 n'est pas
    // strictement dans le premier segment.
    let mut sw = Preset::Swell.shape();
    sw.ms = 10.0;
    let mut r = Runner::new(sw);
    r.block(&clock(false, 0.0), 512, &[(0, Edge::Strike)]);
    run_stopped(&mut r, 2048, 512);
    assert_eq!(r.output(), 1.0);
    r.block(&clock(false, 0.0), 32, &[(0, Edge::Strike)]);
    assert!(near(r.phase(), 32.0 / 480.0, 1e-12), "{}", r.phase());
    assert!(r.output() < 0.02, "{}", r.output());
}

#[test]
fn random_is_the_same_on_every_copy_and_new_each_cycle() {
    let mut s = Preset::ShSteps.shape();
    s.sync = None;
    s.hz = 7.0;
    s.seed = 1234;
    let mut a = Runner::new(s.clone());
    let mut b = Runner::new(s.clone());
    let mut seen = Vec::new();
    for i in 0..300u32 {
        let e: &[(u32, Edge)] = if i % 37 == 5 {
            &[(17, Edge::Strike)]
        } else {
            &[]
        };
        a.block(&clock(i > 10, i as f64), 256, e);
        b.block(&clock(i > 10, i as f64), 256, e);
        assert_eq!(a.output(), b.output(), "bloc {i}");
        seen.push(a.output());
    }
    // La meme case de la forme vaut autre chose d'un cycle a l'autre.
    let c0 = s.value_in(0.1, 0.0, 0.0);
    let c1 = s.value_in(0.1, 0.0, 1.0);
    assert_ne!(c0, c1);
    // Une autre graine, une autre suite.
    let mut s2 = s.clone();
    s2.seed = 1235;
    let mut c = Runner::new(s2);
    let mut differ = 0;
    for (i, v) in seen.iter().enumerate().take(300) {
        c.block(&clock(i > 10, i as f64), 256, &[]);
        if c.output() != *v {
            differ += 1;
        }
    }
    assert!(differ > 200, "{differ}");
}

#[test]
fn trigger_draws_a_new_cycle_per_note_and_play_restarts_the_count() {
    let mut s = Preset::ShSteps.shape();
    s.mode = Mode::Trigger;
    s.sync = None;
    s.hz = 1.0;
    s.random = 1.0;
    let take = |r: &mut Runner, play: bool| {
        r.block(&clock(play, 0.0), 64, &[(0, Edge::Strike)]);
        r.output()
    };
    let mut r = Runner::new(s.clone());
    let a1 = take(&mut r, false);
    let a2 = take(&mut r, false);
    assert_ne!(a1, a2, "chaque note, un autre tirage");
    // Play remet le compte : la premiere note du Play tire comme la
    // premiere d'un coureur neuf qui joue.
    let p1 = take(&mut r, true);
    let mut fresh = Runner::new(s);
    let f1 = take(&mut fresh, true);
    assert_eq!(p1, f1);
}

#[test]
fn smoothing_is_one_pole_on_the_grid() {
    let mut s = Shape::from_points(&[Point::step(0.0, 1.0), Point::line(1.0, 1.0)]);
    s.mode = Mode::OneShot;
    s.bipolar = false;
    s.smooth = 10.0;
    s.ms = 1.0;
    let mut r = Runner::new(s);
    // Au repos : 1 (la forme vaut 1 partout), pose sans lisser.
    run_stopped(&mut r, 32, 32);
    assert_eq!(r.output(), 1.0);
    let mut s0 = r.shape().clone();
    s0.set_points(&[Point::step(0.0, 0.0), Point::line(1.0, 0.0)]);
    r.set_shape(s0);
    // La forme redessinee ne saute pas : son entree glisse de 1 a 0 en
    // ligne droite (le raccord, 960 echantillons a 48 kHz), et le lissage
    // est un pole sur cette entree, a chaque pas de la grille.
    let a = 1.0 - (-32000.0f64 / (10.0 * SR)).exp();
    let gn = (GLIDE_S * SR).round();
    assert_eq!(gn, 960.0);
    let mut want = 1.0;
    for k in 1..=40 {
        run_stopped(&mut r, 32, 32);
        let o = (1.0 - 32.0 * k as f64 / gn).max(0.0);
        want += (o - want) * a;
        assert!(near(r.output(), want, 1e-12), "pas {k}");
    }
}

#[test]
fn the_block_size_changes_nothing() {
    // La meme histoire (notes, Play, tempo) en blocs de 1 a 1024 : la meme
    // sortie a chaque point de rendez-vous (multiple de 32).
    let mut shapes = vec![
        Preset::Sine.shape(),
        Preset::Adsr.shape(),
        Preset::ShSteps.shape(),
        Preset::Pluck.shape(),
    ];
    shapes[0].sync = None;
    shapes[0].hz = 3.3;
    shapes[1].smooth = 7.0;
    shapes[2].mode = Mode::Trigger;
    shapes[3].sync = Some(Div::SIXTEENTH);
    let events: Vec<(u32, Edge)> = vec![
        (1000, Edge::Strike),
        (9000, Edge::Release),
        (15003, Edge::Strike),
        (15004, Edge::Strike),
        (30001, Edge::Release),
    ];
    let meet = 4800u32;
    let total = 48000u32;
    for sh in shapes {
        let mut runs: Vec<Vec<f64>> = Vec::new();
        for block in [1u32, 7, 32, 100, 512, 1024] {
            let mut r = Runner::new(sh.clone());
            let mut outs = Vec::new();
            let mut t = 0u32;
            let bps = 120.0 / (60.0 * SR);
            while t < total {
                let end = (t + block).min(total).min((t / meet + 1) * meet);
                let n = end - t;
                // Le transport change a une frontiere de bloc (comme dans
                // REAPER) : un point de rendez-vous.
                let play = t >= 19200;
                let beat = t as f64 * bps;
                let ev: Vec<(u32, Edge)> = events
                    .iter()
                    .filter(|(at, _)| *at >= t && *at < end)
                    .map(|(at, e)| (at - t, *e))
                    .collect();
                r.block(&clock(play, beat), n, &ev);
                t = end;
                if t % meet == 0 {
                    outs.push(r.output());
                }
            }
            runs.push(outs);
        }
        for run in &runs[1..] {
            for (a, b) in run.iter().zip(&runs[0]) {
                // Seul l'arrondi des sommes de la position differe (48000
                // pas d'un echantillon contre 47 de 1024).
                assert!(near(*a, *b, 1e-9), "{:?} : {a} / {b}", sh.mode);
            }
        }
    }
}

#[test]
fn the_gate_counts_keys_pedal_and_panic() {
    let mut g = Gate::default();
    assert_eq!(g.midi(0x90, 60, 100), Some(Edge::Strike));
    assert_eq!(g.midi(0x91, 64, 100), Some(Edge::Strike));
    assert_eq!(g.midi(0x90, 60, 90), Some(Edge::Strike), "la meme touche");
    assert_eq!(g.count(), 2);
    assert_eq!(g.midi(0x80, 60, 0), None);
    assert_eq!(g.midi(0x90, 64, 0), Some(Edge::Release), "vel 0 = fin");
    assert_eq!(g.midi(0x80, 64, 0), None, "deja relachee");
    // La pedale tient.
    g.midi(0x90, 50, 100);
    g.midi(0xB0, 64, 127);
    assert_eq!(g.midi(0x80, 50, 0), None);
    assert_eq!(g.count(), 1);
    assert_eq!(g.midi(0xB0, 64, 0), Some(Edge::Release));
    // Rejouee sous la pedale : comptee une fois.
    g.midi(0xB0, 64, 127);
    g.midi(0x90, 50, 100);
    g.midi(0x80, 50, 0);
    g.midi(0x90, 50, 100);
    assert_eq!(g.count(), 1);
    assert_eq!(g.midi(0xB0, 121, 0), None, "la touche est encore enfoncee");
    assert_eq!(g.midi(0xB0, 123, 0), Some(Edge::Release));
    assert_eq!(g.count(), 0);
    assert_eq!(g.midi(0xC0, 5, 0), None);
    assert_eq!(g.midi(0xB0, 1, 64), None);
}

#[test]
fn a_new_mode_starts_at_rest() {
    let mut r = Runner::new(adsr(100.0));
    r.block(&clock(false, 0.0), 512, &[(0, Edge::Strike)]);
    assert_eq!(r.state(), State::Run);
    let mut s = r.shape().clone();
    s.mode = Mode::OneShot;
    r.set_shape(s);
    r.block(&clock(false, 0.0), 32, &[]);
    assert_eq!(r.state(), State::Rest);
    assert_eq!(r.position(), 0.0);
}

// ---------------------------------------------------------------------------
// L'edition
// ---------------------------------------------------------------------------

#[test]
fn the_magnets() {
    assert_eq!(snap_x(0.26, 4), 0.25);
    assert_eq!(snap_x(0.26, 0), 0.26);
    assert_eq!(snap_x(0.97, 16), 1.0);
    assert_eq!(snap_y(0.3, &SnapY::Free), 0.3);
    assert_eq!(snap_y(0.3, &SnapY::Steps(4)), 0.25);
    assert_eq!(
        snap_y(0.375, &SnapY::Steps(4)),
        0.25,
        "egalite : le plus bas"
    );
    // Do mineur sur deux octaves (la maquette) : Do Re Mib Fa Sol Lab Sib.
    assert_eq!(MINOR, mask_of(&[0, 2, 3, 5, 7, 8, 10]));
    assert_eq!(MAJOR, mask_of(&[0, 2, 4, 5, 7, 9, 11]));
    let minor = SnapY::Scale {
        mask: MINOR,
        root: 0,
        range: 24,
    };
    // Mi (4 demi-tons) n'est pas du mineur : Mib (3) ou Fa (5), a egalite le
    // plus bas.
    assert_eq!(snap_y(4.0 / 24.0, &minor), 3.0 / 24.0);
    assert_eq!(snap_y(4.4 / 24.0, &minor), 5.0 / 24.0);
    assert_eq!(snap_y(1.0, &minor), 1.0);
    // La mineur (tonique La) : Do# n'y est pas, Do si.
    let a_minor = SnapY::Scale {
        mask: MINOR,
        root: 9,
        range: 12,
    };
    assert_eq!(snap_y(1.0 / 12.0, &a_minor), 0.0);
    assert_eq!(
        snap_y(11.0 / 12.0, &a_minor),
        11.0 / 12.0,
        "Sol# n'y est pas"
    );
    let chroma = SnapY::Scale {
        mask: CHROMATIC,
        root: 0,
        range: 12,
    };
    assert!(near(snap_y(0.51, &chroma), 6.0 / 12.0, 1e-12));
}

fn sorted(s: &Shape) -> bool {
    s.points().windows(2).all(|w| w[0].x <= w[1].x)
        && s.points()[0].x == 0.0
        && s.points()[s.len() - 1].x == 1.0
}

#[test]
fn points_are_added_moved_and_removed_in_order() {
    let mut s = Preset::Triangle.shape();
    let i = s.add_point(0.5, 0.9).unwrap();
    assert_eq!(i, 2);
    assert!(sorted(&s));
    assert_eq!(s.value_at(0.5), 0.9);
    // Un clic sur un point : sa hauteur.
    assert_eq!(s.add_point(0.501, 0.1), Some(2));
    assert_eq!(s.points()[2].y, 0.1);
    // Deplace : reste entre ses voisins.
    assert!(s.move_point(2, 0.99, 0.4));
    assert!(near(s.points()[2].x, 0.75 - 0.002, 1e-12));
    assert!(s.move_point(0, 0.3, 0.2));
    assert_eq!(s.points()[0].x, 0.0, "un bout garde son x");
    assert!(sorted(&s));
    // Les bouts ne s'enlevent pas.
    assert!(!s.delete_point(0));
    assert!(!s.delete_point(s.len() - 1));
    assert!(s.delete_point(2));
    assert_eq!(s.len(), 4);
    // Le point SUSTAIN suit son point.
    let mut a = Preset::Adsr.shape();
    a.add_point(0.05, 0.5);
    assert_eq!(a.sus, 3);
    assert_eq!(a.sus_x(), 0.4);
    a.delete_point(1);
    assert_eq!((a.sus, a.sus_x()), (2, 0.4));
    // Pleine : plus de point neuf.
    let mut full = Shape::from_points(
        &(0..MAX_POINTS)
            .map(|i| Point::line(i as f64 / (MAX_POINTS - 1) as f64, 0.5))
            .collect::<Vec<_>>(),
    );
    assert_eq!(full.add_point(0.5, 0.3), None);
}

#[test]
fn cutting_a_shape_keeps_its_curve() {
    let mut s = Preset::Adsr.shape();
    let before: Vec<f64> = (0..=200).map(|i| s.value_at(i as f64 / 200.0)).collect();
    s.split_at(0.3).unwrap();
    s.split_at(0.07).unwrap();
    assert_eq!(s.len(), 6);
    for (i, b) in before.iter().enumerate() {
        assert!(near(s.value_at(i as f64 / 200.0), *b, 1e-12), "x {i}");
    }
    assert_eq!(s.sus_x(), 0.4);
}

#[test]
fn the_brush_paints_steps_and_the_shape_resumes_where_it_was() {
    let mut s = Preset::Adsr.shape();
    let after = s.value_at(0.7);
    assert!(s.brush(0.5, 0.5625, 0.9));
    assert!(sorted(&s));
    assert_eq!(s.value_at(0.51), 0.9);
    assert_eq!(s.value_at(0.56), 0.9);
    // Apres la case : la courbe d'avant, exactement (la tension au prorata).
    assert!(near(s.value_at(0.7), after, 1e-12));
    assert!(near(
        s.value_at(0.5625),
        Preset::Adsr.shape().value_at(0.5625),
        1e-12
    ));
    // Des cases voisines : des marches sans point de trop.
    let mut g = Preset::Ramp.shape();
    for c in 0..16 {
        let y = (c % 3) as f64 / 2.0;
        g.brush(c as f64 / 16.0, (c + 1) as f64 / 16.0, y);
    }
    assert_eq!(g.len(), 17);
    for c in 0..16 {
        assert_eq!(g.value_at((c as f64 + 0.5) / 16.0), (c % 3) as f64 / 2.0);
    }
    assert!(!s.brush(0.3, 0.3, 0.5), "une case vide");
}

#[test]
fn flips_are_exact() {
    for p in Preset::ALL {
        let s = p.shape();
        let mut h = s.clone();
        h.flip_h();
        assert!(sorted(&h), "{}", p.name());
        for i in 0..=400 {
            let x = i as f64 / 400.0;
            // Gauche <-> droite (aux sauts pres : on lit a cote).
            if s.points().iter().any(|q| (q.x - (1.0 - x)).abs() < 1e-9) {
                continue;
            }
            assert!(
                near(h.value_at(x), s.value_at(1.0 - x), 1e-12),
                "{} x {x} : {} / {}",
                p.name(),
                h.value_at(x),
                s.value_at(1.0 - x)
            );
        }
        let mut hh = h.clone();
        hh.flip_h();
        for i in 0..=400 {
            let x = i as f64 / 400.0;
            assert!(
                near(hh.value_at(x), s.value_at(x), 1e-12),
                "{} deux fois",
                p.name()
            );
        }
        let mut v = s.clone();
        v.flip_v();
        for i in 0..=100 {
            let x = i as f64 / 100.0;
            assert!(near(v.value_at(x), 1.0 - s.value_at(x), 1e-12));
        }
    }
    // Le point SUSTAIN suit : 0,4 devient 0,6.
    let mut a = Preset::Adsr.shape();
    a.flip_h();
    assert!(near(a.sus_x(), 0.6, 1e-12));
    // Effacer : une droite au neutre.
    let mut c = Preset::Sine.shape();
    c.clear();
    assert_eq!((c.len(), c.value_at(0.3)), (2, 0.5));
}

#[test]
fn a_diamond_bends_its_segment_through_the_mouse() {
    // Une courbe : son milieu passe par la hauteur visee.
    let mut s = Preset::Saw.shape();
    assert!(s.bend(0, 0.8));
    let Seg::Curve(k) = s.points()[0].seg else {
        panic!("{:?}", s.points()[0].seg)
    };
    // Le milieu reste pres du depart (1) : la courbe part lentement.
    assert!(k > 0.0, "{k}");
    assert!(near(s.value_at(0.5), 0.8, 1e-12));
    // Bornee : 3 .. 97 % de la hauteur, la tension a 12 au plus.
    assert!(s.bend(0, 5.0));
    assert!(near(curve_f(s.points()[0].seg.param(), 0.5), 0.03, 1e-12));
    assert!(s.points()[0].seg.param().abs() <= edit::BEND_MAX);
    // Un arc de sinus : son reglage u, par le meme geste.
    let mut w = Preset::Sine.shape();
    assert!(w.bend(0, 0.5 + 0.5 * 0.6));
    let Seg::Sine(u) = w.points()[0].seg else {
        panic!()
    };
    assert!(near(sine_f(u, 0.5), 0.6, 1e-9), "{u}");
    assert!(w.bend(0, 1.0));
    assert_eq!(w.points()[0].seg, Seg::Sine(-1.0));
    // Une marche, un segment plat : rien.
    let mut q = Preset::Square.shape();
    assert!(!q.bend(0, 0.3));
    let mut f = Preset::Saw.shape();
    f.set_points(&[Point::line(0.0, 0.5), Point::line(1.0, 0.51)]);
    assert!(!f.bend(0, 0.9));
}

#[test]
fn a_double_click_straightens_then_steps_and_alt_toggles() {
    let mut s = Preset::Adsr.shape();
    // Courbe -> droite -> marche -> droite.
    assert!(s.cycle_seg(1));
    assert_eq!(s.points()[1].seg, Seg::LINE);
    assert!(s.cycle_seg(1));
    assert_eq!(s.points()[1].seg, Seg::Step);
    assert!(s.cycle_seg(1));
    assert_eq!(s.points()[1].seg, Seg::LINE);
    // Un arc redevient droit.
    let mut w = Preset::Sine.shape();
    assert!(w.cycle_seg(2));
    assert_eq!(w.points()[2].seg, Seg::LINE);
    // Alt : marche <-> pente.
    assert!(s.toggle_step(0));
    assert_eq!(s.points()[0].seg, Seg::Step);
    assert!(s.toggle_step(0));
    assert_eq!(s.points()[0].seg, Seg::LINE);
    // Le dernier point n'a pas de segment.
    assert!(!s.cycle_seg(s.len() - 1));
    assert!(!s.toggle_step(s.len() - 1));
}

#[test]
fn the_sustain_label_lands_on_the_nearest_point() {
    let mut a = Preset::Adsr.shape();
    assert_eq!(a.sus_to(0.15), 1);
    assert_eq!(a.sus_x(), 0.12);
    assert_eq!(a.sus_to(0.9), 3);
    assert_eq!(a.sus_to(-3.0), 0);
    assert_eq!(a.sus_to(0.38), 2);
}

// ---------------------------------------------------------------------------
// Le texte, la boite, le JSFX
// ---------------------------------------------------------------------------

#[test]
fn the_text_comes_back_to_the_bit() {
    for p in Preset::ALL {
        let s = p.shape();
        assert_eq!(
            Shape::from_text(&s.to_text()).as_ref(),
            Some(&s),
            "{}",
            p.name()
        );
    }
    let mut s = Preset::Adsr.shape();
    s.hz = 0.1 + 0.2;
    s.ms = 1234.5678901234567;
    s.sync = Div::from_name("1/8 T");
    s.amount = 1.0 / 3.0;
    s.smooth = 0.000001;
    s.random = 0.7;
    s.seed = 999_999;
    s.phase = 0.123456789;
    s.add_point(0.333333333333333, 0.000000000001);
    s.set_seg(1, Seg::Sine(-0.25));
    let t = s.to_text();
    assert!(t.starts_with("cpshape 1\n"));
    assert!(!t.contains('e'.to_ascii_uppercase()) && !t.contains("e-"));
    assert_eq!(Shape::from_text(&t), Some(s));
}

#[test]
fn the_text_forgives() {
    // Une version future : ses cles inconnues ignorees, le reste lu.
    let t = "cpshape 7\nmode trigger\nwobble 12\nsync 1/16 D\np 0 0.2 0 0\np 0.5 0.9 9 0.5\nnoise\np 1 0.2 0 0\nrnd 0.25\n";
    let s = Shape::from_text(t).unwrap();
    assert_eq!(s.mode, Mode::Trigger);
    assert_eq!(s.sync, Div::from_name("1/16 D"));
    assert_eq!(s.random, 0.25);
    assert_eq!(
        s.points()[1].seg,
        Seg::Sine(0.5),
        "une sorte inconnue : bornee"
    );
    // Sans tete, des lignes cassees.
    let s = Shape::from_text("p 0 1 1 0\np x y\np 1 0 0 0\nhz abc\n").unwrap();
    assert_eq!((s.len(), s.hz), (2, 1.0));
    assert_eq!(Shape::from_text("cpshape 1\np 0 0 0 0\n"), None);
    assert_eq!(Shape::from_text(""), None);
}

#[test]
fn the_mailbox() {
    assert_eq!(mailbox::rel_path(12), "CP_Studio/shapes/shape_12.txt");
    let p = mailbox::path(std::path::Path::new("R"), 3);
    assert!(
        p.ends_with("Data/CP_Studio/shapes/shape_3.txt")
            || p.ends_with("Data\\CP_Studio\\shapes\\shape_3.txt")
    );
    assert_eq!(mailbox::next(0), 1);
    assert_eq!(mailbox::next(41), 42);
    assert_eq!(mailbox::next(mailbox::MAX - 1), 1);
    assert_eq!(mailbox::next(mailbox::MAX), 1);
}

/// Un curseur du JSFX lu dans son texte.
struct Sl {
    n: usize,
    def: f64,
    lo: f64,
    hi: f64,
    hidden: bool,
    label: String,
}

fn jsfx_sliders() -> Vec<Sl> {
    let path = format!(
        "{}/../cp_module/src/fxc_jsfx/{}",
        env!("CARGO_MANIFEST_DIR"),
        jsfx::FILE
    );
    let src = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let mut out = Vec::new();
    for line in src.lines() {
        let Some(rest) = line.strip_prefix("slider") else {
            continue;
        };
        let Some((num, body)) = rest.split_once(':') else {
            continue;
        };
        let Ok(n) = num.parse::<usize>() else {
            continue;
        };
        let (head, tail) = body.split_once('<').unwrap();
        let def: f64 = head.rsplit_once('=').unwrap().1.parse().unwrap();
        let close = match tail.find('{') {
            Some(b) => {
                b + tail[b..].find('}').unwrap()
                    + tail[b + tail[b..].find('}').unwrap()..].find('>').unwrap()
            }
            None => tail.find('>').unwrap(),
        };
        let range = tail[..close].split('{').next().unwrap();
        let mut it = range.split(',');
        let lo: f64 = it.next().unwrap().parse().unwrap();
        let hi: f64 = it.next().unwrap().parse().unwrap();
        let label = &tail[close + 1..];
        out.push(Sl {
            n,
            def,
            lo,
            hi,
            hidden: label.starts_with('-'),
            label: label.trim_start_matches('-').to_string(),
        });
    }
    out
}

#[test]
fn the_jsfx_sliders_are_where_the_table_says() {
    let sl = jsfx_sliders();
    assert_eq!(sl.len(), jsfx::ALL);
    const { assert!(jsfx::ALL <= 256, "REAPER : 256 curseurs au plus") };
    for (i, s) in sl.iter().enumerate() {
        assert_eq!(s.n, i + 1, "numerotes sans trou");
        if let Some((slot, f)) = jsfx::field_of(i) {
            assert_eq!(s.label, jsfx::label(slot, f), "curseur {}", s.n);
            assert_eq!((s.lo, s.hi), f.range(), "{}", s.label);
            assert_eq!(s.hidden, f.hidden(), "{}", s.label);
            assert_eq!(s.def, f.default_value(), "{}", s.label);
            assert_eq!(jsfx::param(slot, f), i);
        }
    }
    let e = &sl[jsfx::ERRORS];
    assert!(e.hidden && e.label == "Mailbox errors");
    // Le canal vivant : la cle et la region, caches, apres l'etat.
    let k = &sl[jsfx::KEY];
    assert!(k.hidden && k.label == "Live key", "{}", k.label);
    let r = &sl[jsfx::REGION];
    assert!(r.hidden && r.label == "Live region", "{}", r.label);
    assert_eq!(r.hi, crate::live::REGIONS as f64);
    // Le JSFX lit une forme dans ses curseurs comme le module l'y ecrit.
    let mut s = Preset::Pluck.shape();
    s.sync = Div::from_name("1/2 T");
    s.seed = 31;
    s.random = 0.2;
    let back = jsfx::read(&s, |f| jsfx::value(&s, f));
    assert_eq!(back, s);
    assert_eq!(jsfx::SETTINGS.len() + 4, jsfx::PER_SLOT);
    assert!(Field::ALL.iter().all(|f| jsfx::SETTINGS.contains(f)
        || matches!(f, Field::On | Field::Points | Field::Out | Field::Phase)));
}

#[test]
fn draws_and_values_agree() {
    // `value_in` et le tirage du coureur sont le meme calcul.
    let mut s = Preset::Triangle.shape();
    s.random = 0.6;
    s.seed = 5;
    let d = Draw::of(&s, 3.0, 8.0, true);
    for i in 0..=50 {
        let x = i as f64 / 50.0;
        assert_eq!(eval(s.points(), x, |j| d.y(&s, j)), s.value_in(x, 3.0, 8.0));
    }
}

#[test]
fn a_delay_holds_the_current_level_then_the_attack_goes_on_from_it() {
    // Le retard d'ENV : une marche a 0 (100 ms), une attaque lineaire de
    // 100 ms, une chute ; refrappee a mi-chemin de la chute (niveau l), la
    // forme tient l pendant tout le retard, puis l'attaque repart de l et
    // atteint 1 apres (1 - l) x 100 ms.
    let k = -(1e5f64).ln();
    let mut s = Shape::from_points(&[
        Point::step(0.0, 0.0),
        Point::line(0.1, 0.0),
        Point::line(0.2, 1.0),
        Point::curve(0.2, 1.0, k),
        Point::curve(0.6, 0.5, k),
        Point::line(1.0, 0.0),
    ]);
    s.mode = Mode::Sustain;
    s.sus = 4;
    s.ms = 1000.0;
    s.sync = None;
    s.bipolar = false;
    let mut r = Runner::new(s);
    let c = clock(false, 0.0);
    r.block(&c, 32, &[(0, Edge::Strike)]);
    // 100 ms de retard, 100 ms d'attaque, puis 100 ms dans la chute.
    run_stopped(&mut r, 48000 * 3 / 10 - 32, 32);
    let l = r.output();
    assert!(l > 0.5 && l < 0.99, "{l}");
    r.block(&c, 32, &[(0, Edge::Strike)]);
    // Le retard tient l (pas de retour a 0).
    for _ in 0..140 {
        r.block(&c, 32, &[]);
        assert!(near(r.output(), l, 1e-12), "{} / {l}", r.output());
    }
    // Puis l'attaque part de l : 1 atteint apres (1 - l) x 100 ms.
    run_stopped(&mut r, 4800 - 32 * 141, 32);
    let need = ((1.0 - l) * 4800.0).floor() as u32;
    run_stopped(&mut r, need - 64, 32);
    assert!(r.output() < 1.0 && r.output() > l, "{}", r.output());
    run_stopped(&mut r, 64, 64);
    assert!(r.output() >= 0.9995, "{}", r.output());
    // Une refrappe au sommet (la note court) y reste : pas de saut.
    r.block(&c, 32, &[(0, Edge::Strike)]);
    assert!(r.output() > 0.99, "{}", r.output());
}

#[test]
fn audio_rates_keep_their_phase_for_minutes() {
    // 1 kHz libre, dix minutes a 48 kHz, par blocs de 1024 et de 77 : la
    // tete est celle du calcul exact (aucune derive : la position est
    // `base + pas x compte`, pas une somme), et la meme quelle que soit la
    // decoupe en blocs ; un bloc de 1024 passe 21 cycles.
    let mut s = Preset::Saw.shape();
    s.sync = None;
    s.hz = 1000.0;
    s.validate();
    assert_eq!(s.hz, 1000.0);
    let mut a = Runner::new(s.clone());
    let mut b = Runner::new(s);
    let total: u64 = 48_000 * 600;
    let (mut fa, mut fb) = (0u64, 0u64);
    while fa < total {
        a.block(&clock(false, 0.0), 1024, &[]);
        fa += 1024;
        while fb < fa {
            b.block(&clock(false, 0.0), 77, &[]);
            fb += 77;
        }
    }
    let exact = |f: u64| ((f as f64) * 1000.0 / SR).fract();
    assert!(
        near(a.phase(), exact(fa), 1e-6),
        "{} {}",
        a.phase(),
        exact(fa)
    );
    assert!(
        near(b.phase(), exact(fb), 1e-6),
        "{} {}",
        b.phase(),
        exact(fb)
    );
    // Le saw (1 -> 0) a cet instant : la valeur exacte.
    assert!(near(a.output(), 1.0 - exact(fa), 1e-6));
}

// ---------------------------------------------------------------------------
// Le coeur partage et le rendu a l'echantillon (CP Source)
// ---------------------------------------------------------------------------

/// Le rendu a l'echantillon est exactement `advance(1)` puis `finish()` a
/// chaque echantillon, pour chaque mode, calee ou libre, lissee, au hasard.
#[test]
fn render_is_advance_one_then_finish_at_every_sample() {
    let mut shapes: Vec<Shape> = Preset::ALL.iter().map(|p| p.shape()).collect();
    let mut fast = Preset::Sine.shape();
    fast.sync = None;
    fast.hz = 1000.0;
    fast.random = 0.4;
    fast.smooth = 0.7;
    shapes.push(fast);
    for (k, sh) in shapes.into_iter().enumerate() {
        let mut a = Runner::new(sh.clone());
        let mut b = Runner::new(sh.clone());
        let mut out = vec![0.0; 300];
        for blk in 0..12 {
            let c = clock(blk >= 4, 1.0 + blk as f64 * 300.0 / 24000.0);
            a.begin(&c);
            b.begin(&c);
            if blk == 2 || blk == 7 {
                a.strike();
                b.strike();
            }
            if blk == 5 {
                a.release();
                b.release();
            }
            a.render(&mut out);
            for (i, &o) in out.iter().enumerate() {
                b.advance(1);
                b.finish();
                assert_eq!(
                    o.to_bits(),
                    b.output().to_bits(),
                    "forme {k} bloc {blk} ech {i}"
                );
            }
        }
    }
}

/// Le coeur sans forme : deux voix sur une meme forme courent chacune leur
/// note ; un coureur seul fait pareil.
#[test]
fn two_cores_share_one_shape() {
    let sh = adsr(200.0);
    let mut r = Runner::new(sh.clone());
    let mut v1 = Core::new(&sh);
    let mut v2 = Core::new(&sh);
    let c = clock(false, 0.0);
    r.block(&c, 100, &[(10, Edge::Strike)]);
    v1.block(&sh, &c, 100, &[(10, Edge::Strike)]);
    v2.block(&sh, &c, 100, &[]);
    assert_eq!(r.output(), v1.output());
    assert_eq!(v2.state(), State::Rest);
    assert!(v1.output() > 0.0);
}

/// Frapper au niveau d'une voix (le palier qui glisse) et au rang d'une
/// note : le depart et le hasard suivent ; le relacher part du niveau donne.
#[test]
fn strike_and_release_at_a_level_and_a_rank() {
    let sh = adsr(100.0);
    let mut c = Core::new(&sh);
    c.begin(&sh, &clock(false, 0.0));
    c.strike_at(&sh, Some(0.5), Some(7.0));
    assert_eq!(c.note_rank(), 7.0);
    // L'attaque d'ADSR passe par 0,5 : la forme y part.
    c.finish(&sh);
    assert!(near(c.output(), 0.5, 1e-9), "{}", c.output());
    c.advance(&sh, 2400);
    c.release_at(&sh, 0.25);
    c.finish(&sh);
    assert!(near(c.output(), 0.25, 1e-9), "{}", c.output());
    assert_eq!(c.state(), State::Release);
    // Le hasard d'une boucle TRIGGER suit le rang donne.
    let mut t = Preset::Sine.shape();
    t.mode = Mode::Trigger;
    t.random = 1.0;
    let mut a = Core::new(&t);
    let mut b = Core::new(&t);
    a.begin(&t, &clock(false, 0.0));
    b.begin(&t, &clock(false, 0.0));
    a.strike_at(&t, None, Some(3.0));
    for _ in 0..3 {
        b.strike(&t);
    }
    a.advance(&t, 777);
    b.advance(&t, 777);
    a.finish(&t);
    b.finish(&t);
    assert_eq!(a.output(), b.output());
}

// ---------------------------------------------------------------------------
// L'ampli en forme
// ---------------------------------------------------------------------------

fn times(dly: f64, atk: f64, hld: f64, dec: f64, sus: f64, rel: f64) -> amp::Times {
    amp::Times {
        dly,
        atk,
        hld,
        dec,
        sus,
        rel,
    }
}

/// La forme generee suit la loi de l'ampli : attaque lineaire, chute et
/// relachement en `e^(-4 s / t)` a 1e-5 pres.
#[test]
fn the_generated_amp_follows_the_dahdsr_law() {
    let t = times(0.01, 0.05, 0.02, 0.2, 0.4, 0.3);
    let s = amp::free(&t);
    let k = amp::k();
    let total = 0.01 + 0.05 + 0.02 + (0.2 + 0.3) * k / 4.0;
    assert!(near(s.ms, total * 1000.0, 1e-9));
    assert_eq!((s.mode, s.bipolar, s.sync), (Mode::Sustain, false, None));
    let at = |secs: f64| s.value_at(secs / total);
    assert_eq!(at(0.005), 0.0, "le retard");
    assert!(near(at(0.01 + 0.025), 0.5, 1e-9), "l'attaque lineaire");
    assert!(near(at(0.07), 1.0, 1e-9), "le maintien");
    for ms in [5.0, 40.0, 150.0] {
        let want = 0.4 + 0.6 * (-4.0 * ms / 1000.0 / 0.2f64).exp();
        assert!(
            near(at(0.08 + ms / 1000.0), want, 1e-5),
            "la chute a {ms} ms"
        );
    }
    assert!(near(s.points()[s.sus].y, 0.4, 0.0));
    let sec = amp::sections(&s);
    assert_eq!(
        sec,
        amp::Sections {
            delay: (0, 1),
            attack: (1, 2),
            hold: (2, 3),
            decay: (3, 4),
            release: (4, 5),
        }
    );
    // Ses reglages se relisent.
    let r = amp::read(&s);
    for (a, b) in [
        (r.dly, t.dly),
        (r.atk, t.atk),
        (r.hld, t.hld),
        (r.dec, t.dec),
        (r.sus, t.sus),
        (r.rel, t.rel),
    ] {
        assert!(near(a, b, 1e-12), "{a} {b}");
    }
}

/// Les raccourcis sur la forme generee la refont : `apply(generate(a), b)`
/// est `generate(b)`, retard et maintien inseres ou retires.
#[test]
fn shortcuts_on_the_generated_shape_regenerate_it() {
    let cases = [
        times(0.0, 0.001, 0.0, 0.14, 0.7, 0.3),
        times(0.1, 0.05, 0.02, 0.2, 0.5, 0.3),
        times(0.0, 0.5, 0.3, 1.0, 0.0, 2.0),
        times(0.2, 0.002, 0.0, 0.01, 1.0, 0.01),
    ];
    for a in cases {
        for b in cases {
            let got = amp::apply(&amp::free(&a), &b);
            let want = amp::free(&b);
            assert_eq!(got.len(), want.len(), "{a:?} -> {b:?}");
            assert_eq!(got.sus, want.sus);
            assert!(
                near(got.ms, want.ms, 1e-9),
                "{a:?} -> {b:?} {} {} {:?} {:?}",
                got.ms,
                want.ms,
                got.points(),
                want.points()
            );
            for (p, q) in got.points().iter().zip(want.points()) {
                assert!(
                    near(p.x, q.x, 1e-12) && near(p.y, q.y, 1e-15),
                    "{p:?} {q:?}"
                );
                assert_eq!(p.seg, q.seg);
            }
        }
    }
}

/// Une enveloppe dessinee garde ses points : chaque raccourci n'agit que sur
/// sa section, ses points gardent leurs places relatives.
#[test]
fn shortcuts_on_a_drawn_envelope() {
    // Une attaque a deux bosses, un maintien, une chute en deux temps, un
    // relachement en deux temps.
    let mut d = Shape::from_points(&[
        Point::line(0.0, 0.0),
        Point::curve(0.05, 0.6, 2.0),
        Point::line(0.08, 0.3),
        Point::line(0.15, 1.0),
        Point::curve(0.25, 1.0, -3.0),
        Point::line(0.35, 0.8),
        Point::line(0.5, 0.5),
        Point::curve(0.8, 0.2, -2.0),
        Point::line(1.0, 0.0),
    ]);
    d.mode = Mode::Sustain;
    d.sus = 6;
    d.ms = 2000.0;
    d.bipolar = false;
    let sec = amp::sections(&d);
    assert_eq!(sec.attack, (0, 3), "le sommet est le point le plus haut");
    assert_eq!(sec.hold, (3, 4), "le plat apres le sommet");
    assert_eq!(sec.decay, (4, 6));
    assert_eq!(sec.release, (6, 8));
    // Relue puis rendue : la meme forme.
    let same = amp::apply(&d, &amp::read(&d));
    for (p, q) in same.points().iter().zip(d.points()) {
        assert!(near(p.x, q.x, 1e-12) && p.y == q.y && p.seg == q.seg);
    }
    assert!(near(same.ms, d.ms, 1e-9));
    // A deux fois plus long : l'attaque dure 600 ms, ses bosses gardent leurs
    // places relatives ; le reste garde ses durees.
    let r = amp::read(&d);
    let a2 = amp::apply(
        &d,
        &amp::Times {
            atk: r.atk * 2.0,
            ..r
        },
    );
    assert!(near(a2.ms, d.ms + 300.0, 1e-9));
    let xs = |s: &Shape, j: usize| s.points()[j].x * s.ms;
    assert!(near(xs(&a2, 1) / xs(&a2, 3), 0.05 / 0.15, 1e-12));
    assert!(near(xs(&a2, 3), 600.0, 1e-9));
    assert!(near(xs(&a2, 6) - xs(&a2, 4), xs(&d, 6) - xs(&d, 4), 1e-9));
    // S : le point SUSTAIN a 0,25, les points de la chute et du relachement
    // a l'echelle (entre le sommet et lui, entre lui et la fin).
    let s2 = amp::apply(&d, &amp::Times { sus: 0.25, ..r });
    let y = |j: usize| s2.points()[j].y;
    assert_eq!(y(6), 0.25);
    assert!(near(
        y(5),
        1.0 + (0.8 - 1.0) * (0.25 - 1.0) / (0.5 - 1.0),
        1e-12
    ));
    assert!(near(y(7), 0.2 * 0.25 / 0.5, 1e-12));
    assert_eq!(
        (y(3), y(4), y(8)),
        (1.0, 1.0, 0.0),
        "le sommet et la fin restent"
    );
    assert_eq!(y(1), 0.6, "l'attaque ne bouge pas");
    // DLY insere une marche au debut ; H nul retire le plat.
    let dh = amp::apply(
        &d,
        &amp::Times {
            dly: 0.1,
            hld: 0.0,
            ..r
        },
    );
    assert_eq!(dh.len(), d.len());
    assert_eq!(dh.points()[0].seg, Seg::Step);
    assert!(near(dh.points()[1].x * dh.ms, 100.0, 1e-9));
    let sec = amp::sections(&dh);
    assert_eq!(sec.hold.0, sec.hold.1, "plus de maintien");
    assert_eq!(sec.sus(), dh.sus);
    // R : le relachement seul.
    let r2 = amp::apply(
        &d,
        &amp::Times {
            rel: r.rel * 0.5,
            ..r
        },
    );
    assert!(near(r2.ms, 2000.0 - 0.5 * 1000.0 * 0.5 * 2.0, 1e-9));
}

/// La place d'une voix quand les temps changent : la meme part de la meme
/// section.
#[test]
fn remap_keeps_the_part_of_the_section() {
    let a = amp::free(&times(0.0, 0.1, 0.0, 0.2, 0.5, 0.3));
    let b = amp::free(&times(0.0, 0.4, 0.0, 0.2, 0.5, 0.3));
    // A mi-attaque de a : mi-attaque de b (la meme valeur).
    let xa = 0.05 / (a.ms / 1000.0);
    let xb = amp::remap(&a, &b, xa);
    assert!(near(a.value_at(xa), 0.5, 1e-9));
    assert!(near(b.value_at(xb), 0.5, 1e-9), "{}", b.value_at(xb));
    // Au point SUSTAIN : au point SUSTAIN.
    assert!(near(amp::remap(&a, &b, a.sus_x()), b.sus_x(), 1e-12));
    assert_eq!(amp::remap(&a, &b, 1.0), 1.0);
    assert_eq!(amp::max_after(&a, a.sus_x() + 1e-9), 0.0);
}

/// Le segment en cache rend au bit pres l'evaluation complete : chaque
/// preset, au hasard, en boucle et en enveloppe, refrappe et relachee, des
/// segments de longueur nulle, apres le dernier point.
#[test]
fn the_segment_cache_is_exact() {
    let mut shapes: Vec<Shape> = Preset::ALL.iter().map(|p| p.shape()).collect();
    for p in [Preset::Sine, Preset::ShSteps, Preset::Adsr, Preset::Pluck] {
        let mut s = p.shape();
        s.random = 0.6;
        s.seed = 77;
        if s.mode.loops() {
            s.sync = None;
            s.hz = 333.0;
        }
        shapes.push(s);
    }
    let mut z = Shape::from_points(&[
        Point::line(0.0, 0.2),
        Point::curve(0.3, 0.9, 5.0),
        Point::sine(0.3, 0.1, -0.5),
        Point::step(0.6, 0.7),
        Point::line(0.6, 0.4),
        Point::line(1.0, 0.0),
    ]);
    z.mode = Mode::OneShot;
    z.ms = 3.0;
    shapes.push(z);
    for (k, sh) in shapes.iter().enumerate() {
        let mut c = Core::new(sh);
        for blk in 0..40 {
            c.begin(sh, &clock(blk > 20, 0.25 + blk as f64 * 0.01));
            if blk % 9 == 3 {
                c.strike(sh);
            }
            if blk % 13 == 7 {
                c.release(sh);
            }
            for i in 0..97 {
                c.advance(sh, 1 + (i % 3));
                let slow = c.raw(sh);
                let fast = c.raw_cached(sh);
                assert_eq!(slow.to_bits(), fast.to_bits(), "forme {k} bloc {blk} {i}");
            }
        }
    }
}

/// Le cout du rendu a l'echantillon (`cargo test --release -p cp_shape --
/// --ignored --nocapture bench`) : mesure le 21 decembre, 17 ns par
/// echantillon pour un sinus a 1 kHz (un cosinus), 7 ns pour une scie tiree
/// au hasard (le segment en cache et le chemin court), 1,5 ns pour un ampli
/// tenu a son palier ; 50, 112 et 40 ns avec la seule evaluation complete.
#[test]
#[ignore]
fn bench_render_cost() {
    let mut out = vec![0.0; 32];
    for (name, sh) in [
        ("sine 1k", {
            let mut s = Preset::Sine.shape();
            s.sync = None;
            s.hz = 1000.0;
            s
        }),
        ("adsr", amp::free(&times(0.0, 0.05, 0.0, 0.3, 0.5, 0.3))),
        ("saw rnd", {
            let mut s = Preset::Ramp.shape();
            s.sync = None;
            s.hz = 500.0;
            s.random = 0.5;
            s
        }),
    ] {
        let mut c = Core::new(&sh);
        c.begin(&sh, &clock(false, 0.0));
        c.strike(&sh);
        let n = 48000 * 20;
        let t0 = std::time::Instant::now();
        let mut acc = 0.0;
        for _ in 0..n / 32 {
            c.render(&sh, &mut out);
            acc += out[31];
        }
        let ns = t0.elapsed().as_nanos() as f64 / n as f64;
        eprintln!("{name}: {ns:.1} ns/ech ({acc})");
    }
}

// ---------------------------------------------------------------------------
// La vitesse calee : le bouton RATE parcourt les divisions
// ---------------------------------------------------------------------------

#[test]
fn the_divisions_go_from_slow_to_fast_by_real_length() {
    for bar in [4.0, 3.0, 3.5, 2.0, 5.0, 6.0] {
        let o = rate::ordered(bar);
        // Toutes, une fois chacune.
        let mut idx: Vec<u8> = o.iter().map(|d| d.index()).collect();
        idx.sort();
        assert_eq!(idx, (1..=30).collect::<Vec<u8>>(), "{bar}");
        // De la plus lente a la plus rapide.
        for w in o.windows(2) {
            assert!(w[0].beats(bar) >= w[1].beats(bar), "{bar} : {w:?}");
        }
        assert_eq!(o[0].label(), "8 bars d");
        assert_eq!(o[29].label(), "1/64t");
        // Un rang par division, aller-retour.
        for (r, d) in o.iter().enumerate() {
            assert_eq!(rate::rank(*d, bar), r);
            assert_eq!(rate::at_rank(r, bar), *d);
            assert_eq!(rate::div_at(rate::knob_of(*d, bar), bar), *d);
        }
    }
    // En 4/4, le milieu de la liste : 1/2, 1/4d, 1/2t, 1/4, 1/8d, 1/4t.
    let o = rate::ordered(4.0);
    let half = o.iter().position(|d| d.label() == "1/2").unwrap();
    let names: Vec<&str> = o[half..half + 6].iter().map(|d| d.label()).collect();
    assert_eq!(names, ["1/2", "1/4d", "1/2t", "1/4", "1/8d", "1/4t"]);
    // En 4/4, une mesure avant 1/2d ; en 2/4, 2 bars t (2,67 noires) apres
    // 1/2d (3).
    let r4 = |n: &str, bar: f64| rate::rank(Div::from_name(n).unwrap(), bar);
    assert!(r4("1 bar", 4.0) < r4("1/2 D", 4.0));
    assert!(r4("2 bars T", 2.0) > r4("1/2 D", 2.0));
    assert!(r4("2 bars T", 4.0) < r4("1/2 D", 4.0));
}

#[test]
fn the_synced_knob_snaps_to_the_nearest_division() {
    let bar = 4.0;
    // 30 divisions sur la course : un pas tous les 1/29.
    let step = 1.0 / 29.0;
    let quarter = Div::QUARTER;
    let at = rate::knob_of(quarter, bar);
    assert_eq!(rate::div_at(at + 0.49 * step, bar), quarter);
    assert_eq!(rate::div_at(at - 0.49 * step, bar), quarter);
    assert_ne!(rate::div_at(at + 0.51 * step, bar), quarter);
    // Les bouts, et au-dela.
    assert_eq!(rate::div_at(-1.0, bar).label(), "8 bars d");
    assert_eq!(rate::div_at(2.0, bar).label(), "1/64t");
    assert_eq!(rate::div_at(f64::NAN, bar).label(), "8 bars d");
    // Un geste qui monte : les divisions de plus en plus rapides, jamais
    // de retour en arriere.
    let mut prev = 0.0f64;
    for i in 0..=1000 {
        let d = rate::div_at(i as f64 / 1000.0, bar);
        let len = d.beats(bar);
        if i > 0 {
            assert!(len <= prev, "{i}");
        }
        prev = len;
    }
}

#[test]
fn sync_on_and_off_keep_the_pace() {
    // 2 Hz a 120 : une noire. 0,4 Hz a 120 : 5 noires ; au rapport, 2 bars
    // t (5,33) est la plus proche (1 bar d : 6, 1 bar : 4).
    let mut s = Preset::Sine.shape();
    s.sync = None;
    s.hz = 2.0;
    rate::sync_on(&mut s, 120.0, 4.0);
    assert_eq!(s.sync, Some(Div::QUARTER));
    s.sync = None;
    s.hz = 0.4;
    rate::sync_on(&mut s, 120.0, 4.0);
    assert_eq!(s.sync.map(Div::label), Some("2 bars t"));
    // Eteint : la vitesse de la division (une noire a 90 : 1,5 Hz).
    s.sync = Some(Div::QUARTER);
    rate::sync_off(&mut s, 90.0, 4.0);
    assert_eq!(s.sync, None);
    assert!((s.hz - 1.5).abs() < 1e-12, "{}", s.hz);
    // Une enveloppe : sa duree. 375 ms a 120 : 3/4 de noire, 1/8d.
    let mut e = Preset::Adsr.shape();
    e.ms = 375.0;
    rate::sync_on(&mut e, 120.0, 4.0);
    assert_eq!(e.sync.map(Div::label), Some("1/8d"));
    rate::sync_off(&mut e, 120.0, 4.0);
    assert!((e.ms - 375.0).abs() < 1e-9, "{}", e.ms);
    // Aller-retour : on retombe sur la meme division.
    for d in rate::ordered(4.0) {
        let mut s = Preset::Ramp.shape();
        s.sync = Some(d);
        rate::sync_off(&mut s, 133.0, 4.0);
        rate::sync_on(&mut s, 133.0, 4.0);
        // 8 bars d a 133 : 21,7 s, plus lente que 0,01 Hz : bornee.
        if d.label() != "8 bars d" {
            assert_eq!(s.sync, Some(d), "{}", d.label());
        }
    }
    // Les vitesses extremes restent dans leur course.
    let mut s = Preset::Sine.shape();
    s.sync = Some(Div::from_name("1/64 T").unwrap());
    rate::sync_off(&mut s, 300.0, 4.0);
    assert!(s.hz <= 1000.0 && s.hz > 100.0);
}

#[test]
fn short_and_long_division_names_read_back() {
    for i in 1..=30u8 {
        let d = Div::new(i).unwrap();
        assert_eq!(Div::from_name(d.name()), Some(d));
        assert_eq!(Div::from_name(d.label()), Some(d), "{}", d.label());
    }
    assert_eq!(Div::from_name("1/4d").map(Div::name), Some("1/4 D"));
    assert_eq!(Div::from_name("2 bars t").map(Div::name), Some("2 bars T"));
    // Le texte d'une forme garde le nom long.
    let mut s = Preset::Sine.shape();
    s.sync = Div::from_name("1/8t");
    assert!(s.to_text().contains("sync 1/8 T"));
}

/// L'etat garde du JSFX, ecrit comme son `@serialize` (32 bits : la version,
/// puis par slot la boite, le nombre de points, SUSTAIN, la phase et 64
/// points) rend les points de chaque slot, a leurs decimales.
#[test]
fn the_kept_state_gives_its_points_back() {
    let raw: [[f32; 4]; 3] = [
        [0.0, 0.2, 0.0, -3.5],
        [0.37, 0.91, 2.0, 0.4],
        [1.0, 0.1, 0.0, 0.0],
    ];
    let q = |x: f32| (f64::from(x) * 1e6).round() / 1e6;
    let want = Shape::from_points(
        &raw.map(|p| Point::new(q(p[0]), q(p[1]), Seg::from_code(q(p[2]), q(p[3])))),
    );
    let mut v: Vec<f32> = vec![1.0];
    for slot in 0..16 {
        // Le slot 3 est illisible : un nombre de points impossible.
        let n = if slot == 2 { 0.0 } else { 3.0 };
        v.extend([7.0, n, 1.0, 0.25]);
        v.extend(raw.iter().flatten());
        v.extend(vec![0.0; (crate::MAX_POINTS - raw.len()) * 4]);
    }
    let ser: Vec<u8> = v.iter().flat_map(|x| x.to_le_bytes()).collect();
    let got = crate::jsfx::points_of_ser(&ser);
    assert_eq!(got.len(), 16);
    assert!(got[2].is_none());
    let one = got[0].as_ref().unwrap();
    assert_eq!(one.points(), want.points());
    assert_eq!((one.sus, one.phase), (1, 0.25));
    // Rien a lire : aucune forme, jamais une panne.
    assert!(crate::jsfx::points_of_ser(&[]).is_empty());
    assert!(crate::jsfx::points_of_ser(&ser[..7]).is_empty());
}
