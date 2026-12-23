//! La bande AMP hors de REAPER : le puits montre la forme qui joue (generee
//! ou dessinee), ses points cles tournent leurs boutons, dessiner rend
//! l'ampli dessine (par `cp_shape::edit`, ecrit au plus toutes les 40 ms et
//! au relachement), le retour a l'ADSR, les presets, le grand editeur sur
//! l'ampli ; des planches (`%TEMP%\cp_fxc_amp_*.png`) face a la maquette
//! (`SourceAmpShape.dc.html`).

use std::time::Instant;

use super::*;
use crate::amp::{AMP_SLOT, Hit, Role};
use cp_fxc::srcamp::{self, Knobs, Stage, Tempo};
use cp_shape::{Seg, Shape, amp};
use cp_source::{PARAMS, p};

/// Les reglages de CP Source : ses defauts, l'ampli de l'ADSR de la
/// maquette (Level 0,7, Vel 0,5).
fn src_js() -> Js {
    let mut v: Vec<f64> = PARAMS.iter().map(|(_, v)| *v).collect();
    let pr = srcamp::preset("ADSR").unwrap();
    for s in Stage::ALL {
        v[s.param()] = pr.v[s as usize];
    }
    v[p::LEVEL] = 0.7;
    v[p::VEL_AMP] = 0.5;
    Js {
        raw: v.clone(),
        norm: v,
        enabled: true,
    }
}

/// Le dessin de la maquette (`DRAWN`) : un point de plus dans A, D et R,
/// leurs courbes.
fn mock_drawn(j: &Js) -> Shape {
    let k = Knobs::of(|i| j.n(i));
    let mut e = srcamp::shape(&k, None, Tempo::default());
    // (section, part u, hauteur, courbes des deux morceaux)
    for (q, u, y, ka, kb) in [
        (1usize, 0.4, 0.86, -3.0, 1.2),
        (3, 0.45, 0.42, -3.0, -0.8),
        (4, 0.28, 0.2, -1.5, -3.5),
    ] {
        let sec = amp::sections(&e).all()[q];
        let (a, b) = (e.points()[sec.0].x, e.points()[sec.1].x);
        let i = e.add_point(a + u * (b - a), y).unwrap();
        e.set_seg(i - 1, Seg::Curve(ka));
        e.set_seg(i, Seg::Curve(kb));
    }
    srcamp::normalize(&e)
}

fn guids() -> Guids {
    Guids {
        source: Some("{SRC}".into()),
        ..Guids::default()
    }
}

/// La Source seule (la maquette : une section de 948 x 408), l'ampli ouvert.
fn source_view() -> View {
    let mut v = View::new();
    v.layout_class = 1;
    v.layout = cp_ui::layout::Layout::from_text("tabs(source)").unwrap();
    v.layouts[1] = v.layout.clone();
    v.src_open = 1 << band::AMP;
    v
}

const W: f32 = 962.0;
const H: f32 = 760.0;

fn well(v: &View) -> R {
    rect(v, &Ctl::AmpWell)
}

fn look(v: &View) -> std::sync::Arc<crate::amp::AmpLook> {
    v.amp_look().expect("le puits")
}

/// Le point d'un role a l'ecran.
fn at(v: &View, role: Role) -> (f32, f32) {
    let k = *look(v).point(role).unwrap();
    (k.x, k.y)
}

fn press(v: &mut View, x: f32, y: f32, m: Mods) -> Option<Act> {
    v.event(&down(x, y, Button::Left, m))
}

fn release(v: &mut View, x: f32, y: f32) -> Option<Act> {
    v.event(&up(x, y, Button::Left, none()))
}

fn shift() -> Mods {
    Mods {
        shift: true,
        ..Mods::default()
    }
}

/// La forme qu'une ecriture porte (et si c'est une fin).
fn drawn_of(a: &Option<Act>) -> (Shape, bool) {
    match a {
        Some(Act::ShapeDraw(AMP_SLOT, s, end)) => ((**s).clone(), *end),
        a => panic!("pas une ecriture de l'ampli : {a:?}"),
    }
}

