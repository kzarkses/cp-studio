//! UN EFFET SEUL dans sa fenetre : chaque effet maison y a son affichage,
//! ses boutons et sa queue, tout tient dans la fenetre neuve, l'affichage
//! suit la taille, les gestes restent ceux du device ; des planches
//! (`%TEMP%\cp_fxc_solo_*.png`).

use super::device::house_row;
use super::*;
use crate::solo_size;
use cp_fxc::house::{ALL, Kind};

fn one(kind: Kind, set: &[(usize, f64)]) -> World {
    let mut w = world();
    w.t = Track::default();
    w.fx = vec![house_row("{H}", kind, set)];
    w
}

/// Ce que le module donne : la piste, l'effet, ses modulations. Pas de
/// sequenceur, pas de Source.
fn solo_data<'a>(w: &'a World, p: &'a cp_fxc::links::Plan) -> Data<'a> {
    Data {
        seq: None,
        ..data(w, p)
    }
}

fn plan0(w: &World) -> cp_fxc::links::Plan {
    plan(&w.t, &chain(), &Ctx::default())
}

#[test]
fn every_house_effect_fits_its_own_window() {
    for scale in [1.0f32, 1.25, 1.5, 2.0] {
        let th = Theme::dark(scale);
        for kind in ALL {
            let w = one(kind, &[]);
            let p = plan0(&w);
            let d = solo_data(&w, &p);
            let (ww, wh) = solo_size(&d, &w.fx[0], &th);
            assert!(
                ww <= 1000.0 * scale && wh <= 620.0 * scale,
                "{kind:?} {ww} x {wh}"
            );
            let mut v = View::solo();
            v.layout(&d, &th, ww, wh);
            for i in v.items() {
                assert!(
                    i.r.x >= -0.5
                        && i.r.y >= -0.5
                        && i.r.right() <= ww + 0.5
                        && i.r.bottom() <= wh + 0.5
                        || i.r.x < -500.0,
                    "{kind:?} a {scale} : {:?} {:?} dans {ww} x {wh}",
                    i.ctl,
                    i.r
                );
            }
            for k in kind.spec().knobs {
                let key = pkey("{H}", k.p);
                assert!(
                    v.items().iter().any(|i| i.ctl == Ctl::Knob(key.clone())),
                    "{kind:?} : {}",
                    k.label
                );
            }
            let disp = rect(&v, &Ctl::DevBand("{H}".into()));
            assert!(
                disp.h >= 180.0 * scale,
                "{kind:?} : un grand affichage ({})",
                disp.h
            );
            // Rien ne se recouvre : boutons, cases, affichage.
            let hot: Vec<_> = v
                .items()
                .iter()
                .filter(|i| i.ctl != Ctl::None && i.r.w > 0.0)
                .collect();
            for (i, a) in hot.iter().enumerate() {
                for c in &hot[i + 1..] {
                    let over = a.r.x + 0.5 < c.r.right()
                        && c.r.x + 0.5 < a.r.right()
                        && a.r.y + 0.5 < c.r.bottom()
                        && c.r.y + 0.5 < a.r.bottom();
                    assert!(!over, "{kind:?} : {:?} sur {:?}", a.ctl, c.ctl);
                }
            }
        }
    }
}

#[test]
fn the_display_follows_the_window_and_the_knobs_come_first() {
    let th = Theme::dark(1.0);
    let w = one(Kind::Filter, &[]);
    let p = plan0(&w);
    let d = solo_data(&w, &p);
    let (ww, wh) = solo_size(&d, &w.fx[0], &th);
    let mut v = View::solo();
    v.layout(&d, &th, ww, wh);
    let a = rect(&v, &Ctl::DevBand("{H}".into()));
    v.layout(&d, &th, ww + 200.0, wh + 150.0);
    let b = rect(&v, &Ctl::DevBand("{H}".into()));
    assert!((b.w - a.w - 200.0).abs() < 1.5 && (b.h - a.h - 150.0).abs() < 1.5);
    // Trop basse : l'affichage s'efface, les boutons restent.
    v.layout(&d, &th, ww, wh - a.h);
    let gone = !v.items().iter().any(|i| matches!(i.ctl, Ctl::DevBand(_)));
    assert!(gone);
    assert!(v.items().iter().any(|i| i.ctl == Ctl::Knob(pkey("{H}", 0))));
}

