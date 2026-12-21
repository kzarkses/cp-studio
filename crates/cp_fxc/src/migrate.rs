//! LA MIGRATION VERS LES FORMES (la WorkStation, 21 decembre) : les LFO de
//! la banque `CP_Mod LFO` et les enveloppes ENV 1-4 du JSFX Notes deviennent
//! des formes (`cp_shape`) du JSFX « FX Constellation - Shapes », au meme
//! son. Pur, sans REAPER : le module lit les curseurs d'avant, appelle ces
//! fonctions, puis ecrit les formes et recale les liens.
//!
//! - Un slot de la banque ([`Lfo`], ses valeurs brutes) devient une forme
//!   LOOP ([`lfo_shape`]) : Sine / Triangle / Saw Up (le Ramp) / Saw Down
//!   (le Saw) / Square (la largeur `0,5 + courbe x 0,45` en marches) en
//!   points exacts ; Random et S&H en une marche tiree a chaque cycle
//!   (`random` 1) ; Steps en ses marches. La phase, la synchro, la vitesse,
//!   la polarite, le lissage suivent.
//! - Une enveloppe ([`Env`], en secondes) devient une forme SUSTAIN
//!   ([`env_shape`]) : le retard en marche (tenue a la refrappe), l'attaque
//!   lineaire, le maintien, la chute et le relachement en courbes k =
//!   -ln(1e5) sur `ln(1e5) / 4` fois leur temps (la loi d'ENV a 1e-5 pres), le
//!   point SUSTAIN au bout de la chute.
//! - Ce qui ne se reprend pas exactement est DIT ([`Conv::approx`]), et
//!   ecrit dans le journal par le module.
//!
//! Les numeros de source d'avant (1..8, 101..108, 201..204) se recalent sur
//! ceux des formes (301..316) : [`CodeMap`]. La piste garde la table : un
//! instantane ou un preset d'avant qui les cite se rappelle par elle.

use cp_shape::{Div, MAX_POINTS, Mode, Point, Preset, Shape};

use crate::model::Track;
use crate::slots::bank;

// ---------------------------------------------------------------------------
// La banque d'avant
// ---------------------------------------------------------------------------

/// Un slot de la banque `CP_Mod LFO`, en valeurs brutes (unites du JSFX).
#[derive(Clone, Debug, PartialEq)]
pub struct Lfo {
    pub on: bool,
    /// 0..7 (`bank::SHAPES`).
    pub shape: u8,
    /// La vitesse libre (Hz, 0,01..20).
    pub hz: f64,
    /// 0 libre, 1..10 (`bank::SYNCS`).
    pub sync: u8,
    pub phase: f64,
    /// Le lissage (s, 0..2).
    pub slew: f64,
    /// -1..1.
    pub curve: f64,
    /// 0 boucle, 1 une fois par Play, 2 boucle relancee au Play.
    pub mode: u8,
    pub uni: bool,
    /// 0 le bruit, k : le LFO k.
    pub sh: u8,
    /// Les pas, 0..63.
    pub steps: [u8; 16],
    /// 1..16.
    pub len: u8,
    /// La graine (0 : celle du slot).
    pub seed: u32,
}

impl Default for Lfo {
    fn default() -> Lfo {
        Lfo {
            on: true,
            shape: 0,
            hz: 1.0,
            sync: 0,
            phase: 0.0,
            slew: 0.0,
            curve: 0.0,
            mode: 0,
            uni: false,
            sh: 0,
            steps: bank::unpack_steps([8_255_455.0; 4]),
            len: 16,
            seed: 0,
        }
    }
}

impl Lfo {
    /// Depuis les valeurs NORMALISEES de REAPER des curseurs d'un slot, dans
    /// l'ordre de `mods_old::slot_params` (allume, forme, vitesse `:log`,
    /// synchro, phase, lissage `:sqr`, courbe, mode, polarite, source du S&H,
    /// les 4 mots des pas, le nombre de pas) : un global d'avant.
    pub fn from_norm(v: &[f64; 15], seed: u32) -> Lfo {
        let idx = |x: f64, n: f64| (x.clamp(0.0, 1.0) * n).round() as u8;
        let words =
            [v[10], v[11], v[12], v[13]].map(|w| (w.clamp(0.0, 1.0) * 16_777_215.0).round());
        Lfo {
            on: v[0] > 0.5,
            shape: idx(v[1], 7.0),
            hz: 0.01 * 2000f64.powf(v[2].clamp(0.0, 1.0)),
            sync: idx(v[3], 10.0),
            phase: v[4].clamp(0.0, 1.0),
            slew: 2.0 * v[5].clamp(0.0, 1.0).powi(2),
            curve: v[6].clamp(0.0, 1.0) * 2.0 - 1.0,
            mode: idx(v[7], 2.0),
            uni: v[8] > 0.5,
            sh: idx(v[9], 8.0),
            steps: bank::unpack_steps(words),
            len: 1 + idx(v[14], 15.0),
            seed,
        }
    }
}

