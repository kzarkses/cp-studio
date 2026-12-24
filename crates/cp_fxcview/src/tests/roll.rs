//! ROLL partout dans la vue (la maquette RollAll) : le meme menu sur chaque
//! sorte de bouton, ses gestes, les marques des boutons, la zone ROLL du
//! Pad, le popover des reglages ; planches `%TEMP%\cp_fxc_roll_*.png`.

use super::*;
use crate::rollui::{self, Left, MENU_ROWS, RLook, Right, pop, row};
use cp_fxc::rollall::{self, Area, History, Mode, Op, Snap, Sub, key};
use cp_fxc::rollkind::{KINDS, RollKind};

/// Une piste ou chaque sorte de bouton est la : CP Source, le sequenceur,
/// les formes, les macros, le pad.
fn full() -> (World, Js, Guids) {
    use cp_source::PARAMS;
    let w = world();
    let src = Js {
        raw: PARAMS.iter().map(|(_, v)| *v).collect(),
        norm: PARAMS.iter().map(|(_, v)| *v).collect(),
        enabled: true,
    };
    let guids = Guids {
        source: Some("{SRC}".into()),
        seq: Some("{SEQ}".into()),
        notes: Some("{NT}".into()),
        shapes: Some("{H}".into()),
        bridge: Some("{BR}".into()),
        ..Guids::default()
    };
    (w, src, guids)
}

/// Les panneaux ou vivent les boutons de chaque sorte (panneau, forme
/// choisie).
const PANELS: [(&str, i32); 6] = [
    ("fx", 0),
    ("source", 0),
    ("seq", 0),
    ("macros", 0),
    ("constellation", 0),
    ("mods", 301),
];

