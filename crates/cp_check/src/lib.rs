//! AUDIO CHECK : un petit programme, pour n'importe quel PC.
//!
//! Il ecoute les coeurs vingt secondes, dit quel pilote bloque celui de la
//! carte son, et la met a l'abri sur un coeur calme.
//!
//! - [`judge`] : ce que la trace veut dire, et ou aller. Pur.
//! - [`saved`] : le reglage d'avant (pour l'annuler) et la mesure d'avant.
//!
//! Et son GARDIEN (2026-12-31), sans fenetre : le son de Windows peut perdre la
//! vitesse de la carte et craquer sans fin ; il l'entend et le repare seul.
//!
//! - [`guard`] : la boucle, et la reparation.
//! - [`drift`] : hors de vitesse ou non, et quand reessayer. Pur.
//! - [`journal`] : ce qu'il a fait, et ce qui venait de s'ouvrir.
//! - [`install`] : le poser, le retirer.
//!
//! Ne d'un vrai cas (2026-12-24) : le pilote NVIDIA tenait le coeur 0 jusqu'a
//! 2 ms, les interruptions USB de la carte son y passaient toutes.

pub mod drift;
pub mod guard;
pub mod install;
pub mod journal;
pub mod judge;
pub mod saved;
