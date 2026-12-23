//! LA SOURCE DE LA WORKSTATION : le moteur sonore du plugin « CP Source »
//! (decide le 20 decembre : un plugin en Rust plutot que le Sound Gen en
//! JSFX, plus rapide, polyphonique, perenne). Pur : ni REAPER, ni plugin,
//! ni allocation dans [`Engine::process`].
//!
//! v0.3 (le 20 decembre au soir) : un INSTRUMENT qu'on joue, qui remplace le
//! Sound Gen. Trois couches (A, B, C) se superposent :
//! - [`Mode::Osc`] : une forme qui se transforme (sinus, triangle, scie,
//!   carre), en unisson desaccorde ;
//! - [`Mode::Wavetable`] : huit images d'onde, la position glisse de l'une
//!   a l'autre ([`Wavetable::builtin`]) ;
//! - [`Mode::Sample`] : un son charge, joue a la hauteur de la note (debut,
//!   longueur, boucle et son fondu, a l'envers) ;
//! - [`Mode::Granular`] : des grains du meme son.
//!
//! Chaque couche a sa hauteur (suivre la touche ou non, fin, calage sur une
//! gamme), son bruit, sa balance, sa FM (d'une autre couche, d'elle-meme ou d'un
//! bruit : [`FmFrom`] ; en phase, en frequence, en anneau ou en amplitude :
//! [`FmType`]). Puis
//! par voix : un clic d'attaque, une saturation, un filtre (LP, LP24, BP, HP,
//! Notch), une enveloppe DAHDSR calable au tempo. Le jeu : notes (poly 1 a
//! 16, mono avec legato, glide, priorite) ou bourdon (Fixed : une note qui
//! tient sans qu'on joue ; Keys : les notes jouees s'accrochent en accord et
//! tiennent apres le relachement, rien avant la premiere ; une porte
//! rythmique calee sur le temps), HOLD.
//!
//! Chaque reglage est un nombre de 0 a 1 ([`PARAMS`]) : le plugin les expose
//! tels quels a REAPER, la WorkStation et ses modulateurs les menent. Les
//! rangs 0 a 55 sont ceux de la v0.2 (meme sens, meme nom : le nom est la cle
//! de l'etat) ; la v0.3 ajoute 56 a 127 ([`p`], [`x`], [`layer_x`]), la
//! modulation interne 128 a 160 ([`modu`]), puis ce qui est venu apres
//! (161 : l'allumage de la couche A, [`layer_on`]). Un reglage neuf se pose A
//! LA FIN : les automations et les liens de REAPER tiennent les rangs.
//! - Une liste se lit `floor(v * N)` (bornee) et s'ecrit au centre de sa case
//!   `(i + 0.5) / N` ([`bins`], [`enum_value`]) ; un interrupteur est vrai a
//!   partir de 0,5 ([`is_toggle`]).
//! - 125 a 127 sont des SORTIES (lecture seule, jamais enregistrees) et 71
//!   (Hold) un GESTE : [`is_output`], [`is_gesture`], [`is_saved`],
//!   [`is_user`].
//!
//! Le calcul : tout ce qui coute (puissances, tangentes, racines) se fait au
//! rythme de controle, tous les 32 echantillons ; dans le tick, les valeurs
//! glissent en ligne droite. Rien ne claque : un vol de voix, une frappe
//! mono, un CC 120, un changement de mode ou de filtre, un tirage passent par
//! un fondu. Un banc joue chaque geste et le mesure (`tests_clicks`).
//!
//! # L'ampli est une forme (21 decembre)
//!
//! L'enveloppe d'ampli court dans chaque voix sur le coureur des formes
//! (`cp_shape::Core`), a l'echantillon. Par defaut, sa forme vient des
//! reglages DAHDSR a la loi exacte (`cp_shape::amp::free`) : le son par
//! defaut est celui de la v0.3 a 4e-5 pres (`v03`, l'oracle des tests). Une
//! forme dessinee arrive par la table de la modulation ([`modu::Table::amp`]) ;
//! DLY, A, H, D, S, R en sont alors des raccourcis (`cp_shape::amp::apply`).
//!
//! # La modulation interne (21 decembre)
//!
//! Une forme de la piste liee a un reglage de CP Source court aussi DANS CP
//! Source, a l'echantillon et par voix ([`modu`]) : modulation d'amplitude,
//! de hauteur, d'index de FM et de coupure a la frequence audio. Le module
//! l'y ecrit (une table par boite aux lettres, une profondeur par route en
//! parametre) et garde le lien de REAPER a profondeur nulle. Le cout, pire cas
//! (16 voix, 8 routes a 1 kHz par voix) : 12 % d'un coeur de plus que le meme
//! son sans modulation. L'ampli en forme, lui : 16 voix pour 61 ms par
//! seconde de son, contre 54 ms en v0.3.

mod dsp;
mod engine;
pub mod modlive;
mod modrt;
pub mod modu;
mod sample;
mod wavetable;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_clicks;
#[cfg(test)]
mod tests_fm;
#[cfg(test)]
mod tests_layers;
#[cfg(test)]
mod tests_mod;
#[cfg(test)]
mod v02;
#[cfg(test)]
mod v03;

pub use engine::{Engine, Outputs, Transport};
pub use sample::Sample;
pub use wavetable::Wavetable;

pub const MAX_VOICES: usize = 16;
pub const MAX_UNISON: usize = 7;
pub const MAX_GRAINS: usize = 24;
/// La taille d'une image de la table d'ondes.
pub const WT_LEN: usize = 2048;
pub const WT_FRAMES: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Osc,
    Wavetable,
    Sample,
    Granular,
}

impl Mode {
    pub const ALL: [Mode; 4] = [Mode::Osc, Mode::Wavetable, Mode::Sample, Mode::Granular];
    pub fn of(v: f64) -> Mode {
        Mode::ALL[((v * 4.0).floor().max(0.0) as usize).min(3)]
    }
    /// Le nom court (les boutons de la WorkStation).
    pub fn short(self) -> &'static str {
        match self {
            Mode::Osc => "OSC",
            Mode::Wavetable => "WAVE",
            Mode::Sample => "SAMPLE",
            Mode::Granular => "GRAIN",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Mode::Osc => "OSC",
            Mode::Wavetable => "WAVETABLE",
            Mode::Sample => "SAMPLE",
            Mode::Granular => "GRANULAR",
        }
    }
}

/// Les couches qui se superposent.
pub const LAYERS: usize = 3;

/// Les reglages du plugin, tous de 0 a 1 (leur sens : [`PARAMS`]).
pub const N_PARAMS: usize = 168;
/// Ceux du son d'avant la modulation interne : les rangs 0 a 127.
const N_SOUND: usize = 128;

