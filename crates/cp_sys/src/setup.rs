//! CE QUE L'INSTALLATEUR DEMANDE A WINDOWS (`cp_setup`) : une fenetre a lui
//! (sa boucle de messages), la compression du systeme (`cabinet.dll`, LZMS),
//! les dossiers connus, un raccourci, une police pour l'utilisateur, et deux
//! questions au registre. Rien ici ne demande de droits d'administrateur.

use std::ffi::{CStr, CString, c_char, c_void};
use std::path::{Path, PathBuf};
use std::ptr::null_mut;

use crate::rui::Msg;
use crate::win::{Hwnd, wide, wide_os};

type Raw = *mut c_void;

// ---------------------------------------------------------------------------
// La fenetre
// ---------------------------------------------------------------------------

#[link(name = "user32")]
unsafe extern "system" {
    fn GetMessageW(m: *mut Msg, h: Raw, a: u32, b: u32) -> i32;
    fn TranslateMessage(m: *const Msg) -> i32;
    fn DispatchMessageW(m: *const Msg) -> isize;
    fn PostQuitMessage(code: i32);
    fn SetProcessDpiAwarenessContext(ctx: isize) -> i32;
    fn SendMessageTimeoutW(
        h: Raw,
        msg: u32,
        wp: usize,
        lp: isize,
        flags: u32,
        ms: u32,
        out: *mut usize,
    ) -> isize;
    fn CreateWindowExW(
        ex: u32,
        class: *const u16,
        title: *const u16,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: Raw,
        menu: Raw,
        instance: Raw,
        param: Raw,
    ) -> Raw;
    fn GetSystemMetrics(i: i32) -> i32;
    fn GetDpiForSystem() -> u32;
    fn AdjustWindowRectExForDpi(r: *mut [i32; 4], style: u32, menu: i32, ex: u32, dpi: u32) -> i32;
    fn SetTimer(h: Raw, id: usize, ms: u32, f: Raw) -> usize;
}

/// Une fenetre a taille fixe au milieu de l'ecran principal, sa barre de titre
/// sombre : `w x h` pixels a 100 %. [`crate::win::register_class`] d'abord.
pub fn open_window(title: &str, w: i32, h: i32) -> Option<Hwnd> {
    const CAPTION_SYSMENU_MINIMIZE: u32 = 0x00C0_0000 | 0x0008_0000 | 0x0002_0000;
    let class = wide(crate::win::CLASS_NAME);
    let t = wide(title);
    // SAFETY: chaines terminees par zero ; `r` est un RECT (quatre i32).
    let hwnd = unsafe {
        let dpi = GetDpiForSystem().max(96);
        let px = |v: i32| v * dpi as i32 / 96;
        let mut r = [0, 0, px(w), px(h)];
        AdjustWindowRectExForDpi(&mut r, CAPTION_SYSMENU_MINIMIZE, 0, 0, dpi);
        let (w, h) = (r[2] - r[0], r[3] - r[1]);
        CreateWindowExW(
            0,
            class.as_ptr(),
            t.as_ptr(),
            CAPTION_SYSMENU_MINIMIZE,
            (GetSystemMetrics(0) - w) / 2,
            (GetSystemMetrics(1) - h) / 2,
            w,
            h,
            null_mut(),
            null_mut(),
            instance() as Raw,
            null_mut(),
        )
    };
    if hwnd.is_null() {
        return None;
    }
    let hwnd = Hwnd(hwnd as isize);
    crate::dark::set_title_bar(hwnd, true);
    crate::win::show(hwnd);
    Some(hwnd)
}

/// Un WM_TIMER toutes les `ms` millisecondes.
pub fn tick(h: Hwnd, ms: u32) {
    // SAFETY: aucune fonction de rappel ; sans effet sur un handle mort.
    unsafe { SetTimer(h.raw(), 1, ms, null_mut()) };
}

/// L'instance de ce programme (pour `win::register_class`).
pub fn instance() -> isize {
    // SAFETY: un nom nul rend le module du programme lui-meme.
    unsafe { GetModuleHandleW(std::ptr::null()) as isize }
}

/// Des pixels vrais sur chaque ecran (avant la premiere fenetre).
pub fn dpi_aware() {
    const PER_MONITOR_V2: isize = -4;
    // SAFETY: une valeur du systeme ; un refus ne change rien.
    unsafe { SetProcessDpiAwarenessContext(PER_MONITOR_V2) };
}

