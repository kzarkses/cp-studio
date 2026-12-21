//! L'AMPLI EN FORME (CP Source, 21 decembre) : l'enveloppe d'ampli de CP
//! Source est une forme SUSTAIN qui court dans chaque voix, sur le meme
//! coureur que les modulateurs ([`crate::Core`]).
//!
//! « L'enveloppe AMP de Source devrait utiliser Shape, avec des raccourcis
//! pour l'attaque et le reste, mais au fond le meme moteur, parce que
//! j'aimerais faire une enveloppe plus precise. » (Cedric)
//!
//! # La forme generee ([`generate`], [`free`])
//!
//! Par defaut, la forme vient des reglages DAHDSR de CP Source ([`Times`],
//! en secondes), a la loi exacte de l'ampli : le retard en marche, l'attaque
//! lineaire, le maintien plat, la chute et le relachement en courbes
//! k = -ln(1e5) sur `ln(1e5) / 4` fois leur temps (`e^(-4 s / t)` a 1e-5
//! pres, l'extinction sous 1e-5 comprise), le point SUSTAIN au bout de la
//! chute (au moins [`SUS_FLOOR`]). C'est aussi la loi des formes qui suivent
//! l'ampli (l'ENV 1 d'avant) et des enveloppes migrees
//! (`cp_fxc::migrate::env_shape`).
//!
//! # Les sections d'une enveloppe dessinee ([`sections`])
//!
//! Une forme d'ampli se lit en cinq sections, des rangs de points :
//! - RETARD : le premier segment, s'il est une marche (sinon vide) ;
//! - ATTAQUE : de la fin du retard au SOMMET (le point le plus haut jusqu'au
//!   point SUSTAIN, le premier s'ils sont plusieurs) ;
//! - MAINTIEN : le segment plat et droit (une droite ou une marche) qui
//!   suit le sommet, s'il y en a un ;
//! - CHUTE : de la fin du maintien au point SUSTAIN ;
//! - RELACHEMENT : du point SUSTAIN au dernier point.
//!
//! Une forme ONE-SHOT n'a pas de point SUSTAIN : son dernier point en tient
//! lieu (pas de relachement).
//!
//! # Les raccourcis ([`apply`])
//!
//! Une forme dessinee garde ses points ; les reglages DLY, A, H, D, S, R de
//! CP Source en sont des RACCOURCIS :
//! - A donne sa duree a l'attaque, D a la chute (`D x ln(1e5) / 4`, la loi
//!   de la forme generee), R au relachement (`R x ln(1e5) / 4`) : les points
//!   d'une section gardent leurs places relatives (un dessin a deux bosses
//!   dans l'attaque les garde, plus vite ou plus lentement) ;
//! - DLY et H donnent leur duree au retard et au maintien ; une duree sans
//!   section l'INSERE (une marche au debut, un plat apres le sommet), une
//!   duree nulle la RETIRE ;
//! - S pose la hauteur du point SUSTAIN (au moins [`SUS_FLOOR`]) et met a
//!   l'echelle les points qui l'entourent : ceux de la chute entre le sommet
//!   et lui, ceux du relachement entre lui et la fin (leurs ecarts gardent
//!   leurs proportions).
//!
//! Une section vide (une attaque qui part du sommet, pas de chute) ne prend
//! pas de temps : son raccourci n'agit pas. [`read`] rend les reglages
//! qu'une forme dessinee porte : `apply(f, read(f))` la rend telle quelle,
//! et `apply(generate(a), b)` est `generate(b)` (les deux sont testes).
//!
//! [`remap`] garde la place d'une voix quand les temps changent : la meme
//! part de la meme section (l'attaque a moitie faite le reste).

use crate::model::{MAX_POINTS, MS_MIN, Mode, Point, Seg, Shape};

/// La constante des courbes de la chute et du relachement : `ln(1e5)`. Une
/// courbe k = -K sur `K / 4` fois le temps t fait `e^(-4 s / t)` a 1e-5
/// pres.
pub fn k() -> f64 {
    (1e5f64).ln()
}

