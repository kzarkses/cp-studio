//! LES PROGRAMMES OUVERTS : leur nom, leur numero, depuis quand.

use std::ffi::c_void;

type Raw = *mut c_void;

/// PROCESSENTRY32W.
#[repr(C)]
struct Entry {
    size: u32,
    usage: u32,
    pid: u32,
    heap: usize,
    module: u32,
    threads: u32,
    parent: u32,
    priority: i32,
    flags: u32,
    exe: [u16; 260],
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateToolhelp32Snapshot(what: u32, pid: u32) -> Raw;
    fn Process32FirstW(h: Raw, e: *mut Entry) -> i32;
    fn Process32NextW(h: Raw, e: *mut Entry) -> i32;
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Raw;
    fn GetProcessTimes(
        h: Raw,
        made: *mut u64,
        ended: *mut u64,
        kernel: *mut u64,
        user: *mut u64,
    ) -> i32;
    fn GetSystemTimeAsFileTime(t: *mut u64);
    fn CloseHandle(h: Raw) -> i32;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proc {
    pub pid: u32,
    /// Le nom de son fichier (`reaper.exe`).
    pub name: String,
}

/// Tous les programmes ouverts.
pub fn all() -> Vec<Proc> {
    const PROCESSES: u32 = 2;
    let mut out = Vec::new();
    let mut e = Entry {
        size: size_of::<Entry>() as u32,
        usage: 0,
        pid: 0,
        heap: 0,
        module: 0,
        threads: 0,
        parent: 0,
        priority: 0,
        flags: 0,
        exe: [0; 260],
    };
    // SAFETY: la photo est prise puis fermee ici ; `e.size` dit a Windows la
    // taille de la sortie.
    unsafe {
        let h = CreateToolhelp32Snapshot(PROCESSES, 0);
        if h as isize == -1 {
            return out;
        }
        let mut more = Process32FirstW(h, &mut e);
        while more != 0 {
            let n = e.exe.iter().position(|&c| c == 0).unwrap_or(e.exe.len());
            out.push(Proc {
                pid: e.pid,
                name: String::from_utf16_lossy(&e.exe[..n]),
            });
            more = Process32NextW(h, &mut e);
        }
        CloseHandle(h);
    }
    out
}

/// Depuis combien de secondes ce programme est ouvert.
pub fn age(pid: u32) -> Option<f64> {
    const LIMITED: u32 = 0x1000;
    let (mut made, mut now, mut x) = (0u64, 0u64, [0u64; 3]);
    let [a, b, c] = &mut x;
    // SAFETY: la poignee est fermee ici, les sorties sont a nous.
    unsafe {
        let h = OpenProcess(LIMITED, 0, pid);
        if h.is_null() {
            return None;
        }
        let ok = GetProcessTimes(h, &mut made, a, b, c);
        CloseHandle(h);
        if ok == 0 {
            return None;
        }
        GetSystemTimeAsFileTime(&mut now);
    }
    Some(now.saturating_sub(made) as f64 / 1e7)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_program_is_in_the_list() {
        let me = std::process::id();
        let exe = std::env::current_exe().unwrap();
        let p = all().into_iter().find(|p| p.pid == me).unwrap();
        assert_eq!(p.name, exe.file_name().unwrap().to_string_lossy());
        assert!(age(me).unwrap() < 3600.0);
        assert_eq!(age(0), None);
    }
}
