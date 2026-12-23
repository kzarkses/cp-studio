//! Une melodie harmonisee sous six humeurs : pour chaque humeur, le meilleur
//! chemin d'accords (Viterbi) entre ce que les notes demandent (une note de
//! l'accord, une couleur, ou ce qui frotte), ce que l'humeur aime (ses
//! qualites, sa tonalite) et la facon dont les accords s'enchainent.

use std::collections::HashMap;

use crate::brain::{home_of, readings};
use crate::theory::{Chord, Fam, Func, Key, Q, m12};

/// Une humeur.
#[derive(Debug)]
pub struct Mood {
    pub id: &'static str,
    pub name: &'static str,
    pub tip: &'static str,
    /// Sa tonalite : 0 la majeure de la melodie, 1 sa relative mineure, -1
    /// celle entendue.
    pub km: i8,
    /// Combien elle tient a sa tonalite (0..1).
    pub lam: f64,
    /// Combien elle aime les couleurs (9, 11, 13) sous la melodie.
    pub tens: f64,
    /// Le prix de finir, et de commencer, sur la tonique.
    pub end: f64,
    pub start: f64,
    /// Ses qualites et leur poids (dans l'ordre ou la maquette les
    /// parcourait : les egalites se departagent pareil).
    pub pal: &'static [(Q, f64)],
    /// Le prix de chaque mouvement de fondamentale (0..11 demi-tons).
    pub rmt: [f64; 12],
}

pub static MOODS: [Mood; 6] = [
    Mood {
        id: "bright",
        name: "Bright",
        tip: "Inside the key, open and sunny",
        km: 0,
        lam: 0.9,
        tens: 0.3,
        end: 0.5,
        start: 0.25,
        pal: &[
            (Q::Six, 0.75),
            (Q::Dom7, 0.75),
            (Q::Dom9, 0.45),
            (Q::Maj7, 0.9),
            (Q::Maj9, 0.6),
            (Q::Add9, 0.7),
            (Q::M7, 0.9),
            (Q::Sus7, 0.45),
            (Q::Hdim, 0.4),
            (Q::Maj, 0.45),
            (Q::Min, 0.35),
        ],
        rmt: [
            0.1, 0.15, 0.5, 0.45, 0.35, 0.8, 0.05, 0.5, 0.2, 0.55, 0.4, 0.3,
        ],
    },
    Mood {
        id: "jazz",
        name: "Jazz",
        tip: "ii–V, substitutions, altered dominants",
        km: 0,
        lam: 0.55,
        tens: 0.7,
        end: 0.45,
        start: 0.0,
        pal: &[
            (Q::Six, 0.6),
            (Q::Dom7, 0.8),
            (Q::Dom9, 0.6),
            (Q::Dom13, 0.8),
            (Q::SixNine, 0.6),
            (Q::Maj7, 1.0),
            (Q::M7, 1.0),
            (Q::Dom7b9, 0.75),
            (Q::Alt, 0.65),
            (Q::Dom7s11, 0.6),
            (Q::Hdim, 0.8),
            (Q::Dim7, 0.5),
            (Q::M6, 0.6),
        ],
        rmt: [
            0.05, 0.3, 0.4, 0.4, 0.35, 1.0, 0.35, 0.35, 0.35, 0.45, 0.35, 0.65,
        ],
    },
    Mood {
        id: "dreamy",
        name: "Dreamy",
        tip: "Lydian colours, chords a third away, floating",
        km: 0,
        lam: 0.3,
        tens: 1.0,
        end: 0.15,
        start: 0.0,
        pal: &[
            (Q::SixNine, 0.8),
            (Q::Maj7s11, 1.0),
            (Q::Maj9, 1.0),
            (Q::Add9, 0.75),
            (Q::M9, 0.9),
            (Q::Sus9, 0.8),
            (Q::M11, 0.7),
            (Q::Maj7, 0.6),
        ],
        rmt: [
            0.1, 0.3, 0.6, 0.6, 0.7, 0.45, 0.2, 0.45, 0.75, 0.6, 0.65, 0.35,
        ],
    },
    Mood {
        id: "melancholy",
        name: "Melancholy",
        tip: "The relative minor, borrowed chords",
        km: 1,
        lam: 0.6,
        tens: 0.55,
        end: 0.5,
        start: 0.2,
        pal: &[
            (Q::M9, 1.0),
            (Q::M7, 0.9),
            (Q::M6, 0.8),
            (Q::MMaj7, 0.6),
            (Q::Maj7, 0.85),
            (Q::Dom7b9, 0.8),
            (Q::Hdim, 0.85),
            (Q::Sus7, 0.5),
            (Q::Maj9, 0.6),
            (Q::Min, 0.4),
        ],
        rmt: [
            0.1, 0.35, 0.4, 0.45, 0.4, 0.85, 0.15, 0.4, 0.6, 0.55, 0.6, 0.45,
        ],
    },
    Mood {
        id: "soul",
        name: "Soul",
        tip: "Sus chords and ninths: pop-jazz for a singer",
        km: 0,
        lam: 0.55,
        tens: 0.8,
        end: 0.3,
        start: 0.0,
        pal: &[
            (Q::Dom9, 0.75),
            (Q::Dom13, 0.7),
            (Q::Sus9, 1.25),
            (Q::M9, 1.0),
            (Q::Maj9, 0.9),
            (Q::Add9, 0.85),
            (Q::M11, 0.9),
            (Q::Maj7, 0.7),
            (Q::M7, 0.7),
        ],
        rmt: [0.1, 0.3, 0.65, 0.5, 0.4, 0.7, 0.1, 0.5, 0.45, 0.5, 0.6, 0.4],
    },
    Mood {
        id: "film",
        name: "Film",
        tip: "Plain triads sliding by thirds",
        km: -1,
        lam: 0.25,
        tens: 0.6,
        end: 0.2,
        start: 0.0,
        pal: &[
            (Q::Maj, 0.9),
            (Q::Min, 0.9),
            (Q::MMaj7, 0.8),
            (Q::Maj7s11, 0.7),
            (Q::Add9, 0.8),
            (Q::M9, 0.6),
            (Q::Dim7, 0.3),
            (Q::Maj7, 0.5),
        ],
        rmt: [
            0.1, 0.4, 0.4, 0.7, 0.8, 0.4, 0.4, 0.35, 0.85, 0.7, 0.45, 0.4,
        ],
    },
];

