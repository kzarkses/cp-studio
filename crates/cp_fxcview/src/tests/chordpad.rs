//! Le panneau CHORDS (`chordpad`) contre sa maquette : ses gestes, ses
//! planches `%TEMP%\cp_fxc_pad_*.png`.

use super::chord::{mock, prog, put};
use super::*;
use crate::chordpad::{ChordsData, Hear, LENS, P, PLook, flags};
use crate::chordui::{Open, key_of, prog_of};
use cp_fxc::chords::{Chord, Col, Hands, Hit, How, Rhythm, SEV, Spread, TRI};
use cp_fxc::seqclip::{Pattern, at};
use cp_fxc::slots::seq as player;

const SEVENTH: u8 = 6;

/// La maquette : la mineur, Am7 F Cmaj7 G E7, la boucle eteinte.
fn world_of(how: How) -> World {
    let mut w = mock();
    w.seq.raw[0] = 0.0;
    w.seq.raw[player::PLAYER] = 1.0;
    w.seq.raw[player::MASK] = 7.0;
    put(
        &mut w,
        &prog(&[
            (0, SEV, 16),
            (5, TRI, 16),
            (2, SEV, 16),
            (6, TRI, 8),
            (4, SEVENTH, 8),
        ]),
    );
    hands(
        &mut w,
        &Hands {
            how,
            ..Hands::default()
        },
    );
    w
}

fn hands(w: &mut World, h: &Hands) {
    let mut p = prog_of(&w.seq);
    p.hands = h.bits();
    put(w, &p);
    for (i, v) in h.values().into_iter().enumerate() {
        w.seq.raw[Pattern::param_of(at::HANDS + i)] = v;
        w.seq.norm[Pattern::param_of(at::HANDS + i)] = v.min(1.0);
    }
}

struct T {
    w: World,
    v: View,
    b: Bench,
    /// Une autre piste est Global.
    global: Option<String>,
    held: Option<Chord>,
    notes: Vec<u8>,
    rhythm: Option<Rhythm>,
}

