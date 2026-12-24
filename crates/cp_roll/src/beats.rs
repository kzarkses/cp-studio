//! BEATS : des rythmes de batterie tout prets, poses sur les sons du kit.
//!
//! Un rythme ([`Beat`]) est ecrit par sons (la grosse caisse, le charley...),
//! pas par notes : [`Map`] trouve ou est chaque son du kit ouvert, par le nom
//! de ses pads ; sans kit, ce sont les places habituelles (la grosse caisse
//! en do 2, note 36).
//!
//! Pur : [`Beat::lay`] rend des notes, la vue les montre ou les ecrit.

/// Les sons d'une batterie, dans l'ordre des pads d'usine (des la note 36).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Drum {
    Kick,
    Rim,
    Snare,
    Clap,
    Snap,
    LowTom,
    Hat,
    Conga,
    PedalHat,
    MidTom,
    OpenHat,
    Cowbell,
    Shaker,
    Crash,
    HighTom,
    Ride,
}

use Drum::*;

pub const DRUMS: [Drum; 16] = [
    Kick, Rim, Snare, Clap, Snap, LowTom, Hat, Conga, PedalHat, MidTom, OpenHat, Cowbell, Shaker,
    Crash, HighTom, Ride,
];

/// La note du premier pad.
const FIRST: i32 = 36;

/// Les groupes qu'on pose (ou pas).
pub const PARTS: [&str; 4] = ["Kick", "Snare", "Hats", "Perc"];
pub const ALL_PARTS: u8 = 0b1111;

impl Drum {
    /// Son groupe, dans [`PARTS`].
    pub fn part(self) -> usize {
        match self {
            Kick => 0,
            Rim | Snare | Clap | Snap => 1,
            Hat | PedalHat | OpenHat | Crash | Ride => 2,
            LowTom | Conga | MidTom | Cowbell | Shaker | HighTom => 3,
        }
    }

    /// Sa hauteur dans un dessin (0 : en haut).
    pub fn line(self) -> u8 {
        match self {
            Crash => 0,
            Ride => 1,
            OpenHat => 2,
            Hat | PedalHat => 3,
            Shaker => 4,
            Cowbell => 5,
            HighTom => 6,
            MidTom => 7,
            Conga => 8,
            Snap => 9,
            Rim => 10,
            Clap => 11,
            Snare => 12,
            LowTom => 13,
            Kick => 14,
        }
    }

    /// Un kit qui n'a pas ce son : ceux qui le remplacent, dans l'ordre.
    fn instead(self) -> &'static [Drum] {
        match self {
            Kick => &[LowTom],
            Rim => &[Snap, Snare, Clap],
            Snare => &[Clap, Rim, Snap],
            Clap => &[Snare, Snap, Rim],
            Snap => &[Clap, Rim, Snare],
            LowTom => &[MidTom, HighTom, Conga],
            MidTom => &[LowTom, HighTom, Conga],
            HighTom => &[MidTom, LowTom, Conga],
            Conga => &[HighTom, MidTom, LowTom, Rim],
            Cowbell => &[Rim, Conga, Ride],
            Hat => &[PedalHat, Shaker, Ride, OpenHat],
            PedalHat => &[Hat, Shaker],
            OpenHat => &[Hat, Ride, Shaker],
            Shaker => &[Hat, PedalHat],
            Ride => &[Hat, OpenHat, Shaker],
            Crash => &[OpenHat, Ride, Hat],
        }
    }

    /// Le son que dit le nom d'un pad (« BD 808 », « Snare Tight », « HHO »).
    pub fn of_name(name: &str) -> Option<Drum> {
        let s = name.to_lowercase();
        // Les mots, sans leurs numeros (« bd01 »).
        let words: Vec<&str> = s
            .split(|c: char| !c.is_alphanumeric())
            .map(|w| w.trim_matches(|c: char| c.is_ascii_digit()))
            .filter(|w| !w.is_empty())
            .collect();
        let word = |l: &[&str]| words.iter().any(|w| l.contains(w));
        let has = |l: &[&str]| l.iter().any(|k| s.contains(k));
        if has(&["hihat", "hi-hat", "hi hat", "hat"])
            || word(&["hh", "ch", "chh", "oh", "ohh", "hho", "hhc", "ph"])
        {
            return Some(if has(&["open"]) || word(&["oh", "ohh", "hho", "op"]) {
                OpenHat
            } else if has(&["pedal", "foot"]) || word(&["ph"]) {
                PedalHat
            } else {
                Hat
            });
        }
        if has(&["tom"]) && !has(&["bottom", "custom", "atom"]) {
            return Some(if has(&["low", "floor"]) || word(&["lo", "l"]) {
                LowTom
            } else if has(&["high"]) || word(&["hi", "h"]) {
                HighTom
            } else {
                MidTom
            });
        }
        let by = |l: &[&str], w: &[&str], d: Drum| (has(l) || word(w)).then_some(d);
        by(
            &["kick", "bass drum", "bassdrum"],
            &["bd", "kik", "kck", "kd"],
            Kick,
        )
        .or_else(|| {
            by(
                &["rimshot", "sidestick", "side stick"],
                &["rim", "rs", "stick"],
                Rim,
            )
        })
        .or_else(|| by(&["snare"], &["sd", "sn", "snr"], Snare))
        .or_else(|| by(&["clap"], &["cp", "clp"], Clap))
        .or_else(|| by(&["snap", "finger"], &[], Snap))
        .or_else(|| by(&["ride"], &["rd"], Ride))
        .or_else(|| {
            by(
                &["crash", "cymbal", "splash", "china"],
                &["cym", "cy"],
                Crash,
            )
        })
        .or_else(|| {
            by(
                &["shaker", "tambourine", "maraca", "cabasa"],
                &["shake", "tamb", "shk"],
                Shaker,
            )
        })
        .or_else(|| {
            by(
                &["cowbell", "clave", "agogo"],
                &["cb", "bell", "block"],
                Cowbell,
            )
        })
        .or_else(|| {
            by(
                &["conga", "bongo", "djembe", "timbale"],
                &["perc", "tabla"],
                Conga,
            )
        })
        .or_else(|| by(&[], &["lt"], LowTom))
        .or_else(|| by(&[], &["mt"], MidTom))
        .or_else(|| by(&[], &["ht"], HighTom))
    }
}

