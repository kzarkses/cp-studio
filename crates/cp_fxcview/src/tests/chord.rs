//! La ligne CHORDS (`chordui`) contre sa maquette : ses gestes, ses
//! fenetres, la voie PITCH ; planches `%TEMP%\cp_fxc_chords_*.png`.

use super::*;
use crate::chordui::{C, Open, key_of, prog_of};
use crate::panels::lane_base;
use cp_fxc::chords::{Chord, Follow, Prog, SEV, TRI};
use cp_fxc::seqclip::{Pattern, at};

/// La boucle et la suite de la maquette : la mineur, Am F C G.
fn mock() -> World {
    let mut w = world();
    let r = &mut w.seq.raw;
    (r[3], r[6], r[7], r[8]) = (2.0, 9.0, 2.0, 4.0);
    let trig = [1, 0, 1, 1, 0, 1, 1, 0, 1, 0, 1, 1, 0, 1, 1, 1];
    let pitch = [0, 0, 2, 4, 4, 3, 2, 2, 1, 1, 0, 2, 2, -1, 0, -3];
    for k in 0..16 {
        r[lane_base(0) + k] = f64::from(trig[k]);
        r[lane_base(1) + k] = f64::from(pitch[k]);
        r[lane_base(2) + k] = 0.0;
    }
    for l in 0..9 {
        r[lane_base(l) + 17] = 4.0;
    }
    (r[lane_base(1) + 20], r[lane_base(1) + 21]) = (-7.0, 7.0);
    put(
        &mut w,
        &prog(&[(0, TRI, 16), (5, TRI, 16), (2, TRI, 16), (6, TRI, 16)]),
    );
    w
}

fn prog(l: &[(u8, u8, u8)]) -> Prog {
    Prog {
        on: true,
        follow: Follow::Key,
        list: l.iter().map(|&(d, q, n)| Chord::new(d, q, n)).collect(),
    }
}

/// Ce que le module fait d'une suite.
fn put(w: &mut World, p: &Prog) {
    for (i, x) in p.values().into_iter().enumerate() {
        w.seq.raw[Pattern::param_of(at::CHORDS + i)] = x;
    }
}

struct T {
    w: World,
    v: View,
    b: Bench,
}

impl T {
    fn new(w: World) -> T {
        let mut b = Bench::new(1000, 640);
        b.th = his_theme();
        let mut v = View::new();
        v.show_panel("seq");
        let mut t = T { w, v, b };
        t.shot("strip");
        t.v.toggle_focus(1);
        t.shot("strip");
        t
    }
    fn shot(&mut self, n: &str) {
        let p = plan(&self.w.t, &chain(), &Ctx::default());
        let d = data(&self.w, &p);
        self.b.shot(&mut self.v, &d, &format!("chords_{n}"));
    }
    /// Un evenement ; une suite rendue s'ecrit, l'image suit.
    fn ev(&mut self, e: Ev) -> Option<Act> {
        let a = self.v.event(&e);
        if let Some(Act::Chords(p)) = &a {
            put(&mut self.w, p);
        }
        let p = plan(&self.w.t, &chain(), &Ctx::default());
        let d = data(&self.w, &p);
        self.v
            .layout(&d, &self.b.th, self.b.s.w as f32, self.b.s.h as f32);
        a
    }
    fn at(&self, c: C) -> R {
        rect(&self.v, &Ctl::Chord(c))
    }
    fn press(&mut self, c: C, b: Button, m: Mods) -> Option<Act> {
        let r = self.at(c);
        self.ev(mv(r.cx(), r.cy(), m));
        let a = self.ev(down(r.cx(), r.cy(), b, m));
        let u = self.ev(up(r.cx(), r.cy(), b, m));
        a.filter(|a| *a != Act::Changed).or(u)
    }
    fn click(&mut self, c: C) -> Option<Act> {
        self.press(c, Button::Left, none())
    }
    fn prog(&self) -> Prog {
        prog_of(&self.w.seq)
    }
    /// Les degres de la suite et leurs durees.
    fn list(&self) -> Vec<(u8, u8)> {
        self.prog().list.iter().map(|c| (c.d, c.n)).collect()
    }
}