#[test]
fn the_amp_boards() {
    let w = world();
    let p_ = plan(&w.t, &chain(), &Ctx::default());
    let j = src_js();
    let dr = mock_drawn(&j);
    let mut b = Bench::new(W as i32, H as i32);
    b.th = his_theme();
    let mut v = source_view();
    // Generee (l'ADSR), puis dessinee (la maquette).
    let d = Data {
        source: Some(&j),
        guids: guids(),
        ..data(&w, &p_)
    };
    b.shot(&mut v, &d, "amp_adsr");
    check_source_layout(&v, "amp_adsr");
    let d = Data {
        source: Some(&j),
        guids: guids(),
        amp: AmpData {
            drawn: Some(&dr),
            ..AmpData::default()
        },
        ..data(&w, &p_)
    };
    b.shot(&mut v, &d, "amp_drawn");
    check_source_layout(&v, "amp_drawn");
    let wr = well(&v);
    eprintln!("puits {wr:?}");
    // Survols : le bouton A (sa part teintee), le point SUSTAIN (D et S
    // allumes, la bulle), un losange.
    let a = rect(&v, &Ctl::Js(SRC, p::ATTACK));
    v.event(&mv(a.cx(), a.cy(), none()));
    b.shot(&mut v, &d, "amp_hover_a");
    let (sx, sy) = at(&v, Role::Sus);
    v.event(&mv(sx, sy, none()));
    assert_eq!(
        v.amp.hot,
        Some(Hit::Pt(Role::Sus, look(&v).point(Role::Sus).unwrap().i))
    );
    b.shot(&mut v, &d, "amp_hover_sus");
    let dia = look(&v).dias[0];
    v.event(&mv(dia.0, dia.1, none()));
    b.shot(&mut v, &d, "amp_hover_curve");
    // Level, Vel, Click.
    let mut j2 = j.clone();
    j2.norm[p::CLICK] = 0.4;
    j2.norm[p::LEVEL] = 0.5;
    let d2 = Data {
        source: Some(&j2),
        guids: guids(),
        amp: AmpData {
            drawn: Some(&dr),
            ..AmpData::default()
        },
        ..data(&w, &p_)
    };
    let vel = rect(&v, &Ctl::Js(SRC, p::VEL_AMP));
    v.event(&mv(vel.cx(), vel.cy(), none()));
    b.shot(&mut v, &d2, "amp_level_click_vel");
    // Etroite et basse : le puits se fait petit.
    for (ww, hh, name) in [(440, 900, "amp_narrow"), (760, 420, "amp_small")] {
        let mut b = Bench::new(ww, hh);
        b.th = his_theme();
        let mut v = View::new();
        v.layout_class = 0;
        v.layout = cp_ui::layout::Layout::from_text("tabs(source)").unwrap();
        v.layouts[0] = v.layout.clone();
        v.src_open = 1 << band::AMP;
        b.shot(&mut v, &d, name);
        check_source_layout(&v, name);
        eprintln!("{name} : puits {:?}", well(&v));
    }
    // Toutes les bandes ouvertes, en grand.
    let mut b = Bench::new(1440, 900);
    b.th = his_theme();
    let mut v = View::new();
    v.layout(&d, &b.th, 1440.0, 900.0);
    v.show_panel("source");
    b.shot(&mut v, &d, "amp_wide");
    check_source_layout(&v, "amp_wide");
}

/// Le monde du test : les reglages de CP Source et l'ampli dessine, tenus
/// comme le module les tiendrait (chaque `Act` y est joue).
struct Amp {
    j: Js,
    drawn: Option<Shape>,
    preset: &'static str,
}

impl Amp {
    fn new() -> Amp {
        Amp {
            j: src_js(),
            drawn: None,
            preset: "ADSR",
        }
    }

    fn data<'a>(&'a self, w: &'a World, p: &'a cp_fxc::links::Plan) -> Data<'a> {
        Data {
            source: Some(&self.j),
            guids: guids(),
            amp: AmpData {
                drawn: self.drawn.as_ref(),
                preset: self.preset,
                tempo: Tempo::default(),
            },
            ..data(w, p)
        }
    }

    /// Ce que le module ferait de cette action (les reglages, le dessin).
    fn play(&mut self, a: &Act) {
        match a {
            Act::Value(Ctl::Js(SRC, i), v) => self.j.norm[*i] = *v,
            Act::ShapeDraw(AMP_SLOT, s, _) => {
                let s = srcamp::normalize(s);
                let cur = Knobs::of(|i| self.j.n(i));
                let k = srcamp::knobs_of(&s, &cur, Tempo::default());
                for st in Stage::ALL {
                    self.j.norm[st.param()] = k.get(st);
                }
                self.drawn = Some(s);
            }
            Act::Click(Ctl::AmpReset, _) => self.drawn = None,
            _ => {}
        }
    }

    fn knobs(&self) -> Knobs {
        Knobs::of(|i| self.j.n(i))
    }
}

/// Pose la vue sur ce monde.
fn lay(v: &mut View, a: &Amp, w: &World, p: &cp_fxc::links::Plan) {
    v.layout(&a.data(w, p), &his_theme(), W, H);
}

/// LE PUITS MONTRE LA FORME QUI JOUE : generee (ses points cles, sans
/// retard ni point de depart), dessinee (ses reglages en raccourcis), avec un
/// retard (le point de depart, fixe).
#[test]
fn the_well_shows_the_shape_that_plays() {
    let w = world();
    let p_ = plan(&w.t, &chain(), &Ctx::default());
    let mut a = Amp::new();
    let mut v = source_view();
    lay(&mut v, &a, &w, &p_);
    let l = look(&v);
    let t = Tempo::default();
    assert_eq!(l.shape, srcamp::shape(&a.knobs(), None, t));
    let roles: Vec<Role> = l.pts.iter().map(|k| k.role).collect();
    assert_eq!(
        roles,
        [
            Role::Dly,
            Role::Peak,
            Role::Hold,
            Role::Sus,
            Role::Off,
            Role::End
        ]
    );
    // La tenue : une largeur fixe de la vue entre SUSTAIN et OFF.
    let (s, o) = (l.point(Role::Sus).unwrap(), l.point(Role::Off).unwrap());
    assert!((o.t - s.t - 0.16 * l.geo.v).abs() < 1e-9);
    assert_eq!(s.y, o.y);
    // Le bas de la forme a 0, Level (0,7) donne la hauteur du sommet.
    let pk = l.point(Role::Peak).unwrap();
    let pr = l.geo.plot;
    assert!(
        (pk.y - (pr.bottom() - 0.7 * pr.h)).abs() < 0.5,
        "{pk:?} {pr:?}"
    );
    // Dessinee : la forme qui joue est le dessin, ses boutons en raccourcis.
    a.drawn = Some(mock_drawn(&a.j));
    lay(&mut v, &a, &w, &p_);
    let l = look(&v);
    let times = srcamp::times(&a.knobs(), t);
    assert_eq!(l.shape, amp::apply(a.drawn.as_ref().unwrap(), &times));
    assert_eq!(
        l.pts
            .iter()
            .filter(|k| matches!(k.role, Role::Int(_)))
            .count(),
        3
    );
    assert!(v.items().iter().any(|i| i.ctl == Ctl::AmpReset));
    // Un retard : le point de depart, fixe ; DELAY a la fin du retard.
    a.j.norm[p::AMP_DELAY] = 0.3;
    lay(&mut v, &a, &w, &p_);
    let l = look(&v);
    assert_eq!(l.pts[0].role, Role::Start);
    let d = l.point(Role::Dly).unwrap();
    assert!((d.t - cp_source::dh_s(0.3)).abs() < 1e-9);
    // Le point de depart ne se touche pas.
    assert!(!matches!(
        l.hit(l.pts[0].x, l.pts[0].y, 1.0),
        Some(Hit::Pt(Role::Start, _))
    ));
}

