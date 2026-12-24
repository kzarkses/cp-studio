//! Le JSFX « FX Constellation - Shapes » (`cp_module/src/fxc_jsfx/FX
//! Constellation - Shapes.jsfx`) : la place de chaque curseur, sa course,
//! son defaut, et les valeurs qu'une forme y ecrit. Les curseurs n'ont pas de
//! forme (`:log`, `:sqr`) : l'API de REAPER y lit et ecrit la valeur BRUTE.
//!
//! LES BANDES (APPEND-ONLY, un `_COUNT` par bande) :
//! - les slots : 16 x 13 curseurs, indices 0..207 ([`SLOT_BAND_COUNT`]) ;
//! - l'etat : indice 208, les boites illisibles ([`STATUS_BAND_COUNT`]) ;
//! - le canal vivant ([`crate::live`]) : indice 209, la cle de l'instance
//!   (ecrite par le JSFX), indice 210, sa region (ecrite par le module)
//!   ([`LIVE_BAND_COUNT`]).
//!
//! Une bande neuve va a la fin, avec son `_COUNT`. [`COUNT`] : les curseurs
//! que les liens et le module lisent depuis toujours (une instance compilee
//! avant le canal vivant les a, ses liens tiennent) ; [`ALL`] : tous.

use crate::model::{Div, Mode, Point, Seg, Shape};

/// Le fichier, dans `Effects`.
pub const FILE: &str = "FX Constellation - Shapes.jsfx";
/// Son nom dans REAPER (sa ligne `desc:`).
pub const NAME: &str = "FX Constellation - Shapes";
/// Le nom a ajouter (`TrackFX_AddByName`).
pub const ADD: &str = "JS:FX Constellation - Shapes.jsfx";

/// Les slots.
pub const SLOTS: usize = 16;
/// Les curseurs d'un slot.
pub const PER_SLOT: usize = 13;
/// La bande des slots.
pub const SLOT_BAND_COUNT: usize = SLOTS * PER_SLOT;
/// Les slots dont la boite n'a pas pu se lire (masque, sortie).
pub const ERRORS: usize = SLOT_BAND_COUNT;
pub const STATUS_BAND_COUNT: usize = ERRORS + 1;
/// Les curseurs que les liens lisent (les slots et l'etat).
pub const COUNT: usize = STATUS_BAND_COUNT;
/// La cle de l'instance (ecrite par le JSFX a chaque bloc ; 0 : une
/// instance d'avant le canal vivant).
pub const KEY: usize = STATUS_BAND_COUNT;
/// La region du canal vivant que le module donne a l'instance (0 : aucune).
pub const REGION: usize = KEY + 1;
pub const LIVE_BAND_COUNT: usize = REGION + 1;
/// Le nombre de curseurs du JSFX.
pub const ALL: usize = LIVE_BAND_COUNT;

/// Un curseur d'un slot, dans l'ordre du slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    On,
    Mode,
    /// La vitesse libre (Hz) de LOOP / TRIGGER.
    Rate,
    /// 0 libre, sinon le rang de la division ([`Div::index`]).
    Sync,
    /// La duree libre (ms) de ONE-SHOT / SUSTAIN.
    Time,
    /// 0 unipolaire, 1 bipolaire.
    Polarity,
    Amount,
    /// Le lissage (ms).
    Smooth,
    Random,
    /// La graine (cache).
    Seed,
    /// La boite aux lettres des points (cache, [`crate::mailbox`]).
    Points,
    /// LA sortie qu'un lien lit (cache, ecrite par le JSFX).
    Out,
    /// La tete de lecture dans la forme, 0..1 (cache, ecrite par le JSFX).
    Phase,
}

impl Field {
    pub const ALL: [Field; PER_SLOT] = [
        Field::On,
        Field::Mode,
        Field::Rate,
        Field::Sync,
        Field::Time,
        Field::Polarity,
        Field::Amount,
        Field::Smooth,
        Field::Random,
        Field::Seed,
        Field::Points,
        Field::Out,
        Field::Phase,
    ];

    /// Son rang dans le slot.
    pub fn index(self) -> usize {
        Field::ALL.iter().position(|f| *f == self).unwrap_or(0)
    }

    /// Son libelle apres « Shape n ».
    pub fn label(self) -> &'static str {
        match self {
            Field::On => "On",
            Field::Mode => "Mode",
            Field::Rate => "Rate (Hz)",
            Field::Sync => "Sync",
            Field::Time => "Time (ms)",
            Field::Polarity => "Polarity",
            Field::Amount => "Amount",
            Field::Smooth => "Smooth (ms)",
            Field::Random => "Random",
            Field::Seed => "Seed",
            Field::Points => "Points",
            Field::Out => "Out",
            Field::Phase => "Phase",
        }
    }

    /// Sa course (unites du JSFX).
    pub fn range(self) -> (f64, f64) {
        match self {
            Field::On | Field::Polarity => (0.0, 1.0),
            Field::Mode => (0.0, 3.0),
            Field::Rate => (crate::model::HZ_MIN, crate::model::HZ_MAX),
            Field::Sync => (0.0, Div::COUNT as f64),
            Field::Time => (crate::model::MS_MIN, crate::model::MS_MAX),
            Field::Amount | Field::Random | Field::Out | Field::Phase => (0.0, 1.0),
            Field::Smooth => (0.0, crate::model::SMOOTH_MAX),
            Field::Seed => (0.0, crate::model::SEED_MAX as f64),
            Field::Points => (0.0, crate::mailbox::MAX as f64),
        }
    }

    /// Un curseur cache (« - ») : ecrit par le module ou par le JSFX.
    pub fn hidden(self) -> bool {
        matches!(
            self,
            Field::Seed | Field::Points | Field::Out | Field::Phase
        )
    }

    /// Une sortie, ecrite par le JSFX.
    pub fn output(self) -> bool {
        matches!(self, Field::Out | Field::Phase)
    }

    /// Son defaut dans le JSFX : celui d'un slot eteint qui porte la forme
    /// par defaut ([`Shape::default`]).
    pub fn default_value(self) -> f64 {
        let s = Shape::default();
        match self {
            Field::On | Field::Points | Field::Phase => 0.0,
            Field::Out => s.neutral(),
            f => value(&s, f),
        }
    }
}