/// Une conversion : la forme, et ce qui ne s'est pas repris exactement.
#[derive(Clone, Debug, PartialEq)]
pub struct Conv {
    pub shape: Shape,
    pub approx: Vec<String>,
    /// L'ecart au pire du dessin (une courbe reprise au plus pres), 0 s'il
    /// est exact.
    pub err: f64,
}

/// La duree d'un cycle d'avant, en noires (synchro 1..10 : 1/16 a 32
/// mesures de 4 noires).
pub fn old_sync_beats(sync: u8) -> f64 {
    match sync {
        1 => 0.25,
        2 => 0.5,
        3 => 1.0,
        4 => 2.0,
        5 => 4.0,
        6 => 8.0,
        7 => 16.0,
        8 => 32.0,
        9 => 64.0,
        _ => 128.0,
    }
}

/// La division qui dure `beats` noires (une mesure fait `bar` noires) : une
/// exacte s'il y en a (droite, puis pointee, puis triolet), sinon la plus
/// proche (rapport) et faux.
pub fn div_for_beats(beats: f64, bar: f64) -> (Div, bool) {
    let all = || (1..=Div::COUNT).filter_map(Div::new);
    for kind in 0..3u8 {
        if let Some(d) = all()
            .filter(|d| (d.index() - 1) % 3 == kind)
            .find(|d| (d.beats(bar) - beats).abs() < 1e-9)
        {
            return (d, true);
        }
    }
    let mut best = Div::BAR;
    let mut bd = f64::INFINITY;
    for d in all() {
        let e = (d.beats(bar) / beats).ln().abs();
        if e < bd {
            bd = e;
            best = d;
        }
    }
    (best, false)
}

/// La division la plus courte qui dure au moins `beats` noires (aucune : plus
/// longue que toutes).
fn div_at_least(beats: f64, bar: f64) -> Option<Div> {
    (1..=Div::COUNT)
        .filter_map(Div::new)
        .filter(|d| d.beats(bar) >= beats - 1e-9)
        .min_by(|a, b| a.beats(bar).total_cmp(&b.beats(bar)))
}

/// Une forme de lignes dont la courbe d'avant `v^(2^(3 c))` est reprise au
/// plus pres : des segments de courbe exponentielle, les bouts exacts, la
/// tension posee par le milieu (`k = 2 ln(1/f - 1)`, f la part parcourue au
/// milieu). On part des morceaux monotones de `g` (entre deux bornes de
/// `breaks`) et on coupe en deux, tant qu'il reste des points, le segment
/// qui s'ecarte le plus (une puissance < 1 monte a la verticale pres de 0 :
/// les points s'y serrent). Rend les points et l'ecart au pire (mesure sur
/// 64 x par segment).
pub fn fit_curve(g: &dyn Fn(f64) -> f64, breaks: &[f64]) -> (Vec<Point>, f64) {
    // Juste avant une borne : une dent de scie retombe a sa borne.
    let at = |x: f64, end: bool| if end { g(x - 1e-12) } else { g(x) };
    // Un segment [a, b] : sa tension et son ecart.
    let fit = |a: f64, b: f64| -> (f64, f64) {
        let ya = at(a, false);
        let yb = at(b, true);
        let ym = g((a + b) / 2.0);
        let k = if (yb - ya).abs() < 1e-12 {
            0.0
        } else {
            let f = ((ym - ya) / (yb - ya)).clamp(1e-9, 1.0 - 1e-9);
            (2.0 * (1.0 / f - 1.0).ln()).clamp(-cp_shape::model::K_MAX, cp_shape::model::K_MAX)
        };
        let err = (0..64)
            .map(|i| {
                let t = (i as f64 + 0.5) / 64.0;
                let v = ya + (yb - ya) * cp_shape::curve_f(k, t);
                (v - g(a + (b - a) * t)).abs()
            })
            .fold(0.0, f64::max);
        (k, err)
    };
    let mut segs: Vec<(f64, f64, f64, f64)> = breaks
        .windows(2)
        .map(|w| {
            let (k, e) = fit(w[0], w[1]);
            (w[0], w[1], k, e)
        })
        .collect();
    while segs.len() + 1 < MAX_POINTS {
        let (i, worst) = segs
            .iter()
            .enumerate()
            .map(|(i, s)| (i, s.3))
            .fold((0, 0.0), |b, c| if c.1 > b.1 { c } else { b });
        if worst < 2e-4 {
            break;
        }
        let (a, b, _, _) = segs[i];
        let m = (a + b) / 2.0;
        let (k1, e1) = fit(a, m);
        let (k2, e2) = fit(m, b);
        segs[i] = (a, m, k1, e1);
        segs.insert(i + 1, (m, b, k2, e2));
    }
    let err = segs.iter().map(|s| s.3).fold(0.0, f64::max);
    let mut pts: Vec<Point> = segs
        .iter()
        .map(|&(a, _, k, _)| Point::curve(a, at(a, false), k))
        .collect();
    let last = *breaks.last().unwrap_or(&1.0);
    pts.push(Point::line(last, at(last, true)));
    (pts, err)
}

