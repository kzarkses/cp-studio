//! Les lettres de la plateforme, pour le cache de `cp_gfx`.
//!
//! [`SysGlyphs`] dessine le texte comme Chrome le dessine dans la maquette :
//! par DirectWrite ([`crate::dwrite`]) des qu'il est la (Windows 7 et
//! suivants), au quart de pixel, avec le crenage de la police. Sans
//! DirectWrite (Windows XP), par GDI : chaque caractere demande une fois en
//! niveaux de gris (`GGO_GRAY8_BITMAP`), pose au pixel entier.
//!
//! Les deux rendent une couverture LINEAIRE : la correction selon la clarte
//! du texte se fait a la pose (`cp_gfx`, `Canvas::draw_glyph`). Les deux
//! prennent la vraie face de la graisse : 600 est « Segoe UI Semibold », pas
//! le normal grossi par GDI (des lettres d'un pixel trop larges, des futs
//! de 2,25 px au lieu de 1,17).
//!
//! Au-dela du plan de base (U+10000 et plus : la cle de sol U+1D11E, les
//! silences) `GetGlyphOutlineW` ne prend pas le caractere : on cherche le
//! glyphe dans la table `cmap` de la police (format 12), et on le demande par
//! son numero (`GGO_GLYPH_INDEX`).

use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr::null_mut;

use cp_gfx::text::{Font, Glyph, GlyphSource, Metrics};

use crate::dwrite::Dw;
use crate::win::wide;

type Raw = *mut c_void;

/// La source de glyphes du systeme : DirectWrite, ou GDI a defaut. Une par
/// cache de texte.
pub struct SysGlyphs(Engine);

/// L'ancien nom, quand seul GDI dessinait : les vues l'appellent encore.
pub type GdiGlyphs = SysGlyphs;

enum Engine {
    Dw(Box<Dw>),
    Gdi(Box<Gdi>),
}

impl SysGlyphs {
    /// `families[i]` est la famille de `Font { family: i, .. }`. DirectWrite
    /// si le systeme l'a, sinon GDI.
    pub fn new(families: &[&str]) -> SysGlyphs {
        match Dw::new(families) {
            Some(dw) => SysGlyphs(Engine::Dw(Box::new(dw))),
            None => SysGlyphs::gdi(families),
        }
    }

    /// GDI seul : le rendu d'avant DirectWrite (comparaisons, et le repli).
    pub fn gdi(families: &[&str]) -> SysGlyphs {
        SysGlyphs(Engine::Gdi(Box::new(Gdi::new(families))))
    }

    /// Le moteur qui dessine : "DirectWrite" ou "GDI" (pour le journal).
    pub fn engine(&self) -> &'static str {
        match self.0 {
            Engine::Dw(_) => "DirectWrite",
            Engine::Gdi(_) => "GDI",
        }
    }
}

impl GlyphSource for SysGlyphs {
    fn metrics(&mut self, f: Font) -> Metrics {
        match &mut self.0 {
            Engine::Dw(d) => d.metrics(f),
            Engine::Gdi(g) => g.metrics(f),
        }
    }

    fn glyph(&mut self, f: Font, ch: char) -> Option<Glyph> {
        self.glyph_at(f, ch, 0)
    }

    fn subpixel(&self) -> u8 {
        match self.0 {
            Engine::Dw(_) => 4,
            Engine::Gdi(_) => 1,
        }
    }

    fn glyph_at(&mut self, f: Font, ch: char, sub: u8) -> Option<Glyph> {
        match &mut self.0 {
            Engine::Dw(d) => d.glyph_at(f, ch, sub),
            Engine::Gdi(g) => g.glyph(f, ch),
        }
    }

    fn advance(&mut self, f: Font, ch: char) -> Option<f32> {
        match &mut self.0 {
            Engine::Dw(d) => d.advance(f, ch),
            Engine::Gdi(g) => g.advance(f, ch),
        }
    }

    fn kern(&mut self, f: Font, a: char, b: char) -> f32 {
        match &mut self.0 {
            Engine::Dw(d) => d.kern(f, a, b),
            Engine::Gdi(g) => g.kern(f, a, b),
        }
    }
}

// --- OpenType : lecture bornee (une police abimee ne fait jamais paniquer) ---

fn be16(b: &[u8], o: usize) -> Option<u16> {
    b.get(o..o + 2).map(|v| u16::from_be_bytes([v[0], v[1]]))
}

