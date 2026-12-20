//! DirectWrite : les lettres comme Chrome les dessine.
//!
//! Chrome (Skia) rend le texte de la maquette par DirectWrite. On fait ses
//! appels, mesures contre ses rendus (31 etiquettes de la maquette : erreur
//! moyenne 0,03 niveau de gris par pixel, contre 4,2 par GDI) :
//!
//! - la face de la graisse demandee, prise dans la collection du systeme :
//!   600 est la vraie « Segoe UI Semibold » (500 a 649 aussi), jamais un
//!   gras simule a partir du normal ;
//! - le mode de rendu que DirectWrite recommande pour cette face et cette
//!   taille (la table `gasp` de la police : NATURAL pour Segoe UI normal et
//!   gras de 9 a 19 px, NATURAL_SYMMETRIC pour le demi-gras) ;
//! - la texture ClearType 3x1 moyennee, `(r + g + b) / 3` comme le
//!   `rgb_to_a8` de Skia : un masque gris ;
//! - chaque glyphe rendu a sa position au quart de pixel ;
//! - les avances naturelles (unites de dessin x px / unites par em) et le
//!   crenage de la fonction `kern` de GPOS (celui qu'applique HarfBuzz).
//!
//! Un caractere absent de la police (le bemol, les fleches, les symboles de
//! musique) vient d'une police de secours, comme GDI le faisait seul : Segoe
//! UI Symbol d'abord.
//!
//! Le rechargement a chaud : dwrite.dll n'est jamais dechargee (gardee pour
//! la vie du processus), on ne lui confie aucun objet a nous (ni chargeur ni
//! rappel : elle n'appelle jamais notre code), et chaque objet COM tenu est
//! relache a la fin. Un module decharge sans finir ne laisse que des
//! references a des objets de dwrite.dll : sans danger.

use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::OnceLock;

use cp_gfx::text::{Font, Glyph, Metrics};

use crate::font::Kern;
use crate::win::wide;

type Raw = *mut c_void;
type HResult = i32;

#[repr(C)]
struct Guid {
    d1: u32,
    d2: u16,
    d3: u16,
    d4: [u8; 8],
}

/// IID_IDWriteFactory {b859ee5a-d838-4b5b-a2e8-1adc7d93db48}.
const IID_FACTORY: Guid = Guid {
    d1: 0xb859_ee5a,
    d2: 0xd838,
    d3: 0x4b5b,
    d4: [0xa2, 0xe8, 0x1a, 0xdc, 0x7d, 0x93, 0xdb, 0x48],
};

/// DWRITE_FONT_METRICS.
#[repr(C)]
#[derive(Default)]
struct FontMetrics {
    upem: u16,
    ascent: u16,
    descent: u16,
    line_gap: i16,
    cap_height: u16,
    x_height: u16,
    underline_pos: i16,
    underline_thick: u16,
    strike_pos: i16,
    strike_thick: u16,
}

/// DWRITE_GLYPH_METRICS.
#[repr(C)]
#[derive(Default)]
struct GlyphMetrics {
    left_bearing: i32,
    advance: u32,
    right_bearing: i32,
    top_bearing: i32,
    advance_h: u32,
    bottom_bearing: i32,
    origin_y: i32,
}

/// DWRITE_GLYPH_RUN.
#[repr(C)]
struct GlyphRun {
    face: Raw,
    em: f32,
    count: u32,
    indices: *const u16,
    advances: *const f32,
    offsets: *const c_void,
    sideways: i32,
    bidi: u32,
}

#[repr(C)]
#[derive(Default)]
struct Rect {
    l: i32,
    t: i32,
    r: i32,
    b: i32,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryW(name: *const u16) -> *mut c_void;
    fn GetProcAddress(h: *mut c_void, name: *const u8) -> *mut c_void;
}

type CreateFactory = unsafe extern "system" fn(u32, *const Guid, *mut Raw) -> HResult;

