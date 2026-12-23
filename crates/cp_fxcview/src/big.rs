//! LE GRAND EDITEUR D'UNE FORME (Shape, etape 3 ; la maquette validee,
//! `project/ShapeEditor.dc.html`, son balisage et son `renderVals`).
//!
//! Une carte posee par-dessus la WorkStation (PANELS ou PATCH), la
//! WorkStation estompee dessous. Il s'ouvre par le bouton d'agrandissement
//! de l'editeur compact, un double-clic sur la tuile d'une forme ou sur son
//! noeud de PATCH ; Echap ou la croix le ferment.
//!
//! ```text
//! ┌ ● ENV 1  ⟲  LOOP|TRIGGER|ONE-SHOT|SUSTAIN  Preset ▾ ············ 🌐  ✕ ┐
//! │ ┌ RATE  SYNC / 1 bar │ UNI|BI │ AMOUNT SMOOTH RANDOM  🎲 27 ─────────┐ │
//! │ POINT|BRUSH │ GRID X 1/16 ▾  SNAP Y Off ▾ ··············· ⇋ ⇅ ⌫  ?   │
//! │ ┌ le dessin : grille, points, losanges, SUSTAIN, boucle, tete ───────┐ │
//! └──────────────────────────────────────────────────────────────────────┘
//! ```
//!
//! - LES GESTES (ceux de la maquette), tous par `cp_shape::edit` : glisser
//!   un point ; un clic dans le vide pose un point (cale sur GRID X et SNAP
//!   Y) et le tire ; un losange courbe son segment (`bend`) ; double-clic
//!   sur un losange : droit, puis marche (`cycle_seg`) ; double-clic sur un
//!   point : il part (`delete_point`) ; l'etiquette SUSTAIN se tire
//!   (`sus_to`) ; BRUSH peint des marches calees sur GRID X (`brush`, les
//!   cases sautees par une souris rapide comprises) ; retourner, effacer.
//!   LES MODIFICATEURS, ceux de toute la suite : Alt enleve (un point, une
//!   courbure ; tire, la gomme : chaque point passe, un seul pas
//!   d'annulation) ; Ctrl + tirer un point le copie, Ctrl + clic sur un
//!   losange bascule marche <-> pente (`toggle_step`) ; Maj : sans aimant, et
//!   fin sur une courbure ([`Aim`]).
//! - L'ECRITURE : pendant un geste, les points vivent dans la vue (le
//!   brouillon) : un mouvement de la souris ne fait que le changer et
//!   marquer l'image. Le module le recoit une fois par image au plus
//!   ([`View::shape_flush`], a l'image ; le son suit a la cadence de
//!   l'ecran), et toujours au relachement, qui fait le pas d'annulation
//!   ([`crate::Act::ShapeDraw`]). Le module l'envoie au JSFX Shapes par sa
//!   memoire partagee (gmem), sans fichier.
//! - LES REGLAGES (mode, preset, vitesse, synchro, polarite, amount, lissage,
//!   hasard, graine, globe) sont les controles de l'editeur compact : le
//!   module les tient deja.
//! - LE DESSIN est mis en cache ([`AreaLook`], partage par `Arc`) : il ne se
//!   refait que quand la forme, la taille ou un survol changent. La tete de
//!   lecture est un element a part, etroit : a chaque image, seule sa bande
//!   se repeint, sans allocation. Ce que la carte cache de la WorkStation ne
//!   se repeint pas ([`View::big_occluder`]).

use std::sync::Arc;
use std::time::Instant;

use cp_fxc::slots::{Band, band_of};
use cp_gfx::path::{Path, pt};
use cp_gfx::text::{Align, TextCache};
use cp_gfx::{Canvas, Color, rgb};
use cp_shape::edit::{SAME_X, SnapY};
use cp_shape::{Div, Mode, Seg, Shape, clamp01, snap_x, snap_y};
use cp_ui::paint::{rline, rrect};
use cp_ui::pop::{Entry, Out, Pop};
use cp_ui::{Button, Icon, Mods, Pointer, Theme, Tokens};

use crate::amp::AMP_SLOT;
use crate::build::{B, Chip, F, Look, Shade, Tone, src_color};
use crate::draw::put;
use crate::panels::{ROOTS, SCALES, SEQ_MASKS, pc_name, scale_flats};
use crate::{Act, Ctl, Data, Drag, R, View};

/// Les colonnes de GRID X : (nom, nombre ; 0 libre).
pub const GRIDS: [(&str, u32); 9] = [
    ("Off", 0),
    ("1/2", 2),
    ("1/3", 3),
    ("1/4", 4),
    ("1/6", 6),
    ("1/8", 8),
    ("1/12", 12),
    ("1/16", 16),
    ("1/32", 32),
];
/// GRID X par defaut : 1/16 (la maquette).
pub const GRID_DEFAULT: u8 = 7;
/// Les marches de SNAP Y (ses rangs 1, 2, 3 ; 0 libre ; puis les gammes).
pub const STEPS: [u32; 3] = [4, 8, 16];
/// Le premier rang de SNAP Y qui est une gamme du sequenceur (`SEQ_MASKS`).
pub const SNAP_SCALE: u8 = 4;
/// Les rangs de SNAP Y.
pub const SNAPS: u8 = SNAP_SCALE + SEQ_MASKS.len() as u8;
/// Une gamme couvre deux octaves sur toute la hauteur (la maquette).
pub const RANGE: u8 = 24;
/// Les popovers de la vue : GRID X, SNAP Y.
pub const POP_GRID: u32 = 0x5348_4101;
pub const POP_SNAP: u32 = 0x5348_4102;

/// L'outil du dessin.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tool {
    /// Poser, deplacer, courber.
    #[default]
    Point,
    /// Peindre des marches calees sur GRID X.
    Brush,
}

/// Ce que la souris touche dans le dessin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    /// Un point (son rang).
    Pt(usize),
    /// Le losange du segment qui part du point `i`.
    Crv(usize),
    /// L'etiquette SUSTAIN.
    Sus,
}

/// Une case du pinceau : sa colonne, ses bords (0..1), sa hauteur.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cell {
    pub c: u32,
    pub a: f64,
    pub b: f64,
    pub y: f64,
}

/// Un geste dans le dessin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum G {
    Point(usize),
    Curve(usize),
    Sus,
    /// La derniere case peinte.
    Brush(Option<Cell>),
    /// Ctrl + tirer un point : ou la souris l'a pris, sa copie (son rang)
    /// des qu'elle s'en eloigne.
    Copy((f32, f32), Option<usize>),
    /// Alt : la gomme (sa derniere place a l'ecran).
    Erase(f32, f32),
}

/// LA HAUTEUR QUE VISE UN LOSANGE TIRE : celle de la souris ; Maj, dix fois
/// plus fin. L'appuyer ou la relacher en plein geste repart d'ou l'on est,
/// comme un bouton tourne.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Aim {
    /// De la souris a la hauteur visee, hors du fin.
    off: f64,
    /// Fin : la souris et la hauteur visee a son debut.
    fine: Option<(f64, f64)>,
}

impl Aim {
    /// Le losange (a la hauteur `y`) est pris, la souris a `m`.
    pub fn new(m: f64, y: f64, fine: bool) -> Aim {
        Aim {
            off: 0.0,
            fine: fine.then_some((m, y)),
        }
    }

    /// La hauteur visee, la souris a `m` ; `lo..hi` : la course du segment
    /// (au-dela, rien ne s'accumule).
    pub fn at(&mut self, m: f64, fine: bool, lo: f64, hi: f64) -> f64 {
        let y = match self.fine {
            Some((m0, y0)) => y0 + (m - m0) * 0.1,
            None => m + self.off,
        };
        if fine != self.fine.is_some() {
            let y = y.clamp(lo.min(hi), hi.max(lo));
            self.off = y - m;
            self.fine = fine.then_some((m, y));
        }
        y
    }
}

/// La souris s'est-elle assez eloignee de `from` pour tirer (4 px) ? Un clic
/// qui tremble ne copie rien.
pub(crate) fn pulled(from: (f32, f32), to: (f32, f32), scale: f32) -> bool {
    (to.0 - from.0).hypot(to.1 - from.1) >= 4.0 * scale.max(0.1)
}

/// La distance (au carre) d'un point au trait `a`..`b` : la gomme d'une
/// souris rapide n'oublie rien entre deux mouvements.
pub(crate) fn off_line(q: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l = dx * dx + dy * dy;
    let t = if l > 0.0 {
        (((q.0 - a.0) * dx + (q.1 - a.1) * dy) / l).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (a.0 + dx * t - q.0).powi(2) + (a.1 + dy * t - q.1).powi(2)
}

/// La geometrie de l'image : la carte, le dessin, la forme dedans.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Geo {
    pub card: R,
    pub area: R,
    pub plot: R,
}

/// L'etat du grand editeur (dans la vue).
#[derive(Clone, Debug)]
pub struct Big {
    /// La forme ouverte (sa source 301..316) ; 0 : ferme.
    pub slot: i32,
    /// La forme dont on tire le point hors de lui (0 : aucune) : il s'est
    /// efface, il revient si la pastille ne se pose nulle part.
    pub(crate) away: i32,
    pub tool: Tool,
    /// GRID X (rang de [`GRIDS`]).
    pub grid: u8,
    /// SNAP Y : 0 libre, 1..3 des marches ([`STEPS`]), puis les gammes.
    pub snap: u8,
    /// La tonique d'une gamme (0 Do .. 11 Si).
    pub root: u8,
    /// La forme telle que le module la tient (la derniere image).
    pub(crate) shape: Option<Shape>,
    /// La forme pendant un geste (ses points vivent ici).
    pub(crate) draft: Option<Shape>,
    /// La forme au debut du geste (le relachement n'ecrit que si elle a
    /// change).
    pub(crate) start: Option<Shape>,
    pub(crate) hot: Option<Hit>,
    /// Le point choisi (le dernier pris).
    pub(crate) sel: Option<usize>,
    /// La case du pinceau sous la souris.
    pub(crate) cell: Option<Cell>,
    /// La derniere ecriture d'un geste (une est partie), et s'il reste a
    /// ecrire.
    pub(crate) sent: Option<Instant>,
    pub(crate) unsent: bool,
    /// Un losange tire : la hauteur qu'il vise.
    aim: Aim,
    /// La derniere division vue (SYNC la reprend).
    pub(crate) last_div: Div,
    pub(crate) geo: Geo,
    pub(crate) look: Option<Arc<AreaLook>>,
    key: Option<Key>,
    stamp: u64,
}

