//! La barre du haut d'une fenetre : UNE source pour ses mesures et son
//! dessin. La WorkStation et la Session la lisent toutes les deux : posees
//! cote a cote, leurs barres ont le meme fond, la meme hauteur, la meme
//! ligne de base, et ne peuvent plus diverger.
//!
//! - 6 px d'air, puis des rangees de 32 px ; les cases y font 24 px.
//! - Le fond de la fenetre, sans filet : 6 px plus bas viennent les panneaux
//!   (ou les colonnes), tous a la meme hauteur.
//! - Un geste ou une valeur : une case posee. Un outil (les reglages, l'aide,
//!   « ... ») : son icone seule, une case au survol.

use cp_gfx::text::{Align, TextCache};
use cp_gfx::{Canvas, Color};

use crate::paint::rrect;
use crate::pop::R;
use crate::{Icon, IconCache, Role, Tokens};

/// Une case, a 100 %.
pub const CELL: f32 = 24.0;

/// Les mesures, a l'echelle de l'ecran (px entiers).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TopBar {
    pub scale: f32,
    /// L'air au-dessus de la premiere rangee.
    pub air: f32,
    /// Une rangee.
    pub row: f32,
    /// Une case.
    pub cell: f32,
    /// La marge des deux bouts.
    pub edge: f32,
    /// Entre deux groupes.
    pub gap: f32,
    /// Entre deux cases d'une famille.
    pub step: f32,
    /// Entre deux familles.
    pub wide: f32,
    /// Une fleche (precedent, suivant).
    pub chev: f32,
    /// Le texte dans sa case, de chaque cote.
    pub pad: f32,
    /// Entre la barre et ce qu'elle surmonte.
    pub under: f32,
}

impl TopBar {
    pub fn at(scale: f32) -> TopBar {
        let s = |v: f32| (v * scale).round();
        TopBar {
            scale,
            air: s(6.0),
            row: s(32.0),
            cell: s(CELL),
            edge: s(8.0),
            gap: s(6.0),
            step: s(4.0),
            wide: s(6.0) + s(4.0),
            chev: s(20.0),
            pad: s(6.0),
            under: s(6.0),
        }
    }

    /// Le haut des cases d'une rangee.
    pub fn y(&self, row: usize) -> f32 {
        self.air + row as f32 * self.row + ((self.row - self.cell) * 0.5).round()
    }

    /// La hauteur de la barre.
    pub fn height(&self, rows: usize) -> f32 {
        self.air + rows as f32 * self.row
    }

    /// La ou commence ce qu'elle surmonte.
    pub fn below(&self, rows: usize) -> f32 {
        self.height(rows) + self.under
    }

    /// La place d'un titre, l'ecart qui le suit compris.
    pub fn title_w(&self, s: &str) -> f32 {
        (2.0 * self.scale).round() + title_text_w(self.scale, s) + self.wide
    }
}

fn title_text_w(scale: f32, s: &str) -> f32 {
    crate::tokens::text_w(scale, Role::Title, s).ceil()
}

/// Ce qui fait la case d'un controle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    /// Une icone seule : une case seulement sous la souris.
    Plain,
    /// Un geste, une valeur : une case posee.
    Group,
}

/// Le fond d'une case et l'encre de ce qu'elle porte.
pub fn cell_colors(tk: &Tokens, cell: Cell, hot: bool) -> (Option<Color>, Color) {
    let c = &tk.c;
    match cell {
        Cell::Plain => (hot.then_some(c.raised), if hot { c.bright } else { c.text }),
        Cell::Group => (
            Some(if hot { tk.hover(c.panel) } else { c.panel }),
            if hot { c.bright } else { c.text },
        ),
    }
}

/// Le fond de la barre : celui de la fenetre, sans filet.
pub fn ground(cv: &mut Canvas<'_>, tk: &Tokens, r: R) {
    cv.fill_rect(r.x, r.y, r.w, r.h, tk.c.bg);
}

/// Le fond commun d'un groupe de cases (preset, instantane).
pub fn group(cv: &mut Canvas<'_>, tk: &Tokens, r: R) {
    rrect(cv, r.x, r.y, r.w, r.h, tk.r.ctl, tk.c.panel);
}

/// La case d'un controle ; rend l'encre.
pub fn cell(cv: &mut Canvas<'_>, tk: &Tokens, r: R, kind: Cell, hot: bool) -> Color {
    let (bg, ink) = cell_colors(tk, kind, hot);
    if let Some(bg) = bg {
        rrect(cv, r.x, r.y, r.w, r.h, tk.r.ctl, bg);
    }
    ink
}

/// Une icone au milieu de sa case.
pub fn icon(cv: &mut Canvas<'_>, icons: &mut IconCache, tk: &Tokens, r: R, ic: Icon, c: Color) {
    let z = tk.icon.lg;
    let k = z as f32 * 0.5;
    icons.draw(
        cv,
        ic,
        (r.x + r.w * 0.5 - k).round(),
        (r.cy() - k).round(),
        z,
        c,
        false,
    );
}

/// Un texte de la barre (12 / 400).
pub fn label(
    cv: &mut Canvas<'_>,
    text: &mut TextCache,
    tk: &Tokens,
    r: R,
    s: &str,
    c: Color,
    align: Align,
) {
    let f = tk.font(Role::Body);
    text.draw_in_t(cv, f.font, r.x, r.y, r.w, r.h, s, c, align, f.track);
}

/// Le titre de la fenetre (13 / 700), au debut de sa rangee ; `r` : la place
/// qu'il prend ([`TopBar::title_w`]).
pub fn title(cv: &mut Canvas<'_>, text: &mut TextCache, tk: &Tokens, r: R, s: &str) {
    let f = tk.font(Role::Title);
    let x = r.x + tk.sp.x2;
    let w = title_text_w(tk.scale, s) + 2.0;
    text.draw_in_t(
        cv,
        f.font,
        x,
        r.y,
        w,
        r.h,
        s,
        tk.c.bright,
        Align::Left,
        f.track,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Theme;

    #[test]
    fn the_measures_are_the_workstation_mockup() {
        let b = TopBar::at(1.0);
        assert_eq!((b.y(0), b.y(1)), (10.0, 42.0));
        assert_eq!((b.height(1), b.height(2)), (38.0, 70.0));
        // Les panneaux de l'une et les colonnes de l'autre : meme hauteur.
        assert_eq!(b.below(1), 44.0);
        // Autant d'air dessous que dessus.
        assert_eq!(b.below(1) - b.y(0) - b.cell, b.y(0));
        // Les jetons disent la meme chose.
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let tk = Tokens::of(&Theme::dark(scale));
            let b = TopBar::at(scale);
            assert_eq!((b.row, b.cell), (tk.h.bar, tk.h.lg), "{scale}");
            assert_eq!((b.gap, b.step), (tk.sp.x6, tk.sp.x4), "{scale}");
        }
    }
}
