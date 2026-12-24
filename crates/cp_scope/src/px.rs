//! Les pixels des vues : des traits et des disques qui s'ajoutent, une
//! surface sous une courbe, une trace qui s'efface. Tout s'ecrit en entiers
//! dans la surface du dessin ([`Pixels`]), coupe a son decoupage, sans une
//! allocation : le cout d'une vue est celui de ses pixels.

use cp_gfx::{Color, IRect, Pixels};

const M: u32 = 0x00FF_00FF;

/// Huit pixels en trente-deux octets : ce que SSE2 traite d'un coup. Les
/// calculs sont en `wrapping` : leurs bornes sont sues, et un essai de
/// debordement par octet empecherait de les grouper.
type Lane = [u8; 32];

#[inline(always)]
fn bytes(a: &[u32]) -> Lane {
    let mut x = [0u8; 32];
    for (x, a) in x.chunks_exact_mut(4).zip(a) {
        x.copy_from_slice(&a.to_ne_bytes());
    }
    x
}

#[inline(always)]
fn words(d: &mut [u32], o: &Lane) {
    for (d, o) in d.iter_mut().zip(o.chunks_exact(4)) {
        *d = u32::from_ne_bytes([o[0], o[1], o[2], o[3]]);
    }
}

/// `x` vers `y`, de `w` / 256 (un poids par octet), arrondi.
#[inline(always)]
fn mix8(x: &Lane, y: &Lane, w: &[u16; 32]) -> Lane {
    let mut o = [0u8; 32];
    for i in 0..32 {
        let a = (x[i] as u16).wrapping_mul(256u16.wrapping_sub(w[i]));
        let b = (y[i] as u16).wrapping_mul(w[i]);
        o[i] = (a.wrapping_add(b).wrapping_add(128) >> 8) as u8;
    }
    o
}

#[inline(always)]
fn plus8(x: &Lane, y: &Lane) -> Lane {
    let mut o = [0u8; 32];
    for i in 0..32 {
        o[i] = x[i].saturating_add(y[i]);
    }
    o
}

/// Un pixel premultiplie multiplie par `k` / 256.
#[inline(always)]
pub(crate) fn scale(p: u32, k: u32) -> u32 {
    let rb = ((p & M).wrapping_mul(k) >> 8) & M;
    let ag = ((p >> 8) & M).wrapping_mul(k) & !M;
    rb | ag
}

/// La somme, chaque voie bornee a 255.
#[inline(always)]
pub(crate) fn add(d: u32, s: u32) -> u32 {
    let sat = |v: u32| {
        let c = v & 0x0100_0100;
        (v | c.wrapping_sub(c >> 8)) & M
    };
    let rb = sat((d & M).wrapping_add(s & M));
    let ag = sat(((d >> 8) & M).wrapping_add((s >> 8) & M));
    rb | ag << 8
}

/// `s` (premultiplie) par-dessus `d`.
#[inline(always)]
pub(crate) fn over(d: u32, s: u32) -> u32 {
    let inv = 256 - ((s >> 24) + (s >> 31));
    add(scale(d, inv), s)
}

/// `d` vers la couleur opaque `c`, de `k` / 256.
#[inline(always)]
pub(crate) fn mix(d: u32, c: u32, k: u32) -> u32 {
    let j = 256u32.wrapping_sub(k);
    let two = |d: u32, c: u32| {
        let v = (d & M)
            .wrapping_mul(j)
            .wrapping_add((c & M).wrapping_mul(k));
        v.wrapping_add(0x0080_0080)
    };
    ((two(d, c) >> 8) & M) | (two(d >> 8, c >> 8) & !M)
}

/// La couleur, opaque.
#[inline]
pub(crate) fn solid(c: Color) -> u32 {
    c.with_alpha(255).premul()
}

/// La couleur a `a` (0..1), premultipliee : ce qu'une lumiere ajoute.
#[inline]
pub(crate) fn light(c: Color, a: f32) -> u32 {
    c.with_alpha((a.clamp(0.0, 1.0) * 255.0 + 0.5) as u8)
        .premul()
}

#[inline]
fn k256(a: f32) -> u32 {
    (a.clamp(0.0, 1.0) * 256.0 + 0.5) as u32
}

/// Remplit un rectangle.
pub(crate) fn fill(p: &mut Pixels, r: IRect, c: u32) {
    for y in r.y..r.bottom() {
        if let Some((_, row)) = p.row(r.x, r.right(), y) {
            row.fill(c);
        }
    }
}

