//! Le panneau d'une ecoute hors de REAPER : une fausse police a chasse fixe,
//! des gestes.

use cp_gfx::text::{Font, Glyph as TGlyph, GlyphSource, Metrics, TextCache};
use cp_gfx::{Canvas, Scratch, Surface};

use super::super::{Kind, Pop};
use super::*;

struct Fixed;

impl GlyphSource for Fixed {
    fn metrics(&mut self, f: Font) -> Metrics {
        let px = f.px as f32;
        Metrics {
            ascent: px * 0.8,
            descent: px * 0.2,
            line: px * 1.2,
        }
    }
    fn glyph(&mut self, f: Font, _ch: char) -> Option<TGlyph> {
        let w = (f.px as i32 / 2).max(1);
        Some(TGlyph {
            w,
            h: 2,
            left: 0,
            top: 2,
            advance: w as f32,
            mask: vec![255; (w * 2) as usize],
        })
    }
}

fn knob(label: &'static str, v: f64, def: f64) -> KeyKnob {
    KeyKnob {
        label,
        v,
        def,
        bip: false,
        flip: label == "Amount",
        text: format!("{v:.2}"),
    }
}

fn data(froms: usize) -> KeyData {
    KeyData {
        from: "Kick".into(),
        color: hex(0xE07060),
        to: "Bass \u{00b7} Compressor".into(),
        listen: Some(false),
        recipes: vec![],
        recipe: None,
        plot: Some(KeyPlot {
            heard: vec![0.0; 64],
            reacts: vec![1.0; 64],
            point: (0.2, 0.5),
            head: None,
            up: false,
        }),
        moves: vec!["Volume".into(), "Mix".into(), "Threshold".into()],
        mv: Some(0),
        knobs: vec![
            knob("Amount", 0.6, 0.5),
            knob("Attack", 0.2, 0.3),
            knob("Release", 0.4, 0.45),
        ],
        hears: Some(0),
        froms: (0..froms)
            .map(|i| (format!("Track {i}"), hex(0x6090E0)))
            .collect(),
        src: Some(1),
        open: None,
    }
}

struct Bench {
    th: Theme,
    text: TextCache,
    icons: IconCache,
    scratch: Scratch,
    surf: Surface,
}

fn bench() -> Bench {
    Bench {
        th: Theme::dark(1.0),
        text: TextCache::new(Box::new(Fixed)),
        icons: IconCache::default(),
        scratch: Scratch::default(),
        surf: Surface::new(900, 700),
    }
}

impl Bench {
    fn lay(&mut self, p: &mut Pop) {
        p.layout(&self.th, &mut self.text, 900.0, 700.0);
        let mut cv = Canvas::new(&mut self.surf, &mut self.scratch);
        p.draw(&mut cv, &self.th, &mut self.text, &mut self.icons);
    }
}

fn pan(p: &Pop) -> &KeyPan {
    match &p.kind {
        Kind::Key(k) => k,
        _ => panic!("un panneau d'ecoute"),
    }
}

fn center(p: &Pop, h: Hit) -> (f32, f32) {
    let r = pan(p)
        .hits
        .iter()
        .find(|(_, x)| *x == h)
        .unwrap_or_else(|| panic!("{h:?} n'est pas la"))
        .0;
    (r.x + r.w * 0.5, r.y + r.h * 0.5)
}

fn down(c: (f32, f32), dbl: bool) -> Ev {
    Ev::Down {
        x: c.0,
        y: c.1,
        b: Button::Left,
        dbl,
        mods: Mods::default(),
    }
}

fn mv(x: f32, y: f32, shift: bool) -> Ev {
    Ev::Move {
        x,
        y,
        mods: Mods {
            shift,
            ..Mods::default()
        },
    }
}

fn up(x: f32, y: f32) -> Ev {
    Ev::Up {
        x,
        y,
        b: Button::Left,
        mods: Mods::default(),
    }
}

/// A droite de la tranche, sinon a sa gauche, jamais dessus.
#[test]
fn beside_the_strip_never_over_it() {
    let mut b = bench();
    let mut p = Pop::key_panel(1, data(4), 300.0, 180.0, 200.0);
    b.lay(&mut p);
    assert_eq!(pan(&p).card.x, 300.0);
    let mut p = Pop::key_panel(1, data(4), 800.0, 690.0, 200.0);
    b.lay(&mut p);
    let c = pan(&p).card;
    assert_eq!(c.right(), 690.0);
    // Il tient en hauteur, meme ouvert tout en bas.
    let mut p = Pop::key_panel(1, data(12), 300.0, 180.0, 690.0);
    b.lay(&mut p);
    let c = pan(&p).card;
    assert!(c.bottom() <= 700.0, "{c:?}");
    // Tout ce qu'on touche est dans la carte, rien ne se recouvre.
    let hs = &pan(&p).hits;
    for (i, (a, ha)) in hs.iter().enumerate() {
        assert!(a.x >= c.x && a.right() <= c.right() + 0.5, "{ha:?} {a:?}");
        assert!(a.y >= c.y && a.bottom() <= c.bottom() + 0.5, "{ha:?} {a:?}");
        for (b, hb) in &hs[i + 1..] {
            let over = a.x < b.right() - 0.5
                && b.x < a.right() - 0.5
                && a.y < b.bottom() - 0.5
                && b.y < a.bottom() - 0.5;
            assert!(!over, "{ha:?} sur {hb:?}");
        }
    }
}

