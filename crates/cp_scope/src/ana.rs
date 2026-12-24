//! L'analyse d'une source a l'image : son spectre, ses bandes lissees, leurs
//! cretes. Une seule fois par image, quel que soit le nombre de vues.

use crate::Source;
use crate::fft::Fft;
use crate::tone::{F0, F1, FLOOR, LIFT, NB, db, hz_at, tilt};

/// Ce que lit une plage de frequences dans un spectre : le plus fort de ses
/// raies, ou entre deux raies quand elle est plus fine qu'elles.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Bin {
    a: u32,
    /// Fin exclue ; 0 : une lecture entre `a` et la suivante.
    b: u32,
    t: f32,
}

impl Bin {
    /// De `f0` a `f1` Hz, pour un spectre de `n` points a `sr`.
    pub fn new(f0: f32, f1: f32, n: usize, sr: f64) -> Bin {
        let k = n as f32 / sr as f32;
        let top = n as u32 / 2;
        let (p, q) = (f0 * k, f1 * k);
        if q - p > 1.5 {
            let a = (p as u32).min(top);
            let b = (q as u32 + 1).min(top);
            // Au-dela de la moitie de la frequence : rien.
            return Bin {
                a,
                b: b.max(1),
                t: 0.0,
            };
        }
        let c = (p + q) * 0.5;
        Bin {
            a: (c as u32).min(top),
            b: 0,
            t: c.fract(),
        }
    }

    #[inline]
    pub fn read(&self, s: &[f32]) -> f32 {
        if self.b > 0 {
            let r = self.a as usize..(self.b as usize).min(s.len());
            return s.get(r).map_or(0.0, |v| {
                v.iter().fold(0.0, |m, &x| if x > m { x } else { m })
            });
        }
        let i = self.a as usize;
        let at = |i: usize| s.get(i).copied().unwrap_or(0.0);
        at(i) * (1.0 - self.t) + at(i + 1) * self.t
    }
}

/// La taille d'une analyse de `at44` points a 44,1 kHz : la meme duree, a la
/// puissance de deux pres, a toute frequence d'echantillonnage.
pub(crate) fn size(at44: usize, sr: f64) -> usize {
    let k = (sr / 46_000.0).log2().round().clamp(-2.0, 2.0);
    (at44 as f64 * k.exp2()) as usize
}

/// Un spectre pret a lire.
#[derive(Clone, Debug, Default)]
pub(crate) struct Spec {
    /// Les niveaux de chaque raie (1 : pleine echelle), et ou elle penche.
    pub a: Vec<f32>,
    pub pan: Vec<f32>,
    pub n: usize,
    /// Rien n'y est audible (les tables ne sont pas a jour).
    pub silent: bool,
    /// Ou finissait la derniere lecture (0 : jamais).
    pub end: u64,
}

impl Spec {
    /// Analyse les `n` echantillons avant `end`.
    pub fn read(&mut self, f: &mut Fft, src: &Source, end: u64, n: usize, pan: bool) {
        if self.a.len() != n / 2 {
            self.a = vec![0.0; n / 2];
            self.pan = vec![0.0; n / 2];
        }
        (self.n, self.end) = (n, end);
        self.silent = src.silent(end, n);
        if self.silent {
            return;
        }
        let plan = f.plan(n);
        f.take(n);
        // La fenetre et les tampons sont a la meme caisse : on les separe.
        let (mut re, mut im) = (std::mem::take(&mut f.re), std::mem::take(&mut f.im));
        src.read(end, f.window(plan), &mut re[..n], &mut im[..n]);
        (f.re, f.im) = (re, im);
        f.run(plan);
        f.levels(n, &mut self.a, pan.then_some(&mut self.pan[..]));
    }
}

/// Les bandes du spectre d'une source et leurs cretes.
#[derive(Clone, Debug)]
pub(crate) struct Bands {
    pub b: [f32; NB],
    pub peak: [f32; NB],
    /// Le niveau de chaque bande sans ses voisines : ce qu'on lit dessus.
    exact: [f32; NB],
    bins: Vec<Bin>,
    tilt: Vec<f32>,
    of: (usize, u64),
    fresh: bool,
}

/// Une bande sans rien.
const NOTHING: f32 = -140.0;

impl Default for Bands {
    fn default() -> Bands {
        Bands {
            b: [NOTHING; NB],
            peak: [NOTHING; NB],
            exact: [NOTHING; NB],
            bins: Vec::new(),
            tilt: Vec::new(),
            of: (0, 0),
            fresh: true,
        }
    }
}

