//! LA MIGRATION AU MEME SON : les JSFX d'avant (`CP_Mod LFO`, le bloc ENV
//! du JSFX Notes) joues par le vrai EEL2 (`tools/eel_real`, eelrun), contre
//! le coureur `cp_shape::Runner` de la forme que `cp_fxc::migrate` en fait
//! (le JSFX Shapes rend exactement le coureur : `cp_shape/tests/jsfx_exact`).
//!
//! - Un LFO libre : la sortie de chaque bloc, a sa fin, des deux cotes.
//! - Un LFO cale : la banque d'avant lisait `beat_position` au DEBUT du
//!   bloc, la forme a sa fin (un bloc plus tot qu'avant, au meme dessin) :
//!   le bloc k + 1 d'avant contre le bloc k de la forme.
//! - Une enveloppe : la sortie de chaque bloc, notes, refrappes (dans le
//!   retard, l'attaque, le maintien, la chute, le relacher), pedale.
//!
//! L'ecart mesure s'ecrit (`cargo test -p cp_fxc --test migrate_exact --
//! --nocapture`). eelrun se construit par `tools/eel_real/build.cmd` dans
//! `%TEMP%\cp_eel_real` (ou la variable EELRUN) ; absent, ces tests le
//! disent et passent. Ils travaillent dans un dossier temporaire et n'en
//! effacent que les fichiers qu'ils ont ecrits.

use std::path::{Path, PathBuf};
use std::process::Command;

use cp_fxc::migrate::{Env, Lfo, env_shape, lfo_shape};
use cp_shape::{Clock, Edge, Gate, Runner, Shape};

fn eelrun() -> Option<PathBuf> {
    let p = match std::env::var_os("EELRUN") {
        Some(p) => PathBuf::from(p),
        None => std::env::temp_dir().join("cp_eel_real").join("eelrun.exe"),
    };
    p.is_file().then_some(p)
}

macro_rules! need_eelrun {
    () => {
        match eelrun() {
            Some(e) => e,
            None => {
                eprintln!("eelrun introuvable (tools/eel_real/build.cmd) : test saute");
                return;
            }
        }
    };
}

fn jsfx(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("cp_module")
        .join("src")
        .join("fxc_jsfx")
        .join(name)
}

/// Joue un scenario dans eelrun ; rend les traces (frame, valeurs).
fn run(eel: &Path, file: &str, name: &str, lines: &[String]) -> Vec<(u32, Vec<f64>)> {
    let safe: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    let dir = std::env::temp_dir().join(format!("cp_fxc_mig_{safe}_{}", std::process::id()));
    if !dir.is_dir() {
        std::fs::create_dir(&dir).unwrap();
    }
    let scen = dir.join("scenario.txt");
    std::fs::write(&scen, lines.join("\n") + "\n").unwrap();
    let out = Command::new(eel)
        .arg(jsfx(file))
        .arg(&scen)
        .current_dir(&dir)
        .output()
        .expect("eelrun");
    let _ = std::fs::remove_file(&scen);
    let _ = std::fs::remove_dir(&dir);
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(
        out.status.success() && !text.contains("ERREUR"),
        "eelrun : {text}"
    );
    let mut v = Vec::new();
    for l in text.lines() {
        if let Some(rest) = l.strip_prefix("trace ") {
            let mut it = rest.split_whitespace();
            let f = it.next().unwrap().parse::<u32>().unwrap();
            v.push((f, it.map(|x| x.parse::<f64>().unwrap()).collect()));
        }
    }
    assert!(!v.is_empty(), "eelrun n'ecrit pas de trace");
    v
}

// ---------------------------------------------------------------------------
// Les LFO de la banque
// ---------------------------------------------------------------------------

/// Les curseurs (numerotes depuis 1) du slot 1 de `CP_Mod LFO`.
const ON: usize = 1;
const SHAPE: usize = 2;
const RATE: usize = 3;
const SYNC: usize = 4;
const PHASE: usize = 5;
const OUT: usize = 41;
const SLEW: usize = 57;
const CURVE: usize = 58;
const MODE: usize = 59;
const UNI: usize = 89;
const STEPS: usize = 105;
const LEN: usize = 137;

