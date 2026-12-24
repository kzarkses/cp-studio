//! Le modele : un point, le segment qui part de lui, une forme et ses
//! reglages ; l'evaluation exacte, avec ou sans le hasard d'un cycle.
//!
//! Chaque operation suit, dans le meme ordre, celle du JSFX « FX
//! Constellation - Shapes » : les deux rendent les memes nombres (le test
//! `tests/jsfx_exact.rs` le mesure). Ne pas « simplifier » une expression
//! ici sans changer le JSFX de la meme facon.

use std::f64::consts::PI;
use std::fmt;

/// Les points d'une forme, au plus.
pub const MAX_POINTS: usize = 64;
/// La tension d'une courbe, de -K_MAX a +K_MAX.
pub const K_MAX: f64 = 32.0;
/// Sous cette tension, la courbe est une droite.
pub const K_LINEAR: f64 = 0.001;
/// La vitesse libre d'une boucle (Hz) : de 0,01 Hz a 1 kHz (le sound design
/// extreme, une forme poussee aux frequences audio).
///
/// LE CALCUL TIENT A TOUTE VITESSE : la position est `base + pas x compte`
/// (jamais une somme : aucune derive de phase, meme apres des heures), le
/// cycle est `floor(position + phase)` (un bloc qui contient vingt cycles les
/// passe tous, le hasard de chacun hache de son numero exact), la sortie est
/// la valeur exacte a la fin du bloc.
///
/// CE QUI EN SORT VERS LES AUTRES EFFETS : un lien de REAPER lit le curseur
/// « Out » UNE FOIS PAR BLOC AUDIO. Au-dela de 50 a 80 Hz (un bloc de 512 a
/// 48 kHz dure 10,7 ms), la valeur qui arrive a un effet tiers est donc une
/// valeur par bloc, en marches : un echantillonnage, pas une modulation a la
/// frequence audio. Une modulation audio passera par un chemin interne (une
/// tension de commande, CV) dans une etape suivante ; pas ici.
pub const HZ_MIN: f64 = 0.01;
pub const HZ_MAX: f64 = 1000.0;
/// La duree libre d'une forme qui s'arrete (ms).
pub const MS_MIN: f64 = 1.0;
pub const MS_MAX: f64 = 60000.0;
/// Le lissage (ms).
pub const SMOOTH_MAX: f64 = 5000.0;
/// La graine, au plus (la course du curseur du JSFX).
pub const SEED_MAX: u32 = 1_000_000;

/// Le segment qui part d'un point et va au suivant.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Seg {
    /// Une courbe exponentielle de tension k : 0 droite, k < 0 part vite et
    /// se pose, k > 0 part lentement. `f(t) = (e^(k t) - 1) / (e^k - 1)`.
    /// La famille est fermee par decoupe : un morceau [t0, t1] d'une
    /// courbe k est la courbe k (t1 - t0) (voir [`Seg::split`]).
    Curve(f64),
    /// Une marche : la valeur du point tenue jusqu'au suivant.
    Step,
    /// Un arc de cosinus, u de -1 a +1 : -1 un quart d'onde qui part vite
    /// (comme une courbe k < 0), 0 une demi-onde en S, +1 un quart d'onde
    /// qui part lentement. Quatre quarts font un vrai sinus ([`crate::Preset::Sine`]).
    Sine(f64),
}

impl Seg {
    /// La droite.
    pub const LINE: Seg = Seg::Curve(0.0);

    /// Le code du segment dans le texte et dans le JSFX : 0 courbe, 1
    /// marche, 2 arc de sinus.
    pub fn kind(self) -> u8 {
        match self {
            Seg::Curve(_) => 0,
            Seg::Step => 1,
            Seg::Sine(_) => 2,
        }
    }

    /// Son reglage : la tension, l'arc, 0 pour une marche.
    pub fn param(self) -> f64 {
        match self {
            Seg::Curve(k) => k,
            Seg::Step => 0.0,
            Seg::Sine(u) => u,
        }
    }

