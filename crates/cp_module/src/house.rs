//! Les effets maison (CP_FC_*), gardes dans le depot depuis le 2026-12-19 :
//! ils n'existaient plus qu'en une copie, dans le dossier Effects de REAPER
//! (la perte du 20 novembre). Poses dans `Effects/CP FX Constellation/`
//! s'ils manquent, et mis a jour quand le fichier est une de NOS versions
//! intactes : un effet retouche dans REAPER n'est jamais ecrase. Une version
//! intacte se reconnait a son sceau (la derniere ligne, l'empreinte du
//! texte), ou, pour celles d'avant le sceau, a [`BEFORE_SEAL`].

/// Le son d'un effet donne a Scope : EQ 3 et la prise des pistes l'importent.
pub(crate) const SCOPE_INC: &str = "CP_FC_Scope.jsfx-inc";

/// Le texte de [`SCOPE_INC`] pour CE REAPER : avant 7.41 (la version ou la
/// place d'un effet est devenue fiable), EQ 3 ne se nomme pas. Il doit se
/// compiler quand meme.
pub(crate) fn scope_inc(r: &cp_sys::reaper::Reaper) -> String {
    let src = cp_fxc::key::SCOPE_TEXT;
    if r.app_version().is_some_and(|v| v >= (7, 41)) {
        src.to_string()
    } else {
        src.replace(cp_fxc::key::PLACEMENT, "-9")
    }
}

