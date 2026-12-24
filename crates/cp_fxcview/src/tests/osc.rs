//! Les trois oscillateurs de la Source (la maquette `Osc.dc.html`) : la meme
//! taille et les memes places dans les quatre modes, les deux largeurs, ce
//! qui est sans effet, les gestes de l'affichage ; planches
//! `%TEMP%\cp_fxc_osc_*.png`.

use super::*;
use crate::osc::Live;
use crate::rollui;
use cp_fxc::rollall::key;
use cp_source::{LAYERS, Mode, PARAMS, g, layer_param, layer_x, p, x};

fn js() -> Js {
    Js {
        raw: PARAMS.iter().map(|(_, v)| *v).collect(),
        norm: PARAMS.iter().map(|(_, v)| *v).collect(),
        enabled: true,
    }
}

fn mode_v(m: Mode) -> f64 {
    let i = Mode::ALL.iter().position(|q| *q == m).unwrap();
    (i as f64 + 0.5) / 4.0
}

/// A en sinus avec de la FM ; B eteint, une table qui la module ; C un son
/// boucle.
fn rich() -> Js {
    let mut j = js();
    for (i, v) in [
        (layer_param(0, g::SHAPE), 0.12),
        (layer_x(0, x::FM), 0.42),
        (layer_param(1, g::MODE), mode_v(Mode::Wavetable)),
        (layer_param(1, g::POSITION), 0.4),
        (layer_param(1, g::WARP), 0.15),
        (layer_param(1, g::PITCH), 0.75),
        (layer_param(1, g::VOICES), 0.34),
        (layer_param(2, g::MODE), mode_v(Mode::Sample)),
        (layer_param(2, g::START), 0.06),
        (layer_param(2, g::LENGTH), 0.8),
        (layer_param(2, g::LOOP), 1.0),
        (layer_x(2, x::LOOP_START), 0.35),
        (layer_x(2, x::LOOP_END), 0.86),
        (layer_x(2, x::XFADE), 0.35),
        (layer_x(2, x::NOISE), 0.15),
        (p::B_ON, 0.0),
        (p::C_ON, 1.0),
    ] {
        j.norm[i] = v;
        j.raw[i] = v;
    }
    j
}

fn wave() -> Vec<f32> {
    (0..256)
        .map(|i| {
            let t = i as f32 / 256.0;
            (-3.0 * t).exp() * (0.4 + 0.6 * (i as f32 * 1.7).sin().abs())
        })
        .collect()
}

/// Seulement la Source, dans `w` x `h`.
fn source_view(cards: bool) -> View {
    let mut v = View::new();
    v.layout_class = 1;
    v.layout = cp_ui::layout::Layout::from_text("tabs(source)").unwrap();
    v.layouts[1] = v.layout.clone();
    v.osc_cards = cards;
    v
}

/// Les places relatives de tous les elements d'un oscillateur (la carte et
/// ses parts), pour les comparer d'un mode a l'autre.
fn card(v: &View, l: usize) -> R {
    rect(v, &Ctl::SourceBand(crate::band::GEN + l as u8))
}

#[test]
fn an_oscillator_keeps_its_size_and_its_places_in_every_mode() {
    let w = world();
    let p_ = plan(&w.t, &chain(), &Ctx::default());
    let th = Theme::dark(1.0);
    for cards in [false, true] {
        let mut seen: Vec<Vec<(f32, f32, f32, f32)>> = Vec::new();
        for m in Mode::ALL {
            let mut j = js();
            for l in 0..LAYERS {
                j.norm[layer_param(l, g::MODE)] = mode_v(m);
            }
            let d = Data {
                source: Some(&j),
                ..data(&w, &p_)
            };
            let mut v = source_view(cards);
            v.show_panel("source");
            v.layout(&d, &th, 1000.0, 1100.0);
            v.show_panel("source");
            v.layout(&d, &th, 1000.0, 1100.0);
            // Ce que tous les modes ont, a la meme place.
            let mut at = Vec::new();
            for l in 0..LAYERS {
                let c = card(&v, l);
                at.push((c.x, c.y, c.w, c.h));
                for q in [
                    Ctl::Js(SRC, layer_param(l, g::PITCH)),
                    Ctl::Js(SRC, layer_x(l, x::FINE)),
                    Ctl::Js(SRC, layer_x(l, x::NOISE)),
                    Ctl::Js(SRC, layer_x(l, x::COLOR)),
                    Ctl::Js(SRC, layer_x(l, x::FM)),
                    Ctl::Js(SRC, layer_x(l, x::PAN)),
                    Ctl::Js(SRC, layer_param(l, g::LEVEL)),
                    Ctl::OscArea(l as u8),
                    Ctl::JsSet(SRC, layer_param(l, g::MODE), 0),
                ] {
                    let r = rect(&v, &q);
                    assert!(
                        r.x >= c.x
                            && r.right() <= c.right() + 0.5
                            && r.bottom() <= c.bottom() + 0.5,
                        "{q:?} deborde ({cards})"
                    );
                    at.push((r.x, r.y, r.w, r.h));
                }
            }
            seen.push(at);
        }
        for s in &seen[1..] {
            assert_eq!(&seen[0], s, "cartes : {cards}");
        }
        // Les trois : la meme taille.
        let k = seen[0].len() / LAYERS;
        for l in 1..LAYERS {
            assert_eq!(seen[0][0].2, seen[0][l * k].2);
            assert_eq!(seen[0][0].3, seen[0][l * k].3);
        }
    }
}

