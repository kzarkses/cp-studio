//! L'AFFICHAGE D'UN DEVICE MAISON (la maquette validee `HouseFx.dc.html`) :
//! un puits de 4 px d'arrondi, un ou plusieurs volets, chacun une boite
//! etiree ou x et y vont de 0 a 1 (y vers le BAS), des couches posees dans
//! l'ordre de la maquette : grille, cases, aire, barres estompees, barres,
//! barres chaudes, reperes en tirets, traits, reperes ambre, points.
//!
//! - CHAQUE AFFICHAGE EST VRAI : il se calcule des valeurs que l'effet joue
//!   (les valeurs vives de ses curseurs, modulation comprise) et des LOIS de
//!   son JSFX, recopiees ici operation par operation (les reponses exactes du
//!   filtre et de l'egaliseur, la courbe du compresseur, les quatre courbes
//!   de la distorsion, la boucle du delai, les lignes de la reverbe, le
//!   motif hache du Trance Gate...). Quand une loi depend d'un signal, un
//!   signal connu la traverse (un sinus, des coups, un carre), simule a
//!   48 kHz par le meme code que le JSFX.
//! - IL EST MIS EN CACHE, par effet : il ne se refait que quand une valeur,
//!   le tempo ou la plage modulee change ; deux images partagent le meme
//!   (`Arc`), et sa comparaison ne lit que sa generation. Le dessin ne fait
//!   que poser des traits deja calcules.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::f64::consts::PI;
use std::sync::Arc;

use cp_fxc::house::{self, Kind};
use cp_fxc::srcamp::Tempo;
use cp_gfx::path::Path;
use cp_gfx::text::{Align, TextCache};
use cp_gfx::{Canvas, Color};
use cp_ui::Tokens;
use cp_ui::paint::rrect;

use crate::R;
use crate::build::F;
use crate::draw::put;

/// La frequence d'echantillonnage des lois (celle d'un projet courant).
pub(crate) const SR: f64 = 48_000.0;
/// Le plus de curseurs qu'un effet maison a (le Compressor : 10).
pub(crate) const MAXP: usize = 12;

type P = (f32, f32);

/// La largeur d'un volet.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum PaneW {
    /// Il prend la place qui reste.
    #[default]
    Flex,
    /// Carre : la hauteur du puits.
    Square,
    /// Fixe (px a 100 %).
    Px(f32),
}

/// Ou s'accroche une etiquette.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum At {
    /// A droite de x.
    Left,
    /// Finit a x.
    Right,
    /// Contre un repere en x : a sa droite, a sa gauche pres du bord.
    Mark,
}

/// La couleur d'une etiquette.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Dim,
    Live,
    Warm,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Lab {
    pub text: String,
    pub x: f32,
    pub top: bool,
    pub at: At,
    pub tone: Tone,
}

/// Un volet : ses couches, en coordonnees 0..1.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pane {
    pub w: PaneW,
    /// Des traits fins : (x0, y0, x1, y1).
    pub grid: Vec<[f32; 4]>,
    /// Des cases : (x, y, l, h).
    pub cells: Vec<[f32; 4]>,
    pub cells_on: Vec<[f32; 4]>,
    /// La teinte ambre d'une plage en x (ce que la modulation parcourt).
    pub tint: Option<(f32, f32)>,
    /// Des aires d'accent (polygones fermes).
    pub area: Vec<Vec<P>>,
    pub bars2: Vec<[f32; 4]>,
    pub bars: Vec<[f32; 4]>,
    pub warm: Vec<[f32; 4]>,
    /// Les reperes en tirets (une reference, l'entree).
    pub refs: Vec<Vec<P>>,
    /// Les traits estompes (l'autre voie).
    pub dims: Vec<Vec<P>>,
    /// Les traits d'accent.
    pub lines: Vec<Vec<P>>,
    /// Les traits ambre (en tirets si `mark_dash`).
    pub marks: Vec<Vec<P>>,
    pub mark_dash: bool,
    /// Des fleches : de (x0, y0) a (x1, y1).
    pub arrows: Vec<[f32; 4]>,
    /// Des points : (x, y, rayon en px a 100 %).
    pub dots: Vec<(f32, f32, f32)>,
    pub labels: Vec<Lab>,
}

impl Pane {
    fn flex() -> Pane {
        Pane::default()
    }
    fn square() -> Pane {
        Pane {
            w: PaneW::Square,
            ..Pane::default()
        }
    }
    fn px(w: f32) -> Pane {
        Pane {
            w: PaneW::Px(w),
            ..Pane::default()
        }
    }
    fn lab(&mut self, text: impl Into<String>, x: f32, top: bool, at: At, tone: Tone) {
        self.labels.push(Lab {
            text: text.into(),
            x,
            top,
            at,
            tone,
        });
    }
    fn hline(&mut self, y: f32) {
        self.grid.push([0.0, y, 1.0, y]);
    }
    fn vline(&mut self, x: f32) {
        self.grid.push([x, 0.0, x, 1.0]);
    }
}

/// Le dessin d'un affichage, pret a peindre ; sa comparaison ne lit que sa
/// generation.
#[derive(Debug, Default)]
pub struct DevLook {
    stamp: u64,
    pub panes: Vec<Pane>,
}

impl PartialEq for DevLook {
    fn eq(&self, o: &DevLook) -> bool {
        self.stamp == o.stamp
    }
}

/// Le son derriere la courbe d'un egaliseur : ce qui entre, ce qui sort
/// (des y de volet, 0..1 vers le bas).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Spec {
    pre: Vec<f32>,
    post: Vec<f32>,
}

impl Spec {
    /// `pre` : des dB sur l'axe des frequences du volet ; la sortie est
    /// l'entree plus la reponse exacte de l'effet.
    pub(crate) fn eq3(pre: &[f32], v: &[f64; MAXP]) -> Spec {
        // 0 dB au cinquieme haut du volet, -66 dB en bas : la courbe garde
        // la place du haut pour elle.
        let y = |db: f64| (0.2 - db / 66.0 * 0.8).clamp(0.0, 1.0) as f32;
        let n = (pre.len().max(2) - 1) as f64;
        let post = |(k, d): (usize, &f32)| {
            let f = xf(k as f64 / n);
            y(f64::from(*d) + eq3_db(v[0], v[1], v[2], v[3], v[4], f))
        };
        Spec {
            pre: pre.iter().map(|d| y(f64::from(*d))).collect(),
            post: pre.iter().enumerate().map(post).collect(),
        }
    }
}

/// Une courbe du spectre : son aire, son trait.
fn spectrum(cv: &mut Canvas<'_>, r: R, ys: &[f32], fill: Color, line: Color, w: f32) {
    if ys.len() < 2 || ys.iter().all(|y| *y >= 0.999) {
        return;
    }
    let n = (ys.len() - 1) as f32;
    let at = |(k, y): (usize, &f32)| (k as f32 / n, *y);
    let mut pts: Vec<P> = ys.iter().enumerate().map(at).collect();
    let top = path(r, &pts);
    pts.push((1.0, 1.1));
    pts.push((0.0, 1.1));
    let mut a = path(r, &pts);
    a.close();
    cv.fill_path(&a, fill);
    cv.stroke_path(&top, w, line);
}

/// Ce dont un affichage depend.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct In {
    pub kind: Kind,
    /// Les valeurs de ses curseurs (unites du JSFX).
    pub v: [f64; MAXP],
    pub tempo: Tempo,
    /// La plage que la modulation parcourt sur l'axe x (0..1).
    pub band: Option<(f32, f32)>,
}

impl In {
    /// Les valeurs depuis les valeurs normalisees de REAPER (absentes : le
    /// defaut du curseur).
    pub(crate) fn of(kind: Kind, norm: &[Option<f64>], tempo: Tempo) -> In {
        let mut v = [0.0; MAXP];
        for (p, slot) in v.iter_mut().enumerate() {
            let n = norm
                .get(p)
                .copied()
                .flatten()
                .unwrap_or_else(|| kind.norm_default(p));
            *slot = kind.value(p, n);
        }
        In {
            kind,
            v,
            tempo,
            band: None,
        }
    }
}

/// Les dessins des devices : un par effet (son GUID), et ce dont il depend.
#[derive(Debug, Default)]
pub(crate) struct Cache {
    looks: RefCell<HashMap<String, (In, Arc<DevLook>)>>,
    stamp: Cell<u64>,
}

impl Cache {
    /// Le dessin de l'effet `guid` pour ces valeurs : celui d'avant s'il n'a
    /// pas change, sinon refait (et garde).
    pub(crate) fn get(&self, guid: &str, i: &In) -> Arc<DevLook> {
        let mut m = self.looks.borrow_mut();
        if let Some((k, l)) = m.get(guid) {
            if k == i {
                return l.clone();
            }
        }
        let stamp = self.stamp.get() + 1;
        self.stamp.set(stamp);
        let l = Arc::new(DevLook {
            stamp,
            panes: panes(i),
        });
        // Une chaine peut perdre des effets : la table reste petite.
        if m.len() > 256 {
            m.clear();
        }
        m.insert(guid.to_string(), (*i, l.clone()));
        l
    }
}

/// Les volets d'un effet.
pub(crate) fn panes(i: &In) -> Vec<Pane> {
    match i.kind {
        Kind::Bitcrusher => bitcrusher(i),
        Kind::Chorus => chorus(i),
        Kind::Comb => comb(i),
        Kind::Compressor => compressor(i),
        Kind::Delay => delay(i),
        Kind::Distortion => distortion(i),
        Kind::Eq3 => eq3(i),
        Kind::Ensemble => ensemble(i),
        Kind::Filter => filter(i),
        Kind::Flanger => flanger(i),
        Kind::FreqShift => freqshift(i),
        Kind::Gain => gain(i),
        Kind::Gate => gate(i),
        Kind::Granular => granular(i),
        Kind::Haas => haas(i),
        Kind::Limiter => limiter(i),
        Kind::LoFi => lofi(i),
        Kind::PhaseDist => phasedist(i),
        Kind::Phaser => phaser(i),
        Kind::Pitch => pitch(i),
        Kind::Resonator => resonator(i),
        Kind::Reverb => reverb(i),
        Kind::Reverser => reverser(i),
        Kind::RingMod => ringmod(i),
        Kind::Slew => slew(i),
        Kind::Stereo => stereo(i),
        Kind::Stutter => stutter(i),
        Kind::TapeStop => tapestop(i),
        Kind::TranceGate => trancegate(i),
        Kind::Transient => transient(i),
        Kind::Tremolo => tremolo(i),
        Kind::Vowel => vowel(i),
        Kind::Shaper => shaper(i),
        Kind::Ladder => ladder(i),
        Kind::NonlinFilter => nonlin(i),
        Kind::Disperser => disperser(i),
    }
}

// ---------------------------------------------------------------------------
// Les lois communes (celles des JSFX)

/// La tangente hyperbolique approchee des JSFX (Pade), bornee a 1.
fn sat(x: f64) -> f64 {
    if x > 3.0 {
        1.0
    } else if x < -3.0 {
        -1.0
    } else {
        x * (27.0 + x * x) / (27.0 + 9.0 * x * x)
    }
}

/// Le sinus en parabole des LFO maison.
fn psin(p: f64) -> f64 {
    let p = p - p.floor();
    let x = p * 2.0 - 1.0;
    4.0 * x * (1.0 - x.abs())
}

/// 10^(dB / 20).
fn amp(db: f64) -> f64 {
    (db * 0.115_129_254_649_702_3).exp()
}

fn to_db(a: f64) -> f64 {
    20.0 * a.abs().max(1e-9).log10()
}

/// Le x (0..1) d'une frequence sur 20 Hz .. 20 kHz en log.
fn fx(f: f64) -> f32 {
    ((f.max(1e-6) / 20.0).ln() / 1000f64.ln()) as f32
}

/// La frequence d'un x (0..1) sur 20 Hz .. 20 kHz.
fn xf(x: f64) -> f64 {
    20.0 * 1000f64.powf(x)
}

/// Le y (0..1, vers le bas) d'une valeur sur [lo, hi] (hi en haut).
fn yv(v: f64, lo: f64, hi: f64) -> f32 {
    ((hi - v) / (hi - lo)).clamp(0.0, 1.0) as f32
}

/// Un hasard rejouable (le meme dessin a chaque image).
struct Rng(u32);

impl Rng {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 8) as f64 / (1u32 << 24) as f64
    }
}

/// Un nombre complexe (les reponses en frequence).
#[derive(Clone, Copy, Debug)]
struct C(f64, f64);

impl C {
    fn ejw(w: f64) -> C {
        C(w.cos(), -w.sin())
    }
    fn add(self, o: C) -> C {
        C(self.0 + o.0, self.1 + o.1)
    }
    fn sub(self, o: C) -> C {
        C(self.0 - o.0, self.1 - o.1)
    }
    fn mul(self, o: C) -> C {
        C(self.0 * o.0 - self.1 * o.1, self.0 * o.1 + self.1 * o.0)
    }
    fn k(self, k: f64) -> C {
        C(self.0 * k, self.1 * k)
    }
    fn div(self, o: C) -> C {
        let d = (o.0 * o.0 + o.1 * o.1).max(1e-300);
        C(
            (self.0 * o.0 + self.1 * o.1) / d,
            (self.1 * o.0 - self.0 * o.1) / d,
        )
    }
    fn abs(self) -> f64 {
        (self.0 * self.0 + self.1 * self.1).sqrt()
    }
}