impl Default for Big {
    fn default() -> Big {
        Big {
            slot: 0,
            away: 0,
            tool: Tool::Point,
            grid: GRID_DEFAULT,
            snap: 0,
            root: 0,
            shape: None,
            draft: None,
            start: None,
            hot: None,
            sel: None,
            cell: None,
            sent: None,
            unsent: false,
            aim: Aim::default(),
            last_div: Div::BAR,
            geo: Geo::default(),
            look: None,
            key: None,
            stamp: 0,
        }
    }
}

impl Big {
    pub fn is_open(&self) -> bool {
        self.slot != 0
    }

    /// Les colonnes de GRID X (0 : libre).
    pub fn grid_n(&self) -> u32 {
        GRIDS[(self.grid as usize).min(GRIDS.len() - 1)].1
    }

    /// L'aimant vertical de SNAP Y.
    pub fn snap_y(&self) -> SnapY {
        match self.snap {
            0 => SnapY::Free,
            k if k < SNAP_SCALE => SnapY::Steps(STEPS[k as usize - 1]),
            k => SnapY::Scale {
                mask: SEQ_MASKS[((k - SNAP_SCALE) as usize).min(SEQ_MASKS.len() - 1)] as u16,
                root: self.root % 12,
                range: RANGE,
            },
        }
    }

    /// La gamme de SNAP Y (son rang dans `SEQ_MASKS`), s'il y en a une.
    pub fn scale(&self) -> Option<usize> {
        (self.snap >= SNAP_SCALE).then(|| ((self.snap - SNAP_SCALE) as usize).min(15))
    }

    /// Le nom de SNAP Y (« Off », « 8 steps », « C Minor »).
    pub fn snap_name(&self) -> String {
        match self.snap {
            0 => "Off".into(),
            k if k < SNAP_SCALE => format!("{} steps", STEPS[k as usize - 1]),
            _ => {
                let sc = self.scale().unwrap_or(0);
                let name = SCALES[sc + 1];
                if sc == 0 {
                    name.to_string()
                } else {
                    let root = self.root as i32 % 12;
                    format!("{} {name}", pc_name(root, scale_flats(sc, root)))
                }
            }
        }
    }

    /// La division que SYNC reprend.
    pub fn last_div(&self) -> Div {
        self.last_div
    }

    /// La forme montree : le brouillon d'un geste, sinon celle du module.
    pub fn shown(&self) -> Option<&Shape> {
        self.draft.as_ref().or(self.shape.as_ref())
    }
}

/// Ce dont le dessin depend : il ne se refait que si cela change.
#[derive(Clone, Debug, PartialEq)]
struct Key {
    shape: Shape,
    area: R,
    plot: R,
    scale: f32,
    color: Color,
    c: cp_ui::tokens::Colors,
    tool: Tool,
    grid: u8,
    snap: u8,
    root: u8,
    hot: Option<Hit>,
    sel: Option<usize>,
    cell: Option<Cell>,
    grab: Option<G>,
}

/// LE DESSIN, pret a peindre (a l'ecran) : refait seulement quand sa
/// [`Key`] change ; deux images le partagent (`Arc`), leur comparaison ne
/// lit que sa generation.
#[derive(Debug, Default)]
pub struct AreaLook {
    stamp: u64,
    pub color: Color,
    pub plot: R,
    /// Les traits verticaux de GRID X : (x, majeur).
    pub vx: Vec<(f32, bool)>,
    /// Les traits horizontaux de SNAP Y : (y, majeur).
    pub hy: Vec<(f32, bool)>,
    /// Le zero d'une forme bipolaire (tirets).
    pub zero: Option<f32>,
    /// Les etiquettes de gauche : (y, texte, fort).
    pub ylab: Vec<(f32, String, bool)>,
    /// Les numeros du bas : (x, texte).
    pub xlab: Vec<(f32, String)>,
    pub fill: Path,
    pub curve: Path,
    /// Deux tirages au hasard (RANDOM), en tirets ; s'il y en a.
    pub ghost: Path,
    pub ghosts: bool,
    /// Les points : (x, y, 0 repos, 1 survole ou tire, 2 choisi).
    pub pts: Vec<(f32, f32, u8)>,
    pub pr: f32,
    /// Les losanges : (x, y, une marche, allume).
    pub handles: Vec<(f32, f32, bool, bool)>,
    /// Les reperes du mode : la boucle, le depart relance, la fin.
    pub looping: bool,
    pub trig: bool,
    pub end: bool,
    pub tag: Option<&'static str>,
    /// Le point SUSTAIN (x).
    pub sus: Option<f32>,
    /// La case du pinceau : (x0, x1, y).
    pub brush: Option<(f32, f32, f32)>,
    /// La bulle de valeur : (x, bas, texte).
    pub bubble: Option<(f32, f32, String)>,
    /// Le trace de la forme (le contour de `curve`), pour comparer deux
    /// dessins.
    pub line: Vec<(f32, f32)>,
    /// LE DESSIN QUI SUIT UN GESTE : la generation du dessin d'avant
    /// (`base`) et la seule part du dessin qui en differe (`dirty`, une
    /// colonne de toute la hauteur). Hors d'elle, les deux dessins sont les
    /// memes au pixel pres : l'image ne repeint qu'elle. `None` : tout.
    pub base: u64,
    pub dirty: Option<R>,
}

impl AreaLook {
    /// Sa generation.
    pub fn stamp(&self) -> u64 {
        self.stamp
    }
}

impl PartialEq for AreaLook {
    fn eq(&self, o: &AreaLook) -> bool {
        self.stamp == o.stamp
    }
}

/// La geometrie de la maquette (a 1200 x 760 : la carte a 28 / 46, de 1144
/// x 698 ; le dessin de 1126 x 544, la forme dedans a 46 / 20 / 14 / 26).
pub(crate) fn geo(v: &View, tk: &Tokens, w: f32, h: f32) -> Geo {
    let s = |x: f32| tk.s(x);
    let (bar_h, foot) = crate::build::ws_bars(v, w, h);
    let mx = s(28.0).min((w * 0.03).floor()).max(s(4.0));
    let top = bar_h + s(8.0);
    let card = R::new(
        mx,
        top,
        (w - 2.0 * mx).max(0.0),
        (h - top - foot - s(16.0)).max(0.0),
    );
    let inner = card.inset(1.0);
    let pad = s(8.0);
    let body_y = inner.y + s(36.0) + pad;
    let body = R::new(
        inner.x + pad,
        body_y,
        (inner.w - 2.0 * pad).max(0.0),
        (inner.bottom() - pad - body_y).max(0.0),
    );
    let ay = body.y + s(64.0) + s(6.0) + s(24.0) + s(6.0);
    let area = R::new(body.x, ay, body.w, (body.bottom() - ay).max(0.0));
    let plot = R::new(
        area.x + s(46.0),
        area.y + s(20.0),
        (area.w - s(60.0)).max(1.0),
        (area.h - s(46.0)).max(1.0),
    );
    Geo { card, area, plot }
}

/// Le losange du segment `i` (son milieu ; marche : son palier), s'il a la
/// place (22 px).
fn handle(s: &Shape, i: usize, p: R, scale: f32) -> Option<(f32, f32, bool)> {
    let pts = s.points();
    let (a, b) = (pts.get(i)?, pts.get(i + 1)?);
    let x0 = p.x + p.w * a.x as f32;
    let x1 = p.x + p.w * b.x as f32;
    if x1 - x0 < 22.0 * scale {
        return None;
    }
    let step = a.seg == Seg::Step;
    let y = if step {
        a.y
    } else {
        a.y + (b.y - a.y) * a.seg.f(0.5)
    };
    Some(((x0 + x1) / 2.0, p.bottom() - p.h * y as f32, step))
}

/// Une valeur comme la bulle la dit : une note (SNAP Y en gamme), un
/// pourcentage (bipolaire : signe).
fn val_text(y: f64, bipolar: bool, scale: Option<usize>, root: u8) -> String {
    if let Some(sc) = scale {
        return note_text(y, bipolar, scale_flats(sc, root as i32));
    }
    if !bipolar {
        return format!("{} %", (y * 100.0).round() as i32);
    }
    let v = ((y * 2.0 - 1.0) * 100.0).round() as i32;
    format!("{}{v} %", if v > 0 { "+" } else { "" })
}

/// La note d'une hauteur (la maquette) : Do 4 en bas (Do 3 bipolaire), deux
/// octaves sur toute la hauteur ; « E♭4 +12 ct · +3 st ».
fn note_text(y: f64, bipolar: bool, flats: bool) -> String {
    let base = if bipolar { 48.0 } else { 60.0 };
    let m = base + y * RANGE as f64;
    let r = m.round();
    let ct = ((m - r) * 100.0).round() as i32;
    let st = y * RANGE as f64 - if bipolar { 12.0 } else { 0.0 };
    let st_t = if (st - st.round()).abs() < 0.05 {
        format!("{}", st.round() as i32)
    } else {
        format!("{st:.1}")
    };
    let n = r as i32;
    let name = format!("{}{}", pc_name(n, flats), n.div_euclid(12) - 1);
    let cents = if ct != 0 {
        format!(" {}{ct} ct", if ct > 0 { "+" } else { "" })
    } else {
        String::new()
    };
    format!(
        "{name}{cents} · {}{st_t} st",
        if st > 0.04 { "+" } else { "" }
    )
}

/// Le trace d'une forme a l'ecran (la maquette : une marche, son palier puis
/// sa contremarche ; une droite, d'un trait ; une courbe ou un arc, en pas de
/// 6 px, de 4 a 48).
fn trace(s: &Shape, p: R, scale: f32, out: &mut Vec<(f32, f32)>) {
    let pts = s.points();
    let xy = |x: f64, y: f64| (p.x + p.w * x as f32, p.bottom() - p.h * y as f32);
    out.push(xy(pts[0].x, pts[0].y));
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        match a.seg {
            Seg::Step => {
                out.push(xy(b.x, a.y));
                out.push(xy(b.x, b.y));
            }
            Seg::Curve(k) if k.abs() < 1e-3 => out.push(xy(b.x, b.y)),
            sg => {
                let px = p.w * (b.x - a.x) as f32;
                let n = ((px / (6.0 * scale)).round() as usize).clamp(4, 48);
                for j in 1..=n {
                    let t = j as f64 / n as f64;
                    out.push(xy(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * sg.f(t)));
                }
            }
        }
    }
}

