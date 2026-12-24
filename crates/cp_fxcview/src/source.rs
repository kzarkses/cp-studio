//! L'onglet Source : CP Source, toujours. Une rangee du haut (ON, la gamme,
//! le choix des deux largeurs, la corbeille), puis PLAY (comment le son se
//! joue), les trois oscillateurs ([`crate::osc`], la maquette `Osc.dc.html` :
//! toujours la, d'une taille fixe), FILTER, AMP. Une bande : sa tete (nom,
//! sous-titre), son dessin (le seul qui s'etire), ses boutons, puis ses
//! interrupteurs et ses menus en rangees. PLAY, FILTER et AMP se rangent
//! selon la place :
//! - en bandes par defaut (une bande qui deborde passe a la ligne, comme une
//!   boite flexible : le dessin seul sur sa ligne s'etire) ;
//! - en accordeon quand la hauteur manque (les bandes fermees en une ligne
//!   qui resume ; un clic sur une tete l'ouvre ou la ferme) ;
//! - empilees quand la zone est etroite (le dessin dessus, les boutons
//!   dessous).
//!
//! Chaque controle tient un reglage du plugin (0..1) par les `Ctl` communs
//! (`Js`, `JsSet`, `JsToggle`, `JsMenu` sur `SRC`) ; les listes prennent
//! leurs noms dans `cp_source::enum_names`. Sans CP Source sur la piste, les
//! bandes montrent les defauts (`cp_source::PARAMS`), ON eteint, et chaque
//! geste rend le meme `Ctl` : le module pose CP Source, puis l'applique.

use std::sync::OnceLock;

use cp_gfx::text::Align;
use cp_source::{
    AMP_SYNC_NAMES, ANTI_ALIAS_NAMES, GATE_SYNC_NAMES, LAYERS, Mode, PARAMS, SCALE_NAMES,
    Wavetable, cutoff_hz, dh_s, enum_index, env_steps, fine_ct, g, gate_duty, gate_hz, gen_of,
    grain_ms, layer_param, layer_x, note_name, note_of, p, pitch_st, poly_of, time_s, unison_of, x,
    x_of, xfade_ms,
};

use crate::build::Item;
use crate::build::{B, Chip, Disp, F, Look, Shade, Tone};
use crate::panels::{Flow, SRC, secs};
use crate::{Ctl, Data, Js, R, View};

/// Les bandes de la Source, par un rang stable (le bit de
/// [`View::src_open`], le `Ctl::SourceBand` / `SourceFold` / `SourceOpen`).
pub mod band {
    pub const PLAY: u8 = 0;
    /// GEN A, B, C : `GEN + couche`.
    pub const GEN: u8 = 1;
    pub const FILTER: u8 = 4;
    pub const AMP: u8 = 5;
}

/// La couche d'une bande de generateur.
pub fn band_layer(id: u8) -> Option<usize> {
    (band::GEN..band::GEN + LAYERS as u8)
        .contains(&id)
        .then(|| (id - band::GEN) as usize)
}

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

/// La disposition qui tient dans `w` x `h` (pixels de la vue), d'apres la
/// hauteur de toutes les bandes rangees en lignes (`rows`) et empilees
/// (`stacked`) : etroite (moins de 460 px), empilee si elle tient ; sinon en
/// bandes si elles tiennent ; sinon l'accordeon.
pub(crate) fn arrange(th: &cp_ui::Theme, w: f32, h: f32, rows: f32, stacked: f32) -> Arrange {
    if w < th.s(460.0) {
        if stacked <= h {
            Arrange::Stack
        } else {
            Arrange::Accordion
        }
    } else if rows <= h {
        Arrange::Bands
    } else {
        Arrange::Accordion
    }
}

/// Un bouton tourne d'une bande : son reglage, son nom, bipolaire.
struct Knob {
    p: usize,
    label: &'static str,
    bip: bool,
}

fn kn(p: usize, label: &'static str) -> Knob {
    Knob {
        p,
        label,
        bip: false,
    }
}

fn kb(p: usize, label: &'static str) -> Knob {
    Knob {
        p,
        label,
        bip: true,
    }
}

/// Une case des rangees d'une bande (la maquette : un interrupteur, un menu
/// ou un choix segmente, 22 px).
enum Cell {
    Toggle {
        ctl: Ctl,
        label: &'static str,
        on: bool,
        tip: &'static str,
    },
    Menu {
        ctl: Ctl,
        label: String,
        tip: &'static str,
    },
    /// Les parts : (nom, choisie, controle, explication) ; `grid` : une
    /// largeur commune (la grille des filtres), sinon celle de chaque nom.
    Seg {
        parts: Vec<(&'static str, bool, Ctl, &'static str)>,
        grid: bool,
    },
}

/// Une bande : sa tete, son dessin, ses boutons, ses rangees, son resume.
struct Band {
    id: u8,
    name: String,
    sub: &'static str,
    disp: Disp,
    knobs: Vec<Knob>,
    rows: Vec<Vec<Cell>>,
    values: String,
}

/// Les reglages de CP Source quand elle n'est pas sur la piste : ses
/// defauts, eteinte.
pub(crate) fn defaults() -> Js {
    let v: Vec<f64> = PARAMS.iter().map(|(_, v)| *v).collect();
    Js {
        raw: v.clone(),
        norm: v,
        enabled: false,
    }
}

/// La case d'un reglage a liste.
fn idx(j: &Js, i: usize) -> usize {
    enum_index(i, j.n(i)).unwrap_or(0)
}

fn on(j: &Js, i: usize) -> bool {
    j.n(i) >= 0.5
}

fn signed(x: i64, unit: &str) -> String {
    if x > 0 {
        format!("+{x} {unit}")
    } else {
        format!("{x} {unit}")
    }
}

fn pct(v: f64) -> String {
    format!("{:.0} %", v * 100.0)
}

fn bi(v: f64) -> String {
    signed(((v - 0.5) * 200.0).round() as i64, "%")
}

/// Un gain lineaire en dB (la maquette : une decimale).
fn db(gain: f64) -> String {
    if gain < 0.005 {
        "-inf dB".into()
    } else {
        let d = 20.0 * gain.log10();
        let d = if d.abs() < 0.05 { 0.0 } else { d };
        if d > 0.0 {
            format!("+{d:.1} dB")
        } else {
            format!("{d:.1} dB")
        }
    }
}

/// La valeur lisible d'un bouton : les formats de la maquette
/// (`Knob.dc.html`) sur les vraies lois de CP Source. Un temps de l'AMP
/// cale au tempo se dit en pas de sa division.
pub(crate) fn val(j: &Js, i: usize) -> String {
    val_at(j, i, j.n(i))
}

