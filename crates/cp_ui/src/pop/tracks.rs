//! La liste des pistes : la choisir, par son nom, son numero, sa couleur.
//! Un champ deja actif (on tape, elle filtre), les pistes de haut en bas, le
//! retrait des dossiers, puis « New track » qui ne defile pas.
//!
//! - A l'ouverture, la piste presente est choisie : fleche et Entree partent
//!   d'elle.
//! - A droite, en colonnes : armee, muette, solo, et la marque de celles qui
//!   ont une WorkStation.
//! - Seules les lignes visibles se dessinent, rien ne s'alloue en dessinant.

use cp_gfx::text::{Align, TextCache};
use cp_gfx::{Canvas, Color};

use super::{Out, Pal, R, body, draw_field_bare, put, shadow};
use crate::paint::{rline, rrect};
use crate::tokens::Role;
use crate::{Button, Ev, Icon, IconCache, TextField, Theme, Tokens, vk};

const W: f32 = 300.0;
const HEAD: f32 = 38.0;
const ROW: f32 = 24.0;
const FOOT: f32 = 33.0;
/// Les lignes qu'on veut voir d'un coup, si la fenetre le permet.
const SEE: usize = 16;
/// Le retrait d'un niveau de dossier.
const STEP: f32 = 12.0;

/// Ce que rend « New track » ([`Out::Pick`]).
pub const NEW_TRACK: u32 = u32::MAX;

/// Une piste de la liste.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrackRow {
    /// Ce que son choix rend ([`Out::Pick`]).
    pub id: u32,
    /// Son numero (0 : la maitre, qui n'en a pas).
    pub num: u32,
    pub name: String,
    pub color: Option<Color>,
    /// Les dossiers qui la contiennent.
    pub depth: u8,
    pub folder: bool,
    /// Elle a une WorkStation.
    pub ws: bool,
    pub armed: bool,
    pub muted: bool,
    pub solo: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hit {
    None,
    Body,
    Field,
    Clear,
    /// Une piste (son rang parmi celles montrees).
    Row(usize),
    New,
    Thumb,
}

#[derive(Clone, Debug)]
pub(crate) struct Tracks {
    rows: Vec<TrackRow>,
    /// Ce que la recherche lit : « 5 bass ».
    hays: Vec<String>,
    cur: Option<u32>,
    pub(crate) field: TextField,
    /// Les pistes qui repondent (des rangs de `rows`).
    shown: Vec<usize>,
    /// Le rang choisi parmi elles ; `shown.len()` : « New track ».
    sel: Option<usize>,
    reveal: bool,
    scroll: f32,
    scale: f32,
    pub(crate) card: R,
    field_r: R,
    clear_r: R,
    list: R,
    new_r: R,
    hover: Hit,
    thumb: Option<(f32, f32)>,
    /// Sans « New track » : on choisit ce qu'on regarde, on ne cree rien.
    pub(crate) no_new: bool,
}

impl Tracks {
    pub(crate) fn new(rows: Vec<TrackRow>, cur: Option<u32>) -> Tracks {
        let hays = rows
            .iter()
            .map(|t| match t.num {
                0 => t.name.to_lowercase(),
                n => format!("{n} {}", t.name.to_lowercase()),
            })
            .collect();
        let mut me = Tracks {
            rows,
            hays,
            cur,
            field: TextField::default(),
            shown: Vec::new(),
            sel: None,
            reveal: false,
            scroll: 0.0,
            scale: 1.0,
            card: R::default(),
            field_r: R::default(),
            clear_r: R::default(),
            list: R::default(),
            new_r: R::default(),
            hover: Hit::None,
            thumb: None,
            no_new: false,
        };
        me.filter();
        me
    }

