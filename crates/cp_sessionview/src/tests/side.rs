//! La Session ancree sur le cote (etroite et haute) : sa barre, le master
//! sous les scenes, des colonnes entieres ; et les couleurs.

use cp_fxc::house::Kind;
use cp_ui::pop::{Entry, Pop};
use cp_ui::topbar::TopBar;

use super::sidechain::{bench, mock, ours, ready, world};
use super::*;

/// Les pistes de la maquette et leur master.
fn with_master() -> (Null, Session, Vec<Strip>) {
    let mut e = Null { now: 0 };
    let (ses, mut st) = world(&mut e);
    st.push(Strip {
        master: true,
        vol: 1.0,
        meter: [0.7, 0.66],
        auto: 1,
        fx: vec![
            ours(Kind::Compressor, [0.6, 0.3, 0.4]),
            ("Pro-L 2", true).into(),
        ],
        ..Strip::default()
    });
    (e, ses, st)
}

#[test]
fn les_planches_du_cote() {
    let (_, ses, st) = with_master();
    for (w, name) in [
        (396, "cote_1"),
        (300, "cote_2_etroit"),
        (900, "cote_3_large"),
    ] {
        let mut b = bench(w, if w == 900 { 760 } else { 1313 });
        let mut v = View::new();
        b.shot(&mut v, &ses, &st, 48_000, name);
    }
    // Sans le master, des pistes tenues ; puis des scenes nommees.
    let (_, mut ses, st) = with_master();
    ses.hushed.push(cp_session::Hush {
        track: "A".into(),
        mode: 0,
        plays: vec![],
    });
    let mut b = bench(396, 900);
    let mut v = View::new();
    b.shot(&mut v, &ses, &st[..4], 48_000, "cote_4_sans_master");
    ses.set_scene_name(0, "Intro");
    ses.set_scene_color(0, Some(cp_session::color_id(10)));
    b.draw(&mut v, &ses, &st, 48_000);
    let (x, y) = center(&v, &ses, &b.th.clone(), Hit::Tint(1));
    v.event(&ses, &st, &b.th.clone(), &mv(x, y, Mods::default()));
    let e = vec![
        Entry::item(1, "Rename track..."),
        Entry::Sep,
        Entry::Colors {
            base: 200,
            colors: cp_session::PALETTE.to_vec(),
            cols: 8,
            on: Some(14),
        },
        Entry::item(300, "No color"),
        Entry::Sep,
        Entry::item(2, "Hide this column"),
    ];
    v.open_pop(Pop::menu(0, e, 150.0, 60.0));
    b.shot(&mut v, &ses, &st, 48_000, "cote_5_couleurs");
}

/// Quelle que soit la largeur, la barre ne se chevauche jamais, « ... » est
/// toujours la, et ce qui n'y tient pas est dit a son menu.
#[test]
fn la_barre_tient_a_toutes_les_largeurs() {
    let (_, mut ses, st) = with_master();
    for hushed in [false, true] {
        if hushed {
            ses.hushed.push(cp_session::Hush {
                track: "A".into(),
                mode: 0,
                plays: vec![],
            });
        }
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let th = Theme::dark(scale);
            let mut before = usize::MAX;
            let mut titled = false;
            for w in (160..1900).step_by(7) {
                let mut v = View::new();
                v.set_strips(&st);
                v.size = (w as f32 * scale, 900.0 * scale);
                let l = v.layout(&th, v.size.0, v.size.1);
                let mut on = v.tools(&ses, &l);
                let off = v.tools_off(&ses, &th);
                assert!(on.iter().any(|t| t.0 == Tool::More), "{w}");
                assert_eq!(on.iter().any(|t| t.0 == Tool::BackToArrange), hushed, "{w}");
                on.sort_by(|a, b| a.1.total_cmp(&b.1));
                assert!(on[0].1 >= 0.0, "{w}");
                for p in on.windows(2) {
                    assert!(p[0].1 + p[0].2 <= p[1].1, "{w} : {p:?}");
                }
                let last = on.last().unwrap();
                assert!(last.1 + last.2 <= l.w, "{w}");
                // Un outil est dans la barre ou dans « ... », jamais perdu.
                for t in [
                    Tool::Clock,
                    Tool::Quant,
                    Tool::In,
                    Tool::Rec,
                    Tool::Overdub,
                    Tool::StopAll,
                    Tool::Panic,
                    Tool::Capture,
                    Tool::ArrangeRec,
                ] {
                    let there = on.iter().any(|o| o.0 == t);
                    assert_ne!(there, off.contains(&t), "{w} {t:?}");
                }
                assert!(off.len() <= before, "plus large, plus d'outils");
                before = off.len();
                // Le titre : apres les outils de tous les jours, devant tout
                // le reste, et il ne clignote pas quand la vue s'elargit.
                let title = v.bar(&ses, &l).title;
                assert!(title || !titled, "{w} : le titre s'en va");
                titled = title;
                if title {
                    let m = TopBar::at(scale);
                    assert!(on[0].1 >= m.edge + m.title_w("Session"), "{w}");
                    let rare = [Tool::Panic, Tool::Capture];
                    assert!(off.iter().all(|t| rare.contains(t)), "{w} : {off:?}");
                }
            }
        }
    }
}

