//! NOS EFFETS ET LES TROIS CARACTERES DE ROLL ([`crate::rollkind`]) :
//!
//! - LE SENS d'un curseur ([`Sense`]) : une hauteur, une note, un accord, un
//!   temps, une vitesse. ROLL ne connaissait que des positions ; Musical a
//!   besoin de savoir qu'un « Pitch » se compte en demi-tons et un « Time »
//!   en divisions. [`musical`] rend les places justes d'un curseur ;
//! - LES PORTEES de Musical ([`safe`]) : jusqu'ou un curseur va sans sortir
//!   de la gamme ;
//! - LA TABLE ([`kinds`]) : a quels caracteres chaque effet appartient, et
//!   le sien (le premier : la moitie d'un lot au moins vient de la).
//!
//! LA MESURE (`tests/in_key.rs`, les vrais JSFX) decide de Musical : des
//! notes tenues et des accords de la gamme traversent l'effet, vingt-quatre
//! tirages Musical ; ce qui s'entend hors de la gamme et des harmoniques des
//! notes se compare au son sec. Ceux qui restent justes sont Musical, avec
//! les portees d'ici. Sound design et Apocalypse suivent la maquette. Les
//! marques de chaque effet, dans le menu, passent avant cette table
//! (`cp_fxlist::Store`).

use std::sync::OnceLock;

use crate::house::{self, Kind};
use crate::rollall::Ctx;
use crate::rollkind::RollKind;
use crate::rollsafe::{self, Safe};

/// Ce que la valeur d'un curseur veut dire, en musique.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sense {
    /// Un intervalle, en demi-tons.
    Interval,
    /// Une note (MIDI), qui porte un accord.
    Note,
    /// Une frequence qui chante : elle s'accorde.
    NoteHz,
    /// Un accord du Resonator.
    Chord,
    /// Un temps, en millisecondes.
    Ms,
    /// Une vitesse, en Hz : sa periode est un temps.
    Rate,
    /// Une liste de durees, en noires (0 : libre ; -1 : une mesure, -2 :
    /// deux).
    Beats(&'static [f64]),
}

/// Le sens du curseur `p` (0-base) ; aucun : une couleur, un dosage.
pub fn sense(k: Kind, p: usize) -> Option<Sense> {
    use Sense::*;
    Some(match (k, p) {
        (Kind::Pitch, 0) | (Kind::Granular, 3) | (Kind::Stutter, 5) => Interval,
        (Kind::Resonator, 0) => Note,
        (Kind::Resonator, 1) => Chord,
        (Kind::Comb, 0) | (Kind::RingMod, 0) => NoteHz,
        (Kind::Delay | Kind::Reverser, 0) => Ms,
        (Kind::Chorus | Kind::Ensemble | Kind::Flanger | Kind::Phaser | Kind::Tremolo, 0) => Rate,
        (Kind::Delay, 1) => Beats(&house::DELAY_BEATS),
        (Kind::Reverser, 1) => Beats(&house::REVERSER_BEATS),
        (Kind::Tremolo, 1) => Beats(&house::TREMOLO_BEATS),
        (Kind::TranceGate, 0) | (Kind::Stutter, 2) => Beats(&house::STEP_BEATS),
        (Kind::Stutter, 1) => Beats(&house::INTERVAL_BEATS),
        _ => return None,
    })
}

/// Un curseur qui deplace la hauteur du son : en Musical, ni une forme ni le
/// pad ne le menent (entre deux notes justes, tout est faux). Le temps d'un
/// retard en est un : il desaccorde ce qu'il rejoue.
pub fn moves_pitch(k: Kind, p: usize) -> bool {
    matches!(
        sense(k, p),
        Some(Sense::Interval | Sense::Note | Sense::NoteHz | Sense::Chord | Sense::Ms)
    ) || matches!(
        (k, p),
        (Kind::Pitch, 1) | (Kind::FreqShift, 0) | (Kind::TapeStop, 0) | (Kind::Delay, 1)
    )
}

/// Combien de valeurs un curseur a (une liste, des entiers) ; 0 : continu.
pub fn steps(k: Kind, p: usize) -> usize {
    static N: OnceLock<Vec<Vec<usize>>> = OnceLock::new();
    let all = N.get_or_init(|| {
        let of = |k: Kind| {
            let one = |s: &crate::jsfx::Slider| {
                let head = format!("slider{}:", s.n);
                let line = k.text().lines().find(|l| l.starts_with(&head));
                let list = line.is_some_and(|l| l.contains('{') || l.contains(",1>"));
                if list {
                    (s.hi - s.lo).round() as usize + 1
                } else {
                    0
                }
            };
            k.sliders().iter().map(one).collect()
        };
        house::ALL.map(of).to_vec()
    });
    let i = house::ALL.iter().position(|x| *x == k);
    let l = i.and_then(|i| all.get(i));
    l.and_then(|l| l.get(p)).copied().unwrap_or(0)
}