/// LE SLOT D'UNE BANQUE D'AVANT DEVIENT UNE FORME LOOP, au meme son. `bar` :
/// la mesure du projet en noires (« 1 bar » d'avant valait toujours 4
/// noires).
pub fn lfo_shape(l: &Lfo, bar: f64) -> Conv {
    let mut approx = Vec::new();
    let names = bank::SHAPES;
    let shape_name = names[(l.shape as usize).min(7)];
    let p = 2f64.powf(l.curve * 3.0);
    let curved = l.curve.abs() > 1e-9 && l.shape != 4;
    let mut phase = l.phase;
    let mut random = 0.0;
    let mut err = 0.0;
    // La passe : un cycle d'avant (1), ou `nst / 16` cycle (des pas dont le
    // nombre ne divise pas 16).
    let mut pass = 1.0;
    let points: Vec<Point> = match l.shape {
        // Sine, Triangle, Saw Up, Saw Down : les presets, exacts ; la courbe
        // au plus pres.
        0..=3 if curved => {
            let base = |x: f64| -> f64 {
                match l.shape {
                    0 => 0.5 + 0.5 * (x * 2.0 * std::f64::consts::PI).sin(),
                    1 => {
                        if x < 0.5 {
                            2.0 * x
                        } else {
                            2.0 - 2.0 * x
                        }
                    }
                    2 => x,
                    _ => 1.0 - x,
                }
            };
            let g = |x: f64| base(x).max(0.0).powf(p);
            let breaks: &[f64] = match l.shape {
                0 => &[0.0, 0.25, 0.75, 1.0],
                1 => &[0.0, 0.5, 1.0],
                _ => &[0.0, 1.0],
            };
            let (pts, e) = fit_curve(&g, breaks);
            err = e;
            approx.push(format!(
                "{shape_name}: curve {:+.2} drawn with {} points (off by {err:.1e} at most)",
                l.curve,
                pts.len()
            ));
            pts
        }
        0 => Preset::Sine.points(),
        1 => {
            // Le triangle d'avant part de 0 (0 a 0, 1 a 0,5) ; le preset part
            // du milieu en montant : trois quarts de cycle plus loin.
            phase += 0.75;
            Preset::Triangle.points()
        }
        2 => Preset::Ramp.points(),
        3 => Preset::Saw.points(),
        4 => {
            let w = (0.5 + l.curve * 0.45).clamp(0.0, 1.0);
            vec![
                Point::step(0.0, 1.0),
                Point::step(w, 0.0),
                Point::line(1.0, 0.0),
            ]
        }
        5 | 6 => {
            // Une valeur tiree par cycle, tenue : une marche au milieu,
            // `random` 1 (la valeur EST le tirage, uniforme sur 0..1).
            random = 1.0;
            if l.shape == 6 && l.sh != 0 && l.sh as usize <= 8 {
                approx.push(format!("S&H: sampled LFO {}; it now draws noise", l.sh));
            }
            if curved {
                approx.push(format!(
                    "{shape_name}: curve {:+.2} on random values is dropped",
                    l.curve
                ));
            }
            approx.push(format!(
                "{shape_name}: random values are drawn anew (same law)"
            ));
            vec![Point::step(0.0, 0.5), Point::line(1.0, 0.5)]
        }
        _ => {
            let nst = l.len.clamp(1, 16) as usize;
            let val = |i: usize| {
                let v = (l.steps[i % nst] as f64 / 63.0).clamp(0.0, 1.0);
                if curved { v.powf(p) } else { v }
            };
            if 16 % nst == 0 {
                // Seize marches par cycle : le motif revient a chaque cycle.
                let mut v: Vec<Point> = (0..16)
                    .map(|i| Point::step(i as f64 / 16.0, val(i)))
                    .collect();
                v.push(Point::line(1.0, val(15)));
                v
            } else {
                // Une passe = les `nst` marches, `nst / 16` d'un cycle.
                pass = nst as f64 / 16.0;
                phase = (l.phase * 16.0 / nst as f64).fract();
                let mut v: Vec<Point> = (0..nst)
                    .map(|i| Point::step(i as f64 / nst as f64, val(i)))
                    .collect();
                v.push(Point::line(1.0, val(nst - 1)));
                v
            }
        }
    };
    let mut s = Shape::from_points(&points);
    s.mode = Mode::Loop;
    s.random = random;
    s.seed = l.seed.min(cp_shape::model::SEED_MAX);
    s.phase = phase;
    s.bipolar = !l.uni;
    s.amount = 1.0;
    s.smooth = if l.slew > 0.001 {
        1000.0 * l.slew / 3.0
    } else {
        0.0
    };
    if s.smooth > 0.0 {
        approx.push(format!(
            "slew {:.0} ms: smoothing {:.0} ms (per 32 samples, was per block)",
            l.slew * 1000.0,
            s.smooth
        ));
    }
    if l.sync == 0 {
        s.sync = None;
        let hz = l.hz / pass;
        s.hz = hz;
        if hz > cp_shape::model::HZ_MAX {
            approx.push(format!("rate {hz:.1} Hz: 1000 Hz at most"));
        }
    } else {
        let beats = old_sync_beats(l.sync.min(10)) * pass;
        let (d, exact) = if l.sync >= 9 && pass == 1.0 {
            (Div::new(28).unwrap_or(Div::BAR), false)
        } else {
            div_for_beats(beats, bar)
        };
        s.sync = Some(d);
        if !exact {
            approx.push(format!(
                "sync {}: {} ({:.3} beats instead of {beats:.3})",
                bank::SYNCS[(l.sync as usize).min(10)],
                d.name(),
                d.beats(bar)
            ));
        }
    }
    if l.mode == 1 {
        // Une fois par Play d'avant : TRIGGER, relancee par chaque note.
        s.mode = Mode::Trigger;
        approx.push("One-shot per Play: TRIGGER (restarts at each note)".into());
    }
    s.validate();
    Conv {
        shape: s,
        approx,
        err,
    }
}

