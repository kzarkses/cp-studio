//! L'ecoute d'une autre piste, comme la maquette `SideChain.dc.html` : les
//! mini-appareils, le cable, le panneau, le menu d'ajout. Les planches
//! `cp_session_sc_*.png` reprennent ses vues, a ses couleurs.

use cp_fxc::house::{self, Kind};
use cp_gfx::Color;
use cp_ui::pop::{Glyph, KeyData, Pop, QuickData, QuickGroup, QuickItem};

use super::*;
use crate::ear::{self, Bar, Heard, KeySet};

/// Le theme de la maquette (celui de la machine de l'utilisateur).
pub(super) fn mock() -> Theme {
    Theme::reaper(1.0, &|k| {
        Some(match k {
            "genlist_bg" => (0x32, 0x32, 0x32),
            "genlist_fg" => (0xC8, 0xC8, 0xC8),
            "col_toolbar_text_on" => (0x1A, 0xBC, 0x98),
            "genlist_grid" => (0x26, 0x26, 0x26),
            "col_main_bg2" => (0x37, 0x37, 0x37),
            "col_main_text" => (0xA0, 0xA0, 0xA0),
            "col_main_text2" => (0x7B, 0x7B, 0x7B),
            _ => return None,
        })
    })
}

pub(super) fn ours(kind: Kind, vals: [f64; 3]) -> FxRow {
    let mut dials = dev::dials(kind, &|p| kind.norm_default(p));
    for (d, v) in dials.iter_mut().zip(vals) {
        d.v = v;
    }
    FxRow {
        name: dev::nick(kind).into(),
        on: true,
        kind: Some(kind),
        dials,
        ears: if cp_fxc::key::hears(kind) {
            Ears::House
        } else {
            Ears::None
        },
        ..FxRow::default()
    }
}

fn third(name: &str, ears: Ears) -> FxRow {
    FxRow {
        ears,
        ..FxRow::from((name, true))
    }
}

const KICK: Color = Color {
    r: 0xE0,
    g: 0x70,
    b: 0x5A,
    a: 255,
};

/// Les quatre pistes de la maquette : Kick, Bass, Keys, Hats.
pub(super) fn world(e: &mut Null) -> (Session, Vec<Strip>) {
    let mut s = Session::new();
    let t = |g: &str, n: &str, c| track(g, n, Input::Midi(-1), Some(c));
    s.set_tracks(
        e,
        vec![
            t("A", "Kick", (0xE0, 0x70, 0x5A)),
            t("B", "Bass", (0x5A, 0xA0, 0xE0)),
            t("C", "Keys", (0xA9, 0x85, 0xD8)),
            t("D", "Hats", (0xD6, 0xB3, 0x4C)),
        ],
    );
    s.sync_clock(e, 0, 0.0, 24000.0, 4.0, false);
    for (c, names) in [
        &["Beat", "Fill"][..],
        &["Low C", "Low 2", "Low 3"],
        &["Cm7 Ab"],
        &["Off", "Ride"],
    ]
    .iter()
    .enumerate()
    {
        for (k, n) in names.iter().enumerate() {
            let mut clip = Clip::midi(s.fresh_id(), 2.0, riff(8));
            clip.name = (*n).into();
            s.put(c, k, clip);
        }
    }
    for c in 0..4 {
        s.click(e, c, 0);
    }
    e.now = 48_000;
    s.tick(e);
    let strip = |fx: Vec<FxRow>| Strip {
        vol: 1.0,
        meter: [0.4, 0.3],
        input: "MIDI All".into(),
        midi_in: true,
        fx,
        ..Strip::default()
    };
    let mut comp = ours(Kind::Compressor, [0.72, 0.45, 0.35]);
    comp.key = Some(KeyRow {
        src: Some(0),
        name: "Kick".into(),
        color: KICK,
        what: "Volume".into(),
        amount: 0.7,
        text: "-21 dB".into(),
        listen: false,
        push: None,
        level: 0.6,
    });
    let mut filt = ours(Kind::Filter, [0.35, 0.4, 0.2]);
    filt.key = Some(KeyRow {
        src: Some(0),
        name: "Kick".into(),
        color: KICK,
        what: "Cutoff".into(),
        amount: 0.4,
        text: "+40%".into(),
        listen: false,
        push: Some((0, 0.4)),
        level: 0.3,
    });
    let mut strips = vec![
        strip(vec![ours(Kind::Distortion, [0.1, 0.62, 0.9])]),
        strip(vec![ours(Kind::Distortion, [0.2, 0.6, 0.7]), comp]),
        strip(vec![
            filt,
            ours(Kind::Reverb, [0.6, 0.5, 0.3]),
            ours(Kind::Chorus, [0.3, 0.5, 0.5]),
        ]),
        strip(vec![
            third("Pro-C 2", Ears::Pins),
            third("ValhallaRoom", Ears::None),
        ]),
    ];
    strips[0].sends = vec![SendRow {
        name: "Bass \u{00b7} Compressor".into(),
        vol: 1.0,
        key: Some((1, 1)),
        ..SendRow::default()
    }];
    strips[0].feeds = vec![1];
    (s, strips)
}