#[test]
fn the_oscillators_sheets() {
    let w = world();
    let p_ = plan(&w.t, &chain(), &Ctx::default());
    let th = Theme::dark(1.0);
    let wv = wave();
    let j = rich();
    let start = js();
    let mut grain = rich();
    grain.norm[layer_param(0, g::MODE)] = mode_v(Mode::Granular);
    grain.norm[layer_param(0, g::POSITION)] = 0.42;
    for (name, j, cards, ww, hh) in [
        ("lines", &j, false, 970, 480),
        ("cards", &j, true, 970, 480),
        ("start", &start, false, 970, 480),
        ("grain", &grain, true, 970, 480),
        ("tight", &grain, false, 840, 480),
        ("narrow", &j, false, 330, 1300),
    ] {
        let d = Data {
            source: Some(j),
            source_samples: ["Pad", "", "Kick 01"],
            source_waves: [&wv, &[], &wv],
            ..data(&w, &p_)
        };
        let mut v = source_view(cards);
        v.layout(&d, &th, ww as f32, hh as f32);
        v.show_panel("source");
        let mut b = Bench::new(ww, hh);
        b.th = his_theme();
        b.shot(&mut v, &d, &format!("osc_{name}"));
        // Trois oscillateurs, trois boutons d'allumage.
        for l in 0..LAYERS {
            card(&v, l);
            rect(&v, &Ctl::SourceLayerSwitch(l as u8));
        }
    }
}

#[test]
fn what_is_heard_and_what_has_no_effect() {
    let still = |_: usize| false;
    let j = rich();
    let lv = Live {
        j: &j,
        moved: &still,
    };
    // B est eteint mais module A : il compte, pas son niveau.
    assert!(!lv.on(1) && lv.feeds(1) == [0] && lv.heard(1));
    assert!(lv.acts(layer_param(1, g::POSITION)));
    assert!(!lv.acts(layer_param(1, g::LEVEL)));
    assert!(!lv.acts(layer_x(1, x::PAN)));
    // Une voix : ni Detune ni Spread ; sans bruit, pas de couleur.
    assert!(!lv.acts(layer_param(0, g::DETUNE)) && !lv.acts(layer_x(0, x::SPREAD)));
    assert!(lv.acts(layer_param(1, g::DETUNE)));
    assert!(!lv.acts(layer_x(0, x::COLOR)) && lv.acts(layer_x(2, x::COLOR)));
    // Un reglage d'un autre mode.
    assert!(!lv.acts(layer_param(0, g::START)) && lv.acts(layer_param(2, g::START)));
    // Un lien sur Noise : Color s'entend.
    let noise = layer_x(0, x::NOISE);
    let by_link = |i: usize| i == noise;
    let lk = Live {
        j: &j,
        moved: &by_link,
    };
    assert!(lk.acts(layer_x(0, x::COLOR)));
    // Sans FM sur A, B eteint ne s'entend plus.
    let mut j2 = rich();
    j2.norm[layer_x(0, x::FM)] = 0.0;
    let lv = Live {
        j: &j2,
        moved: &still,
    };
    assert!(!lv.heard(1) && !lv.acts(layer_param(1, g::POSITION)));
}

#[test]
fn a_filter_off_dims_its_knobs() {
    use cp_fxc::rollsafe::FILTER_KNOBS;
    let still = |_: usize| false;
    let mut j = rich();
    for (ty, off) in [(0.0, false), (5.5 / 6.0, true)] {
        j.norm[p::FILTER_TYPE] = ty;
        let lv = Live {
            j: &j,
            moved: &still,
        };
        for i in FILTER_KNOBS {
            assert_eq!(lv.idle(i).is_some(), off, "{i}");
        }
        // DRIVE sature avant le filtre : il s'entend toujours.
        assert!(lv.acts(p::DRIVE));
    }
    // Un lien qui mene le type : le filtre se rallume tout seul.
    let by_link = |i: usize| i == p::FILTER_TYPE;
    let lv = Live {
        j: &j,
        moved: &by_link,
    };
    assert!(lv.acts(p::CUTOFF));
}