// ---------------------------------------------------------------------------
// Les enveloppes d'avant
// ---------------------------------------------------------------------------

/// Une enveloppe ENV 1-4 du JSFX Notes (ou l'ampli de CP Source), en
/// valeurs brutes : les temps en secondes, le palier 0..1, la synchro 0..7
/// (`cp_source::AMP_SYNC_NAMES`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Env {
    pub dly: f64,
    pub atk: f64,
    pub hld: f64,
    pub dec: f64,
    pub sus: f64,
    pub rel: f64,
    pub sync: u8,
}

impl Env {
    /// Depuis les 7 reglages d'une enveloppe du JSFX Notes (retard, attaque,
    /// maintien, chute, palier, relachement, synchro), bruts.
    pub fn from_raw(v: &[f64]) -> Env {
        let g = |i: usize| v.get(i).copied().unwrap_or(0.0);
        Env {
            dly: g(0),
            atk: g(1),
            hld: g(2),
            dec: g(3),
            sus: g(4),
            rel: g(5),
            sync: (g(6) + 0.5).floor().clamp(0.0, 7.0) as u8,
        }
    }

    /// L'ampli de CP Source (ses reglages normalises) : ENV 1 qui le suit.
    pub fn of_amp(src_norm: &[f64]) -> Env {
        let m = crate::convert::amp_mirror(src_norm);
        Env::from_raw(&m.map(|(_, v)| v))
    }
}

/// La constante des courbes de la chute et du relachement : `ln(1e5)`. Une
/// courbe k = -K sur `K / 4` fois le temps t fait `e^(-4 s / t)` a 1e-5 pres
/// (la loi d'ENV et de l'ampli de CP Source, extinction sous 1e-5 comprise).
pub fn env_k() -> f64 {
    (1e5f64).ln()
}

