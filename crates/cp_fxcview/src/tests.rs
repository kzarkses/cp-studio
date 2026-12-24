//! La vue hors de REAPER : les vraies polices (GDI), des gestes, et des
//! planches PNG dans `%TEMP%` (cp_fxc_*.png).

use std::collections::BTreeMap;

use cp_fxc::links::{Chain, ChainFx, Ctx, plan};
use cp_fxc::model::{PState, Track, pkey};
use cp_fxc::roll::Settings;
use cp_fxc::rollkind::RollSets;
use cp_fxc::slots::fx_kind;
use cp_gfx::text::TextCache;
use cp_gfx::{Canvas, Scratch, Surface, png};
use cp_sys::font::GdiGlyphs;
use cp_ui::{Button, Ev, IconCache, Mods, Theme};

use super::*;
use crate::panels::SRC;
use cp_ui::Icon;

mod amp;
mod ampsrc;
mod axis;
mod bank;
mod big;
mod chord;
mod chordpad;
mod device;
mod fxpopup;
mod kinds;
mod modpop;
mod osc;
mod patch;
mod roll;
mod seqpats;
mod solo;
mod topbar;

struct Bench {
    s: Surface,
    k: Scratch,
    t: TextCache,
    icons: IconCache,
    th: Theme,
}

impl Bench {
    fn new(w: i32, h: i32) -> Bench {
        Bench {
            s: Surface::new(w, h),
            k: Scratch::default(),
            t: TextCache::new(Box::new(GdiGlyphs::new(&["Segoe UI", "Consolas"]))),
            icons: IconCache::default(),
            th: Theme::dark(1.0),
        }
    }
    fn shot(&mut self, v: &mut View, d: &Data, name: &str) {
        self.render(v, d);
        let p = std::env::temp_dir().join(format!("cp_fxc_{name}.png"));
        std::fs::write(&p, png::encode(&self.s)).unwrap();
    }
    fn render(&mut self, v: &mut View, d: &Data) {
        let (w, h) = (self.s.w as f32, self.s.h as f32);
        v.layout(d, &self.th, w, h);
        v.layout_pop(&self.th, &mut self.t);
        let mut cv = Canvas::new(&mut self.s, &mut self.k);
        v.draw(&mut cv, &mut self.t, &mut self.icons, &self.th);
    }
}

#[derive(Clone)]
struct World {
    t: Track,
    fx: Vec<FxRow>,
    seq: Js,
    roll: RollSets,
    src: BTreeMap<i32, f64>,
    /// Les tetes de lecture des formes.
    heads: BTreeMap<i32, f64>,
    /// Les modulateurs de la piste (et les globaux).
    mods: Vec<ModRow>,
}

/// Une forme de la piste (ou un global, `id` non nul) pour les tests.
fn shape_row(id: u32, name: &str, slot: Option<i32>, s: cp_shape::Shape) -> ModRow {
    ModRow {
        id,
        name: name.into(),
        color: slot.map_or(2, |s| ((s - 301).rem_euclid(8)) as u8),
        slot,
        shape: Some(s),
        on: true,
        follow_amp: None,
    }
}

fn world() -> World {
    let mut t = Track::default();
    let mut fx = Vec::new();
    for (g, name, n) in [
        ("{A}", "Pro-Q 3", 12),
        ("{B}", "Valhalla Delay", 9),
        ("{C}", "Reverb", 6),
    ] {
        let params = (0..n)
            .map(|i| ParamRow {
                key: pkey(g, i),
                index: i,
                name: format!("Param {i}"),
                live: 0.3 + 0.05 * i as f64,
                text: format!("{:.1} dB", i as f64 * 1.5),
                steps: 0,
            })
            .collect();
        fx.push(FxRow {
            guid: g.into(),
            name: name.into(),
            enabled: g != "{B}",
            detached: g == "{C}",
            pin: crate::Pin::No,
            params,
            hidden: if g == "{A}" { 2080 } else { 0 },
            house: false,
            format: "VST3".into(),
            meters: Vec::new(),
            spec: None,
            tile: None,
            marks: None,
        });
    }
    t.params.insert(
        pkey("{A}", 1),
        PState {
            sel: true,
            base: 0.4,
            range: 0.6,
            x: true,
            y: false,
            ..PState::default()
        },
    );
    let mut ps = PState {
        sel: true,
        base: 0.6,
        range: 0.3,
        x: false,
        y: false,
        ..PState::default()
    };
    ps.add_source(302).unwrap();
    ps.add_source(211).unwrap();
    ps.srcs[1].depth = -0.4;
    t.params.insert(pkey("{A}", 3), ps);
    t.pad.x = 0.7;
    t.pad.y = 0.35;
    t.pad.zone = [0.1, 0.9, 0.2, 0.8];
    t.macro_names[0] = "Cutoff".into();
    let mut seq = Js {
        raw: vec![0.0; 256],
        norm: vec![0.5; 256],
        enabled: true,
    };
    seq.raw[0] = 1.0;
    seq.raw[230] = 1.0;
    seq.raw[249] = -1.0;
    for l in 0..9 {
        let b = panels::lane_base(l);
        seq.raw[b + 16] = 16.0;
        for k in 0..16 {
            seq.raw[b + k] = match l {
                0 => (k % 3 != 0) as i32 as f64,
                1 => (k as f64 % 8.0) - 2.0,
                3 => 100.0,
                4 => 50.0,
                5 => 100.0,
                7 | 8 => k as f64 / 15.0,
                _ => 0.0,
            };
        }
    }
    seq.raw[220] = 5.0;
    use cp_shape::Preset;
    let mut env = Preset::Adsr.shape();
    env.ms = 900.0;
    let mut mods = vec![
        shape_row(0, "LFO 1", Some(301), Preset::Sine.shape()),
        shape_row(0, "LFO 2", Some(302), Preset::Triangle.shape()),
        shape_row(0, "Steps 3", Some(303), Preset::ShSteps.shape()),
        shape_row(0, "ENV 1", Some(304), env),
    ];
    mods[3].follow_amp = Some(true);
    for s in [231, 233] {
        mods.push(ModRow {
            id: 0,
            name: cp_fxc::mods::default_name(s),
            color: (s - 231) as u8,
            slot: Some(s),
            shape: None,
            on: true,
            follow_amp: None,
        });
    }
    let heads: BTreeMap<i32, f64> = [(301, 0.3), (302, 0.55), (303, 0.7), (304, 0.2)].into();
    World {
        t,
        fx,
        seq,
        roll: Settings::default().into(),
        src: BTreeMap::new(),
        heads,
        mods,
    }
}

fn chain() -> Chain {
    Chain {
        fx: vec![
            ChainFx {
                guid: "{A}".into(),
                name: "VST3: Pro-Q 3".into(),
                kind: Some(fx_kind("VST3: Pro-Q 3")),
                nparams: 12,
            },
            ChainFx {
                guid: "{BR}".into(),
                name: "JS: FX Constellation Bridge".into(),
                kind: Some(fx_kind("JS: FX Constellation Bridge")),
                nparams: 35,
            },
        ],
    }
}

fn data<'a>(w: &'a World, p: &'a cp_fxc::links::Plan) -> Data<'a> {
    Data {
        track: Some("Synth lead"),
        blank: None,
        track_num: 3,
        track_color: Some(cp_gfx::hex(0x4C8DD6)),
        away: None,
        track_guid: "{TRACK}",
        peak: None,
        locked: true,
        t: &w.t,
        fx: &w.fx,
        inner: &[],
        plan: p,
        bridge: true,
        engine_runs: false,
        heads: &w.heads,
        seq: Some(&w.seq),
        source: None,
        source_samples: ["", "", ""],
        source_waves: [&[], &[], &[]],
        macros: [0.2, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0],
        preset: "Big one",
        modified: true,
        snapshot_label: "Snapshot2".into(),
        has_preset: true,
        morph: None,
        roll: &w.roll,
        links: 3,
        led: w.t.params.values().filter(|p| p.led()).count(),
        src: &w.src,
        msg: None,
        kb_note: None,
        guids: Guids::default(),
        capture: 2,
        mods: &w.mods,
        amp: AmpData::default(),
        hist: None,
        batch: (None, 0),
        chords: Default::default(),
    }
}

/// Une vue en grande taille (les bancs font 1500 px), l'onglet des effets
/// devant (en grand, la Source est devant par defaut).
fn fx_view() -> View {
    let mut v = View::new();
    v.layout_class = 2;
    v.layout = v.layouts[2].clone();
    v.show_panel("fx");
    v
}

fn none() -> Mods {
    Mods::default()
}

fn down(x: f32, y: f32, b: Button, mods: Mods) -> Ev {
    Ev::Down {
        x,
        y,
        b,
        dbl: false,
        mods,
    }
}

fn up(x: f32, y: f32, b: Button, mods: Mods) -> Ev {
    Ev::Up { x, y, b, mods }
}

fn mv(x: f32, y: f32, mods: Mods) -> Ev {
    Ev::Move { x, y, mods }
}

fn rect(v: &View, c: &Ctl) -> R {
    v.items().iter().rev().find(|i| &i.ctl == c).unwrap().r
}

#[test]
fn the_three_tabs_draw() {
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = data(&w, &p);
    let mut b = Bench::new(1500, 820);
    let mut v = fx_view();
    b.shot(&mut v, &d, "params");
    v.show_panel("source");
    b.shot(&mut v, &d, "source");
    v.show_panel("seq");
    v.kb_open = true;
    b.shot(&mut v, &d, "seq");
    v.show_panel("fx");
    v.sel_slot = 303;
    b.shot(&mut v, &d, "step");
    v.sel_slot = 304;
    b.shot(&mut v, &d, "env");
    let mut small = Bench::new(820, 640);
    small.shot(&mut v, &d, "narrow");
}

/// Tout entier dans sa zone qui defile.
fn whole(v: &View, z: u8, r: R) -> bool {
    let zone = v.items().iter().find(|c| c.look == Look::Clip(z));
    zone.is_none_or(|c| r.y >= c.r.y && r.bottom() <= c.r.bottom())
}

#[test]
fn every_control_is_where_it_is_drawn() {
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = data(&w, &p);
    let th = Theme::dark(1.0);
    let mut v = fx_view();
    v.layout(&d, &th, 1500.0, 820.0);
    for it in v
        .items()
        .iter()
        .filter(|i| i.ctl != Ctl::None && i.r.w > 4.0 && i.r.h > 4.0)
    {
        let (x, y) = (it.r.cx(), it.r.cy());
        if !(0.0..1500.0).contains(&x) || !(0.0..820.0).contains(&y) {
            continue;
        }
        // Une case a moitie sortie de sa zone qui defile : son centre est
        // coupe.
        let clipped = it.clip.is_some_and(|z| {
            v.items()
                .iter()
                .find(|c| c.look == Look::Clip(z))
                .is_some_and(|c| !c.r.has(x, y))
        });
        if clipped {
            continue;
        }
        let got = v.hit(x, y);
        // Au ras de sa zone qui defile, a moitie sortie : la poignee entre
        // deux panneaux y mord.
        if matches!(got, Ctl::LSeam(_)) && it.clip.is_some_and(|z| !whole(&v, z, it.r)) {
            continue;
        }
        // Une pastille posee sur un bouton l'emporte : elle est dessinee
        // par-dessus. L'en-tete d'un effet porte son nom (meme controle).
        if got != it.ctl
            && !matches!(
                got,
                Ctl::MacroDot(_)
                    | Ctl::TileDot(_)
                    | Ctl::HeadDot(_)
                    | Ctl::AxisDot(_)
                    | Ctl::DockHandle
            )
            && !matches!(it.ctl, Ctl::FxHead(_) | Ctl::FxList)
        {
            panic!("{:?} at ({x}, {y}) gives {got:?}", it.ctl);
        }
    }
}

/// Ancree, la WorkStation porte ses onglets au pied, chacun sa croix : la
/// croix ferme au lacher (pas a l'appui, pas lachee ailleurs), le bouton du
/// milieu sur un onglet aussi (sans faire defiler), le corps garde le
/// glisser et le changement de vue, le clic droit le menu de la vue.
#[test]
fn les_onglets_et_leur_croix() {
    use cp_ui::handle::close_rect;
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = data(&w, &p);
    let mut b = Bench::new(1500, 820);
    let mut v = fx_view();
    v.dock.shown = true;
    v.dock.names = vec!["WorkStation".into(), "Session".into()];
    v.layout(&d, &b.th, 1500.0, 820.0);
    let rs = v.dock.rects(1500.0, 820.0, 1.0);
    let mid = |r: (f32, f32, f32, f32)| (r.0 + r.2 * 0.5, r.1 + r.3 * 0.5);
    let (c0, c1) = (mid(close_rect(rs[0], 1.0)), mid(close_rect(rs[1], 1.0)));
    assert_eq!(v.hit(c0.0, c0.1), Ctl::DockHandle);
    assert_eq!(v.tab_pointer(c0.0, c0.1), cp_ui::Pointer::Arrow);
    assert_eq!(v.tab_pointer(rs[0].0 + 4.0, c0.1), cp_ui::Pointer::ItemMove);
    // La croix de l'autre onglet, survolee puis appuyee : rien encore.
    v.event(&mv(c1.0, c1.1, none()));
    assert_eq!(v.event(&down(c1.0, c1.1, Button::Left, none())), None);
    b.shot(&mut v, &d, "onglets_croix");
    assert_eq!(
        v.event(&up(c1.0, c1.1, Button::Left, none())),
        Some(Act::DockClose(1))
    );
    // Lachee hors de la croix : rien.
    v.event(&down(c0.0, c0.1, Button::Left, none()));
    assert_eq!(
        v.event(&up(rs[0].0 + 4.0, c0.1, Button::Left, none())),
        None
    );
    // Sa propre croix.
    v.event(&down(c0.0, c0.1, Button::Left, none()));
    assert_eq!(
        v.event(&up(c0.0, c0.1, Button::Left, none())),
        Some(Act::DockClose(0))
    );
    // Le milieu : ferme l'onglet sous lui, la main ne part pas.
    let b1 = (rs[1].0 + 6.0, c1.1);
    assert_eq!(v.event(&down(b1.0, b1.1, Button::Middle, none())), None);
    assert!(v.hand.is_none());
    assert_eq!(
        v.event(&up(b1.0 + 4.0, b1.1, Button::Middle, none())),
        Some(Act::DockClose(1))
    );
    // Le corps : changer de vue (l'autre), le glisser (le sien).
    assert_eq!(
        v.event(&down(b1.0, b1.1, Button::Left, none())),
        Some(Act::DockSwitch(1))
    );
    v.event(&up(b1.0, b1.1, Button::Left, none()));
    let b0 = (rs[0].0 + 6.0, c0.1);
    assert_eq!(v.event(&down(b0.0, b0.1, Button::Left, none())), None);
    assert_eq!(
        v.event(&mv(b0.0 + 20.0, b0.1 - 20.0, none())),
        Some(Act::DockGrab)
    );
    v.event(&up(b0.0 + 20.0, b0.1 - 20.0, Button::Left, none()));
    // Le clic droit : le menu de la vue.
    assert_eq!(
        v.event(&down(c0.0, c0.1, Button::Right, none())),
        Some(Act::ViewMenu(c0.0, c0.1))
    );
}

#[test]
fn gestures_become_acts() {
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = data(&w, &p);
    let th = Theme::dark(1.0);
    let mut v = fx_view();
    v.layout(&d, &th, 1500.0, 820.0);
    // ROLL : un clic.
    let r = rect(&v, &Ctl::Roll);
    assert_eq!(v.event(&down(r.cx(), r.cy(), Button::Left, none())), None);
    assert!(matches!(
        v.event(&up(r.cx(), r.cy(), Button::Left, none())),
        Some(Act::Click(Ctl::Roll, _))
    ));
    // Le pad : appuyer, tirer, lacher (y vers le haut).
    let r = rect(&v, &Ctl::Pad);
    let a = v.event(&down(
        r.x + r.w * 0.25,
        r.y + r.h * 0.25,
        Button::Left,
        none(),
    ));
    assert!(
        matches!(a, Some(Act::PadPress(x, y)) if (x - 0.25).abs() < 0.01 && (y - 0.75).abs() < 0.01),
        "{a:?}"
    );
    assert!(matches!(
        v.event(&mv(r.cx(), r.cy(), none())),
        Some(Act::PadDrag(..))
    ));
    assert_eq!(
        v.event(&up(r.cx(), r.cy(), Button::Left, none())),
        Some(Act::PadRelease)
    );
    // Un bouton de parametre : glisser vers le haut = la base monte.
    let k = Ctl::Knob(pkey("{A}", 1));
    let r = rect(&v, &k);
    v.event(&down(r.cx(), r.cy(), Button::Left, none()));
    let a = v.event(&mv(r.cx(), r.cy() - 50.0, none()));
    assert!(
        matches!(a, Some(Act::Value(ref c, x)) if c == &k && (x - 0.6).abs() < 1e-6),
        "{a:?}"
    );
    assert_eq!(
        v.event(&up(r.cx(), r.cy() - 50.0, Button::Left, none())),
        Some(Act::End(k.clone()))
    );
    // Alt + glisser : la profondeur (0.6 au depart, 25 px vers le bas).
    let alt = Mods {
        alt: true,
        ..Mods::default()
    };
    v.event(&down(r.cx(), r.cy(), Button::Left, alt));
    let a = v.event(&mv(r.cx(), r.cy() + 25.0, alt));
    assert!(
        matches!(a, Some(Act::Depth(_, x)) if (x - 0.5).abs() < 1e-6),
        "{a:?}"
    );
    v.event(&up(r.cx(), r.cy() + 25.0, Button::Left, alt));
    // Une pastille de source tiree sur ce bouton.
    let dot = rect(&v, &Ctl::TileDot(301));
    v.event(&down(dot.cx(), dot.cy(), Button::Left, none()));
    v.event(&mv(r.cx(), r.cy(), none()));
    assert!(v.carrying());
    let a = v.event(&up(r.cx(), r.cy(), Button::Left, none()));
    assert_eq!(a, Some(Act::Drop(301, k)));
    // Une zone tiree au clic droit sur le pad.
    let r = rect(&v, &Ctl::Pad);
    v.event(&down(
        r.x + r.w * 0.2,
        r.y + r.h * 0.2,
        Button::Right,
        none(),
    ));
    v.event(&mv(r.x + r.w * 0.6, r.y + r.h * 0.7, none()));
    let a = v.event(&up(r.x + r.w * 0.6, r.y + r.h * 0.7, Button::Right, none()));
    assert!(
        matches!(a, Some(Act::Zone(z)) if (z[0] - 0.2).abs() < 0.01 && (z[1] - 0.6).abs() < 0.01 && (z[2] - 0.3).abs() < 0.01 && (z[3] - 0.8).abs() < 0.01),
        "{a:?}"
    );
}

#[test]
fn painting_fills_skipped_steps_and_bool_lanes_toggle() {
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = data(&w, &p);
    let th = Theme::dark(1.0);
    let mut v = fx_view();
    v.show_panel("seq");
    v.layout(&d, &th, 1500.0, 820.0);
    // Une voie a interrupteurs : le premier pas touche pose son inverse,
    // et toute la peinture pose cette valeur.
    let lane = Ctl::SeqLane(0);
    let r = rect(&v, &lane);
    let cw = r.w / 16.0;
    let first = match v.event(&down(r.x + cw * 0.5, r.cy(), Button::Left, none())) {
        Some(Act::Step(c, 0, x)) if c == lane => x,
        a => panic!("{a:?}"),
    };
    assert!(first == 0.0 || first == 1.0);
    // Une souris rapide : du pas 0 au pas 5 d'un coup, les pas 1..4 aussi.
    let a = v.event(&mv(r.x + cw * 5.5, r.y + 2.0, none()));
    assert!(matches!(a, Some(Act::Step(_, 5, x)) if x == first), "{a:?}");
    let filled: Vec<u8> = v
        .take_pending()
        .into_iter()
        .map(|a| match a {
            Act::Step(_, k, x) => {
                assert_eq!(x, first);
                k
            }
            a => panic!("{a:?}"),
        })
        .collect();
    assert_eq!(filled, vec![1, 2, 3, 4]);
    assert_eq!(
        v.event(&up(r.x + cw * 5.5, r.y + 2.0, Button::Left, none())),
        Some(Act::End(lane))
    );
}

#[test]
fn the_seam_follows_the_mouse_at_any_scale() {
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = data(&w, &p);
    let th = Theme::dark(1.5);
    let mut v = fx_view();
    v.layout(&d, &th, 2200.0, 1200.0);
    // La premiere couture : entre la Constellation et le centre.
    let r = rect(&v, &Ctl::LSeam(0));
    let w0 = v.solve_now().content_of("constellation").unwrap().w;
    v.event(&down(r.cx(), r.cy(), Button::Left, none()));
    v.event(&mv(r.cx() + 30.0, r.cy(), none()));
    let w1 = v.solve_now().content_of("constellation").unwrap().w;
    assert!((w1 - (w0 + 30.0)).abs() < 1.0, "{w0} -> {w1}");
    assert_eq!(
        v.event(&up(r.cx() + 30.0, r.cy(), Button::Left, none())),
        Some(Act::Changed)
    );
}

