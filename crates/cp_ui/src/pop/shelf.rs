//! Le menu d'ajout de la Session (la maquette `SideChain.dc.html`, vue D) :
//! nos effets d'un regard, une rangee par famille, une oreille sur ceux qui
//! ecoutent une autre piste ; puis les tiers (les recents, les favoris, tous,
//! par sorte), leur editeur a droite.
//!
//! - Chercher estompe ce qui ne repond pas chez nous (chaque effet garde sa
//!   place) et ne garde chez les tiers que ce qui repond.
//! - « Sidechain » ne laisse que ce qui ecoute.
//! - Les fleches passent d'une reponse a l'autre, Entree la prend.
//!
//! Il lit les memes donnees que le menu rapide de la WorkStation
//! ([`QuickData`]) ; seul le regard change. Rien ne s'alloue en dessinant,
//! et seules les lignes visibles se dessinent.

use cp_gfx::text::{Align, TextCache};
use cp_gfx::{Canvas, Color};

use super::quick::{G_STAR, G_X, Glyph, QuickData, QuickOut, draw_ear, glyph_ui};
use super::{Out, Pal, R, body, draw_field_bare, put, shadow};
use crate::paint::{rline, rrect};
use crate::tokens::{Role, shift};
use crate::{Button, Ev, Icon, IconCache, TextField, Theme, Tokens, vk};

const W: f32 = 450.0;
/// Les lignes de tiers qu'on veut voir d'un coup, si la fenetre le permet.
const SEE: f32 = 8.0;
/// Les tiers recents montres au plus.
const RECENT: usize = 4;
const HEAD: f32 = 38.0;
const ROW: f32 = 24.0;

/// Le nom court d'une de nos familles (d'un regard).
fn family(g: Glyph) -> Option<&'static str> {
    Some(match g {
        Glyph::Delay => "Space",
        Glyph::Distortion => "Dirt",
        Glyph::Pitch => "Pitch",
        Glyph::Rhythm => "Rhythm",
        Glyph::Stereo => "Stereo",
        _ => return None,
    })
}

#[derive(Clone, Debug, PartialEq)]
enum What {
    /// Une famille : son rang dans `ours`.
    Family(u16),
    /// Un des notres (son rang dans `items`).
    Chip(u32),
    /// Le filet et le titre d'une section des tiers.
    Title(&'static str),
    /// Une sorte de tiers.
    Kind(u16),
    /// Un tiers.
    Row(u32),
    /// Rien ne repond.
    Nothing,
}

/// Une chose posee dans le corps ; ses coordonnees sont celles du contenu
/// (le defilement s'ote au dessin).
#[derive(Clone, Debug, PartialEq)]
struct Piece {
    r: R,
    what: What,
    /// Elle repond a la recherche.
    on: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hit {
    None,
    Body,
    Field,
    Clear,
    Side,
    Close,
    /// Un effet (son rang dans `pieces`).
    Fx(usize),
    Star(usize),
    Thumb,
}

#[derive(Clone, Debug)]
pub(crate) struct Shelf {
    d: QuickData,
    pub(crate) field: TextField,
    words: Vec<String>,
    /// « Sidechain » : ne laisser que ce qui ecoute.
    side: bool,
    pieces: Vec<Piece>,
    /// Les effets qui repondent (des rangs de `pieces`), dans l'ordre.
    picks: Vec<usize>,
    /// Celui que les fleches ont choisi ; aucun tant qu'on ne cherche pas.
    sel: Option<usize>,
    reveal: bool,
    /// La hauteur du contenu.
    total: f32,
    scroll: f32,
    scale: f32,
    pub(crate) card: R,
    field_r: R,
    clear_r: R,
    side_r: R,
    close_r: R,
    list: R,
    hover: Hit,
    thumb: Option<(f32, f32)>,
}

impl Shelf {
    pub(crate) fn new(d: QuickData) -> Shelf {
        Shelf {
            d,
            field: TextField::default(),
            words: Vec::new(),
            side: false,
            pieces: Vec::new(),
            picks: Vec::new(),
            sel: None,
            reveal: false,
            total: 0.0,
            scroll: 0.0,
            scale: 1.0,
            card: R::default(),
            field_r: R::default(),
            clear_r: R::default(),
            side_r: R::default(),
            close_r: R::default(),
            list: R::default(),
            hover: Hit::None,
            thumb: None,
        }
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
        self.reveal = true;
    }

