//! LES MOTIFS DE BASE du sequenceur : pour chaque voie, des arpeges, des
//! basses, des rythmes, des accents tout faits, qu'un clic pose.
//!
//! - PITCH s'ecrit en intervalles (`1 3 5 8`, `5-` : la quinte dessous) et se
//!   traduit dans la gamme courante : une tierce est mineure en mineur, et un
//!   arpege reste un arpege dans une pentatonique, ou le troisieme degre
//!   n'est plus une tierce ([`Scale::tone`]). Une melodie, elle, marche sur
//!   les degres de la gamme ([`Scale::step`]).
//! - Keys = Arp : PITCH est un rang dans l'accord tenu ; `1 3 5 8` devient
//!   0 1 2 3.
//! - UN MOTIF NE BOITE PAS : s'il compte 3 ou 6 pas, la voie prend la plus
//!   grande longueur qui le contient un nombre entier de fois (15, 12). Les
//!   pas au-dela portent sa suite : rallonger la voie ne montre pas un trou.
//! - Il n'ecrit que SA voie.

/// Le nombre de pas d'une voie.
pub const STEPS: usize = 16;

/// Les voies du sequenceur, dans leur ordre.
pub const TRIG: usize = 0;
pub const PITCH: usize = 1;
pub const OCT: usize = 2;
pub const VEL: usize = 3;
pub const GATE: usize = 4;
pub const CHANCE: usize = 5;
pub const SLIDE: usize = 6;

/// La course de PITCH, en degres.
const LOW: i32 = -7;
const HIGH: i32 = 14;

/// Ce qu'un motif de PITCH ecrit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Law {
    /// Des notes d'accord.
    Tones,
    /// Des pas dans la gamme.
    Steps,
}

/// Une famille de motifs de PITCH, et sa loi.
type Group = (&'static str, Law, &'static [(&'static str, &'static str)]);

const PITCHES: [Group; 3] = [
    (
        "ARPEGGIO",
        Law::Tones,
        &[
            ("Up", "1 3 5 8"),
            ("Down", "8 5 3 1"),
            ("Up Down", "1 3 5 8 5 3"),
            ("Down Up", "8 5 3 1 3 5"),
            ("Triad", "1 3 5"),
            ("Broken", "1 5 3 8"),
            ("Alberti", "1 5 3 5"),
            ("Open", "1 5 10 5"),
            ("2 Oct Up", "1 3 5 8 10 12"),
            ("2 Oct Down", "15 12 10 8 5 3"),
            ("2 Oct Round", "1 3 5 8 10 12 15 12 10 8 5 3"),
            ("Cascade", "8 5 3 1 10 8 5 3 12 10 8 5 15 12 10 8"),
            ("Inside Out", "3 5 1 8"),
            ("Outside In", "1 8 3 5"),
            ("Seventh", "1 3 5 7"),
            ("Ninth", "1 3 5 7 9 7 5 3"),
        ],
    ),
    (
        "BASS",
        Law::Tones,
        &[
            ("Root", "1"),
            ("Octaves", "1 8"),
            ("Fifths", "1 1 5 1 1 1 5 8"),
            ("Pedal", "1 3 1 5 1 8 1 5"),
            ("Rolling", "1 1 8 1 1 8 1 8"),
            ("Walk", "1 3 5 6 8 6 5 3"),
            ("Under", "1 1 1 5- 1 1 7- 5-"),
            ("Acid", "1 1 8 1 3 1 7- 1 1 5 1 8 1 7- 1 3"),
        ],
    ),
    (
        "MELODY",
        Law::Steps,
        &[
            ("Scale Up", "1 2 3 4 5 6 7 8"),
            ("Scale Down", "8 7 6 5 4 3 2 1"),
            ("Thirds", "1 3 2 4 3 5 4 6"),
            ("Climb", "1 2 3 2 3 4 3 4 5 4 5 6"),
            ("Wave", "1 2 3 5 6 5 3 2"),
            ("Stairs", "1 1 1 1 3 3 3 3 4 4 4 4 5 5 5 5"),
            ("Answer", "1 1 3 5 4 4 3 2 1 1 3 5 8 8 7 5"),
            ("Hook", "5 5 3 1 3 3 1 7- 5 5 3 5 8 8 5 3"),
        ],
    ),
];

