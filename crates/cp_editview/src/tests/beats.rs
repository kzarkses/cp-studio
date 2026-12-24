//! BEATS : un clic pose un rythme sur les sons du kit ouvert.

use cp_roll::beats::{BEATS, KINDS};

use super::*;
use crate::panel::Sec;

const PADS: [&str; 16] = [
    "Kick",
    "Rim",
    "Snare",
    "Clap",
    "Snap",
    "Low Tom",
    "Closed Hat",
    "Conga",
    "Pedal Hat",
    "Mid Tom",
    "Open Hat",
    "Cowbell",
    "Shaker",
    "Crash",
    "High Tom",
    "Ride",
];

/// Une case vide de `bars` mesures sur la piste d'un kit.
fn kit(bars: f64) -> Ed {
    let mut e = Ed::new();
    e.info = Some(CellInfo {
        named: "Beat".into(),
        ..cell_info()
    });
    e.row_names = (36..).zip(PADS).map(|(p, n)| (p, n.to_string())).collect();
    e.rows_mode = Rows::Notes;
    e.open_midi(
        Midi {
            item: "cell:{B}:0".into(),
            qn1: bars * 4.0,
            cell: true,
            ..Midi::default()
        },
        true,
    );
    e
}

fn open(b: &mut Bench, e: &mut Ed) {
    b.draw(e);
    e.pick_sec(Sec::Beats);
    e.mark();
    b.draw(e);
}

/// La case d'un rythme, amenee a l'ecran.
fn tile(b: &mut Bench, e: &mut Ed, name: &str) -> (f32, f32) {
    let i = BEATS.iter().position(|b| b.name == name).expect(name);
    let kind = Hit::Pan(Pb::Kind(BEATS[i].kind));
    click(e, kind, m0());
    b.draw(e);
    let h = Hit::Pan(Pb::Beat(i as u16));
    let mut r = e.rect_of(h);
    for _ in 0..8 {
        if r.is_some_and(|r| r.3 > 20.0) {
            break;
        }
        e.event(&Ev::Wheel {
            x: 100.0,
            y: e.lay.h - 20.0,
            dx: 0.0,
            dy: -1.0,
            mods: m0(),
        });
        b.draw(e);
        r = e.rect_of(h);
    }
    let r = r.expect(name);
    (r.0 + r.2 * 0.5, r.1 + r.3 * 0.5)
}

fn click(e: &mut Ed, h: Hit, m: Mods) -> Vec<Act> {
    let r = e.rect_of(h).unwrap_or_else(|| panic!("{h:?}"));
    press(e, (r.0 + r.2 * 0.5, r.1 + r.3 * 0.5), m)
}

fn press(e: &mut Ed, (x, y): (f32, f32), m: Mods) -> Vec<Act> {
    mv(e, x, y, m);
    let mut v = down(e, x, y, Button::Left, m);
    v.extend(up(e, x, y, Button::Left, m));
    v
}

fn count(e: &Ed, p: i32) -> usize {
    let n = &e.midi().unwrap().roll.notes;
    n.iter().filter(|n| n.pitch == p).count()
}

#[test]
fn un_clic_pose_un_rythme() {
    let mut b = Bench::new(1100, 520);
    let mut e = kit(4.0);
    open(&mut b, &mut e);
    // Survole : il se montre, rien n'est ecrit, la vue ne bouge pas.
    let at = tile(&mut b, &mut e, "Classic");
    let cam = (e.zoom, e.scroll, e.vscroll);
    assert!(mv(&mut e, at.0, at.1, m0()).is_empty());
    b.shot(&mut e, "beats_1_hover");
    assert!(e.heard.prev.is_some() && e.midi().unwrap().roll.notes.is_empty());
    assert_eq!((e.zoom, e.scroll, e.vscroll), cam);
    // Clique : un seul pas, seize grosses caisses, rien de choisi.
    assert_eq!(press(&mut e, at, m0()), [Act::CellCommit("Beat")]);
    b.shot(&mut e, "beats_2_placed");
    assert_eq!((count(&e, 36), count(&e, 39), count(&e, 46)), (16, 8, 16));
    assert!(!e.midi().unwrap().roll.has_sel());
    let i = BEATS.iter().position(|b| b.name == "Classic").unwrap() as u16;
    assert_eq!(e.beat_lit(), Some(i));
    // Encore : il y est deja, rien ne se passe.
    assert!(press(&mut e, at, m0()).is_empty());
    assert!(e.heard.prev.is_none());
    // Un autre prend sa place ; ce qui n'est pas de la batterie reste.
    let Clip::Midi(m) = &mut e.clip else { panic!() };
    m.roll.insert(2.0, 1.0, 72, 0, 90);
    assert_eq!(e.beat_lit(), None);
    let at = tile(&mut b, &mut e, "Trap");
    assert_eq!(press(&mut e, at, m0()), [Act::CellCommit("Beat")]);
    assert_eq!((count(&e, 46), count(&e, 38), count(&e, 72)), (0, 4, 1));
    // Une relance : la derniere mesure seulement.
    let kept: Vec<Note> = e.midi().unwrap().roll.notes.clone();
    let at = tile(&mut b, &mut e, "Toms");
    press(&mut e, at, m0());
    let now = &e.midi().unwrap().roll.notes;
    let early = |v: &[Note]| -> Vec<Note> { v.iter().filter(|n| n.qn0 < 12.0).copied().collect() };
    assert_eq!(early(now), early(&kept));
    assert!(count(&e, 50) == 4 && count(&e, 42) > 0);
    b.shot(&mut e, "beats_3_fill");
}