/// La note MIDI 60 (do 4) en valeur de reglage : le defaut de « Drone Note »
/// et de « Base ».
const NOTE_60: f64 = 60.0 / 127.0;
/// Le defaut de « Gate Rate » : 4 Hz (`0.1 * 200^v`).
const GATE_4HZ: f64 = 0.6962360309717192;

/// (nom court, defaut) de chaque reglage, dans l'ordre de leur numero. Le nom
/// est la cle de l'etat du plugin : on n'en renomme jamais un.
pub const PARAMS: [(&str, f64); N_PARAMS] = {
    let mut out = [("", 0.0); N_PARAMS];
    let mut i = 0;
    while i < N_SOUND {
        out[i] = SOUND[i];
        i += 1;
    }
    // La modulation interne : la boite de sa table, ses profondeurs (0,5 :
    // aucune).
    while i < modu::END {
        out[i] = (
            modu::NAMES[i - modu::MAILBOX],
            if i == modu::MAILBOX { 0.0 } else { 0.5 },
        );
        i += 1;
    }
    out[p::A_ON] = ("A On", 1.0);
    // La FM de chaque couche : d'ou elle vient, comment elle agit. Les
    // defauts sont la chaine d'avant (A par B, B par C, C par elle-meme, en
    // phase) : un etat plus ancien, sans ces lignes, sonne pareil.
    out[p::FM_FROM] = ("A FM From", 1.5 / 4.0);
    out[p::FM_FROM + 1] = ("B FM From", 2.5 / 4.0);
    out[p::FM_FROM + 2] = ("C FM From", 2.5 / 4.0);
    out[p::FM_TYPE] = ("A FM Type", 0.5 / 5.0);
    out[p::FM_TYPE + 1] = ("B FM Type", 0.5 / 5.0);
    out[p::FM_TYPE + 2] = ("C FM Type", 0.5 / 5.0);
    out
};

// (Shape a 0 : chaque couche nait en SINUS. Il naissait a 0,5 avant le 23
// decembre 2026 ; un etat ecrit tout ce qu'il garde, il porte donc le sien.)
const SOUND: [(&str, f64); N_SOUND] = [
    ("Mode", 0.0),
    ("Shape", 0.0),
    ("Detune", 0.2),
    ("Voices", 0.0),
    ("Pitch", 0.5),
    ("Position", 0.0),
    ("Warp", 0.0),
    ("Start", 0.0),
    ("Length", 1.0),
    ("Loop", 0.0),
    ("Size", 0.3),
    ("Density", 0.5),
    ("Spray", 0.2),
    ("Cutoff", 0.85),
    ("Reso", 0.1),
    ("Drive", 0.0),
    ("Env", 0.3),
    ("Attack", 0.02),
    ("Decay", 0.3),
    ("Sustain", 0.7),
    ("Release", 0.25),
    ("Level", 0.7),
    ("Sample", 0.0),
    ("A Level", 1.0),
    ("B On", 0.0),
    ("B Mode", 0.0),
    ("B Shape", 0.0),
    ("B Detune", 0.2),
    ("B Voices", 0.0),
    ("B Pitch", 0.5),
    ("B Position", 0.0),
    ("B Warp", 0.0),
    ("B Start", 0.0),
    ("B Length", 1.0),
    ("B Loop", 0.0),
    ("B Size", 0.3),
    ("B Density", 0.5),
    ("B Spray", 0.2),
    ("B Level", 0.7),
    ("Sample B", 0.0),
    ("C On", 0.0),
    ("C Mode", 0.0),
    ("C Shape", 0.0),
    ("C Detune", 0.2),
    ("C Voices", 0.0),
    ("C Pitch", 0.5),
    ("C Position", 0.0),
    ("C Warp", 0.0),
    ("C Start", 0.0),
    ("C Length", 1.0),
    ("C Loop", 0.0),
    ("C Size", 0.3),
    ("C Density", 0.5),
    ("C Spray", 0.2),
    ("C Level", 0.7),
    ("Sample C", 0.0),
    // --- v0.3 : JOUER (56..71)
    ("Trigger", 0.25),
    ("Poly", 1.0),
    ("Legato", 1.0),
    ("Glide", 0.0),
    ("Glide Mode", 0.25),
    ("Priority", 1.0 / 6.0),
    ("Phase", 1.0 / 6.0),
    ("Bend Range", 2.0 / 24.0),
    ("Vel Amp", 1.0),
    ("Drone Note", NOTE_60),
    ("Drone Pitch", 0.75),
    ("Gate", 0.0),
    ("Gate Rate", GATE_4HZ),
    ("Gate Sync", 0.05),
    ("Gate Duty", 0.5),
    ("Hold", 0.0),
    // --- le SON (72..76)
    ("Anti-Alias", 0.5),
    ("Auto Gain", 0.0),
    ("Click", 0.0),
    ("Scale", 0.5 / 17.0),
    ("Scale Root", 0.5 / 12.0),
    // --- l'AMPLI en plus (77..79)
    ("Amp Delay", 0.0),
    ("Amp Hold", 0.0),
    ("Amp Sync", 0.0625),
    // --- le FILTRE en plus (80..82)
    ("Filter Type", 0.5 / 6.0),
    ("Key Track", 0.0),
    ("Vel Cutoff", 0.5),
    // --- chaque COUCHE en plus (83..124) : `layer_x(l, k)`
    ("A Fine", 0.5),
    ("A Pitch Mod", 0.5),
    ("A Pan", 0.5),
    ("A Spread", 0.8),
    ("A Noise", 0.0),
    ("A Color", 0.5),
    ("A FM", 0.0),
    ("A Snap", 0.0),
    ("A Follow", 1.0),
    ("A Base", NOTE_60),
    ("A Reverse", 0.0),
    ("A Loop Start", 0.0),
    ("A Loop End", 1.0),
    ("A X-Fade", 0.0),
    ("B Fine", 0.5),
    ("B Pitch Mod", 0.5),
    ("B Pan", 0.5),
    ("B Spread", 0.8),
    ("B Noise", 0.0),
    ("B Color", 0.5),
    ("B FM", 0.0),
    ("B Snap", 0.0),
    ("B Follow", 1.0),
    ("B Base", NOTE_60),
    ("B Reverse", 0.0),
    ("B Loop Start", 0.0),
    ("B Loop End", 1.0),
    ("B X-Fade", 0.0),
    ("C Fine", 0.5),
    ("C Pitch Mod", 0.5),
    ("C Pan", 0.5),
    ("C Spread", 0.8),
    ("C Noise", 0.0),
    ("C Color", 0.5),
    ("C FM", 0.0),
    ("C Snap", 0.0),
    ("C Follow", 1.0),
    ("C Base", NOTE_60),
    ("C Reverse", 0.0),
    ("C Loop Start", 0.0),
    ("C Loop End", 1.0),
    ("C X-Fade", 0.0),
    // --- les SORTIES (125..127), lecture seule
    ("Env Out", 0.0),
    ("Peak Out", 0.0),
    ("Voices Out", 0.0),
];

