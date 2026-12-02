//! L'oreille : ce que la guitare joue, entendu par l'entree de la carte son.
//!
//! Le son arrive par morceaux (`Ear::push`). Une ATTAQUE (le mediator, un
//! doigt) se voit a l'energie de l'aigu (la difference d'un echantillon au
//! suivant) qui saute au-dessus de ce qui sonnait juste avant. Apres une
//! attaque :
//! - en accords, on laisse passer le bruit de l'attaque (20 ms), on ecoute
//!   85 ms, et l'on retire le spectre d'avant l'attaque (l'accord precedent
//!   qui sonne encore). Ce qui reste se compare aux 3 500 doigtes de
//!   l'outil (drop 2, drop 3, shells, sans fondamentale, ouverts) : chaque
//!   pic de 60 a 1600 Hz est explique s'il tombe sur une harmonique d'une
//!   note du doigte ; le meilleur gagne les pics qu'il explique, perd ceux
//!   qu'il laisse et les notes sans fondamentale. L'accord se nomme a partir
//!   de ses notes, et ses cases disent ou la main etait. Une seconde ecoute,
//!   deux fois plus longue (la basse s'y lit mieux), corrige si elle entend
//!   autre chose. (Une recherche note par note, l'estimation-annulation de
//!   Klapuri, se trompait d'octave sur les cordes pincees : un accord de
//!   guitare se reconnait mieux comme un doigte entier.)
//! - en melodie, la note que l'attaque vient de jouer : le spectre de 85 ms
//!   apres (15 ms passes), moins celui d'avant (la note precedente sonne
//!   encore) ; une note liee (sans attaque) se voit quand la hauteur (YIN,
//!   l'accordeur : le module la fournit) change et tient trois lectures.
//!
//! Les delais (de la premiere corde touchee a la decision, hors carte son)
//! se mesurent dans les tests : 103 a 109 ms pour un accord (95 % nommes
//! comme leurs notes, sur 336 accords grattes de synthese), 100 a 110 ms
//! pour une note.

use std::collections::VecDeque;

use crate::detect::recognize;
use crate::dsp::magnitude;
use crate::theory::Chord;

/// Les notes que la guitare peut jouer (accordage standard, 24 cases).
pub const LOW: u8 = 40;
pub const HIGH: u8 = 88;

/// Ce que l'oreille ecoute.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EarMode {
    Chords,
    Notes,
}

/// Ce que l'oreille a entendu.
#[derive(Clone, Debug, PartialEq)]
pub enum Heard {
    /// Un accord : ses notes (MIDI, de la grave a l'aigue), le doigte qui
    /// les joue, son nom, l'echantillon de l'attaque, et si c'est la seconde
    /// ecoute.
    Chord {
        notes: Vec<u8>,
        frets: [i8; 6],
        chord: Chord,
        at: u64,
        late: bool,
    },
    /// Une note seule (melodie) et l'echantillon ou elle commence.
    Note { midi: u8, at: u64 },
}

/// Une ecoute a faire : l'attaque, et laquelle.
#[derive(Clone, Copy, Debug)]
enum Todo {
    Early(u64),
    Late(u64),
    Note(u64),
}

/// La hauteur d'un bout de son (Hz), ou rien : fournie par le module
/// (l'accordeur YIN), une fonction simple dans les tests.
pub type PitchFn<'a> = &'a dyn Fn(&[f32], f64) -> Option<f64>;

pub struct Ear {
    sr: f64,
    pub mode: EarMode,
    /// Les derniers echantillons (anneau) ; `pos` : le numero du prochain.
    ring: Vec<f32>,
    pos: u64,
    /// Un pas d'analyse des attaques (5 ms).
    hop: usize,
    acc_hf: f64,
    acc_lv: f64,
    acc_n: usize,
    prev: f32,
    /// L'energie de l'aigu des derniers pas.
    hist: VecDeque<f64>,
    last_onset: Option<u64>,
    todo: Vec<Todo>,
    /// La note de melodie qui sonne, son niveau a son debut, et la
    /// candidate d'une note liee (et combien de fois vue).
    note: Option<u8>,
    note_lv: f32,
    seen: Option<u8>,
    seen_n: u8,
    hops: u64,
    /// Le niveau efficace du dernier pas.
    level: f32,
    /// L'accord de la premiere ecoute (la seconde ne redit pas le meme).
    early: Option<Chord>,
    /// Le nom des dieses (la tonalite courante).
    pub sharp: bool,
}

