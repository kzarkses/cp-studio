//! Le menu rapide hors de REAPER : une fausse police a chasse fixe, des
//! gestes, le dessin dans une surface.

use std::time::Instant;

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
            advance: w as f32 + 1.0,
            mask: vec![255; (w * 2) as usize],
        })
    }
}

fn text() -> TextCache {
    TextCache::new(Box::new(Fixed))
}

fn m() -> Mods {
    Mods::default()
}

fn mv(x: f32, y: f32) -> Ev {
    Ev::Move { x, y, mods: m() }
}

fn down(x: f32, y: f32) -> Ev {
    Ev::Down {
        x,
        y,
        b: Button::Left,
        dbl: false,
        mods: m(),
    }
}

fn up(x: f32, y: f32) -> Ev {
    Ev::Up {
        x,
        y,
        b: Button::Left,
        mods: m(),
    }
}

fn key(k: u32) -> Ev {
    Ev::Key {
        vk: k,
        mods: m(),
        text: None,
    }
}

fn typed(p: &mut Pop, s: &str) {
    for c in s.chars() {
        p.event(&Ev::Char(c));
    }
}

const FAMS: [&str; 9] = [
    "Dynamics",
    "Filter & EQ",
    "Modulation",
    "Delay & Reverb",
    "Distortion & Lo-fi",
    "Pitch & Frequency",
    "Rhythm & Glitch",
    "Stereo & Utility",
    "Texture",
];

/// Un petit catalogue : six des notres, cinq tiers.
fn data() -> QuickData {
    let ours = |id: u32, name: &str, fam: u16| QuickItem {
        id,
        name: name.into(),
        tag: FAMS[fam as usize].into(),
        fmt: String::new(),
        glyph: Glyph::FAMILIES[fam as usize],
        ours: true,
        group: fam,
        vendor: 0,
        fav: false,
        hay: format!("{name} {}", FAMS[fam as usize]).to_lowercase(),
    };
    let third = |id: u32, name: &str, vendor: u16, ty: u16| {
        let v = ["Cockos", "FabFilter"][vendor as usize];
        let t = ["Instruments", "EQ", "Dynamics", "Delay & Reverb"][ty as usize];
        QuickItem {
            id,
            name: name.into(),
            tag: v.into(),
            fmt: "VST".into(),
            glyph: Glyph::Plug,
            ours: false,
            group: ty,
            vendor,
            fav: false,
            hay: format!("{name} {v} {t}").to_lowercase(),
        }
    };
    let items = vec![
        ours(1, "Compressor", 0),
        ours(2, "Gate", 0),
        ours(3, "Filter", 1),
        ours(4, "Chorus", 2),
        ours(5, "Delay", 3),
        ours(6, "Reverb", 3),
        third(11, "ReaSynth", 0, 0),
        third(12, "Pro-Q 3", 1, 1),
        third(13, "ReaEQ", 0, 1),
        third(14, "ReaComp", 0, 2),
        third(15, "ReaDelay", 0, 3),
    ];
    let mut d = QuickData {
        items,
        ours: FAMS
            .iter()
            .zip(Glyph::FAMILIES)
            .map(|(l, g)| QuickGroup {
                label: l.to_string(),
                glyph: g,
            })
            .collect(),
        types: ["Instruments", "EQ", "Dynamics", "Delay & Reverb"]
            .iter()
            .map(|l| QuickGroup {
                label: l.to_string(),
                glyph: Glyph::of_category(l),
            })
            .collect(),
        vendors: ["Cockos", "FabFilter"]
            .iter()
            .map(|l| QuickGroup {
                label: l.to_string(),
                glyph: Glyph::Plug,
            })
            .collect(),
        // Filter, Pro-Q 3, Compressor : le plus recent en tete.
        recent: vec![2, 7, 0],
        ours_first: true,
        by_vendor: false,
        size: None,
    };
    d.items[0].fav = true;
    d.items[7].fav = true;
    d
}

