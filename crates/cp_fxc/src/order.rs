//! L'ORDRE DES ECRITURES d'un plan pendant que le son tourne.
//!
//! REAPER ne sait pas ecrire plusieurs reglages d'un coup : entre deux
//! ecritures, le fil audio peut jouer un bloc avec l'etat du milieu. Un lien
//! dont la source change passait par une paire (effet, parametre) que
//! personne n'avait voulue, une deuxieme source branchait un reglage sur un
//! bus encore vide, une voie changeait de cible avant de changer de source.
//! Ici, chaque etat du milieu est un etat qu'on veut bien entendre : l'ancien,
//! le nouveau, ou la base.

use std::collections::BTreeSet;

use crate::links::{LSrc, Link, Plan, Raw};
use crate::slots::mix;

/// Un lien tel que REAPER le tient.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Held {
    pub src: LSrc,
    pub offset: f64,
    pub scale: f64,
    pub baseline: f64,
    /// `mod.active` : sans lui, le lien ne mene rien.
    pub on: bool,
}

/// Une ecriture d'un lien.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Put {
    Src(LSrc),
    Offset(f64),
    Scale(f64),
    Baseline(f64),
    /// Le lien s'allume (`mod.active`, puis `plink.active`).
    On,
}

/// Au-dessous, deux valeurs d'un lien sont la meme.
const SAME: f64 = 1e-6;

/// Les ecritures qui menent un lien de `held` (aucun : le reglage est libre)
/// a `want`, dans l'ordre ; vide s'il est deja le bon.
pub fn link_puts(held: Option<&Held>, want: &Link) -> Vec<Put> {
    let Some(h) = held else {
        // Rien ne s'entend avant la derniere : l'ordre ne compte que pour
        // elle.
        return vec![
            Put::Src(want.src),
            Put::Offset(want.offset),
            Put::Scale(want.scale),
            Put::Baseline(want.baseline),
            Put::On,
        ];
    };
    let mut out = Vec::new();
    let mut scale = h.scale;
    let differ = |a: f64, b: f64| (a - b).abs() >= SAME;
    if h.src != want.src {
        // Une source se nomme en une ecriture si seul l'effet ou seul le
        // parametre change ; sinon le reglage attend a sa base.
        let whole = match (h.src, want.src) {
            (LSrc::Fx { fx, param }, LSrc::Fx { fx: f, param: p }) => fx == f || param == p,
            _ => false,
        };
        let same_law = !differ(h.offset, want.offset) && !differ(h.scale, want.scale);
        if !(whole && same_law) && differ(scale, 0.0) {
            out.push(Put::Scale(0.0));
            scale = 0.0;
        }
        out.push(Put::Src(want.src));
    }
    // La portee qui retrecit d'abord, celle qui grandit en dernier.
    let shrink = want.scale.abs() < scale.abs();
    if differ(scale, want.scale) && shrink {
        out.push(Put::Scale(want.scale));
    }
    if differ(h.offset, want.offset) {
        out.push(Put::Offset(want.offset));
    }
    if differ(h.baseline, want.baseline) {
        out.push(Put::Baseline(want.baseline));
    }
    if differ(scale, want.scale) && !shrink {
        out.push(Put::Scale(want.scale));
    }
    if !h.on {
        out.push(Put::On);
    }
    out
}

/// Les ecritures du Mod Mix, en quatre temps autour des liens :
/// `mute`, `set`, LES LIENS DE SES ENTREES, `open`, les autres liens (et ceux
/// qu'on relache), `free`, puis ses entrees relachees.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MixWrites {
    /// Les profondeurs a zero avant que leur source ou leur cible change.
    pub mute: Vec<Raw>,
    /// Les neutres et les cibles.
    pub set: Vec<Raw>,
    /// Les profondeurs voulues.
    pub open: Vec<Raw>,
    /// Les bus qu'un reglage vient de quitter : leur somme ne s'eteint
    /// qu'une fois le reglage branche ailleurs.
    pub free: Vec<Raw>,
}

fn is_amt(p: usize) -> bool {
    (mix::amt(1, 1)..mix::ctr(1, 1)).contains(&p) || dm(p, mix::dm_amt(1)).is_some()
}

/// La voie (0..) d'un parametre du bloc qui commence a `first`.
fn dm(p: usize, first: usize) -> Option<usize> {
    p.checked_sub(first).filter(|&d| d < mix::VOICES)
}

/// La profondeur de l'entree `p` du Mod Mix.
fn amt_of(p: usize) -> usize {
    match dm(p, mix::dm_in(1)) {
        Some(d) => mix::dm_amt(d + 1),
        None => p + mix::amt(1, 1) - mix::input(1, 1),
    }
}

