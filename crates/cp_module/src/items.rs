//! Les icones de CP Transport : une liste d'actions, rangee dans
//! `<ressources REAPER>/CP_Studio/transport_items.txt`, une par ligne :
//! `identifiant<TAB>icone`. L'identifiant est celui que REAPER garde stable
//! (« _RS... » pour un script, « _CPSTUDIO_... » pour les notres, un numero
//! pour une action native). L'icone : `png:<fichier>` (cherche dans le theme
//! courant, puis dans `Data/toolbar_icons`, comme REAPER le fait pour ses
//! barres d'outils), `lucide:<Nom>`, ou rien (des initiales).
//!
//! Les modules de CP Studio n'y sont plus (2026-11-29) : ils ont chacun leur
//! icone a droite du transport, qui dit ou vit leur vue. Ceux qu'on y avait
//! poses s'en retirent UNE fois.
//!
//! Sa barre du TCP vient de `reaper-menu.ini`, section `[Main toolbar]`
//! ([`main_toolbar`]) : le transport la suit, elle n'est pas recopiee.

use std::collections::HashMap;

use cp_ui::Icon;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemCfg {
    pub id: String,
    pub icon: String,
}

/// Les outils de CP Studio a poser dans la barre : (action, icone, icone de
/// secours si le theme et `Data/toolbar_icons` n'ont pas la premiere). Les
/// icones natives d'abord : elles ont la finesse et les couleurs du theme.
pub const TOOLS: [(&str, &str, &str); 8] = [
    (
        "_CPSTUDIO_GUITARTAB",
        "png:toolbar_misc_guitar.png",
        "lucide:Guitar",
    ),
    ("_CPSTUDIO_EDITOR", "lucide:Piano", "lucide:Piano"),
    ("_CPSTUDIO_SESSION", "lucide:Grid", "lucide:Grid"),
    ("_CPSTUDIO_FXBROWSER", "lucide:Puzzle", "lucide:Puzzle"),
    ("_CPSTUDIO_FXCONSTELLATION", "lucide:Move", "lucide:Move"),
    ("_CPSTUDIO_SAMPLER", "lucide:Drum", "lucide:Drum"),
    ("_CPSTUDIO_HARMONY", "lucide:Palette", "lucide:Palette"),
    ("_CPSTUDIO_SCOPE", "lucide:AudioLines", "lucide:AudioLines"),
];

/// L'icone de secours d'un outil de CP Studio.
pub fn fallback(id: &str) -> Option<&'static str> {
    TOOLS.iter().find(|t| t.0 == id).map(|t| t.2)
}

/// Les outils poses avec leur ancienne icone par defaut (vectorielle)
/// prennent l'icone native. Rend vrai si la liste a change.
pub fn migrate(items: &mut [ItemCfg]) -> bool {
    let mut changed = false;
    for c in items.iter_mut() {
        if let Some(t) = TOOLS.iter().find(|t| t.0 == c.id) {
            if c.icon == t.2 {
                c.icon = t.1.to_string();
                changed = true;
            }
        }
    }
    changed
}

pub fn parse(text: &str) -> Vec<ItemCfg> {
    text.lines()
        .map(str::trim_end)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| {
            let mut it = l.splitn(2, '\t');
            ItemCfg {
                id: it.next().unwrap_or("").trim().to_string(),
                icon: it.next().unwrap_or("").trim().to_string(),
            }
        })
        .filter(|c| !c.id.is_empty())
        .collect()
}

pub fn serialize(items: &[ItemCfg]) -> String {
    let mut s = String::from("# CP Transport: one action per line (id<TAB>icon)\n");
    for c in items {
        s += &format!("{}\t{}\n", c.id, c.icon);
    }
    s
}

/// La marque « les modules ont quitte la liste », gardee avec les
/// deja-ajoutes.
const MODULES_RIGHT: &str = "modules_right";