    /// Le segment d'un code et d'un reglage, ramene a sa course (comme le
    /// JSFX le fait en lisant sa boite aux lettres).
    pub fn from_code(kind: f64, param: f64) -> Seg {
        let k = if kind.is_finite() {
            (kind + 0.5).floor()
        } else {
            0.0
        };
        let p = if param.is_finite() { param } else { 0.0 };
        if k > 1.5 {
            Seg::Sine(p.clamp(-1.0, 1.0))
        } else if k > 0.5 {
            Seg::Step
        } else {
            Seg::Curve(p.clamp(-K_MAX, K_MAX))
        }
    }

    /// Ramene a sa course.
    pub fn fixed(self) -> Seg {
        Seg::from_code(self.kind() as f64, self.param())
    }

    /// La part du chemin parcourue a `t` (0..1) : 0 au depart, 1 a
    /// l'arrivee. Une marche reste a 0.
    pub fn f(self, t: f64) -> f64 {
        match self {
            Seg::Curve(k) => curve_f(k, t),
            Seg::Step => 0.0,
            Seg::Sine(u) => sine_f(u, t),
        }
    }

    /// Le `t` ou le segment a parcouru la part `f` (0..1) ; aucun pour une
    /// marche.
    pub fn inv(self, f: f64) -> Option<f64> {
        let t = match self {
            Seg::Curve(k) => {
                if k.abs() < K_LINEAR {
                    f
                } else {
                    (1.0 + f * (k.exp() - 1.0)).ln() / k
                }
            }
            Seg::Step => return None,
            Seg::Sine(u) => {
                let (a, b) = sine_arc(u);
                let c0 = -a.cos();
                let c1 = -b.cos();
                let v = (-(c0 + f * (c1 - c0))).clamp(-1.0, 1.0);
                (v.acos() - a) / (b - a)
            }
        };
        Some(t.clamp(0.0, 1.0))
    }

    /// Le segment coupe a la part `a` de sa longueur (0..1) : le morceau
    /// d'avant et celui d'apres. Exact pour une courbe et une marche ; un
    /// arc de sinus garde son reglage (approche).
    pub fn split(self, a: f64) -> (Seg, Seg) {
        match self {
            Seg::Curve(k) => (Seg::Curve(k * a), Seg::Curve(k * (1.0 - a))),
            s => (s, s),
        }
    }

    /// Le meme segment parcouru a l'envers (gauche <-> droite) : exact.
    pub fn mirrored(self) -> Seg {
        match self {
            Seg::Curve(k) => Seg::Curve(-k),
            Seg::Step => Seg::Step,
            Seg::Sine(u) => Seg::Sine(-u),
        }
    }
}

/// La courbe exponentielle : `(e^(k t) - 1) / (e^k - 1)`, la droite sous
/// [`K_LINEAR`].
pub fn curve_f(k: f64, t: f64) -> f64 {
    if k.abs() < K_LINEAR {
        t
    } else {
        ((k * t).exp() - 1.0) / (k.exp() - 1.0)
    }
}

/// L'arc d'un segment sinus, en angles de `-cos` (0 au creux, pi a la
/// crete) : [max(0, -u) pi/2, pi - max(0, u) pi/2].
fn sine_arc(u: f64) -> (f64, f64) {
    let h = PI / 2.0;
    ((-u).max(0.0) * h, PI - u.max(0.0) * h)
}

/// La part parcourue d'un arc de sinus.
pub fn sine_f(u: f64, t: f64) -> f64 {
    let (a, b) = sine_arc(u);
    let c0 = -a.cos();
    let c1 = -b.cos();
    (-(a + (b - a) * t).cos() - c0) / (c1 - c0)
}

/// Un point : x et y de 0 a 1, et le segment qui part de lui (celui du
/// dernier point ne sert pas).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
    pub seg: Seg,
}

impl Point {
    pub const fn new(x: f64, y: f64, seg: Seg) -> Point {
        Point { x, y, seg }
    }

    /// Un point d'ou part une droite.
    pub const fn line(x: f64, y: f64) -> Point {
        Point::new(x, y, Seg::LINE)
    }

    pub const fn curve(x: f64, y: f64, k: f64) -> Point {
        Point::new(x, y, Seg::Curve(k))
    }

    pub const fn step(x: f64, y: f64) -> Point {
        Point::new(x, y, Seg::Step)
    }

