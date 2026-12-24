//! La vue qui suit la lecture : la page tourne, jamais au-dela de ce qui
//! boucle ; « Show the loop ».

use super::*;

/// Fait passer la tete de `a` a `b`, comme a l'ecran ; rend les places de la
/// vue (chacune une fois), et verifie que la tete s'y voit.
fn play(e: &mut Ed, a: f64, b: f64) -> Vec<f64> {
    let mut v = vec![e.scroll];
    let n = ((b - a) / 0.02) as usize;
    for i in 0..=n {
        let p = a + (b - a) * i as f64 / n as f64;
        e.set_playhead(Some(p), true);
        assert!(p >= e.scroll - 1e-6 && p <= e.scroll + e.view_qn() + 1e-6);
        if v.last() != Some(&e.scroll) {
            v.push(e.scroll);
        }
    }
    v
}

/// Un clip de `len` noires, `view` noires a l'ecran.
fn seen(b: &mut Bench, mut e: Ed, view: f64) -> Ed {
    e.fit();
    b.draw(&mut e);
    e.zoom *= (e.view_qn() / view) as f32;
    e.scroll = e.span().unwrap().0;
    b.draw(&mut e);
    assert!((e.view_qn() - view).abs() < 0.01);
    e
}

fn case(len: f64, brace: (f64, f64)) -> Ed {
    let mut e = Ed::new();
    e.info = Some(cell_info());
    let notes =
        (0..len as i32 * 2).map(|i| (i as f64 * 0.5, 0.25, 60 + i % 5, 0, 100, false, false));
    e.open_midi(
        Midi {
            roll: Roll::from_notes(notes),
            item: "cell:{B}:0".into(),
            qn1: len,
            cell: true,
            loop_a: brace.0,
            loop_b: brace.1,
            ..Midi::default()
        },
        true,
    );
    e
}

#[test]
fn la_page_s_arrete_a_la_fin_de_la_boucle() {
    let mut b = Bench::new(1200, 400);
    // Une boucle plus longue que la vue : des pages, la derniere finit avec
    // la boucle, et la tete qui revient ramene le debut.
    for mut e in [seen(&mut b, case(16.0, (0.0, 0.0)), 5.0), {
        let mut e = seen(&mut b, riff(), 5.0);
        e.playhead = None;
        e
    }] {
        let (a, z) = e.span().unwrap();
        for _ in 0..3 {
            let pages = play(&mut e, a, z);
            assert!(pages.len() >= 4, "{pages:?}");
            for s in &pages {
                assert!(s + e.view_qn() <= z + 5.0 * 0.03 + 1e-6, "{pages:?}");
            }
            // Toujours en avant pendant une passe.
            assert!(pages[1..].windows(2).all(|w| w[1] > w[0]), "{pages:?}");
        }
    }
}

#[test]
fn une_boucle_qui_tient_ne_bouge_plus() {
    let mut b = Bench::new(1200, 400);
    let mut e = seen(&mut b, case(4.0, (0.0, 0.0)), 6.0);
    // La vue etait trop loin a droite : elle montre la boucle entiere, une
    // fois pour toutes.
    e.scroll = 2.5;
    e.set_playhead(Some(3.0), true);
    let s = e.scroll;
    assert!(s <= 0.0 + 1e-9);
    for _ in 0..3 {
        assert_eq!(play(&mut e, 0.0, 4.0), [s]);
    }
    // Tout le clip a l'ecran : la vue du cadrage ne bouge pas non plus.
    let mut e = case(16.0, (0.0, 0.0));
    b.draw(&mut e);
    let s = e.scroll;
    assert_eq!(play(&mut e, 0.0, 16.0), [s]);
}

#[test]
fn l_accolade_se_suit_et_se_cadre() {
    let mut b = Bench::new(1200, 400);
    let mut e = seen(&mut b, case(16.0, (4.0, 8.0)), 5.0);
    // La premiere passe part du debut du clip, puis l'accolade tourne sans
    // que la vue bouge.
    play(&mut e, 0.0, 8.0);
    let s = e.scroll;
    assert!(s <= 4.0 && s + e.view_qn() >= 8.0);
    assert_eq!(play(&mut e, 4.0, 8.0), [s]);
    // « Show the loop » : elle remplit la largeur ; Home remontre tout.
    let shift = Mods {
        shift: true,
        ..m0()
    };
    key(&mut e, vk::HOME, shift);
    b.draw(&mut e);
    assert!(e.scroll < 4.0 && e.scroll > 3.7);
    assert!((e.view_qn() - 4.0 * 1.06).abs() < 0.01);
    let s = e.scroll;
    assert_eq!(play(&mut e, 4.0, 8.0), [s]);
    key(&mut e, vk::HOME, m0());
    b.draw(&mut e);
    assert!(e.scroll < 1e-9 && e.view_qn() > 16.0);
    eye(&mut e, "Show the loop");
    b.draw(&mut e);
    assert!((e.view_qn() - 4.0 * 1.06).abs() < 0.01);
}

#[test]
fn la_boucle_de_reaper_sur_un_item() {
    let mut b = Bench::new(1200, 400);
    let mut e = riff();
    b.draw(&mut e);
    assert_eq!(e.loop_of(None), Some((16.0, 32.0)));
    // Une boucle a cheval sur la fin de l'item : sa part de l'item.
    e.repeat = Some((28.0, 40.0));
    assert_eq!(e.loop_of(None), Some((28.0, 32.0)));
    e.fit_loop();
    b.draw(&mut e);
    let s = e.scroll;
    assert_eq!(play(&mut e, 28.0, 32.0), [s]);
    // La tete sort de l'item : la vue reste sur lui.
    e.set_playhead(Some(39.0), true);
    assert_eq!(e.scroll, s);
    // Une boucle ailleurs ne compte pas.
    e.repeat = Some((0.0, 8.0));
    assert_eq!(e.loop_of(None), Some((16.0, 32.0)));
}

#[test]
fn une_prise_se_suit_au_dela_du_clip() {
    let mut b = Bench::new(1200, 400);
    let mut e = seen(&mut b, case(4.0, (0.0, 0.0)), 5.0);
    e.live = Some(Vec::new());
    assert!(play(&mut e, 0.0, 20.0).len() > 4);
}
