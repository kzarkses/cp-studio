//! Les fichiers des kits d'usine, sous le dossier `Data` de REAPER :
//! `CP_Studio/sampler/factory/<Kit>/<Pad>.wav`.
//!
//! Un coup absent se rend et s'ecrit ; un coup d'une vieille version se
//! refait, s'il est encore tel que nous l'avions ecrit ; un fichier de
//! l'utilisateur, ou un des notres qu'il a retouche, ne se touche jamais.

use std::fs;
use std::io::{self, Read};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::{KITS, Kit, Role, VERSION, kits::Recipe, render, wav};

/// Le dossier des kits, sous `Data`.
pub const DIR: &str = "CP_Studio/sampler/factory";

/// Le chemin d'un coup, relatif a `Data` (celui que porte un preset).
pub fn path(kit: &Kit, pad: usize) -> String {
    format!("{DIR}/{}/{}.wav", kit.name, kit.pads[pad])
}

/// Le kit et le pad d'un chemin relatif de [`path`].
pub fn of_path(p: &str) -> Option<(&'static Kit, usize)> {
    let p = p.replace('\\', "/");
    let head = p.get(..DIR.len()).filter(|h| h.eq_ignore_ascii_case(DIR))?;
    let (kit, file) = p[head.len()..].strip_prefix('/')?.split_once('/')?;
    let kit = KITS.iter().find(|k| k.name.eq_ignore_ascii_case(kit))?;
    let pad = kit
        .pads
        .iter()
        .position(|n| file.eq_ignore_ascii_case(&format!("{n}.wav")))?;
    Some((kit, pad))
}

/// Ce coup est-il a (re)faire ?
fn stale(file: &Path) -> bool {
    let Ok(mut f) = fs::File::open(file) else {
        return !file.exists();
    };
    // La marque est dans les cent premiers octets.
    let mut head = [0u8; 256];
    let n = f.read(&mut head).unwrap_or(0);
    match wav::mark(&head[..n]) {
        Some(m) if m.version != VERSION => fs::read(file).is_ok_and(|b| wav::untouched(&b)),
        _ => false,
    }
}

/// Un kit est-il la, ou peut-il se faire ? (Un kit enregistre vient avec
/// l'installation : sans ses fichiers, il ne se propose pas.)
pub fn ready(data: &Path, kit: &Kit) -> bool {
    kit.make.is_some() || (0..kit.pads.len()).all(|i| data.join(path(kit, i)).is_file())
}

/// Fait les coups `pads` d'un kit qui manquent ou qui ont vieilli. Rend ce
/// qui a ete ecrit. Un kit enregistre n'a rien a faire.
pub fn ensure(data: &Path, kit: &Kit, pads: &[usize]) -> io::Result<usize> {
    let Some(make) = kit.make else {
        return Ok(0);
    };
    let mut todo: Vec<usize> = pads
        .iter()
        .copied()
        .filter(|&i| i < kit.pads.len() && stale(&data.join(path(kit, i))))
        .collect();
    if todo.is_empty() {
        return Ok(0);
    }
    fs::create_dir_all(data.join(DIR).join(kit.name))?;
    // Les longs d'abord : la cymbale, prise la derniere, ferait attendre
    // tout le monde a elle seule.
    todo.sort_by_key(|&i| match Role::ALL[i] {
        Role::Crash => 0,
        Role::Ride => 1,
        Role::OpenHat => 2,
        _ => 3,
    });
    // Le clic attend ce rendu : quatre coups a la fois. Les fils finissent
    // avant que la fonction rende la main.
    let next = AtomicUsize::new(0);
    let hands = std::thread::available_parallelism().map_or(1, |n| n.get().clamp(1, 4));
    let one = || -> io::Result<()> {
        while let Some(&i) = todo.get(next.fetch_add(1, Ordering::Relaxed)) {
            write(&data.join(path(kit, i)), make, Role::ALL[i])?;
        }
        Ok(())
    };
    std::thread::scope(|s| {
        let v: Vec<_> = (0..hands.min(todo.len())).map(|_| s.spawn(one)).collect();
        v.into_iter()
            .try_for_each(|h| h.join().unwrap_or_else(|_| Err(io::Error::other("render"))))
    })?;
    Ok(todo.len())
}

/// Tout ce que l'installation pose : (sa place sous `Data`, sa place dans
/// `crates/cp_drums/kits`).
pub fn shipped() -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = KITS
        .iter()
        .filter(|k| k.make.is_none())
        .flat_map(|k| (0..k.pads.len()).map(|i| path(k, i)))
        .chain(PAPERS.map(|f| format!("{DIR}/{f}")))
        .map(|p| (p.clone(), p[DIR.len() + 1..].to_string()))
        .collect();
    v.sort();
    v
}

/// Pose les kits enregistres de `from` (`crates/cp_drums/kits`) sous `data`,
/// avec leur licence et leurs sources. Rend ce qui a ete ecrit. Un coup deja
/// la se remplace s'il est de nous et intact ; sinon il est a l'utilisateur.
pub fn install(from: &Path, data: &Path) -> io::Result<usize> {
    let mut n = 0;
    for kit in KITS.iter().filter(|k| k.make.is_none()) {
        fs::create_dir_all(data.join(DIR).join(kit.name))?;
        for (i, pad) in kit.pads.iter().enumerate() {
            let new = fs::read(from.join(kit.name).join(format!("{pad}.wav")))?;
            let to = data.join(path(kit, i));
            let keep = match fs::read(&to) {
                Ok(old) => old == new || !wav::untouched(&old),
                Err(_) => to.exists(),
            };
            if !keep {
                replace(&to, &new)?;
                n += 1;
            }
        }
    }
    for f in PAPERS {
        replace(&data.join(DIR).join(f), &fs::read(from.join(f))?)?;
    }
    Ok(n)
}

/// Ce qui accompagne les kits enregistres : la licence, et d'ou vient chaque
/// coup.
pub const PAPERS: [&str; 2] = ["LICENSE.txt", "SOURCES.txt"];

fn write(file: &Path, make: Recipe, role: Role) -> io::Result<()> {
    replace(file, &wav::encode(&render(make, role), VERSION))
}

/// Ecrit a cote puis renomme : un fichier a moitie ecrit ne se lit jamais.
fn replace(file: &Path, bytes: &[u8]) -> io::Result<()> {
    let part = file.with_extension("part");
    fs::write(&part, bytes)?;
    fs::rename(&part, file)
}