/// La valeur lisible du reglage `i` s'il valait `v` (0..1) : le popover
/// d'un bouton module dit ainsi sa base, sa valeur jouee, sa portee.
pub(crate) fn val_at(j: &Js, i: usize, v: f64) -> String {
    if let Some((_, gi)) = gen_of(i) {
        return match gi {
            g::VOICES => format!("{}", unison_of(v)),
            g::PITCH => signed(pitch_st(v) as i64, "st"),
            g::SIZE => format!("{:.0} ms", grain_ms(v)),
            g::LEVEL => db(v),
            _ => pct(v),
        };
    }
    if let Some((_, k)) = x_of(i) {
        return match k {
            x::FINE => signed(fine_ct(v).round() as i64, "ct"),
            x::PAN => match ((v - 0.5) * 200.0).round() as i64 {
                0 => "C".into(),
                b if b < 0 => format!("L {}", -b),
                b => format!("R {b}"),
            },
            x::COLOR => bi(v),
            x::BASE => note_name(note_of(v)),
            x::XFADE => format!("{:.0} ms", xfade_ms(v)),
            _ => pct(v),
        };
    }
    let sync = idx(j, p::AMP_SYNC);
    let steps = |lo: usize| format!("{} × {}", env_steps(v, lo), AMP_SYNC_NAMES[sync.min(7)]);
    match i {
        p::CUTOFF => {
            let f = cutoff_hz(v);
            if f >= 10_000.0 {
                format!("{:.1} kHz", f / 1000.0)
            } else if f >= 1000.0 {
                format!("{:.2} kHz", f / 1000.0)
            } else {
                format!("{f:.0} Hz")
            }
        }
        p::ATTACK | p::DECAY | p::RELEASE if sync > 0 => steps(1),
        p::AMP_DELAY | p::AMP_HOLD if sync > 0 => steps(0),
        p::ATTACK | p::DECAY | p::RELEASE => secs(time_s(v)),
        p::AMP_DELAY | p::AMP_HOLD | p::GLIDE => secs(dh_s(v)),
        p::LEVEL => db(v),
        p::POLY => match poly_of(v) {
            1 => "Mono".into(),
            n => format!("{n}"),
        },
        p::BEND_RANGE => format!("±{:.0} st", (v * 24.0).round()),
        p::DRONE_NOTE => note_name(note_of(v)),
        p::GATE_RATE => {
            let f = gate_hz(v);
            if f < 1.0 {
                format!("{f:.2} Hz")
            } else {
                format!("{f:.1} Hz")
            }
        }
        p::GATE_DUTY => pct(gate_duty(v)),
        p::VEL_CUTOFF => bi(v),
        _ => pct(v),
    }
}

// ---------------------------------------------------------------------------
// Les dessins (la boite de 300 x 60 de la maquette, y vers le bas)

fn bx(x: f32) -> f32 {
    x / 300.0
}

fn by(y: f32) -> f32 {
    y / 60.0
}

/// Un bruit stable (le meme a chaque image).
pub(crate) fn hash(i: u32) -> f32 {
    (i.wrapping_mul(2_654_435_761) >> 16) as f32 / 65535.0 * 2.0 - 1.0
}

/// La forme qui se transforme a la phase `q` : sinus, triangle, scie, carre
/// (comme le moteur, sans l'adoucissement des bords).
pub(crate) fn morph(q: f64, shape: f64) -> f64 {
    let ph = q.rem_euclid(1.0);
    let s = shape.clamp(0.0, 1.0) * 3.0;
    let sine = || (std::f64::consts::TAU * ph).sin();
    let tri = || 1.0 - 4.0 * (ph - 0.5).abs();
    let saw = || 2.0 * ph - 1.0;
    let mix = |a: f64, b: f64, t: f64| a + (b - a) * t;
    match s {
        s if s < 1.0 => mix(sine(), tri(), s),
        s if s < 2.0 => mix(tri(), saw(), s - 1.0),
        s => mix(saw(), if ph < 0.5 { 1.0 } else { -1.0 }, s - 2.0),
    }
}

/// La table d'ondes a la phase `q`, gauchie.
pub(crate) fn table_at(q: f64, pos: f64, warp: f64) -> f64 {
    let ph = q.rem_euclid(1.0);
    let pw = if warp > 0.0 {
        ph.powf(1.0 + 3.0 * warp)
    } else {
        ph
    };
    table().at(pw, pos) as f64
}

/// Deux cycles d'un oscillateur, sa FM comprise, et son bruit : de 6 a 294,
/// 24 de part et d'autre du milieu.
fn osc_line(j: &Js, l: usize) -> Vec<(f32, f32)> {
    let shape = j.n(layer_param(l, g::SHAPE));
    let n = j.n(layer_x(l, x::NOISE)).clamp(0.0, 1.0) as f32;
    const N: usize = 192;
    crate::osc::fm_wave(j, l, 2.0, N, &|q| morph(q, shape))
        .into_iter()
        .enumerate()
        .map(|(i, w)| {
            let t = i as f32 / N as f32;
            let w = (w as f32).clamp(-1.0, 1.0) * (1.0 - n) + hash(i as u32) * n;
            (bx(6.0 + 288.0 * t), by(30.0 - 24.0 * w))
        })
        .collect()
}

/// Une image de la table d'ondes, en perspective (la maquette : la `f`-ieme
/// decalee vers la droite et de 4 vers le haut ; toutes dans la boite) ;
/// `w` : un tour de l'onde, en points d'egale distance.
fn wt_frame(f: f32, w: &[f64]) -> Vec<(f32, f32)> {
    let n = w.len().saturating_sub(1).max(1) as f32;
    let (x0, y0) = (14.0 + 17.0 * f, 44.0 - 4.0 * f);
    w.iter()
        .enumerate()
        .map(|(i, v)| {
            (
                bx(x0 + 154.0 * i as f32 / n),
                by(y0 - 12.0 * (*v as f32).clamp(-1.0, 1.0)),
            )
        })
        .collect()
}

/// Les cretes d'un son ramenees a `n` barres (la plus haute de chaque part).
fn bars_of(wave: &[f32], n: usize) -> Vec<f32> {
    if wave.is_empty() {
        return Vec::new();
    }
    (0..n)
        .map(|k| {
            let a = k * wave.len() / n;
            let b = ((k + 1) * wave.len() / n).max(a + 1).min(wave.len());
            wave[a..b].iter().fold(0.0f32, |m, v| m.max(v.abs()))
        })
        .collect()
}

pub(crate) fn gen_disp(j: &Js, l: usize, mode: Mode, wave: &[f32]) -> Disp {
    let q = |gi: usize| j.n(layer_param(l, gi));
    let xv = |k: usize| j.n(layer_x(l, k));
    let mut d = Disp::default();
    match mode {
        Mode::Osc => {
            d.dim = vec![vec![(0.0, 0.5), (1.0, 0.5)]];
            d.line = osc_line(j, l);
        }
        Mode::Wavetable => {
            let (pos, warp) = (q(g::POSITION), q(g::WARP));
            let cur = pos as f32 * 7.0;
            for f in (0..8).rev() {
                if (f as f32 - cur).abs() >= 0.5 {
                    let w: Vec<f64> = (0..=64)
                        .map(|i| table_at(i as f64 / 64.0, f as f64 / 7.0, 0.0))
                        .collect();
                    d.dim.push(wt_frame(f as f32, &w));
                }
            }
            let w = crate::osc::fm_wave(j, l, 1.0, 96, &|q| table_at(q, pos, warp));
            d.line = wt_frame(cur, &w);
        }
        Mode::Sample => {
            d.bars = bars_of(wave, 90);
            let s = q(g::START) as f32;
            let e = (s + q(g::LENGTH) as f32).min(1.0);
            d.region = Some((s, e));
            d.marks = vec![(s, 0.0, 1.0), (e, 0.0, 1.0)];
            if q(g::LOOP) >= 0.5 {
                let (ls, le) = (xv(x::LOOP_START) as f32, xv(x::LOOP_END) as f32);
                crate::osc::loop_lines(&mut d, s, e, ls, le, xv(x::XFADE) as f32);
            }
        }
        Mode::Granular => {
            d.bars = bars_of(wave, 90);
            d.bars_dim = true;
            let (pos, size, spray) = (q(g::POSITION) as f32, q(g::SIZE) as f32, q(g::SPRAY));
            const RR: [f32; 16] = [
                0.1, 0.9, 0.4, 0.7, 0.2, 0.55, 0.85, 0.3, 0.65, 0.05, 0.45, 0.95, 0.25, 0.75, 0.5,
                0.15,
            ];
            let half = 0.02 + 0.3 * spray as f32;
            for (i, r) in RR.iter().enumerate() {
                let xg = (pos + (r - 0.5) * 2.0 * half).clamp(0.01, 0.99);
                let yg = by(8.0 + ((i * 37) % 44) as f32);
                d.dots
                    .push((xg, yg, (1.5 + (i % 3) as f32) * (0.6 + 0.8 * size)));
            }
            d.marks = vec![(pos, 0.0, 1.0)];
        }
    }
    d
}