fn case(i: usize, k: usize) -> f64 {
    cp_source::enum_value(i, k).unwrap()
}

/// La FM va ou l'on veut : qui s'entend suit la source et la sorte.
#[test]
fn fm_goes_where_its_source_says() {
    use cp_source::{fm_from, fm_type};
    let still = |_: usize| false;
    let mut j = js();
    j.norm[layer_x(0, x::FM)] = 0.5;
    let feeds = |j: &Js| {
        let lv = Live { j, moved: &still };
        [0, 1, 2].map(|l| (lv.heard(l), lv.feeds(l)))
    };
    // Au premier jour : A par B.
    assert_eq!(
        feeds(&j),
        [(true, vec![]), (true, vec![0]), (false, vec![])]
    );
    // A par C : B se tait. C par A : personne ne tourne en rond.
    j.norm[fm_from(0)] = case(fm_from(0), 2);
    j.norm[fm_from(2)] = case(fm_from(2), 0);
    j.norm[layer_x(2, x::FM)] = 0.5;
    assert_eq!(
        feeds(&j),
        [(true, vec![2]), (false, vec![]), (true, vec![0])]
    );
    // Par le bruit : A seul.
    j.norm[fm_from(0)] = case(fm_from(0), 3);
    assert_eq!(
        feeds(&j),
        [(true, vec![]), (false, vec![]), (false, vec![])]
    );
    // Des grains : l'anneau et l'amplitude, pas la phase.
    j.norm[fm_from(0)] = case(fm_from(0), 1);
    j.norm[layer_param(0, g::MODE)] = mode_v(Mode::Granular);
    let acts = |j: &Js| Live { j, moved: &still }.acts(layer_x(0, x::FM));
    assert!(!acts(&j) && !feeds(&j)[1].0);
    j.norm[fm_type(0)] = case(fm_type(0), 3);
    assert!(acts(&j) && feeds(&j)[1].0);
    // Un plugin d'avant : A par B, en phase.
    j.norm.truncate(p::FM_FROM);
    j.raw.truncate(p::FM_FROM);
    j.norm[layer_param(0, g::MODE)] = mode_v(Mode::Osc);
    assert_eq!(feeds(&j)[1], (true, vec![0]));
}

/// L'onde dessinee est celle qu'on entend : elle suit la source et le type.
#[test]
fn the_drawn_wave_follows_the_fm() {
    use cp_source::{fm_from, fm_type};
    let mut j = js();
    let line = |j: &Js| crate::source::gen_disp(j, 0, Mode::Osc, &[]).line;
    let plain = line(&j);
    j.norm[layer_x(0, x::FM)] = 0.6;
    j.norm[layer_param(1, g::PITCH)] = 0.8;
    let mut seen = vec![plain];
    for from in 0..4 {
        for ty in 0..5 {
            j.norm[fm_from(0)] = case(fm_from(0), from);
            j.norm[fm_type(0)] = case(fm_type(0), ty);
            let l = line(&j);
            assert_eq!(l.len(), seen[0].len());
            assert!(
                l.iter()
                    .all(|p| p.0.is_finite() && (0.0..=1.0).contains(&p.1))
            );
            // Deux fois la meme image : rien ne scintille.
            assert_eq!(l, line(&j));
            assert!(!seen.contains(&l), "from {from}, type {ty}");
            seen.push(l);
        }
    }
}

