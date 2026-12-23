//! RIEN NE CLAQUE (23 decembre) : tout ce qu'on peut toucher pendant qu'un son
//! tient, joue et mesure.
//!
//! # La mesure
//!
//! Un claquement est ce que le PASSAGE ajoute et que ni le son d'avant ni
//! celui d'apres n'ont. Deux nombres, sur des fenetres de 1,3 ms :
//! - L'AIR : l'energie au-dessus de 10 kHz (Butterworth d'ordre 8) ;
//! - LE COUDE : la plus grande difference seconde d'un echantillon au suivant
//!   (un saut, un angle dans une rampe).
//!
//! Chacun se compare au plus fort de ce qu'ont le son d'avant et celui
//! d'apres au palier (pour un reglage continu : ceux des valeurs du milieu
//! aussi), plus un plancher sous lequel personne n'entend ([`AIR_FLOOR`],
//! [`BEND_FLOOR`], en part de la crete du son). Un son qui devient brillant
//! n'est donc pas un claquement. Le score est en decibels ; le seuil :
//! [`LIMIT`].

use std::sync::Arc;

use cp_shape::{Mode as ShapeMode, Preset, Shape};

use crate::modu::{Route, Table, To};
use crate::*;

const SR: f64 = 48000.0;
type Vals = [f64; N_PARAMS];

/// Le plancher de l'air : -80 dB sous la crete du son.
const AIR_FLOOR: f64 = 1e-4;
/// Le plancher du coude : l'angle d'un fondu lineaire de 10 ms.
const BEND_FLOOR: f64 = 2e-3;
/// Le score permis, en dB au-dessus des paliers.
const LIMIT: f64 = 6.0;
/// La fenetre des mesures.
const WIN: usize = 64;

// ---------------------------------------------------------------------------
// La mesure.

/// Un passe-haut de Butterworth d'ordre 8 a 10 kHz (quatre cellules).
struct High {
    c: [[f64; 5]; 4],
    z: [[f64; 2]; 4],
}

impl High {
    fn new() -> High {
        let w = std::f64::consts::TAU * 10_000.0 / SR;
        let c = std::array::from_fn(|k| {
            let q = 0.5 / ((2 * k + 1) as f64 * std::f64::consts::PI / 16.0).cos();
            let al = w.sin() / (2.0 * q);
            let (b, a0) = (1.0 + w.cos(), 1.0 + al);
            [
                0.5 * b / a0,
                -b / a0,
                0.5 * b / a0,
                -2.0 * w.cos() / a0,
                (1.0 - al) / a0,
            ]
        });
        High {
            c,
            z: [[0.0; 2]; 4],
        }
    }

    fn step(&mut self, x: f64) -> f64 {
        let mut x = x;
        for (c, z) in self.c.iter().zip(self.z.iter_mut()) {
            let y = c[0] * x + z[0];
            z[0] = c[1] * x - c[3] * y + z[1];
            z[1] = c[2] * x - c[4] * y;
            x = y;
        }
        x
    }
}

/// L'air et le coude, fenetre par fenetre, le plus fort des deux canaux ; et
/// la crete.
struct Meter {
    air: Vec<f64>,
    bend: Vec<f64>,
    peak: Vec<f64>,
}

impl Meter {
    fn new(l: &[f32], r: &[f32]) -> Meter {
        let n = l.len() / WIN;
        let mut m = Meter {
            air: vec![0.0; n],
            bend: vec![0.0; n],
            peak: vec![0.0; n],
        };
        for x in [l, r] {
            let mut h = High::new();
            let mut e = 0.0;
            let (mut a, mut b) = (0.0, 0.0);
            let mut k = 0;
            for (i, &v) in x[..n * WIN].iter().enumerate() {
                let v = v as f64;
                e += h.step(v).powi(2);
                let d = (v - 2.0 * b + a).abs();
                (a, b) = (b, v);
                m.bend[k] = m.bend[k].max(d);
                m.peak[k] = m.peak[k].max(v.abs());
                if (i + 1) % WIN == 0 {
                    m.air[k] = m.air[k].max((e / WIN as f64).sqrt());
                    e = 0.0;
                    k += 1;
                }
            }
        }
        m
    }

    /// Le plus fort (air, coude, crete) des fenetres de `a` a `b`
    /// (echantillons).
    fn top(&self, a: usize, b: usize) -> [f64; 3] {
        let (a, b) = (a / WIN, (b / WIN).min(self.air.len()));
        let top = |x: &[f64]| x[a..b].iter().copied().fold(0.0, f64::max);
        [top(&self.air), top(&self.bend), top(&self.peak)]
    }
}

fn join(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| a[i].max(b[i]))
}

/// Le score d'un passage contre ses paliers : (air, coude), en dB.
fn score(t: [f64; 3], refs: [f64; 3]) -> (f64, f64) {
    let crest = refs[2].max(0.02);
    let db = |x: f64, r: f64| 20.0 * (x.max(1e-12) / r).log10();
    (
        db(t[0], refs[0] + AIR_FLOOR * crest),
        db(t[1], refs[1] + BEND_FLOOR * crest),
    )
}

// ---------------------------------------------------------------------------
// Un cas.

/// Ce qui tient pendant le geste.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Held {
    One,
    Chord,
    Fixed,
    Keys,
}

type Act = Box<dyn Fn(&mut Engine) + Send + Sync>;

/// Une modulation posee : la table, ses profondeurs (route, -1..1).
type Modu = (Table, Vec<(usize, f64)>);

struct Case {
    name: String,
    vals: Vals,
    held: Held,
    block: usize,
    /// Les echantillons avant le geste, en plus (la phase du son au geste).
    off: usize,
    table: Option<Modu>,
    /// Les gestes : leur instant (echantillons), ce qu'ils font.
    acts: Vec<(usize, Act)>,
    /// Les sons de passage (un bouton qui parcourt sa course, une modulation
    /// a son plus fort) : leurs paliers comptent.
    mids: Vec<(Vals, Option<Modu>)>,
}

#[derive(Clone, Debug)]
struct Row {
    name: String,
    how: String,
    air: f64,
    bend: f64,
    /// Ou est le pire (ms apres le premier geste).
    at: f64,
}