/// La reponse du filtre (20 Hz a 20 kHz) : 0 dB a 14, -48 dB en bas, la
/// resonance au-dessus ; le repere ambre a la coupure.
fn filter_disp(j: &Js) -> Disp {
    let t = idx(j, p::FILTER_TYPE);
    let cut = j.n(p::CUTOFF);
    let fc = cutoff_hz(cut);
    let q = 1.0 / (2.0 - 1.98 * j.n(p::RESO).clamp(0.0, 1.0));
    let mut d = Disp::default();
    if t == 5 {
        d.line = vec![(0.0, 0.5), (1.0, 0.5)];
        return d;
    }
    d.line = (0..=128)
        .map(|i| {
            let tt = i as f64 / 128.0;
            let xr = 20.0 * 1000f64.powf(tt) / fc;
            let den = ((1.0 - xr * xr).powi(2) + (xr / q).powi(2))
                .sqrt()
                .max(1e-9);
            let mag = match t {
                0 => 1.0 / den,
                1 => (1.0 / den).powi(2),
                2 => (xr / q) / den,
                3 => xr * xr / den,
                _ => (1.0 - xr * xr).abs() / den,
            };
            let dbv = 20.0 * mag.max(1e-6).log10();
            let y = (14.0 - dbv * 44.0 / 48.0).clamp(2.0, 58.0);
            (tt as f32, by(y as f32))
        })
        .collect();
    d.marks = vec![(cut as f32, 0.0, 1.0)];
    d
}

/// Le petit dessin de l'ampli (la ligne d'une bande fermee, le noeud de
/// PATCH) : la forme qui joue (generee, ou dessinee), sa tenue, et ce qui
/// joue.
fn amp_disp(j: &Js, d: &Data) -> Disp {
    let e = crate::amp::effective(d, j);
    let out = j.n(p::ENV_OUT) as f32;
    Disp {
        line: crate::amp::small_line(&e),
        level: (out > 0.001).then(|| by(58.0 - 54.0 * out.min(1.0))),
        ..Disp::default()
    }
}

/// PLAY : seize cases (les voix permises posees, celles qui sonnent en
/// accent) ou, en bourdon, la porte rythmique.
fn play_disp(j: &Js, drone: bool) -> Disp {
    let mut d = Disp::default();
    if !drone {
        let allowed = poly_of(j.n(p::POLY)) as u8;
        let sounding = (j.n(p::VOICES_OUT) * 16.0).round().clamp(0.0, 16.0) as u8;
        d.cells = Some((16, allowed, sounding));
    } else if on(j, p::GATE) {
        let duty = gate_duty(j.n(p::GATE_DUTY)) as f32;
        let per = 300.0 / 8.0;
        let open = (duty * per).clamp(7.0, per - 2.0);
        let mut pts = vec![(0.0, by(54.0))];
        for i in 0..8 {
            let x0 = i as f32 * per;
            pts.push((bx(x0 + 2.0), by(54.0)));
            pts.push((bx(x0 + 4.0), by(8.0)));
            pts.push((bx(x0 + open * 0.85), by(14.0)));
            pts.push((bx(x0 + open), by(54.0)));
        }
        pts.push((1.0, by(54.0)));
        d.line = pts;
    } else {
        d.line = vec![
            (0.0, by(54.0)),
            (bx(20.0), by(8.0)),
            (bx(60.0), by(14.0)),
            (1.0, by(14.0)),
        ];
    }
    d
}

// ---------------------------------------------------------------------------
// Les bandes

fn play_band(j: &Js) -> Band {
    let drone = idx(j, p::TRIGGER) == 1;
    let seg = Cell::Seg {
        parts: vec![
            (
                "NOTES",
                !drone,
                Ctl::JsSet(SRC, p::TRIGGER, 0),
                "Played by notes (MIDI, sequencer, keyboard)",
            ),
            (
                "DRONE",
                drone,
                Ctl::JsSet(SRC, p::TRIGGER, 1),
                "Continuous: it sounds without a note",
            ),
        ],
        grid: false,
    };
    let aa = Cell::Menu {
        ctl: Ctl::JsMenu(SRC, p::ANTI_ALIAS),
        label: format!("AA {}", ANTI_ALIAS_NAMES[idx(j, p::ANTI_ALIAS).min(2)]),
        tip: "Anti-aliasing: Off, On, High (oversampled)",
    };
    if !drone {
        Band {
            id: band::PLAY,
            name: "PLAY".into(),
            sub: "notes",
            disp: play_disp(j, false),
            // Vel est dans l'AMP (la note douce s'y dessine).
            knobs: vec![
                kn(p::POLY, "Poly"),
                kn(p::GLIDE, "Glide"),
                kn(p::BEND_RANGE, "Bend"),
            ],
            rows: vec![
                vec![
                    seg,
                    Cell::Toggle {
                        ctl: Ctl::JsToggle(SRC, p::HOLD),
                        label: "HOLD",
                        on: on(j, p::HOLD),
                        tip: "Hold a note (try the sound without a keyboard)",
                    },
                ],
                vec![
                    Cell::Toggle {
                        ctl: Ctl::JsToggle(SRC, p::LEGATO),
                        label: "LEGATO",
                        on: on(j, p::LEGATO),
                        tip: "Mono: the next note glides without a new attack",
                    },
                    aa,
                    Cell::Menu {
                        ctl: Ctl::SourceMore,
                        label: "···".into(),
                        tip: "Glide: Legato or Always · Priority: Last, Low, High · Phase: Random, Reset, Free",
                    },
                ],
            ],
            values: format!(
                "{} · glide {}",
                match poly_of(j.n(p::POLY)) {
                    1 => "Mono".to_string(),
                    n => format!("{n} voices"),
                },
                val(j, p::GLIDE)
            ),
        }
    } else {
        let gs = idx(j, p::GATE_SYNC).min(GATE_SYNC_NAMES.len() - 1);
        let keys = idx(j, p::DRONE_PITCH) == 1;
        Band {
            id: band::PLAY,
            name: "PLAY".into(),
            sub: "drone",
            disp: play_disp(j, true),
            // En Keys, la hauteur vient des notes jouees : pas de bouton Note.
            knobs: if keys {
                vec![
                    kn(p::GATE_RATE, "Rate"),
                    kn(p::GATE_DUTY, "Duty"),
                    kn(p::GLIDE, "Glide"),
                ]
            } else {
                vec![
                    kn(p::DRONE_NOTE, "Note"),
                    kn(p::GATE_RATE, "Rate"),
                    kn(p::GATE_DUTY, "Duty"),
                    kn(p::GLIDE, "Glide"),
                ]
            },
            rows: vec![
                vec![
                    seg,
                    Cell::Menu {
                        ctl: Ctl::JsMenu(SRC, p::GATE_SYNC),
                        label: GATE_SYNC_NAMES[gs].into(),
                        tip: "Gate locked to the tempo: Free, 1/32 … 1 bar",
                    },
                ],
                vec![
                    Cell::Toggle {
                        ctl: Ctl::JsToggle(SRC, p::GATE),
                        label: "GATE",
                        on: on(j, p::GATE),
                        tip: "Rhythmic gate",
                    },
                    Cell::Toggle {
                        ctl: Ctl::JsSet(SRC, p::DRONE_PITCH, if keys { 0 } else { 1 }),
                        label: "KEYS",
                        on: keys,
                        tip: "Keys: silent until you play; the notes played are held, a chord gives a chord",
                    },
                    aa,
                ],
            ],
            values: format!(
                "{} · {} · {}",
                if keys {
                    "keys".to_string()
                } else {
                    val(j, p::DRONE_NOTE)
                },
                if gs > 0 {
                    GATE_SYNC_NAMES[gs].to_string()
                } else {
                    val(j, p::GATE_RATE)
                },
                val(j, p::GATE_DUTY)
            ),
        }
    }
}

