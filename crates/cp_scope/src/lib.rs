//! Scope : voir le son. Neuf vues d'une ou deux sources (la maitre, une
//! piste), sans REAPER ni Windows.
//!
//! - [`Source`] : le son d'une source, pousse au fil de l'eau par le module,
//!   et ce qu'on en mesure (sonie, onde par mesure).
//! - [`View`] : la fenetre (la barre des pistes, les panneaux, le plein
//!   ecran) ; chaque geste rend des [`Act`].
//! - [`mini`] : les petites vues posees ailleurs (transport, tranche Master).
//!
//! LE CONTRAT : le module pousse le son (`Source::push`) puis, a l'image,
//! `View::advance` et `View::draw`. La vue ne demande jamais rien a REAPER.

#![allow(clippy::too_many_arguments)]

mod ana;
mod chrome;
mod fft;
mod lay;
pub mod mini;
mod px;
mod src;
mod tone;
mod view;
mod vis;

#[cfg(test)]
mod tests;

pub use src::{Beat, Source};
pub use view::View;

use cp_gfx::Color;

/// Les vues, dans l'ordre de leur palette (trois familles de trois).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Spectrum,
    Loudness,
    Goniometer,
    Wave,
    Spectrogram,
    Field,
    Notes,
    Terrain,
    Bloom,
}

impl Kind {
    pub const ALL: [Kind; 9] = [
        Kind::Spectrum,
        Kind::Loudness,
        Kind::Goniometer,
        Kind::Wave,
        Kind::Spectrogram,
        Kind::Field,
        Kind::Notes,
        Kind::Terrain,
        Kind::Bloom,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Kind::Spectrum => "Spectrum",
            Kind::Loudness => "Loudness",
            Kind::Goniometer => "Goniometer",
            Kind::Wave => "Wave",
            Kind::Spectrogram => "Spectrogram",
            Kind::Field => "Field",
            Kind::Notes => "Notes",
            Kind::Terrain => "Terrain",
            Kind::Bloom => "Bloom",
        }
    }
}

/// Une source qu'on peut regarder.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chip {
    /// 0 : la maitre ; sinon un numero stable donne par le module (jamais le
    /// rang de la piste, qui change).
    pub id: u32,
    pub name: String,
    /// `None` : l'accent du theme (la maitre), un gris (une piste sans
    /// couleur).
    pub color: Option<Color>,
    /// La piste choisie dans REAPER : sa case ne se cache jamais.
    pub selected: bool,
}

/// Ce que le module montre a la vue.
pub struct Data<'a> {
    /// La maitre d'abord, puis les pistes de haut en bas.
    pub chips: &'a [Chip],
    /// Une ou deux sources regardees : (l'`id` de sa case, son son). La
    /// premiere commande les vues qui n'en montrent qu'une.
    pub srcs: &'a [(u32, &'a Source)],
}

/// Ce qu'un geste demande au module.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    /// Regarder ces sources (une ou deux, l'ordre compte).
    Watch(Vec<u32>),
    /// La liste entiere des pistes, sous ce point (celles qui n'ont pas tenu
    /// dans la barre) ; `add` : par-dessus la premiere (Ctrl).
    Tracks {
        x: f32,
        y: f32,
        add: bool,
    },
    /// Entrer dans le plein ecran de l'ecran, ou en sortir.
    Full(bool),
    /// Ce que la vue garde a change ([`View::text`]) : l'ecrire.
    Keep,
    /// Le menu de la fenetre (ou elle vit), a ce point.
    PlaceMenu {
        x: f32,
        y: f32,
    },
    /// Son choix.
    PlacePick(u32),
    /// Remettre a zero la sonie totale et la crete.
    ResetLoudness,
    /// L'onglet de cette vue est tire hors de sa barre (la vue change de
    /// docker), un autre onglet est choisi, un onglet se ferme : les trois
    /// gestes de `cp_harmonyview`.
    DockGrab,
    DockSwitch(usize),
    DockClose(usize),
}
