//! Le grand editeur d'une forme hors de REAPER : l'ouvrir, le fermer, chaque
//! geste et ce qu'il ecrit (par `cp_shape::edit`), les aimants, le pinceau,
//! les ecritures retenues d'un geste, la tete qui ne repeint que sa bande, et
//! des planches (`%TEMP%\cp_fxc_big_*.png`) face a la maquette
//! (`ShapeEditor.dc.html`).

use std::time::{Duration, Instant};

use super::*;
use crate::big::{SNAP_SCALE, Tool};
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

/// Un mouvement pendant un geste : rien ne part au mouvement de la souris,
/// l'image suivante ecrit (une fois par image).
fn move_w(v: &mut View, x: f32, y: f32, m: Mods) -> Option<Act> {
    assert_eq!(
        v.event(&mv(x, y, m)),
        None,
        "rien ne part au mouvement de la souris"
    );
    v.shape_flush(Instant::now())
}

/// Un clic qui commence un geste (un point pose, le pinceau) : l'image
/// suivante l'ecrit.
fn press_w(v: &mut View, x: f32, y: f32, m: Mods) -> Option<Act> {
    assert_eq!(press(v, x, y, m), None, "rien ne part au clic");
    v.shape_flush(Instant::now())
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

fn ctrl() -> Mods {
    Mods {
        ctrl: true,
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
    let (s, end) = drawn(&move_w(&mut v, x1, y1, none()));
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
    let (s, _) = drawn(&move_w(&mut v, x1, y1, shift()));
    assert!((s.points()[2].x - 0.53).abs() < 1e-3, "{:?}", s.points()[2]);
    release(&mut v, x1, y1);
    // 2. Un clic dans le vide : add_point (cale), ecrit a l'image, la fin
    //    au relachement.
    let mut v = opened(&d, 304);
    let (x, y) = at(&v, 0.71, 0.33);
    let (s, end) = drawn(&press_w(&mut v, x, y, none()));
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
    let (s, _) = drawn(&move_w(&mut v, hx, hy - 60.0, none()));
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
    // 5. Ctrl + clic sur un losange : toggle_step.
    let mut v = opened(&d, 304);
    let (hx, hy) = hs(&v)[0];
    let (s, end) = drawn(&press(&mut v, hx, hy, ctrl()));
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

/// ALT ENLEVE : un point (un bout reste, et rien ne se tire), une courbure ;
/// tenu, la gomme : un seul pas d'annulation.
#[test]
fn alt_deletes_points_and_bends() {
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = data(&w, &p);
    let base = the_shape(&w, 304);
    let n = base.len();
    // Un point : il part, et c'est tout (il ne suit pas la souris).
    let mut v = opened(&d, 304);
    let (x, y) = at(&v, 0.4, 0.6);
    let mut want = base.clone();
    assert!(want.delete_point(2));
    assert_eq!(drawn(&press_w(&mut v, x, y, alt())), (want.clone(), false));
    assert_eq!(v.big.sel, None);
    let (x1, y1) = at(&v, 0.55, 0.05);
    assert_eq!(move_w(&mut v, x1, y1, alt()), None, "rien d'autre ne bouge");
    assert_eq!(drawn(&release(&mut v, x1, y1)), (want, true));
    // Deux Alt + clic rapides : Windows en fait un double-clic, qui enleve
    // aussi (sur un losange, il ne passe pas a la marche).
    let mut v = opened(&d, 304);
    assert_eq!(dbl_press(&mut v, x, y, alt()), None);
    assert_eq!(drawn(&release(&mut v, x, y)).0.len(), n - 1);
    // Un bout reste : ni ecriture, ni geste.
    for (px, py) in [(0.0, base.points()[0].y), (1.0, base.points()[n - 1].y)] {
        let mut v = opened(&d, 304);
        let (x, y) = at(&v, px, py);
        assert_eq!(press(&mut v, x, y, alt()), None);
        assert!(!v.dragging(), "un bout ne se tire pas non plus");
        assert_eq!(move_w(&mut v, x, y - 80.0, alt()), None);
        assert_eq!(release(&mut v, x, y - 80.0), None);
        assert_eq!(v.big.shown(), Some(&base));
    }
    // Un losange : la courbure part, d'un coup ; droit, plus rien.
    let mut v = opened(&d, 304);
    let h = v.big.look.clone().unwrap().handles[1];
    let (s, end) = drawn(&press(&mut v, h.0, h.1, alt()));
    assert_eq!((s.points()[1].seg, end), (Seg::LINE, true));
    assert_eq!((s.len(), v.dragging()), (n, false));
    release(&mut v, h.0, h.1);
    v.big.shape = Some(s.clone());
    v.big.draft = None;
    let (hx, hy) = at(&v, 0.26, s.value_at(0.26));
    assert_eq!(v.big_hit(&s, hx, hy), Some(crate::big::Hit::Crv(1)));
    assert_eq!(press(&mut v, hx, hy, alt()), None);
    // La gomme : pressee dans le vide, elle enleve tout ce qu'elle passe,
    // meme d'un seul grand mouvement ; un pas d'annulation.
    let mut v = opened(&d, 304);
    let (x0, y0) = at(&v, 0.01, 0.6);
    assert_eq!(press(&mut v, x0, y0, alt()), None, "aucun point pose");
    let top = base.points()[1];
    let (x1, y1) = at(&v, top.x, top.y);
    let (s, end) = drawn(&move_w(&mut v, x1, y1, alt()));
    assert_eq!((s.len(), end), (n - 1, false));
    let (x2, y2) = at(&v, 0.4, 0.6);
    let (s, _) = drawn(&move_w(&mut v, x2, y2, alt()));
    assert_eq!(s.len(), n - 2);
    assert_eq!(drawn(&release(&mut v, x2, y2)), (s, true));
    // Le pinceau aussi : Alt enleve au lieu de peindre.
    let mut v = opened(&d, 304);
    v.big.tool = Tool::Brush;
    v.layout(&d, &his_theme(), W, H);
    let (s, _) = drawn(&press_w(&mut v, x2, y2, alt()));
    assert_eq!(s.len(), n - 1);
    release(&mut v, x2, y2);
    // La souris le dit.
    let mut v = opened(&d, 304);
    v.event(&mv(x2, y2, alt()));
    assert_eq!(v.big_pointer(alt()), cp_ui::Pointer::NoteErase);
    assert_eq!(v.big_pointer(ctrl()), cp_ui::Pointer::NoteCopy);
    assert_eq!(v.big_pointer(none()), cp_ui::Pointer::HandScroll);
}

/// Ctrl + tirer un point : sa copie suit la souris (par-dessus les autres
/// points aussi), le point pris ne bouge pas.
#[test]
fn ctrl_drag_copies_a_point() {
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = data(&w, &p);
    let base = the_shape(&w, 304);
    let mut v = opened(&d, 304);
    let (x, y) = at(&v, 0.4, 0.6);
    assert_eq!(press(&mut v, x, y, ctrl()), None);
    // Un clic qui tremble : rien.
    assert_eq!(move_w(&mut v, x + 3.0, y, ctrl()), None);
    let (x1, y1) = at(&v, 0.625, 0.8);
    let (s, end) = drawn(&move_w(&mut v, x1, y1, ctrl()));
    let mut want = base.clone();
    let i = want.add_point(0.625, 0.8).unwrap();
    assert!((s.points()[i].y - 0.8).abs() < 1e-3 && !end);
    let (q, q0) = (s.points()[2], base.points()[2]);
    assert_eq!((s.len(), q.x, q.y), (base.len() + 1, q0.x, q0.y));
    assert_eq!(v.big.sel, Some(i));
    // De l'autre cote : une seule copie, toujours.
    let (x2, y2) = at(&v, 0.25, 0.3);
    let (s, _) = drawn(&move_w(&mut v, x2, y2, ctrl()));
    assert_eq!(s.len(), base.len() + 1);
    assert_eq!(s.points()[2].x, 0.25);
    assert_eq!(s.points()[3].x, base.points()[2].x);
    assert_eq!(drawn(&release(&mut v, x2, y2)), (s, true));
    // Un Ctrl + clic sans geste : rien.
    let mut v = opened(&d, 304);
    press(&mut v, x, y, ctrl());
    assert_eq!(release(&mut v, x, y), None);
}

/// Maj sur une courbure : dix fois plus fin, sans saut quand on l'appuie ou
/// la relache en plein geste.
#[test]
fn shift_bends_finely_without_a_jump() {
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = data(&w, &p);
    let base = the_shape(&w, 304);
    let mut v = opened(&d, 304);
    let h = v.big.look.clone().unwrap().handles[1];
    let mid = |s: &Shape| {
        let (a, b) = (s.points()[1], s.points()[2]);
        a.y + (b.y - a.y) * a.seg.f(0.5)
    };
    let m0 = mid(&base);
    let per = 1.0 / v.big.geo.plot.h as f64;
    press(&mut v, h.0, h.1, shift());
    let (s, _) = drawn(&move_w(&mut v, h.0, h.1 - 40.0, shift()));
    assert!((mid(&s) - (m0 + 4.0 * per)).abs() < 1e-3, "{}", mid(&s));
    // Maj relachee ici : la valeur ne saute pas, puis suit la souris.
    let fine = mid(&s);
    v.event(&mv(h.0, h.1 - 40.0, none()));
    assert!((mid(v.big.shown().unwrap()) - fine).abs() < 1e-3);
    let (s, _) = drawn(&move_w(&mut v, h.0, h.1 - 50.0, none()));
    assert!((mid(&s) - (fine + 10.0 * per)).abs() < 1e-3);
    assert!(drawn(&release(&mut v, h.0, h.1 - 50.0)).1);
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
    let (s, _) = drawn(&move_w(&mut v, x1, y, none()));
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
    let (s, _) = drawn(&press_w(&mut v, x, y, none()));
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
    let (s, _) = drawn(&press_w(&mut v, x, y, none()));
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
    let (s, _) = drawn(&press_w(&mut v, x, y, shift()));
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
    let (s, _) = drawn(&press_w(&mut v, x, y, none()));
    let mut want = base.clone();
    want.brush(1.0 / 6.0, 2.0 / 6.0, 0.75);
    assert_eq!(s, want);
    // La case 4 d'un coup, a 0,3 -> 0,25 : les cases 2 et 3 prennent la
    // droite qui relie les deux (calee).
    let (x2, y2) = at(&v, 0.75, 0.3);
    let (s, _) = drawn(&move_w(&mut v, x2, y2, none()));
    let lerp = |t: f64| snap_y(0.75 + (0.25 - 0.75) * t, &SnapY::Steps(4));
    want.brush(2.0 / 6.0, 3.0 / 6.0, lerp(1.0 / 3.0));
    want.brush(3.0 / 6.0, 4.0 / 6.0, lerp(2.0 / 3.0));
    want.brush(4.0 / 6.0, 5.0 / 6.0, 0.25);
    assert_eq!(s, want);
    for (c, y) in [(1, 0.75), (2, 0.5), (3, 0.5), (4, 0.25)] {
        assert_eq!(s.value_at((c as f64 + 0.5) / 6.0), y, "case {c}");
    }
    // La meme case, la meme hauteur : rien de plus.
    assert_eq!(move_w(&mut v, x2 + 2.0, y2, none()), None);
    assert_eq!(drawn(&release(&mut v, x2, y2)), (want, true));
    // GRID X libre : seize colonnes ; Maj : la hauteur libre.
    let mut v = opened(&d, 301);
    v.big.tool = Tool::Brush;
    v.big.grid = 0;
    v.big.snap = 1;
    let (x, y) = at(&v, 0.53, 0.43);
    let (s, _) = drawn(&press_w(&mut v, x, y, shift()));
    let mut want = base.clone();
    let fy = ((v.big.geo.plot.bottom() - y) / v.big.geo.plot.h) as f64;
    want.brush(0.5, 0.5625, fy);
    assert_eq!(s, want);
}

#[test]
fn a_drag_writes_once_per_frame_and_always_on_release() {
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = data(&w, &p);
    let mut v = opened(&d, 304);
    let (x, y) = at(&v, 0.4, 0.6);
    press(&mut v, x, y, none());
    // Un mouvement : rien ne part, le brouillon le tient, l'image l'ecrit.
    let (x1, y1) = at(&v, 0.45, 0.7);
    assert_eq!(v.event(&mv(x1, y1, none())), None);
    assert!(v.big.unsent);
    // Trois mouvements dans la meme image : une seule ecriture, la
    // derniere.
    let (x2, y2) = at(&v, 0.5, 0.8);
    assert_eq!(v.event(&mv(x1 + 3.0, y1, none())), None);
    assert_eq!(v.event(&mv(x2, y2, none())), None);
    let near = |a: f64, b: f64| (a - b).abs() < 1e-4;
    assert!(near(v.big.shown().unwrap().points()[2].y, 0.8));
    let (s, end) = drawn(&v.shape_flush(Instant::now()));
    assert!(near(s.points()[2].y, 0.8) && !end);
    assert!(!v.big.unsent);
    assert_eq!(v.shape_flush(Instant::now()), None, "rien a rattraper");
    // Un mouvement pas encore ecrit puis le relachement : la fin porte le
    // dernier dessin.
    let (x3, y3) = at(&v, 0.5, 0.9);
    assert_eq!(v.event(&mv(x3, y3, none())), None);
    let (s, end) = drawn(&release(&mut v, x3, y3));
    assert!(near(s.points()[2].y, 0.9) && end);
    assert_eq!(v.big.draft, None);
    // Le dessin montre la forme ecrite (pas celle d'avant) jusqu'a ce que le
    // module la rende.
    assert!(near(v.big.shown().unwrap().points()[2].y, 0.9));
    // Un aller-retour : rien a annuler, mais ce qui est parti se defait
    // (la forme d'avant, sans pas d'annulation).
    // (Le point du milieu du sinus, cale sur la grille et sur 4 marches :
    // il retombe exactement a sa place.)
    let mut v = opened(&d, 301);
    v.big.snap = 1;
    let base = v.big.shape.clone().unwrap();
    let (cx, cy) = at(&v, 0.5, 0.5);
    press(&mut v, cx, cy, none());
    let (ax, ay) = at(&v, 0.5625, 0.75);
    let (s, _) = drawn(&move_w(&mut v, ax, ay, none()));
    assert_ne!(s, base);
    assert_eq!(v.event(&mv(cx, cy, none())), None);
    assert_eq!(drawn(&release(&mut v, cx, cy)), (base, false));
    // Un clic sans geste : rien.
    let mut v = opened(&d, 304);
    press(&mut v, x, y, none());
    assert_eq!(release(&mut v, x, y), None);
    // Une souris perdue en plein geste : la fin s'ecrit quand meme.
    let mut v = opened(&d, 304);
    press(&mut v, x, y, none());
    drawn(&move_w(&mut v, x1, y1, none()));
    v.cancel();
    let pend = v.take_pending();
    assert_eq!(pend.len(), 1);
    assert!(matches!(&pend[0], Act::ShapeDraw(304, _, true)));
    // Echap en plein geste : il se ferme, la fin s'ecrit.
    let mut v = opened(&d, 304);
    press(&mut v, x, y, none());
    drawn(&move_w(&mut v, x1, y1, none()));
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

/// Une forme dense comme Cedric en dessine : `n` points, des courbes, des
/// arcs et des marches (la pire charge du dessin).
fn dense_shape(n: usize) -> Shape {
    use cp_shape::Point;
    let pts: Vec<Point> = (0..n)
        .map(|i| {
            let x = i as f64 / (n - 1) as f64;
            let y = 0.5 + 0.4 * (x * 9.0).sin();
            match i % 3 {
                0 => Point::curve(x, y, 2.5),
                1 => Point::sine(x, y, 0.4),
                _ => Point::step(x, y),
            }
        })
        .collect();
    let mut s = Shape::from_points(&pts);
    s.mode = Mode::Loop;
    s
}

/// Un compte de temps : la moyenne et le pire.
#[derive(Default)]
struct Took {
    n: u32,
    sum: f64,
    max: f64,
}

impl Took {
    fn add(&mut self, d: Duration) {
        let ms = d.as_secs_f64() * 1000.0;
        self.n += 1;
        self.sum += ms;
        self.max = self.max.max(ms);
    }
    fn say(&self, what: &str) -> String {
        format!(
            "{what} : {} fois, moy {:.3} ms, pire {:.3} ms",
            self.n,
            self.sum / self.n.max(1) as f64,
            self.max
        )
    }
}

/// LE BANC D'UN GESTE A 120 HZ (« les points trainent quand je les bouge ») :
/// la souris bouge toutes les 8,3 ms pendant deux secondes, les images
/// tournent a 60 Hz ; chaque ecriture rendue va au « module » (la forme du
/// monde, que l'image suivante relit). Il mesure ce que la vue coute par
/// mouvement et par image (construction, repeinture et sa surface) et
/// compte les ecritures (`cargo test -p cp_fxcview drag_at_120 --
/// --nocapture`). Mesure du 2026-12-21 (1440 x 880, forme de 24 points) :
/// avant, chaque image repeignait TOUTE la fenetre (le dessin passait le
/// seuil de 45 %) : 10,1 ms en moyenne, 25,6 au pire, et 42 ecritures en
/// deux secondes ; apres, 8 % de la fenetre, 0,6 ms, une ecriture par image.
#[test]
fn a_drag_at_120_hz_keeps_the_frame_rate() {
    let mut w = world();
    put_shape(&mut w, 304, dense_shape(24));
    let p = plan(&w.t, &chain(), &Ctx::default());
    let mut b = Bench::new(W as i32, H as i32);
    b.th = his_theme();
    let d = data(&w, &p);
    let mut v = fx_view();
    v.show_panel("mods");
    v.sel_slot = 304;
    v.open_big(304);
    paint_frame(&mut b, &mut v, &d);
    paint_frame(&mut b, &mut v, &d);
    let s0 = the_shape(&w, 304);
    let i = 7;
    let q = s0.points()[i];
    let (x0, y0) = at(&v, q.x, q.y);
    let mut writes = 0u32;
    let mut apply = |w: &mut World, a: Option<Act>| {
        if let Some(Act::ShapeDraw(304, s, _)) = a {
            put_shape(w, 304, *s);
            writes += 1;
        }
    };
    let a = press(&mut v, x0, y0, none());
    apply(&mut w, a);
    let (mut ev, mut lay, mut paint) = (Took::default(), Took::default(), Took::default());
    let mut share = 0.0f64;
    let mut frames = 0u32;
    let t0 = Instant::now();
    let tick = Duration::from_micros(8333);
    let moves = 240;
    for k in 1..=moves {
        // La souris au rendez-vous de son pas (le temps vrai : les
        // ecritures se cadencent sur l'horloge).
        let due = t0 + tick * k;
        while Instant::now() < due {
            std::hint::spin_loop();
        }
        let a = 0.25 * k as f32 / moves as f32 * std::f32::consts::TAU;
        let (mx, my) = (x0 + 60.0 * a.sin(), y0 - 50.0 * (1.0 - a.cos()));
        let t = Instant::now();
        let act = v.event(&mv(mx, my, none()));
        ev.add(t.elapsed());
        apply(&mut w, act);
        // Une image sur deux mouvements (60 Hz) : l'ecriture retenue, puis
        // la construction et la repeinture de ce qui a change.
        if k % 2 == 0 {
            frames += 1;
            let act = v.shape_flush(Instant::now());
            apply(&mut w, act);
            let d = data(&w, &p);
            let t = Instant::now();
            v.layout(&d, &b.th, W, H);
            lay.add(t.elapsed());
            let rects = v.damage().unwrap_or_else(|| vec![R::new(0.0, 0.0, W, H)]);
            share += rects.iter().map(|r| (r.w * r.h) as f64).sum::<f64>() / (W * H) as f64;
            let t = Instant::now();
            for r in rects {
                let mut cv = Canvas::new(&mut b.s, &mut b.k);
                if cv.push_clip(r.x, r.y, r.w, r.h) {
                    v.draw(&mut cv, &mut b.t, &mut b.icons, &b.th);
                }
                cv.pop_clip();
            }
            paint.add(t.elapsed());
        }
    }
    let a = release(&mut v, x0, y0);
    apply(&mut w, a);
    let d = data(&w, &p);
    paint_frame(&mut b, &mut v, &d);
    same_as_full(&mut b, &v, "apres le geste");
    println!("geste de {moves} mouvements a 120 Hz, {frames} images a 60 Hz");
    println!("{}", ev.say("vue, par mouvement"));
    println!("{}", lay.say("construction, par image"));
    println!("{}", paint.say("repeinture, par image"));
    println!(
        "surface repeinte : {:.1} % de la fenetre par image",
        100.0 * share / frames.max(1) as f64
    );
    println!("ecritures vers le module : {writes}");
    // Au plus une ecriture par image (et le relachement).
    assert!(
        writes <= frames + 2,
        "{writes} ecritures pour {frames} images"
    );
    // Chaque image ne repeint que la colonne du point tire (avant : toute
    // la fenetre, le dessin depassait 45 % de sa surface).
    assert!(share / (frames as f64) < 0.2, "{share}");
    // Le geste a bien ecrit la forme tiree.
    assert_ne!(the_shape(&w, 304), s0);
}

/// L'image repeinte en parties egale-t-elle l'image entiere ?
fn same_as_full(b: &mut Bench, v: &View, what: &str) {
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
        let path = std::env::temp_dir().join("cp_fxc_big_gesture_partial.png");
        std::fs::write(&path, png::encode(&b.s)).unwrap();
    }
    assert_eq!(
        bad, 0,
        "{what} : {bad} pixels differents de l'image entiere"
    );
}

/// UN GESTE NE REPEINT QUE CE QU'IL CHANGE : le dessin refait a partir du
/// precedent ne repeint que sa colonne changee (le point tire, ses
/// segments, sa bulle) ; chaque image ainsi repeinte egale l'image entiere,
/// sur une forme dense, au hasard (ses tirets courent jusqu'au bout), en
/// SUSTAIN (le repere tire), au pinceau, et au survol.
#[test]
fn a_gesture_repaints_only_what_it_changes() {
    let mut rnd = dense_shape(16);
    rnd.random = 0.4;
    rnd.seed = 9;
    let env = the_shape(&world(), 304);
    let cases: [(&str, Shape, Tool); 4] = [
        ("dense", dense_shape(24), Tool::Point),
        ("hasard", rnd, Tool::Point),
        ("sustain", env, Tool::Point),
        ("pinceau", dense_shape(24), Tool::Brush),
    ];
    for (name, shape, tool) in cases {
        let mut w = world();
        put_shape(&mut w, 304, shape.clone());
        let p = plan(&w.t, &chain(), &Ctx::default());
        let mut b = Bench::new(W as i32, H as i32);
        b.th = his_theme();
        let d = data(&w, &p);
        let mut v = fx_view();
        v.show_panel("mods");
        v.sel_slot = 304;
        v.open_big(304);
        v.big.tool = tool;
        paint_frame(&mut b, &mut v, &d);
        paint_frame(&mut b, &mut v, &d);
        let q = shape.points()[2];
        let (x0, y0) = at(&v, q.x, q.y);
        // Le survol d'abord (le point s'allume, sa bulle).
        v.event(&mv(x0, y0, none()));
        let d = data(&w, &p);
        paint_frame(&mut b, &mut v, &d);
        same_as_full(&mut b, &v, &format!("{name} : survol"));
        let a = press_w(&mut v, x0, y0, none());
        if let Some(Act::ShapeDraw(_, s, _)) = a {
            put_shape(&mut w, 304, *s);
        }
        let mut worst = 0.0f32;
        for k in 1..=10 {
            let (mx, my) = (x0 + 9.0 * k as f32, y0 - 7.0 * k as f32);
            if let Some(Act::ShapeDraw(_, s, _)) = move_w(&mut v, mx, my, none()) {
                put_shape(&mut w, 304, *s);
            }
            let d = data(&w, &p);
            v.layout(&d, &b.th, W, H);
            let rects = v.damage().expect("une partie seulement");
            let share: f32 = rects.iter().map(|r| r.w * r.h).sum::<f32>() / (W * H);
            worst = worst.max(share);
            for r in rects {
                let mut cv = Canvas::new(&mut b.s, &mut b.k);
                if cv.push_clip(r.x, r.y, r.w, r.h) {
                    v.draw(&mut cv, &mut b.t, &mut b.icons, &b.th);
                }
                cv.pop_clip();
            }
            same_as_full(&mut b, &v, &format!("{name} : image {k}"));
        }
        // Une forme dense ne repeint qu'une colonne etroite (les voisins du
        // point sont proches) ; jamais toute la fenetre (la WorkStation
        // dessous, l'ombre de la carte).
        if name == "dense" || name == "pinceau" {
            assert!(worst < 0.25, "{name} : {worst}");
        }
        let a = v.big.geo.area;
        assert!(worst <= a.w * a.h / (W * H) + 1e-3, "{name} : {worst}");
        if let Some(Act::ShapeDraw(_, s, _)) = release(&mut v, x0, y0) {
            put_shape(&mut w, 304, *s);
        }
        let d = data(&w, &p);
        paint_frame(&mut b, &mut v, &d);
        same_as_full(&mut b, &v, &format!("{name} : relache"));
    }
}

/// Le point de sa tete se tire aussi : le grand editeur s'efface (les boutons
/// sont dessous), et ne revient que si rien n'est pose.
#[test]
fn its_dot_drags_onto_the_knobs_behind_it() {
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = data(&w, &p);
    let th = his_theme();
    let mut v = opened(&d, 302);
    let k = Ctl::Knob(pkey("{A}", 1));
    let kr = rect(&v, &k);
    let dot = rect(&v, &Ctl::HeadDot(302));
    assert!(dot.w >= 16.0 && dot.h >= 16.0 && v.big.geo.card.has(dot.x, dot.y));
    assert_eq!(v.hit(dot.x + 1.0, dot.y + 1.0), Ctl::HeadDot(302));
    // Un clic, un double : il reste.
    let a = double_click(&mut v, dot.cx(), dot.cy(), none());
    assert_eq!(a, [None, None, None, None]);
    assert!(v.big_open());
    // Tire et pose sur un bouton (sans meme attendre une image) : il reste
    // ferme, et un geste d'apres ne le rouvre pas.
    press(&mut v, dot.cx(), dot.cy(), none());
    v.event(&mv(kr.cx(), kr.cy(), none()));
    assert!(v.carrying() && !v.big_open());
    assert_eq!(v.hover, k);
    assert_eq!(
        release(&mut v, kr.cx(), kr.cy()),
        Some(Act::Drop(302, k.clone()))
    );
    v.layout(&d, &th, W, H);
    assert!(!v.big_open());
    let t = rect(&v, &Ctl::TileDot(301));
    press(&mut v, t.cx(), t.cy(), none());
    v.event(&mv(5.0, 5.0, none()));
    v.cancel();
    assert!(!v.big_open());
    // Pose a cote de tout, Echap, la souris perdue : il revient.
    for how in 0..3 {
        v.open_big(302);
        v.layout(&d, &th, W, H);
        press(&mut v, dot.cx(), dot.cy(), none());
        v.event(&mv(kr.cx(), kr.cy(), none()));
        v.layout(&d, &th, W, H);
        assert!(!v.big_open());
        match how {
            0 => {
                let own = rect(&v, &Ctl::ShapeKnob(1));
                v.event(&mv(own.cx(), own.cy(), none()));
                release(&mut v, own.cx(), own.cy());
            }
            1 => {
                v.key(vk::ESCAPE, none());
            }
            _ => v.cancel(),
        }
        assert_eq!((v.big.slot, v.carrying()), (302, false), "{how}");
        v.close_big();
    }
    // L'ampli de CP Source n'est pas une source : son point ne se tire pas.
    let mut v = opened(&d, crate::amp::AMP_SLOT);
    v.layout(&d, &th, W, H);
    assert!(
        !v.items()
            .iter()
            .any(|i| i.ctl == Ctl::HeadDot(crate::amp::AMP_SLOT))
    );
}