/// Le clic droit sur FM : d'ou, et comment ; un clic regle, le menu reste.
#[test]
fn the_fm_knob_menu_sets_its_source_and_its_type() {
    use cp_source::{fm_from, fm_type};
    let w = world();
    let mut j = rich();
    j.norm[fm_type(0)] = case(fm_type(0), 3);
    j.norm[fm_from(0)] = case(fm_from(0), 2);
    let waves = wave();
    let mut bench = Bench::new(960, 760);
    let mut v = source_view(true);
    let pl = plan(&w.t, &chain(), &Ctx::default());
    macro_rules! shot {
        ($n:expr) => {
            bench.shot(
                &mut v,
                &Data {
                    source: Some(&j),
                    source_waves: [&waves, &waves, &waves],
                    ..data(&w, &pl)
                },
                $n,
            )
        };
    }
    shot!("fm_knobs");
    let knob = |l: usize| Ctl::Js(SRC, layer_x(l, x::FM));
    let label = |v: &View, l: usize| {
        v.items()
            .iter()
            .find_map(|i| match &i.look {
                Look::Knob { label, .. } if i.ctl == knob(l) => Some(label.clone()),
                _ => None,
            })
            .unwrap()
    };
    assert_eq!(label(&v, 0), "RM C");
    assert_eq!(label(&v, 1), "FM C");
    assert_eq!(label(&v, 2), "FM self");
    let r = rect(&v, &knob(0));
    v.event(&down(r.cx(), r.cy(), Button::Right, none()));
    v.event(&up(r.cx(), r.cy(), Button::Right, none()));
    shot!("fm_menu");
    // Chaque case repond, et le menu reste ouvert.
    for (i, n) in [(fm_from(0), 4), (fm_type(0), 5)] {
        for k in 0..n {
            let c = Ctl::JsSet(SRC, i, k);
            let r = rect(&v, &c);
            assert_eq!(v.event(&down(r.cx(), r.cy(), Button::Left, none())), None);
            assert_eq!(
                v.event(&up(r.cx(), r.cy(), Button::Left, none())),
                Some(Act::Click(c, none()))
            );
            assert!(v.roll_menu_key().is_some());
        }
    }
    // Un autre bouton de la Source n'a pas ces rangees.
    v.event(&down(3.0, 3.0, Button::Left, none()));
    v.event(&up(3.0, 3.0, Button::Left, none()));
    shot!("fm_none");
    let n = rect(&v, &Ctl::Js(SRC, layer_x(0, x::NOISE)));
    v.event(&down(n.cx(), n.cy(), Button::Right, none()));
    v.event(&up(n.cx(), n.cy(), Button::Right, none()));
    shot!("fm_none");
    assert!(v.roll_menu_key().is_some());
    assert!(
        !v.items()
            .iter()
            .any(|i| matches!(i.ctl, Ctl::JsSet(SRC, q, _) if cp_source::fm_of(q).is_some()))
    );
}

/// A s'eteint comme les autres ; un plugin d'avant « A On » (il s'arrete a la
/// modulation interne) la joue toujours.
#[test]
fn layer_a_switches_off_like_the_others() {
    let still = |_: usize| false;
    let mut j = js();
    let on = |j: &Js| {
        let lv = Live { j, moved: &still };
        [0, 1, 2].map(|l| lv.on(l))
    };
    assert_eq!(on(&j), [true, false, false]);
    j.norm[p::A_ON] = 0.0;
    j.norm[p::B_ON] = 1.0;
    assert_eq!(on(&j), [false, true, false]);
    j.norm.truncate(cp_source::modu::END);
    j.raw.truncate(cp_source::modu::END);
    j.norm[p::B_ON] = 0.0;
    assert_eq!(on(&j), [true, false, false]);
}

#[test]
fn roll_leaves_what_nobody_hears() {
    let w = world();
    let j = js();
    let guids = Guids {
        source: Some("{SRC}".into()),
        ..Guids::default()
    };
    let mut t = w.t.clone();
    let world_of = |t: &cp_fxc::model::Track| {
        rollui::world(
            &rollui::Inputs {
                kind: cp_fxc::rollkind::RollKind::Design,
                t,
                fx: &[],
                source: Some(&j),
                seq: None,
                mods: &[],
                macros: None,
                span: (0.0, 1.0),
                guids: &guids,
                bpm: 120.0,
            },
            &|_| false,
        )
    };
    let has = |w: &cp_fxc::rollall::World, i: usize| w.knobs.iter().any(|c| c.key == key::src(i));
    let r = world_of(&t);
    assert!(has(&r, layer_param(0, g::SHAPE)));
    assert!(!has(&r, layer_param(1, g::SHAPE)), "B est eteint");
    assert!(!has(&r, layer_x(0, x::COLOR)), "pas de bruit");
    // Choisi a la main (son petit carre) : pris quand meme.
    let c = layer_x(0, x::COLOR);
    t.knob_mut(&key::src(c)).include = Some(true);
    assert!(has(&world_of(&t), c));
}