/// Un passe-bas a un pole `y += a (x - y)` a la pulsation `w`.
fn onepole(a: f64, w: f64) -> C {
    C(a, 0.0).div(C(1.0, 0.0).sub(C::ejw(w).k(1.0 - a)))
}

/// Le coefficient d'un passe-bas a un pole pour la frequence `f`.
fn pole(f: f64) -> f64 {
    1.0 - (-2.0 * PI * f.min(0.45 * SR) / SR).exp()
}

/// La pulsation numerique d'une frequence.
fn omega(f: f64) -> f64 {
    2.0 * PI * f.min(0.499 * SR) / SR
}

/// Le SVF de Simper : (v1, v2), l'etat (ic1, ic2) avance.
fn svf(x: f64, st: &mut [f64; 2], a1: f64, a2: f64, a3: f64) -> (f64, f64) {
    let v3 = x - st[1];
    let v1 = a1 * st[0] + a2 * v3;
    let v2 = st[1] + a2 * st[0] + a3 * v3;
    st[0] = 2.0 * v1 - st[0];
    st[1] = 2.0 * v2 - st[1];
    (v1, v2)
}

/// Les coefficients d'un SVF (frequence, amortissement k).
fn svf_coef(f: f64, k: f64) -> (f64, f64, f64) {
    let g = (PI * f.min(0.45 * SR) / SR).tan();
    let a1 = 1.0 / (1.0 + g * (g + k));
    let a2 = g * a1;
    (a1, a2, g * a2)
}

/// Une courbe de `n + 1` points sur x = 0..1.
fn curve(n: usize, f: impl Fn(f64) -> f32) -> Vec<P> {
    (0..=n)
        .map(|j| {
            let x = j as f64 / n as f64;
            (x as f32, f(x))
        })
        .collect()
}

/// L'aire sous une courbe, fermee sur `base`.
fn under(line: &[P], base: f32) -> Vec<P> {
    let mut a = line.to_vec();
    if let (Some(f), Some(l)) = (line.first(), line.last()) {
        a.push((l.0, base));
        a.push((f.0, base));
    }
    a
}

/// La grille des frequences (100, 1k, 10k) et ses noms en bas.
fn freq_grid(p: &mut Pane) {
    for (f, t) in [(100.0, "100"), (1000.0, "1k"), (10_000.0, "10k")] {
        let x = fx(f);
        p.vline(x);
        p.lab(t, x, false, At::Left, Tone::Dim);
    }
}

/// Un rectangle (x, y, l, h).
fn rect(x: f32, y: f32, w: f32, h: f32) -> [f32; 4] {
    [x, y, w.max(0.0), h.max(0.0)]
}

/// Une duree calee : la division d'une liste (`beats` : en noires, -1 une
/// mesure) au tempo, sinon le temps libre (ms).
fn synced_ms(sync: f64, beats: &[f64], free_ms: f64, t: Tempo) -> f64 {
    let k = sync.round().max(0.0) as usize;
    match beats.get(k) {
        Some(b) if k > 0 => house::beats_of(*b, t.bar) * house::beat_ms(t.bpm),
        _ => free_ms,
    }
}

// ---------------------------------------------------------------------------
// Le filtre, l'egaliseur

/// LA REPONSE DU FILTRE, en dB, a `f` Hz (la loi de `cpv_filter_db` du
/// JSFX : le SVF de Simper est la transformee bilineaire exacte du
/// prototype ; le morphing, le drive en petit signal, le Mix).
pub(crate) fn filter_db(cut: f64, reso: f64, morph: f64, drive: f64, mix: f64, f: f64) -> f64 {
    let fc = cut.min(0.45 * SR);
    let k = 2.0 / (reso / 100.0 * 3.912_023_005_428_146).exp();
    let m = morph.clamp(0.0, 3.0);
    let wl = (1.0 - m).max(0.0);
    let wb = if m <= 1.0 { m } else { (2.0 - m).max(0.0) };
    let wh = if m <= 1.0 {
        0.0
    } else if m <= 2.0 {
        m - 1.0
    } else {
        3.0 - m
    };
    let wn = (m - 2.0).max(0.0);
    let w = (PI * f.min(0.499 * SR) / SR).tan() / (PI * fc / SR).tan();
    let a = 1.0 - w * w;
    let b = k * w;
    let dg = amp(drive);
    let gd = 1.0 + (dg - 1.0).powi(2) / dg;
    let mx = mix / 100.0;
    let yr = (1.0 - mx) * a + mx * gd * (wl + wn - (wh + wn) * w * w);
    let yi = (1.0 - mx) * b + mx * gd * wb * k * w;
    10.0 * ((yr * yr + yi * yi) / (a * a + b * b)).max(1e-12).log10()
}

/// LA REPONSE DE L'EGALISEUR, en dB (la loi de `cpv_eq3_db` : deux
/// Linkwitz-Riley qui partagent leur phase).
pub(crate) fn eq3_db(lo: f64, mid: f64, hi: f64, lf: f64, hf: f64, f: f64) -> f64 {
    let f1 = lf.min(0.45 * SR);
    let f2 = (f1 * 1.5).max(hf.min(0.45 * SR));
    let t = (PI * f.min(0.499 * SR) / SR).tan();
    let w1 = t / (PI * f1 / SR).tan();
    let w2 = t / (PI * f2 / SR).tan();
    let u = w1.powi(4);
    let v = w2.powi(4);
    let h = (amp(lo) * (1.0 + v) + amp(mid) * u + amp(hi) * u * v) / ((1.0 + u) * (1.0 + v));
    to_db(h)
}

fn filter(i: &In) -> Vec<Pane> {
    let v = &i.v;
    let (top, bot) = (20.0, -40.0);
    let mut p = Pane::flex();
    freq_grid(&mut p);
    p.hline(yv(0.0, bot, top));
    p.tint = i.band;
    let line = curve(150, |x| {
        yv(filter_db(v[0], v[1], v[2], v[3], v[4], xf(x)), bot, top)
    });
    p.area.push(under(&line, 1.0));
    p.lines.push(line);
    let cx = fx(v[0]);
    p.marks.push(vec![(cx, 0.0), (cx, 1.0)]);
    p.mark_dash = true;
    p.lab(house::hz(v[0]), cx, true, At::Mark, Tone::Live);
    vec![p]
}

/// Les volets d'un filtre : sa reponse, l'aire dessous, sa coupure.
fn cut_pane(i: &In, f: impl Fn(f64) -> f64) -> Pane {
    let mut p = resp_pane(20.0, -40.0, 150, f);
    p.tint = i.band;
    let cx = fx(i.v[0]);
    p.marks.push(vec![(cx, 0.0), (cx, 1.0)]);
    p.mark_dash = true;
    p.lab(house::hz(i.v[0]), cx, true, At::Mark, Tone::Live);
    p
}

/// La pulsation reduite d'un filtre resolu a quatre fois la cadence.
fn w4x(f: f64, fc: f64) -> f64 {
    let t = |f: f64| (PI * f.min(0.45 * SR) / (4.0 * SR)).tan();
    t(f) / t(fc)
}

/// Ce qu'une saturation laisse passer d'une onde de crete `x` (1 : tout).
fn yields(x: f64) -> f64 {
    sat(x) / x.max(1e-9)
}

/// LA REPONSE DE L'ECHELLE, en dB, a `f` Hz : quatre poles
/// dans une boucle, lus aux prises que Type et Slope melangent (les memes
/// poids que le JSFX). Drive use la resonance (cale sur la reponse mesuree).
pub(crate) fn ladder_db(v: &[f64; MAXP], f: f64) -> f64 {
    let (reso, ty, slope, bass, mx) = (
        v[1] / 100.0,
        v[3].clamp(0.0, 2.0),
        (v[4] / 6.0).clamp(1.0, 4.0),
        v[5] / 100.0,
        v[6] / 100.0,
    );
    let u = 0.16 * amp(v[2]);
    let stage = 0.35 * (1.0 + 1.35 * u * u).sqrt() * (1.0 + v[2] / 30.0);
    let r = 4.4 * (1.0 - (1.0 - reso).max(0.0).powf(1.3)) * yields(0.75 + 0.2 * stage);
    let one = C(1.0, 0.0);
    let l = one.div(C(1.0, w4x(f, v[0])));
    let taps = [one, l, l.mul(l), l.mul(l).mul(l), l.mul(l).mul(l).mul(l)];
    let k = slope.floor().min(3.0);
    let x = slope - k;
    let mut o = [0.0; 5];
    o[k as usize] = 1.0 - x;
    o[k as usize + 1] = x;
    let (a, p, h) = (
        (1.0 - ty).max(0.0),
        1.0 - (ty - 1.0).abs(),
        (ty - 1.0).max(0.0),
    );
    let (z, q, o4) = ((o[1] + o[2]) * 2.0 * p, o[3] * 2.6 * p, o[4] * 4.0 * p);
    let c = [
        h,
        a * o[1] + z + q - h * (o[1] + 2.0 * o[2] + 3.0 * o[3] + 4.0 * o[4]),
        a * o[2] - z - 2.0 * q + o4 + h * (o[2] + 3.0 * o[3] + 6.0 * o[4]),
        a * o[3] + q - 2.0 * o4 - h * (o[3] + 4.0 * o[4]),
        a * o[4] + o4 + h * o[4],
    ];
    let wet = taps
        .iter()
        .zip(c)
        .fold(C(0.0, 0.0), |s, (t, c)| s.add(t.k(c)))
        .k(1.0 + bass * r)
        .div(one.add(taps[4].k(r)));
    to_db(one.k(1.0 - mx).add(wet.k(mx)).abs())
}

fn ladder(i: &In) -> Vec<Pane> {
    vec![cut_pane(i, |f| ladder_db(&i.v, f))]
}

/// LA REPONSE DU NONLINEAR FILTER, en dB, a `f` Hz : un filtre d'etat dont
/// Drive use la resonance (cale sur la reponse mesuree).
pub(crate) fn nonlin_db(v: &[f64; MAXP], f: f64) -> f64 {
    let (reso, m, mx) = (v[1] / 100.0, v[3].clamp(0.0, 3.0), v[5] / 100.0);
    let kb = 2.0 * (1.0 - reso).max(0.0).powf(1.6);
    // A fond la boucle chante : le dessin s'arrete juste avant.
    let fold = yields(0.5 * (0.3 * amp(v[2]) + 0.25).sqrt());
    let k = (2.0 - (2.03 - 1.015 * kb) * fold).max(0.05);
    let kb = kb.max(0.08);
    let near = |c: f64| (1.0 - (m - c).abs()).max(0.0);
    let (wl, wb, wh, wn) = (near(0.0), near(1.0), near(2.0), near(3.0));
    let w = w4x(f, v[0]);
    let den = C(1.0 - w * w, k * w);
    let num = C(wl + wn - (wh + wn) * w * w, wb * kb * w);
    let wet = num.div(den);
    to_db(C(1.0 - mx, 0.0).add(wet.k(mx)).abs())
}

fn nonlin(i: &In) -> Vec<Pane> {
    let mut p = cut_pane(i, |f| nonlin_db(&i.v, f));
    p.lab(
        house::text(Kind::NonlinFilter, 4, i.v[4]),
        1.0,
        true,
        At::Right,
        Tone::Dim,
    );
    vec![p]
}

/// LE RETARD DU DISPERSER (ms) a `f` Hz : celui de chaque passe-tout, autant
/// de fois qu'il y a d'etages (celui qui nait, plus etroit, a sa part).
pub(crate) fn disperser_ms(v: &[f64; MAXP], f: f64) -> f64 {
    let t = |f: f64| (PI * f.min(0.45 * SR) / SR).tan();
    let fc = v[0].min(0.45 * SR);
    // Le retard de groupe : -d(phase)/d(pulsation), phase = -2 atan2(kw, 1-w2).
    let one = |k: f64| {
        let ph = |f: f64| {
            let w = t(f) / t(fc);
            (k * w).atan2(1.0 - w * w)
        };
        let d = f * 0.002;
        2.0 * (ph(f + d) - ph(f - d)) / (2.0 * PI * 2.0 * d) * 1000.0
    };
    let (n, k) = (v[1].floor(), 1.0 / v[2].max(0.01));
    let part = v[1] - n;
    n * one(k) + if part > 1e-6 { one(k * part) } else { 0.0 }
}

fn disperser(i: &In) -> Vec<Pane> {
    let v = &i.v;
    // En racine, de 0 a 150 ms : une bosse large et une aiguille se lisent.
    let y = |ms: f64| (1.0 - (ms.max(0.0) / 150.0).sqrt()).clamp(0.03, 1.0) as f32;
    let mut p = Pane::flex();
    freq_grid(&mut p);
    for g in [5.0, 25.0, 75.0] {
        p.hline(y(g));
    }
    p.tint = i.band;
    // Avec Mix, le retard moyen du son : la part mouillee seule attend.
    let line = curve(200, |x| y(disperser_ms(v, xf(x)) * v[3] / 100.0));
    p.area.push(under(&line, 1.0));
    p.lines.push(line);
    let cx = fx(v[0]);
    p.marks.push(vec![(cx, 0.0), (cx, 1.0)]);
    p.mark_dash = true;
    p.lab(house::hz(v[0]), cx, true, At::Mark, Tone::Live);
    p.lab(
        house::ms(v[1] * 4.0 * v[2] / (2.0 * PI * v[0]) * 1000.0),
        1.0,
        true,
        At::Right,
        Tone::Dim,
    );
    vec![p]
}