pub(super) fn bench(w: i32, h: i32) -> Bench {
    let mut b = Bench::new(w, h);
    b.th = mock();
    b
}

pub(super) fn ready(b: &mut Bench) -> (Null, Session, Vec<Strip>, View) {
    let mut e = Null { now: 0 };
    let (ses, strips) = world(&mut e);
    let mut v = View::new();
    b.draw(&mut v, &ses, &strips, 48_000);
    (e, ses, strips, v)
}

fn drag(v: &mut View, ses: &Session, st: &[Strip], th: &Theme, a: (f32, f32), b: (f32, f32)) {
    let m = Mods::default();
    v.event(ses, st, th, &down(a.0, a.1, Button::Left, m));
    v.event(ses, st, th, &mv(b.0, b.1, m));
}

/// Les vues de la maquette, a regarder.
#[test]
fn les_planches_de_la_maquette() {
    let mut b = bench(760, 660);
    let (_e, ses, strips, mut v) = ready(&mut b);
    let th = b.th.clone();
    b.shot(&mut v, &ses, &strips, 48_000, "sc_1_repos");
    // Le cable au-dessus d'un effet qui ecoute, d'une case vide.
    let from = center(&v, &ses, &th, Hit::Strip(2, Part::SendEmpty));
    let to = center(&v, &ses, &th, Hit::Strip(3, Part::Fx(0)));
    drag(&mut v, &ses, &strips, &th, from, to);
    b.shot(&mut v, &ses, &strips, 48_000, "sc_2_cable");
    let to = center(&v, &ses, &th, Hit::Strip(3, Part::FxEmpty));
    v.event(&ses, &strips, &th, &mv(to.0 + 20.0, to.1, Mods::default()));
    b.shot(&mut v, &ses, &strips, 48_000, "sc_3_case_vide");
    v.event(&ses, &strips, &th, &up(to.0 + 20.0, to.1));
    // Le panneau, avec ses recettes.
    let l = v.layout(&th, 760.0, 660.0);
    let (x, y, w, _) = v.dev_rect(&th, 1, 1).unwrap();
    let heard = kicks();
    let bar = Bar {
        heard: &heard,
        beats: 4.0,
        secs: 2.0,
        head: Some(0.4),
    };
    v.open_pop(Pop::key_panel(
        4,
        panel(
            "Compressor",
            ear::house_panel(Kind::Compressor, &key(1, 0.7), 0.0, &bar),
            true,
        ),
        x + w + 6.0 * l.s,
        x - 6.0 * l.s,
        y,
    ));
    v.pop_from = Some(Hit::Strip(1, Part::FxKey(1)));
    b.shot(&mut v, &ses, &strips, 48_000, "sc_4_panneau");
    // Un reglage pousse ; un tiers a deux entrees, a quatre ; un effet qui
    // n'ecoute encore rien : la liste des pistes seule.
    let f = ear::Follow {
        amount: -0.5,
        attack: ear::FOLLOW_ATT0,
        release: ear::FOLLOW_REL0,
        base: 0.8,
    };
    let names = ["Mix", "Decay", "Size", "Wet"].map(String::from).to_vec();
    for (name, d) in [
        (
            "filtre",
            panel(
                "Filter",
                ear::house_panel(Kind::Filter, &key(1, 0.4), 0.3, &bar),
                false,
            ),
        ),
        (
            "suit",
            panel(
                "ValhallaRoom",
                ear::follow_panel(names, Some(0), &f, &bar),
                false,
            ),
        ),
        (
            "tiers",
            panel("ReaComp", ear::pins_panel(0.7, "ReaComp"), false),
        ),
        (
            "rien",
            KeyData {
                from: "No track".into(),
                src: None,
                ..panel("Gate", KeyData::default(), false)
            },
        ),
    ] {
        v.open_pop(Pop::key_panel(1, d, x + w + 6.0 * l.s, x - 6.0 * l.s, y));
        b.shot(
            &mut v,
            &ses,
            &strips,
            48_000,
            &format!("sc_4_panneau_{name}"),
        );
    }
    // Le menu d'ajout.
    v.open_pop(Pop::shelf(1, catalogue(), 300.0, 160.0));
    b.shot(&mut v, &ses, &strips, 48_000, "sc_5_ajout");
}

