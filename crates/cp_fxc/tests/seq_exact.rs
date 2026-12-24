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

use cp_fxc::chords::{
    Chord, Col, Follow, Hands, Hit, How, Key, Prog, QUALS, Rhythm, Spread, carried,
};
use cp_fxc::seqclip::{
    self, CHANCE, GATE, NPV, OCT, PITCH, Pattern, Rendered, SLIDE, SLIDE_OVERLAP, TRIG, Take, VEL,
    at,
};
use cp_fxc::slots::seq;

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
                fix: g.chance(30),
                spr: match g.int(0, 3) {
                    0 => None,
                    k => Some(Spread::ALL[k as usize - 1]),
                },
                oct: if g.chance(60) { 0 } else { g.int(-2, 2) as i8 },
            })
            // Range avec une octave, un renversement est choisi.
            .map(|c| Chord {
                fix: c.fix || (c.oct != 0 && c.inv > 0),
                ..c
            })
            .collect(),
        hands: 0,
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
                            fix: false,
                            spr: None,
                            oct: i as i8 % 5 - 2,
                        })
                        .collect(),
                    hands: 0,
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
        let place =
            |w: &(i64, Prog, i64), s: i64| (s - w.2).rem_euclid(i64::from(w.1.total())) as u32;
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
        hands: 0,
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

// ---------------------------------------------------------------------------
// LES ACCORDS JOUES (le module CHORDS)
// ---------------------------------------------------------------------------

/// Des mains au hasard.
fn random_hands(g: &mut Lcg) -> Hands {
    Hands {
        bass: g.chance(60),
        how: How::ALL[g.int(0, 2) as usize],
        oct: g.int(-1, 1) as i8,
        inv: match g.int(0, 5) {
            k @ 0..=3 => Some(k as u8),
            _ => None,
        },
        spread: Spread::ALL[g.int(0, 2) as usize],
        strum: g.int(0, 10) as f64 / 10.0,
        gate: g.int(2, 10) as f64 / 10.0,
        vel: g.int(0, 10) as f64 / 10.0,
        steps: std::array::from_fn(|_| if g.chance(50) { 0 } else { g.int(1, 7) as u8 }),
    }
}

/// Le lecteur d'accords allume, la boucle ou non.
fn play_lines(p: &Pattern, srate: f64, block: u32, looped: bool) -> Vec<String> {
    let mut lines = vec![
        format!("srate {srate}"),
        format!("block {block}"),
        "tempo 120".into(),
        "play 0".into(),
        "set 12 1".into(),
        format!("set 1 {}", u8::from(looped)),
        "set 251 1".into(),
    ];
    lines.extend(set_lines(p));
    lines
}

/// Les notes du JSFX contre un clip rendu, sans ordre entre celles d'une meme
/// date ; rend le nombre de notes comparees.
fn against(name: &str, text: &str, want: &Rendered, spb: f64) -> usize {
    let frames = (want.beats * spb).round() as i64;
    let mut js: Vec<JNote> = notes_of(text)
        .into_iter()
        .filter(|n| n.on < frames - 1)
        .collect();
    let said = |js: &[JNote]| {
        js.iter()
            .map(|n| (n.on, n.pitch, n.off))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        js.len(),
        want.notes.len(),
        "{name} : JSFX {:?}\nrendu {:?}",
        said(&js),
        want.notes
            .iter()
            .map(|n| ((n.start * spb).round(), n.pitch, (n.start + n.len) * spb))
            .collect::<Vec<_>>()
    );
    for n in &want.notes {
        let at = n.start * spb;
        let k = js
            .iter()
            .position(|j| j.pitch == n.pitch && j.vel == n.vel && (j.on as f64 - at).abs() <= 1.0)
            .unwrap_or_else(|| panic!("{name} : {n:?} a {at} ne joue pas : {:?}", said(&js)));
        let j = js.remove(k);
        let end = (n.start + n.len) * spb;
        let off = j.off.map_or(f64::MAX, |o| o as f64);
        // Au bout du clip, la suite reprend et coupe ; une glisse garde son tic.
        let tic = SLIDE_OVERLAP * spb;
        assert!(
            (-3.0 - tic..=1.5).contains(&(off - end))
                || ((end - frames as f64).abs() < 1.5 && off >= end - 3.0),
            "{name} : {n:?} finit a {off} (attendu {end})"
        );
    }
    want.notes.len()
}