fn eq3(i: &In) -> Vec<Pane> {
    let v = &i.v;
    let (top, bot) = (15.0, -27.0);
    let mut p = Pane::flex();
    freq_grid(&mut p);
    p.hline(yv(0.0, bot, top));
    let line = curve(150, |x| {
        yv(eq3_db(v[0], v[1], v[2], v[3], v[4], xf(x)), bot, top)
    });
    p.area.push(under(&line, yv(0.0, bot, top)));
    p.lines.push(line);
    let f1 = v[3].min(0.45 * SR);
    let f2 = (f1 * 1.5).max(v[4].min(0.45 * SR));
    for f in [f1, f2] {
        p.refs.push(vec![(fx(f), 0.0), (fx(f), 1.0)]);
    }
    for (f, g) in [(f1, v[0]), ((f1 * f2).sqrt(), v[1]), (f2, v[2])] {
        p.dots.push((fx(f), yv(g, bot, top), 3.0));
    }
    vec![p]
}

// ---------------------------------------------------------------------------
// La dynamique

/// La reduction (dB, <= 0) du compresseur a un niveau de detecteur `lev` :
/// le `computer` du JSFX (genou doux).
fn comp_gr(lev: f64, t: f64, r: f64, w: f64) -> f64 {
    let over = lev - t;
    if 2.0 * over < -w {
        0.0
    } else if w > 0.0 && 2.0 * over.abs() <= w {
        (1.0 / r - 1.0) * (over + w * 0.5).powi(2) / (2.0 * w)
    } else {
        (1.0 / r - 1.0) * over
    }
}

/// Le niveau d'une suite de coups (dB) a l'instant t (s) : huit coups qui
/// s'eteignent en 90 ms, un toutes les 250 ms.
fn hits(t: f64) -> f64 {
    const H: [f64; 8] = [1.0, 0.6, 0.85, 0.5, 1.0, 0.7, 0.9, 0.55];
    let mut env = 0.0;
    for (k, h) in H.iter().enumerate() {
        let dt = t - k as f64 * 0.25;
        if dt >= 0.0 {
            env += h * (-dt / 0.09).exp();
        }
    }
    (-48.0 + 46.0 * env.min(1.0)).min(-2.0)
}

/// La largeur en colonnes des volets d'histoire (2 s).
const COLS: usize = 300;
const COL_MS: f64 = 2000.0 / COLS as f64;

/// La sortie du compresseur (dB) pour un niveau de detecteur `lev` : le gain
/// qu'il applique en regime etabli (`cpv_comp_gain` : le `computer`, le
/// makeup, le Mix parallele).
pub(crate) fn comp_out(v: &[f64; MAXP], lev: f64) -> f64 {
    let (t, r, knee, mk, mx) = (v[0], v[1].max(1.0), v[4], v[5], v[6] / 100.0);
    lev + to_db((1.0 - mx) + mx * amp(comp_gr(lev, t, r, knee) + mk))
}

fn compressor(i: &In) -> Vec<Pane> {
    let v = &i.v;
    let (t, r, att, rel, knee) = (v[0], v[1].max(1.0), v[2], v[3], v[4]);
    let out = |lev: f64| comp_out(v, lev);
    let mut tf = Pane::square();
    let tx = ((t + 60.0) / 60.0) as f32;
    tf.vline(tx);
    tf.hline(yv(t, -60.0, 0.0));
    tf.refs.push(vec![(0.0, 1.0), (1.0, 0.0)]);
    tf.lines
        .push(curve(60, |x| yv(out(x * 60.0 - 60.0), -60.0, 0.0)));
    tf.dots.push((tx, yv(out(t), -60.0, 0.0), 2.4));
    tf.lab(format!("{r:.1}:1"), 0.0, true, At::Left, Tone::Dim);
    // L'histoire : des coups, la reduction lissee par l'attaque et le
    // relachement (une colonne = 6,7 ms).
    let mut h = Pane::flex();
    for x in [0.25, 0.5, 0.75] {
        h.vline(x);
    }
    let mut gr = 0.0f64;
    let mut most = 0.0f64;
    let mut pts = Vec::with_capacity(COLS);
    for c in 0..COLS {
        let lv = hits(c as f64 * COL_MS / 1000.0);
        let target = -comp_gr(lv, t, r, knee);
        let tc = if target > gr { att } else { rel };
        gr += (target - gr) * (1.0 - (-COL_MS / tc.max(0.01)).exp());
        most = most.max(gr);
        if c % 3 == 0 {
            let hh = ((lv + 60.0) / 60.0 * 0.93) as f32;
            h.bars2.push(rect(
                c as f32 / COLS as f32,
                1.0 - hh,
                2.0 / COLS as f32,
                hh,
            ));
        }
        pts.push((
            c as f32 / COLS as f32,
            ((2.0 + gr * 2.2) / 60.0).min(1.0) as f32,
        ));
    }
    h.marks.push(pts);
    h.lab("GR", 0.0, true, At::Left, Tone::Dim);
    h.lab(format!("-{most:.1} dB"), 1.0, true, At::Right, Tone::Warm);
    // Le vu-metre : sa piste (la reduction vive se pose par-dessus).
    let mut m = Pane::px(10.0);
    m.bars2.push(rect(0.2, 0.0, 0.6, 1.0));
    vec![tf, h, m]
}

fn gate(i: &In) -> Vec<Pane> {
    let v = &i.v;
    let (thr, hyst, att, hold, rel, range) = (v[0], v[1], v[2], v[3], v[4], v[5]);
    let closed = |x: f64| {
        if range <= -79.9 { -200.0 } else { x + range }
    };
    let (lo, hi) = (-80.0, 0.0);
    let xo = |db: f64| ((db - lo) / (hi - lo)) as f32;
    let mut tf = Pane::square();
    tf.vline(xo(thr));
    tf.refs.push(vec![(0.0, 1.0), (1.0, 0.0)]);
    // Ferme sous le seuil, ouvert au-dessus ; il se referme plus bas
    // (l'hysteresis, en ambre).
    tf.lines.push(vec![
        (0.0, yv(closed(lo), lo, hi)),
        (xo(thr), yv(closed(thr), lo, hi)),
        (xo(thr), yv(thr, lo, hi)),
        (1.0, 0.0),
    ]);
    let tc = thr - hyst;
    tf.marks.push(vec![
        (xo(thr), yv(thr, lo, hi)),
        (xo(tc), yv(tc, lo, hi)),
        (xo(tc), yv(closed(tc), lo, hi)),
    ]);
    tf.mark_dash = true;
    // Des coups : il s'ouvre, tient, se referme vers la plage.
    let mut h = Pane::flex();
    h.lab(house::db(thr), 1.0, true, At::Right, Tone::Live);
    for x in [0.25, 0.5, 0.75] {
        h.vline(x);
    }
    let fl = if range <= -79.9 { 0.0 } else { amp(range) };
    let (mut g, mut open, mut held) = (fl, false, 0.0f64);
    let mut pts = Vec::with_capacity(COLS);
    for c in 0..COLS {
        let lv = hits(c as f64 * COL_MS / 1000.0) - 12.0;
        if lv > thr {
            open = true;
            held = hold;
        } else if open {
            if held > 0.0 {
                held -= COL_MS;
            } else if lv < tc {
                open = false;
            }
        }
        let tg = if open { 1.0 } else { fl };
        let tcst = if tg > g { att } else { rel };
        g += (tg - g) * (1.0 - (-COL_MS / tcst.max(0.01)).exp());
        if c % 3 == 0 {
            let hh = ((lv + 80.0) / 80.0 * 0.93).max(0.0) as f32;
            h.bars2.push(rect(
                c as f32 / COLS as f32,
                1.0 - hh,
                2.0 / COLS as f32,
                hh,
            ));
        }
        pts.push((c as f32 / COLS as f32, (0.95 - g * 0.85) as f32));
    }
    h.area.push(under(&pts, 0.95));
    h.lines.push(pts);
    vec![tf, h]
}

fn limiter(i: &In) -> Vec<Pane> {
    let v = &i.v;
    let (gin, ceil, rel) = (v[0], v[1], v[2]);
    let (lo, hi) = (-36.0, 6.0);
    let xo = |db: f64| ((db - lo) / (hi - lo)) as f32;
    let mut tf = Pane::square();
    tf.refs.push(vec![(0.0, 1.0), (1.0, 0.0)]);
    tf.lines.push(curve(60, |x| {
        yv((lo + x * (hi - lo) + gin).min(ceil), lo, hi)
    }));
    tf.marks
        .push(vec![(0.0, yv(ceil, lo, hi)), (1.0, yv(ceil, lo, hi))]);
    tf.mark_dash = true;
    tf.dots.push((xo(ceil - gin), yv(ceil, lo, hi), 2.4));
    // Des cretes : la reduction tenue, puis relachee (le temps de Release).
    let mut h = Pane::flex();
    for x in [0.25, 0.5, 0.75] {
        h.vline(x);
    }
    let a = 1.0 - (-COL_MS / rel.max(1.0)).exp();
    let (mut gr, mut most) = (0.0f64, 0.0f64);
    let mut pts = Vec::with_capacity(COLS);
    for c in 0..COLS {
        let pk = hits(c as f64 * COL_MS / 1000.0) + 4.0 + gin;
        let target = (pk - ceil).max(0.0);
        if target > gr {
            gr = target;
        } else {
            gr += (target - gr) * a;
        }
        most = most.max(gr);
        if c % 3 == 0 {
            let hh = ((pk + 48.0) / 60.0 * 0.93).clamp(0.0, 1.0) as f32;
            h.bars2.push(rect(
                c as f32 / COLS as f32,
                1.0 - hh,
                2.0 / COLS as f32,
                hh,
            ));
        }
        pts.push((
            c as f32 / COLS as f32,
            ((2.0 + gr * 2.2) / 60.0).min(1.0) as f32,
        ));
    }
    h.marks.push(pts);
    h.lab(
        format!("GR \u{00b7} {}", house::db(ceil)),
        0.0,
        true,
        At::Left,
        Tone::Dim,
    );
    h.lab(format!("-{most:.1} dB"), 1.0, true, At::Right, Tone::Warm);
    vec![tf, h]
}

fn transient(i: &In) -> Vec<Pane> {
    let v = &i.v;
    let (aa, ss, speed, out, mx, pump) = (
        v[0] / 100.0,
        v[1] / 100.0,
        v[2] / 100.0,
        amp(v[3]),
        v[4] / 100.0,
        v[5] / 100.0,
    );
    // Deux coups de batterie (une attaque nette, une queue de 80 ms), passes
    // par les trois enveloppes du JSFX, a 8 kHz.
    const SRS: f64 = 8000.0;
    let q = 0.001 * SRS;
    let c = |ms: f64| 1.0 - (-1.0 / (ms * q)).exp();
    let (afa, fre) = (c(0.5), c(20.0));
    let asl = c(10.0 + 40.0 * (1.0 - speed));
    let lre = c(100.0 + 400.0 * (1.0 - speed));
    let (pea, per) = (c(2.0), c(60.0 + 240.0 * (1.0 - speed)));
    let mut pe = 0.0f64;
    let n = (0.4 * SRS) as usize;
    let (mut ef, mut es, mut el) = (0.0f64, 0.0f64, 0.0f64);
    let mut inp = Vec::with_capacity(COLS);
    let mut outp = Vec::with_capacity(COLS);
    let every = n / COLS;
    for s in 0..n {
        let t = s as f64 / SRS;
        let mut a = 0.0;
        for (t0, h) in [(0.04, 0.8), (0.22, 0.6)] {
            if t >= t0 {
                a += h * (-(t - t0) / 0.08).exp();
            }
        }
        let p = a * a;
        ef += (p - ef) * if p > ef { afa } else { fre };
        es += (p - es) * if p > es { asl } else { fre };
        el += (p - el) * if p > el { afa } else { lre };
        let tr = if ef > 1e-12 {
            (1.0 - es / ef).max(0.0)
        } else {
            0.0
        };
        let su = if el > 1e-12 {
            (1.0 - ef / el).max(0.0)
        } else {
            0.0
        };
        let ga = if aa >= 0.0 {
            1.0 + 7.0 * aa * tr
        } else {
            1.0 + aa * tr
        };
        let gs = if ss >= 0.0 {
            1.0 + 7.0 * ss * su
        } else {
            1.0 + ss * su
        };
        pe += (tr - pe) * if tr > pe { pea } else { per };
        let gp = 1.0 - pump * (pe - tr).max(0.0);
        let g = (ga * gs * gp * out).min((2.0 / (ef + 1e-6).sqrt()).clamp(4.0, 8.0));
        let o = a * ((1.0 - mx) + mx * g);
        if s % every.max(1) == 0 {
            let x = s as f32 / n as f32;
            inp.push((x, (1.0 - a / 2.0) as f32));
            outp.push((x, (1.0 - o / 2.0).max(0.0) as f32));
        }
    }
    let mut p = Pane::flex();
    p.hline(0.5);
    p.area.push(under(&inp, 1.0));
    p.refs.push(inp);
    p.lines.push(outp);
    vec![p]
}

// ---------------------------------------------------------------------------
// La distorsion

/// Les quatre courbes de la distorsion, melangees par la forme (0..3).
fn dist_curve(x: f64, m: f64) -> f64 {
    let w0 = (1.0 - m).max(0.0);
    let w1 = if m <= 1.0 { m } else { (2.0 - m).max(0.0) };
    let w2 = if m <= 1.0 {
        0.0
    } else if m <= 2.0 {
        m - 1.0
    } else {
        3.0 - m
    };
    let w3 = (m - 2.0).max(0.0);
    let mut y = w0 * sat(x) + w1 * x.clamp(-1.0, 1.0);
    y += w2
        * if x >= 0.0 {
            sat(x)
        } else {
            1.3 * sat(x * 0.769_230_769_2)
        };
    if w3 > 0.0 {
        let u = (x + 1.0) * 0.25;
        let u = u - u.floor();
        y += w3 * (1.0 - 4.0 * (u - 0.5).abs());
    }
    y
}

