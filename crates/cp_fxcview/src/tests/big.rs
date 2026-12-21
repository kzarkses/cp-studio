//! Le grand editeur d'une forme hors de REAPER : l'ouvrir, le fermer, chaque
//! geste et ce qu'il ecrit (par `cp_shape::edit`), les aimants, le pinceau,
//! les ecritures retenues d'un geste, la tete qui ne repeint que sa bande, et
//! des planches (`%TEMP%\cp_fxc_big_*.png`) face a la maquette
//! (`ShapeEditor.dc.html`).

use std::time::{Duration, Instant};

use super::*;
use crate::big::{SNAP_SCALE, THROTTLE, Tool};
use cp_shape::edit::SnapY;
use cp_shape::{Mode, Preset, Seg, Shape, snap_x, snap_y};

const W: f32 = 1440.0;
const H: f32 = 880.0;

/// Une vue en grand, le grand editeur ouvert sur la forme `slot`, posee.
fn opened(d: &Data, slot: i32) -> View {
    let mut v = fx_view();
    v.show_panel("mods");
    v.open_big(slot);
    v.layout(d, &his_theme(), W, H);
    v
}

/// Le point (x, y de 0 a 1) a l'ecran.
fn at(v: &View, x: f64, y: f64) -> (f32, f32) {
    let p = v.big.geo.plot;
    (p.x + p.w * x as f32, p.bottom() - p.h * y as f32)
}

/// La forme que porte une ecriture du grand editeur, et si c'est une fin.
fn drawn(a: &Option<Act>) -> (Shape, bool) {
    match a {
        Some(Act::ShapeDraw(_, s, end)) => ((**s).clone(), *end),
        a => panic!("pas une ecriture : {a:?}"),
    }
}

fn press(v: &mut View, x: f32, y: f32, m: Mods) -> Option<Act> {
    v.event(&down(x, y, Button::Left, m))
}

fn dbl_press(v: &mut View, x: f32, y: f32, m: Mods) -> Option<Act> {
    v.event(&Ev::Down {
        x,
        y,
        b: Button::Left,
        dbl: true,
        mods: m,
    })
}

fn release(v: &mut View, x: f32, y: f32) -> Option<Act> {
    v.event(&up(x, y, Button::Left, none()))
}

/// Le geste suivant ne doit pas attendre la cadence d'ecriture.
fn unthrottle(v: &mut View) {
    v.big.sent = Some(Instant::now() - THROTTLE * 2);
}

/// La forme du slot dans le monde (le module l'aurait ecrite).
fn put_shape(w: &mut World, slot: i32, s: Shape) {
    let m = w.mods.iter_mut().find(|m| m.slot == Some(slot)).unwrap();
    m.shape = Some(s);
}

fn the_shape(w: &World, slot: i32) -> Shape {
    w.mods
        .iter()
        .find(|m| m.slot == Some(slot))
        .and_then(|m| m.shape.clone())
        .unwrap()
}

fn shift() -> Mods {
    Mods {
        shift: true,
        ..Mods::default()
    }
}

fn alt() -> Mods {
    Mods {
        alt: true,
        ..Mods::default()
    }
}

fn mods_shape(v: &View) -> Option<Mode> {
    v.items().iter().find_map(|i| match (&i.ctl, &i.look) {
        (Ctl::ShapeMode(m), Look::Seg { sel: true, .. }) => Mode::from_index(*m),
        _ => None,
    })
}

fn label_of(v: &View, c: &Ctl) -> String {
    v.items()
        .iter()
        .rev()
        .find(|i| &i.ctl == c)
        .map(|i| match &i.look {
            Look::Knob { label, value, .. } => format!("{label}|{value}"),
            Look::Menu { label, .. } | Look::Button { label, .. } | Look::Chip { label, .. } => {
                label.clone()
            }
            l => format!("{l:?}"),
        })
        .unwrap_or_default()
}