/// CE QUE LES ACCORDS JOUENT, contre le JSFX : chaque facon, chaque ecart, le
/// swing, des durees impaires ; puis avec la boucle, sur le meme canal.
#[test]
fn the_chords_play_as_they_are_rendered() {
    let Some(exe) = eelrun() else {
        eprintln!("eelrun absent (tools/eel_real/build.cmd) : seq_exact ne joue pas");
        return;
    };
    let mut g = Lcg(0xace5_0f5a);
    let (mut n, mut both) = (0, 0);
    for k in 0..90 {
        let looped = k % 3 == 2;
        let mut p = random_pattern(&mut g);
        let mut prog = random_prog(&mut g);
        prog.on = !looped || g.chance(80);
        p.set_prog(&prog);
        p.set_hands(&random_hands(&mut g));
        assert_eq!(p.prog().list, prog.list);
        let take = Take {
            chords: true,
            looped,
        };
        let want = seqclip::clip(&p, 0, take, 120.0);
        let srate = 12000.0;
        let spb = srate * 0.5;
        let frames = (want.beats * spb).round() as i64;
        let mut lines = play_lines(&p, srate, [32, 64, 97, 128][k % 4], looped);
        lines.push("play 1".into());
        lines.push("beat 0".into());
        lines.push(format!("run {}", frames + 700));
        lines.push("play 0".into());
        lines.push("run 300".into());
        lines.push("sent".into());
        let name = format!("joues_{k}");
        let text = eel(&exe, &name, &lines);
        // Rien ne reste tenu a l'arret.
        assert!(notes_of(&text).iter().all(|n| n.off.is_some()), "{name}");
        let c = against(&name, &text, &want, spb);
        n += c;
        both += if looped { c } else { 0 };
    }
    eprintln!("seq_exact : {n} notes d'accords comparees au rendu ({both} avec la boucle)");
    assert!(n > 2000 && both > 500, "{n} {both}");
}

/// Un rythme en coups : sur sa grille, ou libre.
fn random_rhythm(g: &mut Lcg) -> Rhythm {
    let grid = [96, 64, 48, 32, 24, 7][g.int(0, 5) as usize];
    let len = Rhythm::LENS[g.int(0, 2) as usize];
    let mut hits = Vec::new();
    for i in 0..1536 / grid {
        if g.chance(45) {
            hits.push(Hit {
                at: (i * grid) as u16,
                len: g.int(6, 400) as u16,
                force: g.int(1, 127) as u8,
            });
        }
    }
    Rhythm { len, hits }.tidy()
}

/// La demande d'un rythme, telle que la fenetre l'ecrit.
fn ask_lines(token: u32, r: Option<&Rhythm>) -> Vec<String> {
    let w = r.map_or(vec![0.0], Rhythm::words);
    let w: Vec<String> = w.iter().map(f64::to_string).collect();
    vec![
        format!("gmem {} {token} {}", seq::ask(token), w.join(" ")),
        format!("set {} {token}", seq::RHYTHM + 1),
    ]
}

/// Le rythme que le sequenceur de la case `z` montre.
fn shown_of(text: &str, z: usize) -> (f64, Option<Rhythm>) {
    let at: HashMap<usize, f64> = text
        .lines()
        .filter_map(|l| {
            let (i, v) = l.strip_prefix("gmem ")?.split_once(" = ")?;
            Some((i.parse().ok()?, v.parse().ok()?))
        })
        .collect();
    let z = seq::shown(z);
    assert_eq!(at[&z] % 2.0, 0.0, "une ecriture en cours");
    let r = Rhythm::of_words(|i| at.get(&(z + 2 + i)).copied().unwrap_or(0.0));
    (at[&(z + 1)], r)
}

fn show_line(z: usize) -> String {
    let l: Vec<String> = (0..Rhythm::WORDS + 2)
        .map(|k| (seq::shown(z) + k).to_string())
        .collect();
    format!("gprint {}", l.join(" "))
}