/// Un trait en tirets (`on` plein, `off` vide), en sous-chemins.
pub(crate) fn dashes(line: &[(f32, f32)], on: f32, off: f32, path: &mut Path) {
    let mut d = 0.0f32;
    let period = on + off;
    for w in line.windows(2) {
        let ((x0, y0), (x1, y1)) = (w[0], w[1]);
        let len = ((x1 - x0).powi(2) + (y1 - y0).powi(2)).sqrt();
        if len <= 0.0 {
            continue;
        }
        let mut t = 0.0f32;
        while t < len {
            let ph = (d + t) % period;
            let left = if ph < on { on - ph } else { period - ph };
            let e = (t + left).min(len);
            if ph < on {
                let (ax, ay) = (x0 + (x1 - x0) * t / len, y0 + (y1 - y0) * t / len);
                let (bx, by) = (x0 + (x1 - x0) * e / len, y0 + (y1 - y0) * e / len);
                path.move_to(ax, ay).line_to(bx, by);
            }
            t = e;
        }
        d += len;
    }
}

/// Le dessin, pret a peindre.
fn area_look(stamp: u64, k: &Key, tk: &Tokens, grab_pt: Option<usize>) -> AreaLook {
    let s = &k.shape;
    let p = k.plot;
    let sc = tk.scale;
    let xs = |x: f64| p.x + p.w * x as f32;
    let ys = |y: f64| p.bottom() - p.h * y as f32;
    let mut a = AreaLook {
        stamp,
        color: k.color,
        plot: p,
        pr: tk.s(if k.tool == Tool::Brush { 3.0 } else { 4.0 }),
        ..AreaLook::default()
    };
    // GRID X : des colonnes, un trait fort par temps.
    let gn = GRIDS[(k.grid as usize).min(GRIDS.len() - 1)].1;
    let cols = if gn == 0 { 4 } else { gn };
    let major = if cols % 4 == 0 {
        cols / 4
    } else if cols % 3 == 0 {
        cols / 3
    } else {
        1
    };
    for i in 0..=cols {
        let x = xs(i as f64 / cols as f64).round();
        a.vx.push((x, gn != 0 && i % major == 0));
        if i < cols && i % major == 0 {
            a.xlab.push((x + tk.s(4.0), (i / major + 1).to_string()));
        }
    }
    // SNAP Y : ses lignes ; une gamme nomme ses degres (la tonique forte,
    // avec son octave).
    let big = Big {
        snap: k.snap,
        root: k.root,
        ..Big::default()
    };
    match (big.snap_y(), big.scale()) {
        (SnapY::Scale { mask, root, range }, Some(scn)) => {
            let flats = scale_flats(scn, root as i32);
            let base = if s.bipolar { 48 } else { 60 };
            for st in 0..=range as i32 {
                let d = (st % 12 - root as i32).rem_euclid(12);
                if mask & (1 << d) == 0 {
                    continue;
                }
                let y = ys(st as f64 / range as f64).round();
                let tonic = d == 0;
                a.hy.push((y, tonic));
                let n = base + st;
                let t = if tonic {
                    format!("{}{}", pc_name(n, flats), n.div_euclid(12) - 1)
                } else {
                    pc_name(n, flats).to_string()
                };
                a.ylab.push((y, t, tonic));
            }
        }
        (snap, _) => {
            let lv: Vec<f64> = match snap {
                SnapY::Steps(n) if n > 0 => (0..=n).map(|i| i as f64 / n as f64).collect(),
                _ => vec![0.0, 0.25, 0.5, 0.75, 1.0],
            };
            for v in lv {
                a.hy.push((ys(v).round(), false));
            }
            for v in [0.0, 0.25, 0.5, 0.75, 1.0f64] {
                let t = if s.bipolar {
                    if v == 0.5 {
                        "0".to_string()
                    } else {
                        let m = (v * 2.0 - 1.0).abs();
                        let m = if m == 1.0 {
                            "1".to_string()
                        } else {
                            format!("{m}").trim_start_matches('0').to_string()
                        };
                        format!("{}{m}", if v > 0.5 { "+" } else { "-" })
                    }
                } else {
                    format!("{}", (v * 100.0).round() as i32)
                };
                a.ylab.push((ys(v).round(), t, false));
            }
        }
    }
    a.hy.push((p.y.round(), true));
    a.hy.push((p.bottom().round(), true));
    a.zero = s.bipolar.then(|| ys(0.5).round());
    // La forme, son aire, deux tirages du hasard.
    let mut line: Vec<(f32, f32)> = Vec::with_capacity(256);
    trace(s, p, sc, &mut line);
    for (i, (x, y)) in line.iter().enumerate() {
        if i == 0 {
            a.curve.move_to(*x, *y);
            a.fill.move_to(*x, *y);
        } else {
            a.curve.line_to(*x, *y);
            a.fill.line_to(*x, *y);
        }
    }
    let base = ys(s.neutral());
    a.fill.line_to(xs(1.0), base).line_to(xs(0.0), base).close();
    a.line = line.clone();
    a.ghosts = s.random > 0.0;
    if s.random > 0.0 {
        let n = ((p.w / (3.0 * sc)).ceil() as usize).max(8);
        for c in 1..=2 {
            line.clear();
            for i in 0..=n {
                let x = i as f64 / n as f64;
                line.push((xs(x), ys(s.value_in(x.min(1.0 - 1e-9), 0.0, c as f64))));
            }
            dashes(&line, tk.s(3.0), tk.s(4.0), &mut a.ghost);
        }
    }
    // Les points, les losanges.
    for (i, q) in s.points().iter().enumerate() {
        let st = if k.sel == Some(i) {
            2
        } else if k.hot == Some(Hit::Pt(i)) || grab_pt == Some(i) {
            1
        } else {
            0
        };
        a.pts.push((xs(q.x), ys(q.y), st));
    }
    if k.tool == Tool::Point {
        for i in 0..s.len().saturating_sub(1) {
            if let Some((x, y, step)) = handle(s, i, p, sc) {
                let lit = k.hot == Some(Hit::Crv(i)) || k.grab == Some(G::Curve(i));
                a.handles.push((x, y, step, lit));
            }
        }
    }
    // Les reperes du mode.
    a.looping = s.mode.loops();
    a.trig = s.mode == Mode::Trigger;
    a.end = s.mode == Mode::OneShot;
    a.tag = match s.mode {
        Mode::Loop => Some("LOOP"),
        Mode::Trigger => Some("LOOP · RETRIG"),
        _ => None,
    };
    a.sus = (s.mode == Mode::Sustain).then(|| xs(s.sus_x()));
    // Le pinceau, la bulle.
    let scale = big.scale();
    if k.tool == Tool::Brush {
        if let Some(c) = k.cell {
            a.brush = Some((xs(c.a), xs(c.b), ys(c.y)));
            a.bubble = Some((
                xs((c.a + c.b) / 2.0),
                ys(c.y),
                val_text(c.y, s.bipolar, scale, k.root),
            ));
        }
    } else {
        let pi = grab_pt.or(match k.hot {
            Some(Hit::Pt(i)) => Some(i),
            _ => None,
        });
        if let Some(q) = pi.and_then(|i| s.points().get(i)) {
            a.bubble = Some((xs(q.x), ys(q.y), val_text(q.y, s.bipolar, scale, k.root)));
        }
    }
    // La bulle dans le dessin : au-dessus du point, dessous pres du haut.
    if let Some((x, y, t)) = a.bubble.take() {
        let ar = k.area;
        let x = x.clamp(ar.x + tk.s(40.0), (ar.right() - tk.s(40.0)).max(ar.x));
        let bottom = if y < ar.y + tk.s(40.0) {
            y + tk.s(32.0)
        } else {
            y - tk.s(10.0)
        };
        a.bubble = Some((x, bottom, t));
    }
    a
}

/// Deux formes qui se dessinent pareil hors de leurs points : le meme mode
/// (les reperes, SUSTAIN), la meme polarite (le neutre de l'aire, les
/// etiquettes), le meme hasard (les tirages).
fn same_look(a: &Shape, b: &Shape) -> bool {
    a.mode == b.mode && a.bipolar == b.bipolar && a.random == b.random && a.seed == b.seed
}

/// LA PART D'UN DESSIN QUI CHANGE (un point tire, un survol) : une
/// colonne de toute la hauteur du dessin, de la ou le trace commence a
/// differer a la ou il redevient le meme (les segments voisins compris),
/// plus les points, les losanges, la bulle, le pinceau et le repere SUSTAIN
/// qui ont bouge. `None` : ce qui ne change pas d'ordinaire a change (la
/// grille, la taille, les couleurs, un reglage) : tout le dessin.
fn area_dirty(old: &AreaLook, new: &AreaLook, area: R, tk: &Tokens) -> Option<R> {
    if old.plot != new.plot
        || old.color != new.color
        || old.pr != new.pr
        || old.vx != new.vx
        || old.hy != new.hy
        || old.zero != new.zero
        || old.ylab != new.ylab
        || old.xlab != new.xlab
        || old.looping != new.looping
        || old.trig != new.trig
        || old.end != new.end
        || old.tag != new.tag
    {
        return None;
    }
    // Le trait (2 px), l'anticrenelage, le halo d'un point choisi (9 px).
    let pad = tk.s(12.0) + 2.0;
    let mut x0 = f32::INFINITY;
    let mut x1 = f32::NEG_INFINITY;
    let mut take = |a: f32, b: f32| {
        x0 = x0.min(a.min(b));
        x1 = x1.max(a.max(b));
    };
    // Le trace : ce qui differe entre le debut commun et la fin commune ;
    // un sommet change, ses deux segments changent.
    let (a, b) = (&old.line, &new.line);
    let head = a.iter().zip(b.iter()).take_while(|(p, q)| p == q).count();
    if head < a.len() || head < b.len() {
        let tail = a
            .iter()
            .rev()
            .zip(b.iter().rev())
            .take_while(|(p, q)| p == q)
            .count()
            .min(a.len().min(b.len()) - head);
        for l in [a, b] {
            let i0 = head.saturating_sub(1);
            let i1 = (l.len() - tail).min(l.len().saturating_sub(1));
            for p in &l[i0..=i1.max(i0).min(l.len().saturating_sub(1))] {
                take(p.0, p.0);
            }
        }
        // Les tirages du hasard : un trait en tirets dont le rythme court
        // depuis la gauche ; tout ce qui suit le changement bouge.
        if old.ghosts || new.ghosts {
            let r = old.plot.right();
            take(r, r);
        }
    }
    // Les points, les losanges : ceux qui ne sont plus, ceux qui viennent.
    for (p, q) in [(&old.pts, &new.pts), (&new.pts, &old.pts)] {
        for d in p.iter().filter(|d| !q.contains(d)) {
            take(d.0, d.0);
        }
    }
    for (p, q) in [(&old.handles, &new.handles), (&new.handles, &old.handles)] {
        for d in p.iter().filter(|d| !q.contains(d)) {
            take(d.0, d.0);
        }
    }
    // La bulle (sa largeur, prudente), le pinceau, le repere SUSTAIN et son
    // etiquette.
    if old.bubble != new.bubble {
        for (x, _, t) in old.bubble.iter().chain(new.bubble.iter()) {
            let hw = tk.text_w(F::Label, t) / 2.0 + tk.s(10.0);
            take(x - hw, x + hw);
        }
    }
    if old.brush != new.brush {
        for (a, b, _) in old.brush.iter().chain(new.brush.iter()) {
            take(*a, *b);
        }
    }
    if old.sus != new.sus {
        for x in old.sus.iter().chain(new.sus.iter()) {
            take(x - tk.s(40.0), x + tk.s(40.0));
        }
    }
    if x0 > x1 {
        // Rien de visible n'a change (le meme dessin, refait).
        return Some(R::new(area.x, area.y, 0.0, 0.0));
    }
    let l = (x0 - pad).max(area.x).floor();
    let r = (x1 + pad).min(area.right()).ceil();
    Some(R::new(l, area.y, (r - l).max(0.0), area.h))
}

