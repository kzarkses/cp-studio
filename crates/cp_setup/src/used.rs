//! CE QUI SERT. Un dossier REAPER garde des milliers de scripts et d'effets
//! essayes un jour. Le paquet emporte la configuration, ce qui est a nous, et
//! les dependances REELLES du reste, suivies depuis ce qui s'en sert :
//!
//! - les scripts que des touches, des menus, des barres, des modificateurs de
//!   souris, des macros ou le demarrage lancent ; tout le depot de chacun (ses
//!   bibliotheques sont a cote) et ceux que ses fichiers nomment ;
//! - les fichiers de leurs paquets, d'apres le registre de ReaPack ;
//! - les effets JSFX que les modeles, les chaines et ces scripts posent, avec
//!   ce qu'ils importent.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::pack::{Root, Source};

/// Les dossiers de configuration : entiers.
const CONFIG: &[&str] = &[
    "automationitems",
    "chanmaps",
    "cp_studio",
    "cursors",
    "fxchains",
    "grooves",
    "keymaps",
    "langpack",
    "mediadb",
    "menusets",
    "midinotenames",
    "mousemaps",
    "osc",
    "projectbays",
    "projecttemplates",
    "reaimgui",
    "tracktemplates",
];
/// Dans ceux-la, ce qui se refait ou ne sert que de sauvegarde.
const SPARE: &[&str] = &[r"cp_studio\guitar tab\cache\", r"projecttemplates\backups\"];
/// Ce que `Data` garde toujours.
const DATA: &[&str] = &["cp_studio", "toolbar_icons", "track_icons", "grooves"];
/// Les extensions d'autres programmes ou d'autres materiels, et ce qui va avec.
const OTHER: &[&str] = &[
    "fx",
    // Le chargeur d'une bibliotheque de 45 Mo : aucun script lance ne s'en sert.
    "ultraschall_api.lua",
    "reaper_helgobox-x64.dll",
    "reaper_reawwise.dll",
    "reaper_js_reascriptapi32.dll",
    "reaper_csurf_us2400.dll",
    "reaper_kontrol.dll",
    "reakontrolconfig",
    "reaper_reasonusnative-x64.dll",
    "reasonus",
];
/// Les noms des choses a nous.
const OURS: &[&str] = &["cp ", "cp_", "cp-", "fx constellation"];
/// Au-dela, un dossier d'un depot ne voyage que s'il sert ou s'il est nomme.
const HEAVY: u64 = 8 << 20;
/// Au-dela, un script n'en est pas un.
const TEXT: u64 = 4 << 20;

/// Le contenu d'un fichier du PC, par son chemin relatif.
pub type Read<'a> = dyn Fn(&Source) -> Option<Vec<u8>> + 'a;

/// Ce qui est reste ici.
#[derive(Default)]
pub struct Left {
    /// Les chemins (normalises) des fichiers restes ici.
    pub paths: HashSet<String>,
    /// (dossier, octets, fichiers), le plus lourd d'abord.
    pub dirs: Vec<(String, u64, usize)>,
    pub scripts: usize,
}

fn norm(p: &str) -> String {
    let mut s = p.trim().replace('/', "\\").to_lowercase();
    while s.contains(r"\\") {
        s = s.replace(r"\\", r"\");
    }
    s
}

/// Les identifiants d'actions d'un texte : `RS` et 40 chiffres (un script),
/// `RS7d3c_` et 40 chiffres (un script d'une autre section, ici l'editeur
/// MIDI), ou 32 chiffres (une macro).
pub fn ids(s: &str) -> Vec<&str> {
    let b = s.as_bytes();
    let hex = |c: u8| c.is_ascii_digit() || (b'a'..=b'f').contains(&c);
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if !hex(b[i]) || (i > 0 && hex(b[i - 1])) {
            i += 1;
            continue;
        }
        let n = b[i..].iter().take_while(|&&c| hex(c)).count();
        let section = i >= 7
            && b[i - 1] == b'_'
            && b[i - 5..i - 1].iter().all(|&c| hex(c))
            && &b[i - 7..i - 5] == b"RS";
        if n >= 40 && section {
            out.push(&s[i - 7..i + n]);
        } else if n >= 40 && i >= 2 && &b[i - 2..i] == b"RS" {
            out.push(&s[i - 2..i + n]);
        } else if n == 32 {
            out.push(&s[i..i + n]);
        }
        i += n;
    }
    out
}

/// Les actions du reaper-kb.ini.
#[derive(Default)]
pub struct Actions {
    /// Un script : son identifiant, son chemin (relatif a `Scripts`).
    scripts: HashMap<String, String>,
    /// Une macro : son identifiant, ceux de ses actions.
    macros: HashMap<String, Vec<String>>,
    keys: Vec<String>,
}

/// Le chemin d'une ligne `SCR`, tel qu'ecrit.
fn script_path(l: &str) -> Option<(&str, &str)> {
    // SCR <drapeaux> <section> <id> "<nom>" <chemin>
    let mut w = l.strip_prefix("SCR ")?.splitn(4, ' ');
    let id = w.nth(2)?.trim_matches('"');
    let rest = w.next()?;
    let path = match rest.strip_prefix('"') {
        Some(r) => r.split_once("\" ")?.1,
        None => rest.split_once(' ')?.1,
    };
    Some((id, path.trim().trim_matches('"')))
}

impl Actions {
    pub fn parse(kb: &str) -> Actions {
        let mut a = Actions::default();
        for l in kb.lines() {
            if let Some((id, path)) = script_path(l) {
                a.scripts.insert(id.into(), norm(path));
            } else if l.starts_with("ACT ") {
                let all = ids(l);
                if let Some((id, rest)) = all.split_first() {
                    a.macros
                        .insert(id.to_string(), rest.iter().map(|s| s.to_string()).collect());
                }
            } else if l.starts_with("KEY ") {
                a.keys.extend(ids(l).into_iter().map(String::from));
            }
        }
        a
    }

    /// Les scripts que ces identifiants lancent, macros comprises.
    fn run<'a>(&'a self, from: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
        let mut todo: Vec<&str> = from.collect();
        let (mut seen, mut out) = (HashSet::new(), Vec::new());
        while let Some(id) = todo.pop() {
            if !seen.insert(id) {
                continue;
            }
            if let Some(m) = self.macros.get(id) {
                todo.extend(m.iter().map(String::as_str));
            }
            if let Some(p) = self.scripts.get(id) {
                out.push(p.as_str());
            }
        }
        out
    }
}

