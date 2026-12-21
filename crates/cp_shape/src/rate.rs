//! LA VITESSE D'UNE FORME, libre ou calee (21 decembre) : le bouton RATE (ou
//! TIME) mene les deux.
//!
//! « J'aimerais pouvoir changer la vitesse des LFO avec le bouton, meme en
//! sync : le bouton change et va de Hz a 1/2, 1/4, 1/4d... » (Cedric)
//!
//! - Calee, le bouton parcourt les trente divisions ([`Div`]) RANGEES PAR
//!   DUREE REELLE, de la plus lente a la plus rapide ([`ordered`] : 8 bars d,
//!   8 bars, 4 bars d, 8 bars t, ... 1/2, 1/4d, 1/2t, 1/4, 1/8d, 1/4t ...
//!   1/64t). Une mesure fait `bar` noires : en 4/4, `1 bar` vient avant
//!   `1/2d` ; en 2/4, `2 bars t` (2,67 noires) passe apres `1/2d` (3). Le
//!   bouton se pose sur un rang ([`knob_of`], [`div_at`]) : un geste saute de
//!   division en division.
//! - Libre, le bouton est celui de toujours (Hz de 0,01 a 1 kHz, ou la
//!   duree en ms).
//! - SYNC qu'on allume prend la division la plus proche de la vitesse (ou de
//!   la duree) au tempo du moment ([`sync_on`]) ; SYNC qu'on eteint prend la
//!   vitesse (ou la duree) de la division ([`sync_off`]) : rien ne saute.
//! - Les noms courts ([`label`]) : `1/4`, `1/4d`, `1/8t`, `1 bar`, `2 bars
//!   d`. Le texte d'une forme garde les noms longs ([`Div::name`]) ; les
//!   deux se relisent ([`Div::from_name`]).

use crate::model::{Div, HZ_MAX, HZ_MIN, MS_MAX, MS_MIN, Shape};

/// Les noms courts des divisions, dans l'ordre du curseur « Sync » du JSFX
/// (0 : libre).
pub const DIV_LABELS: [&str; 31] = [
    "Free", "1/64", "1/64d", "1/64t", "1/32", "1/32d", "1/32t", "1/16", "1/16d", "1/16t", "1/8",
    "1/8d", "1/8t", "1/4", "1/4d", "1/4t", "1/2", "1/2d", "1/2t", "1 bar", "1 bar d", "1 bar t",
    "2 bars", "2 bars d", "2 bars t", "4 bars", "4 bars d", "4 bars t", "8 bars", "8 bars d",
    "8 bars t",
];

/// Le nombre de divisions (les rangs du bouton cale vont de 0 a `COUNT - 1`).
pub const COUNT: usize = Div::COUNT as usize;

/// La division d'une forme calee quand rien d'autre ne la donne (le
/// double-clic du bouton cale) : une mesure.
pub const DEFAULT: Div = Div::BAR;

/// Le nom court d'une division (`1/4d`, `1/8t`, `2 bars`).
pub fn label(d: Div) -> &'static str {
    DIV_LABELS[d.index() as usize]
}

/// LES TRENTE DIVISIONS PAR DUREE REELLE, de la plus lente a la plus
/// rapide, une mesure faisant `bar` noires. Deux durees egales (`1 bar` et
/// `1/2d` en 3/4) : celle qui est la plus longue en 4/4 d'abord, puis le
/// rang du curseur.
pub fn ordered(bar: f64) -> [Div; COUNT] {
    let bar = if bar.is_finite() && bar > 0.0 {
        bar
    } else {
        4.0
    };
    let mut v: [Div; COUNT] = std::array::from_fn(|i| Div::new(i as u8 + 1).unwrap_or(Div::BAR));
    v.sort_by(|a, b| {
        b.beats(bar)
            .total_cmp(&a.beats(bar))
            .then(b.beats(4.0).total_cmp(&a.beats(4.0)))
            .then(a.index().cmp(&b.index()))
    });
    v
}

/// Le rang d'une division dans [`ordered`] (0 : la plus lente).
pub fn rank(d: Div, bar: f64) -> usize {
    ordered(bar).iter().position(|x| *x == d).unwrap_or(0)
}

/// La division au rang `r` (borne).
pub fn at_rank(r: usize, bar: f64) -> Div {
    ordered(bar)[r.min(COUNT - 1)]
}

/// La position (0..1) du bouton cale sur la division `d` : son rang, de la
/// plus lente (0) a la plus rapide (1).
pub fn knob_of(d: Div, bar: f64) -> f64 {
    rank(d, bar) as f64 / (COUNT - 1) as f64
}

/// La division d'une position du bouton cale : le rang le plus proche (un
/// geste saute de division en division).
pub fn div_at(v: f64, bar: f64) -> Div {
    let v = if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    };
    at_rank((v * (COUNT - 1) as f64).round() as usize, bar)
}

/// La duree d'une division en secondes, au tempo `bpm`.
pub fn seconds(d: Div, bar: f64, bpm: f64) -> f64 {
    d.beats(bar) * 60.0 / bpm.max(1.0)
}

/// La division la plus proche d'une duree en noires (au rapport : 1,4 noire
/// est plus pres de 1,5 que de 1) ; a egalite, la plus lente.
pub fn nearest(beats: f64, bar: f64) -> Div {
    let order = ordered(bar);
    if !(beats.is_finite() && beats > 0.0) {
        return DEFAULT;
    }
    let mut best = order[0];
    let mut bd = f64::INFINITY;
    for d in order {
        let e = (d.beats(bar) / beats).ln().abs();
        if e < bd - 1e-12 {
            bd = e;
            best = d;
        }
    }
    best
}

/// La duree d'une passe de la forme en noires, au tempo `bpm` : une boucle
/// libre `1 / hz` secondes, une forme qui s'arrete `ms` millisecondes.
fn pass_beats(s: &Shape, bpm: f64) -> f64 {
    let secs = if s.mode.loops() {
        1.0 / s.hz.max(HZ_MIN)
    } else {
        s.ms.max(MS_MIN) / 1000.0
    };
    secs * bpm.max(1.0) / 60.0
}

/// SYNC S'ALLUME : la division la plus proche de la vitesse libre (ou de la
/// duree) au tempo du moment. Une forme deja calee ne change pas.
pub fn sync_on(s: &mut Shape, bpm: f64, bar: f64) {
    if s.sync.is_none() {
        s.sync = Some(nearest(pass_beats(s, bpm), bar));
    }
}

/// SYNC S'ETEINT : la vitesse (ou la duree) de la division au tempo du
/// moment, bornee a la course libre. Une forme libre ne change pas.
pub fn sync_off(s: &mut Shape, bpm: f64, bar: f64) {
    let Some(d) = s.sync else { return };
    let secs = seconds(d, bar, bpm);
    if s.mode.loops() {
        s.hz = (1.0 / secs).clamp(HZ_MIN, HZ_MAX);
    } else {
        s.ms = (secs * 1000.0).clamp(MS_MIN, MS_MAX);
    }
    s.sync = None;
}
