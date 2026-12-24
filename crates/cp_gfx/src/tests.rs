//! Des verites geometriques, pas des comptes d'appels.

use super::*;
use crate::text::{Font, TextCache, tests::Boxes};

fn alpha_sum(s: &Surface, r: IRect) -> f64 {
    let mut t = 0.0;
    for y in r.y..r.bottom() {
        for x in r.x..r.right() {
            t += (s.get(x, y) >> 24) as f64 / 255.0;
        }
    }
    t
}

#[test]
fn le_decoupage_est_au_pixel_pour_toutes_les_primitives() {
    let mut s = Surface::new(60, 60);
    let mut k = Scratch::default();
    {
        let mut cv = Canvas::new(&mut s, &mut k);
        cv.push_clip(20.0, 20.0, 20.0, 20.0);
        cv.fill_rect(0.0, 0.0, 60.0, 60.0, rgb(255, 0, 0));
        cv.fill_circle(30.0, 30.0, 40.0, rgb(0, 255, 0));
        cv.line(0.0, 0.0, 60.0, 60.0, 5.0, rgb(0, 0, 255));
        cv.fill_round_rect(-10.0, -10.0, 80.0, 80.0, 12.0, rgb(9, 9, 9));
        let img = Surface {
            w: 60,
            h: 60,
            px: vec![rgb(1, 2, 3).premul(); 3600],
        };
        cv.draw_image(&img, 0.0, 0.0, 1.0);
        cv.draw_mask(&[255; 3600], 60, 60, 0, 0, rgb(4, 5, 6));
        cv.pop_clip();
    }
    for y in 0..60 {
        for x in 0..60 {
            let inside = (20..40).contains(&x) && (20..40).contains(&y);
            assert_eq!(s.get(x, y) != 0, inside, "pixel {x},{y}");
        }
    }
}

#[test]
fn un_polygone_convexe_depose_son_aire_et_se_coupe_sans_couture() {
    // Un triangle penche, a sommets fractionnaires : son aire, a 1 % pres.
    let tri = [pt(10.3, 50.7), pt(70.9, 44.2), pt(31.6, 3.4)];
    let area = 0.5
        * ((tri[1].x - tri[0].x) * (tri[2].y - tri[0].y)
            - (tri[2].x - tri[0].x) * (tri[1].y - tri[0].y))
            .abs();
    let mut s = Surface::new(80, 60);
    let mut k = Scratch::default();
    Canvas::new(&mut s, &mut k).fill_convex(&tri, rgb(255, 255, 255));
    let got = alpha_sum(&s, IRect::new(0, 0, 80, 60));
    assert!(
        (got - f64::from(area)).abs() < f64::from(area) * 0.01,
        "{got} pour {area}"
    );
    // Proche du chemin exact, pixel par pixel.
    let mut e = Surface::new(80, 60);
    let mut p = Path::new();
    p.move_to(tri[0].x, tri[0].y);
    p.line_to(tri[1].x, tri[1].y);
    p.line_to(tri[2].x, tri[2].y);
    p.close();
    Canvas::new(&mut e, &mut k).fill_path(&p, rgb(255, 255, 255));
    for (a, b) in s.px.iter().zip(&e.px) {
        assert!(
            ((a >> 24) as i32 - (b >> 24) as i32).abs() <= 40,
            "{a:08x} {b:08x}"
        );
    }
    // Dessine par morceaux (les zones d'une image partielle) : les memes
    // pixels qu'en entier.
    let mut parts = Surface::new(80, 60);
    for (x, y, w, h) in [(0, 0, 37, 60), (37, 0, 43, 23), (37, 23, 43, 37)] {
        let mut cv = Canvas::new(&mut parts, &mut k);
        cv.push_clip(x as f32, y as f32, w as f32, h as f32);
        cv.fill_convex(&tri, rgb(255, 255, 255));
        cv.pop_clip();
    }
    assert_eq!(parts.px, s.px);
    // L'origine deplace le polygone.
    let mut o = Surface::new(80, 60);
    {
        let mut cv = Canvas::new(&mut o, &mut k);
        cv.push_origin(5.0, 0.0);
        cv.fill_convex(
            &[pt(0.0, 0.0), pt(10.0, 0.0), pt(10.0, 10.0), pt(0.0, 10.0)],
            rgb(9, 9, 9),
        );
        cv.pop_origin();
    }
    assert_eq!(o.get(4, 5) >> 24, 0);
    assert_eq!(o.get(5, 5) >> 24, 255);
    assert_eq!(o.get(14, 9) >> 24, 255);
    assert_eq!(o.get(15, 5) >> 24, 0);
    // Un triangle aux bords raides (une ligne du milieu par ligne de
    // pixels) : son aire, et proche du chemin exact.
    let steep = [pt(20.2, 5.5), pt(35.7, 55.1), pt(8.9, 41.3)];
    let area = 0.5
        * ((steep[1].x - steep[0].x) * (steep[2].y - steep[0].y)
            - (steep[2].x - steep[0].x) * (steep[1].y - steep[0].y))
            .abs();
    let mut s = Surface::new(80, 60);
    Canvas::new(&mut s, &mut k).fill_convex(&steep, rgb(255, 255, 255));
    let got = alpha_sum(&s, IRect::new(0, 0, 80, 60));
    assert!(
        (got - f64::from(area)).abs() < f64::from(area) * 0.01,
        "{got} pour {area}"
    );
    let mut p = Path::new();
    p.move_to(steep[0].x, steep[0].y);
    p.line_to(steep[1].x, steep[1].y);
    p.line_to(steep[2].x, steep[2].y);
    p.close();
    let mut e = Surface::new(80, 60);
    Canvas::new(&mut e, &mut k).fill_path(&p, rgb(255, 255, 255));
    for (a, b) in s.px.iter().zip(&e.px) {
        assert!(
            ((a >> 24) as i32 - (b >> 24) as i32).abs() <= 40,
            "{a:08x} {b:08x}"
        );
    }
}