    pub(crate) fn pasted(&mut self) {
        self.query_changed();
    }

    fn answers(&self, i: usize) -> bool {
        let it = &self.d.items[i];
        (!self.side || it.hears) && self.words.iter().all(|w| it.hay.contains(w.as_str()))
    }

    /// Les noms qui repondent, dans l'ordre.
    pub(crate) fn shown(&mut self) -> Vec<String> {
        self.picks
            .iter()
            .filter_map(|k| match self.pieces[*k].what {
                What::Chip(i) | What::Row(i) => Some(self.d.items[i as usize].name.clone()),
                _ => None,
            })
            .collect()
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
        let bw = s(W).min((w - 2.0 * m).max(s(160.0)));
        // Le contenu.
        self.pieces.clear();
        let (x0, x1) = (s(8.0), bw - s(12.0));
        let (ch, gap) = (s(22.0), s(5.0));
        let chip_x = s(100.0).min(bw * 0.3);
        let f = tk.font(Role::Label);
        let mut y = s(6.0);
        for (g, _) in self.d.ours.iter().enumerate() {
            let head = self.pieces.len();
            let mut any = false;
            let mut x = chip_x;
            let y0 = y;
            for i in 0..self.d.items.len() {
                let it = &self.d.items[i];
                if !it.ours || it.group as usize != g {
                    continue;
                }
                let tw = text.measure_t(f.font, &it.name, f.track).ceil();
                let ear = if it.hears { s(14.0) } else { 0.0 };
                let cw = (tw + ear + s(16.0)).min(x1 - chip_x);
                if x > chip_x && x + cw > x1 {
                    x = chip_x;
                    y += ch + s(3.0);
                }
                let on = self.answers(i);
                any |= on;
                self.pieces.push(Piece {
                    r: R::new(x, y, cw, ch),
                    what: What::Chip(i as u32),
                    on,
                });
                x += cw + gap;
            }
            if self.pieces.len() == head {
                continue;
            }
            self.pieces.insert(
                head,
                Piece {
                    r: R::new(x0, y0, chip_x - x0 - s(4.0), ch),
                    what: What::Family(g as u16),
                    on: any,
                },
            );
            y += ch + s(5.0);
        }
        // Les tiers.
        let rows = |me: &mut Self, y: &mut f32, list: &[u32]| {
            for i in list {
                me.pieces.push(Piece {
                    r: R::new(s(4.0), *y, bw - s(12.0), s(ROW)),
                    what: What::Row(*i),
                    on: true,
                });
                *y += s(ROW);
            }
        };
        let title = |me: &mut Self, y: &mut f32, t: &'static str| {
            *y += s(4.0);
            me.pieces.push(Piece {
                r: R::new(0.0, *y, bw, s(24.0)),
                what: What::Title(t),
                on: true,
            });
            *y += s(24.0);
        };
        let third: Vec<u32> = (0..self.d.items.len())
            .filter(|i| !self.d.items[*i].ours && self.answers(*i))
            .map(|i| i as u32)
            .collect();
        let fam_h = y;
        if self.words.is_empty() {
            let recent: Vec<u32> = self
                .d
                .recent
                .iter()
                .map(|i| *i as u32)
                .filter(|i| third.binary_search(i).is_ok())
                .take(RECENT)
                .collect();
            let favs: Vec<u32> = third
                .iter()
                .copied()
                .filter(|i| self.d.items[*i as usize].fav)
                .collect();
            for (t, l) in [("RECENT", recent), ("FAVORITES", favs)] {
                if !l.is_empty() {
                    title(self, &mut y, t);
                    rows(self, &mut y, &l);
                }
            }
            if !third.is_empty() {
                title(self, &mut y, "THIRD-PARTY");
                for g in 0..self.d.types.len() {
                    let l: Vec<u32> = third
                        .iter()
                        .copied()
                        .filter(|i| self.d.items[*i as usize].group as usize == g)
                        .collect();
                    if l.is_empty() {
                        continue;
                    }
                    self.pieces.push(Piece {
                        r: R::new(x0, y, bw - 2.0 * x0, s(20.0)),
                        what: What::Kind(g as u16),
                        on: true,
                    });
                    y += s(20.0);
                    rows(self, &mut y, &l);
                }
            }
        } else if !third.is_empty() {
            title(self, &mut y, "THIRD-PARTY");
            rows(self, &mut y, &third);
        }
        self.picks = (0..self.pieces.len())
            .filter(|k| {
                let p = &self.pieces[*k];
                p.on && matches!(p.what, What::Chip(_) | What::Row(_))
            })
            .collect();
        if self.picks.is_empty() {
            self.pieces.push(Piece {
                r: R::new(0.0, y, bw, s(ROW)),
                what: What::Nothing,
                on: true,
            });
            y += s(ROW);
        }
        self.total = y + s(6.0);
        self.sel = match self.sel {
            Some(_) if self.picks.is_empty() => None,
            Some(k) => Some(k.min(self.picks.len() - 1)),
            None => None,
        };
        // La carte : nos familles et quelques tiers, bornee par la fenetre.
        // Sa hauteur ne saute pas quand on tape : le contenu qui raccourcit
        // laisse du vide.
        let want = s(HEAD) + fam_h + s(28.0) + SEE * s(ROW);
        let bh = want.min((h - 2.0 * m).max(s(120.0))).round();
        let x = at.0.clamp(m, (w - bw - m).max(m)).round();
        let y = at.1.clamp(m, (h - bh - m).max(m)).round();
        self.card = R::new(x, y, bw, bh);
        let (fy, fh) = (y + s(7.0), s(24.0));
        self.close_r = R::new(x + bw - s(7.0) - s(24.0), fy, s(24.0), fh);
        let f = tk.font(Role::LabelSemi);
        let sw = text.measure_t(f.font, "Sidechain", f.track).ceil() + s(34.0);
        self.side_r = R::new(self.close_r.x - s(6.0) - sw, fy, sw, fh);
        self.field_r = R::new(x + s(8.0), fy, self.side_r.x - s(6.0) - x - s(8.0), fh);
        self.clear_r = if self.field.text.is_empty() {
            R::default()
        } else {
            R::new(self.field_r.right() - fh, fy, fh, fh)
        };
        self.list = R::new(x, y + s(HEAD), bw, bh - s(HEAD) - 1.0);
        let span = (self.total - self.list.h).max(0.0);
        if std::mem::take(&mut self.reveal) {
            if let Some(p) = self.sel.map(|k| &self.pieces[self.picks[k]]) {
                let pad = s(6.0);
                if p.r.y - pad < self.scroll {
                    self.scroll = p.r.y - pad;
                } else if p.r.bottom() + pad > self.scroll + self.list.h {
                    self.scroll = p.r.bottom() + pad - self.list.h;
                }
            }
        }
        self.scroll = self.scroll.clamp(0.0, span).round();
    }

