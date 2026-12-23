//! Les hauteurs, les accords, les tonalites et leurs couleurs.

/// `a` ramene dans 0..12.
pub const fn m12(a: i32) -> u8 {
    a.rem_euclid(12) as u8
}

pub const FLATS: [&str; 12] = [
    "C", "D♭", "D", "E♭", "E", "F", "G♭", "G", "A♭", "A", "B♭", "B",
];
pub const SHARPS: [&str; 12] = [
    "C", "C♯", "D", "D♯", "E", "F", "F♯", "G", "G♯", "A", "A♯", "B",
];
/// Le nom d'une tonalite majeure, et mineure (sans le « m »).
const KEYS_MAJ: [&str; 12] = FLATS;
const KEYS_MIN: [&str; 12] = [
    "C", "C♯", "D", "E♭", "E", "F", "F♯", "G", "G♯", "A", "B♭", "B",
];

/// Le nom d'une classe de hauteur.
pub fn root_name(r: u8, sharp: bool) -> &'static str {
    (if sharp { SHARPS } else { FLATS })[(r % 12) as usize]
}

/// Le nom d'une note MIDI (« C4 »).
pub fn note_name(p: u8, sharp: bool) -> String {
    format!("{}{}", root_name(p % 12, sharp), i32::from(p) / 12 - 1)
}

/// La famille d'une qualite : ce qu'elle peut etre dans une tonalite.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Fam {
    Maj,
    Min,
    /// Un mineur de tonique (m6, m(maj7)) : un mineur qui repose.
    MinT,
    Dom,
    Sus,
    Hdim,
    Dim,
}

impl Fam {
    /// MinT compte comme Min (deux accords de meme racine et de meme base
    /// sont le meme choix).
    pub fn base(self) -> Fam {
        if self == Fam::MinT { Fam::Min } else { self }
    }
}

/// Une qualite d'accord.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Q {
    Maj7,
    Maj9,
    Six,
    SixNine,
    Add9,
    Maj7s11,
    Maj,
    M7,
    M9,
    M11,
    Min,
    M6,
    MMaj7,
    Dom7,
    Dom9,
    Dom13,
    Dom7b9,
    Dom7s11,
    Alt,
    Sus7,
    Sus9,
    Hdim,
    Dim7,
}

/// Ce qu'est une qualite : ses intervalles (classes, depuis la
/// fondamentale), ceux qu'un doigte doit avoir, ceux dont il en faut un.
pub struct QInfo {
    pub iv: &'static [u8],
    pub req: &'static [u8],
    pub any: &'static [u8],
    pub fam: Fam,
    /// Ce qui s'ecrit apres la fondamentale.
    pub suffix: &'static str,
    /// Le nom garde dans les fichiers.
    pub id: &'static str,
}

const fn qi(
    iv: &'static [u8],
    req: &'static [u8],
    any: &'static [u8],
    fam: Fam,
    suffix: &'static str,
    id: &'static str,
) -> QInfo {
    QInfo {
        iv,
        req,
        any,
        fam,
        suffix,
        id,
    }
}

impl Q {
    /// Toutes, dans l'ordre du choix a la main.
    pub const ALL: [Q; 23] = [
        Q::Maj7,
        Q::M7,
        Q::Dom7,
        Q::Hdim,
        Q::Dim7,
        Q::Six,
        Q::M6,
        Q::SixNine,
        Q::Maj9,
        Q::M9,
        Q::Dom9,
        Q::Dom13,
        Q::Dom7b9,
        Q::Alt,
        Q::Dom7s11,
        Q::Sus7,
        Q::Sus9,
        Q::Add9,
        Q::Maj7s11,
        Q::MMaj7,
        Q::M11,
        Q::Maj,
        Q::Min,
    ];

