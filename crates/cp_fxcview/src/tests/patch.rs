//! PATCH hors de REAPER : le graphe d'une piste comme celle de la maquette
//! (`Patch.dc.html`), ses places, la camera, les gestes, et des planches
//! (`%TEMP%\cp_fxc_patch_*.png`).

use super::*;
use crate::patch::{CKind, Kind, PortKind, Row, Sel};

/// Une rangee d'effet et ses parametres nommes.
fn fxrow(g: &str, name: &str, format: &str, house: bool, names: &[&str]) -> FxRow {
    FxRow {
        guid: g.into(),
        name: name.into(),
        enabled: true,
        detached: false,
        pin: crate::Pin::No,
        params: names
            .iter()
            .enumerate()
            .map(|(i, n)| ParamRow {
                key: pkey(g, i),
                index: i,
                name: n.to_string(),
                live: [0.62, 0.2, 0.0, 0.1, 1.0][i % 5],
                text: String::new(),
                steps: 0,
            })
            .collect(),
        hidden: 0,
        house,
        format: format.into(),
        meters: Vec::new(),
        spec: None,
        tile: None,
        marks: None,
    }
}

fn linked(range: f64, srcs: &[(i32, f64)]) -> PState {
    let mut ps = PState {
        sel: true,
        base: 0.5,
        range,
        x: false,
        y: false,
        ..PState::default()
    };
    for (s, d) in srcs {
        ps.add_source(*s).unwrap();
        let i = ps.srcs.len() - 1;
        if i > 0 {
            ps.srcs[i].depth = *d;
        }
    }
    ps
}

/// La piste de la maquette : MIDI IN, le sequenceur, les notes, la Source,
/// Pro-Q 3, le filtre maison, une reverbe ; Shape 1 (un LFO), ENV 1, Wobble
/// (un global) ; les macros, le pad, ROLL.
fn mock_world() -> World {
    use cp_source::{g, layer_param, layer_x, x};
    let mut w = world();
    w.t.params.clear();
    w.fx = vec![
        fxrow(
            "{A}",
            "Pro-Q 3",
            "VST3",
            false,
            &[
                "Band 1 Freq",
                "Band 1 Gain",
                "Band 2 Freq",
                "Band 2 Gain",
                "Band 3 Freq",
                "Output",
            ],
        ),
        fxrow(
            "{F}",
            "CP - Filter",
            "JS",
            true,
            &["Cutoff", "Resonance", "Type LP-BP-HP-Notch", "Drive", "Mix"],
        ),
        fxrow("{C}", "Reverb", "VST3", false, &["Mix", "Size", "Decay"]),
    ];
    w.fx[1].params[2].live = 0.0;
    w.fx[1].params[0].live = 0.68;
    w.fx[1].params[1].live = 0.35;
    let p = &mut w.t.params;
    p.insert(pkey("{A}", 2), linked(0.3, &[(301, 0.0), (212, 0.35)]));
    let mut gain = linked(0.4, &[]);
    gain.x = true;
    p.insert(pkey("{A}", 3), gain);
    p.insert(pkey("{F}", 0), linked(0.45, &[(304, 0.0)]));
    p.insert(pkey("{F}", 3), linked(0.5, &[]));
    p.insert(pkey("{C}", 0), linked(0.2, &[(302, 0.0)]));
    let mut size = linked(0.25, &[]);
    size.y = true;
    p.insert(pkey("{C}", 1), size);
    p.insert(
        pkey("{SRC}", layer_x(0, x::FINE)),
        linked(0.1, &[(233, 0.0)]),
    );
    p.insert(
        pkey("{SRC}", layer_param(1, g::START)),
        linked(0.6, &[(211, 0.0)]),
    );
    let mut lfo = cp_shape::Preset::Sine.shape();
    lfo.sync = cp_shape::Div::from_name("1/4");
    let mut env = cp_shape::Preset::Adsr.shape();
    env.ms = 700.0;
    w.mods = vec![
        shape_row(0, "Shape 1", Some(301), lfo),
        shape_row(0, "ENV 1", Some(304), env),
        shape_row(7, "Wobble", Some(302), cp_shape::Preset::Saw.shape()),
        ModRow {
            id: 0,
            name: "RAND".into(),
            color: 0,
            slot: Some(233),
            shape: None,
            on: true,
            follow_amp: None,
        },
    ];
    w
}

/// Les reglages de CP Source : ses defauts, la couche B allumee en SAMPLE,
/// le filtre en LP 24.
fn mock_source() -> Js {
    use cp_source::{PARAMS, g, layer_param, p};
    let mut j = Js {
        raw: PARAMS.iter().map(|(_, v)| *v).collect(),
        norm: PARAMS.iter().map(|(_, v)| *v).collect(),
        enabled: true,
    };
    j.norm[p::B_ON] = 1.0;
    j.norm[layer_param(1, g::MODE)] = 0.6;
    j.norm[p::FILTER_TYPE] = cp_source::enum_value(p::FILTER_TYPE, 1).unwrap();
    j
}

fn mock_guids() -> Guids {
    Guids {
        source: Some("{SRC}".into()),
        seq: Some("{SEQ}".into()),
        notes: Some("{NT}".into()),
        shapes: Some("{H}".into()),
        bridge: Some("{BR}".into()),
        ..Guids::default()
    }
}

fn patch_view() -> View {
    let mut v = View::new();
    v.set_patch(true);
    v
}

/// Le centre d'un element de PATCH (le dernier pose).
fn center(v: &View, c: &Ctl) -> (f32, f32) {
    let r = rect(v, c);
    (r.cx(), r.cy())
}

fn press(v: &mut View, x: f32, y: f32) -> Option<Act> {
    v.event(&down(x, y, Button::Left, none()))
}

fn release(v: &mut View, x: f32, y: f32) -> Option<Act> {
    v.event(&up(x, y, Button::Left, none()))
}