/// LES PLACES JUSTES d'un curseur (0..1) : les notes de la gamme, les
/// intervalles qui y restent, les divisions droites et pointees. Aucune :
/// son sens n'en demande pas.
pub fn musical(k: Kind, p: usize, ctx: &Ctx) -> Option<Vec<f64>> {
    let s = k.slider(p)?;
    let at = |v: f64| {
        let inside = v >= s.lo - 1e-9 && v <= s.hi + 1e-9;
        inside.then(|| s.norm(v)).flatten()
    };
    let hz = |m: i32| 440.0 * ((m as f64 - 69.0) / 12.0).exp2();
    let notes = || (0..=127).filter(|m| ctx.in_scale(*m, true));
    let out: Vec<f64> = match sense(k, p)? {
        Sense::Interval => (s.lo.ceil() as i32..=s.hi.floor() as i32)
            .filter(|st| ctx.shifts(*st))
            .filter_map(|st| at(st as f64))
            .collect(),
        Sense::Note => notes()
            .filter(|m| chord_for(*m, 0.0, ctx).is_some())
            .filter_map(|m| at(m as f64))
            .collect(),
        Sense::NoteHz => notes().filter_map(|m| at(hz(m))).collect(),
        // Un accord pose, jamais entre deux : lequel, `pair_chord` le dit.
        Sense::Chord => (0..house::CHORDS.len())
            .filter_map(|c| at(c as f64))
            .collect(),
        Sense::Ms => ctx
            .divisions()
            .into_iter()
            .filter_map(|t| at(t * 1000.0))
            .collect(),
        Sense::Rate => ctx
            .divisions()
            .into_iter()
            .filter_map(|t| at(1.0 / t))
            .collect(),
        Sense::Beats(l) => {
            let n = (l.len().max(2) - 1) as f64;
            let straight = |b: f64| b < 0.0 || (b >= SHORT && !is_triplet(b));
            l.iter()
                .enumerate()
                .filter(|(_, b)| **b != 0.0 && straight(**b))
                .map(|(i, _)| i as f64 / n)
                .collect()
        }
    };
    (!out.is_empty()).then_some(out)
}

/// La plus courte duree d'une liste en Musical, en noires : le 1/16.
const SHORT: f64 = 0.25;

/// Une duree en noires est-elle un triolet ?
fn is_triplet(b: f64) -> bool {
    let x = b * 32.0;
    (x - x.round()).abs() > 1e-6
}

/// L'accord du Resonator (0..6) qui reste dans la gamme sur la note `note`,
/// le plus proche de `want` ; aucun : cette note n'a pas sa quinte dans la
/// gamme.
pub fn chord_for(note: i32, want: f64, ctx: &Ctx) -> Option<usize> {
    let fits = |c: &[f64; 4]| c.iter().all(|st| ctx.in_scale(note + *st as i32, true));
    let far = |i: usize| (i as f64 - want).abs();
    (0..house::CHORDS.len())
        .filter(|&i| fits(&house::CHORDS[i]))
        .min_by(|a, b| far(*a).total_cmp(&far(*b)))
}

/// La portee d'un curseur en Musical : la sure, resserree pour que l'effet
/// reste dans la gamme ([`in_key`]).
pub fn tuned(k: Kind, p: usize) -> Safe {
    let s = rollsafe::house(k, p);
    let Some((lo, hi)) = in_key(k, p) else {
        return s;
    };
    // Les bornes sont dites dans l'unite du curseur.
    let (a, b) = (k.norm(p, lo), k.norm(p, hi));
    s.within(a.min(b), a.max(b))
}

/// La portee d'un curseur pour ce caractere. Un effet qui sort de la gamme ne
/// se tire pas en Musical, sauf choisi a la main (« Roll this »).
pub fn safe(kind: RollKind, k: Kind, p: usize) -> Safe {
    if kind != RollKind::Musical {
        return rollsafe::house(k, p);
    }
    let s = tuned(k, p);
    if mask(k) & kind.bit() != 0 {
        return s;
    }
    let (lo, hi) = s.span().unwrap_or((0.0, 1.0));
    Safe::Never(lo, hi)
}

