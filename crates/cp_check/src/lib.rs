//! AUDIO CHECK : un petit programme, pour n'importe quel PC.
//!
//! Il ecoute les coeurs vingt secondes, dit quel pilote bloque celui de la
//! carte son, et la met a l'abri sur un coeur calme. Rien d'autre.
//!
//! - [`judge`] : ce que la trace veut dire, et ou aller. Pur.
//! - [`saved`] : le reglage d'avant (pour l'annuler) et la mesure d'avant.
//!
//! Ne d'un vrai cas (2026-12-24) : le pilote NVIDIA tenait le coeur 0 jusqu'a
//! 2 ms, les interruptions USB de la carte son y passaient toutes.

pub mod judge;
pub mod saved;