/// Fait tourner les messages jusqu'a [`quit`].
pub fn run_messages() {
    let mut m = Msg {
        hwnd: 0,
        message: 0,
        wp: 0,
        lp: 0,
        time: 0,
        pt_x: 0,
        pt_y: 0,
        private: 0,
    };
    // SAFETY: `m` est a nous ; chaque message rendu par GetMessage est valide.
    unsafe {
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}

/// Arrete [`run_messages`] (sur le meme fil).
pub fn quit() {
    // SAFETY: aucune precondition.
    unsafe { PostQuitMessage(0) };
}

// ---------------------------------------------------------------------------
// La compression du systeme
// ---------------------------------------------------------------------------

#[link(name = "cabinet")]
unsafe extern "system" {
    fn CreateCompressor(algo: u32, alloc: Raw, out: *mut Raw) -> i32;
    fn Compress(h: Raw, src: *const u8, n: usize, dst: *mut u8, cap: usize, got: *mut usize)
    -> i32;
    fn CloseCompressor(h: Raw) -> i32;
    fn CreateDecompressor(algo: u32, alloc: Raw, out: *mut Raw) -> i32;
    fn Decompress(
        h: Raw,
        src: *const u8,
        n: usize,
        dst: *mut u8,
        cap: usize,
        got: *mut usize,
    ) -> i32;
    fn CloseDecompressor(h: Raw) -> i32;
}

const LZMS: u32 = 5;

/// `src` compresse (LZMS, Windows 8 et apres).
pub fn compress(src: &[u8]) -> Option<Vec<u8>> {
    let mut h = null_mut();
    // SAFETY: sortie a nous.
    if unsafe { CreateCompressor(LZMS, null_mut(), &mut h) } == 0 {
        return None;
    }
    // Un contenu incompressible grossit a peine : de la marge, puis l'exact.
    let mut out = vec![0u8; src.len() + src.len() / 16 + 65536];
    let mut n = 0usize;
    // SAFETY: les deux tampons ont les tailles annoncees ; `h` est vivant.
    let ok = unsafe {
        let ok = Compress(
            h,
            src.as_ptr(),
            src.len(),
            out.as_mut_ptr(),
            out.len(),
            &mut n,
        );
        CloseCompressor(h);
        ok
    };
    if ok == 0 || n > out.len() {
        return None;
    }
    out.truncate(n);
    out.shrink_to_fit();
    Some(out)
}

/// Le contenu de `src`, long de `len` octets exactement ; rien s'il est
/// abime.
pub fn decompress(src: &[u8], len: usize) -> Option<Vec<u8>> {
    let mut h = null_mut();
    // SAFETY: sortie a nous.
    if unsafe { CreateDecompressor(LZMS, null_mut(), &mut h) } == 0 {
        return None;
    }
    let mut out = vec![0u8; len];
    let mut n = 0usize;
    // SAFETY: les deux tampons ont les tailles annoncees ; `h` est vivant.
    let ok = unsafe {
        let ok = Decompress(h, src.as_ptr(), src.len(), out.as_mut_ptr(), len, &mut n);
        CloseDecompressor(h);
        ok
    };
    (ok != 0 && n == len).then_some(out)
}

// ---------------------------------------------------------------------------
// Les dossiers, la place
// ---------------------------------------------------------------------------

#[repr(C)]
struct Guid(u32, u16, u16, [u8; 8]);

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> Raw;
    fn GetDiskFreeSpaceExW(dir: *const u16, mine: *mut u64, total: *mut u64, free: *mut u64)
    -> i32;
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn SHGetKnownFolderPath(id: *const Guid, flags: u32, token: Raw, out: *mut *mut u16) -> i32;
}

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoInitializeEx(reserved: Raw, flags: u32) -> i32;
    fn CoUninitialize();
    fn CoCreateInstance(
        clsid: *const Guid,
        outer: Raw,
        ctx: u32,
        iid: *const Guid,
        out: *mut Raw,
    ) -> i32;
    fn CoTaskMemFree(p: Raw);
}

/// Un dossier de l'utilisateur, la ou Windows l'a mis (un Bureau deplace par
/// OneDrive compris).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Folder {
    Desktop,
    /// Les programmes du menu Demarrer.
    StartMenu,
    Profile,
    LocalAppData,
}