/// Le palier le plus bas d'une forme d'enveloppe : un palier nul rendrait
/// lineaire le relacher depuis la chute (le coureur decale au lieu de mettre
/// a l'echelle quand le palier vaut la fin) ; 1e-6 garde l'exponentielle.
pub const SUS_FLOOR: f64 = 1e-6;

/// Les reglages d'une enveloppe : les temps en secondes, le palier 0..1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Times {
    pub dly: f64,
    pub atk: f64,
    pub hld: f64,
    pub dec: f64,
    pub sus: f64,
    pub rel: f64,
}

impl Times {
    /// La duree de chaque section, en secondes : retard, attaque, maintien,
    /// chute (`dec x K / 4`), relachement (`rel x K / 4`).
    pub fn spans(&self) -> [f64; 5] {
        let k = k();
        [
            self.dly,
            self.atk,
            self.hld,
            self.dec * k / 4.0,
            self.rel * k / 4.0,
        ]
    }
}

/// LA FORME GENEREE des reglages `t`, sur une course de `span` (la meme
/// unite que les temps ; aucune : leur somme). Mode SUSTAIN, unipolaire,
/// sans hasard ni lissage ; la duree et la synchro restent celles d'une
/// forme neuve (a poser : [`free`]). Sans allocation (CP Source la refait
/// dans son fil audio quand un reglage change).
pub fn generate(t: &Times, span: Option<f64>) -> Shape {
    let k = k();
    let (dl, at, hd, dc, rl) = (t.dly, t.atk, t.hld, t.dec, t.rel);
    let dc2 = dc * k / 4.0;
    let rl2 = rl * k / 4.0;
    let total = dl + at + hd + dc2 + rl2;
    let span = span.unwrap_or(total);
    let x = |v: f64| (v / span).clamp(0.0, 1.0);
    let sus = t.sus.clamp(0.0, 1.0).max(SUS_FLOOR);
    let mut pts = [Point::line(0.0, 0.0); 8];
    let mut n = 0;
    let mut push = |p: Point| {
        pts[n] = p;
        n += 1;
    };
    if dl > 0.0 {
        push(Point::step(0.0, 0.0));
        push(Point::line(x(dl), 0.0));
    } else {
        push(Point::line(0.0, 0.0));
    }
    let xa = x(dl + at);
    if hd > 0.0 {
        push(Point::line(xa, 1.0));
        push(Point::curve(x(dl + at + hd), 1.0, -k));
    } else {
        push(Point::curve(xa, 1.0, -k));
    }
    let xd = x(dl + at + hd + dc2);
    let sus_i = if dl > 0.0 { 1 } else { 0 } + if hd > 0.0 { 3 } else { 2 };
    push(Point::curve(xd, sus, -k));
    let xr = x(total);
    if xr < 1.0 - 1e-12 {
        push(Point::line(xr, 0.0));
    }
    push(Point::line(1.0, 0.0));
    let mut s = Shape::from_points(&pts[..n]);
    s.mode = Mode::Sustain;
    s.sus = sus_i;
    s.bipolar = false;
    s.amount = 1.0;
    s.smooth = 0.0;
    s.random = 0.0;
    s.phase = 0.0;
    s
}

/// La forme generee, libre : sa duree est la somme des sections (en
/// millisecondes), sans synchro. C'est l'ampli par defaut de CP Source.
pub fn free(t: &Times) -> Shape {
    let mut s = generate(t, None);
    let total: f64 = t.spans().iter().sum();
    s.sync = None;
    s.ms = (total * 1000.0).max(MS_MIN);
    s.validate();
    s
}

/// Les cinq sections d'une forme d'ampli, en rangs de points : chacune
/// (premier, dernier) ; une section vide a ses deux rangs egaux.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sections {
    pub delay: (usize, usize),
    pub attack: (usize, usize),
    pub hold: (usize, usize),
    pub decay: (usize, usize),
    pub release: (usize, usize),
}

impl Sections {
    /// Les sections dans l'ordre.
    pub fn all(&self) -> [(usize, usize); 5] {
        [self.delay, self.attack, self.hold, self.decay, self.release]
    }

    /// Le rang du point SUSTAIN (la fin de la chute).
    pub fn sus(&self) -> usize {
        self.decay.1
    }

    /// Le rang du sommet.
    pub fn peak(&self) -> usize {
        self.attack.1
    }
}

