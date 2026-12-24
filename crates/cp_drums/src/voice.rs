//! Les coups : chacun rend un signal a la frequence du rendu ([`FS`]), dans
//! une echelle libre (le niveau final vient de [`crate::finish`]).
//!
//! Les modeles sont ceux des circuits et des instruments : une grosse caisse
//! est un sinus dont la hauteur tombe ; une caisse claire, deux modes et des
//! timbres ; un clap, des rafales ; une charleston de boite, six carres
//! inharmoniques dans des passe-bandes ; une peau, des modes de Bessel.

use std::f64::consts::TAU;

use crate::dsp::*;

/// Le silence d'une chute : rendre jusqu'a -72 dB (la fin est coupee apres).
fn span(t60: f64) -> usize {
    n(t60 * 1.2 + 0.01)
}

/// Une grosse caisse (et les toms, les congas : des sinus qui tombent).
#[derive(Clone, Copy)]
pub struct Thump {
    /// La hauteur ou elle s'installe.
    pub hz: f64,
    /// Ce qui s'ajoute au depart et sa duree (ms) : le punch, puis la peau.
    pub sweep: [(f64, f64); 2],
    /// De combien la hauteur glisse encore pendant la chute (0,05 = 5 %).
    pub sag: f64,
    pub t60: f64,
    /// Le corps tient, en ms, avant de tomber.
    pub hold: f64,
    pub drive: f64,
    pub bias: f64,
    /// Le clic de la batte : niveau, couleur (Hz), duree (ms, -60 dB).
    pub click: (f64, f64, f64),
}

impl Default for Thump {
    fn default() -> Thump {
        Thump {
            hz: 50.0,
            sweep: [(0.0, 1.0); 2],
            sag: 0.0,
            t60: 0.5,
            hold: 0.0,
            drive: 1.0,
            bias: 0.0,
            click: (0.0, 3000.0, 10.0),
        }
    }
}

pub fn thump(p: &Thump, seed: u64) -> Vec<f64> {
    let hold = n(p.hold / 1000.0);
    let len = hold + span(p.t60);
    let mut env = Fall::new(p.t60);
    let mut sw = p.sweep.map(|(a, ms)| (a, Fall::new(ms / 1000.0 * 6.908)));
    // Le glissement lent : toute la chute y passe.
    let mut slow = Fall::new(p.t60 * 1.5);
    let mut ph = 0.0f64;
    let mut out = Vec::with_capacity(len);
    for i in 0..len {
        let a = if i < hold { 1.0 } else { env.step() };
        let mut f = p.hz * (1.0 - p.sag * (1.0 - slow.step()));
        for (hz, e) in &mut sw {
            f += *hz * e.step();
        }
        out.push((TAU * ph).sin() * a);
        ph = (ph + f / FS).fract();
    }
    if p.drive > 0.0 {
        sat(&mut out, p.drive, p.bias);
    }
    let (lv, hz, ms) = p.click;
    if lv > 0.0 {
        mix(&mut out, &tick(hz, 0.8, ms, seed), lv, 0);
    }
    out
}

/// Un clic : un souffle tres court autour de `hz`, crete a 1.
pub fn tick(hz: f64, q: f64, ms: f64, seed: u64) -> Vec<f64> {
    let mut r = Rng::new(seed);
    let mut e = Fall::new(ms / 1000.0);
    let mut f = Svf::new(hz, q);
    let mut v: Vec<f64> = (0..span(ms / 1000.0))
        .map(|_| f.run(white(&mut r) * e.step()).bp)
        .collect();
    unit_peak(&mut v);
    v
}

/// Un souffle colore : une bande, une attaque, une chute en deux temps.
#[derive(Clone, Copy)]
pub struct Hiss {
    pub hp: f64,
    pub lp: f64,
    /// Une bosse dans la bande : frequence, Q, niveau (0 : aucune).
    pub peak: (f64, f64, f64),
    /// La montee, en ms.
    pub rise: f64,
    pub t60: f64,
    /// La premiere chute : sa part (0..1) et sa duree (s).
    pub snap: (f64, f64),
}

impl Default for Hiss {
    fn default() -> Hiss {
        Hiss {
            hp: 1000.0,
            lp: 12_000.0,
            peak: (3000.0, 1.0, 0.0),
            rise: 0.0,
            t60: 0.2,
            snap: (0.0, 0.02),
        }
    }
}