#[test]
fn un_rectangle_fractionnaire_depose_son_aire() {
    let mut s = Surface::new(40, 40);
    let mut k = Scratch::default();
    {
        let mut cv = Canvas::new(&mut s, &mut k);
        cv.fill_rect(3.25, 4.5, 10.5, 7.75, rgb(255, 255, 255));
    }
    let a = alpha_sum(&s, IRect::new(0, 0, 40, 40));
    assert!((a - 10.5 * 7.75).abs() < 0.05, "{a}");
}

#[test]
fn un_disque_rempli_vaut_pi_r_carre_en_pixels() {
    let mut s = Surface::new(80, 80);
    let mut k = Scratch::default();
    {
        let mut cv = Canvas::new(&mut s, &mut k);
        cv.fill_circle(40.3, 39.6, 25.0, rgb(255, 255, 255));
    }
    let a = alpha_sum(&s, IRect::new(0, 0, 80, 80));
    let want = std::f64::consts::PI * 625.0;
    assert!((a - want).abs() / want < 3e-3, "{a} contre {want}");
}

#[test]
fn l_origine_deplace_tout() {
    let mut a = Surface::new(50, 50);
    let mut b = Surface::new(50, 50);
    let mut k = Scratch::default();
    {
        let mut cv = Canvas::new(&mut a, &mut k);
        cv.fill_round_rect(12.0, 13.0, 20.0, 15.0, 4.0, rgb(200, 100, 50));
    }
    {
        let mut cv = Canvas::new(&mut b, &mut k);
        cv.push_origin(10.0, 10.0);
        cv.fill_round_rect(2.0, 3.0, 20.0, 15.0, 4.0, rgb(200, 100, 50));
        cv.pop_origin();
    }
    assert_eq!(a.px, b.px);
}

#[test]
fn un_rectangle_arrondi_a_l_aire_attendue() {
    let mut s = Surface::new(100, 100);
    let mut k = Scratch::default();
    {
        let mut cv = Canvas::new(&mut s, &mut k);
        cv.fill_round_rect(10.0, 10.0, 60.0, 40.0, 8.0, rgb(255, 255, 255));
    }
    let a = alpha_sum(&s, IRect::new(0, 0, 100, 100));
    let want = 60.0 * 40.0 - (4.0 - std::f64::consts::PI) * 64.0;
    assert!((a - want).abs() / want < 2e-3, "{a} contre {want}");
}

