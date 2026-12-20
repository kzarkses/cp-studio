//! Les lettres de la plateforme contre ce qu'on sait de Chrome et des
//! polices de la machine (Segoe UI de Windows 10 et 11). Planches :
//! `%TEMP%\cp_text_board.png` (DirectWrite) et `cp_text_board_gdi.png`, la
//! page de test de l'audit refaite au pixel : `textaudit/chrome/test.html`,
//! a comparer a `chrome_1x_gray.png`.

use cp_gfx::text::{Align, Font, GlyphSource, TextCache};
use cp_gfx::{Canvas, Scratch, Surface, hex, png};

use super::*;

fn dw() -> SysGlyphs {
    let g = SysGlyphs::new(&["Segoe UI", "Consolas"]);
    assert_eq!(
        g.engine(),
        "DirectWrite",
        "DirectWrite manque sur cette machine"
    );
    g
}

fn ink(g: &cp_gfx::text::Glyph) -> f32 {
    g.mask.iter().map(|&v| v as f32 / 255.0).sum()
}

#[test]
fn la_demi_graisse_est_la_vraie_face() {
    // Le faux gras de GDI : 49 px ; la vraie demi-graisse : 41,4 px naturels,
    // moins le crenage GPOS (-0,13).
    let mut t = TextCache::new(Box::new(dw()));
    let w = t.measure(Font::new(0, 11, 600), "SOURCE");
    assert!((w - 41.277).abs() < 0.01, "SOURCE 11/600 : {w}");
    let w = t.measure(Font::new(0, 11, 400), "SOURCE");
    assert!((w - 40.493).abs() < 0.01, "SOURCE 11/400 : {w}");
    // La maquette : MODULATORS 11/600, .05em = 78,1 px.
    let w = t.measure_t(Font::new(0, 11, 600), "MODULATORS", 0.55);
    assert!((w - 78.088).abs() < 0.01, "MODULATORS : {w}");
    // Un fut de « l » : normal < demi-gras < gras (GDI rendait le demi-gras
    // plus maigre que le normal, et le faux gras deux fois plus gras).
    let mut g = dw();
    let l = |g: &mut SysGlyphs, w: u16| ink(&g.glyph_at(Font::new(0, 11, w), 'l', 0).unwrap());
    let (a, b, c) = (l(&mut g, 400), l(&mut g, 600), l(&mut g, 700));
    assert!(a < b && b < c, "encre de l : {a} {b} {c}");
    // 500 a 649 : la demi-graisse aussi.
    assert_eq!(l(&mut g, 500), b);
}

#[test]
fn gdi_prend_aussi_la_vraie_demi_graisse() {
    let mut t = TextCache::new(Box::new(SysGlyphs::gdi(&["Segoe UI"])));
    let w = t.measure(Font::new(0, 11, 600), "SOURCE");
    // 6 8 8 7 7 6 = 42 px entiers, moins le crenage ; le faux gras : 49.
    assert!(w > 41.0 && w < 42.5, "SOURCE 11/600 par GDI : {w}");
}

#[test]
fn les_metriques_sont_celles_de_chrome() {
    // round(2210 * px / 2048), round(514 * px / 2048).
    let want = [
        (9, 10.0, 2.0),
        (10, 11.0, 3.0),
        (11, 12.0, 3.0),
        (12, 13.0, 3.0),
        (13, 14.0, 3.0),
    ];
    for mut g in [dw(), SysGlyphs::gdi(&["Segoe UI"])] {
        for (px, a, d) in want {
            let m = g.metrics(Font::new(0, px, 400));
            assert_eq!((m.ascent, m.descent), (a, d), "{} a {px} px", g.engine());
            assert_eq!(m.line, a + d);
        }
    }
}

#[test]
fn le_crenage_vient_de_gpos() {
    let mut g = dw();
    let f = Font::new(0, 11, 400);
    let k = |g: &mut SysGlyphs, a, b| g.kern(f, a, b);
    assert!((k(&mut g, 'A', 'V') - (-140.0 * 11.0 / 2048.0)).abs() < 1e-4);
    assert!((k(&mut g, 'T', 'o') - (-200.0 * 11.0 / 2048.0)).abs() < 1e-4);
    // « rt » : +59 dans l'ancienne table `kern`, rien dans GPOS (Chrome).
    assert_eq!(k(&mut g, 'r', 't'), 0.0);
    let sb = Font::new(0, 11, 600);
    assert!((g.kern(sb, 'T', 'o') - (-199.0 * 11.0 / 2048.0)).abs() < 1e-4);
    // Pas de crenage entre deux polices (le bemol vient de Segoe UI Symbol).
    assert_eq!(g.kern(f, 'B', '♭'), 0.0);
}

