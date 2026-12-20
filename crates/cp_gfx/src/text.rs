//! Le texte : un cache de glyphes, rempli par la plateforme.
//!
//! Le moteur ne sait pas dessiner une lettre : il demande a une
//! [`GlyphSource`] (DirectWrite, ou GDI a defaut, dans `cp_sys` ; une fausse
//! source dans les tests) le masque de couverture de chaque caractere, une
//! fois par police, par taille et par position sous le pixel, puis le pose.
//!
//! Le modele est celui de Chrome (mesure contre ses rendus de la maquette) :
//!
//! - la plume est un flottant de bout en bout : avances naturelles,
//!   crenage de la police (la paire « AV » se resserre) et espacement des
//!   lettres fractionnaires, jamais arrondis ;
//! - chaque glyphe est rendu a sa position au QUART de pixel (quatre
//!   variantes par caractere, comme Skia) : les ecarts restent reguliers ;
//! - le masque reste une couverture lineaire ; elle est corrigee a la pose
//!   selon la clarte du texte (table de Skia, [`gamma_lut`]) par
//!   [`Canvas::draw_glyph`] ;
//! - la ligne de base, dans une boite, est celle de Chrome (metriques de la
//!   police arrondies, haut de la ligne arrondi au pixel).
//!
//! Le chemin d'une image ne fait aucune allocation : tout ce qui sert a
//! dessiner une chaine deja vue est dans des tables a cle entiere.

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::OnceLock;

use crate::{Canvas, Color};

/// Une police : famille (index dans la liste de la source), taille en pixels,
/// graisse (400 normal, 600 demi-gras, 700 gras ; impaire : italique).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Font {
    pub family: u16,
    pub px: u16,
    pub weight: u16,
}

