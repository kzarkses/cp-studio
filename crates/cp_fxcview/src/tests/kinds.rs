//! LES TROIS CARACTERES DE ROLL a l'ecran (`kindui`) : les pastilles et leurs
//! gestes, « + n FX », le petit de des tetes, le popover a toutes les
//! tailles ; planches `%TEMP%\cp_fxc_kind_*.png` face a la maquette
//! `RollKinds`.

use super::*;
use crate::rollui::RLook;

use cp_fxc::rollall::{self, AREAS, Area, History, Op, Snap, key};
use cp_fxc::rollkind::{KINDS, RollKind};

fn pill(k: RollKind) -> Ctl {
    Ctl::RollKind(k.index() as u8)
}

/// Une histoire dont chaque tirage porte son caractere.
fn history() -> History {
    let mut h = History::default();
    let snap = |k: f64| Snap {
        vals: (0..10)
            .map(|i| (key::mac(i as u8), ((i as f64 * 0.13 + k * 0.29) % 1.0)))
            .collect(),
        ..Snap::default()
    };
    for k in 0..4 {
        h.push(Some(snap(0.0)), snap(k as f64 + 1.0));
        h.sign(KINDS[k % 3], None);
    }
    h
}

fn src() -> Js {
    use cp_source::PARAMS;
    Js {
        raw: PARAMS.iter().map(|(_, v)| *v).collect(),
        norm: PARAMS.iter().map(|(_, v)| *v).collect(),
        enabled: true,
    }
}

/// Un geste entier sur `r` : l'appui, puis des pas de la main.
fn drag(v: &mut View, r: R, by: &[(f32, Mods)]) -> Vec<Act> {
    let mut out: Vec<Act> = v
        .event(&down(r.cx(), r.cy(), Button::Left, none()))
        .into_iter()
        .collect();
    let mut x = r.cx();
    for (dx, m) in by {
        x += dx;
        out.extend(v.event(&mv(x, r.cy(), *m)));
    }
    out.extend(v.event(&up(x, r.cy(), Button::Left, none())));
    out
}

#[test]
fn a_pill_chooses_drags_and_resets() {
    let mut w = world();
    w.roll = RollSets::default();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = data(&w, &p);
    let th = his_theme();
    let mut v = fx_view();
    v.show_panel("constellation");
    v.layout(&d, &th, 1500.0, 1000.0);
    // Un appui choisit ; le present ne redit rien.
    let des = rect(&v, &pill(RollKind::Design));
    assert_eq!(
        drag(&mut v, des, &[]),
        [Act::Roll(Op::Kind(RollKind::Design)), Act::Changed]
    );
    let mus = rect(&v, &pill(RollKind::Musical));
    assert_eq!(drag(&mut v, mus, &[]), [Act::Changed]);
    // Tirer : SON intensite, sans saut au depart ; 150 px font la course.
    let sc = v.scale;
    let a = drag(&mut v, mus, &[(6.0, none()), (30.0 * sc, none())]);
    let Some(Act::Roll(Op::KindAmount(RollKind::Musical, x))) = a.first() else {
        panic!("{a:?}");
    };
    assert!((x - 0.8).abs() < 0.01, "{x}");
    // Maj : cinq fois plus fin.
    let shift = Mods {
        shift: true,
        ..none()
    };
    let a = drag(&mut v, mus, &[(6.0, shift), (30.0 * sc, shift)]);
    let Some(Act::Roll(Op::KindAmount(RollKind::Musical, x))) = a.first() else {
        panic!("{a:?}");
    };
    assert!((x - 0.64).abs() < 0.01, "{x}");
    // Un double-clic la rend ; le clic droit choisit et ouvre ses reglages.
    let a = v.event(&Ev::Down {
        x: des.cx(),
        y: des.cy(),
        b: Button::Left,
        dbl: true,
        mods: none(),
    });
    assert_eq!(
        a,
        Some(Act::Roll(Op::KindAmount(RollKind::Design, 0.8))),
        "son defaut"
    );
    v.event(&up(des.cx(), des.cy(), Button::Left, none()));
    let a = v.event(&down(des.cx(), des.cy(), Button::Right, none()));
    assert_eq!(a, Some(Act::Roll(Op::Kind(RollKind::Design))));
    v.event(&up(des.cx(), des.cy(), Button::Right, none()));
    v.layout(&d, &th, 1500.0, 1000.0);
    assert!(v.items().iter().any(|i| i.ctl == Ctl::RollCard(false)));
}