impl T {
    /// Le panneau seul, a la taille de la maquette (1000 x 600, ses onglets
    /// compris).
    fn new(w: World) -> T {
        T::sized(w, 1012, 650)
    }
    fn sized(w: World, bw: i32, bh: i32) -> T {
        let mut b = Bench::new(bw, bh);
        b.th = his_theme();
        let mut v = View::new();
        v.layout = cp_ui::layout::Layout::from_text("tabs(seq,chords,source,fx)").unwrap();
        v.show_panel("chords");
        v.layouts.fill(v.layout.clone());
        let mut t = T {
            w,
            v,
            b,
            global: None,
            held: None,
            notes: Vec::new(),
            rhythm: None,
        };
        t.shot("start");
        t
    }
    fn with<X>(&mut self, f: impl FnOnce(&mut View, &Data, &mut Bench) -> X) -> X {
        let p = plan(&self.w.t, &chain(), &Ctx::default());
        let mut d = data(&self.w, &p);
        d.chords = ChordsData {
            global: self.global.as_deref(),
            followers: &[],
            held: self.held,
            notes: &self.notes,
            rhythm: self.rhythm.as_ref(),
        };
        f(&mut self.v, &d, &mut self.b)
    }
    fn shot(&mut self, n: &str) {
        self.with(|v, d, b| b.shot(v, d, &format!("pad_{n}")));
    }
    /// Un evenement ; ce qu'il rend (ce qui attend compris) s'ecrit comme le
    /// module l'ecrirait, l'image suit.
    fn ev(&mut self, e: Ev) -> Vec<Act> {
        let mut a: Vec<Act> = self.v.event(&e).into_iter().collect();
        a.extend(self.v.take_pending());
        for a in &a {
            match a {
                Act::Chords(p) => put(&mut self.w, p),
                Act::SeqHits(h, _) => self.rhythm = Some((**h).clone()),
                Act::Click(Ctl::Play(P::On), _) => {
                    self.w.seq.raw[player::PLAYER] = f64::from(flags(&self.w.seq) ^ 1);
                }
                _ => {}
            }
        }
        self.with(|v, d, b| v.layout(d, &b.th, b.s.w as f32, b.s.h as f32));
        a.retain(|a| *a != Act::Changed);
        a
    }
    fn at(&self, c: P) -> R {
        rect(&self.v, &Ctl::Play(c))
    }
    fn click_with(&mut self, c: P, b: Button, m: Mods) -> Vec<Act> {
        let r = self.at(c);
        self.ev(mv(r.cx(), r.cy(), m));
        let mut a = self.ev(down(r.cx(), r.cy(), b, m));
        a.extend(self.ev(up(r.cx(), r.cy(), b, m)));
        a
    }
    fn click(&mut self, c: P) -> Vec<Act> {
        self.click_with(c, Button::Left, none())
    }
    /// Tirer de `c` jusqu'a ce point.
    fn drag(&mut self, c: P, to: (f32, f32), m: Mods) -> Vec<Act> {
        let r = self.at(c);
        let mut a = self.ev(down(r.cx(), r.cy(), Button::Left, m));
        let (mx, my) = ((r.cx() + to.0) / 2.0, (r.cy() + to.1) / 2.0);
        a.extend(self.ev(mv(mx, my, m)));
        a.extend(self.ev(mv(to.0, to.1, m)));
        a.extend(self.ev(up(to.0, to.1, Button::Left, m)));
        a
    }
    fn list(&self) -> Vec<(u8, u8)> {
        prog_of(&self.w.seq)
            .list
            .iter()
            .map(|c| (c.d, c.n))
            .collect()
    }
    fn hands(&self) -> Hands {
        Pattern::from_params(|p| self.w.seq.r(p)).hands()
    }
    fn name(&self, i: usize) -> String {
        let j = &self.w.seq;
        key_of(j).name(&prog_of(j).list[i])
    }
    fn looks(&self) -> Vec<PLook> {
        let it = self.v.items().iter();
        it.filter_map(|i| match &i.look {
            Look::Play(l) => Some((**l).clone()),
            _ => None,
        })
        .collect()
    }
    fn lit(&self) -> Vec<String> {
        let l = self.looks().into_iter();
        l.filter_map(|l| match l {
            PLook::Pad {
                name, lit: true, ..
            } => Some(name),
            _ => None,
        })
        .collect()
    }
    fn play(&mut self, at: f64) {
        self.w.seq.raw[player::CHORD_AT] = at;
        self.w.seq.raw[15] = if at < 0.0 { 0.0 } else { 8.0 };
        self.ev(mv(2.0, 2.0, none()));
    }
}

fn ctrl() -> Mods {
    Mods {
        ctrl: true,
        ..none()
    }
}

fn shift() -> Mods {
    Mods {
        shift: true,
        ..none()
    }
}

/// Le rythme de la maquette `ChordsHits`.
fn hits_of_the_mockup() -> Rhythm {
    let l = [
        (0, 36, 127),
        (36, 36, 89),
        (72, 36, 108),
        (120, 24, 102),
        (144, 8, 57),
        (152, 8, 76),
        (160, 8, 95),
        (180, 12, 64),
    ];
    let hits = l.map(|(at, len, force)| Hit {
        at: at * 4,
        len: len * 4,
        force,
    });
    Rhythm {
        len: Rhythm::BAR,
        hits: hits.to_vec(),
    }
}

