//! LE FORMAT. `[le programme][bloc]...[bloc][index][pied]` : chaque bloc est
//! une suite de fichiers entiers, compressee par Windows (LZMS) ; l'index dit
//! ou est chacun ; le pied (40 octets, tout au bout) dit ou est l'index. Deux
//! fichiers au meme contenu n'y sont qu'une fois.

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::windows::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::hash;

const MAGIC: &[u8; 8] = b"CPSETUP1";
const FOOT: usize = 40;
/// Un bloc : assez long pour bien compresser, assez court pour la memoire (un
/// fichier plus long a le sien).
const BLOCK: u64 = 24 << 20;

/// Ou va un fichier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Root {
    /// Le dossier de REAPER (le programme et ses reglages).
    App,
    /// Le dossier CLAP de l'utilisateur.
    Clap,
    /// Ses polices.
    Fonts,
}

impl Root {
    fn key(self) -> &'static str {
        match self {
            Root::App => "app",
            Root::Clap => "clap",
            Root::Fonts => "fonts",
        }
    }
    fn of(s: &str) -> Option<Root> {
        [Root::App, Root::Clap, Root::Fonts]
            .into_iter()
            .find(|r| r.key() == s)
    }
}

/// Un fichier du paquet.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub root: Root,
    /// Relatif a sa racine, en `\`.
    pub path: String,
    pub block: usize,
    pub at: u64,
    pub len: u64,
    /// Sa date (secondes depuis 1970).
    pub time: u64,
    /// Ses chemins changent d'un PC a l'autre ([`crate::fix::paths`]).
    pub fix: bool,
    /// Le nom d'une police dans Windows.
    pub note: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Block {
    pub at: u64,
    /// Compresse, puis vrai.
    pub packed: u64,
    pub len: u64,
    pub hash: u64,
}

/// L'index : les blocs, les fichiers, et les dossiers d'ou ils viennent.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Index {
    pub blocks: Vec<Block>,
    pub files: Vec<Entry>,
    /// Les dossiers du PC d'origine : (cle, chemin). Cles : `app` (les
    /// reglages de REAPER), `program` (REAPER), `home` (l'utilisateur).
    pub from: Vec<(String, String)>,
}

impl Index {
    fn text(&self) -> String {
        let mut s = String::from("cp-setup\t1\n");
        for (k, p) in &self.from {
            s.push_str(&format!("from\t{k}\t{p}\n"));
        }
        for b in &self.blocks {
            s.push_str(&format!(
                "block\t{}\t{}\t{}\t{:016x}\n",
                b.at, b.packed, b.len, b.hash
            ));
        }
        for f in &self.files {
            s.push_str(&format!(
                "file\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
                f.root.key(),
                f.block,
                f.at,
                f.len,
                f.time,
                f.fix as u8,
                f.note,
                f.path
            ));
        }
        s
    }

    fn parse(s: &str) -> Option<Index> {
        let mut out = Index::default();
        let mut lines = s.lines();
        if lines.next()? != "cp-setup\t1" {
            return None;
        }
        for l in lines {
            let v: Vec<&str> = l.split('\t').collect();
            match v[..] {
                ["from", k, p] => out.from.push((k.into(), p.into())),
                ["block", at, packed, len, h] => out.blocks.push(Block {
                    at: at.parse().ok()?,
                    packed: packed.parse().ok()?,
                    len: len.parse().ok()?,
                    hash: u64::from_str_radix(h, 16).ok()?,
                }),
                ["file", root, block, at, len, time, fix, note, path] => {
                    let e = Entry {
                        root: Root::of(root)?,
                        block: block.parse().ok()?,
                        at: at.parse().ok()?,
                        len: len.parse().ok()?,
                        time: time.parse().ok()?,
                        fix: fix == "1",
                        note: note.into(),
                        path: path.into(),
                    };
                    let b = out.blocks.get(e.block)?;
                    if e.at.checked_add(e.len)? > b.len || !inside(&e.path) {
                        return None;
                    }
                    out.files.push(e);
                }
                _ => return None,
            }
        }
        Some(out)
    }

    /// Ce que le paquet pose, en octets.
    pub fn size(&self) -> u64 {
        self.files.iter().map(|f| f.len).sum()
    }

