//! La barre du haut : a toutes les largeurs, la piste qu'on y lit et qu'on y
//! change.

use cp_ui::pop::{Out, Pop, TrackRow};
use cp_ui::topbar::TopBar;
use cp_ui::vk;

use super::*;
use crate::topbar::TrackLook;

fn bass() -> Tag {
    Tag {
        num: 5,
        name: "Bass".into(),
        color: Some(cp_gfx::hex(0xD0793A)),
    }
}

/// Les controles de la barre.
fn bar_of(v: &View, w: f32, h: f32) -> Vec<(Ctl, R)> {
    let bar = crate::build::ws_bars(v, w, h).0;
    (v.items().iter())
        .filter(|i| i.ctl != Ctl::None && i.r.bottom() <= bar + 1.0)
        .map(|i| (i.ctl.clone(), i.r))
        .collect()
}

fn track_look(v: &View) -> TrackLook {
    (v.items().iter())
        .find_map(|i| match &i.look {
            Look::Track(l) => Some((**l).clone()),
            _ => None,
        })
        .unwrap()
}

/// De 360 pixels a l'ecran entier : tout est dedans, rien ne se chevauche,
/// la piste garde la place de se lire, chaque case est sur la ligne commune.
#[test]
fn the_top_bar_never_spills_nor_overlaps() {
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let far = Tag {
        name: "Another very long name".into(),
        ..bass()
    };
    let cases: [(&str, Option<f64>, bool); 4] = [
        ("Bass", None, false),
        ("A very long name for one track", None, true),
        ("Synth lead", Some(0.4), false),
        ("Synth lead", Some(0.4), true),
    ];
    for (track, morph, away) in cases {
        let mut d = data(&w, &p);
        d.track = Some(track);
        d.morph = morph;
        d.away = away.then_some(&far);
        if track.len() > 12 {
            d.preset = "A very long name for a preset too";
            d.snapshot_label = "And one for its snapshot".into();
        }
        for scale in [1.0, 1.25, 1.5] {
            let th = Theme::dark(scale);
            let m = TopBar::at(scale);
            for width in (360..2300).step_by(9) {
                let mut v = View::new();
                let (ww, hh) = (width as f32 * scale, 900.0 * scale);
                v.layout(&d, &th, ww, hh);
                let on = bar_of(&v, ww, hh);
                assert!(on.len() >= 18 + away as usize, "{width} : {}", on.len());
                for (k, (c, r)) in on.iter().enumerate() {
                    let ok = r.x >= 0.0 && r.right() <= ww;
                    assert!(ok, "{track} {width} x{scale} : {c:?} {r:?}");
                    if *c != Ctl::Morph {
                        assert!(r.y == m.y(0) || r.y == m.y(1), "{c:?} {r:?}");
                        assert_eq!(r.h, m.cell, "{c:?}");
                    }
                    for (c2, q) in &on[k + 1..] {
                        let apart = r.right() <= q.x + 0.5
                            || q.right() <= r.x + 0.5
                            || r.bottom() <= q.y + 0.5
                            || q.bottom() <= r.y + 0.5;
                        assert!(apart, "{track} {width} x{scale} : {c:?} / {c2:?}");
                    }
                }
                let f = rect(&v, &Ctl::TrackField);
                assert!(f.w >= 92.0 * scale - 1.0, "{track} {width} : {}", f.w);
            }
        }
    }
}

/// La fleche qu'on clique plusieurs fois ne bouge pas sous la souris.
#[test]
fn the_track_arrows_stay_put_whatever_the_name() {
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let th = Theme::dark(1.0);
    for width in [360.0, 700.0, 900.0, 1400.0, 2200.0] {
        let at = |track: &'static str, num: u32| {
            let mut d = data(&w, &p);
            (d.track, d.track_num, d.locked) = (Some(track), num, false);
            let mut v = View::new();
            v.layout(&d, &th, width, 900.0);
            (rect(&v, &Ctl::TrackPrev).x, rect(&v, &Ctl::TrackNext).x)
        };
        let a = at("Bass", 1);
        assert_eq!(a, at("A very long name for one track", 128), "{width}");
        assert_eq!(a, at("Track 3", 3), "{width}");
    }
}

