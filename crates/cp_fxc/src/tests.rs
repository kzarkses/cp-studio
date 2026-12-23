use crate::adopt::{ReadLink, Unis, adopt};
use crate::links::{Chain, ChainFx, Ctx, LSrc, link_value, mod_window, plan};
use crate::model::{Grain, PState, Pad, Src, Track, pkey};
use crate::pad::{figure_point, granular_values, init_grains, pad_value};
use crate::preset::{Internals, Preset, PresetFx, Snapshot, next_snapshot_name};
use crate::roll::{Rng, Settings};
use crate::slots::{
    Band, FxKind, Pol, band_of, bank, bridge, fx_kind, kbd, mix, notes, sg, short_fx_name, slot_of,
    source_modulable,
};
use crate::{preset, roll, store};

fn fx(guid: &str, name: &str, n: usize) -> ChainFx {
    ChainFx {
        guid: guid.into(),
        name: name.into(),
        kind: Some(fx_kind(name)),
        nparams: n,
    }
}

/// Une chaine : un effet de l'utilisateur, le bridge, la banque.
fn chain() -> Chain {
    Chain {
        fx: vec![
            fx("{A}", "VST3: Pro-Q 3 (FabFilter)", 50),
            fx("{B}", "JS: FX Constellation Bridge", 35),
            fx("{L}", "JS: CP_Mod LFO", 147),
        ],
    }
}

fn chain_mix() -> Chain {
    let mut c = chain();
    c.fx.insert(0, fx("{M}", "JS: FX Constellation - Mod Mix", 240));
    c
}

/// Une piste de la WorkStation : le sequenceur, les notes, CP Source (2),
/// un effet de l'utilisateur (3), le bridge (4), la banque (5).
fn chain_ws() -> Chain {
    Chain {
        fx: vec![
            fx("{Q}", "JS: FX Constellation - Sequencer", 250),
            fx("{N}", "JS: FX Constellation - Notes", 46),
            fx("{S}", "CLAPi: CP Source (CP Studio)", 59),
            fx("{A}", "VST3: Pro-Q 3 (FabFilter)", 50),
            fx("{B}", "JS: FX Constellation Bridge", 35),
            fx("{L}", "JS: CP_Mod LFO", 147),
        ],
    }
}

/// Deux reglages de CP Source menes : l'un par l'LFO 2, l'autre par le pad
/// sur X.
fn source_led() -> (PState, PState) {
    let mut lfo = PState {
        sel: true,
        base: 0.4,
        range: 0.5,
        x: false,
        y: false,
        ..PState::default()
    };
    lfo.add_source(2).unwrap();
    let pad = PState {
        sel: true,
        base: 0.5,
        range: 0.6,
        x: true,
        y: false,
        ..PState::default()
    };
    (lfo, pad)
}

#[test]
fn bands_follow_the_contract() {
    assert_eq!(band_of(0), Some(Band::Pad));
    assert_eq!(band_of(3), Some(Band::Lfo(3)));
    assert_eq!(band_of(9), None);
    assert_eq!(band_of(108), Some(Band::Global(8)));
    assert_eq!(band_of(109), None);
    assert_eq!(band_of(201), Some(Band::Env(1)));
    assert_eq!(band_of(205), None);
    assert_eq!(band_of(210), None);
    assert_eq!(band_of(218), Some(Band::Macro(8)));
    assert_eq!(band_of(222), Some(Band::Seq(2)));
    assert_eq!(band_of(223), None);
    assert_eq!(band_of(234), Some(Band::Note(4)));
    assert_eq!(band_of(235), None);
    assert_eq!(band_of(-1), Some(Band::PadX));
    assert_eq!(band_of(300), None);
    assert_eq!(band_of(301), Some(Band::Shape(1)));
    assert_eq!(band_of(316), Some(Band::Shape(16)));
    assert_eq!(band_of(317), None);
    for s in [
        0, 1, 8, 101, 108, 201, 204, 211, 218, 221, 222, 231, 234, 301, 316, -1, -2,
    ] {
        assert_eq!(slot_of(band_of(s).unwrap()), s);
    }
}

/// Une piste a formes : le JSFX Shapes (0), un effet de l'utilisateur (1),
/// le Mod Mix (2), le bridge (3).
fn chain_shapes() -> Chain {
    Chain {
        fx: vec![
            fx(
                "{H}",
                "JS: FX Constellation - Shapes",
                crate::slots::shapes::COUNT,
            ),
            fx("{A}", "VST3: Pro-Q 3 (FabFilter)", 50),
            fx("{M}", "JS: FX Constellation - Mod Mix", 240),
            fx("{B}", "JS: FX Constellation Bridge", 35),
        ],
    }
}

#[test]
fn a_shape_is_read_at_its_out_slider_and_adopted_back() {
    use crate::slots::shapes;
    let c = chain_shapes();
    assert_eq!(c.kind(0), FxKind::Shapes);
    let mut t = Track::default();
    // Une forme seule (unipolaire), une autre sur un bus avec un lien sur sa
    // profondeur, et un reglage de forme mene (la vitesse du slot 2).
    let mut a = PState::default();
    a.add_source(303).unwrap();
    a.range = 0.4;
    a.base = 0.3;
    (a.x, a.y) = (false, false);
    t.params.insert(pkey("{A}", 1), a);
    let mut b = PState::default();
    b.add_source(301).unwrap();
    b.add_source(231).unwrap();
    b.srcs[0].dmods.push(Src::new(316, 0.25));
    t.params.insert(pkey("{A}", 2), b);
    let rate2 = shapes::p(2, shapes::Field::Rate);
    let mut r = PState::default();
    r.add_source(301).unwrap();
    (r.x, r.y) = (false, false);
    t.params.insert(pkey("{H}", rate2), r);
    // Pas un reglage qu'on mene : le mode.
    let mut m = PState::default();
    m.add_source(301).unwrap();
    t.params
        .insert(pkey("{H}", shapes::p(2, shapes::Field::Mode)), m);
    let mut ctx = Ctx::default();
    ctx.suni[2] = true;
    let p = plan(&t, &c, &ctx);
    assert!(!p.shapes_missing);
    let one = p.links.iter().find(|l| l.fx == 1 && l.param == 1).unwrap();
    assert_eq!(
        one.src,
        LSrc::Fx {
            fx: 0,
            param: shapes::out(3)
        }
    );
    assert_eq!((one.offset, one.scale, one.baseline), (0.0, 0.4, 0.3));
    let led = p
        .links
        .iter()
        .find(|l| l.fx == 0 && l.param == rate2)
        .unwrap();
    assert_eq!(led.offset, -0.5);
    assert!(
        !p.links
            .iter()
            .any(|l| l.fx == 0 && l.param == shapes::p(2, shapes::Field::Mode))
    );
    // Sans le JSFX : il manque.
    let bare = Chain {
        fx: vec![fx("{A}", "VST3: Pro-Q 3 (FabFilter)", 50)],
    };
    assert!(plan(&t, &bare, &ctx).shapes_missing);
    // L'adoption relit les memes sources (la forme 3 unipolaire sans
    // polarite propre).
    let reads: Vec<ReadLink> = p
        .links
        .iter()
        .map(|l| ReadLink {
            fx: l.fx,
            param: l.param,
            src: l.src,
            offset: l.offset,
            scale: l.scale,
            baseline: l.baseline,
        })
        .collect();
    let raws = p.raws.clone();
    let raw = |fx: usize, prm: usize| {
        raws.iter()
            .rev()
            .find(|w| w.fx == fx && w.param == prm)
            .map_or(0.0, |w| w.value)
    };
    let mut unis = Unis::default();
    unis.shapes[2] = true;
    let mut back = Track::default();
    adopt(&mut back, &c, &reads, &raw, &unis);
    let a = &back.params[&pkey("{A}", 1)];
    assert_eq!((a.srcs[0].slot, a.srcs[0].pol), (303, None));
    let b = &back.params[&pkey("{A}", 2)];
    assert_eq!(b.srcs[0].slot, 301);
    assert_eq!(b.srcs[0].dmods[0].slot, 316);
    assert!((b.srcs[0].dmods[0].depth - 0.25).abs() < 1e-9);
    assert_eq!(back.params[&pkey("{H}", rate2)].srcs[0].slot, 301);
}

#[test]
fn steps_pack_like_the_bank() {
    // 8255455 = 31 partout (le defaut de la banque).
    let s = bank::unpack_steps([8255455.0; 4]);
    assert!(s.iter().all(|&v| v == 31));
    let mut t = [0u8; 16];
    for (i, v) in t.iter_mut().enumerate() {
        *v = (i * 4) as u8;
    }
    assert_eq!(bank::unpack_steps(bank::pack_steps(&t)), t);
    assert!(bank::pack_steps(&[63; 16]).iter().all(|&v| v == 16777215.0));
}

#[test]
fn fx_names_and_kinds() {
    assert_eq!(fx_kind("JS: FX Constellation Bridge"), FxKind::Bridge);
    assert_eq!(fx_kind("JS: CP_Mod MIDI"), FxKind::Bank);
    assert_eq!(fx_kind("JS: FX Constellation - Mod Mix"), FxKind::Mix);
    assert_eq!(
        fx_kind("VSTi: ReaSamplOmatic5000 (Cockos)"),
        FxKind::Protected
    );
    assert_eq!(fx_kind("VST3: Pro-Q 3 (FabFilter)"), FxKind::User);
    // Les effets du systeme ne se listent pas : le kit, le synthe de Guitar
    // Tab, l'ancien kit.
    for n in [
        "JS: CP Sampler",
        "JS: CP_Studio/cp_sampler.jsfx",
        "JS: CP Guitar Tab Synth",
        "JS: CP_KitSampler",
    ] {
        assert_eq!(fx_kind(n), FxKind::Protected, "{n}");
    }
    // CP Source : cachee comme eux (`is_internal`), mais son propre genre,
    // jamais protege (ses reglages se menent).
    for n in [
        "CLAPi: CP Source (CP Studio)",
        "CLAPi:CP Source (CP Studio)",
        "CLAP: CP Source (CP Studio)",
        "CP Source",
    ] {
        assert_eq!(fx_kind(n), FxKind::Source, "{n}");
        assert!(cp_fxlist::is_internal(n), "{n}");
    }
    assert_eq!(short_fx_name("VST3: Pro-Q 3 (FabFilter)"), "Pro-Q 3");
    assert_eq!(
        short_fx_name("VST: A very long plugin name that goes on"),
        "A very long plugin nam..."
    );
}

