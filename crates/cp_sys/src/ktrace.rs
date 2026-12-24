//! QUI TIENT LES COEURS : une trace du noyau (ETW), pour Audio Check.
//!
//! Une interruption et sa suite (« DPC ») passent avant tous les fils : tant
//! qu'un pilote y travaille, rien d'autre ne tourne sur ce coeur. Windows sait
//! dater chacune ; [`record`] le lui demande pendant quelques secondes (droits
//! d'administrateur), [`read`] rend chaque passage : quel pilote, quel coeur,
//! combien de temps.
//!
//! Une session a nous (`SYSTEM_LOGGER_MODE`, Windows 8) : celle du noyau
//! (« NT Kernel Logger »), unique, reste aux autres outils.

use std::ffi::c_void;
use std::path::Path;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::guard;
use crate::win::{last_error, wide, wide_os};

type Raw = *mut c_void;

#[link(name = "advapi32")]
unsafe extern "system" {
    fn StartTraceW(h: *mut u64, name: *const u16, p: *mut u8) -> u32;
    fn ControlTraceW(h: u64, name: *const u16, p: *mut u8, code: u32) -> u32;
    fn OpenTraceW(f: *mut u8) -> u64;
    fn ProcessTrace(h: *const u64, n: u32, a: Raw, b: Raw) -> u32;
    fn CloseTrace(h: u64) -> u32;
}

/// Un passage d'un pilote sur un coeur.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hold {
    /// Le debut, en secondes depuis le debut de la trace.
    pub at: f64,
    pub us: f32,
    pub cpu: u16,
    /// L'interruption elle-meme (sinon, sa suite).
    pub isr: bool,
    /// Le pilote, dans [`Trace::drivers`].
    pub driver: u16,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Trace {
    pub secs: f64,
    pub holds: Vec<Hold>,
    /// Les pilotes vus, par nom de fichier. Le premier est « ? ».
    pub drivers: Vec<String>,
}

const NAME: &str = "Audio Check";
/// Le nom de notre session, pour Windows (un GUID a nous).
const SESSION: [u8; 16] = [
    0x5e, 0x1b, 0x7a, 0xc4, 0x90, 0x2d, 0x4f, 0x46, 0x8b, 0x31, 0x0c, 0x6d, 0x52, 0xe8, 0xa7, 0x19,
];
const PROPS: usize = 120;
const ALREADY_EXISTS: u32 = 183;

/// Un tampon aligne pour une structure de Windows, lu et ecrit par decalage.
struct Block(Vec<u64>);

impl Block {
    fn new(bytes: usize) -> Block {
        Block(vec![0; bytes.div_ceil(8)])
    }
    fn ptr(&mut self) -> *mut u8 {
        self.0.as_mut_ptr().cast()
    }
    fn bytes(&mut self) -> &mut [u8] {
        let n = self.0.len() * 8;
        // SAFETY: les octets d'un Vec<u64> initialise, emprunte avec lui.
        unsafe { std::slice::from_raw_parts_mut(self.ptr(), n) }
    }
    fn put(&mut self, at: usize, v: &[u8]) {
        self.bytes()[at..at + v.len()].copy_from_slice(v);
    }
    fn u32(&mut self, at: usize, v: u32) {
        self.put(at, &v.to_le_bytes());
    }
}

/// `EVENT_TRACE_PROPERTIES` (120 octets), puis les deux noms.
fn properties(file: &[u16]) -> Block {
    let name = wide(NAME);
    let (nl, fl) = (name.len() * 2, file.len() * 2);
    let total = PROPS + nl + fl;
    let mut b = Block::new(total);
    b.u32(0, total as u32);
    b.put(24, &SESSION);
    b.u32(40, 1); // l'horloge de haute precision
    b.u32(44, 0x0002_0000); // WNODE_FLAG_TRACED_GUID
    b.u32(48, 256); // tampons de 256 Ko
    b.u32(52, 16);
    b.u32(56, 96);
    b.u32(64, 0x0000_0001 | 0x0200_0000); // fichier, session systeme a nous
    b.u32(72, 0x4 | 0x20 | 0x40); // images chargees, DPC, interruptions
    b.u32(112, (PROPS + nl) as u32);
    b.u32(116, PROPS as u32);
    let raw: Vec<u8> = file.iter().flat_map(|c| c.to_le_bytes()).collect();
    b.put(PROPS + nl, &raw);
    b
}

fn stop() -> u32 {
    let name = wide(NAME);
    let mut p = properties(&[0]);
    // SAFETY: nom termine par zero, bloc de proprietes de la taille annoncee.
    unsafe { ControlTraceW(0, name.as_ptr(), p.ptr(), 1) }
}

/// Arrete notre session quoi qu'il arrive.
struct Running;

impl Drop for Running {
    fn drop(&mut self) {
        stop();
    }
}

