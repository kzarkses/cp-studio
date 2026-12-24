//! Ce que montre une tranche de ses effets : nos effets en mini-appareils
//! (trois boutons), l'ecoute d'une autre piste, et ce qui peut ecouter.
//!
//! Rien ici ne parle a REAPER : le module lit, remplit ces rangees, et la vue
//! les dessine.

use cp_fxc::house::{self, Kind};
use cp_fxc::key;
use cp_gfx::Color;

/// Un petit bouton : son parametre, sa place (0..1), son defaut.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dial {
    pub p: usize,
    pub label: &'static str,
    pub v: f64,
    pub def: f64,
    /// L'arc part du milieu.
    pub bip: bool,
}

/// Comment un effet peut ecouter une autre piste.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Ears {
    /// Il ne sait pas.
    #[default]
    None,
    /// Un des notres : ses curseurs de cle (`cp_fxc::key`).
    House,
    /// Un tiers a quatre entrees ou plus : sa paire de sidechain.
    Pins,
    /// Un tiers a deux entrees : un de ses reglages suit l'autre piste (la
    /// modulation de REAPER).
    Follow,
}

/// L'effet ecoute une autre piste : la ligne sous lui.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct KeyRow {
    /// La colonne de la piste ecoutee (aucune : elle n'est pas dans la
    /// Session).
    pub src: Option<usize>,
    pub name: String,
    pub color: Color,
    /// Ce que l'autre piste bouge (« Volume »).
    pub what: String,
    /// Combien, -1..1, et comment on le lit (« -21 dB »).
    pub amount: f64,
    pub text: String,
    /// On n'entend que ce qu'il ecoute : l'oreille s'allume.
    pub listen: bool,
    /// Le bouton qu'elle pousse (son parametre) et de combien (0..1).
    pub push: Option<(usize, f64)>,
    /// Ou elle en est, 0..1, relu a chaque image.
    pub level: f32,
}

/// Un effet d'une tranche.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct FxRow {
    pub name: String,
    pub on: bool,
    /// Un des notres.
    pub kind: Option<Kind>,
    /// Ses boutons (trois au plus) ; aucun : une ligne.
    pub dials: Vec<Dial>,
    pub ears: Ears,
    pub key: Option<KeyRow>,
    /// Replie par l'utilisateur.
    pub fold: bool,
}

impl From<(String, bool)> for FxRow {
    fn from((name, on): (String, bool)) -> FxRow {
        FxRow {
            name,
            on,
            ..FxRow::default()
        }
    }
}

impl From<(&str, bool)> for FxRow {
    fn from((name, on): (&str, bool)) -> FxRow {
        FxRow::from((name.to_string(), on))
    }
}

/// Les trois boutons les plus utiles de chaque effet (des parametres de sa
/// fiche, `house::Spec::knobs`). Quand il ecoute, sa cible y est si elle le
/// peut : on voit l'arc bouger.
pub const fn best(kind: Kind) -> [usize; 3] {
    match kind {
        Kind::Bitcrusher => [0, 1, 3],
        Kind::Chorus | Kind::Flanger => [0, 1, 5],
        Kind::Comb => [0, 1, 4],
        Kind::Compressor => [0, 1, 3],
        Kind::Delay => [0, 2, 6],
        Kind::Disperser => [0, 1, 3],
        Kind::Distortion => [0, 3, 5],
        Kind::Eq3 => [0, 1, 2],
        Kind::Ensemble => [0, 1, 4],
        Kind::Filter => [0, 1, 3],
        Kind::FreqShift => [0, 1, 3],
        Kind::Gain => [0, 1, 2],
        Kind::Gate => [0, 4, 5],
        Kind::Granular => [1, 2, 6],
        Kind::Haas => [0, 1, 2],
        Kind::Ladder | Kind::NonlinFilter => [0, 1, 2],
        Kind::Limiter => [0, 1, 2],
        Kind::LoFi => [0, 1, 7],
        Kind::PhaseDist => [0, 1, 4],
        Kind::Phaser => [0, 1, 6],
        Kind::Pitch => [0, 1, 3],
        Kind::Resonator => [0, 1, 5],
        Kind::Reverb => [0, 1, 5],
        Kind::Reverser => [0, 2, 2],
        Kind::RingMod => [0, 1, 4],
        Kind::Shaper => [0, 3, 4],
        Kind::Slew => [0, 1, 2],
        Kind::Stereo => [0, 3, 4],
        Kind::Stutter => [0, 3, 6],
        Kind::TapeStop => [0, 1, 3],
        Kind::TranceGate => [2, 4, 7],
        Kind::Transient => [0, 1, 4],
        Kind::Tremolo => [0, 2, 3],
        Kind::Vowel => [0, 2, 3],
    }
}