/// Le rang du point qui tient lieu de SUSTAIN : le sien en SUSTAIN, le
/// dernier sinon.
fn sus_index(sh: &Shape) -> usize {
    let n = sh.len();
    if sh.mode == Mode::Sustain {
        sh.sus.min(n - 1)
    } else {
        n - 1
    }
}

/// Les sections d'une forme d'ampli (voir le module).
pub fn sections(sh: &Shape) -> Sections {
    let pts = sh.points();
    let n = pts.len();
    let s = sus_index(sh);
    let d1 = if n > 2 && s >= 1 && pts[0].seg == Seg::Step {
        1
    } else {
        0
    };
    let mut pk = d1;
    for j in d1..=s {
        if pts[j].y > pts[pk].y {
            pk = j;
        }
    }
    // Le maintien : un plat DROIT (une droite ou une marche) ; une courbe
    // plate est une chute vers un palier au sommet.
    let straight = matches!(pts[pk].seg, Seg::Step) || pts[pk].seg == Seg::LINE;
    let flat = pk < s && straight && (pts[pk + 1].y - pts[pk].y).abs() < 1e-12;
    let h1 = if flat { pk + 1 } else { pk };
    Sections {
        delay: (0, d1),
        attack: (d1, pk),
        hold: (pk, h1),
        decay: (h1, s),
        release: (s, n - 1),
    }
}

/// LES REGLAGES qu'une forme d'ampli porte : la duree de chaque section (en
/// secondes : la chute et le relachement divises par `K / 4`), la hauteur
/// du point SUSTAIN. `apply(f, read(f))` rend `f`.
pub fn read(sh: &Shape) -> Times {
    let sec = sections(sh);
    let pts = sh.points();
    let secs = sh.ms / 1000.0;
    let len = |(a, b): (usize, usize)| (pts[b].x - pts[a].x) * secs;
    let q = 4.0 / k();
    Times {
        dly: len(sec.delay),
        atk: len(sec.attack),
        hld: len(sec.hold),
        dec: len(sec.decay) * q,
        sus: pts[sec.sus()].y,
        rel: len(sec.release) * q,
    }
}

/// Une forme de travail : des points qu'on insere et qu'on retire.
struct Work {
    pts: [Point; MAX_POINTS],
    n: usize,
    sus: usize,
}

impl Work {
    fn of(sh: &Shape) -> Work {
        let mut pts = [Point::line(0.0, 0.0); MAX_POINTS];
        pts[..sh.len()].copy_from_slice(sh.points());
        Work {
            pts,
            n: sh.len(),
            sus: sh.sus.min(sh.len() - 1),
        }
    }

    fn insert(&mut self, at: usize, p: Point) -> bool {
        if self.n >= MAX_POINTS {
            return false;
        }
        self.pts.copy_within(at..self.n, at + 1);
        self.pts[at] = p;
        self.n += 1;
        if self.sus >= at {
            self.sus += 1;
        }
        true
    }

    fn remove(&mut self, at: usize) {
        if self.n <= 2 {
            return;
        }
        self.pts.copy_within(at + 1..self.n, at);
        self.n -= 1;
        if self.sus > at {
            self.sus -= 1;
        }
    }

    fn shape(&self, from: &Shape) -> Shape {
        let mut s = from.clone();
        s.set_points(&self.pts[..self.n]);
        s.sus = self.sus;
        s
    }
}