/// LE RYTHME EN COUPS, contre le JSFX : triolets, triples croches, places
/// libres, le swing, trois longueurs de motif, des accords plus courts que
/// lui ; a des blocs de toutes tailles.
#[test]
fn the_hits_play_as_they_are_rendered() {
    let Some(exe) = eelrun() else {
        eprintln!("eelrun absent (tools/eel_real/build.cmd) : seq_exact ne joue pas");
        return;
    };
    let mut g = Lcg(0x51_ab_c0de);
    let mut n = 0;
    for k in 0..80 {
        let mut p = random_pattern(&mut g);
        if k % 2 == 0 {
            p.set(at::SWING, 0.0);
        }
        p.set_prog(&random_prog(&mut g));
        p.set_hands(&Hands {
            how: How::Rhythm,
            ..random_hands(&mut g)
        });
        let r = random_rhythm(&mut g);
        let p = p.hitting(Some(r));
        let looped = k % 4 == 3;
        let take = Take {
            chords: true,
            looped,
        };
        let want = seqclip::clip(&p, 0, take, 120.0);
        let srate = 24000.0;
        let spb = srate * 0.5;
        let frames = (want.beats * spb).round() as i64;
        let mut lines = play_lines(&p, srate, [32, 64, 97, 128, 512][k % 5], looped);
        lines.extend(ask_lines(7 + k as u32, p.1.as_ref()));
        lines.push("play 1".into());
        lines.push("beat 0".into());
        lines.push(format!("run {}", frames + 700));
        lines.push("play 0".into());
        lines.push("run 600".into());
        lines.push(show_line(2));
        lines.push("sent".into());
        let name = format!("coups_{k}");
        let text = eel(&exe, &name, &lines);
        assert!(notes_of(&text).iter().all(|n| n.off.is_some()), "{name}");
        assert_eq!(shown_of(&text, 2), (7.0 + k as f64, p.1.clone()), "{name}");
        n += against(&name, &text, &want, spb);
    }
    eprintln!("seq_exact : {n} notes d'un rythme en coups comparees au rendu");
    assert!(n > 4000, "{n}");
}

/// UN RYTHME VOYAGE AVEC SON PATTERN : une variation l'emporte, un autre
/// pattern a le sien, une copie le prend, Clear le rend aux seize pas ; le
/// projet le garde, une demande pas encore lue comprise.
#[test]
fn a_rhythm_belongs_to_its_pattern() {
    let Some(exe) = eelrun() else {
        eprintln!("eelrun absent (tools/eel_real/build.cmd) : seq_exact ne joue pas");
        return;
    };
    let mut g = Lcg(77);
    let [a, b, c] = [0; 3].map(|_| random_rhythm(&mut g));
    let p = Pattern::defaults();
    let mut w = Work::new("rythmes");
    let (one, two) = (w.file("un.bin"), w.file("deux.bin"));
    let ask = |n: u32, op: u32, arg: u32| format!("set 223 {}", n * 4096 + op * 256 + arg);
    let mut lines = play_lines(&p, 12000.0, 64, false);
    lines.push("run 64".into());
    lines.push(show_line(2));
    let text = eel(&exe, "rythme_aucun", &lines);
    assert_eq!(shown_of(&text, 2), (0.0, None));
    let mut step = |l: Vec<String>, want: &Rhythm, token: f64| {
        lines.pop();
        lines.extend(l);
        lines.push("run 64".into());
        lines.push(show_line(2));
        let text = eel(&exe, "rythme_pas", &lines);
        assert_eq!(shown_of(&text, 2), (token, Some(want.clone())));
    };
    step(ask_lines(70, Some(&a)), &a, 70.0);
    // Le pattern 4 nait de lui, puis prend le sien.
    step(vec![ask(1, 1, 3)], &a, 70.0);
    step(ask_lines(71, Some(&b)), &b, 71.0);
    step(vec![ask(2, 1, 0)], &a, 71.0);
    step(vec![ask(3, 1, 3)], &b, 71.0);
    // Copie du 1 sur le 4 ; puis Clear du 1.
    step(vec![ask(4, 2, 3)], &a, 71.0);
    step(ask_lines(72, Some(&b)), &b, 72.0);
    step(vec![ask(5, 3, 0)], &b, 72.0);
    // Range : une demande que le fil audio n'a pas lue y est.
    lines.pop();
    lines.push(format!("save {}", one.display()));
    lines.extend(ask_lines(73, Some(&c)));
    lines.push(format!("save {}", two.display()));
    eel(&exe, "rythme_range", &lines);
    let bank = |f: &Path| seqclip::bank_of_ser(&std::fs::read(f).unwrap()).unwrap();
    let r = |b: &seqclip::Bank, k: usize| b.pats[k].as_ref().unwrap().1.clone();
    let (x, y) = (bank(&one), bank(&two));
    assert_eq!((x.cur, r(&x, 0), r(&x, 3)), (3, None, Some(b.clone())));
    assert_eq!((r(&y, 0), r(&y, 3)), (None, Some(c.clone())));
    // Relu : le jeton du curseur ne se rejoue pas, meme si sa case dit autre
    // chose ; la demande suivante passe.
    let mut lines = play_lines(&p, 12000.0, 64, false);
    lines.push(format!("load {}", two.display()));
    lines.extend(ask_lines(73, Some(&a)));
    lines.push("run 64".into());
    lines.push(show_line(2));
    let text = eel(&exe, "rythme_relu", &lines);
    assert_eq!(shown_of(&text, 2), (73.0, Some(c)));
    lines.pop();
    lines.extend(ask_lines(74, Some(&a)));
    lines.push("run 64".into());
    lines.push(show_line(2));
    let text = eel(&exe, "rythme_suite", &lines);
    assert_eq!(shown_of(&text, 2), (74.0, Some(a)));
}

