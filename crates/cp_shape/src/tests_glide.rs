//! LE RACCORD, juge aux nombres : une forme redessinee 25 fois par seconde
//! pendant qu'elle court (une boucle, une forme qui repart a chaque note, une
//! forme SUSTAIN tenue puis relachee) ne fait jamais sauter sa sortie, et sa
//! phase ne bouge pas.
//!
//! LE SEUIL D'UN CLAQUEMENT. La sortie est une valeur de 0 a 1 rendue a
//! chaque echantillon. Sans edition, elle avance au plus du pas de la forme
//! elle-meme (`steady`, mesure sur chaque variante dessinee, a la meme
//! vitesse). Une edition peut ajouter au plus un saut de toute la course
//! (1), etale par le raccord sur `GLIDE_S` : `1 / 960` par echantillon a 48
//! kHz, la pente d'un sinus plein de 8 Hz. Le seuil est donc `steady + 1 /
//! 960` : un pas plus grand veut dire qu'une partie de la sortie a bouge plus
//! vite que la forme et qu'un balayage de toute la course en 20 ms, un saut.
//! Sans le raccord (le controle a la fin de chaque test), les memes editions
//! sautent de plusieurs dixiemes en un echantillon.

use crate::model::Draw;
use crate::*;

const SR: f64 = 48000.0;
/// Une edition toutes les 40 ms (le rythme du grand editeur).
const EVERY: u32 = 1920;
/// Le bloc du rendu.
const BLOCK: u32 = 64;

/// Un hasard deterministe (une congruence lineaire).
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn clock(playing: bool, beat: f64) -> Clock {
    Clock {
        srate: SR,
        tempo: 120.0,
        bar: 4.0,
        playing,
        beat,
    }
}

/// Une forme de travail : ses points en ligne droite ou en courbe, des
/// hauteurs tirees ; `env` (une enveloppe) garde les x (la phase d'une forme
/// SUSTAIN tenue ne bouge que si son point SUSTAIN bouge) et ses deux bouts a
/// leur hauteur (une note neuve part de zero, comme avant).
fn variant(base: &Shape, g: &mut Lcg, env: bool) -> Shape {
    let keep_x = env;
    let mut s = base.clone();
    let mut pts = base.points().to_vec();
    let last = pts.len() - 1;
    for (j, p) in pts.iter_mut().enumerate() {
        let dy = (g.next() - 0.5) * 0.9;
        if !(env && (j == 0 || j == last)) {
            p.y = (p.y + dy).clamp(0.0, 1.0);
        }
        if !keep_x && j > 0 && j + 1 < base.len() {
            p.x = (p.x + (g.next() - 0.5) * 0.1).clamp(0.01, 0.99);
        }
        if g.next() < 0.3 {
            p.seg = Seg::Curve((g.next() - 0.5) * 6.0);
        }
    }
    pts.sort_by(|a, b| a.x.total_cmp(&b.x));
    // Une boucle reste fermee : une boucle ouverte saute a chaque tour, par
    // dessin (une scie), pas par l'edition.
    if !env {
        pts[last].y = pts[0].y;
    }
    s.set_points(&pts);
    s.sus = base.sus;
    s
}

/// Le plus grand pas d'une forme a la vitesse `inc` (passes par
/// echantillon), sans edition : sa valeur tous les `inc` sur une passe.
fn steady_step(s: &Shape, inc: f64) -> f64 {
    let n = (1.0 / inc).ceil() as usize + 1;
    let mut worst: f64 = 0.0;
    let mut prev = s.value_at(0.0);
    for i in 1..=n {
        let v = s.value_at((i as f64 * inc).min(1.0));
        worst = worst.max((v - prev).abs());
        prev = v;
    }
    worst
}

/// Ce qu'une course rend : chaque echantillon, la tete et l'etat a la fin de
/// chaque bloc, les echantillons ou une note frappe (un depart voulu), le
/// plus grand saut qu'une edition aurait fait sans raccord.
struct Run {
    out: Vec<f64>,
    heads: Vec<(f64, f64, State)>,
    strikes: Vec<usize>,
    would_jump: f64,
}

