//! LE PAQUET D'INSTALLATION : un seul fichier a double-cliquer sur un autre
//! PC, qui y pose REAPER, CP Studio et les reglages de celui-ci.
//!
//! - [`pack`] : le format (le programme, puis des blocs compresses par
//!   Windows, puis l'index), a l'ecriture et a la lecture.
//! - [`fix`] : ce qui change d'un PC a l'autre dans des reglages : les chemins,
//!   la carte son ; et ce qui ne voyage jamais, les mots de passe.
//! - [`gather`] : ce qui entre dans le paquet.
//! - [`used`] : ce qui sert vraiment, et ses dependances.
//! - [`install`] : poser le paquet.
//!
//! REAPER y est PORTABLE (reaper.ini a cote de reaper.exe) : un dossier a lui,
//! sans droits d'administrateur, sans toucher a un REAPER deja la.
//!
//! `cargo xtask bundle <dossier>` le construit (`src/bin/cp_bundle.rs`).

pub mod fix;
pub mod gather;
pub mod install;
pub mod pack;
pub mod used;

/// L'empreinte d'un contenu (FNV-1a, 64 bits).
pub fn hash(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf2_9ce4_8422_2325, |h, &x| {
        (h ^ x as u64).wrapping_mul(0x0100_0000_01b3)
    })
}
