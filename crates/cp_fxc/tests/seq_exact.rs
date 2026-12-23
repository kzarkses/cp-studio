//! LE RENDU D'UN PATTERN CONTRE LE JSFX « FX Constellation - Sequencer »,
//! joue par le vrai compilateur EEL2 (celui de WDL, que REAPER embarque :
//! `eelrun`, `tools/eel_real`).
//!
//! Chaque scenario pose un pattern dans les curseurs, lance le transport au
//! temps 0 et joue deux tours ; les notes que le JSFX envoie (debut, fin,
//! hauteur, velocite, canal) sont comparees a `seqclip::render_span` sur les
//! deux memes tours. Ecarts permis : un echantillon sur un debut (un pas pose
//! pile sur une frontiere de bloc part un echantillon plus tot) ; sur une
//! fin de GATE, le JSFX retire un echantillon et arrondit vers le bas (de -3
//! a +1) ; une fin de glisse tombe sur le debut de la note suivante (le
//! rendu y ajoute `SLIDE_OVERLAP`). CHANCE vaut 0 ou 100 : le tirage du JSFX
//! n'entre pas dans la comparaison. Plus une aller-retour de `@serialize` :
//! deux patterns ranges par le JSFX, relus par `seqclip::bank_of_ser`.
//!
//! Ce que ca ne prouve pas : REAPER lui-meme (le moment ou il lit les
//! curseurs, `beat_position` sous un tempo qui change).
//!
//! eelrun se construit par `tools/eel_real/build.cmd` dans
//! `%TEMP%\cp_eel_real` (ou la variable EELRUN) ; absent, ces tests le disent
//! et passent. Ils travaillent dans un dossier temporaire, jamais dans le
//! depot, et n'effacent que les fichiers qu'ils ont ecrits.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use cp_fxc::chords::{Chord, Follow, Key, Prog, QUALS, carried};
use cp_fxc::seqclip::{
    self, CHANCE, GATE, NPV, OCT, PITCH, Pattern, SLIDE, SLIDE_OVERLAP, TRIG, VEL, at,
};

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
        .join("FX Constellation - Sequencer.jsfx")
}

/// Un dossier de travail ; il efface ce qu'il a ecrit, fichier par fichier.
struct Work {
    root: PathBuf,
    files: Vec<PathBuf>,
    made: bool,
}

impl Work {
    fn new(name: &str) -> Work {
        let root =
            std::env::temp_dir().join(format!("cp_fxc_seq_eel_{name}_{}", std::process::id()));
        let made = !root.is_dir();
        if made {
            std::fs::create_dir(&root).unwrap();
        }
        Work {
            root,
            files: Vec::new(),
            made,
        }
    }

    fn file(&mut self, name: &str) -> PathBuf {
        let p = self.root.join(name);
        if !self.files.contains(&p) {
            self.files.push(p.clone());
        }
        p
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        for f in &self.files {
            let _ = std::fs::remove_file(f);
        }
        if self.made {
            let _ = std::fs::remove_dir(&self.root);
        }
    }
}

/// Joue un scenario : rend la sortie d'eelrun.
fn eel(exe: &Path, name: &str, lines: &[String]) -> String {
    let mut w = Work::new(name);
    let sc = w.file("scenario.txt");
    std::fs::write(&sc, lines.join("\n") + "\n").unwrap();
    let out = Command::new(exe)
        .arg(jsfx_path())
        .arg(&sc)
        .current_dir(&w.root)
        .output()
        .expect("eelrun");
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(!text.contains("ERREUR"), "{name} : {text}");
    text
}

/// Les curseurs d'un pattern (le curseur N = le parametre + 1).
fn set_lines(p: &Pattern) -> Vec<String> {
    (0..NPV)
        .map(|i| format!("set {} {}", Pattern::param_of(i) + 1, p.get(i)))
        .collect()
}

/// Une note jouee par le JSFX : (debut, fin (None : encore tenue), hauteur,
/// velocite, canal), en frames.
#[derive(Clone, Copy, Debug)]
struct JNote {
    on: i64,
    off: Option<i64>,
    pitch: u8,
    vel: u8,
    chan: u8,
}