    /// Ce qui repond : tous les mots, dans le nom ou le numero. Un numero
    /// tape en entier choisit sa piste ; sinon la premiere ; sans recherche,
    /// la piste presente.
    fn filter(&mut self) {
        let words: Vec<String> = self
            .field
            .text
            .split_whitespace()
            .map(str::to_lowercase)
            .collect();
        self.shown = (0..self.rows.len())
            .filter(|i| words.iter().all(|w| self.hays[*i].contains(w.as_str())))
            .collect();
        let at = |f: &dyn Fn(&TrackRow) -> bool| self.shown.iter().position(|i| f(&self.rows[*i]));
        self.sel = if words.is_empty() {
            at(&|t| Some(t.id) == self.cur)
        } else {
            let n: Option<u32> = self.field.text.trim().parse().ok();
            n.filter(|n| *n > 0)
                .and_then(|n| at(&|t| t.num == n))
                .or((!self.shown.is_empty()).then_some(0))
        };
        self.scroll = 0.0;
        self.reveal = true;
    }

    pub(crate) fn pasted(&mut self) {
        self.filter();
    }

    /// Les noms montres, dans l'ordre.
    pub(crate) fn names(&self) -> Vec<String> {
        self.shown
            .iter()
            .map(|i| self.rows[*i].name.clone())
            .collect()
    }

    fn total(&self) -> f32 {
        self.shown.len().max(1) as f32 * self.row_h()
    }

    /// Le pied (« New track »), s'il y en a un.
    fn foot(&self) -> f32 {
        if self.no_new { 2.0 } else { FOOT }
    }

    /// Le dernier choix des fleches.
    fn last(&self) -> usize {
        let n = self.shown.len();
        if self.no_new { n.saturating_sub(1) } else { n }
    }

    fn row_h(&self) -> f32 {
        (ROW * self.scale).round()
    }

    pub(crate) fn layout(&mut self, th: &Theme, w: f32, h: f32, at: (f32, f32)) {
        self.scale = th.scale;
        let s = |v: f32| th.s(v);
        let m = s(6.0);
        let bw = s(W).min((w - 2.0 * m).max(s(160.0)));
        // Sa hauteur est celle de toutes les pistes : elle ne saute pas
        // quand on tape. Elle prend la place qui reste dessous, sinon elle
        // remonte.
        let n = self.rows.len().clamp(1, SEE) as f32;
        let foot = self.foot();
        let want = s(HEAD) + n * s(ROW) + s(4.0) + s(foot);
        let least = s(HEAD + foot + 4.0) + 3.0 * s(ROW);
        let bh = want
            .min((h - at.1 - m).max(least))
            .min((h - 2.0 * m).max(least))
            .round();
        let x = at.0.clamp(m, (w - bw - m).max(m)).round();
        let y = at.1.clamp(m, (h - bh - m).max(m)).round();
        self.card = R::new(x, y, bw, bh);
        let fh = s(24.0);
        self.field_r = R::new(x + s(7.0), y + s(7.0), bw - s(14.0), fh);
        self.clear_r = if self.field.text.is_empty() {
            R::default()
        } else {
            R::new(self.field_r.right() - fh, self.field_r.y, fh, fh)
        };
        self.new_r = if self.no_new {
            R::default()
        } else {
            R::new(
                x + s(4.0),
                y + bh - s(FOOT) + s(4.0),
                bw - s(8.0),
                s(FOOT) - s(8.0),
            )
        };
        let top = y + s(HEAD);
        self.list = R::new(x, top, bw, y + bh - s(foot) - s(2.0) - top);
        let span = (self.total() - self.list.h).max(0.0);
        if std::mem::take(&mut self.reveal) {
            if let Some(k) = self.sel.filter(|k| *k < self.shown.len()) {
                let rh = self.row_h();
                let (a, b) = (k as f32 * rh, (k + 1) as f32 * rh);
                if a < self.scroll {
                    self.scroll = a;
                } else if b > self.scroll + self.list.h {
                    self.scroll = b - self.list.h;
                }
            }
        }
        self.scroll = self.scroll.clamp(0.0, span).round();
    }