/// Le nom d'un de nos effets dans une tranche : court, il s'y lit en entier.
pub fn nick(kind: Kind) -> &'static str {
    match kind {
        Kind::Comb => "Comb",
        Kind::Eq3 => "EQ 3",
        Kind::FreqShift => "Freq Shift",
        Kind::PhaseDist => "Phase Dist",
        Kind::Pitch => "Pitch",
        Kind::Slew => "Slew",
        Kind::Transient => "Transient",
        Kind::NonlinFilter => "Nonlinear",
        k => k.spec().title,
    }
}

/// Un nom de bouton qui tient sous un bouton de 26 px.
fn short(label: &'static str) -> &'static str {
    match label {
        "Threshold" => "Thresh",
        "Feedback" => "Feed",
        "Mono Bass" => "Mono",
        "Balance" => "Bal",
        l => l,
    }
}

/// Les boutons d'un de nos effets, lus par `get` (un parametre -> 0..1).
pub fn dials(kind: Kind, get: &dyn Fn(usize) -> f64) -> Vec<Dial> {
    let spec = kind.spec();
    let mut v: Vec<Dial> = Vec::with_capacity(3);
    for p in best(kind) {
        let Some(k) = spec.knobs.iter().find(|k| k.p == p) else {
            continue;
        };
        // Un temps cale : le bouton tient la division.
        let p = match k.sync {
            Some(q) if kind.value(q, get(q)).round() != 0.0 => q,
            _ => k.p,
        };
        if v.iter().any(|d| d.p == p) {
            continue;
        }
        v.push(Dial {
            p,
            label: short(k.label),
            v: get(p).clamp(0.0, 1.0),
            def: kind.norm_default(p),
            bip: k.bip,
        });
    }
    v
}

/// Ce que lit un bouton (« -18 dB »).
pub fn dial_text(kind: Kind, p: usize, v: f64) -> String {
    house::text(kind, p, kind.value(p, v))
}

/// La cible d'un cable lache sur un bouton : son rang dans
/// [`key::targets`].
pub fn target_of(kind: Kind, p: usize) -> Option<usize> {
    key::targets(kind)
        .iter()
        .position(|t| t.aim == key::Aim::Param(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Chaque effet a ses boutons, ils existent, et leur nom tient.
    #[test]
    fn every_house_effect_has_its_knobs() {
        for kind in house::ALL {
            let h = kind.spec().title;
            let d = dials(kind, &|p| kind.norm_default(p));
            assert!((2..=3).contains(&d.len()), "{h} : {}", d.len());
            for k in &d {
                assert!((0.0..=1.0).contains(&k.def), "{h} {}", k.label);
                assert!(k.label.len() <= 8, "{h} {}", k.label);
                assert!(!dial_text(kind, k.p, k.v).is_empty());
            }
        }
    }

    /// Une cible qu'un bouton montre se vise en lachant dessus.
    #[test]
    fn a_shown_target_can_be_aimed() {
        assert_eq!(target_of(Kind::Filter, 0), Some(0));
        assert_eq!(target_of(Kind::Reverb, 5), Some(1));
        assert_eq!(target_of(Kind::Compressor, 0), None);
    }
}