/// LES POINTS CLES SONT DES BOUTONS : le sommet tourne A, le point SUSTAIN
/// tourne D (sa place) et S (sa hauteur), OFF tourne S, la fin R, DELAY et
/// HOLD les leurs ; le relachement rend la fin de chaque geste ; la vue ne
/// se recadre pas pendant le geste ; Maj libre, sinon cale sur la grille.
#[test]
fn key_points_turn_their_knobs() {
    let w = world();
    let p_ = plan(&w.t, &chain(), &Ctx::default());
    let mut a = Amp::new();
    let mut v = source_view();
    lay(&mut v, &a, &w, &p_);
    let t = Tempo::default();
    let kk = amp::k() / 4.0;
    let run = |v: &mut View, a: &mut Amp, role: Role, dx: f64, dy: f32, m: Mods| {
        let l = look(v);
        let k = *l.point(role).unwrap();
        assert_eq!(press(v, k.x, k.y, none()), None);
        let x = l.geo.x(k.t + dx);
        let got = v.event(&mv(x, k.y + dy, m));
        let mut acts: Vec<Act> = got.into_iter().collect();
        acts.extend(v.take_pending());
        for x in &acts {
            a.play(x);
        }
        let mut ends: Vec<Act> = release(v, x, k.y + dy).into_iter().collect();
        ends.extend(v.take_pending());
        (acts, ends, l.geo, k)
    };
    // Le sommet, 0,4 s plus loin (Maj : libre).
    let (acts, ends, g, k) = run(&mut v, &mut a, Role::Peak, 0.4, 0.0, shift());
    let dly = look(&v).point(Role::Dly).unwrap().t;
    let want = srcamp::knob(Stage::Atk, g.t_at(g.x(k.t + 0.4)) - dly, 0, t);
    assert_eq!(acts, [Act::Value(Ctl::Js(SRC, p::ATTACK), want)]);
    assert_eq!(ends, [Act::End(Ctl::Js(SRC, p::ATTACK))]);
    // La vue a tenu sa largeur pendant le geste, et la relache.
    assert!(v.amp.hold_v.is_none());
    lay(&mut v, &a, &w, &p_);
    let l = look(&v);
    let pk = l.point(Role::Peak).unwrap();
    assert!((pk.t - (k.t + 0.4)).abs() < 2e-3, "{} {}", pk.t, k.t + 0.4);
    // Sans Maj : cale sur la grille (un dixieme de son pas : des temps
    // ronds).
    let (acts, _, g, k) = run(&mut v, &mut a, Role::Peak, 0.13, 0.0, none());
    let q = look(&v).tick / crate::amp::SNAP_DIV;
    let snapped = ((g.t_at(g.x(k.t + 0.13))) / q).round() * q;
    assert!((snapped / q - (snapped / q).round()).abs() < 1e-9);
    assert_eq!(
        acts,
        [Act::Value(
            Ctl::Js(SRC, p::ATTACK),
            srcamp::knob(Stage::Atk, snapped - dly, 0, t)
        )]
    );
    // Le point SUSTAIN : D et S d'un geste ; la fin rend les deux fins.
    lay(&mut v, &a, &w, &p_);
    let hold_end = {
        let l = look(&v);
        l.point(Role::Hold).unwrap().t
    };
    let (acts, ends, g, k) = run(&mut v, &mut a, Role::Sus, -0.2, -30.0, shift());
    let t_new = g.t_at(g.x(k.t - 0.2));
    let s_new = g.y_at(k.y - 30.0);
    assert_eq!(
        acts,
        [
            Act::Value(
                Ctl::Js(SRC, p::DECAY),
                srcamp::knob(Stage::Dec, (t_new - hold_end) / kk, 0, t)
            ),
            Act::Value(Ctl::Js(SRC, p::SUSTAIN), s_new.clamp(0.0, 1.0)),
        ]
    );
    assert_eq!(
        ends,
        [
            Act::End(Ctl::Js(SRC, p::DECAY)),
            Act::End(Ctl::Js(SRC, p::SUSTAIN))
        ]
    );
    // OFF : S seul (sa place ne change rien).
    lay(&mut v, &a, &w, &p_);
    let (acts, _, _, _) = run(&mut v, &mut a, Role::Off, 0.3, 20.0, shift());
    assert_eq!(acts.len(), 1);
    assert!(matches!(acts[0], Act::Value(Ctl::Js(SRC, p::SUSTAIN), _)));
    // La fin : R (depuis la fin de la note).
    lay(&mut v, &a, &w, &p_);
    let off = look(&v).point(Role::Off).unwrap().t;
    let (acts, _, g, k) = run(&mut v, &mut a, Role::End, -0.3, 0.0, shift());
    let te = g.t_at(g.x(k.t - 0.3));
    assert_eq!(
        acts,
        [Act::Value(
            Ctl::Js(SRC, p::RELEASE),
            srcamp::knob(Stage::Rel, (te - off) / kk, 0, t)
        )]
    );
    // DELAY et HOLD : les leurs.
    lay(&mut v, &a, &w, &p_);
    let (acts, _, _, _) = run(&mut v, &mut a, Role::Dly, 0.1, 0.0, shift());
    assert!(matches!(acts[..], [Act::Value(Ctl::Js(SRC, p::AMP_DELAY), v)] if v > 0.0));
    lay(&mut v, &a, &w, &p_);
    let (acts, _, _, _) = run(&mut v, &mut a, Role::Hold, 0.1, 0.0, shift());
    assert!(matches!(
        acts[..],
        [Act::Value(Ctl::Js(SRC, p::AMP_HOLD), _)]
    ));
    // Un point cle pris sans bouger : rien.
    lay(&mut v, &a, &w, &p_);
    let k = *look(&v).point(Role::Peak).unwrap();
    press(&mut v, k.x, k.y, none());
    assert_eq!(release(&mut v, k.x, k.y), None);
    assert!(v.take_pending().is_empty());
    // Survole, le point SUSTAIN allume D et S (la maquette : `litK`).
    lay(&mut v, &a, &w, &p_);
    let k = *look(&v).point(Role::Sus).unwrap();
    v.event(&mv(k.x, k.y, none()));
    lay(&mut v, &a, &w, &p_);
    let lit = |v: &View, i: usize| {
        v.items().iter().any(|it| {
            it.ctl == Ctl::Js(SRC, i) && matches!(it.look, Look::Knob { hl: Some(_), .. })
        })
    };
    assert!(lit(&v, p::DECAY) && lit(&v, p::SUSTAIN));
    assert!(!lit(&v, p::ATTACK) && !lit(&v, p::RELEASE));
}

