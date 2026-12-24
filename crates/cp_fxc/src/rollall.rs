//! ROLL partout (la maquette `RollAll.dc.html`, validee) : chaque bouton de
//! la WorkStation peut etre tire, pas seulement les parametres suivis des
//! effets.
//!
//! - LA PORTEE : des zones (Effects, Source, Sequencer, Shapes, Macros, Pad,
//!   Chain) et leurs parties ([`Area`], [`Sub`]). Effects est l'axe B de
//!   ROLL, les parties de Chain sont les axes OR et BY : la pastille et le
//!   popover tiennent le meme interrupteur (rien ne change pour qui ne
//!   touchait qu'aux pastilles).
//! - L'INTENSITE (jusqu'ou un tirage s'eloigne de la valeur actuelle, celle
//!   de `Settings::intensity`), le NOMBRE de boutons par tirage, le MODE
//!   (Variation : « My sound » ; Fresh : « Anywhere »).
//! - LE CARACTERE ([`crate::rollkind`]) : Musical, Sound design, Apocalypse ;
//!   chacun a ses reglages, et dit ce qu'un tirage a le droit de faire.
//! - CHAQUE BOUTON ([`Knob`], par piste dans `Track::rk`, garde avec la
//!   piste) : tire ou non, verrouille, sa portee (deux bornes) et son
//!   montant. Un parametre d'effet garde le sens d'avant : il est tire s'il
//!   est suivi (ou s'il est d'un effet maison), sauf avis contraire.
//! - Musical cale sur les vraies lois : la gamme du sequenceur pour les
//!   hauteurs, les divisions du tempo pour les temps, les cases d'une liste
//!   (`cp_source::enum_value`), le sens de chaque curseur de nos effets
//!   ([`crate::rollfx`]). Une liste tombe toujours sur une case, un
//!   interrupteur sur 0 ou 1, une division sur une vraie division, quel que
//!   soit le mode ([`snap`]).
//! - L'HISTOIRE : les cinq derniers tirages, chacun un instantane de tout ce
//!   que ROLL peut toucher ([`History`]).
//!
//! Les cles des boutons ([`key`]) : un parametre d'effet garde la sienne
//! (« {GUID}#indice ») ; les effets du systeme ont une cle sans GUID
//! (« src:13 », « seq:4 », « shp:2:speed », « mac:3 », « pad:smooth ») : il
//! n'y en a qu'un par piste, et la cle survit a CP Source retiree puis
//! remise.

use std::collections::{BTreeMap, BTreeSet};

use cp_shape::{Div, Shape};

use crate::batch::{Batches, Tile};
use crate::model::{Pad, Track, pkey, split_pkey};
use crate::roll::{Axis, Rng, Settings};
use crate::rollear::Band;
use crate::rollkind::{RollKind, RollSets};
use crate::rollsafe::{self, Safe};
use crate::slots::shapes::{Field, from_knob, knob};

// ---------------------------------------------------------------------------
// La portee
// ---------------------------------------------------------------------------

/// Une zone de la portee, dans l'ordre du popover.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Area {
    Fx,
    Src,
    Seq,
    Shp,
    Mac,
    Pad,
    Chain,
}

pub const AREAS: [Area; 7] = [
    Area::Fx,
    Area::Src,
    Area::Seq,
    Area::Shp,
    Area::Mac,
    Area::Pad,
    Area::Chain,
];

impl Area {
    pub fn index(self) -> usize {
        self as usize
    }

    pub fn label(self) -> &'static str {
        match self {
            Area::Fx => "Effects",
            Area::Src => "Source",
            Area::Seq => "Sequencer",
            Area::Shp => "Shapes",
            Area::Mac => "Macros",
            Area::Pad => "Pad",
            Area::Chain => "Chain",
        }
    }

    /// Le nom court du resume (« Effects · Source · Seq »).
    pub fn short(self) -> &'static str {
        match self {
            Area::Seq => "Seq",
            a => a.label(),
        }
    }

    pub fn tip(self) -> &'static str {
        match self {
            Area::Fx => "The knobs of our effects and the tracked params of other effects",
            Area::Src => "The Source: its OSC, FILTER, AMP and PLAY bands",
            Area::Seq => "The sequencer: its lane knobs, and the steps themselves",
            Area::Shp => "The shapes: their points, their speed, their settings",
            Area::Mac => "The eight macros",
            Area::Pad => "The pad position and its knobs",
            Area::Chain => "The FX chain: its order and bypasses",
        }
    }

    /// Ses parties (aucune : la zone entiere).
    pub fn subs(self) -> &'static [Sub] {
        match self {
            Area::Src => &[Sub::Gen, Sub::Filter, Sub::Amp, Sub::Play],
            Area::Seq => &[Sub::Lanes, Sub::Steps],
            Area::Shp => &[Sub::Points, Sub::Rate, Sub::Set],
            Area::Chain => &[Sub::Order, Sub::Bypass],
            _ => &[],
        }
    }
}

/// Une partie d'une zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Sub {
    Gen,
    Filter,
    Amp,
    Play,
    Lanes,
    Steps,
    Points,
    Rate,
    Set,
    Order,
    Bypass,
}

pub const SUBS: [Sub; 11] = [
    Sub::Gen,
    Sub::Filter,
    Sub::Amp,
    Sub::Play,
    Sub::Lanes,
    Sub::Steps,
    Sub::Points,
    Sub::Rate,
    Sub::Set,
    Sub::Order,
    Sub::Bypass,
];

impl Sub {
    pub const fn bit(self) -> u16 {
        1 << self as u16
    }

    pub fn label(self) -> &'static str {
        match self {
            Sub::Gen => "OSC",
            Sub::Filter => "FILTER",
            Sub::Amp => "AMP",
            Sub::Play => "PLAY",
            Sub::Lanes => "LANES",
            Sub::Steps => "STEPS",
            Sub::Points => "POINTS",
            Sub::Rate => "RATE",
            Sub::Set => "SETTINGS",
            Sub::Order => "ORDER",
            Sub::Bypass => "BYPASS",
        }
    }

    pub fn tip(self) -> &'static str {
        match self {
            Sub::Gen => "The oscillators A, B, C",
            Sub::Filter => "The FILTER band",
            Sub::Amp => "The AMP envelope",
            Sub::Play => "The PLAY band: voices, glide, gate, scale",
            Sub::Lanes => "MUT, DICE, LO, HI of each lane, swing, transpose",
            Sub::Steps => "The step values (by the DICE of each lane)",
            Sub::Points => "The points of the shapes",
            Sub::Rate => "The speed of the shapes",
            Sub::Set => "Amount, smoothing, randomness",
            Sub::Order => "Shuffle the order of the FX (the OR axis)",
            Sub::Bypass => "Bypass FX at random (the BY axis)",
        }
    }

    pub fn area(self) -> Area {
        match self {
            Sub::Gen | Sub::Filter | Sub::Amp | Sub::Play => Area::Src,
            Sub::Lanes | Sub::Steps => Area::Seq,
            Sub::Points | Sub::Rate | Sub::Set => Area::Shp,
            Sub::Order | Sub::Bypass => Area::Chain,
        }
    }
}

/// Les parties allumees d'une ROLL neuve (la maquette) : GEN et FILTER de
/// la Source, les voies et les pas du sequenceur, les points et la vitesse
/// des formes. Leurs zones, elles, sont eteintes : rien ne change pour qui
/// n'ouvre pas les reglages.
pub const DEFAULT_SUBS: u16 = Sub::Gen.bit()
    | Sub::Filter.bit()
    | Sub::Lanes.bit()
    | Sub::Steps.bit()
    | Sub::Points.bit()
    | Sub::Rate.bit();

/// Comment un tirage bouge une valeur.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Autour de la valeur actuelle.
    Variation,
    /// N'importe ou dans la portee du bouton (l'intensite dit combien on
    /// s'y rend).
    Fresh,
}

pub const MODES: [Mode; 2] = [Mode::Variation, Mode::Fresh];

impl Mode {
    pub fn label(self) -> &'static str {
        match self {
            Mode::Variation => "My sound",
            Mode::Fresh => "Anywhere",
        }
    }

    pub fn tip(self) -> &'static str {
        match self {
            Mode::Variation => "Every roll turns around the sound you made",
            Mode::Fresh => "Anywhere in each knob's roll range",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Mode::Variation => "var",
            Mode::Fresh => "fresh",
        }
    }

    pub fn from_key(k: &str) -> Option<Mode> {
        MODES.into_iter().find(|m| m.key() == k)
    }
}

/// Les nombres de boutons par tirage (0 : tous ceux de la portee).
pub const COUNTS: [usize; 5] = [2, 4, 8, 16, 0];

impl Settings {
    /// Une zone allumee. Effects est l'axe B ; Chain, l'un de OR ou BY.
    pub fn area_on(&self, a: Area) -> bool {
        match a {
            Area::Fx => self.is_armed(Axis::Bases),
            Area::Chain => self.is_armed(Axis::Order) || self.is_armed(Axis::Bypass),
            a => self.areas & (1 << a.index()) != 0,
        }
    }

    /// Une partie allumee (sa zone a part). ORDER et BYPASS : les axes.
    pub fn sub_on(&self, s: Sub) -> bool {
        match s {
            Sub::Order => self.is_armed(Axis::Order),
            Sub::Bypass => self.is_armed(Axis::Bypass),
            s => self.subs & s.bit() != 0,
        }
    }

    /// Ce que ROLL tire : la zone allumee et, si elle en a, la partie.
    pub fn scope_on(&self, a: Area, s: Option<Sub>) -> bool {
        self.area_on(a) && s.is_none_or(|s| self.sub_on(s))
    }

    pub fn set_area(&mut self, a: Area, on: bool) {
        match a {
            Area::Fx => self.arm(Axis::Bases, on),
            Area::Chain => {
                self.arm(Axis::Order, on);
                self.arm(Axis::Bypass, on);
            }
            a => {
                if on {
                    self.areas |= 1 << a.index();
                    // Aucune partie : toutes (une zone vide ne tire rien).
                    if !a.subs().is_empty() && a.subs().iter().all(|x| !self.sub_on(*x)) {
                        a.subs().iter().for_each(|x| self.subs |= x.bit());
                    }
                } else {
                    self.areas &= !(1 << a.index());
                }
            }
        }
    }

    /// Une partie basculee ; l'allumer allume sa zone (la maquette).
    pub fn toggle_sub(&mut self, s: Sub) {
        let on = !self.sub_on(s);
        match s {
            Sub::Order => self.arm(Axis::Order, on),
            Sub::Bypass => self.arm(Axis::Bypass, on),
            s => {
                self.subs ^= s.bit();
                if on {
                    self.set_area(s.area(), true);
                }
            }
        }
    }

    /// « All » : chaque zone et chaque partie.
    pub fn scope_all(&mut self) {
        for a in AREAS {
            self.set_area(a, true);
        }
        for s in SUBS {
            if !self.sub_on(s) {
                self.toggle_sub(s);
            }
        }
    }