pub fn hiss(p: &Hiss, seed: u64) -> Vec<f64> {
    let mut r = Rng::new(seed);
    let (mut slow, mut fast) = (Fall::new(p.t60), Fall::new(p.snap.1));
    let (mut h1, mut h2) = (Svf::new(p.hp, 0.6), Svf::new(p.hp, 0.9));
    let (mut l1, mut l2) = (Svf::new(p.lp, 0.6), Svf::new(p.lp, 0.9));
    let mut pk = Svf::new(p.peak.0, p.peak.1);
    let rise = n(p.rise / 1000.0);
    (0..rise + span(p.t60))
        .map(|i| {
            let x = l2.run(l1.run(white(&mut r)).lp).lp;
            let y = h2.run(h1.run(x).hp).hp + p.peak.2 * pk.run(x).bp;
            let up = if i < rise {
                (i as f64 + 1.0) / rise as f64
            } else {
                1.0
            };
            let e = if i < rise {
                1.0
            } else {
                (1.0 - p.snap.0) * slow.step() + p.snap.0 * fast.step()
            };
            y * up * e
        })
        .collect()
}

/// Une caisse claire : des modes (la peau, le fut), les timbres, le coup.
#[derive(Clone, Copy)]
pub struct Snare<'a> {
    pub modes: &'a [Mode],
    /// La hauteur de depart (fois) et sa chute (ms).
    pub bend: (f64, f64),
    /// Le niveau des timbres contre la peau.
    pub wires: f64,
    pub hiss: Hiss,
    /// Le coup de baguette : niveau, couleur, duree (ms).
    pub crack: (f64, f64, f64),
    pub drive: f64,
}

pub fn snare(p: &Snare<'_>, seed: u64) -> Vec<f64> {
    let mut out = Vec::new();
    for (k, m) in p.modes.iter().enumerate() {
        let t = Thump {
            hz: m.0,
            sweep: [(m.0 * (p.bend.0 - 1.0), p.bend.1), (0.0, 1.0)],
            t60: m.1,
            drive: 0.0,
            ..Thump::default()
        };
        mix(&mut out, &thump(&t, seed + k as u64), m.2, 0);
    }
    unit_peak(&mut out);
    let mut w = hiss(&p.hiss, seed ^ 0x51);
    unit_peak(&mut w);
    mix(&mut out, &w, p.wires, 0);
    let (lv, hz, ms) = p.crack;
    if lv > 0.0 {
        mix(&mut out, &tick(hz, 0.7, ms, seed ^ 0x77), lv, 0);
    }
    unit_peak(&mut out);
    if p.drive > 0.0 {
        sat(&mut out, p.drive, 0.08);
    }
    out
}

/// Un clap : des rafales serrees, puis la queue de la salle.
#[derive(Clone, Copy)]
pub struct Clap {
    pub hz: f64,
    pub q: f64,
    pub bursts: usize,
    pub gap_ms: f64,
    /// La chute d'une rafale (s) et celle de la queue.
    pub burst: f64,
    pub tail: f64,
    /// Le niveau de la queue contre les rafales.
    pub tail_lv: f64,
    /// L'air au-dessus de la bande.
    pub air: f64,
    pub drive: f64,
}

pub fn clap(p: &Clap, seed: u64) -> Vec<f64> {
    let mut r = Rng::new(seed);
    // Les mains ne tombent pas ensemble : l'ecart varie un peu. Le meme des
    // deux cotes d'un clap stereo (la graine paire).
    let mut j = Rng::new(seed / 2 + 7);
    let mut at = vec![0usize];
    for _ in 1..p.bursts {
        let last = at[at.len() - 1];
        at.push(last + n(p.gap_ms / 1000.0 * j.range(0.85, 1.15)));
    }
    let last = at[at.len() - 1];
    let len = last + span(p.tail);
    let mut env = vec![0.0f64; len];
    for (k, &s) in at.iter().enumerate() {
        let g = if k + 1 == at.len() { 1.0 } else { 0.8 };
        let mut e = Fall::new(p.burst);
        // Une rafale coupe la precedente (la meme main, une autre paume).
        let end = at.get(k + 1).copied().unwrap_or(len);
        for v in &mut env[s..end] {
            *v = g * e.step();
        }
    }
    let mut tail = Fall::new(p.tail);
    for v in &mut env[last..] {
        *v += p.tail_lv * tail.step();
    }
    let (mut b, mut b2) = (Svf::new(p.hz, p.q), Svf::new(p.hz * 1.9, p.q));
    let mut h = Svf::new(p.hz * 3.5, 0.7);
    let mut l = Svf::new(13_000.0, 0.7);
    let mut out: Vec<f64> = env
        .iter()
        .map(|e| {
            let x = white(&mut r) * e;
            b.run(x).bp + 0.35 * b2.run(x).bp + p.air * l.run(h.run(x).hp).lp
        })
        .collect();
    unit_peak(&mut out);
    if p.drive > 0.0 {
        sat(&mut out, p.drive, 0.05);
    }
    out
}

