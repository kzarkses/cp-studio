use super::*;
use crate::house::{self, Kind};
use crate::model::{Track, pkey};
use crate::roll::{AXES, Rng, roll_slot};
use crate::rollall::{
    AREAS, Cand, Ctx, Lane, Law, Mode, World, key, new_pace, plan, roll_steps, shape_cands,
};
use crate::rollfx;
use crate::seqclip::PITCH;

#[test]
fn each_kind_starts_as_the_mockup_says() {
    let r = RollSets::default();
    assert_eq!(r.kind(), RollKind::Musical);
    let amount = KINDS.map(|k| r.set(k).intensity);
    assert_eq!(amount, [0.6, 0.8, 1.0]);
    for k in KINDS {
        let s = r.set(k);
        assert_eq!(s.kind, k);
        assert!(!s.edited() && !s.fx_on && s.batch == 4 && s.count == 0);
        assert!(s.area_on(Area::Fx) && s.area_on(Area::Src) && s.area_on(Area::Shp));
        // Le sequenceur n'est pas a Sound design ; la chaine, a Apocalypse.
        assert_eq!(s.area_on(Area::Seq), k != RollKind::Design);
        assert_eq!(s.area_on(Area::Chain), k == RollKind::Apocalypse);
        assert_eq!(s.is_armed(Axis::Xy), k != RollKind::Musical);
        assert_eq!(RollKind::from_key(k.key()), Some(k));
        assert!(AREAS.iter().all(|a| k.word(*a, "C Minor").len() < 12));
    }
    let a = r.set(RollKind::Apocalypse);
    assert!(AXES.iter().all(|x| a.is_armed(*x)));
}

#[test]
fn a_kind_keeps_its_own_settings() {
    let mut r = RollSets::default();
    r.set_area(Area::Mac, true);
    r.intensity = 0.33;
    r.lock_touched = true;
    assert!(r.edited());
    assert!(r.choose(RollKind::Design) && !r.choose(RollKind::Design));
    assert_eq!(r.intensity, 0.8);
    // Ce qui est une habitude suit, sans compter pour une retouche.
    assert!(r.lock_touched && !r.edited());
    r.choose(RollKind::Musical);
    assert_eq!(r.intensity, 0.33);
    r.reset(RollKind::Musical);
    assert!(!r.edited() && r.lock_touched && !r.area_on(Area::Mac));
}

/// Un effet maison, ses boutons a leur defaut, comme le module les donne.
fn fx(kind: RollKind, k: Kind) -> Vec<Cand> {
    let of = |(p, s): (usize, &crate::jsfx::Slider)| {
        let law = Law::House { kind: k, p };
        let safe = rollfx::safe(kind, k, p);
        let c = Cand::new(pkey(&format!("{{{k:?}}}"), p), k.norm_default(p), law);
        (!house::is_aside(&s.label)).then(|| c.with_safe(safe))
    };
    k.sliders().iter().enumerate().filter_map(of).collect()
}

/// Do mineur, la tonique en do, 100 a la noire.
fn minor() -> Ctx {
    Ctx {
        degrees: vec![0, 2, 3, 5, 7, 8, 10],
        root: 0,
        bpm: 100.0,
        bar: 4.0,
    }
}

