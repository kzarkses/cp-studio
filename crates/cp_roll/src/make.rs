//! MAKE : fabriquer des notes a partir de celles qu'on a choisies. Six
//! outils (un accord sur chaque note, un arpege, un rythme euclidien, un
//! gratte, des notes coupees en morceaux, une rampe de force), chacun avec
//! ses quelques reglages.
//!
//! Pur : l'outil lit des notes et en rend d'autres ([`Make::run`]) sans
//! toucher au clip. La vue les dessine en pointille tant qu'on cherche ;
//! « Apply » les ecrit ([`Roll::put_made`]).
//!
//! Un outil n'INVENTE jamais une hauteur hors de la gamme, quand il y en a
//! une ; il ne corrige pas pour autant celles qui sont deja ecrites (gratter
//! un accord ne change pas ses notes). Le hasard vient d'une graine : le meme
//! reglage redonne les memes notes.

use crate::feel::hash01;
use crate::{ArpMode, CHORDS, MIN_LEN, Note, Rng, Roll, Scale};

/// Les outils, dans l'ordre des boutons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Chord,
    Arp,
    Euclid,
    Strum,
    Chop,
    Ramp,
}

pub const TOOLS: [Tool; 6] = [
    Tool::Chord,
    Tool::Arp,
    Tool::Euclid,
    Tool::Strum,
    Tool::Chop,
    Tool::Ramp,
];

impl Tool {
    pub fn name(self) -> &'static str {
        match self {
            Tool::Chord => "Chord",
            Tool::Arp => "Arp",
            Tool::Euclid => "Euclid",
            Tool::Strum => "Strum",
            Tool::Chop => "Chop",
            Tool::Ramp => "Ramp",
        }
    }
}

/// Le sens d'un gratte : du grave a l'aigu, de l'aigu au grave, un sur deux.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Strum {
    Down,
    Up,
    Alternate,
}

/// Les vitesses de l'arpege (nom, noires).
pub const RATES: [(&str, f64); 6] = [
    ("1/4", 1.0),
    ("1/8", 0.5),
    ("1/8T", 1.0 / 3.0),
    ("1/16", 0.25),
    ("1/16T", 1.0 / 6.0),
    ("1/32", 0.125),
];

/// Le pas d'un rythme euclidien (une double-croche), et ce que dure un coup.
pub const EUCLID_STEP: f64 = 0.25;
const EUCLID_LEN: f64 = 0.21;

/// Des notes parties a moins de cela l'une de l'autre font un accord (moins
/// qu'une quadruple croche : un trait rapide n'est pas un accord).
const TOGETHER: f64 = 0.06;

/// Les reglages de tous les outils.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Make {
    pub tool: Tool,
    /// L'accord ([`CHORDS`]), son renversement (0..3), l'ecart des voix
    /// (0 serre, 1 ouvert, 2 large).
    pub chord: usize,
    pub invert: u32,
    pub spread: u32,
    pub arp: ArpMode,
    /// Dans [`RATES`].
    pub rate: usize,
    /// La duree d'une note de l'arpege, 10..150 % de son pas.
    pub arp_gate: f64,
    pub octaves: u32,
    pub seed: u32,
    /// Les coups, les pas, et de combien le motif tourne.
    pub hits: usize,
    pub steps: usize,
    pub rotate: usize,
    pub strum: Strum,
    /// D'une corde a l'autre, en millisecondes.
    pub time: f64,
    /// -100 (de plus en plus doux) .. 100.
    pub tilt: f64,
    pub loose: f64,
    pub cuts: usize,
    pub chop_gate: f64,
    pub slope: f64,
    pub from: i32,
    pub to: i32,
    pub curve: f64,
}

