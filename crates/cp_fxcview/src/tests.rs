//! La vue hors de REAPER : les vraies polices (GDI), des gestes, et des
//! planches PNG dans `%TEMP%` (cp_fxc_*.png).

use std::collections::BTreeMap;

use cp_fxc::links::{Chain, ChainFx, Ctx, plan};
use cp_fxc::model::{PState, Track, pkey};
use cp_fxc::roll::Settings;
use cp_fxc::slots::fx_kind;
use cp_gfx::text::TextCache;
use cp_gfx::{Canvas, Scratch, Surface, png};
use cp_sys::font::GdiGlyphs;
use cp_ui::{Button, Ev, IconCache, Mods, Theme};

use super::*;
use crate::panels::SRC;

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
        let (w, h) = (self.s.w as f32, self.s.h as f32);
        v.layout(d, &self.th, w, h);
        v.layout_pop(&self.th, &mut self.t);
        let mut cv = Canvas::new(&mut self.s, &mut self.k);
        v.draw(&mut cv, &mut self.t, &mut self.icons, &self.th);
        let p = std::env::temp_dir().join(format!("cp_fxc_{name}.png"));
        std::fs::write(&p, png::encode(&self.s)).unwrap();
    }
}

struct World {
    t: Track,
    fx: Vec<FxRow>,
    bank: Bank,
    sg: Js,
    seq: Js,
    roll: Settings,
    src: BTreeMap<i32, f64>,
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
            params,
            hidden: if g == "{A}" { 2080 } else { 0 },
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
    ps.add_source(2).unwrap();
    ps.add_source(211).unwrap();
    ps.srcs[1].depth = -0.4;
    t.params.insert(pkey("{A}", 3), ps);
    t.pad.x = 0.7;
    t.pad.y = 0.35;
    t.pad.zone = [0.1, 0.9, 0.2, 0.8];
    t.macro_names[0] = "Cutoff".into();
    let mut bank = Bank {
        slots: vec![Slot::default(); 8],
        ext: true,
    };
    for (i, s) in bank.slots.iter_mut().enumerate() {
        s.on = i < 3;
        s.shape = (i % 8) as u8;
        s.rate_hz = 1.0;
        s.rate_n = 0.5;
        s.len = 16;
        s.steps = [31; 16];
        s.pho = 0.3;
    }
    bank.slots[2].shape = 7;
    let mut sg = Js {
        raw: vec![0.0; 147],
        norm: vec![0.5; 147],
        enabled: true,
    };
    sg.raw[0] = 1.0;
    sg.raw[17] = 1.0;
    sg.raw[2] = 440.0;
    sg.raw[18] = 1.0;
    sg.raw[41] = 1.0;
    sg.raw[42] = 2000.0;
    let mut seq = Js {
        raw: vec![0.0; 230],
        norm: vec![0.5; 230],
        enabled: true,
    };
    seq.raw[0] = 1.0;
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
    World {
        t,
        fx,
        bank,
        sg,
        seq,
        roll: Settings::default(),
        src: BTreeMap::new(),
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
        locked: true,
        t: &w.t,
        fx: &w.fx,
        inner: &[],
        plan: p,
        bridge: true,
        engine_runs: false,
        bank: Some(&w.bank),
        gbank: None,
        sg: Some(&w.sg),
        seq: Some(&w.seq),
        source: None,
        source_samples: ["", "", ""],
        macros: [0.2, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0],
        preset: "Big one",
        modified: true,
        snapshot_label: "Snapshot2".into(),
        has_preset: true,
        morph: None,
        roll: &w.roll,
        links: 3,
        modulated: 1,
        src: &w.src,
        msg: None,
        kb_note: None,
        guids: Guids::default(),
        capture: 2,
        mods: &[],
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
    b.shot(&mut v, &d, "soundgen");
    v.show_panel("seq");
    v.kb_open = true;
    b.shot(&mut v, &d, "seq");
    v.show_panel("fx");
    v.sel_slot = 3;
    b.shot(&mut v, &d, "step");
    v.sel_slot = 202;
    b.shot(&mut v, &d, "env");
    let mut small = Bench::new(820, 640);
    small.shot(&mut v, &d, "narrow");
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
        // Une pastille posee sur un bouton l'emporte : elle est dessinee
        // par-dessus. L'en-tete d'un effet porte son nom (meme controle).
        if got != it.ctl
            && !matches!(
                got,
                Ctl::MacroDot(_) | Ctl::TileDot(_) | Ctl::AxisDot(_) | Ctl::DockHandle
            )
            && !matches!(it.ctl, Ctl::FxHead(_) | Ctl::Pool(_))
        {
            panic!("{:?} at ({x}, {y}) gives {got:?}", it.ctl);
        }
    }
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
    let dot = rect(&v, &Ctl::TileDot(1));
    v.event(&down(dot.cx(), dot.cy(), Button::Left, none()));
    v.event(&mv(r.cx(), r.cy(), none()));
    assert!(v.carrying());
    let a = v.event(&up(r.cx(), r.cy(), Button::Left, none()));
    assert_eq!(a, Some(Act::Drop(1, k)));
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
    b.shot(&mut v, &d, "theme_soundgen");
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
    // Juste au-dessus de l'en-tete de « Valhalla Delay » (ROLL) : avant lui.
    let hb = v
        .items()
        .iter()
        .filter(|i| i.ctl == Ctl::FxHead("{B}".into()))
        .map(|i| i.r)
        .min_by(|a, b| a.y.total_cmp(&b.y))
        .unwrap();
    let (det, before) = v.drop_place(hb.cx(), hb.y - 2.0);
    assert!(!det);
    assert_eq!(before.as_deref(), Some("{B}"));
    // Sous le dernier effet de DETACHED : a la fin, detache.
    let pool = rect(&v, &Ctl::Pool(true));
    assert_eq!(v.drop_place(pool.cx(), pool.bottom() - 2.0), (true, None));
    // Hors des colonnes (le pad) : ROLL, a la fin.
    let pad = rect(&v, &Ctl::Pad);
    assert_eq!(v.drop_place(pad.cx(), pad.cy()), (false, None));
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
                w.src.insert(1, ph);
                w.src.insert(2, 1.0 - ph);
                w.src.insert(211, 0.5 + 0.4 * (ph - 0.5));
                for (i, s) in w.bank.slots.iter_mut().enumerate() {
                    s.out = (ph + i as f64 * 0.1) % 1.0;
                    s.pho = (ph + i as f64 * 0.1) % 1.0;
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

#[test]
fn the_project_modulators_come_first() {
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let rows = vec![
        crate::ModRow {
            id: 7,
            name: "Wobble".into(),
            color: 2,
            slot: Some(1),
        },
        crate::ModRow {
            id: 9,
            name: "Drift".into(),
            color: 3,
            slot: None,
        },
    ];
    let mut d = data(&w, &p);
    d.mods = &rows;
    let th = Theme::dark(1.0);
    let mut v = fx_view();
    let mut b = Bench::new(1500, 820);
    b.shot(&mut v, &d, "modulators");
    v.layout(&d, &th, 1500.0, 820.0);
    // La copie d'ici : un slot, nomme par son modulateur.
    let tile1 = v
        .items()
        .iter()
        .find(|i| i.ctl == Ctl::Tile(1))
        .expect("tile 1");
    assert!(matches!(&tile1.look, Look::Tile { title, .. } if title == "Wobble"));
    // Sans copie ici : un clic l'y pose.
    let r = rect(&v, &Ctl::ModTile(9));
    v.event(&down(r.cx(), r.cy(), Button::Left, none()));
    assert!(matches!(
        v.event(&up(r.cx(), r.cy(), Button::Left, none())),
        Some(Act::Click(Ctl::ModTile(9), _))
    ));
    // Le « + ».
    assert!(v.items().iter().any(|i| i.ctl == Ctl::ModAdd));
}

#[test]
fn cp_source_takes_the_source_tab_and_every_knob_can_be_modulated() {
    use cp_source::{PARAMS, p};
    let w = world();
    let p_ = plan(&w.t, &chain(), &Ctx::default());
    let mut src = Js {
        raw: PARAMS.iter().map(|(_, v)| *v).collect(),
        norm: PARAMS.iter().map(|(_, v)| *v).collect(),
        enabled: true,
    };
    src.raw.push(0.0);
    src.norm.push(0.0);
    let mut d = data(&w, &p_);
    d.guids.source = Some("{SRC}".into());
    let th = Theme::dark(1.0);
    let mut b = Bench::new(1500, 820);
    let mut v = fx_view();
    v.show_panel("source");
    for (mode, name) in [(0.1, "osc"), (0.3, "wave"), (0.6, "sample"), (0.9, "grain")] {
        src.norm[p::MODE] = mode;
        src.raw[p::MODE] = mode;
        let d2 = Data {
            source: Some(&src),
            source_samples: [if mode > 0.5 { "Kick 01" } else { "" }, "", ""],
            ..data(&w, &p_)
        };
        let d2 = Data {
            guids: d.guids.clone(),
            ..d2
        };
        b.shot(&mut v, &d2, &format!("source_{name}"));
        v.layout(&d2, &th, 1500.0, 820.0);
        let knobs: Vec<usize> = v
            .items()
            .iter()
            .filter_map(|i| match i.ctl {
                Ctl::Js(SRC, p) => Some(p),
                _ => None,
            })
            .collect();
        assert!(
            knobs.contains(&p::CUTOFF) && knobs.contains(&p::RELEASE),
            "{name}"
        );
        for k in &knobs {
            let key = crate::internal_key(&Ctl::Js(SRC, *k), &d2.guids, 0);
            assert_eq!(key, Some(pkey("{SRC}", *k)), "{name} {k}");
        }
        // Le bouton du son : en SAMPLE et GRAIN (ou quand un son est la).
        assert_eq!(
            v.items().iter().any(|i| i.ctl == Ctl::SourceSample(0)),
            mode > 0.5,
            "{name}"
        );
    }
    // Sans le plugin, l'onglet garde le Sound Gen et offre de poser la Source.
    v.layout(&d, &th, 1500.0, 820.0);
    assert!(v.items().iter().any(|i| i.ctl == Ctl::SourceAdd));
    assert!(!v.items().iter().any(|i| matches!(i.ctl, Ctl::Js(SRC, _))));
    // La boite aux lettres n'est pas un bouton modulable.
    assert_eq!(
        crate::internal_key(&Ctl::Js(SRC, cp_source::N_PARAMS), &d.guids, 0),
        None
    );
}

#[test]
fn a_hidden_source_still_names_its_links() {
    // CP Source n'a pas de rangee dans EFFECTS ; un de ses reglages, mene par
    // l'LFO 2, se nomme quand meme (l'onglet Links, ce que le slot mene).
    let mut w = world();
    let mut ps = PState {
        sel: true,
        base: 0.4,
        range: 0.5,
        x: false,
        y: false,
        ..PState::default()
    };
    ps.add_source(2).unwrap();
    w.t.params.insert(pkey("{SRC}", 5), ps);
    let inner = vec![FxRow {
        guid: "{SRC}".into(),
        name: "Source".into(),
        enabled: true,
        detached: false,
        params: vec![ParamRow {
            key: pkey("{SRC}", 5),
            index: 5,
            name: "Shape".into(),
            live: 0.0,
            text: String::new(),
            steps: 0,
        }],
        hidden: 0,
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
    v.sel_slot = 2;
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
    v.sel_slot = 2;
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
    use crate::source::{Arrange, arrange};
    use cp_source::{PARAMS, p};
    let w = world();
    let p_ = plan(&w.t, &chain(), &Ctx::default());
    let mut src = Js {
        raw: PARAMS.iter().map(|(_, v)| *v).collect(),
        norm: PARAMS.iter().map(|(_, v)| *v).collect(),
        enabled: true,
    };
    src.raw.push(0.0);
    src.norm.push(0.0);
    src.norm[p::MODE] = 0.6;
    let th = Theme::dark(1.0);
    // Trois bandes (A, FILTER, AMP) ; cinq quand B et C jouent.
    assert_eq!(arrange(&th, 830.0, 240.0, 3), Arrange::Bands);
    assert_eq!(arrange(&th, 830.0, 240.0, 5), Arrange::Accordion);
    assert_eq!(arrange(&th, 830.0, 360.0, 5), Arrange::Bands);
    assert_eq!(arrange(&th, 830.0, 150.0, 3), Arrange::Accordion);
    assert_eq!(arrange(&th, 400.0, 600.0, 3), Arrange::Stack);
    assert_eq!(arrange(&th, 400.0, 200.0, 3), Arrange::Accordion);
    let d = Data {
        source: Some(&src),
        source_samples: ["Kick 01", "", ""],
        ..data(&w, &p_)
    };
    let mut v = View::new();
    // Moyenne (1000 x 560) : l'onglet Source au centre, en bandes.
    v.layout(&d, &th, 1000.0, 560.0);
    v.show_panel("source");
    let mut b = Bench::new(1000, 560);
    b.shot(&mut v, &d, "ws_source_1000");
    let knobs = |v: &View| {
        v.items()
            .iter()
            .filter(|i| matches!(i.ctl, Ctl::Js(SRC, _)))
            .count()
    };
    assert!(knobs(&v) >= 12, "{}", knobs(&v));
    // Petite (760 x 300) : l'accordeon, une bande ouverte, les autres en
    // une ligne qu'un clic ouvre.
    let mut b = Bench::new(760, 300);
    v.layout(&d, &th, 760.0, 300.0);
    v.show_panel("source");
    b.shot(&mut v, &d, "ws_source_small");
    assert!(v.items().iter().any(|i| i.ctl == Ctl::SourceBand(1)));
}

#[test]
fn every_layer_has_its_band_its_mode_and_its_sound() {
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
    let mut b = Bench::new(1000, 560);
    b.shot(&mut v, &d, "ws_source_layers");
    let has = |v: &View, c: Ctl| v.items().iter().any(|i| i.ctl == c);
    // Chaque couche : sa bande (un clic la choisit), son niveau ; B et C
    // s'eteignent.
    for l in 0..3 {
        assert!(has(&v, Ctl::SourceBand(l as u8)), "{l}");
        assert!(has(&v, Ctl::Js(SRC, layer_param(l, g::LEVEL))), "{l}");
    }
    assert!(has(&v, Ctl::SourceLayerOff(1)) && has(&v, Ctl::SourceLayerOff(2)));
    assert!(!has(&v, Ctl::SourceLayerOff(0)));
    // Le mode du haut est celui de la couche choisie (A, puis C).
    assert!(
        v.items()
            .iter()
            .any(|i| i.ctl == Ctl::JsSet(SRC, layer_param(0, g::MODE), 0))
    );
    assert!(!has(&v, Ctl::SourceSample(2)));
    v.src_layer = 2;
    v.layout(&d, &th, 1000.0, 560.0);
    assert!(
        v.items()
            .iter()
            .any(|i| i.ctl == Ctl::JsSet(SRC, layer_param(2, g::MODE), 0))
    );
    assert!(has(&v, Ctl::SourceSample(2)), "le son de C, en granulaire");
    // Trois couches : plus de « + Layer ».
    assert!(!has(&v, Ctl::SourceLayerAdd));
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
    // Le Sound Gen d'une piste sans CP Source : les memes bandes.
    let d_sg = data(&w, &p_);
    v.show_panel("source");
    b.shot(&mut v, &d_sg, "mock_1000_soundgen");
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
        "DETACHED",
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
        let (x, y) = at.unwrap_or((500.0, 545.0));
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
