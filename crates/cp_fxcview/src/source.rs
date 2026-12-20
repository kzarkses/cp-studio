//! L'onglet Source quand la piste porte « CP Source » (le plugin CLAP) : le
//! mode, la carte du generateur de ce mode, le filtre, l'enveloppe. Chaque
//! bouton tient un reglage du plugin (0..1, `Ctl::Js(SRC, p)`), modulable
//! comme tout reglage ; le son se depose sur l'onglet.

use std::sync::OnceLock;

use cp_source::{Mode, Wavetable, cutoff_hz, p, param_text, time_s};

use crate::build::{B, Look, Shade};
use crate::panels::{SRC, card, knobs};
use crate::{Ctl, Data, Js, R, View};

const MODES: [&str; 4] = ["OSC", "WAVE", "SAMPLE", "GRAIN"];

/// Un bouton de la liste de `knobs` : le reglage, son nom, son texte.
type K = (usize, &'static str, String, bool, bool);

fn k(j: &Js, i: usize, label: &'static str, bipolar: bool) -> K {
    (i, label, param_text(i, j.n(i)), true, bipolar)
}

fn table() -> &'static Wavetable {
    static T: OnceLock<Wavetable> = OnceLock::new();
    T.get_or_init(Wavetable::builtin)
}

pub(crate) fn panel(b: &mut B, v: &View, d: &Data, r: R) -> f32 {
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
        R::new(r.x, y, b.s(64.0), bh),
        Ctl::SourceOn,
        if on { "● ON" } else { "○ OFF" },
        on,
        true,
        "Turn CP Source on or off",
    );
    let mode = Mode::of(j.n(p::MODE));
    let mi = Mode::ALL.iter().position(|m| *m == mode).unwrap_or(0);
    let sx = r.x + b.s(70.0);
    let sw = b.s(280.0).min(r.w - b.s(70.0)).max(b.s(120.0));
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
    if r.right() - nx > b.s(60.0) {
        let has = !d.source_sample.is_empty();
        let uses = matches!(mode, Mode::Sample | Mode::Granular);
        b.chip(
            R::new(nx, y, r.right() - nx, bh),
            Ctl::SourceSample,
            if has { d.source_sample } else { "Drop a WAV" },
            has,
            uses || has,
            "Drop a WAV file on this tab (from the browser or the Explorer) · click: the file selected in the browser",
        );
    }
    y += bh + b.s(6.0);
    let gap = b.s(6.0);
    let card_min = b.s(200.0);
    let cols = if r.w >= 3.0 * card_min + 2.0 * gap {
        3
    } else if r.w >= 2.0 * card_min + gap {
        2
    } else {
        1
    };
    let cw = ((r.w - gap * (cols - 1) as f32) / cols as f32).floor();
    let card_h = b.s(190.0);
    for i in 0..3 {
        let (c, row) = (i % cols, i / cols);
        let cr = R::new(
            r.x + (cw + gap) * c as f32,
            y + (card_h + gap) * row as f32,
            cw,
            card_h,
        );
        match i {
            0 => gen_card(b, j, mode, cr),
            1 => filter_card(b, j, cr),
            _ => amp_card(b, j, cr),
        }
    }
    y += (card_h + gap) * 3usize.div_ceil(cols) as f32;
    b.clip = None;
    b.dy = 0.0;
    y - r.y
}

/// La courbe d'une carte, dans son cadre creuse ; rend le bas.
fn curve(b: &mut B, x: f32, y: f32, w: f32, pts: Vec<(f32, f32)>) -> f32 {
    let gh = b.s(40.0);
    b.panel(R::new(x, y, w, gh), Shade::Sunk);
    let color = b.th.accent;
    b.push(
        R::new(x, y, w, gh),
        Ctl::None,
        Look::Curve {
            pts,
            color,
            level: None,
        },
        "",
    );
    y + gh + b.s(4.0)
}

