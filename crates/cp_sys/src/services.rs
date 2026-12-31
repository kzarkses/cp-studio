//! LES SERVICES DE WINDOWS : relancer celui du son (droits d'administrateur).

use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

use crate::win::wide;

type Raw = *mut c_void;

/// SERVICE_STATUS.
#[repr(C)]
#[derive(Default)]
struct Status {
    kind: u32,
    state: u32,
    accepted: u32,
    exit: u32,
    specific: u32,
    checkpoint: u32,
    hint: u32,
}

/// ENUM_SERVICE_STATUSW.
#[repr(C)]
struct Entry {
    name: *const u16,
    display: *const u16,
    status: Status,
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn OpenSCManagerW(machine: *const u16, db: *const u16, access: u32) -> Raw;
    fn OpenServiceW(scm: Raw, name: *const u16, access: u32) -> Raw;
    fn CloseServiceHandle(h: Raw) -> i32;
    fn ControlService(h: Raw, what: u32, out: *mut Status) -> i32;
    fn QueryServiceStatus(h: Raw, out: *mut Status) -> i32;
    fn StartServiceW(h: Raw, n: u32, args: *const *const u16) -> i32;
    fn EnumDependentServicesW(
        h: Raw,
        state: u32,
        out: *mut Entry,
        bytes: u32,
        need: *mut u32,
        n: *mut u32,
    ) -> i32;
}

const STOPPED: u32 = 1;
const RUNNING: u32 = 4;
/// Windows n'arrete ni ne lance rien plus lentement que ca.
const LONG: Duration = Duration::from_secs(20);

fn last() -> u32 {
    std::io::Error::last_os_error()
        .raw_os_error()
        .unwrap_or(1)
        .unsigned_abs()
}

struct Handle(Raw);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: ouvert par nous, ferme une fois.
        unsafe { CloseServiceHandle(self.0) };
    }
}

struct Service {
    h: Handle,
    /// Tenu tant que le service l'est.
    _scm: Handle,
}

impl Service {
    fn open(name: &str) -> Result<Service, u32> {
        const CONNECT: u32 = 1;
        /// Lire l'etat, lister les dependants, lancer, arreter.
        const ACCESS: u32 = 0x04 | 0x08 | 0x10 | 0x20;
        let w = wide(name);
        // SAFETY: chaines nulles (ce PC, la base courante) ou terminees par
        // zero ; chaque poignee recue est fermee par `Handle`.
        unsafe {
            let scm = OpenSCManagerW(null(), null(), CONNECT);
            if scm.is_null() {
                return Err(last());
            }
            let scm = Handle(scm);
            let h = OpenServiceW(scm.0, w.as_ptr(), ACCESS);
            if h.is_null() {
                return Err(last());
            }
            Ok(Service {
                h: Handle(h),
                _scm: scm,
            })
        }
    }

    fn state(&self) -> u32 {
        let mut s = Status::default();
        // SAFETY: une poignee ouverte, une sortie a nous.
        unsafe { QueryServiceStatus(self.h.0, &mut s) };
        s.state
    }

    fn wait(&self, want: u32) -> Result<(), u32> {
        const TIMEOUT: u32 = 1460;
        let t = Instant::now();
        while self.state() != want {
            if t.elapsed() > LONG {
                return Err(TIMEOUT);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        Ok(())
    }

    fn stop(&self) -> Result<(), u32> {
        const STOP: u32 = 1;
        const NOT_ACTIVE: u32 = 1062;
        let mut s = Status::default();
        // SAFETY: une poignee ouverte, une sortie a nous.
        if unsafe { ControlService(self.h.0, STOP, &mut s) } == 0 {
            match last() {
                NOT_ACTIVE => return Ok(()),
                e => return Err(e),
            }
        }
        self.wait(STOPPED)
    }

    fn start(&self) -> Result<(), u32> {
        const ALREADY: u32 = 1056;
        // SAFETY: une poignee ouverte, aucun argument.
        if unsafe { StartServiceW(self.h.0, 0, null()) } == 0 {
            match last() {
                ALREADY => {}
                e => return Err(e),
            }
        }
        self.wait(RUNNING)
    }

    /// Les services lances qui ont besoin de celui-ci.
    fn needed_by(&self) -> Vec<String> {
        const ACTIVE: u32 = 1;
        let (mut need, mut n) = (0u32, 0u32);
        // SAFETY: d'abord la taille, puis la liste dans un tampon de cette
        // taille, aligne comme `Entry` ; les noms pointent dans ce tampon.
        unsafe {
            EnumDependentServicesW(self.h.0, ACTIVE, null_mut(), 0, &mut need, &mut n);
            if need == 0 {
                return Vec::new();
            }
            let mut b = vec![0u64; (need as usize).div_ceil(8)];
            let p = b.as_mut_ptr().cast::<Entry>();
            let size = (b.len() * 8) as u32;
            if EnumDependentServicesW(self.h.0, ACTIVE, p, size, &mut need, &mut n) == 0 {
                return Vec::new();
            }
            std::slice::from_raw_parts(p, n as usize)
                .iter()
                .map(|e| {
                    let mut k = 0;
                    while *e.name.add(k) != 0 {
                        k += 1;
                    }
                    String::from_utf16_lossy(std::slice::from_raw_parts(e.name, k))
                })
                .collect()
        }
    }
}

/// Lance un service, s'il ne l'est pas.
pub fn start(name: &str) -> Result<(), u32> {
    Service::open(name)?.start()
}

/// Arrete un service (et ceux qui en dependent), attend `rest`, relance tout.
/// Quoi qu'il arrive a l'arret, le service est relance.
pub fn restart(name: &str, rest: Duration) -> Result<(), u32> {
    let s = Service::open(name)?;
    let others = s.needed_by();
    for o in &others {
        let _ = Service::open(o).and_then(|o| o.stop());
    }
    let stopped = s.stop();
    if stopped.is_ok() {
        std::thread::sleep(rest);
    }
    let mut r = s.start();
    for _ in 0..4 {
        if r.is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_secs(1));
        r = s.start();
    }
    for o in &others {
        let _ = start(o);
    }
    stopped.and(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_layout_is_the_one_of_windows() {
        assert_eq!(size_of::<Status>(), 28);
        assert_eq!(size_of::<Entry>(), 48);
    }

    #[test]
    fn an_unknown_service_is_refused() {
        // 1060 : il n'existe pas.
        assert_eq!(start("cp_nothing_here").err(), Some(1060));
    }
}
