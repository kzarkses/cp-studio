//! Nos effets : les 36 JSFX maison (`CP_FC_*.jsfx`, dans
//! `Effects/CP FX Constellation/`), rangés par famille. UNE table, que lisent
//! le menu rapide d'ajout d'effet, le navigateur d'effets et la WorkStation
//! (la maquette `FxPopup.dc.html`).
//!
//! Leur nom de REAPER est « JS: CP - <Nom> (FX Constellation) » (la ligne
//! `desc:` du fichier). A l'ecran, jamais « CP » : seulement « <Nom> ».

/// Une famille de nos effets (l'ordre de la maquette).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Family {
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

impl Family {
    pub const ALL: [Family; 9] = [
        Family::Dynamics,
        Family::FilterEq,
        Family::Modulation,
        Family::DelayReverb,
        Family::Distortion,
        Family::Pitch,
        Family::Rhythm,
        Family::Stereo,
        Family::Texture,
    ];

    /// Ce que l'ecran montre.
    pub fn label(self) -> &'static str {
        match self {
            Family::Dynamics => "Dynamics",
            Family::FilterEq => "Filter & EQ",
            Family::Modulation => "Modulation",
            Family::DelayReverb => "Delay & Reverb",
            Family::Distortion => "Distortion & Lo-fi",
            Family::Pitch => "Pitch & Frequency",
            Family::Rhythm => "Rhythm & Glitch",
            Family::Stereo => "Stereo & Utility",
            Family::Texture => "Texture",
        }
    }

    /// Son rang dans [`Family::ALL`].
    pub fn index(self) -> usize {
        self as usize
    }
}

/// Un de nos effets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HouseFx {
    /// Le fichier, sans `.jsfx` : « CP_FC_Compressor ».
    pub file: &'static str,
    /// Le nom montre : « Compressor » (sa ligne `desc:` sans « CP - » ni
    /// « (FX Constellation) »).
    pub name: &'static str,
    pub family: Family,
}

const fn fx(file: &'static str, name: &'static str, family: Family) -> HouseFx {
    HouseFx { file, name, family }
}

/// Le dossier de nos effets sous `Effects`.
pub const DIR: &str = "CP FX Constellation";

/// Nos 36 effets, famille par famille (l'ordre de la maquette).
pub const HOUSE: [HouseFx; 36] = [
    fx("CP_FC_Compressor", "Compressor", Family::Dynamics),
    fx("CP_FC_Gate", "Gate", Family::Dynamics),
    fx("CP_FC_Limiter", "Limiter", Family::Dynamics),
    fx("CP_FC_Transient", "Transient Shaper", Family::Dynamics),
    fx("CP_FC_Filter", "Filter", Family::FilterEq),
    fx("CP_FC_EQ3", "3-Band EQ", Family::FilterEq),
    fx("CP_FC_Ladder", "Ladder", Family::FilterEq),
    fx("CP_FC_NonlinFilter", "Nonlinear Filter", Family::FilterEq),
    fx("CP_FC_Chorus", "Chorus", Family::Modulation),
    fx("CP_FC_Ensemble", "Ensemble", Family::Modulation),
    fx("CP_FC_Flanger", "Flanger", Family::Modulation),
    fx("CP_FC_Phaser", "Phaser", Family::Modulation),
    fx("CP_FC_Tremolo", "Tremolo", Family::Modulation),
    fx("CP_FC_Delay", "Delay", Family::DelayReverb),
    fx("CP_FC_Reverb", "Reverb", Family::DelayReverb),
    fx("CP_FC_Bitcrusher", "Bitcrusher", Family::Distortion),
    fx("CP_FC_Distortion", "Distortion", Family::Distortion),
    fx("CP_FC_LoFi", "Lo-Fi", Family::Distortion),
    fx("CP_FC_PhaseDist", "Phase Distortion", Family::Distortion),
    fx("CP_FC_Shaper", "Shaper", Family::Distortion),
    fx("CP_FC_Slew", "Slew Limiter", Family::Distortion),
    fx("CP_FC_FreqShift", "Frequency Shifter", Family::Pitch),
    fx("CP_FC_Pitch", "Pitch Shifter", Family::Pitch),
    fx("CP_FC_RingMod", "Ring Mod", Family::Pitch),
    fx("CP_FC_Reverser", "Reverser", Family::Rhythm),
    fx("CP_FC_Stutter", "Stutter", Family::Rhythm),
    fx("CP_FC_TapeStop", "Tape Stop", Family::Rhythm),
    fx("CP_FC_TranceGate", "Trance Gate", Family::Rhythm),
    fx("CP_FC_Gain", "Gain", Family::Stereo),
    fx("CP_FC_Haas", "Haas", Family::Stereo),
    fx("CP_FC_Stereo", "Stereo", Family::Stereo),
    fx("CP_FC_Comb", "Comb Filter", Family::Texture),
    fx("CP_FC_Disperser", "Disperser", Family::Texture),
    fx("CP_FC_Granular", "Granular", Family::Texture),
    fx("CP_FC_Resonator", "Resonator", Family::Texture),
    fx("CP_FC_Vowel", "Vowel", Family::Texture),
];

const PREFIX: &str = "cp - ";
const SUFFIX: &str = "(fx constellation)";

impl HouseFx {
    /// Sa ligne `desc:` : « CP - Compressor (FX Constellation) ».
    pub fn desc(&self) -> String {
        format!("CP - {} (FX Constellation)", self.name)
    }

    /// Le nom qui le pose sur une piste, meme si REAPER ne l'a pas encore
    /// vu dans sa liste : « JS:CP FX Constellation/CP_FC_Compressor.jsfx ».
    pub fn add_name(&self) -> String {
        format!("JS:{DIR}/{}.jsfx", self.file)
    }
}

/// Le rang dans [`HOUSE`] d'un de nos effets, quel que soit le nom donne :
/// celui de REAPER (« JS: CP - Compressor (FX Constellation) »), sa ligne
/// `desc:`, son fichier (« CP FX Constellation/CP_FC_Compressor.jsfx »), le
/// nom de pose ([`HouseFx::add_name`]). Aucun : ce n'est pas un des notres.
pub fn find(name: &str) -> Option<usize> {
    let l = name.trim().to_lowercase().replace('\\', "/");
    // Par le fichier : « cp_fc_compressor » (avec ou sans dossier, .jsfx).
    if let Some(at) = l.find("cp_fc_") {
        let stem = &l[at..];
        let stem = stem.split(['.', ' ', '"']).next().unwrap_or(stem);
        if let Some(k) = HOUSE.iter().position(|h| h.file.eq_ignore_ascii_case(stem)) {
            return Some(k);
        }
    }
    // Par la ligne desc : « cp - compressor (fx constellation) ».
    let body = l.strip_prefix("js:").unwrap_or(&l).trim_start();
    let inner = body.strip_prefix(PREFIX)?.strip_suffix(SUFFIX)?.trim();
    HOUSE
        .iter()
        .position(|h| h.name.eq_ignore_ascii_case(inner))
}

/// Le nom montre d'un effet : le notre sans « CP - » ni
/// « (FX Constellation) », un autre tel quel.
pub fn shown(name: &str) -> &str {
    match find(name) {
        Some(k) => HOUSE[k].name,
        None => name,
    }
}