/// La barre est celle de la WorkStation : ses cases sont sur la meme ligne,
/// les colonnes partent d'ou partent ses panneaux.
#[test]
fn la_barre_est_celle_de_la_workstation() {
    let (_, mut ses, st) = with_master();
    let th = mock();
    let m = TopBar::at(1.0);
    for hushed in [false, true] {
        if hushed {
            ses.hushed.push(cp_session::Hush {
                track: "A".into(),
                mode: 0,
                plays: vec![],
            });
        }
        let mut b = bench(396, 900);
        let mut v = View::new();
        b.draw(&mut v, &ses, &st, 0);
        let l = v.layout(&th, 396.0, 900.0);
        assert_eq!(l.header_y, m.below(1));
        // Tous les reglages y sont ; le titre leur laisse la place et revient
        // des que la vue s'elargit.
        let rare = [Tool::Panic, Tool::Capture];
        assert!(v.bar(&ses, &l).off.iter().all(|t| rare.contains(t)));
        assert!(v.bar(&ses, &v.layout(&th, 480.0, 900.0)).title, "{hushed}");
        for (t, x, w) in v.tools(&ses, &l) {
            // Toute la case se clique, ni le vide dessus ni celui dessous.
            for y in [m.y(0), m.y(0) + m.cell - 1.0] {
                assert_eq!(v.hit(&ses, &th, x + w * 0.5, y), Hit::Tool(t));
            }
            for y in [0.0, l.header_y - 1.0] {
                assert_eq!(v.hit(&ses, &th, x + w * 0.5, y), Hit::None, "{t:?}");
            }
        }
    }
}

/// Sur le cote, les colonnes montrees le sont en entier.
#[test]
fn aucune_colonne_coupee() {
    let (_, ses, st) = with_master();
    let th = mock();
    for w in 260..620 {
        let mut v = View::new();
        let mut b = bench(w, 700);
        b.draw(&mut v, &ses, &st, 0);
        let l = v.layout(&th, w as f32, 700.0);
        let last = v.col_x(&l, l.cols_vis - 1).unwrap() + l.col_w;
        assert!(last <= l.w + 0.5, "{w}");
        if l.cols_vis < 4 {
            // Ce qui reste a droite n'est pas une moitie de piste.
            assert!(l.w - last < 16.0, "{w} : {}", l.w - last);
        }
    }
}