impl Font {
    pub const fn new(family: u16, px: u16, weight: u16) -> Font {
        Font { family, px, weight }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Metrics {
    /// Du haut de la ligne a la ligne de base.
    pub ascent: f32,
    /// De la ligne de base au bas de la ligne.
    pub descent: f32,
    pub line: f32,
}

/// Un caractere rasterise.
#[derive(Clone, Debug, Default)]
pub struct Glyph {
    pub w: i32,
    pub h: i32,
    /// Du point de plume au bord gauche du masque.
    pub left: i32,
    /// De la ligne de base au HAUT du masque (vers le haut, positif).
    pub top: i32,
    pub advance: f32,
    pub mask: Vec<u8>,
}

/// Ce que la plateforme sait faire d'une police. Seuls `metrics` et `glyph`
/// sont obligatoires : une source qui ne sait ni poser au quart de pixel ni
/// crener (GDI, les fausses sources des tests) garde les valeurs par defaut.
pub trait GlyphSource: Send {
    fn metrics(&mut self, f: Font) -> Metrics;

    /// Le glyphe de `ch`, plume sur un pixel entier.
    fn glyph(&mut self, f: Font, ch: char) -> Option<Glyph>;

    /// Combien de positions sous le pixel la source sait rendre : 1 (pixel
    /// entier), 2 ou 4 (au quart de pixel, comme Chrome).
    fn subpixel(&self) -> u8 {
        1
    }

    /// Le glyphe de `ch`, plume a `sub / subpixel()` pixel a droite d'un
    /// pixel entier (`sub` < `subpixel()`).
    fn glyph_at(&mut self, f: Font, ch: char, sub: u8) -> Option<Glyph> {
        let _ = sub;
        self.glyph(f, ch)
    }

    /// L'avance de `ch` sans le rasteriser (mesurer ne doit rien dessiner).
    /// `None` : pas de glyphe, le caractere est saute.
    fn advance(&mut self, f: Font, ch: char) -> Option<f32> {
        self.glyph(f, ch).map(|g| g.advance)
    }

    /// Le crenage de la paire (`a` puis `b`), en pixels, ajoute entre les
    /// deux (negatif : la paire se resserre).
    fn kern(&mut self, f: Font, a: char, b: char) -> f32 {
        let _ = (f, a, b);
        0.0
    }
}

/// Ou poser un texte dans sa boite.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// Un hachage rapide pour des cles entieres (celui de rustc) : le cache est
/// consulte pour chaque lettre de chaque image ; le hachage par defaut,
/// resistant aux attaques, couterait plusieurs fois plus.
#[derive(Default)]
struct Fx(u64);

impl Fx {
    #[inline]
    fn add(&mut self, w: u64) {
        self.0 = (self.0.rotate_left(5) ^ w).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

impl Hasher for Fx {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.add(b as u64);
        }
    }
    fn write_u8(&mut self, i: u8) {
        self.add(i as u64);
    }
    fn write_u16(&mut self, i: u16) {
        self.add(i as u64);
    }
    fn write_u32(&mut self, i: u32) {
        self.add(i as u64);
    }
    fn write_u64(&mut self, i: u64) {
        self.add(i);
    }
    fn write_usize(&mut self, i: usize) {
        self.add(i as u64);
    }
}

type FxMap<K, V> = HashMap<K, V, BuildHasherDefault<Fx>>;

/// Au-dela, une table du cache est videe (un texte qui change sans cesse,
/// des milliers de paires de crenage : la memoire reste bornee).
const CACHE_MAX: usize = 50_000;

pub struct TextCache {
    src: Box<dyn GlyphSource>,
    /// Les positions sous le pixel de la source (1, 2 ou 4).
    subs: u8,
    glyphs: FxMap<(Font, char, u8), Option<Glyph>>,
    advances: FxMap<(Font, char), Option<f32>>,
    kerns: FxMap<(Font, char, char), f32>,
    metrics: FxMap<Font, Metrics>,
}

/// La place d'une plume : le pixel entier et la position sous le pixel,
/// arrondie a la plus proche (Skia ajoute la moitie d'un pas avant de
/// tronquer).
#[inline]
fn place(pen: f32, subs: u8) -> (i32, u8) {
    let n = subs.max(1) as i32;
    let q = (pen * n as f32 + 0.5).floor() as i32;
    (q.div_euclid(n), q.rem_euclid(n) as u8)
}

/// Arrondi au pixel, moitie vers le haut (`LayoutUnit::Round` de Chrome).
#[inline]
fn round_up(v: f32) -> f32 {
    (v + 0.5).floor()
}

impl TextCache {
    pub fn new(src: Box<dyn GlyphSource>) -> TextCache {
        let subs = match src.subpixel() {
            0 | 1 => 1,
            2 | 3 => 2,
            _ => 4,
        };
        TextCache {
            src,
            subs,
            glyphs: FxMap::default(),
            advances: FxMap::default(),
            kerns: FxMap::default(),
            metrics: FxMap::default(),
        }
    }

    pub fn metrics(&mut self, f: Font) -> Metrics {
        let src = &mut self.src;
        *self.metrics.entry(f).or_insert_with(|| src.metrics(f))
    }

    /// Le glyphe pose a la position `sub` sous le pixel.
    fn glyph_at(&mut self, f: Font, ch: char, sub: u8) -> Option<&Glyph> {
        if self.glyphs.len() > CACHE_MAX {
            self.glyphs.clear();
        }
        let src = &mut self.src;
        self.glyphs
            .entry((f, ch, sub))
            .or_insert_with(|| src.glyph_at(f, ch, sub))
            .as_ref()
    }

    /// L'avance de `ch` ; `None` : le caractere n'a pas de glyphe (saute).
    #[inline]
    fn adv(&mut self, f: Font, ch: char) -> Option<f32> {
        if let Some(a) = self.advances.get(&(f, ch)) {
            return *a;
        }
        if self.advances.len() > CACHE_MAX {
            self.advances.clear();
        }
        let a = self.src.advance(f, ch);
        self.advances.insert((f, ch), a);
        a
    }

    /// Le crenage de la paire `a`, `b`.
    #[inline]
    fn kern(&mut self, f: Font, a: char, b: char) -> f32 {
        if let Some(k) = self.kerns.get(&(f, a, b)) {
            return *k;
        }
        if self.kerns.len() > CACHE_MAX {
            self.kerns.clear();
        }
        let k = self.src.kern(f, a, b);
        let k = if k.is_finite() { k } else { 0.0 };
        self.kerns.insert((f, a, b), k);
        k
    }

    /// La largeur du texte, en pixels (avances et crenage).
    pub fn measure(&mut self, f: Font, s: &str) -> f32 {
        self.measure_t(f, s, 0.0)
    }

    /// La largeur avec un espacement des lettres (`track` px entre deux,
    /// fractionnaire).
    pub fn measure_t(&mut self, f: Font, s: &str, track: f32) -> f32 {
        let mut w = 0.0;
        let mut prev: Option<char> = None;
        for ch in s.chars() {
            let Some(a) = self.adv(f, ch) else { continue };
            if let Some(p) = prev {
                w += self.step(f, p, ch, track);
            }
            w += a;
            prev = Some(ch);
        }
        w
    }

    /// L'ecart entre deux lettres : espacement et crenage. Une source qui ne
    /// pose qu'au pixel entier (GDI) l'arrondit : sinon les ecarts
    /// alterneraient (« SEQUENC ER »).
    #[inline]
    fn step(&mut self, f: Font, a: char, b: char, track: f32) -> f32 {
        let k = self.kern(f, a, b);
        self.gap(track + k)
    }

    /// Un ecart, tel que la source peut le poser.
    #[inline]
    fn gap(&self, v: f32) -> f32 {
        if self.subs == 1 { v.round() } else { v }
    }

    /// Le plus long debut de `s` qui tient dans `max_w` avec « … » apres
    /// lui : sa longueur en octets et la largeur de l'ensemble.
    fn cut(&mut self, f: Font, s: &str, max_w: f32, track: f32) -> (usize, f32) {
        let ell = self.adv(f, '…').unwrap_or(0.0);
        let sp = self.gap(track);
        let mut w = 0.0;
        let mut prev: Option<char> = None;
        let mut best = (0, ell);
        for (i, ch) in s.char_indices() {
            let Some(a) = self.adv(f, ch) else { continue };
            let step = match prev {
                Some(p) => self.step(f, p, ch, track),
                None => 0.0,
            };
            let nw = w + step + a;
            if nw + sp + ell > max_w {
                break;
            }
            w = nw;
            prev = Some(ch);
            best = (i + ch.len_utf8(), w + sp + ell);
        }
        best
    }

    /// Le plus long debut de `s` qui tient dans `max_w`, avec « … » s'il a
    /// fallu couper.
    pub fn fit(&mut self, f: Font, s: &str, max_w: f32) -> String {
        if self.measure(f, s) <= max_w {
            return s.to_string();
        }
        let (n, _) = self.cut(f, s, max_w, 0.0);
        let mut out = String::with_capacity(n + 3);
        out.push_str(&s[..n]);
        out.push('…');
        out
    }

    /// Pose `s`, plume en (x, ligne de base y). Rend l'avance totale.
    pub fn draw(&mut self, cv: &mut Canvas<'_>, f: Font, x: f32, y: f32, s: &str, c: Color) -> f32 {
        self.run(cv, f, x, y, s, false, c, 0.0)
    }

    /// [`TextCache::draw`] avec un espacement des lettres (`track` px,
    /// fractionnaire).
    #[allow(clippy::too_many_arguments)]
    pub fn draw_t(
        &mut self,
        cv: &mut Canvas<'_>,
        f: Font,
        x: f32,
        y: f32,
        s: &str,
        c: Color,
        track: f32,
    ) -> f32 {
        self.run(cv, f, x, y, s, false, c, track)
    }

    /// Pose `s` (puis « … » si `ell`) : la plume avance en flottant, chaque
    /// glyphe se pose au quart de pixel (ou au pixel si la source ne sait
    /// pas), la ligne de base au pixel entier.
    #[allow(clippy::too_many_arguments)]
    fn run(
        &mut self,
        cv: &mut Canvas<'_>,
        f: Font,
        x: f32,
        y: f32,
        s: &str,
        ell: bool,
        c: Color,
        track: f32,
    ) -> f32 {
        let (ox, oy) = cv.origin();
        let base = round_up(y + oy) as i32;
        let start = x + ox;
        let mut pen = start;
        let mut prev: Option<char> = None;
        for ch in s.chars() {
            let Some(a) = self.adv(f, ch) else { continue };
            if let Some(p) = prev {
                pen += self.step(f, p, ch, track);
            }
            self.put(cv, f, ch, pen, base, c);
            pen += a;
            prev = Some(ch);
        }
        // « … » sans crenage : Chrome le pose a part.
        if ell {
            if let Some(a) = self.adv(f, '…') {
                if prev.is_some() {
                    pen += self.gap(track);
                }
                self.put(cv, f, '…', pen, base, c);
                pen += a;
            }
        }
        pen - start
    }

    /// Un glyphe, plume en `pen` (surface, flottant), ligne de base `base`.
    #[inline]
    #[allow(clippy::too_many_arguments)]
    fn put(&mut self, cv: &mut Canvas<'_>, f: Font, ch: char, pen: f32, base: i32, c: Color) {
        let (ix, sub) = place(pen, self.subs);
        let (ox, oy) = cv.origin();
        if let Some(g) = self.glyph_at(f, ch, sub) {
            if g.w > 0 && g.h > 0 {
                // draw_glyph ajoute l'origine (arrondie) : on la retire ici.
                let (rx, ry) = (ox.round() as i32, oy.round() as i32);
                cv.draw_glyph(&g.mask, g.w, g.h, ix + g.left - rx, base - g.top - ry, c);
            }
        }
    }

    /// Pose `s` dans la boite, centre verticalement, coupe avec « … » si trop
    /// long.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_in(
        &mut self,
        cv: &mut Canvas<'_>,
        f: Font,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        s: &str,
        c: Color,
        align: Align,
    ) {
        self.draw_in_t(cv, f, x, y, w, h, s, c, align, 0.0);
    }

    /// [`TextCache::draw_in`] avec un espacement des lettres (`track` px).
    ///
    /// La ligne de base est celle d'un texte centre par Chrome (flex,
    /// bouton) : la ligne (ascent + descent de la police, arrondis) centree
    /// dans la boite, son haut arrondi au pixel. Mesure sur Chrome : 95
    /// boites sur 95, de 9 a 13 px et de 12 a 30 px de haut.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_in_t(
        &mut self,
        cv: &mut Canvas<'_>,
        f: Font,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        s: &str,
        c: Color,
        align: Align,
        track: f32,
    ) {
        let m = self.metrics(f);
        let top = y + (h - (m.ascent + m.descent)) * 0.5;
        self.boxed(cv, f, x, top + m.ascent, w, s, c, align, track);
    }