/// LES RACCOURCIS : la forme dessinee `drawn` avec les reglages `t` (voir le
/// module). Rend une forme libre (en millisecondes), du meme mode. Sans
/// allocation.
pub fn apply(drawn: &Shape, t: &Times) -> Shape {
    let mut w = Work::of(drawn);
    let sustain = drawn.mode == Mode::Sustain;
    // 1. Le retard et le maintien : inseres ou retires.
    let sec = sections(&w.shape(drawn));
    let has_d = sec.delay.1 > sec.delay.0;
    if t.dly > 0.0 && !has_d {
        let p0 = w.pts[0];
        w.insert(0, Point::step(0.0, p0.y));
    } else if t.dly <= 0.0 && has_d {
        w.remove(0);
        w.pts[0].x = 0.0;
    }
    let sec = sections(&w.shape(drawn));
    let has_h = sec.hold.1 > sec.hold.0;
    let pk = sec.peak();
    if t.hld > 0.0 && !has_h && pk < sec.sus() {
        // Le sommet se dedouble : le premier part a plat, le second garde le
        // segment de la chute.
        let p = w.pts[pk];
        if w.insert(pk + 1, p) {
            w.pts[pk].seg = Seg::LINE;
        }
    } else if t.hld <= 0.0 && has_h {
        let x = w.pts[pk].x;
        w.remove(pk);
        w.pts[pk].x = x;
    }
    // 2. Le palier : le point SUSTAIN a sa hauteur, ses voisins a l'echelle.
    let sh = w.shape(drawn);
    let sec = sections(&sh);
    if sustain {
        let s = sec.sus();
        let pk = sec.peak();
        let last = w.n - 1;
        let new = t.sus.clamp(0.0, 1.0).max(SUS_FLOOR);
        let ys = w.pts[s].y;
        let ypk = w.pts[pk].y;
        let ye = w.pts[last].y;
        if s > pk && (ys - ypk).abs() > 1e-12 {
            for p in &mut w.pts[(sec.decay.0 + 1).min(s)..s] {
                p.y = (ypk + (p.y - ypk) * (new - ypk) / (ys - ypk)).clamp(0.0, 1.0);
            }
        }
        if last > s && (ys - ye).abs() > 1e-12 {
            for p in &mut w.pts[s + 1..last] {
                p.y = (ye + (p.y - ye) * (new - ye) / (ys - ye)).clamp(0.0, 1.0);
            }
        }
        w.pts[s].y = new;
    }
    // 3. Les temps : chaque section prend sa duree, ses points gardent leurs
    //    places relatives.
    let sec = sections(&w.shape(drawn));
    let spans = t.spans();
    let mut total = 0.0;
    for (q, &(a, b)) in sec.all().iter().enumerate() {
        if b > a {
            total += spans[q].max(0.0);
        }
    }
    let total = total.max(MS_MIN / 1000.0);
    let old: [f64; MAX_POINTS] = std::array::from_fn(|j| w.pts[j].x);
    let mut cum = 0.0;
    for (q, &(a, b)) in sec.all().iter().enumerate() {
        if b <= a {
            continue;
        }
        let span = spans[q].max(0.0);
        let (x0, x1) = (old[a], old[b]);
        for j in a..=b {
            let f = if x1 - x0 > 1e-12 {
                (old[j] - x0) / (x1 - x0)
            } else {
                (j - a) as f64 / (b - a) as f64
            };
            w.pts[j].x = ((cum + f * span) / total).clamp(0.0, 1.0);
        }
        cum += span;
    }
    w.pts[0].x = 0.0;
    w.pts[w.n - 1].x = 1.0;
    let mut s = w.shape(drawn);
    s.sync = None;
    s.ms = total * 1000.0;
    s.validate();
    s
}

/// LA PLACE D'UNE VOIX quand sa forme d'ampli change (un temps tourne
/// pendant qu'une note sonne) : la meme part de la meme section. `x` est la
/// position dans `old` (0..1) ; rend celle dans `new`.
pub fn remap(old: &Shape, new: &Shape, x: f64) -> f64 {
    let so = sections(old).all();
    let sn = sections(new).all();
    let (po, pn) = (old.points(), new.points());
    for q in 0..5 {
        let (a, b) = so[q];
        let (xa, xb) = (po[a].x, po[b].x);
        if x <= xb || q == 4 {
            let f = if xb - xa > 1e-12 {
                ((x - xa) / (xb - xa)).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let (c, d) = sn[q];
            let (ya, yb) = (pn[c].x, pn[d].x);
            return (ya + f * (yb - ya)).clamp(0.0, 1.0);
        }
    }
    x.clamp(0.0, 1.0)
}

/// La plus haute valeur que la forme peut encore prendre apres `x` (une voix
/// qui relache s'eteint quand plus rien ne remonte).
pub fn max_after(sh: &Shape, x: f64) -> f64 {
    let mut m: f64 = 0.0;
    for p in sh.points() {
        if p.x >= x {
            m = m.max(p.y);
        }
    }
    m
}