/// Fait courir `first` `frames` echantillons, en blocs de [`BLOCK`] ; toutes
/// les [`EVERY`] une variante neuve (si `edit`) ; `notes(frame)` : une
/// frappe ou un relacher a ce debut de bloc.
fn run(
    first: &Shape,
    frames: u32,
    edit: bool,
    keep_x: bool,
    seed: u64,
    notes: &dyn Fn(u32) -> Option<Edge>,
    glide: bool,
) -> Run {
    let mut g = Lcg(seed);
    let mut sh = first.clone();
    let mut core = Core::new(&sh);
    let mut r = Run {
        out: Vec::new(),
        heads: Vec::new(),
        strikes: Vec::new(),
        would_jump: 0.0,
    };
    let mut buf = [0.0; BLOCK as usize];
    let mut f = 0;
    while f < frames {
        if edit && f > 0 && f % EVERY == 0 {
            let new = variant(first, &mut g, keep_x);
            // Ce que la nouvelle forme rendrait ici, sans raccord.
            let mut probe = core;
            probe.reshape(&new);
            probe.finish(&new);
            r.would_jump = r.would_jump.max((probe.output() - core.output()).abs());
            if glide {
                core.reshape_from(&sh, &new);
            } else {
                core.reshape(&new);
            }
            sh = new;
        }
        core.begin(&sh, &clock(true, f as f64 * 120.0 / 60.0 / SR));
        match notes(f) {
            Some(Edge::Strike) => {
                core.strike(&sh);
                r.strikes.push(r.out.len());
            }
            Some(Edge::Release) => core.release(&sh),
            None => {}
        }
        core.render(&sh, &mut buf);
        r.out.extend_from_slice(&buf);
        core.finish(&sh);
        r.heads.push((core.position(), core.phase(), core.state()));
        f += BLOCK;
    }
    r
}

/// Le plus grand pas d'echantillon a echantillon, hors des departs voulus
/// (une frappe de TRIGGER repart du debut).
fn worst_step(r: &Run) -> f64 {
    let mut w: f64 = 0.0;
    for i in 1..r.out.len() {
        if r.strikes.contains(&i) {
            continue;
        }
        w = w.max((r.out[i] - r.out[i - 1]).abs());
    }
    w
}

/// Le seuil (voir le module) : le pas de chaque variante a sa vitesse, plus
/// un saut de toute la course etale sur le raccord.
fn limit(first: &Shape, keep_x: bool, seed: u64, frames: u32, inc: f64) -> f64 {
    let mut g = Lcg(seed);
    let mut steady = steady_step(first, inc);
    for _ in 0..frames / EVERY + 1 {
        steady = steady.max(steady_step(&variant(first, &mut g, keep_x), inc));
    }
    let gn = (GLIDE_S * SR + 0.5).floor();
    steady + 1.0 / gn + 1e-12
}

fn check(name: &str, first: &Shape, keep_x: bool, inc: f64, notes: &dyn Fn(u32) -> Option<Edge>) {
    let frames = 48000 * 3;
    let seed = 7;
    let lim = limit(first, keep_x, seed, frames, inc);
    let calm = run(first, frames, false, keep_x, seed, notes, true);
    let ed = run(first, frames, true, keep_x, seed, notes, true);
    let raw = run(first, frames, true, keep_x, seed, notes, false);
    let (w, wr) = (worst_step(&ed), worst_step(&raw));
    eprintln!(
        "{name:<8} seuil {lim:.5}  pas max avec raccord {w:.5}  sans raccord {wr:.4}  saut evite {:.3}",
        ed.would_jump
    );
    // Les editions sautaient vraiment (le test mord) ...
    assert!(ed.would_jump > 0.25, "{name} : {}", ed.would_jump);
    assert!(wr > 10.0 * lim, "{name} : sans raccord {wr} <= {lim}");
    // ... et le raccord les rend continues.
    assert!(w <= lim, "{name} : {w} > {lim}");
    // La phase et l'etat ne bougent jamais sur des points seuls.
    for (b, (a, e)) in calm.heads.iter().zip(&ed.heads).enumerate() {
        assert_eq!(a.0, e.0, "{name} : position au bloc {b}");
        assert_eq!(a.1, e.1, "{name} : tete au bloc {b}");
        assert_eq!(a.2, e.2, "{name} : etat au bloc {b}");
    }
}