impl Row {
    fn worst(&self) -> f64 {
        self.air.max(self.bend)
    }
}

/// Le temps avant le premier geste, les paliers, et la fenetre jugee apres
/// chaque geste.
const LEAD: usize = 14400;
const REF: usize = 4800;
const AFTER: usize = 2880;
const SETTLE: usize = 9600;

fn sine(hz: f64, secs: f64) -> Arc<Sample> {
    let data: Vec<f32> = (0..(secs * SR) as usize)
        .map(|i| ((i as f64 * hz / SR * std::f64::consts::TAU).sin() * 0.8) as f32)
        .collect();
    Arc::new(Sample::new(data, 1, SR))
}

/// Les deux sons du banc : un la de 110 Hz, et un autre de 165 Hz.
fn sounds() -> &'static [Arc<Sample>; 2] {
    static S: std::sync::OnceLock<[Arc<Sample>; 2]> = std::sync::OnceLock::new();
    S.get_or_init(|| [sine(110.0, 2.0), sine(165.0, 1.3)])
}

fn play(e: &mut Engine, held: Held) {
    match held {
        Held::One => e.note_on(45, 1.0),
        Held::Chord | Held::Keys => {
            for (k, v) in [(45, 1.0), (52, 0.8), (57, 0.9), (61, 0.7)] {
                e.note_on(k, v);
            }
        }
        Held::Fixed => {}
    }
}

fn start(c: &Case, vals: &Vals, table: &Option<Modu>) -> Engine {
    let mut vals = *vals;
    if matches!(c.held, Held::Fixed | Held::Keys) {
        vals[p::TRIGGER] = 0.75;
        vals[p::DRONE_PITCH] = if c.held == Held::Fixed { 0.25 } else { 0.75 };
        // (Le geste qui tourne Drone Note garde la sienne.)
        if vals[p::DRONE_NOTE] == PARAMS[p::DRONE_NOTE].1 {
            vals[p::DRONE_NOTE] = 45.0 / 127.0;
        }
    }
    let mut e = Engine::new(SR);
    e.init_params(&vals);
    for l in 0..LAYERS {
        e.set_sample(l, Some(sounds()[0].clone()));
    }
    if let Some((t, d)) = table {
        e.set_mod_table(t);
        let mut ds = [0.5; modu::ROUTES];
        for &(k, v) in d {
            ds[k] = modu::depth_value(v);
        }
        e.init_depths(&ds);
    }
    play(&mut e, c.held);
    e
}

struct Tape {
    l: Vec<f32>,
    r: Vec<f32>,
}

impl Tape {
    fn run(&mut self, e: &mut Engine, n: usize, block: usize) {
        let mut done = 0;
        while done < n {
            let k = block.min(n - done);
            let at = self.l.len();
            self.l.resize(at + k, 0.0);
            self.r.resize(at + k, 0.0);
            e.process(&mut self.l[at..], &mut self.r[at..]);
            done += k;
        }
    }
}

/// Le palier d'un son tenu : (air, coude, crete) ; module, sur un cycle
/// entier de sa forme (3 Hz).
fn steady(c: &Case, vals: &Vals, table: &Option<Modu>) -> [f64; 3] {
    let mut e = start(c, vals, table);
    let long = if table.is_some() { 4 * REF } else { REF };
    let mut t = Tape {
        l: Vec::new(),
        r: Vec::new(),
    };
    t.run(&mut e, LEAD + long, c.block);
    Meter::new(&t.l, &t.r).top(LEAD, LEAD + long)
}

fn judge(c: &Case) -> Row {
    let mut e = start(c, &c.vals, &c.table);
    let mut t = Tape {
        l: Vec::new(),
        r: Vec::new(),
    };
    // Le geste tombe au debut d'une fenetre de mesure (`off` se rattrape au
    // debut de la bande).
    let t0 = LEAD + REF;
    t.run(&mut e, t0 + c.off, c.block);
    t.l.drain(..c.off);
    t.r.drain(..c.off);
    let mut at = 0;
    for (when, act) in &c.acts {
        t.run(&mut e, when - at, c.block);
        at = *when;
        act(&mut e);
    }
    let end = t0 + at + AFTER;
    t.run(&mut e, AFTER + SETTLE + REF, c.block);
    let m = Meter::new(&t.l, &t.r);
    let mut refs = join(m.top(LEAD, t0), m.top(end + SETTLE, end + SETTLE + REF));
    let tr = m.top(t0, end);
    let mut s = score(tr, refs);
    if s.0.max(s.1) > LIMIT {
        // Avant d'accuser : le son d'apres, ecoute deux secondes. (Un accord
        // FM bat : son air varie de 15 dB d'un dixieme de seconde a l'autre.)
        t.run(&mut e, 96000, c.block);
        let m = Meter::new(&t.l, &t.r);
        refs = join(refs, m.top(end + SETTLE, t.l.len()));
        s = score(tr, refs);
    }
    if s.0.max(s.1) > LIMIT && !c.mids.is_empty() {
        for (v, t) in &c.mids {
            refs = join(refs, steady(c, v, t));
        }
        s = score(tr, refs);
    }
    // Ou : la pire fenetre.
    let mut worst = (0.0, 0);
    for k in t0 / WIN..end / WIN {
        let q = score([m.air[k], m.bend[k], 0.0], refs);
        let q = q.0.max(q.1);
        if worst.1 == 0 || q > worst.0 {
            worst = (q, k);
        }
    }
    Row {
        name: c.name.clone(),
        how: format!("{:?} {}", c.held, c.block),
        air: s.0,
        bend: s.1,
        at: (worst.1 * WIN - t0) as f64 / SR * 1000.0,
    }
}

/// Tous les cas, sur les coeurs de la machine ; un cas garde sa pire ligne.
fn bench(cases: Vec<Case>) -> Vec<Row> {
    let n = std::thread::available_parallelism().map_or(2, |n| n.get().min(4));
    let next = std::sync::atomic::AtomicUsize::new(0);
    let rows = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..n {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(c) = cases.get(i) else { break };
                    let row = judge(c);
                    rows.lock().unwrap().push(row);
                }
            });
        }
    });
    worst_first(rows.into_inner().unwrap())
}