/// Les rythmes et les glisses : `x` allume.
const TRIGS: [(&str, &str); 12] = [
    ("All", "x"),
    ("Beats", "x..."),
    ("Offbeats", "..x."),
    ("Eighths", "x.x."),
    ("Gallop", "x.xx"),
    ("Dotted", "x..x..x..x..x..."),
    ("Tresillo", "x..x..x."),
    ("Cinquillo", "x.xx.xx."),
    ("Clave", "x..x..x...x.x..."),
    ("Push", "x..x.x..x.x..x.."),
    ("Break", "x.x...x..xx.x..."),
    ("Threes", "x.."),
];
const SLIDES: [(&str, &str); 8] = [
    ("None", "."),
    ("All", "x"),
    ("Every 2", ".x"),
    ("Every 4", "...x"),
    ("Every 8", ".......x"),
    ("Pairs", "xx.."),
    ("Threes", "..x"),
    ("Acid", "..x...x..x....x."),
];

/// Les voies qui se dessinent : leurs valeurs, repetees jusqu'au bout.
type Curve = (&'static str, &'static [i16]);

const OCTS: [Curve; 8] = [
    ("Flat", &[0]),
    ("Jump", &[0, 1]),
    ("Lift", &[0, 0, 0, 1]),
    ("Halves", &[0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1]),
    (
        "Climb",
        &[-1, -1, -1, -1, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2],
    ),
    ("Swing", &[0, 1, 0, -1]),
    ("Drop", &[-1, 0, 0, 0]),
    ("Threes", &[0, 0, 1]),
];
const VELS: [Curve; 8] = [
    ("Even", &[100]),
    ("Beats", &[127, 70, 90, 70]),
    ("Offbeats", &[80, 65, 125, 65]),
    ("Ghosts", &[115, 40, 85, 40]),
    ("Rise", &[45, 56, 68, 79, 91, 102, 114, 125]),
    ("Fall", &[125, 114, 102, 91, 79, 68, 56, 45]),
    (
        "Swell",
        &[
            45, 54, 64, 76, 88, 100, 112, 122, 127, 122, 112, 100, 88, 76, 64, 54,
        ],
    ),
    ("Threes", &[125, 70, 70]),
];
const GATES: [Curve; 8] = [
    ("Short", &[20]),
    ("Medium", &[50]),
    ("Long", &[95]),
    ("Long Short", &[90, 25]),
    ("Short Long", &[25, 90]),
    ("Beats", &[95, 30, 30, 30]),
    ("Open", &[15, 27, 39, 51, 63, 75, 87, 99]),
    ("Close", &[99, 87, 75, 63, 51, 39, 27, 15]),
];
const CHANCES: [Curve; 8] = [
    ("Always", &[100]),
    ("Often", &[75]),
    ("Half", &[50]),
    ("Beats", &[100, 50, 70, 50]),
    ("Offbeats", &[100, 40, 100, 40]),
    ("Fade In", &[20, 31, 43, 54, 66, 77, 89, 100]),
    ("Fade Out", &[100, 89, 77, 66, 54, 43, 31, 20]),
    (
        "Fill",
        &[
            100, 100, 100, 100, 100, 100, 100, 100, 100, 100, 100, 100, 40, 40, 40, 40,
        ],
    ),
];
/// MOD A, MOD B : en centiemes.
const MODS: [Curve; 8] = [
    ("Middle", &[50]),
    (
        "Rise",
        &[
            0, 7, 13, 20, 27, 33, 40, 47, 53, 60, 67, 73, 80, 87, 93, 100,
        ],
    ),
    (
        "Fall",
        &[
            100, 93, 87, 80, 73, 67, 60, 53, 47, 40, 33, 27, 20, 13, 7, 0,
        ],
    ),
    (
        "Hill",
        &[
            0, 13, 25, 38, 50, 63, 75, 88, 100, 88, 75, 63, 50, 38, 25, 13,
        ],
    ),
    (
        "Sine",
        &[50, 69, 85, 96, 100, 96, 85, 69, 50, 31, 15, 4, 0, 4, 15, 31],
    ),
    (
        "Square",
        &[
            100, 100, 100, 100, 100, 100, 100, 100, 0, 0, 0, 0, 0, 0, 0, 0,
        ],
    ),
    ("Pulse", &[100, 0, 0, 0]),
    ("Stairs", &[0, 33, 67, 100]),
];