    /// « None » : chaque zone eteinte (les parties restent).
    pub fn scope_none(&mut self) {
        for a in AREAS {
            self.set_area(a, false);
        }
    }
}

// ---------------------------------------------------------------------------
// Chaque bouton
// ---------------------------------------------------------------------------

/// Ce que ROLL sait d'un bouton (le menu de chaque bouton).
#[derive(Clone, Debug, PartialEq)]
pub struct Knob {
    /// « Roll this » ; aucun : le defaut de sa sorte ([`default_in`]).
    pub include: Option<bool>,
    /// Jamais tire, quelle que soit la portee.
    pub lock: bool,
    /// La portee d'un tirage (0..1 du bouton).
    pub lo: f64,
    pub hi: f64,
    /// Combien il bouge, rapporte a l'intensite (0..1).
    pub amount: f64,
}

impl Default for Knob {
    fn default() -> Knob {
        Knob {
            include: None,
            lock: false,
            lo: 0.0,
            hi: 1.0,
            amount: 1.0,
        }
    }
}

impl Knob {
    pub fn is_default(&self) -> bool {
        *self == Knob::default()
    }

    /// Une portee plus petite que toute la course (l'arc ambre du bouton).
    pub fn narrowed(&self) -> bool {
        self.lo > 0.001 || self.hi < 0.999
    }

    pub fn included(&self, default_in: bool) -> bool {
        self.include.unwrap_or(default_in)
    }

    /// Tire par ce tirage : jamais verrouille ; choisi a la main (son petit
    /// carre, « Roll this »), il l'est meme si sa zone est hors de la portee
    /// (`scope`) ; sinon il suit la portee et le defaut de sa sorte.
    pub fn taken(&self, scope: bool, default_in: bool) -> bool {
        !self.lock
            && match self.include {
                Some(x) => x,
                None => scope && default_in,
            }
    }

    /// Tire par ROLL (s'il est dans la portee) : inclus et pas verrouille.
    pub fn rolls(&self, default_in: bool) -> bool {
        !self.lock && self.included(default_in)
    }
}

/// Un bouton est-il tire quand rien n'a ete dit ? Un parametre d'effet : s'il
/// est suivi ou d'un effet maison (le sens d'avant : ROLL tirait les
/// parametres suivis) ; tout autre bouton, oui. Sauf ceux que la surete
/// retire (`safe`, [`crate::rollsafe`] : les niveaux, les reglages de jeu).
pub fn default_in(key: &str, house: bool, tracked: bool, safe: Safe) -> bool {
    safe.rolls() && (!key::is_fx(key) || house || tracked)
}

impl Track {
    /// Ce que ROLL sait du bouton `k` (le defaut s'il n'en sait rien).
    pub fn knob(&self, k: &str) -> Knob {
        self.rk.get(k).cloned().unwrap_or_default()
    }

    pub fn knob_mut(&mut self, k: &str) -> &mut Knob {
        self.rk.entry(k.to_string()).or_default()
    }

    /// Un bouton revenu a son defaut n'a plus de ligne.
    fn tidy_knob(&mut self, k: &str) {
        if self.rk.get(k).is_some_and(Knob::is_default) {
            self.rk.remove(k);
        }
    }
}

/// Les parametres d'effets que les axes de ROLL (P, XY, N, R, MO) peuvent
/// toucher : ni verrouilles, ni sortis de ROLL par leur menu, ni une sortie
/// (`safe` : ce que [`crate::rollsafe`] en dit), sauf cochee a la main.
pub fn axis_pool(pool: &[String], t: &Track, safe: &dyn Fn(&str) -> Safe) -> Vec<String> {
    pool.iter()
        .filter(|k| {
            let n = t.knob(k);
            !n.lock && n.include.unwrap_or_else(|| safe(k).rolls())
        })
        .cloned()
        .collect()
}

/// Les sortes de bouton d'une forme (`Ctl::ShapeKnob` : 0..3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ShapeK {
    /// La vitesse (LOOP, TRIGGER), la duree (ONE-SHOT, SUSTAIN) ou la
    /// division.
    Speed,
    Amount,
    Smooth,
    Random,
}

pub const SHAPE_KS: [ShapeK; 4] = [
    ShapeK::Speed,
    ShapeK::Amount,
    ShapeK::Smooth,
    ShapeK::Random,
];

impl ShapeK {
    pub fn of(k: u8) -> ShapeK {
        SHAPE_KS[(k as usize).min(3)]
    }
    pub fn key(self) -> &'static str {
        match self {
            ShapeK::Speed => "speed",
            ShapeK::Amount => "amount",
            ShapeK::Smooth => "smooth",
            ShapeK::Random => "random",
        }
    }
}

/// Les boutons du pad.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum PadK {
    Smooth,
    MaxSpeed,
    WalkSpeed,
    WalkJitter,
    FigSpeed,
    FigSize,
    X,
    Y,
}

pub const PAD_KS: [PadK; 8] = [
    PadK::Smooth,
    PadK::MaxSpeed,
    PadK::WalkSpeed,
    PadK::WalkJitter,
    PadK::FigSpeed,
    PadK::FigSize,
    PadK::X,
    PadK::Y,
];

impl PadK {
    pub fn key(self) -> &'static str {
        match self {
            PadK::Smooth => "smooth",
            PadK::MaxSpeed => "maxs",
            PadK::WalkSpeed => "wspeed",
            PadK::WalkJitter => "wjit",
            PadK::FigSpeed => "fspeed",
            PadK::FigSize => "fsize",
            PadK::X => "x",
            PadK::Y => "y",
        }
    }
}

/// La position (0..1) d'un bouton du pad : la loi du bouton de la vue.
pub fn pad_get(p: &Pad, k: PadK) -> f64 {
    match k {
        PadK::Smooth => p.smooth,
        PadK::MaxSpeed => (p.max_speed - 0.1) / 9.9,
        PadK::WalkSpeed => (p.walk_speed - 0.1) / 9.9,
        PadK::WalkJitter => p.walk_jitter,
        PadK::FigSpeed => (p.fig_speed - 0.01) / 9.99,
        PadK::FigSize => (p.fig_size - 0.1) / 0.9,
        PadK::X => p.x,
        PadK::Y => p.y,
    }
    .clamp(0.0, 1.0)
}

/// L'inverse de [`pad_get`] (la position x / y : l'ancre suit).
pub fn pad_set(p: &mut Pad, k: PadK, v: f64) {
    let v = v.clamp(0.0, 1.0);
    match k {
        PadK::Smooth => p.smooth = v,
        PadK::MaxSpeed => p.max_speed = 0.1 + v * 9.9,
        PadK::WalkSpeed => p.walk_speed = 0.1 + v * 9.9,
        PadK::WalkJitter => p.walk_jitter = v,
        PadK::FigSpeed => p.fig_speed = 0.01 + v * 9.99,
        PadK::FigSize => p.fig_size = 0.1 + v * 0.9,
        PadK::X => {
            p.x = v;
            p.ax = v;
        }
        PadK::Y => {
            p.y = v;
            p.ay = v;
        }
    }
}

/// Les cles des boutons.
pub mod key {
    use super::{PAD_KS, PadK, SHAPE_KS, ShapeK};

    /// Ce qu'une cle nomme.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum Key {
        /// Un parametre d'effet (GUID, indice).
        Fx(String, usize),
        /// Un reglage de CP Source.
        Src(usize),
        /// Un bouton du sequenceur (son curseur).
        Seq(usize),
        /// Un pas du sequenceur (voie, pas).
        Step(usize, usize),
        /// Un bouton d'une forme (slot 1..16).
        Shape(usize, ShapeK),
        /// Les points d'une forme (slot 1..16).
        Points(usize),
        Mac(u8),
        Pad(PadK),
    }

    pub fn is_fx(k: &str) -> bool {
        k.starts_with('{')
    }
    pub fn src(p: usize) -> String {
        format!("src:{p}")
    }
    pub fn seq(p: usize) -> String {
        format!("seq:{p}")
    }
    pub fn step(l: usize, k: usize) -> String {
        format!("seq:step:{l}:{k}")
    }
    pub fn shape(n: usize, k: ShapeK) -> String {
        format!("shp:{n}:{}", k.key())
    }
    pub fn points(n: usize) -> String {
        format!("shp:{n}:points")
    }
    pub fn mac(n: u8) -> String {
        format!("mac:{n}")
    }
    pub fn pad(k: PadK) -> String {
        format!("pad:{}", k.key())
    }

    pub fn parse(k: &str) -> Option<Key> {
        if is_fx(k) {
            let (g, i) = crate::model::split_pkey(k)?;
            return Some(Key::Fx(g.to_string(), i));
        }
        let mut it = k.split(':');
        let head = it.next()?;
        let a = it.next()?;
        let b = it.next();
        let c = it.next();
        Some(match (head, b, c) {
            ("src", None, None) => Key::Src(a.parse().ok()?),
            ("seq", None, None) => Key::Seq(a.parse().ok()?),
            ("seq", Some(l), Some(s)) if a == "step" => Key::Step(l.parse().ok()?, s.parse().ok()?),
            ("shp", Some("points"), None) => Key::Points(a.parse().ok()?),
            ("shp", Some(f), None) => {
                Key::Shape(a.parse().ok()?, *SHAPE_KS.iter().find(|s| s.key() == f)?)
            }
            ("mac", None, None) => Key::Mac(a.parse().ok()?),
            ("pad", None, None) => Key::Pad(*PAD_KS.iter().find(|p| p.key() == a)?),
            _ => return None,
        })
    }
}

/// La zone et la partie d'un bouton.
pub fn place(k: &str) -> Option<(Area, Option<Sub>)> {
    use key::Key;
    Some(match key::parse(k)? {
        Key::Fx(..) => (Area::Fx, None),
        Key::Src(p) => (Area::Src, Some(src_sub(p))),
        Key::Seq(_) => (Area::Seq, Some(Sub::Lanes)),
        Key::Step(..) => (Area::Seq, Some(Sub::Steps)),
        Key::Shape(_, ShapeK::Speed) => (Area::Shp, Some(Sub::Rate)),
        Key::Shape(..) => (Area::Shp, Some(Sub::Set)),
        Key::Points(_) => (Area::Shp, Some(Sub::Points)),
        Key::Mac(_) => (Area::Mac, None),
        Key::Pad(_) => (Area::Pad, None),
    })
}

// ---------------------------------------------------------------------------
// CP Source : ses bandes, ses lois
// ---------------------------------------------------------------------------