impl Mood {
    pub fn by_id(id: &str) -> Option<usize> {
        MOODS.iter().position(|m| m.id == id)
    }

    fn pal_w(&self, q: Q) -> Option<f64> {
        self.pal.iter().find(|p| p.0 == q).map(|p| p.1)
    }
}

/// Une note de la melodie : sa hauteur MIDI, son debut et sa duree (temps).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MelNote {
    pub p: u8,
    pub s: f64,
    pub d: f64,
}

/// Ce que la melodie pese dans une case d'accord : (hauteur, poids).
#[derive(Clone, Debug, PartialEq)]
pub struct Slot {
    pub s: f64,
    pub e: f64,
    pub ns: Vec<(u8, f64)>,
}

/// Un accord candidat sous une case.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cand {
    pub chord: Chord,
    /// Ce que les notes en pensent (-1..1).
    pub fit: f64,
    /// Son prix seul (les notes et l'humeur).
    pub ns: f64,
    pub tk: Key,
    pub func: Func,
}

impl Cand {
    pub fn tension(&self) -> f64 {
        self.func.tension()
    }
}

/// Le chemin d'une humeur.
#[derive(Clone, Debug)]
pub struct Route {
    pub mood: usize,
    pub key: Key,
    pub chords: Vec<Cand>,
    /// Les meilleurs candidats de chaque case (pour en choisir un autre).
    pub cands: Vec<Vec<Cand>>,
}

/// Une melodie harmonisee.
#[derive(Clone, Debug)]
pub struct Harmony {
    pub notes: Vec<MelNote>,
    /// Sa longueur, en temps (des mesures de 4 entieres).
    pub total: f64,
    pub slots: Vec<Slot>,
    /// La tonalite entendue.
    pub det: Key,
    /// La tonique de sa majeure (la relative si elle est mineure).
    pub ref_t: u8,
    /// Une route par humeur, dans l'ordre de [`MOODS`].
    pub routes: Vec<Route>,
}

