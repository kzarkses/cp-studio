//! Le popover d'un bouton module et la modulation d'une modulation (la
//! maquette `ModPopup.dc.html`) : ouvrir, fermer, chaque controle et son
//! action, RANGE, les puces d'un lacher, l'anneau qui respire, la
//! repeinte partielle, et des planches (`%TEMP%\cp_fxc_modpop_*.png`).

use std::time::{Duration, Instant};

use super::*;
use crate::modpop::{DWELL, LINGER, range_drag, range_ends, reach};
use cp_fxc::links::add_dmod;
use cp_fxc::slots::{mix, shapes};
use cp_source::p as sp;

const CUT: usize = sp::CUTOFF;

fn cut_key() -> String {
    pkey("{SRC}", CUT)
}

fn guids() -> Guids {
    Guids {
        source: Some("{SRC}".into()),
        seq: Some("{SEQ}".into()),
        notes: Some("{NT}".into()),
        shapes: Some("{H}".into()),
        bridge: Some("{BR}".into()),
        ..Guids::default()
    }
}

/// La piste de la maquette : le Cutoff de la Source mene par Shape 1 (BI,
/// 35 %) et ENV 1 (UNI, 20 %), Reso par Steps 3 ; les sources a l'instant.
fn mock() -> (World, Js) {
    let mut w = world();
    let mut ps = PState {
        sel: true,
        base: 0.4,
        range: 0.35,
        x: false,
        y: false,
        ..PState::default()
    };
    ps.add_source(301).unwrap();
    ps.add_source(304).unwrap();
    ps.srcs[1].depth = 0.2;
    w.t.params.insert(cut_key(), ps);
    let mut reso = PState {
        sel: true,
        base: 0.2,
        range: 0.25,
        x: false,
        y: false,
        ..PState::default()
    };
    reso.add_source(303).unwrap();
    w.t.params.insert(pkey("{SRC}", sp::RESO), reso);
    w.mods[0].name = "Shape 1".into();
    w.mods[1].name = "Shape 2".into();
    w.src = [(301, 0.8), (302, 0.7), (303, 0.25), (304, 0.8)].into();
    let src = Js {
        raw: cp_source::PARAMS.iter().map(|(_, v)| *v).collect(),
        norm: cp_source::PARAMS.iter().map(|(_, v)| *v).collect(),
        enabled: true,
    };
    (w, src)
}

/// La Source devant, toutes ses bandes ouvertes.
fn source_view() -> View {
    let mut v = fx_view();
    v.src_open = 0xff;
    v.show_panel("source");
    v
}

const W: f32 = 1500.0;
const H: f32 = 1400.0;

fn click_at(v: &mut View, x: f32, y: f32) -> [Option<Act>; 2] {
    [
        v.event(&down(x, y, Button::Left, none())),
        v.event(&up(x, y, Button::Left, none())),
    ]
}

fn card(v: &View) -> Option<R> {
    v.items().iter().find_map(|i| match i.look {
        Look::ModCard { tray: false, .. } => Some(i.r),
        _ => None,
    })
}