/// DESSINER REND L'AMPLI DESSINE : un clic dans la chute pose un point et
/// le tire (ecrit tout de suite, puis au plus toutes les 40 ms, et au
/// relachement : le pas d'annulation) ; un losange courbe son segment ; un
/// double-clic enleve un point, redresse une courbe puis rend celle de la
/// loi ; les boutons restent des raccourcis ; revenir a l'ADSR.
#[test]
fn drawing_makes_the_amp_drawn_and_the_knobs_stay_shortcuts() {
    let w = world();
    let p_ = plan(&w.t, &chain(), &Ctx::default());
    let mut a = Amp::new();
    let mut v = source_view();
    lay(&mut v, &a, &w, &p_);
    assert!(!v.items().iter().any(|i| i.ctl == Ctl::AmpReset));
    let l = look(&v);
    let g = l.geo;
    let (h, s) = (
        l.point(Role::Hold).unwrap().t,
        l.point(Role::Sus).unwrap().t,
    );
    // Un clic dans la chute, haut : un point de plus (sous le sommet).
    let t_click = h + 0.37 * (s - h);
    let (x, y) = (g.x(t_click), g.plot.y + 0.2 * g.plot.h);
    assert_eq!(press(&mut v, x, y, shift()), None, "rien ne part au clic");
    let first = v.shape_flush(Instant::now());
    let (d1, end) = drawn_of(&first);
    assert!(!end);
    assert_eq!(d1.len(), l.shape.len() + 1);
    let i = d1
        .points()
        .iter()
        .position(|q| (q.x - g.ex(g.t_at(x), false)).abs() < 1e-9)
        .unwrap();
    assert!(d1.points()[i].y < 1.0 && d1.points()[i].y > 0.9);
    a.play(&first.unwrap());
    // Tire : rien ne part aux mouvements, l'image ecrit le dernier (une
    // fois par image).
    lay(&mut v, &a, &w, &p_);
    assert_eq!(v.event(&mv(x + 12.0, y + 40.0, shift())), None);
    assert_eq!(v.event(&mv(x + 14.0, y + 42.0, shift())), None);
    let mid = v.shape_flush(Instant::now());
    let (d2, end) = drawn_of(&mid);
    assert!(!end);
    assert!(d2.points()[i].x > d1.points()[i].x);
    assert_eq!(v.shape_flush(Instant::now()), None, "rien a rattraper");
    v.event(&mv(x + 16.0, y + 44.0, shift()));
    assert!(matches!(
        v.shape_flush(Instant::now()),
        Some(Act::ShapeDraw(AMP_SLOT, _, false))
    ));
    let fin = release(&mut v, x + 16.0, y + 44.0);
    let (d3, end) = drawn_of(&fin);
    assert!(end);
    a.play(&fin.unwrap());
    // Les temps n'ont pas bouge : les boutons non plus.
    assert_eq!(a.knobs(), Amp::new().knobs());
    lay(&mut v, &a, &w, &p_);
    assert_eq!(look(&v).shape, d3);
    // Dessinee : le point d'accent du preset, le retour a l'ADSR.
    assert!(v.items().iter().any(|i| i.ctl == Ctl::AmpReset));
    assert!(v.items().iter().any(|i| matches!(
        &i.look,
        Look::AmpPreset { label, drawn: true } if label == "ADSR"
    )));
    // A tourne : le point ajoute garde sa place dans la chute (le dessin est
    // un raccourci), la chute ne bouge pas de duree.
    a.j.norm[p::ATTACK] = 0.5;
    lay(&mut v, &a, &w, &p_);
    let l = look(&v);
    let times = srcamp::times(&a.knobs(), Tempo::default());
    assert_eq!(l.shape, amp::apply(a.drawn.as_ref().unwrap(), &times));
    let ki = l.pts.iter().find(|k| k.i == i).unwrap();
    assert_eq!(ki.role, Role::Int(crate::amp::Phase::Dec));
    // Un losange tire vers le haut : la courbe de son segment change
    // (`cp_shape::edit::bend`).
    let (dx, dy, si, ..) = *l
        .dias
        .iter()
        .find(|d| d.2 == i)
        .expect("le losange du segment du point ajoute");
    assert_eq!(press(&mut v, dx, dy, none()), None);
    assert_eq!(v.event(&mv(dx, dy - 20.0, none())), None);
    let bent = v.shape_flush(Instant::now());
    let (b1, _) = drawn_of(&bent);
    let mut want = l.shape.clone();
    want.bend(si, l.geo.y_at(dy - 20.0));
    assert_eq!(b1.points()[si].seg, want.points()[si].seg);
    let fin = release(&mut v, dx, dy - 20.0);
    a.play(&fin.unwrap());
    lay(&mut v, &a, &w, &p_);
    // Double-clic sur le losange courbe : droit ; encore : la courbe de la
    // loi a sa part de la chute.
    let l = look(&v);
    let (dx, dy, si, ..) = *l.dias.iter().find(|d| d.2 == i).unwrap();
    let r = double_click(&mut v, dx, dy, none());
    let (s1, end) = drawn_of(&r[2]);
    assert!(end);
    assert_eq!(s1.points()[si].seg, Seg::LINE);
    a.play(r[2].as_ref().unwrap());
    lay(&mut v, &a, &w, &p_);
    let l = look(&v);
    let (dx, dy, ..) = *l.dias.iter().find(|d| d.2 == si).unwrap();
    let r = double_click(&mut v, dx, dy, none());
    let (s2, _) = drawn_of(&r[2]);
    let sec = amp::sections(&s2);
    let share = (s2.points()[si + 1].x - s2.points()[si].x)
        / (s2.points()[sec.decay.1].x - s2.points()[sec.decay.0].x);
    match s2.points()[si].seg {
        Seg::Curve(k) => assert!((k + amp::k() * share).abs() < 1e-9, "{k}"),
        sg => panic!("{sg:?}"),
    }
    a.play(r[2].as_ref().unwrap());
    lay(&mut v, &a, &w, &p_);
    // Double-clic sur le point ajoute : il part ; sur un point cle : rien.
    let k = *look(&v).pts.iter().find(|k| k.i == i).unwrap();
    let r = double_click(&mut v, k.x, k.y, none());
    let (s3, end) = drawn_of(&r[2]);
    assert!(end);
    assert_eq!(s3.len(), look(&v).shape.len() - 1);
    a.play(r[2].as_ref().unwrap());
    lay(&mut v, &a, &w, &p_);
    let k = *look(&v).point(Role::Peak).unwrap();
    assert_eq!(double_click(&mut v, k.x, k.y, none())[2], None);
    // Revenir a l'ADSR : le module efface le dessin, les boutons restent.
    let rr = rect(&v, &Ctl::AmpReset);
    press(&mut v, rr.cx(), rr.cy(), none());
    let got = release(&mut v, rr.cx(), rr.cy());
    assert!(matches!(got, Some(Act::Click(Ctl::AmpReset, _))));
    let knobs = a.knobs();
    a.play(&got.unwrap());
    lay(&mut v, &a, &w, &p_);
    assert_eq!(a.knobs(), knobs);
    assert_eq!(
        look(&v).shape,
        srcamp::shape(&knobs, None, Tempo::default())
    );
    assert!(!v.items().iter().any(|i| i.ctl == Ctl::AmpReset));
}

