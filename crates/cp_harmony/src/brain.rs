//! Le cerveau : ce qu'un accord peut etre dans une tonalite (ses lectures)
//! et ou il peut aller ensuite (les propositions), les chemins vers une
//! tonalite, les cycles.
//!
//! Une proposition porte sa raison (« ii · E♭ ») et la tonalite ou elle
//! mene (sa couleur). Le poids d'une proposition = le poids de la lecture
//! qui la fait naitre x celui du mouvement x celui de son genre pour le
//! style (Jazz, Pop jazz).

use crate::theory::{Chord, Fam, Func, Key, Q, cdist, m12};

/// Ou mene un role : la tonalite meme, sa parallele, ou une autre
/// (degre, mineure).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tk {
    Same,
    Par,
    To(u8, bool),
}

/// L'ecriture d'un role : celle de la tonalite, ou forcee.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sp {
    Key,
    Sharp,
    Flat,
}

/// Un role dans une tonalite (« V/ii », « ♭VI »).
#[derive(Debug)]
pub struct Role {
    pub name: &'static str,
    /// Sa fondamentale, depuis la tonique.
    pub iv: u8,
    pub fam: Fam,
    pub func: Func,
    pub tk: Tk,
    /// Son poids comme lecture.
    pub w: f64,
    pub sp: Sp,
}

const fn ro(name: &'static str, iv: u8, fam: Fam, func: Func, tk: Tk, w: f64, sp: Sp) -> Role {
    Role {
        name,
        iv,
        fam,
        func,
        tk,
        w,
        sp,
    }
}

use Fam::{Dim, Dom, Hdim, Maj, Min, Sus};
use Func::{D, S, T};
use Sp::{Flat, Key as K, Sharp};
use Tk::{Par, Same, To};

/// Les roles en majeur.
pub static RMAJ: [Role; 28] = [
    ro("I", 0, Maj, T, Same, 1.0, K),
    ro("ii", 2, Min, S, Same, 1.0, K),
    ro("iii", 4, Min, T, Same, 0.85, K),
    ro("IV", 5, Maj, S, Same, 1.0, K),
    ro("V", 7, Dom, D, Same, 1.0, K),
    ro("vi", 9, Min, T, Same, 1.0, K),
    ro("viiø", 11, Hdim, D, Same, 0.6, K),
    ro("V/V", 2, Dom, D, To(7, false), 0.7, K),
    ro("V/vi", 4, Dom, D, To(9, true), 0.7, K),
    ro("V/ii", 9, Dom, D, To(2, true), 0.7, K),
    ro("V/IV", 0, Dom, D, To(5, false), 0.6, K),
    ro("V/iii", 11, Dom, D, To(4, true), 0.5, K),
    ro("subV", 1, Dom, D, Same, 0.55, K),
    ro("♭VII7", 10, Dom, D, Same, 0.55, K),
    ro("Vsus", 7, Sus, D, Same, 0.8, K),
    ro("iv", 5, Min, S, Par, 0.55, K),
    ro("i", 0, Min, T, Par, 0.3, K),
    ro("iiø", 2, Hdim, S, Par, 0.45, K),
    ro("♭VI", 8, Maj, S, Par, 0.5, K),
    ro("♭III", 3, Maj, T, Par, 0.4, K),
    ro("♭VII", 10, Maj, S, Par, 0.4, K),
    ro("♭II", 1, Maj, S, Par, 0.3, K),
    ro("III", 4, Maj, T, To(4, false), 0.22, K),
    ro("VI", 9, Maj, T, To(9, false), 0.2, K),
    ro("♯I°", 1, Dim, D, Same, 0.5, Sharp),
    ro("♭III°", 3, Dim, D, Same, 0.4, Flat),
    ro("♯IV°", 6, Dim, D, Same, 0.35, Sharp),
    ro("♯IVø", 6, Hdim, S, Same, 0.45, Sharp),
];

/// Les roles en mineur.
pub static RMIN: [Role; 14] = [
    ro("i", 0, Min, T, Same, 1.0, K),
    ro("iiø", 2, Hdim, S, Same, 1.0, K),
    ro("♭III", 3, Maj, T, Same, 0.9, K),
    ro("iv", 5, Min, S, Same, 1.0, K),
    ro("V", 7, Dom, D, Same, 1.0, K),
    ro("♭VI", 8, Maj, S, Same, 0.9, K),
    ro("♭VII", 10, Dom, D, Same, 0.8, K),
    ro("♭VIIΔ", 10, Maj, S, Same, 0.4, K),
    ro("vii°", 11, Dim, D, Same, 0.6, Sharp),
    ro("IV7", 5, Dom, S, Same, 0.45, K),
    ro("subV", 1, Dom, D, Same, 0.45, K),
    ro("Vsus", 7, Sus, D, Same, 0.5, K),
    ro("V/iv", 0, Dom, D, To(5, true), 0.4, K),
    ro("♭II", 1, Maj, S, Same, 0.35, K),
];

