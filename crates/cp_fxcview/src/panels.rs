//! Les reglages des effets internes montres dans les panneaux : le
//! sequenceur, et l'editeur d'une enveloppe ENV 1-4 (celles du JSFX des
//! notes). Chaque controle nomme le curseur qu'il tient
//! (`Ctl::Js(onglet, p)`) ; le module ecrit la valeur (normalisee pour une
//! forme `:log` / `:sqr`).

use std::borrow::Cow;

use cp_fxc::slots::notes::{self, E_RELEASE, E_SUSTAIN, E_SYNC, ENV_OUT, ENV_RANGE, env_p};
use cp_gfx::text::Align;
use cp_gfx::{Canvas, Color};
use cp_ui::Tokens;
use cp_ui::paint::{Corners, rline, rrect, rrect_c};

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

/// Les temps d'une enveloppe des notes (`n` = 1..4 : DLY, A, H, D en
/// secondes, S de 0 a 1, R) : ENV 1 avec la Source, ceux de son AMP.
pub(crate) fn env_times(d: &Data, n: u8) -> [f64; 6] {
    use cp_source::{AMP_ENV, dh_s, time_s};
    if n <= 1 {
        if let Some(j) = d.source {
            let v = |i: usize| j.n(i);
            return [
                dh_s(v(AMP_ENV[0])),
                time_s(v(AMP_ENV[1])),
                dh_s(v(AMP_ENV[2])),
                time_s(v(AMP_ENV[3])),
                v(AMP_ENV[4]),
                time_s(v(AMP_ENV[5])),
            ];
        }
    }
    let nj = notes_or_default(d);
    let p = env_params(n);
    std::array::from_fn(|k| nj.r(p[k]))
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

// ---------------------------------------------------------------------------
// Ce que le JSFX joue d'un pas, et la regle d'une voie
// ---------------------------------------------------------------------------

/// Les voies a part : PITCH et OCT (des rangees, une par valeur).
pub const PITCH: usize = 1;
pub const OCT: usize = 2;

/// Les gammes du sequenceur (son curseur `Scale` : 0 Chromatic .. 15
/// Octaves), comme `seq_mask` du JSFX : le bit k dit « k demi-tons au-dessus
/// de la tonique est un degre ».
pub const SEQ_MASKS: [u32; 16] = [
    4095, 2741, 1453, 1709, 1451, 2773, 1717, 1387, 2477, 2733, 661, 1193, 1257, 1365, 129, 1,
];

/// L'arrondi du JSFX, `floor(x + 0.5)` (celui de Rust differe a -0,5).
pub fn jround(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// La valeur brute qu'un pas peint (0..1, `Act::Step`) devient : la loi du
/// module, la meme pour la vue et pour lui.
pub fn lane_raw(l: usize, v: f64) -> f64 {
    let lane = &LANES[l % LANES.len()];
    let raw = lane.min + v.clamp(0.0, 1.0) * (lane.max - lane.min);
    if lane.bools {
        if v > 0.5 { 1.0 } else { 0.0 }
    } else if lane.int {
        raw.round()
    } else {
        raw
    }
}

/// Le 0..1 qu'un pas ecrit pour valoir `raw` (l'inverse de [`lane_raw`]).
pub fn lane_norm(l: usize, raw: f64) -> f64 {
    let lane = &LANES[l % LANES.len()];
    ((raw - lane.min) / (lane.max - lane.min)).clamp(0.0, 1.0)
}

const SHARPS: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];
const FLATS: [&str; 12] = [
    "C", "D♭", "D", "E♭", "E", "F", "G♭", "G", "A♭", "A", "B♭", "B",
];

/// Les degres d'une gamme du sequenceur : les demi-tons au-dessus de la
/// tonique (`seq_degs` du JSFX).
pub fn scale_degrees(sc: usize) -> Vec<i32> {
    let mask = SEQ_MASKS[sc.min(15)];
    let d: Vec<i32> = (0..12).filter(|k| mask >> k & 1 != 0).collect();
    if d.is_empty() { vec![0] } else { d }
}

/// Une gamme s'ecrit-elle en bemols ? Celle des deux orthographes ou chaque
/// degre garde sa lettre (do mineur : E♭, pas D#) ; a egalite, l'armure de
/// la tonalite (la relative majeure d'une gamme mineure).
fn spell_flats(degs: &[i32], root: i32) -> bool {
    let dups = |t: &[&str; 12]| {
        let mut seen = [false; 7];
        let mut n = 0;
        for d in degs {
            let l = t[(root + d).rem_euclid(12) as usize].as_bytes()[0];
            let i = (l.saturating_sub(b'A') as usize).min(6);
            if seen[i] {
                n += 1;
            }
            seen[i] = true;
        }
        n
    };
    let (s, f) = (dups(&SHARPS), dups(&FLATS));
    if s != f {
        return f < s;
    }
    let key = if degs.contains(&4) {
        root
    } else if degs.contains(&3) {
        (root + 3) % 12
    } else {
        root
    };
    matches!(key, 1 | 3 | 5 | 8 | 10)
}

/// Un entier signe comme on le lit (« +7 », « 0 », « -2 »).
pub fn signed(v: i32) -> String {
    if v > 0 {
        format!("+{v}")
    } else {
        v.to_string()
    }
}

/// Ce que le sequenceur joue d'un pas de PITCH : sa gamme, sa tonique, sa
/// transposition. Le JSFX : `nt = tonic + deg_semi(PITCH) + 12 * OCT +
/// transp + in_tr`, arrondi, borne a 0..127. La vue montre la note a OCT 0,
/// sans les notes entrantes (une voie OCT et un clavier a part).
#[derive(Clone, Debug, PartialEq)]
pub struct Tonal {
    /// Les demi-tons de chaque degre au-dessus de la tonique.
    pub degs: Vec<i32>,
    /// La note MIDI de la tonique (`Octave`, `Root`).
    pub tonic: i32,
    pub transp: i32,
    /// La gamme s'ecrit en bemols.
    pub flats: bool,
    /// Keys = Arp : PITCH est un rang dans l'accord tenu (TONE), sans gamme
    /// ni tonique.
    pub arp: bool,
}

impl Tonal {
    pub fn of(j: &Js) -> Tonal {
        let sc = jround(j.r(7)).clamp(0.0, 15.0) as usize;
        let root = jround(j.r(6)).clamp(0.0, 11.0) as i32;
        let degs = scale_degrees(sc);
        Tonal {
            tonic: 12 * (jround(j.r(8)) as i32 + 1) + root,
            transp: jround(j.r(9)) as i32,
            flats: spell_flats(&degs, root),
            degs,
            arp: jround(j.r(10)) as i32 == 2,
        }
    }

    /// Le nombre de degres d'une octave.
    pub fn n(&self) -> i32 {
        self.degs.len().max(1) as i32
    }

    /// Les demi-tons du degre `d` au-dessus de la tonique (`deg_semi`).
    pub fn semis(&self, d: f64) -> i32 {
        let d = jround(d) as i32;
        let n = self.n();
        d.div_euclid(n) * 12 + self.degs[d.rem_euclid(n) as usize]
    }

    /// La note jouee (OCT a 0), bornee comme le JSFX.
    pub fn note(&self, d: f64) -> i32 {
        (self.tonic + self.semis(d) + self.transp).clamp(0, 127)
    }

    /// Le degre est-il une tonique (le debut d'une octave de la gamme) ?
    pub fn tonic_row(&self, d: i32) -> bool {
        d.rem_euclid(self.n()) == 0
    }

    /// La note sans son octave, dans l'orthographe de la gamme.
    pub fn pc(&self, n: i32) -> &'static str {
        let t = if self.flats { &FLATS } else { &SHARPS };
        t[n.rem_euclid(12) as usize]
    }

    /// Le nom d'une note MIDI (« E♭4 » ; 60 = C4).
    pub fn name(&self, n: i32) -> String {
        format!("{}{}", self.pc(n), n.div_euclid(12) - 1)
    }

    /// La bulle d'un pas : « G4 · +7 st » (les demi-tons depuis la tonique) ;
    /// en arpege, son rang dans l'accord.
    pub fn text(&self, d: f64) -> String {
        if self.arp {
            return format!("Tone {}", signed(jround(d) as i32));
        }
        let n = self.note(d);
        format!("{} · {} st", self.name(n), signed(n - self.tonic))
    }

    /// L'etiquette d'une rangee : la note, son octave sur une tonique.
    pub fn label(&self, d: i32) -> String {
        if self.arp {
            return signed(d);
        }
        let n = self.note(d as f64);
        if self.tonic_row(d) {
            self.name(n)
        } else {
            self.pc(n).to_string()
        }
    }
}

