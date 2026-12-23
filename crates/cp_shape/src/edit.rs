//! L'edition, pour le grand editeur (`cp_fxcview::big`) : les aimants (GRID
//! X, SNAP Y), les points (poser, deplacer, enlever, couper), les losanges
//! (courber, redresser, marche <-> pente), le point SUSTAIN, le pinceau, les
//! retournements. Les gestes sont ceux de la maquette validee
//! (`ShapeEditor.dc.html`) ; chaque geste garde la forme valide (x
//! croissants, bouts a 0 et 1).

use crate::model::{K_LINEAR, MAX_POINTS, Point, Seg, Shape, clamp01, sine_f};

/// L'ecart sous lequel un clic tombe sur un point existant (la maquette).
pub const SAME_X: f64 = 0.002;

/// La tension qu'un losange tire peut donner, au plus (la maquette).
pub const BEND_MAX: f64 = 12.0;

/// L'arc de sinus dont le milieu est a la part `f` : `sine_f(u, 0,5)` va de
/// 0,707 (u = -1) a 0,293 (u = +1), en descendant ; par dichotomie, borne a
/// -1 .. 1.
fn sine_for(f: f64) -> f64 {
    let (mut lo, mut hi) = (-1.0f64, 1.0f64);
    if f >= sine_f(lo, 0.5) {
        return lo;
    }
    if f <= sine_f(hi, 0.5) {
        return hi;
    }
    for _ in 0..60 {
        let m = 0.5 * (lo + hi);
        if sine_f(m, 0.5) > f {
            lo = m;
        } else {
            hi = m;
        }
    }
    0.5 * (lo + hi)
}

/// x cale sur `div` colonnes (0 : libre).
pub fn snap_x(x: f64, div: u32) -> f64 {
    if div == 0 {
        return x;
    }
    let n = div as f64;
    (x * n).round() / n
}

/// L'aimant vertical.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnapY {
    Free,
    /// `n` marches : les niveaux i / n.
    Steps(u32),
    /// Une gamme : y = 0 est un Do, y = 1 est `range` demi-tons plus haut ;
    /// un demi-ton st est permis si le bit `(st mod 12 - root) mod 12` de
    /// `mask` est pose (bit 0 : la tonique). Le mineur de Do : `mask`
    /// 0b0101_1010_1101, `root` 0.
    Scale {
        mask: u16,
        root: u8,
        range: u8,
    },
}

/// Les masques des gammes de la maquette (bit d : l'intervalle d).
pub const MINOR: u16 = 0b0101_1010_1101;
pub const MAJOR: u16 = 0b1010_1011_0101;
pub const CHROMATIC: u16 = 0b1111_1111_1111;

/// Le masque d'une gamme ecrite en intervalles (0 = la tonique).
pub fn mask_of(intervals: &[u8]) -> u16 {
    intervals.iter().fold(0, |m, &d| m | 1 << (d % 12))
}

impl SnapY {
    /// Le niveau permis le plus proche de `v` (le plus bas a egalite) ; `v`
    /// si rien n'est permis.
    fn nearest(&self, v: f64) -> f64 {
        let mut best = v;
        let mut bd = f64::INFINITY;
        let mut consider = |l: f64| {
            let d = (l - v).abs();
            if d < bd {
                bd = d;
                best = l;
            }
        };
        match *self {
            SnapY::Free => return v,
            SnapY::Steps(n) => {
                if n == 0 {
                    return v;
                }
                for i in 0..=n {
                    consider(i as f64 / n as f64);
                }
            }
            SnapY::Scale { mask, root, range } => {
                if range == 0 {
                    return v;
                }
                for st in 0..=range as i32 {
                    let d = (st % 12 - root as i32).rem_euclid(12);
                    if mask & (1 << d) != 0 {
                        consider(st as f64 / range as f64);
                    }
                }
            }
        }
        best
    }
}

/// y cale par l'aimant.
pub fn snap_y(y: f64, snap: &SnapY) -> f64 {
    snap.nearest(y)
}

impl Shape {
    /// Le rang du point le plus proche de `x`.
    fn nearest_point(&self, x: f64) -> usize {
        let mut b = 0;
        let mut bd = f64::INFINITY;
        for (i, p) in self.points().iter().enumerate() {
            let d = (p.x - x).abs();
            if d < bd {
                bd = d;
                b = i;
            }
        }
        b
    }

    fn write(&mut self, pts: &[Point]) {
        let sus_x = self.sus_x();
        self.set_points(pts);
        self.sus = self.nearest_point(sus_x);
    }