fn distortion(i: &In) -> Vec<Pane> {
    let v = &i.v;
    let (dg, m, b, tone, og, mx) = (
        amp(v[0]),
        v[1].clamp(0.0, 3.0),
        v[2] / 100.0 * 0.5,
        v[3],
        amp(v[4]),
        v[5] / 100.0,
    );
    let shaped = |x: f64| (dist_curve(x * dg + b, m) - dist_curve(b, m)) * og;
    let mut tf = Pane::square();
    tf.hline(0.5);
    tf.vline(0.5);
    tf.refs.push(vec![(0.0, 0.95), (1.0, 0.05)]);
    tf.lines.push(curve(60, |x| {
        let u = x * 2.0 - 1.0;
        (0.5 - (mx * shaped(u) + (1.0 - mx) * u) * 0.45).clamp(0.0, 1.0) as f32
    }));
    // Un sinus de 150 Hz par la courbe, le filtre de continu et Tone, a
    // 48 kHz (deux periodes d'avance, deux montrees).
    let mut w = Pane::flex();
    w.hline(0.5);
    for x in [0.25, 0.5, 0.75] {
        w.vline(x);
    }
    let f = 150.0;
    let per = (SR / f) as usize;
    let (ta, dcr) = (pole(tone), 1.0 - 2.0 * PI * 20.0 / SR);
    let (mut dcx, mut dcy, mut tl) = (0.0, 0.0, 0.0);
    let mut inp = Vec::with_capacity(COLS + 1);
    let mut outp = Vec::with_capacity(COLS + 1);
    for s in 0..4 * per {
        let x = 0.9 * (2.0 * PI * f * s as f64 / SR).sin();
        let y = shaped(x);
        dcy = y - dcx + dcr * dcy;
        dcx = y;
        tl += ta * (dcy - tl);
        let o = x + mx * (tl - x);
        if s >= 2 * per && (s - 2 * per) % (2 * per / COLS).max(1) == 0 {
            let t = (s - 2 * per) as f32 / (2 * per) as f32;
            inp.push((t, (0.5 - x * 0.45) as f32));
            outp.push((t, (0.5 - o * 0.45).clamp(0.0, 1.0) as f32));
        }
    }
    w.refs.push(inp);
    w.lines.push(outp);
    w.lab(
        house::text(Kind::Distortion, 1, m),
        0.0,
        true,
        At::Left,
        Tone::Dim,
    );
    vec![tf, w]
}

/// Une contremarche par unite, large de deux cinquiemes (le `stair` du JSFX).
fn stair(v: f64) -> f64 {
    let j = v.floor();
    j + 0.5 + ((v - j - 0.5) * 2.5).clamp(-0.5, 0.5)
}

/// Les six courbes du Shaper, melangees par `m` (0..5) : le `curve` du JSFX.
pub(crate) fn shaper_curve(x: f64, m: f64) -> f64 {
    let near = |c: f64| (1.0 - (m - c).abs()).max(0.0);
    let u = (x + 1.0) * 0.25;
    let t = 1.0 - 4.0 * (u - u.floor() - 0.5).abs();
    near(0.0) * sat(x)
        + near(1.0) * x.clamp(-1.0, 1.0)
        + near(2.0) * t
        + near(3.0) * (PI * 0.5 * x).sin()
        + near(4.0) * (0.15 * t + t.signum() * 0.85 / 3.0 * stair(3.0 * t.abs()))
        + near(5.0) * t.abs()
}

fn shaper(i: &In) -> Vec<Pane> {
    let v = &i.v;
    let (dg, m, b, tone, mx) = (
        0.5 * amp(v[0]),
        v[1].clamp(0.0, 5.0),
        v[2] / 100.0,
        v[3],
        v[4] / 100.0,
    );
    let rest = shaper_curve(b, m);
    // La courbe elle-meme, pour une onde ramenee a sa crete.
    let mut tf = Pane::square();
    tf.hline(0.5);
    tf.vline(0.5);
    tf.refs.push(vec![(0.0, 0.95), (1.0, 0.05)]);
    tf.lines.push(curve(240, |x| {
        let u = x * 2.0 - 1.0;
        let y = shaper_curve(u * dg + b, m);
        (0.5 - (mx * y + (1.0 - mx) * u) * 0.45).clamp(0.0, 1.0) as f32
    }));
    // Un sinus, a volume egal : le repos retranche, Tone, la meme force.
    let mut w = Pane::flex();
    w.hline(0.5);
    for x in [0.25, 0.5, 0.75] {
        w.vline(x);
    }
    let f = 150.0;
    let per = (SR / f) as usize;
    let sine = |s: usize| (2.0 * PI * f * s as f64 / SR).sin();
    let (a1, a2, a3) = svf_coef(tone, std::f64::consts::SQRT_2);
    let mut st = [0.0; 2];
    let raw: Vec<f64> = (0..4 * per)
        .map(|s| shaper_curve(sine(s) * dg + b, m) - rest)
        .collect();
    let dc = raw[..per].iter().sum::<f64>() / per as f64;
    let out: Vec<f64> = raw
        .iter()
        .map(|y| svf(y - dc, &mut st, a1, a2, a3).1)
        .collect();
    let force = raw[..per].iter().map(|y| (y - dc).powi(2)).sum::<f64>() / per as f64;
    let og = 0.64 / force.max(0.0004).sqrt();
    let mut inp = Vec::with_capacity(COLS + 1);
    let mut outp = Vec::with_capacity(COLS + 1);
    for s in (2 * per..4 * per).step_by((2 * per / COLS).max(1)) {
        let t = (s - 2 * per) as f32 / (2 * per) as f32;
        let x = 0.9 * sine(s);
        let o = x + mx * (out[s] * og - x);
        inp.push((t, (0.5 - x * 0.33) as f32));
        outp.push((t, (0.5 - o * 0.33).clamp(0.02, 0.98) as f32));
    }
    w.refs.push(inp);
    w.lines.push(outp);
    w.lab(
        house::text(Kind::Shaper, 1, m),
        0.0,
        true,
        At::Left,
        Tone::Dim,
    );
    vec![tf, w]
}

fn lofi(i: &In) -> Vec<Pane> {
    let v = &i.v;
    let age = v[0] / 100.0;
    let (wow, flu, hiss, crk, lbw, drv, mx) = (
        v[1] / 100.0,
        v[2] / 100.0,
        v[3] / 100.0,
        v[4] / 100.0,
        v[5].max(1.0).ln(),
        v[6] / 100.0,
        v[7] / 100.0,
    );
    let dr = drv * age;
    let mut tf = Pane::square();
    tf.hline(0.5);
    tf.vline(0.5);
    tf.refs.push(vec![(0.0, 0.95), (1.0, 0.05)]);
    tf.lines.push(curve(60, |x| {
        let u = x * 2.0 - 1.0;
        let y = u + dr * (sat(u * (1.0 + 4.0 * dr)) - u);
        (0.5 - (u + mx * (y - u)) * 0.45).clamp(0.0, 1.0) as f32
    }));
    // La bande passante (Butterworth, de 20 kHz vers Bandwidth selon Age),
    // le souffle, les craquements.
    let bw = (0.45 * SR).min((9.903_487_552_536_127 + age * (lbw - 9.903_487_552_536_127)).exp());
    let (top, bot) = (12.0, -60.0);
    let mut r = Pane::flex();
    for f in [100.0, 1000.0, 10_000.0] {
        r.vline(fx(f));
    }
    r.hline(yv(0.0, bot, top));
    let tb = (PI * bw / SR).tan();
    let line = curve(150, |x| {
        let w = (PI * xf(x).min(0.499 * SR) / SR).tan() / tb;
        let h = 1.0 / (1.0 + w.powi(4)).sqrt();
        yv(to_db((1.0 - mx) + mx * h), bot, top)
    });
    r.area.push(under(&line, 1.0));
    r.lines.push(line);
    let hamp = hiss * age * 0.03;
    if hamp > 0.0 {
        let y = yv(to_db(0.577 * hamp * mx), bot, top);
        r.marks.push(vec![(0.0, y), (1.0, y)]);
        r.mark_dash = true;
    }
    let camp = crk * age * 0.4 * mx;
    if camp > 0.0 {
        let mut rng = Rng(7);
        let n = (crk * age * 24.0).ceil() as usize;
        for _ in 0..n {
            let x = rng.next() as f32;
            let h = (camp * (0.4 + 0.6 * rng.next())).min(1.0) as f32;
            r.warm.push(rect(x, 1.0 - h * 0.6, 0.004, h * 0.6));
        }
    }
    r.lab(
        format!(
            "Wow {} \u{00b7} Flutter {}",
            house::ms(wow * age * 3.0),
            house::ms(flu * age * 0.25)
        ),
        0.0,
        false,
        At::Left,
        Tone::Dim,
    );
    r.lab(house::hz(bw), 1.0, true, At::Right, Tone::Live);
    vec![tf, r]
}

fn bitcrusher(i: &In) -> Vec<Pane> {
    let v = &i.v;
    let (bits, rate, jit, mx, sm) = (v[0], v[1], v[2] / 100.0, v[3] / 100.0, v[4] / 100.0);
    let q = ((bits - 1.0) * std::f64::consts::LN_2).exp();
    let step = (rate / SR).min(1.0);
    let (a1, a2, a3) = svf_coef((0.45 * SR).min(0.45 * rate), std::f64::consts::SQRT_2);
    let (mut s_in, mut s_out) = ([0.0; 2], [0.0; 2]);
    let (mut ph, mut hl) = (1.0f64, 0.0f64);
    let mut rng = Rng(12_345);
    // Un sinus de 250 Hz : 4 ms montrees apres 8 ms.
    let f = 250.0;
    let n = (0.004 * SR) as usize;
    let mut inp = Vec::with_capacity(n);
    let mut outp = Vec::with_capacity(n);
    for s in 0..3 * n {
        let x = 0.9 * (2.0 * PI * f * s as f64 / SR).sin();
        let xl = x + sm * (svf(x, &mut s_in, a1, a2, a3).1 - x);
        ph += step;
        if ph >= 1.0 {
            ph -= 1.0 + jit * rng.next() * 0.9;
            hl = (xl * q + 0.5).floor() / q;
        }
        let yl = hl + sm * (svf(hl, &mut s_out, a1, a2, a3).1 - hl);
        let o = x + mx * (yl - x);
        if s >= 2 * n {
            let t = (s - 2 * n) as f32 / n as f32;
            inp.push((t, (0.5 - x * 0.45) as f32));
            outp.push((t, (0.5 - o * 0.45).clamp(0.0, 1.0) as f32));
        }
    }
    let mut p = Pane::flex();
    p.hline(0.5);
    p.refs.push(inp);
    p.lines.push(outp);
    p.lab(
        format!("{bits:.1} bit \u{00b7} {}", house::hz(rate)),
        0.0,
        true,
        At::Left,
        Tone::Live,
    );
    vec![p]
}

fn phasedist(i: &In) -> Vec<Pane> {
    let v = &i.v;
    let c = |k: usize| v[k] / 100.0;
    let (drive, tone, bias, spr, mx, norm) = (c(0), v[1], c(2), c(3), c(4), c(5));
    // Un sinus de 220 Hz : le retard que le signal lui-meme fait varier,
    // y(t) = x(t - d(t)) (le retard de base retranche). Stereo tourne la voie
    // droite par un passe-tout ; elle est dessinee derriere.
    let f = 220.0;
    let ta = pole(tone);
    let dev = drive * (0.5 + 0.5 * drive) * 0.004 / (1.0 + 0.5 * bias.abs());
    let gn = 0.9f64.powf(-norm);
    let (st, ct) = (spr * PI).sin_cos();
    let tn = (PI * 300.0 / SR).tan();
    let ap = (tn - 1.0) / (tn + 1.0);
    let per = (SR / f) as usize;
    let (mut m1, mut ml, mut ax, mut ay) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    let mut inp = Vec::with_capacity(COLS + 1);
    let mut outs = [Vec::with_capacity(COLS + 1), Vec::with_capacity(COLS + 1)];
    for s in 0..4 * per {
        let t = s as f64 / SR;
        let x = 0.9 * (2.0 * PI * f * t).sin();
        m1 += ta * (x - m1);
        ml += ta * (m1 - ml);
        let q = 1.25 * sat(0.8 * ml * gn);
        ay = ap * q + ax - ap * ay;
        ax = q;
        if s < 2 * per || (s - 2 * per) % (2 * per / COLS).max(1) != 0 {
            continue;
        }
        let u = (s - 2 * per) as f32 / (2 * per) as f32;
        inp.push((u, (0.5 - x * 0.45) as f32));
        for (q, out) in [q, ct * q + st * ay].into_iter().zip(&mut outs) {
            let d = (dev * (q + bias * q.abs())).clamp(-0.0044, 0.0064);
            let y = 0.9 * (2.0 * PI * f * (t - d)).sin();
            out.push((u, (0.5 - (x + mx * (y - x)) * 0.45) as f32));
        }
    }
    let mut p = Pane::flex();
    p.hline(0.5);
    for x in [0.25, 0.5, 0.75] {
        p.vline(x);
    }
    p.refs.push(inp);
    let [left, right] = outs;
    if spr > 0.005 {
        p.dims.push(right);
    }
    p.lines.push(left);
    vec![p]
}

