//! La boite aux lettres d'un slot du JSFX, pour un REAPER qui n'offre pas
//! gmem aux extensions (sinon : [`crate::live`], sans fichier) : le module
//! ecrit le texte de la forme ([`Shape::to_text`]) dans
//! `Data/CP_Studio/shapes/shape_<n>.txt`, puis donne au curseur « Points »
//! du slot la valeur `n`. Le JSFX relit la boite dans @slider (jamais dans
//! @block, sur le fil audio) quand la valeur change, et garde les points
//! dans son etat (@serialize) : un projet rouvert retrouve ses formes sans
//! la boite.
//!
//! POURQUOI `Data/` ET PAS `%TEMP%` : un JSFX n'a pas de variable
//! d'environnement ; `file_open` lit un chemin absolu ou relatif au dossier
//! `Data/` de REAPER. C'est le chemin deja prouve du CP Sampler
//! (`Data/CP_Studio/sampler/<kit>.txt`). Le nom suit celui de CP Source
//! (`cp_source::mailbox`).
//!
//! `n` change a chaque ecriture ([`next`]) : une meme valeur ne relit rien.

use std::path::{Path, PathBuf};

use crate::model::Shape;

/// La plus grande valeur du curseur « Points ».
pub const MAX: u32 = 1_000_000;

/// Le chemin que le JSFX ouvre (relatif a `Data/`).
pub fn rel_path(n: u32) -> String {
    format!("CP_Studio/shapes/shape_{n}.txt")
}

/// Le dossier des boites, sous le dossier des ressources de REAPER.
pub fn dir(resource: &Path) -> PathBuf {
    resource.join("Data").join("CP_Studio").join("shapes")
}

/// Le fichier de la boite `n`.
pub fn path(resource: &Path, n: u32) -> PathBuf {
    dir(resource).join(format!("shape_{n}.txt"))
}

/// La boite suivante, jamais 0 ni la courante.
pub fn next(current: u32) -> u32 {
    let n = (current % MAX + 1) % MAX;
    if n == 0 { 1 } else { n }
}

/// Ce que la boite contient.
pub fn text(shape: &Shape) -> String {
    shape.to_text()
}
