//! `cargo xtask <commande>` :
//!
//! - `check`   : formatage, clippy sans avertissement, tous les tests.
//! - `module`  : reconstruit le module (REAPER le recharge seul) et dit combien
//!   de temps ca a pris.
//! - `install` : construit et installe le chargeur dans UserPlugins (REAPER
//!   doit etre ferme), et lui dit ou trouver le module de developpement ; les
//!   kits de batterie enregistres du Sampler ; puis la Source (comme `source`).
//! - `source`  : construit le plugin CLAP « CP Source » et le place dans le
//!   dossier CLAP de l'utilisateur (`%LOCALAPPDATA%\Programs\Common\CLAP`),
//!   ou REAPER le trouve a son prochain examen des plugins.
//! - `reaper-test` : lance le VRAI REAPER avec l'auto-test du chargeur
//!   (`CP_STUDIO_SELFTEST=quit`, tout a gain 0), lit le verdict, puis arrete
//!   REAPER (voir plus bas pourquoi il ne quitte pas lui-meme). Refuse si
//!   REAPER est deja ouvert.
//!   REAPER est lance depuis un dossier VIDE (jamais le depot comme dossier
//!   courant d'un outil tiers).
//! - `bundle [dossier]` : fait « CP Studio Setup.exe », le fichier a
//!   double-cliquer sur un autre PC (REAPER, la suite et les reglages d'ici,
//!   sans les mots de passe : voir `cp_setup`), et le pose dans `dossier`
//!   (`target/bundle` sinon). Personnel : jamais dans le depot. REAPER doit
//!   etre ferme (ses reglages ne s'ecrivent qu'a sa fermeture).
//! - `audio-check [dossier]` : fait « Audio Check.exe » (voir `cp_check`), un
//!   seul fichier, pour n'importe quel PC (`target/bundle` sinon).
//!
//! Dossier de REAPER : `%APPDATA%\REAPER`, ou `CP_REAPER_RESOURCE` s'il est
//! defini (installation portable).

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::{Duration, Instant};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default()
}

fn cargo(args: &[&str]) -> bool {
    let c = env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    Command::new(c)
        .current_dir(root())
        .args(args)
        .status()
        .is_ok_and(|s| s.success())
}

fn user_plugins() -> Option<PathBuf> {
    let base = env::var_os("CP_REAPER_RESOURCE")
        .map(PathBuf::from)
        .or_else(|| env::var_os("APPDATA").map(|a| PathBuf::from(a).join("REAPER")))?;
    Some(base.join("UserPlugins"))
}

/// Les kits de batterie enregistres du Sampler, a leur place dans `Data`
/// (les autres kits d'usine, le module les fait lui-meme).
fn kits() -> bool {
    let Some(data) = user_plugins().and_then(|u| Some(u.parent()?.join("Data"))) else {
        return false;
    };
    let from = root().join("crates").join("cp_drums").join("kits");
    match cp_drums::files::install(&from, &data) {
        Ok(n) => {
            if n > 0 {
                println!("kits enregistres : {n} sons poses");
            }
            true
        }
        Err(e) => {
            eprintln!("kits enregistres : {e}");
            false
        }
    }
}

fn check() -> ExitCode {
    let ok = cargo(&["fmt", "--all", "--check"])
        && cargo(&[
            "clippy",
            "--workspace",
            "--all-targets",
            "-q",
            "--",
            "-D",
            "warnings",
        ])
        && cargo(&["test", "--workspace", "-q"]);
    if ok {
        println!("check : tout est vert");
        ExitCode::SUCCESS
    } else {
        eprintln!("check : ECHEC");
        ExitCode::FAILURE
    }
}

fn module() -> ExitCode {
    let t0 = Instant::now();
    if !cargo(&["build", "-q", "-p", "cp_module"]) {
        return ExitCode::FAILURE;
    }
    println!("module reconstruit en {:.1} s", t0.elapsed().as_secs_f64());
    ExitCode::SUCCESS
}