fn slew(i: &In) -> Vec<Pane> {
    let v = &i.v;
    let up = 2.0 / (v[0] * 0.001 * SR);
    let dn = 2.0 / (v[1] * 0.001 * SR);
    let mx = v[2] / 100.0;
    // Un carre de 25 Hz : une periode d'avance, une montree (40 ms).
    let per = (SR / 25.0) as usize;
    let mut y = 0.0f64;
    let mut inp = Vec::with_capacity(COLS + 1);
    let mut outp = Vec::with_capacity(COLS + 1);
    for s in 0..2 * per {
        let x = if (s % per) < per / 2 { 0.8 } else { -0.8 };
        y += (x - y).clamp(-dn, up);
        let o = x + mx * (y - x);
        if s >= per && (s - per) % (per / COLS).max(1) == 0 {
            let t = (s - per) as f32 / per as f32;
            inp.push((t, (0.5 - x * 0.5) as f32));
            outp.push((t, (0.5 - o * 0.5) as f32));
        }
    }
    let mut p = Pane::flex();
    p.hline(0.5);
    p.refs.push(inp);
    p.lines.push(outp);
    p.lab(
        format!("\u{2191} {}  \u{2193} {}", house::ms(v[0]), house::ms(v[1])),
        1.0,
        true,
        At::Right,
        Tone::Live,
    );
    vec![p]
}

// ---------------------------------------------------------------------------
// Les retards

fn delay(i: &In) -> Vec<Pane> {
    let v = &i.v;
    let ms = synced_ms(v[1], &house::DELAY_BEATS, v[0], i.tempo).clamp(0.05, 2000.0);
    let (fb, pp, mx) = (v[2] / 100.0, v[5] / 100.0, v[6] / 100.0);
    // La boucle a 1 kHz : passe-bas (Tone), passe-haut (Low Cut).
    let w = omega(1000.0);
    let lp = onepole(pole(v[3]), w);
    let hp = C(1.0, 0.0).sub(onepole(pole(v[4]), w));
    let g = fb * lp.mul(hp).abs();
    let q = 1.0 - pp;
    let mut p = Pane::flex();
    p.hline(0.5);
    for x in [0.25, 0.5, 0.75] {
        p.vline(x);
    }
    // Le direct.
    let dry = (1.0 - mx) as f32 * 0.43;
    p.bars2.push(rect(0.006, 0.5 - dry, 0.01, 2.0 * dry));
    // Les echos : l'entree part a gauche, le feedback se croise.
    let (mut l, mut r) = (1.0f64, q);
    let mut first = None;
    for n in 1..64 {
        let t = n as f64 * ms;
        if t >= 2000.0 {
            break;
        }
        let (al, ar) = (mx * l, mx * r);
        if al.max(ar) < 0.012 {
            break;
        }
        let x = (t / 2000.0) as f32;
        first.get_or_insert(x);
        let (hl, hr) = ((al * 0.43) as f32, (ar * 0.43) as f32);
        p.bars.push(rect(x - 0.005, 0.5 - hl, 0.01, hl));
        p.bars.push(rect(x - 0.005, 0.5, 0.01, hr));
        let (nl, nr) = (g * (q * l + pp * r), g * (q * r + pp * l));
        l = nl;
        r = nr;
    }
    p.lab("L", 0.0, true, At::Left, Tone::Dim);
    p.lab("R", 0.0, false, At::Left, Tone::Dim);
    let txt = if v[1].round() > 0.0 {
        format!(
            "{} \u{00b7} {}",
            house::text(Kind::Delay, 1, v[1]),
            house::ms(ms)
        )
    } else {
        house::ms(ms)
    };
    p.lab(txt, first.unwrap_or(0.0), true, At::Mark, Tone::Live);
    vec![p]
}

/// Les longueurs de base des huit lignes de la reverbe (ms).
const REV_LINES: [f64; 8] = [31.7, 37.1, 41.9, 47.3, 53.1, 59.3, 67.7, 73.1];

fn reverb(i: &In) -> Vec<Pane> {
    let v = &i.v;
    let (size, t60, damp, pre, width, mx) = (
        v[0] / 100.0,
        v[1].max(0.05),
        v[2],
        v[3],
        v[4] / 100.0,
        v[5] / 100.0,
    );
    let span = 4000.0;
    let x = |t: f64| (t / span) as f32;
    let scl = 0.25 + 0.75 * size;
    let wet = 0.35 + 0.65 * mx;
    let mut p = Pane::flex();
    for g in [0.25, 0.5, 0.75] {
        p.vline(g);
    }
    p.hline(0.97);
    p.bars2.push(rect(0.003, 0.07, 0.01, 0.9));
    // Les premieres arrivees : chaque ligne a pre-retard + sa longueur.
    let mut t0 = f64::MAX;
    for (k, l) in REV_LINES.iter().enumerate() {
        let d = l * scl;
        t0 = t0.min(pre + d);
        let h = ((0.85 - k as f64 * 0.06) * wet * (-6.907_755 * d / (t60 * 1000.0)).exp()) as f32;
        p.bars
            .push(rect(x(pre + d) - 0.003, 0.97 - h * 0.9, 0.006, h * 0.9));
    }
    // La queue : -60 dB en Decay ; l'aigu (8 kHz) plus vite, d'autant que
    // Damping est bas (le passe-bas de chaque ligne a chaque passage).
    let mean = REV_LINES.iter().sum::<f64>() / 8.0 * scl;
    let loss = -to_db(onepole(pole(damp), omega(8000.0)).abs());
    let t60_hf = 60.0 * mean / (60.0 * mean / (t60 * 1000.0) + loss) / 1000.0;
    let ts = pre + REV_LINES[7] * scl;
    let mut top = Vec::new();
    let mut env = Vec::new();
    let mut hf = Vec::new();
    for c in 0..=COLS {
        let t = c as f64 / COLS as f64 * span;
        if t < ts {
            continue;
        }
        let e = (-6.907_755 * (t - ts) / (t60 * 1000.0)).exp() * wet * 0.8;
        let noise = {
            let z = (c as f64 * 12.9898).sin() * 43_758.545_3;
            z - z.floor()
        };
        let xx = c as f32 / COLS as f32;
        top.push((xx, (0.97 - e * (0.55 + 0.45 * noise) * 0.9) as f32));
        env.push((xx, (0.97 - e * 0.9) as f32));
        let eh = (-6.907_755 * (t - ts) / (t60_hf * 1000.0).max(1.0)).exp() * wet * 0.8;
        hf.push((xx, (0.97 - eh * 0.9) as f32));
    }
    if !top.is_empty() {
        p.area.push(under(&top, 0.97));
    }
    p.lines.push(env);
    p.marks.push(hf);
    p.mark_dash = true;
    p.lab(format!("{t60:.1} s"), 1.0, true, At::Right, Tone::Live);
    p.lab("Damping", 1.0, false, At::Right, Tone::Warm);
    let _ = t0;
    // La largeur de la queue.
    let mut wp = Pane::px(44.0);
    wp.vline(0.5);
    let ww = (width * 0.82) as f32;
    wp.bars.push(rect(0.5 - ww / 2.0, 0.45, ww, 0.1));
    wp.lab("L", 0.0, true, At::Left, Tone::Dim);
    wp.lab("R", 1.0, true, At::Right, Tone::Dim);
    vec![p, wp]
}

fn haas(i: &In) -> Vec<Pane> {
    let v = &i.v;
    let (dly, side, mx) = (v[0], v[1] / 100.0, v[2] / 100.0);
    let dl = (-side).max(0.0) * dly;
    let dr = side.max(0.0) * dly;
    let span = 30.0;
    let x = |t: f64| (t / span).clamp(0.0, 1.0) as f32;
    let mut p = Pane::flex();
    p.hline(0.5);
    for g in [10.0, 20.0] {
        p.vline(x(g));
    }
    // Une voie au direct ; l'autre, son direct (1 - Mix) et son retard (Mix).
    for (d, top) in [(dl, true), (dr, false)] {
        let put = |p: &mut Pane, t: f64, a: f64, lit: bool| {
            let h = (a * 0.43) as f32;
            let y = if top { 0.5 - h } else { 0.5 };
            let r = rect(x(t), y, 0.012, h);
            if lit {
                p.bars.push(r);
            } else {
                p.bars2.push(r);
            }
        };
        if d < 0.01 {
            put(&mut p, 0.0, 1.0, true);
        } else {
            put(&mut p, 0.0, 1.0 - mx, false);
            put(&mut p, d, mx, true);
        }
    }
    p.lab("L", 1.0, true, At::Right, Tone::Dim);
    p.lab("R", 1.0, false, At::Right, Tone::Dim);
    let (d, s) = if dr > dl { (dr, "R") } else { (dl, "L") };
    if d >= 0.01 {
        p.lab(
            format!("{s} +{}", house::ms(d)),
            x(d),
            dr <= dl,
            At::Mark,
            Tone::Live,
        );
    }
    vec![p]
}

// ---------------------------------------------------------------------------
// Les modulations

/// La reponse d'une ligne a retard `d` (echantillons) reinjectee de `fb`,
/// melangee au direct (chorus, flanger) : (1 - Mix) + Mix z^-D / (1 - fb z^-D).
fn comb_resp(d: f64, fb: f64, mx: f64, f: f64) -> f64 {
    let z = C::ejw(omega(f) * d);
    let wet = z.div(C(1.0, 0.0).sub(z.k(fb)));
    to_db(C(1.0 - mx, 0.0).add(wet.k(mx)).abs())
}

/// Un volet de reponse (dB sur [bot, top]) d'une fonction de la frequence.
fn resp_pane(top: f64, bot: f64, n: usize, f: impl Fn(f64) -> f64) -> Pane {
    let mut p = Pane::flex();
    freq_grid(&mut p);
    p.hline(yv(0.0, bot, top));
    let line = curve(n, |x| yv(f(xf(x)), bot, top));
    p.area.push(under(&line, 1.0));
    p.lines.push(line);
    p
}

/// Une reponse dense (un peigne, des resonances) : `n` colonnes, chacune le
/// plus haut et le plus bas de `k` frequences prises dedans. Les dents
/// serrees de l'aigu deviennent une bande pleine (c'est ce qu'on entend),
/// jamais un repliement du dessin. Rend (le haut, l'aire entre les deux).
fn dense(n: usize, k: usize, top: f64, bot: f64, f: impl Fn(f64) -> f64) -> (Vec<P>, Vec<P>) {
    let mut hi = Vec::with_capacity(n + 1);
    let mut lo = Vec::with_capacity(n + 1);
    for j in 0..=n {
        let (mut a, mut b) = (f64::MIN, f64::MAX);
        for q in 0..k {
            let x = (j as f64 + (q as f64 / k as f64) - 0.5).clamp(0.0, n as f64) / n as f64;
            let db = f(xf(x));
            a = a.max(db);
            b = b.min(db);
        }
        let x = j as f32 / n as f32;
        hi.push((x, yv(a, bot, top)));
        lo.push((x, yv(b, bot, top)));
    }
    let mut area = hi.clone();
    area.extend(lo.iter().rev());
    (hi, area)
}

/// Un volet de reponse dense.
fn dense_pane(top: f64, bot: f64, f: impl Fn(f64) -> f64) -> Pane {
    let mut p = Pane::flex();
    freq_grid(&mut p);
    p.hline(yv(0.0, bot, top));
    let (hi, area) = dense(240, 10, top, bot, f);
    p.area.push(area);
    p.lines.push(hi);
    p
}

/// Le balayage de deux voies d'un LFO sur deux periodes : (x, valeur) par
/// voie ; `y` met la valeur dans le volet.
fn sweep(
    l: impl Fn(f64) -> f64,
    r: impl Fn(f64) -> f64,
    y: impl Fn(f64) -> f32,
) -> (Vec<P>, Vec<P>) {
    let a = curve(COLS, |x| y(l(x * 2.0)));
    let b = curve(COLS, |x| y(r(x * 2.0)));
    (a, b)
}

fn chorus(i: &In) -> Vec<Pane> {
    let v = &i.v;
    let (rate, depth, base, fb, spr, mx) = (
        v[0],
        v[1] / 100.0,
        v[2],
        v[3] / 100.0,
        v[4] / 100.0,
        v[5] / 100.0,
    );
    let amp_ms = (5.0 * depth).min(base - 1.0).max(0.0);
    let d = |ph: f64| (base + amp_ms * psin(ph)).max(3.0 / SR * 1000.0);
    let (l, r) = sweep(d, |ph| d(ph + 0.25 + spr * 0.5), |ms| yv(ms, 0.0, 36.0));
    let mut s = Pane::flex();
    for g in [10.0, 20.0, 30.0] {
        s.hline(yv(g, 0.0, 36.0));
    }
    let (y0, y1) = (yv(base + amp_ms, 0.0, 36.0), yv(base - amp_ms, 0.0, 36.0));
    s.area
        .push(vec![(0.0, y0), (1.0, y0), (1.0, y1), (0.0, y1)]);
    s.dims.push(r);
    s.lines.push(l);
    s.lab(house::hz(rate), 1.0, true, At::Right, Tone::Live);
    s.lab(
        format!("{:.1}\u{2013}{:.1} ms", base - amp_ms, base + amp_ms),
        0.0,
        false,
        At::Left,
        Tone::Dim,
    );
    let rp = dense_pane(12.0, -36.0, |f| comb_resp(base * 0.001 * SR, fb, mx, f));
    vec![s, rp]
}

