//! LA SOURCE AMP : l'ampli de Source, tire sur un bouton. Son point (la
//! bande AMP, ouverte ou repliee, le grand editeur) et sa tuile dans
//! SHAPES ; planches `%TEMP%\\cp_fxc_ampsrc_*.png`.

use super::*;
use crate::amp::AMP_SLOT;
use cp_source::{PARAMS, p};

fn src_js() -> Js {
    let mut v: Vec<f64> = PARAMS.iter().map(|(_, v)| *v).collect();
    v[p::LEVEL] = 0.7;
    Js {
        raw: v.clone(),
        norm: v,
        enabled: true,
    }
}

/// Source a gauche, les modulateurs a droite.
fn both() -> View {
    let mut v = View::new();
    v.layout_class = 1;
    v.layout = cp_ui::layout::Layout::from_text("row(3:tabs(source),1:tabs(mods))").unwrap();
    v.layouts.fill(v.layout.clone());
    v.src_open = 1 << band::AMP;
    v
}

fn dot_of(v: &View) -> Option<(Ctl, bool)> {
    v.items().iter().find_map(|i| match (&i.ctl, &i.look) {
        (Ctl::AmpDot(s), Look::DotGrip { hollow, .. }) => Some((Ctl::AmpDot(*s), *hollow)),
        _ => None,
    })
}

type Drawn = Vec<(f32, f32)>;

/// Une tuile par son nom : (sa place, vide, son dessin).
fn tile(v: &View, name: &str) -> Option<(i32, bool, Drawn)> {
    v.items().iter().find_map(|i| match (&i.ctl, &i.look) {
        (
            Ctl::Tile(s),
            Look::Tile {
                title, idle, pts, ..
            },
        ) if title == name => Some((*s, *idle, pts.clone())),
        _ => None,
    })
}

fn drag(v: &mut View, from: R, to: R) -> Option<Act> {
    v.event(&down(from.cx(), from.cy(), Button::Left, none()));
    v.event(&mv(to.cx(), to.cy(), none()));
    v.event(&up(to.cx(), to.cy(), Button::Left, none()))
}

#[test]
fn the_amp_is_a_source_one_drags() {
    let th = his_theme();
    let mut b = Bench::new(1500, 900);
    b.th = th.clone();
    let j = src_js();
    let mut w = world();
    w.mods.clear();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let mut v = both();
    let d = Data {
        source: Some(&j),
        seq: None,
        ..data(&w, &p)
    };
    b.shot(&mut v, &d, "ampsrc_new");
    // Rien n'existe encore : le point est creux, la tuile attend dans la
    // premiere place, dessinee comme l'ampli ; trois sinus la suivent.
    assert_eq!(dot_of(&v), Some((Ctl::AmpDot(301), true)));
    let (s, idle, pts) = tile(&v, "AMP").expect("la tuile AMP");
    assert!(s == 301 && idle && pts.len() > 8);
    let want = crate::shapes::amp_shape(&d);
    assert_eq!(want.mode, cp_shape::Mode::Sustain);
    assert_eq!(pts, crate::shapes::wave_pts(&want, 48));
    assert_eq!(idle_of(&v), ["AMP", "Shape 2", "Shape 3", "Shape 4"]);
    // Le point tire sur un bouton de Source, la tuile aussi : la meme place.
    let k = Ctl::Js(panels::SRC, p::CUTOFF);
    let kr = rect(&v, &k);
    let dot = rect(&v, &Ctl::AmpDot(301));
    assert_eq!(drag(&mut v, dot, kr), Some(Act::Drop(301, k.clone())));
    v.layout(&d, &th, 1500.0, 900.0);
    let dot = rect(&v, &Ctl::TileDot(301));
    assert_eq!(drag(&mut v, dot, kr), Some(Act::Drop(301, k)));
    v.layout(&d, &th, 1500.0, 900.0);
    // Un simple clic sur le point ne fait rien ; un clic droit, son menu.
    let dot = rect(&v, &Ctl::AmpDot(301));
    v.event(&down(dot.cx(), dot.cy(), Button::Left, none()));
    assert_eq!(v.event(&up(dot.cx(), dot.cy(), Button::Left, none())), None);
    assert!(matches!(
        v.event(&down(dot.cx(), dot.cy(), Button::Right, none())),
        Some(Act::Menu(Ctl::Tile(301), ..))
    ));
    // Le nom qui suit la souris.
    assert_eq!(crate::build::label_of(&d, 301), "AMP");
    // Sans CP Source, pas d'ampli : quatre sinus.
    let d0 = Data { source: None, ..d };
    v.layout(&d0, &th, 1500.0, 900.0);
    assert_eq!(dot_of(&v), None);
    assert_eq!(idle_of(&v), ["Shape 1", "Shape 2", "Shape 3", "Shape 4"]);
}