/// Le rang des reglages de la couche A, des reglages partages et de ceux de
/// la v0.3.
pub mod p {
    pub const MODE: usize = 0;
    pub const SHAPE: usize = 1;
    pub const DETUNE: usize = 2;
    pub const VOICES: usize = 3;
    pub const PITCH: usize = 4;
    pub const POSITION: usize = 5;
    pub const WARP: usize = 6;
    pub const START: usize = 7;
    pub const LENGTH: usize = 8;
    pub const LOOP: usize = 9;
    pub const SIZE: usize = 10;
    pub const DENSITY: usize = 11;
    pub const SPRAY: usize = 12;
    pub const CUTOFF: usize = 13;
    pub const RESO: usize = 14;
    pub const DRIVE: usize = 15;
    pub const ENV: usize = 16;
    pub const ATTACK: usize = 17;
    pub const DECAY: usize = 18;
    pub const SUSTAIN: usize = 19;
    pub const RELEASE: usize = 20;
    pub const LEVEL: usize = 21;
    pub const A_LEVEL: usize = 23;
    pub const B_ON: usize = 24;
    pub const C_ON: usize = 40;

    // JOUER
    /// Notes, Drone (2 cases).
    pub const TRIGGER: usize = 56;
    /// `1 + round(15 v)` voix : 1 = mono. Au bourdon Keys : le nombre de
    /// notes accrochees (au-dela, la plus ancienne se relache).
    pub const POLY: usize = 57;
    /// En mono : une touche liee change la hauteur sans refrapper.
    pub const LEGATO: usize = 58;
    /// `2 v^2` s. Au bourdon Keys : seulement quand une note accrochee est
    /// remplacee par une seule (un accord ne glisse pas).
    pub const GLIDE: usize = 59;
    /// Legato (seulement quand une touche est deja tenue), Always.
    pub const GLIDE_MODE: usize = 60;
    /// Last, Low, High (mono).
    pub const PRIORITY: usize = 61;
    /// Random, Reset, Free : la phase des oscillateurs a la note.
    pub const PHASE: usize = 62;
    /// `round(24 v)` demi-tons.
    pub const BEND_RANGE: usize = 63;
    /// Gain de velocite `1 - v (1 - vel)` (aussi les notes accrochees du
    /// bourdon Keys).
    pub const VEL_AMP: usize = 64;
    /// `round(127 v)` : la note du bourdon Fixed, et celle de HOLD aux notes.
    pub const DRONE_NOTE: usize = 65;
    /// Fixed : le bourdon tient Drone Note, toujours. Keys : rien ne sonne
    /// avant la premiere note ; les notes jouees s'accrochent (une voix par
    /// note, jusqu'a Poly) et tiennent apres le relachement ; touches tenues,
    /// une note s'ajoute, toutes lachees, la suivante ouvre un accord neuf
    /// qui remplace l'ancien (une note commune continue). CC 120 et 123
    /// vident l'accord ; il ne s'enregistre pas.
    pub const DRONE_PITCH: usize = 66;
    /// La porte rythmique du bourdon (toutes ses voix ensemble).
    pub const GATE: usize = 67;
    /// `0.1 * 200^v` Hz.
    pub const GATE_RATE: usize = 68;
    /// Free, 1/32, 1/16T, 1/16, 1/8T, 1/8, 1/4T, 1/4, 1/2, 1 bar.
    pub const GATE_SYNC: usize = 69;
    /// `0.01 + 0.98 v`.
    pub const GATE_DUTY: usize = 70;
    /// Le bouton HOLD (un GESTE, jamais enregistre) : aux notes, il tient
    /// Drone Note ; au bourdon, un front montant refrappe ses voix.
    pub const HOLD: usize = 71;

    // LE SON
    /// Off, On, High (High : generateurs et saturation surechantillonnes x2).
    pub const ANTI_ALIAS: usize = 72;
    pub const AUTO_GAIN: usize = 73;
    pub const CLICK: usize = 74;
    /// Off et les 16 gammes du Sound Gen (17 cases).
    pub const SCALE: usize = 75;
    /// C..B (12 cases).
    pub const SCALE_ROOT: usize = 76;

    // L'AMPLI
    /// `2 v^2` s.
    pub const AMP_DELAY: usize = 77;
    /// `2 v^2` s.
    pub const AMP_HOLD: usize = 78;
    /// Free, 1/32, 1/16, 1/8, 1/4, 1/2, 1 bar, 2 bars.
    pub const AMP_SYNC: usize = 79;

    // LE FILTRE
    /// LP, LP24, BP, HP, Notch, Off.
    pub const FILTER_TYPE: usize = 80;
    /// `v` octave par octave, autour de la note 69.
    pub const KEY_TRACK: usize = 81;
    /// `(2 v - 1) (vel - 1) 4` octaves.
    pub const VEL_CUTOFF: usize = 82;

    /// Le premier reglage des couches en plus ([`super::layer_x`]).
    pub const LAYER_X: usize = 83;

    // LES SORTIES
    /// L'enveloppe d'ampli, la plus haute des voix actives.
    pub const ENV_OUT: usize = 125;
    /// La crete de la sortie, qui retombe de 20 dB en 300 ms.
    pub const PEAK_OUT: usize = 126;
    /// Les voix actives / 16.
    pub const VOICES_OUT: usize = 127;

    // APRES LA MODULATION INTERNE (128..160, [`super::modu`])
    /// L'allumage de la couche A (B et C ont le leur dans leur bloc) : venu
    /// en dernier, allume par defaut. Un interrupteur : ni ROLL ni une
    /// source ne le mene.
    pub const A_ON: usize = 161;
    /// D'ou vient la FM des couches A, B, C (162, 163, 164) :
    /// [`super::FmFrom`]. Une couche qui se choisit se module elle-meme.
    pub const FM_FROM: usize = 162;
    /// Comment elle agit (165, 166, 167) : [`super::FmType`].
    pub const FM_TYPE: usize = 165;
}

/// Les reglages d'une couche (son generateur), par leur place dans son bloc.
pub mod g {
    pub const MODE: usize = 0;
    pub const SHAPE: usize = 1;
    pub const DETUNE: usize = 2;
    pub const VOICES: usize = 3;
    pub const PITCH: usize = 4;
    pub const POSITION: usize = 5;
    pub const WARP: usize = 6;
    pub const START: usize = 7;
    pub const LENGTH: usize = 8;
    pub const LOOP: usize = 9;
    pub const SIZE: usize = 10;
    pub const DENSITY: usize = 11;
    pub const SPRAY: usize = 12;
    pub const LEVEL: usize = 13;
    pub const COUNT: usize = 14;
}