impl Default for Make {
    fn default() -> Make {
        Make {
            tool: Tool::Arp,
            chord: 0,
            invert: 0,
            spread: 0,
            arp: ArpMode::Up,
            rate: 3,
            arp_gate: 90.0,
            octaves: 1,
            seed: 0,
            hits: 5,
            steps: 8,
            rotate: 0,
            strum: Strum::Down,
            time: 35.0,
            tilt: 0.0,
            loose: 0.0,
            cuts: 4,
            chop_gate: 80.0,
            slope: 0.0,
            from: 40,
            to: 120,
            curve: 0.0,
        }
    }
}

/// Le clip autour des notes.
#[derive(Clone, Copy, Debug)]
pub struct Around {
    pub scale: Option<Scale>,
    pub bpm: f64,
    /// La fin du clip (noires) : rien n'est fabrique apres.
    pub end: f64,
}

/// Une note fabriquee. `n.id` : celui de la note d'origine si c'est elle qui
/// change, 0 pour une neuve ; `of` : la note dont elle vient (sa chance).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Made {
    pub n: Note,
    pub of: u64,
}

/// Des notes parties ensemble, de la plus grave a la plus aigue.
struct Group {
    q: f64,
    end: f64,
    n: Vec<Note>,
}

fn groups(notes: &[Note]) -> Vec<Group> {
    let mut v = notes.to_vec();
    v.sort_by(|a, b| a.qn0.total_cmp(&b.qn0).then(a.pitch.cmp(&b.pitch)));
    let mut g: Vec<Group> = Vec::new();
    for n in v {
        match g.last_mut() {
            Some(l) if n.qn0 - l.q < TOGETHER => {
                l.end = l.end.max(n.end());
                l.n.push(n);
            }
            _ => g.push(Group {
                q: n.qn0,
                end: n.end(),
                n: vec![n],
            }),
        }
    }
    for x in &mut g {
        x.n.sort_by_key(|n| n.pitch);
    }
    g
}

/// Le motif euclidien : vrai la ou un coup tombe.
pub fn euclid(hits: usize, steps: usize, rotate: usize) -> Vec<bool> {
    let hits = hits.min(steps);
    (0..steps)
        .map(|i| {
            let k = (i + steps - rotate % steps) % steps;
            (k * hits) % steps < hits
        })
        .collect()
}

fn vel(v: f64) -> i32 {
    v.round().clamp(1.0, 127.0) as i32
}

/// Une note neuve tiree de `o`.
fn fresh(o: &Note, q: f64, len: f64, pitch: i32, v: f64) -> Made {
    Made {
        n: Note {
            id: 0,
            src: 0,
            qn0: q,
            anchor: q,
            len: len.max(MIN_LEN),
            pitch,
            vel: vel(v),
            ..*o
        },
        of: o.id,
    }
}

impl Make {
    /// La force de la rampe, `t` de 0 (la premiere note) a 1 (la derniere).
    pub fn ramp_at(&self, t: f64) -> f64 {
        let c = t.clamp(0.0, 1.0).powf(3f64.powf(-self.curve / 100.0));
        self.from as f64 + (self.to - self.from) as f64 * c
    }

    /// La force du morceau `i` d'une note coupee (1 : celle de la note).
    pub fn chop_at(&self, i: usize) -> f64 {
        let s = self.slope / 100.0;
        let t = i as f64 / (self.cuts.max(2) - 1) as f64;
        1.0 + s * 0.8 * if s < 0.0 { t } else { t - 1.0 }
    }