fn gen_card(b: &mut B, j: &Js, mode: Mode, r: R) {
    let (title, caption) = match mode {
        Mode::Osc | Mode::Wavetable => (
            if mode == Mode::Osc {
                "OSCILLATOR"
            } else {
                "WAVETABLE"
            },
            format!("{} voices", param_text(p::VOICES, j.n(p::VOICES))),
        ),
        Mode::Sample => ("SAMPLE", String::new()),
        Mode::Granular => ("GRANULAR", String::new()),
    };
    let y = card(b, r, title, &caption);
    let x = r.x + b.s(4.0);
    let w = r.w - b.s(8.0);
    let pts = match mode {
        Mode::Osc => osc_curve(j.n(p::SHAPE)),
        Mode::Wavetable => wt_curve(j.n(p::POSITION), j.n(p::WARP)),
        Mode::Sample => region_curve(j.n(p::START), j.n(p::LENGTH), j.n(p::LOOP) >= 0.5),
        Mode::Granular => grain_curve(j.n(p::POSITION), j.n(p::SIZE), j.n(p::SPRAY)),
    };
    let mut y = curve(b, x, y, w, pts);
    let rows: Vec<Vec<K>> = match mode {
        Mode::Osc => vec![vec![
            k(j, p::SHAPE, "SHAPE", false),
            k(j, p::PITCH, "PITCH", true),
            k(j, p::DETUNE, "DETUNE", false),
            k(j, p::VOICES, "VOICES", false),
        ]],
        Mode::Wavetable => vec![
            vec![
                k(j, p::POSITION, "POS", false),
                k(j, p::WARP, "WARP", false),
                k(j, p::PITCH, "PITCH", true),
            ],
            vec![
                k(j, p::DETUNE, "DETUNE", false),
                k(j, p::VOICES, "VOICES", false),
            ],
        ],
        Mode::Sample => vec![vec![
            k(j, p::START, "START", false),
            k(j, p::LENGTH, "LENGTH", false),
            k(j, p::PITCH, "PITCH", true),
        ]],
        Mode::Granular => vec![
            vec![
                k(j, p::POSITION, "POS", false),
                k(j, p::SIZE, "SIZE", false),
                k(j, p::DENSITY, "DENSITY", false),
                k(j, p::SPRAY, "SPRAY", false),
            ],
            vec![k(j, p::PITCH, "PITCH", true)],
        ],
    };
    for row in &rows {
        y = knobs(b, SRC, j, x, y, w, row);
    }
    if mode == Mode::Sample {
        let bh = b.s(20.0);
        b.chip(
            R::new(x, y + b.s(4.0), b.s(70.0), bh),
            Ctl::JsToggle(SRC, p::LOOP),
            "LOOP",
            j.n(p::LOOP) >= 0.5,
            true,
            "Loop the region while the note is held",
        );
    }
}

fn filter_card(b: &mut B, j: &Js, r: R) {
    let y = card(b, r, "FILTER", "low-pass");
    let x = r.x + b.s(4.0);
    let w = r.w - b.s(8.0);
    let y = curve(b, x, y, w, lp_curve(j.n(p::CUTOFF), j.n(p::RESO)));
    knobs(
        b,
        SRC,
        j,
        x,
        y,
        w,
        &[
            k(j, p::CUTOFF, "CUTOFF", false),
            k(j, p::RESO, "RESO", false),
            k(j, p::DRIVE, "DRIVE", false),
            k(j, p::ENV, "ENV", false),
        ],
    );
}

fn amp_card(b: &mut B, j: &Js, r: R) {
    let y = card(b, r, "ENVELOPE", "");
    let x = r.x + b.s(4.0);
    let w = r.w - b.s(8.0);
    let pts = adsr_curve(
        time_s(j.n(p::ATTACK)),
        time_s(j.n(p::DECAY)),
        j.n(p::SUSTAIN),
        time_s(j.n(p::RELEASE)),
    );
    let y = curve(b, x, y, w, pts);
    let y = knobs(
        b,
        SRC,
        j,
        x,
        y,
        w,
        &[
            k(j, p::ATTACK, "A", false),
            k(j, p::DECAY, "D", false),
            k(j, p::SUSTAIN, "S", false),
            k(j, p::RELEASE, "R", false),
        ],
    );
    knobs(b, SRC, j, x, y, w, &[k(j, p::LEVEL, "LEVEL", false)]);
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