/// Le genre d'un mouvement : il dit son eloignement et ce qu'un style en
/// pense.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// Dans la tonalite.
    Dia,
    /// Une dominante secondaire.
    Sec,
    /// Une substitution tritonique.
    Sub,
    /// Un emprunt au mode parallele.
    Bor,
    /// Un diminue de passage.
    Pass,
    /// Une cadence rompue.
    Dec,
    /// Une couleur (mediantes, sus, ♭VII).
    Col,
    /// Un II–V vers une autre tonalite.
    Mod,
    /// Un cycle (quintes, Coltrane, II–V chromatiques).
    Cyc,
}

impl Kind {
    /// L'effort, de 0 (tout pres) a 1.
    pub fn effort(self) -> f64 {
        match self {
            Kind::Dia => 0.06,
            Kind::Sec => 0.3,
            Kind::Pass => 0.34,
            Kind::Dec => 0.36,
            Kind::Bor => 0.46,
            Kind::Sub => 0.5,
            Kind::Col => 0.5,
            Kind::Mod => 0.62,
            Kind::Cyc => 0.72,
        }
    }
}

/// Le style : ce que le cerveau propose en premier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Style {
    #[default]
    Jazz,
    /// Chante, beau mais subtil : neuviemes, sus, moins de surprises.
    Pop,
}

impl Style {
    fn mult(self, k: Kind) -> f64 {
        use Kind::*;
        match self {
            Style::Jazz => match k {
                Dia | Sec => 1.0,
                Sub => 0.9,
                Bor => 0.8,
                Pass => 0.75,
                Dec => 0.8,
                Col => 0.6,
                Mod => 0.85,
                Cyc => 0.75,
            },
            Style::Pop => match k {
                Dia => 1.0,
                Sec => 0.7,
                Sub => 0.35,
                Bor => 0.95,
                Pass => 0.45,
                Dec => 0.8,
                Col => 1.0,
                Mod => 0.45,
                Cyc => 0.25,
            },
        }
    }
}

type Moves = &'static [(&'static str, f64, Kind)];