/// La bande d'un reglage de CP Source (GEN, FILTER, AMP, PLAY).
pub fn src_sub(i: usize) -> Sub {
    use cp_source::{gen_of, p, x_of};
    match i {
        p::CUTOFF | p::RESO | p::DRIVE | p::ENV | p::FILTER_TYPE | p::KEY_TRACK | p::VEL_CUTOFF => {
            Sub::Filter
        }
        p::ATTACK
        | p::DECAY
        | p::SUSTAIN
        | p::RELEASE
        | p::LEVEL
        | p::AMP_DELAY
        | p::AMP_HOLD
        | p::AMP_SYNC
        | p::VEL_AMP => Sub::Amp,
        p::A_ON | p::B_ON | p::C_ON => Sub::Gen,
        i if cp_source::fm_of(i).is_some() => Sub::Gen,
        i if gen_of(i).is_some() || x_of(i).is_some() => Sub::Gen,
        _ => Sub::Play,
    }
}

/// Un reglage de CP Source que ROLL tire : un reglage de l'utilisateur
/// (`cp_source::is_user` : ni sortie, ni boite aux lettres, ni geste, ni la
/// piste d'atterrissage de hauteur), sauf la structure de l'instrument (le
/// mode d'une couche, une couche allumee, le chemin de sa FM, Notes ou Drone,
/// l'anti-repliement)
/// : un tirage ne fait pas taire le son.
pub fn src_rollable(i: usize) -> bool {
    use cp_source::{g, gen_of, is_user, p};
    is_user(i)
        && !gen_of(i).is_some_and(|(_, gi)| gi == g::MODE)
        && !matches!(i, p::A_ON | p::B_ON | p::C_ON | p::TRIGGER | p::ANTI_ALIAS)
        && cp_source::fm_of(i).is_none()
}

/// La loi d'un reglage de CP Source.
pub fn src_law(i: usize) -> Law {
    use cp_source::{bins, g, gen_of, is_toggle, p, steps, x, x_of};
    if is_toggle(i) {
        return Law::Toggle;
    }
    if let Some(n) = bins(i) {
        return Law::Bins(n);
    }
    if gen_of(i).is_some_and(|(_, gi)| gi == g::PITCH) {
        return Law::Semis {
            n: 49,
            st0: -24,
            abs: false,
        };
    }
    if x_of(i).is_some_and(|(_, k)| k == x::BASE) || i == p::DRONE_NOTE {
        return Law::Semis {
            n: 128,
            st0: 0,
            abs: true,
        };
    }
    if let Some(n) = steps(i) {
        return Law::Steps(n);
    }
    match i {
        p::ATTACK | p::DECAY | p::RELEASE => Law::Time(Time::SrcTime),
        p::AMP_DELAY | p::AMP_HOLD | p::GLIDE => Law::Time(Time::SrcDh),
        p::GATE_RATE => Law::Time(Time::GateHz),
        _ => Law::Cont,
    }
}

// ---------------------------------------------------------------------------
// Les lois et le calage
// ---------------------------------------------------------------------------

/// Ce qu'une valeur de bouton (0..1) veut dire.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Law {
    Cont,
    /// 0 ou 1.
    Toggle,
    /// Une liste de `n` cases : la case k s'ecrit `(k + 0.5) / n`.
    Bins(usize),
    /// `n` valeurs entieres : la k-ieme s'ecrit `k / (n - 1)`.
    Steps(usize),
    /// Les entiers de `lo` a `hi`, a leur place dans la course de REAPER (0 au
    /// milieu, [`crate::jsfx::course`]).
    Whole(i32, i32),
    /// `n` demi-tons entiers (`k / (n - 1)` vaut `st0 + k`) ; `abs` : une
    /// note (la gamme avec sa tonique), sinon un intervalle.
    Semis {
        n: usize,
        st0: i32,
        abs: bool,
    },
    /// Les 30 divisions de la synchro d'une forme (`cp_shape::Div`) : la case
    /// k (la division k + 1) s'ecrit `(k + 0.5) / 30`.
    Divs,
    /// Un temps, par sa loi : Musical le cale sur une division du tempo.
    Time(Time),
    /// Le curseur `p` d'un effet maison : une liste, des entiers, ou continu ;
    /// Musical le lit par son sens ([`crate::rollfx::musical`]).
    House {
        kind: crate::house::Kind,
        p: usize,
    },
}

/// Les lois de temps : ce qu'une position de bouton dure, en secondes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Time {
    /// Attaque, chute, relachement de CP Source (`cp_source::time_s`).
    SrcTime,
    /// Retard, maintien, glide de CP Source (`cp_source::dh_s`).
    SrcDh,
    /// La porte libre de CP Source : sa periode (`cp_source::gate_hz`).
    GateHz,
    /// La vitesse libre d'une forme : sa periode.
    ShapeHz,
    /// La duree libre d'une forme.
    ShapeMs,
}

impl Time {
    pub fn secs(self, v: f64) -> f64 {
        match self {
            Time::SrcTime => cp_source::time_s(v),
            Time::SrcDh => cp_source::dh_s(v),
            Time::GateHz => 1.0 / cp_source::gate_hz(v).max(1e-9),
            Time::ShapeHz => 1.0 / from_knob(Field::Rate, v).max(1e-9),
            Time::ShapeMs => from_knob(Field::Time, v) / 1000.0,
        }
    }
}

/// Ce que Musical connait de la piste : la gamme du sequenceur (les demi-tons
/// au-dessus de la tonique qui sont des degres), sa tonique, le tempo et la
/// mesure (en noires).
#[derive(Clone, Debug, PartialEq)]
pub struct Ctx {
    pub degrees: Vec<i32>,
    pub root: i32,
    pub bpm: f64,
    pub bar: f64,
}

impl Default for Ctx {
    /// Do majeur, 120, 4/4.
    fn default() -> Ctx {
        Ctx {
            degrees: vec![0, 2, 4, 5, 7, 9, 11],
            root: 0,
            bpm: 120.0,
            bar: 4.0,
        }
    }
}

impl Ctx {
    /// Ce demi-ton est-il un degre ? Une note se lit depuis la tonique, un
    /// intervalle depuis zero.
    pub fn in_scale(&self, st: i32, abs: bool) -> bool {
        let r = if abs { st - self.root } else { st }.rem_euclid(12);
        self.degrees.is_empty() || self.degrees.contains(&r)
    }

    /// Transposer de `st` demi-tons garde-t-il CHAQUE degre sur la gamme ?
    /// L'octave, toujours ; en majeur ou en mineur, rien d'autre.
    pub fn shifts(&self, st: i32) -> bool {
        self.degrees.iter().all(|d| self.in_scale(d + st, false))
    }

    /// Les divisions droites et pointees du tempo (1/64 a 8 mesures), en
    /// secondes.
    pub fn divisions(&self) -> Vec<f64> {
        let q = 60.0 / self.bpm.max(1.0);
        (1..=Div::COUNT)
            .filter(|i| in_time((i - 1) as usize))
            .filter_map(Div::new)
            .map(|d| d.beats(self.bar) * q)
            .collect()
    }
}

/// Une division juste pour Musical : droite ou pointee, pas un triolet. Le
/// rang (0..29) dans les divisions de `cp_shape::Div` : droite, pointee,
/// triolet, trois par trois.
fn in_time(k: usize) -> bool {
    k % 3 != 2
}

/// La plus proche de `v` parmi `cands` qui tombent dans [lo, hi] ; aucune
/// dedans : la plus proche du milieu de la portee (une liste tombe toujours
/// sur une case).
fn pick(cands: &[f64], v: f64, lo: f64, hi: f64) -> f64 {
    let near = |it: &mut dyn Iterator<Item = f64>, x: f64| {
        it.min_by(|a, b| (a - x).abs().total_cmp(&(b - x).abs()))
    };
    let eps = 1e-9;
    near(
        &mut cands
            .iter()
            .copied()
            .filter(|c| *c >= lo - eps && *c <= hi + eps),
        v,
    )
    .or_else(|| near(&mut cands.iter().copied(), (lo + hi) / 2.0))
    .unwrap_or(v)
}

/// La position ou un temps dure `secs` (la loi est monotone), si la portee
/// la contient.
fn solve(t: Time, secs: f64, lo: f64, hi: f64) -> Option<f64> {
    let (a, b) = (t.secs(lo), t.secs(hi));
    if secs < a.min(b) || secs > a.max(b) {
        return None;
    }
    let up = b >= a;
    let (mut x0, mut x1) = (lo, hi);
    for _ in 0..60 {
        let m = (x0 + x1) / 2.0;
        if (t.secs(m) < secs) == up {
            x0 = m;
        } else {
            x1 = m;
        }
    }
    Some((x0 + x1) / 2.0)
}