/// Le pire d'abord, une ligne par geste.
fn worst_first(mut rows: Vec<Row>) -> Vec<Row> {
    rows.sort_by(|a: &Row, b| b.worst().total_cmp(&a.worst()));
    let mut seen = std::collections::HashSet::new();
    rows.retain(|r| seen.insert(r.name.clone()));
    rows
}

/// Tous les gestes qui portent `only` ; un reglage a la fois (le tour entier
/// ne tiendrait pas dans la memoire).
fn play_all(full: bool, only: &str) -> Vec<Row> {
    let mut rows = Vec::new();
    let keep = |mut c: Vec<Case>| {
        c.retain(|c| c.name.contains(only));
        c
    };
    for i in (0..N_PARAMS).filter(|&i| is_saved(i)) {
        rows.extend(bench(keep(param_bench(i, full))));
    }
    rows.extend(bench(keep(event_bench(full))));
    worst_first(rows)
}

fn table_text(rows: &[Row], n: usize) -> String {
    let mut s = format!(
        "{:<58} {:>12} {:>7} {:>7} {:>8}\n",
        "geste", "tenu, bloc", "air", "coude", "a (ms)"
    );
    for r in rows.iter().take(n) {
        s.push_str(&format!(
            "{:<58} {:>12} {:7.1} {:7.1} {:8.1}\n",
            r.name, r.how, r.air, r.bend, r.at
        ));
    }
    s
}

// ---------------------------------------------------------------------------
// Les sons du banc.

fn ev(i: usize, k: usize) -> f64 {
    enum_value(i, k).unwrap()
}

/// Une couche sinus tenue : le son ou tout claquement s'entend.
fn pure() -> Vals {
    let mut v = defaults();
    v[p::PHASE] = ev(p::PHASE, 1);
    v[p::SUSTAIN] = 1.0;
    v[p::ATTACK] = 0.2;
    v
}

/// La couche `l` seule, en sinus, dans le mode `m` (table d'ondes a sa
/// premiere image, son boucle, grains du meme son), sous une legere FM.
fn solo(l: usize, m: Mode) -> Vals {
    let mut v = pure();
    for k in 0..LAYERS {
        v[layer_on(k)] = f64::from(u8::from(k == l));
        let mi = Mode::ALL.iter().position(|x| *x == m).unwrap();
        v[layer_param(k, g::MODE)] = ev(layer_param(k, g::MODE), mi);
        v[layer_param(k, g::LEVEL)] = 0.8;
        v[layer_param(k, g::LOOP)] = 1.0;
        v[layer_x(k, x::BASE)] = 45.0 / 127.0;
        v[layer_x(k, x::LOOP_START)] = 0.2;
        v[layer_x(k, x::LOOP_END)] = 0.8;
        v[layer_x(k, x::XFADE)] = 0.2;
        v[layer_x(k, x::FM)] = 0.2;
        if m == Mode::Granular {
            v[layer_param(k, g::POSITION)] = 0.3;
        }
    }
    v
}

/// Trois couches riches, filtre a mi-course, un peu de saturation.
fn rich() -> Vals {
    let mut v = pure();
    for l in 0..LAYERS {
        v[layer_on(l)] = 1.0;
        v[layer_param(l, g::LEVEL)] = 0.6;
        v[layer_param(l, g::SHAPE)] = 0.3 + 0.3 * l as f64;
    }
    v[layer_param(1, g::PITCH)] = 0.5 + 7.0 / 48.0;
    v[layer_param(1, g::MODE)] = ev(layer_param(1, g::MODE), 1);
    v[layer_param(1, g::POSITION)] = 0.4;
    v[p::VOICES] = 2.0 / 6.0;
    v[p::CUTOFF] = 0.5;
    v[p::RESO] = 0.4;
    v[p::DRIVE] = 0.3;
    v
}

fn set(i: usize, v: f64) -> Act {
    Box::new(move |e| e.set_param(i, v))
}

/// Les gestes d'un reglage : (nom, valeur de depart, gestes, valeurs de
/// passage).
type Move = (String, f64, Vec<(usize, f64)>, Vec<f64>);

/// La cadence d'ecriture de la fenetre : 16 a 33 ms.
const UI: [usize; 2] = [768, 1584];

fn moves(i: usize) -> Vec<Move> {
    let mut out: Vec<Move> = Vec::new();
    let name = PARAMS[i].0;
    if is_toggle(i) {
        for (a, b) in [(0.0, 1.0), (1.0, 0.0)] {
            out.push((format!("{name} {a} -> {b}"), a, vec![(0, b)], vec![]));
        }
        return out;
    }
    if let Some(names) = enum_names(i) {
        // Chaque case vers la suivante, et retour : chaque valeur se prend et
        // se quitte.
        let n = names.len();
        for k in 0..n {
            for j in [(k + 1) % n, (k + n - 1) % n] {
                out.push((
                    format!("{name} {} -> {}", names[k], names[j]),
                    ev(i, k),
                    vec![(0, ev(i, j))],
                    vec![],
                ));
            }
        }
        return out;
    }
    let mids = vec![0.1, 0.25, 0.4, 0.5, 0.6, 0.75, 0.9];
    out.push((format!("{name} 0 -> 1"), 0.0, vec![(0, 1.0)], mids.clone()));
    out.push((format!("{name} 1 -> 0"), 1.0, vec![(0, 0.0)], mids.clone()));
    // Le bouton tourne : un pas par ecriture de la fenetre.
    for (every, up) in UI.iter().zip([true, false]) {
        let at = |k: usize| {
            let v = 0.2 + 0.05 * k as f64;
            if up { v } else { 1.0 - v }
        };
        let acts = (0..12).map(|k| (k * every, at(k + 1))).collect();
        out.push((
            format!("{name} tourne ({} ms)", every / 48),
            at(0),
            acts,
            (0..=12).step_by(2).map(at).collect(),
        ));
    }
    out
}

