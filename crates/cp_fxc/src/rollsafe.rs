//! LA SURETE DE ROLL (2026-12-23) : ce qu'un tirage ne doit pas prendre, et
//! jusqu'ou il peut aller sans perdre le son.
//!
//! La mesure (le vrai moteur, une sequence en 1/16) : tous les boutons tires
//! sur toute leur course, 98 % des tirages etaient muets. Une quarantaine de
//! boutons part a la fois, et un seul mauvais suffit. D'ou TROIS FAMILLES
//! ([`Safe`]) :
//! - JAMAIS : les niveaux et les reglages de jeu (Level, le retard et le
//!   maintien de l'ampli, la bande PLAY, la note de base, le comportement du
//!   pad, la sortie d'un effet). Cochees a la main (« Roll this », le petit
//!   carre), elles se tirent, dans leur portee sure s'il y en a une ;
//! - UNE PORTEE : l'attaque (selon la longueur du pas), la coupure, le
//!   palier, la velocite, le gate, la chance, un seuil... ;
//! - LIBRE : le reste (la forme, le desaccord, le bruit, la plupart des
//!   effets).
//!
//! La portee choisie a la main (« Roll range… ») remplace la sure. Ce qui
//! reste (deux boutons sages, muets ensemble) : l'oreille,
//! `crate::rollear`.

use crate::house::{Kind, is_aside};
use crate::rollall::{PadK, key};

/// Ce qu'un tirage peut faire d'un bouton.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Safe {
    /// Pas tire, sauf coche a la main ; alors, dans cette portee.
    Never(f64, f64),
    /// Tire dans cette portee (0..1 du bouton).
    Range(f64, f64),
    Free,
}

impl Safe {
    /// Tire quand rien n'a ete dit ?
    pub fn rolls(self) -> bool {
        !matches!(self, Safe::Never(..))
    }

    /// La meme, resserree sur [lo, hi] : ce qu'un caractere de ROLL en laisse
    /// ([`crate::rollkind`]). Rien de commun : la sienne.
    pub fn within(self, lo: f64, hi: f64) -> Safe {
        let (a, b) = match self {
            Safe::Never(..) => return self,
            Safe::Range(a, b) => (a, b),
            Safe::Free => (0.0, 1.0),
        };
        let (x, y) = (a.max(lo), b.min(hi));
        match x <= y {
            true => Safe::Range(x, y),
            false => self,
        }
    }

    /// Sa portee (aucune : toute la course).
    pub fn span(self) -> Option<(f64, f64)> {
        match self {
            Safe::Never(a, b) | Safe::Range(a, b) if a > 0.0 || b < 1.0 => Some((a, b)),
            _ => None,
        }
    }
}

/// Jamais, et toute la course s'il est coche.
const NEVER: Safe = Safe::Never(0.0, 1.0);

/// L'attaque la plus longue (secondes) pour des notes qui se suivent tous
/// les `step` : un tiers du pas ; sans sequenceur, 120 ms.
pub fn attack_max(step: Option<f64>) -> f64 {
    step.map_or(0.12, |s| s * 0.35).clamp(0.008, 0.4)
}

/// La position du bouton Attack de CP Source (`cp_source::time_s`) qui dure
/// `secs`.
fn attack_knob(secs: f64) -> f64 {
    ((secs - 0.001).max(0.0) / 5.0).cbrt().clamp(0.0, 1.0)
}

/// Un reglage de CP Source ; `step` : la duree d'un pas du sequenceur
/// (secondes), s'il joue.
pub fn src(i: usize, step: Option<f64>) -> Safe {
    use crate::rollall::{Sub, src_sub};
    use cp_source::{g, gen_of, p, x, x_of};
    if let Some((_, gi)) = gen_of(i) {
        return match gi {
            g::LEVEL => Safe::Never(0.45, 1.0),
            g::PITCH => Safe::Range(0.25, 0.75),
            g::START => Safe::Range(0.0, 0.6),
            g::LENGTH => Safe::Range(0.2, 1.0),
            g::DENSITY => Safe::Range(0.25, 1.0),
            _ => Safe::Free,
        };
    }
    if let Some((_, k)) = x_of(i) {
        return match k {
            x::BASE => Safe::Never(0.28, 0.66),
            x::FOLLOW | x::SNAP => NEVER,
            x::PAN => Safe::Range(0.2, 0.8),
            x::FINE => Safe::Range(0.35, 0.65),
            x::NOISE => Safe::Range(0.0, 0.75),
            x::FM => Safe::Range(0.0, 0.75),
            _ => Safe::Free,
        };
    }
    match i {
        p::LEVEL => Safe::Never(0.45, 0.85),
        p::AMP_DELAY => Safe::Never(0.0, 0.12),
        p::AMP_HOLD | p::AMP_SYNC => NEVER,
        p::VEL_AMP => NEVER,
        p::ATTACK => Safe::Range(0.0, attack_knob(attack_max(step))),
        p::DECAY => Safe::Range(0.2, 0.8),
        p::SUSTAIN => Safe::Range(0.25, 1.0),
        p::RELEASE => Safe::Range(0.0, 0.6),
        p::CUTOFF => cutoff(0),
        p::RESO => Safe::Range(0.0, 0.8),
        p::VEL_CUTOFF => Safe::Range(0.35, 0.65),
        p::DRONE_NOTE => Safe::Never(0.28, 0.66),
        i if src_sub(i) == Sub::Play => NEVER,
        _ => Safe::Free,
    }
}