#[test]
fn musical_effects_land_on_the_scale_and_the_grid() {
    let ctx = minor();
    let w = World {
        knobs: house::ALL
            .iter()
            .flat_map(|k| fx(RollKind::Musical, *k))
            .collect(),
        ..World::default()
    };
    let mut rng = Rng::new(5);
    let mut seen = std::collections::BTreeSet::new();
    for mode in [Mode::Variation, Mode::Fresh] {
        let s = Settings {
            mode,
            intensity: 1.0,
            ..Settings::of(RollKind::Musical)
        };
        for _ in 0..60 {
            let p = plan(&w, &Track::default(), &s, &ctx, &mut rng, true).knobs;
            for (key, v) in &p {
                let c = w.knobs.iter().find(|c| c.key == *key).unwrap();
                let Law::House { kind, p: i } = c.law else {
                    unreachable!()
                };
                assert_ne!(rollfx::mask(kind) & RollKind::Musical.bit(), 0, "{kind:?}");
                let raw = kind.value(i, *v);
                let period = |ms: f64| ctx.divisions().iter().any(|d| (d - ms).abs() < 1e-3);
                let ok = match rollfx::sense(kind, i) {
                    Some(rollfx::Sense::Interval) => ctx.shifts(raw.round() as i32),
                    Some(rollfx::Sense::Note) => ctx.in_scale(raw.round() as i32, true),
                    Some(rollfx::Sense::NoteHz) => {
                        let m = 69.0 + 12.0 * (raw / 440.0).log2();
                        (m - m.round()).abs() < 0.02 && ctx.in_scale(m.round() as i32, true)
                    }
                    Some(rollfx::Sense::Ms) => period(raw / 1000.0),
                    Some(rollfx::Sense::Rate) => period(1.0 / raw),
                    Some(rollfx::Sense::Beats(l)) => {
                        let b = l[(raw.round() as usize).min(l.len() - 1)];
                        b != 0.0 && (b < 0.0 || (b * 32.0).fract() == 0.0)
                    }
                    Some(rollfx::Sense::Chord) | None => true,
                };
                assert!(ok, "{kind:?} {i} : {raw}");
                seen.insert((kind, i));
            }
            // L'accord du Resonator est de la gamme, sur sa note.
            let of = |i: usize| {
                let k = pkey("{Resonator}", i);
                let v = p.iter().find(|x| x.0 == k).map(|x| x.1);
                Kind::Resonator.value(i, v.unwrap_or(Kind::Resonator.norm_default(i)))
            };
            let (n, c) = (of(0).round() as i32, of(1).round() as usize);
            assert!(
                house::CHORDS[c]
                    .iter()
                    .all(|st| ctx.in_scale(n + *st as i32, true)),
                "{n} {c}"
            );
        }
    }
    assert!(seen.contains(&(Kind::Delay, 1)) && seen.contains(&(Kind::Chorus, 0)));
}

#[test]
fn a_hand_chosen_range_wins_over_the_scale() {
    let ctx = minor();
    let k = Kind::Pitch;
    let at = |st: f64| k.norm(0, st);
    // Trois a six demi-tons : aucune transposition juste dedans.
    let mut t = Track::default();
    let key = pkey("{Pitch}", 0);
    let r = t.knob_mut(&key);
    (r.lo, r.hi, r.include) = (at(3.0), at(6.0), Some(true));
    let w = World {
        knobs: fx(RollKind::Musical, k),
        ..World::default()
    };
    let s = Settings {
        mode: Mode::Fresh,
        intensity: 1.0,
        ..Settings::of(RollKind::Musical)
    };
    let mut rng = Rng::new(9);
    for _ in 0..50 {
        let p = plan(&w, &t, &s, &ctx, &mut rng, true).knobs;
        let v = p.iter().find(|x| x.0 == key).expect("choisi a la main").1;
        assert!((at(3.0) - 1e-6..=at(6.0) + 1e-6).contains(&v), "{v}");
    }
}