    /// Les hauteurs de l'accord pose sur `p`, du grave a l'aigu. Avec une
    /// gamme, celles qui s'ajoutent sont dedans.
    pub fn chord_on(&self, p: i32, scale: Option<Scale>) -> Vec<i32> {
        let (name, iv) = CHORDS[self.chord.min(CHORDS.len() - 1)];
        let mut v: Vec<i32> = match scale {
            Some(s) if name == "Triad" => (0..3)
                .map(|i| {
                    // Un degre sur deux au-dessus de la note, elle-meme dans
                    // la gamme ou non.
                    let mut q = p;
                    let mut left = i * 2;
                    while left > 0 {
                        q += 1;
                        left -= s.contains(q) as i32;
                    }
                    q
                })
                .collect(),
            Some(s) => iv
                .iter()
                .map(|&d| if d % 12 == 0 { p + d } else { s.snap(p + d) })
                .collect(),
            None => iv.iter().map(|d| p + d).collect(),
        };
        v.sort_unstable();
        v.dedup();
        for _ in 0..self.invert {
            v[0] += 12;
            v.sort_unstable();
            v.dedup();
        }
        if self.spread > 0 {
            for x in v.iter_mut().skip(1).step_by(2) {
                *x += 12;
            }
        }
        if self.spread > 1 {
            v[0] -= 12;
        }
        v.sort_unstable();
        v.dedup();
        v.retain(|q| (0..=127).contains(q));
        v
    }

    /// Les notes que l'outil fabrique a partir de `notes`.
    pub fn run(&self, notes: &[Note], cx: &Around) -> Vec<Made> {
        let g = groups(notes);
        let (Some(first), Some(last)) = (g.first(), g.last()) else {
            return Vec::new();
        };
        let mut out: Vec<Made> = Vec::new();
        match self.tool {
            Tool::Chord => {
                for x in &g {
                    let o = &x.n[0];
                    for (i, p) in self.chord_on(o.pitch, cx.scale).into_iter().enumerate() {
                        let v = o.vel as f64 - i as f64 * 3.0;
                        out.push(fresh(o, x.q, x.end - x.q, p, v));
                    }
                }
            }
            Tool::Arp => self.arp_run(&g, &mut out),
            Tool::Euclid => {
                let n = self.steps.max(1);
                let pat = euclid(self.hits, n, self.rotate);
                // Le motif passe au moins une fois en entier : une seule
                // note courte suffit pour le poser.
                let a = first.q;
                let z = last.end.max(a + n as f64 * EUCLID_STEP).min(cx.end);
                let mut k = 0usize;
                while a + (k as f64) * EUCLID_STEP < z - 0.01 {
                    let t = a + k as f64 * EUCLID_STEP;
                    if pat[k % n] {
                        let x = g.iter().rev().find(|x| x.q <= t + 0.1).unwrap_or(first);
                        let soft = if k % n == 0 { 0.0 } else { 12.0 };
                        for o in &x.n {
                            out.push(fresh(o, t, EUCLID_LEN, o.pitch, o.vel as f64 - soft));
                        }
                    }
                    k += 1;
                }
            }
            Tool::Strum => {
                for (gi, x) in g.iter().enumerate() {
                    let n = x.n.len();
                    let up = match self.strum {
                        Strum::Down => false,
                        Strum::Up => true,
                        Strum::Alternate => gi % 2 == 1,
                    };
                    for (i, o) in x.n.iter().enumerate() {
                        let k = (if up { n - 1 - i } else { i }) as f64;
                        let tick = (o.qn0 * 960.0).round() as i64 as u32;
                        let wild = (hash01(tick, o.pitch as u32) - 0.5) * self.loose / 60.0;
                        let t = k * self.time / 1000.0 * cx.bpm / 60.0 * (1.0 + wild);
                        let v = match n {
                            0 | 1 => 1.0,
                            _ => 1.0 + self.tilt / 100.0 * k / (n - 1) as f64 * 0.8,
                        };
                        // La fin reste : l'accord se lache ensemble.
                        let mut m = *o;
                        m.place(x.q + t);
                        m.len = (o.end() - m.qn0).max(0.05);
                        m.vel = vel(o.vel as f64 * v);
                        out.push(Made { n: m, of: o.id });
                    }
                }
            }
            Tool::Chop => {
                let c = self.cuts.max(2);
                for o in g.iter().flat_map(|x| &x.n) {
                    let w = o.len / c as f64;
                    for i in 0..c {
                        let q = o.qn0 + w * i as f64;
                        let l = w * self.chop_gate / 100.0;
                        out.push(fresh(o, q, l, o.pitch, o.vel as f64 * self.chop_at(i)));
                    }
                }
            }
            Tool::Ramp => {
                let z = last.q.max(first.q + 0.01);
                for x in &g {
                    let v = self.ramp_at((x.q - first.q) / (z - first.q));
                    for o in &x.n {
                        let n = Note { vel: vel(v), ..*o };
                        out.push(Made { n, of: o.id });
                    }
                }
            }
        }
        if matches!(self.tool, Tool::Arp | Tool::Euclid) {
            apart(&mut out);
        }
        out
    }

