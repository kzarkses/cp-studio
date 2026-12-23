//! LA LIGNE CHORDS du sequenceur : une suite d'accords, chacun son degre et
//! sa duree, sous laquelle la boucle se deplace (la maquette `SeqChords`,
//! validee le 2026-12-23).
//!
//! - UN ACCORD EST UN DEGRE de la gamme (0..6), une alteration, une qualite,
//!   une duree en seiziemes de mesure. Changer de tonique ou de gamme
//!   transpose donc toute la suite ; un accord altere garde son ecart a la
//!   tonique ([`rekey`]).
//! - LA BOUCLE NE REPART PAS a un accord : elle continue, et chaque note se
//!   lit sous l'accord de sa date. Trois lois ([`Follow`]) :
//!   Key : elle glisse de degre en degre, au plus court (-3..+3) ; une note
//!   de l'accord hors de la gamme y prend la place du degre de sa lettre.
//!   Tones : chaque note va sur la note de l'accord la plus proche (a
//!   egalite, celle du dessous). Shift : tout se decale de la fondamentale,
//!   -5..+6 demi-tons.
//! - UN RENVERSEMENT fait monter la boucle sur l'echelle de l'accord
//!   ([`Key::ladder`]) : ce qui tombait sur la fondamentale tombe sur la
//!   tierce (1er), la quinte (2e), la septieme (3e) ; son dessin reste.
//! - UNE MODIFICATION NE DEPLACE PAS L'ACCORD QU'ON ENTEND : la suite change
//!   autour de lui ([`carry`]).
//! - LA LOI EST CELLE DU JSFX « FX Constellation - Sequencer » (`ch_under`),
//!   dans le meme ordre ; `tests/seq_exact.rs` les compare.
//! - Une gamme qui n'a pas sept degres (pentatoniques, blues, chromatique)
//!   prend ses accords dans celle qui la porte : majeure ou mineure.

use cp_harmony::melody;
pub use cp_harmony::theory::Tint;
use cp_harmony::theory::{self, Q};

/// Le nombre d'accords d'une suite, au plus (un curseur chacun).
pub const MAX: usize = 16;
/// La duree d'un accord, en seiziemes : au plus quatre mesures.
pub const LONGEST: u8 = 64;
/// Une mesure.
pub const BAR: u8 = 16;

/// Les qualites que l'accord prend a la gamme : la triade, la septieme.
pub const TRI: u8 = 0;
pub const SEV: u8 = 1;
pub const SUS4: u8 = 12;

/// Une qualite ecrite : ses notes (demi-tons au-dessus de la fondamentale,
/// rang de lettre) et ce qui s'ecrit apres la fondamentale. L'ordre est
/// celui des codes ranges dans les curseurs : ON N'Y TOUCHE PLUS, on ajoute
/// au bout (`QTB` du JSFX est cette table).
pub const QUALS: [(&[(i32, i32)], &str); 29] = [
    (&[], ""),
    (&[], ""),
    (&[(0, 0), (4, 2), (7, 4)], ""),
    (&[(0, 0), (3, 2), (7, 4)], "m"),
    (&[(0, 0), (3, 2), (6, 4)], "°"),
    (&[(0, 0), (4, 2), (8, 4)], "+"),
    (&[(0, 0), (4, 2), (7, 4), (10, 6)], "7"),
    (&[(0, 0), (4, 2), (7, 4), (11, 6)], "maj7"),
    (&[(0, 0), (3, 2), (7, 4), (10, 6)], "m7"),
    (&[(0, 0), (3, 2), (6, 4), (10, 6)], "ø7"),
    (&[(0, 0), (3, 2), (6, 4), (9, 6)], "°7"),
    (&[(0, 0), (3, 2), (7, 4), (11, 6)], "mMaj7"),
    (&[(0, 0), (5, 3), (7, 4)], "sus4"),
    (&[(0, 0), (2, 1), (7, 4)], "sus2"),
    (&[(0, 0), (5, 3), (7, 4), (10, 6), (2, 1)], "9sus"),
    (&[(0, 0), (4, 2), (7, 4), (10, 6), (2, 1)], "9"),
    (&[(0, 0), (4, 2), (7, 4), (11, 6), (2, 1)], "maj9"),
    (&[(0, 0), (3, 2), (7, 4), (10, 6), (2, 1)], "m9"),
    (&[(0, 0), (4, 2), (7, 4), (2, 1)], "add9"),
    (&[(0, 0), (4, 2), (7, 4), (9, 5)], "6"),
    (&[(0, 0), (3, 2), (7, 4), (9, 5)], "m6"),
    (&[(0, 0), (4, 2), (7, 4), (9, 5), (2, 1)], "6/9"),
    (&[(0, 0), (4, 2), (7, 4), (11, 6), (6, 3)], "maj7♯11"),
    (&[(0, 0), (3, 2), (7, 4), (10, 6), (2, 1), (5, 3)], "m11"),
    (&[(0, 0), (4, 2), (7, 4), (10, 6), (2, 1), (9, 5)], "13"),
    (&[(0, 0), (4, 2), (7, 4), (10, 6), (1, 1)], "7♭9"),
    (&[(0, 0), (4, 2), (7, 4), (10, 6), (6, 3)], "7♯11"),
    (&[(0, 0), (4, 2), (10, 6), (1, 1), (8, 5)], "7alt"),
    (&[(0, 0), (5, 3), (7, 4), (10, 6)], "7sus4"),
];

