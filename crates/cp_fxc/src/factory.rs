//! LES SONS D'USINE : des presets livres avec la WorkStation, dans le meme
//! format que ceux de l'utilisateur ([`crate::preset`]) et rappeles par le
//! meme chemin.
//!
//! - Ils ne sont pas des fichiers de l'utilisateur : rien ne les ecrit, ne les
//!   renomme ni ne les supprime. « Save » sous le meme nom fait un preset a
//!   lui, qui cache celui d'usine.
//! - Ils n'ont pas de sequenceur : en poser un garde celui de la piste
//!   ([`crate::chain::effect`], [`crate::chain::put_first`]) ; on essaie les
//!   sons sur sa propre boucle.
//! - Chacun vient d'une recette lisible, `factory/<nom>.txt`, montee dans un
//!   REAPER a part puis capturee (`cp_module::fxc_usine`). Changer un son,
//!   c'est changer sa recette et refaire son `.fxc`.

/// (Le nom montre, le preset), dans l'ordre du menu : les basses, les voix
/// de tete, les claviers, les nappes, les matieres.
const SOUNDS: [(&str, &str); 10] = [
    ("808", include_str!("factory/808.fxc")),
    ("Reese", include_str!("factory/reese.fxc")),
    ("Acid", include_str!("factory/acid.fxc")),
    ("Supersaw", include_str!("factory/supersaw.fxc")),
    ("Pluck", include_str!("factory/pluck.fxc")),
    ("E-Piano", include_str!("factory/e-piano.fxc")),
    ("Warm Pad", include_str!("factory/warm-pad.fxc")),
    ("Drift Pad", include_str!("factory/drift-pad.fxc")),
    ("Drone", include_str!("factory/drone.fxc")),
    ("Dust", include_str!("factory/dust.fxc")),
];

/// Leurs noms, dans l'ordre du menu.
pub fn names() -> impl Iterator<Item = &'static str> {
    SOUNDS.iter().map(|s| s.0)
}

/// Le preset d'usine de ce nom (la casse ne compte pas : Windows non plus,
/// pour les fichiers de l'utilisateur).
pub fn text(name: &str) -> Option<&'static str> {
    SOUNDS
        .iter()
        .find(|s| s.0.eq_ignore_ascii_case(name.trim()))
        .map(|s| s.1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chain::fx_ids;
    use crate::model::split_pkey;

    /// Chaque son se relit, se joue (CP Source), se tourne : le pad mene
    /// quelque chose dans ses deux sens, quatre macros nommees menent
    /// chacune au moins un reglage, chaque reglage mene est celui d'un effet
    /// de sa chaine.
    #[test]
    fn every_factory_sound_is_a_playable_instrument() {
        for (name, text) in SOUNDS {
            let p = crate::preset::decode(text).unwrap_or_else(|| panic!("{name}"));
            let chain = p.chain.clone().unwrap_or_default();
            assert!(chain.iter().any(|l| l.contains("CP Source")), "{name}");
            assert!(
                !chain.iter().any(|l| l.contains("Sequencer")),
                "{name} : le sequenceur est celui de la piste"
            );
            let t = crate::store::decode(p.state.as_deref().unwrap_or("")).expect(name);
            let ids = fx_ids(&chain);
            for (k, ps) in t.params.iter().filter(|(_, ps)| ps.sel) {
                let (g, _) = split_pkey(k).expect(name);
                assert!(ids.iter().any(|i| i == g), "{name} : {k} sans effet");
                assert!(ps.led(), "{name} : {k} suivi, mais par rien");
            }
            let led = |f: &dyn Fn(&crate::model::PState) -> bool| t.params.values().any(f);
            assert!(led(&|s| s.srcs.is_empty() && s.x), "{name} : pad X");
            assert!(led(&|s| s.srcs.is_empty() && s.y), "{name} : pad Y");
            let named = (0..8).filter(|&m| !p.macro_names[m].is_empty());
            for m in named.clone() {
                let slot = 211 + m as i32;
                assert!(p.macros[m] == 0.0, "{name} : macro {m} au repos");
                assert!(
                    led(&|s| s
                        .srcs
                        .iter()
                        .any(|x| x.slot == slot || x.dmods.iter().any(|d| d.slot == slot))),
                    "{name} : macro {m} sans effet"
                );
            }
            assert!(named.count() >= 4, "{name} : quatre macros");
        }
    }

    /// Ses formes portent leur nom et leur dessin, et rien du poste qui les a
    /// faites : ni chemin, ni fichier.
    #[test]
    fn every_factory_sound_carries_its_shapes_and_nothing_private() {
        for (name, text) in SOUNDS {
            let p = crate::preset::decode(text).expect(name);
            let own = p.exts.get(crate::mods::TRACK_KEY).expect(name);
            let own = crate::mods::TrackMods::from_text(own);
            assert!(own.shape_count() >= 1, "{name}");
            for m in own.list.iter().filter(|m| m.shape.is_some()) {
                assert!(!m.name.starts_with("Shape "), "{name} : {}", m.name);
            }
            let low = text.to_lowercase();
            for bad in [":\\", "users", "appdata", ".wav"] {
                assert!(!low.contains(bad), "{name} : {bad}");
            }
        }
    }

    #[test]
    fn a_name_is_found_whatever_its_case() {
        assert_eq!(names().count(), SOUNDS.len());
        assert!(text("warm pad").is_some());
        assert!(text("Nothing").is_none());
    }
}