    pub const fn sine(x: f64, y: f64, u: f64) -> Point {
        Point::new(x, y, Seg::Sine(u))
    }
}

const NO_POINT: Point = Point::line(0.0, 0.0);

/// Comment la forme se parcourt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Elle tourne sans fin (calee sur la mesure si SYNC).
    Loop,
    /// Elle tourne, et repart du debut a chaque note.
    Trigger,
    /// A chaque note, elle va au bout et tient sa valeur de fin.
    OneShot,
    /// A chaque note, elle va au point SUSTAIN et le tient tant que la
    /// note dure ; au relacher, elle joue la fin.
    Sustain,
}

impl Mode {
    pub const ALL: [Mode; 4] = [Mode::Loop, Mode::Trigger, Mode::OneShot, Mode::Sustain];

    /// Son rang (la valeur du curseur « Mode » du JSFX).
    pub fn index(self) -> u8 {
        match self {
            Mode::Loop => 0,
            Mode::Trigger => 1,
            Mode::OneShot => 2,
            Mode::Sustain => 3,
        }
    }

    pub fn from_index(i: u8) -> Option<Mode> {
        Mode::ALL.get(i as usize).copied()
    }

    /// Son nom dans le texte.
    pub fn code(self) -> &'static str {
        match self {
            Mode::Loop => "loop",
            Mode::Trigger => "trigger",
            Mode::OneShot => "oneshot",
            Mode::Sustain => "sustain",
        }
    }

    pub fn from_code(s: &str) -> Option<Mode> {
        Mode::ALL.into_iter().find(|m| m.code() == s)
    }

    /// Son nom a l'ecran (la maquette).
    pub fn label(self) -> &'static str {
        match self {
            Mode::Loop => "LOOP",
            Mode::Trigger => "TRIGGER",
            Mode::OneShot => "ONE-SHOT",
            Mode::Sustain => "SUSTAIN",
        }
    }

    /// Elle tourne (LOOP, TRIGGER) : une vitesse ; sinon une duree.
    pub fn loops(self) -> bool {
        matches!(self, Mode::Loop | Mode::Trigger)
    }
}

/// Les divisions de la synchro, dans l'ordre du curseur « Sync » du JSFX
/// (0 : libre) : dix bases, chacune droite, pointee, en triolet.
pub const DIV_NAMES: [&str; 31] = [
    "Free", "1/64", "1/64 D", "1/64 T", "1/32", "1/32 D", "1/32 T", "1/16", "1/16 D", "1/16 T",
    "1/8", "1/8 D", "1/8 T", "1/4", "1/4 D", "1/4 T", "1/2", "1/2 D", "1/2 T", "1 bar", "1 bar D",
    "1 bar T", "2 bars", "2 bars D", "2 bars T", "4 bars", "4 bars D", "4 bars T", "8 bars",
    "8 bars D", "8 bars T",
];

/// Une division de la synchro : une passe de la forme dure cette valeur
/// de note (un cycle de LOOP / TRIGGER, toute la course de ONE-SHOT /
/// SUSTAIN). Son rang est celui du curseur « Sync » du JSFX (1..30).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Div(u8);

impl Div {
    /// Les divisions (sans « Free »).
    pub const COUNT: u8 = 30;
    /// Une mesure.
    pub const BAR: Div = Div(19);
    pub const QUARTER: Div = Div(13);
    pub const SIXTEENTH: Div = Div(7);

    pub fn new(index: u8) -> Option<Div> {
        (1..=Div::COUNT).contains(&index).then_some(Div(index))
    }

    /// Le rang du curseur (1..30).
    pub fn index(self) -> u8 {
        self.0
    }