    /// La barre de defilement : la course, le curseur.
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

    /// Une chose du corps, a l'ecran.
    fn at(&self, r: R) -> R {
        R::new(self.list.x + r.x, self.list.y + r.y - self.scroll, r.w, r.h)
    }

    fn star_r(&self, r: R) -> R {
        let w = (20.0 * self.scale).round();
        R::new(r.right() - w, r.y, w, r.h)
    }

    fn hit_at(&self, x: f32, y: f32) -> Hit {
        if !self.card.has(x, y) {
            return Hit::None;
        }
        for (r, h) in [
            (self.clear_r, Hit::Clear),
            (self.field_r, Hit::Field),
            (self.side_r, Hit::Side),
            (self.close_r, Hit::Close),
        ] {
            if r.has(x, y) {
                return h;
            }
        }
        if !self.list.has(x, y) {
            return Hit::Body;
        }
        if let Some((_, t)) = self.bar() {
            if t.has(x, y) {
                return Hit::Thumb;
            }
        }
        for (k, p) in self.pieces.iter().enumerate() {
            let r = self.at(p.r);
            if !r.has(x, y) {
                continue;
            }
            return match p.what {
                What::Row(_) if self.star_r(r).has(x, y) => Hit::Star(k),
                What::Row(_) | What::Chip(_) => Hit::Fx(k),
                _ => Hit::Body,
            };
        }
        Hit::Body
    }

    fn pick(&self, k: usize) -> Option<Out> {
        match self.pieces.get(k)?.what {
            What::Chip(i) | What::Row(i) => Some(Out::Pick(self.d.items[i as usize].id)),
            _ => None,
        }
    }