/// Ou va un role (majeur ou mineur).
fn moves(minor: bool, from: &str) -> Moves {
    use Kind::*;
    if minor {
        return match from {
            "i" => &[
                ("iv", 0.8, Dia),
                ("iiø", 0.75, Dia),
                ("♭VI", 0.6, Dia),
                ("♭VII", 0.5, Dia),
                ("♭III", 0.45, Dia),
                ("V", 0.45, Dia),
                ("IV7", 0.4, Col),
                ("vii°", 0.3, Pass),
                ("♭II", 0.2, Col),
            ],
            "iiø" => &[("V", 1.0, Dia), ("subV", 0.5, Sub)],
            "♭III" => &[("♭VI", 0.6, Dia), ("iv", 0.5, Dia), ("iiø", 0.45, Dia)],
            "iv" => &[
                ("V", 0.6, Dia),
                ("♭VII", 0.6, Dia),
                ("i", 0.5, Dia),
                ("iiø", 0.4, Dia),
            ],
            "V" => &[("i", 1.0, Dia), ("♭VI", 0.5, Dec)],
            "♭VI" => &[("iiø", 0.5, Dia), ("V", 0.6, Dia), ("♭VII", 0.5, Dia)],
            "♭VII" => &[("♭III", 0.7, Dia), ("i", 0.4, Dia), ("♭VI", 0.5, Dia)],
            "♭VIIΔ" => &[("i", 0.5, Col), ("♭VI", 0.5, Col)],
            "vii°" => &[("i", 0.9, Pass)],
            "IV7" => &[("i", 0.5, Col), ("♭VII", 0.4, Col)],
            "subV" => &[("i", 0.9, Sub)],
            "Vsus" => &[("V", 0.6, Col), ("i", 0.6, Dia)],
            "V/iv" => &[("iv", 0.9, Sec)],
            "♭II" => &[("V", 0.5, Col), ("i", 0.5, Col)],
            _ => &[],
        };
    }
    match from {
        "I" => &[
            ("ii", 0.9, Dia),
            ("vi", 0.85, Dia),
            ("IV", 0.7, Dia),
            ("iii", 0.5, Dia),
            ("V", 0.35, Dia),
            ("V/ii", 0.6, Sec),
            ("♯I°", 0.45, Pass),
            ("V/IV", 0.45, Sec),
            ("iv", 0.42, Bor),
            ("♭VII7", 0.35, Bor),
            ("♭VI", 0.35, Bor),
            ("♭III", 0.3, Col),
            ("♯IVø", 0.3, Sec),
            ("Vsus", 0.35, Col),
            ("V/vi", 0.3, Sec),
            ("III", 0.2, Col),
            ("i", 0.2, Col),
            ("♭VII", 0.3, Col),
        ],
        "ii" => &[
            ("V", 1.0, Dia),
            ("subV", 0.6, Sub),
            ("Vsus", 0.45, Col),
            ("iii", 0.3, Dia),
            ("♭II", 0.2, Col),
            ("I", 0.25, Col),
            ("V/V", 0.2, Sec),
        ],
        "iii" => &[
            ("V/ii", 0.75, Sec),
            ("vi", 0.7, Dia),
            ("IV", 0.5, Dia),
            ("♭III°", 0.5, Pass),
            ("ii", 0.35, Dia),
        ],
        "IV" => &[
            ("iv", 0.7, Bor),
            ("V", 0.5, Dia),
            ("iii", 0.55, Dia),
            ("♯IV°", 0.45, Pass),
            ("♭VII7", 0.5, Bor),
            ("I", 0.5, Dia),
            ("ii", 0.35, Dia),
            ("Vsus", 0.4, Col),
        ],
        "V" => &[
            ("I", 1.0, Dia),
            ("vi", 0.5, Dec),
            ("subV", 0.4, Sub),
            ("♭VI", 0.35, Dec),
            ("iii", 0.25, Dec),
            ("i", 0.25, Bor),
            ("V/V", 0.2, Sec),
        ],
        "vi" => &[
            ("ii", 0.9, Dia),
            ("V/V", 0.55, Sec),
            ("IV", 0.6, Dia),
            ("iii", 0.35, Dia),
            ("V/ii", 0.3, Sec),
            ("♭VI", 0.2, Col),
        ],
        "viiø" => &[("V/vi", 0.9, Sec), ("I", 0.3, Dia)],
        "V/V" => &[("V", 0.9, Sec), ("ii", 0.4, Sec), ("Vsus", 0.4, Col)],
        "V/vi" => &[("vi", 0.9, Sec), ("IV", 0.35, Dec)],
        "V/ii" => &[("ii", 0.95, Sec)],
        "V/IV" => &[("IV", 0.95, Sec), ("iv", 0.35, Bor)],
        "V/iii" => &[("iii", 0.9, Sec)],
        "subV" => &[("I", 0.95, Sub)],
        "♭VII7" => &[("I", 0.9, Bor)],
        "Vsus" => &[("I", 0.7, Dia), ("V", 0.6, Col)],
        "iv" => &[
            ("♭VII7", 0.75, Bor),
            ("I", 0.5, Bor),
            ("V", 0.4, Dia),
            ("iii", 0.3, Col),
        ],
        "i" => &[
            ("iv", 0.6, Bor),
            ("♭VI", 0.5, Bor),
            ("♭VII", 0.4, Bor),
            ("I", 0.3, Col),
        ],
        "iiø" => &[("V", 0.9, Bor)],
        "♭VI" => &[
            ("♭VII7", 0.6, Bor),
            ("V", 0.5, Dia),
            ("I", 0.4, Bor),
            ("iv", 0.4, Bor),
        ],
        "♭III" => &[("♭VI", 0.5, Col), ("ii", 0.45, Col), ("IV", 0.3, Col)],
        "♭VII" => &[("I", 0.6, Col), ("IV", 0.5, Col)],
        "♭II" => &[("I", 0.9, Col)],
        "III" => &[("vi", 0.5, Col), ("IV", 0.4, Col), ("I", 0.3, Col)],
        "VI" => &[("ii", 0.6, Col), ("V/V", 0.3, Col)],
        "♯I°" => &[("ii", 0.95, Pass)],
        "♭III°" => &[("ii", 0.9, Pass)],
        "♯IV°" => &[("I", 0.6, Pass), ("V", 0.4, Pass)],
        "♯IVø" => &[("V/iii", 0.7, Sec), ("IV", 0.5, Col), ("iv", 0.5, Col)],
        _ => &[],
    }
}