#[test]
fn it_opens_from_the_compact_editor_a_tile_or_a_node_and_closes() {
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = data(&w, &p);
    let th = his_theme();
    let mut v = fx_view();
    v.show_panel("mods");
    v.sel_slot = 301;
    v.layout(&d, &th, W, H);
    assert!(!v.big_open());
    assert!(!v.items().iter().any(|i| i.ctl == Ctl::ShapeVeil));
    // Le bouton d'agrandissement de l'editeur compact.
    let e = rect(&v, &Ctl::ShapeExpand);
    v.event(&down(e.cx(), e.cy(), Button::Left, none()));
    assert_eq!(
        v.event(&up(e.cx(), e.cy(), Button::Left, none())),
        Some(Act::Changed)
    );
    assert!(v.big_open());
    assert_eq!(v.big.slot, 301);
    v.layout(&d, &th, W, H);
    // Le voile, la carte, ses controles, par-dessus tout.
    let veil = v
        .items()
        .iter()
        .position(|i| i.ctl == Ctl::ShapeVeil)
        .unwrap();
    for c in [
        Ctl::ShapeClose,
        Ctl::ShapeMode(0),
        Ctl::ShapePreset,
        Ctl::ModGlobal,
        Ctl::ShapeKnob(0),
        Ctl::ShapeSyncOn,
        Ctl::ShapeSync,
        Ctl::ShapePol(true),
        Ctl::ShapePol(false),
        Ctl::ShapeKnob(1),
        Ctl::ShapeKnob(2),
        Ctl::ShapeKnob(3),
        Ctl::ShapeSeed,
        Ctl::ShapeTool(0),
        Ctl::ShapeTool(1),
        Ctl::ShapeGrid,
        Ctl::ShapeSnap,
        Ctl::ShapeFlip(true),
        Ctl::ShapeFlip(false),
        Ctl::ShapeClear,
        Ctl::ShapeHelp,
        Ctl::ShapeArea,
    ] {
        let k = v.items().iter().rposition(|i| i.ctl == c);
        assert!(k.is_some_and(|k| k > veil), "{c:?}");
        let r = rect(&v, &c);
        assert_eq!(v.hit(r.cx(), r.cy()), c, "{c:?} sous la souris");
    }
    // La WorkStation dessous ne se touche plus : le voile prend la souris.
    let tile = v
        .items()
        .iter()
        .find(|i| i.ctl == Ctl::Tile(302))
        .unwrap()
        .r;
    assert_eq!(v.hit(tile.cx(), tile.cy()), Ctl::ShapeVeil);
    assert_eq!(press(&mut v, 5.0, H - 5.0, none()), None);
    assert_eq!(release(&mut v, 5.0, H - 5.0), None);
    assert_eq!(
        v.event(&Ev::Wheel {
            x: 5.0,
            y: H - 5.0,
            dx: 0.0,
            dy: -1.0,
            mods: none(),
        }),
        None
    );
    // Echap le ferme (et seulement Echap : le reste va a REAPER).
    assert_eq!(v.key_use(vk::ESCAPE, none()), KeyUse::Eat);
    assert_eq!(v.key_use(vk::DELETE, none()), KeyUse::NotMine);
    assert_eq!(v.key(vk::DELETE, none()), None);
    assert_eq!(v.key(vk::ESCAPE, none()), Some(Act::Changed));
    assert!(!v.big_open());
    v.layout(&d, &th, W, H);
    assert!(!v.items().iter().any(|i| i.ctl == Ctl::ShapeVeil));
    // Un double-clic sur une tuile de forme l'ouvre (le premier clic la
    // choisit) ; une source de note, non.
    let t = rect(&v, &Ctl::Tile(302));
    v.event(&down(t.cx(), t.cy(), Button::Left, none()));
    let a = v.event(&up(t.cx(), t.cy(), Button::Left, none()));
    assert_eq!(a, Some(Act::Click(Ctl::Tile(302), none())));
    assert_eq!(
        dbl_press(&mut v, t.cx(), t.cy(), none()),
        Some(Act::Changed)
    );
    release(&mut v, t.cx(), t.cy());
    assert_eq!((v.big.slot, v.sel_slot), (302, 302));
    v.layout(&d, &th, W, H);
    // La croix le ferme.
    let x = rect(&v, &Ctl::ShapeClose);
    press(&mut v, x.cx(), x.cy(), none());
    assert_eq!(release(&mut v, x.cx(), x.cy()), Some(Act::Changed));
    assert!(!v.big_open());
    v.layout(&d, &th, W, H);
    let n = rect(&v, &Ctl::Tile(231));
    dbl_press(&mut v, n.cx(), n.cy(), none());
    release(&mut v, n.cx(), n.cy());
    assert!(!v.big_open(), "une source de note n'a pas de forme");
    // Une autre piste (le choix tombe) : il se ferme.
    v.open_big(303);
    v.layout(&d, &th, W, H);
    assert!(v.big_open());
    v.sel_slot = 0;
    v.layout(&d, &th, W, H);
    assert!(!v.big_open());
    // PATCH : un double-clic sur le noeud d'une forme, par-dessus le
    // graphe ; Echap rend le graphe tel quel.
    let mut v = View::new();
    v.set_patch(true);
    v.layout(&d, &th, W, H);
    let r = rect(&v, &Ctl::PatchNode("mod:304".into()));
    let (x, y) = (r.cx(), r.y + 6.0);
    assert_eq!(v.hit(x, y), Ctl::PatchNode("mod:304".into()));
    assert_eq!(dbl_press(&mut v, x, y, none()), Some(Act::Changed));
    release(&mut v, x, y);
    assert!(v.patch_on());
    assert_eq!((v.big.slot, v.sel_slot), (304, 304));
    v.layout(&d, &th, W, H);
    assert_eq!(mods_shape(&v), Some(Mode::Sustain));
    assert_eq!(v.key(vk::ESCAPE, none()), Some(Act::Changed));
    assert!(v.patch_on() && !v.big_open());
}