    pub fn name(self) -> &'static str {
        DIV_NAMES[self.0 as usize]
    }

    /// Le nom long (`1/4 D`) ou court (`1/4d`, [`crate::rate::label`]).
    pub fn from_name(s: &str) -> Option<Div> {
        let s = s.trim();
        DIV_NAMES
            .iter()
            .position(|n| n.eq_ignore_ascii_case(s))
            .or_else(|| {
                crate::rate::DIV_LABELS
                    .iter()
                    .position(|n| n.eq_ignore_ascii_case(s))
            })
            .and_then(|i| Div::new(i as u8))
    }

    /// Le nom court (`1/4d`, `1/8t`, `2 bars`), celui de l'ecran.
    pub fn label(self) -> &'static str {
        crate::rate::label(self)
    }

    /// Sa duree en noires ; une mesure fait `bar` noires (ts_num * 4 /
    /// ts_denom). Pointee : x 1,5 ; triolet : x 2 / 3.
    pub fn beats(self, bar: f64) -> f64 {
        let k = self.0 as usize - 1;
        let b = match k / 3 {
            0 => 0.0625,
            1 => 0.125,
            2 => 0.25,
            3 => 0.5,
            4 => 1.0,
            5 => 2.0,
            6 => bar,
            7 => 2.0 * bar,
            8 => 4.0 * bar,
            _ => 8.0 * bar,
        };
        match k % 3 {
            0 => b,
            1 => b * 1.5,
            _ => b * 2.0 / 3.0,
        }
    }
}

/// Une forme et ses reglages : tout ce qu'un modulateur est.
#[derive(Clone)]
pub struct Shape {
    pub mode: Mode,
    /// Le point SUSTAIN (son rang ; seul SUSTAIN s'en sert).
    pub sus: usize,
    /// La vitesse libre de LOOP / TRIGGER (Hz).
    pub hz: f64,
    /// La duree libre de ONE-SHOT / SUSTAIN (ms), toute la course.
    pub ms: f64,
    /// Calee sur le tempo : une passe dure une division (la vitesse ou la
    /// duree libre ne compte plus).
    pub sync: Option<Div>,
    /// Bipolaire : le neutre est 0,5 (sinon 0).
    pub bipolar: bool,
    /// La part de la forme qui sort (0..1), autour du neutre.
    pub amount: f64,
    /// Le lissage de la sortie (ms, 0 : aucun).
    pub smooth: f64,
    /// Combien la forme varie a chaque cycle (0..1).
    pub random: f64,
    /// La graine du hasard : deux copies de meme graine tirent les memes
    /// valeurs.
    pub seed: u32,
    /// Le decalage de depart d'une boucle (0..1) : LOOP et TRIGGER lisent
    /// la forme a `position + phase`.
    pub phase: f64,
    len: usize,
    pts: [Point; MAX_POINTS],
}

impl Default for Shape {
    /// Le sinus, en boucle calee sur la mesure, bipolaire (comme un LFO neuf
    /// de la banque d'avant).
    fn default() -> Shape {
        crate::Preset::Sine.shape()
    }
}

impl PartialEq for Shape {
    fn eq(&self, o: &Shape) -> bool {
        self.mode == o.mode
            && self.sus == o.sus
            && self.hz == o.hz
            && self.ms == o.ms
            && self.sync == o.sync
            && self.bipolar == o.bipolar
            && self.amount == o.amount
            && self.smooth == o.smooth
            && self.random == o.random
            && self.seed == o.seed
            && self.phase == o.phase
            && self.points() == o.points()
    }
}

impl fmt::Debug for Shape {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Shape")
            .field("mode", &self.mode)
            .field("sus", &self.sus)
            .field("hz", &self.hz)
            .field("ms", &self.ms)
            .field("sync", &self.sync.map(Div::name))
            .field("bipolar", &self.bipolar)
            .field("amount", &self.amount)
            .field("smooth", &self.smooth)
            .field("random", &self.random)
            .field("seed", &self.seed)
            .field("phase", &self.phase)
            .field("points", &self.points())
            .finish()
    }
}

/// Une valeur finie ramenee a sa course ; une valeur non finie prend le
/// defaut.
fn fix(v: f64, lo: f64, hi: f64, def: f64) -> f64 {
    if v.is_finite() {
        v.min(hi).max(lo)
    } else {
        def
    }
}

/// 0..1, comme `max(0, min(1, v))` du JSFX.
pub fn clamp01(v: f64) -> f64 {
    v.clamp(0.0, 1.0)
}