/// Un rectangle aux coins ronds de `rad`, de la couleur `c` (son alpha
/// compte) ; sans chemin ni allocation : il se dessine a chaque image.
pub(crate) fn round(p: &mut Pixels, r: IRect, rad: f32, c: Color) {
    let (k, c) = ((c.a as u32 * 257) >> 8, solid(c));
    let n = (rad.ceil() as i32).min(r.w / 2).min(r.h / 2).max(0);
    for y in r.y..r.bottom() {
        // Combien de lignes jusqu'au bord le plus proche.
        let v = (y - r.y).min(r.bottom() - 1 - y);
        let Some((x0, row)) = p.row(r.x, r.right(), y) else {
            continue;
        };
        for (i, d) in row.iter_mut().enumerate() {
            let u = (x0 + i as i32 - r.x).min(r.right() - 1 - x0 - i as i32);
            let m = if v < n && u < n {
                let (dx, dy) = (rad - u as f32 - 0.5, rad - v as f32 - 0.5);
                let q = (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt();
                (k as f32 * (rad + 0.5 - q).clamp(0.0, 1.0)) as u32
            } else {
                k
            };
            *d = mix(*d, c, m);
        }
    }
}

/// Le cadre d'un panneau deja dessine : ses coins ronds (le fond `out`
/// revient dehors), son filet de `t` px.
pub(crate) fn frame(p: &mut Pixels, r: IRect, rad: f32, t: f32, out: Color, seam: Color) {
    let (out, seam) = (solid(out), solid(seam));
    let n = (rad.ceil() as i32).min(r.w / 2).min(r.h / 2).max(0);
    let w = t as i32;
    fill(p, IRect::new(r.x + n, r.y, r.w - 2 * n, w), seam);
    fill(p, IRect::new(r.x + n, r.bottom() - w, r.w - 2 * n, w), seam);
    fill(p, IRect::new(r.x, r.y + n, w, r.h - 2 * n), seam);
    fill(p, IRect::new(r.right() - w, r.y + n, w, r.h - 2 * n), seam);
    for v in 0..n {
        for y in [r.y + v, r.bottom() - 1 - v] {
            for (x0, x1) in [(r.x, r.x + n), (r.right() - n, r.right())] {
                let Some((x, row)) = p.row(x0, x1, y) else {
                    continue;
                };
                for (i, d) in row.iter_mut().enumerate() {
                    let x = x + i as i32;
                    let u = (x - r.x).min(r.right() - 1 - x);
                    let (dx, dy) = (rad - u as f32 - 0.5, rad - v as f32 - 0.5);
                    let q = (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt();
                    let k = |a: f32| (a.clamp(0.0, 1.0) * 256.0) as u32;
                    *d = mix(mix(*d, seam, k(q - (rad - t) + 0.5)), out, k(q - rad + 0.5));
                }
            }
        }
    }
}

/// La distance (au carre) d'un point a un segment.
#[inline(always)]
fn dist2(px: f32, py: f32, a: (f32, f32), v: (f32, f32), inv: f32) -> f32 {
    let (qx, qy) = (px - a.0, py - a.1);
    let t = ((qx * v.0 + qy * v.1) * inv).clamp(0.0, 1.0);
    let (dx, dy) = (qx - t * v.0, qy - t * v.1);
    dx * dx + dy * dy
}

/// La couverture d'un trait de demi-largeur `r` a la distance `d`.
#[inline(always)]
fn cover(r: f32, d: f32) -> f32 {
    if r < 0.5 {
        2.0 * r * (1.0 - d).clamp(0.0, 1.0)
    } else {
        (r + 0.5 - d).clamp(0.0, 1.0)
    }
}

/// Un trait droit, epais de `w`, de la couleur `c` a `a` (0..1).
pub(crate) fn line(p: &mut Pixels, a: (f32, f32), b: (f32, f32), w: f32, c: Color, al: f32) {
    let r = w * 0.5;
    let e = r.max(0.5) + 0.5;
    let v = (b.0 - a.0, b.1 - a.1);
    let l2 = v.0 * v.0 + v.1 * v.1;
    let inv = if l2 > 1e-9 { 1.0 / l2 } else { 0.0 };
    let bd = p.bounds();
    let c = solid(c);
    let y0 = ((a.1.min(b.1) - e).floor() as i32).max(bd.y);
    let y1 = ((a.1.max(b.1) + e).ceil() as i32).min(bd.bottom());
    for y in y0..y1 {
        let yc = y as f32 + 0.5;
        // Ce que le trait couvre de cette ligne.
        let (xa, xb) = if v.1.abs() < 1e-4 {
            (a.0.min(b.0), a.0.max(b.0))
        } else {
            let t0 = ((yc - e - a.1) / v.1).clamp(0.0, 1.0);
            let t1 = ((yc + e - a.1) / v.1).clamp(0.0, 1.0);
            let (x0, x1) = (a.0 + v.0 * t0, a.0 + v.0 * t1);
            (x0.min(x1), x0.max(x1))
        };
        let (x0, x1) = ((xa - e).floor() as i32, (xb + e).ceil() as i32);
        if let Some((x0, row)) = p.row(x0, x1, y) {
            for (i, d) in row.iter_mut().enumerate() {
                let q = dist2((x0 + i as i32) as f32 + 0.5, yc, a, v, inv).sqrt();
                let k = k256(cover(r, q) * al);
                if k > 0 {
                    *d = mix(*d, c, k);
                }
            }
        }
    }
}

/// Un disque pose (son alpha compte), aux bords doux.
pub(crate) fn dot(p: &mut Pixels, cx: f32, cy: f32, r: f32, c: Color) {
    let (al, c) = (c.a as f32 / 255.0, solid(c));
    let e = r + 0.5;
    for y in (cy - e).floor() as i32..(cy + e).ceil() as i32 {
        let dy = y as f32 + 0.5 - cy;
        let Some((x0, row)) = p.row((cx - e).floor() as i32, (cx + e).ceil() as i32, y) else {
            continue;
        };
        for (i, d) in row.iter_mut().enumerate() {
            let dx = (x0 + i as i32) as f32 + 0.5 - cx;
            let q = (dx * dx + dy * dy).sqrt();
            *d = mix(*d, c, k256((e - q).clamp(0.0, 1.0) * al));
        }
    }
}

/// Un disque qui s'ajoute (une lueur) : `c` deja premultipliee.
pub(crate) fn glow(p: &mut Pixels, cx: f32, cy: f32, r: f32, c: u32) {
    let e = r + 0.5;
    let bd = p.bounds();
    let y0 = ((cy - e).floor() as i32).max(bd.y);
    let y1 = ((cy + e).ceil() as i32).min(bd.bottom());
    for y in y0..y1 {
        let dy = y as f32 + 0.5 - cy;
        let hw = (e * e - dy * dy).max(0.0).sqrt();
        // Plein jusque la : le bord seul se calcule.
        let inner = (r - 0.5).max(0.0);
        let hi = (inner * inner - dy * dy).max(0.0).sqrt();
        let (x0, x1) = ((cx - hw).floor() as i32, (cx + hw).ceil() as i32);
        let Some((x0, row)) = p.row(x0, x1, y) else {
            continue;
        };
        disc_row(row, x0, cx, dy, r, hi, c);
    }
}

#[inline]
fn disc_row(row: &mut [u32], x0: i32, cx: f32, dy: f32, r: f32, hi: f32, c: u32) {
    let n = row.len() as i32;
    let (a, b) = if hi > 0.5 {
        let a = ((cx - hi + 0.5).ceil() as i32 - x0).clamp(0, n);
        (a, ((cx + hi - 0.5).floor() as i32 - x0).clamp(a, n))
    } else {
        (n, n)
    };
    let edge = |d: &mut u32, i: i32| {
        let dx = (x0 + i) as f32 + 0.5 - cx;
        let q = (dx * dx + dy * dy).sqrt();
        let k = k256((r + 0.5 - q).min(2.0 * r));
        if k > 0 {
            *d = add(*d, scale(c, k));
        }
    };
    let (left, rest) = row.split_at_mut(a as usize);
    let (mid, right) = rest.split_at_mut((b - a) as usize);
    for (i, d) in left.iter_mut().enumerate() {
        edge(d, i as i32);
    }
    for d in mid {
        *d = add(*d, c);
    }
    for (i, d) in right.iter_mut().enumerate() {
        edge(d, b + i as i32);
    }
}

/// Une courbe : des hauteurs a pas regulier.
#[derive(Clone, Copy)]
pub(crate) struct Curve<'a> {
    pub y: &'a [f32],
    /// L'abscisse du premier point, et le pas.
    pub x0: f32,
    pub dx: f32,
}

impl Curve<'_> {
    /// La hauteur a l'abscisse `x` (tenue aux deux bouts).
    #[inline]
    pub fn at(&self, x: f32) -> f32 {
        let n = self.y.len();
        let u = ((x - self.x0) / self.dx).clamp(0.0, (n - 1) as f32);
        let i = (u as usize).min(n - 2);
        let t = u - i as f32;
        self.y[i] + (self.y[i + 1] - self.y[i]) * t
    }

    /// Le trait de la courbe, colonne par colonne, de `xa` a `xb` : seuls les
    /// segments d'a cote comptent. `under` : la ligne sous laquelle, dans
    /// chaque colonne (depuis `xa`), quelque chose de plus proche cache tout.
    #[allow(clippy::too_many_arguments)]
    pub fn stroke(
        &self,
        p: &mut Pixels,
        xa: i32,
        xb: i32,
        w: f32,
        c: Color,
        al: f32,
        under: Option<&[f32]>,
    ) {
        let n = self.y.len();
        if n < 2 || al <= 0.0 {
            return;
        }
        let r = w * 0.5;
        let e = r.max(0.5) + 0.5;
        let bd = p.bounds();
        let c = solid(c);
        let (stride, ox, oy) = (p.stride, p.ox, p.oy);
        let last = (n - 2) as f32;
        let inv = 1.0 / self.dx;
        let end = self.x0 + (n - 1) as f32 * self.dx;
        // Le segment du moment : sa pente, sa longueur par colonne.
        let (mut seg, mut m, mut l) = (usize::MAX, 0.0f32, 1.0f32);
        for x in xa.max(bd.x)..xb.min(bd.right()) {
            let xc = x as f32 + 0.5;
            let i0 = ((xc - e - self.x0) * inv).clamp(0.0, last) as usize;
            let i1 = ((xc + e - self.x0) * inv).clamp(0.0, last) as usize;
            if i0 == i1 && xc - e >= self.x0 && xc + e <= end {
                // Un seul segment pres d'ici : la distance a sa droite.
                if seg != i0 {
                    seg = i0;
                    m = (self.y[i0 + 1] - self.y[i0]) * inv;
                    l = (1.0 + m * m).sqrt();
                }
                let v = self.y[i0] + (xc - self.x0 - i0 as f32 * self.dx) * m;
                let y0 = ((v - e * l).floor() as i32).max(bd.y);
                let mut y1 = ((v + e * l).ceil() as i32).min(bd.bottom());
                if let Some(u) = under {
                    y1 = y1.min(u[(x - xa) as usize] as i32);
                }
                if y0 >= y1 {
                    continue;
                }
                let k = 1.0 / l;
                let mut at = (y0 + oy) as usize * stride + (x + ox) as usize;
                for y in y0..y1 {
                    let q = (y as f32 + 0.5 - v).abs() * k;
                    let d = &mut p.px[at];
                    *d = mix(*d, c, k256(cover(r, q) * al));
                    at += stride;
                }
                continue;
            }
            // Les hauteurs que la courbe prend pres de cette colonne.
            let (ya, yb) = (self.at(xc - e), self.at(xc + e));
            let (mut lo, mut hi) = (ya.min(yb), ya.max(yb));
            for v in &self.y[i0 + 1..=i1.max(i0)] {
                lo = lo.min(*v);
                hi = hi.max(*v);
            }
            let mut y1 = ((hi + e).ceil() as i32).min(bd.bottom());
            if let Some(u) = under {
                y1 = y1.min(u[(x - xa) as usize] as i32);
            }
            let y0 = ((lo - e).floor() as i32).max(bd.y);
            if y0 >= y1 {
                continue;
            }
            let mut at = (y0 + oy) as usize * stride + (x + ox) as usize;
            for y in y0..y1 {
                let yc = y as f32 + 0.5;
                let mut q = f32::MAX;
                for i in i0..=i1 {
                    let a = (self.x0 + i as f32 * self.dx, self.y[i]);
                    let v = (self.dx, self.y[i + 1] - self.y[i]);
                    q = q.min(dist2(xc, yc, a, v, 1.0 / (v.0 * v.0 + v.1 * v.1)));
                }
                let k = k256(cover(r, q.sqrt()) * al);
                if k > 0 {
                    let d = &mut p.px[at];
                    *d = mix(*d, c, k);
                }
                at += stride;
            }
        }
    }
}