#[test]
fn every_gesture_is_an_edit_of_cp_shape() {
    let mut w = world();
    let th = his_theme();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let base = the_shape(&w, 304);
    let (gn, snap) = (16, SnapY::Free);
    // 1. Tirer un point : move_point, cale sur GRID X (1/16).
    let d = data(&w, &p);
    let mut v = opened(&d, 304);
    let (x, y) = at(&v, 0.4, 0.6);
    assert_eq!(press(&mut v, x, y, none()), None, "un point pris");
    assert_eq!(v.big.sel, Some(2));
    let (x1, y1) = at(&v, 0.53, 0.75);
    let (s, end) = drawn(&v.event(&mv(x1, y1, none())));
    let (fx, fy) = (
        ((x1 - v.big.geo.plot.x) / v.big.geo.plot.w) as f64,
        ((v.big.geo.plot.bottom() - y1) / v.big.geo.plot.h) as f64,
    );
    let mut want = base.clone();
    want.move_point(2, snap_x(fx, gn), snap_y(fy, &snap));
    assert_eq!((s, end), (want.clone(), false));
    assert_eq!(want.points()[2].x, 0.5);
    let (s, end) = drawn(&release(&mut v, x1, y1));
    assert_eq!((s, end), (want.clone(), true), "le relachement : la fin");
    // Maj : sans aimant.
    let mut v = opened(&d, 304);
    let (x, y) = at(&v, 0.4, 0.6);
    press(&mut v, x, y, shift());
    let (x1, y1) = at(&v, 0.53, 0.75);
    let (s, _) = drawn(&v.event(&mv(x1, y1, shift())));
    assert!((s.points()[2].x - 0.53).abs() < 1e-3, "{:?}", s.points()[2]);
    release(&mut v, x1, y1);
    // 2. Un clic dans le vide : add_point (cale), ecrit tout de suite, la
    //    fin au relachement.
    let mut v = opened(&d, 304);
    let (x, y) = at(&v, 0.71, 0.33);
    let (s, end) = drawn(&press(&mut v, x, y, none()));
    let p0 = v.big.geo.plot;
    let fx = ((x - p0.x) / p0.w) as f64;
    let fy = ((p0.bottom() - y) / p0.h) as f64;
    let mut want = base.clone();
    let i = want.add_point(snap_x(fx, gn), snap_y(fy, &snap)).unwrap();
    assert_eq!((s.clone(), end), (want.clone(), false));
    assert_eq!(want.points()[i].x, 0.6875);
    assert_eq!(v.big.sel, Some(i));
    assert_eq!(drawn(&release(&mut v, x, y)), (want, true));
    // 3. Un losange tire : bend.
    let mut v = opened(&d, 304);
    let hs = |v: &View| -> Vec<(f32, f32)> {
        let a = v.big.look.clone().unwrap();
        a.handles.iter().map(|h| (h.0, h.1)).collect()
    };
    let (hx, hy) = hs(&v)[1];
    assert_eq!(v.big_hit(&base, hx, hy), Some(crate::big::Hit::Crv(1)));
    assert_eq!(press(&mut v, hx, hy, none()), None);
    let (s, _) = drawn(&v.event(&mv(hx, hy - 60.0, none())));
    let mut want = base.clone();
    want.bend(1, ((p0.bottom() - (hy - 60.0)) / p0.h) as f64);
    assert_eq!(s, want);
    assert_eq!(drawn(&release(&mut v, hx, hy - 60.0)), (want, true));
    // 4. Double-clic sur un losange : cycle_seg (courbe -> droite), puis
    //    une marche.
    let mut v = opened(&d, 304);
    press(&mut v, hx, hy, none());
    assert_eq!(release(&mut v, hx, hy), None, "un clic sans geste : rien");
    let (s, end) = drawn(&dbl_press(&mut v, hx, hy, none()));
    let mut want = base.clone();
    want.cycle_seg(1);
    assert_eq!((s.clone(), end), (want.clone(), true));
    assert_eq!(s.points()[1].seg, Seg::LINE);
    release(&mut v, hx, hy);
    put_shape(&mut w, 304, s);
    let d = data(&w, &p);
    v.layout(&d, &th, W, H);
    let (hx, hy) = hs(&v)[1];
    let (s, _) = drawn(&dbl_press(&mut v, hx, hy, none()));
    assert_eq!(s.points()[1].seg, Seg::Step);
    release(&mut v, hx, hy);
    put_shape(&mut w, 304, base.clone());
    let d = data(&w, &p);
    // 5. Alt + clic sur un losange : toggle_step.
    let mut v = opened(&d, 304);
    let (hx, hy) = hs(&v)[0];
    let (s, end) = drawn(&press(&mut v, hx, hy, alt()));
    let mut want = base.clone();
    want.toggle_step(0);
    assert_eq!((s, end), (want, true));
    release(&mut v, hx, hy);
    // 6. Double-clic sur un point : delete_point.
    let mut v = opened(&d, 304);
    let (x, y) = at(&v, 0.4, 0.6);
    press(&mut v, x, y, none());
    release(&mut v, x, y);
    let (s, end) = drawn(&dbl_press(&mut v, x, y, none()));
    let mut want = base.clone();
    want.delete_point(2);
    assert_eq!((s, end), (want, true));
    assert_eq!(v.big.sel, None);
    release(&mut v, x, y);
    // 7. Retourner, effacer : flip_h, flip_v, clear.
    let mut v = opened(&d, 304);
    for (c, f) in [
        (Ctl::ShapeFlip(true), Shape::flip_h as fn(&mut Shape)),
        (Ctl::ShapeFlip(false), Shape::flip_v),
        (Ctl::ShapeClear, Shape::clear),
    ] {
        let r = rect(&v, &c);
        press(&mut v, r.cx(), r.cy(), none());
        let (s, end) = drawn(&release(&mut v, r.cx(), r.cy()));
        let mut want = base.clone();
        f(&mut want);
        assert_eq!((s, end), (want, true), "{c:?}");
        v.big.shape = Some(base.clone());
    }
}