fn filter_band(j: &Js) -> Band {
    let t = idx(j, p::FILTER_TYPE);
    const FT: [&str; 6] = ["LP", "24", "BP", "HP", "NT", "OFF"];
    const TIP: [&str; 6] = [
        "Low-pass 12 dB",
        "Low-pass 24 dB",
        "Band-pass",
        "High-pass",
        "Notch",
        "No filter",
    ];
    let seg = |a: usize| Cell::Seg {
        parts: (a..a + 3)
            .map(|i| {
                (
                    FT[i],
                    t == i,
                    Ctl::JsSet(SRC, p::FILTER_TYPE, i as i32),
                    TIP[i],
                )
            })
            .collect(),
        grid: true,
    };
    Band {
        id: band::FILTER,
        name: "FILTER".into(),
        sub: [
            "low-pass",
            "low-pass 24",
            "band-pass",
            "high-pass",
            "notch",
            "no filter",
        ][t.min(5)],
        disp: filter_disp(j),
        knobs: vec![
            kn(p::CUTOFF, "Cutoff"),
            kn(p::RESO, "Reso"),
            kn(p::DRIVE, "Drive"),
            kn(p::ENV, "Env"),
            kn(p::KEY_TRACK, "Key"),
            kb(p::VEL_CUTOFF, "Vel"),
        ],
        rows: vec![vec![seg(0)], vec![seg(3)]],
        values: format!("{} · {}", val(j, p::CUTOFF), val(j, p::RESO)),
    }
}

/// Les boutons de l'ampli, dans l'ordre de la maquette (une grille de
/// trois : Delay A Hold, D S R, Level Click Vel) : des raccourcis sur sa
/// forme.
pub(crate) const AMP_KNOBS: [(usize, &str, &str); 9] = [
    (
        p::AMP_DELAY,
        "Delay",
        "Delay: a flat start, inserted once above zero",
    ),
    (p::ATTACK, "A", "A: stretches the segments before the peak"),
    (
        p::AMP_HOLD,
        "Hold",
        "Hold: a flat top, inserted once above zero",
    ),
    (
        p::DECAY,
        "D",
        "D: stretches the segments between the peak and the SUSTAIN point",
    ),
    (
        p::SUSTAIN,
        "S",
        "S: the level of the SUSTAIN point (the points of D and R follow)",
    ),
    (
        p::RELEASE,
        "R",
        "R: stretches the segments after the note ends",
    ),
    (p::LEVEL, "Level", "Level: the height of the whole shape"),
    (
        p::CLICK,
        "Click",
        "Click: a spike at the start of the attack",
    ),
    (
        p::VEL_AMP,
        "Vel",
        "Vel: a soft note follows the dotted shape",
    ),
];

/// Les rangees de l'ampli (la maquette : sous ses boutons, une rangee).
fn amp_cells(j: &Js) -> Vec<Cell> {
    let sync = idx(j, p::AMP_SYNC).min(7);
    vec![
        Cell::Menu {
            ctl: Ctl::JsMenu(SRC, p::AMP_SYNC),
            label: AMP_SYNC_NAMES[sync].into(),
            tip: "Times locked to the tempo: Free, 1/32 … 2 bars",
        },
        Cell::Toggle {
            ctl: Ctl::JsToggle(SRC, p::AUTO_GAIN),
            label: "AUTO",
            on: on(j, p::AUTO_GAIN),
            tip: "Auto gain: the sum of the layers does not clip",
        },
    ]
}

fn amp_band(j: &Js, d: &Data) -> Band {
    Band {
        id: band::AMP,
        name: "AMP".into(),
        sub: "envelope",
        disp: amp_disp(j, d),
        knobs: AMP_KNOBS.iter().map(|(i, l, _)| kn(*i, l)).collect(),
        rows: vec![amp_cells(j)],
        values: format!(
            "{} · {} · {} · {}",
            val(j, p::ATTACK),
            val(j, p::DECAY),
            val(j, p::SUSTAIN),
            val(j, p::RELEASE)
        ),
    }
}