    /// Un clic dans la forme : un point existant a moins de [`SAME_X`] y
    /// prend la hauteur `y` ; sinon un point neuf (le segment qu'il coupe
    /// lui passe sa sorte, la tension partagee au prorata). Rend son rang ;
    /// rien si la forme est pleine.
    pub fn add_point(&mut self, x: f64, y: f64) -> Option<usize> {
        let x = clamp01(x);
        let y = clamp01(y);
        if let Some(i) = self.points().iter().position(|p| (p.x - x).abs() < SAME_X) {
            self.pts_mut(i).y = y;
            return Some(i);
        }
        if self.len() >= MAX_POINTS {
            return None;
        }
        let mut pts = self.points().to_vec();
        let n = pts.len();
        let mut i = pts.iter().position(|p| p.x > x).unwrap_or(0);
        if i < 1 {
            i = n - 1;
        }
        let prev = pts[i - 1];
        let next = pts[i];
        let span = next.x - prev.x;
        let a = if span > 0.0 { (x - prev.x) / span } else { 0.5 };
        let (s0, s1) = prev.seg.split(a);
        pts[i - 1].seg = s0;
        pts.insert(i, Point::new(x, y, s1));
        let sus = if self.sus >= i {
            self.sus + 1
        } else {
            self.sus
        };
        self.set_points(&pts);
        self.sus = sus.min(self.len() - 1);
        Some(i)
    }

    /// Coupe la forme a `x` sans la changer : un point neuf sur la courbe
    /// (exact pour les courbes et les marches). Rend son rang (celui d'un
    /// point deja la).
    pub fn split_at(&mut self, x: f64) -> Option<usize> {
        let x = clamp01(x);
        if let Some(i) = self.points().iter().position(|p| (p.x - x).abs() < 1e-12) {
            return Some(i);
        }
        let y = self.value_at(x);
        let mut pts = self.points().to_vec();
        if pts.len() >= MAX_POINTS {
            return None;
        }
        let i = pts.iter().position(|p| p.x > x)?;
        let prev = pts[i - 1];
        let a = (x - prev.x) / (pts[i].x - prev.x);
        let (s0, s1) = prev.seg.split(a);
        pts[i - 1].seg = s0;
        pts.insert(i, Point::new(x, y, s1));
        let sus = if self.sus >= i {
            self.sus + 1
        } else {
            self.sus
        };
        self.set_points(&pts);
        self.sus = sus.min(self.len() - 1);
        Some(i)
    }

    fn pts_mut(&mut self, i: usize) -> &mut Point {
        // Le tableau fixe derriere `points()` : seul ce module y touche,
        // par les gestes qui gardent la forme valide.
        self.point_slot(i)
    }

    /// Deplace le point `i` : les bouts gardent leur x (0 et 1), un point du
    /// milieu reste entre ses voisins (a [`SAME_X`] pres).
    pub fn move_point(&mut self, i: usize, x: f64, y: f64) -> bool {
        let n = self.len();
        if i >= n {
            return false;
        }
        let x = if i == 0 {
            0.0
        } else if i == n - 1 {
            1.0
        } else {
            let (prev, next) = (self.points()[i - 1].x, self.points()[i + 1].x);
            let x = x.min(next - SAME_X).max(prev + SAME_X);
            // Des voisins plus serres que l'ecart : entre eux, quand meme.
            x.min(next).max(prev)
        };
        let p = self.pts_mut(i);
        p.x = x;
        p.y = clamp01(y);
        true
    }

    /// Enleve le point `i` (jamais un bout, jamais sous deux points).
    pub fn delete_point(&mut self, i: usize) -> bool {
        let n = self.len();
        if i == 0 || i + 1 >= n || n <= 2 {
            return false;
        }
        let mut pts = self.points().to_vec();
        pts.remove(i);
        let sus = if self.sus > i {
            self.sus - 1
        } else {
            self.sus.min(pts.len() - 1)
        };
        self.set_points(&pts);
        self.sus = sus;
        true
    }

    /// La sorte du segment qui part du point `i`.
    pub fn set_seg(&mut self, i: usize, seg: Seg) -> bool {
        if i + 1 >= self.len() {
            return false;
        }
        self.pts_mut(i).seg = seg.fixed();
        true
    }

    /// Le losange du segment `i` tire a la hauteur `y` : le milieu du segment
    /// passe par elle (la maquette). Une courbe prend la tension k ou `f(0,5)`
    /// vaut la part visee (`k = 2 ln(1 / f - 1)`, de -12 a 12) ; un arc de
    /// sinus, son reglage u (le meme geste) ; une marche, un segment plat
    /// (moins de 2 % de hauteur) : rien. La part est bornee a 3 .. 97 %.
    pub fn bend(&mut self, i: usize, y: f64) -> bool {
        let n = self.len();
        if i + 1 >= n {
            return false;
        }
        let (p, q) = (self.points()[i], self.points()[i + 1]);
        let span = q.y - p.y;
        if p.seg == Seg::Step || span.abs() < 0.02 {
            return false;
        }
        let f = ((y - p.y) / span).clamp(0.03, 0.97);
        let seg = match p.seg {
            Seg::Sine(_) => Seg::Sine(sine_for(f)),
            _ => Seg::Curve((2.0 * (1.0 / f - 1.0).ln()).clamp(-BEND_MAX, BEND_MAX)),
        };
        self.set_seg(i, seg)
    }