/// Le fond d'un graphe et une ou deux plages par colonne (la surface sous
/// une courbe, une onde) : une couleur par colonne et par cas, choisie sans
/// branchement. Tout sert d'une image a l'autre.
#[derive(Debug, Default)]
pub(crate) struct Bands {
    /// Le haut et le bas (exclu) de chaque plage, par colonne.
    pub top: [Vec<i32>; 2],
    pub bot: [Vec<i32>; 2],
    /// Les couleurs : rien, la premiere, la seconde, les deux.
    pub c: [Vec<u32>; 4],
}

impl Bands {
    /// `w` colonnes, vides, sur le fond `bg`.
    pub fn reset(&mut self, w: usize, bg: u32) {
        for v in self.top.iter_mut().chain(&mut self.bot) {
            v.clear();
            v.resize(w, i32::MAX);
        }
        for v in &mut self.c {
            v.clear();
            v.resize(w, bg);
        }
    }

    /// Une colonne : son fond, ses deux couches (premultipliees).
    #[inline]
    pub fn color(&mut self, x: usize, bg: u32, a: u32, b: u32) {
        let ca = over(bg, a);
        self.c[0][x] = bg;
        self.c[1][x] = ca;
        self.c[2][x] = over(bg, b);
        self.c[3][x] = over(ca, b);
    }