/// La regle d'une voie : ou chaque valeur se dessine, ce qu'un point vise.
/// En unites du JSFX. Les `y` sont ceux de la voie (son haut a 0) dans son
/// aspect, ceux de la fenetre pendant un geste ([`Ruler::moved`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ruler {
    pub lane: u8,
    /// La course montree : en bas, en haut.
    pub lo: f64,
    pub hi: f64,
    /// Les y de `lo` et de `hi`.
    pub y_lo: f32,
    pub y_hi: f32,
    /// Le pas de l'aimant (0 : aucun).
    pub grid: f64,
    /// La plus petite difference (1 : une voie entiere ; 0 : continue).
    pub unit: f64,
    /// Une rangee par valeur, a pas egal (PITCH : un degre de la gamme).
    pub rows: bool,
}

impl Ruler {
    /// La regle d'une voie ouverte : PITCH sur `lo..hi` en degres (une
    /// rangee par degre), OCT par octaves, les autres sur toute leur course
    /// (l'aimant par 5 % du haut de la course).
    pub fn open(l: usize, lo: f64, hi: f64, y_lo: f32, y_hi: f32) -> Ruler {
        let lane = &LANES[l % LANES.len()];
        let rows = l == PITCH || l == OCT;
        let (lo, hi) = if l == PITCH {
            (lo, hi)
        } else {
            (lane.min, lane.max)
        };
        Ruler {
            lane: l as u8,
            lo,
            hi,
            y_lo,
            y_hi,
            grid: if rows || lane.bools {
                0.0
            } else {
                0.05 * lane.max
            },
            unit: if lane.int { 1.0 } else { 0.0 },
            rows,
        }
    }