fn be32(b: &[u8], o: usize) -> Option<u32> {
    b.get(o..o + 4)
        .map(|v| u32::from_be_bytes([v[0], v[1], v[2], v[3]]))
}

/// Un groupe de la sous-table `cmap` de format 12 : premier caractere,
/// dernier, premier glyphe.
type Cmap12Group = (u32, u32, u32);

/// Les groupes (premier, dernier, premier glyphe) de la sous-table de format
/// 12 d'une table `cmap` : la correspondance caractere -> glyphe au-dela du
/// plan de base.
fn cmap12(c: &[u8]) -> Vec<Cmap12Group> {
    let Some(n) = be16(c, 2) else {
        return Vec::new();
    };
    for i in 0..n as usize {
        let Some(off) = be32(c, 8 + 8 * i) else { break };
        let off = off as usize;
        if be16(c, off) != Some(12) {
            continue;
        }
        let Some(ng) = be32(c, off + 12) else { break };
        let mut out = Vec::with_capacity(ng.min(100_000) as usize);
        for k in 0..ng as usize {
            let p = off + 16 + 12 * k;
            match (be32(c, p), be32(c, p + 4), be32(c, p + 8)) {
                (Some(a), Some(b), Some(g)) => out.push((a, b, g)),
                _ => break,
            }
        }
        return out;
    }
    Vec::new()
}

/// Le rang de `g` dans une table Coverage, s'il y est.
fn coverage(b: &[u8], o: usize, g: u16) -> Option<usize> {
    match be16(b, o)? {
        1 => {
            let n = be16(b, o + 2)? as usize;
            let (mut lo, mut hi) = (0usize, n);
            while lo < hi {
                let mid = (lo + hi) / 2;
                let v = be16(b, o + 4 + 2 * mid)?;
                if v == g {
                    return Some(mid);
                }
                if v < g { lo = mid + 1 } else { hi = mid }
            }
            None
        }
        2 => {
            let n = be16(b, o + 2)? as usize;
            let (mut lo, mut hi) = (0usize, n);
            while lo < hi {
                let mid = (lo + hi) / 2;
                let r = o + 4 + 6 * mid;
                let (s, e) = (be16(b, r)?, be16(b, r + 2)?);
                if g < s {
                    hi = mid;
                } else if g > e {
                    lo = mid + 1;
                } else {
                    return Some((be16(b, r + 4)? + (g - s)) as usize);
                }
            }
            None
        }
        _ => None,
    }
}

/// La classe de `g` dans une table ClassDef (0 : aucune).
fn class_of(b: &[u8], o: usize, g: u16) -> u16 {
    let f = || -> Option<u16> {
        match be16(b, o)? {
            1 => {
                let (s, n) = (be16(b, o + 2)?, be16(b, o + 4)?);
                if g >= s && g - s < n {
                    be16(b, o + 6 + 2 * (g - s) as usize)
                } else {
                    Some(0)
                }
            }
            2 => {
                let n = be16(b, o + 2)? as usize;
                let (mut lo, mut hi) = (0usize, n);
                while lo < hi {
                    let mid = (lo + hi) / 2;
                    let r = o + 4 + 6 * mid;
                    let (s, e) = (be16(b, r)?, be16(b, r + 2)?);
                    if g < s {
                        hi = mid;
                    } else if g > e {
                        lo = mid + 1;
                    } else {
                        return be16(b, r + 4);
                    }
                }
                Some(0)
            }
            _ => Some(0),
        }
    };
    f().unwrap_or(0)
}

/// La taille d'un ValueRecord (2 octets par bit des 8 bas du format).
fn value_size(fmt: u16) -> usize {
    2 * (fmt & 0xFF).count_ones() as usize
}

/// L'XAdvance d'un ValueRecord (apres XPlacement et YPlacement s'ils y sont).
fn x_advance(b: &[u8], o: usize, fmt: u16) -> i32 {
    if fmt & 4 == 0 {
        return 0;
    }
    let k = (fmt & 1) as usize + ((fmt >> 1) & 1) as usize;
    be16(b, o + 2 * k).map_or(0, |v| v as i16 as i32)
}