/// Les six oscillateurs de la charleston des vieilles boites (Hz).
const SIX: [f64; 6] = [205.3, 304.4, 369.6, 522.7, 540.0, 800.0];

/// Du metal : six carres inharmoniques et leurs produits, dans deux bandes.
#[derive(Clone, Copy)]
pub struct Metal {
    /// Les six frequences, fois.
    pub tune: f64,
    /// La part des produits deux a deux (un spectre plus dense).
    pub cross: f64,
    pub bands: [(f64, f64, f64); 2],
    pub hp: f64,
    pub noise: f64,
    pub t60: f64,
    /// La premiere chute : sa part et sa duree (s).
    pub snap: (f64, f64),
    pub drive: f64,
}

pub fn metal(p: &Metal, seed: u64) -> Vec<f64> {
    let mut r = Rng::new(seed);
    let mut osc: Vec<Pulse> = SIX
        .iter()
        .map(|f| Pulse::new(f * p.tune, r.unit(), 0.5))
        .collect();
    let (mut slow, mut fast) = (Fall::new(p.t60), Fall::new(p.snap.1));
    let mut b = p.bands.map(|(hz, q, _)| Svf::new(hz, q));
    let (mut h1, mut h2) = (Svf::new(p.hp, 0.55), Svf::new(p.hp, 1.3));
    let mut l = Svf::new(17_000.0, 0.7);
    let mut out: Vec<f64> = (0..span(p.t60))
        .map(|_| {
            let mut s = [0.0; 6];
            for (v, o) in s.iter_mut().zip(&mut osc) {
                *v = o.step();
            }
            let sum: f64 = s.iter().sum::<f64>() / 6.0;
            let x = sum * (1.0 - p.cross)
                + p.cross * 0.5 * (s[0] * s[4] + s[1] * s[3] + s[2] * s[5])
                + p.noise * 0.4 * white(&mut r);
            let y: f64 = b
                .iter_mut()
                .zip(&p.bands)
                .map(|(f, (_, _, g))| f.run(x).bp * g)
                .sum();
            let e = (1.0 - p.snap.0) * slow.step() + p.snap.0 * fast.step();
            l.run(h2.run(h1.run(y).hp).hp).lp * e
        })
        .collect();
    unit_peak(&mut out);
    if p.drive > 0.0 {
        sat(&mut out, p.drive, 0.0);
    }
    out
}

/// Un plateau : beaucoup de modes tires au hasard entre deux frequences, les
/// aigus plus brefs, et une cloche.
#[derive(Clone, Copy)]
pub struct Plate<'a> {
    pub modes: usize,
    pub lo: f64,
    pub hi: f64,
    /// La chute a 1 kHz (s) et de combien les aigus la raccourcissent.
    pub t60: f64,
    pub tilt: f64,
    /// La pente du spectre (dB par octave).
    pub slope: f64,
    pub bell: &'a [Mode],
    /// La baguette : duree du contact (ms), souffle.
    pub stick: (f64, f64),
    /// Le souffle du plateau (niveau, passe-haut, chute).
    pub wash: (f64, f64, f64),
}

pub fn plate(p: &Plate<'_>, seed: u64) -> Vec<f64> {
    // Les memes modes des deux cotes, d'autres niveaux et d'autres phases.
    let mut shared = Rng::new(seed / 2 + 31);
    let mut r = Rng::new(seed ^ 0xC1);
    let oct = (p.hi / p.lo).log2();
    let mut modes: Vec<Mode> = (0..p.modes)
        .map(|i| {
            // Reguliers en octaves, plus serres vers le haut, puis bouges.
            let u = ((i as f64 + shared.unit()) / p.modes as f64).powf(0.75);
            let f = p.lo * 2f64.powf(u * oct);
            let k = (f / 1000.0).log2();
            let t = p.t60 * 2f64.powf(-p.tilt * k) * shared.range(0.7, 1.3);
            let a = 10f64.powf(p.slope * k / 20.0) * r.range(0.35, 1.0);
            Mode(f, t.max(0.02), if r.unit() < 0.5 { a } else { -a })
        })
        .collect();
    modes.extend(p.bell);
    let long = modes
        .iter()
        .map(|m| m.1)
        .fold(0.0, f64::max)
        .min(p.t60 * 1.6);
    let hit = strike(p.stick.0, p.stick.1, seed ^ 0x3);
    let mut out = ring(&modes, &hit, span(long));
    unit_peak(&mut out);
    let (lv, hz, t) = p.wash;
    if lv > 0.0 {
        let mut w = hiss(
            &Hiss {
                hp: hz,
                lp: 16_000.0,
                t60: t,
                snap: (0.5, t * 0.25),
                ..Hiss::default()
            },
            seed ^ 0x9,
        );
        unit_peak(&mut w);
        mix(&mut out, &w, lv, 0);
    }
    out
}

