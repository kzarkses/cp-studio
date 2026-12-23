//! POSER LE PAQUET. Tout s'ecrit d'abord a cote (`CP Studio.new`), puis prend
//! sa place d'un coup : une installation arretee en route ne casse rien, et
//! celle d'avant est gardee, sous un nom date. Rien n'est jamais efface.

use std::collections::HashSet;
use std::ffi::OsString;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};

use cp_sys::setup as sys;

use crate::fix::{self, Paths, Swap};
use crate::pack::{Pack, Root};

/// Le nom du dossier, des raccourcis et de la fenetre.
pub const NAME: &str = "CP Studio";

/// Ou les choses vont.
#[derive(Clone, Debug)]
pub struct Places {
    /// Le dossier de REAPER.
    pub app: PathBuf,
    pub home: PathBuf,
    pub clap: PathBuf,
    pub fonts: PathBuf,
    /// Les dossiers qui recoivent un raccourci.
    pub links: Vec<PathBuf>,
    /// Un essai dans un dossier : Windows n'en sait rien (ni police, ni type
    /// de fichier).
    pub trial: bool,
}

impl Places {
    /// Chez l'utilisateur.
    pub fn here() -> Option<Places> {
        let local = sys::folder(sys::Folder::LocalAppData)?;
        let programs = local.join("Programs");
        Some(Places {
            app: programs.join(NAME),
            home: sys::folder(sys::Folder::Profile)?,
            clap: programs.join("Common").join("CLAP"),
            fonts: local.join("Microsoft").join("Windows").join("Fonts"),
            links: [sys::Folder::Desktop, sys::Folder::StartMenu]
                .into_iter()
                .filter_map(sys::folder)
                .collect(),
            trial: false,
        })
    }

    /// Tout dans `dir`.
    pub fn within(dir: &Path) -> Places {
        Places {
            app: dir.join(NAME),
            home: dir.join("Home"),
            clap: dir.join("CLAP"),
            fonts: dir.join("Fonts"),
            links: vec![dir.join("Desktop")],
            trial: true,
        }
    }

    fn root(&self, r: Root, fresh: &Path) -> PathBuf {
        match r {
            Root::App => fresh.to_path_buf(),
            Root::Clap => self.clap.clone(),
            Root::Fonts => self.fonts.clone(),
        }
    }
}

/// Ou en est l'installation (lu par la fenetre).
#[derive(Default)]
pub struct Progress {
    pub done: AtomicU64,
    pub total: AtomicU64,
}

impl Progress {
    /// De 0 a 1.
    pub fn part(&self) -> f32 {
        let t = self.total.load(Ordering::Relaxed);
        if t == 0 {
            return 0.0;
        }
        (self.done.load(Ordering::Relaxed) as f64 / t as f64).min(1.0) as f32
    }
}

/// Ce qui empeche d'installer.
#[derive(Clone, Debug, PartialEq)]
pub enum Trouble {
    /// Il faut tant d'octets libres.
    Space(u64),
    /// Le REAPER de ce dossier est ouvert.
    Open,
    /// Un fichier ne s'ecrit pas.
    Write(String),
    /// Le paquet est incomplet.
    Damaged,
}

impl Trouble {
    pub fn text(&self) -> String {
        match self {
            Trouble::Space(n) => format!("Needs {:.0} GB free", (*n as f64 / 1e9).ceil()),
            Trouble::Open => "Close REAPER first".into(),
            Trouble::Write(p) => format!("Can't write {p}"),
            Trouble::Damaged => "File incomplete: copy it again".into(),
        }
    }
}