/// La valeur que `v` devient, dans [lo, hi], par la loi de son bouton : une
/// liste sur une case, un interrupteur sur 0 ou 1, des entiers sur un
/// entier, une division sur une division ; `musical` : une hauteur sur la
/// gamme (un intervalle, seulement s'il y laisse chaque degre), un temps sur
/// une division du tempo, une division droite ou pointee.
pub fn snap(law: Law, v: f64, lo: f64, hi: f64, musical: bool, ctx: &Ctx) -> f64 {
    let (lo, hi) = (lo.min(hi).clamp(0.0, 1.0), lo.max(hi).clamp(0.0, 1.0));
    let v = v.clamp(lo, hi);
    match law {
        Law::Cont => v,
        Law::Toggle => pick(&[0.0, 1.0], v, lo, hi),
        Law::Bins(n) => {
            let n = n.max(1);
            let c: Vec<f64> = (0..n).map(|k| (k as f64 + 0.5) / n as f64).collect();
            pick(&c, v, lo, hi)
        }
        Law::Steps(n) => {
            let d = n.max(2) as f64 - 1.0;
            let c: Vec<f64> = (0..n.max(2)).map(|k| k as f64 / d).collect();
            pick(&c, v, lo, hi)
        }
        Law::Whole(a, b) => {
            let u = crate::jsfx::course(f64::from(a), f64::from(b));
            let c: Vec<f64> = (a..=b).map(|k| u.norm(f64::from(k))).collect();
            pick(&c, v, lo, hi)
        }
        Law::Semis { n, st0, abs } => {
            let d = n.max(2) as f64 - 1.0;
            let all: Vec<(i32, f64)> = (0..n.max(2))
                .map(|k| (st0 + k as i32, k as f64 / d))
                .collect();
            let inside = |c: &f64| *c >= lo - 1e-9 && *c <= hi + 1e-9;
            let scale: Vec<f64> = all
                .iter()
                .filter(|(_, c)| inside(c))
                .filter(|(st, _)| match abs {
                    true => ctx.in_scale(*st, true),
                    false => ctx.shifts(*st),
                })
                .map(|x| x.1)
                .collect();
            if musical && !scale.is_empty() {
                pick(&scale, v, lo, hi)
            } else {
                let c: Vec<f64> = all.iter().map(|x| x.1).collect();
                pick(&c, v, lo, hi)
            }
        }
        Law::Divs => {
            let c: Vec<f64> = (0..Div::COUNT as usize)
                .filter(|k| !musical || in_time(*k))
                .map(|k| (k as f64 + 0.5) / Div::COUNT as f64)
                .collect();
            pick(&c, v, lo, hi)
        }
        Law::Time(t) => {
            if !musical {
                return v;
            }
            let c: Vec<f64> = ctx
                .divisions()
                .into_iter()
                .filter_map(|s| solve(t, s, lo, hi))
                .collect();
            if c.is_empty() { v } else { pick(&c, v, lo, hi) }
        }
        Law::House { kind, p } => {
            let juste = musical
                .then(|| crate::rollfx::musical(kind, p, ctx))
                .flatten()
                .unwrap_or_default();
            // Une portee choisie a la main ou rien n'est juste : la sienne.
            if juste.iter().any(|c| *c >= lo - 1e-9 && *c <= hi + 1e-9) {
                return pick(&juste, v, lo, hi);
            }
            match crate::rollfx::steps(kind, p) {
                0 | 1 => v,
                n => snap(Law::Steps(n), v, lo, hi, false, ctx),
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Un tirage
// ---------------------------------------------------------------------------

/// Un bouton qu'un tirage peut prendre.
#[derive(Clone, Debug, PartialEq)]
pub struct Cand {
    pub key: String,
    pub area: Area,
    pub sub: Option<Sub>,
    /// Sa valeur (0..1 du bouton).
    pub v: f64,
    pub law: Law,
    /// Tire quand rien n'a ete dit ([`default_in`]).
    pub default_in: bool,
    /// Une borne de plus que la sienne (la course des bases des effets).
    pub span: (f64, f64),
    /// La portee sure ([`crate::rollsafe`]) : celle d'un bouton dont la
    /// portee n'a pas ete choisie a la main.
    pub safe: Option<(f64, f64)>,
    /// Le parametre qu'un lien mene (cle du modele, celle de « Modulate ») :
    /// un parametre d'effet, sa cle ; un bouton du systeme, le reglage de
    /// son effet interne (la vue le pose, elle connait leurs GUID) ; aucun :
    /// pas une destination (le pad, une division calee). Les axes de
    /// modulation de ROLL (`crate::rollmod`) ne prennent que ceux-la.
    pub mkey: Option<String>,
    /// Sans effet, la piste reglee ainsi (la coupure d'un filtre eteint) : il
    /// se tire, mais ni MO ni XY ne le menent. Calee, la vitesse d'une forme
    /// en est : le bouton tire sa division, `mkey` est le reglage libre qui
    /// dort (un vieux lien y attend que la forme redevienne libre).
    pub mute: bool,
}

impl Cand {
    pub fn new(key: impl Into<String>, v: f64, law: Law) -> Cand {
        let key = key.into();
        let (area, sub) = place(&key).unwrap_or((Area::Fx, None));
        let mkey = key::is_fx(&key).then(|| key.clone());
        let safe = rollsafe::of_key(&key, None);
        Cand {
            key,
            area,
            sub,
            v: v.clamp(0.0, 1.0),
            law,
            default_in: safe.rolls(),
            span: (0.0, 1.0),
            safe: safe.span(),
            mkey,
            mute: false,
        }
    }

    /// Le meme, sa surete dite (un parametre d'effet, une attaque au pas).
    pub fn with_safe(mut self, s: Safe) -> Cand {
        self.default_in = self.default_in && s.rolls();
        self.safe = s.span();
        self
    }
}

/// Le bouton est-il tire par ce tirage (la portee, son menu) ?
pub fn eligible(c: &Cand, t: &Track, s: &Settings) -> bool {
    t.knob(&c.key)
        .taken(s.scope_on(c.area, c.sub), c.default_in)
}

/// La portee d'un bouton : la sienne si elle a ete choisie, sinon la sure,
/// dans sa borne de plus. Autour de sa valeur (Variation), une valeur posee a la main hors de la portee sure y reste permise : la nappe
/// de l'utilisateur garde sa longue attaque.
fn bounds(c: &Cand, k: &Knob, mode: Mode) -> (f64, f64) {
    let (a, b) = match c.safe {
        Some((lo, hi)) if !k.narrowed() && mode == Mode::Fresh => (lo, hi),
        Some((lo, hi)) if !k.narrowed() => (lo.min(c.v), hi.max(c.v)),
        _ => (k.lo.min(k.hi), k.lo.max(k.hi)),
    };
    let (sa, sb) = (c.span.0.min(c.span.1), c.span.0.max(c.span.1));
    let (lo, hi) = (a.max(sa), b.min(sb));
    if lo <= hi { (lo, hi) } else { (a, b) }
}

/// Ce qu'un bouton devient : autour de sa valeur (Variation), ou vers un
/// point de sa portee (Fresh), d'autant que l'intensite fois son montant ;
/// puis borne et cale ([`snap`]) selon le caractere.
pub fn roll_value(c: &Cand, k: &Knob, s: &Settings, ctx: &Ctx, rng: &mut Rng) -> f64 {
    let (lo, hi) = bounds(c, k, s.mode);
    let a = (s.intensity * k.amount).clamp(0.0, 1.0);
    let raw = match s.mode {
        Mode::Fresh => c.v + (lo + rng.f() * (hi - lo) - c.v) * a,
        Mode::Variation => c.v + (rng.f() * 2.0 - 1.0) * 0.5 * a * (hi - lo),
    };
    snap(c.law, raw, lo, hi, s.kind.in_key(c.area), ctx)
}

/// Les boutons d'un tirage : ceux de la portee, au hasard, autant que le
/// nombre le dit ; ce que chacun devient.
pub fn roll_knobs(
    cands: &[Cand],
    t: &Track,
    s: &Settings,
    ctx: &Ctx,
    rng: &mut Rng,
) -> Vec<(String, f64)> {
    let mut live: Vec<&Cand> = cands.iter().filter(|c| eligible(c, t, s)).collect();
    rng.shuffle(&mut live);
    let n = if s.count == 0 {
        live.len()
    } else {
        s.count.min(live.len())
    };
    live.into_iter()
        .take(n)
        .map(|c| (c.key.clone(), roll_value(c, &t.knob(&c.key), s, ctx, rng)))
        .collect()
}

/// Une voie du sequenceur, pour ses pas (les lois de `cp_fxcview::panels`).
#[derive(Clone, Debug, PartialEq)]
pub struct Lane {
    pub l: usize,
    /// Les pas joues (bruts).
    pub vals: Vec<f64>,
    /// La portee d'un tirage (brute) : LO et HI de la voie ; une voie a
    /// interrupteurs : `hi` est sa densite (la part des pas allumes).
    pub lo: f64,
    pub hi: f64,
    /// DICE (0..1) : jusqu'ou ROLL emmene les pas vers un nouveau tirage.
    pub dice: f64,
    pub bools: bool,
    pub int: bool,
}

impl Lane {
    /// Les bornes d'un pas tire : LO..HI de la voie, dans les sures
    /// ([`rollsafe::lane`]) ; une voie reglee toute hors des sures garde les
    /// siennes.
    pub fn span(&self) -> (f64, f64) {
        let (lo, hi) = (self.lo.min(self.hi), self.lo.max(self.hi));
        match rollsafe::lane(self.l) {
            Some((a, b)) if lo.max(a) <= hi.min(b) => (lo.max(a), hi.min(b)),
            _ => (lo, hi),
        }
    }
}

/// Un degre de la voie PITCH que Musical prefere : une fois sur deux ou
/// presque, la note voisine de l'accord de la tonique (1, 3, 5, 7 d'une
/// gamme de sept notes ; la tonique et le milieu d'une autre).
fn chord_tone(v: f64, lo: f64, hi: f64, ctx: &Ctx, rng: &mut Rng) -> f64 {
    let n = ctx.degrees.len() as i64;
    if n < 3 || !rng.chance(0.62) {
        return v;
    }
    let tone = |d: i64| {
        let r = d.rem_euclid(n);
        if n == 7 {
            r % 2 == 0
        } else {
            r == 0 || r == n / 2
        }
    };
    let (a, b) = (lo.ceil() as i64, hi.floor() as i64);
    (a..=b)
        .filter(|d| tone(*d))
        .min_by(|x, y| (*x as f64 - v).abs().total_cmp(&(*y as f64 - v).abs()))
        .map_or(v, |d| d as f64)
}

/// Les pas d'un tirage : (voie, pas, valeur brute). Chaque pas a sa chance
/// d'etre tire (plus l'intensite est grande, plus il y en a) ; il va vers
/// un nouveau tirage d'autant que l'intensite fois le DICE de sa voie, dans
/// LO..HI, entier ou interrupteur comme sa voie. Musical : la voie PITCH (des
/// degres, toujours dans la gamme) penche vers les notes de l'accord, un temps
/// fort s'eteint rarement.
pub fn roll_steps(
    lanes: &[Lane],
    s: &Settings,
    ctx: &Ctx,
    rng: &mut Rng,
) -> Vec<(usize, usize, f64)> {
    let musical = s.kind == RollKind::Musical;
    let p = 0.25 * s.intensity + 0.05;
    let mut out = Vec::new();
    for lane in lanes {
        let a = (s.intensity * lane.dice).clamp(0.0, 1.0);
        if a <= 0.0 {
            continue;
        }
        let (lo, hi) = lane.span();
        for (k, &v) in lane.vals.iter().enumerate() {
            if !rng.chance(p) {
                continue;
            }
            let nv = if lane.bools {
                if !rng.chance(a) {
                    continue;
                }
                let d = lane.hi.clamp(0.0, 1.0);
                let beat = musical && k % 4 == 0;
                if rng.chance(if beat { d.max(0.85) } else { d }) {
                    1.0
                } else {
                    0.0
                }
            } else {
                let t = match s.mode {
                    Mode::Fresh => v + (lo + rng.f() * (hi - lo) - v) * a,
                    _ => v + (rng.f() * 2.0 - 1.0) * 0.5 * a * (hi - lo),
                };
                let t = t.clamp(lo, hi);
                if lane.int {
                    let t = t.round().clamp(lo.ceil(), hi.floor().max(lo.ceil()));
                    match musical && lane.l == crate::seqclip::PITCH {
                        true => chord_tone(t, lo, hi, ctx, rng),
                        false => t,
                    }
                } else {
                    t
                }
            };
            if (nv - v).abs() > 1e-9 {
                out.push((lane.l, k, nv));
            }
        }
    }
    out
}

/// Le tour d'une forme (ms) : libre, calee (`beat_ms` : un temps), ou la
/// duree d'une forme d'un coup.
pub fn period_ms(s: &Shape, beat_ms: f64) -> f64 {
    let beat = if beat_ms > 0.0 { beat_ms } else { 500.0 };
    match s.sync {
        Some(d) => d.beats(4.0) * beat,
        None if s.mode.loops() => 1000.0 / s.hz.max(1e-9),
        None => s.ms,
    }
}

/// Le lissage le plus long (ms) qui laisse une forme bouger : un huitieme de
/// son tour (il lui garde les quatre cinquiemes de sa course ; un tour
/// entier la reduit a un sixieme).
pub fn smooth_max(s: &Shape, beat_ms: f64) -> f64 {
    (period_ms(s, beat_ms) / 8.0).min(Field::Smooth.range().1)
}

/// Le moins qu'un tirage laisse a l'AMOUNT d'une forme.
pub const AMOUNT_MIN: f64 = 0.5;
/// La vitesse (Hz) au-dela de laquelle une forme ne bouge plus un bouton, elle
/// le fait sonner : un lien n'y emmene pas une forme lente.
pub const MOVES_HZ: f64 = 30.0;
/// La vitesse (Hz) sous laquelle elle parait arretee : un tour de dix
/// secondes.
pub const STILL_HZ: f64 = 0.1;

/// Les boutons d'une forme (slot `n`) : sa vitesse (ou sa duree, ou sa
/// division), amount, le lissage, le hasard, en position de bouton. Leur
/// portee sure garde la forme en mouvement (mesure le 2026-12-24, tires sur
/// toute leur course : une forme ne sortait plus que 13 % de la sienne).
pub fn shape_cands(n: usize, s: &Shape, beat_ms: f64) -> Vec<Cand> {
    let within = |c: Cand, lo: f64, hi: f64| c.with_safe(rollsafe::Safe::Range(lo, hi));
    let speed = match s.sync {
        Some(d) => Cand {
            mute: true,
            ..Cand::new(
                key::shape(n, ShapeK::Speed),
                (d.index() as f64 - 0.5) / Div::COUNT as f64,
                Law::Divs,
            )
        },
        None if s.mode.loops() => Cand::new(
            key::shape(n, ShapeK::Speed),
            knob(Field::Rate, s.hz),
            Law::Time(Time::ShapeHz),
        )
        .with_safe(rollsafe::Safe::Range(
            knob(Field::Rate, STILL_HZ),
            knob(Field::Rate, MOVES_HZ),
        )),
        None => Cand::new(
            key::shape(n, ShapeK::Speed),
            knob(Field::Time, s.ms),
            Law::Time(Time::ShapeMs),
        ),
    };
    vec![
        speed,
        within(
            Cand::new(
                key::shape(n, ShapeK::Amount),
                knob(Field::Amount, s.amount),
                Law::Cont,
            ),
            AMOUNT_MIN,
            1.0,
        ),
        within(
            Cand::new(
                key::shape(n, ShapeK::Smooth),
                knob(Field::Smooth, s.smooth),
                Law::Cont,
            ),
            0.0,
            knob(Field::Smooth, smooth_max(s, beat_ms)),
        ),
        Cand::new(
            key::shape(n, ShapeK::Random),
            knob(Field::Random, s.random),
            Law::Cont,
        ),
    ]
}

/// La vitesse d'une forme qui tourne : libre (Hz) ou calee.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pace {
    Free(f64),
    Div(Div),
}

/// UNE VITESSE NEUVE selon le caractere : Musical, une division droite ou
/// pointee (du 1/16 a deux mesures) ; Sound design, une fois sur deux libre
/// (0,3 a 30 Hz) ; Apocalypse, trois fois sur quatre (0,5 a 30 Hz, et une
/// fois sur cinq jusqu'a 1 kHz : au-dela de [`MOVES_HZ`] on n'entend plus un
/// mouvement mais un timbre).
pub fn new_pace(kind: RollKind, rng: &mut Rng) -> Pace {
    const MUSICAL: [&str; 10] = [
        "1/16", "1/8", "1/8 D", "1/4", "1/4 D", "1/2", "1/2 D", "1 bar", "1 bar", "2 bars",
    ];
    const ANY: [&str; 10] = [
        "1/32", "1/16 T", "1/16", "1/8 T", "1/8", "1/8 D", "1/4", "1/2", "1 bar", "2 bars",
    ];
    let log = |rng: &mut Rng, a: f64, b: f64| (a.ln() + rng.f() * (b.ln() - a.ln())).exp();
    let free = match kind {
        RollKind::Musical => None,
        RollKind::Design => rng.chance(0.55).then(|| (0.3, kind.top_hz())),
        RollKind::Apocalypse => rng.chance(0.75).then(|| match rng.chance(0.2) {
            true => (MOVES_HZ, kind.top_hz()),
            false => (0.5, MOVES_HZ),
        }),
    };
    if let Some((a, b)) = free {
        return Pace::Free(log(rng, a, b));
    }
    let l = if kind == RollKind::Musical {
        MUSICAL
    } else {
        ANY
    };
    let name = l[rng.int(0, l.len() as i64 - 1) as usize];
    Div::from_name(name).map_or(Pace::Free(1.0), Pace::Div)
}

impl Pace {
    pub fn put(self, s: &mut Shape) {
        match self {
            Pace::Free(hz) => (s.sync, s.hz) = (None, hz),
            Pace::Div(d) => s.sync = Some(d),
        }
        s.validate();
    }
}

/// La vitesse tiree d'une forme qui tourne : Fresh en prend une neuve
/// ([`new_pace`], avec la chance de l'intensite) ; une forme libre que Musical
/// tire se cale sur la division la plus proche. Une portee choisie a la main,
/// ou une forme d'un coup : la valeur tiree.
fn roll_pace(s: &mut Shape, v: f64, kn: &Knob, st: &Settings, ctx: &Ctx, rng: &mut Rng) {
    if !s.mode.loops() || kn.narrowed() {
        shape_apply(s, ShapeK::Speed, v);
        return;
    }
    let a = (st.intensity * kn.amount).clamp(0.0, 1.0);
    if st.mode == Mode::Fresh && rng.chance(a) {
        new_pace(st.kind, rng).put(s);
        return;
    }
    shape_apply(s, ShapeK::Speed, v);
    if st.kind == RollKind::Musical && s.sync.is_none() {
        let beats = ctx.bpm.max(1.0) / 60.0 / s.hz.max(1e-9);
        let far = |d: &Div| (d.beats(ctx.bar) / beats).ln().abs();
        s.sync = (1..=Div::COUNT)
            .filter(|i| in_time((i - 1) as usize))
            .filter_map(Div::new)
            .min_by(|x, y| far(x).total_cmp(&far(y)));
        s.validate();
    }
}

/// Un bouton d'une forme pose a la position `v`.
pub fn shape_apply(s: &mut Shape, k: ShapeK, v: f64) {
    let v = v.clamp(0.0, 1.0);
    match k {
        ShapeK::Speed => match s.sync {
            Some(_) => {
                let i = ((v * Div::COUNT as f64).floor() as u8).min(Div::COUNT - 1) + 1;
                s.sync = Div::new(i).or(s.sync);
            }
            None if s.mode.loops() => s.hz = from_knob(Field::Rate, v),
            None => s.ms = from_knob(Field::Time, v),
        },
        ShapeK::Amount => s.amount = from_knob(Field::Amount, v),
        ShapeK::Smooth => s.smooth = from_knob(Field::Smooth, v),
        ShapeK::Random => s.random = from_knob(Field::Random, v),
    }
    s.validate();
}

/// La course qu'une forme tiree garde au moins (de ce qu'elle sort, 0..1).
pub const SWING_MIN: f64 = 0.4;

/// La course de ce que la forme sort, lissee et reglee (0..1) : son dessin
/// suivi sur deux tours, sans le hasard.
pub fn swing(s: &Shape, beat_ms: f64) -> f64 {
    const N: usize = 96;
    let dt = period_ms(s, beat_ms) / N as f64;
    let a = match s.smooth > 0.0 {
        true => 1.0 - (-dt / s.smooth).exp(),
        false => 1.0,
    };
    let mut y = s.value_at(0.0);
    let (mut lo, mut hi) = (f64::MAX, f64::MIN);
    for k in 0..2 * N {
        y += (s.value_at((k % N) as f64 / N as f64) - y) * a;
        if k >= N {
            (lo, hi) = (lo.min(y), hi.max(y));
        }
    }
    (hi - lo) * s.amount
}

/// UNE FORME TIREE BOUGE ENCORE : son lissage redescend a ce que sa vitesse
/// supporte ([`smooth_max`]) ; en Fresh, il baisse encore, puis AMOUNT monte,
/// jusqu'a [`SWING_MIN`]. `smooth`, `amount` : leurs boutons, s'ils se tirent
/// (une portee choisie a la main reste) ; `was` : le lissage deja la, que
/// Variation garde.
fn keep_moving(
    s: &mut Shape,
    smooth: Option<&Knob>,
    amount: Option<&Knob>,
    was: Option<f64>,
    beat_ms: f64,
) {
    let free = |k: Option<&Knob>| k.is_some_and(|k| !k.narrowed());
    if free(smooth) {
        s.smooth = s.smooth.min(smooth_max(s, beat_ms).max(was.unwrap_or(0.0)));
    }
    if was.is_some() {
        return;
    }
    if free(smooth) {
        for _ in 0..5 {
            if swing(s, beat_ms) >= SWING_MIN {
                break;
            }
            s.smooth /= 2.0;
        }
    }
    let now = swing(s, beat_ms);
    if free(amount) && now < SWING_MIN && now > 1e-6 {
        s.amount = (s.amount * SWING_MIN / now).min(1.0);
    }
}

/// Le dessin occupe au moins cette part de la hauteur.
const TALL: f64 = 0.8;

/// Etire un dessin trop plat (les hauteurs gardent leurs rapports).
fn stretch(pts: &mut [cp_shape::Point]) {
    let ys = |f: fn(f64, f64) -> f64, z: f64| pts.iter().map(|p| p.y).fold(z, f);
    let (lo, hi) = (ys(f64::min, 1.0), ys(f64::max, 0.0));
    let h = hi - lo;
    if h > 1e-6 && h < TALL {
        // Le milieu bouge le moins possible.
        let at = ((lo + hi - TALL) / 2.0).clamp(0.0, 1.0 - TALL);
        pts.iter_mut()
            .for_each(|p| p.y = (at + (p.y - lo) / h * TALL).clamp(0.0, 1.0));
    }
}

/// Agrandit un dessin trop plat autour de son premier point : les deux bouts
/// restent, aucune hauteur ne se coupe.
fn swell(pts: &mut [cp_shape::Point]) {
    let Some(e) = pts.first().map(|p| p.y) else {
        return;
    };
    let up = pts.iter().map(|p| p.y - e).fold(0.0, f64::max);
    let dn = pts.iter().map(|p| e - p.y).fold(0.0, f64::max);
    if up + dn < 1e-6 || up + dn >= TALL {
        return;
    }
    let room = |d: f64, most: f64| if d > 1e-9 { most / d } else { f64::MAX };
    let f = (TALL / (up + dn)).min(room(up, 1.0 - e)).min(room(dn, e));
    if f > 1.0 {
        let last = pts.len() - 1;
        pts[1..last]
            .iter_mut()
            .for_each(|p| p.y = (e + (p.y - e) * f).clamp(0.0, 1.0));
    }
}

/// UN DESSIN NEUF pour une forme qui tourne : des marches (4, 8 ou 16), ou
/// deux a six points poses sur les seiziemes, leurs courbes tirees ; la fin
/// rejoint le debut (la boucle ne saute pas, sauf entre deux marches). Son
/// mode, sa vitesse et ses reglages restent.
pub fn new_points(s: &mut Shape, rng: &mut Rng) {
    use cp_shape::{Point, Seg};
    let mut pts: Vec<Point> = Vec::new();
    if rng.chance(0.4) {
        let n = [4, 8, 16][rng.int(0, 2) as usize];
        // Des hauteurs franches (des huitiemes), jamais deux fois la meme.
        let mut last = -1;
        for i in 0..n {
            let mut v = rng.int(0, 8);
            if v == last {
                v = (v + 3) % 9;
            }
            last = v;
            pts.push(Point::step(i as f64 / n as f64, v as f64 / 8.0));
        }
        let end = pts[n as usize - 1].y;
        pts.push(Point::line(1.0, end));
    } else {
        let mut at: Vec<i64> = (1..16).collect();
        rng.shuffle(&mut at);
        at.truncate(rng.int(2, 6) as usize);
        at.sort_unstable();
        let first = rng.f();
        let mut y = first;
        let bend = |rng: &mut Rng| match rng.int(0, 3) {
            0 => Seg::LINE,
            1 => Seg::Sine(0.0),
            _ => Seg::Curve((rng.f() * 2.0 - 1.0) * 6.0),
        };
        pts.push(Point::new(0.0, first, bend(rng)));
        for x in at {
            // Un point s'ecarte vraiment du precedent : la forme bouge.
            let mut v = rng.f();
            if (v - y).abs() < 0.25 {
                v = if y > 0.5 { y - 0.45 } else { y + 0.45 };
            }
            y = v;
            pts.push(Point::new(x as f64 / 16.0, y, bend(rng)));
        }
        pts.push(Point::line(1.0, first));
    }
    stretch(&mut pts);
    s.set_points(&pts);
    s.validate();
}

/// Des formes neuves (le de de SHAPES) : le dessin et la vitesse de chaque
/// forme qui tourne ([`new_pace`], selon le caractere), sauf ce que son menu
/// verrouille ; `beat_ms` : un temps. Rend celles qui ont change.
pub fn new_shapes(
    list: &[(usize, Shape)],
    t: &Track,
    kind: RollKind,
    beat_ms: f64,
    rng: &mut Rng,
) -> Vec<(usize, Shape)> {
    let mut out = Vec::new();
    for (n, sh) in list.iter().filter(|(_, s)| s.mode.loops()) {
        let mut s = sh.clone();
        if t.knob(&key::points(*n)).rolls(true) {
            new_points(&mut s, rng);
        }
        if t.knob(&key::shape(*n, ShapeK::Speed)).rolls(true) {
            new_pace(kind, rng).put(&mut s);
        }
        if s != *sh {
            let kn = [ShapeK::Smooth, ShapeK::Amount].map(|k| t.knob(&key::shape(*n, k)));
            let [a, b] = [0, 1].map(|i| Some(&kn[i]).filter(|k| k.rolls(true)));
            keep_moving(&mut s, a, b, None, beat_ms);
            out.push((*n, s));
        }
    }
    out
}

/// Les points d'une forme tires. Fresh redessine une forme qui tourne
/// ([`new_points`], avec la chance de l'intensite) ; sinon c'est la
/// « variation » de leurs hauteurs, les deux bouts restent. Rend vrai si un
/// point a bouge.
pub fn roll_points(s: &mut Shape, st: &Settings, rng: &mut Rng) -> bool {
    let a = st.intensity.clamp(0.0, 1.0);
    if st.mode == Mode::Fresh && s.mode.loops() && rng.chance(a) {
        new_points(s, rng);
        return true;
    }
    let mut pts = s.points().to_vec();
    let n = pts.len();
    if n < 3 {
        return false;
    }
    let mut moved = false;
    for p in pts.iter_mut().take(n - 1).skip(1) {
        let y = match st.mode {
            Mode::Fresh => p.y + (rng.f() - p.y) * a,
            _ => p.y + (rng.f() * 2.0 - 1.0) * 0.5 * a,
        }
        .clamp(0.0, 1.0);
        if (y - p.y).abs() > 1e-9 {
            p.y = y;
            moved = true;
        }
    }
    if moved {
        if st.mode == Mode::Fresh {
            swell(&mut pts);
        }
        s.set_points(&pts);
        s.validate();
    }
    moved
}

/// Tout ce qu'un tirage peut prendre sur une piste (le module le lit de
/// REAPER, la vue de ses donnees).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct World {
    /// Les boutons (les effets, CP Source, le sequenceur, les formes, les
    /// macros, les boutons du pad).
    pub knobs: Vec<Cand>,
    pub lanes: Vec<Lane>,
    /// Les formes de la piste (slot 1..16).
    pub shapes: Vec<(usize, Shape)>,
    /// Le pad (sa position se tire dans sa zone).
    pub pad: Option<Pad>,
    /// Les effets du pool (BYPASS en compte un par effet, ORDER un).
    pub chain: usize,
    /// Les modulateurs de la piste que l'axe MO peut poser
    /// (`crate::rollmod::ModSrc`) : ses formes allumees (les siennes et les
    /// copies des globaux), ses sources de note, les voies SEQ A / B.
    pub sources: Vec<crate::rollmod::ModSrc>,
    /// La duree d'un temps (ms) : le tour d'une forme calee (0 : pas dite,
    /// 120 a la minute).
    pub beat_ms: f64,
}

/// Ce qu'un tirage change.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    /// Les boutons (cle, position) ; ceux des formes sont dans `shapes`.
    pub knobs: Vec<(String, f64)>,
    /// Les pas (voie, pas, valeur brute).
    pub steps: Vec<(usize, usize, f64)>,
    /// Les formes changees (slot, forme).
    pub shapes: Vec<(usize, Shape)>,
    /// La nouvelle position du pad.
    pub pad: Option<(f64, f64)>,
}

impl Plan {
    pub fn is_empty(&self) -> bool {
        self.knobs.is_empty()
            && self.steps.is_empty()
            && self.shapes.is_empty()
            && self.pad.is_none()
    }
}

/// La position du pad tiree dans sa zone (ses boutons X et Y : leur menu).
fn roll_pad(p: &Pad, t: &Track, s: &Settings, ctx: &Ctx, rng: &mut Rng) -> Option<(f64, f64)> {
    let z = p.zone_ordered();
    let mut out = (p.x, p.y);
    let mut moved = false;
    for (k, v, span) in [(PadK::X, p.x, (z[0], z[1])), (PadK::Y, p.y, (z[2], z[3]))] {
        let c = Cand {
            span,
            ..Cand::new(key::pad(k), v, Law::Cont)
        };
        let kn = t.knob(&c.key);
        if !kn.taken(s.scope_on(Area::Pad, None), true) {
            continue;
        }
        let nv = roll_value(&c, &kn, s, ctx, rng);
        if k == PadK::X {
            out.0 = nv;
        } else {
            out.1 = nv;
        }
        moved = true;
    }
    moved.then_some(out)
}

/// Le type du filtre de CP Source et sa coupure vont ensemble : la coupure
/// tombe dans la portee sure du type tire ; un type que la coupure en place
/// (verrouillee, hors de la portee) ferait taire n'est pas pris.
fn pair_filter(
    cands: &[Cand],
    t: &Track,
    s: &Settings,
    ctx: &Ctx,
    rng: &mut Rng,
    rolled: &mut Vec<(String, f64)>,
) {
    use cp_source::p;
    let (tk, ck) = (key::src(p::FILTER_TYPE), key::src(p::CUTOFF));
    let find = |k: &str| cands.iter().find(|c| c.key == k);
    let (Some(ty), Some(cut)) = (find(&tk), find(&ck)) else {
        return;
    };
    let index = |v: f64| cp_source::enum_index(p::FILTER_TYPE, v).unwrap_or(0);
    let to = rolled.iter().find(|r| r.0 == tk).map(|r| r.1);
    let now = index(to.unwrap_or(ty.v));
    let span = s.kind.cutoff(now).span();
    let kn = t.knob(&ck);
    let changed = now != index(ty.v);
    match rolled.iter_mut().find(|r| r.0 == ck) {
        // Une portee choisie a la main reste la sienne.
        Some(_) if kn.narrowed() => {}
        Some(r) => {
            let mut c = cut.clone();
            c.safe = span;
            if let (true, Some((lo, hi))) = (changed, span) {
                c.v = c.v.clamp(lo, hi);
            }
            r.1 = roll_value(&c, &kn, s, ctx, rng);
        }
        None => {
            let out = span.is_some_and(|(lo, hi)| cut.v < lo || cut.v > hi);
            if changed && out {
                rolled.retain(|r| r.0 != tk);
            }
        }
    }
}

/// L'accord et la note du Resonator vont ensemble en Musical : l'accord tire
/// (ou celui qui est la, s'il peut bouger) devient celui de la gamme sur cette
/// note ; verrouille, c'est la note qui reste.
fn pair_chord(cands: &[Cand], t: &Track, s: &Settings, ctx: &Ctx, rolled: &mut Vec<(String, f64)>) {
    use crate::house::Kind::Resonator;
    let of = |p: usize| move |c: &&Cand| c.law == Law::House { kind: Resonator, p };
    for note in cands.iter().filter(of(0)) {
        let Some((g, _)) = crate::model::split_pkey(&note.key) else {
            continue;
        };
        let ck = crate::model::pkey(g, 1);
        let Some(chord) = cands.iter().filter(of(1)).find(|c| c.key == ck) else {
            continue;
        };
        let to = |k: &str| rolled.iter().position(|r| r.0 == k);
        let (n, c) = (to(&note.key), to(&ck));
        if n.is_none() && c.is_none() {
            continue;
        }
        let raw = |p: usize, i: Option<usize>, x: &Cand| {
            Resonator.value(p, i.map_or(x.v, |i| rolled[i].1))
        };
        let (midi, want) = (raw(0, n, note).round() as i32, raw(1, c, chord));
        let kn = t.knob(&ck);
        let Some(fits) = crate::rollfx::chord_for(midi, want, ctx) else {
            continue;
        };
        if kn.narrowed() || (fits as f64 - want).abs() < 1e-6 {
            continue;
        }
        let v = Resonator.norm(1, fits as f64);
        match c {
            Some(i) => rolled[i].1 = v,
            None if eligible(chord, t, s) => rolled.push((ck, v)),
            None => rolled.retain(|r| r.0 != note.key),
        }
    }
}

/// Un tirage entier : les boutons de la portee (le nombre, l'intensite, le
/// mode, le menu de chacun), les pas, les points des formes, le pad.
/// `fx_only` : seulement la zone Effects (l'axe B tire seul).
pub fn plan(w: &World, t: &Track, s: &Settings, ctx: &Ctx, rng: &mut Rng, fx_only: bool) -> Plan {
    let cands: Vec<Cand> = w
        .knobs
        .iter()
        .filter(|c| !fx_only || c.area == Area::Fx)
        .cloned()
        .collect();
    let mut rolled = roll_knobs(&cands, t, s, ctx, rng);
    pair_filter(&cands, t, s, ctx, rng, &mut rolled);
    if s.kind == RollKind::Musical {
        pair_chord(&cands, t, s, ctx, &mut rolled);
    }
    let mut out = Plan::default();
    let mut by_shape: BTreeMap<usize, Vec<(ShapeK, f64)>> = BTreeMap::new();
    for (k, v) in rolled {
        match key::parse(&k) {
            Some(key::Key::Shape(n, sk)) => by_shape.entry(n).or_default().push((sk, v)),
            _ => out.knobs.push((k, v)),
        }
    }
    if fx_only {
        return out;
    }
    let points = s.scope_on(Area::Shp, Some(Sub::Points));
    for (n, sh) in &w.shapes {
        let mut s2 = sh.clone();
        for (sk, v) in by_shape.get(n).into_iter().flatten() {
            match sk {
                ShapeK::Speed => {
                    let kn = t.knob(&key::shape(*n, *sk));
                    roll_pace(&mut s2, *v, &kn, s, ctx, rng);
                }
                _ => shape_apply(&mut s2, *sk, *v),
            }
        }
        if points && t.knob(&key::points(*n)).rolls(true) {
            roll_points(&mut s2, s, rng);
        }
        if s2 != *sh {
            let set = s.scope_on(Area::Shp, Some(Sub::Set));
            let kn = [ShapeK::Smooth, ShapeK::Amount].map(|k| t.knob(&key::shape(*n, k)));
            let [a, b] = [0, 1].map(|i| Some(&kn[i]).filter(|k| k.taken(set, true)));
            let was = (s.mode != Mode::Fresh).then_some(sh.smooth);
            keep_moving(&mut s2, a, b, was, w.beat_ms);
            out.shapes.push((*n, s2));
        }
    }
    if s.scope_on(Area::Seq, Some(Sub::Steps)) {
        out.steps = roll_steps(&w.lanes, s, ctx, rng);
    }
    if let Some(p) = &w.pad {
        out.pad = roll_pad(p, t, s, ctx, rng);
    }
    out
}

/// Combien de choses chaque zone tire (le popover), en comptant ses parties
/// allumees : des boutons, des pas, des points.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Count {
    pub per_area: [usize; 7],
    /// Dans la portee (les zones allumees).
    pub total: usize,
}