/// Ce qu'on tape apres la fondamentale, et sa qualite.
const TYPED: [(&str, u8); 52] = [
    ("", 2),
    ("maj", 2),
    ("M", 2),
    ("m", 3),
    ("min", 3),
    ("-", 3),
    ("dim", 4),
    ("°", 4),
    ("o", 4),
    ("aug", 5),
    ("+", 5),
    ("7", 6),
    ("maj7", 7),
    ("M7", 7),
    ("Δ", 7),
    ("m7", 8),
    ("min7", 8),
    ("-7", 8),
    ("m7b5", 9),
    ("ø", 9),
    ("ø7", 9),
    ("dim7", 10),
    ("°7", 10),
    ("mMaj7", 11),
    ("mM7", 11),
    ("sus", 12),
    ("sus4", 12),
    ("sus2", 13),
    ("9sus", 14),
    ("9sus4", 14),
    ("9", 15),
    ("maj9", 16),
    ("M9", 16),
    ("m9", 17),
    ("-9", 17),
    ("add9", 18),
    ("6", 19),
    ("m6", 20),
    ("69", 21),
    ("6/9", 21),
    ("maj7#11", 22),
    ("M7#11", 22),
    ("m11", 23),
    ("13", 24),
    ("7b9", 25),
    ("7#11", 26),
    ("7alt", 27),
    ("alt", 27),
    ("7sus4", 28),
    ("7sus", 28),
    ("m(maj7)", 11),
    ("m7♭5", 9),
];

/// Un accord de la suite.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Chord {
    /// Son degre dans la gamme (0..6).
    pub d: u8,
    /// Son alteration, en demi-tons.
    pub alt: i8,
    /// Sa qualite ([`QUALS`] ; [`TRI`] et [`SEV`] : celle de la gamme).
    pub q: u8,
    /// Sa duree, en seiziemes de mesure (1..=[`LONGEST`]).
    pub n: u8,
    /// Son renversement (0 : la fondamentale ; au plus 3, moins s'il n'a que
    /// trois notes).
    pub inv: u8,
}

impl Chord {
    pub const fn new(d: u8, q: u8, n: u8) -> Chord {
        Chord {
            d,
            alt: 0,
            q,
            n,
            inv: 0,
        }
    }

    /// Le meme, d'une autre duree.
    pub const fn long(self, n: u8) -> Chord {
        Chord { n, ..self }
    }

    /// Ce que son curseur range : `degre + 8 (alteration + 3) + 64 qualite +
    /// 2048 duree + 262144 renversement`.
    pub fn pack(&self) -> f64 {
        f64::from(self.d.min(6))
            + 8.0 * f64::from(i32::from(self.alt.clamp(-3, 4)) + 3)
            + 64.0 * f64::from(self.q.min(QUALS.len() as u8 - 1))
            + 2048.0 * f64::from(self.n.clamp(1, LONGEST))
            + 262_144.0 * f64::from(self.inv.min(3))
    }

    pub fn unpack(v: f64) -> Chord {
        let v = (v + 0.5).floor().clamp(0.0, 1_048_575.0) as u32;
        Chord {
            d: (v & 7).min(6) as u8,
            alt: ((v >> 3) & 7) as i8 - 3,
            q: ((v >> 6) & 31).min(QUALS.len() as u32 - 1) as u8,
            n: ((v >> 11) & 127).clamp(1, u32::from(LONGEST)) as u8,
            inv: (v >> 18) as u8,
        }
    }
}

/// Comment la boucle suit l'accord.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Follow {
    #[default]
    Key,
    Tones,
    Shift,
}

impl Follow {
    pub const ALL: [Follow; 3] = [Follow::Key, Follow::Tones, Follow::Shift];

    pub fn of(v: f64) -> Follow {
        Follow::ALL[(v + 0.5).floor().clamp(0.0, 2.0) as usize]
    }

    pub fn label(self) -> &'static str {
        match self {
            Follow::Key => "Key",
            Follow::Tones => "Tones",
            Follow::Shift => "Shift",
        }
    }
}

/// La suite d'un pattern.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Prog {
    pub on: bool,
    pub follow: Follow,
    pub list: Vec<Chord>,
}

impl Prog {
    /// Sa duree, en seiziemes.
    pub fn total(&self) -> u32 {
        self.list.iter().map(|c| u32::from(c.n)).sum()
    }

    /// La boucle la suit.
    pub fn plays(&self) -> bool {
        self.on && !self.list.is_empty()
    }

    /// L'accord a la place `at` (seiziemes) : son rang.
    pub fn at(&self, at: u32) -> Option<usize> {
        let mut a = 0;
        self.list.iter().position(|c| {
            a += u32::from(c.n);
            at < a
        })
    }

    /// Le debut de l'accord `i`, en seiziemes.
    pub fn start(&self, i: usize) -> u32 {
        self.list.iter().take(i).map(|c| u32::from(c.n)).sum()
    }

    /// Le rang de l'accord a la date `t` (noires) : la suite tourne depuis
    /// le temps 0, comme les voies.
    pub fn at_beat(&self, t: f64) -> Option<usize> {
        let n = f64::from(self.total());
        if n < 1.0 {
            return None;
        }
        let p = (t * 4.0 + 0.000_001).floor();
        self.at((p - (p / n).floor() * n) as u32)
    }