fn flanger(i: &In) -> Vec<Pane> {
    let v = &i.v;
    let (rate, depth, base, fb, spr, mx) = (
        v[0],
        v[1] / 100.0,
        v[2],
        v[3] / 100.0,
        v[4] / 100.0,
        v[5] / 100.0,
    );
    let am = base * 0.9 * depth;
    let d = |ph: f64| (base + am * psin(ph)).max(3.0 / SR * 1000.0);
    // Le retard en log, de 0,05 a 20 ms.
    let ylog = |ms: f64| (1.0 - (ms / 0.05).ln() / 400f64.ln()).clamp(0.0, 1.0) as f32;
    let (l, r) = sweep(d, |ph| d(ph + spr * 0.5), ylog);
    let mut s = Pane::flex();
    for g in [0.5, 2.0, 8.0] {
        s.hline(ylog(g));
    }
    s.dims.push(r);
    s.lines.push(l);
    s.lab(house::hz(rate), 1.0, true, At::Right, Tone::Live);
    let rp = dense_pane(18.0, -36.0, |f| comb_resp(base * 0.001 * SR, fb, mx, f));
    vec![s, rp]
}

/// Les retards des quatre voix de l'Ensemble (x la base).
const ENS_VB: [f64; 4] = [1.0, 1.13, 0.89, 1.27];
const ENS_O1: [f64; 4] = [0.0, 0.25, 0.5, 0.75];
const ENS_O2: [f64; 4] = [0.0, 0.5, 0.25, 0.75];

fn ensemble(i: &In) -> Vec<Pane> {
    let v = &i.v;
    let (rate, depth, base, spr, mx) = (v[0], v[1] / 100.0, v[2], v[3] / 100.0, v[4] / 100.0);
    let am = (4.0 * depth).min(base * 0.8);
    let voice = |k: usize, ph: f64| {
        (base * ENS_VB[k] + am * (0.7 * psin(ph + ENS_O1[k]) + 0.3 * psin(ph * 0.37 + ENS_O2[k])))
            .max(3.0 / SR * 1000.0)
    };
    let mut s = Pane::flex();
    for g in [10.0, 20.0, 30.0, 40.0] {
        s.hline(yv(g, 0.0, 45.0));
    }
    for k in 0..4 {
        let c = curve(COLS, |x| yv(voice(k, x * 2.0), 0.0, 45.0));
        if k % 2 == 0 {
            s.lines.push(c);
        } else {
            s.dims.push(c);
        }
    }
    s.lab(house::hz(rate), 1.0, true, At::Right, Tone::Live);
    // La voie gauche : les voix 1 et 3 (pa), 2 et 4 (pb), au repos.
    let (pa, pb) = (0.5 + 0.5 * spr, 0.5 - 0.5 * spr);
    let rp = dense_pane(12.0, -36.0, |f| {
        let w = omega(f);
        let mut wet = C(0.0, 0.0);
        for (k, vb) in ENS_VB.iter().enumerate() {
            let g = if k % 2 == 0 { pa } else { pb };
            wet = wet.add(C::ejw(w * base * vb * 0.001 * SR).k(g));
        }
        to_db(C(1.0 - mx, 0.0).add(wet.k(mx)).abs())
    });
    vec![s, rp]
}

fn phaser(i: &In) -> Vec<Pane> {
    let v = &i.v;
    let (rate, depth, center, fb, stages, spr, mx) = (
        v[0],
        v[1] / 100.0,
        v[2],
        v[3] / 100.0,
        v[4].clamp(2.0, 12.0),
        v[5] / 100.0,
        v[6] / 100.0,
    );
    let k = depth * 2.5 * std::f64::consts::LN_2;
    let f = |ph: f64| (center * (k * (2.0 * PI * ph).sin()).exp()).clamp(20.0, 0.45 * SR);
    let yf = |hz: f64| 1.0 - fx(hz).clamp(0.0, 1.0);
    let (l, r) = sweep(f, |ph| f(ph + spr * 0.5), yf);
    let mut s = Pane::flex();
    for g in [100.0, 1000.0, 10_000.0] {
        s.hline(yf(g));
    }
    let (y0, y1) = (yf(f(0.75)), yf(f(0.25)));
    s.area
        .push(vec![(0.0, y1), (1.0, y1), (1.0, y0), (0.0, y0)]);
    s.dims.push(r);
    s.lines.push(l);
    s.lab(house::hz(rate), 1.0, true, At::Right, Tone::Live);
    // Les encoches a la frequence centrale : la chaine de passe-tout
    // (prises paires melangees selon Stages), la boucle, le Mix.
    let st2 = stages * 0.5;
    let lo = st2.floor();
    let fr = st2 - lo;
    let (n_lo, n_hi) = (2.0 * lo, 2.0 * (lo + 1.0));
    let c = {
        let t = (PI * center.clamp(20.0, 0.45 * SR) / SR).tan();
        (t - 1.0) / (t + 1.0)
    };
    let rp = resp_pane(12.0, -36.0, 240, |hz| {
        let z = C::ejw(omega(hz));
        // Un etage : (c + z^-1) / (1 + c z^-1).
        let a = C(c, 0.0).add(z).div(C(1.0, 0.0).add(z.k(c)));
        let pow = |n: f64| {
            let mut acc = C(1.0, 0.0);
            for _ in 0..n as usize {
                acc = acc.mul(a);
            }
            acc
        };
        let chain = pow(n_lo).k(1.0 - fr).add(pow(n_hi.min(12.0)).k(fr));
        let wet = chain.div(C(1.0, 0.0).sub(chain.k(fb)));
        to_db(C(1.0 - mx, 0.0).add(wet.k(mx)).abs())
    });
    vec![s, rp]
}

fn tremolo(i: &In) -> Vec<Pane> {
    let v = &i.v;
    let (rate, sync, dp, sh, spr) = (v[0], v[1], v[2] / 100.0, v[3] / 100.0, v[4] / 100.0);
    let kk = 1.0 + 5.0 * sh;
    let kn = 1.0 / sat(kk);
    let g = |ph: f64| {
        let x = psin(ph);
        let y = x + sh * (sat(kk * x) * kn - x);
        1.0 - dp * (1.0 - y) * 0.5
    };
    let (l, r) = sweep(g, |ph| g(ph + spr * 0.5), |a| (0.95 - a * 0.9) as f32);
    let mut p = Pane::flex();
    p.hline(0.05);
    p.hline(0.95);
    p.area.push(under(&l, 0.95));
    p.dims.push(r);
    p.lines.push(l);
    let txt = if sync.round() > 0.0 {
        house::text(Kind::Tremolo, 1, sync)
    } else {
        house::hz(rate)
    };
    p.lab(txt, 1.0, true, At::Right, Tone::Live);
    vec![p]
}

fn ringmod(i: &In) -> Vec<Pane> {
    let v = &i.v;
    let (f, sh, b, spr, mx) = (v[0], v[1] / 100.0, v[2] / 100.0, v[3] / 100.0, v[4] / 100.0);
    let rc = v[5] / 100.0;
    let kk = 1.0 + 7.0 * sh;
    let kn = 1.0 / sat(kk);
    // Le gain que la porteuse donne a l'entree : 1 + Mix (m - 1).
    let car = |ph: f64| {
        let s = (2.0 * PI * ph).sin();
        let y = s + sh * (sat(kk * s) * kn - s);
        let y = y + rc.abs() * (y.abs() * rc.signum() - y);
        let m = y + b * ((1.0 + y) * 0.5 - y);
        1.0 + mx * (m - 1.0)
    };
    let ratio = (spr * 0.057_762_265_046_662_11).exp();
    let (l, r) = sweep(car, |ph| car(ph * ratio), |a| (0.5 - a * 0.45) as f32);
    let mut p = Pane::flex();
    p.hline(0.5);
    p.dims.push(r);
    p.lines.push(l);
    p.lab(house::hz(f), 1.0, true, At::Right, Tone::Live);
    vec![p]
}

// ---------------------------------------------------------------------------
// La hauteur, les resonances

fn pitch(i: &In) -> Vec<Pane> {
    let v = &i.v;
    let st = v[0] + v[1] / 100.0;
    let ratio = (st * 0.057_762_265_046_662_11).exp();
    let mx = v[3] / 100.0;
    let xl = |f: f64| ((f / 50.0).ln() / 100f64.ln()) as f32;
    let mut p = Pane::flex();
    for g in [100.0, 1000.0] {
        p.vline(xl(g));
    }
    for k in 1..=4 {
        let f = 220.0 * k as f64;
        let h = (0.7 / (k as f64).sqrt()) as f32;
        p.bars2.push(rect(xl(f) - 0.004, 0.95 - h, 0.008, h));
        let ho = h * mx as f32;
        p.bars
            .push(rect(xl(f * ratio) - 0.004, 0.95 - ho, 0.008, ho));
        if st.abs() > 0.005 {
            p.arrows
                .push([xl(f), 0.95 - h - 0.06, xl(f * ratio), 0.95 - h - 0.06]);
        }
    }
    p.lab(
        house::text(Kind::Pitch, 0, st),
        0.0,
        true,
        At::Left,
        Tone::Live,
    );
    p.lab(house::ms(v[2]), 1.0, true, At::Right, Tone::Dim);
    vec![p]
}

fn freqshift(i: &In) -> Vec<Pane> {
    let v = &i.v;
    let (s, fb, spr, mx) = (v[0], v[1] / 100.0, v[2] / 100.0, v[3] / 100.0);
    let span = 3000.0;
    let xl = |f: f64| (f / span) as f32;
    let mut p = Pane::flex();
    for g in [1000.0, 2000.0] {
        p.vline(xl(g));
    }
    let sr = s * (1.0 - 2.0 * spr);
    for k in 1..=4 {
        let f = 220.0 * k as f64;
        let h = (0.6 / (k as f64).sqrt()) as f32;
        p.bars2.push(rect(xl(f) - 0.003, 0.95 - h, 0.006, h));
        // Chaque tour de la boucle decale encore, plus bas de Feedback.
        let mut a = mx;
        for n in 1..=6 {
            if a < 0.03 {
                break;
            }
            let ho = h * a as f32;
            let fo = f + n as f64 * s;
            let r = rect(xl(fo.abs()) - 0.003, 0.95 - ho, 0.006, ho);
            if fo < 0.0 {
                p.warm.push(r);
            } else {
                p.bars.push(r);
            }
            if spr > 0.01 {
                let fr = (f + n as f64 * sr).abs();
                p.dims.push(vec![(xl(fr), 0.95), (xl(fr), 0.95 - ho * 0.6)]);
            }
            a *= fb;
        }
        if s.abs() > 0.5 {
            p.arrows
                .push([xl(f), 0.95 - h - 0.06, xl((f + s).abs()), 0.95 - h - 0.06]);
        }
    }
    p.lab(format!("{s:+.0} Hz"), 0.0, true, At::Left, Tone::Live);
    vec![p]
}

/// La reponse (lineaire) d'un peigne accorde : gin / (1 - fb Lp(z) z^-D).
fn comb_voice(d: f64, fb: f64, lp: f64, gin: f64, w: f64) -> C {
    let loop_ = onepole(lp, w).mul(C::ejw(w * d)).k(fb);
    C(gin, 0.0).div(C(1.0, 0.0).sub(loop_))
}

fn comb(i: &In) -> Vec<Pane> {
    let v = &i.v;
    let (f0, fb, damp, spr, mx) = (v[0], v[1] / 100.0, v[2] / 100.0, v[3] / 100.0, v[4] / 100.0);
    let lp = 1.0 - 0.95 * damp;
    let gin = 1.0 - fb.abs() * 0.5;
    // Le retard s'ajoute a la sortie de ce que le retour lui laisse.
    let ff = (1.0 - fb.abs())
        * if fb >= 0.0 {
            1.0
        } else {
            (1.0 + 8.0 * fb).max(-1.0)
        };
    let resp = |f0: f64, hz: f64| {
        let d = (SR / f0).max(3.0);
        let w = omega(hz);
        let y = comb_voice(d, fb, lp, gin, w);
        let late = y.mul(C::ejw(w * d)).mul(onepole(lp, w));
        let y = y.add(late.k(ff));
        to_db(C(1.0 - mx, 0.0).add(y.k(mx)).abs())
    };
    let (top, bot) = (36.0, -30.0);
    let mut p = Pane::flex();
    freq_grid(&mut p);
    p.hline(yv(0.0, bot, top));
    p.tint = i.band;
    let fr = f0 * (spr * 0.057_762_265_046_662_11).exp();
    if spr > 0.01 {
        p.dims.push(dense(240, 10, top, bot, |hz| resp(fr, hz)).0);
    }
    let (hi, area) = dense(240, 10, top, bot, |hz| resp(f0, hz));
    p.area.push(area);
    p.lines.push(hi);
    let cx = fx(f0);
    p.marks.push(vec![(cx, 0.0), (cx, 1.0)]);
    p.mark_dash = true;
    p.lab(house::hz(f0), cx, true, At::Mark, Tone::Live);
    vec![p]
}