#[test]
fn an_old_env_1_is_that_source() {
    let th = his_theme();
    let mut b = Bench::new(1500, 900);
    b.th = th.clone();
    let j = src_js();
    let mut w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let mut v = both();
    let d = Data {
        source: Some(&j),
        seq: None,
        ..data(&w, &p)
    };
    let amp = crate::shapes::amp_shape(&d);
    let row = |slot: i32, follow: bool| ModRow {
        follow_amp: Some(follow),
        ..shape_row(0, "ENV 1", Some(slot), amp.clone())
    };
    // Un reglage d'avant : ENV 1 suit l'ampli, a sa place.
    w.mods = vec![row(303, true)];
    let d = Data {
        source: Some(&j),
        seq: None,
        ..data(&w, &p)
    };
    b.shot(&mut v, &d, "ampsrc_env1");
    assert_eq!(dot_of(&v), Some((Ctl::AmpDot(303), false)));
    assert!(tile(&v, "AMP").is_none() && !tile(&v, "ENV 1").unwrap().1);
    assert_eq!(idle_of(&v), ["Shape 1", "Shape 2", "Shape 4"]);
    // Survoler le point : ce que la source mene s'allume, comme sa tuile.
    assert_eq!(Ctl::AmpDot(303).source(), Some(303));
    // Redessinee a la main, elle ne suit plus : l'ampli a sa tuile a lui.
    let mut w2 = w.clone();
    w2.mods = vec![row(303, false)];
    let d2 = Data {
        source: Some(&j),
        seq: None,
        ..data(&w2, &p)
    };
    v.layout(&d2, &th, 1500.0, 900.0);
    assert_eq!(dot_of(&v), Some((Ctl::AmpDot(301), true)));
    assert!(tile(&v, "AMP").unwrap().1 && !tile(&v, "ENV 1").unwrap().1);
    // Les quatre places prises : la tuile AMP vient apres, toujours la.
    let mut w3 = w.clone();
    w3.mods = (301..=304)
        .map(|s| ModRow {
            follow_amp: None,
            ..shape_row(
                0,
                &format!("Shape {}", s - 300),
                Some(s),
                Default::default(),
            )
        })
        .collect();
    let d3 = Data {
        source: Some(&j),
        seq: None,
        ..data(&w3, &p)
    };
    b.shot(&mut v, &d3, "ampsrc_full");
    assert_eq!(tile(&v, "AMP").map(|t| (t.0, t.1)), Some((305, true)));
}

#[test]
fn the_dot_is_there_at_every_size() {
    let th = his_theme();
    let j = src_js();
    let mut w = world();
    w.mods.clear();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = Data {
        source: Some(&j),
        seq: None,
        ..data(&w, &p)
    };
    let mut folded = 0;
    for (i, (w, h)) in [(962, 760), (560, 700), (380, 640), (962, 420)]
        .into_iter()
        .enumerate()
    {
        for open in [1 << band::AMP, 1 << band::FILTER] {
            let mut b = Bench::new(w, h);
            b.th = th.clone();
            let mut v = View::new();
            v.layout_class = 1;
            v.layout = cp_ui::layout::Layout::from_text("tabs(source)").unwrap();
            v.layouts.fill(v.layout.clone());
            v.src_open = open;
            // Assez bas pour voir l'ampli, la derniere bande.
            b.shot(&mut v, &d, &format!("ampsrc_{i}_{open}"));
            for _ in 0..12 {
                if v.items()
                    .iter()
                    .any(|i| i.ctl == Ctl::AmpDot(301) && v.hit(i.r.cx(), i.r.cy()) == i.ctl)
                {
                    break;
                }
                v.event(&Ev::Wheel {
                    x: w as f32 / 2.0,
                    y: h as f32 / 2.0,
                    dx: 0.0,
                    dy: -1.0,
                    mods: none(),
                });
                b.shot(&mut v, &d, &format!("ampsrc_{i}_{open}"));
            }
            let r = rect(&v, &Ctl::AmpDot(301));
            assert_eq!(v.hit(r.cx(), r.cy()), Ctl::AmpDot(301), "{w}x{h} {open}");
            // Il ne couvre ni le menu du preset, ni le grand editeur.
            for c in [Ctl::AmpPreset, Ctl::AmpExpand] {
                if let Some(q) = v.items().iter().find(|i| i.ctl == c).map(|i| i.r) {
                    let clear = q.x >= r.right() || q.right() <= r.x;
                    assert!(clear || q.y >= r.bottom() || q.bottom() <= r.y, "{w}x{h}");
                }
            }
            folded += v.items().iter().all(|i| i.ctl != Ctl::AmpWell) as usize;
        }
    }
    assert!(folded > 0, "aucune bande repliee");
}

#[test]
fn the_big_editor_lends_its_dot() {
    let th = his_theme();
    let mut b = Bench::new(1500, 900);
    b.th = th.clone();
    let j = src_js();
    let mut w = world();
    w.mods.clear();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = Data {
        source: Some(&j),
        seq: None,
        ..data(&w, &p)
    };
    let mut v = both();
    v.layout(&d, &th, 1500.0, 900.0);
    let kr = rect(&v, &Ctl::Js(panels::SRC, p::CUTOFF));
    v.open_big(AMP_SLOT);
    b.shot(&mut v, &d, "ampsrc_big");
    let dot = v
        .items()
        .iter()
        .rev()
        .find(|i| matches!(i.ctl, Ctl::AmpDot(301)))
        .map(|i| i.r)
        .unwrap();
    // Tire, l'editeur s'efface ; lache sur un bouton, il lie l'ampli.
    v.event(&down(dot.cx(), dot.cy(), Button::Left, none()));
    v.event(&mv(dot.cx() + 30.0, dot.cy() + 30.0, none()));
    assert!(!v.big_open() && v.carrying());
    v.layout(&d, &th, 1500.0, 900.0);
    v.event(&mv(kr.cx(), kr.cy(), none()));
    assert_eq!(
        v.event(&up(kr.cx(), kr.cy(), Button::Left, none())),
        Some(Act::Drop(301, Ctl::Js(panels::SRC, p::CUTOFF)))
    );
}