    fn arp_run(&self, g: &[Group], out: &mut Vec<Made>) {
        let st = RATES[self.rate.min(RATES.len() - 1)].1;
        // Une melodie au milieu des accords reste comme elle est.
        let chords = g.iter().any(|x| x.n.len() > 1);
        for x in g {
            let o = &x.n[0];
            if chords && x.n.len() < 2 {
                out.push(Made { n: *o, of: o.id });
                continue;
            }
            let mut ps: Vec<i32> = Vec::new();
            for k in 0..self.octaves.max(1) as i32 {
                ps.extend(x.n.iter().map(|n| n.pitch + 12 * k).filter(|p| *p <= 127));
            }
            ps.sort_unstable();
            ps.dedup();
            match self.arp {
                ArpMode::Down => ps.reverse(),
                ArpMode::UpDown if ps.len() > 2 => {
                    let back: Vec<i32> = ps[1..ps.len() - 1].iter().rev().copied().collect();
                    ps.extend(back);
                }
                _ => {}
            }
            let c = (((x.end - x.q) / st - 0.1).round() as usize).clamp(1, 512);
            for i in 0..c {
                let k = match self.arp {
                    ArpMode::Random => {
                        let at = (x.q * 4.0).round() as i64 as u32;
                        let h = hash01(i as u32, at.wrapping_add(self.seed));
                        ((h * ps.len() as f64) as usize).min(ps.len() - 1)
                    }
                    _ => i % ps.len(),
                };
                let v = o.vel as f64 - if i % 2 == 1 { 14.0 } else { 0.0 };
                let (q, l) = (x.q + i as f64 * st, st * self.arp_gate / 100.0);
                out.push(fresh(o, q, l, ps[k], v));
            }
        }
    }

    /// Le de : les reglages de l'outil au hasard, dans des bornes qui
    /// sonnent. L'outil reste.
    pub fn dice(&mut self, seed: u64) {
        let mut rng = Rng::new(seed);
        let mut r = |a: i32, b: i32| {
            let t = ((rng.next() + 1.0) * 0.5).clamp(0.0, 1.0);
            a + ((t * (b - a + 1) as f64) as i32).min(b - a)
        };
        match self.tool {
            Tool::Chord => {
                self.chord = r(0, 6) as usize;
                self.invert = r(0, 2) as u32;
                self.spread = r(0, 1) as u32;
            }
            Tool::Arp => {
                self.arp = [ArpMode::Up, ArpMode::Down, ArpMode::UpDown, ArpMode::Random]
                    [r(0, 3) as usize];
                self.rate = [1, 2, 3, 3, 4, 5][r(0, 5) as usize];
                self.arp_gate = r(4, 11) as f64 * 10.0;
                self.octaves = r(1, 2) as u32;
                self.seed = r(0, 999) as u32;
            }
            Tool::Euclid => {
                let odd = if r(0, 9) < 4 { 3 } else { 0 };
                self.steps = (r(3, 4) * 4 - odd) as usize;
                self.hits = r(3, (self.steps as i32 * 6 / 10).max(4)) as usize;
                self.rotate = r(0, 5) as usize;
            }
            Tool::Strum => {
                self.strum = [Strum::Down, Strum::Up, Strum::Alternate][r(0, 2) as usize];
                self.time = r(15, 90) as f64;
                self.tilt = r(-6, 4) as f64 * 10.0;
                self.loose = r(0, 5) as f64 * 10.0;
            }
            Tool::Chop => {
                self.cuts = r(2, 6) as usize;
                self.chop_gate = r(4, 9) as f64 * 10.0;
                self.slope = r(-8, 8) as f64 * 10.0;
            }
            Tool::Ramp => {
                let (a, b) = (r(25, 70), r(95, 125));
                (self.from, self.to) = if r(0, 9) < 7 { (a, b) } else { (b, a) };
                self.curve = r(-6, 6) as f64 * 10.0;
            }
        }
    }
}