/// LES MODIFICATEURS dans le puits, comme au grand editeur : Alt enleve un
/// point ajoute (jamais un point cle), une courbure ; tenu, la gomme ; Ctrl
/// copie un point, bascule une courbure ; Maj la regle finement.
#[test]
fn alt_deletes_and_ctrl_copies_in_the_well() {
    let w = world();
    let p_ = plan(&w.t, &chain(), &Ctx::default());
    let (alt, ctrl) = (
        Mods {
            alt: true,
            ..Mods::default()
        },
        Mods {
            ctrl: true,
            ..Mods::default()
        },
    );
    let mut a = Amp::new();
    a.drawn = Some(mock_drawn(&a.j));
    let fresh = |a: &Amp| {
        let mut v = source_view();
        lay(&mut v, a, &w, &p_);
        v
    };
    let ints = |s: &Shape, v: &View| {
        let l = look(v);
        let of = |k: &&crate::amp::KeyPt| matches!(k.role, Role::Int(_));
        assert_eq!(l.shape.len(), s.len());
        l.pts.iter().filter(of).copied().collect::<Vec<_>>()
    };
    let v = fresh(&a);
    let shape = look(&v).shape.clone();
    let ks = ints(&shape, &v);
    assert_eq!(ks.len(), 3, "un point ajoute dans A, D et R");
    // Alt + clic : il part (deux clics rapides font un double-clic : pareil).
    for dbl in [false, true] {
        let mut v = fresh(&a);
        let e = Ev::Down {
            x: ks[1].x,
            y: ks[1].y,
            b: Button::Left,
            dbl,
            mods: alt,
        };
        assert_eq!(v.event(&e), None);
        let (s, end) = drawn_of(&v.shape_flush(Instant::now()));
        let mut want = shape.clone();
        assert!(want.delete_point(ks[1].i));
        assert_eq!((s, end), (want.clone(), false));
        let fin = release(&mut v, ks[1].x, ks[1].y);
        assert_eq!(drawn_of(&fin), (want, true));
    }
    // Un point cle reste, et ne se tire pas.
    let mut v = fresh(&a);
    let (x, y) = at(&v, Role::Peak);
    assert_eq!(press(&mut v, x, y, alt), None);
    assert!(!v.dragging());
    assert_eq!(v.event(&mv(x + 30.0, y, alt)), None);
    assert_eq!(release(&mut v, x + 30.0, y), None);
    // La gomme : d'un trait, du point de A a celui de D, les points cles
    // qu'elle passe restent.
    let mut v = fresh(&a);
    press(&mut v, ks[0].x, ks[0].y, alt);
    v.event(&mv(ks[1].x, ks[1].y, alt));
    let (s, end) = drawn_of(&release(&mut v, ks[1].x, ks[1].y));
    assert_eq!((s.len(), end), (shape.len() - 2, true));
    // Alt sur un losange : droit. Ctrl : droit, puis la courbe de la loi.
    let (dx, dy, si, ..) = look(&fresh(&a)).dias[0];
    assert_ne!(shape.points()[si].seg, Seg::LINE);
    let mut v = fresh(&a);
    let (s, end) = drawn_of(&press(&mut v, dx, dy, alt));
    assert_eq!((s.points()[si].seg, end), (Seg::LINE, true));
    let mut v = fresh(&a);
    let (s, _) = drawn_of(&press(&mut v, dx, dy, ctrl));
    assert_eq!(s.points()[si].seg, Seg::LINE);
    // Ctrl + tirer : la copie suit la souris, le point reste.
    let mut v = fresh(&a);
    let k = ks[2];
    assert_eq!(press(&mut v, k.x, k.y, ctrl), None);
    v.event(&mv(k.x + 40.0, k.y - 10.0, ctrl));
    let (s, end) = drawn_of(&release(&mut v, k.x + 40.0, k.y - 10.0));
    assert_eq!((s.len(), end), (shape.len() + 1, true));
    assert_eq!(s.points()[k.i], {
        let mut q = shape.points()[k.i];
        q.seg = s.points()[k.i].seg;
        q
    });
    // Maj sur une courbure : dix fois plus fin.
    let bent = |m: Mods, dy1: f32| {
        let mut v = fresh(&a);
        press(&mut v, dx, dy, m);
        v.event(&mv(dx, dy + dy1, m));
        drawn_of(&release(&mut v, dx, dy + dy1)).0.points()[si].seg
    };
    let (f, g) = (bent(shift(), 60.0), bent(none(), 6.0));
    match (f, g) {
        (Seg::Curve(f), Seg::Curve(g)) => assert!((f - g).abs() < 0.05, "{f} {g}"),
        q => panic!("{q:?}"),
    }
}