    /// Dessine les lignes `y0..y1`, les colonnes posees en `x0`.
    pub fn draw(&self, p: &mut Pixels, x0: i32, y0: i32, y1: i32) {
        let w = self.c[0].len();
        let ends = |t: &[i32], b: &[i32]| {
            let (mut lo, mut hi) = (i32::MAX, i32::MIN);
            for (&t, &b) in t.iter().zip(b) {
                if b > t {
                    lo = lo.min(t);
                    hi = hi.max(b);
                }
            }
            (lo, hi)
        };
        let ea = ends(&self.top[0], &self.bot[0]);
        let eb = ends(&self.top[1], &self.bot[1]);
        for y in y0..y1 {
            let Some((x, row)) = p.row(x0, x0 + w as i32, y) else {
                continue;
            };
            let r = (x - x0) as usize..(x - x0) as usize + row.len();
            let has = |e: (i32, i32)| y >= e.0 && y < e.1;
            match (has(ea), has(eb)) {
                (false, false) => row.copy_from_slice(&self.c[0][r]),
                (true, false) => self.one(row, r, y, 0),
                (false, true) => self.one(row, r, y, 1),
                (true, true) => self.two(row, r, y),
            }
        }
    }

    fn one(&self, row: &mut [u32], r: std::ops::Range<usize>, y: i32, k: usize) {
        let (t, b) = (&self.top[k][r.clone()], &self.bot[k][r.clone()]);
        let (c0, c1) = (&self.c[0][r.clone()], &self.c[1 + k][r]);
        for ((((d, &t), &b), &c0), &c1) in row.iter_mut().zip(t).zip(b).zip(c0).zip(c1) {
            let m = (((y >= t) & (y < b)) as u32).wrapping_neg();
            *d = (c0 & !m) | (c1 & m);
        }
    }

    fn two(&self, row: &mut [u32], r: std::ops::Range<usize>, y: i32) {
        let n = row.len();
        let (t0, b0) = (&self.top[0][r.clone()][..n], &self.bot[0][r.clone()][..n]);
        let (t1, b1) = (&self.top[1][r.clone()][..n], &self.bot[1][r.clone()][..n]);
        let (c0, c1) = (&self.c[0][r.clone()][..n], &self.c[1][r.clone()][..n]);
        let (c2, c3) = (&self.c[2][r.clone()][..n], &self.c[3][r][..n]);
        for i in 0..n {
            let a = (((y >= t0[i]) & (y < b0[i])) as u32).wrapping_neg();
            let b = (((y >= t1[i]) & (y < b1[i])) as u32).wrapping_neg();
            let lo = (c0[i] & !a) | (c1[i] & a);
            let hi = (c2[i] & !a) | (c3[i] & a);
            row[i] = (lo & !b) | (hi & b);
        }
    }
}

/// Une trace lumineuse : ce qu'on y ajoute s'efface d'image en image. Elle a
/// sa taille a elle, plus petite que ce qu'elle couvre quand c'est grand, et
/// ne touche que ses lignes vivantes.
#[derive(Debug, Default)]
pub(crate) struct Trace {
    pub w: i32,
    pub h: i32,
    px: Vec<u32>,
    /// Ce qui vit dans chaque ligne (debut, fin exclue) ; vide si egaux.
    span: Vec<(i32, i32)>,
    // L'agrandissement : la place de chaque colonne, deux lignes etirees.
    map: Vec<(u32, u32)>,
    map_of: (i32, i32),
    wide: [Vec<u32>; 2],
    /// Pour la trace qui se nourrit d'elle-meme.
    spare: Vec<u32>,
}

impl Trace {
    /// Change la taille ; l'image suit (au plus proche).
    pub fn resize(&mut self, w: i32, h: i32) {
        let (w, h) = (w.max(2), h.max(2));
        if (w, h) == (self.w, self.h) {
            return;
        }
        let mut px = vec![0u32; (w * h) as usize];
        let mut span = vec![(0, 0); h as usize];
        if self.w > 0 && self.h > 0 {
            for y in 0..h {
                let sy = y * self.h / h;
                let (a, b) = self.span[sy as usize];
                if a >= b {
                    continue;
                }
                for x in 0..w {
                    px[(y * w + x) as usize] = self.px[(sy * self.w + x * self.w / w) as usize];
                }
                span[y as usize] = (0, w);
            }
        }
        self.w = w;
        self.h = h;
        self.px = px;
        self.span = span;
    }

    pub fn clear(&mut self) {
        self.px.fill(0);
        self.span.fill((0, 0));
    }

    /// Plus rien n'y luit.
    pub fn dark(&self) -> bool {
        self.span.iter().all(|s| s.0 >= s.1)
    }

    /// Garde `k` / 256 de chaque pixel.
    pub fn fade(&mut self, k: u32) {
        let w = self.w as usize;
        for (row, s) in self.px.chunks_exact_mut(w).zip(&mut self.span) {
            if s.0 >= s.1 {
                continue;
            }
            let mut any = 0;
            for d in &mut row[s.0 as usize..s.1 as usize] {
                *d = scale(*d, k);
                any |= *d;
            }
            if any == 0 {
                *s = (0, 0);
            }
        }
    }

    #[inline]
    fn live(&mut self, y: i32, a: i32, b: i32) {
        let s = &mut self.span[y as usize];
        *s = if s.0 >= s.1 {
            (a, b)
        } else {
            (s.0.min(a), s.1.max(b))
        };
    }

    #[inline(always)]
    fn dot(&mut self, x: i32, y: i32, c: u32) {
        if x >= 0 && y >= 0 && x < self.w && y < self.h {
            let d = &mut self.px[(y * self.w + x) as usize];
            *d = add(*d, c);
            let s = &mut self.span[y as usize];
            if s.0 >= s.1 {
                *s = (x, x + 1);
            } else {
                s.0 = s.0.min(x);
                s.1 = s.1.max(x + 1);
            }
        }
    }

