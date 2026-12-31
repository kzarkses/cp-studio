//! POSER ET RETIRER LE GARDIEN : une copie du programme dans Program Files
//! (seul un administrateur y ecrit : personne ne peut remplacer ce qui tourne
//! avec ses droits), et une tache de Windows qui la lance a l'ouverture de la
//! session, sans rien demander.

use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;

use cp_sys::services;

use crate::journal;

const TASK: &str = "Audio Check";
const EXE: &str = "Audio Check.exe";

pub fn dir() -> PathBuf {
    std::env::var_os("ProgramFiles")
        .map_or_else(|| r"C:\Program Files".into(), PathBuf::from)
        .join(TASK)
}

/// La tache : a l'ouverture de session, et toutes les dix minutes s'il n'est
/// plus la (deja la : Windows ne fait rien).
fn task(exe: &str) -> String {
    let exe = exe.replace('&', "&amp;").replace('<', "&lt;");
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>Repairs the sound of Windows when it no longer follows the sound card.</Description>
  </RegistrationInfo>
  <Triggers>
    <LogonTrigger>
      <Repetition><Interval>PT10M</Interval></Repetition>
      <Enabled>true</Enabled>
    </LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <GroupId>S-1-5-32-544</GroupId>
      <RunLevel>HighestAvailable</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>5</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{exe}</Command>
      <Arguments>--guard</Arguments>
    </Exec>
  </Actions>
</Task>
"#
    )
}

/// `schtasks`, sans fenetre noire.
fn schtasks(args: &[&str]) -> Result<(), String> {
    const NO_WINDOW: u32 = 0x0800_0000;
    let root = std::env::var_os("SystemRoot").map_or_else(|| r"C:\Windows".into(), PathBuf::from);
    let o = Command::new(root.join("System32").join("schtasks.exe"))
        .args(args)
        .creation_flags(NO_WINDOW)
        .output()
        .map_err(|e| e.to_string())?;
    if o.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&o.stderr).trim().to_string())
    }
}

pub fn is_on() -> bool {
    dir().join(EXE).exists() && schtasks(&["/Query", "/TN", TASK]).is_ok()
}

fn halt() {
    let _ = schtasks(&["/End", "/TN", TASK]);
    // Arrete en pleine reparation, il laisserait Windows sans son.
    let _ = services::start("Audiosrv");
}

/// Pose le gardien (ou le remplace par ce programme-ci) et le lance.
pub fn on() -> Result<(), String> {
    let (dir, me) = (dir(), std::env::current_exe().map_err(|e| e.to_string())?);
    let exe = dir.join(EXE);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    halt();
    if me != exe {
        // Windows garde le fichier un instant apres l'arret.
        let mut r = std::fs::copy(&me, &exe);
        for _ in 0..30 {
            if r.is_ok() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
            r = std::fs::copy(&me, &exe);
        }
        r.map_err(|e| e.to_string())?;
    }
    let xml = dir.join("task.xml");
    let text: Vec<u8> = std::iter::once(0xFEFF)
        .chain(task(&exe.to_string_lossy()).encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect();
    std::fs::write(&xml, text).map_err(|e| e.to_string())?;
    let made = schtasks(&["/Create", "/F", "/TN", TASK, "/XML", &xml.to_string_lossy()]);
    let _ = std::fs::remove_file(&xml);
    made?;
    journal::add(&journal::file(&dir), "on");
    schtasks(&["/Run", "/TN", TASK])
}

/// Le retire, sans rien laisser.
pub fn off() -> Result<(), String> {
    halt();
    schtasks(&["/Delete", "/F", "/TN", TASK])?;
    let dir = dir();
    for f in [dir.join(EXE), journal::file(&dir)] {
        for _ in 0..30 {
            if std::fs::remove_file(&f).is_ok() || !f.exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }
    // Seulement s'il est vide.
    let _ = std::fs::remove_dir(&dir);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_task_runs_this_guard() {
        let t = task(r"C:\R&D\Audio Check.exe");
        assert!(t.contains(r"<Command>C:\R&amp;D\Audio Check.exe</Command>"));
        assert!(t.contains("<Arguments>--guard</Arguments>"));
        assert!(t.contains("PT0S"), "Windows ne l'arrete jamais");
    }
}
