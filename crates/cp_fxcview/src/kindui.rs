//! LES TROIS CARACTERES DE ROLL, dans la vue (la maquette `RollKinds`,
//! validee le 2026-12-24 ; le modele : `cp_fxc::rollkind`) :
//!
//! - TROIS PASTILLES au-dessus de ROLL : le nom, le signe, l'intensite et sa
//!   barre. Un appui choisit, tirer regle SON intensite (Maj : fin), un
//!   double-clic la rend, un clic droit ouvre ses reglages ;
//! - « + n FX » a cote de ROLL : le tirage pose aussi un lot d'effets (un
//!   clic, oui ou non ; tirer, combien) ;
//! - LE PETIT DE dans la tete de Sequencer, Source, Modulators et Effects :
//!   ce caractere y touche-t-il ; un clic bascule ;
//! - LE POPOVER : les trois, la portee et ce que le caractere en fait (en
//!   deux mots), l'intensite, les effets neufs, le nombre, autour de quoi,
//!   « Reset ».

use cp_fxc::roll::Settings;
use cp_fxc::rollall::{self, AREAS, Area, COUNTS, MODES, Op, SUBS};
use cp_fxc::rollkind::{KINDS, RollKind};
use cp_gfx::Canvas;
use cp_gfx::text::{Align, TextCache};
use cp_ui::paint::{rline, rrect};
use cp_ui::{Button, Icon, IconCache, Mods, Tokens, kinds};

use crate::build::{B, Chip, F, Look, Tone};
use crate::draw::put;
use crate::panels::{ROOTS, SCALES};
use crate::rollui::{Left, RLook, Right, SliderKind, pop, roll_item, world_of};
use crate::{Act, Ctl, Data, Drag, R, View};

/// La course de la main pour toute l'intensite (px), et pour un effet de
/// plus.
const THROW: f32 = 150.0;
const FX_STEP: f32 = 14.0;
/// Maj : cinq fois plus fin.
const FINE: f32 = 0.2;

/// La hauteur des pastilles.
pub(crate) const PILL_H: f32 = 46.0;
/// La largeur de « + n FX ».
pub(crate) const FX_W: f32 = 52.0;

/// Une pastille ou « + n FX », tiree (`Drag::Kind`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KindDrag {
    /// Le caractere ; aucun : « + n FX ».
    pub kind: Option<RollKind>,
    pub x0: f32,
    /// L'intensite, ou le nombre d'effets, au depart.
    pub v0: f64,
    pub moved: bool,
}

/// Ce que la vue savait des caracteres a l'image d'avant (un geste part de
/// la).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Seen {
    pub cur: RollKind,
    pub amount: [f64; 3],
    pub fx: usize,
}

impl Seen {
    pub fn of(d: &Data) -> Seen {
        Seen {
            cur: d.roll.kind(),
            amount: KINDS.map(|k| d.roll.set(k).intensity),
            fx: d.roll.batch,
        }
    }
}

impl View {
    /// Un appui sur une pastille, sur « + n FX » ou sur le de d'une tete.
    /// `None` : pas pour eux.
    pub(crate) fn kind_press(
        &mut self,
        c: &Ctl,
        x: f32,
        y: f32,
        b: Button,
        dbl: bool,
    ) -> Option<Option<Act>> {
        let seen = self.roll.seen;
        let grab = |v: &mut View, kind: Option<RollKind>, v0: f64| {
            v.drag = Some(Drag::Kind(KindDrag {
                kind,
                x0: x,
                v0,
                moved: false,
            }));
        };
        match (c, b) {
            (Ctl::RollKind(i), Button::Left) => {
                let k = *KINDS.get(*i as usize)?;
                if dbl {
                    return Some(Some(Act::Roll(Op::KindAmount(
                        k,
                        Settings::of(k).intensity,
                    ))));
                }
                grab(self, Some(k), seen.amount[k.index()]);
                Some((k != seen.cur).then_some(Act::Roll(Op::Kind(k))))
            }
            (Ctl::RollKind(i), Button::Right) => {
                let k = *KINDS.get(*i as usize)?;
                self.open_roll_settings();
                Some(Some(Act::Roll(Op::Kind(k))))
            }
            (Ctl::RollFx, Button::Left) => {
                grab(self, None, seen.fx as f64);
                Some(None)
            }
            // Le menu du de des effets : combien, leurs boutons.
            (Ctl::RollFx, Button::Right) => {
                Some(Some(Act::Menu(Ctl::Batch(crate::batch::ROLL), x, y)))
            }
            (Ctl::RollArea(i), Button::Left) => {
                Some(Some(Act::Roll(Op::Area(*AREAS.get(*i as usize)?))))
            }
            _ => None,
        }
    }