/// Les notes du JSFX, dans l'ordre de leurs debuts.
fn notes_of(text: &str) -> Vec<JNote> {
    let mut open: HashMap<u8, usize> = HashMap::new();
    let mut out: Vec<JNote> = Vec::new();
    for l in text.lines() {
        let f: Vec<&str> = l.split_whitespace().collect();
        if f.len() != 5 || f[0] != "sent" {
            continue;
        }
        let t: i64 = f[1].parse().unwrap();
        let (a, b, c): (u8, u8, u8) = (
            f[2].parse().unwrap(),
            f[3].parse().unwrap(),
            f[4].parse().unwrap(),
        );
        let st = a & 0xF0;
        if st == 0x90 && c > 0 {
            assert!(!open.contains_key(&b), "la note {b} relancee a {t}");
            open.insert(b, out.len());
            out.push(JNote {
                on: t,
                off: None,
                pitch: b,
                vel: c,
                chan: a & 15,
            });
        } else if st == 0x80 || st == 0x90 {
            let i = open.remove(&b).expect("une fin sans debut");
            out[i].off = Some(t);
        }
    }
    out.sort_by_key(|n| n.on);
    out
}

struct Run {
    name: String,
    p: Pattern,
    chan: u8,
    srate: f64,
    block: u32,
}

/// Joue deux tours du pattern et les compare au rendu ; rend le nombre de
/// notes comparees.
fn check(exe: &Path, r: &Run) -> usize {
    let tempo = 120.0;
    let spb = r.srate * 60.0 / tempo;
    let one = seqclip::render(&r.p, r.chan);
    let two = seqclip::render_span(&r.p, r.chan, 0, 2 * one.steps);
    assert!((two.beats - 2.0 * one.beats).abs() < 1e-9);
    // Le premier tour du rendu sur deux tours est le rendu d'un tour, sauf
    // la note qui glisse au bout (elle passe dans le tour suivant).
    for (a, b) in one.notes.iter().zip(&two.notes) {
        assert_eq!(
            (a.start, a.pitch, a.vel, a.prob),
            (b.start, b.pitch, b.vel, b.prob)
        );
        if (a.start + a.len - one.beats).abs() > 1e-9 {
            assert!((a.len - b.len).abs() < 1e-9, "{} : {a:?} {b:?}", r.name);
        }
    }
    let frames = (two.beats * spb).round() as i64;
    let mut lines = vec![
        format!("srate {}", r.srate),
        format!("block {}", r.block),
        format!("tempo {tempo}"),
        "play 0".into(),
        format!("set 12 {}", r.chan as u32 + 1),
    ];
    lines.extend(set_lines(&r.p));
    lines.push("play 1".into());
    lines.push("beat 0".into());
    lines.push(format!("run {frames}"));
    lines.push("play 0".into());
    lines.push(format!("run {}", 2 * r.block));
    lines.push("sent".into());
    let text = eel(exe, &r.name, &lines);
    let js: Vec<JNote> = notes_of(&text)
        .into_iter()
        .filter(|n| n.on < frames - 1)
        .collect();
    let want = &two.notes;
    assert_eq!(
        js.len(),
        want.len(),
        "{} : {} notes du JSFX, {} rendues\nJSFX {:?}\nrendu {:?}",
        r.name,
        js.len(),
        want.len(),
        js.iter().map(|n| (n.on, n.pitch)).collect::<Vec<_>>(),
        want.iter()
            .map(|n| ((n.start * spb).round(), n.pitch))
            .collect::<Vec<_>>()
    );
    for (k, (j, n)) in js.iter().zip(want).enumerate() {
        let ctx = format!("{} : note {k} JSFX {j:?} rendu {n:?}", r.name);
        assert_eq!((j.pitch, j.vel, j.chan), (n.pitch, n.vel, n.chan), "{ctx}");
        assert_eq!(n.prob, 100, "{ctx}");
        let start = n.start * spb;
        assert!((j.on as f64 - start).abs() <= 1.0, "{ctx} : debut");
        let end = n.start + n.len;
        if (end - two.beats).abs() < 1e-9 {
            // Glissee jusqu'au bout : le JSFX la tient encore (ou la passe
            // a la note du tour suivant, un echantillon avant au plus).
            assert!(
                j.off.is_none_or(|o| o >= frames - 1),
                "{ctx} : tenue au bout"
            );
            continue;
        }
        let off = j.off.unwrap_or_else(|| panic!("{ctx} : jamais finie")) as f64;
        let legato = want
            .iter()
            .any(|m| m.pitch != n.pitch && (m.start - (end - SLIDE_OVERLAP)).abs() < 1e-9);
        if legato {
            // La note suivante part, PUIS celle-ci finit (au meme frame).
            let next = (end - SLIDE_OVERLAP) * spb;
            assert!((off - next).abs() <= 1.0, "{ctx} : legato a {next}");
            let nj = js.iter().find(|m| m.on as f64 == off);
            assert!(nj.is_some(), "{ctx} : la suivante part a la fin");
        } else {
            let d = off - end * spb;
            assert!(
                (-3.0..=1.0).contains(&d),
                "{ctx} : fin {off} contre {}",
                end * spb
            );
        }
    }
    js.len()
}