// Les methodes appelees, par leur place dans la table virtuelle.
type FnRelease = unsafe extern "system" fn(Raw) -> u32;
type FnOut = unsafe extern "system" fn(Raw, *mut Raw) -> HResult;
type FnSysCollection = unsafe extern "system" fn(Raw, *mut Raw, i32) -> HResult;
type FnFindFamily = unsafe extern "system" fn(Raw, *const u16, *mut u32, *mut i32) -> HResult;
type FnGetFamily = unsafe extern "system" fn(Raw, u32, *mut Raw) -> HResult;
type FnMatching = unsafe extern "system" fn(Raw, u32, u32, u32, *mut Raw) -> HResult;
type FnFaceMetrics = unsafe extern "system" fn(Raw, *mut FontMetrics);
type FnDesignMetrics =
    unsafe extern "system" fn(Raw, *const u16, u32, *mut GlyphMetrics, i32) -> HResult;
type FnGlyphIndices = unsafe extern "system" fn(Raw, *const u32, u32, *mut u16) -> HResult;
type FnTryTable =
    unsafe extern "system" fn(Raw, u32, *mut *const u8, *mut u32, *mut Raw, *mut i32) -> HResult;
type FnReleaseTable = unsafe extern "system" fn(Raw, Raw);
type FnRecommended = unsafe extern "system" fn(Raw, f32, f32, u32, Raw, *mut u32) -> HResult;
type FnRunAnalysis = unsafe extern "system" fn(
    Raw,
    *const GlyphRun,
    f32,
    *const c_void,
    u32,
    u32,
    f32,
    f32,
    *mut Raw,
) -> HResult;
type FnTexBounds = unsafe extern "system" fn(Raw, u32, *mut Rect) -> HResult;
type FnTexture = unsafe extern "system" fn(Raw, u32, *const Rect, *mut u8, u32) -> HResult;

// IDWriteFactory
const FACTORY_SYSTEM_COLLECTION: usize = 3;
const FACTORY_RENDERING_PARAMS: usize = 10;
const FACTORY_RUN_ANALYSIS: usize = 23;
// IDWriteFontCollection
const COLLECTION_FAMILY: usize = 4;
const COLLECTION_FIND: usize = 5;
// IDWriteFontFamily
const FAMILY_MATCHING: usize = 7;
// IDWriteFont
const FONT_CREATE_FACE: usize = 13;
// IDWriteFontFace
const FACE_METRICS: usize = 8;
const FACE_DESIGN_METRICS: usize = 10;
const FACE_GLYPH_INDICES: usize = 11;
const FACE_TRY_TABLE: usize = 12;
const FACE_RELEASE_TABLE: usize = 13;
const FACE_RECOMMENDED_MODE: usize = 15;
// IDWriteGlyphRunAnalysis
const ANALYSIS_BOUNDS: usize = 3;
const ANALYSIS_TEXTURE: usize = 4;

const MODE_NATURAL: u32 = 4;
const MODE_NATURAL_SYMMETRIC: u32 = 5;
const MEASURING_NATURAL: u32 = 0;
const TEXTURE_CLEARTYPE_3X1: u32 = 1;
const STRETCH_NORMAL: u32 = 5;
const STYLE_NORMAL: u32 = 0;
const STYLE_ITALIC: u32 = 2;

/// Les polices de secours, dans l'ordre, pour un caractere que la famille
/// demandee n'a pas (Segoe UI n'a ni le bemol ni les fleches ▾ ↳).
const FALLBACK: [&str; 4] = [
    "Segoe UI",
    "Segoe UI Symbol",
    "Segoe UI Emoji",
    "Cambria Math",
];

/// La graisse (sans le bit de l'italique ; 0 : normal) et l'italique.
fn weight_style(f: Font) -> (u16, bool) {
    let w = f.weight & !1;
    (if w == 0 { 400 } else { w.min(999) }, f.weight & 1 == 1)
}

/// Un objet COM tenu (une reference), relache a la fin.
struct Com(Raw);