fn resonator(i: &In) -> Vec<Pane> {
    let v = &i.v;
    let (note, chord, decay, damp, spr, mx) = (
        v[0],
        v[1].clamp(0.0, 6.0),
        v[2] / 100.0,
        v[3] / 100.0,
        v[4] / 100.0,
        v[5] / 100.0,
    );
    let c0 = chord.floor().min(5.0) as usize;
    let fr = chord - c0 as f64;
    let t60 = 0.05 * (decay * 5.298_317_366_548_036).exp();
    let lpk = 1.0 - 0.9 * damp;
    let (p1, p2) = (0.5 + 0.5 * spr, 0.5 - 0.5 * spr);
    let voices: Vec<(f64, f64, f64)> = (0..4)
        .map(|k| {
            let semi =
                house::CHORDS[c0][k] + fr * (house::CHORDS[c0 + 1][k] - house::CHORDS[c0][k]);
            let f = 440.0 * ((note + semi - 69.0) * 0.057_762_265_046_662_11).exp();
            let d = (SR / f).max(3.0);
            let gfb = (-6.907_755_278_982_137 * d / (t60 * SR)).exp();
            (f, d, gfb)
        })
        .collect();
    // Une voie : ses quatre peignes (gauche : 1 et 3 forts, 2 et 4 faibles),
    // le limiteur doux lineaire (x 2), le Mix.
    let resp = |hz: f64, right: bool| {
        let w = omega(hz);
        let mut y = C(0.0, 0.0);
        for (k, (_, d, g)) in voices.iter().enumerate() {
            let pan = if (k % 2 == 1) ^ right { p2 } else { p1 };
            y = y.add(comb_voice(*d, *g, lpk, (1.0 - g).powf(0.7), w).k(pan));
        }
        to_db(C(1.0 - mx, 0.0).add(y.k(2.0 * mx)).abs())
    };
    let (top, bot) = (24.0, -36.0);
    let mut p = Pane::flex();
    freq_grid(&mut p);
    p.hline(yv(0.0, bot, top));
    if spr > 0.01 {
        p.dims.push(dense(240, 10, top, bot, |hz| resp(hz, true)).0);
    }
    let (hi, area) = dense(240, 10, top, bot, |hz| resp(hz, false));
    p.area.push(area);
    p.lines.push(hi);
    for (f, ..) in &voices {
        p.dots.push((fx(*f), 0.06, 2.4));
    }
    p.lab(
        format!(
            "{} {}",
            house::note(note),
            house::text(Kind::Resonator, 1, chord)
        ),
        0.0,
        true,
        At::Left,
        Tone::Live,
    );
    vec![p]
}

/// Les formants (Peterson et Barney) et leurs gains.
const FORMANTS: [[f64; 3]; 5] = [
    [730.0, 1090.0, 2440.0],
    [530.0, 1840.0, 2480.0],
    [270.0, 2290.0, 3010.0],
    [570.0, 840.0, 2410.0],
    [300.0, 870.0, 2240.0],
];
const FORMANT_DB: [f64; 3] = [0.0, -6.0, -12.0];

fn vowel(i: &In) -> Vec<Pane> {
    let v = &i.v;
    let (vw, shift, reso, mx) = (v[0].clamp(0.0, 4.0), v[1], v[2] / 100.0, v[3] / 100.0);
    let i0 = vw.floor().min(3.0) as usize;
    let fr = vw - i0 as f64;
    let sf = (shift * 0.057_762_265_046_662_11).exp();
    let q = 2.0 + 18.0 * reso;
    let k = 1.0 / q;
    let mk = 2.0 * q.sqrt();
    let fs: Vec<f64> = (0..3)
        .map(|j| {
            let (fa, fb) = (FORMANTS[i0][j], FORMANTS[i0 + 1][j]);
            ((fa.ln() + fr * (fb.ln() - fa.ln())).exp() * sf).min(0.45 * SR)
        })
        .collect();
    // Trois passe-bandes normalises (le pic vaut 1), en parallele.
    let resp = |hz: f64| {
        let t = (PI * hz.min(0.499 * SR) / SR).tan();
        let mut h = C(0.0, 0.0);
        for (j, fc) in fs.iter().enumerate() {
            let w = t / (PI * fc / SR).tan();
            let bp = C(0.0, k * w).div(C(1.0 - w * w, k * w));
            h = h.add(bp.k(amp(FORMANT_DB[j]) * mk));
        }
        to_db(C(1.0 - mx, 0.0).add(h.k(mx)).abs())
    };
    let mut p = resp_pane(24.0, -30.0, 300, resp);
    for f in &fs {
        p.dots.push((fx(*f), 0.06, 2.4));
    }
    p.lab(
        house::text(Kind::Vowel, 0, vw),
        0.0,
        true,
        At::Left,
        Tone::Live,
    );
    vec![p]
}

// ---------------------------------------------------------------------------
// Le rythme

/// La valeur fixe d'un pas du Trance Gate (le hache du JSFX).
fn gate_hash(k: f64, seed: f64) -> f64 {
    let x = (k * 12.9898 + seed * 78.233 + 1.618).sin() * 43_758.545_3;
    x - x.floor()
}

fn trancegate(i: &In) -> Vec<Pane> {
    let v = &i.v;
    let res = v[0].round().clamp(0.0, 4.0) as usize;
    let n = (v[1] + 0.5).floor().clamp(2.0, 16.0) as usize;
    let seed = (v[3] * 997.0 + 0.5).floor();
    let (dens, gate, att, rel, depth) = (v[2] / 100.0, v[4] / 100.0, v[5], v[6], v[7] / 100.0);
    let on: Vec<bool> = (0..n)
        .map(|k| dens > 0.0 && (k == 0 || gate_hash(k as f64, seed) < dens))
        .collect();
    let step_ms = house::STEP_BEATS[res] * house::beat_ms(i.tempo.bpm);
    // L'enveloppe : la cible par pas, l'attaque et le relachement du JSFX ;
    // deux tours, le second montre.
    let cols = COLS;
    let col_ms = step_ms * n as f64 / cols as f64;
    let (ca, cr) = (
        1.0 - (-col_ms / att.max(0.01)).exp(),
        1.0 - (-col_ms / rel.max(0.01)).exp(),
    );
    let floor = (1.0 - depth) * (1.0 - depth);
    let mut g = 1.0f64;
    let mut pts = Vec::with_capacity(cols + 1);
    for c in 0..2 * cols {
        let u = (c % cols) as f64 / cols as f64 * n as f64;
        let k = (u.floor() as usize).min(n - 1);
        let tg = if on[k] && u - (k as f64) < gate {
            1.0
        } else {
            floor
        };
        g += (tg - g) * if tg > g { ca } else { cr };
        if c >= cols {
            pts.push(((c - cols) as f32 / cols as f32, (0.8 - g * 0.7) as f32));
        }
    }
    let mut p = Pane::flex();
    let w = 1.0 / n as f32;
    for (k, lit) in on.iter().enumerate() {
        let r = rect(k as f32 * w + 0.003, 0.88, w - 0.006, 0.09);
        if *lit {
            p.cells_on.push(r);
        } else {
            p.cells.push(r);
        }
        if k > 0 && k % 4 == 0 {
            p.vline(k as f32 * w);
        }
    }
    p.area.push(under(&pts, 0.8));
    p.lines.push(pts);
    let n_on = on.iter().filter(|o| **o).count();
    p.lab(format!("{n_on} / {n}"), 1.0, true, At::Right, Tone::Dim);
    vec![p]
}

/// Le tirage d'un intervalle du Stutter (le hache du JSFX).
fn stutter_hash(k: f64) -> f64 {
    let x = (k * 12.9898 + 4.1414).sin() * 43_758.545_3;
    x - x.floor()
}

fn stutter(i: &In) -> Vec<Pane> {
    let v = &i.v;
    let chance = v[0] / 100.0;
    let ivb = house::beats_of(
        house::INTERVAL_BEATS[v[1].round().clamp(0.0, 3.0) as usize],
        i.tempo.bar,
    );
    let gb = house::STEP_BEATS[v[2].round().clamp(0.0, 4.0) as usize];
    let hold = (v[3] + 0.5).floor().clamp(1.0, 16.0) as usize;
    let (decay, mx) = (v[4] / 100.0, v[6] / 100.0);
    // Quatre mesures : un tirage par intervalle, attache a son numero.
    let span = 4.0 * i.tempo.bar.max(1.0);
    let x = |b: f64| (b / span) as f32;
    let mut p = Pane::flex();
    let n = (span / ivb).floor().max(1.0) as usize;
    let mut hit = 0;
    let mut busy_until = -1.0;
    for k in 0..n {
        let b0 = k as f64 * ivb;
        let r = rect(x(b0) + 0.002, 0.88, x(ivb) - 0.004, 0.09);
        let go = b0 >= busy_until && hold > 1 && stutter_hash(k as f64) < chance;
        if go {
            hit += 1;
            p.cells_on.push(r);
            busy_until = b0 + hold as f64 * gb;
            for g in 0..hold {
                let t = b0 + g as f64 * gb;
                if t >= span {
                    break;
                }
                let a = if g == 0 {
                    1.0
                } else {
                    mx * (1.0 - decay).max(1e-6).powi(g as i32)
                };
                let h = (a * 0.72) as f32;
                let rr = rect(x(t) + 0.001, 0.82 - h, x(gb) - 0.002, h);
                if g == 0 {
                    p.bars2.push(rr);
                } else {
                    p.bars.push(rr);
                }
            }
        } else {
            p.cells.push(r);
        }
        if k > 0 && (b0 / i.tempo.bar.max(1.0)).fract() < 1e-9 {
            p.vline(x(b0));
        }
    }
    p.lab(format!("{hit} / {n}"), 1.0, true, At::Right, Tone::Dim);
    if v[5].abs() > 0.005 {
        p.lab(
            house::text(Kind::Stutter, 5, v[5]),
            0.0,
            true,
            At::Left,
            Tone::Live,
        );
    }
    vec![p]
}

fn reverser(i: &In) -> Vec<Pane> {
    let v = &i.v;
    let t = synced_ms(v[1], &house::REVERSER_BEATS, v[0], i.tempo).clamp(1.5, 2000.0);
    let mx = v[2] / 100.0;
    let span = 2.5 * t;
    let x = |ms: f64| (ms / span) as f32;
    let mut p = Pane::flex();
    let dry = (0.9 - (1.0 - mx) * 0.7) as f32;
    p.hline(0.9);
    if mx < 0.999 {
        p.refs.push(vec![(0.0, dry), (1.0, dry)]);
    }
    // Deux tetes, chacune un triangle sur T, la seconde decalee de T / 2 ;
    // chacune lit a reculons (les fleches).
    for (h, off) in [(0usize, 0.0), (1, 0.5)] {
        let mut a = -t + off * t;
        let mut tri = Vec::new();
        while a < span {
            let top = (0.9 - mx * 0.7) as f32;
            tri.push((x(a), 0.9));
            tri.push((x(a + t * 0.5), top));
            tri.push((x(a + t), 0.9));
            if h == 0 && a >= 0.0 {
                p.arrows
                    .push([x(a + t * 0.85), 0.12, x(a + t * 0.15), 0.12]);
            }
            a += t;
        }
        if h == 0 {
            p.lines.push(tri);
        } else {
            p.dims.push(tri);
        }
    }
    let txt = if v[1].round() > 0.0 {
        format!(
            "{} \u{00b7} {}",
            house::text(Kind::Reverser, 1, v[1]),
            house::ms(t)
        )
    } else {
        house::ms(t)
    };
    p.lab(txt, 1.0, false, At::Right, Tone::Live);
    vec![p]
}

fn tapestop(i: &In) -> Vec<Pane> {
    let v = &i.v;
    let (stop, cv, brake, mx) = (v[0] / 100.0, v[1] / 100.0, v[2], v[3] / 100.0);
    let vt = if stop <= 0.0001 {
        1.0
    } else {
        ((1.0 + 3.0 * cv) * (1.0 - stop).max(1e-9).ln()).exp()
    };
    // La vitesse rejoint sa cible avec l'inertie Brake (2 s montrees) ; le
    // volume tombe avec elle pres de l'arret.
    let span = 2000.0;
    let speed = |x: f64| vt + (1.0 - vt) * (-x * span / brake.max(1.0)).exp();
    let mut p = Pane::flex();
    for g in [0.25, 0.5, 0.75] {
        p.vline(g);
    }
    let line = curve(COLS, |x| (0.95 - speed(x) * 0.85) as f32);
    p.refs.push(vec![
        (0.0, (0.95 - vt * 0.85) as f32),
        (1.0, (0.95 - vt * 0.85) as f32),
    ]);
    p.area.push(under(&line, 0.95));
    p.lines.push(line);
    p.marks.push(curve(COLS, |x| {
        let lev = (1.0 - mx) + mx * (speed(x) * 4.0).min(1.0);
        (0.95 - lev * 0.85) as f32
    }));
    p.lab(
        format!("Speed {:.0} %", vt * 100.0),
        1.0,
        true,
        At::Right,
        Tone::Live,
    );
    vec![p]
}

// ---------------------------------------------------------------------------
// La stereo, le niveau

fn gain(i: &In) -> Vec<Pane> {
    let v = &i.v;
    let g = amp(v[0]);
    let pan = v[1] / 100.0;
    let pol = v[3].round() as i64;
    let (gl, gr) = (g * (1.0 - pan).min(1.0), g * (1.0 + pan).min(1.0));
    let (lo, hi) = (-48.0, 12.0);
    let xd = |a: f64| ((to_db(a).max(lo) - lo) / (hi - lo)) as f32;
    let mut p = Pane::flex();
    p.vline(((0.0 - lo) / (hi - lo)) as f32);
    for (k, (a, y)) in [(gl, 0.22f32), (gr, 0.58)].iter().enumerate() {
        let w = xd(*a);
        let r = rect(0.0, *y, w, 0.2);
        if pol & (1 << k) != 0 {
            p.warm.push(r);
        } else {
            p.bars.push(r);
        }
    }
    p.lab("L", 0.0, true, At::Left, Tone::Dim);
    p.lab("R", 0.0, false, At::Left, Tone::Dim);
    p.lab(house::db(v[0]), 1.0, true, At::Right, Tone::Live);
    let mut wp = Pane::px(44.0);
    wp.vline(0.5);
    let ww = ((v[2] / 200.0) * 0.9) as f32;
    wp.bars.push(rect(0.5 - ww / 2.0, 0.45, ww, 0.1));
    wp.lab("L", 0.0, true, At::Left, Tone::Dim);
    wp.lab("R", 1.0, true, At::Right, Tone::Dim);
    vec![p, wp]
}