/// Ou sont les sons d'un kit : une note par son, et ce que porte chaque note.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Map {
    note: [Option<i32>; 16],
    own: Vec<(i32, Drum)>,
}

impl Map {
    /// Les sons nommes d'un kit ; vide : les places habituelles.
    pub fn of(names: &[(i32, String)]) -> Map {
        let usual = |d: Drum| FIRST + d as i32;
        if names.is_empty() {
            return Map {
                note: DRUMS.map(|d| Some(usual(d))),
                own: DRUMS.map(|d| (usual(d), d)).to_vec(),
            };
        }
        let mut m = Map::default();
        let mut strange = Vec::new();
        for (p, name) in names {
            match Drum::of_name(name) {
                Some(d) => m.own.push((*p, d)),
                None => strange.push(*p),
            }
        }
        for d in DRUMS {
            // Le premier de ce nom, celui de la place habituelle d'abord.
            let mut l = m.own.iter().filter(|o| o.1 == d).map(|o| o.0);
            let first = l.next();
            let there = first
                .filter(|p| *p == usual(d))
                .or(l.find(|p| *p == usual(d)));
            m.note[d as usize] = there.or(first);
        }
        // Des noms qui ne disent rien (« Loop 12 ») : la place decide, puis
        // l'ordre des pads. Dans un kit qui a d'autres noms clairs, elle ne
        // decide que de l'essentiel (une voix a la place de la conga reste
        // une voix).
        let lost = m.own.is_empty();
        for d in DRUMS {
            if !lost && !matches!(d, Kick | Snare | Hat) {
                continue;
            }
            if m.note[d as usize].is_none() && strange.contains(&usual(d)) {
                m.note[d as usize] = Some(usual(d));
                m.own.push((usual(d), d));
            }
        }
        if m.own.is_empty() {
            for (p, d) in strange.iter().zip([Kick, Snare, Hat, OpenHat, Clap]) {
                m.note[d as usize] = Some(*p);
                m.own.push((*p, d));
            }
        }
        m
    }

    /// La note qui joue ce son, ou celle du son qui le remplace.
    pub fn note(&self, d: Drum) -> Option<i32> {
        let at = |d: Drum| self.note[d as usize];
        at(d).or_else(|| d.instead().iter().find_map(|d| at(*d)))
    }

    /// Le son que porte une note.
    pub fn drum(&self, pitch: i32) -> Option<Drum> {
        self.own.iter().find(|o| o.0 == pitch).map(|o| o.1)
    }
}

/// Une famille de rythmes.
pub const KINDS: [&str; 8] = [
    "House", "Techno", "Hip-hop", "Trap", "Breaks", "Rock", "Latin", "Fills",
];
/// Les relances : elles se posent sur la derniere mesure.
const FILLS: u8 = 7;

/// Un rythme. Une ligne par son : un signe par pas (`X` fort, `x` normal, `o`
/// doux, `,` a peine, `.` rien ; les blancs et `|` ne comptent pas). La ligne
/// dure `bars` mesures quel que soit son nombre de pas : 16 par mesure des
/// doubles-croches, 12 des triolets, 32 un roulement.
pub struct Beat {
    pub name: &'static str,
    /// Dans [`KINDS`].
    pub kind: u8,
    pub bars: u32,
    /// Le retard d'une double-croche sur deux (0 .. 0,34 de sa duree).
    pub swing: f64,
    /// Le tempo ou il est chez lui.
    pub bpm: (u16, u16),
    pub lanes: &'static [(Drum, &'static str)],
}