const KK: [[f64; 12]; 2] = [
    [
        6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88,
    ],
    [
        6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17,
    ],
];

fn corr(x: &[f64; 12], y: &[f64; 12]) -> f64 {
    let mx = x.iter().sum::<f64>() / 12.0;
    let my = y.iter().sum::<f64>() / 12.0;
    let (mut s, mut sx, mut sy) = (0.0, 0.0, 0.0);
    for i in 0..12 {
        s += (x[i] - mx) * (y[i] - my);
        sx += (x[i] - mx).powi(2);
        sy += (y[i] - my).powi(2);
    }
    let den = sx * sy;
    s / if den == 0.0 { 1.0 } else { den }.sqrt()
}

/// La tonalite d'une melodie (Krumhansl-Kessler, ponderee par les durees).
pub fn mel_key(notes: &[MelNote]) -> Key {
    let mut h = [0.0f64; 12];
    for n in notes {
        h[(n.p % 12) as usize] += n.d;
    }
    let mut best: Option<(Key, f64)> = None;
    for minor in [false, true] {
        for t in 0..12u8 {
            let mut x = [0.0; 12];
            for (i, v) in x.iter_mut().enumerate() {
                *v = h[((t as usize) + i) % 12];
            }
            let r = corr(&x, &KK[minor as usize]);
            if best.is_none_or(|b| r > b.1) {
                best = Some((Key::new(t, minor), r));
            }
        }
    }
    best.map_or(Key::C, |b| b.0)
}

/// Ce qu'une note (a `i` demi-tons de la fondamentale) est sur l'accord :
/// 1 une note de l'accord, ~0.4..0.9 une couleur (plus si l'humeur les
/// aime), -0.4 etrangere, -1 elle frotte.
pub fn note_class(q: Q, i: u8, tens: f64) -> f64 {
    let i = i % 12;
    if q.pcs().contains(&i) {
        return 1.0;
    }
    let f = q.fam();
    let (t, a): (&[u8], &[u8]) = match f {
        Fam::Maj => (&[2, 9, 6], &[5, 1, 10, 3, 8]),
        Fam::Min | Fam::MinT => (&[2, 5, 9], &[1, 4, 6, 8, 11]),
        Fam::Dom => (&[2, 9, 1, 3, 6, 8], &[5, 11]),
        Fam::Sus => (&[2, 9], &[4, 11, 3, 1]),
        Fam::Hdim => (&[2, 5, 8], &[1, 4, 7, 11]),
        Fam::Dim => (&[2, 5, 8, 11], &[1, 4, 7, 10]),
    };
    if t.contains(&i) {
        let mut v = 0.35 + 0.55 * tens;
        if f == Fam::Maj && i == 6 && tens < 0.8 {
            v -= 0.5;
        }
        if f == Fam::Dom && matches!(i, 1 | 3 | 8) && tens < 0.6 {
            v -= 0.35;
        }
        return v;
    }
    if a.contains(&i) { -1.0 } else { -0.4 }
}

/// Le role d'un accord dans une tonalite (son poids de lecture, 0 : aucun)
/// et son ecriture.
fn key_role(c: Chord, key: Key, memo: &mut HashMap<(u8, Q, Key), (f64, bool)>) -> (f64, bool) {
    *memo.entry((c.root, c.q, key)).or_insert_with(|| {
        let mut best = 0.0;
        let mut sharp = key.sharp();
        for x in readings(&c) {
            if x.key != key {
                continue;
            }
            if x.w > best {
                best = x.w;
                sharp = match x.role.sp {
                    crate::brain::Sp::Sharp => true,
                    crate::brain::Sp::Flat => false,
                    crate::brain::Sp::Key => key.sharp(),
                };
            }
        }
        (best, sharp)
    })
}

struct Scorer {
    memo: HashMap<(u8, Q, Key), (f64, bool)>,
}