    pub fn info(self) -> &'static QInfo {
        use Fam::*;
        static T: [QInfo; 23] = [
            qi(&[0, 4, 7, 11], &[4, 11], &[], Maj, "maj7", "maj7"),
            qi(&[0, 4, 7, 11, 2], &[4, 11, 2], &[], Maj, "maj9", "maj9"),
            qi(&[0, 4, 7, 9], &[4, 9], &[], Maj, "6", "6"),
            qi(&[0, 4, 7, 9, 2], &[4, 9, 2], &[], Maj, "6/9", "69"),
            qi(&[0, 4, 7, 2], &[4, 2], &[], Maj, "add9", "add9"),
            qi(
                &[0, 4, 7, 11, 6],
                &[4, 11, 6],
                &[],
                Maj,
                "maj7♯11",
                "maj7#11",
            ),
            qi(&[0, 4, 7], &[4], &[], Maj, "", "maj"),
            qi(&[0, 3, 7, 10], &[3, 10], &[], Min, "m7", "m7"),
            qi(&[0, 3, 7, 10, 2], &[3, 10, 2], &[], Min, "m9", "m9"),
            qi(&[0, 3, 7, 10, 2, 5], &[3, 10, 5], &[], Min, "m11", "m11"),
            qi(&[0, 3, 7], &[3], &[], Min, "m", "m"),
            qi(&[0, 3, 7, 9], &[3, 9], &[], MinT, "m6", "m6"),
            qi(&[0, 3, 7, 11], &[3, 11], &[], MinT, "m(maj7)", "mMaj7"),
            qi(&[0, 4, 7, 10], &[4, 10], &[], Dom, "7", "7"),
            qi(&[0, 4, 7, 10, 2], &[4, 10, 2], &[], Dom, "9", "9"),
            qi(&[0, 4, 10, 2, 9], &[4, 10, 9], &[], Dom, "13", "13"),
            qi(&[0, 4, 7, 10, 1], &[4, 10, 1], &[], Dom, "7♭9", "7b9"),
            qi(&[0, 4, 7, 10, 6], &[4, 10, 6], &[], Dom, "7♯11", "7#11"),
            qi(
                &[0, 4, 10, 1, 3, 8],
                &[4, 10],
                &[1, 3, 8],
                Dom,
                "7alt",
                "7alt",
            ),
            qi(&[0, 5, 7, 10], &[5, 10], &[], Sus, "7sus4", "7sus4"),
            qi(&[0, 5, 7, 10, 2], &[5, 10, 2], &[], Sus, "9sus4", "9sus4"),
            qi(&[0, 3, 6, 10], &[3, 6, 10], &[], Hdim, "m7♭5", "m7b5"),
            qi(&[0, 3, 6, 9], &[3, 6, 9], &[], Dim, "°7", "dim7"),
        ];
        &T[self as usize]
    }

    pub fn fam(self) -> Fam {
        self.info().fam
    }

    /// Les classes de hauteur depuis la fondamentale.
    pub fn pcs(self) -> &'static [u8] {
        self.info().iv
    }

    pub fn suffix(self) -> &'static str {
        self.info().suffix
    }

    pub fn id(self) -> &'static str {
        self.info().id
    }

    pub fn from_id(s: &str) -> Option<Q> {
        Q::ALL.into_iter().find(|q| q.id() == s)
    }
}

/// Un accord : sa fondamentale (0 = C), sa qualite, son ecriture (dieses
/// ou bemols).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Chord {
    pub root: u8,
    pub q: Q,
    pub sharp: bool,
}

impl Chord {
    pub fn new(root: u8, q: Q, sharp: bool) -> Chord {
        Chord {
            root: root % 12,
            q,
            sharp,
        }
    }

    /// « D♭7♯11 ».
    pub fn name(&self) -> String {
        format!("{}{}", root_name(self.root, self.sharp), self.q.suffix())
    }

    /// Le meme accord (l'ecriture n'y fait rien).
    pub fn same(&self, o: &Chord) -> bool {
        self.root == o.root && self.q == o.q
    }

    pub fn fam(&self) -> Fam {
        self.q.fam()
    }

    /// Ses classes de hauteur.
    pub fn pcs(&self) -> impl Iterator<Item = u8> + '_ {
        self.q.pcs().iter().map(move |&i| (self.root + i) % 12)
    }

    /// « 2:m7:b », ce que les fichiers gardent.
    pub fn to_text(&self) -> String {
        format!(
            "{}:{}:{}",
            self.root,
            self.q.id(),
            if self.sharp { '#' } else { 'b' }
        )
    }

    pub fn from_text(s: &str) -> Option<Chord> {
        let mut it = s.split(':');
        let root: u8 = it.next()?.parse().ok()?;
        let q = Q::from_id(it.next()?)?;
        let sharp = it.next() == Some("#");
        (root < 12).then(|| Chord::new(root, q, sharp))
    }
}

/// Une tonalite : sa tonique, majeure ou mineure.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Key {
    pub t: u8,
    pub minor: bool,
}

impl Key {
    pub const C: Key = Key { t: 0, minor: false };

    pub const fn new(t: u8, minor: bool) -> Key {
        Key { t: t % 12, minor }
    }

    pub const fn major(t: u8) -> Key {
        Key::new(t, false)
    }

    /// « E♭ », « F♯m ».
    pub fn name(&self) -> String {
        if self.minor {
            format!("{}m", KEYS_MIN[self.t as usize])
        } else {
            KEYS_MAJ[self.t as usize].to_string()
        }
    }

    /// Sa place sur le cercle des quintes (C = 0, G = 1, ..., F = 11) ; une
    /// mineure prend celle de sa relative majeure.
    pub fn pos(&self) -> u8 {
        if self.minor {
            m12((i32::from(self.t) + 3) * 7)
        } else {
            m12(i32::from(self.t) * 7)
        }
    }

    /// Elle s'ecrit en dieses.
    pub fn sharp(&self) -> bool {
        if self.minor {
            matches!(self.t, 4 | 11 | 6 | 1 | 8)
        } else {
            matches!(self.t, 7 | 2 | 9 | 4 | 11)
        }
    }