/// Les reglages de couche de la v0.3, par leur place dans le bloc de la
/// couche ([`layer_x`]).
pub mod x {
    /// `(2 v - 1) 100` cents.
    pub const FINE: usize = 0;
    /// `(2 v - 1) 48` demi-tons, continu : la piste d'atterrissage d'une
    /// modulation de hauteur (pas de bouton).
    pub const PITCH_MOD: usize = 1;
    /// Balance `2 v - 1` (unite au centre).
    pub const PAN: usize = 2;
    /// L'etalement stereo de l'unisson.
    pub const SPREAD: usize = 3;
    /// Le fondu du son vers le bruit.
    pub const NOISE: usize = 4;
    /// La couleur du bruit : 0 sombre, 0,5 blanc, 1 clair.
    pub const COLOR: usize = 5;
    /// Combien la source de FM de la couche ([`super::fm_from`]) agit sur
    /// elle, a la maniere de [`super::fm_type`] ([`super::fm_depth`]).
    pub const FM: usize = 6;
    /// Caler cette couche sur Scale / Scale Root.
    pub const SNAP: usize = 7;
    /// Suivre la touche (sinon : Base + Pitch).
    pub const FOLLOW: usize = 8;
    /// `round(127 v)` : la note d'origine du sample, ou la note fixe sans
    /// Follow.
    pub const BASE: usize = 9;
    pub const REVERSE: usize = 10;
    /// Fraction de la plage.
    pub const LOOP_START: usize = 11;
    /// Fraction de la plage.
    pub const LOOP_END: usize = 12;
    /// `500 v^2` ms.
    pub const XFADE: usize = 13;
    pub const COUNT: usize = 14;
}

/// Le rang d'un reglage `gi` ([`g`]) de la couche `layer` (0 A, 1 B, 2 C).
pub const fn layer_param(layer: usize, gi: usize) -> usize {
    match layer {
        0 => {
            if gi == g::LEVEL {
                p::A_LEVEL
            } else {
                gi
            }
        }
        1 => p::B_ON + 1 + gi,
        _ => p::C_ON + 1 + gi,
    }
}

/// Le rang d'un reglage de couche de la v0.3 : `83 + 14 * layer + k` ([`x`]).
pub const fn layer_x(layer: usize, k: usize) -> usize {
    p::LAYER_X + x::COUNT * layer + k
}

/// Le reglage qui allume la couche. Eteinte, elle ne s'entend plus mais
/// module encore celle d'avant (B vers A, C vers B : la FM se prend avant
/// le niveau).
pub const fn layer_on(layer: usize) -> usize {
    match layer {
        0 => p::A_ON,
        1 => p::B_ON,
        _ => p::C_ON,
    }
}

/// La couche et la place dans son bloc d'un reglage de generateur.
pub fn gen_of(i: usize) -> Option<(usize, usize)> {
    (0..LAYERS)
        .flat_map(|l| (0..g::COUNT).map(move |gi| (l, gi)))
        .find(|&(l, gi)| layer_param(l, gi) == i)
}

/// La couche et la place ([`x`]) d'un reglage de couche de la v0.3.
pub fn x_of(i: usize) -> Option<(usize, usize)> {
    let r = i.checked_sub(p::LAYER_X)?;
    (r < LAYERS * x::COUNT).then_some((r / x::COUNT, r % x::COUNT))
}

/// D'ou vient la FM d'une couche : la couche `l` (elle-meme comprise), ou un
/// bruit blanc.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FmFrom {
    Layer(usize),
    Noise,
}

impl FmFrom {
    pub const ALL: [FmFrom; 4] = [
        FmFrom::Layer(0),
        FmFrom::Layer(1),
        FmFrom::Layer(2),
        FmFrom::Noise,
    ];
    pub fn of(v: f64) -> FmFrom {
        FmFrom::ALL[bin(v, 4)]
    }
    /// La couche `l` se module-t-elle elle-meme ?
    pub fn own(self, l: usize) -> bool {
        self == FmFrom::Layer(l)
    }
}

/// Comment la FM d'une couche agit. La PROFONDEUR de chaque sorte, au bout de
/// la course du bouton : [`fm_depth`] ; ce qu'elle fait a une source de -1 a
/// 1 : [`fm_phase`], [`fm_rate`], [`fm_mix`] (le moteur passe par elles).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FmType {
    /// La phase (la FM d'un DX7, celle d'avant) : la hauteur ne bouge pas.
    /// La lecture avance de `profondeur x source` tours (1,5 v^2 ; 0,3 v^2
    /// pour une couche sur elle-meme).
    Phase,
    /// La frequence, en lineaire, a travers zero : la vitesse est `1 +
    /// profondeur x source` fois celle de la note (8 v^2 ; 1 v^2 sur
    /// elle-meme). Au-dela de 1 la lecture repart en arriere. La moyenne de
    /// la source s'enleve : la hauteur reste au centre.
    Linear,
    /// La frequence, en octaves (une FM de modulaire) : la vitesse est `2 ^
    /// (profondeur x source)` (3 v^2 octaves ; 1 v^2 sur elle-meme). La
    /// hauteur monte avec la profondeur, comme sur un modulaire.
    Expo,
    /// L'anneau : le son multiplie par la source, en fondu lineaire (v = 1 :
    /// le produit seul).
    Ring,
    /// L'amplitude : le son garde sa hauteur, la source l'ouvre (1) et le
    /// ferme (-1) ; v = 1 : jusqu'au silence.
    Am,
}

impl FmType {
    pub const ALL: [FmType; 5] = [
        FmType::Phase,
        FmType::Linear,
        FmType::Expo,
        FmType::Ring,
        FmType::Am,
    ];
    pub fn of(v: f64) -> FmType {
        FmType::ALL[bin(v, 5)]
    }
    /// Le prefixe court du bouton (« FM B », « RM C », « AM A »).
    pub fn short(self) -> &'static str {
        match self {
            FmType::Phase | FmType::Linear | FmType::Expo => "FM",
            FmType::Ring => "RM",
            FmType::Am => "AM",
        }
    }
    /// Agit-elle sur la hauteur ou la phase (sinon sur l'amplitude) ?
    pub fn bends(self) -> bool {
        matches!(self, FmType::Phase | FmType::Linear | FmType::Expo)
    }
}

/// Le reglage « FM From » de la couche.
pub const fn fm_from(layer: usize) -> usize {
    p::FM_FROM + layer
}

/// Le reglage « FM Type » de la couche.
pub const fn fm_type(layer: usize) -> usize {
    p::FM_TYPE + layer
}

/// La couche d'un reglage de FM ([`fm_from`] ou [`fm_type`]).
pub fn fm_of(i: usize) -> Option<usize> {
    (p::FM_FROM..p::FM_TYPE + LAYERS)
        .contains(&i)
        .then(|| (i - p::FM_FROM) % LAYERS)
}

