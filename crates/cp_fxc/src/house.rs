//! Les effets maison (les 36 JSFX « CP - ... (FX Constellation) ») : ce que
//! la WorkStation en sait pour en faire des devices (la maquette validee
//! `HouseFx.dc.html`).
//!
//! - LE CATALOGUE : chaque effet, son fichier, son titre, sa famille (les
//!   neuf familles du menu rapide, `FxPopup.dc.html`, avec leur petit signe).
//! - LES CURSEURS sont lus dans le VRAI texte du JSFX (`include_str!` du
//!   fichier que CP Studio installe, lu par [`crate::jsfx`]) : la course, la
//!   forme et le defaut de chaque bouton sont ceux de l'effet, jamais une
//!   copie qui deriverait.
//! - LE DEVICE : 2 a 6 boutons aux noms musicaux, pris dans ses curseurs ;
//!   en queue, les interrupteurs et les listes (choix segmentes, puces qui
//!   passent a la valeur suivante, FREE / SYNC, curseurs horizontaux, la
//!   reduction de gain lue au vu-metre). Chaque curseur de l'effet (hors
//!   vu-metres) y a sa place.
//! - LES VALEURS : la valeur d'un curseur depuis la valeur normalisee de
//!   REAPER (la loi de sa forme), et son texte en unites musicales.

use std::sync::OnceLock;

use crate::jsfx::{self, Slider};

/// Un effet maison.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    Bitcrusher,
    Chorus,
    Comb,
    Compressor,
    Delay,
    Distortion,
    Eq3,
    Ensemble,
    Filter,
    Flanger,
    FreqShift,
    Gain,
    Gate,
    Granular,
    Haas,
    Limiter,
    LoFi,
    PhaseDist,
    Phaser,
    Pitch,
    Resonator,
    Reverb,
    Reverser,
    RingMod,
    Slew,
    Stereo,
    Stutter,
    TapeStop,
    TranceGate,
    Transient,
    Tremolo,
    Vowel,
    // Ceux du 2026-12-24 : a la fin, les autres gardent leur rang.
    Shaper,
    Ladder,
    NonlinFilter,
    Disperser,
}

/// Les 36 : les 32 premiers dans l'ordre de leurs fichiers, puis les suivants.
pub const ALL: [Kind; 36] = [
    Kind::Bitcrusher,
    Kind::Chorus,
    Kind::Comb,
    Kind::Compressor,
    Kind::Delay,
    Kind::Distortion,
    Kind::Eq3,
    Kind::Ensemble,
    Kind::Filter,
    Kind::Flanger,
    Kind::FreqShift,
    Kind::Gain,
    Kind::Gate,
    Kind::Granular,
    Kind::Haas,
    Kind::Limiter,
    Kind::LoFi,
    Kind::PhaseDist,
    Kind::Phaser,
    Kind::Pitch,
    Kind::Resonator,
    Kind::Reverb,
    Kind::Reverser,
    Kind::RingMod,
    Kind::Slew,
    Kind::Stereo,
    Kind::Stutter,
    Kind::TapeStop,
    Kind::TranceGate,
    Kind::Transient,
    Kind::Tremolo,
    Kind::Vowel,
    Kind::Shaper,
    Kind::Ladder,
    Kind::NonlinFilter,
    Kind::Disperser,
];

/// Les familles du menu rapide (`FxPopup.dc.html`), dans son ordre. Les
/// memes, aux memes noms et dans le meme ordre, que `cp_fxlist::house::Family`
/// (la table du menu rapide) ; les titres de [`Spec::title`] sont ses
/// `HouseFx::name` : a la fusion, l'une se pose sur l'autre (seul le signe,
/// [`Cat::glyph`], est en plus ici).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cat {
    Dynamics,
    FilterEq,
    Modulation,
    DelayReverb,
    Distortion,
    Pitch,
    Rhythm,
    Stereo,
    Texture,
}

impl Cat {
    pub const ALL: [Cat; 9] = [
        Cat::Dynamics,
        Cat::FilterEq,
        Cat::Modulation,
        Cat::DelayReverb,
        Cat::Distortion,
        Cat::Pitch,
        Cat::Rhythm,
        Cat::Stereo,
        Cat::Texture,
    ];

    /// Son nom (celui du menu rapide).
    pub fn label(self) -> &'static str {
        match self {
            Cat::Dynamics => "Dynamics",
            Cat::FilterEq => "Filter & EQ",
            Cat::Modulation => "Modulation",
            Cat::DelayReverb => "Delay & Reverb",
            Cat::Distortion => "Distortion & Lo-fi",
            Cat::Pitch => "Pitch & Frequency",
            Cat::Rhythm => "Rhythm & Glitch",
            Cat::Stereo => "Stereo & Utility",
            Cat::Texture => "Texture",
        }
    }

    /// Son petit signe : un chemin SVG dans une boite de 12 x 12 (trace, sans
    /// remplissage), celui de la maquette.
    pub fn glyph(self) -> &'static str {
        match self {
            Cat::Dynamics => "M1 11L5.5 6.5L11 4.5",
            Cat::FilterEq => "M1 4h5.5C8 4 8.5 2.5 9 4l2 6",
            Cat::Modulation => "M1 6C3 1 4.5 1 6 6S9 11 11 6",
            Cat::DelayReverb => "M2 3v6M5.5 4.5v3M9 5.5v1",
            Cat::Distortion => "M1 6L2.5 2.5H5L7 9.5H9.5L11 6",
            Cat::Pitch => "M3.5 10.5V1.5M1.5 3.5l2-2 2 2M8.5 1.5v9M6.5 8.5l2 2 2-2",
            Cat::Rhythm => "M1 9H2.5V3H5V9H7V3H9.5V9H11",
            Cat::Stereo => "M4.5 3a3 3 0 1 0 0 6 3 3 0 1 0 0-6zM7.5 3a3 3 0 1 0 0 6 3 3 0 1 0 0-6z",
            Cat::Texture => "M2.5 3h.1M6 2h.1M9.5 3.5h.1M3.5 7h.1M7 6.5h.1M5 10h.1M9.5 9h.1",
        }
    }
}