struct LfoCase {
    name: &'static str,
    lfo: Lfo,
    playing: bool,
    tempo: f64,
    tsig: (u32, u32),
    block: u32,
    blocks: u32,
    /// L'ecart permis.
    tol: f64,
}

fn lfo_lines(c: &LfoCase) -> Vec<String> {
    let l = &c.lfo;
    let mut v = vec![
        "srate 48000".to_string(),
        format!("block {}", c.block),
        format!("tempo {}", c.tempo),
        format!("tsig {} {}", c.tsig.0, c.tsig.1),
        format!("play {}", if c.playing { 1 } else { 0 }),
        "beat 0".into(),
        format!("set {ON} 1"),
        format!("set {SHAPE} {}", l.shape),
        format!("set {RATE} {}", l.hz),
        format!("set {SYNC} {}", l.sync),
        format!("set {PHASE} {}", l.phase),
        format!("set {SLEW} {}", l.slew),
        format!("set {CURVE} {}", l.curve),
        format!("set {MODE} {}", l.mode),
        format!("set {UNI} {}", if l.uni { 1 } else { 0 }),
        format!("set {LEN} {}", l.len),
    ];
    let words = cp_fxc::slots::bank::pack_steps(&l.steps);
    for (k, w) in words.iter().enumerate() {
        v.push(format!("set {} {}", STEPS + k, w));
    }
    v.push(format!("trace {OUT}"));
    v.push(format!("run {}", c.block * c.blocks));
    v
}

/// Le coureur de la forme migree, bloc par bloc : sa sortie a la fin de
/// chaque bloc.
fn lfo_runner(c: &LfoCase, s: &Shape) -> Vec<f64> {
    let mut r = Runner::new(s.clone());
    let bar = Clock::bar_of(c.tsig.0 as f64, c.tsig.1 as f64);
    let bps = c.tempo / (60.0 * 48000.0);
    (0..c.blocks)
        .map(|k| {
            let clock = Clock {
                srate: 48000.0,
                tempo: c.tempo,
                bar,
                playing: c.playing,
                beat: (k * c.block) as f64 * bps,
            };
            r.block(&clock, c.block, &[]);
            r.output()
        })
        .collect()
}

fn check_lfo(eel: &Path, c: &LfoCase) -> f64 {
    let bar = Clock::bar_of(c.tsig.0 as f64, c.tsig.1 as f64);
    let conv = lfo_shape(&c.lfo, bar);
    let old = run(eel, "CP_Mod LFO.jsfx", c.name, &lfo_lines(c));
    let new = lfo_runner(c, &conv.shape);
    // Cale et en marche : la banque d'avant lisait le debut du bloc.
    let shift = (c.lfo.sync > 0 && c.playing) as usize;
    let mut worst: f64 = 0.0;
    let mut at = 0;
    let mut moved = Vec::new();
    for k in 0..new.len() - shift {
        let o = old[k + shift].1[0];
        let d = (o - new[k]).abs();
        if d > worst {
            worst = d;
            at = k;
        }
        moved.push(o);
    }
    moved.sort_by(f64::total_cmp);
    moved.dedup();
    println!(
        "{:<26} blocs {:>4}  ecart max {:.3e} (bloc {at})  {}",
        c.name,
        new.len(),
        worst,
        conv.approx.join(" | ")
    );
    assert!(moved.len() > 1, "{} : la banque ne bouge pas", c.name);
    // Une courbe reprise au plus pres : l'ecart que la conversion a mesure
    // (et ecrit dans le journal) est le vrai.
    let tol = c.tol.max(conv.err * 1.02 + 1e-9);
    assert!(
        worst <= tol,
        "{} : ecart {worst:e} au bloc {at} (permis {tol})",
        c.name
    );
    worst
}

fn lfo(shape: u8) -> Lfo {
    Lfo {
        shape,
        ..Lfo::default()
    }
}