    /// Pose `s` dans une boite qui est une LIGNE de texte (le `line-height`
    /// CSS vaut `h`) : Chrome y arrondit la demi-interligne vers le BAS (un
    /// texte de 11 px dans une ligne de 14 : ligne de base a 11 du haut, et
    /// pas a 12 comme dans un bouton de 14). Mesure sur Chrome : 95 sur 95.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_in_line(
        &mut self,
        cv: &mut Canvas<'_>,
        f: Font,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        s: &str,
        c: Color,
        align: Align,
    ) {
        self.draw_in_line_t(cv, f, x, y, w, h, s, c, align, 0.0);
    }

    /// [`TextCache::draw_in_line`] avec un espacement des lettres.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_in_line_t(
        &mut self,
        cv: &mut Canvas<'_>,
        f: Font,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        s: &str,
        c: Color,
        align: Align,
        track: f32,
    ) {
        let m = self.metrics(f);
        let top = y + ((h - (m.ascent + m.descent)) * 0.5).floor();
        self.boxed(cv, f, x, top + m.ascent, w, s, c, align, track);
    }

    /// Pose `s` sur la ligne de base `base`, aligne dans [x, x + w], coupe
    /// avec « … » si trop long ; sans allocation.
    #[allow(clippy::too_many_arguments)]
    fn boxed(
        &mut self,
        cv: &mut Canvas<'_>,
        f: Font,
        x: f32,
        base: f32,
        w: f32,
        s: &str,
        c: Color,
        align: Align,
        track: f32,
    ) {
        let full = self.measure_t(f, s, track);
        let (n, tw) = if full <= w {
            (s.len(), full)
        } else {
            self.cut(f, s, w, track)
        };
        // Chrome compte l'espacement apres la derniere lettre dans la
        // largeur de la ligne : centre, l'encre se decale d'un demi-espace.
        let drawn = n > 0 || n < s.len();
        let lw = if drawn { tw + self.gap(track) } else { tw };
        let tx = match align {
            Align::Left => x,
            Align::Center => x + (w - lw) * 0.5,
            Align::Right => x + w - lw,
        };
        self.run(cv, f, tx, base, &s[..n], n < s.len(), c, track);
    }

    /// Nombre de glyphes en cache (diagnostic).
    pub fn cached(&self) -> usize {
        self.glyphs.len()
    }
}

