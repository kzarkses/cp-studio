//! Les reglages des effets internes montres dans les panneaux : le
//! sequenceur, et l'editeur d'une enveloppe ENV 1-4 (celles du JSFX des
//! notes). Chaque controle nomme le curseur qu'il tient
//! (`Ctl::Js(onglet, p)`) ; le module ecrit la valeur (normalisee pour une
//! forme `:log` / `:sqr`).

use std::borrow::Cow;

use cp_fxc::slots::notes::{self, E_RELEASE, E_SUSTAIN, E_SYNC, ENV_OUT, ENV_RANGE, env_p};
use cp_gfx::text::Align;

use crate::build::{B, Chip, F, Look, Shade, note_name, src_color};
use crate::{Ctl, Data, Js, R, View};

/// L'ancien Sound Gen (le module seul s'en sert encore).
pub const SG: u8 = 0;
pub const SEQ: u8 = 1;
/// « CP Source », le plugin (`source.rs`).
pub const SRC: u8 = 2;
/// « FX Constellation - Notes » : les enveloppes ENV 1-4.
pub const NOTES: u8 = 3;

pub const SCALES: [&str; 17] = [
    "Off",
    "Chromatic",
    "Major",
    "Minor",
    "Dorian",
    "Phrygian",
    "Lydian",
    "Mixolydian",
    "Locrian",
    "Harmonic Minor",
    "Melodic Minor",
    "Major Pentatonic",
    "Minor Pentatonic",
    "Blues",
    "Whole Tone",
    "Fifths",
    "Octaves",
];
pub const ROOTS: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];
/// Les divisions de l'ancien Sound Gen (dans son ordre). Les enveloppes des
/// notes ont celles de CP Source : `cp_source::AMP_SYNC_NAMES`.
pub const ENV_SYNCS: [&str; 8] = [
    "Free", "1/16", "1/8", "1/4", "1/2", "1 bar", "2 bars", "1/32",
];

/// Une rangee de boutons tournes sur des curseurs du JSFX.
#[allow(clippy::type_complexity)]
pub(crate) fn knobs(
    b: &mut B,
    panel: u8,
    j: &Js,
    x: f32,
    y: f32,
    w: f32,
    list: &[(usize, &str, String, bool, bool)],
) -> f32 {
    // La maquette : des boutons de 54 x 58, 2 px entre eux, a gauche (plus
    // serres si la place manque).
    let n = list.len().max(1) as f32;
    let g = b.tk.sp.x2;
    let kw = b.s(54.0).min(((w + g) / n).floor() - g);
    let kh = b.s(58.0);
    for (i, (p, label, val, en, bip)) in list.iter().enumerate() {
        b.knob(
            R::new(x + (kw + g) * i as f32, y, kw, kh),
            Ctl::Js(panel, *p),
            j.n(*p),
            label,
            val,
            *en && j.has(*p),
            *bip,
            "Drop a source here to modulate it",
        );
    }
    y + kh
}

/// Les curseurs d'une enveloppe des notes (`n` = 1..4) : (DLY, A, H, D, S,
/// R, SYNC).
pub fn env_params(n: u8) -> [usize; 7] {
    let e = (n.clamp(1, 4) - 1) as usize;
    std::array::from_fn(|k| env_p(e, k))
}

/// Le reglage par defaut d'un champ d'enveloppe (unites du JSFX), quand le
/// JSFX des notes n'est pas encore sur la piste : ENV 1 = l'AMP de CP
/// Source, ENV 2 « pluck », ENV 3 « swell », ENV 4 l'ADSR du Sound Gen.
pub fn env_default(e: usize, k: usize) -> f64 {
    use cp_source::{PARAMS, dh_s, p, time_s};
    if e == 0 {
        let v = |i: usize| PARAMS[i].1;
        return match k {
            0 => dh_s(v(p::AMP_DELAY)),
            1 => time_s(v(p::ATTACK)),
            2 => dh_s(v(p::AMP_HOLD)),
            3 => time_s(v(p::DECAY)),
            4 => v(p::SUSTAIN),
            5 => time_s(v(p::RELEASE)),
            _ => 0.0,
        };
    }
    let t: [f64; 6] = match e {
        1 => [0.0, 0.001, 0.0, 0.40, 0.0, 0.30],
        2 => [0.0, 0.80, 0.0, 1.0, 1.0, 1.0],
        _ => [0.0, 0.010, 0.0, 0.10, 0.7, 0.20],
    };
    t.get(k).copied().unwrap_or(0.0)
}