/// Une sous-table PairPos (formats 1 et 2) : `Some(valeur)` si elle
/// s'applique a la paire (meme nulle : la recherche s'arrete la).
fn pair_pos(b: &[u8], o: usize, g1: u16, g2: u16) -> Option<i32> {
    let fmt = be16(b, o)?;
    let cov = coverage(b, o + be16(b, o + 2)? as usize, g1)?;
    let (vf1, vf2) = (be16(b, o + 4)?, be16(b, o + 6)?);
    let (s1, s2) = (value_size(vf1), value_size(vf2));
    match fmt {
        1 => {
            let n = be16(b, o + 8)? as usize;
            if cov >= n {
                return None;
            }
            let ps = o + be16(b, o + 10 + 2 * cov)? as usize;
            let cnt = be16(b, ps)? as usize;
            let rec = 2 + s1 + s2;
            let (mut lo, mut hi) = (0usize, cnt);
            while lo < hi {
                let mid = (lo + hi) / 2;
                let r = ps + 2 + rec * mid;
                let sg = be16(b, r)?;
                if sg == g2 {
                    return Some(x_advance(b, r + 2, vf1));
                }
                if sg < g2 { lo = mid + 1 } else { hi = mid }
            }
            None
        }
        2 => {
            let c1 = class_of(b, o + be16(b, o + 8)? as usize, g1) as usize;
            let c2 = class_of(b, o + be16(b, o + 10)? as usize, g2) as usize;
            let (n1, n2) = (be16(b, o + 12)? as usize, be16(b, o + 14)? as usize);
            if c1 >= n1 || c2 >= n2 {
                return None;
            }
            let r = o + 16 + (c1 * n2 + c2) * (s1 + s2);
            Some(x_advance(b, r, vf1))
        }
        _ => None,
    }
}

/// Les sous-tables PairPos des lookups de la fonction `kern` d'une table
/// GPOS (script `latn`, sinon `DFLT`, systeme de langue par defaut), dans
/// l'ordre des lookups. Vide : la police n'a pas de crenage GPOS.
fn gpos_kern(b: &[u8]) -> Vec<Vec<usize>> {
    let f = || -> Option<Vec<Vec<usize>>> {
        let (sl, fl, ll) = (
            be16(b, 4)? as usize,
            be16(b, 6)? as usize,
            be16(b, 8)? as usize,
        );
        let mut feats: Vec<u16> = Vec::new();
        'scripts: for want in [b"latn", b"DFLT"] {
            for i in 0..be16(b, sl)? as usize {
                let r = sl + 2 + 6 * i;
                if b.get(r..r + 4) != Some(want.as_slice()) {
                    continue;
                }
                let so = sl + be16(b, r + 4)? as usize;
                let dl = be16(b, so)? as usize;
                if dl == 0 {
                    continue;
                }
                let ls = so + dl;
                for k in 0..be16(b, ls + 4)? as usize {
                    feats.push(be16(b, ls + 6 + 2 * k)?);
                }
                break 'scripts;
            }
        }
        let mut lookups: Vec<u16> = Vec::new();
        for fi in feats {
            let r = fl + 2 + 6 * fi as usize;
            if b.get(r..r + 4) != Some(b"kern".as_slice()) {
                continue;
            }
            let fo = fl + be16(b, r + 4)? as usize;
            for k in 0..be16(b, fo + 2)? as usize {
                lookups.push(be16(b, fo + 4 + 2 * k)?);
            }
        }
        lookups.sort_unstable();
        lookups.dedup();
        let mut out = Vec::new();
        for li in lookups {
            let lo = ll + be16(b, ll + 2 + 2 * li as usize)? as usize;
            let (kind, n) = (be16(b, lo)?, be16(b, lo + 4)? as usize);
            let mut subs = Vec::new();
            for k in 0..n {
                let so = lo + be16(b, lo + 6 + 2 * k)? as usize;
                match kind {
                    2 => subs.push(so),
                    // Une extension : la vraie sous-table est plus loin (32 bits).
                    9 if be16(b, so + 2)? == 2 => subs.push(so + be32(b, so + 4)? as usize),
                    _ => {}
                }
            }
            if !subs.is_empty() {
                out.push(subs);
            }
        }
        Some(out)
    };
    f().unwrap_or_default()
}