fn install() -> ExitCode {
    let Some(plugins) = user_plugins() else {
        eprintln!("dossier UserPlugins introuvable (APPDATA ou CP_REAPER_RESOURCE)");
        return ExitCode::FAILURE;
    };
    if !plugins.is_dir() {
        eprintln!("{} n'existe pas", plugins.display());
        return ExitCode::FAILURE;
    }
    if !cargo(&["build", "-q", "--release", "-p", "cp_loader"])
        || !cargo(&["build", "-q", "-p", "cp_module"])
    {
        return ExitCode::FAILURE;
    }
    if !kits() {
        return ExitCode::FAILURE;
    }
    let built = root()
        .join("target")
        .join("release")
        .join("reaper_cp_studio.dll");
    let dst = plugins.join("reaper_cp_studio.dll");
    let tmp = plugins.join("reaper_cp_studio.dll.new");
    // Les anciens chargeurs mis de cote par une installation precedente
    // (encore tenus si REAPER tourne : on les laisse).
    if let Ok(rd) = fs::read_dir(&plugins) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with("reaper_cp_studio.dll.old") {
                let _ = fs::remove_file(e.path());
            }
        }
    }
    if let Err(e) = fs::copy(&built, &tmp) {
        eprintln!("copie vers {} : {e}", tmp.display());
        return ExitCode::FAILURE;
    }
    let mut staged = false;
    if fs::rename(&tmp, &dst).is_err() {
        // REAPER tourne et tient le chargeur : Windows laisse renommer une DLL
        // chargee. On la met de cote ; la nouvelle prend effet au prochain
        // demarrage de REAPER.
        let aside = (0..100)
            .map(|k| plugins.join(format!("reaper_cp_studio.dll.old{k}")))
            .find(|p| !p.exists());
        let ok = match aside {
            Some(a) if fs::rename(&dst, &a).is_ok() => {
                let placed = fs::rename(&tmp, &dst).is_ok();
                if !placed {
                    // Jamais sans chargeur : l'ancien revient a sa place.
                    let _ = fs::rename(&a, &dst);
                }
                placed
            }
            _ => false,
        };
        if !ok {
            let _ = fs::remove_file(&tmp);
            eprintln!(
                "REAPER tient {} : le fermer pour installer le chargeur",
                dst.display()
            );
            return ExitCode::from(2);
        }
        staged = true;
    }
    let module = root().join("target").join("debug").join("cp_module.dll");
    let cfg = plugins.join("reaper_cp_studio.module");
    if let Err(e) = fs::write(&cfg, format!("{}\n", module.display())) {
        eprintln!("ecriture de {} : {e}", cfg.display());
        return ExitCode::FAILURE;
    }
    println!("chargeur installe : {}", dst.display());
    if staged {
        println!("REAPER est ouvert : le nouveau chargeur prendra effet a son prochain demarrage");
    }
    println!("module de developpement : {}", module.display());
    source()
}

/// Place `built` en `dst` ; si REAPER tient `dst` (une DLL chargee),
/// l'ancienne est mise de cote et la nouvelle prend effet au prochain
/// demarrage. Rend `Some(true)` si c'est le cas, `None` en cas d'echec.
fn place(built: &Path, dst: &Path) -> Option<bool> {
    let dir = dst.parent()?;
    let name = dst.file_name()?.to_string_lossy().to_string();
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if n.starts_with(&format!("{name}.old")) {
                let _ = fs::remove_file(e.path());
            }
        }
    }
    let tmp = dir.join(format!("{name}.new"));
    fs::copy(built, &tmp).ok()?;
    if fs::rename(&tmp, dst).is_ok() {
        return Some(false);
    }
    let aside = (0..100)
        .map(|k| dir.join(format!("{name}.old{k}")))
        .find(|p| !p.exists())?;
    if fs::rename(dst, &aside).is_ok() {
        if fs::rename(&tmp, dst).is_ok() {
            return Some(true);
        }
        let _ = fs::rename(&aside, dst);
    }
    let _ = fs::remove_file(&tmp);
    None
}