    /// Le double-clic sur un losange (la maquette) : une courbe (ou un arc)
    /// redevient droite, une droite devient une marche, une marche redevient
    /// droite.
    pub fn cycle_seg(&mut self, i: usize) -> bool {
        let Some(p) = self.points().get(i).copied() else {
            return false;
        };
        let seg = match p.seg {
            Seg::Curve(k) if k.abs() <= K_LINEAR => Seg::Step,
            _ => Seg::LINE,
        };
        self.set_seg(i, seg)
    }

    /// Ctrl + clic sur un losange : marche <-> pente (droite).
    pub fn toggle_step(&mut self, i: usize) -> bool {
        let Some(p) = self.points().get(i).copied() else {
            return false;
        };
        let seg = if p.seg == Seg::Step {
            Seg::LINE
        } else {
            Seg::Step
        };
        self.set_seg(i, seg)
    }

    /// Le point SUSTAIN pose sur le point le plus proche de `x` (l'etiquette
    /// tiree a la main). Rend son rang.
    pub fn sus_to(&mut self, x: f64) -> usize {
        self.sus = self.nearest_point(clamp01(x));
        self.sus
    }

    /// Le pinceau : la case [x0, x1] devient une marche a la hauteur `y` ;
    /// la forme reprend apres elle la ou elle etait (le morceau d'une courbe
    /// garde sa courbure : la tension au prorata). Faux si la forme serait
    /// trop pleine.
    pub fn brush(&mut self, x0: f64, x1: f64, y: f64) -> bool {
        let (a, b) = if x0 <= x1 { (x0, x1) } else { (x1, x0) };
        let (a, b, y) = (clamp01(a), clamp01(b), clamp01(y));
        if b - a <= 0.0 {
            return false;
        }
        let old = self.points();
        let tail = if b >= 1.0 - 1e-9 {
            Point::line(1.0, y)
        } else {
            let vb = self.value_at(b);
            let k = old.iter().rposition(|p| p.x <= b + 1e-9).unwrap_or(0);
            let seg = match old.get(k + 1) {
                Some(q) if q.x > old[k].x => {
                    let frac = (b - old[k].x) / (q.x - old[k].x);
                    old[k].seg.split(frac.clamp(0.0, 1.0)).1
                }
                _ => old[k].seg,
            };
            Point::new(b, vb, seg)
        };
        let mut pts: Vec<Point> = old
            .iter()
            .copied()
            .filter(|p| p.x < a - 1e-9 || p.x > b + 1e-9)
            .collect();
        pts.push(Point::step(a, y));
        pts.push(tail);
        if pts.len() > MAX_POINTS {
            return false;
        }
        pts.sort_by(|p, q| p.x.total_cmp(&q.x));
        self.write(&pts);
        true
    }

    /// Retourne gauche <-> droite : chaque segment parcouru a l'envers
    /// (exact), le point SUSTAIN suit. Une marche qui suivait une pente
    /// garde le saut : la pente arrive a sa hauteur, la marche repart du
    /// meme x (deux points au meme x ; la maquette perdait ce saut).
    pub fn flip_h(&mut self) {
        let o = self.points().to_vec();
        let n = o.len();
        let build = |jumps: bool| {
            let mut pts = Vec::with_capacity(n + 4);
            for j in 0..n - 1 {
                let src = o[n - 1 - j];
                let sg = o[n - 2 - j];
                let x = 1.0 - src.x;
                if sg.seg == Seg::Step {
                    // La pente qui arrive ici (le segment de `src`, a
                    // l'envers) finit a la hauteur de `src`.
                    if jumps && j > 0 && src.seg != Seg::Step && src.y != sg.y {
                        pts.push(Point::line(x, src.y));
                    }
                    pts.push(Point::step(x, sg.y));
                } else {
                    pts.push(Point::new(x, src.y, sg.seg.mirrored()));
                }
            }
            pts.push(Point::line(1.0, o[0].y));
            pts[0].x = 0.0;
            pts
        };
        let mut pts = build(true);
        if pts.len() > MAX_POINTS {
            // Trop plein pour garder chaque saut : un point par point (la
            // maquette).
            pts = build(false);
        }
        let sus_x = 1.0 - self.sus_x();
        self.set_points(&pts);
        self.sus = self.nearest_point(sus_x);
    }

    /// Retourne haut <-> bas (les courbes gardent leur tension : exact).
    pub fn flip_v(&mut self) {
        let mut pts = self.points().to_vec();
        for p in &mut pts {
            p.y = 1.0 - p.y;
        }
        let sus = self.sus;
        self.set_points(&pts);
        self.sus = sus;
    }

    /// Une droite au neutre (0,5 bipolaire, 0 sinon).
    pub fn clear(&mut self) {
        let b = self.neutral();
        let sus = self.sus.min(1);
        self.set_points(&[Point::line(0.0, b), Point::line(1.0, b)]);
        self.sus = sus;
    }
}