fn q(p: &Pop) -> &Quick {
    match &p.kind {
        Kind::Quick(q) => q,
        _ => panic!("pas un menu rapide"),
    }
}

/// Pose le popover sous un bouton d'une vue de 1000 x 700.
fn open(d: QuickData, t: &mut TextCache) -> Pop {
    let mut p = Pop::quick(7, d, 500.0, 60.0);
    p.layout(&Theme::dark(1.0), t, 1000.0, 700.0);
    p
}

fn relayout(p: &mut Pop, t: &mut TextCache) {
    p.layout(&Theme::dark(1.0), t, 1000.0, 700.0);
}

/// Le milieu de la ligne d'effet `k` (rang au clavier).
fn row_at(p: &Pop, k: usize) -> (f32, f32) {
    let q = q(p);
    let li = q.rows[k] as usize;
    let y = q.list_r.y + q.ys[li] - q.scroll + (q.ys[li + 1] - q.ys[li]) * 0.5;
    (q.list_r.x + q.list_r.w * 0.4, y)
}

/// Le milieu de la ligne du rail qui montre `k`.
fn rail_at(p: &Pop, k: Rail) -> (f32, f32) {
    let q = q(p);
    let i = q.rail.iter().position(|r| r.k == k).expect("ligne du rail");
    let r = q.rail_row_r(i);
    (r.x + r.w * 0.6, r.cy())
}

fn click(p: &mut Pop, (x, y): (f32, f32)) -> Option<Out> {
    p.event(&mv(x, y));
    let a = p.event(&down(x, y));
    let b = p.event(&up(x, y));
    a.or(b)
}

#[test]
fn recent_first_then_ours_then_third_party_then_favorites() {
    let mut t = text();
    let mut p = open(data(), &mut t);
    assert_eq!(
        p.quick_sections(),
        ["RECENT", "OURS", "THIRD-PARTY", "FAVORITES"]
    );
    let rows = p.quick_rows();
    assert_eq!(&rows[..3], ["Filter", "Pro-Q 3", "Compressor"]);
    // Nos effets famille par famille, puis les tiers par sorte.
    assert_eq!(
        &rows[3..9],
        ["Compressor", "Gate", "Filter", "Chorus", "Delay", "Reverb"]
    );
    assert_eq!(
        &rows[9..14],
        ["ReaSynth", "Pro-Q 3", "ReaEQ", "ReaComp", "ReaDelay"]
    );
    assert_eq!(&rows[14..], ["Compressor", "Pro-Q 3"]);
    // Le premier recent est choisi : Entree le pose.
    assert_eq!(p.quick_selected(), Some(3));
    assert!(p.wants_text(), "la recherche a le clavier des l'ouverture");
}

#[test]
fn ours_first_flips_the_order_and_is_given_back() {
    let mut t = text();
    let mut p = open(data(), &mut t);
    let fr = q(&p).first_r;
    let out = click(&mut p, (fr.x + fr.w * 0.5, fr.cy()));
    assert_eq!(out, Some(Out::Quick(QuickOut::OursFirst(false))));
    assert_eq!(p.quick_ours_first(), Some(false));
    assert_eq!(
        p.quick_sections(),
        ["RECENT", "THIRD-PARTY", "OURS", "FAVORITES"]
    );
    // L'appelant le rend tel qu'il l'a garde.
    let mut d = data();
    d.ours_first = false;
    let mut p2 = open(d, &mut t);
    assert_eq!(
        p2.quick_sections(),
        ["RECENT", "THIRD-PARTY", "OURS", "FAVORITES"]
    );
    assert!(!out.unwrap().closes());
}