/// Les paires de l'ancienne table `kern` (format 0, horizontales), triees
/// par (gauche << 16 | droite).
fn kern_pairs(b: &[u8]) -> Vec<(u32, i16)> {
    let f = || -> Option<Vec<(u32, i16)>> {
        if be16(b, 0)? != 0 {
            return None;
        }
        let mut sum: HashMap<u32, i32> = HashMap::new();
        let mut o = 4usize;
        for _ in 0..be16(b, 2)? {
            let (len, cov) = (be16(b, o + 2)? as usize, be16(b, o + 4)?);
            // Format 0, horizontal, ni minimum ni transversal.
            if cov >> 8 == 0 && cov & 1 == 1 && cov & 6 == 0 {
                for k in 0..be16(b, o + 6)? as usize {
                    let r = o + 14 + 6 * k;
                    let key = (be16(b, r)? as u32) << 16 | be16(b, r + 2)? as u32;
                    *sum.entry(key).or_insert(0) += be16(b, r + 4)? as i16 as i32;
                }
            }
            if len == 0 {
                break;
            }
            o += len;
        }
        let mut v: Vec<(u32, i16)> = sum
            .into_iter()
            .map(|(k, s)| (k, s.clamp(i16::MIN as i32, i16::MAX as i32) as i16))
            .collect();
        v.sort_unstable();
        Some(v)
    };
    f().unwrap_or_default()
}

/// Le crenage d'une face, en unites de dessin : la fonction `kern` de GPOS
/// (ce qu'applique HarfBuzz, donc Chrome), sinon l'ancienne table `kern`
/// (HarfBuzz ne la lit que si GPOS n'a pas de crenage). Pour Segoe UI
/// normal, les deux different : « rt » vaut 0 dans GPOS et +59 dans `kern`.
pub(crate) enum Kern {
    None,
    Gpos {
        table: Vec<u8>,
        lookups: Vec<Vec<usize>>,
    },
    Pairs(Vec<(u32, i16)>),
}

impl Kern {
    /// Lit les tables par `table(tag)` (rend la table, copiee).
    pub(crate) fn load(mut table: impl FnMut(&[u8; 4]) -> Option<Vec<u8>>) -> Kern {
        if let Some(t) = table(b"GPOS") {
            let lookups = gpos_kern(&t);
            if !lookups.is_empty() {
                return Kern::Gpos { table: t, lookups };
            }
        }
        match table(b"kern").map(|t| kern_pairs(&t)) {
            Some(p) if !p.is_empty() => Kern::Pairs(p),
            _ => Kern::None,
        }
    }

    /// L'ajustement de la paire (g1 puis g2), unites de dessin.
    pub(crate) fn get(&self, g1: u16, g2: u16) -> i32 {
        match self {
            Kern::None => 0,
            Kern::Gpos { table, lookups } => lookups
                .iter()
                .map(|subs| {
                    subs.iter()
                        .find_map(|&so| pair_pos(table, so, g1, g2))
                        .unwrap_or(0)
                })
                .sum(),
            Kern::Pairs(p) => {
                let key = (g1 as u32) << 16 | g2 as u32;
                p.binary_search_by_key(&key, |e| e.0)
                    .map_or(0, |i| p[i].1 as i32)
            }
        }
    }
}

// --- GDI : le repli ---------------------------------------------------------

#[repr(C)]
#[derive(Default)]
struct TextMetricW {
    height: i32,
    ascent: i32,
    descent: i32,
    internal_leading: i32,
    external_leading: i32,
    ave_char_width: i32,
    max_char_width: i32,
    weight: i32,
    overhang: i32,
    digitized_aspect_x: i32,
    digitized_aspect_y: i32,
    first_char: u16,
    last_char: u16,
    default_char: u16,
    break_char: u16,
    italic: u8,
    underlined: u8,
    struck_out: u8,
    pitch_and_family: u8,
    char_set: u8,
}

#[repr(C)]
#[derive(Default)]
struct GlyphMetrics {
    black_box_x: u32,
    black_box_y: u32,
    origin_x: i32,
    origin_y: i32,
    cell_inc_x: i16,
    cell_inc_y: i16,
}

#[repr(C)]
struct Fixed {
    fract: u16,
    value: i16,
}