fn alt() -> Mods {
    Mods {
        alt: true,
        ..none()
    }
}

#[test]
fn a_chord_is_chosen_from_its_menu() {
    let mut t = T::new(mock());
    let key = key_of(&t.w.seq);
    let names: Vec<String> = t.prog().list.iter().map(|c| key.name(c)).collect();
    assert_eq!(names, ["Am", "F", "C", "G"]);
    // Un clic ouvre le menu sous l'accord, un autre le referme.
    t.click(C::Cell(1));
    assert_eq!((t.v.chord.open, t.v.chord.sel), (Some(Open::Pick), 1));
    t.shot("pick");
    let (card, cell) = (t.at(C::Card), t.at(C::Cell(1)));
    assert!(card.y >= cell.bottom() && card.y < cell.bottom() + 8.0);
    assert_eq!(card.x, cell.x);
    // Survoler une case la montre sans rien ecrire.
    let was = t.prog();
    let r = t.at(C::Pick(10));
    assert_eq!(t.ev(mv(r.cx(), r.cy(), none())), None);
    t.shot("hover");
    assert_eq!(t.prog(), was);
    // La prendre l'ecrit, la duree reste, le menu aussi (on en essaie).
    assert!(matches!(t.click(C::Pick(10)), Some(Act::Chords(_))));
    assert_eq!(t.prog().list[1], Chord::new(3, SEV, 16));
    assert_eq!(t.v.chord.open, Some(Open::Pick));
    // Un autre accord : le menu passe a lui.
    t.click(C::Cell(3));
    assert_eq!((t.v.chord.open, t.v.chord.sel), (Some(Open::Pick), 3));
    t.click(C::Cell(3));
    assert_eq!(t.v.chord.open, None);
    // Ailleurs : il se ferme, et l'appui s'arrete la.
    t.click(C::Cell(0));
    let r = rect(&t.v, &Ctl::SeqRollAll);
    t.ev(down(r.cx(), r.cy(), Button::Left, none()));
    assert_eq!(t.ev(up(r.cx(), r.cy(), Button::Left, none())), None);
    assert_eq!(t.v.chord.open, None);
}

#[test]
fn a_chord_is_written_by_hand() {
    let mut t = T::new(mock());
    t.click(C::Cell(2));
    assert_eq!(t.v.key_use(b'F' as u32, none()), KeyUse::NotMine);
    t.click(C::Type);
    assert_eq!(t.v.key_use(b'F' as u32, none()), KeyUse::Text);
    // L'espace reste au transport.
    assert_eq!(t.v.key_use(vk::SPACE, none()), KeyUse::NotMine);
    let enter = |t: &mut T| {
        t.ev(Ev::Key {
            vk: vk::RETURN,
            mods: none(),
            text: None,
        })
    };
    for c in "H".chars() {
        t.ev(Ev::Char(c));
    }
    assert_eq!(enter(&mut t), Some(Act::Changed));
    t.shot("typed_bad");
    t.v.paste("");
    t.ev(Ev::Key {
        vk: vk::BACK,
        mods: none(),
        text: None,
    });
    for c in "f#m7".chars() {
        t.ev(Ev::Char(c));
    }
    t.shot("typed");
    assert!(matches!(enter(&mut t), Some(Act::Chords(_))));
    let key = key_of(&t.w.seq);
    let c = t.prog().list[2];
    assert_eq!((key.name(&c), key.roman(&c)), ("F♯m7".into(), "♯vi".into()));
    // Echap ferme.
    assert_eq!(t.v.key_use(vk::ESCAPE, none()), KeyUse::Eat);
    t.ev(Ev::Key {
        vk: vk::ESCAPE,
        mods: none(),
        text: None,
    });
    assert_eq!(t.v.chord.open, None);
}