fn param_cases(
    i: usize,
    tag: &str,
    base: &Vals,
    held: Held,
    block: usize,
    off: usize,
) -> Vec<Case> {
    moves(i)
        .into_iter()
        .map(|(name, from, acts, mids)| {
            let with = |x: f64| {
                let mut v = *base;
                v[i] = x;
                v
            };
            Case {
                name: format!("{name} [{tag}]"),
                vals: with(from),
                held,
                block,
                off,
                table: None,
                acts: acts.into_iter().map(|(t, v)| (t, set(i, v))).collect(),
                mids: mids.into_iter().map(|x| (with(x), None)).collect(),
            }
        })
        .collect()
}

/// Un reglage, sur les sons ou il s'entend.
fn param_bench(i: usize, full: bool) -> Vec<Case> {
    let mut out = Vec::new();
    let ctx: Vec<(Held, usize, usize)> = if full {
        let mut c = Vec::new();
        for h in [Held::One, Held::Chord, Held::Fixed, Held::Keys] {
            for (b, off) in [(64, 0), (64, 109), (128, 271), (512, 55)] {
                c.push((h, b, off));
            }
        }
        c
    } else {
        vec![(Held::One, 128, 0), (Held::One, 64, 109)]
    };
    let layer = gen_of(i)
        .or_else(|| x_of(i))
        .map(|(l, _)| l)
        .or_else(|| fm_of(i));
    let mut bases: Vec<(String, Vals)> = vec![("riche".into(), rich())];
    match layer {
        Some(l) => {
            // Les trois couches passent par le meme code : A suffit au
            // test court.
            if l > 0 && !full {
                return out;
            }
            for m in Mode::ALL {
                bases.push((format!("{} seul", m.short()), solo(l, m)));
            }
        }
        None => {
            bases.push(("sinus".into(), pure()));
            bases.push(("sample".into(), solo(0, Mode::Sample)));
            // Les temps de l'ampli : une note encore dans sa chute.
            if AMP_ENV.contains(&i) {
                let mut v = pure();
                v[p::SUSTAIN] = 0.3;
                v[p::DECAY] = 0.6;
                v[p::ATTACK] = 0.1;
                bases.push(("chute".into(), v));
            }
            // La gamme : une couche calee, desaccordee.
            if matches!(i, p::SCALE | p::SCALE_ROOT) {
                let mut v = pure();
                v[layer_x(0, x::SNAP)] = 1.0;
                v[p::SCALE] = ev(p::SCALE, 2);
                v[p::PITCH] = 0.5 + 1.0 / 48.0;
                bases.push(("calee".into(), v));
            }
        }
    }
    for (tag, base) in &bases {
        for &(h, b, off) in &ctx {
            out.extend(param_cases(i, tag, base, h, b, off));
        }
    }
    out
}

struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) as f64 / (1u64 << 31) as f64
    }
}

/// Un tirage de tous les reglages du son (ce que fait ROLL), l'ampli et le
/// jeu mis a part.
fn rolled(seed: u64) -> Vals {
    let mut g = Lcg(seed);
    let mut v = pure();
    for (i, x) in v.iter_mut().enumerate().take(p::ENV_OUT) {
        let play = (p::TRIGGER..=p::HOLD).contains(&i);
        let amp = AMP_ENV.contains(&i) || i == p::LEVEL || i == p::CLICK;
        if is_user(i) && !play && !amp {
            *x = g.next();
        }
    }
    for l in 0..LAYERS {
        v[fm_from(l)] = g.next();
        v[fm_type(l)] = g.next();
    }
    v[p::A_ON] = 1.0;
    v
}

fn lfo(p: Preset, hz: f64) -> Shape {
    let mut s = p.shape();
    s.mode = ShapeMode::Loop;
    s.sync = None;
    s.hz = hz;
    s.smooth = 0.0;
    s.random = 0.0;
    s
}

fn mods(slots: &[(usize, Shape)], routes: &[(usize, usize, usize, f64)]) -> Table {
    let mut t = Table::default();
    for (i, s) in slots {
        t.slots[*i] = Some(s.clone());
    }
    for &(k, slot, to, center) in routes {
        t.routes[k] = Some(Route {
            slot,
            to: To::Param(to),
            center,
        });
    }
    t.validate();
    t
}

