//! Les actions de l'ancienne suite (CP_Scripts, effacee le 20 novembre)
//! encore liees dans REAPER : leurs touches et le double-clic sur un item
//! menent a des scripts absents. Le module les reconnait quand REAPER les
//! lance (le crochet des actions voit tout) et fait le travail en CP Studio.
//! Rien ne change dans les reglages de Cedric : ses touches restent les
//! siennes, et un script revenu a sa place reprend la main.
//!
//! - `CP_Editor.lua` (double-clic sur un item) : l'editeur de CP Studio ;
//! - `CP_ViewFX.lua` (Tab) : FX Constellation ;
//! - `CP_MediaExplorer.lua` (Ctrl+Alt+X) : le navigateur ;
//! - `CP_DeleteUnderMouse.lua` (Z) : effacer ce qui est sous la souris ;
//! - `CP_ColorPicker.lua` (C) : le selecteur de couleur.

use std::path::Path;

use crate::App;

/// Ce que faisait un script de l'ancienne suite.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Legacy {
    Editor,
    ViewFx,
    Browser,
    DeleteUnderMouse,
    ColorPicker,
}

/// Le role d'un script d'apres son fichier (le nom seul, sans le dossier).
pub(crate) fn legacy_of(path: &str) -> Option<Legacy> {
    let name = path
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(path)
        .to_ascii_lowercase();
    Some(match name.as_str() {
        "cp_editor.lua" => Legacy::Editor,
        "cp_viewfx.lua" => Legacy::ViewFx,
        "cp_mediaexplorer.lua" => Legacy::Browser,
        "cp_deleteundermouse.lua" => Legacy::DeleteUnderMouse,
        "cp_colorpicker.lua" => Legacy::ColorPicker,
        _ => return None,
    })
}

/// Les scripts de l'ancienne suite connus de REAPER (`reaper-kb.ini`) dont
/// le fichier manque : (identifiant sans « _ », role). Un chemin relatif
/// part du dossier Scripts.
pub(crate) fn dead_scripts(kb: &str, scripts_dir: &Path) -> Vec<(String, Legacy)> {
    let mut out: Vec<(String, Legacy)> = crate::items::kb_scripts(kb)
        .into_iter()
        .filter_map(|(id, path)| {
            let l = legacy_of(&path)?;
            let p = Path::new(&path);
            let full = if p.is_absolute() {
                p.to_path_buf()
            } else {
                scripts_dir.join(p)
            };
            (!full.is_file()).then_some((id, l))
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

impl App {
    /// Les numeros d'action des scripts morts, lus une fois au chargement.
    pub(crate) fn legacy_scan(&mut self) {
        let r = self.r;
        let Some(res) = r.resource_path() else {
            return;
        };
        let kb = std::fs::read(res.join("reaper-kb.ini"))
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_default();
        let dead = dead_scripts(&kb, &res.join("Scripts"));
        self.legacy = dead
            .iter()
            .filter_map(|(id, l)| {
                let cmd = r.named_command(&format!("_{id}"));
                (cmd != 0).then_some((cmd, *l))
            })
            // Le selecteur de couleur n'est pas encore refait : REAPER garde
            // sa touche.
            .filter(|(_, l)| *l != Legacy::ColorPicker)
            // Le chargeur ne passe au module que les actions qu'il prend.
            .filter(|&(cmd, _)| self.host.steal_action(cmd, true))
            .collect();
        if !self.legacy.is_empty() {
            let names: Vec<String> = self.legacy.iter().map(|(_, l)| format!("{l:?}")).collect();
            self.host.info(&format!(
                "Actions de l'ancienne suite reprises par CP Studio : {}",
                names.join(", ")
            ));
        }
    }

    /// Le module s'en va : REAPER reprend ces actions (le suivant les
    /// reprendra).
    pub(crate) fn legacy_release(&mut self) {
        for (cmd, _) in std::mem::take(&mut self.legacy) {
            self.host.steal_action(cmd, false);
        }
    }

    /// Une action morte de l'ancienne suite : vrai si CP Studio l'a faite.
    pub(crate) fn legacy_action(&mut self, cmd: i32) -> bool {
        let Some(&(_, l)) = self.legacy.iter().find(|(c, _)| *c == cmd) else {
            return false;
        };
        match l {
            Legacy::Editor => self.ed_start(),
            Legacy::ViewFx => self.fxc_toggle(),
            Legacy::Browser => {
                if self.view.is_some() {
                    self.queue(crate::WinOp::Close);
                } else {
                    self.queue(crate::WinOp::Open);
                }
            }
            Legacy::DeleteUnderMouse => {
                let _ = self.r.delete_under_mouse();
            }
            Legacy::ColorPicker => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_scripts_morts_se_reconnaissent() {
        assert_eq!(
            legacy_of("CP_Scripts/CP_Editor/CP_Editor.lua"),
            Some(Legacy::Editor)
        );
        assert_eq!(
            legacy_of(r"C:\x\CP_Tools\CP_ViewFX.lua"),
            Some(Legacy::ViewFx)
        );
        assert_eq!(legacy_of("CP_ColorPicker_Settings.lua"), None);
        assert_eq!(legacy_of("nvk_FOLDER_ITEMS - Split.lua"), None);
        let kb = "SCR 260 0 RSabc \"Custom: CP_Editor.lua\" CP_Scripts/CP_Editor/CP_Editor.lua\n\
                  SCR 4 0 RSdef \"Custom: CP_ViewFX.lua\" CP_Scripts/CP_Tools/CP_ViewFX.lua\n\
                  SCR 4 0 RSzzz \"Custom: other.lua\" other.lua\n";
        let dir = std::env::temp_dir().join("cp_legacy_none");
        let d = dead_scripts(kb, &dir);
        assert_eq!(
            d,
            vec![
                ("RSabc".to_string(), Legacy::Editor),
                ("RSdef".to_string(), Legacy::ViewFx)
            ]
        );
    }
}