#[test]
fn chords_are_moved_copied_removed_and_stretched() {
    let mut t = T::new(mock());
    let drag = |t: &mut T, c: C, to: f32, m: Mods| {
        let r = t.at(c);
        t.ev(down(r.cx(), r.cy(), Button::Left, m));
        t.ev(mv(r.cx() + (to - r.cx()) * 0.5, r.cy(), m));
        t.ev(mv(to, r.cy(), m));
        t.ev(up(to, r.cy(), Button::Left, m));
    };
    // Tirer : a sa place une fois le milieu du voisin franchi.
    let x = t.at(C::Cell(2)).cx();
    drag(&mut t, C::Cell(0), x - 12.0, none());
    assert_eq!(t.list(), [(5, 16), (0, 16), (2, 16), (6, 16)]);
    drag(&mut t, C::Cell(1), x + 12.0, none());
    assert_eq!(t.list(), [(5, 16), (2, 16), (0, 16), (6, 16)]);
    assert_eq!(t.v.chord.open, None, "tirer n'ouvre pas le menu");
    // Ctrl + tirer : une copie.
    let ctrl = Mods {
        ctrl: true,
        ..none()
    };
    let x = t.at(C::Cell(3)).right() - 4.0;
    drag(&mut t, C::Cell(0), x, ctrl);
    assert_eq!(t.list().first(), Some(&(5, 16)));
    assert_eq!(t.list().last(), Some(&(5, 16)));
    assert_eq!(t.list().len(), 5);
    // Alt + clic : il part.
    t.press(C::Cell(4), Button::Left, alt());
    assert_eq!(t.list().len(), 4);
    // Le bord : la duree, au temps ; Maj : au seizieme.
    let w = t.at(C::Cell(0)).w;
    let x = t.at(C::Edge(0)).cx();
    drag(&mut t, C::Edge(0), x - w * 0.55, none());
    assert_eq!(t.list()[0], (5, 8));
    let shift = Mods {
        shift: true,
        ..none()
    };
    let (x, w) = (t.at(C::Edge(0)).cx(), t.at(C::Cell(0)).w);
    drag(&mut t, C::Edge(0), x + w / 8.0, shift);
    assert_eq!(t.list()[0], (5, 9));
    t.shot("odd");
    // Le clic droit : ses verbes.
    t.press(C::Cell(1), Button::Right, none());
    assert_eq!(t.v.chord.open, Some(Open::Verbs));
    t.shot("verbs");
    t.click(C::Verb(1));
    assert_eq!(t.list()[1], (2, 32));
    assert_eq!(t.v.chord.open, None);
    t.press(C::Cell(1), Button::Right, none());
    t.click(C::Verb(0));
    assert_eq!(t.list().len(), 5);
    t.press(C::Cell(2), Button::Right, none());
    t.click(C::Verb(3));
    assert_eq!(t.list().len(), 4);
}

#[test]
fn the_row_adds_follows_and_sleeps() {
    let mut w = mock();
    put(&mut w, &prog(&[]));
    let mut t = T::new(w);
    t.shot("empty");
    // Le premier accord : la tonique, une mesure, son menu ouvert.
    assert!(matches!(t.click(C::Add), Some(Act::Chords(_))));
    assert_eq!(t.list(), [(0, 16)]);
    assert_eq!(t.v.chord.open, Some(Open::Pick));
    t.click(C::Add);
    assert_eq!(t.list(), [(0, 16), (3, 16)]);
    t.v.chord_close();
    for f in [Follow::Tones, Follow::Shift, Follow::Key] {
        t.click(C::Follow(f as u8));
        assert_eq!(t.prog().follow, f);
        t.shot(&format!("follow_{f:?}").to_lowercase());
    }
    // Eteinte, la suite reste.
    t.click(C::On);
    assert!(!t.prog().on && t.list().len() == 2);
    t.shot("off");
    let lane = |t: &T| {
        t.v.items().iter().find_map(|i| match &i.look {
            Look::SeqLane(l) => Some(l.under.is_some()),
            _ => None,
        })
    };
    assert_eq!(lane(&t), Some(false), "rien sous la voie PITCH");
    t.click(C::On);
    assert_eq!(lane(&t), Some(true));
    // Seize au plus.
    let full: Vec<_> = (0..16).map(|i| (i % 7, TRI, 4)).collect();
    put(&mut t.w, &prog(&full));
    t.shot("full");
    t.click(C::Add);
    assert_eq!(t.list().len(), 16);
    // Keys = Arp : la suite attend.
    t.w.seq.raw[10] = 2.0;
    t.shot("arp");
    assert_eq!(lane(&t), Some(false));
}