#[test]
fn new_effects_and_the_dice_of_the_heads() {
    let mut w = world();
    w.roll = RollSets::default();
    let th = his_theme();
    let mut v = fx_view();
    v.show_panel("constellation");
    let j = src();
    macro_rules! lay {
        () => {{
            let p = plan(&w.t, &chain(), &Ctx::default());
            let d = Data {
                source: Some(&j),
                ..data(&w, &p)
            };
            v.layout(&d, &th, 1500.0, 1000.0);
        }};
    }
    lay!();
    // Un clic : oui ou non ; tirer : combien (et oui).
    let r = rect(&v, &Ctl::RollFx);
    assert_eq!(drag(&mut v, r, &[]), [Act::Roll(Op::FxOn)]);
    let sc = v.scale;
    let a = drag(&mut v, r, &[(5.0, none()), (28.0 * sc, none())]);
    assert_eq!(a[0], Act::Roll(Op::FxCount(cp_fxc::batch::COUNT + 2)));
    // Le clic droit : le menu du de des effets.
    let a = v.event(&down(r.cx(), r.cy(), Button::Right, none()));
    assert!(
        matches!(a, Some(Act::Menu(Ctl::Batch(k), ..)) if k == crate::batch::ROLL),
        "{a:?}"
    );
    v.event(&up(r.cx(), r.cy(), Button::Right, none()));
    // Le petit de de chaque tete : allume si la zone est dans la portee, un
    // clic la bascule (jamais l'onglet dessous).
    for (panel, area) in [
        ("fx", Area::Fx),
        ("source", Area::Src),
        ("seq", Area::Seq),
        ("mods", Area::Shp),
    ] {
        for kind in KINDS {
            w.roll.choose(kind);
            v.show_panel(panel);
            lay!();
            let c = Ctl::RollArea(area.index() as u8);
            let r = rect(&v, &c);
            assert_eq!(v.hit(r.cx(), r.cy()), c, "{panel}");
            let lit = v
                .items()
                .iter()
                .find(|i| i.ctl == c)
                .map(|i| match &i.look {
                    Look::Roll(l) => matches!(**l, RLook::AreaDie { on: true }),
                    _ => false,
                });
            assert_eq!(lit, Some(w.roll.area_on(area)), "{panel} {kind:?}");
            let was = w.roll.area_on(area);
            let Some(Act::Roll(op)) = drag(&mut v, r, &[]).into_iter().next() else {
                panic!("{panel}");
            };
            rollall::apply(&op, &mut w.t, &mut w.roll);
            assert_eq!(w.roll.area_on(area), !was, "{panel} {kind:?}");
        }
    }
}

/// La meme langue partout : les noms et les infobulles du menu d'effets sont
/// ceux de ROLL.
#[test]
fn the_kinds_have_one_name() {
    for k in KINDS {
        assert_eq!(cp_ui::kinds::NAMES[k.index()], k.label());
        assert_eq!(cp_ui::kinds::TIPS[k.index()], k.tip());
    }
}