fn track_with(k: &str, p: PState) -> Track {
    let mut t = Track::default();
    t.params.insert(k.into(), p);
    t
}

#[test]
fn pad_only_links_from_the_bridge_output() {
    let k = pkey("{A}", 3);
    let mut t = track_with(
        &k,
        PState {
            sel: true,
            base: 0.4,
            range: 0.5,
            inv: true,
            x: true,
            y: false,
            srcs: vec![],
        },
    );
    t.pad.ax = 0.3;
    let p = plan(&t, &chain(), &Ctx::default());
    assert_eq!(p.links.len(), 1);
    let l = &p.links[0];
    assert_eq!((l.fx, l.param), (0, 3));
    assert_eq!(
        l.src,
        LSrc::Fx {
            fx: 1,
            param: bridge::X_OUT
        }
    );
    assert!((l.offset + 0.3).abs() < 1e-12);
    assert!((l.scale + 0.5).abs() < 1e-12);
    // Ce que REAPER calcule = ce que le pad promet.
    t.pad.x = 0.9;
    let want = pad_value(0.4, -0.5, true, false, &t.pad);
    assert!((link_value(l, 0.9) - want).abs() < 1e-12);
    // Le pad en mode granulaire : plus de lien.
    t.pad.granular = true;
    assert!(plan(&t, &chain(), &Ctx::default()).links.is_empty());
}

#[test]
fn both_chips_use_the_mix_of_the_axes() {
    let k = pkey("{A}", 1);
    let mut t = track_with(
        &k,
        PState {
            sel: true,
            ..PState::default()
        },
    );
    t.pad.ax = 0.2;
    t.pad.ay = 0.6;
    let p = plan(&t, &chain(), &Ctx::default());
    let l = &p.links[0];
    assert_eq!(
        l.src,
        LSrc::Fx {
            fx: 1,
            param: bridge::XY_MIX
        }
    );
    assert!((l.offset + 0.4).abs() < 1e-12);
}

#[test]
fn a_single_source_links_directly() {
    let k = pkey("{A}", 7);
    let mut ps = PState {
        sel: true,
        base: 0.5,
        range: 0.6,
        x: false,
        y: false,
        ..PState::default()
    };
    ps.add_source(2).unwrap();
    let t = track_with(&k, ps);
    let p = plan(&t, &chain(), &Ctx::default());
    assert_eq!(p.links.len(), 1);
    let l = &p.links[0];
    assert_eq!(
        l.src,
        LSrc::Fx {
            fx: 2,
            param: bank::out(2)
        }
    );
    // Bipolaire : neutre 0.5.
    assert!((l.offset + 0.5).abs() < 1e-12);
    assert!((l.scale - 0.6).abs() < 1e-12);
    // Unipolaire : neutre 0.
    let mut ctx = Ctx::default();
    ctx.uni[1] = true;
    assert!(plan(&t, &chain(), &ctx).links[0].offset.abs() < 1e-12);
    // Une polarite propre au lien l'emporte.
    let mut t2 = t.clone();
    t2.param_mut(&k).srcs[0].pol = Some(Pol::Bi);
    assert!((plan(&t2, &chain(), &ctx).links[0].offset + 0.5).abs() < 1e-12);
    // Contournee : la profondeur joue 0.
    let mut t3 = t.clone();
    t3.param_mut(&k).srcs[0].off = true;
    assert_eq!(plan(&t3, &chain(), &Ctx::default()).links[0].scale, 0.0);
}

#[test]
fn a_global_source_is_a_midi_link() {
    let k = pkey("{A}", 0);
    let mut ps = PState {
        sel: true,
        x: false,
        y: false,
        ..PState::default()
    };
    ps.add_source(103).unwrap();
    let p = plan(&track_with(&k, ps), &chain(), &Ctx::default());
    assert_eq!(p.links[0].src, LSrc::Midi { cc: 18 });
    assert!(p.wants_global);
}

#[test]
fn two_sources_go_through_a_bus() {
    let k = pkey("{A}", 5);
    let mut ps = PState {
        sel: true,
        base: 0.3,
        range: 0.4,
        x: false,
        y: false,
        ..PState::default()
    };
    ps.add_source(1).unwrap();
    ps.add_source(211).unwrap();
    ps.srcs[1].depth = -0.25;
    let t = track_with(&k, ps.clone());
    // Sans Mod Mix : il manque, la premiere source joue seule.
    let p = plan(&t, &chain(), &Ctx::default());
    assert!(p.mix_missing);
    assert_eq!(p.links.len(), 1);
    // Avec : le parametre lit la sortie du bus 1.
    let c = chain_mix();
    let p = plan(&t, &c, &Ctx::default());
    assert!(!p.mix_missing && !p.mix_unused);
    assert_eq!(p.bus_of.get(&k), Some(&1));
    let main = p.links.iter().find(|l| l.fx == 1 && l.param == 5).unwrap();
    assert_eq!(
        main.src,
        LSrc::Fx {
            fx: 0,
            param: mix::out(1)
        }
    );
    assert_eq!((main.offset, main.scale, main.baseline), (-0.5, 2.0, 0.3));
    let raw = |param: usize| {
        p.raws
            .iter()
            .rev()
            .find(|r| r.fx == 0 && r.param == param)
            .map(|r| r.value)
    };
    assert!((raw(mix::amt(1, 1)).unwrap() - 0.4).abs() < 1e-12);
    assert!((raw(mix::amt(1, 2)).unwrap() + 0.25).abs() < 1e-12);
    assert_eq!(raw(mix::ctr(1, 1)), Some(0.5));
    assert_eq!(raw(mix::ctr(1, 2)), Some(0.0));
    assert_eq!(raw(mix::amt(1, 3)), Some(0.0));
    // Le bus deja tenu reste a lui.
    let mut ctx = Ctx::default();
    ctx.prev_bus.insert(k.clone(), 7);
    assert_eq!(plan(&t, &c, &ctx).bus_of.get(&k), Some(&7));
}

#[test]
fn the_pad_rides_with_a_source_on_a_bus() {
    let k = pkey("{A}", 2);
    let mut ps = PState {
        sel: true,
        base: 0.5,
        range: 0.5,
        x: true,
        y: false,
        ..PState::default()
    };
    ps.add_source(4).unwrap();
    let mut t = track_with(&k, ps);
    t.pad.ax = 0.25;
    let p = plan(&t, &chain_mix(), &Ctx::default());
    let input2 = p
        .links
        .iter()
        .find(|l| l.fx == 0 && l.param == mix::input(1, 2))
        .unwrap();
    assert_eq!(
        input2.src,
        LSrc::Fx {
            fx: 2,
            param: bridge::X_OUT
        }
    );
    let ctr = p
        .raws
        .iter()
        .find(|r| r.param == mix::ctr(1, 2))
        .unwrap()
        .value;
    assert_eq!(ctr, 0.25);
    // Sans Mod Mix : l'axe attend, la source joue.
    let p = plan(&t, &chain(), &Ctx::default());
    assert!(p.standby.contains(&k));
    assert!(!p.mix_missing);
}

#[test]
fn a_driven_pad_axis_stays_in_its_zone() {
    let mut t = Track::default();
    t.pad.src_x = 3;
    t.pad.zone = [0.8, 0.2, 0.0, 1.0];
    let p = plan(&t, &chain(), &Ctx::default());
    assert!(p.pad_link_x && !p.pad_link_y);
    let l = p.links.iter().find(|l| l.param == bridge::X_POS).unwrap();
    assert_eq!(l.fx, 1);
    assert!((l.scale - 0.6).abs() < 1e-12 && (l.baseline - 0.2).abs() < 1e-12);
}

#[test]
fn only_the_14_bit_pair_of_the_global_bank_is_ours() {
    use crate::links::owned;
    assert!(owned(None, Some(128 + 16)));
    assert!(owned(None, Some(128 + 23)));
    // Un bouton materiel en CC 16, 7 bits : a l'utilisateur.
    assert!(!owned(None, Some(16)));
    assert!(!owned(None, Some(128 + 24)));
    assert!(owned(Some(FxKind::Bridge), None));
    assert!(!owned(Some(FxKind::User), None));
}

/// Un seul de nos effets dit que la piste a une WorkStation, quel qu'il
/// soit ; des effets ordinaires, le kit CP Sampler, non. L'etat d'une piste
/// neuve n'est pas vide : la marque de « Effects » se relit.
#[test]
fn a_track_has_a_workstation_by_one_of_our_effects_or_its_state() {
    let chain = |names: &[&str]| Chain {
        fx: names
            .iter()
            .map(|n| ChainFx {
                guid: format!("{{{n}}}"),
                name: (*n).into(),
                kind: Some(fx_kind(n)),
                nparams: 4,
            })
            .collect(),
    };
    for ours in [
        "JS: FX Constellation Bridge",
        "JS: CP_Mod LFO",
        "JS: CP_Mod MIDI",
        "JS: FX Constellation - Shapes",
        "JS: FX Constellation - Mod Mix",
        "JS: FX Constellation - Notes",
        "JS: FX Constellation - Keys",
        "JS: FX Constellation - Sequencer",
        "JS: FX Constellation - Sound Generator",
        "CLAPi: CP Source (CP Studio)",
    ] {
        assert!(chain(&["VST: ReaEQ (Cockos)", ours]).has_ours(), "{ours}");
    }
    assert!(!chain(&[]).has_ours());
    assert!(
        !chain(&[
            "VST: ReaEQ (Cockos)",
            "JS: CP Sampler",
            "VSTi: ReaSamplOmatic5000"
        ])
        .has_ours()
    );
    let s = crate::store::encode(&Track::default());
    assert!(!s.is_empty());
    assert!(crate::store::decode(&s).is_some());
    use crate::slots::keys;
    let k: Vec<&str> = crate::init::work_keys().collect();
    assert!(k.contains(&keys::STATE) && k.contains(&keys::DETACHED));
    assert!(!k.contains(&keys::LAST));
}

