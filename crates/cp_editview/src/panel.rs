//! Le panneau de gauche : une bande d'icones, une section ouverte (une
//! seconde epinglee), pleine hauteur.

use crate::{Act, Choice, Ed, Pick};

impl Ed {
    /// L'etat a garder d'une fois a l'autre : la section, l'epingle, la
    /// largeur ([`Act::PanelKeep`]).
    pub fn panel_text(&self) -> String {
        String::new()
    }

    /// Relit [`Ed::panel_text`] ; un texte vide ou d'une autre version : le
    /// panneau par defaut.
    pub fn set_panel_text(&mut self, _s: &str) {}

    /// Les lignes de la liste demandee par [`Act::Pick`].
    pub fn pick_list(&self, _what: Pick) -> Vec<Choice> {
        Vec::new()
    }

    /// La ligne `i` de [`Ed::pick_list`] est choisie.
    pub fn pick(&mut self, _what: Pick, _i: usize) -> Vec<Act> {
        Vec::new()
    }
}
