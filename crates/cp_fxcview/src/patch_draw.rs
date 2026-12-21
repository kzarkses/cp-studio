//! Le dessin des elements de PATCH (la maquette `Patch.dc.html`), d'apres
//! les jetons : ceux du champ suivent son zoom (la vue les lui donne).

use cp_gfx::path::Path;
use cp_gfx::text::{Align, TextCache};
use cp_gfx::{Canvas, Color};
use cp_ui::paint::{rline, rrect};
use cp_ui::{Icon, IconCache, Tokens};

use crate::build::{F, Item, Look};
use crate::patch::midi_blue;
use crate::{R, View};

/// Le point de l'element est-il vraiment dessus (un cable n'est pas sa
/// boite, un rond n'est pas son carre) ?
pub(crate) fn touches(it: &Item, x: f32, y: f32, scale: f32) -> bool {
    match &it.look {
        Look::Cable { pts, width, .. } => {
            crate::patch::dist_to(pts, x, y) <= (width / 2.0 + 4.0 * scale).max(4.0)
        }
        Look::Handle { .. } | Look::Port { .. } => {
            let (dx, dy) = (x - it.r.cx(), y - it.r.cy());
            (dx * dx + dy * dy).sqrt() <= it.r.w.max(it.r.h) / 2.0 + 1.0
        }
        _ => true,
    }
}

/// Les noms de la legende du champ.
const LEGEND: [&str; 7] = [
    "Audio",
    "MIDI",
    "Modulation",
    "Pad X",
    "Pad Y",
    "Roll",
    "Depth",
];

/// La largeur de la legende (ses traits, ses noms, 14 px entre eux).
pub(crate) fn legend_w(tk: &Tokens) -> f32 {
    LEGEND
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let mark = if i == 6 { tk.s(12.0) } else { tk.s(26.0) };
            mark + tk.s(5.0) + tk.text_w(F::Small, n) + 2.0 + tk.s(14.0)
        })
        .sum::<f32>()
        - tk.s(14.0)
}

/// Une ligne brisee en chemin.
fn path_of(pts: &[(f32, f32)]) -> Path {
    let mut p = Path::new();
    for (i, (x, y)) in pts.iter().enumerate() {
        if i == 0 {
            p.move_to(*x, *y);
        } else {
            p.line_to(*x, *y);
        }
    }
    p
}

/// Des tirets le long d'une ligne brisee (`on`, `off` en px).
pub(crate) fn dashes(pts: &[(f32, f32)], on: f32, off: f32) -> Path {
    let mut p = Path::new();
    let (mut drawing, mut left) = (true, on);
    let mut pen = false;
    for s in pts.windows(2) {
        let (a, b) = (s[0], s[1]);
        let len = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
        if len < 1e-6 {
            continue;
        }
        let mut t = 0.0;
        while t < len {
            let step = left.min(len - t);
            let p0 = (a.0 + (b.0 - a.0) * t / len, a.1 + (b.1 - a.1) * t / len);
            let t1 = t + step;
            let p1 = (a.0 + (b.0 - a.0) * t1 / len, a.1 + (b.1 - a.1) * t1 / len);
            if drawing {
                if !pen {
                    p.move_to(p0.0, p0.1);
                    pen = true;
                }
                p.line_to(p1.0, p1.1);
            }
            left -= step;
            t = t1;
            if left <= 1e-4 {
                drawing = !drawing;
                left = if drawing { on } else { off };
                pen = false;
            }
        }
    }
    p
}

#[allow(clippy::too_many_arguments)]
fn put(
    text: &mut TextCache,
    cv: &mut Canvas<'_>,
    tk: &Tokens,
    role: F,
    r: R,
    s: &str,
    c: Color,
    align: Align,
) {
    let t = tk.font(role);
    text.draw_in_t(cv, t.font, r.x, r.y, r.w, r.h, s, c, align, t.track);
}