fn source() -> ExitCode {
    let Some(dir) = env::var_os("LOCALAPPDATA").map(|a| {
        PathBuf::from(a)
            .join("Programs")
            .join("Common")
            .join("CLAP")
    }) else {
        eprintln!("LOCALAPPDATA introuvable");
        return ExitCode::FAILURE;
    };
    if !cargo(&["build", "-q", "--release", "-p", "cp_source_clap"]) {
        return ExitCode::FAILURE;
    }
    if let Err(e) = fs::create_dir_all(&dir) {
        eprintln!("{} : {e}", dir.display());
        return ExitCode::FAILURE;
    }
    let built = root()
        .join("target")
        .join("release")
        .join("cp_source_clap.dll");
    let dst = dir.join("CP Source.clap");
    match place(&built, &dst) {
        Some(staged) => {
            println!("Source installee : {}", dst.display());
            if staged {
                println!("REAPER la tient : la nouvelle prendra effet a son prochain demarrage");
            }
            ExitCode::SUCCESS
        }
        None => {
            eprintln!("impossible de placer {}", dst.display());
            ExitCode::FAILURE
        }
    }
}

fn bundle() -> ExitCode {
    if reaper_running() {
        eprintln!("REAPER est ouvert : ses reglages ne sont ecrits qu'a sa fermeture");
        return ExitCode::from(2);
    }
    let program = env::var_os("CP_REAPER_EXE").map_or_else(
        || PathBuf::from(r"C:\Program Files\REAPER (x64)\reaper.exe"),
        PathBuf::from,
    );
    let Some((app, program)) = user_plugins()
        .and_then(|u| u.parent().map(Path::to_path_buf))
        .zip(program.parent().map(Path::to_path_buf))
    else {
        eprintln!("REAPER introuvable");
        return ExitCode::FAILURE;
    };
    let dir = env::args_os()
        .nth(2)
        .map_or_else(|| root().join("target").join("bundle"), PathBuf::from);
    if let Err(e) = fs::create_dir_all(&dir) {
        eprintln!("{} : {e}", dir.display());
        return ExitCode::FAILURE;
    }
    let mut args = vec!["build", "-q", "--release"];
    for p in ["cp_loader", "cp_module", "cp_source_clap", "cp_setup"] {
        args.extend(["-p", p]);
    }
    if !cargo(&args) {
        return ExitCode::FAILURE;
    }
    let built = root().join("target").join("release");
    let ok = Command::new(built.join("cp_bundle.exe"))
        .current_dir(&dir)
        .args([&app, &program, &built, &dir.join("CP Studio Setup.exe")])
        .status()
        .is_ok_and(|s| s.success());
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn audio_check() -> ExitCode {
    let dir = env::args_os()
        .nth(2)
        .map_or_else(|| root().join("target").join("bundle"), PathBuf::from);
    if !cargo(&["build", "-q", "--release", "-p", "cp_check"]) {
        return ExitCode::FAILURE;
    }
    let built = root()
        .join("target")
        .join("release")
        .join("audio_check.exe");
    let dst = dir.join("Audio Check.exe");
    match fs::create_dir_all(&dir).and_then(|()| fs::copy(&built, &dst)) {
        Ok(n) => {
            println!("{} ({} Ko)", dst.display(), n / 1024);
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{} : {e}", dst.display());
            ExitCode::FAILURE
        }
    }
}

fn reaper_running() -> bool {
    Command::new("tasklist")
        .args(["/FI", "IMAGENAME eq reaper.exe", "/NH"])
        .output()
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .to_lowercase()
                .contains("reaper.exe")
        })
        .unwrap_or(false)
}