/// Tout ce qui n'est pas un reglage : les notes, les sons, la modulation, le
/// transport, l'etat, la remise a zero.
fn event_bench(full: bool) -> Vec<Case> {
    let mut out: Vec<Case> = Vec::new();
    let blocks: &[usize] = if full { &[64, 128, 512] } else { &[64, 512] };
    let offs: &[usize] = if full { &[0, 55, 109, 271] } else { &[0, 109] };
    type Acts<'a> = &'a dyn Fn() -> Vec<(usize, Act)>;
    let mut add = |name: &str, vals: Vals, held: Held, table: Option<Modu>, acts: Acts| {
        for &block in blocks {
            for &off in offs {
                out.push(Case {
                    name: name.to_string(),
                    vals,
                    held,
                    block,
                    off,
                    table: table.clone(),
                    acts: acts(),
                    mids: Vec::new(),
                });
            }
        }
    };
    fn one(f: impl Fn(&mut Engine) + Send + Sync + 'static) -> Vec<(usize, Act)> {
        vec![(0, Box::new(f))]
    }
    let with = |base: Vals, sets: &[(usize, f64)]| {
        let mut v = base;
        for &(i, x) in sets {
            v[i] = x;
        }
        v
    };

    // --- Les notes. L'attaque est de 40 ms : ce qui claquerait est ce qu'on
    // coupe, pas ce qui nait.
    for (tag, base) in [
        ("sinus", pure()),
        ("sample", solo(0, Mode::Sample)),
        ("riche", rich()),
    ] {
        let poly4 = with(base, &[(p::POLY, 3.0 / 15.0)]);
        add(
            &format!("vol de voix [{tag}]"),
            poly4,
            Held::Chord,
            None,
            &|| one(|e| e.note_on(69, 1.0)),
        );
        add(
            &format!("huit vols en rafale [{tag}]"),
            poly4,
            Held::Chord,
            None,
            &|| {
                (0..8u8)
                    .map(|k| {
                        let f: Act = Box::new(move |e| e.note_on(60 + 2 * k, 1.0));
                        (k as usize * 211, f)
                    })
                    .collect()
            },
        );
        let mono = with(base, &[(p::POLY, 0.0), (p::LEGATO, 0.0)]);
        add(
            &format!("mono, refrappe [{tag}]"),
            mono,
            Held::One,
            None,
            &|| {
                vec![
                    (0, Box::new(|e: &mut Engine| e.note_on(50, 0.8)) as Act),
                    (900, Box::new(|e: &mut Engine| e.note_on(45, 1.0))),
                ]
            },
        );
        let legato = with(base, &[(p::POLY, 0.0), (p::VEL_CUTOFF, 1.0)]);
        add(
            &format!("mono, legato [{tag}]"),
            legato,
            Held::One,
            None,
            &|| {
                vec![
                    (0, Box::new(|e: &mut Engine| e.note_on(57, 0.3)) as Act),
                    (900, Box::new(|e: &mut Engine| e.note_off(57))),
                ]
            },
        );
        add(
            &format!("meme touche [{tag}]"),
            base,
            Held::One,
            None,
            &|| {
                vec![
                    (0, Box::new(|e: &mut Engine| e.note_on(45, 0.6)) as Act),
                    (70, Box::new(|e: &mut Engine| e.note_on(45, 1.0))),
                    (900, Box::new(|e: &mut Engine| e.note_on(45, 1.0))),
                ]
            },
        );
        add(
            &format!("note lachee [{tag}]"),
            base,
            Held::One,
            None,
            &|| one(|e| e.note_off(45)),
        );
        let short = with(base, &[(p::RELEASE, 0.0)]);
        add(
            &format!("note lachee, relacher 1 ms [{tag}]"),
            short,
            Held::One,
            None,
            &|| one(|e| e.note_off(45)),
        );
        add(
            &format!("tout couper (CC 120) [{tag}]"),
            base,
            Held::Chord,
            None,
            &|| one(|e| e.midi([0xB0, 120, 0])),
        );
        add(
            &format!("tout relacher (CC 123) [{tag}]"),
            base,
            Held::Chord,
            None,
            &|| one(|e| e.midi([0xB0, 123, 0])),
        );
        add(
            &format!("remise a zero [{tag}]"),
            base,
            Held::Chord,
            None,
            &|| one(|e| e.kill()),
        );
        add(
            &format!("remise a zero, bourdon [{tag}]"),
            base,
            Held::Fixed,
            None,
            &|| one(|e| e.kill()),
        );
        add(
            &format!("roue de hauteur [{tag}]"),
            base,
            Held::One,
            None,
            &|| {
                [1.0, -1.0, 0.3, 0.0]
                    .into_iter()
                    .enumerate()
                    .map(|(k, b)| {
                        (
                            k * 600,
                            Box::new(move |e: &mut Engine| e.set_bend(b)) as Act,
                        )
                    })
                    .collect()
            },
        );
        add(&format!("HOLD [{tag}]"), base, Held::One, None, &|| {
            vec![(0, set(p::HOLD, 1.0)), (3000, set(p::HOLD, 0.0))]
        });
        add(
            &format!("HOLD, bourdon [{tag}]"),
            base,
            Held::Fixed,
            None,
            &|| vec![(0, set(p::HOLD, 1.0)), (3000, set(p::HOLD, 0.0))],
        );
        for held in [Held::Fixed, Held::Keys] {
            add(
                &format!("porte [{tag}] {held:?}"),
                base,
                held,
                None,
                &|| {
                    vec![
                        (0, set(p::GATE, 1.0)),
                        (6000, set(p::GATE_SYNC, 0.45)),
                        (12000, set(p::GATE_SYNC, 0.25)),
                        (15000, set(p::GATE_DUTY, 0.9)),
                        (20000, set(p::GATE_RATE, 0.9)),
                        (24000, set(p::GATE, 0.0)),
                    ]
                },
            );
            add(
                &format!("quitter le bourdon [{tag}] {held:?}"),
                base,
                held,
                None,
                &|| vec![(0, set(p::TRIGGER, 0.25))],
            );
            add(
                &format!("Fixed <-> Keys [{tag}] {held:?}"),
                base,
                held,
                None,
                &|| {
                    let to = if held == Held::Fixed { 0.75 } else { 0.25 };
                    vec![(0, set(p::DRONE_PITCH, to))]
                },
            );
        }
        add(
            &format!("accord neuf [{tag}]"),
            base,
            Held::Keys,
            None,
            &|| {
                vec![
                    (
                        0,
                        Box::new(|e: &mut Engine| {
                            for k in [45, 52, 57, 61] {
                                e.note_off(k);
                            }
                            e.note_on(50, 1.0);
                        }) as Act,
                    ),
                    (400, Box::new(|e: &mut Engine| e.note_on(57, 1.0))),
                ]
            },
        );
        add(
            &format!("des notes au bourdon [{tag}]"),
            base,
            Held::Chord,
            None,
            &|| vec![(0, set(p::DRONE_PITCH, 0.25)), (0, set(p::TRIGGER, 0.75))],
        );
        add(
            &format!("passer mono [{tag}]"),
            base,
            Held::Chord,
            None,
            &|| vec![(0, set(p::POLY, 0.0)), (2400, set(p::POLY, 1.0))],
        );
        // --- Les fondus qui se croisent : un vol, une frappe, un relacher
        // pendant qu'un mode change ; un mode pendant un autre.
        add(
            &format!("un vol dans un fondu [{tag}]"),
            poly4,
            Held::Chord,
            None,
            &|| {
                vec![
                    (0, set(p::FILTER_TYPE, ev(p::FILTER_TYPE, 1))),
                    (150, Box::new(|e: &mut Engine| e.note_on(69, 1.0)) as Act),
                    (300, set(p::MODE, ev(p::MODE, 1))),
                    (420, Box::new(|e: &mut Engine| e.note_on(52, 0.9))),
                    (700, Box::new(|e: &mut Engine| e.note_off(57))),
                    (760, set(p::ANTI_ALIAS, ev(p::ANTI_ALIAS, 2))),
                    (1000, Box::new(|e: &mut Engine| e.kill())),
                ]
            },
        );
        let slide = with(
            base,
            &[(p::POLY, 0.0), (p::GLIDE, 0.4), (p::GLIDE_MODE, 0.75)],
        );
        add(
            &format!("mono, en glissant [{tag}]"),
            slide,
            Held::One,
            None,
            &|| {
                vec![
                    (0, Box::new(|e: &mut Engine| e.note_on(52, 0.8)) as Act),
                    (900, set(p::GLIDE, 0.1)),
                    (2400, Box::new(|e: &mut Engine| e.note_off(52))),
                ]
            },
        );
        add(
            &format!("la pedale [{tag}]"),
            base,
            Held::Chord,
            None,
            &|| {
                vec![
                    (0, Box::new(|e: &mut Engine| e.set_pedal(true)) as Act),
                    (100, Box::new(|e: &mut Engine| e.note_off(45))),
                    (1500, Box::new(|e: &mut Engine| e.set_pedal(false))),
                ]
            },
        );
        let gated = with(base, &[(p::GATE, 1.0), (p::GATE_SYNC, 0.45)]);
        add(
            &format!("porte calee, le transport part [{tag}]"),
            gated,
            Held::Fixed,
            None,
            &|| {
                let tr = |beats: f64, playing: bool| -> Act {
                    Box::new(move |e| {
                        e.set_transport(Transport {
                            tempo: 120.0,
                            playing,
                            beats: Some(beats),
                            bar_start: Some(0.0),
                            tsig: (4, 4),
                        })
                    })
                };
                vec![
                    (0, tr(0.03, true)),
                    (5000, tr(2.4, true)),
                    (9000, tr(2.4, false)),
                ]
            },
        );
        // --- L'etat relu, et ROLL : tout d'un coup.
        for seed in 0..if full { 24 } else { 6 } {
            let to = rolled(seed);
            add(
                &format!("ROLL {seed} [{tag}]"),
                base,
                Held::One,
                None,
                &|| {
                    one(move |e| {
                        for (i, &x) in to.iter().enumerate() {
                            if x != e.param(i) {
                                e.set_param(i, x);
                            }
                        }
                    })
                },
            );
            add(
                &format!("d'un tirage a l'autre {seed}"),
                to,
                Held::One,
                None,
                &|| {
                    (0..4)
                        .map(|k| {
                            let to = rolled(100 + seed + k);
                            (
                                k as usize * 1584,
                                Box::new(move |e: &mut Engine| e.sync(&to)) as Act,
                            )
                        })
                        .collect()
                },
            );
        }
    }
    // --- Les sons.
    for m in [Mode::Sample, Mode::Granular] {
        let v = solo(0, m);
        let tag = m.short();
        add(
            &format!("un autre son [{tag}]"),
            v,
            Held::One,
            None,
            &|| one(|e| e.set_sample(0, Some(sounds()[1].clone()))),
        );
        add(
            &format!("son retire puis remis [{tag}]"),
            v,
            Held::One,
            None,
            &|| {
                vec![
                    (0, Box::new(|e: &mut Engine| e.set_sample(0, None)) as Act),
                    (
                        2400,
                        Box::new(|e: &mut Engine| e.set_sample(0, Some(sounds()[1].clone()))),
                    ),
                ]
            },
        );
    }
    let mut once = solo(0, Mode::Sample);
    once[p::LOOP] = 0.0;
    // (Il finit 17 ms apres le debut de la fenetre jugee.)
    once[p::LENGTH] = 0.2083;
    add("un son qui finit", once, Held::One, None, &|| one(|_| {}));
    // Des grains lus jusqu'au bout du son.
    let mut edge = solo(0, Mode::Granular);
    edge[p::SPRAY] = 0.0;
    edge[p::SIZE] = 0.5;
    edge[p::POSITION] = 0.3;
    add("des grains au bout du son", edge, Held::One, None, &|| {
        vec![(0, set(p::POSITION, 0.999))]
    });

    // --- La modulation interne.
    let dst = [
        ("Level", p::LEVEL),
        ("Cutoff", p::CUTOFF),
        ("Pitch", layer_x(0, x::PITCH_MOD)),
        ("Shape", p::SHAPE),
        ("FM", layer_x(0, x::FM)),
        ("Pan", layer_x(0, x::PAN)),
    ];
    for (name, i) in dst {
        let mut v = pure();
        v[p::LEVEL] = 0.5;
        v[p::CUTOFF] = 0.6;
        v[layer_x(0, x::FM)] = 0.2;
        let tri = lfo(Preset::Triangle, 3.0);
        let t = mods(&[(0, tri.clone())], &[(0, 0, i, 0.5)]);
        let deep = vec![(0, 0.6)];
        let go = |t: Table| -> Act { Box::new(move |e| e.set_mod_table(&t)) };
        add(
            &format!("une route arrive : {name}"),
            v,
            Held::One,
            None,
            &|| {
                let t = t.clone();
                one(move |e| {
                    e.set_mod_table(&t);
                    e.set_depth(0, modu::depth_value(0.6));
                })
            },
        );
        let on = Some((t.clone(), deep.clone()));
        add(
            &format!("une route part : {name}"),
            v,
            Held::One,
            on.clone(),
            &|| vec![(0, go(Table::default()))],
        );
        add(
            &format!("une route change de cible : {name}"),
            v,
            Held::One,
            on.clone(),
            &|| {
                let to = if i == p::LEVEL { p::CUTOFF } else { p::LEVEL };
                vec![(0, go(mods(&[(0, tri.clone())], &[(0, 0, to, 0.5)])))]
            },
        );
        add(
            &format!("une forme redessinee : {name}"),
            v,
            Held::One,
            on.clone(),
            &|| {
                (0..6)
                    .map(|k| {
                        let mut s = tri.clone();
                        let mut pts = s.points().to_vec();
                        pts[1].y = if k % 2 == 0 { 0.1 } else { 0.9 };
                        s.set_points(&pts);
                        (k * 1920, go(mods(&[(0, s)], &[(0, 0, i, 0.5)])))
                    })
                    .collect()
            },
        );
        add(
            &format!("sa vitesse, sa synchro : {name}"),
            v,
            Held::One,
            on.clone(),
            &|| {
                let mut fast = tri.clone();
                fast.hz = 7.0;
                let mut sync = tri.clone();
                sync.sync = cp_shape::Div::from_name("1/8");
                vec![
                    (0, go(mods(&[(0, fast)], &[(0, 0, i, 0.5)]))),
                    (1920, go(mods(&[(0, sync)], &[(0, 0, i, 0.5)]))),
                    (3840, go(mods(&[(0, tri.clone())], &[(0, 0, i, 0.5)]))),
                ]
            },
        );
        for to in [ShapeMode::Trigger, ShapeMode::OneShot, ShapeMode::Sustain] {
            add(
                &format!("son mode {to:?} : {name}"),
                v,
                Held::One,
                on.clone(),
                &|| {
                    let mut s = tri.clone();
                    s.mode = to;
                    s.ms = 300.0;
                    vec![
                        (0, go(mods(&[(0, s)], &[(0, 0, i, 0.5)]))),
                        (4800, go(mods(&[(0, tri.clone())], &[(0, 0, i, 0.5)]))),
                    ]
                },
            );
        }
        add(
            &format!("sa profondeur : {name}"),
            v,
            Held::One,
            on.clone(),
            &|| {
                [1.0, -1.0, 0.0, 0.6]
                    .into_iter()
                    .enumerate()
                    .map(|(k, d)| {
                        let f: Act = Box::new(move |e| e.set_depth(0, modu::depth_value(d)));
                        (k * 1584, f)
                    })
                    .collect()
            },
        );
        let mut s = tri.clone();
        s.sync = cp_shape::Div::from_name("1/4");
        let synced = Some((mods(&[(0, s)], &[(0, 0, i, 0.5)]), deep.clone()));
        add(
            &format!("le transport : {name}"),
            v,
            Held::One,
            synced,
            &|| {
                let tr = |beats: f64, playing: bool, tempo: f64| -> Act {
                    Box::new(move |e| {
                        e.set_transport(Transport {
                            tempo,
                            playing,
                            beats: Some(beats),
                            bar_start: Some(0.0),
                            tsig: (4, 4),
                        })
                    })
                };
                vec![
                    (0, tr(0.37, true, 120.0)),
                    (4800, tr(2.9, true, 120.0)),
                    (9600, tr(3.1, true, 87.0)),
                    (14400, tr(3.3, false, 120.0)),
                ]
            },
        );
    }
    // Un tirage, un autre mode sous une modulation qui court.
    for (name, i) in [
        ("Cutoff", p::CUTOFF),
        ("Pitch", layer_x(0, x::PITCH_MOD)),
        ("A Level", p::A_LEVEL),
        ("Drive", p::DRIVE),
    ] {
        let tri = lfo(Preset::Triangle, 3.0);
        let on = Some((mods(&[(0, tri)], &[(0, 0, i, 0.5)]), vec![(0, 0.6)]));
        let to = rolled(7);
        add(
            &format!("un tirage module : {name}"),
            pure(),
            Held::One,
            on.clone(),
            &|| one(move |e| e.sync(&to)),
        );
        add(
            &format!("un autre mode, module : {name}"),
            rich(),
            Held::One,
            on,
            &|| vec![(0, set(p::MODE, ev(p::MODE, 2)))],
        );
    }
    // --- L'ampli dessine, edite pendant qu'une note tient.
    let env = |y: f64| {
        let mut s = Preset::Adsr.shape();
        s.mode = ShapeMode::Sustain;
        s.ms = 600.0;
        let mut pts = s.points().to_vec();
        let k = pts.len() - 2;
        pts[k].y = y;
        s.set_points(&pts);
        Table {
            amp: Some(s),
            ..Table::default()
        }
    };
    add(
        "l'ampli dessine arrive, s'edite, part",
        pure(),
        Held::One,
        None,
        &|| {
            let mut a: Vec<(usize, Act)> = [0.8, 0.3, 0.9, 0.1, 0.6]
                .into_iter()
                .enumerate()
                .map(|(k, y)| {
                    let t = env(y);
                    (
                        k * 1920,
                        Box::new(move |e: &mut Engine| e.set_mod_table(&t)) as Act,
                    )
                })
                .collect();
            a.push((12000, Box::new(|e| e.set_mod_table(&Table::default()))));
            a
        },
    );
    // D'un tirage a l'autre : chacun a son tour est un son d'avant et d'apres.
    for c in out.iter_mut() {
        if let Some(seed) = c.name.strip_prefix("d'un tirage a l'autre ") {
            let seed: u64 = seed.parse().unwrap();
            c.mids = (0..4).map(|k| (rolled(100 + seed + k), None)).collect();
        }
    }
    // Une forme qui module a son plus fort : c'est le son du reglage, pas un
    // claquement.
    for c in out.iter_mut() {
        if let Some((t, d)) = &c.table {
            let mut at: Vec<f64> = d.iter().map(|x| x.1).collect();
            if c.name.starts_with("sa profondeur") {
                at.extend([1.0, -1.0]);
            }
            c.mids = at
                .into_iter()
                .map(|x| (c.vals, Some((t.clone(), vec![(0, x)]))))
                .collect();
        }
    }
    out
}