#[test]
fn les_symboles_viennent_d_une_police_de_secours() {
    // Segoe UI n'a pas ces caracteres ; GDI les prenait ailleurs tout seul.
    let mut g = dw();
    for w in [400, 700] {
        for ch in ['♭', '♮', '▾', '✓', '↳', '⚠', '\u{1D11E}'] {
            let gl = g.glyph_at(Font::new(0, 11, w), ch, 0).unwrap();
            assert!(
                gl.w > 0 && gl.h > 0 && ink(&gl) > 3.0,
                "{ch:?} a {w} : vide"
            );
            assert!(gl.advance > 0.0);
        }
    }
    // Un caractere de commande : rien du tout.
    assert_eq!(g.advance(Font::new(0, 11, 400), '\n'), None);
}

#[test]
fn le_quart_de_pixel_decale_le_glyphe() {
    let mut g = dw();
    let f = Font::new(0, 11, 400);
    // Le centre de l'encre, en x, a chaque position sous le pixel.
    let cx = |g: &mut SysGlyphs, sub| {
        let gl = g.glyph_at(f, 'l', sub).unwrap();
        let (mut s, mut m) = (0.0, 0.0);
        for (i, &v) in gl.mask.iter().enumerate() {
            let x = (i as i32 % gl.w + gl.left) as f32 + 0.5;
            s += x * v as f32;
            m += v as f32;
        }
        s / m
    };
    // ClearType 3x1 rend au tiers de pixel : chaque quart avance de 1/6 a
    // 1/3, les trois ensemble de 3/4 environ (Chrome pareil).
    let c: Vec<f32> = (0..4).map(|s| cx(&mut g, s)).collect();
    assert!(c.windows(2).all(|w| w[1] - w[0] > 0.1), "centres {c:?}");
    assert!((c[3] - c[0] - 0.75).abs() < 0.15, "centres {c:?}");
}

/// La page de test de l'audit (`textaudit/chrome/test.html`) : des lignes de
/// 30 px, chaque etiquette a `left` + 8 px, `line-height: 30px`.
const ROWS: [(i32, u32); 8] = [
    (0, 0x3d3d3d),
    (30, 0x454545),
    (60, 0x454545),
    (90, 0x373737),
    (120, 0x373737),
    (150, 0x3d3d3d),
    (180, 0x323232),
    (210, 0x1abc98),
];

/// (ligne, gauche, texte, px, graisse, espacement en em, couleur).
const LABELS: [(i32, i32, &str, u16, u16, f32, u32); 37] = [
    (0, 10, "SOURCE", 11, 600, 0.05, 0xf0f0f0),
    (0, 110, "SEQUENCER", 11, 600, 0.05, 0xf0f0f0),
    (0, 250, "MACROS", 11, 600, 0.05, 0xf0f0f0),
    (0, 350, "EFFECTS", 11, 600, 0.05, 0xf0f0f0),
    (0, 450, "MODULATORS", 11, 600, 0.05, 0xf0f0f0),
    (30, 10, "Auto", 11, 400, 0.0, 0xdcdcdc),
    (30, 110, "Transport", 11, 400, 0.0, 0xdcdcdc),
    (30, 250, "Free", 11, 400, 0.0, 0xdcdcdc),
    (30, 350, "Mods", 11, 600, 0.0, 0xdcdcdc),
    (30, 450, "Links", 11, 600, 0.0, 0xdcdcdc),
    (60, 10, "OSC", 10, 700, 0.04, 0xdcdcdc),
    (60, 110, "WAVE", 10, 700, 0.04, 0xdcdcdc),
    (60, 250, "SAMPLE", 10, 700, 0.04, 0xdcdcdc),
    (60, 350, "GRAIN", 10, 700, 0.04, 0xdcdcdc),
    (90, 10, "GEN A", 10, 700, 0.06, 0xf0f0f0),
    (90, 110, "FILTER", 10, 700, 0.06, 0xf0f0f0),
    (90, 250, "AMP", 10, 700, 0.06, 0xf0f0f0),
    (90, 350, "oscillator", 10, 400, 0.0, 0xa8a8a8),
    (90, 450, "low-pass", 10, 400, 0.0, 0xa8a8a8),
    (120, 10, "Shape", 11, 400, 0.0, 0xbdbdbd),
    (120, 110, "Pitch", 11, 400, 0.0, 0xbdbdbd),
    (120, 250, "Detune", 11, 400, 0.0, 0xbdbdbd),
    (120, 350, "Voices", 11, 400, 0.0, 0xbdbdbd),
    (120, 450, "Cutoff", 11, 400, 0.0, 0xbdbdbd),
    (150, 10, "TRIG", 11, 700, 0.0, 0xf0f0f0),
    (150, 110, "CHANCE", 11, 700, 0.0, 0xf0f0f0),
    (150, 250, "PATTERN", 10, 600, 0.05, 0xa8a8a8),
    (150, 350, "MUT DICE LO HI", 9, 600, 0.0, 0xa8a8a8),
    (150, 450, "1×", 10, 400, 0.0, 0xa8a8a8),
    (180, 10, "WorkStation", 13, 700, 0.0, 0xf0f0f0),
    (180, 150, "Synth lead", 12, 400, 0.0, 0xf0f0f0),
    (180, 250, "SEQUENCER", 11, 600, 0.05, 0xbdbdbd),
    (180, 400, "CP Source", 11, 400, 0.0, 0xa8a8a8),
    (210, 10, "Transport", 11, 400, 0.0, 0x0d2a23),
    (210, 110, "Mods", 11, 600, 0.0, 0x0d2a23),
    (210, 250, "OSC", 10, 700, 0.04, 0x0d2a23),
    (210, 350, "ON", 11, 700, 0.0, 0x0d2a23),
];

