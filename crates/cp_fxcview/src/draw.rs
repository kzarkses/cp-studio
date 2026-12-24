//! Le dessin des elements, d'apres les jetons (`cp_ui::tokens`) : les
//! rayons, les hauteurs, les polices et les couleurs viennent d'une seule
//! source, tiree du theme de REAPER (son fond, son accent). Aucune couleur a
//! nous, aucun rayon au hasard ; rien de carre dans un conteneur arrondi.

use cp_fxc::slots::{Band, band_of, long_label};
use cp_gfx::path::Path;
use cp_gfx::text::{Align, TextCache};
use cp_gfx::{Canvas, Color};
use cp_ui::paint::{Corners, rline, rline_c, rrect, rrect_c};
use cp_ui::pop::R as PR;
use cp_ui::tokens::Type;
use cp_ui::{Icon, IconCache, Theme, Tokens, topbar};

use crate::build::{Chip, Disp, F, Item, Look, PadLook, Ring, Shade, Tone, src_color};
use crate::{Ctl, R, View};

/// Une couleur plus opaque (le bord d'une teinte).
fn stronger(c: Color, k: f32) -> Color {
    Color {
        a: (c.a as f32 * k).min(255.0) as u8,
        ..c
    }
}

/// Le point d'un bouton tourne pour la valeur `v` (270 degres, l'ecart en
/// bas).
fn knob_pt(cx: f32, cy: f32, r: f32, v: f64) -> (f32, f32) {
    let a = (-135.0 + 270.0 * v.clamp(0.0, 1.0)) as f32 * std::f32::consts::PI / 180.0;
    (cx + r * a.sin(), cy - r * a.cos())
}

#[allow(clippy::too_many_arguments)]
fn arc(cv: &mut Canvas<'_>, cx: f32, cy: f32, r: f32, v0: f64, v1: f64, w: f32, c: Color) {
    let (a, b) = (v0.min(v1), v0.max(v1));
    if b - a < 1e-4 {
        return;
    }
    // Un polygone : l'arc exterieur, puis l'interieur a l'envers. Un seul
    // remplissage, sans les recouvrements d'un trait (et dix fois moins
    // cher).
    let n = ((b - a) * (r as f64).max(8.0) * 1.2)
        .ceil()
        .clamp(3.0, 96.0) as usize;
    let (ro, ri) = (r + w / 2.0, (r - w / 2.0).max(0.0));
    let mut p = Path::new();
    for i in 0..=n {
        let v = a + (b - a) * i as f64 / n as f64;
        let (x, y) = knob_pt(cx, cy, ro, v);
        if i == 0 {
            p.move_to(x, y);
        } else {
            p.line_to(x, y);
        }
    }
    for i in (0..=n).rev() {
        let v = a + (b - a) * i as f64 / n as f64;
        let (x, y) = knob_pt(cx, cy, ri, v);
        p.line_to(x, y);
    }
    p.close();
    cv.fill_path(&p, c);
}

/// Un cercle en tirets (des tirets de `on` px, autant de vide) : la cible
/// d'une pastille portee.
fn dashed_circle(cv: &mut Canvas<'_>, cx: f32, cy: f32, r: f32, w: f32, on: f32, c: Color) {
    let tau = std::f32::consts::TAU;
    let n = ((tau * r / (2.0 * on.max(1.0))).floor() as usize).max(4);
    let step = tau / n as f32;
    let mut p = Path::new();
    for k in 0..n {
        let a0 = step * k as f32;
        for (i, a) in [a0, a0 + step * 0.25, a0 + step * 0.5].iter().enumerate() {
            let (x, y) = (cx + r * a.cos(), cy + r * a.sin());
            if i == 0 {
                p.move_to(x, y);
            } else {
                p.line_to(x, y);
            }
        }
    }
    cv.stroke_path(&p, w, c);
}

/// Un texte dans sa boite, avec la police et l'espacement de son role.
#[allow(clippy::too_many_arguments)]
pub(crate) fn put(
    text: &mut TextCache,
    cv: &mut Canvas<'_>,
    t: Type,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    s: &str,
    c: Color,
    align: Align,
) {
    text.draw_in_t(cv, t.font, x, y, w, h, s, c, align, t.track);
}

/// Une icone centree dans un rectangle.
fn icon_at(icons: &mut IconCache, cv: &mut Canvas<'_>, ic: Icon, r: R, sz: u16, c: Color) {
    icons.draw(
        cv,
        ic,
        (r.cx() - sz as f32 / 2.0).round(),
        (r.cy() - sz as f32 / 2.0).round(),
        sz,
        c,
        false,
    );
}

/// Un bord en tirets d'un pixel (le son d'une couche, le depot d'un effet) :
/// des tirets sur les cotes droits, les coins pleins.
#[allow(clippy::too_many_arguments)]
pub(crate) fn dashed(cv: &mut Canvas<'_>, r: R, rr: f32, on: f32, off: f32, c: Color) {
    let (x0, y0) = (r.x.round(), r.y.round());
    let (x1, y1) = (r.right().round(), r.bottom().round());
    let k = rr.ceil();
    cv.dash_h(x0 + k, x1 - k, y0, on, off, c);
    cv.dash_h(x0 + k, x1 - k, y1 - 1.0, on, off, c);
    cv.dash_v(x0, y0 + k, y1 - k, on, off, c);
    cv.dash_v(x1 - 1.0, y0 + k, y1 - k, on, off, c);
    for (qx, qy) in [(x0, y0), (x1 - k, y0), (x0, y1 - k), (x1 - k, y1 - k)] {
        if cv.push_clip(qx, qy, k, k) {
            rline(cv, x0, y0, x1 - x0, y1 - y0, rr, 1.0, c);
        }
        cv.pop_clip();
    }
}

/// Les couleurs d'un controle (fond, bord, texte) : allume = l'accent,
/// eteint = la case posee ; desactive, jamais l'accent (un « STOP » gris
/// sur vert se lisait comme une panne).
fn control(tk: &Tokens, on: bool, hov: bool, enabled: bool) -> (Color, Option<Color>, Color) {
    let c = &tk.c;
    if !enabled {
        (c.raised, Some(c.seam), c.disabled)
    } else if on {
        (
            if hov { c.accent_hover } else { c.accent },
            None,
            c.on_accent,
        )
    } else {
        (
            if hov { tk.hover(c.raised) } else { c.raised },
            Some(c.seam),
            if hov { c.bright } else { c.text },
        )
    }
}

impl View {
    /// Dessine la derniere image construite.
    pub fn draw(
        &self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        icons: &mut IconCache,
        th: &Theme,
    ) {
        let tk = Tokens::of(th);
        // Les elements du champ de PATCH suivent son zoom.
        let ftk = self.field_tokens(th);
        let clips: Vec<(u8, R)> = self
            .items()
            .iter()
            .filter_map(|i| match i.look {
                Look::Clip(z) => Some((z, i.r)),
                _ => None,
            })
            .collect();
        let mut cur: Option<u8> = None;
        // Le grand editeur ouvert : ce que sa carte cache ne se dessine pas.
        let occl = self.big_occluder();
        let veil = self.big_veil_index().unwrap_or(usize::MAX);
        for (k, it) in self.items().iter().enumerate() {
            if k < veil {
                if let Some(o) = occl {
                    let m = tk.s(16.0);
                    if it.r.x - m >= o.x
                        && it.r.y - m >= o.y
                        && it.r.right() + m <= o.right()
                        && it.r.bottom() + m <= o.bottom()
                    {
                        continue;
                    }
                }
            }
            if it.clip != cur {
                if cur.is_some() {
                    cv.pop_clip();
                }
                cur = it.clip;
                if let Some(z) = cur {
                    let r = clips
                        .iter()
                        .find(|c| c.0 == z)
                        .map_or(R::default(), |c| c.1);
                    cv.push_clip(r.x, r.y, r.w, r.h);
                }
            }
            // Hors de la zone a repeindre (et de la zone qui defile) : rien.
            let c = cv.clip();
            let m = tk.s(16.0).max(crate::damage::ring_over(it, tk.scale));
            if it.r.x - m > c.right() as f32
                || it.r.right() + m < c.x as f32
                || it.r.y - m > c.bottom() as f32
                || it.r.bottom() + m < c.y as f32
            {
                continue;
            }
            let tki = if it.clip == Some(crate::patch::FIELD) {
                &ftk
            } else {
                &tk
            };
            self.draw_item(cv, text, icons, tki, it);
        }
        if cur.is_some() {
            cv.pop_clip();
        }
        // Par-dessus : la zone tiree, la pastille portee, les onglets.
        if let Some(z) = self.zone_preview {
            cv.fill_rect(z.x, z.y, z.w, z.h, tk.c.accent.fade(0.08));
            cv.dash_rect(
                z.x,
                z.y,
                z.w,
                z.h,
                tk.s(4.0),
                tk.s(3.0),
                tk.c.bright.fade(0.85),
            );
        }
        // La ou tomberait l'onglet qu'on tire.
        if let Some(z) = self.drop_preview {
            rrect(cv, z.x, z.y, z.w, z.h, tk.r.panel, tk.c.accent.fade(0.16));
            rline(cv, z.x, z.y, z.w, z.h, tk.r.panel, 1.0, tk.c.accent);
        }
        if let Some((slot, x, y)) = self.carry {
            let c = src_color(th, slot);
            // Le cable en tirets, du point de depart a la pastille (la
            // maquette ModPopup) : il suit le point porte.
            if let Some(crate::Drag::Source { x0, y0, .. }) = &self.drag {
                let lift = ((x - x0).abs() * 0.25).max(tk.s(30.0));
                let top = y0.min(y) - lift;
                let b = [
                    (*x0, *y0),
                    (x0 + (x - x0) / 3.0, top),
                    (x0 + (x - x0) * 2.0 / 3.0, top),
                    (x, y),
                ];
                let pts: Vec<(f32, f32)> = (0..=32)
                    .map(|i| crate::patch::bz(b, i as f32 / 32.0))
                    .collect();
                let d = crate::patch_draw::dashes(&pts, tk.s(5.0), tk.s(4.0));
                cv.stroke_path(&d, tk.stroke(1.6), c);
            }
            cv.fill_circle(x, y, tk.s(11.0), c.fade(0.25));
            cv.fill_circle(x, y, tk.s(5.5), c);
            // Ce que le lacher fera ici (« + Cutoff », « Shape 1 amount ») ;
            // ailleurs, le nom de la source.
            let hint = !self.carry_hint.is_empty();
            let l = if hint {
                self.carry_hint.clone()
            } else {
                long_label(slot)
            };
            let f = tk.font(F::Label);
            let w = text.measure_t(f.font, &l, f.track) + 2.0 * tk.s(6.0);
            let (bx, by, bh) = (x + tk.s(12.0), y + tk.s(8.0), tk.h.sm);
            rrect(cv, bx, by, w, bh, tk.r.ctl, tk.c.badge);
            rline(cv, bx, by, w, bh, tk.r.ctl, 1.0, c.fade(0.6));
            let fg = if hint { tk.c.value } else { c };
            put(text, cv, f, bx, by, w, bh, &l, fg, Align::Center);
        }
        // Un pattern porte : sa pastille suit la souris (hors de la fenetre,
        // la vue d'arrivee montre ou il tombe).
        if let Some((ks, _)) = self.pattern_carry() {
            let (x, y) = self.mouse;
            let l = cp_fxc::seqclip::clip_name(ks);
            let f = tk.font(F::Label);
            let w = text.measure_t(f.font, &l, f.track) + 2.0 * tk.s(6.0);
            let (bx, by, bh) = (x + tk.s(12.0), y + tk.s(8.0), tk.h.sm);
            rrect(cv, bx, by, w, bh, tk.r.ctl, tk.c.badge);
            rline(cv, bx, by, w, bh, tk.r.ctl, 1.0, tk.c.accent);
            put(text, cv, f, bx, by, w, bh, &l, tk.c.value, Align::Center);
        }
        let (w, h) = (cv.width() as f32, cv.height() as f32);
        self.dock.draw(cv, text, th, w, h, false);
        // Un popover ouvert (menu, saisie, reglages) : par-dessus tout.
        if let Some(pop) = &self.pop {
            pop.draw(cv, th, text, icons);
        }
    }