/// Verrouillee, REAPER ailleurs : la barre le dit et y mene.
#[test]
fn a_lock_left_behind_shows_and_leads_back() {
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let th = Theme::dark(1.0);
    let far = bass();
    let mut d = data(&w, &p);
    d.away = Some(&far);
    let mut v = View::new();
    v.layout(&d, &th, 1500.0, 900.0);
    assert!(track_look(&v).away);
    let alert = (v.items().iter())
        .any(|i| i.ctl == Ctl::Lock && matches!(i.look, Look::BarAlert(cp_ui::Icon::Lock)));
    assert!(alert, "le verrou alerte");
    let r = rect(&v, &Ctl::TrackAway);
    assert_eq!(
        v.event(&down(r.cx(), r.cy(), Button::Left, none())),
        None,
        "au lacher"
    );
    assert_eq!(
        v.event(&up(r.cx(), r.cy(), Button::Left, none())),
        Some(Act::Click(Ctl::TrackAway, none()))
    );
    // La maitre choisie, sans verrou : la puce, pas l'alerte du verrou.
    d.locked = false;
    v.layout(&d, &th, 1500.0, 900.0);
    assert!(track_look(&v).away);
    assert!((v.items().iter()).all(|i| !matches!(i.look, Look::BarAlert(_))));
    rect(&v, &Ctl::TrackAway);
    d.away = None;
    v.layout(&d, &th, 1500.0, 900.0);
    assert!(!track_look(&v).away);
    assert!(v.items().iter().all(|i| i.ctl != Ctl::TrackAway));
}

#[test]
fn the_wheel_and_the_keys_change_track() {
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = data(&w, &p);
    let th = Theme::dark(1.0);
    let mut v = View::new();
    v.layout(&d, &th, 1500.0, 900.0);
    let r = rect(&v, &Ctl::TrackField);
    let mut turn = |dy: f32| {
        v.event(&Ev::Wheel {
            x: r.cx(),
            y: r.cy(),
            dx: 0.0,
            dy,
            mods: none(),
        })
    };
    let step = |by: i32, wrap: bool| Some(Act::TrackStep { by, wrap });
    // Vers le bas : la suivante ; elle s'arrete au bout.
    assert_eq!(turn(-1.0), step(1, false));
    assert_eq!(turn(1.0), step(-1, false));
    // Un pave tactile : des bouts de cran qui s'additionnent.
    assert_eq!(turn(-0.4), None);
    assert_eq!(turn(-0.4), None);
    assert_eq!(turn(-0.4), step(1, false));
    let alt = Mods {
        alt: true,
        ..none()
    };
    assert_eq!(v.key_use(vk::RIGHT, alt), KeyUse::Eat);
    assert_eq!(v.key(vk::RIGHT, alt), step(1, true));
    assert_eq!(v.key(vk::LEFT, alt), step(-1, true));
    // Seule, la fleche reste a REAPER.
    assert_eq!(v.key_use(vk::RIGHT, none()), KeyUse::NotMine);
    // Pendant qu'on tape, Alt + fleche n'emmene pas ailleurs.
    v.search_focus = true;
    assert_eq!(v.key_use(vk::RIGHT, alt), KeyUse::NotMine);
}

/// Un clic ouvre la liste (le module la pose) ; le second d'un double-clic
/// la referme et renomme.
#[test]
fn a_double_click_renames_the_track() {
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = data(&w, &p);
    let mut b = Bench::new(1500, 900);
    let mut v = View::new();
    b.render(&mut v, &d);
    let r = rect(&v, &Ctl::TrackField);
    v.event(&down(r.cx(), r.cy(), Button::Left, none()));
    assert_eq!(
        v.event(&up(r.cx(), r.cy(), Button::Left, none())),
        Some(Act::Click(Ctl::TrackField, none()))
    );
    let press = |dbl: bool| Ev::Down {
        x: r.cx(),
        y: r.cy(),
        b: Button::Left,
        dbl,
        mods: none(),
    };
    v.open_pop(Pop::tracks(5, rows(), Some(3), r.x, r.bottom() + 2.0));
    b.render(&mut v, &d);
    assert_eq!(v.event(&press(true)), Some(Act::TrackName));
    assert!(v.pop.is_none());
    // Un second clic simple la referme.
    v.open_pop(Pop::tracks(5, rows(), Some(3), r.x, r.bottom() + 2.0));
    b.render(&mut v, &d);
    assert_eq!(v.event(&press(false)), Some(Act::Pop(5, Out::Closed)));
}

