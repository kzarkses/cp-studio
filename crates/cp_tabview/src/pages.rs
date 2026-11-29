//! Le mode Pages : une guitare entiere sur ses feuilles, telles que le PDF
//! les ecrira (le meme rendu, `print::render_with`, a la resolution de
//! l'ecran, sur le meme plan). La mise en page se fait sur la feuille :
//! - un clic sur une barre au milieu d'une ligne la coupe la ; sur la barre
//!   de fin d'une ligne, il la recolle a la suivante ; Ctrl : un saut de page ;
//! - la poignee au bout d'une ligne se tire (des mesures passent d'une ligne
//!   a l'autre) ;
//! - en jeu libre, un clic entre deux notes coupe la ;
//! - un double-clic sur une note ramene aux pistes, la note choisie.
//!
//! Les pages rendues sont gardees tant que rien ne change (les notes, le
//! reglage, la taille) : un survol ou la tete de lecture ne les refait pas.

use std::hash::{Hash, Hasher};

use cp_gfx::text::{Align, Font, TextCache};
use cp_gfx::{Canvas, Color, Surface};
use cp_ui::{Button, Ev, Icon, IconCache, Mods, Theme};

use crate::page::{Layout, PageSetup, SysGeo};
use crate::{Act, Arr, Drag, HBox, Hit, Item, Pick, Sel, print};

/// L'air autour des feuilles (a l'echelle de l'ecran).
const PAD: f32 = 24.0;
/// La distance a laquelle une barre se vise.
const NEAR: f32 = 5.0;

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
    /// Une barre au milieu d'une ligne (avant la mesure `m`).
    Bar {
        p: usize,
        k: usize,
        m: i64,
    },
    /// La barre de fin d'une ligne (la suivante s'ouvre a `m`).
    End {
        p: usize,
        k: usize,
        m: i64,
    },
    /// La poignee au bout d'une ligne.
    Grip {
        p: usize,
        k: usize,
    },
    /// Le saut de page pose a la main qui ouvre la page `p`.
    PageMark {
        p: usize,
    },
    /// Jeu libre : entre deux colonnes de notes (la seconde a `q`, la coupe
    /// a `x`).
    Cut {
        p: usize,
        k: usize,
        q: f64,
        x: f32,
    },
    /// Jeu libre : la ligne s'ouvre sur une coupe posee a la main (a `q`).
    CutMark {
        p: usize,
        k: usize,
        q: f64,
    },
    Note {
        key: (i64, i32),
    },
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
}

