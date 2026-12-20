//! L'onglet Source quand la piste porte « CP Source » (le plugin CLAP) :
//! trois bandes empilees, GEN (le generateur du mode), FILTER, AMP. Chaque
//! bande : son nom, son dessin (le seul qui s'etire), ses boutons serres a
//! droite. La meme matiere se range selon la place (le design du 20/12) :
//! - en bandes par defaut ;
//! - en accordeon quand la hauteur manque (une bande ouverte, les autres en
//!   une ligne qui resume) ;
//! - empilee quand la zone est etroite (le dessin dessus, les boutons
//!   dessous).
//!
//! Chaque bouton tient un reglage du plugin (0..1, `Ctl::Js(SRC, p)`),
//! modulable comme tout reglage ; le son se depose sur l'onglet.

use std::sync::OnceLock;

use cp_gfx::text::Align;
use cp_source::{Mode, Wavetable, cutoff_hz, p, param_text, time_s};

use crate::build::{B, F, Look, Shade};
use crate::panels::SRC;
use crate::{Ctl, Data, Js, R, View};

const MODES: [&str; 4] = ["OSC", "WAVE", "SAMPLE", "GRAIN"];

fn table() -> &'static Wavetable {
    static T: OnceLock<Wavetable> = OnceLock::new();
    T.get_or_init(Wavetable::builtin)
}

/// Comment la Source se range dans sa zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Arrange {
    Bands,
    Accordion,
    Stack,
}