/// `kb` sans les scripts restes ici : `gone` le dit d'un chemin (relatif a
/// `Scripts`, normalise). Un script qui n'est PLUS sur ce PC garde sa ligne :
/// CP Studio reprend les actions de l'ancienne suite, dont il ne reste que
/// ces lignes et les touches qui les visent.
pub fn keys_without(kb: &str, gone: impl Fn(&str) -> bool) -> (String, usize) {
    let mut out = String::with_capacity(kb.len());
    let mut n = 0;
    for l in kb.split_inclusive('\n') {
        match script_path(l) {
            Some((_, p)) if gone(&norm(p)) => n += 1,
            _ => out.push_str(l),
        }
    }
    (out, n)
}

/// Ce qui suit `dir` et une barre dans `s` : le nom du dossier ou du fichier.
fn after(s: &str, dir: &str, out: &mut HashSet<String>) {
    for (i, _) in s.match_indices(dir) {
        let r = &s[i + dir.len()..];
        let n = r.trim_start_matches('\\');
        if n.len() == r.len() {
            continue;
        }
        let name: String = n
            .chars()
            .take_while(|c| !"\\\"'\r\n|<>*?".contains(*c))
            .collect();
        if !name.is_empty() {
            out.insert(name);
        }
    }
}

/// Les textes entre guillemets d'une ligne de programme.
fn quoted(s: &str, mut f: impl FnMut(&str)) {
    for l in s.lines() {
        for q in ['"', '\''] {
            for w in l.split(q).skip(1).step_by(2) {
                if (3..160).contains(&w.len()) {
                    f(w);
                }
            }
        }
    }
}

/// Les effets JSFX poses dans un projet, un modele ou une chaine.
fn placed(s: &str, mut f: impl FnMut(&str)) {
    for l in s.lines() {
        if let Some(r) = l.trim_start().strip_prefix("<JS ") {
            f(match r.strip_prefix('"') {
                Some(q) => q.split('"').next().unwrap_or(q),
                None => r.split(' ').next().unwrap_or(r),
            });
        }
    }
}

/// Ce qu'un JSFX prend dans d'autres fichiers.
fn imports(s: &str, mut f: impl FnMut(&str)) {
    for l in s.lines() {
        let l = l.trim();
        if let Some(r) = l.strip_prefix("import ") {
            f(r.trim());
        } else if let Some((_, r)) = l.strip_prefix("filename:").and_then(|r| r.split_once(',')) {
            f(r.trim());
        }
    }
}