    /// Les valeurs que ses curseurs rangent (on, loi, nombre, accords).
    pub fn values(&self) -> [f64; 3 + MAX] {
        let mut v = [0.0; 3 + MAX];
        v[0] = if self.on { 1.0 } else { 0.0 };
        v[1] = self.follow as u8 as f64;
        v[2] = self.list.len().min(MAX) as f64;
        for (x, c) in v[3..].iter_mut().zip(&self.list) {
            *x = c.pack();
        }
        v
    }

    pub fn of_values(get: impl Fn(usize) -> f64) -> Prog {
        let n = (get(2) + 0.5).floor().clamp(0.0, MAX as f64) as usize;
        Prog {
            on: get(0) > 0.5,
            follow: Follow::of(get(1)),
            list: (0..n).map(|i| Chord::unpack(get(3 + i))).collect(),
        }
    }
}

const fn m12(x: i32) -> i32 {
    x.rem_euclid(12)
}

/// Au plus pres : -5..=6.
fn near(x: i32) -> i32 {
    let d = m12(x);
    if d > 6 { d - 12 } else { d }
}

const MAJOR: [i32; 7] = [0, 2, 4, 5, 7, 9, 11];
const MINOR: [i32; 7] = [0, 2, 3, 5, 7, 8, 10];
const LETTERS: [&str; 7] = ["C", "D", "E", "F", "G", "A", "B"];
const LETTER_ST: [i32; 7] = MAJOR;

/// La tonalite des accords : la tonique, les sept degres de la gamme (ou de
/// celle qui la porte), la lettre de la tonique.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    /// La tonique (0 : do).
    pub t: i32,
    pub sc: [i32; 7],
    letter: usize,
}

impl Key {
    /// `degs` : les demi-tons de la gamme du sequenceur ; `flats` : son
    /// orthographe.
    pub fn new(t: i32, degs: &[i32], flats: bool) -> Key {
        let sc = match <[i32; 7]>::try_from(degs) {
            Ok(s) => s,
            _ if degs.contains(&3) && !degs.contains(&4) => MINOR,
            _ => MAJOR,
        };
        let t = m12(t);
        // La lettre : celle de la note, ou sa voisine alteree.
        let li = (0..7).rfind(|i| LETTER_ST[*i] <= t).unwrap_or(0);
        let letter = if LETTER_ST[li] != t && flats {
            (li + 1) % 7
        } else {
            li
        };
        Key { t, sc, letter }
    }

    pub fn minor(&self) -> bool {
        self.sc.contains(&3) && !self.sc.contains(&4)
    }

    /// Les demi-tons du degre `d` (au-dela de 6 : l'octave suivante).
    pub fn semi(&self, d: i32) -> i32 {
        self.sc[d.rem_euclid(7) as usize] + 12 * d.div_euclid(7)
    }

    /// La place d'une fondamentale a `st` demi-tons de la tonique : un degre
    /// et son alteration (hors de la gamme, le degre du dessus, bemol).
    pub fn place(&self, st: i32) -> (u8, i8) {
        let x = m12(st);
        if let Some(d) = self.sc.iter().position(|s| *s == x) {
            return (d as u8, 0);
        }
        match self.sc.iter().position(|s| *s > x) {
            Some(d) => (d as u8, (x - self.sc[d]) as i8),
            None => (0, (x - 12) as i8),
        }
    }

    /// Le nom de la note a `st` demi-tons de la tonique, ecrite sur la
    /// lettre du degre `d`.
    fn spell(&self, d: i32, st: i32) -> String {
        let li = (self.letter as i32 + d).rem_euclid(7) as usize;
        let a = near(self.t + st - LETTER_ST[li]);
        let sign = if a > 0 { "♯" } else { "♭" };
        format!("{}{}", LETTERS[li], sign.repeat(a.unsigned_abs() as usize))
    }

    /// La fondamentale de l'accord, en demi-tons au-dessus de la tonique.
    pub fn root(&self, c: &Chord) -> i32 {
        self.sc[c.d.min(6) as usize] + i32::from(c.alt)
    }

    /// Les notes de l'accord : (demi-tons au-dessus de la tonique 0..12, le
    /// degre de sa lettre), la fondamentale d'abord.
    pub fn tones(&self, c: &Chord) -> Vec<(i32, i32)> {
        let d = i32::from(c.d.min(6));
        let alt = i32::from(c.alt);
        match c.q {
            TRI | SEV => [0, 2, 4, 6]
                .into_iter()
                .take(3 + usize::from(c.q))
                .map(|l| (m12(self.semi(d + l) + alt), (d + l) % 7))
                .collect(),
            q => {
                let r = self.root(c);
                QUALS[(q as usize).min(QUALS.len() - 1)]
                    .0
                    .iter()
                    .map(|(s, l)| (m12(r + s), (d + l) % 7))
                    .collect()
            }
        }
    }

    /// La qualite ecrite d'un accord : celle que la gamme donne a une triade
    /// ou a une septieme (aucune : une combinaison sans nom).
    fn quality(&self, c: &Chord) -> Option<u8> {
        if c.q > SEV {
            return Some(c.q);
        }
        let d = i32::from(c.d.min(6));
        let at = |n: i32| m12(self.semi(d + n) - self.semi(d));
        let s: Vec<i32> = [0, 2, 4, 6]
            .into_iter()
            .take(3 + usize::from(c.q))
            .map(at)
            .collect();
        (2..=11u8).find(|q| {
            let t = QUALS[*q as usize].0;
            t.len() == s.len() && t.iter().zip(&s).all(|(a, b)| a.0 == *b)
        })
    }

