//! Les effets maison (CP_FC_*), gardes dans le depot depuis le 2026-12-19 :
//! ils n'existaient plus qu'en une copie, dans le dossier Effects de REAPER
//! (la perte du 20 novembre). Poses dans `Effects/CP FX Constellation/`
//! seulement s'ils manquent : un effet retouche dans REAPER n'est jamais
//! ecrase.

pub(crate) const HOUSE: [(&str, &str); 33] = [
    (
        "CP_FC_Bitcrusher.jsfx",
        include_str!("house_jsfx/CP_FC_Bitcrusher.jsfx"),
    ),
    (
        "CP_FC_Chorus.jsfx",
        include_str!("house_jsfx/CP_FC_Chorus.jsfx"),
    ),
    (
        "CP_FC_Comb.jsfx",
        include_str!("house_jsfx/CP_FC_Comb.jsfx"),
    ),
    (
        "CP_FC_Compressor.jsfx",
        include_str!("house_jsfx/CP_FC_Compressor.jsfx"),
    ),
    (
        "CP_FC_Delay.jsfx",
        include_str!("house_jsfx/CP_FC_Delay.jsfx"),
    ),
    (
        "CP_FC_Distortion.jsfx",
        include_str!("house_jsfx/CP_FC_Distortion.jsfx"),
    ),
    ("CP_FC_EQ3.jsfx", include_str!("house_jsfx/CP_FC_EQ3.jsfx")),
    (
        "CP_FC_Ensemble.jsfx",
        include_str!("house_jsfx/CP_FC_Ensemble.jsfx"),
    ),
    (
        "CP_FC_Filter.jsfx",
        include_str!("house_jsfx/CP_FC_Filter.jsfx"),
    ),
    (
        "CP_FC_Flanger.jsfx",
        include_str!("house_jsfx/CP_FC_Flanger.jsfx"),
    ),
    (
        "CP_FC_FreqShift.jsfx",
        include_str!("house_jsfx/CP_FC_FreqShift.jsfx"),
    ),
    (
        "CP_FC_Gain.jsfx",
        include_str!("house_jsfx/CP_FC_Gain.jsfx"),
    ),
    (
        "CP_FC_Gate.jsfx",
        include_str!("house_jsfx/CP_FC_Gate.jsfx"),
    ),
    (
        "CP_FC_Granular.jsfx",
        include_str!("house_jsfx/CP_FC_Granular.jsfx"),
    ),
    (
        "CP_FC_Haas.jsfx",
        include_str!("house_jsfx/CP_FC_Haas.jsfx"),
    ),
    (
        "CP_FC_Limiter.jsfx",
        include_str!("house_jsfx/CP_FC_Limiter.jsfx"),
    ),
    (
        "CP_FC_LoFi.jsfx",
        include_str!("house_jsfx/CP_FC_LoFi.jsfx"),
    ),
    (
        "CP_FC_PhaseDist.jsfx",
        include_str!("house_jsfx/CP_FC_PhaseDist.jsfx"),
    ),
    (
        "CP_FC_Phaser.jsfx",
        include_str!("house_jsfx/CP_FC_Phaser.jsfx"),
    ),
    (
        "CP_FC_Pitch.jsfx",
        include_str!("house_jsfx/CP_FC_Pitch.jsfx"),
    ),
    (
        "CP_FC_Resonator.jsfx",
        include_str!("house_jsfx/CP_FC_Resonator.jsfx"),
    ),
    (
        "CP_FC_Reverb.jsfx",
        include_str!("house_jsfx/CP_FC_Reverb.jsfx"),
    ),
    (
        "CP_FC_Reverser.jsfx",
        include_str!("house_jsfx/CP_FC_Reverser.jsfx"),
    ),
    (
        "CP_FC_RingMod.jsfx",
        include_str!("house_jsfx/CP_FC_RingMod.jsfx"),
    ),
    (
        "CP_FC_Slew.jsfx",
        include_str!("house_jsfx/CP_FC_Slew.jsfx"),
    ),
    (
        "CP_FC_Stereo.jsfx",
        include_str!("house_jsfx/CP_FC_Stereo.jsfx"),
    ),
    (
        "CP_FC_Stutter.jsfx",
        include_str!("house_jsfx/CP_FC_Stutter.jsfx"),
    ),
    (
        "CP_FC_TapeStop.jsfx",
        include_str!("house_jsfx/CP_FC_TapeStop.jsfx"),
    ),
    (
        "CP_FC_TranceGate.jsfx",
        include_str!("house_jsfx/CP_FC_TranceGate.jsfx"),
    ),
    (
        "CP_FC_Transient.jsfx",
        include_str!("house_jsfx/CP_FC_Transient.jsfx"),
    ),
    (
        "CP_FC_Tremolo.jsfx",
        include_str!("house_jsfx/CP_FC_Tremolo.jsfx"),
    ),
    (
        "CP_FC_View.jsfx-inc",
        include_str!("house_jsfx/CP_FC_View.jsfx-inc"),
    ),
    (
        "CP_FC_Vowel.jsfx",
        include_str!("house_jsfx/CP_FC_Vowel.jsfx"),
    ),
];

/// Pose les effets maison qui manquent (une fois par session).
pub(crate) fn install(dir: &std::path::Path, host: &cp_sys::module::HostRef) {
    let dir = dir.join("CP FX Constellation");
    let missing: Vec<_> = HOUSE
        .iter()
        .filter(|(n, _)| !dir.join(n).exists())
        .collect();
    if missing.is_empty() {
        return;
    }
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    for (name, src) in missing {
        match std::fs::write(dir.join(name), src) {
            Ok(()) => host.info(&format!("effet maison {name} pose dans Effects")),
            Err(e) => host.error(&format!("effet maison {name} non pose ({e})")),
        }
    }
}