    /// La pastille ou « + n FX », tires : vers la droite, plus.
    pub(crate) fn kind_drag(&mut self, mut g: KindDrag, x: f32, mods: Mods) -> Option<Act> {
        let sc = self.scale.max(0.1);
        let dx = (x - g.x0) / sc;
        if !g.moved && dx.abs() <= 3.0 {
            self.drag = Some(Drag::Kind(g));
            return None;
        }
        // Le seuil passe, la course part de la main (jamais un saut).
        if !g.moved {
            (g.x0, g.moved) = (x, true);
            self.drag = Some(Drag::Kind(g));
            return None;
        }
        self.drag = Some(Drag::Kind(g));
        let fine = if mods.shift { FINE } else { 1.0 };
        Some(Act::Roll(match g.kind {
            Some(k) => Op::KindAmount(k, (g.v0 + (dx * fine / THROW) as f64).clamp(0.0, 1.0)),
            None => {
                let n = g.v0 + (dx / FX_STEP) as f64;
                Op::FxCount(n.round().clamp(1.0, cp_fxc::batch::MAX as f64) as usize)
            }
        }))
    }

    /// Lachee : « + n FX » sans bouger bascule.
    pub(crate) fn kind_up(&mut self, g: KindDrag) -> Option<Act> {
        Some(match (g.kind, g.moved) {
            (None, false) => Act::Roll(Op::FxOn),
            _ => Act::Changed,
        })
    }
}

/// Le nom de la gamme que ROLL suit (celle du sequenceur, sinon celle de la
/// Source) : « C Minor ». Sans rien : celle du modele, do majeur.
pub fn scale_name(d: &Data) -> String {
    use cp_source::{enum_index, p};
    let name = |sc: usize, root: usize| match sc {
        0 => "Chromatic".to_string(),
        _ => format!("{} {}", ROOTS[root.min(11)], SCALES[(sc + 1).min(16)]),
    };
    if let Some(j) = d.seq.filter(|j| j.has(7)) {
        let at = |p: usize| j.r(p).round().max(0.0) as usize;
        return name(at(7), at(6));
    }
    if let Some(j) = d.source {
        let sc = enum_index(p::SCALE, j.n(p::SCALE)).unwrap_or(0);
        if sc >= 2 {
            let root = enum_index(p::SCALE_ROOT, j.n(p::SCALE_ROOT)).unwrap_or(0);
            return name(sc - 1, root);
        }
    }
    name(1, 0)
}

/// La zone de la portee que montre la tete d'un panneau ; aucune : ROLL n'a
/// rien a y dire.
pub(crate) fn area_of_panel(name: &str) -> Option<Area> {
    Some(match name {
        "seq" => Area::Seq,
        "source" => Area::Src,
        "mods" => Area::Shp,
        "fx" => Area::Fx,
        _ => return None,
    })
}

/// LE PETIT DE d'une tete de panneau, en `r`.
pub(crate) fn area_die(b: &mut B, d: &Data, r: R, a: Area) {
    let on = d.roll.area_on(a);
    let k = d.roll.kind().label();
    let tip = match on {
        true => format!("{k} rolls the {} \u{00b7} click: leave it alone", noun(a)),
        false => format!("{k} leaves the {} alone \u{00b7} click: roll it", noun(a)),
    };
    let ctl = Ctl::RollArea(a.index() as u8);
    roll_item(b, r, ctl, RLook::AreaDie { on }, &tip);
}

fn noun(a: Area) -> &'static str {
    match a {
        Area::Fx => "effects",
        Area::Src => "Source",
        Area::Seq => "sequencer",
        Area::Shp => "shapes",
        _ => "sound",
    }
}

/// Les trois pastilles en `r` (la maquette : 1, 1.3 et 1.2 de large).
pub(crate) fn pills(b: &mut B, d: &Data, r: R) {
    let gap = b.tk.sp.x3;
    let room = r.w - 2.0 * gap;
    let share = [1.0, 1.3, 1.2];
    let sum: f32 = share.iter().sum();
    let mut x = r.x;
    for k in KINDS {
        let w = room * share[k.index()] / sum;
        let v = d.roll.set(k).intensity;
        roll_item(
            b,
            R::new(x, r.y, w, r.h),
            Ctl::RollKind(k.index() as u8),
            RLook::Kind {
                k: k.index(),
                v,
                on: k == d.roll.kind(),
            },
            &format!(
                "{}: {}\nDrag: intensity \u{00b7} double-click: default \u{00b7} right-click: settings",
                k.label(),
                k.tip()
            ),
        );
        x += w + gap;
    }
}