#[test]
fn the_sustain_label_drags_onto_a_point() {
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = data(&w, &p);
    let mut v = opened(&d, 304);
    let base = the_shape(&w, 304);
    assert_eq!(base.sus, 2);
    // L'etiquette, au-dessus de la forme, au x du point SUSTAIN.
    let (sx, _) = at(&v, base.sus_x(), 0.0);
    let y = v.big.geo.plot.y - 10.0;
    assert_eq!(v.big_hit(&base, sx, y), Some(crate::big::Hit::Sus));
    assert_eq!(press(&mut v, sx, y, none()), None);
    let (x1, _) = at(&v, 0.15, 0.0);
    let (s, _) = drawn(&v.event(&mv(x1, y, none())));
    let mut want = base.clone();
    want.sus_to(0.15);
    assert_eq!((s.sus, s.clone()), (1, want.clone()));
    // Le dessin suit pendant le geste.
    v.layout(&d, &his_theme(), W, H);
    let a = v.big.look.clone().unwrap();
    assert!((a.sus.unwrap() - at(&v, 0.12, 0.0).0).abs() < 0.5);
    assert_eq!(drawn(&release(&mut v, x1, y)), (want, true));
    // Une forme qui n'est pas SUSTAIN n'a pas d'etiquette.
    let lfo = the_shape(&w, 301);
    assert_eq!(v.big_hit(&lfo, sx, y), None);
}

#[test]
fn the_magnets_snap_and_shift_frees() {
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = data(&w, &p);
    let base = the_shape(&w, 301);
    // GRID X 1/8, SNAP Y 4 marches.
    let mut v = opened(&d, 301);
    v.big.grid = 5;
    v.big.snap = 1;
    let (x, y) = at(&v, 0.31, 0.4);
    let (s, _) = drawn(&press(&mut v, x, y, none()));
    release(&mut v, x, y);
    let mut want = base.clone();
    want.add_point(0.25, 0.5).unwrap();
    assert_eq!(s, want);
    // Une gamme (C Minor) : y = 0 un Do, deux octaves ; la hauteur la plus
    // proche permise. Maj : libre.
    let mut v = opened(&d, 301);
    v.big.snap = SNAP_SCALE + 2;
    assert_eq!(v.big.snap_name(), "C Minor");
    assert_eq!(
        v.big.snap_y(),
        SnapY::Scale {
            mask: crate::panels::SEQ_MASKS[2] as u16,
            root: 0,
            range: 24
        }
    );
    let (x, y) = at(&v, 0.6, 4.4 / 24.0);
    let (s, _) = drawn(&press(&mut v, x, y, none()));
    release(&mut v, x, y);
    let i = s
        .points()
        .iter()
        .position(|q| (q.x - 0.625).abs() < 1e-9)
        .unwrap();
    // 4,4 demi-tons : E (4) n'est pas du mineur, Eb (3) et F (5) le sont ;
    // le plus proche est F.
    assert!(
        (s.points()[i].y - 5.0 / 24.0).abs() < 1e-12,
        "{}",
        s.points()[i].y
    );
    let mut v = opened(&d, 301);
    v.big.snap = SNAP_SCALE + 2;
    let (s, _) = drawn(&press(&mut v, x, y, shift()));
    let q = s
        .points()
        .iter()
        .find(|q| (q.x - 0.6).abs() < 2e-3)
        .expect("libre en x");
    assert!((q.y - 4.4 / 24.0).abs() < 2e-3);
    // La tonique change le nom et les degres ; les etiquettes sont celles du
    // sequenceur (bemols du mineur).
    let mut v = opened(&d, 301);
    v.big.snap = SNAP_SCALE + 2;
    v.big.root = 2;
    assert_eq!(v.big.snap_name(), "D Minor");
    v.layout(&d, &his_theme(), W, H);
    let a = v.big.look.clone().unwrap();
    let labels: Vec<&str> = a.ylab.iter().map(|l| l.1.as_str()).collect();
    assert!(
        labels.contains(&"D3") && labels.contains(&"B♭"),
        "{labels:?}"
    );
    // Les menus GRID X et SNAP Y : des popovers de la vue.
    let mut v = opened(&d, 301);
    let g = rect(&v, &Ctl::ShapeGrid);
    press(&mut v, g.cx(), g.cy(), none());
    release(&mut v, g.cx(), g.cy());
    assert_eq!(v.pop.as_ref().map(|p| p.ctx), Some(crate::big::POP_GRID));
    v.pop = None;
    assert_eq!(
        v.big_pop_out(crate::big::POP_GRID, cp_ui::pop::Out::Pick(9)),
        Some(Act::Changed)
    );
    assert_eq!(v.big.grid_n(), 32);
    let sn = rect(&v, &Ctl::ShapeSnap);
    press(&mut v, sn.cx(), sn.cy(), none());
    release(&mut v, sn.cx(), sn.cy());
    assert_eq!(v.pop.as_ref().map(|p| p.ctx), Some(crate::big::POP_SNAP));
    v.pop = None;
    v.big_pop_out(crate::big::POP_SNAP, cp_ui::pop::Out::Pick(103));
    assert_eq!(v.big.snap_name(), "C Dorian");
    v.big_pop_out(crate::big::POP_SNAP, cp_ui::pop::Out::Pick(207));
    assert_eq!(v.big.snap_name(), "G Dorian");
    v.big_pop_out(crate::big::POP_SNAP, cp_ui::pop::Out::Pick(3));
    assert_eq!(v.big.snap_name(), "8 steps");
}