    /// Un chemin de lumiere : chaque pixel de longueur recoit `c` une fois,
    /// partage entre les deux pixels de part et d'autre.
    pub fn beam(&mut self, a: (f32, f32), b: (f32, f32), c: u32) {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let l = dx.abs().max(dy.abs());
        if !l.is_finite() || l <= 1e-3 {
            return;
        }
        let n = (l.ceil() as i32).min(self.w + self.h);
        let k = l / n as f32 * 256.0;
        let (sx, sy) = (dx / n as f32, dy / n as f32);
        let (mut x, mut y) = (a.0 + sx * 0.5, a.1 + sy * 0.5);
        let flat = dx.abs() >= dy.abs();
        for _ in 0..n {
            if flat {
                let v = y - 0.5;
                let j = v.floor();
                let f = (v - j) * k;
                let i = x.floor() as i32;
                self.dot(i, j as i32, scale(c, (k - f) as u32));
                self.dot(i, j as i32 + 1, scale(c, f as u32));
            } else {
                let v = x - 0.5;
                let i = v.floor();
                let f = (v - i) * k;
                let j = y.floor() as i32;
                self.dot(i as i32, j, scale(c, (k - f) as u32));
                self.dot(i as i32 + 1, j, scale(c, f as u32));
            }
            x += sx;
            y += sy;
        }
    }

    /// Un petit carre de cote `d`, centre en (x, y).
    pub fn square(&mut self, x: f32, y: f32, d: f32, c: u32) {
        let (x0, x1) = (x - d * 0.5, x + d * 0.5);
        let (y0, y1) = (y - d * 0.5, y + d * 0.5);
        if !(x1 > 0.0 && y1 > 0.0 && x0 < self.w as f32 && y0 < self.h as f32) {
            return;
        }
        for j in y0.floor() as i32..y1.ceil() as i32 {
            let cy = y1.min(j as f32 + 1.0) - y0.max(j as f32);
            for i in x0.floor() as i32..x1.ceil() as i32 {
                let cx = x1.min(i as f32 + 1.0) - x0.max(i as f32);
                self.dot(i, j, scale(c, k256(cx * cy)));
            }
        }
    }

    /// Un disque plein, aux bords doux.
    pub fn disc(&mut self, cx: f32, cy: f32, r: f32, c: u32) {
        let e = r + 0.5;
        let y0 = ((cy - e).floor() as i32).max(0);
        let y1 = ((cy + e).ceil() as i32).min(self.h);
        for y in y0..y1 {
            let dy = y as f32 + 0.5 - cy;
            let hw = (e * e - dy * dy).max(0.0).sqrt();
            let x0 = ((cx - hw).floor() as i32).max(0);
            let x1 = ((cx + hw).ceil() as i32).min(self.w);
            if x0 >= x1 {
                continue;
            }
            let inner = (r - 0.5).max(0.0);
            let hi = (inner * inner - dy * dy).max(0.0).sqrt();
            let at = (y * self.w) as usize;
            let row = &mut self.px[at + x0 as usize..at + x1 as usize];
            disc_row(row, x0, cx, dy, r, hi, c);
            self.live(y, x0, x1);
        }
    }

    /// Un trait aux bouts ronds, epais de `w`.
    pub fn stroke(&mut self, a: (f32, f32), b: (f32, f32), w: f32, c: u32) {
        let r = w * 0.5;
        let e = r.max(0.5) + 0.5;
        let v = (b.0 - a.0, b.1 - a.1);
        let l2 = v.0 * v.0 + v.1 * v.1;
        let inv = if l2 > 1e-9 { 1.0 / l2 } else { 0.0 };
        let x0 = ((a.0.min(b.0) - e).floor() as i32).max(0);
        let x1 = ((a.0.max(b.0) + e).ceil() as i32).min(self.w);
        let y0 = ((a.1.min(b.1) - e).floor() as i32).max(0);
        let y1 = ((a.1.max(b.1) + e).ceil() as i32).min(self.h);
        if x0 >= x1 {
            return;
        }
        for y in y0..y1 {
            let at = (y * self.w) as usize;
            let row = &mut self.px[at + x0 as usize..at + x1 as usize];
            for (i, d) in row.iter_mut().enumerate() {
                let q = dist2((x0 + i as i32) as f32 + 0.5, y as f32 + 0.5, a, v, inv);
                if q < e * e {
                    *d = add(*d, scale(c, k256(cover(r, q.sqrt()))));
                }
            }
            self.live(y, x0, x1);
        }
    }