/// Les planches de la maquette : a (Hold), b (Rhythm, un accord choisi, la
/// boucle du Seq) ; `fine`, `hits` : celles de la seconde maquette.
#[test]
fn the_panel_as_on_the_mockup() {
    let mut t = T::new(world_of(How::Hold));
    t.shot("a");
    let mut w = world_of(How::Rhythm);
    w.seq.raw[0] = 1.0;
    let mut t = T::new(w);
    t.click(P::Cell(1));
    t.shot("b");
    t.play(36.4);
    t.v.play.rec = true;
    t.shot("rec");
    let mut t = T::new(world_of(How::Strum));
    t.global = Some("Pads".into());
    t.w.seq.raw[player::PLAYER] = 5.0;
    t.shot("follow");
    // La maquette `ChordsFine` : 1000 x 640, le premier accord descendu.
    let mut t = T::sized(world_of(How::Hold), 1012, 690);
    t.click(P::Cell(0));
    t.click(P::Inv(2));
    t.click(P::Oct(false));
    t.shot("fine");
    let mut t = T::sized(world_of(How::Rhythm), 1012, 690);
    t.rhythm = Some(hits_of_the_mockup());
    t.shot("hits");
}

/// Rien ne se recouvre, rien ne sort du panneau, a toutes les largeurs.
#[test]
fn every_size_holds_together() {
    for (w, h) in [(1012, 650), (1500, 900), (800, 520), (560, 760), (420, 700)] {
        let mut t = T::sized(world_of(How::Rhythm), w, h);
        t.global = Some("A long track name".into());
        t.click(P::Cell(0));
        t.shot(&format!("size_{w}"));
        let zone = t.v.items().iter().find(|i| i.look == Look::Clip(9));
        let zone = zone.unwrap().r;
        let its: Vec<(Ctl, R)> =
            t.v.items()
                .iter()
                .filter(|i| i.clip == Some(9) && i.ctl != Ctl::None)
                .map(|i| (i.ctl.clone(), i.r))
                .collect();
        for (c, r) in &its {
            assert!(
                r.x >= zone.x && r.right() <= zone.right() + 0.5,
                "{w} : {c:?} {r:?} sort de {zone:?}"
            );
            // Un coup est aussi court qu'on le veut.
            if !matches!(c, Ctl::Play(P::Hit(_) | P::HitEnd(_))) {
                assert!(r.w >= 8.0 && r.h >= 8.0, "{w} : {c:?} {r:?}");
            }
        }
        // Ce qui se pose sur un autre : le bord sur son accord, l'accord et
        // le + sur la ligne, un pad noir sur rien.
        let floats = |c: &Ctl| {
            matches!(
                c,
                Ctl::Play(
                    P::Line
                        | P::Edge(_)
                        | P::Cell(_)
                        | P::Add
                        | P::Lift(_)
                        | P::Hits
                        | P::Hit(_)
                        | P::HitEnd(_)
                )
            )
        };
        for (i, (a, ra)) in its.iter().enumerate() {
            for (b, rb) in &its[i + 1..] {
                if floats(a) && floats(b) {
                    continue;
                }
                // Le petit carre de ROLL, sur son bouton.
                if matches!(a, Ctl::RollPick(_)) || matches!(b, Ctl::RollPick(_)) {
                    continue;
                }
                let x = ra.right().min(rb.right()) - ra.x.max(rb.x);
                let y = ra.bottom().min(rb.bottom()) - ra.y.max(rb.y);
                assert!(x <= 1.0 || y <= 1.0, "{w} : {a:?} {ra:?} sur {b:?} {rb:?}");
            }
        }
    }
}