/// Les curseurs du JSFX des notes, ou leurs defauts tant qu'il n'a pas le
/// bloc des enveloppes. La valeur « normalisee » d'un reglage d'enveloppe
/// est la position de son bouton (`notes::env_knob` : la loi de CP Source
/// pour les temps, qu'un temps court se regle ; le module la remplit de
/// meme).
pub(crate) fn notes_or_default<'a>(d: &Data<'a>) -> Cow<'a, Js> {
    if let Some(j) = d.notes.filter(|j| j.has(env_p(3, notes::E_OUT))) {
        return Cow::Borrowed(j);
    }
    let mut j = Js {
        raw: vec![0.0; notes::COUNT_ENV],
        norm: vec![0.0; notes::COUNT_ENV],
        enabled: false,
    };
    for e in 0..4 {
        for k in 0..ENV_RANGE.len() {
            let p = env_p(e, k);
            let raw = env_default(e, k);
            j.raw[p] = raw;
            j.norm[p] = notes::env_knob(p, raw);
        }
    }
    Cow::Owned(j)
}

/// Une duree lisible (la maquette : en ms sous la seconde).
pub(crate) fn secs(t: f64) -> String {
    if t < 0.9995 {
        format!("{:.0} ms", (t * 1000.0).max(0.0))
    } else {
        format!("{t:.2} s")
    }
}

/// La forme d'une enveloppe DAHDSR (secondes ; la tenue 0..1), des points
/// 0..1 (y vers le haut) : les etages au prorata de la racine de leur duree.
pub(crate) fn env_curve(t: [f64; 6]) -> Vec<(f32, f32)> {
    let sh = |t: f64, max: f64| (t / max).clamp(0.0, 1.0).sqrt() as f32;
    let (dl, a, h, dc, s, rl) = (
        sh(t[0], 2.0) * 0.12,
        sh(t[1], 5.0) * 0.22 + 0.01,
        sh(t[2], 2.0) * 0.12,
        sh(t[3], 5.0) * 0.22 + 0.01,
        t[4].clamp(0.0, 1.0) as f32,
        sh(t[5], 5.0) * 0.20 + 0.01,
    );
    let mut x = 0.0;
    let mut pts = vec![(0.0, 0.0)];
    x += dl;
    pts.push((x, 0.0));
    x += a;
    pts.push((x, 1.0));
    x += h;
    pts.push((x, 1.0));
    x += dc;
    pts.push((x, s));
    x += 0.12;
    pts.push((x, s));
    x += rl;
    pts.push((x, 0.0));
    let k = 1.0 / x.max(0.01);
    pts.into_iter().map(|(a, b)| (a * k, b)).collect()
}