/// Un hasard reproductible (un LCG).
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    /// Un entier dans a..=b.
    fn int(&mut self, a: i64, b: i64) -> i64 {
        a + (self.next() % ((b - a + 1) as u64)) as i64
    }
    fn unit(&mut self) -> f64 {
        self.next() as f64 / (1u64 << 31) as f64
    }
    fn chance(&mut self, pct: u64) -> bool {
        self.next() % 100 < pct
    }
}

const RATEB: [f64; 9] = [
    0.125,
    1.0 / 6.0,
    0.25,
    1.0 / 3.0,
    0.5,
    2.0 / 3.0,
    1.0,
    2.0,
    4.0,
];
const SPDT: [f64; 9] = [0.25, 1.0 / 3.0, 0.5, 2.0 / 3.0, 1.0, 1.5, 2.0, 3.0, 4.0];

/// Un pattern au hasard : des pas de TRIG pas plus courts que 1/12 de noire,
/// un GATE d'au moins 10 % (le plancher de 16 echantillons du JSFX ne joue
/// jamais), CHANCE a 0 ou 100, pas de mutation, un tour de 24 noires au
/// plus.
fn random_pattern(g: &mut Lcg) -> Pattern {
    let mut p = Pattern::defaults();
    let rate = g.int(1, 7);
    let tspd = g.int(3, 6);
    p.set(at::RATE, rate as f64);
    p.set(at::spd(TRIG), tspd as f64);
    let dir = g.int(0, 3);
    p.set(at::DIR, dir as f64);
    let step_t = RATEB[rate as usize] / SPDT[tspd as usize];
    let mut len = g.int(1, 16);
    loop {
        let per = if dir == 2 && len > 1 {
            2 * len - 2
        } else {
            len
        };
        if per as f64 * step_t <= 24.0 || len == 1 {
            break;
        }
        len -= 1;
    }
    p.set(at::len(TRIG), len as f64);
    p.set(
        at::SWING,
        if g.chance(50) {
            0.0
        } else {
            g.int(0, 100) as f64
        },
    );
    p.set(at::ROOT, g.int(0, 11) as f64);
    p.set(at::SCALE, g.int(0, 15) as f64);
    p.set(at::OCT, g.int(2, 6) as f64);
    p.set(at::TRANSP, g.int(-12, 12) as f64);
    for l in 1..9 {
        p.set(at::len(l), g.int(1, 16) as f64);
        p.set(at::spd(l), g.int(0, 8) as f64);
    }
    for l in 0..9 {
        p.set(at::mutation(l), 0.0);
    }
    for j in 0..16 {
        p.set(at::step(TRIG, j), if g.chance(70) { 1.0 } else { 0.0 });
        p.set(at::step(PITCH, j), g.int(-7, 14) as f64);
        p.set(at::step(OCT, j), g.int(-2, 2) as f64);
        p.set(at::step(VEL, j), g.int(1, 127) as f64);
        p.set(at::step(GATE, j), g.int(10, 100) as f64);
        p.set(at::step(CHANCE, j), if g.chance(15) { 0.0 } else { 100.0 });
        p.set(at::step(SLIDE, j), if g.chance(25) { 1.0 } else { 0.0 });
        p.set(at::step(7, j), (g.unit() * 1000.0).round() / 1000.0);
        p.set(at::step(8, j), (g.unit() * 1000.0).round() / 1000.0);
    }
    p
}