/// Les fenetres : courte (accords, premiere ecoute), longue (seconde), et
/// celle d'une note.
fn win(sr: f64, s: f64) -> usize {
    ((sr * s) as usize).next_power_of_two()
}

impl Ear {
    pub fn new(sr: f64) -> Ear {
        let sr = if sr > 1000.0 { sr } else { 48000.0 };
        let cap = win(sr, 0.17) * 4;
        Ear {
            sr,
            mode: EarMode::Chords,
            ring: vec![0.0; cap],
            pos: 0,
            hop: ((256.0 * sr / 48000.0).round() as usize).max(64),
            acc_hf: 0.0,
            acc_lv: 0.0,
            acc_n: 0,
            prev: 0.0,
            hist: VecDeque::new(),
            last_onset: None,
            todo: Vec::new(),
            note: None,
            note_lv: 0.0,
            seen: None,
            seen_n: 0,
            hops: 0,
            level: 0.0,
            early: None,
            sharp: false,
        }
    }

    pub fn sr(&self) -> f64 {
        self.sr
    }

    /// Le numero du prochain echantillon (le temps de l'oreille).
    pub fn pos(&self) -> u64 {
        self.pos
    }

    /// Le niveau efficace du dernier pas (0..1).
    pub fn level(&self) -> f32 {
        self.level
    }

    /// Une ecoute attend encore son son (l'appelant peut lire plus souvent).
    pub fn waiting(&self) -> bool {
        !self.todo.is_empty()
    }

    /// Les `n` derniers echantillons jusqu'a `end` (exclu).
    fn take(&self, end: u64, n: usize) -> Option<Vec<f32>> {
        let cap = self.ring.len() as u64;
        if end > self.pos || end < n as u64 || self.pos - (end - n as u64) > cap {
            return None;
        }
        Some(
            (end - n as u64..end)
                .map(|i| self.ring[(i % cap) as usize])
                .collect(),
        )
    }

    /// Du son neuf ; rend ce qui s'entend.
    pub fn push(&mut self, x: &[f32], pitch: PitchFn) -> Vec<Heard> {
        let mut out = Vec::new();
        let cap = self.ring.len() as u64;
        for &v in x {
            let v = if v.is_finite() { v } else { 0.0 };
            self.ring[(self.pos % cap) as usize] = v;
            self.pos += 1;
            let d = f64::from(v - self.prev);
            self.prev = v;
            self.acc_hf += d * d;
            self.acc_lv += f64::from(v) * f64::from(v);
            self.acc_n += 1;
            if self.acc_n >= self.hop {
                self.step(pitch, &mut out);
            }
        }
        self.run(pitch, &mut out);
        out
    }

    /// La fin d'un pas : une attaque ? une note liee ?
    fn step(&mut self, pitch: PitchFn, out: &mut Vec<Heard>) {
        let n = self.acc_n as f64;
        let e = self.acc_hf / n;
        let lv = (self.acc_lv / n).sqrt();
        self.acc_hf = 0.0;
        self.acc_lv = 0.0;
        self.acc_n = 0;
        self.level = lv as f32;
        self.hops += 1;
        let start = self.pos - self.hop as u64;
        let base = if self.hist.is_empty() {
            0.0
        } else {
            self.hist.iter().sum::<f64>() / self.hist.len() as f64
        };
        self.hist.push_back(e);
        while self.hist.len() > 8 {
            self.hist.pop_front();
        }
        let gap = (self.sr * 0.07) as u64;
        let calm = self.last_onset.is_none_or(|t| start >= t + gap);
        if calm && e > 4.0 * base + 2e-7 && lv > 0.001 {
            self.last_onset = Some(start);
            self.early = None;
            // Une nouvelle attaque remplace les ecoutes de la precedente.
            self.todo = match self.mode {
                EarMode::Chords => vec![Todo::Early(start), Todo::Late(start)],
                EarMode::Notes => vec![Todo::Note(start)],
            };
        }
        if lv < 0.0015 {
            self.note = None;
            self.seen = None;
        }
        // Une note liee : la hauteur change sans attaque, et tient.
        if self.mode == EarMode::Notes && self.todo.is_empty() && self.hops % 4 == 0 && lv >= 0.0015
        {
            let w = win(self.sr, 0.043);
            if let Some(buf) = self.take(self.pos, w) {
                // Une note qui s'eteint ne devient pas une autre note : le son
                // doit tenir (la moitie de son debut au moins).
                let holds = self.level >= 0.5 * self.note_lv;
                // Une liaison (hammer-on, pull-off, glisse) reste pres de la
                // note d'avant : une quinte au plus (l'octave basse que lit
                // YIN quand plusieurs cordes sonnent n'en est pas une).
                let near = |m: &u8| self.note.is_some_and(|n| n.abs_diff(*m) <= 7);
                let m = pitch(&buf, self.sr)
                    .and_then(midi_of)
                    .filter(|_| holds)
                    .filter(near);
                match m {
                    Some(m) if Some(m) != self.note => {
                        if self.seen == Some(m) {
                            self.seen_n += 1;
                        } else {
                            self.seen = Some(m);
                            self.seen_n = 1;
                        }
                        if self.seen_n >= 3 {
                            self.note = Some(m);
                            self.note_lv = self.level;
                            self.seen = None;
                            self.seen_n = 0;
                            out.push(Heard::Note {
                                midi: m,
                                at: self.pos - w as u64,
                            });
                        }
                    }
                    _ => {
                        self.seen = None;
                        self.seen_n = 0;
                    }
                }
            }
        }
    }

