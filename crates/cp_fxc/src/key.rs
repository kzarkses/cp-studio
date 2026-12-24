//! La cle : un effet maison qui ecoute une autre piste (le sidechain de la
//! Session, maquette validee `SideChain.dc.html`).
//!
//! Le contrat entre le son (`house_jsfx/CP_FC_Key.jsfx-inc`, importe par les
//! effets de [`targets`]) et l'ecran (la tranche de la Session) :
//!
//! - l'effet a deux entrees de plus, 3 et 4 : la piste ecoutee y arrive par
//!   un envoi ;
//! - SES CURSEURS SONT LES DERNIERS de l'effet, caches, dans l'ordre de
//!   [`Field`]. `Key Target` a 0 : l'effet n'ecoute rien et sonne au bit pres
//!   comme avant (un vieux projet ne change pas) ;
//! - ROLL, les listes de reglages et les liens n'y touchent jamais
//!   ([`is_key`]) ;
//! - le niveau de la piste ecoutee se rapporte a sa propre crete recente :
//!   un kick a -20 dB pousse autant qu'un kick a -6.

use crate::house::Kind;

/// Ce que la cle bouge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Aim {
    /// Un curseur de l'effet (rang du parametre).
    Param(usize),
    /// Le son de sortie : baisse de `Key Amount` x 30 dB, au plus fort.
    Volume,
    /// Les echos, la queue : la part traitee seule.
    Wet,
    /// Le gate s'ouvre quand l'autre piste sonne (son seuil l'ecoute, elle).
    Opens,
}

/// Une cible : son nom a l'ecran, ce qu'elle bouge, dans quel sens au depart.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    pub name: &'static str,
    pub aim: Aim,
    pub sign: f64,
}

const fn up(name: &'static str, p: usize) -> Target {
    Target {
        name,
        aim: Aim::Param(p),
        sign: 1.0,
    }
}

const DUCK: Target = Target {
    name: "Volume",
    aim: Aim::Volume,
    sign: -1.0,
};

const fn wet(name: &'static str) -> Target {
    Target {
        name,
        aim: Aim::Wet,
        sign: -1.0,
    }
}

const OPENS: Target = Target {
    name: "Opens",
    aim: Aim::Opens,
    sign: 1.0,
};

/// Les cibles d'un effet, dans l'ordre de l'ecran ; la premiere est celle
/// d'un cable lache sur l'effet. Vide : il n'ecoute pas.
pub const fn targets(kind: Kind) -> &'static [Target] {
    match kind {
        Kind::Compressor => &[DUCK],
        Kind::Gate => &[OPENS, DUCK],
        Kind::Transient => const { &[up("Attack", 0), up("Sustain", 1), DUCK] },
        Kind::Filter => const { &[up("Cutoff", 0), up("Reso", 1), up("Drive", 3), DUCK] },
        Kind::Eq3 => const { &[up("Low", 0), up("Mid", 1), up("High", 2), DUCK] },
        Kind::Ladder => const { &[up("Cutoff", 0), up("Reso", 1), up("Drive", 2), DUCK] },
        Kind::NonlinFilter => const { &[up("Cutoff", 0), up("Reso", 1), up("Drive", 2), DUCK] },
        Kind::Tremolo => const { &[up("Depth", 2), up("Rate", 0), DUCK] },
        Kind::Delay => const { &[wet("Echoes"), up("Feedback", 2), up("Mix", 6), DUCK] },
        Kind::Reverb => const { &[wet("Tail"), up("Mix", 5), DUCK] },
        Kind::Distortion => const { &[up("Drive", 0), up("Tone", 3), up("Mix", 5), DUCK] },
        Kind::Bitcrusher => const { &[up("Rate", 1), up("Mix", 3), DUCK] },
        Kind::Shaper => const { &[up("Drive", 0), up("Tone", 3), up("Mix", 4), DUCK] },
        Kind::PhaseDist => const { &[up("Drive", 0), up("Tone", 1), up("Mix", 4), DUCK] },
        Kind::RingMod => const { &[up("Mix", 4), up("Freq", 0), DUCK] },
        Kind::TranceGate => const { &[up("Depth", 7), up("Gate", 4), DUCK] },
        Kind::Stutter => const { &[up("Chance", 0), up("Mix", 6), DUCK] },
        Kind::Granular => const { &[up("Mix", 6), up("Freeze", 0), wet("Grains"), DUCK] },
        Kind::Vowel => const { &[up("Vowel", 0), up("Mix", 3), DUCK] },
        _ => &[],
    }
}

/// L'effet sait-il ecouter une autre piste ?
pub const fn hears(kind: Kind) -> bool {
    !targets(kind).is_empty()
}

/// Les curseurs de la cle, dans l'ordre, A LA FIN de l'effet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    /// 0 : n'ecoute pas ; k : la cible k-1 de [`targets`].
    Target,
    /// -100..100 %, le sens de la cible en plus ; 100 % = toute la course.
    Amount,
    /// 0,1..100 ms (`:log`).
    Attack,
    /// 10..2000 ms (`:log`).
    Release,
    /// 0 tout, 1 le grave, 2 l'aigu.
    Band,
    /// 1 : la sortie fait entendre ce que l'effet ecoute. Jamais garde : le
    /// JSFX le remet a 0 au chargement.
    Listen,
    /// Sortie : ou en est la cle, 0..1 (un vu-metre).
    Level,
}

impl Field {
    pub const ALL: [Field; 7] = [
        Field::Target,
        Field::Amount,
        Field::Attack,
        Field::Release,
        Field::Band,
        Field::Listen,
        Field::Level,
    ];
    /// Le libelle de son curseur (sans le « - » qui le cache).
    pub const fn label(self) -> &'static str {
        match self {
            Field::Target => "Key Target",
            Field::Amount => "Key Amount (%)",
            Field::Attack => "Key Attack (ms)",
            Field::Release => "Key Release (ms)",
            Field::Band => "Key Band",
            Field::Listen => "Key Listen",
            Field::Level => "Key Level (meter)",
        }
    }
}

/// Un curseur de la cle, a son libelle.
pub fn is_key(label: &str) -> bool {
    let l = label.trim_start_matches('-').trim();
    Field::ALL.iter().any(|f| f.label() == l)
}

/// Le rang (parametre REAPER) d'un curseur de la cle, lu dans le vrai texte
/// de l'effet ; aucun : il n'ecoute pas.
pub fn param(kind: Kind, f: Field) -> Option<usize> {
    kind.sliders().iter().position(|s| s.label == f.label())
}

/// L'intensite du depart pour cet effet (%), celle de la maquette.
pub const fn amount0(kind: Kind) -> f64 {
    match kind {
        Kind::Compressor => 70.0,
        Kind::Gate => 100.0,
        Kind::Delay | Kind::Reverb | Kind::Granular => 90.0,
        Kind::Filter | Kind::Ladder | Kind::NonlinFilter => 40.0,
        Kind::Eq3 => 50.0,
        _ => 60.0,
    }
}