/// Une boucle libre a 2 Hz (un niveau), redessinee 25 fois par seconde.
#[test]
fn a_loop_edited_25_times_a_second_never_jumps() {
    let mut s = Preset::Triangle.shape();
    s.mode = Mode::Loop;
    s.sync = None;
    s.hz = 2.0;
    s.bipolar = false;
    let s = with_points(
        s,
        &[(0.0, 0.2), (0.2, 0.9), (0.45, 0.4), (0.7, 0.8), (1.0, 0.2)],
    );
    check("loop", &s, false, 2.0 / SR, &|_| None);
}

/// Une forme TRIGGER calee a la noire (une hauteur), qui repart a chaque
/// note (toutes les 0,3 s), redessinee 25 fois par seconde.
#[test]
fn a_trigger_edited_25_times_a_second_never_jumps() {
    let mut s = Preset::Saw.shape();
    s.mode = Mode::Trigger;
    s.sync = Some(Div::QUARTER);
    let s = with_points(
        s,
        &[(0.0, 0.5), (0.25, 0.9), (0.5, 0.1), (0.8, 0.6), (1.0, 0.5)],
    );
    // Une noire a 120 : 0,5 s.
    let inc = 1.0 / (0.5 * SR);
    check("trigger", &s, false, inc, &|f| {
        (f % 14400 == 0).then_some(Edge::Strike)
    });
}

/// Une forme SUSTAIN (un niveau) : une note tenue 1,2 s (attaque, chute,
/// palier), relachee, reprise ; ses hauteurs et ses courbes redessinees 25
/// fois par seconde, pendant la course, au palier et pendant le relacher.
#[test]
fn a_sustain_edited_25_times_a_second_never_jumps() {
    let mut s = Preset::Adsr.shape();
    s.ms = 300.0;
    s.bipolar = false;
    let s = with_points(s, &[(0.0, 0.0), (0.2, 1.0), (0.45, 0.6), (1.0, 0.0)]);
    let mut s = s;
    s.sus = 2;
    let inc = 1000.0 / (300.0 * SR);
    check("sustain", &s, true, inc, &|f| match f % 72000 {
        0 => Some(Edge::Strike),
        57600 => Some(Edge::Release),
        _ => None,
    });
}

fn with_points(mut s: Shape, p: &[(f64, f64)]) -> Shape {
    let pts: Vec<Point> = p.iter().map(|&(x, y)| Point::line(x, y)).collect();
    s.set_points(&pts);
    s
}