/// Les reglages de l'enveloppe d'ampli, dans l'ordre du panneau d'enveloppe
/// de la WorkStation : DLY, A, H, D, S, R, SYNC.
pub const AMP_ENV: [usize; 7] = [
    p::AMP_DELAY,
    p::ATTACK,
    p::AMP_HOLD,
    p::DECAY,
    p::SUSTAIN,
    p::RELEASE,
    p::AMP_SYNC,
];

/// Les sorties, dans l'ordre : enveloppe, crete, voix.
pub const OUTPUTS: [usize; 3] = [p::ENV_OUT, p::PEAK_OUT, p::VOICES_OUT];

// ---------------------------------------------------------------------------
// Les listes.

pub const MODE_NAMES: [&str; 4] = ["OSC", "WAVETABLE", "SAMPLE", "GRANULAR"];
pub const TRIGGER_NAMES: [&str; 2] = ["Notes", "Drone"];
pub const GLIDE_MODE_NAMES: [&str; 2] = ["Legato", "Always"];
pub const PRIORITY_NAMES: [&str; 3] = ["Last", "Low", "High"];
pub const PHASE_NAMES: [&str; 3] = ["Random", "Reset", "Free"];
pub const DRONE_PITCH_NAMES: [&str; 2] = ["Fixed", "Keys"];
pub const GATE_SYNC_NAMES: [&str; 10] = [
    "Free", "1/32", "1/16T", "1/16", "1/8T", "1/8", "1/4T", "1/4", "1/2", "1 bar",
];
pub const ANTI_ALIAS_NAMES: [&str; 3] = ["Off", "On", "High"];
/// Les gammes, dans l'ordre du Sound Gen (`oscN_scale`).
pub const SCALE_NAMES: [&str; 17] = [
    "Off",
    "Chromatic",
    "Major",
    "Minor",
    "Dorian",
    "Phrygian",
    "Lydian",
    "Mixolydian",
    "Locrian",
    "Harmonic Minor",
    "Melodic Minor",
    "Major Pentatonic",
    "Minor Pentatonic",
    "Blues",
    "Whole Tone",
    "Fifths",
    "Octaves",
];
pub const ROOT_NAMES: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];
pub const AMP_SYNC_NAMES: [&str; 8] = [
    "Free", "1/32", "1/16", "1/8", "1/4", "1/2", "1 bar", "2 bars",
];
pub const FILTER_TYPE_NAMES: [&str; 6] = ["LP", "LP24", "BP", "HP", "Notch", "Off"];
/// Les cases de [`FmFrom`] et de [`FmType`].
pub const FM_FROM_NAMES: [&str; 4] = ["A", "B", "C", "Noise"];
pub const FM_TYPE_NAMES: [&str; 5] = ["Phase", "Linear", "Expo", "Ring", "AM"];
const ON_OFF: [&str; 2] = ["Off", "On"];

/// Le nom des cases d'un reglage a liste (`None` : pas une liste ; un
/// interrupteur n'en est pas une, voir [`is_toggle`]).
pub fn enum_names(i: usize) -> Option<&'static [&'static str]> {
    if gen_of(i).is_some_and(|(_, gi)| gi == g::MODE) {
        return Some(&MODE_NAMES);
    }
    if fm_of(i).is_some() {
        return Some(if i < p::FM_TYPE {
            &FM_FROM_NAMES
        } else {
            &FM_TYPE_NAMES
        });
    }
    Some(match i {
        p::TRIGGER => &TRIGGER_NAMES,
        p::GLIDE_MODE => &GLIDE_MODE_NAMES,
        p::PRIORITY => &PRIORITY_NAMES,
        p::PHASE => &PHASE_NAMES,
        p::DRONE_PITCH => &DRONE_PITCH_NAMES,
        p::GATE_SYNC => &GATE_SYNC_NAMES,
        p::ANTI_ALIAS => &ANTI_ALIAS_NAMES,
        p::SCALE => &SCALE_NAMES,
        p::SCALE_ROOT => &ROOT_NAMES,
        p::AMP_SYNC => &AMP_SYNC_NAMES,
        p::FILTER_TYPE => &FILTER_TYPE_NAMES,
        _ => return None,
    })
}

/// Le nombre de cases d'un reglage a liste : il se lit `floor(v * N)` et
/// s'ecrit `(i + 0.5) / N` ([`enum_value`]).
pub fn bins(i: usize) -> Option<usize> {
    enum_names(i).map(|n| n.len())
}

/// La case d'une valeur, pour un reglage a liste (`floor(v * N)`, bornee) ;
/// pour un interrupteur, 0 ou 1. `None` pour un autre reglage.
pub fn enum_index(i: usize, v: f64) -> Option<usize> {
    if is_toggle(i) {
        return Some(usize::from(v >= 0.5));
    }
    bins(i).map(|n| bin(v, n))
}

/// La valeur a ecrire pour choisir la case `k` : son centre `(k + 0.5) / N`
/// (un interrupteur : 0 ou 1).
pub fn enum_value(i: usize, k: usize) -> Option<f64> {
    if is_toggle(i) {
        return Some(if k > 0 { 1.0 } else { 0.0 });
    }
    bins(i).map(|n| (k.min(n - 1) as f64 + 0.5) / n as f64)
}

/// Un interrupteur : vrai a partir de 0,5.
pub fn is_toggle(i: usize) -> bool {
    if let Some((_, gi)) = gen_of(i) {
        return gi == g::LOOP;
    }
    if let Some((_, k)) = x_of(i) {
        return matches!(k, x::SNAP | x::FOLLOW | x::REVERSE);
    }
    matches!(
        i,
        p::A_ON | p::B_ON | p::C_ON | p::LEGATO | p::GATE | p::HOLD | p::AUTO_GAIN
    )
}

/// Le nombre de valeurs entieres d'un reglage arrondi (`round(v * (n - 1))`) :
/// Voices, Pitch, Poly, Bend Range, Drone Note, Base. La valeur `k` s'ecrit
/// `k / (n - 1)`.
pub fn steps(i: usize) -> Option<usize> {
    if let Some((_, gi)) = gen_of(i) {
        return match gi {
            g::VOICES => Some(MAX_UNISON),
            g::PITCH => Some(49),
            _ => None,
        };
    }
    if let Some((_, k)) = x_of(i) {
        return (k == x::BASE).then_some(128);
    }
    match i {
        p::POLY => Some(MAX_VOICES),
        p::BEND_RANGE => Some(25),
        p::DRONE_NOTE => Some(128),
        _ => None,
    }
}

/// La boite aux lettres d'un son (« Sample », « Sample B », « Sample C »).
pub fn is_mailbox(i: usize) -> bool {
    mailbox::layer_of(i).is_some()
}

/// Une sortie du plugin (125..127) : lecture seule, jamais enregistree,
/// tiree au sort ni fondue.
pub fn is_output(i: usize) -> bool {
    (p::ENV_OUT..=p::VOICES_OUT).contains(&i)
}