impl Bands {
    /// Suit le spectre (`None` : le silence) ; vrai si l'image change.
    pub fn follow(&mut self, s: Option<&Spec>, sr: f64, dt: f32) -> bool {
        let mut raw = [NOTHING; NB];
        let mut own = [NOTHING; NB];
        if let Some(s) = s {
            if self.of != (s.n, sr.to_bits()) {
                self.of = (s.n, sr.to_bits());
                self.bins.clear();
                self.tilt.clear();
                for i in 0..NB {
                    let (a, b) = (
                        hz_at(i as f32 / NB as f32),
                        hz_at((i + 1) as f32 / NB as f32),
                    );
                    self.bins.push(Bin::new(a, b, s.n, sr));
                    self.tilt.push(tilt(a) + LIFT);
                }
            }
            let mut o = [0.0f32; NB];
            for ((o, b), t) in o.iter_mut().zip(&self.bins).zip(&self.tilt) {
                *o = db(b.read(&s.a)) + t;
            }
            (raw, own) = (o, o);
            // Lisse ; mais une bande bien plus forte que ses voisines (un son
            // pur) garde son niveau.
            for i in 1..NB - 1 {
                let v = (o[i - 1] + 2.0 * o[i] + o[i + 1]) / 4.0;
                let e = o[i] - v;
                let t = ((e - 4.0) / 10.0).clamp(0.0, 1.0);
                raw[i] = v + e * t * t * (3.0 - 2.0 * t);
            }
        }
        // Monte en 12 ms, descend en 130.
        let (mut up, mut dn) = (1.0 - (-dt / 0.012).exp(), 1.0 - (-dt / 0.13).exp());
        if std::mem::take(&mut self.fresh) {
            (up, dn) = (1.0, 1.0);
        }
        let mut moved = false;
        for ((b, p), r) in self.b.iter_mut().zip(&mut self.peak).zip(raw) {
            let v = *b + (r - *b) * if r > *b { up } else { dn };
            let q = v.max(*p - dt * 9.0);
            moved |= (v.max(FLOOR) - b.max(FLOOR)).abs() > 0.02;
            moved |= (q.max(FLOOR) - p.max(FLOOR)).abs() > 0.02;
            *b = v.max(NOTHING);
            *p = q.max(NOTHING);
        }
        for (e, r) in self.exact.iter_mut().zip(own) {
            *e = (*e + (r - *e) * if r > *e { up } else { dn }).max(NOTHING);
        }
        moved
    }

    /// Le niveau de la bande sous la place `x` (0..1), en dB vrais (sans la
    /// pente d'affichage) : 0 pour un sinus de pleine echelle.
    pub fn true_db(&self, x: f32) -> f32 {
        let i = ((x * NB as f32) as usize).min(NB - 1);
        self.exact[i] - LIFT - tilt(hz_at(i as f32 / NB as f32))
    }

    /// Les bandes entre deux frequences, sur un axe logarithmique.
    pub fn curve(&self, f0: f32, f1: f32, out: &mut [f32]) {
        let n = out.len();
        let k = (F1 / F0).ln();
        for (i, o) in out.iter_mut().enumerate() {
            let t = if n > 1 {
                i as f32 / (n - 1) as f32
            } else {
                0.0
            };
            let f = f0 * (f1 / f0).powf(t);
            let u = ((f / F0).ln() / k * NB as f32 - 0.5).clamp(0.0, (NB - 1) as f32);
            let j = (u as usize).min(NB - 2);
            let q = u - j as f32;
            let v = self.b[j] * (1.0 - q) + self.b[j + 1] * q;
            *o = if v <= NOTHING + 1.0 { -120.0 } else { v };
        }
    }
}

/// Ce que les vues demandent de l'analyse d'une source.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Need {
    /// Le spectre court (4096), avec ses bandes ; ou penche chaque raie.
    pub short: bool,
    pub pan: bool,
    /// Le long (8192).
    pub long: bool,
}

/// L'analyse d'une source, gardee d'une image a l'autre.
#[derive(Clone, Debug, Default)]
pub(crate) struct Ana {
    pub id: Option<u32>,
    pub short: Spec,
    pub long: Spec,
    pub bands: Bands,
    /// Les bandes ont bouge a cette image.
    pub moved: bool,
    seen: u64,
    /// Ce qu'on lui demandait a l'image d'avant.
    had: Need,
    /// Depuis combien de temps rien n'est arrive (s).
    dry: f32,
    /// Combien d'echantillons sont arrives depuis l'image d'avant.
    pub new: u64,
}

/// Sans rien de neuf pendant ce temps, la source se tait.
const DRY_S: f32 = 0.3;

