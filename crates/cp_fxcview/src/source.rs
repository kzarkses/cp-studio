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

use crate::build::{B, F, Look, Shade, tw};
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

fn gen_band(j: &Js, l: usize, many: bool) -> Band {
    let q = |gi: usize| layer_param(l, gi);
    let mode = Mode::of(j.n(q(g::MODE)));
    let mut knobs: Vec<(usize, &'static str, bool)> = match mode {
        Mode::Osc => vec![
            (q(g::SHAPE), "Shape", false),
            (q(g::PITCH), "Pitch", true),
            (q(g::DETUNE), "Detune", false),
            (q(g::VOICES), "Voices", false),
        ],
        Mode::Wavetable => vec![
            (q(g::POSITION), "Pos", false),
            (q(g::WARP), "Warp", false),
            (q(g::PITCH), "Pitch", true),
            (q(g::DETUNE), "Detune", false),
            (q(g::VOICES), "Voices", false),
        ],
        Mode::Sample => vec![
            (q(g::START), "Start", false),
            (q(g::LENGTH), "Length", false),
            (q(g::PITCH), "Pitch", true),
        ],
        Mode::Granular => vec![
            (q(g::POSITION), "Pos", false),
            (q(g::SIZE), "Size", false),
            (q(g::DENSITY), "Density", false),
            (q(g::SPRAY), "Spray", false),
            (q(g::PITCH), "Pitch", true),
        ],
    };
    if many {
        knobs.push((q(g::LEVEL), "Level", false));
    }
    let t = |i: usize| param_text(i, j.n(i));
    let summary = knobs
        .iter()
        .take(2)
        .map(|(i, n, _)| format!("{} {}", n.to_lowercase(), t(*i)))
        .collect::<Vec<_>>()
        .join(" · ");
    Band {
        name: if many {
            format!("GEN {}", ["A", "B", "C"][l])
        } else {
            "GEN".into()
        },
        sub: match mode {
            Mode::Osc => "oscillator",
            Mode::Wavetable => "wavetable",
            Mode::Sample => "sample",
            Mode::Granular => "granular",
        }
        .into(),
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
    let on = layers_on(j);
    let many = on.len() > 1;
    let mut out: Vec<Band> = on.into_iter().map(|l| gen_band(j, l, many)).collect();
    out.push(Band {
        name: "FILTER".into(),
        sub: "low-pass".into(),
        layer: None,
        mode: Mode::Osc,
        pts: lp_curve(j.n(p::CUTOFF), j.n(p::RESO)),
        knobs: vec![
            (p::CUTOFF, "Cutoff", false),
            (p::RESO, "Reso", false),
            (p::DRIVE, "Drive", false),
            (p::ENV, "Env", false),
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
            (p::LEVEL, "Level", false),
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
    let row = th.s(62.0);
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

/// L'en-tete d'une bande (la colonne de gauche de la maquette) : son nom en
/// petites capitales, son sous-titre ; une couche B ou C s'eteint d'ici.
fn band_head(b: &mut B, band: &Band, i: usize, x: f32, y: f32, w: f32, sel: bool) {
    let th = b.th;
    let p = crate::draw::pal(th);
    b.push(
        R::new(x - b.s(4.0), y, w, b.s(14.0)),
        Ctl::SourceBand(i as u8),
        Look::Text {
            s: band.name.clone(),
            font: F::Tiny,
            color: if sel { th.accent } else { p.bright },
            align: Align::Left,
        },
        if band.layer.is_some() {
            "This layer: the mode above and the sound are its own"
        } else {
            ""
        },
    );
    b.text(
        R::new(x - b.s(4.0), y + b.s(16.0), w, b.s(14.0)),
        &band.sub,
        F::Small,
        p.label.mix(th.bg, 0.2),
        Align::Left,
    );
    if let Some(l) = band.layer.filter(|&l| l > 0) {
        b.icon_btn(
            R::new(x - b.s(6.0), y + b.s(34.0), b.s(20.0), b.s(18.0)),
            Ctl::SourceLayerOff(l as u8),
            cp_ui::Icon::X,
            false,
            "Switch this layer off",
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
    let r = R::new(
        r.x + b.s(6.0),
        r.y + b.s(6.0),
        r.w - b.s(12.0),
        r.h - b.s(12.0),
    );
    let mut y = r.y;
    let present = layers_on(j);
    let sel = present
        .iter()
        .copied()
        .find(|&l| l == v.src_layer as usize)
        .unwrap_or(0);
    // La rangee du haut (la maquette) : ON, le mode de la couche choisie, son
    // son ; a droite, ajouter une couche, le nom du plugin.
    b.chip(
        R::new(r.x, y, b.s(40.0), bh),
        Ctl::SourceOn,
        "ON",
        j.enabled,
        true,
        "Turn CP Source on or off",
    );
    let mi = layer_param(sel, g::MODE);
    let mode = Mode::of(j.n(mi));
    let sx = r.x + b.s(44.0);
    let sw = b.s(246.0).min(r.w - b.s(44.0));
    b.seg(
        R::new(sx, y, sw, bh),
        &["OSC", "WAVE", "SAMPLE", "GRAIN"],
        Mode::ALL.iter().position(|m| *m == mode).unwrap_or(0),
        |i| Ctl::JsSet(SRC, mi, i as i32),
        &[
            "Oscillator: one shape that morphs (sine, triangle, saw, square)",
            "Wavetable: eight waves, glide from one to the next",
            "Sample: the sound played at the note's pitch",
            "Granular: grains of the sound",
        ],
    );
    let mut nx = sx + sw + b.s(6.0);
    let name = d.source_samples.get(sel).copied().unwrap_or("");
    if matches!(mode, Mode::Sample | Mode::Granular) || !name.is_empty() {
        let cw = b.s(180.0).min(r.right() - nx - b.s(150.0)).max(b.s(80.0));
        b.push(
            R::new(nx, y, cw, bh),
            Ctl::SourceSample(sel as u8),
            Look::Sample {
                name: if name.is_empty() {
                    "Drop a WAV".into()
                } else {
                    name.to_string()
                },
            },
            "The sound of this layer: drop a WAV on the WorkStation, or click to take the file selected in the browser",
        );
        nx += cw + b.s(6.0);
    }
    let _ = nx;
    let tag = "CP Source";
    let tagw = tw(th, tag);
    b.text(
        R::new(r.right() - tagw, y, tagw, bh),
        tag,
        F::Small,
        crate::draw::pal(th).label.mix(th.bg, 0.2),
        Align::Right,
    );
    if present.len() < LAYERS {
        let lw = b.s(66.0);
        b.chip(
            R::new(r.right() - tagw - lw - b.s(6.0), y, lw, bh),
            Ctl::SourceLayerAdd,
            "+ Layer",
            false,
            true,
            "Add a layer: up to three sounds on top of each other",
        );
    }
    y += bh + b.s(4.0);
    let all = bands(j);
    let how = arrange(th, r.w, r.h, all.len());
    let kw = b.s(54.0);
    let kh = b.s(58.0);
    let gap = b.s(4.0);
    // La place en trop va aux dessins (jamais entre les boutons).
    let n = all.len() as f32;
    let used = (y - r.y) + n * (kh + b.s(4.0)) + (n - 1.0) * gap;
    let extra = if how == Arrange::Bands {
        ((r.h - used) / n).clamp(0.0, b.s(60.0))
    } else {
        0.0
    };
    let open_i = (v.src_open as usize).min(all.len() - 1);
    for (i, band) in all.into_iter().enumerate() {
        let selected = band.layer == Some(sel) && present.len() > 1;
        let open = how != Arrange::Accordion || open_i == i;
        if !open {
            // Une ligne qui resume : le nom, une petite courbe, les valeurs.
            let lh = b.s(24.0);
            let lr = R::new(r.x, y, r.w, lh);
            b.push(
                lr,
                Ctl::SourceBand(i as u8),
                Look::Panel(Shade::Well),
                "Open this band",
            );
            b.text(
                R::new(r.x + b.s(8.0), y, b.s(72.0), lh),
                &band.name,
                F::Tiny,
                crate::draw::pal(th).bright,
                Align::Left,
            );
            let cr = R::new(r.x + b.s(84.0), y + b.s(4.0), b.s(80.0), lh - b.s(8.0));
            curve(b, cr, band.pts);
            b.text(
                R::new(r.x + b.s(172.0), y, r.w - b.s(180.0), lh),
                &band.summary,
                F::Small,
                th.text_dim,
                Align::Right,
            );
            y += lh + gap;
            continue;
        }
        let looped = band.layer.filter(|_| band.mode == Mode::Sample);
        let nk = band.knobs.len() + usize::from(looped.is_some());
        let knobs_w = kw * nk as f32;
        let hw = b.s(64.0);
        if how == Arrange::Stack {
            // L'en-tete, le dessin sur toute la largeur, les boutons dessous.
            let dh = if band.layer.is_some() {
                b.s(56.0)
            } else {
                b.s(40.0)
            };
            let h = b.s(20.0) + dh + b.s(4.0) + kh + b.s(4.0);
            b.panel(R::new(r.x, y, r.w, h), Shade::Well);
            b.push(
                R::new(r.x + b.s(8.0), y + b.s(2.0), r.w - b.s(16.0), b.s(16.0)),
                Ctl::SourceBand(i as u8),
                Look::Text {
                    s: format!("{}  {}", band.name, band.sub),
                    font: F::Tiny,
                    color: if selected {
                        th.accent
                    } else {
                        crate::draw::pal(th).bright
                    },
                    align: Align::Left,
                },
                "",
            );
            let dr = R::new(r.x + b.s(6.0), y + b.s(20.0), r.w - b.s(12.0), dh);
            curve(b, dr, band.pts);
            let ky = y + b.s(20.0) + dh + b.s(4.0);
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
            // serres a droite.
            let h = kh + b.s(4.0) + extra;
            b.panel(R::new(r.x, y, r.w, h), Shade::Well);
            if selected {
                b.push(
                    R::new(r.x, y, b.s(3.0), h),
                    Ctl::None,
                    Look::Panel(Shade::Flat(th.accent)),
                    "",
                );
            }
            band_head(b, &band, i, r.x + b.s(10.0), y + b.s(6.0), hw, selected);
            let kx = r.right() - b.s(4.0) - knobs_w;
            let dx = r.x + hw + b.s(6.0);
            let dr = R::new(
                dx,
                y + b.s(6.0),
                (kx - dx - b.s(6.0)).max(b.s(40.0)),
                h - b.s(12.0),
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
    y - r.y + b.s(12.0)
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