/// Un point est-il dans un rectangle ?
fn inside(r: R, x0: i32, y0: i32, x1: i32, y1: i32) -> bool {
    x0 as f32 >= r.x && y0 as f32 >= r.y && x1 as f32 <= r.right() && y1 as f32 <= r.bottom()
}

/// Le decoupage courant est-il tout entier sous la carte (ce qui est dessous
/// ne se voit pas) ?
pub(crate) fn clip_hidden(cv: &Canvas<'_>, occl: Option<R>) -> bool {
    let Some(o) = occl else { return false };
    let c = cv.clip();
    inside(o, c.x, c.y, c.right(), c.bottom())
}

/// Le voile : la WorkStation estompee (la maquette : #101010 a 64 %).
pub(crate) fn draw_scrim(cv: &mut Canvas<'_>, r: R) {
    cv.fill_rect(
        r.x,
        r.y,
        r.w,
        r.h,
        Color {
            a: 163,
            ..rgb(16, 16, 16)
        },
    );
}

/// L'ombre de la carte (la maquette : 0 14 px 40 px, noir a 55 %), en
/// anneaux arrondis qui s'eclaircissent vers le dehors.
pub(crate) fn draw_shadow(cv: &mut Canvas<'_>, tk: &Tokens, card: R) {
    const N: usize = 10;
    let blur = tk.s(40.0);
    let dy = tk.s(14.0);
    let black = Color {
        a: 22,
        ..rgb(0, 0, 0)
    };
    for i in 0..N {
        let e = blur * (N - i) as f32 / N as f32 - blur * 0.5;
        let r = R::new(
            card.x - e,
            card.y + dy - e,
            card.w + 2.0 * e,
            card.h + 2.0 * e,
        );
        if r.w > 0.0 && r.h > 0.0 {
            rrect(cv, r.x, r.y, r.w, r.h, (tk.r.panel + e).max(1.0), black);
        }
    }
}

/// Le dessin du grand editeur (voir [`AreaLook`]).
pub(crate) fn draw_area(
    cv: &mut Canvas<'_>,
    text: &mut TextCache,
    tk: &Tokens,
    r: R,
    a: &AreaLook,
) {
    let c = &tk.c;
    rrect(cv, r.x, r.y, r.w, r.h, tk.r.ctl, c.field);
    rline(cv, r.x, r.y, r.w, r.h, tk.r.ctl, 1.0, c.seam);
    if cv.push_clip(r.x + 1.0, r.y + 1.0, r.w - 2.0, r.h - 2.0) {
        draw_area_in(cv, text, tk, r, a);
    }
    cv.pop_clip();
}

fn draw_area_in(cv: &mut Canvas<'_>, text: &mut TextCache, tk: &Tokens, r: R, a: &AreaLook) {
    let c = &tk.c;
    let p = a.plot;
    let col = a.color;
    // La case du pinceau.
    if let Some((x0, x1, _)) = a.brush {
        cv.fill_rect(x0, p.y, x1 - x0, p.h, c.accent.fade(0.08));
    }
    // La grille (la maquette : #313131, #333333, #3c3c3c, #4a4a4a).
    let minor_x = c.field.mix(c.bg, 0.8);
    let minor_y = c.bg;
    let major_x = c.panel.mix(c.bg, 0.15);
    let major_y = c.select;
    for (x, maj) in &a.vx {
        cv.fill_rect(*x, p.y, 1.0, p.h, if *maj { major_x } else { minor_x });
    }
    for (y, maj) in &a.hy {
        if !*maj {
            cv.fill_rect(p.x, *y, p.w, 1.0, minor_y);
        }
    }
    for (y, maj) in &a.hy {
        if *maj {
            cv.fill_rect(p.x, *y, p.w, 1.0, major_y);
        }
    }
    if let Some(y) = a.zero {
        cv.dash_h(
            p.x,
            p.right(),
            y,
            tk.s(4.0),
            tk.s(3.0),
            c.dim_line.mix(c.tick, 0.5),
        );
    }
    // Les reperes du mode : la boucle, le depart relance, la fin.
    let (x0, x1) = (p.x.round(), p.right().round());
    if a.looping {
        let lc = c.dim_line.mix(c.tick, 0.6);
        let (ya, yb) = (r.y + tk.s(9.0), r.y + tk.s(15.0));
        cv.fill_rect(x0, ya, 1.0, yb - ya, lc);
        cv.fill_rect(x1, ya, 1.0, yb - ya, lc);
        cv.fill_rect(x0, ya, x1 - x0 + 1.0, 1.0, lc);
    }
    if a.trig {
        let (h, w) = (tk.s(6.0), tk.s(5.0));
        let y = r.y + tk.s(2.0);
        cv.fill_convex(&[pt(x0 - w, y), pt(x0 + w, y), pt(x0, y + h)], c.accent);
    }
    if a.end {
        let e = tk.s(8.0);
        cv.fill_rect(x1 - e / 2.0, r.y + tk.s(6.0), e, e, c.dim);
    }
    // Les tirages du hasard, l'aire, le point SUSTAIN, la forme.
    cv.stroke_path(&a.ghost, tk.stroke(1.2), col.fade(0.32));
    cv.fill_path(&a.fill, col.fade(0.10));
    if let Some(sx) = a.sus {
        cv.dash_v(
            sx.round(),
            p.y - tk.s(2.0),
            p.bottom(),
            tk.s(5.0),
            tk.s(4.0),
            col,
        );
    }
    cv.stroke_path(&a.curve, tk.stroke(2.0), col);
    if let Some((bx0, bx1, by)) = a.brush {
        let m = tk.s(2.0);
        cv.fill_rect(
            bx0 + m,
            by - tk.stroke(1.0),
            bx1 - bx0 - 2.0 * m,
            tk.stroke(2.0),
            c.value,
        );
    }
    // Les losanges (une marche : un carre) ; allume, l'accent.
    let lw = tk.stroke(1.2);
    for (x, y, step, lit) in &a.handles {
        let (fill, line) = if *lit {
            (c.accent, c.value)
        } else {
            (c.panel, c.label)
        };
        if *step {
            let h = tk.stroke(3.5);
            cv.fill_rect(
                x - h - lw / 2.0,
                y - h - lw / 2.0,
                2.0 * h + lw,
                2.0 * h + lw,
                line,
            );
            cv.fill_rect(
                x - h + lw / 2.0,
                y - h + lw / 2.0,
                2.0 * h - lw,
                2.0 * h - lw,
                fill,
            );
        } else {
            let (ro, ri) = (tk.stroke(5.0) + lw / 2.0, tk.stroke(5.0) - lw / 2.0);
            let dia = |q: f32| [pt(*x, y - q), pt(x + q, *y), pt(*x, y + q), pt(x - q, *y)];
            cv.fill_convex(&dia(ro), line);
            cv.fill_convex(&dia(ri), fill);
        }
    }
    // Les points (survole : plein ; choisi : clair, son halo).
    let pw = tk.stroke(1.6);
    for (x, y, st) in &a.pts {
        match st {
            2 => {
                cv.fill_circle(*x, *y, tk.s(9.0), c.bright.fade(0.16));
                cv.fill_circle(*x, *y, a.pr + lw / 2.0, rgb(255, 255, 255));
                cv.fill_circle(*x, *y, a.pr - lw / 2.0, c.bright);
            }
            1 => cv.fill_circle(*x, *y, a.pr + pw / 2.0, col),
            _ => {
                cv.fill_circle(*x, *y, a.pr + pw / 2.0, col);
                cv.fill_circle(*x, *y, a.pr - pw / 2.0, c.field);
            }
        }
    }
    // Les etiquettes : a gauche (38 px, a droite), en bas.
    let lab = tk.font(F::Small);
    let strong = tk.font(F::SmallBold);
    let (lw38, lh) = (tk.s(38.0), tk.s(12.0));
    for (y, t, st) in &a.ylab {
        put(
            text,
            cv,
            if *st { strong } else { lab },
            r.x,
            y - lh / 2.0,
            lw38,
            lh,
            t,
            if *st { c.bright } else { c.dim },
            Align::Right,
        );
    }
    for (x, t) in &a.xlab {
        put(
            text,
            cv,
            lab,
            *x,
            p.bottom() + tk.s(6.0),
            tk.s(40.0),
            lh,
            t,
            c.dim,
            Align::Left,
        );
    }
    // L'etiquette de la boucle, au milieu de son crochet.
    if let Some(t) = a.tag {
        let f = tk.font(F::Micro);
        let w = text.measure_t(f.font, t, f.track) + 2.0 * tk.s(6.0);
        let x = (p.x + p.w / 2.0 - w / 2.0).round();
        let y = r.y + tk.s(3.0);
        cv.fill_rect(x, y, w, lh, c.field);
        put(text, cv, f, x, y, w, lh, t, c.dim, Align::Center);
    }
    // L'etiquette SUSTAIN (on la tire).
    if let Some(sx) = a.sus {
        let f = tk.font(F::Micro);
        let t = "SUSTAIN";
        let w = (text.measure_t(f.font, t, f.track) + 2.0 * tk.s(6.0)).ceil();
        let h = tk.s(15.0);
        let x = (sx - w / 2.0).round();
        let y = r.y + tk.s(2.0);
        rrect(cv, x, y, w, h, tk.r.chip, col);
        put(
            text,
            cv,
            f,
            x,
            y,
            w,
            h,
            t,
            col.mix(rgb(0, 0, 0), 0.82),
            Align::Center,
        );
    }
    // La bulle de valeur.
    if let Some((x, bottom, t)) = &a.bubble {
        let f = tk.font(F::Label);
        let w = text.measure_t(f.font, t, f.track) + 2.0 * tk.s(6.0);
        let h = tk.h.bubble;
        let bx = (x - w / 2.0).round();
        let by = (bottom - h).round();
        rrect(cv, bx, by, w, h, tk.r.chip, c.badge);
        put(text, cv, f, bx, by, w, h, t, c.value, Align::Center);
    }
}