    fn third(&self, c: &Chord) -> i32 {
        let r = m12(self.root(c));
        let d = (i32::from(c.d) + 2) % 7;
        self.tones(c)
            .iter()
            .find(|t| t.1 == d)
            .map_or(0, |t| m12(t.0 - r))
    }

    fn suffix(&self, c: &Chord) -> &'static str {
        match self.quality(c) {
            Some(q) => QUALS[(q as usize).min(QUALS.len() - 1)].1,
            None if self.third(c) == 3 => "m*",
            None => "*",
        }
    }

    /// L'echelle de l'accord, celle de ses renversements : (rang de lettre,
    /// demi-tons au-dessus de la fondamentale), dans l'ordre. Une neuvieme,
    /// une onzieme, une treizieme n'y sont pas (sans tierce, la seconde ou
    /// la quarte y tient sa place).
    pub fn ladder(&self, c: &Chord) -> Vec<(i32, i32)> {
        let d = i32::from(c.d.min(6));
        if c.q <= SEV {
            return [0, 2, 4, 6]
                .into_iter()
                .take(3 + usize::from(c.q))
                .map(|l| (l, self.semi(d + l) - self.semi(d)))
                .collect();
        }
        let q = QUALS[(c.q as usize).min(QUALS.len() - 1)].0;
        let has = |l: i32| q.iter().any(|t| t.1 == l);
        (0..7)
            .filter(|l| match l {
                1 => !has(2) && !has(3),
                3 => !has(2),
                5 => !has(6),
                _ => true,
            })
            .filter_map(|l| q.iter().find(|t| t.1 == l).map(|t| (l, t.0)))
            .collect()
    }

    /// Son renversement, tel qu'il se joue (trois notes : deux au plus).
    pub fn inversion(&self, c: &Chord) -> usize {
        usize::from(c.inv).min(self.ladder(c).len() - 1)
    }

    /// Le nom de sa basse au renversement `i`.
    pub fn bass(&self, c: &Chord, i: usize) -> String {
        let l = self.ladder(c);
        let (d, st) = l[i.min(l.len() - 1)];
        self.spell(i32::from(c.d) + d, self.root(c) + st)
    }

    /// « F♯m7 », « Am/C » : renverse, sa basse.
    pub fn name(&self, c: &Chord) -> String {
        let n = format!(
            "{}{}",
            self.spell(i32::from(c.d), self.root(c)),
            self.suffix(c)
        );
        match self.inversion(c) {
            0 => n,
            i => format!("{n}/{}", self.bass(c, i)),
        }
    }

    /// « ♯vi° » : le degre, en petit quand sa tierce est mineure.
    pub fn roman(&self, c: &Chord) -> String {
        const N: [&str; 7] = ["I", "II", "III", "IV", "V", "VI", "VII"];
        let n = N[c.d.min(6) as usize];
        let n = if self.third(c) == 3 {
            n.to_lowercase()
        } else {
            n.to_string()
        };
        let alt = match c.alt {
            0 => "",
            a if a < 0 => "♭",
            _ => "♯",
        };
        let dim = matches!(self.quality(c), Some(4 | 9 | 10));
        format!("{alt}{n}{}", if dim { "°" } else { "" })
    }

    pub fn in_key(&self, c: &Chord) -> bool {
        self.tones(c).iter().all(|t| self.sc.contains(&t.0))
    }

    /// Le meme accord (son ecriture, pas sa duree).
    pub fn same(&self, a: &Chord, b: &Chord) -> bool {
        (a.d, a.alt, a.q) == (b.d, b.alt, b.q)
            || (m12(self.root(a)) == m12(self.root(b)) && self.suffix(a) == self.suffix(b))
    }

    /// Sa couleur : la loi de Harmony (`theory::tint`). La teinte dit la
    /// tonalite (hors de la gamme, celle d'ou il vient), l'eclat la tension.
    pub fn tint(&self, c: &Chord) -> Tint {
        let minor = self.minor();
        let home = theory::Key::new(self.t as u8, minor).pos();
        let tension = match c.d {
            4 | 6 => 0.85,
            1 | 3 => 0.45,
            5 if minor => 0.45,
            _ => 0.15,
        };
        let r = m12(self.root(c));
        let dom = r == 7 && matches!(self.quality(c), Some(2 | 6 | 15));
        let pos = if self.in_key(c) || dom {
            home
        } else {
            theory::Key::new(m12(self.t + r) as u8, self.third(c) == 3).pos()
        };
        theory::tint(pos, tension, minor)
    }

    /// Le degre `j` de la boucle, monte de `i` marches de l'echelle : une
    /// note de l'accord prend la suivante, celles d'entre deux suivent la
    /// leur sans la depasser (`ch_climb` du JSFX).
    fn climb(lad: &[(i32, i32)], i: usize, j: i32) -> i32 {
        let (o, r) = (j.div_euclid(7), j.rem_euclid(7));
        let k = lad.iter().rposition(|t| t.0 <= r).unwrap_or(0);
        let at = |t: usize| lad[t % lad.len()].0 + 7 * (t / lad.len()) as i32;
        7 * o + (at(k + i) + r - lad[k].0).min(at(k + i + 1) - 1)
    }

    /// CE QUE DEVIENT UNE NOTE a `w` demi-tons de la tonique, sous l'accord
    /// `c` (`ch_under` du JSFX).
    pub fn under(&self, w: i32, c: &Chord, follow: Follow) -> i32 {
        let lad = self.ladder(c);
        let inv = self.inversion(c);
        // La note, en degre de la gamme et en alteration.
        let home = || {
            let o = w.div_euclid(12);
            let pc = w - 12 * o;
            let di = (0..7).rfind(|i| self.sc[*i] <= pc).unwrap_or(0) as i32;
            let j = Key::climb(&lad, inv, di + 7 * o);
            (j, pc - self.sc[di as usize])
        };
        match follow {
            Follow::Shift => {
                let (j, a) = home();
                self.semi(j) + a + near(self.root(c))
            }
            Follow::Tones => {
                // A egalite, celle du dessous.
                let near = |t: &(i32, i32)| near(t.0 - w);
                let x = w + self
                    .tones(c)
                    .iter()
                    .map(near)
                    .min_by_key(|x| (x.abs(), *x))
                    .unwrap_or(0);
                if inv == 0 {
                    return x;
                }
                let r = m12(x - self.root(c));
                let k = lad.iter().rposition(|t| t.1 <= r).unwrap_or(0) + inv;
                x - r + lad[k % lad.len()].1 + 12 * (k / lad.len()) as i32
            }
            Follow::Key => {
                let (j, a) = home();
                let d = i32::from(c.d.min(6));
                let j = j + if d > 3 { d - 7 } else { d };
                let dj = j.rem_euclid(7);
                let r = self.semi(j);
                if a != 0 {
                    return r + a;
                }
                match self.tones(c).iter().find(|t| t.1 == dj) {
                    Some(t) => r + near(t.0 - self.sc[dj as usize]),
                    None => r,
                }
            }
        }
    }

    /// Les sept accords de la gamme, pour une qualite.
    pub fn row(&self, q: u8) -> [Chord; 7] {
        [0u8, 1, 2, 3, 4, 5, 6].map(|d| Chord::new(d, q, BAR))
    }

    /// Cinq accords hors de la gamme qui y menent (la dominante, le majeur
    /// emprunte, la sixte napolitaine...).
    pub fn outside(&self) -> Vec<Chord> {
        const MIN: [(i32, u8); 6] = [(7, 6), (5, 2), (1, 2), (8, 7), (0, 2), (2, 6)];
        const MAJ: [(i32, u8); 6] = [(5, 3), (10, 2), (8, 2), (4, 6), (2, 6), (1, 2)];
        let l = if self.minor() { MIN } else { MAJ };
        l.into_iter()
            .map(|(st, q)| self.chord(st, q))
            .filter(|c| !self.in_key(c))
            .take(5)
            .collect()
    }

    /// L'accord de fondamentale `st` (demi-tons au-dessus de la tonique).
    pub fn chord(&self, st: i32, q: u8) -> Chord {
        let (d, alt) = self.place(st);
        Chord {
            d,
            alt,
            ..Chord::new(0, q, BAR)
        }
    }

    /// Un accord ecrit a la main (« F#m7 », « Bb », « Ebmaj9 »).
    pub fn typed(&self, s: &str) -> Option<Chord> {
        let s = s.trim();
        let mut it = s.chars();
        let l = it.next()?.to_ascii_uppercase();
        let li = LETTERS.iter().position(|x| x.starts_with(l))? as i32;
        let mut rest = it.as_str();
        let mut st = LETTER_ST[li as usize];
        for (sign, by) in [("#", 1), ("♯", 1), ("b", -1), ("♭", -1)] {
            if let Some(r) = rest.strip_prefix(sign) {
                (rest, st) = (r, st + by);
                break;
            }
        }
        let norm = |x: &str| x.replace('♯', "#").replace('♭', "b").replace(' ', "");
        let rest = norm(rest);
        let q = TYPED.iter().find(|(n, _)| norm(n) == rest)?.1;
        let d = (li - self.letter as i32).rem_euclid(7);
        let alt = near(st - self.t - self.sc[d as usize]);
        Some(if (-3..=4).contains(&alt) {
            Chord {
                d: d as u8,
                alt: alt as i8,
                ..Chord::new(0, q, BAR)
            }
        } else {
            self.chord(st - self.t, q)
        })
    }
}