    pub(crate) fn tip(&self) -> Option<(u32, String)> {
        match self.hover {
            Hit::Side => Some((1, "Only what can listen to another track".to_string())),
            Hit::Star(k) => Some((2 + k as u32, "Favorite".to_string())),
            _ => None,
        }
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
            Ev::Down { x, y, b, .. } => {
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
                    Hit::Side => {
                        self.side = !self.side;
                        self.scroll = 0.0;
                        (None, true)
                    }
                    Hit::Fx(k) => (self.pick(k), false),
                    Hit::Star(k) => {
                        let What::Row(i) = self.pieces[k].what else {
                            return (None, false);
                        };
                        let it = &mut self.d.items[i as usize];
                        it.fav = !it.fav;
                        (Some(Out::Quick(QuickOut::Fav(it.id, it.fav))), true)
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
                        .and_then(|k| self.pick(*k)),
                    false,
                ),
                vk::DOWN | vk::UP => {
                    let n = self.picks.len();
                    if n == 0 {
                        return (None, false);
                    }
                    self.sel = Some(match (self.sel, *k == vk::DOWN) {
                        (None, true) => 0,
                        (None, false) => n - 1,
                        (Some(i), true) => (i + 1).min(n - 1),
                        (Some(i), false) => i.saturating_sub(1),
                    });
                    self.reveal = true;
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

    pub(crate) fn draw(
        &self,
        cv: &mut Canvas<'_>,
        p: &Pal,
        th: &Theme,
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
        let z = s(12.0);
        icons.draw(
            cv,
            Icon::Search,
            r.x + s(8.0),
            (r.cy() - z * 0.5).round(),
            z as u16,
            p.dim,
            false,
        );
        let fr = R::new(r.x + s(20.0), r.y, r.w - s(44.0), r.h);
        draw_field_bare(cv, text, p, &self.field, fr, true, "Search");
        if self.clear_r.w > 0.0 {
            let r = self.clear_r;
            let z = s(9.0);
            let c = if self.hover == Hit::Clear {
                p.bright
            } else {
                p.dim
            };
            let (gx, gy) = (r.x + (r.w - z) * 0.5, r.cy() - z * 0.5);
            glyph_ui(cv, icons, G_X, "", 3.0, gx, gy, z, c);
        }
        // « Sidechain », la croix.
        let r = self.side_r;
        let hot = self.hover == Hit::Side;
        let bg = match (self.side, hot) {
            (true, false) => p.accent,
            (true, true) => tk.c.accent_hover,
            (false, false) => p.raised,
            (false, true) => tk.hover(p.raised),
        };
        rrect(cv, r.x, r.y, r.w, r.h, tk.r.ctl, bg);
        rline(cv, r.x, r.y, r.w, r.h, tk.r.ctl, 1.0, p.line);
        let c = if self.side { p.on_accent } else { p.bright };
        let z = s(11.0);
        draw_ear(cv, icons, r.x + s(9.0), r.cy() - z * 0.5, z, c);
        let f = tk.font(Role::LabelSemi);
        let tx = r.x + s(25.0);
        put(text, cv, f, tx, r.y, r.w, r.h, "Sidechain", c, Align::Left);
        let r = self.close_r;
        let hot = self.hover == Hit::Close;
        if hot {
            rrect(cv, r.x, r.y, r.w, r.h, tk.r.ctl, p.raised);
        }
        let z = s(10.0);
        let c = if hot { p.bright } else { p.text };
        let (gx, gy) = (r.x + (r.w - z) * 0.5, r.cy() - z * 0.5);
        glyph_ui(cv, icons, G_X, "", 3.0, gx, gy, z, c);

        let l = self.list;
        cv.fill_rect(l.x + 1.0, l.y - 1.0, l.w - 2.0, 1.0, p.line);
        if cv.push_clip(l.x + 1.0, l.y, l.w - 2.0, l.h) {
            for (k, pc) in self.pieces.iter().enumerate() {
                let r = self.at(pc.r);
                if r.bottom() >= l.y && r.y <= l.bottom() {
                    self.draw_piece(cv, p, th, text, icons, k, pc, r);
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

    #[allow(clippy::too_many_arguments)]
    fn draw_piece(
        &self,
        cv: &mut Canvas<'_>,
        p: &Pal,
        th: &Theme,
        text: &mut TextCache,
        icons: &mut IconCache,
        k: usize,
        pc: &Piece,
        r: R,
    ) {
        let tk = &p.tk;
        let s = |v: f32| tk.s(v);
        let label = tk.font(Role::Label);
        let small = tk.font(Role::Small);
        // Ce qui ne repond pas s'estompe et garde sa place.
        let dim = |c: Color| if pc.on { c } else { c.fade(0.28) };
        let sel = self.sel.is_some_and(|i| self.picks.get(i) == Some(&k));
        let hot = self.hover == Hit::Fx(k) || self.hover == Hit::Star(k);
        let mid = |z: f32| (r.cy() - z * 0.5).round();
        match pc.what {
            What::Family(g) => {
                let gr = &self.d.ours[g as usize];
                let z = s(12.0);
                gr.glyph.draw(cv, icons, r.x, mid(z), z, dim(p.accent));
                let x = r.x + s(18.0);
                let w = r.right() - x;
                let c = dim(p.text);
                let name = family(gr.glyph).unwrap_or(&gr.label);
                put(text, cv, label, x, r.y, w, r.h, name, c, Align::Left);
            }
            What::Chip(i) => {
                let it = &self.d.items[i as usize];
                let bg = if sel {
                    p.accent
                } else if hot {
                    shift(p.raised, 12)
                } else {
                    p.raised
                };
                rrect(cv, r.x, r.y, r.w, r.h, tk.r.ctl, dim(bg));
                rline(cv, r.x, r.y, r.w, r.h, tk.r.ctl, 1.0, dim(p.line));
                let c = dim(if sel { p.on_accent } else { p.bright });
                let x = r.x + s(8.0);
                let ear = if it.hears { s(14.0) } else { 0.0 };
                let w = r.w - s(15.0) - ear;
                put(text, cv, label, x, r.y, w, r.h, &it.name, c, Align::Left);
                if it.hears {
                    let z = s(10.0);
                    let c = dim(if sel { p.on_accent } else { p.accent });
                    draw_ear(cv, icons, r.right() - s(6.0) - z, mid(z), z, c);
                }
            }
            What::Title(t) => {
                cv.fill_rect(r.x + 1.0, r.y, r.w - 2.0, 1.0, p.line);
                let f = tk.font(Role::CapsSm);
                let x = r.x + s(8.0);
                put(text, cv, f, x, r.y, r.w, r.h, t, p.dim, Align::Left);
            }
            What::Kind(g) => {
                let gr = &self.d.types[g as usize];
                put(
                    text,
                    cv,
                    small,
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    &gr.label,
                    p.faint,
                    Align::Left,
                );
            }
            What::Row(i) => {
                let it = &self.d.items[i as usize];
                if sel || hot {
                    let c = if sel { p.accent } else { p.raised };
                    rrect(cv, r.x, r.y, r.w, r.h, tk.r.ctl, c);
                }
                let (c, d) = if sel {
                    (p.on_accent, p.on_accent)
                } else {
                    (p.bright, p.dim)
                };
                let z = s(11.0);
                let g = if it.glyph == Glyph::Instrument {
                    Glyph::Instrument
                } else {
                    Glyph::Plug
                };
                g.draw(cv, icons, r.x + s(6.0), mid(z), z, d);
                // A droite : l'etoile, l'editeur, l'oreille.
                let st = self.star_r(r);
                if it.fav || hot {
                    let z = s(11.0);
                    let c = match (sel, it.fav) {
                        (true, _) => p.on_accent,
                        (_, true) => th.star,
                        _ => p.faint,
                    };
                    let x = st.x + (st.w - z) * 0.5;
                    if it.fav {
                        glyph_ui(cv, icons, "", G_STAR, 0.0, x, mid(z), z, c);
                    } else {
                        glyph_ui(cv, icons, G_STAR, "", 2.0, x, mid(z), z, c);
                    }
                }
                let mut right = st.x - s(2.0);
                let vw =
                    (text.measure_t(small.font, &it.tag, small.track).ceil() + 1.0).min(r.w * 0.4);
                right -= vw;
                put(
                    text,
                    cv,
                    small,
                    right,
                    r.y,
                    vw,
                    r.h,
                    &it.tag,
                    d,
                    Align::Left,
                );
                if it.hears {
                    let z = s(10.0);
                    right -= z + s(7.0);
                    let c = if sel { p.on_accent } else { p.accent };
                    draw_ear(cv, icons, right, mid(z), z, c);
                }
                let x = r.x + s(24.0);
                let w = (right - s(6.0) - x).max(0.0);
                put(text, cv, label, x, r.y, w, r.h, &it.name, c, Align::Left);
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

#[cfg(test)]
mod tests;