/// Un autre mode, une autre division (calee, la position est `beat /
/// division`), une autre polarite, une autre graine : la sortie s'y raccorde
/// aussi ; une vitesse qui change ne saute pas (la position reste).
#[test]
fn settings_that_jump_are_joined_too() {
    let mut s = Preset::Sine.shape();
    s.sync = Some(Div::QUARTER);
    s.random = 0.6;
    let mut r = Runner::new(s.clone());
    let mut beat = 3.0;
    let bps = 120.0 / 60.0 / SR;
    let mut last = None::<f64>;
    let gn = (GLIDE_S * SR + 0.5).floor();
    let mut worst: f64 = 0.0;
    let changes: [&dyn Fn(&mut Shape); 5] = [
        &|s| s.sync = Some(Div::new(17).unwrap()),
        &|s| s.bipolar = !s.bipolar,
        &|s| s.seed = 99,
        &|s| s.mode = Mode::Trigger,
        &|s| {
            s.sync = None;
            s.hz = 2.0
        },
    ];
    for k in 0..6 * 50 {
        if k % 50 == 25 {
            let mut n = r.shape().clone();
            changes[k / 50 % 5](&mut n);
            r.set_shape(n);
        }
        r.block(&clock(true, beat), 32, &[]);
        beat += 32.0 * bps;
        if let Some(l) = last {
            worst = worst.max((r.output() - l).abs());
        }
        last = Some(r.output());
    }
    // Un sinus a la noire bouge d'au plus 2 pi / 24000 par echantillon ; 32
    // echantillons par bloc, plus le raccord.
    let lim = 32.0 * (2.0 * std::f64::consts::PI / 24000.0 + 1.0 / gn) * 1.6;
    eprintln!("reglages : pas max {worst:.4} (seuil {lim:.4})");
    assert!(worst < lim, "{worst} {lim}");
}

/// Un retard tenu (une refrappe pendant le retard d'une enveloppe) dont la
/// montee est redessinee : la fin du retard reprend la ou la NOUVELLE montee
/// passe par le niveau tenu, sans saut.
#[test]
fn a_held_delay_follows_its_redrawn_rise() {
    let mut s = Shape::from_points(&[
        Point::step(0.0, 0.0),
        Point::line(0.2, 0.0),
        Point::line(0.5, 1.0),
        Point::line(1.0, 0.0),
    ]);
    s.mode = Mode::OneShot;
    s.sync = None;
    s.ms = 400.0;
    s.bipolar = false;
    let mut r = Runner::new(s.clone());
    let c = clock(false, 0.0);
    r.block(&c, 512, &[(0, Edge::Strike)]);
    // Au milieu de la montee : la refrappe tient ce niveau pendant le retard.
    r.block(&c, 6000, &[]);
    r.block(&c, 32, &[(0, Edge::Strike)]);
    let held = r.raw();
    assert!(held > 0.1 && held < 0.9, "{held}");
    // La montee redessinee (plus douce) : le retard tient toujours, et a sa
    // fin la forme reprend a la hauteur tenue.
    let mut n = s.clone();
    let mut pts = n.points().to_vec();
    pts[2].y = 0.7;
    n.set_points(&pts);
    r.set_shape(n.clone());
    let mut prev = r.output();
    let mut worst: f64 = 0.0;
    for _ in 0..600 {
        r.block(&c, 32, &[]);
        worst = worst.max((r.output() - prev).abs());
        prev = r.output();
    }
    // La pente de la nouvelle montee (0,7 en 0,3 x 400 ms) et le raccord.
    let gn = (GLIDE_S * SR + 0.5).floor();
    let lim = 32.0 * (0.7 / (0.3 * 0.4 * SR) + 1.0 / gn) * 1.5;
    assert!(worst < lim, "{worst} {lim}");
}

/// Sans changement, rien ne bouge : le rendu a l'echantillon reste
/// exactement la forme (le raccord n'existe que pendant un changement).
#[test]
fn no_change_no_glide() {
    let mut s = Preset::Sine.shape();
    s.sync = None;
    s.hz = 3.0;
    let mut r = Runner::new(s.clone());
    let mut same = s.clone();
    same.amount = 0.7;
    for k in 0..100 {
        if k == 50 {
            // Un reglage qui ne fait pas sauter (amount) : pas de raccord.
            r.set_shape(same.clone());
        }
        r.block(&clock(false, 0.0), 480, &[]);
        assert!(!r.gliding(), "bloc {k}");
        let x = r.phase();
        let sh = r.shape();
        let d = Draw::of(sh, 0.0, 0.0, true);
        let want = sh.neutral()
            + (crate::model::eval(sh.points(), x, |j| d.y(sh, j)) - sh.neutral()) * sh.amount;
        assert!((r.output() - want).abs() < 1e-12, "bloc {k}");
    }
}