    pub fn origin(&self, key: &str) -> Option<&str> {
        self.from
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, p)| p.as_str())
    }
}

/// Un chemin relatif qui reste dans sa racine.
fn inside(p: &str) -> bool {
    !p.is_empty()
        && !p.contains(':')
        && p.split(['\\', '/'])
            .all(|c| !c.is_empty() && c != "." && c != "..")
}

/// Un fichier a emballer.
pub struct Source {
    pub root: Root,
    pub path: String,
    pub from: PathBuf,
    /// Son contenu, quand ce n'est pas celui du disque.
    pub bytes: Option<Vec<u8>>,
    pub time: u64,
    pub len: u64,
    pub fix: bool,
    pub note: String,
}

impl Source {
    fn read(&self) -> io::Result<Vec<u8>> {
        match &self.bytes {
            Some(b) => Ok(b.clone()),
            None => std::fs::read(&self.from),
        }
    }
}

/// Ecrit le paquet `out` : le programme `exe`, puis `files`. Rend son index.
pub fn write(
    out: &Path,
    exe: &[u8],
    mut files: Vec<Source>,
    from: Vec<(String, String)>,
    threads: usize,
) -> io::Result<Index> {
    // Les fichiers d'une meme sorte ensemble : la compression y gagne.
    files.sort_by_cached_key(|f| {
        let p = f.path.to_lowercase();
        let ext = p.rsplit_once('.').map(|x| x.1.to_string());
        (ext, f.len, p)
    });
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut room = 0u64;
    for (i, f) in files.iter().enumerate() {
        if groups.is_empty() || f.len > room {
            groups.push(Vec::new());
            room = BLOCK.max(f.len);
        }
        if let Some(g) = groups.last_mut() {
            g.push(i);
        }
        room -= f.len.min(room);
    }
    struct Shared {
        file: File,
        at: u64,
        blocks: Vec<Block>,
        /// (longueur, empreinte, seconde empreinte) -> (bloc, place).
        seen: HashMap<(u64, u64, u64), (usize, u64)>,
        entries: Vec<Entry>,
    }
    let mut file = File::create(out)?;
    file.write_all(exe)?;
    let shared = Mutex::new(Shared {
        file,
        at: exe.len() as u64,
        blocks: Vec::new(),
        seen: HashMap::new(),
        entries: Vec::new(),
    });
    let lock = || shared.lock().unwrap_or_else(|e| e.into_inner());
    let next = AtomicUsize::new(0);
    let bad: Mutex<Option<io::Error>> = Mutex::new(None);
    let work = || -> io::Result<()> {
        while let Some(g) = groups.get(next.fetch_add(1, Ordering::Relaxed)) {
            let mut raw: Vec<u8> = Vec::new();
            // (fichier, sa place ici ou celle de son jumeau, sa cle).
            let mut put = Vec::new();
            for &i in g {
                let b = files[i].read()?;
                let twin: u64 = b.iter().rev().fold(7, |h: u64, &x| {
                    h.wrapping_mul(0x9E37_79B9_7F4A_7C15)
                        .wrapping_add(x as u64 + 1)
                });
                let key = (b.len() as u64, hash(&b), twin);
                let known = lock().seen.get(&key).copied();
                let here = put
                    .iter()
                    .find(|(_, k, _): &&(usize, _, Result<u64, _>)| *k == key)
                    .map(|p| p.2);
                let at = match (known, here) {
                    (Some(k), _) => Err(k),
                    (None, Some(p)) => p,
                    _ => {
                        raw.extend_from_slice(&b);
                        Ok(raw.len() as u64 - key.0)
                    }
                };
                put.push((i, key, at));
            }
            let packed = if raw.is_empty() {
                None
            } else {
                Some(
                    cp_sys::setup::compress(&raw)
                        .ok_or_else(|| io::Error::other("Windows n'a pas compresse un bloc"))?,
                )
            };
            let mut s = lock();
            let k = s.blocks.len();
            if let Some(c) = &packed {
                s.file.write_all(c)?;
                let b = Block {
                    at: s.at,
                    packed: c.len() as u64,
                    len: raw.len() as u64,
                    hash: hash(&raw),
                };
                s.at += b.packed;
                s.blocks.push(b);
            }
            for (i, key, at) in put {
                let (block, at) = match at {
                    Ok(at) => {
                        s.seen.entry(key).or_insert((k, at));
                        (k, at)
                    }
                    Err(p) => p,
                };
                let f = &files[i];
                s.entries.push(Entry {
                    root: f.root,
                    path: f.path.clone(),
                    block,
                    at,
                    len: key.0,
                    time: f.time,
                    fix: f.fix,
                    note: f.note.clone(),
                });
            }
        }
        Ok(())
    };
    std::thread::scope(|sc| {
        for _ in 0..threads.max(1) {
            sc.spawn(|| {
                if let Err(e) = work() {
                    next.store(usize::MAX / 2, Ordering::Relaxed);
                    *bad.lock().unwrap_or_else(|e| e.into_inner()) = Some(e);
                }
            });
        }
    });
    if let Some(e) = bad.into_inner().unwrap_or_else(|e| e.into_inner()) {
        return Err(e);
    }
    let mut s = shared.into_inner().unwrap_or_else(|e| e.into_inner());
    s.entries
        .sort_by(|a, b| (a.block, a.at, &a.path).cmp(&(b.block, b.at, &b.path)));
    let index = Index {
        blocks: s.blocks,
        files: s.entries,
        from,
    };
    let text = index.text().into_bytes();
    let packed = cp_sys::setup::compress(&text)
        .ok_or_else(|| io::Error::other("Windows n'a pas compresse l'index"))?;
    s.file.write_all(&packed)?;
    let mut foot = MAGIC.to_vec();
    for v in [s.at, packed.len() as u64, text.len() as u64, hash(&text)] {
        foot.extend_from_slice(&v.to_le_bytes());
    }
    s.file.write_all(&foot)?;
    s.file.sync_all()?;
    Ok(index)
}