/// La suite dans une autre tonalite : un degre reste ce degre, un accord
/// altere garde son ecart a la tonique.
pub fn rekey(list: &[Chord], was: &Key, now: &Key) -> Vec<Chord> {
    list.iter()
        .map(|c| {
            if c.alt == 0 {
                return *c;
            }
            let (d, alt) = now.place(was.root(c));
            Chord { d, alt, ..*c }
        })
        .collect()
}

/// LA SUITE CHANGE PENDANT QU'ELLE JOUE : ou va l'accord `i` de `old` dans
/// `new` (`ch_carry` du JSFX). Ce que les deux suites ont en commun au debut
/// et a la fin ne bouge pas ; entre les deux, le meme accord s'il y est
/// encore (le plus proche), sinon celui qui a pris sa place. `new.len()` :
/// il etait le dernier, il n'y est plus.
pub fn carry(old: &[Chord], new: &[Chord], i: usize) -> usize {
    let same = |a: &Chord, b: &Chord| a.pack() == b.pack();
    let head = old.iter().zip(new).take_while(|(a, b)| same(a, b)).count();
    let m = old.len().min(new.len()) - head;
    let tail = old.iter().rev().zip(new.iter().rev());
    let tail = tail.take(m).take_while(|(a, b)| same(a, b)).count();
    if i < head {
        return i;
    }
    if i >= old.len() - tail {
        return i + new.len() - old.len();
    }
    let end = new.len() - tail;
    (head..end)
        .filter(|j| same(&new[*j], &old[i]))
        .min_by_key(|j| (j.abs_diff(i), *j))
        .unwrap_or(i.min(end.max(head + 1) - 1))
}