/// LE GRAND EDITEUR SUR L'AMPLI : l'icone l'ouvre sur la forme qui joue
/// (ses neuf boutons en tete, ni mode, ni preset, ni retournement) ; ses
/// gestes ecrivent l'ampli (`AMP_SLOT`) ; le sommet tire plus loin tourne A
/// (le module relit les sections) et la bande le montre.
#[test]
fn the_expand_icon_opens_the_big_editor_on_the_amp() {
    let w = world();
    let p_ = plan(&w.t, &chain(), &Ctx::default());
    let mut a = Amp::new();
    a.drawn = Some(mock_drawn(&a.j));
    let mut v = source_view();
    lay(&mut v, &a, &w, &p_);
    let e = rect(&v, &Ctl::AmpExpand);
    press(&mut v, e.cx(), e.cy(), none());
    assert_eq!(release(&mut v, e.cx(), e.cy()), Some(Act::Changed));
    assert!(v.big_open());
    assert_eq!(v.big.slot, AMP_SLOT);
    // Le choix d'un modulateur ne bouge pas.
    assert_eq!(v.sel_slot, 0);
    lay(&mut v, &a, &w, &p_);
    let played = srcamp::shape(&a.knobs(), a.drawn.as_ref(), Tempo::default());
    assert_eq!(v.big.shown(), Some(&played));
    let has = |v: &View, c: &Ctl| v.items().iter().any(|i| &i.ctl == c);
    for (i, ..) in crate::source::AMP_KNOBS {
        assert!(has(&v, &Ctl::Js(SRC, i)), "{i}");
    }
    assert!(!has(&v, &Ctl::ShapeMode(0)) && !has(&v, &Ctl::ShapePreset));
    assert!(!has(&v, &Ctl::ShapeFlip(true)) && !has(&v, &Ctl::ShapeClear));
    assert!(!has(&v, &Ctl::ModGlobal));
    assert!(has(&v, &Ctl::ShapeArea) && has(&v, &Ctl::ShapeClose));
    let mut b = Bench::new(W as i32, H as i32);
    b.th = his_theme();
    b.shot(&mut v, &a.data(&w, &p_), "amp_big");
    // Le sommet tire plus loin (Maj : libre) : une ecriture de l'ampli ;
    // relache, le pas d'annulation.
    let pl = v.big.geo.plot;
    let sec = amp::sections(&played);
    let pk = played.points()[sec.peak()];
    let (x, y) = (pl.x + pl.w * pk.x as f32, pl.bottom() - pl.h * pk.y as f32);
    press(&mut v, x, y, shift());
    assert_eq!(v.event(&mv(x + 40.0, y, shift())), None);
    let mv1 = v.shape_flush(Instant::now());
    let (s1, end) = drawn_of(&mv1);
    assert!(!end);
    let fin = release(&mut v, x + 40.0, y);
    let (s2, end) = drawn_of(&fin);
    assert!(end && s2.points()[sec.peak()].x > pk.x);
    let _ = s1;
    // Le module : A suit le sommet ; la bande montre la meme forme.
    let a0 = a.knobs().get(Stage::Atk);
    a.play(&fin.unwrap());
    assert!(a.knobs().get(Stage::Atk) > a0);
    v.close_big();
    lay(&mut v, &a, &w, &p_);
    let shown = &look(&v).shape;
    let back = srcamp::shape(&a.knobs(), a.drawn.as_ref(), Tempo::default());
    assert_eq!(shown, &back);
    for (q, r) in shown.points().iter().zip(s2.points()) {
        assert!(
            (q.x - r.x).abs() < 1e-6 && (q.y - r.y).abs() < 1e-9,
            "{q:?} {r:?}"
        );
    }
    // Ferme, rien de l'ampli ne reste ouvert ; Echap aussi le ferme.
    assert!(!v.big_open());
    v.open_big(AMP_SLOT);
    lay(&mut v, &a, &w, &p_);
    v.event(&Ev::Key {
        vk: cp_ui::vk::ESCAPE,
        mods: none(),
        text: None,
    });
    assert!(!v.big_open());
}

