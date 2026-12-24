//! La liste des presets : les categories a gauche, les noms a droite, sur
//! plusieurs colonnes, assez grande pour choisir a l'aise.
//!
//! - Un clic charge et la liste RESTE ouverte : on essaie les sons l'un
//!   apres l'autre pendant que sa boucle tourne. Un double-clic, ou Entree,
//!   charge et ferme.
//! - Taper cherche partout, quelle que soit la categorie choisie.
//! - Les fleches passent d'un nom a l'autre dans la grille ; rien ne se
//!   charge avant Entree.
//! - Les gestes sur les presets (enregistrer, renommer...) sont des boutons,
//!   en tete et en pied : un choix ferme la liste, comme un menu.

use cp_gfx::Canvas;
use cp_gfx::text::{Align, TextCache};

use super::quick::{G_X, glyph_ui};
use super::{Out, Pal, R, body, draw_field_bare, put, shadow};
use crate::paint::{rline, rrect};
use crate::tokens::Role;
use crate::{Button, Ev, Icon, IconCache, TextField, Theme, Tokens, vk};

const W: f32 = 660.0;
const H: f32 = 460.0;
const HEAD: f32 = 40.0;
const FOOT: f32 = 38.0;
const SIDE: f32 = 132.0;
const ROW: f32 = 28.0;
/// Une colonne de noms ne descend pas sous cette largeur.
const COL: f32 = 150.0;

/// Un preset de la liste.
#[derive(Clone, Debug, PartialEq)]
pub struct BankItem {
    pub name: String,
    /// Le rang de sa categorie dans [`BankData::cats`].
    pub cat: usize,
}

/// Un geste sur les presets : un bouton.
#[derive(Clone, Debug, PartialEq)]
pub struct BankAct {
    pub id: u32,
    pub text: String,
    pub on: bool,
    /// En tete, a cote de la recherche ; sinon en pied.
    pub head: bool,
}

/// Ce que la liste montre.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BankData {
    /// Les categories, dans l'ordre ; une categorie sans preset ne se montre
    /// pas.
    pub cats: Vec<String>,
    /// Les presets, deja ranges par categorie.
    pub items: Vec<BankItem>,
    /// Celui qui est charge.
    pub cur: Option<usize>,
    pub acts: Vec<BankAct>,
    /// La categorie ouverte ; aucune : toutes.
    pub cat: Option<usize>,
}

/// Ce que la liste rend en restant ouverte.
#[derive(Clone, Debug, PartialEq)]
pub enum BankOut {
    /// Charger ce preset ; `close` : et fermer la liste.
    Load { name: String, close: bool },
    /// La categorie ouverte change (l'appelant la retient).
    Cat(Option<usize>),
}

#[derive(Clone, Debug, PartialEq)]
enum What {
    Title(usize),
    /// Un preset (son rang dans `items`).
    Name(usize),
    Nothing,
}

#[derive(Clone, Debug)]
struct Piece {
    r: R,
    what: What,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hit {
    None,
    Body,
    Field,
    Clear,
    Close,
    Act(usize),
    /// Une categorie : son rang dans `side`.
    Cat(usize),
    /// Un preset : son rang dans `pieces`.
    Name(usize),
    Thumb,
}

#[derive(Clone, Debug)]
pub(crate) struct Bank {
    pub(crate) d: BankData,
    pub(crate) field: TextField,
    words: Vec<String>,
    /// La colonne de gauche : (la place, la categorie, combien).
    side: Vec<(R, Option<usize>, usize)>,
    pieces: Vec<Piece>,
    /// Les presets montres (des rangs de `pieces`), dans l'ordre.
    picks: Vec<usize>,
    cols: usize,
    /// Celui que les fleches ont choisi.
    sel: Option<usize>,
    reveal: bool,
    total: f32,
    scroll: f32,
    scale: f32,
    pub(crate) card: R,
    field_r: R,
    clear_r: R,
    close_r: R,
    acts: Vec<R>,
    list: R,
    hover: Hit,
    thumb: Option<(f32, f32)>,
}

impl Bank {
    pub(crate) fn new(d: BankData) -> Bank {
        // Une categorie retenue qui n'a plus rien : toutes.
        let cat = d.cat.filter(|c| d.items.iter().any(|i| i.cat == *c));
        Bank {
            d: BankData { cat, ..d },
            field: TextField::default(),
            words: Vec::new(),
            side: Vec::new(),
            pieces: Vec::new(),
            picks: Vec::new(),
            cols: 1,
            sel: None,
            reveal: true,
            total: 0.0,
            scroll: 0.0,
            scale: 1.0,
            card: R::default(),
            field_r: R::default(),
            clear_r: R::default(),
            close_r: R::default(),
            acts: Vec::new(),
            list: R::default(),
            hover: Hit::None,
            thumb: None,
        }
    }

