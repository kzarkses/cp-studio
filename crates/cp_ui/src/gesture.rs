//! Les gestes communs a toutes les vues (la grammaire de REAPER telle que
//! Cedric la vit : `reference/bilan_2026-12-19.md`, section 5).
//!
//! Ici ce qui sert deja a plusieurs vues ; la table des liaisons entiere
//! (zone, geste, touches -> action) reste a ecrire.

use crate::Mods;

/// Un clic sur Solo, comme le bouton de REAPER : seul (en place), Alt (sans
/// tenir compte du routage), Ctrl (toutes les pistes), Ctrl + Alt
/// (exclusif). Le meme dans Guitar Tab et dans la Session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoloHow {
    Toggle,
    IgnoreRouting,
    All,
    Exclusive,
}

impl SoloHow {
    pub fn of(m: Mods) -> SoloHow {
        match (m.ctrl, m.alt) {
            (true, true) => SoloHow::Exclusive,
            (true, false) => SoloHow::All,
            (false, true) => SoloHow::IgnoreRouting,
            _ => SoloHow::Toggle,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solo_suit_le_bouton_de_reaper() {
        let m = |ctrl, alt| Mods {
            ctrl,
            alt,
            ..Default::default()
        };
        assert_eq!(SoloHow::of(m(false, false)), SoloHow::Toggle);
        assert_eq!(SoloHow::of(m(false, true)), SoloHow::IgnoreRouting);
        assert_eq!(SoloHow::of(m(true, false)), SoloHow::All);
        assert_eq!(SoloHow::of(m(true, true)), SoloHow::Exclusive);
    }
}