/// Mene : par des sources ou par le pad. Suivi sans axe ni source, ou plus
/// suivi, rien ne le mene.
#[test]
fn a_parameter_is_led_by_its_sources_or_by_the_pad() {
    let ps = |sel: bool, x: bool, y: bool, src: bool| {
        let mut p = PState {
            sel,
            x,
            y,
            ..PState::default()
        };
        if src {
            p.srcs.push(Src::new(301, 0.5));
        }
        p
    };
    assert!(ps(true, true, false, false).led());
    assert!(ps(true, false, true, false).led());
    assert!(ps(true, false, false, true).led());
    assert!(ps(true, true, true, true).led());
    assert!(!ps(true, false, false, false).led());
    assert!(!ps(false, true, true, false).led());
    assert!(!ps(false, false, false, true).led());
    // Ce que le plan lie est mene : la base est dans le lien, un geste
    // l'ecrit la.
    let k = pkey("{A}", 4);
    for (x, y) in [(true, false), (false, true), (true, true)] {
        let p = ps(true, x, y, false);
        let pl = plan(&track_with(&k, p.clone()), &chain(), &Ctx::default());
        assert_eq!(pl.links.len(), 1, "{x} {y}");
        assert_eq!(pl.links[0].baseline, p.base);
        assert!(p.led());
    }
}

#[test]
fn a_setting_of_an_internal_fx_is_a_destination() {
    // Une macro (l'entree du bridge) et un reglage de la banque, menes par
    // une source ; x_pos du bridge n'est jamais une destination de ce genre.
    let mut t = Track::default();
    let mut m = PState {
        sel: true,
        base: 0.2,
        range: 0.5,
        x: false,
        y: false,
        ..PState::default()
    };
    m.add_source(3).unwrap();
    t.params.insert(pkey("{B}", bridge::MACRO_IN), m.clone());
    t.params.insert(pkey("{L}", bank::rate(1)), m.clone());
    t.params.insert(pkey("{B}", bridge::X_POS), m);
    let p = plan(&t, &chain(), &Ctx::default());
    let to = |fx: usize, param: usize| p.links.iter().find(|l| l.fx == fx && l.param == param);
    let src = LSrc::Fx {
        fx: 2,
        param: bank::out(3),
    };
    assert_eq!(to(1, bridge::MACRO_IN).map(|l| l.src), Some(src));
    assert_eq!(to(2, bank::rate(1)).map(|l| l.src), Some(src));
    assert!(to(1, bridge::X_POS).is_none());
}

#[test]
fn a_link_on_a_link_is_a_depth_voice() {
    // L'LFO 2 mene le parametre ; l'LFO 3 module la profondeur de ce lien ;
    // la macro 1 module la profondeur de ce lien-la.
    let k = pkey("{A}", 4);
    let mut ps = PState {
        sel: true,
        base: 0.5,
        range: 0.4,
        x: false,
        y: false,
        ..PState::default()
    };
    ps.add_source(2).unwrap();
    let mut dm = Src::new(3, 0.25);
    dm.dmods.push(Src::new(211, -0.5));
    ps.srcs[0].dmods.push(dm);
    let t = track_with(&k, ps.clone());
    // Sans Mod Mix : il manque.
    assert!(plan(&t, &chain(), &Ctx::default()).mix_missing);
    let p = plan(&t, &chain_mix(), &Ctx::default());
    assert_eq!(p.bus_of.get(&k), Some(&1));
    let raw = |param: usize| {
        p.raws
            .iter()
            .rev()
            .find(|r| r.fx == 0 && r.param == param)
            .map(|r| r.value)
    };
    // Voie 1 : la macro, qui module la voie 2 ; voie 2 : l'LFO 3, qui
    // module l'entree 1 du bus 1.
    assert_eq!(
        raw(mix::dm_tgt(1)),
        Some((mix::BUSES * mix::INPUTS + 2) as f64)
    );
    assert_eq!(raw(mix::dm_amt(1)), Some(-0.5));
    assert_eq!(raw(mix::dm_tgt(2)), Some(1.0));
    assert_eq!(raw(mix::dm_amt(2)), Some(0.25));
    assert_eq!(raw(mix::dm_tgt(3)), Some(0.0));
    let l1 = p
        .links
        .iter()
        .find(|l| l.fx == 0 && l.param == mix::dm_in(1))
        .unwrap();
    assert_eq!(
        l1.src,
        LSrc::Fx {
            fx: 2,
            param: bridge::MACRO_OUT
        }
    );
    // Le lien du dessus contourne : ses voies jouent 0.
    let mut t2 = t.clone();
    t2.param_mut(&k).srcs[0].off = true;
    let p2 = plan(&t2, &chain_mix(), &Ctx::default());
    let raw2 = |param: usize| {
        p2.raws
            .iter()
            .rev()
            .find(|r| r.param == param)
            .map(|r| r.value)
    };
    assert_eq!(raw2(mix::dm_amt(1)), Some(0.0));
    assert_eq!(raw2(mix::dm_amt(2)), Some(0.0));
    // Le texte les garde.
    let back = store::decode(&store::encode(&t)).unwrap();
    assert_eq!(back.params[&k].srcs[0].dmods[0].dmods[0].slot, 211);
    assert_eq!(back.params[&k], t.params[&k]);
}

/// Le lacher d'une pastille sur une puce (le popover d'un bouton module) :
/// la source module la profondeur de CE lien, par une voie du Mod Mix ; les
/// limites se disent et ne changent rien.
#[test]
fn a_dropped_source_modulates_the_depth_of_that_link() {
    use crate::links::add_dmod;
    use crate::model::DMOD_DEPTH;
    let k = pkey("{A}", 4);
    let mut ps = PState {
        sel: true,
        base: 0.4,
        range: 0.35,
        x: false,
        y: false,
        ..PState::default()
    };
    ps.add_source(2).unwrap();
    ps.add_source(5).unwrap();
    let mut t = track_with(&k, ps);
    let p0 = plan(&t, &chain_mix(), &Ctx::default());
    // Shape 2 (ici l'LFO 3) sur la profondeur de la deuxieme source.
    add_dmod(&mut t, &p0, &k, 1, 3).unwrap();
    let s = &t.params[&k].srcs[1];
    assert_eq!((s.dmods.len(), s.dmods[0].slot), (1, 3));
    assert_eq!(s.dmods[0].depth, DMOD_DEPTH);
    assert!(t.params[&k].srcs[0].dmods.is_empty());
    // La tuile de l'LFO 3 compte ce montant ; celle de l'LFO 2, son lien.
    assert_eq!((t.use_count(3), t.dest_count(3)), (1, 0));
    assert_eq!(t.use_count(2), 1);
    // Le plan : une voie de profondeur qui lit l'LFO 3 et vise l'entree 2
    // du bus du parametre.
    let p = plan(&t, &chain_mix(), &Ctx::default());
    let b = p.bus_of[&k];
    let raw = |param: usize| {
        p.raws
            .iter()
            .rev()
            .find(|r| r.fx == 0 && r.param == param)
            .map(|r| r.value)
    };
    assert_eq!(
        raw(mix::dm_tgt(1)),
        Some(((b - 1) * mix::INPUTS + 2) as f64)
    );
    assert_eq!(raw(mix::dm_amt(1)), Some(DMOD_DEPTH));
    let lane = p
        .links
        .iter()
        .find(|l| l.fx == 0 && l.param == mix::dm_in(1))
        .expect("la voie lit sa source");
    assert_eq!(
        lane.src,
        LSrc::Fx {
            fx: 3,
            param: bank::out(3)
        }
    );
    // Deja la : dit, rien ne change.
    assert!(add_dmod(&mut t, &p, &k, 1, 3).is_err());
    assert_eq!(t.params[&k].srcs[1].dmods.len(), 1);
    // Un lien qui n'existe pas.
    assert!(add_dmod(&mut t, &p, &k, 3, 4).is_err());
    // Quatre sources au plus sur une profondeur.
    for s in [4, 6, 7] {
        add_dmod(&mut t, &p, &k, 1, s).unwrap();
    }
    assert_eq!(
        add_dmod(&mut t, &p, &k, 1, 8),
        Err("four sources at most on one depth")
    );
    // Huit voies au plus sur la piste.
    for s in [3, 4, 6, 7] {
        add_dmod(&mut t, &p, &k, 0, s).unwrap();
    }
    assert_eq!(t.depth_voices(), mix::VOICES);
    let mut t2 = t.clone();
    let k2 = pkey("{A}", 5);
    let mut ps2 = PState {
        sel: true,
        x: false,
        y: false,
        ..PState::default()
    };
    ps2.add_source(2).unwrap();
    t2.params.insert(k2.clone(), ps2);
    assert_eq!(
        add_dmod(&mut t2, &p, &k2, 0, 3),
        Err("eight depth modulations at most on one track")
    );
    // Plus de bus libre : un parametre sans bus ne peut pas en recevoir.
    let mut t3 = track_with(&k2, t2.params[&k2].clone());
    let mut full = p.clone();
    full.bus_of = (1..=mix::BUSES).map(|b| (format!("{b}"), b)).collect();
    assert_eq!(
        add_dmod(&mut t3, &full, &k2, 0, 3),
        Err("no sum bus left on this track")
    );
    assert!(t3.params[&k2].srcs[0].dmods.is_empty());
}

