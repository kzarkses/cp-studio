//! LE JOURNAL DU GARDIEN : une ligne par evenement, a cote du programme (la ou
//! seul un administrateur ecrit). C'est lui qui dira un jour ce qui declenche
//! la panne : il note ce qui venait de s'ouvrir.

use std::io::Write;
use std::path::{Path, PathBuf};

use cp_sys::win;

/// La ligne d'une reparation faite, que la fenetre relit.
pub const REPAIRED: &str = "REPAIRED";
const MOST: u64 = 128 * 1024;

pub fn file(dir: &Path) -> PathBuf {
    dir.join("guard.log")
}

/// `2026-12-31 14:02:11`.
pub fn stamp() -> String {
    let ((y, mo, d), (h, m, s, _)) = (win::local_date(), win::local_time());
    format!("{y:04}-{mo:02}-{d:02} {h:02}:{m:02}:{s:02}")
}

pub fn add(file: &Path, text: &str) {
    if std::fs::metadata(file).is_ok_and(|m| m.len() > MOST) {
        // La moitie la plus recente reste.
        if let Ok(t) = std::fs::read_to_string(file) {
            let half = t.lines().count() / 2;
            let keep: Vec<&str> = t.lines().skip(half).collect();
            let _ = std::fs::write(file, keep.join("\r\n") + "\r\n");
        }
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)
    {
        let _ = write!(f, "{}  {text}\r\n", stamp());
    }
}

/// Combien de reparations, et l'heure de la derniere.
pub fn repairs(text: &str) -> Option<(usize, String)> {
    let mut v = text
        .lines()
        .filter(|l| l.get(21..).is_some_and(|t| t.starts_with(REPAIRED)));
    let last = v.next_back()?;
    Some((v.count() + 1, last.get(..16)?.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_reads_what_the_guard_wrote() {
        let f = std::env::temp_dir().join(format!("audio_guard_{}.log", std::process::id()));
        let _ = std::fs::remove_file(&f);
        add(&f, "on");
        assert_eq!(repairs(&std::fs::read_to_string(&f).unwrap()), None);
        add(&f, &format!("{REPAIRED} in 3.1 s"));
        add(&f, "Speakers 44100");
        add(&f, &format!("{REPAIRED} in 3.0 s"));
        let (n, at) = repairs(&std::fs::read_to_string(&f).unwrap()).unwrap();
        assert_eq!((n, at.len()), (2, 16));
        // Il ne grossit pas sans fin.
        for _ in 0..3000 {
            add(&f, &"x".repeat(60));
        }
        assert!(std::fs::metadata(&f).unwrap().len() < MOST + 200);
        let _ = std::fs::remove_file(&f);
    }
}