impl Com {
    /// L'entree `i` de la table virtuelle de l'objet.
    ///
    /// # Safety
    /// L'objet est vivant et sa table a au moins `i + 1` entrees.
    unsafe fn slot(&self, i: usize) -> *const c_void {
        // SAFETY: un objet COM commence par un pointeur vers sa table de
        // pointeurs de fonction ; l'appelant garantit l'objet et l'indice.
        unsafe { *(*(self.0 as *const *const *const c_void)).add(i) }
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.0.is_null() {
            return;
        }
        // SAFETY: Release est l'entree 2 de toute table IUnknown ; la
        // reference est a nous et n'est rendue qu'ici.
        unsafe {
            let f = std::mem::transmute::<*const c_void, FnRelease>(self.slot(2));
            f(self.0);
        }
    }
}

/// `DWriteCreateFactory`, cherchee une fois. dwrite.dll reste chargee :
/// LoadLibrary sans FreeLibrary, voulu (voir le module).
fn create_fn() -> Option<CreateFactory> {
    static F: OnceLock<Option<CreateFactory>> = OnceLock::new();
    *F.get_or_init(|| {
        let name = wide("dwrite.dll");
        // SAFETY: nom termine par zero ; une DLL du systeme.
        let h = unsafe { LoadLibraryW(name.as_ptr()) };
        if h.is_null() {
            return None;
        }
        // SAFETY: handle valide, nom termine par zero.
        let p = unsafe { GetProcAddress(h, c"DWriteCreateFactory".as_ptr() as *const u8) };
        // SAFETY: l'adresse de DWriteCreateFactory, de signature documentee.
        (!p.is_null()).then(|| unsafe { std::mem::transmute::<*mut c_void, CreateFactory>(p) })
    })
}

/// Une face de police chargee, et ce qu'on en a deja lu.
struct Face {
    com: Com,
    upem: f32,
    ascent: f32,
    descent: f32,
    gap: f32,
    /// Lu au premier crenage demande.
    kern: Option<Kern>,
    /// Le mode de rendu recommande, par taille en pixels.
    modes: HashMap<u16, u32>,
}

/// Un caractere d'une police : (famille demandee, graisse, italique, caractere).
type CharKey = (u16, u16, bool, char);

/// La source DirectWrite. Une par cache de texte.
///
/// Les champs se relachent dans l'ordre : les faces, puis les reglages, la
/// collection, et la fabrique en dernier.
pub(crate) struct Dw {
    faces: Vec<Face>,
    /// (nom, graisse, italique) -> face (None : introuvable).
    face_ix: HashMap<(u16, u16, bool), Option<u16>>,
    /// (famille demandee, graisse, italique, caractere) -> (face, glyphe).
    resolved: HashMap<CharKey, Option<(u16, u16)>>,
    /// La texture ClearType d'un glyphe, gardee d'un glyphe a l'autre.
    tex: Vec<u8>,
    /// Les familles demandees, puis celles de secours (UTF-16, zero final).
    names: Vec<Vec<u16>>,
    /// Combien de familles demandees (les suivantes sont de secours).
    asked: usize,
    params: Option<Com>,
    coll: Com,
    factory: Com,
}