/// UNI / BI d'un lien : une polarite propre, effacee quand elle redevient
/// celle de la source ; le plan pose le neutre qu'elle dit.
#[test]
fn the_polarity_of_a_link_toggles_and_reaches_the_plan() {
    let mut s = Src::new(2, 0.3);
    // Une source bipolaire (neutre 0.5) : BI -> UNI -> BI (effacee).
    s.toggle_pol(0.5);
    assert_eq!(s.pol, Some(Pol::Uni));
    assert_eq!(s.center(0.5), 0.0);
    s.toggle_pol(0.5);
    assert_eq!(s.pol, None);
    // Une source unipolaire (une enveloppe, neutre 0) : UNI -> BI.
    s.toggle_pol(0.0);
    assert_eq!(s.pol, Some(Pol::Bi));
    let k = pkey("{A}", 4);
    let mut ps = PState {
        sel: true,
        x: false,
        y: false,
        ..PState::default()
    };
    ps.add_source(2).unwrap();
    ps.srcs[0].toggle_pol(0.5);
    let t = track_with(&k, ps);
    let p = plan(&t, &chain(), &Ctx::default());
    let l = p.links.iter().find(|l| l.fx == 0 && l.param == 4).unwrap();
    assert_eq!(l.offset, 0.0);
}

/// Ce que vaut une profondeur modulee : ses deux bouts et l'instant, a
/// toute profondeur (l'anneau du bouton respire entre eux).
#[test]
fn a_modulated_depth_reaches_its_two_ends() {
    use crate::links::depth_reach;
    let mut s = Src::new(2, 0.35);
    // Un modulateur bipolaire de 0.5 : +-0.25 autour de 0.35.
    s.dmods.push(Src::new(3, 0.5));
    let ctr = |_: i32, p: Option<Pol>| p.map_or(0.5, |p| p.center());
    let at = |v: f64| move |_: i32| Some(v);
    let (lo, hi, now) = depth_reach(&s, 0.35, 1.0, &ctr, &at(0.75));
    assert!((lo - 0.10).abs() < 1e-9 && (hi - 0.60).abs() < 1e-9);
    assert!((now - 0.475).abs() < 1e-9, "{now}");
    // Sans valeur : au neutre.
    let (_, _, now) = depth_reach(&s, 0.35, 1.0, &ctr, &|_| None);
    assert!((now - 0.35).abs() < 1e-9);
    // Contourne : il n'ajoute rien.
    s.dmods[0].off = true;
    assert_eq!(
        depth_reach(&s, 0.35, 1.0, &ctr, &at(1.0)),
        (0.35, 0.35, 0.35)
    );
    // Un modulateur unipolaire dont la profondeur est elle-meme modulee.
    s.dmods[0].off = false;
    s.dmods[0].pol = Some(Pol::Uni);
    s.dmods[0].dmods.push(Src::new(4, 0.2));
    let (lo, hi, _) = depth_reach(&s, 0.35, 1.0, &ctr, &at(0.5));
    // La profondeur du modulateur va de 0.4 a 0.6 : il ajoute de 0 a 0.6.
    assert!(
        (lo - 0.35).abs() < 1e-9 && (hi - 0.95).abs() < 1e-9,
        "{lo} {hi}"
    );
}

#[test]
fn the_mod_window_crosses_for_a_negative_depth() {
    assert_eq!(mod_window(0.5, 0.4, 0.5), (0.3, 0.7));
    assert_eq!(mod_window(0.5, 0.4, 0.0), (0.5, 0.9));
    let (lo, hi) = mod_window(0.5, -0.4, 0.0);
    assert!(lo > hi);
    assert_eq!(mod_window(0.9, 0.4, 0.0), (0.9, 1.0));
}

#[test]
fn removing_the_first_source_promotes_the_second() {
    let mut ps = PState {
        range: 0.8,
        ..PState::default()
    };
    ps.add_source(1).unwrap();
    ps.add_source(2).unwrap();
    ps.srcs[1].depth = -0.3;
    ps.remove_source(0);
    assert_eq!(ps.srcs.len(), 1);
    assert_eq!(ps.srcs[0].slot, 2);
    assert!((ps.range - 0.3).abs() < 1e-12 && ps.inv);
    for s in [3, 4, 5] {
        ps.add_source(s).unwrap();
    }
    assert!(ps.add_source(6).is_err());
}

#[test]
fn the_state_reads_back() {
    let mut t = Track {
        pad: Pad {
            nav: crate::model::Nav::Figures,
            nav_on: true,
            fig_mode: 5,
            zone: [0.1, 0.9, 0.2, 0.7],
            src_y: 103,
            x: 0.25,
            ay: 0.75,
            ..Pad::default()
        },
        ..Track::default()
    };
    t.macro_names[2] = "Cutoff sweep".into();
    t.preset = "Big one".into();
    let mut ps = PState {
        sel: true,
        base: 0.42,
        range: 0.8,
        inv: true,
        x: true,
        y: false,
        srcs: vec![],
    };
    ps.add_source(1).unwrap();
    ps.add_source(211).unwrap();
    ps.srcs[1].depth = -0.25;
    ps.srcs[1].pol = Some(Pol::Uni);
    ps.srcs[1].off = true;
    t.params.insert(pkey("{A}", 3), ps);
    t.params.insert(pkey("{A}", 4), PState::default());
    t.fx_random_max.insert("{A}".into(), 4);
    t.fx_tracked_only.insert("{A}".into(), true);
    t.morph_a = Some([(pkey("{A}", 3), 0.4)].into_iter().collect());
    let s = store::encode(&t);
    let back = store::decode(&s).unwrap();
    // Un parametre jamais touche n'a pas de ligne.
    t.params.remove(&pkey("{A}", 4));
    assert_eq!(back.params, t.params);
    assert_eq!(back.pad, t.pad);
    assert_eq!(back, t);
    assert!(store::decode("autre chose").is_none());
}

/// Ce que REAPER rendrait des liens d'un plan.
fn as_read(p: &crate::links::Plan) -> Vec<ReadLink> {
    p.links
        .iter()
        .map(|l| ReadLink {
            fx: l.fx,
            param: l.param,
            src: l.src,
            offset: l.offset,
            scale: l.scale,
            baseline: l.baseline,
        })
        .collect()
}

#[test]
fn a_track_adopts_its_links() {
    let c = chain_mix();
    let mut t = Track::default();
    t.pad.ax = 0.3;
    t.pad.ay = 0.6;
    t.params.insert(
        pkey("{A}", 1),
        PState {
            sel: true,
            base: 0.2,
            range: 0.7,
            inv: true,
            x: true,
            y: false,
            srcs: vec![],
        },
    );
    let mut one = PState {
        sel: true,
        base: 0.6,
        range: 0.5,
        x: false,
        y: false,
        ..PState::default()
    };
    one.add_source(104).unwrap();
    t.params.insert(pkey("{A}", 2), one);
    let mut two = PState {
        sel: true,
        base: 0.1,
        range: 0.9,
        x: false,
        y: true,
        ..PState::default()
    };
    two.add_source(3).unwrap();
    two.add_source(212).unwrap();
    two.srcs[1].depth = 0.4;
    two.srcs[1].pol = Some(Pol::Bi);
    // Un lien sur un lien, lui-meme module.
    let mut dm = Src::new(5, 0.3);
    dm.dmods.push(Src::new(6, -0.2));
    two.srcs[0].dmods.push(dm);
    t.params.insert(pkey("{A}", 9), two);
    // Un reglage interne : la vitesse du slot 1, menee par la macro 1.
    let mut rate = PState {
        sel: true,
        base: 0.3,
        range: 0.5,
        x: false,
        y: false,
        ..PState::default()
    };
    rate.add_source(211).unwrap();
    t.params.insert(pkey("{L}", bank::rate(1)), rate);
    let p = plan(&t, &c, &Ctx::default());
    let reads = as_read(&p);
    let raws = p.raws.clone();
    let raw = move |fx: usize, param: usize| {
        raws.iter()
            .rev()
            .find(|r| r.fx == fx && r.param == param)
            .map_or(0.0, |r| r.value)
    };
    let mut back = Track::default();
    let n = adopt(&mut back, &c, &reads, &raw, &Unis::default());
    assert_eq!(n, 4);
    assert_eq!((back.pad.ax, back.pad.ay), (0.3, 0.6));
    // Les voies de profondeur reviennent a leur place.
    let d0 = &back.params[&pkey("{A}", 9)].srcs[0].dmods;
    assert_eq!(d0.len(), 1);
    assert_eq!((d0[0].slot, d0[0].dmods[0].slot), (5, 6));
    assert!((d0[0].depth - 0.3).abs() < 1e-9 && (d0[0].dmods[0].depth + 0.2).abs() < 1e-9);
    for k in [
        pkey("{A}", 1),
        pkey("{A}", 2),
        pkey("{A}", 9),
        pkey("{L}", bank::rate(1)),
    ] {
        let (a, b) = (&t.params[&k], &back.params[&k]);
        assert_eq!((a.sel, a.x, a.y, a.inv), (b.sel, b.x, b.y, b.inv), "{k}");
        assert!((a.base - b.base).abs() < 1e-9 && (a.range - b.range).abs() < 1e-9);
        let sa: Vec<(i32, Option<Pol>)> = a.srcs.iter().map(|s| (s.slot, s.pol)).collect();
        let sb: Vec<(i32, Option<Pol>)> = b.srcs.iter().map(|s| (s.slot, s.pol)).collect();
        assert_eq!(sa, sb, "{k}");
    }
    // Le plan du modele adopte est le meme.
    assert_eq!(plan(&back, &c, &Ctx::default()).links, p.links);
}