#[test]
fn the_display_turns_the_big_knob_and_moves_the_marks() {
    let w = world();
    let p_ = plan(&w.t, &chain(), &Ctx::default());
    let th = Theme::dark(1.0);
    let j = rich();
    let wv = wave();
    let d = Data {
        source: Some(&j),
        source_waves: [&[], &[], &wv],
        source_samples: ["", "", "Kick"],
        ..data(&w, &p_)
    };
    let mut v = source_view(false);
    v.layout(&d, &th, 970.0, 700.0);
    v.show_panel("source");
    v.layout(&d, &th, 970.0, 700.0);
    // A : glisser l'affichage tourne Shape.
    let r = rect(&v, &Ctl::OscArea(0));
    let (x0, y0) = (r.x + 0.3 * r.w, r.y + 10.0);
    assert_eq!(v.event(&down(x0, y0, Button::Left, none())), None);
    let a = v.event(&mv(x0 + 0.5 * r.w, y0, none()));
    let shape = Ctl::Js(SRC, layer_param(0, g::SHAPE));
    match a {
        Some(Act::Value(c, val)) => {
            assert_eq!(c, shape);
            assert!((val - 0.62).abs() < 0.01, "{val}");
        }
        a => panic!("{a:?}"),
    }
    assert!(v.gesture_on(&shape), "le bouton montre sa valeur");
    assert_eq!(
        v.event(&up(x0 + 0.5 * r.w, y0, Button::Left, none())),
        Some(Act::End(shape))
    );
    // C : le repere du debut, la fin ne bouge pas.
    let r = rect(&v, &Ctl::OscArea(2));
    let x0 = r.x + 0.06 * r.w;
    v.event(&down(x0, r.y + 10.0, Button::Left, none()));
    match v.event(&mv(x0 + 0.1 * r.w, r.y + 10.0, none())) {
        Some(Act::Values(all)) => {
            assert_eq!(all[0].0, Ctl::Js(SRC, layer_param(2, g::START)));
            assert!((all[0].1 - 0.16).abs() < 0.01);
            assert!((all[0].1 + all[1].1 - 0.86).abs() < 1e-6);
        }
        a => panic!("{a:?}"),
    }
    v.event(&up(x0 + 0.1 * r.w, r.y + 10.0, Button::Left, none()));
    // Un son lache sur C va a C.
    assert_eq!(v.osc_at(r.cx(), r.cy()), Some(2));
    // Le clic droit de l'affichage : le menu du grand reglage.
    let r = rect(&v, &Ctl::OscArea(1));
    v.event(&down(r.cx(), r.cy(), Button::Right, none()));
    assert_eq!(
        v.roll_menu_key(),
        Some(key::src(layer_param(1, g::POSITION)).as_str())
    );
}

#[test]
fn a_number_turns_like_a_knob_and_a_note_gives_key_back() {
    let w = world();
    let p_ = plan(&w.t, &chain(), &Ctx::default());
    let th = Theme::dark(1.0);
    let mut j = rich();
    j.norm[layer_x(0, x::FOLLOW)] = 0.0;
    let d = Data {
        source: Some(&j),
        ..data(&w, &p_)
    };
    let mut v = source_view(true);
    v.layout(&d, &th, 970.0, 700.0);
    v.show_panel("source");
    v.layout(&d, &th, 970.0, 700.0);
    let pitch = Ctl::Js(SRC, layer_param(0, g::PITCH));
    let r = rect(&v, &pitch);
    v.event(&down(r.cx(), r.cy(), Button::Left, none()));
    assert!(matches!(
        v.event(&mv(r.cx(), r.cy() - 20.0, none())),
        Some(Act::Value(c, val)) if c == pitch && val > 0.5
    ));
    v.event(&up(r.cx(), r.cy() - 20.0, Button::Left, none()));
    // Un cran de molette : un demi-ton, une voix.
    let voices = Ctl::Js(SRC, layer_param(0, g::VOICES));
    for (c, step) in [(pitch, 1.0 / 48.0), (voices, 1.0 / 6.0)] {
        let r = rect(&v, &c);
        let v0 = match &c {
            Ctl::Js(_, i) => j.n(*i),
            _ => unreachable!(),
        };
        match v.event(&Ev::Wheel {
            x: r.cx(),
            y: r.cy(),
            dx: 0.0,
            dy: 1.0,
            mods: none(),
        }) {
            Some(Act::Value(k, val)) => {
                assert_eq!(k, c);
                assert!((val - v0 - step).abs() < 1e-9);
            }
            a => panic!("{a:?}"),
        }
    }
    // Sans KEY, sa place montre la note : un clic rend KEY.
    let base = Ctl::Js(SRC, layer_x(0, x::BASE));
    let r = rect(&v, &base);
    v.event(&down(r.cx(), r.cy(), Button::Left, none()));
    assert!(matches!(
        v.event(&up(r.cx(), r.cy(), Button::Left, none())),
        Some(Act::Click(Ctl::JsToggle(SRC, i), _)) if i == layer_x(0, x::FOLLOW)
    ));
}