/// LE GARDE : aucun geste ne depasse [`LIMIT`]. S'il tombe, le tableau dit
/// lequel, ou, et de combien ; `click_report` donne tout le reste.
#[test]
fn nothing_clicks() {
    let rows = play_all(false, "");
    assert!(
        rows.len() > 1000,
        "le banc a perdu des gestes : {}",
        rows.len()
    );
    let bad = rows.iter().filter(|r| r.worst() > LIMIT).count();
    assert!(
        bad == 0,
        "{bad} gestes claquent (seuil {LIMIT} dB)\n{}",
        table_text(&rows, bad + 5)
    );
}

/// Le banc entend : un son coupe net, un saut, un angle ; et il laisse passer
/// un fondu de 10 ms et un son qui devient brillant.
#[test]
fn the_bench_hears_a_click_and_lets_a_fade_pass() {
    let n = 9600;
    let tone = |i: usize, hz: f64| (i as f64 * hz / SR * std::f64::consts::TAU).sin() * 0.5;
    let of = |f: &dyn Fn(usize) -> f64| {
        let x: Vec<f32> = (0..n).map(|i| f(i) as f32).collect();
        let m = Meter::new(&x, &x);
        let refs = join(m.top(1280, 4096), m.top(8000, n));
        let s = score(m.top(4096, 7680), refs);
        s.0.max(s.1)
    };
    let at = 4800;
    let cut = of(&|i| if i < at + 100 { tone(i, 110.0) } else { 0.0 });
    let jump = of(&|i| tone(i, 110.0) * if i < at + 100 { 1.0 } else { 0.8 });
    let fade = of(&|i| tone(i, 110.0) * (1.0 - (i.saturating_sub(at) as f64 / 480.0).min(1.0)));
    let bright = of(&|i| {
        let t = (i.saturating_sub(at) as f64 / 960.0).min(1.0);
        tone(i, 110.0) + ease_(t) * 0.3 * tone(i, 12_000.0)
    });
    assert!(cut > 20.0 && jump > 6.0, "coupe {cut:.1}, saut {jump:.1}");
    assert!(
        fade < LIMIT && bright < LIMIT,
        "fondu {fade:.1}, brillant {bright:.1}"
    );
}

