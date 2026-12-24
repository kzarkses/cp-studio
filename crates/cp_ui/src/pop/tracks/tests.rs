//! La liste des pistes hors de REAPER.

use super::super::Pop;
use super::*;
use crate::Mods;
use cp_gfx::text::{Font, Glyph as TGlyph, GlyphSource, Metrics};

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

fn row(num: u32, name: &str, depth: u8, folder: bool) -> TrackRow {
    TrackRow {
        id: num + 100,
        num,
        name: name.into(),
        depth,
        folder,
        ..TrackRow::default()
    }
}

/// La maitre, un dossier et ses pistes, puis `more` autres.
fn some(more: u32) -> Vec<TrackRow> {
    let mut v = vec![
        row(0, "Master", 0, false),
        row(1, "Drums", 0, true),
        row(2, "Kick", 1, false),
        row(3, "Snare", 1, false),
        row(4, "Bass", 0, false),
        row(5, "Track 5", 0, false),
    ];
    v.extend((0..more).map(|k| row(6 + k, &format!("Voice {k}"), 0, false)));
    v
}

struct Bed {
    pop: Pop,
    text: TextCache,
    size: (f32, f32),
}

impl Bed {
    fn new(rows: Vec<TrackRow>, cur: Option<u32>, size: (f32, f32)) -> Bed {
        let mut b = Bed {
            pop: Pop::tracks(9, rows, cur, 60.0, 36.0),
            text: TextCache::new(Box::new(Fixed)),
            size,
        };
        b.lay();
        b
    }
    fn lay(&mut self) {
        let th = Theme::dark(1.0);
        self.pop
            .layout(&th, &mut self.text, self.size.0, self.size.1);
    }
    fn send(&mut self, ev: Ev) -> Option<Out> {
        let o = self.pop.event(&ev);
        self.lay();
        o
    }
    fn typed(&mut self, s: &str) {
        for c in s.chars() {
            assert_eq!(self.send(Ev::Char(c)), None);
        }
    }
    fn key(&mut self, k: u32) -> Option<Out> {
        self.send(Ev::Key {
            vk: k,
            mods: Mods::default(),
            text: None,
        })
    }
    fn click(&mut self, x: f32, y: f32) -> Option<Out> {
        self.send(Ev::Down {
            x,
            y,
            b: Button::Left,
            dbl: false,
            mods: Mods::default(),
        })
    }
}

#[test]
fn the_arrows_start_from_the_track_we_are_on() {
    let mut b = Bed::new(some(0), Some(102), (900.0, 700.0));
    assert!(b.pop.wants_text(), "on tape sans cliquer le champ");
    assert_eq!(b.key(vk::RETURN), Some(Out::Pick(102)));
    b.key(vk::DOWN);
    assert_eq!(b.key(vk::RETURN), Some(Out::Pick(103)));
    b.key(vk::UP);
    b.key(vk::UP);
    assert_eq!(b.key(vk::RETURN), Some(Out::Pick(101)));
    // Tout en bas : une piste neuve, et la fleche s'y arrete.
    for _ in 0..12 {
        b.key(vk::DOWN);
    }
    assert_eq!(b.key(vk::RETURN), Some(Out::Pick(NEW_TRACK)));
    b.key(vk::UP);
    assert_eq!(b.key(vk::RETURN), Some(Out::Pick(105)));
}

#[test]
fn typing_filters_by_name_and_number() {
    let mut b = Bed::new(some(10), Some(102), (900.0, 700.0));
    b.typed("na");
    assert_eq!(b.pop.track_names(), ["Snare"]);
    assert_eq!(b.key(vk::RETURN), Some(Out::Pick(103)));
    // Echap vide la recherche, puis ferme.
    assert_eq!(b.key(vk::ESCAPE), None);
    assert_eq!(b.pop.track_names().len(), 16);
    assert_eq!(b.key(vk::ESCAPE), Some(Out::Closed));
    // Un numero tape : sa piste, pas la premiere qui le contient.
    let mut b = Bed::new(some(10), None, (900.0, 700.0));
    b.typed("5");
    assert_eq!(b.pop.track_names(), ["Track 5", "Voice 5", "Voice 9"]);
    assert_eq!(b.key(vk::RETURN), Some(Out::Pick(105)));
    let mut b = Bed::new(some(10), None, (900.0, 700.0));
    b.typed("1");
    assert_eq!(b.pop.track_names()[0], "Drums");
    assert_eq!(b.key(vk::RETURN), Some(Out::Pick(101)));
    // Rien ne repond : Entree ne fait rien, « New track » reste.
    let mut b = Bed::new(some(0), None, (900.0, 700.0));
    b.typed("zzz");
    assert!(b.pop.track_names().is_empty());
    assert_eq!(b.key(vk::RETURN), None);
    let (x, y) = b.pop.track_spot(NEW_TRACK).unwrap();
    assert_eq!(b.click(x, y), Some(Out::Pick(NEW_TRACK)));
}

#[test]
fn a_click_picks_what_it_shows_and_outside_closes() {
    let mut b = Bed::new(some(0), Some(101), (900.0, 700.0));
    for id in [100, 101, 103, 105] {
        let (x, y) = b.pop.track_spot(id).unwrap();
        assert_eq!(b.click(x, y), Some(Out::Pick(id)), "{id}");
    }
    assert_eq!(b.click(5.0, 690.0), Some(Out::Closed));
}

#[test]
fn a_long_list_opens_on_the_current_track_and_stays_inside() {
    for (w, h) in [(360.0, 260.0), (360.0, 700.0), (1900.0, 1200.0)] {
        // La derniere d'une centaine : visible d'entree.
        let mut b = Bed::new(some(100), Some(100 + 105), (w, h));
        let r = b.pop.rects()[0];
        assert!(r.x >= 0.0 && r.right() <= w, "{w} : {r:?}");
        assert!(r.y >= 0.0 && r.bottom() <= h, "{h} : {r:?}");
        assert!(b.pop.track_spot(205).is_some(), "{w}x{h}");
        assert!(b.pop.track_spot(100).is_none(), "{w}x{h}");
        // La molette remonte ; la hauteur ne saute pas quand on cherche.
        let ev = Ev::Wheel {
            x: r.x + 40.0,
            y: r.y + 80.0,
            dx: 0.0,
            dy: 200.0,
            mods: Mods::default(),
        };
        assert_eq!(b.send(ev), None);
        assert!(b.pop.track_spot(100).is_some(), "{w}x{h}");
        b.typed("kick");
        assert_eq!(b.pop.rects()[0], r);
    }
}

#[test]
fn a_list_without_new_track_never_offers_it() {
    let mut b = Bed::new(some(0), Some(105), (900.0, 700.0));
    let tall = b.pop.rects()[0].h;
    b.pop = Pop::tracks(9, some(0), Some(105), 60.0, 36.0).no_new();
    b.lay();
    assert!(b.pop.track_spot(NEW_TRACK).is_none());
    // La fleche s'arrete sur la derniere piste.
    assert_eq!(b.key(vk::DOWN), None);
    assert_eq!(b.key(vk::RETURN), Some(Out::Pick(105)));
    // Rien ne repond : Entree ne choisit rien.
    b.typed("zzz");
    assert_eq!(b.key(vk::DOWN), None);
    assert_eq!(b.key(vk::RETURN), None);
    assert!(b.pop.rects()[0].h < tall);
}
