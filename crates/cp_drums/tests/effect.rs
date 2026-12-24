//! LES KITS DANS LE VRAI EFFET : chaque kit se fait dans un dossier neuf, le
//! vrai compilateur EEL2 (`eelrun`, `tools/eel_real`) charge ses seize sons
//! et joue le meme motif avec les reglages du preset. Mesures ici : les seize
//! sont lus, rien ne passe 0 dB, le motif sort aussi fort d'un kit a l'autre,
//! la charleston fermee coupe l'ouverte.
//!
//! Une planche : `%TEMP%/cp_drums_motif.png` (l'onde du motif, kit par kit).
//! eelrun absent (`tools/eel_real/build.cmd`) : le test le dit et passe.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use cp_drums::{KITS, Kit, Role, SR, files, measure, preset};
use cp_sampler::{P, PADS, param};

const KID: u32 = 4242;
/// La double croche a 120 battements par minute.
const STEP: usize = SR / 8;
/// La premiere note : les sons sont charges bien avant.
const T: usize = SR;

fn eelrun() -> Option<PathBuf> {
    let p = match std::env::var_os("EELRUN") {
        Some(p) => PathBuf::from(p),
        None => std::env::temp_dir().join("cp_eel_real").join("eelrun.exe"),
    };
    p.is_file().then_some(p)
}

/// Deux mesures ou tout passe : (double croche, place, force).
fn pattern() -> Vec<(usize, Role, u8)> {
    let mut v = Vec::new();
    for bar in [0, 16] {
        for s in [0, 7, 10] {
            v.push((bar + s, Role::Kick, 120));
        }
        for s in [4, 12] {
            v.push((bar + s, Role::Snare, 115));
        }
        for s in (0..16).step_by(2) {
            let open = s == 14;
            v.push((
                bar + s,
                if open { Role::OpenHat } else { Role::ClosedHat },
                100,
            ));
        }
        for s in [3, 9] {
            v.push((bar + s, Role::Shake, 90));
        }
    }
    v.extend([
        (0, Role::Crash, 110),
        (12, Role::Clap, 110),
        (15, Role::Backbeat, 90),
        (6, Role::Rim, 100),
        (17, Role::Low, 100),
        (19, Role::Bell, 100),
        (21, Role::PedalHat, 100),
        (25, Role::Ride, 100),
        (28, Role::HighTom, 110),
        (29, Role::MidTom, 110),
        (30, Role::LowTom, 115),
    ]);
    v
}

/// Les sons du kit dans un dossier `Data` neuf, comme le module les pose.
fn data(kit: &Kit) -> PathBuf {
    let d = std::env::temp_dir()
        .join(format!("cp_drums_effet_{}", std::process::id()))
        .join(kit.name)
        .join("Data");
    std::fs::create_dir_all(d.join(files::DIR)).unwrap();
    let all: Vec<usize> = (0..PADS).collect();
    if kit.make.is_some() {
        files::ensure(&d, kit, &all).unwrap();
    } else {
        files::install(Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/kits")), &d).unwrap();
    }
    let pr = preset(kit);
    let mut k = cp_sampler::Kit::new(KID);
    k.pads = pr.pads;
    std::fs::write(
        d.join("CP_Studio")
            .join("sampler")
            .join(format!("{KID}.txt")),
        k.mailbox(0),
    )
    .unwrap();
    d
}

/// Joue des notes dans l'effet ; rend (gauche, droite), a partir de `T`, et
/// les masques charges et en erreur.
fn play(
    run: &Path,
    kit: &Kit,
    d: &Path,
    notes: &[(usize, Role, u8)],
) -> (Vec<f32>, Vec<f32>, [u32; 2]) {
    let pr = preset(kit);
    let mut s = format!(
        "srate {SR}\nblock 512\ndata {}/\nset 1 {KID}\n",
        d.display()
    );
    for (i, pad) in pr.pads.iter().enumerate() {
        for p in P::ALL {
            writeln!(s, "set {} {}", p.index(i) + 1, pad.get(p)).unwrap();
        }
    }
    writeln!(s, "set {} 1\nrun {}", param::REV + 1, T - 512).unwrap();
    writeln!(s, "print {} {}", param::LOADED + 1, param::ERRORS + 1).unwrap();
    for (step, role, vel) in notes {
        writeln!(s, "note {} {} {vel}", T + step * STEP, 36 + role.pad()).unwrap();
    }
    let end = notes.iter().map(|n| n.0).max().unwrap_or(0) + 12;
    let out = d.join("out.raw");
    writeln!(s, "run {}\ndump {} 2", end * STEP, out.display()).unwrap();
    let scen = d.join("scenario.txt");
    std::fs::write(&scen, s).unwrap();
    let jsfx = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../cp_module/src/cp_sampler.jsfx"
    );
    let o = Command::new(run)
        .args([Path::new(jsfx), &scen])
        .current_dir(d)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&o.stdout);
    assert!(text.contains("ok frames"), "{} : {text}", kit.name);
    let slider = |n: usize| {
        text.lines()
            .find_map(|l| l.strip_prefix(&format!("slider {n} = ")))
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(-1.0) as u32
    };
    let raw: Vec<f32> = std::fs::read(&out)
        .unwrap()
        .chunks_exact(8)
        .map(|b| f64::from_le_bytes(b.try_into().unwrap()) as f32)
        .collect();
    let side = |k: usize| {
        raw.iter()
            .skip(2 * T + k)
            .step_by(2)
            .copied()
            .collect::<Vec<f32>>()
    };
    (
        side(0),
        side(1),
        [slider(param::LOADED + 1), slider(param::ERRORS + 1)],
    )
}

