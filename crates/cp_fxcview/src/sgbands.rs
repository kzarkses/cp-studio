//! Le Sound Gen (l'ancien generateur en JSFX) range comme la Source de la
//! maquette : des bandes empilees (OSC 1, 2, 3, ENVELOPE, FILTER, VOICE).
//! Chaque bande : une colonne de titre (son nom, ses menus), son dessin (le
//! seul qui s'etire), ses boutons serres, et une colonne pour ses
//! interrupteurs. Tous les reglages d'avant y sont.

use cp_gfx::text::Align;

use crate::build::{B, F, Look, Shade, note_name};
use crate::panels::{ENV_SYNCS, OSC, ROOTS, SCALES, SG, WAVES, env_curve, midi_of, wave_curve};
use crate::{Ctl, Data, Js, R, View};

/// Un bouton d'une bande : (curseur, nom, valeur, actif, bipolaire).
type K<'a> = (usize, &'a str, String, bool, bool);

/// Ce qu'une bande montre ; `head` et `tail` posent ses menus et ses
/// interrupteurs.
struct Band<'a> {
    title: String,
    sub: String,
    lit: bool,
    pts: Vec<(f32, f32)>,
    level: Option<f32>,
    note: String,
    knobs: Vec<K<'a>>,
    tail_w: f32,
}

const HEAD: f32 = 78.0;

/// Pose une bande ; rend sa hauteur.
fn band<'a>(
    b: &mut B,
    j: &Js,
    r: R,
    y: f32,
    bd: Band<'a>,
    head: impl FnOnce(&mut B, f32, f32),
    tail: impl FnOnce(&mut B, R),
) -> f32 {
    let th = b.th;
    let p = crate::draw::pal(th);
    let kw = b.s(54.0);
    let kh = b.s(58.0);
    let head_w = b.s(HEAD);
    let tail_w = bd.tail_w;
    // Les boutons tiennent en une rangee si la place le permet (un dessin
    // de 90 px au moins) ; sinon ils passent a la ligne.
    let avail = (r.w - head_w - tail_w - b.s(24.0)).max(kw);
    let n = bd.knobs.len().max(1);
    let per = if avail - kw * n as f32 >= b.s(90.0) {
        n
    } else {
        ((avail / kw).floor() as usize).clamp(1, n)
    };
    let rows = n.div_ceil(per);
    let h = (kh * rows as f32 + b.s(4.0)).max(b.s(62.0));
    b.panel(R::new(r.x, y, r.w, h), Shade::Well);
    let hx = r.x + b.s(8.0);
    b.text(
        R::new(hx, y + b.s(5.0), head_w, b.s(14.0)),
        &bd.title,
        F::Tiny,
        if bd.lit { p.bright } else { th.text_faint },
        Align::Left,
    );
    if !bd.sub.is_empty() {
        b.text(
            R::new(hx, y + b.s(19.0), head_w, b.s(14.0)),
            &bd.sub,
            F::Small,
            p.label.mix(th.bg, 0.2),
            Align::Left,
        );
    }
    head(b, hx, y + b.s(if bd.sub.is_empty() { 22.0 } else { 36.0 }));
    let kx = r.right() - b.s(6.0) - tail_w - kw * per as f32;
    let dx = r.x + head_w + b.s(10.0);
    let dw = kx - dx - b.s(6.0);
    if dw >= b.s(40.0) {
        let dr = R::new(dx, y + b.s(6.0), dw, h - b.s(12.0));
        b.panel(dr, Shade::Sunk);
        b.push(
            dr,
            Ctl::None,
            Look::Curve {
                pts: bd.pts,
                color: if bd.lit { th.accent } else { th.text_faint },
                level: bd.level,
            },
            "",
        );
        if !bd.note.is_empty() && dw >= b.s(140.0) {
            b.text(
                R::new(
                    dr.x + b.s(6.0),
                    dr.bottom() - b.s(16.0),
                    dr.w - b.s(12.0),
                    b.s(14.0),
                ),
                &bd.note,
                F::Small,
                th.text_dim,
                Align::Left,
            );
        }
    }
    for (i, (pi, name, val, en, bip)) in bd.knobs.iter().enumerate() {
        let (c, row) = (i % per, i / per);
        b.knob(
            R::new(kx + kw * c as f32, y + b.s(2.0) + kh * row as f32, kw, kh),
            Ctl::Js(SG, *pi),
            j.n(*pi),
            name,
            val,
            *en && j.has(*pi),
            *bip,
            "Drop a source here to modulate it",
        );
    }
    if tail_w > 0.0 {
        tail(
            b,
            R::new(
                r.right() - b.s(6.0) - tail_w,
                y + b.s(6.0),
                tail_w,
                h - b.s(12.0),
            ),
        );
    }
    h
}