#[test]
fn the_graph_is_the_track() {
    let w = mock_world();
    let p_ = plan(&w.t, &chain(), &Ctx::default());
    let src = mock_source();
    let d = Data {
        source: Some(&src),
        guids: mock_guids(),
        ..data(&w, &p_)
    };
    let th = his_theme();
    let mut v = patch_view();
    v.layout(&d, &th, 1440.0, 880.0);
    let g = &v.patch.graph;
    let ids: Vec<&str> = g.nodes.iter().map(|n| n.id.as_str()).collect();
    // La chaine dans son ordre, puis les modulateurs, puis les controles.
    assert_eq!(
        ids,
        [
            "midi", "seq", "notes", "src", "fx:{A}", "fx:{F}", "fx:{C}", "out", "mod:301",
            "mod:304", "mod:302", "mac", "pad", "roll"
        ]
    );
    let flow: Vec<&str> = g
        .nodes
        .iter()
        .filter(|n| n.row == Row::Flow)
        .map(|n| n.id.as_str())
        .collect();
    assert_eq!(flow.len(), 8);
    // Un effet tiers n'a de port que pour ses parametres relies ; le filtre
    // maison dessine sa reponse.
    let eq = g.node("fx:{A}").unwrap();
    let params: Vec<&str> = eq
        .ports
        .iter()
        .filter(|p| p.kind == PortKind::Param)
        .map(|p| p.name.as_str())
        .collect();
    assert_eq!(params, ["Band 2 Freq", "Band 2 Gain"]);
    assert!(matches!(
        g.node("fx:{F}").unwrap().kind,
        Kind::Fx {
            house: Some(crate::patch::House::Filter),
            ..
        }
    ));
    assert_eq!(g.node("fx:{F}").unwrap().title, "Filter");
    // La Source : ses deux reglages menes, nommes par leur bande.
    let s = g.node("src").unwrap();
    let lines: Vec<(String, String)> = s
        .lines
        .iter()
        .map(|l| (l.prefix.clone(), l.name.clone()))
        .collect();
    assert_eq!(
        lines,
        [
            ("OSC B".to_string(), "Start".to_string()),
            ("OSC A".to_string(), "Fine".to_string())
        ]
    );
    // Les cables : le MIDI jusqu'a la Source, l'audio jusqu'a OUT, chaque
    // lien, chaque axe du pad, chaque parametre tire par ROLL.
    let count = |f: &dyn Fn(&CKind) -> bool| g.cables.iter().filter(|c| f(&c.kind)).count();
    assert_eq!(count(&|k| matches!(k, CKind::Midi)), 3);
    assert_eq!(count(&|k| matches!(k, CKind::Audio)), 4);
    assert_eq!(count(&|k| matches!(k, CKind::Mod { .. })), 6);
    assert_eq!(count(&|k| matches!(k, CKind::Pad { .. })), 2);
    assert_eq!(count(&|k| matches!(k, CKind::Roll { .. })), 6);
    // Un lien : de la sortie de son modulateur a l'entree de son parametre,
    // sa profondeur et son rang.
    let m = g.cable(&format!("m:{}:212", pkey("{A}", 2))).unwrap();
    assert_eq!(g.nodes[m.from.0].id, "mac");
    assert_eq!(g.nodes[m.from.0].ports[m.from.1].kind, PortKind::Out(212));
    assert_eq!(g.nodes[m.to.0].ports[m.to.1].key, pkey("{A}", 2));
    assert!((m.depth - 0.35).abs() < 1e-9);
    assert_eq!(
        m.kind,
        CKind::Mod {
            key: pkey("{A}", 2),
            slot: 212,
            index: 1
        }
    );
    // Le pad : X vers Band 2 Gain, Y vers Size.
    let x = g.cable(&format!("x:{}", pkey("{A}", 3))).unwrap();
    assert_eq!(g.nodes[x.from.0].ports[x.from.1].kind, PortKind::Out(-1));
    let y = g.cable(&format!("y:{}", pkey("{C}", 1))).unwrap();
    assert_eq!(g.nodes[y.from.0].ports[y.from.1].kind, PortKind::Out(-2));
    // Le sequenceur porte SEQ A / SEQ B, les notes leurs quatre sorties.
    let seq = g.node("seq").unwrap();
    assert!(seq.out_port(221).is_some() && seq.out_port(222).is_some());
    let notes = g.node("notes").unwrap();
    assert!((231..=234).all(|s| notes.out_port(s).is_some()));
    // RAND est une sortie des notes, pas un noeud de plus.
    assert!(g.node("mod:233").is_none());
}

#[test]
fn the_layout_has_no_overlap_and_cables_avoid_nodes() {
    let w = mock_world();
    let p_ = plan(&w.t, &chain(), &Ctx::default());
    let src = mock_source();
    let d = Data {
        source: Some(&src),
        guids: mock_guids(),
        ..data(&w, &p_)
    };
    let th = his_theme();
    let mut v = patch_view();
    v.layout(&d, &th, 1440.0, 880.0);
    let g = &v.patch.graph;
    for (i, a) in g.nodes.iter().enumerate() {
        for b in &g.nodes[i + 1..] {
            let apart = a.right() + 8.0 <= b.x
                || b.right() + 8.0 <= a.x
                || a.bottom() + 8.0 <= b.y
                || b.bottom() + 8.0 <= a.y;
            assert!(apart, "{} et {} se touchent", a.id, b.id);
        }
    }
    // La chaine sur une ligne, de gauche a droite, dans son ordre.
    let flow: Vec<&crate::patch::Node> = g.nodes.iter().filter(|n| n.row == Row::Flow).collect();
    assert!(
        flow.windows(2)
            .all(|p| p[0].right() < p[1].x && p[0].y == p[1].y)
    );
    // Au-dessus et dessous.
    let top = flow[0].y;
    let bottom = flow.iter().map(|n| n.bottom()).fold(0.0, f32::max);
    for n in &g.nodes {
        match n.row {
            Row::Top => assert!(n.bottom() < top, "{}", n.id),
            Row::Bottom => assert!(n.y > bottom, "{}", n.id),
            Row::Flow => {}
        }
    }
    // Aucun cable ne traverse un noeud qui n'est pas l'un de ses bouts (les
    // couloirs passent dans les ecarts).
    for c in &g.cables {
        for (i, n) in g.nodes.iter().enumerate() {
            if i == c.from.0 || i == c.to.0 {
                continue;
            }
            let inner = R::new(n.x + 2.0, n.y + 2.0, n.w - 4.0, n.h - 4.0);
            let through = c.pts.windows(2).any(|s| {
                (0..=8).any(|k| {
                    let t = k as f32 / 8.0;
                    inner.has(
                        s[0].0 + (s[1].0 - s[0].0) * t,
                        s[0].1 + (s[1].1 - s[0].1) * t,
                    )
                })
            });
            assert!(!through, "le cable {} traverse {}", c.id, n.id);
        }
    }
}