/// Le palier le plus bas d'une forme d'enveloppe : un palier nul rendrait
/// lineaire le relacher depuis la chute (le coureur decale au lieu de mettre
/// a l'echelle quand le palier vaut la fin) ; 1e-6 garde l'exponentielle.
pub const SUS_FLOOR: f64 = 1e-6;

/// Les temps des etapes (retard, attaque, maintien, chute, relachement) :
/// en secondes (libre), ou en noires (calee : `pas x division`, comme le
/// JSFX Notes), et vrai si cale.
pub fn env_times(e: &Env, bar: f64) -> ([f64; 5], bool) {
    let u = cp_source::amp_sync_beats(e.sync as usize, bar);
    if u > 0.0 {
        let tv = crate::convert::time_v;
        let dv = crate::convert::dh_v;
        let st = |v: f64, lo: f64| ((v * 16.0 + 0.5).floor()).max(lo);
        (
            [
                st(dv(e.dly), 0.0) * u,
                st(tv(e.atk), 1.0) * u,
                st(dv(e.hld), 0.0) * u,
                st(tv(e.dec), 1.0) * u,
                st(tv(e.rel), 1.0) * u,
            ],
            true,
        )
    } else {
        (
            [
                e.dly.max(0.0),
                e.atk.max(0.0001),
                e.hld.max(0.0),
                e.dec.max(0.0001),
                e.rel.max(0.0001),
            ],
            false,
        )
    }
}

/// UNE ENVELOPPE D'AVANT DEVIENT UNE FORME SUSTAIN, au meme son. `bar` : la
/// mesure du projet en noires ; `tempo` : pour une enveloppe calee trop
/// longue pour une division (elle passe alors en millisecondes a ce tempo).
pub fn env_shape(e: &Env, bar: f64, tempo: f64) -> Conv {
    let mut approx = Vec::new();
    let k = env_k();
    let (t, synced) = env_times(e, bar);
    let [dl, at, hd, dc, rl] = t;
    let dc2 = dc * k / 4.0;
    let rl2 = rl * k / 4.0;
    let total = dl + at + hd + dc2 + rl2;
    // La course entiere : en secondes (libre), ou une division (calee) dont
    // la fin plate attend.
    let (span, sync) = if synced {
        match div_at_least(total, bar) {
            Some(d) => (d.beats(bar), Some(d)),
            None => {
                approx.push(format!(
                    "envelope of {total:.1} beats: longer than 8 bars D, in milliseconds at {tempo:.0} BPM"
                ));
                (total, None)
            }
        }
    } else {
        (total, None)
    };
    let x = |v: f64| (v / span).clamp(0.0, 1.0);
    let sus = e.sus.clamp(0.0, 1.0).max(SUS_FLOOR);
    let mut pts = Vec::new();
    if dl > 0.0 {
        pts.push(Point::step(0.0, 0.0));
        pts.push(Point::line(x(dl), 0.0));
    } else {
        pts.push(Point::line(0.0, 0.0));
    }
    let xa = x(dl + at);
    if hd > 0.0 {
        pts.push(Point::line(xa, 1.0));
        pts.push(Point::curve(x(dl + at + hd), 1.0, -k));
    } else {
        pts.push(Point::curve(xa, 1.0, -k));
    }
    let xd = x(dl + at + hd + dc2);
    let sus_i = pts.len();
    pts.push(Point::curve(xd, sus, -k));
    let xr = x(total);
    if xr < 1.0 - 1e-12 {
        pts.push(Point::line(xr, 0.0));
    }
    pts.push(Point::line(1.0, 0.0));
    let mut s = Shape::from_points(&pts);
    s.mode = Mode::Sustain;
    s.sus = sus_i;
    s.bipolar = false;
    s.amount = 1.0;
    s.smooth = 0.0;
    s.random = 0.0;
    s.phase = 0.0;
    match sync {
        Some(d) => s.sync = Some(d),
        None => {
            s.sync = None;
            let secs = if synced {
                total * 60.0 / tempo.max(1.0)
            } else {
                total
            };
            s.ms = secs * 1000.0;
            if s.ms > cp_shape::model::MS_MAX {
                approx.push(format!("envelope of {secs:.1} s: 60 s at most"));
            }
        }
    }
    s.validate();
    Conv {
        shape: s,
        approx,
        err: 0.0,
    }
}