    /// Le preset charge a change (la liste est restee ouverte).
    pub(crate) fn set_cur(&mut self, name: &str) {
        self.d.cur = self.d.items.iter().position(|i| i.name == name);
    }

    fn query_changed(&mut self) {
        self.words = self
            .field
            .text
            .split_whitespace()
            .map(str::to_lowercase)
            .collect();
        self.sel = (!self.words.is_empty()).then_some(0);
        self.scroll = 0.0;
    }

    pub(crate) fn pasted(&mut self) {
        self.query_changed();
    }

    /// Ce preset se montre-t-il ? Chercher regarde partout, le nom de la
    /// categorie compris (« bass » donne les basses).
    fn answers(&self, i: usize) -> bool {
        let it = &self.d.items[i];
        if self.words.is_empty() {
            return self.d.cat.is_none_or(|c| c == it.cat);
        }
        let cat = self.d.cats.get(it.cat).map_or("", String::as_str);
        let hay = format!("{} {cat}", it.name).to_lowercase();
        self.words.iter().all(|w| hay.contains(w.as_str()))
    }

    /// Les noms montres, dans l'ordre.
    pub(crate) fn shown(&self) -> Vec<String> {
        self.picks
            .iter()
            .filter_map(|k| self.name(*k))
            .map(str::to_string)
            .collect()
    }

    pub(crate) fn cur_name(&self) -> Option<&str> {
        self.d.items.get(self.d.cur?).map(|i| i.name.as_str())
    }

    fn name(&self, k: usize) -> Option<&str> {
        match self.pieces.get(k)?.what {
            What::Name(i) => Some(&self.d.items[i].name),
            _ => None,
        }
    }