/// Lie : chaque note de `acts` tient jusqu'a la note suivante du clip
/// (`all`), la derniere jusqu'a sa fin. Les notes d'un accord, meme gratte,
/// vont ensemble jusqu'au suivant.
pub fn legato(acts: &mut [Note], all: &[Note], end: f64) {
    let mut starts: Vec<f64> = all.iter().map(|n| n.qn0).collect();
    starts.sort_by(f64::total_cmp);
    starts.dedup_by(|b, a| *b - *a < TOGETHER);
    for n in acts {
        let next = starts
            .iter()
            .copied()
            .find(|q| *q > n.qn0 + TOGETHER)
            .unwrap_or(end);
        if next > n.qn0 + MIN_LEN {
            n.len = next - n.qn0;
        }
    }
}

/// Une note ne recouvre pas la suivante de la meme hauteur : son relachement
/// couperait l'autre.
fn apart(out: &mut [Made]) {
    let mut ix: Vec<usize> = (0..out.len()).collect();
    ix.sort_by(|&a, &b| {
        let (a, b) = (&out[a].n, &out[b].n);
        (a.chan, a.pitch)
            .cmp(&(b.chan, b.pitch))
            .then(a.qn0.total_cmp(&b.qn0))
    });
    for w in ix.windows(2) {
        let (n, next) = (out[w[0]].n, out[w[1]].n);
        if (n.chan, n.pitch) == (next.chan, next.pitch) && next.qn0 > n.qn0 + 0.01 {
            out[w[0]].n.len = n.len.min(next.qn0 - n.qn0);
        }
    }
}

impl Roll {
    /// Les notes sur lesquelles un outil travaille : la selection, sinon
    /// toutes.
    pub fn acting(&self) -> Vec<Note> {
        let t = self.targets();
        t.iter().map(|&i| self.notes[i]).collect()
    }