#[test]
fn a_click_is_one_choice() {
    let mut b = bench();
    let mut p = Pop::key_panel(1, data(4), 300.0, 180.0, 100.0);
    b.lay(&mut p);
    for (h, out) in [
        (Hit::Listen, KeyOut::Listen(true)),
        (Hit::Remove, KeyOut::Remove),
        (Hit::Move(2), KeyOut::Move(2)),
        (Hit::Band(1), KeyOut::Band(1)),
        (Hit::From(3), KeyOut::From(3)),
    ] {
        assert_eq!(
            p.event(&down(center(&p, h), false)),
            Some(Out::Key(out)),
            "{h:?}"
        );
    }
    // Ce qui est deja choisi ne refait rien.
    for h in [Hit::Move(0), Hit::Band(0), Hit::From(1)] {
        assert_eq!(p.event(&down(center(&p, h), false)), None, "{h:?}");
    }
    assert_eq!(p.event(&down((20.0, 20.0), false)), Some(Out::Closed));
    let c = center(&p, Hit::Close);
    assert_eq!(p.event(&down(c, false)), Some(Out::Closed));
}

/// Un bouton : relatif, sans saut, fin avec Shift, le defaut au double-clic ;
/// un simple clic n'ecrit rien.
#[test]
fn a_knob_turns_like_everywhere() {
    let mut b = bench();
    let mut p = Pop::key_panel(1, data(4), 300.0, 180.0, 100.0);
    b.lay(&mut p);
    let (x, y) = center(&p, Hit::Knob(0));
    assert_eq!(p.event(&down((x, y), false)), None);
    assert_eq!(p.event(&up(x, y)), None);
    p.event(&down((x, y), false));
    let at = |o: Option<Out>| match o {
        Some(Out::Key(KeyOut::Knob { i: 0, v, done })) => (v, done),
        o => panic!("{o:?}"),
    };
    let (v, done) = at(p.event(&mv(x, y - 14.0, false)));
    assert!((v - 0.7).abs() < 1e-6 && !done, "{v}");
    let (v, _) = at(p.event(&mv(x, y - 28.0, true)));
    assert!((v - 0.71).abs() < 1e-6, "{v}");
    assert!(p.holding());
    let (v, done) = at(p.event(&up(x, y - 28.0)));
    assert!((v - 0.71).abs() < 1e-6 && done, "{v}");
    assert!(!p.holding());
    assert_eq!(at(p.event(&down((x, y), true))), (0.5, true));
}

/// Ctrl+clic sur Amount, ou sur le dessin : l'autre sens, sans rien tirer.
#[test]
fn ctrl_click_goes_the_other_way() {
    let mut b = bench();
    let mut p = Pop::key_panel(1, data(3), 100.0, 90.0, 40.0);
    b.lay(&mut p);
    for (h, out) in [
        (Hit::Knob(0), Some(Out::Key(KeyOut::Flip))),
        (Hit::Plot, Some(Out::Key(KeyOut::Flip))),
        (Hit::Knob(1), None),
    ] {
        let c = center(&p, h);
        let mut e = down(c, false);
        if let Ev::Down { mods, .. } = &mut e {
            mods.ctrl = true;
        }
        assert_eq!(p.event(&e), out, "{h:?}");
        p.event(&up(c.0, c.1));
    }
}

/// Le point du dessin : un creux se tire vers le bas, une montee vers le
/// haut ; de cote, le relachement.
#[test]
fn the_point_pulls_the_way_the_curve_goes() {
    let mut b = bench();
    for up_ in [false, true] {
        let mut d = data(4);
        d.plot.as_mut().unwrap().up = up_;
        let mut p = Pop::key_panel(1, d, 300.0, 180.0, 100.0);
        b.lay(&mut p);
        let (x, y) = center(&p, Hit::Plot);
        p.event(&down((x, y), false));
        let dy = if up_ { -6.0 } else { 6.0 };
        match p.event(&mv(x + 13.0, y + dy, false)) {
            Some(Out::Key(KeyOut::Point {
                amount,
                release,
                done: false,
            })) => {
                assert!((amount - 0.7).abs() < 1e-6, "{amount}");
                assert!((release - 0.5).abs() < 1e-6, "{release}");
            }
            o => panic!("{o:?}"),
        }
    }
}

/// Beaucoup de pistes : trois par rangee, la molette montre les suivantes ;
/// le numero rendu reste le bon.
#[test]
fn many_tracks_scroll() {
    let mut b = bench();
    let mut p = Pop::key_panel(1, data(20), 300.0, 180.0, 100.0);
    b.lay(&mut p);
    let (x, y) = center(&p, Hit::From(0));
    assert!(!pan(&p).hits.iter().any(|(_, h)| *h == Hit::From(12)));
    for _ in 0..9 {
        p.event(&Ev::Wheel {
            x,
            y,
            dx: 0.0,
            dy: -1.0,
            mods: Mods::default(),
        });
        b.lay(&mut p);
    }
    let c = center(&p, Hit::From(19));
    assert_eq!(p.event(&down(c, false)), Some(Out::Key(KeyOut::From(19))));
}

/// Relire les memes donnees ne redessine rien.
#[test]
fn same_data_same_picture() {
    let mut b = bench();
    let mut p = Pop::key_panel(1, data(4), 300.0, 180.0, 100.0);
    b.lay(&mut p);
    let n = p.stamp;
    p.set_key(data(4));
    assert_eq!(p.stamp, n);
    let mut d = data(4);
    d.plot.as_mut().unwrap().head = Some(0.25);
    p.set_key(d);
    assert_ne!(p.stamp, n);
}