#[test]
fn the_search_spans_every_section_and_its_rules() {
    let mut t = text();
    let mut p = open(data(), &mut t);
    typed(&mut p, "pro");
    assert_eq!(p.quick_rows(), ["Pro-Q 3", "Pro-Q 3", "Pro-Q 3"]);
    assert_eq!(p.quick_sections(), ["RECENT", "THIRD-PARTY", "FAVORITES"]);
    // Une famille, une sorte : nos dynamiques et celles des tiers.
    let mut p = open(data(), &mut t);
    typed(&mut p, "dynamics");
    assert_eq!(
        p.quick_rows(),
        ["Compressor", "Compressor", "Gate", "ReaComp", "Compressor"]
    );
    // Tous les mots, et « -mot » exclut.
    let mut p = open(data(), &mut t);
    typed(&mut p, "rea -eq");
    assert_eq!(p.quick_rows(), ["ReaSynth", "ReaComp", "ReaDelay"]);
    // Rien : « No match », Entree ne fait rien.
    let mut p = open(data(), &mut t);
    typed(&mut p, "zzz");
    assert!(p.quick_rows().is_empty());
    assert_eq!(p.event(&key(vk::RETURN)), None);
    // Le compte du pied : les effets differents trouves.
    let mut p = open(data(), &mut t);
    typed(&mut p, "pro");
    relayout(&mut p, &mut t);
    assert_eq!(q(&p).unique, 1);
}

#[test]
fn the_keyboard_walks_adds_and_closes() {
    let mut t = text();
    let mut p = open(data(), &mut t);
    p.event(&key(vk::DOWN));
    p.event(&key(vk::DOWN));
    assert_eq!(p.quick_selected(), Some(1), "Filter, Pro-Q 3, Compressor");
    assert_eq!(p.event(&key(vk::RETURN)), Some(Out::Pick(1)));
    for _ in 0..5 {
        p.event(&key(vk::UP));
    }
    assert_eq!(p.quick_selected(), Some(3), "le haut ne boucle pas");
    for _ in 0..50 {
        p.event(&key(vk::DOWN));
    }
    assert_eq!(p.quick_selected(), Some(12), "le bas non plus");
    // Echap efface la recherche, puis ferme.
    typed(&mut p, "gate");
    assert_eq!(p.quick_selected(), Some(2));
    assert_eq!(p.event(&key(vk::ESCAPE)), None);
    assert_eq!(p.quick_rows().len(), 16);
    assert_eq!(p.event(&key(vk::ESCAPE)), Some(Out::Closed));
}

#[test]
fn the_mouse_hovers_to_choose_and_clicks_to_add() {
    let mut t = text();
    let mut p = open(data(), &mut t);
    let at = row_at(&p, 5);
    p.event(&mv(at.0, at.1));
    assert_eq!(p.quick_selected(), Some(3), "Compressor, Gate, Filter");
    assert_eq!(click(&mut p, at), Some(Out::Pick(3)));
    // Un clic hors du popover ferme.
    assert_eq!(p.event(&down(2.0, 690.0)), Some(Out::Closed));
}

#[test]
fn a_star_toggles_a_favorite_without_closing() {
    let mut t = text();
    let mut p = open(data(), &mut t);
    // Gate (ligne 4) : favori, puis plus.
    let (_, y) = row_at(&p, 4);
    let star = (q(&p).row_right() - 13.0, y);
    assert_eq!(
        click(&mut p, star),
        Some(Out::Quick(QuickOut::Fav(2, true)))
    );
    let rows = p.quick_rows();
    assert_eq!(&rows[rows.len() - 3..], ["Compressor", "Gate", "Pro-Q 3"]);
    relayout(&mut p, &mut t);
    let (_, y) = row_at(&p, 4);
    assert_eq!(
        click(&mut p, (star.0, y)),
        Some(Out::Quick(QuickOut::Fav(2, false)))
    );
    let rows = p.quick_rows();
    assert_eq!(&rows[rows.len() - 2..], ["Compressor", "Pro-Q 3"]);
}