impl Count {
    /// Combien un tirage en prend (« 4 / 37 »).
    pub fn per_roll(&self, s: &Settings) -> usize {
        if s.count == 0 {
            self.total
        } else {
            s.count.min(self.total)
        }
    }
}

pub fn count(w: &World, t: &Track, s: &Settings) -> Count {
    let mut c = Count::default();
    // Les boutons choisis a la main dans une zone eteinte : tires aussi.
    let mut chosen = 0;
    for k in &w.knobs {
        let kn = t.knob(&k.key);
        if kn.taken(k.sub.is_none_or(|x| s.sub_on(x)), k.default_in) {
            c.per_area[k.area.index()] += 1;
            chosen += usize::from(!s.area_on(k.area) && kn.include == Some(true));
        }
    }
    if s.sub_on(Sub::Steps) {
        c.per_area[Area::Seq.index()] += w
            .lanes
            .iter()
            .filter(|l| l.dice > 0.0)
            .map(|l| l.vals.len())
            .sum::<usize>();
    }
    if s.sub_on(Sub::Points) {
        c.per_area[Area::Shp.index()] += w
            .shapes
            .iter()
            .filter(|(n, _)| t.knob(&key::points(*n)).rolls(true))
            .map(|(_, sh)| sh.points().len().saturating_sub(2))
            .sum::<usize>();
    }
    if w.pad.is_some() {
        c.per_area[Area::Pad.index()] += [PadK::X, PadK::Y]
            .iter()
            .filter(|k| t.knob(&key::pad(**k)).rolls(true))
            .count();
    }
    if s.sub_on(Sub::Order) && w.chain > 1 {
        c.per_area[Area::Chain.index()] += 1;
    }
    if s.sub_on(Sub::Bypass) {
        c.per_area[Area::Chain.index()] += w.chain;
    }
    c.total = AREAS
        .iter()
        .filter(|a| s.area_on(**a))
        .map(|a| c.per_area[a.index()])
        .sum::<usize>()
        + chosen;
    c
}