    /// La regle d'une voie repliee : toute sa course, a la resolution de la
    /// voie (le geste d'avant : le haut de la case en haut de la course).
    pub fn compact(l: usize, y_lo: f32, y_hi: f32) -> Ruler {
        let lane = &LANES[l % LANES.len()];
        Ruler {
            lane: l as u8,
            lo: lane.min,
            hi: lane.max,
            y_lo,
            y_hi,
            grid: 0.0,
            unit: if lane.int { 1.0 } else { 0.0 },
            rows: false,
        }
    }

    /// La meme, decalee de `dy` (de la voie a la fenetre).
    pub fn moved(&self, dy: f32) -> Ruler {
        Ruler {
            y_lo: self.y_lo + dy,
            y_hi: self.y_hi + dy,
            ..*self
        }
    }

    /// Le y d'une valeur (bornee a la course).
    pub fn y_of(&self, raw: f64) -> f32 {
        let t = ((raw - self.lo) / (self.hi - self.lo).max(1e-9)).clamp(0.0, 1.0);
        self.y_lo + (self.y_hi - self.y_lo) * t as f32
    }

    /// La valeur continue sous `y` (bornee a la course).
    pub fn raw_of_y(&self, y: f32) -> f64 {
        let span = self.y_lo - self.y_hi;
        let t = if span.abs() < 1e-3 {
            0.0
        } else {
            ((self.y_lo - y) / span).clamp(0.0, 1.0)
        };
        self.lo + (self.hi - self.lo) * t as f64
    }

    /// Une valeur calee : sur l'aimant s'il est pris, puis sur la
    /// resolution de la voie, dans la course.
    pub fn quant(&self, raw: f64, snap: bool) -> f64 {
        let lane = &LANES[self.lane as usize % LANES.len()];
        let mut v = raw;
        if snap && self.grid > 0.0 {
            v = (v / self.grid).round() * self.grid;
        }
        if self.unit > 0.0 {
            v = (v / self.unit).round() * self.unit;
        }
        v.clamp(self.lo.max(lane.min), self.hi.min(lane.max))
    }