/// Le Sound Gen en bandes.
pub(crate) fn sound_gen(b: &mut B, v: &View, d: &Data, r: R) -> f32 {
    let th = b.th;
    let bh = b.s(22.0);
    b.push(r, Ctl::None, Look::Clip(3), "");
    b.clip = Some(3);
    b.dy = v.scroll[3];
    let r = R::new(
        r.x + b.s(6.0),
        r.y + b.s(6.0),
        r.w - b.s(12.0),
        r.h - b.s(12.0),
    );
    let mut y = r.y;
    let on = d.sg.is_some_and(|j| j.enabled);
    b.chip(
        R::new(r.x, y, b.s(44.0), bh),
        Ctl::SgOn,
        if on { "ON" } else { "OFF" },
        on,
        true,
        "Turn the Sound Gen on or off (off, it leaves the chain and keeps its patch)",
    );
    let add_w = b.s(84.0);
    b.chip(
        R::new(r.right() - add_w, y, add_w, bh),
        Ctl::SourceAdd,
        "+ Source",
        false,
        true,
        "Add CP Source: oscillator, wavetable, sample, granular, three layers",
    );
    let Some(j) = d.sg.filter(|j| j.enabled) else {
        b.clip = None;
        b.dy = 0.0;
        return bh + b.s(12.0);
    };
    let trig = j.r(0) > 0.5;
    b.seg(
        R::new(r.x + b.s(48.0), y, b.s(170.0), bh),
        &["CONTINUOUS", "TRIGGERED"],
        trig as usize,
        |i| Ctl::JsSet(SG, 0, i as i32),
        &[
            "Continuous: a drone (or a rhythmic gate)",
            "Triggered: notes (MIDI or the keyboard)",
        ],
    );
    let n_on = OSC.iter().filter(|o| j.r(o.on) > 0.5).count();
    b.text(
        R::new(r.x, y, r.w - add_w - b.s(8.0), bh),
        &format!("{n_on} osc"),
        F::Small,
        th.text_dim,
        Align::Right,
    );
    y += bh + b.s(4.0);
    let gap = b.s(4.0);
    for i in 0..OSC.len() {
        y += osc_band(b, j, i, r, y) + gap;
    }
    y += env_band(b, j, r, y) + gap;
    y += filter_band(b, j, r, y) + gap;
    y += voice_band(b, j, r, y);
    b.clip = None;
    b.dy = 0.0;
    y - r.y + b.s(12.0)
}