/// La coupure sure, selon le type du filtre (`cp_source::FILTER_TYPE_NAMES`) :
/// ouverte pour un passe-bas, basse pour un passe-haut, entre les deux pour
/// un passe-bande. Mesure : le type tire sans elle perdait un son sur quatre
/// a lui seul.
pub fn cutoff(filter: usize) -> Safe {
    match filter {
        0 | 1 => Safe::Range(0.38, 1.0),
        2 => Safe::Range(0.12, 0.42),
        3 => Safe::Range(0.0, 0.32),
        _ => Safe::Free,
    }
}

/// Les reglages qui ne disent rien quand le filtre est sur OFF (DRIVE sature
/// avant lui).
pub const FILTER_KNOBS: [usize; 5] = {
    use cp_source::p;
    [p::CUTOFF, p::RESO, p::ENV, p::KEY_TRACK, p::VEL_CUTOFF]
};

/// Le reglage FILTER_TYPE dit-il OFF ?
pub fn filter_off(v: f64) -> bool {
    use cp_source::{FILTER_TYPE_NAMES, enum_index, p};
    enum_index(p::FILTER_TYPE, v) == Some(FILTER_TYPE_NAMES.len() - 1)
}

/// Les bornes sures des pas d'une voie du sequenceur, en valeurs brutes :
/// VEL, GATE et CHANCE ne descendent pas jusqu'a taire la note, OCT reste a
/// une octave.
pub fn lane(l: usize) -> Option<(f64, f64)> {
    use crate::seqclip::{CHANCE, GATE, OCT, VEL};
    match l {
        OCT => Some((-1.0, 1.0)),
        VEL => Some((55.0, 127.0)),
        GATE => Some((25.0, 100.0)),
        CHANCE => Some((75.0, 100.0)),
        _ => None,
    }
}

/// Un bouton du sequenceur (son curseur) : LO et HI d'une voie dans ses
/// bornes sures, la densite de TRIG au moins a 40 %, MUT peu (elle change
/// les pas toute seule), une octave de transposition ; la tenue et la force
/// des accords.
pub fn seq(p: usize) -> Safe {
    use crate::seqclip::{GATE, OCT, TRIG, VEL};
    match p {
        9 => return Safe::Range(0.25, 0.75),
        // Les accords : leur tenue et leur force s'entendent toujours.
        252 => return Safe::Range(0.35, 1.0),
        253 => return Safe::Range(0.45, 1.0),
        _ => {}
    }
    let Some(q) = p.checked_sub(20).filter(|q| *q < 9 * 22) else {
        return Safe::Free;
    };
    let (l, k) = (q / 22, q % 22);
    match (l, k) {
        (_, 18) => Safe::Range(0.0, 0.25),
        (_, 19) => Safe::Range(0.2, 1.0),
        (TRIG, 21) => Safe::Range(0.4, 1.0),
        (_, 20 | 21) => match lane(l) {
            Some((lo, hi)) => {
                let (a, b) = match l {
                    OCT => (-2.0, 2.0),
                    VEL => (1.0, 127.0),
                    GATE => (1.0, 100.0),
                    _ => (0.0, 100.0),
                };
                let n = |v: f64| (v - a) / (b - a);
                // LO dans la moitie basse, HI dans la moitie haute : ils ne
                // se croisent pas.
                let m = (lo + hi) / 2.0;
                if k == 20 {
                    Safe::Range(n(lo), n(m))
                } else {
                    Safe::Range(n(m), n(hi))
                }
            }
            None => Safe::Free,
        },
        _ => Safe::Free,
    }
}

/// Un bouton du pad : sa position se tire, pas son comportement (le
/// lissage, les vitesses).
pub fn pad(k: PadK) -> Safe {
    match k {
        PadK::X | PadK::Y => Safe::Free,
        _ => NEVER,
    }
}

