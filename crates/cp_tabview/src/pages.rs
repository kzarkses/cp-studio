//! Le mode Pages : une guitare entiere sur ses feuilles, telles que le PDF
//! les ecrira (le meme rendu, `print::render_with`, a la resolution de
//! l'ecran, sur le meme plan). La mise en page se fait sur la feuille :
//! - un clic sur une note la choisit (Ctrl : en plus ou en moins, Maj : en
//!   plus) ; ailleurs sur une ligne, la tete de lecture y va ; le clic droit
//!   glisse choisit au lasso (Cedric, 2026-11-29) ;
//! - les notes choisies se glissent le long de leur ligne : leur place sur
//!   le papier change, jamais leur temps (des paquets de notes, de l'air) ;
//!   les fleches les poussent d'un millimetre, G les serre en paquet ;
//! - une barre de mesure se tire (deux mesures voisines s'echangent la
//!   place) ; la poignee au bout d'une ligne fait passer des mesures a la
//!   ligne suivante ; celle a gauche d'une ligne lui donne de l'air ;
//! - Entree coupe la ligne avant les notes choisies (Maj : la page) ; le
//!   clic droit ouvre le menu de la mise en page (couper, recoller, paquets,
//!   textes) ; la marque d'une coupe se clique pour la retirer ;
//! - un double-clic sur une note ramene aux pistes, la note choisie ; sur un
//!   texte, il le corrige.
//!
//! Les pages rendues sont gardees tant que rien ne change (les notes, le
//! reglage, la taille) : un survol ou la tete de lecture ne les refait pas.

use std::collections::BTreeSet;
use std::hash::{Hash, Hasher};

use cp_gfx::text::{Align, Font, TextCache};
use cp_gfx::{Canvas, Color, Surface};
use cp_ui::{Button, Ev, Icon, IconCache, Mods, Pointer, Theme, vk};

use crate::page::{Layout, PText, PageSetup, SysGeo, free_q};
use crate::{Act, Arr, Drag, HBox, Hit, Item, Pick, Sel, print};

/// L'air autour des feuilles (a l'echelle de l'ecran).
const PAD: f32 = 24.0;
/// La distance a laquelle une barre se vise.
const NEAR: f32 = 4.0;
/// L'ecart le plus serre entre deux colonnes placees a la main, et celui
/// d'un paquet (a l'echelle des portees).
const MIN_GAP: f32 = 11.0;
const PACK_GAP: f32 = 14.0;
/// Un geste commence au-dela de ces pixels.
const MOVE_PX: f32 = 3.0;

/// La cle d'une note (`TNote::key`).
type Key = (i64, i32);

/// La taille des feuilles a l'ecran.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    /// Une feuille entiere dans la hauteur.
    Page,
    /// Une feuille dans la largeur.
    Width,
    /// Le zoom de Cedric.
    Zoom,
}

/// Ce que vise la souris sur les feuilles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PHit {
    None,
    /// Une barre au milieu d'une ligne (avant la mesure `m`) : elle se tire.
    Bar {
        p: usize,
        k: usize,
        m: i64,
    },
    /// La poignee au bout d'une ligne.
    Grip {
        p: usize,
        k: usize,
    },
    /// La poignee d'air, dans la marge, au-dessus de la gauche d'une ligne.
    Space {
        p: usize,
        k: usize,
    },
    /// La marque d'une ligne qui s'ouvre sur une coupe posee a la main (dans
    /// sa marge) : un clic la retire.
    BreakMark {
        p: usize,
        k: usize,
    },
    /// Le saut de page pose a la main qui ouvre la feuille `p` (sa marque est
    /// au pied de la feuille d'avant).
    PageMark {
        p: usize,
    },
    /// Un texte pose sur la feuille (son rang).
    Text {
        i: usize,
    },
    Note {
        p: usize,
        key: Key,
    },
    /// Une ligne, hors des notes : l'instant sous la souris.
    Line {
        p: usize,
        k: usize,
        q: f64,
    },
}

/// L'endroit d'un clic droit sur la feuille : ce que le menu de la mise en
/// page y ferait. Il se rejoue avec la reponse du menu (le popover) : rien
/// n'y tient a la geometrie de l'ecran.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    /// L'instant vise (une note : sa colonne).
    pub q: f64,
    /// Ou couper : avant la mesure `m` (en mesures), avant la colonne a
    /// `cut` (en jeu libre).
    pub m: i64,
    pub cut: f64,
    /// La ligne : sa cle, ses instants (de son debut a celui de la suivante),
    /// ses mesures.
    pub key: f64,
    pub q0: f64,
    pub q1: f64,
    pub m0: i64,
    pub m1: i64,
    /// Elle s'ouvre sur une coupe posee a la main.
    pub manual: bool,
    /// La premiere ligne de la guitare.
    pub first: bool,
    /// Un texte pose ici : son decalage (echelle des portees).
    pub dx: f32,
    pub dy: f32,
    /// Le texte sous la souris.
    pub text: Option<usize>,
    pub free: bool,
}

/// Une ligne du menu de la mise en page (`None` : un separateur).
#[derive(Clone, Debug, PartialEq)]
pub struct MenuLine {
    pub id: u32,
    pub text: String,
    pub checked: bool,
    pub enabled: bool,
}

/// Des notes qu'on glisse : celles qui bougent (instant, x de depart, leur
/// zone), celles qui se figent a leur place (leur ligne ou leur mesure ne
/// bouge pas avec elles), et jusqu'ou le geste peut aller.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PlacePlan {
    moving: Vec<(f64, f32, f32, f32)>,
    bake: Vec<(f64, f32)>,
    lo: f32,
    hi: f32,
}

/// Les colonnes d'une zone (une mesure ; en jeu libre, une ligne) qui porte
/// des notes choisies : (instant, x, choisie), dans l'ordre.
struct Unit {
    a0: f32,
    a1: f32,
    cols: Vec<(f64, f32, bool)>,
}

/// L'etat du mode Pages.
pub struct Pages {
    /// La guitare montree.
    pub t: usize,
    pub fit: Fit,
    /// La largeur d'une feuille a l'ecran (`Fit::Zoom`).
    pub zoom: f32,
    pub scroll: f32,
    pub hover: PHit,
    /// Les notes choisies sur la feuille (leurs cles sur la feuille : une
    /// partition aux reprises ecrites une fois n'a plus le temps des prises).
    pub chosen: BTreeSet<Key>,
    /// Le texte choisi (Suppr l'efface).
    pub text_sel: Option<usize>,
    /// Le lasso : ses coins ; le choix d'avant lui.
    pub(crate) lasso: Option<(f32, f32, f32, f32)>,
    lasso_base: BTreeSet<Key>,
    /// Les notes qu'on glisse.
    place: Option<PlacePlan>,
    /// Le reglage au debut d'un geste (un pas d'annulation a sa fin, s'il a
    /// change).
    before: Option<PageSetup>,
    pub(crate) cache: Option<Cache>,
    /// Les feuilles a l'ecran (x, y, l, h), au dernier dessin.
    pub(crate) rects: Vec<(f32, f32, f32, f32)>,
    content_h: f32,
}

/// Les feuilles rendues, et ce qu'elles portent.
pub(crate) struct Cache {
    key: u64,
    pub(crate) surfs: Vec<Surface>,
    pub(crate) lay: Layout,
    pub(crate) item: Item,
    /// Refaites en partie pendant un geste (les feuilles a l'ecran) : toutes
    /// se refont quand il finit.
    pub(crate) partial: bool,
}

impl Pages {
    pub fn new(t: usize) -> Pages {
        Pages {
            t,
            fit: Fit::Page,
            zoom: 620.0,
            scroll: 0.0,
            hover: PHit::None,
            chosen: BTreeSet::new(),
            text_sel: None,
            lasso: None,
            lasso_base: BTreeSet::new(),
            place: None,
            before: None,
            cache: None,
            rects: Vec::new(),
            content_h: 0.0,
        }
    }

    /// Les systemes de toutes les feuilles, dans l'ordre : (feuille, rang).
    fn order(&self) -> Vec<(usize, usize)> {
        let Some(c) = &self.cache else {
            return Vec::new();
        };
        c.lay
            .pages
            .iter()
            .enumerate()
            .flat_map(|(p, pg)| (0..pg.systems.len()).map(move |k| (p, k)))
            .collect()
    }

    fn sys(&self, p: usize, k: usize) -> Option<&SysGeo> {
        self.cache.as_ref()?.lay.pages.get(p)?.systems.get(k)
    }

    /// La partition a ses reprises ecrites une fois : ni son temps ni ses
    /// cles ne sont ceux des prises.
    fn compact(&self) -> bool {
        self.cache
            .as_ref()
            .is_some_and(|c| !c.item.repeats.is_empty())
    }
}

/// Une ligne pointillee horizontale.
fn dash_h(cv: &mut Canvas<'_>, x0: f32, x1: f32, y: f32, h: f32, c: Color) {
    let mut x = x0;
    while x < x1 {
        cv.fill_rect(x, y, (6.0f32).min(x1 - x), h, c);
        x += 10.0;
    }
}

fn dash_v(cv: &mut Canvas<'_>, x: f32, y0: f32, y1: f32, w: f32, c: Color) {
    let mut y = y0;
    while y < y1 {
        cv.fill_rect(x, y, w, (6.0f32).min(y1 - y), c);
        y += 10.0;
    }
}

fn inside(r: (f32, f32, f32, f32), x: f32, y: f32) -> bool {
    x >= r.0 && x < r.0 + r.2 && y >= r.1 && y < r.1 + r.3
}

fn near_q(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.6 / 960.0
}

/// En jeu libre, une coupe change ce que portent les lignes qui la suivent
/// (jusqu'a la coupe suivante) : leurs notes reprennent la place du moteur.
fn free_reflow(s: &mut PageSetup, q: f64) {
    let next = s
        .free_breaks
        .iter()
        .copied()
        .find(|&x| x > q + 0.6 / 960.0)
        .unwrap_or(f64::INFINITY);
    s.clear_places(q, next);
}

impl Arr {
    // -----------------------------------------------------------------------
    // Entrer, sortir
    // -----------------------------------------------------------------------

    pub fn pages_on(&self) -> bool {
        self.pages.is_some()
    }

    /// Le mode Pages sur la guitare `t` (aucune : retour aux pistes).
    pub fn set_pages(&mut self, t: Option<usize>) {
        self.pages = t.filter(|&t| t < self.tracks.len()).map(Pages::new);
        self.drag = None;
        self.palette = None;
        self.dirty = true;
    }

    /// La guitare d'un mode Pages qui s'ouvre : celle choisie, sinon la
    /// premiere.
    pub fn pages_default_track(&self) -> Option<usize> {
        self.sel_track().or((!self.tracks.is_empty()).then_some(0))
    }

    /// L'item que montrent les feuilles : la guitare entiere, ses reprises
    /// ecrites une fois si son reglage le demande.
    pub fn pages_item(&self, t: usize) -> Option<Item> {
        let tr = self.tracks.get(t)?;
        let it = print::whole_track(tr)?;
        Some(if tr.head.page.repeats && !it.free {
            print::with_repeats(&it)
        } else {
            it
        })
    }

    /// Le bureau : a gauche du panneau, sous la barre.
    fn desk(&self) -> (f32, f32, f32, f32) {
        let l = self.lay;
        let w = if l.panel_w > 0.0 {
            l.panel_x - 1.0
        } else {
            l.w
        };
        (0.0, l.top, w.max(10.0), (l.bottom - l.top).max(10.0))
    }

    /// La taille d'une feuille a l'ecran, et les colonnes de feuilles.
    fn sheet(&self, pg: &Pages, setup: &PageSetup) -> (f32, f32, usize) {
        let (_, _, dw, dh) = self.desk();
        let pad = PAD * self.scale;
        let paper = setup.paper(96.0);
        let ratio = paper.h_mm / paper.w_mm;
        let pw = match pg.fit {
            Fit::Page => (dh - 2.0 * pad) / ratio,
            Fit::Width => dw - 2.0 * pad,
            Fit::Zoom => pg.zoom * self.scale,
        }
        .clamp(160.0, 3000.0)
        .round();
        let ph = (pw * ratio).round();
        let cols = (((dw - pad) / (pw + pad)).floor() as usize).max(1);
        (pw, ph, cols)
    }