    /// Le cout de chaque sorte d'element (pour mesurer).
    #[doc(hidden)]
    pub fn draw_profile(
        &self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        icons: &mut IconCache,
        th: &Theme,
    ) -> Vec<(String, f64, usize)> {
        let tk = Tokens::of(th);
        let ftk = self.field_tokens(th);
        let mut acc: std::collections::BTreeMap<String, (f64, usize)> = Default::default();
        for it in self.items() {
            let full = format!("{:?}", it.look);
            let mut name = full.split([' ', '(', '{']).next().unwrap_or("").to_string();
            // Les fonds se distinguent par leur teinte (zone, carte, puits...).
            if let Look::Panel(sh) = it.look {
                let sh = format!("{sh:?}");
                name = format!("Panel:{}", sh.split(['(', ' ']).next().unwrap_or(""));
            }
            let t0 = std::time::Instant::now();
            let tki = if it.clip == Some(crate::patch::FIELD) {
                &ftk
            } else {
                &tk
            };
            self.draw_item(cv, text, icons, tki, it);
            let e = acc.entry(name).or_default();
            e.0 += t0.elapsed().as_secs_f64() * 1000.0;
            e.1 += 1;
        }
        let mut v: Vec<(String, f64, usize)> =
            acc.into_iter().map(|(k, (t, n))| (k, t, n)).collect();
        v.sort_by(|a, b| b.1.total_cmp(&a.1));
        v
    }

    /// Les jetons du champ de PATCH (l'echelle fois le zoom).
    fn field_tokens(&self, th: &Theme) -> Tokens {
        if !self.patch.on {
            return Tokens::of(th);
        }
        let mut zt = th.clone();
        zt.scale = self.patch.cam.k.max(0.05);
        Tokens::of(&zt)
    }

    fn hovered(&self, it: &Item) -> bool {
        it.ctl != Ctl::None && self.hover == it.ctl
    }