// ---------------------------------------------------------------------------
// Les numeros de source
// ---------------------------------------------------------------------------

/// La table des numeros d'avant vers ceux des formes : (avant, forme).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CodeMap {
    pub pairs: Vec<(i32, i32)>,
}

impl CodeMap {
    /// `1:301,201:303`.
    pub fn to_text(&self) -> String {
        self.pairs
            .iter()
            .map(|(a, b)| format!("{a}:{b}"))
            .collect::<Vec<_>>()
            .join(",")
    }

    pub fn from_text(s: &str) -> CodeMap {
        let mut pairs: Vec<(i32, i32)> = Vec::new();
        for p in s.split(',') {
            let Some((a, b)) = p.split_once(':') else {
                continue;
            };
            let (Ok(a), Ok(b)) = (a.trim().parse::<i32>(), b.trim().parse::<i32>()) else {
                continue;
            };
            if pairs.iter().any(|q| q.0 == a) {
                continue;
            }
            pairs.push((a, b));
        }
        CodeMap { pairs }
    }

    /// Le numero d'aujourd'hui d'un numero (le meme s'il n'est pas d'avant).
    pub fn map(&self, code: i32) -> i32 {
        self.pairs
            .iter()
            .find(|p| p.0 == code)
            .map_or(code, |p| p.1)
    }

    /// Ajoute une paire (une deja la garde la sienne).
    pub fn add(&mut self, from: i32, to: i32) {
        if !self.pairs.iter().any(|p| p.0 == from) {
            self.pairs.push((from, to));
        }
    }

    /// Pose une paire : elle remplace celle du meme numero d'avant (une
    /// forme refaite dans un autre slot ; la table d'une piste ne doit pas
    /// garder l'ancien).
    pub fn set(&mut self, from: i32, to: i32) {
        match self.pairs.iter_mut().find(|p| p.0 == from) {
            Some(p) => p.1 = to,
            None => self.pairs.push((from, to)),
        }
    }

    /// Recale chaque lien de la piste (liens, liens sur liens, axes du pad).
    /// Rend le nombre de liens recales.
    pub fn apply(&self, t: &mut Track) -> usize {
        self.pairs
            .iter()
            .map(|&(a, b)| if a == b { 0 } else { t.retarget_slot(a, b) })
            .sum()
    }

    /// Les numeros d'un etat de parametre recales (un instantane d'avant).
    pub fn apply_state(&self, ps: &mut crate::model::PState) {
        fn walk(m: &CodeMap, s: &mut crate::model::Src) {
            s.slot = m.map(s.slot);
            for d in &mut s.dmods {
                walk(m, d);
            }
        }
        for s in &mut ps.srcs {
            walk(self, s);
        }
    }
}

/// Un numero que la migration remplace : la banque locale (1..8), la
/// globale d'avant (101..108), une enveloppe (201..204).
pub fn is_old_code(code: i32) -> bool {
    matches!(code, 1..=8 | 101..=108 | 201..=204)
}