#[test]
fn a_held_pad_is_heard_and_dropped_into_the_line() {
    let mut t = T::new(world_of(How::Hold));
    let c = key_of(&t.w.seq).pads(Col::Triad)[3];
    // Tenir : on l'entend, il s'allume ; lacher : il se tait, rien ne
    // s'ecrit.
    let r = t.at(P::Pad(3));
    let a = t.ev(down(r.cx(), r.cy(), Button::Left, none()));
    assert_eq!(a, [Act::Hear(Hear::Hold(c))]);
    assert_eq!(t.lit(), ["Dm"]);
    let a = t.ev(up(r.cx(), r.cy(), Button::Left, none()));
    assert_eq!(a, [Act::Hear(Hear::Off)]);
    assert_eq!(t.list().len(), 5);
    // Glisser au milieu d'un accord : il prend sa place, la duree reste.
    let on = t.at(P::Cell(1));
    let r = t.at(P::Pad(3));
    t.ev(down(r.cx(), r.cy(), Button::Left, none()));
    t.ev(mv(on.cx(), on.cy(), none()));
    t.shot("drop_on");
    let a = t.ev(up(on.cx(), on.cy(), Button::Left, none()));
    assert!(matches!(&a[..], [Act::Hear(Hear::Off), Act::Chords(_)]));
    assert_eq!(t.list()[1], (3, 16));
    assert_eq!(t.v.play.sel, Some(1));
    // Pres d'un bord : il s'insere, de la duree choisie.
    t.click(P::Len(0));
    let on = t.at(P::Cell(2));
    let r = t.at(P::Pad(6));
    t.ev(down(r.cx(), r.cy(), Button::Left, none()));
    t.ev(mv(on.x + 6.0, on.cy(), none()));
    t.shot("drop_in");
    t.ev(up(on.x + 6.0, on.cy(), Button::Left, none()));
    assert_eq!(t.list()[..4], [(0, 16), (3, 16), (6, LENS[0]), (2, 16)]);
    // Sur le + : au bout.
    let on = t.at(P::Add);
    t.drag(P::Pad(8), (on.cx(), on.cy()), none());
    assert_eq!((t.list().len(), t.name(6)), (7, "B7".into()));
    // Hors de la ligne : rien.
    t.drag(P::Pad(0), (r.cx() - 60.0, r.cy()), none());
    assert_eq!(t.list().len(), 7);
    // La souris perdue : il se tait.
    let r = t.at(P::Pad(0));
    t.ev(down(r.cx(), r.cy(), Button::Left, none()));
    t.v.cancel();
    assert_eq!(t.v.take_pending(), [Act::Hear(Hear::Off)]);
}

/// Le premier accord pose allume les accords : ils ne sonneraient pas sinon.
#[test]
fn the_first_chord_wakes_the_chords() {
    let mut w = world_of(How::Hold);
    put(&mut w, &cp_fxc::chords::Prog::default());
    w.seq.raw[player::PLAYER] = 0.0;
    let mut t = T::new(w);
    t.shot("empty");
    t.click(P::Add);
    assert_eq!(t.list(), [(0, 16)]);
    assert!(prog_of(&t.w.seq).on && flags(&t.w.seq) == 1);
    // Le suivant ne touche a rien d'autre : eteints a la main, ils le
    // restent.
    t.click(P::On);
    t.click(P::Add);
    assert_eq!((t.list().len(), flags(&t.w.seq)), (2, 0));
}

#[test]
fn a_chord_of_the_line_is_chosen_moved_and_stretched() {
    let mut t = T::new(world_of(How::Hold));
    // Un clic le choisit et le fait entendre, un autre le laisse.
    assert_eq!(t.click(P::Cell(2)), [Act::Hear(Hear::Cell(2))]);
    assert_eq!(t.v.play.sel, Some(2));
    assert_eq!(t.click(P::Cell(2)), []);
    assert_eq!(t.v.play.sel, None);
    // Pendant la lecture, choisir ne joue rien.
    t.play(3.0);
    assert_eq!(t.click(P::Cell(2)), []);
    assert_eq!(t.v.play.sel, Some(2));
    t.play(-1.0);
    let x = |t: &T, i: u8| (t.at(P::Cell(i)).cx() + 12.0, t.at(P::Cell(i)).cy());
    let to = x(&t, 2);
    t.drag(P::Cell(0), to, none());
    assert_eq!(t.list()[..3], [(5, 16), (2, 16), (0, 16)]);
    assert_eq!(t.v.play.sel, Some(2));
    let to = x(&t, 2);
    t.drag(P::Cell(0), to, ctrl());
    assert_eq!(t.list()[..4], [(5, 16), (2, 16), (5, 16), (0, 16)]);
    t.click_with(P::Cell(2), Button::Left, super::chord::alt());
    assert_eq!(t.list().len(), 5);
    let w = t.at(P::Cell(0)).w;
    let e = t.at(P::Edge(0));
    t.drag(P::Edge(0), (e.cx() - w * 0.52, e.cy()), none());
    assert_eq!(t.list()[0], (5, 8));
    // Le clic droit : les verbes, sous l'accord.
    t.click_with(P::Cell(1), Button::Right, none());
    assert_eq!(t.v.chord.open, Some(Open::Verbs));
    t.shot("verbs");
    let r = rect(&t.v, &Ctl::Chord(crate::chordui::C::Verb(3)));
    t.ev(down(r.cx(), r.cy(), Button::Left, none()));
    t.ev(up(r.cx(), r.cy(), Button::Left, none()));
    assert_eq!(t.list().len(), 4);
}