/// Le panneau tel que le module le remplit : les vraies donnees (`ear`).
fn panel(to: &str, d: KeyData, recipes: bool) -> KeyData {
    KeyData {
        from: "Kick".into(),
        color: KICK,
        to: to.into(),
        recipes: if recipes { ear::recipes() } else { vec![] },
        recipe: recipes.then_some(0),
        froms: vec![
            ("Kick".into(), KICK),
            ("Keys".into(), cp_gfx::hex(0xA985D8)),
            ("Hats".into(), cp_gfx::hex(0xD6B34C)),
        ],
        src: Some(0),
        ..d
    }
}

fn key(target: usize, amount: f64) -> KeySet {
    KeySet {
        target,
        amount,
        attack: ear::ATT0,
        release: ear::REL0,
        ..KeySet::default()
    }
}

/// Une mesure ou un kick a sonne sur chaque temps, la tete au milieu.
fn kicks() -> Heard {
    let mut h = Heard::default();
    for i in 0..ear::BINS {
        let p = i as f64 / ear::BINS as f64;
        h.put(p, 0.4 * (-(p * 4.0).fract() * 12.0).exp() as f32);
    }
    h
}

fn catalogue() -> QuickData {
    let mut items: Vec<QuickItem> = Vec::new();
    let mut kinds: Vec<Kind> = house::ALL.to_vec();
    kinds.sort_by_key(|k| k.spec().cat as usize);
    for (i, k) in kinds.iter().enumerate() {
        let cat = k.spec().cat as usize;
        items.push(QuickItem {
            id: i as u32,
            name: dev::nick(*k).into(),
            tag: String::new(),
            fmt: String::new(),
            glyph: Glyph::FAMILIES[cat],
            ours: true,
            group: cat as u16,
            vendor: 0,
            fav: false,
            rolls: true,
            kinds: 7,
            hears: cp_fxc::key::hears(*k),
            hay: k.spec().title.to_lowercase(),
        });
    }
    for (i, (n, v, ears, fav)) in [
        ("Pro-C 2", "FabFilter", true, true),
        ("Saturn 2", "FabFilter", true, false),
        ("ValhallaRoom", "Valhalla DSP", false, false),
    ]
    .into_iter()
    .enumerate()
    {
        items.push(QuickItem {
            id: 100 + i as u32,
            name: n.into(),
            tag: v.into(),
            fmt: "VST3".into(),
            glyph: Glyph::Plug,
            ours: false,
            group: 0,
            vendor: 0,
            fav,
            rolls: true,
            kinds: 7,
            hears: ears,
            hay: n.to_lowercase(),
        });
    }
    QuickData {
        items,
        ours: house::Cat::ALL
            .iter()
            .map(|c| QuickGroup {
                label: c.label().into(),
                glyph: Glyph::FAMILIES[*c as usize],
            })
            .collect(),
        types: vec![QuickGroup {
            label: "Dynamics".into(),
            glyph: Glyph::Dynamics,
        }],
        ..QuickData::default()
    }
}

