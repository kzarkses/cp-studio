//! Le menu rapide d'ajout d'effet (la maquette `FxPopup.dc.html`) : TOUT le
//! catalogue dans un popover, sans bouton vers le navigateur d'effets.
//!
//! - En haut, la recherche (le clavier y est des l'ouverture), « Ours first »
//!   (nos effets avant les tiers ; l'appelant le garde) et la croix.
//! - A gauche, le rail des sections : ALL, RECENT, OURS (ses familles),
//!   THIRD-PARTY (par sorte ou par editeur), FAVORITES, chacune son compte.
//! - A droite, la liste : sections, groupes, lignes (glyphe, nom, pastille,
//!   format, etoile). Fleches, Entree, Echap ; la souris qui passe choisit.
//! - En bas, les touches et le compte ; la poignee agrandit le popover.
//! - Sur la WorkStation, LES LOTS sous la recherche : `quick/batch.rs`. La
//!   liste suit alors le caractere de ROLL : ses effets d'abord, les autres
//!   eteints, et trois marques par ligne disent a quels caracteres l'effet
//!   appartient (un clic change ; garde avec les favoris).
//!
//! Des milliers d'effets : le modele (les lignes montrees et leurs hauteurs)
//! se refait seulement quand la recherche, la section, l'ordre ou un favori
//! change ; une image ne dessine que les lignes visibles, sans rien allouer.

use cp_gfx::text::{Align, TextCache};
use cp_gfx::{Canvas, Color, rgba};

use super::{BatchOut, Out, Pal, R, body, draw_field_bare, put, shadow};
use crate::paint::{Corners, rline, rline_c, rrect, rrect_c};
use crate::tokens::Role;
use crate::{Button, Ev, IconCache, Mods, TextField, Theme, Tokens, vk};

pub mod batch;

use batch::QuickBatch;

/// Le voile sous le popover (la maquette : #101010 a 50 %).
const VEIL: Color = rgba(16, 16, 16, 128);
/// La taille de la maquette (px a 100 %).
pub const QUICK_SIZE: (f32, f32) = (700.0, 474.0);
/// La plus petite taille que la poignee laisse (px a 100 %).
const QUICK_MIN: (f32, f32) = (420.0, 260.0);
/// Les recents montres au plus.
pub const QUICK_RECENT: usize = 8;

// ---------------------------------------------------------------------------
// Ce que l'appelant donne
// ---------------------------------------------------------------------------

/// Les petits signes : un par famille (les notres), la prise (les tiers), le
/// clavier (les instruments).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Glyph {
    Dynamics,
    Filter,
    Modulation,
    Delay,
    Distortion,
    Pitch,
    Rhythm,
    Stereo,
    Texture,
    Instrument,
    Eq,
    Plug,
}

// Les traces de la maquette (grille de 12) portes sur la grille de 24 des
// icones : (trace, remplissage, epaisseur sur 24).
const G_DYN: &str = "M2 22L11 13L22 9";
const G_FLT: &str = "M2 8h11C16 8 17 5 18 8l4 12";
const G_MOD: &str = "M2 12C6 2 9 2 12 12S18 22 22 12";
const G_DLY: &str = "M4 6v12M11 9v6M18 11v2";
const G_DST: &str = "M2 12L5 5H10L14 19H19L22 12";
const G_PIT: &str = "M7 21V3M3 7l4-4 4 4M17 3v18M13 17l4 4 4-4";
const G_RHY: &str = "M2 18H5V6H10V18H14V6H19V18H22";
const G_STE: &str = "M9 6a6 6 0 1 0 0 12 6 6 0 1 0 0-12zM15 6a6 6 0 1 0 0 12 6 6 0 1 0 0-12z";
const G_TEX: &str = "M5 6h.2M12 4h.2M19 7h.2M7 14h.2M14 13h.2M10 20h.2M19 18h.2";
const G_INS: &str = "M3 5h18v14H3zM9 5v9M15 5v9";
const G_EQ: &str = "M2 14c4 0 5-8 9-8S15 18 19 18 22 12 22 12";
const G_PLUG: &str = "M9 3V8M15 3V8M6 8h12v4a6 6 0 0 1-12 0zM12 18v3";
const G_CLOCK: &str = "M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0zM12 7V12l3.6 2.4";
const G_HOUSE: &str = "M3 12.4L12 4l9 8.4M6 10v10h12V10";
const G_ALL: &str = "M4 6h16M4 12h16M4 18h16";
pub(crate) const G_STAR: &str =
    "M12 2.6l2.84 5.9 6.46.84-4.72 4.48 1.2 6.4L12 17.1l-5.78 3.12 1.2-6.4L2.7 9.34l6.46-.84z";
const G_SEARCH: &str = "M17 10a7 7 0 1 0-14 0 7 7 0 1 0 14 0zM16 16l6 6";
pub(crate) const G_X: &str = "M6 6l12 12M18 6L6 18";
/// L'oreille : ce qui ecoute, ou peut ecouter, une autre piste.
const G_EAR: &str = "M6.4 9.2a5.8 5.8 0 0 1 11.6 0c0 4.6-4.4 5.2-4.4 8.6a3.4 3.4 0 0 1-6.4 1.4M9.8 9.8a2.6 2.6 0 0 1 5-.6";
pub(crate) const G_TRASH: &str = "M4 7h16M9 7V4h6v3M6 7l1 14h10l1-14";
const G_CHECK: &str = "M4 13l5 5L20 6";
const G_DASH: &str = "M4 12h16";
const G_CHEV_DOWN: &str = "M6 9l6 6 6-6";
const G_CHEV_RIGHT: &str = "M9 6l6 6-6 6";
const G_GRIP: &str = "M21.6 7.2L7.2 21.6M21.6 14.4L14.4 21.6";

impl Glyph {
    /// Les familles de nos effets, dans l'ordre de `cp_fxlist::house::Family`.
    pub const FAMILIES: [Glyph; 9] = [
        Glyph::Dynamics,
        Glyph::Filter,
        Glyph::Modulation,
        Glyph::Delay,
        Glyph::Distortion,
        Glyph::Pitch,
        Glyph::Rhythm,
        Glyph::Stereo,
        Glyph::Texture,
    ];

    /// Le signe d'une categorie de REAPER (« EQ », « Delay », « Synth »...).
    pub fn of_category(name: &str) -> Glyph {
        let l = name.to_lowercase();
        let has = |w: &str| l.contains(w);
        if has("instrument") || has("synth") || has("sampler") || has("drum") {
            Glyph::Instrument
        } else if l == "eq" || l.starts_with("eq ") || has(" eq") || has("equal") {
            Glyph::Eq
        } else if has("dynamic") || has("compress") || has("limit") || has("gate") {
            Glyph::Dynamics
        } else if has("delay") || has("reverb") || has("echo") {
            Glyph::Delay
        } else if has("pitch") || has("tun") {
            Glyph::Pitch
        } else if has("distort") || has("satur") || has("lo-fi") || has("lofi") {
            Glyph::Distortion
        } else if has("filter") {
            Glyph::Filter
        } else if has("modulat") || has("chorus") || has("flang") || has("phas") {
            Glyph::Modulation
        } else if has("stereo") || has("spatial") || has("imag") {
            Glyph::Stereo
        } else {
            Glyph::Plug
        }
    }

    /// Le signe dans un carre de `size` px, son coin en (x, y).
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        self,
        cv: &mut Canvas<'_>,
        icons: &mut IconCache,
        x: f32,
        y: f32,
        size: f32,
        c: Color,
    ) {
        let (st, fi, sw) = self.path();
        glyph_ui(cv, icons, st, fi, sw, x, y, size, c);
    }

    /// (trace, remplissage, epaisseur sur la grille de 24).
    fn path(self) -> (&'static str, &'static str, f32) {
        match self {
            Glyph::Dynamics => (G_DYN, "", 2.6),
            Glyph::Filter => (G_FLT, "", 2.6),
            Glyph::Modulation => (G_MOD, "", 2.6),
            Glyph::Delay => (G_DLY, "", 2.6),
            Glyph::Distortion => (G_DST, "", 2.6),
            Glyph::Pitch => (G_PIT, "", 2.6),
            Glyph::Rhythm => (G_RHY, "", 2.6),
            Glyph::Stereo => (G_STE, "", 2.6),
            Glyph::Texture => (G_TEX, "", 4.0),
            Glyph::Instrument => (G_INS, "", 2.4),
            Glyph::Eq => (G_EQ, "", 2.4),
            Glyph::Plug => (G_PLUG, "", 2.4),
        }
    }
}

/// L'oreille dans un carre de `size` px, son coin en (x, y).
pub fn draw_ear(cv: &mut Canvas<'_>, icons: &mut IconCache, x: f32, y: f32, size: f32, c: Color) {
    glyph_ui(cv, icons, G_EAR, "", 2.6, x, y, size, c);
}

/// Un effet du menu rapide.
#[derive(Clone, Debug, PartialEq)]
pub struct QuickItem {
    /// Ce que rend son choix (`Out::Pick`).
    pub id: u32,
    pub name: String,
    /// La pastille : la famille (les notres) ou l'editeur (les tiers).
    pub tag: String,
    /// Le format, discret a droite (« VST3 ») ; vide pour les notres.
    pub fmt: String,
    pub glyph: Glyph,
    /// Un des notres (sinon un tiers).
    pub ours: bool,
    /// Son groupe : sa famille (les notres) ou sa sorte (les tiers), un rang
    /// de [`QuickData::ours`] ou de [`QuickData::types`].
    pub group: u16,
    /// Son editeur (les tiers) : un rang de [`QuickData::vendors`].
    pub vendor: u16,
    pub fav: bool,
    /// Un lot peut le tirer (ni un instrument, ni une chaine).
    pub rolls: bool,
    /// Les caracteres de ROLL qui le tirent (bits 0..2, [`crate::kinds`]).
    pub kinds: u8,
    /// Il peut ecouter une autre piste (l'oreille, dans la Session).
    pub hears: bool,
    /// Ce que la recherche lit (minuscules) : nom, editeur, sorte...
    pub hay: String,
}

