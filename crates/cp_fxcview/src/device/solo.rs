//! UN EFFET MAISON SEUL dans sa fenetre (un clic sur lui dans la Session) :
//! le meme device que dans la WorkStation, en grand.
//!
//! ```text
//! ┌──────────────────────────────────────────┐
//! │ ~ FILTER  Filter & EQ               ⏻ ⤢ │
//! │ ┌──────────────────────────────────────┐ │
//! │ │ l'affichage : toute la place qui     │ │
//! │ │ reste, il suit la fenetre            │ │
//! │ └──────────────────────────────────────┘ │
//! │  ◯ Cutoff  ◯ Reso  ◯ Drive   LP|BP|HP|NT │
//! └──────────────────────────────────────────┘
//! ```
//!
//! Les boutons, l'affichage et la queue sont ceux du device : une seule
//! table les decrit (`cp_fxc::house`), un seul code les dessine. La page ne
//! fait que les ranger.

use super::*;
use cp_ui::Theme;

/// Les mesures de la page : celles d'un device, plus grandes.
fn big(b: &B) -> M {
    M {
        disp_h: b.s(190.0),
        disp_min: b.s(48.0),
        kw: b.s(76.0),
        kh: b.s(80.0),
        kg: b.tk.sp.x4,
        ks: b.s(50.0),
        ..metrics(b)
    }
}

/// Le bord de la page, et ce qui separe ses parts.
fn pad(b: &B) -> f32 {
    b.s(10.0)
}

/// Le rangement des boutons et de la queue dans une largeur.
struct Plan {
    /// Autant de boutons par rangee, sur tant de rangees.
    per: usize,
    rows: usize,
    /// La queue a cote des boutons, ou dessous (sur une ligne si elle tient).
    beside: bool,
    one: bool,
    /// La hauteur des boutons et de la queue.
    h: f32,
}

fn arrange(m: &M, n: usize, inner: f32, gap: f32, (tw, th): (f32, f32), fw: f32) -> Plan {
    let fit = |w: f32| (((w + m.kg) / (m.kw + m.kg)).floor() as usize).max(1);
    let kh = |rows: usize| rows as f32 * m.kh + (rows as f32 - 1.0).max(0.0) * m.kg;
    let shape = |w: f32| {
        // Des rangees egales : 5 + 5, pas 9 + 1.
        let rows = n.max(1).div_ceil(fit(w));
        (n.max(1).div_ceil(rows), rows)
    };
    if tw > 0.0 {
        // A cote, si les boutons n'y perdent pas de rangee.
        let room = inner - gap - tw;
        let (per, rows) = shape(room.max(0.0));
        if room >= m.kw && rows == shape(inner).1 && th <= kh(rows) {
            return Plan {
                per,
                rows,
                beside: true,
                one: false,
                h: kh(rows),
            };
        }
    }
    let (per, rows) = shape(inner);
    let one = tw > 0.0 && fw <= inner;
    let tail = match (tw > 0.0, one) {
        (false, _) => 0.0,
        (_, true) => gap + m.ch,
        _ => gap + th,
    };
    Plan {
        per,
        rows,
        beside: false,
        one,
        h: kh(rows) + tail,
    }
}

/// La taille (px) d'une fenetre neuve pour cet effet : ses boutons sur une
/// rangee (deux s'il en a beaucoup), la queue a cote si elle est courte.
pub fn solo_size(d: &Data, f: &FxRow, th: &Theme) -> (f32, f32) {
    let b = B::bare(th);
    let m = big(&b);
    let p = pad(&b);
    let Some(kind) = house_kind(f) else {
        return (b.s(420.0), b.s(320.0));
    };
    let dv = gather(d, f, kind);
    let cells = tail_cells(&b, d, &dv);
    let (tw, tail_h) = rows_size(&m, &cells);
    let n = kind.spec().knobs.len();
    let row = |k: usize| k as f32 * m.kw + (k as f32 - 1.0).max(0.0) * m.kg;
    let max = b.s(760.0);
    let min = b.s(440.0);
    let beside = row(n) + if tw > 0.0 { p + tw } else { 0.0 };
    let inner = if beside <= max {
        beside
    } else if row(n) <= max {
        row(n).max(tw)
    } else {
        row(n.div_ceil(2)).max(tw)
    }
    .max(min);
    let a = arrange(&m, n, inner, p, (tw, tail_h), flat_w(&m, &cells));
    let h = p + b.s(24.0) + b.tk.sp.x8 + m.disp_h + p + a.h + p;
    ((inner + 2.0 * p).ceil(), h.ceil())
}