impl Dw {
    /// La source, ou `None` si DirectWrite manque (Windows XP) ou refuse.
    pub(crate) fn new(families: &[&str]) -> Option<Dw> {
        let create = create_fn()?;
        let mut out = null_mut();
        // SAFETY: fabrique partagee (DWRITE_FACTORY_TYPE_SHARED = 0), IID
        // d'IDWriteFactory, sortie ecrite par l'appel.
        let hr = unsafe { create(0, &IID_FACTORY, &mut out) };
        if hr < 0 || out.is_null() {
            return None;
        }
        let factory = Com(out);
        let mut c = null_mut();
        // SAFETY: GetSystemFontCollection(&coll, checkForUpdates = FALSE).
        let hr = unsafe {
            let f = std::mem::transmute::<*const c_void, FnSysCollection>(
                factory.slot(FACTORY_SYSTEM_COLLECTION),
            );
            f(factory.0, &mut c, 0)
        };
        if hr < 0 || c.is_null() {
            return None;
        }
        let coll = Com(c);
        let mut p = null_mut();
        // SAFETY: CreateRenderingParams(&params) : les reglages du systeme,
        // pour le mode de rendu recommande.
        let hr = unsafe {
            let f =
                std::mem::transmute::<*const c_void, FnOut>(factory.slot(FACTORY_RENDERING_PARAMS));
            f(factory.0, &mut p)
        };
        let params = (hr >= 0 && !p.is_null()).then_some(Com(p));
        let mut names: Vec<Vec<u16>> = families.iter().map(|f| wide(f)).collect();
        if names.is_empty() {
            names.push(wide("Segoe UI"));
        }
        let asked = names.len();
        names.extend(FALLBACK.iter().map(|f| wide(f)));
        let mut dw = Dw {
            factory,
            coll,
            params,
            names,
            asked,
            faces: Vec::new(),
            face_ix: HashMap::new(),
            resolved: HashMap::new(),
            tex: Vec::new(),
        };
        // Sans la premiere famille (ou Segoe UI), rien ne se dessinerait.
        let f0 = Font::new(0, 12, 400);
        dw.primary(f0)?;
        Some(dw)
    }

    /// La face (nom `slot`, graisse, italique), chargee au premier besoin.
    fn face(&mut self, slot: usize, weight: u16, italic: bool) -> Option<u16> {
        let key = (slot as u16, weight, italic);
        if let Some(&ix) = self.face_ix.get(&key) {
            return ix;
        }
        let ix = self.load_face(slot, weight, italic).map(|face| {
            self.faces.push(face);
            (self.faces.len() - 1) as u16
        });
        self.face_ix.insert(key, ix);
        ix
    }

    fn load_face(&self, slot: usize, weight: u16, italic: bool) -> Option<Face> {
        let name = self.names.get(slot)?;
        let (mut index, mut exists) = (0u32, 0i32);
        // SAFETY: FindFamilyName(nom termine par zero, &index, &exists).
        let hr = unsafe {
            let f =
                std::mem::transmute::<*const c_void, FnFindFamily>(self.coll.slot(COLLECTION_FIND));
            f(self.coll.0, name.as_ptr(), &mut index, &mut exists)
        };
        if hr < 0 || exists == 0 {
            return None;
        }
        let mut fam = null_mut();
        // SAFETY: GetFontFamily(index rendu par FindFamilyName, &famille).
        let hr = unsafe {
            let f = std::mem::transmute::<*const c_void, FnGetFamily>(
                self.coll.slot(COLLECTION_FAMILY),
            );
            f(self.coll.0, index, &mut fam)
        };
        if hr < 0 || fam.is_null() {
            return None;
        }
        let fam = Com(fam);
        let style = if italic { STYLE_ITALIC } else { STYLE_NORMAL };
        let mut font = null_mut();
        // SAFETY: GetFirstMatchingFont(graisse, etirement, style, &police) :
        // la face la plus proche (600 -> la vraie demi-graisse).
        let hr = unsafe {
            let f = std::mem::transmute::<*const c_void, FnMatching>(fam.slot(FAMILY_MATCHING));
            f(fam.0, weight as u32, STRETCH_NORMAL, style, &mut font)
        };
        if hr < 0 || font.is_null() {
            return None;
        }
        let font = Com(font);
        let mut face = null_mut();
        // SAFETY: CreateFontFace(&face).
        let hr = unsafe {
            let f = std::mem::transmute::<*const c_void, FnOut>(font.slot(FONT_CREATE_FACE));
            f(font.0, &mut face)
        };
        if hr < 0 || face.is_null() {
            return None;
        }
        let com = Com(face);
        let mut m = FontMetrics::default();
        // SAFETY: GetMetrics ecrit un DWRITE_FONT_METRICS.
        unsafe {
            let f = std::mem::transmute::<*const c_void, FnFaceMetrics>(com.slot(FACE_METRICS));
            f(com.0, &mut m);
        }
        if m.upem == 0 {
            return None;
        }
        Some(Face {
            com,
            upem: m.upem as f32,
            ascent: m.ascent as f32,
            descent: m.descent as f32,
            gap: m.line_gap as f32,
            kern: None,
            modes: HashMap::new(),
        })
    }