/// Un groupe : une famille, une sorte, un editeur.
#[derive(Clone, Debug, PartialEq)]
pub struct QuickGroup {
    pub label: String,
    pub glyph: Glyph,
}

/// Tout ce que montre le menu rapide.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct QuickData {
    /// Les notres d'abord (famille par famille), puis les tiers ; chaque
    /// groupe montre ses effets dans cet ordre.
    pub items: Vec<QuickItem>,
    pub ours: Vec<QuickGroup>,
    pub types: Vec<QuickGroup>,
    pub vendors: Vec<QuickGroup>,
    /// Les derniers poses, le plus recent en tete (des rangs de `items`).
    pub recent: Vec<usize>,
    /// Nos effets avant les tiers.
    pub ours_first: bool,
    /// Les tiers par editeur (sinon par sorte).
    pub by_vendor: bool,
    /// La taille (px a 100 %) ; aucune : celle de la maquette.
    pub size: Option<(f32, f32)>,
    /// Les lots de la piste ; aucun : la bande ne se montre pas (la Session,
    /// Guitar Tab).
    pub batch: Option<QuickBatch>,
}

/// Ce que le menu rapide rend sans se fermer : l'appelant le garde.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum QuickOut {
    /// L'etoile d'une ligne : son numero, favori ou plus.
    Fav(u32, bool),
    /// Les marques d'une ligne : son numero, ses caracteres.
    Kinds(u32, u8),
    OursFirst(bool),
    ByVendor(bool),
    /// La taille tiree a la poignee (px a 100 %), au relachement.
    Size(f32, f32),
}

// ---------------------------------------------------------------------------
// L'etat
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sec {
    Recent,
    Ours,
    Third,
    Fav,
}

impl Sec {
    fn label(self) -> &'static str {
        match self {
            Sec::Recent => "RECENT",
            Sec::Ours => "OURS",
            Sec::Third => "THIRD-PARTY",
            Sec::Fav => "FAVORITES",
        }
    }
}

/// Ce que le rail montre.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pick {
    All,
    Sec(Sec),
    Group(Sec, u16),
}

/// Une ligne de la liste.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Line {
    Sec { s: Sec, n: u32 },
    Group { s: Sec, g: u16, n: u32 },
    Row { it: u32 },
}