#[test]
fn les_groupes_se_posent_a_part() {
    let mut b = Bench::new(1100, 620);
    let mut e = kit(2.0);
    open(&mut b, &mut e);
    let at = tile(&mut b, &mut e, "Classic");
    press(&mut e, at, m0());
    let part = |i| Hit::Pan(Pb::Part(i));
    // Les charleys d'un autre, sous la meme grosse caisse.
    click(&mut e, part(2), m0());
    assert_eq!(e.pan.parts, 0b0100);
    let at = tile(&mut b, &mut e, "Drive");
    press(&mut e, at, m0());
    assert_eq!((count(&e, 36), count(&e, 39), count(&e, 42)), (8, 4, 0));
    assert!(count(&e, 44) > 0 && count(&e, 46) == 8);
    b.shot(&mut e, "beats_4_hats");
    // Ctrl : un de plus, un de moins ; un clic sur le seul : tous.
    let ctrl = Mods { ctrl: true, ..m0() };
    b.draw(&mut e);
    click(&mut e, part(0), ctrl);
    assert_eq!(e.pan.parts, 0b0101);
    click(&mut e, part(2), ctrl);
    assert_eq!(e.pan.parts, 0b0001);
    click(&mut e, part(0), m0());
    assert_eq!(e.pan.parts, 0b1111);
}

#[test]
fn le_passage_choisi_seul() {
    let mut b = Bench::new(1100, 520);
    let mut e = kit(4.0);
    open(&mut b, &mut e);
    e.range = Some((4.0, 8.0));
    let at = tile(&mut b, &mut e, "Straight");
    press(&mut e, at, m0());
    let n = &e.midi().unwrap().roll.notes;
    assert!(!n.is_empty() && n.iter().all(|n| (4.0..8.0).contains(&n.qn0)));
}

#[test]
fn un_item_sans_kit() {
    let mut b = Bench::new(1100, 520);
    let mut e = riff();
    open(&mut b, &mut e);
    let at = tile(&mut b, &mut e, "Funky");
    assert_eq!(press(&mut e, at, m0()), [Act::Commit("Beat")]);
    // Des la premiere mesure de l'item ; les notes plus hautes restent.
    assert!((count(&e, 36), count(&e, 74)) == (20, 1));
    b.draw(&mut e);
    let kick = e.midi().unwrap().roll.notes.iter().find(|n| n.pitch == 36);
    assert!(e.note_rect(kick.unwrap()).is_some());
}

#[test]
fn les_familles_a_toutes_les_tailles() {
    for (w, h, name) in [
        (1900, 260, "dock"),
        (1100, 420, "mid"),
        (396, 700, "side"),
        (760, 900, "tall"),
    ] {
        let mut b = Bench::new(w, h);
        let mut e = kit(4.0);
        open(&mut b, &mut e);
        for k in 0..KINDS.len() as u8 {
            click(&mut e, Hit::Pan(Pb::Kind(k)), m0());
            b.draw(&mut e);
        }
        click(&mut e, Hit::Pan(Pb::Kind(2)), m0());
        let at = tile(&mut b, &mut e, "Boom bap");
        press(&mut e, at, m0());
        mv(&mut e, w as f32 - 60.0, h as f32 * 0.5, m0());
        b.shot(&mut e, &format!("beats_5_{name}"));
    }
    // La famille se garde d'une fois a l'autre.
    let mut e = kit(1.0);
    e.pan.kind = 4;
    let t = e.panel_text();
    let mut f = kit(1.0);
    f.set_panel_text(&t);
    assert_eq!(f.pan.kind, 4);
    f.set_panel_text("v1;open=1;beats=99");
    assert_eq!(f.pan.kind, 0);
}