/// UN GESTE SUR LE RYTHME s'entend sans attendre le curseur : la case porte
/// son jeton ; le lacher l'ecrit pour de bon. Vingt gestes en pleine lecture
/// ne laissent pas une note tenue, et apres le dernier c'est le rendu.
#[test]
fn a_gesture_on_the_hits_is_heard_at_once() {
    let Some(exe) = eelrun() else {
        eprintln!("eelrun absent (tools/eel_real/build.cmd) : seq_exact ne joue pas");
        return;
    };
    let mut g = Lcg(0xacc0);
    let live = |t: u32, r: &Rhythm| {
        let mut l = ask_lines(t, Some(r));
        l.pop();
        l.push(format!("gmem {} {t}", seq::zone(2) + seq::Z_RHYTHM));
        l
    };
    for k in 0..12 {
        let mut p = random_pattern(&mut g);
        p.set(at::SWING, 0.0);
        p.set_prog(&random_prog(&mut g));
        p.set_hands(&Hands {
            how: How::Rhythm,
            ..random_hands(&mut g)
        });
        let [a, b] = [0; 2].map(|_| random_rhythm(&mut g));
        let mut lines = play_lines(&p, 24000.0, [32, 64, 97, 512][k % 4], false);
        lines.extend(ask_lines(10, Some(&a)));
        lines.push("run 600".into());
        // Dans la main : montre, sans le curseur.
        lines.extend(live(11, &b));
        lines.push("run 600".into());
        lines.push(show_line(2));
        let text = eel(&exe, &format!("geste_{k}"), &lines);
        assert_eq!(shown_of(&text, 2), (11.0, Some(b.clone())), "geste {k}");
        lines.pop();
        lines.push("play 1".into());
        lines.push("beat 0".into());
        for t in 12..32 {
            lines.push(format!("run {}", g.int(300, 9000)));
            lines.extend(live(t, &random_rhythm(&mut g)));
        }
        lines.push("run 3000".into());
        // Lache.
        lines.push(format!("gmem {} 0", seq::zone(2) + seq::Z_RHYTHM));
        lines.extend(ask_lines(32, Some(&a)));
        lines.push("run 3000".into());
        lines.push(show_line(2));
        lines.push("play 0".into());
        lines.push("run 600".into());
        lines.push("sent".into());
        let text = eel(&exe, &format!("gestes_{k}"), &lines);
        assert_eq!(shown_of(&text, 2), (32.0, Some(a.clone())), "gestes {k}");
        let l = notes_of(&text);
        assert!(l.iter().all(|n| n.off.is_some()), "gestes {k}");
        // Rejoue du debut : le rendu.
        let take = Take {
            chords: true,
            looped: false,
        };
        let want = seqclip::clip(&p.clone().hitting(Some(a)), 0, take, 120.0);
        let at = lines.len() - 2;
        lines.truncate(at);
        lines.extend(["play 0", "run 5120", "sent"].map(String::from));
        let past = notes_of(&eel(&exe, &format!("gestes_{k}"), &lines)).len();
        lines.pop();
        lines.extend(["play 1".into(), "beat 0".into()]);
        lines.push(format!("run {}", (want.beats * 12000.0).round() as i64));
        lines.extend(["play 0", "run 600", "sent"].map(String::from));
        let n = notes_of(&eel(&exe, &format!("gestes_{k}"), &lines)).len() - past;
        assert_eq!(n, want.notes.len(), "gestes {k}");
    }
}

/// Les hauteurs qui sonnent a la frame `t`.
fn open_at(notes: &[JNote], t: i64) -> Vec<u8> {
    let mut v: Vec<u8> = notes
        .iter()
        .filter(|n| n.on <= t && n.off.is_none_or(|o| o > t))
        .map(|n| n.pitch)
        .collect();
    v.sort_unstable();
    v
}