/// Une planche de tout ce que le moteur sait faire, ecrite en PNG pour etre
/// REGARDEE (`%TEMP%\cp_gfx_planche.png`).
#[test]
fn planche() {
    let (w, h) = (640, 360);
    let mut s = Surface::new(w, h);
    let mut k = Scratch::default();
    let mut t = TextCache::new(Box::new(Boxes));
    {
        let mut cv = Canvas::new(&mut s, &mut k);
        cv.clear(hex(0x1C1C20));
        // Des rectangles arrondis de toutes tailles, a des positions
        // fractionnaires.
        for i in 0..8 {
            let x = 20.0 + i as f32 * 74.3;
            cv.fill_round_rect(x, 20.0, 64.0, 40.0, i as f32 * 3.0, hex(0x3A6EA5));
            cv.stroke_round_rect(x, 70.0, 64.0, 40.0, i as f32 * 3.0, 1.5, hex(0xE0E0E8));
        }
        // Disques et anneaux.
        for i in 0..8 {
            let x = 52.0 + i as f32 * 74.3;
            cv.fill_circle(x, 150.0, 4.0 + i as f32 * 3.0, hex(0xD08040));
            cv.stroke_circle(x, 215.0, 26.0, 1.0 + i as f32, hex(0x60C080));
        }
        // Traits a tous les angles.
        for i in 0..24 {
            let a = i as f32 / 24.0 * std::f32::consts::TAU;
            cv.line(
                110.0,
                300.0,
                110.0 + 50.0 * a.cos(),
                300.0 + 50.0 * a.sin(),
                1.0 + (i % 4) as f32 * 0.75,
                hex(0xC8C8D0),
            );
        }
        // Une courbe de Bezier epaisse et une forme de forme d'onde.
        let mut p = Path::new();
        p.move_to(200.0, 330.0)
            .cubic_to(240.0, 240.0, 300.0, 380.0, 340.0, 260.0);
        cv.stroke_path(&p, 3.0, hex(0xF0C040));
        for x in 0..250 {
            let v = ((x as f32 * 0.21).sin() * (x as f32 * 0.013).cos()) * 40.0;
            cv.fill_rect(
                370.0 + x as f32,
                300.0 - v.abs(),
                1.0,
                2.0 * v.abs() + 1.0,
                hex(0x5AA0E0),
            );
        }
        // Degrades.
        cv.fill_rect(
            200.0,
            130.0,
            150.0,
            40.0,
            Paint::Linear {
                x0: 200.0,
                y0: 0.0,
                x1: 350.0,
                y1: 0.0,
                c0: hex(0x202040),
                c1: hex(0xE06080),
            },
        );
        // Transparence et decoupage.
        cv.push_clip(400.0, 130.0, 100.0, 60.0);
        cv.fill_circle(430.0, 160.0, 40.0, rgba(255, 0, 0, 128));
        cv.fill_circle(470.0, 160.0, 40.0, rgba(0, 0, 255, 128));
        cv.pop_clip();
        t.draw(
            &mut cv,
            Font::new(0, 14, 400),
            520.0,
            160.0,
            "Ab c",
            hex(0xFFFFFF),
        );
    }
    let path = std::env::temp_dir().join("cp_gfx_planche.png");
    std::fs::write(&path, png::encode(&s)).unwrap();
}

#[test]
fn seules_les_bandes_changees_partent_a_l_ecran() {
    let (w, h) = (4usize, 10usize);
    let mut shown = vec![0u32; w * h];
    let mut now = shown.clone();
    assert!(changed_bands(&now, &mut shown, w, 0, h, 2).is_empty());
    now[w + 1] = 7; // ligne 1
    now[2 * w] = 7; // ligne 2
    now[7 * w + 3] = 9; // ligne 7
    let b = changed_bands(&now, &mut shown, w, 0, h, 2);
    assert_eq!(b, vec![(1, 3), (7, 8)]);
    assert_eq!(shown, now, "l'ecran retenu suit");
    // Deux bandes proches se fondent.
    now[4 * w] = 1;
    now[6 * w] = 1;
    assert_eq!(changed_bands(&now, &mut shown, w, 0, h, 3), vec![(4, 7)]);
    // La derniere ligne.
    now[9 * w] = 5;
    assert_eq!(changed_bands(&now, &mut shown, w, 0, h, 2), vec![(9, 10)]);
}