/// Une ligne du rail.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Rail {
    All,
    Sec(Sec),
    Group(Sec, u16),
    /// Type / Vendor.
    Seg,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct RailRow {
    k: Rail,
    n: u32,
    /// Combien le caractere present peut tirer.
    inn: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Hit {
    None,
    Field,
    Clear,
    First,
    Close,
    Rail(usize),
    Chev(usize),
    Seg(bool),
    Row(usize),
    Star(usize),
    /// Une marque : la ligne, le caractere.
    Mark(usize, u8),
    Thumb,
    Grip,
    Body,
    // La bande des lots (`batch`) ; une tuile, son de : son numero.
    Roll,
    Less,
    More,
    Knobs,
    Kind(u8),
    Prev,
    Next,
    Drop,
    Keep,
    Tile(u32),
    TileDie(u32),
}

#[derive(Clone, Copy, Debug)]
struct Resize {
    mx: f32,
    my: f32,
    w0: f32,
    h0: f32,
}

#[derive(Clone, Debug)]
pub(crate) struct Quick {
    d: QuickData,
    pub(crate) field: TextField,
    /// Les mots tapes (minuscules) ; `nots` : ceux a exclure (« -mot »).
    words: Vec<String>,
    nots: Vec<String>,
    pick: Pick,
    /// Des familles reunies (Ctrl+clic dans le rail) : la liste ne montre
    /// qu'elles, le tirage y pioche. Vide : `pick`.
    picks: Vec<(Sec, u16)>,
    /// Ce qu'un tirage peut prendre (des rangs de `items`), et son nom.
    pool: Vec<u32>,
    pool_txt: String,
    /// Combien il en prendrait sans le caractere.
    pool_all: u32,
    /// Le caractere present a cet effet, au dernier rangement (une marque
    /// changee ne fait pas sauter sa ligne) ; l'effet est dans le lot.
    first: Vec<bool>,
    in_lot: Vec<bool>,
    bt: batch::Geo,
    exp_ours: bool,
    exp_third: bool,
    /// Les effets de chaque famille, sorte, editeur (des rangs de `items`).
    ours_g: Vec<Vec<u32>>,
    type_g: Vec<Vec<u32>>,
    vend_g: Vec<Vec<u32>>,
    /// L'effet repond a la recherche.
    hit: Vec<bool>,
    lines: Vec<Line>,
    /// Les lignes d'effet (des rangs de `lines`), dans l'ordre : le clavier.
    rows: Vec<u32>,
    /// Le haut de chaque ligne (px), puis la hauteur totale.
    ys: Vec<f32>,
    rail: Vec<RailRow>,
    rail_ys: Vec<f32>,
    /// Les effets differents montres.
    unique: u32,
    /// Le rang choisi dans `rows`.
    sel: usize,
    scroll: f32,
    rail_scroll: f32,
    scale: f32,
    /// Le modele est a refaire ; les hauteurs aussi.
    dirty: bool,
    geo: bool,
    /// Le choix doit se voir (apres une fleche).
    reveal: bool,
    view: (f32, f32),
    pub(crate) card: R,
    head: R,
    field_r: R,
    clear_r: R,
    first_r: R,
    close_r: R,
    rail_r: R,
    list_r: R,
    foot: R,
    grip: R,
    notch: Option<f32>,
    /// La largeur des cases Type et Vendor (mesurees a la mise en page).
    seg_w: (f32, f32),
    hover: Hit,
    resize: Option<Resize>,
    /// La barre de defilement tiree : (souris au depart, defilement).
    thumb: Option<(f32, f32)>,
    size: (f32, f32),
    placeholder: String,
}

/// L'effet repond a tous les mots, et a aucun des exclus.
fn matches(hay: &str, words: &[String], nots: &[String]) -> bool {
    words.iter().all(|w| hay.contains(w.as_str())) && !nots.iter().any(|w| hay.contains(w.as_str()))
}

/// La premiere place de `needle` (minuscules) dans `hay`, sans casse : les
/// octets (debut, fin) dans `hay`. Sans rien allouer.
fn find_ci(hay: &str, needle: &str) -> Option<(usize, usize)> {
    if needle.is_empty() {
        return None;
    }
    for (start, _) in hay.char_indices() {
        let mut nd = needle.chars();
        let mut want = nd.next();
        let mut end = start;
        let mut ok = true;
        for (j, c) in hay[start..].char_indices() {
            if want.is_none() {
                break;
            }
            for lc in c.to_lowercase() {
                match want {
                    Some(n) if n == lc => want = nd.next(),
                    _ => {
                        ok = false;
                        break;
                    }
                }
            }
            if !ok {
                break;
            }
            end = start + j + c.len_utf8();
        }
        if ok && want.is_none() {
            return Some((start, end));
        }
    }
    None
}

/// Un nombre ecrit sans allouer.
struct Num {
    buf: [u8; 24],
    at: usize,
}

impl Num {
    fn new(n: u32) -> Num {
        let mut x = Num {
            buf: [0; 24],
            at: 24,
        };
        x.push(n);
        x
    }
    /// « a / b ».
    fn of(a: u32, b: u32) -> Num {
        let mut x = Num::new(b);
        x.at -= 3;
        x.buf[x.at..x.at + 3].copy_from_slice(b" / ");
        x.push(a);
        x
    }
    /// Un nombre devant ce qui est deja ecrit.
    fn push(&mut self, mut n: u32) {
        loop {
            self.at -= 1;
            self.buf[self.at] = b'0' + (n % 10) as u8;
            n /= 10;
            if n == 0 {
                break;
            }
        }
    }
    fn as_str(&self) -> &str {
        std::str::from_utf8(&self.buf[self.at..]).unwrap_or("")
    }
}

impl Quick {
    pub(crate) fn new(d: QuickData) -> Quick {
        let n = d.items.len();
        let mut ours_g = vec![Vec::new(); d.ours.len()];
        let mut type_g = vec![Vec::new(); d.types.len()];
        let mut vend_g = vec![Vec::new(); d.vendors.len()];
        for (i, it) in d.items.iter().enumerate() {
            let i = i as u32;
            if it.ours {
                if let Some(v) = ours_g.get_mut(it.group as usize) {
                    v.push(i);
                }
            } else {
                if let Some(v) = type_g.get_mut(it.group as usize) {
                    v.push(i);
                }
                if let Some(v) = vend_g.get_mut(it.vendor as usize) {
                    v.push(i);
                }
            }
        }
        let size = d.size.unwrap_or(QUICK_SIZE);
        let size = (size.0.max(QUICK_MIN.0), size.1.max(QUICK_MIN.1));
        let mut q = Quick {
            placeholder: format!("Search {n} effects"),
            d,
            field: TextField::default(),
            words: Vec::new(),
            nots: Vec::new(),
            pick: Pick::All,
            picks: Vec::new(),
            pool: Vec::new(),
            pool_txt: String::new(),
            pool_all: 0,
            first: Vec::new(),
            in_lot: Vec::new(),
            bt: batch::Geo::default(),
            exp_ours: true,
            exp_third: false,
            ours_g,
            type_g,
            vend_g,
            hit: Vec::with_capacity(n),
            lines: Vec::with_capacity(n + 64),
            rows: Vec::with_capacity(n + 32),
            ys: Vec::with_capacity(n + 64),
            rail: Vec::new(),
            rail_ys: Vec::new(),
            unique: 0,
            sel: 0,
            scroll: 0.0,
            rail_scroll: 0.0,
            scale: 0.0,
            dirty: true,
            geo: true,
            reveal: false,
            view: (0.0, 0.0),
            card: R::default(),
            head: R::default(),
            field_r: R::default(),
            clear_r: R::default(),
            first_r: R::default(),
            close_r: R::default(),
            rail_r: R::default(),
            list_r: R::default(),
            foot: R::default(),
            grip: R::default(),
            notch: None,
            seg_w: (0.0, 0.0),
            hover: Hit::None,
            resize: None,
            thumb: None,
            size,
        };
        q.sort_kind();
        q.mark_lot();
        q
    }

    // -----------------------------------------------------------------------
    // Le modele
    // -----------------------------------------------------------------------

    /// La recherche a change : tout montrer, le premier choisi.
    fn query_changed(&mut self) {
        self.words.clear();
        self.nots.clear();
        for w in self.field.text.split_whitespace() {
            let w = w.to_lowercase();
            match w.strip_prefix('-') {
                Some(n) if !n.is_empty() => self.nots.push(n.to_string()),
                Some(_) => {}
                None => self.words.push(w),
            }
        }
        self.pick = Pick::All;
        self.sel = 0;
        self.scroll = 0.0;
        self.dirty = true;
        self.sort_kind();
    }

    fn order(&self) -> [Sec; 4] {
        if self.d.ours_first {
            [Sec::Recent, Sec::Ours, Sec::Third, Sec::Fav]
        } else {
            [Sec::Recent, Sec::Third, Sec::Ours, Sec::Fav]
        }
    }

    /// Refait les lignes montrees et le rail.
    fn rebuild(&mut self) {
        let n = self.d.items.len();
        self.hit.clear();
        for it in &self.d.items {
            self.hit.push(matches(&it.hay, &self.words, &self.nots));
        }
        self.lines.clear();
        self.rows.clear();
        let mut shown = vec![false; n];
        // Avec les lots : les effets du caractere d'abord, dans chaque groupe.
        let passes: &[Option<bool>] = match self.d.batch {
            Some(_) => &[Some(true), Some(false)],
            None => &[None],
        };
        let (ps, pg) = match self.pick {
            Pick::All => (None, None),
            Pick::Sec(s) => (Some(s), None),
            Pick::Group(s, g) => (Some(s), Some(g)),
        };
        for s in self.order() {
            if ps.is_some_and(|p| p != s) {
                continue;
            }
            let at = self.lines.len();
            self.lines.push(Line::Sec { s, n: 0 });
            let mut total = 0u32;
            match s {
                // Des familles reunies : elles seules.
                Sec::Recent | Sec::Fav if !self.picks.is_empty() => {}
                Sec::Recent | Sec::Fav => {
                    let list: &[usize] = if s == Sec::Recent {
                        &self.d.recent[..self.d.recent.len().min(QUICK_RECENT)]
                    } else {
                        &[]
                    };
                    let favs = (0..n).filter(|&i| s == Sec::Fav && self.d.items[i].fav);
                    for i in list.iter().copied().chain(favs) {
                        if i < n && self.hit[i] {
                            self.rows.push(self.lines.len() as u32);
                            self.lines.push(Line::Row { it: i as u32 });
                            shown[i] = true;
                            total += 1;
                        }
                    }
                }
                Sec::Ours | Sec::Third => {
                    let groups = match s {
                        Sec::Ours => &self.ours_g,
                        _ if self.d.by_vendor => &self.vend_g,
                        _ => &self.type_g,
                    };
                    for (g, list) in groups.iter().enumerate() {
                        if pg.is_some_and(|p| p as usize != g)
                            || !self.picks.is_empty() && !self.picks.contains(&(s, g as u16))
                        {
                            continue;
                        }
                        let k = list.iter().filter(|&&i| self.hit[i as usize]).count() as u32;
                        if k == 0 {
                            continue;
                        }
                        self.lines.push(Line::Group {
                            s,
                            g: g as u16,
                            n: k,
                        });
                        for want in passes {
                            for &i in list {
                                let k = i as usize;
                                if self.hit[k] && want.is_none_or(|w| self.first[k] == w) {
                                    self.rows.push(self.lines.len() as u32);
                                    self.lines.push(Line::Row { it: i });
                                    shown[k] = true;
                                }
                            }
                        }
                        total += k;
                    }
                }
            }
            if total == 0 {
                self.lines.truncate(at);
            } else {
                self.lines[at] = Line::Sec { s, n: total };
            }
        }
        self.unique = shown.iter().filter(|s| **s).count() as u32;
        self.sel = self.sel.min(self.rows.len().saturating_sub(1));
        self.rebuild_pool();
        self.rebuild_rail();
        self.dirty = false;
        self.geo = true;
    }

    fn rebuild_rail(&mut self) {
        let mut rail = std::mem::take(&mut self.rail);
        rail.clear();
        // Une ligne : combien repondent, combien le caractere peut tirer.
        let tally = |it: &mut dyn Iterator<Item = usize>| -> (u32, u32) {
            it.filter(|&i| self.hit.get(i).copied().unwrap_or(false))
                .fold((0, 0), |(n, k), i| (n + 1, k + u32::from(self.of_kind(i))))
        };
        let cnt = |l: &[u32]| tally(&mut l.iter().map(|&i| i as usize));
        let sum = |g: &[Vec<u32>]| tally(&mut g.iter().flatten().map(|&i| i as usize));
        let (ours, third) = (sum(&self.ours_g), sum(&self.type_g));
        let last = self.d.recent.len().min(QUICK_RECENT);
        let recent = tally(&mut self.d.recent[..last].iter().copied());
        let n = self.d.items.len();
        let fav = tally(&mut (0..n).filter(|&i| self.d.items[i].fav));
        let row = |k: Rail, (n, inn): (u32, u32)| RailRow { k, n, inn };
        rail.push(row(Rail::All, tally(&mut (0..n))));
        rail.push(row(Rail::Sec(Sec::Recent), recent));
        for s in self.order() {
            match s {
                Sec::Ours => {
                    rail.push(row(Rail::Sec(Sec::Ours), ours));
                    if self.exp_ours {
                        for (g, l) in self.ours_g.iter().enumerate() {
                            rail.push(row(Rail::Group(Sec::Ours, g as u16), cnt(l)));
                        }
                    }
                }
                Sec::Third => {
                    rail.push(row(Rail::Sec(Sec::Third), third));
                    if self.exp_third {
                        rail.push(row(Rail::Seg, (0, 0)));
                        let groups = if self.d.by_vendor {
                            &self.vend_g
                        } else {
                            &self.type_g
                        };
                        for (g, l) in groups.iter().enumerate() {
                            if l.is_empty() {
                                continue;
                            }
                            rail.push(row(Rail::Group(Sec::Third, g as u16), cnt(l)));
                        }
                    }
                }
                _ => {}
            }
        }
        rail.push(row(Rail::Sec(Sec::Fav), fav));
        self.rail = rail;
    }

    /// Le modele et ses hauteurs a jour (avant un geste ou une image).
    fn refresh(&mut self) {
        if self.dirty {
            self.rebuild();
        }
        if self.geo {
            self.heights();
        }
    }

    /// Les hauteurs des lignes et du rail, a l'echelle.
    fn heights(&mut self) {
        let (hs, hg, hr) = (self.s(24.0), self.s(24.0), self.s(26.0));
        self.ys.clear();
        let mut y = 0.0;
        for l in &self.lines {
            self.ys.push(y);
            y += match l {
                Line::Sec { .. } => hs,
                Line::Group { .. } => hg,
                Line::Row { .. } => hr,
            };
        }
        self.ys.push(y);
        self.rail_ys.clear();
        let (top, sub, gap) = (self.s(24.0), self.s(20.0), self.s(1.0));
        let mut y = 0.0;
        for r in &self.rail {
            self.rail_ys.push(y);
            y += match r.k {
                Rail::Group(..) => sub,
                _ => top,
            } + gap;
        }
        self.rail_ys.push(y);
        self.geo = false;
    }

    fn group_of(&self, s: Sec, g: u16) -> Option<&QuickGroup> {
        match s {
            Sec::Ours => self.d.ours.get(g as usize),
            Sec::Third if self.d.by_vendor => self.d.vendors.get(g as usize),
            Sec::Third => self.d.types.get(g as usize),
            _ => None,
        }
    }

    // -----------------------------------------------------------------------
    // La geometrie
    // -----------------------------------------------------------------------

    /// Une longueur de la maquette a l'echelle (comme `Theme::s`, l'echelle
    /// de la derniere mise en page : les evenements n'ont pas le theme).
    fn s(&self, v: f32) -> f32 {
        (v * self.scale).round()
    }

    pub(crate) fn layout(
        &mut self,
        th: &Theme,
        text: &mut TextCache,
        w: f32,
        h: f32,
        at: (f32, f32),
    ) {
        let tk = Tokens::of(th);
        if self.scale != th.scale {
            self.scale = th.scale;
            self.geo = true;
        }
        self.refresh();
        self.view = (w, h);
        // Sa taille (deja au moins la plus petite), bornee a la vue : il y
        // tient toujours entier, a 6 px des bords.
        let m = th.s(6.0);
        let cw = th.s(self.size.0).min((w - 2.0 * m).max(0.0)).round();
        let ch = th.s(self.size.1).min((h - 2.0 * m).max(0.0)).round();
        let gap = th.s(10.0);
        let x = (at.0 - cw * 0.5).clamp(m, (w - cw - m).max(m)).round();
        let below = at.1 + gap + ch <= h - m;
        let y = if below {
            at.1 + gap
        } else if at.1 - gap - ch >= m {
            at.1 - gap - ch
        } else {
            (h - ch - m).max(m)
        }
        .round();
        let card = R::new(x, y, cw, ch);
        self.card = card;
        let edge = th.s(18.0);
        self.notch = (below && at.0 >= x + edge && at.0 <= x + cw - edge).then_some(at.0.round());
        let head = R::new(x, y, cw, th.s(40.0));
        self.head = head;
        let cy = head.cy();
        let b24 = th.s(24.0);
        self.close_r = R::new(card.right() - th.s(6.0) - b24, cy - b24 * 0.5, b24, b24);
        let lf = tk.font(Role::LabelSemi);
        let fw = (th.s(8.0)
            + th.s(11.0)
            + th.s(5.0)
            + text.measure_t(lf.font, "Ours first", lf.track)
            + th.s(8.0))
        .round();
        self.first_r = R::new(self.close_r.x - th.s(6.0) - fw, cy - b24 * 0.5, fw, b24);
        let sf = tk.font(Role::SmallSemi);
        let pad = th.s(16.0);
        self.seg_w = (
            (text.measure_t(sf.font, "Type", sf.track) + pad).round(),
            (text.measure_t(sf.font, "Vendor", sf.track) + pad).round(),
        );
        let fx = x + th.s(8.0);
        let f28 = th.s(28.0);
        self.field_r = R::new(fx, cy - f28 * 0.5, self.first_r.x - th.s(6.0) - fx, f28);
        let b20 = th.s(20.0);
        self.clear_r = R::new(
            self.field_r.right() - th.s(4.0) - b20,
            cy - b20 * 0.5,
            b20,
            b20,
        );
        let fh = th.s(28.0);
        self.foot = R::new(x, card.bottom() - fh, cw, fh);
        let g = th.s(14.0);
        self.grip = R::new(card.right() - g, card.bottom() - g, g, g);
        let body_y = self.batch_layout(th, text, x, head.bottom());
        let body_h = (self.foot.y - body_y).max(0.0);
        let rw = th.s(192.0).min((cw * 0.38).round());
        self.rail_r = R::new(x, body_y, rw, body_h);
        self.list_r = R::new(x + rw, body_y, cw - rw, body_h);
        // Le defilement reste dans la liste ; le choix se montre.
        let view_h = self.list_view_h();
        let total = self.ys.last().copied().unwrap_or(0.0);
        if self.reveal {
            self.reveal = false;
            self.show_sel(view_h);
        }
        self.scroll = self.scroll.clamp(0.0, (total - view_h).max(0.0));
        let rail_h = (body_h - th.s(12.0)).max(0.0);
        let rail_total = self.rail_ys.last().copied().unwrap_or(0.0);
        self.rail_scroll = self.rail_scroll.clamp(0.0, (rail_total - rail_h).max(0.0));
    }

    /// La hauteur visible de la liste (sous le bord du bas).
    fn list_view_h(&self) -> f32 {
        (self.list_r.h - self.s(6.0)).max(0.0)
    }

    /// Fait defiler pour que la ligne choisie se voie (sous l'en-tete
    /// colle de sa section).
    fn show_sel(&mut self, view_h: f32) {
        let Some(&li) = self.rows.get(self.sel) else {
            return;
        };
        let li = li as usize;
        let (top, bot) = (self.ys[li], self.ys[li + 1]);
        let sticky = self.s(24.0);
        if top - sticky < self.scroll {
            // Le premier de sa section : l'en-tete se montre avec lui.
            let first_of_sec = self.lines[..li]
                .iter()
                .rev()
                .take_while(|l| !matches!(l, Line::Sec { .. }))
                .all(|l| !matches!(l, Line::Row { .. }));
            self.scroll = if first_of_sec {
                let k = self.lines[..li]
                    .iter()
                    .rposition(|l| matches!(l, Line::Sec { .. }))
                    .unwrap_or(0);
                self.ys[k]
            } else {
                top - sticky
            };
        } else if bot > self.scroll + view_h {
            self.scroll = bot - view_h;
        }
        self.scroll = self.scroll.max(0.0);
    }

    /// La section dont l'en-tete reste colle en haut : (sa ligne, son
    /// decalage vers le haut quand la suivante le pousse).
    fn pinned(&self) -> Option<(usize, f32)> {
        if self.scroll <= 0.0 || self.lines.is_empty() {
            return None;
        }
        let top = self
            .ys
            .partition_point(|y| *y <= self.scroll)
            .saturating_sub(1);
        let k = self.lines[..=top.min(self.lines.len() - 1)]
            .iter()
            .rposition(|l| matches!(l, Line::Sec { .. }))?;
        let hs = self.s(24.0);
        let next = self.lines[k + 1..]
            .iter()
            .position(|l| matches!(l, Line::Sec { .. }))
            .map(|j| self.ys[k + 1 + j] - self.scroll);
        let off = next.map_or(0.0, |ny| (ny - hs).min(0.0));
        Some((k, off))
    }

    /// Les deux cases Type / Vendor d'une ligne du rail.
    fn seg_rects(&self, row: R) -> (R, R) {
        let h = self.s(18.0);
        let x = row.x + self.s(22.0);
        let y = row.y + self.s(2.0);
        let a = R::new(x, y, self.seg_w.0, h);
        let b = R::new(a.right() - 1.0, y, self.seg_w.1, h);
        (a, b)
    }

    /// Le rectangle d'une ligne du rail.
    fn rail_row_r(&self, i: usize) -> R {
        let r = self.rail_r;
        let y = r.y + self.s(6.0) + self.rail_ys[i] - self.rail_scroll;
        let h = self.rail_ys[i + 1] - self.rail_ys[i] - self.s(1.0);
        R::new(r.x + self.s(2.0), y, r.w - self.s(8.0), h)
    }

    /// La barre de defilement de la liste : (rail, pouce), s'il le faut.
    fn bar(&self) -> Option<(R, R)> {
        let view_h = self.list_view_h();
        let total = self.ys.last().copied().unwrap_or(0.0);
        if total <= view_h + 1.0 || view_h <= 0.0 {
            return None;
        }
        let bw = self.s(6.0);
        let track = R::new(
            self.list_r.right() - self.s(8.0),
            self.list_r.y + self.s(2.0),
            bw,
            view_h - self.s(4.0),
        );
        let th_h = (track.h * view_h / total).max(self.s(24.0)).min(track.h);
        let ty = track.y + (track.h - th_h) * (self.scroll / (total - view_h).max(1.0));
        Some((track, R::new(track.x, ty, bw, th_h)))
    }

    /// Le bord droit des lignes de la liste (la barre de defilement, quand
    /// elle est la, garde sa place).
    fn row_right(&self) -> f32 {
        let bar = if self.bar().is_some() {
            self.s(6.0)
        } else {
            0.0
        };
        self.list_r.right() - self.s(6.0) - bar
    }

    fn hit_at(&self, x: f32, y: f32) -> Hit {
        if !self.card.has(x, y) {
            return Hit::None;
        }
        if self.close_r.has(x, y) {
            return Hit::Close;
        }
        if self.first_r.has(x, y) {
            return Hit::First;
        }
        if !self.field.text.is_empty() && self.clear_r.has(x, y) {
            return Hit::Clear;
        }
        if self.field_r.has(x, y) {
            return Hit::Field;
        }
        if self.grip.has(x, y) {
            return Hit::Grip;
        }
        if let Some(h) = self.batch_hit(x, y) {
            return h;
        }
        if self.rail_r.has(x, y) {
            let ry = y - self.rail_r.y - self.s(6.0) + self.rail_scroll;
            let i = self.rail_ys.partition_point(|v| *v <= ry);
            if i == 0 || i >= self.rail_ys.len() {
                return Hit::Body;
            }
            let i = i - 1;
            let row = self.rail_row_r(i);
            if !row.has(x, y) {
                return Hit::Body;
            }
            return match self.rail[i].k {
                Rail::Seg => {
                    let (a, b) = self.seg_rects(row);
                    if a.has(x, y) {
                        Hit::Seg(false)
                    } else if b.has(x, y) {
                        Hit::Seg(true)
                    } else {
                        Hit::Body
                    }
                }
                Rail::Sec(Sec::Ours | Sec::Third) if x < row.x + self.s(16.0) => Hit::Chev(i),
                _ => Hit::Rail(i),
            };
        }
        if self.list_r.has(x, y) {
            if let Some((track, thumb)) = self.bar() {
                if x >= track.x - self.s(2.0) && thumb.has(track.x + 1.0, y) {
                    return Hit::Thumb;
                }
            }
            let ly = y - self.list_r.y;
            if ly >= self.list_view_h() {
                return Hit::Body;
            }
            // L'en-tete colle couvre les lignes dessous.
            if let Some((_, off)) = self.pinned() {
                if ly < self.s(24.0) + off {
                    return Hit::Body;
                }
            }
            let cy = ly + self.scroll;
            let li = self.ys.partition_point(|v| *v <= cy);
            if li == 0 || li > self.lines.len() {
                return Hit::Body;
            }
            let li = li - 1;
            if let Line::Row { .. } = self.lines[li] {
                let k = self.rows.partition_point(|r| (*r as usize) < li);
                let right = self.row_right();
                if x >= right {
                    return Hit::Body;
                }
                if x >= right - self.s(26.0) {
                    return Hit::Star(k);
                }
                if let Some(m) = self.mark_at(li, right, x) {
                    return Hit::Mark(k, m);
                }
                if x >= self.list_r.x + self.s(6.0) {
                    return Hit::Row(k);
                }
            }
        }
        Hit::Body
    }

    // -----------------------------------------------------------------------
    // Les evenements
    // -----------------------------------------------------------------------

    /// Un evenement : ce qu'il rend, et si l'image a change.
    pub(crate) fn event(&mut self, ev: &Ev) -> (Option<Out>, bool) {
        self.refresh();
        match ev {
            Ev::Move { x, y, .. } => (None, self.mouse_move(*x, *y)),
            Ev::Down { x, y, b, mods, .. } => self.mouse_down(*x, *y, *b, *mods),
            Ev::Up { .. } => {
                self.thumb = None;
                match self.resize.take() {
                    Some(_) => (
                        Some(Out::Quick(QuickOut::Size(self.size.0, self.size.1))),
                        true,
                    ),
                    None => (None, false),
                }
            }
            Ev::Wheel { x, y, dy, .. } if self.on_count(*x, *y) => {
                let out = self.batch_count(if *dy > 0.0 { 1 } else { -1 });
                let ch = out.is_some();
                (out, ch)
            }
            Ev::Wheel { x, y, dy, .. } => {
                let step = self.s(48.0) * dy;
                if self.rail_r.has(*x, *y) {
                    self.rail_scroll = (self.rail_scroll - step).max(0.0);
                } else if self.list_r.has(*x, *y) {
                    self.scroll = (self.scroll - step).max(0.0);
                } else {
                    return (None, false);
                }
                // La ligne sous la souris reste choisie.
                (None, true)
            }
            Ev::Key { vk, mods, .. } => self.key(*vk, *mods),
            Ev::Char(c) => {
                if !c.is_control() && self.field.char(*c) == crate::textfield::Edit::Changed {
                    self.query_changed();
                    return (None, true);
                }
                (None, false)
            }
            Ev::Leave => {
                // La souris sortie de la vue : le geste s'arrete la (la vue
                // ne la tient pas, le relachement ne viendrait pas).
                self.thumb = None;
                if self.resize.take().is_some() {
                    self.hover = Hit::None;
                    let out = QuickOut::Size(self.size.0, self.size.1);
                    return (Some(Out::Quick(out)), true);
                }
                let ch = self.hover != Hit::None;
                self.hover = Hit::None;
                (None, ch)
            }
        }
    }

    fn mouse_move(&mut self, x: f32, y: f32) -> bool {
        if let Some(r) = self.resize {
            let k = self.scale.max(0.1);
            let (vw, vh) = self.view;
            let w = (r.w0 + (x - r.mx) / k).clamp(QUICK_MIN.0, (vw / k).max(QUICK_MIN.0));
            let h = (r.h0 + (y - r.my) / k).clamp(QUICK_MIN.1, (vh / k).max(QUICK_MIN.1));
            let ch = (w, h) != self.size;
            self.size = (w.round(), h.round());
            return ch;
        }
        if let Some((my, s0)) = self.thumb {
            if let Some((track, thumb)) = self.bar() {
                let total = self.ys.last().copied().unwrap_or(0.0);
                let room = (track.h - thumb.h).max(1.0);
                let span = (total - self.list_view_h()).max(0.0);
                self.scroll = (s0 + (y - my) * span / room).clamp(0.0, span);
                return true;
            }
            return false;
        }
        let h = self.hit_at(x, y);
        let mut ch = h != self.hover;
        self.hover = h;
        if let Hit::Row(k) | Hit::Star(k) | Hit::Mark(k, _) = h {
            if self.sel != k {
                self.sel = k;
                ch = true;
            }
        }
        ch
    }

    fn mouse_down(&mut self, x: f32, y: f32, b: Button, mods: Mods) -> (Option<Out>, bool) {
        if !self.card.has(x, y) {
            return (Some(Out::Closed), false);
        }
        if b != Button::Left {
            return (None, false);
        }
        let h = self.hit_at(x, y);
        match h {
            Hit::Close => (Some(Out::Closed), false),
            Hit::First => {
                self.d.ours_first = !self.d.ours_first;
                self.dirty = true;
                (
                    Some(Out::Quick(QuickOut::OursFirst(self.d.ours_first))),
                    true,
                )
            }
            Hit::Clear => {
                self.field.clear();
                self.query_changed();
                (None, true)
            }
            Hit::Rail(i) => {
                let Some(r) = self.rail.get(i).copied() else {
                    return (None, false);
                };
                self.sel = 0;
                self.scroll = 0.0;
                self.dirty = true;
                self.sort_kind();
                // Ctrl : une famille de plus, ou de moins.
                if let (Rail::Group(s, g), true) = (r.k, mods.ctrl) {
                    if let (true, Pick::Group(a, b)) = (self.picks.is_empty(), self.pick) {
                        self.picks.push((a, b));
                    }
                    self.pick = Pick::All;
                    match self.picks.iter().position(|p| *p == (s, g)) {
                        Some(k) => {
                            self.picks.remove(k);
                        }
                        None => self.picks.push((s, g)),
                    }
                    return (None, true);
                }
                self.picks.clear();
                self.pick = match r.k {
                    Rail::All => Pick::All,
                    Rail::Sec(s) => Pick::Sec(s),
                    Rail::Group(s, g) => Pick::Group(s, g),
                    Rail::Seg => return (None, false),
                };
                match r.k {
                    Rail::Sec(Sec::Ours) => self.exp_ours = true,
                    Rail::Sec(Sec::Third) => self.exp_third = true,
                    _ => {}
                }
                (None, true)
            }
            Hit::Chev(i) => {
                match self.rail.get(i).map(|r| r.k) {
                    Some(Rail::Sec(Sec::Ours)) => self.exp_ours = !self.exp_ours,
                    Some(Rail::Sec(Sec::Third)) => self.exp_third = !self.exp_third,
                    _ => return (None, false),
                }
                self.dirty = true;
                (None, true)
            }
            Hit::Seg(v) => {
                if self.d.by_vendor == v {
                    return (None, false);
                }
                self.d.by_vendor = v;
                if let Pick::Group(Sec::Third, _) = self.pick {
                    self.pick = Pick::Sec(Sec::Third);
                }
                self.picks.retain(|p| p.0 != Sec::Third);
                self.sel = 0;
                self.dirty = true;
                (Some(Out::Quick(QuickOut::ByVendor(v))), true)
            }
            // Ctrl : dans le lot, le menu reste ouvert.
            Hit::Row(k) if mods.ctrl && self.d.batch.is_some() => match self.pick_row(k) {
                Some(Out::Pick(id)) => (Some(Out::Batch(BatchOut::Into(id))), true),
                _ => (None, false),
            },
            Hit::Row(k) => (self.pick_row(k), false),
            Hit::Star(k) => {
                let Some(it) = self.item_at(k) else {
                    return (None, false);
                };
                let item = &mut self.d.items[it];
                item.fav = !item.fav;
                let out = QuickOut::Fav(item.id, item.fav);
                self.dirty = true;
                (Some(Out::Quick(out)), true)
            }
            Hit::Mark(k, m) => {
                let Some(it) = self.item_at(k) else {
                    return (None, false);
                };
                let item = &mut self.d.items[it];
                item.kinds ^= 1 << m;
                let out = QuickOut::Kinds(item.id, item.kinds);
                self.dirty = true;
                (Some(Out::Quick(out)), true)
            }
            Hit::Grip => {
                self.resize = Some(Resize {
                    mx: x,
                    my: y,
                    w0: self.size.0,
                    h0: self.size.1,
                });
                (None, true)
            }
            Hit::Thumb => {
                self.thumb = Some((y, self.scroll));
                (None, true)
            }
            _ => {
                let out = self.batch_down(h, mods);
                let ch = out.is_some();
                (out, ch)
            }
        }
    }

    /// L'effet de la ligne `k` (rang au clavier).
    fn item_at(&self, k: usize) -> Option<usize> {
        let li = *self.rows.get(k)? as usize;
        match self.lines.get(li)? {
            Line::Row { it } if (*it as usize) < self.d.items.len() => Some(*it as usize),
            _ => None,
        }
    }

    /// Le choix d'une ligne : son numero.
    fn pick_row(&self, k: usize) -> Option<Out> {
        self.item_at(k).map(|it| Out::Pick(self.d.items[it].id))
    }

    fn key(&mut self, k: u32, mods: Mods) -> (Option<Out>, bool) {
        let n = self.rows.len();
        match k {
            vk::ESCAPE => {
                if self.field.text.is_empty() {
                    return (Some(Out::Closed), false);
                }
                self.field.clear();
                self.query_changed();
                (None, true)
            }
            vk::RETURN if mods.ctrl && self.d.batch.is_some() => (self.batch_roll(), false),
            vk::RETURN => (self.pick_row(self.sel), false),
            vk::DOWN | vk::UP | vk::NEXT | vk::PRIOR => {
                if n == 0 {
                    return (None, false);
                }
                let page = ((self.list_r.h / (26.0 * self.scale.max(0.1))) as usize).max(2) - 1;
                self.sel = match k {
                    vk::DOWN => (self.sel + 1).min(n - 1),
                    vk::UP => self.sel.saturating_sub(1),
                    vk::NEXT => (self.sel + page).min(n - 1),
                    _ => self.sel.saturating_sub(page),
                };
                self.reveal = true;
                (None, true)
            }
            vk::TAB => (None, false),
            _ => match self.field.key(k, mods) {
                crate::textfield::Edit::Changed => {
                    self.query_changed();
                    (None, true)
                }
                crate::textfield::Edit::Moved => (None, true),
                crate::textfield::Edit::None => (None, false),
            },
        }
    }

    // -----------------------------------------------------------------------
    // Pour les essais et l'appelant
    // -----------------------------------------------------------------------

    /// Les noms montres, dans l'ordre de la liste.
    pub(crate) fn shown(&mut self) -> Vec<String> {
        if self.dirty {
            self.rebuild();
        }
        self.rows
            .iter()
            .filter_map(|&li| match self.lines[li as usize] {
                Line::Row { it } => Some(self.d.items[it as usize].name.clone()),
                _ => None,
            })
            .collect()
    }

    /// Les titres des sections montrees.
    pub(crate) fn sections(&mut self) -> Vec<&'static str> {
        if self.dirty {
            self.rebuild();
        }
        self.lines
            .iter()
            .filter_map(|l| match l {
                Line::Sec { s, .. } => Some(s.label()),
                _ => None,
            })
            .collect()
    }

    /// Le numero de la ligne choisie.
    pub(crate) fn selected(&mut self) -> Option<u32> {
        if self.dirty {
            self.rebuild();
        }
        let li = *self.rows.get(self.sel)? as usize;
        match self.lines.get(li)? {
            Line::Row { it } => Some(self.d.items[*it as usize].id),
            _ => None,
        }
    }

    pub(crate) fn ours_first(&self) -> bool {
        self.d.ours_first
    }

    /// La recherche a change par un collage.
    pub(crate) fn pasted(&mut self) {
        self.query_changed();
    }

    // -----------------------------------------------------------------------
    // Le dessin
    // -----------------------------------------------------------------------

    pub(crate) fn draw(
        &self,
        cv: &mut Canvas<'_>,
        p: &Pal,
        th: &Theme,
        text: &mut TextCache,
        icons: &mut IconCache,
    ) {
        let tk = &p.tk;
        let c = &tk.c;
        let s = |v: f32| th.s(v);
        // Le voile, l'ombre, le corps.
        cv.fill_rect(0.0, 0.0, self.view.0, self.view.1, VEIL);
        shadow(cv, p, self.card);
        body(cv, p, self.card);
        let r = self.card;
        let rad = tk.r.panel;

        // La bande du haut : la recherche, Ours first, la croix.
        let hd = self.head;
        rrect_c(
            cv,
            r.x + 1.0,
            r.y + 1.0,
            r.w - 2.0,
            hd.h - 2.0,
            rad - 1.0,
            Corners::TOP,
            p.head,
        );
        cv.fill_rect(r.x + 1.0, hd.bottom() - 1.0, r.w - 2.0, 1.0, p.line);
        if let Some(ax) = self.notch {
            let hh = s(6.0);
            let mut i = 0.0;
            while i < hh {
                let half = i + 1.0;
                let yy = r.y - hh + i;
                cv.fill_rect(ax - half, yy, 2.0 * half, 1.0, p.head);
                cv.fill_rect(ax - half - 1.0, yy, 1.0, 1.0, p.line);
                cv.fill_rect(ax + half, yy, 1.0, 1.0, p.line);
                i += 1.0;
            }
            cv.fill_rect(ax - hh, r.y, 2.0 * hh, 1.0, p.head);
        }
        let f = self.field_r;
        rline(
            cv,
            f.x - 2.0,
            f.y - 2.0,
            f.w + 4.0,
            f.h + 4.0,
            tk.r.ctl + 2.0,
            s(2.0),
            p.accent.fade(0.18),
        );
        rrect(cv, f.x, f.y, f.w, f.h, tk.r.ctl, p.sunk);
        rline(cv, f.x, f.y, f.w, f.h, tk.r.ctl, 1.0, p.accent);
        let gx = f.x + s(8.0);
        glyph_ui(
            cv,
            icons,
            G_SEARCH,
            "",
            2.6,
            gx,
            f.cy() - s(6.0),
            s(12.0),
            p.dim,
        );
        let tx = gx + s(12.0) + s(6.0);
        let tr = if self.field.text.is_empty() {
            f.right() - s(4.0)
        } else {
            self.clear_r.x - s(2.0)
        };
        draw_field_bare(
            cv,
            text,
            p,
            &self.field,
            R::new(tx - s(6.0), f.y, (tr - tx + s(12.0)).max(0.0), f.h),
            true,
            &self.placeholder,
        );
        if !self.field.text.is_empty() {
            let cr = self.clear_r;
            if self.hover == Hit::Clear {
                rrect(cv, cr.x, cr.y, cr.w, cr.h, tk.r.chip, p.raised);
            }
            let k = s(9.0);
            glyph_ui(
                cv,
                icons,
                G_X,
                "",
                3.0,
                cr.x + (cr.w - k) * 0.5,
                cr.y + (cr.h - k) * 0.5,
                k,
                p.dim,
            );
        }
        // Ours first : l'accent plein quand nos effets passent d'abord.
        let b = self.first_r;
        let on = self.d.ours_first;
        let hot = self.hover == Hit::First;
        let bg = match (on, hot) {
            (true, false) => p.accent,
            (true, true) => c.accent_hover,
            (false, false) => p.raised,
            (false, true) => tk.hover(p.raised),
        };
        let fg = if on { p.on_accent } else { p.text };
        rrect(cv, b.x, b.y, b.w, b.h, tk.r.ctl, bg);
        rline(cv, b.x, b.y, b.w, b.h, tk.r.ctl, 1.0, p.line);
        let k = s(11.0);
        glyph_ui(
            cv,
            icons,
            if on { G_CHECK } else { G_DASH },
            "",
            3.0,
            b.x + s(8.0),
            b.cy() - k * 0.5,
            k,
            fg,
        );
        let lf = tk.font(Role::LabelSemi);
        put(
            text,
            cv,
            lf,
            b.x + s(8.0) + k + s(5.0),
            b.y,
            b.w,
            b.h,
            "Ours first",
            fg,
            Align::Left,
        );
        let cr = self.close_r;
        if self.hover == Hit::Close {
            rrect(cv, cr.x, cr.y, cr.w, cr.h, tk.r.ctl, p.raised);
        }
        let k = s(10.0);
        glyph_ui(
            cv,
            icons,
            G_X,
            "",
            3.0,
            cr.x + (cr.w - k) * 0.5,
            cr.y + (cr.h - k) * 0.5,
            k,
            if self.hover == Hit::Close {
                p.bright
            } else {
                p.text
            },
        );

        self.batch_draw(cv, p, th, text, icons);
        self.draw_rail(cv, p, th, text, icons);
        self.draw_list(cv, p, th, text, icons);

        // Le pied : les touches, le compte, la poignee.
        let ft = self.foot;
        rrect_c(
            cv,
            r.x + 1.0,
            ft.y,
            r.w - 2.0,
            ft.h - 1.0,
            rad - 1.0,
            Corners::BOTTOM,
            p.head,
        );
        cv.fill_rect(r.x + 1.0, ft.y, r.w - 2.0, 1.0, p.line);
        let kf = tk.font(Role::Small);
        let lab = tk.font(Role::Label);
        let mut x = ft.x + s(10.0);
        let kbd = |cv: &mut Canvas<'_>, text: &mut TextCache, x: f32, key: &str| -> f32 {
            let kw = (text.measure_t(kf.font, key, kf.track) + s(8.0))
                .max(s(16.0))
                .round();
            let kh = s(16.0);
            let ky = (ft.cy() - kh * 0.5).round();
            rrect(cv, x, ky, kw, kh, tk.r.chip, p.raised);
            rline(cv, x, ky, kw, kh, tk.r.chip, 1.0, p.line);
            put(text, cv, kf, x, ky, kw, kh, key, p.bright, Align::Center);
            kw
        };
        let word = |cv: &mut Canvas<'_>, text: &mut TextCache, x: f32, w: &str| -> f32 {
            let ww = text.measure_t(lab.font, w, lab.track);
            put(
                text,
                cv,
                lab,
                x,
                ft.y,
                ww + 2.0,
                ft.h,
                w,
                p.dim,
                Align::Left,
            );
            ww
        };
        // Une tuile survolee dit ses gestes ; sinon les touches, tant qu'il
        // y a la place avant le compte.
        let tile = matches!(self.hover, Hit::Tile(_));
        let kind = self.kind_hint();
        let hints: &[(&[&str], &str)] = match (tile, self.d.batch.is_some()) {
            _ if kind.is_some() => kind.as_slice(),
            (true, _) => &[(&["Click"], "Keep"), (&["Alt"], "+ click: remove")],
            (false, true) => &[
                (&["\u{2191}", "\u{2193}"], "Move"),
                (&["Enter"], "Add"),
                (&["Ctrl"], "+ click: into the batch"),
                (&["Ctrl Enter"], "Roll"),
                (&["Esc"], "Close"),
            ],
            (false, false) => &[
                (&["\u{2191}", "\u{2193}"], "Move"),
                (&["Enter"], "Add"),
                (&["Esc"], "Close"),
            ],
        };
        let end = ft.right() - s(120.0);
        for (keys, w) in hints {
            let need: f32 = keys
                .iter()
                .map(|k| text.measure_t(kf.font, k, kf.track) + s(13.0))
                .sum::<f32>()
                + text.measure_t(lab.font, w, lab.track);
            if x + need > end {
                break;
            }
            for k in *keys {
                x += kbd(cv, text, x, k) + s(5.0);
            }
            x += word(cv, text, x, w) + s(13.0);
        }
        let num = Num::new(self.unique);
        let tail = if !self.words.is_empty() || !self.nots.is_empty() {
            if self.unique == 1 {
                " match"
            } else {
                " matches"
            }
        } else {
            " effects"
        };
        let tw = text.measure_t(lab.font, tail, lab.track);
        let nw = text.measure_t(lab.font, num.as_str(), lab.track);
        let right = ft.right() - s(22.0);
        put(
            text,
            cv,
            lab,
            right - tw - s(1.0),
            ft.y,
            tw + s(2.0),
            ft.h,
            tail,
            p.dim,
            Align::Left,
        );
        put(
            text,
            cv,
            lab,
            right - tw - nw - s(1.0),
            ft.y,
            nw + s(1.0),
            ft.h,
            num.as_str(),
            p.dim,
            Align::Left,
        );
        let k = s(10.0);
        glyph_ui(
            cv,
            icons,
            G_GRIP,
            "",
            2.88,
            r.right() - s(4.0) - k,
            r.bottom() - s(4.0) - k,
            k,
            if self.hover == Hit::Grip || self.resize.is_some() {
                p.dim
            } else {
                c.tick
            },
        );
    }

    fn draw_rail(
        &self,
        cv: &mut Canvas<'_>,
        p: &Pal,
        th: &Theme,
        text: &mut TextCache,
        icons: &mut IconCache,
    ) {
        let tk = &p.tk;
        let s = |v: f32| th.s(v);
        let rr = self.rail_r;
        rrect_c(
            cv,
            rr.x + 1.0,
            rr.y,
            rr.w - 1.0,
            rr.h,
            tk.r.panel - 1.0,
            Corners::NONE,
            p.rail,
        );
        cv.fill_rect(rr.right() - 1.0, rr.y, 1.0, rr.h, p.line);
        if !cv.push_clip(rr.x, rr.y, rr.w - 1.0, rr.h) {
            cv.pop_clip();
            return;
        }
        let searching = !self.words.is_empty() || !self.nots.is_empty();
        let top = rr.y + s(6.0) - self.rail_scroll;
        let first = self
            .rail_ys
            .partition_point(|y| top + *y + s(26.0) < rr.y)
            .min(self.rail.len());
        for i in first..self.rail.len() {
            let row = self.rail_row_r(i);
            if row.y > rr.bottom() {
                break;
            }
            let rw = self.rail[i];
            if rw.k == Rail::Seg {
                let (a, b) = self.seg_rects(row);
                for (j, (sr, v)) in [(a, false), (b, true)].into_iter().enumerate() {
                    let on = self.d.by_vendor == v;
                    let hot = self.hover == Hit::Seg(v);
                    let corners = Corners::seg(j == 0, j == 1);
                    let bg = if on {
                        p.accent
                    } else if hot {
                        tk.hover(p.raised)
                    } else {
                        p.raised
                    };
                    rrect_c(cv, sr.x, sr.y, sr.w, sr.h, tk.r.ctl, corners, bg);
                    rline_c(cv, sr.x, sr.y, sr.w, sr.h, tk.r.ctl, 1.0, corners, p.line);
                    put(
                        text,
                        cv,
                        tk.font(Role::SmallSemi),
                        sr.x,
                        sr.y,
                        sr.w,
                        sr.h,
                        if v { "Vendor" } else { "Type" },
                        if on { p.on_accent } else { p.text },
                        Align::Center,
                    );
                }
                continue;
            }
            let active = match (self.pick, rw.k) {
                (_, Rail::Group(b, h)) if !self.picks.is_empty() => self.picks.contains(&(b, h)),
                (Pick::All, Rail::All) => self.picks.is_empty(),
                (Pick::Sec(a), Rail::Sec(b)) => a == b,
                (Pick::Group(a, g), Rail::Group(b, h)) => a == b && g == h,
                _ => false,
            };
            let lvl1 = matches!(rw.k, Rail::Group(..));
            let chev = matches!(rw.k, Rail::Sec(Sec::Ours | Sec::Third));
            let ind = if lvl1 { s(22.0) } else { s(16.0) };
            if chev {
                let open = match rw.k {
                    Rail::Sec(Sec::Ours) => self.exp_ours,
                    _ => self.exp_third,
                };
                let k = s(9.0);
                glyph_ui(
                    cv,
                    icons,
                    if open { G_CHEV_DOWN } else { G_CHEV_RIGHT },
                    "",
                    3.2,
                    row.x + (s(16.0) - k) * 0.5,
                    row.cy() - k * 0.5,
                    k,
                    if self.hover == Hit::Chev(i) {
                        p.bright
                    } else {
                        p.dim
                    },
                );
            }
            let bx = row.x + ind;
            let bw = row.right() - bx;
            let hot = self.hover == Hit::Rail(i);
            if active {
                rrect(cv, bx, row.y, bw, row.h, tk.r.ctl, tk.c.select);
            } else if hot {
                rrect(cv, bx, row.y, bw, row.h, tk.r.ctl, tk.hover(p.rail));
            }
            let lots = self.d.batch.is_some();
            let dim = searching && rw.n == 0;
            let fade = |c: Color| if dim { c.fade(0.45) } else { c };
            let (label, glyph, gfill, gc, gw): (&str, &str, &str, Color, f32) = match rw.k {
                Rail::All => ("ALL", G_ALL, "", p.dim, 2.6),
                Rail::Sec(Sec::Recent) => ("RECENT", G_CLOCK, "", p.dim, 2.6),
                Rail::Sec(Sec::Ours) => ("OURS", G_HOUSE, "", p.accent, 2.6),
                Rail::Sec(Sec::Third) => ("THIRD-PARTY", G_PLUG, "", p.dim, 2.4),
                Rail::Sec(Sec::Fav) => ("FAVORITES", G_STAR, G_STAR, th.star, 2.2),
                Rail::Group(sec, g) => {
                    let grp = self.group_of(sec, g);
                    let (gs, _, gw) = grp.map_or(Glyph::Plug, |x| x.glyph).path();
                    (
                        grp.map_or("", |x| x.label.as_str()),
                        gs,
                        "",
                        if sec == Sec::Ours { p.accent } else { p.dim },
                        gw,
                    )
                }
                Rail::Seg => continue,
            };
            let gc = if active && !matches!(rw.k, Rail::Sec(Sec::Fav)) {
                p.accent
            } else {
                gc
            };
            let k = s(11.0);
            let gx = bx + s(6.0);
            glyph_ui(
                cv,
                icons,
                glyph,
                gfill,
                gw,
                gx,
                row.cy() - k * 0.5,
                k,
                fade(gc),
            );
            let lf = if lvl1 {
                tk.font(Role::Label)
            } else {
                tk.font(Role::Band)
            };
            let fg = if active || hot { p.bright } else { p.text };
            // Avec les lots : ce que le caractere peut tirer, sur le compte.
            let num = if lots {
                Num::of(rw.inn, rw.n)
            } else {
                Num::new(rw.n)
            };
            let nf = tk.font(Role::Small);
            let nw = text.measure_t(nf.font, num.as_str(), nf.track);
            let right = bx + bw - s(6.0);
            put(
                text,
                cv,
                nf,
                right - nw - s(1.0),
                row.y,
                nw + s(2.0),
                row.h,
                num.as_str(),
                fade(p.dim),
                Align::Left,
            );
            let lx = gx + k + s(6.0);
            put(
                text,
                cv,
                lf,
                lx,
                row.y,
                (right - nw - s(6.0) - lx).max(0.0),
                row.h,
                label,
                fade(fg),
                Align::Left,
            );
        }
        cv.pop_clip();
    }

    fn draw_list(
        &self,
        cv: &mut Canvas<'_>,
        p: &Pal,
        th: &Theme,
        text: &mut TextCache,
        icons: &mut IconCache,
    ) {
        let tk = &p.tk;
        let s = |v: f32| th.s(v);
        let lr = self.list_r;
        let view_h = self.list_view_h();
        if self.rows.is_empty() {
            let k = s(20.0);
            let cx = lr.x + lr.w * 0.5;
            let y = lr.y + s(48.0);
            glyph_ui(cv, icons, G_SEARCH, "", 2.0, cx - k * 0.5, y, k, tk.c.tick);
            put(
                text,
                cv,
                tk.font(Role::Body),
                lr.x,
                y + k + s(6.0),
                lr.w,
                s(18.0),
                "No match",
                p.dim,
                Align::Center,
            );
            return;
        }
        if !cv.push_clip(lr.x, lr.y, lr.w, view_h) {
            cv.pop_clip();
            return;
        }
        let x0 = lr.x + s(6.0);
        let w0 = self.row_right() - x0;
        let first = self
            .ys
            .partition_point(|y| *y <= self.scroll)
            .saturating_sub(1);
        for li in first..self.lines.len() {
            let y = lr.y + self.ys[li] - self.scroll;
            if y > lr.y + view_h {
                break;
            }
            let h = self.ys[li + 1] - self.ys[li];
            self.draw_line(cv, p, th, text, icons, li, R::new(x0, y, w0, h));
        }
        // L'en-tete de la section reste en haut.
        if let Some((k, off)) = self.pinned() {
            let hs = s(24.0);
            let y = lr.y + off;
            cv.fill_rect(lr.x, y, lr.w, hs, p.bg);
            self.draw_line(cv, p, th, text, icons, k, R::new(x0, y, w0, hs));
        }
        cv.pop_clip();
        if let Some((_, thumb)) = self.bar() {
            let hot = self.hover == Hit::Thumb || self.thumb.is_some();
            rrect(
                cv,
                thumb.x,
                thumb.y,
                thumb.w,
                thumb.h,
                thumb.w * 0.5,
                p.text.fade(if hot { 0.35 } else { 0.2 }),
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_line(
        &self,
        cv: &mut Canvas<'_>,
        p: &Pal,
        th: &Theme,
        text: &mut TextCache,
        icons: &mut IconCache,
        li: usize,
        r: R,
    ) {
        let tk = &p.tk;
        let s = |v: f32| th.s(v);
        match self.lines[li] {
            Line::Sec { s: sec, n } => {
                let (g, fill, gc, gw) = match sec {
                    Sec::Recent => (G_CLOCK, "", p.dim, 2.6),
                    Sec::Ours => (G_HOUSE, "", p.accent, 2.6),
                    Sec::Third => (G_PLUG, "", p.dim, 2.4),
                    Sec::Fav => (G_STAR, G_STAR, th.star, 2.2),
                };
                let k = s(10.0);
                let gx = r.x + s(6.0);
                glyph_ui(cv, icons, g, fill, gw, gx, r.cy() - k * 0.5, k, gc);
                let f = tk.font(Role::Band);
                let lx = gx + k + s(6.0);
                let lw = text.measure_t(f.font, sec.label(), f.track);
                put(
                    text,
                    cv,
                    f,
                    lx,
                    r.y,
                    lw + s(2.0),
                    r.h,
                    sec.label(),
                    p.dim,
                    Align::Left,
                );
                let num = Num::new(n);
                put(
                    text,
                    cv,
                    tk.font(Role::Small),
                    lx + lw + s(6.0),
                    r.y,
                    s(60.0),
                    r.h,
                    num.as_str(),
                    p.dim,
                    Align::Left,
                );
            }
            Line::Group { s: sec, g, n } => {
                let Some(grp) = self.group_of(sec, g) else {
                    return;
                };
                let top = s(4.0);
                let y = r.y + top;
                let h = r.h - top;
                let cy = y + h * 0.5;
                let k = s(10.0);
                let gx = r.x + s(8.0);
                let (gs, _, gw) = grp.glyph.path();
                let gc = if sec == Sec::Ours { p.accent } else { p.dim };
                glyph_ui(cv, icons, gs, "", gw, gx, cy - k * 0.5, k, gc);
                let f = tk.font(Role::Label);
                let lx = gx + k + s(6.0);
                let lw = text
                    .measure_t(f.font, &grp.label, f.track)
                    .min(r.right() - lx - s(60.0))
                    .max(0.0);
                put(
                    text,
                    cv,
                    f,
                    lx,
                    y,
                    lw + s(1.0),
                    h,
                    &grp.label,
                    p.dim,
                    Align::Left,
                );
                let num = Num::new(n);
                let nf = tk.font(Role::Small);
                let nx = lx + lw + s(6.0);
                let nw = text.measure_t(nf.font, num.as_str(), nf.track);
                put(
                    text,
                    cv,
                    nf,
                    nx,
                    y,
                    nw + s(2.0),
                    h,
                    num.as_str(),
                    p.dim,
                    Align::Left,
                );
                let rx = nx + nw + s(4.0) + s(6.0);
                let re = r.right() - s(8.0);
                if re > rx {
                    cv.fill_rect(rx.round(), cy.round(), re - rx, 1.0, tk.c.row_line);
                }
            }
            Line::Row { it } => {
                let Some(item) = self.d.items.get(it as usize) else {
                    return;
                };
                let k = self.rows.partition_point(|x| (*x as usize) < li);
                let on = k == self.sel;
                let lot = self.in_lot.get(it as usize).copied().unwrap_or(false);
                if on || lot {
                    let bg = p.accent.fade(if on { 0.16 } else { 0.10 });
                    rrect(cv, r.x, r.y, r.w, r.h, tk.r.ctl, bg);
                }
                // Hors du caractere present : eteint.
                let live = self.d.batch.is_none() || self.of_kind(it as usize);
                let fg = match (live, on) {
                    (false, _) => p.dim,
                    (true, true) => p.bright,
                    (true, false) => p.text,
                };
                let gz = s(12.0);
                let gx = r.x + s(8.0);
                let (gs, _, gw) = item.glyph.path();
                glyph_ui(
                    cv,
                    icons,
                    gs,
                    "",
                    gw,
                    gx,
                    r.cy() - gz * 0.5,
                    gz,
                    if item.ours && live { p.accent } else { p.dim },
                );
                // A droite : l'etoile, les marques, le format, la pastille.
                let star = R::new(r.right() - s(26.0), r.y, s(26.0), r.h);
                let left = self.marks_draw(cv, p, icons, item, k, star.x, r);
                let fmt_r = R::new(left - s(6.0) - s(30.0), r.y, s(30.0), r.h);
                let sf = tk.font(Role::Small);
                if !item.fmt.is_empty() {
                    put(
                        text,
                        cv,
                        sf,
                        fmt_r.x,
                        r.y,
                        fmt_r.w,
                        r.h,
                        &item.fmt,
                        p.dim,
                        Align::Right,
                    );
                }
                let nx = gx + gz + s(8.0);
                let mut name_right = match (item.fmt.is_empty(), self.d.batch.is_some()) {
                    // Sans format, la pastille va jusqu'aux marques.
                    (true, true) => left - s(8.0),
                    _ => fmt_r.x - s(8.0),
                };
                if !item.tag.is_empty() {
                    let tag_hit = !self.words.is_empty()
                        && self.words.iter().any(|w| {
                            find_ci(&item.tag, w).is_some() && find_ci(&item.name, w).is_none()
                        });
                    // Le texte de la pastille tient entier (GDI arrondit au
                    // pixel : un pixel d'air plutot qu'un nom coupe).
                    let tw = text.measure_t(sf.font, &item.tag, sf.track).ceil() + 1.0;
                    let pw = (tw + s(12.0))
                        .min((name_right - nx - s(40.0)).max(0.0))
                        .floor();
                    if pw > s(16.0) {
                        let ph = s(16.0);
                        let px = name_right - pw;
                        let py = (r.cy() - ph * 0.5).round();
                        rrect(
                            cv,
                            px,
                            py,
                            pw,
                            ph,
                            ph * 0.5,
                            if tag_hit { p.accent.fade(0.32) } else { p.sunk },
                        );
                        put(
                            text,
                            cv,
                            sf,
                            px + s(6.0),
                            py,
                            pw - s(12.0),
                            ph,
                            &item.tag,
                            if tag_hit { p.bright } else { p.dim },
                            Align::Left,
                        );
                        name_right = px - s(8.0);
                    }
                }
                let nw = (name_right - nx).max(0.0);
                let bf = tk.font(Role::Body);
                // Ce que la recherche a trouve dans le nom, surligne.
                for w in &self.words {
                    if let Some((a, b)) = find_ci(&item.name, w) {
                        let xa = text.measure_t(bf.font, &item.name[..a], bf.track);
                        let xb = text.measure_t(bf.font, &item.name[..b], bf.track);
                        let (xa, xb) = (xa.min(nw), xb.min(nw));
                        if xb > xa {
                            let hh = s(16.0);
                            rrect(
                                cv,
                                (nx + xa - 1.0).round(),
                                (r.cy() - hh * 0.5).round(),
                                (xb - xa + 2.0).round(),
                                hh,
                                s(2.0),
                                p.accent.fade(0.32),
                            );
                        }
                    }
                }
                put(text, cv, bf, nx, r.y, nw, r.h, &item.name, fg, Align::Left);
                let hot = self.hover == Hit::Star(k);
                let (sc, sfill) = if item.fav {
                    (th.star, G_STAR)
                } else if hot {
                    (p.bright, "")
                } else {
                    (p.faint, "")
                };
                let z = s(12.0);
                glyph_ui(
                    cv,
                    icons,
                    G_STAR,
                    sfill,
                    2.2,
                    star.x + (star.w - z) * 0.5,
                    star.cy() - z * 0.5,
                    z,
                    sc,
                );
            }
        }
    }
}

/// Un glyphe en donnees SVG (grille de 24) a `size` px, coin en (x, y).
#[allow(clippy::too_many_arguments)]
pub(crate) fn glyph_ui(
    cv: &mut Canvas<'_>,
    icons: &mut IconCache,
    stroke: &str,
    fill: &str,
    sw24: f32,
    x: f32,
    y: f32,
    size: f32,
    c: Color,
) {
    icons.draw_glyph(
        cv,
        stroke,
        fill,
        sw24,
        x.round(),
        y.round(),
        size.max(6.0) as u16,
        c,
    );
}

#[cfg(test)]
mod tests;