/// « + n FX ».
pub(crate) fn fx_pill(b: &mut B, d: &Data, r: R) {
    let on = d.roll.fx_on;
    let n = d.roll.batch.clamp(1, cp_fxc::batch::MAX);
    let s = if n == 1 { "" } else { "s" };
    roll_item(
        b,
        r,
        Ctl::RollFx,
        RLook::NewFx { n, on },
        &match on {
            true => format!(
                "ROLL also draws {n} new effect{s}; yours stay\nClick: off \u{00b7} drag: how many"
            ),
            false => "ROLL only turns knobs\nClick: draw new effects too \u{00b7} drag: how many"
                .to_string(),
        },
    );
}

/// Dessine une pastille : le nom, puis le signe et l'intensite, la barre.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_pill(
    cv: &mut Canvas<'_>,
    text: &mut TextCache,
    icons: &mut IconCache,
    tk: &Tokens,
    r: R,
    hov: bool,
    k: usize,
    v: f64,
    on: bool,
) {
    let c = &tk.c;
    let rr = tk.r.ctl;
    let (bg, fg, dim) = match (on, hov) {
        (true, false) => (c.accent, c.on_accent, c.on_accent),
        (true, true) => (c.accent_hover, c.on_accent, c.on_accent),
        (false, false) => (c.field, c.bright, c.dim),
        (false, true) => (tk.hover(c.field), c.bright, c.text),
    };
    rrect(cv, r.x, r.y, r.w, r.h, rr, bg);
    rline(cv, r.x, r.y, r.w, r.h, rr, 1.0, c.seam);
    let name = kinds::NAMES[k.min(2)];
    let lh = tk.s(15.0);
    let y0 = r.y + tk.s(6.0);
    let f = tk.font(F::LabelBold);
    put(text, cv, f, r.x, y0, r.w, lh, name, fg, Align::Center);
    let t = format!("{:.0} %", v * 100.0);
    let f = tk.font(F::Small);
    let (z, g) = (tk.s(12.0), tk.s(5.0));
    let tw = (text.measure_t(f.font, &t, f.track) + 1.0).ceil();
    let x0 = (r.cx() - (z + g + tw) / 2.0).round();
    let y1 = y0 + lh + tk.s(1.0);
    kinds::draw(cv, icons, k, x0, y1 + (lh - z) / 2.0, z, 2.6, dim);
    put(text, cv, f, x0 + z + g, y1, tw, lh, &t, dim, Align::Left);
    let (bx, bw) = (r.x + tk.s(4.0), r.w - 2.0 * tk.s(4.0));
    let bh = tk.s(2.0).round().max(1.0);
    let by = (r.bottom() - tk.s(3.0) - bh).round();
    let (rail, bar) = match on {
        true => (c.on_accent.fade(0.3), c.on_accent),
        false => (c.panel, c.tick),
    };
    cv.fill_rect(bx, by, bw, bh, rail);
    cv.fill_rect(bx, by, bw * v.clamp(0.0, 1.0) as f32, bh, bar);
}

/// Dessine « + n FX ».
pub(crate) fn draw_new_fx(
    cv: &mut Canvas<'_>,
    text: &mut TextCache,
    tk: &Tokens,
    r: R,
    hov: bool,
    n: usize,
    on: bool,
) {
    let c = &tk.c;
    let rr = tk.r.ctl;
    let (bg, fg) = match (on, hov) {
        (true, false) => (c.accent, c.on_accent),
        (true, true) => (c.accent_hover, c.on_accent),
        (false, false) => (c.raised, c.text),
        (false, true) => (tk.hover(c.raised), c.bright),
    };
    rrect(cv, r.x, r.y, r.w, r.h, rr, bg);
    rline(cv, r.x, r.y, r.w, r.h, rr, 1.0, c.seam);
    let f = tk.font(F::LabelBold);
    let t = format!("+ {n} FX");
    put(text, cv, f, r.x, r.y, r.w, r.h, &t, fg, Align::Center);
}

/// La largeur du popover.
const POP_W: f32 = 404.0;

