//! CP Harmony : jouer des accords (clavier MIDI, guitare) et voir ou ils
//! peuvent aller ; poser une melodie et l'entendre sous six humeurs ; garder
//! ce qui plait (idees) et en faire un morceau. Ce crate est le cerveau, sans
//! REAPER ni Windows : tout se teste.
//!
//! - [`theory`] : hauteurs, accords (23 qualites), tonalites, couleurs (la
//!   teinte d'une tonalite fait le tour de la roue dans l'ordre des quintes).
//! - [`brain`] : ce qu'un accord peut etre (ses lectures : I de C, IV de G…)
//!   et ou il peut aller (diatonique, dominantes secondaires, substitutions,
//!   emprunts, II–V vers ailleurs, cycles), les chemins vers une tonalite.
//! - [`voicing`] : les doigtes de guitare (drop 2, drop 3, shells), choisis
//!   pres de la position d'avant.
//! - [`melody`] : une melodie harmonisee sous six humeurs (Viterbi).
//! - [`board`] : ce qui a ete joue, les idees gardees, le morceau.
//! - [`detect`] : le nom de ce qui sonne (notes tenues au clavier).
//! - [`listen`] : l'oreille, ce que la guitare joue (attaques, notes d'un
//!   accord gratte, hauteur d'une note) ; [`dsp`] : la transformee de
//!   Fourier ; [`pluck`] : la voix de l'outil.
//!
//! La logique est celle de la maquette approuvee par Cedric le 2026-12-02
//! (https://claude.ai/artifact/GPLb4NrHwzzfnF2Kmg4gzz), portee a
//! l'identique : memes tables, memes poids, memes ordres de parcours (les
//! egalites se departagent pareil), en f64 comme le navigateur.

pub mod board;
pub mod brain;
pub mod detect;
pub mod dsp;
pub mod listen;
pub mod melody;
pub mod pluck;
pub mod theory;
pub mod voicing;

#[cfg(test)]
mod tests;

pub use board::{Board, Idea, Played, Section, Step};
pub use brain::{Cycle, Hint, Kind, Proposal, Style};
pub use melody::{Harmony, MOODS, Mood};
pub use theory::{Chord, Fam, Func, Key, Q, Tint};
pub use voicing::Voicing;