#[test]
fn pan_zoom_and_hit_testing() {
    let w = mock_world();
    let p_ = plan(&w.t, &chain(), &Ctx::default());
    let src = mock_source();
    let d = Data {
        source: Some(&src),
        guids: mock_guids(),
        ..data(&w, &p_)
    };
    let th = his_theme();
    let mut v = patch_view();
    let (ww, hh) = (1440.0, 880.0);
    v.layout(&d, &th, ww, hh);
    // A l'arrivee : tout le graphe se voit, sans grossir au-dela de 100 %.
    assert!(v.patch.zoom <= 1.0 + 1e-6);
    let cam = v.patch.cam;
    let b = v.patch.graph.bounds().unwrap();
    let f = cam.field;
    assert!(cam.sx(b.x) >= f.x - 0.5 && cam.sx(b.right()) <= f.right() + 0.5);
    assert!(cam.sy(b.y) >= f.y - 0.5 && cam.sy(b.bottom()) <= f.bottom() + 0.5);
    // Un noeud est la ou il est dessine ; un cable se touche sur son trait,
    // pas dans sa boite.
    let (sx, sy) = center(&v, &Ctl::PatchNode("src".into()));
    assert_eq!(v.hit(sx, sy), Ctl::PatchNode("src".into()));
    let cb = v
        .patch
        .graph
        .cables
        .iter()
        .find(|c| matches!(c.kind, CKind::Mod { slot: 301, .. }))
        .unwrap()
        .clone();
    let mid = cb.pts[cb.pts.len() / 3];
    let (cx, cy) = cam.pt(mid);
    assert_eq!(v.hit(cx, cy), Ctl::PatchCable(cb.id.clone()));
    // La poignee, au milieu du cable.
    let (hx, hy) = cam.pt(cb.handle);
    assert_eq!(v.hit(hx, hy), Ctl::PatchHandle(cb.id.clone()));
    // La molette : verticale, Alt horizontale, Ctrl le zoom autour de la
    // souris (le point sous elle ne bouge pas).
    let pan0 = v.patch.pan;
    v.event(&Ev::Wheel {
        x: f.cx(),
        y: f.cy(),
        dx: 0.0,
        dy: -1.0,
        mods: none(),
    });
    assert!(v.patch.pan.1 > pan0.1 && v.patch.pan.0 == pan0.0);
    let alt = Mods {
        alt: true,
        ..none()
    };
    let pan1 = v.patch.pan;
    v.event(&Ev::Wheel {
        x: f.cx(),
        y: f.cy(),
        dx: 0.0,
        dy: -1.0,
        mods: alt,
    });
    assert!(v.patch.pan.0 > pan1.0 && v.patch.pan.1 == pan1.1);
    v.layout(&d, &th, ww, hh);
    let (px, py) = (f.x + 300.0, f.y + 200.0);
    let before = v.patch.cam.world(px, py);
    let z0 = v.patch.zoom;
    let ctrl = Mods {
        ctrl: true,
        ..none()
    };
    v.event(&Ev::Wheel {
        x: px,
        y: py,
        dx: 0.0,
        dy: 2.0,
        mods: ctrl,
    });
    v.layout(&d, &th, ww, hh);
    assert!(v.patch.zoom > z0);
    let after = v.patch.cam.world(px, py);
    assert!((before.0 - after.0).abs() < 0.5 && (before.1 - after.1).abs() < 0.5);
    // Le bouton du milieu : la main.
    let pan2 = v.patch.pan;
    v.event(&down(f.cx(), f.cy(), Button::Middle, none()));
    v.event(&mv(f.cx() - 100.0, f.cy() - 40.0, none()));
    v.event(&up(f.cx() - 100.0, f.cy() - 40.0, Button::Middle, none()));
    let k = v.patch.cam.k;
    assert!((v.patch.pan.0 - (pan2.0 + 100.0 / k)).abs() < 0.01);
    assert!((v.patch.pan.1 - (pan2.1 + 40.0 / k)).abs() < 0.01);
    // Cadrer : tout revient.
    v.layout(&d, &th, ww, hh);
    let fit = rect(&v, &Ctl::PatchFit);
    press(&mut v, fit.cx(), fit.cy());
    release(&mut v, fit.cx(), fit.cy());
    v.layout(&d, &th, ww, hh);
    let cam = v.patch.cam;
    assert!(cam.sx(b.x) >= f.x - 0.5 && cam.sx(b.right()) <= f.right() + 0.5);
}

#[test]
fn a_choice_lights_its_cables_and_dims_the_rest() {
    let w = mock_world();
    let p_ = plan(&w.t, &chain(), &Ctx::default());
    let src = mock_source();
    let d = Data {
        source: Some(&src),
        guids: mock_guids(),
        ..data(&w, &p_)
    };
    let th = his_theme();
    let mut v = patch_view();
    v.layout(&d, &th, 1440.0, 880.0);
    let veils = |v: &View| v.items().iter().filter(|i| i.look == Look::Veil).count();
    assert_eq!(veils(&v), 0, "rien de choisi : rien d'estompe");
    // Un clic sur ENV 1 : il est choisi, ses cables s'allument, le reste
    // s'estompe ; dans le panneau des modulateurs aussi (le meme objet).
    let (x, y) = center(&v, &Ctl::PatchNode("mod:304".into()));
    press(&mut v, x, y);
    release(&mut v, x, y);
    assert_eq!(v.patch.sel, Some(Sel::Node("mod:304".into())));
    assert_eq!(v.sel_slot, 304);
    v.layout(&d, &th, 1440.0, 880.0);
    let lit_alpha = |v: &View, id: &str| {
        v.items()
            .iter()
            .find_map(|i| match (&i.ctl, &i.look) {
                (Ctl::PatchCable(c), Look::Cable { alpha, .. }) if c == id => Some(*alpha),
                _ => None,
            })
            .unwrap()
    };
    let env = format!("m:{}:304", pkey("{F}", 0));
    let other = format!("m:{}:302", pkey("{C}", 0));
    assert_eq!(lit_alpha(&v, &env), 1.0);
    assert!(lit_alpha(&v, &other) < 0.3);
    // ENV 1, le filtre : allumes ; la reverbe, estompee.
    assert!(veils(&v) > 0);
    let veiled = |v: &View, id: &str| {
        let r = rect(v, &Ctl::PatchNode(id.into()));
        v.items().iter().any(|i| i.look == Look::Veil && i.r == r)
    };
    assert!(!veiled(&v, "mod:304") && !veiled(&v, "fx:{F}"));
    assert!(veiled(&v, "fx:{C}"));
    // ROLL choisi : chaque parametre qu'il tire s'allume.
    // (sur sa bande de titre : le bouton ROLL, lui, tire)
    let r = rect(&v, &Ctl::PatchNode("roll".into()));
    press(&mut v, r.x + 60.0, r.y + 6.0);
    release(&mut v, r.x + 60.0, r.y + 6.0);
    v.layout(&d, &th, 1440.0, 880.0);
    assert_eq!(v.patch.sel, Some(Sel::Node("roll".into())));
    let glows = v
        .items()
        .iter()
        .filter(|i| matches!(i.look, Look::Port { glow: Some(_), .. }))
        .count();
    assert_eq!(glows, 6);
    // Un clic dans le vide : plus rien.
    let f = v.patch.cam.field;
    press(&mut v, f.right() - 40.0, f.y + 20.0);
    release(&mut v, f.right() - 40.0, f.y + 20.0);
    assert_eq!(v.patch.sel, None);
    // Un cable choisi ; Suppr le retire par le chemin de toujours.
    v.layout(&d, &th, 1440.0, 880.0);
    let cb = v.patch.graph.cable(&env).unwrap().clone();
    let (cx, cy) = v.patch.cam.pt(cb.pts[cb.pts.len() / 4]);
    press(&mut v, cx, cy);
    release(&mut v, cx, cy);
    assert_eq!(v.patch.sel, Some(Sel::Cable(env.clone())));
    assert_eq!(v.key_use(vk::DELETE, none()), KeyUse::Eat);
    let a = v.event(&Ev::Key {
        vk: vk::DELETE,
        mods: none(),
        text: None,
    });
    assert_eq!(
        a,
        Some(Act::Click(Ctl::LinkRemove(pkey("{F}", 0), 0), none()))
    );
    // Un axe du pad se retire par sa pastille.
    v.layout(&d, &th, 1440.0, 880.0);
    let x = format!("x:{}", pkey("{A}", 3));
    v.patch.sel = Some(Sel::Cable(x));
    let a = v.event(&Ev::Key {
        vk: vk::DELETE,
        mods: none(),
        text: None,
    });
    assert_eq!(a, Some(Act::Click(Ctl::Chip(pkey("{A}", 3), 0), none())));
}

