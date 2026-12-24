//! La liste des presets hors de REAPER.

use cp_gfx::text::{Font, Glyph as TGlyph, GlyphSource, Metrics, TextCache};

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

fn data(mine: usize) -> BankData {
    let mut items: Vec<BankItem> = (0..mine)
        .map(|k| BankItem {
            name: format!("Mine {k}"),
            cat: 0,
        })
        .collect();
    for (c, names) in [
        (1, &["808", "Reese", "Acid", "Wobble"][..]),
        (2, &["Supersaw", "Hoover"]),
        (4, &["Drone"]),
    ] {
        items.extend(names.iter().map(|n| BankItem {
            name: n.to_string(),
            cat: c,
        }));
    }
    let act = |id, text: &str, on, head| BankAct {
        id,
        text: text.into(),
        on,
        head,
    };
    BankData {
        cats: ["Mine", "Bass", "Lead", "Keys", "Texture"]
            .map(String::from)
            .to_vec(),
        items,
        cur: None,
        acts: vec![
            act(2, "Save", true, true),
            act(3, "Save as…", true, true),
            act(1, "Init", true, false),
            act(4, "Rename…", false, false),
        ],
        cat: None,
    }
}

fn lay(p: &mut Pop) {
    let mut text = TextCache::new(Box::new(Fixed));
    p.layout(&Theme::dark(1.0), &mut text, 900.0, 600.0);
}

fn bank(p: &Pop) -> &Bank {
    match &p.kind {
        Kind::Bank(b) => b,
        _ => panic!("la liste des presets"),
    }
}

fn open(d: BankData) -> Pop {
    let mut p = Pop::bank(1, d, 100.0, 60.0);
    lay(&mut p);
    p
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

fn click(p: &mut Pop, r: R, dbl: bool) -> Option<Out> {
    let (x, y) = (r.x + r.w * 0.4, r.y + r.h * 0.5);
    let o = p.event(&Ev::Down {
        x,
        y,
        b: Button::Left,
        dbl,
        mods: Mods::default(),
    });
    lay(p);
    o
}

fn name_r(p: &Pop, name: &str) -> R {
    let b = bank(p);
    let k = (0..b.pieces.len())
        .find(|k| b.name(*k) == Some(name))
        .expect(name);
    b.at(b.pieces[k].r)
}

fn load(name: &str, close: bool) -> Option<Out> {
    let name = name.to_string();
    Some(Out::Bank(BankOut::Load { name, close }))
}

/// Un clic charge et la liste reste ouverte ; le double-clic ferme.
#[test]
fn a_click_loads_and_the_list_stays() {
    let mut p = open(data(2));
    let r = name_r(&p, "Reese");
    let o = click(&mut p, r, false);
    assert_eq!(o, load("Reese", false));
    assert!(!o.unwrap().closes());
    p.set_bank_cur("Reese");
    lay(&mut p);
    assert_eq!(name_r(&p, "Reese"), r, "rien ne bouge");
    assert_eq!(click(&mut p, r, true), Some(Out::Closed));
}

/// Les categories vides ne se montrent pas ; une categorie ne montre
/// qu'elle ; chercher regarde partout.
#[test]
fn categories_filter_and_search_looks_everywhere() {
    let mut p = open(data(2));
    let side: Vec<_> = bank(&p).side.iter().map(|s| (s.1, s.2)).collect();
    assert_eq!(
        side,
        [
            (None, 9),
            (Some(0), 2),
            (Some(1), 4),
            (Some(2), 2),
            (Some(4), 1)
        ]
    );
    let r = bank(&p).side[3].0;
    assert_eq!(
        click(&mut p, r, false),
        Some(Out::Bank(BankOut::Cat(Some(2))))
    );
    assert_eq!(p.bank_shown(), ["Supersaw", "Hoover"]);
    assert!(
        !bank(&p)
            .pieces
            .iter()
            .any(|x| matches!(x.what, What::Title(_))),
        "une seule categorie : pas de titre"
    );
    typed(&mut p, "bass");
    assert_eq!(p.bank_shown(), ["808", "Reese", "Acid", "Wobble"]);
    typed(&mut p, " ac");
    assert_eq!(p.bank_shown(), ["Acid"]);
    let o = key(&mut p, vk::RETURN);
    assert_eq!(o, load("Acid", true));
    assert!(o.unwrap().closes());
    // Echap vide la recherche, puis ferme.
    assert_eq!(key(&mut p, vk::ESCAPE), None);
    assert_eq!(p.bank_shown().len(), 2);
    assert_eq!(key(&mut p, vk::ESCAPE), Some(Out::Closed));
}

/// Les fleches vont dans la grille, sans rien charger.
#[test]
fn the_arrows_walk_the_grid() {
    let mut p = open(data(0));
    assert_eq!(bank(&p).cols, 3);
    let at = |p: &Pop| {
        let b = bank(p);
        b.name(b.picks[b.sel.unwrap()]).unwrap().to_string()
    };
    assert_eq!(key(&mut p, vk::RETURN), None, "rien de choisi");
    assert_eq!(key(&mut p, vk::DOWN), None);
    assert_eq!(at(&p), "808");
    key(&mut p, vk::RIGHT);
    assert_eq!(at(&p), "Reese");
    key(&mut p, vk::DOWN);
    assert_eq!(at(&p), "Wobble", "la rangee d'apres, la plus proche");
    key(&mut p, vk::DOWN);
    assert_eq!(at(&p), "Supersaw");
    key(&mut p, vk::UP);
    key(&mut p, vk::UP);
    assert_eq!(at(&p), "808");
}

/// Un bouton choisit comme un menu ; un bouton eteint ne fait rien.
#[test]
fn the_buttons_pick() {
    let mut p = open(data(1));
    let r = bank(&p).acts.clone();
    assert_eq!(click(&mut p, r[0], false), Some(Out::Pick(2)));
    assert_eq!(click(&mut p, r[2], false), Some(Out::Pick(1)));
    assert_eq!(click(&mut p, r[3], false), None);
}

/// Tout tient dans la carte, a toutes les tailles de fenetre ; le preset
/// charge est visible a l'ouverture.
#[test]
fn it_fits_and_shows_the_current_one() {
    let mut d = data(80);
    d.cur = Some(84);
    for (w, h) in [
        (900.0, 600.0),
        (396.0, 700.0),
        (300.0, 260.0),
        (1500.0, 240.0),
    ] {
        for scale in [1.0, 1.5] {
            let mut p = Pop::bank(1, d.clone(), 700.0, 30.0);
            let mut text = TextCache::new(Box::new(Fixed));
            p.layout(&Theme::dark(scale), &mut text, w, h);
            let b = bank(&p);
            let c = b.card;
            assert!(c.x >= 0.0 && c.right() <= w && c.y >= 0.0 && c.bottom() <= h);
            assert!(b.field_r.w >= 60.0 && b.field_r.right() <= b.close_r.x);
            let r = name_r(&p, "Supersaw");
            assert!(
                r.y >= b.list.y && r.bottom() <= b.list.bottom(),
                "{w} x {h} : {r:?} dans {:?}",
                b.list
            );
            for r in &b.side {
                assert!(r.0.bottom() <= b.list.bottom() + 0.5);
            }
        }
    }
}