/// La barre de la Session est celle-ci : au pixel, le meme fond de haut en
/// bas, les cases sur les memes lignes et du meme fond, les colonnes a la
/// hauteur des panneaux.
#[test]
fn the_session_wears_the_same_bar() {
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let mut d = data(&w, &p);
    d.capture = 0;
    let ses = cp_session::Session::new();
    for scale in [1.0, 1.5] {
        let px = |v: f32| (v * scale) as i32;
        let mut a = Bench::new(px(1500.0), px(600.0));
        let mut b = Bench::new(px(396.0), px(600.0));
        a.th = his_theme();
        a.th.scale = scale;
        b.th = a.th.clone();
        let mut ws = View::new();
        a.render(&mut ws, &d);
        let mut v = cp_sessionview::View::new();
        let (sw, sh) = (b.s.w as f32, b.s.h as f32);
        let mut cv = Canvas::new(&mut b.s, &mut b.k);
        v.draw(
            &mut cv,
            &mut b.t,
            &mut b.icons,
            &b.th,
            &ses,
            &[],
            0,
            0.0,
            None,
            sw,
            sh,
        );
        let at = |s: &Surface, x: f32, y: i32| s.px[(y * s.w + x as i32) as usize];
        let m = TopBar::at(scale);
        for y in 0..m.below(1) as i32 {
            assert_eq!(at(&a.s, 2.0, y), at(&b.s, 2.0, y), "x{scale} : ligne {y}");
        }
        // Un geste de l'une, un geste de l'autre, colonne de gauche de la
        // case (sous son icone, rien que son fond).
        let l = v.layout(&b.th, sw, sh);
        let stop = (v.tools(&ses, &l).into_iter())
            .find(|t| t.0 == cp_sessionview::Tool::StopAll)
            .unwrap();
        let mine = rect(&ws, &Ctl::ReleaseLinks);
        assert_eq!(mine.w, stop.2, "x{scale}");
        for y in 0..m.below(1) as i32 {
            let (p, q) = (at(&a.s, mine.x + 2.0, y), at(&b.s, stop.1 + 2.0, y));
            assert_eq!(p, q, "x{scale} : case, ligne {y}");
        }
        let body = crate::build::ws_body(&ws, a.s.w as f32, a.s.h as f32);
        assert_eq!(body.y, l.header_y, "x{scale}");
    }
}

/// Une douzaine de pistes, des dossiers.
pub(super) fn rows() -> Vec<TrackRow> {
    let hex = cp_gfx::hex;
    let r = |num: u32, name: &str, c: u32, depth: u8, folder: bool| TrackRow {
        id: num,
        num,
        name: name.into(),
        color: (c != 0).then(|| hex(c)),
        depth,
        folder,
        ..TrackRow::default()
    };
    let mut v = vec![
        r(0, "Master", 0, 0, false),
        r(1, "Drums", 0xC94F4F, 0, true),
        r(2, "Kick", 0xC94F4F, 1, false),
        r(3, "Synth lead", 0x4C8DD6, 1, false),
        r(4, "Percs", 0xD98A5B, 1, true),
        r(5, "Bass", 0xD0793A, 2, false),
        r(6, "Congas", 0xD98A5B, 2, false),
        r(7, "Track 7", 0, 0, false),
        r(8, "Pads", 0x7A5BC7, 0, true),
        r(9, "Warm pad", 0x7A5BC7, 1, false),
        r(
            10,
            "A choir with a very long name indeed",
            0x7A5BC7,
            1,
            false,
        ),
        r(11, "Voice", 0x3FA66B, 0, false),
        r(12, "Reverb", 0x5F6B73, 0, false),
    ];
    for k in [3, 5, 9, 11] {
        v[k].ws = true;
    }
    v[3].armed = true;
    v[6].muted = true;
    v[9].solo = true;
    v[11].armed = true;
    v[11].muted = true;
    v[11].solo = true;
    v
}

/// Les planches a regarder.
#[test]
fn the_top_bar_sheets() {
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let far = bass();
    for (ww, hh) in [(360, 700), (400, 700), (700, 500), (900, 620), (2200, 900)] {
        for away in [false, true] {
            let mut d = data(&w, &p);
            d.track = Some("Synth lead");
            d.away = away.then_some(&far);
            d.locked = away;
            let mut b = Bench::new(ww, hh);
            b.th = his_theme();
            let tag = if away { "_away" } else { "" };
            b.shot(&mut View::new(), &d, &format!("topbar_{ww}{tag}"));
        }
    }
    // Sans nom ni couleur, une couleur claire, la maitre, rien, une piste
    // sans WorkStation.
    let cases = [
        (Some("Track 7"), 7, None, "plain"),
        (Some("Strings"), 24, Some(0xF2E35A), "light"),
        (Some("MASTER"), 0, None, "master"),
        (None, 0, None, "none"),
    ];
    for (track, num, color, name) in cases {
        let mut d = data(&w, &p);
        (d.track, d.track_num) = (track, num);
        d.track_color = color.map(cp_gfx::hex);
        d.locked = false;
        let mut b = Bench::new(900, 620);
        b.th = his_theme();
        b.shot(&mut View::new(), &d, &format!("topbar_{name}"));
        if name == "plain" {
            d.blank = Some(Blank::default());
            b.shot(&mut View::new(), &d, "topbar_blank");
        }
    }
    for (ww, hh) in [(400, 700), (900, 620)] {
        let d = data(&w, &p);
        let mut b = Bench::new(ww, hh);
        b.th = his_theme();
        let mut v = View::new();
        b.render(&mut v, &d);
        let r = rect(&v, &Ctl::TrackField);
        v.open_pop(Pop::tracks(5, rows(), Some(3), r.x, r.bottom() + 2.0));
        for _ in 0..2 {
            v.event(&Ev::Key {
                vk: vk::DOWN,
                mods: none(),
                text: None,
            });
        }
        b.shot(&mut v, &d, &format!("tracks_{ww}"));
    }
}