    /// La face de la famille de `f` (a defaut celle de la premiere famille,
    /// puis Segoe UI).
    fn primary(&mut self, f: Font) -> Option<u16> {
        let (w, it) = weight_style(f);
        let slot = (f.family as usize).min(self.asked - 1);
        self.face(slot, w, it)
            .or_else(|| self.face(0, w, it))
            .or_else(|| self.face(self.asked, w, it))
    }

    /// Le glyphe de `ch` dans la face `fi` (0 : absent).
    fn gid(&self, fi: u16, ch: char) -> u16 {
        let face = &self.faces[fi as usize];
        let cp = ch as u32;
        let mut g = 0u16;
        // SAFETY: GetGlyphIndices(un point de code, 1, un glyphe).
        let hr = unsafe {
            let f = std::mem::transmute::<*const c_void, FnGlyphIndices>(
                face.com.slot(FACE_GLYPH_INDICES),
            );
            f(face.com.0, &cp, 1, &mut g)
        };
        if hr < 0 { 0 } else { g }
    }

    /// La face et le glyphe de `ch` pour `f` : la famille demandee, sinon une
    /// police de secours, sinon la boite de la famille. `None` : un
    /// caractere de commande, sans glyphe.
    fn resolve(&mut self, f: Font, ch: char) -> Option<(u16, u16)> {
        let (w, it) = weight_style(f);
        let key = (f.family, w, it, ch);
        if let Some(&r) = self.resolved.get(&key) {
            return r;
        }
        let r = self.resolve_new(f, ch);
        self.resolved.insert(key, r);
        r
    }

    fn resolve_new(&mut self, f: Font, ch: char) -> Option<(u16, u16)> {
        if ch.is_control() {
            return None;
        }
        let p = self.primary(f)?;
        let g = self.gid(p, ch);
        if g != 0 {
            return Some((p, g));
        }
        let (w, it) = weight_style(f);
        let own = (f.family as usize).min(self.asked - 1);
        for slot in self.asked..self.names.len() {
            // La famille demandee elle-meme (Segoe UI) : deja vue.
            if self.names[slot] == self.names[own] {
                continue;
            }
            let Some(fi) = self.face(slot, w, it) else {
                continue;
            };
            if fi == p {
                continue;
            }
            let g = self.gid(fi, ch);
            if g != 0 {
                return Some((fi, g));
            }
        }
        Some((p, 0))
    }

    fn design_advance(&self, fi: u16, g: u16) -> f32 {
        let face = &self.faces[fi as usize];
        let mut m = GlyphMetrics::default();
        // SAFETY: GetDesignGlyphMetrics(un glyphe, 1, une mesure, horizontal).
        let hr = unsafe {
            let f = std::mem::transmute::<*const c_void, FnDesignMetrics>(
                face.com.slot(FACE_DESIGN_METRICS),
            );
            f(face.com.0, &g, 1, &mut m, 0)
        };
        if hr < 0 { 0.0 } else { m.advance as f32 }
    }