/// Ce que l'affichage d'un device montre.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Show {
    /// La reponse en frequence (filtre, egaliseur, Lo-Fi).
    Response,
    /// La courbe de transfert (dynamique, saturation).
    Transfer,
    /// Les echos.
    Taps,
    /// La queue d'une reverbe.
    Decay,
    /// Le balayage d'un LFO.
    Sweep,
    /// La quantification (les marches).
    Quant,
    /// Le motif d'un gate.
    Steps,
    /// La grille des tranches.
    Slices,
    /// Les grains.
    Grains,
    /// La largeur stereo.
    Width,
    /// Les fleches de frequence.
    Arrows,
    /// Les pics de resonance.
    Peaks,
    /// La porteuse.
    Carrier,
    /// La pente.
    Slope,
    /// La fleche du temps.
    Time,
    /// Le niveau.
    Level,
    /// L'onde deformee.
    Wave,
}

/// Un bouton d'un device : son curseur (rang du parametre), son nom musical,
/// bipolaire (l'arc part du milieu). `sync` : le curseur de la synchro ; s'il
/// n'est pas a 0 (« Free »), le bouton tient la division (la maquette : le
/// temps se regle en divisions).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Knob {
    pub p: usize,
    pub label: &'static str,
    pub bip: bool,
    pub sync: Option<usize>,
}

const fn k(p: usize, label: &'static str) -> Knob {
    Knob {
        p,
        label,
        bip: false,
        sync: None,
    }
}

const fn kb(p: usize, label: &'static str) -> Knob {
    Knob {
        p,
        label,
        bip: true,
        sync: None,
    }
}

const fn ks(p: usize, label: &'static str, sync: usize) -> Knob {
    Knob {
        p,
        label,
        bip: false,
        sync: Some(sync),
    }
}

/// Une case de la queue d'un device.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tail {
    /// Un choix segmente : chaque part pose son curseur a sa valeur (unites
    /// du JSFX) ; `per_row` parts par rangee.
    Seg {
        p: usize,
        parts: &'static [(&'static str, f64)],
        per_row: usize,
    },
    /// Une puce de menu : un clic passe a la valeur suivante de `vals` ;
    /// `names` nomme les valeurs d'une liste (vide : le texte du curseur),
    /// `what` precede ou suit le nom (« Knee 6 dB », « 16 steps »).
    Cycle {
        p: usize,
        vals: &'static [f64],
        names: &'static [&'static str],
        what: &'static str,
        after: bool,
    },
    /// FREE | SYNC : le curseur de la synchro (0 : libre) et la division
    /// posee en passant a SYNC.
    Sync { p: usize, on: f64 },
    /// Des interrupteurs sur les bits d'une liste (Gain : inverser L, R) :
    /// leurs noms, du bit 0 au dernier.
    Bits {
        p: usize,
        labels: &'static [&'static str],
    },
    /// Un curseur horizontal (son nom en capitales).
    Slider { p: usize, label: &'static str },
    /// La reduction de gain, lue au vu-metre de l'effet.
    Gr,
}

/// Un effet maison et son device.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spec {
    pub kind: Kind,
    /// Le fichier que CP Studio installe (`cp_module/src/house_jsfx`).
    pub file: &'static str,
    /// Son titre, celui de son `desc:` sans « CP - » ni « (FX Constellation) ».
    pub title: &'static str,
    /// Le nom de sa bande (court, en capitales).
    pub band: &'static str,
    pub cat: Cat,
    pub show: Show,
    pub knobs: &'static [Knob],
    /// Les rangees de la queue.
    pub tail: &'static [&'static [Tail]],
}

/// Les noms courts des divisions du Delay (son curseur `Sync`).
pub const DELAY_SYNC: [&str; 11] = [
    "Free", "1/16", "1/16 d", "1/8 t", "1/8", "1/8 d", "1/4 t", "1/4", "1/4 d", "1/2", "1 bar",
];
/// Leur duree en noires (-1 : une mesure).
pub const DELAY_BEATS: [f64; 11] = [
    0.0,
    0.25,
    0.375,
    1.0 / 3.0,
    0.5,
    0.75,
    2.0 / 3.0,
    1.0,
    1.5,
    2.0,
    -1.0,
];
pub const REVERSER_SYNC: [&str; 6] = ["Free", "1/16", "1/8", "1/4", "1/2", "1 bar"];
pub const REVERSER_BEATS: [f64; 6] = [0.0, 0.25, 0.5, 1.0, 2.0, -1.0];
pub const TREMOLO_SYNC: [&str; 9] = [
    "Free", "1/32", "1/16", "1/8 t", "1/8", "1/4 t", "1/4", "1/2", "1 bar",
];
pub const TREMOLO_BEATS: [f64; 9] = [0.0, 0.125, 0.25, 1.0 / 3.0, 0.5, 2.0 / 3.0, 1.0, 2.0, -1.0];
/// Les pas du Trance Gate et les grains du Stutter.
pub const STEPS: [&str; 5] = ["1/32", "1/16", "1/8", "1/4", "1/2"];
pub const STEP_BEATS: [f64; 5] = [0.125, 0.25, 0.5, 1.0, 2.0];
/// Les intervalles du Stutter (-1 : une mesure, -2 : deux).
pub const INTERVALS: [&str; 4] = ["1/4", "1/2", "1 bar", "2 bars"];
pub const INTERVAL_BEATS: [f64; 4] = [1.0, 2.0, -1.0, -2.0];
/// Les accords du Resonator (demi-tons au-dessus de Note), ceux du JSFX.
pub const CHORDS: [[f64; 4]; 7] = [
    [0.0, 12.0, 19.0, 24.0],
    [0.0, 7.0, 12.0, 19.0],
    [0.0, 4.0, 7.0, 12.0],
    [0.0, 3.0, 7.0, 12.0],
    [0.0, 5.0, 7.0, 12.0],
    [0.0, 4.0, 7.0, 10.0],
    [0.0, 3.0, 7.0, 10.0],
];
pub const CHORD_NAMES: [&str; 7] = ["Oct+5", "5th", "Maj", "Min", "Sus4", "7th", "m7"];
pub const VOWELS: [&str; 5] = ["A", "E", "I", "O", "U"];
const MORPH: [&str; 4] = ["LP", "BP", "HP", "Notch"];
const SHAPES: [&str; 4] = ["Soft", "Hard", "Tube", "Fold"];
/// Les courbes du Shaper, les caracteres du Nonlinear Filter.
const CURVES: [&str; 6] = ["Soft", "Hard", "Fold", "Sine", "Steps", "Rectify"];
const CHARS: [&str; 4] = ["Warm", "Diode", "Fuzz", "Metal"];

const KNEES: &[f64] = &[0.0, 3.0, 6.0, 12.0, 24.0];
const SLOPES: &[f64] = &[6.0, 12.0, 18.0, 24.0];
const IDX5: &[f64] = &[0.0, 1.0, 2.0, 3.0, 4.0];
const IDX4: &[f64] = &[0.0, 1.0, 2.0, 3.0];
const LENGTHS: &[f64] = &[8.0, 12.0, 16.0];