fn board(src: SysGlyphs, name: &str) -> Surface {
    let mut s = Surface::new(900, 240);
    let mut k = Scratch::default();
    let mut t = TextCache::new(Box::new(src));
    {
        let mut cv = Canvas::new(&mut s, &mut k);
        cv.clear(hex(0x323232));
        for (y, bg) in ROWS {
            cv.fill_rect(0.0, y as f32, 900.0, 30.0, hex(bg));
        }
        for (y, left, text, px, w, em, fg) in LABELS {
            let f = Font::new(0, px, w);
            let x = (left + 8) as f32;
            t.draw_in_line_t(
                &mut cv,
                f,
                x,
                y as f32,
                400.0,
                30.0,
                text,
                hex(fg),
                Align::Left,
                em * px as f32,
            );
        }
    }
    let p = std::env::temp_dir().join(format!("cp_text_board{name}.png"));
    std::fs::write(&p, png::encode(&s)).unwrap();
    s
}

#[test]
fn planche_contre_chrome() {
    let s = board(dw(), "");
    board(SysGlyphs::gdi(&["Segoe UI", "Consolas"]), "_gdi");
    // L'encre de « SOURCE » commence a la plume (18) et finit vers 18 + 44.
    let lit = |x: i32| (8..22).any(|y| (s.get(x, y) & 0xFF) > 0x80);
    assert!(lit(19) && lit(60));
    assert!(!lit(16) && !lit(64));
}

/// Le cout d'une image de texte, cache chaud : `cargo test -p cp_sys --
/// --ignored cout_d_une_image --nocapture`.
#[test]
#[ignore]
fn cout_d_une_image() {
    let mut s = Surface::new(900, 240);
    let mut k = Scratch::default();
    let mut t = TextCache::new(Box::new(dw()));
    let draw = |t: &mut TextCache, s: &mut Surface, k: &mut Scratch| {
        let mut cv = Canvas::new(s, k);
        let mut n = 0;
        for _ in 0..4 {
            for (y, left, text, px, w, em, fg) in LABELS {
                let f = Font::new(0, px, w);
                t.draw_in_t(
                    &mut cv,
                    f,
                    (left + 8) as f32,
                    y as f32,
                    120.0,
                    30.0,
                    text,
                    hex(fg),
                    Align::Left,
                    em * px as f32,
                );
                n += text.chars().count();
            }
        }
        n
    };
    let c0 = std::time::Instant::now();
    let n = draw(&mut t, &mut s, &mut k);
    let cold = c0.elapsed().as_secs_f64();
    println!(
        "premiere image (cache froid, {} glyphes) : {:.2} ms",
        t.cached(),
        cold * 1e3
    );
    // Le meilleur de dix series : la machine est partagee.
    let reps = 50;
    let mut el = f64::MAX;
    for _ in 0..10 {
        let t0 = std::time::Instant::now();
        for _ in 0..reps {
            draw(&mut t, &mut s, &mut k);
        }
        el = el.min(t0.elapsed().as_secs_f64() / reps as f64);
    }
    let mut m = 0.0;
    let t1 = std::time::Instant::now();
    for _ in 0..reps {
        for (_, _, text, px, w, em, _) in LABELS {
            m += t.measure_t(Font::new(0, px, w), text, em * px as f32);
        }
    }
    let ml = t1.elapsed().as_secs_f64() / reps as f64;
    println!(
        "{n} lettres par image : {:.1} us ({:.1} ns par lettre) ; mesurer {} etiquettes : {:.1} us ({m:.0})",
        el * 1e6,
        el * 1e9 / n as f64,
        LABELS.len(),
        ml * 1e6
    );
}
