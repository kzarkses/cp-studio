//! LES HUIT AXES DE ROLL portent leur reglage (demande de Cedric du
//! 2026-12-23 : « plus proches des boutons dans PAD, pas devoir aller dans un
//! menu en haut »).
//!
//! - LA PASTILLE ecrit son reglage a droite de son nom (« P 3–8 », « MO
//!   25 % ») et le trace en bas. Un clic l'arme, la tirer regle (P, B, R : la
//!   borne haute ; BY, MO : la part ; Maj : fin).
//! - SA CARTE (clic droit), posee contre elle : les deux bornes ou la part,
//!   ce qui n'est qu'a lui (XY : jamais X et Y ensemble ; MO : ce qui se
//!   tire d'une forme neuve), la tirer tout de suite, l'armer, elle seule,
//!   toutes. Un double-clic sur le curseur : comme au premier jour.
//!
//! Le menu Settings de la fenetre n'a plus de section ROLL : chaque reglage
//! n'est qu'a un endroit.

use cp_fxc::roll::{AXES, Axis, AxisOp, Dial};
use cp_fxc::rollall::Op;
use cp_gfx::Canvas;
use cp_gfx::text::{Align, TextCache};
use cp_ui::paint::{rline, rrect};
use cp_ui::{Button, Icon, Mods, Tokens};

use crate::build::{B, Chip, F, Look};
use crate::draw::put;
use crate::rollui::{Left, RLook, Right, Slide, SliderKind, roll_item};
use crate::{Act, Ctl, Data, Drag, R, View};

/// Les controles de la carte (`Ctl::RollPop`), apres ceux des reglages.
pub mod ax {
    pub const FIRST: u16 = 100;
    pub const DIAL: u16 = 100;
    pub const NOW: u16 = 101;
    pub const ARM: u16 = 102;
    pub const ONLY: u16 = 103;
    pub const ALL: u16 = 104;
    pub const EXCLUSIVE: u16 = 105;
    /// + 0 forme, 1 vitesse, 2 division, 3 phase.
    pub const SHAPE: u16 = 110;
}

/// La carte d'un axe, ouverte : lequel, la case de sa pastille.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AxisCard {
    pub axis: u8,
    pub at: R,
}

/// Une pastille tiree (`Drag::Axis`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AxisDrag {
    pub axis: u8,
    pub x0: f32,
    pub y0: f32,
    /// Son reglage au depart.
    pub dial: Option<Dial>,
    pub moved: bool,
}

/// La course de la main pour tout le reglage (px).
const THROW: f32 = 160.0;

impl View {
    /// Un appui : une pastille se prend (un clic au lacher, sinon elle se
    /// regle), son clic droit ouvre sa carte, la carte garde les siens.
    /// `None` : pas pour les axes.
    pub(crate) fn axis_press(
        &mut self,
        c: &Ctl,
        x: f32,
        y: f32,
        b: Button,
        dbl: bool,
        mods: Mods,
    ) -> Option<Option<Act>> {
        if let Some(card) = self.roll.axis {
            let mine = match c {
                Ctl::RollPop(i) => *i >= ax::FIRST,
                Ctl::RollCard(m) => *m,
                _ => false,
            };
            if mine {
                return Some(match (c, b) {
                    (Ctl::RollPop(i), Button::Left) => self.card_press(card, *i, x, dbl, mods),
                    _ => None,
                });
            }
            self.roll.axis = None;
            self.mark();
            // Le clic droit d'une autre pastille ouvre sa carte ; tout autre
            // appui la ferme et s'arrete la.
            if !(b == Button::Right && matches!(c, Ctl::RollAxis(_))) {
                return Some(Some(Act::Changed));
            }
        }
        let Ctl::RollAxis(i) = *c else {
            return None;
        };
        let a = *AXES.get(i as usize)?;
        match b {
            Button::Right => {
                let at = self.item_at(x, y).map(|it| it.r)?;
                self.roll.menu = None;
                self.modpop = None;
                self.roll.axis = Some(AxisCard { axis: i, at });
                self.mark();
                Some(Some(Act::Changed))
            }
            Button::Left => {
                let dial = self.roll.dials[i as usize];
                debug_assert!(dial.is_some() || !has_dial(a));
                self.drag = Some(Drag::Axis(AxisDrag {
                    axis: i,
                    x0: x,
                    y0: y,
                    dial,
                    moved: false,
                }));
                Some(None)
            }
            _ => None,
        }
    }