#[test]
fn the_brush_paints_steps_on_grid_x_and_fills_skipped_cells() {
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = data(&w, &p);
    let base = the_shape(&w, 301);
    let mut v = opened(&d, 301);
    let r = rect(&v, &Ctl::ShapeTool(1));
    press(&mut v, r.cx(), r.cy(), none());
    release(&mut v, r.cx(), r.cy());
    assert_eq!(v.big.tool, Tool::Brush);
    v.big.grid = 4; // 1/6
    v.big.snap = 1; // 4 marches
    v.layout(&d, &his_theme(), W, H);
    // La case 1 (1/6 .. 2/6), a 0,8 -> 0,75.
    let (x, y) = at(&v, 0.25, 0.8);
    let (s, _) = drawn(&press(&mut v, x, y, none()));
    let mut want = base.clone();
    want.brush(1.0 / 6.0, 2.0 / 6.0, 0.75);
    assert_eq!(s, want);
    // La case 4 d'un coup, a 0,3 -> 0,25 : les cases 2 et 3 prennent la
    // droite qui relie les deux (calee).
    unthrottle(&mut v);
    let (x2, y2) = at(&v, 0.75, 0.3);
    let (s, _) = drawn(&v.event(&mv(x2, y2, none())));
    let lerp = |t: f64| snap_y(0.75 + (0.25 - 0.75) * t, &SnapY::Steps(4));
    want.brush(2.0 / 6.0, 3.0 / 6.0, lerp(1.0 / 3.0));
    want.brush(3.0 / 6.0, 4.0 / 6.0, lerp(2.0 / 3.0));
    want.brush(4.0 / 6.0, 5.0 / 6.0, 0.25);
    assert_eq!(s, want);
    for (c, y) in [(1, 0.75), (2, 0.5), (3, 0.5), (4, 0.25)] {
        assert_eq!(s.value_at((c as f64 + 0.5) / 6.0), y, "case {c}");
    }
    // La meme case, la meme hauteur : rien de plus.
    unthrottle(&mut v);
    assert_eq!(v.event(&mv(x2 + 2.0, y2, none())), None);
    assert_eq!(drawn(&release(&mut v, x2, y2)), (want, true));
    // GRID X libre : seize colonnes ; Maj : la hauteur libre.
    let mut v = opened(&d, 301);
    v.big.tool = Tool::Brush;
    v.big.grid = 0;
    v.big.snap = 1;
    let (x, y) = at(&v, 0.53, 0.43);
    let (s, _) = drawn(&press(&mut v, x, y, shift()));
    let mut want = base.clone();
    let fy = ((v.big.geo.plot.bottom() - y) / v.big.geo.plot.h) as f64;
    want.brush(0.5, 0.5625, fy);
    assert_eq!(s, want);
}

#[test]
fn a_drag_writes_at_a_sane_rate_and_always_on_release() {
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = data(&w, &p);
    let mut v = opened(&d, 304);
    let (x, y) = at(&v, 0.4, 0.6);
    press(&mut v, x, y, none());
    // Le premier mouvement ecrit tout de suite (le son suit).
    let (x1, y1) = at(&v, 0.45, 0.7);
    let (_, end) = drawn(&v.event(&mv(x1, y1, none())));
    assert!(!end);
    // Le suivant, dans la meme cadence : retenu ; le brouillon le tient.
    let (x2, y2) = at(&v, 0.5, 0.8);
    v.big.sent = Some(Instant::now());
    assert_eq!(v.event(&mv(x2, y2, none())), None);
    assert!(v.big.unsent);
    let near = |a: f64, b: f64| (a - b).abs() < 1e-4;
    assert!(near(v.big.shown().unwrap().points()[2].y, 0.8));
    // L'image le rattrape quand la cadence le permet, pas avant.
    let now = v.big.sent.unwrap();
    assert_eq!(v.shape_flush(now + Duration::from_millis(10)), None);
    let (s, end) = drawn(&v.shape_flush(now + THROTTLE));
    assert!(near(s.points()[2].y, 0.8) && !end);
    assert!(!v.big.unsent);
    assert_eq!(v.shape_flush(now + THROTTLE * 3), None, "rien a rattraper");
    // Un mouvement retenu puis le relachement : la fin porte le dernier
    // dessin.
    let (x3, y3) = at(&v, 0.5, 0.9);
    v.big.sent = Some(Instant::now());
    assert_eq!(v.event(&mv(x3, y3, none())), None);
    let (s, end) = drawn(&release(&mut v, x3, y3));
    assert!(near(s.points()[2].y, 0.9) && end);
    assert_eq!(v.big.draft, None);
    // Le dessin montre la forme ecrite (pas celle d'avant) jusqu'a ce que le
    // module la rende.
    assert!(near(v.big.shown().unwrap().points()[2].y, 0.9));
    // Une souris perdue en plein geste : la fin s'ecrit quand meme.
    let mut v = opened(&d, 304);
    press(&mut v, x, y, none());
    drawn(&v.event(&mv(x1, y1, none())));
    v.cancel();
    let pend = v.take_pending();
    assert_eq!(pend.len(), 1);
    assert!(matches!(&pend[0], Act::ShapeDraw(304, _, true)));
    // Echap en plein geste : il se ferme, la fin s'ecrit.
    let mut v = opened(&d, 304);
    press(&mut v, x, y, none());
    drawn(&v.event(&mv(x1, y1, none())));
    v.key(vk::ESCAPE, none());
    assert!(matches!(
        v.take_pending().as_slice(),
        [Act::ShapeDraw(304, _, true)]
    ));
}