/// La gamme ou PITCH se lit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scale {
    /// Les demi-tons de chaque degre au-dessus de la tonique.
    pub degs: Vec<i32>,
    /// Keys = Arp : un rang dans l'accord tenu.
    pub arp: bool,
}

/// Les demi-tons qui font chaque intervalle (1 a 7), le meilleur d'abord.
const ROLES: [&[i32]; 7] = [
    &[0],
    &[2, 1, 3],
    &[4, 3, 5],
    &[5, 6, 4],
    &[7, 8, 6],
    &[9, 8, 10],
    &[10, 11, 9],
];

impl Scale {
    fn n(&self) -> i32 {
        self.degs.len().max(1) as i32
    }

    /// Dans la course de PITCH : trop haut ou trop bas, l'octave d'a cote.
    fn fold(&self, mut d: i32) -> i32 {
        let n = self.n();
        while d > HIGH {
            d -= n;
        }
        while d < LOW {
            d += n;
        }
        d.min(HIGH)
    }

    /// L'intervalle `i` (0 : la tonique, 2 : la tierce, 7 : l'octave) comme
    /// note d'accord.
    fn tone(&self, i: i32) -> i32 {
        let (oct, k) = (i.div_euclid(7), i.rem_euclid(7) as usize);
        if self.arp {
            // 1 3 5, puis l'accord recommence ; une septieme est la quatrieme
            // note, une neuvieme la suivante.
            return (3 * oct + [0, 1, 1, 2, 2, 2, 3][k]).clamp(LOW, HIGH);
        }
        if self.n() == 7 {
            return self.fold(i);
        }
        let at = |s: &i32| self.degs.iter().position(|x| x == s).map(|p| p as i32);
        let d = ROLES[k].iter().find_map(at).unwrap_or_else(|| {
            // Une gamme presque vide : le degre le plus proche, l'octave
            // comprise.
            let s = ROLES[k][0];
            (0..=self.n())
                .min_by_key(|p| {
                    let at = self.degs.get(*p as usize).copied().unwrap_or(12);
                    (at - s).abs()
                })
                .unwrap_or(0)
        });
        self.fold(oct * self.n() + d)
    }

    /// L'intervalle `i` comme pas dans la gamme. Sous cinq notes, un pas
    /// saute trop loin : une note d'accord.
    fn step(&self, i: i32) -> i32 {
        if self.arp {
            return i.clamp(LOW, HIGH);
        }
        if self.n() < 5 {
            return self.tone(i);
        }
        self.fold(i)
    }
}

/// Un motif, pret a poser.
#[derive(Clone, Debug, PartialEq)]
pub struct Motif {
    pub name: &'static str,
    /// Sa famille (vide : la voie n'en a qu'une).
    pub group: &'static str,
    /// Les seize pas, en unites du sequenceur.
    pub vals: [f64; STEPS],
    /// La longueur de la voie.
    pub len: u8,
    /// Au bout de combien de pas il recommence.
    pub cycle: u8,
}