pub(crate) const HOUSE: [(&str, &str); 39] = [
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
        "CP_FC_Disperser.jsfx",
        include_str!("house_jsfx/CP_FC_Disperser.jsfx"),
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
        "CP_FC_Key.jsfx-inc",
        include_str!("house_jsfx/CP_FC_Key.jsfx-inc"),
    ),
    (
        "CP_FC_Ladder.jsfx",
        include_str!("house_jsfx/CP_FC_Ladder.jsfx"),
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
        "CP_FC_NonlinFilter.jsfx",
        include_str!("house_jsfx/CP_FC_NonlinFilter.jsfx"),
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
    (SCOPE_INC, include_str!("house_jsfx/CP_FC_Scope.jsfx-inc")),
    (
        "CP_FC_Shaper.jsfx",
        include_str!("house_jsfx/CP_FC_Shaper.jsfx"),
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

/// Les empreintes des versions posees avant le sceau (2026-12-19). Cette
/// liste ne grandit plus : ce qui s'ecrit depuis porte le sien.
const BEFORE_SEAL: [u64; 33] = [
    0x3a08_c263_347f_6743, // CP_FC_Bitcrusher.jsfx
    0x3044_8ee5_a350_a4d2, // CP_FC_Chorus.jsfx
    0xbe7d_2766_ebf4_fe2f, // CP_FC_Comb.jsfx
    0xa390_b4bd_25ea_6d8a, // CP_FC_Compressor.jsfx
    0x74b8_b2a6_7129_de6b, // CP_FC_Delay.jsfx
    0x727d_d7f3_85a1_5e61, // CP_FC_Distortion.jsfx
    0x56d0_139c_65c5_8f5b, // CP_FC_EQ3.jsfx
    0xe8b5_00cb_7004_3443, // CP_FC_Ensemble.jsfx
    0x5aab_333b_56e8_fbe1, // CP_FC_Filter.jsfx
    0x9903_9d61_997e_e542, // CP_FC_Flanger.jsfx
    0x7993_6b52_39c4_d4a7, // CP_FC_FreqShift.jsfx
    0x8805_3a87_5405_b556, // CP_FC_Gain.jsfx
    0x2570_e9c6_3754_0252, // CP_FC_Gate.jsfx
    0x4fd4_0751_7b06_9d08, // CP_FC_Granular.jsfx
    0xa40c_2f86_bd6f_62c5, // CP_FC_Haas.jsfx
    0xe7e4_fad4_9411_167f, // CP_FC_Limiter.jsfx
    0x4f91_3bb5_c98b_a706, // CP_FC_LoFi.jsfx
    0x355f_fc84_44c8_c079, // CP_FC_PhaseDist.jsfx
    0x2776_92ca_3a60_76dc, // CP_FC_Phaser.jsfx
    0x381a_615b_aa85_72a4, // CP_FC_Pitch.jsfx
    0xdbc7_a186_ca32_1293, // CP_FC_Resonator.jsfx
    0x5997_4a44_eaab_9a82, // CP_FC_Reverb.jsfx
    0x5ab8_2d70_5db9_392e, // CP_FC_Reverser.jsfx
    0xc90a_c5d0_aebb_08f0, // CP_FC_RingMod.jsfx
    0x2e06_3fc0_437b_2d12, // CP_FC_Slew.jsfx
    0x7c38_5635_deb1_8339, // CP_FC_Stereo.jsfx
    0xb209_92a3_fcbe_e1d0, // CP_FC_Stutter.jsfx
    0x8f2c_affa_7987_cfd3, // CP_FC_TapeStop.jsfx
    0xbec0_9610_36c0_bdbf, // CP_FC_TranceGate.jsfx
    0x7ffe_0de5_014b_1ef3, // CP_FC_Transient.jsfx
    0x85fc_a58e_872f_3ac2, // CP_FC_Tremolo.jsfx
    0xe86f_4cf0_1d0c_1508, // CP_FC_View.jsfx-inc
    0x474b_8ebb_49da_26a9, // CP_FC_Vowel.jsfx
];

const SEAL: &str = "// cp-studio ";
/// La ligne d'auteur : la changer n'est pas une retouche, et une mise a jour
/// garde celle du fichier.
const AUTHOR: &str = "author:";

/// L'empreinte d'un texte (FNV-1a), sans son sceau, sa ligne d'auteur ni la
/// facon de finir les lignes.
fn fingerprint(text: &str) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let kept = text
        .lines()
        .filter(|l| !l.starts_with(SEAL) && !l.starts_with(AUTHOR));
    for l in kept {
        for b in l.bytes().chain(std::iter::once(b'\n')) {
            h = (h ^ b as u64).wrapping_mul(0x0100_0000_01b3);
        }
    }
    h
}

/// Le texte pose : la ligne d'auteur du fichier remplace, puis le sceau.
fn sealed(src: &str, author: Option<&str>) -> String {
    let mut out = String::with_capacity(src.len() + 64);
    for l in src.lines() {
        out.push_str(author.filter(|_| l.starts_with(AUTHOR)).unwrap_or(l));
        out.push('\n');
    }
    out.push_str(&format!("{SEAL}{:016x}\n", fingerprint(src)));
    out
}

/// Ce que devient un fichier deja la.
#[derive(Debug, PartialEq)]
enum Fate {
    /// Il est a jour.
    Current,
    /// Une version a nous, intacte : le texte a ecrire.
    Update(String),
    /// Retouche a la main : il reste tel quel.
    Kept,
}

fn fate(old: &str, src: &str) -> Fate {
    let h = fingerprint(old);
    if h == fingerprint(src) {
        return Fate::Current;
    }
    let seal = old
        .lines()
        .rev()
        .find_map(|l| l.strip_prefix(SEAL))
        .and_then(|x| u64::from_str_radix(x.trim(), 16).ok());
    if seal == Some(h) || BEFORE_SEAL.contains(&h) {
        let author = old.lines().find(|l| l.starts_with(AUTHOR));
        Fate::Update(sealed(src, author))
    } else {
        Fate::Kept
    }
}

/// Pose les effets maison qui manquent et met a jour les notres (une fois par
/// session). Une instance qui joue garde son code jusqu'a ce que REAPER
/// recharge l'effet.
pub(crate) fn install(
    dir: &std::path::Path,
    host: &cp_sys::module::HostRef,
    r: &cp_sys::reaper::Reaper,
) {
    let dir = dir.join("CP FX Constellation");
    let scope = scope_inc(r);
    for (name, src) in &HOUSE {
        let src: &str = if *name == SCOPE_INC { &scope } else { src };
        let path = dir.join(name);
        let (text, what) = match std::fs::read(&path) {
            Ok(b) => match fate(&String::from_utf8_lossy(&b), src) {
                Fate::Current => continue,
                Fate::Kept => {
                    host.info(&format!(
                        "effet maison {name} : retouche ici, il reste tel quel"
                    ));
                    continue;
                }
                Fate::Update(t) => (t, "mis a jour"),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (sealed(src, None), "pose"),
            Err(e) => {
                host.error(&format!("effet maison {name} non lu ({e})"));
                continue;
            }
        };
        // Ecrit a cote puis renomme : jamais un effet a moitie ecrit.
        let tmp = dir.join(format!("{name}.tmp"));
        let done = std::fs::create_dir_all(&dir)
            .and_then(|()| std::fs::write(&tmp, text))
            .and_then(|()| std::fs::rename(&tmp, &path));
        match done {
            Ok(()) => host.info(&format!("effet maison {name} {what} dans Effects")),
            Err(e) => host.error(&format!("effet maison {name} non ecrit ({e})")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_untouched_effect_is_updated_and_an_edited_one_is_kept() {
        let v1 = "desc: Un effet\nauthor: CP Studio\nslider1:a=0<0,1>A\n@sample\nspl0 *= 1;\n";
        let v2 = "desc: Un effet\nauthor: CP Studio\nslider1:a=0<0,1>A\n@sample\nspl0 *= 2;";
        let put = sealed(v1, None);
        assert_eq!(fate(&put, v1), Fate::Current);
        assert_eq!(fate(&put, v2), Fate::Update(sealed(v2, None)));
        // Les fins de ligne de Windows et la ligne d'auteur ne sont pas des
        // retouches ; la ligne d'auteur reste.
        let here = put.replace("CP Studio", "quelqu'un").replace('\n', "\r\n");
        let Fate::Update(t) = fate(&here, v2) else {
            panic!("le fichier est le notre");
        };
        assert!(t.starts_with("desc: Un effet\nauthor: quelqu'un\nslider1"));
        assert_eq!(fate(&t, v2), Fate::Current);
        // Une retouche, avec ou sans le sceau : jamais ecrasee.
        assert_eq!(fate(&put.replace("*= 1", "*= 3"), v2), Fate::Kept);
        assert_eq!(fate(v1, v2), Fate::Kept);
    }

    #[test]
    fn every_house_effect_seals_itself() {
        for (n, src) in &HOUSE {
            assert_eq!(fate(&sealed(src, None), src), Fate::Current, "{n}");
            assert!(!src.lines().any(|l| l.starts_with(SEAL)), "{n}");
        }
    }
}