#[test]
fn shapes_go_as_fast_as_the_kind_lets_them() {
    let mut rng = Rng::new(3);
    for (k, top) in [
        (RollKind::Design, DESIGN_HZ),
        (RollKind::Apocalypse, APOCALYPSE_HZ),
    ] {
        let mut hz: Vec<f64> = Vec::new();
        let mut synced = 0;
        for _ in 0..400 {
            match new_pace(k, &mut rng) {
                crate::rollall::Pace::Free(x) => hz.push(x),
                crate::rollall::Pace::Div(_) => synced += 1,
            }
        }
        let max = hz.iter().fold(0.0, |a: f64, b| a.max(*b));
        assert!(max <= top && max > top * 0.8 && synced > 60, "{k:?} {max}");
    }
    // Musical : toujours calee, une forme libre comprise.
    let mut free = cp_shape::Preset::Sine.shape();
    (free.sync, free.hz) = (None, 3.3);
    let w = World {
        knobs: shape_cands(1, &free, 500.0),
        shapes: vec![(1, free)],
        ..World::default()
    };
    for mode in [Mode::Variation, Mode::Fresh] {
        let s = Settings {
            mode,
            ..Settings::of(RollKind::Musical)
        };
        for _ in 0..60 {
            let p = plan(&w, &Track::default(), &s, &minor(), &mut rng, false);
            let sh = &p.shapes.first().expect("la forme bouge").1;
            let d = sh.sync.expect("calee");
            assert_ne!(d.index() % 3, 0, "un triolet");
        }
    }
    for _ in 0..60 {
        let r = roll_slot(&Settings::of(RollKind::Musical), &mut rng);
        assert!(r.sync.is_some_and(|k| k > 0) && r.rate.is_none());
    }
}

#[test]
fn musical_steps_lean_on_the_chord_and_keep_the_beat() {
    let lanes = |l: usize, lo: f64, hi: f64, bools: bool| Lane {
        l,
        vals: vec![0.0; 16],
        lo,
        hi,
        dice: 1.0,
        bools,
        int: true,
    };
    let list = [lanes(PITCH, -7.0, 14.0, false), lanes(0, 0.0, 0.5, true)];
    let share = |kind: RollKind| {
        let s = Settings {
            mode: Mode::Fresh,
            intensity: 1.0,
            ..Settings::of(kind)
        };
        let mut rng = Rng::new(8);
        let (mut tone, mut all, mut beat, mut beats) = (0, 0, 0, 0);
        for _ in 0..400 {
            for (l, k, v) in roll_steps(&list, &s, &minor(), &mut rng) {
                if l == PITCH {
                    all += 1;
                    tone += i32::from((v as i32).rem_euclid(7) % 2 == 0);
                } else if k % 4 == 0 {
                    beat += i32::from(v == 1.0);
                }
            }
            beats += 4;
        }
        (
            f64::from(tone) / f64::from(all),
            f64::from(beat) / f64::from(beats),
        )
    };
    let (m, d) = (share(RollKind::Musical), share(RollKind::Design));
    assert!(m.0 > d.0 + 0.1, "{m:?} {d:?}");
    assert!(m.1 > d.1, "{m:?} {d:?}");
}

#[test]
fn a_foreign_pitch_is_left_alone_in_musical() {
    for n in [
        "Pitch",
        "Semitones",
        "Osc 1 Fine Tune",
        "Shift",
        "Transpose",
    ] {
        assert!(tonal(n) && !RollKind::Musical.named(n).rolls(), "{n}");
        assert!(RollKind::Design.named(n).rolls(), "{n}");
    }
    for n in ["Cutoff", "Attune Depth", "Drive", "Decay"] {
        assert!(RollKind::Musical.named(n).rolls(), "{n}");
    }
    // Un effet qui sort de la gamme : seulement choisi a la main.
    assert!(!rollfx::safe(RollKind::Musical, Kind::RingMod, 0).rolls());
    assert!(rollfx::safe(RollKind::Design, Kind::RingMod, 0).rolls());
    assert!(house::ALL.iter().all(|k| rollfx::mask(*k) != 0));
    // La Source : le desaccord et le bruit restent sages.
    let det = cp_source::layer_param(0, cp_source::g::DETUNE);
    let hi = |k: RollKind| k.src(det, None).span().map_or(1.0, |s| s.1);
    assert!(hi(RollKind::Musical) < hi(RollKind::Design));
    assert!(hi(RollKind::Design) < hi(RollKind::Apocalypse));
    assert!(key::parse(&key::src(det)).is_some());
}