/// Un cycle repete sur les seize pas, et la longueur qui ne le coupe pas.
fn fill(name: &'static str, group: &'static str, cycle: &[f64]) -> Motif {
    let n = cycle.len().clamp(1, STEPS);
    let mut vals = [0.0; STEPS];
    for (k, v) in vals.iter_mut().enumerate() {
        *v = cycle.get(k % n).copied().unwrap_or(0.0);
    }
    Motif {
        name,
        group,
        vals,
        len: (STEPS / n * n) as u8,
        cycle: n as u8,
    }
}

/// `10` : l'intervalle 9 ; `5-` : la quinte de l'octave dessous.
fn interval(s: &str) -> i32 {
    let (s, down) = match s.strip_suffix('-') {
        Some(s) => (s, 7),
        None => (s, 0),
    };
    s.parse::<i32>().unwrap_or(1) - 1 - down
}

fn marks(list: &'static [(&'static str, &'static str)]) -> Vec<Motif> {
    list.iter()
        .map(|(name, s)| {
            let c: Vec<f64> = s.bytes().map(|b| f64::from(u8::from(b == b'x'))).collect();
            fill(name, "", &c)
        })
        .collect()
}

fn curves(list: &'static [Curve], unit: f64) -> Vec<Motif> {
    list.iter()
        .map(|(name, v)| {
            let c: Vec<f64> = v.iter().map(|x| f64::from(*x) / unit).collect();
            fill(name, "", &c)
        })
        .collect()
}

/// Les motifs d'une voie, dans la gamme courante.
pub fn motifs(lane: usize, scale: &Scale) -> Vec<Motif> {
    match lane {
        TRIG => marks(&TRIGS),
        PITCH => PITCHES
            .iter()
            .flat_map(|(group, law, list)| {
                list.iter().map(move |(name, s)| {
                    let c: Vec<f64> = s
                        .split(' ')
                        .map(interval)
                        .map(|i| match law {
                            Law::Tones => scale.tone(i),
                            Law::Steps => scale.step(i),
                        })
                        .map(f64::from)
                        .collect();
                    fill(name, group, &c)
                })
            })
            .collect(),
        OCT => curves(&OCTS, 1.0),
        VEL => curves(&VELS, 1.0),
        GATE => curves(&GATES, 1.0),
        CHANCE => curves(&CHANCES, 1.0),
        SLIDE => marks(&SLIDES),
        _ => curves(&MODS, 100.0),
    }
}