// ---------------------------------------------------------------------------
// Les gestes du menu et du popover
// ---------------------------------------------------------------------------

/// Un changement venu du menu d'un bouton ou des reglages de ROLL.
#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    /// « Roll this » bascule (le defaut de sa sorte : [`default_in`]).
    Include {
        key: String,
        default_in: bool,
    },
    /// Le petit carre d'un bouton : pris ou laisse. `on` : ce tirage le
    /// prend-il (avant le clic) ; `natural` : le prendrait-il sans que rien
    /// n'ait ete dit (sa zone, le defaut de sa sorte). Le cadenas saute.
    Pick {
        key: String,
        on: bool,
        natural: bool,
    },
    Lock(String),
    Range {
        key: String,
        lo: f64,
        hi: f64,
    },
    Amount {
        key: String,
        v: f64,
    },
    /// Une zone allumee ou eteinte, une partie basculee, tout, rien.
    Area(Area),
    Sub(Sub),
    All,
    None,
    Intensity(f64),
    Count(usize),
    Mode(Mode),
    LockTouched,
    /// Un caractere choisi ; son intensite (choisi ou non) ; ses reglages
    /// d'origine.
    Kind(RollKind),
    KindAmount(RollKind, f64),
    KindReset(RollKind),
    /// Les effets neufs du caractere present : poses ou non, combien (0 :
    /// aucun).
    FxOn,
    FxCount(usize),
    /// La pastille d'un axe, ou sa carte.
    Axis(crate::roll::AxisOp),
}