/// Retire, UNE fois, les modules de CP Studio de la liste d'actions (ils ont
/// leur icone a droite). Rend vrai si la liste a change.
pub fn drop_module_tools(items: &mut Vec<ItemCfg>, seeded: &mut Vec<String>) -> bool {
    if seeded.iter().any(|s| s == MODULES_RIGHT) {
        return false;
    }
    seeded.push(MODULES_RIGHT.to_string());
    let n = items.len();
    items.retain(|c| !TOOLS.iter().any(|t| t.0 == c.id));
    items.len() != n
}

/// Un bouton de la barre principale de REAPER (`[Main toolbar]` de
/// reaper-menu.ini) : son action, son image si Cedric l'a changee, un
/// separateur avant lui.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolCfg {
    pub cmd: String,
    pub icon: Option<String>,
    pub sep: bool,
}

/// La barre principale de REAPER, dans son ordre (`item_N=<action> <nom>`,
/// `icon_N=<image>`, `-1` : un separateur).
pub fn main_toolbar(ini: &str) -> Vec<ToolCfg> {
    let mut inside = false;
    let mut items: Vec<(usize, String)> = Vec::new();
    let mut icons: HashMap<usize, String> = HashMap::new();
    for l in ini.lines() {
        let l = l.trim();
        if l.starts_with('[') {
            inside = l.eq_ignore_ascii_case("[Main toolbar]");
            continue;
        }
        if !inside {
            continue;
        }
        let Some((k, v)) = l.split_once('=') else {
            continue;
        };
        if let Some(n) = k.strip_prefix("item_").and_then(|n| n.parse().ok()) {
            let cmd = v.split_whitespace().next().unwrap_or("").to_string();
            items.push((n, cmd));
        } else if let Some(n) = k.strip_prefix("icon_").and_then(|n| n.parse().ok()) {
            icons.insert(n, v.trim().to_string());
        }
    }
    items.sort_by_key(|x| x.0);
    let mut out = Vec::new();
    let mut sep = false;
    for (n, cmd) in items {
        if cmd == "-1" {
            sep = !out.is_empty();
            continue;
        }
        if cmd.is_empty() {
            continue;
        }
        out.push(ToolCfg {
            cmd,
            icon: icons.get(&n).cloned(),
            sep,
        });
        sep = false;
    }
    out
}

/// L'image que REAPER donne d'office a une action de sa barre (le theme la
/// porte en `<nom>`, `<nom>_on`, `<nom>_off`).
pub fn tool_base(cmd: i32) -> Option<&'static str> {
    Some(match cmd {
        40364 => "toolbar_metro",
        40041 => "toolbar_xfade",
        1156 => "toolbar_group",
        1162 => "toolbar_ripple",
        40070 => "toolbar_envitem",
        40145 => "toolbar_grid",
        1157 => "toolbar_snap",
        1135 => "toolbar_lock",
        42616 => "toolbar_marquee_cursor_selection",
        42618 => "toolbar_razor",
        _ => return None,
    })
}

/// Une division de grille : sa note (1 = la ronde... 128) et sa forme.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GridKind {
    Straight,
    Triplet,
    Dotted,
}

pub const GRID_NOTES: [u32; 8] = [1, 2, 4, 8, 16, 32, 64, 128];

/// La division de REAPER (en rondes : 0.0625 = la double croche) en note et
/// forme ; `None` : une valeur libre.
pub fn grid_parts(div: f64) -> Option<(u32, GridKind)> {
    for n in GRID_NOTES {
        let base = 1.0 / n as f64;
        for (k, f) in [
            (GridKind::Straight, 1.0),
            (GridKind::Triplet, 2.0 / 3.0),
            (GridKind::Dotted, 1.5),
        ] {
            if (div - base * f).abs() < 1e-6 * base.max(1e-3) + 1e-9 {
                return Some((n, k));
            }
        }
    }
    None
}