/// Un bouton du systeme, par sa cle ; un parametre d'effet : [`house`] ou
/// [`named`].
pub fn of_key(k: &str, step: Option<f64>) -> Safe {
    match key::parse(k) {
        Some(key::Key::Src(i)) => src(i, step),
        Some(key::Key::Seq(p)) => seq(p),
        Some(key::Key::Pad(p)) => pad(p),
        _ => Safe::Free,
    }
}

/// Un curseur d'un effet maison (0-base), mesure un par un puis tous
/// ensemble (la sortie contre l'entree, le meme son).
pub fn house(k: Kind, p: usize) -> Safe {
    use Safe::Range;
    // Ce qu'il ecoute d'une autre piste se choisit dans la Session.
    if k.slider(p).is_some_and(|s| is_aside(&s.label)) {
        return Safe::Never(0.0, 1.0);
    }
    // Entre deux valeurs de son curseur (des dB).
    let at = |v: f64| k.norm(p, v);
    match (k, p) {
        (Kind::Bitcrusher, 0) => Range(0.2, 1.0),
        (Kind::Bitcrusher, 1) => Range(0.35, 1.0),
        (Kind::Compressor, 0) => Range(0.45, 1.0),
        (Kind::Compressor, 5) => Safe::Never(0.0, 0.7),
        (Kind::Distortion, 0) => Range(0.1, 1.0),
        (Kind::Distortion, 3) => Range(0.35, 1.0),
        (Kind::Distortion, 4) => Safe::Never(at(-6.0), at(3.0)),
        (Kind::Eq3, 0..=2) => Range(at(-8.0), at(8.0)),
        (Kind::Filter, 0) => Range(0.35, 1.0),
        (Kind::Filter, 3) => Range(0.0, 0.45),
        (Kind::Gain, 0) => Safe::Never(at(-6.0), at(6.0)),
        (Kind::Gain, 1) => Range(0.3, 0.7),
        (Kind::Gain, 3) => NEVER,
        (Kind::Gate, 0) => Range(0.0, 0.5),
        // Au-dela, l'echelle oscille seule, au niveau du son.
        (Kind::Ladder, 0) => Range(0.35, 0.9),
        (Kind::Ladder, 1) => Range(0.0, 0.84),
        (Kind::Limiter, 0) => Safe::Never(0.0, 0.35),
        (Kind::Limiter, 1) => Safe::Never(0.6, 1.0),
        (Kind::NonlinFilter, 0) => Range(0.35, 0.9),
        (Kind::PhaseDist, 1) => Range(0.3, 1.0),
        (Kind::Shaper, 3) => Range(0.35, 1.0),
        (Kind::Stereo, 1) => Safe::Never(at(-6.0), at(3.0)),
        (Kind::Stereo, 2) => Range(at(-12.0), 1.0),
        (Kind::Stereo, 3) => Range(0.3, 0.7),
        // Un gate se tire franc : ni ouvert tout du long, ni a moitie creuse.
        (Kind::TapeStop, 0) => Range(0.0, 0.4),
        (Kind::TranceGate, 0) => Range(0.0, 0.8),
        (Kind::TranceGate, 2) => Range(0.45, 0.85),
        (Kind::TranceGate, 4) => Range(0.35, 0.85),
        (Kind::TranceGate, 6) => Range(0.0, 0.65),
        (Kind::TranceGate, 7) => Range(0.6, 1.0),
        (Kind::Transient, 0) => Range(0.25, 0.75),
        (Kind::Transient, 3) => Safe::Never(at(-5.0), at(3.0)),
        _ => Safe::Free,
    }
}

