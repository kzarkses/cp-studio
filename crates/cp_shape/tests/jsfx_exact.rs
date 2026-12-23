//! LE JSFX « FX Constellation - Shapes » CONTRE LE COUREUR RUST, joue par le
//! vrai compilateur EEL2 (celui de WDL, que REAPER embarque : `eelrun`,
//! `tools/eel_real`).
//!
//! Chaque scenario donne les points de chaque forme par le CANAL VIVANT
//! (`cp_shape::live` : la memoire partagee gmem, ecrite comme le module
//! l'ecrit ; ou, pour les tests de la boite aux lettres, par des fichiers),
//! pose les curseurs des slots, date des notes, change le transport, et
//! compare A LA FIN DE CHAQUE BLOC les 16 sorties et les 16 tetes du JSFX a
//! celles des coureurs [`Runner`] menes par le meme [`Gate`]. L'ecart permis
//! est [`TOL`] ; l'ecart mesure s'ecrit (`cargo test -p cp_shape --test
//! jsfx_exact -- --nocapture`). Chaque scenario compte aussi les fichiers
//! ouverts par section : AUCUN sur le fil audio (@block, @sample), aucun du
//! tout par le canal vivant.
//!
//! Ce que ca ne prouve pas : REAPER lui-meme (le moment ou un lien lit le
//! curseur, `beat_position` sous un tempo qui change dans le bloc).
//!
//! eelrun se construit par `tools/eel_real/build.cmd` dans
//! `%TEMP%\cp_eel_real` (ou la variable EELRUN) ; absent, ces tests le disent
//! et passent. Ils travaillent dans un dossier temporaire, jamais dans le
//! depot, et n'effacent que les fichiers qu'ils ont ecrits.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use cp_shape::jsfx::{self, Field};
use cp_shape::live::{self, Mem};
use cp_shape::{Clock, Div, Gate, Mode, Point, Preset, Runner, Seg, Shape, mailbox};

/// L'ecart permis entre le JSFX et le coureur (les memes operations, dans le
/// meme ordre ; seuls `exp`, `cos`, `acos`, `log` peuvent differer d'un
/// arrondi).
const TOL: f64 = 1e-9;

fn eelrun() -> Option<PathBuf> {
    let p = match std::env::var_os("EELRUN") {
        Some(p) => PathBuf::from(p),
        None => std::env::temp_dir().join("cp_eel_real").join("eelrun.exe"),
    };
    p.is_file().then_some(p)
}

fn jsfx_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("cp_module")
        .join("src")
        .join("fxc_jsfx")
        .join(jsfx::FILE)
}

/// Un dossier de travail ; il efface ce qu'il a ecrit, fichier par fichier.
struct Work {
    root: PathBuf,
    files: Vec<PathBuf>,
    dirs: Vec<PathBuf>,
}

impl Work {
    fn new(name: &str) -> Work {
        let root = std::env::temp_dir().join(format!("cp_shape_eel_{name}_{}", std::process::id()));
        let mut w = Work {
            root: root.clone(),
            files: Vec::new(),
            dirs: Vec::new(),
        };
        w.mkdir(&root);
        w
    }

    fn mkdir(&mut self, d: &Path) {
        if !d.is_dir() {
            std::fs::create_dir(d).unwrap();
            self.dirs.push(d.to_path_buf());
        }
    }

    /// `Data/` (avec son separateur final, comme eelrun l'attend).
    fn data(&mut self) -> PathBuf {
        let d = self.root.join("Data");
        self.mkdir(&d);
        let s = d.join("CP_Studio");
        self.mkdir(&s);
        let sh = s.join("shapes");
        self.mkdir(&sh);
        d
    }

    fn write(&mut self, p: &Path, text: &[u8]) {
        std::fs::write(p, text).unwrap();
        if !self.files.contains(&p.to_path_buf()) {
            self.files.push(p.to_path_buf());
        }
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        for f in &self.files {
            let _ = std::fs::remove_file(f);
        }
        for d in self.dirs.iter().rev() {
            let _ = std::fs::remove_dir(d);
        }
    }
}

/// Ce qui arrive dans un scenario, a un frame (absolu).
#[derive(Clone)]
enum Ev {
    /// Un message MIDI de trois octets.
    Midi([u8; 3]),
    /// Le transport : en marche (et sa position en noires), ou a l'arret.
    Play(bool, f64),
    Tempo(f64),
    /// Une forme neuve dans un slot (une boite neuve, les curseurs).
    Set(usize, Box<Shape>),
    /// Un slot eteint.
    Off(usize),
}

struct Scenario {
    name: &'static str,
    srate: f64,
    block: u32,
    tempo: f64,
    tsig: (u32, u32),
    /// Les formes allumees au depart.
    slots: Vec<(usize, Shape)>,
    /// Les evenements, par frame croissant. Le transport et les formes
    /// changent a une frontiere de bloc (comme dans REAPER) : leurs frames
    /// sont des multiples du bloc.
    evs: Vec<(u32, Ev)>,
    frames: u32,
}

fn on(t: u32, k: u8, v: u8) -> (u32, Ev) {
    (t, Ev::Midi([0x90, k, v]))
}

fn off(t: u32, k: u8) -> (u32, Ev) {
    (t, Ev::Midi([0x80, k, 0]))
}

fn cc(t: u32, c: u8, v: u8) -> (u32, Ev) {
    (t, Ev::Midi([0xB0, c, v]))
}

fn set(slot: usize, s: Shape) -> Ev {
    Ev::Set(slot, Box::new(s))
}

fn slider(slot: usize, f: Field) -> usize {
    jsfx::param(slot, f) + 1
}

/// Ce que le JSFX et le coureur ont rendu : par bloc, les sorties et les
/// tetes des 16 slots, et le masque des boites illisibles.
struct Played {
    frames: Vec<u32>,
    js: Vec<Vec<f64>>,
    rs: Vec<Vec<f64>>,
    sent: Vec<String>,
}

fn set_lines(lines: &mut Vec<String>, slot: usize, s: &Shape, n: u32) {
    for f in jsfx::SETTINGS {
        lines.push(format!("set {} {}", slider(slot, f), jsfx::value(s, f)));
    }
    lines.push(format!("set {} {}", slider(slot, Field::Points), n));
    lines.push(format!("set {} 1", slider(slot, Field::On)));
}

/// Comment les points arrivent au JSFX.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Via {
    /// Le canal vivant (gmem), comme le module l'ecrit.
    Live,
    /// La boite aux lettres (des fichiers, relus par @slider).
    Mailbox,
}

/// La cle de la premiere instance d'un eelrun neuf (le compteur gmem[2]
/// commence a 0) et la region que le « module » lui donne.
const KEY: f64 = 1.0;
const REGION: usize = 5;

/// Le gmem du « module » : ses cases, et chaque ecriture faite (devenues
/// des lignes `gmem` du scenario).
#[derive(Default)]
struct Rec {
    mem: RefCell<BTreeMap<usize, f64>>,
    log: RefCell<Vec<(usize, f64)>>,
}

impl Mem for Rec {
    fn read(&self, i: usize) -> f64 {
        self.mem.borrow().get(&i).copied().unwrap_or(0.0)
    }
    fn write(&self, i: usize, v: f64) {
        self.mem.borrow_mut().insert(i, v);
        self.log.borrow_mut().push((i, v));
    }
}

impl Rec {
    /// Les ecritures depuis la derniere fois, en lignes `gmem` (les cases
    /// qui se suivent sur une ligne, dans l'ordre ou elles ont ete faites).
    fn lines(&self, out: &mut Vec<String>) {
        let mut cur: Option<(usize, String, usize)> = None;
        for (i, v) in self.log.borrow_mut().drain(..) {
            match cur.as_mut() {
                Some((_, line, next)) if *next == i => {
                    line.push_str(&format!(" {v}"));
                    *next += 1;
                }
                _ => {
                    if let Some((_, l, _)) = cur.take() {
                        out.push(l);
                    }
                    cur = Some((i, format!("gmem {i} {v}"), i + 1));
                }
            }
        }
        if let Some((_, l, _)) = cur {
            out.push(l);
        }
    }
}

/// Une forme dans un slot comme le module l'ecrit : ses reglages, ses
/// points par le canal vivant (ou la boite aux lettres `n`), son
/// interrupteur.
fn put_lines(lines: &mut Vec<String>, via: Via, rec: &Rec, slot: usize, s: &Shape, n: u32) {
    match via {
        Via::Mailbox => set_lines(lines, slot, s, n),
        Via::Live => {
            for f in jsfx::SETTINGS {
                lines.push(format!("set {} {}", slider(slot, f), jsfx::value(s, f)));
            }
            live::put(rec, REGION, slot, KEY, s);
            rec.lines(lines);
            lines.push(format!("set {} 1", slider(slot, Field::On)));
        }
    }
}