/// La place `at` (seiziemes) de `old`, dans `new` : le meme accord, au meme
/// endroit de lui.
pub fn carried(old: &Prog, new: &Prog, at: u32) -> u32 {
    let (Some(i), n) = (old.at(at), new.total()) else {
        return 0;
    };
    if n == 0 {
        return 0;
    }
    (new.start(carry(&old.list, &new.list, i)) + at - old.start(i)) % n
}

/// L'accord que « + » ajoute : quatre degres plus haut que le dernier (le
/// cycle des quintes), aussi long que lui.
pub fn next(list: &[Chord]) -> Chord {
    match list.last() {
        Some(l) => Chord::new((l.d + 3) % 7, TRI, l.n),
        None => Chord::new(0, TRI, BAR),
    }
}

/// Une suite tiree, dans la gamme : les durees restent (quatre mesures sans
/// suite), la tonique ouvre volontiers, jamais deux fois le meme degre de
/// suite. `u` : un tirage 0..1.
pub fn rolled(key: &Key, old: &[Chord], mut u: impl FnMut() -> f64) -> Vec<Chord> {
    const MIN: [f64; 7] = [3.0, 0.3, 2.0, 2.0, 1.5, 3.0, 2.5];
    const MAJ: [f64; 7] = [3.0, 1.6, 1.2, 3.0, 3.0, 3.0, 0.2];
    let w = if key.minor() { MIN } else { MAJ };
    let lens: Vec<u8> = if old.is_empty() {
        vec![BAR; 4]
    } else {
        old.iter().map(|c| c.n).collect()
    };
    let mut was = 7;
    lens.into_iter()
        .enumerate()
        .map(|(i, n)| {
            let at = |d: usize| match d {
                _ if d == was => 0.0,
                0 if i == 0 => 8.0,
                _ => w[d],
            };
            let mut r = u() * (0..7).map(at).sum::<f64>();
            let mut d = 0;
            while d < 6 && (r >= at(d) || at(d) == 0.0) {
                r -= at(d);
                d += 1;
            }
            // Le dernier degre peut etre celui d'avant (un arrondi).
            if d == was {
                d = (d + 3) % 7;
            }
            was = d;
            Chord::new(d as u8, if u() < 0.3 { SEV } else { TRI }, n)
        })
        .collect()
}

/// La qualite d'un accord de Harmony.
fn of_q(q: Q) -> u8 {
    match q {
        Q::Maj7 => 7,
        Q::Maj9 => 16,
        Q::Six => 19,
        Q::SixNine => 21,
        Q::Add9 => 18,
        Q::Maj7s11 => 22,
        Q::Maj => 2,
        Q::M7 => 8,
        Q::M9 => 17,
        Q::M11 => 23,
        Q::Min => 3,
        Q::M6 => 20,
        Q::MMaj7 => 11,
        Q::Dom7 => 6,
        Q::Dom9 => 15,
        Q::Dom13 => 24,
        Q::Dom7b9 => 25,
        Q::Dom7s11 => 26,
        Q::Alt => 27,
        Q::Sus7 => 28,
        Q::Sus9 => 14,
        Q::Hdim => 9,
        Q::Dim7 => 10,
    }
}

/// Une humeur de Harmony : son nom, ce qu'elle cherche, sa suite.
#[derive(Clone, Debug, PartialEq)]
pub struct Mood {
    pub name: &'static str,
    pub tip: &'static str,
    pub list: Vec<Chord>,
}

/// CE QUE HARMONY REPOND A LA BOUCLE : une suite de quatre accords par
/// humeur. `mel` : un tour (hauteur MIDI ou silence, duree en noires) ; il
/// se repete sur quatre mesures, dans la tonalite du sequenceur. Rien sans
/// une note.
pub fn moods(key: &Key, mel: &[(Option<u8>, f64)]) -> Vec<Mood> {
    let one: f64 = mel.iter().map(|m| m.1).sum();
    if one < 1e-3 {
        return Vec::new();
    }
    // Quatre mesures de la boucle, coupees juste.
    let mut all = Vec::new();
    let mut t = 0.0;
    'fill: loop {
        for (p, d) in mel {
            let d = d.min(16.0 - t);
            if d <= 1e-6 {
                break 'fill;
            }
            all.push((*p, d));
            t += d;
        }
    }
    let home = theory::Key::new(key.t as u8, key.minor());
    let Some(h) = melody::harmonize_in(&all, 4.0, &[], Some(home)) else {
        return Vec::new();
    };
    h.routes
        .iter()
        .map(|r| {
            let m = &melody::MOODS[r.mood];
            Mood {
                name: m.name,
                tip: m.tip,
                list: r
                    .chords
                    .iter()
                    .map(|c| key.chord(i32::from(c.chord.root) - key.t, of_q(c.chord.q)))
                    .collect(),
            }
        })
        .collect()
}