/// MODIFIER LA SUITE PENDANT QU'ELLE SONNE : a chaque bloc, on entend les
/// notes de l'accord de la tete, entieres, et une note commune n'est jamais
/// relancee.
#[test]
fn an_edit_is_heard_at_once_and_without_a_gap() {
    let Some(exe) = eelrun() else {
        eprintln!("eelrun absent (tools/eel_real/build.cmd) : seq_exact ne joue pas");
        return;
    };
    let mut g = Lcg(0x0ff_beef);
    let mut seen = 0;
    for run in 0..16 {
        let mut prog = random_prog(&mut g);
        let (mut p, _, key) = loop_of(&mut g, &prog);
        let mut h = Hands {
            how: How::Hold,
            gate: 1.0,
            ..random_hands(&mut g)
        };
        p.set_hands(&h);
        prog = p.prog();
        let mut lines = play_lines(&p, 12000.0, SB as u32, false);
        for l in ["trace 250", "play 1", "beat 0"] {
            lines.push(l.into());
        }
        let mut want = vec![(0i64, prog.clone(), h.clone())];
        let mut at = 0i64;
        for _ in 0..10 {
            let wait = g.int(20, 300);
            lines.push(format!("run {}", wait * SB));
            at += wait;
            if g.chance(50) {
                h = Hands {
                    how: How::Hold,
                    gate: 1.0,
                    ..random_hands(&mut g)
                };
            } else {
                prog = retouched(&mut g, &prog);
            }
            prog.hands = h.bits();
            lines.extend(chord_lines(&prog));
            want.push((at, prog.clone(), h.clone()));
        }
        lines.push(format!("run {}", 100 * SB));
        lines.push("sent".into());
        let text = eel(&exe, &format!("tenus_{run}"), &lines);
        let notes = notes_of(&text);
        for (f, v) in traces(&text) {
            let b = f / SB - 1;
            // La suite ecrite avant le bloc joue a ce bloc ou au suivant.
            if want.iter().any(|w| w.0 == b) {
                continue;
            }
            let w = want.iter().rev().find(|w| w.0 <= b).unwrap();
            let all = key.chain(&w.1.list, &w.2, 0);
            let i = w.1.at(v[0] as u32).unwrap();
            // Au milieu du bloc ; ceux ou un accord commence ne comptent pas.
            let next = (v[0] + SB as f64 / S16 as f64) as u32 % w.1.total();
            if w.1.at(next) != Some(i) || (v[0].fract() < 1e-6 && w.1.start(i) == v[0] as u32) {
                continue;
            }
            assert_eq!(
                open_at(&notes, b * SB + SB / 2),
                all[i],
                "suite {run}, bloc {b}, tete {} : {:?}",
                v[0],
                w.1.list[i]
            );
            seen += 1;
        }
    }
    assert!(seen > 5000, "{seen}");
}