    /// Les ecoutes dont le son est arrive.
    fn run(&mut self, pitch: PitchFn, out: &mut Vec<Heard>) {
        let skip = (self.sr * 0.02) as u64;
        let todo = std::mem::take(&mut self.todo);
        for t in todo {
            let (at, w, s) = match t {
                Todo::Early(a) => (a, win(self.sr, 0.085), skip),
                Todo::Late(a) => (a, win(self.sr, 0.17), skip),
                Todo::Note(a) => (a, win(self.sr, 0.085), (self.sr * 0.015) as u64),
            };
            let end = at + s + w as u64;
            if self.pos < end {
                self.todo.push(t);
                continue;
            }
            let Some(buf) = self.take(end, w) else {
                continue;
            };
            match t {
                Todo::Note(_) => {
                    let before = self.take(at, w);
                    let m = match &before {
                        Some(b) => hear_note(&buf, b, self.sr),
                        None => pitch(&buf, self.sr).and_then(midi_of),
                    };
                    if let Some(m) = m {
                        self.note = Some(m);
                        self.seen = None;
                        self.note_lv = self.level;
                        out.push(Heard::Note { midi: m, at });
                    }
                }
                Todo::Early(_) | Todo::Late(_) => {
                    let late = matches!(t, Todo::Late(_));
                    let before = self.take(at, w);
                    let Some((notes, frets)) = hear_shape(&buf, before.as_deref(), self.sr) else {
                        continue;
                    };
                    let Some(chord) = chord_of(&notes, self.sharp) else {
                        continue;
                    };
                    if late && self.early.is_some_and(|e| e.same(&chord)) {
                        continue;
                    }
                    if !late {
                        self.early = Some(chord);
                    }
                    let mut notes = notes;
                    notes.sort_unstable();
                    out.push(Heard::Chord {
                        notes,
                        frets,
                        chord,
                        at,
                        late,
                    });
                }
            }
        }
    }
}

/// La note MIDI la plus proche d'une frequence, si la guitare la joue.
pub fn midi_of(f: f64) -> Option<u8> {
    if !(f.is_finite() && f > 0.0) {
        return None;
    }
    let m = (69.0 + 12.0 * (f / 440.0).log2()).round();
    (f64::from(LOW)..=f64::from(HIGH))
        .contains(&m)
        .then_some(m as u8)
}

fn hz(m: u8) -> f64 {
    440.0 * 2f64.powf((f64::from(m) - 69.0) / 12.0)
}

/// Un doigte connu : ses notes (un bit par note de 40 a 88), ses notes,
/// ses cases.
struct Shape {
    mask: u64,
    pitches: Vec<u8>,
    frets: [i8; 6],
}

