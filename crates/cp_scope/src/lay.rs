//! Les places : quelle disposition pour quelle taille, ou tombe chaque vue,
//! ou se tirent leurs bords. Rien que des nombres : la meme reponse au
//! dessin, aux gestes et a l'avance.

use cp_gfx::IRect;

/// Les dispositions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shape {
    /// Deux rangees : deux vues, puis trois.
    Wide,
    /// Les memes, plus serrees.
    Mid,
    /// Une colonne (le docker de cote).
    Side,
    /// Une rangee (le docker du bas).
    Low,
}

pub(crate) const SHAPES: [Shape; 4] = [Shape::Wide, Shape::Mid, Shape::Side, Shape::Low];

/// Les vues d'une fenetre.
pub(crate) const SLOTS: usize = 5;

/// Les bords d'une disposition (0..1 de leur longueur), de gauche a droite
/// et de haut en bas :
/// - `Wide`, `Mid` : entre les rangees ; dans celle du haut ; les deux de
///   celle du bas.
/// - `Side` : entre les quatre rangees ; le milieu de la deuxieme.
/// - `Low` : entre les cinq vues.
pub(crate) type Cuts = [f32; 4];

impl Shape {
    pub fn cuts(self) -> Cuts {
        match self {
            Shape::Wide => [0.56, 0.66, 0.38, 0.66],
            Shape::Mid => [0.56, 0.6, 0.36, 0.68],
            Shape::Side => [0.23, 0.44, 0.78, 0.5],
            Shape::Low => [0.3, 0.43, 0.66, 0.8],
        }
    }

    pub fn id(self) -> usize {
        self as usize
    }

    /// Celle d'une place de `w` x `h` (px a 100 %).
    pub fn of(w: f32, h: f32) -> Shape {
        if w < 560.0 {
            Shape::Side
        } else if h < 300.0 {
            Shape::Low
        } else if w < 900.0 {
            if h > w * 1.25 {
                Shape::Side
            } else {
                Shape::Mid
            }
        } else {
            Shape::Wide
        }
    }

    /// Les bords voisins, pour borner celui-ci.
    fn around(self, i: usize, c: &Cuts) -> (f32, f32) {
        let chain = |i: usize, from: usize, to: usize| {
            let a = if i > from { c[i - 1] } else { 0.0 };
            let b = if i + 1 < to { c[i + 1] } else { 1.0 };
            (a, b)
        };
        match (self, i) {
            (Shape::Wide | Shape::Mid, 0 | 1) | (Shape::Side, 3) => (0.0, 1.0),
            (Shape::Wide | Shape::Mid, _) => chain(i, 2, 4),
            (Shape::Side, _) => chain(i, 0, 3),
            (Shape::Low, _) => chain(i, 0, 4),
        }
    }

    /// Le bord `i` a `v`, sans ecraser ses voisins.
    pub fn bound(self, i: usize, v: f32, c: &Cuts) -> f32 {
        let (a, b) = self.around(i, c);
        let m = 0.1f32.min((b - a) * 0.5);
        if v.is_finite() {
            v.clamp(a + m, b - m)
        } else {
            self.cuts()[i]
        }
    }
}

/// Un bord qui se tire.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Seam {
    pub cut: usize,
    /// La ou il se prend.
    pub hit: IRect,
    /// Il se tire de cote (sinon de haut en bas).
    pub across: bool,
    /// Ce qu'il partage : l'origine et la longueur (px).
    pub from: f32,
    pub span: f32,
}

/// Les places d'une fenetre.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Lay {
    pub shape: Shape,
    /// La vue de chaque place (son rang parmi les cinq), et son panneau.
    cells: [(usize, IRect); SLOTS],
    n: usize,
    seams: [Seam; 4],
    m: usize,
}

impl Lay {
    pub fn cells(&self) -> &[(usize, IRect)] {
        &self.cells[..self.n]
    }

    pub fn seams(&self) -> &[Seam] {
        &self.seams[..self.m]
    }

    /// Une seule vue, la `slot`-ieme, partout dans `r`.
    pub fn one(slot: usize, r: IRect) -> Lay {
        let mut l = Lay::empty(Shape::Wide);
        l.cells[0] = (slot, r);
        l.n = 1;
        l
    }

    fn empty(shape: Shape) -> Lay {
        let s = Seam {
            cut: 0,
            hit: IRect::default(),
            across: false,
            from: 0.0,
            span: 1.0,
        };
        Lay {
            shape,
            cells: [(0, IRect::default()); SLOTS],
            n: 0,
            seams: [s; 4],
            m: 0,
        }
    }