#[repr(C)]
struct Mat2 {
    m11: Fixed,
    m12: Fixed,
    m21: Fixed,
    m22: Fixed,
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateCompatibleDC(dc: Raw) -> Raw;
    fn DeleteDC(dc: Raw) -> i32;
    #[allow(clippy::too_many_arguments)]
    fn CreateFontW(
        h: i32,
        w: i32,
        esc: i32,
        orient: i32,
        weight: i32,
        italic: u32,
        underline: u32,
        strike: u32,
        charset: u32,
        out_prec: u32,
        clip_prec: u32,
        quality: u32,
        pitch: u32,
        face: *const u16,
    ) -> Raw;
    fn SelectObject(dc: Raw, obj: Raw) -> Raw;
    fn DeleteObject(obj: Raw) -> i32;
    fn GetTextMetricsW(dc: Raw, tm: *mut TextMetricW) -> i32;
    fn GetGlyphOutlineW(
        dc: Raw,
        ch: u32,
        format: u32,
        gm: *mut GlyphMetrics,
        n: u32,
        buf: *mut c_void,
        mat: *const Mat2,
    ) -> u32;
    fn GetFontData(dc: Raw, table: u32, offset: u32, buf: *mut c_void, n: u32) -> u32;
    fn GetGlyphIndicesW(dc: Raw, s: *const u16, n: i32, out: *mut u16, flags: u32) -> u32;
}

const GGO_METRICS: u32 = 0;
const GGO_GRAY8_BITMAP: u32 = 6;
const GGO_GLYPH_INDEX: u32 = 0x80;
const GGI_MARK_NONEXISTING_GLYPHS: u32 = 1;
const GDI_ERROR: u32 = 0xFFFF_FFFF;

/// La face GDI et la graisse a lui demander. Segoe UI a une face par
/// graisse, et GDI ne la choisit pas seul : `CreateFontW("Segoe UI", 600)`
/// rend le NORMAL grossi par GDI. On demande la face par son nom.
fn gdi_face(family: &str, weight: u16) -> (&str, u16) {
    let w = match weight & !1 {
        0 => 400,
        w => w,
    };
    if !family.eq_ignore_ascii_case("Segoe UI") {
        return (family, w);
    }
    match w {
        0..=324 => ("Segoe UI Light", 300),
        325..=374 => ("Segoe UI Semilight", 350),
        375..=499 => ("Segoe UI", 400),
        500..=649 => ("Segoe UI Semibold", 600),
        650..=849 => ("Segoe UI", 700),
        _ => ("Segoe UI Black", 900),
    }
}

/// Les mesures d'une face (unites par em, ascent, descent, interligne),
/// lues dans `head` et `hhea`.
#[derive(Clone, Copy)]
struct OtMetrics {
    upem: f32,
    ascent: f32,
    descent: f32,
    gap: f32,
}

/// La source GDI. Elle tient un DC memoire et ses polices.
struct Gdi {
    dc: Raw,
    families: Vec<String>,
    fonts: HashMap<Font, Raw>,
    /// La table `cmap` (format 12) de chaque famille, lue au premier besoin.
    cmaps: HashMap<(u16, u16), Vec<Cmap12Group>>,
    /// Le crenage et les mesures de chaque face (famille, graisse).
    kerns: HashMap<(u16, u16), Kern>,
    ot: HashMap<(u16, u16), Option<OtMetrics>>,
}

impl Gdi {
    fn new(families: &[&str]) -> Gdi {
        // SAFETY: DC memoire compatible avec l'ecran, libere au Drop.
        let dc = unsafe { CreateCompatibleDC(null_mut()) };
        let mut families: Vec<String> = families.iter().map(|f| f.to_string()).collect();
        if families.is_empty() {
            families.push("Segoe UI".into());
        }
        Gdi {
            dc,
            families,
            fonts: HashMap::new(),
            cmaps: HashMap::new(),
            kerns: HashMap::new(),
            ot: HashMap::new(),
        }
    }

    /// La cle d'une face : la famille et la graisse (italique compris), sans
    /// la taille.
    fn face_key(f: Font) -> (u16, u16) {
        (f.family, f.weight)
    }

    /// Une table de la police selectionnee (`tag` dans l'ordre du fichier).
    fn table(&self, tag: &[u8; 4]) -> Option<Vec<u8>> {
        let t = u32::from_le_bytes(*tag);
        // SAFETY: premier appel sans tampon : la taille de la table.
        let n = unsafe { GetFontData(self.dc, t, 0, null_mut(), 0) };
        if n == GDI_ERROR || n == 0 || n > 32 << 20 {
            return None;
        }
        let mut buf = vec![0u8; n as usize];
        // SAFETY: tampon de la taille annoncee.
        let r = unsafe { GetFontData(self.dc, t, 0, buf.as_mut_ptr() as *mut c_void, n) };
        (r != GDI_ERROR).then_some(buf)
    }