/// Tous les doigtes de l'outil (les 40 meilleurs de chaque accord, les 12
/// fondamentales, les 23 qualites), chaque ensemble de notes une fois.
fn shapes() -> &'static [Shape] {
    static S: std::sync::OnceLock<Vec<Shape>> = std::sync::OnceLock::new();
    S.get_or_init(|| {
        let mut out: Vec<Shape> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for r in 0..12u8 {
            for q in crate::theory::Q::ALL {
                for v in crate::voicing::raw(&Chord::new(r, q, false)) {
                    let mut ps = v.pitches.clone();
                    ps.sort_unstable();
                    ps.dedup();
                    if ps.len() < 3 || ps.iter().any(|p| *p < LOW || *p > HIGH) {
                        continue;
                    }
                    let mask = ps.iter().fold(0u64, |m, p| m | 1 << (p - LOW));
                    if seen.insert(mask) {
                        out.push(Shape {
                            mask,
                            pitches: ps,
                            frets: v.frets,
                        });
                    }
                }
            }
        }
        out
    })
}

/// Ce que la guitare fait sonner dans `x` (au taux `sr`) : le doigte connu
/// qui explique le mieux le spectre, et ses cases. `before` : le son juste
/// avant l'attaque, dont le spectre est retire. Chaque pic du spectre
/// (de 60 a 1600 Hz : la ou les notes se distinguent) est explique s'il tombe sur une des seize premieres
/// harmoniques d'une note du doigte (a un quart de demi-ton) ; un doigte
/// gagne les pics qu'il explique, perd ceux qu'il laisse, et perd pour
/// chaque note sans fondamentale (une fausse octave grave n'en a pas).
pub fn hear_shape(x: &[f32], before: Option<&[f32]>, sr: f64) -> Option<(Vec<u8>, [i8; 6])> {
    let w = x.len();
    if w < 256 {
        return None;
    }
    let lvl = (x.iter().map(|v| f64::from(*v) * f64::from(*v)).sum::<f64>() / w as f64).sqrt();
    if lvl < 0.0008 {
        return None;
    }
    let n = (w * 4).next_power_of_two();
    let bin = sr / n as f64;
    let mut mag = magnitude(x, n);
    // Ce que l'attaque a ajoute : l'accord d'avant qui sonne encore s'en va
    // (une note regrattee revient, plus forte qu'avant).
    if let Some(b) = before.filter(|b| b.len() == w) {
        for (m, o) in mag.iter_mut().zip(magnitude(b, n)) {
            *m = (*m - o).max(0.0);
        }
    }
    // L'amplitude comprimee : les harmoniques faibles comptent un peu.
    let y: Vec<f64> = mag.iter().map(|v| v.sqrt()).collect();
    let k0 = (60.0 / bin) as usize;
    let k1 = ((1600.0f64.min(sr * 0.45)) / bin) as usize;
    let top = y[k0..k1].iter().copied().fold(0.0, f64::max);
    if top <= 0.0 {
        return None;
    }
    // Les pics : un maximum local au-dessus de 8 % du plus haut.
    let mut peaks: Vec<(f64, f64)> = Vec::new();
    for k in k0.max(2)..k1.min(y.len() - 2) {
        let v = y[k];
        if v >= 0.08 * top && v > y[k - 1] && v >= y[k + 1] && v > y[k - 2] && v >= y[k + 2] {
            // La frequence affinee (parabole sur les trois cases).
            let (a, b, c) = (y[k - 1], v, y[k + 1]);
            let d = a - 2.0 * b + c;
            let off = if d.abs() > 1e-12 {
                0.5 * (a - c) / d
            } else {
                0.0
            };
            peaks.push(((k as f64 + off.clamp(-0.5, 0.5)) * bin, v / top));
        }
    }
    if peaks.is_empty() {
        return None;
    }
    // Pour chaque pic : les notes dont il peut etre une harmonique ; pour
    // chaque note : la force de son pic fondamental.
    let mut fund = [0.0f64; 64];
    let masks: Vec<u64> = peaks
        .iter()
        .map(|&(f, a)| {
            let mut m = 0u64;
            for note in LOW..=HIGH {
                let f0 = hz(note);
                for h in 1..=16 {
                    let cents = 1200.0 * (f / (f0 * f64::from(h))).log2();
                    if cents.abs() <= 25.0 {
                        m |= 1 << (note - LOW);
                        if h == 1 {
                            let i = usize::from(note - LOW);
                            fund[i] = fund[i].max(a);
                        }
                    }
                }
            }
            m
        })
        .collect();
    let total: f64 = peaks.iter().map(|p| p.1).sum();
    let mut best: Option<(f64, &Shape)> = None;
    for sh in shapes() {
        let mut got = 0.0;
        for (p, m) in peaks.iter().zip(&masks) {
            if m & sh.mask != 0 {
                got += p.1;
            }
        }
        let missing = sh
            .pitches
            .iter()
            .filter(|p| fund[usize::from(**p - LOW)] < 0.12)
            .count() as f64;
        let score = got - 1.2 * (total - got) - 0.6 * missing - 0.1 * sh.pitches.len() as f64;
        if best.is_none_or(|b| score > b.0) {
            best = Some((score, sh));
        }
    }
    let best = best?.1;
    // Une note cachee : la quinte d'une basse tombe sur sa troisieme
    // harmonique, rien ne la distingue. Si l'accord a un doigte qui ajoute
    // exactement une note de l'accord, cachee ainsi, dont le pic est la, et
    // garde les memes cases ailleurs, c'est lui que la main fait (un doigte
    // de jazz garde sa quinte).
    if let Some(c) = recognize(&best.pitches, false) {
        let pcs: Vec<u8> = c.pcs().collect();
        let hidden = |p: u8| {
            fund[usize::from(p - LOW)] >= 0.12
                && best.pitches.iter().any(|&q| {
                    (2..=4)
                        .any(|h| (1200.0 * (hz(p) / (hz(q) * f64::from(h))).log2()).abs() <= 25.0)
                })
        };
        let fuller = shapes().iter().find(|sh| {
            sh.mask & best.mask == best.mask
                && sh.pitches.len() == best.pitches.len() + 1
                && sh
                    .pitches
                    .iter()
                    .find(|p| !best.pitches.contains(p))
                    .is_some_and(|&p| pcs.contains(&(p % 12)) && hidden(p))
                && (0..6).all(|i| best.frets[i] < 0 || sh.frets[i] == best.frets[i])
        });
        if let Some(f) = fuller {
            return Some((f.pitches.clone(), f.frets));
        }
    }
    Some((best.pitches.clone(), best.frets))
}