/// Un geste (HOLD) : ni automatise, ni enregistre, ni tire au sort ; la
/// WorkStation l'ecrit pendant qu'on tient le bouton.
pub fn is_gesture(i: usize) -> bool {
    i == p::HOLD
}

/// Ce que l'etat garde du SON : tout sauf les boites aux lettres (les
/// chemins voyagent a part), les sorties, les gestes et la modulation
/// interne (128..160 : le plugin range lui-meme sa table et ses profondeurs,
/// le module les refait du plan).
pub fn is_saved(i: usize) -> bool {
    i < N_PARAMS && !is_mailbox(i) && !is_output(i) && !is_gesture(i) && !modu::owns(i)
}

/// Un reglage de l'utilisateur : montre, enregistre, tire au sort (ROLL),
/// fondu (morph) et garde dans les instantanes. Tout [`is_saved`] sauf
/// « Pitch Mod », piste d'atterrissage des modulations de hauteur, qu'on ne
/// tire jamais au sort.
pub fn is_user(i: usize) -> bool {
    is_saved(i) && x_of(i).is_none_or(|(_, k)| k != x::PITCH_MOD)
}

/// Un reglage qu'un lien de modulation (REAPER) peut mener : tout
/// [`is_saved`], sauf l'allumage de A et les listes de la FM. Une modulation de PITCH se pose sur
/// [`link_target`]. Ceux que la modulation interne sait mener a
/// l'echantillon : [`modu::is_dst`].
pub fn is_modulable(i: usize) -> bool {
    is_saved(i) && i != p::A_ON && fm_of(i).is_none()
}

/// Ou atterrit une modulation posee sur ce reglage : PITCH (demi-tons
/// entiers, un escalier) se module par le PITCH MOD de sa couche (continu,
/// en demi-tons) ; tout autre reglage se module lui-meme.
pub fn link_target(i: usize) -> usize {
    match gen_of(i) {
        Some((l, g::PITCH)) => layer_x(l, x::PITCH_MOD),
        _ => i,
    }
}

// ---------------------------------------------------------------------------
// Les lois (0..1 vers l'unite du reglage).

/// La case de `v` parmi `n` (`floor(v * n)`, bornee).
pub(crate) fn bin(v: f64, n: usize) -> usize {
    ((v * n as f64).floor().max(0.0) as usize).min(n - 1)
}

pub fn unison_of(v: f64) -> usize {
    1 + ((v * (MAX_UNISON - 1) as f64).round() as usize).min(MAX_UNISON - 1)
}
pub fn pitch_st(v: f64) -> f64 {
    ((v - 0.5) * 48.0).round()
}
pub fn cutoff_hz(v: f64) -> f64 {
    20.0 * (1000.0f64).powf(v.clamp(0.0, 1.0))
}
/// 1 ms a 5 s, en courbe (attaque, chute, relachement).
pub fn time_s(v: f64) -> f64 {
    0.001 + 5.0 * v.clamp(0.0, 1.0).powi(3)
}
pub fn grain_ms(v: f64) -> f64 {
    10.0 + 390.0 * v.clamp(0.0, 1.0)
}
/// 0 a 2 s, en courbe (retard, maintien, glide) : `2 v^2`.
pub fn dh_s(v: f64) -> f64 {
    2.0 * v.clamp(0.0, 1.0).powi(2)
}
/// Le nombre de voix : `1 + round(15 v)`.
pub fn poly_of(v: f64) -> usize {
    1 + ((v.clamp(0.0, 1.0) * 15.0).round() as usize).min(MAX_VOICES - 1)
}
/// L'amplitude de la roue de hauteur, en demi-tons : `round(24 v)`.
pub fn bend_range_st(v: f64) -> f64 {
    (v.clamp(0.0, 1.0) * 24.0).round()
}
/// Une note MIDI : `round(127 v)`.
pub fn note_of(v: f64) -> u8 {
    (v.clamp(0.0, 1.0) * 127.0).round() as u8
}
/// La cadence de la porte libre : `0.1 * 200^v` Hz.
pub fn gate_hz(v: f64) -> f64 {
    0.1 * 200f64.powf(v.clamp(0.0, 1.0))
}
/// La part ouverte de la porte : `0.01 + 0.98 v`.
pub fn gate_duty(v: f64) -> f64 {
    0.01 + 0.98 * v.clamp(0.0, 1.0)
}
/// L'accord fin : `(2 v - 1) 100` cents.
pub fn fine_ct(v: f64) -> f64 {
    (2.0 * v.clamp(0.0, 1.0) - 1.0) * 100.0
}
/// La piste d'atterrissage de hauteur : `(2 v - 1) 48` demi-tons.
pub fn pitch_mod_st(v: f64) -> f64 {
    (2.0 * v.clamp(0.0, 1.0) - 1.0) * 48.0
}
/// Le fondu de boucle : `500 v^2` ms.
pub fn xfade_ms(v: f64) -> f64 {
    500.0 * v.clamp(0.0, 1.0).powi(2)
}
/// L'index de FM d'une couche aux reglages par defaut (Phase ; A par B, B par
/// C, C par elle-meme), en tours : `v^2 * 1.5` (C : `v^2 * 0.3`). Pour les
/// autres sources et les autres sortes : [`fm_depth`].
pub fn fm_turns(layer: usize, v: f64) -> f64 {
    fm_depth(FmType::Phase, layer == 2, v)
}

/// LA PROFONDEUR DE LA FM a la valeur `v` du bouton, dans l'unite de sa sorte
/// ([`FmType`]) : des tours (Phase), des fois la frequence de la couche
/// (Linear), des octaves (Expo), une part de 0 a 1 (Ring, AM). `own` : la
/// couche se module elle-meme ([`FmFrom::own`]) ; sa boucle s'emballe bien
/// plus tot, sa course est plus courte.
pub fn fm_depth(ty: FmType, own: bool, v: f64) -> f64 {
    let v = v.clamp(0.0, 1.0);
    match ty {
        FmType::Ring | FmType::Am => v,
        _ => v * v * fm_top(ty, own),
    }
}

/// La profondeur au bout de la course.
pub(crate) fn fm_top(ty: FmType, own: bool) -> f64 {
    match (ty, own) {
        (FmType::Phase, false) => 1.5,
        (FmType::Phase, true) => 0.3,
        (FmType::Linear, false) => 8.0,
        (FmType::Expo, false) => 3.0,
        _ => 1.0,
    }
}