/// Les fichiers ouverts par section (la ligne `opens` d'eelrun) : init,
/// slider, block, sample, serialize.
fn opens(text: &str) -> [u64; 5] {
    let l = text
        .lines()
        .find_map(|l| l.strip_prefix("opens "))
        .expect("eelrun sans `opens` : reconstruire tools/eel_real/build.cmd");
    let v: Vec<u64> = l
        .split_whitespace()
        .skip(1)
        .step_by(2)
        .map(|x| x.parse().unwrap())
        .collect();
    [v[0], v[1], v[2], v[3], v[4]]
}

/// Joue le scenario dans le JSFX (eelrun) et dans les coureurs, les points
/// par le canal vivant.
fn play(eel: &Path, sc: &Scenario, extra_before: &[String], extra_after: &[String]) -> Played {
    play_via(eel, sc, Via::Live, extra_before, extra_after)
}

fn play_via(
    eel: &Path,
    sc: &Scenario,
    via: Via,
    extra_before: &[String],
    extra_after: &[String],
) -> Played {
    let rec = Rec::default();
    let mut w = Work::new(sc.name);
    let data = w.data();
    let mut box_n = 0u32;
    let mut new_box = |w: &mut Work, s: &Shape| {
        box_n = mailbox::next(box_n);
        let p = data
            .join("CP_Studio")
            .join("shapes")
            .join(format!("shape_{box_n}.txt"));
        w.write(&p, mailbox::text(s).as_bytes());
        box_n
    };
    let mut lines = vec![
        format!("srate {}", sc.srate),
        format!("block {}", sc.block),
        format!("data {}{}", data.display(), std::path::MAIN_SEPARATOR),
        format!("tempo {}", sc.tempo),
        format!("tsig {} {}", sc.tsig.0, sc.tsig.1),
        "play 0".into(),
    ];
    lines.extend(extra_before.iter().cloned());
    if via == Via::Live {
        // La region que le module donne a l'instance (son curseur).
        lines.push(format!("set {} {REGION}", jsfx::REGION + 1));
    }
    for (slot, s) in &sc.slots {
        let n = if via == Via::Mailbox {
            new_box(&mut w, s)
        } else {
            0
        };
        put_lines(&mut lines, via, &rec, *slot, s, n);
    }
    let mut tr = String::from("trace");
    for s in 0..jsfx::SLOTS {
        tr.push_str(&format!(
            " {} {}",
            slider(s, Field::Out),
            slider(s, Field::Phase)
        ));
    }
    tr.push_str(&format!(" {}", jsfx::ERRORS + 1));
    lines.push(tr);
    // Le MIDI part en file des le debut (eelrun le livre a son frame).
    for (t, e) in &sc.evs {
        if let Ev::Midi(m) = e {
            lines.push(format!("raw {t} {} {} {}", m[0], m[1], m[2]));
        }
    }
    // Le reste coupe la course en morceaux de `run`.
    let mut at = 0u32;
    let mut cuts: Vec<u32> = sc
        .evs
        .iter()
        .filter(|(_, e)| !matches!(e, Ev::Midi(_)))
        .map(|(t, _)| *t)
        .collect();
    cuts.push(sc.frames);
    cuts.sort_unstable();
    cuts.dedup();
    for cut in cuts {
        if cut > at {
            lines.push(format!("run {}", cut - at));
            at = cut;
        }
        for (t, e) in &sc.evs {
            if *t != cut {
                continue;
            }
            match e {
                Ev::Play(p, b) => {
                    lines.push(format!("play {}", if *p { 1 } else { 0 }));
                    if *p {
                        lines.push(format!("beat {b}"));
                    }
                }
                Ev::Tempo(bpm) => lines.push(format!("tempo {bpm}")),
                Ev::Set(slot, s) => {
                    let n = if via == Via::Mailbox {
                        new_box(&mut w, s)
                    } else {
                        0
                    };
                    put_lines(&mut lines, via, &rec, *slot, s, n);
                }
                Ev::Off(slot) => lines.push(format!("set {} 0", slider(*slot, Field::On))),
                Ev::Midi(_) => {}
            }
        }
    }
    lines.push("sent".into());
    lines.extend(extra_after.iter().cloned());
    lines.push(format!("print {}", jsfx::KEY + 1));
    lines.push("opens".into());
    let scen = w.root.join("scenario.txt");
    w.write(&scen, (lines.join("\n") + "\n").as_bytes());
    let out = Command::new(eel)
        .arg(jsfx_path())
        .arg(&scen)
        .current_dir(&w.root)
        .output()
        .expect("eelrun");
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(
        out.status.success() && !text.contains("ERREUR"),
        "eelrun : {text}"
    );
    let mut frames = Vec::new();
    let mut js = Vec::new();
    let mut sent = Vec::new();
    for l in text.lines() {
        if let Some(rest) = l.strip_prefix("trace ") {
            let mut it = rest.split_whitespace();
            frames.push(it.next().unwrap().parse::<u32>().unwrap());
            js.push(it.map(|v| v.parse::<f64>().unwrap()).collect::<Vec<f64>>());
        } else if l.starts_with("sent ") {
            sent.push(l.to_string());
        }
    }
    assert!(
        !frames.is_empty(),
        "eelrun n'ecrit pas de trace : reconstruire tools/eel_real/build.cmd"
    );
    // AUCUN fichier sur le fil audio (@block, @sample) ; aucun du tout par le
    // canal vivant.
    let o = opens(&text);
    assert_eq!(
        (o[2], o[3]),
        (0, 0),
        "{} : un fichier ouvert sur le fil audio",
        sc.name
    );
    if via == Via::Live {
        assert_eq!(o, [0; 5], "{} : un fichier ouvert", sc.name);
        // La cle que le scenario a supposee est celle de l'instance.
        assert!(
            text.contains(&format!("slider {} = {KEY:.6}", jsfx::KEY + 1)),
            "{} : la cle de l'instance",
            sc.name
        );
    }
    let rs = simulate(sc, &frames);
    drop(w);
    Played {
        frames,
        js,
        rs,
        sent,
    }
}

/// Les coureurs Rust sur le meme scenario, les memes blocs. Comme le JSFX :
/// 16 coureurs des le depart (le sinus par defaut), un slot eteint laisse
/// passer le temps sur la grille, un slot rallume repart sans lissage.
fn simulate(sc: &Scenario, ends: &[u32]) -> Vec<Vec<f64>> {
    let mut run: Vec<Runner> = (0..jsfx::SLOTS)
        .map(|_| Runner::new(Shape::default()))
        .collect();
    let mut lit = [false; jsfx::SLOTS];
    let mut pol: Vec<f64> = vec![0.5; jsfx::SLOTS];
    for (slot, s) in &sc.slots {
        run[*slot] = Runner::new(s.clone());
        lit[*slot] = true;
        pol[*slot] = s.neutral();
    }
    // Le MIDI dans l'ordre du temps (eelrun le range ainsi).
    let mut midi: Vec<(u32, [u8; 3])> = sc
        .evs
        .iter()
        .filter_map(|(t, e)| match e {
            Ev::Midi(m) => Some((*t, *m)),
            _ => None,
        })
        .collect();
    midi.sort_by_key(|(t, _)| *t);
    let mut gate = Gate::default();
    let (mut tempo, mut playing) = (sc.tempo, false);
    let (mut beat_base, mut beat_frame) = (0.0f64, 0u32);
    let bar = Clock::bar_of(sc.tsig.0 as f64, sc.tsig.1 as f64);
    let mut out = Vec::new();
    let mut frame = 0u32;
    for &end in ends {
        // Ce qui change a cette frontiere (comme eelrun : avant le bloc).
        for (t, e) in &sc.evs {
            if *t != frame {
                continue;
            }
            match e {
                Ev::Play(p, b) => {
                    playing = *p;
                    if *p {
                        beat_base = *b;
                        beat_frame = frame;
                    }
                }
                Ev::Tempo(bpm) => {
                    beat_base += (frame - beat_frame) as f64 * tempo / (60.0 * sc.srate);
                    beat_frame = frame;
                    tempo = *bpm;
                }
                Ev::Set(slot, s) => {
                    run[*slot].set_shape((**s).clone());
                    if !lit[*slot] {
                        run[*slot].wake();
                        lit[*slot] = true;
                    }
                    pol[*slot] = s.neutral();
                }
                Ev::Off(slot) => lit[*slot] = false,
                Ev::Midi(_) => {}
            }
        }
        let n = end - frame;
        let clock = Clock {
            srate: sc.srate,
            tempo,
            bar,
            playing,
            beat: beat_base + (frame - beat_frame) as f64 * tempo / (60.0 * sc.srate),
        };
        let mut edges = Vec::new();
        for (t, m) in &midi {
            if *t >= frame && *t < end {
                if let Some(edge) = gate.midi(m[0], m[1], m[2]) {
                    edges.push((*t - frame, edge));
                }
            }
        }
        let mut row = Vec::new();
        for (s, r) in run.iter_mut().enumerate() {
            if lit[s] {
                r.block(&clock, n, &edges);
                row.push(r.output());
                row.push(r.phase());
            } else {
                r.idle(n);
                row.push(pol[s]);
                row.push(0.0);
            }
        }
        out.push(row);
        frame = end;
    }
    out
}