fn reaper_test() -> ExitCode {
    if reaper_running() {
        eprintln!(
            "REAPER est ouvert : l'auto-test lance son propre REAPER, fermer l'autre d'abord"
        );
        return ExitCode::from(2);
    }
    // Le module que REAPER charge (target/debug) : reconstruit d'abord,
    // sinon l'auto-test juge l'ancien (2026-11-23 : un PASS sur un module
    // vieux d'une heure).
    if !cargo(&["build", "-q", "-p", "cp_module"]) || !kits() {
        return ExitCode::FAILURE;
    }
    let exe = env::var_os("CP_REAPER_EXE")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files\REAPER (x64)\reaper.exe"));
    let dir = env::temp_dir().join("cp_selftest");
    let run = dir.join("run");
    let _ = fs::create_dir_all(&run);
    let result = dir.join("result.txt");
    let _ = fs::remove_file(&result);
    let t0 = Instant::now();
    let mut child = match Command::new(&exe)
        .current_dir(&run)
        .env("CP_STUDIO_SELFTEST", "quit")
        .args(["-new", "-nosplash", "-ignoreerrors"])
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{} : {e}", exe.display());
            return ExitCode::FAILURE;
        }
    };
    // Les photos demandees par l'auto-test : snap.txt (flottante), snap2.txt
    // (ancree), snap3.txt (CP Transport a la place du transport de REAPER),
    // snap4.txt (le navigateur a la place de l'arrangement), snap5.txt (FX
    // Constellation), snap6.txt (un popover du transport, pose sur l'ecran).
    let snaps = [
        ("snap.txt", ""),
        ("snap2.txt", "_docked"),
        ("snap3.txt", "_transport"),
        ("snap4.txt", "_band"),
        ("snap5.txt", "_fxc"),
        ("snap6.txt", "_tpop"),
    ];
    for (f, _) in snaps {
        let _ = fs::remove_file(dir.join(f));
    }
    let mut done = [false; 6];
    // L'annonce d'une nouvelle version de REAPER (une fois par jour) arrete
    // son demarrage : 2026-12-24, 150 s sans verdict.
    let mut news = no_news(&run, child.id());
    while !result.exists() && t0.elapsed() < Duration::from_secs(150) {
        for (i, (f, suffix)) in snaps.iter().enumerate() {
            let p = dir.join(f);
            if !done[i] && p.exists() {
                done[i] = true;
                let hwnd = fs::read_to_string(&p).unwrap_or_default();
                capture(&run, hwnd.trim(), &dir, suffix);
            }
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    // REAPER est ARRETE, il ne quitte pas lui-meme : le test laisse un projet
    // sans nom modifie (« Quit » demandait « enregistrer ? » et attendait),
    // et une sortie propre reecrirait reaper.ini -- la configuration de
    // Cedric -- avec l'etat que le test laisse (docks, fenetres). Le verdict
    // est ecrit en dernier : une seconde de marge, ses boites encore
    // ouvertes au journal (« Error opening devices » : la carte son est
    // eteinte), puis l'arret.
    std::thread::sleep(Duration::from_secs(1));
    if let Some(n) = &mut news {
        let _ = n.kill();
        let _ = n.wait();
    }
    if let Ok(None) = child.try_wait() {
        windows_of(&run, child.id());
        let _ = child.kill();
        let _ = child.wait();
        println!("(REAPER arrete par l'outil, sans reecrire sa configuration)");
    }
    match fs::read_to_string(&result) {
        Ok(text) => {
            print!("{text}");
            println!("({:.1} s)", t0.elapsed().as_secs_f64());
            if text.trim_end().ends_with("PASS") {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Err(_) => {
            eprintln!("pas de verdict en 150 s (voir cp_studio.log)");
            ExitCode::FAILURE
        }
    }
}

/// Ferme l'annonce d'une nouvelle version dans le REAPER de l'essai (lui
/// seul), pendant sa premiere minute.
fn no_news(run: &Path, pid: u32) -> Option<std::process::Child> {
    let script = r##"param([int]$procId)
Add-Type @"
using System; using System.Runtime.InteropServices;
public class N {
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern IntPtr FindWindowEx(IntPtr p, IntPtr after, string c, string t);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  public static bool Close(uint want) {
    IntPtr h = IntPtr.Zero;
    while ((h = FindWindowEx(IntPtr.Zero, h, "#32770", "REAPER New Version Notification")) != IntPtr.Zero) {
      uint p; GetWindowThreadProcessId(h, out p);
      if (p == want) { PostMessage(h, 0x10, IntPtr.Zero, IntPtr.Zero); return true; }
    }
    return false;
  }
}
"@
for ($i = 0; $i -lt 120; $i++) { if ([N]::Close([uint32]$procId)) { break }; Start-Sleep -Milliseconds 500 }
"##;
    let ps1 = run.join("news.ps1");
    fs::write(&ps1, script).ok()?;
    Command::new("powershell")
        .current_dir(run)
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(&ps1)
        .arg(pid.to_string())
        .spawn()
        .ok()
}

/// Les boites encore ouvertes d'un processus (classe | titre), ecrites a
/// l'ecran ; sa fenetre principale n'est pas citee.
fn windows_of(run: &Path, pid: u32) {
    let script = r#"param([int]$procId)
Add-Type @"
using System; using System.Text; using System.Collections.Generic; using System.Runtime.InteropServices;
public class Q {
  public delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc f, IntPtr l);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  public static List<string> Of(uint want) {
    var r = new List<string>();
    EnumWindows((h, l) => {
      uint p; GetWindowThreadProcessId(h, out p);
      if (p == want && IsWindowVisible(h)) {
        var t = new StringBuilder(256); var c = new StringBuilder(256);
        GetWindowText(h, t, 256); GetClassName(h, c, 256);
        r.Add(c + " | " + t);
      }
      return true;
    }, IntPtr.Zero);
    return r;
  }
}
"@
[Q]::Of([uint32]$procId) | Where-Object { $_ -notlike "REAPERwnd*" } | ForEach-Object { "  boite de REAPER : $_" }
"#;
    let ps1 = run.join("windows.ps1");
    if fs::write(&ps1, script).is_err() {
        return;
    }
    let _ = Command::new("powershell")
        .current_dir(run)
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(&ps1)
        .arg(pid.to_string())
        .status();
}

/// Les photos de l'auto-test : LA FENETRE SEULE (`PrintWindow`, son contenu
/// meme recouvert), jamais l'ecran : `CopyFromScreen` prenait ce qui etait
/// devant, le navigateur de Cedric le 23 decembre.
fn capture(run: &Path, hwnd: &str, dir: &Path, suffix: &str) {
    let script = r#"param([string]$hwnd, [string]$out, [string]$suffix)
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System; using System.Runtime.InteropServices;
public class W {
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint f);
  public struct RECT { public int L, T, R, B; }
}
"@
[W]::SetProcessDPIAware() | Out-Null
function Shot([IntPtr]$h, [string]$file) {
  $r = New-Object W+RECT
  if (-not [W]::GetWindowRect($h, [ref]$r)) { return }
  $w = $r.R - $r.L; $hh = $r.B - $r.T
  if ($w -le 0 -or $hh -le 0) { return }
  $bmp = New-Object System.Drawing.Bitmap $w, $hh
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $dc = $g.GetHdc()
  $ok = [W]::PrintWindow($h, $dc, 2)
  $g.ReleaseHdc($dc)
  if ($ok) { $bmp.Save($file) }
  $g.Dispose(); $bmp.Dispose()
}
if ($hwnd -ne "0") { Shot ([IntPtr][Int64]$hwnd) (Join-Path $out ("browser" + $suffix.TrimStart("_") + ".png")) }
$p = Get-Process reaper -ErrorAction SilentlyContinue | Select-Object -First 1
if ($p) { Shot $p.MainWindowHandle (Join-Path $out ("reaper" + $suffix.TrimStart("_") + ".png")) }
"#;
    let ps1 = run.join("snap.ps1");
    if fs::write(&ps1, script).is_err() {
        return;
    }
    let st = Command::new("powershell")
        .current_dir(run)
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(&ps1)
        .arg(hwnd)
        .arg(dir)
        .arg(if suffix.is_empty() { "_" } else { suffix })
        .status();
    match st {
        Ok(s) if s.success() => println!("photos : {}", dir.display()),
        _ => println!("(photo impossible)"),
    }
}

fn main() -> ExitCode {
    match env::args().nth(1).as_deref() {
        Some("check") => check(),
        Some("module") => module(),
        Some("install") => install(),
        Some("source") => source(),
        Some("reaper-test") => reaper_test(),
        Some("bundle") => bundle(),
        Some("audio-check") => audio_check(),
        _ => {
            eprintln!(
                "usage : cargo xtask <check | module | install | source | reaper-test | bundle | audio-check>"
            );
            ExitCode::FAILURE
        }
    }
}