/// L'ancien calcul d'un rectangle fractionnaire : la couverture de chaque
/// pixel, sans chemin rapide. Le rectangle rapide doit rendre les memes
/// pixels, au bit pres.
fn rect_reference(s: &mut Surface, x0: f32, y0: f32, x1: f32, y1: f32, paint: Paint) {
    let cov1 = |a: f32, b: f32, i: i32| -> f32 {
        let lo = a.max(i as f32);
        let hi = b.min(i as f32 + 1.0);
        (hi - lo).clamp(0.0, 1.0)
    };
    let ix0 = (x0.floor() as i32).max(0);
    let iy0 = (y0.floor() as i32).max(0);
    let ix1 = (x1.ceil() as i32).min(s.w);
    let iy1 = (y1.ceil() as i32).min(s.h);
    for py in iy0..iy1 {
        let cy = cov1(y0, y1, py);
        for px in ix0..ix1 {
            let cov = (cov1(x0, x1, px) * cy * 255.0 + 0.5) as u32;
            if cov == 0 {
                continue;
            }
            let src = paint.at(px, py, 0.0, 0.0);
            let i = (py * s.w + px) as usize;
            s.px[i] = color::over(s.px[i], src, cov);
        }
    }
}

#[test]
fn le_rectangle_rapide_rend_les_pixels_de_l_ancien_calcul() {
    let mut seed = 12345u32;
    let mut rnd = move || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as f32 / (1u32 << 24) as f32
    };
    let paints = [
        Paint::Solid(rgb(200, 30, 90)),
        Paint::Solid(rgb(20, 130, 250).fade(0.4)),
        Paint::Linear {
            x0: 0.0,
            y0: 0.0,
            x1: 80.0,
            y1: 40.0,
            c0: rgb(255, 255, 0),
            c1: rgb(0, 0, 255).fade(0.5),
        },
    ];
    for k in 0..600 {
        let paint = paints[k % 3];
        let (x, y) = (rnd() * 90.0 - 10.0, rnd() * 70.0 - 10.0);
        let (w, h) = (rnd() * 60.0, rnd() * 40.0);
        let mut a = Surface::new(80, 60);
        for (i, p) in a.px.iter_mut().enumerate() {
            *p = rgb((i % 251) as u8, (i % 7 * 30) as u8, 90).premul();
        }
        let mut b = a.clone();
        {
            let mut sk = Scratch::default();
            let mut cv = Canvas::new(&mut a, &mut sk);
            cv.fill_rect(x, y, w, h, paint);
        }
        if w > 0.0 && h > 0.0 {
            rect_reference(&mut b, x, y, x + w, y + h, paint);
        }
        assert!(a.px == b.px, "rectangle {x} {y} {w} {h} peinture {}", k % 3);
    }
}

