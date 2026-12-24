//! Un WAV de 24 bits, et la marque qui dit qu'il est de nous.
//!
//! La marque est la ligne « logiciel » (ISFT) du fichier : la version des
//! recettes et une empreinte du son. Un fichier sans marque, ou dont le son
//! ne va plus avec l'empreinte, est a l'utilisateur : on n'y touche pas.

use crate::{Hit, SR};

const WHO: &str = "CP Studio kit";

/// Ce que dit la marque d'un fichier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mark {
    pub version: u32,
    pub sum: u64,
}

/// L'empreinte du son (FNV-1a).
fn sum(data: &[u8]) -> u64 {
    data.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3)
    })
}

/// Le fichier d'un coup.
pub fn encode(hit: &Hit, version: u32) -> Vec<u8> {
    let ch: u16 = if hit.r.is_some() { 2 } else { 1 };
    let mut data = Vec::with_capacity(hit.l.len() * 3 * ch as usize + 1);
    let mut put = |v: f32| {
        let q = (f64::from(v) * 8_388_607.0)
            .round()
            .clamp(-8_388_608.0, 8_388_607.0) as i32;
        data.extend_from_slice(&q.to_le_bytes()[..3]);
    };
    for i in 0..hit.l.len() {
        put(hit.l[i]);
        if let Some(r) = &hit.r {
            put(r[i]);
        }
    }
    let mut who = format!("{WHO} {version} {:016x}\0", sum(&data)).into_bytes();
    if who.len() % 2 == 1 {
        who.push(0);
    }
    let size = data.len() as u32;
    if data.len() % 2 == 1 {
        data.push(0);
    }
    let mut out = Vec::with_capacity(data.len() + 128);
    let chunk = |out: &mut Vec<u8>, id: &[u8; 4], len: u32| {
        out.extend_from_slice(id);
        out.extend_from_slice(&len.to_le_bytes());
    };
    let all = 4 + (8 + 16) + (8 + 4 + 8 + who.len()) + 8 + data.len();
    chunk(&mut out, b"RIFF", all as u32);
    out.extend_from_slice(b"WAVE");
    chunk(&mut out, b"fmt ", 16);
    let frame = ch * 3;
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&ch.to_le_bytes());
    out.extend_from_slice(&(SR as u32).to_le_bytes());
    out.extend_from_slice(&(SR as u32 * u32::from(frame)).to_le_bytes());
    out.extend_from_slice(&frame.to_le_bytes());
    out.extend_from_slice(&24u16.to_le_bytes());
    chunk(&mut out, b"LIST", (4 + 8 + who.len()) as u32);
    out.extend_from_slice(b"INFO");
    chunk(&mut out, b"ISFT", who.len() as u32);
    out.extend_from_slice(&who);
    chunk(&mut out, b"data", size);
    out.extend_from_slice(&data);
    out
}

/// Les morceaux d'un fichier RIFF : (nom, contenu).
fn chunks(file: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    let ok = file.len() >= 12 && &file[..4] == b"RIFF" && &file[8..12] == b"WAVE";
    let mut at = if ok { 12 } else { file.len() };
    std::iter::from_fn(move || {
        let head = file.get(at..at + 8)?;
        let len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
        let from = at + 8;
        let to = from.saturating_add(len).min(file.len());
        at = from.saturating_add(len).saturating_add(len % 2);
        Some((&head[..4], &file[from..to]))
    })
}

/// La marque d'un fichier ; le debut suffit (elle est avant le son).
pub fn mark(file: &[u8]) -> Option<Mark> {
    let info = chunks(file)
        .find(|(id, c)| *id == b"LIST" && c.starts_with(b"INFO"))?
        .1;
    let at = info.windows(4).position(|w| w == b"ISFT")? + 8;
    let text = info.get(at..)?;
    let end = text.iter().position(|b| *b == 0).unwrap_or(text.len());
    let text = std::str::from_utf8(&text[..end]).ok()?;
    let (version, sum) = text.strip_prefix(WHO)?.trim().split_once(' ')?;
    Some(Mark {
        version: version.parse().ok()?,
        sum: u64::from_str_radix(sum, 16).ok()?,
    })
}

/// Ce fichier est-il encore tel que nous l'avons ecrit ?
pub fn untouched(file: &[u8]) -> bool {
    mark(file).is_some_and(|m| chunks(file).any(|(id, c)| id == b"data" && sum(c) == m.sum))
}

/// Relit un WAV PCM de 16 ou 24 bits a [`SR`] : les essais jugent les
/// fichiers, pas seulement le rendu.
#[cfg(test)]
pub fn decode(file: &[u8]) -> Option<Hit> {
    let (_, f) = chunks(file).find(|(id, _)| *id == b"fmt ")?;
    let u16at = |i: usize| Some(u16::from_le_bytes([*f.get(i)?, *f.get(i + 1)?]));
    let (ch, bits) = (u16at(2)? as usize, u16at(14)?);
    let rate = u32::from(u16at(4)?) | u32::from(u16at(6)?) << 16;
    if !(1..=2).contains(&ch) || rate != SR as u32 || !matches!(bits, 16 | 24) {
        return None;
    }
    let (_, d) = chunks(file).find(|(id, _)| *id == b"data")?;
    let w = bits as usize / 8;
    let all: Vec<f32> = d
        .chunks_exact(w)
        .map(|b| match b {
            [a, b] => f32::from(i16::from_le_bytes([*a, *b])) / 32_768.0,
            [a, b, c] => (i32::from_le_bytes([0, *a, *b, *c]) >> 8) as f32 / 8_388_608.0,
            _ => 0.0,
        })
        .collect();
    let side = |k: usize| {
        all.iter()
            .skip(k)
            .step_by(ch)
            .copied()
            .collect::<Vec<f32>>()
    };
    Some(Hit {
        l: side(0),
        r: (ch == 2).then(|| side(1)),
    })
}