/// Tout ce que l'on touche dans la zone ROLL tient dans le panneau, sans se
/// recouvrir, et le popover dans la fenetre : a chaque taille.
#[test]
fn the_roll_area_fits_every_size() {
    let mut w = world();
    let j = src();
    let h = history();
    for kind in KINDS {
        w.roll = RollSets::default();
        w.roll.choose(kind);
        w.roll.fx_on = true;
        let p = plan(&w.t, &chain(), &Ctx::default());
        let d = Data {
            source: Some(&j),
            hist: Some(&h),
            ..data(&w, &p)
        };
        // Les classes 0 (etroite), 1 et 2 (large), sa fenetre ; le pad a 250
        // et 296 px (la colonne de droite).
        for (class, ww, hh) in [
            (0usize, 620.0f32, 900.0f32),
            (1, 900.0, 820.0),
            (1, 1100.0, 760.0),
            (2, 1300.0, 900.0),
            (2, 1316.0, 1310.0),
            (2, 1558.0, 1310.0),
            (2, 1786.0, 1310.0),
        ] {
            let mut b = Bench::new(ww as i32, hh as i32);
            b.th = his_theme();
            let mut v = View::new();
            v.layout_class = class;
            v.layout = match class {
                2 => cp_ui::layout::Layout::from_text(HIS_LAYOUT).expect("sa disposition"),
                c => v.layouts[c].clone(),
            };
            v.show_panel("constellation");
            v.show_panel("source");
            v.show_panel("constellation");
            let tag = format!("{}_{}", kind.key(), ww as i32);
            b.shot(&mut v, &d, &format!("kind_{tag}"));
            let s = v.solve_now();
            let area = s.content_of("constellation").expect("le pad");
            let mut seen: Vec<(Ctl, R)> = Vec::new();
            let roll = |c: &Ctl| {
                matches!(
                    c,
                    Ctl::RollKind(_)
                        | Ctl::RollFx
                        | Ctl::Roll
                        | Ctl::RollGear
                        | Ctl::RollAxis(_)
                        | Ctl::RollScope
                        | Ctl::RollHist(_)
                )
            };
            for i in v.items().iter().filter(|i| roll(&i.ctl)) {
                // Un panneau court defile ; les pastilles et ROLL s'y voient
                // d'abord.
                let first = matches!(i.ctl, Ctl::RollKind(_) | Ctl::RollFx | Ctl::Roll);
                assert!(
                    i.r.x >= area.x - 0.5
                        && i.r.right() <= area.right() + 0.5
                        && (i.r.bottom() <= area.bottom() + 0.5 || (area.h < 520.0 && !first)),
                    "{tag} {:?} {:?} hors de {area:?}",
                    i.ctl,
                    i.r
                );
                for (c, o) in &seen {
                    let apart = i.r.right() <= o.x + 0.5
                        || o.right() <= i.r.x + 0.5
                        || i.r.bottom() <= o.y + 0.5
                        || o.bottom() <= i.r.y + 0.5;
                    assert!(apart || *c == i.ctl, "{tag} {c:?} sur {:?}", i.ctl);
                }
                seen.push((i.ctl.clone(), i.r));
            }
            for k in KINDS {
                assert!(seen.iter().any(|x| x.0 == pill(k)), "{tag} {k:?}");
            }
            for c in [Ctl::Roll, Ctl::RollFx, Ctl::RollGear] {
                assert!(seen.iter().any(|x| x.0 == c), "{tag} {c:?}");
            }
            // Le popover, entier.
            v.open_roll_settings();
            b.shot(&mut v, &d, &format!("kind_{tag}_pop"));
            let card = rect(&v, &Ctl::RollCard(false));
            assert!(
                card.x >= 0.0 && card.y >= 0.0 && card.right() <= ww && card.bottom() <= hh,
                "{tag} {card:?}"
            );
            for i in v.items().iter() {
                if matches!(i.ctl, Ctl::RollPop(_)) {
                    assert!(
                        i.r.x >= card.x && i.r.right() <= card.right() + 0.5,
                        "{tag} {:?} {:?}",
                        i.ctl,
                        i.r
                    );
                }
            }
        }
    }
}

/// Le mot de chaque zone, comme sur la maquette ; hors de la portee, rien
/// n'est promis.
#[test]
fn the_popover_says_what_a_kind_does() {
    let mut w = world();
    let th = his_theme();
    let j = src();
    let words = |w: &World| -> Vec<String> {
        let p = plan(&w.t, &chain(), &Ctx::default());
        let d = Data {
            source: Some(&j),
            ..data(w, &p)
        };
        let mut v = fx_view();
        v.show_panel("constellation");
        v.open_roll_settings();
        v.layout(&d, &th, 1500.0, 1000.0);
        let card = rect(&v, &Ctl::RollCard(false));
        let at = v
            .items()
            .iter()
            .position(|i| i.ctl == Ctl::RollCard(false))
            .unwrap();
        v.items()[at..]
            .iter()
            .filter(|i| i.r.x > card.x)
            .filter_map(|i| match &i.look {
                Look::Text { s, .. } => Some(s.clone()),
                _ => None,
            })
            .collect()
    };
    w.roll = RollSets::default();
    let t = words(&w);
    assert!(t.iter().any(|x| x == "in key") && t.iter().any(|x| x == "in time"));
    w.roll.choose(RollKind::Design);
    let t = words(&w);
    assert!(t.iter().any(|x| x == "kept") && t.iter().any(|x| x == "up to 30 Hz"));
    w.roll.choose(RollKind::Apocalypse);
    let t = words(&w);
    assert!(t.iter().filter(|x| *x == "anything").count() == 3, "{t:?}");
    // « Reset » ne se montre que si ce caractere a change.
    assert!(!w.roll.edited());
    w.roll.set_area(AREAS[1], false);
    assert!(w.roll.edited());
}