/// Le catalogue, dans l'ordre de [`ALL`].
pub const SPECS: [Spec; 36] = [
    Spec {
        kind: Kind::Bitcrusher,
        file: "CP_FC_Bitcrusher.jsfx",
        title: "Bitcrusher",
        band: "BITCRUSHER",
        cat: Cat::Distortion,
        show: Show::Quant,
        knobs: &[
            k(0, "Bits"),
            k(1, "Rate"),
            k(2, "Jitter"),
            k(4, "Smooth"),
            k(3, "Mix"),
        ],
        tail: &[],
    },
    Spec {
        kind: Kind::Chorus,
        file: "CP_FC_Chorus.jsfx",
        title: "Chorus",
        band: "CHORUS",
        cat: Cat::Modulation,
        show: Show::Sweep,
        knobs: &[
            k(0, "Rate"),
            k(1, "Depth"),
            k(2, "Delay"),
            kb(3, "Feedback"),
            k(4, "Width"),
            k(5, "Mix"),
        ],
        tail: &[],
    },
    Spec {
        kind: Kind::Comb,
        file: "CP_FC_Comb.jsfx",
        title: "Comb Filter",
        band: "COMB",
        cat: Cat::Texture,
        show: Show::Peaks,
        knobs: &[
            k(0, "Tune"),
            kb(1, "Feedback"),
            k(2, "Damping"),
            k(3, "Width"),
            k(4, "Mix"),
        ],
        tail: &[],
    },
    Spec {
        kind: Kind::Compressor,
        file: "CP_FC_Compressor.jsfx",
        title: "Compressor",
        band: "COMPRESSOR",
        cat: Cat::Dynamics,
        show: Show::Transfer,
        knobs: &[
            k(0, "Threshold"),
            k(1, "Ratio"),
            k(2, "Attack"),
            k(3, "Release"),
            k(5, "Makeup"),
            k(6, "Mix"),
        ],
        tail: &[
            &[Tail::Cycle {
                p: 4,
                vals: KNEES,
                names: &[],
                what: "Knee",
                after: false,
            }],
            &[Tail::Gr],
        ],
    },
    Spec {
        kind: Kind::Delay,
        file: "CP_FC_Delay.jsfx",
        title: "Delay",
        band: "DELAY",
        cat: Cat::DelayReverb,
        show: Show::Taps,
        knobs: &[
            ks(0, "Time", 1),
            k(2, "Feedback"),
            k(3, "Tone"),
            k(4, "Low Cut"),
            k(5, "Ping-Pong"),
            k(6, "Mix"),
        ],
        tail: &[&[Tail::Sync { p: 1, on: 4.0 }]],
    },
    Spec {
        kind: Kind::Distortion,
        file: "CP_FC_Distortion.jsfx",
        title: "Distortion",
        band: "DISTORTION",
        cat: Cat::Distortion,
        show: Show::Transfer,
        knobs: &[
            k(0, "Drive"),
            kb(2, "Bias"),
            k(3, "Tone"),
            k(4, "Output"),
            k(5, "Mix"),
        ],
        tail: &[&[Tail::Seg {
            p: 1,
            parts: &[("SOFT", 0.0), ("HARD", 1.0), ("TUBE", 2.0), ("FOLD", 3.0)],
            per_row: 2,
        }]],
    },
    Spec {
        kind: Kind::Eq3,
        file: "CP_FC_EQ3.jsfx",
        title: "3-Band EQ",
        band: "3-BAND EQ",
        cat: Cat::FilterEq,
        show: Show::Response,
        knobs: &[
            k(0, "Low"),
            k(1, "Mid"),
            k(2, "High"),
            k(3, "Low Freq"),
            k(4, "High Freq"),
        ],
        tail: &[],
    },
    Spec {
        kind: Kind::Ensemble,
        file: "CP_FC_Ensemble.jsfx",
        title: "Ensemble",
        band: "ENSEMBLE",
        cat: Cat::Modulation,
        show: Show::Sweep,
        knobs: &[
            k(0, "Rate"),
            k(1, "Detune"),
            k(2, "Delay"),
            k(3, "Width"),
            k(4, "Mix"),
        ],
        tail: &[],
    },
    Spec {
        kind: Kind::Filter,
        file: "CP_FC_Filter.jsfx",
        title: "Filter",
        band: "FILTER",
        cat: Cat::FilterEq,
        show: Show::Response,
        knobs: &[k(0, "Cutoff"), k(1, "Reso"), k(3, "Drive"), k(4, "Mix")],
        tail: &[&[Tail::Seg {
            p: 2,
            parts: &[("LP", 0.0), ("BP", 1.0), ("HP", 2.0), ("NT", 3.0)],
            per_row: 4,
        }]],
    },
    Spec {
        kind: Kind::Flanger,
        file: "CP_FC_Flanger.jsfx",
        title: "Flanger",
        band: "FLANGER",
        cat: Cat::Modulation,
        show: Show::Sweep,
        knobs: &[
            k(0, "Rate"),
            k(1, "Depth"),
            k(2, "Delay"),
            kb(3, "Feedback"),
            k(4, "Width"),
            k(5, "Mix"),
        ],
        tail: &[],
    },
    Spec {
        kind: Kind::FreqShift,
        file: "CP_FC_FreqShift.jsfx",
        title: "Frequency Shifter",
        band: "FREQ SHIFT",
        cat: Cat::Pitch,
        show: Show::Arrows,
        knobs: &[kb(0, "Shift"), k(1, "Feedback"), k(2, "Width"), k(3, "Mix")],
        tail: &[],
    },
    Spec {
        kind: Kind::Gain,
        file: "CP_FC_Gain.jsfx",
        title: "Gain",
        band: "GAIN",
        cat: Cat::Stereo,
        show: Show::Level,
        knobs: &[k(0, "Gain"), kb(1, "Balance"), kb(2, "Width")],
        tail: &[&[Tail::Bits {
            p: 3,
            labels: &["\u{00d8} L", "\u{00d8} R"],
        }]],
    },
    Spec {
        kind: Kind::Gate,
        file: "CP_FC_Gate.jsfx",
        title: "Gate",
        band: "GATE",
        cat: Cat::Dynamics,
        show: Show::Transfer,
        knobs: &[
            k(0, "Threshold"),
            k(1, "Hysteresis"),
            k(2, "Attack"),
            k(3, "Hold"),
            k(4, "Release"),
            k(5, "Range"),
        ],
        tail: &[],
    },
    Spec {
        kind: Kind::Granular,
        file: "CP_FC_Granular.jsfx",
        title: "Granular",
        band: "GRANULAR",
        cat: Cat::Texture,
        show: Show::Grains,
        knobs: &[
            k(1, "Grain"),
            k(2, "Density"),
            kb(3, "Pitch"),
            k(4, "Spray"),
            k(5, "Width"),
            k(6, "Mix"),
        ],
        tail: &[&[Tail::Slider {
            p: 0,
            label: "FREEZE",
        }]],
    },
    Spec {
        kind: Kind::Haas,
        file: "CP_FC_Haas.jsfx",
        title: "Haas",
        band: "HAAS",
        cat: Cat::Stereo,
        show: Show::Width,
        knobs: &[k(0, "Delay"), kb(1, "Side"), k(2, "Mix")],
        tail: &[],
    },
    Spec {
        kind: Kind::Limiter,
        file: "CP_FC_Limiter.jsfx",
        title: "Limiter",
        band: "LIMITER",
        cat: Cat::Dynamics,
        show: Show::Transfer,
        knobs: &[k(0, "Input"), k(1, "Ceiling"), k(2, "Release")],
        tail: &[],
    },
    Spec {
        kind: Kind::LoFi,
        file: "CP_FC_LoFi.jsfx",
        title: "Lo-Fi",
        band: "LO-FI",
        cat: Cat::Distortion,
        show: Show::Transfer,
        knobs: &[
            k(0, "Age"),
            k(1, "Wow"),
            k(2, "Flutter"),
            k(3, "Hiss"),
            k(4, "Crackle"),
            k(7, "Mix"),
        ],
        tail: &[
            &[Tail::Slider {
                p: 5,
                label: "TONE",
            }],
            &[Tail::Slider {
                p: 6,
                label: "DRIVE",
            }],
        ],
    },
    Spec {
        kind: Kind::PhaseDist,
        file: "CP_FC_PhaseDist.jsfx",
        title: "Phase Distortion",
        band: "PHASE DIST",
        cat: Cat::Distortion,
        show: Show::Wave,
        knobs: &[
            k(0, "Drive"),
            k(1, "Tone"),
            kb(2, "Bias"),
            k(3, "Width"),
            k(5, "Norm"),
            k(4, "Mix"),
        ],
        tail: &[],
    },
    Spec {
        kind: Kind::Phaser,
        file: "CP_FC_Phaser.jsfx",
        title: "Phaser",
        band: "PHASER",
        cat: Cat::Modulation,
        show: Show::Sweep,
        knobs: &[
            k(0, "Rate"),
            k(1, "Depth"),
            k(2, "Center"),
            kb(3, "Feedback"),
            k(4, "Stages"),
            k(6, "Mix"),
        ],
        tail: &[&[Tail::Slider {
            p: 5,
            label: "WIDTH",
        }]],
    },
    Spec {
        kind: Kind::Pitch,
        file: "CP_FC_Pitch.jsfx",
        title: "Pitch Shifter",
        band: "PITCH",
        cat: Cat::Pitch,
        show: Show::Arrows,
        knobs: &[kb(0, "Pitch"), kb(1, "Fine"), k(2, "Window"), k(3, "Mix")],
        tail: &[],
    },
    Spec {
        kind: Kind::Resonator,
        file: "CP_FC_Resonator.jsfx",
        title: "Resonator",
        band: "RESONATOR",
        cat: Cat::Texture,
        show: Show::Peaks,
        knobs: &[
            k(0, "Note"),
            k(1, "Chord"),
            k(2, "Decay"),
            k(3, "Damping"),
            k(4, "Width"),
            k(5, "Mix"),
        ],
        tail: &[],
    },
    Spec {
        kind: Kind::Reverb,
        file: "CP_FC_Reverb.jsfx",
        title: "Reverb",
        band: "REVERB",
        cat: Cat::DelayReverb,
        show: Show::Decay,
        knobs: &[
            k(0, "Size"),
            k(1, "Decay"),
            k(2, "Damping"),
            k(3, "Pre-delay"),
            k(5, "Mix"),
        ],
        tail: &[&[Tail::Slider {
            p: 4,
            label: "WIDTH",
        }]],
    },
    Spec {
        kind: Kind::Reverser,
        file: "CP_FC_Reverser.jsfx",
        title: "Reverser",
        band: "REVERSER",
        cat: Cat::Rhythm,
        show: Show::Time,
        knobs: &[ks(0, "Time", 1), k(2, "Mix")],
        tail: &[&[Tail::Sync { p: 1, on: 2.0 }]],
    },
    Spec {
        kind: Kind::RingMod,
        file: "CP_FC_RingMod.jsfx",
        title: "Ring Mod",
        band: "RING MOD",
        cat: Cat::Pitch,
        show: Show::Carrier,
        knobs: &[
            k(0, "Freq"),
            k(1, "Shape"),
            k(2, "Bias"),
            kb(5, "Rectify"),
            k(3, "Width"),
            k(4, "Mix"),
        ],
        tail: &[],
    },
    Spec {
        kind: Kind::Slew,
        file: "CP_FC_Slew.jsfx",
        title: "Slew Limiter",
        band: "SLEW",
        cat: Cat::Distortion,
        show: Show::Slope,
        knobs: &[k(0, "Rise"), k(1, "Fall"), k(2, "Mix")],
        tail: &[],
    },
    Spec {
        kind: Kind::Stereo,
        file: "CP_FC_Stereo.jsfx",
        title: "Stereo",
        band: "STEREO",
        cat: Cat::Stereo,
        show: Show::Width,
        knobs: &[
            kb(0, "Width"),
            k(5, "Spread"),
            k(1, "Mid"),
            k(2, "Side"),
            kb(3, "Balance"),
            k(4, "Mono Bass"),
        ],
        tail: &[],
    },
    Spec {
        kind: Kind::Stutter,
        file: "CP_FC_Stutter.jsfx",
        title: "Stutter",
        band: "STUTTER",
        cat: Cat::Rhythm,
        show: Show::Slices,
        knobs: &[
            k(0, "Chance"),
            k(3, "Repeats"),
            k(4, "Decay"),
            kb(5, "Pitch"),
            k(6, "Mix"),
        ],
        tail: &[
            &[Tail::Cycle {
                p: 1,
                vals: IDX4,
                names: &INTERVALS,
                what: "Every",
                after: false,
            }],
            &[Tail::Cycle {
                p: 2,
                vals: IDX5,
                names: &STEPS,
                what: "Grain",
                after: false,
            }],
        ],
    },
    Spec {
        kind: Kind::TapeStop,
        file: "CP_FC_TapeStop.jsfx",
        title: "Tape Stop",
        band: "TAPE STOP",
        cat: Cat::Rhythm,
        show: Show::Time,
        knobs: &[k(0, "Stop"), k(1, "Curve"), k(2, "Brake"), k(3, "Mix")],
        tail: &[],
    },
    Spec {
        kind: Kind::TranceGate,
        file: "CP_FC_TranceGate.jsfx",
        title: "Trance Gate",
        band: "TRANCE GATE",
        cat: Cat::Rhythm,
        show: Show::Steps,
        knobs: &[
            k(2, "Density"),
            k(3, "Pattern"),
            k(4, "Gate"),
            k(5, "Attack"),
            k(6, "Release"),
            k(7, "Depth"),
        ],
        tail: &[&[
            Tail::Cycle {
                p: 0,
                vals: IDX5,
                names: &STEPS,
                what: "",
                after: false,
            },
            Tail::Cycle {
                p: 1,
                vals: LENGTHS,
                names: &[],
                what: "",
                after: false,
            },
        ]],
    },
    Spec {
        kind: Kind::Transient,
        file: "CP_FC_Transient.jsfx",
        title: "Transient Shaper",
        band: "TRANSIENT",
        cat: Cat::Dynamics,
        show: Show::Transfer,
        knobs: &[
            kb(0, "Attack"),
            kb(1, "Sustain"),
            k(5, "Pump"),
            k(2, "Speed"),
            k(3, "Output"),
            k(4, "Mix"),
        ],
        tail: &[],
    },
    Spec {
        kind: Kind::Tremolo,
        file: "CP_FC_Tremolo.jsfx",
        title: "Tremolo",
        band: "TREMOLO",
        cat: Cat::Modulation,
        show: Show::Sweep,
        knobs: &[
            ks(0, "Rate", 1),
            k(2, "Depth"),
            k(3, "Shape"),
            k(4, "Width"),
        ],
        tail: &[&[Tail::Sync { p: 1, on: 4.0 }]],
    },
    Spec {
        kind: Kind::Vowel,
        file: "CP_FC_Vowel.jsfx",
        title: "Vowel",
        band: "VOWEL",
        cat: Cat::Texture,
        show: Show::Peaks,
        knobs: &[k(0, "Vowel"), kb(1, "Shift"), k(2, "Reso"), k(3, "Mix")],
        tail: &[&[Tail::Seg {
            p: 0,
            parts: &[("A", 0.0), ("E", 1.0), ("I", 2.0), ("O", 3.0), ("U", 4.0)],
            per_row: 5,
        }]],
    },
    Spec {
        kind: Kind::Shaper,
        file: "CP_FC_Shaper.jsfx",
        title: "Shaper",
        band: "SHAPER",
        cat: Cat::Distortion,
        show: Show::Transfer,
        knobs: &[
            k(0, "Drive"),
            k(1, "Shape"),
            kb(2, "Bias"),
            k(3, "Tone"),
            k(4, "Mix"),
        ],
        tail: &[&[Tail::Seg {
            p: 1,
            parts: &[
                ("SOFT", 0.0),
                ("HARD", 1.0),
                ("FOLD", 2.0),
                ("SINE", 3.0),
                ("STEP", 4.0),
                ("RECT", 5.0),
            ],
            per_row: 3,
        }]],
    },
    Spec {
        kind: Kind::Ladder,
        file: "CP_FC_Ladder.jsfx",
        title: "Ladder",
        band: "LADDER",
        cat: Cat::FilterEq,
        show: Show::Response,
        knobs: &[
            k(0, "Cutoff"),
            k(1, "Reso"),
            k(2, "Drive"),
            k(5, "Bass"),
            k(6, "Mix"),
        ],
        tail: &[
            &[Tail::Seg {
                p: 3,
                parts: &[("LP", 0.0), ("BP", 1.0), ("HP", 2.0)],
                per_row: 3,
            }],
            &[Tail::Cycle {
                p: 4,
                vals: SLOPES,
                names: &[],
                what: "Slope",
                after: false,
            }],
        ],
    },
    Spec {
        kind: Kind::NonlinFilter,
        file: "CP_FC_NonlinFilter.jsfx",
        title: "Nonlinear Filter",
        band: "NONLINEAR",
        cat: Cat::FilterEq,
        show: Show::Response,
        knobs: &[
            k(0, "Cutoff"),
            k(1, "Reso"),
            k(2, "Drive"),
            k(4, "Character"),
            k(5, "Mix"),
        ],
        tail: &[
            &[Tail::Seg {
                p: 3,
                parts: &[("LP", 0.0), ("BP", 1.0), ("HP", 2.0), ("NT", 3.0)],
                per_row: 4,
            }],
            &[Tail::Seg {
                p: 4,
                parts: &[("WARM", 0.0), ("DIODE", 1.0), ("FUZZ", 2.0), ("METAL", 3.0)],
                per_row: 4,
            }],
        ],
    },
    Spec {
        kind: Kind::Disperser,
        file: "CP_FC_Disperser.jsfx",
        title: "Disperser",
        band: "DISPERSER",
        cat: Cat::Texture,
        show: Show::Time,
        knobs: &[k(0, "Freq"), k(1, "Amount"), k(2, "Pinch"), k(3, "Mix")],
        tail: &[],
    },
];

