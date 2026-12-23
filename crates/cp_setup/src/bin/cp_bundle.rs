//! CONSTRUIRE LE PAQUET : `cp_bundle <reglages de REAPER> <REAPER> <programmes
//! compiles> <sortie>`. Lance par `cargo xtask bundle`, qui compile d'abord.
//!
//! Tout est lu sur ce PC au moment de le faire : rien de personnel n'est dans
//! le depot. Le paquet, lui, porte la licence de REAPER et des reglages : il
//! est personnel.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use cp_setup::fix::{self, Paths, Swap};
use cp_setup::gather::{source, walk};
use cp_setup::pack::{self, Pack, Root, Source};

/// Les bibliotheques de Microsoft dont des extensions ont besoin : absentes
/// d'un Windows neuf, prises ici.
const RUNTIME: &[&str] = &[
    "msvcp140.dll",
    "vcruntime140.dll",
    "vcruntime140_1.dll",
    "concrt140.dll",
];
/// Au-dela, un fichier n'est pas un reglage : ni chemin ni cle a y chercher.
const LOOK: u64 = 32 << 20;

fn add(files: &mut Vec<Source>, root: Root, path: &str, from: &Path) -> Result<usize, String> {
    let m = std::fs::metadata(from).map_err(|e| format!("{} : {e}", from.display()))?;
    files.retain(|f| f.root != root || !f.path.eq_ignore_ascii_case(path));
    files.push(source(root, path, from, &m));
    Ok(files.len() - 1)
}

/// Une lecture de tous les `n` par plusieurs fils.
fn spread(n: usize, threads: usize, f: impl Fn(usize) + Sync) {
    let next = AtomicUsize::new(0);
    std::thread::scope(|sc| {
        for _ in 0..threads {
            sc.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= n {
                        break;
                    }
                    f(i);
                }
            });
        }
    });
}