    /// L'empreinte de ce que les feuilles montrent : elles ne se refont que
    /// si elle change.
    fn pages_key(&self, t: usize, pw: f32) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        let Some(tr) = self.tracks.get(t) else {
            return 0;
        };
        tr.head.page.to_text().hash(&mut h);
        (pw as i32, tr.head.tuning, tr.head.free, &tr.head.name).hash(&mut h);
        format!("{:?}", self.meter.changes).hash(&mut h);
        for it in &tr.items {
            (&it.guid, it.qn0.to_bits(), it.qn1.to_bits(), it.free).hash(&mut h);
            for n in &it.doc {
                (
                    n.qn0.to_bits(),
                    n.qn1.to_bits(),
                    n.pitch,
                    n.string,
                    n.fret,
                    n.marks,
                )
                    .hash(&mut h);
                format!("{:?}{:?}", n.tech, n.bend).hash(&mut h);
            }
        }
        h.finish()
    }

    /// Refait les feuilles si ce qu'elles montrent a change.
    fn pages_render(&mut self, text: &mut TextCache) {
        let Some(t) = self.pages.as_ref().map(|p| p.t) else {
            return;
        };
        if t >= self.tracks.len() {
            self.pages = None;
            return;
        }
        let setup = self.tracks[t].head.page.clone();
        let Some(pg) = self.pages.as_ref() else {
            return;
        };
        let (pw, _, _) = self.sheet(pg, &setup);
        let key = self.pages_key(t, pw);
        // Pendant un geste sur la feuille (une note, une barre, un texte,
        // l'air d'une ligne) : seules les feuilles a l'ecran se refont, si
        // le plan des pages ne change pas (Cedric veut un geste fluide ; 4 ms
        // par feuille).
        let live = matches!(
            self.drag,
            Some(Drag::PgPlace { moved: true, .. })
                | Some(Drag::PgBar { moved: true, .. })
                | Some(Drag::PgText { moved: true, .. })
                | Some(Drag::PgSpace { moved: true, .. })
        );
        if pg
            .cache
            .as_ref()
            .is_some_and(|c| c.key == key && (live || !c.partial))
        {
            return;
        }
        let (_, dy, _, dh) = self.desk();
        let seen: Vec<bool> = pg
            .rects
            .iter()
            .map(|r| r.1 < dy + dh && r.1 + r.3 > dy)
            .collect();
        let item = self.pages_item(t);
        let dpi = pw * 25.4 / setup.paper(96.0).w_mm;
        let old = self.pages.as_mut().and_then(|p| p.cache.take());
        let mut cache = None;
        if let (true, Some(old), Some(item)) = (live, old.as_ref(), item.as_ref()) {
            let want = |p: usize| seen.get(p).copied().unwrap_or(false);
            let mut fresh: Vec<(usize, Surface)> = Vec::new();
            let lay = print::render_pages(item, &setup, dpi, text, &want, &mut |p, s| {
                fresh.push((p, s.clone()))
            });
            if lay.plan == old.lay.plan
                && old.surfs.len() == lay.plan.len()
                && (old.lay.w - lay.w).abs() < 0.5
            {
                let mut lay = lay;
                for (p, pgeo) in lay.pages.iter_mut().enumerate() {
                    if !want(p) {
                        *pgeo = old.lay.pages[p].clone();
                    }
                }
                cache = Some((lay, fresh));
            }
        }
        let cache = match (cache, old, item) {
            (Some((lay, fresh)), Some(old), Some(item)) => {
                let mut surfs = old.surfs;
                for (p, s) in fresh {
                    surfs[p] = s;
                }
                Some(Cache {
                    key,
                    surfs,
                    lay,
                    item,
                    partial: true,
                })
            }
            (_, _, item) => item.map(|item| {
                let mut surfs = Vec::new();
                let lay =
                    print::render_with(&item, &setup, dpi, text, &mut |s| surfs.push(s.clone()));
                Cache {
                    key,
                    surfs,
                    lay,
                    item,
                    partial: false,
                }
            }),
        };
        if let Some(pg) = self.pages.as_mut() {
            pg.cache = cache;
            if pg.text_sel.is_some_and(|i| i >= setup.texts.len()) {
                pg.text_sel = None;
            }
        }
    }

    // -----------------------------------------------------------------------
    // Le dessin
    // -----------------------------------------------------------------------

    /// Le bureau et ses feuilles, leurs reperes.
    pub(crate) fn draw_pages(
        &mut self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        th: &Theme,
        bx: &mut Vec<HBox>,
    ) {
        self.pages_render(text);
        // Une feuille au temps des prises : les notes choisies sont les
        // leurs (une case corrigee change la cle d'une note, les fleches de
        // la vue en choisissent une autre).
        let mine: Option<BTreeSet<Key>> = self.pages.as_ref().and_then(|pg| {
            let tr = self.tracks.get(pg.t)?;
            (pg.cache.is_some() && !pg.compact()).then(|| {
                tr.items
                    .iter()
                    .flat_map(|it| it.sel_notes.iter().copied())
                    .collect()
            })
        });
        if let (Some(m), Some(pg)) = (mine, self.pages.as_mut()) {
            pg.chosen = m;
        }
        let (dx, dy, dw, dh) = self.desk();
        let s = |v: f32| th.s(v);
        let desk = th.bg.mix(Color::WHITE, 0.13);
        cv.fill_rect(dx, dy, dw, dh, desk);
        bx.push((dx, dy, dw, dh, Hit::PgDesk));
        let Some(t) = self.pages.as_ref().map(|p| p.t) else {
            return;
        };
        let setup = self.tracks[t].head.page.clone();
        let Some(pg) = self.pages.as_ref() else {
            return;
        };
        let Some(c) = pg.cache.as_ref() else {
            text.draw_in(
                cv,
                Font::new(0, s(13.0) as u16, 400),
                dx,
                dy,
                dw,
                dh,
                "Nothing transcribed on this guitar yet",
                th.text_dim,
                Align::Center,
            );
            return;
        };
        let (pw, ph, cols) = self.sheet(pg, &setup);
        let pad = PAD * self.scale;
        let n = c.surfs.len();
        let rows = n.div_ceil(cols);
        let content_h = pad + rows as f32 * (ph + pad);
        let scroll = pg.scroll.clamp(0.0, (content_h - dh).max(0.0));
        let total_w = cols as f32 * pw + (cols as f32 - 1.0) * pad;
        let x_start = (dx + (dw - total_w) * 0.5).max(dx + pad).round();
        let rects: Vec<(f32, f32, f32, f32)> = (0..n)
            .map(|i| {
                let (col, row) = (i % cols, i / cols);
                (
                    x_start + col as f32 * (pw + pad),
                    (dy + pad + row as f32 * (ph + pad) - scroll).round(),
                    pw,
                    ph,
                )
            })
            .collect();
        cv.push_clip(dx, dy, dw, dh);
        for (i, r) in rects.iter().enumerate() {
            if r.1 > dy + dh || r.1 + r.3 < dy {
                continue;
            }
            cv.fill_rect(r.0 + 3.0, r.1 + 4.0, r.2, r.3, Color::BLACK.with_alpha(90));
            cv.draw_image(&c.surfs[i], r.0, r.1, 1.0);
        }
        // Les reperes se placent sur les feuilles de ce dessin.
        if let Some(pg) = self.pages.as_mut() {
            pg.rects = rects;
            pg.content_h = content_h;
            pg.scroll = scroll;
        }
        self.draw_page_marks(cv, text, th, &setup);
        cv.pop_clip();
    }

    /// La marque d'un saut de page pose a la main qui ouvre la feuille `p`
    /// (a l'ecran) : au pied de la feuille d'avant.
    pub(crate) fn page_mark_rect(&self, p: usize) -> Option<(f32, f32, f32, f32)> {
        let pg = self.pages.as_ref()?;
        let c = pg.cache.as_ref()?;
        if p == 0 || !c.lay.pages.get(p)?.manual {
            return None;
        }
        let r = pg.rects.get(p - 1)?;
        let prev = c.lay.pages.get(p - 1)?;
        let s = self.scale;
        let yb = prev
            .systems
            .last()
            .map_or(r.3 * 0.5, |sg| sg.bot + 26.0 * s);
        let w = 92.0 * s;
        Some((r.0 + r.2 - w - 20.0 * s, r.1 + yb - 10.0 * s, w, 20.0 * s))
    }

    /// La marque d'une ligne qui s'ouvre sur une coupe posee a la main : dans
    /// sa marge, a gauche.
    pub(crate) fn break_mark_rect(&self, p: usize, k: usize) -> Option<(f32, f32, f32, f32)> {
        let pg = self.pages.as_ref()?;
        let sg = pg.sys(p, k)?;
        if !sg.manual || (p == 0 && k == 0) {
            return None;
        }
        let r = pg.rects.get(p)?;
        let s = self.scale;
        let x = (r.0 + sg.x0 - 24.0 * s).max(r.0 + 2.0);
        Some((
            x,
            r.1 + (sg.top + sg.bot) * 0.5 - 9.0 * s,
            18.0 * s,
            18.0 * s,
        ))
    }

    /// La poignee d'air d'une ligne : dans la marge, au-dessus de sa gauche.
    pub(crate) fn space_rect(&self, p: usize, k: usize) -> Option<(f32, f32, f32, f32)> {
        let pg = self.pages.as_ref()?;
        let sg = pg.sys(p, k)?;
        let r = pg.rects.get(p)?;
        let s = self.scale;
        let x = (r.0 + sg.x0 - 24.0 * s).max(r.0 + 2.0);
        Some((x, r.1 + sg.top - 26.0 * s, 18.0 * s, 14.0 * s))
    }

    /// La poignee au bout d'une ligne (sa cible est plus large que son
    /// dessin).
    pub(crate) fn grip_rect(&self, p: usize, k: usize) -> Option<(f32, f32, f32, f32)> {
        let pg = self.pages.as_ref()?;
        let sg = pg.sys(p, k)?;
        let r = pg.rects.get(p)?;
        let s = self.scale;
        Some((r.0 + sg.x1 + 1.0, r.1 + sg.top, 15.0 * s, sg.bot - sg.top))
    }

    /// La ligne que la souris vise (pour ses poignees).
    fn hover_line(&self) -> Option<(usize, usize)> {
        let pg = self.pages.as_ref()?;
        match pg.hover {
            PHit::Bar { p, k, .. }
            | PHit::Grip { p, k }
            | PHit::Space { p, k }
            | PHit::BreakMark { p, k }
            | PHit::Line { p, k, .. } => Some((p, k)),
            _ => None,
        }
    }

    /// Les reperes : les notes choisies, les coupes posees a la main, les
    /// poignees de la ligne survolee, le lasso, le geste en cours.
    fn draw_page_marks(
        &self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        th: &Theme,
        setup: &PageSetup,
    ) {
        let Some(pg) = self.pages.as_ref() else {
            return;
        };
        let Some(c) = pg.cache.as_ref() else {
            return;
        };
        let rects = &pg.rects;
        let s = |v: f32| th.s(v);
        let acc = th.accent;
        let chip = |cv: &mut Canvas<'_>,
                    text: &mut TextCache,
                    r: (f32, f32, f32, f32),
                    label: &str,
                    on: bool| {
            let f = Font::new(0, s(11.0) as u16, 600);
            cv.fill_round_rect(r.0, r.1, r.2, r.3, s(3.0), if on { acc } else { th.panel });
            cv.stroke_rect(r.0 + 0.5, r.1 + 0.5, r.2 - 1.0, r.3 - 1.0, 1.0, acc);
            text.draw_in(
                cv,
                f,
                r.0,
                r.1,
                r.2,
                r.3,
                label,
                if on { th.bg } else { th.text },
                Align::Center,
            );
        };
        // Les notes choisies : un voile de l'accent.
        if !pg.chosen.is_empty() {
            for (p, pgeo) in c.lay.pages.iter().enumerate() {
                let Some(r) = rects.get(p) else { continue };
                for (b, key) in &pgeo.notes {
                    if pg.chosen.contains(key) {
                        let (x, y) = (r.0 + b.0 - 1.5, r.1 + b.1 - 1.5);
                        cv.fill_round_rect(x, y, b.2 + 3.0, b.3 + 3.0, 2.0, acc.with_alpha(70));
                        cv.stroke_rect(x, y, b.2 + 3.0, b.3 + 3.0, 1.0, acc);
                    }
                }
            }
        }
        // Les textes : celui survole, celui choisi.
        for (p, pgeo) in c.lay.pages.iter().enumerate() {
            let Some(r) = rects.get(p) else { continue };
            for &(b, i) in &pgeo.texts {
                let hov = pg.hover == PHit::Text { i };
                let sel = pg.text_sel == Some(i);
                if hov || sel {
                    cv.stroke_rect(
                        r.0 + b.0 - 2.0,
                        r.1 + b.1 - 2.0,
                        b.2 + 4.0,
                        b.3 + 4.0,
                        if sel { 2.0 } else { 1.0 },
                        acc,
                    );
                }
            }
        }
        // Les lignes qui s'ouvrent sur une coupe posee a la main : un
        // retour a la ligne dans leur marge (un clic le retire).
        for (p, k) in pg.order() {
            let Some(b) = self.break_mark_rect(p, k) else {
                continue;
            };
            let on = pg.hover == PHit::BreakMark { p, k };
            cv.fill_round_rect(
                b.0,
                b.1,
                b.2,
                b.3,
                s(3.0),
                if on { acc } else { acc.with_alpha(150) },
            );
            text.draw_in(
                cv,
                Font::new(0, s(12.0) as u16, 700),
                b.0,
                b.1,
                b.2,
                b.3,
                if on { "\u{00d7}" } else { "\u{21b5}" },
                th.bg,
                Align::Center,
            );
        }
        // Les sauts de page poses a la main : un pointille au pied de la
        // feuille d'avant.
        for p in 1..c.lay.pages.len() {
            let Some(b) = self.page_mark_rect(p) else {
                continue;
            };
            let Some(r) = rects.get(p - 1) else { continue };
            dash_h(
                cv,
                r.0 + s(20.0),
                b.0 - s(6.0),
                b.1 + b.3 * 0.5 - 1.0,
                2.0,
                acc,
            );
            let on = pg.hover == PHit::PageMark { p };
            chip(
                cv,
                text,
                b,
                if on { "\u{00d7}  Page" } else { "Page break" },
                on,
            );
        }
        // Les poignees de la ligne survolee : l'air au-dessus, le bout.
        let drag_line = match self.drag {
            Some(Drag::PgSpace { p, k, .. }) | Some(Drag::PgGrip { p, k, .. }) => Some((p, k)),
            _ => None,
        };
        if let Some((p, k)) = drag_line.or(self.hover_line()) {
            if let (Some(sg), Some(r)) = (pg.sys(p, k), rects.get(p)) {
                if let Some(b) = self.space_rect(p, k) {
                    let on = matches!(pg.hover, PHit::Space { p: a, k: b } if (a, b) == (p, k))
                        || matches!(self.drag, Some(Drag::PgSpace { .. }));
                    let col = if on { acc } else { acc.with_alpha(110) };
                    // Deux fleches, haut et bas.
                    let (cx, cy) = (b.0 + b.2 * 0.5, b.1 + b.3 * 0.5);
                    cv.fill_rect(cx - s(5.0), cy - 1.0, s(10.0), 2.0, col);
                    text.draw_in(
                        cv,
                        Font::new(0, s(10.0) as u16, 700),
                        b.0,
                        b.1 - s(4.0),
                        b.2,
                        b.3 + s(8.0),
                        "\u{2195}",
                        col,
                        Align::Center,
                    );
                    let mm = setup.space_of(sg.key);
                    if on && mm != 0.0 {
                        let f = Font::new(0, s(10.5) as u16, 600);
                        let lab = format!("{mm:+.1} mm");
                        let w = text.measure(f, &lab).ceil() + s(10.0);
                        let cr = (b.0 + b.2 + s(4.0), b.1 - s(2.0), w, s(18.0));
                        cv.fill_round_rect(cr.0, cr.1, cr.2, cr.3, s(3.0), th.panel);
                        text.draw_in(cv, f, cr.0, cr.1, cr.2, cr.3, &lab, th.text, Align::Center);
                    }
                }
                let dx = match self.drag {
                    Some(Drag::PgGrip { dx, .. }) => dx,
                    _ => 0.0,
                };
                let on = matches!(pg.hover, PHit::Grip { p: a, k: b } if (a, b) == (p, k))
                    || matches!(self.drag, Some(Drag::PgGrip { .. }));
                cv.fill_round_rect(
                    r.0 + sg.x1 + s(3.0) + dx,
                    r.1 + sg.top,
                    s(6.0),
                    sg.bot - sg.top,
                    s(2.0),
                    if on { acc } else { acc.with_alpha(110) },
                );
            }
        }
        // Une barre visee ou tiree.
        let bar = match (self.drag, pg.hover) {
            (Some(Drag::PgBar { p, k, m, .. }), _) => Some((p, k, m)),
            (None, PHit::Bar { p, k, m }) => Some((p, k, m)),
            _ => None,
        };
        if let Some((p, k, m)) = bar {
            if let (Some(sg), Some(r)) = (pg.sys(p, k), rects.get(p)) {
                if let Some(&bx) = sg.bars.get((m - sg.m0) as usize) {
                    cv.fill_rect(
                        r.0 + bx - 1.5,
                        r.1 + sg.top - s(4.0),
                        3.0,
                        sg.bot - sg.top + s(8.0),
                        acc,
                    );
                }
            }
        }
        // Le lasso.
        if let Some((x0, y0, x1, y1)) = pg.lasso {
            let (x, y) = (x0.min(x1), y0.min(y1));
            let (w, h) = ((x1 - x0).abs(), (y1 - y0).abs());
            cv.fill_rect(x, y, w, h, acc.with_alpha(40));
            cv.stroke_rect(x + 0.5, y + 0.5, w, h, 1.0, acc);
        }
        // En jeu libre, une coupe visee dans le menu se voit : rien ici.
        let _ = dash_v;
    }

    /// Le curseur d'edition (et pendant la lecture, la tete) sur la feuille :
    /// un trait par-dessus la scene.
    pub(crate) fn pages_strokes(&self, th: &Theme) -> Vec<cp_gfx::layers::Stroke> {
        let mut out = Vec::new();
        let Some(pg) = self.pages.as_ref() else {
            return out;
        };
        let Some(c) = &pg.cache else {
            return out;
        };
        // Une partition dont les reprises sont ecrites une fois n'a plus le
        // temps du projet.
        if !c.item.repeats.is_empty() {
            return out;
        }
        let (dx, dy, dw, dh) = self.desk();
        let mut line = |q: f64, col: Color, w: i32| {
            for (p, pgeo) in c.lay.pages.iter().enumerate() {
                let Some(r) = pg.rects.get(p) else { continue };
                for sg in &pgeo.systems {
                    if let Some(x) = sg.x_of(q) {
                        let (x, y0, y1) = (r.0 + x, r.1 + sg.top - 8.0, r.1 + sg.bot + 8.0);
                        let y0 = y0.max(dy);
                        let y1 = y1.min(dy + dh);
                        if x >= dx && x < dx + dw && y1 > y0 {
                            out.push(cp_gfx::layers::Stroke {
                                r: cp_gfx::IRect::new(
                                    x.round() as i32,
                                    y0 as i32,
                                    w,
                                    (y1 - y0) as i32,
                                ),
                                c: col,
                            });
                        }
                        return;
                    }
                }
            }
        };
        if let Some(q) = self.edit_cursor {
            line(q, th.edit_cursor, 1);
        }
        if let (true, Some(q)) = (self.playing, self.playhead) {
            line(q, th.playhead, 2);
        }
        out
    }

    /// Pendant la lecture, la feuille suit la tete de lecture. Vrai si elle
    /// a bouge.
    pub(crate) fn pages_follow(&mut self) -> bool {
        let (Some(q), true) = (self.playhead, self.playing) else {
            return false;
        };
        let (_, dy, _, dh) = self.desk();
        let Some(pg) = self.pages.as_mut() else {
            return false;
        };
        let Some(c) = &pg.cache else {
            return false;
        };
        if !c.item.repeats.is_empty() {
            return false;
        }
        for (p, pgeo) in c.lay.pages.iter().enumerate() {
            let Some(r) = pg.rects.get(p) else { continue };
            for sg in &pgeo.systems {
                if sg.x_of(q).is_some() {
                    let (top, bot) = (r.1 + sg.top, r.1 + sg.bot);
                    if top < dy || bot > dy + dh {
                        pg.scroll = (pg.scroll + top - dy - dh * 0.25).max(0.0);
                        return true;
                    }
                    return false;
                }
            }
        }
        false
    }

    // -----------------------------------------------------------------------
    // Ce que la souris vise
    // -----------------------------------------------------------------------

    pub(crate) fn pages_hit(&self, x: f32, y: f32) -> PHit {
        let Some(pg) = self.pages.as_ref() else {
            return PHit::None;
        };
        let Some(c) = &pg.cache else {
            return PHit::None;
        };
        let sc = self.scale;
        let near = NEAR * sc;
        for p in 1..c.lay.pages.len() {
            if self.page_mark_rect(p).is_some_and(|b| inside(b, x, y)) {
                return PHit::PageMark { p };
            }
        }
        for (p, r) in pg.rects.iter().enumerate() {
            if x < r.0 || x > r.0 + r.2 + 30.0 * sc || y < r.1 || y > r.1 + r.3 {
                continue;
            }
            let (lx, ly) = (x - r.0, y - r.1);
            let Some(pgeo) = c.lay.pages.get(p) else {
                continue;
            };
            for &(b, i) in pgeo.texts.iter().rev() {
                if inside((b.0 - 2.0, b.1 - 2.0, b.2 + 4.0, b.3 + 4.0), lx, ly) {
                    return PHit::Text { i };
                }
            }
            for (k, sg) in pgeo.systems.iter().enumerate() {
                if self.break_mark_rect(p, k).is_some_and(|b| inside(b, x, y)) {
                    return PHit::BreakMark { p, k };
                }
                if self.space_rect(p, k).is_some_and(|b| inside(b, x, y)) {
                    return PHit::Space { p, k };
                }
                if self.grip_rect(p, k).is_some_and(|b| inside(b, x, y)) {
                    return PHit::Grip { p, k };
                }
                if ly < sg.top - near || ly > sg.bot + near {
                    continue;
                }
                for j in 1..sg.bars.len().saturating_sub(1) {
                    if (lx - sg.bars[j]).abs() <= near {
                        return PHit::Bar {
                            p,
                            k,
                            m: sg.m0 + j as i64,
                        };
                    }
                }
            }
            for (b, key) in &pgeo.notes {
                if inside(*b, lx, ly) {
                    return PHit::Note { p, key: *key };
                }
            }
            for (k, sg) in pgeo.systems.iter().enumerate() {
                let band = 14.0 * sc;
                if ly >= sg.top - band && ly <= sg.bot + band && lx >= sg.x0 && lx <= sg.x1 {
                    return PHit::Line {
                        p,
                        k,
                        q: sg.q_at(lx),
                    };
                }
            }
        }
        PHit::None
    }

    /// Ou la souris est sur une ligne : (feuille, rang, x et y sur la feuille).
    /// Hors d'une ligne : la plus proche de la feuille.
    fn pages_at(&self, x: f32, y: f32) -> Option<(usize, usize, f32, f32)> {
        let pg = self.pages.as_ref()?;
        let c = pg.cache.as_ref()?;
        let (p, r) = pg
            .rects
            .iter()
            .enumerate()
            .find(|(_, r)| x >= r.0 && x <= r.0 + r.2 + 30.0 && y >= r.1 && y <= r.1 + r.3)?;
        let (lx, ly) = (x - r.0, y - r.1);
        let k = c
            .lay
            .pages
            .get(p)?
            .systems
            .iter()
            .enumerate()
            .map(|(k, sg)| {
                let d = if ly < sg.top {
                    sg.top - ly
                } else if ly > sg.bot {
                    ly - sg.bot
                } else {
                    0.0
                };
                (k, d)
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))?
            .0;
        Some((p, k, lx, ly))
    }

    // -----------------------------------------------------------------------
    // L'echelle, les colonnes, les notes choisies
    // -----------------------------------------------------------------------

    /// L'echelle des feuilles a l'ecran : (pixels par millimetre, pixels par
    /// unite des portees).
    pub(crate) fn pages_px(&self) -> Option<(f32, f32)> {
        let pg = self.pages.as_ref()?;
        let c = pg.cache.as_ref()?;
        let paper = self.tracks.get(pg.t)?.head.page.paper(96.0);
        let pxmm = c.lay.w / paper.w_mm;
        Some((pxmm, pxmm * 25.4 / 96.0 * paper.k))
    }

    /// Toutes les colonnes des feuilles, dans l'ordre : (feuille, rang,
    /// colonne, instant).
    fn pages_cols(&self) -> Vec<(usize, usize, usize, f64)> {
        let Some(c) = self.pages.as_ref().and_then(|p| p.cache.as_ref()) else {
            return Vec::new();
        };
        let mut v = Vec::new();
        for (p, pgeo) in c.lay.pages.iter().enumerate() {
            for (k, sg) in pgeo.systems.iter().enumerate() {
                for (j, col) in sg.cols.iter().enumerate() {
                    v.push((p, k, j, col.0));
                }
            }
        }
        v
    }

    /// La colonne d'une note de la feuille : la plus proche de son debut.
    fn col_of(cols: &[(usize, usize, usize, f64)], key: Key) -> Option<(usize, usize, usize)> {
        let q = key.0 as f64 / 960.0;
        let i = cols.partition_point(|c| c.3 <= q + 1e-6);
        let a = i.checked_sub(1).map(|i| (i, (q - cols[i].3).abs()));
        let b = cols.get(i).map(|c| (i, (c.3 - q).abs()));
        let best = match (a, b) {
            (Some(a), Some(b)) => {
                if b.1 < a.1 {
                    b
                } else {
                    a
                }
            }
            (Some(a), None) => a,
            (None, Some(b)) => b,
            (None, None) => return None,
        };
        let c = cols[best.0];
        Some((c.0, c.1, c.2))
    }

    /// Les colonnes des notes choisies.
    pub(crate) fn chosen_cols(&self) -> BTreeSet<(usize, usize, usize)> {
        let Some(pg) = self.pages.as_ref() else {
            return BTreeSet::new();
        };
        let cols = self.pages_cols();
        pg.chosen
            .iter()
            .filter_map(|&key| Self::col_of(&cols, key))
            .collect()
    }

    /// Les zones qui portent des colonnes choisies (une mesure, ou en jeu
    /// libre une ligne), chacune avec toutes ses colonnes.
    fn units(&self, chosen: &BTreeSet<(usize, usize, usize)>) -> Vec<Unit> {
        let Some(pg) = self.pages.as_ref() else {
            return Vec::new();
        };
        let mut seen: BTreeSet<(usize, usize, usize)> = BTreeSet::new();
        let mut out = Vec::new();
        for &(p, k, j) in chosen {
            let Some(sg) = pg.sys(p, k) else { continue };
            let Some(&(q, _)) = sg.cols.get(j) else {
                continue;
            };
            let Some((a, a0, a1)) = sg.area_of(q) else {
                continue;
            };
            if !seen.insert((p, k, a)) {
                continue;
            }
            let cols = sg
                .cols
                .iter()
                .enumerate()
                .filter(|(_, c)| sg.area_of(c.0).is_some_and(|x| x.0 == a))
                .map(|(jj, c)| (c.0, c.1, chosen.contains(&(p, k, jj))))
                .collect();
            out.push(Unit { a0, a1, cols });
        }
        out
    }

    /// Les notes choisies sur la feuille passent aux prises (les touches de
    /// la vue les corrigent) quand la feuille a leur temps.
    fn pages_sync_chosen(&mut self) {
        let Some(pg) = self.pages.as_ref() else {
            return;
        };
        self.dirty = true;
        if pg.compact() {
            return;
        }
        let (t, keys) = (pg.t, pg.chosen.clone());
        self.clear_chosen();
        if let Some(tr) = self.tracks.get_mut(t) {
            for it in &mut tr.items {
                let mine: Vec<Key> = it
                    .doc
                    .iter()
                    .map(|n| n.key())
                    .filter(|k| keys.contains(k))
                    .collect();
                it.sel_notes.extend(mine);
            }
        }
        self.dirty = true;
    }

    /// Choisit des notes de la feuille selon `pick`.
    fn pages_pick(&mut self, keys: &[Key], pick: Pick) {
        let Some(pg) = self.pages.as_mut() else {
            return;
        };
        match pick {
            Pick::Replace => pg.chosen = keys.iter().copied().collect(),
            Pick::Add => pg.chosen.extend(keys.iter().copied()),
            Pick::Toggle => {
                for k in keys {
                    if !pg.chosen.remove(k) {
                        pg.chosen.insert(*k);
                    }
                }
            }
        }
        self.pages_sync_chosen();
    }

    /// Ce que l'on choisit sur la feuille : rien (Echap, un clic ailleurs).
    fn pages_unpick(&mut self) {
        if let Some(pg) = self.pages.as_mut() {
            pg.chosen.clear();
            pg.text_sel = None;
        }
        self.pages_sync_chosen();
    }

    /// Les notes de la feuille choisies (leurs cles).
    pub fn pages_chosen(&self) -> BTreeSet<Key> {
        self.pages
            .as_ref()
            .map_or(BTreeSet::new(), |p| p.chosen.clone())
    }

    // -----------------------------------------------------------------------
    // Le reglage qui change
    // -----------------------------------------------------------------------

    /// Le reglage de la guitare change pendant un geste : le retenir (sans
    /// pas d'annulation : il viendra a la fin du geste).
    fn page_changed(&mut self, t: usize, f: impl FnOnce(&mut PageSetup)) -> Option<Act> {
        let tr = self.tracks.get_mut(t)?;
        let before = tr.head.page.clone();
        f(&mut tr.head.page);
        if tr.head.page == before {
            return None;
        }
        self.dirty = true;
        Some(Act::PageSetup { t })
    }

    /// Le reglage change d'un coup (un clic, un menu, une touche) : le
    /// retenir, un pas d'annulation.
    fn page_done(&mut self, t: usize, f: impl FnOnce(&mut PageSetup)) -> Option<Act> {
        self.page_changed(t, f).map(|_| Act::PageDone { t })
    }

    /// Un geste commence : le reglage d'avant lui.
    fn pages_begin(&mut self) {
        let Some(t) = self.pages.as_ref().map(|p| p.t) else {
            return;
        };
        let s = self.tracks.get(t).map(|x| x.head.page.clone());
        if let Some(pg) = self.pages.as_mut() {
            pg.before = s;
        }
    }

    /// Le geste finit : un pas d'annulation s'il a change le reglage.
    fn pages_end(&mut self, t: usize) -> Option<Act> {
        let before = self.pages.as_mut()?.before.take()?;
        (self.tracks.get(t)?.head.page != before).then_some(Act::PageDone { t })
    }

    // -----------------------------------------------------------------------
    // Les gestes
    // -----------------------------------------------------------------------

    /// Un evenement sur le bureau (les feuilles) ; `None` : pas pour lui.
    pub(crate) fn pages_event(&mut self, ev: &Ev) -> Option<Option<Act>> {
        let t = self.pages.as_ref()?.t;
        match *ev {
            Ev::Move { x, y, mods } => {
                match self.drag {
                    Some(Drag::PgSlider(k)) => {
                        return Some(self.pages_slider(k, x, mods.shift));
                    }
                    Some(Drag::PgGrip { x0, .. }) => {
                        if let Some(Drag::PgGrip { dx, .. }) = self.drag.as_mut() {
                            *dx = x - x0;
                        }
                        self.dirty = true;
                        return Some(None);
                    }
                    Some(Drag::PgHand { y0, s0 }) => {
                        if let Some(pg) = self.pages.as_mut() {
                            pg.scroll = (s0 - (y - y0)).max(0.0);
                        }
                        self.dirty = true;
                        return Some(None);
                    }
                    Some(Drag::PgPlace { x0, moved, solo }) => {
                        let moved = moved || (x - x0).abs() >= MOVE_PX;
                        self.drag = Some(Drag::PgPlace { x0, moved, solo });
                        if !moved {
                            return Some(None);
                        }
                        let plan = self.pages.as_ref()?.place.clone()?;
                        return Some(self.pages_place_apply(t, &plan, x - x0, false));
                    }
                    Some(Drag::PgBar { .. }) => return Some(self.pages_bar_move(t, x)),
                    Some(Drag::PgSpace {
                        p,
                        k,
                        key,
                        y0,
                        v0,
                        pxmm,
                        moved,
                    }) => {
                        let moved = moved || (y - y0).abs() >= MOVE_PX;
                        self.drag = Some(Drag::PgSpace {
                            p,
                            k,
                            key,
                            y0,
                            v0,
                            pxmm,
                            moved,
                        });
                        if !moved {
                            return Some(None);
                        }
                        let mm = v0 + (y - y0) / pxmm.max(1e-3);
                        return Some(self.page_changed(t, |s| s.set_space(key, mm)));
                    }
                    Some(Drag::PgText {
                        i,
                        x0,
                        y0,
                        dx0,
                        dy0,
                        k,
                        moved,
                    }) => {
                        let moved = moved || (x - x0).abs().max((y - y0).abs()) >= MOVE_PX;
                        self.drag = Some(Drag::PgText {
                            i,
                            x0,
                            y0,
                            dx0,
                            dy0,
                            k,
                            moved,
                        });
                        if !moved {
                            return Some(None);
                        }
                        let (dx, dy) = (dx0 + (x - x0) / k, dy0 + (y - y0) / k);
                        return Some(self.page_changed(t, |s| {
                            if let Some(tx) = s.texts.get_mut(i) {
                                tx.dx = (dx * 2.0).round() / 2.0;
                                tx.dy = (dy * 2.0).round() / 2.0;
                            }
                        }));
                    }
                    Some(Drag::PgLasso { x0, y0, moved, .. }) => {
                        let moved = moved || (x - x0).abs().max((y - y0).abs()) >= MOVE_PX;
                        self.drag = Some(Drag::PgLasso {
                            x0,
                            y0,
                            x1: x,
                            y1: y,
                            moved,
                        });
                        if moved {
                            self.pages_lasso((x0, y0, x, y), Pick::of(mods));
                        }
                        return Some(None);
                    }
                    Some(_) => return None,
                    None => {}
                }
                let h = if self.hit(x, y) == Hit::PgDesk {
                    self.pages_hit(x, y)
                } else {
                    PHit::None
                };
                if let Some(pg) = self.pages.as_mut() {
                    if pg.hover != h {
                        pg.hover = h;
                        self.dirty = true;
                    }
                }
                None
            }
            Ev::Leave => {
                if let Some(pg) = self.pages.as_mut() {
                    if pg.hover != PHit::None {
                        pg.hover = PHit::None;
                        self.dirty = true;
                    }
                }
                None
            }
            Ev::Wheel { x, y, dy, mods, .. } => {
                if self.hit(x, y) != Hit::PgDesk {
                    return None;
                }
                let pg = self.pages.as_mut()?;
                // Une feuille n'a qu'un zoom : Maj et Ctrl le font tous deux.
                if mods.ctrl || mods.shift {
                    let (pw, _, _) = {
                        let setup = self.tracks.get(t)?.head.page.clone();
                        let pg = self.pages.as_ref()?;
                        self.sheet(pg, &setup)
                    };
                    let pg = self.pages.as_mut()?;
                    pg.zoom = (pw / self.scale * 1.12f32.powf(dy)).clamp(200.0, 2400.0);
                    pg.fit = Fit::Zoom;
                } else {
                    pg.scroll = (pg.scroll - dy * 90.0 * self.scale).max(0.0);
                }
                self.dirty = true;
                Some(None)
            }
            Ev::Down { x, y, b, dbl, mods } => {
                let h = self.hit(x, y);
                if b == Button::Left {
                    match h {
                        Hit::PgSeg { .. }
                        | Hit::PgCheck(_)
                        | Hit::PgSlider(_)
                        | Hit::PgAuto
                        | Hit::PgText(_) => {
                            return Some(self.pages_panel_down(h, x, y, dbl, mods));
                        }
                        Hit::PgGuitar | Hit::PgZoom(_) | Hit::PgFit(_) | Hit::PgExport(_) => {
                            return Some(self.pages_bar_down(h));
                        }
                        Hit::ViewTracks => {
                            self.set_pages(None);
                            return Some(None);
                        }
                        _ => {}
                    }
                }
                if h != Hit::PgDesk {
                    return None;
                }
                match b {
                    Button::Middle => {
                        let s0 = self.pages.as_ref()?.scroll;
                        self.drag = Some(Drag::PgHand { y0: y, s0 });
                        Some(None)
                    }
                    Button::Right => {
                        // Le lasso ; sans bouger : le menu de la mise en page.
                        let base = self.pages.as_ref()?.chosen.clone();
                        if let Some(pg) = self.pages.as_mut() {
                            pg.lasso_base = base;
                        }
                        self.drag = Some(Drag::PgLasso {
                            x0: x,
                            y0: y,
                            x1: x,
                            y1: y,
                            moved: false,
                        });
                        Some(None)
                    }
                    Button::Left => {
                        let h = self.pages_hit(x, y);
                        Some(self.pages_click(t, h, x, y, dbl, mods))
                    }
                }
            }
            Ev::Up { x, y, .. } => {
                let d = self.drag?;
                let act = match d {
                    Drag::PgSlider(_) => self.pages_end(t),
                    Drag::PgGrip { p, k, x0, .. } => {
                        self.drag = None;
                        self.pages_grip(t, p, k, x0, x)
                    }
                    Drag::PgHand { .. } => None,
                    Drag::PgPlace { moved, solo, .. } => {
                        if let Some(pg) = self.pages.as_mut() {
                            pg.place = None;
                        }
                        if moved {
                            self.pages_end(t)
                        } else {
                            // Un clic sur une note deja choisie parmi d'autres :
                            // elle seule.
                            if let Some(key) = solo {
                                self.pages_pick(&[key], Pick::Replace);
                            }
                            if let Some(pg) = self.pages.as_mut() {
                                pg.before = None;
                            }
                            None
                        }
                    }
                    Drag::PgBar { moved, q, .. } => {
                        if moved {
                            self.pages_end(t)
                        } else {
                            if let Some(pg) = self.pages.as_mut() {
                                pg.before = None;
                            }
                            self.pages_unpick();
                            self.pages_seek(q)
                        }
                    }
                    Drag::PgSpace { .. } | Drag::PgText { .. } => self.pages_end(t),
                    Drag::PgLasso { x0, y0, moved, .. } => {
                        if let Some(pg) = self.pages.as_mut() {
                            pg.lasso = None;
                            pg.lasso_base.clear();
                        }
                        if moved {
                            None
                        } else {
                            let _ = (x, y);
                            self.pages_spot(x0, y0).map(|spot| Act::PageMenu {
                                t,
                                x: x0,
                                y: y0,
                                spot,
                            })
                        }
                    }
                    _ => return None,
                };
                self.drag = None;
                self.dirty = true;
                Some(act)
            }
            Ev::Key { vk: k, mods, .. } => self.pages_keydown(t, k, mods),
            _ => None,
        }
    }

    /// La lecture depuis la souris (la touche d'ecoute de Cedric) : l'instant
    /// de la ligne sous elle, la guitare des feuilles.
    pub(crate) fn pages_play_target(&self, x: f32, y: f32) -> Option<(f64, Option<usize>)> {
        let pg = self.pages.as_ref()?;
        if pg.compact() || self.hit(x, y) != Hit::PgDesk {
            return None;
        }
        let (p, k, lx, _) = self.pages_at(x, y)?;
        let sg = pg.sys(p, k)?;
        Some((sg.q_at(lx.clamp(sg.x0, sg.x1)), Some(pg.t)))
    }

    /// La tete de lecture a l'instant `q` de la feuille (si la feuille a le
    /// temps du projet).
    fn pages_seek(&self, q: f64) -> Option<Act> {
        let pg = self.pages.as_ref()?;
        (!pg.compact()).then_some(Act::Seek(q))
    }

    fn pages_click(
        &mut self,
        t: usize,
        h: PHit,
        x: f32,
        y: f32,
        dbl: bool,
        mods: Mods,
    ) -> Option<Act> {
        match h {
            // Alt + clic efface, avant le double-clic (deux de suite) : la
            // note seule, le texte ; un reglage revient a celui du moteur.
            PHit::Note { key, .. } if mods.alt => {
                if self.pages.as_ref()?.compact() {
                    return None;
                }
                self.pages_pick(&[key], Pick::Replace);
                self.delete_chosen()
            }
            PHit::Text { i } if mods.alt => self.pages_drop_text(t, i),
            PHit::Bar { m, .. } if dbl || mods.alt => self.page_done(t, |s| {
                s.set_width(m - 1, 1.0);
                s.set_width(m, 1.0);
            }),
            PHit::Space { p, k } if dbl || mods.alt => {
                let key = self.pages.as_ref()?.sys(p, k)?.key;
                self.page_done(t, |s| s.set_space(key, 0.0))
            }
            PHit::Note { key, .. } if dbl => {
                // Retour aux pistes, la note choisie.
                let found = self
                    .tracks
                    .get(t)?
                    .items
                    .iter()
                    .enumerate()
                    .find_map(|(i, it)| it.doc.iter().position(|n| n.key() == key).map(|n| (i, n)));
                self.set_pages(None);
                let (i, n) = found?;
                self.select(Some(Sel {
                    t,
                    i: Some(i),
                    n: Some(n),
                }));
                self.choose(t, i, n, Pick::Replace);
                self.focus_note(t, i, Some(n));
                None
            }
            PHit::Text { i } if dbl => {
                let spot = self.pages_spot(x, y)?;
                Some(Act::PageLabel {
                    t,
                    i: Some(i),
                    spot,
                    x,
                    y,
                })
            }
            PHit::Note { key, .. } => {
                let pg = self.pages.as_ref()?;
                let was = pg.chosen.contains(&key);
                let many = pg.chosen.len() > 1;
                if let Some(pg) = self.pages.as_mut() {
                    pg.text_sel = None;
                }
                if mods.ctrl {
                    self.pages_pick(&[key], Pick::Toggle);
                    return None;
                }
                if mods.shift {
                    self.pages_pick(&[key], Pick::Add);
                } else if !was {
                    self.pages_pick(&[key], Pick::Replace);
                }
                // Glisser : les notes choisies se placent le long de leur
                // ligne.
                let plan = self.pages_place_plan();
                if let Some(pg) = self.pages.as_mut() {
                    pg.place = plan;
                }
                self.pages_begin();
                self.drag = Some(Drag::PgPlace {
                    x0: x,
                    moved: false,
                    solo: (was && many && !mods.shift).then_some(key),
                });
                None
            }
            PHit::Bar { p, k, m } => {
                let pg = self.pages.as_ref()?;
                let sg = pg.sys(p, k)?;
                let j = (m - sg.m0) as usize;
                let (wa, wb) = (
                    sg.bars[j] - sg.bars.get(j.wrapping_sub(1)).copied()?,
                    sg.bars.get(j + 1).copied()? - sg.bars[j],
                );
                let q = sg.bar_q.get(j).copied().unwrap_or(0.0);
                let setup = &self.tracks.get(t)?.head.page;
                let (ua, ub) = (setup.width_of(m - 1), setup.width_of(m));
                self.pages_begin();
                self.drag = Some(Drag::PgBar {
                    p,
                    k,
                    m,
                    x0: x,
                    wa,
                    wb,
                    ua,
                    ub,
                    q,
                    moved: false,
                });
                None
            }
            PHit::Grip { p, k } => {
                self.pages_begin();
                self.drag = Some(Drag::PgGrip {
                    p,
                    k,
                    x0: x,
                    dx: 0.0,
                });
                None
            }
            PHit::Space { p, k } => {
                let key = self.pages.as_ref()?.sys(p, k)?.key;
                let v0 = self.tracks.get(t)?.head.page.space_of(key);
                let (pxmm, _) = self.pages_px()?;
                self.pages_begin();
                self.drag = Some(Drag::PgSpace {
                    p,
                    k,
                    key,
                    y0: y,
                    v0,
                    pxmm,
                    moved: false,
                });
                None
            }
            PHit::Text { i } => {
                let tx = self.tracks.get(t)?.head.page.texts.get(i)?.clone();
                let (_, k) = self.pages_px()?;
                if let Some(pg) = self.pages.as_mut() {
                    pg.text_sel = Some(i);
                    pg.chosen.clear();
                }
                self.pages_sync_chosen();
                self.pages_begin();
                self.drag = Some(Drag::PgText {
                    i,
                    x0: x,
                    y0: y,
                    dx0: tx.dx,
                    dy0: tx.dy,
                    k,
                    moved: false,
                });
                None
            }
            PHit::BreakMark { p, k } => {
                let pg = self.pages.as_ref()?;
                let sg = pg.sys(p, k)?.clone();
                let free = pg.cache.as_ref().is_some_and(|c| c.lay.free);
                self.page_done(t, |s| {
                    if free {
                        if let Some(&(q, _)) = sg.cols.first() {
                            s.unbreak_free(q);
                            // Ce qui remonte reprend la place du moteur.
                            let prev = s
                                .free_breaks
                                .iter()
                                .copied()
                                .rfind(|&x| x < q - 0.6 / 960.0)
                                .unwrap_or(f64::NEG_INFINITY);
                            s.clear_places(prev, q);
                            free_reflow(s, q);
                        }
                    } else {
                        s.unbreak(sg.m0);
                    }
                })
            }
            PHit::PageMark { p } => {
                let pg = self.pages.as_ref()?;
                let sg = pg.sys(p, 0)?.clone();
                let free = pg.cache.as_ref().is_some_and(|c| c.lay.free);
                self.page_done(t, |s| {
                    if free {
                        if let Some(&(q, _)) = sg.cols.first() {
                            s.free_page_breaks.retain(|&x| !near_q(x, q));
                        }
                    } else {
                        s.page_breaks.remove(&sg.m0);
                    }
                })
            }
            PHit::Line { q, .. } => {
                if !mods.ctrl && !mods.shift {
                    self.pages_unpick();
                }
                self.pages_seek(q)
            }
            PHit::None => {
                self.pages_unpick();
                None
            }
        }
    }

    /// Le lasso `r` (a l'ecran) : les notes qu'il touche, choisies selon
    /// `pick` depuis le choix d'avant lui.
    fn pages_lasso(&mut self, r: (f32, f32, f32, f32), pick: Pick) {
        let (x0, y0) = (r.0.min(r.2), r.1.min(r.3));
        let (x1, y1) = (r.0.max(r.2), r.1.max(r.3));
        let Some(pg) = self.pages.as_ref() else {
            return;
        };
        let Some(c) = pg.cache.as_ref() else {
            return;
        };
        let mut hits: Vec<Key> = Vec::new();
        for (p, pgeo) in c.lay.pages.iter().enumerate() {
            let Some(rc) = pg.rects.get(p) else { continue };
            for (b, key) in &pgeo.notes {
                let (bx, by) = (rc.0 + b.0, rc.1 + b.1);
                if bx < x1 && bx + b.2 > x0 && by < y1 && by + b.3 > y0 {
                    hits.push(*key);
                }
            }
        }
        let base = pg.lasso_base.clone();
        if let Some(pg) = self.pages.as_mut() {
            pg.lasso = Some((x0, y0, x1, y1));
            pg.chosen = base;
            pg.text_sel = None;
        }
        self.pages_pick(&hits, pick);
    }

    /// La poignee au bout de la ligne (feuille `p`, rang `k`) lachee a `dx` :
    /// vers la gauche, ses dernieres mesures (en jeu libre, ses dernieres
    /// notes) passent a la ligne suivante ; vers la droite, les premieres de
    /// la suivante remontent (en mesures).
    fn pages_grip(&mut self, t: usize, p: usize, k: usize, x0: f32, x: f32) -> Option<Act> {
        let dx = x - x0;
        let (sg, next, measures, free, r0) = {
            let pg = self.pages.as_ref()?;
            let sg = pg.sys(p, k)?.clone();
            let order = pg.order();
            let g = order.iter().position(|&x| x == (p, k))?;
            let next = order
                .get(g + 1)
                .and_then(|&(np, nk)| pg.sys(np, nk).cloned());
            let c = pg.cache.as_ref()?;
            (sg, next, c.lay.measures, c.lay.free, pg.rects.get(p)?.0)
        };
        if let Some(pg) = self.pages.as_mut() {
            pg.before = None;
        }
        let near = NEAR * self.scale;
        if free {
            if dx.abs() < near {
                return None;
            }
            return self.pages_grip_free(t, &sg, next.as_ref(), x - r0);
        }
        if dx < -near {
            // Les mesures dont le debut passe a droite de la nouvelle fin.
            let end = sg.x1 + dx;
            let n = sg.bars[1..sg.bars.len().saturating_sub(1)]
                .iter()
                .filter(|&&b| b > end)
                .count() as i64;
            let n = n.max(1).min(sg.m1 - sg.m0 - 1);
            if n <= 0 {
                return None;
            }
            let m = sg.m1 - n;
            self.page_done(t, |s| s.cut(m))
        } else if dx > near {
            let next = next?;
            let base = next.bars.first().copied().unwrap_or(next.x0);
            // Les mesures de la ligne suivante qui tiennent dans le geste.
            let n = next
                .bars
                .iter()
                .skip(1)
                .filter(|&&b| b - base <= dx)
                .count()
                .max(1) as i64;
            let n = n.min(next.m1 - next.m0);
            let (m0, m1) = (sg.m1, sg.m1 + n);
            self.page_done(t, |s| {
                for m in m0..m1 {
                    s.join(m);
                }
                if m1 < measures {
                    s.cut(m1);
                }
            })
        } else {
            self.dirty = true;
            None
        }
    }

    /// En jeu libre, la poignee lachee a `rel` (x sur la feuille) : la suite
    /// de la ligne commence la (Cedric, 2026-11-29 : « je m'attends a ce que
    /// les notes se retrouvent la ou j'ai lache »).
    /// - Dans les notes de la ligne : celles d'apres passent a la ligne
    ///   suivante.
    /// - Dans le vide apres elles : les premieres notes de la ligne suivante
    ///   remontent, la premiere ou la poignee est lachee, les autres a leurs
    ///   ecarts, autant que la ligne en tient. Les notes de la ligne ne
    ///   bougent pas.
    fn pages_grip_free(
        &mut self,
        t: usize,
        sg: &SysGeo,
        next: Option<&SysGeo>,
        rel: f32,
    ) -> Option<Act> {
        let last = sg.cols.last()?.1;
        if rel < last - 1.0 {
            let j = sg.cols.iter().position(|c| c.1 > rel)?.max(1);
            let q = sg.cols.get(j)?.0;
            return self.page_done(t, |s| {
                s.cut_free(q);
                free_reflow(s, q);
            });
        }
        let next = next?;
        let n0 = next.cols.first()?.1;
        let (a0, a1) = sg.areas.first().copied()?;
        let span = (a1 - a0).max(1.0);
        let (_, kpx) = self.pages_px()?;
        let from = rel.max(last + MIN_GAP * kpx).min(a1);
        let mut pulled: Vec<(f64, f32)> = next
            .cols
            .iter()
            .map(|c| (c.0, from + (c.1 - n0)))
            .take_while(|c| c.1 <= a1 + 0.5)
            .collect();
        if pulled.is_empty() {
            pulled.push((next.cols[0].0, from));
        }
        // Ou les lignes d'apres reprennent la place du moteur : depuis la
        // premiere note qui reste en bas.
        let rest = next
            .cols
            .get(pulled.len())
            .map_or(pulled[pulled.len() - 1].0 + 1.0 / 960.0, |c| c.0);
        let bake: Vec<(f64, f32)> = sg
            .cols
            .iter()
            .map(|c| (c.0, ((c.1 - a0) / span).clamp(0.0, 1.0)))
            .collect();
        self.page_done(t, |s| {
            free_reflow(s, rest);
            for &(q, u) in &bake {
                s.set_place(q, u);
            }
            for &(q, x) in &pulled {
                s.join_free(q);
                s.set_place(q, ((x - a0) / span).clamp(0.0, 1.0));
            }
        })
    }

    /// Une barre tiree : la mesure d'avant s'elargit, la suivante se
    /// resserre (la ligne garde sa longueur).
    fn pages_bar_move(&mut self, t: usize, x: f32) -> Option<Act> {
        let Some(Drag::PgBar {
            p,
            k,
            m,
            x0,
            wa,
            wb,
            ua,
            ub,
            q,
            moved,
        }) = self.drag
        else {
            return None;
        };
        let moved = moved || (x - x0).abs() >= MOVE_PX;
        self.drag = Some(Drag::PgBar {
            p,
            k,
            m,
            x0,
            wa,
            wb,
            ua,
            ub,
            q,
            moved,
        });
        if !moved {
            return None;
        }
        let dx = (x - x0).clamp(-wa * 0.65, wb * 0.65);
        self.page_changed(t, |s| {
            s.set_width(m - 1, ua * (wa + dx) / wa.max(1.0));
            s.set_width(m, ub * (wb - dx) / wb.max(1.0));
        })
    }

    // -----------------------------------------------------------------------
    // Placer les notes (leur temps ne change jamais)
    // -----------------------------------------------------------------------

    /// Ce que glisser les notes choisies ferait : elles bougent, les autres
    /// colonnes de leurs zones se figent a leur place ; le geste s'arrete a
    /// leurs voisines (un ecart serre) et aux bords de leur zone.
    pub(crate) fn pages_place_plan(&self) -> Option<PlacePlan> {
        let (_, k) = self.pages_px()?;
        let gap = MIN_GAP * k;
        let chosen = self.chosen_cols();
        if chosen.is_empty() {
            return None;
        }
        let mut plan = PlacePlan {
            moving: Vec::new(),
            bake: Vec::new(),
            lo: f32::MIN,
            hi: f32::MAX,
        };
        for u in self.units(&chosen) {
            let span = (u.a1 - u.a0).max(1.0);
            for &(q, x, ch) in &u.cols {
                plan.bake.push((q, ((x - u.a0) / span).clamp(0.0, 1.0)));
                if ch {
                    plan.moving.push((q, x, u.a0, u.a1));
                }
            }
            let n = u.cols.len();
            let mut i = 0;
            while i < n {
                if !u.cols[i].2 {
                    i += 1;
                    continue;
                }
                let s = i;
                while i < n && u.cols[i].2 {
                    i += 1;
                }
                let e = i - 1;
                let left = if s > 0 { u.cols[s - 1].1 + gap } else { u.a0 };
                let right = if e + 1 < n {
                    u.cols[e + 1].1 - gap
                } else {
                    u.a1
                };
                plan.lo = plan.lo.max(left - u.cols[s].1);
                plan.hi = plan.hi.min(right - u.cols[e].1);
            }
        }
        if plan.moving.is_empty() {
            return None;
        }
        plan.lo = plan.lo.min(0.0);
        plan.hi = plan.hi.max(0.0);
        Some(plan)
    }

    /// Les notes de `plan` deplacees de `dx` (pixels de l'ecran, borne au
    /// plan) ; `done` : un pas d'annulation.
    fn pages_place_apply(
        &mut self,
        t: usize,
        plan: &PlacePlan,
        dx: f32,
        done: bool,
    ) -> Option<Act> {
        let dx = dx.clamp(plan.lo, plan.hi);
        let f = |s: &mut PageSetup| {
            for &(q, u) in &plan.bake {
                s.set_place(q, u);
            }
            for &(q, x, a0, a1) in &plan.moving {
                s.set_place(q, (x + dx - a0) / (a1 - a0).max(1.0));
            }
        };
        if done {
            self.page_done(t, f)
        } else {
            self.page_changed(t, f)
        }
    }

    /// Les notes choisies serrees en paquet autour de leur milieu (`pack`),
    /// ou reparties a egale distance de la premiere a la derniere : chaque
    /// suite de colonnes choisies voisines, dans sa zone.
    pub(crate) fn pages_arrange(&mut self, t: usize, pack: bool) -> Option<Act> {
        let (_, k) = self.pages_px()?;
        let gap = MIN_GAP * k;
        let chosen = self.chosen_cols();
        let mut bake: Vec<(f64, f32)> = Vec::new();
        let mut sets: Vec<(f64, f32)> = Vec::new();
        for u in self.units(&chosen) {
            let span = (u.a1 - u.a0).max(1.0);
            for &(q, x, _) in &u.cols {
                bake.push((q, ((x - u.a0) / span).clamp(0.0, 1.0)));
            }
            let n = u.cols.len();
            let mut i = 0;
            while i < n {
                if !u.cols[i].2 {
                    i += 1;
                    continue;
                }
                let s = i;
                while i < n && u.cols[i].2 {
                    i += 1;
                }
                let e = i - 1;
                let m = e - s + 1;
                let (xs, xe) = (u.cols[s].1, u.cols[e].1);
                let xs_new: Vec<f32> = if pack && m >= 2 {
                    let left = if s > 0 { u.cols[s - 1].1 + gap } else { u.a0 };
                    let right = if e + 1 < n {
                        u.cols[e + 1].1 - gap
                    } else {
                        u.a1
                    };
                    let room = (right - left).max(0.0);
                    let step = (PACK_GAP * k).min(room / (m - 1) as f32);
                    let w = step * (m - 1) as f32;
                    let start = ((xs + xe) * 0.5 - w * 0.5).clamp(left, (right - w).max(left));
                    (0..m).map(|j| start + step * j as f32).collect()
                } else if !pack && m >= 3 {
                    (0..m)
                        .map(|j| xs + (xe - xs) * j as f32 / (m - 1) as f32)
                        .collect()
                } else {
                    continue;
                };
                for (j, x) in xs_new.into_iter().enumerate() {
                    sets.push((u.cols[s + j].0, ((x - u.a0) / span).clamp(0.0, 1.0)));
                }
            }
        }
        if sets.is_empty() {
            return None;
        }
        self.page_done(t, |s| {
            for &(q, u) in &bake {
                s.set_place(q, u);
            }
            for &(q, u) in &sets {
                s.set_place(q, u);
            }
        })
    }

    /// Les colonnes des notes choisies reprennent la place du moteur.
    fn pages_unplace(&mut self, t: usize) -> Option<Act> {
        let pg = self.pages.as_ref()?;
        let qs: Vec<f64> = self
            .chosen_cols()
            .iter()
            .filter_map(|&(p, k, j)| pg.sys(p, k)?.cols.get(j).map(|c| c.0))
            .collect();
        self.page_done(t, |s| {
            for q in qs {
                s.clear_places(q, q + 1.0 / 960.0);
            }
        })
    }

    // -----------------------------------------------------------------------
    // Le clavier
    // -----------------------------------------------------------------------

    /// Les touches du mode Pages ; `None` : celles de la vue.
    fn pages_keydown(&mut self, t: usize, k: u32, m: Mods) -> Option<Option<Act>> {
        let pg = self.pages.as_ref()?;
        let any = !pg.chosen.is_empty();
        let text = pg.text_sel;
        match k {
            vk::ESCAPE => {
                self.pages_unpick();
                Some(None)
            }
            vk::RETURN if any => {
                let spot = self.chosen_spot()?;
                Some(self.pages_break_at(t, &spot, m.shift))
            }
            vk::LEFT | vk::RIGHT if any => {
                let (pxmm, _) = self.pages_px()?;
                let mm = if m.shift { 0.25 } else { 1.0 };
                let dx = if k == vk::RIGHT { mm } else { -mm } * pxmm;
                let plan = self.pages_place_plan()?;
                Some(self.pages_place_apply(t, &plan, dx, true))
            }
            0x47 if any && !m.ctrl => Some(self.pages_arrange(t, !m.shift)),
            vk::DELETE | vk::BACK if text.is_some() => {
                let i = text?;
                Some(self.pages_drop_text(t, i))
            }
            vk::DELETE | vk::BACK if any && !self.pages.as_ref()?.compact() => {
                Some(self.delete_chosen())
            }
            _ => None,
        }
    }

    fn pages_drop_text(&mut self, t: usize, i: usize) -> Option<Act> {
        if let Some(pg) = self.pages.as_mut() {
            pg.text_sel = None;
        }
        self.page_done(t, |s| {
            if i < s.texts.len() {
                s.texts.remove(i);
            }
        })
    }

    /// Les touches que le mode Pages prend (en plus de celles de la vue).
    pub(crate) fn pages_wants_key(&self, k: u32, m: Mods) -> bool {
        let Some(pg) = self.pages.as_ref() else {
            return false;
        };
        let any = !pg.chosen.is_empty();
        match k {
            vk::ESCAPE => true,
            vk::RETURN | vk::LEFT | vk::RIGHT => any,
            0x47 => any && !m.ctrl,
            vk::DELETE | vk::BACK => any || pg.text_sel.is_some(),
            _ => false,
        }
    }

    // -----------------------------------------------------------------------
    // Le menu de la mise en page
    // -----------------------------------------------------------------------

    /// L'endroit d'un clic droit sur la feuille (a l'ecran).
    pub(crate) fn pages_spot(&self, x: f32, y: f32) -> Option<Spot> {
        let (p, k, lx, ly) = self.pages_at(x, y)?;
        let h = self.pages_hit(x, y);
        let cols = self.pages_cols();
        let col = match h {
            PHit::Note { key, .. } => Self::col_of(&cols, key)
                .filter(|c| (c.0, c.1) == (p, k))
                .map(|c| c.2),
            _ => None,
        };
        let text = match h {
            PHit::Text { i } => Some(i),
            _ => None,
        };
        self.spot_at(p, k, lx, ly, col, text)
    }

    /// L'endroit de la premiere des notes choisies (Entree).
    fn chosen_spot(&self) -> Option<Spot> {
        let &(p, k, j) = self.chosen_cols().iter().next()?;
        let pg = self.pages.as_ref()?;
        let sg = pg.sys(p, k)?;
        let &(_, x) = sg.cols.get(j)?;
        self.spot_at(p, k, x, sg.top, Some(j), None)
    }

    fn spot_at(
        &self,
        p: usize,
        k: usize,
        lx: f32,
        ly: f32,
        col: Option<usize>,
        text: Option<usize>,
    ) -> Option<Spot> {
        let pg = self.pages.as_ref()?;
        let c = pg.cache.as_ref()?;
        let sg = pg.sys(p, k)?;
        let free = c.lay.free;
        let (_, kpx) = self.pages_px()?;
        let q = match col {
            Some(j) => sg.cols.get(j)?.0,
            None => sg.q_at(lx.clamp(sg.x0, sg.x1)),
        };
        // Ou couper : avant la mesure de la note, ou a la barre la plus
        // proche ; en jeu libre, avant la colonne de la note, ou la premiere
        // apres le clic.
        let m = if free {
            0
        } else if col.is_some() {
            sg.m0 + sg.area_of(q).map_or(0, |a| a.0) as i64
        } else {
            (1..sg.bars.len().saturating_sub(1))
                .min_by(|&a, &b| (sg.bars[a] - lx).abs().total_cmp(&(sg.bars[b] - lx).abs()))
                .map_or(sg.m0, |j| sg.m0 + j as i64)
        };
        let q0 = if free {
            sg.cols.first().map_or(q, |c| c.0)
        } else {
            sg.bar_q.first().copied().unwrap_or(q)
        };
        let cut = if free {
            match col {
                Some(j) => sg.cols.get(j)?.0,
                None => sg.cols.iter().find(|c| c.1 >= lx).map_or(q0, |c| c.0),
            }
        } else {
            q
        };
        // La ligne suivante : ou s'arrete celle-ci.
        let order = pg.order();
        let g = order.iter().position(|&x| x == (p, k))?;
        let q1 = order
            .get(g + 1)
            .and_then(|&(np, nk)| {
                let n = pg.sys(np, nk)?;
                if free {
                    n.cols.first().map(|c| c.0)
                } else {
                    n.bar_q.first().copied()
                }
            })
            .unwrap_or(f64::INFINITY);
        let pad = if free { 5.0 } else { 6.0 } * kpx;
        let xq = sg.x_of(q).unwrap_or(lx) + pad;
        Some(Spot {
            q,
            m,
            cut,
            key: sg.key,
            q0,
            q1,
            m0: sg.m0,
            m1: sg.m1,
            manual: sg.manual,
            first: g == 0,
            dx: ((lx - xq) / kpx * 2.0).round() / 2.0,
            dy: ((ly - sg.top) / kpx * 2.0).round() / 2.0,
            text,
            free,
        })
    }

    /// Le menu de la mise en page a un endroit de la feuille.
    pub fn pages_menu(&self, spot: &Spot) -> Vec<Option<MenuLine>> {
        let Some(pg) = self.pages.as_ref() else {
            return Vec::new();
        };
        let Some(tr) = self.tracks.get(pg.t) else {
            return Vec::new();
        };
        let s = &tr.head.page;
        let n = self.chosen_cols().len();
        let line = |id: u32, text: &str, checked: bool, enabled: bool| {
            Some(MenuLine {
                id,
                text: text.to_string(),
                checked,
                enabled,
            })
        };
        let (can_break, page_on, can_page) = if spot.free {
            let at = if spot.cut > spot.q0 + 1e-6 {
                spot.cut
            } else {
                spot.q0
            };
            (
                spot.cut > spot.q0 + 1e-6,
                s.free_page_breaks.iter().any(|&x| near_q(x, at)),
                !spot.first || spot.cut > spot.q0 + 1e-6,
            )
        } else {
            let at = spot.m.max(spot.m0);
            (spot.m > spot.m0, s.page_breaks.contains(&at), at > 0)
        };
        let can_join = !spot.first;
        let mut v = vec![
            line(1, "Break line here", false, can_break),
            line(2, "Page break here", page_on, can_page),
            line(3, "Join with previous line", false, can_join),
            None,
            line(4, "Pack selected notes  (G)", false, n >= 2),
            line(5, "Spread selected notes evenly  (Shift+G)", false, n >= 3),
            line(12, "Selected notes back in place", false, n >= 1),
            line(6, "Reset this line's spacing", false, true),
            None,
        ];
        match spot.text {
            Some(i) => {
                let boxed = s.texts.get(i).is_some_and(|x| x.boxed);
                v.push(line(8, "Edit text\u{2026}", false, true));
                v.push(line(9, "Boxed", boxed, true));
                v.push(line(10, "Delete text", false, true));
            }
            None => v.push(line(7, "Add text here\u{2026}", false, true)),
        }
        v.push(None);
        v.push(line(11, "Auto layout", false, s.has_layout()));
        v
    }

    /// Le choix `id` du menu de la mise en page a `spot` (le menu ouvert a
    /// `x, y`).
    pub fn pages_menu_pick(&mut self, spot: &Spot, id: u32, x: f32, y: f32) -> Option<Act> {
        let t = self.pages.as_ref()?.t;
        match id {
            1 => self.pages_break_at(t, spot, false),
            2 => self.pages_break_at(t, spot, true),
            3 => {
                // Toute la ligne remonte a la precedente (qui se resserre).
                let sp = *spot;
                let (qs, prev_q0) = {
                    let c = self.pages.as_ref()?.cache.as_ref()?;
                    let sys: Vec<&SysGeo> =
                        c.lay.pages.iter().flat_map(|p| p.systems.iter()).collect();
                    let g = sys.iter().position(|sg| near_q(sg.key, sp.key))?;
                    let prev = g
                        .checked_sub(1)
                        .and_then(|g| sys[g].cols.first().map(|c| c.0))
                        .unwrap_or(f64::NEG_INFINITY);
                    let qs: Vec<f64> = sys[g].cols.iter().map(|c| c.0).collect();
                    (qs, prev)
                };
                self.page_done(t, |s| {
                    if sp.free {
                        s.clear_places(prev_q0, sp.q1);
                        for &q in &qs {
                            s.join_free(q);
                        }
                        if sp.q1.is_finite() {
                            free_reflow(s, sp.q1);
                        }
                    } else {
                        for m in sp.m0..sp.m1 {
                            s.join(m);
                        }
                    }
                })
            }
            4 => self.pages_arrange(t, true),
            5 => self.pages_arrange(t, false),
            12 => self.pages_unplace(t),
            6 => {
                let sp = *spot;
                self.page_done(t, |s| {
                    s.clear_places(sp.q0, sp.q1);
                    if !sp.free {
                        for m in sp.m0..sp.m1 {
                            s.widths.remove(&m);
                        }
                    }
                    s.set_space(sp.key, 0.0);
                })
            }
            7 => Some(Act::PageLabel {
                t,
                i: None,
                spot: *spot,
                x,
                y,
            }),
            8 => Some(Act::PageLabel {
                t,
                i: spot.text,
                spot: *spot,
                x,
                y,
            }),
            9 => {
                let i = spot.text?;
                self.page_done(t, |s| {
                    if let Some(tx) = s.texts.get_mut(i) {
                        tx.boxed = !tx.boxed;
                    }
                })
            }
            10 => {
                let i = spot.text?;
                if let Some(pg) = self.pages.as_mut() {
                    pg.text_sel = None;
                }
                self.page_done(t, |s| {
                    if i < s.texts.len() {
                        s.texts.remove(i);
                    }
                })
            }
            11 => self.page_done(t, PageSetup::clear_layout),
            _ => None,
        }
    }

    /// Le texte de la feuille a change : `i` (vide : il s'efface), ou un
    /// nouveau a `spot`.
    pub fn pages_set_text(
        &mut self,
        t: usize,
        i: Option<usize>,
        spot: &Spot,
        v: &str,
    ) -> Option<Act> {
        let v = v.trim().to_string();
        let sp = *spot;
        self.page_done(t, |s| match i {
            Some(i) => {
                if v.is_empty() {
                    if i < s.texts.len() {
                        s.texts.remove(i);
                    }
                } else if let Some(tx) = s.texts.get_mut(i) {
                    tx.text = v.clone();
                }
            }
            None => {
                if !v.is_empty() {
                    s.texts.push(PText {
                        q: free_q(sp.q),
                        dx: sp.dx,
                        dy: sp.dy,
                        text: v.clone(),
                        boxed: false,
                    });
                }
            }
        })
    }

    /// Le texte d'un texte de la feuille (le popover le montre).
    pub fn pages_text_of(&self, t: usize, i: Option<usize>) -> String {
        i.and_then(|i| self.tracks.get(t)?.head.page.texts.get(i))
            .map_or(String::new(), |x| x.text.clone())
    }

    /// Une ligne (`page` : une page) qui s'ouvre a `spot` : avant sa mesure,
    /// ou en jeu libre avant sa colonne.
    fn pages_break_at(&mut self, t: usize, spot: &Spot, page: bool) -> Option<Act> {
        if spot.free {
            let q = if spot.cut > spot.q0 + 1e-6 {
                spot.cut
            } else if page && !spot.first {
                spot.q0
            } else {
                return None;
            };
            self.page_done(t, |s| {
                let had = s.free_breaks.iter().any(|&x| near_q(x, q));
                if page {
                    s.toggle_free_page(q);
                } else {
                    s.cut_free(q);
                }
                if !had && s.free_breaks.iter().any(|&x| near_q(x, q)) {
                    free_reflow(s, q);
                }
            })
        } else {
            let m = if spot.m > spot.m0 {
                spot.m
            } else if page {
                spot.m0
            } else {
                return None;
            };
            if m <= 0 {
                return None;
            }
            self.page_done(t, |s| {
                if page {
                    s.toggle_page(m);
                } else {
                    s.cut(m);
                }
            })
        }
    }

    /// Le curseur sur les feuilles : ce que la souris prendrait.
    pub(crate) fn pages_pointer(&self, x: f32, y: f32) -> Option<Pointer> {
        self.pages.as_ref()?;
        Some(match self.drag {
            Some(Drag::PgPlace { moved: true, .. }) => Pointer::NoteMoveH,
            Some(Drag::PgBar { .. }) | Some(Drag::PgGrip { .. }) => Pointer::ResizeWE,
            Some(Drag::PgSpace { .. }) => Pointer::ResizeNS,
            Some(Drag::PgText { .. }) => Pointer::ItemMove,
            Some(Drag::PgLasso { moved: true, .. }) => Pointer::Marquee,
            Some(Drag::PgHand { .. }) => Pointer::HandScroll,
            Some(_) => Pointer::Arrow,
            None => {
                if self.hit(x, y) != Hit::PgDesk {
                    return None;
                }
                match self.pages_hit(x, y) {
                    PHit::Note { key, .. } if self.pages_chosen().contains(&key) => {
                        Pointer::NoteMoveH
                    }
                    PHit::Bar { .. } | PHit::Grip { .. } => Pointer::ResizeWE,
                    PHit::Space { .. } => Pointer::ResizeNS,
                    PHit::Text { .. } => Pointer::ItemMove,
                    _ => Pointer::Arrow,
                }
            }
        })
    }

    /// Un clic dans le panneau de la page (ses cibles sont dans `boxes`).
    pub(crate) fn pages_panel_down(
        &mut self,
        h: Hit,
        x: f32,
        y: f32,
        dbl: bool,
        mods: Mods,
    ) -> Option<Act> {
        let t = self.pages.as_ref()?.t;
        match h {
            Hit::PgSeg { g, v } => self.page_done(t, |s| match g {
                0 => s.letter = v == 1,
                1 => s.landscape = v == 1,
                2 => {
                    if v == 0 {
                        s.score = !s.score;
                    } else {
                        s.tab = !s.tab;
                    }
                    if !s.score && !s.tab {
                        // Jamais aucune portee : l'autre revient.
                        if v == 0 {
                            s.tab = true;
                        } else {
                            s.score = true;
                        }
                    }
                }
                // Ce que la page montre.
                4 => match v {
                    0 => s.show_tuning = !s.show_tuning,
                    1 => s.show_tempo = !s.show_tempo,
                    2 => s.bar_numbers = !s.bar_numbers,
                    _ => s.page_numbers = !s.page_numbers,
                },
                _ => s.per_line = v,
            }),
            Hit::PgCheck(_) => self.page_done(t, |s| s.repeats = !s.repeats),
            Hit::PgSlider(k) if dbl => {
                let d = PageSetup::default();
                self.page_done(t, |s| match k {
                    0 => s.size = d.size,
                    1 => s.margin = d.margin,
                    _ => s.spacing = d.spacing,
                })
            }
            Hit::PgSlider(k) => {
                self.pages_begin();
                self.drag = Some(Drag::PgSlider(k));
                self.slide_from = None;
                self.pages_slider(k, x, mods.shift)
            }
            Hit::PgAuto => self.page_done(t, PageSetup::clear_layout),
            Hit::PgText(which) => Some(Act::PageText { t, which, x, y }),
            _ => None,
        }
    }

    /// Un curseur du panneau de la page, la souris a `x`.
    pub(crate) fn pages_slider(&mut self, k: u8, x: f32, fine: bool) -> Option<Act> {
        let t = self.pages.as_ref()?.t;
        let s = &self.tracks.get(t)?.head.page;
        let cur = match k {
            0 => (s.size - 0.5) / 1.1,
            1 => (s.margin - 5.0) / 30.0,
            _ => (s.spacing - 0.3) / 3.7,
        };
        let v = self.slide(x, fine, cur);
        self.page_changed(t, |s| match k {
            0 => s.size = ((0.5 + v * 1.1) * 20.0).round() / 20.0,
            1 => s.margin = (5.0 + v * 30.0).round(),
            _ => s.spacing = ((0.3 + v * 3.7) * 10.0).round() / 10.0,
        })
    }

    /// Le panneau du mode Pages : le papier, les portees, la taille, les
    /// marges, l'air, les mesures par ligne, les reprises, les titres.
    pub(crate) fn draw_pages_panel(
        &self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        icons: &mut IconCache,
        th: &Theme,
        bx: &mut Vec<HBox>,
    ) {
        let Some(pg) = self.pages.as_ref() else {
            return;
        };
        let Some(tr) = self.tracks.get(pg.t) else {
            return;
        };
        let sp = &tr.head.page;
        let l = self.lay;
        let s = |v: f32| th.s(v);
        let (x0, w) = (l.panel_x, l.panel_w);
        let pad = s(12.0);
        cv.fill_rect(x0, l.top, w, l.bottom - l.top, th.panel);
        let fh = Font::new(0, s(12.5) as u16, 700);
        let f = Font::new(0, s(11.5) as u16, 500);
        let mut y = l.top + s(10.0);
        text.draw_in(
            cv,
            fh,
            x0 + pad,
            y,
            w - 2.0 * pad,
            s(22.0),
            &tr.head.name,
            th.text,
            Align::Left,
        );
        y += s(30.0);
        // Une rangee de choix.
        let seg = |cv: &mut Canvas<'_>,
                   text: &mut TextCache,
                   bx: &mut Vec<HBox>,
                   y: f32,
                   items: &[(&str, bool, Hit)]| {
            let n = items.len() as f32;
            let iw = (w - 2.0 * pad - (n - 1.0) * s(2.0)) / n;
            let mut x = x0 + pad;
            for &(label, on, hit) in items {
                let hov = self.hover == hit;
                let bg = if hov { th.hover } else { th.field };
                cv.fill_round_rect(x, y, iw, s(24.0), s(3.0), bg);
                if on {
                    cv.stroke_rect(x + 0.5, y + 0.5, iw - 1.0, s(24.0) - 1.0, 1.0, th.accent);
                }
                text.draw_in(
                    cv,
                    f,
                    x,
                    y,
                    iw,
                    s(24.0),
                    label,
                    if on { th.accent } else { th.text_dim },
                    Align::Center,
                );
                bx.push((x, y, iw, s(24.0), hit));
                x += iw + s(2.0);
            }
        };
        self.rule(cv, text, th, y, Some("Paper"));
        y += s(12.0);
        seg(
            cv,
            text,
            bx,
            y,
            &[
                ("A4", !sp.letter, Hit::PgSeg { g: 0, v: 0 }),
                ("Letter", sp.letter, Hit::PgSeg { g: 0, v: 1 }),
            ],
        );
        y += s(28.0);
        seg(
            cv,
            text,
            bx,
            y,
            &[
                ("Portrait", !sp.landscape, Hit::PgSeg { g: 1, v: 0 }),
                ("Landscape", sp.landscape, Hit::PgSeg { g: 1, v: 1 }),
            ],
        );
        y += s(36.0);
        self.rule(cv, text, th, y, Some("Staves"));
        y += s(12.0);
        let (sc, tb) = sp.staves();
        seg(
            cv,
            text,
            bx,
            y,
            &[
                ("Score", sc, Hit::PgSeg { g: 2, v: 0 }),
                ("Tab", tb, Hit::PgSeg { g: 2, v: 1 }),
            ],
        );
        y += s(34.0);
        y += self.slider(
            cv,
            text,
            th,
            bx,
            y,
            "Size",
            (sp.size - 0.5) / 1.1,
            &format!("{:.0} %", sp.size * 100.0),
            Hit::PgSlider(0),
            Some(0.5 / 1.1),
        );
        y += self.slider(
            cv,
            text,
            th,
            bx,
            y,
            "Margins",
            (sp.margin - 5.0) / 30.0,
            &format!("{:.0} mm", sp.margin),
            Hit::PgSlider(1),
            Some(10.0 / 30.0),
        );
        y += self.slider(
            cv,
            text,
            th,
            bx,
            y,
            "Spacing",
            (sp.spacing - 0.3) / 3.7,
            &format!("{:.1}\u{00d7}", sp.spacing),
            Hit::PgSlider(2),
            Some(0.7 / 3.7),
        );
        y += s(6.0);
        self.rule(cv, text, th, y, Some("Bars per line"));
        y += s(12.0);
        let per: Vec<(String, u8)> = [0u8, 2, 3, 4, 5, 6]
            .iter()
            .map(|&v| {
                (
                    if v == 0 {
                        "Auto".to_string()
                    } else {
                        v.to_string()
                    },
                    v,
                )
            })
            .collect();
        let items: Vec<(&str, bool, Hit)> = per
            .iter()
            .map(|(lab, v)| (lab.as_str(), sp.per_line == *v, Hit::PgSeg { g: 3, v: *v }))
            .collect();
        seg(cv, text, bx, y, &items);
        y += s(32.0);
        self.check_at(
            cv,
            text,
            th,
            bx,
            x0 + pad,
            y,
            w - 2.0 * pad,
            "Repeats",
            sp.repeats,
            Hit::PgCheck(0),
        );
        y += s(30.0);
        // Ce que la page montre.
        self.rule(cv, text, th, y, Some("Show"));
        y += s(12.0);
        seg(
            cv,
            text,
            bx,
            y,
            &[
                ("Tuning", sp.show_tuning, Hit::PgSeg { g: 4, v: 0 }),
                ("Tempo", sp.show_tempo, Hit::PgSeg { g: 4, v: 1 }),
                ("Bar #", sp.bar_numbers, Hit::PgSeg { g: 4, v: 2 }),
                ("Page #", sp.page_numbers, Hit::PgSeg { g: 4, v: 3 }),
            ],
        );
        y += s(34.0);
        self.rule(cv, text, th, y, Some("Title"));
        y += s(12.0);
        for (k, (val, ph)) in [
            (&sp.title, "Title"),
            (&sp.subtitle, "Subtitle"),
            (&sp.composer, "Composer"),
        ]
        .into_iter()
        .enumerate()
        {
            let hit = Hit::PgText(k as u8);
            let hov = self.hover == hit;
            cv.fill_round_rect(
                x0 + pad,
                y,
                w - 2.0 * pad,
                s(24.0),
                s(3.0),
                if hov { th.hover } else { th.field },
            );
            let (txt, c) = if val.trim().is_empty() {
                (ph.to_string(), th.text_faint)
            } else {
                (val.clone(), th.text)
            };
            text.draw_in(
                cv,
                Font::new(0, s(11.5) as u16, 400),
                x0 + pad + s(8.0),
                y,
                w - 2.0 * pad - s(16.0),
                s(24.0),
                &txt,
                c,
                Align::Left,
            );
            bx.push((x0 + pad, y, w - 2.0 * pad, s(24.0), hit));
            y += s(28.0);
        }
        y += s(10.0);
        // Effacer les coupes posees a la main.
        let on = sp.has_layout();
        let bh = s(26.0);
        let hov = self.hover == Hit::PgAuto;
        cv.fill_round_rect(
            x0 + pad,
            y,
            w - 2.0 * pad,
            bh,
            s(3.0),
            if hov && on { th.hover } else { th.field },
        );
        let isz = s(14.0) as u16;
        icons.draw(
            cv,
            Icon::History,
            x0 + pad + s(8.0),
            y + ((bh - isz as f32) * 0.5).round(),
            isz,
            if on { th.text_dim } else { th.text_faint },
            false,
        );
        text.draw_in(
            cv,
            f,
            x0 + pad + s(28.0),
            y,
            w - 2.0 * pad - s(36.0),
            bh,
            "Auto layout",
            if on { th.text } else { th.text_faint },
            Align::Left,
        );
        bx.push((x0 + pad, y, w - 2.0 * pad, bh, Hit::PgAuto));
    }

    /// La barre du mode Pages : le retour aux pistes, la guitare, le zoom,
    /// l'export.
    pub(crate) fn draw_pages_bar(
        &self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        icons: &mut IconCache,
        th: &Theme,
        bx: &mut Vec<HBox>,
        mut x: f32,
    ) {
        let Some(pg) = self.pages.as_ref() else {
            return;
        };
        let l = self.lay;
        let s = |v: f32| th.s(v);
        let by = ((l.bar_h - s(24.0)) * 0.5).floor();
        let bh = s(24.0);
        let name = self
            .tracks
            .get(pg.t)
            .map_or(String::new(), |t| format!("{}  \u{25be}", t.head.name));
        x += self.button(cv, text, th, bx, x, by, bh, &name, false, Hit::PgGuitar) + s(12.0);
        x += self.button(
            cv,
            text,
            th,
            bx,
            x,
            by,
            bh,
            "\u{2212}",
            false,
            Hit::PgZoom(-1),
        ) + s(1.0);
        let pct = match pg.fit {
            Fit::Page => "Page".to_string(),
            Fit::Width => "Width".to_string(),
            Fit::Zoom => format!("{:.0} %", pg.zoom / 6.2),
        };
        let f = Font::new(0, s(11.5) as u16, 500);
        let pw = text.measure(f, "Width").ceil() + s(16.0);
        cv.fill_round_rect(x, by, pw, bh, s(3.0), th.field);
        text.draw_in(cv, f, x, by, pw, bh, &pct, th.text_dim, Align::Center);
        x += pw + s(1.0);
        x += self.button(cv, text, th, bx, x, by, bh, "+", false, Hit::PgZoom(1)) + s(6.0);
        x += self.icon_button(
            cv,
            icons,
            th,
            bx,
            x,
            by,
            bh,
            Icon::Ruler,
            pg.fit == Fit::Width,
            Hit::PgFit(0),
            false,
        ) + s(2.0);
        self.icon_button(
            cv,
            icons,
            th,
            bx,
            x,
            by,
            bh,
            Icon::Maximize,
            pg.fit == Fit::Page,
            Hit::PgFit(1),
            false,
        );
        // A droite : l'aide, l'export.
        let mut rx = l.w - s(10.0) - bh;
        self.icon_button(
            cv,
            icons,
            th,
            bx,
            rx,
            by,
            bh,
            Icon::Help,
            false,
            Hit::Help,
            false,
        );
        rx -= s(6.0) + bh;
        self.icon_button(
            cv,
            icons,
            th,
            bx,
            rx,
            by,
            bh,
            Icon::Music,
            false,
            Hit::PgExport(false),
            false,
        );
        rx -= s(4.0) + bh;
        self.icon_button(
            cv,
            icons,
            th,
            bx,
            rx,
            by,
            bh,
            Icon::Download,
            false,
            Hit::PgExport(true),
            false,
        );
    }

    /// Un clic dans la barre du mode Pages.
    pub(crate) fn pages_bar_down(&mut self, h: Hit) -> Option<Act> {
        let t = self.pages.as_ref()?.t;
        match h {
            Hit::PgGuitar => {
                let n = self.tracks.len();
                if n > 1 {
                    self.set_pages(Some((t + 1) % n));
                }
                None
            }
            Hit::PgZoom(d) => {
                let setup = self.tracks.get(t)?.head.page.clone();
                let pw = {
                    let pg = self.pages.as_ref()?;
                    self.sheet(pg, &setup).0
                };
                let pg = self.pages.as_mut()?;
                pg.zoom = (pw / self.scale * 1.2f32.powi(d as i32)).clamp(200.0, 2400.0);
                pg.fit = Fit::Zoom;
                self.dirty = true;
                None
            }
            Hit::PgFit(k) => {
                let pg = self.pages.as_mut()?;
                pg.fit = if k == 0 { Fit::Width } else { Fit::Page };
                pg.scroll = 0.0;
                self.dirty = true;
                None
            }
            Hit::PgExport(pdf) => Some(Act::ExportTrack { t, pdf }),
            _ => None,
        }
    }
}