/// LA POIGNEE D'UNE COUTURE : elle se prend sur 8 px au moins d'un bout a
/// l'autre, s'eclaire sous la souris et tant qu'on la tire (elle seule se
/// repeint), dit son curseur dans son sens ; le double-clic egalise.
#[test]
fn a_seam_shows_a_handle_and_is_easy_to_grab() {
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = data(&w, &p);
    let lit = |v: &View| -> Vec<Ctl> {
        let on = |i: &&Item| matches!(i.look, Look::Seam { on: true, .. });
        v.items().iter().filter(on).map(|i| i.ctl.clone()).collect()
    };
    for (sc, vw, vh) in [
        (1.0, 1500.0, 820.0),
        (1.0, 1000.0, 700.0),
        (1.5, 2200.0, 1200.0),
    ] {
        let th = Theme::dark(sc);
        let mut v = View::new();
        v.layout(&d, &th, vw, vh);
        let seams = v.solve_now().seams;
        assert!(!seams.is_empty());
        for (i, s) in seams.iter().enumerate() {
            let row = s.dir == cp_ui::layout::Dir::Row;
            let (long, mid) = if row {
                (s.rect.h, s.rect.x + s.rect.w / 2.0)
            } else {
                (s.rect.w, s.rect.y + s.rect.h / 2.0)
            };
            // La mise en page ne change pas : la prise deborde, le trait non.
            assert_eq!(if row { s.rect.w } else { s.rect.h }, (6.0 * sc).round());
            let mut a = 1.0;
            while a < long {
                let wide = (-20..20)
                    .filter(|k| {
                        let o = mid + *k as f32 + 0.5;
                        let (x, y) = if row {
                            (o, s.rect.y + a)
                        } else {
                            (s.rect.x + a, o)
                        };
                        // Ou deux se croisent, l'une ou l'autre.
                        matches!(v.hit(x, y), Ctl::LSeam(_))
                    })
                    .count();
                assert!(wide >= 8, "couture {i} a {a} : {wide} px ({vw}, {sc})");
                a += 3.0;
            }
            let want = if row {
                cp_ui::Pointer::ResizeWE
            } else {
                cp_ui::Pointer::ResizeNS
            };
            assert_eq!(v.seam_pointer(&Ctl::LSeam(i as u8)), Some(want));
        }
    }
    let mut b = Bench::new(1500, 820);
    let th = Theme::dark(1.0);
    let mut v = View::new();
    v.layout(&d, &th, 1500.0, 820.0);
    v.layout(&d, &th, 1500.0, 820.0);
    let seams = v.solve_now().seams;
    let i = |dir| seams.iter().position(|s| s.dir == dir).unwrap() as u8;
    let (we, ns) = (
        Ctl::LSeam(i(cp_ui::layout::Dir::Row)),
        Ctl::LSeam(i(cp_ui::layout::Dir::Col)),
    );
    // Au repos, aucune ; survolee, elle seule se repeint.
    assert!(lit(&v).is_empty());
    let r = rect(&v, &ns);
    v.event(&mv(r.cx(), r.cy(), none()));
    v.layout(&d, &th, 1500.0, 820.0);
    assert_eq!(lit(&v), vec![ns.clone()]);
    let dmg = v.damage().expect("une partie seulement");
    assert!(dmg.len() == 1 && dmg[0].h < 40.0, "{dmg:?}");
    b.shot(&mut v, &d, "seam_hover");
    // Tiree loin au-dela d'un minimum : la souris l'a quittee, elle reste
    // claire, son curseur aussi ; aucune autre ne s'allume au passage.
    let r = rect(&v, &we);
    v.event(&mv(r.cx(), r.cy(), none()));
    v.event(&down(r.cx(), r.cy(), Button::Left, none()));
    v.event(&mv(r.cx() - 280.0, r.cy(), none()));
    v.layout(&d, &th, 1500.0, 820.0);
    assert_eq!(lit(&v), vec![we.clone()]);
    let over = v.hit(r.cx() - 280.0, r.cy());
    assert_ne!(over, we);
    assert_eq!(v.seam_pointer(&over), Some(cp_ui::Pointer::ResizeWE));
    // La fenetre perd la souris : la place tiree est gardee.
    v.cancel();
    assert_eq!(v.take_pending(), vec![Act::Changed]);
    assert_eq!(v.seam_pointer(&over), None);
    // Un autre geste passe dessus : rien ne s'allume.
    v.layout(&d, &th, 1500.0, 820.0);
    let tab = v
        .items()
        .iter()
        .find(|i| matches!(i.ctl, Ctl::PanelTab(_)))
        .map(|i| i.r)
        .unwrap();
    let r = rect(&v, &ns);
    v.event(&down(tab.cx(), tab.cy(), Button::Left, none()));
    v.event(&mv(r.cx(), r.cy(), none()));
    v.layout(&d, &th, 1500.0, 820.0);
    assert!(lit(&v).is_empty());
    v.cancel();
    // Le double-clic : les deux voisins a la meme taille.
    v.layout = cp_ui::layout::Layout::from_text("row(1:tabs(seq),3:tabs(fx))").unwrap();
    v.layout(&d, &th, 1500.0, 820.0);
    let r = rect(&v, &Ctl::LSeam(0));
    let a = v.event(&Ev::Down {
        x: r.cx(),
        y: r.cy(),
        b: Button::Left,
        mods: none(),
        dbl: true,
    });
    assert_eq!(a, Some(Act::Changed));
    let s = v.solve_now();
    let w = |p: &str| s.content_of(p).unwrap().w;
    assert!((w("seq") - w("fx")).abs() < 1.0, "{}", v.layout.to_text());
}

/// UNE PISTE SANS WORKSTATION : son nom, « No WorkStation on this track »,
/// deux boutons ; aucun reglage, meme en PATCH, ni rien d'ouvert pour l'autre
/// piste. Un clic choisit.
#[test]
fn a_blank_track_says_so_and_offers_two_starts() {
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let some = Some(Blank {
        color: Some(cp_gfx::hex(0xE8A23C)),
    });
    let full = data(&w, &p);
    let blank = Data {
        blank: some,
        track: Some("Bass"),
        preset: "",
        modified: false,
        locked: false,
        ..data(&w, &p)
    };
    let mut b = Bench::new(1500, 820);
    let th = Theme::dark(1.0);
    let bar = [
        Ctl::TrackPrev,
        Ctl::TrackField,
        Ctl::TrackNext,
        Ctl::Lock,
        Ctl::PresetPrev,
        Ctl::PresetField,
        Ctl::PresetNext,
        Ctl::Settings,
        Ctl::Help,
        Ctl::StartSynth,
        Ctl::StartFx,
    ];
    for patch in [false, true] {
        let mut v = fx_view();
        v.patch.on = patch;
        // L'autre piste, le popover d'un de ses boutons ouvert.
        v.layout(&full, &th, 1500.0, 820.0);
        v.layout(&blank, &th, 1500.0, 820.0);
        assert!(v.damage().is_none(), "tout change : une image entiere");
        for i in v.items() {
            let ok =
                i.ctl == Ctl::None || bar.contains(&i.ctl) || matches!(i.ctl, Ctl::ViewMode(_));
            assert!(ok, "un reglage vivant : {:?}", i.ctl);
        }
        for c in &bar {
            assert!(v.items().iter().any(|i| i.ctl == *c), "{c:?}");
        }
        let says = |t: &str| {
            let is = |i: &Item| matches!(&i.look, Look::Text { s, .. } if s == t);
            v.items().iter().any(is)
        };
        assert!(says("Bass") && says("No WorkStation on this track"));
        // Rien au clavier, sauf changer de piste.
        assert_eq!(v.key(cp_ui::vk::DELETE, none()), None);
        for c in [Ctl::StartSynth, Ctl::StartFx] {
            let r = rect(&v, &c);
            let a = v.event(&down(r.cx(), r.cy(), Button::Left, none()));
            let a = a.or_else(|| v.event(&up(r.cx(), r.cy(), Button::Left, none())));
            assert_eq!(a, Some(Act::Click(c, none())));
        }
        b.shot(&mut v, &blank, if patch { "blank_patch" } else { "blank" });
        // La WorkStation revient avec le choix.
        v.layout(&full, &th, 1500.0, 820.0);
        assert!(v.items().iter().any(|i| i.ctl == Ctl::PresetSave));
    }
    // Un effet promene dessus : la carte s'allume ; il va a la chaine.
    let mut v = fx_view();
    v.ext_drop = Some((700.0, 400.0));
    b.shot(&mut v, &blank, "blank_drop");
    assert_eq!(v.drop_place(700.0, 400.0), None);
    // Etroite et basse (ancree) : tout tient dans la fenetre.
    for (vw, vh) in [(1500.0, 130.0), (420.0, 700.0), (420.0, 110.0)] {
        let mut v = View::new();
        let mut b = Bench::new(vw as i32, vh as i32);
        b.shot(&mut v, &blank, &format!("blank_{vw}x{vh}"));
        for i in v.items().iter().filter(|i| i.ctl != Ctl::None) {
            assert!(
                i.r.x >= 0.0 && i.r.right() <= vw && i.r.bottom() <= vh,
                "{:?} {:?}",
                i.ctl,
                i.r
            );
        }
    }
}

#[test]
fn a_tab_dropped_on_a_side_splits_the_group() {
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = data(&w, &p);
    let th = Theme::dark(1.0);
    let mut v = fx_view();
    v.layout(&d, &th, 1500.0, 820.0);
    // Un clic sur l'onglet Source le montre.
    let src = Ctl::PanelTab(0);
    let r = rect(&v, &src);
    v.event(&down(r.cx(), r.cy(), Button::Left, none()));
    assert_eq!(
        v.event(&up(r.cx(), r.cy(), Button::Left, none())),
        Some(Act::Changed)
    );
    assert!(v.solve_now().content_of("source").is_some());
    // Tire sur le bord droit des modulateurs : un groupe a lui.
    v.layout(&d, &th, 1500.0, 820.0);
    let r = rect(&v, &src);
    let m = v.solve_now().content_of("mods").unwrap();
    v.event(&down(r.cx(), r.cy(), Button::Left, none()));
    v.event(&mv(m.x + m.w - 10.0, m.y + m.h * 0.5, none()));
    assert!(v.drop_preview.is_some());
    v.event(&up(m.x + m.w - 10.0, m.y + m.h * 0.5, Button::Left, none()));
    assert!(v.drop_preview.is_none());
    let t = v.layout.to_text();
    assert!(
        t.contains("row(0.5:tabs(mods),0.5:tabs(source))")
            || t.contains("tabs(mods),0.13:tabs(source)")
            || t.contains("tabs(mods),0.1:tabs(source)"),
        "{t}"
    );
    // La vue se dessine avec la nouvelle disposition.
    v.layout(&d, &th, 1500.0, 820.0);
    assert!(v.items().iter().any(|i| i.ctl == Ctl::PanelTab(0)));
}

#[test]
fn a_lost_mouse_ends_the_gesture() {
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = data(&w, &p);
    let th = Theme::dark(1.0);
    let mut v = fx_view();
    v.layout(&d, &th, 1500.0, 820.0);
    let r = rect(&v, &Ctl::Pad);
    v.event(&down(r.cx(), r.cy(), Button::Left, none()));
    // Un clic droit pendant le geste ne fait rien.
    assert_eq!(v.event(&down(r.cx(), r.cy(), Button::Right, none())), None);
    assert!(v.dragging());
    // La fenetre perd la souris : le pad est relache.
    v.cancel();
    assert!(!v.dragging());
    assert_eq!(v.take_pending(), vec![Act::PadRelease]);
}

/// La vue habillee du theme COURANT de la machine (lance a la main :
/// `--ignored`) : `cp_fxc_theme_*.png`.
#[test]
#[ignore]
fn habillee_du_vrai_theme() {
    let res = std::path::PathBuf::from(std::env::var("APPDATA").unwrap()).join("REAPER");
    let ini = std::fs::read_to_string(res.join("reaper.ini")).unwrap_or_default();
    let get = |k: &str| {
        ini.lines()
            .find_map(|l| l.strip_prefix(&format!("{k}=")))
            .map(|s| s.trim().to_string())
    };
    let theme = cp_theme::ThemeFiles::open(std::path::Path::new(&get("lastthemefn5").unwrap()))
        .expect("theme");
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = data(&w, &p);
    let mut b = Bench::new(1600, 860);
    b.th = Theme::reaper(1.0, &|k| theme.color(k));
    let mut v = fx_view();
    v.sel_slot = 1;
    b.shot(&mut v, &d, "theme_params");
    v.tab = 1;
    b.shot(&mut v, &d, "theme_source");
    v.tab = 2;
    v.kb_open = true;
    b.shot(&mut v, &d, "theme_seq");
    v.tab = 0;
    v.kb_open = false;
    let mut narrow = Bench::new(1100, 760);
    narrow.th = Theme::reaper(1.0, &|k| theme.color(k));
    narrow.shot(&mut v, &d, "theme_narrow");
}

#[test]
fn a_moving_pad_repaints_only_the_pad() {
    let mut w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let th = Theme::dark(1.0);
    let mut v = fx_view();
    {
        let d = data(&w, &p);
        v.layout(&d, &th, 1500.0, 820.0);
        v.layout(&d, &th, 1500.0, 820.0);
    }
    // Rien n'a change : rien a repeindre.
    assert_eq!(v.damage(), Some(vec![]));
    let pad = rect(&v, &Ctl::Pad);
    w.t.pad.x = 0.2;
    w.t.pad.y = 0.8;
    let d = data(&w, &p);
    v.layout(&d, &th, 1500.0, 820.0);
    let dmg = v.damage().expect("une partie seulement");
    let area: f32 = dmg.iter().map(|r| r.w * r.h).sum();
    assert!(!dmg.is_empty());
    // Le pad, sa carte et ses pastilles X / Y : bien moins que la fenetre.
    assert!(area < 0.2 * 1500.0 * 820.0, "{area} {dmg:?}");
    assert!(dmg.iter().any(|r| r.x <= pad.x && r.right() >= pad.right()));
}

#[test]
fn a_full_frame_costs_little() {
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = data(&w, &p);
    let mut b = Bench::new(1600, 860);
    let mut v = fx_view();
    // Une premiere image (les glyphes et les icones se mettent en cache).
    b.shot(&mut v, &d, "perf");
    let t0 = std::time::Instant::now();
    let n = 20;
    for _ in 0..n {
        v.layout(&d, &b.th, 1600.0, 860.0);
        let mut cv = Canvas::new(&mut b.s, &mut b.k);
        v.draw(&mut cv, &mut b.t, &mut b.icons, &b.th);
    }
    let ms = t0.elapsed().as_secs_f64() * 1000.0 / n as f64;
    eprintln!("image complete : {ms:.2} ms");
    // En test (non optimise), large : la vraie mesure est dans REAPER.
    assert!(ms < 200.0, "{ms} ms");
}

#[test]
#[ignore]
fn where_the_frame_time_goes() {
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = data(&w, &p);
    for (sw, sh) in [(1600, 860), (2560, 1300)] {
        let mut b = Bench::new(sw, sh);
        let mut v = fx_view();
        b.shot(&mut v, &d, "perf");
        let n = 30;
        let t0 = std::time::Instant::now();
        for _ in 0..n {
            v.layout(&d, &b.th, sw as f32, sh as f32);
        }
        let lay = t0.elapsed().as_secs_f64() * 1000.0 / n as f64;
        let t0 = std::time::Instant::now();
        for _ in 0..n {
            let mut cv = Canvas::new(&mut b.s, &mut b.k);
            v.draw(&mut cv, &mut b.t, &mut b.icons, &b.th);
        }
        let full = t0.elapsed().as_secs_f64() * 1000.0 / n as f64;
        let pad = rect(&v, &Ctl::Pad);
        let t0 = std::time::Instant::now();
        for _ in 0..n {
            let mut cv = Canvas::new(&mut b.s, &mut b.k);
            cv.push_clip(pad.x - 6.0, pad.y - 6.0, pad.w + 12.0, pad.h + 12.0);
            v.draw(&mut cv, &mut b.t, &mut b.icons, &b.th);
        }
        let part = t0.elapsed().as_secs_f64() * 1000.0 / n as f64;
        eprintln!(
            "{sw}x{sh} : mise en page {lay:.2} ms, dessin complet {full:.2} ms, dessin du pad seul {part:.2} ms, {} elements",
            v.items().len()
        );
    }
}

#[test]
#[ignore]
fn what_costs_in_a_frame() {
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = data(&w, &p);
    let mut b = Bench::new(1600, 860);
    let mut v = fx_view();
    b.shot(&mut v, &d, "perf");
    let mut cv = Canvas::new(&mut b.s, &mut b.k);
    let prof = v.draw_profile(&mut cv, &mut b.t, &mut b.icons, &b.th);
    for (k, t, n) in prof {
        eprintln!("{k:>10} {t:7.2} ms  x{n}");
    }
}

#[test]
fn typing_in_the_search_repaints_it() {
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = data(&w, &p);
    let th = Theme::dark(1.0);
    let mut v = fx_view();
    v.layout(&d, &th, 1500.0, 820.0);
    let r = rect(&v, &Ctl::Search);
    v.event(&down(r.cx(), r.cy(), Button::Left, none()));
    v.event(&up(r.cx(), r.cy(), Button::Left, none()));
    v.layout(&d, &th, 1500.0, 820.0);
    v.event(&Ev::Char('P'));
    v.layout(&d, &th, 1500.0, 820.0);
    // « P » et « Pa » gardent les memes parametres : seul le champ change.
    v.event(&Ev::Char('a'));
    v.layout(&d, &th, 1500.0, 820.0);
    let dmg = v.damage().expect("une partie");
    assert!(
        dmg.iter().any(|d| d.x <= r.x && d.right() >= r.right()),
        "{dmg:?}"
    );
    // Ctrl+Z dans la recherche ne va pas a REAPER.
    let ctrl = Mods {
        ctrl: true,
        ..Mods::default()
    };
    assert_eq!(v.key_use(0x5A, ctrl), KeyUse::Eat);
    // AltGr (Ctrl + Alt) tape un caractere.
    let altgr = Mods {
        ctrl: true,
        alt: true,
        ..Mods::default()
    };
    assert_eq!(v.key_use(0x32, altgr), KeyUse::Text);
}

#[test]
fn a_drop_from_another_view_finds_its_place() {
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = data(&w, &p);
    let th = Theme::dark(1.0);
    let mut v = fx_view();
    // Les effets en grand (la disposition d'avant : une colonne haute),
    // pour que la chaine tienne sans defiler.
    v.layout = cp_ui::layout::Layout::workstation();
    v.layouts[2] = v.layout.clone();
    v.show_panel("fx");
    v.layout(&d, &th, 1500.0, 1200.0);
    // Juste au-dessus de l'en-tete de « Valhalla Delay » : avant lui.
    let hb = v
        .items()
        .iter()
        .filter(|i| i.ctl == Ctl::FxHead("{B}".into()))
        .map(|i| i.r)
        .min_by(|a, b| a.y.total_cmp(&b.y))
        .unwrap();
    let before = v.drop_place(hb.cx(), hb.y - 2.0);
    assert_eq!(before.as_deref(), Some("{B}"));
    // Sous le dernier effet : a la fin.
    let list = rect(&v, &Ctl::FxList);
    assert_eq!(v.drop_place(list.cx(), list.bottom() - 2.0), None);
    // Hors de la liste (le pad) : a la fin.
    let pad = rect(&v, &Ctl::Pad);
    assert_eq!(v.drop_place(pad.cx(), pad.cy()), None);
    // Survolee : un trait marque la place.
    let n = v.items().len();
    v.ext_drop = Some((hb.cx(), hb.y - 2.0));
    // Assez haute pour que la chaine tienne sans defiler.
    v.layout(&d, &th, 1500.0, 1200.0);
    assert_eq!(v.items().len(), n + 1, "le trait de la place du lacher");
    // `None` : toute l'image (un element de plus) ; sinon des rectangles.
    assert!(
        v.damage().is_none_or(|d| !d.is_empty()),
        "la place se repeint"
    );
}