/// Enregistre dans `file` pendant `len`, ou jusqu'a `halt`. L'erreur est celle
/// de Windows (5 : il faut les droits d'administrateur).
pub fn record(file: &Path, len: Duration, halt: &AtomicBool) -> Result<(), u32> {
    let name = wide(NAME);
    let path = wide_os(file.as_os_str());
    let start = || {
        let mut h = 0u64;
        let mut p = properties(&path);
        // SAFETY: nom termine par zero ; le bloc porte sa taille, et les
        // decalages de ses deux noms sont dedans.
        unsafe { StartTraceW(&mut h, name.as_ptr(), p.ptr()) }
    };
    let mut r = start();
    if r == ALREADY_EXISTS {
        // La notre, laissee par un essai interrompu.
        stop();
        r = start();
    }
    if r != 0 {
        return Err(r);
    }
    let _run = Running;
    let t0 = Instant::now();
    while t0.elapsed() < len && !halt.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// La lecture
// ---------------------------------------------------------------------------

/// Les classes d'evenements du noyau (GUID, tels qu'en memoire).
const PERF_INFO: [u8; 16] = guid(
    0xce1d_bfb4,
    0x137e,
    0x4da6,
    [0x87, 0xb0, 0x3f, 0x59, 0xaa, 0x10, 0x2c, 0xbc],
);
const IMAGE: [u8; 16] = guid(
    0x2cb1_5d1d,
    0x5fc1,
    0x11d2,
    [0xab, 0xe1, 0x00, 0xa0, 0xc9, 0x11, 0xf5, 0x18],
);

const fn guid(a: u32, b: u16, c: u16, d: [u8; 8]) -> [u8; 16] {
    let (a, b, c) = (a.to_le_bytes(), b.to_le_bytes(), c.to_le_bytes());
    [
        a[0], a[1], a[2], a[3], b[0], b[1], c[0], c[1], d[0], d[1], d[2], d[3], d[4], d[5], d[6],
        d[7],
    ]
}

/// Un evenement, deja sorti de la structure de Windows.
struct Event<'a> {
    time: i64,
    class: [u8; 16],
    op: u8,
    cpu: u16,
    data: &'a [u8],
}

struct Raw1 {
    start: i64,
    end: i64,
    addr: u64,
    cpu: u16,
    isr: bool,
}

#[derive(Default)]
struct Reader {
    first: Option<i64>,
    last: i64,
    raw: Vec<Raw1>,
    /// (debut, fin, nom) des pilotes en memoire.
    images: Vec<(u64, u64, String)>,
}

fn u64_at(b: &[u8], i: usize) -> Option<u64> {
    Some(u64::from_le_bytes(b.get(i..i + 8)?.try_into().ok()?))
}

impl Reader {
    fn event(&mut self, e: &Event) {
        let first = *self.first.get_or_insert(e.time);
        self.last = self.last.max(e.time);
        if e.class == PERF_INFO && matches!(e.op, 66..=69) {
            let (Some(s), Some(addr)) = (u64_at(e.data, 0), u64_at(e.data, 8)) else {
                return;
            };
            let start = s as i64;
            // Commence avant la trace : son debut n'est pas connu.
            if start >= first && start <= e.time {
                self.raw.push(Raw1 {
                    start,
                    end: e.time,
                    addr,
                    cpu: e.cpu,
                    isr: e.op == 67,
                });
            }
        } else if e.class == IMAGE {
            let (Some(base), Some(size)) = (u64_at(e.data, 0), u64_at(e.data, 8)) else {
                return;
            };
            // Le noyau seul : les programmes sont dans la moitie basse.
            if base < 0xFFFF_0000_0000_0000 || self.images.iter().any(|i| i.0 == base) {
                return;
            }
            let w: Vec<u16> = e
                .data
                .get(56..)
                .unwrap_or_default()
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .take_while(|&c| c != 0)
                .collect();
            let s = String::from_utf16_lossy(&w);
            let n = s.rsplit('\\').next().unwrap_or_default().to_string();
            self.images.push((base, base.saturating_add(size), n));
        }
    }

    fn finish(mut self, freq: i64) -> Trace {
        let Some(first) = self.first else {
            return Trace::default();
        };
        let f = freq.max(1) as f64;
        self.images.sort_by_key(|i| i.0);
        let mut drivers = vec!["?".to_string()];
        let mut seen = std::collections::HashMap::new();
        let holds = self
            .raw
            .iter()
            .map(|r| {
                let i = self.images.partition_point(|m| m.0 <= r.addr);
                let name = (i > 0 && r.addr < self.images[i - 1].1).then(|| &self.images[i - 1].2);
                let driver = name.map_or(0, |n| {
                    *seen.entry(n.to_lowercase()).or_insert_with(|| {
                        drivers.push(n.clone());
                        (drivers.len() - 1) as u16
                    })
                });
                Hold {
                    at: (r.start - first) as f64 / f,
                    us: ((r.end - r.start) as f64 * 1e6 / f) as f32,
                    cpu: r.cpu,
                    isr: r.isr,
                    driver,
                }
            })
            .collect();
        Trace {
            secs: (self.last - first) as f64 / f,
            holds,
            drivers,
        }
    }
}