type Draw = Box<dyn Fn(&mut Canvas<'_>)>;

/// Ce que coutent les chemins d'une interface (boutons, anneaux, puits,
/// courbes). Mesure ; `--ignored --nocapture`.
#[test]
#[ignore]
fn le_cout_des_chemins() {
    let mut s = Surface::new(400, 300);
    let mut k = Scratch::default();
    let n = 2000;
    let mut wave = Path::new();
    for i in 0..=48 {
        let t = i as f32 / 48.0;
        let (x, y) = (20.0 + 200.0 * t, 100.0 + 30.0 * (t * 12.0).sin());
        if i == 0 {
            wave.move_to(x, y);
        } else {
            wave.line_to(x, y);
        }
    }
    let mut arc = Path::new();
    for i in 0..=40 {
        let a = 2.4 + 4.6 * i as f32 / 40.0;
        let (x, y) = (100.0 + 16.0 * a.cos(), 100.0 + 16.0 * a.sin());
        if i == 0 {
            arc.move_to(x, y);
        } else {
            arc.line_to(x, y);
        }
    }
    let cases: Vec<(&str, Draw)> = vec![
        (
            "disque r18",
            Box::new(|cv| cv.fill_circle(100.3, 100.2, 18.0, rgb(200, 100, 50))),
        ),
        (
            "anneau r18 t3",
            Box::new(|cv| cv.stroke_circle(100.3, 100.2, 18.0, 3.0, rgb(200, 100, 50))),
        ),
        (
            "puits 100x24",
            Box::new(|cv| cv.fill_round_rect(50.0, 50.0, 100.0, 24.0, 7.0, rgb(40, 40, 40))),
        ),
        (
            "contour 100x24",
            Box::new(|cv| cv.stroke_round_rect(50.0, 50.0, 100.0, 24.0, 7.0, 1.0, rgb(90, 90, 90))),
        ),
        (
            "courbe 48 pas",
            Box::new(move |cv| cv.stroke_path(&wave, 1.5, rgb(250, 200, 0))),
        ),
        (
            "arc r16 w3",
            Box::new(move |cv| cv.stroke_path(&arc, 3.0, rgb(250, 200, 0))),
        ),
    ];
    for (name, f) in &cases {
        let t0 = std::time::Instant::now();
        for _ in 0..n {
            let mut cv = Canvas::new(&mut s, &mut k);
            f(&mut cv);
        }
        let us = t0.elapsed().as_secs_f64() * 1e6 / n as f64;
        eprintln!("{name:>16} {us:7.2} us");
    }
}

/// L'aire vraie d'un trait (l'union des capsules de rayon `r` autour des
/// segments), par 16 x 16 echantillons par pixel.
fn stroke_area_ref(segs: &[(Pt, Pt)], r: f32, w: i32, h: i32) -> f64 {
    let mut n = 0u64;
    for py in 0..h * 16 {
        for px in 0..w * 16 {
            let (x, y) = ((px as f32 + 0.5) / 16.0, (py as f32 + 0.5) / 16.0);
            let near = segs.iter().any(|&(a, b)| {
                let (vx, vy) = (b.x - a.x, b.y - a.y);
                let t = (((x - a.x) * vx + (y - a.y) * vy) / (vx * vx + vy * vy)).clamp(0.0, 1.0);
                (x - a.x - t * vx).hypot(y - a.y - t * vy) < r
            });
            n += near as u64;
        }
    }
    n as f64 / 256.0
}

#[test]
fn un_trait_couvre_son_aire_vraie_meme_dans_ses_jointures() {
    // Un trait oblique, puis un zigzag aux jointures aigues (l'ancien trait
    // additionnait les bords des morceaux qui s'y recouvrent : trop gras).
    let cases: Vec<(Vec<Pt>, f32)> = vec![
        (vec![pt(10.0, 12.0), pt(70.0, 47.0)], 2.0),
        (
            vec![
                pt(8.0, 40.0),
                pt(20.0, 10.0),
                pt(32.0, 40.0),
                pt(44.0, 12.0),
                pt(70.0, 30.0),
            ],
            3.0,
        ),
        (vec![pt(10.0, 30.0), pt(40.0, 28.0), pt(12.0, 26.0)], 4.0),
        // L'arc d'un bouton : 40 pas, autant de jointures.
        (
            (0..=40)
                .map(|i| {
                    let a = 2.4 + 4.6 * i as f32 / 40.0;
                    pt(40.0 + 16.0 * a.cos(), 30.0 + 16.0 * a.sin())
                })
                .collect(),
            3.0,
        ),
    ];
    for (pts, w) in cases {
        let mut s = Surface::new(80, 60);
        let mut k = Scratch::default();
        let mut p = Path::new();
        p.move_to(pts[0].x, pts[0].y);
        for q in &pts[1..] {
            p.line_to(q.x, q.y);
        }
        Canvas::new(&mut s, &mut k).stroke_path(&p, w, rgb(255, 255, 255));
        let got = alpha_sum(&s, IRect::new(0, 0, 80, 60));
        let segs: Vec<(Pt, Pt)> = pts.windows(2).map(|q| (q[0], q[1])).collect();
        let want = stroke_area_ref(&segs, w * 0.5, 80, 60);
        assert!(
            (got - want).abs() < 0.015 * want,
            "{} points, largeur {w} : {got:.2} pour {want:.2}",
            pts.len()
        );
    }
}

/// Les coins en cache rendent ce que rend le chemin general (a un 255e pres :
/// la meme courbe, tramee ailleurs, arrondit autrement).
#[test]
fn les_coins_en_cache_rendent_le_rectangle_arrondi() {
    let mut seed = 777u32;
    let mut rnd = move || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as f32 / (1u32 << 24) as f32
    };
    let mut fast_hits = 0;
    for k in 0..400 {
        let (x, y) = ((rnd() * 60.0).floor() - 10.0, (rnd() * 40.0).floor() - 10.0);
        let (w, h) = ((rnd() * 70.0).floor() + 4.0, (rnd() * 50.0).floor() + 4.0);
        let r = [3.0, 6.0, 7.0, 7.5, 9.0, 12.0][k % 6];
        let t = [0.0, 1.0, 1.5, 2.0][k / 6 % 4];
        let c = if k % 2 == 0 {
            rgb(220, 120, 40)
        } else {
            rgb(40, 200, 250).fade(0.45)
        };
        let mut a = Surface::new(90, 70);
        for (i, p) in a.px.iter_mut().enumerate() {
            *p = rgb((i % 13 * 19) as u8, 60, (i % 7 * 33) as u8).premul();
        }
        let mut b = a.clone();
        let (mut ka, mut kb) = (Scratch::default(), Scratch::default());
        {
            let mut cv = Canvas::new(&mut a, &mut ka);
            if t > 0.0 {
                cv.stroke_round_rect(x, y, w, h, r, t, c);
            } else {
                cv.fill_round_rect(x, y, w, h, r, c);
            }
            fast_hits += (!cv.k.corners.is_empty()) as i32;
        }
        {
            let mut cv = Canvas::new(&mut b, &mut kb);
            if t > 0.0 {
                cv.stroke_round_rect_path(x, y, w, h, r, t, c);
            } else {
                cv.fill_round_rect_path(x, y, w, h, r, Paint::Solid(c));
            }
        }
        for (i, (pa, pb)) in a.px.iter().zip(&b.px).enumerate() {
            for sh in [0, 8, 16, 24] {
                let (u, v) = ((pa >> sh) & 255, (pb >> sh) & 255);
                assert!(
                    u.abs_diff(v) <= 1,
                    "rect {x} {y} {w} {h} r {r} t {t} : pixel {} {}",
                    i % 90,
                    i / 90
                );
            }
        }
    }
    // Le chemin rapide a bien servi.
    assert!(fast_hits > 150, "{fast_hits}");
}

#[test]
fn les_pixels_d_un_dessin_restent_dans_le_decoupage() {
    let mut s = Surface::new(20, 10);
    let mut k = Scratch::default();
    let mut cv = Canvas::new(&mut s, &mut k);
    cv.push_origin(4.0, 2.0);
    cv.push_clip(1.0, 1.0, 6.0, 4.0);
    {
        let mut p = cv.pixels();
        assert_eq!(p.bounds(), IRect::new(1, 1, 6, 4));
        assert!(p.row(0, 20, 0).is_none());
        assert!(p.row(7, 20, 2).is_none());
        for y in -5..20 {
            if let Some((x, row)) = p.row(-10, 30, y) {
                assert_eq!((x, row.len()), (1, 6));
                row.fill(rgb(255, 0, 0).premul());
            }
        }
    }
    cv.pop_clip();
    cv.pop_origin();
    let red = rgb(255, 0, 0).premul();
    for y in 0..10 {
        for x in 0..20 {
            let inside = (5..11).contains(&x) && (3..7).contains(&y);
            assert_eq!(s.get(x, y), if inside { red } else { 0 }, "{x},{y}");
        }
    }
}