/// Une peau ou une barre frappee : ses modes, la baguette.
pub fn struck(modes: &[Mode], contact_ms: f64, noise: f64, seed: u64) -> Vec<f64> {
    let long = modes.iter().map(|m| m.1).fold(0.0, f64::max);
    ring(modes, &strike(contact_ms, noise, seed), span(long))
}

/// Deux carres dans une bande : la cloche des boites.
pub fn bell(hz: (f64, f64), band: (f64, f64), t60: f64, snap: (f64, f64)) -> Vec<f64> {
    let (mut a, mut b) = (Pulse::new(hz.0, 0.0, 0.5), Pulse::new(hz.1, 0.0, 0.5));
    let (mut slow, mut fast) = (Fall::new(t60), Fall::new(snap.1));
    let (mut f, mut h) = (Svf::new(band.0, band.1), Svf::new(hz.0 * 0.8, 0.7));
    let mut out: Vec<f64> = (0..span(t60))
        .map(|_| {
            let x = 0.55 * a.step() + 0.45 * b.step();
            let y = 0.35 * h.run(x).hp + f.run(x).bp;
            y * ((1.0 - snap.0) * slow.step() + snap.0 * fast.step())
        })
        .collect();
    unit_peak(&mut out);
    out
}

/// Des grains (perles, maillons, sonnailles) : `count` petits chocs tires sur
/// `spread` secondes, plus denses au debut, dans des resonances aigues.
#[derive(Clone, Copy)]
pub struct Grains<'a> {
    pub count: usize,
    pub spread: f64,
    pub modes: &'a [Mode],
    /// Le souffle entre les grains (niveau, passe-haut).
    pub air: (f64, f64),
    pub t60: f64,
}

pub fn grains(p: &Grains<'_>, seed: u64) -> Vec<f64> {
    let mut r = Rng::new(seed);
    let len = n(p.spread) + span(p.t60);
    let mut hit = vec![0.0; len];
    for k in 0..p.count {
        // Le premier choc est au depart : pas de silence.
        let at = if k == 0 {
            0
        } else {
            n(p.spread * r.unit().powf(1.6))
        };
        let g = (1.0 - 0.6 * at as f64 / n(p.spread).max(1) as f64) * r.range(0.4, 1.0);
        for (i, v) in strike(0.12, 1.5, seed + k as u64 * 17).iter().enumerate() {
            hit[at + i] += v * g;
        }
    }
    let mut out = ring(p.modes, &hit, len);
    unit_peak(&mut out);
    if p.air.0 > 0.0 {
        let mut w = hiss(
            &Hiss {
                hp: p.air.1,
                lp: 15_000.0,
                rise: 2.0,
                t60: p.t60.max(p.spread),
                ..Hiss::default()
            },
            seed ^ 0xA1,
        );
        unit_peak(&mut w);
        mix(&mut out, &w, p.air.0, 0);
    }
    out
}

/// Un sinus dont la hauteur va de `a` a `b` (en exponentielle) en `ms`.
pub fn glide(a: f64, b: f64, ms: f64, t60: f64, drive: f64) -> Vec<f64> {
    let k = n(ms / 1000.0).max(1) as f64;
    let mut e = Fall::new(t60);
    let mut ph = 0.0f64;
    let mut out: Vec<f64> = (0..span(t60))
        .map(|i| {
            let f = a * (b / a).powf((i as f64 / k).min(1.0));
            let y = (TAU * ph).sin() * e.step();
            ph = (ph + f / FS).fract();
            y
        })
        .collect();
    if drive > 0.0 {
        sat(&mut out, drive, 0.0);
    }
    out
}