fn ease_(t: f64) -> f64 {
    t * t * (3.0 - 2.0 * t)
}

/// Des grains lus au bout du son : leur fenetre ne se ferme pas avant lui,
/// ils s'y eteignent en douceur (coupes net, chacun claquait, au repos).
#[test]
fn grains_at_the_end_of_a_sound_do_not_pop() {
    let at = |pos: f64| {
        let mut v = solo(0, Mode::Granular);
        v[layer_x(0, x::FM)] = 0.0;
        v[p::SPRAY] = 0.0;
        v[p::SIZE] = 0.6;
        v[p::POSITION] = pos;
        let c = Case {
            name: String::new(),
            vals: v,
            held: Held::One,
            block: 128,
            off: 0,
            table: None,
            acts: Vec::new(),
            mids: Vec::new(),
        };
        steady(&c, &v, &None)
    };
    let mid = at(0.5);
    for pos in [0.96, 0.98, 0.99] {
        let (air, bend) = score(at(pos), mid);
        assert!(
            air < LIMIT && bend < LIMIT,
            "a {pos} : air {air:.1}, coude {bend:.1}"
        );
    }
}

/// Le tableau entier. `CLICKS_FULL=1` : les trois couches, toutes les facons
/// de tenir, d'autres blocs et d'autres phases (quelques minutes) ;
/// `CLICKS_ONLY=mot` : les gestes qui le portent ; `CLICKS_TOP=n` lignes.
#[test]
#[ignore]
fn click_report() {
    let t = std::time::Instant::now();
    let full = std::env::var("CLICKS_FULL").is_ok();
    let only = std::env::var("CLICKS_ONLY").unwrap_or_default();
    let rows = play_all(full, &only);
    let bad = rows.iter().filter(|r| r.worst() > LIMIT).count();
    let top = std::env::var("CLICKS_TOP")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(120);
    eprintln!("{}", table_text(&rows, top));
    eprintln!(
        "{} gestes, {bad} au-dessus de {LIMIT} dB, {:.1} s",
        rows.len(),
        t.elapsed().as_secs_f64()
    );
}