pub fn folder(f: Folder) -> Option<PathBuf> {
    let id = match f {
        Folder::Desktop => Guid(
            0xB4BF_CC3A,
            0xDB2C,
            0x424C,
            [0xB0, 0x29, 0x7F, 0xE9, 0x9A, 0x87, 0xC6, 0x41],
        ),
        Folder::StartMenu => Guid(
            0xA77F_5D77,
            0x2E2B,
            0x44C3,
            [0xA6, 0xA2, 0xAB, 0xA6, 0x01, 0x05, 0x4A, 0x51],
        ),
        Folder::Profile => Guid(
            0x5E6C_858F,
            0x0E22,
            0x4760,
            [0x9A, 0xFE, 0xEA, 0x33, 0x17, 0xB6, 0x71, 0x73],
        ),
        Folder::LocalAppData => Guid(
            0xF1B3_2785,
            0x6FBA,
            0x4FCF,
            [0x9D, 0x55, 0x7B, 0x8E, 0x7F, 0x15, 0x70, 0x91],
        ),
    };
    let mut p: *mut u16 = null_mut();
    // SAFETY: identifiant statique ; la chaine rendue est a liberer.
    unsafe {
        let hr = SHGetKnownFolderPath(&id, 0, null_mut(), &mut p);
        let out = (hr >= 0 && !p.is_null()).then(|| {
            let n = (0..).take_while(|&i| *p.add(i) != 0).count();
            use std::os::windows::ffi::OsStringExt;
            PathBuf::from(std::ffi::OsString::from_wide(std::slice::from_raw_parts(
                p, n,
            )))
        });
        CoTaskMemFree(p as Raw);
        out
    }
}

/// Les octets libres sur le disque de `dir` (un dossier qui existe).
pub fn free_space(dir: &Path) -> Option<u64> {
    let w = wide_os(dir.as_os_str());
    let mut mine = 0u64;
    // SAFETY: chaine terminee par zero ; une seule sortie demandee.
    let ok = unsafe { GetDiskFreeSpaceExW(w.as_ptr(), &mut mine, null_mut(), null_mut()) };
    (ok != 0).then_some(mine)
}

// ---------------------------------------------------------------------------
// Un raccourci
// ---------------------------------------------------------------------------

/// Pose le raccourci `link` (.lnk) vers `target`, lance depuis `dir`.
pub fn shortcut(link: &Path, target: &Path, dir: &Path) -> bool {
    // CLSID_ShellLink, IID_IShellLinkW, IID_IPersistFile.
    const LINK: Guid = Guid(0x0002_1401, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);
    const ISHELLLINK: Guid = Guid(0x0002_14F9, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);
    const IPERSISTFILE: Guid = Guid(0x0000_010B, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);
    type Query = unsafe extern "system" fn(Raw, *const Guid, *mut Raw) -> i32;
    type Release = unsafe extern "system" fn(Raw) -> u32;
    type SetStr = unsafe extern "system" fn(Raw, *const u16) -> i32;
    type Save = unsafe extern "system" fn(Raw, *const u16, i32) -> i32;
    // La methode `i` de la table d'un objet COM.
    //
    // SAFETY (de l'appelant) : `o` est vivant, sa table a plus de `i` entrees.
    unsafe fn method(o: Raw, i: usize) -> *const c_void {
        // SAFETY: un objet COM commence par un pointeur vers sa table.
        unsafe { *(*(o as *const *const *const c_void)).add(i) }
    }
    let (link, target, dir) = (
        wide_os(link.as_os_str()),
        wide_os(target.as_os_str()),
        wide_os(dir.as_os_str()),
    );
    // SAFETY: les entrees de IShellLinkW (SetWorkingDirectory 9, SetPath 20)
    // et de IPersistFile (Save 6), des chaines terminees par zero ; chaque
    // objet rendu est relache, COM rendu s'il a ete pris.
    unsafe {
        let com = CoInitializeEx(null_mut(), 2);
        let mut sl: Raw = null_mut();
        let mut ok = false;
        if CoCreateInstance(&LINK, null_mut(), 1, &ISHELLLINK, &mut sl) >= 0 && !sl.is_null() {
            let path: SetStr = std::mem::transmute(method(sl, 20));
            let work: SetStr = std::mem::transmute(method(sl, 9));
            let query: Query = std::mem::transmute(method(sl, 0));
            let mut pf: Raw = null_mut();
            if path(sl, target.as_ptr()) >= 0
                && work(sl, dir.as_ptr()) >= 0
                && query(sl, &IPERSISTFILE, &mut pf) >= 0
                && !pf.is_null()
            {
                let save: Save = std::mem::transmute(method(pf, 6));
                ok = save(pf, link.as_ptr(), 1) >= 0;
                let rel: Release = std::mem::transmute(method(pf, 2));
                rel(pf);
            }
            let rel: Release = std::mem::transmute(method(sl, 2));
            rel(sl);
        }
        if com >= 0 {
            CoUninitialize();
        }
        ok
    }
}