/// LES PADS ET LES TOUCHES : un accord entier, tenu ; la grille se tait et
/// reprend au suivant ; la boucle passe sous lui ; l'histoire que REC lit.
#[test]
fn a_held_pad_plays_its_chord() {
    let Some(exe) = eelrun() else {
        eprintln!("eelrun absent (tools/eel_real/build.cmd) : seq_exact ne joue pas");
        return;
    };
    let prog = Prog {
        on: true,
        follow: Follow::Key,
        list: vec![Chord::new(0, 0, 16), Chord::new(5, 0, 16)],
        hands: 0,
    };
    let mut g = Lcg(5);
    let (mut p, degs, key) = loop_of(&mut g, &prog);
    let h = Hands::default();
    p.set_hands(&h);
    // Le premier numero de case : 2 (le compte commence a 1).
    let z = seq::zone(2);
    let pad = key.pads(Col::Seventh)[4];
    let voices = key.voices(&prog.list, &h);
    let mut lines = play_lines(&p, 12000.0, SB as u32, true);
    lines.push("play 1".into());
    lines.push("beat 0".into());
    lines.push(format!("run {}", 6 * S16));
    // Un pad de la fenetre, tenu quatre seiziemes.
    lines.push(format!("gmem {} {} 1", z + seq::Z_PADS + 2, pad.pack()));
    lines.push(format!("gmem {} 1", z + seq::Z_PADS));
    lines.push(format!("run {}", 4 * S16));
    lines.push(format!("gprint {} {}", z + seq::Z_HITS, z + seq::Z_HELD));
    lines.push(format!("gmem {} -1 0", z + seq::Z_PADS + 4));
    lines.push(format!("gmem {} 2", z + seq::Z_PADS));
    lines.push(format!("run {}", 8 * S16));
    // La touche mi, a l'arret : le troisieme accord de la gamme, en triade.
    lines.push("play 0".into());
    lines.push(format!("run {SB}"));
    lines.push("note 0 64 100".into());
    lines.push(format!("run {}", 10 * SB));
    lines.push("off 0 64".into());
    lines.push(format!("run {}", 10 * SB));
    lines.push(format!(
        "gprint {}",
        (0..13)
            .map(|k| (z + seq::Z_HITS + k).to_string())
            .collect::<Vec<_>>()
            .join(" ")
    ));
    lines.push("sent".into());
    let text = eel(&exe, "pads", &lines);
    let notes = notes_of(&text);
    let chords: Vec<JNote> = notes.iter().copied().filter(|n| n.vel != 100).collect();
    let first = key.played(&prog.list[0], &voices[0], &h, 0);
    let has = |t: i64, want: &[u8]| {
        let on = open_at(&notes, t);
        assert!(
            want.iter().all(|x| on.contains(x)),
            "{t} : {want:?} dans {on:?}"
        );
        assert!(open_at(&chords, t).iter().all(|x| want.contains(x)));
    };
    has(3 * S16, &first);
    // Le pad : ses notes, au plus pres de ce qui sonnait.
    let v = key.voice(&pad, None, &voices[0]);
    let held = key.played(&pad, &v, &h, 0);
    has(6 * S16 + SB, &held);
    has(10 * S16 - SB, &held);
    // Relache : rien, jusqu'a l'accord suivant.
    assert!(open_at(&chords, 12 * S16).is_empty());
    let second = key.played(&prog.list[1], &voices[1], &h, 0);
    has(17 * S16, &second);
    // La boucle passe sous l'accord tenu.
    for n in notes.iter().filter(|n| n.vel == 100 && n.on < 18 * S16) {
        let k = (n.on + 1) / S16;
        let c = match k {
            6..10 => pad,
            0..16 => prog.list[0],
            _ => prog.list[1],
        };
        let d = degs[(k % 16) as usize];
        let x = 12 * 5 + 9 + key.under(key.semi(d), &c, Follow::Key);
        assert_eq!(i32::from(n.pitch), x, "pas {k}");
    }
    // La touche : do mi sol (et sa basse), a sa force.
    let c = key.pads(Col::Triad)[2];
    let t = 18 * S16 + SB + 5 * SB;
    let mut want = key.played(&c, &key.voice(&c, None, &voices[1]), &h, 0);
    want.sort_unstable();
    assert_eq!(open_at(&notes, t), want);
    let hit = notes.iter().find(|n| n.on == 18 * S16 + SB).unwrap();
    assert_eq!(hit.vel, h.velocity(100.0 / 127.0));
    assert!(notes.iter().all(|n| n.off.is_some()));
    // L'histoire : quatre appuis ; le premier au sixieme seizieme.
    let said: HashMap<usize, f64> = text
        .lines()
        .filter_map(|l| {
            let (i, v) = l.strip_prefix("gmem ")?.split_once(" = ")?;
            Some((i.parse().ok()?, v.parse().ok()?))
        })
        .collect();
    let at = |k: usize| said[&(z + seq::Z_HITS + k)];
    assert_eq!(at(0), 4.0);
    assert_eq!((at(4), at(6)), (pad.pack(), -1.0));
    assert!((at(5) - 6.0).abs() < 0.01, "{}", at(5));
    assert_eq!(at(8), -1.0);
    assert_eq!((at(12), at(9)), (Chord::unpack(c.pack()).pack(), at(9)));
    assert_eq!(said[&(z + seq::Z_HELD)], 0.0 + pad.pack() + 1.0);
}

/// Un accord de la ligne qu'on ecoute sonne comme elle le joue, ses mains et
/// son renversement compris ; un rang qui n'y est pas ne joue rien.
#[test]
fn a_chosen_chord_is_heard_as_the_line_plays_it() {
    let Some(exe) = eelrun() else {
        eprintln!("eelrun absent (tools/eel_real/build.cmd) : seq_exact ne joue pas");
        return;
    };
    let mut list = vec![
        Chord::new(0, 0, 16),
        Chord::new(5, 1, 16),
        Chord::new(2, 0, 16).at_inv(Some(2)),
        Chord::new(6, 0, 16),
    ];
    list[3].spr = Some(cp_fxc::chords::Spread::Wide);
    let prog = Prog {
        on: true,
        follow: Follow::Key,
        list,
        hands: 0,
    };
    let (mut p, _, key) = loop_of(&mut Lcg(9), &prog);
    let h = Hands::default();
    p.set_hands(&h);
    let z = seq::zone(2);
    let voices = key.voices(&prog.list, &h);
    let mut lines = play_lines(&p, 12000.0, SB as u32, true);
    lines.push(format!("run {}", 4 * SB));
    let mut want = Vec::new();
    let mut count = 0;
    for i in [2usize, 0, 3, 7, 1] {
        for (v, f) in [(-1.0 - i as f64, 0.8), (-1.0, 0.0)] {
            let k = z + seq::Z_PADS + 2 + 2 * (count & 7);
            count += 1;
            lines.push(format!("gmem {k} {v} {f}"));
            lines.push(format!("gmem {} {count}", z + seq::Z_PADS));
            lines.push(format!("run {}", 4 * SB));
        }
        if let Some(c) = prog.list.get(i) {
            let mut n = key.played(c, &voices[i], &h, 0);
            n.sort_unstable();
            want.push(n);
        }
    }
    lines.push(format!(
        "gprint {} {}",
        z + seq::Z_HITS,
        z + seq::Z_HITS + 6
    ));
    lines.push("sent".into());
    let text = eel(&exe, "cells", &lines);
    let notes = notes_of(&text);
    let mut got: Vec<Vec<u8>> = Vec::new();
    let mut last = -1;
    for n in &notes {
        if n.on != last {
            got.push(Vec::new());
            last = n.on;
        }
        got.last_mut().unwrap().push(n.pitch);
    }
    got.iter_mut().for_each(|g| g.sort_unstable());
    assert_eq!(got, want);
    assert!(notes.iter().all(|n| n.off.is_some()));
    let by = format!("gmem {} = {}", z + seq::Z_HITS + 6, seq::BY_CELL);
    assert!(text.lines().any(|l| l.trim() == by), "{by}");
}

