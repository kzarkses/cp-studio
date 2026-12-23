//! LES CLICS DU CP SAMPLER : deux sinus graves tenus par des pads, joues par
//! le vrai compilateur EEL2 (`eelrun`, `tools/eel_real`). Chaque geste a son
//! cas : refrapper un pad, voler une voix, l'etouffement, un relacher a zero,
//! une chute a zero, un depart au milieu du son, tous les reglages qui
//! bougent, un autre son charge pendant que le pad joue.
//!
//! LA MESURE. Une derivee seconde : un sinus de 110 Hz n'en a presque pas
//! (0,0001), une marche de hauteur h en vaut h. Au-dela de 0,0053 fois le
//! niveau (-50 dB au-dessus de 10 kHz, le plancher du banc des effets), le
//! geste clique, et le tableau le dit.
//!
//! eelrun absent (`tools/eel_real/build.cmd`) : le test le dit et passe.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

const SR: usize = 48000;
/// La derivee seconde, rapportee a la crete du cas.
const LIMIT: f64 = 0.0053;

fn eelrun() -> Option<PathBuf> {
    let p = match std::env::var_os("EELRUN") {
        Some(p) => PathBuf::from(p),
        None => std::env::temp_dir().join("cp_eel_real").join("eelrun.exe"),
    };
    p.is_file().then_some(p)
}

/// Deux secondes de sinus, mono, flottant 32 bits, au depart et a la fin en
/// douceur (20 ms) : ses bords ne cliquent pas d'eux-memes.
fn wav(path: &Path, hz: f64) {
    let n = 2 * SR;
    let mut data = Vec::with_capacity(n * 4);
    for i in 0..n {
        let edge = (i.min(n - 1 - i) as f64 / (0.02 * SR as f64)).min(1.0);
        let e = 0.5 - 0.5 * (std::f64::consts::PI * edge).cos();
        let x = 0.5 * e * (std::f64::consts::TAU * hz * i as f64 / SR as f64).sin();
        data.extend_from_slice(&(x as f32).to_le_bytes());
    }
    let mut b = Vec::new();
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&3u16.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&(SR as u32).to_le_bytes());
    b.extend_from_slice(&(4 * SR as u32).to_le_bytes());
    b.extend_from_slice(&4u16.to_le_bytes());
    b.extend_from_slice(&32u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&(data.len() as u32).to_le_bytes());
    b.extend_from_slice(&data);
    std::fs::write(path, b).unwrap();
}

/// Le reglage `k` (0..14) du pad `p` : son curseur.
fn s(p: usize, k: usize) -> usize {
    5 + p * 15 + k
}