// ---------------------------------------------------------------------------
// Le registre : les polices de l'utilisateur, les pilotes ASIO
// ---------------------------------------------------------------------------

const HKCU: Raw = 0x8000_0001_u32 as i32 as isize as Raw;
const HKLM: Raw = 0x8000_0002_u32 as i32 as isize as Raw;
const FONTS: &str = r"Software\Microsoft\Windows NT\CurrentVersion\Fonts";

#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegOpenKeyExW(root: Raw, sub: *const u16, opt: u32, access: u32, out: *mut Raw) -> i32;
    fn RegCreateKeyW(root: Raw, sub: *const u16, out: *mut Raw) -> i32;
    fn RegSetValueExW(k: Raw, name: *const u16, r: u32, ty: u32, data: *const u8, n: u32) -> i32;
    fn RegQueryValueExW(
        k: Raw,
        name: *const u16,
        r: Raw,
        ty: *mut u32,
        data: *mut u8,
        n: *mut u32,
    ) -> i32;
    fn RegCloseKey(k: Raw) -> i32;
    fn RegEnumValueW(
        k: Raw,
        i: u32,
        name: *mut u16,
        name_len: *mut u32,
        r: Raw,
        ty: *mut u32,
        data: *mut u8,
        n: *mut u32,
    ) -> i32;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn AddFontResourceW(file: *const u16) -> i32;
}

const KEY_READ: u32 = 0x2_0019;

fn open_key(root: Raw, sub: &str) -> Option<Raw> {
    let sub = wide(sub);
    let mut k = null_mut();
    // SAFETY: chaine terminee par zero, sortie a nous.
    (unsafe { RegOpenKeyExW(root, sub.as_ptr(), 0, KEY_READ, &mut k) } == 0).then_some(k)
}

/// Le pilote ASIO `name` est-il installe sur ce PC ?
pub fn has_asio(name: &str) -> bool {
    match open_key(HKLM, &format!(r"SOFTWARE\ASIO\{name}")) {
        Some(k) => {
            // SAFETY: la cle ouverte juste au-dessus.
            unsafe { RegCloseKey(k) };
            true
        }
        None => false,
    }
}

/// Windows connait-il deja la police `name` (« Fira Sans Bold (TrueType) »),
/// pour cet utilisateur ou pour tous ?
pub fn has_font(name: &str) -> bool {
    let value = wide(name);
    [HKCU, HKLM].into_iter().any(|root| {
        let Some(k) = open_key(root, FONTS) else {
            return false;
        };
        // SAFETY: cle ouverte, aucune donnee demandee (elle existe ou non).
        unsafe {
            let r = RegQueryValueExW(
                k,
                value.as_ptr(),
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
            );
            RegCloseKey(k);
            r == 0
        }
    })
}

/// Ecrit le texte `data` sous la cle `sub` de l'utilisateur (`name` vide : la
/// valeur par defaut de la cle).
fn set_text(sub: &str, name: &str, data: &[u16]) -> bool {
    let (sub, name) = (wide(sub), wide(name));
    let mut k = null_mut();
    // SAFETY: chaines terminees par zero ; REG_SZ (1), sa taille en octets,
    // le zero compris ; la cle est refermee.
    unsafe {
        if RegCreateKeyW(HKCU, sub.as_ptr(), &mut k) != 0 {
            return false;
        }
        let r = RegSetValueExW(
            k,
            name.as_ptr(),
            0,
            1,
            data.as_ptr() as *const u8,
            (data.len() * 2) as u32,
        );
        RegCloseKey(k);
        r == 0
    }
}

