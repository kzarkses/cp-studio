//! Le menu d'ajout de la Session hors de REAPER.

use cp_gfx::text::{Font, Glyph as TGlyph, GlyphSource, Metrics, TextCache};

use super::super::quick::{QuickGroup, QuickItem};
use super::super::{Kind, Pop};
use super::*;
use crate::Mods;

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

fn item(id: u32, name: &str, ours: bool, group: u16, hears: bool) -> QuickItem {
    QuickItem {
        id,
        name: name.into(),
        tag: "FabFilter".into(),
        fmt: String::new(),
        glyph: if ours {
            Glyph::FAMILIES[group as usize]
        } else {
            Glyph::Plug
        },
        ours,
        group,
        vendor: 0,
        fav: false,
        rolls: true,
        kinds: 7,
        hears,
        hay: name.to_lowercase(),
    }
}

fn data(third: u32) -> QuickData {
    let g = |l: &str, glyph| QuickGroup {
        label: l.into(),
        glyph,
    };
    let mut items = vec![
        item(1, "Compressor", true, 0, true),
        item(2, "Limiter", true, 0, false),
        item(3, "Filter", true, 1, true),
        item(4, "Chorus", true, 2, false),
    ];
    for k in 0..third {
        items.push(item(100 + k, &format!("Third {k}"), false, 0, k % 2 == 0));
    }
    QuickData {
        items,
        ours: vec![
            g("Dynamics", Glyph::Dynamics),
            g("Filter & EQ", Glyph::Filter),
            g("Modulation", Glyph::Modulation),
        ],
        types: vec![g("Dynamics", Glyph::Dynamics)],
        ..QuickData::default()
    }
}

fn lay(p: &mut Pop) {
    let mut text = TextCache::new(Box::new(Fixed));
    p.layout(&Theme::dark(1.0), &mut text, 900.0, 600.0);
}

fn shelf(p: &Pop) -> &Shelf {
    match &p.kind {
        Kind::Shelf(s) => s,
        _ => panic!("le menu d'ajout"),
    }
}

fn typed(p: &mut Pop, s: &str) {
    for c in s.chars() {
        p.event(&Ev::Char(c));
    }
    lay(p);
}

fn key(p: &mut Pop, vk: u32) -> Option<Out> {
    let o = p.event(&Ev::Key {
        vk,
        mods: Mods::default(),
        text: None,
    });
    lay(p);
    o
}

fn click(p: &mut Pop, r: R) -> Option<Out> {
    let (x, y) = (r.x + r.w * 0.4, r.y + r.h * 0.5);
    let o = p.event(&Ev::Down {
        x,
        y,
        b: Button::Left,
        dbl: false,
        mods: Mods::default(),
    });
    lay(p);
    o
}

/// Chercher estompe les notres sans les bouger ; les tiers ne gardent que ce
/// qui repond.
#[test]
fn a_search_dims_ours_in_place() {
    let mut p = Pop::shelf(1, data(6), 100.0, 100.0);
    lay(&mut p);
    let before: Vec<R> = shelf(&p)
        .pieces
        .iter()
        .filter(|x| matches!(x.what, What::Chip(_)))
        .map(|x| x.r)
        .collect();
    let card = shelf(&p).card;
    assert_eq!(p.shelf_shown().len(), 10);
    typed(&mut p, "co");
    assert_eq!(p.shelf_shown(), ["Compressor"]);
    let after: Vec<R> = shelf(&p)
        .pieces
        .iter()
        .filter(|x| matches!(x.what, What::Chip(_)))
        .map(|x| x.r)
        .collect();
    assert_eq!(before, after);
    assert_eq!(card, shelf(&p).card, "la carte ne saute pas");
    assert_eq!(key(&mut p, vk::RETURN), Some(Out::Pick(1)));
}

/// Entree sans rien chercher ne pose rien ; les fleches choisissent.
#[test]
fn the_keyboard_picks() {
    let mut p = Pop::shelf(1, data(6), 100.0, 100.0);
    lay(&mut p);
    assert_eq!(key(&mut p, vk::RETURN), None);
    key(&mut p, vk::DOWN);
    key(&mut p, vk::DOWN);
    assert_eq!(key(&mut p, vk::RETURN), Some(Out::Pick(2)));
    typed(&mut p, "third");
    key(&mut p, vk::DOWN);
    assert_eq!(key(&mut p, vk::RETURN), Some(Out::Pick(101)));
    assert_eq!(key(&mut p, vk::ESCAPE), None);
    assert_eq!(key(&mut p, vk::ESCAPE), Some(Out::Closed));
}

#[test]
fn sidechain_keeps_what_listens() {
    let mut p = Pop::shelf(1, data(4), 100.0, 100.0);
    lay(&mut p);
    let r = shelf(&p).side_r;
    click(&mut p, r);
    assert_eq!(
        p.shelf_shown(),
        ["Compressor", "Filter", "Third 0", "Third 2"]
    );
    click(&mut p, r);
    assert_eq!(p.shelf_shown().len(), 8);
}

/// Des milliers de tiers defilent, le choix au clavier reste visible ; une
/// etoile est gardee par l'appelant.
#[test]
fn thousands_scroll_and_a_star_stays() {
    let mut p = Pop::shelf(1, data(3000), 100.0, 100.0);
    lay(&mut p);
    for _ in 0..40 {
        p.event(&Ev::Wheel {
            x: 200.0,
            y: 300.0,
            dx: 0.0,
            dy: -1.0,
            mods: Mods::default(),
        });
    }
    lay(&mut p);
    assert_eq!(shelf(&p).scroll, 40.0 * 48.0);
    typed(&mut p, "third 29");
    for _ in 0..30 {
        key(&mut p, vk::DOWN);
    }
    let s = shelf(&p);
    let r = s.at(s.pieces[s.picks[s.sel.unwrap()]].r);
    assert!(r.y >= s.list.y && r.bottom() <= s.list.bottom(), "{r:?}");
    let k = s.picks[s.sel.unwrap()];
    let star = s.star_r(r);
    let What::Row(i) = s.pieces[k].what else {
        panic!()
    };
    let id = s.d.items[i as usize].id;
    assert_eq!(
        click(&mut p, star),
        Some(Out::Quick(QuickOut::Fav(id, true)))
    );
}

/// Recents, puis favoris, puis tous par sorte ; les notres n'y reviennent
/// pas.
#[test]
fn recent_then_favorites_then_all() {
    let mut d = data(6);
    d.recent = vec![0, 7, 5];
    d.items[9].fav = true;
    let mut p = Pop::shelf(1, d, 100.0, 100.0);
    lay(&mut p);
    let s = shelf(&p);
    let line: Vec<String> = s
        .pieces
        .iter()
        .filter_map(|p| match &p.what {
            What::Title(t) => Some(t.to_string()),
            What::Row(i) => Some(s.d.items[*i as usize].name.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        line,
        [
            "RECENT",
            "Third 3",
            "Third 1",
            "FAVORITES",
            "Third 5",
            "THIRD-PARTY",
            "Third 0",
            "Third 1",
            "Third 2",
            "Third 3",
            "Third 4",
            "Third 5"
        ]
    );
}