fn steps(p: &mut Pattern, l: usize, v: &[f64]) {
    for (j, x) in v.iter().enumerate() {
        p.set(at::step(l, j), *x);
    }
}

/// Des patterns choisis : chaque regle au moins une fois.
fn fixed() -> Vec<(&'static str, Pattern, u8)> {
    let mut v = Vec::new();
    v.push(("defauts", Pattern::defaults(), 0));
    // Une melodie : polyrythmie (PITCH de 5, OCT de 3 a 2x), glisses
    // (legato, fondue, vers un pas muet), chance nulle, velocites.
    let mut p = Pattern::defaults();
    p.set(at::ROOT, 9.0);
    p.set(at::OCT, 3.0);
    p.set(at::TRANSP, 3.0);
    steps(&mut p, PITCH, &[0.0, 2.0, 4.0, 4.0, -3.0]);
    p.set(at::len(PITCH), 5.0);
    steps(&mut p, OCT, &[0.0, 1.0, -1.0]);
    p.set(at::len(OCT), 3.0);
    p.set(at::spd(OCT), 6.0);
    steps(&mut p, VEL, &[127.0, 40.0, 90.0, 64.0, 1.0, 100.0]);
    steps(
        &mut p,
        SLIDE,
        &[1.0, 0.0, 1.0, 1.0, 0.0, 1.0, 0.0, 0.0, 1.0],
    );
    steps(
        &mut p,
        TRIG,
        &[1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.0, 1.0, 1.0, 1.0, 0.0],
    );
    steps(
        &mut p,
        CHANCE,
        &[100.0, 100.0, 100.0, 100.0, 100.0, 100.0, 100.0, 100.0, 0.0],
    );
    steps(&mut p, GATE, &[10.0, 100.0, 25.0, 75.0, 1.0, 60.0]);
    p.set(at::len(GATE), 6.0);
    p.set(at::spd(GATE), 1.0);
    v.push(("melodie", p, 3));
    // Des triolets avec du swing ; TRIG a 3x, 7 pas (le tour suivant
    // commence sur un pas impair).
    let mut p = Pattern::defaults();
    p.set(at::RATE, 3.0);
    p.set(at::spd(TRIG), 7.0);
    p.set(at::len(TRIG), 7.0);
    p.set(at::SWING, 37.0);
    p.set(at::SCALE, 12.0);
    steps(&mut p, PITCH, &[0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
    p.set(at::len(PITCH), 4.0);
    v.push(("triolets_swing", p, 9));
    // Aller-retour, en arriere, au hasard.
    for (name, dir) in [("aller_retour", 2.0), ("en_arriere", 1.0), ("hasard", 3.0)] {
        let mut p = Pattern::defaults();
        p.set(at::DIR, dir);
        p.set(at::len(TRIG), 6.0);
        steps(&mut p, PITCH, &[0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0]);
        p.set(at::len(PITCH), 8.0);
        steps(&mut p, SLIDE, &[0.0, 1.0, 0.0, 0.0, 1.0]);
        p.set(at::len(SLIDE), 5.0);
        v.push((name, p, 0));
    }
    // Une mesure par pas, tres lent, les degres hors de l'octave.
    let mut p = Pattern::defaults();
    p.set(at::RATE, 8.0);
    p.set(at::len(TRIG), 2.0);
    p.set(at::SCALE, 0.0);
    steps(&mut p, PITCH, &[-7.0, 14.0]);
    steps(&mut p, OCT, &[-2.0, 2.0]);
    v.push(("une_mesure", p, 15));
    v
}

#[test]
fn the_render_follows_the_jsfx() {
    let Some(exe) = eelrun() else {
        eprintln!("eelrun absent (tools/eel_real/build.cmd) : seq_exact ne joue pas");
        return;
    };
    let mut n = 0;
    for (name, p, chan) in fixed() {
        n += check(
            &exe,
            &Run {
                name: name.into(),
                p,
                chan,
                srate: 48000.0,
                block: 64,
            },
        );
    }
    let mut g = Lcg(0x5eed_c0de);
    for k in 0..40 {
        let p = random_pattern(&mut g);
        let chan = g.int(0, 15) as u8;
        let block = [32, 64, 97, 128][k % 4];
        n += check(
            &exe,
            &Run {
                name: format!("hasard_{k}"),
                p,
                chan,
                srate: 12000.0,
                block,
            },
        );
    }
    eprintln!("seq_exact : {n} notes du JSFX comparees au rendu");
    assert!(n > 400, "{n}");
}

/// Deux patterns ranges par le JSFX (@serialize), relus par `bank_of_ser`.
#[test]
fn the_bank_round_trips_through_serialize() {
    let Some(exe) = eelrun() else {
        eprintln!("eelrun absent (tools/eel_real/build.cmd) : seq_exact ne joue pas");
        return;
    };
    let mut g = Lcg(42);
    let a = random_pattern(&mut g);
    let b = random_pattern(&mut g);
    let mut w = Work::new("ser");
    let out = w.file("bank.bin");
    // Le curseur 223 : la requete de pattern (nonce x 4096 + op x 256 + arg ;
    // op 1 = passer au pattern arg, « Now »).
    let mut lines = vec![
        "srate 48000".to_string(),
        "block 64".into(),
        "play 1".into(),
    ];
    lines.extend(set_lines(&a));
    lines.push("run 64".into());
    lines.push(format!("set 223 {}", 4096 + 256 + 5));
    lines.push("run 64".into());
    lines.extend(set_lines(&b));
    lines.push("run 64".into());
    lines.push(format!("set 223 {}", 2 * 4096 + 256));
    lines.push("run 64".into());
    lines.push(format!("save {}", out.display()));
    eel(&exe, "ser", &lines);
    let bytes = std::fs::read(&out).unwrap();
    let bank = seqclip::bank_of_ser(&bytes).expect("la marque 7301");
    assert_eq!(bank.cur, 0);
    assert_eq!(bank.mask, 1 | 1 << 5);
    assert_eq!(bank.pats[0].as_ref(), Some(&a));
    assert_eq!(bank.pats[5].as_ref(), Some(&b));
    assert!(
        bank.pats
            .iter()
            .enumerate()
            .all(|(k, p)| p.is_some() == (k == 0 || k == 5))
    );
    // Le pattern relu se rend comme celui qu'on a pose.
    assert_eq!(
        seqclip::render(bank.pats[5].as_ref().unwrap(), 2),
        seqclip::render(&b, 2)
    );
}

/// Une suite au hasard, d'un tour qui reste court.
fn random_prog(g: &mut Lcg) -> Prog {
    let n = g.int(1, 6);
    Prog {
        on: true,
        follow: Follow::ALL[g.int(0, 2) as usize],
        list: (0..n)
            .map(|_| Chord {
                d: g.int(0, 6) as u8,
                alt: if g.chance(60) { 0 } else { g.int(-3, 4) as i8 },
                q: g.int(0, QUALS.len() as i64 - 1) as u8,
                n: [2, 3, 4, 6, 8, 16][g.int(0, 5) as usize],
                inv: g.int(0, 3) as u8,
            })
            .collect(),
    }
}

/// LA LIGNE CHORDS : chaque qualite, chaque degre altere, chaque gamme et
/// chaque loi, contre le JSFX. Puis des suites et des patterns au hasard
/// (durees impaires, une boucle qui ne tombe pas juste).
#[test]
fn the_chords_move_the_loop_as_the_jsfx_does() {
    let Some(exe) = eelrun() else {
        eprintln!("eelrun absent (tools/eel_real/build.cmd) : seq_exact ne joue pas");
        return;
    };
    let mut n = 0;
    let mut g = Lcg(0xc0de_ca11);
    for scale in 0..16 {
        for follow in Follow::ALL {
            for half in 0..2u8 {
                let mut p = Pattern::defaults();
                p.set(at::SCALE, f64::from(scale));
                p.set(at::ROOT, g.int(0, 11) as f64);
                for j in 0..16 {
                    p.set(at::step(PITCH, j), g.int(-7, 14) as f64);
                    p.set(at::step(GATE, j), 50.0);
                }
                p.set(at::len(PITCH), 13.0);
                p.set_prog(&Prog {
                    on: true,
                    follow,
                    list: (0..16u8)
                        .map(|i| Chord {
                            d: g.int(0, 6) as u8,
                            alt: if g.chance(50) { 0 } else { g.int(-3, 4) as i8 },
                            q: (i + 13 * half).min(QUALS.len() as u8 - 1),
                            n: 4,
                            inv: g.int(0, 3) as u8,
                        })
                        .collect(),
                });
                n += check(
                    &exe,
                    &Run {
                        name: format!("accords_{scale}_{follow:?}_{half}"),
                        p,
                        chan: 0,
                        srate: 12000.0,
                        block: 128,
                    },
                );
            }
        }
    }
    for k in 0..40 {
        let mut p = random_pattern(&mut g);
        p.set_prog(&random_prog(&mut g));
        n += check(
            &exe,
            &Run {
                name: format!("suite_{k}"),
                p,
                chan: 0,
                srate: 6000.0,
                block: [32, 64, 97, 128][k % 4],
            },
        );
    }
    eprintln!("seq_exact : {n} notes sous des accords comparees au rendu");
    assert!(n > 10_000, "{n}");
}

/// Les valeurs tracees apres chaque bloc.
fn traces(text: &str) -> Vec<(i64, Vec<f64>)> {
    text.lines()
        .filter_map(|l| {
            let mut it = l.strip_prefix("trace ")?.split(' ');
            let f = it.next()?.parse().ok()?;
            Some((f, it.filter_map(|v| v.parse().ok()).collect()))
        })
        .collect()
}

/// Les curseurs de la suite.
fn chord_lines(p: &Prog) -> Vec<String> {
    p.values()
        .into_iter()
        .enumerate()
        .map(|(i, v)| format!("set {} {v}", Pattern::param_of(at::CHORDS + i) + 1))
        .collect()
}

/// Une boucle de seize pas, une note par pas, en la mineur.
fn loop_of(g: &mut Lcg, prog: &Prog) -> (Pattern, Vec<i32>, Key) {
    let mut p = Pattern::defaults();
    p.set(at::SCALE, 2.0);
    p.set(at::ROOT, 9.0);
    p.set(at::RATE, 2.0);
    let degs: Vec<i32> = (0..16).map(|_| g.int(-7, 7) as i32).collect();
    for (j, d) in degs.iter().enumerate() {
        p.set(at::step(TRIG, j), 1.0);
        p.set(at::step(PITCH, j), f64::from(*d));
        p.set(at::step(OCT, j), 0.0);
        p.set(at::step(GATE, j), 50.0);
        p.set(at::step(CHANCE, j), 100.0);
        p.set(at::step(SLIDE, j), 0.0);
        p.set(at::step(VEL, j), 100.0);
    }
    p.set_prog(prog);
    (p, degs, Key::new(9, &[0, 2, 3, 5, 7, 8, 10], false))
}

/// Une suite retouchee, comme a la main.
fn retouched(g: &mut Lcg, p: &Prog) -> Prog {
    let mut q = p.clone();
    let i = g.int(0, q.list.len() as i64 - 1) as usize;
    match g.int(0, 6) {
        0 => q.list[i].n = [2, 4, 8, 12, 16, 24][g.int(0, 5) as usize],
        1 => q.list[i].d = g.int(0, 6) as u8,
        2 => q.list[i].inv = g.int(0, 3) as u8,
        3 if q.list.len() > 1 => {
            q.list.remove(i);
        }
        4 => q.list.insert(i, q.list[i]),
        5 => {
            let c = q.list.remove(i);
            let to = g.int(0, q.list.len() as i64) as usize;
            q.list.insert(to, c);
        }
        _ => q.list.push(Chord::new(g.int(0, 6) as u8, 0, 8)),
    }
    q
}

const SB: i64 = 100;
/// Un seizieme : quinze blocs.
const S16: i64 = 1500;

/// MODIFIER LA SUITE PENDANT QU'ELLE JOUE : l'accord entendu garde sa place
/// exacte, une suite a moitie ecrite ne s'entend jamais, et chaque note se
/// lit sous l'accord de la tete.
#[test]
fn an_edit_never_moves_the_chord_one_hears() {
    let Some(exe) = eelrun() else {
        eprintln!("eelrun absent (tools/eel_real/build.cmd) : seq_exact ne joue pas");
        return;
    };
    let mut g = Lcg(0x5ea3_1e55);
    let (mut heard, mut edits) = (0, 0);
    for run in 0..24 {
        let mut prog = random_prog(&mut g);
        prog.follow = Follow::ALL[run % 3];
        let (p, degs, key) = loop_of(&mut g, &prog);
        let mut lines: Vec<String> = ["srate 12000", "tempo 120", "play 0", "set 12 1"]
            .map(String::from)
            .to_vec();
        lines.push(format!("block {SB}"));
        lines.extend(set_lines(&p));
        for l in ["trace 250", "play 1", "beat 0"] {
            lines.push(l.into());
        }
        // Ce qui doit jouer : (premier bloc, suite, origine).
        let mut want = vec![(0i64, prog.clone(), 0i64)];
        let mut at = 0i64;
        for _ in 0..8 {
            let wait = g.int(20, 400);
            lines.push(format!("run {}", wait * SB));
            at += wait;
            let new = retouched(&mut g, &prog);
            // L'ecriture tombe a cheval sur un bloc.
            let w = chord_lines(&new);
            let cut = g.int(0, w.len() as i64) as usize;
            lines.extend(w[..cut].iter().cloned());
            lines.push(format!("run {SB}"));
            at += 1;
            lines.extend(w[cut..].iter().cloned());
            // Entiere au premier bloc, elle joue au second ; ecrite d'un
            // coup avant le bloc d'avant, au premier.
            let same = |a: &Prog| {
                let l = chord_lines(a);
                l[2..cut.max(2)] == w[2..cut.max(2)] && l[cut.max(2)..] == w[cut.max(2)..]
            };
            if same(&prog) {
                continue;
            }
            let half = {
                // Ce que le bloc du milieu a vu, s'il differait de la fin.
                let old = chord_lines(&prog);
                let mid: Vec<_> = w[..cut].iter().chain(&old[cut..]).cloned().collect();
                let n = new.list.len();
                mid[2..3 + n] == w[2..3 + n]
            };
            let first = if half { at } else { at + 1 };
            let s = first * SB / S16;
            let (_, _, org) = want[want.len() - 1];
            let n = i64::from(prog.total());
            let pos = carried(&prog, &new, (s - org).rem_euclid(n) as u32);
            want.push((first, new.clone(), s - i64::from(pos)));
            prog = new;
            edits += 1;
        }
        lines.push(format!("run {}", 200 * SB));
        lines.push("sent".into());
        let text = eel(&exe, &format!("edit_{run}"), &lines);
        let model = |block: i64| {
            want.iter()
                .rev()
                .find(|w| w.0 <= block)
                .expect("une suite au depart")
        };
        let place = |w: &(i64, Prog, i64), s: i64| {
            (s - w.2).rem_euclid(i64::from(w.1.total())) as u32
        };
        for (f, v) in traces(&text) {
            let b = f / SB - 1;
            let w = model(b);
            let s = b * SB / S16;
            let frac = (b * SB % S16) as f64 / S16 as f64;
            let x = f64::from(place(w, s)) + frac;
            assert!(
                (v[0] - x).abs() < 1e-3,
                "suite {run}, bloc {b} : tete {} attendue {x} ; {want:?}",
                v[0]
            );
        }
        for n in notes_of(&text) {
            let k = (n.on + 1) / S16;
            let w = model(n.on / SB);
            let c = w.1.list[w.1.at(place(w, k)).unwrap()];
            let d = degs[(k % 16) as usize];
            let x = 12 * 5 + 9 + key.under(key.semi(d), &c, w.1.follow);
            assert_eq!(i32::from(n.pitch), x, "suite {run}, pas {k} sous {c:?}");
            heard += 1;
        }
    }
    eprintln!("seq_exact : {edits} retouches en jouant, {heard} notes");
    assert!(edits > 100 && heard > 1000, "{edits} {heard}");
}

/// CHORDS END : le pattern demande attend la fin de la suite, la sienne part
/// de son premier accord ; un saut de la tete la recompte du temps 0.
#[test]
fn a_pattern_waits_for_the_end_of_the_chords() {
    let Some(exe) = eelrun() else {
        eprintln!("eelrun absent (tools/eel_real/build.cmd) : seq_exact ne joue pas");
        return;
    };
    let mut g = Lcg(77);
    let long = |l: &[(u8, u8)]| Prog {
        on: true,
        follow: Follow::Key,
        list: l.iter().map(|&(d, n)| Chord::new(d, 0, n)).collect(),
    };
    let (a, b) = (long(&[(0, 16), (5, 16), (2, 8)]), long(&[(3, 12), (4, 12)]));
    let (p, _, _) = loop_of(&mut g, &a);
    let mut nonce = 0;
    let mut go = |k: u32| {
        nonce += 1;
        format!("set 223 {}", nonce * 4096 + 256 + k)
    };
    let mut lines: Vec<String> = ["srate 12000", "tempo 120", "play 0", "set 12 1"]
        .map(String::from)
        .to_vec();
    lines.push(format!("block {SB}"));
    lines.extend(set_lines(&p));
    lines.push("set 225 4".into());
    lines.push(format!("run {SB}"));
    // A l'arret : le second pattern et sa suite, puis retour au premier.
    lines.push(go(1));
    lines.push(format!("run {SB}"));
    lines.extend(chord_lines(&b));
    lines.push(format!("run {SB}"));
    lines.push(go(0));
    lines.push(format!("run {SB}"));
    lines.push("trace 220 250".into());
    lines.push("play 1".into());
    lines.push("beat 0".into());
    // Demande au 13e seizieme : la suite (40) finit d'abord.
    lines.push(format!("run {}", 13 * S16 + 300));
    lines.push(go(1));
    lines.push(format!("run {}", 47 * S16));
    // Du second (24) au premier, demande au 60e : 40 + 24 = 64. Une seconde
    // avant la fin, le second accord s'allonge de deux seiziemes : 66.
    lines.push(go(0));
    lines.push(format!("run {SB}"));
    let mut b2 = b.clone();
    b2.list[1].n = 14;
    lines.extend(chord_lines(&b2));
    lines.push(format!("run {}", 20 * S16));
    // La tete saute au temps 0.
    lines.push("beat 0".into());
    lines.push(format!("run {}", 4 * S16));
    let text = eel(&exe, "chords_end", &lines);
    let t = traces(&text);
    let start = t[0].0 - SB;
    let sw: Vec<(f64, f64)> = t
        .windows(2)
        .filter(|w| w[0].1[0] != w[1].1[0])
        .map(|w| ((w[1].0 - SB - start) as f64 / S16 as f64, w[1].1[1]))
        .collect();
    assert_eq!(sw.len(), 2, "{sw:?}");
    for (s, (at, pos)) in [40.0, 66.0].iter().zip(&sw) {
        assert!((at - s).abs() < 0.01, "au {at} (attendu {s})");
        assert!(*pos < 0.01, "la suite part de {pos}");
    }
    let last = t.last().unwrap().1[1];
    assert!((last - 4.0).abs() < 0.1, "apres le saut : {last}");
}