/// Installe pour cet utilisateur la police `file`, sous le nom `name`.
pub fn add_font(name: &str, file: &Path) -> bool {
    let data = wide_os(file.as_os_str());
    // SAFETY: chaine terminee par zero.
    set_text(FONTS, name, &data) && unsafe { AddFontResourceW(data.as_ptr()) } > 0
}

/// Les polices que Windows connait : (nom, fichier). Celles de l'utilisateur
/// d'abord, avec leur chemin entier ; celles de tous ensuite.
pub fn fonts() -> Vec<(String, PathBuf, bool)> {
    let all = std::env::var_os("SystemRoot")
        .map(|r| PathBuf::from(r).join("Fonts"))
        .unwrap_or_default();
    let mut out = Vec::new();
    for (root, mine) in [(HKCU, true), (HKLM, false)] {
        let Some(k) = open_key(root, FONTS) else {
            continue;
        };
        for i in 0.. {
            let (mut name, mut data) = ([0u16; 512], [0u16; 1024]);
            let (mut n, mut m) = (512u32, 2048u32);
            // SAFETY: les deux tampons ont les tailles annoncees (en unites
            // pour le nom, en octets pour la valeur).
            let r = unsafe {
                RegEnumValueW(
                    k,
                    i,
                    name.as_mut_ptr(),
                    &mut n,
                    null_mut(),
                    null_mut(),
                    data.as_mut_ptr() as *mut u8,
                    &mut m,
                )
            };
            if r != 0 {
                break;
            }
            let end = data.iter().position(|&c| c == 0).unwrap_or(0);
            let file = PathBuf::from(String::from_utf16_lossy(&data[..end]));
            out.push((
                String::from_utf16_lossy(&name[..(n as usize).min(512)]),
                if file.is_absolute() {
                    file
                } else {
                    all.join(file)
                },
                mine,
            ));
        }
        // SAFETY: la cle ouverte plus haut.
        unsafe { RegCloseKey(k) };
    }
    out
}

/// Ouvre les fichiers `ext` (« .rpp ») par `exe`, pour cet utilisateur, si
/// aucun programme ne s'en occupe deja.
pub fn associate(ext: &str, kind: &str, exe: &Path) -> bool {
    const HKCR: Raw = 0x8000_0000_u32 as i32 as isize as Raw;
    if let Some(k) = open_key(HKCR, ext) {
        // SAFETY: la cle ouverte juste au-dessus.
        unsafe { RegCloseKey(k) };
        return false;
    }
    let exe = exe.display();
    set_text(
        &format!(r"Software\Classes\{kind}\shell\open\command"),
        "",
        &wide(&format!("\"{exe}\" \"%1\"")),
    ) && set_text(
        &format!(r"Software\Classes\{kind}\DefaultIcon"),
        "",
        &wide(&format!("\"{exe}\",0")),
    ) && set_text(&format!(r"Software\Classes\{ext}"), "", &wide(kind))
}

/// Dit aux programmes ouverts que des polices sont arrivees.
pub fn fonts_changed() {
    const HWND_BROADCAST: isize = 0xffff;
    const WM_FONTCHANGE: u32 = 0x001D;
    const SMTO_ABORTIFHUNG: u32 = 2;
    let mut out = 0usize;
    // SAFETY: un message sans pointeur, borne a 200 ms par fenetre.
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST as Raw,
            WM_FONTCHANGE,
            0,
            0,
            SMTO_ABORTIFHUNG,
            200,
            &mut out,
        );
    }
}

// ---------------------------------------------------------------------------
// SQLite (celui de Windows) : le registre de ReaPack
// ---------------------------------------------------------------------------

type OnRow =
    unsafe extern "C" fn(*mut c_void, i32, *const *const c_char, *const *const c_char) -> i32;

#[link(name = "winsqlite3", kind = "raw-dylib")]
unsafe extern "C" {
    fn sqlite3_open_v2(file: *const c_char, out: *mut Raw, flags: i32, vfs: *const c_char) -> i32;
    fn sqlite3_exec(
        db: Raw,
        sql: *const c_char,
        row: Option<OnRow>,
        user: *mut c_void,
        err: *mut *mut c_char,
    ) -> i32;
    fn sqlite3_close(db: Raw) -> i32;
}

