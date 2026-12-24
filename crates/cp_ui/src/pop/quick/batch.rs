//! LES LOTS dans le menu rapide (la maquette `FxBatch.dc.html`) : la bande
//! sous la recherche (ROLL et son nombre, Knobs, la reserve, l'histoire,
//! Keep) et les tuiles du lot present.
//!
//! Le tirage pioche dans ce que la liste montre (rien de choisi : nos
//! effets) ET que le caractere de ROLL accepte ([`crate::kinds`] ; les
//! marques de chaque ligne). Le menu ne tire rien lui-meme : il rend un
//! [`BatchOut`], l'appelant pose les effets et rend le nouvel etat
//! ([`Quick::set_batch`]).

use super::*;
use crate::kinds;

/// Une tuile : un effet du lot present.
#[derive(Clone, Debug, PartialEq)]
pub struct QuickTile {
    /// Son numero, rendu par ses gestes.
    pub uid: u32,
    pub name: String,
    pub glyph: Glyph,
    pub ours: bool,
    /// Garde : le de ne le change pas.
    pub lock: bool,
    /// Ses premiers boutons (0..1), en barres.
    pub bars: Vec<f32>,
}

/// L'etat des lots de la piste.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct QuickBatch {
    /// Combien d'effets un tirage pose.
    pub count: u8,
    /// Les boutons se tirent aussi.
    pub knobs: bool,
    /// Le caractere de ROLL (0..2).
    pub kind: u8,
    pub tiles: Vec<QuickTile>,
    /// Le rang du lot present (0 d'abord ; aucun : ils ont tous quitte la
    /// chaine) et combien l'histoire en garde.
    pub at: Option<usize>,
    pub of: usize,
}

/// Les effets d'un lot, au plus.
pub const BATCH_MAX: u8 = 8;
/// Les tuiles d'une rangee.
const COLS: usize = 4;

/// Une marque de caractere, au bout d'une ligne.
const MARK_W: f32 = 24.0;

const G_DIE: &str = "M4 4h16v16H4zM9 9h.2M15 15h.2M15 9h.2M9 15h.2";
const G_LOCKED: &str = "M5 11h14v9H5zM8 11V8a4 4 0 0 1 8 0v3";
const G_OPEN: &str = "M5 11h14v9H5zM8 11V8a4 4 0 0 1 7.6-1.8";
const G_PLUS: &str = "M4 12h16M12 4v16";
const G_MINUS: &str = "M4 12h16";
const G_PREV: &str = "M15 6l-6 6 6 6";
const G_NEXT: &str = "M9 6l6 6-6 6";
const G_BIN: &str = "M4 7h16M9 7V4h6v3M6 7l1 14h10l1-14";

/// La geometrie de la bande et des tuiles.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Geo {
    pub(super) strip: R,
    roll: R,
    less: R,
    more: R,
    kinds: [R; 3],
    /// Les trois noms tiennent (sinon le nom du choisi seul).
    named: bool,
    knobs: R,
    pool: R,
    prev: R,
    num: R,
    next: R,
    drop: R,
    keep: R,
    pub(super) tiles: R,
}

impl Quick {
    /// Le nouvel etat des lots (apres un tirage, un Ctrl+Z). Vrai : il a
    /// change.
    pub(crate) fn set_batch(&mut self, b: Option<QuickBatch>) -> bool {
        let ch = self.d.batch != b;
        if ch {
            let k = |b: &Option<QuickBatch>| b.as_ref().map(|b| b.kind);
            let other = k(&self.d.batch) != k(&b);
            self.d.batch = b;
            self.dirty = true;
            self.mark_lot();
            if other {
                self.sort_kind();
            }
        }
        ch
    }

    /// Le caractere present tire cet effet (sans lot : la question ne se
    /// pose pas).
    pub(super) fn of_kind(&self, i: usize) -> bool {
        match (&self.d.batch, self.d.items.get(i)) {
            (Some(b), Some(it)) => it.rolls && it.kinds >> b.kind & 1 != 0,
            _ => false,
        }
    }

    /// Range la liste pour le caractere present : ses effets d'abord.
    pub(super) fn sort_kind(&mut self) {
        self.first = (0..self.d.items.len()).map(|i| self.of_kind(i)).collect();
    }