#[test]
fn cp_source_stays_a_destination_and_adoptable() {
    let c = chain_ws();
    let (lfo, pad) = source_led();
    let mut t = Track::default();
    t.params.insert(pkey("{S}", 5), lfo.clone());
    t.params.insert(pkey("{S}", 26), pad.clone());
    // Des boites aux lettres suivies (un reste du temps ou CP Source etait
    // listee et tiree par ROLL) : jamais menees, une valeur menee chargerait
    // un autre son.
    let mut mb = PState {
        sel: true,
        ..PState::default()
    };
    t.params
        .insert(pkey("{S}", cp_source::mailbox::PARAMS[0]), mb.clone());
    mb.add_source(3).unwrap();
    t.params
        .insert(pkey("{S}", cp_source::mailbox::PARAMS[1]), mb);
    let p = plan(&t, &c, &Ctx::default());
    let on = |param: usize| p.links.iter().find(|l| l.fx == 2 && l.param == param);
    assert_eq!(
        on(5).map(|l| l.src),
        Some(LSrc::Fx {
            fx: 5,
            param: bank::out(2)
        })
    );
    assert_eq!(
        on(26).map(|l| l.src),
        Some(LSrc::Fx {
            fx: 4,
            param: bridge::X_OUT
        })
    );
    for m in cp_source::mailbox::PARAMS {
        assert!(on(m).is_none(), "boite aux lettres {m}");
    }
    // Ni la modulation interne, ni l'allumage de A, ni les reglages que
    // REAPER ajoute apres eux (Bypass, Wet, Delta).
    for i in (128..=171).chain(cp_source::mailbox::PARAMS) {
        assert!(!source_modulable(i), "{i}");
    }
    assert!(source_modulable(cp_source::p::B_ON));
    assert_eq!(p.links.len(), 2);
    // Relue de ses liens (une piste sans etat), elle revient telle quelle.
    let reads = as_read(&p);
    let raws = p.raws.clone();
    let raw = move |fx: usize, param: usize| {
        raws.iter()
            .rev()
            .find(|r| r.fx == fx && r.param == param)
            .map_or(0.0, |r| r.value)
    };
    let mut back = Track::default();
    assert_eq!(adopt(&mut back, &c, &reads, &raw, &Unis::default()), 2);
    for k in [pkey("{S}", 5), pkey("{S}", 26)] {
        let (a, b) = (&t.params[&k], &back.params[&k]);
        assert_eq!((a.sel, a.x, a.y, a.inv), (b.sel, b.x, b.y, b.inv), "{k}");
        assert!((a.base - b.base).abs() < 1e-9 && (a.range - b.range).abs() < 1e-9);
        let sa: Vec<i32> = a.srcs.iter().map(|s| s.slot).collect();
        let sb: Vec<i32> = b.srcs.iter().map(|s| s.slot).collect();
        assert_eq!(sa, sb, "{k}");
    }
    assert_eq!(plan(&back, &c, &Ctx::default()).links, p.links);
    // Un lien trouve sur une boite aux lettres ne s'adopte pas.
    let stray = ReadLink {
        fx: 2,
        param: cp_source::mailbox::PARAMS[2],
        src: LSrc::Fx {
            fx: 5,
            param: bank::out(1),
        },
        offset: -0.5,
        scale: 0.5,
        baseline: 0.5,
    };
    let mut t3 = Track::default();
    let none = |_: usize, _: usize| 0.0;
    assert_eq!(adopt(&mut t3, &c, &[stray], &none, &Unis::default()), 0);
    assert!(t3.params.is_empty());
}

#[test]
fn the_mailboxes_of_cp_source_calm_down() {
    // Un reste du temps ou CP Source etait listee : ROLL suivait ses boites
    // aux lettres (le pad, un LFO), le fondu A → B et un grain les gardaient.
    let c = chain_ws();
    let [mb_a, mb_b, _] = cp_source::mailbox::PARAMS;
    let (lfo, pad) = source_led();
    let mut t = Track::default();
    t.params.insert(pkey("{S}", 5), lfo.clone());
    let mut stale = pad.clone();
    stale.add_source(1).unwrap();
    t.params.insert(pkey("{S}", mb_a), stale);
    t.params.insert(pkey("{S}", mb_b), pad.clone());
    let both: std::collections::BTreeMap<String, f64> =
        [(pkey("{S}", mb_a), 0.2), (pkey("{S}", 5), 0.4)]
            .into_iter()
            .collect();
    t.morph_a = Some(both.clone());
    t.morph_b = Some(both.clone());
    t.grains = vec![Grain {
        x: 0.5,
        y: 0.5,
        values: both,
    }];
    // Deux reglages quittent le suivi ; le fondu (A et B) et le grain les
    // oublient.
    assert_eq!(t.calm_source_mailboxes("{S}"), 5);
    for m in [mb_a, mb_b] {
        let ps = &t.params[&pkey("{S}", m)];
        assert!(!ps.sel && ps.srcs.is_empty(), "{m}");
    }
    assert_eq!(t.params[&pkey("{S}", 5)], lfo);
    let only = vec![pkey("{S}", 5)];
    for m in [&t.morph_a, &t.morph_b] {
        let keys: Vec<String> = m.as_ref().unwrap().keys().cloned().collect();
        assert_eq!(keys, only);
    }
    let keys: Vec<String> = t.grains[0].values.keys().cloned().collect();
    assert_eq!(keys, only);
    // Une seconde fois : plus rien a calmer.
    assert_eq!(t.calm_source_mailboxes("{S}"), 0);
    // Le plan ne les mene pas, un snapshot ne les garde pas.
    let p = plan(&t, &c, &Ctx::default());
    assert!(p.links.iter().all(|l| l.fx != 2 || l.param == 5));
    let here = Internals {
        source: Some("{S}".into()),
        ..Internals::default()
    };
    let int = preset::internal_capture(&t, &here);
    assert_eq!(int.keys().map(|k| k.1).collect::<Vec<_>>(), vec![5]);
}

#[test]
fn roll_and_init_leave_cp_source_alone() {
    let c = chain_ws();
    // Le pool : l'effet de l'utilisateur seul ; DETACHED le vide.
    let fx = roll::pool_fx(&c, &[]);
    assert_eq!(fx, vec!["{A}".to_string()]);
    assert!(roll::pool_fx(&c, &["{A}".to_string()]).is_empty());
    // Le pool d'Init : l'effet de l'utilisateur, rien d'autre (CP Source,
    // le sequenceur et le bridge restent ; les formes, les notes et la
    // banque partent parce qu'elles ne servent plus : `crate::init`).
    let kept: Vec<&str> =
        c.fx.iter()
            .enumerate()
            .filter(|(i, f)| !roll::in_pool(c.kind(*i), &f.guid, &[]))
            .map(|(_, f)| f.guid.as_str())
            .collect();
    assert_eq!(kept, vec!["{Q}", "{N}", "{S}", "{B}", "{L}"]);
    // Un preset v1 retire les effets de l'utilisateur, jamais CP Source.
    assert_ne!(c.kind(2), FxKind::User);
    // Tous les axes, souvent : les reglages menes de CP Source ne bougent
    // pas (seules les cles du pool sont tirees).
    let (lfo, pad) = source_led();
    let mut t = Track::default();
    t.params.insert(pkey("{S}", 5), lfo);
    t.params.insert(pkey("{S}", 26), pad);
    let before = t.params.clone();
    let keys: Vec<String> = fx
        .iter()
        .flat_map(|g| (0..50).map(move |i| pkey(g, i)))
        .collect();
    let s = Settings {
        mod_prob: 1.0,
        ..Settings::default()
    };
    let mut rng = Rng::new(3);
    for _ in 0..50 {
        roll::select(&mut t, &keys, &s, &mut rng);
        roll::mods(&mut t, &keys, &s, &mut rng);
        roll::xy(&mut t, &keys, false, &mut rng);
        roll::invert(&mut t, &keys, &mut rng);
        roll::bases(&mut t, &keys, &s, &mut rng);
        roll::ranges(&mut t, &keys, &s, &mut rng);
    }
    for (k, p) in &before {
        assert_eq!(&t.params[k], p, "{k}");
    }
    assert!(
        t.tracked().any(|(k, _)| k.starts_with("{A}")),
        "le pool, lui, est tire"
    );
    // BY et OR ne tirent que les places du pool : CP Source n'en a pas.
    assert_eq!(roll::bypass(fx.len(), 1.0, &mut rng), vec![false]);
    assert_eq!(roll::order(fx.len(), &mut rng), vec![0]);
    // Ses liens tiennent apres ROLL.
    let p = plan(&t, &c, &Ctx::default());
    assert!(p.links.iter().any(|l| l.fx == 2 && l.param == 5));
    assert!(p.links.iter().any(|l| l.fx == 2 && l.param == 26));
}

#[test]
fn a_snapshot_keeps_the_links_of_cp_source() {
    let (lfo, pad) = source_led();
    let mut t = Track::default();
    t.params.insert(pkey("{S}", 5), lfo.clone());
    t.params.insert(pkey("{S}", 26), pad.clone());
    // Un reglage du Sound Gen mene, et un reglage relache (ni source ni
    // axe) qui ne se garde pas.
    let mut sg = lfo.clone();
    sg.srcs[0].slot = 3;
    t.params.insert(pkey("{G}", 41), sg.clone());
    t.params.insert(
        pkey("{S}", 9),
        PState {
            sel: true,
            x: false,
            y: false,
            ..PState::default()
        },
    );
    // Un effet de l'utilisateur : le snapshot le range par son nom, pas ici.
    t.params.insert(pkey("{A}", 1), pad.clone());
    let here = Internals {
        sg: Some("{G}".into()),
        source: Some("{S}".into()),
        bridge: Some("{B}".into()),
        ..Internals::default()
    };
    let int = preset::internal_capture(&t, &here);
    assert_eq!(int.len(), 3);
    assert_eq!(int.get(&("source".to_string(), 5)), Some(&lfo));
    assert_eq!(int.get(&("source".to_string(), 26)), Some(&pad));
    assert_eq!(int.get(&("sg".to_string(), 41)), Some(&sg));
    // Dans un preset, sur disque, et relu.
    let mut p = Preset::default();
    p.snapshots.insert(
        "Snapshot1".into(),
        Snapshot {
            internal: int.clone(),
            ..Snapshot::default()
        },
    );
    let back = preset::decode(&preset::encode(&p)).unwrap();
    let s = &back.snapshots["Snapshot1"];
    assert_eq!(s.internal, int);
    // Rappele sur une autre piste (d'autres GUID) : chaque reglage retrouve
    // son effet par son genre ; ce que CP Source portait d'autre s'en va ;
    // l'effet de l'utilisateur ne bouge pas.
    let mut t2 = Track::default();
    t2.params.insert(pkey("{S2}", 7), lfo.clone());
    t2.params.insert(pkey("{A2}", 1), pad.clone());
    let there = Internals {
        sg: Some("{G2}".into()),
        source: Some("{S2}".into()),
        bridge: Some("{B2}".into()),
        ..Internals::default()
    };
    preset::internal_restore(&mut t2, &there, &s.internal);
    assert_eq!(t2.params.get(&pkey("{S2}", 5)), Some(&lfo));
    assert_eq!(t2.params.get(&pkey("{S2}", 26)), Some(&pad));
    assert_eq!(t2.params.get(&pkey("{G2}", 41)), Some(&sg));
    assert!(!t2.params.contains_key(&pkey("{S2}", 7)));
    assert_eq!(t2.params.get(&pkey("{A2}", 1)), Some(&pad));
    // Sans CP Source sur la piste, ses reglages ne vont nulle part : jamais
    // sur le bridge (ni un genre inconnu).
    let mut weird = s.internal.clone();
    weird.insert(("xyz".into(), 1), lfo.clone());
    let mut t3 = Track::default();
    let only_bridge = Internals {
        bridge: Some("{B3}".into()),
        ..Internals::default()
    };
    preset::internal_restore(&mut t3, &only_bridge, &weird);
    assert!(t3.params.is_empty());
}

