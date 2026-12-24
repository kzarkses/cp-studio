//! Des formes rapides : un rectangle arrondi et son contour dont les bandes
//! droites passent par le chemin plein (des lignes de pixels), seuls les
//! quatre coins par le rasteriseur. Le chemin general tramait toute la
//! surface d'une carte (26 ms par image dans FX Constellation, 2026-11-25).

use cp_gfx::path::Path;
use cp_gfx::{Canvas, Color};

/// Un rectangle arrondi plein.
pub fn rrect(cv: &mut Canvas<'_>, x: f32, y: f32, w: f32, h: f32, r: f32, c: Color) {
    if w <= 0.0 || h <= 0.0 || c.a == 0 {
        return;
    }
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    if r < 1.0 {
        cv.fill_rect(x, y, w, h, c);
        return;
    }
    if w * h < 1200.0 {
        cv.fill_round_rect(x, y, w, h, r, c);
        return;
    }
    let (x0, y0, x1, y1) = (x.round(), y.round(), (x + w).round(), (y + h).round());
    let k = r.ceil();
    if 2.0 * k > x1 - x0 || 2.0 * k > y1 - y0 {
        // Les bandes et les coins se recouvriraient (une teinte translucide
        // compterait deux fois).
        cv.fill_round_rect(x0, y0, x1 - x0, y1 - y0, r, c);
        return;
    }
    cv.fill_rect(x0, y0 + k, x1 - x0, (y1 - y0 - 2.0 * k).max(0.0), c);
    cv.fill_rect(x0 + k, y0, (x1 - x0 - 2.0 * k).max(0.0), k, c);
    cv.fill_rect(x0 + k, y1 - k, (x1 - x0 - 2.0 * k).max(0.0), k, c);
    for (qx, qy) in [(x0, y0), (x1 - k, y0), (x0, y1 - k), (x1 - k, y1 - k)] {
        if cv.push_clip(qx, qy, k, k) {
            cv.fill_round_rect(x0, y0, x1 - x0, y1 - y0, r, c);
        }
        cv.pop_clip();
    }
}

/// Le contour d'un rectangle arrondi, `t` px vers l'interieur.
pub fn rline(cv: &mut Canvas<'_>, x: f32, y: f32, w: f32, h: f32, r: f32, t: f32, c: Color) {
    if w <= 0.0 || h <= 0.0 || c.a == 0 {
        return;
    }
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    let (x0, y0, x1, y1) = (x.round(), y.round(), (x + w).round(), (y + h).round());
    if r < 1.0 {
        cv.stroke_rect(x0, y0, x1 - x0, y1 - y0, t, c);
        return;
    }
    if w * h < 2500.0 {
        cv.stroke_round_rect(x0, y0, x1 - x0, y1 - y0, r, t, c);
        return;
    }
    let k = r.ceil().max(t);
    if 2.0 * k > x1 - x0 || 2.0 * k > y1 - y0 {
        cv.stroke_round_rect(x0, y0, x1 - x0, y1 - y0, r, t, c);
        return;
    }
    let (iw, ih) = ((x1 - x0 - 2.0 * k).max(0.0), (y1 - y0 - 2.0 * k).max(0.0));
    cv.fill_rect(x0 + k, y0, iw, t, c);
    cv.fill_rect(x0 + k, y1 - t, iw, t, c);
    cv.fill_rect(x0, y0 + k, t, ih, c);
    cv.fill_rect(x1 - t, y0 + k, t, ih, c);
    for (qx, qy) in [(x0, y0), (x1 - k, y0), (x0, y1 - k), (x1 - k, y1 - k)] {
        if cv.push_clip(qx, qy, k, k) {
            cv.stroke_round_rect(x0, y0, x1 - x0, y1 - y0, r, t, c);
        }
        cv.pop_clip();
    }
}

/// Le point d'un bouton rond pour la valeur `v` (270 degres, l'ecart en
/// bas).
fn dial_pt(cx: f32, cy: f32, r: f32, v: f64) -> (f32, f32) {
    let a = (-135.0 + 270.0 * v.clamp(0.0, 1.0)) as f32 * std::f32::consts::PI / 180.0;
    (cx + r * a.sin(), cy - r * a.cos())
}

