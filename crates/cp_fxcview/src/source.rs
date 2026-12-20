//! L'onglet Source quand la piste porte « CP Source » (le plugin CLAP) : des
//! bandes empilees, une par couche (A, B, C : le generateur de son mode),
//! puis FILTER et AMP. Chaque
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
use cp_source::{
    LAYERS, Mode, Wavetable, cutoff_hz, g, layer_on, layer_param, p, param_text, time_s,
};

use crate::build::{B, F, Look, Shade};
use crate::panels::SRC;
use crate::{Ctl, Data, Js, R, View};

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

/// Une bande : une couche (son generateur) ou le filtre, l'enveloppe.
struct Band {
    name: String,
    sub: String,
    /// La couche d'une bande de generateur.
    layer: Option<usize>,
    mode: Mode,
    pts: Vec<(f32, f32)>,
    knobs: Vec<(usize, &'static str, bool)>,
    summary: String,
}

/// Les couches presentes : A toujours, B et C allumees.
pub(crate) fn layers_on(j: &Js) -> Vec<usize> {
    (0..LAYERS)
        .filter(|&l| layer_on(l).is_none_or(|i| j.n(i) >= 0.5))
        .collect()
}

fn gen_band(j: &Js, l: usize) -> Band {
    let q = |gi: usize| layer_param(l, gi);
    let mode = Mode::of(j.n(q(g::MODE)));
    let mut knobs: Vec<(usize, &'static str, bool)> = match mode {
        Mode::Osc => vec![
            (q(g::SHAPE), "SHAPE", false),
            (q(g::PITCH), "PITCH", true),
            (q(g::DETUNE), "DETUNE", false),
            (q(g::VOICES), "VOICES", false),
        ],
        Mode::Wavetable => vec![
            (q(g::POSITION), "POS", false),
            (q(g::WARP), "WARP", false),
            (q(g::PITCH), "PITCH", true),
            (q(g::DETUNE), "DETUNE", false),
            (q(g::VOICES), "VOICES", false),
        ],
        Mode::Sample => vec![
            (q(g::START), "START", false),
            (q(g::LENGTH), "LENGTH", false),
            (q(g::PITCH), "PITCH", true),
        ],
        Mode::Granular => vec![
            (q(g::POSITION), "POS", false),
            (q(g::SIZE), "SIZE", false),
            (q(g::DENSITY), "DENSITY", false),
            (q(g::SPRAY), "SPRAY", false),
            (q(g::PITCH), "PITCH", true),
        ],
    };
    knobs.push((q(g::LEVEL), "LEVEL", false));
    let t = |i: usize| param_text(i, j.n(i));
    let summary = knobs
        .iter()
        .take(2)
        .map(|(i, n, _)| format!("{} {}", n.to_lowercase(), t(*i)))
        .collect::<Vec<_>>()
        .join(" · ");
    Band {
        name: ["A", "B", "C"][l].into(),
        sub: mode.short().to_string(),
        layer: Some(l),
        mode,
        pts: match mode {
            Mode::Osc => osc_curve(j.n(q(g::SHAPE))),
            Mode::Wavetable => wt_curve(j.n(q(g::POSITION)), j.n(q(g::WARP))),
            Mode::Sample => {
                region_curve(j.n(q(g::START)), j.n(q(g::LENGTH)), j.n(q(g::LOOP)) >= 0.5)
            }
            Mode::Granular => grain_curve(j.n(q(g::POSITION)), j.n(q(g::SIZE)), j.n(q(g::SPRAY))),
        },
        knobs,
        summary,
    }
}

fn bands(j: &Js) -> Vec<Band> {
    let t = |i: usize| param_text(i, j.n(i));
    let mut out: Vec<Band> = layers_on(j).into_iter().map(|l| gen_band(j, l)).collect();
    out.push(Band {
        name: "FILTER".into(),
        sub: "low-pass".into(),
        layer: None,
        mode: Mode::Osc,
        pts: lp_curve(j.n(p::CUTOFF), j.n(p::RESO)),
        knobs: vec![
            (p::CUTOFF, "CUTOFF", false),
            (p::RESO, "RESO", false),
            (p::DRIVE, "DRIVE", false),
            (p::ENV, "ENV", false),
        ],
        summary: format!("{} · {}", t(p::CUTOFF), t(p::RESO)),
    });
    out.push(Band {
        name: "AMP".into(),
        sub: "envelope".into(),
        layer: None,
        mode: Mode::Osc,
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
    });
    out
}

/// La disposition qui tient dans `w` x `h` (pixels de la vue) pour `n`
/// bandes.
pub(crate) fn arrange(th: &cp_ui::Theme, w: f32, h: f32, n: usize) -> Arrange {
    let n = n.max(1) as f32;
    let top = th.s(28.0);
    let row = th.s(58.0);
    let bands_h = top + n * row + (n - 1.0) * th.s(4.0);
    let stack_h = top + n * (th.s(16.0) + row) + n * th.s(48.0);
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

/// L'en-tete d'une couche : sa lettre, son mode (un menu), son son, et
/// pour B et C de quoi l'eteindre.
fn layer_head(b: &mut B, d: &Data, band: &Band, x: f32, y: f32, w: f32) {
    let th = b.th;
    let Some(l) = band.layer else { return };
    let ch = b.s(20.0);
    b.text(
        R::new(x, y, b.s(14.0), ch),
        &band.name,
        F::Bold,
        th.text,
        Align::Left,
    );
    let mw = (w - b.s(16.0) - if l > 0 { ch + b.s(2.0) } else { 0.0 }).max(b.s(40.0));
    b.chip(
        R::new(x + b.s(16.0), y, mw, ch),
        Ctl::JsMenu(SRC, layer_param(l, g::MODE)),
        band.mode.short(),
        true,
        true,
        "The mode of this layer: oscillator, wavetable, sample, granular",
    );
    if l > 0 {
        b.icon_btn(
            R::new(x + b.s(16.0) + mw + b.s(2.0), y, ch, ch),
            Ctl::SourceLayerOff(l as u8),
            cp_ui::Icon::X,
            false,
            "Switch this layer off",
        );
    }
    let name = d.source_samples.get(l).copied().unwrap_or("");
    if matches!(band.mode, Mode::Sample | Mode::Granular) || !name.is_empty() {
        b.chip(
            R::new(x, y + ch + b.s(4.0), w, b.s(18.0)),
            Ctl::SourceSample(l as u8),
            if name.is_empty() { "Drop a WAV" } else { name },
            !name.is_empty(),
            true,
            "The sound of this layer: drop a WAV on the WorkStation, or click to take the file selected in the browser",
        );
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
    if layers_on(j).len() < LAYERS {
        b.chip(
            R::new(r.x + b.s(48.0), y, b.s(76.0), bh),
            Ctl::SourceLayerAdd,
            "+ Layer",
            false,
            true,
            "Add a layer: up to three sounds on top of each other",
        );
    }
    y += bh + b.s(6.0);
    let all = bands(j);
    let how = arrange(th, r.w, r.h, all.len());
    let kw = b.s(54.0);
    let kh = b.s(52.0);
    let gap = b.s(4.0);
    // La place en trop va aux dessins (jamais entre les boutons).
    let n = all.len() as f32;
    let used = (y - r.y) + n * (kh + b.s(6.0)) + (n - 1.0) * gap;
    let extra = if how == Arrange::Bands {
        ((r.h - used) / n).clamp(0.0, b.s(60.0))
    } else {
        0.0
    };
    let open_i = (v.src_open as usize).min(all.len() - 1);
    for (i, band) in all.into_iter().enumerate() {
        let title = if band.layer.is_some() {
            format!("{}  {}", band.name, band.sub)
        } else {
            band.name.clone()
        };
        let open = how != Arrange::Accordion || open_i == i;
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
                R::new(r.x + b.s(8.0), y, b.s(96.0), lh),
                &title,
                F::Bold,
                th.text,
                Align::Left,
            );
            let cr = R::new(r.x + b.s(108.0), y + b.s(4.0), b.s(80.0), lh - b.s(8.0));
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
                R::new(r.x + b.s(196.0), y, r.w - b.s(204.0), lh),
                &band.summary,
                F::Small,
                th.text_dim,
                Align::Right,
            );
            y += lh + gap;
            continue;
        }
        let looped = band.layer.filter(|_| band.mode == Mode::Sample);
        let n = band.knobs.len() + usize::from(looped.is_some());
        let knobs_w = kw * n as f32;
        let hw = if band.layer.is_some() {
            b.s(104.0)
        } else {
            b.s(66.0)
        };
        if how == Arrange::Stack {
            // L'en-tete, le dessin sur toute la largeur, les boutons dessous.
            let head = if band.layer.is_some() {
                b.s(48.0)
            } else {
                b.s(16.0)
            };
            let dh = if band.layer.is_some() {
                b.s(56.0)
            } else {
                b.s(40.0)
            };
            let h = head + dh + b.s(4.0) + kh + b.s(6.0);
            b.panel(R::new(r.x, y, r.w, h), Shade::Card);
            if band.layer.is_some() {
                layer_head(b, d, &band, r.x + b.s(6.0), y + b.s(3.0), hw);
            } else {
                b.text(
                    R::new(r.x + b.s(8.0), y + b.s(1.0), r.w, b.s(14.0)),
                    &format!("{}  {}", band.name, band.sub),
                    F::Small,
                    th.text,
                    Align::Left,
                );
            }
            let dr = R::new(r.x + b.s(6.0), y + head, r.w - b.s(12.0), dh);
            curve(b, dr, band.pts);
            let ky = y + head + dh + b.s(4.0);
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
            if let Some(l) = looped {
                loop_chip(
                    b,
                    j,
                    l,
                    r.x + b.s(6.0) + kw * band.knobs.len() as f32,
                    ky + (kh - bh) / 2.0,
                );
            }
            y += h + gap;
        } else {
            // Une ligne : l'en-tete, le dessin qui s'etire, les boutons
            // serres.
            let h = kh + b.s(6.0) + extra;
            b.panel(R::new(r.x, y, r.w, h), Shade::Card);
            if band.layer.is_some() {
                layer_head(b, d, &band, r.x + b.s(6.0), y + b.s(6.0), hw - b.s(8.0));
            } else {
                b.text(
                    R::new(r.x + b.s(8.0), y + b.s(6.0), hw, b.s(14.0)),
                    &band.name,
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
            }
            let kx = r.right() - b.s(4.0) - knobs_w;
            let dx = r.x + hw + b.s(4.0);
            let dr = R::new(
                dx,
                y + b.s(5.0),
                (kx - dx - b.s(6.0)).max(b.s(40.0)),
                h - b.s(10.0),
            );
            curve(b, dr, band.pts);
            knob_row(b, j, &band.knobs, kx, y + (h - kh) / 2.0, knobs_w, kw, kh);
            if let Some(l) = looped {
                loop_chip(
                    b,
                    j,
                    l,
                    kx + kw * band.knobs.len() as f32,
                    y + (h - bh) / 2.0,
                );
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

fn loop_chip(b: &mut B, j: &Js, layer: usize, x: f32, y: f32) {
    let bh = b.s(22.0);
    let lp = layer_param(layer, g::LOOP);
    b.chip(
        R::new(x + b.s(4.0), y, b.s(46.0), bh),
        Ctl::JsToggle(SRC, lp),
        "LOOP",
        j.n(lp) >= 0.5,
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