    /// « 4,0 ».
    pub fn to_text(&self) -> String {
        format!("{},{}", self.t, self.minor as u8)
    }

    pub fn from_text(s: &str) -> Option<Key> {
        let (t, m) = s.split_once(',')?;
        let t: u8 = t.parse().ok()?;
        (t < 12).then(|| Key::new(t, m == "1"))
    }
}

/// La distance de deux places du cercle (0..6).
pub fn cdist(a: u8, b: u8) -> u8 {
    let d = m12(i32::from(a) - i32::from(b));
    d.min(12 - d)
}

/// La place d'une fondamentale sur le cercle des quintes.
pub fn root_pos(r: u8) -> u8 {
    m12(i32::from(r) * 7)
}

/// En quintes, ou est `r` vu de `from` : -5..=6 (positif : cote dieses).
pub fn fifths_rel(r: u8, from: u8) -> i32 {
    let d = i32::from(m12((i32::from(r) - i32::from(from)) * 7));
    if d > 6 { d - 12 } else { d }
}

/// La fonction d'un accord : tonique (repos), sous-dominante, dominante
/// (tension).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Func {
    T,
    S,
    D,
}

impl Func {
    /// L'eclat de sa couleur.
    pub fn tension(self) -> f64 {
        match self {
            Func::T => 0.15,
            Func::S => 0.45,
            Func::D => 0.85,
        }
    }

    pub fn ch(self) -> char {
        match self {
            Func::T => 'T',
            Func::S => 'S',
            Func::D => 'D',
        }
    }

    pub fn from_ch(c: char) -> Func {
        match c {
            'S' => Func::S,
            'D' => Func::D,
            _ => Func::T,
        }
    }
}

/// Une couleur en OKLCH : clarte (0..1), chroma, teinte (degres).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tint {
    pub l: f64,
    pub c: f64,
    pub h: f64,
}

impl Tint {
    /// En sRGB (hors du gamut : borne).
    pub fn rgb8(self) -> (u8, u8, u8) {
        let hr = self.h.to_radians();
        let (a, b) = (self.c * hr.cos(), self.c * hr.sin());
        let l = self.l + 0.396_337_777_4 * a + 0.215_803_757_3 * b;
        let m = self.l - 0.105_561_345_8 * a - 0.063_854_172_8 * b;
        let s = self.l - 0.089_484_177_5 * a - 1.291_485_548 * b;
        let (l, m, s) = (l * l * l, m * m * m, s * s * s);
        let gam = |x: f64| {
            let x = x.clamp(0.0, 1.0);
            let v = if x <= 0.003_130_8 {
                12.92 * x
            } else {
                1.055 * x.powf(1.0 / 2.4) - 0.055
            };
            (v * 255.0).round().clamp(0.0, 255.0) as u8
        };
        (
            gam(4.076_741_662_1 * l - 3.307_711_591_3 * m + 0.230_969_929_2 * s),
            gam(-1.268_438_004_6 * l + 2.609_757_401_1 * m - 0.341_319_396_5 * s),
            gam(-0.004_196_086_3 * l - 0.703_418_614_7 * m + 1.707_614_701 * s),
        )
    }
}

/// La couleur d'une place du cercle : la teinte est la tonalite ; dans une
/// tonalite, les sous-dominantes penchent cote bemols, les dominantes cote
/// dieses ; la tension donne la clarte et le chroma.
pub fn tint(pos: u8, tension: f64, minor: bool) -> Tint {
    let sh = if tension < 0.3 {
        0.0
    } else if tension < 0.6 {
        -11.0
    } else {
        11.0
    };
    Tint {
        l: 0.57 + 0.24 * tension - if minor { 0.04 } else { 0.0 },
        c: 0.075 + 0.12 * tension,
        h: (25.0 + f64::from(pos) * 30.0 + sh).rem_euclid(360.0),
    }
}

/// La couleur d'une tonalite.
pub fn key_tint(k: Key, tension: f64) -> Tint {
    tint(k.pos(), tension, k.minor)
}

/// Le nom d'un intervalle dans un accord (« R », « 3 », « ♭9 », « 13 »).
pub fn interval_name(q: Q, i: u8) -> &'static str {
    let f = q.fam();
    match i % 12 {
        0 => "R",
        1 => "♭9",
        2 => "9",
        3 => {
            if f == Fam::Dom {
                "♯9"
            } else {
                "♭3"
            }
        }
        4 => "3",
        5 => {
            if f == Fam::Sus {
                "4"
            } else {
                "11"
            }
        }
        6 => {
            if matches!(f, Fam::Hdim | Fam::Dim) {
                "♭5"
            } else {
                "♯11"
            }
        }
        7 => "5",
        8 => {
            if f == Fam::Maj {
                "♯5"
            } else {
                "♭13"
            }
        }
        9 => {
            if f == Fam::Dim {
                "°7"
            } else if matches!(q, Q::Six | Q::M6 | Q::SixNine) {
                "6"
            } else {
                "13"
            }
        }
        10 => "♭7",
        _ => "7",
    }
}