/// Le reglage d'un slot de la banque mene par une source (un lien sur sa
/// vitesse, son lissage) : son reglage de forme (`Rate`, `Smooth`) et sa
/// base, normalisee pour la forme ; aucun pour la phase et la courbe (la
/// forme n'en a pas de curseur).
pub fn bank_dest(p: usize, base_norm: f64) -> Option<(u8, cp_shape::jsfx::Field, f64)> {
    use cp_shape::jsfx::Field;
    for i in 1..=8usize {
        if p == bank::rate(i) {
            let hz = 0.01 * 2000f64.powf(base_norm.clamp(0.0, 1.0));
            let (lo, hi) = Field::Rate.range();
            return Some((
                i as u8,
                Field::Rate,
                ((hz - lo) / (hi - lo)).clamp(0.0, 1.0),
            ));
        }
        if p == bank::slew(i) {
            let ms = 1000.0 * 2.0 * base_norm.clamp(0.0, 1.0).powi(2) / 3.0;
            let (lo, hi) = Field::Smooth.range();
            return Some((
                i as u8,
                Field::Smooth,
                ((ms - lo) / (hi - lo)).clamp(0.0, 1.0),
            ));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{PState, Src};

    #[test]
    fn an_old_sync_lands_on_the_division_of_the_same_length() {
        // En 4/4 : chaque synchro d'avant jusqu'a 8 mesures, exacte.
        for (s, name) in [
            (1, "1/16"),
            (2, "1/8"),
            (3, "1/4"),
            (4, "1/2"),
            (5, "1 bar"),
            (6, "2 bars"),
            (7, "4 bars"),
            (8, "8 bars"),
        ] {
            let (d, exact) = div_for_beats(old_sync_beats(s), 4.0);
            assert!(exact && d.name() == name, "{s} {}", d.name());
        }
        // « 1 bar » d'avant (4 noires) en 3/4 : 2 mesures en triolet.
        assert_eq!(
            div_for_beats(4.0, 3.0),
            (Div::from_name("2 bars T").unwrap(), true)
        );
        // En 7/8 : aucune n'y tombe, la plus proche.
        assert!(!div_for_beats(4.0, 3.5).1);
        // 16 et 32 mesures : 8 mesures, dit.
        let c = lfo_shape(
            &Lfo {
                sync: 9,
                ..Lfo::default()
            },
            4.0,
        );
        assert_eq!(c.shape.sync.map(Div::name), Some("8 bars"));
        assert!(c.approx.iter().any(|a| a.contains("16 bars")));
    }

    #[test]
    fn an_old_rate_stays_the_same_rate() {
        // Toute la course d'avant (0,01..20 Hz) tient telle quelle ; des pas
        // dont le nombre ne divise pas 16 tournent 16 / n fois plus vite
        // (20 Hz a 5 pas : 64 Hz, sous le kilohertz).
        for hz in [0.01, 0.5, 1.0, 7.3, 20.0] {
            let c = lfo_shape(
                &Lfo {
                    hz,
                    ..Lfo::default()
                },
                4.0,
            );
            assert_eq!(c.shape.hz, hz);
            assert!(c.approx.is_empty());
        }
        let st = lfo_shape(
            &Lfo {
                shape: 7,
                len: 5,
                hz: 20.0,
                ..Lfo::default()
            },
            4.0,
        );
        assert_eq!(st.shape.hz, 64.0);
        assert!(st.approx.is_empty(), "{:?}", st.approx);
    }

    #[test]
    fn a_fresh_global_of_before_becomes_a_bar_synced_sine() {
        let l = Lfo::from_norm(&crate::mods_old::fresh_vals(), 7);
        assert!(l.on && l.shape == 0 && l.sync == 5 && !l.uni && l.len == 16);
        assert!((l.hz - 1.0).abs() < 1e-9 && l.seed == 7);
        let c = lfo_shape(&l, 4.0);
        assert_eq!(c.shape.points(), Preset::Sine.points().as_slice());
        assert_eq!(c.shape.sync, Some(Div::BAR));
        assert!(c.shape.bipolar && c.shape.mode == Mode::Loop && c.shape.seed == 7);
        assert!(c.approx.is_empty() && c.err == 0.0);
    }

    #[test]
    fn every_old_shape_finds_its_preset_or_its_steps() {
        let at = |shape: u8, x: f64| {
            lfo_shape(
                &Lfo {
                    shape,
                    ..Lfo::default()
                },
                4.0,
            )
            .shape
            .value_in(x, 0.0, 0.0)
        };
        // Le triangle d'avant part de 0 : la phase du preset le recale.
        let t = lfo_shape(
            &Lfo {
                shape: 1,
                ..Lfo::default()
            },
            4.0,
        )
        .shape;
        assert_eq!(t.points(), Preset::Triangle.points().as_slice());
        assert!((t.value_at((0.25 + t.phase).fract()) - 0.5).abs() < 1e-12);
        assert!((at(2, 0.3) - 0.3).abs() < 1e-12, "Saw Up : le Ramp");
        assert!((at(3, 0.3) - 0.7).abs() < 1e-12, "Saw Down : le Saw");
        // Random : une marche tiree, random 1, la graine gardee.
        let r = lfo_shape(
            &Lfo {
                shape: 5,
                seed: 42,
                ..Lfo::default()
            },
            4.0,
        );
        assert_eq!((r.shape.random, r.shape.seed), (1.0, 42));
        // Le S&H d'un autre LFO : du bruit, dit.
        let sh = lfo_shape(
            &Lfo {
                shape: 6,
                sh: 3,
                ..Lfo::default()
            },
            4.0,
        );
        assert!(sh.approx.iter().any(|a| a.contains("LFO 3")));
        // Le mode « une fois par Play » : TRIGGER, dit.
        let os = lfo_shape(
            &Lfo {
                mode: 1,
                ..Lfo::default()
            },
            4.0,
        );
        assert_eq!(os.shape.mode, Mode::Trigger);
        assert!(!os.approx.is_empty());
        // 5 pas : une passe de 5 marches, a 16 / 5 de la vitesse.
        let mut st = Lfo {
            shape: 7,
            len: 5,
            hz: 2.0,
            ..Lfo::default()
        };
        st.steps[0] = 63;
        let s5 = lfo_shape(&st, 4.0).shape;
        assert_eq!(s5.len(), 6);
        assert!((s5.hz - 6.4).abs() < 1e-12 && s5.value_at(0.1) == 1.0);
    }

    #[test]
    fn an_envelope_keeps_its_times_and_its_sustain_point() {
        let e = Env {
            dly: 0.1,
            atk: 0.05,
            hld: 0.02,
            dec: 0.2,
            sus: 0.5,
            rel: 0.3,
            sync: 0,
        };
        let c = env_shape(&e, 4.0, 120.0);
        let s = &c.shape;
        let k = env_k();
        let total = 0.1 + 0.05 + 0.02 + (0.2 + 0.3) * k / 4.0;
        assert!((s.ms - total * 1000.0).abs() < 1e-9, "{}", s.ms);
        assert_eq!((s.mode, s.bipolar, s.sync), (Mode::Sustain, false, None));
        // Le retard en marche, le palier au bout de la chute.
        assert_eq!(s.points()[0].seg, cp_shape::Seg::Step);
        assert!((s.points()[s.sus].y - 0.5).abs() < 1e-12);
        assert!((s.sus_x() - (0.17 + 0.2 * k / 4.0) / total).abs() < 1e-12);
        // Un palier nul tient 1e-6 (le relacher reste exponentiel).
        let z = env_shape(&Env { sus: 0.0, ..e }, 4.0, 120.0).shape;
        assert_eq!(z.points()[z.sus].y, SUS_FLOOR);
        // Calee : une division qui la contient, la fin plate.
        let sy = env_shape(&Env { sync: 3, ..e }, 4.0, 120.0).shape;
        let d = sy.sync.unwrap();
        let (t, synced) = env_times(&Env { sync: 3, ..e }, 4.0);
        let beats = t[0] + t[1] + t[2] + (t[3] + t[4]) * k / 4.0;
        assert!(synced && d.beats(4.0) >= beats && sy.points().last().unwrap().y == 0.0);
        // L'ampli par defaut de CP Source : ENV 1 qui le suit.
        let a = Env::of_amp(&[]);
        assert!(a.atk > 0.0 && a.sus > 0.0);
    }

    #[test]
    fn old_codes_move_to_the_shapes_with_their_links() {
        let mut m = CodeMap::default();
        m.add(3, 301);
        m.add(201, 302);
        m.add(3, 399);
        assert_eq!(CodeMap::from_text(&m.to_text()), m);
        assert_eq!((m.map(3), m.map(201), m.map(231)), (301, 302, 231));
        let mut t = Track::default();
        let mut a = PState::default();
        a.add_source(3).unwrap();
        a.add_source(201).unwrap();
        a.srcs[1].depth = -0.4;
        a.srcs[1].dmods.push(Src::new(3, 0.2));
        a.srcs[1].pol = Some(crate::slots::Pol::Bi);
        t.params.insert("{A}#1".into(), a);
        t.pad.src_y = 201;
        assert_eq!(m.apply(&mut t), 4);
        let a = &t.params["{A}#1"];
        assert_eq!(
            (a.srcs[0].slot, a.srcs[1].slot, a.srcs[1].dmods[0].slot),
            (301, 302, 301)
        );
        assert_eq!(
            (a.srcs[1].depth, a.srcs[1].pol),
            (-0.4, Some(crate::slots::Pol::Bi))
        );
        assert_eq!(t.pad.src_y, 302);
        // Une seconde passe ne change rien.
        assert_eq!(m.apply(&mut t), 0);
        assert!(is_old_code(5) && is_old_code(104) && !is_old_code(301));
        // Un reglage de la banque mene : sa vitesse devient celle de la forme.
        let (s, f, b) = bank_dest(bank::rate(2), (1.0f64 / 0.01).ln() / 2000f64.ln()).unwrap();
        assert_eq!((s, f), (2, cp_shape::jsfx::Field::Rate));
        assert!((b - (1.0 - 0.01) / 999.99).abs() < 1e-9);
        assert!(bank_dest(bank::phase(2), 0.5).is_none());
    }
}
