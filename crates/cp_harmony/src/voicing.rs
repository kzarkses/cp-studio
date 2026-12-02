//! Les doigtes de guitare (accord standard) : des formes de jazz sur quatre
//! cordes voisines (drop 2, drop 3), des shells sur trois, des neuviemes sur
//! cinq, et les accords ouverts. Le choix se fait pres de la position
//! d'avant : peu de doigts bougent.

use std::cell::RefCell;
use std::collections::HashMap;

use crate::theory::{Chord, Fam, Q};

/// L'accord standard, de la grave (6e corde) a l'aigue.
pub const TUNING: [u8; 6] = [40, 45, 50, 55, 59, 64];

/// Un doigte : la frette de chaque corde (6e corde d'abord ; -1 : muette).
#[derive(Clone, Debug, PartialEq)]
pub struct Voicing {
    pub frets: [i8; 6],
    /// Les notes jouees, de la grave a l'aigue.
    pub pitches: Vec<u8>,
    /// La frette moyenne des doigts poses.
    pub avg: f64,
    /// Ce qu'il coute seul (ecart, hauteur, doublures, cordes a vide).
    pub cost: f64,
}

impl Voicing {
    /// « x3545x ».
    pub fn text(&self) -> String {
        self.frets
            .iter()
            .map(|&f| {
                if f < 0 {
                    "x".to_string()
                } else if f > 9 {
                    format!("({f})")
                } else {
                    f.to_string()
                }
            })
            .collect()
    }

    pub fn from_frets(frets: [i8; 6]) -> Voicing {
        let pitches = frets
            .iter()
            .zip(TUNING)
            .filter(|(f, _)| **f >= 0)
            .map(|(&f, t)| t + f as u8)
            .collect();
        let fr: Vec<f64> = frets
            .iter()
            .filter(|&&f| f > 0)
            .map(|&f| f64::from(f))
            .collect();
        let avg = if fr.is_empty() {
            0.0
        } else {
            fr.iter().sum::<f64>() / fr.len() as f64
        };
        Voicing {
            frets,
            pitches,
            avg,
            cost: 0.0,
        }
    }
}

/// Des cordes voisines, et si la grave doit etre la fondamentale.
struct Set {
    strings: &'static [usize],
    root: bool,
    shell: bool,
    open: bool,
}

const SETS: [Set; 8] = [
    Set {
        strings: &[0, 2, 3, 4],
        root: true,
        shell: false,
        open: false,
    },
    Set {
        strings: &[1, 2, 3, 4],
        root: true,
        shell: false,
        open: false,
    },
    Set {
        strings: &[1, 3, 4, 5],
        root: true,
        shell: false,
        open: false,
    },
    Set {
        strings: &[2, 3, 4, 5],
        root: false,
        shell: false,
        open: false,
    },
    Set {
        strings: &[0, 2, 3],
        root: true,
        shell: true,
        open: false,
    },
    Set {
        strings: &[1, 2, 3],
        root: true,
        shell: true,
        open: false,
    },
    Set {
        strings: &[1, 2, 3, 4, 5],
        root: true,
        shell: false,
        open: false,
    },
    Set {
        strings: &[0, 1, 2, 3, 4, 5],
        root: true,
        shell: false,
        open: true,
    },
];

thread_local! {
    static CACHE: RefCell<HashMap<(u8, Q), Vec<Voicing>>> = RefCell::new(HashMap::new());
}

/// Les 40 meilleurs doigtes d'un accord, chacun seul (sans position
/// d'avant). Gardes en cache : la meme recherche ne se refait pas.
pub fn raw(c: &Chord) -> Vec<Voicing> {
    let k = (c.root, c.q);
    if let Some(v) = CACHE.with(|m| m.borrow().get(&k).cloned()) {
        return v;
    }
    let v = search(c);
    CACHE.with(|m| m.borrow_mut().insert(k, v.clone()));
    v
}