/// La table de correction de la couverture d'un texte de couleur `c`, celle
/// de Skia (donc de Chrome) : contraste 1, gamma 2,2, la clarte du texte
/// reduite a huit niveaux (3 bits, comme `SkTMaskGamma<3,3,3>`). Un texte
/// clair sur fond sombre releve ses demi-couvertures (0,5 -> 0,73 pour le
/// blanc : sinon il parait maigre) ; un texte sombre les garde presque.
/// Mesure contre Chrome : c'est la combinaison la plus proche de toutes
/// celles essayees (gamma 1,8 a 2,6, contraste 0,5 a 1,5).
pub fn gamma_lut(c: Color) -> &'static [u8; 256] {
    static LUTS: OnceLock<[[u8; 256]; 8]> = OnceLock::new();
    let luts = LUTS.get_or_init(|| {
        let mut t = [[0u8; 256]; 8];
        for (i, row) in t.iter_mut().enumerate() {
            build_lut(row, scale255_3(i as u32), 1.0, 2.2);
        }
        t
    });
    // La clarte de Skia (Rec. 709 entiere), puis ses trois bits de poids fort.
    let lum = (c.r as u32 * 54 + c.g as u32 * 183 + c.b as u32 * 19) >> 8;
    &luts[(lum >> 5).min(7) as usize]
}