impl Scorer {
    fn cand(&mut self, root: u8, q: Q, slot: &Slot, mood: &Mood, key: Key) -> Cand {
        let (kw, sharp) = key_role(Chord::new(root, q, false), key, &mut self.memo);
        let pq = mood.pal_w(q).unwrap_or(0.3);
        let mut pr = pq * (mood.lam * kw + (1.0 - mood.lam) * 0.5)
            - if kw != 0.0 { 0.0 } else { mood.lam * 0.4 };
        if mood.id == "film"
            && matches!(q, Q::Maj | Q::Min)
            && matches!(m12(i32::from(root) - i32::from(key.t)), 3 | 4 | 8 | 9)
        {
            pr += 0.2;
        }
        let fit = if slot.ns.is_empty() {
            0.3
        } else {
            let (mut s, mut w) = (0.0, 0.0);
            for &(p, nw) in &slot.ns {
                s += nw * note_class(q, m12(i32::from(p) - i32::from(root)), mood.tens);
                w += nw;
            }
            s / w
        };
        Cand {
            chord: Chord::new(root, q, sharp),
            fit,
            ns: 1.5 * fit + 0.9 * pr,
            tk: Key::major(root),
            func: Func::T,
        }
    }

    fn with_home(c: &mut Cand, key: Key) {
        let h = home_of(&c.chord, key);
        c.tk = h.tk;
        c.func = h.func;
    }

    /// Les 16 meilleurs candidats d'une case.
    fn cands(&mut self, slot: &Slot, mood: &Mood, key: Key) -> Vec<Cand> {
        let mut out = Vec::with_capacity(12 * mood.pal.len());
        for r in 0..12u8 {
            for &(q, _) in mood.pal {
                out.push(self.cand(r, q, slot, mood, key));
            }
        }
        out.sort_by(|a, b| b.ns.total_cmp(&a.ns));
        out.truncate(16);
        for c in &mut out {
            Self::with_home(c, key);
        }
        out
    }
}

/// Le prix d'enchainer `a` puis `b` dans une humeur.
fn trans(a: &Chord, b: &Chord, mood: &Mood) -> f64 {
    if a.same(b) {
        return -0.35;
    }
    let d = m12(i32::from(b.root) - i32::from(a.root));
    let (fa, fb) = (a.fam(), b.fam());
    let mut s = mood.rmt[d as usize];
    if fa == Fam::Dom {
        if d == 5 || d == 11 {
            s += 0.32;
        } else if mood.id != "film" && mood.id != "dreamy" {
            s -= 0.25;
        }
    }
    if fa == Fam::Min && fb == Fam::Dom && d == 5 {
        s += if mood.id == "jazz" { 0.5 } else { 0.35 };
    }
    if fa == Fam::Hdim && fb == Fam::Dom && d == 5 {
        s += 0.5;
    }
    if fa == Fam::Dim && d == 1 {
        s += 0.45;
    }
    if fa == Fam::Sus && fb != Fam::Sus && (d == 0 || d == 5) {
        s += 0.25;
    }
    s
}

fn is_tonic(c: &Chord, k: Key) -> bool {
    c.root == k.t
        && if k.minor {
            c.fam().base() == Fam::Min
        } else {
            c.fam() == Fam::Maj
        }
}

/// Un accord impose par Cedric : (humeur, case, accord).
pub type Pin = (usize, usize, Chord);

/// Harmonise une melodie (hauteur ou silence, duree en temps), une case
/// d'accord tous les `rhythm` temps. `None` sans aucune note.
pub fn harmonize(mel: &[(Option<u8>, f64)], rhythm: f64, pins: &[Pin]) -> Option<Harmony> {
    harmonize_in(mel, rhythm, pins, None)
}