/// Une bande : son nom, ce qu'elle dit d'elle, son dessin, ses boutons.
struct Band {
    name: &'static str,
    sub: String,
    pts: Vec<(f32, f32)>,
    knobs: Vec<(usize, &'static str, bool)>,
    summary: String,
}

fn bands(j: &Js, mode: Mode) -> [Band; 3] {
    let gen_knobs: Vec<(usize, &'static str, bool)> = match mode {
        Mode::Osc => vec![
            (p::SHAPE, "SHAPE", false),
            (p::PITCH, "PITCH", true),
            (p::DETUNE, "DETUNE", false),
            (p::VOICES, "VOICES", false),
        ],
        Mode::Wavetable => vec![
            (p::POSITION, "POS", false),
            (p::WARP, "WARP", false),
            (p::PITCH, "PITCH", true),
            (p::DETUNE, "DETUNE", false),
            (p::VOICES, "VOICES", false),
        ],
        Mode::Sample => vec![
            (p::START, "START", false),
            (p::LENGTH, "LENGTH", false),
            (p::PITCH, "PITCH", true),
        ],
        Mode::Granular => vec![
            (p::POSITION, "POS", false),
            (p::SIZE, "SIZE", false),
            (p::DENSITY, "DENSITY", false),
            (p::SPRAY, "SPRAY", false),
            (p::PITCH, "PITCH", true),
        ],
    };
    let t = |i: usize| param_text(i, j.n(i));
    let gen_sum = gen_knobs
        .iter()
        .take(2)
        .map(|(i, n, _)| format!("{} {}", n.to_lowercase(), t(*i)))
        .collect::<Vec<_>>()
        .join(" · ");
    [
        Band {
            name: "GEN",
            sub: match mode {
                Mode::Osc => "oscillator",
                Mode::Wavetable => "wavetable",
                Mode::Sample => "sample",
                Mode::Granular => "granular",
            }
            .into(),
            pts: match mode {
                Mode::Osc => osc_curve(j.n(p::SHAPE)),
                Mode::Wavetable => wt_curve(j.n(p::POSITION), j.n(p::WARP)),
                Mode::Sample => region_curve(j.n(p::START), j.n(p::LENGTH), j.n(p::LOOP) >= 0.5),
                Mode::Granular => grain_curve(j.n(p::POSITION), j.n(p::SIZE), j.n(p::SPRAY)),
            },
            knobs: gen_knobs,
            summary: gen_sum,
        },
        Band {
            name: "FILTER",
            sub: "low-pass".into(),
            pts: lp_curve(j.n(p::CUTOFF), j.n(p::RESO)),
            knobs: vec![
                (p::CUTOFF, "CUTOFF", false),
                (p::RESO, "RESO", false),
                (p::DRIVE, "DRIVE", false),
                (p::ENV, "ENV", false),
            ],
            summary: format!("{} · {}", t(p::CUTOFF), t(p::RESO)),
        },
        Band {
            name: "AMP",
            sub: "envelope".into(),
            pts: adsr_curve(
                time_s(j.n(p::ATTACK)),
                time_s(j.n(p::DECAY)),
                j.n(p::SUSTAIN),
                time_s(j.n(p::RELEASE)),
            ),
            knobs: vec![
                (p::ATTACK, "A", false),
                (p::DECAY, "D", false),
                (p::SUSTAIN, "S", false),
                (p::RELEASE, "R", false),
                (p::LEVEL, "LEVEL", false),
            ],
            summary: format!(
                "{} · {} · {} · {}",
                t(p::ATTACK),
                t(p::DECAY),
                t(p::SUSTAIN),
                t(p::RELEASE)
            ),
        },
    ]
}

/// La disposition qui tient dans `w` x `h` (pixels de la vue).
pub(crate) fn arrange(th: &cp_ui::Theme, w: f32, h: f32) -> Arrange {
    let top = th.s(28.0);
    let row = th.s(58.0);
    let bands_h = top + 3.0 * row + 2.0 * th.s(4.0);
    let stack_h = top + 3.0 * (th.s(16.0) + row) + th.s(60.0) + 2.0 * th.s(40.0);
    if w < th.s(460.0) {
        if h >= stack_h {
            Arrange::Stack
        } else {
            Arrange::Accordion
        }
    } else if h >= bands_h {
        Arrange::Bands
    } else {
        Arrange::Accordion
    }
}

pub(crate) fn panel(b: &mut B, v: &View, d: &Data, r: R) -> f32 {
    let th = b.th;
    let bh = b.s(22.0);
    b.push(r, Ctl::None, Look::Clip(3), "");
    b.clip = Some(3);
    b.dy = v.scroll[3];
    let Some(j) = d.source else {
        b.clip = None;
        b.dy = 0.0;
        return 0.0;
    };
    let mut y = r.y;
    let on = j.enabled;
    b.chip(
        R::new(r.x, y, b.s(44.0), bh),
        Ctl::SourceOn,
        if on { "ON" } else { "OFF" },
        on,
        true,
        "Turn CP Source on or off",
    );
    let mode = Mode::of(j.n(p::MODE));
    let mi = Mode::ALL.iter().position(|m| *m == mode).unwrap_or(0);
    let sx = r.x + b.s(48.0);
    let sw = b.s(232.0).min(r.w - b.s(48.0)).max(b.s(140.0));
    b.seg(
        R::new(sx, y, sw, bh),
        &MODES,
        mi,
        |i| Ctl::JsSet(SRC, p::MODE, i as i32),
        &[
            "Oscillator: one shape that morphs (sine, triangle, saw, square)",
            "Wavetable: eight waves, glide from one to the next",
            "Sample: the sound played at the note's pitch",
            "Granular: grains of the sound",
        ],
    );
    let nx = sx + sw + b.s(6.0);
    let has = !d.source_sample.is_empty();
    let uses = matches!(mode, Mode::Sample | Mode::Granular);
    if (uses || has) && r.right() - nx > b.s(70.0) {
        b.chip(
            R::new(nx, y, (r.right() - nx).min(b.s(220.0)), bh),
            Ctl::SourceSample,
            if has { d.source_sample } else { "Drop a WAV" },
            has,
            true,
            "Drop a WAV file on this tab (from the browser or the Explorer) · click: the file selected in the browser",
        );
    }
    y += bh + b.s(6.0);
    let how = arrange(th, r.w, r.h);

    let kw = b.s(54.0);
    let kh = b.s(52.0);
    let gap = b.s(4.0);
    // La place en trop va aux dessins (jamais entre les boutons).
    let used = (y - r.y) + 3.0 * (kh + b.s(6.0)) + 2.0 * gap;
    let extra = if how == Arrange::Bands {
        ((r.h - used) / 3.0).clamp(0.0, b.s(60.0))
    } else {
        0.0
    };
    for (i, band) in bands(j, mode).into_iter().enumerate() {
        let open = how != Arrange::Accordion || v.src_open as usize == i;
        if !open {
            // Une ligne qui resume : le nom, une petite courbe, les valeurs.
            let lh = b.s(24.0);
            let lr = R::new(r.x, y, r.w, lh);
            b.push(
                lr,
                Ctl::SourceBand(i as u8),
                Look::Panel(Shade::Card),
                "Open this band",
            );
            b.text(
                R::new(r.x + b.s(8.0), y, b.s(60.0), lh),
                band.name,
                F::Bold,
                th.text,
                Align::Left,
            );
            let cr = R::new(r.x + b.s(72.0), y + b.s(4.0), b.s(80.0), lh - b.s(8.0));
            b.panel(cr, Shade::Sunk);
            b.push(
                cr,
                Ctl::None,
                Look::Curve {
                    pts: band.pts,
                    color: th.accent,
                    level: None,
                },
                "",
            );
            b.text(
                R::new(r.x + b.s(160.0), y, r.w - b.s(168.0), lh),
                &band.summary,
                F::Small,
                th.text_dim,
                Align::Right,
            );
            y += lh + gap;
            continue;
        }
        let n = band.knobs.len() + usize::from(band.name == "GEN" && mode == Mode::Sample);
        let knobs_w = kw * n as f32;
        if how == Arrange::Stack {
            // Le dessin sur toute la largeur, les boutons dessous.
            let dh = if band.name == "GEN" {
                b.s(60.0)
            } else {
                b.s(40.0)
            };
            let h = b.s(16.0) + dh + b.s(4.0) + kh + b.s(6.0);
            b.panel(R::new(r.x, y, r.w, h), Shade::Card);
            b.text(
                R::new(r.x + b.s(8.0), y + b.s(1.0), r.w, b.s(14.0)),
                &format!("{}  {}", band.name, band.sub),
                F::Small,
                th.text,
                Align::Left,
            );
            let dr = R::new(r.x + b.s(6.0), y + b.s(16.0), r.w - b.s(12.0), dh);
            curve(b, dr, band.pts);
            let ky = y + b.s(16.0) + dh + b.s(4.0);
            knob_row(
                b,
                j,
                &band.knobs,
                r.x + b.s(6.0),
                ky,
                r.w - b.s(12.0),
                kw,
                kh,
            );
            if band.name == "GEN" && mode == Mode::Sample {
                loop_chip(
                    b,
                    j,
                    r.x + b.s(6.0) + kw * band.knobs.len() as f32,
                    ky + (kh - bh) / 2.0,
                );
            }
            y += h + gap;
        } else {
            // Une ligne : le nom, le dessin qui s'etire, les boutons serres.
            let h = kh + b.s(6.0) + extra;
            b.panel(R::new(r.x, y, r.w, h), Shade::Card);
            let hw = b.s(66.0);
            b.text(
                R::new(r.x + b.s(8.0), y + b.s(6.0), hw, b.s(14.0)),
                band.name,
                F::Bold,
                th.text,
                Align::Left,
            );
            b.text(
                R::new(r.x + b.s(8.0), y + b.s(20.0), hw, b.s(14.0)),
                &band.sub,
                F::Small,
                th.text_dim,
                Align::Left,
            );
            let kx = r.right() - b.s(4.0) - knobs_w;
            let dx = r.x + hw + b.s(8.0);
            let dr = R::new(
                dx,
                y + b.s(5.0),
                (kx - dx - b.s(6.0)).max(b.s(40.0)),
                h - b.s(10.0),
            );
            curve(b, dr, band.pts);
            knob_row(b, j, &band.knobs, kx, y + (h - kh) / 2.0, knobs_w, kw, kh);
            if band.name == "GEN" && mode == Mode::Sample {
                loop_chip(b, j, kx + kw * band.knobs.len() as f32, y + (h - bh) / 2.0);
            }
            y += h + gap;
        }
    }
    b.clip = None;
    b.dy = 0.0;
    y - r.y
}

/// Un dessin dans son cadre creuse.
fn curve(b: &mut B, r: R, pts: Vec<(f32, f32)>) {
    let th = b.th;
    b.panel(r, Shade::Sunk);
    b.push(
        r,
        Ctl::None,
        Look::Curve {
            pts,
            color: th.accent,
            level: None,
        },
        "",
    );
}

#[allow(clippy::too_many_arguments)]
fn knob_row(
    b: &mut B,
    j: &Js,
    list: &[(usize, &'static str, bool)],
    x: f32,
    y: f32,
    w: f32,
    kw: f32,
    kh: f32,
) {
    let per = ((w / kw).floor() as usize).max(1);
    for (i, (pi, name, bip)) in list.iter().enumerate() {
        let (c, row) = (i % per, i / per);
        b.knob(
            R::new(x + kw * c as f32, y + kh * row as f32, kw, kh),
            Ctl::Js(SRC, *pi),
            j.n(*pi),
            name,
            &param_text(*pi, j.n(*pi)),
            true,
            *bip,
            "Drop a source here to modulate it",
        );
    }
}

fn loop_chip(b: &mut B, j: &Js, x: f32, y: f32) {
    let bh = b.s(22.0);
    b.chip(
        R::new(x + b.s(4.0), y, b.s(46.0), bh),
        Ctl::JsToggle(SRC, p::LOOP),
        "LOOP",
        j.n(p::LOOP) >= 0.5,
        true,
        "Loop the region while the note is held",
    );
}

/// Deux cycles de la forme qui se transforme (comme le moteur, sans
/// l'adoucissement des bords).
pub(crate) fn osc_curve(shape: f64) -> Vec<(f32, f32)> {
    let s = shape.clamp(0.0, 1.0) * 3.0;
    (0..=128)
        .map(|i| {
            let t = i as f64 / 128.0;
            let ph = (t * 2.0).fract();
            let sine = (std::f64::consts::TAU * ph).sin();
            let tri = 1.0 - 4.0 * (ph - 0.5).abs();
            let saw = 2.0 * ph - 1.0;
            let sq = if ph < 0.5 { 1.0 } else { -1.0 };
            let v = match s {
                x if x < 1.0 => sine + (tri - sine) * x,
                x if x < 2.0 => tri + (saw - tri) * (x - 1.0),
                x => saw + (sq - saw) * (x - 2.0),
            };
            (t as f32, (0.5 + 0.45 * v) as f32)
        })
        .collect()
}

fn wt_curve(pos: f64, warp: f64) -> Vec<(f32, f32)> {
    let t = table();
    (0..=128)
        .map(|i| {
            let ph = i as f64 / 128.0;
            let pw = if warp > 0.0 {
                ph.powf(1.0 + 3.0 * warp)
            } else {
                ph
            };
            (ph as f32, 0.5 + 0.45 * t.at(pw, pos))
        })
        .collect()
}

/// La plage jouee du son (sans ses echantillons : la vue ne les a pas).
fn region_curve(start: f64, len: f64, looped: bool) -> Vec<(f32, f32)> {
    let end = (start + len).min(1.0);
    (0..=128)
        .map(|i| {
            let t = i as f64 / 128.0;
            let inside = t >= start && t <= end;
            let v = if inside {
                if looped && (t - start) / (end - start).max(1e-6) > 0.92 {
                    0.6
                } else {
                    0.9
                }
            } else {
                0.12
            };
            (t as f32, v as f32)
        })
        .collect()
}

/// Cinq grains autour de la position, leur largeur et leur dispersion.
fn grain_curve(pos: f64, size: f64, spray: f64) -> Vec<(f32, f32)> {
    let half = 0.02 + 0.12 * size;
    let offs = [-1.0, -0.5, 0.0, 0.5, 1.0];
    (0..=128)
        .map(|i| {
            let t = i as f64 / 128.0;
            let v = offs
                .iter()
                .map(|o| {
                    let c = pos + o * spray * 0.25;
                    let x = (t - c) / half;
                    if x.abs() < 1.0 {
                        (std::f64::consts::FRAC_PI_2 * x).cos().powi(2)
                    } else {
                        0.0
                    }
                })
                .fold(0.0f64, f64::max);
            (t as f32, (0.08 + 0.85 * v) as f32)
        })
        .collect()
}

/// La reponse du passe-bas (20 Hz a 20 kHz, en dB).
pub(crate) fn lp_curve(cut: f64, reso: f64) -> Vec<(f32, f32)> {
    let fc = cutoff_hz(cut);
    let q = 1.0 / (2.0 - 1.98 * reso.clamp(0.0, 1.0));
    (0..=128)
        .map(|i| {
            let t = i as f64 / 128.0;
            let f = 20.0 * 1000f64.powf(t);
            let x = f / fc;
            let mag = 1.0 / ((1.0 - x * x).powi(2) + (x / q).powi(2)).sqrt();
            let db = 20.0 * mag.max(1e-6).log10();
            (t as f32, (0.65 + db / 60.0).clamp(0.03, 0.97) as f32)
        })
        .collect()
}

fn adsr_curve(a: f64, d: f64, s: f64, r: f64) -> Vec<(f32, f32)> {
    let hold = (a + d + r).max(0.05) * 0.35;
    let total = a + d + hold + r;
    let (ta, td, th) = (a / total, (a + d) / total, (a + d + hold) / total);
    (0..=128)
        .map(|i| {
            let t = i as f64 / 128.0;
            let v = if t < ta {
                t / ta.max(1e-9)
            } else if t < td {
                1.0 + (s - 1.0) * (t - ta) / (td - ta).max(1e-9)
            } else if t < th {
                s
            } else {
                s * (1.0 - (t - th) / (1.0 - th).max(1e-9))
            };
            (t as f32, (0.05 + 0.9 * v.clamp(0.0, 1.0)) as f32)
        })
        .collect()
}