    /// Les effets du lot present, dans la liste.
    pub(super) fn mark_lot(&mut self) {
        let tiles = self.d.batch.as_ref().map_or(&[][..], |b| &b.tiles);
        let on = |it: &QuickItem| tiles.iter().any(|t| t.ours == it.ours && t.name == it.name);
        self.in_lot = self.d.items.iter().map(on).collect();
    }

    /// La marque de la ligne `li` sous `x` (`right` : le bord des lignes).
    pub(super) fn mark_at(&self, li: usize, right: f32, x: f32) -> Option<u8> {
        self.d.batch.as_ref()?;
        let Line::Row { it } = self.lines[li] else {
            return None;
        };
        if !self.d.items[it as usize].rolls {
            return None;
        }
        let w = self.s(MARK_W);
        let k = ((x - (right - self.s(26.0) - 3.0 * w)) / w).floor();
        (0.0..3.0).contains(&k).then_some(k as u8)
    }

    /// Les trois marques d'une ligne, a gauche de `right` ; rend leur bord
    /// gauche. Un effet qu'aucun lot ne tire garde sa place vide.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn marks_draw(
        &self,
        cv: &mut Canvas<'_>,
        p: &Pal,
        icons: &mut IconCache,
        item: &QuickItem,
        k: usize,
        right: f32,
        r: R,
    ) -> f32 {
        let Some(b) = &self.d.batch else {
            return right;
        };
        let (w, h) = (self.s(MARK_W), self.s(22.0));
        let x0 = right - 3.0 * w;
        if !item.rolls {
            return x0;
        }
        let z = self.s(12.0);
        for m in 0..3u8 {
            let on = item.kinds >> m & 1 != 0;
            let hot = self.hover == Hit::Mark(k, m);
            let c = R::new(x0 + w * m as f32, (r.cy() - h * 0.5).round(), w, h);
            let bg = match (on && m == b.kind, hot) {
                (true, false) => Some(p.accent.fade(0.18)),
                (true, true) => Some(p.accent.fade(0.30)),
                (false, true) => Some(p.raised),
                _ => None,
            };
            if let Some(bg) = bg {
                rrect(cv, c.x + 1.0, c.y, c.w - 2.0, c.h, p.tk.r.chip, bg);
            }
            let fg = match (on, m == b.kind) {
                (true, true) => p.accent,
                (true, false) => p.text,
                _ if hot => p.dim,
                _ => p.faint,
            };
            let (gx, gy) = (c.x + (c.w - z) * 0.5, c.cy() - z * 0.5);
            kinds::draw(cv, icons, m as usize, gx, gy, z, 2.8, fg);
        }
        x0
    }

    /// Ce que dit le pied sur un caractere ou une marque.
    pub(super) fn kind_hint(&self) -> Option<(&'static [&'static str], &'static str)> {
        const IN: [&str; 3] = ["In Musical", "In Sound design", "In Apocalypse"];
        const OUT: [&str; 3] = ["Not in Musical", "Not in Sound design", "Not in Apocalypse"];
        match self.hover {
            Hit::Kind(k) => Some((&["Click"], kinds::TIPS[k as usize])),
            Hit::Mark(r, m) => {
                let on = self.d.items[self.item_at(r)?].kinds >> m & 1 != 0;
                let w = if on { &IN } else { &OUT };
                Some((&["Click"], w[m as usize]))
            }
            _ => None,
        }
    }

    /// Ce que le tirage peut prendre (`Quick::rebuild`) : la reserve, et son
    /// nom.
    pub(super) fn rebuild_pool(&mut self) {
        let (mut ids, mut txt) = (Vec::new(), String::new());
        if !self.picks.is_empty() {
            for &(s, g) in &self.picks {
                let list = match s {
                    Sec::Ours => &self.ours_g,
                    _ if self.d.by_vendor => &self.vend_g,
                    _ => &self.type_g,
                };
                ids.extend(list.get(g as usize).into_iter().flatten().copied());
                if !txt.is_empty() {
                    txt.push_str(" + ");
                }
                txt.push_str(self.group_of(s, g).map_or("", |x| x.label.as_str()));
            }
        } else if self.pick == Pick::All && self.words.is_empty() && self.nots.is_empty() {
            ids.extend(self.ours_g.iter().flatten().copied());
            txt.push_str("Ours");
        } else {
            for &li in &self.rows {
                if let Line::Row { it } = self.lines[li as usize] {
                    ids.push(it);
                }
            }
            match self.pick {
                Pick::All => {
                    txt = format!("\u{201c}{}\u{201d}", self.field.text.trim());
                }
                Pick::Sec(s) => txt.push_str(match s {
                    Sec::Recent => "Recent",
                    Sec::Ours => "Ours",
                    Sec::Third => "Third-party",
                    Sec::Fav => "Favorites",
                }),
                Pick::Group(s, g) => {
                    txt.push_str(self.group_of(s, g).map_or("", |x| x.label.as_str()));
                }
            }
        }
        // Chacun une fois (un recent est aussi dans sa famille) ; ni
        // instrument ni chaine ; ce que le caractere accepte.
        let mut seen = vec![false; self.d.items.len()];
        ids.retain(|&i| {
            let i = i as usize;
            self.d.items[i].rolls && !std::mem::replace(&mut seen[i], true)
        });
        self.pool_all = ids.len() as u32;
        if self.d.batch.is_some() {
            ids.retain(|&i| self.of_kind(i as usize));
        }
        self.pool = ids;
        self.pool_txt = txt;
    }

    /// Les numeros de la reserve.
    pub(crate) fn pool_ids(&mut self) -> Vec<u32> {
        if self.dirty {
            self.rebuild();
        }
        self.pool
            .iter()
            .map(|&i| self.d.items[i as usize].id)
            .collect()
    }

    pub(crate) fn pool_name(&mut self) -> &str {
        if self.dirty {
            self.rebuild();
        }
        &self.pool_txt
    }

    /// Pose la bande et les tuiles sous `y` ; rend ou commence le corps.
    pub(super) fn batch_layout(&mut self, th: &Theme, text: &mut TextCache, x: f32, y: f32) -> f32 {
        let Some(bt) = &self.d.batch else {
            self.bt = Geo::default();
            return y;
        };
        let tk = Tokens::of(th);
        let s = |v: f32| th.s(v);
        let w = self.card.w;
        let mut g = Geo {
            strip: R::new(x, y, w, s(40.0)),
            ..Geo::default()
        };
        let cy = g.strip.cy();
        let at = |x: f32, w: f32, h: f32| R::new(x, (cy - h * 0.5).round(), w, h);
        let (g6, b24) = (s(6.0), s(24.0));
        g.roll = at(x + s(8.0), s(96.0), s(28.0));
        g.less = at(g.roll.right() + g6, b24, b24);
        g.more = at(g.less.right() - 1.0, b24, b24);
        let lf = tk.font(Role::LabelSemi);
        // De droite a gauche : Keep, la corbeille, l'histoire ; ce qui reste
        // au nom de la reserve.
        let mut right = x + w - g6;
        if bt.of > 0 {
            let kw = (text.measure_t(lf.font, "Keep", lf.track) + s(20.0)).ceil();
            g.keep = at(right - kw, kw, b24);
            g.drop = at(g.keep.x - g6 - b24, b24, b24);
            g.next = at(g.drop.x - g6 - b24, b24, b24);
            g.num = at(g.next.x - s(44.0), s(44.0), b24);
            g.prev = at(g.num.x - b24, b24, b24);
            right = g.prev.x;
        }
        // Les trois caracteres, avec leurs noms si la bande est large (le
        // choisi garde le sien), puis Knobs.
        let nm: Vec<f32> = kinds::NAMES
            .iter()
            .map(|n| text.measure_t(lf.font, n, lf.track).ceil())
            .collect();
        let knw = (text.measure_t(lf.font, "Knobs", lf.track) + s(16.0)).ceil();
        let (bare, x0) = (s(28.0), g.more.right() + g6);
        let full = |k: usize| s(8.0) + s(12.0) + s(6.0) + nm[k] + s(8.0);
        let all: f32 = (0..3).map(full).sum();
        g.named = x0 + all + g6 + knw + g6 + s(96.0) <= right - g6;
        let mut kx = x0;
        for (k, r) in g.kinds.iter_mut().enumerate() {
            let w = if g.named || k == bt.kind as usize {
                full(k)
            } else {
                bare
            };
            *r = at(kx, w, b24);
            kx = r.right() - 1.0;
        }
        g.knobs = at(kx + 1.0 + g6, knw, b24);
        let px = g.knobs.right() + g6;
        g.pool = R::new(px, y, (right - g6 - px).max(0.0), g.strip.h);
        let mut end = g.strip.bottom();
        if !bt.tiles.is_empty() {
            let rows = bt.tiles.len().div_ceil(COLS) as f32;
            let h = s(12.0) + rows * s(44.0) + (rows - 1.0) * s(4.0) + 1.0;
            g.tiles = R::new(x, end, w, h);
            end += h;
        }
        self.bt = g;
        end
    }

    /// Le rectangle de la tuile `i`, et celui de son de.
    pub(super) fn tile_r(&self, i: usize) -> (R, R) {
        let t = self.bt.tiles;
        let (gap, h) = (self.s(4.0), self.s(44.0));
        let iw = t.w - 2.0 * self.s(8.0);
        let w = ((iw - gap * (COLS as f32 - 1.0)) / COLS as f32).floor();
        let r = R::new(
            t.x + self.s(8.0) + (w + gap) * (i % COLS) as f32,
            t.y + self.s(6.0) + (h + gap) * (i / COLS) as f32,
            w,
            h,
        );
        let (dw, dh, m) = (self.s(20.0), self.s(18.0), self.s(3.0));
        (r, R::new(r.right() - m - dw, r.bottom() - m - dh, dw, dh))
    }

    /// Ce que la bande ou les tuiles ont sous (x, y) ; aucune : ailleurs.
    pub(super) fn batch_hit(&self, x: f32, y: f32) -> Option<Hit> {
        let bt = self.d.batch.as_ref()?;
        let g = &self.bt;
        if g.tiles.has(x, y) {
            for (i, t) in bt.tiles.iter().enumerate() {
                let (r, die) = self.tile_r(i);
                if die.has(x, y) {
                    return Some(Hit::TileDie(t.uid));
                }
                if r.has(x, y) {
                    return Some(Hit::Tile(t.uid));
                }
            }
            return Some(Hit::Body);
        }
        if !g.strip.has(x, y) {
            return None;
        }
        let all = [
            (g.roll, Hit::Roll),
            (g.less, Hit::Less),
            (g.more, Hit::More),
            (g.kinds[0], Hit::Kind(0)),
            (g.kinds[1], Hit::Kind(1)),
            (g.kinds[2], Hit::Kind(2)),
            (g.knobs, Hit::Knobs),
            (g.prev, Hit::Prev),
            (g.next, Hit::Next),
            (g.drop, Hit::Drop),
            (g.keep, Hit::Keep),
        ];
        let hit = all.into_iter().find(|(r, _)| r.has(x, y));
        Some(hit.map_or(Hit::Body, |h| h.1))
    }

    /// Un clic de la bande ou d'une tuile.
    pub(super) fn batch_down(&mut self, h: Hit, mods: Mods) -> Option<Out> {
        let out = match h {
            Hit::Roll => return self.batch_roll(),
            Hit::TileDie(uid) => {
                let ids = self.pool_ids();
                if ids.is_empty() {
                    return None;
                }
                BatchOut::One(uid, ids)
            }
            Hit::Tile(uid) if mods.alt => BatchOut::Remove(uid),
            Hit::Tile(uid) => BatchOut::Lock(uid),
            Hit::Less => return self.batch_count(-1),
            Hit::More => return self.batch_count(1),
            Hit::Knobs => {
                let b = self.d.batch.as_mut()?;
                b.knobs = !b.knobs;
                BatchOut::Knobs(b.knobs)
            }
            Hit::Kind(k) => {
                let b = self.d.batch.as_mut()?;
                if b.kind == k {
                    return None;
                }
                b.kind = k;
                self.dirty = true;
                self.sort_kind();
                BatchOut::Kind(k)
            }
            Hit::Prev if self.can_go(-1) => BatchOut::Go(-1),
            Hit::Next if self.can_go(1) => BatchOut::Go(1),
            Hit::Drop => BatchOut::Drop,
            Hit::Keep => BatchOut::Keep,
            _ => return None,
        };
        Some(Out::Batch(out))
    }

    /// Y a-t-il un lot de ce cote ? (Aucun present : celui qu'on a quitte.)
    fn can_go(&self, d: i32) -> bool {
        let Some(b) = &self.d.batch else {
            return false;
        };
        match b.at {
            Some(i) if d < 0 => i > 0,
            Some(i) => i + 1 < b.of,
            None => b.of > 0,
        }
    }

    /// Un lot neuf, dans ce que la liste montre.
    pub(super) fn batch_roll(&mut self) -> Option<Out> {
        self.d.batch.as_ref()?;
        let ids = self.pool_ids();
        (!ids.is_empty()).then_some(Out::Batch(BatchOut::Roll(ids)))
    }

    /// Un effet de plus ou de moins au prochain tirage.
    pub(super) fn batch_count(&mut self, d: i32) -> Option<Out> {
        let b = self.d.batch.as_mut()?;
        let n = (b.count as i32 + d).clamp(1, BATCH_MAX as i32) as u8;
        (n != b.count).then(|| {
            b.count = n;
            Out::Batch(BatchOut::Count(n))
        })
    }

    /// La souris est-elle sur le nombre (ROLL, - et +) ? La molette le
    /// change.
    pub(super) fn on_count(&self, x: f32, y: f32) -> bool {
        let g = &self.bt;
        self.d.batch.is_some() && [g.roll, g.less, g.more].iter().any(|r| r.has(x, y))
    }

    pub(super) fn batch_draw(
        &self,
        cv: &mut Canvas<'_>,
        p: &Pal,
        th: &Theme,
        text: &mut TextCache,
        icons: &mut IconCache,
    ) {
        let Some(bt) = &self.d.batch else { return };
        let tk = &p.tk;
        let c = &tk.c;
        let s = |v: f32| th.s(v);
        let g = &self.bt;
        let st = g.strip;
        cv.fill_rect(st.x + 1.0, st.y, st.w - 2.0, st.h, p.head);
        cv.fill_rect(st.x + 1.0, st.bottom() - 1.0, st.w - 2.0, 1.0, p.line);
        let mid = |r: R, k: f32| (r.x + (r.w - k) * 0.5, r.y + (r.h - k) * 0.5);
        let lf = tk.font(Role::LabelSemi);

        // ROLL n : l'accent plein ; rien a tirer, eteint.
        let live = !self.pool.is_empty();
        let (bg, fg) = match (live, self.hover == Hit::Roll) {
            (false, _) => (p.raised, p.disabled),
            (true, false) => (p.accent, p.on_accent),
            (true, true) => (c.accent_hover, p.on_accent),
        };
        let r = g.roll;
        rrect(cv, r.x, r.y, r.w, r.h, tk.r.ctl, bg);
        let bf = tk.font(Role::Strong);
        let mut word = [0u8; 6];
        word[..5].copy_from_slice(b"ROLL ");
        word[5] = b'0' + bt.count.clamp(1, 9);
        let word = std::str::from_utf8(&word).unwrap_or("ROLL");
        let (k, ww) = (s(13.0), text.measure_t(bf.font, word, bf.track));
        let x0 = (r.x + (r.w - k - s(6.0) - ww) * 0.5).round();
        let kd = bt.kind as usize;
        kinds::draw(cv, icons, kd, x0, r.cy() - k * 0.5, k, 3.0, fg);
        put(
            text,
            cv,
            bf,
            x0 + k + s(6.0),
            r.y,
            ww + s(2.0),
            r.h,
            word,
            fg,
            Align::Left,
        );

        // - et +, Knobs.
        let btn = |cv: &mut Canvas<'_>, r: R, co: Corners, on: bool, hit: Hit| -> Color {
            let hot = self.hover == hit;
            let bg = match (on, hot) {
                (true, false) => p.accent,
                (true, true) => c.accent_hover,
                (false, false) => p.raised,
                (false, true) => tk.hover(p.raised),
            };
            rrect_c(cv, r.x, r.y, r.w, r.h, tk.r.ctl, co, bg);
            rline_c(cv, r.x, r.y, r.w, r.h, tk.r.ctl, 1.0, co, p.line);
            if on { p.on_accent } else { p.text }
        };
        let k = s(10.0);
        for (r, path, first, hit, can) in [
            (g.less, G_MINUS, true, Hit::Less, bt.count > 1),
            (g.more, G_PLUS, false, Hit::More, bt.count < BATCH_MAX),
        ] {
            let fg = btn(cv, r, Corners::seg(first, !first), false, hit);
            let (gx, gy) = mid(r, k);
            let fg = if can { fg } else { p.disabled };
            glyph_ui(cv, icons, path, "", 3.0, gx, gy, k, fg);
        }
        let z = s(12.0);
        for (i, r) in g.kinds.iter().copied().enumerate() {
            let on = i == kd;
            let co = Corners::seg(i == 0, i == 2);
            let fg = btn(cv, r, co, on, Hit::Kind(i as u8));
            if !(g.named || on) {
                let (gx, gy) = mid(r, z);
                kinds::draw(cv, icons, i, gx, gy, z, 2.8, fg);
                continue;
            }
            let gx = r.x + s(8.0);
            kinds::draw(cv, icons, i, gx, r.cy() - z * 0.5, z, 2.8, fg);
            let tx = gx + z + s(6.0);
            let tw = r.right() - tx;
            let name = kinds::NAMES[i];
            put(text, cv, lf, tx, r.y, tw, r.h, name, fg, Align::Left);
        }
        let r = g.knobs;
        let fg = btn(cv, r, Corners::ALL, bt.knobs, Hit::Knobs);
        put(text, cv, lf, r.x, r.y, r.w, r.h, "Knobs", fg, Align::Center);

        // La reserve : d'ou le tirage pioche, et combien.
        let r = g.pool;
        if r.w >= s(48.0) {
            let k = s(11.0);
            glyph_ui(cv, icons, G_HOUSE, "", 2.6, r.x, r.cy() - k * 0.5, k, p.dim);
            let f = tk.font(Role::Label);
            let num = Num::of(self.pool.len() as u32, self.pool_all);
            let nw = text.measure_t(f.font, num.as_str(), f.track).ceil() + 1.0;
            let tx = r.x + k + s(5.0);
            let tw = (text.measure_t(f.font, &self.pool_txt, f.track).ceil() + 1.0)
                .min(r.right() - tx - s(5.0) - nw)
                .max(0.0);
            let y = r.y;
            put(
                text,
                cv,
                f,
                tx,
                y,
                tw,
                r.h,
                &self.pool_txt,
                p.text,
                Align::Left,
            );
            let nx = tx + tw + s(5.0);
            put(
                text,
                cv,
                f,
                nx,
                y,
                nw,
                r.h,
                num.as_str(),
                p.dim,
                Align::Left,
            );
        }

        // L'histoire, la corbeille, Keep.
        if bt.of > 0 {
            let k = s(10.0);
            for (r, path, first, hit, d) in [
                (g.prev, G_PREV, true, Hit::Prev, -1),
                (g.next, G_NEXT, false, Hit::Next, 1),
            ] {
                btn(cv, r, Corners::seg(first, !first), false, hit);
                let (gx, gy) = mid(r, k);
                let fg = if self.can_go(d) { p.bright } else { p.disabled };
                glyph_ui(cv, icons, path, "", 3.2, gx, gy, k, fg);
            }
            let r = g.num;
            cv.fill_rect(r.x, r.y, r.w, r.h, p.sunk);
            cv.fill_rect(r.x, r.y, r.w, 1.0, p.line);
            cv.fill_rect(r.x, r.bottom() - 1.0, r.w, 1.0, p.line);
            let t = at_text(bt.at, bt.of);
            let f = tk.font(Role::Label);
            put(text, cv, f, r.x, r.y, r.w, r.h, &t, p.bright, Align::Center);
            let r = g.drop;
            let hot = self.hover == Hit::Drop;
            if hot {
                rrect(cv, r.x, r.y, r.w, r.h, tk.r.ctl, p.raised);
            }
            let k = s(12.0);
            let (gx, gy) = mid(r, k);
            let fg = if hot { p.bright } else { p.text };
            glyph_ui(cv, icons, G_BIN, "", 2.4, gx, gy, k, fg);
            let r = g.keep;
            btn(cv, r, Corners::ALL, false, Hit::Keep);
            put(
                text,
                cv,
                lf,
                r.x,
                r.y,
                r.w,
                r.h,
                "Keep",
                p.bright,
                Align::Center,
            );
        }
        self.tiles_draw(cv, p, th, text, icons, bt);
    }

    /// Les tuiles : le signe et le nom, ses boutons en barres, le cadenas, le
    /// de.
    fn tiles_draw(
        &self,
        cv: &mut Canvas<'_>,
        p: &Pal,
        th: &Theme,
        text: &mut TextCache,
        icons: &mut IconCache,
        bt: &QuickBatch,
    ) {
        if bt.tiles.is_empty() {
            return;
        }
        let tk = &p.tk;
        let s = |v: f32| th.s(v);
        let b = self.bt.tiles;
        cv.fill_rect(b.x + 1.0, b.y, b.w - 2.0, b.h, th.rp.tr_div);
        cv.fill_rect(b.x + 1.0, b.bottom() - 1.0, b.w - 2.0, 1.0, p.line);
        for (i, t) in bt.tiles.iter().enumerate() {
            let (r, die) = self.tile_r(i);
            let hot = self.hover == Hit::Tile(t.uid);
            let bg = match (t.lock, hot) {
                (true, false) => p.accent.fade(0.16),
                (true, true) => p.accent.fade(0.24),
                (false, false) => p.raised,
                (false, true) => tk.hover(p.raised),
            };
            let ring = if t.lock { p.accent } else { p.line };
            rrect(cv, r.x, r.y, r.w, r.h, tk.r.ctl, bg);
            rline(cv, r.x, r.y, r.w, r.h, tk.r.ctl, 1.0, ring);
            let k = s(12.0);
            let (gs, _, gw) = t.glyph.path();
            let gx = r.x + s(8.0);
            let gy = r.y + s(7.0);
            let gc = if t.ours { p.accent } else { p.dim };
            glyph_ui(cv, icons, gs, "", gw, gx, gy, k, gc);
            let nx = gx + k + s(6.0);
            put(
                text,
                cv,
                tk.font(Role::Strong),
                nx,
                r.y + s(5.0),
                (r.right() - s(6.0) - nx).max(0.0),
                s(16.0),
                &t.name,
                p.bright,
                Align::Left,
            );
            // Un bouton, une barre ; Knobs eteint : grises.
            let (bw, bh) = (s(4.0), s(10.0));
            let by = r.bottom() - s(7.0) - bh;
            let bc = if bt.knobs { p.accent } else { p.dim };
            for (j, v) in t.bars.iter().enumerate() {
                let bx = gx + s(6.0) * j as f32;
                if bx + bw > die.x - s(20.0) {
                    break;
                }
                cv.fill_rect(bx, by, bw, bh, tk.c.tick.fade(0.6));
                let h = (bh * v.clamp(0.0, 1.0)).round();
                cv.fill_rect(bx, by + bh - h, bw, h, bc);
            }
            let k = s(11.0);
            let lx = die.x - s(20.0) + (s(20.0) - k) * 0.5;
            let ly = die.y + (die.h - k) * 0.5;
            let (path, lc) = match (t.lock, hot) {
                (true, _) => (G_LOCKED, p.accent),
                (false, true) => (G_OPEN, p.bright),
                (false, false) => (G_OPEN, p.dim),
            };
            glyph_ui(cv, icons, path, "", 2.6, lx, ly, k, lc);
            let hot = self.hover == Hit::TileDie(t.uid);
            if hot {
                rrect(cv, die.x, die.y, die.w, die.h, tk.r.chip, tk.c.select);
            }
            let dx = die.x + (die.w - k) * 0.5;
            let dc = if hot { p.bright } else { p.text };
            glyph_ui(cv, icons, G_DIE, "", 3.0, dx, ly, k, dc);
        }
    }
}

/// « 3 / 5 » ; aucun lot present : un tiret.
pub fn at_text(at: Option<usize>, of: usize) -> String {
    match at {
        Some(i) => format!("{} / {of}", i + 1),
        None => format!("\u{2013} / {of}"),
    }
}