    /// La valeur que vise `y` : une rangee (PITCH, OCT), un cran de l'aimant
    /// (`snap`), sinon la resolution de la voie.
    pub fn raw_at(&self, y: f32, snap: bool) -> f64 {
        self.quant(self.raw_of_y(y), snap)
    }

    /// Le 0..1 que le geste ecrit (`Act::Step`).
    pub fn norm(&self, raw: f64) -> f64 {
        lane_norm(self.lane as usize, raw)
    }

    /// Les pixels d'une unite de la course.
    pub fn px_per_unit(&self) -> f32 {
        ((self.y_lo - self.y_hi) / (self.hi - self.lo).max(1e-9) as f32).abs()
    }

    /// Le cran de la molette : un degre, une unite ; une voie continue, 1 %
    /// de sa course (Shift : 0,1 %).
    pub fn wheel_step(&self, fine: bool) -> f64 {
        if self.unit > 0.0 {
            self.unit
        } else {
            let span = self.hi - self.lo;
            if fine { span * 0.001 } else { span * 0.01 }
        }
    }

    /// Une valeur deplacee de `n` crans de molette, dans la course de la
    /// voie (une voie ouverte s'elargit pour la montrer).
    pub fn wheeled(&self, raw: f64, n: f64, fine: bool) -> f64 {
        let lane = &LANES[self.lane as usize % LANES.len()];
        let step = self.wheel_step(fine);
        let mut v = raw + n * step;
        if self.unit > 0.0 {
            v = jround(v / self.unit) * self.unit;
        }
        v.clamp(lane.min, lane.max)
    }
}

/// La course montree d'une voie PITCH ouverte, en degres : de LO a HI, et
/// tout pas qui en sort ; au moins une octave de la gamme (et 4 rangees).
pub fn pitch_range(j: &Js, n: i32) -> (f64, f64) {
    let b = lane_base(PITCH);
    let (lo_k, hi_k) = (j.r(b + 20), j.r(b + 21));
    let mut lo = lo_k.min(hi_k);
    let mut hi = lo_k.max(hi_k);
    for k in 0..16 {
        lo = lo.min(j.r(b + k));
        hi = hi.max(j.r(b + k));
    }
    let (min, max) = (LANES[PITCH].min, LANES[PITCH].max);
    lo = jround(lo).clamp(min, max);
    hi = jround(hi).clamp(min, max);
    let span = n.max(4) as f64;
    if hi - lo < span {
        hi = (lo + span).min(max);
        lo = (hi - span).max(min);
    }
    (lo, hi)
}

/// Un pourcentage lisible (une decimale quand il en a une).
fn pct(v: f64) -> String {
    let p = v * 100.0;
    if (p - p.round()).abs() < 0.05 {
        format!("{:.0} %", p)
    } else {
        format!("{p:.1} %")
    }
}

/// La valeur d'une voie dite comme le JSFX la joue : « G4 · +7 st », « 96 »,
/// « 50 % », « +1 oct », « ON ».
pub fn value_text(l: usize, raw: f64, tonal: &Tonal) -> String {
    match l {
        0 | 6 => (if raw > 0.5 { "ON" } else { "OFF" }).to_string(),
        PITCH => tonal.text(raw),
        OCT => format!("{} oct", signed(jround(raw) as i32)),
        3 => format!("{}", jround(raw) as i32),
        4 | 5 => format!("{} %", jround(raw) as i32),
        _ => pct(raw),
    }
}

/// La valeur du pas `k` de la voie `l`.
pub fn step_text(j: &Js, l: usize, k: usize) -> String {
    value_text(l, j.r(lane_base(l) + k), &Tonal::of(j))
}