/// [`harmonize`] dans une tonalite connue (le sequenceur a la sienne) ;
/// `None` : celle qu'on entend.
pub fn harmonize_in(
    mel: &[(Option<u8>, f64)],
    rhythm: f64,
    pins: &[Pin],
    home: Option<Key>,
) -> Option<Harmony> {
    let rhythm = if rhythm > 0.0 { rhythm } else { 4.0 };
    let mut notes = Vec::new();
    let mut t = 0.0;
    for &(p, d) in mel {
        if let Some(p) = p {
            notes.push(MelNote { p, s: t, d });
        }
        t += d;
    }
    if notes.is_empty() {
        return None;
    }
    let total = ((t / 4.0).ceil() * 4.0).max(4.0);
    let mut slots = Vec::new();
    let mut s = 0.0;
    while s < total {
        let e = s + rhythm;
        let mut ns = Vec::new();
        for n in &notes {
            let ov = e.min(n.s + n.d) - s.max(n.s);
            if ov > 1e-6 {
                let mut w = ov;
                if (n.s - s).abs() < 1e-6 {
                    w *= 1.8;
                } else if (n.s - n.s.round()).abs() < 1e-6 {
                    w *= 1.2;
                }
                ns.push((n.p, w));
            }
        }
        slots.push(Slot { s, e, ns });
        s += rhythm;
    }
    let det = home.unwrap_or_else(|| mel_key(&notes));
    let ref_t = if det.minor { (det.t + 3) % 12 } else { det.t };
    let mut sc = Scorer {
        memo: HashMap::new(),
    };
    let mut used: Vec<HashMap<(u8, Q), u32>> = vec![HashMap::new(); slots.len()];
    let mut routes = Vec::new();
    for (mi, mood) in MOODS.iter().enumerate() {
        let key = match mood.km {
            0 => Key::major(ref_t),
            1 => Key::new((ref_t + 9) % 12, true),
            _ => det,
        };
        let mut all: Vec<Vec<Cand>> = Vec::with_capacity(slots.len());
        let mut cs: Vec<Vec<Cand>> = Vec::with_capacity(slots.len());
        for (i, slot) in slots.iter().enumerate() {
            let a = sc.cands(slot, mood, key);
            let pin = pins.iter().find(|p| p.0 == mi && p.1 == i).map(|p| p.2);
            let v = match pin {
                None => a.clone(),
                Some(pc) => {
                    let c = a
                        .iter()
                        .find(|x| x.chord.same(&pc))
                        .copied()
                        .unwrap_or_else(|| {
                            let mut c = sc.cand(pc.root, pc.q, slot, mood, key);
                            Scorer::with_home(&mut c, key);
                            c
                        });
                    vec![c]
                }
            };
            all.push(a);
            cs.push(v);
        }
        let n = cs.len();
        let mut dp: Vec<Vec<f64>> = Vec::with_capacity(n);
        let mut bp: Vec<Vec<usize>> = Vec::with_capacity(n);
        for i in 0..n {
            let mut di = Vec::with_capacity(cs[i].len());
            let mut bi = Vec::with_capacity(cs[i].len());
            for c in &cs[i] {
                let ns =
                    c.ns - 0.12 * f64::from(*used[i].get(&(c.chord.root, c.chord.q)).unwrap_or(&0));
                if i == 0 {
                    di.push(
                        ns + if is_tonic(&c.chord, key) {
                            mood.start
                        } else {
                            0.0
                        },
                    );
                    bi.push(usize::MAX);
                    continue;
                }
                let mut best = -1e9;
                let mut bj = 0;
                for (k, p) in cs[i - 1].iter().enumerate() {
                    let mut v = dp[i - 1][k] + 0.8 * trans(&p.chord, &c.chord, mood);
                    if i > 1 {
                        let pp = &cs[i - 2][bp[i - 1][k]];
                        if pp.chord.same(&c.chord) {
                            v -= 0.5;
                        }
                    }
                    if v > best {
                        best = v;
                        bj = k;
                    }
                }
                di.push(
                    best + ns
                        + if i == n - 1 && is_tonic(&c.chord, key) {
                            mood.end
                        } else {
                            0.0
                        },
                );
                bi.push(bj);
            }
            dp.push(di);
            bp.push(bi);
        }
        let mut j = 0;
        for (k, &v) in dp[n - 1].iter().enumerate() {
            if v > dp[n - 1][j] {
                j = k;
            }
        }
        let mut chords = vec![cs[0][0]; n];
        for i in (0..n).rev() {
            chords[i] = cs[i][j];
            if i > 0 {
                j = bp[i][j];
            }
        }
        for (i, c) in chords.iter().enumerate() {
            *used[i].entry((c.chord.root, c.chord.q)).or_insert(0) += 1;
        }
        routes.push(Route {
            mood: mi,
            key,
            chords,
            cands: all,
        });
    }
    Some(Harmony {
        notes,
        total,
        slots,
        det,
        ref_t,
        routes,
    })
}