impl Pages {
    pub fn new(t: usize) -> Pages {
        Pages {
            t,
            fit: Fit::Page,
            zoom: 620.0,
            scroll: 0.0,
            hover: PHit::None,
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
        if pg.cache.as_ref().is_some_and(|c| c.key == key) {
            return;
        }
        let item = self.pages_item(t);
        let cache = item.map(|item| {
            let dpi = pw * 25.4 / setup.paper(96.0).w_mm;
            let mut surfs = Vec::new();
            let lay = print::render_with(&item, &setup, dpi, text, &mut |s| surfs.push(s.clone()));
            Cache {
                key,
                surfs,
                lay,
                item,
            }
        });
        if let Some(pg) = self.pages.as_mut() {
            pg.cache = cache;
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
        self.draw_page_marks(cv, text, th, c, &rects);
        cv.pop_clip();
        if let Some(pg) = self.pages.as_mut() {
            pg.rects = rects;
            pg.content_h = content_h;
            pg.scroll = scroll;
        }
    }

    /// Les reperes : les coupes posees a la main, ce que la souris vise.
    fn draw_page_marks(
        &self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        th: &Theme,
        c: &Cache,
        rects: &[(f32, f32, f32, f32)],
    ) {
        let Some(pg) = self.pages.as_ref() else {
            return;
        };
        let s = |v: f32| th.s(v);
        let acc = th.accent;
        let order = pg.order();
        let chip = |cv: &mut Canvas<'_>, text: &mut TextCache, x: f32, y: f32, label: &str| {
            let f = Font::new(0, s(11.0) as u16, 600);
            let w = text.measure(f, label).ceil() + s(14.0);
            cv.fill_round_rect(x, y, w, s(20.0), s(3.0), th.panel);
            cv.stroke_rect(x + 0.5, y + 0.5, w - 1.0, s(20.0) - 1.0, 1.0, acc);
            text.draw_in(cv, f, x, y, w, s(20.0), label, th.text, Align::Center);
        };
        // Une ligne qui s'ouvre sur une coupe a la main : une marque au bout
        // de la ligne d'avant ; une feuille qui s'ouvre sur un saut de page :
        // un pointille sous la feuille d'avant.
        for (g, &(p, k)) in order.iter().enumerate() {
            let Some(sg) = pg.sys(p, k) else { continue };
            if !sg.manual || g == 0 {
                continue;
            }
            let (pp, pk) = order[g - 1];
            let (Some(prev), Some(r)) = (pg.sys(pp, pk), rects.get(pp)) else {
                continue;
            };
            let (x, y) = (
                r.0 + prev.x1 + s(4.0),
                r.1 + (prev.top + prev.bot) * 0.5 - s(9.0),
            );
            cv.fill_round_rect(x, y, s(18.0), s(18.0), s(3.0), acc);
            text.draw_in(
                cv,
                Font::new(0, s(12.0) as u16, 700),
                x,
                y,
                s(18.0),
                s(18.0),
                "\u{21b5}",
                th.bg,
                Align::Center,
            );
        }
        for (p, pgeo) in c.lay.pages.iter().enumerate() {
            if !pgeo.manual || p == 0 {
                continue;
            }
            let (Some(r), Some(prev)) = (rects.get(p - 1), c.lay.pages.get(p - 1)) else {
                continue;
            };
            let yb = prev.systems.last().map_or(r.3 * 0.5, |sg| sg.bot + s(26.0));
            dash_h(cv, r.0 + s(20.0), r.0 + r.2 - s(20.0), r.1 + yb, 2.0, acc);
            let lab = if pg.hover == (PHit::PageMark { p }) {
                "Remove page break"
            } else {
                "Page"
            };
            chip(cv, text, r.0 + r.2 - s(140.0), r.1 + yb - s(10.0), lab);
        }
        // Ce que la souris vise.
        match pg.hover {
            PHit::Bar { p, k, m } => {
                if let (Some(sg), Some(r)) = (pg.sys(p, k), rects.get(p)) {
                    let j = (m - sg.m0) as usize;
                    if let Some(&bx) = sg.bars.get(j) {
                        cv.fill_rect(
                            r.0 + bx - 1.5,
                            r.1 + sg.top - s(4.0),
                            3.0,
                            sg.bot - sg.top + s(8.0),
                            acc,
                        );
                        chip(
                            cv,
                            text,
                            r.0 + bx + s(6.0),
                            r.1 + sg.top - s(28.0),
                            "Break here",
                        );
                    }
                }
            }
            PHit::End { p, k, .. } => {
                if let (Some(sg), Some(r)) = (pg.sys(p, k), rects.get(p)) {
                    cv.fill_rect(
                        r.0 + sg.x1 - 1.5,
                        r.1 + sg.top - s(4.0),
                        3.0,
                        sg.bot - sg.top + s(8.0),
                        acc,
                    );
                    chip(
                        cv,
                        text,
                        r.0 + sg.x1 - s(110.0),
                        r.1 + sg.top - s(28.0),
                        "Join next line",
                    );
                }
            }
            PHit::Grip { p, k } => {
                if let (Some(sg), Some(r)) = (pg.sys(p, k), rects.get(p)) {
                    let dx = match self.drag {
                        Some(Drag::PgGrip { dx, .. }) => dx,
                        _ => 0.0,
                    };
                    cv.fill_round_rect(
                        r.0 + sg.x1 + s(3.0) + dx,
                        r.1 + sg.top,
                        s(6.0),
                        sg.bot - sg.top,
                        s(2.0),
                        acc,
                    );
                }
            }
            PHit::Cut { p, k, x, .. } => {
                if let (Some(sg), Some(r)) = (pg.sys(p, k), rects.get(p)) {
                    dash_v(
                        cv,
                        r.0 + x - 1.0,
                        r.1 + sg.top - s(6.0),
                        r.1 + sg.bot + s(6.0),
                        2.0,
                        acc,
                    );
                    chip(
                        cv,
                        text,
                        r.0 + x + s(6.0),
                        r.1 + sg.top - s(28.0),
                        "Break here",
                    );
                }
            }
            PHit::CutMark { p, k, .. } => {
                if let (Some(sg), Some(r)) = (pg.sys(p, k), rects.get(p)) {
                    chip(
                        cv,
                        text,
                        r.0 + sg.x0,
                        r.1 + sg.top - s(28.0),
                        "Join previous line",
                    );
                }
            }
            _ => {}
        }
        // La poignee de la ligne survolee (tirer pour passer des mesures).
        if let PHit::Bar { p, k, .. } | PHit::End { p, k, .. } = pg.hover {
            if let (Some(sg), Some(r)) = (pg.sys(p, k), rects.get(p)) {
                if !c.lay.free {
                    cv.fill_round_rect(
                        r.0 + sg.x1 + s(3.0),
                        r.1 + sg.top,
                        s(6.0),
                        sg.bot - sg.top,
                        s(2.0),
                        acc.with_alpha(110),
                    );
                }
            }
        }
    }

    /// La tete de lecture sur la feuille (un trait par-dessus la scene).
    pub(crate) fn pages_strokes(&self, th: &Theme) -> Vec<cp_gfx::layers::Stroke> {
        let mut out = Vec::new();
        let (Some(pg), true, Some(q)) = (self.pages.as_ref(), self.playing, self.playhead) else {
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
        for (p, pgeo) in c.lay.pages.iter().enumerate() {
            let Some(r) = pg.rects.get(p) else { continue };
            for sg in &pgeo.systems {
                if let Some(x) = sg.x_of(q) {
                    let (x, y0, y1) = (r.0 + x, r.1 + sg.top - 8.0, r.1 + sg.bot + 8.0);
                    let y0 = y0.max(dy);
                    let y1 = y1.min(dy + dh);
                    if x >= dx && x < dx + dw && y1 > y0 {
                        out.push(cp_gfx::layers::Stroke {
                            r: cp_gfx::IRect::new(x.round() as i32, y0 as i32, 2, (y1 - y0) as i32),
                            c: th.playhead,
                        });
                    }
                    return out;
                }
            }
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
        let near = NEAR * self.scale;
        for (p, r) in pg.rects.iter().enumerate() {
            if x < r.0 || x > r.0 + r.2 + 30.0 * self.scale || y < r.1 || y > r.1 + r.3 {
                continue;
            }
            let (lx, ly) = (x - r.0, y - r.1);
            let Some(pgeo) = c.lay.pages.get(p) else {
                continue;
            };
            // Le pointille d'un saut de page (sous la feuille d'avant, ou en
            // haut de celle-ci).
            if pgeo.manual
                && pgeo
                    .systems
                    .first()
                    .is_some_and(|sg| ly < sg.top - 10.0 * self.scale)
            {
                return PHit::PageMark { p };
            }
            for (k, sg) in pgeo.systems.iter().enumerate() {
                if ly < sg.top - near * 2.0 || ly > sg.bot + near * 2.0 {
                    continue;
                }
                if c.lay.free {
                    if k > 0 || p > 0 {
                        if let Some(&(q0, x0)) = sg.cols.first() {
                            if sg.manual && lx < x0 + near && lx > sg.x0 {
                                return PHit::CutMark { p, k, q: q0 };
                            }
                        }
                    }
                    for w in sg.cols.windows(2) {
                        let (a, b) = (w[0], w[1]);
                        let mid = (a.1 + b.1) * 0.5;
                        if (lx - mid).abs() <= ((b.1 - a.1) * 0.5).max(near)
                            && lx > a.1 + 2.0
                            && lx < b.1 - 2.0
                        {
                            return PHit::Cut {
                                p,
                                k,
                                q: b.0,
                                x: mid,
                            };
                        }
                    }
                    continue;
                }
                if lx > sg.x1 + 1.0 && lx <= sg.x1 + 16.0 * self.scale {
                    return PHit::Grip { p, k };
                }
                if (lx - sg.x1).abs() <= near && sg.m1 < c.lay.measures {
                    return PHit::End { p, k, m: sg.m1 };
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
                if lx >= b.0 && lx < b.0 + b.2 && ly >= b.1 && ly < b.1 + b.3 {
                    return PHit::Note { key: *key };
                }
            }
        }
        PHit::None
    }

    // -----------------------------------------------------------------------
    // Les gestes
    // -----------------------------------------------------------------------

    /// Le reglage de la guitare a change : le retenir.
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

    /// Un evenement sur le bureau (les feuilles) ; `None` : pas pour lui.
    pub(crate) fn pages_event(&mut self, ev: &Ev) -> Option<Option<Act>> {
        let t = self.pages.as_ref()?.t;
        match *ev {
            Ev::Move { x, y, .. } => {
                if let Some(Drag::PgSlider(k)) = self.drag {
                    return Some(self.pages_slider(k, x));
                }
                if let Some(Drag::PgGrip { x0, .. }) = self.drag {
                    if let Some(Drag::PgGrip { dx, .. }) = self.drag.as_mut() {
                        *dx = x - x0;
                    }
                    self.dirty = true;
                    return Some(None);
                }
                if let Some(Drag::PgHand { y0, s0 }) = self.drag {
                    if let Some(pg) = self.pages.as_mut() {
                        pg.scroll = (s0 - (y - y0)).max(0.0);
                    }
                    self.dirty = true;
                    return Some(None);
                }
                if self.drag.is_some() {
                    return None;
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
                if mods.ctrl {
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
                        | Hit::PgText(_) => return Some(self.pages_panel_down(h, x, y)),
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
                if b == Button::Middle {
                    let s0 = self.pages.as_ref()?.scroll;
                    self.drag = Some(Drag::PgHand { y0: y, s0 });
                    return Some(None);
                }
                if b != Button::Left {
                    return Some(None);
                }
                let h = self.pages_hit(x, y);
                Some(self.pages_click(t, h, x, dbl, mods))
            }
            Ev::Up { x, .. } => match self.drag {
                Some(Drag::PgSlider(_)) => {
                    self.drag = None;
                    Some(None)
                }
                Some(Drag::PgGrip { p, k, x0, .. }) => {
                    self.drag = None;
                    Some(self.pages_grip(t, p, k, x - x0))
                }
                Some(Drag::PgHand { .. }) => {
                    self.drag = None;
                    Some(None)
                }
                _ => None,
            },
            _ => None,
        }
    }

    fn pages_click(&mut self, t: usize, h: PHit, x: f32, dbl: bool, mods: Mods) -> Option<Act> {
        match h {
            PHit::Bar { m, .. } => self.page_changed(t, |s| {
                if mods.ctrl {
                    s.toggle_page(m)
                } else {
                    s.cut(m)
                }
            }),
            PHit::End { m, .. } => self.page_changed(t, |s| {
                if mods.ctrl {
                    s.toggle_page(m)
                } else {
                    s.join(m)
                }
            }),
            PHit::Grip { p, k } => {
                self.drag = Some(Drag::PgGrip {
                    p,
                    k,
                    x0: x,
                    dx: 0.0,
                });
                None
            }
            PHit::PageMark { p } => {
                let pg = self.pages.as_ref()?;
                let sg = pg.sys(p, 0)?.clone();
                let free = pg.cache.as_ref().is_some_and(|c| c.lay.free);
                self.page_changed(t, |s| {
                    if free {
                        if let Some(&(q, _)) = sg.cols.first() {
                            s.toggle_free_page(q);
                        }
                    } else {
                        s.page_breaks.remove(&sg.m0);
                    }
                })
            }
            PHit::Cut { q, .. } => self.page_changed(t, |s| {
                if mods.ctrl {
                    s.toggle_free_page(q)
                } else {
                    s.toggle_free_cut(q)
                }
            }),
            PHit::CutMark { q, .. } => self.page_changed(t, |s| s.toggle_free_cut(q)),
            PHit::Note { key } if dbl => {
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
            _ => None,
        }
    }

    /// La poignee au bout de la ligne (feuille `p`, rang `k`) lachee a `dx` :
    /// vers la gauche, ses dernieres mesures passent a la ligne suivante ;
    /// vers la droite, les premieres de la suivante remontent.
    fn pages_grip(&mut self, t: usize, p: usize, k: usize, dx: f32) -> Option<Act> {
        let pg = self.pages.as_ref()?;
        let sg = pg.sys(p, k)?.clone();
        let order = pg.order();
        let g = order.iter().position(|&x| x == (p, k))?;
        let measures = pg.cache.as_ref()?.lay.measures;
        let near = NEAR * self.scale;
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
            self.page_changed(t, |s| s.cut(m))
        } else if dx > near {
            let &(np, nk) = order.get(g + 1)?;
            let next = pg.sys(np, nk)?.clone();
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
            self.page_changed(t, |s| {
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

    /// Un clic dans le panneau de la page (ses cibles sont dans `boxes`).
    pub(crate) fn pages_panel_down(&mut self, h: Hit, x: f32, y: f32) -> Option<Act> {
        let t = self.pages.as_ref()?.t;
        match h {
            Hit::PgSeg { g, v } => self.page_changed(t, |s| match g {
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
                _ => s.per_line = v,
            }),
            Hit::PgCheck(_) => self.page_changed(t, |s| s.repeats = !s.repeats),
            Hit::PgSlider(k) => {
                self.drag = Some(Drag::PgSlider(k));
                self.pages_slider(k, x)
            }
            Hit::PgAuto => self.page_changed(t, PageSetup::clear_layout),
            Hit::PgText(which) => Some(Act::PageText { t, which, x, y }),
            _ => None,
        }
    }

    /// Un curseur du panneau de la page, la souris a `x`.
    pub(crate) fn pages_slider(&mut self, k: u8, x: f32) -> Option<Act> {
        let t = self.pages.as_ref()?.t;
        let v = self.slider_value(k, x, false);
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