/// Les guides d'une voie ouverte : (valeur, fort, etiquette). PITCH : un
/// degre par rangee, la tonique forte ; OCT : chaque octave, 0 fort ; VEL et
/// GATE : 25 / 50 / 75 / 100 % ; CHANCE et MOD : 0 a 100 %. Une bascule n'en
/// a pas.
pub fn guides(l: usize, ruler: &Ruler, tonal: &Tonal) -> Vec<(f64, bool, String)> {
    let lane = &LANES[l % LANES.len()];
    if lane.bools {
        return Vec::new();
    }
    match l {
        PITCH => (jround(ruler.lo) as i32..=jround(ruler.hi) as i32)
            .map(|d| (d as f64, tonal.tonic_row(d), tonal.label(d)))
            .collect(),
        OCT => (-2..=2).map(|o| (o as f64, o == 0, signed(o))).collect(),
        _ => [0.0, 0.25, 0.5, 0.75, 1.0]
            .iter()
            .map(|p| (p * lane.max, *p))
            .filter(|(v, _)| *v >= lane.min)
            .map(|(v, p)| (v, p == 0.5 || p == 1.0, pct(p)))
            .collect(),
    }
}

/// Ce que dit une voie ouverte sous son nom : la gamme, la course.
fn range_text(l: usize, tonal: &Tonal, j: &Js) -> String {
    const SHORT: [&str; 16] = [
        "Chromatic",
        "Major",
        "Minor",
        "Dorian",
        "Phrygian",
        "Lydian",
        "Mixolyd.",
        "Locrian",
        "Harm. min",
        "Mel. min",
        "Maj. pent",
        "Min. pent",
        "Blues",
        "Whole tone",
        "Fifths",
        "Octaves",
    ];
    match l {
        PITCH if tonal.arp => "Held chord".to_string(),
        PITCH => {
            let sc = jround(j.r(7)).clamp(0.0, 15.0) as usize;
            if sc == 0 {
                SHORT[0].to_string()
            } else {
                format!("{} {}", tonal.pc(tonal.tonic), SHORT[sc])
            }
        }
        OCT => "±2 oct".to_string(),
        3 => "1–127".to_string(),
        4 => "1–100 %".to_string(),
        _ => "0–100 %".to_string(),
    }
}

/// Une voie ouverte en grand (son aspect) : ses pas, ses guides, la bulle
/// de chaque pas. Les y sont relatifs au haut de la voie.
#[derive(Clone, Debug, PartialEq)]
pub struct LaneLook {
    pub ruler: Ruler,
    /// Les valeurs brutes des seize pas.
    pub vals: Vec<f64>,
    pub len: u8,
    pub play: Option<u8>,
    /// Les pas que TRIG eteint (estompes).
    pub muted: Vec<bool>,
    pub bools: bool,
    /// Les guides : (y, fort).
    pub guides: Vec<(f32, bool)>,
    /// Le pas vise (survole ou peint).
    pub hot: Option<u8>,
    pub color: Color,
    /// La bulle de chaque pas.
    pub texts: Vec<String>,
}

impl LaneLook {
    /// Le y (relatif) ou la bulle d'un pas s'accroche : au-dessus de sa
    /// valeur ; une bascule, en haut.
    pub fn anchor_y(&self, k: usize, s: f32) -> f32 {
        if self.bools {
            (24.0 * s).round()
        } else {
            self.ruler.y_of(self.vals.get(k).copied().unwrap_or(0.0))
        }
    }
}

/// Les etiquettes d'une voie ouverte dans sa gouttiere `g` (9 px, a droite,
/// centrees sur leur guide ; les fortes en clair). Trop serrees, les
/// fortes d'abord, puis celles qui ont leurs 10 px.
pub(crate) fn gutter(b: &mut B, g: R, ruler: &Ruler, gl: &[(f64, bool, String)]) {
    let tk = b.tk;
    let lh = tk.s(10.0);
    let mut placed: Vec<f32> = Vec::new();
    for pass in [true, false] {
        for (v, strong, t) in gl.iter().filter(|x| x.1 == pass) {
            let y = g.y + ruler.y_of(*v);
            if placed.iter().any(|p| (p - y).abs() < lh) {
                continue;
            }
            placed.push(y);
            let (font, color) = if *strong {
                (F::Micro, tk.c.bright)
            } else {
                (F::Tiny, tk.c.dim)
            };
            b.text(
                R::new(g.x, (y - lh / 2.0).round(), g.w, lh),
                t,
                font,
                color,
                Align::Right,
            );
        }
    }
}