/// Inversion et Spread : l'accord choisi, sinon tous ; le nom le dit.
#[test]
fn hands_go_to_the_chosen_chord_or_to_all() {
    let mut t = T::new(world_of(How::Hold));
    let names = |t: &T| -> Vec<String> {
        let l = t.looks().into_iter();
        l.filter_map(|l| match l {
            PLook::Cell { name, .. } => Some(name),
            _ => None,
        })
        .collect()
    };
    let a = t.click(P::Inv(2));
    assert!(matches!(&a[..], [Act::Chords(_), Act::Hear(Hear::Cell(0))]));
    assert_eq!(t.hands().inv, Some(1));
    assert_eq!(names(&t), ["Am7/C", "F/A", "Cmaj7/E", "G/B", "E7/G♯"]);
    t.click(P::Cell(1));
    let a = t.click(P::Inv(1));
    assert!(matches!(&a[..], [Act::Chords(_), Act::Hear(Hear::Cell(1))]));
    assert_eq!(names(&t)[1], "F");
    t.click(P::Spread(2));
    let c = prog_of(&t.w.seq).list[1];
    assert_eq!((c.own_inv(), c.spr), (Some(0), Some(Spread::Wide)));
    assert_eq!(t.hands().spread, Spread::Close);
    // Auto : il suit de nouveau tous les autres.
    t.click(P::Inv(0));
    assert_eq!(names(&t)[1], "F/A");
    // L'octave aussi ; « All » les laisse.
    t.click(P::Oct(true));
    assert_eq!((prog_of(&t.w.seq).list[1].oct, t.hands().oct), (1, 0));
    t.click(P::Oct(false));
    t.click(P::All);
    assert_eq!(t.v.play.sel, None);
    t.click(P::Spread(1));
    t.click(P::Bass);
    t.click(P::Oct(true));
    t.click(P::Oct(true));
    t.click(P::Oct(true));
    t.click(P::How(1));
    let h = t.hands();
    assert_eq!(
        (h.spread, h.bass, h.oct, h.how),
        (Spread::Open, false, 2, How::Strum)
    );
    t.shot("hands");
    t.click(P::Oct(false));
    assert_eq!(t.hands().oct, 1);
}