/// Ce qu'un changement touche : la piste (son etat se garde avec elle) ou
/// les reglages (des preferences).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Changed {
    Track,
    Settings,
}

pub fn apply(op: &Op, t: &mut Track, s: &mut RollSets) -> Changed {
    match op {
        Op::Include { key, default_in } => {
            let on = t.knob(key).included(*default_in);
            t.knob_mut(key).include = (!on != *default_in).then_some(!on);
            t.tidy_knob(key);
            Changed::Track
        }
        Op::Pick { key, on, natural } => {
            let want = !on;
            let k = t.knob_mut(key);
            k.lock = false;
            k.include = (want != *natural).then_some(want);
            t.tidy_knob(key);
            Changed::Track
        }
        Op::Lock(key) => {
            let k = t.knob_mut(key);
            k.lock = !k.lock;
            t.tidy_knob(key);
            Changed::Track
        }
        Op::Range { key, lo, hi } => {
            let k = t.knob_mut(key);
            let (a, b) = (lo.min(*hi).clamp(0.0, 1.0), lo.max(*hi).clamp(0.0, 1.0));
            k.lo = (a * 1000.0).round() / 1000.0;
            k.hi = (b * 1000.0).round() / 1000.0;
            t.tidy_knob(key);
            Changed::Track
        }
        Op::Amount { key, v } => {
            t.knob_mut(key).amount = (v.clamp(0.0, 1.0) * 20.0).round() / 20.0;
            t.tidy_knob(key);
            Changed::Track
        }
        Op::Area(a) => {
            let on = s.area_on(*a);
            s.set_area(*a, !on);
            Changed::Settings
        }
        Op::Sub(x) => {
            s.toggle_sub(*x);
            Changed::Settings
        }
        Op::All => {
            s.scope_all();
            Changed::Settings
        }
        Op::None => {
            s.scope_none();
            Changed::Settings
        }
        Op::Intensity(v) => {
            s.intensity = (v.clamp(0.0, 1.0) * 100.0).round() / 100.0;
            Changed::Settings
        }
        Op::Count(n) => {
            s.count = *n;
            Changed::Settings
        }
        Op::Mode(m) => {
            s.mode = *m;
            Changed::Settings
        }
        Op::Kind(k) => {
            s.choose(*k);
            Changed::Settings
        }
        Op::KindAmount(k, v) => {
            s.set_intensity(*k, *v);
            Changed::Settings
        }
        Op::KindReset(k) => {
            s.reset(*k);
            Changed::Settings
        }
        Op::FxOn => {
            s.fx_on = !s.fx_on;
            Changed::Settings
        }
        Op::FxCount(n) => {
            s.fx_on = *n > 0;
            if *n > 0 {
                s.batch = (*n).min(crate::batch::MAX);
            }
            Changed::Settings
        }
        Op::LockTouched => {
            s.lock_touched = !s.lock_touched;
            Changed::Settings
        }
        Op::Axis(o) => {
            o.apply(s);
            Changed::Settings
        }
    }
}

/// Un bouton tourne a la main : avec « Lock what I touched », il se
/// verrouille (jusqu'a ce qu'on le deverrouille dans son menu). Rend vrai si
/// la piste change.
pub fn touched(t: &mut Track, key: &str, s: &Settings) -> bool {
    if !s.lock_touched || t.knob(key).lock {
        return false;
    }
    t.knob_mut(key).lock = true;
    true
}

// ---------------------------------------------------------------------------
// Un pas d'annulation
// ---------------------------------------------------------------------------

/// Le pas d'annulation de REAPER, vu d'ici (le module l'ouvre et le ferme).
pub trait Undo {
    fn undo_begin(&mut self);
    fn undo_end(&mut self, label: &str);
}

pub const UNDO_ROLL: &str = "FX Constellation: ROLL";
pub const UNDO_BACK: &str = "FX Constellation: back to a roll";

/// `f` dans UN pas d'annulation : un tirage entier (les axes, les boutons,
/// les pas, les formes, le pad, l'etat garde) s'annule d'un seul Ctrl+Z.
pub fn one_step<U: Undo, T>(u: &mut U, label: &str, f: impl FnOnce(&mut U) -> T) -> T {
    u.undo_begin();
    let out = f(u);
    u.undo_end(label);
    out
}

// ---------------------------------------------------------------------------
// L'histoire
// ---------------------------------------------------------------------------

/// Les tirages que la bande garde.
pub const HISTORY: usize = 5;

/// Tout ce que ROLL peut toucher sur une piste, a un instant.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snap {
    /// Chaque bouton et chaque pas (cle -> 0..1 ; un pas : sa valeur brute).
    pub vals: BTreeMap<String, f64>,
    /// Le modele de la piste (`store::encode`) : les parametres suivis,
    /// leurs bases, portees, axes et sources (les liens de chaque bouton,
    /// CP Source, le sequenceur, les formes et les macros compris : leurs
    /// profondeurs, polarites, liens sur liens), le pad et ses sources.
    pub model: String,
    /// Les formes de la piste (source -> `mods::shape_line`).
    pub shapes: BTreeMap<i32, String>,
    /// L'ordre des effets du pool (GUID), et ceux qui sont contournes.
    pub order: Vec<String>,
    pub bypassed: Vec<String>,
}