#[test]
fn dragging_a_link_drops_through_the_usual_act() {
    let w = mock_world();
    let p_ = plan(&w.t, &chain(), &Ctx::default());
    let src = mock_source();
    let d = Data {
        source: Some(&src),
        guids: mock_guids(),
        ..data(&w, &p_)
    };
    let th = his_theme();
    let mut v = patch_view();
    v.layout(&d, &th, 1440.0, 880.0);
    // De la sortie de Shape 1 au port de Band 2 Gain.
    let n = v.patch.graph.node("mod:301").unwrap();
    let out = n.out_port(301).unwrap();
    let (ox, oy) = center(&v, &Ctl::PatchPort("mod:301".into(), out as u16));
    let eq = v.patch.graph.node("fx:{A}").unwrap();
    let gain = eq.param_port(&pkey("{A}", 3)).unwrap();
    let (tx, ty) = center(&v, &Ctl::PatchPort("fx:{A}".into(), gain as u16));
    assert_eq!(press(&mut v, ox, oy), None);
    v.event(&mv(ox + 30.0, oy + 30.0, none()));
    assert!(v.patch.link.is_some(), "le lien suit la souris");
    v.event(&mv(tx, ty, none()));
    let a = release(&mut v, tx, ty);
    assert_eq!(a, Some(Act::Drop(301, Ctl::Knob(pkey("{A}", 3)))));
    assert!(v.patch.link.is_none());
    // Lache sur un noeud : la liste de ses parametres s'ouvre, le choix
    // pose le lien par le meme `Act::Drop`.
    v.layout(&d, &th, 1440.0, 880.0);
    let (rx, ry) = center(&v, &Ctl::PatchNode("fx:{C}".into()));
    press(&mut v, ox, oy);
    v.event(&mv(ox + 30.0, oy + 30.0, none()));
    v.event(&mv(rx, ry, none()));
    assert_eq!(release(&mut v, rx, ry), Some(Act::Changed));
    v.layout(&d, &th, 1440.0, 880.0);
    let pop = v.pop.as_ref().expect("la liste des parametres");
    assert_eq!(pop.finder_rows(), ["Mix", "Size", "Decay"]);
    let a = v.event(&Ev::Key {
        vk: vk::RETURN,
        mods: none(),
        text: None,
    });
    assert_eq!(a, Some(Act::Drop(301, Ctl::Knob(pkey("{C}", 0)))));
    assert!(v.pop.is_none());
    // Un reglage de la Source passe par son bouton de toujours (`Js`) :
    // le module y pose ce qu'il pose depuis le panneau.
    v.layout(&d, &th, 1440.0, 880.0);
    let s = v.patch.graph.node("src").unwrap();
    let fine = pkey("{SRC}", cp_source::layer_x(0, cp_source::x::FINE));
    let pi = s.param_port(&fine).unwrap();
    let (tx, ty) = center(&v, &Ctl::PatchPort("src".into(), pi as u16));
    press(&mut v, ox, oy);
    v.event(&mv(ox + 30.0, oy + 30.0, none()));
    v.event(&mv(tx, ty, none()));
    assert_eq!(
        release(&mut v, tx, ty),
        Some(Act::Drop(
            301,
            Ctl::Js(SRC, cp_source::layer_x(0, cp_source::x::FINE))
        ))
    );
}