/// La tete de lecture : un trait clair, un point en haut, la sortie sur la
/// forme (la maquette ; la valeur vraie, lue a chaque image).
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_head(
    cv: &mut Canvas<'_>,
    tk: &Tokens,
    x: f32,
    y: f32,
    top: f32,
    bottom: f32,
    color: Color,
) {
    let c = &tk.c;
    let x = x.round();
    cv.fill_rect(x, top, 1.0, bottom - top, c.bright.fade(0.7));
    cv.fill_circle(x + 0.5, top - 0.5, tk.stroke(3.5), c.bright);
    cv.fill_circle(x + 0.5, y, tk.stroke(4.0), color.mix(c.bright, 0.4));
}

/// LA CARTE du grand editeur, posee par-dessus tout ce qui est construit.
pub(crate) fn overlay(b: &mut B, v: &View, d: &Data, w: f32, h: f32) {
    let tk = b.tk;
    let c = tk.c;
    let slot = v.big.slot;
    // L'ampli de CP Source : pas de modulateur derriere lui (son nom, ses
    // boutons sont ceux de la bande AMP).
    let amp = slot == AMP_SLOT;
    let row = crate::shapes::row_of(d, slot);
    let (Some(s), Some(look)) = (v.big.shown(), v.big.look.clone()) else {
        return;
    };
    if row.is_none() && !amp {
        return;
    }
    let g = v.big.geo;
    let col = shape_color(b.th, slot);
    let global = row.is_some_and(|r| r.global());
    let name = row.map_or("AMP", |r| r.name.as_str());
    let on = row.is_none_or(|r| r.on);
    let bh = tk.h.md;
    let gap = tk.s(8.0);
    // Le voile (il prend la souris : rien ne traverse), l'ombre, la carte.
    b.push(R::new(0.0, 0.0, w, h), Ctl::ShapeVeil, Look::Scrim, "");
    let sh = tk.s(40.0);
    b.push(
        R::new(
            g.card.x - sh,
            g.card.y - sh + tk.s(14.0),
            g.card.w + 2.0 * sh,
            g.card.h + 2.0 * sh,
        ),
        Ctl::None,
        Look::Shadow { card: g.card },
        "",
    );
    b.panel(g.card, Shade::Card);
    // LA TETE : le point, le nom, le glyphe du mode, MODE, PRESET ; le
    // globe, la croix.
    let hr = R::new(g.card.x + 1.0, g.card.y + 1.0, g.card.w - 2.0, tk.s(36.0));
    b.panel(hr, Shade::Head { fx: false });
    let cy = hr.y + (hr.h - 1.0) / 2.0;
    let mut x = hr.x + tk.s(12.0);
    let ds = tk.s(8.0);
    // Le point d'une forme se tire sur un bouton (`big_away`) ; celui de
    // l'ampli, sa source AMP.
    let source = crate::shapes::amp_source(d).filter(|_| amp);
    if let Some((s, lives)) = source {
        let at = (x + ds / 2.0, cy);
        let c = crate::build::src_color(b.th, s);
        b.grip(at, ds, tk.s(24.0), Ctl::AmpDot(s), c, !lives);
    } else if amp {
        b.push(
            R::new(x, cy - ds / 2.0, ds, ds),
            Ctl::None,
            Look::Dot {
                color: col,
                hollow: !on,
            },
            "",
        );
    } else {
        let at = (x + ds / 2.0, cy);
        b.grip(at, ds, tk.s(24.0), Ctl::HeadDot(slot), col, !on);
    }
    x += ds + gap;
    let tw = (tk.text_w(F::Title, name) + 2.0).ceil();
    let close_x = hr.right() - tk.s(8.0) - tk.s(24.0);
    let globe_x = close_x - gap - tk.s(24.0);
    b.text(
        R::new(x, hr.y, tw.min((globe_x - x).max(0.0)), hr.h - 1.0),
        name,
        F::Title,
        c.bright,
        Align::Left,
    );
    x += tw + gap;
    let gs = tk.s(13.0);
    b.push(
        R::new(x, cy - gs / 2.0, gs, gs),
        Ctl::None,
        Look::ModeGlyph {
            loops: s.mode.loops(),
            color: c.dim,
        },
        if s.mode.loops() {
            "It cycles (LOOP, TRIGGER)"
        } else {
            "It stops at its end (ONE-SHOT, SUSTAIN)"
        },
    );
    let seg_w = |l: &str| (tk.text_w(F::Seg, l) + 2.0 * tk.s(10.0) + 2.0).ceil();
    if let Some(row) = row {
        x += gs + gap + tk.s(6.0) + gap;
        // Des tableaux, pas des listes : rien a allouer a chaque image.
        let labels = Mode::ALL.map(Mode::label);
        let ws = labels.map(seg_w);
        let parts = labels.map(|l| (None, l));
        let tips = if global {
            ["A global shape always loops: every track plays it in time"; 4]
        } else {
            crate::shapes::MODE_TIPS
        };
        x = b.seg_at(
            x,
            cy - bh / 2.0,
            bh,
            &parts,
            &ws,
            s.mode.index() as usize,
            |i| Ctl::ShapeMode(i as u8),
            &tips,
            F::Seg,
        ) + gap;
        let preset = crate::shapes::preset_of(s).map_or("Custom", |p| p.name());
        let pw = b.menu_w(preset).min((globe_x - gap - x).max(tk.s(40.0)));
        b.menu(
            R::new(x, cy - bh / 2.0, pw, bh),
            Ctl::ShapePreset,
            preset,
            false,
            true,
            "Preset: replaces the shape (the usual shapes, ready)",
        );
        let glob = crate::build::glob_state(crate::build::shape_glob(row));
        b.button_ex(
            R::new(globe_x, cy - bh / 2.0, tk.s(24.0), bh),
            Ctl::ModGlobal,
            "",
            Some(Icon::Globe),
            glob.0,
            glob.1,
            Tone::Outline,
            glob.2,
        );
    }
    b.button_ex(
        R::new(close_x, cy - bh / 2.0, tk.s(24.0), bh),
        Ctl::ShapeClose,
        "",
        Some(Icon::X),
        false,
        true,
        Tone::Quiet,
        "Close (Esc): back to the WorkStation",
    );
    // LES REGLAGES : RATE ou TIME, SYNC et sa division, UNI | BI, AMOUNT,
    // SMOOTH, RANDOM, la graine.
    let inner = g.card.inset(1.0);
    let body = R::new(inner.x + gap, hr.bottom() + gap, inner.w - 2.0 * gap, 0.0);
    let band = R::new(body.x, body.y, body.w, tk.s(64.0));
    b.panel(band, Shade::Well);
    let cy = band.y + band.h / 2.0;
    let sep = |b: &mut B, x: f32, cy: f32, hh: f32| {
        b.panel(R::new(x, (cy - hh / 2.0).round(), 1.0, hh), Shade::Rule);
    };
    if amp {
        // L'ampli : ses neuf boutons (les raccourcis de la bande AMP).
        crate::source::amp_knob_row(b, d, band);
    } else {
        let (kw, kh) = (tk.s(54.0), tk.s(58.0));
        let knobs = crate::shapes::knob_specs(s, d.amp.tempo.bar);
        let knob = |b: &mut B, x: f32, i: usize| {
            let (k, val, label, txt, en) = knobs[i].clone();
            b.knob(
                R::new(x, cy - kh / 2.0, kw, kh),
                Ctl::ShapeKnob(k),
                val,
                label,
                &txt,
                en,
                false,
                crate::shapes::knob_tip(s, k),
            );
        };
        let mut x = band.x + tk.s(10.0);
        knob(b, x, 0);
        x += kw + gap;
        let synced = s.sync.is_some();
        let div = s.sync.unwrap_or(v.big.last_div);
        let sw = b.chip_w_pad("SYNC", F::Seg, 8.0);
        let mw = b.menu_w(div.label());
        let colw = sw.max(mw);
        let loops = s.mode.loops();
        b.chip_k(
            R::new(x, cy - tk.s(24.0), sw, bh),
            Ctl::ShapeSyncOn,
            "SYNC",
            synced,
            true,
            Chip::Caps,
            if loops {
                "SYNC: the rate follows the tempo"
            } else {
                "SYNC: the time follows the tempo"
            },
        );
        b.menu(
            R::new(x, cy + tk.s(2.0), colw, bh),
            Ctl::ShapeSync,
            div.label(),
            false,
            synced,
            if loops {
                "One cycle lasts… (with SYNC)"
            } else {
                "The whole run lasts… (with SYNC)"
            },
        );
        x += colw + gap;
        sep(b, x, cy, tk.s(40.0));
        x += 1.0 + gap;
        let pws = ["UNI", "BI"].map(seg_w);
        x = b.seg_at(
            x,
            cy - bh / 2.0,
            bh,
            &[(None, "UNI"), (None, "BI")],
            &pws,
            s.bipolar as usize,
            |i| Ctl::ShapePol(i == 0),
            &[
                "Unipolar: from 0 to 1",
                "Bipolar: from -1 to +1, around zero",
            ],
            F::Seg,
        ) + gap;
        sep(b, x, cy, tk.s(40.0));
        x += 1.0 + gap;
        for i in 1..4 {
            knob(b, x, i);
            x += kw + gap;
        }
        let seed = s.seed.to_string();
        let dw =
            (tk.s(7.0) * 2.0 + tk.icon.lg as f32 + tk.s(5.0) + tk.text_w(F::Label, &seed) + 2.0)
                .ceil();
        let dh = tk.h.lg;
        b.button_ex(
            R::new(x, cy - dh / 2.0, dw, dh),
            Ctl::ShapeSeed,
            &seed,
            Some(Icon::Dices),
            false,
            !global,
            Tone::Normal,
            if global {
                "A global keeps its seed: every track draws the same values"
            } else {
                "New seed: RANDOM varies differently at each cycle (the dashes)"
            },
        );
    }
    // LES OUTILS : POINT | BRUSH, GRID X, SNAP Y ; retourner, effacer, l'aide.
    let ty = band.bottom() + tk.s(6.0);
    let th = tk.h.lg;
    let tws = ["POINT", "BRUSH"].map(|l| (tk.icon.lg as f32 + tk.s(5.0) + seg_w(l)).ceil());
    let mut x = b.seg_at(
        body.x,
        ty,
        th,
        &[(Some(Icon::Spline), "POINT"), (Some(Icon::Pencil), "BRUSH")],
        &tws,
        (v.big.tool == Tool::Brush) as usize,
        |i| Ctl::ShapeTool(i as u8),
        &[
            "Points: add, move, bend",
            "Brush: paint steps snapped to GRID X",
        ],
        F::Seg,
    );
    x += tk.s(6.0) + tk.s(4.0);
    sep(b, x, ty + th / 2.0, tk.s(18.0));
    x += 1.0 + tk.s(4.0) + tk.s(6.0);
    let cap = |b: &mut B, x: f32, t: &str| -> f32 {
        let w = (tk.text_w(F::Band, t) + 2.0).ceil();
        b.text(R::new(x, ty, w, th), t, F::Band, c.dim, Align::Left);
        w
    };
    x += cap(b, x, "GRID X") + tk.s(6.0);
    let gname = GRIDS[(v.big.grid as usize).min(GRIDS.len() - 1)].0;
    let gw = b.menu_w(gname);
    b.menu(
        R::new(x, ty, gw, th),
        Ctl::ShapeGrid,
        gname,
        false,
        true,
        "The columns: where points and the brush snap (Shift: free)",
    );
    x += gw + tk.s(6.0) + tk.s(6.0);
    x += cap(b, x, "SNAP Y") + tk.s(6.0);
    let sname = v.big.snap_name();
    let snw = b.menu_w(&sname);
    b.menu(
        R::new(x, ty, snw, th),
        Ctl::ShapeSnap,
        &sname,
        false,
        true,
        "The rows: steps, or a scale for pitch (Shift: free)",
    );
    let hx = body.right() - tk.s(24.0);
    b.button_ex(
        R::new(hx, ty, tk.s(24.0), th),
        Ctl::ShapeHelp,
        "",
        Some(Icon::Help),
        false,
        true,
        Tone::Quiet,
        HELP,
    );
    let aw = tk.s(28.0);
    // L'ampli ne se retourne ni ne s'efface (ses sections : le retard,
    // l'attaque, le palier) ; la bande AMP le remet a l'ADSR.
    let n_acts = if amp { 0 } else { 3 };
    let acts: [(Ctl, Icon, &str); 3] = [
        (
            Ctl::ShapeFlip(true),
            Icon::FlipHorizontal,
            "Flip: left ↔ right",
        ),
        (Ctl::ShapeFlip(false), Icon::FlipVertical, "Flip: up ↔ down"),
        (Ctl::ShapeClear, Icon::Eraser, "Clear: a straight line"),
    ];
    let mut ax = hx - tk.s(6.0) - 3.0 * aw - 2.0 * tk.s(6.0);
    for (ctl, icon, tip) in acts.into_iter().take(n_acts) {
        b.button_ex(
            R::new(ax, ty, aw, th),
            ctl,
            "",
            Some(icon),
            false,
            true,
            Tone::Raised,
            tip,
        );
        ax += aw + tk.s(6.0);
    }
    // LE DESSIN, puis la tete de lecture (un element etroit, a part).
    b.push(g.area, Ctl::ShapeArea, Look::ShapeArea(look), "");
    let p = g.plot;
    let head = crate::shapes::head(d, slot).filter(|_| p.w > 1.0);
    let (r, lk) = match head {
        Some((hx, hy)) => {
            let x = (p.x + p.w * hx).round();
            let y = p.bottom() - p.h * hy;
            (
                R::new(
                    x - tk.s(6.0),
                    p.y - tk.s(6.0),
                    tk.s(12.0) + 1.0,
                    p.h + tk.s(12.0),
                ),
                Look::ShapeHead {
                    x,
                    y,
                    top: p.y,
                    bottom: p.bottom(),
                    color: col,
                },
            )
        }
        None => (
            R::new(-1000.0, -1000.0, 0.0, 0.0),
            Look::ShapeHead {
                x: -1000.0,
                y: -1000.0,
                top: 0.0,
                bottom: 0.0,
                color: col,
            },
        ),
    };
    b.push(r, Ctl::None, lk, "");
}