/// Un parametre d'un autre effet, par son nom : la sortie, le contournement,
/// le dosage sec ou mouille ne se tirent pas. Le gain ou le niveau d'une
/// bande d'EQ, si (« Band 2 Gain », « Low Level ») : c'est le son.
pub fn named(name: &str) -> Safe {
    const OUT: [&str; 15] = [
        "bypass", "mute", "solo", "power", "delta", "output", "out", "volume", "vol", "makeup",
        "trim", "ceiling", "wet", "dry", "master",
    ];
    const LEVEL: [&str; 2] = ["gain", "level"];
    const BAND: [&str; 9] = [
        "band", "low", "mid", "high", "bass", "treble", "shelf", "osc", "lfo",
    ];
    let low = name.to_lowercase();
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let any = |set: &[&str]| words.iter().any(|w| set.contains(w));
    let band = any(&BAND) || words.iter().any(|w| w.chars().any(|c| c.is_ascii_digit()));
    if any(&OUT) || (any(&LEVEL) && !band) {
        NEVER
    } else {
        Safe::Free
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cp_source::{AMP_ENV, g, layer_param, layer_x, p, x};

    #[test]
    fn levels_and_playing_settings_are_never_taken() {
        for i in [
            p::LEVEL,
            layer_param(0, g::LEVEL),
            layer_param(2, g::LEVEL),
            p::AMP_DELAY,
            p::AMP_HOLD,
            p::AMP_SYNC,
            p::VEL_AMP,
            p::POLY,
            p::GLIDE,
            p::GATE,
            p::SCALE,
            layer_x(1, x::FOLLOW),
            layer_x(1, x::BASE),
        ] {
            assert!(!src(i, None).rolls(), "{}", cp_source::PARAMS[i].0);
        }
        for i in [
            p::SHAPE,
            p::DETUNE,
            p::CUTOFF,
            p::DRIVE,
            p::ATTACK,
            p::SUSTAIN,
            layer_x(0, x::NOISE),
            layer_x(0, x::COLOR),
        ] {
            assert!(src(i, None).rolls(), "{}", cp_source::PARAMS[i].0);
        }
        for k in [
            PadK::Smooth,
            PadK::MaxSpeed,
            PadK::WalkSpeed,
            PadK::FigSpeed,
        ] {
            assert!(!pad(k).rolls());
        }
        assert!(pad(PadK::X).rolls());
    }

    #[test]
    fn the_attack_follows_the_step() {
        let secs = |step: Option<f64>| match src(p::ATTACK, step) {
            Safe::Range(lo, hi) => {
                assert_eq!(lo, 0.0);
                cp_source::time_s(hi)
            }
            s => panic!("{s:?}"),
        };
        // 1/16 a 120 : 125 ms, une attaque d'au plus 44 ms.
        assert!((secs(Some(0.125)) - 0.04375).abs() < 1e-3);
        assert!(secs(Some(0.5)) > secs(Some(0.125)));
        assert!((secs(None) - 0.12).abs() < 1e-3);
        assert!((secs(Some(1e-4)) - 0.008).abs() < 1e-3);
    }

    /// Le son neuf est dans chaque portee sure : un tirage a 0 % ne bouge
    /// rien.
    #[test]
    fn every_default_is_inside_its_safe_range() {
        for (i, (name, def)) in cp_source::PARAMS.iter().enumerate() {
            if let (true, Some((lo, hi))) =
                (crate::rollall::src_rollable(i), src(i, Some(0.125)).span())
            {
                assert!(*def >= lo && *def <= hi, "{name} : {def} hors {lo}..{hi}");
                assert!(hi - lo > 0.05, "{name}");
            }
        }
        for k in crate::house::ALL {
            for s in k.sliders() {
                if let Some((lo, hi)) = house(k, s.n - 1).span() {
                    let d = k.norm_default(s.n - 1);
                    assert!(
                        d >= lo - 1e-9 && d <= hi + 1e-9,
                        "{k:?} {} : {d} hors {lo}..{hi}",
                        s.label
                    );
                }
            }
        }
        let _ = AMP_ENV;
    }

    /// Aucun caractere ne tire la cle d'un effet, ni un vu-metre.
    #[test]
    fn no_roll_touches_the_key() {
        let mut n = 0;
        for k in crate::house::ALL {
            for s in k.sliders().iter().filter(|s| is_aside(&s.label)) {
                for kind in crate::rollkind::KINDS {
                    assert!(
                        !crate::rollfx::safe(kind, k, s.n - 1).rolls(),
                        "{k:?} {}",
                        s.label
                    );
                    n += 1;
                }
            }
        }
        assert!(n >= 3 * 7 * 19, "{n}");
    }

    #[test]
    fn lo_and_hi_of_a_lane_never_cross() {
        for l in 0..9 {
            if let (Safe::Range(_, a), Safe::Range(b, _)) =
                (seq(20 + 22 * l + 20), seq(20 + 22 * l + 21))
            {
                assert!(a <= b + 1e-9, "voie {l}");
            }
        }
    }

    #[test]
    fn an_output_is_known_by_its_name() {
        for n in [
            "Output",
            "Output Gain",
            "Gain",
            "Wet",
            "Dry Mix",
            "Bypass",
            "Master Volume",
            "Level",
            "Delta",
        ] {
            assert!(!named(n).rolls(), "{n}");
        }
        for n in [
            "Band 1 Gain",
            "Low Level",
            "Mix",
            "Cutoff",
            "Outer Ring",
            "Drive",
            "Osc 2 Level",
        ] {
            assert!(named(n).rolls(), "{n}");
        }
    }
}
