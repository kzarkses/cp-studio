//! Les petites vues, posees dans une autre fenetre (le transport, la tranche
//! Master de Session) et derriere la courbe d'EQ 3.

use cp_gfx::{Canvas, Color};
use cp_ui::Tokens;
use cp_ui::pop::R;

use crate::Source;

/// L'etat d'une petite vue d'une image a l'autre (les barres qui retombent,
/// la trace du goniometre).
#[derive(Debug, Default)]
pub struct Mini {}

impl Mini {
    /// Avance de `dt` secondes ; vrai s'il y a quelque chose a redessiner.
    pub fn advance(&mut self, src: &Source, dt: f32) -> bool {
        let _ = (src, dt);
        false
    }

    /// Le spectre en barres (une couleur par note, ou `one`).
    pub fn bars(&self, cv: &mut Canvas<'_>, tk: &Tokens, r: R, one: Option<Color>) {
        let _ = (cv, tk, r, one);
    }

    /// Le goniometre.
    pub fn gonio(&self, cv: &mut Canvas<'_>, tk: &Tokens, r: R, c: Color) {
        let _ = (cv, tk, r, c);
    }

    /// Le spectre pour une courbe d'egaliseur : `n` niveaux en dB, de `f0` a
    /// `f1` Hz sur un axe logarithmique (lisse, avec sa pente d'affichage).
    pub fn curve(&self, f0: f32, f1: f32, out: &mut [f32]) {
        let _ = (f0, f1);
        out.fill(-120.0);
    }
}