fn osc_band(b: &mut B, j: &Js, i: usize, r: R, y: f32) -> f32 {
    let o = &OSC[i];
    let on = j.r(o.on) > 0.5;
    let wave = j.r(o.wave).round().clamp(0.0, 5.0) as u8;
    let hz = j.r(o.freq);
    let note = match wave {
        4 => format!("noise · color {:.2}", j.r(o.color)),
        5 => "click".into(),
        _ => {
            let m = midi_of(hz);
            let n = m.round();
            let ct = (m - n) * 100.0;
            format!(
                "{} · {:.1} Hz{}",
                note_name(n.clamp(0.0, 127.0) as u8),
                hz,
                if ct.abs() >= 1.0 {
                    format!(" {ct:+.0} ct")
                } else {
                    String::new()
                }
            )
        }
    };
    let rel = o.rel.filter(|(rp, _, _)| j.r(*rp) > 0.5);
    let mut list: Vec<K> = Vec::new();
    match (rel, wave) {
        (_, 4) => list.push((o.color, "COLOR", format!("{:.2}", j.r(o.color)), on, false)),
        (_, 5) => list.push((o.freq, "PITCH", "—".into(), false, false)),
        (Some((_, semi, _)), _) => {
            list.push((semi, "PITCH", format!("{:+.0} st", j.r(semi)), on, true))
        }
        (None, _) => {
            let m = midi_of(hz).round().clamp(0.0, 127.0) as u8;
            list.push((o.freq, "PITCH", note_name(m), on, false))
        }
    }
    match rel {
        Some((_, _, cents)) => {
            list.push((cents, "FINE", format!("{:+.1} ct", j.r(cents)), on, true))
        }
        None => list.push((
            o.fine,
            "FINE",
            format!("{:+.1} ct", j.r(o.fine)),
            on && wave < 4,
            true,
        )),
    }
    list.push((o.vol, "VOL", format!("{:.2}", j.r(o.vol)), on, false));
    list.push((
        o.pan,
        "PAN",
        format!("{:+.0}", j.r(o.pan) * 100.0),
        on,
        true,
    ));
    if i == 0 {
        list.push((132, "FM", format!("{:.2}", j.r(132)), on, false));
    }
    let sc = j.r(o.scale).round().clamp(0.0, 16.0) as usize;
    let scl = if sc == 0 {
        "Scale".to_string()
    } else if sc == 1 {
        "Chromatic".into()
    } else {
        format!(
            "{} {}",
            ROOTS[j.r(o.root).round().clamp(0.0, 11.0) as usize],
            SCALES[sc]
        )
    };
    let tail_w = b.s(76.0);
    let bd = Band {
        title: format!("OSC {}", i + 1),
        sub: String::new(),
        lit: on,
        pts: wave_curve(wave, j.r(o.color)),
        level: None,
        note,
        knobs: list,
        tail_w,
    };
    let rel_p = o.rel.map(|(rp, _, _)| rp);
    let width = o.width;
    let (wave_p, scale_p, on_p) = (o.wave, o.scale, o.on);
    band(
        b,
        j,
        r,
        y,
        bd,
        |b, x, hy| {
            // Le menu de la forme et celui de la gamme.
            let mw = b.s(HEAD - 6.0);
            b.menu(
                R::new(x - b.s(2.0), hy - b.s(2.0), mw, b.s(18.0)),
                Ctl::JsMenu(SG, wave_p),
                WAVES[wave as usize],
                false,
                true,
                "Waveform",
            );
            b.menu(
                R::new(x - b.s(2.0), hy + b.s(19.0), mw, b.s(18.0)),
                Ctl::JsMenu(SG, scale_p),
                &scl,
                sc > 0,
                wave < 4,
                "Snap this oscillator to a scale",
            );
        },
        |b, t| {
            b.chip(
                R::new(t.x, t.y, t.w, b.s(20.0)),
                Ctl::JsToggle(SG, on_p),
                if on { "ON" } else { "OFF" },
                on,
                true,
                "Turn this oscillator on or off",
            );
            if let Some(rp) = rel_p {
                b.chip(
                    R::new(t.x, t.y + b.s(24.0), t.w, b.s(18.0)),
                    Ctl::JsToggle(SG, rp),
                    if j.r(rp) > 0.5 { "REL" } else { "FREE" },
                    j.r(rp) > 0.5,
                    true,
                    "REL: tuned from OSC 1 · FREE: its own pitch",
                );
            }
            b.push(
                R::new(t.x, t.bottom() - b.s(12.0), t.w, b.s(10.0)),
                Ctl::Js(SG, width),
                Look::Fader {
                    v: j.n(width),
                    label: String::new(),
                    enabled: on,
                },
                &format!("Stereo width: {:.0} ct between left and right", j.r(width)),
            );
        },
    )
}