#[test]
fn every_old_lfo_shape_plays_the_same() {
    let eel = need_eelrun!();
    let free = |name, l: Lfo, tol| LfoCase {
        name,
        lfo: l,
        playing: false,
        tempo: 120.0,
        tsig: (4, 4),
        block: 128,
        blocks: 600,
        tol,
    };
    let synced = |name, l: Lfo, tsig, tol| LfoCase {
        name,
        lfo: l,
        playing: true,
        tempo: 133.0,
        tsig,
        block: 64,
        blocks: 1500,
        tol,
    };
    // Exacts (au calcul pres) : les formes, la phase, la largeur, les pas.
    let exact = 1e-9;
    let mut steps = lfo(7);
    steps.steps = [3, 60, 17, 44, 0, 63, 25, 9, 31, 50, 12, 38, 6, 57, 20, 41];
    let cases = vec![
        free(
            "sine free",
            Lfo {
                hz: 2.3,
                phase: 0.1,
                ..lfo(0)
            },
            exact,
        ),
        free(
            "triangle free",
            Lfo {
                hz: 1.7,
                phase: 0.3,
                ..lfo(1)
            },
            exact,
        ),
        free("saw up free", Lfo { hz: 3.1, ..lfo(2) }, exact),
        free(
            "saw down free",
            Lfo {
                hz: 0.9,
                phase: 0.6,
                ..lfo(3)
            },
            exact,
        ),
        free(
            "square width",
            Lfo {
                hz: 2.03,
                curve: 0.4,
                ..lfo(4)
            },
            exact,
        ),
        free(
            "steps 16",
            Lfo {
                hz: 0.7,
                ..steps.clone()
            },
            exact,
        ),
        free(
            "steps 8",
            Lfo {
                hz: 0.7,
                len: 8,
                ..steps.clone()
            },
            exact,
        ),
        free(
            "steps 5",
            Lfo {
                hz: 0.4,
                len: 5,
                phase: 0.2,
                ..steps.clone()
            },
            exact,
        ),
        free(
            "steps curved",
            Lfo {
                hz: 0.7,
                curve: -0.5,
                ..steps.clone()
            },
            exact,
        ),
        free(
            "unipolar sine",
            Lfo {
                hz: 1.3,
                uni: true,
                ..lfo(0)
            },
            exact,
        ),
        synced("sine 1/4", Lfo { sync: 3, ..lfo(0) }, (4, 4), exact),
        synced(
            "triangle 1 bar",
            Lfo {
                sync: 5,
                phase: 0.25,
                ..lfo(1)
            },
            (4, 4),
            exact,
        ),
        synced("saw 1/16", Lfo { sync: 1, ..lfo(2) }, (4, 4), exact),
        synced(
            "square 1/8 width",
            Lfo {
                sync: 2,
                curve: -0.6,
                ..lfo(4)
            },
            (4, 4),
            exact,
        ),
        synced(
            "steps 1/2",
            Lfo {
                sync: 4,
                ..steps.clone()
            },
            (4, 4),
            exact,
        ),
        // « 1 bar » d'avant (4 noires) en 3/4 : « 2 bars T », exact.
        synced(
            "sine 1 bar in 3/4",
            Lfo { sync: 5, ..lfo(0) },
            (3, 4),
            exact,
        ),
        // Les courbes sur des lignes : au plus pres (1e-3 au pire).
        free(
            "sine curved",
            Lfo {
                hz: 1.1,
                curve: 0.5,
                ..lfo(0)
            },
            2e-3,
        ),
        free(
            "triangle curved",
            Lfo {
                hz: 1.1,
                curve: -0.7,
                ..lfo(1)
            },
            2e-3,
        ),
        free(
            "saw up curved",
            Lfo {
                hz: 1.1,
                curve: 0.3,
                ..lfo(2)
            },
            2e-3,
        ),
        // Le lissage d'avant (par bloc) contre celui de la forme (par 32
        // echantillons) : proches.
        free(
            "sine slew",
            Lfo {
                hz: 2.0,
                slew: 0.05,
                ..lfo(0)
            },
            2e-2,
        ),
    ];
    for c in &cases {
        check_lfo(&eel, c);
    }
}

