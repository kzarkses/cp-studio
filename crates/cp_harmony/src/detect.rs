//! Le nom de ce qui sonne : des notes tenues (un clavier MIDI), ou ce que la
//! guitare fait entendre (12 energies, une par classe de hauteur).

use crate::theory::{Chord, Q};

/// L'ordre ou la maquette parcourait les qualites (les egalites se
/// departagent pareil).
const ORDER: [Q; 23] = [
    Q::Six,
    Q::Dom7,
    Q::Dom9,
    Q::Dom13,
    Q::SixNine,
    Q::Maj7,
    Q::Maj9,
    Q::Add9,
    Q::Maj7s11,
    Q::Maj,
    Q::M7,
    Q::M9,
    Q::M11,
    Q::Min,
    Q::M6,
    Q::MMaj7,
    Q::Dom7b9,
    Q::Dom7s11,
    Q::Alt,
    Q::Sus7,
    Q::Sus9,
    Q::Hdim,
    Q::Dim7,
];

/// L'accord de notes tenues (trois au moins) ; la basse compte pour la
/// fondamentale.
pub fn recognize(pitches: &[u8], sharp: bool) -> Option<Chord> {
    if pitches.len() < 3 {
        return None;
    }
    let mut pcs: Vec<u8> = pitches.iter().map(|p| p % 12).collect();
    pcs.sort_unstable();
    pcs.dedup();
    if pcs.len() < 3 {
        return None;
    }
    let bass = pitches.iter().min()? % 12;
    let mut best: Option<(Chord, f64)> = None;
    for r in 0..12u8 {
        for q in ORDER {
            let info = q.info();
            let set: Vec<u8> = info.iv.iter().map(|i| (r + i) % 12).collect();
            let mut s = 0.0;
            for x in &pcs {
                s += if set.contains(x) { 1.0 } else { -1.3 };
            }
            for i in info.req {
                s += if pcs.contains(&((r + i) % 12)) {
                    0.5
                } else {
                    -1.2
                };
            }
            if !info.any.is_empty() && !info.any.iter().any(|i| pcs.contains(&((r + i) % 12))) {
                s -= 1.0;
            }
            s -= 0.06 * info.iv.len() as f64;
            if bass == r {
                s += 0.9;
            }
            if best.is_none_or(|b| s > b.1) {
                best = Some((Chord::new(r, q, sharp), s));
            }
        }
    }
    best.map(|b| b.0)
}

/// L'accord d'un chromagramme (l'energie de chaque classe de hauteur, et la
/// classe de la basse si on la sait). `None` si rien ne ressort assez.
pub fn recognize_chroma(chroma: &[f64; 12], bass: Option<u8>, sharp: bool) -> Option<Chord> {
    let max = chroma.iter().copied().fold(0.0, f64::max);
    if max <= 0.0 {
        return None;
    }
    let n: Vec<f64> = chroma.iter().map(|v| v / max).collect();
    // Les classes qui sonnent vraiment.
    let on: Vec<u8> = (0..12u8).filter(|&i| n[i as usize] >= 0.28).collect();
    if on.len() < 2 {
        return None;
    }
    let mut best: Option<(Chord, f64)> = None;
    for r in 0..12u8 {
        for q in ORDER {
            let info = q.info();
            let inside = |pc: u8| info.iv.iter().any(|i| (r + i) % 12 == pc);
            let mut s = 0.0;
            for pc in 0..12u8 {
                let e = n[pc as usize];
                s += if inside(pc) { e } else { -1.2 * e };
            }
            for i in info.req {
                let e = n[((r + i) % 12) as usize];
                if e < 0.2 {
                    s -= 0.8;
                }
            }
            if n[r as usize] < 0.2 {
                s -= 0.6;
            }
            s -= 0.05 * info.iv.len() as f64;
            if bass == Some(r) {
                s += 0.6;
            }
            if best.is_none_or(|b| s > b.1) {
                best = Some((Chord::new(r, q, sharp), s));
            }
        }
    }
    best.filter(|b| b.1 > 0.8).map(|b| b.0)
}