    /// Le mode de rendu que DirectWrite recommande (la table `gasp`) ; un
    /// mode GDI ou crenele devient NATURAL_SYMMETRIC : la position au quart
    /// de pixel demande un mode naturel.
    fn mode(&mut self, fi: u16, px: u16) -> u32 {
        if let Some(&m) = self.faces[fi as usize].modes.get(&px) {
            return m;
        }
        let params = self.params.as_ref().map_or(null_mut(), |p| p.0);
        let face = &self.faces[fi as usize];
        let mut mode = 0u32;
        // SAFETY: GetRecommendedRenderingMode(taille, 1 px par dip, mesure
        // naturelle, reglages du systeme ou nul, &mode).
        let hr = unsafe {
            let f = std::mem::transmute::<*const c_void, FnRecommended>(
                face.com.slot(FACE_RECOMMENDED_MODE),
            );
            f(
                face.com.0,
                px as f32,
                1.0,
                MEASURING_NATURAL,
                params,
                &mut mode,
            )
        };
        let m = if hr >= 0 && (mode == MODE_NATURAL || mode == MODE_NATURAL_SYMMETRIC) {
            mode
        } else {
            MODE_NATURAL_SYMMETRIC
        };
        self.faces[fi as usize].modes.insert(px, m);
        m
    }

    /// Une table de la police (`tag` dans l'ordre du fichier), copiee.
    fn table(&self, fi: u16, tag: &[u8; 4]) -> Option<Vec<u8>> {
        let face = &self.faces[fi as usize];
        let (mut data, mut size, mut ctx, mut exists) = (null::<u8>(), 0u32, null_mut(), 0i32);
        // SAFETY: TryGetFontTable(tag, &donnees, &taille, &contexte, &existe) ;
        // les donnees restent valides jusqu'a ReleaseFontTable(contexte).
        let hr = unsafe {
            let f = std::mem::transmute::<*const c_void, FnTryTable>(face.com.slot(FACE_TRY_TABLE));
            f(
                face.com.0,
                u32::from_le_bytes(*tag),
                &mut data,
                &mut size,
                &mut ctx,
                &mut exists,
            )
        };
        if hr < 0 {
            return None;
        }
        let out = (exists != 0 && !data.is_null() && size > 0 && size < 32 << 20).then(|| {
            // SAFETY: `size` octets lisibles en `data` jusqu'a la liberation.
            unsafe { std::slice::from_raw_parts(data, size as usize) }.to_vec()
        });
        if exists != 0 {
            // SAFETY: le contexte rendu par TryGetFontTable, rendu une fois.
            unsafe {
                let f = std::mem::transmute::<*const c_void, FnReleaseTable>(
                    face.com.slot(FACE_RELEASE_TABLE),
                );
                f(face.com.0, ctx);
            }
        }
        out
    }

    /// Le crenage de la face `fi`, lu au premier besoin.
    fn kern_of(&mut self, fi: u16) -> &Kern {
        if self.faces[fi as usize].kern.is_none() {
            let k = Kern::load(|tag| self.table(fi, tag));
            self.faces[fi as usize].kern = Some(k);
        }
        self.faces[fi as usize].kern.get_or_insert(Kern::None)
    }