/// L'arc d'un bouton rond, de `v0` a `v1` (0..1), epais de `w`, les bouts
/// ronds. Un seul polygone : ni recouvrement, ni trait a tramer.
pub fn arc(cv: &mut Canvas<'_>, cx: f32, cy: f32, r: f32, v0: f64, v1: f64, w: f32, c: Color) {
    let (a, b) = (v0.min(v1).max(0.0), v0.max(v1).min(1.0));
    if b - a < 4e-3 || c.a == 0 {
        return;
    }
    let n = ((b - a) * (r as f64).max(8.0) * 1.5)
        .ceil()
        .clamp(4.0, 96.0) as usize;
    let (ro, ri) = (r + w * 0.5, (r - w * 0.5).max(0.0));
    let ang = |v: f64| (-135.0 + 270.0 * v) as f32 * std::f32::consts::PI / 180.0;
    let mut p = Path::new();
    let (x, y) = dial_pt(cx, cy, ro, a);
    p.move_to(x, y);
    for i in 1..=n {
        let (x, y) = dial_pt(cx, cy, ro, a + (b - a) * i as f64 / n as f64);
        p.line_to(x, y);
    }
    // Un bout rond : un demi-cercle du bord exterieur au bord interieur,
    // bombe dans le sens `s` de la course.
    let cap = |p: &mut Path, v: f64, out: bool| {
        let t = ang(v);
        let (rx, ry) = (t.sin(), -t.cos());
        let (tx, ty) = (t.cos(), t.sin());
        let s = if out { 1.0 } else { -1.0 };
        let (mx, my) = (cx + r * rx, cy + r * ry);
        for k in 1..6 {
            let g = k as f32 / 6.0 * std::f32::consts::PI;
            let (u, w2) = (g.cos() * s, g.sin() * s);
            p.line_to(
                mx + w * 0.5 * (rx * u + tx * w2),
                my + w * 0.5 * (ry * u + ty * w2),
            );
        }
    };
    cap(&mut p, b, true);
    for i in (0..=n).rev() {
        let (x, y) = dial_pt(cx, cy, ri, a + (b - a) * i as f64 / n as f64);
        p.line_to(x, y);
    }
    cap(&mut p, a, false);
    p.close();
    cv.fill_path(&p, c);
}

/// Un petit bouton rond : sa piste, son arc, ce qu'une autre piste en fait,
/// son chapeau et son aiguille (la maquette `SideChain.dc.html`).
#[derive(Clone, Copy, Debug)]
pub struct Dial {
    /// La valeur, d'ou part l'arc (0, ou 0.5 pour un bouton a deux cotes).
    pub v: f64,
    pub from: f64,
    /// Jusqu'ou une autre piste le pousse, et sa couleur.
    pub to: Option<(f64, Color)>,
    /// L'epaisseur de l'arc sur la grille de 42 de la maquette.
    pub weight: f32,
    pub track: Color,
    pub arc: Color,
    pub cap: Color,
    pub hand: Color,
}

impl Dial {
    /// Dessine le bouton dans un carre de `d` px centre en (cx, cy).
    pub fn draw(&self, cv: &mut Canvas<'_>, cx: f32, cy: f32, d: f32) {
        let k = d / 42.0;
        let (r, w) = (16.0 * k, self.weight * k);
        arc(cv, cx, cy, r, 0.0, 1.0, w, self.track);
        arc(cv, cx, cy, r, self.from, self.v, w, self.arc);
        if let Some((to, c)) = self.to {
            arc(cv, cx, cy, r, self.v, to, w, c);
        }
        cv.fill_circle(cx, cy, 9.5 * k, self.cap);
        let (x, y) = dial_pt(cx, cy, 9.0 * k, self.v);
        cv.line(cx, cy, x, y, (2.6 * k).max(1.2), self.hand);
    }
}

/// Les coins arrondis d'un rectangle (les autres sont droits).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Corners(pub u8);

impl Corners {
    pub const TL: u8 = 1;
    pub const TR: u8 = 2;
    pub const BR: u8 = 4;
    pub const BL: u8 = 8;
    pub const ALL: Corners = Corners(15);
    pub const NONE: Corners = Corners(0);
    /// Les deux du haut (un onglet, une bande de titre).
    pub const TOP: Corners = Corners(Self::TL | Self::TR);
    /// Les deux du bas (une carte sous ses onglets, une touche).
    pub const BOTTOM: Corners = Corners(Self::BL | Self::BR);
    /// Les deux de gauche (le premier segment).
    pub const LEFT: Corners = Corners(Self::TL | Self::BL);
    /// Les deux de droite (le dernier segment).
    pub const RIGHT: Corners = Corners(Self::TR | Self::BR);

    pub fn has(self, c: u8) -> bool {
        self.0 & c != 0
    }

    /// Les coins d'une part d'un choix segmente : arrondis dehors, droits
    /// aux jointures.
    pub fn seg(first: bool, last: bool) -> Corners {
        Corners(
            if first { Self::TL | Self::BL } else { 0 }
                | if last { Self::TR | Self::BR } else { 0 },
        )
    }
}

/// Les quatre quarts d'un rectangle pose sur des pixels entiers, chacun avec
/// son coin : (x, y, w, h, coin).
fn quarters(x: f32, y: f32, w: f32, h: f32) -> [(f32, f32, f32, f32, u8); 4] {
    let (x0, y0, x1, y1) = (x.round(), y.round(), (x + w).round(), (y + h).round());
    let (mx, my) = (((x0 + x1) * 0.5).round(), ((y0 + y1) * 0.5).round());
    [
        (x0, y0, mx - x0, my - y0, Corners::TL),
        (mx, y0, x1 - mx, my - y0, Corners::TR),
        (mx, my, x1 - mx, y1 - my, Corners::BR),
        (x0, my, mx - x0, y1 - my, Corners::BL),
    ]
}