    fn draw_item(
        &self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        icons: &mut IconCache,
        tk: &Tokens,
        it: &Item,
    ) {
        let r = it.r;
        let s = tk.scale;
        let c = &tk.c;
        let hov = self.hovered(it);
        match &it.look {
            Look::Sample { name } => {
                // La maquette : un creux borde de tirets, une petite onde
                // d'accent, le nom.
                let rr = tk.r.ctl;
                let bg = if hov { tk.hover(c.field) } else { c.field };
                rrect(cv, r.x, r.y, r.w, r.h, rr, bg);
                dashed(cv, r, rr, tk.s(3.0), tk.s(3.0), c.tick);
                let isz = tk.icon.md as f32;
                let (ix, iy) = (r.x + tk.inset.field_x, (r.cy() - isz / 2.0).round());
                let u = isz / 12.0;
                for (k, (a, b)) in [(3.0, 9.0), (2.0, 10.0), (4.0, 8.0), (1.0, 11.0), (3.0, 9.0)]
                    .iter()
                    .enumerate()
                {
                    cv.fill_rect(
                        (ix + (2.0 + 2.0 * k as f32) * u).round(),
                        iy + a * u,
                        tk.stroke(1.3).max(1.0),
                        (b - a) * u,
                        c.accent,
                    );
                }
                let tx = ix + isz + tk.sp.x6;
                put(
                    text,
                    cv,
                    tk.font(F::Label),
                    tx,
                    r.y,
                    r.right() - tx - tk.inset.field_x,
                    r.h,
                    name,
                    c.bright,
                    Align::Left,
                );
            }
            Look::Menu {
                label,
                on,
                enabled,
                small,
            } => {
                // Une puce de menu (la maquette) : 7 px, le nom, 4 px, une
                // fleche de 8 px, 7 px ; la fleche suit le nom.
                let (role, rr) = if *small {
                    (F::Small, tk.r.chip)
                } else {
                    (F::Label, tk.r.ctl)
                };
                let (bg, line, fg) = control(tk, *on, hov && *enabled, *enabled);
                let fg = if !*on && *enabled && !hov {
                    c.text_hi
                } else {
                    fg
                };
                rrect(cv, r.x, r.y, r.w, r.h, rr, bg);
                if let Some(l) = line {
                    rline(cv, r.x, r.y, r.w, r.h, rr, 1.0, l);
                }
                let f = tk.font(role);
                if *small {
                    // La petite (les patterns) : son nom seul, centre (la
                    // maquette n'y met pas de fleche).
                    put(
                        text,
                        cv,
                        f,
                        r.x + 2.0,
                        r.y,
                        r.w - 4.0,
                        r.h,
                        label,
                        fg,
                        Align::Center,
                    );
                    return;
                }
                let pad = tk.inset.chip_x;
                let isz = tk.icon.xs;
                let room = (r.w - 2.0 * pad - tk.sp.x4 - isz as f32).max(0.0);
                let tw = text.measure_t(f.font, label, f.track).min(room);
                put(
                    text,
                    cv,
                    f,
                    r.x + pad,
                    r.y,
                    room,
                    r.h,
                    label,
                    fg,
                    Align::Left,
                );
                let ix = (r.x + pad + tw + tk.sp.x4).min(r.right() - pad - isz as f32);
                icons.draw(
                    cv,
                    Icon::ChevronDown,
                    ix.round(),
                    (r.cy() - isz as f32 / 2.0).round(),
                    isz,
                    if *on { fg } else { c.dim },
                    false,
                );
            }
            Look::Tab { label, active, die } => {
                // L'onglet de la maquette : 27 px, arrondi en haut (5),
                // ouvert en bas sur le trait de la barre ; le choisi a le
                // fond du panneau, le texte clair et 2 px d'accent sous son
                // bord du haut.
                let rr = tk.r.band;
                let bg = if *active {
                    c.panel
                } else if hov {
                    tk.hover(c.bg)
                } else {
                    c.bg
                };
                if cv.push_clip(r.x, r.y, r.w, r.h) {
                    rrect(cv, r.x, r.y, r.w, r.h + rr + 1.0, rr, bg);
                    rline(cv, r.x, r.y, r.w, r.h + rr + 1.0, rr, 1.0, c.seam);
                    if *active {
                        let t = tk.s(2.0);
                        if cv.push_clip(r.x + 1.0, r.y + 1.0, r.w - 2.0, t) {
                            rrect(cv, r.x + 1.0, r.y + 1.0, r.w - 2.0, r.h, rr - 1.0, c.accent);
                        }
                        cv.pop_clip();
                    }
                }
                cv.pop_clip();
                put(
                    text,
                    cv,
                    tk.font(F::Caps),
                    r.x,
                    r.y + 1.0,
                    r.w - die,
                    r.h - 1.0,
                    label,
                    if *active { c.bright } else { c.dim },
                    Align::Center,
                );
            }
            Look::Clip(_) => {}
            Look::Panel(sh) => self.draw_panel(cv, tk, it, *sh),
            Look::Seam { row, grab, on } => {
                // Le trait (sans la prise qui deborde), et au milieu une
                // pastille allongee dans son sens : au tiers de sa largeur au
                // repos, aux deux tiers et claire sous la souris.
                let (x, y, w, h) = if *row {
                    (r.x + grab, r.y, r.w - 2.0 * grab, r.h)
                } else {
                    (r.x, r.y + grab, r.w, r.h - 2.0 * grab)
                };
                let (thick, long) = if *row { (w, h) } else { (h, w) };
                if *on {
                    rrect(cv, x, y, w, h, thick / 2.0, c.select);
                }
                let (t, l, col) = if *on {
                    (thick * 2.0 / 3.0, tk.s(34.0), c.bright)
                } else {
                    (thick / 3.0, tk.s(26.0), c.tick)
                };
                let (t, l) = (t.round().max(1.0), l.round().min(long * 0.5));
                let (pw, ph) = if *row { (t, l) } else { (l, t) };
                let (px, py) = (x + ((w - pw) / 2.0).round(), y + ((h - ph) / 2.0).round());
                rrect(cv, px, py, pw, ph, t / 2.0, col);
            }
            Look::Text {
                s: t,
                font: f,
                color,
                align,
            } => {
                let col = if hov && matches!(it.ctl, Ctl::Sel(_) | Ctl::FxHead(_)) {
                    color.mix(c.bright, 0.5)
                } else {
                    *color
                };
                put(text, cv, tk.font(*f), r.x, r.y, r.w, r.h, t, col, *align);
            }
            Look::Sep => cv.fill_rect(r.x, r.y, r.w, 1.0, c.row_line),
            Look::Button {
                label,
                icon,
                on,
                enabled,
                tone,
            } => {
                self.draw_button(
                    cv, text, icons, tk, r, hov, label, *icon, *on, *enabled, *tone,
                );
            }
            Look::Seg {
                label,
                icon,
                sel,
                first,
                last,
                font,
            } => {
                // Un choix segmente : les parts se touchent, un bord commun
                // d'un pixel ; les coins du dehors arrondis (4), les
                // jointures droites.
                let k = Corners::seg(*first, *last);
                let rr = tk.r.ctl;
                let bg = if *sel {
                    c.accent
                } else if hov {
                    tk.hover(c.raised)
                } else {
                    c.raised
                };
                rrect_c(cv, r.x, r.y, r.w, r.h, rr, k, bg);
                let bw = if *last { r.w } else { r.w + 1.0 };
                rline_c(cv, r.x, r.y, bw, r.h, rr, 1.0, k, c.seam);
                let fg = if *sel {
                    c.on_accent
                } else if hov {
                    c.bright
                } else {
                    c.text
                };
                let f = tk.font(*font);
                let isz = if r.h <= tk.s(20.0) {
                    tk.icon.md
                } else {
                    tk.icon.lg
                };
                match icon {
                    Some(ic) if label.is_empty() => icon_at(icons, cv, *ic, r, isz, fg),
                    Some(ic) => {
                        let lw = text.measure_t(f.font, label, f.track);
                        let total = isz as f32 + tk.sp.x5 + lw;
                        let x0 = (r.cx() - total / 2.0).round();
                        icon_at(icons, cv, *ic, R::new(x0, r.y, isz as f32, r.h), isz, fg);
                        put(
                            text,
                            cv,
                            f,
                            x0 + isz as f32 + tk.sp.x5,
                            r.y,
                            lw + 2.0,
                            r.h,
                            label,
                            fg,
                            Align::Left,
                        );
                    }
                    None => put(
                        text,
                        cv,
                        f,
                        r.x + 2.0,
                        r.y,
                        r.w - 4.0,
                        r.h,
                        label,
                        fg,
                        Align::Center,
                    ),
                }
            }
            Look::Field {
                text: t,
                modified,
                muted,
            } => {
                // Un nom de la barre (preset, instantane) : un creux carre
                // qui remplit la hauteur de son groupe (le groupe porte
                // l'arrondi) ; le point ambre d'un preset modifie, le nom, la
                // fleche juste apres.
                let bg = if hov { tk.hover(c.field) } else { c.field };
                cv.fill_rect(r.x, r.y, r.w, r.h, bg);
                let pad = tk.s(6.0);
                let mut x = r.x + pad;
                if *modified {
                    let d = tk.s(6.0);
                    cv.fill_circle(x + d / 2.0, r.cy(), d / 2.0, c.warn);
                    x += d + tk.sp.x5;
                }
                // (Tres courte, la place est au nom : on y clique quand meme.)
                let interactive = it.ctl != Ctl::None && r.w >= tk.s(56.0);
                let isz = tk.icon.sm;
                let room = (r.right()
                    - x
                    - pad
                    - if interactive {
                        isz as f32 + tk.sp.x5
                    } else {
                        0.0
                    })
                .max(0.0);
                let f = tk.font(F::Body);
                let tw = text.measure_t(f.font, t, f.track).min(room);
                put(
                    text,
                    cv,
                    f,
                    x,
                    r.y,
                    room,
                    r.h,
                    t,
                    if *muted { c.dim } else { c.bright },
                    Align::Left,
                );
                if interactive {
                    let ix = (x + tw + tk.sp.x5).min(r.right() - pad - isz as f32);
                    icons.draw(
                        cv,
                        Icon::ChevronDown,
                        ix.round(),
                        (r.cy() - isz as f32 / 2.0).round(),
                        isz,
                        if *muted { c.dim } else { c.bright },
                        false,
                    );
                }
            }
            Look::Chip {
                label,
                on,
                standby,
                amber: am,
                enabled,
                kind,
            } => {
                let (role, rr, off_bg, off_fg, bordered) = match kind {
                    Chip::Raised => (F::Label, tk.r.ctl, c.raised, c.text, false),
                    Chip::Power => (F::LabelBold, tk.r.ctl, c.raised, c.text, false),
                    Chip::Axis => (F::SmallBold, tk.r.chip, c.raised, c.text, true),
                    Chip::Cell => (F::Small, tk.r.chip, c.field, c.label, true),
                    Chip::Pair => (F::Small, tk.r.chip, c.field, c.dim, true),
                    Chip::Caps => (F::Seg, tk.r.ctl, c.raised, c.text, false),
                };
                let hv = hov && *enabled;
                let (bg, line, fg) = if !*enabled {
                    (off_bg, Some(c.seam), c.disabled)
                } else if *am && *on {
                    (c.warn, None, c.on_accent)
                } else if *on {
                    (
                        if hv { c.accent_hover } else { c.accent },
                        None,
                        c.on_accent,
                    )
                } else if *standby {
                    (off_bg, Some(c.accent), c.accent)
                } else {
                    (
                        if hv { tk.hover(off_bg) } else { off_bg },
                        Some(c.seam),
                        if hv { c.bright } else { off_fg },
                    )
                };
                rrect(cv, r.x, r.y, r.w, r.h, rr, bg);
                if let Some(l) = line.or(bordered.then_some(c.seam)) {
                    rline(cv, r.x, r.y, r.w, r.h, rr, 1.0, l);
                }
                if !label.is_empty() {
                    put(
                        text,
                        cv,
                        tk.font(role),
                        r.x + 1.0,
                        r.y,
                        r.w - 2.0,
                        r.h,
                        label,
                        fg,
                        Align::Center,
                    );
                }
            }
            Look::IconChip {
                icon,
                on,
                enabled,
                color,
            } => {
                let hv = hov && *enabled;
                let cc = color.unwrap_or(c.accent);
                let (bg, line, fg) = if !*enabled {
                    (c.raised, Some(c.seam), c.disabled)
                } else if *on {
                    (cc, None, c.on_accent)
                } else {
                    (
                        if hv { tk.hover(c.raised) } else { c.raised },
                        Some(c.seam),
                        if hv { c.bright } else { c.text },
                    )
                };
                let small = r.w.min(r.h) <= tk.s(20.0);
                let rr = if small { tk.r.chip } else { tk.r.ctl };
                rrect(cv, r.x, r.y, r.w, r.h, rr, bg);
                if let Some(l) = line {
                    rline(cv, r.x, r.y, r.w, r.h, rr, 1.0, l);
                }
                let sz = if r.w.min(r.h) <= tk.s(18.0) {
                    tk.icon.sm
                } else if small {
                    tk.icon.md
                } else {
                    tk.icon.lg
                };
                icon_at(icons, cv, *icon, r, sz, fg);
            }
            Look::Pill {
                color,
                label,
                driven,
            } => {
                // Une pastille ronde (X, Y du pad) : la source qui la mene la
                // borde de sa couleur, sur le fond d'une tuile choisie.
                let rr = r.h / 2.0;
                let bg = if *driven {
                    c.select
                } else if hov {
                    tk.hover(c.raised)
                } else {
                    c.raised
                };
                rrect(cv, r.x, r.y, r.w, r.h, rr, bg);
                rline(
                    cv,
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    rr,
                    1.0,
                    if *driven { *color } else { c.seam },
                );
                let tx = r.x + tk.inset.field_x + tk.s(7.0) + tk.sp.x5;
                put(
                    text,
                    cv,
                    tk.font(F::Label),
                    tx,
                    r.y,
                    r.right() - tx - tk.sp.x4,
                    r.h,
                    label,
                    c.bright,
                    Align::Left,
                );
            }
            Look::Scroll { pos, len, active } => {
                let col = if hov || *active {
                    c.text.fade(0.38)
                } else {
                    c.text.fade(0.2)
                };
                rrect(cv, r.x, r.y + pos, r.w, *len, r.w / 2.0, col);
            }
            Look::Search { focus, .. } => {
                // Le filtre de la maquette : un creux borde, la loupe de
                // 11 px, le texte en 12 px ; le clavier : un bord d'accent.
                let rr = tk.r.ctl;
                rrect(cv, r.x, r.y, r.w, r.h, rr, c.field);
                let line = if *focus {
                    c.accent
                } else if hov {
                    tk.hover(c.seam)
                } else {
                    c.seam
                };
                rline(cv, r.x, r.y, r.w, r.h, rr, 1.0, line);
                let isz = tk.icon.md;
                let ir = R::new(r.x + tk.inset.field_x, r.y, isz as f32, r.h);
                icon_at(icons, cv, Icon::Search, ir, isz, c.dim);
                let tx = ir.right() + tk.sp.x6;
                let mut tf = self.search.clone();
                tf.draw_bare(
                    cv,
                    text,
                    tk,
                    tx,
                    r.y + 1.0,
                    r.right() - tx - tk.sp.x4,
                    r.h - 2.0,
                    *focus,
                    "Filter",
                );
            }
            Look::Badge { text: t, color } => {
                rrect(cv, r.x, r.y, r.w, r.h, r.h / 2.0, color.fade(0.16));
                put(
                    text,
                    cv,
                    tk.font(F::Label),
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    t,
                    *color,
                    Align::Center,
                );
            }
            Look::Count { text: t, lit } => {
                rrect(cv, r.x, r.y, r.w, r.h, r.h / 2.0, c.field);
                put(
                    text,
                    cv,
                    tk.font(F::Small),
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    t,
                    if *lit { c.value } else { c.dim },
                    Align::Center,
                );
            }
            Look::Bubble { text: t } => {
                // La bulle de la maquette : 11 px, ligne de 16, 6 px de
                // chaque cote, 3 px d'arrondi, la valeur vive sur le plus
                // sombre.
                if !t.is_empty() {
                    let f = tk.font(F::Label);
                    let w = (text.measure_t(f.font, t, f.track) + 2.0 * tk.s(6.0)).min(r.w);
                    let x = (r.x + (r.w - w) / 2.0).round();
                    rrect(cv, x, r.y, w, r.h, tk.r.chip, c.badge);
                    put(text, cv, f, x, r.y, w, r.h, t, c.value, Align::Center);
                }
            }
            Look::Glyph { icon, color } => {
                let sz = if r.w > tk.s(60.0) && r.h > tk.s(60.0) {
                    tk.s(22.0)
                } else {
                    r.w.min(r.h).min(tk.s(14.0)).max(tk.s(8.0))
                } as u16;
                icon_at(icons, cv, *icon, r, sz, *color);
            }
            Look::Scrim => {
                if !crate::big::clip_hidden(cv, self.big_occluder()) {
                    crate::big::draw_scrim(cv, r);
                }
            }
            Look::Shadow { card } => {
                if !crate::big::clip_hidden(cv, self.big_occluder()) {
                    crate::big::draw_shadow(cv, tk, *card);
                }
            }
            Look::ShapeArea(a) => crate::big::draw_area(cv, text, tk, r, a),
            Look::AmpWell(a) => crate::amp::draw_well(cv, text, tk, r, a),
            Look::Device {
                look,
                off,
                small,
                spec,
            } => crate::devdisp::draw(cv, text, tk, r, look, *off, *small, spec.as_deref()),
            Look::Grip => {
                // Six points (la maquette : 6 x 14, des traits ronds de 2).
                let col = if hov { c.text } else { c.faint };
                let (cx, cy) = (r.cx(), r.cy());
                for (dx, dy) in [
                    (-1.5, -5.0),
                    (1.5, -5.0),
                    (-1.5, 0.0),
                    (1.5, 0.0),
                    (-1.5, 5.0),
                    (1.5, 5.0),
                ] {
                    cv.fill_circle(cx + dx * s, cy + dy * s, s, col);
                }
            }
            Look::Sign { path, color } => {
                let mut p = Path::new();
                let k = r.w.min(r.h) / 12.0;
                cp_ui::svg::path_data(
                    path,
                    cp_ui::svg::Xf {
                        k,
                        ox: r.x,
                        oy: r.y,
                    },
                    &mut p,
                );
                cv.stroke_path(&p, 1.4 * s, *color);
            }
            Look::Slider { v, enabled } => {
                // La maquette : une piste de 6 px, l'accent jusqu'a la
                // valeur, un pouce de 6 x 14.
                let th6 = tk.s(6.0).min(r.h);
                let ty = (r.cy() - th6 / 2.0).round();
                rrect(cv, r.x, ty, r.w, th6, th6 / 2.0, c.field);
                let fw = (r.w * *v as f32).clamp(0.0, r.w);
                if fw >= 1.0 {
                    let fill = if !*enabled {
                        c.disabled
                    } else if hov {
                        c.accent_hover
                    } else {
                        c.accent
                    };
                    rrect(cv, r.x, ty, fw, th6, th6 / 2.0, fill);
                }
                let (tw, thh) = (tk.s(6.0), tk.s(14.0).min(r.h));
                rrect(
                    cv,
                    (r.x + fw - tw / 2.0).round(),
                    (r.cy() - thh / 2.0).round(),
                    tw,
                    thh,
                    tk.r.cell,
                    c.text_hi,
                );
            }
            Look::AmpPreset { label, drawn } => {
                crate::amp::draw_preset(cv, text, icons, tk, r, hov, label, *drawn)
            }
            Look::ShapeHead {
                x,
                y,
                top,
                bottom,
                color,
            } => {
                if *bottom > *top {
                    crate::big::draw_head(cv, tk, *x, *y, *top, *bottom, *color);
                }
            }
            Look::Wave { pts, color, phase } => {
                // La forme en grand (la maquette : un creux sans bord, le
                // trait de 1,6 px dans la couleur de la source).
                rrect(cv, r.x, r.y, r.w, r.h, tk.r.ctl, c.field);
                let ir = R::new(
                    r.x + tk.sp.x4,
                    r.y + r.h * 0.1,
                    r.w - 2.0 * tk.sp.x4,
                    r.h * 0.8,
                );
                let mut path = Path::new();
                for (i, (t, v)) in pts.iter().enumerate() {
                    let (x, y) = (ir.x + ir.w * *t, ir.bottom() - ir.h * *v);
                    if i == 0 {
                        path.move_to(x, y);
                    } else {
                        path.line_to(x, y);
                    }
                }
                cv.stroke_path(&path, tk.stroke(1.6), *color);
                if let Some((t, v)) = phase {
                    let x = ir.x + ir.w * *t;
                    cv.fill_rect(
                        x.round(),
                        r.y + tk.sp.x4,
                        1.0,
                        r.h - 2.0 * tk.sp.x4,
                        c.text.fade(0.22),
                    );
                    cv.fill_circle(
                        x,
                        ir.bottom() - ir.h * *v,
                        tk.s(3.5),
                        color.mix(c.bright, 0.4),
                    );
                }
            }
            Look::Knob {
                v,
                rings,
                live,
                label,
                value,
                hl,
                size,
                enabled,
                bipolar,
                dim,
                face,
                ..
            } => {
                if *face != crate::osc::Face::Dial {
                    let take = *enabled && self.linkable(&it.ctl);
                    let carry = match self.carry {
                        Some((slot, ..)) if take => Some(slot),
                        _ if self.map && take => Some(self.sel_slot),
                        _ => None,
                    };
                    let k = crate::osc::FaceLook {
                        face: *face,
                        v: *v,
                        rings,
                        live: *live,
                        label,
                        value,
                        hl: *hl,
                        bipolar: *bipolar,
                        gesture: self.gesture_on(&it.ctl),
                        hov,
                        carry: carry.map(|n| crate::build::src_color_tk(tk, n)),
                    };
                    crate::osc::draw_face(cv, text, tk, r, &k);
                    return;
                }
                // Le bouton de la maquette : une piste de 3 px (2,5 en
                // petit), un corps #4a4a4a, une aiguille claire ; dessous, son
                // nom (sa valeur au survol et au geste). Le petit bouton sans
                // nom montre sa valeur en bulle (un element a part).
                // Une taille plus petite que la case est posee (un device) ;
                // celle de la case s'arrete a 32 px.
                let cap = if *size < r.w.min(r.h) - 0.5 {
                    *size
                } else {
                    tk.s(32.0)
                };
                let ks = if label.is_empty() {
                    size.min(r.w).min(r.h)
                } else {
                    size.min(r.w).min(r.h - tk.s(16.0)).min(cap)
                }
                .max(tk.s(12.0));
                let cx = r.cx();
                // La maquette : 2 px, un dessin de ks + 10, puis la ligne.
                let cy = if label.is_empty() {
                    r.cy()
                } else {
                    r.y + tk.s(2.0) + ks / 2.0 + tk.s(5.0)
                };
                let gesture = self.gesture_on(&it.ctl);
                if gesture {
                    rrect(cv, r.x, r.y, r.w, r.h, tk.r.band, c.select);
                }
                let live_txt = hov || gesture;
                let rt = ks / 2.0 - tk.s(2.0);
                let tw0 = if ks < tk.s(24.0) { 2.5 * s } else { 3.0 * s };
                // Les anneaux de modulation, dehors. La puce d'un lien visee
                // pendant qu'on porte une pastille epaissit son anneau.
                let hot_ring = self.tray_hot(&it.ctl);
                let mut rm = rt + tk.s(4.0);
                for (j, g) in rings.iter().enumerate() {
                    let Ring {
                        lo,
                        hi,
                        color,
                        thin,
                        dim: rd,
                        swell,
                    } = g;
                    let col = if *rd { c.disabled.fade(0.6) } else { *color };
                    let mut w = if *thin { 1.5 * s } else { 2.5 * s };
                    if hot_ring == Some(j) {
                        w += s;
                    }
                    match swell {
                        // Un montant module (la maquette) : l'arc plein de ce
                        // qu'il parcourt toujours, un fantome fin dedans ;
                        // la fenetre de l'instant respire autour de lui ; un
                        // fantome dehors, la fenetre la plus large.
                        Some(sw) => {
                            let room = 1.5 * s;
                            rm += room;
                            let (a, b) = (lo.min(*hi), lo.max(*hi));
                            arc(cv, cx, cy, rm - w / 2.0 - s, a, b, s, col.fade(0.6));
                            arc(cv, cx, cy, rm, sw.now.0.min(a), a, w, col.fade(0.55));
                            arc(cv, cx, cy, rm, b, sw.now.1.max(b), w, col.fade(0.55));
                            arc(cv, cx, cy, rm, a, b, w, col);
                            arc(
                                cv,
                                cx,
                                cy,
                                rm + w / 2.0 + s,
                                sw.max.0,
                                sw.max.1,
                                s,
                                col.fade(0.6),
                            );
                            rm += room;
                        }
                        None => arc(cv, cx, cy, rm, *lo, *hi, w, col),
                    }
                    rm += if *thin { 2.0 * s } else { 3.0 * s };
                }
                // La piste, puis la valeur (depuis le haut pour un bipolaire).
                arc(cv, cx, cy, rt, 0.0, 1.0, tw0, c.field);
                let base_c = if !*enabled {
                    c.disabled
                } else if *dim {
                    c.dim.mix(c.field, 0.35)
                } else {
                    c.accent
                };
                if *bipolar {
                    arc(cv, cx, cy, rt, 0.5, *v, tw0, base_c);
                } else {
                    arc(cv, cx, cy, rt, 0.0, *v, tw0, base_c);
                }
                // Le corps et son aiguille (la base).
                let rb = (rt - tw0 - s).max(2.0);
                cv.fill_circle(cx, cy, rb, c.select);
                let (px, py) = knob_pt(cx, cy, (rb - s).max(1.0), *v);
                let needle = if *enabled && !*dim { c.bright } else { c.dim };
                cv.line(cx, cy, px, py, 2.0 * s, needle);
                // Le point : ce qui joue.
                if let Some(lv) = live {
                    if (lv - v).abs() > 0.004 || !rings.is_empty() {
                        let (lx, ly) = knob_pt(cx, cy, rt, *lv);
                        cv.fill_circle(lx, ly, (tw0 * 0.8).max(2.0), c.bright);
                    }
                }
                if let Some(col) = hl {
                    cv.stroke_circle(cx, cy, rt + tk.s(4.0), 1.5 * s, col.fade(0.9));
                }
                // Une pastille portee (la maquette ModPopup) : chaque bouton
                // qui peut la recevoir porte un cercle en tirets de sa
                // couleur, dehors ; celui qu'elle vise, un cercle plein et
                // une teinte.
                if let Some((slot, ..)) = self.carry {
                    if *enabled && self.linkable(&it.ctl) {
                        let col = crate::build::src_color_tk(tk, slot);
                        let ro = rm - tk.s(1.0);
                        if hov {
                            cv.fill_circle(cx, cy, ro, col.fade(0.14));
                            cv.stroke_circle(cx, cy, ro, 2.0 * s, col);
                        } else {
                            dashed_circle(cv, cx, cy, ro, 1.5 * s, tk.s(3.0), col);
                        }
                    }
                }
                // Le mode Map : chaque bouton qu'on peut lier porte un fin
                // anneau de la couleur de la source choisie.
                if self.map && *enabled && self.linkable(&it.ctl) {
                    let col = crate::build::src_color_tk(tk, self.sel_slot);
                    cv.stroke_circle(cx, cy, rt + tk.s(4.0), 1.2 * s, col.fade(0.7));
                }
                if !label.is_empty() {
                    let ty = r.y + tk.s(2.0) + ks + tk.s(10.0);
                    let (t, col) = if live_txt && !value.is_empty() {
                        (value, c.value)
                    } else if *dim {
                        (label, c.faint)
                    } else if *enabled {
                        (label, c.label)
                    } else {
                        (label, c.disabled)
                    };
                    put(
                        text,
                        cv,
                        tk.font(F::Label),
                        r.x - tk.s(8.0),
                        ty,
                        r.w + tk.s(16.0),
                        tk.s(14.0),
                        t,
                        col,
                        Align::Center,
                    );
                }
            }
            Look::Fader {
                v,
                label,
                enabled,
                bi,
            } => {
                if let Some(col) = bi {
                    // Une profondeur signee (la maquette) : une barre de
                    // 10 px, remplie depuis le milieu, un trait au milieu.
                    let bh = tk.s(10.0).min(r.h);
                    let ty = (r.cy() - bh / 2.0).round();
                    rrect(cv, r.x, ty, r.w, bh, tk.r.chip, c.field);
                    let (a, b) = (r.x + r.w * 0.5, r.x + r.w * (*v as f32).clamp(0.0, 1.0));
                    let (x0, x1) = (a.min(b), a.max(b));
                    if x1 - x0 >= 1.0 {
                        let fill = if *enabled { *col } else { c.disabled };
                        rrect(cv, x0, ty, x1 - x0, bh, tk.r.chip, fill);
                    }
                    cv.fill_rect(a.round(), ty - tk.s(2.0), 1.0, bh + tk.s(4.0), c.tick);
                    return;
                }
                let fw = (r.w * *v as f32).clamp(0.0, r.w);
                let fill = if hov { c.accent_hover } else { c.accent };
                if r.h < tk.s(4.0) {
                    // Un trait (la longueur d'une voie) : seulement son
                    // remplissage, quand il dit quelque chose.
                    if *enabled && fw > 1.0 {
                        cv.fill_rect(r.x, r.y, fw, r.h, fill.fade(0.7));
                    }
                    return;
                }
                let rr = if r.h <= tk.s(12.0) {
                    tk.r.cell.min(r.h / 2.0)
                } else {
                    tk.r.ctl.min(r.h / 2.0)
                };
                rrect(cv, r.x, r.y, r.w, r.h, rr, c.field);
                if fw > 1.0 {
                    rrect(
                        cv,
                        r.x,
                        r.y,
                        fw,
                        r.h,
                        rr,
                        if *enabled { fill } else { c.disabled.fade(0.5) },
                    );
                }
                if !label.is_empty() && r.h >= tk.s(10.0) {
                    put(
                        text,
                        cv,
                        tk.font(F::Label),
                        r.x,
                        r.y,
                        r.w,
                        r.h,
                        label,
                        c.text,
                        Align::Center,
                    );
                }
            }
            Look::Range { lo, hi } => {
                // La maquette : une piste de 6 px, l'accent entre deux poignees
                // claires de 8 x 14.
                let th6 = tk.s(6.0).min(r.h);
                let ty = r.cy() - th6 / 2.0;
                rrect(cv, r.x, ty, r.w, th6, th6 / 2.0, c.field);
                let (a, b) = (r.x + r.w * *lo as f32, r.x + r.w * *hi as f32);
                rrect(cv, a, ty, (b - a).max(1.0), th6, th6 / 2.0, c.accent);
                let (hw, hh) = (tk.s(8.0), tk.s(14.0));
                for x in [a, b] {
                    rrect(
                        cv,
                        (x - hw / 2.0).round(),
                        (r.cy() - hh / 2.0).round(),
                        hw,
                        hh,
                        tk.r.cell,
                        c.text_hi,
                    );
                }
            }
            Look::Pad(pl) => self.draw_pad(cv, tk, r, pl),
            Look::Dot { color, hollow } | Look::DotGrip { color, hollow, .. } => {
                // Une pastille pleine (la maquette) ; survolee, elle luit (on
                // la tire sur un bouton). `DotGrip` : sa prise la deborde.
                let rr = match &it.look {
                    Look::DotGrip { d, .. } => *d / 2.0,
                    _ => r.w.min(r.h) / 2.0,
                };
                if hov {
                    cv.fill_circle(r.cx(), r.cy(), rr * 2.1, color.fade(0.3));
                }
                if *hollow {
                    cv.stroke_circle(r.cx(), r.cy(), rr, 1.5 * s, *color);
                } else {
                    cv.fill_circle(r.cx(), r.cy(), rr, *color);
                }
            }
            Look::ModeGlyph { loops, color } => {
                mode_glyph(cv, r, *loops, tk.stroke(1.3), *color);
            }
            Look::Tile {
                title,
                color,
                on,
                count,
                pts,
                glyph,
                phase,
                sel,
                hl,
                idle,
            } => self.draw_tile(
                cv,
                text,
                tk,
                it,
                r,
                hov,
                TileArt {
                    title,
                    color: *color,
                    on: *on,
                    count: *count,
                    pts,
                    glyph: *glyph,
                    phase: *phase,
                    sel: *sel,
                    hl: *hl,
                    idle: *idle,
                },
            ),
            Look::Steps {
                n,
                vals,
                len,
                play,
                origin,
                color,
                bools,
            } => {
                // La maquette : une case par pas (2 px d'ecart, arrondi 2), le
                // premier de chaque temps plus clair ; les valeurs en barres
                // depuis le bas (8 % au moins), coupees a l'arrondi.
                let n = (*n).max(1) as usize;
                let gap = tk.sp.x2;
                let cw = (r.w - gap * (n - 1) as f32) / n as f32;
                let rr = tk.r.cell;
                for (k, v) in vals.iter().enumerate().take(n) {
                    let x = (r.x + (cw + gap) * k as f32).round();
                    let w = (r.x + (cw + gap) * k as f32 + cw).round() - x;
                    let a = if (k as u8) < *len { 1.0 } else { 0.3 };
                    let beat = k % 4 == 0;
                    let lit = if !beat {
                        *color
                    } else if *color == c.accent {
                        c.accent_beat
                    } else {
                        color.mix(c.bright, 0.2)
                    };
                    rrect(cv, x, r.y, w, r.h, rr, c.field);
                    if *bools {
                        if *v > 0.5 {
                            rrect(cv, x, r.y, w, r.h, rr, lit.fade(a));
                        }
                    } else {
                        let y0 = r.bottom() - r.h * *origin as f32;
                        let y1 = r.bottom() - r.h * (*v as f32).max(0.08);
                        let (top, bot) = (
                            y0.min(y1).round(),
                            y0.max(y1).round().max(y0.min(y1).round() + 1.0),
                        );
                        let mut k = 0u8;
                        if top <= r.y + 0.5 {
                            k |= Corners::TOP.0;
                        }
                        if bot >= r.bottom() - 0.5 {
                            k |= Corners::BOTTOM.0;
                        }
                        rrect_c(cv, x, top, w, bot - top, rr, Corners(k), lit.fade(a));
                    }
                    if *play == Some(k as u8) {
                        rline(cv, x, r.y, w, r.h, rr, 1.5 * s, c.bright);
                    }
                }
                if *origin > 0.0 && !*bools {
                    let y0 = r.bottom() - r.h * *origin as f32;
                    cv.fill_rect(r.x, y0, r.w, 1.0, c.disabled.fade(0.6));
                }
            }
            Look::SeqLane(lk) => crate::panels::draw_lane(cv, text, tk, r, lk),
            Look::Display(dp) => {
                if cv.push_clip(r.x, r.y, r.w, r.h) {
                    draw_display(cv, tk, r, dp);
                }
                cv.pop_clip();
            }
            Look::Curve { pts, color, level } => {
                let ir = r.inset(tk.s(3.0));
                let mut path = Path::new();
                for (i, (t, v)) in pts.iter().enumerate() {
                    let (x, y) = (ir.x + ir.w * *t, ir.bottom() - ir.h * *v);
                    if i == 0 {
                        path.move_to(x, y);
                    } else {
                        path.line_to(x, y);
                    }
                }
                cv.stroke_path(&path, tk.stroke(2.0), *color);
                if let Some(l) = level {
                    if *l > 0.001 {
                        let y = ir.bottom() - ir.h * l.clamp(0.0, 1.0);
                        cv.fill_rect(ir.x, y, ir.w, 1.0, c.text.fade(0.7));
                    }
                }
            }
            Look::Key { black, lit } => {
                // Les touches de la maquette : droites en haut, 3 px en bas.
                let col = match (black, lit) {
                    (_, true) => c.accent,
                    (true, false) => c.key_black,
                    (false, false) => {
                        if hov {
                            c.key_white.mix(c.bright, 0.35)
                        } else {
                            c.key_white
                        }
                    }
                };
                rrect_c(cv, r.x, r.y, r.w, r.h, tk.r.chip, Corners::BOTTOM, col);
            }
            Look::SrcLabel { dots, label } => {
                if hov {
                    rrect(
                        cv,
                        r.x - tk.sp.x3,
                        r.y + 1.0,
                        r.w + tk.sp.x3,
                        r.h - 2.0,
                        tk.r.ctl,
                        c.text.fade(0.07),
                    );
                }
                let mut x = r.x;
                let dr = 3.5 * s;
                for (col, hollow) in dots {
                    if *hollow {
                        cv.stroke_circle(x + dr, r.cy(), dr, 1.2 * s, col.fade(0.6));
                    } else {
                        cv.fill_circle(x + dr, r.cy(), dr, *col);
                    }
                    x += dr * 2.0 + tk.sp.x3;
                }
                if !label.is_empty() {
                    let col = dots.first().map_or(c.disabled, |d| d.0.mix(c.text, 0.3));
                    put(
                        text,
                        cv,
                        tk.font(F::Small),
                        x + tk.sp.x1,
                        r.y,
                        r.right() - x,
                        r.h,
                        label,
                        col,
                        Align::Left,
                    );
                }
            }
            // Le popover d'un bouton module et les puces d'un lacher.
            Look::ModCard {
                head,
                caret,
                up,
                tray,
            } => crate::modpop::draw_card(cv, tk, r, *head, *caret, *up, *tray),
            Look::PopShadow { card } => crate::modpop::draw_shadow(cv, tk, *card),
            Look::Amount { v, color, enabled } => {
                crate::modpop::draw_amount(cv, tk, r, *v, *color, *enabled)
            }
            Look::Elbow { arrow } => crate::modpop::draw_elbow(cv, tk, r, *arrow),
            Look::ModRange(rl) => crate::modpop::draw_range(cv, tk, r, rl),
            Look::Roll(l) => crate::rollui::draw(cv, text, icons, tk, r, l, hov),
            Look::Chord(l) => {
                crate::chordui::draw(cv, text, icons, tk, r, l, self.chord.field(), hov);
            }
            Look::Motif(l) => crate::seqpats::draw(cv, text, tk, r, l, hov),
            Look::BarTitle(t) => {
                topbar::title(cv, text, tk, PR::new(r.x, r.y, r.w, r.h), t);
            }
            Look::Track(l) => crate::topbar::draw_track(cv, text, icons, tk, r, l, hov),
            Look::BarAlert(ic) => crate::topbar::draw_alert(cv, icons, tk, r, *ic, hov),
            Look::Away { tag, full } => {
                crate::topbar::draw_away(cv, text, icons, tk, r, tag, *full, hov);
            }
            Look::Play(l) => crate::chordpad::draw(cv, text, icons, tk, r, l, hov),
            Look::Osc(l) => crate::osc::draw(cv, text, tk, r, l, hov),
            Look::DropChip { label, color } => {
                let hot = self
                    .carry
                    .filter(|_| hov)
                    .map(|c| crate::build::src_color_tk(tk, c.0));
                crate::modpop::draw_drop_chip(cv, text, tk, r, label, *color, hot);
            }
            // Les elements de PATCH.
            _ => {
                self.draw_patch_item(cv, text, icons, tk, it, hov);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_button(
        &self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        icons: &mut IconCache,
        tk: &Tokens,
        r: R,
        hov: bool,
        label: &str,
        icon: Option<Icon>,
        on: bool,
        enabled: bool,
        tone: Tone,
    ) {
        // La maquette : 4 px (3 en dessous de 20), l'accent plein quand
        // c'est allume ; une icone seule n'a pas de fond.
        let c = &tk.c;
        let hv = hov && enabled;
        let clear = Color { a: 0, ..c.raised };
        let (bg, line, fg) = match (tone, on) {
            (Tone::Accent, _) => (
                if hv { c.accent_hover } else { c.accent },
                None,
                c.on_accent,
            ),
            (Tone::Danger, _) => (
                c.danger.fade(if hv { 0.22 } else { 0.14 }),
                Some(c.danger.fade(0.5)),
                c.danger,
            ),
            (Tone::Amber, _) => (
                c.warn.fade(if hv { 0.2 } else { 0.12 }),
                Some(c.warn.fade(0.45)),
                c.warn,
            ),
            (Tone::Outline, true) => (
                if hv { c.accent.fade(0.12) } else { clear },
                Some(c.accent),
                c.accent,
            ),
            (Tone::Power, true) => (
                if hv { c.accent_hover } else { c.accent },
                None,
                c.on_accent,
            ),
            (Tone::Outline | Tone::Power, false) => (
                if hv { tk.hover(c.raised) } else { clear },
                Some(c.seam),
                c.dim,
            ),
            (Tone::Bar, alert) => {
                let (bg, ink) = topbar::cell_colors(tk, topbar::Cell::Group, hv);
                (
                    bg.unwrap_or(clear),
                    None,
                    if alert { c.danger } else { ink },
                )
            }
            (Tone::Quiet, _) => (
                if hv { c.raised } else { clear },
                None,
                if hv { c.bright } else { c.dim },
            ),
            (Tone::Lit, _) => (
                if hv { c.raised } else { clear },
                None,
                if hv { c.accent_hover } else { c.accent },
            ),
            (Tone::Raised, _) => (
                if hv { tk.hover(c.raised) } else { c.raised },
                Some(c.seam),
                if hv { c.bright } else { c.text },
            ),
            (_, true) => (
                if hv { c.accent_hover } else { c.accent },
                None,
                c.on_accent,
            ),
            _ if label.is_empty() => {
                let (bg, ink) = topbar::cell_colors(tk, topbar::Cell::Plain, hv);
                (bg.unwrap_or(clear), None, ink)
            }
            _ => (
                if hv { tk.hover(c.raised) } else { c.raised },
                Some(c.seam),
                if hv { c.bright } else { c.text },
            ),
        };
        // Desactive : ni accent ni rouge, la case posee et le texte eteint.
        let (bg, line, fg) = if enabled {
            (bg, line, fg)
        } else if bg.a == 0 {
            (bg, line, c.disabled)
        } else {
            (c.raised, Some(c.seam), c.disabled)
        };
        let rr = if r.h <= tk.s(20.0) {
            tk.r.chip
        } else {
            tk.r.ctl
        };
        if bg.a > 0 {
            rrect(cv, r.x, r.y, r.w, r.h, rr, bg);
        }
        if let Some(l) = line {
            rline(cv, r.x, r.y, r.w, r.h, rr, 1.0, l);
        }
        let isz = if r.h <= tk.s(16.0) {
            tk.icon.sm
        } else if r.h <= tk.s(20.0) {
            tk.icon.md
        } else {
            tk.icon.lg
        };
        let f = match tone {
            Tone::Accent if r.h >= tk.s(28.0) => tk.font(F::Hero),
            Tone::Accent => tk.font(F::LabelBold),
            _ => tk.font(F::Label),
        };
        match icon {
            Some(ic) if label.is_empty() => icon_at(icons, cv, ic, r, isz, fg),
            Some(ic) => {
                let lw = text.measure_t(f.font, label, f.track);
                let total = isz as f32 + tk.sp.x5 + lw;
                let x0 = (r.cx() - total / 2.0).round();
                icon_at(icons, cv, ic, R::new(x0, r.y, isz as f32, r.h), isz, fg);
                put(
                    text,
                    cv,
                    f,
                    x0 + isz as f32 + tk.sp.x5,
                    r.y,
                    lw + 2.0,
                    r.h,
                    label,
                    fg,
                    Align::Left,
                );
            }
            None => put(
                text,
                cv,
                f,
                r.x + 2.0,
                r.y,
                r.w - 4.0,
                r.h,
                label,
                fg,
                Align::Center,
            ),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_tile(
        &self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        tk: &Tokens,
        it: &Item,
        r: R,
        hov: bool,
        a: TileArt<'_>,
    ) {
        // Une tuile de la maquette : 36 px, 3 / 5 px dedans ; sa tete (le
        // point, le nom en 10 px, le compte a droite), puis le glyphe de son
        // mode (9 px) et sa petite onde de 13 px dans la couleur de la
        // source. Choisie : le fond d'un corps de bouton et le bord de sa
        // couleur.
        let c = &tk.c;
        let s = tk.scale;
        let rr = tk.r.ctl;
        let (bg, line) = if a.sel {
            (c.select, a.color)
        } else if a.hl || hov {
            (tk.hover(c.bar), c.seam)
        } else {
            (c.bar, c.seam)
        };
        // Une place vide : le contour seul, sans fond tant qu'on ne la vise
        // pas.
        if !a.idle || a.hl || hov {
            rrect(cv, r.x, r.y, r.w, r.h, rr, bg);
        }
        rline(cv, r.x, r.y, r.w, r.h, rr, 1.0, line);
        let (px, py) = (tk.s(5.0), tk.s(3.0));
        let head = tk.s(14.0);
        let f = tk.font(F::Small);
        let tx = r.x + px + tk.s(6.0) + tk.sp.x4;
        let cw = if a.count > 0 { tk.s(12.0) } else { 0.0 };
        put(
            text,
            cv,
            f,
            tx,
            r.y + py,
            r.right() - px - cw - tx,
            head,
            a.title,
            if a.on { c.text } else { c.dim },
            Align::Left,
        );
        if a.count > 0 {
            let t = if a.count > 9 {
                "9+".to_string()
            } else {
                a.count.to_string()
            };
            put(
                text,
                cv,
                f,
                r.x,
                r.y + py,
                r.w - px,
                head,
                &t,
                c.dim,
                Align::Right,
            );
        }
        // Le glyphe du mode : une boucle (une fleche qui tourne) ou une
        // enveloppe (une attaque, un palier, un relacher), 9 px, estompe.
        let wh = (r.h - 2.0 * py - head - tk.sp.x1).max(tk.s(6.0));
        let gy = r.y + py + head + tk.sp.x1;
        let mut wx = r.x + px;
        if let Some(loops) = a.glyph {
            let g = tk.s(9.0);
            let gr = R::new(wx, gy + (wh - g) / 2.0, g, g);
            mode_glyph(cv, gr, loops, tk.stroke(1.2), c.dim);
            wx += g + tk.sp.x3;
        }
        // La petite onde : 13 px, l'amplitude a 40 % de part et d'autre du
        // milieu (la maquette).
        let vr = R::new(wx, gy + wh * 0.1, r.right() - px - wx, wh * 0.8);
        let col = if a.on { a.color } else { c.disabled.fade(0.6) };
        let slot = match it.ctl {
            Ctl::Tile(sl) => sl,
            _ => 0,
        };
        let mut path = Path::new();
        let mut first = true;
        let mut to = |x: f32, y: f32, path: &mut Path| {
            let (px, py) = (vr.x + vr.w * x, vr.bottom() - vr.h * y);
            if first {
                path.move_to(px, py);
                first = false;
            } else {
                path.line_to(px, py);
            }
        };
        if !a.pts.is_empty() {
            for (x, y) in a.pts {
                to(*x, *y, &mut path);
            }
        } else if let Some(Band::Seq(n)) = band_of(slot) {
            let hs = seq_heights(n);
            for (i, h) in hs.iter().enumerate() {
                let x = vr.x + vr.w * (i as f32 + 0.5) / 8.0;
                cv.fill_rect(
                    (x - s).round(),
                    vr.bottom() - vr.h * h,
                    (2.0 * s).max(1.0),
                    vr.h * h,
                    col,
                );
            }
        } else {
            for (x, y) in note_pts(slot) {
                to(*x, *y, &mut path);
            }
        }
        cv.stroke_path(&path, tk.stroke(1.3), col);
        if let (Some((x, y)), true) = (a.phase, a.on) {
            cv.fill_circle(vr.x + vr.w * x, vr.bottom() - vr.h * y, 2.2 * s, c.bright);
        }
    }

    fn draw_panel(&self, cv: &mut Canvas<'_>, tk: &Tokens, it: &Item, sh: Shade) {
        let r = it.r;
        if r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        let c = &tk.c;
        let hov = self.hovered(it);
        match sh {
            Shade::Zone => {
                cv.fill_rect(r.x, r.y, r.w, r.h, c.bg);
            }
            Shade::Bar => {
                topbar::ground(cv, tk, PR::new(r.x, r.y, r.w, r.h));
            }
            Shade::Card => {
                // Un panneau seul : #3d3d3d, bord fin, 6 px, sans ombre.
                let rr = tk.r.panel;
                rrect(cv, r.x, r.y, r.w, r.h, rr, c.panel);
                rline(cv, r.x, r.y, r.w, r.h, rr, 1.0, c.seam);
            }
            Shade::Sheet => {
                // Un panneau sous ses onglets : le haut droit (le trait de la
                // barre est au-dessus), le bas a 6 px.
                let rr = tk.r.panel;
                rrect_c(cv, r.x, r.y, r.w, r.h, rr, Corners::BOTTOM, c.panel);
                rline_c(cv, r.x, r.y, r.w, r.h, rr, 1.0, Corners::BOTTOM, c.seam);
            }
            Shade::Head { fx } => {
                // La bande de titre (24 px et son trait, #373737) : ses coins
                // du haut suivent ceux de sa carte, un pixel dedans.
                let rr = if fx { tk.r.band } else { tk.r.panel } - 1.0;
                let col = if hov { tk.hover(c.bar) } else { c.bar };
                rrect_c(cv, r.x, r.y, r.w, r.h, rr, Corners::TOP, col);
                cv.fill_rect(r.x, r.bottom() - 1.0, r.w, 1.0, c.seam);
            }
            Shade::Sunk => {
                // Un creux (un dessin, un affichage) : #2a2a2a, 4 px.
                rrect(cv, r.x, r.y, r.w, r.h, tk.r.ctl, c.field);
            }
            Shade::Well => {
                // Une bande, une carte d'effet (#373737, bord fin, 5 px).
                let rr = tk.r.band;
                let col = if hov && it.ctl != Ctl::None {
                    tk.hover(c.bar)
                } else {
                    c.bar
                };
                rrect(cv, r.x, r.y, r.w, r.h, rr, col);
                rline(cv, r.x, r.y, r.w, r.h, rr, 1.0, c.seam);
            }
            Shade::Lit => {
                let rr = tk.r.band;
                rrect(cv, r.x, r.y, r.w, r.h, rr, c.bar);
                rline(cv, r.x, r.y, r.w, r.h, rr, 1.0, c.accent);
            }
            Shade::Edge(col) => rline(cv, r.x, r.y, r.w, r.h, tk.r.band, 1.0, col),
            Shade::Group => {
                topbar::group(cv, tk, PR::new(r.x, r.y, r.w, r.h));
            }
            Shade::Nothing => {}
            Shade::Flat(col, k) => {
                rrect_c(cv, r.x, r.y, r.w, r.h, tk.r.band - 1.0, Corners(k), col);
            }
            Shade::Rule => cv.fill_rect(r.x, r.y, r.w, r.h, c.seam),
            Shade::Tint(col) => {
                let rr = tk.r.band;
                rrect(cv, r.x, r.y, r.w, r.h, rr, col);
                rline(cv, r.x, r.y, r.w, r.h, rr, 1.0, stronger(col, 3.5));
            }
            Shade::Drop => {
                let rr = tk.r.band;
                rrect(cv, r.x, r.y, r.w, r.h, rr, c.text.fade(0.015));
                dashed(cv, r, rr, tk.s(4.0), tk.s(3.0), c.tick);
            }
        }
    }

    fn draw_pad(&self, cv: &mut Canvas<'_>, tk: &Tokens, r: R, pl: &PadLook) {
        // Tout reste dans le carre : la lueur du point ne deborde pas sur la
        // carte (la ou la comparaison des images ne repeint pas).
        cv.push_clip(r.x, r.y, r.w, r.h);
        self.draw_pad_in(cv, tk, r, pl);
        cv.pop_clip();
    }

    fn draw_pad_in(&self, cv: &mut Canvas<'_>, tk: &Tokens, r: R, pl: &PadLook) {
        // Le pad de la maquette : un creux de 4 px borde, une grille au quart
        // de la couleur du fond, la zone en tirets d'accent, des reperes de
        // 2 px sur les bords, l'ancre (un anneau de 12 px), le point (14 px
        // et 6 px de halo).
        let c = &tk.c;
        let s = tk.scale;
        let rr = tk.r.ctl;
        rrect(cv, r.x, r.y, r.w, r.h, rr, c.field);
        let px = |x: f64| r.x + r.w * x as f32;
        let py = |y: f64| r.bottom() - r.h * y as f32;
        // La grille, fixe : elle ne bouge jamais avec le point.
        let g = if pl.grains.is_empty() {
            4
        } else {
            pl.grid.max(2)
        };
        for i in 1..g {
            let k = i as f32 / g as f32;
            cv.fill_rect((r.x + r.w * k).round(), r.y + 1.0, 1.0, r.h - 2.0, c.bg);
            cv.fill_rect(r.x + 1.0, (r.y + r.h * k).round(), r.w - 2.0, 1.0, c.bg);
        }
        for (gx, gy) in &pl.grains {
            cv.stroke_circle(
                px(*gx),
                py(*gy),
                r.w / g as f32 / 2.0,
                1.0,
                c.disabled.fade(0.35),
            );
            cv.fill_circle(px(*gx), py(*gy), 1.5 * s, c.dim);
        }
        if let Some(z) = pl.zone {
            let (x0, x1, y0, y1) = (px(z[0]), px(z[1]), py(z[3]), py(z[2]));
            cv.dash_rect(
                x0,
                y0,
                x1 - x0,
                y1 - y0,
                tk.s(4.0),
                tk.s(3.0),
                c.accent.fade(0.5),
            );
        }
        if let Some(f) = &pl.figure {
            let mut path = Path::new();
            for (i, (x, y)) in f.iter().enumerate() {
                if i == 0 {
                    path.move_to(px(*x), py(*y));
                } else {
                    path.line_to(px(*x), py(*y));
                }
            }
            cv.stroke_path(&path, tk.stroke(1.25), c.accent.fade(0.35));
        }
        rline(cv, r.x, r.y, r.w, r.h, rr, 1.0, c.seam);
        // Le sillage : il s'efface avec l'age, plus net vers le point.
        for w in pl.trail.windows(2) {
            if w[1].3 {
                continue;
            }
            let a = w[1].2;
            if a <= 0.0 {
                continue;
            }
            cv.line(
                px(w[0].0),
                py(w[0].1),
                px(w[1].0),
                py(w[1].1),
                (1.0 + 2.0 * a) * s,
                c.accent.fade(0.06 + 0.55 * a * a),
            );
        }
        let (dx, dy) = (px(pl.x), py(pl.y));
        // Les reperes sur les bords (la ou il est), a la couleur de ce qui
        // mene l'axe : 4 % du cote, 2 px.
        let cx_c = pl.drive_x.unwrap_or(c.accent);
        let cy_c = pl.drive_y.unwrap_or(c.accent);
        let tick = (r.w.min(r.h) * 0.04).max(tk.s(4.0));
        let tw0 = (2.0 * s).max(1.5);
        cv.fill_rect(dx - tw0 / 2.0, r.y, tw0, tick, cx_c);
        cv.fill_rect(dx - tw0 / 2.0, r.bottom() - tick, tw0, tick, cx_c);
        cv.fill_rect(r.x, dy - tw0 / 2.0, tick, tw0, cy_c);
        cv.fill_rect(r.right() - tick, dy - tw0 / 2.0, tick, tw0, cy_c);
        // L'ancre : un anneau de 12 px.
        let (ax, ay) = (px(pl.ax), py(pl.ay));
        let dot = tk.s(7.0);
        if (ax - dx).abs() + (ay - dy).abs() > r.w * 0.01 {
            cv.stroke_circle(ax, ay, tk.s(6.0), 1.0 * s, c.faint);
        }
        // Les sauts : une trainee qui file du depart a l'arrivee, des
        // etincelles qui s'ecartent, une onde a l'arrivee, un fantome au
        // depart. Tout reste dans le carre du pad (image partielle).
        let jumps = !pl.jumps.is_empty();
        if jumps && cv.push_clip(r.x, r.y, r.w, r.h) {
            for &(fx, fy, tx, ty, u) in &pl.jumps {
                let left = 1.0 - u;
                let e = 1.0 - left * left * left;
                let (ax, ay, zx, zy) = (px(fx), py(fy), px(tx), py(ty));
                let at = |k: f32| (ax + (zx - ax) * k, ay + (zy - ay) * k);
                let head = (e * 1.35).min(1.0);
                let tail = (e * 1.35 - 0.5).clamp(0.0, 1.0);
                let (h0, h1) = (at(tail), at(head));
                cv.line(
                    h0.0,
                    h0.1,
                    h1.0,
                    h1.1,
                    (3.5 * left + 0.8) * s,
                    c.accent.fade(0.75 * left),
                );
                // Les etincelles, de part et d'autre du chemin.
                let (nx, ny) = {
                    let (vx, vy) = (zx - ax, zy - ay);
                    let l = (vx * vx + vy * vy).sqrt().max(1.0);
                    (-vy / l, vx / l)
                };
                for k in 0..7 {
                    let f = (k as f32 + 0.5) / 7.0;
                    if f > head {
                        break;
                    }
                    let spread = ((k as f32 * 2.399).sin()) * 14.0 * s * e;
                    let (sx, sy) = at(f);
                    cv.fill_circle(
                        sx + nx * spread,
                        sy + ny * spread,
                        (2.4 * left + 0.4) * s,
                        c.bright.fade(0.7 * left),
                    );
                }
                // L'onde a l'arrivee (deux, la seconde en retard).
                cv.stroke_circle(
                    zx,
                    zy,
                    dot * (1.2 + 5.0 * e),
                    (2.2 * left + 0.4) * s,
                    c.accent.fade(0.7 * left),
                );
                if u > 0.18 {
                    let e2 = (u - 0.18) / 0.82;
                    cv.stroke_circle(
                        zx,
                        zy,
                        dot * (1.0 + 3.5 * e2),
                        1.2 * s,
                        c.accent.fade(0.45 * (1.0 - e2)),
                    );
                }
                // Le fantome au depart.
                cv.fill_circle(ax, ay, dot * (1.0 - 0.5 * u), c.bright.fade(0.3 * left));
            }
        }
        // `push_clip` empile toujours : on depile des qu'on a empile.
        if jumps {
            cv.pop_clip();
        }
        // Le point et son halo de 6 px.
        cv.fill_circle(dx, dy, dot + tk.s(6.0), c.halo);
        cv.fill_circle(dx, dy, dot, c.accent);
    }
}

/// La valeur d'une forme de slot a la phase `t` (pour la miniature).
/// Le dessin d'une bande de la Source, couche par couche (la maquette) : le
/// creux, les cases des voix, la plage, les barres du son, les traits
/// estompes, le trait d'accent, les reperes ambre, les grains.
fn draw_display(cv: &mut Canvas<'_>, tk: &Tokens, r: R, d: &Disp) {
    let c = &tk.c;
    let rr = if d.small { tk.r.chip } else { tk.r.ctl };
    rrect(cv, r.x, r.y, r.w, r.h, rr, c.field);
    // La boite, a son arrondi des bords : rien ne deborde des coins (la
    // maquette coupe son dessin a l'arrondi).
    let px = |x: f32| r.x + rr + (r.w - 2.0 * rr).max(1.0) * x;
    let py = |y: f32| r.y + r.h * y;
    if let Some((n, allowed, on)) = d.cells {
        // Seize cases de 14 x 20 tous les 18 (sur 300 x 60).
        for i in 0..n {
            let x0 = px((8.0 + 18.0 * i as f32) / 300.0).round();
            let x1 = px((22.0 + 18.0 * i as f32) / 300.0).round();
            let (y0, y1) = (py(20.0 / 60.0).round(), py(40.0 / 60.0).round());
            let col = if i < on {
                c.accent
            } else if i < allowed {
                c.raised
            } else {
                c.bg
            };
            rrect(
                cv,
                x0,
                y0,
                (x1 - x0).max(1.0),
                (y1 - y0).max(1.0),
                tk.r.cell,
                col,
            );
        }
    }
    if let Some((a, b)) = d.region.filter(|_| !d.small) {
        let (x0, x1) = (px(a.min(b)), px(a.max(b)));
        cv.fill_rect(x0, r.y, (x1 - x0).max(1.0), r.h, c.accent.fade(0.13));
    }
    if !d.bars.is_empty() {
        // Chaque barre : 70 % de sa colonne, centree, 4 px au moins.
        let n = d.bars.len() as f32;
        let bw = (r.w - 2.0 * rr).max(1.0);
        let col = if d.bars_dim {
            c.dim_line
        } else {
            c.accent_dark
        };
        for (i, a) in d.bars.iter().enumerate() {
            let x0 = px(i as f32 / n);
            let w = (bw / n * 0.7).max(1.0);
            let h = r.h * (4.0 + a.clamp(0.0, 1.0) * 50.0) / 60.0;
            cv.fill_rect(x0, r.cy() - h / 2.0, w, h, col);
        }
    }
    let poly = |cv: &mut Canvas<'_>, pts: &[(f32, f32)], w: f32, col: Color| {
        let mut path = Path::new();
        for (i, (x, y)) in pts.iter().enumerate() {
            if i == 0 {
                path.move_to(px(*x), py(*y));
            } else {
                path.line_to(px(*x), py(*y));
            }
        }
        cv.stroke_path(&path, w, col);
    };
    if !d.small {
        for l in &d.dim {
            poly(cv, l, tk.stroke(1.0), c.dim_line);
        }
    }
    if d.line.len() > 1 {
        let w = tk.stroke(if d.small { 1.6 } else { 2.0 });
        poly(cv, &d.line, w, c.accent);
    }
    if !d.small {
        for ln in &d.fades {
            poly(cv, ln, tk.stroke(1.5), c.value);
        }
        let mw = tk.stroke(2.0);
        for (x, y0, y1) in &d.marks {
            let x = px(*x);
            cv.fill_rect(x - mw / 2.0, py(*y0), mw, py(*y1) - py(*y0), c.warn);
        }
        for (x, y, rad) in &d.dots {
            cv.fill_circle(px(*x), py(*y), tk.stroke(*rad), c.value.fade(0.85));
        }
        if let Some(l) = d.level {
            cv.fill_rect(r.x, py(l).round(), r.w, 1.0, c.text.fade(0.7));
        }
    }
}

/// Ce qu'une tuile montre (voir `Look::Tile`).
pub(crate) struct TileArt<'a> {
    pub title: &'a str,
    pub color: Color,
    pub on: bool,
    pub count: usize,
    pub pts: &'a [(f32, f32)],
    pub glyph: Option<bool>,
    pub phase: Option<(f32, f32)>,
    pub sel: bool,
    pub hl: bool,
    pub idle: bool,
}

/// Le glyphe du mode d'une forme (la maquette) : une boucle, un cercle aux
/// trois quarts et sa pointe ; une enveloppe, une montee, un palier, une
/// descente.
pub(crate) fn mode_glyph(cv: &mut Canvas<'_>, r: R, loops: bool, w: f32, col: Color) {
    let at = |x: f32, y: f32| (r.x + r.w * x / 12.0, r.y + r.h * y / 12.0);
    let mut p = Path::new();
    if loops {
        let (cx, cy, rad) = (6.0f32, 6.0f32, 4.0f32);
        for i in 0..=20 {
            let a = 0.35 * std::f32::consts::PI + 1.5 * std::f32::consts::PI * i as f32 / 20.0;
            let (x, y) = at(cx + rad * a.cos(), cy - rad * a.sin());
            if i == 0 {
                p.move_to(x, y);
            } else {
                p.line_to(x, y);
            }
        }
        let (x0, y0) = at(9.6, 1.2);
        let (x1, y1) = at(9.6, 3.6);
        let (x2, y2) = at(7.2, 3.6);
        p.move_to(x0, y0).line_to(x1, y1).line_to(x2, y2);
    } else {
        let pts = [
            (1.0, 10.5),
            (3.5, 2.0),
            (6.0, 5.5),
            (8.5, 5.5),
            (11.0, 10.5),
        ];
        for (i, (x, y)) in pts.iter().enumerate() {
            let (x, y) = at(*x, *y);
            if i == 0 {
                p.move_to(x, y);
            } else {
                p.line_to(x, y);
            }
        }
    }
    cv.stroke_path(&p, w, col);
}

/// Les hauteurs des barres d'une voie du sequenceur (MOD A : 1, MOD B : 2)
/// sur sa tuile et dans son editeur.
pub(crate) fn seq_heights(n: u8) -> [f32; 8] {
    if n == 1 {
        [0.7, 0.3, 0.9, 0.2, 0.6, 0.15, 0.8, 0.45]
    } else {
        [0.3, 0.8, 0.15, 0.6, 0.35, 0.95, 0.25, 0.55]
    }
}

/// Le dessin d'une source de note (231..234) : des points 0..1, y vers le
/// haut.
pub(crate) fn note_pts(slot: i32) -> &'static [(f32, f32)] {
    match slot {
        231 => &[
            (0.0, 0.2),
            (0.3, 0.2),
            (0.3, 0.6),
            (0.6, 0.6),
            (0.6, 0.4),
            (0.8, 0.4),
            (0.8, 0.9),
            (1.0, 0.9),
        ],
        232 => &[
            (0.0, 0.0),
            (0.0, 0.6),
            (0.25, 0.6),
            (0.25, 0.0),
            (0.4, 0.0),
            (0.4, 0.9),
            (0.65, 0.9),
            (0.65, 0.0),
            (0.8, 0.0),
            (0.8, 0.4),
            (1.0, 0.4),
        ],
        233 => &[
            (0.0, 0.5),
            (0.15, 0.9),
            (0.3, 0.2),
            (0.45, 0.7),
            (0.6, 0.35),
            (0.75, 0.95),
            (0.9, 0.15),
            (1.0, 0.6),
        ],
        _ => &[
            (0.0, 0.1),
            (0.33, 0.1),
            (0.33, 0.5),
            (0.66, 0.5),
            (0.66, 0.9),
            (1.0, 0.9),
        ],
    }
}
