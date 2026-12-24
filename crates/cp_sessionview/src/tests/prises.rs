//! Les prises a l'ecran, a la largeur ou la Session vit (396) : les deux
//! pastilles In et Rec, le compte a rebours, « 3/16 ». Les planches
//! `cp_session_prise_*.png`.

use super::sidechain::{bench, world};
use super::*;

const FPB: f64 = 24000.0;

/// La maquette, la quatrieme piste armee.
fn armed(e: &mut Null) -> (Session, Vec<Strip>) {
    let (mut s, st) = world(e);
    s.cols[3].track.armed = true;
    s.cols[2].track.armed = true;
    (s, st)
}

#[test]
fn les_planches_d_une_prise() {
    let mut e = Null { now: 0 };
    let (mut s, st) = armed(&mut e);
    (s.in_bars, s.rec_bars) = (4, 16);
    let mut b = bench(396, 760);
    let mut v = View::new();
    // Quatre mesures d'attente, dans une case vide et par-dessus un clip ;
    // un clip attend a cote.
    e.now = 60_000;
    s.record(&mut e, 3, 4);
    s.record(&mut e, 2, 0);
    s.click(&mut e, 1, 1);
    let start = s.cols[3].run.rec.as_ref().unwrap().start_f;
    let shot = |b: &mut Bench, s: &mut Session, e: &mut Null, beats: f64, name: &str| {
        let now = start + (beats * FPB) as i64;
        e.now = now;
        s.tick(e);
        let mut v = View::new();
        b.shot(&mut v, s, &st, now, name);
    };
    b.shot(&mut v, &s, &st, e.now, "prise_1_attend");
    shot(&mut b, &mut s, &mut e, -2.5, "prise_2_dernier_temps");
    shot(&mut b, &mut s, &mut e, 9.0, "prise_3_en_cours");
    // Sans longueur, la mesure 5 ; la barre dit Free.
    let mut e = Null { now: 0 };
    let (mut s, st) = armed(&mut e);
    s.rec_bars = 0;
    s.record(&mut e, 2, 4);
    let start = s.cols[2].run.rec.as_ref().unwrap().start_f;
    e.now = start + (17.5 * FPB) as i64;
    s.tick(&mut e);
    b.shot(&mut v, &s, &st, e.now, "prise_4_free");
}

/// A 396 pixels, les deux reglages tiennent dans la barre, cote a cote,
/// dans l'ordre ou une prise les vit.
#[test]
fn in_et_rec_tiennent_sur_le_cote() {
    let mut e = Null { now: 0 };
    let (mut s, st) = armed(&mut e);
    let th = Theme::dark(1.0);
    for (n, m) in [(0, 1), (4, 32), (2, 0)] {
        (s.in_bars, s.rec_bars) = (n, m);
        let mut v = View::new();
        v.set_strips(&st);
        v.size = (396.0, 900.0);
        let l = v.layout(&th, 396.0, 900.0);
        let on = v.tools(&s, &l);
        let at = |t: Tool| on.iter().find(|o| o.0 == t).copied().unwrap();
        let (a, b) = (at(Tool::In), at(Tool::Rec));
        assert!(a.1 + a.2 < b.1, "{on:?}");
        assert!(b.1 - a.1 - a.2 < 8.0, "voisines");
        assert!(v.tools_off(&s, &th).iter().all(|t| *t != Tool::Clock));
    }
}

#[test]
fn les_pastilles_ouvrent_leurs_menus_et_disent_la_verite() {
    let mut e = Null { now: 0 };
    let (mut s, st) = armed(&mut e);
    let mut b = bench(396, 760);
    let mut v = View::new();
    b.draw(&mut v, &s, &st, 0);
    let th = b.th.clone();
    let (x, y) = center(&v, &s, &th, Hit::Tool(Tool::In));
    let m = Mods::default();
    assert!(matches!(
        v.event(&s, &st, &th, &down(x, y, Button::Left, m)),
        Some(Act::InMenu { .. })
    ));
    assert!(matches!(
        v.event(&s, &st, &th, &down(x, y, Button::Right, m)),
        Some(Act::InMenu { .. })
    ));
    let tip = |s: &Session, t: Tool| v.label(s, &st, Hit::Tool(t)).unwrap();
    assert!(tip(&s, Tool::In).contains("next bar"));
    assert!(tip(&s, Tool::Rec).contains("lasts 1 bar,"));
    (s.in_bars, s.rec_bars) = (2, 0);
    assert!(tip(&s, Tool::In).contains("2 bars counted in (click)"));
    assert!(tip(&s, Tool::Rec).contains("until you click it again"));
    s.click = false;
    assert!(!tip(&s, Tool::In).contains("click"));
}