#[test]
fn harmony_answers_the_loop() {
    let mut t = T::new(mock());
    let mut p = t.prog();
    p.list[1].n = 8;
    put(&mut t.w, &p);
    t.click(C::Harmony);
    assert_eq!(t.v.chord.open, Some(Open::Harmony));
    t.shot("harmony");
    // Une humeur : ses quatre accords, les durees restent.
    assert!(matches!(t.click(C::Mood(1)), Some(Act::Chords(_))));
    assert_eq!(
        t.list().iter().map(|c| c.1).collect::<Vec<_>>(),
        [16, 8, 16, 16]
    );
    t.shot("harmony_jazz");
    assert_eq!(
        t.click(C::OpenHarmony),
        Some(Act::Click(Ctl::Chord(C::OpenHarmony), none()))
    );
    assert_eq!(t.v.chord.open, None);
    // Le de : au module.
    assert_eq!(
        t.click(C::Roll),
        Some(Act::Click(Ctl::Chord(C::Roll), none()))
    );
}

#[test]
fn the_pitch_lane_shows_what_the_chord_makes_of_the_loop() {
    let mut t = T::new(mock());
    t.v.chord.sel = 1;
    let look = |t: &mut T| {
        t.ev(mv(2.0, 2.0, none()));
        t.v.items()
            .iter()
            .find_map(|i| match &i.look {
                Look::SeqLane(l) => Some((**l).clone()),
                _ => None,
            })
            .unwrap()
    };
    let l = look(&mut t);
    let u = l.under.as_ref().unwrap();
    assert_eq!(u.name, "F");
    // Un pas muet ne montre rien ; les autres, deux degres plus bas.
    assert_eq!(u.ys[1], None);
    assert_eq!(l.texts[0], "A4 → F4");
    // La suite joue : l'accord sous la tete.
    t.w.seq.raw[249] = 50.0;
    t.w.seq.raw[15] = 1.0;
    let l = look(&mut t);
    assert_eq!(l.under.as_ref().unwrap().name, "G");
    t.shot("playing");
    // Sous la tonique, rien ne bouge.
    t.w.seq.raw[249] = 3.0;
    let l = look(&mut t);
    assert!(l.under.unwrap().ys.iter().all(Option::is_none));
}

/// Le sequenceur seul, a la largeur de la maquette : la rangee et sa fenetre
/// tiennent dans le panneau.
#[test]
fn a_wide_sequencer_holds_the_row() {
    let mut t = T::new(mock());
    t.b = Bench::new(1040, 640);
    t.b.th = his_theme();
    t.v.layout = cp_ui::layout::Layout::from_text("tabs(seq)").unwrap();
    t.v.layouts.fill(t.v.layout.clone());
    t.shot("wide");
    let cell = |t: &T, i: u8| rect(&t.v, &Ctl::Chord(C::Cell(i)));
    let w: f32 = (0..4).map(|i| cell(&t, i).w).sum();
    assert!(w > 700.0, "{w}");
    let r = cell(&t, 3);
    t.ev(down(r.cx(), r.cy(), Button::Left, none()));
    t.ev(up(r.cx(), r.cy(), Button::Left, none()));
    t.shot("wide_pick");
    let card = rect(&t.v, &Ctl::Chord(C::Card));
    assert!(card.x >= 0.0 && card.right() <= 1040.0 && card.bottom() <= 640.0);
}