/// Un cas : son nom, son scenario (la premiere note tombe a 8192).
fn cases() -> Vec<(&'static str, String)> {
    let t = 8192;
    let mut v: Vec<(&'static str, String)> = Vec::new();
    let mut add = |name, text: String| v.push((name, text));
    let notes = |n: usize, gap: usize, key: &dyn Fn(usize) -> usize, vel: usize| -> String {
        (0..n).fold(String::new(), |mut a, i| {
            let _ = writeln!(a, "note {} {} {vel}", t + i * gap, key(i));
            a
        })
    };
    add("une note", notes(1, 1, &|_| 36, 100) + "run 48000\n");
    add(
        "le meme pad refrappe",
        notes(12, 1777, &|_| 36, 40) + "run 48000\n",
    );
    add(
        "voix volees (60 notes)",
        notes(60, 211, &|i| 36 + i % 2, 6) + "run 48000\n",
    );
    add(
        "voix volees, longs relachers",
        format!("set {} 2\nset {} 9000\n", s(0, 14), s(0, 11))
            + &(0..60).fold(String::new(), |mut a, i| {
                let at = t + i * 211;
                let _ = writeln!(a, "note {at} 36 6\noff {} 36", at + 150);
                a
            })
            + "run 48000\n",
    );
    add(
        "etouffement",
        format!("set {} 1\nset {} 1\n", s(0, 12), s(1, 12))
            + &notes(12, 1777, &|i| 36 + i % 2, 100)
            + "run 48000\n",
    );
    add(
        "relacher a zero",
        format!(
            "set {} 2\nset {} 0\nnote {t} 36 100\noff {} 36\nrun 24000\n",
            s(0, 14),
            s(0, 11),
            t + 3021
        ),
    );
    add(
        "chute a zero, palier 0,2",
        format!(
            "set {} 20\nset {} 0\nset {} 0.2\nnote {t} 36 100\nrun 24000\n",
            s(0, 8),
            s(0, 9),
            s(0, 10)
        ),
    );
    add(
        "depart au milieu",
        format!("set {} 0.3137\nnote {t} 36 100\nrun 90000\n", s(0, 6)),
    );
    add(
        "a l'envers, depuis le milieu",
        format!(
            "set {} 1\nset {} 0.6121\nnote {t} 36 100\nrun 90000\n",
            s(0, 14),
            s(0, 7)
        ),
    );
    let mut moves = format!("note {t} 36 60\nrun {}\n", t + 1000);
    let ends = [
        (0.0, 30.0),
        (30.0, 127.0),
        (24.0, 60.0),
        (-60.0, 12.0),
        (-1.0, 1.0),
        (-48.0, 48.0),
        (0.0, 0.9),
        (0.1, 1.0),
        (0.0, 2000.0),
        (0.0, 9000.0),
        (0.0, 1.0),
        (0.0, 9000.0),
        (0.0, 3.0),
        (0.0, 3.0),
        (0.0, 16.0),
    ];
    for (k, (lo, hi)) in ends.iter().enumerate() {
        let _ = writeln!(
            moves,
            "set {} {hi}\nrun 1024\nset {} {lo}\nrun 1024",
            s(0, k),
            s(0, k)
        );
    }
    moves += "set 4 -60\nrun 1024\nset 4 6\nrun 12000\n";
    add("tous les reglages bougent", moves);
    add(
        "un autre son charge",
        format!(
            "note {t} 36 100\nrun {}\nset 1 902\nset 2 2\nrun 2048\nnote {} 36 100\nrun 24000\n",
            t + 4099,
            t + 12000
        ),
    );
    add(
        "le pad se vide",
        format!(
            "note {t} 36 100\nrun {}\nset 1 903\nset 2 2\nrun 24000\n",
            t + 4099
        ),
    );
    add(
        "tout couper (CC 120)",
        format!("note {t} 36 100\ncc {} 120 0\nrun 24000\n", t + 4099),
    );
    v
}

#[test]
fn no_gesture_of_the_sampler_clicks() {
    let Some(exe) = eelrun() else {
        println!("eelrun absent (tools/eel_real/build.cmd) : le Sampler n'est pas juge");
        return;
    };
    let jsfx = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../cp_module/src/cp_sampler.jsfx"
    );
    let root = std::env::temp_dir().join(format!("cp_sampler_clic_{}", std::process::id()));
    let boxes = root.join("CP_Studio").join("sampler");
    std::fs::create_dir_all(&boxes).unwrap();
    let mut files: Vec<PathBuf> = Vec::new();
    let mut file = |p: PathBuf| {
        files.push(p.clone());
        p
    };
    let (a, b) = (file(root.join("a.wav")), file(root.join("b.wav")));
    wav(&a, 110.0);
    wav(&b, 77.0);
    let mailbox = |pads: &[&Path]| {
        pads.iter()
            .enumerate()
            .fold(String::new(), |mut t, (i, p)| {
                let _ = writeln!(t, "{i} {}", p.display());
                t
            })
    };
    for (kit, pads) in [
        (901, vec![a.as_path(), b.as_path()]),
        (902, vec![b.as_path(), a.as_path()]),
        (903, vec![]),
    ] {
        std::fs::write(file(boxes.join(format!("{kit}.txt"))), mailbox(&pads)).unwrap();
    }
    let (dump, sc) = (file(root.join("son.f64")), file(root.join("jeu.txt")));
    let mut table = String::from("  derivee seconde / crete   trame  bloc  geste\n");
    let mut bad = 0;
    for block in [128, 512] {
        for (name, text) in cases() {
            let text = format!(
                "srate {SR}\nblock {block}\ndata {}{}\ndump {} 2\nset 1 901\nset 2 1\nrun 4096\n{text}",
                root.display(),
                std::path::MAIN_SEPARATOR,
                dump.display()
            );
            std::fs::write(&sc, text).unwrap();
            let out = Command::new(&exe)
                .arg(jsfx)
                .arg(&sc)
                .current_dir(&root)
                .output()
                .expect("eelrun");
            let said = String::from_utf8_lossy(&out.stdout);
            assert!(said.contains("ok frames"), "{name} : {said}");
            let y: Vec<f64> = std::fs::read(&dump)
                .unwrap()
                .chunks_exact(16)
                .map(|c| f64::from_le_bytes(c[..8].try_into().unwrap()))
                .collect();
            let top = y.iter().fold(0.0f64, |m, v| m.max(v.abs()));
            assert!(top > 0.02, "{name} : le pad ne joue pas ({top})");
            let (d, at) = y
                .windows(3)
                .enumerate()
                .map(|(i, w)| ((w[2] - 2.0 * w[1] + w[0]).abs(), i))
                .fold((0.0, 0), |m, x| if x.0 > m.0 { x } else { m });
            // Un depart au milieu garde l'attaque du son : une cassure de
            // pente y reste (trois fois le plancher), jamais une marche.
            let cut = name.contains("milieu");
            let r = d / top / if cut { 3.0 } else { 1.0 };
            bad += usize::from(r > LIMIT);
            let mark = if r > LIMIT { "CLIC" } else { "    " };
            let _ = writeln!(table, "{mark} {r:.5}  {at:8}  {block:4}  {name}");
        }
    }
    for f in &files {
        let _ = std::fs::remove_file(f);
    }
    for d in [boxes.clone(), root.join("CP_Studio"), root] {
        let _ = std::fs::remove_dir(d);
    }
    println!("{table}");
    assert_eq!(bad, 0, "des gestes du Sampler cliquent :\n{table}");
}