/// Le master : sous les scenes, ses gestes sont ceux d'une tranche ; ni
/// envoi, ni entree, ni sidechain.
#[test]
fn le_master_se_regle_comme_une_tranche() {
    let (_, ses, st) = with_master();
    let th = mock();
    let mut b = bench(396, 1313);
    let mut v = View::new();
    b.draw(&mut v, &ses, &st, 48_000);
    let m = Mods::default();
    assert_eq!(v.master_col(), Some(4));
    let l = v.layout(&th, 396.0, 1313.0);
    let click = |v: &mut View, p: Part, m: Mods| {
        let (x, y) = center(v, &ses, &th, Hit::Strip(4, p));
        assert!(x < l.gutter, "{p:?}");
        let a = v.event(&ses, &st, &th, &down(x, y, Button::Left, m));
        a.or_else(|| v.event(&ses, &st, &th, &up(x, y)))
    };
    assert_eq!(click(&mut v, Part::Mute, m), Some(Act::Mute(4)));
    assert!(matches!(
        click(&mut v, Part::Auto, m),
        Some(Act::AutoMenu { col: 4, .. })
    ));
    assert_eq!(click(&mut v, Part::Title, m), Some(Act::SelectTrack(4)));
    assert_eq!(
        click(&mut v, Part::Fx(0), m),
        Some(Act::OpenFx { col: 4, fx: 0 })
    );
    assert_eq!(click(&mut v, Part::FxEmpty, m), Some(Act::AddFx(4)));
    let (x, y) = center(&v, &ses, &th, Hit::Strip(4, Part::Fader));
    let wheel = Ev::Wheel {
        x,
        y,
        dx: 0.0,
        dy: 1.0,
        mods: m,
    };
    assert!(matches!(
        v.event(&ses, &st, &th, &wheel),
        Some(Act::SetVol { col: 4, .. })
    ));
    let (x, y) = center(&v, &ses, &th, Hit::Strip(4, Part::Title));
    assert_eq!(
        v.event(&ses, &st, &th, &down(x, y, Button::Right, m)),
        Some(Act::MasterMenu { x, y })
    );
    // Rien de ce qu'il n'a pas.
    let mut y = l.mixer_y;
    while y < l.status_y {
        let mut x = 0.0;
        while x < l.gutter {
            assert!(
                !matches!(
                    v.hit(&ses, &th, x, y),
                    Hit::Strip(
                        _,
                        Part::Input
                            | Part::MidiOut
                            | Part::Out
                            | Part::Arm
                            | Part::Monitor
                            | Part::Solo
                            | Part::Send(_)
                            | Part::SendEmpty
                    )
                ),
                "{x} {y}"
            );
            x += 2.0;
        }
        y += 2.0;
    }
    // Un cable n'y arrive pas ; un effet porte, si.
    let (x, y) = center(&v, &ses, &th, Hit::Strip(4, Part::FxEmpty));
    assert_eq!(v.route_target(&ses, &th, 0, x, y), None);
    assert_eq!(v.fx_target(&ses, &th, x, y), Some((4, None)));
    // Et les scenes se lancent toujours, au-dessus.
    let (x, y) = center(&v, &ses, &th, Hit::Scene(1));
    assert!(matches!(
        v.event(&ses, &st, &th, &down(x, y, Button::Left, m)),
        Some(Act::Scene { scene: 1, .. })
    ));
    // La place qu'il prend : celle des scenes, pas une colonne.
    assert_eq!(l.cols_vis, 3);
}

#[test]
fn une_couleur_en_un_geste() {
    let mut b = bench(396, 900);
    let (_, ses, st, mut v) = ready(&mut b);
    let th = mock();
    let m = Mods::default();
    // La ligne d'une colonne.
    let (x, y) = center(&v, &ses, &th, Hit::Tint(1));
    let a = v.event(&ses, &st, &th, &down(x, y, Button::Left, m));
    assert!(
        matches!(
            a,
            Some(Act::Colors {
                what: Paint::Track(1),
                ..
            })
        ),
        "{a:?}"
    );
    // La touche C, sur ce qui est sous la souris.
    let c = |v: &mut View, h: Hit| {
        let (x, y) = center(v, &ses, &th, h);
        v.event(&ses, &st, &th, &mv(x, y, m));
        match v.key(&ses, &th, 0x43, m) {
            Some(Act::Colors { what, .. }) => Some(what),
            _ => None,
        }
    };
    let cell = |col, scene| Hit::Cell {
        col,
        scene,
        strip: false,
    };
    assert_eq!(
        c(&mut v, cell(1, 0)),
        Some(Paint::Cell { col: 1, scene: 0 })
    );
    assert_eq!(c(&mut v, cell(1, 6)), Some(Paint::Track(1)));
    assert_eq!(c(&mut v, Hit::Scene(2)), Some(Paint::Scene(2)));
    assert_eq!(c(&mut v, Hit::Header(2)), Some(Paint::Track(2)));
    assert_eq!(c(&mut v, Hit::Strip(0, Part::Fader)), Some(Paint::Track(0)));
    // Rien dessous : la touche reste a REAPER. Ctrl+C copie toujours.
    assert_eq!(c(&mut v, Hit::Tool(Tool::More)), None);
    let ctrl = Mods { ctrl: true, ..m };
    assert_eq!(v.key(&ses, &th, 0x43, ctrl), Some(Act::Copy));
}