/// La profondeur en clair, a cote du bouton : « 0.38 turns », « x2.0 »,
/// « 0.75 oct », « 50 % ».
pub fn fm_depth_text(ty: FmType, own: bool, v: f64) -> String {
    let d = fm_depth(ty, own, v);
    match ty {
        FmType::Phase => format!("{d:.2} turns"),
        FmType::Linear => format!("x{d:.1}"),
        FmType::Expo => format!("{d:.2} oct"),
        FmType::Ring | FmType::Am => format!("{:.0} %", d * 100.0),
    }
}

/// Le decalage de la lecture, en tours, sous une source `src` (-1 a 1) :
/// `profondeur x source` en Phase, 0 sinon.
pub fn fm_phase(ty: FmType, depth: f64, src: f64) -> f64 {
    if ty == FmType::Phase {
        depth * src
    } else {
        0.0
    }
}

/// La vitesse de la lecture sous une source `src` (-1 a 1), en fois celle de
/// la note : Linear `1 + profondeur x source` (negative : a l'envers ; la
/// moyenne de la source s'enleve d'abord), Expo `2 ^ (profondeur x source)`,
/// 1 sinon.
pub fn fm_rate(ty: FmType, depth: f64, src: f64) -> f64 {
    match ty {
        FmType::Linear => 1.0 + depth * src,
        FmType::Expo => dsp::exp2_fast(depth * src),
        _ => 1.0,
    }
}

/// Le son `x` de la couche sous une source `src` : Ring, le fondu vers
/// `x * src` ; AM, `x` ouvert entre `1 - profondeur` (source basse, -1) et 1
/// (source haute) ; `x` sinon. Le moteur ote en plus la composante continue
/// du produit : deux couches a l'unisson n'y laissent pas de pop.
pub fn fm_mix(ty: FmType, depth: f64, x: f64, src: f64) -> f64 {
    let (dry, wet, src) = fm_blend(ty, depth, src);
    x * dry + x * src * wet
}

/// Ring et AM sont le meme melange : la part du son seul, celle du produit,
/// et la source que le produit prend (l'AM la borne a -1..1 : un unisson qui
/// depasse n'ouvre pas plus que le son lui-meme).
#[inline]
pub(crate) fn fm_blend(ty: FmType, depth: f64, src: f64) -> (f64, f64, f64) {
    match ty {
        FmType::Ring => (1.0 - depth, depth, src),
        FmType::Am => (1.0 - 0.5 * depth, 0.5 * depth, src.clamp(-1.0, 1.0)),
        _ => (1.0, 0.0, src),
    }
}

/// L'ONDE SOUS SA FM, pour la dessiner : `out` couvre `cycles` tours de la
/// couche. `wave(ph)` est sa forme (ph de 0 a 1), `src(t)` sa source a `t`
/// tours de la couche (`t x rapport` pour une source d'une autre hauteur) ;
/// aucune (`None`) : elle se module elle-meme (la moyenne de ses deux
/// dernieres sorties, avant l'anneau et l'AM, comme le moteur).
pub fn fm_draw(
    ty: FmType,
    depth: f64,
    cycles: f64,
    wave: &dyn Fn(f64) -> f64,
    src: Option<&dyn Fn(f64) -> f64>,
    out: &mut [f64],
) {
    // Assez de pas par tour pour que la boucle d'une couche sur elle-meme
    // (deux echantillons) ressemble a celle du moteur a la note 60.
    let per = ((184.0 * cycles / out.len().max(1) as f64).ceil() as usize).max(1);
    let n = (out.len() * per).max(1);
    let dt = cycles / n as f64;
    let mean = match src {
        Some(f) if ty == FmType::Linear => (0..n).map(|i| f(i as f64 * dt)).sum::<f64>() / n as f64,
        _ => 0.0,
    };
    let (mut ph, mut fb, mut dc) = (0.0f64, [0.0f64; 2], 0.0);
    for i in 0..n {
        let s = match src {
            Some(f) => f(i as f64 * dt),
            None => 0.5 * (fb[0] + fb[1]),
        };
        let x = wave((ph + fm_phase(ty, depth, s)).rem_euclid(1.0));
        let y = fm_mix(ty, depth, x, s);
        fb = [x, fb[0]];
        if i % per == 0 {
            out[i / per] = y;
        }
        // Sur elle-meme : la moyenne se suit en chemin, sur un tour.
        dc += (s - dc) * (dt * 2.0).min(1.0);
        let m = if src.is_some() { mean } else { dc };
        ph = (ph + dt * fm_rate(ty, depth, s - m)).rem_euclid(1.0);
    }
}
/// Le suivi de velocite de la coupure, en octaves a velocite nulle :
/// `(2 v - 1) (vel - 1) 4`.
pub fn vel_cutoff_oct(v: f64, vel: f64) -> f64 {
    (2.0 * v.clamp(0.0, 1.0) - 1.0) * (vel - 1.0) * 4.0
}
/// Le nombre de divisions d'un etage d'enveloppe cale au tempo : la course
/// du bouton en seize pas (`max(lo, round(16 v))` ; `lo` vaut 1 pour
/// l'attaque, la chute et le relachement, 0 pour le retard et le maintien).
pub fn env_steps(v: f64, lo: usize) -> usize {
    ((v.clamp(0.0, 1.0) * 16.0).round() as usize).max(lo)
}
/// La duree d'une case de « Amp Sync » en noires (0 : libre) ; une mesure
/// fait `bar` noires.
pub fn amp_sync_beats(k: usize, bar: f64) -> f64 {
    match k {
        1 => 0.125,
        2 => 0.25,
        3 => 0.5,
        4 => 1.0,
        5 => 2.0,
        6 => bar,
        7 => 2.0 * bar,
        _ => 0.0,
    }
}
/// La duree d'une case de « Gate Sync » en noires (0 : libre).
pub fn gate_sync_beats(k: usize, bar: f64) -> f64 {
    match k {
        1 => 0.125,
        2 => 1.0 / 6.0,
        3 => 0.25,
        4 => 1.0 / 3.0,
        5 => 0.5,
        6 => 2.0 / 3.0,
        7 => 1.0,
        8 => 2.0,
        9 => bar,
        _ => 0.0,
    }
}

/// Le nom d'une note MIDI (60 = C4).
pub fn note_name(n: u8) -> String {
    format!("{}{}", ROOT_NAMES[n as usize % 12], n as i32 / 12 - 1)
}

fn ms_or_s(s: f64) -> String {
    if s < 0.9995 {
        format!("{:.0} ms", s * 1000.0)
    } else {
        format!("{s:.2} s")
    }
}