impl Motif {
    /// La voie joue-t-elle ce motif (les pas de sa longueur) ?
    pub fn is(&self, vals: &[f64], len: u8) -> bool {
        len == self.len
            && vals.len() >= len as usize
            && self.vals[..len as usize]
                .iter()
                .zip(vals)
                .all(|(a, b)| (a - b).abs() < 1e-3)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sc(degs: &[i32]) -> Scale {
        Scale {
            degs: degs.to_vec(),
            arp: false,
        }
    }

    const MINOR: [i32; 7] = [0, 2, 3, 5, 7, 8, 10];

    fn semis(s: &Scale, d: f64) -> i32 {
        let (d, n) = (d as i32, s.degs.len() as i32);
        d.div_euclid(n) * 12 + s.degs[d.rem_euclid(n) as usize]
    }

    fn find(lane: usize, s: &Scale, name: &str) -> Motif {
        let l = motifs(lane, s);
        l.into_iter().find(|m| m.name == name).unwrap()
    }

    fn notes(s: &Scale, name: &str, n: usize) -> Vec<i32> {
        let m = find(PITCH, s, name);
        m.vals[..n].iter().map(|d| semis(s, *d)).collect()
    }

    #[test]
    fn an_arpeggio_plays_the_chord_of_the_scale() {
        assert_eq!(notes(&sc(&MINOR), "Up", 4), [0, 3, 7, 12]);
        assert_eq!(notes(&sc(&[0, 2, 4, 5, 7, 9, 11]), "Up", 4), [0, 4, 7, 12]);
        // Les pentatoniques, le blues, la chromatique : les memes notes.
        assert_eq!(notes(&sc(&[0, 3, 5, 7, 10]), "Up", 4), [0, 3, 7, 12]);
        assert_eq!(notes(&sc(&[0, 2, 4, 7, 9]), "Up", 4), [0, 4, 7, 12]);
        assert_eq!(notes(&sc(&[0, 3, 5, 6, 7, 10]), "Up", 4), [0, 3, 7, 12]);
        let chroma: Vec<i32> = (0..12).collect();
        assert_eq!(notes(&sc(&chroma), "Up", 4), [0, 4, 7, 12]);
        assert_eq!(notes(&sc(&MINOR), "Seventh", 4), [0, 3, 7, 10]);
        assert_eq!(notes(&sc(&MINOR), "Under", 8), [0, 0, 0, -5, 0, 0, -2, -5]);
    }

    #[test]
    fn a_held_chord_is_climbed_by_its_ranks() {
        let s = Scale {
            degs: MINOR.to_vec(),
            arp: true,
        };
        let v = |name| find(PITCH, &s, name).vals[..6].to_vec();
        assert_eq!(v("2 Oct Up"), [0.0, 1.0, 2.0, 3.0, 4.0, 5.0]);
        assert_eq!(v("Seventh")[..4], [0.0, 1.0, 2.0, 3.0]);
    }

    /// Un cycle n'est jamais coupe, et les pas de trop portent sa suite.
    #[test]
    fn a_motif_never_limps() {
        let len = |name| find(PITCH, &sc(&MINOR), name).len;
        assert_eq!((len("Up"), len("Triad"), len("Up Down")), (16, 15, 12));
        let m = find(PITCH, &sc(&MINOR), "Up Down");
        assert_eq!(m.vals[12..], m.vals[..4]);
        assert_eq!(find(TRIG, &sc(&MINOR), "Threes").len, 15);
    }

    /// Partout : dans la course de sa voie, des noms et des motifs tous
    /// differents, quelle que soit la gamme.
    #[test]
    fn every_motif_fits_its_lane() {
        let range = [
            (0.0, 1.0),
            (-7.0, 14.0),
            (-2.0, 2.0),
            (1.0, 127.0),
            (1.0, 100.0),
            (0.0, 100.0),
            (0.0, 1.0),
            (0.0, 1.0),
            (0.0, 1.0),
        ];
        let masks = [
            4095, 2741, 1453, 1709, 1451, 2773, 1717, 1387, 2477, 2733, 661, 1193, 1257, 1365, 129,
            1,
        ];
        for mask in masks {
            let degs: Vec<i32> = (0..12).filter(|k| mask >> k & 1 != 0).collect();
            for arp in [false, true] {
                let s = Scale {
                    degs: degs.clone(),
                    arp,
                };
                for (lane, (lo, hi)) in range.iter().enumerate() {
                    let l = motifs(lane, &s);
                    assert!(l.len() >= 8 && l.len() % 4 == 0, "{lane}");
                    for (i, m) in l.iter().enumerate() {
                        assert!(
                            m.vals.iter().all(|v| (lo..=hi).contains(&v)),
                            "{lane} {} {degs:?}",
                            m.name
                        );
                        assert!((1..=16).contains(&m.len) && m.is(&m.vals, m.len));
                        for o in &l[..i] {
                            assert_ne!((o.group, o.name), (m.group, m.name));
                            // (Sous cinq notes par octave, plus assez de
                            // notes ; en chromatique, la course de PITCH ne
                            // fait qu'une octave : des motifs s'y
                            // rejoignent.)
                            let few = lane == PITCH && (!(5..=7).contains(&degs.len()) || arp);
                            assert!(
                                few || !m.is(&o.vals, o.len),
                                "{lane} {} = {} {degs:?}",
                                m.name,
                                o.name
                            );
                        }
                    }
                }
            }
        }
    }
}