/// L'energie moyenne d'une tranche, en dB.
fn level(x: &[f32]) -> f64 {
    let e = x.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / x.len().max(1) as f64;
    10.0 * e.max(1e-12).log10()
}

#[test]
fn le_meme_motif_sur_chaque_kit() {
    let Some(run) = eelrun() else {
        eprintln!("eelrun introuvable (tools/eel_real/build.cmd) : essai passe");
        return;
    };
    let mut waves = Vec::new();
    let mut loud = Vec::new();
    for kit in &KITS {
        let d = data(kit);
        let (l, r, [loaded, errors]) = play(&run, kit, &d, &pattern());
        assert_eq!((loaded, errors), (0xFFFF, 0), "{}", kit.name);
        let peak = measure::db(measure::peak(&l).max(measure::peak(&r)));
        let lufs =
            10.0 * ((10f64.powf(level(&l) / 10.0) + 10f64.powf(level(&r) / 10.0)) / 2.0).log10();
        println!(
            "{:11} crete {peak:5.1} dB   moyenne {lufs:5.1} dB",
            kit.name
        );
        assert!(peak < 0.0, "{} : {peak}", kit.name);
        loud.push(lufs);

        // L'ouverte, seule puis coupee par la fermee une double croche apres.
        let open = [(0, Role::OpenHat, 110)];
        let cut = [(0, Role::OpenHat, 110), (1, Role::ClosedHat, 1)];
        let (a, _, _) = play(&run, kit, &d, &open);
        let (b, _, _) = play(&run, kit, &d, &cut);
        // De 15 a 40 ms apres la fermee (frappee a peine : elle ne masque rien).
        let w = STEP + SR * 15 / 1000..STEP + SR * 40 / 1000;
        let (long, short) = (level(&a[w.clone()]), level(&b[w]));
        println!("            ouverte {long:5.1} dB, coupee {short:5.1} dB");
        if long > -60.0 {
            assert!(
                short < long - 12.0,
                "{} : {long:.1} -> {short:.1}",
                kit.name
            );
        }
        waves.push((kit.name, l));
    }
    let (lo, hi) = loud
        .iter()
        .fold((0.0f64, -99.0f64), |(a, b), v| (a.min(*v), b.max(*v)));
    println!("ecart des moyennes : {:.1} dB", hi - lo);
    draw(&waves);
}

fn draw(waves: &[(&str, Vec<f32>)]) {
    use cp_gfx::text::{Font, TextCache};
    use cp_gfx::{Canvas, Color, Scratch, Surface, png};
    let (w, row) = (1400, 90);
    let mut s = Surface::new(w, row * waves.len() as i32);
    s.px.fill(0xFF16_161A);
    let len = waves.iter().map(|x| x.1.len()).max().unwrap_or(1);
    for (i, (_, x)) in waves.iter().enumerate() {
        let y0 = i as i32 * row;
        for c in 0..w {
            let at = |c: i32| (c as usize * len / w as usize).min(x.len());
            let (lo, hi) = x[at(c)..at(c + 1)]
                .iter()
                .fold((0f32, 0f32), |(l, h), v| (l.min(*v), h.max(*v)));
            let mid = (row / 2) as f32;
            for y in (mid - hi * mid) as i32..=(mid - lo * mid) as i32 {
                s.px[((y0 + y.clamp(0, row - 1)) * w + c) as usize] = 0xFF8F_B8D8;
            }
        }
    }
    let mut k = Scratch::default();
    let mut t = TextCache::new(Box::new(cp_sys::font::GdiGlyphs::new(&["Segoe UI"])));
    let mut cv = Canvas::new(&mut s, &mut k);
    let white = Color {
        r: 235,
        g: 235,
        b: 238,
        a: 255,
    };
    for (i, (name, _)) in waves.iter().enumerate() {
        t.draw(
            &mut cv,
            Font::new(0, 12, 600),
            6.0,
            (i as i32 * row + 14) as f32,
            name,
            white,
        );
    }
    std::fs::write(
        std::env::temp_dir().join("cp_drums_motif.png"),
        png::encode(&s),
    )
    .unwrap();
}