/// Tout ce qui se touche dans une tranche tient dans sa colonne, rien ne se
/// recouvre, « + » est toujours la, quelle que soit la hauteur.
#[test]
fn chaque_hauteur_garde_sa_place() {
    let mut b = bench(760, 900);
    let (_e, ses, mut strips, mut v) = ready(&mut b);
    // Dix effets, dont des ecoutes.
    let many: Vec<FxRow> = (0..10)
        .map(|k| {
            let mut f = strips[1].fx[1].clone();
            if k % 3 == 0 {
                f.key = None;
            }
            f
        })
        .collect();
    strips[3].fx = many;
    let th = b.th.clone();
    for mixer in [60.0, 120.0, 200.0, 300.0, 410.0, 700.0] {
        for fx_h in [0.0, 18.0, 45.0, 90.0, 198.0, 400.0, 700.0] {
            for sends in [0.0, 18.0, 39.0, 90.0] {
                (v.mixer_h, v.fx_h, v.sends_h) = (mixer, fx_h, sends);
                b.draw(&mut v, &ses, &strips, 0);
                let l = v.layout(&th, 760.0, 900.0);
                for (c, st) in strips.iter().enumerate() {
                    let rows = v.strip_rows(&l, c);
                    let mut end = 0.0;
                    for (p, y, h) in &rows {
                        assert!(*y >= end - 0.5, "{p:?} a {y} sur {end} ({mixer} {fx_h})");
                        assert!(*h >= 0.0, "{p:?} {h}");
                        end = y + h;
                    }
                    let fx_px = rows
                        .iter()
                        .find(|r| r.0 == Part::SplitFx)
                        .map_or(0.0, |r| r.1 - 24.0);
                    let plus = rows.iter().any(|r| r.0 == Part::FxEmpty);
                    assert_eq!(plus, fx_px >= 18.0, "« + » ({mixer} {fx_h} {fx_px})");
                    // Ce qui n'est pas montre est annonce, si une ligne tient.
                    let shown = rows.iter().filter(|r| matches!(r.0, Part::Fx(_))).count();
                    if shown < st.fx.len() && fx_px >= 40.0 {
                        assert!(
                            rows.iter().any(|r| r.0 == Part::FxMore),
                            "{shown} sans « + N » ({fx_px})"
                        );
                    }
                }
            }
        }
    }
}

/// La place manque : les premiers se plient, le dernier ouvert a la main
/// reste ouvert.
#[test]
fn les_appareils_se_plient_quand_la_place_manque() {
    let mut b = bench(760, 660);
    let (_e, ses, strips, mut v) = ready(&mut b);
    let th = b.th.clone();
    let m = Mods::default();
    let open = |v: &View, k: usize| v.dev_rect(&th, 2, k).unwrap().3 > 45.0;
    // Trois appareils dans 198 px : le premier se plie ; pas le Filter, il
    // ecoute une autre piste (l'arc de son bouton se voit).
    assert_eq!([0, 1, 2].map(|k| open(&v, k)), [true, false, true]);
    // Un clic sur son signe : il s'ouvre, un autre lui fait la place.
    let (x, y) = center(&v, &ses, &th, Hit::Strip(2, Part::FxFold(1)));
    v.event(&ses, &strips, &th, &down(x, y, Button::Left, m));
    assert_eq!(
        v.event(&ses, &strips, &th, &up(x, y)),
        Some(Act::FxFold {
            col: 2,
            fx: 1,
            fold: false
        })
    );
    assert_eq!([0, 1, 2].map(|k| open(&v, k)), [true, true, false]);
    // Encore : il se plie, et le module le garde.
    v.event(&ses, &strips, &th, &down(x, y, Button::Left, m));
    assert_eq!(
        v.event(&ses, &strips, &th, &up(x, y)),
        Some(Act::FxFold {
            col: 2,
            fx: 1,
            fold: true
        })
    );
    // Une tranche haute les ouvre tous.
    (v.mixer_h, v.fx_h) = (560.0, 300.0);
    let mut b = bench(760, 900);
    b.draw(&mut v, &ses, &strips, 0);
    assert_eq!([0, 1, 2].map(|k| open(&v, k)), [true, true, true]);
}