impl Ana {
    pub fn step(&mut self, id: u32, src: &Source, f: &mut Fft, need: Need, dt: f32) {
        if self.id != Some(id) || src.count() < self.seen {
            *self = Ana {
                id: Some(id),
                seen: src.count(),
                ..Ana::default()
            };
        }
        self.new = src.count() - self.seen;
        self.dry = if self.new > 0 { 0.0 } else { self.dry + dt };
        self.seen = src.count();
        let sr = src.srate();
        let mute = self.mute() || sr <= 0.0;
        let had = std::mem::replace(&mut self.had, need);
        if need.short || need.pan {
            if !had.short {
                // Personne ne la regardait : elle repart d'ici.
                self.bands = Bands::default();
            }
            if !mute && (self.short.end != src.count() || need.pan != had.pan) {
                self.short
                    .read(f, src, src.count(), size(4096, sr), need.pan);
            }
            let s = (!mute && !self.short.silent).then_some(&self.short);
            self.moved = self.bands.follow(s, sr, dt);
        }
        if need.long && !mute && self.long.end != src.count() {
            self.long.read(f, src, src.count(), size(8192, sr), false);
        }
    }

    /// Du son est arrive depuis l'image d'avant.
    pub fn behind(&self, src: &Source) -> bool {
        src.count() != self.seen
    }

    /// Le son de cette analyse a recommence (une autre piste).
    pub fn restarted(&self, src: &Source) -> bool {
        src.count() < self.seen
    }

    /// Plus rien n'arrive.
    pub fn mute(&self) -> bool {
        self.dry > DRY_S
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::src::tests::{feed, sine};
    use crate::tone::x_of;

    #[test]
    fn a_tone_reads_its_level_at_its_place() {
        for sr in [44_100.0, 48_000.0, 96_000.0, 192_000.0] {
            for hz in [110.0f32, 1000.0, 9000.0] {
                let x = sine(sr, f64::from(hz), 0.25, 0.0, 0.5);
                let mut s = Source::new();
                feed(&mut s, sr, &x, &x);
                let mut a = Ana::default();
                let mut f = Fft::default();
                let need = Need {
                    short: true,
                    pan: true,
                    long: true,
                };
                a.step(3, &s, &mut f, need, 0.016);
                let top = (0..NB)
                    .max_by(|&i, &j| a.bands.b[i].total_cmp(&a.bands.b[j]))
                    .unwrap();
                let at = (top as f32 + 0.5) / NB as f32;
                assert!((at - x_of(hz)).abs() < 0.02, "{sr} {hz} : {}", hz_at(at));
                // -12 dB, a la fenetre et au lissage pres.
                let got = a.bands.true_db(at);
                assert!((-13.8..=-11.8).contains(&got), "{sr} {hz} : {got}");
            }
        }
    }

    #[test]
    fn each_line_leans_where_it_sounds() {
        let sr = 48_000.0;
        let a = sine(sr, 500.0, 0.4, 0.0, 0.5);
        let b = sine(sr, 3000.0, 0.4, 0.0, 0.5);
        let c = sine(sr, 8000.0, 0.4, 0.0, 0.5);
        let l: Vec<f32> = a.iter().zip(&c).map(|(a, c)| a + c).collect();
        let r: Vec<f32> = b.iter().zip(&c).map(|(b, c)| b + c).collect();
        let mut s = Source::new();
        feed(&mut s, sr, &l, &r);
        let (mut p, mut f) = (Spec::default(), Fft::default());
        p.read(&mut f, &s, s.count(), 4096, true);
        let at = |hz: f64| p.pan[(hz * 4096.0 / sr).round() as usize];
        assert!(at(500.0) < -0.95 && at(3000.0) > 0.95 && at(8000.0).abs() < 0.05);
    }

    #[test]
    fn the_curve_goes_down_when_the_sound_stops_coming() {
        let sr = 48_000.0;
        let x = sine(sr, 1000.0, 0.5, 0.0, 0.5);
        let mut s = Source::new();
        feed(&mut s, sr, &x, &x);
        let (mut a, mut f) = (Ana::default(), Fft::default());
        let need = Need {
            short: true,
            ..Need::default()
        };
        a.step(0, &s, &mut f, need, 0.016);
        let top = a.bands.b.iter().copied().fold(f32::MIN, f32::max);
        assert!(top > -10.0);
        // Une image sans son neuf ne fait rien tomber.
        a.step(0, &s, &mut f, need, 0.016);
        assert!(a.bands.b.iter().copied().fold(f32::MIN, f32::max) > top - 0.5);
        let mut n = 0;
        while n < 2000 {
            a.step(0, &s, &mut f, need, 0.016);
            n += 1;
            if a.mute() && !a.moved {
                break;
            }
        }
        assert!(n < 700, "{n}");
        assert!(a.bands.peak.iter().all(|&v| v <= FLOOR));
    }
}
