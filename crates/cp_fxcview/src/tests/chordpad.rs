//! Le panneau CHORDS (`chordpad`) contre sa maquette : ses gestes, ses
//! planches `%TEMP%\cp_fxc_pad_*.png`.

use super::chord::{mock, prog, put};
use super::*;
use crate::chordpad::{ChordsData, Hear, LENS, P, PLook, flags};
use crate::chordui::{Open, key_of, prog_of};
use cp_fxc::chords::{Chord, Col, Hands, How, SEV, Spread, TRI};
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
                Act::SeqRaw(l) => l.iter().for_each(|(p, v)| self.w.seq.raw[*p] = *v),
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

/// Les planches de la maquette : a (Hold), b (Rhythm, un accord choisi, la
/// boucle du Seq).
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
}

/// Rien ne se recouvre, rien ne sort du panneau, a toutes les largeurs.
#[test]
fn every_size_holds_together() {
    for (w, h) in [(1012, 650), (1500, 900), (800, 520), (560, 760), (420, 700)] {
        let mut t = T::sized(world_of(How::Rhythm), w, h);
        t.global = Some("A long track name".into());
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
            assert!(r.w >= 8.0 && r.h >= 8.0, "{w} : {c:?} {r:?}");
        }
        // Ce qui se pose sur un autre : le bord sur son accord, l'accord et
        // le + sur la ligne, un pad noir sur rien.
        let floats = |c: &Ctl| matches!(c, Ctl::Play(P::Line | P::Edge(_) | P::Cell(_) | P::Add));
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
    t.click(P::Cell(1));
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

#[test]
fn the_steps_are_painted() {
    let mut t = T::new(world_of(How::Rhythm));
    let r = t.at(P::Steps);
    let x = |i: f32| r.x + r.w * (i + 0.5) / 16.0;
    t.ev(down(x(1.0), r.y + 1.0, Button::Left, none()));
    t.ev(mv(x(4.0), r.y + 1.0, none()));
    t.ev(up(x(4.0), r.y + 1.0, Button::Left, none()));
    assert_eq!(t.hands().steps[..6], [7, 7, 7, 7, 7, 0]);
    // Tout en bas : muet ; Alt aussi.
    t.ev(down(x(2.0), r.bottom() - 2.0, Button::Left, none()));
    t.ev(up(x(2.0), r.bottom() - 2.0, Button::Left, none()));
    t.ev(down(x(3.0), r.y + 9.0, Button::Left, super::chord::alt()));
    t.ev(up(x(3.0), r.y + 9.0, Button::Left, none()));
    assert_eq!(t.hands().steps[..6], [7, 7, 0, 0, 7, 0]);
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