    /// Une pastille tiree : vers la droite ou vers le haut, plus.
    pub(crate) fn axis_drag(&mut self, mut g: AxisDrag, x: f32, y: f32, mods: Mods) -> Option<Act> {
        let (dx, dy) = (x - g.x0, g.y0 - y);
        if !g.moved && dx.abs().max(dy.abs()) <= 3.0 * self.scale {
            self.drag = Some(Drag::Axis(g));
            return None;
        }
        // Le seuil passe, la course part de la main (jamais un saut).
        if !g.moved {
            (g.x0, g.y0, g.moved) = (x, y, true);
            self.drag = Some(Drag::Axis(g));
            return None;
        }
        let a = *AXES.get(g.axis as usize)?;
        let k = if mods.shift { 0.1 } else { 1.0 };
        let d = ((dx + dy) / (THROW * self.scale) * k) as f64;
        let (lo, hi) = match g.dial {
            Some(Dial::Span(lo, hi)) => {
                let hi = (hi + d).clamp(0.0, 1.0);
                (lo.min(hi), hi)
            }
            Some(Dial::Part(v)) => (0.0, (v + d).clamp(0.0, 1.0)),
            None => {
                self.drag = Some(Drag::Axis(g));
                return None;
            }
        };
        self.drag = Some(Drag::Axis(g));
        Some(Act::Roll(Op::Axis(AxisOp::Dial(a, lo, hi))))
    }

    fn card_press(&mut self, card: AxisCard, i: u16, x: f32, dbl: bool, mods: Mods) -> Option<Act> {
        let a = *AXES.get(card.axis as usize)?;
        let op = match i {
            ax::DIAL if dbl => AxisOp::Reset(a),
            ax::DIAL => {
                let r = self.rect_of(&Ctl::RollPop(ax::DIAL))?;
                let t = crate::rollui::along(r, x);
                let (which, other, v0) = match self.roll.dials[card.axis as usize]? {
                    Dial::Part(v) => (2, 0.0, v),
                    // Bornes confondues : le cote de la main decide.
                    Dial::Span(lo, hi) if (hi - lo).abs() < 1e-6 && t < lo => (0, hi, lo),
                    Dial::Span(lo, hi) if (t - lo).abs() < (t - hi).abs() => (0, hi, lo),
                    Dial::Span(lo, hi) => (1, lo, hi),
                };
                let what = Slide::Axis { a, which, other };
                let fine = mods.shift.then_some((x, v0));
                self.drag = Some(Drag::RollSlide { what, r, fine });
                return self.roll_slide(what, r, x, fine);
            }
            ax::NOW => {
                self.roll.axis = None;
                self.mark();
                return Some(Act::RollAxis(card.axis));
            }
            ax::ARM => AxisOp::Arm(a),
            ax::ONLY => AxisOp::Only(a),
            ax::ALL => AxisOp::All,
            ax::EXCLUSIVE => AxisOp::Exclusive,
            i if (ax::SHAPE..ax::SHAPE + 4).contains(&i) => AxisOp::Shape((i - ax::SHAPE) as u8),
            _ => return None,
        };
        Some(Act::Roll(Op::Axis(op)))
    }
}

fn has_dial(a: Axis) -> bool {
    !matches!(a, Axis::Xy | Axis::Invert | Axis::Order)
}