    pub(crate) fn layout(
        &mut self,
        th: &Theme,
        text: &mut TextCache,
        w: f32,
        h: f32,
        at: (f32, f32),
    ) {
        self.scale = th.scale;
        let s = |v: f32| th.s(v);
        let tk = Tokens::of(th);
        let m = s(6.0);
        let bw = s(W).min((w - 2.0 * m).max(s(120.0))).round();
        let foot = if self.d.acts.iter().any(|a| !a.head) {
            s(FOOT)
        } else {
            0.0
        };
        let bh = s(H).min((h - 2.0 * m).max(s(120.0))).round();
        let x = at.0.clamp(m, (w - bw - m).max(m)).round();
        let y = at.1.clamp(m, (h - bh - m).max(m)).round();
        self.card = R::new(x, y, bw, bh);

        // La tete : chercher, enregistrer, la croix.
        let (fy, fh) = (y + s(8.0), s(24.0));
        self.close_r = R::new(x + bw - s(8.0) - fh, fy, fh, fh);
        let f = tk.font(Role::LabelSemi);
        let widths: Vec<f32> = self
            .d
            .acts
            .iter()
            .map(|a| text.measure_t(f.font, &a.text, f.track).ceil() + s(20.0))
            .collect();
        self.acts = vec![R::default(); widths.len()];
        let mut rx = self.close_r.x - s(6.0);
        for (k, a) in self.d.acts.iter().enumerate().rev() {
            if a.head {
                rx -= widths[k];
                self.acts[k] = R::new(rx, fy, widths[k], fh);
                rx -= s(4.0);
            }
        }
        self.field_r = R::new(x + s(8.0), fy, (rx - s(4.0) - x - s(8.0)).max(s(60.0)), fh);
        self.clear_r = if self.field.text.is_empty() {
            R::default()
        } else {
            R::new(self.field_r.right() - fh, fy, fh, fh)
        };
        let mut ax = x + s(8.0);
        for (k, a) in self.d.acts.iter().enumerate() {
            if !a.head {
                self.acts[k] = R::new(ax, y + bh - foot + s(7.0), widths[k], fh);
                ax += widths[k] + s(4.0);
            }
        }

        // A gauche : tout, puis chaque categorie qui a quelque chose. Trop
        // etroit pour deux colonnes : la recherche suffit.
        self.side.clear();
        let top = y + s(HEAD);
        let mid_h = bh - s(HEAD) - foot;
        let side_w = if bw >= s(360.0) { s(SIDE) } else { 0.0 };
        if side_w > 0.0 {
            let counts = (0..self.d.cats.len())
                .map(|c| (Some(c), self.d.items.iter().filter(|i| i.cat == c).count()))
                .filter(|c| c.1 > 0);
            let all = std::iter::once((None, self.d.items.len()));
            let cats: Vec<_> = all.chain(counts).collect();
            // Une fenetre basse les serre, pour qu'aucune ne manque.
            let room = (mid_h - s(12.0)) / cats.len() as f32;
            let rh = s(ROW).min(room.floor()).max(s(16.0));
            for (k, (c, n)) in cats.into_iter().enumerate() {
                let cy = top + s(6.0) + k as f32 * rh;
                if cy + rh > top + mid_h {
                    break;
                }
                self.side
                    .push((R::new(x + s(6.0), cy, side_w - s(12.0), rh), c, n));
            }
        }
        self.list = R::new(x + side_w, top, bw - side_w, mid_h);

        // A droite : les noms, un titre par categorie quand il y en a
        // plusieurs a l'ecran.
        self.pieces.clear();
        self.picks.clear();
        let pad = s(8.0);
        let lw = self.list.w - 2.0 * pad - s(6.0);
        self.cols = ((lw / s(COL)) as usize).clamp(1, 4);
        let cw = (lw / self.cols as f32).floor();
        let shown: Vec<usize> = (0..self.d.items.len())
            .filter(|i| self.answers(*i))
            .collect();
        let several = shown
            .windows(2)
            .any(|p| self.d.items[p[0]].cat != self.d.items[p[1]].cat);
        let (mut py, mut col, mut last) = (s(6.0), 0, None);
        for i in shown {
            let cat = self.d.items[i].cat;
            if last != Some(cat) {
                if col > 0 {
                    py += s(ROW);
                    col = 0;
                }
                if several {
                    if last.is_some() {
                        py += s(6.0);
                    }
                    self.pieces.push(Piece {
                        r: R::new(pad, py, lw, s(22.0)),
                        what: What::Title(cat),
                    });
                    py += s(22.0);
                }
                last = Some(cat);
            }
            self.picks.push(self.pieces.len());
            self.pieces.push(Piece {
                r: R::new(pad + col as f32 * cw, py, cw - s(4.0), s(ROW) - s(2.0)),
                what: What::Name(i),
            });
            col += 1;
            if col == self.cols {
                col = 0;
                py += s(ROW);
            }
        }
        if col > 0 {
            py += s(ROW);
        }
        if self.picks.is_empty() {
            self.pieces.push(Piece {
                r: R::new(0.0, py, self.list.w, s(ROW)),
                what: What::Nothing,
            });
            py += s(ROW);
        }
        self.total = py + s(6.0);
        self.sel = self
            .sel
            .filter(|_| !self.picks.is_empty())
            .map(|k| k.min(self.picks.len() - 1));
        let span = (self.total - self.list.h).max(0.0);
        if std::mem::take(&mut self.reveal) {
            // Les fleches, ou a l'ouverture celui qui est charge.
            let cur = || {
                let c = self.d.cur?;
                self.pieces.iter().position(|p| p.what == What::Name(c))
            };
            if let Some(k) = self.sel.map(|k| self.picks[k]).or_else(cur) {
                let (r, pad) = (self.pieces[k].r, s(28.0));
                if r.y - pad < self.scroll {
                    self.scroll = r.y - pad;
                } else if r.bottom() + pad > self.scroll + self.list.h {
                    self.scroll = r.bottom() + pad - self.list.h;
                }
            }
        }
        self.scroll = self.scroll.clamp(0.0, span).round();
    }

    fn bar(&self) -> Option<(R, R)> {
        if self.total <= self.list.h + 0.5 {
            return None;
        }
        let w = (6.0 * self.scale).round();
        let l = self.list;
        let track = R::new(l.right() - w - 2.0, l.y + 2.0, w, l.h - 4.0);
        let h = (track.h * l.h / self.total).max(20.0 * self.scale);
        let y = track.y + (track.h - h) * self.scroll / (self.total - l.h);
        Some((track, R::new(track.x, y, w, h)))
    }