#[test]
fn the_controls_follow_the_shape_and_presets_bring_their_mode() {
    let mut w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let th = his_theme();
    // Un preset pose sur la forme (le module : Preset::apply) : ses points
    // et son mode, que le grand editeur montre.
    for pr in [
        Preset::Pluck,
        Preset::Adsr,
        Preset::TranceGate,
        Preset::Sine,
    ] {
        let mut s = the_shape(&w, 302);
        pr.apply(&mut s);
        put_shape(&mut w, 302, s);
        let d = data(&w, &p);
        let v = opened(&d, 302);
        assert_eq!(mods_shape(&v), Some(pr.mode()), "{}", pr.name());
        assert_eq!(label_of(&v, &Ctl::ShapePreset), pr.name());
        let first = if pr.mode().loops() { "RATE" } else { "TIME" };
        assert!(label_of(&v, &Ctl::ShapeKnob(0)).starts_with(first));
        let a = v.big.look.clone().unwrap();
        assert_eq!(a.pts.len(), pr.points().len());
        assert_eq!(a.sus.is_some(), pr.mode() == Mode::Sustain);
        assert_eq!(a.looping, pr.mode().loops());
    }
    // RATE libre : sa loi logarithmique jusqu'a 1 kHz, « 250 Hz ».
    let mut s = the_shape(&w, 301);
    s.sync = None;
    s.hz = 250.0;
    put_shape(&mut w, 301, s.clone());
    let d = data(&w, &p);
    let v = opened(&d, 301);
    assert_eq!(label_of(&v, &Ctl::ShapeKnob(0)), "RATE|250 Hz");
    assert_eq!(label_of(&v, &Ctl::ShapeSyncOn), "SYNC");
    // SYNC eteint : la division d'avant reste montree (estompee).
    assert_eq!(label_of(&v, &Ctl::ShapeSync), "1 bar");
    s.hz = 1000.0;
    put_shape(&mut w, 301, s);
    let d = data(&w, &p);
    let v = opened(&d, 301);
    assert_eq!(label_of(&v, &Ctl::ShapeKnob(0)), "RATE|1.0 kHz");
    // Les boutons de toujours : le double-clic rend le defaut.
    let mut v = opened(&d, 301);
    let k = rect(&v, &Ctl::ShapeKnob(1));
    let acts = double_click(&mut v, k.cx(), k.cy(), none());
    assert_eq!(acts[2], Some(Act::Reset(Ctl::ShapeKnob(1))));
    // Un reglage mene : ses anneaux de modulation, sur le grand editeur
    // aussi.
    let guids = Guids {
        shapes: Some("{H}".into()),
        ..Guids::default()
    };
    use cp_fxc::slots::shapes::{Field, p as sp};
    let mut ps = PState {
        sel: true,
        base: 0.5,
        x: false,
        y: false,
        ..PState::default()
    };
    ps.add_source(302).unwrap();
    w.t.params.insert(pkey("{H}", sp(1, Field::Amount)), ps);
    let d = Data {
        guids,
        ..data(&w, &p)
    };
    v.layout(&d, &th, W, H);
    let rings = v
        .items()
        .iter()
        .rev()
        .find_map(|i| match (&i.ctl, &i.look) {
            (Ctl::ShapeKnob(1), Look::Knob { rings, .. }) => Some(rings.len()),
            _ => None,
        });
    assert_eq!(rings, Some(1));
}