/// L'ecart le plus grand entre le JSFX et le coureur (sorties et tetes).
fn worst(p: &Played) -> (f64, u32, usize) {
    assert_eq!(p.js.len(), p.rs.len());
    let mut w = (0.0, 0, 0);
    for (b, (j, r)) in p.js.iter().zip(&p.rs).enumerate() {
        for k in 0..2 * jsfx::SLOTS {
            let d = (j[k] - r[k]).abs();
            if d > w.0 || d.is_nan() {
                w = (d, p.frames[b], k);
            }
        }
    }
    w
}

fn check(eel: &Path, sc: &Scenario) -> Played {
    check_via(eel, sc, Via::Live)
}

fn check_via(eel: &Path, sc: &Scenario, via: Via) -> Played {
    let p = play_via(eel, sc, via, &[], &[]);
    let (d, frame, k) = worst(&p);
    println!(
        "{:<22} blocs {:>5}  ecart max {:.3e} (slot {}, {}, frame {})",
        sc.name,
        p.frames.len(),
        d,
        k / 2 + 1,
        if k % 2 == 0 { "sortie" } else { "tete" },
        frame
    );
    assert!(
        d <= TOL,
        "{} : ecart {d:e} au frame {frame}, slot {} {}",
        sc.name,
        k / 2 + 1,
        if k % 2 == 0 { "sortie" } else { "tete" }
    );
    // Les boites se sont toutes lues.
    assert!(
        p.js.iter().all(|row| row[2 * jsfx::SLOTS] == 0.0),
        "{} : une boite illisible",
        sc.name
    );
    // Et chaque forme a bouge (un ecart nul sur des sorties figees ne
    // prouverait rien).
    for (slot, _) in &sc.slots {
        let mut v: Vec<f64> = p.js.iter().map(|row| row[2 * slot]).collect();
        v.sort_by(f64::total_cmp);
        v.dedup();
        // (Square, Trance gate : deux valeurs.)
        assert!(
            v.len() > 1,
            "{} : le slot {} ne bouge pas",
            sc.name,
            slot + 1
        );
    }
    p
}