/// Un niveau de 3 bits etendu a 8 (`sk_t_scale255<3>`) : 0, 36, 73 ... 255.
fn scale255_3(i: u32) -> u32 {
    (i << 5) | (i << 2) | (i >> 1)
}

/// `SkTMaskGamma_build_correcting_lut`, operation par operation (en f32).
fn build_lut(table: &mut [u8; 256], lum: u32, contrast: f32, gamma: f32) {
    let src = lum as f32 / 255.0;
    let lin_src = src.powf(gamma);
    let dst = 1.0 - src;
    let lin_dst = dst.powf(gamma);
    // Le contraste s'efface quand le texte devient blanc.
    let adj = contrast * lin_dst;
    for (i, out) in table.iter_mut().enumerate() {
        let raw = i as f32 / 255.0;
        let srca = raw + (1.0 - raw) * adj * raw;
        let v = if (src - dst).abs() < 1.0 / 256.0 {
            srca
        } else {
            let lin_out = lin_src * srca + (1.0 - srca) * lin_dst;
            let o = lin_out.powf(1.0 / gamma);
            // Ce que la composition fera ensuite, defait d'avance.
            (o - dst) / (src - dst)
        };
        *out = (255.0 * v + 0.5).floor().clamp(0.0, 255.0) as u8;
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::{Scratch, Surface, rgb};

    /// Une source de test : chaque caractere est un pave plein de
    /// `px/2 x px*0.7`, avance `px/2 + 1`.
    pub struct Boxes;

    impl GlyphSource for Boxes {
        fn metrics(&mut self, f: Font) -> Metrics {
            let p = f.px as f32;
            Metrics {
                ascent: p * 0.8,
                descent: p * 0.2,
                line: p * 1.2,
            }
        }
        fn glyph(&mut self, f: Font, ch: char) -> Option<Glyph> {
            let w = (f.px / 2) as i32;
            let h = (f.px as f32 * 0.7) as i32;
            if ch == ' ' {
                return Some(Glyph {
                    advance: w as f32 + 1.0,
                    ..Glyph::default()
                });
            }
            Some(Glyph {
                w,
                h,
                left: 0,
                top: h,
                advance: w as f32 + 1.0,
                mask: vec![255; (w * h) as usize],
            })
        }
    }

    #[test]
    fn mesurer_et_couper() {
        let mut t = TextCache::new(Box::new(Boxes));
        let f = Font::new(0, 12, 400);
        assert_eq!(t.measure(f, "abc"), 21.0);
        let s = t.fit(f, "abcdefgh", 30.0);
        assert!(s.ends_with('…'));
        assert!(t.measure(f, &s) <= 30.0);
    }

    /// Une source au quart de pixel, avec crenage, qui note chaque glyphe
    /// demande (caractere, position sous le pixel).
    struct Quarter(Arc<Mutex<Vec<(char, u8)>>>);

    impl GlyphSource for Quarter {
        fn metrics(&mut self, _f: Font) -> Metrics {
            Metrics {
                ascent: 12.0,
                descent: 3.0,
                line: 15.0,
            }
        }
        fn glyph(&mut self, f: Font, ch: char) -> Option<Glyph> {
            self.glyph_at(f, ch, 0)
        }
        fn subpixel(&self) -> u8 {
            4
        }
        fn glyph_at(&mut self, _f: Font, ch: char, sub: u8) -> Option<Glyph> {
            self.0.lock().unwrap().push((ch, sub));
            Some(Glyph {
                w: 2,
                h: 2,
                left: 0,
                top: 2,
                advance: 5.3,
                mask: vec![255; 4],
            })
        }
        fn advance(&mut self, _f: Font, _ch: char) -> Option<f32> {
            Some(5.3)
        }
        fn kern(&mut self, _f: Font, a: char, b: char) -> f32 {
            if (a, b) == ('A', 'V') { -0.75 } else { 0.0 }
        }
    }

    #[test]
    fn le_crenage_et_l_espacement_restent_fractionnaires() {
        let log = Arc::new(Mutex::new(Vec::new()));
        let mut t = TextCache::new(Box::new(Quarter(log.clone())));
        let f = Font::new(0, 11, 400);
        // 3 avances, un crenage (A V), deux espacements de 0,55 : rien d'arrondi.
        let w = t.measure_t(f, "AVA", 0.55);
        assert!((w - (5.3 * 3.0 - 0.75 + 2.0 * 0.55)).abs() < 1e-4, "{w}");
        let mut s = Surface::new(40, 20);
        let mut k = Scratch::default();
        let mut cv = Canvas::new(&mut s, &mut k);
        let adv = t.draw_t(&mut cv, f, 10.3, 14.0, "AVA", rgb(255, 255, 255), 0.55);
        assert!((adv - w).abs() < 1e-4);
        // Plumes : 10,3 -> (10, 1/4) ; 15,4 -> (15, 2/4) ; 21,25 -> (21, 1/4),
        // ce dernier deja en cache (le premier A).
        assert_eq!(*log.lock().unwrap(), vec![('A', 1), ('V', 2)]);
        assert_eq!(s.get(10, 12) >> 24, 255);
        assert_eq!(s.get(15, 12) >> 24, 255);
        assert_eq!(s.get(21, 12) >> 24, 255);
        assert_eq!(s.get(13, 12) >> 24, 0);
        // Deuxieme passe : tout vient du cache.
        log.lock().unwrap().clear();
        let mut cv = Canvas::new(&mut s, &mut k);
        t.draw_t(&mut cv, f, 10.3, 14.0, "AVA", rgb(255, 255, 255), 0.55);
        assert!(log.lock().unwrap().is_empty());
    }

    #[test]
    fn la_place_arrondit_au_quart_le_plus_proche() {
        assert_eq!(place(10.0, 4), (10, 0));
        assert_eq!(place(10.12, 4), (10, 0));
        assert_eq!(place(10.13, 4), (10, 1));
        assert_eq!(place(10.9, 4), (11, 0));
        assert_eq!(place(-0.3, 4), (-1, 3));
        assert_eq!(place(10.5, 1), (11, 0));
        assert_eq!(place(10.49, 1), (10, 0));
    }

    #[test]
    fn la_ligne_de_base_est_celle_de_chrome() {
        let log = Arc::new(Mutex::new(Vec::new()));
        let mut t = TextCache::new(Box::new(Quarter(log)));
        let f = Font::new(0, 11, 400);
        let mut s = Surface::new(60, 40);
        let mut k = Scratch::default();
        // Ascent 12, descent 3 (11 px). Bouton de 20 : haut 2,5 -> 3, base 15.
        let mut cv = Canvas::new(&mut s, &mut k);
        t.draw_in(
            &mut cv,
            f,
            0.0,
            0.0,
            60.0,
            20.0,
            "A",
            rgb(255, 255, 255),
            Align::Left,
        );
        assert_eq!(s.get(0, 14) >> 24, 255);
        assert_eq!(s.get(0, 15) >> 24, 0);
        assert_eq!(s.get(0, 12) >> 24, 0);
        // Ligne de 20 (line-height) : demi-interligne 2,5 -> 2, base 14.
        let mut s = Surface::new(60, 40);
        let mut cv = Canvas::new(&mut s, &mut k);
        t.draw_in_line(
            &mut cv,
            f,
            0.0,
            0.0,
            60.0,
            20.0,
            "A",
            rgb(255, 255, 255),
            Align::Left,
        );
        assert_eq!(s.get(0, 13) >> 24, 255);
        assert_eq!(s.get(0, 14) >> 24, 0);
    }

    #[test]
    fn trop_long_se_coupe_sans_depasser() {
        let mut t = TextCache::new(Box::new(Boxes));
        let f = Font::new(0, 12, 400);
        let mut s = Surface::new(100, 20);
        let mut k = Scratch::default();
        let mut cv = Canvas::new(&mut s, &mut k);
        // Chaque lettre : 6 px d'encre, 7 d'avance ; « … » pareil.
        t.draw_in_t(
            &mut cv,
            f,
            0.0,
            0.0,
            30.0,
            20.0,
            "abcdefgh",
            rgb(255, 255, 255),
            Align::Left,
            0.5,
        );
        // Une source au pixel entier : l'ecart de 0,5 s'arrondit a 1. « abc »
        // + « … » ferait 31 px : « ab… », a 0, 8 et 16.
        for y in 0..20 {
            for x in 22..100 {
                assert_eq!(s.get(x, y) >> 24, 0, "encre en ({x}, {y})");
            }
        }
        for x in [0, 8, 16] {
            assert!((0..20).any(|y| s.get(x, y) >> 24 == 255), "rien en {x}");
        }
        assert!((0..20).all(|y| s.get(7, y) >> 24 == 0));
    }

    #[test]
    fn la_table_de_correction_est_celle_de_skia() {
        // Valeurs de SkTMaskGamma (contraste 1, gamma 2,2), calculees a part.
        let white = gamma_lut(rgb(240, 240, 240));
        assert_eq!(
            [
                white[0], white[32], white[64], white[128], white[192], white[255]
            ],
            [0, 99, 136, 186, 224, 255]
        );
        let label = gamma_lut(rgb(189, 189, 189));
        assert_eq!(
            [label[32], label[64], label[128], label[192]],
            [55, 97, 162, 213]
        );
        let dark = gamma_lut(rgb(13, 42, 35));
        assert_eq!(
            [dark[0], dark[32], dark[64], dark[128], dark[192], dark[255]],
            [0, 29, 59, 120, 184, 255]
        );
        for t in [white, label, dark] {
            assert!(t.windows(2).all(|w| w[0] <= w[1]));
        }
    }
}