/// La hauteur d'un accord, tire debout ou par ses fleches : les autres ne
/// bougent pas ; un clic a cote du geste ne change rien.
#[test]
fn a_chord_is_raised_alone() {
    let mut t = T::new(world_of(How::Hold));
    let all = |t: &T| {
        let j = &t.w.seq;
        key_of(j).voices(&prog_of(j).list, &t.hands())
    };
    let was = all(&t);
    let r = t.at(P::Cell(0));
    let down_by = |t: &mut T, by: f32| {
        t.ev(down(r.cx(), r.cy(), Button::Left, none()));
        let mut a = Vec::new();
        for k in 1..=8 {
            a.extend(t.ev(mv(r.cx() + 1.0, r.cy() + by * k as f32 / 8.0, none())));
        }
        a
    };
    // Deux crans plus bas, entendus un par un, ecrits au lacher.
    let a = down_by(&mut t, 20.0);
    let heard = a.iter().filter(|a| matches!(a, Act::Hear(Hear::Once(_))));
    assert_eq!((heard.count(), a.len()), (2, 2), "{a:?}");
    t.shot("lift");
    let a = t.ev(up(r.cx(), r.cy() + 20.0, Button::Left, none()));
    assert!(matches!(&a[..], [Act::Chords(_)]), "{a:?}");
    let now = all(&t);
    assert_eq!(now[1..], was[1..]);
    assert!(
        now[0][0] < was[0][0] && now[0][3] < was[0][3],
        "{:?} {:?}",
        now[0],
        was[0]
    );
    assert_eq!(t.v.play.sel, Some(0));
    // Les fleches remontent ; « Auto » le rend a la suite.
    assert!(matches!(
        &t.click(P::Lift(true))[..],
        [Act::Chords(_), Act::Hear(Hear::Cell(0))]
    ));
    t.click(P::Step(true));
    assert_eq!(all(&t), was);
    assert!(prog_of(&t.w.seq).list[0].own_inv().is_some());
    t.click(P::Step(true));
    assert_ne!(all(&t), was);
    t.click(P::Inv(0));
    assert_eq!(all(&t), was);
    assert_eq!(prog_of(&t.w.seq).list[0], Chord::new(0, SEV, 16));
    // Revenu a sa place avant de lacher : rien ne s'ecrit.
    down_by(&mut t, 30.0);
    t.ev(mv(r.cx(), r.cy(), none()));
    assert_eq!(t.ev(up(r.cx(), r.cy(), Button::Left, none())), []);
    assert_eq!(all(&t), was);
    // Pendant la lecture, ou REC allume : on ne joue rien de plus.
    t.play(3.0);
    assert_eq!(down_by(&mut t, 20.0), []);
    t.ev(up(r.cx(), r.cy() + 20.0, Button::Left, none()));
    t.play(-1.0);
    t.v.play.rec = true;
    assert_eq!(down_by(&mut t, 20.0), []);
}