/// La case du pas `k` (sur `n`) dans une voie ouverte : le seizieme de la
/// largeur, 3 px de chaque cote.
pub fn open_cell(r: R, k: usize, n: usize, s: f32) -> R {
    let n = n.max(1) as f32;
    let x0 = r.x + r.w * k as f32 / n;
    let w = r.w / n;
    let m = (3.0 * s).round().min(w * 0.25);
    R::new(x0 + m, r.y, (w - 2.0 * m).max(1.0), r.h)
}

/// Dessine une voie ouverte (la maquette `SeqLanes`) : un creux, les
/// colonnes des pas (plus claires a chaque temps), les guides, puis chaque
/// pas en court bloc a sa valeur sur sa tige, l'accent ; estompe quand TRIG
/// l'eteint ou hors de la longueur ; le pas vise eclaire et cerne.
pub(crate) fn draw_lane(cv: &mut Canvas<'_>, tk: &Tokens, r: R, lk: &LaneLook) {
    let c = tk.c;
    let s = tk.scale;
    rrect(cv, r.x, r.y, r.w, r.h, tk.r.chip, c.field);
    rline(cv, r.x, r.y, r.w, r.h, tk.r.chip, 1.0, c.seam);
    let n = lk.vals.len().max(1);
    if let Some(p) = lk.play {
        let a = R::new(
            (r.x + r.w * p as f32 / n as f32).round(),
            r.y + 1.0,
            (r.w / n as f32).round(),
            r.h - 2.0,
        );
        cv.fill_rect(a.x, a.y, a.w, a.h, c.bright.fade(0.07));
    }
    for i in 1..n {
        let x = (r.x + r.w * i as f32 / n as f32).round();
        let col = if i % 4 == 0 { c.raised } else { c.bg };
        cv.fill_rect(x, r.y + 1.0, 1.0, r.h - 2.0, col);
    }
    let faint = c.bg.mix(c.bar, 0.6);
    for (y, strong) in &lk.guides {
        let y = (r.y + y).round();
        cv.fill_rect(
            r.x + 1.0,
            y,
            r.w - 2.0,
            1.0,
            if *strong { c.select } else { faint },
        );
    }
    let beat_of = |col: Color| {
        if col == c.accent {
            c.accent_beat
        } else {
            col.mix(c.bright, 0.2)
        }
    };
    let hot_of = |col: Color| {
        if col == c.accent {
            c.value
        } else {
            col.mix(c.bright, 0.4)
        }
    };
    let rr = tk.r.cell;
    for (k, v) in lk.vals.iter().enumerate() {
        let cell = open_cell(r, k, n, s);
        let (x, w) = (
            cell.x.round(),
            (cell.right().round() - cell.x.round()).max(1.0),
        );
        let beat = k % 4 == 0;
        let hot = lk.hot == Some(k as u8);
        let base = if beat { beat_of(lk.color) } else { lk.color };
        let mut a = if (k as u8) < lk.len { 1.0 } else { 0.3 };
        if lk.muted.get(k).copied().unwrap_or(false) {
            a = f32::min(a, 0.35);
        }
        if lk.bools {
            // Une bascule : une barre pleine, du haut au bas.
            if *v > 0.5 {
                let col = if hot { hot_of(lk.color) } else { base };
                rrect_c(
                    cv,
                    x,
                    r.y + 1.0,
                    w,
                    r.h - 2.0,
                    rr,
                    Corners::TOP,
                    col.fade(a),
                );
            }
            continue;
        }
        let y = (r.y + lk.ruler.y_of(*v)).round();
        let bh = if lk.ruler.rows { tk.s(6.0) } else { tk.s(4.0) };
        // La tige : de la valeur au bas, l'accent leger.
        let stem = if lk.ruler.rows { 0.12 } else { 0.30 };
        let bot = r.bottom() - 1.0;
        if bot - y > 1.0 {
            rrect_c(
                cv,
                x,
                y,
                w,
                bot - y,
                rr,
                Corners::TOP,
                lk.color.fade(stem * a),
            );
        }
        let by = (y - bh / 2.0).round();
        if hot {
            let g = tk.s(2.0);
            rrect(
                cv,
                x - g,
                by - g,
                w + 2.0 * g,
                bh + 2.0 * g,
                rr + g,
                c.value.fade(0.35),
            );
        }
        let col = if hot { hot_of(lk.color) } else { base };
        rrect(cv, x, by, w, bh, rr, col.fade(a));
    }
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
    // Les neuf voies (la maquette `SeqLanes`) : le nom (62 px, son chevron),
    // 6, la gouttiere des etiquettes (34 px), 6, les pas, 6, quatre petits
    // boutons de 28 px (leur nom une fois en tete de colonne, la valeur en
    // bulle), 6, le de de 22 px ; 28 px par voie, 3 entre. Un clic sur un nom
    // ouvre sa voie en grand (170 px) : chaque valeur y a sa place, ses
    // etiquettes dans la gouttiere.
    let running = st & 1 != 0;
    let lw = tk.s(62.0);
    let gw = tk.s(34.0);
    let kk = tk.h.row;
    let dw = tk.h.md;
    let cg = tk.sp.x6;
    let rw = cg + 4.0 * kk + cg + dw;
    let rh = tk.h.row;
    let lead = lw + cg + gw + cg;
    let sw = (r.w - lead - rw).max(b.s(160.0));
    let sx = r.x + lead;
    let gx = r.x + lw + cg;
    let kx0 = sx + sw + cg;
    let dx = kx0 + 4.0 * kk + cg;
    let arp = j.r(10).round() as i64 == 2;
    let tonal = Tonal::of(j);
    let focus = v
        .focused_lane()
        .map(|l| l as usize)
        .filter(|l| *l < LANES.len());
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
            c.dim,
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
    // La voie ouverte prend la place que le panneau laisse, jusqu'a 170 px.
    // Au moins de quoi viser (le panneau defile alors) : 10 px par degre de
    // PITCH, 120 px sinon.
    let open_h = {
        let bottom = r.y - py + r.h - py;
        let rest = (LANES.len() - 1) as f32 * (rh + tk.sp.x3) + 2.0 * tk.sp.x2;
        let max = tk.s(170.0);
        let min = match focus {
            Some(PITCH) => {
                let (lo, hi) = pitch_range(j, tonal.n());
                (hi - lo) as f32 * tk.s(10.0) + tk.s(22.0)
            }
            _ => 0.0,
        }
        .clamp(tk.s(120.0), max);
        (bottom - y - rest).floor().clamp(min, max)
    };
    let line = tk.s(13.0);
    let small = tk.s(12.0);
    let chev = tk.icon.xs as f32;
    let indent = chev + tk.sp.x3;
    let trig_off: Vec<bool> = (0..16).map(|k| j.r(lane_base(0) + k) <= 0.5).collect();
    for (l, lane) in LANES.iter().enumerate() {
        let base = lane_base(l);
        let ly = y;
        let open = focus == Some(l);
        let name = if l == PITCH && arp { "TONE" } else { lane.name };
        let lane_h = if open { open_h } else { rh - 2.0 * tk.sp.x2 };
        // Le nom (11 / 700) derriere son chevron : un clic ouvre la voie en
        // grand, un autre la replie. Repliee, le nom et la vitesse (10 px)
        // se centrent sur la rangee ; ouverte, ils se posent en haut.
        let ny = if open {
            ly + tk.s(4.0)
        } else {
            ly + ((rh - line - tk.sp.x3 - small) / 2.0).round()
        };
        let nw = tk.text_w(F::LabelBold, name).ceil();
        b.push(
            R::new(r.x, ny, (indent + nw + tk.sp.x2).min(lw), line),
            Ctl::SeqFocus(l as u8),
            Look::Panel(Shade::Nothing),
            if open {
                "Fold the lane"
            } else {
                "Open the lane tall: aim each value, snap it"
            },
        );
        b.push(
            R::new(r.x, ny + ((line - chev) / 2.0).round(), chev, chev),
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
        b.text(
            R::new(r.x + indent, ny, lw - indent, line),
            name,
            F::LabelBold,
            if open { c.accent } else { c.bright },
            Align::Left,
        );
        if l >= 7 {
            let slot = if l == 7 { 221 } else { 222 };
            let ds = tk.s(7.0);
            let nx = r.x + indent + nw + tk.sp.x5;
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
        let sy = ny + line + tk.sp.x3;
        b.push(
            R::new(r.x + indent, sy, lw - indent, small),
            Ctl::JsMenu(SEQ, base + 17),
            Look::Text {
                s: SPEEDS[(j.r(base + 17).round() as usize).min(8)].to_string(),
                font: F::Small,
                color: c.dim,
                align: Align::Left,
            },
            "Lane speed (polyrhythm)",
        );
        // Ouverte : l'aimant (les voies continues) et ce que la course
        // couvre (la gamme de PITCH).
        if open && !lane.bools {
            let mut yy = sy + small + tk.sp.x3;
            if l != PITCH && l != OCT {
                yy += tk.s(4.0);
                b.push(
                    R::new(r.x + indent, yy, tk.s(44.0), tk.h.sm),
                    Ctl::SeqSnap,
                    Look::IconChip {
                        icon: cp_ui::Icon::Magnet,
                        on: v.seq_snap,
                        enabled: true,
                        color: None,
                    },
                    "Snap: steps of 5 % · Shift: fine",
                );
                yy += tk.h.sm + tk.sp.x3;
            }
            let mut t = range_text(l, &tonal, j);
            if tk.text_w(F::Small, &t) > lw - indent {
                if let Some((_, rest)) = t.split_once(' ') {
                    t = rest.to_string();
                }
            }
            b.text(
                R::new(r.x + indent, yy, lw - indent, small),
                &t,
                F::Small,
                c.dim,
                Align::Left,
            );
        }
        let len = j.r(base + 16).round().clamp(1.0, 16.0) as u8;
        let lr = R::new(sx, ly + tk.sp.x2, sw, lane_h);
        let color = if l >= 7 {
            src_color(th, if l == 7 { 221 } else { 222 })
        } else {
            c.accent
        };
        let ctl = Ctl::SeqLane(l as u8);
        if open {
            let (lo, hi) = if l == PITCH {
                pitch_range(j, tonal.n())
            } else {
                (lane.min, lane.max)
            };
            // Les valeurs entre 12 px du haut et 10 px du bas (la maquette).
            let ruler = Ruler::open(l, lo, hi, lane_h - tk.s(10.0), tk.s(12.0));
            let vals: Vec<f64> = (0..16).map(|k| j.r(base + k)).collect();
            let gl = guides(l, &ruler, &tonal);
            gutter(b, R::new(gx, lr.y, gw, lane_h), &ruler, &gl);
            let hot =
                (v.hover == ctl || v.gesture_on(&ctl)).then(|| crate::step_at(lr, 16, v.mouse.0));
            let tip = match l {
                _ if lane.bools => "Paint the steps",
                PITCH if !arp => {
                    "Paint: one row per degree of the scale · Shift: fine · wheel: one degree · double-click: default"
                }
                _ => "Paint the steps · Shift: fine · wheel: one unit · double-click: default",
            };
            b.push(
                lr,
                ctl,
                Look::SeqLane(Box::new(LaneLook {
                    ruler,
                    texts: vals.iter().map(|x| value_text(l, *x, &tonal)).collect(),
                    vals,
                    len,
                    play: running.then(|| lane_pos(j, l)),
                    muted: if l == 0 {
                        vec![false; 16]
                    } else {
                        trig_off.clone()
                    },
                    bools: lane.bools,
                    guides: gl.iter().map(|(x, s, _)| (ruler.y_of(*x), *s)).collect(),
                    hot,
                    color,
                })),
                tip,
            );
        } else {
            let vals: Vec<f64> = (0..16)
                .map(|k| ((j.r(base + k) - lane.min) / (lane.max - lane.min)).clamp(0.0, 1.0))
                .collect();
            b.push(
                lr,
                ctl,
                Look::Steps {
                    n: 16,
                    vals,
                    len,
                    play: running.then(|| lane_pos(j, l)),
                    origin: (lane.origin - lane.min) / (lane.max - lane.min),
                    color,
                    bools: lane.bools,
                },
                if lane.bools {
                    "Paint the steps"
                } else {
                    "Paint the steps · double-click: default"
                },
            );
        }
        // La longueur : un trait tire au-dessus des pas.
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
        y += lane_h + 2.0 * tk.sp.x2 + tk.sp.x3;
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