/// CE QUI GARDE UN EFFET DANS LA GAMME (unites du curseur), mesure : un
/// balayage trop profond ou trop vite fait un vibrato faux (Chorus 45 %,
/// Flanger 49 %, Phaser 31 %, Ensemble 12 % sans ces bornes), une saturation
/// trop forte fait chanter les accords faux (Shaper 64 %, Distortion 11 %,
/// Ladder 11 %, NL Filter 6 %), un echantillonnage trop lent se replie
/// (Bitcrusher 14 %), un pitch desaccorde ou cousu court (Pitch 91 %).
fn in_key(k: Kind, p: usize) -> Option<(f64, f64)> {
    Some(match (k, p) {
        (Kind::Pitch, 1) => (-6.0, 6.0),
        (Kind::Pitch, 2) => (120.0, 1e9),
        (Kind::Chorus, 0) => (0.0, 1.0),
        (Kind::Chorus, 1) => (0.0, 60.0),
        (Kind::Flanger, 0) => (0.0, 1.0),
        (Kind::Flanger, 1) => (0.0, 55.0),
        (Kind::Phaser, 0) => (0.0, 2.0),
        (Kind::Ensemble, 0) => (0.0, 2.0),
        (Kind::Ladder, 1) => (0.0, 70.0),
        (Kind::Ladder | Kind::NonlinFilter, 2) => (0.0, 12.0),
        (Kind::NonlinFilter, 1) => (0.0, 70.0),
        (Kind::Bitcrusher, 1) => (5000.0, 1e9),
        (Kind::Distortion | Kind::Shaper, 0) => (0.0, 12.0),
        (Kind::Distortion | Kind::Shaper, 2) => (-40.0, 40.0),
        (Kind::Shaper, 1) => (0.0, 1.5),
        _ => return None,
    })
}

use RollKind::{Apocalypse as A, Design as D, Musical as M};

/// A quels caracteres un effet appartient ; le premier est le sien ([`own`]).
///
/// MUSICAL EST MESURE (`tests/in_key.rs`, 24 tirages, la part de l'energie
/// hors de la gamme au pire tirage) :
/// - moins de 1 % : Compressor, 3-Band EQ, Gain, Gate, Limiter, Stereo, Haas,
///   Resonator, Vowel, Delay, Disperser, Flanger, Comb, Shaper, Reverser,
///   Transient, Lo-Fi, Phaser, Bitcrusher, Chorus ;
/// - 1 a 3 % : Filter, Tremolo, Ladder, Distortion, Reverb, NL Filter,
///   Ensemble ;
/// - 5 a 8 % (les raies de leurs fronts et de leurs coutures) : Stutter,
///   Pitch, Trance Gate ;
/// - HORS de la gamme, un tirage sur trois ou plus, et aucune portee ne les y
///   tient sans les eteindre : Phase Distortion 22 %, Slew 44 %, Granular
///   45 %, Ring Mod 47 %, Frequency Shifter 64 %, Tape Stop 96 %.
///
/// Sound design et Apocalypse : la table de la maquette, etendue aux 36.
pub fn kinds(k: Kind) -> &'static [RollKind] {
    match k {
        Kind::Chorus | Kind::Ensemble | Kind::Phaser | Kind::Ladder | Kind::Resonator => &[M, D],
        Kind::Delay | Kind::Reverb => &[M, D, A],
        Kind::TranceGate => &[M, A],
        Kind::Tremolo | Kind::Gate | Kind::Limiter => &[M],
        Kind::Eq3
        | Kind::Flanger
        | Kind::LoFi
        | Kind::Vowel
        | Kind::Disperser
        | Kind::Stereo
        | Kind::Haas
        | Kind::Gain => &[D, M],
        Kind::Compressor
        | Kind::Transient
        | Kind::Filter
        | Kind::NonlinFilter
        | Kind::Comb
        | Kind::Distortion
        | Kind::Shaper
        | Kind::Pitch => &[D, A, M],
        Kind::PhaseDist | Kind::Granular => &[D, A],
        Kind::Slew => &[D],
        Kind::Bitcrusher | Kind::Stutter | Kind::Reverser => &[A, M],
        Kind::FreqShift | Kind::RingMod | Kind::TapeStop => &[A],
    }
}

/// Le caractere dont un effet fait la couleur : la moitie d'un lot au moins
/// vient des siens. Aucun : un outil (Gate, Limiter), il ne colore rien.
pub fn own(k: Kind) -> Option<RollKind> {
    match k {
        Kind::Gate | Kind::Limiter => None,
        _ => kinds(k).first().copied(),
    }
}

/// Les memes, en masque ([`RollKind::bit`]).
pub fn mask(k: Kind) -> u8 {
    kinds(k).iter().fold(0, |a, x| a | x.bit())
}

/// Le masque d'un effet tiers dont rien n'est dit : personne ne sait d'avance
/// s'il reste juste.
pub const THIRD: u8 = D.bit() | A.bit();