/// Un coup : sa place, sa duree (noires), sa force.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tap {
    pub drum: Drum,
    pub q: f64,
    pub len: f64,
    pub vel: i32,
}

/// Une note a poser.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Laid {
    pub q: f64,
    pub len: f64,
    pub pitch: i32,
    pub vel: i32,
}

/// Ou poser un rythme : de `from` a `to` (noires), ses mesures de `bar`
/// comptees depuis `origin`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub from: f64,
    pub to: f64,
    pub bar: f64,
    pub origin: f64,
}

const EPS: f64 = 1e-6;
/// Une mesure ecrite : quatre noires.
const BAR: f64 = 4.0;

impl Beat {
    /// Ses coups, tels qu'ils sont ecrits (des mesures de quatre noires).
    pub fn taps(&self) -> Vec<Tap> {
        let all = self.bars as f64 * BAR;
        let mut out = Vec::new();
        for (drum, line) in self.lanes {
            let steps = || line.bytes().filter(|c| !matches!(c, b' ' | b'|'));
            let step = all / steps().count().max(1) as f64;
            for (i, c) in steps().enumerate() {
                let vel = match c {
                    b'X' => 120,
                    b'x' => 100,
                    b'o' => 74,
                    b',' => 44,
                    _ => continue,
                };
                out.push(Tap {
                    drum: *drum,
                    q: self.late(i as f64 * step),
                    len: step.min(0.25),
                    vel,
                });
            }
        }
        out.sort_by(|a, b| a.q.total_cmp(&b.q).then(a.drum.cmp(&b.drum)));
        out
    }

    /// Le swing : dans chaque croche, la premiere moitie s'etire.
    fn late(&self, q: f64) -> f64 {
        let t = q.rem_euclid(0.5);
        let mid = 0.25 * (1.0 + self.swing);
        let to = if t < 0.25 {
            t * mid / 0.25
        } else {
            mid + (t - 0.25) * (0.5 - mid) / 0.25
        };
        q - t + to
    }

    /// Une relance.
    pub fn is_fill(&self) -> bool {
        self.kind == FILLS
    }

    /// Ce qu'il couvre : tout le passage, ou sa derniere mesure.
    pub fn area(&self, p: &Place) -> (f64, f64) {
        if !self.is_fill() {
            return (p.from, p.to);
        }
        let bar = p.bar.max(0.25);
        let last = p.origin + ((p.to - p.origin - EPS) / bar).floor() * bar;
        (last.max(p.from), p.to)
    }

    /// Ses notes sur un kit, pour les groupes `parts` (un bit par
    /// [`PARTS`]). Deux sons sur la meme note, ou deux coups au meme
    /// endroit : le plus fort reste, et aucune note n'en couvre une autre.
    pub fn lay(&self, p: &Place, map: &Map, parts: u8) -> Vec<Laid> {
        let bar = p.bar.max(0.25);
        let (from, to) = self.area(p);
        let taps = self.taps();
        let mut out = Vec::new();
        let k0 = ((from - p.origin + EPS) / bar).floor() as i64;
        let k1 = ((to - p.origin - EPS) / bar).floor() as i64;
        for k in k0..=k1 {
            let of = if self.is_fill() {
                0
            } else {
                k.rem_euclid(self.bars.max(1) as i64)
            };
            let (a, at) = (of as f64 * BAR, p.origin + k as f64 * bar);
            for t in taps
                .iter()
                .filter(|t| t.q >= a - EPS && t.q < a + BAR - EPS)
            {
                if parts & (1 << t.drum.part()) == 0 {
                    continue;
                }
                let Some(pitch) = map.note(t.drum) else {
                    continue;
                };
                // Une mesure plus longue que quatre noires reprend au debut
                // du rythme ; une plus courte le coupe.
                let mut x = t.q - a;
                while x < bar - EPS {
                    let q = at + x;
                    if q >= from - EPS && q < to - EPS {
                        out.push(Laid {
                            q,
                            len: t.len.min(to - q),
                            pitch,
                            vel: t.vel,
                        });
                    }
                    x += BAR;
                }
            }
        }
        out.sort_by(|a, b| {
            let v = b.vel.cmp(&a.vel);
            a.pitch.cmp(&b.pitch).then(a.q.total_cmp(&b.q)).then(v)
        });
        out.dedup_by(|b, a| a.pitch == b.pitch && b.q - a.q < 0.02);
        for i in 1..out.len() {
            if out[i].pitch == out[i - 1].pitch {
                let gap = out[i].q - out[i - 1].q;
                out[i - 1].len = out[i - 1].len.min(gap);
            }
        }
        out.sort_by(|a, b| a.q.total_cmp(&b.q).then(a.pitch.cmp(&b.pitch)));
        out
    }