#[test]
fn the_rail_shows_one_section_or_one_family() {
    let mut t = text();
    let mut p = open(data(), &mut t);
    let at = rail_at(&p, Rail::Group(Sec::Ours, 3));
    assert_eq!(click(&mut p, at), None);
    assert_eq!(p.quick_rows(), ["Delay", "Reverb"]);
    relayout(&mut p, &mut t);
    let at = rail_at(&p, Rail::Sec(Sec::Fav));
    click(&mut p, at);
    assert_eq!(p.quick_rows(), ["Compressor", "Pro-Q 3"]);
    relayout(&mut p, &mut t);
    let at = rail_at(&p, Rail::All);
    click(&mut p, at);
    assert_eq!(p.quick_rows().len(), 16);
    // Taper revient a tout.
    relayout(&mut p, &mut t);
    let at = rail_at(&p, Rail::Sec(Sec::Recent));
    click(&mut p, at);
    assert_eq!(p.quick_rows().len(), 3);
    typed(&mut p, "del");
    assert_eq!(p.quick_sections(), ["OURS", "THIRD-PARTY"]);
    assert_eq!(p.quick_rows(), ["Delay", "Reverb", "ReaDelay"]);
}

#[test]
fn third_party_by_type_or_by_vendor() {
    let mut t = text();
    let mut p = open(data(), &mut t);
    // Deplier THIRD-PARTY (un clic le montre seul, et le deplie).
    let at = rail_at(&p, Rail::Sec(Sec::Third));
    click(&mut p, at);
    relayout(&mut p, &mut t);
    assert!(q(&p).rail.iter().any(|r| r.k == Rail::Seg));
    let i = q(&p).rail.iter().position(|r| r.k == Rail::Seg).unwrap();
    let (_, b) = q(&p).seg_rects(q(&p).rail_row_r(i));
    let out = click(&mut p, (b.x + b.w * 0.5, b.cy()));
    assert_eq!(out, Some(Out::Quick(QuickOut::ByVendor(true))));
    assert_eq!(
        p.quick_rows(),
        ["ReaSynth", "ReaEQ", "ReaComp", "ReaDelay", "Pro-Q 3"]
    );
    relayout(&mut p, &mut t);
    let at = rail_at(&p, Rail::Group(Sec::Third, 1));
    click(&mut p, at);
    assert_eq!(p.quick_rows(), ["Pro-Q 3"]);
}

#[test]
fn the_grip_resizes_and_the_view_bounds_it() {
    let mut t = text();
    let mut p = open(data(), &mut t);
    let g = q(&p).grip;
    let (x, y) = (g.x + g.w * 0.5, g.cy());
    p.event(&mv(x, y));
    assert_eq!(p.event(&down(x, y)), None);
    p.event(&mv(x + 80.0, y + 40.0));
    let out = p.event(&up(x + 80.0, y + 40.0));
    assert_eq!(out, Some(Out::Quick(QuickOut::Size(780.0, 514.0))));
    // La souris qui sort de la vue arrete le geste, la taille est rendue.
    relayout(&mut p, &mut t);
    let g = q(&p).grip;
    let (x, y) = (g.x + g.w * 0.5, g.cy());
    p.event(&mv(x, y));
    p.event(&down(x, y));
    p.event(&mv(x - 30.0, y));
    assert_eq!(
        p.event(&Ev::Leave),
        Some(Out::Quick(QuickOut::Size(750.0, 514.0)))
    );
    // Une vue etroite : le popover y tient tout entier.
    let mut p = Pop::quick(0, data(), 300.0, 20.0);
    p.layout(&Theme::dark(1.0), &mut t, 520.0, 330.0);
    let c = q(&p).card;
    assert!(c.x >= 0.0 && c.y >= 0.0 && c.right() <= 520.0 && c.bottom() <= 330.0);
    // Une vue basse (une Session ancree) : il y tient aussi.
    p.layout(&Theme::dark(1.0), &mut t, 900.0, 200.0);
    let c = q(&p).card;
    assert!(c.y >= 6.0 && c.bottom() <= 194.0, "{c:?}");
    // Sous le bouton quand il y a la place, la pointe vers lui.
    let p = open(data(), &mut t);
    assert!(q(&p).card.y > 60.0);
    assert_eq!(q(&p).notch, Some(500.0));
}