    fn at(&self, r: R) -> R {
        R::new(self.list.x + r.x, self.list.y + r.y - self.scroll, r.w, r.h)
    }

    fn hit_at(&self, x: f32, y: f32) -> Hit {
        if !self.card.has(x, y) {
            return Hit::None;
        }
        for (r, h) in [
            (self.clear_r, Hit::Clear),
            (self.field_r, Hit::Field),
            (self.close_r, Hit::Close),
        ] {
            if r.has(x, y) {
                return h;
            }
        }
        if let Some(k) = self.acts.iter().position(|r| r.has(x, y)) {
            return if self.d.acts[k].on {
                Hit::Act(k)
            } else {
                Hit::Body
            };
        }
        if let Some(k) = self.side.iter().position(|c| c.0.has(x, y)) {
            return Hit::Cat(k);
        }
        if !self.list.has(x, y) {
            return Hit::Body;
        }
        if self.bar().is_some_and(|(_, t)| t.has(x, y)) {
            return Hit::Thumb;
        }
        self.picks
            .iter()
            .find(|k| self.at(self.pieces[**k].r).has(x, y))
            .map_or(Hit::Body, |k| Hit::Name(*k))
    }

    fn load(&self, k: usize, close: bool) -> Option<Out> {
        let name = self.name(k)?.to_string();
        Some(Out::Bank(BankOut::Load { name, close }))
    }