    /// Une note deja la dans ce que le rythme couvre, sur un son des groupes
    /// `parts` : il la remplace. Les autres notes (une voix, une basse)
    /// restent.
    pub fn takes(
        &self,
        p: &Place,
        map: &Map,
        parts: u8,
        laid: &[Laid],
        q: f64,
        pitch: i32,
    ) -> bool {
        let (a, b) = self.area(p);
        q >= a - 0.02
            && q < b - 0.02
            && (map
                .drum(pitch)
                .is_some_and(|d| parts & (1 << d.part()) != 0)
                || laid.iter().any(|l| l.pitch == pitch))
    }
}

/// Les rythmes d'une famille : leurs numeros dans [`BEATS`].
pub fn of_kind(kind: u8) -> impl Iterator<Item = usize> {
    (0..BEATS.len()).filter(move |i| BEATS[*i].kind == kind)
}

macro_rules! beat {
    ($name:literal, $kind:literal, $bars:literal, $swing:literal, $a:literal, $b:literal, $($d:ident $l:literal),+) => {
        Beat {
            name: $name,
            kind: $kind,
            bars: $bars,
            swing: $swing,
            bpm: ($a, $b),
            lanes: &[$(($d, $l)),+],
        }
    };
}

/// Tous les rythmes, famille par famille.
#[rustfmt::skip]
pub static BEATS: [Beat; 48] = [
    // House.
    beat!("Classic", 0, 1, 0.0, 120, 126,
        Kick    "X...X...X...X...",
        Clap    "....x.......x...",
        Hat     "o..,o..,o..,o..,",
        OpenHat "..x...x...x...x."),
    beat!("Deep", 0, 2, 0.16, 118, 124,
        Kick    "X...X...X...X...|X...X...X...X...",
        Clap    "....x.......x...|....x.......x...",
        Rim     "...o..o....o....|...o..o....o..o.",
        Shaker  "o,o,o,o,o,o,o,o,|o,o,o,o,o,o,o,o,",
        OpenHat "..x...x...x...x.|..x...x...x...x."),
    beat!("Jackin", 0, 2, 0.24, 122, 128,
        Kick    "X...X...X...X..o|X...X...X.o.X...",
        Clap    "....x.......x...|....x..o....x..o",
        Hat     "x.,ox.,ox.,ox.,o|x.,ox.,ox.,ox.,o",
        OpenHat "..x...x...x...x.|..x...x...x...x."),
    beat!("Disco", 0, 2, 0.0, 112, 122,
        Kick    "X...X...X...X...|X...X...X...X...",
        Snare   "....X.......X...|....X.......X.oo",
        Hat     "xo.oxo.oxo.oxo.o|xo.oxo.oxo.oxo.o",
        OpenHat "..x...x...x...x.|..x...x...x...x."),
    beat!("Afro", 0, 2, 0.1, 118, 124,
        Kick    "X...X...X...X...|X...X...X...X...",
        Conga   "..o..x.o..o..xx.|..o..x.o..o.x.x.",
        Rim     "x..x..x...x..x..|x..x..x...x..x..",
        Shaker  "o,xoo,xoo,xoo,xo|o,xoo,xoo,xoo,xo",
        OpenHat "......x.......x.|......x.......x."),
    beat!("Tribal", 0, 2, 0.12, 122, 128,
        Kick    "X...X...X...X...|X...X...X...X...",
        LowTom  "...x..x....x....|...x..x....x..x.",
        HighTom "..........o..x..|..o.......o..x.x",
        Clap    "....x.......x...|....x.......x...",
        Hat     "..x...x...x...x.|..x...x...x...x."),
    // Techno.
    beat!("Drive", 1, 1, 0.0, 128, 136,
        Kick     "X...X...X...X...",
        Clap     "....x.......x...",
        PedalHat ",o.o,o.o,o.o,o.o",
        OpenHat  "..X...X...X...X."),
    beat!("Warehouse", 1, 2, 0.0, 130, 140,
        Kick "X...X...X...X...|X...X...X...X...",
        Rim  "...x..x...x..x..|...x..x...x..x.o",
        Hat  "oooooooooooooooo|oooooooooooooooo",
        Ride "..X...X...X...X.|..X...X...X...X."),
    beat!("Dub", 1, 2, 0.08, 118, 126,
        Kick    "X...X...X...X...|X...X...X...X...",
        Clap    "....o.......o...|....o.......o...",
        Rim     "......x.........|......x.....o...",
        Shaker  ",,o,,,o,,,o,,,o,|,,o,,,o,,,o,,,o,",
        OpenHat "..x...x...x...x.|..x...x...x...x."),
    beat!("Hypnotic", 1, 2, 0.0, 128, 138,
        Kick   "X...X...X...X...|X...X...X...X...",
        LowTom "..o..o..o..o..o.|.o..o..o..o..o..",
        Rim    ".......x........|.......x......o.",
        Hat    ",,x,,,x,,,x,,,x,|,,x,,,x,,,x,,,x,"),
    beat!("Hard", 1, 2, 0.0, 140, 155,
        Kick    "X...X...X...X...|X...X...X...X.x.",
        Clap    "....X.......X...|....X.......X...",
        Hat     "x.x.x.x.x.x.x.x.|x.x.x.x.x.x.x.x.",
        OpenHat "..X...X...X...X.|..X...X...X...X.",
        Snare   "................|............o.xX"),
    beat!("Electro", 1, 2, 0.0, 120, 132,
        Kick    "X.....x...x.....|X..x......x..x..",
        Snare   "....X.......X...|....X.......X...",
        Hat     "xoxoxoxoxoxoxoxo|xoxoxoxoxoxoxo..",
        OpenHat "................|..............x.",
        Cowbell "..x..x.x..x.....|..x..x.x........"),
    // Hip-hop.
    beat!("Boom bap", 2, 2, 0.2, 84, 96,
        Kick    "X......x..x.....|X.x....x..x.....",
        Snare   "....X.......X...|....X.......X...",
        Hat     "x.o.x.o.x.o.x.o.|x.o.x.o.x.o.x...",
        OpenHat "................|..............x."),
    beat!("Dusty", 2, 2, 0.3, 78, 92,
        Kick  "X..o.....xx.....|X..o...x.xx.....",
        Snare "....X..,.,..X...|....X..,.,..X..,",
        Hat   "x.xox.x.x.xox.x.|x.xox.x.x.xox.xo"),
    beat!("Lo-fi", 2, 2, 0.28, 70, 86,
        Kick   "X.....o.x.......|X.....o.x..o....",
        Rim    "....x.......x...|....x.......x..,",
        Hat    "o.,.o.,.o.,.o.,.|o.,.o.,.o.,.o.,,",
        Shaker "..,...,...,...,.|..,...,...,...,."),
    beat!("West", 2, 2, 0.12, 88, 100,
        Kick   "X.....x.x.....x.|X.....x.x..x....",
        Clap   "....X.......X...|....X.......X...",
        Hat    "x.x.x.x.x.x.x.x.|x.x.x.x.x.x.x.x.",
        Shaker ",o,o,o,o,o,o,o,o|,o,o,o,o,o,o,o,o"),
    beat!("Slow jam", 2, 2, 0.0, 60, 76,
        Kick  "X.......x.x.....|X.....x...x.....",
        Snap  "....x.......x...|....x.......x...",
        Hat   "x...x...x...x...x...x...x.x.x...|x...x...x...xxxxx...x...x...x...",
        Rim   "..............o.|...o............"),
    beat!("Neo soul", 2, 2, 0.34, 76, 92,
        Kick  "X..x......xo....|X..x...o..x.....",
        Snare "....X..,....X..,|....X..,.,..X...",
        Hat   "x.o.x.o.x.o.x.o.|x.o.x.o.x.ooxo..",
        Ride  "................|..............o."),
    // Trap.
    beat!("Trap", 3, 2, 0.0, 130, 150,
        Kick  "X.....x...x.....|X.........x..x..",
        Snare "........X.......|........X.......",
        Clap  "........x.......|........x.......",
        Hat   "x...x...x.x.x...x...x...xxxxx...|x...x...x...x...x.x.x.x.x...x..."),
    beat!("Rolls", 3, 2, 0.0, 130, 150,
        Kick    "X..x......x.....|X..x..x...x.....",
        Snare   "........X.......|........X.....o.",
        Hat     "x.x.x.x.x.x.x.x.x.x.x.x.xoxoxoxo|x.x.x.x.x.x.x.x.x.x.x.x.x.......",
        Hat     "........................|..................xoxoxo",
        OpenHat "................|......x........."),
    beat!("Drill", 3, 2, 0.0, 138, 145,
        Kick  "X.........x.....|...x..x.........",
        Snare "........X.......|............X...",
        Hat   "x..x..x.x..x..x.|x..x..x.x..x..x.",
        Rim   "......o.......o.|......o........."),
    beat!("Phonk", 3, 2, 0.0, 130, 160,
        Kick    "X.....x.x..x....|X.....x.x..x..x.",
        Clap    "....X.......X...|....X.......X...",
        Hat     "x.x.x.x.x.x.x.x.|x.x.x.x.x.x.x.x.",
        Cowbell "x..x..x.x..x..x.|x..x..x.x.x.x..."),
    beat!("Rage", 3, 2, 0.0, 140, 160,
        Kick    "X..x..x...x.....|X..x..x...x..x..",
        Snare   "........X.......|........X......x",
        Hat     "xoxoxoxoxoxoxoxo|xoxoxoxoxoxoxoxo",
        OpenHat "..x.............|..x..........x.."),
    beat!("Plugg", 3, 2, 0.0, 130, 150,
        Kick "X......x..x.....|X......x....x...",
        Clap "........X.......|........X.......",
        Hat  "x.x.x.x.x.x.x.x.|x.x.x.xxx.x.x.x.",
        Rim  "...o..o.........|...o..o....o..o."),
    // Breaks.
    beat!("Jungle", 4, 2, 0.0, 160, 175,
        Kick  "X.x.......xx....|X.x.......x.....",
        Snare "....X..,.,..X..,|....X..,.,....X.",
        Ride  "x.x.x.x.x.x.x.x.|x.x.x.x.x.x.x.x."),
    beat!("Funky", 4, 1, 0.06, 92, 110,
        Kick    "X.x...x...x..x..",
        Snare   "....X..,.,.,X..,",
        Hat     "xoxoxox.xoxox.xo",
        OpenHat ".......x.....x.."),
    beat!("Two-step", 4, 2, 0.0, 170, 178,
        Kick   "X.........x.....|X.........x..o..",
        Snare  "....X.......X...|....X.......X...",
        Hat    "x.o.x.o.x.o.x.o.|x.o.x.o.x.o.x.o.",
        Shaker ".,.,.,.,.,.,.,.,|.,.,.,.,.,.,.,.,"),
    beat!("Garage", 4, 2, 0.26, 128, 136,
        Kick    "X.........x.....|X......x..x.....",
        Clap    "....X.......X...|....X.......X...",
        Hat     "..x...xo..x...x.|..x...xo..x.o.x.",
        Rim     "...o..o....o....|...o..o....o..o.",
        OpenHat "................|..............x."),
    beat!("Big beat", 4, 2, 0.0, 105, 125,
        Kick    "X..x..x...x.....|X..x..x...x..x..",
        Snare   "....X.......X...|....X.......X...",
        OpenHat "x...x...x...x...|x...x...x...x...",
        Shaker  "o,o,o,o,o,o,o,o,|o,o,o,o,o,o,o,o,"),
    beat!("Rolling", 4, 2, 0.0, 165, 176,
        Kick  "X.....x...x.....|X.........x.....",
        Snare "....X..,.,..X..,|....X..,.,..X.,,",
        Hat   "xoxoxoxoxoxoxoxo|xoxoxoxoxoxoxoxo"),
    // Rock.
    beat!("Straight", 5, 2, 0.0, 90, 130,
        Kick  "X.......x.x.....|X.......x.x...x.",
        Snare "....X.......X...|....X.......X...",
        Hat   "X.x.X.x.X.x.X.x.|X.x.X.x.X.x.X.x."),
    beat!("Punk", 5, 1, 0.0, 150, 190,
        Kick  "X...x..xX...x...",
        Snare "..X...X...X...X.",
        Ride  "X.x.X.x.X.x.X.x."),
    beat!("Half-time", 5, 2, 0.0, 120, 160,
        Kick    "X.....x.........|X.....x...x.....",
        Snare   "........X.......|........X.......",
        OpenHat "x...x...x...x...|x...x...x...x..."),
    beat!("Motown", 5, 1, 0.0, 105, 130,
        Kick   "X.....x.x.....x.",
        Snare  "x...x...x...x...",
        Hat    "x.o.x.o.x.o.x.o.",
        Shaker "....X.......X..."),
    beat!("Shuffle", 5, 2, 0.0, 90, 140,
        Kick  "X....xx.....|X....xx..x..",
        Snare "...X.....X..|...X.....X.o",
        Ride  "X.xX.xX.xX.x|X.xX.xX.xX.x"),
    beat!("Slow 12/8", 5, 2, 0.0, 50, 76,
        Kick  "X....xx.....|X....xx.x...",
        Snare "...X.....X..|...X.....X..",
        Hat   "XooXooXooXoo|XooXooXooXoo"),
    // Latin.
    beat!("Dembow", 6, 1, 0.0, 88, 100,
        Kick  "X...X...X...X...",
        Snare "...x..x....x..x.",
        Hat   "x.o.x.o.x.o.x.o."),
    beat!("Bossa", 6, 1, 0.0, 120, 145,
        Kick   "X..xX..xX..xX..x",
        Rim    "x..x..x...x..x..",
        Hat    "o.o.o.o.o.o.o.o.",
        Shaker ",.,.,.,.,.,.,.,."),
    beat!("Samba", 6, 1, 0.0, 95, 110,
        Kick   "x..xx..xx..xx..x",
        LowTom "....X.......X...",
        Rim    "x.x.x.xx.x.x.xx.",
        Shaker "XooxXooxXooxXoox"),
    beat!("Son", 6, 1, 0.0, 85, 105,
        Kick    "...x..x....x..x.",
        Rim     "x..x..x...x.x...",
        Conga   "..x...oo..x...oo",
        Cowbell "x.o.x.o.x.o.x.o."),
    beat!("Afro 12/8", 6, 1, 0.0, 100, 130,
        Kick     "X.....X.....",
        Cowbell  "x.x.xx.x.x.x",
        Conga    "..ox....ox..",
        PedalHat "x..x..x..x.."),
    beat!("One drop", 6, 2, 0.16, 68, 84,
        Kick  "........X.......|........X.......",
        Rim   "........x.......|........x.....o.",
        Hat   "x.o.x.o.x.o.x.o.|x.o.x.o.x.o.x.oo"),
    // Les relances.
    beat!("Snare roll", 7, 1, 0.0, 60, 180,
        Kick  "X...X...X...X...",
        Snare ",,,,ooooxxxxXXXX"),
    beat!("Toms", 7, 1, 0.0, 60, 180,
        Kick    "X...x...x...x...",
        Snare   "Xxxx............",
        HighTom "....Xxxx........",
        MidTom  "........Xxxx....",
        LowTom  "............XxxX"),
    beat!("Build", 7, 1, 0.0, 60, 180,
        Kick  "X...X...X...X...",
        Snare "o...o...o...o...x.x.x.x.xxxxXXXX"),
    beat!("Broken", 7, 1, 0.0, 60, 180,
        Kick  "X..x......x.....",
        Snare "....X..x.x..xxXX"),
    beat!("Triplets", 7, 1, 0.0, 60, 180,
        Kick    "X.....x.....",
        Snare   "..xX.x......",
        HighTom ".......xx...",
        LowTom  ".........XxX"),
    beat!("Gap", 7, 1, 0.0, 60, 180,
        Kick  "X...............",
        Snare "............X.xX"),
];