/// `EVENT_RECORD` : ses champs, par decalage (x64).
unsafe extern "system" fn on_event(r: *const u8) {
    let _ = guard(|| {
        // SAFETY: Windows passe un EVENT_RECORD valide pendant l'appel ;
        // UserContext est le Reader que `read` garde vivant et n'emprunte pas
        // pendant ProcessTrace, qui appelle ici sur son propre fil.
        unsafe {
            let at = |i: usize| r.add(i);
            let len = at(86).cast::<u16>().read_unaligned() as usize;
            let data = at(96).cast::<*const u8>().read_unaligned();
            let ctx = at(104).cast::<*mut Reader>().read_unaligned();
            if ctx.is_null() {
                return;
            }
            let e = Event {
                time: at(16).cast::<i64>().read_unaligned(),
                class: at(24).cast::<[u8; 16]>().read_unaligned(),
                op: at(45).read(),
                cpu: at(80).cast::<u16>().read_unaligned(),
                data: if data.is_null() {
                    &[]
                } else {
                    std::slice::from_raw_parts(data, len)
                },
            };
            (*ctx).event(&e);
        }
    });
}

/// Relit une trace.
pub fn read(file: &Path) -> Result<Trace, u32> {
    let path = wide_os(file.as_os_str());
    let mut rd = Box::<Reader>::default();
    // EVENT_TRACE_LOGFILEW, 448 octets (x64).
    let mut b = Block::new(448);
    b.put(0, &(path.as_ptr() as u64).to_le_bytes());
    // Evenements au format neuf, dates brutes de l'horloge.
    b.u32(28, 0x1000_0000 | 0x0000_1000);
    b.put(424, &(on_event as *const () as u64).to_le_bytes());
    b.put(440, &(&raw mut *rd as u64).to_le_bytes());
    // SAFETY: le bloc a la taille et la forme d'un EVENT_TRACE_LOGFILEW ; le
    // chemin, la fonction et le Reader vivent jusqu'a CloseTrace.
    let r = unsafe {
        let h = OpenTraceW(b.ptr());
        if h == u64::MAX {
            return Err(last_error());
        }
        let r = ProcessTrace(&h, 1, null_mut(), null_mut());
        CloseTrace(h);
        r
    };
    if r != 0 {
        return Err(r);
    }
    let freq = i64::from_le_bytes(b.bytes()[376..384].try_into().unwrap_or_default());
    Ok(rd.finish(freq))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hold(r: &mut Reader, start: i64, end: i64, addr: u64, op: u8) {
        let mut d = (start as u64).to_le_bytes().to_vec();
        d.extend(addr.to_le_bytes());
        r.event(&Event {
            time: end,
            class: PERF_INFO,
            op,
            cpu: 3,
            data: &d,
        });
    }

    fn image(r: &mut Reader, base: u64, size: u64, path: &str) {
        let mut d = vec![0u8; 56];
        d[..8].copy_from_slice(&base.to_le_bytes());
        d[8..16].copy_from_slice(&size.to_le_bytes());
        d.extend(path.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
        r.event(&Event {
            time: 100,
            class: IMAGE,
            op: 3,
            cpu: 0,
            data: &d,
        });
    }

    #[test]
    fn a_hold_is_named_and_timed() {
        const K: u64 = 0xFFFF_F800_0000_0000;
        let mut r = Reader::default();
        image(&mut r, K, 0x1000, r"\SystemRoot\System32\drivers\a.sys");
        image(&mut r, K + 0x1000, 0x1000, r"\x\nvlddmkm.sys");
        image(&mut r, 0x7FF0_0000, 0x1000, r"\x\program.exe");
        hold(&mut r, 1_000, 21_000, K + 0x1234, 68);
        hold(&mut r, 30_000, 30_010, K + 0x10, 67);
        hold(&mut r, 40_000, 40_010, K + 0x9000, 68);
        let t = r.finish(10_000_000);
        assert_eq!(t.drivers, ["?", "nvlddmkm.sys", "a.sys"]);
        assert_eq!(t.holds.len(), 3);
        assert!((t.holds[0].us - 2000.0).abs() < 0.01);
        assert_eq!((t.holds[0].driver, t.holds[0].cpu), (1, 3));
        assert!(t.holds[1].isr && !t.holds[0].isr);
        assert_eq!(t.holds[2].driver, 0);
    }

    /// Vu le 24 decembre : le premier passage d'une trace portait un debut
    /// d'avant elle, et durait « 99958 secondes ».
    #[test]
    fn a_hold_begun_before_the_trace_is_dropped() {
        let mut r = Reader::default();
        r.event(&Event {
            time: 5_000,
            class: [0; 16],
            op: 0,
            cpu: 0,
            data: &[],
        });
        hold(&mut r, 10, 6_000, 1, 68);
        hold(&mut r, 7_000, 6_500, 1, 68);
        hold(&mut r, 6_000, 6_100, 1, 68);
        assert_eq!(r.finish(1).holds.len(), 1);
    }

    #[test]
    fn a_short_event_is_ignored() {
        let mut r = Reader::default();
        for class in [PERF_INFO, IMAGE] {
            r.event(&Event {
                time: 1,
                class,
                op: 68,
                cpu: 0,
                data: &[0; 9],
            });
        }
        assert!(r.finish(1).holds.is_empty());
    }
}
