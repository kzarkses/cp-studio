//! MUSICAL RESTE DANS LA GAMME, mesure sur les vrais JSFX (`eelrun`, comme
//! `effects.rs`) : c'est cette mesure, pas un avis, qui dit quels effets sont
//! Musical (`cp_fxc::rollfx::kinds`) et jusqu'ou chacun va
//! (`cp_fxc::rollfx::tuned`).
//!
//! Trois sons tenus de do majeur (une phrase de notes seules, un accord de
//! trois notes, un accord de quatre) traversent l'effet, ses boutons tires
//! comme un lot Musical les tire. Par fenetres de 170 ms, les pics du spectre
//! qui ne sont ni une note de la gamme, ni un harmonique d'une note jouee (a
//! 45 centiemes ou 9 Hz pres) sont HORS de la gamme ; ce qu'on lit est leur part de
//! l'energie, moins celle du son sec. Les fenetres courtes laissent passer un
//! gate ou un tremolo (leur battement n'est pas une fausse note), pas une
//! porteuse, un glissando ni une intermodulation.
//!
//! eelrun absent, ces tests le disent et passent. La table entiere :
//! `cargo test -p cp_fxc --test in_key -- --ignored --nocapture`.

use std::f64::consts::TAU;
use std::fmt::Write as _;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use cp_fxc::house::{self, Kind};
use cp_fxc::model::{Track, pkey, split_pkey};
use cp_fxc::roll::{Rng, Settings};
use cp_fxc::rollall::{self, Area, Cand, Ctx, Law, Mode, World};
use cp_fxc::rollfx;
use cp_fxc::rollkind::RollKind;
use cp_fxc::rollsafe::Safe;

const SR: f64 = 48000.0;
/// La duree de chaque son (secondes).
const LONG: f64 = 1.6;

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