    /// Les places dans `r` (le corps, marges comprises), a l'echelle `s`.
    pub fn of(r: IRect, s: f32, shape: Shape, c: &Cuts) -> Lay {
        let gap = (6.0 * s).round();
        let mut l = Lay::empty(shape);
        let (x0, y0) = (r.x as f32, r.y as f32);
        // Chaque part porte son ecart : la derniere finit au bord.
        let (gw, gh) = (r.w as f32 + gap, r.h as f32 + gap);
        let (cw, ch) = (gw / s, gh / s);
        let cell = |a: f32, b: f32, p: f32, q: f32| {
            let (xa, xb) = ((a * gw).round(), (b * gw).round());
            let (ya, yb) = ((p * gh).round(), (q * gh).round());
            IRect::new(
                (x0 + xa) as i32,
                (y0 + ya) as i32,
                (xb - xa - gap).max(0.0) as i32,
                (yb - ya - gap).max(0.0) as i32,
            )
        };
        let grip = (2.0 * s).round();
        let put = |l: &mut Lay, cut: usize, across: bool, a: f32, b: f32, at: f32| {
            // `a..b` : ce que le bord longe ; `at` : ou il est.
            let hit = if across {
                let x = (at * gw).round() - gap;
                let (p, q) = ((a * gh).round(), (b * gh).round() - gap);
                IRect::new(
                    (x0 + x - grip) as i32,
                    (y0 + p) as i32,
                    (gap + 2.0 * grip) as i32,
                    (q - p) as i32,
                )
            } else {
                let y = (at * gh).round() - gap;
                let (p, q) = ((a * gw).round(), (b * gw).round() - gap);
                IRect::new(
                    (x0 + p) as i32,
                    (y0 + y - grip) as i32,
                    (q - p) as i32,
                    (gap + 2.0 * grip) as i32,
                )
            };
            l.seams[l.m] = Seam {
                cut,
                hit,
                across,
                from: if across {
                    x0 - gap * 0.5
                } else {
                    y0 - gap * 0.5
                },
                span: if across { gw } else { gh },
            };
            l.m += 1;
        };
        match shape {
            Shape::Wide | Shape::Mid => {
                l.cells = [
                    (0, cell(0.0, c[1], 0.0, c[0])),
                    (1, cell(c[1], 1.0, 0.0, c[0])),
                    (2, cell(0.0, c[2], c[0], 1.0)),
                    (3, cell(c[2], c[3], c[0], 1.0)),
                    (4, cell(c[3], 1.0, c[0], 1.0)),
                ];
                l.n = 5;
                put(&mut l, 0, false, 0.0, 1.0, c[0]);
                put(&mut l, 1, true, 0.0, c[0], c[1]);
                put(&mut l, 2, true, c[0], 1.0, c[2]);
                put(&mut l, 3, true, c[0], 1.0, c[3]);
            }
            Shape::Side => {
                // Une fenetre courte en montre moins : les places qui
                // restent gardent leurs parts entre elles.
                let rows = ((ch / 116.0) as usize).clamp(1, 4);
                let end = if rows == 4 { 1.0 } else { c[rows - 1] };
                let k = |i: usize| if i >= rows { 1.0 } else { c[i - 1] / end };
                let top = |i: usize| if i == 0 { 0.0 } else { k(i) };
                l.cells[0] = (0, cell(0.0, 1.0, 0.0, k(1)));
                l.n = 1;
                if rows > 1 {
                    l.cells[1] = (1, cell(0.0, c[3], top(1), k(2)));
                    l.cells[2] = (4, cell(c[3], 1.0, top(1), k(2)));
                    l.n = 3;
                    put(&mut l, 3, true, top(1), k(2), c[3]);
                }
                for (i, slot) in [(2, 3), (3, 2)] {
                    if rows > i {
                        l.cells[l.n] = (slot, cell(0.0, 1.0, top(i), k(i + 1)));
                        l.n += 1;
                    }
                }
                for i in 1..rows {
                    put(&mut l, i - 1, false, 0.0, 1.0, k(i));
                    let q = &mut l.seams[l.m - 1];
                    // La part se compte sur la hauteur des quatre rangees.
                    q.span /= end;
                }
            }
            Shape::Low => {
                let n = ((cw / 170.0) as usize).clamp(1, SLOTS);
                let end = if n == SLOTS { 1.0 } else { c[n - 1] };
                let k = |i: usize| match i {
                    0 => 0.0,
                    i if i >= n => 1.0,
                    i => c[i - 1] / end,
                };
                for (i, c) in l.cells[..n].iter_mut().enumerate() {
                    *c = (i, cell(k(i), k(i + 1), 0.0, 1.0));
                }
                l.n = n;
                for i in 1..n {
                    put(&mut l, i - 1, true, 0.0, 1.0, k(i));
                    l.seams[l.m - 1].span /= end;
                }
            }
        }
        l
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_places_are_those_of_the_mockup() {
        // Scope.png : 1000 x 640, le corps sous 36 px, 6 px de marge.
        let r = IRect::new(6, 42, 988, 592);
        let l = Lay::of(r, 1.0, Shape::Wide, &Shape::Wide.cuts());
        let at = |i: usize| {
            let r = l.cells()[i].1;
            (r.x, r.y, r.w, r.h)
        };
        assert_eq!(at(0), (6, 42, 650, 329));
        assert_eq!(at(1), (662, 42, 332, 329));
        assert_eq!(at(2), (6, 377, 372, 257));
        assert_eq!(at(3), (384, 377, 272, 257));
        assert_eq!(at(4), (662, 377, 332, 257));
    }

    #[test]
    fn each_size_has_its_shape() {
        assert_eq!(Shape::of(1000.0, 598.0), Shape::Wide);
        assert_eq!(Shape::of(700.0, 456.0), Shape::Mid);
        assert_eq!(Shape::of(396.0, 956.0), Shape::Side);
        assert_eq!(Shape::of(1900.0, 216.0), Shape::Low);
        assert_eq!(Shape::of(1900.0, 136.0), Shape::Low);
        assert_eq!(Shape::of(800.0, 1200.0), Shape::Side);
    }

    #[test]
    fn panels_never_overlap_nor_leave() {
        for s in [1.0f32, 1.25, 1.5, 2.0] {
            for (w, h) in [
                (988, 592),
                (700, 450),
                (384, 956),
                (384, 300),
                (384, 90),
                (1888, 130),
                (640, 210),
            ] {
                let r = IRect::new(6, 44, (w as f32 * s) as i32, (h as f32 * s) as i32);
                for sh in SHAPES {
                    for c in [sh.cuts(), [0.2, 0.3, 0.4, 0.9]] {
                        let l = Lay::of(r, s, sh, &c);
                        let v = l.cells();
                        assert!(!v.is_empty());
                        for (i, (_, a)) in v.iter().enumerate() {
                            assert!(a.x >= r.x && a.right() <= r.right() + 1, "{sh:?} {a:?}");
                            assert!(a.y >= r.y && a.bottom() <= r.bottom() + 1, "{sh:?} {a:?}");
                            for (_, b) in &v[i + 1..] {
                                assert!(a.intersect(b).is_empty(), "{sh:?} {a:?} {b:?}");
                            }
                        }
                        // La derniere place touche le bord.
                        assert!(v.iter().any(|(_, a)| (a.bottom() - r.bottom()).abs() <= 1));
                        assert!(v.iter().any(|(_, a)| (a.right() - r.right()).abs() <= 1));
                    }
                }
            }
        }
    }

    #[test]
    fn a_seam_follows_the_mouse() {
        let r = IRect::new(6, 42, 988, 592);
        for sh in SHAPES {
            let c = sh.cuts();
            let l = Lay::of(r, 1.0, sh, &c);
            for q in l.seams() {
                // Le milieu du bord rend la part du bord.
                let (cx, cy) = (
                    q.hit.x as f32 + q.hit.w as f32 * 0.5,
                    q.hit.y as f32 + q.hit.h as f32 * 0.5,
                );
                let v = ((if q.across { cx } else { cy }) - q.from) / q.span;
                assert!((v - c[q.cut]).abs() < 0.003, "{sh:?} {} : {v}", q.cut);
            }
        }
    }

    #[test]
    fn a_cut_stays_between_its_neighbours() {
        let s = Shape::Low;
        let c = s.cuts();
        assert!(s.bound(1, 0.0, &c) > c[0] && s.bound(1, 1.0, &c) < c[2]);
        assert_eq!(s.bound(1, 0.5, &c), 0.5);
        assert_eq!(s.bound(1, f32::NAN, &c), c[1]);
        assert_eq!(Shape::Side.bound(3, 0.9, &Shape::Side.cuts()), 0.9);
    }
}