#[test]
fn an_older_snapshot_finds_cp_source_by_name() {
    // Avant le 2026-12-20, CP Source etait un effet de l'utilisateur : le
    // snapshot la rangeait par son nom.
    let (lfo, pad) = source_led();
    let mut old = Snapshot::default();
    let label = "CLAPi: CP Source (CP Studio)";
    old.fx.push((label.into(), false));
    old.fx.push(("VST3: Pro-Q 3 (FabFilter)".into(), false));
    old.params.insert(format!("{label}||Shape"), lfo.clone());
    old.params.insert(format!("{label}||B Shape"), pad.clone());
    old.params
        .insert("VST3: Pro-Q 3 (FabFilter)||Gain".into(), pad.clone());
    // Sa boite aux lettres « Sample », que ROLL avait tiree : jamais reprise.
    old.params.insert(format!("{label}||Sample"), pad.clone());
    let mut names: Vec<String> = ["Mode", "Shape", "B Shape", "Gain"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let mb = cp_source::mailbox::PARAMS[0];
    names.resize(mb, "-".into());
    names.push("Sample".into());
    let got = preset::legacy_source(&old, &names);
    assert_eq!(got.len(), 2);
    assert_eq!(got.get(&1), Some(&lfo));
    assert_eq!(got.get(&2), Some(&pad));
    assert!(!got.contains_key(&mb));
    // Rangee par genre : rien a reprendre par le nom.
    old.internal.insert(("source".into(), 1), lfo);
    assert!(preset::legacy_source(&old, &names).is_empty());
}

fn pool(n: usize) -> Vec<String> {
    (0..n).map(|i| pkey("{A}", i)).collect()
}

#[test]
fn roll_tracks_between_min_and_max() {
    let mut rng = Rng::new(7);
    let s = Settings::default();
    let p = pool(40);
    for _ in 0..50 {
        let mut t = Track::default();
        roll::select(&mut t, &p, &s, &mut rng);
        let n = t.tracked_count();
        assert!((3..=8).contains(&n), "{n}");
    }
    let mut t = Track::default();
    roll::select(&mut t, &pool(2), &s, &mut rng);
    assert_eq!(t.tracked_count(), 2);
}

#[test]
fn roll_bases_stay_in_the_span_around_its_center() {
    let mut rng = Rng::new(3);
    let s = Settings::default();
    let p = pool(20);
    let mut t = Track::default();
    for k in &p {
        t.param_mut(k).sel = true;
    }
    let out = roll::bases(&mut t, &p, &s, &mut rng);
    assert_eq!(out.len(), 20);
    assert!(out.iter().all(|(_, v)| (0.35..=0.65).contains(v)));
}

#[test]
fn roll_xy_is_exclusive_and_skips_sourced_params() {
    let mut rng = Rng::new(11);
    let p = pool(30);
    let mut t = Track::default();
    for k in &p {
        t.param_mut(k).sel = true;
    }
    t.param_mut(&p[0]).srcs.push(Src::new(1, 0.5));
    t.param_mut(&p[0]).x = true;
    t.param_mut(&p[0]).y = true;
    roll::xy(&mut t, &p, true, &mut rng);
    assert!(t.params[&p[0]].x && t.params[&p[0]].y);
    assert!(p[1..].iter().all(|k| t.params[k].x != t.params[k].y));
}

#[test]
fn roll_order_is_a_permutation() {
    let mut rng = Rng::new(5);
    let mut o = roll::order(9, &mut rng);
    o.sort();
    assert_eq!(o, (0..9).collect::<Vec<_>>());
}

#[test]
fn granular_blends_near_grains() {
    let keys = vec![pkey("{A}", 0)];
    let pad = Pad::default();
    let mut rng = Rng::new(1);
    let g = init_grains(3, &keys, &pad, &mut rng);
    assert_eq!(g.len(), 9);
    // Sur un grain : sa valeur.
    let v = granular_values(&g, 3, g[4].x, g[4].y);
    assert!((v[&keys[0]] - g[4].values[&keys[0]]).abs() < 1e-12);
    // Entre deux grains voisins : entre leurs valeurs.
    let (a, b) = (g[3].values[&keys[0]], g[4].values[&keys[0]]);
    let mid = granular_values(&g, 3, (g[3].x + g[4].x) / 2.0, g[4].y)[&keys[0]];
    assert!(mid >= a.min(b) - 1e-9 && mid <= a.max(b) + 1e-9);
}

#[test]
fn figures_are_continuous_and_inside_the_zone() {
    let zone = [0.2, 0.8, 0.1, 0.5];
    for mode in 0..6u8 {
        let mut last = figure_point(mode, 0.0, 0.8, zone);
        for i in 1..=400 {
            let p = figure_point(mode, i as f64 / 400.0, 0.8, zone);
            assert!(
                p.0 >= 0.2 - 1e-9 && p.0 <= 0.8 + 1e-9 && p.1 >= 0.1 - 1e-9 && p.1 <= 0.5 + 1e-9
            );
            let d = ((p.0 - last.0).powi(2) + (p.1 - last.1).powi(2)).sqrt();
            assert!(d < 0.05, "figure {mode} jumps at {i}: {d}");
            last = p;
        }
    }
}

#[test]
fn a_preset_reads_back() {
    let mut p = Preset {
        pad: Pad {
            fig_mode: 2,
            ..Pad::default()
        },
        ..Preset::default()
    };
    p.macros[1] = 0.25;
    p.macro_names[1] = "Wobble".into();
    let mut ps = PState {
        sel: true,
        base: 0.3,
        ..PState::default()
    };
    ps.add_source(2).unwrap();
    p.fx.push(PresetFx {
        name: "VST3: Pro-Q 3 (FabFilter)".into(),
        ident: "VST3: Pro-Q 3 (FabFilter)".into(),
        renamed: "My EQ".into(),
        enabled: true,
        detached: false,
        preset: String::new(),
        chunk: Some(("vst_chunk".into(), "AAAA==".into())),
        raw: vec![0.0, 0.5, 1.0],
        params: [(4usize, ("Gain".to_string(), ps.clone()))]
            .into_iter()
            .collect(),
    });
    p.sg = Some((true, vec![0.1, 0.2]));
    p.bank = Some(vec![1.0, 0.0]);
    p.routes = "v1;m:2=1@0.5000".into();
    p.internal.insert(("bridge".into(), 6), ps.clone());
    let s = Snapshot {
        internal: [(("bank".to_string(), 2usize), ps.clone())]
            .into_iter()
            .collect(),
        params: [("Pro-Q 3||Gain".to_string(), ps)].into_iter().collect(),
        fx: vec![("VST3: Pro-Q 3 (FabFilter)".into(), true)],
        ..Snapshot::default()
    };
    p.snapshots.insert("Snapshot1".into(), s.clone());
    p.snapshots.insert("Snapshot4".into(), s);
    let back = preset::decode(&preset::encode(&p)).unwrap();
    assert_eq!(back, p);
    assert_eq!(next_snapshot_name(&p), "Snapshot5");
    assert_eq!(preset::file_name("a/b: c"), "a_b_ c.fxc");
}

#[test]
fn an_exact_preset_reads_back_with_its_chain_and_state() {
    let mut p = Preset::default();
    p.snapshots.insert("Snapshot1".into(), Snapshot::default());
    p.state = Some("cps_fxc 1\npad nav=0\np {A}#0 sel=1\n\ngrain 0.5 0.5 {A}#1=0.2".into());
    p.chain = Some(vec![
        "BYPASS 0 0 0".into(),
        "<JS \"FX Constellation - Sequencer.jsfx\" \"\"".into(),
        "1 1 0\t2".into(),
        ">".into(),
        "<JS_SER".into(),
        "state 3".into(),
        "ext X".into(),
        ">".into(),
        "FXID {A}".into(),
    ]);
    p.exts.insert("FXC_ROUTES".into(), "v1;m:2=1@0.5".into());
    p.exts.insert("CP_FXC_SG_PARK".into(), "a\tb\nc\\d".into());
    let text = preset::encode(&p);
    assert!(text.starts_with("cps_fxc_preset 2\n"));
    let back = preset::decode(&text).unwrap();
    assert_eq!(back, p);
    // Une version 1 se lit encore.
    let v1 = text.replacen("cps_fxc_preset 2", "cps_fxc_preset 1", 1);
    assert!(preset::decode(&v1).is_some());
}

/// Un preset sur disque se relit, et son etat ne nomme que des effets de sa
/// chaine : `CP_FXC_PRESET=<fichier> cargo test -p cp_fxc preset_file -- --ignored`.
#[test]
#[ignore]
fn a_preset_file_on_disk_reads() {
    let Ok(path) = std::env::var("CP_FXC_PRESET") else {
        return;
    };
    let text = std::fs::read_to_string(&path).unwrap();
    let p = preset::decode(&text).expect("un preset");
    let chain = p.chain.expect("une chaine (version 2)");
    let ids = crate::chain::fx_ids(&chain);
    let st = store::decode(p.state.as_deref().expect("un etat")).expect("un etat lisible");
    for k in st.params.keys() {
        let (g, _) = crate::model::split_pkey(k).expect("une cle");
        assert!(ids.iter().any(|i| i == g), "{k} hors de la chaine");
    }
    eprintln!(
        "{} effets, {} parametres suivis, {} cles",
        ids.len(),
        st.tracked_count(),
        p.exts.len()
    );
}

#[test]
fn a_global_source_is_retargeted_everywhere() {
    use crate::model::{PState, Src, Track};
    let mut t = Track::default();
    let mut ps = PState::default();
    let mut s = Src::new(103, 0.5);
    s.dmods.push(Src::new(103, 0.2));
    ps.srcs.push(s);
    ps.srcs.push(Src::new(2, 0.3));
    t.params.insert("k".into(), ps);
    t.pad.src_y = 105;
    assert_eq!(t.global_slots(), vec![103, 105]);
    assert_eq!(t.retarget_slot(103, 4), 2);
    assert_eq!(t.retarget_slot(105, 6), 1);
    assert!(t.global_slots().is_empty());
    assert_eq!(t.params["k"].srcs[0].dmods[0].slot, 4);
    assert_eq!(t.pad.src_y, 6);
}

// ---------------------------------------------------------------------------
// ENV 1-4 dans le JSFX Notes, le JSFX Keys (phase 3).

/// Un reglage mene par la source `slot`.
fn led_by(slot: i32) -> PState {
    let mut ps = PState {
        sel: true,
        base: 0.3,
        range: 0.5,
        x: false,
        y: false,
        ..PState::default()
    };
    ps.add_source(slot).unwrap();
    ps
}

/// Une piste d'avant : le Sound Gen (1), un effet de l'utilisateur (2), la
/// banque (3) ; `notes` : avec le JSFX Notes (0) de `np` parametres.
fn chain_sg(notes: Option<usize>) -> Chain {
    let mut c = Chain {
        fx: vec![
            fx("{G}", "JS: FX Constellation - Sound Generator", 150),
            fx("{A}", "VST3: Pro-Q 3 (FabFilter)", 50),
            fx("{L}", "JS: CP_Mod LFO", 158),
        ],
    };
    if let Some(np) = notes {
        c.fx.insert(0, fx("{N}", "JS: FX Constellation - Notes", np));
    }
    c
}

#[test]
fn the_keys_jsfx_is_a_hidden_system_effect() {
    for n in [
        "JS: FX Constellation - Keys",
        "JS: FX Constellation - Keys.jsfx",
        kbd::NAME,
    ] {
        assert_eq!(fx_kind(n), FxKind::Keys, "{n}");
        assert!(cp_fxlist::is_internal(n), "{n}");
    }
    assert_eq!(fx_kind(notes::NAME), FxKind::Notes);
    // En tete de la chaine : jamais dans le pool de ROLL, garde par Init,
    // jamais une destination ni une source.
    let mut c = chain_ws();
    c.fx.insert(0, fx("{K}", "JS: FX Constellation - Keys", 7));
    assert!(!roll::in_pool(c.kind(0), "{K}", &[]));
    assert_eq!(roll::pool_fx(&c, &[]), vec!["{A}".to_string()]);
    let mut t = Track::default();
    t.params.insert(pkey("{K}", kbd::NOTE), led_by(2));
    let p = plan(&t, &c, &Ctx::default());
    assert!(p.links.is_empty());
    assert!(!crate::links::owned(Some(FxKind::Keys), None));
}

#[test]
fn an_envelope_reads_the_notes_jsfx() {
    // chain_ws : le JSFX Notes en 1, CP Source en 2, l'effet en 3.
    let c = chain_ws();
    for n in 1..=4u8 {
        let mut t = Track::default();
        t.params.insert(pkey("{A}", 4), led_by(200 + n as i32));
        let p = plan(&t, &c, &Ctx::default());
        assert_eq!(
            p.links
                .iter()
                .map(|l| (l.fx, l.param, l.src))
                .collect::<Vec<_>>(),
            vec![(
                3,
                4,
                LSrc::Fx {
                    fx: 1,
                    param: notes::ENV_OUT[n as usize - 1]
                }
            )],
            "ENV {n}"
        );
        // Unipolaire : neutre 0.
        assert!(p.links[0].offset.abs() < 1e-12);
        assert!(!p.notes_unused && !p.notes_missing && !p.notes_short);
    }
    // Le Sound Gen d'une piste d'avant ne les porte plus des qu'il y a un
    // JSFX Notes.
    let c = chain_sg(Some(48));
    let mut t = Track::default();
    t.params.insert(pkey("{A}", 4), led_by(202));
    let p = plan(&t, &c, &Ctx::default());
    assert_eq!(
        p.links[0].src,
        LSrc::Fx {
            fx: 0,
            param: notes::ENV_OUT[1]
        }
    );
}

#[test]
fn the_sound_gen_carries_the_envelopes_until_converted() {
    // Sans JSFX Notes : le Sound Gen, et rien a poser tant qu'il les porte.
    let mut t = Track::default();
    t.params.insert(pkey("{A}", 4), led_by(203));
    let p = plan(&t, &chain_sg(None), &Ctx::default());
    assert_eq!(
        p.links[0].src,
        LSrc::Fx {
            fx: 0,
            param: sg::ENV_OUT[2]
        }
    );
    assert!(!p.notes_missing && !p.notes_unused);
    // Un JSFX Notes d'avant le bloc ENV (13 curseurs + 3 de REAPER) : le
    // Sound Gen en repli, et le JSFX est a refaire.
    let p = plan(&t, &chain_sg(Some(16)), &Ctx::default());
    assert_eq!(
        p.links[0].src,
        LSrc::Fx {
            fx: 1,
            param: sg::ENV_OUT[2]
        }
    );
    assert!(p.notes_short && !p.notes_unused);
    // Ni JSFX Notes ni Sound Gen : le JSFX Notes est demande.
    let mut t2 = Track::default();
    t2.params.insert(pkey("{A}", 4), led_by(201));
    let p = plan(&t2, &chain(), &Ctx::default());
    assert!(p.links.is_empty());
    assert!(p.notes_missing);
    // Une source de note le demande toujours, Sound Gen ou non.
    let mut t3 = Track::default();
    t3.params.insert(pkey("{A}", 4), led_by(231));
    assert!(plan(&t3, &chain_sg(None), &Ctx::default()).notes_missing);
}

#[test]
fn the_notes_jsfx_is_wanted_by_envelopes_and_its_settings() {
    let c = chain_ws();
    // Personne : a retirer.
    assert!(plan(&Track::default(), &c, &Ctx::default()).notes_unused);
    // La piste tient une enveloppe ou une source de note (ses modulateurs),
    // sans aucun lien : il reste, et se pose s'il manque.
    let keep = Ctx {
        keep_notes: true,
        ..Ctx::default()
    };
    assert!(!plan(&Track::default(), &c, &keep).notes_unused);
    assert!(plan(&Track::default(), &chain(), &keep).notes_missing);
    assert!(!plan(&Track::default(), &chain(), &Ctx::default()).notes_missing);
    // Une enveloppe en profondeur (un lien sur un lien) le garde.
    let mut ps = led_by(2);
    ps.srcs[0].dmods.push(Src::new(204, 0.5));
    let mut t = Track::default();
    t.params.insert(pkey("{A}", 4), ps);
    let p = plan(&t, &c_mix_ws(), &Ctx::default());
    assert!(!p.notes_unused, "lien sur un lien");
    // Un reglage d'enveloppe mene (ENV 2 Attack par l'LFO 3) : une
    // destination, et le JSFX reste.
    let a2 = notes::env_p(1, notes::E_ATTACK);
    let mut t = Track::default();
    t.params.insert(pkey("{N}", a2), led_by(3));
    let p = plan(&t, &c, &Ctx::default());
    assert_eq!(
        p.links.iter().map(|l| (l.fx, l.param)).collect::<Vec<_>>(),
        vec![(1, a2)]
    );
    assert!(!p.notes_unused);
    // Jamais ses sorties ni ses sources de note.
    for o in [notes::ENV_OUT[0], 0, notes::KGATE] {
        let mut t = Track::default();
        t.params.insert(pkey("{N}", o), led_by(3));
        let p = plan(&t, &c, &Ctx::default());
        assert!(p.links.is_empty(), "{o}");
    }
}

/// chain_ws avec le Mod Mix en tete (les indices decalent de 1).
fn c_mix_ws() -> Chain {
    let mut c = chain_ws();
    c.fx.insert(0, fx("{M}", "JS: FX Constellation - Mod Mix", 243));
    c
}

#[test]
fn envelope_links_are_adopted_back() {
    let c = chain_ws();
    let mut t = Track::default();
    t.params.insert(pkey("{A}", 4), led_by(201));
    t.params.insert(pkey("{S}", 13), led_by(204));
    let a2 = notes::env_p(1, notes::E_DECAY);
    t.params.insert(pkey("{N}", a2), led_by(2));
    let p = plan(&t, &c, &Ctx::default());
    assert_eq!(p.links.len(), 3);
    let reads = as_read(&p);
    let none = |_: usize, _: usize| 0.0;
    let mut back = Track::default();
    assert_eq!(adopt(&mut back, &c, &reads, &none, &Unis::default()), 3);
    for k in [pkey("{A}", 4), pkey("{S}", 13), pkey("{N}", a2)] {
        let (a, b) = (&t.params[&k], &back.params[&k]);
        let sa: Vec<i32> = a.srcs.iter().map(|s| s.slot).collect();
        let sb: Vec<i32> = b.srcs.iter().map(|s| s.slot).collect();
        assert_eq!(sa, sb, "{k}");
        assert!((a.base - b.base).abs() < 1e-9, "{k}");
    }
    assert_eq!(plan(&back, &c, &Ctx::default()).links, p.links);
    // Une sortie du JSFX Notes trouvee comme destination ne s'adopte pas.
    let stray = ReadLink {
        fx: 1,
        param: notes::ENV_OUT[0],
        src: LSrc::Fx {
            fx: 5,
            param: bank::out(1),
        },
        offset: -0.5,
        scale: 0.5,
        baseline: 0.5,
    };
    let mut t3 = Track::default();
    assert_eq!(adopt(&mut t3, &c, &[stray], &none, &Unis::default()), 0);
    // Les sources : 201..204 du JSFX Notes, 231..234 toujours.
    for n in 0..4 {
        assert_eq!(
            crate::adopt::slot_of_source(
                &c,
                LSrc::Fx {
                    fx: 1,
                    param: notes::ENV_OUT[n]
                }
            ),
            Some((201 + n as i32, None))
        );
        assert_eq!(
            crate::adopt::slot_of_source(&c, LSrc::Fx { fx: 1, param: n }),
            Some((231 + n as i32, None))
        );
    }
    assert_eq!(
        crate::adopt::slot_of_source(
            &c,
            LSrc::Fx {
                fx: 1,
                param: notes::env_p(0, notes::E_ATTACK)
            }
        ),
        None
    );
}

#[test]
fn a_snapshot_keeps_its_shapes_and_an_old_one_finds_them_by_the_code_map() {
    use crate::migrate::CodeMap;
    use crate::mods::{shape_line, shape_of_line};
    // Un snapshot d'aujourd'hui : les formes par leur source, et un reglage
    // de forme mene (par genre, « shapes »).
    let mut s = Snapshot::default();
    let mut adsr = cp_shape::Preset::Adsr.shape();
    adsr.ms = 750.0;
    s.shapes.insert(302, shape_line(&adsr));
    let mut led = PState::default();
    led.add_source(231).unwrap();
    s.internal.insert(("shapes".into(), 14), led.clone());
    let mut p = Preset::default();
    p.snapshots.insert("A".into(), s.clone());
    let back = preset::decode(&preset::encode(&p)).unwrap();
    let b = &back.snapshots["A"];
    assert_eq!(b, &s);
    assert_eq!(shape_of_line(&b.shapes[&302]).unwrap(), adsr);
    let here = Internals {
        shapes: Some("{H}".into()),
        ..Internals::default()
    };
    let mut t = Track::default();
    preset::internal_restore(&mut t, &here, &b.internal);
    assert_eq!(t.params[&pkey("{H}", 14)], led);
    // Un snapshot d'avant les formes : ses sources 1..8 et 201..204, et les
    // reglages de sa banque. La table de la piste les recale ; ses liens
    // gardent leurs profondeurs.
    let mut old = PState::default();
    old.add_source(3).unwrap();
    old.add_source(202).unwrap();
    old.srcs[1].depth = -0.3;
    old.srcs[1].dmods.push(Src::new(3, 0.5));
    let codes = CodeMap::from_text("3:301,202:305");
    let mut now = old.clone();
    codes.apply_state(&mut now);
    assert_eq!(
        (
            now.srcs[0].slot,
            now.srcs[1].slot,
            now.srcs[1].dmods[0].slot
        ),
        (301, 305, 301)
    );
    assert_eq!((now.srcs[1].depth, now.srcs[1].dmods[0].depth), (-0.3, 0.5));
    assert_eq!(now.range, old.range);
}

#[test]
fn mo_rolls_shapes_of_the_track() {
    let mut t = Track::default();
    let keys: Vec<String> = (0..20).map(|i| pkey("{A}", i)).collect();
    for k in &keys {
        t.param_mut(k).sel = true;
    }
    let s = Settings {
        mod_prob: 1.0,
        lfo_slots: 3,
        ..Settings::default()
    };
    let mut rng = Rng::new(9);
    assert!(roll::mods(&mut t, &keys, &s, &mut rng));
    for k in &keys {
        let slot = t.params[k].srcs[0].slot;
        assert!((301..=303).contains(&slot), "{slot}");
    }
    let mut sh = cp_shape::Shape::default();
    sh.seed = 5;
    sh.bipolar = false;
    let rr = roll::SlotRoll {
        shape: Some(4),
        rate: Some(3.0),
        sync: Some(0),
        phase: Some(0.25),
    };
    roll::apply_roll(&mut sh, &rr);
    assert_eq!(sh.points(), cp_shape::Preset::Square.points().as_slice());
    assert_eq!(
        (sh.hz, sh.sync, sh.phase, sh.seed, sh.bipolar),
        (3.0, None, 0.25, 5, false)
    );
    roll::apply_roll(
        &mut sh,
        &roll::SlotRoll {
            shape: None,
            rate: None,
            sync: Some(5),
            phase: None,
        },
    );
    assert_eq!(sh.sync, Some(cp_shape::Div::BAR));
}

/// Le reglage de chaque axe de ROLL se lit et se pose sur sa pastille.
#[test]
fn each_roll_axis_has_its_dial() {
    use crate::roll::{AXES, Axis, AxisOp, Dial, Settings};
    let mut s = Settings::default();
    // P : combien de parametres, de 1 a 40.
    s.set_dial(Axis::Params, 0.0, 1.0);
    assert_eq!((s.random_min, s.random_max), (1, 40));
    assert_eq!(s.dial(Axis::Params), Some(Dial::Span(0.0, 1.0)));
    assert_eq!(s.dial_text(Axis::Params), "1–40");
    s.reset_dial(Axis::Params);
    assert_eq!((s.random_min, s.random_max), (3, 8));
    // Une borne basse ne passe pas la haute.
    s.set_dial(Axis::Ranges, 0.8, 0.5);
    assert_eq!((s.range_min, s.range_max), (0.5, 0.5));
    // Une part.
    AxisOp::Dial(Axis::Bypass, 0.0, 0.426).apply(&mut s);
    assert_eq!(s.dial_text(Axis::Bypass), "43 %");
    // Tout tour complet : lire puis poser ne change rien.
    for a in AXES {
        let before = s.clone();
        match s.dial(a) {
            Some(Dial::Span(lo, hi)) => s.set_dial(a, lo, hi),
            Some(Dial::Part(v)) => s.set_dial(a, v, v),
            None => {}
        }
        assert_eq!(s, before, "{a:?}");
    }
    // MO arme a 0 % prend sa premiere part ; deja regle, il la garde.
    assert_eq!(s.mod_prob, 0.0);
    AxisOp::Arm(Axis::Mods).apply(&mut s);
    assert!(s.is_armed(Axis::Mods));
    assert_eq!(s.mod_prob, 0.25);
    s.set_dial(Axis::Mods, 0.0, 0.6);
    AxisOp::Arm(Axis::Mods).apply(&mut s);
    AxisOp::Arm(Axis::Mods).apply(&mut s);
    assert_eq!(s.mod_prob, 0.6);
    AxisOp::Only(Axis::Order).apply(&mut s);
    assert_eq!(s.armed_count(), 1);
    AxisOp::All.apply(&mut s);
    assert_eq!(s.armed_count(), 8);
}

/// REAPER dit une base a quatre decimales : la notre, si elle s'y arrondit.
#[test]
fn a_base_read_back_keeps_its_decimals() {
    use crate::links::{Unit, exact_base};
    use crate::slots::shapes;
    let p = shapes::p(1, cp_shape::jsfx::Field::Rate);
    let (lo, hi) = cp_shape::jsfx::Field::Rate.range();
    let u = Unit::new(lo, hi, (lo + hi) / 2.0);
    let slow = shapes::norm(p, 0.045_67);
    assert!((u.raw(slow) - 0.045_67).abs() < 1e-9);
    assert_eq!(exact_base(0.0457, &u, [slow]), slow);
    let one = Unit::ONE;
    assert_eq!(exact_base(0.1235, &one, [0.7, 0.123456789]), 0.123456789);
    // Changee ailleurs : la lecture a raison.
    assert_eq!(exact_base(0.77, &one, [0.5, 0.123]), 0.77);
    assert_eq!(exact_base(0.77, &one, []), 0.77);
    assert_eq!(exact_base(30.0, &Unit::new(0.0, 100.0, 50.0), [0.4]), 0.3);
}

/// La base d'un lien s'ecrit dans l'unite du reglage (les bornes que REAPER
/// a dites, et ce qu'il a joue, le 2026-12-24).
#[test]
fn a_base_is_written_in_the_unit_of_its_knob() {
    use crate::links::Unit;
    for (lo, hi, mid, raw) in [
        (0.0, 100.0, 50.0, 40.0),
        (-50.0, 50.0, 0.0, -10.0),
        (0.0, 1.0, 0.5, 0.4),
        // Un gain de ReaEQ : 0 dB au milieu du bouton.
        (0.0, 4.0, 1.0, 0.8),
        (0.0, 1.0, 0.25, 0.2),
        // A l'envers, et sans milieu.
        (100.0, 0.0, 50.0, 60.0),
        (0.0, 10.0, 0.0, 4.0),
    ] {
        let u = Unit::new(lo, hi, mid);
        assert!((u.raw(0.4) - raw).abs() < 1e-9, "{u:?} {}", u.raw(0.4));
        for k in 0..=20 {
            let v = k as f64 / 20.0;
            assert!((u.norm(u.raw(v)) - v).abs() < 1e-9, "{u:?} {v}");
        }
    }
    assert_eq!(Unit::new(0.0, 0.0, 0.0), Unit::ONE);
    assert_eq!(Unit::new(f64::NAN, 1.0, 0.0), Unit::ONE);
}