impl Snap {
    /// Des effets ont change de GUID (`(avant, apres)` : un lot revenu,
    /// [`Batches::renamed`]) : l'instantane parle des memes.
    pub fn rename(&mut self, list: &[(String, String)]) {
        for (old, new) in list {
            let mine = |k: &String| split_pkey(k).is_some_and(|(g, _)| g == old);
            let keys: Vec<String> = self.vals.keys().filter(|k| mine(k)).cloned().collect();
            for k in keys {
                if let (Some(v), Some((_, p))) = (self.vals.remove(&k), split_pkey(&k)) {
                    self.vals.insert(pkey(new, p), v);
                }
            }
            for g in self.order.iter_mut().chain(&mut self.bypassed) {
                if g == old {
                    *g = new.clone();
                }
            }
            self.model = self.model.replace(old.as_str(), new);
        }
    }
}

/// Un tirage de l'histoire : son numero, ce qu'il a laisse.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub n: u32,
    pub snap: Snap,
    /// Les niveaux qu'un tirage parti d'ici peut avoir : ceux du dernier son
    /// fait a la main ([`History::band`]).
    pub band: Option<Band>,
    /// Le caractere qui l'a fait ; aucun : un etat fait a la main (« start »).
    pub kind: Option<RollKind>,
    /// Le lot d'effets qu'il avait pose (« + 4 FX ») : y revenir le ramene.
    pub lot: Option<Vec<Tile>>,
}

impl Entry {
    fn hand(n: u32, snap: Snap) -> Entry {
        Entry {
            n,
            snap,
            band: None,
            kind: None,
            lot: None,
        }
    }
}

/// Les derniers tirages d'une piste. Revenir a l'un d'eux reecrit son
/// instantane (en un pas d'annulation) : ni l'annulation de REAPER (elle
/// defait aussi les gestes faits entre deux tirages, et ne revient plus en
/// avant apres un nouveau geste), ni les snapshots nommes (ils ne gardent
/// que les parametres suivis, pas les valeurs libres, les pas ni CP Source).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct History {
    pub entries: Vec<Entry>,
    /// Celui ou l'on est.
    pub cur: usize,
    next: u32,
    /// Le depart de Variation ([`Home`]).
    pub home: Option<Home>,
    /// Le tirage en cours part de celui-ci (son numero).
    from: u32,
}

/// LE DEPART : le tirage (ou le son fait a la main) autour duquel Variation
/// tourne.
#[derive(Clone, Debug, PartialEq)]
pub struct Home {
    /// Son numero dans l'histoire (elle le garde).
    pub n: u32,
    /// Ce que le dernier tirage a laisse : la piste y est-elle encore ?
    pub left: Snap,
}

impl History {
    /// Un tirage fait : `before` (l'etat d'avant, garde seulement au premier
    /// tirage, numero 0) puis `after`. Un tirage fait depuis un tirage
    /// d'avant oublie ceux qui le suivaient (comme un navigateur).
    pub fn push(&mut self, before: Option<Snap>, after: Snap) {
        if self.entries.is_empty() {
            if let Some(b) = before {
                self.entries.push(Entry::hand(self.next, b));
                self.next += 1;
            }
        } else {
            self.entries.truncate(self.cur + 1);
        }
        self.next = self.next.max(1);
        let from = self.entries.iter().find(|e| e.n == self.from);
        let band = from.and_then(|e| e.band);
        self.entries.push(Entry {
            band,
            ..Entry::hand(self.next, after)
        });
        self.next += 1;
        self.cur = self.entries.len() - 1;
        self.trim();
    }

    /// Les [`HISTORY`] derniers, et toujours le depart.
    fn trim(&mut self) {
        while self.entries.len() > HISTORY {
            let home = self.home.as_ref().map(|h| h.n);
            let i = usize::from(self.entries.first().map(|e| e.n) == home);
            self.entries.remove(i);
            self.cur = self.cur.saturating_sub(usize::from(self.cur >= i));
        }
    }

    /// UN TIRAGE COMMENCE, sur l'etat `now`. Des gestes faits depuis le
    /// dernier (rien dans l'histoire ne lui ressemble) : ils y entrent, on
    /// peut y revenir. `around` : le tirage tourne autour du depart, rendu ;
    /// le depart est l'etat present, sauf si rien n'a bouge depuis le tirage
    /// d'avant (`same` : [`crate::rollear::same`]) : c'est alors le sien.
    pub fn begin(
        &mut self,
        now: Snap,
        around: bool,
        same: &dyn Fn(&Snap, &Snap) -> bool,
    ) -> Option<Snap> {
        let still = self.home.as_ref().is_some_and(|h| same(&now, &h.left));
        if !(still && around) {
            let at = |e: &Entry| same(&now, &e.snap);
            // Le courant d'abord, puis le plus recent (une annulation).
            let i = match self.current().is_some_and(at) {
                true => Some(self.cur),
                false => self.entries.iter().rposition(at),
            };
            match i {
                Some(i) => self.cur = i,
                None => {
                    self.home = None;
                    let first = self.entries.is_empty();
                    if first {
                        self.next = 0;
                    }
                    self.entries.truncate(self.cur + 1);
                    self.entries.push(Entry::hand(self.next, now.clone()));
                    self.next += 1;
                    self.cur = self.entries.len() - 1;
                }
            }
            self.home = around.then(|| Home {
                n: self.entries[self.cur].n,
                left: now,
            });
            self.trim();
        }
        self.from = match &self.home {
            Some(h) => h.n,
            None => self.entries[self.cur].n,
        };
        let n = self.home.as_ref()?.n;
        self.entries
            .iter()
            .find(|e| e.n == n)
            .map(|e| e.snap.clone())
    }

    /// Les niveaux permis au tirage qui commence. `judged` : ceux que donne
    /// l'etat d'ou il part. Un etat fait a la main les fixe, un tirage garde
    /// ceux de son depart : sinon chaque tirage doux ouvrirait la porte a un
    /// plus doux.
    pub fn band(&mut self, judged: Band) -> Band {
        match self.entries.iter_mut().find(|e| e.n == self.from) {
            Some(e) => *e.band.get_or_insert(judged),
            None => judged,
        }
    }

    /// Le tirage commence par [`History::begin`] est fait : ce qu'il laisse.
    pub fn done(&mut self, after: Snap) {
        if let Some(h) = self.home.as_mut() {
            h.left = after.clone();
        }
        self.push(None, after);
    }

    /// Qui a fait le dernier tirage, et le lot d'effets qu'il laisse.
    pub fn sign(&mut self, kind: RollKind, lot: Option<Vec<Tile>>) {
        if let Some(e) = self.entries.get_mut(self.cur) {
            (e.kind, e.lot) = (Some(kind), lot);
        }
    }

    /// Le dernier tirage a ete corrige (ses effets) : ce qu'il laisse.
    pub fn amend(&mut self, after: Snap) {
        if let Some(h) = self.home.as_mut() {
            h.left = after.clone();
        }
        if let Some(e) = self.entries.get_mut(self.cur) {
            e.snap = after;
        }
    }

    /// Le tirage `i` parle desormais des memes effets sous leur GUID present.
    pub fn put(&mut self, i: usize, snap: Snap) {
        if let Some(e) = self.entries.get_mut(i) {
            e.snap = snap;
        }
    }

    /// CE QU'UN RETOUR AU TIRAGE `i` FAIT DU LOT PRESENT (`live`) : le lot
    /// qui etait la alors ; aucun : il reste. Un lot pose a la main (le de
    /// des effets) a sa propre histoire : seul un lot de ROLL y touche.
    pub fn lot_back(&self, i: usize, b: &Batches, live: &[Tile]) -> Option<Vec<Tile>> {
        let e = self.entries.get(i)?;
        let rolled = |t: &Tile| {
            let lots = self.entries.iter().filter_map(|e| e.lot.as_ref());
            lots.flatten().any(|x| x.uid == t.uid)
        };
        if e.lot.is_none() && !live.iter().any(rolled) {
            return None;
        }
        let want = b.lot_in(&e.snap.order);
        (!crate::batch::same(&want, live)).then_some(want)
    }

    /// Les effets de lots que l'histoire peut ramener ([`Batches::pin`]).
    pub fn pins(&self, b: &Batches) -> BTreeSet<u32> {
        let lots = self.entries.iter().flat_map(|e| {
            let made = e.lot.clone().unwrap_or_default();
            made.into_iter().chain(b.lot_in(&e.snap.order))
        });
        lots.map(|t| t.uid).collect()
    }

    /// Le tirage courant devient le depart (un clic dans l'histoire).
    pub fn start_here(&mut self) {
        self.home = self.current().map(|e| Home {
            n: e.n,
            left: e.snap.clone(),
        });
    }

    /// Revenir au tirage `i` : son instantane.
    pub fn pick(&mut self, i: usize) -> Option<&Snap> {
        let e = self.entries.get(i)?;
        self.cur = i;
        Some(&e.snap)
    }

    pub fn current(&self) -> Option<&Entry> {
        self.entries.get(self.cur)
    }

    /// L'empreinte d'un tirage (ses barres) : les huit premieres valeurs qui
    /// different d'un tirage a l'autre.
    pub fn finger(&self, i: usize) -> [f32; 8] {
        let mut out = [0.0f32; 8];
        let Some(e) = self.entries.get(i) else {
            return out;
        };
        let mut keys: Vec<&String> = Vec::new();
        if let Some(first) = self.entries.first() {
            for k in first.snap.vals.keys() {
                let v0 = first.snap.vals[k];
                let moves = self
                    .entries
                    .iter()
                    .any(|e| e.snap.vals.get(k).is_some_and(|v| (v - v0).abs() > 1e-9));
                if moves && !key::parse(k).is_some_and(|x| matches!(x, key::Key::Step(..))) {
                    keys.push(k);
                }
                if keys.len() == 8 {
                    break;
                }
            }
        }
        for (j, k) in keys.iter().enumerate() {
            out[j] = e.snap.vals.get(*k).copied().unwrap_or(0.0).clamp(0.0, 1.0) as f32;
        }
        out
    }
}

/// Ce qu'il faut ecrire pour revenir a `to` depuis les valeurs `now` : les
/// valeurs qui different.
pub fn writes(now: &BTreeMap<String, f64>, to: &Snap) -> Vec<(String, f64)> {
    to.vals
        .iter()
        .filter(|(k, v)| now.get(*k).is_none_or(|n| (n - **v).abs() > 1e-9))
        .map(|(k, v)| (k.clone(), *v))
        .collect()
}

#[cfg(test)]
#[path = "rollall_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "rollmove_tests.rs"]
mod move_tests;