#[test]
fn random_lfos_hold_a_value_per_cycle_like_before() {
    let eel = need_eelrun!();
    // Le hasard d'avant (un sinus hache) et celui des formes (des entiers
    // exacts) tirent des nombres differents : la meme loi (une valeur par
    // cycle, uniforme), changee aux memes blocs.
    for shape in [5u8, 6] {
        let c = LfoCase {
            name: if shape == 5 { "random" } else { "s&h" },
            lfo: Lfo {
                hz: 17.3,
                seed: 77,
                ..lfo(shape)
            },
            playing: false,
            tempo: 120.0,
            tsig: (4, 4),
            block: 160,
            blocks: 1200,
            tol: 0.0,
        };
        let conv = lfo_shape(&c.lfo, 4.0);
        let old = run(&eel, "CP_Mod LFO.jsfx", c.name, &lfo_lines(&c));
        let new = lfo_runner(&c, &conv.shape);
        let changes = |v: &[f64]| -> Vec<usize> {
            (1..v.len())
                .filter(|&k| (v[k] - v[k - 1]).abs() > 1e-12)
                .collect()
        };
        let o: Vec<f64> = old.iter().map(|x| x.1[0]).collect();
        let (co, cn) = (changes(&o), changes(&new));
        // A une egalite de hasard pres (deux tirages egaux de suite).
        let same = co.iter().filter(|k| cn.contains(k)).count();
        println!(
            "{:<26} changements avant {} / forme {} / communs {same}",
            c.name,
            co.len(),
            cn.len()
        );
        assert!(co.len() > 50 && same + 2 >= co.len().max(cn.len()));
        let mean = new.iter().sum::<f64>() / new.len() as f64;
        assert!(new.iter().all(|v| (0.0..=1.0).contains(v)) && (mean - 0.5).abs() < 0.1);
    }
}

// ---------------------------------------------------------------------------
// Les enveloppes ENV 1-4
// ---------------------------------------------------------------------------

struct EnvCase {
    name: &'static str,
    env: Env,
    /// L'enveloppe du JSFX (0..3).
    n: usize,
    tempo: f64,
    block: u32,
    frames: u32,
    /// (frame, message) : notes, pedale.
    midi: Vec<(u32, [u8; 3])>,
}

fn env_lines(c: &EnvCase) -> Vec<String> {
    let e = &c.env;
    // Les curseurs de l'enveloppe n : 14 + 8 n (depuis 1).
    let b = 14 + 8 * c.n;
    let mut v = vec![
        "srate 48000".to_string(),
        format!("block {}", c.block),
        format!("tempo {}", c.tempo),
        "tsig 4 4".into(),
        "play 0".into(),
        format!("set {} {}", b, e.dly),
        format!("set {} {}", b + 1, e.atk),
        format!("set {} {}", b + 2, e.hld),
        format!("set {} {}", b + 3, e.dec),
        format!("set {} {}", b + 4, e.sus),
        format!("set {} {}", b + 5, e.rel),
        format!("set {} {}", b + 6, e.sync),
        format!("trace {}", b + 7),
    ];
    for (t, m) in &c.midi {
        v.push(format!("raw {t} {} {} {}", m[0], m[1], m[2]));
    }
    v.push(format!("run {}", c.frames));
    v
}