/// Les II–V vers une autre tonalite majeure : (ecart depuis la tonique,
/// poids) ; puis vers une mineure.
const MODS: [(u8, f64); 11] = [
    (5, 0.5),
    (7, 0.4),
    (3, 0.45),
    (8, 0.4),
    (4, 0.35),
    (9, 0.3),
    (2, 0.3),
    (10, 0.35),
    (1, 0.25),
    (6, 0.2),
    (11, 0.2),
];
const MODS_MIN: [(u8, f64); 4] = [(4, 0.3), (2, 0.3), (5, 0.28), (0, 0.32)];

/// La qualite qu'un style donne a un role.
fn qual_for(role: &Role, minor: bool, style: Style) -> Q {
    let by_role = match style {
        Style::Jazz => match role.name {
            "V" => Some(if minor { Q::Dom7b9 } else { Q::Dom13 }),
            "subV" => Some(Q::Dom7s11),
            "V/vi" | "V/ii" | "V/iii" | "V/iv" => Some(Q::Dom7b9),
            "iv" | "i" => Some(Q::M6),
            "♭VII7" | "IV7" => Some(Q::Dom9),
            "Vsus" => Some(Q::Sus9),
            "♭II" => Some(Q::Maj7s11),
            _ => None,
        },
        Style::Pop => match role.name {
            "I" => Some(Q::Add9),
            "IV" | "♭VI" | "♭III" | "III" => Some(Q::Maj7),
            "vi" | "i" => Some(Q::M9),
            "ii" | "iii" => Some(Q::M7),
            "V" => Some(Q::Sus9),
            "iv" => Some(Q::M6),
            "♭VII" => Some(Q::Add9),
            "V/vi" | "V/ii" => Some(Q::Dom7),
            "V/V" | "subV" | "♭VII7" => Some(Q::Dom9),
            _ => None,
        },
    };
    by_role.unwrap_or(match (style, role.fam) {
        (_, Fam::Maj) => Q::Maj7,
        (Style::Jazz, Fam::Min | Fam::MinT) => Q::M7,
        (Style::Pop, Fam::Min | Fam::MinT) => Q::M9,
        (Style::Jazz, Fam::Dom) => Q::Dom7,
        (Style::Pop, Fam::Dom) => Q::Dom9,
        (Style::Jazz, Fam::Sus) => Q::Sus7,
        (Style::Pop, Fam::Sus) => Q::Sus9,
        (_, Fam::Hdim) => Q::Hdim,
        (_, Fam::Dim) => Q::Dim7,
    })
}

fn fam_w(rf: Fam, qf: Fam) -> f64 {
    if rf == qf {
        1.0
    } else if rf == Fam::Min && qf == Fam::MinT {
        0.9
    } else if rf == Fam::Dom && qf == Fam::Sus {
        0.6
    } else {
        0.0
    }
}

/// Une lecture : l'accord comme `role` de `key`.
#[derive(Clone, Copy, Debug)]
pub struct Reading {
    pub key: Key,
    pub role: &'static Role,
    pub w: f64,
    /// Le poids rapporte a la meilleure lecture (1 = elle).
    pub n: f64,
}

/// Une lecture voulue (le role que l'accord avait en arrivant, ou celui que
/// Cedric a choisi).
#[derive(Clone, Debug, PartialEq)]
pub struct Hint {
    pub key: Key,
    pub role: String,
}

/// Toutes les lectures d'un accord (un diminue en a sous ses quatre
/// fondamentales).
pub fn readings(c: &Chord) -> Vec<Reading> {
    let qf = c.fam();
    let roots: Vec<u8> = if qf == Fam::Dim {
        [0, 3, 6, 9].iter().map(|k| (c.root + k) % 12).collect()
    } else {
        vec![c.root]
    };
    let mut out = Vec::new();
    for minor in [false, true] {
        let table: &'static [Role] = if minor { &RMIN } else { &RMAJ };
        for role in table {
            let fw = fam_w(role.fam, qf);
            if fw == 0.0 {
                continue;
            }
            for &rr in &roots {
                out.push(Reading {
                    key: Key::new(m12(i32::from(rr) - i32::from(role.iv)), minor),
                    role,
                    w: role.w * fw,
                    n: 0.0,
                });
            }
        }
    }
    out
}