impl Shape {
    /// Une forme de ces points et ces reglages par defaut (le mode LOOP,
    /// 1 Hz, 500 ms, calee sur la mesure, bipolaire). Validee.
    pub fn from_points(points: &[Point]) -> Shape {
        let mut s = Shape {
            mode: Mode::Loop,
            sus: 0,
            hz: 1.0,
            ms: 500.0,
            sync: Some(Div::BAR),
            bipolar: true,
            amount: 1.0,
            smooth: 0.0,
            random: 0.0,
            seed: 0,
            phase: 0.0,
            len: 0,
            pts: [NO_POINT; MAX_POINTS],
        };
        s.set_points(points);
        s
    }

    /// Ses points, x croissants, du premier (x = 0) au dernier (x = 1).
    pub fn points(&self) -> &[Point] {
        &self.pts[..self.len]
    }

    /// Le point `i`, a changer en place (les gestes d'edition, qui gardent
    /// la forme valide).
    pub(crate) fn point_slot(&mut self, i: usize) -> &mut Point {
        &mut self.pts[i]
    }

    /// Le nombre de points.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Jamais vide (au moins deux points) ; la question de clippy.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Remplace les points (au plus [`MAX_POINTS`], le reste ignore) et
    /// valide la forme. Moins de deux points : une droite a la hauteur du
    /// premier (0,5 sans point).
    pub fn set_points(&mut self, points: &[Point]) {
        let n = points.len().min(MAX_POINTS);
        self.pts = [NO_POINT; MAX_POINTS];
        self.pts[..n].copy_from_slice(&points[..n]);
        self.len = n;
        self.validate();
    }

    /// La forme ramenee a ce qu'elle peut etre : chaque reglage dans sa
    /// course, au moins deux points, x de 0 a 1 croissants (le premier a 0,
    /// le dernier a 1), y de 0 a 1, chaque segment dans sa course, le point
    /// SUSTAIN existant. Le JSFX fait la meme chose en lisant sa boite aux
    /// lettres : une forme valide y entre telle quelle.
    pub fn validate(&mut self) {
        self.hz = fix(self.hz, HZ_MIN, HZ_MAX, 1.0);
        self.ms = fix(self.ms, MS_MIN, MS_MAX, 500.0);
        self.amount = fix(self.amount, 0.0, 1.0, 1.0);
        self.smooth = fix(self.smooth, 0.0, SMOOTH_MAX, 0.0);
        self.random = fix(self.random, 0.0, 1.0, 0.0);
        self.seed = self.seed.min(SEED_MAX);
        self.phase = if self.phase.is_finite() {
            let p = self.phase - self.phase.floor();
            if (0.0..1.0).contains(&p) { p } else { 0.0 }
        } else {
            0.0
        };
        if self.len < 2 {
            let y = if self.len == 1 { self.pts[0].y } else { 0.5 };
            self.pts[0] = Point::line(0.0, y);
            self.pts[1] = Point::line(1.0, y);
            self.len = 2;
        }
        let n = self.len;
        for j in 0..n {
            let p = &mut self.pts[j];
            p.x = fix(p.x, 0.0, 1.0, 0.0);
            p.y = fix(p.y, 0.0, 1.0, 0.0);
            p.seg = p.seg.fixed();
            if j > 0 {
                let prev = self.pts[j - 1].x;
                let p = &mut self.pts[j];
                p.x = p.x.max(prev);
            }
        }
        self.pts[0].x = 0.0;
        self.pts[n - 1].x = 1.0;
        self.sus = self.sus.min(n - 1);
    }

    /// Le neutre de la sortie : 0,5 bipolaire, 0 unipolaire.
    pub fn neutral(&self) -> f64 {
        if self.bipolar { 0.5 } else { 0.0 }
    }

    /// La forme est-elle fermee (le dernier point a la hauteur du premier) ?
    /// Une boucle fermee reste continue d'un cycle au suivant, hasard
    /// compris.
    pub fn closed(&self) -> bool {
        (self.pts[0].y - self.pts[self.len - 1].y).abs() < 0.000000001
    }

    /// Le x du point SUSTAIN.
    pub fn sus_x(&self) -> f64 {
        self.pts[self.sus.min(self.len - 1)].x
    }

    /// La valeur de la forme dessinee a `x` (0..1), sans hasard.
    pub fn value_at(&self, x: f64) -> f64 {
        eval(self.points(), x, |j| self.pts[j].y)
    }