/// `p` sans la limite de 260 caracteres.
fn long(p: &Path) -> PathBuf {
    let mut s = OsString::from(r"\\?\");
    s.push(p);
    PathBuf::from(s)
}

/// Rejoue `f` le temps qu'un antivirus lache un fichier.
fn patient<T>(times: u32, mut f: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
    for _ in 1..times {
        if let Ok(v) = f() {
            return Ok(v);
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    f()
}

fn write_file(p: &Path, b: &[u8], time: u64) -> std::io::Result<()> {
    let p = long(p);
    patient(4, || {
        let mut f = fs::File::create(&p)?;
        f.write_all(b)?;
        // Une date refusee ne compte pas.
        let _ = f.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(time));
        Ok(())
    })
}

fn shown(p: &Path) -> String {
    p.file_name()
        .unwrap_or(p.as_os_str())
        .to_string_lossy()
        .to_string()
}

fn beside(p: &Path, tail: &str) -> PathBuf {
    let mut n = p.file_name().unwrap_or_default().to_os_string();
    n.push(tail);
    p.with_file_name(n)
}

/// Pose `pack` ; rend le reaper.exe a lancer.
pub fn run(pack: &Pack, at: &Places, go: &Progress) -> Result<PathBuf, Trouble> {
    let exe = at.app.join("reaper.exe");
    // Un programme qui tourne ne s'ouvre pas en ecriture.
    if exe.exists() && patient(2, || fs::OpenOptions::new().append(true).open(&exe)).is_err() {
        return Err(Trouble::Open);
    }
    let fresh = beside(&at.app, ".new");
    let failed = |p: &Path| Trouble::Write(shown(p));
    fs::create_dir_all(long(&fresh)).map_err(|_| failed(&fresh))?;
    let need = pack.index.size() + (1 << 30);
    if sys::free_space(&fresh).is_some_and(|f| f < need) {
        return Err(Trouble::Space(need));
    }
    let origin = |k: &str| pack.index.origin(k).unwrap_or_default().to_string();
    let to = |p: &Path| p.to_string_lossy().to_string();
    let paths = Paths::new(&[
        Swap {
            from: origin("app"),
            to: to(&at.app),
        },
        Swap {
            from: origin("program"),
            to: to(&at.app),
        },
        Swap {
            from: origin("home"),
            to: to(&at.home),
        },
    ]);
    go.done.store(0, Ordering::Relaxed);
    go.total.store(pack.index.size(), Ordering::Relaxed);

    // Les blocs, sur plusieurs fils ; le premier ennui arrete tout. Un bloc
    // n'est lu qu'une fois : ses fichiers se suivent dans l'index.
    let files = &pack.index.files;
    let mut runs: Vec<&[crate::pack::Entry]> = files.chunk_by(|a, b| a.block == b.block).collect();
    runs.sort_by_key(|r| std::cmp::Reverse(pack.index.blocks[r[0].block].len));
    let next = AtomicUsize::new(0);
    let stop = AtomicBool::new(false);
    let trouble: Mutex<Option<Trouble>> = Mutex::new(None);
    let dirs: Mutex<HashSet<PathBuf>> = Mutex::new(HashSet::new());
    let work = || -> Result<(), Trouble> {
        while !stop.load(Ordering::Relaxed)
            && let Some(run) = runs.get(next.fetch_add(1, Ordering::Relaxed))
        {
            let raw = pack.block(run[0].block).ok_or(Trouble::Damaged)?;
            for f in run.iter() {
                if stop.load(Ordering::Relaxed) {
                    return Ok(());
                }
                let p = at.root(f.root, &fresh).join(&f.path);
                let b = raw
                    .get(f.at as usize..(f.at + f.len) as usize)
                    .ok_or(Trouble::Damaged)?;
                go.done.fetch_add(f.len, Ordering::Relaxed);
                if f.root == Root::Fonts && (p.exists() || (!at.trial && sys::has_font(&f.note))) {
                    continue;
                }
                if let Some(d) = p.parent() {
                    let known = |s: &Mutex<HashSet<PathBuf>>, add: bool| {
                        let mut s = s.lock().unwrap_or_else(|e| e.into_inner());
                        if add {
                            s.insert(d.into())
                        } else {
                            s.contains(d)
                        }
                    };
                    if !known(&dirs, false) {
                        fs::create_dir_all(long(d)).map_err(|_| failed(d))?;
                        known(&dirs, true);
                    }
                }
                let fixed = f.fix.then(|| paths.apply(b));
                let b = fixed.as_deref().unwrap_or(b);
                if write_file(&p, b, f.time).is_err() {
                    // Un plugin que REAPER tient : il se laisse renommer.
                    let old = beside(&p, ".old");
                    if f.root != Root::Clap
                        || fs::rename(&p, &old).is_err()
                        || write_file(&p, b, f.time).is_err()
                    {
                        return Err(failed(&p));
                    }
                }
            }
        }
        Ok(())
    };
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get().clamp(2, 8));
    std::thread::scope(|sc| {
        for _ in 0..threads {
            sc.spawn(|| {
                if let Err(e) = work() {
                    stop.store(true, Ordering::Relaxed);
                    trouble
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .get_or_insert(e);
                }
            });
        }
    });
    if let Some(e) = trouble.into_inner().unwrap_or_else(|e| e.into_inner()) {
        return Err(e);
    }
    settings(&fresh.join("reaper.ini"))?;

    // La place.
    if at.app.exists() {
        let (y, mo, d) = today();
        let mut old = beside(&at.app, &format!(" {y}-{mo:02}-{d:02}"));
        for n in 2.. {
            if !old.exists() {
                break;
            }
            old = beside(&at.app, &format!(" {y}-{mo:02}-{d:02} ({n})"));
        }
        patient(20, || fs::rename(&at.app, &old)).map_err(|_| Trouble::Open)?;
    }
    patient(40, || fs::rename(&fresh, &at.app)).map_err(|_| failed(&at.app))?;

    // Le reste ne peut plus faire echouer l'installation.
    if !at.trial {
        let mut any = false;
        for f in files.iter().filter(|f| f.root == Root::Fonts) {
            if !sys::has_font(&f.note) {
                any |= sys::add_font(&f.note, &at.fonts.join(&f.path));
            }
        }
        if any {
            sys::fonts_changed();
        }
        sys::associate(".rpp", "CPStudio.Project", &exe);
    }
    for d in &at.links {
        let _ = fs::create_dir_all(d);
        sys::shortcut(&d.join(format!("{NAME}.lnk")), &exe, &at.app);
    }
    Ok(exe)
}

/// Le reaper.ini d'ici : la carte son, les projets, les dossiers.
fn settings(p: &Path) -> Result<(), Trouble> {
    let bad = |_| Trouble::Write(shown(p));
    let s = fs::read(p).map_err(bad)?;
    let s = String::from_utf8_lossy(&s);
    let s = fix::reaper_ini(&s, sys::has_asio, |f| Path::new(f).exists());
    fs::write(p, &s).map_err(bad)?;
    for l in s.lines() {
        // Ou vont les projets et les prises : ces dossiers doivent exister.
        if let Some((k, v)) = l.split_once('=')
            && ["defsavepath", "defrecpath"].contains(&k.trim())
            && Path::new(v.trim()).is_absolute()
        {
            let _ = fs::create_dir_all(v.trim());
        }
    }
    Ok(())
}

/// (annee, mois, jour), d'apres l'horloge.
fn today() -> (i64, i64, i64) {
    let s = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    date(s / 86400)
}

/// Le jour `z` depuis 1970 (l'algorithme de Howard Hinnant).
fn date(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (
        yoe + era * 400 + (m <= 2) as i64,
        m,
        doy - (153 * mp + 2) / 5 + 1,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_day_has_its_date() {
        assert_eq!(date(0), (1970, 1, 1));
        assert_eq!(date(11_016), (2000, 2, 29));
        assert_eq!(date(20_810), (2026, 12, 23));
    }
}