#[cfg(test)]
mod tests {
    use super::*;

    const HERE: Place = Place {
        from: 0.0,
        to: 16.0,
        bar: 4.0,
        origin: 0.0,
    };

    fn beat(name: &str) -> &'static Beat {
        BEATS.iter().find(|b| b.name == name).expect(name)
    }

    fn kit(l: &[(i32, &str)]) -> Map {
        let l: Vec<(i32, String)> = l.iter().map(|x| (x.0, x.1.to_string())).collect();
        Map::of(&l)
    }

    #[test]
    fn les_rythmes_sont_bien_ecrits() {
        for (i, b) in BEATS.iter().enumerate() {
            assert!((b.kind as usize) < KINDS.len(), "{}", b.name);
            assert!((0.0..=0.34).contains(&b.swing) && b.bpm.0 < b.bpm.1);
            assert!(BEATS[..i].iter().all(|x| x.name != b.name), "{}", b.name);
            for (d, l) in b.lanes {
                let bars: Vec<&str> = l.split('|').collect();
                assert_eq!(bars.len(), b.bars as usize, "{} {d:?}", b.name);
                for x in &bars {
                    assert_eq!(x.len(), bars[0].len(), "{} {d:?}", b.name);
                    assert!([12, 16, 24, 32].contains(&x.len()), "{} {d:?}", b.name);
                    assert!(x.bytes().all(|c| b"Xxo,.".contains(&c)), "{}", b.name);
                }
                assert!(l.contains(['X', 'x', 'o', ',']), "{} {d:?}", b.name);
            }
            // Un premier temps, sauf ceux qui le laissent expres.
            let first = b.taps().first().is_some_and(|t| t.q == 0.0);
            assert!(first, "{}", b.name);
        }
        for k in 0..KINDS.len() as u8 {
            assert_eq!(of_kind(k).count(), 6);
        }
    }

    #[test]
    fn sans_kit_les_places_habituelles() {
        let m = Map::of(&[]);
        let l = beat("Classic").lay(&HERE, &m, ALL_PARTS);
        let at = |p: i32| -> Vec<f64> { l.iter().filter(|n| n.pitch == p).map(|n| n.q).collect() };
        assert_eq!(at(36), (0..16).map(f64::from).collect::<Vec<_>>());
        assert_eq!(at(39), [1.0, 3.0, 5.0, 7.0, 9.0, 11.0, 13.0, 15.0]);
        assert_eq!(at(46).len(), 16);
        assert!(l.iter().all(|n| n.q + n.len <= 16.0 + 1e-9));
    }

    #[test]
    fn les_noms_du_kit_decident() {
        for (n, d) in [
            ("Kick 808", Kick),
            ("BD01", Kick),
            ("Snare Tight", Snare),
            ("SD_909", Snare),
            ("Snare 2", Snare),
            ("Closed Hat", Hat),
            ("Hat Closed", Hat),
            ("CH 2", Hat),
            ("Open Hat", OpenHat),
            ("OH-long", OpenHat),
            ("HiHat Pedal", PedalHat),
            ("Floor Tom", LowTom),
            ("Tom Hi", HighTom),
            ("Tom", MidTom),
            ("Rim", Rim),
            ("Clave", Cowbell),
            ("Tambourine", Shaker),
            ("Bongo", Conga),
            ("Ride Bell", Ride),
            ("Crash", Crash),
            ("Clap", Clap),
        ] {
            assert_eq!(Drum::of_name(n), Some(d), "{n}");
        }
        assert_eq!(Drum::of_name("Vox Chop"), None);
        assert_eq!(Drum::of_name("Trim Loop"), None);
        // Un kit range autrement : ses notes a lui.
        let m = kit(&[(60, "BD"), (61, "SD"), (62, "CH"), (63, "Vox")]);
        assert_eq!(
            (m.note(Kick), m.note(Snare), m.note(Hat)),
            (Some(60), Some(61), Some(62))
        );
        // Ce qui manque se remplace ; la voix ne sert a rien de tout ca.
        assert_eq!((m.note(Clap), m.note(OpenHat)), (Some(61), Some(62)));
        assert_eq!((m.note(Conga), m.drum(63)), (None, None));
        // Deux grosses caisses : celle de la place habituelle.
        let m = kit(&[(35, "Kick 2"), (36, "Kick"), (38, "Snare")]);
        assert_eq!((m.note(Kick), m.drum(35)), (Some(36), Some(Kick)));
        // Des noms muets : la place, sinon l'ordre des pads.
        let m = kit(&[(36, "a"), (38, "b"), (42, "c")]);
        assert_eq!(
            (m.note(Kick), m.note(Snare), m.note(Hat)),
            (Some(36), Some(38), Some(42))
        );
        let m = kit(&[(72, "a"), (73, "b"), (74, "c")]);
        assert_eq!(
            (m.note(Kick), m.note(Snare), m.note(Hat)),
            (Some(72), Some(73), Some(74))
        );
    }

    #[test]
    fn aucune_note_n_en_couvre_une_autre() {
        // Un petit kit : plusieurs sons tombent sur la meme note.
        let maps = [
            Map::of(&[]),
            kit(&[(36, "Kick"), (38, "Snare"), (42, "Hat")]),
        ];
        for (b, m) in BEATS.iter().flat_map(|b| maps.iter().map(move |m| (b, m))) {
            let l = b.lay(&HERE, m, ALL_PARTS);
            assert!(!l.is_empty());
            for p in 0..128 {
                let v: Vec<&Laid> = l.iter().filter(|n| n.pitch == p).collect();
                for w in v.windows(2) {
                    assert!(w[0].q + w[0].len <= w[1].q + 1e-9, "{}", b.name);
                }
            }
            assert!(l.iter().all(|n| n.len > 0.02 && (1..=127).contains(&n.vel)));
        }
    }

    #[test]
    fn le_swing_retarde_une_double_sur_deux() {
        let b = beat("Dusty");
        let q = |i: f64| b.late(i * 0.25);
        assert_eq!((q(0.0), q(2.0), q(4.0)), (0.0, 0.5, 1.0));
        assert!((q(1.0) - 0.325).abs() < 1e-9 && (q(3.0) - 0.825).abs() < 1e-9);
        // Un roulement reste dans l'ordre.
        assert!(q(0.5) < q(1.0) && q(1.0) < q(1.5) && q(1.5) < q(2.0));
    }

    #[test]
    fn les_mesures_se_comptent_depuis_l_origine() {
        let m = Map::of(&[]);
        let b = beat("Boom bap");
        // La deuxieme mesure seule : la deuxieme du rythme.
        let p = Place {
            from: 4.0,
            to: 8.0,
            ..HERE
        };
        let kicks = |p: &Place| -> Vec<f64> {
            let l = b.lay(p, &m, 1);
            l.iter().map(|n| n.q).collect()
        };
        assert_eq!(kicks(&p).len(), 4);
        // Un passage qui part au milieu : le rythme reste a sa place.
        let p = Place {
            from: 2.0,
            to: 4.0,
            ..HERE
        };
        assert_eq!(kicks(&p), [2.5]);
        // Trois temps : la fin du rythme tombe ; cinq : il reprend.
        let three = Place { bar: 3.0, ..HERE };
        let l = beat("Classic").lay(&three, &m, 1);
        assert_eq!(l.len(), 16);
        let five = Place { bar: 5.0, ..HERE };
        assert_eq!(beat("Classic").lay(&five, &m, 1).len(), 16);
        // Une mesure d'un clip plus court que le rythme.
        let one = Place { to: 4.0, ..HERE };
        assert_eq!(kicks(&one).len(), 3);
    }

    #[test]
    fn une_relance_prend_la_derniere_mesure() {
        let m = Map::of(&[]);
        let b = beat("Toms");
        assert_eq!(b.area(&HERE), (12.0, 16.0));
        let l = b.lay(&HERE, &m, ALL_PARTS);
        assert!(l.iter().all(|n| n.q >= 12.0));
        assert!(!b.takes(&HERE, &m, ALL_PARTS, &l, 11.5, 36));
        assert!(b.takes(&HERE, &m, ALL_PARTS, &l, 12.5, 42));
    }

    #[test]
    fn un_groupe_seul_ne_touche_que_le_sien() {
        let m = kit(&[(36, "Kick"), (38, "Snare"), (42, "Hat"), (43, "Vox")]);
        let b = beat("Classic");
        let l = b.lay(&HERE, &m, 0b0100);
        assert!(l.iter().all(|n| n.pitch == 42));
        let takes = |p| b.takes(&HERE, &m, 0b0100, &l, 1.0, p);
        assert!(takes(42) && !takes(36) && !takes(38) && !takes(43));
        let l = b.lay(&HERE, &m, ALL_PARTS);
        assert!(!b.takes(&HERE, &m, ALL_PARTS, &l, 1.0, 43));
    }
}
