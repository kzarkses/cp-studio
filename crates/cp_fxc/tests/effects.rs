//! CE QUE FONT LES EFFETS MAISON, joue par le vrai compilateur EEL2
//! (`eelrun`, comme `clicks.rs`) : le Shaper garde son volume et se tait dans
//! le silence, l'echelle a la pente qu'elle affiche et chante sans s'emballer,
//! le filtre non lineaire plie autant une source douce qu'une forte, le
//! Disperser deplace l'energie sans en changer la quantite.
//!
//! eelrun absent, ces tests le disent et passent.

use std::fmt::Write as _;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use cp_fxc::house::Kind;

const SR: f64 = 48000.0;

fn eelrun() -> Option<PathBuf> {
    let p = match std::env::var_os("EELRUN") {
        Some(p) => PathBuf::from(p),
        None => std::env::temp_dir().join("cp_eel_real").join("eelrun.exe"),
    };
    let there = p.is_file();
    if !there {
        println!("eelrun absent (tools/eel_real/build.cmd) : cet essai ne juge rien");
    }
    there.then_some(p)
}

/// Les fichiers d'un essai ; ils s'effacent un par un, meme s'il echoue.
struct Files(Vec<PathBuf>);

impl Drop for Files {
    fn drop(&mut self) {
        for f in &self.0 {
            let _ = std::fs::remove_file(f);
        }
    }
}