/// L'editeur d'une enveloppe (ENV 1..4) dans le rack : sa tete (son nom,
/// le globe eteint : elle suit les notes de sa piste, son interrupteur), sa
/// courbe, ses six boutons, sa division. Les enveloppes vivent dans le JSFX
/// des notes ; ENV 1 suit l'AMP de la Source : la Source posee, ses boutons
/// sont ceux de l'AMP (ce qu'on y tourne, ENV 1 le suit) et « AMP » ouvre
/// la bande. Rend le bas.
pub(crate) fn env_editor(b: &mut B, d: &Data, n: u8, title: &str, r: R) -> f32 {
    use cp_source::{AMP_ENV, AMP_SYNC_NAMES, dh_s, env_steps, time_s};
    let th = b.th;
    let tk = b.tk;
    let e = (n.clamp(1, 4) - 1) as usize;
    let mut y = r.y;
    let slot = 200 + n as i32;
    let col = src_color(th, slot);
    // ENV 1 avec la Source : ses reglages sont ceux de l'AMP.
    let amp = d.source.filter(|_| e == 0);
    let aw = if amp.is_some() {
        b.chip_w("AMP", F::Seg) + tk.sp.x6
    } else {
        0.0
    };
    let ax = crate::build::mod_head(
        b,
        R::new(r.x, y, r.w, tk.h.sm),
        col,
        title,
        !cp_fxc::mods::muted(d.t, slot),
        cp_fxc::mods::used_sources(d.t).contains(&slot),
        crate::build::Glob::Fixed(crate::build::NOT_GLOBAL_NOTES),
        aw,
    );
    if amp.is_some() {
        b.chip_k(
            R::new(ax, y, aw - tk.sp.x6, tk.h.sm),
            Ctl::SourceOpen(crate::band::AMP),
            "AMP",
            false,
            true,
            Chip::Caps,
            "ENV 1 follows the AMP of the Source · click: open it",
        );
    }
    y += tk.h.sm + tk.sp.x5;
    let nj = notes_or_default(d);
    let (panel, list, secs_of, sync, sync_ctl): (u8, [usize; 6], [f64; 6], usize, Ctl) = match amp {
        Some(j) => {
            let v = |i: usize| j.n(i);
            let t = [
                dh_s(v(AMP_ENV[0])),
                time_s(v(AMP_ENV[1])),
                dh_s(v(AMP_ENV[2])),
                time_s(v(AMP_ENV[3])),
                v(AMP_ENV[4]),
                time_s(v(AMP_ENV[5])),
            ];
            let k = cp_source::enum_index(AMP_ENV[6], v(AMP_ENV[6])).unwrap_or(0);
            (
                SRC,
                std::array::from_fn(|i| AMP_ENV[i]),
                t,
                k,
                Ctl::JsMenu(SRC, AMP_ENV[6]),
            )
        }
        None => {
            let p = env_params(n);
            let t = std::array::from_fn(|k| nj.r(p[k]));
            let k = (nj.r(p[6]).round().clamp(0.0, 7.0)) as usize;
            (
                NOTES,
                std::array::from_fn(|i| p[i]),
                t,
                k,
                Ctl::JsMenu(NOTES, p[E_SYNC]),
            )
        }
    };
    let gh = tk.s(44.0);
    b.panel(R::new(r.x, y, r.w, gh), Shade::Sunk);
    let out = nj.r(ENV_OUT[e]) as f32;
    b.push(
        R::new(r.x, y, r.w, gh),
        Ctl::None,
        Look::Curve {
            pts: env_curve(secs_of),
            color: col,
            level: d.notes.is_some().then_some(out),
        },
        "",
    );
    y += gh + tk.sp.x5;
    let src_j = amp.map(Cow::Borrowed).unwrap_or_else(|| nj.clone());
    let div = AMP_SYNC_NAMES[sync.min(7)];
    let text = |k: usize| -> String {
        if k == E_SUSTAIN {
            return format!("{:.0} %", secs_of[k] * 100.0);
        }
        if sync > 0 {
            let lo = usize::from(k == 1 || k == 3 || k == E_RELEASE);
            format!("{} × {div}", env_steps(src_j.n(list[k]), lo))
        } else {
            secs(secs_of[k])
        }
    };
    let names = ["DLY", "A", "H", "D", "S", "R"];
    let row: Vec<(usize, &str, String, bool, bool)> = (0..6)
        .map(|k| (list[k], names[k], text(k), true, false))
        .collect();
    y = knobs(b, panel, &src_j, r.x, y, r.w, &row) + tk.sp.x5;
    let label = format!("SYNC {div}");
    b.push(
        R::new(r.x, y, b.menu_w(&label), tk.h.sm),
        sync_ctl,
        Look::Menu {
            label,
            on: sync > 0,
            enabled: true,
            small: false,
        },
        "Envelope timing: seconds, or steps of a tempo division",
    );
    // Ce qu'elle mene, et de combien.
    let y = y + tk.h.sm + tk.sp.x5;
    crate::build::targets(b, d, slot, col, r, y)
}

// ---------------------------------------------------------------------------
// Le sequenceur
// ---------------------------------------------------------------------------

pub const RATES: [&str; 9] = [
    "1/32", "1/16T", "1/16", "1/8T", "1/8", "1/4T", "1/4", "1/2", "1 bar",
];
pub const DIRS: [&str; 4] = ["Forward", "Backward", "Ping-Pong", "Random"];
pub const KEYS: [&str; 4] = ["Thru", "Transpose", "Arp", "Override"];
pub const SPEEDS: [&str; 9] = [
    "1/4x", "1/3x", "1/2x", "2/3x", "1x", "3/2x", "2x", "3x", "4x",
];
pub const ARP_ORDERS: [&str; 6] = ["Up", "Down", "Up/Down", "Down/Up", "As Played", "Random"];
pub const PAT_WHEN: [&str; 4] = ["Now", "Next Beat", "Next Bar", "Pattern End"];

