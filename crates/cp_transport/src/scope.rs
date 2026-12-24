//! Le son du master dans la barre : son spectre, son image stereo, sa sonie.
//! Dans la place libre, contre les modules : ce qui manque de place s'en va
//! d'abord (la sonie, puis l'image stereo), rien d'autre ne bouge.
//!
//! Il bouge a chaque image : [`Transport::draw_scope`] ne repeint que lui.

use cp_gfx::Canvas;
use cp_gfx::Color;
use cp_gfx::text::{Align, Font, TextCache};
use cp_scope::mini::Mini;
use cp_ui::pop::R;
use cp_ui::{Theme, Tokens};

use crate::skin::Skin;
use crate::{Hit, Transport, TunerMode, slot_width};

/// Ce que le module nourrit : ce qui se dessine, et la sonie (LUFS).
#[derive(Debug, Default)]
pub struct ScopeSlot {
    pub mini: Mini,
    pub lufs: Option<f32>,
}

/// Le spectre : sa largeur de la maquette, la plus petite.
const BARS: f32 = 240.0;
const BARS_MIN: f32 = 90.0;
const LUFS: f32 = 78.0;

/// Ou tombe chaque morceau (largeurs nulles : absent).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Slots {
    pub whole: R,
    pub bars: R,
    pub gonio: R,
    pub lufs: R,
}

/// Les morceaux qui tiennent dans `room` px, finissant en `end`.
fn slots(room: f32, end: f32, y: f32, h: f32, s: f32) -> Option<Slots> {
    let px = |v: f32| (v * s).round();
    let (gap, lw) = (px(6.0), px(LUFS));
    let (gonio, lufs) = match room - px(BARS_MIN) {
        r if r >= h + lw + 2.0 * gap => (true, true),
        r if r >= h + gap => (true, false),
        r if r >= 0.0 => (false, false),
        _ => return None,
    };
    let mut x = end;
    let mut take = |on: bool, w: f32| {
        if !on {
            return R::default();
        }
        x -= w;
        let r = R::new(x, y, w, h);
        x -= gap;
        r
    };
    let lufs = take(lufs, lw);
    let gonio = take(gonio, h);
    let used = end - x;
    let w = (room - used).min(px(BARS)).floor();
    let bars = R::new(x - w, y, w, h);
    Some(Slots {
        whole: R::new(bars.x, y, end - bars.x, h),
        bars,
        gonio,
        lufs,
    })
}

impl Transport {
    /// Pose le son du master entre `x` et `end` ; rend la fin de ce qui reste.
    pub(crate) fn place_scope(&mut self, th: &Theme, x: f32, end: f32, y: f32, h: f32) -> f32 {
        self.scope_at = None;
        if self.scope.is_none() {
            return end;
        }
        // L'accordeur a demande sa place : il passe avant.
        let tuner = if self.tuner_mode == TunerMode::Slot {
            slot_width(th.scale) + th.s(16.0)
        } else {
            0.0
        };
        let room = end - x - th.s(10.0) - tuner;
        let Some(at) = slots(room, end, y, h, th.scale) else {
            return end;
        };
        let w = at.whole;
        self.scope_at = Some(at);
        self.push(Hit::Scope, w.x, w.y, w.w, w.h);
        (w.x - th.s(10.0)).round()
    }

    /// Ou il est (apres un dessin de la barre).
    pub fn scope_rect(&self) -> Option<(f32, f32, f32, f32)> {
        self.scope_at
            .map(|a| (a.whole.x, a.whole.y, a.whole.w, a.whole.h))
    }

    /// Le dessine, lui seul, son fond compris.
    pub fn draw_scope(
        &mut self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        th: &Theme,
        sk: Option<&Skin>,
    ) {
        let (Some(at), Some(sc)) = (self.scope_at, self.scope.take()) else {
            return;
        };
        let tk = Tokens::of(th);
        let (bg, ink, dim, on, face) = match sk {
            Some(k) => (k.bg, k.text, k.text_dim, k.on, k.face),
            None => (th.bar, th.text, th.text_dim, th.accent, 1),
        };
        let w = at.whole;
        cv.fill_rect(w.x, w.y, w.w, w.h, bg);
        // Le fond des afficheurs du transport (l'image du theme, s'il l'a).
        for b in [at.bars, at.gonio] {
            if b.w > 0.0 {
                match sk {
                    Some(k) => self.field(cv, th, k, Hit::Scope, b.x, b.y, b.w, b.h),
                    None => cv.fill_round_rect(b.x, b.y, b.w, b.h, th.s(3.0), th.field),
                }
            }
        }
        let inset = |b: R, m: f32| R::new(b.x + m, b.y + m, b.w - 2.0 * m, b.h - 2.0 * m);
        let m = th.s(2.0).round();
        sc.mini.bars(cv, &tk, inset(at.bars, m), None);
        if at.gonio.w > 0.0 {
            sc.mini.gonio(cv, &tk, inset(at.gonio, 1.0), on);
        }
        if at.lufs.w > 0.0 {
            let (big, small) = (
                Font::new(face, th.s(13.0) as u16, 700),
                Font::new(0, th.s(10.0) as u16, 400),
            );
            let t = sc
                .lufs
                .map_or("-".into(), |v| format!("{v:.1}").replace('-', "\u{2212}"));
            let u = text.measure(small, "LUFS").ceil();
            let b = at.lufs;
            // Le nombre finit toujours au meme endroit : l'unite ne bouge pas.
            let nx = b.w - u - th.s(4.0);
            put(
                cv,
                text,
                big,
                R::new(b.x, b.y, nx, b.h),
                &t,
                ink,
                Align::Right,
            );
            let r = R::new(b.x + b.w - u, b.y + th.s(1.0), u + 1.0, b.h);
            put(cv, text, small, r, "LUFS", dim, Align::Left);
        }
        self.scope = Some(sc);
    }
}

fn put(cv: &mut Canvas<'_>, t: &mut TextCache, f: Font, r: R, s: &str, c: Color, a: Align) {
    t.draw_in(cv, f, r.x, r.y, r.w, r.h, s, c, a);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_place_du_son_du_master() {
        let at = |room| slots(room, 1000.0, 3.0, 28.0, 1.0);
        let full = at(400.0).unwrap();
        assert_eq!(
            (full.bars.w, full.gonio.w, full.lufs.w),
            (240.0, 28.0, 78.0)
        );
        assert_eq!(full.lufs.right(), 1000.0);
        // Moins de place : le spectre retrecit, puis la sonie, puis l'image.
        let a = at(250.0).unwrap();
        assert!(a.bars.w < 240.0 && a.bars.w >= BARS_MIN && a.lufs.w > 0.0);
        let b = at(180.0).unwrap();
        assert!(b.lufs.w == 0.0 && b.gonio.w > 0.0);
        let c = at(100.0).unwrap();
        assert!(c.gonio.w == 0.0 && c.bars.w >= BARS_MIN);
        assert_eq!(at(60.0), None);
        for room in 90..500 {
            let s = at(room as f32).unwrap();
            assert!(s.whole.w <= room as f32 + 0.01, "{room}");
            assert!(s.gonio.w == 0.0 || s.bars.right() < s.gonio.x);
        }
    }
}