unsafe extern "C" fn push_row(
    user: *mut c_void,
    n: i32,
    values: *const *const c_char,
    _names: *const *const c_char,
) -> i32 {
    // SAFETY: `user` est le vecteur de [`sql`], vivant pendant l'appel ;
    // SQLite donne `n` chaines terminees par zero (ou nulles).
    unsafe {
        let rows = &mut *(user as *mut Vec<Vec<String>>);
        rows.push(
            (0..n as usize)
                .map(|i| match *values.add(i) {
                    p if p.is_null() => String::new(),
                    p => CStr::from_ptr(p).to_string_lossy().into_owned(),
                })
                .collect(),
        );
    }
    0
}

/// Joue `script` sur la base `db` (qui doit exister) et rend les lignes lues.
/// `write` faux : la base ne change pas.
pub fn sql(db: &Path, script: &str, write: bool) -> Option<Vec<Vec<String>>> {
    const READONLY: i32 = 1;
    const READWRITE: i32 = 2;
    let file = CString::new(db.to_str()?).ok()?;
    let script = CString::new(script).ok()?;
    let mut h = null_mut();
    let mut rows: Vec<Vec<String>> = Vec::new();
    // SAFETY: chaines terminees par zero ; `rows` survit a l'appel ; la base
    // se ferme meme si elle ne s'est pas ouverte (regle de SQLite).
    let ok = unsafe {
        let flags = if write { READWRITE } else { READONLY };
        let ok = sqlite3_open_v2(file.as_ptr(), &mut h, flags, std::ptr::null()) == 0
            && sqlite3_exec(
                h,
                script.as_ptr(),
                Some(push_row),
                &mut rows as *mut Vec<Vec<String>> as *mut c_void,
                null_mut(),
            ) == 0;
        sqlite3_close(h);
        ok
    };
    ok.then_some(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_system_codec_gives_back_every_byte() {
        let text = b"CP Studio, encore et encore. ".repeat(4000);
        let mut x = 1u32;
        let noise: Vec<u8> = (0..200_000)
            .map(|_| {
                x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (x >> 24) as u8
            })
            .collect();
        for src in [&text[..], &noise[..], b"x"] {
            let c = compress(src).expect("compresse");
            assert_eq!(decompress(&c, src.len()).as_deref(), Some(src));
        }
        let mut c = compress(&text).unwrap();
        assert!(c.len() < text.len() / 50);
        // Abime ou d'une autre taille : refuse, jamais un contenu faux.
        assert_eq!(decompress(&c, text.len() - 1), None);
        let n = c.len();
        c.truncate(n / 2);
        assert_eq!(decompress(&c, text.len()), None);
    }

    #[test]
    fn the_known_folders_exist() {
        let env = |k: &str| PathBuf::from(std::env::var_os(k).unwrap());
        assert_eq!(folder(Folder::Profile), Some(env("USERPROFILE")));
        assert_eq!(folder(Folder::LocalAppData), Some(env("LOCALAPPDATA")));
        let menu = folder(Folder::StartMenu).expect("le menu Demarrer");
        assert!(menu.starts_with(env("APPDATA")), "{}", menu.display());
        assert!(menu.is_dir());
        assert!(folder(Folder::Desktop).expect("le Bureau").is_dir());
        assert!(free_space(&folder(Folder::Profile).unwrap()).unwrap() > 0);
    }

    #[test]
    fn the_fonts_of_windows_are_listed_with_their_files() {
        let f = fonts();
        let segoe = f
            .iter()
            .find(|f| f.0 == "Segoe UI (TrueType)")
            .expect("Segoe UI");
        assert!(segoe.1.is_file(), "{}", segoe.1.display());
        assert!(has_font("Segoe UI (TrueType)"));
        assert!(!has_font("Une police absente (TrueType)"));
        assert!(!has_asio("Un pilote absent"));
    }

    #[test]
    fn a_shortcut_is_a_file_that_names_its_target() {
        let dir = std::env::temp_dir().join("cp_setup_link");
        std::fs::create_dir_all(&dir).unwrap();
        let link = dir.join("Essai.lnk");
        let target = std::env::current_exe().unwrap();
        assert!(shortcut(&link, &target, &dir));
        let b = std::fs::read(&link).unwrap();
        let name = target.file_name().unwrap().to_string_lossy().to_string();
        let w: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert!(b.windows(w.len()).any(|x| x == w));
        std::fs::remove_file(&link).unwrap();
    }
}