    /// Une fleche dans la grille : `dx` d'un nom a l'autre, `dy` d'une
    /// rangee a l'autre, dans la meme colonne si elle existe.
    fn step(&mut self, dx: i32, dy: i32) {
        let Some(last) = self.picks.len().checked_sub(1) else {
            return;
        };
        let Some(i) = self.sel else {
            let cur = self.d.cur.map(What::Name);
            self.sel = Some(
                self.picks
                    .iter()
                    .position(|k| Some(&self.pieces[*k].what) == cur.as_ref())
                    .unwrap_or(0),
            );
            self.reveal = true;
            return;
        };
        let to = if dx != 0 {
            (i as i32 + dx).clamp(0, last as i32) as usize
        } else {
            let r = self.pieces[self.picks[i]].r;
            // La rangee la plus proche de ce cote, puis la colonne la plus
            // proche.
            let far = |k: usize| {
                let q = self.pieces[self.picks[k]].r;
                let d = (q.y - r.y) * dy as f32;
                (d > 0.5).then_some((d, (q.x - r.x).abs()))
            };
            (0..self.picks.len())
                .filter_map(|k| far(k).map(|f| (f, k)))
                .min_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal))
                .map_or(i, |b| b.1)
        };
        self.sel = Some(to);
        self.reveal = true;
    }

    pub(crate) fn event(&mut self, ev: &Ev) -> (Option<Out>, bool) {
        match ev {
            Ev::Move { x, y, .. } => {
                if let Some((my, s0)) = self.thumb {
                    if let Some((track, t)) = self.bar() {
                        let span = self.total - self.list.h;
                        let room = (track.h - t.h).max(1.0);
                        self.scroll = (s0 + (y - my) * span / room).clamp(0.0, span);
                    }
                    return (None, true);
                }
                let h = self.hit_at(*x, *y);
                let ch = h != self.hover;
                self.hover = h;
                (None, ch)
            }
            Ev::Down { x, y, b, dbl, .. } => {
                let h = self.hit_at(*x, *y);
                if h == Hit::None {
                    return (Some(Out::Closed), false);
                }
                if *b != Button::Left {
                    return (None, false);
                }
                match h {
                    Hit::Close => (Some(Out::Closed), false),
                    Hit::Clear => {
                        self.field.clear();
                        self.query_changed();
                        (None, true)
                    }
                    Hit::Act(k) => (Some(Out::Pick(self.d.acts[k].id)), false),
                    Hit::Cat(k) => {
                        let c = self.side[k].1;
                        self.d.cat = c;
                        self.field.clear();
                        self.query_changed();
                        (Some(Out::Bank(BankOut::Cat(c))), true)
                    }
                    Hit::Name(k) => {
                        // Le premier clic d'un double-clic l'a deja charge.
                        if *dbl && self.name(k).is_some() && self.is_cur(k) {
                            return (Some(Out::Closed), false);
                        }
                        self.sel = None;
                        (self.load(k, false), true)
                    }
                    Hit::Thumb => {
                        self.thumb = Some((*y, self.scroll));
                        (None, true)
                    }
                    _ => (None, false),
                }
            }
            Ev::Up { .. } => (None, self.thumb.take().is_some()),
            Ev::Wheel { dy, .. } => {
                let span = (self.total - self.list.h).max(0.0);
                let to = (self.scroll - dy * 48.0 * self.scale).clamp(0.0, span);
                let ch = to != self.scroll;
                self.scroll = to;
                (None, ch)
            }
            Ev::Key { vk: k, mods, .. } => match *k {
                vk::ESCAPE if self.field.text.is_empty() => (Some(Out::Closed), false),
                vk::ESCAPE => {
                    self.field.clear();
                    self.query_changed();
                    (None, true)
                }
                vk::RETURN => (
                    self.sel
                        .and_then(|k| self.picks.get(k))
                        .and_then(|k| self.load(*k, true)),
                    false,
                ),
                vk::DOWN | vk::UP => {
                    self.step(0, if *k == vk::DOWN { 1 } else { -1 });
                    (None, true)
                }
                // Rien de tape : les fleches de cote parcourent la grille ;
                // sinon, elles vont dans le mot.
                vk::LEFT | vk::RIGHT if self.field.text.is_empty() => {
                    self.step(if *k == vk::RIGHT { 1 } else { -1 }, 0);
                    (None, true)
                }
                vk::TAB => (None, false),
                _ => match self.field.key(*k, *mods) {
                    crate::textfield::Edit::Changed => {
                        self.query_changed();
                        (None, true)
                    }
                    crate::textfield::Edit::Moved => (None, true),
                    crate::textfield::Edit::None => (None, false),
                },
            },
            Ev::Char(c) => {
                if !c.is_control() && self.field.char(*c) == crate::textfield::Edit::Changed {
                    self.query_changed();
                    return (None, true);
                }
                (None, false)
            }
            Ev::Leave => {
                self.thumb = None;
                let ch = self.hover != Hit::None;
                self.hover = Hit::None;
                (None, ch)
            }
        }
    }

    fn is_cur(&self, k: usize) -> bool {
        self.d
            .cur
            .is_some_and(|c| self.pieces[k].what == What::Name(c))
    }

    pub(crate) fn draw(
        &self,
        cv: &mut Canvas<'_>,
        p: &Pal,
        text: &mut TextCache,
        icons: &mut IconCache,
    ) {
        let tk = &p.tk;
        let s = |v: f32| tk.s(v);
        let label = tk.font(Role::Label);
        let semi = tk.font(Role::LabelSemi);
        let small = tk.font(Role::Small);
        shadow(cv, p, self.card);
        body(cv, p, self.card);
        // La recherche.
        let r = self.field_r;
        rrect(cv, r.x, r.y, r.w, r.h, tk.r.ctl, p.sunk);
        rline(cv, r.x, r.y, r.w, r.h, tk.r.ctl, 1.0, p.accent);
        let z = s(12.0);
        let (ix, iy) = (r.x + s(8.0), (r.cy() - z * 0.5).round());
        icons.draw(cv, Icon::Search, ix, iy, z as u16, p.dim, false);
        let fr = R::new(r.x + s(20.0), r.y, r.w - s(44.0), r.h);
        draw_field_bare(cv, text, p, &self.field, fr, true, "Search");
        // Les croix : vider, fermer.
        for (r, h, z) in [
            (self.clear_r, Hit::Clear, s(9.0)),
            (self.close_r, Hit::Close, s(10.0)),
        ] {
            if r.w <= 0.0 {
                continue;
            }
            let hot = self.hover == h;
            if hot && h == Hit::Close {
                rrect(cv, r.x, r.y, r.w, r.h, tk.r.ctl, p.raised);
            }
            let c = if hot { p.bright } else { p.dim };
            let (gx, gy) = (r.x + (r.w - z) * 0.5, r.cy() - z * 0.5);
            glyph_ui(cv, icons, G_X, "", 3.0, gx, gy, z, c);
        }
        // Les gestes.
        for (k, a) in self.d.acts.iter().enumerate() {
            let r = self.acts[k];
            let hot = self.hover == Hit::Act(k);
            let bg = if hot { tk.hover(p.raised) } else { p.raised };
            let c = match a.on {
                true if hot => p.bright,
                true => p.text,
                false => p.faint,
            };
            if a.on {
                rrect(cv, r.x, r.y, r.w, r.h, tk.r.ctl, bg);
            }
            rline(cv, r.x, r.y, r.w, r.h, tk.r.ctl, 1.0, p.line);
            put(
                text,
                cv,
                semi,
                r.x,
                r.y,
                r.w,
                r.h,
                &a.text,
                c,
                Align::Center,
            );
        }
        // Les filets : sous la tete, au-dessus du pied, a droite des
        // categories.
        let (c, l) = (self.card, self.list);
        cv.fill_rect(c.x + 1.0, l.y - 1.0, c.w - 2.0, 1.0, p.line);
        if l.bottom() < c.bottom() - 1.0 {
            cv.fill_rect(c.x + 1.0, l.bottom(), c.w - 2.0, 1.0, p.line);
        }
        if l.x > c.x {
            cv.fill_rect(l.x, l.y, 1.0, l.h, p.line);
        }
        // Les categories.
        for (k, (r, cat, n)) in self.side.iter().enumerate() {
            let on = *cat == self.d.cat && self.words.is_empty();
            let hot = self.hover == Hit::Cat(k);
            if on || hot {
                let bg = if on { p.accent } else { p.raised };
                rrect(cv, r.x, r.y, r.w, r.h - s(2.0), tk.r.ctl, bg);
            }
            let (c, d) = if on {
                (p.on_accent, p.on_accent)
            } else {
                (p.text, p.faint)
            };
            let name = cat.map_or("All", |c| self.d.cats[c].as_str());
            let (x, w, h) = (r.x + s(8.0), r.w - s(16.0), r.h - s(2.0));
            put(
                text,
                cv,
                label,
                x,
                r.y,
                w - s(22.0),
                h,
                name,
                c,
                Align::Left,
            );
            let n = n.to_string();
            put(text, cv, small, x, r.y, w, h, &n, d, Align::Right);
        }
        // Les noms.
        if cv.push_clip(l.x + 1.0, l.y, l.w - 2.0, l.h) {
            for (k, pc) in self.pieces.iter().enumerate() {
                let r = self.at(pc.r);
                if r.bottom() < l.y || r.y > l.bottom() {
                    continue;
                }
                match pc.what {
                    What::Title(c) => {
                        let f = tk.font(Role::CapsSm);
                        let t = self.d.cats[c].to_uppercase();
                        let x = r.x + s(8.0);
                        put(text, cv, f, x, r.y, r.w, r.h, &t, p.dim, Align::Left);
                    }
                    What::Name(i) => {
                        let cur = self.d.cur == Some(i);
                        let sel = self.sel.is_some_and(|j| self.picks.get(j) == Some(&k));
                        let hot = self.hover == Hit::Name(k);
                        if cur || hot {
                            let bg = if cur { p.accent } else { p.raised };
                            rrect(cv, r.x, r.y, r.w, r.h, tk.r.ctl, bg);
                        }
                        if sel {
                            rline(cv, r.x, r.y, r.w, r.h, tk.r.ctl, 1.0, p.accent);
                        }
                        let c = if cur { p.on_accent } else { p.bright };
                        let (x, w) = (r.x + s(8.0), r.w - s(14.0));
                        let n = &self.d.items[i].name;
                        put(text, cv, label, x, r.y, w, r.h, n, c, Align::Left);
                    }
                    What::Nothing => {
                        put(
                            text,
                            cv,
                            label,
                            r.x,
                            r.y,
                            r.w,
                            r.h,
                            "No match",
                            p.dim,
                            Align::Center,
                        );
                    }
                }
            }
        }
        cv.pop_clip();
        if let Some((_, t)) = self.bar() {
            let hot = self.hover == Hit::Thumb || self.thumb.is_some();
            let c = p.text.fade(if hot { 0.35 } else { 0.2 });
            rrect(cv, t.x, t.y, t.w, t.h, t.w * 0.5, c);
        }
    }
}

#[cfg(test)]
mod tests;