/// Range les valeurs brutes du plan. `moved` : les entrees du Mod Mix dont le
/// lien change de source (ou s'allume) ; `now` : la valeur que tient un
/// parametre du Mod Mix.
pub fn mix_writes(
    plan: &Plan,
    fx: usize,
    moved: &BTreeSet<usize>,
    now: impl Fn(usize) -> f64,
) -> MixWrites {
    let mut out = MixWrites::default();
    let held: BTreeSet<usize> = plan.bus_of.values().copied().collect();
    let differ = |r: &Raw| (now(r.param) - r.value).abs() > 6e-5;
    // Les profondeurs dont la source ou la cible bouge.
    let mut quiet: BTreeSet<usize> = moved.iter().map(|&p| amt_of(p)).collect();
    for r in plan.raws.iter().filter(|r| r.fx == fx) {
        if let (Some(d), true) = (dm(r.param, mix::dm_tgt(1)), differ(r)) {
            quiet.insert(mix::dm_amt(d + 1));
        }
    }
    for &p in &quiet {
        if now(p).abs() > 6e-5 {
            out.mute.push(Raw {
                fx,
                param: p,
                value: 0.0,
            });
        }
    }
    for r in &plan.raws {
        if r.fx != fx || !is_amt(r.param) {
            if differ(r) {
                out.set.push(r.clone());
            }
            continue;
        }
        // Une profondeur mise a zero plus haut se rouvre toujours.
        let again = quiet.contains(&r.param) && r.value.abs() > 6e-5;
        if !differ(r) && !again {
            continue;
        }
        let bus = r
            .param
            .checked_sub(mix::amt(1, 1))
            .map(|k| k / mix::INPUTS + 1)
            .filter(|b| *b <= mix::BUSES);
        if r.value.abs() > 6e-5 {
            out.open.push(r.clone());
        } else if bus.is_some_and(|b| !held.contains(&b)) {
            out.free.push(r.clone());
        } else if !out.mute.contains(r) {
            out.mute.push(r.clone());
        }
    }
    out
}