/// LE POPOVER DES REGLAGES du caractere present, a droite du reglage de ROLL
/// (son bec vers lui).
pub(crate) fn settings(b: &mut B, d: &Data, w: f32, h: f32) {
    let tk = b.tk;
    let c = tk.c;
    let s = d.roll;
    let kind = s.kind();
    let px = tk.s(10.0);
    let gap = tk.s(11.0);
    let head = tk.s(32.0);
    let (seg_h, ar, rh) = (tk.s(32.0), tk.s(28.0), tk.s(24.0));
    let (lh, slh) = (tk.s(16.0), tk.s(18.0));
    let pw = tk.s(POP_W);
    let ph = head
        + px
        + seg_h
        + gap
        + AREAS.len() as f32 * ar
        + gap
        + lh
        + tk.s(5.0)
        + slh
        + gap
        + 3.0 * (rh + gap)
        + rh
        + px;
    let anchor = b
        .items
        .iter()
        .rev()
        .find(|i| i.ctl == Ctl::RollGear || i.ctl == Ctl::Roll)
        .map(|i| i.r);
    let (x, y, caret) = match anchor {
        Some(a) => {
            let left = a.x - pw - tk.s(14.0);
            let (m, right) = (tk.s(6.0), a.right() + tk.s(14.0));
            // A droite ; sans la place, a gauche de la zone ROLL ; sinon ou il
            // tient.
            let x = if right + pw <= w - m {
                right
            } else if left >= m {
                left
            } else {
                (w - pw - m).max(m)
            };
            let y = (a.cy() - tk.s(330.0)).clamp(m, (h - ph - m).max(m));
            let cy = a.cy() - y;
            let caret = (x > a.right() && cy > tk.s(12.0) && cy < ph - tk.s(12.0)).then_some(cy);
            (x, y, caret)
        }
        None => (((w - pw) / 2.0).max(0.0), ((h - ph) / 2.0).max(0.0), None),
    };
    let card = R::new(x.round(), y.round(), pw, ph.round());
    let m = tk.s(12.0);
    b.push(
        R::new(card.x - m, card.y - m, card.w + 2.0 * m, card.h + 2.0 * m),
        Ctl::None,
        Look::PopShadow { card },
        "",
    );
    let look = RLook::Card {
        head,
        foot: 0.0,
        caret,
    };
    roll_item(b, card, Ctl::RollCard(false), look, "");
    // La bande de titre : le de, ROLL, Reset, fermer.
    let hx = card.x + px;
    b.glyph(R::new(hx, card.y, tk.s(12.0), head), Icon::Dices, c.accent);
    b.text(
        R::new(hx + tk.s(19.0), card.y, tk.s(80.0), head),
        "ROLL",
        F::LabelBold,
        c.bright,
        Align::Left,
    );
    let cb = tk.s(22.0);
    let cy = card.y + (head - cb) / 2.0;
    let cx = card.right() - tk.s(5.0) - cb;
    b.button_ex(
        R::new(cx, cy, cb, cb),
        Ctl::RollPop(pop::CLOSE),
        "",
        Some(Icon::X),
        false,
        true,
        Tone::Quiet,
        "Close",
    );
    if s.edited() {
        let t = format!("Reset {}", kind.label());
        let tw = (tk.text_w(F::Label, &t) + tk.s(16.0) + 2.0).ceil();
        b.button(
            R::new(cx - tk.s(5.0) - tw, cy, tw, cb),
            Ctl::RollPop(pop::RESET),
            &t,
            None,
            false,
            &format!("{} as it came", kind.label()),
        );
    }
    let (ix, iw) = (card.x + px, card.w - 2.0 * px);
    let mut y = card.y + head + px;
    // Les trois caracteres.
    let parts: Vec<(Option<Icon>, &str)> = KINDS
        .iter()
        .map(|k| (Some(kinds::ICONS[k.index()]), k.label()))
        .collect();
    let tips = KINDS.map(RollKind::tip);
    b.seg_ic(
        R::new(ix, y, iw, seg_h),
        &parts,
        kind.index(),
        |i| Ctl::RollPop(pop::KIND + i as u16),
        &tips,
    );
    y += seg_h + gap;
    // La portee : une rangee par zone, ce que le caractere en fait.
    let count = rollall::count(&world_of(d), d.t, s);
    let scale = scale_name(d);
    for (i, a) in AREAS.iter().enumerate() {
        let on = s.area_on(*a);
        let n = count.per_area[a.index()];
        let ch = tk.s(26.0);
        roll_item(
            b,
            R::new(ix, y + (ar - ch) / 2.0, tk.s(104.0), ch),
            Ctl::RollPop(pop::AREA + i as u16),
            RLook::Row {
                left: Left::Check(on),
                label: a.label().into(),
                hint: String::new(),
                right: Right::None,
                lit: false,
                enabled: true,
            },
            &match on {
                true => format!("{}\n{n} in scope", a.tip()),
                false => a.tip().to_string(),
            },
        );
        let mut sx = ix + tk.s(104.0) + tk.s(4.0);
        for sb in a.subs() {
            let cw = b.chip_w_pad(sb.label(), F::SmallBold, 7.0);
            let si = SUBS.iter().position(|x| x == sb).unwrap_or(0);
            b.chip_k(
                R::new(sx, y + (ar - tk.s(20.0)) / 2.0, cw, tk.s(20.0)),
                Ctl::RollPop(pop::SUB + si as u16),
                sb.label(),
                s.sub_on(*sb),
                on,
                Chip::Axis,
                sb.tip(),
            );
            sx += cw + tk.s(4.0);
        }
        let (word, col) = match on {
            true => (kind.word(*a, &scale), c.value),
            false if *a == Area::Seq => ("kept".to_string(), c.dim),
            false => ("\u{2013}".to_string(), c.dim),
        };
        b.text(
            R::new(sx, y, (ix + iw - sx).max(0.0), ar),
            &word,
            F::Label,
            col,
            Align::Right,
        );
        y += ar;
    }
    y += gap;
    // INTENSITY.
    let label = |b: &mut B, y: f32, h: f32, t: &str| {
        b.text(R::new(ix, y, iw / 2.0, h), t, F::CapsSm, c.dim, Align::Left);
    };
    label(b, y, lh, "INTENSITY");
    b.text(
        R::new(ix + iw / 2.0, y, iw / 2.0, lh),
        &format!("{:.0} %", s.intensity * 100.0),
        F::Label,
        c.bright,
        Align::Right,
    );
    y += lh + tk.s(5.0);
    roll_item(
        b,
        R::new(ix, y, iw, slh),
        Ctl::RollPop(pop::INTENSITY),
        RLook::Slider {
            kind: SliderKind::Intensity,
            lo: 0.0,
            hi: s.intensity,
            mark: None,
        },
        "How far a roll goes: drag \u{00b7} double-click: default",
    );
    y += slh + gap;
    // Les effets neufs, le nombre, autour de quoi.
    let lw = tk.s(84.0) + tk.s(8.0);
    let row = |b: &mut B, y: f32, t: &str, parts: &[&str], cur: usize, at: u16, tips: &[&str]| {
        label(b, y, rh, t);
        let parts: Vec<(Option<Icon>, &str)> = parts.iter().map(|p| (None, *p)).collect();
        let r = R::new(ix + lw, y, iw - lw, rh);
        b.seg_ic(r, &parts, cur, |i| Ctl::RollPop(at + i as u16), tips);
    };
    let n = if s.fx_on { s.batch } else { 0 };
    // Un nombre entre deux cases (tire sur la pastille) : aucune allumee.
    let cur = NEW_FX.iter().position(|x| *x == n).unwrap_or(usize::MAX);
    row(
        b,
        y,
        "NEW EFFECTS",
        &["Off", "2", "4", "6", "8"],
        cur,
        pop::FX,
        &[
            "ROLL only turns knobs",
            "Two new effects per roll",
            "Four new effects per roll",
            "Six new effects per roll",
            "Eight new effects per roll",
        ],
    );
    y += rh + gap;
    row(
        b,
        y,
        "PER ROLL",
        &["2", "4", "8", "16", "All"],
        COUNTS.iter().position(|n| *n == s.count).unwrap_or(4),
        pop::COUNT,
        &[
            "2 knobs per roll",
            "4 knobs per roll",
            "8 knobs per roll",
            "16 knobs per roll",
            "Every knob in scope",
        ],
    );
    y += rh + gap;
    row(
        b,
        y,
        "AROUND",
        &MODES.map(|m| m.label()),
        MODES.iter().position(|m| *m == s.mode).unwrap_or(0),
        pop::MODE,
        &MODES.map(|m| m.tip()),
    );
    y += rh + gap;
    roll_item(
        b,
        R::new(ix, y, iw, rh),
        Ctl::RollPop(pop::LOCK_TOUCHED),
        RLook::Switch {
            on: s.lock_touched,
            label: "Lock what I touched".into(),
        },
        "A knob turned by hand locks itself: ROLL leaves it alone",
    );
}

/// Les cases de NEW EFFECTS.
pub(crate) const NEW_FX: [usize; 5] = [0, 2, 4, 6, 8];