/// Un accord et un peu d'air, pour les planches : (la petite vue, sa sonie).
fn heard() -> (cp_scope::mini::Mini, Option<f32>) {
    let (mut src, mut mini) = (cp_scope::Source::new(), cp_scope::mini::Mini::default());
    let mut seed = 7u32;
    for b in 0..240 {
        let (mut l, mut r) = (vec![0.0f32; 800], vec![0.0f32; 800]);
        for i in 0..800 {
            let t = (b * 800 + i) as f32 / 48_000.0;
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let air = (seed >> 16) as f32 / 65_536.0 - 0.5;
            let s = |f: f32, p: f32| (std::f32::consts::TAU * f * t + p).sin();
            let low = 0.3 * s(55.0, 0.0) + 0.12 * s(110.0, 0.4);
            l[i] = low + 0.10 * s(261.6, 0.0) + 0.07 * s(659.3, 1.0) + 0.05 * air;
            r[i] = low + 0.08 * s(392.0, 0.3) + 0.07 * s(659.3, 2.2) + 0.03 * air;
        }
        src.push(48_000.0, &l, &r, cp_scope::Beat::default());
        mini.advance(&src, 1.0 / 60.0);
    }
    (mini, src.short_lufs())
}

/// Le son du master, en petit : sous ses effets et a la place des envois
/// qu'il n'a pas. Les lignes des tranches restent alignees, un clic ouvre
/// Scope, et rien ne chevauche rien, a toutes les hauteurs.
#[test]
fn le_son_du_master_en_petit() {
    let (_, ses, st) = with_master();
    let mut b = bench(396, 1313);
    let mut v = View::new();
    b.draw(&mut v, &ses, &st, 48_000);
    let th = b.th.clone();
    let l = v.layout(&th, 396.0, 1313.0);
    let split = |v: &View, c: usize| -> Vec<(Part, f32, f32)> {
        v.strip_rows(&l, c)
            .into_iter()
            .filter(|r| matches!(r.0, Part::SplitFx | Part::SplitSends | Part::Fader))
            .collect()
    };
    let before = split(&v, 4);
    let (mini, lufs) = heard();
    v.scope = Some(crate::ScopeSlot { mini, lufs });
    assert_eq!(split(&v, 4), before);
    assert_eq!(split(&v, 0), before);
    for fx_h in [0.0, 40.0, 100.0, 198.0, 300.0] {
        for sends_h in [0.0, 13.0, 39.0, 80.0] {
            (v.fx_h, v.sends_h) = (fx_h, sends_h);
            let mut rows = v.strip_rows(&l, 4);
            rows.sort_by(|a, b| a.1.total_cmp(&b.1));
            for w in rows.windows(2) {
                assert!(
                    w[0].1 + w[0].2 <= w[1].1 + 0.01,
                    "{fx_h} {sends_h} : {:?} sur {:?}",
                    w[0],
                    w[1]
                );
            }
        }
    }
    (v.fx_h, v.sends_h) = (crate::geo::FX_H, crate::geo::SENDS_H);
    b.shot(&mut v, &ses, &st, 48_000, "cote_6_scope");
    for k in [0, 1] {
        let (x, y) = center(&v, &ses, &th, Hit::Strip(4, Part::Scope(k)));
        let ev = Ev::Down {
            x,
            y,
            b: Button::Left,
            dbl: false,
            mods: Mods::default(),
        };
        assert_eq!(v.event(&ses, &st, &th, &ev), Some(Act::Scope));
    }
}