#[test]
fn the_depth_handle_sets_the_link_depth() {
    let w = mock_world();
    let p_ = plan(&w.t, &chain(), &Ctx::default());
    let src = mock_source();
    let d = Data {
        source: Some(&src),
        guids: mock_guids(),
        ..data(&w, &p_)
    };
    let th = his_theme();
    let mut v = patch_view();
    v.layout(&d, &th, 1440.0, 880.0);
    let id = format!("m:{}:212", pkey("{A}", 2));
    let (hx, hy) = center(&v, &Ctl::PatchHandle(id.clone()));
    assert_eq!(press(&mut v, hx, hy), None);
    // 30 px vers le haut : +0,2 (150 px pour toute la course).
    let a = v.event(&mv(hx, hy - 30.0, none()));
    let ctl = Ctl::LinkDepth(pkey("{A}", 2), 1);
    match a {
        Some(Act::Value(c, val)) => {
            assert_eq!(c, ctl);
            assert!(((val * 2.0 - 1.0) - 0.55).abs() < 0.011, "{val}");
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(v.patch.sel, Some(Sel::Cable(id.clone())));
    assert_eq!(release(&mut v, hx, hy - 30.0), Some(Act::End(ctl.clone())));
    // Un clic : le cable est choisi ; un double-clic : la profondeur a zero.
    v.patch.sel = None;
    press(&mut v, hx, hy);
    assert_eq!(release(&mut v, hx, hy), Some(Act::Changed));
    assert_eq!(v.patch.sel, Some(Sel::Cable(id.clone())));
    let a = v.event(&Ev::Down {
        x: hx,
        y: hy,
        b: Button::Left,
        dbl: true,
        mods: none(),
    });
    assert_eq!(a, Some(Act::Reset(ctl)));
    // La poignee d'un axe du pad tient la portee (le rang 0).
    v.event(&up(hx, hy, Button::Left, none()));
    let xid = format!("x:{}", pkey("{A}", 3));
    let (px, py) = center(&v, &Ctl::PatchHandle(xid));
    press(&mut v, px, py);
    match v.event(&mv(px, py + 15.0, none())) {
        Some(Act::Value(Ctl::LinkDepth(k, 0), val)) => {
            assert_eq!(k, pkey("{A}", 3));
            assert!(((val * 2.0 - 1.0) - 0.3).abs() < 0.011, "{val}");
        }
        other => panic!("{other:?}"),
    }
    release(&mut v, px, py + 15.0);
}

/// Alt + clic enleve, deux fois de suite aussi (Windows dit alors double
/// clic) : un cable par son trait ou sa poignee, l'effet ou le modulateur
/// d'un noeud, les sources d'une entree ; un noeud du systeme reste.
#[test]
fn alt_click_removes_what_it_points_at() {
    let w = mock_world();
    let p_ = plan(&w.t, &chain(), &Ctx::default());
    let src = mock_source();
    let d = Data {
        source: Some(&src),
        guids: mock_guids(),
        ..data(&w, &p_)
    };
    let th = his_theme();
    let mut v = patch_view();
    v.layout(&d, &th, 1440.0, 880.0);
    let alt = Mods {
        alt: true,
        ..none()
    };
    let erase = |v: &mut View, c: &Ctl, dbl: bool| {
        let (x, y) = v.spot(c).unwrap_or_else(|| center(v, c));
        let a = v.event(&Ev::Down {
            x,
            y,
            b: Button::Left,
            dbl,
            mods: alt,
        });
        assert_eq!(v.event(&up(x, y, Button::Left, alt)), None, "{c:?}");
        a
    };
    let k = pkey("{A}", 2);
    let id = format!("m:{k}:212");
    v.patch.sel = Some(Sel::Cable(id.clone()));
    for dbl in [false, true] {
        assert_eq!(
            erase(&mut v, &Ctl::PatchHandle(id.clone()), dbl),
            Some(Act::Click(Ctl::LinkRemove(k.clone(), 1), none()))
        );
    }
    assert_eq!(v.patch.sel, None);
    // Un axe du pad : la meme voie que Suppr.
    let kx = pkey("{A}", 3);
    assert_eq!(
        erase(&mut v, &Ctl::PatchHandle(format!("x:{kx}")), false),
        Some(Act::Click(Ctl::Chip(kx, 0), none()))
    );
    // Un cable audio ne se retire pas.
    let audio = v
        .patch
        .graph
        .cables
        .iter()
        .find(|c| c.kind == crate::patch::CKind::Audio)
        .unwrap()
        .id
        .clone();
    assert_eq!(
        v.patch_down(0.0, 0.0, false, alt, &Ctl::PatchCable(audio)),
        Some(None)
    );
    // Les noeuds : un effet, un modulateur ; la Source reste.
    let node = |v: &View, f: &dyn Fn(&crate::patch::Kind) -> bool| {
        let n = v.patch.graph.nodes.iter().find(|n| f(&n.kind)).unwrap();
        Ctl::PatchNode(n.id.clone())
    };
    use crate::patch::Kind;
    let fx = node(&v, &|k| matches!(k, Kind::Fx { guid, .. } if guid == "{A}"));
    assert_eq!(
        erase(&mut v, &fx, true),
        Some(Act::Click(Ctl::FxVerb("{A}".into(), 6), none()))
    );
    let lfo = node(&v, &|k| {
        matches!(
            k,
            Kind::Mod {
                slot: Some(301),
                ..
            }
        )
    });
    assert_eq!(
        erase(&mut v, &lfo, true),
        Some(Act::Click(Ctl::Tile(301), alt))
    );
    assert!(!v.big_open());
    let source = node(&v, &|k| *k == Kind::Source);
    assert_eq!(erase(&mut v, &source, true), None);
    assert!(v.patch.on);
    // L'entree d'un parametre : comme Alt + clic sur son bouton.
    let Ctl::PatchNode(id) = &fx else {
        unreachable!()
    };
    let n = v.patch.graph.node(id).unwrap();
    let pi = n
        .ports
        .iter()
        .position(|p| p.kind == crate::patch::PortKind::Param && p.key == k)
        .unwrap();
    let port = Ctl::PatchPort(n.id.clone(), pi as u16);
    assert_eq!(
        erase(&mut v, &port, false),
        Some(Act::Click(Ctl::Knob(k), alt))
    );
}

#[test]
fn panels_and_patch_keep_their_state() {
    let w = mock_world();
    let p_ = plan(&w.t, &chain(), &Ctx::default());
    let src = mock_source();
    let d = Data {
        source: Some(&src),
        guids: mock_guids(),
        ..data(&w, &p_)
    };
    let th = his_theme();
    let mut v = View::new();
    v.show_panel("seq");
    v.sel_slot = 301;
    v.scroll[3] = 40.0;
    v.layout(&d, &th, 1440.0, 880.0);
    // (le defilement se borne a la premiere image)
    v.layout(&d, &th, 1440.0, 880.0);
    let panels: Vec<Item> = v.items().to_vec();
    let layout = v.layout.to_text();
    // Le segment de la barre du haut : PATCH.
    let seg = rect(&v, &Ctl::ViewMode(1));
    press(&mut v, seg.cx(), seg.cy());
    assert_eq!(release(&mut v, seg.cx(), seg.cy()), Some(Act::Changed));
    assert!(v.patch_on());
    v.layout(&d, &th, 1440.0, 880.0);
    assert!(
        v.items()
            .iter()
            .any(|i| i.ctl == Ctl::PatchNode("src".into()))
    );
    // Un noeud tire garde sa place.
    let (x, y) = center(&v, &Ctl::PatchNode("out".into()));
    press(&mut v, x, y);
    v.event(&mv(x + 60.0, y + 20.0, none()));
    release(&mut v, x + 60.0, y + 20.0);
    v.layout(&d, &th, 1440.0, 880.0);
    let moved = v.patch.graph.node("out").unwrap().clone();
    // Retour a PANELS : la meme image qu'avant.
    let seg = rect(&v, &Ctl::ViewMode(0));
    press(&mut v, seg.cx(), seg.cy());
    release(&mut v, seg.cx(), seg.cy());
    assert!(!v.patch_on());
    v.layout(&d, &th, 1440.0, 880.0);
    assert_eq!(v.layout.to_text(), layout);
    assert_eq!(v.sel_slot, 301);
    // Seul le segment change.
    let differ: Vec<&Item> = v
        .items()
        .iter()
        .zip(&panels)
        .filter(|(a, b)| a != b)
        .map(|(a, _)| a)
        .collect();
    assert!(
        differ.iter().all(|i| matches!(i.ctl, Ctl::ViewMode(_))),
        "{:?}",
        differ.iter().map(|i| &i.ctl).collect::<Vec<_>>()
    );
    // Et PATCH revient comme il etait (le noeud tire a sa place).
    v.set_patch(true);
    v.layout(&d, &th, 1440.0, 880.0);
    let back = v.patch.graph.node("out").unwrap();
    assert_eq!((back.x, back.y), (moved.x, moved.y));
    // « Re-arrange » l'oublie.
    let ra = rect(&v, &Ctl::PatchArrange);
    press(&mut v, ra.cx(), ra.cy());
    release(&mut v, ra.cx(), ra.cy());
    v.layout(&d, &th, 1440.0, 880.0);
    let again = v.patch.graph.node("out").unwrap();
    assert_ne!((again.x, again.y), (moved.x, moved.y));
}

#[test]
fn double_clicks_open_the_source_and_a_plugin() {
    let w = mock_world();
    let p_ = plan(&w.t, &chain(), &Ctx::default());
    let src = mock_source();
    let d = Data {
        source: Some(&src),
        guids: mock_guids(),
        ..data(&w, &p_)
    };
    let th = his_theme();
    let mut v = patch_view();
    v.layout(&d, &th, 1440.0, 880.0);
    let dbl = |v: &mut View, x: f32, y: f32| {
        v.event(&Ev::Down {
            x,
            y,
            b: Button::Left,
            dbl: true,
            mods: none(),
        })
    };
    let (x, y) = center(&v, &Ctl::PatchNode("fx:{A}".into()));
    assert_eq!(
        dbl(&mut v, x, y),
        Some(Act::Click(Ctl::FxVerb("{A}".into(), 0), none()))
    );
    v.event(&up(x, y, Button::Left, none()));
    let (x, y) = center(&v, &Ctl::PatchNode("src".into()));
    dbl(&mut v, x, y);
    v.event(&up(x, y, Button::Left, none()));
    assert!(!v.patch_on(), "la Source s'ouvre dans PANELS");
    assert!(v.layout.has("source"));
}

#[test]
fn expose_a_param_and_keep_it_per_track() {
    let w = mock_world();
    let p_ = plan(&w.t, &chain(), &Ctx::default());
    let src = mock_source();
    let d = Data {
        source: Some(&src),
        guids: mock_guids(),
        ..data(&w, &p_)
    };
    let th = his_theme();
    let mut v = patch_view();
    v.layout(&d, &th, 1440.0, 880.0);
    let e = rect(&v, &Ctl::PatchExpose("fx:{C}".into()));
    press(&mut v, e.cx(), e.cy());
    release(&mut v, e.cx(), e.cy());
    v.layout(&d, &th, 1440.0, 880.0);
    let pop = v.pop.as_ref().expect("la liste");
    // Les parametres pas encore montres.
    assert_eq!(pop.finder_rows(), ["Decay"]);
    v.event(&Ev::Key {
        vk: vk::RETURN,
        mods: none(),
        text: None,
    });
    v.layout(&d, &th, 1440.0, 880.0);
    let rev = v.patch.graph.node("fx:{C}").unwrap();
    assert!(rev.param_port(&pkey("{C}", 2)).is_some());
    assert_eq!(v.patch.exposed_keys(), [pkey("{C}", 2)]);
    // Une autre piste ne le voit pas.
    let d2 = Data {
        track_guid: "{OTHER}",
        ..data(&w, &p_)
    };
    let d2 = Data {
        source: Some(&src),
        guids: mock_guids(),
        ..d2
    };
    v.layout(&d2, &th, 1440.0, 880.0);
    assert!(v.patch.exposed_keys().is_empty());
}

#[test]
fn the_palette_uses_the_usual_actions() {
    let w = mock_world();
    let p_ = plan(&w.t, &chain(), &Ctx::default());
    let d = Data {
        guids: Guids {
            source: Some("{SRC}".into()),
            ..Guids::default()
        },
        seq: None,
        ..data(&w, &p_)
    };
    let th = his_theme();
    let mut v = patch_view();
    v.layout(&d, &th, 1440.0, 880.0);
    let find = |v: &View, label: &str| {
        v.items()
            .iter()
            .find(|i| matches!(&i.look, Look::Pal { label: l, head: 0, .. } if l == label))
            .map(|i| (i.ctl.clone(), i.r))
            .unwrap()
    };
    let click = |v: &mut View, r: R| {
        v.event(&down(r.cx(), r.cy(), Button::Left, none()));
        v.event(&up(r.cx(), r.cy(), Button::Left, none()))
    };
    let (_, r) = find(&v, "Add effect");
    assert_eq!(click(&mut v, r), Some(Act::Click(Ctl::AddFx, none())));
    let (_, r) = find(&v, "Shape");
    assert_eq!(click(&mut v, r), Some(Act::Click(Ctl::ModAdd(0), none())));
    // Pas de sequenceur : son geste de toujours le pose.
    let (_, r) = find(&v, "Sequencer");
    assert_eq!(click(&mut v, r), Some(Act::Click(Ctl::SeqAdd, none())));
    // Un objet qui existe : il se montre et se choisit.
    let (_, r) = find(&v, "Roll");
    assert_eq!(click(&mut v, r), Some(Act::Changed));
    assert_eq!(v.patch.sel, Some(Sel::Node("roll".into())));
    // Tire sur le champ : le meme geste.
    v.layout(&d, &th, 1440.0, 880.0);
    let (_, r) = find(&v, "Add effect");
    let f = v.patch.cam.field;
    v.event(&down(r.cx(), r.cy(), Button::Left, none()));
    v.event(&mv(f.cx(), f.cy(), none()));
    assert_eq!(
        v.event(&up(f.cx(), f.cy(), Button::Left, none())),
        Some(Act::Click(Ctl::AddFx, none()))
    );
    // La recherche filtre.
    let s = rect(&v, &Ctl::PalFind);
    click(&mut v, s);
    for ch in "rev".chars() {
        v.event(&Ev::Char(ch));
    }
    v.layout(&d, &th, 1440.0, 880.0);
    let rows: Vec<String> = v
        .items()
        .iter()
        .filter_map(|i| match &i.look {
            Look::Pal { label, head: 0, .. } => Some(label.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(rows, ["Reverb"]);
}

#[test]
fn patch_boards() {
    let w = mock_world();
    let p_ = plan(&w.t, &chain(), &Ctx::default());
    let src = mock_source();
    let d = Data {
        source: Some(&src),
        guids: mock_guids(),
        peak: Some(0.49),
        ..data(&w, &p_)
    };
    let mut b = Bench::new(1440, 880);
    b.th = his_theme();
    let mut v = patch_view();
    b.shot(&mut v, &d, "patch_1440");
    // Un modulateur choisi : ses cables, le reste estompe ; l'inspecteur
    // montre son editeur de toujours.
    v.patch.sel = Some(Sel::Node("mod:304".into()));
    v.sel_slot = 304;
    b.shot(&mut v, &d, "patch_1440_env");
    v.patch.sel = Some(Sel::Node("fx:{A}".into()));
    b.shot(&mut v, &d, "patch_1440_fx");
    v.patch.sel = Some(Sel::Node("src".into()));
    b.shot(&mut v, &d, "patch_1440_source");
    v.patch.sel = Some(Sel::Node("roll".into()));
    b.shot(&mut v, &d, "patch_1440_roll");
    v.patch.sel = Some(Sel::Cable(format!("m:{}:212", pkey("{A}", 2))));
    b.shot(&mut v, &d, "patch_1440_cable");
    for (n, name) in [
        ("pad", "pad"),
        ("mac", "macros"),
        ("notes", "notes"),
        ("midi", "midi"),
        ("out", "out"),
        ("mod:301", "lfo"),
    ] {
        v.patch.sel = Some(Sel::Node(n.into()));
        if n == "notes" {
            v.sel_slot = 233;
        }
        if n == "mod:301" {
            v.sel_slot = 301;
        }
        b.shot(&mut v, &d, &format!("patch_1440_{name}"));
    }
    v.patch.sel = None;
    // Sa taille, sa disposition a lui.
    let mut b = Bench::new(1786, 1310);
    b.th = his_theme();
    let mut v = patch_view();
    v.layout_class = 2;
    v.layout = cp_ui::layout::Layout::from_text(HIS_LAYOUT).expect("sa disposition");
    v.layouts[2] = v.layout.clone();
    b.shot(&mut v, &d, "patch_1786");
    v.patch.sel = Some(Sel::Node("seq".into()));
    b.shot(&mut v, &d, "patch_1786_seq");
    // Le zoom : tout suit (le texte, les traits, les ports).
    v.patch.sel = None;
    v.patch.zoom = 0.6;
    b.shot(&mut v, &d, "patch_1786_z60");
    v.patch.zoom = 1.5;
    v.patch.pan = (380.0, 150.0);
    b.shot(&mut v, &d, "patch_1786_z150");
    // Une piste presque vide : MIDI IN, la Source, OUT, les controles.
    let mut w2 = world();
    w2.t.params.clear();
    w2.fx.clear();
    w2.mods.clear();
    let d2 = data(&w2, &p_);
    let d2 = Data { seq: None, ..d2 };
    let mut b = Bench::new(1000, 640);
    b.th = his_theme();
    let mut v = patch_view();
    b.shot(&mut v, &d2, "patch_1000_empty");
}

#[test]
fn a_moving_handle_repaints_only_around_it() {
    let w = mock_world();
    let p_ = plan(&w.t, &chain(), &Ctx::default());
    let src = mock_source();
    let d = Data {
        source: Some(&src),
        guids: mock_guids(),
        ..data(&w, &p_)
    };
    let mut b = Bench::new(1440, 880);
    b.th = his_theme();
    let mut v = patch_view();
    paint_frame(&mut b, &mut v, &d);
    paint_frame(&mut b, &mut v, &d);
    assert_eq!(v.damage(), Some(vec![]), "rien n'a bouge");
    // Le LFO tourne : seule sa forme se repeint.
    let mut w2 = mock_world();
    w2.heads.insert(301, 0.6);
    let d2 = Data {
        source: Some(&src),
        guids: mock_guids(),
        ..data(&w2, &p_)
    };
    paint_frame(&mut b, &mut v, &d2);
    let rs = v.damage().expect("une image partielle");
    let wave = v
        .items()
        .iter()
        .find(|i| matches!(i.look, Look::Wave { .. }))
        .unwrap()
        .r;
    assert!(!rs.is_empty());
    let area: f32 = rs.iter().map(|r| r.w * r.h).sum();
    assert!(area < 1440.0 * 880.0 * 0.05, "{rs:?}");
    assert!(
        rs.iter()
            .any(|r| r.x <= wave.x && r.right() >= wave.right())
    );
    // Le partiel vaut l'image entiere.
    let full = full_px(&mut b, &v);
    assert!(b.s.px == full, "le partiel differe de l'image entiere");
}

#[test]
fn every_patch_control_is_where_it_is_drawn() {
    let w = mock_world();
    let p_ = plan(&w.t, &chain(), &Ctx::default());
    let src = mock_source();
    let d = Data {
        source: Some(&src),
        guids: mock_guids(),
        ..data(&w, &p_)
    };
    let th = his_theme();
    for sel in [
        None,
        Some(Sel::Node("fx:{A}".into())),
        Some(Sel::Node("roll".into())),
    ] {
        let mut v = patch_view();
        v.patch.sel = sel;
        v.layout(&d, &th, 1440.0, 880.0);
        v.layout(&d, &th, 1440.0, 880.0);
        for it in v
            .items()
            .iter()
            .filter(|i| i.ctl != Ctl::None && i.r.w > 4.0 && i.r.h > 4.0)
        {
            // Un cable se touche sur son trait (voir plus haut).
            if matches!(it.look, Look::Cable { .. }) {
                continue;
            }
            let (x, y) = (it.r.cx(), it.r.cy());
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
            // Ce qui est pose par-dessus l'emporte : un port, une poignee,
            // un bouton d'un noeud, la legende et le zoom sur le champ.
            let over = matches!(
                got,
                Ctl::PatchPort(..)
                    | Ctl::PatchHandle(_)
                    | Ctl::PatchCable(_)
                    | Ctl::Macro(_)
                    | Ctl::Roll
                    | Ctl::RollAxis(_)
                    | Ctl::PatchExpose(_)
                    | Ctl::PatchToPanels
                    | Ctl::PatchFit
                    | Ctl::PatchZoom
                    | Ctl::PatchArrange
                    | Ctl::FxVerb(..)
                    | Ctl::FxHead(_)
            );
            let under = matches!(
                it.ctl,
                Ctl::PatchField | Ctl::PatchNode(_) | Ctl::FxHead(_) | Ctl::FxList
            );
            assert!(
                got == it.ctl || (over && under),
                "{:?} at ({x}, {y}) gives {got:?}",
                it.ctl
            );
        }
    }
}

#[test]
fn a_right_click_opens_the_usual_menus() {
    let w = mock_world();
    let p_ = plan(&w.t, &chain(), &Ctx::default());
    let src = mock_source();
    let d = Data {
        source: Some(&src),
        guids: mock_guids(),
        ..data(&w, &p_)
    };
    let th = his_theme();
    let mut v = patch_view();
    v.layout(&d, &th, 1440.0, 880.0);
    let right = |v: &mut View, (x, y): (f32, f32)| v.event(&down(x, y, Button::Right, none()));
    let at = center(&v, &Ctl::PatchNode("fx:{C}".into()));
    assert_eq!(
        right(&mut v, at),
        Some(Act::Menu(Ctl::FxHead("{C}".into()), at.0, at.1))
    );
    let at = center(&v, &Ctl::PatchNode("mod:301".into()));
    assert_eq!(
        right(&mut v, at),
        Some(Act::Menu(Ctl::Tile(301), at.0, at.1))
    );
    let id = format!("m:{}:302", pkey("{C}", 0));
    let at = center(&v, &Ctl::PatchHandle(id));
    assert_eq!(
        right(&mut v, at),
        Some(Act::Menu(Ctl::Knob(pkey("{C}", 0)), at.0, at.1))
    );
    // Le fond du champ n'a pas de menu.
    let f = v.patch.cam.field;
    assert_eq!(right(&mut v, (f.right() - 30.0, f.y + 20.0)), None);
}

/// Les places du graphe de la maquette (`--ignored --nocapture`) : a
/// comparer aux nombres de `Patch.dc.html`.
#[test]
#[ignore]
fn print_the_mock_places() {
    let w = mock_world();
    let p_ = plan(&w.t, &chain(), &Ctx::default());
    let src = mock_source();
    let d = Data {
        source: Some(&src),
        guids: mock_guids(),
        ..data(&w, &p_)
    };
    let th = his_theme();
    let mut v = patch_view();
    v.layout(&d, &th, 1440.0, 880.0);
    for n in &v.patch.graph.nodes {
        eprintln!(
            "{:10} x {:6.0} y {:6.0} w {:4.0} h {:4.0}",
            n.id, n.x, n.y, n.w, n.h
        );
    }
    eprintln!(
        "field {:?} pan {:?} zoom {}",
        v.patch.cam.field, v.patch.pan, v.patch.zoom
    );
}

#[test]
fn a_patch_frame_costs_little() {
    let w = mock_world();
    let p_ = plan(&w.t, &chain(), &Ctx::default());
    let src = mock_source();
    let d = Data {
        source: Some(&src),
        guids: mock_guids(),
        ..data(&w, &p_)
    };
    let mut b = Bench::new(1786, 1310);
    b.th = his_theme();
    let mut v = patch_view();
    // Une premiere image (les glyphes et les icones se mettent en cache).
    b.shot(&mut v, &d, "patch_perf");
    let n = 20;
    let t0 = std::time::Instant::now();
    for _ in 0..n {
        v.layout(&d, &b.th, 1786.0, 1310.0);
    }
    let build = t0.elapsed().as_secs_f64() * 1000.0 / n as f64;
    let t0 = std::time::Instant::now();
    for _ in 0..n {
        v.layout(&d, &b.th, 1786.0, 1310.0);
        let mut cv = Canvas::new(&mut b.s, &mut b.k);
        v.draw(&mut cv, &mut b.t, &mut b.icons, &b.th);
    }
    let full = t0.elapsed().as_secs_f64() * 1000.0 / n as f64;
    eprintln!("PATCH : construire {build:.2} ms, image complete {full:.2} ms");
    // En test (non optimise), large : la vraie mesure est dans REAPER.
    assert!(build < 50.0 && full < 300.0, "{build} {full}");
}

#[test]
fn the_inspector_shows_the_usual_controls() {
    let w = mock_world();
    let p_ = plan(&w.t, &chain(), &Ctx::default());
    let src = mock_source();
    let d = Data {
        source: Some(&src),
        guids: mock_guids(),
        ..data(&w, &p_)
    };
    let th = his_theme();
    let mut v = patch_view();
    // Rien de choisi : les liens en puces ; une puce choisit son cable.
    v.layout(&d, &th, 1440.0, 880.0);
    let id = format!("m:{}:302", pkey("{C}", 0));
    let chip = v
        .items()
        .iter()
        .find(|i| i.ctl == Ctl::PatchCable(id.clone()) && matches!(i.look, Look::LinkChip { .. }))
        .unwrap()
        .r;
    press(&mut v, chip.cx(), chip.cy());
    release(&mut v, chip.cx(), chip.cy());
    assert_eq!(v.patch.sel, Some(Sel::Cable(id.clone())));
    // Le cable : sa profondeur (le meme LinkDepth que l'onglet des liens),
    // « Remove » le retire par le chemin de toujours.
    v.layout(&d, &th, 1440.0, 880.0);
    assert!(
        v.items()
            .iter()
            .any(|i| i.ctl == Ctl::LinkDepth(pkey("{C}", 0), 0))
    );
    let rm = rect(&v, &Ctl::PatchRemove);
    press(&mut v, rm.cx(), rm.cy());
    assert_eq!(
        release(&mut v, rm.cx(), rm.cy()),
        Some(Act::Click(Ctl::LinkRemove(pkey("{C}", 0), 0), none()))
    );
    // Un effet : sa carte de toujours (ses boutons, sa fenetre).
    v.patch.sel = Some(Sel::Node("fx:{A}".into()));
    v.layout(&d, &th, 1440.0, 880.0);
    assert!(v.items().iter().any(|i| i.ctl == Ctl::Knob(pkey("{A}", 2))));
    assert!(
        v.items()
            .iter()
            .any(|i| i.ctl == Ctl::FxVerb("{A}".into(), 0))
    );
    // Un double-clic sur un bouton de l'inspecteur : son defaut.
    let k = rect(&v, &Ctl::Knob(pkey("{A}", 2)));
    let a = v.event(&Ev::Down {
        x: k.cx(),
        y: k.cy(),
        b: Button::Left,
        dbl: true,
        mods: none(),
    });
    assert_eq!(a, Some(Act::Reset(Ctl::Knob(pkey("{A}", 2)))));
    v.event(&up(k.cx(), k.cy(), Button::Left, none()));
    // La Source, le sequenceur, un modulateur, le pad, les macros : leurs
    // panneaux de toujours.
    for (n, c) in [
        ("src", Ctl::SourceOn),
        ("seq", Ctl::SeqRollAll),
        ("mod:301", Ctl::ShapeKnob(0)),
        ("pad", Ctl::Pad),
        ("mac", Ctl::MacroDot(1)),
    ] {
        v.patch.sel = Some(Sel::Node(n.into()));
        if n == "mod:301" {
            v.sel_slot = 301;
        }
        v.layout(&d, &th, 1440.0, 880.0);
        let insp = v.patch.inspector;
        assert!(
            v.items()
                .iter()
                .any(|i| i.ctl == c && insp.has(i.r.cx(), i.r.cy())),
            "{n} : {c:?}"
        );
    }
}

/// Un lien tire d'une sortie et lache sur la poignee de profondeur d'un
/// cable : la source module le montant de ce lien (le meme `Act::Drop` que
/// la puce sous un bouton). Pendant le geste, la poignee dit ce qu'elle
/// fera. Et le popover d'un bouton module s'ouvre dans l'inspecteur.
#[test]
fn a_link_dropped_on_a_depth_handle_modulates_that_amount() {
    let w = mock_world();
    let p_ = plan(&w.t, &chain(), &Ctx::default());
    let src = mock_source();
    let d = Data {
        source: Some(&src),
        guids: mock_guids(),
        ..data(&w, &p_)
    };
    let th = his_theme();
    let mut v = patch_view();
    v.layout(&d, &th, 1440.0, 880.0);
    let n = v.patch.graph.node("mod:304").unwrap();
    let out = n.out_port(304).unwrap();
    let (ox, oy) = center(&v, &Ctl::PatchPort("mod:304".into(), out as u16));
    // La poignee du lien de Macro 2 sur Band 2 Freq (sa deuxieme source).
    let key = pkey("{A}", 2);
    let id = format!("m:{key}:212");
    let (hx, hy) = center(&v, &Ctl::PatchHandle(id.clone()));
    press(&mut v, ox, oy);
    v.event(&mv(ox + 30.0, oy + 30.0, none()));
    v.event(&mv(hx, hy, none()));
    assert_eq!(v.hover, Ctl::PatchHandle(id.clone()));
    v.layout(&d, &th, 1440.0, 880.0);
    let tag = v
        .items()
        .iter()
        .any(|i| matches!(&i.look, Look::Tag { text, .. } if text == "Macro 2 amount"));
    assert!(tag, "la poignee dit ce que fera le lacher");
    let a = release(&mut v, hx, hy);
    assert_eq!(a, Some(Act::Drop(304, Ctl::DmodDrop(key.clone(), 1))));
    assert!(v.patch.link.is_none());
    // La poignee d'un axe du pad n'est pas un lien : rien.
    v.layout(&d, &th, 1440.0, 880.0);
    let xid = format!("x:{}", pkey("{A}", 3));
    let (px, py) = center(&v, &Ctl::PatchHandle(xid));
    press(&mut v, ox, oy);
    v.event(&mv(ox + 30.0, oy + 30.0, none()));
    v.event(&mv(px, py, none()));
    assert_eq!(release(&mut v, px, py), None);
    // L'inspecteur d'un effet : le popover de son bouton module.
    v.patch.sel = Some(Sel::Node("fx:{A}".into()));
    v.layout(&d, &th, 1440.0, 880.0);
    let k = Ctl::Knob(key.clone());
    let r = rect(&v, &k);
    press(&mut v, r.cx(), r.cy());
    release(&mut v, r.cx(), r.cy());
    v.layout(&d, &th, 1440.0, 880.0);
    let mp = v.mod_pop().expect("ouvert dans l'inspecteur");
    assert_eq!(mp.key, key);
    let card = v
        .items()
        .iter()
        .find_map(|i| match i.look {
            Look::ModCard { tray: false, .. } => Some(i.r),
            _ => None,
        })
        .expect("pose");
    // L'inspecteur est en bas : la fenetre se pose au-dessus du bouton.
    assert!(card.bottom() <= r.y, "{card:?} {r:?}");
    assert!(card.y >= 0.0);
    let mut b = Bench::new(1440, 880);
    b.th = th.clone();
    b.shot(&mut v, &d, "modpop_patch");
}

/// INIT : ce que PATCH retient d'une piste part (ses places, ses
/// parametres montres), celui des autres pistes reste ; Ctrl+Z le rend tel
/// quel. La vue se ferme : rien de choisi, aucun popover, le grand editeur
/// ferme, ses outils gardes.
#[test]
fn init_takes_a_track_away_from_patch_and_undo_gives_it_back() {
    let mut v = View::new();
    v.patch.track = "{T1}".into();
    v.patch.place("src", 10.0, 232.0);
    v.patch.place("mod:301", 300.0, 20.0);
    v.patch.expose("{A}#3");
    v.patch.track = "{T2}".into();
    v.patch.place("src", 50.0, 60.0);
    v.patch.track = "{T1}".into();
    let before = (v.patch.pos.clone(), v.patch.exposed.clone());
    let (pos, exp) = v.patch.take_track("{T1}");
    assert_eq!(pos.as_ref().map(Vec::len), Some(2));
    assert_eq!(exp, Some(vec!["{A}#3".to_string()]));
    assert!(v.patch.positions().is_empty() && v.patch.exposed_keys().is_empty());
    assert_eq!(v.patch.pos.len(), 1, "l'autre piste garde ses places");
    // Rien a retirer une seconde fois.
    assert_eq!(v.patch.take_track("{T1}"), (None, None));
    v.patch.give_track("{T1}", pos, exp);
    let mut a = before.0.clone();
    let mut b = v.patch.pos.clone();
    a.sort_by(|x, y| x.0.cmp(&y.0));
    b.sort_by(|x, y| x.0.cmp(&y.0));
    assert_eq!(a, b);
    assert_eq!(v.patch.exposed, before.1);
    // Rendre rien ne cree rien.
    v.patch.give_track("{T9}", None, Some(Vec::new()));
    assert!(!v.patch.pos.iter().any(|(t, _)| t == "{T9}"));
    assert!(!v.patch.exposed.iter().any(|(t, _)| t == "{T9}"));

    // La vue fermee par Init.
    v.big.tool = crate::big::Tool::Brush;
    v.open_big(301);
    v.sel_slot = 302;
    v.map = true;
    v.dev.sel = Some("{FX}".into());
    v.patch.sel = Some(Sel::Node("src".into()));
    v.carry = Some((301, 4.0, 5.0));
    v.shut();
    assert!(!v.big_open());
    assert_eq!(v.big.tool, crate::big::Tool::Brush, "l'outil reste");
    assert_eq!(v.sel_slot, 0);
    assert!(!v.map && v.dev.sel.is_none() && v.patch.sel.is_none());
    assert!(v.pop.is_none() && v.carry.is_none() && v.mod_pop().is_none());
    assert!(v.take_pending().is_empty(), "aucun geste rejoue");
}