#[test]
fn a_popover_draws_over_the_view() {
    use cp_ui::pop::{Entry, Panel, Pop, Row, Section};
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = data(&w, &p);
    let mut b = Bench::new(1500, 820);
    let mut v = fx_view();
    b.shot(&mut v, &d, "pop_none");
    let panel = Panel {
        title: "Settings".into(),
        icon: Icon::Settings,
        sections: vec![
            Section {
                label: "Pad".into(),
                icon: Icon::Crosshair,
                rows: vec![],
            },
            Section {
                label: "ROLL".into(),
                icon: Icon::Dices,
                rows: vec![],
            },
            Section {
                label: "Parameters".into(),
                icon: Icon::ListX,
                rows: vec![
                    Row::Head("Hidden parameters".into()),
                    Row::Checks {
                        id: 1,
                        items: vec![
                            ("MIDI".into(), true, "2086".into()),
                            ("CC".into(), true, "128".into()),
                            ("Program".into(), true, "1".into()),
                            ("mix".into(), false, "4".into()),
                            ("LFO".into(), true, "12".into()),
                        ],
                        add: "Add a word".into(),
                        removable: true,
                    },
                    Row::Toggle {
                        id: 2,
                        label: "Show hidden parameters".into(),
                        on: false,
                    },
                    Row::Toggle {
                        id: 3,
                        label: "Show values".into(),
                        on: true,
                    },
                ],
            },
            Section {
                label: "After insert".into(),
                icon: Icon::Download,
                rows: vec![],
            },
            Section {
                label: "Window".into(),
                icon: Icon::Maximize,
                rows: vec![],
            },
        ],
    };
    let mut pop = Pop::panel(2, panel, 1440.0, 52.0);
    pop.set_section(2);
    v.open_pop(pop);
    b.shot(&mut v, &d, "pop_settings");
    let items = v.items().len();
    assert!(v.pop.is_some() && items > 0);
    // Un menu avec un sous-menu ouvert.
    let menu = vec![
        Entry::item(1, "Open")
            .icon(Icon::Maximize)
            .hint("Double-click"),
        Entry::check(2, "Detached", true),
        Entry::sub(
            "After insert",
            vec![
                Entry::check(10, "None", false),
                Entry::check(11, "All", true),
            ],
        ),
        Entry::Sep,
        Entry::item(4, "Delete").icon(Icon::Trash).danger(),
    ];
    v.open_pop(Pop::menu(1, menu, 400.0, 200.0));
    b.shot(&mut v, &d, "pop_menu");
    // Le survol du sous-menu l'ouvre (un evenement de la vue va au popover) :
    // le milieu de sa rangee, la troisieme (les jetons des menus).
    let r = v.pop.as_ref().unwrap().rects()[0];
    let tk = cp_ui::Tokens::of(&b.th);
    let a = v.event(&Ev::Move {
        x: r.x + 20.0,
        y: r.y + tk.inset.pop + tk.h.menu * 2.5,
        mods: Mods::default(),
    });
    assert_eq!(a, None);
    // Il s'ouvre apres son delai (le battement l'ouvre).
    std::thread::sleep(cp_ui::pop::SUB_DELAY);
    assert!(v.pop.as_mut().unwrap().tick());
    b.shot(&mut v, &d, "pop_submenu");
    assert_eq!(v.pop.as_ref().unwrap().rects().len(), 2);
    // Un clic dehors ferme, et la vue le sait.
    let a = v.event(&Ev::Down {
        x: 5.0,
        y: 800.0,
        b: Button::Left,
        dbl: false,
        mods: Mods::default(),
    });
    assert!(matches!(a, Some(Act::Pop(1, cp_ui::pop::Out::Closed))));
    assert!(v.pop.is_none());
}

/// Une image ou seules les sources bougent (un LFO qui tourne) : ce que
/// coutent la reconstruction, la comparaison et le dessin des zones abimees,
/// comme le module les peint (une passe de dessin par rectangle). Mesure ;
/// `--ignored --nocapture`.
#[test]
#[ignore]
fn le_cout_d_une_image_de_sources() {
    let mut w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    for (sw, sh) in [(1500, 820), (2560, 1300)] {
        let mut b = Bench::new(sw, sh);
        let mut v = fx_view();
        for tab in [0u8, 1, 2] {
            v.tab = tab;
            let mut worst = 0.0f64;
            let mut sum = 0.0f64;
            let mut nrects = 0usize;
            let mut fulls = 0;
            for k in 0..12 {
                let ph = (k as f64 * 0.083) % 1.0;
                w.src.insert(301, ph);
                w.src.insert(302, 1.0 - ph);
                w.src.insert(211, 0.5 + 0.4 * (ph - 0.5));
                for (i, h) in w.heads.values_mut().enumerate() {
                    *h = (ph + i as f64 * 0.1) % 1.0;
                }
                let d = data(&w, &p);
                let t0 = std::time::Instant::now();
                v.layout(&d, &b.th, sw as f32, sh as f32);
                v.layout_pop(&b.th, &mut b.t);
                let dmg = v.damage();
                let rects: Vec<R> = match &dmg {
                    None => vec![R::new(0.0, 0.0, sw as f32, sh as f32)],
                    Some(r) => r.clone(),
                };
                if dmg.is_none() {
                    fulls += 1;
                }
                for r in &rects {
                    let mut cv = Canvas::new(&mut b.s, &mut b.k);
                    if cv.push_clip(r.x, r.y, r.w, r.h) {
                        v.draw(&mut cv, &mut b.t, &mut b.icons, &b.th);
                    }
                }
                let ms = t0.elapsed().as_secs_f64() * 1000.0;
                if k >= 2 {
                    worst = worst.max(ms);
                    sum += ms;
                    nrects += rects.len();
                }
            }
            println!(
                "{sw}x{sh} onglet {tab} : {:.2} ms en moyenne, {worst:.2} au pire, {:.1} rectangles, {fulls} images entieres",
                sum / 10.0,
                nrects as f64 / 10.0
            );
        }
    }
}

#[test]
fn the_pad_leaves_a_trail_and_flashes_when_it_leaps() {
    let mut w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let mut b = Bench::new(1500, 820);
    let mut v = fx_view();
    // Un chemin a la main du pad (en douceur), puis un saut.
    for k in 0..24 {
        let a = k as f64 / 24.0 * std::f64::consts::PI;
        w.t.pad.x = 0.5 + 0.3 * a.cos();
        w.t.pad.y = 0.5 + 0.25 * a.sin();
        let d = data(&w, &p);
        v.layout(&d, &b.th, 1500.0, 820.0);
    }
    assert!(
        v.trail.len() > 10,
        "le sillage suit le pad, quoi qui le bouge"
    );
    assert!(v.jumps.is_empty());
    w.t.pad.x = 0.85;
    w.t.pad.y = 0.8;
    let d = data(&w, &p);
    v.layout(&d, &b.th, 1500.0, 820.0);
    assert_eq!(v.jumps.len(), 1, "un saut");
    std::thread::sleep(std::time::Duration::from_millis(260));
    b.shot(&mut v, &d, "pad_leap");
    assert!(v.pad_fx_alive());
    // Eteints : plus rien.
    v.pad_trail = false;
    v.pad_jumps = false;
    v.layout(&d, &b.th, 1500.0, 820.0);
    assert!(!v.pad_fx_alive());
}

#[test]
fn shift_in_the_middle_of_a_gesture_does_not_jump() {
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = data(&w, &p);
    let th = Theme::dark(1.0);
    let mut v = fx_view();
    v.layout(&d, &th, 1500.0, 820.0);
    let k = Ctl::Knob(pkey("{A}", 1));
    let r = rect(&v, &k);
    let shift = Mods {
        shift: true,
        ..Mods::default()
    };
    let val = |a: Option<Act>| match a {
        Some(Act::Value(_, x)) => x,
        a => panic!("{a:?}"),
    };
    v.event(&down(r.cx(), r.cy(), Button::Left, none()));
    let a = val(v.event(&mv(r.cx(), r.cy() - 50.0, none())));
    // Shift s'appuie : au meme point, la valeur ne bouge pas...
    let b = val(v.event(&mv(r.cx(), r.cy() - 50.0, shift)));
    assert!((a - b).abs() < 1e-9, "{a} {b}");
    // ...puis elle avance dix fois moins vite.
    let c = val(v.event(&mv(r.cx(), r.cy() - 100.0, shift)));
    assert!((c - b - (a - 0.4) / 10.0).abs() < 1e-6, "{a} {b} {c}");
    // Shift relache : toujours sans saut.
    let e = val(v.event(&mv(r.cx(), r.cy() - 100.0, none())));
    assert!((e - c).abs() < 1e-9);
}

/// Un modulateur de la piste (ou un global, `id` non nul) pour les tests :
/// une forme (le sinus) ou une source de note.
fn row(id: u32, name: &str, slot: Option<i32>) -> crate::ModRow {
    let is_shape = slot.is_none_or(|s| s > 300);
    crate::ModRow {
        id,
        name: name.into(),
        color: slot.map_or(2, |s| ((s - 1).rem_euclid(8)) as u8),
        slot,
        shape: is_shape.then(cp_shape::Shape::default),
        on: true,
        follow_amp: None,
    }
}

/// Les titres des categories, de haut en bas.
fn cat_heads(v: &View) -> Vec<String> {
    let titles: Vec<&str> = cp_fxc::mods::Cat::ALL.iter().map(|c| c.title()).collect();
    let mut h: Vec<(f32, String)> = v
        .items()
        .iter()
        .filter_map(|i| match &i.look {
            Look::Text { s, font, .. }
                if *font == crate::build::F::Band && titles.contains(&s.as_str()) =>
            {
                Some((i.r.y, s.clone()))
            }
            _ => None,
        })
        .collect();
    h.sort_by(|a, b| a.0.total_cmp(&b.0));
    h.into_iter().map(|x| x.1).collect()
}

/// Ce que l'utilisateur peut lire : les textes et les infobulles.
fn readable(v: &View) -> Vec<String> {
    v.items()
        .iter()
        .flat_map(|i| {
            let s = match &i.look {
                Look::Text { s, .. } => s.clone(),
                Look::Tile { title, .. } => title.clone(),
                Look::Button { label, .. } => label.clone(),
                _ => String::new(),
            };
            [s, i.tip.clone()]
        })
        .filter(|s| !s.is_empty())
        .collect()
}

#[test]
fn the_modulators_sit_in_their_categories() {
    // La maquette : LFO 1, LFO 2, Steps 3, ENV 1 dans SHAPES ; SEQ A / B ;
    // NOTE, RAND ; Wobble, un global copie ici, et Drift, un global pas
    // encore ici.
    use cp_shape::{Mode, Preset};
    let mut w = world();
    w.mods.push(shape_row(
        7,
        "Wobble",
        Some(305),
        Preset::RandomSmooth.shape(),
    ));
    w.mods
        .push(shape_row(9, "Drift", None, Preset::Saw.shape()));
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = data(&w, &p);
    let th = his_theme();
    let mut b = Bench::new(1500, 820);
    b.th = th.clone();
    let mut v = fx_view();
    v.show_panel("mods");
    b.shot(&mut v, &d, "mods_cats");
    v.layout(&d, &th, 1500.0, 820.0);
    assert_eq!(cat_heads(&v), ["SHAPES", "SEQUENCER", "NOTES", "GLOBAL"]);
    // Un « + » par categorie ou l'on cree ; aucun pour SEQUENCER, ni pour
    // NOTES (ses quatre sources sont toujours la, une fois chacune).
    let adds: Vec<Ctl> = v
        .items()
        .iter()
        .filter(|i| matches!(i.ctl, Ctl::ModAdd(_)))
        .map(|i| i.ctl.clone())
        .collect();
    assert_eq!(adds, vec![Ctl::ModAdd(0), Ctl::ModAdd(3)]);
    assert_eq!(tiles_of(&v, cp_fxc::mods::Cat::Note), [231, 232, 233, 234]);
    // Le de de SHAPES, contre son « + » : des formes neuves.
    let die = rect(&v, &Ctl::ShapesRoll);
    let r = rect(&v, &Ctl::ModAdd(0));
    assert!((die.right() - r.x).abs() < 0.5 && die.y == r.y);
    v.event(&down(die.cx(), die.cy(), Button::Left, none()));
    assert!(matches!(
        v.event(&up(die.cx(), die.cy(), Button::Left, none())),
        Some(Act::Click(Ctl::ShapesRoll, _))
    ));
    let r = rect(&v, &Ctl::ModAdd(0));
    assert!(r.w <= 18.5 && r.h <= 16.5, "{r:?}");
    v.event(&down(r.cx(), r.cy(), Button::Left, none()));
    assert!(matches!(
        v.event(&up(r.cx(), r.cy(), Button::Left, none())),
        Some(Act::Click(Ctl::ModAdd(0), _))
    ));
    let at = |v: &View, c: Ctl| v.items().iter().find(|i| i.ctl == c).cloned().unwrap();
    // Chaque tuile d'une forme : ses VRAIS points et le glyphe de son mode.
    match &at(&v, Ctl::Tile(301)).look {
        Look::Tile {
            pts, glyph, phase, ..
        } => {
            let s = Preset::Sine.shape();
            assert!(pts.len() > 20 && *glyph == Some(true) && phase.is_some());
            for (x, y) in pts {
                assert!((s.value_at(*x as f64) - *y as f64).abs() < 1e-3, "{x} {y}");
            }
        }
        l => panic!("{l:?}"),
    }
    match &at(&v, Ctl::Tile(303)).look {
        // Des marches : un palier puis une contremarche par pas.
        Look::Tile { pts, .. } => assert!(pts.len() >= 16),
        l => panic!("{l:?}"),
    }
    assert!(matches!(
        at(&v, Ctl::Tile(304)).look,
        Look::Tile {
            glyph: Some(false),
            ..
        }
    ));
    assert!(matches!(
        at(&v, Ctl::Tile(231)).look,
        Look::Tile { glyph: None, .. }
    ));
    assert_eq!(w.mods[3].shape.as_ref().unwrap().mode, Mode::Sustain);
    // Le global copie ici est dans GLOBAL, sous NOTES, nomme par lui.
    let wob = at(&v, Ctl::Tile(305));
    assert!(matches!(&wob.look, Look::Tile { title, .. } if title == "Wobble"));
    assert!(wob.r.y > at(&v, Ctl::Tile(231)).r.y);
    assert!(at(&v, Ctl::Tile(222)).r.y < at(&v, Ctl::Tile(231)).r.y);
    // Un global pas encore ici : sa forme (le Saw), et un clic l'y pose.
    assert!(
        matches!(&at(&v, Ctl::ModTile(9)).look, Look::Tile { pts, on: false, .. }
        if pts.first() == Some(&(0.0, 1.0)) && pts.last() == Some(&(1.0, 0.0)))
    );
    let r = rect(&v, &Ctl::ModTile(9));
    v.event(&down(r.cx(), r.cy(), Button::Left, none()));
    assert!(matches!(
        v.event(&up(r.cx(), r.cy(), Button::Left, none())),
        Some(Act::Click(Ctl::ModTile(9), _))
    ));
    // Quatre tuiles de front.
    let (t1, t2) = (at(&v, Ctl::Tile(301)), at(&v, Ctl::Tile(302)));
    assert!((t1.r.y - t2.r.y).abs() < 0.5 && t2.r.x > t1.r.x);
    // Seize formes : plus de « + » ; les quatre notes : non plus.
    let mut w2 = world();
    w2.mods = (301..=316)
        .map(|s| row(0, &cp_fxc::mods::default_name(s), Some(s)))
        .chain((231..=234).map(|s| row(0, &cp_fxc::mods::default_name(s), Some(s))))
        .collect();
    let d2 = data(&w2, &p);
    v.layout(&d2, &th, 1500.0, 820.0);
    let has = |v: &View, c: Ctl| v.items().iter().any(|i| i.ctl == c);
    assert!(!has(&v, Ctl::ModAdd(0)) && !has(&v, Ctl::ModAdd(2)));
    assert!(has(&v, Ctl::ModAdd(3)));
    b.shot(&mut v, &d2, "mods_full");
}

/// Les tuiles d'une categorie (leurs sources), dans l'ordre de l'ecran ;
/// chacune a sa pastille.
fn tiles_of(v: &View, cat: cp_fxc::mods::Cat) -> Vec<i32> {
    let of = |s: &i32| cp_fxc::mods::Cat::of(*s) == Some(cat);
    let pick = |f: &dyn Fn(&Ctl) -> Option<i32>| -> Vec<i32> {
        v.items()
            .iter()
            .filter_map(|i| f(&i.ctl))
            .filter(of)
            .collect()
    };
    let tiles = pick(&|c| match c {
        Ctl::Tile(s) => Some(*s),
        _ => None,
    });
    let dots = pick(&|c| match c {
        Ctl::TileDot(s) => Some(*s),
        _ => None,
    });
    assert_eq!(tiles, dots);
    tiles
}