/// La couleur d'une forme ouverte : celle de sa source ; l'ampli, l'accent.
pub(crate) fn shape_color(th: &Theme, slot: i32) -> Color {
    if slot == AMP_SLOT {
        th.accent
    } else {
        src_color(th, slot)
    }
}

/// Les gestes, en une infobulle (la maquette).
pub const HELP: &str = "Click: a point (snapped to the grid) · drag: move it · Ctrl+drag: copy it\nAlt+click: delete a point, straighten a curve · Alt+drag: erase\nDiamond: bend · double-click: straight, then step · Ctrl+click: step ↔ slope\nSUSTAIN: drag its label · Shift: no snapping, fine bend · BRUSH: paint steps";

impl View {
    /// Le grand editeur est-il ouvert ?
    pub fn big_open(&self) -> bool {
        self.big.is_open()
    }

    /// Ouvre le grand editeur sur la forme `slot` (elle devient la forme
    /// choisie), ou sur l'ampli de CP Source ([`AMP_SLOT`]). Une source qui
    /// n'est pas une forme : rien.
    pub fn open_big(&mut self, slot: i32) {
        if slot != AMP_SLOT && !matches!(band_of(slot), Some(Band::Shape(_))) {
            return;
        }
        if slot != AMP_SLOT {
            self.sel_slot = slot;
        }
        self.modpop = None;
        let keep = Big {
            slot,
            tool: self.big.tool,
            grid: self.big.grid,
            snap: self.big.snap,
            root: self.big.root,
            last_div: self.big.last_div,
            ..Big::default()
        };
        self.big = keep;
        self.search_focus = false;
        self.patch.find_focus = false;
        self.hover = Ctl::None;
        self.mark_full();
    }

    /// Ferme le grand editeur ; un geste en cours s'ecrit (comme un
    /// relachement).
    pub fn close_big(&mut self) {
        if matches!(self.drag, Some(Drag::Shape(_))) {
            self.drag = None;
            if let Some(a) = self.big_end() {
                self.pending.push(a);
            }
        }
        let keep = Big {
            tool: self.big.tool,
            grid: self.big.grid,
            snap: self.big.snap,
            root: self.big.root,
            last_div: self.big.last_div,
            ..Big::default()
        };
        self.big = keep;
        self.hover = Ctl::None;
        self.mark_full();
    }

    /// Le point de sa tete se tire : il s'efface (les boutons sont dessous).
    pub(crate) fn big_away(&mut self) {
        let slot = self.big.slot;
        if slot != 0 {
            // Ses elements s'en vont tout de suite : la souris voit deja les
            // boutons, sans attendre l'image suivante.
            if let Some(i) = self.big_veil_index() {
                self.items.truncate(i);
            }
            self.close_big();
            self.big.away = slot;
        }
    }

    /// Le geste s'arrete sans rien poser : il revient, s'il s'etait efface.
    pub(crate) fn big_back(&mut self) {
        if self.big.away != 0 {
            self.open_big(self.big.away);
        }
    }

    /// Ce que la carte cache de la WorkStation (son dedans, sans les coins
    /// arrondis), s'il est ouvert.
    pub(crate) fn big_occluder(&self) -> Option<R> {
        if !self.big.is_open() || self.big.look.is_none() {
            return None;
        }
        let k = (self.scale * 6.0).ceil() + 1.0;
        Some(self.big.geo.card.inset(k))
    }

    /// Le rang du voile dans la liste (ce qui est avant lui est la
    /// WorkStation, dessous).
    pub(crate) fn big_veil_index(&self) -> Option<usize> {
        if !self.big.is_open() {
            return None;
        }
        self.items().iter().position(|i| i.ctl == Ctl::ShapeVeil)
    }

    /// Avant la construction : la forme, la geometrie, le dessin (refait
    /// seulement si ce dont il depend a change). La forme disparue, une autre
    /// piste, un autre modulateur choisi : il se ferme.
    pub(crate) fn big_prepare(&mut self, d: &Data, th: &Theme, w: f32, h: f32) {
        if !self.big.is_open() {
            return;
        }
        let slot = self.big.slot;
        // L'ampli : la forme qui joue (generee, ou dessinee et ses boutons en
        // raccourcis).
        let shape = if slot == AMP_SLOT {
            let def = crate::source::defaults();
            Some(crate::amp::effective(d, d.source.unwrap_or(&def)))
        } else {
            crate::shapes::shape_of(d, slot)
                .cloned()
                .filter(|_| self.sel_slot == slot)
        };
        let Some(s) = shape.filter(|_| d.track.is_some()) else {
            self.drag = None;
            self.big.draft = None;
            self.close_big();
            return;
        };
        if let Some(dv) = s.sync {
            self.big.last_div = dv;
        }
        // Une forme changee hors d'un geste (un preset, un retournement) : le
        // point choisi n'est peut-etre plus le meme.
        if self.big.draft.is_none() {
            let before = self.big.shape.as_ref().map(Shape::len);
            if before.is_some_and(|n| n != s.len()) {
                self.big.sel = None;
                self.big.hot = None;
            }
        }
        if let Some(i) = self.big.sel {
            if i >= s.len() {
                self.big.sel = None;
            }
        }
        self.big.shape = Some(s);
        let tk = Tokens::of(th);
        self.big.geo = geo(self, &tk, w, h);
        let grab = match self.drag {
            // La gomme ne se dessine pas : elle ne refait rien en passant.
            Some(Drag::Shape(G::Erase(..))) => None,
            Some(Drag::Shape(g)) => Some(g),
            _ => None,
        };
        let shown = self.big.shown().cloned().unwrap_or_default();
        let key = Key {
            shape: shown,
            area: self.big.geo.area,
            plot: self.big.geo.plot,
            scale: th.scale,
            color: shape_color(th, slot),
            c: tk.c,
            tool: self.big.tool,
            grid: self.big.grid,
            snap: self.big.snap,
            root: self.big.root,
            hot: self.big.hot,
            sel: self.big.sel,
            cell: self.big.cell,
            grab,
        };
        if self.big.key.as_ref() != Some(&key) {
            self.big.stamp += 1;
            let grab_pt = match grab {
                Some(G::Point(i) | G::Copy(_, Some(i))) => Some(i),
                _ => None,
            };
            let mut look = area_look(self.big.stamp, &key, &tk, grab_pt);
            // Le dessin d'avant, de la meme taille : seule sa part qui
            // change se repeindra.
            if let (Some(old), Some(k0)) = (self.big.look.as_ref(), self.big.key.as_ref()) {
                if k0.area == key.area
                    && k0.plot == key.plot
                    && k0.c == key.c
                    && k0.scale == key.scale
                    && k0.color == key.color
                    && k0.tool == key.tool
                    && (k0.grid, k0.snap, k0.root) == (key.grid, key.snap, key.root)
                    && same_look(&k0.shape, &key.shape)
                {
                    look.base = old.stamp;
                    look.dirty = area_dirty(old, &look, key.area, &tk);
                }
            }
            self.big.look = Some(Arc::new(look));
            self.big.key = Some(key);
        }
    }