/// Un bouton : relatif, sans saut, fin avec Shift, le defaut au double-clic,
/// un cran a la molette ; Ctrl et Alt restent a l'effet.
#[test]
fn un_bouton_se_tourne_sur_place() {
    let mut b = bench(760, 660);
    let (_e, ses, strips, mut v) = ready(&mut b);
    let th = b.th.clone();
    let m = Mods::default();
    let (x, y) = center(&v, &ses, &th, Hit::Strip(1, Part::FxDial(1, 0)));
    let (x, y) = (x + 8.0, y + 10.0);
    // Un clic seul n'ecrit rien.
    v.event(&ses, &strips, &th, &down(x, y, Button::Left, m));
    assert_eq!(v.event(&ses, &strips, &th, &up(x, y)), None);
    let at = |a: Option<Act>| match a {
        Some(Act::FxKnob {
            col: 1,
            fx: 1,
            p: 0,
            v,
            done,
        }) => (v, done),
        a => panic!("{a:?}"),
    };
    v.event(&ses, &strips, &th, &down(x, y, Button::Left, m));
    assert_eq!(v.event(&ses, &strips, &th, &mv(x, y + 4.0, m)), None);
    let (a, done) = at(v.event(&ses, &strips, &th, &mv(x, y + 18.0, m)));
    assert!((a - 0.62).abs() < 1e-9 && !done, "{a}");
    b.shot(&mut v, &ses, &strips, 48_000, "sc_6_valeur");
    let (a, _) = at(v.event(&ses, &strips, &th, &mv(x, y + 32.0, SHIFT)));
    assert!((a - 0.61).abs() < 1e-9, "{a}");
    assert_eq!(at(v.event(&ses, &strips, &th, &up(x, y + 32.0))), (a, true));
    let (d, done) = at(v.event(&ses, &strips, &th, &dbl(x, y)));
    assert!((d - Kind::Compressor.norm_default(0)).abs() < 1e-9 && done);
    let w = |mods| Ev::Wheel {
        x,
        y,
        dx: 0.0,
        dy: 1.0,
        mods,
    };
    assert!((at(v.event(&ses, &strips, &th, &w(m))).0 - 0.74).abs() < 1e-9);
    assert!((at(v.event(&ses, &strips, &th, &w(SHIFT))).0 - 0.722).abs() < 1e-9);
    assert_eq!(
        v.event(&ses, &strips, &th, &down(x, y, Button::Left, ALT)),
        Some(Act::FxRemove { col: 1, fx: 1 })
    );
    v.event(&ses, &strips, &th, &down(x, y, Button::Left, CTRL));
    assert_eq!(
        v.event(&ses, &strips, &th, &up_m(x, y, CTRL)),
        Some(Act::FxBypass { col: 1, fx: 1 })
    );
}

/// La ligne d'une ecoute : un clic son panneau, tirer combien, Alt+clic la
/// retirer ; l'oreille ouvre le meme panneau.
#[test]
fn la_ligne_d_une_ecoute() {
    let mut b = bench(760, 660);
    let (_e, ses, strips, mut v) = ready(&mut b);
    let th = b.th.clone();
    let m = Mods::default();
    let (x, y) = center(&v, &ses, &th, Hit::Strip(1, Part::FxKey(1)));
    v.event(&ses, &strips, &th, &down(x, y, Button::Left, m));
    assert_eq!(
        v.event(&ses, &strips, &th, &up(x, y)),
        Some(Act::KeyOpen { col: 1, fx: 1 })
    );
    v.event(&ses, &strips, &th, &down(x, y, Button::Left, m));
    v.event(&ses, &strips, &th, &mv(x + 6.0, y, m));
    match v.event(&ses, &strips, &th, &mv(x + 20.0, y, m)) {
        Some(Act::KeyAmount {
            col: 1,
            fx: 1,
            v,
            done: false,
        }) => assert!((v - 0.9).abs() < 1e-9, "{v}"),
        a => panic!("{a:?}"),
    }
    assert!(matches!(
        v.event(&ses, &strips, &th, &up(x + 20.0, y)),
        Some(Act::KeyAmount { done: true, .. })
    ));
    assert_eq!(
        v.event(&ses, &strips, &th, &down(x, y, Button::Left, ALT)),
        Some(Act::KeyRemove { col: 1, fx: 1 })
    );
    let (x, y) = center(&v, &ses, &th, Hit::Strip(3, Part::FxEar(0)));
    v.event(&ses, &strips, &th, &down(x, y, Button::Left, m));
    assert_eq!(
        v.event(&ses, &strips, &th, &up(x, y)),
        Some(Act::KeyOpen { col: 3, fx: 0 })
    );
    // Un effet qui n'ecoute pas n'a pas d'oreille.
    let (rx, ry, rw, _) = v.dev_rect(&th, 3, 1).unwrap();
    assert_eq!(
        v.hit(&ses, &th, rx + rw - 5.0, ry + 8.0),
        Hit::Strip(3, Part::Fx(1))
    );
    for p in [
        Part::FxKey(1),
        Part::FxEar(1),
        Part::FxFold(1),
        Part::FxDial(1, 2),
    ] {
        let t = v.label(&ses, &strips, Hit::Strip(1, p)).unwrap();
        assert!(!t.contains("  "), "{t}");
    }
}