    /// L'image d'avant, agrandie de `zoom` et tournee de `turn` autour du
    /// centre, gardee a `keep` (0..1) : ce qui fait fleurir. `dim` : un de
    /// moins partout, pour que rien ne reste colle.
    pub fn bloom(&mut self, zoom: f32, turn: f32, keep: f32, dim: bool) {
        let (w, h) = (self.w, self.h);
        let n = (w * h) as usize;
        self.spare.resize(n, 0);
        let one = 65536.0;
        let (s, c) = (turn.sin() / zoom, turn.cos() / zoom);
        let (cx, cy) = (w as f32 * 0.5, h as f32 * 0.5);
        let k = (keep.clamp(0.0, 1.0) * 256.0).round() as u32;
        // Les lignes d'avant qui luisent encore, en gros : hors d'elles, noir.
        let (mut top, mut end) = (h, 0);
        let (mut left, mut right) = (w, 0);
        for (y, s) in self.span.iter().enumerate() {
            if s.0 < s.1 {
                top = top.min(y as i32);
                end = y as i32 + 1;
                left = left.min(s.0);
                right = right.max(s.1);
            }
        }
        let (dux, dvx) = ((c * one) as i32, (-s * one) as i32);
        for y in 0..h {
            let row = &mut self.spare[(y * w) as usize..((y + 1) * w) as usize];
            row.fill(0);
            self.span[y as usize] = (0, 0);
            if top >= end {
                continue;
            }
            // Le point d'avant sous le centre du pixel.
            let (px, py) = (0.5 - cx, y as f32 + 0.5 - cy);
            let u0 = c * px + s * py + cx - 0.5;
            let v0 = -s * px + c * py + cy - 0.5;
            // Les colonnes dont le point tombe dans ce qui luit.
            let cut = |p0: f32, d: f32, lo: f32, hi: f32| -> (f32, f32) {
                if d.abs() < 1e-7 {
                    return if p0 >= lo && p0 <= hi {
                        (0.0, w as f32)
                    } else {
                        (0.0, 0.0)
                    };
                }
                let (a, b) = ((lo - p0) / d, (hi - p0) / d);
                (a.min(b), a.max(b))
            };
            let a = cut(u0, c, left as f32 - 1.0, right as f32);
            let b = cut(v0, -s, top as f32 - 1.0, end as f32);
            let x0 = (a.0.max(b.0).floor().max(0.0)) as i32;
            let x1 = (a.1.min(b.1).ceil().min(w as f32 - 1.0)) as i32 + 1;
            if x0 >= x1 {
                continue;
            }
            let (mut u, mut v) = (
                (u0 * one) as i32 + dux.wrapping_mul(x0),
                (v0 * one) as i32 + dvx.wrapping_mul(x0),
            );
            let mut any = 0;
            for d in &mut row[x0 as usize..x1 as usize] {
                let (iu, iv) = (u >> 16, v >> 16);
                if iu >= 0 && iv >= 0 && iu + 1 < w && iv + 1 < h {
                    let at = (iv * w + iu) as usize;
                    let p = &self.px[at..at + 2];
                    let q = &self.px[at + w as usize..at + w as usize + 2];
                    if p[0] | p[1] | q[0] | q[1] != 0 {
                        let (fu, fv) = ((u as u32 >> 8) & 255, (v as u32 >> 8) & 255);
                        *d = four([p[0], p[1], q[0], q[1]], fu, fv, k);
                        if dim {
                            *d = less(*d);
                        }
                        any |= *d;
                    }
                }
                u = u.wrapping_add(dux);
                v = v.wrapping_add(dvx);
            }
            if any != 0 {
                self.span[y as usize] = (x0, x1);
            }
        }
        std::mem::swap(&mut self.px, &mut self.spare);
    }

    /// Ajoute la trace a ce qui est deja dans `r`.
    pub fn draw(&mut self, p: &mut Pixels, r: IRect) {
        if r.is_empty() || self.w <= 0 {
            return;
        }
        if (r.w, r.h) == (self.w, self.h) {
            for y in 0..self.h {
                let (a, b) = self.span[y as usize];
                if a < b {
                    let at = (y * self.w) as usize;
                    if let Some((x, row)) = p.row(r.x + a, r.x + b, r.y + y) {
                        let i = at + (x - r.x) as usize;
                        lay(row, &self.px[i..i + row.len()]);
                    }
                }
            }
            return;
        }
        self.draw_wide(p, r, None);
    }

    /// La trace sur un fond uni : `r` entier s'ecrit, sans se relire.
    pub fn draw_on(&mut self, p: &mut Pixels, r: IRect, bg: Color) {
        if r.is_empty() || self.w <= 0 || (r.w, r.h) == (self.w, self.h) {
            fill(p, r, solid(bg));
            return self.draw(p, r);
        }
        self.draw_wide(p, r, Some(solid(bg)));
    }

    /// Agrandie : chaque ligne de la trace s'etire une fois, deux lignes
    /// etirees se fondent ensuite pour chaque ligne d'ecran.
    fn draw_wide(&mut self, p: &mut Pixels, r: IRect, bg: Option<u32>) {
        let (w, h) = (self.w, self.h);
        if self.map_of != (w, r.w) {
            self.map_of = (w, r.w);
            self.map.clear();
            let k = w as f32 / r.w as f32;
            self.map.extend((0..r.w).map(|x| {
                let u = ((x as f32 + 0.5) * k - 0.5).clamp(0.0, w as f32 - 1.0);
                let i = (u as i32).min((w - 2).max(0));
                (i as u32, ((u - i as f32) * 256.0) as u32)
            }));
            for v in &mut self.wide {
                v.clear();
                v.resize(r.w as usize, 0);
            }
        }
        let bd = p.bounds();
        let k = h as f32 / r.h as f32;
        // Quelle ligne de la trace chaque ligne etiree tient.
        let mut held = [-1i32; 2];
        for y in r.y.max(bd.y)..r.bottom().min(bd.bottom()) {
            let v = (((y - r.y) as f32 + 0.5) * k - 0.5).clamp(0.0, h as f32 - 1.0);
            let j = (v as i32).min((h - 2).max(0));
            let f = ((v - j as f32) * 256.0) as u32;
            let (sa, sb) = (
                self.span[j as usize],
                self.span[(j + 1).min(h - 1) as usize],
            );
            let (a, b) = match (sa.0 < sa.1, sb.0 < sb.1) {
                (false, false) => {
                    if let (Some(c), Some((_, row))) = (bg, p.row(r.x, r.right(), y)) {
                        row.fill(c);
                    }
                    continue;
                }
                (true, false) => sa,
                (false, true) => sb,
                (true, true) => (sa.0.min(sb.0), sa.1.max(sb.1)),
            };
            for j in [j, (j + 1).min(h - 1)] {
                let slot = (j & 1) as usize;
                if held[slot] != j {
                    held[slot] = j;
                    self.stretch(j, slot, r.w);
                }
            }
            // La plage vivante, a l'ecran ; sur un fond uni, toute la ligne.
            let (xa, xb) = match bg {
                Some(_) => (0, r.w),
                None => self.reach(a, b, r.w),
            };
            let Some((x, row)) = p.row(r.x + xa, r.x + xb, y) else {
                continue;
            };
            let i = (x - r.x) as usize;
            let (s0, s1) = ((j & 1) as usize, ((j + 1).min(h - 1) & 1) as usize);
            let n = row.len();
            let (a, b) = (&self.wide[s0][i..i + n], &self.wide[s1][i..i + n]);
            lay_two(row, a, b, f, bg);
        }
    }