/// Le resume de la Source (le noeud de PATCH) : chaque oscillateur qui
/// s'entend, FILTER et AMP, leur sous-titre court et leur petit dessin.
pub(crate) fn summary(d: &Data) -> Vec<(String, &'static str, Disp)> {
    let def = defaults();
    let j = d.source.unwrap_or(&def);
    let mut out: Vec<(String, &'static str, Disp)> = crate::osc::heard(j)
        .into_iter()
        .map(|l| {
            let mode = Mode::of(j.n(layer_param(l, g::MODE)));
            (
                format!("OSC {}", ["A", "B", "C"][l]),
                match mode {
                    Mode::Osc => "osc",
                    Mode::Wavetable => "wave",
                    Mode::Sample => "sample",
                    Mode::Granular => "grain",
                },
                gen_disp(j, l, mode, d.source_waves[l]),
            )
        })
        .collect();
    let f = filter_band(j);
    let sub = ["LP 12", "LP 24", "BP", "HP", "notch", "off"][idx(j, p::FILTER_TYPE).min(5)];
    out.push((f.name, sub, f.disp));
    let a = amp_band(j, d);
    out.push((a.name, "env", a.disp));
    for o in &mut out {
        o.2.small = true;
    }
    out
}

// ---------------------------------------------------------------------------
// La mise en place

/// Les mesures de la maquette, a l'echelle.
struct M {
    /// Un bouton : 54 x 58, 2 px entre eux.
    kw: f32,
    kh: f32,
    kg: f32,
    /// Entre les parts d'une bande : 6 ; sa marge : 2 / 6 et son bord.
    gap: f32,
    pad_x: f32,
    pad_y: f32,
    /// Une case : 22 ; 4 px entre les cases et les rangees.
    ch: f32,
    cg: f32,
    /// La colonne de tete : 64 ; une ligne de 10 px : 13.
    head_w: f32,
    line: f32,
    /// Le dessin : 160 de base, 56 de haut (empile : 44).
    disp_w: f32,
    disp_h: f32,
}

fn metrics(b: &B) -> M {
    M {
        kw: b.s(54.0),
        kh: b.s(58.0),
        kg: b.tk.sp.x2,
        gap: b.tk.sp.x6,
        pad_x: b.tk.sp.x6,
        pad_y: b.tk.sp.x2,
        ch: b.tk.h.md,
        cg: b.tk.sp.x4,
        head_w: b.s(64.0),
        line: b.s(13.0),
        disp_w: b.s(160.0),
        disp_h: b.s(56.0),
    }
}

/// Les largeurs des parts d'une case (un interrupteur, un menu : une part).
fn cell_ws(b: &B, c: &Cell) -> Vec<f32> {
    match c {
        Cell::Toggle { label, .. } => b.seg_widths(&[*label], F::Seg, 8.0),
        Cell::Menu { label, .. } => vec![b.menu_w(label)],
        Cell::Seg { parts, grid } => {
            let labels: Vec<&str> = parts.iter().map(|p| p.0).collect();
            let ws = b.seg_widths(&labels, F::Seg, 8.0);
            if *grid {
                // La grille des filtres : une largeur pour les six.
                let all = b.seg_widths(&["LP", "24", "BP", "HP", "NT", "OFF"], F::Seg, 8.0);
                let m = all.iter().fold(0.0f32, |a, b| a.max(*b));
                vec![m; ws.len()]
            } else {
                ws
            }
        }
    }
}

/// La taille des rangees d'une bande.
fn tail_size(b: &B, m: &M, rows: &[Vec<Cell>]) -> (f32, f32) {
    if rows.is_empty() {
        return (0.0, 0.0);
    }
    let w = rows
        .iter()
        .map(|row| {
            let n = row.len() as f32;
            row.iter()
                .map(|c| cell_ws(b, c).iter().sum::<f32>())
                .sum::<f32>()
                + m.cg * (n - 1.0).max(0.0)
        })
        .fold(0.0f32, f32::max);
    let n = rows.len() as f32;
    (w, n * m.ch + (n - 1.0) * m.cg)
}

/// Le bloc des boutons dans `w` : (largeur, hauteur, par rangee).
fn knob_block(m: &M, n: usize, w: f32) -> (f32, f32, usize) {
    if n == 0 {
        return (0.0, 0.0, 1);
    }
    let per = (((w + m.kg) / (m.kw + m.kg)).floor() as usize).clamp(1, n);
    let rows = n.div_ceil(per) as f32;
    (
        per as f32 * m.kw + (per as f32 - 1.0) * m.kg,
        rows * m.kh + (rows - 1.0) * m.kg,
        per,
    )
}

/// Ou se pose chaque part d'une bande (depuis son coin, bord compris).
struct Geo {
    h: f32,
    head: R,
    disp: R,
    knobs: (f32, f32, usize),
    tail: (f32, f32),
}

/// La tete en colonne : (chevron de 10), nom, sous-titre ; 4 px entre.
fn head_h(b: &B, m: &M, chev: bool) -> f32 {
    let g4 = b.tk.sp.x4;
    let mut h = m.line + g4 + m.line;
    if chev {
        h += b.s(10.0) + g4;
    }
    h
}

/// Les rangees se glissent-elles au bout de la derniere rangee de boutons
/// (quand les boutons passent a la ligne) ? Rend la largeur de celle-ci.
fn tuck(m: &M, n: usize, per: usize, inner: f32, tail: (f32, f32)) -> Option<f32> {
    let rows = n.div_ceil(per.max(1));
    let last = (n - per * (rows.max(1) - 1)) as f32;
    let lw = last * m.kw + (last - 1.0).max(0.0) * m.kg;
    (rows > 1 && tail.0 > 0.0 && lw + m.gap + tail.0 <= inner && tail.1 <= m.kh).then_some(lw)
}

/// Une bande en lignes (la boite flexible de la maquette) : la tete, le
/// dessin, les boutons, les rangees, dans cet ordre ; une part qui ne tient
/// plus passe a la ligne ; le dessin s'etire sur la sienne. Des boutons qui
/// passent a la ligne gardent les rangees au bout de leur derniere ligne.
fn row_geo(b: &B, m: &M, bd: &Band, w: f32, chev: bool, disp_h: f32) -> Geo {
    let inner = (w - 2.0 * (m.pad_x + 1.0)).max(m.kw);
    let (tw, th) = tail_size(b, m, &bd.rows);
    let (kw, kh, per) = knob_block(m, bd.knobs.len(), inner);
    let tucked = tuck(m, bd.knobs.len(), per, inner, (tw, th));
    let hh = head_h(b, m, chev);
    // (largeur de base, hauteur, s'etire)
    let mut parts = vec![
        (m.head_w, hh, false),
        (m.disp_w, disp_h, true),
        (kw, kh, false),
    ];
    if !bd.rows.is_empty() && tucked.is_none() {
        parts.push((tw, th, false));
    }
    let mut lines: Vec<Vec<usize>> = Vec::new();
    let mut used = 0.0;
    for (i, (pw, _, _)) in parts.iter().enumerate() {
        match lines.last_mut() {
            Some(cur) if used + m.gap + pw <= inner => {
                used += m.gap + pw;
                cur.push(i);
            }
            _ => {
                lines.push(vec![i]);
                used = *pw;
            }
        }
    }
    let mut rects = vec![R::default(); parts.len()];
    let mut y = 1.0 + m.pad_y;
    for line in &lines {
        let fixed: f32 = line
            .iter()
            .filter(|&&i| !parts[i].2)
            .map(|&i| parts[i].0)
            .sum::<f32>()
            + m.gap * (line.len() as f32 - 1.0);
        let lh = line.iter().map(|&i| parts[i].1).fold(0.0f32, f32::max);
        let mut x = 1.0 + m.pad_x;
        for &i in line {
            let pw = if parts[i].2 {
                (inner - fixed).max(m.disp_w.min(inner) * 0.75)
            } else {
                parts[i].0
            };
            let ph = parts[i].1;
            rects[i] = R::new(x, y + ((lh - ph) / 2.0).round(), pw, ph);
            x += pw + m.gap;
        }
        y += lh + m.gap;
    }
    let h = y - m.gap + m.pad_y + 1.0;
    let tail = match tucked {
        Some(lw) => {
            let rows = bd.knobs.len().div_ceil(per.max(1)) as f32;
            (
                rects[2].x + lw + m.gap,
                rects[2].y + (rows - 1.0) * (m.kh + m.kg) + ((m.kh - th) / 2.0).round(),
            )
        }
        None => rects.get(3).map_or((0.0, 0.0), |r| (r.x, r.y)),
    };
    Geo {
        h,
        head: rects[0],
        disp: rects[1],
        knobs: (rects[2].x, rects[2].y, per),
        tail,
    }
}

/// Une bande empilee (etroite) : la tete en ligne, le dessin sur toute la
/// largeur (`extra` en plus), les boutons, les rangees.
fn stack_geo(b: &B, m: &M, bd: &Band, w: f32, extra: f32) -> Geo {
    let inner = (w - 2.0 * (m.pad_x + 1.0)).max(m.kw);
    let x0 = 1.0 + m.pad_x;
    let mut y = 1.0 + m.pad_y;
    let hh = b.s(16.0);
    let head = R::new(x0, y, inner, hh);
    y += hh + m.gap;
    let dh = b.s(44.0) + extra;
    let disp = R::new(x0, y, inner, dh);
    y += dh + m.gap;
    let (_, kh, per) = knob_block(m, bd.knobs.len(), inner);
    let knobs = (x0, y, per);
    let ts = tail_size(b, m, &bd.rows);
    let mut tail = (x0, y + kh);
    if let Some(lw) = tuck(m, bd.knobs.len(), per, inner, ts) {
        tail = (
            x0 + lw + m.gap,
            y + kh - m.kh + ((m.kh - ts.1) / 2.0).round(),
        );
        y += kh;
    } else {
        y += kh;
        if !bd.rows.is_empty() {
            y += m.gap;
            tail = (x0, y);
            y += ts.1;
        }
    }
    Geo {
        h: y + m.pad_y + 1.0,
        head,
        disp,
        knobs,
        tail,
    }
}

/// La tete d'une bande (nom, sous-titre, chevron, x) et sa cible.
fn place_head(b: &mut B, bd: &Band, r: R, row: bool, chev: Option<bool>, ctl: Ctl) {
    let tk = b.tk;
    let c = tk.c;
    if ctl != Ctl::None {
        b.push(r, ctl, Look::Panel(Shade::Nothing), "");
    }
    let g4 = tk.sp.x4;
    let nw = tk.text_w(F::Band, &bd.name).ceil() + 2.0;
    let sw = tk.text_w(F::Small, bd.sub).ceil() + 2.0;
    let cs = b.s(10.0);
    if row {
        // En ligne : (chevron) nom sous-titre.
        let mut x = r.x;
        let cy = r.cy();
        if let Some(open) = chev {
            b.push(
                R::new(x, (cy - cs / 2.0).round(), cs, cs),
                Ctl::None,
                Look::Glyph {
                    icon: if open {
                        cp_ui::Icon::ChevronDown
                    } else {
                        cp_ui::Icon::ChevronRight
                    },
                    color: c.dim,
                },
                "",
            );
            x += cs + g4;
        }
        b.text(
            R::new(x, r.y, nw, r.h),
            &bd.name,
            F::Band,
            c.bright,
            Align::Left,
        );
        x += nw + g4;
        b.text(
            R::new(x, r.y, sw, r.h),
            bd.sub,
            F::Small,
            c.dim,
            Align::Left,
        );
        return;
    }
    // En colonne (64 px) : (chevron), le nom, le sous-titre.
    let line = b.s(13.0);
    let mut y = r.y;
    if let Some(open) = chev {
        b.push(
            R::new(r.x, y, cs, cs),
            Ctl::None,
            Look::Glyph {
                icon: if open {
                    cp_ui::Icon::ChevronDown
                } else {
                    cp_ui::Icon::ChevronRight
                },
                color: c.dim,
            },
            "",
        );
        y += cs + g4;
    }
    b.text(
        R::new(r.x, y, r.w, line),
        &bd.name,
        F::Band,
        c.bright,
        Align::Left,
    );
    y += line + g4;
    b.text(
        R::new(r.x, y, r.w, line),
        bd.sub,
        F::Small,
        c.dim,
        Align::Left,
    );
}

/// Les boutons d'une bande, `per` par rangee ;
/// estompes quand ils sont sans effet (leur infobulle dit pourquoi).
fn place_knobs(b: &mut B, d: &Data, j: &Js, m: &M, bd: &Band, at: (f32, f32), per: usize) {
    let (x, y) = at;
    let is_moved = |i: usize| crate::osc::moved(d.t, d.guids.source.as_deref(), i);
    let lv = crate::osc::Live {
        j,
        moved: &is_moved,
    };
    for (i, k) in bd.knobs.iter().enumerate() {
        let (cx, row) = (i % per.max(1), i / per.max(1));
        let idle = lv.idle(k.p);
        b.knob(
            R::new(
                x + (m.kw + m.kg) * cx as f32,
                y + (m.kh + m.kg) * row as f32,
                m.kw,
                m.kh,
            ),
            Ctl::Js(SRC, k.p),
            j.n(k.p),
            k.label,
            &val(j, k.p),
            true,
            k.bip,
            idle.unwrap_or("Drop a source here to modulate it"),
        );
        if let Some(Look::Knob { dim, .. }) = b.items.last_mut().map(|i| &mut i.look) {
            *dim = idle.is_some();
        }
    }
}

/// Les rangees d'une bande : les cases a gauche, 4 px entre elles.
fn place_rows(b: &mut B, m: &M, bd: &Band, x: f32, y: f32) {
    let mut yy = y;
    for row in &bd.rows {
        let mut xx = x;
        for cell in row {
            let ws = cell_ws(b, cell);
            match cell {
                Cell::Toggle {
                    ctl,
                    label,
                    on,
                    tip,
                } => b.chip_k(
                    R::new(xx, yy, ws[0], m.ch),
                    ctl.clone(),
                    label,
                    *on,
                    true,
                    Chip::Caps,
                    tip,
                ),
                Cell::Menu { ctl, label, tip } => b.menu(
                    R::new(xx, yy, ws[0], m.ch),
                    ctl.clone(),
                    label,
                    false,
                    true,
                    tip,
                ),
                Cell::Seg { parts, .. } => {
                    let labels: Vec<(Option<cp_ui::Icon>, &str)> =
                        parts.iter().map(|p| (None, p.0)).collect();
                    let tips: Vec<&str> = parts.iter().map(|p| p.3).collect();
                    let sel = parts.iter().position(|p| p.1).unwrap_or(usize::MAX);
                    b.seg_at(
                        xx,
                        yy,
                        m.ch,
                        &labels,
                        &ws,
                        sel,
                        |i| parts[i].2.clone(),
                        &tips,
                        F::Seg,
                    );
                }
            }
            xx += ws.iter().sum::<f32>() + m.cg;
        }
        yy += m.ch + m.cg;
    }
}

/// La rangee du haut : ON, la gamme de SNAP (la meme pour les trois) ; a
/// droite, les deux largeurs, la corbeille. Rend son bas.
fn top_row(b: &mut B, d: &Data, j: &Js, r: R, cards: bool) -> f32 {
    let tk = b.tk;
    let bh = tk.h.md;
    let g4 = tk.sp.x4;
    let present = d.source.is_some();
    let mut fl = Flow::new(r.x, r.y, r.w, bh, g4);
    let onw = b.seg_widths(&["ON"], F::Seg, 10.0)[0];
    b.chip_k(
        fl.place(onw),
        Ctl::SourceOn,
        "ON",
        present && j.enabled,
        true,
        Chip::Caps,
        if present {
            "Turn the Source on or off"
        } else {
            "The Source is not on this track yet: any change here puts it there"
        },
    );
    let sc = idx(j, p::SCALE).min(SCALE_NAMES.len() - 1);
    let root = cp_source::ROOT_NAMES[idx(j, p::SCALE_ROOT).min(11)];
    let scale = match sc {
        0 => "Scale".into(),
        1 => "Chromatic".into(),
        _ => format!("{root} {}", SCALE_NAMES[sc]),
    };
    let mw = b.menu_w(&scale);
    b.menu(
        fl.place(mw),
        Ctl::JsMenu(SRC, p::SCALE),
        &scale,
        false,
        true,
        "The scale and its root, for every SNAP",
    );
    let lw = b.s(56.0);
    let trash = if present { g4 + bh } else { 0.0 };
    let rw = lw + trash;
    let (x, y) = if fl.room() >= rw {
        (r.right() - rw, fl.y)
    } else {
        (r.right() - rw, fl.bottom() + g4)
    };
    crate::osc::layout_seg(b, x, y, bh, cards);
    if present {
        b.button_ex(
            R::new(r.right() - bh, y, bh, bh),
            Ctl::SourceRemove,
            "",
            Some(cp_ui::Icon::Trash),
            false,
            true,
            Tone::Quiet,
            "Remove the Source from the track (Ctrl+Z brings it back)",
        );
    }
    y + bh
}

pub(crate) fn panel(b: &mut B, v: &View, d: &Data, r: R) -> f32 {
    let th = b.th;
    let tk = b.tk;
    b.push(r, Ctl::None, Look::Clip(3), "");
    b.clip = Some(3);
    b.dy = v.scroll[3];
    let fallback;
    let j: &Js = match d.source {
        Some(j) => j,
        None => {
            fallback = defaults();
            &fallback
        }
    };
    let r = r.inset(tk.inset.panel);
    let osc = crate::osc::plan(b, r.w, v.osc_cards);
    let mut y = top_row(b, d, j, r, osc.cards) + tk.sp.x4;
    let all = [play_band(j), filter_band(j), amp_band(j, d)];
    let m = metrics(b);
    let gap = tk.sp.x4;
    // Les oscillateurs gardent leur taille : le reste se partage la place.
    let gaps = gap * all.len() as f32 + osc.total;
    let avail = r.bottom() - y;
    // La bande AMP a sa disposition (`amp_geo`), la meme partout.
    let is_amp = |bd: &Band| bd.id == band::AMP;
    let rows: f32 = all
        .iter()
        .map(|bd| match is_amp(bd) {
            true => amp_geo(b, &m, bd, r.w, 0.0).h,
            false => row_geo(b, &m, bd, r.w, false, m.disp_h).h,
        })
        .sum::<f32>()
        + gaps;
    let stacked: f32 = all
        .iter()
        .map(|bd| match is_amp(bd) {
            true => amp_geo(b, &m, bd, r.w, 0.0).h,
            false => stack_geo(b, &m, bd, r.w, 0.0).h,
        })
        .sum::<f32>()
        + gaps;
    let how = arrange(th, r.w, avail, rows, stacked);
    let is_open = |bd: &Band| how != Arrange::Accordion || v.src_open & (1 << bd.id) != 0;
    // La place en trop va aux dessins des bandes ouvertes (jamais entre les
    // boutons), 60 px au plus chacun.
    let used = match how {
        Arrange::Bands => rows,
        Arrange::Stack => stacked,
        Arrange::Accordion => {
            all.iter()
                .map(|bd| {
                    if !is_open(bd) {
                        b.s(24.0)
                    } else if is_amp(bd) {
                        amp_geo(b, &m, bd, r.w, 0.0).h
                    } else {
                        row_geo(b, &m, bd, r.w, true, m.disp_h).h
                    }
                })
                .sum::<f32>()
                + gaps
        }
    };
    let n_open = all.iter().filter(|bd| is_open(bd)).count().max(1) as f32;
    let extra = ((avail - used) / n_open).clamp(0.0, b.s(60.0)).floor();
    // Le puits de l'AMP prend ce que les autres laissent (la maquette : la
    // bande ouverte s'etire, son puits avec elle).
    let amp_open = all.iter().any(|bd| is_amp(bd) && is_open(bd));
    let amp_extra = if amp_open {
        (avail - used - extra * (n_open - 1.0))
            .clamp(0.0, b.s(600.0))
            .floor()
    } else {
        0.0
    };
    for bd in &all {
        // Les oscillateurs, entre PLAY et FILTER.
        if bd.id == band::FILTER {
            crate::osc::place(b, d, j, R::new(r.x, y, r.w, osc.total), &osc);
            y += osc.total + gap;
        }
        if !is_open(bd) {
            let dot = crate::shapes::amp_source(d).filter(|_| is_amp(bd));
            y += closed_line(b, bd, r, y, dot) + gap;
            continue;
        }
        if is_amp(bd) {
            let fold = how == Arrange::Accordion;
            y += place_amp_band(b, v, d, j, &m, bd, r, y, fold, amp_extra) + gap;
            continue;
        }
        let (geo, row, chev, ctl) = match how {
            Arrange::Stack => (stack_geo(b, &m, bd, r.w, extra), true, None, Ctl::None),
            Arrange::Bands => (
                row_geo(b, &m, bd, r.w, false, m.disp_h + extra),
                false,
                None,
                Ctl::None,
            ),
            Arrange::Accordion => (
                row_geo(b, &m, bd, r.w, true, m.disp_h + extra),
                false,
                Some(true),
                Ctl::SourceFold(bd.id),
            ),
        };
        let at = |q: R| R::new(r.x + q.x, y + q.y, q.w, q.h);
        b.panel(R::new(r.x, y, r.w, geo.h), Shade::Well);
        place_head(b, bd, at(geo.head), row, chev, ctl);
        b.push(
            at(geo.disp),
            Ctl::None,
            Look::Display(Box::new(bd.disp.clone())),
            "",
        );
        place_knobs(
            b,
            d,
            j,
            &m,
            bd,
            (r.x + geo.knobs.0, y + geo.knobs.1),
            geo.knobs.2,
        );
        place_rows(b, &m, bd, r.x + geo.tail.0, y + geo.tail.1);
        y += geo.h + gap;
    }
    b.clip = None;
    b.dy = 0.0;
    y - gap - r.y + 2.0 * tk.inset.panel
}

// ---------------------------------------------------------------------------
// La bande AMP (la maquette `SourceAmpShape.dc.html`)

/// Ou se pose la bande AMP (depuis son coin, bord compris).
struct AmpGeo {
    h: f32,
    /// La tete : en colonne (64 px, `col`) ou en ligne.
    head: R,
    col: bool,
    well: R,
    knobs: (f32, f32),
    tail: (f32, f32),
}

/// La bande AMP : la tete en colonne (64), le puits (il s'etire, en largeur
/// et de `extra` en hauteur), les boutons en grille de trois et leur rangee
/// dessous, 8 px entre ; trop etroite, la tete en ligne, le puits sur toute
/// la largeur (110 px, `extra` en plus), les boutons dessous, leur rangee a
/// cote s'il y a la place. Le puits ne grandit jamais au-dela des trois
/// quarts de sa largeur (la maquette : 674 x 274).
fn amp_geo(b: &B, m: &M, bd: &Band, w: f32, extra: f32) -> AmpGeo {
    let g8 = b.s(8.0);
    let pad_y = b.s(4.0);
    let inner = (w - 2.0 * (m.pad_x + 1.0)).max(m.kw);
    let kw3 = 3.0 * m.kw + 2.0 * m.kg;
    let kgrid_h = 3.0 * m.kh + 2.0 * m.kg;
    let (tw, th) = tail_size(b, m, &bd.rows);
    let (x0, y0) = (1.0 + m.pad_x, 1.0 + pad_y);
    if inner >= m.head_w + b.s(220.0) + kw3 + 2.0 * g8 {
        let ww = inner - m.head_w - kw3 - 2.0 * g8;
        let base = (kgrid_h + m.gap + th).max(b.s(100.0));
        let hh = (base + extra).min(base.max((ww * 0.75).floor()));
        let well = R::new(x0 + m.head_w + g8, y0, ww, hh);
        let kx = well.right() + g8;
        return AmpGeo {
            h: y0 + hh + pad_y + 1.0,
            head: R::new(x0, y0, m.head_w, hh),
            col: true,
            well,
            knobs: (kx, y0),
            tail: (kx, y0 + kgrid_h + m.gap),
        };
    }
    let head = R::new(x0, y0, inner, m.ch);
    let wh = (b.s(110.0) + extra)
        .min(b.s(110.0).max((inner * 0.75).floor()))
        .max(b.s(90.0));
    let well = R::new(x0, head.bottom() + m.gap, inner, wh);
    let ky = well.bottom() + m.gap;
    let side = inner >= kw3 + g8 + tw;
    let (tail, bottom) = if side {
        ((x0 + kw3 + g8, ky), ky + kgrid_h.max(th))
    } else {
        let ty = ky + kgrid_h + m.gap;
        ((x0, ty), ty + th)
    };
    AmpGeo {
        h: bottom + pad_y + 1.0,
        head,
        col: false,
        well,
        knobs: (x0, ky),
        tail,
    }
}

/// Le point de l'ampli : tire sur un bouton, l'ampli le module (la source
/// AMP, `shapes::amp_source`) ; creux tant qu'elle n'existe pas.
fn amp_dot(b: &mut B, at: (f32, f32), (slot, lives): (i32, bool)) {
    let c = crate::build::src_color(b.th, slot);
    b.grip(at, b.s(7.0), b.s(16.0), Ctl::AmpDot(slot), c, !lives);
}

/// La tete de l'AMP : (chevron) AMP, son point, la puce du preset, le grand
/// editeur,
/// le retour a l'ADSR (quand la forme est dessinee), l'aide. En colonne
/// (la maquette) ou en ligne (etroite). `fold` : la ligne du nom ouvre ou
/// ferme la bande (l'accordeon).
fn place_amp_head(b: &mut B, d: &Data, r: R, col: bool, fold: bool) {
    let tk = b.tk;
    let c = tk.c;
    let g4 = tk.sp.x4;
    let g6 = tk.sp.x6;
    let bh = tk.h.md;
    let cs = b.s(10.0);
    let line = b.s(16.0);
    let drawn = d.amp.drawn.is_some();
    let preset =
        cp_fxc::srcamp::preset(d.amp.preset).map_or(cp_fxc::srcamp::DEFAULT_PRESET, |p| p.name);
    let nw = tk.text_w(F::Band, "AMP").ceil() + 2.0;
    let name_w = if fold { cs + g4 } else { 0.0 } + nw;
    let ly = if col {
        r.y
    } else {
        r.y + ((r.h - line) / 2.0).round()
    };
    if fold {
        b.push(
            R::new(r.x, ly, name_w, line),
            Ctl::SourceFold(band::AMP),
            Look::Panel(Shade::Nothing),
            "Close this band",
        );
        b.push(
            R::new(r.x, (ly + (line - cs) / 2.0).round(), cs, cs),
            Ctl::None,
            Look::Glyph {
                icon: cp_ui::Icon::ChevronDown,
                color: c.dim,
            },
            "",
        );
    }
    b.text(
        R::new(r.x + name_w - nw, ly, nw, line),
        "AMP",
        F::Band,
        c.bright,
        Align::Left,
    );
    let dot = crate::shapes::amp_source(d);
    let mut head_w = name_w;
    if let Some(s) = dot {
        let ds = b.s(7.0);
        let x = r.x + name_w + tk.sp.x5;
        amp_dot(b, (x + ds / 2.0, ly + line / 2.0), s);
        head_w += tk.sp.x5 + ds;
    }
    let tip = if drawn {
        "Starting preset (the shape was redrawn by hand): ADSR, Pluck, Pad, Swell, Gate"
    } else {
        "Preset: the starting shape (Delay, A, Hold, D, S, R set it then)"
    };
    let pw = b.s(64.0);
    let (pr, ix, iy) = if col {
        let pr = R::new(r.x, ly + line + g6, pw, bh);
        (pr, r.x, pr.bottom() + g6)
    } else {
        let pr = R::new(r.x + head_w + b.s(8.0), r.y, pw, bh);
        (pr, pr.right() + g4, r.y)
    };
    b.push(
        pr,
        Ctl::AmpPreset,
        Look::AmpPreset {
            label: preset.to_string(),
            drawn,
        },
        tip,
    );
    b.button_ex(
        R::new(ix, iy, bh, bh),
        Ctl::AmpExpand,
        "",
        Some(cp_ui::Icon::Maximize),
        false,
        true,
        Tone::Outline,
        "Big editor: the same shape, with the grid, the magnet and the brush",
    );
    if drawn {
        b.button_ex(
            R::new(ix + bh + g4, iy, bh, bh),
            Ctl::AmpReset,
            "",
            Some(cp_ui::Icon::RotateCcw),
            false,
            true,
            Tone::Raised,
            "Back to ADSR: the added points and the curves go, the knobs keep their values",
        );
    }
    let help = if col {
        R::new(r.x, r.bottom() - bh, bh, bh)
    } else {
        R::new(r.right() - bh, r.y, bh, bh)
    };
    b.button_ex(
        help,
        Ctl::AmpHelp,
        "",
        Some(cp_ui::Icon::Help),
        false,
        true,
        Tone::Quiet,
        crate::amp::HELP,
    );
}

/// Les boutons de l'ampli, trois par rangee (la maquette) : ceux que le
/// point vise du puits tourne s'allument.
fn place_amp_knobs(b: &mut B, v: &View, j: &Js, m: &M, x: f32, y: f32) {
    let lit = crate::amp::lit_params(v);
    let accent = b.tk.c.accent;
    for (k, (i, label, tip)) in AMP_KNOBS.iter().enumerate() {
        let (cx, row) = (k % 3, k / 3);
        let ctl = Ctl::Js(SRC, *i);
        let live = v.hover == ctl || v.gesture_on(&ctl);
        b.knob(
            R::new(
                x + (m.kw + m.kg) * cx as f32,
                y + (m.kh + m.kg) * row as f32,
                m.kw,
                m.kh,
            ),
            ctl,
            j.n(*i),
            label,
            &val(j, *i),
            true,
            false,
            &format!("{tip}\nDrop a source here to modulate it"),
        );
        if lit.contains(i) && !live {
            if let Some(Item {
                look: Look::Knob { hl, .. },
                ..
            }) = b.items.last_mut()
            {
                *hl = Some(accent);
            }
        }
    }
}

/// LA BANDE AMP ouverte, posee a `y` : son fond, sa tete, son puits (le
/// dessin mis en cache de la vue), ses boutons, sa rangee. Rend sa hauteur.
#[allow(clippy::too_many_arguments)]
fn place_amp_band(
    b: &mut B,
    v: &View,
    d: &Data,
    j: &Js,
    m: &M,
    bd: &Band,
    r: R,
    y: f32,
    fold: bool,
    extra: f32,
) -> f32 {
    let geo = amp_geo(b, m, bd, r.w, extra);
    let at = |q: R| R::new(r.x + q.x, y + q.y, q.w, q.h);
    b.panel(R::new(r.x, y, r.w, geo.h), Shade::Well);
    place_amp_head(b, d, at(geo.head), geo.col, fold);
    // Le puits : son dessin se fait a sa place exacte a l'ecran.
    let well = at(geo.well);
    let tk = b.tk;
    let look = v.amp_prepare(d, j, &tk, b.placed(well));
    b.push(well, Ctl::AmpWell, Look::AmpWell(look), "");
    place_amp_knobs(b, v, j, m, r.x + geo.knobs.0, y + geo.knobs.1);
    place_rows(b, m, bd, r.x + geo.tail.0, y + geo.tail.1);
    geo.h
}

/// Les boutons de l'ampli en une rangee, puis sa synchro et AUTO (le grand
/// editeur ouvert sur l'ampli : ses reglages).
pub(crate) fn amp_knob_row(b: &mut B, d: &Data, band: R) {
    let def;
    let j: &Js = match d.source {
        Some(j) => j,
        None => {
            def = defaults();
            &def
        }
    };
    let m = metrics(b);
    let cy = band.cy();
    let mut x = band.x + b.s(10.0);
    for (i, label, tip) in AMP_KNOBS {
        b.knob(
            R::new(x, cy - m.kh / 2.0, m.kw, m.kh),
            Ctl::Js(SRC, i),
            j.n(i),
            label,
            &val(j, i),
            true,
            false,
            &format!("{tip}\nDrop a source here to modulate it"),
        );
        x += m.kw + b.s(8.0);
    }
    b.panel(
        R::new(x, (cy - b.s(20.0)).round(), 1.0, b.s(40.0)),
        Shade::Rule,
    );
    x += 1.0 + b.s(8.0);
    let row = vec![amp_cells(j)];
    place_rows(b, &m, &row_band(row), x, cy - m.ch / 2.0);
}

/// Une bande faite de ses seules rangees (pour [`place_rows`]).
fn row_band(rows: Vec<Vec<Cell>>) -> Band {
    Band {
        id: band::AMP,
        name: String::new(),
        sub: "",
        disp: Disp::default(),
        knobs: Vec::new(),
        rows,
        values: String::new(),
    }
}

/// Une bande fermee de l'accordeon : une ligne (24 px) qui resume : le
/// chevron, le nom, le sous-titre, un petit dessin, les valeurs a droite.
/// `dot` : la source AMP (son point, au bout de la ligne de l'ampli).
fn closed_line(b: &mut B, bd: &Band, r: R, y: f32, dot: Option<(i32, bool)>) -> f32 {
    let tk = b.tk;
    let lh = b.s(24.0);
    let lr = R::new(r.x, y, r.w, lh);
    b.push(
        lr,
        Ctl::SourceFold(bd.id),
        Look::Panel(Shade::Well),
        "Open this band",
    );
    let inner = R::new(
        r.x + 1.0 + tk.sp.x6,
        y + 1.0 + tk.sp.x2,
        r.w - 2.0 * (1.0 + tk.sp.x6),
        lh - 2.0 * (1.0 + tk.sp.x2),
    );
    let mut inner = inner;
    if let Some(s) = dot {
        let ds = b.s(7.0);
        amp_dot(b, (inner.right() - ds / 2.0, inner.cy()), s);
        inner.w -= ds + tk.sp.x6;
    }
    let g4 = tk.sp.x4;
    // La tete en ligne (sans sa cible : la ligne entiere l'est).
    let head_w = b.s(10.0)
        + g4
        + tk.text_w(F::Band, &bd.name).ceil()
        + 2.0
        + g4
        + tk.text_w(F::Small, bd.sub).ceil()
        + 2.0
        + g4;
    place_head(
        b,
        bd,
        R::new(inner.x, inner.y, head_w, inner.h),
        true,
        Some(false),
        Ctl::None,
    );
    let mut x = inner.x + head_w;
    let sw = b.s(80.0);
    let vw = (tk.text_w(F::Label, &bd.values) + 2.0).ceil();
    if x + sw <= inner.right() {
        let mut dp = bd.disp.clone();
        dp.small = true;
        b.push(
            R::new(x, inner.y, sw, inner.h),
            Ctl::None,
            Look::Display(Box::new(dp)),
            "",
        );
        x += sw + g4;
    }
    if x + vw <= inner.right() {
        b.text(
            R::new(inner.right() - vw, inner.y, vw, inner.h),
            &bd.values,
            F::Label,
            tk.c.dim,
            Align::Right,
        );
    }
    lh
}
