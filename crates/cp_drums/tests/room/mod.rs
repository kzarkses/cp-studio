//! Le dossier d'un essai, rendu vide a la fin : des kits entiers s'y posent.

use std::ops::Deref;
use std::path::{Path, PathBuf};

pub struct Room(PathBuf);

impl Room {
    pub fn new(name: &str) -> Room {
        let d = std::env::temp_dir().join(format!("cp_drums_{name}_{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        Room(d)
    }
}

impl Deref for Room {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        sweep(&self.0);
    }
}

/// Seulement ce que les essais ecrivent (par extension), puis les dossiers
/// vides : jamais un effacement en bloc.
fn sweep(d: &Path) {
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        let p = e.path();
        let ours = ["wav", "part", "txt", "raw"];
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            sweep(&p);
        } else if p
            .extension()
            .and_then(|x| x.to_str())
            .is_some_and(|x| ours.contains(&x))
        {
            let _ = std::fs::remove_file(p);
        }
    }
    let _ = std::fs::remove_dir(d);
}
