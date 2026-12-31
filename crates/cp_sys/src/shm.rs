//! UNE MEMOIRE PARTAGEE DANS LE PROCESSUS DE REAPER (21 decembre) : une
//! « section » de Windows nommee (`CreateFileMappingW` sur le fichier
//! d'echange), que deux DLL de REAPER ouvrent par le meme nom et voient
//! chacune par sa vue (le module de CP Studio et le plugin « CP Source »).
//! Le premier qui l'ouvre la cree, mise a zero ; les suivants trouvent la
//! meme. Elle vit tant qu'une vue au moins est ouverte.
//!
//! On ne la voit que comme des cases de 64 bits atomiques ([`Shared::words`]) :
//! deux fils, deux DLL, sans verrou. Le nom porte le numero du processus :
//! deux REAPER ne se melangent jamais.

use std::sync::atomic::AtomicU64;

type Handle = *mut core::ffi::c_void;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateFileMappingW(
        file: Handle,
        attrs: *mut core::ffi::c_void,
        protect: u32,
        size_high: u32,
        size_low: u32,
        name: *const u16,
    ) -> Handle;
    fn OpenFileMappingW(access: u32, inherit: i32, name: *const u16) -> Handle;
    fn MapViewOfFile(
        map: Handle,
        access: u32,
        off_high: u32,
        off_low: u32,
        bytes: usize,
    ) -> *mut core::ffi::c_void;
    fn UnmapViewOfFile(base: *const core::ffi::c_void) -> i32;
    fn CloseHandle(h: Handle) -> i32;
    fn GetCurrentProcessId() -> u32;
}

const INVALID_HANDLE_VALUE: Handle = -1isize as Handle;
const PAGE_READWRITE: u32 = 0x04;
const FILE_MAP_ALL_ACCESS: u32 = 0x000F_001F;
const FILE_MAP_READ_WRITE: u32 = 0x0006;

/// Une memoire partagee ouverte : sa section et sa vue (fermees quand elle
/// tombe).
pub struct Shared {
    map: Handle,
    view: *mut core::ffi::c_void,
    words: usize,
}

// SAFETY: la vue n'est lue et ecrite que par des atomiques ; la section et
// la vue se ferment une seule fois (Drop). Les envoyer ou les partager entre
// fils est sur.
unsafe impl Send for Shared {}
// SAFETY: voir ci-dessus.
unsafe impl Sync for Shared {}

/// Le numero du processus (le nom d'une memoire de ce processus).
pub fn process_id() -> u32 {
    // SAFETY: sans argument, ne peut pas echouer.
    unsafe { GetCurrentProcessId() }
}

impl Shared {
    /// Ouvre (ou cree, mise a zero) la memoire `name` de `words` cases de 64
    /// bits. `None` si Windows refuse.
    pub fn open(name: &str, words: usize) -> Option<Shared> {
        let bytes = words.checked_mul(8)?;
        if bytes == 0 || bytes > u32::MAX as usize {
            return None;
        }
        let wide: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
        // SAFETY: le fichier d'echange (INVALID_HANDLE_VALUE), un nom termine
        // par zero, une taille non nulle.
        let map = unsafe {
            CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                std::ptr::null_mut(),
                PAGE_READWRITE,
                0,
                bytes as u32,
                wide.as_ptr(),
            )
        };
        Shared::view(map, FILE_MAP_ALL_ACCESS, words)
    }

    /// Ouvre la memoire `name` si quelqu'un l'a deja creee, dans ce processus
    /// ou un autre. Ne la cree jamais.
    pub fn existing(name: &str, words: usize) -> Option<Shared> {
        let wide: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
        // SAFETY: un nom termine par zero.
        let map = unsafe { OpenFileMappingW(FILE_MAP_READ_WRITE, 0, wide.as_ptr()) };
        Shared::view(map, FILE_MAP_READ_WRITE, words)
    }

    /// La vue d'une section (nulle : `None`), qu'elle prend en charge.
    fn view(map: Handle, access: u32, words: usize) -> Option<Shared> {
        if map.is_null() {
            return None;
        }
        // SAFETY: une section valide ; Windows refuse une vue plus grande
        // qu'elle.
        let view = unsafe { MapViewOfFile(map, access, 0, 0, words * 8) };
        if view.is_null() {
            // SAFETY: la section ouverte juste avant.
            unsafe { CloseHandle(map) };
            return None;
        }
        Some(Shared { map, view, words })
    }

    /// Ses cases : des atomiques de 64 bits (la vue est alignee sur une
    /// page).
    pub fn words(&self) -> &[AtomicU64] {
        // SAFETY: la vue fait `words` x 8 octets, alignee sur une page,
        // vivante tant que `self` l'est ; AtomicU64 a la disposition de u64
        // et n'y est accede que de facon atomique (ici comme dans l'autre
        // DLL).
        unsafe { std::slice::from_raw_parts(self.view as *const AtomicU64, self.words) }
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        // SAFETY: la vue et la section ouvertes par `open`, fermees une fois.
        unsafe {
            UnmapViewOfFile(self.view);
            CloseHandle(self.map);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;

    #[test]
    fn two_views_of_one_name_share_their_words() {
        let name = format!("Local\\cp_sys_shm_test_{}", process_id());
        let a = Shared::open(&name, 1024).unwrap();
        let b = Shared::open(&name, 1024).unwrap();
        assert_eq!(a.words().len(), 1024);
        // Creee mise a zero.
        assert!(a.words().iter().all(|w| w.load(Ordering::SeqCst) == 0));
        a.words()[17].store(0xC0FFEE, Ordering::SeqCst);
        assert_eq!(b.words()[17].load(Ordering::SeqCst), 0xC0FFEE);
        // Un fil ecrit, l'autre voit.
        let t = std::thread::spawn(move || {
            b.words()[3].store(42, Ordering::SeqCst);
        });
        t.join().unwrap();
        assert_eq!(a.words()[3].load(Ordering::SeqCst), 42);
        // L'ouvrir sans la creer : la meme, jamais une neuve.
        let d = Shared::existing(&name, 1024).unwrap();
        assert_eq!(d.words()[3].load(Ordering::SeqCst), 42);
        assert!(Shared::existing(&format!("{name}_absente"), 16).is_none());
        assert!(Shared::existing(&name, 1 << 20).is_none(), "trop grande");
        // Un autre nom : une autre memoire.
        let c = Shared::open(&format!("{name}_autre"), 16).unwrap();
        assert_eq!(c.words()[3].load(Ordering::SeqCst), 0);
    }
}