/// La page, sur toute la fenetre.
pub(crate) fn page(b: &mut B, v: &View, d: &Data, w: f32, h: f32) {
    let Some(f) = d.fx.first() else { return };
    let Some(kind) = house_kind(f) else { return };
    let tk = b.tk;
    let m = big(b);
    let p = pad(b);
    let dv = gather(d, f, kind);
    let inner = (w - 2.0 * p).max(1.0);
    let hh = b.s(24.0);
    head(b, &dv, R::new(p, p, inner, hh));
    let cells = tail_cells(b, d, &dv);
    let (tw, th) = rows_size(&m, &cells);
    let n = kind.spec().knobs.len();
    let a = arrange(&m, n, inner, p, (tw, th), flat_w(&m, &cells));
    let top = p + hh + tk.sp.x8;
    // L'affichage prend ce qui reste ; une fenetre trop basse s'en passe :
    // les boutons d'abord.
    let room = h - top - p - a.h - p;
    let mut y = top;
    if room >= m.disp_min {
        let look = v.dev.cache.get(&f.guid, &dv.inp);
        display(b, &dv, R::new(p, y, inner, room.floor()), &look, false);
        // Rien a choisir ici : l'affichage est seul.
        for i in b
            .items
            .iter_mut()
            .filter(|i| matches!(i.ctl, Ctl::DevBand(_)))
        {
            i.tip.clear();
        }
        y += room.floor() + p;
    }
    let hit = vec![true; n];
    let kw_all = a.per as f32 * m.kw + (a.per as f32 - 1.0).max(0.0) * m.kg;
    // La place a cote de la queue, ou toute la largeur : les boutons s'y
    // repartissent, sans s'eloigner plus que d'une demi-case.
    let wide = if a.beside { inner - p - tw } else { inner };
    let air = if a.per > 1 {
        ((wide - kw_all) / (a.per as f32 - 1.0)).clamp(0.0, m.kw * 0.5)
    } else {
        0.0
    };
    let mk = M {
        kg: m.kg + air,
        ..big(b)
    };
    for row in 0..a.rows {
        let k0 = row * a.per;
        let ry = y + row as f32 * (m.kh + m.kg);
        knobs_range(b, v, d, &mk, &dv, &hit, p, ry, k0..(k0 + a.per).min(n));
    }
    if tw <= 0.0 {
        return;
    }
    let kh = a.rows as f32 * m.kh + (a.rows as f32 - 1.0) * m.kg;
    if a.beside {
        place_rows(b, &m, &cells, p + inner - tw, y + ((kh - th) / 2.0).round());
    } else if a.one {
        place_line(b, &m, &cells, p, y + kh + p);
    } else {
        place_rows(b, &m, &cells, p, y + kh + p);
    }
}

/// La tete : le signe, le nom, la famille ; a droite, contourner et la
/// fenetre de REAPER.
fn head(b: &mut B, dv: &Dev, r: R) {
    let tk = b.tk;
    let c = tk.c;
    let sp = dv.kind.spec();
    let on = dv.f.enabled;
    let gs = b.s(13.0);
    b.push(
        R::new(r.x, r.cy() - gs / 2.0, gs, gs),
        Ctl::None,
        Look::Sign {
            path: sp.cat.glyph(),
            color: if on { c.accent } else { c.disabled },
        },
        "",
    );
    let (vw, vh) = (b.s(26.0), b.s(22.0));
    let vx = r.right() - 2.0 * vw - tk.sp.x4;
    let mut x = r.x + gs + tk.sp.x6;
    let nw = (tk.text_w(F::Strong, sp.title).ceil() + 2.0).min((vx - x).max(0.0));
    let name = if on { c.bright } else { c.disabled };
    b.text(
        R::new(x, r.y, nw, r.h),
        sp.title,
        F::Strong,
        name,
        Align::Left,
    );
    x += nw + tk.sp.x8;
    let cw = tk.text_w(F::Small, sp.cat.label()).ceil() + 2.0;
    if x + cw < vx {
        b.text(
            R::new(x, r.y, cw, r.h),
            sp.cat.label(),
            F::Small,
            c.dim,
            Align::Left,
        );
    }
    let vy = r.cy() - vh / 2.0;
    verb(b, dv.f, R::new(vx, vy, vw, vh), 1);
    verb(b, dv.f, R::new(vx + vw + tk.sp.x4, vy, vw, vh), 0);
}

/// L'infobulle d'un bouton de la page : son nom, ce qui le module.
pub(super) fn tip(d: &Data, row: &ParamRow, ps: &cp_fxc::model::PState) -> String {
    let mut t = row.name.clone();
    let g = d.t.pad.gesture_range;
    for (i, s) in ps.srcs.iter().enumerate() {
        let pc = ps.span(i, g) * 100.0;
        let off = if s.off { " (bypassed)" } else { "" };
        t.push_str(&format!(
            "\n{}  {pc:+.0} %{off}",
            crate::build::label_of(d, s.slot)
        ));
    }
    t.push_str("\nDrag \u{00b7} Shift: fine \u{00b7} double-click: default");
    t
}