    /// Le glyphe d'un caractere hors du plan de base, dans la police choisie
    /// (0 : absent).
    fn glyph_index(&mut self, f: Font, code: u32) -> u32 {
        let key = Self::face_key(f);
        if !self.cmaps.contains_key(&key) {
            let groups = self.table(b"cmap").map(|c| cmap12(&c)).unwrap_or_default();
            self.cmaps.insert(key, groups);
        }
        self.cmaps[&key]
            .iter()
            .find(|&&(a, b, _)| a <= code && code <= b)
            .map_or(0, |&(a, _, g)| g + code - a)
    }

    /// Le glyphe de `ch` dans la police selectionnee (`None` : absent).
    fn gid(&mut self, f: Font, ch: char) -> Option<u16> {
        let code = ch as u32;
        if code > 0xFFFF {
            let g = self.glyph_index(f, code);
            return (g != 0 && g <= 0xFFFF).then_some(g as u16);
        }
        let s = [code as u16];
        let mut g = 0u16;
        // SAFETY: un caractere, un glyphe en sortie.
        let r = unsafe {
            GetGlyphIndicesW(self.dc, s.as_ptr(), 1, &mut g, GGI_MARK_NONEXISTING_GLYPHS)
        };
        (r != GDI_ERROR && g != 0xFFFF).then_some(g)
    }

    fn select(&mut self, f: Font) -> bool {
        if self.dc.is_null() {
            return false;
        }
        let fam = self
            .families
            .get(f.family as usize)
            .unwrap_or(&self.families[0]);
        let (face, w) = gdi_face(fam, f.weight);
        let name = wide(face);
        let h = *self.fonts.entry(f).or_insert_with(|| {
            // Un poids impair : l'italique (401, un texte de jeu sur la
            // partition : « let ring »).
            let italic = (f.weight & 1) as u32;
            // SAFETY: nom de face termine par zero ; police liberee au Drop.
            unsafe {
                CreateFontW(
                    -(f.px as i32),
                    0,
                    0,
                    0,
                    w as i32,
                    italic,
                    0,
                    0,
                    1, // DEFAULT_CHARSET
                    4, // OUT_TT_PRECIS
                    0,
                    4, // ANTIALIASED_QUALITY
                    0,
                    name.as_ptr(),
                )
            }
        });
        if h.is_null() {
            return false;
        }
        // SAFETY: DC et police vivants.
        unsafe { SelectObject(self.dc, h) };
        true
    }

    /// Les mesures OpenType de la face de `f` (police deja selectionnee).
    fn ot_metrics(&mut self, f: Font) -> Option<OtMetrics> {
        let key = Self::face_key(f);
        if let Some(m) = self.ot.get(&key) {
            return *m;
        }
        let m = (|| {
            let head = self.table(b"head")?;
            let hhea = self.table(b"hhea")?;
            let upem = be16(&head, 18)? as f32;
            let a = be16(&hhea, 4)? as i16 as f32;
            let d = be16(&hhea, 6)? as i16 as f32;
            let g = be16(&hhea, 8)? as i16 as f32;
            (upem > 0.0).then_some(OtMetrics {
                upem,
                ascent: a,
                descent: -d,
                gap: g,
            })
        })();
        self.ot.insert(key, m);
        m
    }

    fn metrics(&mut self, f: Font) -> Metrics {
        let p = f.px as f32;
        if !self.select(f) {
            return Metrics {
                ascent: p * 0.8,
                descent: p * 0.2,
                line: p * 1.2,
            };
        }
        // Comme Chrome : les mesures de la police, arrondies au pixel.
        if let Some(m) = self.ot_metrics(f) {
            let r = |v: f32| (v * p / m.upem + 0.5).floor();
            let (a, d, g) = (r(m.ascent), r(m.descent), r(m.gap.max(0.0)));
            return Metrics {
                ascent: a,
                descent: d,
                line: a + d + g,
            };
        }
        let mut tm = TextMetricW::default();
        // SAFETY: ecrit un TEXTMETRICW.
        unsafe { GetTextMetricsW(self.dc, &mut tm) };
        Metrics {
            ascent: tm.ascent as f32,
            descent: tm.descent as f32,
            line: (tm.height + tm.external_leading) as f32,
        }
    }