/// LE PRESET : la puce porte son nom (dessinee : un point d'accent), un clic
/// demande son menu au module.
#[test]
fn the_preset_chip_names_the_preset_and_opens_its_menu() {
    let w = world();
    let p_ = plan(&w.t, &chain(), &Ctx::default());
    let mut a = Amp::new();
    a.preset = "Pluck";
    let mut v = source_view();
    lay(&mut v, &a, &w, &p_);
    assert!(v.items().iter().any(|i| matches!(
        &i.look,
        Look::AmpPreset { label, drawn: false } if label == "Pluck"
    )));
    let r = rect(&v, &Ctl::AmpPreset);
    press(&mut v, r.cx(), r.cy(), none());
    assert!(matches!(
        release(&mut v, r.cx(), r.cy()),
        Some(Act::Click(Ctl::AmpPreset, _))
    ));
    // Swell : sa forme dessinee, son attaque qui gonfle.
    let sw = srcamp::preset("Swell").unwrap();
    for st in Stage::ALL {
        a.j.norm[st.param()] = sw.v[st as usize];
    }
    a.drawn = sw.shape(0, Tempo::default());
    a.preset = "Swell";
    lay(&mut v, &a, &w, &p_);
    let l = look(&v);
    assert_eq!(l.pts[0].role, Role::Start);
    let sec = amp::sections(&l.shape);
    assert_eq!(l.shape.points()[sec.attack.0].seg, Seg::Curve(3.5));
    let mut b = Bench::new(W as i32, H as i32);
    b.th = his_theme();
    b.shot(&mut v, &a.data(&w, &p_), "amp_swell");
}