fn chips(v: &View) -> Vec<(Ctl, String)> {
    v.items()
        .iter()
        .filter_map(|i| match &i.look {
            Look::DropChip { label, .. } => Some((i.ctl.clone(), label.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn a_click_opens_it_and_esc_or_a_click_outside_closes_it() {
    let (w, src) = mock();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = Data {
        source: Some(&src),
        guids: guids(),
        ..data(&w, &p)
    };
    let th = Theme::dark(1.0);
    let mut v = source_view();
    v.layout(&d, &th, W, H);
    let k = Ctl::Js(SRC, CUT);
    let r = rect(&v, &k);
    // Un clic sans glisser : la fenetre, epinglee, sous le bouton.
    assert_eq!(click_at(&mut v, r.cx(), r.cy()), [None, None]);
    v.layout(&d, &th, W, H);
    let mp = v.mod_pop().expect("ouverte");
    assert!(mp.pinned);
    assert_eq!(mp.key, cut_key());
    let c = card(&v).expect("posee");
    assert!(c.y >= r.bottom() && c.x <= r.cx() && c.right() >= r.cx());
    // Son infobulle se tait : la fenetre dit tout.
    assert_eq!(v.label(&k), "");
    // Echap la ferme.
    assert_eq!(v.key_use(vk::ESCAPE, none()), KeyUse::Eat);
    assert_eq!(v.key(vk::ESCAPE, none()), Some(Act::Changed));
    assert!(v.mod_pop().is_none());
    v.layout(&d, &th, W, H);
    assert!(card(&v).is_none());
    assert_eq!(v.key_use(vk::ESCAPE, none()), KeyUse::NotMine);
    // Un clic de plus la rouvre, un autre sur le bouton la ferme.
    click_at(&mut v, r.cx(), r.cy());
    assert!(v.mod_pop().is_some());
    click_at(&mut v, r.cx(), r.cy());
    assert!(v.mod_pop().is_none());
    // Un clic ailleurs la ferme, et fait ce qu'il fait (ici : rien).
    click_at(&mut v, r.cx(), r.cy());
    v.layout(&d, &th, W, H);
    let (ox, oy) = (W - 5.0, H - 5.0);
    let a = click_at(&mut v, ox, oy);
    assert!(v.mod_pop().is_none(), "{a:?}");
    // Un clic dedans (sur la carte) la garde.
    click_at(&mut v, r.cx(), r.cy());
    v.layout(&d, &th, W, H);
    let c = card(&v).unwrap();
    click_at(&mut v, c.x + 4.0, c.bottom() - 4.0);
    assert!(v.mod_pop().is_some());
    // La croix la ferme.
    v.layout(&d, &th, W, H);
    let x = rect(&v, &Ctl::ModPopClose);
    assert_eq!(click_at(&mut v, x.cx(), x.cy()), [None, None]);
    assert!(v.mod_pop().is_none());
    // Le bouton disparait (un autre panneau devant) : elle se ferme.
    click_at(&mut v, r.cx(), r.cy());
    v.layout(&d, &th, W, H);
    assert!(v.mod_pop().is_some());
    v.show_panel("fx");
    v.layout(&d, &th, W, H);
    assert!(v.mod_pop().is_none());
    assert!(card(&v).is_none());
    // Un bouton sans modulation n'en a pas.
    v.show_panel("source");
    v.layout(&d, &th, W, H);
    let dr = rect(&v, &Ctl::Js(SRC, sp::DRIVE));
    click_at(&mut v, dr.cx(), dr.cy());
    assert!(v.mod_pop().is_none());
    // Ses modulations retirees, elle se ferme.
    click_at(&mut v, r.cx(), r.cy());
    v.layout(&d, &th, W, H);
    assert!(v.mod_pop().is_some());
    let mut w2 = mock().0;
    w2.t.params.get_mut(&cut_key()).unwrap().srcs.clear();
    let d2 = Data {
        source: Some(&src),
        guids: guids(),
        ..data(&w2, &p)
    };
    v.layout(&d2, &th, W, H);
    assert!(v.mod_pop().is_none());
}

#[test]
fn a_drag_or_a_double_click_on_the_knob_never_opens_it() {
    let (w, src) = mock();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = Data {
        source: Some(&src),
        guids: guids(),
        ..data(&w, &p)
    };
    let th = Theme::dark(1.0);
    let mut v = source_view();
    v.layout(&d, &th, W, H);
    let k = Ctl::Js(SRC, CUT);
    let r = rect(&v, &k);
    // Tourner le bouton : sa valeur, jamais la fenetre.
    v.event(&down(r.cx(), r.cy(), Button::Left, none()));
    assert!(matches!(
        v.event(&mv(r.cx(), r.cy() - 30.0, none())),
        Some(Act::Value(ref c, _)) if c == &k
    ));
    assert_eq!(
        v.event(&up(r.cx(), r.cy() - 30.0, Button::Left, none())),
        Some(Act::End(k.clone()))
    );
    assert!(v.mod_pop().is_none());
    // Le double-clic : le defaut, la fenetre telle qu'elle etait (fermee).
    assert_eq!(
        double_click(&mut v, r.cx(), r.cy(), none()),
        [None, None, Some(Act::Reset(k.clone())), None]
    );
    assert!(v.mod_pop().is_none());
    // Ouverte avant : elle le reste.
    click_at(&mut v, r.cx(), r.cy());
    v.layout(&d, &th, W, H);
    assert_eq!(
        double_click(&mut v, r.cx(), r.cy(), none())[2],
        Some(Act::Reset(k.clone()))
    );
    assert!(v.mod_pop().is_some_and(|m| m.pinned && m.ctl == k));
    // Alt+clic et Shift+clic gardent leurs gestes.
    let alt = Mods {
        alt: true,
        ..Mods::default()
    };
    v.close_mod_pop();
    v.event(&down(r.cx(), r.cy(), Button::Left, alt));
    assert!(matches!(
        v.event(&up(r.cx(), r.cy(), Button::Left, alt)),
        Some(Act::Click(_, _))
    ));
    assert!(v.mod_pop().is_none());
    // Le mode Map garde le sien.
    v.map = true;
    click_at(&mut v, r.cx(), r.cy());
    assert!(v.mod_pop().is_none());
}

#[test]
fn resting_on_a_knob_opens_it_for_a_while() {
    let (w, src) = mock();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = Data {
        source: Some(&src),
        guids: guids(),
        ..data(&w, &p)
    };
    let th = Theme::dark(1.0);
    let mut v = source_view();
    v.layout(&d, &th, W, H);
    let k = Ctl::Js(SRC, CUT);
    let r = rect(&v, &k);
    v.event(&mv(r.cx(), r.cy(), none()));
    let t0 = Instant::now();
    // Passer ne l'ouvre pas ; s'arreter, si.
    v.tick(t0);
    assert!(v.mod_pop().is_none());
    v.tick(t0 + DWELL + Duration::from_millis(20));
    let mp = v.mod_pop().expect("ouverte au survol");
    assert!(!mp.pinned);
    v.layout(&d, &th, W, H);
    let c = card(&v).unwrap();
    // La souris va dans la fenetre : elle reste.
    v.event(&mv(c.cx(), c.bottom() - 6.0, none()));
    let t1 = t0 + Duration::from_secs(2);
    v.tick(t1);
    v.tick(t1 + LINGER * 3);
    assert!(v.mod_pop().is_some());
    // Elle la quitte : la fenetre attend un peu, puis se ferme.
    v.event(&mv(5.0, H - 5.0, none()));
    let t2 = t1 + Duration::from_secs(2);
    v.tick(t2);
    assert!(v.mod_pop().is_some(), "elle attend");
    v.tick(t2 + LINGER + Duration::from_millis(1));
    assert!(v.mod_pop().is_none());
    // Un appui dedans l'epingle : elle ne se ferme plus seule.
    v.event(&mv(r.cx(), r.cy(), none()));
    v.tick(Instant::now() + DWELL * 2);
    v.layout(&d, &th, W, H);
    let c = card(&v).unwrap();
    click_at(&mut v, c.x + 4.0, c.bottom() - 4.0);
    assert!(v.mod_pop().is_some_and(|m| m.pinned));
    v.event(&mv(5.0, H - 5.0, none()));
    v.tick(Instant::now() + Duration::from_secs(5));
    v.tick(Instant::now() + Duration::from_secs(10));
    assert!(v.mod_pop().is_some());
    // Apres un geste sur le bouton, rester dessus ne rouvre rien.
    v.close_mod_pop();
    v.event(&mv(r.cx(), r.cy(), none()));
    v.event(&down(r.cx(), r.cy(), Button::Left, none()));
    v.event(&mv(r.cx(), r.cy() - 20.0, none()));
    v.event(&up(r.cx(), r.cy() - 20.0, Button::Left, none()));
    v.tick(Instant::now() + Duration::from_secs(3));
    assert!(v.mod_pop().is_none());
}

#[test]
fn each_control_sends_its_act() {
    let (mut w, src) = mock();
    // Shape 2 module deja le montant de Shape 1.
    w.t.param_mut(&cut_key()).srcs[0]
        .dmods
        .push(cp_fxc::model::Src::new(302, 0.5));
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = Data {
        source: Some(&src),
        guids: guids(),
        ..data(&w, &p)
    };
    let th = Theme::dark(1.0);
    let mut v = source_view();
    v.layout(&d, &th, W, H);
    let r = rect(&v, &Ctl::Js(SRC, CUT));
    click_at(&mut v, r.cx(), r.cy());
    v.layout(&d, &th, W, H);
    let key = cut_key();
    // Les rangees : Shape 1, sous elle Shape 2 (son montant), ENV 1.
    let looks: Vec<(Ctl, f64)> = v
        .items()
        .iter()
        .filter_map(|i| match i.look {
            Look::Amount { v, .. } => Some((i.ctl.clone(), v)),
            _ => None,
        })
        .collect();
    assert_eq!(
        looks,
        [
            (Ctl::LinkDepth(key.clone(), 0), 0.35),
            (Ctl::DmodDepth(key.clone(), 0, 0), 0.5),
            (Ctl::LinkDepth(key.clone(), 1), 0.2),
        ]
    );
    // AMOUNT : le clic pose la valeur sous la souris (le milieu : zero), le
    // glisser la suit, le relacher termine le geste.
    let s = rect(&v, &Ctl::LinkDepth(key.clone(), 0));
    assert_eq!(
        v.event(&down(s.cx(), s.cy(), Button::Left, none())),
        Some(Act::Value(Ctl::LinkDepth(key.clone(), 0), 0.5))
    );
    let a = v.event(&mv(s.x + s.w * 0.75, s.cy(), none()));
    assert!(
        matches!(a, Some(Act::Value(ref c, x)) if *c == Ctl::LinkDepth(key.clone(), 0) && (x - 0.75).abs() < 0.006),
        "{a:?}"
    );
    assert_eq!(
        v.event(&up(s.x + s.w * 0.75, s.cy(), Button::Left, none())),
        Some(Act::End(Ctl::LinkDepth(key.clone(), 0)))
    );
    assert!(v.mod_pop().is_some(), "un geste dedans la garde");
    // Le double-clic : zero.
    assert_eq!(
        double_click(&mut v, s.cx(), s.cy(), none())[2],
        Some(Act::Reset(Ctl::LinkDepth(key.clone(), 0)))
    );
    // La molette : un cran.
    let a = v.event(&Ev::Wheel {
        x: s.cx(),
        y: s.cy(),
        dx: 0.0,
        dy: 1.0,
        mods: none(),
    });
    assert!(
        matches!(a, Some(Act::Value(ref c, x)) if *c == Ctl::LinkDepth(key.clone(), 0) && (x - (0.35 + 0.04 + 1.0) / 2.0).abs() < 1e-9),
        "{a:?}"
    );
    // Le montant de Shape 2 sur celui de Shape 1.
    let ks = rect(&v, &Ctl::DmodDepth(key.clone(), 0, 0));
    assert!(matches!(
        v.event(&down(ks.right() - 1.0, ks.cy(), Button::Left, none())),
        Some(Act::Value(Ctl::DmodDepth(..), x)) if x > 0.95
    ));
    v.event(&up(ks.right() - 1.0, ks.cy(), Button::Left, none()));
    // Alt + clic sur un montant : la modulation part, rien ne se tire.
    let alt = Mods {
        alt: true,
        ..none()
    };
    for (at, gone) in [
        (&s, Ctl::LinkRemove(key.clone(), 0)),
        (&ks, Ctl::DmodRemove(key.clone(), 0, 0)),
    ] {
        assert_eq!(
            v.event(&down(at.cx(), at.cy(), Button::Left, alt)),
            Some(Act::Click(gone, none()))
        );
        assert_eq!(v.event(&mv(at.x + 2.0, at.cy(), alt)), None);
        v.event(&up(at.x + 2.0, at.cy(), Button::Left, alt));
    }
    // UNI / BI, retirer : leurs clics de toujours.
    for c in [
        Ctl::LinkPol(key.clone(), 0),
        Ctl::LinkRemove(key.clone(), 1),
        Ctl::DmodPol(key.clone(), 0, 0),
        Ctl::DmodRemove(key.clone(), 0, 0),
    ] {
        v.layout(&d, &th, W, H);
        let b = rect(&v, &c);
        assert_eq!(
            click_at(&mut v, b.cx(), b.cy())[1],
            Some(Act::Click(c, none()))
        );
    }
    // Les etiquettes : BI pour une forme bipolaire, UNI pour l'enveloppe.
    let chip = |v: &View, c: Ctl| match &v.items().iter().find(|i| i.ctl == c).unwrap().look {
        Look::Chip { label, .. } => label.clone(),
        _ => String::new(),
    };
    assert_eq!(chip(&v, Ctl::LinkPol(key.clone(), 0)), "BI");
    assert_eq!(chip(&v, Ctl::LinkPol(key.clone(), 1)), "UNI");
    // Ce que le module en fait, par les memes chemins que toujours.
    let mut t = w.t.clone();
    let g = t.pad.gesture_range;
    t.param_mut(&key).set_span(0, 0.75 * 2.0 - 1.0, g);
    assert_eq!(t.params[&key].range, 0.5);
    t.param_mut(&key).srcs[0].toggle_pol(0.5);
    assert_eq!(t.params[&key].srcs[0].pol, Some(cp_fxc::slots::Pol::Uni));
    t.param_mut(&key).srcs[0].dmods[0].depth = 1.0 * 2.0 - 1.0;
    t.param_mut(&key).remove_source(1);
    assert_eq!(t.params[&key].srcs.len(), 1);
    t.param_mut(&key).srcs[0].dmods.remove(0);
    assert!(t.params[&key].srcs[0].dmods.is_empty());
}

#[test]
fn range_handles_scale_the_amounts_on_their_side() {
    // Shape 1 (BI, 35 %) et ENV 1 (UNI, 20 %) autour d'une base de 0.4.
    let mods = [(0.35, 0.5), (0.2, 0.0)];
    assert_eq!(reach(0.35, 0.5), (-0.175, 0.175));
    assert_eq!(reach(-0.2, 0.0), (-0.2, 0.0));
    let (lo, hi) = range_ends(0.4, mods.iter().copied());
    assert!((lo - 0.225).abs() < 1e-9 && (hi - 0.775).abs() < 1e-9);
    // Le haut tire a 0.6 : les deux poussent vers le haut, en proportion.
    assert_eq!(range_drag(0.4, &mods, true, 0.6), [(0, 0.19), (1, 0.11)]);
    // Le bas tire a 0.3 : seule la forme bipolaire pousse vers le bas.
    assert_eq!(range_drag(0.4, &mods, false, 0.3), [(0, 0.2)]);
    // Rien ne pousse vers le bas : rien a regler.
    assert!(range_drag(0.4, &[(0.2, 0.0)], false, 0.2).is_empty());
    // Au-dela de la base, une poignee ramene ses montants a zero.
    assert_eq!(range_drag(0.4, &mods, true, 0.1), [(0, 0.0), (1, 0.0)]);
    // Le geste : la poignee du haut, tiree ; une valeur par modulation de
    // ce cote, la fin du geste.
    let (w, src) = mock();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = Data {
        source: Some(&src),
        guids: guids(),
        ..data(&w, &p)
    };
    let th = Theme::dark(1.0);
    let mut v = source_view();
    v.layout(&d, &th, W, H);
    let r = rect(&v, &Ctl::Js(SRC, CUT));
    click_at(&mut v, r.cx(), r.cy());
    v.layout(&d, &th, W, H);
    let key = cut_key();
    let rg = Ctl::ModRange(key.clone());
    let b = rect(&v, &rg);
    let at = |f: f64| b.x + b.w * f as f32;
    assert_eq!(
        v.event(&down(at(0.775), b.cy(), Button::Left, none())),
        None
    );
    let a = v.event(&mv(at(0.6), b.cy(), none()));
    let pend = v.take_pending();
    let got: Vec<Act> = a.into_iter().chain(pend).collect();
    assert_eq!(got.len(), 2, "{got:?}");
    for (g, (i, s)) in got.iter().zip([(0usize, 0.19), (1, 0.11)]) {
        match g {
            Act::Value(Ctl::LinkDepth(k, j), x) => {
                assert_eq!((k.as_str(), *j), (key.as_str(), i));
                assert!((x - (s + 1.0) / 2.0).abs() < 0.006, "{g:?}");
            }
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(
        v.event(&up(at(0.6), b.cy(), Button::Left, none())),
        Some(Act::End(rg.clone()))
    );
    // Un clic sur une poignee sans la tirer ne change rien.
    assert_eq!(
        v.event(&down(at(0.225), b.cy(), Button::Left, none())),
        None
    );
    assert_eq!(v.event(&up(at(0.225), b.cy(), Button::Left, none())), None);
    assert!(v.take_pending().is_empty());
}

/// Une pastille portee sur un bouton module : une puce par modulation ;
/// lachee sur une puce, la source module CE montant (le plan y pose une
/// voie de profondeur du Mod Mix) ; sur le bouton, une modulation de plus.
#[test]
fn a_carried_dot_shows_one_chip_per_modulation() {
    let (w, src) = mock();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = Data {
        source: Some(&src),
        guids: guids(),
        ..data(&w, &p)
    };
    let th = Theme::dark(1.0);
    let mut v = source_view();
    v.show_panel("mods");
    v.show_panel("source");
    v.layout(&d, &th, W, H);
    let key = cut_key();
    let k = Ctl::Js(SRC, CUT);
    let r = rect(&v, &k);
    let dot = rect(&v, &Ctl::TileDot(302));
    // Tirer le point de Shape 2 sur le Cutoff : ses deux modulations.
    v.event(&down(dot.cx(), dot.cy(), Button::Left, none()));
    v.event(&mv(dot.cx() + 20.0, dot.cy() + 20.0, none()));
    v.event(&mv(r.cx(), r.cy(), none()));
    assert!(v.carrying());
    v.layout(&d, &th, W, H);
    assert_eq!(
        chips(&v),
        [
            (Ctl::DmodDrop(key.clone(), 0), "Shape 1 · 35 %".to_string()),
            (Ctl::DmodDrop(key.clone(), 1), "ENV 1 · 20 %".to_string()),
        ]
    );
    assert_eq!(v.carry_hint, "+ Cutoff");
    // Sur la premiere puce : elle s'allume, l'anneau de Shape 1 s'epaissit,
    // la pastille dit ce qu'elle fera.
    let c0 = rect(&v, &Ctl::DmodDrop(key.clone(), 0));
    // Le chemin du bouton a la puce garde les puces.
    v.event(&mv(r.cx(), (r.bottom() + c0.y) / 2.0, none()));
    v.layout(&d, &th, W, H);
    assert_eq!(chips(&v).len(), 2, "le pont garde les puces");
    v.event(&mv(c0.cx(), c0.cy(), none()));
    v.layout(&d, &th, W, H);
    assert_eq!(v.hover, Ctl::DmodDrop(key.clone(), 0));
    assert_eq!(v.tray_hot(&k), Some(0));
    assert_eq!(v.carry_hint, "Shape 1 amount");
    let a = v.event(&up(c0.cx(), c0.cy(), Button::Left, none()));
    assert_eq!(a, Some(Act::Drop(302, Ctl::DmodDrop(key.clone(), 0))));
    assert!(!v.carrying());
    v.layout(&d, &th, W, H);
    assert!(chips(&v).is_empty());
    // Ce que le module en fait : le chemin des liens sur liens, une voie
    // du Mod Mix qui lit Shape 2 et vise l'entree de Shape 1.
    // (Une Source sans table : avec elle, le lien va a l'interieur.)
    let ch = Chain {
        fx: vec![
            ChainFx {
                guid: "{M}".into(),
                name: "JS: FX Constellation - Mod Mix".into(),
                kind: Some(fx_kind("JS: FX Constellation - Mod Mix")),
                nparams: mix::COUNT,
            },
            ChainFx {
                guid: "{H}".into(),
                name: "JS: FX Constellation - Shapes".into(),
                kind: Some(fx_kind("JS: FX Constellation - Shapes")),
                nparams: shapes::COUNT,
            },
            ChainFx {
                guid: "{SRC}".into(),
                name: "CLAPi: CP Source (CP Studio)".into(),
                kind: Some(fx_kind("CLAPi: CP Source (CP Studio)")),
                nparams: cp_source::modu::MAILBOX,
            },
        ],
    };
    let mut t = w.t.clone();
    let p0 = plan(&t, &ch, &Ctx::default());
    add_dmod(&mut t, &p0, &key, 0, 302).unwrap();
    let p1 = plan(&t, &ch, &Ctx::default());
    let b = p1.bus_of[&key];
    let lane = p1
        .links
        .iter()
        .find(|l| l.fx == 0 && l.param == mix::dm_in(1))
        .expect("une voie de profondeur");
    assert_eq!(
        lane.src,
        cp_fxc::links::LSrc::Fx {
            fx: 1,
            param: shapes::out(2)
        }
    );
    let tgt = p1
        .raws
        .iter()
        .rev()
        .find(|r| r.fx == 0 && r.param == mix::dm_tgt(1))
        .unwrap();
    assert_eq!(tgt.value, ((b - 1) * mix::INPUTS + 1) as f64);
    // Lachee sur le bouton : une modulation de plus, comme toujours.
    v.layout(&d, &th, W, H);
    v.event(&down(dot.cx(), dot.cy(), Button::Left, none()));
    v.event(&mv(dot.cx() + 20.0, dot.cy() + 20.0, none()));
    v.event(&mv(r.cx(), r.cy(), none()));
    v.layout(&d, &th, W, H);
    assert_eq!(
        v.event(&up(r.cx(), r.cy(), Button::Left, none())),
        Some(Act::Drop(302, k.clone()))
    );
    // Ailleurs : plus de puces.
    v.layout(&d, &th, W, H);
    v.event(&down(dot.cx(), dot.cy(), Button::Left, none()));
    v.event(&mv(dot.cx() + 20.0, dot.cy() + 20.0, none()));
    v.event(&mv(r.cx(), r.cy(), none()));
    v.layout(&d, &th, W, H);
    assert_eq!(chips(&v).len(), 2);
    v.event(&mv(5.0, H - 5.0, none()));
    v.layout(&d, &th, W, H);
    assert!(chips(&v).is_empty());
    // Un bouton sans modulation : pas de puce, le lacher de toujours.
    let dr = rect(&v, &Ctl::Js(SRC, sp::DRIVE));
    v.event(&mv(dr.cx(), dr.cy(), none()));
    v.layout(&d, &th, W, H);
    assert!(chips(&v).is_empty());
    assert_eq!(
        v.event(&up(dr.cx(), dr.cy(), Button::Left, none())),
        Some(Act::Drop(302, Ctl::Js(SRC, sp::DRIVE)))
    );
}

/// Un montant module : l'anneau garde l'arc de son plus petit montant, un
/// fantome du plus grand, et respire avec la source qui le module.
#[test]
fn the_ring_breathes_between_its_two_amounts() {
    let (mut w, src) = mock();
    w.t.param_mut(&cut_key()).srcs[0]
        .dmods
        .push(cp_fxc::model::Src::new(302, 0.5));
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = Data {
        source: Some(&src),
        guids: guids(),
        ..data(&w, &p)
    };
    let th = Theme::dark(1.0);
    let mut v = source_view();
    v.layout(&d, &th, W, H);
    let rings = |v: &View| match &v
        .items()
        .iter()
        .find(|i| i.ctl == Ctl::Js(SRC, CUT))
        .unwrap()
        .look
    {
        Look::Knob { rings, .. } => rings.clone(),
        _ => Vec::new(),
    };
    let rs = rings(&v);
    assert_eq!(rs.len(), 2);
    // Shape 1 (BI, 0.35) dont Shape 2 (BI, 0.5) module le montant : de 0.1
    // a 0.6 ; a l'instant (Shape 2 a 0.7) 0.45.
    let near = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9;
    assert!(near((rs[0].lo, rs[0].hi), (0.35, 0.45)), "{:?}", rs[0]);
    let sw = rs[0].swell.expect("il respire");
    assert!(near(sw.max, (0.1, 0.7)), "{sw:?}");
    assert!(near(sw.now, (0.175, 0.625)), "{sw:?}");
    // ENV 1 n'est pas module.
    assert!(rs[1].swell.is_none());
    // La source bouge : seul l'instant change.
    let mut w2 = w.clone();
    w2.src.insert(302, 0.2);
    let d2 = Data {
        source: Some(&src),
        guids: guids(),
        ..data(&w2, &p)
    };
    v.layout(&d2, &th, W, H);
    let sw2 = rings(&v)[0].swell.unwrap();
    assert!(near(sw2.max, sw.max));
    assert!(near(sw2.now, (0.3, 0.5)), "{sw2:?}");
    // Le lien sur le lien contourne : plus de respiration.
    let mut w3 = w.clone();
    w3.t.param_mut(&cut_key()).srcs[0].dmods[0].off = true;
    let d3 = Data {
        source: Some(&src),
        guids: guids(),
        ..data(&w3, &p)
    };
    v.layout(&d3, &th, W, H);
    assert!(rings(&v)[0].swell.is_none());
}

/// Ouvert, le popover se repeint par morceaux : ce qui change dessous ou
/// dedans (la valeur jouee, l'anneau qui respire) donne exactement l'image
/// entiere ; s'ouvrir et se fermer repeignent tout.
#[test]
fn the_open_popover_repaints_exactly() {
    let (mut w, src) = mock();
    w.t.param_mut(&cut_key()).srcs[0]
        .dmods
        .push(cp_fxc::model::Src::new(302, 0.5));
    let p = plan(&w.t, &chain(), &Ctx::default());
    let mut b = Bench::new(1100, 1300);
    b.th = his_theme();
    let mut v = View::new();
    v.src_open = 0xff;
    v.show_panel("source");
    {
        let d = Data {
            source: Some(&src),
            guids: guids(),
            ..data(&w, &p)
        };
        paint_frame(&mut b, &mut v, &d);
        let r = rect(&v, &Ctl::Js(SRC, CUT));
        click_at(&mut v, r.cx(), r.cy());
        let (fw, fh) = (b.s.w as f32, b.s.h as f32);
        v.layout(&d, &b.th, fw, fh);
        assert_eq!(v.damage(), None, "s'ouvrir : tout");
        b.s.px = full_px(&mut b, &v);
    }
    for (k, val) in [0.1, 0.55, 0.95].into_iter().enumerate() {
        let mut wk = w.clone();
        wk.src.insert(302, val);
        wk.src.insert(301, 1.0 - val);
        let d = Data {
            source: Some(&src),
            guids: guids(),
            ..data(&wk, &p)
        };
        paint_frame(&mut b, &mut v, &d);
        assert!(v.damage().is_some(), "{k} : par morceaux");
        let full = full_px(&mut b, &v);
        let bad =
            b.s.px
                .iter()
                .zip(&full)
                .filter(|(a, c)| {
                    (0..4).any(|s| ((**a >> (s * 8)) & 255).abs_diff((**c >> (s * 8)) & 255) > 2)
                })
                .count();
        if bad > 0 {
            let p = std::env::temp_dir().join("cp_fxc_modpop_partial.png");
            std::fs::write(&p, png::encode(&b.s)).unwrap();
        }
        assert_eq!(bad, 0, "image {k} : {bad} pixels differents");
    }
    // Se fermer : tout.
    let d = Data {
        source: Some(&src),
        guids: guids(),
        ..data(&w, &p)
    };
    v.close_mod_pop();
    let (fw, fh) = (b.s.w as f32, b.s.h as f32);
    v.layout(&d, &b.th, fw, fh);
    assert_eq!(v.damage(), None);
}

/// Le popover dans chaque panneau : une rangee d'effet, un reglage du
/// sequenceur, une macro.
#[test]
fn it_opens_in_every_panel() {
    let (mut w, src) = mock();
    let mut led = |k: String| {
        let mut ps = PState {
            sel: true,
            base: 0.5,
            range: 0.3,
            x: false,
            y: false,
            ..PState::default()
        };
        ps.add_source(301).unwrap();
        w.t.params.insert(k, ps);
    };
    led(pkey("{SEQ}", 4));
    led(pkey("{BR}", cp_fxc::slots::bridge::MACRO_IN));
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = Data {
        source: Some(&src),
        guids: guids(),
        ..data(&w, &p)
    };
    let th = Theme::dark(1.0);
    let mut v = fx_view();
    for (panel, c, key) in [
        ("fx", Ctl::Knob(pkey("{A}", 3)), pkey("{A}", 3)),
        ("seq", Ctl::Js(panels::SEQ, 4), pkey("{SEQ}", 4)),
        (
            "macros",
            Ctl::Macro(1),
            pkey("{BR}", cp_fxc::slots::bridge::MACRO_IN),
        ),
        ("source", Ctl::Js(SRC, CUT), cut_key()),
    ] {
        v.src_open = 0xff;
        v.show_panel(panel);
        v.layout(&d, &th, W, H);
        let r = rect(&v, &c);
        click_at(&mut v, r.cx(), r.cy());
        v.layout(&d, &th, W, H);
        let mp = v.mod_pop().unwrap_or_else(|| panic!("{panel}"));
        assert_eq!(mp.key, key, "{panel}");
        assert!(card(&v).is_some(), "{panel}");
        v.close_mod_pop();
    }
}

#[test]
fn the_modpop_boards() {
    let (mut w, src) = mock();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let mut b = Bench::new(1100, 1300);
    b.th = his_theme();
    let mut v = View::new();
    v.src_open = 0xff;
    v.show_panel("source");
    let key = cut_key();
    // A : la fenetre du Cutoff, ouverte.
    {
        let d = Data {
            source: Some(&src),
            guids: guids(),
            ..data(&w, &p)
        };
        b.shot(&mut v, &d, "modpop_a");
        let r = rect(&v, &Ctl::Js(SRC, CUT));
        click_at(&mut v, r.cx(), r.cy());
        b.shot(&mut v, &d, "modpop_a");
        // B : le point de Shape 2 porte sur le Cutoff, sur la puce de
        // Shape 1.
        v.close_mod_pop();
        v.show_panel("mods");
        v.show_panel("source");
        b.shot(&mut v, &d, "modpop_b");
        let dot = rect(&v, &Ctl::TileDot(302));
        let r = rect(&v, &Ctl::Js(SRC, CUT));
        v.event(&down(dot.cx(), dot.cy(), Button::Left, none()));
        v.event(&mv(dot.cx() - 20.0, dot.cy() + 10.0, none()));
        v.event(&mv(r.cx(), r.cy(), none()));
        b.shot(&mut v, &d, "modpop_b");
        let c0 = rect(&v, &Ctl::DmodDrop(key.clone(), 0));
        v.event(&mv(c0.cx() + 10.0, c0.cy(), none()));
        b.shot(&mut v, &d, "modpop_b");
        v.event(&up(c0.cx() + 10.0, c0.cy(), Button::Left, none()));
    }
    // C : Shape 2 module le montant de Shape 1 ; la fenetre montre sa
    // rangee, l'anneau respire.
    let p0 = plan(&w.t, &chain(), &Ctx::default());
    add_dmod(&mut w.t, &p0, &key, 0, 302).unwrap();
    w.t.param_mut(&key).srcs[0].dmods[0].depth = 0.5;
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = Data {
        source: Some(&src),
        guids: guids(),
        ..data(&w, &p)
    };
    // Shape 2 choisie : son panneau dit le montant qu'elle module.
    v.sel_slot = 302;
    b.shot(&mut v, &d, "modpop_c");
    let r = rect(&v, &Ctl::Js(SRC, CUT));
    click_at(&mut v, r.cx(), r.cy());
    b.shot(&mut v, &d, "modpop_c");
    // En grand (echelle 2) : le bouton, son anneau qui respire, la fenetre.
    let mut big = Bench::new(2200, 2600);
    big.th = his_theme();
    big.th.scale = 2.0;
    let mut v2 = View::new();
    v2.src_open = 0xff;
    v2.show_panel("source");
    big.shot(&mut v2, &d, "modpop_zoom");
    let r = rect(&v2, &Ctl::Js(SRC, CUT));
    click_at(&mut v2, r.cx(), r.cy());
    big.shot(&mut v2, &d, "modpop_zoom");
    let c = card(&v2).unwrap();
    let x0 = (c.x.min(r.x) - 20.0).max(0.0) as i32;
    let y0 = (c.y.min(r.y) - 20.0).max(0.0) as i32;
    let x1 = ((c.right().max(r.right()) + 20.0) as i32).min(big.s.w);
    let y1 = ((c.bottom().max(r.bottom()) + 20.0) as i32).min(big.s.h);
    let mut crop = Surface::new(x1 - x0, y1 - y0);
    for y in y0..y1 {
        for x in x0..x1 {
            crop.px[((y - y0) * (x1 - x0) + (x - x0)) as usize] = big.s.get(x, y);
        }
    }
    let path = std::env::temp_dir().join("cp_fxc_modpop_zoom.png");
    std::fs::write(&path, png::encode(&crop)).unwrap();
    // L'anneau seul, quatre fois plus grand.
    let (kx, ky, kw, kh) = (
        r.x as i32 - 10,
        r.y as i32 - 10,
        r.w as i32 + 20,
        r.h as i32 + 20,
    );
    let mut ring = Surface::new(kw * 4, kh * 4);
    for y in 0..kh * 4 {
        for x in 0..kw * 4 {
            ring.px[(y * kw * 4 + x) as usize] = big.s.get(kx + x / 4, ky + y / 4);
        }
    }
    let path = std::env::temp_dir().join("cp_fxc_modpop_ring.png");
    std::fs::write(&path, png::encode(&ring)).unwrap();
    // Et une rangee d'effet, le petit bouton.
    v.close_mod_pop();
    v.show_panel("fx");
    b.shot(&mut v, &d, "modpop_fx");
    let k = Ctl::Knob(pkey("{A}", 3));
    let r = rect(&v, &k);
    click_at(&mut v, r.cx(), r.cy());
    b.shot(&mut v, &d, "modpop_fx");
}

/// Le modulateur qui module un montant le dit dans son panneau (la
/// maquette : « Shape 1 · Cutoff » sous un coude), son montant reglable.
#[test]
fn the_modulator_lists_the_amounts_it_modulates() {
    let (mut w, src) = mock();
    w.t.param_mut(&cut_key()).srcs[0]
        .dmods
        .push(cp_fxc::model::Src::new(302, 0.5));
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = Data {
        source: Some(&src),
        guids: guids(),
        ..data(&w, &p)
    };
    let th = Theme::dark(1.0);
    let mut v = fx_view();
    v.show_panel("mods");
    v.sel_slot = 302;
    v.layout(&d, &th, W, H);
    let f = v
        .items()
        .iter()
        .find(|i| i.ctl == Ctl::DmodDepth(cut_key(), 0, 0))
        .expect("son montant");
    assert!(matches!(f.look, Look::Fader { v, .. } if (v - 0.75).abs() < 1e-9));
    let named = v.items().iter().any(|i| {
        matches!(&i.look, Look::Text { s, .. } if s.starts_with("Shape 1 · "))
            && (i.r.cy() - f.r.cy()).abs() < 1.0
    });
    assert!(named, "nomme sur sa rangee");
    assert!(
        v.items()
            .iter()
            .any(|i| i.look == Look::Elbow { arrow: false } && (i.r.cy() - f.r.cy()).abs() < 1.0)
    );
    // Sa tuile les compte : son lien sur Param 3, et ce montant.
    let n = v.items().iter().find_map(|i| match &i.look {
        Look::Tile { count, .. } if i.ctl == Ctl::Tile(302) => Some(*count),
        _ => None,
    });
    assert_eq!(n, Some(2));
}

/// Le montant d'un lien pose deux fois (dans le popover et dans le panneau
/// de sa source) : chacun repond la ou on le presse, avec son geste.
#[test]
fn a_link_shown_twice_answers_where_it_is_pressed() {
    let (w, src) = mock();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = Data {
        source: Some(&src),
        guids: guids(),
        ..data(&w, &p)
    };
    let th = Theme::dark(1.0);
    let (fw, fh) = (1100.0, 1300.0);
    let mut v = View::new();
    v.src_open = 0xff;
    v.show_panel("mods");
    v.show_panel("source");
    v.sel_slot = 301;
    v.layout(&d, &th, fw, fh);
    let r = rect(&v, &Ctl::Js(SRC, CUT));
    click_at(&mut v, r.cx(), r.cy());
    v.layout(&d, &th, fw, fh);
    let c = Ctl::LinkDepth(cut_key(), 0);
    let twice: Vec<(R, bool)> = v
        .items()
        .iter()
        .filter(|i| i.ctl == c)
        .map(|i| (i.r, matches!(i.look, Look::Fader { .. })))
        .collect();
    assert_eq!(twice.len(), 2, "{twice:?}");
    let (f, _) = *twice.iter().find(|t| t.1).expect("le curseur du panneau");
    // Le curseur du panneau : son geste relatif (rien au clic), a sa
    // largeur ; le popover se ferme (un clic ailleurs).
    assert_eq!(v.event(&down(f.cx(), f.cy(), Button::Left, none())), None);
    assert!(v.mod_pop().is_none());
    let a = v.event(&mv(f.cx() + f.w * 0.1, f.cy(), none()));
    assert!(
        matches!(a, Some(Act::Value(ref k, x)) if *k == c && (x - 0.775).abs() < 1e-6),
        "{a:?}"
    );
    assert_eq!(
        v.event(&up(f.cx() + f.w * 0.1, f.cy(), Button::Left, none())),
        Some(Act::End(c.clone()))
    );
}