    fn stretch(&mut self, j: i32, slot: usize, rw: i32) {
        let w = self.w as usize;
        let (a, b) = self.span[j as usize];
        self.wide[slot].fill(0);
        if a >= b {
            return;
        }
        let row = &self.px[j as usize * w..(j as usize + 1) * w];
        let (xa, xb) = self.reach(a, b, rw);
        let (xa, xb) = (xa as usize, xb as usize);
        widen(&mut self.wide[slot][xa..xb], &self.map[xa..xb], row);
    }

    /// Les colonnes d'ecran (de `rw`) que touchent les colonnes `a..b`.
    fn reach(&self, a: i32, b: i32, rw: i32) -> (i32, i32) {
        let z = rw as f32 / self.w as f32;
        let xa = ((a - 1) as f32 * z).floor() as i32;
        let xb = ((b + 1) as f32 * z).ceil() as i32;
        (xa.max(0), xb.min(rw))
    }

    /// Pose la lumiere d'une trace blanche sur `r`, de la couleur `c` : une
    /// petite vue, etiree au plus proche voisin fondu (quelques milliers de
    /// pixels), sans rien garder.
    pub fn tint(&self, p: &mut Pixels, r: IRect, c: Color) {
        if r.is_empty() || self.w < 2 || self.h < 2 {
            return;
        }
        let ink = solid(c) & 0x00FF_FFFF;
        let (kx, ky) = (self.w as f32 / r.w as f32, self.h as f32 / r.h as f32);
        for y in r.y..r.bottom() {
            let v = (((y - r.y) as f32 + 0.5) * ky - 0.5).clamp(0.0, self.h as f32 - 1.001);
            let j = v as usize;
            let (sa, sb) = (self.span[j], self.span[j + 1]);
            if sa.0 >= sa.1 && sb.0 >= sb.1 {
                continue;
            }
            let fv = ((v - j as f32) * 256.0) as u32;
            let Some((x0, row)) = p.row(r.x, r.right(), y) else {
                continue;
            };
            let at = j * self.w as usize;
            for (i, d) in row.iter_mut().enumerate() {
                let x = (x0 - r.x) as f32 + i as f32 + 0.5;
                let u = (x * kx - 0.5).clamp(0.0, self.w as f32 - 1.001);
                let k = u as usize;
                let fu = ((u - k as f32) * 256.0) as u32;
                let q = |i: usize| self.px[i] & 255;
                let a = q(at + k) * (256 - fu) + q(at + k + 1) * fu;
                let w = self.w as usize;
                let b = q(at + w + k) * (256 - fu) + q(at + w + k + 1) * fu;
                let l = (a * (256 - fv) + b * fv) >> 16;
                if l > 0 {
                    *d = add(*d, scale(ink, l + (l >> 7)));
                }
            }
        }
    }

    /// La trace entiere, chaque pixel (les essais).
    #[cfg(test)]
    pub fn pixels(&self) -> &[u32] {
        &self.px
    }
}

/// Un de moins dans chaque voie qui n'est pas a zero.
#[inline(always)]
fn less(v: u32) -> u32 {
    let nz = (((v & 0x7F7F_7F7F) + 0x7F7F_7F7F) | v) & 0x8080_8080;
    v - (nz >> 7)
}

/// Quatre voisins ponderes, fois `k` / 256, au plus proche. Les poids font
/// exactement `k` : sinon chaque image perdrait un peu de sa lumiere.
#[inline(always)]
fn four(p: [u32; 4], fu: u32, fv: u32, k: u32) -> u32 {
    let (iu, iv) = (256 - fu, 256 - fv);
    let (a, b, c) = (
        (iu * iv * k) >> 16,
        (fu * iv * k) >> 16,
        (iu * fv * k) >> 16,
    );
    let ws = [a, b, c, k - a - b - c];
    let (mut rb, mut ag) = (0x0080_0080u32, 0x0080_0080u32);
    for (p, w) in p.iter().zip(ws) {
        rb += (p & M) * w;
        ag += ((p >> 8) & M) * w;
    }
    ((rb >> 8) & M) | (ag & !M)
}

fn lay(row: &mut [u32], s: &[u32]) {
    for (d, &s) in row.iter_mut().zip(s) {
        *d = add(*d, s);
    }
}

/// `a` vers `b` de `f` / 256, ajoute a la ligne (ou pose sur le fond `bg`).
fn lay_two(row: &mut [u32], a: &[u32], b: &[u32], f: u32, bg: Option<u32>) {
    let w = [f as u16; 32];
    let bed = bg.map(|c| bytes(&[c; 8]));
    let mut it = row.chunks_exact_mut(8);
    for ((d, p), q) in (&mut it).zip(a.chunks_exact(8)).zip(b.chunks_exact(8)) {
        let m = mix8(&bytes(p), &bytes(q), &w);
        let under = match &bed {
            Some(c) => *c,
            None => bytes(d),
        };
        words(d, &plus8(&under, &m));
    }
    let n = a.len() / 8 * 8;
    for ((d, &p), &q) in it.into_remainder().iter_mut().zip(&a[n..]).zip(&b[n..]) {
        *d = add(bg.unwrap_or(*d), mix(p, q, f));
    }
}