fn check_env(eel: &Path, c: &EnvCase) -> f64 {
    let conv = env_shape(&c.env, 4.0, c.tempo);
    let old = run(eel, "FX Constellation - Notes.jsfx", c.name, &env_lines(c));
    let mut r = Runner::new(conv.shape.clone());
    let mut gate = Gate::default();
    let clock = Clock::stopped(48000.0, c.tempo);
    let mut worst: f64 = 0.0;
    let mut at = 0;
    let mut frame = 0u32;
    for (k, (end, row)) in old.iter().enumerate() {
        let n = end - frame;
        let edges: Vec<(u32, Edge)> = c
            .midi
            .iter()
            .filter(|(t, _)| *t >= frame && *t < *end)
            .filter_map(|(t, m)| gate.midi(m[0], m[1], m[2]).map(|e| (t - frame, e)))
            .collect();
        r.block(&clock, n, &edges);
        frame = *end;
        let d = (row[0] - r.output()).abs();
        if d > worst {
            worst = d;
            at = k;
        }
    }
    // L'ecart permis : un echantillon de la pente la plus raide (ENV compte
    // ses etapes en echantillons entiers, la forme en continu), et la loi
    // exponentielle a 1e-5 pres.
    let (t, _) = cp_fxc::migrate::env_times(&c.env, 4.0);
    let secs = |b: f64| {
        if c.env.sync > 0 {
            b * 60.0 / c.tempo
        } else {
            b
        }
    };
    let steep = [t[1], t[3] / 4.0, t[4] / 4.0]
        .iter()
        .map(|&s| 1.0 / (secs(s) * 48000.0))
        .fold(0.0, f64::max);
    let tol = 1.5 * steep + 2e-5;
    println!(
        "{:<26} blocs {:>4}  ecart max {:.3e} (bloc {at}, permis {:.1e})  {}",
        c.name,
        old.len(),
        worst,
        tol,
        conv.approx.join(" | ")
    );
    assert!(
        worst <= tol,
        "{} : ecart {worst:e} au bloc {at} (permis {tol:e})",
        c.name
    );
    worst
}

fn on(t: u32, k: u8) -> (u32, [u8; 3]) {
    (t, [0x90, k, 100])
}

fn off(t: u32, k: u8) -> (u32, [u8; 3]) {
    (t, [0x80, k, 0])
}

#[test]
fn every_old_envelope_plays_the_same() {
    let eel = need_eelrun!();
    // Des notes qui frappent dans chaque etape : le retard, l'attaque, le
    // maintien (au sommet), la chute, le palier, le relacher.
    let busy = vec![
        on(1000, 60),
        on(3000, 61),
        on(9000, 62),
        on(16000, 63),
        off(30000, 60),
        off(30000, 61),
        off(30000, 62),
        off(30000, 63),
        on(36000, 64),
        off(40000, 64),
        on(41000, 65),
        on(42000, 66),
        off(60000, 65),
        off(70000, 66),
        on(90000, 67),
        (91000, [0xB0, 64, 127]),
        off(92000, 67),
        (110_000, [0xB0, 64, 0]),
        on(150_000, 68),
        off(150_100, 68),
    ];
    let env = |dly, atk, hld, dec, sus, rel, sync| Env {
        dly,
        atk,
        hld,
        dec,
        sus,
        rel,
        sync,
    };
    let cases = vec![
        EnvCase {
            name: "adsr",
            env: env(0.0, 0.05, 0.0, 0.2, 0.6, 0.3, 0),
            n: 0,
            tempo: 120.0,
            block: 128,
            frames: 200_000,
            midi: busy.clone(),
        },
        EnvCase {
            name: "dahdsr",
            env: env(0.08, 0.04, 0.1, 0.15, 0.4, 0.25, 0),
            n: 1,
            tempo: 120.0,
            block: 100,
            frames: 200_000,
            midi: busy.clone(),
        },
        EnvCase {
            name: "sustain 0",
            env: env(0.0, 0.01, 0.0, 0.1, 0.0, 0.5, 0),
            n: 2,
            tempo: 120.0,
            block: 64,
            frames: 200_000,
            midi: busy.clone(),
        },
        EnvCase {
            name: "sustain 1",
            env: env(0.02, 0.2, 0.05, 0.3, 1.0, 0.2, 0),
            n: 3,
            tempo: 120.0,
            block: 256,
            frames: 200_000,
            midi: busy.clone(),
        },
        EnvCase {
            name: "synced 1/16",
            env: env(0.1, 0.05, 0.0, 0.3, 0.5, 0.4, 2),
            n: 1,
            tempo: 128.0,
            block: 128,
            frames: 200_000,
            midi: busy.clone(),
        },
        EnvCase {
            name: "ampli by default",
            env: Env::of_amp(&[]),
            n: 0,
            tempo: 120.0,
            block: 128,
            frames: 200_000,
            midi: busy.clone(),
        },
    ];
    for c in &cases {
        check_env(&eel, c);
    }
}