/// Un rectangle aux coins choisis (les autres droits) : chaque quart se
/// peint seul, arrondi ou droit, sans recouvrement (une teinte translucide
/// ne compte jamais deux fois). Pour qu'un element pose dans un conteneur
/// arrondi n'en casse jamais les coins.
pub fn rrect_c(cv: &mut Canvas<'_>, x: f32, y: f32, w: f32, h: f32, r: f32, k: Corners, c: Color) {
    if w <= 0.0 || h <= 0.0 || c.a == 0 {
        return;
    }
    if k == Corners::ALL || r < 1.0 {
        if k == Corners::NONE || r < 1.0 {
            cv.fill_rect(
                x.round(),
                y.round(),
                (x + w).round() - x.round(),
                (y + h).round() - y.round(),
                c,
            );
        } else {
            rrect(cv, x, y, w, h, r, c);
        }
        return;
    }
    if k == Corners::NONE {
        cv.fill_rect(
            x.round(),
            y.round(),
            (x + w).round() - x.round(),
            (y + h).round() - y.round(),
            c,
        );
        return;
    }
    let (x0, y0) = (x.round(), y.round());
    let (fw, fh) = ((x + w).round() - x0, (y + h).round() - y0);
    for (qx, qy, qw, qh, q) in quarters(x, y, w, h) {
        if qw <= 0.0 || qh <= 0.0 {
            continue;
        }
        if k.has(q) {
            if cv.push_clip(qx, qy, qw, qh) {
                rrect(cv, x0, y0, fw, fh, r, c);
            }
            cv.pop_clip();
        } else {
            cv.fill_rect(qx, qy, qw, qh, c);
        }
    }
}

/// Le contour d'un rectangle aux coins choisis, `t` px vers l'interieur.
#[allow(clippy::too_many_arguments)]
pub fn rline_c(
    cv: &mut Canvas<'_>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    t: f32,
    k: Corners,
    c: Color,
) {
    if w <= 0.0 || h <= 0.0 || c.a == 0 {
        return;
    }
    if k == Corners::ALL {
        rline(cv, x, y, w, h, r, t, c);
        return;
    }
    let (x0, y0) = (x.round(), y.round());
    let (fw, fh) = ((x + w).round() - x0, (y + h).round() - y0);
    if k == Corners::NONE || r < 1.0 {
        cv.stroke_rect(x0, y0, fw, fh, t, c);
        return;
    }
    for (qx, qy, qw, qh, q) in quarters(x, y, w, h) {
        if qw <= 0.0 || qh <= 0.0 {
            continue;
        }
        if cv.push_clip(qx, qy, qw, qh) {
            if k.has(q) {
                rline(cv, x0, y0, fw, fh, r, t, c);
            } else {
                cv.stroke_rect(x0, y0, fw, fh, t, c);
            }
        }
        cv.pop_clip();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cp_gfx::{Scratch, Surface, rgb};

    fn px(s: &Surface, x: i32, y: i32) -> u32 {
        s.get(x, y) & 0x00FF_FFFF
    }

    #[test]
    fn only_the_chosen_corners_are_round() {
        let mut s = Surface::new(40, 30);
        let mut k = Scratch::default();
        {
            let mut cv = Canvas::new(&mut s, &mut k);
            cv.clear(rgb(0, 0, 0));
            rrect_c(
                &mut cv,
                4.0,
                4.0,
                30.0,
                20.0,
                6.0,
                Corners::TOP,
                rgb(200, 0, 0),
            );
        }
        // En haut : le coin est arrondi (vide) ; en bas : droit (plein).
        assert_eq!(px(&s, 4, 4), 0);
        assert_eq!(px(&s, 33, 4), 0);
        assert_eq!(px(&s, 4, 23), 0x00C8_0000);
        assert_eq!(px(&s, 33, 23), 0x00C8_0000);
        // Le milieu est plein, une seule fois (pas de double couverture).
        assert_eq!(px(&s, 19, 14), 0x00C8_0000);
    }

    #[test]
    fn a_segment_border_is_square_at_its_joint() {
        let mut s = Surface::new(40, 30);
        let mut k = Scratch::default();
        {
            let mut cv = Canvas::new(&mut s, &mut k);
            cv.clear(rgb(0, 0, 0));
            rline_c(
                &mut cv,
                4.0,
                4.0,
                30.0,
                20.0,
                4.0,
                1.0,
                Corners::LEFT,
                rgb(0, 200, 0),
            );
        }
        // Le coin de droite est droit : son pixel d'angle est trace.
        assert_eq!(px(&s, 33, 4), 0x0000_C800);
        assert_eq!(px(&s, 33, 23), 0x0000_C800);
        // Le coin de gauche est arrondi : l'angle reste vide.
        assert_eq!(px(&s, 4, 4), 0);
    }
}