/// Le texte de chaque JSFX, tel que CP Studio l'installe.
const TEXTS: [&str; 36] = [
    include_str!("../../cp_module/src/house_jsfx/CP_FC_Bitcrusher.jsfx"),
    include_str!("../../cp_module/src/house_jsfx/CP_FC_Chorus.jsfx"),
    include_str!("../../cp_module/src/house_jsfx/CP_FC_Comb.jsfx"),
    include_str!("../../cp_module/src/house_jsfx/CP_FC_Compressor.jsfx"),
    include_str!("../../cp_module/src/house_jsfx/CP_FC_Delay.jsfx"),
    include_str!("../../cp_module/src/house_jsfx/CP_FC_Distortion.jsfx"),
    include_str!("../../cp_module/src/house_jsfx/CP_FC_EQ3.jsfx"),
    include_str!("../../cp_module/src/house_jsfx/CP_FC_Ensemble.jsfx"),
    include_str!("../../cp_module/src/house_jsfx/CP_FC_Filter.jsfx"),
    include_str!("../../cp_module/src/house_jsfx/CP_FC_Flanger.jsfx"),
    include_str!("../../cp_module/src/house_jsfx/CP_FC_FreqShift.jsfx"),
    include_str!("../../cp_module/src/house_jsfx/CP_FC_Gain.jsfx"),
    include_str!("../../cp_module/src/house_jsfx/CP_FC_Gate.jsfx"),
    include_str!("../../cp_module/src/house_jsfx/CP_FC_Granular.jsfx"),
    include_str!("../../cp_module/src/house_jsfx/CP_FC_Haas.jsfx"),
    include_str!("../../cp_module/src/house_jsfx/CP_FC_Limiter.jsfx"),
    include_str!("../../cp_module/src/house_jsfx/CP_FC_LoFi.jsfx"),
    include_str!("../../cp_module/src/house_jsfx/CP_FC_PhaseDist.jsfx"),
    include_str!("../../cp_module/src/house_jsfx/CP_FC_Phaser.jsfx"),
    include_str!("../../cp_module/src/house_jsfx/CP_FC_Pitch.jsfx"),
    include_str!("../../cp_module/src/house_jsfx/CP_FC_Resonator.jsfx"),
    include_str!("../../cp_module/src/house_jsfx/CP_FC_Reverb.jsfx"),
    include_str!("../../cp_module/src/house_jsfx/CP_FC_Reverser.jsfx"),
    include_str!("../../cp_module/src/house_jsfx/CP_FC_RingMod.jsfx"),
    include_str!("../../cp_module/src/house_jsfx/CP_FC_Slew.jsfx"),
    include_str!("../../cp_module/src/house_jsfx/CP_FC_Stereo.jsfx"),
    include_str!("../../cp_module/src/house_jsfx/CP_FC_Stutter.jsfx"),
    include_str!("../../cp_module/src/house_jsfx/CP_FC_TapeStop.jsfx"),
    include_str!("../../cp_module/src/house_jsfx/CP_FC_TranceGate.jsfx"),
    include_str!("../../cp_module/src/house_jsfx/CP_FC_Transient.jsfx"),
    include_str!("../../cp_module/src/house_jsfx/CP_FC_Tremolo.jsfx"),
    include_str!("../../cp_module/src/house_jsfx/CP_FC_Vowel.jsfx"),
    include_str!("../../cp_module/src/house_jsfx/CP_FC_Shaper.jsfx"),
    include_str!("../../cp_module/src/house_jsfx/CP_FC_Ladder.jsfx"),
    include_str!("../../cp_module/src/house_jsfx/CP_FC_NonlinFilter.jsfx"),
    include_str!("../../cp_module/src/house_jsfx/CP_FC_Disperser.jsfx"),
];