/// La sortie qu'un bus donnera au bloc suivant, d'apres ce que valent ses
/// sources (`src` ; aucune valeur : son neutre). Un reglage qui passe d'un
/// lien seul a un bus la lit avant que le Mod Mix ait tourne une fois.
pub fn bus_now(plan: &Plan, fx: usize, bus: usize, src: impl Fn(&LSrc) -> Option<f64>) -> f64 {
    let raw = |p: usize| {
        plan.raws
            .iter()
            .find(|r| r.fx == fx && r.param == p)
            .map_or(0.0, |r| r.value)
    };
    let sum: f64 = (1..=mix::INPUTS)
        .filter_map(|k| {
            let l = plan
                .links
                .iter()
                .find(|l| l.fx == fx && l.param == mix::input(bus, k))?;
            let v = src(&l.src)?;
            Some(raw(mix::amt(bus, k)) * (v - raw(mix::ctr(bus, k))))
        })
        .sum();
    0.5 + 0.5 * sum.clamp(-1.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn fx(fx: usize, param: usize) -> LSrc {
        LSrc::Fx { fx, param }
    }

    fn held(src: LSrc, offset: f64, scale: f64, baseline: f64) -> Held {
        Held {
            src,
            offset,
            scale,
            baseline,
            on: true,
        }
    }

    fn want(src: LSrc, offset: f64, scale: f64, baseline: f64) -> Link {
        Link {
            fx: 3,
            param: 7,
            src,
            offset,
            scale,
            baseline,
        }
    }

    /// La valeur du reglage apres chaque ecriture ; `at` : ce que vaut
    /// l'effet et le parametre qu'un lien nomme.
    fn heard(h: Held, puts: &[Put], at: impl Fn(LSrc) -> f64) -> Vec<f64> {
        let mut h = h;
        puts.iter()
            .flat_map(|p| {
                // une source s'ecrit en deux fois : l'effet, puis le parametre
                let steps = match (*p, h.src) {
                    (Put::Src(LSrc::Fx { fx, param }), LSrc::Fx { param: old, .. }) => {
                        vec![LSrc::Fx { fx, param: old }, LSrc::Fx { fx, param }]
                    }
                    (Put::Src(s), _) => vec![s],
                    (Put::Offset(v), s) => {
                        h.offset = v;
                        vec![s]
                    }
                    (Put::Scale(v), s) => {
                        h.scale = v;
                        vec![s]
                    }
                    (Put::Baseline(v), s) => {
                        h.baseline = v;
                        vec![s]
                    }
                    (Put::On, s) => vec![s],
                };
                steps
                    .into_iter()
                    .map(|s| {
                        h.src = s;
                        h.baseline + (at(s) + h.offset) * h.scale
                    })
                    .collect::<Vec<f64>>()
            })
            .collect()
    }

    #[test]
    fn a_link_that_changes_its_source_waits_at_its_base() {
        // La forme (effet 1, parametre 11) vaut 0.9 ; le bus (effet 0,
        // parametre 2) porte la meme modulation ; la paire du milieu (effet
        // 0, parametre 11) vaut n'importe quoi.
        let at = |s: LSrc| match s {
            LSrc::Fx { fx: 1, param: 11 } => 0.9,
            LSrc::Fx { fx: 0, param: 2 } => 0.5 + 0.5 * 0.4 * 0.5,
            _ => 77.0,
        };
        let h = held(fx(1, 11), -0.4, 0.4, 0.3);
        let w = want(fx(0, 2), -0.5, 2.0, 0.3);
        let puts = link_puts(Some(&h), &w);
        let all = heard(h, &puts, at);
        let (base, before, after) = (0.3, 0.3 + 0.5 * 0.4, 0.3 + 0.5 * 0.4 * 0.5 * 2.0);
        for v in &all {
            assert!(
                [base, before, after].iter().any(|x| (x - v).abs() < 1e-9),
                "{v} dans {all:?}"
            );
        }
        assert!((all.last().unwrap() - after).abs() < 1e-9);
    }

    #[test]
    fn only_what_differs_is_written() {
        let h = held(fx(1, 11), -0.5, 0.4, 0.3);
        assert!(link_puts(Some(&h), &want(fx(1, 11), -0.5, 0.4, 0.3)).is_empty());
        // Un bouton tourne : sa base, rien d'autre.
        assert_eq!(
            link_puts(Some(&h), &want(fx(1, 11), -0.5, 0.4, 0.35)),
            [Put::Baseline(0.35)]
        );
        // Une autre forme du meme JSFX : une seule ecriture, sans attente.
        assert_eq!(
            link_puts(Some(&h), &want(fx(1, 24), -0.5, 0.4, 0.3)),
            [Put::Src(fx(1, 24))]
        );
        // Une portee qui grandit s'ecrit apres son decalage.
        assert_eq!(
            link_puts(Some(&h), &want(fx(1, 11), 0.0, 0.8, 0.3)),
            [Put::Offset(0.0), Put::Scale(0.8)]
        );
        let new = link_puts(None, &want(fx(1, 11), -0.5, 0.4, 0.3));
        assert_eq!((new.len(), new.last()), (5, Some(&Put::On)));
    }

    fn raw(param: usize, value: f64) -> Raw {
        Raw {
            fx: 0,
            param,
            value,
        }
    }

    #[test]
    fn a_bus_is_ready_before_it_is_heard_and_quits_after() {
        // Le bus 1 est voulu, le bus 2 vient d'etre quitte.
        let p = Plan {
            raws: vec![
                raw(mix::amt(1, 1), 0.4),
                raw(mix::ctr(1, 1), 0.5),
                raw(mix::amt(1, 2), 0.0),
                raw(mix::amt(2, 1), 0.0),
                raw(mix::dm_tgt(1), 1.0),
                raw(mix::dm_amt(1), 0.25),
            ],
            bus_of: BTreeMap::from([("a".to_string(), 1)]),
            ..Plan::default()
        };
        let now: BTreeMap<usize, f64> = BTreeMap::from([
            (mix::amt(1, 1), 0.4),
            (mix::amt(1, 2), 0.3),
            (mix::amt(2, 1), 0.7),
            (mix::dm_tgt(1), 5.0),
            (mix::dm_amt(1), 0.25),
        ]);
        let moved = BTreeSet::from([mix::input(1, 1)]);
        let w = mix_writes(&p, 0, &moved, |k| now.get(&k).copied().unwrap_or(0.0));
        assert_eq!(
            w,
            MixWrites {
                mute: vec![
                    raw(mix::amt(1, 1), 0.0),
                    raw(mix::dm_amt(1), 0.0),
                    raw(mix::amt(1, 2), 0.0),
                ],
                set: vec![raw(mix::ctr(1, 1), 0.5), raw(mix::dm_tgt(1), 1.0)],
                open: vec![raw(mix::amt(1, 1), 0.4), raw(mix::dm_amt(1), 0.25)],
                free: vec![raw(mix::amt(2, 1), 0.0)],
            }
        );
        // Rien n'a bouge : rien ne s'ecrit.
        let same = |k: usize| {
            p.raws
                .iter()
                .find(|r| r.param == k)
                .map_or(0.0, |r| r.value)
        };
        assert_eq!(
            mix_writes(&p, 0, &BTreeSet::new(), same),
            MixWrites::default()
        );
    }

    #[test]
    fn a_new_bus_starts_where_its_sources_are() {
        let p = Plan {
            raws: vec![
                raw(mix::amt(3, 1), 0.4),
                raw(mix::ctr(3, 1), 0.5),
                raw(mix::amt(3, 2), -0.2),
            ],
            links: vec![
                Link {
                    fx: 0,
                    param: mix::input(3, 1),
                    ..want(fx(1, 11), 0.0, 1.0, 0.0)
                },
                Link {
                    fx: 0,
                    param: mix::input(3, 2),
                    ..want(fx(1, 24), 0.0, 1.0, 0.0)
                },
            ],
            ..Plan::default()
        };
        let v = bus_now(&p, 0, 3, |s| match s {
            LSrc::Fx { param: 11, .. } => Some(0.9),
            _ => Some(0.5),
        });
        assert!((v - (0.5 + 0.5 * (0.4 * 0.4 - 0.2 * 0.5))).abs() < 1e-12);
    }
}