fn search(c: &Chord) -> Vec<Voicing> {
    let info = c.q.info();
    let pcs: Vec<u8> = c.pcs().collect();
    let has = |p: u8| pcs.contains(&(p % 12));
    let req: Vec<u8> = info.req.iter().map(|&i| (c.root + i) % 12).collect();
    let any: Vec<u8> = info.any.iter().map(|&i| (c.root + i) % 12).collect();
    let mut res: Vec<Voicing> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for set in &SETS {
        let n = set.strings.len();
        if set.shell && info.req.len() > 2 {
            continue;
        }
        let maxf = if set.open { 3 } else { 14 };
        let opts: Vec<Vec<u8>> = set
            .strings
            .iter()
            .map(|&st| (0..=maxf).filter(|&f| has(TUNING[st] + f)).collect())
            .collect();
        let mut cur = vec![0u8; n];
        let mut eval = |cur: &[u8]| {
            let p: Vec<u8> = set
                .strings
                .iter()
                .zip(cur)
                .map(|(&st, &f)| TUNING[st] + f)
                .collect();
            if p.windows(2).any(|w| w[1] <= w[0]) {
                return;
            }
            if set.root && info.fam != Fam::Dim && p[0] % 12 != c.root {
                return;
            }
            let zeros = cur.iter().filter(|&&f| f == 0).count();
            if set.open && zeros < 2 {
                return;
            }
            let fr: Vec<u8> = cur.iter().copied().filter(|&f| f > 0).collect();
            let hi = fr.iter().copied().max().unwrap_or(0);
            let lo = fr.iter().copied().min().unwrap_or(0);
            if zeros > 0 && hi > 4 {
                return;
            }
            let mut pres: Vec<u8> = p.iter().map(|x| x % 12).collect();
            pres.sort_unstable();
            pres.dedup();
            let present = |x: &u8| pres.contains(x);
            if set.shell {
                if !present(&c.root) || !req.iter().take(2).all(present) {
                    return;
                }
            } else if !req.iter().all(present) || (!any.is_empty() && !any.iter().any(present)) {
                return;
            }
            let dup = n - pres.len();
            let max_dup = n.saturating_sub(info.iv.len()) + usize::from(n >= 5);
            if dup > max_dup {
                return;
            }
            let avg = if fr.is_empty() {
                0.0
            } else {
                fr.iter().map(|&f| f64::from(f)).sum::<f64>() / fr.len() as f64
            };
            let mut frets = [-1i8; 6];
            for (&st, &f) in set.strings.iter().zip(cur) {
                frets[st] = f as i8;
            }
            if !seen.insert(frets) {
                return;
            }
            let opens = if set.open { 0 } else { zeros };
            let cost = f64::from(hi - lo) * 0.45
                + (avg - 9.0).max(0.0) * 0.15
                + dup as f64 * 0.9
                + if set.shell { 0.6 } else { 0.0 }
                + if n == 5 { 0.25 } else { 0.0 }
                + if n == 6 { 0.5 } else { 0.0 }
                + if set.root { 0.0 } else { 0.4 }
                + opens as f64 * 0.45;
            res.push(Voicing {
                frets,
                pitches: p,
                avg,
                cost,
            });
        };
        rec(0, n, &opts, &mut cur, &mut eval);
    }
    res.sort_by(|a, b| a.cost.total_cmp(&b.cost));
    res.truncate(40);
    res
}

/// Toutes les combinaisons de frettes, les doigts poses dans 4 frettes.
fn rec(k: usize, n: usize, opts: &[Vec<u8>], cur: &mut [u8], eval: &mut impl FnMut(&[u8])) {
    if k == n {
        eval(cur);
        return;
    }
    for &f in &opts[k] {
        cur[k] = f;
        let mut lo = 99u8;
        let mut hi = 0u8;
        let mut any = false;
        for &x in &cur[..=k] {
            if x > 0 {
                lo = lo.min(x);
                hi = hi.max(x);
                any = true;
            }
        }
        if any && hi - lo > 3 {
            continue;
        }
        rec(k + 1, n, opts, cur, eval);
    }
}

/// L'ecart de deux doigtes : les voix alignees par le haut.
pub fn voice_distance(a: &[u8], b: &[u8]) -> f64 {
    let n = a.len().min(b.len());
    let mut s = 0.0;
    for i in 0..n {
        s += (f64::from(a[a.len() - 1 - i]) - f64::from(b[b.len() - 1 - i])).abs();
    }
    s + 2.0 * (a.len() as f64 - b.len() as f64).abs()
}

/// Les six meilleurs doigtes de `c` apres `prev` (sans : autour de la 5e
/// frette).
pub fn voicings(c: &Chord, prev: Option<&Voicing>) -> Vec<Voicing> {
    let mut base = raw(c);
    let sc = |v: &Voicing| {
        v.cost
            + match prev {
                Some(p) => {
                    (v.avg - p.avg).abs() * 0.3 + voice_distance(&p.pitches, &v.pitches) * 0.09
                }
                None => (v.avg - 5.0).abs() * 0.12,
            }
    };
    base.sort_by(|a, b| sc(a).total_cmp(&sc(b)));
    base.truncate(6);
    base
}

/// Le meilleur doigte d'une suite, chacun pres du precedent.
pub fn chain(chords: &[Chord], first: Option<&Voicing>) -> Vec<Option<Voicing>> {
    let mut prev = first.cloned();
    chords
        .iter()
        .map(|c| {
            let v = voicings(c, prev.as_ref()).into_iter().next();
            if v.is_some() {
                prev.clone_from(&v);
            }
            v
        })
        .collect()
}
