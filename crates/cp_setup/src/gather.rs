//! CE QUI ENTRE DANS LE PAQUET : les reglages de REAPER sans les caches, les
//! copies, les depots git, les fichiers d'un autre systeme.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::pack::{Root, Source};

/// Les dossiers qui ne voyagent pas, ou qu'ils soient.
const DIRS: &[&str] = &[
    ".git",
    ".github",
    ".claude",
    ".vs",
    ".vscode",
    ".tmp.driveupload",
    "node_modules",
    "__pycache__",
];
/// Ceux de la racine des reglages : caches et copies de REAPER.
const ROOT_DIRS: &[&str] = &[
    "metadatacaches",
    "previousconfigfiles",
    "queuedrenders",
    "tmp",
];
const EXTS: &[&str] = &["log", "bak", "dylib", "so", "old", "tmp"];
/// Les fichiers de la racine : le programme (celui de l'installation passe),
/// ce qui dit a REAPER qu'il est installe ailleurs, ce qui est propre a ce PC,
/// et le lien vers le module de developpement.
const ROOT_FILES: &[&str] = &[
    "reaper.exe",
    "uninstall.exe",
    "reaper-install.ini",
    "reaper-reginfo.ini",
    "reaper-reginfo2.ini",
    "elevenlabs_settings.txt",
    r"userplugins\reaper_cp_studio.module",
];

/// Une copie faite a la main (« x - Copie.ini », « x - Copie (2) »).
fn copy(stem: &str) -> bool {
    let s = stem.trim_end();
    let s = match s.strip_suffix(')').and_then(|s| s.rsplit_once('(')) {
        Some((a, n)) if !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()) => a.trim_end(),
        _ => s,
    };
    s.ends_with(" - copie") || s.ends_with(" - copy")
}

/// Le dossier ou le fichier `rel` (relatif aux reglages, en `\`) voyage-t-il ?
pub fn kept(rel: &str, dir: bool) -> bool {
    let r = rel.to_lowercase();
    let name = r.rsplit('\\').next().unwrap_or(&r);
    if dir {
        return !DIRS.contains(&name)
            && !ROOT_DIRS.contains(&r.as_str())
            && r != r"scripts\cp_scripts_cache"
            && !copy(name);
    }
    let (stem, ext) = name.rsplit_once('.').unwrap_or((name, ""));
    // Les plugins de l'autre PC : REAPER refait ces listes au demarrage.
    let cache = !r.contains('\\')
        && (r.starts_with("reaper-vstplugins")
            || r.starts_with("reaper-vstshells")
            || r.starts_with("reaper-clap-"));
    !(EXTS.contains(&ext)
        || ext.starts_with("avant_")
        || ROOT_FILES.contains(&r.as_str())
        || cache
        || copy(stem))
}

/// Les fichiers de `dir`, sous `App`. `seen` recoit les chemins deja pris (le
/// premier dossier parcouru gagne). Les liens ne sont pas suivis.
pub fn walk(
    dir: &Path,
    seen: &mut std::collections::HashSet<String>,
    out: &mut Vec<Source>,
) -> std::io::Result<()> {
    let mut todo: Vec<(PathBuf, String)> = vec![(dir.into(), String::new())];
    while let Some((d, rel)) = todo.pop() {
        for e in std::fs::read_dir(&d)? {
            let e = e?;
            let m = e.metadata()?;
            let name = e.file_name();
            let Some(name) = name.to_str() else { continue };
            let r = if rel.is_empty() {
                name.to_string()
            } else {
                format!(r"{rel}\{name}")
            };
            if m.file_type().is_symlink() || !kept(&r, m.is_dir()) {
                continue;
            }
            if m.is_dir() {
                todo.push((e.path(), r));
            } else if seen.insert(r.to_lowercase()) {
                out.push(source(Root::App, &r, &e.path(), &m));
            }
        }
    }
    Ok(())
}

/// Le fichier `from`, a poser en `path`.
pub fn source(root: Root, path: &str, from: &Path, m: &std::fs::Metadata) -> Source {
    Source {
        root,
        path: path.into(),
        from: from.into(),
        bytes: None,
        time: m
            .modified()
            .ok()
            .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs()),
        len: m.len(),
        fix: false,
        note: String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caches_copies_and_private_files_stay_here() {
        for p in [
            "reaper.exe",
            "reaper-install.ini",
            "reaper-extstate - Copie (2).ini",
            "reaper-extstate - Copie.ini",
            "reaper-vstplugins64.ini",
            "reaper-clap-win64.ini",
            "reaper-reginfo2.ini",
            "elevenlabs_settings.txt",
            "cp_studio.log",
            r"UserPlugins\reaper_cp_studio.module",
            r"UserPlugins\reaper_x64.dylib",
            "reaper-kb.ini.avant_20261003",
        ] {
            assert!(!kept(p, false), "{p}");
        }
        for p in [
            "reaper.ini",
            "reaper-license.rk",
            "reaper-vstrenames64.ini",
            r"UserPlugins\reaper_cp_studio.dll",
            r"Data\reaper-vstplugins.txt",
            r"Effects\Copie.jsfx",
            r"Scripts\a - copies.lua",
        ] {
            assert!(kept(p, false), "{p}");
        }
        for d in [
            r"Scripts\x\.git",
            "MetadataCaches",
            r"Data\Icons - Copie",
            r"Data\node_modules",
        ] {
            assert!(!kept(d, true), "{d}");
        }
        for d in ["Scripts", r"Data\tmp", r"Scripts\Copie"] {
            assert!(kept(d, true), "{d}");
        }
    }
}