/// L'affinite d'une tonalite avec celle ou l'on est.
fn aff(ctx: Key, key: Key) -> f64 {
    let d = f64::from(cdist(ctx.pos(), key.pos()));
    let mut a = (-(d * d) / 2.2).exp();
    if ctx == key {
        a *= 1.5;
    }
    a
}

/// Les lectures ponderees par la tonalite ou l'on est (et la lecture
/// voulue, et celle que Cedric a epinglee), la meilleure d'abord.
pub fn scored(c: &Chord, ctx: Key, hint: Option<&Hint>, pin: Option<&Hint>) -> Vec<Reading> {
    let mut rs: Vec<Reading> = readings(c)
        .into_iter()
        .map(|mut x| {
            let mut w = x.w * aff(ctx, x.key);
            if hint.is_some_and(|h| h.key == x.key && h.role == x.role.name) {
                w *= 2.0;
            }
            if pin.is_some_and(|h| h.key == x.key && h.role == x.role.name) {
                w *= 12.0;
            }
            x.w = w;
            x
        })
        .collect();
    rs.sort_by(|a, b| b.w.total_cmp(&a.w));
    let top = rs.first().map_or(1.0, |r| r.w);
    for r in &mut rs {
        r.n = r.w / top;
    }
    rs
}

/// Les lectures a montrer : une par (tonalite, role), pas les infimes.
pub fn uniq_readings(rs: &[Reading]) -> Vec<Reading> {
    let mut out: Vec<Reading> = Vec::new();
    for r in rs {
        if r.n < 0.12
            || out
                .iter()
                .any(|o| o.key == r.key && o.role.name == r.role.name)
        {
            continue;
        }
        out.push(*r);
    }
    out
}

/// La tonalite ou mene un role.
pub fn tk_of(key: Key, role: &Role) -> Key {
    match role.tk {
        Tk::Same => key,
        Tk::Par => Key::new(key.t, !key.minor),
        Tk::To(d, m) => Key::new((key.t + d) % 12, m),
    }
}

/// Ce qu'un accord est le plus probablement ici.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Home {
    /// Sa couleur : la tonalite ou il mene.
    pub tk: Key,
    pub func: Func,
    pub role: &'static str,
    /// La tonalite de sa lecture.
    pub key: Key,
}

pub fn home_of(c: &Chord, ctx: Key) -> Home {
    match scored(c, ctx, None, None).first() {
        Some(r) => Home {
            tk: tk_of(r.key, r.role),
            func: r.role.func,
            role: r.role.name,
            key: r.key,
        },
        None => Home {
            tk: Key::major(c.root),
            func: Func::T,
            role: "",
            key: ctx,
        },
    }
}

/// Un role, ou un role d'une autre tonalite.
fn role_label(name: &str, key: Key, ctx: Key) -> String {
    if key == ctx {
        name.to_string()
    } else {
        format!("{name} · {}", key.name())
    }
}

/// Un accord propose, et pourquoi.
#[derive(Clone, Debug, PartialEq)]
pub struct Proposal {
    pub chord: Chord,
    pub w: f64,
    /// Le poids rapporte au meilleur (1 = lui).
    pub n: f64,
    pub kind: Kind,
    pub func: Func,
    /// Son role dans `key`.
    pub role: &'static str,
    pub key: Key,
    /// La tonalite ou il mene (sa couleur).
    pub tk: Key,
    /// La tonalite ou l'on sera s'il est joue.
    pub after: Key,
    /// « ii · E♭ ».
    pub label: String,
    /// Les autres raisons du meme accord.
    pub also: Vec<String>,
    /// 0 (tout pres) .. 1 (loin).
    pub effort: f64,
    /// 0 (repos) .. 1 (tension).
    pub tension: f64,
}