    /// Le glyphe `g` de la face `fi` a `px`, plume a `sub / 4` pixel.
    fn raster(&mut self, fi: u16, g: u16, px: u16, sub: u8) -> Option<Glyph> {
        let mode = self.mode(fi, px);
        let face = &self.faces[fi as usize];
        let advance = self.design_advance(fi, g) * px as f32 / face.upem;
        let zero = 0.0f32;
        let run = GlyphRun {
            face: face.com.0,
            em: px as f32,
            count: 1,
            indices: &g,
            advances: &zero,
            offsets: null(),
            sideways: 0,
            bidi: 0,
        };
        let mut an = null_mut();
        // SAFETY: CreateGlyphRunAnalysis(passage d'un glyphe vivant pendant
        // l'appel, 1 px par dip, sans transformation, mode, mesure naturelle,
        // origine (sub / 4, 0), &analyse).
        let hr = unsafe {
            let f = std::mem::transmute::<*const c_void, FnRunAnalysis>(
                self.factory.slot(FACTORY_RUN_ANALYSIS),
            );
            f(
                self.factory.0,
                &run,
                1.0,
                null(),
                mode,
                MEASURING_NATURAL,
                sub as f32 / 4.0,
                0.0,
                &mut an,
            )
        };
        if hr < 0 || an.is_null() {
            return Some(Glyph {
                advance,
                ..Glyph::default()
            });
        }
        let an = Com(an);
        let mut rc = Rect::default();
        // SAFETY: GetAlphaTextureBounds(ClearType 3x1, &rect).
        let hr = unsafe {
            let f = std::mem::transmute::<*const c_void, FnTexBounds>(an.slot(ANALYSIS_BOUNDS));
            f(an.0, TEXTURE_CLEARTYPE_3X1, &mut rc)
        };
        let (w, h) = (rc.r - rc.l, rc.b - rc.t);
        if hr < 0 || w <= 0 || h <= 0 || w > 4096 || h > 4096 {
            // Une espace : une avance, pas d'encre.
            return Some(Glyph {
                advance,
                ..Glyph::default()
            });
        }
        let n = (w * h) as usize;
        self.tex.clear();
        self.tex.resize(n * 3, 0);
        // SAFETY: CreateAlphaTexture(ClearType 3x1, le meme rect, un tampon de
        // 3 octets par pixel du rect).
        let hr = unsafe {
            let f = std::mem::transmute::<*const c_void, FnTexture>(an.slot(ANALYSIS_TEXTURE));
            f(
                an.0,
                TEXTURE_CLEARTYPE_3X1,
                &rc,
                self.tex.as_mut_ptr(),
                (n * 3) as u32,
            )
        };
        if hr < 0 {
            return Some(Glyph {
                advance,
                ..Glyph::default()
            });
        }
        // Le gris de Skia : la moyenne des trois sous-pixels, tronquee.
        let mask = self
            .tex
            .chunks_exact(3)
            .map(|p| ((p[0] as u32 + p[1] as u32 + p[2] as u32) / 3) as u8)
            .collect();
        Some(Glyph {
            w,
            h,
            left: rc.l,
            top: -rc.t,
            advance,
            mask,
        })
    }

    pub(crate) fn metrics(&mut self, f: Font) -> Metrics {
        let p = f.px as f32;
        let Some(fi) = self.primary(f) else {
            return Metrics {
                ascent: p * 0.8,
                descent: p * 0.2,
                line: p * 1.2,
            };
        };
        let face = &self.faces[fi as usize];
        // Comme Chrome : chaque mesure arrondie au pixel.
        let r = |v: f32| (v * p / face.upem + 0.5).floor();
        let (a, d, g) = (r(face.ascent), r(face.descent), r(face.gap.max(0.0)));
        Metrics {
            ascent: a,
            descent: d,
            line: a + d + g,
        }
    }

    pub(crate) fn advance(&mut self, f: Font, ch: char) -> Option<f32> {
        let (fi, g) = self.resolve(f, ch)?;
        let upem = self.faces[fi as usize].upem;
        Some(self.design_advance(fi, g) * f.px as f32 / upem)
    }

    pub(crate) fn glyph_at(&mut self, f: Font, ch: char, sub: u8) -> Option<Glyph> {
        if f.px == 0 {
            return None;
        }
        let (fi, g) = self.resolve(f, ch)?;
        self.raster(fi, g, f.px, sub.min(3))
    }

    pub(crate) fn kern(&mut self, f: Font, a: char, b: char) -> f32 {
        let (Some((fa, ga)), Some((fb, gb))) = (self.resolve(f, a), self.resolve(f, b)) else {
            return 0.0;
        };
        // Pas de crenage entre deux polices, ni avec la boite.
        if fa != fb || ga == 0 || gb == 0 {
            return 0.0;
        }
        let upem = self.faces[fa as usize].upem;
        let k = self.kern_of(fa).get(ga, gb);
        k as f32 * f.px as f32 / upem
    }
}

// SAFETY: les objets de DirectWrite sont utilisables depuis n'importe quel
// fil (la fabrique et les faces sont « free-threaded ») ; ils ne sont touches
// que par `&mut self`, donc par un fil a la fois.
unsafe impl Send for Dw {}