/// La valeur lisible d'un reglage (ce que REAPER montre). 0..55 disent ce
/// qu'ils disaient en v0.2.
pub fn param_text(i: usize, v: f64) -> String {
    let on_off = |v: f64| if v >= 0.5 { "On" } else { "Off" }.to_string();
    if let Some((_, gi)) = gen_of(i) {
        return match gi {
            g::MODE => Mode::of(v).name().to_string(),
            g::VOICES => format!("{}", unison_of(v)),
            g::PITCH => format!("{:+.0} st", pitch_st(v)),
            g::SIZE => format!("{:.0} ms", grain_ms(v)),
            g::LOOP => on_off(v),
            _ => format!("{:.0} %", v * 100.0),
        };
    }
    if let Some((_, k)) = x_of(i) {
        return match k {
            x::FINE => format!("{:+.0} ct", fine_ct(v)),
            x::PITCH_MOD => format!("{:+.2} st", pitch_mod_st(v)),
            x::PAN => {
                let b = ((2.0 * v - 1.0) * 100.0).round() as i32;
                match b {
                    0 => "C".to_string(),
                    b if b < 0 => format!("L{}", -b),
                    b => format!("R{b}"),
                }
            }
            x::SNAP | x::FOLLOW | x::REVERSE => on_off(v),
            x::BASE => note_name(note_of(v)),
            x::XFADE => format!("{:.0} ms", xfade_ms(v)),
            _ => format!("{:.0} %", v * 100.0),
        };
    }
    if let Some(names) = enum_names(i) {
        return names[bin(v, names.len())].to_string();
    }
    match i {
        p::CUTOFF => format!("{:.0} Hz", cutoff_hz(v)),
        p::ATTACK | p::DECAY | p::RELEASE => format!("{:.0} ms", time_s(v) * 1000.0),
        p::A_ON | p::B_ON | p::C_ON | p::LEGATO | p::GATE | p::HOLD | p::AUTO_GAIN => on_off(v),
        p::POLY => match poly_of(v) {
            1 => "Mono".to_string(),
            n => format!("{n}"),
        },
        p::GLIDE | p::AMP_DELAY | p::AMP_HOLD => {
            let s = dh_s(v);
            if s <= 0.0 {
                "Off".to_string()
            } else {
                ms_or_s(s)
            }
        }
        p::BEND_RANGE => format!("±{:.0} st", bend_range_st(v)),
        p::DRONE_NOTE => note_name(note_of(v)),
        p::GATE_RATE => format!("{:.2} Hz", gate_hz(v)),
        p::GATE_DUTY => format!("{:.0} %", gate_duty(v) * 100.0),
        p::KEY_TRACK => format!("{:.0} %", v * 100.0),
        p::VEL_CUTOFF => format!("{:+.0} %", (2.0 * v - 1.0) * 100.0),
        p::ENV_OUT => format!("{v:.2}"),
        p::PEAK_OUT => {
            if v <= 1e-5 {
                "-inf dB".to_string()
            } else {
                format!("{:.1} dB", 20.0 * v.log10())
            }
        }
        p::VOICES_OUT => format!("{}", (v * MAX_VOICES as f64).round() as usize),
        _ => format!("{:.0} %", v * 100.0),
    }
}

/// Le texte tape pour un reglage : un nom de case (« LP24 », « drone »,
/// « On »), sinon un nombre de 0 a 1.
pub fn param_parse(i: usize, text: &str) -> Option<f64> {
    let t = text.trim();
    if is_toggle(i) {
        for (k, n) in ON_OFF.iter().enumerate() {
            if t.eq_ignore_ascii_case(n) {
                return Some(k as f64);
            }
        }
    }
    if let Some(names) = enum_names(i)
        && let Some(k) = names.iter().position(|n| n.eq_ignore_ascii_case(t))
    {
        return enum_value(i, k);
    }
    t.parse::<f64>().ok().map(|v| v.clamp(0.0, 1.0))
}

/// Les defauts de chaque reglage, en tableau.
pub fn defaults() -> [f64; N_PARAMS] {
    std::array::from_fn(|i| PARAMS[i].1)
}

/// La boite aux lettres d'un son : le module ecrit le chemin du fichier dans
/// `slot_<n>.txt` puis donne au reglage « Sample » la valeur
/// [`mailbox::value_of`]`(n)` ; le plugin lit la boite sur son fil principal
/// et garde le chemin dans son etat (le projet rouvert le retrouve sans
/// boite). Le dossier temporaire : le plugin et le module vivent dans le meme
/// processus REAPER. Une boite qui dit [`mailbox::NONE`] retire le son de la
/// couche (Init) ; une boite vide ou absente ne change rien.
pub mod mailbox {
    use std::path::PathBuf;

    /// Le reglage « Sample » de la couche A (avant les couches : le dernier).
    pub const PARAM: usize = 22;
    pub const SLOTS: u32 = 4096;

    /// Le texte d'une boite qui retire le son de la couche (aucun chemin de
    /// Windows ne s'ecrit ainsi : `<` et `>` y sont interdits).
    pub const NONE: &str = "<none>";

    /// Ce qu'une boite demande : `Some("")` retirer le son, `Some(chemin)`
    /// le charger, `None` rien (une boite vide, illisible ou absente : un
    /// reglage tourne a la main ne vide jamais une couche).
    pub fn request(text: &str) -> Option<&str> {
        match text.trim() {
            "" => None,
            NONE => Some(""),
            p => Some(p),
        }
    }

    pub fn dir() -> PathBuf {
        std::env::temp_dir().join("cp_studio_source")
    }

    /// Le reglage « Sample » de chaque couche.
    pub const PARAMS: [usize; super::LAYERS] = [22, 39, 55];

    /// La couche dont ce reglage est la boite aux lettres.
    pub fn layer_of(i: usize) -> Option<usize> {
        PARAMS.iter().position(|&x| x == i)
    }

    pub fn path(n: u32) -> PathBuf {
        dir().join(format!("slot_{n}.txt"))
    }

    /// La boite designee par une valeur du reglage (0 : aucune).
    pub fn slot_of(v: f64) -> u32 {
        ((v.clamp(0.0, 1.0) * SLOTS as f64).round() as u32).min(SLOTS - 1)
    }

    pub fn value_of(n: u32) -> f64 {
        (n % SLOTS) as f64 / SLOTS as f64
    }

    /// La boite suivante, jamais 0 ni la courante.
    pub fn next(current: u32) -> u32 {
        let n = (current + 1) % SLOTS;
        if n == 0 { 1 } else { n }
    }

    #[cfg(test)]
    #[test]
    fn a_slot_survives_the_round_trip() {
        for n in [1, 2, 77, SLOTS - 1] {
            assert_eq!(slot_of(value_of(n)), n);
        }
        assert_eq!(next(SLOTS - 1), 1);
        assert_eq!(slot_of(0.0), 0);
    }

    #[cfg(test)]
    #[test]
    fn a_box_says_load_clear_or_nothing() {
        assert_eq!(request("C:\\s\\kick.wav\r\n"), Some("C:\\s\\kick.wav"));
        assert_eq!(request(NONE), Some(""));
        assert_eq!(request(&format!(" {NONE}\n")), Some(""));
        assert_eq!(request(""), None);
        assert_eq!(request("  \n"), None);
    }
}