    /// Ecrit ce qu'un outil a fabrique a la place des notes `acts` dont il
    /// est parti. Les notes ecrites deviennent la selection s'il y en avait
    /// une. Rend, pour chaque note neuve, son numero et celui de sa source.
    pub fn put_made(&mut self, acts: &[Note], made: &[Made]) -> Vec<(u64, u64)> {
        let had = self.has_sel();
        let gone: std::collections::HashSet<u64> = acts.iter().map(|n| n.id).collect();
        self.notes.retain(|n| !gone.contains(&n.id));
        let mut born = Vec::new();
        for m in made {
            let mut n = m.n;
            if n.id == 0 {
                n.id = self.mint();
                born.push((n.id, m.of));
            }
            if n.src == 0 {
                n.src = n.id;
            }
            n.sel = had;
            self.notes.push(n);
        }
        self.sort();
        born
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINOR: Option<Scale> = Some(Scale { root: 0, kind: 2 });

    fn cx(scale: Option<Scale>) -> Around {
        Around {
            scale,
            bpm: 120.0,
            end: 16.0,
        }
    }

    fn roll(n: &[(f64, f64, i32)]) -> Roll {
        Roll::from_notes(n.iter().map(|&(q, l, p)| (q, l, p, 3, 100, false, false)))
    }

    fn with(tool: Tool) -> Make {
        Make {
            tool,
            ..Make::default()
        }
    }

    fn ps(v: &[Made]) -> Vec<i32> {
        v.iter().map(|m| m.n.pitch).collect()
    }

    #[test]
    fn un_accord_suit_la_gamme() {
        let r = roll(&[(0.0, 1.0, 62), (1.0, 1.0, 60)]);
        let m = with(Tool::Chord);
        // Do mineur : re diminue sur le second degre, do mineur sur le
        // premier.
        let out = m.run(&r.notes, &cx(MINOR));
        assert_eq!(ps(&out), [62, 65, 68, 60, 63, 67]);
        assert!(out.iter().all(|m| m.n.chan == 3 && m.n.id == 0));
        // Sans gamme : majeur.
        assert_eq!(ps(&m.run(&r.notes[..1], &cx(None))), [62, 66, 69]);
        // Un accord nomme reste dans la gamme.
        let maj = Make { chord: 1, ..m };
        let s = MINOR.unwrap();
        for p in 48..72 {
            for (k, v) in [(1, 0), (4, 1), (6, 2), (7, 0)] {
                let m = Make {
                    chord: k,
                    invert: 1,
                    spread: v,
                    ..maj
                };
                let got = m.chord_on(s.snap(p), MINOR);
                assert!(got.iter().all(|q| s.contains(*q)), "{k} {got:?}");
            }
        }
        // Le renversement et l'ecart.
        let up = Make { invert: 1, ..m };
        assert_eq!(up.chord_on(60, None), [64, 67, 72]);
        let open = Make { spread: 1, ..m };
        assert_eq!(open.chord_on(60, None), [60, 67, 76]);
        let wide = Make { spread: 2, ..m };
        assert_eq!(wide.chord_on(60, None), [48, 67, 76]);
        // Un groupe : l'accord se pose sur sa plus grave, une fois.
        let r = roll(&[(0.0, 1.0, 60), (0.02, 1.0, 64)]);
        assert_eq!(m.run(&r.notes, &cx(None)).len(), 3);
    }

    #[test]
    fn un_arpege_remplit_l_accord() {
        let r = roll(&[
            (0.0, 1.0, 60),
            (0.0, 1.0, 63),
            (0.0, 1.0, 67),
            (2.0, 0.5, 72),
        ]);
        let mut m = with(Tool::Arp);
        let out = m.run(&r.notes, &cx(MINOR));
        // La melodie, seule, reste ; l'accord passe note a note.
        assert_eq!(ps(&out), [60, 63, 67, 60, 72]);
        assert_eq!(out[4].n.id, r.notes[3].id);
        assert!((out[1].n.qn0 - 0.25).abs() < 1e-9 && (out[1].n.len - 0.225).abs() < 1e-9);
        m.arp = ArpMode::UpDown;
        m.rate = 5;
        assert_eq!(
            ps(&m.run(&r.notes[..3], &cx(None))),
            [60, 63, 67, 63, 60, 63, 67, 63]
        );
        m.arp = ArpMode::Down;
        m.octaves = 2;
        assert_eq!(
            ps(&m.run(&r.notes[..3], &cx(None)))[..6],
            [79, 75, 72, 67, 63, 60]
        );
        // Le hasard : le meme d'une fois a l'autre, un autre avec le de.
        m.arp = ArpMode::Random;
        let a = m.run(&r.notes[..3], &cx(None));
        assert_eq!(a, m.run(&r.notes[..3], &cx(None)));
        m.seed = 77;
        assert_ne!(a, m.run(&r.notes[..3], &cx(None)));
        // Des notes tenues plus que leur pas ne recouvrent pas la meme.
        let one = roll(&[(0.0, 1.0, 60)]);
        let m = Make {
            arp_gate: 150.0,
            ..with(Tool::Arp)
        };
        let out = m.run(&one.notes, &cx(None));
        assert_eq!(out.len(), 4);
        assert!(out[..3].iter().all(|m| (m.n.len - 0.25).abs() < 1e-9));
    }

    #[test]
    fn un_rythme_euclidien_se_pose_sur_une_note() {
        assert_eq!(
            euclid(3, 8, 0),
            [true, false, false, true, false, false, true, false]
        );
        assert_eq!(euclid(3, 8, 1)[1..], euclid(3, 8, 0)[..7]);
        assert!(euclid(8, 8, 3).iter().all(|x| *x));
        assert_eq!(euclid(20, 8, 0).len(), 8);
        // Une seule note courte : un motif entier.
        let r = roll(&[(4.0, 0.25, 36)]);
        let m = with(Tool::Euclid);
        let out = m.run(&r.notes, &cx(None));
        assert_eq!(out.len(), 5);
        assert!(out.iter().all(|m| m.n.qn0 >= 4.0 && m.n.end() <= 6.0));
        assert_eq!(out[0].n.vel, 100);
        // Jamais apres la fin du clip.
        let r = roll(&[(15.0, 0.25, 36)]);
        assert!(m.run(&r.notes, &cx(None)).iter().all(|m| m.n.qn0 < 16.0));
        // Chaque accord joue sous ses coups.
        let r = roll(&[(0.0, 2.0, 60), (2.0, 2.0, 65)]);
        let out = m.run(&r.notes, &cx(None));
        assert!(
            out.iter()
                .all(|m| m.n.pitch == if m.n.qn0 < 1.85 { 60 } else { 65 })
        );
    }

    #[test]
    fn un_gratte_etale_l_accord_et_garde_sa_fin() {
        let r = roll(&[(1.0, 1.0, 60), (1.0, 1.0, 64), (1.0, 1.0, 67)]);
        let mut m = with(Tool::Strum);
        m.time = 50.0;
        m.tilt = -100.0;
        // 50 ms a 120 a la noire : un dixieme de noire.
        let out = m.run(&r.notes, &cx(None));
        for (k, x) in out.iter().enumerate() {
            assert!((x.n.qn0 - (1.0 + 0.1 * k as f64)).abs() < 1e-9);
            assert!((x.n.end() - 2.0).abs() < 1e-9);
            assert_eq!(x.n.id, r.notes[k].id);
            // Son expression part avec elle.
            assert!((x.n.anchor - x.n.qn0).abs() < 1e-9);
        }
        assert_eq!([out[0].n.vel, out[2].n.vel], [100, 20]);
        m.strum = Strum::Up;
        let out = m.run(&r.notes, &cx(None));
        assert!(out[0].n.qn0 > out[2].n.qn0);
        // Un coup sur deux.
        let r = roll(&[
            (0.0, 1.0, 60),
            (0.0, 1.0, 64),
            (2.0, 1.0, 60),
            (2.0, 1.0, 64),
        ]);
        m.strum = Strum::Alternate;
        let out = m.run(&r.notes, &cx(None));
        assert!(out[0].n.qn0 < out[1].n.qn0 && out[2].n.qn0 > out[3].n.qn0);
    }

    #[test]
    fn des_morceaux_egaux_et_une_rampe() {
        let r = roll(&[(0.0, 1.0, 60), (2.0, 1.0, 61)]);
        let mut m = with(Tool::Chop);
        m.slope = -100.0;
        let out = m.run(&r.notes, &cx(MINOR));
        assert_eq!(out.len(), 8);
        // Un morceau ne change pas la hauteur ecrite, meme hors gamme.
        assert_eq!(ps(&out)[4..], [61; 4]);
        assert!((out[1].n.qn0 - 0.25).abs() < 1e-9 && (out[1].n.len - 0.2).abs() < 1e-9);
        assert_eq!([out[0].n.vel, out[3].n.vel], [100, 20]);
        m.slope = 100.0;
        assert!((m.chop_at(0) - 0.2).abs() < 1e-9 && (m.chop_at(3) - 1.0).abs() < 1e-9);
        let r = roll(&[(0.0, 0.5, 60), (1.0, 0.5, 60), (2.0, 0.5, 60)]);
        let mut m = with(Tool::Ramp);
        let v: Vec<i32> = m.run(&r.notes, &cx(None)).iter().map(|m| m.n.vel).collect();
        assert_eq!(v, [40, 80, 120]);
        m.curve = 60.0;
        assert!(m.run(&r.notes, &cx(None))[1].n.vel > 80);
    }

    /// Appliquer : ce qui change garde son numero, le neuf en recoit un et
    /// dit d'ou il vient ; le reste du clip ne bouge pas.
    #[test]
    fn appliquer_ecrit_les_notes() {
        let mut r = roll(&[(0.0, 1.0, 60), (4.0, 1.0, 65)]);
        r.select_only(r.notes[0].id);
        let (a, keep) = (r.notes[0], r.notes[1]);
        let acts = r.acting();
        assert_eq!(acts.len(), 1);
        let made = with(Tool::Chop).run(&acts, &cx(None));
        let born = r.put_made(&acts, &made);
        assert_eq!(r.notes.len(), 5);
        assert!(born.len() == 4 && born.iter().all(|b| b.1 == a.id && b.0 > keep.id));
        assert_eq!(r.sel_count(), 4);
        assert_eq!(r.get(keep.id), Some(&keep));
        assert!(r.notes.iter().all(|n| n.src != 0 && n.id != 0));
        // Rien de choisi : tout le clip, et rien ne se choisit.
        r.clear_sel();
        let acts = r.acting();
        let made = with(Tool::Ramp).run(&acts, &cx(None));
        assert!(r.put_made(&acts, &made).is_empty());
        assert!(!r.has_sel() && r.notes.len() == 5);
    }

    /// Le de reste dans la course des boutons, quel que soit l'outil.
    #[test]
    fn le_de_reste_dans_les_bornes() {
        for tool in TOOLS {
            let mut m = with(tool);
            let mut seen = std::collections::HashSet::new();
            for seed in 1..400u64 {
                m.dice(seed * 7919);
                seen.insert(format!("{m:?}"));
                assert_eq!(m.tool, tool);
                assert!(m.chord < CHORDS.len() && m.invert <= 3 && m.spread <= 2);
                assert!(m.rate < RATES.len() && (10.0..=150.0).contains(&m.arp_gate));
                assert!((1..=3).contains(&m.octaves));
                assert!((2..=16).contains(&m.steps) && (1..=m.steps).contains(&m.hits));
                assert!(m.rotate < 16 && (0.0..=160.0).contains(&m.time));
                assert!((2..=12).contains(&m.cuts) && m.tilt.abs() <= 100.0);
                assert!((1..=127).contains(&m.from) && (1..=127).contains(&m.to));
            }
            assert!(seen.len() > 10, "{tool:?}");
        }
    }

    #[test]
    fn lier_garde_les_accords_ensemble() {
        let r = roll(&[
            (0.0, 0.2, 60),
            (0.03, 0.2, 64),
            (1.0, 0.2, 67),
            (3.0, 0.2, 60),
        ]);
        let mut v = r.notes.clone();
        legato(&mut v, &r.notes, 4.0);
        let ends: Vec<f64> = v
            .iter()
            .map(|n| (n.end() * 100.0).round() / 100.0)
            .collect();
        assert_eq!(ends, [1.0, 1.0, 3.0, 4.0]);
        // Une seule note choisie : jusqu'a la suivante du clip.
        let mut one = vec![r.notes[2]];
        legato(&mut one, &r.notes, 4.0);
        assert!((one[0].end() - 3.0).abs() < 1e-9);
    }

    #[test]
    fn rien_ne_donne_rien() {
        for tool in TOOLS {
            assert!(with(tool).run(&[], &cx(None)).is_empty());
        }
    }
}