/// Un paquet ouvert.
pub struct Pack {
    file: File,
    pub index: Index,
}

impl Pack {
    /// Le paquet au bout de `exe` ; rien s'il n'y en a pas, ou s'il est
    /// tronque ou abime.
    pub fn open(exe: &Path) -> Option<Pack> {
        let mut file = File::open(exe).ok()?;
        let end = file.seek(SeekFrom::End(0)).ok()?;
        file.seek(SeekFrom::Start(end.checked_sub(FOOT as u64)?))
            .ok()?;
        let mut foot = [0u8; FOOT];
        file.read_exact(&mut foot).ok()?;
        if &foot[..8] != MAGIC {
            return None;
        }
        let v: Vec<u64> = foot[8..]
            .chunks_exact(8)
            .map(|c| u64::from_le_bytes(c.try_into().unwrap_or_default()))
            .collect();
        if v[0].checked_add(v[1])? > end || v[2] > 1 << 30 {
            return None;
        }
        file.seek(SeekFrom::Start(v[0])).ok()?;
        let mut packed = vec![0u8; v[1] as usize];
        file.read_exact(&mut packed).ok()?;
        let text = cp_sys::setup::decompress(&packed, v[2] as usize)?;
        if hash(&text) != v[3] {
            return None;
        }
        let index = Index::parse(&String::from_utf8(text).ok()?)?;
        Some(Pack { file, index })
    }

    /// Le contenu d'un bloc, verifie. Plusieurs fils peuvent le demander.
    pub fn block(&self, k: usize) -> Option<Vec<u8>> {
        let b = self.index.blocks.get(k)?;
        let mut packed = vec![0u8; b.packed as usize];
        let mut got = 0usize;
        while got < packed.len() {
            match self.file.seek_read(&mut packed[got..], b.at + got as u64) {
                Ok(0) | Err(_) => return None,
                Ok(n) => got += n,
            }
        }
        let raw = cp_sys::setup::decompress(&packed, b.len as usize)?;
        (hash(&raw) == b.hash).then_some(raw)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_never_leaves_its_root() {
        for p in [r"a\b.txt", "x", r"Scripts\é – ü\n.lua"] {
            assert!(inside(p), "{p}");
        }
        for p in [r"..\a", r"a\..\b", r"C:\a", r"\a", "", r"a\\b", "a/../b"] {
            assert!(!inside(p), "{p}");
        }
    }
}