/// Le cable : un effet qui ecoute, un de ses boutons, une case vide, une
/// piste, et « No loop ».
#[test]
fn ou_le_cable_arrive() {
    let mut b = bench(760, 660);
    let (_e, ses, strips, mut v) = ready(&mut b);
    let th = b.th.clone();
    let from = center(&v, &ses, &th, Hit::Strip(3, Part::SendEmpty));
    let mut land = |part: Hit, want: Option<Act>, says: &str| {
        let to = center(&v, &ses, &th, part);
        drag(&mut v, &ses, &strips, &th, from, to);
        assert_eq!(
            v.route_label(&ses, &th, &strips, 3, to.0, to.1),
            says,
            "{part:?}"
        );
        let got = v.event(&ses, &strips, &th, &up(to.0, to.1));
        match want {
            Some(w) => assert_eq!(got, Some(w), "{part:?}"),
            None => assert!(matches!(got, Some(Act::Hint(_))), "{part:?} {got:?}"),
        }
    };
    let on = |dest, fx, param| {
        Some(Act::Sidechain {
            col: 3,
            dest,
            fx,
            param,
        })
    };
    // Sur l'effet : sa premiere cible.
    land(
        Hit::Strip(1, Part::Fx(1)),
        on(1, 1, None),
        "Hats \u{2192} Compressor: Volume",
    );
    // Pile sur un bouton que la cle bouge : lui ; sur un autre : la premiere
    // cible.
    land(
        Hit::Strip(1, Part::FxDial(0, 1)),
        on(1, 0, Some(3)),
        "Hats \u{2192} Distortion: Tone",
    );
    land(
        Hit::Strip(1, Part::FxDial(1, 1)),
        on(1, 1, None),
        "Hats \u{2192} Compressor: Volume",
    );
    // Une case vide ; un effet qui n'ecoute pas ; l'en-tete.
    land(
        Hit::Strip(1, Part::FxEmpty),
        Some(Act::SidechainNew { col: 3, dest: 1 }),
        "Hats \u{2192} new effect",
    );
    land(
        Hit::Strip(2, Part::Fx(2)),
        Some(Act::SendTo { col: 3, dest: 2 }),
        "Hats \u{2192} Keys",
    );
    land(
        Hit::Header(0),
        Some(Act::SendTo { col: 3, dest: 0 }),
        "Hats \u{2192} Kick",
    );
    // Kick alimente deja Bass : de Bass vers Kick, ca tournerait en rond.
    let from = center(&v, &ses, &th, Hit::Strip(1, Part::Out));
    let to = center(&v, &ses, &th, Hit::Strip(0, Part::Fx(0)));
    drag(&mut v, &ses, &strips, &th, from, to);
    assert_eq!(
        v.route_target(&ses, &th, 1, to.0, to.1),
        Some(Land::Loop { dest: 0 })
    );
    assert_eq!(v.route_label(&ses, &th, &strips, 1, to.0, to.1), "No loop");
    b.shot(&mut v, &ses, &strips, 48_000, "sc_7_no_loop");
    assert!(matches!(
        v.event(&ses, &strips, &th, &up(to.0, to.1)),
        Some(Act::Hint(_))
    ));
}