impl Kind {
    fn i(self) -> usize {
        ALL.iter().position(|k| *k == self).unwrap_or(0)
    }

    /// Son device.
    pub fn spec(self) -> &'static Spec {
        &SPECS[self.i()]
    }

    /// Le texte de son JSFX.
    pub fn text(self) -> &'static str {
        TEXTS[self.i()]
    }

    /// Ses curseurs, lus dans son texte (une fois).
    pub fn sliders(self) -> &'static [Slider] {
        static S: OnceLock<Vec<Vec<Slider>>> = OnceLock::new();
        let all = S.get_or_init(|| TEXTS.iter().map(|t| jsfx::sliders(t)).collect());
        &all[self.i()]
    }

    /// Le curseur du parametre `p`.
    pub fn slider(self, p: usize) -> Option<&'static Slider> {
        self.sliders().get(p)
    }

    /// Les rangs de ses vu-metres (« (meter) » dans leur nom : jamais un
    /// bouton, jamais suivis), sans celui de la cle ([`crate::key`]).
    pub fn meters(self) -> impl Iterator<Item = usize> {
        self.sliders()
            .iter()
            .enumerate()
            .filter(|(_, s)| is_meter(&s.label) && !crate::key::is_key(&s.label))
            .map(|(i, _)| i)
    }

    /// L'effet d'un nom de REAPER (« CP - Filter », « JS: CP - Filter (FX
    /// Constellation) », le titre seul).
    pub fn of_name(name: &str) -> Option<Kind> {
        let n = name.trim();
        let n = match n.split_once(": ") {
            Some((pre, rest)) if pre.len() <= 6 && !pre.contains(' ') => rest,
            _ => n,
        };
        // Un JSFX que REAPER n'a pas encore range dans sa liste porte aussi
        // son fichier : « CP - Ladder (FX Constellation) [CP FX .../....jsfx] ».
        let n = match n.strip_suffix(".jsfx]").and_then(|_| n.rsplit_once(" [")) {
            Some((a, _)) => a.trim(),
            None => n,
        };
        let n = n.strip_suffix("(FX Constellation)").unwrap_or(n).trim();
        let n = n.strip_prefix("CP - ").unwrap_or(n).trim();
        SPECS
            .iter()
            .find(|s| s.title.eq_ignore_ascii_case(n))
            .map(|s| s.kind)
    }

    /// La valeur du curseur `p` (unites du JSFX) pour une valeur normalisee
    /// de REAPER (la loi de sa forme).
    pub fn value(self, p: usize, norm: f64) -> f64 {
        self.slider(p).and_then(|s| s.value(norm)).unwrap_or(norm)
    }

    /// La valeur normalisee de REAPER d'une valeur du curseur `p`.
    pub fn norm(self, p: usize, v: f64) -> f64 {
        self.slider(p).and_then(|s| s.norm(v)).unwrap_or(0.0)
    }

    /// Le defaut du curseur `p`, normalise.
    pub fn norm_default(self, p: usize) -> f64 {
        self.slider(p).and_then(|s| s.norm_default()).unwrap_or(0.0)
    }
}

