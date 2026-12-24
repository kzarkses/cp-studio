//! La boite aux lettres d'un kit : les chemins de ses sons, que l'effet lit
//! quand son compteur change.
//!
//! UN FICHIER PAR COMPTEUR (`<kit>/<compteur>.txt`), et pas seulement le
//! dernier (`<kit>.txt`, que lit un effet compile avant le 2026-12-24) : REAPER
//! prend l'etat de l'effet a la fin du geste, avant que l'effet ait lu sa
//! boite. Une annulation rend donc un compteur « pas encore lu » : avec une
//! seule boite, l'effet y trouvait les sons du kit d'APRES.

use std::path::{Path, PathBuf};

use crate::Kit;

/// Les boites gardees par kit : autant de poses de sons qu'une annulation
/// peut remonter.
const KEEP: usize = 200;
/// Le plus grand compteur que l'effet accepte (`slider2`).
const LAST: u32 = 16_777_214;

fn boxes(dir: &Path) -> Vec<(u32, PathBuf)> {
    let mut v: Vec<(u32, PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            let n = p.file_name()?.to_str()?.strip_suffix(".txt")?.parse();
            Some((n.ok()?, p))
        })
        .collect();
    v.sort_unstable_by_key(|(n, _)| *n);
    v
}

/// Ecrit la boite du kit sous un compteur NEUF et le rend : jamais celui d'un
/// geste annule, ni celui d'une copie de la piste (elle a le meme kit).
/// `rev` : le compteur de l'effet.
pub fn post(dir: &Path, kit: &Kit, bank: usize, rev: u32) -> std::io::Result<u32> {
    let own = dir.join(kit.kid.to_string());
    std::fs::create_dir_all(&own)?;
    let have = boxes(&own);
    let top = have.last().map_or(0, |(n, _)| *n).max(rev);
    let next = if top < LAST {
        top + 1
    } else {
        // Au bout de la course : la premiere place libre.
        let free = |n: &u32| *n != rev && have.iter().all(|(h, _)| h != n);
        (1..LAST).find(free).unwrap_or(1)
    };
    let text = kit.mailbox(bank);
    std::fs::write(own.join(format!("{next}.txt")), &text)?;
    std::fs::write(dir.join(format!("{}.txt", kit.kid)), &text)?;
    for (_, p) in have.iter().take((have.len() + 1).saturating_sub(KEEP)) {
        let _ = std::fs::remove_file(p);
    }
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chaque_pose_a_sa_boite() {
        let d = std::env::temp_dir().join(format!("cp_boite_{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let mut k = Kit::new(41);
        let at = |n: u32| std::fs::read_to_string(d.join("41").join(format!("{n}.txt"))).ok();
        k.pads[0].path = Some("a.wav".into());
        assert_eq!(post(&d, &k, 0, 0).unwrap(), 1);
        k.pads[0].path = Some("b.wav".into());
        assert_eq!(post(&d, &k, 0, 1).unwrap(), 2);
        // Annule (le compteur revient a 1), puis un autre son : un compteur
        // neuf, la boite du geste annule reste la sienne.
        k.pads[0].path = Some("c.wav".into());
        assert_eq!(post(&d, &k, 0, 1).unwrap(), 3);
        assert_eq!(at(1).as_deref(), Some("0 a.wav\n"));
        assert_eq!(at(2).as_deref(), Some("0 b.wav\n"));
        assert_eq!(at(3).as_deref(), Some("0 c.wav\n"));
        let last = std::fs::read_to_string(d.join("41.txt")).unwrap();
        assert_eq!(last, "0 c.wav\n");
        // Un projet venu d'ailleurs : son compteur est en avance.
        assert_eq!(post(&d, &k, 0, 50).unwrap(), 51);
        // Au bout de la course du compteur : une place libre, jamais la meme.
        assert_eq!(post(&d, &k, 0, LAST).unwrap(), 4);
        // Elles ne s'entassent pas.
        for _ in 0..KEEP {
            post(&d, &k, 0, 0).unwrap();
        }
        assert_eq!(boxes(&d.join("41")).len(), KEEP);
        assert!(at(1).is_none() && at(251).is_some());
        for (_, p) in boxes(&d.join("41")) {
            std::fs::remove_file(p).unwrap();
        }
        std::fs::remove_dir(d.join("41")).unwrap();
        std::fs::remove_file(d.join("41.txt")).unwrap();
        std::fs::remove_dir(&d).unwrap();
    }
}