/// Fait traverser l'effet `k`, curseurs `v` (bruts, dans l'ordre), a un son ;
/// le transport joue a 120. Rend la somme des deux cotes.
fn play(exe: &PathBuf, k: Kind, v: &[f64], x: &[f64]) -> Vec<f64> {
    static N: AtomicUsize = AtomicUsize::new(0);
    let tag = format!(
        "cp_fxc_gamme_{}_{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    );
    let at = |ext: &str| std::env::temp_dir().join(format!("{tag}.{ext}"));
    let f = Files(vec![at("jsfx"), at("in"), at("out"), at("txt")]);
    // (L'ecran de l'effet demande REAPER : il ne s'entend pas.)
    let text = k.text().split("\n@gfx").next().unwrap_or_default();
    std::fs::write(&f.0[0], text).unwrap();
    let bytes: Vec<u8> = x
        .iter()
        .flat_map(|v| [v.to_le_bytes(), v.to_le_bytes()].concat())
        .collect();
    std::fs::write(&f.0[1], bytes).unwrap();
    let mut t = format!(
        "srate {SR}\nblock 256\ntempo 120\nplay 1\nbeat 0\ninput {} 2\n",
        f.0[1].display()
    );
    for (s, v) in k.sliders().iter().zip(v) {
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
    let side = |c: &[u8]| f64::from_le_bytes(c.try_into().unwrap());
    let y: Vec<f64> = std::fs::read(&f.0[2])
        .unwrap()
        .chunks_exact(16)
        .map(|c| (side(&c[..8]) + side(&c[8..])) / 2.0)
        .collect();
    assert!(y.len() >= x.len() && y.iter().all(|v| v.is_finite()));
    y[..x.len()].to_vec()
}

fn hz(m: i32) -> f64 {
    440.0 * ((f64::from(m) - 69.0) / 12.0).exp2()
}

/// Des notes tenues ensemble, huit harmoniques chacune, pendant `s` secondes.
fn notes(l: &[i32], s: f64) -> Vec<f64> {
    let n = (s * SR) as usize;
    let edge = 0.008 * SR;
    (0..n)
        .map(|i| {
            let t = TAU * i as f64 / SR;
            let env = (i as f64 / edge).min((n - i) as f64 / edge).min(1.0);
            let one = |m: &i32| -> f64 {
                (1..=8)
                    .map(f64::from)
                    .map(|h| (h * hz(*m) * t + h * f64::from(*m)).sin() / h)
                    .sum()
            };
            env * 0.3 / (l.len() as f64).sqrt() * l.iter().map(one).sum::<f64>()
        })
        .collect()
}

/// Les sons d'essai, et les notes qu'on y entend.
fn sounds() -> Vec<(Vec<f64>, Vec<i32>)> {
    // Seules : sol, la, si, fa (le si et le fa, les deux notes que
    // presque toute transposition fait sortir de la gamme).
    let line = [67, 69, 71, 65];
    let x = line.iter().flat_map(|m| notes(&[*m], LONG / 4.0)).collect();
    vec![
        (x, line.to_vec()),
        (notes(&[60, 64, 67], LONG), vec![60, 64, 67]),
        (notes(&[67, 71, 74, 77], LONG), vec![67, 71, 74, 77]),
    ]
}

const WIN: usize = 8192;
/// Les raies d'un gate ou d'un tremolo (1/16 a 120 : 8 Hz) sont a cette
/// distance d'un harmonique : un rythme, pas une fausse note.
const BEAT: f64 = 9.0;

/// Le module du spectre d'une fenetre de Hann.
fn spectrum(x: &[f64]) -> Vec<f64> {
    let n = WIN;
    let mut re: Vec<f64> = (0..n)
        .map(|i| x[i] * (0.5 - 0.5 * (TAU * i as f64 / n as f64).cos()))
        .collect();
    let mut im = vec![0.0; n];
    let bits = n.trailing_zeros();
    for i in 0..n {
        let j = (i as u32).reverse_bits() as usize >> (32 - bits);
        if j > i {
            re.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let half = len / 2;
        for k in 0..half {
            let (s, c) = (-TAU * k as f64 / len as f64).sin_cos();
            for a in (k..n).step_by(len) {
                let b = a + half;
                let (tr, ti) = (re[b] * c - im[b] * s, re[b] * s + im[b] * c);
                (re[b], im[b]) = (re[a] - tr, im[a] - ti);
                (re[a], im[a]) = (re[a] + tr, im[a] + ti);
            }
        }
        len *= 2;
    }
    (0..n / 2).map(|i| re[i].hypot(im[i])).collect()
}

/// L'energie des pics hors de la gamme, et de tous : ils comptent de 90 Hz a
/// 5 kHz, a moins de 30 dB du plus fort de leur fenetre.
fn off(x: &[f64], played: &[i32]) -> (f64, f64) {
    let ctx = Ctx::default();
    let fine = |f: f64| {
        let m = 69.0 + 12.0 * (f / 440.0).log2();
        let near = m.round() as i32;
        let scale =
            (near - 1..=near + 1).any(|n| ctx.in_scale(n, true) && (m - f64::from(n)).abs() < 0.45);
        scale
            || played.iter().any(|p| {
                let h = (f / hz(*p)).round().clamp(1.0, 24.0);
                let at = h * hz(*p);
                (12.0 * (f / at).log2()).abs() < 0.45 || (f - at).abs() < BEAT
            })
    };
    let (mut out, mut all) = (0.0, 0.0);
    for w in (0..x.len().saturating_sub(WIN)).step_by(WIN / 2) {
        let s = spectrum(&x[w..w + WIN]);
        let bin = SR / WIN as f64;
        let (a, b) = ((90.0 / bin) as usize, (5000.0 / bin) as usize);
        let top = s[a..b].iter().fold(0.0, |m: f64, v| m.max(*v));
        // Une fenetre muette ne dit rien.
        if top < 0.5 {
            continue;
        }
        for i in a..b {
            if s[i] < top * 0.0316 || s[i] <= s[i - 1] || s[i] < s[i + 1] {
                continue;
            }
            let (l, c, r) = (s[i - 1].ln(), s[i].ln(), s[i + 1].ln());
            let d = 0.5 * (l - r) / (l - 2.0 * c + r).min(-1e-12);
            let e = s[i] * s[i];
            all += e;
            if !fine((i as f64 + d.clamp(-0.5, 0.5)) * bin) {
                out += e;
            }
        }
    }
    (out, all)
}

/// UN TIRAGE MUSICAL, le plus large (celui d'un lot neuf) : les valeurs
/// brutes de chaque curseur.
fn draw(k: Kind, rng: &mut Rng) -> Vec<f64> {
    let mut knobs = Vec::new();
    for (p, s) in k.sliders().iter().enumerate() {
        let mut safe = rollfx::tuned(k, p);
        if s.label.to_lowercase().starts_with("mix") {
            let (lo, hi) = safe.span().unwrap_or((0.0, 1.0));
            safe = Safe::Range(lo.max(0.35).min(hi), hi);
        }
        if house::is_aside(&s.label) || !safe.rolls() {
            continue;
        }
        let law = Law::House { kind: k, p };
        knobs.push(Cand::new(pkey("{X}", p), k.norm_default(p), law).with_safe(safe));
    }
    let mut set = Settings::of(RollKind::Musical);
    set.set_area(Area::Fx, true);
    (set.mode, set.intensity, set.count) = (Mode::Fresh, 1.0, 0);
    let w = World {
        knobs,
        ..World::default()
    };
    let got = rollall::plan(&w, &Track::default(), &set, &Ctx::default(), rng, true).knobs;
    let mut v: Vec<f64> = k.sliders().iter().map(|s| s.def).collect();
    for (key, x) in got {
        let p = split_pkey(&key).unwrap().1;
        v[p] = k.value(p, x);
    }
    v
}

/// Ce que l'effet ajoute hors de la gamme (la part de l'energie, le pire des
/// trois sons), pour chaque tirage, et ses reglages.
fn measure(exe: &PathBuf, k: Kind, draws: u64) -> Vec<(f64, Vec<f64>)> {
    let snd = sounds();
    let dry: Vec<f64> = snd
        .iter()
        .map(|(x, l)| off(x, l))
        .map(|(o, a)| o / a)
        .collect();
    (0..draws)
        .map(|i| {
            let mut rng = Rng::new(7 + 31 * i);
            let v = draw(k, &mut rng);
            let worst = snd.iter().zip(&dry).map(|((x, l), d)| {
                let (o, a) = off(&play(exe, k, &v, x), l);
                if a > 0.0 { o / a - d } else { 0.0 }
            });
            (worst.fold(0.0, f64::max), v)
        })
        .collect()
}

/// Un effet par fil, sur la moitie des coeurs.
fn all_of(kinds: &[Kind], run: impl Fn(Kind) + Sync) {
    let next = Mutex::new(0);
    let n = std::thread::available_parallelism().map_or(4, |n| n.get().div_ceil(2));
    std::thread::scope(|s| {
        for _ in 0..n {
            s.spawn(|| {
                loop {
                    let i = {
                        let mut g = next.lock().unwrap();
                        *g += 1;
                        *g - 1
                    };
                    let Some(k) = kinds.get(i) else { break };
                    run(*k);
                }
            });
        }
    });
}

/// La part de l'energie qu'un tirage Musical peut mettre hors de la gamme. Un
/// gate au 1/16 en met 8 % (les raies de ses fronts), et sonne juste ; le
/// premier effet faux en met 22 %.
const FAIR: f64 = 0.1;

#[test]
fn musical_effects_stay_in_key() {
    let Some(exe) = eelrun() else { return };
    let kinds: Vec<Kind> = house::ALL
        .into_iter()
        .filter(|k| rollfx::kinds(*k).contains(&RollKind::Musical))
        .collect();
    let bad = Mutex::new(Vec::new());
    all_of(&kinds, |k| {
        let m = measure(&exe, k, 5);
        let out = m.iter().filter(|x| x.0 > FAIR).count();
        if out > 0 {
            let w = m.iter().max_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
            let line = format!("{k:?} : {out}/5 hors de la gamme, {:.3} {:?}", w.0, w.1);
            bad.lock().unwrap().push(line);
        }
    });
    let bad = bad.into_inner().unwrap();
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
#[ignore = "la table entiere (une minute)"]
fn the_table_of_the_thirty_six() {
    let Some(exe) = eelrun() else { return };
    let only = std::env::var("ONLY").ok();
    let kinds: Vec<Kind> = house::ALL
        .into_iter()
        .filter(|k| only.as_ref().is_none_or(|o| o.contains(&format!("{k:?}"))))
        .collect();
    let lines = Mutex::new(Vec::new());
    all_of(&kinds, |k| {
        let mut m = measure(&exe, k, 24);
        m.sort_by(|a, b| a.0.total_cmp(&b.0));
        let out = m.iter().filter(|x| x.0 > FAIR).count();
        let mut t = format!(
            "{:<13} median {:5.1} %  max {:5.1} %  hors {out:>2}/24",
            format!("{k:?}"),
            m[12].0 * 100.0,
            m[23].0 * 100.0,
        );
        if only.is_some() {
            let names: Vec<&str> = k.sliders().iter().map(|s| s.label.as_str()).collect();
            let _ = write!(t, "\n  {names:?}");
            for x in &m {
                let v: Vec<String> = x.1.iter().map(|v| format!("{v:.2}")).collect();
                let _ = write!(t, "\n  {:5.1} %  {}", x.0 * 100.0, v.join("  "));
            }
        }
        lines.lock().unwrap().push((m[23].0, t));
    });
    let mut l = lines.into_inner().unwrap();
    l.sort_by(|a, b| a.0.total_cmp(&b.0));
    l.iter().for_each(|x| println!("{}", x.1));
}