/// Les rangees du menu ouvert, dans l'ordre (leur nom).
fn menu_rows(v: &View) -> Vec<String> {
    let start = v
        .items()
        .iter()
        .position(|i| i.ctl == Ctl::RollCard(true))
        .expect("le menu est pose");
    v.items()[start..]
        .iter()
        .filter_map(|i| match &i.look {
            Look::Roll(l) => match &**l {
                RLook::Row { label, .. } => Some(label.clone()),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

/// La rangee `id` du menu ouvert : son centre et si elle repond.
fn menu_row(v: &View, id: u8) -> (f32, f32, bool) {
    let it = v
        .items()
        .iter()
        .rev()
        .find(|i| i.ctl == Ctl::RollMenu(id))
        .unwrap_or_else(|| panic!("rangee {id}"));
    let on = match &it.look {
        Look::Roll(l) => match &**l {
            RLook::Row { enabled, .. } => *enabled,
            _ => true,
        },
        _ => true,
    };
    (it.r.cx(), it.r.cy(), on)
}

fn click(v: &mut View, x: f32, y: f32) -> Option<Act> {
    let a = v.event(&down(x, y, Button::Left, none()));
    let b = v.event(&up(x, y, Button::Left, none()));
    a.or(b)
}

fn right_click(v: &mut View, x: f32, y: f32) -> Option<Act> {
    let a = v.event(&down(x, y, Button::Right, none()));
    let b = v.event(&up(x, y, Button::Right, none()));
    a.or(b)
}

#[test]
fn every_knob_kind_has_the_same_roll_menu() {
    let (w, src, guids) = full();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let th = Theme::dark(1.0);
    let mut bench = Bench::new(1500, 820);
    let mut v = fx_view();
    v.src_open = 0xff;
    let mut seen = std::collections::BTreeMap::new();
    for (panel, sel) in PANELS {
        let d = Data {
            source: Some(&src),
            guids: guids.clone(),
            ..data(&w, &p)
        };
        v.show_panel(panel);
        v.sel_slot = sel;
        v.layout(&d, &th, 1500.0, 820.0);
        for (c, x, y) in touchable_knobs(&v) {
            let Some(k) = rollui::roll_key(&c, v.sel_slot) else {
                continue;
            };
            assert_eq!(right_click(&mut v, x, y), Some(Act::Changed), "{c:?}");
            assert_eq!(v.roll_menu_key(), Some(k.as_str()), "{c:?}");
            v.layout(&d, &th, 1500.0, 820.0);
            let rows = menu_rows(&v);
            assert_eq!(rows, MENU_ROWS.to_vec(), "{panel} {c:?}");
            // Le pad peut mener un parametre, une macro, un reglage de forme
            // ; pas un reglage du pad lui-meme.
            if matches!(
                c,
                Ctl::Knob(_) | Ctl::Macro(_) | Ctl::ShapeKnob(_) | Ctl::PadField(_)
            ) {
                let (_, _, pad_on) = menu_row(&v, row::PAD_X);
                assert_eq!(pad_on, !matches!(c, Ctl::PadField(_)), "{c:?}");
            }
            let kind = knob_kind(&c);
            if !seen.contains_key(kind) {
                seen.insert(kind, c.clone());
                bench.shot(&mut v, &d, &format!("roll_menu_{kind}"));
            }
            // Echap le ferme.
            assert_eq!(v.key(cp_ui::vk::ESCAPE, none()), Some(Act::Changed));
            assert_eq!(v.roll_menu_key(), None);
            v.layout(&d, &th, 1500.0, 820.0);
        }
    }
    for k in ["effect", "source", "sequencer", "macro", "shape", "pad"] {
        assert!(seen.contains_key(k), "{k} : {seen:?}");
    }
}

#[test]
fn the_menu_gestures_become_acts() {
    let (w, src, guids) = full();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let th = Theme::dark(1.0);
    let d = Data {
        source: Some(&src),
        guids: guids.clone(),
        ..data(&w, &p)
    };
    let mut v = fx_view();
    v.layout(&d, &th, 1500.0, 820.0);
    // Un parametre suivi d'un effet : tire sans rien dire.
    let c = Ctl::Knob(pkey("{A}", 1));
    let r = rect(&v, &c);
    let open = |v: &mut View| {
        right_click(v, r.cx(), r.cy());
        v.layout(&d, &th, 1500.0, 820.0);
    };
    open(&mut v);
    let (x, y, _) = menu_row(&v, row::ROLL);
    assert_eq!(
        click(&mut v, x, y),
        Some(Act::Roll(Op::Include {
            key: pkey("{A}", 1),
            default_in: true,
        }))
    );
    let (x, y, _) = menu_row(&v, row::LOCK);
    assert_eq!(
        click(&mut v, x, y),
        Some(Act::Roll(Op::Lock(pkey("{A}", 1))))
    );
    // Modulate : le menu des sources de ce parametre.
    let (x, y, on) = menu_row(&v, row::MODULATE);
    assert!(on);
    assert!(matches!(
        click(&mut v, x, y),
        Some(Act::Menu(Ctl::Src(k), ..)) if k == pkey("{A}", 1)
    ));
    assert_eq!(v.roll_menu_key(), None, "le menu se ferme");
    open(&mut v);
    let (x, y, _) = menu_row(&v, row::PAD_X);
    assert_eq!(click(&mut v, x, y), Some(Act::Drop(-1, c.clone())));
    open(&mut v);
    let (x, y, _) = menu_row(&v, row::PAD_Y);
    assert_eq!(click(&mut v, x, y), Some(Act::Drop(-2, c.clone())));
    open(&mut v);
    let (x, y, _) = menu_row(&v, row::RESET);
    assert_eq!(click(&mut v, x, y), Some(Act::Reset(c.clone())));
    // La portee : la rangee l'ouvre, ses deux bornes se tirent.
    open(&mut v);
    let (x, y, _) = menu_row(&v, row::RANGE);
    assert_eq!(click(&mut v, x, y), Some(Act::Changed));
    v.layout(&d, &th, 1500.0, 820.0);
    let er = rect(&v, &Ctl::RollMenu(row::RANGE_EDIT));
    let a = v.event(&down(er.x + er.w * 0.3, er.cy(), Button::Left, none()));
    assert!(
        matches!(&a, Some(Act::Roll(Op::Range { key, lo, hi })) if *key == pkey("{A}", 1) && (*lo - 0.3).abs() < 0.01 && *hi == 1.0),
        "{a:?}"
    );
    let a = v.event(&mv(er.x + er.w * 0.5, er.cy(), none()));
    assert!(
        matches!(&a, Some(Act::Roll(Op::Range { lo, hi, .. })) if (*lo - 0.5).abs() < 0.01 && *hi == 1.0),
        "{a:?}"
    );
    v.event(&up(er.x + er.w * 0.5, er.cy(), Button::Left, none()));
    // Le montant.
    let ar = rect(&v, &Ctl::RollMenu(row::AMOUNT));
    let a = v.event(&down(ar.x + ar.w * 0.6, ar.cy(), Button::Left, none()));
    assert!(
        matches!(&a, Some(Act::Roll(Op::Amount { v, .. })) if (*v - 0.6).abs() < 0.02),
        "{a:?}"
    );
    v.event(&up(ar.x + ar.w * 0.6, ar.cy(), Button::Left, none()));
    // Un appui hors du menu le ferme, sans rien toucher dessous.
    assert_eq!(
        v.event(&down(5.0, 400.0, Button::Left, none())),
        Some(Act::Changed)
    );
    v.event(&up(5.0, 400.0, Button::Left, none()));
    assert_eq!(v.roll_menu_key(), None);
    // Un bouton du pad : ni Modulate ni le pad (ils ne repondent pas).
    v.show_panel("constellation");
    v.layout(&d, &th, 1500.0, 820.0);
    let pr = rect(&v, &Ctl::PadField(PadF::Smooth));
    right_click(&mut v, pr.cx(), pr.cy());
    v.layout(&d, &th, 1500.0, 820.0);
    for id in [row::MODULATE, row::PAD_X, row::PAD_Y] {
        let (x, y, on) = menu_row(&v, id);
        assert!(!on);
        assert_eq!(click(&mut v, x, y), None, "{id}");
    }
}

#[test]
fn knobs_show_their_dice_their_lock_and_their_range() {
    let (mut w, src, guids) = full();
    // La Source dans la portee ; la coupure verrouillee, la resonance a une
    // portee etroite ; une macro sortie de ROLL.
    w.roll.set_area(Area::Src, true);
    use cp_source::p as sp;
    w.t.knob_mut(&key::src(sp::CUTOFF)).lock = true;
    w.t.knob_mut(&key::src(sp::RESO)).lo = 0.38;
    w.t.knob_mut(&key::src(sp::RESO)).hi = 0.8;
    w.t.knob_mut(&key::mac(3)).include = Some(false);
    let p = plan(&w.t, &chain(), &Ctx::default());
    let th = Theme::dark(1.0);
    let d = Data {
        source: Some(&src),
        guids,
        ..data(&w, &p)
    };
    let mut v = fx_view();
    v.src_open = 0xff;
    // Le petit carre d'un bouton : (pris, verrouille).
    let pick = |v: &View, c: &Ctl| -> Option<(bool, bool)> {
        let k = Ctl::RollPick(Box::new(c.clone()));
        let i = v.items().iter().find(|i| i.ctl == k)?;
        match &i.look {
            Look::Roll(l) => match **l {
                RLook::Pick { on, lock, .. } => Some((on, lock)),
                _ => None,
            },
            _ => None,
        }
    };
    let range_of = |v: &View, c: &Ctl| -> Option<(f64, f64)> {
        let i = v.items().iter().position(|i| &i.ctl == c)?;
        match &v.items().get(i + 1)?.look {
            Look::Roll(l) => match **l {
                RLook::Mark { range, .. } => Some(range),
                _ => None,
            },
            _ => None,
        }
    };
    v.show_panel("source");
    v.layout(&d, &th, 1500.0, 820.0);
    let filter = |p: usize| Ctl::Js(SRC, p);
    assert_eq!(pick(&v, &filter(sp::CUTOFF)), Some((false, true)));
    assert_eq!(pick(&v, &filter(sp::RESO)), Some((true, false)));
    assert_eq!(range_of(&v, &filter(sp::RESO)), Some((0.38, 0.8)));
    assert_eq!(range_of(&v, &filter(sp::CUTOFF)), None);
    Bench::new(1500, 820).shot(&mut v, &d, "roll_marks_source");
    // Les macros : hors de la portee, un carre vide, comme sortie de ROLL.
    v.show_panel("macros");
    v.layout(&d, &th, 1500.0, 820.0);
    assert_eq!(pick(&v, &Ctl::Macro(1)), Some((false, false)));
    assert_eq!(pick(&v, &Ctl::Macro(3)), Some((false, false)));
    // Un effet : le parametre suivi est pris, le libre a son carre vide.
    v.show_panel("fx");
    v.layout(&d, &th, 1500.0, 820.0);
    assert_eq!(pick(&v, &Ctl::Knob(pkey("{A}", 1))), Some((true, false)));
    assert_eq!(pick(&v, &Ctl::Knob(pkey("{A}", 2))), Some((false, false)));
    // Le geste d'un bouton n'est pas gene par sa marque.
    let r = rect(&v, &Ctl::Knob(pkey("{A}", 1)));
    assert_eq!(v.hit(r.cx(), r.cy()), Ctl::Knob(pkey("{A}", 1)));
}

#[test]
fn the_little_square_of_a_knob_takes_it_or_leaves_it() {
    let (mut w, src, guids) = full();
    let th = Theme::dark(1.0);
    let mut v = fx_view();
    v.show_panel("macros");
    // Une macro, sa zone hors de la portee : le carre la prend quand meme,
    // puis la rend a son defaut ; un cadenas saute au clic.
    let c = Ctl::Macro(1);
    let k = key::mac(1);
    for (lock, want) in [(false, true), (false, false), (true, true)] {
        w.t.knob_mut(&k).lock = lock;
        let p = plan(&w.t, &chain(), &Ctx::default());
        let d = Data {
            source: Some(&src),
            guids: guids.clone(),
            ..data(&w, &p)
        };
        v.layout(&d, &th, 1500.0, 820.0);
        let r = rect(&v, &Ctl::RollPick(Box::new(c.clone())));
        assert_eq!(v.hit(r.cx(), r.cy()), Ctl::RollPick(Box::new(c.clone())));
        let Some(Act::Roll(op)) = click(&mut v, r.cx(), r.cy()) else {
            panic!("le carre bascule");
        };
        let mut s = w.roll.clone();
        rollall::apply(&op, &mut w.t, &mut s);
        let kn = w.t.knob(&k);
        assert!(!kn.lock);
        assert_eq!(kn.taken(false, true), want, "{op:?}");
    }
    // Le clic droit du carre : le menu de son bouton.
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = Data {
        source: Some(&src),
        guids,
        ..data(&w, &p)
    };
    v.layout(&d, &th, 1500.0, 820.0);
    let r = rect(&v, &Ctl::RollPick(Box::new(c)));
    right_click(&mut v, r.cx(), r.cy());
    assert_eq!(v.roll_menu_key(), Some(k.as_str()));
}

/// Une histoire de cinq tirages (des valeurs qui bougent).
fn history() -> History {
    let mut h = History::default();
    let snap = |k: f64| Snap {
        vals: (0..10)
            .map(|i| (key::mac(i as u8), ((i as f64 * 0.13 + k * 0.29) % 1.0)))
            .collect(),
        ..Snap::default()
    };
    for k in 0..6 {
        h.push(Some(snap(0.0)), snap(k as f64 + 1.0));
        h.sign(KINDS[k % 3], None);
    }
    h.pick(3);
    h
}

#[test]
fn the_pad_roll_area_and_the_settings_popover() {
    let (mut w, src, guids) = full();
    w.roll.set_area(Area::Src, true);
    w.roll.set_area(Area::Seq, true);
    w.roll.set_area(Area::Chain, false);
    w.roll.count = 4;
    let h = history();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let th = Theme::dark(1.0);
    let d = Data {
        source: Some(&src),
        guids,
        hist: Some(&h),
        ..data(&w, &p)
    };
    let (vw, vh) = (1500.0, 1000.0);
    let mut bench = Bench::new(vw as i32, vh as i32);
    let mut v = fx_view();
    v.show_panel("constellation");
    v.layout(&d, &th, vw, vh);
    // Le resume : les zones allumees, « par tirage / dans la portee ».
    let (text, pill) = rollui::summary(&d);
    assert_eq!(text, "Effects · Source · Seq");
    assert!(pill.starts_with("4 / "), "{pill}");
    let sr = rect(&v, &Ctl::RollScope);
    assert_eq!(v.hit(sr.cx(), sr.cy()), Ctl::RollScope);
    // L'histoire : cinq tirages, celui ou l'on est allume.
    for i in 0..5u8 {
        let r = rect(&v, &Ctl::RollHist(i));
        assert_eq!(v.hit(r.cx(), r.cy()), Ctl::RollHist(i));
    }
    let r = rect(&v, &Ctl::RollHist(1));
    assert_eq!(click(&mut v, r.cx(), r.cy()), Some(Act::RollBack(1)));
    bench.shot(&mut v, &d, "roll_pad_area");
    // Le reglage ouvre le popover ; le resume le ferme.
    let g = rect(&v, &Ctl::RollGear);
    assert_eq!(click(&mut v, g.cx(), g.cy()), Some(Act::Changed));
    v.layout(&d, &th, vw, vh);
    bench.shot(&mut v, &d, "roll_settings");
    let pc = |v: &View, id: u16| rect(v, &Ctl::RollPop(id));
    // Chaque geste du popover rend son changement.
    let at = |v: &mut View, id: u16| {
        let r = pc(v, id);
        click(v, r.cx(), r.cy())
    };
    assert_eq!(
        at(&mut v, pop::AREA + Area::Shp.index() as u16),
        Some(Act::Roll(Op::Area(Area::Shp)))
    );
    let si = rollall::SUBS.iter().position(|s| *s == Sub::Amp).unwrap() as u16;
    assert_eq!(
        at(&mut v, pop::SUB + si),
        Some(Act::Roll(Op::Sub(Sub::Amp)))
    );
    assert_eq!(at(&mut v, pop::COUNT + 2), Some(Act::Roll(Op::Count(8))));
    assert_eq!(
        at(&mut v, pop::MODE + 1),
        Some(Act::Roll(Op::Mode(Mode::Fresh)))
    );
    for k in KINDS {
        let got = at(&mut v, pop::KIND + k.index() as u16);
        assert_eq!(got, Some(Act::Roll(Op::Kind(k))));
    }
    // Les effets neufs : Off, puis combien ; Reset, ce caractere d'origine.
    assert_eq!(at(&mut v, pop::FX + 3), Some(Act::Roll(Op::FxCount(6))));
    assert_eq!(
        at(&mut v, pop::RESET),
        Some(Act::Roll(Op::KindReset(RollKind::Design)))
    );
    assert_eq!(
        at(&mut v, pop::LOCK_TOUCHED),
        Some(Act::Roll(Op::LockTouched))
    );
    // L'intensite se tire.
    let ir = pc(&v, pop::INTENSITY);
    let a = v.event(&down(ir.x + ir.w * 0.25, ir.cy(), Button::Left, none()));
    assert!(
        matches!(&a, Some(Act::Roll(Op::Intensity(x))) if (*x - 0.25).abs() < 0.01),
        "{a:?}"
    );
    let a = v.event(&mv(ir.x + ir.w * 0.7, ir.cy(), none()));
    assert!(
        matches!(&a, Some(Act::Roll(Op::Intensity(x))) if (*x - 0.7).abs() < 0.01),
        "{a:?}"
    );
    v.event(&up(ir.x + ir.w * 0.7, ir.cy(), Button::Left, none()));
    // La carte garde la souris : rien dessous ne repond.
    let card = rect(&v, &Ctl::RollCard(false));
    assert!(matches!(
        v.hit(card.x + 4.0, card.bottom() - 4.0),
        Ctl::RollCard(false) | Ctl::RollPop(_)
    ));
    // Le resume le ferme ; Echap aussi.
    let sr = rect(&v, &Ctl::RollScope);
    if v.hit(sr.cx(), sr.cy()) == Ctl::RollScope {
        assert_eq!(click(&mut v, sr.cx(), sr.cy()), Some(Act::Changed));
        v.layout(&d, &th, vw, vh);
        assert!(v.items().iter().all(|i| i.ctl != Ctl::RollCard(false)));
        v.toggle_roll_settings();
    }
    assert_eq!(v.key(cp_ui::vk::ESCAPE, none()), Some(Act::Changed));
    v.layout(&d, &th, vw, vh);
    assert!(v.items().iter().all(|i| i.ctl != Ctl::RollCard(false)));
}

#[test]
fn the_menu_and_the_marks_as_on_the_mockup() {
    // La planche de la maquette : le menu ouvert sous Cutoff, sa portee
    // ouverte, d'autres boutons tires ou verrouilles.
    let (mut w, src, guids) = full();
    use cp_source::p as sp;
    w.roll.set_area(Area::Src, true);
    w.t.knob_mut(&key::src(sp::CUTOFF)).lo = 0.38;
    w.t.knob_mut(&key::src(sp::CUTOFF)).hi = 0.8;
    w.t.knob_mut(&key::src(sp::CUTOFF)).amount = 0.6;
    w.t.knob_mut(&key::src(sp::DRIVE)).lock = true;
    let p = plan(&w.t, &chain(), &Ctx::default());
    let th = Theme::dark(1.0);
    let d = Data {
        source: Some(&src),
        guids,
        ..data(&w, &p)
    };
    let mut v = fx_view();
    v.src_open = 0xff;
    v.show_panel("source");
    v.layout(&d, &th, 1500.0, 1300.0);
    let r = rect(&v, &Ctl::Js(SRC, sp::CUTOFF));
    right_click(&mut v, r.cx(), r.cy());
    v.layout(&d, &th, 1500.0, 1300.0);
    let (x, y, _) = menu_row(&v, row::RANGE);
    click(&mut v, x, y);
    v.layout(&d, &th, 1500.0, 1300.0);
    // La rangee « Roll this » : cochee, son de d'accent (dans la portee).
    let rows: Vec<RLook> = v
        .items()
        .iter()
        .filter(|i| i.ctl == Ctl::RollMenu(row::ROLL))
        .filter_map(|i| match &i.look {
            Look::Roll(l) => Some((**l).clone()),
            _ => None,
        })
        .collect();
    let tk = cp_ui::Tokens::of(&th);
    assert!(matches!(
        &rows[0],
        RLook::Row { left: Left::Check(true), right: Right::Dice(c), .. } if *c == tk.c.accent
    ));
    Bench::new(1500, 1300).shot(&mut v, &d, "roll_menu_cutoff");
}

#[test]
fn the_pad_knobs_share_their_law_with_roll() {
    let p = cp_fxc::model::Pad {
        smooth: 0.3,
        max_speed: 4.0,
        walk_speed: 7.0,
        walk_jitter: 0.6,
        fig_speed: 2.0,
        fig_size: 0.4,
        ..cp_fxc::model::Pad::default()
    };
    for f in [
        PadF::Smooth,
        PadF::MaxSpeed,
        PadF::WalkSpeed,
        PadF::WalkJitter,
        PadF::FigSpeed,
        PadF::FigSize,
    ] {
        let a = crate::pad_knob(f, &p);
        let b = rollall::pad_get(&p, rollui::pad_k(f).unwrap());
        assert!((a - b).abs() < 1e-12, "{f:?}");
    }
    // Le glissement des liens : un bouton du pad, que ROLL laisse.
    assert_eq!(rollui::pad_k(PadF::Slew), None);
}

#[test]
fn the_view_and_the_module_see_the_same_world() {
    let (w, src, guids) = full();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = Data {
        source: Some(&src),
        guids,
        ..data(&w, &p)
    };
    let world = rollui::world_of(&d);
    // Le pool seulement : rien d'un effet DETACHED.
    assert!(world.knobs.iter().all(|c| !c.key.starts_with("{C}")));
    // CP Source : ni sortie, ni boite aux lettres, ni structure.
    for c in &world.knobs {
        if let Some(key::Key::Src(i)) = key::parse(&c.key) {
            assert!(rollall::src_rollable(i), "{i}");
        }
    }
    // Les voies du sequenceur et leurs boutons, les formes, les macros.
    assert_eq!(world.lanes.len(), 9);
    assert!(world.knobs.iter().any(|c| c.key == key::seq(4)));
    assert!(world.knobs.iter().any(|c| c.key == key::mac(8)));
    assert!(!world.shapes.is_empty());
    // Un parametre suivi part de sa base, un libre de sa valeur.
    let a1 = world
        .knobs
        .iter()
        .find(|c| c.key == pkey("{A}", 1))
        .unwrap();
    assert_eq!(a1.v, 0.4);
    assert!(a1.default_in);
    let a2 = world
        .knobs
        .iter()
        .find(|c| c.key == pkey("{A}", 2))
        .unwrap();
    assert!(!a2.default_in);
}

#[test]
fn each_system_knob_leads_the_param_of_modulate() {
    use cp_fxc::rollmod::SrcKind;
    use cp_fxc::slots::{bridge, shapes};
    let (w, src, guids) = full();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = Data {
        source: Some(&src),
        guids: guids.clone(),
        ..data(&w, &p)
    };
    let world = rollui::world_of(&d);
    let mut kinds = std::collections::BTreeSet::new();
    for c in &world.knobs {
        let want = match key::parse(&c.key) {
            Some(key::Key::Fx(..)) => Some(c.key.clone()),
            Some(key::Key::Src(i)) => {
                cp_source::is_modulable(i).then(|| pkey("{SRC}", cp_source::link_target(i)))
            }
            Some(key::Key::Seq(i)) => Some(pkey("{SEQ}", i)),
            Some(key::Key::Mac(n)) => Some(pkey("{BR}", bridge::MACRO_IN + n as usize - 1)),
            Some(key::Key::Shape(n, k)) => {
                let sh = d
                    .mods
                    .iter()
                    .find(|m| m.slot == Some(shapes::code(n)))
                    .and_then(|m| m.shape.as_ref());
                // Calee, sa vitesse : le reglage libre, qui dort.
                let synced = k == rollall::ShapeK::Speed && sh.is_some_and(|s| s.sync.is_some());
                assert_eq!(c.mute, synced, "{}", c.key);
                let mut free = sh.cloned();
                if let Some(s) = free.as_mut() {
                    s.sync = None;
                }
                shape_param(k as u8, shapes::code(n), free.as_ref()).map(|i| pkey("{H}", i))
            }
            _ => None,
        };
        assert_eq!(c.mkey, want, "{}", c.key);
        if let Some(m) = &c.mkey {
            kinds.insert(format!("{:?}", c.area));
            // Le chemin inverse (Lock what I touched) retrouve le bouton.
            assert_eq!(
                rollui::roll_key_of(m, &guids).as_deref(),
                Some(c.key.as_str()),
                "{m}"
            );
        }
    }
    for a in ["Fx", "Src", "Seq", "Shp", "Mac"] {
        assert!(kinds.contains(a), "{a} : {kinds:?}");
    }
    // Le pad ne se mene pas lui-meme.
    assert!(
        world
            .knobs
            .iter()
            .filter(|c| c.key.starts_with("pad:"))
            .all(|c| c.mkey.is_none())
    );
    // Une enveloppe des notes, un pas : pas des boutons de ROLL.
    assert_eq!(rollui::roll_key_of(&pkey("{NT}", 15), &guids), None);
    assert_eq!(rollui::roll_key_of(&pkey("{SEQ}", 20), &guids), None);
    // Les modulateurs : les formes allumees, les notes, SEQ A / B.
    let slots: Vec<(i32, SrcKind)> = world.sources.iter().map(|m| (m.slot, m.kind)).collect();
    for (s, k) in [
        (301, SrcKind::Shape),
        (304, SrcKind::Shape),
        (231, SrcKind::Note),
        (233, SrcKind::Note),
        (221, SrcKind::Seq),
        (222, SrcKind::Seq),
    ] {
        assert!(slots.contains(&(s, k)), "{s} : {slots:?}");
    }
}

/// Le curseur que mene le bouton `k` d'une forme (le chemin de Modulate).
fn shape_param(k: u8, slot: i32, sh: Option<&cp_shape::Shape>) -> Option<usize> {
    crate::shape_knob_param(k, slot, crate::First::of(sh))
}

#[test]
fn the_axis_tips_speak_of_every_knob() {
    use cp_fxc::roll::{AXES, Axis};
    let (w, src, guids) = full();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = Data {
        source: Some(&src),
        guids,
        hist: Some(&history()),
        ..data(&w, &p)
    };
    let (vw, vh) = (1500.0, 1000.0);
    let mut bench = Bench::new(vw as i32, vh as i32);
    let mut v = fx_view();
    v.show_panel("constellation");
    bench.shot(&mut v, &d, "roll_axis_tips");
    // Les pastilles de la zone ROLL du Pad : leur infobulle.
    let tip = |v: &View, a: Axis| {
        let i = AXES.iter().position(|x| *x == a).unwrap() as u8;
        v.items()
            .iter()
            .find(|it| it.ctl == Ctl::RollAxis(i))
            .map(|it| (it.r, it.tip.clone()))
            .unwrap_or_else(|| panic!("{a:?}"))
    };
    let (rxy, txy) = tip(&v, Axis::Xy);
    let (rmo, tmo) = tip(&v, Axis::Mods);
    let (_, tr) = tip(&v, Axis::Ranges);
    assert!(txy.contains("which knobs follow the pad"), "{txy}");
    assert!(tmo.contains("the track's shapes"), "{tmo}");
    assert!(!tmo.contains("LFO"), "{tmo}");
    assert!(tr.contains("link depths"), "{tr}");
    // Les deux infobulles, posees sous leurs pastilles.
    let mut cv = Canvas::new(&mut bench.s, &mut bench.k);
    cp_ui::pop::draw_tip(
        &mut cv,
        &bench.th,
        &mut bench.t,
        &txy,
        rxy.x,
        rxy.bottom() + 6.0,
    );
    cp_ui::pop::draw_tip(
        &mut cv,
        &bench.th,
        &mut bench.t,
        &tmo,
        rmo.x,
        rmo.bottom() + 44.0,
    );
    let path = std::env::temp_dir().join("cp_fxc_roll_axis_tips.png");
    std::fs::write(&path, cp_gfx::png::encode(&bench.s)).unwrap();
}

/// La surete a l'ecran : les niveaux sont hors de ROLL (leur petit carre
/// eteint), une coupure montre sa portee sure ; l'ouvrir en entier se garde.
#[test]
fn the_menu_shows_the_safe_range() {
    use cp_source::p as sp;
    let (w, src, guids) = full();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let th = Theme::dark(1.0);
    let d = Data {
        source: Some(&src),
        guids: guids.clone(),
        ..data(&w, &p)
    };
    let world = rollui::world_of(&d);
    let find = |i: usize| world.knobs.iter().find(|c| c.key == key::src(i)).unwrap();
    assert!(!find(sp::LEVEL).default_in && find(sp::CUTOFF).default_in);
    assert!(find(sp::ATTACK).safe.is_some_and(|s| s.1 < 0.35));
    let mut v = fx_view();
    v.src_open = 0xff;
    v.show_panel("source");
    v.layout(&d, &th, 1500.0, 1300.0);
    let k = key::src(sp::CUTOFF);
    let r = rect(&v, &Ctl::Js(SRC, sp::CUTOFF));
    right_click(&mut v, r.cx(), r.cy());
    v.layout(&d, &th, 1500.0, 1300.0);
    let (x, y, _) = menu_row(&v, row::RANGE);
    click(&mut v, x, y);
    v.layout(&d, &th, 1500.0, 1300.0);
    // Sa borne basse sure (38 %) tiree a fond a gauche : toute la course,
    // et c'est un choix.
    let r = rect(&v, &Ctl::RollMenu(row::RANGE_EDIT));
    let Some(Act::Roll(op)) = v.event(&down(r.x + r.w * 0.36, r.cy(), Button::Left, none())) else {
        panic!("la portee ne se tire pas");
    };
    let mut t = w.t.clone();
    let mut s = w.roll.clone();
    rollall::apply(&op, &mut t, &mut s);
    let kn = t.knob(&k);
    assert!((kn.lo - 0.36).abs() < 0.01 && kn.hi > 0.99, "{kn:?}");
    let Some(Act::Roll(op)) = v.event(&mv(r.x - 40.0, r.cy(), none())) else {
        panic!("la borne ne suit pas");
    };
    rollall::apply(&op, &mut t, &mut s);
    let kn = t.knob(&k);
    assert!(kn.lo == 0.0 && kn.narrowed(), "{kn:?}");
}