/// Une duree : « 1 bar », « 3 bars », « 5/4 », « 3/16 ».
pub fn len_text(n: u32) -> String {
    match n {
        16 => "1 bar".into(),
        n if n % 16 == 0 => format!("{} bars", n / 16),
        n if n % 4 == 0 => format!("{}/4", n / 4),
        n => format!("{n}/16"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn am() -> Key {
        Key::new(9, &MINOR, false)
    }

    #[test]
    fn a_chord_fits_its_slider() {
        for d in 0..7 {
            for alt in -3..=4 {
                for q in 0..QUALS.len() as u8 {
                    for n in [1, 2, 16, 64] {
                        for inv in 0..4 {
                            let c = Chord { d, alt, q, n, inv };
                            let v = c.pack();
                            assert!(v <= 1_048_575.0 && v == v.floor());
                            assert_eq!(Chord::unpack(v), c);
                        }
                    }
                }
            }
        }
        // Un curseur vide ou faux reste un accord.
        for v in [-5.0, 0.0, 7.0, 262_143.0, 1_048_575.0, 1e9] {
            let c = Chord::unpack(v);
            assert!(c.d < 7 && c.n >= 1 && c.n <= LONGEST && usize::from(c.q) < QUALS.len());
        }
    }

    #[test]
    fn a_progression_goes_round_its_sliders() {
        let p = Prog {
            on: true,
            follow: Follow::Tones,
            list: vec![Chord::new(0, SEV, 8), Chord::new(4, 6, 24)],
        };
        let v = p.values();
        assert_eq!(Prog::of_values(|i| v[i]), p);
        assert_eq!(p.total(), 32);
        assert_eq!(
            [0.0, 1.99, 2.0, 7.9, 8.0].map(|t| p.at_beat(t)),
            [Some(0), Some(0), Some(1), Some(1), Some(0)]
        );
        assert_eq!(Prog::default().at_beat(3.0), None);
    }

    #[test]
    fn names_and_degrees_are_written_as_musicians_do() {
        let k = am();
        let tri: Vec<_> = k.row(TRI).iter().map(|c| k.name(c)).collect();
        assert_eq!(tri, ["Am", "B°", "C", "Dm", "Em", "F", "G"]);
        let sev: Vec<_> = k.row(SEV).iter().map(|c| k.name(c)).collect();
        assert_eq!(sev, ["Am7", "Bø7", "Cmaj7", "Dm7", "Em7", "Fmaj7", "G7"]);
        let rom: Vec<_> = k.row(TRI).iter().map(|c| k.roman(c)).collect();
        assert_eq!(rom, ["i", "ii°", "III", "iv", "v", "VI", "VII"]);
        let out: Vec<_> = k.outside().iter().map(|c| k.name(c)).collect();
        assert_eq!(out, ["E7", "D", "B♭", "A", "B7"]);
        // Do mineur s'ecrit en bemols, par ses lettres.
        let k = Key::new(0, &MINOR, false);
        assert_eq!(k.name(&k.row(TRI)[2]), "E♭");
        let k = Key::new(10, &MINOR, true);
        assert_eq!(k.name(&k.row(TRI)[0]), "B♭m");
        // Une pentatonique prend les accords de la gamme qui la porte.
        let k = Key::new(9, &[0, 3, 5, 7, 10], false);
        assert_eq!(k, am());
        assert!(k.minor());
        assert!(!Key::new(0, &[0, 2, 4, 7, 9], false).minor());
    }

    #[test]
    fn a_chord_is_read_from_what_one_types() {
        let k = am();
        for (t, n) in [
            ("F#m7", "F♯m7"),
            (" bb ", "B♭"),
            ("Ebmaj9", "E♭maj9"),
            ("c", "C"),
            ("Bm7b5", "Bø7"),
            ("G7sus4", "G7sus4"),
            ("Dalt", "D7alt"),
            ("E7#11", "E7♯11"),
        ] {
            assert_eq!(k.typed(t).map(|c| k.name(&c)).as_deref(), Some(n), "{t}");
        }
        for t in ["", "H", "Cfoo", "#", "m7"] {
            assert_eq!(k.typed(t), None, "{t}");
        }
        // Le meme accord, ecrit ou pris dans la gamme.
        assert!(k.same(&k.typed("Am").unwrap(), &Chord::new(0, TRI, 4)));
    }

    #[test]
    fn another_key_moves_the_chords() {
        let (was, now) = (am(), Key::new(0, &MAJOR, false));
        let list = [Chord::new(5, TRI, 16), was.typed("Bb").unwrap()];
        let moved = rekey(&list, &was, &now);
        // Le degre reste ; l'accord altere garde son ecart a la tonique.
        assert_eq!(now.name(&moved[0]), "Am");
        assert_eq!(now.name(&moved[1]), "D♭");
        // Un aller-retour rend la suite.
        assert_eq!(rekey(&moved, &now, &was), list);
    }

    #[test]
    fn the_key_law_stays_in_the_scale() {
        let k = am();
        for c in k.row(TRI).iter().chain(&k.row(SEV)) {
            for w in MINOR.iter().flat_map(|s| [s - 12, *s, s + 12]) {
                let x = k.under(w, c, Follow::Key);
                assert!(MINOR.contains(&m12(x)), "{c:?} {w} {x}");
                assert!((x - w).abs() <= 7);
            }
        }
        // Sous la tonique, rien ne bouge ; E7 y pose son sol diese.
        let e7 = k.typed("E7").unwrap();
        assert_eq!(k.under(3, &k.row(TRI)[0], Follow::Key), 3);
        assert_eq!(m12(k.under(3, &e7, Follow::Key)), 11);
        // Tones : au plus pres ; Shift : toute la boucle.
        assert_eq!(k.under(0, &k.row(TRI)[5], Follow::Tones), 0);
        assert_eq!(k.under(2, &k.row(TRI)[5], Follow::Tones), 3);
        assert_eq!(k.under(2, &k.row(TRI)[5], Follow::Shift), -2);
    }

    #[test]
    fn an_inversion_climbs_the_chord() {
        let k = am();
        let inv = |c: Chord, inv| Chord { inv, ..c };
        let am = k.row(TRI)[0];
        // La do mi : do mi la, mi la do.
        let play = |c: Chord, f| [0, 3, 7].map(|w| k.under(w, &c, f));
        for f in Follow::ALL {
            assert_eq!(play(inv(am, 0), f), [0, 3, 7], "{f:?}");
            assert_eq!(play(inv(am, 1), f), [3, 7, 12], "{f:?}");
            assert_eq!(play(inv(am, 2), f), [7, 12, 15], "{f:?}");
            // Une triade n'a que deux renversements.
            assert_eq!(play(inv(am, 3), f), play(inv(am, 2), f), "{f:?}");
        }
        let names = |c: Chord| [0, 1, 2, 3].map(|i| k.name(&inv(c, i)));
        assert_eq!(names(am), ["Am", "Am/C", "Am/E", "Am/E"]);
        let e7 = k.typed("E7").unwrap();
        assert_eq!(names(e7), ["E7", "E7/G♯", "E7/B", "E7/D"]);
        // Une neuvieme, une treizieme ne sont pas des basses ; un sus4 l'est.
        let lad = |t: &str| k.ladder(&k.typed(t).unwrap());
        assert_eq!(lad("G13"), [(0, 0), (2, 4), (4, 7), (6, 10)]);
        assert_eq!(lad("Gsus4"), [(0, 0), (3, 5), (4, 7)]);
        assert_eq!(lad("G6"), [(0, 0), (2, 4), (4, 7), (5, 9)]);
        // Le dessin de la boucle monte toujours avec elle ; dans la gamme.
        for c in k.row(TRI).iter().chain(&k.row(SEV)) {
            for i in 0..4 {
                let c = inv(*c, i);
                let l: Vec<i32> = (-7..14)
                    .map(|j| k.under(k.semi(j), &c, Follow::Key))
                    .collect();
                assert!(l.windows(2).all(|w| w[0] <= w[1]), "{c:?} {l:?}");
                assert!(l.iter().all(|x| MINOR.contains(&m12(*x))));
            }
        }
    }

    #[test]
    fn an_edit_keeps_the_chord_one_hears() {
        let c = |d: u8, n: u8| Chord::new(d, TRI, n);
        let p = |l: &[Chord]| Prog {
            on: true,
            follow: Follow::Key,
            list: l.to_vec(),
        };
        let (a, b, x, y) = (c(0, 16), c(5, 16), c(2, 16), c(6, 16));
        let old = p(&[a, b, x, y]);
        // La tete est au quart du troisieme.
        let at = |new: &[Chord]| carried(&old, &p(new), 36);
        assert_eq!(at(&[a, b, x, y]), 36);
        // Un accord d'avant s'allonge, part, se double : il recule, avance.
        assert_eq!(at(&[a.long(32), b, x, y]), 52);
        assert_eq!(at(&[b, x, y]), 20);
        assert_eq!(at(&[a, a, b, x, y]), 52);
        // Un accord d'apres : rien ne bouge.
        assert_eq!(at(&[a, b, x]), 36);
        assert_eq!(at(&[a, b, x, y, a]), 36);
        // On le tire ailleurs : la tete va avec lui.
        assert_eq!(at(&[x, a, b, y]), 4);
        // Il devient un autre, il change de duree : la meme place.
        assert_eq!(at(&[a, b, y, y]), 36);
        assert_eq!(at(&[a, b, x.long(8), y]), 36);
        // Il part : le suivant prend sa place, le dernier rend la premiere.
        assert_eq!(at(&[a, b, y]), 36);
        assert_eq!(carried(&old, &p(&[a, b, x]), 52), 4);
        // Une autre suite, plus rien.
        assert_eq!(at(&[y, y]), 4);
        assert_eq!(at(&[]), 0);
    }

    #[test]
    fn a_roll_keeps_the_lengths_and_the_scale() {
        let mut g = crate::roll::Rng::new(7);
        let k = am();
        let old = [Chord::new(2, SEV, 8), Chord::new(6, TRI, 24)];
        for _ in 0..200 {
            let l = rolled(&k, &old, || g.f());
            assert_eq!(l.iter().map(|c| c.n).collect::<Vec<_>>(), [8, 24]);
            let l = rolled(&k, &[], || g.f());
            assert_eq!(l.len(), 4);
            assert!(l.iter().all(|c| k.in_key(c) && c.n == BAR));
            assert!(l.windows(2).all(|w| w[0].d != w[1].d));
        }
    }

    #[test]
    fn harmony_answers_in_the_key_of_the_loop() {
        let k = am();
        let mel: Vec<_> = [69, 72, 76, 74, 72, 71, 69, 64]
            .iter()
            .map(|p| (Some(*p), 0.5))
            .collect();
        let m = moods(&k, &mel);
        assert_eq!(m.len(), 6);
        assert!(m.iter().all(|x| x.list.len() == 4 && !x.name.is_empty()));
        // La plus sage reste dans la gamme.
        assert!(m[0].list.iter().all(|c| k.in_key(c)));
        // Sans une note, rien.
        assert!(moods(&k, &[(None, 1.0)]).is_empty());
        assert!(moods(&k, &[]).is_empty());
    }

    #[test]
    fn a_length_reads_in_bars() {
        let t = [16, 32, 20, 9, 60].map(len_text);
        assert_eq!(t, ["1 bar", "2 bars", "5/4", "9/16", "15/4"]);
    }
}