/// Les douze touches donnent les douze pads, dans chaque gamme et chaque
/// colonne.
#[test]
fn every_key_is_its_pad() {
    let Some(exe) = eelrun() else {
        eprintln!("eelrun absent (tools/eel_real/build.cmd) : seq_exact ne joue pas");
        return;
    };
    let z = seq::zone(2);
    const PAD: [usize; 12] = [0, 7, 1, 8, 2, 3, 9, 4, 10, 5, 11, 6];
    let mut n = 0;
    for scale in 0..16 {
        for (i, col) in Col::ALL.into_iter().enumerate() {
            let mut p = Pattern::defaults();
            p.set(at::SCALE, f64::from(scale));
            p.set(at::ROOT, f64::from((scale * 5) % 12));
            let mut lines = play_lines(&p, 12000.0, 100, false);
            lines.push(format!("set 251 {}", 1 + 8 * i));
            for k in 0..12 {
                lines.push(format!("note 0 {} 90", 60 + k));
                lines.push("run 100".into());
                lines.push(format!("gprint {}", z + seq::Z_HELD));
                lines.push(format!("off 0 {}", 60 + k));
                lines.push("run 100".into());
            }
            let text = eel(&exe, &format!("touches_{scale}_{i}"), &lines);
            let got: Vec<Chord> = text
                .lines()
                .filter_map(|l| l.strip_prefix("gmem ")?.split_once(" = ")?.1.parse().ok())
                .map(|v: f64| Chord::unpack(v - 1.0))
                .collect();
            let pads = p.key().pads(col);
            assert_eq!(got.len(), 12);
            for k in 0..12 {
                n += usize::from(got[k] == pads[PAD[k]]);
                assert_eq!(got[k], pads[PAD[k]], "gamme {scale}, {col:?}, touche {k}");
            }
        }
    }
    assert_eq!(n, 16 * 4 * 12);
}