// ---------------------------------------------------------------------------
// Au repos : des claquements qui se repetent dans un son tenu (un grain coupe,
// la couture d'une boucle).

/// La tranche la plus claire d'un son tenu contre la mediane, en dB : un son
/// regulier a le meme air partout. (Par tranches de 21 ms, plus d'une
/// periode : une dent de scie n'est pas un claquement.)
fn rest(v: &Vals, secs: f64) -> f64 {
    let c = Case {
        name: String::new(),
        vals: *v,
        held: Held::One,
        block: 128,
        off: 0,
        table: None,
        acts: Vec::new(),
        mids: Vec::new(),
    };
    let mut e = start(&c, v, &None);
    let mut t = Tape {
        l: Vec::new(),
        r: Vec::new(),
    };
    t.run(&mut e, LEAD + (secs * SR) as usize, c.block);
    let m = Meter::new(&t.l, &t.r);
    let (a, b) = (LEAD / WIN, m.air.len());
    let mut w: Vec<f64> = m.air[a..b]
        .chunks_exact(16)
        .map(|x| x.iter().copied().fold(0.0, f64::max))
        .collect();
    w.sort_by(f64::total_cmp);
    let crest = m.peak[a..b].iter().copied().fold(0.02, f64::max);
    let r = w[w.len() - 1] / (w[w.len() / 2] + AIR_FLOOR * crest);
    20.0 * r.max(1e-9).log10()
}

/// Chaque mode, chaque reglage de la couche A et du son en `n + 1` valeurs :
/// (dB, reglage), le pire d'abord.
fn rest_table(n: usize, secs: f64) -> Vec<(f64, String)> {
    let mut cases: Vec<(String, Vals)> = Vec::new();
    for m in Mode::ALL {
        for i in (0..N_PARAMS).filter(|&i| is_saved(i)) {
            let layer = gen_of(i)
                .or_else(|| x_of(i))
                .map(|(l, _)| l)
                .or_else(|| fm_of(i));
            if layer.is_some_and(|l| l > 0) {
                continue;
            }
            for k in 0..=n {
                let mut v = solo(0, m);
                v[i] = k as f64 / n as f64;
                cases.push((format!("{} {} {:.2}", m.short(), PARAMS[i].0, v[i]), v));
            }
        }
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let out = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                while let Some((name, v)) =
                    cases.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
                {
                    let db = rest(v, secs);
                    out.lock().unwrap().push((db, name.clone()));
                }
            });
        }
    });
    let mut out = out.into_inner().unwrap();
    out.sort_by(|a: &(f64, String), b| b.0.total_cmp(&a.0));
    out
}

/// Un son tenu ne claque pas, quel que soit le reglage pousse a bout. (X-Fade
/// a zero est la couture qu'on a demandee : son claquement est dans le son.)
#[test]
fn nothing_pops_in_a_held_sound() {
    let rows = rest_table(2, 0.8);
    let bad: Vec<_> = rows
        .iter()
        .filter(|(db, n)| *db > 20.0 && !n.contains("X-Fade 0.00"))
        .collect();
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
#[ignore]
fn rest_report() {
    for (db, n) in rest_table(6, 1.5).iter().take(60) {
        eprintln!("{db:7.1}  {n}");
    }
}