impl View {
    /// Dessine un element de PATCH ; faux s'il n'en est pas un.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_patch_item(
        &self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        icons: &mut IconCache,
        tk: &Tokens,
        it: &Item,
        hov: bool,
    ) -> bool {
        let r = it.r;
        let c = &tk.c;
        match &it.look {
            Look::Grid { ox, oy, step } => {
                // Le creux de la maquette (#2a2a2a, bord fin, 6 px) et sa
                // grille de points (#3a3a3a tous les 16).
                let rr = tk.r.panel;
                rrect(cv, r.x, r.y, r.w, r.h, rr, c.field);
                let dot = c.bar.mix(c.panel, 0.5);
                let mut st = *step;
                while st < 7.0 {
                    st *= 2.0;
                }
                let cl = cv.clip();
                let x0 = r.x.max(cl.x as f32);
                let x1 = r.right().min(cl.right() as f32);
                let y0 = r.y.max(cl.y as f32);
                let y1 = r.bottom().min(cl.bottom() as f32);
                if x1 > x0 && y1 > y0 {
                    let nx0 = ((x0 - ox) / st).ceil();
                    let ny0 = ((y0 - oy) / st).ceil();
                    let mut gy = oy + ny0 * st;
                    while gy < y1 {
                        let mut gx = ox + nx0 * st;
                        while gx < x1 {
                            cv.fill_rect((gx - 1.0).round(), (gy - 1.0).round(), 2.0, 2.0, dot);
                            gx += st;
                        }
                        gy += st;
                    }
                }
                rline(cv, r.x, r.y, r.w, r.h, rr, 1.0, c.seam);
            }
            Look::Node { sel, head } => {
                let rr = tk.r.band;
                let bg = if hov { tk.hover(c.bar) } else { c.bar };
                rrect(cv, r.x, r.y, r.w, r.h, rr, bg);
                cv.fill_rect(
                    r.x + 1.0,
                    (r.y + head).round() - 1.0,
                    r.w - 2.0,
                    1.0,
                    c.seam,
                );
                rline(
                    cv,
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    rr,
                    1.0,
                    if *sel { c.accent } else { c.seam },
                );
            }
            Look::Veil => {
                rrect(cv, r.x, r.y, r.w, r.h, tk.r.band, c.field.fade(0.58));
            }
            Look::Port {
                ring,
                fill,
                r: rad,
                glow,
                alpha,
            } => {
                let (cx, cy) = (r.cx(), r.cy());
                if let Some(g) = glow {
                    cv.fill_circle(cx, cy, tk.stroke(7.0), g.fade(0.4 * alpha));
                }
                if hov {
                    cv.fill_circle(cx, cy, rad + tk.stroke(4.0), ring.fade(0.3 * alpha));
                }
                cv.fill_circle(cx, cy, *rad, fill.fade(*alpha));
                let w = if *fill == c.key_white {
                    tk.stroke(1.0)
                } else {
                    tk.stroke(1.5)
                };
                cv.stroke_circle(cx, cy, *rad, w, ring.fade(*alpha));
            }
            Look::Cable {
                pts,
                color,
                width,
                dash,
                halo,
                alpha,
            } => {
                if pts.len() < 2 {
                    return true;
                }
                let p = path_of(pts);
                if *halo {
                    cv.stroke_path(&p, tk.stroke(7.0), color.fade(0.22));
                }
                let w = if hov { width + tk.stroke(0.6) } else { *width };
                if *dash {
                    let d = dashes(pts, tk.stroke(4.0).max(2.0), tk.stroke(4.0).max(2.0));
                    cv.stroke_path(&d, w, color.fade(*alpha));
                } else {
                    cv.stroke_path(&p, w, color.fade(*alpha));
                }
            }
            Look::Handle { color, ring, alpha } => {
                // La poignee de la maquette : 14 px, un bord de 2 du creux,
                // l'anneau de sa couleur quand son cable est choisi.
                let (cx, cy) = (r.cx(), r.cy());
                let rad = r.w.min(r.h) / 2.0;
                if *ring || hov {
                    cv.fill_circle(cx, cy, rad + tk.stroke(3.0), color.fade(0.4 * alpha));
                }
                cv.fill_circle(cx, cy, rad, c.field.fade(*alpha));
                cv.fill_circle(cx, cy, (rad - tk.stroke(2.0)).max(1.0), color.fade(*alpha));
            }
            Look::Tag {
                text: t,
                color,
                alpha,
            } => {
                rrect(cv, r.x, r.y, r.w, r.h, tk.r.chip, c.badge.fade(*alpha));
                put(
                    text,
                    cv,
                    tk,
                    F::Small,
                    r,
                    t,
                    color.fade(*alpha),
                    Align::Center,
                );
            }
            Look::SeqMini { trig, pitch, play } => {
                // L'apercu de la maquette : une rangee de cases (allumees ou
                // non), les hauteurs dessous, le pas joue.
                rrect(cv, r.x, r.y, r.w, r.h, tk.r.ctl, c.field);
                let n = trig.len().max(1) as f32;
                let cw = r.w / n;
                let k = r.h / 28.0;
                for (i, on) in trig.iter().enumerate() {
                    let x = r.x + cw * i as f32 + cw * 0.11;
                    let w = (cw * 0.78).max(1.0);
                    cv.fill_rect(
                        x,
                        r.y + 2.0 * k,
                        w,
                        6.0 * k,
                        if *on { c.accent } else { c.raised },
                    );
                    if *on {
                        let h = (2.0 + pitch.get(i).copied().unwrap_or(0.0) * 13.0) * k;
                        cv.fill_rect(x, r.y + 26.0 * k - h, w, h, c.accent_dark);
                    }
                }
                if let Some(p) = play {
                    let x = r.x + cw * *p as f32 + cw / 2.0;
                    cv.fill_rect(x.round(), r.y, 1.0, r.h, c.bright.fade(0.7));
                }
            }
            Look::Spark { pts, color } => {
                let q: Vec<(f32, f32)> = pts
                    .iter()
                    .map(|(x, y)| (r.x + r.w * x, r.bottom() - r.h * (0.08 + 0.84 * y)))
                    .collect();
                cv.stroke_path(&path_of(&q), tk.stroke(1.2), *color);
            }
            Look::Meter { peak } => {
                // Deux barres (la maquette) : le creux, le niveau, le trait de
                // crete ; 60 dB de course.
                rrect(cv, r.x, r.y, r.w, r.h, tk.r.ctl, c.field);
                let db = if *peak > 1e-6 {
                    20.0 * peak.log10()
                } else {
                    -60.0
                };
                let lv = ((db + 60.0) / 60.0).clamp(0.0, 1.0);
                let bw = (r.w * 8.0 / 46.0).max(2.0);
                let top = r.y + r.h * 4.0 / 38.0;
                let bot = r.y + r.h * 34.0 / 38.0;
                for x in [r.x + r.w * 13.0 / 46.0, r.x + r.w * 25.0 / 46.0] {
                    cv.fill_rect(x, top, bw, bot - top, c.bg);
                    let h = (bot - top) * lv;
                    if h > 0.5 {
                        cv.fill_rect(
                            x,
                            bot - h,
                            bw,
                            h,
                            if db > -0.5 { c.danger } else { c.accent },
                        );
                        cv.fill_rect(
                            x,
                            (bot - h - tk.stroke(1.5)).round(),
                            bw,
                            tk.stroke(1.5),
                            c.bright,
                        );
                    }
                }
            }
            Look::Response { line, band, mark } => {
                // La reponse de la maquette : la grille (#333), la bande que
                // la modulation parcourt (ambre), le remplissage, le repere
                // de coupure en tirets, la courbe.
                rrect(cv, r.x, r.y, r.w, r.h, tk.r.ctl, c.field);
                if cv.push_clip(r.x, r.y, r.w, r.h) {
                    let grid = c.row_line.mix(c.bg, 0.5);
                    for t in [0.2f32, 0.5, 0.8] {
                        cv.fill_rect((r.x + r.w * t).round(), r.y, 1.0, r.h, grid);
                    }
                    if let Some((a, b)) = band {
                        let (x0, x1) = (r.x + r.w * a.min(*b), r.x + r.w * a.max(*b));
                        cv.fill_rect(x0, r.y, (x1 - x0).max(1.0), r.h, c.warn.fade(0.16));
                    }
                    let pts: Vec<(f32, f32)> = line
                        .iter()
                        .map(|(x, y)| (r.x + r.w * x, r.y + r.h * y))
                        .collect();
                    let mut fill = path_of(&pts);
                    fill.line_to(r.right(), r.bottom());
                    fill.line_to(r.x, r.bottom());
                    fill.close();
                    cv.fill_path(&fill, c.accent.fade(0.1));
                    if let Some(m) = mark {
                        let x = (r.x + r.w * m).round();
                        cv.dash_v(x, r.y, r.bottom(), tk.stroke(3.0), tk.stroke(3.0), c.faint);
                    }
                    cv.stroke_path(&path_of(&pts), tk.stroke(1.6), c.accent);
                }
                cv.pop_clip();
            }
            Look::MiniPad { x, y, zone } => {
                // Le petit pad : le creux borde, sa grille (#323232), la zone
                // en tirets, le point et son halo.
                rrect(cv, r.x, r.y, r.w, r.h, tk.r.ctl, c.field);
                rline(cv, r.x, r.y, r.w, r.h, tk.r.ctl, 1.0, c.seam);
                for t in [0.25f32, 0.5, 0.75] {
                    cv.fill_rect((r.x + r.w * t).round(), r.y + 1.0, 1.0, r.h - 2.0, c.bg);
                    cv.fill_rect(r.x + 1.0, (r.y + r.h * t).round(), r.w - 2.0, 1.0, c.bg);
                }
                if let Some(z) = zone {
                    let (zx0, zx1) = (r.x + r.w * z[0] as f32, r.x + r.w * z[1] as f32);
                    let (zy0, zy1) = (
                        r.y + r.h * (1.0 - z[3] as f32),
                        r.y + r.h * (1.0 - z[2] as f32),
                    );
                    cv.dash_rect(
                        zx0,
                        zy0,
                        zx1 - zx0,
                        zy1 - zy0,
                        tk.stroke(4.0),
                        tk.stroke(3.0),
                        c.accent.fade(0.5),
                    );
                }
                let (px, py) = (r.x + r.w * *x as f32, r.y + r.h * (1.0 - *y as f32));
                cv.fill_circle(px, py, tk.stroke(9.0), c.halo);
                cv.fill_circle(px, py, tk.stroke(5.0), c.accent);
            }
            Look::Pal {
                label,
                icon,
                color,
                indent,
                count,
                head,
                open,
                enabled,
                plus,
            } => {
                // La palette de la maquette : une famille (10 / 700 espace,
                // estompee, son chevron, son compte), un sous-titre, un objet
                // (son icone de couleur, son nom).
                let interactive = it.ctl != crate::Ctl::None && *enabled;
                if hov && interactive {
                    rrect(cv, r.x, r.y, r.w, r.h, tk.r.chip, c.raised.fade(0.6));
                }
                let mut x = r.x + indent;
                match head {
                    1 | 2 => {
                        let isz = if *head == 1 {
                            tk.icon.sm
                        } else {
                            tk.s(9.0) as u16
                        };
                        x += tk.s(2.0);
                        icons.draw(
                            cv,
                            if *open {
                                Icon::ChevronDown
                            } else {
                                Icon::ChevronRight
                            },
                            x.round(),
                            (r.cy() - isz as f32 / 2.0).round(),
                            isz,
                            c.dim,
                            false,
                        );
                        x += isz as f32 + tk.sp.x5;
                        let (role, col) = if *head == 1 {
                            (F::Band, c.dim)
                        } else {
                            (F::Label, c.text)
                        };
                        let cw = tk.text_w(F::Small, count) + tk.s(6.0);
                        put(
                            text,
                            cv,
                            tk,
                            role,
                            R::new(x, r.y, (r.right() - cw - x).max(0.0), r.h),
                            label,
                            col,
                            Align::Left,
                        );
                        put(
                            text,
                            cv,
                            tk,
                            F::Small,
                            R::new(r.right() - cw, r.y, cw - tk.s(4.0), r.h),
                            count,
                            c.dim,
                            Align::Right,
                        );
                    }
                    _ => {
                        let isz = tk.icon.lg;
                        if let Some(ic) = icon {
                            icons.draw(
                                cv,
                                *ic,
                                x.round(),
                                (r.cy() - isz as f32 / 2.0).round(),
                                isz,
                                if *enabled { *color } else { c.disabled },
                                false,
                            );
                        }
                        x += isz as f32 + tk.s(7.0);
                        let pw = if *plus {
                            tk.icon.md as f32 + tk.s(6.0)
                        } else {
                            0.0
                        };
                        put(
                            text,
                            cv,
                            tk,
                            F::Label,
                            R::new(x, r.y, (r.right() - x - pw).max(0.0), r.h),
                            label,
                            if *enabled { c.text } else { c.disabled },
                            Align::Left,
                        );
                        if *plus {
                            let s = tk.icon.md;
                            icons.draw(
                                cv,
                                Icon::Plus,
                                (r.right() - s as f32 - tk.s(4.0)).round(),
                                (r.cy() - s as f32 / 2.0).round(),
                                s,
                                c.dim,
                                false,
                            );
                        }
                    }
                }
            }
            Look::Find { focus, .. } => {
                let rr = tk.r.ctl;
                rrect(cv, r.x, r.y, r.w, r.h, rr, c.field);
                rline(
                    cv,
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    rr,
                    1.0,
                    if *focus {
                        c.accent
                    } else if hov {
                        tk.hover(c.seam)
                    } else {
                        c.seam
                    },
                );
                let isz = tk.icon.md;
                let ix = r.x + tk.inset.field_x;
                icons.draw(
                    cv,
                    Icon::Search,
                    ix.round(),
                    (r.cy() - isz as f32 / 2.0).round(),
                    isz,
                    c.dim,
                    false,
                );
                let tx = ix + isz as f32 + tk.sp.x6;
                let mut tf = self.patch.find.clone();
                tf.draw_bare(
                    cv,
                    text,
                    tk,
                    tx,
                    r.y + 1.0,
                    r.right() - tx - tk.sp.x4,
                    r.h - 2.0,
                    *focus,
                    "Search",
                );
            }
            Look::Legend { modc, padx, pady } => {
                // La legende de la maquette : un trait de 26 px et son nom,
                // 14 px entre eux ; un voile du creux dessous (un noeud peut
                // passer derriere).
                rrect(
                    cv,
                    r.x - tk.s(4.0),
                    r.y - tk.s(2.0),
                    r.w + tk.s(8.0),
                    r.h + tk.s(4.0),
                    tk.r.chip,
                    c.field.fade(0.85),
                );
                let mut x = r.x;
                let cy = r.cy();
                let sw = tk.s(26.0);
                let g = tk.s(5.0);
                let items: [(&str, Color, f32, u8); 7] = [
                    ("Audio", c.faint, 2.5, 1),
                    ("MIDI", midi_blue(), 1.4, 2),
                    ("Modulation", *modc, 1.8, 3),
                    ("Pad X", *padx, 1.8, 0),
                    ("Pad Y", *pady, 1.8, 0),
                    ("Roll", c.dim, 1.2, 4),
                    ("Depth", c.warn, 0.0, 5),
                ];
                for (name, col, w, kind) in items {
                    match kind {
                        4 => {
                            let d = dashes(
                                &[(x + tk.s(3.0), cy), (x + sw - tk.s(2.0), cy)],
                                tk.stroke(4.0),
                                tk.stroke(4.0),
                            );
                            cv.stroke_path(&d, tk.stroke(w), col);
                        }
                        5 => {
                            cv.fill_circle(x + tk.s(6.0), cy, tk.stroke(5.0), c.field);
                            cv.fill_circle(x + tk.s(6.0), cy, tk.stroke(4.0), col);
                        }
                        _ => {
                            cv.line(x + tk.s(5.0), cy, x + sw - tk.s(2.0), cy, tk.stroke(w), col);
                            match kind {
                                1 => {
                                    cv.fill_circle(x + tk.s(5.0), cy, tk.stroke(4.0), c.key_white);
                                    cv.stroke_circle(
                                        x + tk.s(5.0),
                                        cy,
                                        tk.stroke(4.0),
                                        1.0,
                                        c.seam,
                                    );
                                }
                                2 => {
                                    cv.fill_circle(x + tk.s(5.0), cy, tk.stroke(3.25), c.field);
                                    cv.stroke_circle(
                                        x + tk.s(5.0),
                                        cy,
                                        tk.stroke(3.25),
                                        tk.stroke(1.5),
                                        col,
                                    );
                                }
                                3 => cv.fill_circle(x + tk.s(5.0), cy, tk.stroke(3.25), col),
                                _ => {}
                            }
                        }
                    }
                    let lx = x + if kind == 5 { tk.s(12.0) } else { sw } + g;
                    let lw = tk.text_w(F::Small, name) + 2.0;
                    if lx + lw > r.right() {
                        break;
                    }
                    put(
                        text,
                        cv,
                        tk,
                        F::Small,
                        R::new(lx, r.y, lw, r.h),
                        name,
                        c.dim,
                        Align::Left,
                    );
                    x = lx + lw + tk.s(14.0);
                }
            }
            Look::LinkChip { label, color } => {
                let rr = tk.r.ctl;
                let bg = if hov { tk.hover(c.raised) } else { c.raised };
                rrect(cv, r.x, r.y, r.w, r.h, rr, bg);
                rline(cv, r.x, r.y, r.w, r.h, rr, 1.0, c.seam);
                let ds = tk.s(7.0);
                let x = r.x + tk.s(8.0);
                cv.fill_circle(x + ds / 2.0, r.cy(), ds / 2.0, *color);
                let tx = x + ds + tk.sp.x5;
                put(
                    text,
                    cv,
                    tk,
                    F::Label,
                    R::new(tx, r.y, (r.right() - tx - tk.s(6.0)).max(0.0), r.h),
                    label,
                    if hov { c.bright } else { c.text_hi },
                    Align::Left,
                );
            }
            _ => return false,
        }
        true
    }
}