/// Un vu-metre (une sortie de l'effet, jamais un reglage).
pub fn is_meter(label: &str) -> bool {
    label.to_lowercase().contains("(meter)")
}

/// Un curseur que rien ne montre, ne tire ni ne lie : un vu-metre, ou un
/// curseur de la cle ([`crate::key`]).
pub fn is_aside(label: &str) -> bool {
    is_meter(label) || crate::key::is_key(label)
}

/// L'unite d'un libelle : ce qui est entre ses dernieres parentheses.
fn unit(label: &str) -> &str {
    match (label.rfind('('), label.rfind(')')) {
        (Some(a), Some(b)) if b > a => &label[a + 1..b],
        _ => "",
    }
}

/// Une frequence lisible (« 220 Hz », « 1.20 kHz », « 0.80 Hz »).
pub fn hz(f: f64) -> String {
    if f >= 10_000.0 {
        format!("{:.1} kHz", f / 1000.0)
    } else if f >= 1000.0 {
        format!("{:.2} kHz", f / 1000.0)
    } else if f >= 100.0 {
        format!("{f:.0} Hz")
    } else if f >= 10.0 {
        format!("{f:.1} Hz")
    } else {
        format!("{f:.2} Hz")
    }
}

/// Une duree lisible en millisecondes (« 0.05 ms », « 4.2 ms », « 150 ms »,
/// « 1.20 s »).
pub fn ms(t: f64) -> String {
    if t >= 1000.0 {
        format!("{:.2} s", t / 1000.0)
    } else if t >= 10.0 {
        format!("{t:.0} ms")
    } else if t >= 1.0 {
        format!("{t:.1} ms")
    } else {
        format!("{t:.2} ms")
    }
}