/// Les places vides de SHAPES a l'ecran : leur nom, dans l'ordre.
fn idle_of(v: &View) -> Vec<String> {
    v.items()
        .iter()
        .filter_map(|i| match &i.look {
            Look::Tile {
                title, idle: true, ..
            } => Some(title.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn four_shapes_are_always_there() {
    use cp_fxc::mods::Cat;
    use cp_shape::Preset;
    let th = his_theme();
    let mut b = Bench::new(1500, 820);
    b.th = th.clone();
    let mut v = fx_view();
    v.show_panel("mods");
    let mut w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    // Une piste neuve : quatre places vides, eteintes, un sinus chacune.
    w.mods.clear();
    let d = Data {
        seq: None,
        ..data(&w, &p)
    };
    v.layout(&d, &th, 1500.0, 820.0);
    assert_eq!(tiles_of(&v, Cat::Shape), [301, 302, 303, 304]);
    let sine = Preset::Sine.shape();
    for i in v.items() {
        if let (Ctl::Tile(301..=304), Look::Tile { pts, on, glyph, .. }) = (&i.ctl, &i.look) {
            assert!(!on && *glyph == Some(true) && pts.len() > 20);
            for (x, y) in pts {
                assert!((sine.value_at(*x as f64) - *y as f64).abs() < 1e-3);
            }
        }
    }
    // Un clic la fait naitre (le module) ; sa pastille tiree sur un bouton
    // la lie, par le geste de toujours.
    let r = rect(&v, &Ctl::Tile(303));
    v.event(&down(r.cx(), r.cy(), Button::Left, none()));
    assert!(matches!(
        v.event(&up(r.cx(), r.cy(), Button::Left, none())),
        Some(Act::Click(Ctl::Tile(303), _))
    ));
    let dot = rect(&v, &Ctl::TileDot(302));
    let k = Ctl::Knob(pkey("{A}", 1));
    let kr = rect(&v, &k);
    v.event(&down(dot.cx(), dot.cy(), Button::Left, none()));
    v.event(&mv(kr.cx(), kr.cy(), none()));
    assert_eq!(
        v.event(&up(kr.cx(), kr.cy(), Button::Left, none())),
        Some(Act::Drop(302, k))
    );
    // Une place vide n'est une forme pour personne d'autre : ROLL n'en tire
    // aucune, n'en pose aucune, et MO sait que la piste n'a pas de forme ;
    // PATCH n'a pas de noeud pour elle.
    let rw = crate::rollui::world_of(&d);
    assert!(rw.shapes.is_empty() && rw.sources.is_empty());
    assert!(!rw.knobs.iter().any(|c| c.key.starts_with("shp:")));
    let s = Settings {
        mod_prob: 0.5,
        ..Settings::default()
    };
    assert_eq!(
        cp_fxc::rollmod::wants_shape(&rw, &s),
        s.area_on(cp_fxc::rollall::Area::Shp)
    );
    let g = crate::patch::graph(&d, &v, &cp_ui::Tokens::of(&th));
    assert!(!g.nodes.iter().any(|n| n.id == "mod:301"));
    // La forme 2 est nee : elle vit parmi trois places vides, le compte ne
    // dit qu'elle.
    let mut w1 = world();
    w1.mods = vec![shape_row(0, "Shape 2", Some(302), Preset::Sine.shape())];
    let d1 = Data {
        seq: None,
        ..data(&w1, &p)
    };
    v.sel_slot = 302;
    b.shot(&mut v, &d1, "mods_second");
    v.layout(&d1, &th, 1500.0, 820.0);
    assert_eq!(tiles_of(&v, Cat::Shape), [301, 302, 303, 304]);
    assert_eq!(idle_of(&v), ["Shape 1", "Shape 3", "Shape 4"]);
    assert_eq!(crate::rollui::world_of(&d1).shapes.len(), 1);
    // La forme 3 retiree, parmi six : sa place attend de nouveau.
    let mut w2 = world();
    w2.mods = [301, 302, 304, 305, 306]
        .map(|s| {
            shape_row(
                0,
                &cp_fxc::mods::default_name(s),
                Some(s),
                Preset::Saw.shape(),
            )
        })
        .to_vec();
    let d2 = data(&w2, &p);
    v.layout(&d2, &th, 1500.0, 820.0);
    assert_eq!(
        tiles_of(&v, Cat::Shape),
        [301, 302, 303, 304, 305, 306],
        "in place order"
    );
    assert_eq!(idle_of(&v), ["Shape 3"]);
    // Une piste d'avant : un global tient la place 1 (il est dans GLOBAL) ;
    // quatre places quand meme, jamais la sienne.
    let mut w3 = world();
    w3.mods = vec![shape_row(7, "Wobble", Some(301), Preset::Sine.shape())];
    let d3 = data(&w3, &p);
    v.layout(&d3, &th, 1500.0, 820.0);
    assert_eq!(idle_of(&v), ["Shape 2", "Shape 3", "Shape 4", "Shape 5"]);
    assert_eq!(
        v.items().iter().filter(|i| i.ctl == Ctl::Tile(301)).count(),
        1
    );
}

/// Le point de la tete d'un editeur se tire comme celui d'une tuile : d'une
/// prise plus large que lui, sans que le clic ferme l'editeur.
#[test]
fn the_dot_of_an_editor_drags_like_a_tile() {
    let th = his_theme();
    let mut b = Bench::new(1500, 820);
    b.th = th.clone();
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = data(&w, &p);
    let mut v = fx_view();
    v.show_panel("mods");
    let k = Ctl::Knob(pkey("{A}", 1));
    // Une forme, une source de note, une voie du sequenceur.
    for s in [302, 232, 221] {
        v.sel_slot = s;
        v.layout(&d, &th, 1500.0, 820.0);
        let (head, tile) = (rect(&v, &Ctl::HeadDot(s)), rect(&v, &Ctl::TileDot(s)));
        for r in [head, tile] {
            assert!(r.w >= 16.0 && r.h >= 16.0, "{s} : {r:?}");
        }
        // Toute la prise repond (pas seulement le point ; la couture voisine
        // mord de 2 px sur le bord du panneau).
        for (x, y) in [
            (head.x + 3.0, head.y + 1.0),
            (head.right() - 1.0, head.bottom() - 1.0),
        ] {
            assert_eq!(v.hit(x, y), Ctl::HeadDot(s));
        }
        let i = v.items().iter().find(|i| i.ctl == Ctl::HeadDot(s)).unwrap();
        assert!(!i.tip.is_empty() && i.tip.len() < 40);
        // Un clic sans bouger ne change rien (l'editeur reste).
        v.event(&down(head.cx(), head.cy(), Button::Left, none()));
        assert_eq!(
            v.event(&up(head.cx(), head.cy(), Button::Left, none())),
            None
        );
        assert_eq!(v.sel_slot, s);
        // Le clic droit : le menu de sa tuile.
        for r in [head, tile] {
            assert_eq!(
                v.event(&down(r.cx(), r.cy(), Button::Right, none())),
                Some(Act::Menu(Ctl::Tile(s), r.cx(), r.cy()))
            );
            v.event(&up(r.cx(), r.cy(), Button::Right, none()));
        }
        // Tire sur un bouton : le meme lacher que depuis la tuile.
        let kr = rect(&v, &k);
        for r in [head, tile] {
            v.event(&down(r.x + 2.0, r.y + 2.0, Button::Left, none()));
            v.event(&mv(kr.cx(), kr.cy(), none()));
            assert!(v.carrying());
            assert_eq!(
                v.event(&up(kr.cx(), kr.cy(), Button::Left, none())),
                Some(Act::Drop(s, k.clone()))
            );
        }
    }
    // Survole, il allume les boutons que sa source mene (comme la tuile).
    v.sel_slot = 302;
    v.layout(&d, &th, 1500.0, 820.0);
    let head = rect(&v, &Ctl::HeadDot(302));
    v.event(&mv(head.cx(), head.cy(), none()));
    assert_eq!(v.hover, Ctl::HeadDot(302));
    b.shot(&mut v, &d, "mods_head_dot");
    // Le double-clic : le grand editeur, au relachement (un second appui
    // peut encore tirer).
    for c in [Ctl::HeadDot(302), Ctl::TileDot(302)] {
        v.layout(&d, &th, 1500.0, 820.0);
        let r = rect(&v, &c);
        let a = double_click(&mut v, r.cx(), r.cy(), none());
        assert_eq!((a[2].clone(), a[3].clone()), (None, Some(Act::Changed)));
        assert_eq!(v.big.slot, 302);
        v.close_big();
    }
}

#[test]
fn the_note_sources_are_always_there() {
    // Une piste neuve : ni leur effet, ni une ligne dans ses modulateurs.
    let mut w = world();
    w.mods.clear();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = Data {
        seq: None,
        ..data(&w, &p)
    };
    assert!(d.guids.notes.is_none());
    let th = his_theme();
    let mut v = fx_view();
    v.show_panel("mods");
    v.layout(&d, &th, 1500.0, 820.0);
    let names: Vec<String> = v
        .items()
        .iter()
        .filter_map(|i| match (&i.ctl, &i.look) {
            (
                Ctl::Tile(231..=234),
                Look::Tile {
                    title, on: true, ..
                },
            ) => Some(title.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(names, ["NOTE", "VEL", "RAND", "OCT"]);
    // Un clic la choisit, son editeur s'ouvre ; la pastille tiree sur un
    // bouton la lie, comme celle d'une source posee.
    let r = rect(&v, &Ctl::Tile(232));
    v.event(&down(r.cx(), r.cy(), Button::Left, none()));
    assert!(matches!(
        v.event(&up(r.cx(), r.cy(), Button::Left, none())),
        Some(Act::Click(Ctl::Tile(232), _))
    ));
    v.sel_slot = 232;
    v.layout(&d, &th, 1500.0, 820.0);
    assert!(v.items().iter().any(|i| i.ctl == Ctl::SlotOn));
    assert!(readable(&v).iter().any(|s| s == "Drag the dot onto a knob"));
    let dot = rect(&v, &Ctl::TileDot(233));
    let k = Ctl::Knob(pkey("{A}", 1));
    let kr = rect(&v, &k);
    v.event(&down(dot.cx(), dot.cy(), Button::Left, none()));
    v.event(&mv(kr.cx(), kr.cy(), none()));
    assert_eq!(
        v.event(&up(kr.cx(), kr.cy(), Button::Left, none())),
        Some(Act::Drop(233, k))
    );
    // Rien de neuf ailleurs : PATCH ne montre le noeud NOTES, et ROLL ne tire
    // une source de note, que si la piste s'en sert.
    let g = crate::patch::graph(&d, &v, &cp_ui::Tokens::of(&th));
    assert!(g.node("notes").is_none());
    assert!(crate::rollui::world_of(&d).sources.is_empty());
}

#[test]
fn a_fresh_track_has_a_blank_workstation() {
    let mut w = world();
    w.mods.clear();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = Data {
        seq: None,
        ..data(&w, &p)
    };
    let th = his_theme();
    let mut b = Bench::new(1500, 820);
    b.th = th.clone();
    let mut v = fx_view();
    v.show_panel("mods");
    b.shot(&mut v, &d, "mods_fresh");
    v.layout(&d, &th, 1500.0, 820.0);
    // Aucun editeur (rien n'est choisi par defaut) ; les seules tuiles sont
    // celles qui sont toujours la.
    assert_eq!(v.sel_slot, 0);
    assert!(
        !v.items()
            .iter()
            .any(|i| matches!(i.ctl, Ctl::ModTile(_) | Ctl::SlotOn | Ctl::ModGlobal))
    );
    assert_eq!(tiles_of(&v, cp_fxc::mods::Cat::Note), [231, 232, 233, 234]);
    assert_eq!(idle_of(&v), ["Shape 1", "Shape 2", "Shape 3", "Shape 4"]);
    // Les tetes ou l'on cree, sans compte ; pas de SEQUENCER sans
    // sequenceur.
    assert_eq!(cat_heads(&v), ["SHAPES", "NOTES", "GLOBAL"]);
    assert!(!readable(&v).iter().any(|s| s.contains("No modulator")));
    // Un slot choisi sans modulateur : pas d'editeur fantome.
    for sel in [303, 3, 202] {
        v.sel_slot = sel;
        v.layout(&d, &th, 1500.0, 820.0);
        assert!(!v.items().iter().any(|i| i.ctl == Ctl::SlotOn), "{sel}");
    }
}

#[test]
fn the_editor_shows_the_chosen_shape_as_on_the_mockup() {
    use cp_shape::{Div, Preset};
    let mut w = world();
    w.mods
        .push(shape_row(7, "Wobble", Some(305), Preset::Sine.shape()));
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = data(&w, &p);
    let th = his_theme();
    let mut b = Bench::new(1500, 820);
    b.th = th.clone();
    let mut v = fx_view();
    v.show_panel("mods");
    let button = |v: &View, c: Ctl| {
        v.items()
            .iter()
            .find(|i| i.ctl == c)
            .map(|i| match &i.look {
                Look::Button { on, enabled, .. } => (*on, *enabled),
                l => panic!("{l:?}"),
            })
    };
    let strong = |v: &View| -> Vec<String> {
        v.items()
            .iter()
            .filter_map(|i| match &i.look {
                Look::Text { s, font, .. } if *font == crate::build::F::Strong => Some(s.clone()),
                _ => None,
            })
            .collect()
    };
    let has = |v: &View, c: Ctl| v.items().iter().any(|i| i.ctl == c);
    // Une boucle de la piste : son nom, l'agrandissement, le globe pour la
    // rendre globale, l'interrupteur ; la forme, le mode, le preset, la
    // synchro, la polarite, le de, les quatre boutons.
    v.sel_slot = 301;
    b.shot(&mut v, &d, "mods_editor_lfo");
    v.layout(&d, &th, 1500.0, 820.0);
    assert!(strong(&v).iter().any(|s| s == "LFO 1"), "{:?}", strong(&v));
    assert_eq!(button(&v, Ctl::ModGlobal), Some((false, true)));
    assert_eq!(button(&v, Ctl::SlotOn), Some((true, true)));
    let exp = v
        .items()
        .iter()
        .find(|i| i.ctl == Ctl::ShapeExpand)
        .unwrap();
    assert!(exp.tip.starts_with("Big editor"), "{}", exp.tip);
    for c in [
        Ctl::ShapeMode(0),
        Ctl::ShapeMode(3),
        Ctl::ShapePreset,
        Ctl::ShapeSync,
        Ctl::ShapePol(false),
        Ctl::ShapePol(true),
        Ctl::ShapeSeed,
        Ctl::ShapeKnob(0),
        Ctl::ShapeKnob(1),
        Ctl::ShapeKnob(2),
        Ctl::ShapeKnob(3),
    ] {
        assert!(has(&v, c.clone()), "{c:?}");
    }
    assert!(!has(&v, Ctl::ShapeFollow), "pas d'ampli a suivre");
    let label = |v: &View, c: Ctl| {
        v.items()
            .iter()
            .find(|i| i.ctl == c)
            .map(|i| match &i.look {
                Look::Knob { label, value, .. } => (label.clone(), value.clone()),
                Look::Menu { label, .. } | Look::Button { label, .. } => {
                    (label.clone(), String::new())
                }
                Look::Seg { label, sel, .. } => (label.clone(), sel.to_string()),
                l => panic!("{l:?}"),
            })
    };
    assert_eq!(label(&v, Ctl::ShapePreset).unwrap().0, "Sine");
    assert_eq!(label(&v, Ctl::ShapeSync).unwrap().0, "1 bar");
    assert_eq!(
        label(&v, Ctl::ShapeKnob(0)).unwrap(),
        ("RATE".into(), "1 bar".into())
    );
    assert_eq!(
        label(&v, Ctl::ShapeMode(0)).unwrap(),
        ("LOOP".into(), "true".into())
    );
    // Une enveloppe (l'ENV 1 d'avant) : TIME, SUSTAIN, l'ampli suivi, et
    // jamais globale (elle suit les notes de sa piste).
    v.sel_slot = 304;
    b.shot(&mut v, &d, "mods_editor_env");
    v.layout(&d, &th, 1500.0, 820.0);
    assert_eq!(button(&v, Ctl::ModGlobal), Some((false, false)));
    assert_eq!(
        label(&v, Ctl::ShapeKnob(0)).unwrap(),
        ("TIME".into(), "900 ms".into())
    );
    assert_eq!(label(&v, Ctl::ShapeMode(3)).unwrap().1, "true");
    assert_eq!(label(&v, Ctl::ShapePreset).unwrap().0, "ADSR");
    assert!(matches!(
        v.items()
            .iter()
            .find(|i| i.ctl == Ctl::ShapeFollow)
            .map(|i| &i.look),
        Some(Look::Chip { on: true, .. })
    ));
    // Une forme a soi (un point bouge) : « Custom » ; libre : sa vitesse.
    let mut w3 = world();
    let s = w3.mods[0].shape.as_mut().unwrap();
    s.move_point(1, 0.3, 0.9);
    s.sync = None;
    s.hz = 2.5;
    let d3 = data(&w3, &p);
    v.sel_slot = 301;
    v.layout(&d3, &th, 1500.0, 820.0);
    assert_eq!(label(&v, Ctl::ShapePreset).unwrap().0, "Custom");
    assert_eq!(label(&v, Ctl::ShapeKnob(0)).unwrap().1, "2.50 Hz");
    // Les vitesses audio (jusqu'a 1 kHz) : en Hz entiers, puis en kHz ; le
    // bouton suit une loi logarithmique sur 0,01..1000 Hz (1 Hz aux deux
    // cinquiemes de sa course).
    let at = |hz: f64| {
        let mut s = cp_shape::Shape::default();
        s.sync = None;
        s.hz = hz;
        s.validate();
        crate::shapes::rate_text(&s)
    };
    assert_eq!(
        [
            at(0.25),
            at(17.0),
            at(250.0),
            at(999.9),
            at(1000.0),
            at(5000.0)
        ],
        [
            "0.250 Hz", "17.00 Hz", "250 Hz", "1.0 kHz", "1.0 kHz", "1.0 kHz"
        ]
        .map(String::from)
    );
    {
        use cp_fxc::slots::shapes::{Field, from_knob, knob};
        assert!((knob(Field::Rate, 1.0) - 0.4).abs() < 1e-12);
        assert_eq!(
            (knob(Field::Rate, 0.01), knob(Field::Rate, 1000.0)),
            (0.0, 1.0)
        );
        assert!((from_knob(Field::Rate, 0.6) - 10.0).abs() < 1e-9);
        assert!((from_knob(Field::Rate, 0.8) - 100.0).abs() < 1e-9);
    }
    assert_eq!(label(&v, Ctl::ShapeSync).unwrap().0, "Free");
    let _ = Div::BAR;
    // Un global : le globe allume.
    v.sel_slot = 305;
    b.shot(&mut v, &d, "mods_editor_global");
    v.layout(&d, &th, 1500.0, 820.0);
    assert!(strong(&v).iter().any(|s| s == "Wobble"));
    assert_eq!(button(&v, Ctl::ModGlobal), Some((true, true)));
    // Une source de note : sa tete et ce qu'elle mene (rien encore).
    v.sel_slot = 231;
    b.shot(&mut v, &d, "mods_editor_note");
    v.layout(&d, &th, 1500.0, 820.0);
    assert!(strong(&v).iter().any(|s| s == "NOTE"));
    assert_eq!(button(&v, Ctl::SlotOn), Some((true, false)));
    // Les reglages d'une forme se modulent (par le JSFX Shapes), jamais par
    // elle-meme ; RATE ou TIME selon le mode.
    let guids = Guids {
        shapes: Some("{H}".into()),
        ..Guids::default()
    };
    use cp_fxc::slots::shapes::{Field, p as sp};
    assert_eq!(
        crate::internal_key(&Ctl::ShapeKnob(0), &guids, 301, true),
        Some(pkey("{H}", sp(1, Field::Rate)))
    );
    assert_eq!(
        crate::internal_key(&Ctl::ShapeKnob(0), &guids, 304, false),
        Some(pkey("{H}", sp(4, Field::Time)))
    );
    assert_eq!(
        crate::internal_key(&Ctl::ShapeKnob(3), &guids, 302, true),
        Some(pkey("{H}", sp(2, Field::Random)))
    );
    assert_eq!(
        crate::internal_key(&Ctl::ShapeKnob(1), &guids, 231, true),
        None
    );
    assert!(crate::self_source(&Ctl::ShapeKnob(1), 302, 302));
    assert!(!crate::self_source(&Ctl::ShapeKnob(1), 301, 302));
    // L'ecran ne dit jamais « CP ».
    for sel in [0, 301, 304, 305, 231, 221] {
        v.sel_slot = sel;
        for tab in ["fx", "source", "seq", "mods"] {
            v.show_panel(tab);
            v.layout(&d, &th, 1500.0, 820.0);
            let cp: Vec<String> = readable(&v)
                .into_iter()
                .filter(|s| s.contains("CP ") || s.starts_with("CP"))
                .collect();
            assert!(cp.is_empty(), "{sel} {tab}: {cp:?}");
        }
    }
}

#[test]
fn cp_source_takes_the_source_tab_and_every_knob_can_be_modulated() {
    use cp_source::{PARAMS, link_target, p};
    let w = world();
    let p_ = plan(&w.t, &chain(), &Ctx::default());
    let mut src = Js {
        raw: PARAMS.iter().map(|(_, v)| *v).collect(),
        norm: PARAMS.iter().map(|(_, v)| *v).collect(),
        enabled: true,
    };
    let guids = Guids {
        source: Some("{SRC}".into()),
        ..Guids::default()
    };
    let th = Theme::dark(1.0);
    let mut b = Bench::new(1500, 820);
    let mut v = fx_view();
    v.show_panel("source");
    // Toutes les bandes ouvertes, quelle que soit la place.
    v.src_open = 0xff;
    let knobs_of = |v: &View| -> Vec<usize> {
        v.items()
            .iter()
            .filter_map(|i| match i.ctl {
                Ctl::Js(SRC, p) => Some(p),
                _ => None,
            })
            .collect()
    };
    for (mode, name) in [(0.1, "osc"), (0.3, "wave"), (0.6, "sample"), (0.9, "grain")] {
        src.norm[p::MODE] = mode;
        src.raw[p::MODE] = mode;
        let d2 = Data {
            source: Some(&src),
            source_samples: [if mode > 0.5 { "Kick 01" } else { "" }, "", ""],
            guids: guids.clone(),
            ..data(&w, &p_)
        };
        b.shot(&mut v, &d2, &format!("source_{name}"));
        v.layout(&d2, &th, 1500.0, 820.0);
        let knobs = knobs_of(&v);
        for k in [p::POLY, p::CUTOFF, p::RELEASE, p::AMP_DELAY, p::LEVEL] {
            assert!(knobs.contains(&k), "{name} {k}");
        }
        // Chaque bouton se module ; le PITCH par son PITCH MOD.
        for k in &knobs {
            let key = crate::internal_key(&Ctl::Js(SRC, *k), &d2.guids, 0, true);
            assert_eq!(key, Some(pkey("{SRC}", link_target(*k))), "{name} {k}");
            assert!(v.linkable(&Ctl::Js(SRC, *k)), "{name} {k}");
        }
        // Le bouton du son : en SAMPLE et GRAIN.
        assert_eq!(
            v.items().iter().any(|i| i.ctl == Ctl::SourceSample(0)),
            mode > 0.5,
            "{name}"
        );
    }
    assert_eq!(
        crate::internal_key(&Ctl::Js(SRC, cp_source::layer_param(1, 4)), &guids, 0, true),
        Some(pkey(
            "{SRC}",
            cp_source::layer_x(1, cp_source::x::PITCH_MOD)
        ))
    );
    // Sans le plugin, l'onglet montre CP Source quand meme : ses defauts, ON
    // eteint ; chaque geste rend son controle habituel (le module la pose).
    let d = data(&w, &p_);
    let mut b = Bench::new(1500, 1200);
    v.layout(&d, &th, 1500.0, 1200.0);
    b.shot(&mut v, &d, "source_absent");
    let it = |c: Ctl| v.items().iter().rev().find(|i| i.ctl == c).cloned();
    assert!(matches!(
        it(Ctl::SourceOn).map(|i| i.look),
        Some(Look::Chip { on: false, .. })
    ));
    assert!(it(Ctl::SourceRemove).is_none(), "rien a retirer");
    match it(Ctl::Js(SRC, p::CUTOFF)).map(|i| i.look) {
        Some(Look::Knob { v: kv, .. }) => assert_eq!(kv, PARAMS[p::CUTOFF].1),
        other => panic!("{other:?}"),
    }
    let r = rect(&v, &Ctl::Js(SRC, p::CUTOFF));
    v.event(&down(r.cx(), r.cy(), Button::Left, none()));
    let a = v.event(&mv(r.cx(), r.cy() - 10.0, none()));
    assert!(
        matches!(a, Some(Act::Value(Ctl::Js(SRC, p::CUTOFF), _))),
        "{a:?}"
    );
    v.event(&up(r.cx(), r.cy() - 10.0, Button::Left, none()));
    // HOLD : un interrupteur qui reste tenu (un clic le bascule).
    let hold = Ctl::JsToggle(SRC, p::HOLD);
    let r = rect(&v, &hold);
    assert_eq!(v.event(&down(r.cx(), r.cy(), Button::Left, none())), None);
    assert_eq!(
        v.event(&up(r.cx(), r.cy(), Button::Left, none())),
        Some(Act::Click(hold, none()))
    );
    // Sans GUID, rien a moduler encore.
    assert_eq!(
        crate::internal_key(&Ctl::Js(SRC, p::CUTOFF), &d.guids, 0, true),
        None
    );
    // Ni les boites aux lettres, ni HOLD, ni les sorties, ni la modulation
    // interne, ni l'allumage de A.
    for k in [22, 39, 55, p::HOLD, p::ENV_OUT, p::PEAK_OUT, p::VOICES_OUT]
        .into_iter()
        .chain([128, 129, 160, p::A_ON])
    {
        assert_eq!(
            crate::internal_key(&Ctl::Js(SRC, k), &guids, 0, true),
            None,
            "{k}"
        );
        assert!(!v.linkable(&Ctl::Js(SRC, k)), "{k}");
    }
    assert_eq!(
        crate::internal_key(&Ctl::Js(SRC, cp_source::N_PARAMS), &guids, 0, true),
        None
    );
}

#[test]
fn a_hidden_source_still_names_its_links() {
    // CP Source n'a pas de rangee dans EFFECTS ; un de ses reglages, mene par
    // LFO 2, se nomme quand meme (l'onglet Links, ce que la forme mene).
    let mut w = world();
    let mut ps = PState {
        sel: true,
        base: 0.4,
        range: 0.5,
        x: false,
        y: false,
        ..PState::default()
    };
    ps.add_source(302).unwrap();
    w.t.params.insert(pkey("{SRC}", 5), ps);
    let inner = vec![FxRow {
        guid: "{SRC}".into(),
        name: "Source".into(),
        enabled: true,
        detached: false,
        pin: crate::Pin::No,
        params: vec![ParamRow {
            key: pkey("{SRC}", 5),
            index: 5,
            name: "Shape".into(),
            live: 0.0,
            text: String::new(),
            steps: 0,
        }],
        hidden: 0,
        ..FxRow::default()
    }];
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = Data {
        inner: &inner,
        ..data(&w, &p)
    };
    let th = Theme::dark(1.0);
    let texts = |v: &View| -> Vec<String> {
        v.items()
            .iter()
            .filter_map(|i| match &i.look {
                Look::Text { s, .. } => Some(s.clone()),
                _ => None,
            })
            .collect()
    };
    let mut v = fx_view();
    v.show_panel("mods");
    v.layout(&d, &th, 1500.0, 820.0);
    // Aucune rangee ni bouton d'effet pour elle.
    assert!(
        !v.items()
            .iter()
            .any(|i| i.ctl == Ctl::FxHead("{SRC}".into()))
    );
    assert!(
        !v.items()
            .iter()
            .any(|i| i.ctl == Ctl::Knob(pkey("{SRC}", 5)))
    );
    v.rack_tab = 2;
    v.layout(&d, &th, 1500.0, 820.0);
    let t = texts(&v);
    assert!(t.iter().any(|s| s == "Shape · Source"), "{t:?}");
    assert!(!t.iter().any(|s| s.starts_with("? ")), "{t:?}");
    v.rack_tab = 0;
    v.sel_slot = 302;
    v.layout(&d, &th, 1500.0, 820.0);
    let t = texts(&v);
    assert!(t.iter().any(|s| s == "Shape"), "{t:?}");
    assert!(!t.iter().any(|s| s == "?"), "{t:?}");
}

#[test]
fn in_map_mode_a_click_links_the_chosen_source() {
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = data(&w, &p);
    let th = Theme::dark(1.0);
    let mut v = fx_view();
    v.layout(&d, &th, 1500.0, 820.0);
    let k = Ctl::Knob(pkey("{A}", 1));
    let r = rect(&v, &k);
    // Hors du mode Map, un clic sans geste ne fait rien.
    v.event(&down(r.cx(), r.cy(), Button::Left, none()));
    assert_eq!(v.event(&up(r.cx(), r.cy(), Button::Left, none())), None);
    // En mode Map, il lie (ou delie) la source choisie.
    v.map = true;
    v.sel_slot = 302;
    v.layout(&d, &th, 1500.0, 820.0);
    v.event(&down(r.cx(), r.cy(), Button::Left, none()));
    assert_eq!(
        v.event(&up(r.cx(), r.cy(), Button::Left, none())),
        Some(Act::MapToggle(k.clone()))
    );
    // Glisser reste glisser (la profondeur, en mode Map).
    v.event(&down(r.cx(), r.cy(), Button::Left, none()));
    let a = v.event(&mv(r.cx(), r.cy() - 20.0, none()));
    assert!(matches!(a, Some(Act::Depth(ref c, _)) if c == &k), "{a:?}");
    v.event(&up(r.cx(), r.cy() - 20.0, Button::Left, none()));
    // Ce qu'on peut lier, ce qu'on ne peut pas.
    assert!(v.linkable(&Ctl::Macro(1)));
    assert!(!v.linkable(&Ctl::Roll));
    assert!(!v.linkable(&Ctl::Js(SRC, cp_source::N_PARAMS)));
}

#[test]
fn each_size_has_its_layout_and_keeps_its_changes() {
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = data(&w, &p);
    let th = Theme::dark(1.0);
    let mut v = View::new();
    // Moyenne : le pad, le centre en onglets (le sequenceur devant), les
    // modulateurs.
    v.layout(&d, &th, 1000.0, 560.0);
    assert_eq!(v.layout_class, 1);
    let s = v.solve_now();
    assert!(s.content_of("constellation").is_some() && s.content_of("mods").is_some());
    assert!(s.content_of("seq").is_some() && s.content_of("fx").is_none());
    // Petite : le pad passe en onglet derriere les modulateurs.
    v.layout(&d, &th, 760.0, 480.0);
    assert_eq!(v.layout_class, 0);
    let s = v.solve_now();
    assert!(s.content_of("mods").is_some() && s.content_of("constellation").is_none());
    // Large : le sequenceur seul en haut, la Source devant dessous, le
    // clavier.
    v.layout(&d, &th, 1440.0, 820.0);
    assert_eq!(v.layout_class, 2);
    let s = v.solve_now();
    for name in ["constellation", "seq", "source", "mods", "keys"] {
        assert!(s.content_of(name).is_some(), "{name}");
    }
    // Un changement en moyenne y reste, la grande garde la sienne.
    v.layout(&d, &th, 1000.0, 560.0);
    v.show_panel("fx");
    v.layout(&d, &th, 1440.0, 820.0);
    assert!(v.solve_now().content_of("source").is_some());
    v.layout(&d, &th, 1000.0, 560.0);
    assert!(v.solve_now().content_of("fx").is_some());
    // Les planches.
    let mut b = Bench::new(1000, 560);
    v.show_panel("seq");
    b.shot(&mut v, &d, "ws_1000");
    let mut b = Bench::new(1440, 820);
    b.shot(&mut v, &d, "ws_1440");
}

#[test]
fn the_source_arranges_itself_by_the_room_it_has() {
    use crate::source::{Arrange, arrange, band};
    use cp_source::{PARAMS, p};
    let w = world();
    let p_ = plan(&w.t, &chain(), &Ctx::default());
    let mut src = Js {
        raw: PARAMS.iter().map(|(_, v)| *v).collect(),
        norm: PARAMS.iter().map(|(_, v)| *v).collect(),
        enabled: true,
    };
    src.norm[p::MODE] = 0.6;
    let th = Theme::dark(1.0);
    // (largeur, hauteur, toutes les bandes en lignes, empilees)
    assert_eq!(arrange(&th, 830.0, 240.0, 200.0, 400.0), Arrange::Bands);
    assert_eq!(arrange(&th, 830.0, 240.0, 300.0, 200.0), Arrange::Accordion);
    assert_eq!(arrange(&th, 400.0, 600.0, 300.0, 500.0), Arrange::Stack);
    assert_eq!(arrange(&th, 400.0, 200.0, 100.0, 500.0), Arrange::Accordion);
    let d = Data {
        source: Some(&src),
        source_samples: ["Kick 01", "", ""],
        ..data(&w, &p_)
    };
    let mut v = View::new();
    // Moyenne (1000 x 1050) : l'onglet Source au centre ; trop haut pour ses
    // bandes, il passe en accordeon : les oscillateurs entiers, le reste en une
    // ligne.
    v.layout(&d, &th, 1000.0, 1050.0);
    v.show_panel("source");
    let mut b = Bench::new(1000, 1050);
    b.shot(&mut v, &d, "ws_source_1000");
    let has = |v: &View, c: Ctl| v.items().iter().any(|i| i.ctl == c);
    assert!(has(&v, Ctl::SourceFold(band::PLAY)));
    assert!(has(&v, Ctl::SourceFold(band::AMP)));
    assert!(has(&v, Ctl::Js(SRC, p::PITCH)), "les oscillateurs");
    assert!(!has(&v, Ctl::Js(SRC, p::ATTACK)), "AMP fermee");
    // Un clic sur la ligne d'AMP l'ouvre (la vue s'en charge).
    let r = rect(&v, &Ctl::SourceFold(band::AMP));
    v.event(&down(r.x + 4.0, r.cy(), Button::Left, none()));
    assert_eq!(
        v.event(&up(r.x + 4.0, r.cy(), Button::Left, none())),
        Some(Act::Changed)
    );
    assert_ne!(v.src_open & (1 << band::AMP), 0);
    v.layout(&d, &th, 1000.0, 1050.0);
    assert!(has(&v, Ctl::Js(SRC, p::ATTACK)), "AMP ouverte");
    b.shot(&mut v, &d, "ws_source_1000_amp");
    // Petite (760 x 300) : l'accordeon aussi.
    let mut b = Bench::new(760, 300);
    v.layout(&d, &th, 760.0, 300.0);
    v.show_panel("source");
    b.shot(&mut v, &d, "ws_source_small");
    assert!(has(&v, Ctl::SourceFold(band::FILTER)));
}

#[test]
fn every_layer_has_its_band_its_mode_and_its_sound() {
    use crate::source::band;
    use cp_source::{PARAMS, g, layer_param, mailbox, p};
    let w = world();
    let p_ = plan(&w.t, &chain(), &Ctx::default());
    let mut src = Js {
        raw: PARAMS.iter().map(|(_, v)| *v).collect(),
        norm: PARAMS.iter().map(|(_, v)| *v).collect(),
        enabled: true,
    };
    src.norm[p::B_ON] = 1.0;
    src.norm[p::C_ON] = 1.0;
    src.norm[layer_param(2, g::MODE)] = 0.9;
    let d = Data {
        source: Some(&src),
        source_samples: ["", "", "Pad"],
        ..data(&w, &p_)
    };
    let th = Theme::dark(1.0);
    let mut v = View::new();
    v.layout(&d, &th, 1000.0, 560.0);
    v.show_panel("source");
    v.src_open = 0xff;
    let mut b = Bench::new(1000, 560);
    b.shot(&mut v, &d, "ws_source_layers");
    let has = |v: &View, c: Ctl| v.items().iter().any(|i| i.ctl == c);
    // Chaque oscillateur : sa bande, son mode, son niveau, toujours.
    for l in 0..3u8 {
        let id = band::GEN + l;
        assert!(has(&v, Ctl::SourceBand(id)), "{l}");
        assert!(has(
            &v,
            Ctl::JsSet(SRC, layer_param(l as usize, g::MODE), 0)
        ));
        assert!(
            has(&v, Ctl::Js(SRC, layer_param(l as usize, g::LEVEL))),
            "{l}"
        );
    }
    // Chacun s'allume et s'eteint.
    assert!(has(&v, Ctl::SourceLayerSwitch(1)) && has(&v, Ctl::SourceLayerSwitch(2)));
    // Le son d'une couche : la ou elle en joue un.
    assert!(has(&v, Ctl::SourceSample(2)), "le son de C, en granulaire");
    assert!(!has(&v, Ctl::SourceSample(0)));
    // Les boites aux lettres ne sont pas des boutons a moduler.
    for m in mailbox::PARAMS {
        assert!(!v.linkable(&Ctl::Js(SRC, m)));
    }
}

/// Le theme de Cedric tel que `Theme::reaper` le lit dans REAPER (releve
/// sur `real_now.png`, le 20/12) : fond #323232, accent #1abc98, et le texte
/// de ses listes (`genlist_fg`) a #c8c8c8, plus sombre que la maquette. Les
/// jetons tirent leur texte du fond : les planches montrent ce que REAPER
/// montrera.
fn his_theme() -> Theme {
    let mut th = Theme::dark(1.0);
    let h = |x: u32| cp_gfx::rgb((x >> 16) as u8, (x >> 8) as u8, x as u8);
    th.bg = h(0x323232);
    th.text = h(0xc8c8c8);
    th.text_dim = h(0xa0a0a0);
    th.text_faint = h(0x7b7b7b);
    th.bg_alt = th.bg.mix(th.text, 0.025);
    th.panel = th.bg.mix(th.text, 0.07);
    th.bar = h(0x373737);
    th.seam = h(0x262626);
    th.accent = h(0x1abc98);
    th.field = h(0x2a2a2a);
    th
}

#[test]
fn the_workstation_as_on_the_mockup() {
    use cp_source::{PARAMS, p};
    let w = world();
    let p_ = plan(&w.t, &chain(), &Ctx::default());
    let mut src = Js {
        raw: PARAMS.iter().map(|(_, v)| *v).collect(),
        norm: PARAMS.iter().map(|(_, v)| *v).collect(),
        enabled: true,
    };
    src.norm[p::MODE] = 0.1;
    let d = Data {
        source: Some(&src),
        ..data(&w, &p_)
    };
    let mut b = Bench::new(1000, 560);
    b.th = his_theme();
    let mut v = View::new();
    for tab in ["seq", "source", "fx", "macros"] {
        v.show_panel(tab);
        b.shot(&mut v, &d, &format!("mock_1000_{tab}"));
    }
    // Une piste sans CP Source : la meme Source, a ses defauts.
    let d_none = data(&w, &p_);
    v.show_panel("source");
    b.shot(&mut v, &d_none, "mock_1000_source_absent");
    let mut b = Bench::new(1440, 820);
    b.th = his_theme();
    v.show_panel("source");
    b.shot(&mut v, &d, "mock_1440");
    let mut b = Bench::new(760, 480);
    b.th = his_theme();
    b.shot(&mut v, &d, "mock_760");
}

/// L'estimation des largeurs (la mise en page n'a pas les polices) face aux
/// vraies (GDI) : la moyenne et le pire par role (`--ignored --nocapture`).
#[test]
#[ignore]
fn calibrate_text_estimate() {
    use cp_ui::{Role, Tokens};
    let mut t = TextCache::new(Box::new(GdiGlyphs::new(&["Segoe UI", "Consolas"])));
    let tk = Tokens::of(&Theme::dark(1.0));
    let words = [
        "Forward",
        "Backward",
        "Ping-Pong",
        "Step 1/16",
        "Step 1/32",
        "C Minor",
        "Chromatic",
        "Oct 4",
        "Ch 1",
        "Keys thru",
        "Notes off",
        "Notes C-1",
        "Now",
        "Pattern End",
        "Auto",
        "Transport",
        "Free",
        "PLAY",
        "STOP",
        "ON",
        "OFF",
        "ROLL ALL",
        "PATTERN",
        "SEQUENCER",
        "SOURCE",
        "EFFECTS",
        "MACROS",
        "MODULATORS",
        "KEYBOARD",
        "PAD",
        "Mods",
        "Links",
        "Synth lead",
        "Big one",
        "Snapshot2",
        "WorkStation",
        "X 0.70",
        "Y 0.35",
        "2 / 12",
        "ROLL",
        "Pro-Q 3",
        "Valhalla Delay",
        "SWING",
        "TRANSP",
        "+ Layer",
        "LOOP",
        "25 %",
        "+3 st",
        "-7",
        "MUT",
        "DICE",
        "LO",
        "HI",
        "1/4x",
        "Shape",
        "Cutoff",
    ];
    for role in [
        Role::Label,
        Role::Small,
        Role::Caps,
        Role::CapsSm,
        Role::LabelBold,
        Role::LabelSemi,
        Role::Body,
        Role::Strong,
        Role::Title,
        Role::Micro,
    ] {
        let f = tk.font(role);
        let mut worst = (f32::MAX, "");
        let mut sum = 0.0;
        for w in words {
            let real = t.measure_t(f.font, w, f.track);
            let k = tk.text_w(role, w) / real.max(1.0);
            sum += k;
            if k < worst.0 {
                worst = (k, w);
            }
        }
        eprintln!(
            "{role:?}: moyenne {:.3}, pire {:.3} ({})",
            sum / words.len() as f32,
            worst.0,
            worst.1
        );
    }
}

/// La disposition de Cedric (releve sur sa capture du 20/12) : les effets a
/// gauche, le sequenceur en haut au milieu, la Source et les macros dessous,
/// les modulateurs en haut a droite, le pad dessous, le clavier en bas.
const HIS_LAYOUT: &str = "col(0.93:row(0.256:tabs(fx),0.554:col(0.41:tabs(seq),0.59:tabs(source,macros)),0.19:col(0.44:tabs(mods),0.56:tabs(constellation))),0.07:tabs(keys))";

#[test]
fn his_arrangement_at_his_size() {
    use cp_source::{PARAMS, p};
    let w = world();
    let p_ = plan(&w.t, &chain(), &Ctx::default());
    let mut src = Js {
        raw: PARAMS.iter().map(|(_, v)| *v).collect(),
        norm: PARAMS.iter().map(|(_, v)| *v).collect(),
        enabled: true,
    };
    src.norm[p::MODE] = 0.1;
    let d = Data {
        source: Some(&src),
        ..data(&w, &p_)
    };
    let (ww, hh) = (1786, 1310);
    let mut b = Bench::new(ww, hh);
    b.th = his_theme();
    let mut v = View::new();
    v.layout_class = 2;
    v.layout = cp_ui::layout::Layout::from_text(HIS_LAYOUT).expect("sa disposition");
    v.layouts[2] = v.layout.clone();
    b.shot(&mut v, &d, "his_1786");
    // Chaque panneau a sa place, a peu pres celle de sa capture.
    let s = v.solve_now();
    for name in ["fx", "seq", "source", "mods", "constellation", "keys"] {
        assert!(s.content_of(name).is_some(), "{name}");
    }
    let fx = s.content_of("fx").unwrap();
    let seq = s.content_of("seq").unwrap();
    let pad = s.content_of("constellation").unwrap();
    let keys = s.content_of("keys").unwrap();
    assert!(
        fx.x < seq.x && seq.right() < pad.x,
        "{fx:?} {seq:?} {pad:?}"
    );
    assert!(keys.y > pad.bottom() && keys.w > 0.9 * ww as f32);
    // Les macros derriere la Source.
    v.show_panel("macros");
    b.shot(&mut v, &d, "his_1786_macros");
    // Un menu, ses sous-menus et une infobulle dans son theme : la meme
    // langue que la WorkStation.
    use cp_ui::pop::{Entry, Pop};
    let menu = vec![
        Entry::head("Effect"),
        Entry::item(1, "Open")
            .icon(Icon::Maximize)
            .hint("Double-click"),
        Entry::check(2, "Detached", true),
        Entry::sub(
            "After insert",
            vec![
                Entry::check(10, "None", false),
                Entry::check(11, "All", true),
            ],
        ),
        Entry::item(3, "Off").enabled(false),
        Entry::Sep,
        Entry::item(4, "Delete").icon(Icon::Trash).danger(),
    ];
    let k = rect(&v, &Ctl::Js(panels::SEQ, panels::lane_base(2) + 18));
    v.open_pop(Pop::menu(1, menu, k.x, k.bottom()));
    b.shot(&mut v, &d, "his_1786_menu");
    let mut cv = Canvas::new(&mut b.s, &mut b.k);
    let tip = "MUT · 25 %\nMutation: at each loop, every step has this chance to be re-rolled (0 %: the loop never changes)";
    cp_ui::pop::draw_tip(
        &mut cv,
        &b.th,
        &mut b.t,
        tip,
        k.x + 12.0,
        k.bottom() + 220.0,
    );
    let path = std::env::temp_dir().join("cp_fxc_his_1786_tip.png");
    std::fs::write(&path, png::encode(&b.s)).unwrap();
    // Saisir un nom, confirmer.
    v.open_pop(Pop::ask(
        2,
        "Save the preset as",
        "Big one",
        "Save",
        600.0,
        300.0,
    ));
    b.shot(&mut v, &d, "his_1786_ask");
    v.open_pop(Pop::confirm(
        3,
        "Delete this preset?",
        "Delete",
        true,
        600.0,
        300.0,
    ));
    b.shot(&mut v, &d, "his_1786_confirm");
    v.pop = None;
    // SWING sur la premiere ligne du sequenceur : pas de place au-dessus
    // dans sa zone, la bulle passe dessous, entiere.
    v.show_panel("source");
    let sw = rect(&v, &Ctl::Js(panels::SEQ, 4));
    v.event(&mv(sw.cx(), sw.cy(), none()));
    v.layout(&d, &b.th, ww as f32, hh as f32);
    let (br, text) = v
        .items()
        .iter()
        .find_map(|i| match &i.look {
            Look::Bubble { text } => Some((i.r, text.clone())),
            _ => None,
        })
        .unwrap();
    assert!(!text.is_empty());
    assert!(br.y >= sw.bottom(), "dessous : {br:?} {sw:?}");
    b.shot(&mut v, &d, "his_1786_swing");
}

/// L'image entiere de l'etat courant, dessinee a neuf sur une autre surface.
fn full_px(b: &mut Bench, v: &View) -> Vec<u32> {
    let mut s = Surface::new(b.s.w, b.s.h);
    let mut cv = Canvas::new(&mut s, &mut b.k);
    v.draw(&mut cv, &mut b.t, &mut b.icons, &b.th);
    s.px
}

/// Une image comme le module la peint : toute, ou seulement ses rectangles
/// abimes (une passe de dessin par rectangle).
fn paint_frame(b: &mut Bench, v: &mut View, d: &Data) {
    let (w, h) = (b.s.w as f32, b.s.h as f32);
    v.layout(d, &b.th, w, h);
    let rects = v.damage().unwrap_or_else(|| vec![R::new(0.0, 0.0, w, h)]);
    for r in rects {
        let mut cv = Canvas::new(&mut b.s, &mut b.k);
        if cv.push_clip(r.x, r.y, r.w, r.h) {
            v.draw(&mut cv, &mut b.t, &mut b.icons, &b.th);
        }
        cv.pop_clip();
    }
}

/// Un survol (un petit bouton de voie, son voisin, SWING, plus rien) : ne
/// repeindre que les rectangles abimes donne exactement l'image entiere. La
/// bulle de valeur deborde de sa case : c'est un element a elle, la
/// comparaison des elements la voit (elle etait coupee a 7 px de haut).
#[test]
fn a_hover_repaints_the_value_bubble_whole() {
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = data(&w, &p);
    let mut b = Bench::new(1000, 560);
    b.th = his_theme();
    let mut v = View::new();
    v.show_panel("seq");
    paint_frame(&mut b, &mut v, &d);
    let knob = |v: &View, p: usize| rect(v, &Ctl::Js(panels::SEQ, p));
    let lane3 = panels::lane_base(3);
    let spots: Vec<Option<(f32, f32)>> = vec![
        Some((knob(&v, lane3 + 18).cx(), knob(&v, lane3 + 18).cy())),
        Some((knob(&v, lane3 + 19).cx(), knob(&v, lane3 + 19).cy())),
        Some((knob(&v, 4).cx(), knob(&v, 4).cy())),
        None,
    ];
    for (k, at) in spots.into_iter().enumerate() {
        let (x, y) = at.unwrap_or((-10.0, -10.0));
        v.event(&mv(x, y, none()));
        paint_frame(&mut b, &mut v, &d);
        let bubble = v
            .items()
            .iter()
            .find_map(|i| match &i.look {
                Look::Bubble { text } => Some((i.r, text.clone(), i.clip)),
                _ => None,
            })
            .expect("la bulle est toujours la");
        if let Some((x, y)) = at {
            // Au-dessus de sa case, entiere, hors de toute zone qui coupe.
            assert!(!bubble.1.is_empty(), "{k}");
            assert!(
                bubble.0.bottom() <= y && bubble.0.y >= 0.0,
                "{k} {:?}",
                bubble.0
            );
            assert!((bubble.0.cx() - x).abs() < 2.0, "{k}");
            assert_eq!(bubble.2, None);
            assert!(!bubble.1.contains("MUT"), "la valeur seule : {}", bubble.1);
        } else {
            assert!(bubble.1.is_empty());
        }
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
            let p = std::env::temp_dir().join("cp_fxc_partial.png");
            std::fs::write(&p, png::encode(&b.s)).unwrap();
        }
        assert_eq!(
            bad, 0,
            "survol {k} : {bad} pixels differents de l'image entiere"
        );
        if k == 0 {
            b.shot(&mut v, &d, "bubble");
        }
    }
}

/// Tirer un onglet : la place ou il tomberait est un calque ; la vue se
/// repeint toute tant qu'il bouge (il laissait des rectangles verts).
#[test]
fn a_dragged_tab_preview_repaints_whole_frames() {
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = data(&w, &p);
    let th = Theme::dark(1.0);
    let mut v = fx_view();
    v.layout(&d, &th, 1500.0, 820.0);
    v.layout(&d, &th, 1500.0, 820.0);
    assert_eq!(v.damage(), Some(vec![]));
    v.drop_preview = Some(R::new(10.0, 10.0, 100.0, 100.0));
    v.layout(&d, &th, 1500.0, 820.0);
    assert_eq!(v.damage(), None);
}

/// Un son de batterie (cretes 0..1) pour les planches.
fn kick_wave() -> Vec<f32> {
    (0..600)
        .map(|i| {
            let t = i as f32 / 600.0;
            let env = (1.0 - t).powi(3) * 0.85 + 0.08 * (t * 37.0).sin().abs();
            let grain = 0.6 + 0.4 * ((i * 7919) % 97) as f32 / 97.0;
            (env * grain).min(1.0)
        })
        .collect()
}

/// Rien ne se chevauche dans l'onglet Source, rien ne sort de sa bande ni
/// de la zone.
fn check_source_layout(v: &View, name: &str) {
    let items = v.items();
    let zone = items
        .iter()
        .find(|i| i.look == Look::Clip(3))
        .map(|i| i.r)
        .expect("la zone de la Source");
    let mine: Vec<&Item> = items.iter().filter(|i| i.clip == Some(3)).collect();
    let bands: Vec<R> = mine
        .iter()
        .filter(|i| {
            matches!(
                i.look,
                Look::Panel(crate::build::Shade::Well) | Look::Panel(crate::build::Shade::Lit)
            )
        })
        .map(|i| i.r)
        .collect();
    let ctl = |i: &&&Item| {
        i.ctl != Ctl::None
            && matches!(
                i.look,
                Look::Knob { .. }
                    | Look::Chip { .. }
                    | Look::Menu { .. }
                    | Look::Seg { .. }
                    | Look::Sample { .. }
                    | Look::Button { .. }
            )
    };
    let shown: Vec<&&Item> = mine.iter().filter(ctl).collect();
    for (k, a) in shown.iter().enumerate() {
        // Chaque controle se touche la ou il est dessine.
        let (cx, cy) = (a.r.cx(), a.r.cy());
        // (sauf sous la prise d'une couture, au bord).
        if zone.has(cx, cy) && cy < zone.bottom() - 2.0 {
            assert_eq!(v.hit(cx, cy), a.ctl, "{name}: {:?}", a.r);
        }
        assert!(
            a.r.x >= zone.x && a.r.right() <= zone.right() + 0.5,
            "{name}: {:?} hors de la zone {:?} {zone:?}",
            a.ctl,
            a.r
        );
        // Sous la rangee du haut, chaque controle est dans une bande.
        let top = matches!(
            a.ctl,
            Ctl::SourceOn
                | Ctl::SourceRemove
                | Ctl::OscCards(_)
                | Ctl::JsMenu(SRC, cp_source::p::SCALE)
        );
        if !top {
            assert!(
                bands.iter().any(|b| b.x <= a.r.x
                    && b.y <= a.r.y
                    && b.right() >= a.r.right()
                    && b.bottom() >= a.r.bottom()),
                "{name}: {:?} {:?} hors de sa bande",
                a.ctl,
                a.r
            );
        }
        for b in &shown[k + 1..] {
            let over = a.r.x < b.r.right() - 1.0
                && b.r.x < a.r.right() - 1.0
                && a.r.y < b.r.bottom() - 0.5
                && b.r.y < a.r.bottom() - 0.5;
            // Les parts d'un choix segmente partagent un bord.
            let seg = matches!(a.look, Look::Seg { .. }) && matches!(b.look, Look::Seg { .. });
            assert!(
                !over || seg,
                "{name}: {:?} {:?} chevauche {:?} {:?}",
                a.ctl,
                a.r,
                b.ctl,
                b.r
            );
        }
    }
    // Les textes des bandes restent dans leur bande (sous la rangee du haut,
    // qui peut passer a la ligne).
    let top = mine
        .iter()
        .filter(|i| matches!(i.ctl, Ctl::SourceOn | Ctl::OscCards(_) | Ctl::SourceRemove))
        .map(|i| i.r.bottom())
        .fold(zone.y, f32::max);
    for t in mine.iter().filter(|i| matches!(i.look, Look::Text { .. })) {
        if t.r.y < top {
            continue;
        }
        assert!(
            bands.iter().any(|b| b.x <= t.r.x
                && b.right() >= t.r.right()
                && b.y <= t.r.y
                && b.bottom() >= t.r.bottom()),
            "{name}: le texte {:?} {:?} hors de sa bande",
            t.look,
            t.r
        );
    }
}

/// La Source v0.3 dans les trois tailles de la maquette (Main 1000 x 560,
/// Small 760 x 480, Wide 1440 x 820), dans le theme de Cedric : CP Source
/// posee (des notes, deux couches OSC et WAVE), en bourdon (une couche
/// SAMPLE et son onde, LOOP, SNAP), absente. Plus la Source seule a la
/// taille de la maquette (960 x 520) : `cp_fxc_src3_*.png`.
#[test]
fn the_source_v03_boards() {
    use cp_source::{PARAMS, g, layer_param, layer_x, p, x};
    let w = world();
    let p_ = plan(&w.t, &chain(), &Ctx::default());
    let base = || Js {
        raw: PARAMS.iter().map(|(_, v)| *v).collect(),
        norm: PARAMS.iter().map(|(_, v)| *v).collect(),
        enabled: true,
    };
    // Des notes : A en OSC (unisson : Spread), B en WAVE (du bruit : Color).
    let mut notes = base();
    notes.norm[p::B_ON] = 1.0;
    notes.norm[layer_param(0, g::VOICES)] = 0.33;
    notes.norm[layer_param(1, g::MODE)] = 0.3;
    notes.norm[layer_param(1, g::POSITION)] = 0.4;
    notes.norm[layer_x(1, x::NOISE)] = 0.3;
    notes.norm[p::VOICES_OUT] = 3.0 / 16.0;
    notes.norm[p::CUTOFF] = 0.62;
    notes.norm[p::RESO] = 0.2;
    // Un bourdon : A en SAMPLE, sa boucle, le calage sur une gamme.
    let mut drone = base();
    drone.norm[p::TRIGGER] = 0.75;
    drone.norm[p::GATE] = 1.0;
    drone.norm[p::GATE_SYNC] = 0.55;
    drone.norm[layer_param(0, g::MODE)] = 0.6;
    drone.norm[layer_param(0, g::START)] = 0.08;
    drone.norm[layer_param(0, g::LENGTH)] = 0.74;
    drone.norm[layer_param(0, g::LOOP)] = 1.0;
    drone.norm[layer_x(0, x::LOOP_START)] = 0.25;
    drone.norm[layer_x(0, x::LOOP_END)] = 0.9;
    drone.norm[layer_x(0, x::SNAP)] = 1.0;
    drone.norm[p::SCALE] = 3.5 / 17.0;
    drone.norm[p::FILTER_TYPE] = 2.5 / 6.0;
    drone.norm[p::ENV_OUT] = 0.6;
    let wave = kick_wave();
    let guids = Guids {
        source: Some("{SRC}".into()),
        ..Guids::default()
    };
    let d_notes = Data {
        source: Some(&notes),
        guids: guids.clone(),
        ..data(&w, &p_)
    };
    let d_drone = Data {
        source: Some(&drone),
        source_samples: ["Kick 01.wav", "", ""],
        source_waves: [&wave, &[], &[]],
        guids: guids.clone(),
        ..data(&w, &p_)
    };
    let d_none = data(&w, &p_);
    for (size, ww, hh) in [
        ("main", 1000, 560),
        ("small", 760, 480),
        ("wide", 1440, 820),
    ] {
        let mut b = Bench::new(ww, hh);
        b.th = his_theme();
        let mut v = View::new();
        v.layout(&d_notes, &b.th, ww as f32, hh as f32);
        v.show_panel("source");
        for (variant, d) in [
            ("notes", &d_notes),
            ("drone", &d_drone),
            ("absent", &d_none),
        ] {
            let name = format!("src3_{size}_{variant}");
            b.shot(&mut v, d, &name);
            check_source_layout(&v, &name);
        }
        // Toutes les bandes ouvertes (l'accordeon deplie).
        v.src_open = 0xff;
        let name = format!("src3_{size}_open");
        b.shot(&mut v, &d_drone, &name);
        check_source_layout(&v, &name);
    }
    // La Source seule, a la taille de la maquette (960 x 520 dedans).
    let mut b = Bench::new(984, 593);
    b.th = his_theme();
    let mut v = View::new();
    v.layout_class = 1;
    v.layout = cp_ui::layout::Layout::from_text("tabs(source)").unwrap();
    v.layouts[1] = v.layout.clone();
    for (variant, d) in [
        ("notes", &d_notes),
        ("drone", &d_drone),
        ("absent", &d_none),
    ] {
        let name = format!("src3_mock960_{variant}");
        b.shot(&mut v, d, &name);
        check_source_layout(&v, &name);
    }
    let zone = v
        .items()
        .iter()
        .find(|i| i.look == Look::Clip(3))
        .unwrap()
        .r;
    assert!((zone.w - 970.0).abs() < 2.0, "{zone:?}");
    // Etroite (moins de 460 px) : empilee si elle tient, sinon l'accordeon.
    for (hh, kind) in [(2000, "stack"), (900, "accordion")] {
        let mut b = Bench::new(440, hh);
        b.th = his_theme();
        let mut v = View::new();
        v.layout_class = 0;
        v.layout = cp_ui::layout::Layout::from_text("tabs(source)").unwrap();
        v.layouts[0] = v.layout.clone();
        for (variant, d) in [("notes", &d_notes), ("drone", &d_drone)] {
            let name = format!("src3_narrow_{kind}_{variant}");
            b.shot(&mut v, d, &name);
            check_source_layout(&v, &name);
            let folds = v
                .items()
                .iter()
                .any(|i| matches!(i.ctl, Ctl::SourceFold(_)));
            assert_eq!(folds, kind == "accordion", "{name}");
        }
    }
}

/// Un double-clic au point (x, y) : (premier appui, premier lacher, second
/// appui, second lacher), comme Windows les envoie.
fn double_click(v: &mut View, x: f32, y: f32, m: Mods) -> [Option<Act>; 4] {
    [
        v.event(&down(x, y, Button::Left, m)),
        v.event(&up(x, y, Button::Left, m)),
        v.event(&Ev::Down {
            x,
            y,
            b: Button::Left,
            dbl: true,
            mods: m,
        }),
        v.event(&up(x, y, Button::Left, m)),
    ]
}

/// Les boutons qu'on peut toucher : allumes, leur centre dans leur zone qui
/// defile, rien de pose par-dessus (une pastille).
fn touchable_knobs(v: &View) -> Vec<(Ctl, f32, f32)> {
    let mut out: Vec<(Ctl, f32, f32)> = Vec::new();
    for it in v.items() {
        let Look::Knob { enabled: true, .. } = it.look else {
            continue;
        };
        let (x, y) = (it.r.cx(), it.r.cy());
        if it.ctl == Ctl::None || v.hit(x, y) != it.ctl || out.iter().any(|o| o.0 == it.ctl) {
            continue;
        }
        out.push((it.ctl.clone(), x, y));
    }
    out
}

/// Le genre d'un bouton (pour dire lesquels un test a touches).
fn knob_kind(c: &Ctl) -> &'static str {
    match c {
        Ctl::Knob(_) => "effect",
        Ctl::Js(SRC, _) => "source",
        Ctl::Js(panels::SEQ, _) => "sequencer",
        Ctl::Macro(_) => "macro",
        Ctl::ShapeKnob(_) => "shape",
        Ctl::PadField(_) => "pad",
        _ => "other",
    }
}

#[test]
fn a_double_click_resets_every_knob() {
    use cp_source::PARAMS;
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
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
    let th = Theme::dark(1.0);
    let mut v = fx_view();
    v.src_open = 0xff;
    let mut seen = std::collections::BTreeSet::new();
    // (panneau, modulateur choisi) : EFFECTS, la Source, le sequenceur, les
    // macros, le pad, l'editeur d'une boucle, celui d'une enveloppe.
    for (panel, sel) in [
        ("fx", 0),
        ("source", 0),
        ("seq", 0),
        ("macros", 0),
        ("constellation", 0),
        ("mods", 301),
        ("mods", 304),
    ] {
        let d = Data {
            source: Some(&src),
            guids: guids.clone(),
            ..data(&w, &p)
        };
        v.show_panel(panel);
        v.sel_slot = sel;
        v.layout(&d, &th, 1500.0, 820.0);
        let knobs = touchable_knobs(&v);
        assert!(!knobs.is_empty(), "{panel} {sel}");
        for (c, x, y) in knobs {
            // Le premier clic ne tourne rien ; le second rend le defaut.
            let a = double_click(&mut v, x, y, none());
            assert_eq!(
                a,
                [None, None, Some(Act::Reset(c.clone())), None],
                "{panel} {sel} {c:?}"
            );
            assert!(!v.dragging(), "{c:?} : aucun geste ne reste");
            seen.insert(knob_kind(&c));
        }
    }
    for k in ["effect", "source", "sequencer", "macro", "shape", "pad"] {
        assert!(seen.contains(k), "{k} : {seen:?}");
    }
}

#[test]
fn alt_and_shift_keep_their_gestures_on_a_double_click() {
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = data(&w, &p);
    let th = Theme::dark(1.0);
    let mut v = fx_view();
    v.layout(&d, &th, 1500.0, 820.0);
    let k = Ctl::Knob(pkey("{A}", 3));
    let r = rect(&v, &k);
    for m in [
        Mods {
            alt: true,
            ..Mods::default()
        },
        Mods {
            shift: true,
            ..Mods::default()
        },
    ] {
        let a = double_click(&mut v, r.cx(), r.cy(), m);
        assert!(
            !a.iter().any(|x| matches!(x, Some(Act::Reset(_)))),
            "{m:?} : {a:?}"
        );
        // Alt+clic relache ses sources, Shift+clic les contourne : deux fois.
        assert_eq!(a[1], Some(Act::Click(k.clone(), m)));
        assert_eq!(a[3], Some(Act::Click(k.clone(), m)));
    }
    // Un bouton eteint (les macros sans bridge) ne rend rien.
    let d = Data {
        bridge: false,
        ..data(&w, &p)
    };
    v.show_panel("macros");
    v.layout(&d, &th, 1500.0, 820.0);
    let r = rect(&v, &Ctl::Macro(1));
    assert_eq!(
        double_click(&mut v, r.cx(), r.cy(), none()),
        [None, None, None, None]
    );
}

#[test]
fn a_double_click_on_the_pad_range_opens_it_fully() {
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = data(&w, &p);
    let th = Theme::dark(1.0);
    let mut v = fx_view();
    v.show_panel("constellation");
    v.layout(&d, &th, 1500.0, 820.0);
    let r = rect(&v, &Ctl::GRange);
    let a = double_click(&mut v, r.cx(), r.cy(), none());
    assert_eq!(a[2], Some(Act::Reset(Ctl::GRange)), "{a:?}");
    assert!(!v.dragging());
}

/// Un reglage de CP Source qu'un LFO mene : a chaque image, seuls la source
/// (`Data::src`) et la valeur jouee posee par le module dans la copie
/// (`Data::source`) changent. Le bouton garde sa base, son point suit la
/// source, le dessin de sa bande suit la valeur jouee ; seule une partie de
/// la fenetre se repeint.
#[test]
fn a_modulated_source_knob_and_its_drawing_follow_every_frame() {
    use cp_source::{PARAMS, p};
    let mut w = world();
    let mut ps = PState {
        sel: true,
        base: 0.5,
        range: 0.5,
        ..PState::default()
    };
    ps.add_source(301).unwrap();
    w.t.params.insert(pkey("{SRC}", p::CUTOFF), ps);
    let pl = plan(&w.t, &chain(), &Ctx::default());
    let mut src = Js {
        raw: PARAMS.iter().map(|(_, v)| *v).collect(),
        norm: PARAMS.iter().map(|(_, v)| *v).collect(),
        enabled: true,
    };
    let guids = Guids {
        source: Some("{SRC}".into()),
        ..Guids::default()
    };
    let th = Theme::dark(1.0);
    let mut v = fx_view();
    v.show_panel("source");
    v.src_open = 0xff;
    let k = Ctl::Js(SRC, p::CUTOFF);
    let mut frames: Vec<(f64, Option<f64>, Vec<Look>)> = Vec::new();
    for (i, lfo) in [0.2, 0.2, 0.8].into_iter().enumerate() {
        w.src.insert(301, lfo);
        // Ce que le module pose a chaque image : base + profondeur x ecart.
        let live = 0.5 + 0.5 * (lfo - 0.5);
        src.norm[p::CUTOFF] = live;
        src.raw[p::CUTOFF] = live;
        let d = Data {
            source: Some(&src),
            guids: guids.clone(),
            ..data(&w, &pl)
        };
        v.layout(&d, &th, 1500.0, 820.0);
        let (kv, dot) = match v
            .items()
            .iter()
            .rev()
            .find(|it| it.ctl == k)
            .map(|it| &it.look)
        {
            Some(Look::Knob { v, live, .. }) => (*v, *live),
            other => panic!("{other:?}"),
        };
        let disps = v
            .items()
            .iter()
            .filter(|it| matches!(it.look, Look::Display(_)))
            .map(|it| it.look.clone())
            .collect();
        frames.push((kv, dot, disps));
        if i == 1 {
            assert_eq!(
                v.damage(),
                Some(vec![]),
                "rien n'a bouge : rien a repeindre"
            );
        }
    }
    let (a, b) = (&frames[1], &frames[2]);
    assert_eq!(a.0, 0.5, "le bouton montre sa base");
    assert_eq!(b.0, 0.5);
    assert_ne!(a.1, b.1, "le point suit la source");
    assert_ne!(a.2, b.2, "le dessin du filtre suit la valeur jouee");
    let dmg = v.damage().expect("une partie seulement");
    let area: f32 = dmg.iter().map(|r| r.w * r.h).sum();
    assert!(area < 0.3 * 1500.0 * 820.0, "{area} {dmg:?}");
}

/// UN BOUTON DE LA SOURCE SOUS LE PAD (ROLL les y met) : il montre sa base,
/// l'anneau de sa course, le point que le pad joue, et dit quel axe le mene ;
/// un geste et la molette partent de la base, pas de la valeur jouee.
#[test]
fn a_source_knob_under_the_pad_is_dressed_and_turns_from_its_base() {
    use cp_source::{PARAMS, layer_param, p};
    let mut w = world();
    let follow = |t: &mut Track, key: String, x: bool| {
        t.params.insert(
            key,
            PState {
                sel: true,
                base: 0.5,
                range: 0.4,
                x,
                y: !x,
                ..PState::default()
            },
        );
    };
    let pitch = layer_param(0, cp_source::g::PITCH);
    follow(&mut w.t, pkey("{SRC}", p::CUTOFF), true);
    follow(&mut w.t, pkey("{SRC}", cp_source::link_target(pitch)), true);
    follow(
        &mut w.t,
        pkey("{BR}", cp_fxc::slots::bridge::MACRO_IN),
        false,
    );
    (w.t.pad.x, w.t.pad.y) = (0.9, 0.3);
    let pl = plan(&w.t, &chain(), &Ctx::default());
    let mut src = Js {
        raw: PARAMS.iter().map(|(_, v)| *v).collect(),
        norm: PARAMS.iter().map(|(_, v)| *v).collect(),
        enabled: true,
    };
    // Ce que le module pose dans la copie : la valeur jouee.
    let played = 0.5 + 0.4 * (0.9 - 0.5);
    src.norm[p::CUTOFF] = played;
    src.raw[p::CUTOFF] = played;
    let guids = Guids {
        source: Some("{SRC}".into()),
        bridge: Some("{BR}".into()),
        ..Guids::default()
    };
    let d = Data {
        source: Some(&src),
        guids: guids.clone(),
        ..data(&w, &pl)
    };
    let th = Theme::dark(1.0);
    let mut v = fx_view();
    v.show_panel("source");
    v.src_open = 0xff;
    Bench::new(1500, 1300).shot(&mut v, &d, "source_pad");
    v.layout(&d, &th, 1500.0, 1300.0);
    let item = |v: &View, c: &Ctl| {
        let i = v.items().iter().rev().find(|i| &i.ctl == c).unwrap();
        match &i.look {
            Look::Knob { v, rings, live, .. } => (*v, rings.clone(), *live, i.tip.clone(), i.r),
            other => panic!("{other:?}"),
        }
    };
    let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-6, "{a} {b}");
    let cut = Ctl::Js(SRC, p::CUTOFF);
    let (kv, rings, live, tip, r) = item(&v, &cut);
    near(kv, 0.5);
    near(live.unwrap(), played);
    assert_eq!(rings.len(), 1);
    near(rings[0].lo, 0.3);
    near(rings[0].hi, 0.7);
    assert!(tip.contains("Pad X  +40 %"), "{tip}");
    assert!(tip.contains("release") && !tip.contains("bypass"), "{tip}");
    // Le geste et la molette, depuis la base.
    v.event(&down(r.cx(), r.cy(), Button::Left, none()));
    let a = v.event(&mv(r.cx(), r.cy() - 25.0, none()));
    match a {
        Some(Act::Value(c, x)) => {
            assert_eq!(c, cut);
            near(x, 0.6);
        }
        other => panic!("{other:?}"),
    }
    v.event(&up(r.cx(), r.cy() - 25.0, Button::Left, none()));
    match v.event(&Ev::Wheel {
        x: r.cx(),
        y: r.cy(),
        dx: 0.0,
        dy: 1.0,
        mods: none(),
    }) {
        Some(Act::Value(c, x)) => {
            assert_eq!(c, cut);
            near(x, 0.52);
        }
        other => panic!("{other:?}"),
    }
    // PITCH, mene par son PITCH MOD (deux fois plus large) : autour de sa
    // propre valeur, a son echelle.
    let (kv, rings, live, _, _) = item(&v, &Ctl::Js(SRC, pitch));
    near(kv, PARAMS[pitch].1);
    near(rings[0].hi - rings[0].lo, 0.8);
    near(live.unwrap(), kv + 0.8 * 0.4);
    // Une macro sous l'axe Y.
    v.show_panel("macros");
    v.layout(&d, &th, 1500.0, 1300.0);
    let (kv, _, live, tip, _) = item(&v, &Ctl::Macro(1));
    near(kv, 0.5);
    near(live.unwrap(), 0.5 + 0.4 * (0.3 - 0.5));
    assert!(tip.contains("Pad Y"), "{tip}");
    // Plus suivi : le bouton redevient celui de sa valeur, nu.
    w.t.params.get_mut(&pkey("{SRC}", p::CUTOFF)).unwrap().sel = false;
    let d = Data {
        source: Some(&src),
        guids,
        ..data(&w, &pl)
    };
    v.show_panel("source");
    v.layout(&d, &th, 1500.0, 1300.0);
    let (kv, rings, live, tip, _) = item(&v, &cut);
    near(kv, played);
    assert!(
        rings.is_empty() && live.is_none() && !tip.contains("Pad X"),
        "{tip}"
    );
}

/// Deux reglages de CP Source menes par un LFO (CUTOFF, ATTACK), l'onglet
/// Source devant : ce que coute une image (reconstruction, comparaison,
/// dessin des zones abimees, comme le module les peint) quand seul le point
/// des boutons suit la source (la copie relue au battement : l'ancienne
/// cadence des dessins) et quand les dessins des bandes la suivent aussi (la
/// valeur jouee posee a chaque image). Mesure ; `--ignored --nocapture`.
#[test]
#[ignore]
fn le_cout_d_une_image_de_source_modulee() {
    use cp_source::{PARAMS, p};
    let mut w = world();
    for k in [p::CUTOFF, p::ATTACK] {
        let mut ps = PState {
            sel: true,
            base: 0.5,
            range: 0.5,
            ..PState::default()
        };
        ps.add_source(301).unwrap();
        w.t.params.insert(pkey("{SRC}", k), ps);
    }
    let pl = plan(&w.t, &chain(), &Ctx::default());
    let guids = Guids {
        source: Some("{SRC}".into()),
        ..Guids::default()
    };
    for (sw, sh) in [(1500, 820), (2560, 1300)] {
        for follow in [false, true] {
            let mut b = Bench::new(sw, sh);
            let mut v = fx_view();
            v.show_panel("source");
            v.src_open = 0xff;
            let mut src = Js {
                raw: PARAMS.iter().map(|(_, v)| *v).collect(),
                norm: PARAMS.iter().map(|(_, v)| *v).collect(),
                enabled: true,
            };
            let (mut sum, mut worst, mut share, mut fulls) = (0.0f64, 0.0f64, 0.0f64, 0);
            let n = 40;
            for i in 0..n + 2 {
                let lfo = 0.5 + 0.5 * (i as f64 * 0.37).sin();
                w.src.insert(301, lfo);
                if follow {
                    for k in [p::CUTOFF, p::ATTACK] {
                        src.norm[k] = 0.5 + 0.5 * (lfo - 0.5);
                        src.raw[k] = src.norm[k];
                    }
                }
                let d = Data {
                    source: Some(&src),
                    guids: guids.clone(),
                    ..data(&w, &pl)
                };
                let t0 = std::time::Instant::now();
                v.layout(&d, &b.th, sw as f32, sh as f32);
                v.layout_pop(&b.th, &mut b.t);
                let dmg = v.damage();
                let rects: Vec<R> = match &dmg {
                    None => vec![R::new(0.0, 0.0, sw as f32, sh as f32)],
                    Some(r) => r.clone(),
                };
                for r in &rects {
                    let mut cv = Canvas::new(&mut b.s, &mut b.k);
                    if cv.push_clip(r.x, r.y, r.w, r.h) {
                        v.draw(&mut cv, &mut b.t, &mut b.icons, &b.th);
                    }
                }
                let ms = t0.elapsed().as_secs_f64() * 1000.0;
                if i >= 2 {
                    sum += ms;
                    worst = worst.max(ms);
                    share +=
                        rects.iter().map(|r| (r.w * r.h) as f64).sum::<f64>() / (sw * sh) as f64;
                    fulls += dmg.is_none() as usize;
                }
            }
            println!(
                "{sw}x{sh} {} : {:.2} ms en moyenne, {worst:.2} au pire, {:.1} % repeints, {fulls} images entieres",
                if follow {
                    "dessins a chaque image"
                } else {
                    "point seul"
                },
                sum / n as f64,
                100.0 * share / n as f64
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Le sequenceur en grand : une voie ouverte, ce que le JSFX joue
// ---------------------------------------------------------------------------

/// Le JSFX du sequenceur, tel que le module l'installe.
const SEQ_JSFX: &str =
    include_str!("../../cp_module/src/fxc_jsfx/FX Constellation - Sequencer.jsfx");

/// Le sequenceur de la maquette `SeqLanes` : do mineur, octave 4, ses pas.
fn mock_seq() -> Js {
    let mut j = Js {
        raw: vec![0.0; 231],
        norm: vec![0.5; 231],
        enabled: true,
    };
    j.raw[0] = 1.0;
    j.raw[3] = 2.0;
    j.raw[7] = 2.0;
    j.raw[8] = 4.0;
    j.raw[11] = 1.0;
    j.raw[220] = 1.0;
    j.raw[223] = 1.0;
    let trig = [1, 1, 0, 1, 1, 0, 1, 0, 1, 1, 0, 1, 1, 0, 1, 1];
    // Les demi-tons de la maquette en degres de do mineur.
    let pitch = [0, 4, 2, 6, 4, 0, 9, 7, 3, 4, 2, 11, 7, 6, 4, 2];
    let oct = [0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, -1];
    let vel = [
        0.9, 0.6, 0.7, 1.0, 0.6, 0.8, 0.9, 0.55, 0.95, 0.6, 0.7, 1.0, 0.6, 0.8, 0.9, 0.6,
    ];
    let gate = [
        0.7, 0.5, 0.6, 0.8, 0.5, 0.6, 0.9, 0.4, 0.7, 0.5, 0.6, 0.8, 0.5, 0.6, 0.9, 0.4,
    ];
    let chance = [
        1.0, 1.0, 0.5, 1.0, 1.0, 0.5, 1.0, 0.75, 1.0, 1.0, 0.5, 1.0, 1.0, 0.5, 1.0, 0.75,
    ];
    let slide = [0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0];
    let ma = [
        0.2, 0.4, 0.6, 0.8, 1.0, 0.8, 0.6, 0.4, 0.2, 0.4, 0.6, 0.8, 1.0, 0.8, 0.6, 0.4,
    ];
    let mb = [
        0.5, 0.1, 0.9, 0.3, 0.7, 0.2, 0.6, 1.0, 0.4, 0.8, 0.1, 0.5, 0.9, 0.3, 0.6, 0.2,
    ];
    for l in 0..9 {
        let b = panels::lane_base(l);
        for k in 0..16 {
            j.raw[b + k] = match l {
                0 => trig[k] as f64,
                1 => pitch[k] as f64,
                2 => oct[k] as f64,
                3 => (vel[k] * 127.0_f64).round(),
                4 => (gate[k] * 100.0_f64).round(),
                5 => (chance[k] * 100.0_f64).round(),
                6 => slide[k] as f64,
                7 => ma[k],
                _ => mb[k],
            };
        }
        j.raw[b + 16] = 16.0;
        j.raw[b + 17] = 4.0;
        j.raw[b + 19] = 50.0;
        let (lo, hi) = match l {
            0 => (0.0, 0.75),
            1 => (0.0, 14.0),
            2 => (-1.0, 1.0),
            3 => (70.0, 127.0),
            4 => (25.0, 90.0),
            5 => (50.0, 100.0),
            6 => (0.0, 0.2),
            _ => (0.0, 1.0),
        };
        j.raw[b + 20] = lo;
        j.raw[b + 21] = hi;
    }
    j
}

/// Le JSFX lu dans son texte : la table `seq_mask` (« sc < 1.5 ? 2741 : »,
/// puis le dernier cas).
fn jsfx_masks() -> Vec<u32> {
    let body = SEQ_JSFX
        .split("function seq_mask(sc) (")
        .nth(1)
        .expect("seq_mask dans le JSFX");
    let body = &body[..body.find(");").unwrap()];
    let mut out = Vec::new();
    for line in body.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let m = match line.split_once('?') {
            Some((_, rest)) => rest.trim().trim_end_matches(':').trim(),
            None => line.trim_end_matches(';').trim(),
        };
        out.push(m.parse::<u32>().expect(line));
    }
    out
}

/// `deg_semi` du JSFX, recopie ligne a ligne (la table `DEG` remplie par
/// `seq_degs`).
fn jsfx_note(mask: u32, oct: f64, root: f64, transp: f64, d: f64) -> i32 {
    let mut deg = Vec::new();
    for k in 0..12 {
        if (mask >> k) & 1 == 1 {
            deg.push(k as f64);
        }
    }
    let ndeg = deg.len() as f64;
    let tonic = 12.0 * ((oct + 0.5).floor() + 1.0) + (root + 0.5).floor();
    let d = (d + 0.5).floor();
    let oc = (d / ndeg).floor();
    let i = d - oc * ndeg;
    let semi = oc * 12.0 + deg[i as usize];
    let nt = (tonic + semi + (transp + 0.5).floor() + 0.5).floor();
    nt.clamp(0.0, 127.0) as i32
}

#[test]
fn the_scales_and_the_law_are_those_of_the_jsfx() {
    // La table des gammes, lue dans le JSFX.
    assert_eq!(jsfx_masks(), panels::SEQ_MASKS.to_vec());
    // La loi qu'on reproduit : si le JSFX la change, la vue doit suivre.
    for line in [
        "tonic = 12 * (floor(seq_oct + 0.5) + 1) + rt;",
        "transp = floor(seq_transp + 0.5);",
        "  d = floor(d + 0.5);\r\n  oc = floor(d / NDEG);\r\n  i = d - oc * NDEG;\r\n  oc * 12 + DEG[i];",
        "nt = tonic + ch_under(deg_semi(sp(1, POS[1])), tT) + 12 * floor(sp(2, POS[2]) + 0.5) + transp + in_tr;",
        "nt = floor(nt + 0.5);",
        "slider43:l1_s0=0<-7,14,1>Pitch 1",
    ] {
        let found = SEQ_JSFX.contains(line) || SEQ_JSFX.contains(&line.replace("\r\n", "\n"));
        assert!(found, "le JSFX a change : {line}");
    }
}

/// Chaque degre de chaque gamme, a chaque tonique : la rangee qu'on vise
/// rend le degre, le degre devient le 0..1 qu'ecrit la vue, le module le
/// ramene au meme degre, et le JSFX joue la note que la rangee nomme.
#[test]
fn a_pitch_row_plays_the_note_it_names() {
    let mut j = mock_seq();
    for sc in 0..16usize {
        for (root, oct, transp) in [
            (0.0, 4.0, 0.0),
            (3.0, 3.0, 0.0),
            (9.0, 5.0, -2.0),
            (11.0, 0.0, 5.0),
        ] {
            j.raw[7] = sc as f64;
            j.raw[6] = root;
            j.raw[8] = oct;
            j.raw[9] = transp;
            let t = panels::Tonal::of(&j);
            let ru = panels::Ruler::open(panels::PITCH, -7.0, 14.0, 160.0, 12.0);
            let mut last_y = f32::MAX;
            for d in -7..=14 {
                let y = ru.y_of(d as f64);
                // Des rangees a pas egal, du bas vers le haut.
                assert!(y < last_y);
                last_y = y;
                for dy in [-0.4, 0.0, 0.4] {
                    let got = ru.raw_at(y + dy * ru.px_per_unit(), true);
                    assert_eq!(got, d as f64, "gamme {sc} degre {d} ({dy})");
                }
                let v = ru.norm(d as f64);
                let raw = panels::lane_raw(panels::PITCH, v);
                assert_eq!(raw, d as f64, "aller-retour gamme {sc} degre {d}");
                let want = jsfx_note(panels::SEQ_MASKS[sc], oct, root, transp, raw);
                assert_eq!(t.note(raw), want, "gamme {sc} tonique {root} degre {d}");
            }
        }
    }
    // Do mineur, octave 4 (la maquette) : les noms et la bulle.
    let j = mock_seq();
    let t = panels::Tonal::of(&j);
    assert!(t.flats);
    let names: Vec<String> = (0..=7).map(|d| t.label(d)).collect();
    assert_eq!(names, ["C4", "D", "E♭", "F", "G", "A♭", "B♭", "C5"]);
    assert_eq!(t.text(4.0), "G4 · +7 st");
    assert_eq!(t.text(9.0), "E♭5 · +15 st");
    assert_eq!(t.text(-1.0), "B♭3 · -2 st");
    // Sol majeur s'ecrit en dieses, fa majeur en bemols.
    let mut j = mock_seq();
    j.raw[7] = 1.0;
    j.raw[6] = 7.0;
    let t = panels::Tonal::of(&j);
    assert_eq!(t.label(6), "F#");
    j.raw[6] = 5.0;
    assert_eq!(panels::Tonal::of(&j).label(3), "B♭");
    // En arpege, PITCH est un rang dans l'accord.
    j.raw[10] = 2.0;
    assert_eq!(panels::Tonal::of(&j).text(3.0), "Tone +3");
}

/// Toute valeur d'une voie revient a elle-meme par le geste (le 0..1 de la
/// vue, la loi du module).
#[test]
fn every_lane_value_round_trips() {
    for (l, lane) in panels::LANES.iter().enumerate() {
        if lane.int {
            let mut raw = lane.min;
            while raw <= lane.max {
                let back = panels::lane_raw(l, panels::lane_norm(l, raw));
                assert_eq!(back, raw, "{} {raw}", lane.name);
                raw += 1.0;
            }
        } else {
            for k in 0..=1000 {
                let raw = k as f64 / 1000.0;
                let back = panels::lane_raw(l, panels::lane_norm(l, raw));
                assert!((back - raw).abs() < 1e-12, "{} {raw}", lane.name);
            }
        }
    }
}

/// L'aimant : VEL par 5 % de 127 (64, 95, 127...), GATE par 5, MOD par
/// 0,05 ; sans lui, la resolution de la voie ; jamais hors de la course.
#[test]
fn the_snap_lands_on_its_grid() {
    let ru = panels::Ruler::open(3, 0.0, 0.0, 160.0, 12.0);
    assert_eq!((ru.lo, ru.hi), (1.0, 127.0));
    let at = |raw: f64| ru.y_of(raw);
    assert_eq!(ru.raw_at(at(66.0), true), 64.0);
    assert_eq!(ru.raw_at(at(66.0), false), 66.0);
    assert_eq!(ru.raw_at(at(97.0), true), 95.0);
    assert_eq!(ru.raw_at(at(126.0), true), 127.0);
    assert_eq!(ru.raw_at(at(2.0), true), 1.0);
    assert_eq!(ru.raw_at(0.0, true), 127.0);
    assert_eq!(ru.raw_at(500.0, true), 1.0);
    let gate = panels::Ruler::open(4, 0.0, 0.0, 160.0, 12.0);
    assert_eq!(gate.raw_at(gate.y_of(52.6), true), 55.0);
    assert_eq!(gate.raw_at(gate.y_of(52.6), false), 53.0);
    let m = panels::Ruler::open(7, 0.0, 0.0, 160.0, 12.0);
    assert!((m.raw_at(m.y_of(0.62), true) - 0.6).abs() < 1e-9);
    assert!((m.raw_at(m.y_of(0.62), false) - 0.62).abs() < 0.01);
    // OCT : une rangee par octave, toujours entiere.
    let o = panels::Ruler::open(panels::OCT, 0.0, 0.0, 160.0, 12.0);
    assert!(o.rows);
    assert_eq!(o.raw_at(o.y_of(1.3), false), 1.0);
}

/// La course montree de PITCH : de LO a HI, elargie a tout pas qui en sort,
/// au moins une octave de la gamme.
#[test]
fn the_pitch_range_holds_every_step() {
    let mut j = mock_seq();
    let b = panels::lane_base(panels::PITCH);
    assert_eq!(panels::pitch_range(&j, 7), (0.0, 14.0));
    j.raw[b + 3] = -3.0;
    assert_eq!(panels::pitch_range(&j, 7), (-3.0, 14.0));
    for k in 0..16 {
        j.raw[b + k] = 0.0;
    }
    j.raw[b + 20] = 2.0;
    j.raw[b + 21] = 2.0;
    assert_eq!(panels::pitch_range(&j, 7), (0.0, 7.0));
    j.raw[b + 20] = 12.0;
    j.raw[b + 21] = 13.0;
    assert_eq!(panels::pitch_range(&j, 7), (0.0, 13.0));
    assert_eq!(panels::pitch_range(&j, 12), (0.0, 13.0));
}

/// Une vue du sequenceur seul (la maquette : 1000 de large).
fn seq_only() -> View {
    let mut v = View::new();
    v.layout = cp_ui::layout::Layout::from_text("tabs(seq)").expect("le sequenceur seul");
    v.layouts = [v.layout.clone(), v.layout.clone(), v.layout.clone()];
    v
}

fn lane_rect(v: &View, l: u8) -> R {
    rect(v, &Ctl::SeqLane(l))
}

fn open_look(v: &View, l: u8) -> panels::LaneLook {
    match &v
        .items()
        .iter()
        .rev()
        .find(|i| i.ctl == Ctl::SeqLane(l))
        .unwrap()
        .look
    {
        Look::SeqLane(lk) => (**lk).clone(),
        x => panic!("{x:?}"),
    }
}

fn click(v: &mut View, x: f32, y: f32) -> Option<Act> {
    v.event(&down(x, y, Button::Left, none()));
    v.event(&up(x, y, Button::Left, none()))
}

/// Un clic sur le nom ouvre la voie en grand (170 px), un autre la replie ;
/// chaque piste garde la sienne ; un panneau court la garde lisible.
#[test]
fn a_lane_opens_on_its_name_and_each_track_keeps_its_own() {
    let w = world();
    let seq = mock_seq();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let mut d = Data {
        seq: Some(&seq),
        ..data(&w, &p)
    };
    d.guids.seq = Some("{SEQ1}".into());
    let th = his_theme();
    let mut v = seq_only();
    v.layout(&d, &th, 1000.0, 640.0);
    assert_eq!(v.focused_lane(), None);
    let compact = lane_rect(&v, 1);
    assert_eq!(compact.h, 24.0);
    let name = rect(&v, &Ctl::SeqFocus(1));
    assert_eq!(click(&mut v, name.cx(), name.cy()), Some(Act::Changed));
    v.layout(&d, &th, 1000.0, 640.0);
    assert_eq!(v.focused_lane(), Some(1));
    let open = lane_rect(&v, 1);
    assert_eq!(open.h, 170.0);
    // Les colonnes des pas ne bougent pas ; les autres voies restent
    // repliees.
    assert_eq!((open.x, open.w), (compact.x, compact.w));
    for l in [0u8, 2, 3, 8] {
        assert_eq!(lane_rect(&v, l).h, 24.0, "{l}");
    }
    // Une seule voie ouverte a la fois.
    let vel = rect(&v, &Ctl::SeqFocus(3));
    click(&mut v, vel.cx(), vel.cy());
    v.layout(&d, &th, 1000.0, 640.0);
    assert_eq!(v.focused_lane(), Some(3));
    assert_eq!(lane_rect(&v, 1).h, 24.0);
    // Une autre piste : rien d'ouvert ; on revient, VEL l'est encore.
    d.guids.seq = Some("{SEQ2}".into());
    v.layout(&d, &th, 1000.0, 640.0);
    assert_eq!(v.focused_lane(), None);
    d.guids.seq = Some("{SEQ1}".into());
    v.layout(&d, &th, 1000.0, 640.0);
    assert_eq!(v.focused_lane(), Some(3));
    // Un second clic la replie.
    let vel = rect(&v, &Ctl::SeqFocus(3));
    click(&mut v, vel.cx(), vel.cy());
    v.layout(&d, &th, 1000.0, 640.0);
    assert_eq!(v.focused_lane(), None);
    // Un panneau court : la voie ouverte se serre, jamais sous ce qu'il
    // faut pour viser (10 px par degre de PITCH, 120 px sinon) ; le panneau
    // defile alors jusqu'a elle.
    v.toggle_focus(3);
    v.layout(&d, &th, 1000.0, 470.0);
    let h = lane_rect(&v, 3).h;
    assert!((120.0..170.0).contains(&h), "{h}");
    v.layout(&d, &th, 1000.0, 300.0);
    assert_eq!(lane_rect(&v, 3).h, 120.0);
    v.toggle_focus(1);
    v.layout(&d, &th, 1000.0, 300.0);
    assert_eq!(lane_rect(&v, 1).h, 14.0 * 10.0 + 22.0);
    let zone = v
        .items()
        .iter()
        .find(|i| i.look == Look::Clip(4))
        .unwrap()
        .r;
    let lr = lane_rect(&v, 1);
    assert!(
        lr.y >= zone.y && lr.bottom() <= zone.bottom(),
        "{lr:?} {zone:?}"
    );
    assert!(v.scroll[4] > 0.0);
}

/// Peindre une voie PITCH ouverte : chaque pas croise prend le degre de sa
/// rangee (ceux qu'une souris rapide saute aussi) ; Shift part de la valeur
/// du pas, plus fin ; le double-clic rend le defaut ; la bulle dit la note.
#[test]
fn painting_an_open_pitch_lane_lands_on_degrees() {
    let w = world();
    let seq = mock_seq();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = Data {
        seq: Some(&seq),
        ..data(&w, &p)
    };
    let th = his_theme();
    let mut v = seq_only();
    v.toggle_focus(1);
    v.layout(&d, &th, 1000.0, 640.0);
    let r = lane_rect(&v, 1);
    let lk = open_look(&v, 1);
    let ru = lk.ruler.moved(r.y);
    let cw = r.w / 16.0;
    let lane = Ctl::SeqLane(1);
    let deg = |a: &Option<Act>| match a {
        Some(Act::Step(c, k, x)) if *c == lane => (*k, panels::lane_raw(1, *x)),
        a => panic!("{a:?}"),
    };
    // Sur la rangee du degre 5, un peu au-dessus : le degre 5.
    let a = v.event(&down(
        r.x + cw * 0.5,
        ru.y_of(5.0) - 2.0,
        Button::Left,
        none(),
    ));
    assert_eq!(deg(&a), (0, 5.0));
    // Le pas 4, d'un coup, sur le degre 9 : 1..3 en ligne droite.
    let a = v.event(&mv(r.x + cw * 4.5, ru.y_of(9.0) + 3.0, none()));
    assert_eq!(deg(&a), (4, 9.0));
    let skipped: Vec<(u8, f64)> = v
        .take_pending()
        .iter()
        .map(|a| deg(&Some(a.clone())))
        .collect();
    assert_eq!(skipped, vec![(1, 6.0), (2, 7.0), (3, 8.0)]);
    // La bulle suit le pas peint : la note que la rangee nomme.
    v.layout(&d, &th, 1000.0, 640.0);
    let bubble = v
        .items()
        .iter()
        .find_map(|i| match &i.look {
            Look::Bubble { text } => Some((i.r, text.clone())),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        bubble.1,
        panels::value_text(
            1,
            seq.raw[panels::lane_base(1) + 4],
            &panels::Tonal::of(&seq)
        )
    );
    assert!(bubble.0.bottom() <= r.y + lk.anchor_y(4, 1.0) - 5.0);
    assert_eq!(
        v.event(&up(r.x + cw * 4.5, 0.0, Button::Left, none())),
        Some(Act::End(lane.clone()))
    );
    // Shift : la valeur du pas d'abord, puis quatre fois plus fin.
    let k = 6usize;
    let cur = seq.raw[panels::lane_base(1) + k];
    let x = r.x + cw * (k as f32 + 0.5);
    let shift = Mods {
        shift: true,
        ..none()
    };
    let y0 = r.y + 100.0;
    assert_eq!(
        deg(&v.event(&down(x, y0, Button::Left, shift))),
        (k as u8, cur)
    );
    let per = ru.px_per_unit() * 4.0;
    let a = v.event(&mv(x, y0 - 2.2 * per, shift));
    assert_eq!(deg(&a), (k as u8, cur + 2.0));
    v.event(&up(x, y0, Button::Left, shift));
    // Le double-clic : le defaut du curseur (le module le lit au JSFX).
    let a = v.event(&Ev::Down {
        x,
        y: y0,
        b: Button::Left,
        dbl: true,
        mods: none(),
    });
    assert_eq!(
        a,
        Some(Act::Reset(Ctl::Js(panels::SEQ, panels::lane_base(1) + k)))
    );
}

/// Alt gomme les pas : une valeur revient a son defaut, un interrupteur
/// s'eteint ; les pas qu'une souris rapide saute aussi, un seul geste, et
/// la hauteur de la souris n'y fait rien.
#[test]
fn alt_erases_the_steps() {
    let w = world();
    let seq = mock_seq();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = Data {
        seq: Some(&seq),
        ..data(&w, &p)
    };
    let th = his_theme();
    let mut v = seq_only();
    let alt = Mods {
        alt: true,
        ..none()
    };
    let reset = |l: usize, k: usize| Act::Reset(Ctl::Js(panels::SEQ, panels::lane_base(l) + k));
    // PITCH repliee, puis ouverte ; Alt deux fois de suite aussi.
    for (open, dbl) in [(false, false), (true, false), (true, true)] {
        if open && v.focused_lane().is_none() {
            v.toggle_focus(1);
        }
        v.layout(&d, &th, 1000.0, 640.0);
        let r = lane_rect(&v, 1);
        let cw = r.w / 16.0;
        let a = v.event(&Ev::Down {
            x: r.x + cw * 2.5,
            y: r.cy(),
            b: Button::Left,
            dbl,
            mods: alt,
        });
        assert_eq!(a, Some(reset(1, 2)), "{open}");
        assert_eq!(v.event(&mv(r.x + cw * 2.6, r.y + 2.0, alt)), None);
        assert_eq!(
            v.event(&mv(r.x + cw * 5.5, r.y + 2.0, alt)),
            Some(reset(1, 5))
        );
        assert_eq!(v.take_pending(), vec![reset(1, 3), reset(1, 4)]);
        assert_eq!(
            v.event(&up(r.x + cw * 5.5, r.y, Button::Left, alt)),
            Some(Act::End(Ctl::SeqLane(1)))
        );
    }
    // Une voie a interrupteurs s'eteint, allumee ou non.
    let r = lane_rect(&v, 0);
    for k in 0..4u8 {
        let x = r.x + r.w * (k as f32 + 0.5) / 16.0;
        assert_eq!(
            v.event(&down(x, r.cy(), Button::Left, alt)),
            Some(Act::Step(Ctl::SeqLane(0), k, 0.0))
        );
        v.event(&up(x, r.cy(), Button::Left, alt));
    }
}

/// Le pad : Shift part du point (sans saut) et va dix fois plus fin ; Alt
/// enleve la zone. RANGE : Shift aussi.
#[test]
fn shift_is_fine_on_the_pad_and_alt_clears_its_zone() {
    let mut w = world();
    w.t.pad.x = 0.4;
    w.t.pad.y = 0.6;
    w.t.pad.gmin = 0.2;
    w.t.pad.gmax = 0.8;
    w.t.pad.zone = [0.0, 1.0, 0.0, 1.0];
    let p = plan(&w.t, &chain(), &Ctx::default());
    let th = his_theme();
    let mut v = fx_view();
    v.layout(&data(&w, &p), &th, 1500.0, 820.0);
    let r = rect(&v, &Ctl::Pad);
    let shift = Mods {
        shift: true,
        ..none()
    };
    let near = |a: Option<Act>, x: f64, y: f64| match a {
        Some(Act::PadPress(a, b) | Act::PadDrag(a, b)) => {
            assert!((a - x).abs() < 0.002 && (b - y).abs() < 0.002, "{a} {b}")
        }
        a => panic!("{a:?}"),
    };
    let (x, y) = (r.x + r.w * 0.1, r.y + r.h * 0.1);
    near(v.event(&down(x, y, Button::Left, shift)), 0.4, 0.6);
    let (x, y) = (x + r.w * 0.5, y + r.h * 0.5);
    near(v.event(&mv(x, y, shift)), 0.45, 0.55);
    // Shift relache en plein geste : il repart d'ici, a pleine vitesse.
    near(v.event(&mv(x, y, none())), 0.45, 0.55);
    near(v.event(&mv(x + r.w * 0.1, y, none())), 0.55, 0.55);
    v.event(&up(x, y, Button::Left, none()));
    // Sans zone, Alt vise comme d'habitude ; avec une zone, il l'enleve.
    let alt = Mods {
        alt: true,
        ..none()
    };
    near(v.event(&down(x, y, Button::Left, alt)), 0.6, 0.4);
    v.event(&up(x, y, Button::Left, alt));
    w.t.pad.zone = [0.2, 0.5, 0.2, 0.5];
    v.layout(&data(&w, &p), &th, 1500.0, 820.0);
    assert_eq!(
        v.event(&down(x, y, Button::Left, alt)),
        Some(Act::Click(Ctl::ZoneClear, none()))
    );
    assert_eq!(v.event(&up(x, y, Button::Left, alt)), None);
    // RANGE : le bout du bas, dix fois plus fin, sans saut.
    let g = rect(&v, &Ctl::GRange);
    let x = g.x + g.w * 0.2 + 1.0;
    assert_eq!(v.event(&down(x, g.cy(), Button::Left, shift)), None);
    match v.event(&mv(x + g.w * 0.5, g.cy(), shift)) {
        Some(Act::Range(lo, hi)) => {
            assert!((lo - 0.25).abs() < 1e-3 && (hi - 0.8).abs() < 1e-9, "{lo}")
        }
        a => panic!("{a:?}"),
    }
    v.event(&up(x, g.cy(), Button::Left, shift));
    // Sans Shift, un appui a cote amene le bout sous la souris.
    let x = g.x + g.w * 0.05;
    v.event(&down(x, g.cy(), Button::Left, none()));
    match v.event(&mv(x + 0.5, g.cy(), none())) {
        Some(Act::Range(lo, _)) => assert!((lo - 0.05).abs() < 0.01, "{lo}"),
        a => panic!("{a:?}"),
    }
}

/// Deux Alt + clic de suite sur une tuile ou sa pastille : deux « enlever »
/// pour le module, jamais le grand editeur.
#[test]
fn alt_clicks_on_tiles_never_open_the_editor() {
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = data(&w, &p);
    let th = his_theme();
    let mut v = fx_view();
    v.layout(&d, &th, 1500.0, 820.0);
    let alt = Mods {
        alt: true,
        ..none()
    };
    for c in [Ctl::Tile(301), Ctl::TileDot(301)] {
        let r = rect(&v, &c);
        let (x, y) = v.spot(&c).unwrap_or((r.cx(), r.cy()));
        for dbl in [false, true] {
            assert_eq!(
                v.event(&Ev::Down {
                    x,
                    y,
                    b: Button::Left,
                    dbl,
                    mods: alt,
                }),
                None
            );
            assert_eq!(
                v.event(&up(x, y, Button::Left, alt)),
                Some(Act::Click(Ctl::Tile(301), alt)),
                "{c:?} {dbl}"
            );
            assert!(!v.big_open());
        }
    }
}

/// La molette sur un pas : un degre (PITCH), une unite (VEL), 1 % d'une
/// voie continue (Shift : 0,1 %) ; les demi-crans s'additionnent.
#[test]
fn the_wheel_moves_a_step_by_one() {
    let w = world();
    let seq = mock_seq();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = Data {
        seq: Some(&seq),
        ..data(&w, &p)
    };
    let th = his_theme();
    let mut v = seq_only();
    let wheel = |v: &mut View, l: u8, k: usize, dy: f32, shift: bool| {
        let r = lane_rect(v, l);
        v.event(&Ev::Wheel {
            x: r.x + r.w * (k as f32 + 0.5) / 16.0,
            y: r.cy(),
            dx: 0.0,
            dy,
            mods: Mods { shift, ..none() },
        })
    };
    let raw_of = |a: Option<Act>, l: usize| match a {
        Some(Act::Step(Ctl::SeqLane(x), _, v)) if x as usize == l => panels::lane_raw(l, v),
        a => panic!("{a:?}"),
    };
    // Repliee, la molette fait defiler le panneau.
    v.layout(&d, &th, 1000.0, 640.0);
    assert!(!matches!(
        wheel(&mut v, 1, 3, 1.0, false),
        Some(Act::Step(..))
    ));
    v.toggle_focus(1);
    v.layout(&d, &th, 1000.0, 640.0);
    let b1 = panels::lane_base(1);
    let up = |v: &mut View, l: u8, k: usize, dy: f32, shift: bool| {
        raw_of(wheel(v, l, k, dy, shift), l as usize)
    };
    assert_eq!(up(&mut v, 1, 3, 1.0, false), seq.raw[b1 + 3] + 1.0);
    // Deux crans avant que la voie soit relue : ils s'ajoutent.
    assert_eq!(up(&mut v, 1, 3, 1.0, false), seq.raw[b1 + 3] + 2.0);
    assert_eq!(up(&mut v, 1, 3, -3.0, false), seq.raw[b1 + 3] - 1.0);
    // Un demi-cran n'ecrit rien ; le second fait le cran.
    assert_eq!(wheel(&mut v, 1, 5, 0.5, false), None);
    assert_eq!(up(&mut v, 1, 5, 0.5, false), seq.raw[b1 + 5] + 1.0);
    // Jamais hors de la course du JSFX.
    assert_eq!(seq.raw[b1 + 11], 11.0);
    assert_eq!(up(&mut v, 1, 11, 9.0, false), 14.0);
    v.toggle_focus(3);
    v.layout(&d, &th, 1000.0, 640.0);
    let b3 = panels::lane_base(3);
    assert_eq!(up(&mut v, 3, 2, 1.0, false), seq.raw[b3 + 2] + 1.0);
    // La voie relue (le module a ecrit ailleurs) : la valeur lue fait foi.
    let mut seq2 = seq.clone();
    seq2.raw[b3 + 2] += 10.0;
    let d2 = Data {
        seq: Some(&seq2),
        ..data(&w, &p)
    };
    v.layout(&d2, &th, 1000.0, 640.0);
    assert_eq!(up(&mut v, 3, 2, 1.0, false), seq.raw[b3 + 2] + 11.0);
    v.toggle_focus(7);
    v.layout(&d, &th, 1000.0, 640.0);
    let b7 = panels::lane_base(7);
    let m = up(&mut v, 7, 2, 1.0, false);
    assert!((m - (seq.raw[b7 + 2] + 0.01)).abs() < 1e-9, "{m}");
    let m = up(&mut v, 7, 0, 1.0, true);
    assert!((m - (seq.raw[b7] + 0.001)).abs() < 1e-9, "{m}");
}

/// Une voie repliee : le double-clic rend le defaut d'une voie a valeurs,
/// une bascule reste une bascule ; la bulle dit la valeur du pas survole.
#[test]
fn a_compact_lane_resets_and_tells_its_value() {
    let w = world();
    let seq = mock_seq();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = Data {
        seq: Some(&seq),
        ..data(&w, &p)
    };
    let th = his_theme();
    let mut v = seq_only();
    v.layout(&d, &th, 1000.0, 640.0);
    let r = lane_rect(&v, 3);
    let x = r.x + r.w * 6.5 / 16.0;
    let dbl = |x: f32, y: f32| Ev::Down {
        x,
        y,
        b: Button::Left,
        dbl: true,
        mods: none(),
    };
    assert_eq!(
        v.event(&dbl(x, r.cy())),
        Some(Act::Reset(Ctl::Js(panels::SEQ, panels::lane_base(3) + 6)))
    );
    let t = lane_rect(&v, 0);
    assert!(matches!(
        v.event(&dbl(t.x + 2.0, t.cy())),
        Some(Act::Step(_, 0, _))
    ));
    v.event(&up(t.x + 2.0, t.cy(), Button::Left, none()));
    v.event(&mv(x, r.cy(), none()));
    v.layout(&d, &th, 1000.0, 640.0);
    let text = v
        .items()
        .iter()
        .find_map(|i| match &i.look {
            Look::Bubble { text } => Some(text.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(text, format!("{}", seq.raw[panels::lane_base(3) + 6]));
}

/// Les planches de la maquette `SeqLanes` : PITCH ouverte (le pas 2 vise :
/// « G4 · +7 st »), VEL ouverte (le pas 7 : « 114 »), et dans la
/// WorkStation a la taille de Cedric (1000 x 560).
#[test]
fn the_open_lane_boards() {
    let w = world();
    let seq = mock_seq();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = Data {
        seq: Some(&seq),
        ..data(&w, &p)
    };
    let mut b = Bench::new(1000, 640);
    b.th = his_theme();
    let mut v = seq_only();
    b.shot(&mut v, &d, "seq_lanes_folded");
    v.toggle_focus(1);
    b.shot(&mut v, &d, "seq_lanes_pitch");
    let r = lane_rect(&v, 1);
    v.event(&mv(r.x + r.w * 1.5 / 16.0, r.cy(), none()));
    b.shot(&mut v, &d, "seq_lanes_pitch");
    let text = v
        .items()
        .iter()
        .find_map(|i| match &i.look {
            Look::Bubble { text } => Some(text.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(text, "G4 · +7 st");
    v.event(&mv(0.0, 0.0, none()));
    v.toggle_focus(3);
    b.shot(&mut v, &d, "seq_lanes_vel");
    let r = lane_rect(&v, 3);
    v.event(&mv(r.x + r.w * 6.5 / 16.0, r.cy(), none()));
    b.shot(&mut v, &d, "seq_lanes_vel");
    let text = v
        .items()
        .iter()
        .find_map(|i| match &i.look {
            Look::Bubble { text } => Some(text.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(text, "114");
    v.event(&mv(0.0, 0.0, none()));
    for l in [2u8, 0, 7] {
        v.toggle_focus(l);
        b.shot(&mut v, &d, &format!("seq_lanes_open{l}"));
    }
    // Dans la WorkStation, a sa taille : la voie se serre, le panneau
    // defile.
    let mut b = Bench::new(1000, 560);
    b.th = his_theme();
    let mut v = View::new();
    v.show_panel("seq");
    v.toggle_focus(1);
    b.shot(&mut v, &d, "seq_lanes_ws1000");
}

/// La puce d'un pattern : un clic le joue ; glissee au-dela de 4 px, elle se
/// porte (le glisser commun : le module la promene vers la Session), sa
/// pastille suit la souris, et le lacher ne le joue pas.
#[test]
fn a_pattern_chip_plays_on_click_and_is_carried_on_drag() {
    let w = world();
    let seq = mock_seq();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = Data {
        seq: Some(&seq),
        ..data(&w, &p)
    };
    let mut b = Bench::new(1000, 640);
    let mut v = seq_only();
    v.layout(&d, &b.th, 1000.0, 640.0);
    let r = rect(&v, &Ctl::SeqPattern(2));
    assert_eq!(
        click(&mut v, r.cx(), r.cy()),
        Some(Act::Click(Ctl::SeqPattern(2), none()))
    );
    v.event(&down(r.cx(), r.cy(), Button::Left, none()));
    v.event(&mv(r.cx() + 3.0, r.cy(), none()));
    assert_eq!(v.pattern_carry(), None, "under the threshold");
    v.event(&mv(r.cx() + 260.0, r.cy() + 120.0, none()));
    assert_eq!(v.pattern_carry().map(|c| c.0), Some(&[2u8][..]));
    b.shot(&mut v, &d, "pattern_porte");
    assert_eq!(
        v.event(&up(r.cx() + 260.0, r.cy() + 120.0, Button::Left, none())),
        Some(Act::Changed)
    );
    assert_eq!(v.pattern_carry(), None);
    // La fenetre perd la souris en route : rien ne reste porte.
    v.event(&down(r.cx(), r.cy(), Button::Left, none()));
    v.event(&mv(r.cx() + 60.0, r.cy(), none()));
    v.cancel();
    assert_eq!(v.pattern_carry(), None);
}