impl Proposal {
    /// La lecture qu'il apporte en arrivant.
    pub fn hint(&self) -> Hint {
        Hint {
            key: self.key,
            role: self.role.to_string(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn new(
        chord: Chord,
        w: f64,
        kind: Kind,
        func: Func,
        role: &'static str,
        key: Key,
        tk: Key,
        after: Key,
        label: String,
    ) -> Proposal {
        Proposal {
            chord,
            w,
            n: 0.0,
            kind,
            func,
            role,
            key,
            tk,
            after,
            label,
            also: Vec::new(),
            effort: 0.0,
            tension: 0.0,
        }
    }
}

/// Garde la meilleure raison de chaque accord (fondamentale, famille), a la
/// place du premier venu ; les autres raisons s'ajoutent.
fn add(out: &mut Vec<Proposal>, mut p: Proposal) {
    let k = (p.chord.root, p.chord.fam().base());
    match out
        .iter_mut()
        .find(|e| (e.chord.root, e.chord.fam().base()) == k)
    {
        None => out.push(p),
        Some(e) => {
            if p.w > e.w {
                let mut also = vec![e.label.clone()];
                also.append(&mut e.also);
                p.also = also;
                *e = p;
            } else {
                e.also.push(p.label);
            }
        }
    }
}

/// Ou peut aller `c`, ici (`ctx`), avec la lecture voulue et celle
/// epinglee. Le plus naturel d'abord.
pub fn propose(
    c: &Chord,
    ctx: Key,
    hint: Option<&Hint>,
    pin: Option<&Hint>,
    style: Style,
) -> Vec<Proposal> {
    let rs: Vec<Reading> = scored(c, ctx, hint, pin)
        .into_iter()
        .filter(|r| r.n >= 0.18)
        .take(4)
        .collect();
    let mut out: Vec<Proposal> = Vec::new();
    let pop = style == Style::Pop;
    for rd in &rs {
        let minor = rd.key.minor;
        let roles: &'static [Role] = if minor { &RMIN } else { &RMAJ };
        for &(to, w, kind) in moves(minor, rd.role.name) {
            let Some(role) = roles.iter().find(|x| x.name == to) else {
                continue;
            };
            let sharp = match role.sp {
                Sp::Sharp => true,
                Sp::Flat => false,
                Sp::Key => rd.key.sharp(),
            };
            add(
                &mut out,
                Proposal::new(
                    Chord::new(
                        (rd.key.t + role.iv) % 12,
                        qual_for(role, minor, style),
                        sharp,
                    ),
                    rd.n * w * style.mult(kind),
                    kind,
                    role.func,
                    role.name,
                    rd.key,
                    tk_of(rd.key, role),
                    rd.key,
                    role_label(to, rd.key, ctx),
                ),
            );
        }
        let home = if minor {
            Key::major((rd.key.t + 3) % 12)
        } else {
            rd.key
        };
        let tonic = matches!(rd.role.name, "I" | "vi" | "iii" | "i" | "♭III");
        if tonic || rd.role.name == "IV" {
            let f = rd.n * if tonic { 1.0 } else { 0.5 };
            for (off, w) in MODS {
                let tk = Key::major((home.t + off) % 12);
                let ct = off == 4 || off == 8;
                add(
                    &mut out,
                    Proposal::new(
                        Chord::new((tk.t + 2) % 12, if pop { Q::M9 } else { Q::M7 }, tk.sharp()),
                        f * w * style.mult(Kind::Mod),
                        Kind::Mod,
                        Func::S,
                        "ii",
                        tk,
                        tk,
                        tk,
                        format!("ii · {}", tk.name()),
                    ),
                );
                let kind = if ct { Kind::Cyc } else { Kind::Mod };
                add(
                    &mut out,
                    Proposal::new(
                        Chord::new(
                            (tk.t + 7) % 12,
                            if pop { Q::Dom9 } else { Q::Dom7 },
                            tk.sharp(),
                        ),
                        f * w * 0.55 * style.mult(kind),
                        kind,
                        Func::D,
                        "V",
                        tk,
                        tk,
                        tk,
                        format!("{} · {}", if ct { "Coltrane" } else { "V" }, tk.name()),
                    ),
                );
            }
            for (off, w) in MODS_MIN {
                let tk = Key::new((home.t + off) % 12, true);
                add(
                    &mut out,
                    Proposal::new(
                        Chord::new((tk.t + 2) % 12, Q::Hdim, tk.sharp()),
                        f * w * style.mult(Kind::Mod),
                        Kind::Mod,
                        Func::S,
                        "iiø",
                        tk,
                        tk,
                        tk,
                        format!("iiø · {}", tk.name()),
                    ),
                );
            }
        }
    }
    let qf = c.fam().base();
    if qf == Fam::Dom {
        let k1 = Key::major((c.root + 10) % 12);
        add(
            &mut out,
            Proposal::new(
                Chord::new((c.root + 5) % 12, Q::Dom7, k1.sharp()),
                0.42 * style.mult(Kind::Cyc),
                Kind::Cyc,
                Func::D,
                "V",
                k1,
                k1,
                k1,
                format!("cycle · {}", k1.name()),
            ),
        );
        let k2 = Key::major((c.root + 4) % 12);
        add(
            &mut out,
            Proposal::new(
                Chord::new((c.root + 6) % 12, Q::M7, k2.sharp()),
                0.3 * style.mult(Kind::Cyc),
                Kind::Cyc,
                Func::S,
                "ii",
                k2,
                k2,
                k2,
                "ii–V ↓½".into(),
            ),
        );
    }
    if qf == Fam::Min {
        let k3 = Key::major(m12(i32::from(c.root) - 3));
        add(
            &mut out,
            Proposal::new(
                Chord::new(m12(i32::from(c.root) - 1), Q::M7, k3.sharp()),
                0.28 * style.mult(Kind::Cyc),
                Kind::Cyc,
                Func::S,
                "ii",
                k3,
                k3,
                k3,
                "ii ↓½".into(),
            ),
        );
    }
    out.retain(|p| !(p.chord.root == c.root && p.chord.fam().base() == qf));
    out.sort_by(|a, b| b.w.total_cmp(&a.w));
    let top = out.first().map_or(1.0, |p| p.w);
    for (i, p) in out.iter_mut().enumerate() {
        p.n = p.w / top;
        p.effort =
            (p.kind.effort() + 0.055 * f64::from(cdist(ctx.pos(), p.tk.pos())) + i as f64 * 0.004)
                .min(1.0);
        p.tension = if p.kind == Kind::Pass {
            0.8
        } else {
            p.func.tension()
        };
    }
    out
}

/// Des chemins (trois au plus) de `cur` a la tonique de `dest`, par les
/// propositions : une recherche en faisceau sur quatre accords. Vide si on
/// y est deja.
pub fn journey(
    cur: &Chord,
    ctx: Key,
    hint: Option<&Hint>,
    dest: Key,
    style: Style,
) -> Vec<Vec<Proposal>> {
    let goal = |c: &Chord| {
        c.root == dest.t
            && if dest.minor {
                c.fam().base() == Fam::Min
            } else {
                c.fam() == Fam::Maj
            }
    };
    if goal(cur) {
        return Vec::new();
    }
    struct Node {
        c: Chord,
        ctx: Key,
        hint: Option<Hint>,
        path: Vec<Proposal>,
        sc: f64,
        h: f64,
    }
    let ids = |p: &[Proposal]| {
        p.iter()
            .map(|x| format!("{}:{:?}", x.chord.root, x.chord.q))
            .collect::<Vec<_>>()
            .join("|")
    };
    let mut beam = vec![Node {
        c: *cur,
        ctx,
        hint: hint.cloned(),
        path: Vec::new(),
        sc: 0.0,
        h: 0.0,
    }];
    let mut done: Vec<Node> = Vec::new();
    for _ in 0..4 {
        let mut nx: Vec<Node> = Vec::new();
        for b in &beam {
            for p in propose(&b.c, b.ctx, b.hint.as_ref(), None, style)
                .into_iter()
                .take(12)
            {
                if b.path.iter().any(|x| x.chord.same(&p.chord)) {
                    continue;
                }
                let mut path = b.path.clone();
                let n = Node {
                    c: p.chord,
                    ctx: p.after,
                    hint: Some(p.hint()),
                    sc: b.sc + p.w.max(0.01).ln(),
                    h: 0.0,
                    path: {
                        path.push(p.clone());
                        path
                    },
                };
                if goal(&p.chord) {
                    done.push(n);
                } else {
                    nx.push(n);
                }
            }
        }
        for n in &mut nx {
            n.h = n.sc - 0.7 * f64::from(cdist(n.ctx.pos(), dest.pos()));
        }
        nx.sort_by(|a, b| b.h.total_cmp(&a.h));
        let mut seen = std::collections::HashSet::new();
        beam = Vec::new();
        for n in nx {
            if !seen.insert(ids(&n.path)) {
                continue;
            }
            beam.push(n);
            if beam.len() >= 18 {
                break;
            }
        }
        if done.len() >= 8 {
            break;
        }
    }
    let score = |n: &Node| n.sc - 0.12 * n.path.len() as f64;
    done.sort_by(|a, b| score(b).total_cmp(&score(a)));
    let mut out: Vec<Vec<Proposal>> = Vec::new();
    let mut seq = std::collections::HashSet::new();
    let mut first = std::collections::HashSet::new();
    for pass in [false, true] {
        for n in &done {
            if out.len() >= 3 {
                break;
            }
            let k = ids(&n.path);
            let f = (n.path[0].chord.root, n.path[0].chord.q);
            if seq.contains(&k) || (!pass && first.contains(&f)) {
                continue;
            }
            seq.insert(k);
            first.insert(f);
            out.push(n.path.clone());
        }
    }
    if out.is_empty() {
        let steps: [(u8, Q, Func, &'static str); 3] = if dest.minor {
            [
                (2, Q::Hdim, Func::S, "iiø"),
                (7, Q::Dom7b9, Func::D, "V"),
                (0, Q::M6, Func::T, "i"),
            ]
        } else {
            [
                (2, Q::M7, Func::S, "ii"),
                (7, Q::Dom7, Func::D, "V"),
                (0, Q::Maj7, Func::T, "I"),
            ]
        };
        out.push(
            steps
                .iter()
                .map(|&(o, q, func, role)| {
                    let mut p = Proposal::new(
                        Chord::new((dest.t + o) % 12, q, dest.sharp()),
                        1.0,
                        Kind::Mod,
                        func,
                        role,
                        dest,
                        dest,
                        dest,
                        role.to_string(),
                    );
                    p.n = 1.0;
                    p.tension = func.tension();
                    p
                })
                .collect(),
        );
    }
    out
}

/// Un cycle a parcourir depuis l'accord ou l'on est.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cycle {
    /// Les dominantes par quintes : III7 VI7 II7 V7 I.
    Fifths,
    /// Les tierces majeures avec leurs dominantes.
    Coltrane,
    /// Des II–V qui descendent par demi-tons.
    Chromatic,
    /// Des mediantes : ♭VI, III, I.
    Thirds,
}

impl Cycle {
    pub const ALL: [Cycle; 4] = [
        Cycle::Fifths,
        Cycle::Coltrane,
        Cycle::Chromatic,
        Cycle::Thirds,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Cycle::Fifths => "Fifths",
            Cycle::Coltrane => "Coltrane",
            Cycle::Chromatic => "ii–V ↓½",
            Cycle::Thirds => "Thirds",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Cycle::Fifths => "fifths",
            Cycle::Coltrane => "coltrane",
            Cycle::Chromatic => "chromatic",
            Cycle::Thirds => "thirds",
        }
    }

    pub fn from_id(s: &str) -> Option<Cycle> {
        Cycle::ALL.into_iter().find(|c| c.id() == s)
    }

    fn steps(self) -> &'static [(u8, Q)] {
        match self {
            Cycle::Fifths => &[
                (4, Q::Dom7),
                (9, Q::Dom7),
                (2, Q::Dom7),
                (7, Q::Dom7),
                (0, Q::Maj7),
            ],
            Cycle::Coltrane => &[
                (3, Q::Dom7),
                (8, Q::Maj7),
                (11, Q::Dom7),
                (4, Q::Maj7),
                (7, Q::Dom7),
                (0, Q::Maj7),
            ],
            Cycle::Chromatic => &[
                (4, Q::M7),
                (9, Q::Dom7),
                (3, Q::M7),
                (8, Q::Dom7),
                (2, Q::M7),
                (7, Q::Dom7),
                (0, Q::Maj7),
            ],
            Cycle::Thirds => &[(8, Q::Maj7), (4, Q::Maj7), (0, Q::Maj7)],
        }
    }

    /// Le cycle depuis `c` : sa tonique est celle ou `c` mene.
    pub fn path(self, c: &Chord, ctx: Key) -> Vec<Proposal> {
        let home = match c.fam().base() {
            Fam::Min => (c.root + 3) % 12,
            Fam::Dom | Fam::Sus => (c.root + 5) % 12,
            Fam::Hdim | Fam::Dim => (c.root + 1) % 12,
            _ => c.root,
        };
        let mut k = ctx;
        self.steps()
            .iter()
            .map(|&(o, q)| {
                let ch = Chord::new((home + o) % 12, q, false);
                let h = home_of(&ch, k);
                k = h.key;
                let mut p = Proposal::new(
                    ch,
                    1.0,
                    Kind::Cyc,
                    h.func,
                    h.role,
                    h.key,
                    h.tk,
                    h.key,
                    h.role.to_string(),
                );
                p.n = 1.0;
                p.tension = h.func.tension();
                p
            })
            .collect()
    }
}