#[test]
fn every_state_draws_and_the_view_is_veiled() {
    let mut t = text();
    let th = Theme::dark(1.0);
    let mut icons = IconCache::default();
    let mut sc = Scratch::default();
    let mut p = open(data(), &mut t);
    let mut s = Surface::new(1000, 700);
    for step in 0..4 {
        match step {
            1 => typed(&mut p, "re"),
            2 => {
                p.event(&key(vk::ESCAPE));
                let at = rail_at(&p, Rail::Sec(Sec::Third));
                click(&mut p, at);
            }
            3 => typed(&mut p, "zzz"),
            _ => {}
        }
        p.layout(&th, &mut t, 1000.0, 700.0);
        let mut cv = Canvas::new(&mut s, &mut sc);
        cv.clear(cp_gfx::rgb(200, 200, 200));
        p.draw(&mut cv, &th, &mut t, &mut icons);
    }
    // Le voile assombrit la vue hors du popover.
    let px = s.get(5, 690) & 0xFF;
    assert!(px < 120, "voile : {px}");
}

#[test]
fn thousands_of_effects_open_and_scroll_at_once() {
    let mut d = data();
    let base = d.items.len();
    for k in 0..5000u32 {
        let name = format!("Plugin {k:04}");
        d.items.push(QuickItem {
            id: 100 + k,
            hay: format!("{} vendor{} eq", name.to_lowercase(), k % 40),
            name,
            tag: "Vendor".into(),
            fmt: "VST3".into(),
            glyph: Glyph::Plug,
            ours: false,
            group: (k % 4) as u16,
            vendor: 0,
            fav: k % 500 == 0,
        });
    }
    let mut t = text();
    let th = Theme::dark(1.0);
    let mut icons = IconCache::default();
    let mut sc = Scratch::default();
    let mut s = Surface::new(1000, 700);
    let t0 = Instant::now();
    let mut p = Pop::quick(0, d, 500.0, 60.0);
    for f in 0..60 {
        if f == 30 {
            typed(&mut p, "plugin 4");
        }
        p.event(&Ev::Wheel {
            x: 600.0,
            y: 300.0,
            dx: 0.0,
            dy: -3.0,
            mods: m(),
        });
        p.layout(&th, &mut t, 1000.0, 700.0);
        let mut cv = Canvas::new(&mut s, &mut sc);
        p.draw(&mut cv, &th, &mut t, &mut icons);
    }
    let ms = t0.elapsed().as_secs_f64() * 1000.0;
    assert!(ms < 3000.0, "60 images de 5000 effets en {ms:.0} ms");
    assert!(p.quick_rows().len() > base);
    // Les fleches suivent : la ligne choisie se voit.
    for _ in 0..40 {
        p.event(&key(vk::DOWN));
    }
    p.layout(&th, &mut t, 1000.0, 700.0);
    let qq = q(&p);
    let li = qq.rows[qq.sel] as usize;
    let y = qq.ys[li] - qq.scroll;
    assert!(y >= 0.0 && y + 26.0 <= qq.list_view_h() + 0.5, "{y}");
}

#[test]
fn a_match_is_found_without_case() {
    assert_eq!(find_ci("Pro-Q 3", "q 3"), Some((4, 7)));
    assert_eq!(find_ci("ReaEQ", "eq"), Some((3, 5)));
    assert_eq!(find_ci("Délai", "lai"), Some((3, 6)));
    assert_eq!(find_ci("ReaEQ", "x"), None);
    assert_eq!(Num::new(0).as_str(), "0");
    assert_eq!(Num::new(2080).as_str(), "2080");
    assert_eq!(Glyph::of_category("EQ"), Glyph::Eq);
    assert_eq!(Glyph::of_category("Synth"), Glyph::Instrument);
    assert_eq!(Glyph::of_category("Delay"), Glyph::Delay);
    assert_eq!(Glyph::of_category("Mastering"), Glyph::Plug);
}