/// Fait traverser un effet a un son (le meme des deux cotes) ; `sets` : les
/// curseurs (1-base) qui ne sont pas a leur defaut. Rend le cote gauche.
fn play(exe: &PathBuf, k: Kind, sets: &[(usize, f64)], x: &[f64]) -> Vec<f64> {
    static N: AtomicUsize = AtomicUsize::new(0);
    let tag = format!(
        "cp_fxc_fait_{}_{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    );
    let at = |ext: &str| std::env::temp_dir().join(format!("{tag}.{ext}"));
    let f = Files(vec![at("jsfx"), at("in"), at("out"), at("txt")]);
    std::fs::write(&f.0[0], k.text()).unwrap();
    let bytes: Vec<u8> = x
        .iter()
        .flat_map(|v| [v.to_le_bytes(), v.to_le_bytes()].concat())
        .collect();
    std::fs::write(&f.0[1], bytes).unwrap();
    let mut t = format!("srate {SR}\nblock 256\ninput {} 2\n", f.0[1].display());
    for s in k.sliders() {
        let v = sets.iter().find(|(n, _)| *n == s.n).map_or(s.def, |s| s.1);
        let _ = writeln!(t, "set {} {v:.9}", s.n);
    }
    let _ = write!(t, "run {}\ndump {} 2\n", x.len(), f.0[2].display());
    std::fs::write(&f.0[3], t).unwrap();
    let out = Command::new(exe)
        .arg(&f.0[0])
        .arg(&f.0[3])
        .output()
        .expect("eelrun");
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(!said.contains("ERREUR"), "{} : {said}", k.spec().title);
    let y: Vec<f64> = std::fs::read(&f.0[2])
        .unwrap()
        .chunks_exact(16)
        .map(|c| f64::from_le_bytes(c[..8].try_into().unwrap()))
        .collect();
    assert!(y.len() >= x.len() && y.iter().all(|v| v.is_finite()));
    y[..x.len()].to_vec()
}

fn rms(x: &[f64]) -> f64 {
    (x.iter().map(|v| v * v).sum::<f64>() / x.len().max(1) as f64).sqrt()
}

fn db(v: f64) -> f64 {
    20.0 * v.max(1e-12).log10()
}

fn peak(x: &[f64]) -> f64 {
    x.iter().fold(0.0, |a, v| a.max(v.abs()))
}

/// Des sinus (frequence, crete), pendant `s` secondes.
fn tones(f: &[(f64, f64)], s: f64) -> Vec<f64> {
    (0..(s * SR) as usize)
        .map(|i| {
            let t = std::f64::consts::TAU * i as f64 / SR;
            f.iter().map(|(f, a)| a * (f * t).sin()).sum()
        })
        .collect()
}

const CHORD: [(f64, f64); 4] = [(110.0, 0.2), (277.0, 0.15), (659.0, 0.1), (1760.0, 0.05)];

/// La seconde moitie : le suiveur de crete s'est pose.
fn late(x: &[f64]) -> &[f64] {
    &x[x.len() / 2..]
}

/// L'ecart (dB) entre deux sons, rapporte au premier.
fn gap(a: &[f64], b: &[f64]) -> f64 {
    let d: Vec<f64> = a.iter().zip(b).map(|(a, b)| a - b).collect();
    db(rms(&d) / rms(a))
}

#[test]
fn the_shaper_keeps_its_volume_and_its_silence() {
    let Some(exe) = eelrun() else { return };
    let x = tones(&CHORD, 1.5);
    let k = Kind::Shaper;
    let mut seen: Vec<Vec<f64>> = Vec::new();
    for shape in 0..6 {
        for drive in [0.0, 12.0, 36.0] {
            let y = play(&exe, k, &[(1, drive), (2, f64::from(shape))], &x);
            let v = db(rms(late(&y)) / rms(late(&x)));
            assert!(v.abs() < 2.5, "forme {shape}, drive {drive} : {v:.1} dB");
            if drive == 12.0 {
                seen.push(late(&y).to_vec());
            }
        }
    }
    for (i, a) in seen.iter().enumerate() {
        for (j, b) in seen.iter().enumerate().skip(i + 1) {
            assert!(gap(a, b) > -25.0, "formes {i} et {j}, le meme son");
        }
    }
    // Un repos decale ne s'entend pas : le silence reste un silence.
    let none = vec![0.0; 24000];
    for shape in 0..6 {
        let y = play(
            &exe,
            k,
            &[(1, 36.0), (2, f64::from(shape)), (3, 100.0)],
            &none,
        );
        assert!(peak(&y) < 1e-9, "forme {shape} : {}", peak(&y));
    }
    // Une source douce se plie autant qu'une forte.
    let soft: Vec<f64> = x.iter().map(|v| v * 0.05).collect();
    let (a, b) = (play(&exe, k, &[], &x), play(&exe, k, &[], &soft));
    let b: Vec<f64> = b.iter().map(|v| v * 20.0).collect();
    assert!(gap(late(&a), late(&b)) < -20.0);
}

#[test]
fn the_ladder_has_its_slope_and_sings_without_running_away() {
    let Some(exe) = eelrun() else { return };
    let k = Kind::Ladder;
    // A la coupure, 3 dB par pole, et la pente affichee deux octaves plus haut.
    let at = |f: f64, slope: f64| {
        // Rapportee a l'echelle ouverte : la saturation compte des deux cotes.
        let sets = |c: f64| [(1, c), (2, 0.0), (3, 0.0), (5, slope)];
        let x = tones(&[(f, 0.02)], 1.0);
        let y = play(&exe, k, &sets(1000.0), &x);
        let full = play(&exe, k, &sets(20000.0), &x);
        db(rms(late(&y)) / rms(late(&full)))
    };
    for (slope, poles) in [(6.0, 1.0), (12.0, 2.0), (18.0, 3.0), (24.0, 4.0)] {
        let v = at(1000.0, slope);
        assert!((v + 3.0 * poles).abs() < 1.2, "{slope} dB/oct : {v:.1} dB");
        let v = at(4000.0, slope);
        assert!((v + 12.3 * poles).abs() < 2.0, "{slope} dB/oct : {v:.1} dB");
    }
    // A fond, elle chante a sa coupure, puis meurt avec le son.
    let mut x = tones(&[(110.0, 0.3)], 1.0);
    x.resize(5 * SR as usize, 0.0);
    for drive in [0.0, 30.0] {
        let y = play(&exe, k, &[(1, 1000.0), (2, 100.0), (3, drive)], &x);
        assert!(peak(&y) < 1.0, "drive {drive} : {}", peak(&y));
        let z = &y[(1.2 * SR) as usize..(1.4 * SR) as usize];
        assert!(db(rms(z)) > -45.0, "drive {drive} : {:.1} dB", db(rms(z)));
        let up = z.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
        let f = up as f64 / 0.2;
        assert!((f - 1000.0).abs() < 60.0, "drive {drive} : {f} Hz");
        let end = rms(&y[(4.5 * SR) as usize..]);
        assert!(db(end) < -70.0, "drive {drive} : {:.1} dB", db(end));
    }
}

#[test]
fn the_nonlinear_filter_folds_a_soft_sound_as_a_loud_one() {
    let Some(exe) = eelrun() else { return };
    let k = Kind::NonlinFilter;
    let x = tones(&CHORD, 1.5);
    let soft: Vec<f64> = x.iter().map(|v| v * 0.05).collect();
    let mut seen: Vec<Vec<f64>> = Vec::new();
    for ch in 0..4 {
        let sets = [(2, 60.0), (3, 18.0), (5, f64::from(ch))];
        let (a, b) = (play(&exe, k, &sets, &x), play(&exe, k, &sets, &soft));
        let b: Vec<f64> = b.iter().map(|v| v * 20.0).collect();
        let g = gap(late(&a), late(&b));
        assert!(g < -20.0, "caractere {ch} : {g:.1} dB");
        let v = db(rms(late(&a)) / rms(late(&x)));
        assert!(v.abs() < 5.0, "caractere {ch} : {v:.1} dB");
        seen.push(late(&a).to_vec());
        // Tout a fond, a chaque type : borne.
        for ty in 0..4 {
            let sets = [
                (1, 20000.0),
                (2, 100.0),
                (3, 36.0),
                (4, f64::from(ty)),
                (5, f64::from(ch)),
            ];
            let p = peak(&play(&exe, k, &sets, &x));
            assert!(p < 1.6, "caractere {ch}, type {ty} : {p}");
        }
    }
    for (i, a) in seen.iter().enumerate() {
        for (j, b) in seen.iter().enumerate().skip(i + 1) {
            assert!(gap(a, b) > -20.0, "caracteres {i} et {j}, le meme son");
        }
    }
    // Les types : le grave passe en LP, pas en HP ; l'aigu, l'inverse.
    let at = |f: f64, ty: f64| {
        let x = tones(&[(f, 0.2)], 1.0);
        let y = play(&exe, k, &[(1, 900.0), (2, 0.0), (3, 0.0), (4, ty)], &x);
        db(rms(late(&y)) / rms(late(&x)))
    };
    assert!(at(100.0, 0.0) > -2.0 && at(100.0, 2.0) < -25.0);
    assert!(at(8000.0, 0.0) < -25.0 && at(8000.0, 2.0) > -2.0);
}

#[test]
fn the_disperser_moves_the_energy_and_keeps_it() {
    let Some(exe) = eelrun() else { return };
    let mut x = vec![0.0; 2 * SR as usize];
    x[1000] = 0.5;
    // Ou l'energie se trouve, en moyenne (ms apres l'impulsion).
    let run = |amount: f64| {
        let y = play(&exe, Kind::Disperser, &[(1, 500.0), (2, amount)], &x);
        let e: f64 = y.iter().map(|v| v * v).sum();
        let at: f64 = y.iter().enumerate().map(|(i, v)| i as f64 * v * v).sum();
        (e / 0.25, (at / e - 1000.0) / SR * 1000.0)
    };
    let mut last = -1.0;
    for amount in [0.0, 3.3, 8.0, 16.0, 32.0] {
        let (e, ms) = run(amount);
        assert!(
            (10.0 * e.log10()).abs() < 0.01,
            "{amount} etages : {e} fois l'energie"
        );
        assert!(ms > last, "{amount} etages : {ms:.3} ms apres {last:.3}");
        last = ms;
    }
    let (_, none) = run(0.0);
    assert!(none.abs() < 1e-6, "sans etage, le son passe : {none} ms");
}