    /// Le code a passer a GetGlyphOutlineW et son format (`None` : absent).
    fn outline_code(&mut self, f: Font, ch: char) -> Option<(u32, u32)> {
        let code = ch as u32;
        if code > 0xFFFF {
            let g = self.glyph_index(f, code);
            return (g != 0).then_some((g, GGO_GLYPH_INDEX));
        }
        Some((code, 0))
    }

    fn advance(&mut self, f: Font, ch: char) -> Option<f32> {
        if ch.is_control() || !self.select(f) {
            return None;
        }
        let (code, flags) = self.outline_code(f, ch)?;
        let mut gm = GlyphMetrics::default();
        // SAFETY: GGO_METRICS : seulement les mesures, sans tampon.
        let n = unsafe {
            GetGlyphOutlineW(
                self.dc,
                code,
                GGO_METRICS | flags,
                &mut gm,
                0,
                null_mut(),
                &IDENTITY,
            )
        };
        (n != GDI_ERROR).then_some(gm.cell_inc_x as f32)
    }

    fn glyph(&mut self, f: Font, ch: char) -> Option<Glyph> {
        if ch.is_control() || !self.select(f) {
            return None;
        }
        let (code, flags) = self.outline_code(f, ch)?;
        let format = GGO_GRAY8_BITMAP | flags;
        let mut gm = GlyphMetrics::default();
        // SAFETY: premier appel sans tampon : rend la taille necessaire.
        let n =
            unsafe { GetGlyphOutlineW(self.dc, code, format, &mut gm, 0, null_mut(), &IDENTITY) };
        if n == GDI_ERROR {
            return None;
        }
        let advance = gm.cell_inc_x as f32;
        if n == 0 {
            return Some(Glyph {
                advance,
                ..Glyph::default()
            });
        }
        let mut buf = vec![0u8; n as usize];
        // SAFETY: tampon de la taille annoncee par le premier appel.
        let r = unsafe {
            GetGlyphOutlineW(
                self.dc,
                code,
                format,
                &mut gm,
                n,
                buf.as_mut_ptr() as *mut c_void,
                &IDENTITY,
            )
        };
        if r == GDI_ERROR {
            return None;
        }
        let (w, h) = (gm.black_box_x as i32, gm.black_box_y as i32);
        // Les lignes du tampon sont alignees sur 4 octets ; 65 niveaux,
        // rendus lineaires (la correction se fait a la pose).
        let pitch = ((w + 3) & !3) as usize;
        let mut mask = vec![0u8; (w * h) as usize];
        for y in 0..h as usize {
            for x in 0..w as usize {
                let v = buf.get(y * pitch + x).copied().unwrap_or(0).min(64) as u32;
                mask[y * w as usize + x] = ((v * 255 + 32) / 64) as u8;
            }
        }
        Some(Glyph {
            w,
            h,
            left: gm.origin_x,
            top: gm.origin_y,
            advance,
            mask,
        })
    }

    fn kern(&mut self, f: Font, a: char, b: char) -> f32 {
        if !self.select(f) {
            return 0.0;
        }
        let (Some(ga), Some(gb)) = (self.gid(f, a), self.gid(f, b)) else {
            return 0.0;
        };
        let Some(m) = self.ot_metrics(f) else {
            return 0.0;
        };
        let key = Self::face_key(f);
        if !self.kerns.contains_key(&key) {
            let k = Kern::load(|tag| self.table(tag));
            self.kerns.insert(key, k);
        }
        self.kerns[&key].get(ga, gb) as f32 * f.px as f32 / m.upem
    }
}

const IDENTITY: Mat2 = Mat2 {
    m11: Fixed { fract: 0, value: 1 },
    m12: Fixed { fract: 0, value: 0 },
    m21: Fixed { fract: 0, value: 0 },
    m22: Fixed { fract: 0, value: 1 },
};

impl Drop for Gdi {
    fn drop(&mut self) {
        // SAFETY: objets crees par nous ; le DC d'abord (il ne tient plus de
        // police que nous allons detruire une fois desselectionnee par sa mort).
        unsafe {
            if !self.dc.is_null() {
                DeleteDC(self.dc);
            }
            for (_, h) in self.fonts.drain() {
                if !h.is_null() {
                    DeleteObject(h);
                }
            }
        }
    }
}

// SAFETY: le DC et les polices ne sont touches que par `&mut self`, donc par
// un fil a la fois ; GDI accepte qu'un DC memoire change de fil.
unsafe impl Send for Gdi {}

#[cfg(test)]
mod tests;