/// LA GRILLE GLOBALE : la piste qui suit lit la grille a la DATE ou elle vaut
/// (la piste globale peut etre calculee en avance), prend sa tonalite, et la
/// piste globale ecrit ce que l'autre lit.
#[test]
fn a_track_follows_the_global_chords() {
    let Some(exe) = eelrun() else {
        eprintln!("eelrun absent (tools/eel_real/build.cmd) : seq_exact ne joue pas");
        return;
    };
    let mut g = Lcg(99);
    let own = Prog {
        on: true,
        follow: Follow::Key,
        list: vec![Chord::new(3, 0, 16)],
        hands: 0,
    };
    let (p, degs, _) = loop_of(&mut g, &own);
    let (a, b) = (random_prog(&mut g).list, random_prog(&mut g).list);
    // Re mineur puis mi mineur, dites par la case 7.
    let z = seq::zone(7);
    let entry = |k: usize, serial: u32, since: f64, org: i64, root: i32, l: &[Chord]| {
        let v: Vec<String> = l.iter().map(|c| c.pack().to_string()).collect();
        format!(
            "gmem {} {serial} {since} {org} {root} 2 {} {}",
            z + 16 + 24 * k,
            l.len(),
            v.join(" ")
        )
    };
    let mut lines: Vec<String> = ["srate 12000", "tempo 120", "play 0", "set 12 1"]
        .map(String::from)
        .to_vec();
    lines.push(format!("block {SB}"));
    lines.extend(set_lines(&p));
    lines.push("set 251 4".into());
    lines.push(entry(0, 1, -1e9, 0, 2, &a));
    lines.push(format!("gmem {} 0", z + 2));
    lines.push(format!("gmem {} 2 1", z));
    lines.push(format!("run {SB}"));
    lines.push(format!("gmem {} 7", seq::zone(2) + seq::Z_FOLLOW));
    lines.push(format!("run {SB}"));
    lines.push("trace 250".into());
    lines.push("play 1".into());
    lines.push("beat 0".into());
    lines.push(format!("run {}", 10 * S16));
    // La piste globale, en avance, a deja change au 20e seizieme (5 noires).
    lines.push(entry(1, 2, 5.0, 4, 4, &b));
    lines.push(format!("gmem {} 1", z + 2));
    lines.push(format!("gmem {} 4", z));
    lines.push(format!("run {}", 30 * S16));
    // Plus de grille globale : la sienne.
    lines.push(format!("gmem {} -1", seq::zone(2) + seq::Z_FOLLOW));
    lines.push(format!("run {}", 20 * S16));
    lines.push("sent".into());
    let text = eel(&exe, "globale", &lines);
    let sc = [0, 2, 3, 5, 7, 8, 10];
    let mut n = [0; 3];
    for j in notes_of(&text) {
        let k = (j.on + 1) / S16;
        let (which, list, org, root) = match k {
            0..20 => (0, &a, 0, 2),
            20..40 => (1, &b, 4, 4),
            _ => (2, &own.list, 0, 9),
        };
        let key = Key::new(root, &sc, false);
        let w = Prog {
            list: list.clone(),
            ..own.clone()
        };
        let at = (k - org).rem_euclid(i64::from(w.total())) as u32;
        let c = list[w.at(at).unwrap()];
        let d = degs[(k % 16) as usize];
        let x = 12 * 5 + root + key.under(key.semi(d), &c, Follow::Key);
        assert_eq!(i32::from(j.pitch), x, "pas {k} sous {c:?}");
        n[which] += 1;
    }
    assert_eq!(n, [20, 20, 20]);

    // Ce que la piste globale ecrit : sa grille, une modification a sa date,
    // et le pattern demande avant qu'il ne joue.
    let z = seq::zone(2);
    let mut lines: Vec<String> = ["srate 12000", "tempo 120", "play 0", "set 12 1"]
        .map(String::from)
        .to_vec();
    lines.push(format!("block {SB}"));
    lines.extend(set_lines(&p));
    lines.push("set 251 2".into());
    lines.push(format!("run {SB}"));
    lines.push(format!("set 223 {}", 4096 + 256 + 1));
    lines.push(format!("run {SB}"));
    let mut other = own.clone();
    other.list = b.clone();
    lines.extend(chord_lines(&other));
    lines.push(format!("run {}", 2 * SB));
    lines.push(format!("set 223 {}", 2 * 4096 + 256));
    lines.push("set 225 2".into());
    lines.push(format!("run {SB}"));
    lines.push("play 1".into());
    lines.push("beat 0".into());
    lines.push(format!("run {}", 6 * S16));
    let mut edit = own.clone();
    edit.list = a.clone();
    lines.extend(chord_lines(&edit));
    lines.push(format!("run {}", 2 * SB));
    let dump = |z: usize| {
        format!(
            "gprint {}",
            (0..136)
                .map(|k| (z + k).to_string())
                .collect::<Vec<_>>()
                .join(" ")
        )
    };
    lines.push(dump(z));
    lines.push(format!("set 223 {}", 3 * 4096 + 256 + 1));
    lines.push(format!("run {SB}"));
    lines.push(dump(z));
    let text = eel(&exe, "globale_dit", &lines);
    let all: Vec<f64> = text
        .lines()
        .filter_map(|l| l.strip_prefix("gmem ")?.split_once(" = ")?.1.parse().ok())
        .collect();
    let (one, two) = all.split_at(136);
    assert_eq!((one[0] as i64 % 2, one[1]), (0, 1.0));
    let last = &one[16 + 24 * one[2] as usize..][..24];
    let packs = |l: &[Chord]| l.iter().map(Chord::pack).collect::<Vec<_>>();
    assert_eq!((last[3], last[4], last[5]), (9.0, 2.0, a.len() as f64));
    assert_eq!(last[6..6 + a.len()], packs(&a));
    assert!((last[1] - 1.5).abs() < 0.05, "la date : {}", last[1]);
    // Le pattern 2, a la mesure suivante.
    assert_eq!(two[3], 1.0);
    let next = &two[112..];
    assert_eq!((next[1], next[5]), (4.0, b.len() as f64));
    assert_eq!(next[6..6 + b.len()], packs(&b));
}