#[test]
fn the_head_repaints_only_its_band_and_partial_equals_full() {
    let mut w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let mut b = Bench::new(W as i32, H as i32);
    b.th = his_theme();
    let mut v = fx_view();
    v.show_panel("mods");
    v.sel_slot = 304;
    v.open_big(304);
    let d = data(&w, &p);
    paint_frame(&mut b, &mut v, &d);
    paint_frame(&mut b, &mut v, &d);
    let check = |b: &mut Bench, v: &View, what: &str| {
        let full = full_px(b, v);
        let bad =
            b.s.px
                .iter()
                .zip(&full)
                .filter(|(a, c)| {
                    (0..4).any(|s| ((**a >> (s * 8)) & 255).abs_diff((**c >> (s * 8)) & 255) > 2)
                })
                .count();
        if bad > 0 {
            let path = std::env::temp_dir().join("cp_fxc_big_partial.png");
            std::fs::write(&path, png::encode(&b.s)).unwrap();
        }
        assert_eq!(
            bad, 0,
            "{what} : {bad} pixels differents de l'image entiere"
        );
    };
    // La tete avance (la tuile de dessous aussi, cachee par la carte) :
    // deux bandes etroites, rien d'autre.
    for (k, x) in [0.25, 0.33, 0.9, 0.05].into_iter().enumerate() {
        w.heads.insert(304, x);
        w.heads.insert(301, 0.1 * k as f64);
        let d = data(&w, &p);
        v.layout(&d, &b.th, W, H);
        let dmg = v.damage().expect("une partie seulement");
        let area: f32 = dmg.iter().map(|r| r.w * r.h).sum();
        assert!(
            area < 0.06 * W * H,
            "la tete ne repeint que sa bande : {dmg:?}"
        );
        // Le dessin lui-meme n'est jamais repeint en entier.
        let a = v.big.geo.area;
        assert!(dmg.iter().all(|r| r.w < 0.25 * a.w), "{dmg:?}");
        for r in &dmg {
            let mut cv = Canvas::new(&mut b.s, &mut b.k);
            if cv.push_clip(r.x, r.y, r.w, r.h) {
                v.draw(&mut cv, &mut b.t, &mut b.icons, &b.th);
            }
            cv.pop_clip();
        }
        check(&mut b, &v, &format!("tete {k}"));
    }
    // Survoler un point (le dessin change), le tirer : la repeinture en
    // parties egale l'image entiere.
    let (x, y) = at(&v, 0.4, 0.6);
    v.event(&mv(x, y, none()));
    let d = data(&w, &p);
    paint_frame(&mut b, &mut v, &d);
    check(&mut b, &v, "survol");
    press(&mut v, x, y, none());
    let (x1, y1) = at(&v, 0.5, 0.8);
    v.event(&mv(x1, y1, none()));
    paint_frame(&mut b, &mut v, &d);
    check(&mut b, &v, "geste");
    release(&mut v, x1, y1);
    paint_frame(&mut b, &mut v, &d);
    check(&mut b, &v, "relache");
}

#[test]
fn the_big_editor_boards() {
    let mut w = world();
    // ENV 1 de la maquette : un ADSR tenu, un peu de hasard.
    {
        let s = w.mods[3].shape.as_mut().unwrap();
        s.random = 0.3;
        s.seed = 27;
    }
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = data(&w, &p);
    for (ww, hh) in [(1440, 880), (1786, 1310)] {
        let mut b = Bench::new(ww, hh);
        b.th = his_theme();
        let (fw, fh) = (ww as f32, hh as f32);
        let mut v = fx_view();
        v.show_panel("mods");
        v.open_big(304);
        v.big.sel = Some(2);
        b.shot(&mut v, &d, &format!("big_{ww}_env"));
        // Un point survole : sa bulle.
        let (x, y) = at(&v, 0.12, 1.0);
        v.event(&mv(x, y, none()));
        b.shot(&mut v, &d, &format!("big_{ww}_env_hover"));
        let mut v = fx_view();
        v.show_panel("mods");
        v.open_big(301);
        b.shot(&mut v, &d, &format!("big_{ww}_lfo"));
        // Une gamme, le pinceau survole.
        let mut v = fx_view();
        v.open_big(303);
        v.big.snap = SNAP_SCALE + 2;
        v.big.tool = Tool::Brush;
        v.layout(&d, &b.th, fw, fh);
        let (x, y) = at(&v, 0.4, 0.62);
        v.event(&mv(x, y, none()));
        b.shot(&mut v, &d, &format!("big_{ww}_brush_minor"));
        // Par-dessus PATCH.
        let mut v = View::new();
        v.set_patch(true);
        v.open_big(302);
        b.shot(&mut v, &d, &format!("big_{ww}_patch"));
    }
    // Une petite fenetre (ancree) : tout tient, rien ne se chevauche.
    let mut b = Bench::new(760, 480);
    b.th = his_theme();
    let mut v = View::new();
    v.open_big(304);
    b.shot(&mut v, &d, "big_760_env");
    let row = |c: &Ctl| rect(&v, c);
    let tools = [
        Ctl::ShapeTool(0),
        Ctl::ShapeTool(1),
        Ctl::ShapeGrid,
        Ctl::ShapeSnap,
        Ctl::ShapeFlip(true),
        Ctl::ShapeFlip(false),
        Ctl::ShapeClear,
        Ctl::ShapeHelp,
    ];
    for w in tools.windows(2) {
        assert!(
            row(&w[0]).right() <= row(&w[1]).x,
            "{:?} / {:?}",
            w[0],
            w[1]
        );
    }
    let head = [
        Ctl::ShapeMode(3),
        Ctl::ShapePreset,
        Ctl::ModGlobal,
        Ctl::ShapeClose,
    ];
    for w in head.windows(2) {
        assert!(
            row(&w[0]).right() <= row(&w[1]).x,
            "{:?} / {:?}",
            w[0],
            w[1]
        );
    }
    assert!(row(&Ctl::ShapeSeed).right() <= v.big.geo.card.right());
}