/// Des colonnes etroites, puis larges : les noms cedent, les boutons aussi.
#[test]
fn les_colonnes_etroites_et_larges() {
    let mut b = bench(760, 660);
    let (_e, ses, strips, mut v) = ready(&mut b);
    v.col_w = 64.0;
    b.shot(&mut v, &ses, &strips, 48_000, "sc_8_etroit");
    let th = b.th.clone();
    let l = v.layout(&th, 760.0, 660.0);
    for (c, st) in strips.iter().enumerate() {
        for x in 0..64 {
            for y in 0..(l.mixer_h as i32) {
                // Rien ne sort des effets et des boutons qui existent.
                if let Hit::Strip(_, Part::FxDial(k, j)) = v.strip_hit(&l, c, x as f32, y as f32) {
                    assert!(j < 2 && j < st.fx[k].dials.len());
                }
            }
        }
    }
    v.col_w = 170.0;
    b.shot(&mut v, &ses, &strips, 48_000, "sc_9_large");
}

/// On n'entend que ce que l'effet ecoute : l'oreille s'allume dans la tranche
/// et dans le panneau. Et un volume a l'envers, qui attend le coup.
#[test]
fn l_oreille_se_voit_de_la_tranche() {
    let mut b = bench(760, 660);
    let (_e, ses, mut strips, mut v) = ready(&mut b);
    let th = b.th.clone();
    let (x, y, w, _) = v.dev_rect(&th, 1, 1).unwrap();
    let l = v.layout(&th, 760.0, 660.0);
    b.draw(&mut v, &ses, &strips, 48_000);
    let was = b.s.px.clone();
    if let Some(q) = strips[1].fx[1].key.as_mut() {
        q.listen = true;
    }
    v.set_strips(&strips);
    v.mark();
    b.draw(&mut v, &ses, &strips, 48_000);
    // Seule l'oreille change : en haut a droite de l'effet.
    let mut n = 0;
    for (i, (p, q)) in was.iter().zip(&b.s.px).enumerate() {
        if p != q {
            let (px, py) = ((i % 760) as f32, (i / 760) as f32);
            assert!(px >= x + w - 24.0 * l.s && px <= x + w, "{px} {py}");
            assert!(py >= y && py <= y + 24.0 * l.s, "{px} {py}");
            n += 1;
        }
    }
    assert!(n > 60, "{n}");
    let heard = kicks();
    let bar = Bar {
        heard: &heard,
        beats: 4.0,
        secs: 2.0,
        head: Some(0.4),
    };
    let mut set = key(1, -0.7);
    set.listen = true;
    v.open_pop(Pop::key_panel(
        4,
        panel(
            "Compressor",
            ear::house_panel(Kind::Compressor, &set, 0.0, &bar),
            false,
        ),
        x + w + 6.0 * l.s,
        x - 6.0 * l.s,
        y,
    ));
    v.pop_from = Some(Hit::Strip(1, Part::FxKey(1)));
    b.shot(&mut v, &ses, &strips, 48_000, "sc_10_oreille");
}

/// L'infobulle d'un panneau ouvert, et plus rien quand on le quitte.
#[test]
fn le_panneau_dit_ce_que_fait_chaque_chose() {
    let mut b = bench(760, 660);
    let (_e, ses, strips, mut v) = ready(&mut b);
    let th = b.th.clone();
    let heard = Heard::default();
    let bar = Bar {
        heard: &heard,
        beats: 4.0,
        secs: 2.0,
        head: None,
    };
    let d = ear::house_panel(Kind::Compressor, &key(1, 0.7), 0.0, &bar);
    v.open_pop(Pop::key_panel(
        4,
        panel("Compressor", d, true),
        300.0,
        200.0,
        40.0,
    ));
    b.draw(&mut v, &ses, &strips, 0);
    let mut seen = std::collections::BTreeSet::new();
    for y in (40..400).step_by(6) {
        for x in (300..590).step_by(6) {
            v.event(&ses, &strips, &th, &mv(x as f32, y as f32, Mods::default()));
            let tip = v.label(&ses, &strips, v.hover);
            assert_eq!(tip.is_some(), matches!(v.hover, Hit::Pop(_)));
            seen.extend(tip);
        }
    }
    let has = |w: &str| seen.iter().any(|t| t.contains(w));
    assert!(has("Duck:") && has("Space:"), "{seen:?}");
    // Le dessin, l'oreille, retirer, les bandes : chacun son texte.
    assert!(seen.len() >= 9, "{seen:?}");
    v.event(&ses, &strips, &th, &mv(700.0, 600.0, Mods::default()));
    assert_eq!(v.hover, Hit::None);
}