/// L'indice (0..) du curseur `f` du slot `slot` (0..15).
pub fn param(slot: usize, f: Field) -> usize {
    slot * PER_SLOT + f.index()
}

/// Le slot et le curseur d'un indice de la bande des slots.
pub fn field_of(p: usize) -> Option<(usize, Field)> {
    (p < SLOT_BAND_COUNT).then(|| (p / PER_SLOT, Field::ALL[p % PER_SLOT]))
}

/// Le libelle complet d'un curseur, tel que le JSFX l'ecrit.
pub fn label(slot: usize, f: Field) -> String {
    format!("Shape {} {}", slot + 1, f.label())
}

/// La valeur brute qu'une forme donne a un curseur de reglage (pas aux
/// sorties, pas a « On » ni « Points », qui sont ceux du slot : 0).
pub fn value(s: &Shape, f: Field) -> f64 {
    match f {
        Field::Mode => s.mode.index() as f64,
        Field::Rate => s.hz,
        Field::Sync => s.sync.map_or(0.0, |d| d.index() as f64),
        Field::Time => s.ms,
        Field::Polarity => {
            if s.bipolar {
                1.0
            } else {
                0.0
            }
        }
        Field::Amount => s.amount,
        Field::Smooth => s.smooth,
        Field::Random => s.random,
        Field::Seed => s.seed as f64,
        Field::On | Field::Points | Field::Out | Field::Phase => 0.0,
    }
}

/// Les curseurs de reglage qu'une forme ecrit dans son slot, dans l'ordre.
pub const SETTINGS: [Field; 9] = [
    Field::Mode,
    Field::Rate,
    Field::Sync,
    Field::Time,
    Field::Polarity,
    Field::Amount,
    Field::Smooth,
    Field::Random,
    Field::Seed,
];

/// LES POINTS QUE LE JSFX GARDE dans son etat (`@serialize`, 32 bits) : un
/// chunk de piste les porte, l'API de REAPER ne les rend pas. Par slot, une
/// forme aux reglages par defaut (les curseurs disent les siens, [`read`]),
/// avec ses points, son point SUSTAIN et sa phase ; rien pour un slot
/// illisible.
pub fn points_of_ser(ser: &[u8]) -> Vec<Option<Shape>> {
    const STRIDE: usize = 4 + crate::MAX_POINTS * 4;
    let v: Vec<f64> = ser
        .chunks_exact(4)
        .map(|c| f64::from(f32::from_le_bytes([c[0], c[1], c[2], c[3]])))
        .collect();
    if v.first().is_none_or(|ver| *ver < 1.0) {
        return Vec::new();
    }
    v[1..]
        .chunks_exact(STRIDE)
        .take(SLOTS)
        .map(|s| {
            let n = (s[1] + 0.5).floor();
            if !(2.0..=crate::MAX_POINTS as f64).contains(&n) {
                return None;
            }
            let pts: Vec<Point> = s[4..]
                .chunks_exact(4)
                .take(n as usize)
                .map(|p| {
                    // Un nombre ecrit sur 32 bits retrouve ses decimales.
                    let q = |x: f64| (x * 1e6).round() / 1e6;
                    Point::new(q(p[0]), q(p[1]), Seg::from_code(p[2], q(p[3])))
                })
                .collect();
            let mut out = Shape::from_points(&pts);
            out.sus = (s[2] + 0.5).floor().max(0.0) as usize;
            out.phase = s[3];
            out.validate();
            Some(out)
        })
        .collect()
}

/// Les reglages d'une forme, relus des curseurs d'un slot (`get(f)` : la
/// valeur brute du curseur) ; les points viennent d'ailleurs (la boite).
pub fn read(points_from: &Shape, get: impl Fn(Field) -> f64) -> Shape {
    let mut s = points_from.clone();
    let idx = |v: f64| (v + 0.5).floor().max(0.0) as u8;
    s.mode = Mode::from_index(idx(get(Field::Mode)).min(3)).unwrap_or(Mode::Loop);
    s.hz = get(Field::Rate);
    s.sync = Div::new(idx(get(Field::Sync)));
    s.ms = get(Field::Time);
    s.bipolar = get(Field::Polarity) >= 0.5;
    s.amount = get(Field::Amount);
    s.smooth = get(Field::Smooth);
    s.random = get(Field::Random);
    s.seed = (get(Field::Seed) + 0.5).floor().max(0.0) as u32;
    s.validate();
    s
}