/// Le rythme : poser, etirer, deplacer, copier, retirer, hors de la grille ;
/// les seize pas restent ceux du pattern tant qu'on n'y touche pas.
#[test]
fn the_hits_are_drawn() {
    let mut t = T::new(world_of(How::Rhythm));
    let hits = |t: &T| -> Vec<(u16, u16)> {
        let l = &t.v.play.rhythm.hits;
        l.iter().map(|h| (h.at, h.len)).collect()
    };
    let was = hits(&t);
    assert_eq!(
        was,
        [
            (0, 144),
            (144, 144),
            (288, 192),
            (480, 96),
            (576, 144),
            (720, 48)
        ]
    );
    assert_eq!(t.rhythm, None);
    let r = t.at(P::Hits);
    let x = |u: f32| r.x + r.w * u / 768.0;
    let n = none();
    // Un clic sur un coup ne change rien.
    assert_eq!(t.click(P::Hit(1)), []);
    assert_eq!(t.rhythm, None);
    // Alt : il s'en va ; un clic a sa place en pose un, d'une case.
    t.click_with(P::Hit(1), Button::Left, super::chord::alt());
    assert_eq!(hits(&t).len(), 5);
    let a = t.ev(down(x(200.0), r.y + r.h * 0.25, Button::Left, n));
    assert!(matches!(&a[..], [Act::SeqHits(_, false)]));
    let a = t.ev(up(x(200.0), r.y + r.h * 0.25, Button::Left, n));
    assert!(matches!(&a[..], [Act::SeqHits(_, true)]));
    assert_eq!(hits(&t)[..2], [(0, 144), (192, 48)]);
    assert_eq!(t.rhythm.as_ref().unwrap().hits[1].force, 95);
    // Pose et tire de cote : sa longueur, jusqu'au suivant.
    t.click_with(P::Hit(1), Button::Left, super::chord::alt());
    t.click(P::Grid(3));
    let y = r.y + 10.0;
    t.ev(down(x(150.0), y, Button::Left, n));
    t.ev(mv(x(180.0), y, n));
    t.ev(mv(x(210.0), y + 2.0, n));
    t.shot("hit_new");
    t.ev(up(x(210.0), y, Button::Left, n));
    assert_eq!(hits(&t)[1], (128, 96));
    // La place du precedent s'arrete ou il part.
    assert_eq!(hits(&t)[0], (0, 128));
    // De cote : sa place ; Maj : libre ; debout : sa force.
    let drag = |t: &mut T, c: P, by: (f32, f32), m: Mods| {
        let q = t.at(c);
        let to = (q.cx() + by.0 * r.w / 768.0, q.cy() + by.1);
        t.drag(c, to, m)
    };
    drag(&mut t, P::Hit(1), (40.0, 3.0), n);
    assert_eq!(hits(&t)[1], (160, 96));
    drag(&mut t, P::Hit(1), (7.0, 0.0), shift());
    assert_eq!(hits(&t)[1], (167, 96));
    let f = t.rhythm.as_ref().unwrap().hits[1].force;
    drag(&mut t, P::Hit(1), (2.0, r.h * 0.5), n);
    let g = t.rhythm.as_ref().unwrap().hits[1];
    assert!(
        g.at == 167 && (62..=65).contains(&(f - g.force)),
        "{f} {g:?}"
    );
    // Son bord : sa longueur. Ctrl : une copie.
    drag(&mut t, P::HitEnd(1), (-60.0, 0.0), n);
    assert_eq!(hits(&t)[1], (167, 32));
    let k = hits(&t).len();
    drag(&mut t, P::Hit(1), (65.0, 0.0), ctrl());
    assert_eq!(hits(&t).len(), k + 1);
    assert_eq!(hits(&t)[1..3], [(167, 32), (224, 32)]);
    // Deux mesures : il se repete ; une demie : rien ne se perd.
    let one = hits(&t);
    t.click(P::Span(2));
    assert_eq!(hits(&t).len(), 2 * one.len());
    t.shot("hits_two");
    t.click(P::Span(0));
    assert_eq!(hits(&t).len(), 2 * one.len());
    t.click(P::Span(1));
    assert_eq!(hits(&t)[..one.len()], one);
    assert_eq!(
        t.click(P::RollHits),
        [Act::Click(Ctl::Play(P::RollHits), n)]
    );
    // La tete du rythme file plus vite que celle de la ligne.
    t.play(4.0);
    let was = t.w.seq.clone();
    t.w.seq.raw[player::CHORD_AT] = 4.0 + 30.0 / f64::from(r.w);
    assert!(t.v.chord_moves(&was, &t.w.seq));
}

/// Plusieurs patterns pour un clip ; la pastille se tire hors de la fenetre.
#[test]
fn patterns_make_a_clip() {
    let mut t = T::new(world_of(How::Hold));
    assert_eq!(t.v.play_clip(), [0]);
    let k = t.click(P::Pattern(1));
    assert_eq!(k, [Act::Click(Ctl::SeqPattern(1), none())]);
    t.w.seq.raw[player::PAT] = 1.0;
    t.ev(mv(2.0, 2.0, none()));
    assert_eq!(t.v.play_clip(), [1]);
    t.click_with(P::Pattern(0), Button::Left, ctrl());
    assert_eq!(t.v.play_clip(), [0, 1]);
    t.shot("clip");
    t.click(P::Take(1));
    t.click(P::Take(0));
    let r = t.at(P::Clip);
    t.ev(down(r.cx(), r.cy(), Button::Left, none()));
    t.ev(mv(r.cx() + 30.0, r.cy(), none()));
    let (ks, take) = t.v.pattern_carry().unwrap();
    assert_eq!((ks, take.chords, take.looped), (&[0u8, 1][..], false, true));
    t.ev(up(-40.0, -40.0, Button::Left, none()));
    // Ni l'un ni l'autre : l'autre se rallume.
    t.click(P::Take(1));
    assert!(t.v.play.take.chords && !t.v.play.take.looped);
}