/// La division en rondes d'une note et d'une forme.
pub fn grid_div(n: u32, k: GridKind) -> f64 {
    let base = 1.0 / n.max(1) as f64;
    match k {
        GridKind::Straight => base,
        GridKind::Triplet => base * 2.0 / 3.0,
        GridKind::Dotted => base * 1.5,
    }
}

/// « 1/16 », « 1/8T », « 1/4. », ou la valeur libre (« 0.150 »).
pub fn grid_label(div: f64) -> String {
    match grid_parts(div) {
        Some((n, GridKind::Straight)) => format!("1/{n}"),
        Some((n, GridKind::Triplet)) => format!("1/{n}T"),
        Some((n, GridKind::Dotted)) => format!("1/{n}."),
        None => format!("{div:.3}"),
    }
}

/// Les scripts connus de REAPER (reaper-kb.ini, lignes « SCR ») : leur
/// identifiant (sans « _ ») et leur chemin tel qu'ecrit (relatif au dossier
/// Scripts, ou absolu). Le chemin n'a de guillemets que s'il contient un
/// espace.
pub fn kb_scripts(kb: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for l in kb.lines() {
        let Some(rest) = l.strip_prefix("SCR ") else {
            continue;
        };
        // SCR <drapeaux> <section> <id> <nom> <chemin>
        let mut parts = rest.splitn(3, ' ');
        let (Some(_), Some(_), Some(tail)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        let Some((id, after)) = tail.split_once(' ') else {
            continue;
        };
        let after = after.trim_start();
        // Le nom : entre guillemets, ou un mot.
        let path = if let Some(stripped) = after.strip_prefix('"') {
            match stripped.find('"') {
                Some(e) => stripped[e + 1..].trim(),
                None => continue,
            }
        } else {
            match after.split_once(' ') {
                Some((_, p)) => p.trim(),
                None => continue,
            }
        };
        let path = path.trim_matches('"');
        if !path.is_empty() {
            out.insert(id.to_string(), path.to_string());
        }
    }
    out
}

pub fn lucide(name: &str) -> Option<Icon> {
    Some(match name {
        "Guitar" => Icon::Guitar,
        "Piano" => Icon::Piano,
        "Grid" => Icon::Grid,
        "Puzzle" => Icon::Puzzle,
        "Move" => Icon::Move,
        "Drum" => Icon::Drum,
        "Play" => Icon::Play,
        "Stop" => Icon::Stop,
        "Repeat" => Icon::Repeat,
        "Music" => Icon::Music,
        "AudioLines" => Icon::AudioLines,
        "Folder" => Icon::Folder,
        "FolderSearch" => Icon::FolderSearch,
        "Star" => Icon::Star,
        "Shuffle" => Icon::Shuffle,
        "Database" => Icon::Database,
        "List" => Icon::List,
        "House" => Icon::House,
        "Metronome" => Icon::Metronome,
        "Search" => Icon::Search,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_liste_se_relit() {
        let v = vec![
            ItemCfg {
                id: "_RSabc".into(),
                icon: "png:x y.png".into(),
            },
            ItemCfg {
                id: "40364".into(),
                icon: String::new(),
            },
        ];
        assert_eq!(parse(&serialize(&v)), v);
        assert!(parse("# rien\n\n").is_empty());
    }

    #[test]
    fn les_modules_quittent_la_liste_une_fois() {
        let mut items = vec![
            ItemCfg {
                id: "_RSabc".into(),
                icon: String::new(),
            },
            ItemCfg {
                id: "_CPSTUDIO_GUITARTAB".into(),
                icon: "png:toolbar_misc_guitar.png".into(),
            },
            ItemCfg {
                id: "_CPSTUDIO_SAMPLER".into(),
                icon: "lucide:Drum".into(),
            },
        ];
        let mut seeded = vec!["_CPSTUDIO_GUITARTAB".to_string()];
        assert!(drop_module_tools(&mut items, &mut seeded));
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "_RSabc");
        // Remis a la main ensuite : il reste.
        items.push(ItemCfg {
            id: "_CPSTUDIO_EDITOR".into(),
            icon: String::new(),
        });
        assert!(!drop_module_tools(&mut items, &mut seeded));
        assert_eq!(items.len(), 2);
    }

    #[test]
    fn la_barre_principale_de_reaper_se_lit() {
        let ini = "[Floating toolbar 1]\nitem_0=1 Autre\n[Main toolbar]\ndefault=7bb3\n\
                   icon_2=toolbar_Toggle_auto-crossfade_on_split_alt.png\nicon_13=toolbar_audio_waveform.png\n\
                   item_0=40364 Enable metronome\nitem_1=40041 Enable auto-crossfade\n\
                   item_2=40912 Options: Toggle crossfade on split\nitem_7=1157 Enable snapping\n\
                   item_9=-1\nitem_10=42616 Marquee selection\nitem_12=-1\nitem_13=42073 Peaks: Toggle spectral peaks\n\
                   tbf_4=1\n[Other]\nitem_0=5 x\n";
        let v = main_toolbar(ini);
        let cmds: Vec<&str> = v.iter().map(|c| c.cmd.as_str()).collect();
        assert_eq!(cmds, ["40364", "40041", "40912", "1157", "42616", "42073"]);
        assert_eq!(
            v[2].icon.as_deref(),
            Some("toolbar_Toggle_auto-crossfade_on_split_alt.png")
        );
        assert!(!v[3].sep && v[4].sep && v[5].sep);
        assert_eq!(v[5].icon.as_deref(), Some("toolbar_audio_waveform.png"));
    }

    #[test]
    fn la_division_de_la_grille_se_nomme() {
        assert_eq!(grid_label(0.0625), "1/16");
        assert_eq!(grid_label(0.25), "1/4");
        assert_eq!(grid_label(1.0), "1/1");
        assert_eq!(grid_label(1.0 / 24.0), "1/16T");
        assert_eq!(grid_label(0.375), "1/4.");
        assert_eq!(grid_label(0.15), "0.150");
        for n in GRID_NOTES {
            for k in [GridKind::Straight, GridKind::Triplet, GridKind::Dotted] {
                assert_eq!(grid_parts(grid_div(n, k)), Some((n, k)));
            }
        }
    }

    #[test]
    fn l_ancienne_icone_vectorielle_devient_native() {
        let mut v = vec![
            ItemCfg {
                id: "_CPSTUDIO_GUITARTAB".into(),
                icon: "lucide:Guitar".into(),
            },
            ItemCfg {
                id: "_RSabc".into(),
                icon: "lucide:Guitar".into(),
            },
        ];
        assert!(migrate(&mut v));
        assert_eq!(v[0].icon, "png:toolbar_misc_guitar.png");
        assert_eq!(v[1].icon, "lucide:Guitar"); // pas un outil : intact
        assert!(!migrate(&mut v));
        assert_eq!(fallback("_CPSTUDIO_GUITARTAB"), Some("lucide:Guitar"));
    }

    #[test]
    fn les_scripts_de_reaper_kb_avec_et_sans_guillemets() {
        let kb = "SCR 4 0 RSdbf6 \"Custom: BirdBird_Global Sampler.lua\" \"BirdBird ReaScript Testing/Global Sampler/BirdBird_Global Sampler.lua\"\n\
                  SCR 4 0 RS83 \"Custom: CP_ViewArrange.lua\" CP_Scripts/CP_Tools/CP_ViewArrange.lua\n\
                  KEY 1 65 0 0\n";
        let m = kb_scripts(kb);
        assert_eq!(
            m.get("RSdbf6").map(String::as_str),
            Some("BirdBird ReaScript Testing/Global Sampler/BirdBird_Global Sampler.lua")
        );
        assert_eq!(
            m.get("RS83").map(String::as_str),
            Some("CP_Scripts/CP_Tools/CP_ViewArrange.lua")
        );
        assert_eq!(m.len(), 2);
    }
}