#[test]
fn the_gestures_are_those_of_a_device() {
    let th = Theme::dark(1.0);
    let mut w = one(Kind::Filter, &[]);
    // La coupure suit une forme : un clic n'ouvre pas de popover ici.
    let mut ps = PState {
        sel: true,
        base: 0.5,
        ..PState::default()
    };
    ps.add_source(301).unwrap();
    w.t.params.insert(pkey("{H}", 0), ps);
    let p = plan0(&w);
    let d = solo_data(&w, &p);
    let (ww, wh) = solo_size(&d, &w.fx[0], &th);
    let mut v = View::solo();
    v.layout(&d, &th, ww, wh);
    let cut = Ctl::Knob(pkey("{H}", 0));
    let r = rect(&v, &cut);
    let (x, y) = (r.cx(), r.cy());
    // Tirer : sa valeur, puis la fin du geste.
    assert_eq!(v.event(&down(x, y, Button::Left, none())), None);
    let a = v.event(&mv(x, y - 40.0, none()));
    assert!(
        matches!(&a, Some(Act::Value(c, n)) if *c == cut && *n > 0.5),
        "{a:?}"
    );
    assert_eq!(
        v.event(&up(x, y - 40.0, Button::Left, none())),
        Some(Act::End(cut.clone()))
    );
    // Un clic simple : rien.
    v.event(&down(x, y, Button::Left, none()));
    assert_eq!(v.event(&up(x, y, Button::Left, none())), None);
    // Double-clic : le defaut.
    let dbl = Ev::Down {
        x,
        y,
        b: Button::Left,
        dbl: true,
        mods: none(),
    };
    assert_eq!(v.event(&dbl), Some(Act::Reset(cut.clone())));
    // Clic droit : le menu, sur un bouton comme sur l'affichage.
    let a = v.event(&down(x, y, Button::Right, none()));
    assert_eq!(a, Some(Act::Menu(cut, x, y)));
    v.event(&up(x, y, Button::Right, none()));
    let band = Ctl::DevBand("{H}".into());
    let r = rect(&v, &band);
    let a = v.event(&down(r.cx(), r.cy(), Button::Right, none()));
    assert_eq!(a, Some(Act::Menu(band, r.cx(), r.cy())));
    v.event(&up(r.cx(), r.cy(), Button::Right, none()));
    // Une case de la queue : sa valeur, puis la fin.
    let set = v
        .items()
        .iter()
        .find_map(|i| match &i.ctl {
            Ctl::FxSet(k, n) if *n > 0.3 => Some((i.r, k.clone(), *n)),
            _ => None,
        })
        .unwrap();
    let (x, y) = (set.0.cx(), set.0.cy());
    v.event(&down(x, y, Button::Left, none()));
    let a = v.event(&up(x, y, Button::Left, none()));
    assert_eq!(a, Some(Act::Value(Ctl::Knob(set.1.clone()), set.2)));
    assert_eq!(v.take_pending(), vec![Act::End(Ctl::Knob(set.1))]);
    // Les deux verbes : contourner, la fenetre de REAPER.
    for k in [0u8, 1] {
        let c = Ctl::FxVerb("{H}".into(), k);
        let r = rect(&v, &c);
        v.event(&down(r.cx(), r.cy(), Button::Left, none()));
        let a = v.event(&up(r.cx(), r.cy(), Button::Left, none()));
        assert_eq!(a, Some(Act::Click(c, none())));
    }
}

/// Un effet, ses reglages poses, le nom de son image.
type Shot = (Kind, &'static [(usize, f64)], &'static str);

#[test]
fn the_page_of_a_few_effects() {
    let shots: &[Shot] = &[
        (Kind::Filter, &[(0, 1000.0), (1, 20.0)], "filter"),
        (Kind::Compressor, &[(0, -18.0), (1, 4.0)], "comp"),
        (Kind::Delay, &[(1, 4.0), (2, 40.0), (6, 35.0)], "delay"),
        (Kind::Reverb, &[], "reverb"),
        (Kind::TranceGate, &[(3, 0.42)], "gate"),
        (Kind::Distortion, &[(0, 12.0), (1, 2.0)], "dist"),
        (Kind::Granular, &[], "granular"),
        (Kind::Eq3, &[], "eq3"),
    ];
    for (kind, set, name) in shots {
        let mut w = one(*kind, set);
        if *kind == Kind::Compressor {
            w.fx[0].meters = vec![(7, -6.2), (8, -12.0), (9, 42.0)];
        }
        let mut ps = PState {
            sel: true,
            base: 0.55,
            ..PState::default()
        };
        ps.add_source(301).unwrap();
        ps.srcs[0].depth = 0.25;
        w.t.params.insert(pkey("{H}", kind.spec().knobs[0].p), ps);
        let p = plan0(&w);
        let d = solo_data(&w, &p);
        let th = his_theme();
        let (ww, wh) = solo_size(&d, &w.fx[0], &th);
        let mut b = Bench::new(ww as i32, wh as i32);
        b.th = th;
        b.shot(&mut View::solo(), &d, &format!("solo_{name}"));
    }
}

/// EQ 3 : ce qui entre en gris, ce qui sort par-dessus, derriere la courbe.
/// Une image de spectre ne change que l'affichage.
#[test]
fn the_sound_behind_the_curve_of_eq3() {
    let mut w = one(Kind::Eq3, &[(0, 8.0), (1, -9.0), (2, 5.0)]);
    let pre = |t: f32| -> Option<std::sync::Arc<Vec<f32>>> {
        let n = crate::SPEC_N;
        let db = |k: usize| {
            let x = k as f32 / n as f32;
            let peaks = ((x * 60.0 + t).sin() * 7.0) + ((x * 23.0).sin() * 5.0);
            -22.0 - 30.0 * (x - 0.3).max(0.0) - 60.0 * (0.12 - x).max(0.0) * 4.0 + peaks
        };
        Some(std::sync::Arc::new((0..n).map(db).collect()))
    };
    let th = his_theme();
    let p = plan0(&w);
    let (ww, wh) = solo_size(&solo_data(&w, &p), &w.fx[0], &th);
    let mut b = Bench::new(ww as i32, wh as i32);
    b.th = th;
    let mut v = View::solo();
    w.fx[0].spec = pre(0.0);
    b.shot(&mut v, &solo_data(&w, &p), "solo_eq3_sound");
    // L'image suivante : le spectre a bouge, rien d'autre.
    let before = v.items().to_vec();
    w.fx[0].spec = pre(1.0);
    v.layout(&solo_data(&w, &p), &b.th, ww, wh);
    assert_eq!(before.len(), v.items().len());
    let moved: Vec<&Ctl> = (before.iter().zip(v.items()))
        .filter(|(a, b)| a != b)
        .map(|(_, b)| &b.ctl)
        .collect();
    assert!(matches!(moved[..], [Ctl::DevBand(_)]), "{moved:?}");
}