/// CALEE, RATE PARCOURT LES DIVISIONS (« meme en sync : le bouton change et
/// va de Hz a 1/2, 1/4, 1/4d... ») : le bouton vit (il n'est plus estompe),
/// sa valeur est la division (« 1/4d »), sa position son rang de la plus
/// lente a la plus rapide ; un geste vers le haut va vers les plus rapides,
/// Shift plus finement ; le double-clic rend le defaut ; aucun curseur mene
/// derriere lui ; l'editeur compact et le noeud de PATCH disent la meme
/// division. Libre, il redevient la vitesse en Hz.
#[test]
fn the_synced_rate_knob_steps_through_the_divisions() {
    use cp_shape::{Div, rate};
    let mut w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let mut s = the_shape(&w, 301);
    let div = Div::from_name("1/4 D").unwrap();
    s.sync = Some(div);
    put_shape(&mut w, 301, s.clone());
    let d = data(&w, &p);
    let knob = |v: &View| {
        v.items()
            .iter()
            .rev()
            .find_map(|i| match (&i.ctl, &i.look) {
                (Ctl::ShapeKnob(0), Look::Knob { v, enabled, .. }) => {
                    Some((*v, *enabled, i.tip.clone()))
                }
                _ => None,
            })
            .unwrap()
    };
    let mut v = opened(&d, 301);
    assert_eq!(label_of(&v, &Ctl::ShapeKnob(0)), "RATE|1/4d");
    assert_eq!(label_of(&v, &Ctl::ShapeSync), "1/4d");
    let (kv, en, tip) = knob(&v);
    assert!(en, "le bouton cale vit");
    assert!(tip.starts_with("Synced: turn"), "{tip}");
    assert!((kv - rate::knob_of(div, 4.0)).abs() < 1e-12);
    // Vers le haut : des divisions plus rapides ; Shift : dix fois plus fin.
    let k = rect(&v, &Ctl::ShapeKnob(0));
    assert!(press(&mut v, k.cx(), k.cy(), none()).is_none());
    let up = |a: Option<Act>| match a {
        Some(Act::Value(Ctl::ShapeKnob(0), x)) => x,
        a => panic!("{a:?}"),
    };
    let x1 = up(v.event(&mv(k.cx(), k.cy() - 40.0, none())));
    assert!(x1 > kv);
    let faster = rate::div_at(x1, 4.0);
    assert!(faster.beats(4.0) < div.beats(4.0), "{}", faster.label());
    assert_eq!(
        release(&mut v, k.cx(), k.cy() - 40.0),
        Some(Act::End(Ctl::ShapeKnob(0)))
    );
    let mut v = opened(&d, 301);
    assert!(press(&mut v, k.cx(), k.cy(), shift()).is_none());
    let x2 = up(v.event(&mv(k.cx(), k.cy() - 40.0, shift())));
    assert!(((x2 - kv) * 10.0 - (x1 - kv)).abs() < 1e-6, "{x1} {x2}");
    release(&mut v, k.cx(), k.cy() - 40.0);
    // Le double-clic : le defaut (le module le pose, une mesure).
    let mut v = opened(&d, 301);
    let acts = double_click(&mut v, k.cx(), k.cy(), none());
    assert_eq!(acts[2], Some(Act::Reset(Ctl::ShapeKnob(0))));
    // Aucun curseur mene derriere le bouton cale ; libre, la vitesse.
    let guids = Guids {
        shapes: Some("{H}".into()),
        ..Guids::default()
    };
    use cp_fxc::slots::shapes::{Field, p as sp};
    assert_eq!(
        crate::internal_key(&Ctl::ShapeKnob(0), &guids, 301, crate::First::of(Some(&s))),
        None
    );
    let mut free = s.clone();
    free.sync = None;
    assert_eq!(
        crate::internal_key(
            &Ctl::ShapeKnob(0),
            &guids,
            301,
            crate::First::of(Some(&free))
        ),
        Some(pkey("{H}", sp(1, Field::Rate)))
    );
    assert_eq!(
        crate::internal_key(&Ctl::ShapeKnob(1), &guids, 301, crate::First::of(Some(&s))),
        Some(pkey("{H}", sp(1, Field::Amount)))
    );
    // L'editeur compact et le noeud de PATCH : la meme division.
    let mut c = fx_view();
    c.show_panel("mods");
    c.sel_slot = 301;
    c.layout(&d, &his_theme(), W, H);
    assert_eq!(label_of(&c, &Ctl::ShapeKnob(0)), "RATE|1/4d");
    assert!(knob(&c).1);
    assert_eq!(crate::shapes::rate_text(&s), "1/4d");
    // Libre : RATE en Hz, sa loi logarithmique.
    put_shape(&mut w, 301, free);
    let d = data(&w, &p);
    let v = opened(&d, 301);
    assert_eq!(label_of(&v, &Ctl::ShapeKnob(0)), "RATE|1.00 Hz");
}