/// REC, une touche MIDI tenue, la piste Global.
#[test]
fn what_sounds_is_shown() {
    let mut t = T::new(world_of(How::Hold));
    t.play(17.0);
    assert_eq!(t.lit(), ["F"]);
    t.shot("play");
    let c = key_of(&t.w.seq).pads(Col::Triad)[11];
    t.held = Some(c);
    t.notes = vec![45, 57, 61, 64];
    t.ev(mv(3.0, 2.0, none()));
    assert_eq!(t.lit(), ["A"]);
    let keys = t.looks().into_iter().find_map(|l| match l {
        PLook::Keys { on, .. } => Some(on),
        _ => None,
    });
    assert_eq!(keys, Some(vec![45, 57, 61, 64]));
    t.shot("held");
    // Joue pendant que ca tourne : au temps ; a l'arret, au bout.
    let a = t.v.play_record(c, Some(20.6));
    assert!(matches!(&a, Some(Act::Chords(p)) if p.list.len() == 6 && p.list[1].n == 4));
    let from = |t: &T| {
        t.v.items()
            .iter()
            .any(|i| matches!(i.ctl, Ctl::Play(P::From(_))))
    };
    assert!(!from(&t), "sans piste Global, rien a choisir");
    t.global = Some("Pads".into());
    t.ev(mv(2.0, 2.0, none()));
    assert_eq!(
        t.click(P::From(true)),
        [Act::Click(Ctl::Play(P::From(true)), none())]
    );
    t.v.show_panel("seq");
    t.shot("seq_from");
    assert!(from(&t), "le choix se fait aussi dans le Seq");
}

/// La tete avance, un pad qu'on tire : une petite part de la fenetre se
/// redessine.
#[test]
fn moving_things_repaint_little() {
    let mut t = T::new(world_of(How::Hold));
    let all = 1012.0 * 650.0;
    let area = |t: &mut T| -> f32 {
        let rs = t.v.damage().expect("pas toute la fenetre");
        rs.iter().map(|r| r.w * r.h).sum::<f32>() / all
    };
    t.play(20.0);
    t.shot("damage");
    t.v.damage();
    t.play(20.4);
    let head = area(&mut t);
    assert!(head > 0.0 && head < 0.12, "la tete : {head}");
    let r = t.at(P::Pad(3));
    t.ev(down(r.cx(), r.cy(), Button::Left, none()));
    t.ev(mv(r.cx() + 40.0, r.cy(), none()));
    t.v.damage();
    t.ev(mv(r.cx() + 46.0, r.cy() + 3.0, none()));
    let drag = area(&mut t);
    assert!(drag > 0.0 && drag < 0.1, "le pad : {drag}");
}

/// Une piste sans sequenceur : un bouton.
#[test]
fn a_track_without_chords_offers_them() {
    let mut t = T::new(world_of(How::Hold));
    let p = plan(&t.w.t, &chain(), &Ctx::default());
    let mut d = data(&t.w, &p);
    d.seq = None;
    t.b.shot(&mut t.v, &d, "pad_none");
    let r = rect(&t.v, &Ctl::Play(P::Start));
    t.v.event(&down(r.cx(), r.cy(), Button::Left, none()));
    let a = t.v.event(&up(r.cx(), r.cy(), Button::Left, none()));
    assert_eq!(a, Some(Act::Click(Ctl::Play(P::Start), none())));
}