    /// La barre de defilement : la course, le curseur.
    fn bar(&self) -> Option<(R, R)> {
        let (total, l) = (self.total(), self.list);
        if total <= l.h + 0.5 {
            return None;
        }
        let w = (6.0 * self.scale).round();
        let track = R::new(l.right() - w - 2.0, l.y + 2.0, w, l.h - 4.0);
        let h = (track.h * l.h / total).max(20.0 * self.scale);
        let y = track.y + (track.h - h) * self.scroll / (total - l.h);
        Some((track, R::new(track.x, y, w, h)))
    }

    /// La ligne `k`, a l'ecran.
    fn row_r(&self, k: usize) -> R {
        let rh = self.row_h();
        let pad = (4.0 * self.scale).round();
        let bar = if self.bar().is_some() {
            (8.0 * self.scale).round()
        } else {
            0.0
        };
        R::new(
            self.list.x + pad,
            self.list.y + k as f32 * rh - self.scroll,
            self.list.w - 2.0 * pad - bar,
            rh,
        )
    }

    /// Ou cliquer pour choisir la piste `id` (les essais) : elle est montree.
    pub(crate) fn spot(&self, id: u32) -> Option<(f32, f32)> {
        let (r, want) = if id == NEW_TRACK {
            (self.new_r, Hit::New)
        } else {
            let k = self.shown.iter().position(|i| self.rows[*i].id == id)?;
            (self.row_r(k), Hit::Row(k))
        };
        let (x, y) = (r.x + r.w * 0.5, r.cy());
        (self.hit_at(x, y) == want).then_some((x, y))
    }

    fn hit_at(&self, x: f32, y: f32) -> Hit {
        if !self.card.has(x, y) {
            return Hit::None;
        }
        for (r, h) in [
            (self.clear_r, Hit::Clear),
            (self.field_r, Hit::Field),
            (self.new_r, Hit::New),
        ] {
            if r.has(x, y) {
                return h;
            }
        }
        if !self.list.has(x, y) {
            return Hit::Body;
        }
        if self.bar().is_some_and(|(_, t)| t.has(x, y)) {
            return Hit::Thumb;
        }
        let k = ((y - self.list.y + self.scroll) / self.row_h()).floor() as usize;
        if k < self.shown.len() {
            Hit::Row(k)
        } else {
            Hit::Body
        }
    }

    fn pick(&self, k: usize) -> Option<Out> {
        if k == self.shown.len() {
            return (!self.no_new).then_some(Out::Pick(NEW_TRACK));
        }
        Some(Out::Pick(self.rows[*self.shown.get(k)?].id))
    }