    /// Le point de la forme sous la souris (0..1, y vers le haut), sans
    /// borne.
    fn big_at(&self, x: f32, y: f32) -> (f64, f64) {
        let p = self.big.geo.plot;
        (
            ((x - p.x) / p.w.max(1.0)) as f64,
            ((p.bottom() - y) / p.h.max(1.0)) as f64,
        )
    }

    /// Ce que la souris touche dans le dessin (la maquette : un point a 9
    /// px, un losange a 8, l'etiquette SUSTAIN a 34 de son x).
    pub(crate) fn big_hit(&self, s: &Shape, x: f32, y: f32) -> Option<Hit> {
        let p = self.big.geo.plot;
        let sc = self.scale.max(0.1);
        let mut best = None;
        let mut bd = (9.0 * sc).powi(2);
        for (i, q) in s.points().iter().enumerate() {
            let dx = p.x + p.w * q.x as f32 - x;
            let dy = p.bottom() - p.h * q.y as f32 - y;
            let d = dx * dx + dy * dy;
            if d <= bd {
                bd = d;
                best = Some(Hit::Pt(i));
            }
        }
        if best.is_some() {
            return best;
        }
        if self.big.tool == Tool::Point {
            for i in 0..s.len().saturating_sub(1) {
                if let Some((hx, hy, _)) = handle(s, i, p, sc) {
                    if (hx - x).powi(2) + (hy - y).powi(2) <= (8.0 * sc).powi(2) {
                        return Some(Hit::Crv(i));
                    }
                }
            }
        }
        if s.mode == Mode::Sustain && y < p.y {
            let sx = p.x + p.w * s.sus_x() as f32;
            if (x - sx).abs() <= 34.0 * sc {
                return Some(Hit::Sus);
            }
        }
        None
    }

    /// La case du pinceau sous la souris (GRID X, 16 colonnes s'il est
    /// libre ; SNAP Y sauf Maj).
    fn big_cell(&self, x: f32, y: f32, free: bool) -> Option<Cell> {
        let p = self.big.geo.plot;
        let m = 4.0 * self.scale;
        if x < p.x - m || x > p.right() + m {
            return None;
        }
        let n = match self.big.grid_n() {
            0 => 16,
            n => n,
        };
        let (fx, fy) = self.big_at(x, y);
        let c = ((fx * n as f64).floor() as i64).clamp(0, n as i64 - 1) as u32;
        let yv = if free {
            fy
        } else {
            snap_y(fy, &self.big.snap_y())
        };
        Some(Cell {
            c,
            a: c as f64 / n as f64,
            b: (c + 1) as f64 / n as f64,
            y: clamp01(yv),
        })
    }

    /// Un geste commence : le brouillon part de la forme du module.
    fn big_begin(&mut self, base: Shape, draft: Shape, g: G) {
        self.big.start = Some(base);
        self.big.draft = Some(draft);
        self.big.sent = None;
        self.big.unsent = false;
        self.drag = Some(Drag::Shape(g));
        self.mark();
    }

    /// Le brouillon a change pendant le geste : rien ne part a ce mouvement
    /// de la souris (une souris a 1 kHz ecrivait autant), l'image suivante
    /// l'ecrit ([`View::shape_flush`]).
    fn big_write(&mut self) -> Option<Act> {
        self.big.unsent = true;
        self.mark();
        None
    }

    /// L'ECRITURE D'UN GESTE, une fois par image au plus (le module
    /// l'appelle a chaque image, avant de la dessiner) : le dernier
    /// brouillon, s'il a change depuis la derniere.
    pub fn shape_flush(&mut self, now: Instant) -> Option<Act> {
        // Le puits de l'ampli ecrit ses gestes de la meme facon.
        if let Some(a) = self.amp_flush(now) {
            return Some(a);
        }
        if !matches!(self.drag, Some(Drag::Shape(_))) || !self.big.unsent {
            return None;
        }
        let s = self.big.draft.clone()?;
        self.big.sent = Some(now);
        self.big.unsent = false;
        Some(Act::ShapeDraw(self.big.slot, Box::new(s), false))
    }

    /// La fin d'un geste : l'ecriture qui fait le pas d'annulation, si la
    /// forme a change.
    pub(crate) fn big_end(&mut self) -> Option<Act> {
        let s = self.big.draft.take()?;
        let start = self.big.start.take();
        let sent = self.big.sent.take().is_some();
        self.big.unsent = false;
        self.mark();
        if start.as_ref() == Some(&s) {
            // Revenu a son depart : rien a annuler, mais ce qui est parti
            // pendant le geste se defait (le son rend la forme d'avant).
            return sent.then(|| Act::ShapeDraw(self.big.slot, Box::new(s), false));
        }
        self.big.shape = Some(s.clone());
        Some(Act::ShapeDraw(self.big.slot, Box::new(s), true))
    }

    /// Un geste d'un coup (double-clic, Alt + clic, retourner, effacer) :
    /// ecrit tout de suite, son pas d'annulation.
    fn big_commit(&mut self, s: Shape) -> Option<Act> {
        if self.big.shape.as_ref() == Some(&s) {
            return None;
        }
        self.big.shape = Some(s.clone());
        self.mark();
        Some(Act::ShapeDraw(self.big.slot, Box::new(s), true))
    }

    /// Un bouton presse dans le dessin. `None` : rien a ecrire (un geste a
    /// peut-etre commence).
    pub(crate) fn big_down(&mut self, x: f32, y: f32, dbl: bool, mods: Mods) -> Option<Act> {
        let base = self.big.shape.clone()?;
        let free = mods.shift;
        let h = self.big_hit(&base, x, y);
        // Avant l'outil et avant le double-clic : deux Alt + clic rapides en
        // font un, et enlevent deux points.
        if mods.alt {
            return self.big_alt(base, h, x, y);
        }
        if self.big.tool == Tool::Brush {
            self.big.sel = None;
            self.big_begin(base.clone(), base, G::Brush(None));
            return self.big_paint(x, y, free);
        }
        if mods.ctrl {
            match h {
                Some(Hit::Pt(i)) => {
                    self.big.sel = Some(i);
                    self.big.hot = h;
                    self.big_begin(base.clone(), base, G::Copy((x, y), None));
                    return None;
                }
                Some(Hit::Crv(i)) => {
                    let mut s = base;
                    s.toggle_step(i);
                    return self.big_commit(s);
                }
                _ => {}
            }
        }
        if dbl {
            match h {
                Some(Hit::Pt(i)) => {
                    let mut s = base;
                    if !s.delete_point(i) {
                        return None;
                    }
                    self.big.sel = None;
                    self.big.hot = None;
                    return self.big_commit(s);
                }
                Some(Hit::Crv(i)) => {
                    let mut s = base;
                    s.cycle_seg(i);
                    return self.big_commit(s);
                }
                _ => {}
            }
        }
        match h {
            Some(Hit::Pt(i)) => {
                self.big.sel = Some(i);
                self.big.hot = h;
                self.big_begin(base.clone(), base, G::Point(i));
                None
            }
            Some(Hit::Crv(i)) => {
                self.big.hot = h;
                let (_, my) = self.big_at(x, y);
                let on = handle(&base, i, self.big.geo.plot, self.scale.max(0.1))
                    .map_or(my, |(hx, hy, _)| self.big_at(hx, hy).1);
                self.big.aim = Aim::new(my, on, free);
                self.big_begin(base.clone(), base, G::Curve(i));
                None
            }
            Some(Hit::Sus) => {
                self.big_begin(base.clone(), base, G::Sus);
                None
            }
            None => {
                let p = self.big.geo.plot;
                let m = 8.0 * self.scale;
                if x < p.x - m || x > p.right() + m || y < p.y - m || y > p.bottom() + m {
                    return None;
                }
                let (fx, fy) = self.big_at(x, y);
                let (sx, sy) = if free {
                    (fx, fy)
                } else {
                    (
                        snap_x(fx, self.big.grid_n()),
                        snap_y(fy, &self.big.snap_y()),
                    )
                };
                let mut s = base.clone();
                let i = s.add_point(sx, sy)?;
                self.big.sel = Some(i);
                self.big.hot = Some(Hit::Pt(i));
                self.big_begin(base, s, G::Point(i));
                self.big_write()
            }
        }
    }

    /// ALT ENLEVE : un point part (un bout reste, et rien ne se tire), un
    /// losange redevient droit ; tenu, la gomme (dans le vide aussi) enleve
    /// chaque point sur son passage.
    fn big_alt(&mut self, base: Shape, h: Option<Hit>, x: f32, y: f32) -> Option<Act> {
        let mut s = base.clone();
        match h {
            Some(Hit::Crv(i)) => {
                s.set_seg(i, Seg::LINE);
                return self.big_commit(s);
            }
            Some(Hit::Pt(i)) => {
                if !s.delete_point(i) {
                    return None;
                }
            }
            Some(Hit::Sus) => return None,
            None => {}
        }
        self.big.sel = None;
        self.big.hot = None;
        self.big.cell = None;
        let gone = s != base;
        self.big_begin(base, s, G::Erase(x, y));
        if gone { self.big_write() } else { None }
    }

    /// La gomme passe de `a` a `b` (a l'ecran).
    fn big_erase(&mut self, a: (f32, f32), b: (f32, f32)) -> Option<Act> {
        let p = self.big.geo.plot;
        let near = (9.0 * self.scale.max(0.1)).powi(2);
        self.drag = Some(Drag::Shape(G::Erase(b.0, b.1)));
        let draft = self.big.draft.as_mut()?;
        let n = draft.len();
        for i in (0..n).rev() {
            let q = draft.points()[i];
            let at = (p.x + p.w * q.x as f32, p.bottom() - p.h * q.y as f32);
            if off_line(at, a, b) <= near {
                draft.delete_point(i);
            }
        }
        if draft.len() == n {
            return None;
        }
        self.big_write()
    }

    /// Ctrl + tirer un point : sa copie suit la souris, le point reste. Sur
    /// un point deja la (le sien d'abord), elle attend ou elle est.
    fn big_copy(&mut self, from: (f32, f32), sx: f64, sy: f64) -> Option<Act> {
        let mut s = self.big.start.clone()?;
        let sx = clamp01(sx);
        if s.points().iter().any(|q| (q.x - sx).abs() < SAME_X) {
            return None;
        }
        let i = s.add_point(sx, sy)?;
        if self.big.draft.as_ref() == Some(&s) {
            return None;
        }
        self.big.draft = Some(s);
        self.big.sel = Some(i);
        self.big.hot = Some(Hit::Pt(i));
        self.drag = Some(Drag::Shape(G::Copy(from, Some(i))));
        self.big_write()
    }