/// Des decibels signes (« +3.5 dB », « 0.0 dB »).
pub fn db(d: f64) -> String {
    if d.abs() < 0.05 {
        "0.0 dB".into()
    } else {
        format!("{d:+.1} dB")
    }
}

/// Le nom d'une note MIDI (69 = A4), arrondie.
pub fn note(n: f64) -> String {
    const N: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    let r = n.round() as i64;
    format!("{}{}", N[r.rem_euclid(12) as usize], r.div_euclid(12) - 1)
}

/// Le nom le plus proche d'une valeur continue (un morphing, un accord).
fn nearest<'a>(names: &[&'a str], v: f64) -> &'a str {
    let i = (v.round().max(0.0) as usize).min(names.len().saturating_sub(1));
    names.get(i).copied().unwrap_or("")
}

/// Le texte d'un curseur a la valeur `v` (unites du JSFX), en mots de
/// musicien : la note, l'accord, la division, la voyelle ; sinon son unite.
pub fn text(kind: Kind, p: usize, v: f64) -> String {
    let Some(s) = kind.slider(p) else {
        return format!("{v:.2}");
    };
    // Les listes et les morphings : leurs noms.
    let names: Option<&[&str]> = match (kind, p) {
        (Kind::Delay, 1) => Some(&DELAY_SYNC),
        (Kind::Reverser, 1) => Some(&REVERSER_SYNC),
        (Kind::Tremolo, 1) => Some(&TREMOLO_SYNC),
        (Kind::TranceGate, 0) | (Kind::Stutter, 2) => Some(&STEPS),
        (Kind::Stutter, 1) => Some(&INTERVALS),
        (Kind::Filter, 2) | (Kind::Ladder, 3) | (Kind::NonlinFilter, 3) => Some(&MORPH),
        (Kind::Distortion, 1) => Some(&SHAPES),
        (Kind::Shaper, 1) => Some(&CURVES),
        (Kind::NonlinFilter, 4) => Some(&CHARS),
        (Kind::Resonator, 1) => Some(&CHORD_NAMES),
        (Kind::Vowel, 0) => Some(&VOWELS),
        (Kind::Gain, 3) => Some(&["Normal", "\u{00d8} L", "\u{00d8} R", "\u{00d8} L R"]),
        _ => None,
    };
    if let Some(n) = names {
        return nearest(n, v - s.lo).to_string();
    }
    match (kind, p) {
        (Kind::Resonator, 0) => return note(v),
        (Kind::TranceGate, 3) => return format!("#{}", (v * 997.0 + 0.5).floor() as i64),
        (Kind::TranceGate, 1) => return format!("{} steps", v.round() as i64),
        (Kind::Stutter, 3) => return format!("{}x", v.round() as i64),
        (Kind::Bitcrusher, 0) => return format!("{v:.1} bit"),
        (Kind::Compressor, 1) => return format!("{v:.1}:1"),
        (Kind::Compressor, 4) => return format!("{v:.0} dB"),
        (Kind::Phaser, 4) => return format!("{v:.1}"),
        (Kind::Ladder, 4) => return format!("{v:.0} dB"),
        (Kind::Disperser, 1) => return format!("{v:.1}"),
        (Kind::Granular, 2) => return format!("{v:.1}x"),
        _ => {}
    }
    match unit(&s.label) {
        "Hz" => hz(v),
        "ms" => ms(v),
        "s" => format!("{v:.1} s"),
        "dB" => db(v),
        "%" if s.lo < 0.0 => format!("{v:+.0} %"),
        "%" => format!("{v:.0} %"),
        "st" => format!("{v:+.2} st"),
        "ct" => format!("{v:+.0} ct"),
        _ => format!("{v:.2}"),
    }
}

/// La duree d'une noire au tempo `bpm`, en millisecondes.
pub fn beat_ms(bpm: f64) -> f64 {
    60_000.0 / bpm.max(1.0)
}