/// La borne d'un curseur de la carte tiree a `t` : elle pousse l'autre
/// jamais, s'arrete contre elle.
pub(crate) fn dial_op(a: Axis, which: u8, other: f64, t: f64) -> Act {
    let (lo, hi) = match which {
        0 => (t.min(other), other),
        1 => (other, t.max(other)),
        _ => (0.0, t),
    };
    Act::Roll(Op::Axis(AxisOp::Dial(a, lo, hi)))
}

/// Une pastille : son nom, son reglage quand la place le permet, son trait.
pub(crate) fn chip(b: &mut B, v: &View, d: &Data, r: R, i: usize) {
    let tk = b.tk;
    let a = AXES[i];
    let lw = tk.text_w(F::SmallBold, a.chip());
    let full = d.roll.dial_text(a);
    let bare = full.trim_end_matches(" %").to_string();
    let room = r.w - 2.0 * tk.s(6.0) - lw - tk.s(4.0);
    let value = [full, bare]
        .into_iter()
        .find(|t| tk.text_w(F::Small, t) <= room)
        .unwrap_or_default();
    let what = match a {
        Axis::Params => " · drag: how many",
        Axis::Bases | Axis::Ranges => " · drag: how far",
        Axis::Bypass | Axis::Mods => " · drag: how often",
        _ => "",
    };
    roll_item(
        b,
        r,
        Ctl::RollAxis(i as u8),
        RLook::Axis {
            label: a.chip(),
            value,
            dial: d.roll.dial(a),
            on: d.roll.armed[i],
            lit: v.roll.axis.is_some_and(|c| c.axis as usize == i),
            idle: d.roll.idle(a),
        },
        &format!(
            "{}{}\nClick: arm{what} · right-click: settings",
            a.tip(),
            idle_tip(d, a)
        ),
    );
}

/// Un axe arme, a zero : ce que ROLL n'en fera pas.
fn idle_tip(d: &Data, a: Axis) -> &'static str {
    match a {
        _ if !d.roll.idle(a) => "",
        Axis::Ranges => "\nAt 0: linked knobs will not move",
        Axis::Mods => "\nAt 0: nothing gets linked",
        _ => "\nAt 0: nothing gets bypassed",
    }
}

/// Dessine une pastille. `idle` : armee mais a zero, un contour et son zero
/// en orange au lieu du plein (elle ne fera rien).
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_chip(
    cv: &mut Canvas<'_>,
    text: &mut TextCache,
    tk: &Tokens,
    r: R,
    hov: bool,
    label: &str,
    value: &str,
    dial: Option<Dial>,
    on: bool,
    lit: bool,
    idle: bool,
) {
    let c = &tk.c;
    let rr = tk.r.chip;
    let (bg, fg, dim) = if idle {
        let bg = if hov { tk.hover(c.raised) } else { c.raised };
        (bg, c.accent, c.warn)
    } else if on {
        let bg = if hov { c.accent_hover } else { c.accent };
        (bg, c.on_accent, c.on_accent.fade(0.8))
    } else {
        let bg = if hov { tk.hover(c.raised) } else { c.raised };
        (bg, if hov { c.bright } else { c.text }, c.dim)
    };
    rrect(cv, r.x, r.y, r.w, r.h, rr, bg);
    let line = match (lit, idle) {
        (true, _) => c.bright,
        (_, true) => c.accent,
        _ => c.seam,
    };
    rline(cv, r.x, r.y, r.w, r.h, rr, 1.0, line);
    let bar = tk.s(2.0).round().max(1.0);
    let foot = if dial.is_some() { bar } else { 0.0 };
    let th = r.h - foot;
    let px = tk.s(6.0);
    // Trop etroite pour un reglage ecrit (le noeud ROLL de PATCH) : le nom
    // au milieu ; sinon tous les noms du meme cote.
    let mid = r.w < tk.s(44.0);
    put(
        text,
        cv,
        tk.font(F::SmallBold),
        r.x + if mid { 0.0 } else { px },
        r.y,
        r.w - if mid { 0.0 } else { px },
        th,
        label,
        fg,
        if mid { Align::Center } else { Align::Left },
    );
    if !value.is_empty() {
        put(
            text,
            cv,
            tk.font(F::Small),
            r.x,
            r.y,
            r.w - px,
            th,
            value,
            dim,
            Align::Right,
        );
    }
    let Some(dial) = dial else { return };
    let (lo, hi) = match dial {
        Dial::Span(lo, hi) => (lo, hi),
        Dial::Part(v) => (0.0, v),
    };
    let (x0, w) = (r.x + tk.s(4.0), r.w - 2.0 * tk.s(4.0));
    let y = (r.bottom() - bar - tk.s(2.0)).round();
    let (rail, fill) = if idle {
        (c.warn.fade(0.45), c.warn)
    } else if on {
        (c.on_accent.fade(0.22), c.on_accent.fade(0.85))
    } else {
        (c.seam, c.tick)
    };
    cv.fill_rect(x0, y, w, bar, rail);
    let at = |v: f64| x0 + w * v.clamp(0.0, 1.0) as f32;
    let fw = (at(hi) - at(lo)).max(if hi > 0.0 { bar } else { 0.0 });
    if fw > 0.0 {
        cv.fill_rect(at(lo).min(x0 + w - fw), y, fw, bar, fill);
    }
}