fn env_band(b: &mut B, j: &Js, r: R, y: f32) -> f32 {
    let trig = j.r(0) > 0.5;
    let pts = if trig {
        env_curve(j)
    } else {
        // La porte rythmique, quatre cycles.
        let duty = j.r(8) as f32;
        (0..=128)
            .map(|i| {
                let t = i as f32 / 128.0;
                let ph = (t * 4.0).fract();
                (
                    t,
                    if j.r(6) > 0.5 {
                        if ph < duty { 0.95 } else { 0.05 }
                    } else {
                        0.95
                    },
                )
            })
            .collect()
    };
    let sy = j.r(76).round().clamp(0.0, 7.0) as usize;
    let t = |p: usize| {
        if sy > 0 {
            let max = if p == 14 { 5.0 } else { 2.0 };
            format!(
                "{}x{}",
                (j.r(p) * 16.0 / max).round().clamp(0.0, 16.0),
                ENV_SYNCS[sy]
            )
        } else {
            format!("{:.3} s", j.r(p))
        }
    };
    let knobs: Vec<K> = if trig {
        vec![
            (74, "DLY", t(74), true, false),
            (11, "A", t(11), true, false),
            (75, "H", t(75), true, false),
            (12, "D", t(12), true, false),
            (13, "S", format!("{:.2}", j.r(13)), true, false),
            (14, "R", t(14), true, false),
        ]
    } else {
        let g = j.r(6) > 0.5;
        vec![
            (7, "RATE", format!("{:.2} Hz", j.r(7)), g, false),
            (8, "DUTY", format!("{:.0} %", j.r(8) * 100.0), g, false),
            (9, "CURVE", format!("{:.2}", j.r(9)), g, false),
        ]
    };
    let bd = Band {
        title: "ENVELOPE".into(),
        sub: if trig { "triggered" } else { "continuous" }.into(),
        lit: true,
        pts,
        level: Some(j.r(31) as f32),
        note: String::new(),
        knobs,
        tail_w: b.s(120.0),
    };
    band(
        b,
        j,
        r,
        y,
        bd,
        |_, _, _| {},
        |b, t| {
            let ch = b.s(18.0);
            let half = ((t.w - b.s(4.0)) / 2.0).floor();
            if trig {
                b.chip(
                    R::new(t.x, t.y, half, ch),
                    Ctl::JsToggle(SG, 10),
                    "ADSR",
                    j.r(10) > 0.5,
                    true,
                    "ADSR on, or a plain gate",
                );
                b.menu(
                    R::new(t.x + half + b.s(4.0), t.y, half, ch),
                    Ctl::JsMenu(SG, 76),
                    ENV_SYNCS[sy],
                    sy > 0,
                    true,
                    "Envelope timing: seconds or tempo divisions",
                );
                b.seg(
                    R::new(t.x, t.y + ch + b.s(4.0), t.w, ch),
                    &["MANUAL", "MIDI"],
                    (j.r(15) > 0.5) as usize,
                    |i| Ctl::JsSet(SG, 15, i as i32),
                    &[
                        "Manual: the HOLD button and the keyboard",
                        "MIDI: notes from the track",
                    ],
                );
                let manual = j.r(15) < 0.5;
                b.push(
                    R::new(t.x, t.y + 2.0 * (ch + b.s(4.0)), t.w, ch),
                    Ctl::SgHold,
                    Look::Button {
                        label: "HOLD".into(),
                        icon: None,
                        on: false,
                        enabled: manual,
                        tone: crate::build::Tone::Normal,
                    },
                    "Press and hold: plays the Sound Gen (Manual trigger)",
                );
            } else {
                b.chip(
                    R::new(t.x, t.y, t.w, ch),
                    Ctl::JsToggle(SG, 6),
                    "RHYTHMIC",
                    j.r(6) > 0.5,
                    true,
                    "A rhythmic gate",
                );
                b.chip(
                    R::new(t.x, t.y + ch + b.s(4.0), t.w, ch),
                    Ctl::JsToggle(SG, 58),
                    "NOTES",
                    j.r(58) > 0.5,
                    true,
                    "Follow the keyboard's latched note",
                );
            }
        },
    )
}