/// La duree en noires d'une division (-1 : une mesure de `bar` noires, -2 :
/// deux).
pub fn beats_of(b: f64, bar: f64) -> f64 {
    if b < 0.0 { -b * bar } else { b }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_house_effect_is_read_from_its_real_text() {
        for kind in ALL {
            let sp = kind.spec();
            assert_eq!(sp.kind, kind, "le catalogue suit ALL");
            let t = kind.text();
            let desc = t.lines().find(|l| l.starts_with("desc:")).unwrap();
            assert_eq!(
                desc.trim(),
                format!("desc: CP - {} (FX Constellation)", sp.title),
                "{kind:?}"
            );
            let sl = kind.sliders();
            assert!(!sl.is_empty(), "{kind:?}");
            // Numerotes sans trou : le rang du parametre est celui du curseur.
            assert!(sl.iter().enumerate().all(|(i, s)| s.n == i + 1), "{kind:?}");
            // Toutes les formes sont connues : chaque bouton a sa loi.
            for s in sl {
                assert!(s.norm_default().is_some(), "{kind:?} {}", s.label);
            }
            // Le nom de REAPER retrouve l'effet.
            assert_eq!(Kind::of_name(&format!("CP - {}", sp.title)), Some(kind));
            assert_eq!(
                Kind::of_name(&format!("JS: CP - {} (FX Constellation)", sp.title)),
                Some(kind)
            );
        }
        assert_eq!(Kind::of_name("Pro-Q 3"), None);
        assert_eq!(Kind::of_name("CP - Comb Filter"), Some(Kind::Comb));
        let fresh = "JS: CP - Ladder (FX Constellation) [CP FX Constellation/CP_FC_Ladder.jsfx]";
        assert_eq!(Kind::of_name(fresh), Some(Kind::Ladder));
    }

    #[test]
    fn every_device_holds_every_setting_and_no_meter() {
        for kind in ALL {
            let sp = kind.spec();
            let sl = kind.sliders();
            assert!(
                (2..=6).contains(&sp.knobs.len()),
                "{kind:?} : {} boutons",
                sp.knobs.len()
            );
            let mut held = vec![false; sl.len()];
            for kn in sp.knobs {
                let s = &sl[kn.p];
                assert!(!is_aside(&s.label), "{kind:?} {}", s.label);
                assert!(!held[kn.p], "{kind:?} : {} deux fois", s.label);
                held[kn.p] = true;
                if let Some(q) = kn.sync {
                    held[q] = true;
                }
                // Un bouton bipolaire a son zero au milieu de sa course.
                if kn.bip {
                    assert!((s.lo + s.hi).abs() < 1e-9 || s.lo == 0.0, "{kind:?}");
                }
            }
            for row in sp.tail {
                for t in *row {
                    let p = match *t {
                        Tail::Seg { p, parts, .. } => {
                            for (_, v) in parts {
                                assert!((sl[p].lo..=sl[p].hi).contains(v), "{kind:?}");
                            }
                            p
                        }
                        Tail::Cycle { p, vals, names, .. } => {
                            for v in vals {
                                assert!((sl[p].lo..=sl[p].hi).contains(v), "{kind:?}");
                            }
                            if !names.is_empty() {
                                assert_eq!(
                                    names.len() as f64,
                                    sl[p].hi - sl[p].lo + 1.0,
                                    "{kind:?} : un nom par case"
                                );
                            }
                            p
                        }
                        Tail::Sync { p, on } => {
                            assert!(on > 0.0 && on <= sl[p].hi, "{kind:?}");
                            p
                        }
                        Tail::Bits { p, labels } => {
                            assert_eq!(sl[p].hi + 1.0, (1u32 << labels.len()) as f64);
                            p
                        }
                        Tail::Slider { p, .. } => p,
                        Tail::Gr => {
                            assert!(kind.meters().next().is_some(), "{kind:?}");
                            continue;
                        }
                    };
                    assert!(!is_aside(&sl[p].label), "{kind:?}");
                    held[p] = true;
                }
            }
            for (i, s) in sl.iter().enumerate() {
                assert!(
                    held[i] || is_aside(&s.label),
                    "{kind:?} : « {} » n'a pas de place",
                    s.label
                );
            }
        }
    }

    #[test]
    fn the_families_are_those_of_the_quick_menu() {
        // Le menu rapide (`FxPopup.dc.html`) : nos effets par famille.
        let want: [(&str, Cat); 36] = [
            ("Compressor", Cat::Dynamics),
            ("Gate", Cat::Dynamics),
            ("Limiter", Cat::Dynamics),
            ("Transient Shaper", Cat::Dynamics),
            ("Filter", Cat::FilterEq),
            ("3-Band EQ", Cat::FilterEq),
            ("Ladder", Cat::FilterEq),
            ("Nonlinear Filter", Cat::FilterEq),
            ("Chorus", Cat::Modulation),
            ("Ensemble", Cat::Modulation),
            ("Flanger", Cat::Modulation),
            ("Phaser", Cat::Modulation),
            ("Tremolo", Cat::Modulation),
            ("Delay", Cat::DelayReverb),
            ("Reverb", Cat::DelayReverb),
            ("Bitcrusher", Cat::Distortion),
            ("Distortion", Cat::Distortion),
            ("Lo-Fi", Cat::Distortion),
            ("Phase Distortion", Cat::Distortion),
            ("Shaper", Cat::Distortion),
            ("Slew Limiter", Cat::Distortion),
            ("Frequency Shifter", Cat::Pitch),
            ("Pitch Shifter", Cat::Pitch),
            ("Ring Mod", Cat::Pitch),
            ("Reverser", Cat::Rhythm),
            ("Stutter", Cat::Rhythm),
            ("Tape Stop", Cat::Rhythm),
            ("Trance Gate", Cat::Rhythm),
            ("Gain", Cat::Stereo),
            ("Haas", Cat::Stereo),
            ("Stereo", Cat::Stereo),
            ("Comb Filter", Cat::Texture),
            ("Disperser", Cat::Texture),
            ("Granular", Cat::Texture),
            ("Resonator", Cat::Texture),
            ("Vowel", Cat::Texture),
        ];
        for (title, cat) in want {
            let k = Kind::of_name(title).unwrap_or_else(|| panic!("{title}"));
            assert_eq!(k.spec().cat, cat, "{title}");
        }
        assert_eq!(Cat::Distortion.label(), "Distortion & Lo-fi");
    }

    #[test]
    fn values_follow_the_law_of_each_slider() {
        // Cutoff : 20 .. 20000 en log ; le milieu normalise est 632 Hz.
        let v = Kind::Filter.value(0, 0.5);
        assert!((v - (20.0f64 * 20000.0).sqrt()).abs() < 1e-6, "{v}");
        assert!((Kind::Filter.norm(0, v) - 0.5).abs() < 1e-12);
        // Une liste : ses cases.
        assert_eq!(Kind::Delay.value(1, 0.4), 4.0);
        assert_eq!(text(Kind::Delay, 1, 4.0), "1/8");
        assert_eq!(text(Kind::Filter, 0, 1000.0), "1.00 kHz");
        assert_eq!(text(Kind::Compressor, 0, -18.0), "-18.0 dB");
        assert_eq!(text(Kind::Resonator, 0, 57.0), "A3");
        assert_eq!(text(Kind::Resonator, 1, 2.2), "Maj");
        assert_eq!(text(Kind::Vowel, 0, 3.6), "U");
        assert_eq!(text(Kind::Chorus, 3, -20.0), "-20 %");
        assert_eq!(text(Kind::Pitch, 0, 7.0), "+7.00 st");
        assert_eq!(text(Kind::Shaper, 1, 4.2), "Steps");
        assert_eq!(text(Kind::Ladder, 4, 17.8), "18 dB");
        assert_eq!(text(Kind::Ladder, 3, 2.0), "HP");
        assert_eq!(text(Kind::NonlinFilter, 4, 0.9), "Diode");
        assert_eq!(text(Kind::Reverb, 1, 2.0), "2.0 s");
        assert_eq!(text(Kind::Delay, 0, 375.0), "375 ms");
        // Le Compressor a trois vu-metres, en fin.
        assert_eq!(Kind::Compressor.meters().collect::<Vec<_>>(), vec![7, 8, 9]);
        assert_eq!(Kind::Filter.meters().count(), 0);
    }
}