/// SANS ALLOCATION PAR IMAGE : rien ne change, le dessin du puits est le
/// meme (`Arc`) ; survoler un point ne repeint que le puits et les boutons
/// qu'il allume.
#[test]
fn the_well_is_cached_and_repaints_only_itself() {
    let w = world();
    let p_ = plan(&w.t, &chain(), &Ctx::default());
    let mut a = Amp::new();
    a.drawn = Some(mock_drawn(&a.j));
    // La WorkStation entiere (le puits n'en est qu'une part).
    let mut v = View::new();
    let th = his_theme();
    let lay = |v: &mut View, a: &Amp| v.layout(&a.data(&w, &p_), &th, 1440.0, 1700.0);
    lay(&mut v, &a);
    v.show_panel("source");
    v.src_open = 1 << band::AMP;
    let mut b = Bench::new(1440, 1700);
    b.th = his_theme();
    b.shot(&mut v, &a.data(&w, &p_), "amp_cache");
    let l1 = look(&v);
    lay(&mut v, &a);
    assert!(std::sync::Arc::ptr_eq(&l1, &look(&v)));
    assert_eq!(v.damage().map(|r| r.len()), Some(0));
    // Un point survole : le puits, D et S allumes.
    let k = *l1.point(Role::Sus).unwrap();
    v.event(&mv(k.x, k.y, none()));
    lay(&mut v, &a);
    assert!(!std::sync::Arc::ptr_eq(&l1, &look(&v)));
    let rs = v.damage().expect("une image partielle");
    let wr = well(&v);
    let d = rect(&v, &Ctl::Js(SRC, p::DECAY));
    let s = rect(&v, &Ctl::Js(SRC, p::SUSTAIN));
    let pad = 10.0;
    let inside = |r: &R, o: R| {
        r.x >= o.x - pad
            && r.y >= o.y - pad
            && r.right() <= o.right() + pad
            && r.bottom() <= o.bottom() + pad
    };
    let u = R::new(
        wr.x,
        wr.y.min(d.y),
        s.right() - wr.x,
        wr.bottom().max(s.bottom()) - wr.y.min(d.y),
    );
    for r in &rs {
        assert!(inside(r, u), "{r:?} hors de {u:?}");
    }
    // Un bouton de l'ampli tourne : la vue ne se resserre pas pendant le
    // geste (la maquette : `holdV`), puis se cale.
    let v0 = look(&v).geo.v;
    let ar = rect(&v, &Ctl::Js(SRC, p::RELEASE));
    press(&mut v, ar.cx(), ar.cy(), none());
    let got = v.event(&mv(ar.cx(), ar.cy() + 150.0, none()));
    match &got {
        Some(Act::Value(c, x)) => {
            assert_eq!(*c, Ctl::Js(SRC, p::RELEASE));
            a.j.norm[p::RELEASE] = *x;
        }
        g => panic!("{g:?}"),
    }
    lay(&mut v, &a);
    assert_eq!(look(&v).geo.v, v0);
    release(&mut v, ar.cx(), ar.cy() + 150.0);
    lay(&mut v, &a);
    assert!(look(&v).geo.v < v0);
}

/// ETROITE, BASSE : le puits se fait petit sans rien perdre de ses gestes ;
/// sous 130 px, ni bande des phases ni marge du bas.
#[test]
fn the_well_shrinks_gracefully() {
    let w = world();
    let p_ = plan(&w.t, &chain(), &Ctx::default());
    let a = Amp::new();
    let th = his_theme();
    for (ww, hh) in [
        (440.0, 900.0),
        (440.0, 520.0),
        (760.0, 380.0),
        (1000.0, 560.0),
    ] {
        let mut v = View::new();
        v.layout = cp_ui::layout::Layout::from_text("tabs(source)").unwrap();
        v.layouts = [0, 1, 2].map(|_| v.layout.clone());
        v.src_open = 1 << band::AMP;
        v.layout(&a.data(&w, &p_), &th, ww, hh);
        assert!(
            v.items().iter().any(|i| i.ctl == Ctl::AmpWell),
            "{ww}x{hh} : pas de puits"
        );
        let wr = well(&v);
        let g = look(&v).geo;
        assert!(wr.w <= ww && wr.h >= 80.0, "{ww}x{hh} : {wr:?}");
        // Jamais plus haut que large (la maquette : 674 x 274).
        assert!(wr.h <= wr.w.max(300.0), "{ww}x{hh} : {wr:?}");
        assert_eq!(g.strip.is_some(), wr.h >= 130.0, "{wr:?}");
        // Les points restent dans le puits.
        for k in &look(&v).pts {
            assert!(wr.has(k.x, k.y) || k.x <= wr.right(), "{k:?} {wr:?}");
        }
        check_source_layout(&v, &format!("amp_{ww}x{hh}"));
    }
}

/// UN BOUTON MENE (une source, le pad) : le puits montre sa base (la valeur lue
/// est modulee), comme le bouton.
#[test]
fn a_modulated_knob_shapes_the_well_by_its_base() {
    use cp_fxc::model::{PState, pkey};
    let mut w = world();
    let mut ps = PState {
        sel: true,
        base: 0.5,
        ..PState::default()
    };
    ps.add_source(301).unwrap();
    w.t.params.insert(pkey("{SRC}", p::ATTACK), ps);
    let p_ = plan(&w.t, &chain(), &Ctx::default());
    let mut a = Amp::new();
    a.j.norm[p::ATTACK] = 0.1;
    let mut v = source_view();
    let mut k = a.knobs();
    k.set(Stage::Atk, 0.5);
    v.layout(&a.data(&w, &p_), &his_theme(), W, H);
    assert_eq!(look(&v).shape, srcamp::shape(&k, None, Tempo::default()));
    // Le pad le mene : pareil.
    let ps = w.t.params.get_mut(&pkey("{SRC}", p::ATTACK)).unwrap();
    ps.srcs.clear();
    assert!(ps.pad_drives());
    let p_ = plan(&w.t, &chain(), &Ctx::default());
    v.layout(&a.data(&w, &p_), &his_theme(), W, H);
    assert_eq!(look(&v).shape, srcamp::shape(&k, None, Tempo::default()));
}