/// La note qu'une attaque vient de jouer : le spectre juste apres
/// (`after`), moins celui juste avant (`before`, la note d'avant qui sonne
/// encore) ; dans ce qui est neuf, la note dont les harmoniques (12 au
/// plus, poids 1/racine(h)) pesent le plus. Une octave trop haute perd ses
/// impaires, une trop basse n'a que la moitie de ses harmoniques : la vraie
/// gagne.
pub fn hear_note(after: &[f32], before: &[f32], sr: f64) -> Option<u8> {
    let w = after.len();
    if w < 256 || before.len() != w {
        return None;
    }
    let lvl = (after
        .iter()
        .map(|v| f64::from(*v) * f64::from(*v))
        .sum::<f64>()
        / w as f64)
        .sqrt();
    if lvl < 0.0008 {
        return None;
    }
    let n = (w * 4).next_power_of_two();
    let bin = sr / n as f64;
    let a = magnitude(after, n);
    let b = magnitude(before, n);
    let d: Vec<f64> = a.iter().zip(&b).map(|(x, y)| (x - y).max(0.0)).collect();
    let at = |f: f64| -> f64 {
        let lo = ((f * 2f64.powf(-0.3 / 12.0)) / bin).floor() as usize;
        let hi = ((f * 2f64.powf(0.3 / 12.0)) / bin).ceil() as usize;
        let c = (f / bin).round() as usize;
        (lo.min(c.saturating_sub(1))..=hi.max(c + 1).min(d.len() - 1))
            .map(|k| d[k])
            .fold(0.0, f64::max)
    };
    let top = (3000.0f64).min(sr * 0.45);
    let (m, s) = (LOW..=HIGH)
        .map(|m| {
            let f = hz(m);
            let mut s = 0.0;
            let mut h = 1.0;
            while h <= 12.0 && h * f < top {
                s += at(h * f) / f64::sqrt(h);
                h += 1.0;
            }
            (m, s)
        })
        .fold((0, 0.0), |x, y| if y.1 > x.1 { y } else { x });
    (s > 0.0).then_some(m)
}

/// Le nom d'un accord a partir des notes entendues (trois classes au
/// moins).
pub fn chord_of(notes: &[u8], sharp: bool) -> Option<Chord> {
    recognize(notes, sharp)
}