    /// La souris bouge pendant un geste du dessin.
    pub(crate) fn big_drag(&mut self, g: G, x: f32, y: f32, mods: Mods) -> Option<Act> {
        let free = mods.shift;
        match g {
            G::Brush(_) => return self.big_paint(x, y, free),
            G::Erase(x0, y0) => return self.big_erase((x0, y0), (x, y)),
            _ => {}
        }
        let (fx, fy) = self.big_at(x, y);
        let (gn, snap) = (self.big.grid_n(), self.big.snap_y());
        let (sx, sy) = if free {
            (fx, fy)
        } else {
            (snap_x(fx, gn), snap_y(fy, &snap))
        };
        if let G::Copy(from, at) = g {
            if at.is_none() && !pulled(from, (x, y), self.scale) {
                return None;
            }
            return self.big_copy(from, sx, sy);
        }
        let draft = self.big.draft.as_mut()?;
        let changed = match g {
            G::Point(i) => {
                let before = draft.points().get(i).copied();
                draft.move_point(i, sx, sy);
                draft.points().get(i).copied() != before
            }
            G::Curve(i) => {
                let before = draft.points().get(i).map(|p| p.seg);
                let end = |k: usize| draft.points().get(k).map_or(0.0, |p| p.y);
                let ty = self.big.aim.at(fy, free, end(i), end(i + 1));
                draft.bend(i, ty);
                draft.points().get(i).map(|p| p.seg) != before
            }
            G::Sus => {
                let before = draft.sus;
                draft.sus_to(fx) != before
            }
            G::Brush(_) | G::Copy(..) | G::Erase(..) => false,
        };
        if !changed {
            return None;
        }
        self.big_write()
    }

    /// Le pinceau sous la souris : sa case devient une marche ; les cases
    /// qu'une souris rapide a sautees prennent la hauteur de la droite qui
    /// relie les deux (calee comme le reste du geste).
    fn big_paint(&mut self, x: f32, y: f32, free: bool) -> Option<Act> {
        let cell = self.big_cell(x, y, free)?;
        let Some(Drag::Shape(G::Brush(last))) = self.drag else {
            return None;
        };
        if last == Some(cell) {
            return None;
        }
        let n = match self.big.grid_n() {
            0 => 16,
            n => n,
        };
        let snap = self.big.snap_y();
        let draft = self.big.draft.as_mut()?;
        if let Some(l) = last {
            let (c0, c1) = (l.c as i64, cell.c as i64);
            if (c1 - c0).abs() > 1 {
                let dir = (c1 - c0).signum();
                let mut j = c0 + dir;
                while j != c1 {
                    let t = (j - c0) as f64 / (c1 - c0) as f64;
                    let yj = l.y + (cell.y - l.y) * t;
                    let yj = if free { yj } else { snap_y(yj, &snap) };
                    draft.brush(j as f64 / n as f64, (j + 1) as f64 / n as f64, yj);
                    j += dir;
                }
            }
        }
        draft.brush(cell.a, cell.b, cell.y);
        self.drag = Some(Drag::Shape(G::Brush(Some(cell))));
        self.big.cell = Some(cell);
        self.big_write()
    }

    /// Le survol du dessin (sans geste) : le point, le losange ou
    /// l'etiquette vises ; la case du pinceau.
    pub(crate) fn big_hover(&mut self, x: f32, y: f32, mods: Mods) {
        let (hot, cell) = match (&self.big.shape, self.hover == Ctl::ShapeArea) {
            (Some(s), true) => match self.big.tool {
                Tool::Point => (self.big_hit(s, x, y), None),
                Tool::Brush => (None, self.big_cell(x, y, mods.shift)),
            },
            _ => (None, None),
        };
        if hot != self.big.hot || cell != self.big.cell {
            self.big.hot = hot;
            self.big.cell = cell;
            self.mark();
        }
    }

    /// Un bouton presse : le dessin et le voile du grand editeur ouvert ; une
    /// tuile de forme double-cliquee l'ouvre. `None` : le geste de toujours.
    pub(crate) fn big_press(
        &mut self,
        x: f32,
        y: f32,
        b: Button,
        dbl: bool,
        mods: Mods,
        c: &Ctl,
    ) -> Option<Option<Act>> {
        if !self.big.is_open() {
            // Deux Alt + clic de suite enlevent deux tuiles.
            if let (Ctl::Tile(s), Button::Left, true) = (c, b, dbl && !mods.alt) {
                if matches!(band_of(*s), Some(Band::Shape(_))) {
                    let s = *s;
                    self.open_big(s);
                    return Some(Some(Act::Changed));
                }
            }
            return None;
        }
        match c {
            Ctl::ShapeArea if b == Button::Left => Some(self.big_down(x, y, dbl, mods)),
            // Le voile prend tout ; le dessin n'a pas de menu.
            Ctl::ShapeArea | Ctl::ShapeVeil => Some(None),
            // Ses boutons tournes gardent leur menu (les sources) ; les
            // autres n'en ont pas.
            _ if b == Button::Right && !matches!(self.look_of(c), Some(Look::Knob { .. })) => {
                Some(None)
            }
            _ => None,
        }
    }

    /// La souris du dessin (le module la pose a chaque survol) : ce que
    /// ferait un geste ici, les touches comprises.
    pub fn big_pointer(&self, m: Mods) -> Pointer {
        let g = match self.drag {
            Some(Drag::Shape(g)) => Some(g),
            _ => None,
        };
        match (g, self.big.hot) {
            (Some(G::Erase(..)), _) => return Pointer::NoteErase,
            (Some(G::Copy(..)), _) => return Pointer::NoteCopy,
            (None, _) if m.alt => return Pointer::NoteErase,
            (None, Some(Hit::Pt(_))) if m.ctrl => return Pointer::NoteCopy,
            _ => {}
        }
        if self.big.tool == Tool::Brush {
            return Pointer::NotePaint;
        }
        match (g, self.big.hot) {
            (Some(G::Point(_)), _) | (None, Some(Hit::Pt(_))) => Pointer::HandScroll,
            (Some(G::Curve(_)), _) | (None, Some(Hit::Crv(_))) => Pointer::ResizeNS,
            (Some(G::Sus), _) | (None, Some(Hit::Sus)) => Pointer::ResizeWE,
            _ => Pointer::NoteDraw,
        }
    }

    /// Les clics que le grand editeur tient seul ; `None` : ce n'en etait
    /// pas un.
    pub(crate) fn big_click(&mut self, c: &Ctl) -> Option<Option<Act>> {
        let a = match c {
            Ctl::ShapeExpand => {
                let s = self.sel_slot;
                self.open_big(s);
                Some(Act::Changed)
            }
            Ctl::AmpExpand => {
                self.open_big(AMP_SLOT);
                Some(Act::Changed)
            }
            Ctl::ShapeClose => {
                self.close_big();
                Some(Act::Changed)
            }
            Ctl::ShapeTool(t) => {
                self.big.tool = if *t == 1 { Tool::Brush } else { Tool::Point };
                self.big.hot = None;
                self.big.cell = None;
                if self.big.tool == Tool::Brush {
                    self.big.sel = None;
                }
                self.mark();
                Some(Act::Changed)
            }
            Ctl::ShapeGrid => {
                let e: Vec<Entry> = GRIDS
                    .iter()
                    .enumerate()
                    .map(|(i, (n, _))| Entry::check(1 + i as u32, *n, i == self.big.grid as usize))
                    .collect();
                let (x, y) = self.pop_at(c);
                self.open_pop(Pop::menu(POP_GRID, e, x, y));
                Some(Act::Changed)
            }
            Ctl::ShapeSnap => {
                let mut e = vec![Entry::check(1, "Off", self.big.snap == 0)];
                for (k, n) in STEPS.iter().enumerate() {
                    e.push(Entry::check(
                        2 + k as u32,
                        format!("{n} steps"),
                        self.big.snap == 1 + k as u8,
                    ));
                }
                e.push(Entry::Sep);
                for sc in 0..SEQ_MASKS.len() {
                    e.push(Entry::check(
                        100 + sc as u32,
                        SCALES[sc + 1],
                        self.big.scale() == Some(sc),
                    ));
                }
                e.push(Entry::Sep);
                let roots: Vec<Entry> = ROOTS
                    .iter()
                    .enumerate()
                    .map(|(i, n)| Entry::check(200 + i as u32, *n, self.big.root as usize == i))
                    .collect();
                e.push(Entry::sub("Root", roots));
                let (x, y) = self.pop_at(c);
                self.open_pop(Pop::menu(POP_SNAP, e, x, y));
                Some(Act::Changed)
            }
            Ctl::ShapeFlip(hz) => {
                let mut s = self.big.shape.clone()?;
                if *hz {
                    s.flip_h();
                } else {
                    s.flip_v();
                }
                self.big.sel = None;
                self.big.hot = None;
                return Some(self.big_commit(s));
            }
            Ctl::ShapeClear => {
                let mut s = self.big.shape.clone()?;
                s.clear();
                self.big.sel = None;
                self.big.hot = None;
                return Some(self.big_commit(s));
            }
            Ctl::ShapeHelp | Ctl::ShapeVeil | Ctl::ShapeArea => None,
            _ => return None,
        };
        Some(a)
    }

    /// Ou s'ouvre le menu d'un controle : sous lui.
    fn pop_at(&self, c: &Ctl) -> (f32, f32) {
        self.items()
            .iter()
            .rev()
            .find(|i| &i.ctl == c)
            .map_or(self.mouse, |i| (i.r.x, i.r.bottom() + 2.0))
    }

    /// Ce que rendent les menus de GRID X et de SNAP Y.
    pub(crate) fn big_pop_out(&mut self, ctx: u32, o: Out) -> Option<Act> {
        if let Out::Pick(id) = o {
            match (ctx, id) {
                (POP_GRID, 1..=9) => self.big.grid = (id - 1) as u8,
                (POP_SNAP, 1..=4) => self.big.snap = (id - 1) as u8,
                (POP_SNAP, 100..=115) => self.big.snap = SNAP_SCALE + (id - 100) as u8,
                (POP_SNAP, 200..=211) => self.big.root = (id - 200) as u8,
                _ => {}
            }
            self.big.cell = None;
        }
        self.mark();
        Some(Act::Changed)
    }
}