fn with<F: FnOnce(&mut Shape)>(mut s: Shape, f: F) -> Shape {
    f(&mut s);
    s.validate();
    s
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

#[test]
fn every_preset_plays_the_same() {
    let eel = need_eelrun!();
    // Les douze presets, chacun dans un slot, des graines differentes ; le
    // transport part au deuxieme bloc ; des notes pour les enveloppes.
    let slots: Vec<(usize, Shape)> = Preset::ALL
        .iter()
        .enumerate()
        .map(|(i, p)| (i, with(p.shape(), |s| s.seed = 100 + i as u32)))
        .collect();
    let sc = Scenario {
        name: "presets",
        srate: 48000.0,
        block: 512,
        tempo: 128.0,
        tsig: (4, 4),
        slots,
        evs: vec![
            (512, Ev::Play(true, 0.0)),
            on(3000, 60, 100),
            off(20000, 60),
            on(30011, 62, 90),
            on(30500, 64, 90),
            off(52000, 62),
            off(70000, 64),
            on(100_000, 67, 120),
            off(101_000, 67),
            on(140_000, 69, 60),
        ],
        frames: 192_000,
    };
    check(&eel, &sc);
}

#[test]
fn free_loops_and_triggers_play_the_same() {
    let eel = need_eelrun!();
    let free = |p: Preset, hz: f64| {
        with(p.shape(), |s| {
            s.sync = None;
            s.hz = hz;
        })
    };
    let slots = vec![
        (0, free(Preset::Sine, 0.37)),
        (1, with(free(Preset::Triangle, 3.3), |s| s.phase = 0.3)),
        (2, with(free(Preset::Saw, 17.0), |s| s.smooth = 12.5)),
        (
            3,
            with(free(Preset::Square, 2.0), |s| {
                s.smooth = 3.0;
                s.amount = 0.6;
            }),
        ),
        (
            4,
            with(free(Preset::Ramp, 1.5), |s| {
                s.mode = Mode::Trigger;
                s.bipolar = false;
                s.amount = 0.8;
            }),
        ),
        (
            5,
            with(Preset::TranceGate.shape(), |s| {
                s.mode = Mode::Trigger;
                s.sync = Div::from_name("1/2 D");
                s.smooth = 1.0;
            }),
        ),
        (6, with(free(Preset::Sine, 49.0), |s| s.phase = 0.75)),
        (
            7,
            with(free(Preset::ShSteps, 0.9), |s| {
                s.mode = Mode::Trigger;
                s.phase = 0.6;
                s.seed = 7;
            }),
        ),
        (15, free(Preset::Ramp, 0.01)),
    ];
    let sc = Scenario {
        name: "loops_triggers",
        srate: 44100.0,
        block: 100,
        tempo: 97.5,
        tsig: (4, 4),
        slots,
        evs: vec![
            on(777, 40, 100),
            off(800, 40),
            (10_000, Ev::Play(true, 3.25)),
            on(23_456, 41, 100),
            on(23_457, 42, 100),
            (40_000, Ev::Play(false, 0.0)),
            on(41_003, 43, 1),
            (50_000, Ev::Play(true, 0.0)),
            on(66_666, 44, 100),
        ],
        frames: 88_200,
    };
    check(&eel, &sc);
}

/// Les vitesses audio : 200 Hz et 1 kHz (un bloc de 1024 a 48 kHz contient
/// 21 cycles a 1 kHz), libres, relancees par des notes, lissees, au hasard
/// a chaque cycle (le numero du cycle depasse vite le million) ; et des
/// blocs de toutes tailles. Le JSFX rend le coureur.
#[test]
fn audio_rates_play_the_same() {
    let eel = need_eelrun!();
    let free = |p: Preset, hz: f64| {
        with(p.shape(), |s| {
            s.sync = None;
            s.hz = hz;
        })
    };
    let slots = vec![
        (0, free(Preset::Sine, 200.0)),
        (1, free(Preset::Sine, 1000.0)),
        (2, with(free(Preset::Saw, 1000.0), |s| s.phase = 0.4)),
        (3, with(free(Preset::Triangle, 200.0), |s| s.smooth = 0.5)),
        (
            4,
            with(free(Preset::ShSteps, 1000.0), |s| {
                s.random = 0.8;
                s.seed = 4242;
            }),
        ),
        (
            5,
            with(free(Preset::RandomSmooth, 200.0), |s| {
                s.seed = 99;
                s.amount = 0.7;
            }),
        ),
        (
            6,
            with(free(Preset::Square, 777.7), |s| {
                s.mode = Mode::Trigger;
            }),
        ),
        (7, with(free(Preset::TranceGate, 997.0), |s| s.smooth = 2.0)),
    ];
    for (block, name) in [(1024, "audio_rates"), (37, "audio_rates_odd")] {
        let sc = Scenario {
            name,
            srate: 48000.0,
            block,
            tempo: 120.0,
            tsig: (4, 4),
            slots: slots.clone(),
            evs: vec![
                on(5_001, 50, 100),
                off(5_300, 50),
                (block * 40, Ev::Play(true, 0.0)),
                on(70_123, 51, 100),
                on(70_124, 52, 100),
                (block * (90_000 / block), Ev::Play(false, 0.0)),
            ],
            frames: 96_000,
        };
        check(&eel, &sc);
    }
}

#[test]
fn envelopes_play_the_same() {
    let eel = need_eelrun!();
    let adsr = Preset::Adsr.shape();
    let slots = vec![
        (0, with(adsr.clone(), |s| s.ms = 400.0)),
        (
            1,
            with(adsr.clone(), |s| {
                s.sync = Div::from_name("1 bar T");
                s.smooth = 4.0;
            }),
        ),
        (2, with(Preset::Pluck.shape(), |s| s.ms = 150.0)),
        (
            3,
            with(Preset::Swell.shape(), |s| s.sync = Div::from_name("1/4 D")),
        ),
        (
            4,
            with(Preset::Ad.shape(), |s| {
                s.ms = 60.0;
                s.random = 0.4;
                s.seed = 3;
            }),
        ),
        (
            5,
            with(adsr.clone(), |s| {
                s.random = 0.3;
                s.seed = 11;
                s.ms = 250.0;
            }),
        ),
        // Un premier segment en arc de sinus : le depart d'une note neuve
        // passe par acos.
        (
            6,
            with(adsr.clone(), |s| {
                s.set_seg(0, Seg::Sine(0.4));
                s.ms = 300.0;
            }),
        ),
        // Le point SUSTAIN au debut, et au bout.
        (
            7,
            with(adsr.clone(), |s| {
                s.sus = 0;
                s.ms = 200.0;
            }),
        ),
        (
            8,
            with(adsr.clone(), |s| {
                s.sus = 3;
                s.ms = 200.0;
            }),
        ),
        // Une fin plate : le relacher decale au lieu de mettre a l'echelle.
        (
            9,
            with(
                Shape::from_points(&[
                    Point::curve(0.0, 0.0, 2.0),
                    Point::line(0.3, 0.8),
                    Point::line(0.6, 0.5),
                    Point::curve(0.8, 0.9, -3.0),
                    Point::line(1.0, 0.5),
                ]),
                |s| {
                    s.mode = Mode::Sustain;
                    s.sus = 2;
                    s.ms = 500.0;
                    s.bipolar = false;
                },
            ),
        ),
        (
            10,
            with(Preset::Pluck.shape(), |s| {
                s.mode = Mode::Sustain;
                s.sus = 1;
                s.ms = 90.0;
            }),
        ),
    ];
    let sc = Scenario {
        name: "envelopes",
        srate: 48000.0,
        block: 128,
        tempo: 140.0,
        tsig: (3, 4),
        slots,
        evs: vec![
            on(1000, 60, 100),
            off(1500, 60),
            on(4000, 60, 100),
            on(9000, 61, 100),
            off(15000, 60),
            off(26000, 61),
            on(30000, 62, 100),
            cc(31000, 64, 127),
            off(32000, 62),
            on(33000, 62, 50),
            off(34000, 62),
            cc(45000, 64, 0),
            on(50000, 63, 100),
            on(50001, 64, 0),
            on(52000, 65, 100),
            cc(53000, 123, 0),
            on(60000, 66, 100),
            cc(61000, 120, 0),
            on(70000, 67, 100),
            on(70100, 67, 100),
            off(71000, 67),
            (76_800, Ev::Play(true, 0.0)),
            on(80000, 68, 100),
            off(90000, 68),
            on(91000, 69, 100),
            cc(92000, 121, 0),
            off(93000, 69),
        ],
        frames: 144_000,
    };
    check(&eel, &sc);
}

/// Une enveloppe a retard (ENV d'avant, migree) : une marche au debut, une
/// attaque, un maintien, une chute et un relacher exponentiels.
fn delayed_env(ms: f64, sus_level: f64) -> Shape {
    let k = -(1e5f64).ln();
    let mut s = Shape::from_points(&[
        Point::step(0.0, 0.0),
        Point::line(0.1, 0.0),
        Point::line(0.25, 1.0),
        Point::curve(0.35, 1.0, k),
        Point::curve(0.65, sus_level, k),
        Point::line(1.0, 0.0),
    ]);
    s.mode = Mode::Sustain;
    s.sus = 4;
    s.ms = ms;
    s.bipolar = false;
    s.sync = None;
    s
}

#[test]
fn delays_held_and_peaks_kept_play_the_same() {
    let eel = need_eelrun!();
    let slots = vec![
        (0, delayed_env(400.0, 0.6)),
        (1, with(delayed_env(300.0, 0.3), |s| s.mode = Mode::OneShot)),
        (
            2,
            with(delayed_env(250.0, 0.5), |s| {
                s.random = 0.3;
                s.seed = 9;
            }),
        ),
        (
            3,
            with(delayed_env(500.0, 0.6), |s| s.sync = Div::from_name("1/2")),
        ),
        // Sans retard : une refrappe au sommet y reste.
        (
            4,
            with(Preset::Adsr.shape(), |s| {
                s.set_points(&[
                    Point::line(0.0, 0.0),
                    Point::line(0.2, 1.0),
                    Point::curve(0.5, 1.0, -4.0),
                    Point::curve(0.7, 0.5, -4.0),
                    Point::line(1.0, 0.0),
                ]);
                s.sus = 3;
                s.ms = 400.0;
            }),
        ),
        // Le point SUSTAIN au bout du retard : pas de retard tenu.
        (5, with(delayed_env(300.0, 0.6), |s| s.sus = 1)),
    ];
    let sc = Scenario {
        name: "delays",
        srate: 48000.0,
        block: 96,
        tempo: 120.0,
        tsig: (4, 4),
        slots,
        evs: vec![
            on(1000, 60, 100),
            // Dans l'attaque, dans le maintien (au sommet), dans la chute.
            on(5000, 61, 100),
            on(9000, 62, 100),
            on(14000, 63, 100),
            off(20000, 60),
            off(20000, 61),
            off(20000, 62),
            off(20000, 63),
            // Dans le relacher, puis un relacher pendant le retard tenu.
            on(24000, 64, 100),
            off(24500, 64),
            on(40000, 65, 100),
            on(41000, 66, 100),
            off(48000, 65),
            off(48000, 66),
            (57_600, Ev::Play(true, 0.0)),
            on(60000, 67, 100),
            on(62000, 67, 90),
            off(70000, 67),
        ],
        frames: 96_000,
    };
    check(&eel, &sc);
}

#[test]
fn random_and_play_restarts_play_the_same() {
    let eel = need_eelrun!();
    let slots = vec![
        (
            0,
            with(Preset::RandomSmooth.shape(), |s| {
                s.sync = Div::from_name("1/16");
                s.seed = 42;
            }),
        ),
        (
            1,
            with(Preset::RandomSmooth.shape(), |s| {
                s.sync = None;
                s.hz = 7.0;
                s.seed = 42;
            }),
        ),
        (
            2,
            with(Preset::ShSteps.shape(), |s| {
                s.random = 1.0;
                s.sync = Div::from_name("1/32 T");
                s.seed = 999_999;
            }),
        ),
        (
            3,
            with(Preset::ShSteps.shape(), |s| {
                s.mode = Mode::Trigger;
                s.random = 0.8;
                s.sync = None;
                s.hz = 3.0;
            }),
        ),
        (
            4,
            with(Preset::Pluck.shape(), |s| {
                s.random = 1.0;
                s.ms = 50.0;
                s.seed = 5;
            }),
        ),
        (
            5,
            with(Preset::Triangle.shape(), |s| {
                s.random = 0.5;
                s.smooth = 2.0;
                s.seed = 6;
            }),
        ),
        // Deux copies d'une meme forme : la meme valeur.
        (
            6,
            with(Preset::RandomSmooth.shape(), |s| {
                s.sync = Div::from_name("1/16");
                s.seed = 42;
            }),
        ),
    ];
    let sc = Scenario {
        name: "random",
        srate: 48000.0,
        block: 256,
        tempo: 120.0,
        tsig: (4, 4),
        slots,
        evs: vec![
            (2560, Ev::Play(true, -2.0)),
            on(5000, 60, 100),
            on(9000, 61, 100),
            (20_480, Ev::Play(false, 0.0)),
            on(22_000, 62, 100),
            (30_720, Ev::Play(true, 8.0)),
            on(31_000, 63, 100),
            (40_960, Ev::Play(true, 8.0)),
            on(41_000, 63, 100),
        ],
        frames: 64_000,
    };
    let p = check(&eel, &sc);
    // Les deux copies : bit pour bit.
    for row in &p.js {
        assert_eq!(row[0], row[12]);
    }
}

#[test]
fn tempo_signature_and_odd_blocks_play_the_same() {
    let eel = need_eelrun!();
    let slots = vec![
        (0, with(Preset::Sine.shape(), |s| s.sync = Some(Div::BAR))),
        (
            1,
            with(Preset::TranceGate.shape(), |s| {
                s.sync = Div::from_name("1/16")
            }),
        ),
        (
            2,
            with(Preset::Saw.shape(), |s| {
                s.mode = Mode::Trigger;
                s.sync = Div::from_name("1/8 T");
            }),
        ),
        (
            3,
            with(Preset::Adsr.shape(), |s| s.sync = Div::from_name("1/2")),
        ),
        (
            4,
            with(Preset::Sine.shape(), |s| {
                s.sync = Div::from_name("8 bars D")
            }),
        ),
        (
            5,
            with(Preset::Square.shape(), |s| s.sync = Div::from_name("1/64")),
        ),
    ];
    for (block, tsig) in [(37u32, (6u32, 8u32)), (1024, (7, 8)), (1, (4, 4))] {
        let frames = if block == 1 { 6_000 } else { 100_000 };
        let t = |k: u32| k * block * (frames / block / 10).max(1);
        let sc = Scenario {
            name: "tempo_tsig",
            srate: 96000.0,
            block,
            tempo: 90.0,
            tsig,
            slots: slots.clone(),
            evs: vec![
                (t(1), Ev::Play(true, 1.5)),
                on(t(1) + 5, 60, 100),
                (t(3), Ev::Tempo(174.0)),
                on(t(4) + 3, 61, 100),
                off(t(5) + 9, 60),
                off(t(5) + 10, 61),
                (t(6), Ev::Play(false, 0.0)),
                (t(7), Ev::Tempo(60.0)),
                (t(8), Ev::Play(true, 100.0)),
            ],
            frames,
        };
        check(&eel, &sc);
    }
}

#[test]
fn shapes_and_modes_changed_while_playing_play_the_same() {
    let eel = need_eelrun!();
    let adsr = with(Preset::Adsr.shape(), |s| s.ms = 300.0);
    let moved = with(adsr.clone(), |s| {
        s.move_point(2, 0.55, 0.3);
    });
    let sc = Scenario {
        name: "changes",
        srate: 48000.0,
        block: 512,
        tempo: 120.0,
        tsig: (4, 4),
        slots: vec![
            (0, adsr.clone()),
            (1, Preset::Sine.shape()),
            (
                2,
                with(Preset::Ramp.shape(), |s| {
                    s.sync = None;
                    s.hz = 2.0;
                }),
            ),
        ],
        evs: vec![
            on(1000, 60, 100),
            // Le point SUSTAIN tenu bouge : la tete le suit.
            (20_480, set(0, moved.clone())),
            (
                25_600,
                set(1, with(Preset::Sine.shape(), |s| s.mode = Mode::OneShot)),
            ),
            on(26_000, 61, 100),
            (
                30_720,
                set(
                    2,
                    with(Preset::Ramp.shape(), |s| {
                        s.sync = None;
                        s.hz = 5.0;
                    }),
                ),
            ),
            (35_840, Ev::Off(2)),
            (40_960, set(2, Preset::Pluck.shape())),
            on(41_000, 62, 100),
            (
                46_080,
                set(1, with(Preset::Sine.shape(), |s| s.mode = Mode::Loop)),
            ),
            off(50_000, 60),
            off(50_001, 61),
            off(50_002, 62),
        ],
        frames: 72_000,
    };
    check(&eel, &sc);
}

#[test]
fn the_midi_passes_untouched() {
    let eel = need_eelrun!();
    let sc = Scenario {
        name: "midi",
        srate: 48000.0,
        block: 512,
        tempo: 120.0,
        tsig: (4, 4),
        slots: vec![(0, Preset::Adsr.shape())],
        evs: vec![
            on(10, 60, 100),
            cc(700, 1, 64),
            (900, Ev::Midi([0xE3, 0, 64])),
            off(1300, 60),
            cc(1400, 64, 127),
            (1500, Ev::Midi([0xA0, 60, 30])),
        ],
        frames: 2048,
    };
    let p = check(&eel, &sc);
    let want: Vec<String> = sc
        .evs
        .iter()
        .filter_map(|(t, e)| match e {
            Ev::Midi(m) => Some(format!("sent {t} {} {} {}", m[0], m[1], m[2])),
            _ => None,
        })
        .collect();
    assert_eq!(p.sent, want);
}

#[test]
fn a_missing_mailbox_keeps_the_points_and_says_so() {
    let eel = need_eelrun!();
    // Le slot 0 pointe une boite absente : il garde le sinus par defaut, et
    // son bit se leve ; le slot 1 lit la sienne.
    let sc = Scenario {
        name: "missing",
        srate: 48000.0,
        block: 512,
        tempo: 120.0,
        tsig: (4, 4),
        slots: vec![(1, Preset::Ramp.shape())],
        evs: vec![],
        frames: 4096,
    };
    let extra = vec![
        format!("set {} 1", slider(0, Field::On)),
        format!("set {} 777", slider(0, Field::Points)),
    ];
    let p = play_via(&eel, &sc, Via::Mailbox, &extra, &[]);
    let mut r = Runner::new(Shape::default());
    let mut frame = 0;
    for (b, row) in p.js.iter().enumerate() {
        assert_eq!(row[2 * jsfx::SLOTS], 1.0, "le bit du slot 0");
        let n = p.frames[b] - frame;
        r.block(&Clock::stopped(48000.0, 120.0), n, &[]);
        frame = p.frames[b];
        assert!((row[0] - r.output()).abs() <= TOL, "le sinus par defaut");
        assert!(
            (row[2] - p.rs[b][2]).abs() <= TOL,
            "le slot 1 a lu sa boite"
        );
    }
}

#[test]
fn the_points_survive_without_their_mailbox() {
    let eel = need_eelrun!();
    // Premiere vie : les boites lues, l'etat sauve. Seconde vie : aucune
    // boite (le dossier temporaire est vide), l'etat relu : les memes formes.
    let shapes = vec![
        (0, with(Preset::Adsr.shape(), |s| s.ms = 200.0)),
        (
            3,
            with(Preset::TranceGate.shape(), |s| {
                s.phase = 0.125;
                s.sync = Div::from_name("1/4");
            }),
        ),
        (
            9,
            with(Preset::Sine.shape(), |s| {
                s.flip_h();
                s.sync = None;
                s.hz = 2.5;
            }),
        ),
        (
            15,
            with(Preset::Swell.shape(), |s| {
                s.add_point(0.2, 0.9);
            }),
        ),
    ];
    let sc = Scenario {
        name: "serialize",
        srate: 48000.0,
        block: 512,
        tempo: 120.0,
        tsig: (4, 4),
        slots: shapes.clone(),
        evs: vec![on(100, 60, 100), (2048, Ev::Play(true, 0.0))],
        frames: 8192,
    };
    let state = std::env::temp_dir().join(format!("cp_shape_eel_state_{}.bin", std::process::id()));
    let save = vec![format!("save {}", state.display())];
    check_via(&eel, &sc, Via::Mailbox);
    play_via(&eel, &sc, Via::Mailbox, &[], &save);
    // La seconde vie : les memes curseurs (les memes numeros de boite), mais
    // les boites n'existent plus. L'etat est relu avant le premier bloc.
    let mut w = Work::new("serialize2");
    let data = w.data();
    let mut lines = vec![
        "srate 48000".to_string(),
        "block 512".into(),
        format!("data {}{}", data.display(), std::path::MAIN_SEPARATOR),
        "play 0".into(),
        format!("load {}", state.display()),
    ];
    let mut n = 0;
    for (slot, s) in &shapes {
        n = mailbox::next(n);
        set_lines(&mut lines, *slot, s, n);
    }
    let mut tr = String::from("trace");
    for (slot, _) in &shapes {
        tr.push_str(&format!(" {}", slider(*slot, Field::Out)));
    }
    tr.push_str(&format!(" {}", jsfx::ERRORS + 1));
    lines.push(tr);
    lines.push("raw 100 144 60 100".into());
    lines.push("run 8192".into());
    let scen = w.root.join("scenario.txt");
    w.write(&scen, (lines.join("\n") + "\n").as_bytes());
    let out = Command::new(&eel)
        .arg(jsfx_path())
        .arg(&scen)
        .current_dir(&w.root)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    let _ = std::fs::remove_file(&state);
    let mut runners: Vec<Runner> = shapes.iter().map(|(_, s)| Runner::new(s.clone())).collect();
    let mut gate = Gate::default();
    let mut frame = 0;
    let mut blocks = 0;
    for l in text.lines().filter_map(|l| l.strip_prefix("trace ")) {
        let v: Vec<f64> = l.split_whitespace().map(|x| x.parse().unwrap()).collect();
        let end = v[0] as u32;
        let mut edges = Vec::new();
        if (frame..end).contains(&100) {
            if let Some(e) = gate.midi(0x90, 60, 100) {
                edges.push((100 - frame, e));
            }
        }
        for (k, r) in runners.iter_mut().enumerate() {
            r.block(&Clock::stopped(48000.0, 120.0), end - frame, &edges);
            assert!(
                (v[1 + k] - r.output()).abs() <= TOL,
                "slot {} au frame {end} : {} / {}",
                shapes[k].0,
                v[1 + k],
                r.output()
            );
        }
        assert_eq!(v[1 + shapes.len()], 0.0, "aucune boite relue");
        frame = end;
        blocks += 1;
    }
    assert_eq!(blocks, 16, "{text}");
}

/// Joue des lignes de scenario dans eelrun ; rend sa sortie.
fn run_lines(eel: &Path, w: &Work, lines: &[String]) -> String {
    let scen = w.root.join("scenario.txt");
    std::fs::write(&scen, (lines.join("\n") + "\n").as_bytes()).unwrap();
    let out = Command::new(eel)
        .arg(jsfx_path())
        .arg(&scen)
        .current_dir(&w.root)
        .output()
        .unwrap();
    let _ = std::fs::remove_file(&scen);
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(
        out.status.success() && !text.contains("ERREUR"),
        "eelrun : {text}"
    );
    text
}

/// Les valeurs des lignes `trace` : (frame, valeurs).
fn traces(text: &str) -> Vec<(u32, Vec<f64>)> {
    text.lines()
        .filter_map(|l| l.strip_prefix("trace "))
        .map(|l| {
            let mut it = l.split_whitespace();
            let f = it.next().unwrap().parse().unwrap();
            (f, it.map(|x| x.parse().unwrap()).collect())
        })
        .collect()
}

/// Les points survivent sans le canal vivant : premiere vie, les points par
/// gmem, l'etat sauve ; seconde vie (un autre REAPER, gmem vide, le curseur
/// de region relu tel quel), l'etat relu : les memes formes, aucun fichier.
#[test]
fn the_points_survive_without_the_live_channel() {
    let eel = need_eelrun!();
    let shapes = vec![
        (0, with(Preset::Adsr.shape(), |s| s.ms = 200.0)),
        (
            6,
            with(Preset::TranceGate.shape(), |s| {
                s.phase = 0.375;
                s.sync = Div::from_name("1/8");
            }),
        ),
        (
            15,
            with(Preset::Swell.shape(), |s| {
                s.add_point(0.3, 0.8);
            }),
        ),
    ];
    let sc = Scenario {
        name: "live_serialize",
        srate: 48000.0,
        block: 512,
        tempo: 120.0,
        tsig: (4, 4),
        slots: shapes.clone(),
        evs: vec![on(100, 60, 100), (2048, Ev::Play(true, 0.0))],
        frames: 8192,
    };
    let state = std::env::temp_dir().join(format!("cp_shape_eel_live_{}.bin", std::process::id()));
    check(&eel, &sc);
    play(&eel, &sc, &[], &[format!("save {}", state.display())]);
    let w = Work::new("live_serialize2");
    let mut lines = vec![
        "srate 48000".to_string(),
        "block 512".into(),
        "play 0".into(),
        format!("load {}", state.display()),
        format!("set {} {REGION}", jsfx::REGION + 1),
    ];
    for (slot, s) in &shapes {
        for f in jsfx::SETTINGS {
            lines.push(format!("set {} {}", slider(*slot, f), jsfx::value(s, f)));
        }
        lines.push(format!("set {} 1", slider(*slot, Field::On)));
    }
    let mut tr = String::from("trace");
    for (slot, _) in &shapes {
        tr.push_str(&format!(" {}", slider(*slot, Field::Out)));
    }
    lines.push(tr);
    lines.push("raw 100 144 60 100".into());
    lines.push("run 8192".into());
    lines.push("opens".into());
    let text = run_lines(&eel, &w, &lines);
    let _ = std::fs::remove_file(&state);
    assert_eq!(opens(&text), [0; 5]);
    let mut runners: Vec<Runner> = shapes.iter().map(|(_, s)| Runner::new(s.clone())).collect();
    let mut gate = Gate::default();
    let mut frame = 0;
    let tr = traces(&text);
    assert_eq!(tr.len(), 16);
    for (end, v) in tr {
        let mut edges = Vec::new();
        if (frame..end).contains(&100) {
            if let Some(e) = gate.midi(0x90, 60, 100) {
                edges.push((100 - frame, e));
            }
        }
        for (k, r) in runners.iter_mut().enumerate() {
            r.block(&Clock::stopped(48000.0, 120.0), end - frame, &edges);
            assert!(
                (v[k] - r.output()).abs() <= TOL,
                "slot {} au frame {end} : {} / {}",
                shapes[k].0,
                v[k],
                r.output()
            );
        }
        frame = end;
    }
}

/// LE PROTOCOLE DANS LE VRAI JSFX : une copie dechiree (la marque « en
/// cours » au-dela de la version + 1 : le module recrivait ce tampon) ne
/// s'applique pas et se reprend au bloc suivant ; un tampon destine a une
/// autre cle se laisse ; une version deja vue ne se recopie pas ; une autre
/// region repart de rien. Chaque bloc, la sortie dit quelle forme joue (une
/// rampe montante ou descendante, a l'arret, sans lissage).
#[test]
fn the_live_channel_takes_whole_versions_for_its_own_key() {
    let eel = need_eelrun!();
    let up = with(Preset::Ramp.shape(), |s| {
        s.sync = None;
        s.hz = 0.01;
        s.bipolar = false;
        s.set_points(&[Point::line(0.0, 0.0), Point::line(1.0, 1.0)]);
    });
    let flat = |y: f64| {
        with(up.clone(), |s| {
            s.set_points(&[Point::line(0.0, y), Point::line(1.0, y)]);
        })
    };
    let rec = Rec::default();
    let w = Work::new("live_protocol");
    let mut lines = vec![
        "srate 48000".to_string(),
        "block 64".into(),
        "play 0".into(),
        format!("set {} {REGION}", jsfx::REGION + 1),
    ];
    for f in jsfx::SETTINGS {
        lines.push(format!("set {} {}", slider(0, f), jsfx::value(&up, f)));
    }
    lines.push(format!("set {} 1", slider(0, Field::On)));
    // Chaque etape : plus que le raccord (20 ms), puis la sortie.
    let out_after = |lines: &mut Vec<String>| {
        lines.push("run 2048".into());
        lines.push(format!("print {}", slider(0, Field::Out)));
    };
    // 1. La version 1, pour cette cle : prise.
    live::put(&rec, REGION, 0, KEY, &flat(0.25));
    rec.lines(&mut lines);
    out_after(&mut lines);
    // 2. La version 2, pour une autre cle : laissee (0,25 reste).
    live::put(&rec, REGION, 0, KEY + 7.0, &flat(0.75));
    rec.lines(&mut lines);
    out_after(&mut lines);
    // 3. La version 3 ecrite, mais la marque dit qu'une version 5 recrit
    //    deja son tampon : dechiree, rien ne change...
    live::put(&rec, REGION, 0, KEY, &flat(0.5));
    rec.lines(&mut lines);
    let sb = live::slot_base(REGION, 0);
    lines.push(format!("gmem {} 5", sb + live::WIP));
    out_after(&mut lines);
    // ... puis la marque redevient sage : la version 3 est prise.
    lines.push(format!("gmem {} 3", sb + live::WIP));
    out_after(&mut lines);
    // 4. La meme version, son tampon change sous elle : deja vue, rien.
    let b = live::buf_base(REGION, 0, 3);
    lines.push(format!("gmem {} 0.9", b + live::B_PTS + 1));
    lines.push(format!("gmem {} 0.9", b + live::B_PTS + 5));
    out_after(&mut lines);
    // 5. Une autre region (vide) : rien ne bouge ; revenir a la premiere :
    //    sa version 3 se reprend (le tampon trafique : 0,9 au depart).
    lines.push(format!("set {} {}", jsfx::REGION + 1, REGION + 1));
    out_after(&mut lines);
    lines.push(format!("set {} {REGION}", jsfx::REGION + 1));
    out_after(&mut lines);
    lines.push("opens".into());
    let text = run_lines(&eel, &w, &lines);
    assert_eq!(opens(&text), [0; 5]);
    let v: Vec<f64> = text
        .lines()
        .filter_map(|l| {
            l.split_once(" = ")
                .filter(|(a, _)| a.starts_with("slider "))
        })
        .map(|(_, x)| x.trim().parse().unwrap())
        .collect();
    let want = [0.25, 0.25, 0.25, 0.5, 0.5, 0.5, 0.9];
    assert_eq!(v.len(), want.len(), "{text}");
    for (k, (a, b)) in v.iter().zip(want).enumerate() {
        assert!(
            (a - b).abs() < 1e-6,
            "etape {k} : {a} au lieu de {b} ({v:?})"
        );
    }
}

/// L'ETAT GARDE CE QUE LE CANAL TIENT : un @serialize ecrit juste apres une
/// ecriture du module, avant que @block ne la prenne (le pas d'annulation de
/// la fin d'un geste), garde les nouveaux points ; relu ailleurs, il joue
/// la forme nouvelle.
#[test]
fn the_state_keeps_what_the_live_channel_holds() {
    state_keeps("live_overlay", Late::Seen);
}

/// LA REGION N'EST PAS ENCORE ARRIVEE (le curseur ecrit n'atteint le JSFX
/// qu'au bloc suivant) : l'etat sauve dans cet instant garde quand meme les
/// points, par la cle de la region ; de deux regions a cette instance, la
/// derniere donnee. Avant, le pas d'annulation gardait la forme d'avant, et
/// Ctrl+Z y revenait.
#[test]
fn the_state_finds_a_region_not_yet_told() {
    state_keeps("live_untold", Late::Untold);
}

/// UN ETAT RELU ET RESAUVE AVANT TOUT BLOC (deux Ctrl+Z de suite) est
/// celui qu'on a relu, pas celui qui jouait.
#[test]
fn a_state_read_back_is_the_one_saved_again() {
    state_keeps("live_staged", Late::Staged);
}

/// Ou en est le JSFX quand l'etat se sauve.
#[derive(Clone, Copy, PartialEq)]
enum Late {
    /// Il connait sa region ; la derniere ecriture attend un bloc.
    Seen,
    /// Sa region ne lui est pas encore arrivee.
    Untold,
    /// Il vient de relire un etat, aucun bloc n'a tourne.
    Staged,
}

fn state_keeps(name: &'static str, late: Late) {
    let eel = need_eelrun!();
    let old = with(Preset::Triangle.shape(), |s| {
        s.sync = None;
        s.hz = 1.5;
    });
    let new = with(old.clone(), |s| {
        s.set_points(&[
            Point::line(0.0, 0.1),
            Point::curve(0.3, 0.95, 2.0),
            Point::line(1.0, 0.1),
        ]);
        s.sus = 1;
    });
    let rec = Rec::default();
    let state =
        std::env::temp_dir().join(format!("cp_shape_eel_{name}_{}.bin", std::process::id()));
    let w = Work::new(name);
    let mut lines = vec![
        "srate 48000".to_string(),
        "block 128".into(),
        "play 0".into(),
    ];
    // Deux regions donnees a la meme cle : la premiere ne sert plus.
    let region = if late == Late::Untold {
        let first = live::claim(&rec, KEY);
        live::put(&rec, first, 3, KEY, &old);
        live::claim(&rec, KEY + 1.0);
        live::claim(&rec, KEY)
    } else {
        lines.push(format!("set {} {REGION}", jsfx::REGION + 1));
        REGION
    };
    for f in jsfx::SETTINGS {
        lines.push(format!("set {} {}", slider(3, f), jsfx::value(&old, f)));
    }
    lines.push(format!("set {} 1", slider(3, Field::On)));
    if late != Late::Untold {
        live::put(&rec, REGION, 3, KEY, &old);
    }
    rec.lines(&mut lines);
    lines.push("run 1024".into());
    // La nouvelle forme ecrite, l'etat sauve avant tout bloc.
    live::put(&rec, region, 3, KEY, &new);
    rec.lines(&mut lines);
    lines.push(format!("save {}", state.display()));
    if late == Late::Staged {
        // L'ancienne forme joue de nouveau ; l'etat de la nouvelle est relu
        // et resauve dans le meme instant.
        lines.push("run 1024".into());
        live::put(&rec, REGION, 3, KEY, &old);
        rec.lines(&mut lines);
        lines.push("run 1024".into());
        lines.push(format!("load {}", state.display()));
        lines.push(format!("save {}", state.display()));
    }
    let _ = run_lines(&eel, &w, &lines);
    // Ailleurs (gmem vide), l'etat relu : la forme nouvelle.
    let mut lines = vec![
        "srate 48000".to_string(),
        "block 128".into(),
        "play 0".into(),
        format!("load {}", state.display()),
    ];
    for f in jsfx::SETTINGS {
        lines.push(format!("set {} {}", slider(3, f), jsfx::value(&new, f)));
    }
    lines.push(format!("set {} 1", slider(3, Field::On)));
    lines.push(format!("trace {}", slider(3, Field::Out)));
    lines.push("run 4096".into());
    let text = run_lines(&eel, &w, &lines);
    let _ = std::fs::remove_file(&state);
    let mut r = Runner::new(new.clone());
    let mut frame = 0;
    for (end, v) in traces(&text) {
        r.block(&Clock::stopped(48000.0, 120.0), end - frame, &[]);
        assert!(
            (v[0] - r.output()).abs() <= TOL,
            "frame {end} : {} / {}",
            v[0],
            r.output()
        );
        frame = end;
    }
    assert_eq!(frame, 4096);
}

/// Une forme dense tiree d'une graine : `n` points, chaque sorte de segment,
/// des tensions fortes, des x serres (et deux points au meme x).
fn dense(seed: u64, n: usize) -> Shape {
    let mut g = seed
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    let mut next = || {
        g = g
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (g >> 11) as f64 / (1u64 << 53) as f64
    };
    let mut xs: Vec<f64> = (0..n - 2).map(|_| next()).collect();
    xs.push(xs[3]);
    xs.sort_by(f64::total_cmp);
    let mut pts = vec![Point::line(0.0, next())];
    for x in xs {
        let k = next();
        let seg = if k < 0.3 {
            Seg::Step
        } else if k < 0.6 {
            Seg::Sine(next() * 2.0 - 1.0)
        } else {
            Seg::Curve((next() - 0.5) * 40.0)
        };
        pts.push(Point::new(x, next(), seg));
    }
    pts.push(Point::line(1.0, next()));
    Shape::from_points(&pts)
}

#[test]
fn dense_shapes_play_the_same() {
    let eel = need_eelrun!();
    let slots = vec![
        (
            0,
            with(dense(1, 64), |s| {
                s.sync = None;
                s.hz = 11.0;
                s.random = 0.7;
                s.phase = 0.9;
            }),
        ),
        (
            1,
            with(dense(2, 50), |s| {
                s.mode = Mode::Trigger;
                s.sync = Div::from_name("1/8 D");
                s.random = 0.2;
            }),
        ),
        (
            2,
            with(dense(3, 64), |s| {
                s.mode = Mode::Sustain;
                s.sus = 40;
                s.ms = 700.0;
                s.random = 0.5;
                s.smooth = 0.7;
            }),
        ),
        (
            3,
            with(dense(4, 33), |s| {
                s.mode = Mode::OneShot;
                s.sync = Div::from_name("1/4 T");
                s.random = 1.0;
            }),
        ),
        (
            4,
            with(dense(5, 64), |s| {
                s.sync = Div::from_name("1/32");
                s.random = 0.4;
            }),
        ),
    ];
    let mut evs = vec![(1024, Ev::Play(true, 0.25))];
    for k in 0..40u32 {
        evs.push(on(1500 + k * 2333, 40 + (k % 20) as u8, 100));
        evs.push(off(
            1500 + k * 2333 + 900 + (k % 7) * 400,
            40 + (k % 20) as u8,
        ));
    }
    evs.sort_by_key(|(t, _)| *t);
    let sc = Scenario {
        name: "dense",
        srate: 48000.0,
        block: 192,
        tempo: 133.0,
        tsig: (4, 4),
        slots,
        evs,
        frames: 120_000,
    };
    check(&eel, &sc);
}

// ---------------------------------------------------------------------------
// LE RACCORD : des formes redessinees 25 fois par seconde pendant qu'elles
// courent (cp_shape::runner::GLIDE_S). Le JSFX y reste le coureur au bit pres,
// sa sortie ne saute jamais, sa phase ne bouge pas.
// ---------------------------------------------------------------------------

/// Une edition toutes les 40 ms (l'ancien rythme du grand editeur).
const EVERY: u32 = 1920;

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

/// Une variante dessinee de `base` : des hauteurs et des courbes tirees ;
/// une boucle reste fermee et peut deplacer ses points, une enveloppe
/// (`env`) garde ses x et ses deux bouts.
fn variant(base: &Shape, g: &mut Lcg, env: bool) -> Shape {
    let mut s = base.clone();
    let mut pts = base.points().to_vec();
    let last = pts.len() - 1;
    for (j, p) in pts.iter_mut().enumerate() {
        let dy = (g.next() - 0.5) * 0.9;
        if !(env && (j == 0 || j == last)) {
            p.y = (p.y + dy).clamp(0.0, 1.0);
        }
        if !env && j > 0 && j < last {
            p.x = (p.x + (g.next() - 0.5) * 0.1).clamp(0.01, 0.99);
        }
        if g.next() < 0.3 {
            p.seg = Seg::Curve((g.next() - 0.5) * 6.0);
        }
    }
    pts.sort_by(|a, b| a.x.total_cmp(&b.x));
    if !env {
        pts[last].y = pts[0].y;
    }
    s.set_points(&pts);
    s.sus = base.sus;
    s
}

/// Le plus grand pas d'une forme a `inc` passes par echantillon, sans
/// edition.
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

fn pts_of(mut s: Shape, p: &[(f64, f64)]) -> Shape {
    let v: Vec<Point> = p.iter().map(|&(x, y)| Point::line(x, y)).collect();
    s.set_points(&v);
    s
}

/// Les trois formes du stress : une boucle libre a 2 Hz, une TRIGGER calee a
/// la noire, une SUSTAIN de 300 ms ; (forme, enveloppe ?, passes par
/// echantillon).
fn stress_shapes() -> Vec<(Shape, bool, f64)> {
    let lp = with(Preset::Triangle.shape(), |s| {
        s.sync = None;
        s.hz = 2.0;
        s.bipolar = false;
    });
    let lp = pts_of(
        lp,
        &[(0.0, 0.2), (0.2, 0.9), (0.45, 0.4), (0.7, 0.8), (1.0, 0.2)],
    );
    let tr = with(Preset::Saw.shape(), |s| {
        s.mode = Mode::Trigger;
        s.sync = Some(Div::QUARTER);
    });
    let tr = pts_of(
        tr,
        &[(0.0, 0.5), (0.25, 0.9), (0.5, 0.1), (0.8, 0.6), (1.0, 0.5)],
    );
    let su = with(Preset::Adsr.shape(), |s| {
        s.ms = 300.0;
        s.bipolar = false;
    });
    let mut su = pts_of(su, &[(0.0, 0.0), (0.2, 1.0), (0.45, 0.6), (1.0, 0.0)]);
    su.sus = 2;
    vec![
        (lp, false, 2.0 / 48000.0),
        (tr, false, 1.0 / 24000.0),
        (su, true, 1000.0 / (300.0 * 48000.0)),
    ]
}

/// LE STRESS SUR LE VRAI JSFX : 25 editions par seconde de trois formes
/// (une boucle, une TRIGGER, une SUSTAIN tenue puis relachee), en blocs de
/// 16 echantillons (la sortie lue presque a l'echantillon).
///
/// - Le JSFX y est le coureur Rust a chaque bloc (le raccord est le meme).
/// - SA PHASE NE BOUGE PAS : la tete de chaque forme est exactement celle
///   d'une course sans edition (des points seuls ne la touchent jamais).
/// - SA SORTIE NE SAUTE PAS : d'un bloc au suivant, au plus `16 x (steady +
///   1 / 960)`, `steady` le plus grand pas des formes dessinees a leur
///   vitesse, `1 / 960` un saut de toute la course etale sur le raccord de 20
///   ms (le seuil d'un claquement, voir `cp_shape/src/tests_glide.rs`) ; hors
///   des blocs ou une note fait repartir la TRIGGER (un depart voulu).
/// - Le test mord : les editions changent la sortie de plus de 0,25.
#[test]
fn edits_25_times_a_second_never_jump_and_keep_the_phase() {
    let eel = need_eelrun!();
    edits_never_jump(&eel, "edits_25", EVERY);
}

/// Le meme stress a 60 editions par seconde : le grand editeur ecrit
/// maintenant une fois par image (une toutes les 800 echantillons a 60 Hz),
/// par le canal vivant.
#[test]
fn edits_60_times_a_second_never_jump_and_keep_the_phase() {
    let eel = need_eelrun!();
    edits_never_jump(&eel, "edits_60", 800);
}

fn edits_never_jump(eel: &Path, name: &'static str, every: u32) {
    let block = 16;
    let frames = 48000 * 3;
    let shapes = stress_shapes();
    let notes = vec![
        on(0, 60, 100),
        off(57_600, 60),
        on(72_000, 62, 100),
        off(129_600, 62),
    ];
    let mut g = Lcg(11);
    let mut evs = notes.clone();
    let mut steady = [0.0f64; 3];
    for (k, (s, _, inc)) in shapes.iter().enumerate() {
        steady[k] = steady_step(s, *inc);
    }
    let mut t = every;
    let mut edits = 0;
    while t < frames {
        for (k, (s, env, inc)) in shapes.iter().enumerate() {
            let v = variant(s, &mut g, *env);
            steady[k] = steady[k].max(steady_step(&v, *inc));
            evs.push((t, set(k, v)));
            edits += 1;
        }
        t += every;
    }
    evs.sort_by_key(|(t, _)| *t);
    let slots: Vec<(usize, Shape)> = shapes
        .iter()
        .enumerate()
        .map(|(k, (s, _, _))| (k, s.clone()))
        .collect();
    let edited = Scenario {
        name,
        srate: 48000.0,
        block,
        tempo: 120.0,
        tsig: (4, 4),
        slots: slots.clone(),
        evs,
        frames,
    };
    let calm = Scenario {
        name: "edits_calm",
        srate: 48000.0,
        block,
        tempo: 120.0,
        tsig: (4, 4),
        slots,
        evs: notes,
        frames,
    };
    let pe = check(eel, &edited);
    let pc = play(eel, &calm, &[], &[]);
    println!("{name} : {edits} editions en {} s", frames / 48000);
    assert_eq!(pe.frames, pc.frames);
    let gn = (cp_shape::GLIDE_S * 48000.0 + 0.5).floor();
    for k in 0..3 {
        let lim = block as f64 * (steady[k] + 1.0 / gn) + 1e-9;
        let mut worst: f64 = 0.0;
        let mut apart: f64 = 0.0;
        for b in 0..pe.js.len() {
            // La tete : exactement celle de la course sans edition.
            assert_eq!(
                pe.js[b][2 * k + 1],
                pc.js[b][2 * k + 1],
                "slot {} : tete au frame {}",
                k + 1,
                pe.frames[b]
            );
            apart = apart.max((pe.js[b][2 * k] - pc.js[b][2 * k]).abs());
            if b == 0 {
                continue;
            }
            // Une note fait repartir la TRIGGER : un depart voulu.
            let start = pe.frames[b - 1];
            if k == 1
                && [0u32, 72_000]
                    .iter()
                    .any(|&f| f >= start && f < pe.frames[b])
            {
                continue;
            }
            worst = worst.max((pe.js[b][2 * k] - pe.js[b - 1][2 * k]).abs());
        }
        println!(
            "raccord slot {} : pas max {worst:.5} par bloc de {block} (seuil {lim:.5}), ecart aux formes d'avant {apart:.3}",
            k + 1
        );
        assert!(
            apart > 0.25,
            "slot {} : les editions ne changent rien",
            k + 1
        );
        assert!(worst <= lim, "slot {} : {worst} > {lim}", k + 1);
    }
}

/// Le raccord des reglages qui font sauter (un autre mode, une autre
/// division calee transport en marche, une autre polarite, une autre graine)
/// et des points, en blocs de 128, transport en marche : le JSFX y reste le
/// coureur au bit pres.
#[test]
fn settings_and_points_changed_25_times_a_second_play_the_same() {
    let eel = need_eelrun!();
    let mut g = Lcg(5);
    let base = [
        with(Preset::Sine.shape(), |s| {
            s.sync = Div::from_name("1/8");
            s.random = 0.5;
            s.seed = 3;
        }),
        with(Preset::Adsr.shape(), |s| {
            s.ms = 250.0;
            s.smooth = 3.0;
        }),
        with(Preset::ShSteps.shape(), |s| {
            s.mode = Mode::Trigger;
            s.sync = None;
            s.hz = 6.0;
        }),
    ];
    let mut evs = vec![(0, Ev::Play(true, 1.5))];
    let divs = ["1/8", "1/4 D", "1/16 T", "1/2"];
    let mut t = EVERY;
    let mut k = 0;
    while t < 96_000 {
        let mut s0 = variant(&base[0], &mut g, false);
        s0.sync = Div::from_name(divs[k % 4]);
        s0.bipolar = k % 3 != 0;
        s0.seed = 3 + (k % 5) as u32;
        evs.push((t, set(0, s0)));
        let mut s1 = variant(&base[1], &mut g, true);
        if k % 6 == 5 {
            s1.mode = Mode::OneShot;
        }
        evs.push((t, set(1, s1)));
        let s2 = with(base[2].clone(), |s| {
            s.mode = if k % 4 < 2 { Mode::Trigger } else { Mode::Loop };
        });
        evs.push((t, set(2, s2)));
        t += EVERY;
        k += 1;
    }
    for n in 0..20u32 {
        evs.push(on(700 + n * 4700, 48 + (n % 12) as u8, 100));
        evs.push(off(700 + n * 4700 + 3100, 48 + (n % 12) as u8));
    }
    evs.sort_by_key(|(t, _)| *t);
    let sc = Scenario {
        name: "settings_25",
        srate: 48000.0,
        block: 128,
        tempo: 133.0,
        tsig: (4, 4),
        slots: base
            .iter()
            .enumerate()
            .map(|(k, s)| (k, s.clone()))
            .collect(),
        evs,
        frames: 96_000,
    };
    check(&eel, &sc);
}