fn run() -> Result<(), String> {
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let [app, program, built, out] = &args[..] else {
        return Err("usage : cp_bundle <reglages> <REAPER> <compiles> <sortie>".into());
    };
    let t0 = Instant::now();
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let home = cp_sys::setup::folder(cp_sys::setup::Folder::Profile)
        .ok_or("dossier de l'utilisateur introuvable")?;

    // REAPER d'abord (ses fichiers gagnent), puis les reglages.
    let mut files = Vec::new();
    let mut seen = HashSet::new();
    let bad = |e: std::io::Error| e.to_string();
    std::fs::metadata(program.join("reaper.exe"))
        .map_err(|e| format!("{} : {e}", program.display()))?;
    seen.insert("reaper.exe".to_string());
    walk(program, &mut seen, &mut files).map_err(bad)?;
    add(
        &mut files,
        Root::App,
        "reaper.exe",
        &program.join("reaper.exe"),
    )?;
    walk(app, &mut seen, &mut files).map_err(bad)?;
    for n in RUNTIME {
        let sys = std::env::var_os("SystemRoot").unwrap_or_default();
        add(
            &mut files,
            Root::App,
            n,
            &Path::new(&sys).join("System32").join(n),
        )?;
    }
    for (n, dll) in [
        ("reaper_cp_studio.dll", "reaper_cp_studio.dll"),
        ("cp_module.dll", "cp_module.dll"),
    ] {
        add(
            &mut files,
            Root::App,
            &format!(r"UserPlugins\{n}"),
            &built.join(dll),
        )?;
    }
    add(
        &mut files,
        Root::Clap,
        "CP Source.clap",
        &built.join("cp_source_clap.dll"),
    )?;

    // Ses polices, et les autres graisses des memes familles.
    let fonts = cp_sys::setup::fonts();
    let first = |n: &str| n.split(' ').next().unwrap_or(n).to_lowercase();
    let mine: HashSet<String> = fonts.iter().filter(|f| f.2).map(|f| first(&f.0)).collect();
    let mut nf = 0;
    for (name, file, _) in fonts.iter().filter(|f| f.2 || mine.contains(&first(&f.0))) {
        let Some(n) = file.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if let Ok(k) = add(&mut files, Root::Fonts, n, file) {
            files[k].note = name.clone();
            nf += 1;
        }
    }
    println!("{} fichiers, dont {nf} polices", files.len());

    // Les mots de passe restent ici ; et tout fichier qui porterait la meme
    // cle ailleurs.
    let mut needles: Vec<Vec<u8>> = Vec::new();
    for f in files
        .iter_mut()
        .filter(|f| f.root == Root::App && f.path.to_lowercase().ends_with(".ini"))
    {
        let b = std::fs::read(&f.from).map_err(|e| format!("{} : {e}", f.path))?;
        let (b, gone) = fix::secrets(&b);
        for (k, v) in &gone {
            println!("reste ici : {k} ({})", f.path);
            needles.extend(fix::needles(v));
        }
        if !gone.is_empty() {
            f.len = b.len() as u64;
            f.bytes = Some(b);
        }
    }
    let from = vec![
        ("app".to_string(), app.display().to_string()),
        ("program".to_string(), program.display().to_string()),
        ("home".to_string(), home.display().to_string()),
    ];
    let paths = Paths::new(
        &from
            .iter()
            .map(|(_, p)| Swap {
                from: p.clone(),
                to: String::new(),
            })
            .collect::<Vec<_>>(),
    );
    let verdict: Vec<Mutex<(bool, bool, bool)>> = files.iter().map(|_| Mutex::default()).collect();
    spread(files.len(), threads, |i| {
        let f = &files[i];
        if f.len > LOOK {
            return;
        }
        let b = match &f.bytes {
            Some(b) => Ok(b.clone()),
            None => std::fs::read(&f.from),
        };
        let Ok(b) = b else {
            *verdict[i].lock().unwrap_or_else(|e| e.into_inner()) = (false, false, true);
            return;
        };
        let fix = f.root == Root::App && fix::is_text(&b) && paths.found(&b);
        let secret = needles.iter().any(|n| fix::contains(&b, n));
        *verdict[i].lock().unwrap_or_else(|e| e.into_inner()) = (fix, secret, false);
    });
    let mut k = 0;
    let mut nfix = 0;
    files.retain_mut(|f| {
        let (fix, secret, lost) = *verdict[k].lock().unwrap_or_else(|e| e.into_inner());
        k += 1;
        f.fix = fix;
        nfix += fix as usize;
        if secret {
            println!("reste ici : {} (une cle dedans)", f.path);
        }
        if lost {
            println!("illisible, laisse : {}", f.path);
        }
        !secret && !lost
    });
    let ini = files
        .iter()
        .find(|f| f.root == Root::App && f.path.eq_ignore_ascii_case("reaper.ini"))
        .ok_or("reaper.ini absent des reglages")?;
    // REAPER n'est portable que si ce reaper.ini porte `wnd_state` (lu dans
    // REAPER 7.75) : sans elle, il ouvrirait les reglages de l'autre PC.
    let b = std::fs::read(&ini.from).map_err(bad)?;
    if !fix::contains(&b, b"\nwnd_state=") {
        return Err("reaper.ini sans wnd_state : ouvrir puis fermer REAPER".into());
    }
    println!(
        "{} fichiers, {:.0} Mo, {nfix} avec des chemins a changer ({:.0} s)",
        files.len(),
        files.iter().map(|f| f.len).sum::<u64>() as f64 / 1e6,
        t0.elapsed().as_secs_f32()
    );

    // Le paquet, sous un nom de travail ; relu en entier avant de prendre sa
    // place.
    let exe =
        std::fs::read(built.join("cp_setup.exe")).map_err(|e| format!("cp_setup.exe : {e}"))?;
    let part = out.with_extension("part");
    let n = files.len();
    let index = pack::write(&part, &exe, files, from, threads).map_err(bad)?;
    println!("compresse en {:.0} s", t0.elapsed().as_secs_f32());
    let p = Pack::open(&part).ok_or("le paquet ne se rouvre pas")?;
    if p.index != index || index.files.len() != n {
        return Err("l'index relu n'est pas celui ecrit".into());
    }
    let wrong: Mutex<Vec<String>> = Mutex::default();
    spread(index.blocks.len(), threads, |k| {
        let why = match p.block(k) {
            None => format!("bloc {k} illisible"),
            Some(b) if needles.iter().any(|n| fix::contains(&b, n)) => {
                format!("bloc {k} : une cle privee dedans")
            }
            _ => return,
        };
        wrong.lock().unwrap_or_else(|e| e.into_inner()).push(why);
    });
    let wrong = wrong.into_inner().unwrap_or_else(|e| e.into_inner());
    drop(p);
    if !wrong.is_empty() {
        let _ = std::fs::remove_file(&part);
        return Err(wrong.join("\n"));
    }
    std::fs::rename(&part, out).map_err(|e| format!("{} : {e}", out.display()))?;
    println!(
        "{} : {:.0} Mo, relu et verifie ({:.0} s)",
        out.display(),
        std::fs::metadata(out).map_or(0, |m| m.len()) as f64 / 1e6,
        t0.elapsed().as_secs_f32()
    );
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("bundle : {e}");
            ExitCode::FAILURE
        }
    }
}