fn is_script(p: &str) -> bool {
    [".lua", ".eel", ".py"].iter().any(|e| p.ends_with(e))
}

/// Le premier dossier de `p` sous `top` (`scripts\a\b.lua` -> `a`).
fn unit<'a>(p: &'a str, top: &str) -> Option<&'a str> {
    p.strip_prefix(top)?.split('\\').next()
}

/// Les lignes du registre de ReaPack : (paquet, fichier).
pub type Registry = Vec<(String, String)>;

/// Ne garde de `files` que ce qui sert. `stock` : les chemins (normalises) que
/// REAPER installe lui-meme. `packs` : le registre de ReaPack.
pub fn select(
    files: &mut Vec<Source>,
    stock: &HashSet<String>,
    packs: &Registry,
    read: &Read,
) -> Left {
    let paths: Vec<String> = files.iter().map(|f| norm(&f.path)).collect();
    let at: HashMap<&str, usize> = paths
        .iter()
        .enumerate()
        .map(|(i, p)| (p.as_str(), i))
        .collect();
    let text = |i: usize| -> Option<String> {
        let f = &files[i];
        (f.len <= TEXT)
            .then(|| read(f))
            .flatten()
            .map(|b| String::from_utf8_lossy(&b).into_owned())
    };
    let named = |p: &str| at.get(p).and_then(|&i| text(i)).unwrap_or_default();
    let ours = |n: &str| OURS.iter().any(|o| n.starts_with(o));

    // Le registre, dans les deux sens.
    let mut pack_of: HashMap<String, &str> = HashMap::new();
    let mut files_of: HashMap<&str, Vec<String>> = HashMap::new();
    for (e, p) in packs {
        let p = norm(p);
        files_of.entry(e).or_default().push(p.clone());
        pack_of.insert(p, e);
    }
    // Les dossiers d'effets que ReaPack connait : a d'autres.
    let foreign: HashSet<String> = pack_of
        .keys()
        .filter_map(|p| unit(p, r"effects\"))
        .map(String::from)
        .collect();

    // Le theme en service.
    let ini = named("reaper.ini");
    let theme = ini
        .lines()
        .find_map(|l| l.strip_prefix("lastthemefn5="))
        .map(|t| norm(t).rsplit('\\').next().unwrap_or_default().to_string())
        .unwrap_or_default();

    let mut keep = vec![false; files.len()];
    let mut effects: Vec<usize> = Vec::new();
    for (i, p) in paths.iter().enumerate() {
        let f = &files[i];
        if f.root != Root::App || stock.contains(p) || !p.contains('\\') {
            keep[i] = true;
            continue;
        }
        let (top, rest) = p.split_once('\\').unwrap_or((p, ""));
        let one = rest.split('\\').next().unwrap_or(rest);
        keep[i] = match top {
            "scripts" => ours(one) || !rest.contains('\\'),
            "effects" => {
                let mine = ours(one) || !foreign.contains(one);
                if mine {
                    effects.push(i);
                }
                mine
            }
            "colorthemes" => !theme.is_empty() && one.starts_with(theme.as_str()),
            "data" => DATA.contains(&one) || !rest.contains('\\') && !one.ends_with(".exe"),
            "userplugins" => !OTHER.contains(&one) && one.starts_with("reaper_"),
            "presets" => !one.starts_with("js-"),
            "reapack" => one == "registry.db",
            _ => CONFIG.contains(&top) && !SPARE.iter().any(|s| p.starts_with(s)),
        };
    }

    // Ce qui lance des scripts.
    let actions = Actions::parse(&named("reaper-kb.ini"));
    let mut from: Vec<String> = actions.keys.clone();
    from.extend(actions.macros.keys().cloned());
    for n in [
        "reaper-menu.ini",
        "reaper-mouse.ini",
        "reaper.ini",
        "reaper-screensets.ini",
        "reaper-extstate.ini",
        "s&m.ini",
        "s&m_cyclactions.ini",
        r"scripts\__startup.lua",
    ] {
        from.extend(ids(&named(n)).into_iter().map(String::from));
    }
    let state = norm(&named("reaper-extstate.ini"));

    // Le nom d'un effet, comme un script l'ecrit -> son fichier.
    let mut called: HashMap<String, usize> = HashMap::new();
    for l in named("reaper-jsfx.ini").lines() {
        let Some(r) = l.strip_prefix("NAME ") else {
            continue;
        };
        let (path, desc) = match r.strip_prefix('"') {
            Some(q) => q.split_once("\" ").unwrap_or((q, "")),
            None => r.split_once(' ').unwrap_or((r, "")),
        };
        if let Some(&i) = at.get(format!(r"effects\{}", norm(path)).as_str()) {
            let d = desc
                .trim()
                .trim_matches('"')
                .trim_start_matches("JS:")
                .trim();
            for n in [norm(path), norm(d)] {
                if n.len() > 3 {
                    called.entry(n).or_insert(i);
                }
            }
        }
    }

    // Les scripts, de proche en proche.
    let mut todo: Vec<String> = actions
        .run(from.iter().map(String::as_str))
        .into_iter()
        .map(|p| format!(r"scripts\{p}"))
        .collect();
    let (mut done, mut areas, mut units) = (HashSet::new(), HashSet::new(), HashSet::new());
    let mut names: BTreeMap<&str, HashSet<String>> = BTreeMap::new();
    // Les dossiers voisins, dans le meme depot, qu'un script nomme.
    let mut near: HashSet<String> = HashSet::new();
    while let Some(p) = todo.pop() {
        let Some(&i) = at.get(p.as_str()) else {
            continue;
        };
        if !done.insert(i) {
            continue;
        }
        keep[i] = true;
        if let Some(e) = pack_of.get(&p) {
            for q in &files_of[e] {
                if let Some(&k) = at.get(q.as_str()) {
                    keep[k] = true;
                    if q.starts_with(r"effects\") {
                        effects.push(k);
                    }
                }
            }
        }
        let s = text(i).unwrap_or_default();
        todo.extend(
            actions
                .run(ids(&s).into_iter())
                .into_iter()
                .map(|p| format!(r"scripts\{p}")),
        );
        // Son depot voyage ; ses voisins de dossier disent ce qu'ils nomment.
        let parts: Vec<&str> = p.split('\\').collect();
        if parts.len() > 2 {
            units.insert(parts[1].to_string());
        }
        let area = if parts.len() > 3 {
            format!(r"{}\{}\{}\", parts[0], parts[1], parts[2])
        } else {
            p.clone()
        };
        if !areas.insert(area.clone()) {
            continue;
        }
        for (k, q) in paths.iter().enumerate() {
            if !q.starts_with(area.as_str()) || !is_script(q) {
                continue;
            }
            let Some(s) = text(k) else { continue };
            let low = norm(&s);
            for d in ["scripts", "data", "tools", "userplugins"] {
                after(&low, d, names.entry(d).or_default());
            }
            let mut sides = HashSet::new();
            after(&low, "..", &mut sides);
            after(&low, parts[1], &mut sides);
            near.extend(sides.iter().map(|c| format!(r"scripts\{}\{c}\", parts[1])));
            quoted(&s, |w| {
                let w = norm(w.trim_start_matches("JS:"));
                if let Some(&e) = called.get(&w).filter(|_| w.len() > 5) {
                    effects.push(e);
                }
                // Une bibliotheque dont le chemin est dans les reglages.
                if let Some(k) = state.find(&format!("[{w}]")) {
                    let end = state[k + 1..]
                        .find("\n[")
                        .map_or(state.len(), |e| k + 1 + e);
                    after(
                        &state[k..end],
                        "scripts",
                        names.entry("scripts").or_default(),
                    );
                }
            });
        }
    }
    // Un depot entier, sauf ses dossiers lourds que rien n'appelle.
    let area = |p: &str| -> Option<String> {
        let v: Vec<&str> = p.splitn(4, '\\').collect();
        (v.len() == 4 && v[0] == "scripts").then(|| format!(r"{}\{}\{}\", v[0], v[1], v[2]))
    };
    let mut weight: HashMap<String, u64> = HashMap::new();
    for (p, f) in paths.iter().zip(files.iter()) {
        if let Some(a) = area(p) {
            *weight.entry(a).or_default() += f.len;
        }
    }
    let libs = names.remove("scripts").unwrap_or_default();
    let light = |p: &str| {
        area(p).is_none_or(|a| {
            weight.get(&a).is_none_or(|w| *w < HEAVY) || areas.contains(&a) || near.contains(&a)
        })
    };
    for (i, p) in paths.iter().enumerate() {
        let of = |top: &str| unit(p, top).map(String::from);
        keep[i] |= of(r"scripts\")
            .is_some_and(|u| libs.contains(&u) || units.contains(&u) && light(p))
            || ["data", "tools", "userplugins"].iter().any(|d| {
                names.get(d).is_some_and(|n| {
                    of(&format!(r"{d}\"))
                        .is_some_and(|u| n.contains(&u) && !OTHER.contains(&u.as_str()))
                })
            });
    }

    // Les effets que les modeles et les chaines posent, puis leurs imports.
    for (i, p) in paths.iter().enumerate() {
        let place = [r"projecttemplates\", r"tracktemplates\", r"fxchains\"]
            .iter()
            .any(|d| p.starts_with(d));
        if place && keep[i] {
            placed(&text(i).unwrap_or_default(), |n| {
                let n = format!(r"effects\{}", norm(n));
                effects.extend(at.get(n.as_str()));
            });
        }
    }
    let mut seen = HashSet::new();
    while let Some(i) = effects.pop() {
        if !seen.insert(i) {
            continue;
        }
        keep[i] = true;
        let Some(s) = text(i) else { continue };
        let dir = paths[i].rsplit_once('\\').map_or("", |d| d.0);
        let top = unit(&paths[i], r"effects\").unwrap_or_default();
        imports(&s, |n| {
            let n = norm(n);
            let near = [format!(r"{dir}\{n}"), format!(r"effects\{n}")];
            match near.iter().find_map(|q| at.get(q.as_str())) {
                Some(&k) => effects.push(k),
                // REAPER cherche aussi dans les dossiers voisins.
                None => effects.extend(
                    paths
                        .iter()
                        .enumerate()
                        .filter(|(_, q)| {
                            unit(q, r"effects\") == Some(top) && q.ends_with(&format!(r"\{n}"))
                        })
                        .map(|(k, _)| k),
                ),
            }
        });
    }
    // Les presets des effets qui voyagent.
    let presets: HashSet<String> = paths
        .iter()
        .zip(&keep)
        .filter(|(_, k)| **k)
        .filter_map(|(p, _)| p.strip_prefix(r"effects\"))
        .map(|p| format!(r"presets\js-{}.ini", p.replace(['\\', '.'], "_")))
        .collect();
    let mut left: HashMap<String, (u64, usize)> = HashMap::new();
    let mut gone = HashSet::new();
    let mut scripts = 0;
    for (i, p) in paths.iter().enumerate() {
        keep[i] |= presets.contains(p);
        if !keep[i] {
            gone.insert(p.clone());
            let mut parts = files[i].path.split('\\');
            let n: Vec<&str> = parts.by_ref().take(2).collect();
            let e = left.entry(n.join("\\")).or_default();
            e.0 += files[i].len;
            e.1 += 1;
            scripts += (p.starts_with(r"scripts\") && is_script(p)) as usize;
        }
    }
    let mut dirs: Vec<(String, u64, usize)> =
        left.into_iter().map(|(d, (b, n))| (d, b, n)).collect();
    dirs.sort_by_key(|d| std::cmp::Reverse(d.1));
    let mut k = keep.iter();
    files.retain(|_| *k.next().unwrap_or(&true));
    Left {
        paths: gone,
        dirs,
        scripts,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    const A: &str = "RSaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const B: &str = "RS7d3c_bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    const C: &str = "RScccccccccccccccccccccccccccccccccccccccc";
    const M: &str = "0123456789abcdef0123456789abcdef";

    #[test]
    fn an_action_is_found_in_each_of_its_writings() {
        let s = format!("KEY 1 65 _{A} 0\nitem_1=_{B} Nom\n\"{M}\" 40001 1234567 deadbeef");
        assert_eq!(ids(&s), [A, B, M]);
    }

    #[test]
    fn what_is_used_travels_with_what_it_needs() {
        let kb = format!(
            "ACT 0 0 \"{M}\" \"Custom: x\" 40001 _{A}\nSCR 4 0 {A} \"Custom: a.lua\" Ana/Outils/a.lua\nSCR 4 32060 {B} \"Custom: b\" \"Bob/MIDI/b.lua\"\nSCR 4 0 {C} \"Custom: c.lua\" Zed/c/c.lua\nKEY 1 65 _{B} 32060\nSCR 4 0 RSdddddddddddddddddddddddddddddddddddddddd \"Custom: vieux\" CP_Scripts/vieux.lua\n"
        );
        let disk: Vec<(&str, String)> = vec![
            (
                "reaper.ini",
                "lastthemefn5=C:\\R\\ColorThemes\\Vert.ReaperTheme\n".into(),
            ),
            ("reaper-kb.ini", kb.clone()),
            (
                "reaper-jsfx.ini",
                "NAME \"Eve/verb.jsfx\" \"JS: Eve Reverb\"\nNAME Eve/autre \"JS: Autre\"\n".into(),
            ),
            (
                r"Scripts\Ana\Outils\a.lua",
                "dofile(p .. '/Scripts/Lib/ui.lua')\nFX(t, \"JS: Eve Reverb\")".into(),
            ),
            (
                r"Scripts\Ana\Autre\d.lua",
                "x = '/Scripts/Zed/c.lua'".into(),
            ),
            (
                r"Scripts\Bob\MIDI\b.lua",
                "run(p .. \"\\\\Tools\\\\conv.exe\")".into(),
            ),
            (r"Scripts\Lib\ui.lua", String::new()),
            (r"Scripts\Zed\c\c.lua", String::new()),
            (r"Scripts\CP_Scripts\n.lua", String::new()),
            (r"Tools\conv.exe", "MZ".into()),
            (r"Tools\gros.exe", "MZ".into()),
            (
                r"Effects\Eve\verb.jsfx",
                "desc:x\nimport lib/m.jsfx-inc\nfilename:0,fond.png".into(),
            ),
            (r"Effects\Eve\lib\m.jsfx-inc", String::new()),
            (r"Effects\Eve\fond.png", String::new()),
            (r"Effects\Eve\autre", String::new()),
            (r"Effects\Tom\delay", String::new()),
            (r"Effects\Tom\reste", String::new()),
            (r"Effects\Pack\p.jsfx", String::new()),
            (r"Effects\CP FX Constellation\w.jsfx", String::new()),
            (r"Effects\a moi.jsfx", String::new()),
            (r"FXChains\x.RfxChain", "<JS Tom/delay \"\"\n".into()),
            (r"ColorThemes\Vert.ReaperThemeZip", String::new()),
            (r"ColorThemes\Rouge.ReaperThemeZip", String::new()),
            (r"Data\toolbar_icons\a.png", String::new()),
            (r"Data\gros.exe", String::new()),
            (r"presets\js-Eve_verb_jsfx.ini", String::new()),
            (r"presets\js-Eve_autre.ini", String::new()),
            (r"presets\vst3-X.ini", String::new()),
            (r"UserPlugins\reaper_sws-x64.dll", String::new()),
            (r"UserPlugins\reaper_reawwise.dll", String::new()),
            (r"Vital Bank\a", String::new()),
            (r"LangPack\de stock", String::new()),
        ];
        let mut files: Vec<Source> = disk
            .iter()
            .map(|(p, s)| Source {
                root: Root::App,
                path: p.to_string(),
                from: PathBuf::new(),
                bytes: Some(s.clone().into_bytes()),
                time: 0,
                len: s.len() as u64,
                fix: false,
                note: String::new(),
            })
            .collect();
        let packs: Registry = [
            ("1", "Scripts/Bob/MIDI/b.lua"),
            ("1", "Effects/Pack/p.jsfx"),
            ("2", "Effects/Eve/verb.jsfx"),
            ("2", "Effects/Eve/autre"),
            ("3", "Effects/Tom/delay"),
            ("3", "Effects/Tom/reste"),
        ]
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .to_vec();
        let left = select(&mut files, &HashSet::new(), &packs, &|f| f.bytes.clone());
        let mut gone: Vec<&str> = disk
            .iter()
            .map(|d| d.0)
            .filter(|p| !files.iter().any(|f| f.path == *p))
            .collect();
        gone.sort_unstable();
        assert_eq!(
            gone,
            [
                r"ColorThemes\Rouge.ReaperThemeZip",
                r"Data\gros.exe",
                r"Effects\Eve\autre",
                r"Effects\Tom\reste",
                r"Scripts\Zed\c\c.lua",
                r"Tools\gros.exe",
                r"UserPlugins\reaper_reawwise.dll",
                r"Vital Bank\a",
                r"presets\js-Eve_autre.ini",
            ]
        );
        assert_eq!(left.scripts, 1);
        // La liste d'actions ne montre plus le script reste ici.
        // Celui qui manquait deja garde sa ligne : ses touches servent encore.
        let there = |p: &str| left.paths.contains(&format!(r"scripts\{p}"));
        let (k, n) = keys_without(&kb, there);
        assert_eq!(n, 1);
        assert_eq!(
            k,
            kb.lines()
                .filter(|l| !l.contains(C))
                .map(|l| format!("{l}\n"))
                .collect::<String>()
        );
    }
}