/// Combien d'echantillons de `snap` (les derniers de l'entree, lus a
/// l'instant) sont neufs depuis la lecture dont `tail` etait la fin : la
/// fin d'avant se retrouve, a l'identique, dans la lecture d'aujourd'hui.
/// Rien de retrouve : tout est neuf.
pub fn fresh(tail: &[f32], snap: &[f32]) -> usize {
    let k = tail.len();
    if k == 0 || snap.len() < k {
        return snap.len();
    }
    for p in (k..=snap.len()).rev() {
        if snap[p - k..p] == *tail {
            return snap.len() - p;
        }
    }
    snap.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pluck::pluck;
    use crate::theory::Q;
    use crate::voicing::voicings;

    /// La hauteur pour les tests : un petit YIN (la difference cumulee
    /// normalisee, sa premiere vallee sous 0,15, affinee par parabole).
    fn acf_pitch(x: &[f32], sr: f64) -> Option<f64> {
        let lo = (sr / 1400.0) as usize;
        let hi = ((sr / 70.0) as usize).min(x.len() / 2);
        let w = x.len() - hi;
        let mut d = vec![0.0f64; hi + 1];
        for (t, v) in d.iter_mut().enumerate().skip(1) {
            *v = (0..w)
                .map(|j| {
                    let e = f64::from(x[j]) - f64::from(x[j + t]);
                    e * e
                })
                .sum();
        }
        let mut run = 0.0;
        let mut c = vec![1.0f64; hi + 1];
        for t in 1..=hi {
            run += d[t];
            c[t] = if run > 0.0 {
                d[t] * t as f64 / run
            } else {
                1.0
            };
        }
        let mut t = lo.max(2);
        while t < hi {
            if c[t] < 0.15 {
                while t + 1 < hi && c[t + 1] < c[t] {
                    t += 1;
                }
                let (a, b, e) = (c[t - 1], c[t], c[t + 1]);
                let den = a - 2.0 * b + e;
                let off = if den.abs() > 1e-12 {
                    0.5 * (a - e) / den
                } else {
                    0.0
                };
                return Some(sr / (t as f64 + off));
            }
            t += 1;
        }
        None
    }

    /// Des cordes pincees : (note, debut en s, niveau), et un souffle.
    fn strum(
        sr: f64,
        notes: &[(u8, f64, f32)],
        len: f64,
        cache: &mut [Option<Vec<f64>>],
    ) -> Vec<f32> {
        let n = (sr * len) as usize;
        let mut out = vec![0.0f32; n];
        for &(m, t, a) in notes {
            let k = usize::from(m - LOW);
            if cache[k].is_none() {
                cache[k] = Some(pluck(m, sr));
            }
            let p = cache[k].as_ref().unwrap();
            let s0 = (t * sr) as usize;
            for (i, v) in p.iter().enumerate() {
                if s0 + i >= n {
                    break;
                }
                out[s0 + i] += *v as f32 * a;
            }
        }
        let mut seed = 0x1234_5678u32;
        for v in &mut out {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            *v += (f64::from(seed) / f64::from(u32::MAX) - 0.5) as f32 * 0.0006;
        }
        out
    }

    #[test]
    fn la_lecture_neuve_se_retrouve() {
        let mut seed = 0x2468_ACE1u32;
        let s: Vec<f32> = (0..1000)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                seed as f32 / u32::MAX as f32
            })
            .collect();
        assert_eq!(fresh(&s[600..632], &s[200..1000]), 1000 - 632);
        assert_eq!(fresh(&s[968..1000], &s[200..1000]), 0);
        assert_eq!(fresh(&[], &s[..10]), 10);
        assert_eq!(fresh(&[9999.0; 32], &s), 1000);
        assert_eq!(midi_of(440.0), Some(69));
        assert_eq!(midi_of(30.0), None);
    }

    #[test]
    fn les_notes_d_un_accord_tenu() {
        let sr = 48000.0;
        let mut cache = vec![None; usize::from(HIGH - LOW) + 1];
        // Cmaj7 en drop 2 sur les cordes du milieu : C3 G3 B3 E4.
        let x = strum(
            sr,
            &[
                (48, 0.0, 1.0),
                (55, 0.0, 0.8),
                (59, 0.0, 0.9),
                (64, 0.0, 0.7),
            ],
            0.3,
            &mut cache,
        );
        let w = win(sr, 0.085);
        let s0 = (0.02 * sr) as usize;
        let found: Vec<u8> = hear_shape(&x[s0..s0 + w], None, sr)
            .map(|h| h.0)
            .unwrap_or_default();
        let mut pcs: Vec<u8> = found.iter().map(|m| m % 12).collect();
        pcs.sort_unstable();
        pcs.dedup();
        assert!(
            pcs.contains(&0) && pcs.contains(&11) && pcs.contains(&4),
            "{found:?}"
        );
        assert_eq!(
            chord_of(&found, false).map(|c| c.name()),
            Some("Cmaj7".into())
        );
    }

    /// Des accords de jazz grattes (drop 2, drop 3, shells : les doigtes de
    /// l'outil), sur les 12 fondamentales : la plupart se nomment comme leurs
    /// notes ; le delai de la premiere corde touchee a la decision se mesure.
    #[test]
    fn les_accords_grattes_se_nomment() {
        for sr in [44100.0, 48000.0] {
            let mut cache = vec![None; usize::from(HIGH - LOW) + 1];
            let (mut ok, mut all) = (0, 0);
            let mut delays = Vec::new();
            let mut misses = Vec::new();
            let qs = [
                Q::Maj7,
                Q::M7,
                Q::Dom7,
                Q::Hdim,
                Q::Dom9,
                Q::M9,
                Q::Six,
                Q::Dom13,
                Q::Dim7,
                Q::Maj,
                Q::Min,
                Q::Sus7,
                Q::Dom7b9,
                Q::MMaj7,
            ];
            for r in 0..12u8 {
                for (qi, q) in qs.iter().enumerate() {
                    let c = Chord::new(r, *q, false);
                    for (vi, v) in voicings(&c, None).iter().take(2).enumerate() {
                        let truth = recognize(&v.pitches, false);
                        let Some(truth) = truth else { continue };
                        let mut ps = v.pitches.clone();
                        ps.sort_unstable();
                        // Un coup de mediator vers l'aigu, 6 ms par corde,
                        // des niveaux un peu inegaux.
                        let notes: Vec<(u8, f64, f32)> = ps
                            .iter()
                            .enumerate()
                            .map(|(i, &m)| {
                                let a = 0.65
                                    + 0.35
                                        * (((r as usize + qi * 3 + vi + i * 5) % 7) as f32 / 6.0);
                                (m, 0.1 + i as f64 * 0.006, a)
                            })
                            .collect();
                        let x = strum(sr, &notes, 0.5, &mut cache);
                        let mut ear = Ear::new(sr);
                        let mut heard: Vec<(Heard, u64)> = Vec::new();
                        for chunk in x.chunks(512) {
                            for h in ear.push(chunk, &acf_pitch) {
                                heard.push((h, ear.pos()));
                            }
                        }
                        all += 1;
                        // La derniere decision vaut (la seconde corrige).
                        let last = heard.iter().rev().find_map(|(h, p)| match h {
                            Heard::Chord { chord, .. } => Some((*chord, *p)),
                            _ => None,
                        });
                        let first = heard.iter().find_map(|(h, p)| match h {
                            Heard::Chord { .. } => Some(*p),
                            _ => None,
                        });
                        if let Some(p) = first {
                            delays.push((p as f64 - 0.1 * sr) / sr * 1000.0);
                        }
                        match last {
                            Some((c, _)) if c.same(&truth) => ok += 1,
                            other => misses.push(format!(
                                "{} ({}) -> {:?}",
                                truth.name(),
                                v.text(),
                                other.map(|o| o.0.name())
                            )),
                        }
                    }
                }
            }
            delays.sort_by(f64::total_cmp);
            let med = delays[delays.len() / 2];
            let max = delays[delays.len() - 1];
            let rate = ok as f64 / all as f64;
            eprintln!(
                "{sr} Hz : {ok}/{all} accords ({:.0} %), delai median {med:.0} ms, max {max:.0} ms ; rates : {:?}",
                rate * 100.0,
                &misses[..misses.len().min(12)]
            );
            assert!(rate >= 0.85, "{rate}");
            assert!(med < 130.0 && max < 260.0, "{med} {max}");
        }
    }

    /// Un drop 3 (la quinte cachee dans les harmoniques de la basse) : le
    /// doigte entier, case par case.
    #[test]
    fn le_doigte_entier_d_un_drop_3() {
        let sr = 48000.0;
        let mut cache = vec![None; usize::from(HIGH - LOW) + 1];
        for (r, q) in [(10u8, Q::Maj7), (7, Q::Dom7), (0, Q::M7), (5, Q::Maj7)] {
            let c = Chord::new(r, q, false);
            let v = voicings(&c, None).into_iter().next().unwrap();
            let mut ps = v.pitches.clone();
            ps.sort_unstable();
            let notes: Vec<(u8, f64, f32)> = ps
                .iter()
                .enumerate()
                .map(|(i, &m)| (m, 0.0 + i as f64 * 0.006, 0.75))
                .collect();
            let x = strum(sr, &notes, 0.3, &mut cache);
            let w = win(sr, 0.085);
            let s0 = (0.02 * sr) as usize;
            let got = hear_shape(&x[s0..s0 + w], None, sr).unwrap();
            assert_eq!(
                crate::voicing::Voicing::from_frets(got.1).text(),
                v.text(),
                "{}",
                c.name()
            );
        }
    }

    /// Une suite ii-V-I-VI (drop 2, chaque accord pres du precedent) ; les
    /// cordes de l'accord d'avant sonnent encore quand le suivant arrive.
    #[test]
    fn une_suite_d_accords_qui_sonnent_encore() {
        for sr in [44100.0, 48000.0] {
            let mut cache = vec![None; usize::from(HIGH - LOW) + 1];
            let names = ["Dm7", "G7", "Cmaj7", "A7", "Dm7", "G7", "Cmaj7"];
            let chords: Vec<Chord> = names
                .iter()
                .map(|n| {
                    let (r, q) = match *n {
                        "Dm7" => (2, Q::M7),
                        "G7" => (7, Q::Dom7),
                        "Cmaj7" => (0, Q::Maj7),
                        _ => (9, Q::Dom7),
                    };
                    Chord::new(r, q, false)
                })
                .collect();
            let vs = crate::voicing::chain(&chords, None);
            let mut notes = Vec::new();
            for (k, v) in vs.iter().enumerate() {
                let v = v.as_ref().unwrap();
                let mut ps = v.pitches.clone();
                ps.sort_unstable();
                for (i, &m) in ps.iter().enumerate() {
                    notes.push((m, 0.1 + k as f64 * 0.6 + i as f64 * 0.007, 0.8));
                }
            }
            let x = strum(sr, &notes, 0.2 + chords.len() as f64 * 0.6, &mut cache);
            let mut ear = Ear::new(sr);
            let mut got: Vec<(u64, String)> = Vec::new();
            for chunk in x.chunks(700) {
                for h in ear.push(chunk, &acf_pitch) {
                    if let Heard::Chord { chord, at, .. } = h {
                        // La seconde ecoute remplace la premiere.
                        if got.last().is_some_and(|g| g.0 == at) {
                            got.pop();
                        }
                        got.push((at, chord.name()));
                    }
                }
            }
            let heard: Vec<String> = got.into_iter().map(|g| g.1).collect();
            let truth: Vec<String> = vs
                .iter()
                .map(|v| {
                    recognize(&v.as_ref().unwrap().pitches, false)
                        .unwrap()
                        .name()
                })
                .collect();
            let ok = heard.iter().zip(&truth).filter(|(a, b)| a == b).count();
            eprintln!("{sr} Hz : {heard:?} pour {truth:?}");
            assert_eq!(heard.len(), truth.len(), "{heard:?}");
            assert!(ok + 1 >= truth.len(), "{heard:?} {truth:?}");
        }
    }

    #[test]
    fn une_melodie_jouee_se_suit() {
        let sr = 48000.0;
        let mut cache = vec![None; usize::from(HIGH - LOW) + 1];
        let line = [64u8, 62, 60, 59, 57, 67, 72];
        let notes: Vec<(u8, f64, f32)> = line
            .iter()
            .enumerate()
            .map(|(i, &m)| (m, 0.1 + i as f64 * 0.3, 0.8))
            .collect();
        let x = strum(sr, &notes, 2.5, &mut cache);
        let mut ear = Ear::new(sr);
        ear.mode = EarMode::Notes;
        let mut got = Vec::new();
        let mut delays = Vec::new();
        for chunk in x.chunks(480) {
            for h in ear.push(chunk, &acf_pitch) {
                if let Heard::Note { midi, at } = h {
                    got.push(midi);
                    let k = got.len() - 1;
                    if k < line.len() {
                        delays.push((ear.pos() as f64 - (0.1 + k as f64 * 0.3) * sr) / sr * 1000.0);
                    }
                    let _ = at;
                }
            }
        }
        assert_eq!(got, line.to_vec(), "{delays:?}");
        let max = delays.iter().copied().fold(0.0, f64::max);
        eprintln!("melodie : delais {delays:.0?} ms");
        assert!(max < 120.0, "{max}");
    }
}