fn filter_band(b: &mut B, j: &Js, r: R, y: f32) -> f32 {
    let ty = j.r(41).round().clamp(0.0, 4.0) as usize;
    let cut = ((j.r(42).max(20.0) / 20.0).ln() / 1000f64.ln()) as f32;
    let res = j.r(43) as f32;
    let pts: Vec<(f32, f32)> = (0..=96)
        .map(|i| {
            let t = i as f32 / 96.0;
            let dx = (t - cut) * 10.0;
            let v = match ty {
                1 => {
                    if dx < 0.0 {
                        0.75 + res * 0.2 * (-(dx * dx)).exp()
                    } else {
                        (0.75 - dx * 0.25).max(0.05) + res * 0.2 * (-(dx * dx)).exp()
                    }
                }
                3 => {
                    if dx > 0.0 {
                        0.75 + res * 0.2 * (-(dx * dx)).exp()
                    } else {
                        (0.75 + dx * 0.25).max(0.05) + res * 0.2 * (-(dx * dx)).exp()
                    }
                }
                2 => (0.75 - dx.abs() * 0.25).max(0.05) + res * 0.2 * (-(dx * dx)).exp(),
                4 => (0.75 - 0.6 * (-(dx * dx) * 2.0).exp()).max(0.05),
                _ => 0.75,
            };
            (t, v.min(0.98))
        })
        .collect();
    let on = ty > 0;
    let bd = Band {
        title: "FILTER".into(),
        sub: format!("{:.0} Hz", j.r(42)),
        lit: on,
        pts,
        level: None,
        note: String::new(),
        knobs: vec![
            (42, "CUT", format!("{:.0} Hz", j.r(42)), on, false),
            (43, "RES", format!("{:.2}", j.r(43)), on, false),
            (44, "ENV", format!("{:+.0} %", j.r(44) * 100.0), on, true),
            (45, "KEY", format!("{:.0} %", j.r(45) * 100.0), on, false),
            (46, "VEL", format!("{:+.0} %", j.r(46) * 100.0), on, true),
        ],
        tail_w: b.s(120.0),
    };
    band(
        b,
        j,
        r,
        y,
        bd,
        |_, _, _| {},
        |b, t| {
            let ch = b.s(18.0);
            b.seg(
                R::new(t.x, t.y, t.w, ch),
                &["OFF", "LP", "BP"],
                if ty <= 2 { ty } else { 9 },
                |i| Ctl::JsSet(SG, 41, i as i32),
                &["No filter", "Low pass", "Band pass"],
            );
            b.seg(
                R::new(t.x, t.y + ch + b.s(4.0), t.w * 2.0 / 3.0, ch),
                &["HP", "NOTCH"],
                if ty >= 3 { ty - 3 } else { 9 },
                |i| Ctl::JsSet(SG, 41, 3 + i as i32),
                &["High pass", "Notch"],
            );
        },
    )
}

fn voice_band(b: &mut B, j: &Js, r: R, y: f32) -> f32 {
    let peak = j.r(52);
    let db = if peak > 1e-6 {
        format!("{:.1} dB", 20.0 * peak.log10())
    } else {
        "-inf dB".into()
    };
    let amt = j.r(48) as f32;
    let pts: Vec<(f32, f32)> = (0..=64)
        .map(|i| {
            let v = i as f32 / 64.0;
            (v, (1.0 - amt * (1.0 - v * v)) * 0.9)
        })
        .collect();
    let trig = j.r(0) > 0.5;
    let bd = Band {
        title: "VOICE".into(),
        sub: db,
        lit: true,
        pts,
        level: Some(peak.min(1.0) as f32),
        note: String::new(),
        knobs: vec![
            (4, "AMP", format!("{:.2}", j.r(4)), true, false),
            (54, "VOICES", format!("{:.0}", j.r(54)), trig, false),
            (
                47,
                "GLIDE",
                format!("{:.0} ms", j.r(47) * 1000.0),
                trig,
                false,
            ),
            (48, "VEL", format!("{:.0} %", j.r(48) * 100.0), trig, false),
        ],
        tail_w: b.s(120.0),
    };
    band(
        b,
        j,
        r,
        y,
        bd,
        |_, _, _| {},
        |b, t| {
            let ch = b.s(18.0);
            let half = ((t.w - b.s(4.0)) / 2.0).floor();
            for (i, (p, l, tip)) in [
                (53, "LEGATO", "Mono: a new note glides without a new attack"),
                (49, "RETRIG", "Reset the phase at each note"),
                (50, "AA", "Anti-aliased square and saw"),
                (
                    51,
                    "AUTO",
                    "Auto gain: keeps the sum of the oscillators below 1",
                ),
            ]
            .iter()
            .enumerate()
            {
                b.chip(
                    R::new(
                        t.x + (half + b.s(4.0)) * (i % 2) as f32,
                        t.y + (ch + b.s(4.0)) * (i / 2) as f32,
                        half,
                        ch,
                    ),
                    Ctl::JsToggle(SG, *p),
                    l,
                    j.r(*p) > 0.5,
                    true,
                    tip,
                );
            }
        },
    )
}
