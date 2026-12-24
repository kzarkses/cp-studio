//! Les trois caracteres de ROLL, vus par les vues : le signe, le nom, ce
//! qu'ils promettent. Le modele est dans `cp_fxc::rollkind` (un essai de
//! `cp_fxcview` tient les deux ensemble).

use cp_gfx::{Canvas, Color};

use crate::{Icon, IconCache};

/// La note, l'onde brisee, l'eclair (la maquette `RollKinds`), sur la grille
/// de 24 des icones ; les memes traces dans [`Icon`].
macro_rules! kind_path {
    (0) => {
        "M8 18.6V5l12-2.4v13M8 18.6a3 3 0 1 1-6 0 3 3 0 0 1 6 0zM20 15.6a3 3 0 1 1-6 0 3 3 0 0 1 6 0z"
    };
    (1) => {
        "M2 12h3L8 5l4 15 4-12 2.4 4H22"
    };
    (2) => {
        "M14 2L5 14h7l-2 9 9-13h-7z"
    };
}

pub const PATHS: [&str; 3] = [kind_path!(0), kind_path!(1), kind_path!(2)];

pub const ICONS: [Icon; 3] = [Icon::KindMusical, Icon::KindDesign, Icon::KindApocalypse];

pub const NAMES: [&str; 3] = ["Musical", "Sound design", "Apocalypse"];

pub const TIPS: [&str; 3] = [
    "Everything stays in key and in time",
    "The sound goes far, the notes and the rhythm stay",
    "Anything can move, the notes too",
];

/// Le signe du caractere `k` (0..2) a `size` px, coin en (x, y). `sw` :
/// l'epaisseur du trait sur la grille de 24 (2.6 ; 3 sur l'accent).
#[allow(clippy::too_many_arguments)]
pub fn draw(
    cv: &mut Canvas<'_>,
    icons: &mut IconCache,
    k: usize,
    x: f32,
    y: f32,
    size: f32,
    sw: f32,
    c: Color,
) {
    let px = size.max(6.0) as u16;
    icons.draw_glyph(cv, PATHS[k.min(2)], "", sw, x.round(), y.round(), px, c);
}