/// Etire une ligne : `map` dit, pour chaque colonne, ses deux voisins (le
/// premier, le suivant) et le poids du second.
fn widen(out: &mut [u32], map: &[(u32, u32)], row: &[u32]) {
    let mut it = out.chunks_exact_mut(8);
    let mut ms = map.chunks_exact(8);
    for (o, m) in (&mut it).zip(&mut ms) {
        let (mut x, mut y, mut w) = ([0u8; 32], [0u8; 32], [0u16; 32]);
        for (i, m) in m.iter().enumerate() {
            let s = &row[m.0 as usize..m.0 as usize + 2];
            x[i * 4..i * 4 + 4].copy_from_slice(&s[0].to_ne_bytes());
            y[i * 4..i * 4 + 4].copy_from_slice(&s[1].to_ne_bytes());
            w[i * 4..i * 4 + 4].copy_from_slice(&[m.1 as u16; 4]);
        }
        words(o, &mix8(&x, &y, &w));
    }
    for (o, m) in it.into_remainder().iter_mut().zip(ms.remainder()) {
        let s = &row[m.0 as usize..m.0 as usize + 2];
        *o = mix(s[0], s[1], m.1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cp_gfx::{Canvas, Scratch, Surface, rgb};

    #[test]
    fn pixels_add_and_scale_channel_by_channel() {
        let mut seed = 3u32;
        let mut next = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            seed ^ (seed >> 13)
        };
        for _ in 0..20_000 {
            let (a, b, k) = (next(), next(), next() % 257);
            for sh in [0, 8, 16, 24] {
                let ch = |p: u32| (p >> sh) & 255;
                assert_eq!(ch(add(a, b)), (ch(a) + ch(b)).min(255));
                assert_eq!(ch(scale(a, k)), (ch(a) * k) >> 8);
                let m = (ch(a) * (256 - k) + ch(b) * k + 128) >> 8;
                assert_eq!(ch(mix(a, b, k)), m);
            }
        }
        let bg = 0xFF24_2424;
        assert_eq!(over(bg, 0), bg);
        assert_eq!(over(bg, 0xFF10_2030), 0xFF10_2030);
    }

    fn board(w: i32, h: i32, f: impl FnOnce(&mut Pixels)) -> Surface {
        let mut s = Surface::new(w, h);
        let mut k = Scratch::default();
        let mut cv = Canvas::new(&mut s, &mut k);
        cv.clear(rgb(0, 0, 0));
        f(&mut cv.pixels());
        s
    }

    fn sum(s: &Surface) -> f32 {
        s.px.iter().map(|p| (p & 255) as f32 / 255.0).sum()
    }

    #[test]
    fn a_curve_is_a_line_of_its_width() {
        // Plate, puis penchee : l'aire est la longueur fois l'epaisseur.
        for (y, len) in [
            ([20.0, 20.0, 20.0], 80.0),
            ([10.0, 30.0, 10.0], 80.0 * 1.118),
        ] {
            for w in [1.0f32, 1.6, 3.0] {
                let s = board(100, 40, |p| {
                    let c = Curve {
                        y: &y,
                        x0: 10.0,
                        dx: 40.0,
                    };
                    c.stroke(p, 0, 100, w, rgb(255, 255, 255), 1.0, None);
                });
                let got = sum(&s);
                let want = len * w;
                assert!(
                    (got - want).abs() < want * 0.05 + 4.0,
                    "{y:?} {w} : {got} / {want}"
                );
            }
        }
    }

    #[test]
    fn a_curve_and_a_line_agree() {
        let c = rgb(255, 255, 255);
        let a = board(60, 60, |p| line(p, (8.0, 50.0), (48.0, 12.0), 2.0, c, 1.0));
        let b = board(60, 60, |p| {
            let k = Curve {
                y: &[50.0, 31.0, 12.0],
                x0: 8.0,
                dx: 20.0,
            };
            k.stroke(p, 0, 60, 2.0, c, 1.0, None);
        });
        for (i, (a, b)) in a.px.iter().zip(&b.px).enumerate() {
            let d = (a & 255) as i32 - (b & 255) as i32;
            assert!(d.abs() <= 1, "{} {} : {d}", i % 60, i / 60);
        }
    }

    #[test]
    fn a_glow_has_the_area_of_its_disc() {
        for r in [1.0f32, 4.0, 20.0] {
            let s = board(64, 64, |p| {
                glow(p, 31.3, 30.8, r, light(rgb(200, 200, 200), 1.0))
            });
            let want = std::f32::consts::PI * r * r * 200.0 / 255.0;
            assert!(
                (sum(&s) - want).abs() < want * 0.06 + 0.3,
                "{r} : {}",
                sum(&s)
            );
        }
    }

    #[test]
    fn a_trace_dies_and_says_so() {
        let mut t = Trace::default();
        t.resize(80, 60);
        assert!(t.dark());
        t.disc(40.0, 30.0, 8.0, light(rgb(255, 255, 255), 0.5));
        t.beam((2.0, 2.0), (70.0, 50.0), light(rgb(255, 0, 0), 0.5));
        t.square(-3.0, 900.0, 2.0, 0xFFFF_FFFF);
        t.beam((-500.0, 3.0), (f32::NAN, 3.0), 0xFFFF_FFFF);
        assert!(!t.dark());
        for _ in 0..80 {
            t.fade(218);
        }
        assert!(t.dark());
        assert!(t.pixels().iter().all(|&p| p == 0));
    }

    #[test]
    fn a_bloom_grows_from_the_centre_and_goes_out() {
        let mut t = Trace::default();
        t.resize(120, 90);
        let c = light(rgb(255, 255, 255), 1.0);
        t.stroke((80.0, 45.0), (80.0, 45.0), 6.0, c);
        let far = |t: &Trace| {
            let (mut m, mut n) = (0.0f32, 0.0f32);
            for y in 0..90 {
                for x in 0..120 {
                    let v = (t.pixels()[y * 120 + x] & 255) as f32;
                    m += v * (x as f32 + 0.5 - 60.0).hypot(y as f32 + 0.5 - 45.0);
                    n += v;
                }
            }
            (m / n.max(1.0), n)
        };
        let (d0, _) = far(&t);
        for _ in 0..10 {
            t.bloom(1.02, 0.0, 0.98, true);
        }
        let (d1, n1) = far(&t);
        assert!((d1 / d0 - 1.02f32.powi(10)).abs() < 0.03, "{d0} {d1}");
        assert!(n1 > 0.0);
        for _ in 0..600 {
            t.bloom(1.02, 0.01, 0.98, true);
        }
        assert!(t.dark());
    }

    /// Agrandie, une trace garde sa forme et ses bords ; a sa taille, elle se
    /// pose telle quelle.
    #[test]
    fn a_wide_trace_is_the_same_picture() {
        let mut t = Trace::default();
        t.resize(40, 30);
        t.disc(20.0, 15.0, 6.0, light(rgb(200, 200, 200), 1.0));
        let area = |z: i32, t: &mut Trace| {
            let s = board(40 * z, 30 * z, |p| {
                t.draw(p, IRect::new(0, 0, 40 * z, 30 * z));
            });
            sum(&s) / (z * z) as f32
        };
        let one = area(1, &mut t);
        for z in [2, 3, 4] {
            let k = area(z, &mut t);
            assert!((k - one).abs() < one * 0.02, "{z} : {k} / {one}");
        }
    }
}