    pub(crate) fn event(&mut self, ev: &Ev) -> (Option<Out>, bool) {
        match ev {
            Ev::Move { x, y, .. } => {
                if let Some((my, s0)) = self.thumb {
                    if let Some((track, t)) = self.bar() {
                        let span = self.total() - self.list.h;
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
            Ev::Down { x, y, b, .. } => {
                let h = self.hit_at(*x, *y);
                if h == Hit::None {
                    return (Some(Out::Closed), false);
                }
                if *b != Button::Left {
                    return (None, false);
                }
                match h {
                    Hit::Clear => {
                        self.field.clear();
                        self.filter();
                        (None, true)
                    }
                    Hit::Row(k) => (self.pick(k), false),
                    Hit::New => (Some(Out::Pick(NEW_TRACK)), false),
                    Hit::Thumb => {
                        self.thumb = Some((*y, self.scroll));
                        (None, true)
                    }
                    _ => (None, false),
                }
            }
            Ev::Up { .. } => (None, self.thumb.take().is_some()),
            Ev::Wheel { x, y, dy, .. } => {
                let span = (self.total() - self.list.h).max(0.0);
                let to = (self.scroll - dy * 2.0 * self.row_h()).clamp(0.0, span);
                let ch = to != self.scroll;
                self.scroll = to;
                self.hover = self.hit_at(*x, *y);
                (None, ch)
            }
            Ev::Key { vk: k, mods, .. } => match *k {
                vk::ESCAPE if self.field.text.is_empty() => (Some(Out::Closed), false),
                vk::ESCAPE => {
                    self.field.clear();
                    self.filter();
                    (None, true)
                }
                vk::RETURN => (self.sel.and_then(|k| self.pick(k)), false),
                vk::DOWN | vk::UP => {
                    let n = self.last();
                    self.sel = Some(match (self.sel, *k == vk::DOWN) {
                        (None, true) => 0,
                        (None, false) => n,
                        (Some(i), true) => (i + 1).min(n),
                        (Some(i), false) => i.saturating_sub(1),
                    });
                    self.reveal = true;
                    (None, true)
                }
                vk::TAB => (None, false),
                _ => match self.field.key(*k, *mods) {
                    crate::textfield::Edit::Changed => {
                        self.filter();
                        (None, true)
                    }
                    crate::textfield::Edit::Moved => (None, true),
                    crate::textfield::Edit::None => (None, false),
                },
            },
            Ev::Char(c) => {
                if !c.is_control() && self.field.char(*c) == crate::textfield::Edit::Changed {
                    self.filter();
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

    pub(crate) fn draw(
        &self,
        cv: &mut Canvas<'_>,
        p: &Pal,
        text: &mut TextCache,
        icons: &mut IconCache,
    ) {
        let tk = &p.tk;
        let s = |v: f32| tk.s(v);
        shadow(cv, p, self.card);
        body(cv, p, self.card);
        // La recherche.
        let r = self.field_r;
        rrect(cv, r.x, r.y, r.w, r.h, tk.r.ctl, p.sunk);
        rline(cv, r.x, r.y, r.w, r.h, tk.r.ctl, 1.0, p.accent);
        let mid = |r: R, z: u16| (r.cy() - z as f32 * 0.5).round();
        let z = tk.icon.lg;
        icons.draw(cv, Icon::Search, r.x + s(8.0), mid(r, z), z, p.dim, false);
        let fr = R::new(r.x + s(20.0), r.y, r.w - s(44.0), r.h);
        draw_field_bare(cv, text, p, &self.field, fr, true, "Name or number");
        if self.clear_r.w > 0.0 {
            let r = self.clear_r;
            let z = tk.icon.sm;
            let c = if self.hover == Hit::Clear {
                p.bright
            } else {
                p.dim
            };
            let x = (r.x + (r.w - z as f32) * 0.5).round();
            icons.draw(cv, Icon::X, x, mid(r, z), z, c, false);
        }
        // Les pistes.
        let l = self.list;
        if cv.push_clip(l.x + 1.0, l.y, l.w - 2.0, l.h) {
            let rh = self.row_h().max(1.0);
            let first = (self.scroll / rh).floor() as usize;
            let last = (((self.scroll + l.h) / rh).ceil() as usize).min(self.shown.len());
            for k in first..last {
                self.draw_row(cv, tk, p, text, icons, k);
            }
            if self.shown.is_empty() {
                let r = self.row_r(0);
                let f = tk.font(Role::Label);
                let c = Align::Center;
                put(text, cv, f, r.x, r.y, r.w, r.h, "No match", p.dim, c);
            }
        }
        cv.pop_clip();
        if let Some((_, t)) = self.bar() {
            let hot = self.hover == Hit::Thumb || self.thumb.is_some();
            let c = p.text.fade(if hot { 0.35 } else { 0.2 });
            rrect(cv, t.x, t.y, t.w, t.h, t.w * 0.5, c);
        }
        if self.no_new {
            return;
        }
        // « New track », sous un filet.
        let r = self.new_r;
        let y = r.y - s(4.0);
        cv.fill_rect(l.x + 1.0, y, l.w - 2.0, 1.0, p.line);
        let sel = self.sel == Some(self.shown.len());
        let hot = self.hover == Hit::New;
        if sel || hot {
            let c = if sel { p.accent } else { p.hover };
            rrect(cv, r.x, r.y, r.w, r.h, tk.r.ctl, c);
        }
        let c = match (sel, hot) {
            (true, _) => p.on_accent,
            (_, true) => p.bright,
            _ => p.text,
        };
        let z = tk.icon.lg;
        icons.draw(cv, Icon::Plus, r.x + s(8.0), mid(r, z), z, c, false);
        let f = tk.font(Role::Body);
        let (x, w) = (r.x + s(28.0), r.w - s(36.0));
        put(text, cv, f, x, r.y, w, r.h, "New track", c, Align::Left);
    }

    fn draw_row(
        &self,
        cv: &mut Canvas<'_>,
        tk: &Tokens,
        p: &Pal,
        text: &mut TextCache,
        icons: &mut IconCache,
        k: usize,
    ) {
        let s = |v: f32| tk.s(v);
        let t = &self.rows[self.shown[k]];
        let r = self.row_r(k);
        let sel = self.sel == Some(k);
        let hot = self.hover == Hit::Row(k);
        let cur = self.cur == Some(t.id);
        // Choisie au clavier : l'accent plein ; la piste presente : cernee
        // d'accent quand la fleche l'a quittee.
        if sel {
            rrect(cv, r.x, r.y, r.w, r.h, tk.r.ctl, p.accent);
        } else if cur {
            let c = p.bg.mix(p.accent, if hot { 0.24 } else { 0.16 });
            rrect(cv, r.x, r.y, r.w, r.h, tk.r.ctl, c);
            rline(cv, r.x, r.y, r.w, r.h, tk.r.ctl, 1.0, p.accent.fade(0.6));
        } else if hot {
            rrect(cv, r.x, r.y, r.w, r.h, tk.r.ctl, p.hover);
        }
        let ink = |c: Color| if sel { p.on_accent } else { c };
        let mid = |z: f32| (r.cy() - z * 0.5).round();
        // Sa couleur.
        let ch = s(14.0);
        let x = r.x + s(5.0);
        let c = t.color.unwrap_or(tk.c.tick);
        rrect(cv, x, mid(ch), s(5.0), ch, tk.r.cell, c);
        // Son numero, cale a droite de sa colonne.
        let f = tk.font(Role::Label);
        if t.num > 0 {
            let n = t.num.to_string();
            let (x, w) = (r.x + s(13.0), s(22.0));
            put(text, cv, f, x, r.y, w, r.h, &n, ink(p.dim), Align::Right);
        }
        // De droite a gauche : la WorkStation, solo, muette, armee.
        let mut right = r.right() - s(6.0);
        let z = tk.icon.lg;
        if t.ws {
            let x = right - z as f32;
            let c = ink(p.accent);
            icons.draw(cv, Icon::SlidersVertical, x, mid(z as f32), z, c, false);
        }
        right -= z as f32 + s(8.0);
        let f = tk.font(Role::SmallBold);
        let col = s(11.0);
        for (on, l, c) in [(t.solo, "S", tk.c.warn), (t.muted, "M", p.dim)] {
            right -= col;
            if on {
                let a = Align::Center;
                put(text, cv, f, right, r.y, col, r.h, l, ink(c), a);
            }
            right -= s(2.0);
        }
        right -= col;
        if t.armed {
            let (cx, rr) = (right + col * 0.5, 3.0 * tk.scale);
            cv.fill_circle(cx, r.cy(), rr, ink(p.danger));
        }
        // Son nom, en retrait de ses dossiers (pas quand on cherche : ses
        // parents ne sont plus la pour le dire).
        let mut x = r.x + s(43.0);
        if self.field.text.trim().is_empty() {
            x += t.depth.min(6) as f32 * s(STEP);
        }
        if t.folder {
            let c = ink(p.dim);
            icons.draw(cv, Icon::Folder, x, mid(z as f32), z, c, false);
            x += z as f32 + s(6.0);
        }
        let f = tk.font(if cur { Role::Strong } else { Role::Body });
        let c = ink(if t.muted && !cur { p.dim } else { p.bright });
        let w = (right - s(4.0) - x).max(0.0);
        put(text, cv, f, x, r.y, w, r.h, &t.name, c, Align::Left);
    }
}

#[cfg(test)]
mod tests;