    /// La valeur a `x` dans un cycle tire au hasard : `n` le rang de la note
    /// (0 en LOOP), `c` le cycle. C'est ce que le coureur rend ; l'editeur
    /// s'en sert pour montrer les variations.
    pub fn value_in(&self, x: f64, n: f64, c: f64) -> f64 {
        let d = Draw::of(self, n, c, self.mode.loops());
        eval(self.points(), x, |j| d.y(self, j))
    }
}

/// `value_at` libre : la valeur de la forme `s` a `x`.
pub fn value_at(s: &Shape, x: f64) -> f64 {
    s.value_at(x)
}

/// L'evaluation : `y(j)` donne la hauteur du point j (tiree ou non). Le
/// segment est le premier dont l'arrivee est apres x ; avant le premier
/// point, sa hauteur ; au-dela du dernier, la sienne.
pub(crate) fn eval(pts: &[Point], x: f64, y: impl Fn(usize) -> f64) -> f64 {
    let n = pts.len();
    if x <= pts[0].x {
        return y(0);
    }
    for j in 0..n - 1 {
        let (p, q) = (pts[j], pts[j + 1]);
        if x < q.x {
            let y0 = y(j);
            if p.seg == Seg::Step {
                return y0;
            }
            let y1 = y(j + 1);
            let t = (x - p.x) / (q.x - p.x).max(0.000000001);
            return y0 + (y1 - y0) * p.seg.f(t);
        }
    }
    y(n - 1)
}

/// Le tirage d'un cycle : chaque point bouge de `(h - 0,5) x random`, h le
/// hachage de (graine, note, cycle, point). Une boucle fermee prend pour son
/// dernier point le premier du cycle suivant.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Draw {
    pub amount: f64,
    pub seed: f64,
    pub n: f64,
    pub c: f64,
    pub wrap: bool,
}

impl Draw {
    pub fn of(s: &Shape, n: f64, c: f64, loops: bool) -> Draw {
        Draw {
            amount: s.random,
            seed: s.seed as f64,
            n,
            c,
            wrap: loops && s.closed(),
        }
    }

    /// La hauteur tiree du point j.
    pub fn y(&self, s: &Shape, j: usize) -> f64 {
        let y = s.pts[j].y;
        if self.amount > 0.0 {
            let h = if self.wrap && j == s.len - 1 {
                hash(self.seed, self.n, self.c + 1.0, 0.0)
            } else {
                hash(self.seed, self.n, self.c, j as f64)
            };
            clamp01(y + (h - 0.5) * self.amount)
        } else {
            y
        }
    }
}

/// Le module du hachage : un premier sous 2^26, pour que `s * s + ...` reste
/// un entier exact en double (< 2^53).
pub const HASH_P: f64 = 67108859.0;
const HASH_INV: f64 = 1.0 / HASH_P;

/// `v mod P` exact (le quotient peut se tromper d'une unite : la correction
/// le rattrape).
fn hmod(v: f64) -> f64 {
    let mut r = v - (v / HASH_P).floor() * HASH_P;
    if r < 0.0 {
        r += HASH_P;
    }
    if r >= HASH_P {
        r -= HASH_P;
    }
    r
}

/// Le hasard deterministe, de 0 a 1 : quatre tours de `s^2 + a mod P` sur
/// des entiers exacts. Le meme nombre ici, dans le JSFX et sur chaque
/// piste : seulement des operations exactes (pas de sinus). Les graines 0, 1
/// et 2 ne passaient jamais le modulo : 0 partout, RANDOM ecrasait la forme
/// vers le bas au lieu de la varier (les deux premiers globaux). Elles
/// partent plus loin, au-dela de toutes les autres ([`SEED_MAX`]).
pub fn hash(seed: f64, n: f64, c: f64, j: f64) -> f64 {
    let mut s = hmod(if seed < 3.0 { seed + 1_000_003.0 } else { seed });
    s = hmod(s * s + hmod(n) + 1.0);
    s = hmod(s * s + hmod(c) + 2.0);
    s = hmod(s * s + j + 3.0);
    s = hmod(s * s + 4.0);
    s * HASH_INV
}