/// Une voie du sequenceur : nom, bornes des pas, origine des barres, voie
/// a deux etats.
pub struct Lane {
    pub name: &'static str,
    pub min: f64,
    pub max: f64,
    pub origin: f64,
    pub bools: bool,
    pub int: bool,
}

pub const LANES: [Lane; 9] = [
    Lane {
        name: "TRIG",
        min: 0.0,
        max: 1.0,
        origin: 0.0,
        bools: true,
        int: true,
    },
    Lane {
        name: "PITCH",
        min: -7.0,
        max: 14.0,
        origin: 0.0,
        bools: false,
        int: true,
    },
    Lane {
        name: "OCT",
        min: -2.0,
        max: 2.0,
        origin: 0.0,
        bools: false,
        int: true,
    },
    Lane {
        name: "VEL",
        min: 1.0,
        max: 127.0,
        origin: 1.0,
        bools: false,
        int: true,
    },
    Lane {
        name: "GATE",
        min: 1.0,
        max: 100.0,
        origin: 1.0,
        bools: false,
        int: true,
    },
    Lane {
        name: "CHANCE",
        min: 0.0,
        max: 100.0,
        origin: 0.0,
        bools: false,
        int: true,
    },
    Lane {
        name: "SLIDE",
        min: 0.0,
        max: 1.0,
        origin: 0.0,
        bools: true,
        int: true,
    },
    Lane {
        name: "MOD A",
        min: 0.0,
        max: 1.0,
        origin: 0.5,
        bools: false,
        int: false,
    },
    Lane {
        name: "MOD B",
        min: 0.0,
        max: 1.0,
        origin: 0.5,
        bools: false,
        int: false,
    },
];

/// Le premier curseur (indice) d'une voie.
pub fn lane_base(l: usize) -> usize {
    20 + 22 * l
}

/// La place de la tete de lecture de chaque voie.
pub fn lane_pos(j: &Js, l: usize) -> u8 {
    let (v, k) = if l < 5 {
        (j.r(13) as u64, l)
    } else {
        (j.r(14) as u64, l - 5)
    };
    ((v >> (4 * k)) & 15) as u8
}