/// Ce que le reglage d'un axe veut dire (l'en-tete de sa carte).
fn meaning(a: Axis) -> &'static str {
    match a {
        Axis::Params => "how many",
        Axis::Bases => "values between",
        Axis::Ranges => "ranges between",
        Axis::Bypass => "each FX",
        Axis::Mods => "each knob",
        Axis::Xy => "the pad",
        Axis::Invert => "flip",
        Axis::Order => "shuffle",
    }
}

/// La carte d'un axe, contre sa pastille.
pub(crate) fn card(b: &mut B, d: &Data, m: &AxisCard, w: f32, h: f32) {
    let Some(&a) = AXES.get(m.axis as usize) else {
        return;
    };
    let tk = b.tk;
    let c = tk.c;
    let s = d.roll;
    let pad = tk.s(4.0);
    let rh = tk.s(26.0);
    let mw = tk.s(232.0);
    let sep = tk.s(7.0);
    let dial = s.dial(a);
    let dial_h = if dial.is_some() { tk.s(30.0) } else { 0.0 };
    let own_h = match a {
        Axis::Xy => rh,
        Axis::Mods => tk.s(17.0) + tk.s(26.0),
        _ => 0.0,
    };
    let own = dial_h + own_h;
    let own_sep = if own > 0.0 { sep } else { 0.0 };
    let mh = 2.0 * pad + rh + tk.s(3.0) + own + own_sep + 4.0 * rh;
    let x = m.at.x.clamp(tk.s(4.0), (w - mw - tk.s(4.0)).max(tk.s(4.0)));
    let mut y = m.at.bottom() + tk.s(4.0);
    if y + mh > h - tk.s(4.0) {
        y = (m.at.y - mh - tk.s(4.0)).max(tk.s(4.0));
    }
    let card = R::new(x.round(), y.round(), mw, mh.round());
    let sh = tk.s(12.0);
    b.push(
        R::new(
            card.x - sh,
            card.y - sh,
            card.w + 2.0 * sh,
            card.h + 2.0 * sh,
        ),
        Ctl::None,
        Look::PopShadow { card },
        "",
    );
    let look = RLook::Card {
        head: 0.0,
        foot: 0.0,
        caret: None,
    };
    roll_item(b, card, Ctl::RollCard(true), look, "");
    let (ix, iw) = (card.x + pad, card.w - 2.0 * pad);
    let mut y = card.y + pad;
    // L'en-tete : le nom, ce que regle l'axe, sa valeur.
    let name = a.name().to_uppercase();
    let nx = ix + tk.s(8.0);
    let nw = (tk.text_w(F::LabelBold, &name) + 2.0).ceil();
    b.text(
        R::new(nx, y, nw, rh),
        &name,
        F::LabelBold,
        c.bright,
        Align::Left,
    );
    let value = s.dial_text(a);
    let vw = (tk.text_w(F::Label, &value) + 2.0).ceil();
    let vx = ix + iw - tk.s(8.0) - vw;
    b.text(
        R::new(vx, y, vw, rh),
        &value,
        F::Label,
        c.value,
        Align::Right,
    );
    let gx = nx + nw + tk.s(6.0);
    b.text(
        R::new(gx, y, (vx - tk.s(6.0) - gx).max(0.0), rh),
        meaning(a),
        F::Label,
        c.dim,
        Align::Left,
    );
    y += rh;
    b.push(R::new(ix, y, iw, 1.0), Ctl::None, Look::Sep, "");
    y += tk.s(3.0);
    if let Some(dl) = dial {
        let (kind, lo, hi) = match dl {
            Dial::Span(lo, hi) => (SliderKind::Range, lo, hi),
            Dial::Part(v) => (SliderKind::Amount, 0.0, v),
        };
        let g = tk.s(12.0);
        roll_item(
            b,
            R::new(ix + g, y + tk.s(4.0), iw - 2.0 * g, tk.s(22.0)),
            Ctl::RollPop(ax::DIAL),
            RLook::Slider {
                kind,
                lo,
                hi,
                mark: None,
            },
            "Drag · Shift: fine · double-click: default",
        );
        y += dial_h;
    }
    match a {
        Axis::Xy => {
            row(
                b,
                R::new(ix, y, iw, rh),
                ax::EXCLUSIVE,
                Left::Check(s.exclusive_xy),
                "X or Y, never both",
                "A knob follows one axis of the pad",
            );
            y += rh;
        }
        Axis::Mods => {
            b.text(
                R::new(nx, y, iw - tk.s(16.0), tk.s(17.0)),
                "NEW SHAPE",
                F::CapsSm,
                c.dim,
                Align::Left,
            );
            y += tk.s(17.0);
            let parts = [
                ("Shape", s.lfo_shape, "Its form is drawn"),
                ("Rate", s.lfo_rate, "Its speed is drawn"),
                ("Sync", s.lfo_sync, "Its division of the beat is drawn"),
                ("Phase", s.lfo_phase, "Its start is drawn"),
            ];
            let g = tk.s(3.0);
            let cw = ((iw - tk.s(16.0) - 3.0 * g) / 4.0).floor();
            for (k, (l, on, tip)) in parts.into_iter().enumerate() {
                b.chip_k(
                    R::new(nx + (cw + g) * k as f32, y, cw, tk.s(20.0)),
                    Ctl::RollPop(ax::SHAPE + k as u16),
                    l,
                    on,
                    true,
                    Chip::Axis,
                    &format!("{tip}, when a track without a shape gets one"),
                );
            }
            y += tk.s(26.0);
        }
        _ => {}
    }
    if own > 0.0 {
        b.push(
            R::new(ix + tk.s(4.0), y + tk.s(3.0), iw - tk.s(8.0), 1.0),
            Ctl::None,
            Look::Sep,
            "",
        );
        y += sep;
    }
    let armed = s.armed[m.axis as usize];
    let rows = [
        (
            ax::NOW,
            Left::Glyph(Icon::Dices, c.accent),
            "Roll it now",
            "This axis alone, one undo step",
        ),
        (ax::ARM, Left::Check(armed), "Armed", "ROLL draws it"),
        (ax::ONLY, Left::None, "Arm only this", ""),
        (ax::ALL, Left::None, "Arm all", ""),
    ];
    for (id, left, label, tip) in rows {
        row(b, R::new(ix, y, iw, rh), id, left, label, tip);
        y += rh;
    }
}

fn row(b: &mut B, r: R, id: u16, left: Left, label: &str, tip: &str) {
    roll_item(
        b,
        r,
        Ctl::RollPop(id),
        RLook::Row {
            left,
            label: label.into(),
            hint: String::new(),
            right: Right::None,
            lit: false,
            enabled: true,
        },
        tip,
    );
}