fn stereo(i: &In) -> Vec<Pane> {
    let v = &i.v;
    let (width, mid, side, bal, bass) = (v[0] / 100.0, amp(v[1]), amp(v[2]), v[3] / 100.0, v[4]);
    let gs = side * width;
    // L'image : centree sur la balance, aussi large que le cote face au
    // milieu.
    let mut wp = Pane::px(64.0);
    wp.vline(0.5);
    let made = v[5] / 100.0 * width * side;
    let half = (0.225 * (gs + made) / mid.max(1e-6)).min(0.48) as f32;
    let cx = (0.5 + bal * 0.25) as f32;
    wp.bars.push(rect(cx - half, 0.42, 2.0 * half, 0.16));
    wp.lab("L", 0.0, true, At::Left, Tone::Dim);
    wp.lab("R", 1.0, true, At::Right, Tone::Dim);
    // Le cote en frequence : le passe-haut de la basse mono, son gain ; le
    // milieu a cote.
    let ha = if bass > 0.0 { pole(bass) } else { 0.0 };
    let (top, bot) = (12.0, -36.0);
    let mut r = Pane::flex();
    freq_grid(&mut r);
    r.hline(yv(0.0, bot, top));
    r.dims.push(curve(2, |_| yv(to_db(mid), bot, top)));
    let line = curve(150, |x| {
        let hp = C(1.0, 0.0).sub(onepole(ha, omega(xf(x))));
        yv(to_db(hp.abs() * gs), bot, top)
    });
    r.area.push(under(&line, 1.0));
    r.lines.push(line);
    if bass > 0.5 {
        r.marks.push(vec![(fx(bass), 0.0), (fx(bass), 1.0)]);
        r.mark_dash = true;
        r.lab(
            format!("Mono < {}", house::hz(bass)),
            fx(bass),
            true,
            At::Mark,
            Tone::Warm,
        );
    }
    vec![wp, r]
}

fn granular(i: &In) -> Vec<Pane> {
    let v = &i.v;
    let (freeze, gsz, dens, pitch, spray, spr, mx) = (
        v[0] / 100.0,
        v[1],
        v[2].max(1.0),
        v[3],
        v[4] / 100.0,
        v[5] / 100.0,
        v[6] / 100.0,
    );
    // Une seconde de grains : un depart toutes les Grain / Density, une place
    // stereo au hasard (Stereo), une lecture reculee au hasard (Spray).
    let span = 1000.0;
    let tint = gsz / dens;
    let mut rng = Rng(99);
    let mut p = Pane::flex();
    p.hline(0.5);
    let h = (0.04 + 0.06 * mx) as f32;
    let mut t = 0.0;
    let mut n = 0;
    while t < span && n < 240 {
        let pan = (rng.next() * 2.0 - 1.0) * spr;
        let back = spray * gsz * rng.next();
        let y = (0.5 - pan * 0.4) as f32 - h / 2.0;
        p.bars
            .push(rect((t / span) as f32, y, (gsz / span) as f32, h));
        if back > 0.5 {
            p.bars2.push(rect(
                ((t - back) / span) as f32,
                y,
                (gsz / span) as f32,
                h * 0.5,
            ));
        }
        t += tint;
        n += 1;
    }
    p.lab(
        format!(
            "{} \u{00b7} {}",
            house::ms(gsz),
            house::text(Kind::Granular, 3, pitch)
        ),
        0.0,
        true,
        At::Left,
        Tone::Live,
    );
    if freeze > 0.005 {
        p.lab(
            format!("Freeze {:.0} %", freeze * 100.0),
            1.0,
            true,
            At::Right,
            Tone::Warm,
        );
    }
    vec![p]
}

// ---------------------------------------------------------------------------
// Le dessin

/// Les rectangles des volets dans le puits `r` (4 px entre eux).
pub(crate) fn pane_rects(tk: &Tokens, r: R, panes: &[Pane]) -> Vec<R> {
    let gap = tk.s(4.0);
    let fixed: f32 = panes
        .iter()
        .map(|p| match p.w {
            PaneW::Flex => 0.0,
            PaneW::Square => r.h,
            PaneW::Px(w) => tk.s(w),
        })
        .sum::<f32>()
        + gap * (panes.len() as f32 - 1.0).max(0.0);
    let flex = panes.iter().filter(|p| p.w == PaneW::Flex).count().max(1) as f32;
    let fw = ((r.w - fixed) / flex).max(0.0);
    let mut x = r.x;
    panes
        .iter()
        .map(|p| {
            let w = match p.w {
                PaneW::Flex => fw,
                PaneW::Square => r.h.min(r.w),
                PaneW::Px(w) => tk.s(w),
            };
            let pr = R::new(x.round(), r.y, (x + w).round() - x.round(), r.h);
            x += w + gap;
            pr
        })
        .collect()
}

fn path(pr: R, pts: &[P]) -> Path {
    let mut p = Path::new();
    for (k, (x, y)) in pts.iter().enumerate() {
        let (px, py) = (pr.x + pr.w * x, pr.y + pr.h * y);
        if k == 0 {
            p.move_to(px, py);
        } else {
            p.line_to(px, py);
        }
    }
    p
}

/// Un trait en tirets le long d'une ligne brisee.
fn dashed(cv: &mut Canvas<'_>, pr: R, pts: &[P], on: f32, off: f32, w: f32, c: Color) {
    let mut p = Path::new();
    let mut left = on;
    let mut drawing = true;
    let mut prev: Option<(f32, f32)> = None;
    for (x, y) in pts {
        let cur = (pr.x + pr.w * x, pr.y + pr.h * y);
        let Some(mut a) = prev else {
            prev = Some(cur);
            p.move_to(cur.0, cur.1);
            continue;
        };
        let (dx, dy) = (cur.0 - a.0, cur.1 - a.1);
        let mut len = (dx * dx + dy * dy).sqrt();
        let (ux, uy) = if len > 0.0 {
            (dx / len, dy / len)
        } else {
            (0.0, 0.0)
        };
        while len > 0.0 {
            let st = left.min(len);
            let b = (a.0 + ux * st, a.1 + uy * st);
            if drawing {
                p.line_to(b.0, b.1);
            } else {
                p.move_to(b.0, b.1);
            }
            a = b;
            len -= st;
            left -= st;
            if left <= 1e-3 {
                drawing = !drawing;
                left = if drawing { on } else { off };
            }
        }
        prev = Some(cur);
    }
    cv.stroke_path(&p, w, c);
}

/// LE PUITS a l'ecran : chaque volet, ses couches dans l'ordre de la
/// maquette. `off` : l'effet est contourne (tout s'estompe) ; `small` : la
/// ligne d'un device replie (ni grille ni etiquettes).
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw(
    cv: &mut Canvas<'_>,
    text: &mut TextCache,
    tk: &Tokens,
    r: R,
    look: &DevLook,
    off: bool,
    small: bool,
    spec: Option<&Spec>,
) {
    let c = tk.c;
    let k = if off { 0.4 } else { 1.0 };
    let s = tk.scale.max(0.5);
    let rad = if small { tk.r.chip } else { tk.r.ctl };
    for (pr, p) in pane_rects(tk, r, &look.panes).into_iter().zip(&look.panes) {
        if pr.w < 2.0 {
            continue;
        }
        rrect(cv, pr.x, pr.y, pr.w, pr.h, rad, c.field);
        if !cv.push_clip(pr.x, pr.y, pr.w, pr.h) {
            cv.pop_clip();
            continue;
        }
        let at = |x: f32, y: f32| (pr.x + pr.w * x, pr.y + pr.h * y);
        let fill = |cv: &mut Canvas<'_>, q: &[f32; 4], col: Color| {
            let (x0, y0) = at(q[0], q[1]);
            let (x1, y1) = at(q[0] + q[2], q[1] + q[3]);
            let w = (x1 - x0).max(1.0);
            let h = (y1 - y0).max(if q[3] > 0.0 { 1.0 } else { 0.0 });
            cv.fill_rect(x0, y0, w, h, col);
        };
        if !small {
            for g in &p.grid {
                let (x0, y0) = at(g[0], g[1]);
                let (x1, y1) = at(g[2], g[3]);
                if (x0 - x1).abs() < 0.5 {
                    cv.fill_rect(x0.round(), y0, 1.0, (y1 - y0).max(1.0), c.bar);
                } else {
                    cv.fill_rect(x0, y0.round(), (x1 - x0).max(1.0), 1.0, c.bar);
                }
            }
        }
        if let Some(sp) = spec {
            // Derriere la courbe : ce qui entre en gris, ce qui sort par-dessus.
            let g = c.label;
            spectrum(cv, pr, &sp.pre, g.fade(0.10 * k), g.fade(0.30 * k), s);
            let a = c.accent;
            spectrum(cv, pr, &sp.post, a.fade(0.20 * k), a.fade(0.60 * k), s);
        }
        for q in &p.cells {
            fill(cv, q, c.raised.fade(k));
        }
        for q in &p.cells_on {
            fill(cv, q, c.accent.fade(0.6 * k));
        }
        if let Some((a, b)) = p.tint {
            // Ce que la modulation parcourt : une teinte legere, et sa
            // regle en haut.
            let (x0, _) = at(a.min(b).clamp(0.0, 1.0), 0.0);
            let (x1, _) = at(a.max(b).clamp(0.0, 1.0), 0.0);
            let w = (x1 - x0).max(1.0);
            cv.fill_rect(x0, pr.y, w, pr.h, c.warn.fade(0.07 * k));
            cv.fill_rect(x0, pr.y, w, (2.0 * s).round(), c.warn.fade(0.8 * k));
        }
        for a in &p.area {
            // Un polygone ferme (ouvert, le remplissage deborde a droite).
            let mut f = path(pr, a);
            f.close();
            cv.fill_path(&f, c.accent.fade(0.14 * k));
        }
        for q in &p.bars2 {
            fill(cv, q, c.tick.mix(c.dim_line, 0.5).fade(k));
        }
        for q in &p.bars {
            fill(cv, q, c.accent.fade(k));
        }
        for q in &p.warm {
            fill(cv, q, c.warn.fade(k));
        }
        let lw = if small { 1.4 * s } else { 2.0 * s };
        for l in &p.refs {
            dashed(cv, pr, l, 3.0 * s, 3.0 * s, s, c.tick.fade(k));
        }
        for l in &p.dims {
            cv.stroke_path(&path(pr, l), 1.2 * s, c.dim.fade(0.55 * k));
        }
        for l in &p.lines {
            cv.stroke_path(&path(pr, l), lw, c.accent.fade(k));
        }
        for l in &p.marks {
            if p.mark_dash {
                dashed(cv, pr, l, 3.0 * s, 3.0 * s, 1.5 * s, c.warn.fade(k));
            } else {
                cv.stroke_path(&path(pr, l), 1.5 * s, c.warn.fade(k));
            }
        }
        for a in &p.arrows {
            let (x0, y0) = at(a[0], a[1]);
            let (x1, y1) = at(a[2], a[3]);
            let col = c.value.fade(k);
            cv.line(x0, y0, x1, y1, 1.2 * s, col);
            let (dx, dy) = (x1 - x0, y1 - y0);
            let len = (dx * dx + dy * dy).sqrt().max(1e-3);
            let (ux, uy) = (dx / len, dy / len);
            let hs = 4.0 * s;
            for sgn in [-1.0f32, 1.0] {
                cv.line(
                    x1,
                    y1,
                    x1 - ux * hs - uy * hs * 0.6 * sgn,
                    y1 - uy * hs + ux * hs * 0.6 * sgn,
                    1.2 * s,
                    col,
                );
            }
        }
        for (x, y, rr) in &p.dots {
            let (px, py) = at(*x, *y);
            cv.fill_circle(px, py, rr * s, c.value.fade(k));
        }
        if !small && pr.h >= tk.s(30.0) {
            let f = tk.font(F::Small);
            let lh = tk.s(12.0);
            for l in &p.labels {
                let col = match l.tone {
                    Tone::Dim => c.dim,
                    Tone::Live => c.value,
                    Tone::Warm => c.warn,
                }
                .fade(k);
                let y = if l.top {
                    pr.y + tk.s(3.0)
                } else {
                    pr.bottom() - lh - tk.s(2.0)
                };
                let px = pr.x + pr.w * l.x;
                let bw = tk.s(220.0);
                let left = match l.at {
                    At::Left => true,
                    At::Right => false,
                    At::Mark => l.x <= 0.7,
                };
                let gap = if l.at == At::Mark {
                    tk.s(5.0)
                } else {
                    tk.s(4.0)
                };
                if left {
                    put(text, cv, f, px + gap, y, bw, lh, &l.text, col, Align::Left);
                } else {
                    put(
                        text,
                        cv,
                        f,
                        px - gap - bw,
                        y,
                        bw,
                        lh,
                        &l.text,
                        col,
                        Align::Right,
                    );
                }
            }
        }
        cv.pop_clip();
    }
}