pub(crate) fn sequencer(b: &mut B, v: &View, d: &Data, r: R) -> f32 {
    let th = b.th;
    let tk = b.tk;
    let c = tk.c;
    let bh = tk.h.md;
    b.push(r, Ctl::None, Look::Clip(4), "");
    b.clip = Some(4);
    b.dy = v.scroll[4];
    // La maquette : 6 / 8 px dedans, 6 px entre les rangees.
    let (px, py) = (tk.inset.panel_x, tk.inset.panel);
    let r = R::new(r.x + px, r.y + py, (r.w - 2.0 * px).max(0.0), r.h);
    let row_gap = tk.sp.x6;
    let mut y = r.y;
    let Some(j) = d.seq else {
        let w = b.chip_w("ADD SEQUENCER", F::Label);
        b.button(
            R::new(r.x, y, w, bh),
            Ctl::SeqAdd,
            "ADD SEQUENCER",
            None,
            false,
            "It sits at the top of the chain and plays whatever instrument follows it",
        );
        b.clip = None;
        b.dy = 0.0;
        return py + bh + py;
    };
    let on = j.r(0) > 0.5;
    let run = j.r(1) > 0.5;
    let clk = j.r(2).round().clamp(0.0, 2.0) as usize;
    let st = j.r(15) as u32;
    let gap = tk.sp.x4;
    // Le haut : une coulee qui passe a la ligne quand la place manque (rien
    // ne deborde, rien ne s'etire), 4 px entre les cases.
    let mut fl = Flow::new(r.x, y, r.w, bh, gap);
    let rr = fl.place(b.chip_w("OFF", F::LabelBold));
    b.chip(
        rr,
        Ctl::JsToggle(SEQ, 0),
        if on { "ON" } else { "OFF" },
        on,
        true,
        "On, or paused",
    );
    // PLAY : une puce posee ; l'horloge suit le transport, elle s'eteint
    // (jamais l'accent eteint).
    let can = on && clk != 1;
    let rr = fl.place(b.chip_w("STOP", F::Label).max(b.chip_w("PLAY", F::Label)));
    b.chip(
        rr,
        Ctl::JsToggle(SEQ, 1),
        if run { "STOP" } else { "PLAY" },
        run && can,
        can,
        "Run its own clock while the transport is stopped",
    );
    // L'horloge : un choix a la taille de ses noms (11 / 400, 8 px).
    let labels = ["Auto", "Transport", "Free"];
    let ws = b.seg_widths(&labels, F::Label, 8.0);
    let rr = fl.place(ws.iter().sum());
    b.seg_at(
        rr.x,
        rr.y,
        bh,
        &labels.map(|l| (None, l)),
        &ws,
        clk,
        |i| Ctl::JsSet(SEQ, 2, i as i32),
        &[
            "Auto: the transport when REAPER plays, its own clock when stopped",
            "Transport: only while REAPER plays",
            "Free: its own clock only",
        ],
        F::Label,
    );
    let sc = j.r(7).round().clamp(0.0, 15.0) as usize;
    let scale = if sc == 0 {
        "Chromatic".to_string()
    } else {
        format!(
            "{} {}",
            ROOTS[j.r(6).round().clamp(0.0, 11.0) as usize],
            SCALES[sc + 1]
        )
    };
    let chips: [(Ctl, String, bool, &str); 6] = [
        (
            Ctl::JsMenu(SEQ, 3),
            format!("Step {}", RATES[(j.r(3).round() as usize).min(8)]),
            false,
            "Step length",
        ),
        (
            Ctl::JsMenu(SEQ, 5),
            DIRS[(j.r(5).round() as usize).min(3)].to_string(),
            false,
            "Direction",
        ),
        (Ctl::JsMenu(SEQ, 7), scale, false, "Scale and root"),
        (
            Ctl::JsMenu(SEQ, 8),
            format!("Oct {}", j.r(8).round()),
            false,
            "Octave of the tonic",
        ),
        (
            Ctl::JsMenu(SEQ, 11),
            format!("Ch {}", j.r(11).round()),
            false,
            "Output MIDI channel",
        ),
        (
            Ctl::JsMenu(SEQ, 10),
            format!(
                "Keys {}",
                KEYS[(j.r(10).round() as usize).min(3)].to_lowercase()
            ),
            j.r(10) > 0.5,
            "Incoming notes: thru, transpose, arpeggiate, or override (a played note silences the sequence while held)",
        ),
    ];
    for (ctl, l, lit, tip) in chips {
        let rr = fl.place(b.menu_w(&l));
        b.menu(rr, ctl, &l, lit, true, tip);
    }
    // SWING et TRANSP (la maquette) : un petit bouton de 28 px et son nom
    // en 10 px, 2 px entre ; la valeur en bulle.
    let kc = tk.h.row;
    for (p, name, val, bip, tip) in [
        (
            4,
            "SWING",
            format!("{:.0} %", j.r(4)),
            false,
            "Swing of the odd steps",
        ),
        (9, "TRANSP", format!("{:+.0} st", j.r(9)), true, "Transpose"),
    ] {
        let nw = tk.text_w(F::Small, name).ceil() + 2.0;
        let rr = fl.place(kc + tk.sp.x2 + nw);
        b.mini_knob(
            R::new(rr.x, (rr.cy() - kc / 2.0).round(), kc, kc),
            Ctl::Js(SEQ, p),
            j.n(p),
            &val,
            true,
            bip,
            &format!("{name} · {val}\n{tip}"),
        );
        b.text(
            R::new(rr.x + kc + tk.sp.x2, rr.y, nw, bh),
            name,
            F::Small,
            c.label,
            Align::Left,
        );
    }
    // ROLL ALL : 24 px d'accent, le de de 12 px, 10 px de chaque cote.
    let rw = (tk.s(10.0)
        + tk.icon.lg as f32
        + tk.sp.x5
        + tk.text_w(F::LabelBold, "ROLL ALL")
        + tk.s(10.0)
        + 2.0)
        .ceil();
    let rr = fl.place(rw);
    b.button_ex(
        R::new(rr.x, rr.y - (tk.h.lg - bh) / 2.0, rr.w, tk.h.lg),
        Ctl::SeqRollAll,
        "ROLL ALL",
        Some(cp_ui::Icon::Dices),
        true,
        true,
        crate::build::Tone::Accent,
        "Roll every lane at once, each by its own DICE amount",
    );
    let rr = fl.place(bh);
    b.icon_btn(
        rr,
        Ctl::SeqRemove,
        cp_ui::Icon::Trash,
        false,
        "Take the sequencer off the track. Its settings stay with the track and come back with ADD SEQUENCER.",
    );
    let cap = if !on {
        "Off".to_string()
    } else if st & 2 != 0 {
        "Following the transport".into()
    } else if st & 1 != 0 {
        "Running free".into()
    } else {
        "Stopped".into()
    };
    let note = j.r(18);
    let cap = if note >= 0.0 && st & 4 != 0 {
        format!("{cap}  {}", note_name(note as u8))
    } else {
        cap
    };
    let rest = fl.room();
    if rest >= tk.text_w(F::Label, &cap) + 2.0 {
        b.text(
            R::new(fl.x, fl.y, rest, bh),
            &cap,
            F::Label,
            c.dim,
            Align::Right,
        );
    }
    y = fl.bottom() + row_gap;
    // Les patterns (la maquette) : PATTERN (10 / 600, 48 px), seize cases
    // creuses de 19 x 20 (2 px entre), les notes et le moment a droite.
    if j.has(226) {
        let ph = tk.h.sm;
        let mut fl = Flow::new(r.x, y, r.w, ph, tk.sp.x2);
        let rr = fl.place(
            tk.s(48.0)
                .max(tk.text_w(F::CapsSm, "PATTERN").ceil() + tk.sp.x4),
        );
        b.text(rr, "PATTERN", F::CapsSm, c.dim, Align::Left);
        let cur = j.r(219).round() as i64;
        let mask = j.r(220) as u64;
        let next = j.r(221).round() as i64;
        for k in 0..16u8 {
            let def = mask & (1 << k) != 0;
            let rr = fl.place(tk.s(19.0));
            b.push(
                rr,
                Ctl::SeqPattern(k),
                Look::Chip {
                    label: format!("{}", k + 1),
                    on: cur == k as i64,
                    standby: next == k as i64,
                    amber: false,
                    enabled: true,
                    kind: Chip::Cell,
                },
                if def {
                    "Click: play this pattern · right-click: copy, paste, clear"
                } else {
                    "An empty pattern: born a copy of the current one"
                },
            );
        }
        let pn = j.r(223).round() as i64;
        let notes = if pn <= 0 {
            "Notes off".to_string()
        } else {
            format!("Notes C{}", pn - 2)
        };
        let when = PAT_WHEN[(j.r(224).round() as usize).min(3)];
        // Sans fleche (la maquette) : 7 px, le nom, 7 px.
        let small_w = |t: &str| (tk.text_w(F::Small, t) + tk.s(14.0) + 2.0).ceil();
        let (nw, ww) = (small_w(&notes), small_w(when));
        let need = nw + tk.sp.x2 + ww;
        // A droite de la rangee quand elle y tient (la maquette), sinon a la
        // suite.
        let (nr, wr) = if fl.room() >= need + tk.sp.x2 {
            let x0 = r.right() - need;
            (
                R::new(x0, fl.y, nw, ph),
                R::new(x0 + nw + tk.sp.x2, fl.y, ww, ph),
            )
        } else {
            (fl.place(nw), fl.place(ww))
        };
        b.push(
            nr,
            Ctl::JsMenu(SEQ, 223),
            Look::Menu {
                label: notes,
                on: pn > 0,
                enabled: true,
                small: true,
            },
            "The MIDI notes that switch the patterns",
        );
        b.push(
            wr,
            Ctl::JsMenu(SEQ, 224),
            Look::Menu {
                label: when.to_string(),
                on: false,
                enabled: true,
                small: true,
            },
            "When a new pattern starts",
        );
        y = fl.bottom().max(nr.bottom()).max(wr.bottom()) + row_gap;
    }
    if j.r(10).round() as i64 == 2 && j.has(229) {
        let mut fl = Flow::new(r.x, y, r.w, bh, gap);
        let rr = fl.place(tk.s(48.0));
        b.text(rr, "ARP", F::CapsSm, c.dim, Align::Left);
        let order = ARP_ORDERS[(j.r(227).round() as usize).min(5)];
        let rr = fl.place(b.chip_w(order, F::Label));
        b.chip(rr, Ctl::JsMenu(SEQ, 227), order, true, true, "Arp order");
        let oct = format!("{} oct", j.r(228).round());
        let rr = fl.place(b.chip_w(&oct, F::Label));
        b.chip(rr, Ctl::JsMenu(SEQ, 228), &oct, true, true, "Arp octaves");
        let rr = fl.place(b.chip_w("LATCH", F::Label));
        b.chip(
            rr,
            Ctl::JsToggle(SEQ, 229),
            "LATCH",
            j.r(229) > 0.5,
            true,
            "Latch: the chord stays after the keys are released",
        );
        y = fl.bottom() + row_gap;
    }
    // Les neuf voies (la maquette) : le nom (50 px), 6, les pas, 6, quatre
    // petits boutons de 28 px (leur nom une fois en tete de colonne, la
    // valeur en bulle), 6, le de de 22 px ; 28 px par voie, 3 entre.
    let running = st & 1 != 0;
    let lw = tk.s(50.0);
    let kk = tk.h.row;
    let dw = tk.h.md;
    let cg = tk.sp.x6;
    let rw = cg + 4.0 * kk + cg + dw;
    let rh = tk.h.row;
    let sw = (r.w - lw - cg - rw).max(b.s(160.0));
    let sx = r.x + lw + cg;
    let kx0 = sx + sw + cg;
    let dx = kx0 + 4.0 * kk + cg;
    // L'en-tete : les numeros des pas (9 px, 1 5 9 13) sur les pas, les noms
    // des boutons (9 / 600) centres sur leurs colonnes.
    let hh = tk.s(12.0);
    let sg = tk.sp.x2;
    let cw = (sw - sg * 15.0) / 16.0;
    for k in [0usize, 4, 8, 12] {
        b.text(
            R::new(sx + (cw + sg) * k as f32, y, 2.0 * cw, hh),
            &format!("{}", k + 1),
            F::Tiny,
            c.faint,
            Align::Left,
        );
    }
    for (i, name) in ["MUT", "DICE", "LO", "HI"].iter().enumerate() {
        b.text(
            R::new(kx0 + kk * i as f32, y, kk, hh),
            name,
            F::Micro,
            c.dim,
            Align::Center,
        );
    }
    y += hh + tk.sp.x3;
    let line = tk.s(13.0);
    for (l, lane) in LANES.iter().enumerate() {
        let base = lane_base(l);
        let ly = y;
        let name = if l == 1 && j.r(10).round() as i64 == 2 {
            "TONE"
        } else {
            lane.name
        };
        // Le nom (11 / 700) et la vitesse (10 px) : deux lignes de 13 px.
        let ny = ly + ((rh - 2.0 * line) / 2.0).round();
        b.text(
            R::new(r.x, ny, lw, line),
            name,
            F::LabelBold,
            c.bright,
            Align::Left,
        );
        if l >= 7 {
            let slot = if l == 7 { 221 } else { 222 };
            let ds = tk.s(7.0);
            let nx = r.x + tk.text_w(F::LabelBold, name).ceil() + tk.sp.x5;
            b.push(
                R::new(nx.min(r.x + lw - ds), ny + (line - ds) / 2.0, ds, ds),
                Ctl::TileDot(slot),
                Look::Dot {
                    color: src_color(th, slot),
                    hollow: false,
                },
                "Drag onto a knob: this lane modulates it",
            );
        }
        // La vitesse de la voie (1x, 1/2x...) : un petit texte qu'un clic
        // ouvre en menu.
        b.push(
            R::new(r.x, ny + line, lw, line),
            Ctl::JsMenu(SEQ, base + 17),
            Look::Text {
                s: SPEEDS[(j.r(base + 17).round() as usize).min(8)].to_string(),
                font: F::Small,
                color: c.dim,
                align: Align::Left,
            },
            "Lane speed (polyrhythm)",
        );
        let len = j.r(base + 16).round().clamp(1.0, 16.0) as u8;
        b.push(
            R::new(sx, ly, sw, tk.sp.x2),
            Ctl::SeqLen(l as u8),
            Look::Fader {
                v: (len as f64 - 1.0) / 15.0,
                label: String::new(),
                enabled: len < 16,
                bi: None,
            },
            &format!("Length: {len} steps"),
        );
        let vals: Vec<f64> = (0..16)
            .map(|k| ((j.r(base + k) - lane.min) / (lane.max - lane.min)).clamp(0.0, 1.0))
            .collect();
        b.push(
            R::new(sx, ly + tk.sp.x2, sw, rh - 2.0 * tk.sp.x2),
            Ctl::SeqLane(l as u8),
            Look::Steps {
                n: 16,
                vals,
                len,
                play: running.then(|| lane_pos(j, l)),
                origin: (lane.origin - lane.min) / (lane.max - lane.min),
                color: if l >= 7 {
                    src_color(th, if l == 7 { 221 } else { 222 })
                } else {
                    c.accent
                },
                bools: lane.bools,
            },
            "Paint the steps",
        );
        let num = |v: f64| {
            format!("{v:.4}")
                .trim_end_matches('0')
                .trim_end_matches('.')
                .to_string()
        };
        // (curseur, nom, valeur, explication) : la bulle dit la valeur,
        // l'infobulle « NOM · valeur » puis ce qu'il fait.
        let mut list: Vec<(usize, &str, String, &str)> = vec![
            (
                base + 18,
                "MUT",
                format!("{:.0} %", j.r(base + 18)),
                "Mutation: at each loop, every step has this chance to be re-rolled (0 %: the loop never changes)",
            ),
            (
                base + 19,
                "DICE",
                format!("{:.0} %", j.r(base + 19)),
                "How far ROLL moves the steps toward a new draw (100 %: all new). Only when ROLL is clicked; for every loop, use MUT",
            ),
        ];
        if lane.bools {
            list.push((
                base + 21,
                "DENS",
                format!("{:.0} %", j.r(base + 21) * 100.0),
                "Density: the share of steps a draw turns on",
            ));
        } else {
            list.push((
                base + 20,
                "LO",
                num(j.r(base + 20)),
                "The lowest value a draw can give",
            ));
            list.push((
                base + 21,
                "HI",
                num(j.r(base + 21)),
                "The highest value a draw can give",
            ));
        }
        for (i, (p, nm, val, tip)) in list.into_iter().enumerate() {
            b.mini_knob(
                R::new(kx0 + kk * i as f32, ly, kk, rh),
                Ctl::Js(SEQ, p),
                j.n(p),
                &val,
                true,
                false,
                &format!("{nm} · {val}\n{tip}"),
            );
        }
        b.icon_btn(
            R::new(dx, ly + (rh - dw) / 2.0, dw, dw),
            Ctl::SeqRoll(l as u8),
            cp_ui::Icon::Dices,
            false,
            "Roll this lane now, by its DICE amount (MUT re-rolls at every loop)",
        );
        y += rh + tk.sp.x3;
    }
    b.clip = None;
    b.dy = 0.0;
    y - tk.sp.x3 - r.y + 2.0 * py
}

// Une coulee de controles : de gauche a droite, a la ligne quand la place
/// manque. Rien ne s'etire, rien ne deborde.
pub(crate) struct Flow {
    x0: f32,
    pub(crate) x: f32,
    pub(crate) y: f32,
    w: f32,
    h: f32,
    gap: f32,
}

impl Flow {
    pub(crate) fn new(x: f32, y: f32, w: f32, h: f32, gap: f32) -> Flow {
        Flow {
            x0: x,
            x,
            y,
            w,
            h,
            gap,
        }
    }

    /// La place d'un controle de largeur `w`.
    pub(crate) fn place(&mut self, w: f32) -> R {
        if self.x > self.x0 && self.x + w > self.x0 + self.w {
            self.x = self.x0;
            self.y += self.h + self.gap;
        }
        let r = R::new(self.x, self.y, w, self.h);
        self.x += w + self.gap;
        r
    }

    /// La place qui reste sur la ligne courante.
    pub(crate) fn room(&self) -> f32 {
        (self.x0 + self.w - self.x).max(0.0)
    }

    pub(crate) fn bottom(&self) -> f32 {
        self.y + self.h
    }
}
