//! Ce qu'Audio Check retient d'un lancement a l'autre : le reglage qu'il a
//! trouve (pour le rendre) et ce que la carte son subissait avant.
//!
//! `%ProgramData%\Audio Check\<controleur>.txt`, une ligne par valeur.

use std::path::{Path, PathBuf};

use cp_sys::irq::Policy;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Saved {
    /// Le reglage d'avant le notre.
    pub was: Policy,
    /// Le plus long blocage d'avant, en microsecondes.
    pub before: f32,
}

/// Le fichier d'un controleur (son nom Windows, en lettres sures).
fn file(dir: &Path, controller: &str) -> PathBuf {
    let n: String = controller
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    dir.join(format!("{n}.txt"))
}

pub fn dir() -> PathBuf {
    std::env::var_os("ProgramData")
        .map_or_else(std::env::temp_dir, PathBuf::from)
        .join("Audio Check")
}

pub fn save(dir: &Path, controller: &str, s: &Saved) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let mut t = format!("before={}\n", s.before);
    if let Some(p) = s.was.policy {
        t += &format!("policy={p}\n");
    }
    if let Some(m) = s.was.mask {
        t += &format!("mask={m}\n");
    }
    std::fs::write(file(dir, controller), t)
}

pub fn load(dir: &Path, controller: &str) -> Option<Saved> {
    let t = std::fs::read_to_string(file(dir, controller)).ok()?;
    let mut s = Saved::default();
    for (k, v) in t.lines().filter_map(|l| l.split_once('=')) {
        match k {
            "before" => s.before = v.parse().unwrap_or(0.0),
            "policy" => s.was.policy = v.parse().ok(),
            "mask" => s.was.mask = v.parse().ok(),
            _ => {}
        }
    }
    Some(s)
}

/// Oublie un controleur (son reglage est rendu).
pub fn forget(dir: &Path, controller: &str) {
    let _ = std::fs::remove_file(file(dir, controller));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_saved_comes_back() {
        let d = std::env::temp_dir().join(format!("audio_check_{}", std::process::id()));
        let id = r"PCI\VEN_1022&DEV_149C\4&1&0";
        assert_eq!(load(&d, id), None);
        for was in [
            Policy::default(),
            Policy::on(3),
            Policy {
                policy: Some(3),
                mask: None,
            },
        ] {
            let s = Saved {
                was,
                before: 2008.5,
            };
            save(&d, id, &s).unwrap();
            assert_eq!(load(&d, id), Some(s));
        }
        forget(&d, id);
        assert_eq!(load(&d, id), None);
        let _ = std::fs::remove_dir(&d);
    }
}
