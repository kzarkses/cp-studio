//! CE QUE FAIT LA CLE (`cp_fxc::key`, `CP_FC_Key.jsfx-inc`) dans les effets
//! qui ecoutent une autre piste, joue par le vrai compilateur EEL2 :
//!
//! - sans cible, l'effet sonne au bit pres comme avant la cle ;
//! - une cible va ou son curseur irait : l'autre piste tenue a fond, l'effet
//!   sonne comme si on avait pousse le bouton de l'intensite (sa loi, ses
//!   bouts, son sens) ;
//! - l'autre piste se tait : le son revient, exactement ;
//! - un kick faible pousse autant qu'un fort, un souffle ne pousse rien ;
//! - ni un coup, ni une cible changee, ni la cle retiree ne claque (la mesure
//!   de `clicks.rs`) ;
//! - la reponse se compte en millisecondes (`-- --nocapture` les ecrit).
//!
//! eelrun absent, ces tests le disent et passent.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use cp_fxc::house::{ALL, Kind, is_aside};
use cp_fxc::key::{self, Aim, Field, Target};

mod ear;
use ear::{Hp, eelrun};

const SR: usize = 48000;

fn hearing() -> impl Iterator<Item = Kind> {
    ALL.into_iter().filter(|k| key::hears(*k))
}

/// Le curseur (1-base) d'un reglage de la cle.
fn at(k: Kind, f: Field) -> usize {
    key::param(k, f).unwrap() + 1
}

fn aimed(k: Kind, a: Aim) -> f64 {
    (key::targets(k).iter().position(|t| t.aim == a).unwrap() + 1) as f64
}

/// Un son joue a un effet : des morceaux, chacun ses curseurs, son entree et
/// ce que l'autre piste joue (les deux cotes pareils).
#[derive(Clone)]
struct Take {
    kind: Kind,
    src: String,
    block: usize,
    text: String,
    x: Vec<f64>,
    other: Vec<f64>,
}

impl Take {
    fn new(kind: Kind, block: usize) -> Take {
        Take {
            kind,
            src: key::inline(kind.text()),
            block,
            text: String::new(),
            x: Vec::new(),
            other: Vec::new(),
        }
    }

    fn set(&mut self, n: usize, v: f64) -> &mut Take {
        let _ = writeln!(self.text, "set {n} {v:.9}");
        self
    }

    fn key(&mut self, f: Field, v: f64) -> &mut Take {
        self.set(at(self.kind, f), v)
    }

    /// Joue `x` pendant que l'autre piste joue `other` ; rend la fenetre.
    fn run(&mut self, x: &[f64], other: &[f64]) -> (usize, usize) {
        assert_eq!(x.len(), other.len());
        let a = self.x.len();
        self.x.extend_from_slice(x);
        self.other.extend_from_slice(other);
        let _ = writeln!(self.text, "run {}", x.len());
        (a, self.x.len())
    }

    /// Le son qui sort, par trame ; et les lignes dites (`trace`).
    fn play(&self, exe: &Path) -> (Vec<[f64; 2]>, String) {
        static N: AtomicUsize = AtomicUsize::new(0);
        struct Files([PathBuf; 4]);
        impl Drop for Files {
            fn drop(&mut self) {
                for f in &self.0 {
                    let _ = std::fs::remove_file(f);
                }
            }
        }
        let tag = format!(
            "cp_fxc_cle_{}_{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        );
        let f = Files(
            ["jsfx", "in", "out", "txt"].map(|e| std::env::temp_dir().join(format!("{tag}.{e}"))),
        );
        // la fenetre d'un effet importe un fichier que REAPER seul sait trouver
        let cut = self.src.find("\n@gfx").map_or(self.src.len(), |i| i + 1);
        std::fs::write(&f.0[0], &self.src[..cut]).unwrap();
        let mut raw = Vec::with_capacity(self.x.len() * 32);
        for (x, k) in self.x.iter().zip(&self.other) {
            for v in [x, x, k, k] {
                raw.extend_from_slice(&v.to_le_bytes());
            }
        }
        std::fs::write(&f.0[1], raw).unwrap();
        let text = format!(
            "srate {SR}\nblock {}\ninput {} 4\ndump {} 2\n{}",
            self.block,
            f.0[1].display(),
            f.0[2].display(),
            self.text
        );
        std::fs::write(&f.0[3], text).unwrap();
        let out = Command::new(exe)
            .arg(&f.0[0])
            .arg(&f.0[3])
            .output()
            .expect("eelrun");
        let said = String::from_utf8_lossy(&out.stdout).into_owned();
        assert!(!said.contains("ERREUR"), "{:?} : {said}", self.kind);
        let y: Vec<[f64; 2]> = std::fs::read(&f.0[2])
            .unwrap()
            .chunks_exact(16)
            .map(|c| {
                let v = |i: usize| f64::from_le_bytes(c[i..i + 8].try_into().unwrap());
                [v(0), v(8)]
            })
            .collect();
        assert_eq!(y.len(), self.x.len(), "{:?} : trames jouees", self.kind);
        (y, said)
    }
}

/// Joue des travaux sur trois fils, dans l'ordre.
fn each<J: Sync, R: Send>(jobs: &[J], f: impl Fn(&J) -> R + Sync) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let done = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..3 {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(j) = jobs.get(i) else { break };
                    let r = f(j);
                    done.lock().unwrap().push((i, r));
                }
            });
        }
    });
    let mut d = done.into_inner().unwrap();
    d.sort_by_key(|x| x.0);
    d.into_iter().map(|x| x.1).collect()
}

fn secs(s: f64) -> usize {
    ((s * SR as f64) as usize).div_ceil(512) * 512
}

fn sines(n: usize, f: &[(f64, f64)]) -> Vec<f64> {
    (0..n)
        .map(|i| {
            let t = std::f64::consts::TAU * i as f64 / SR as f64;
            f.iter().map(|(f, a)| a * (f * t + f).sin()).sum()
        })
        .collect()
}

/// Un accord et une dent de scie eteinte avant 5 kHz (celle de `clicks.rs`),
/// ou deux sinus graves ; des frequences entieres : une seconde boucle.
fn sound(n: usize, low: bool) -> Vec<f64> {
    if low {
        return sines(n, &[(55.0, 0.3), (82.0, 0.2)]);
    }
    let mut p = vec![(131.0, 0.12), (196.0, 0.1), (330.0, 0.08)];
    for h in 1..=45 {
        let t = 0.5 + 0.5 * (std::f64::consts::PI * f64::from(h) / 46.0).cos();
        p.push((110.0 * f64::from(h), 0.16 / f64::from(h) * t));
    }
    sines(n, &p)
}

/// L'autre piste, tenue : la cle va a fond et y reste.
fn held(n: usize) -> Vec<f64> {
    sines(n, &[(200.0, 0.5)])
}

/// L'autre piste : un kick tous les `every`, sa crete a `db`.
fn kicks(n: usize, every: usize, db: f64) -> Vec<f64> {
    let mut one = Vec::new();
    let mut ph = 0.0f64;
    for i in 0..SR * 32 / 100 {
        let t = i as f64 / SR as f64;
        ph += (46.0 + 130.0 * (-t * 34.0).exp()) / SR as f64;
        one.push((std::f64::consts::TAU * ph).sin() * (-t * 11.0).exp());
    }
    let top = one.iter().fold(0.0f64, |a, v| a.max(v.abs()));
    let g = 10f64.powf(db / 20.0) / top;
    (0..n)
        .map(|i| one.get(i % every).map_or(0.0, |v| v * g))
        .collect()
}

/// Un souffle, sa crete a peu pres a `db`.
fn hiss(n: usize, db: f64) -> Vec<f64> {
    let mut s = 0x9E37_79B9_7F4A_7C15u64;
    let g = 10f64.powf(db / 20.0);
    (0..n)
        .map(|_| {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            ((s >> 11) as f64 / (1u64 << 52) as f64 - 1.0) * g
        })
        .collect()
}

fn db(v: f64) -> f64 {
    20.0 * v.max(1e-12).log10()
}

fn rms(y: &[[f64; 2]]) -> f64 {
    let s: f64 = y.iter().map(|v| v[0] * v[0] + v[1] * v[1]).sum();
    (s / (2 * y.len().max(1)) as f64).sqrt()
}

/// L'ecart (dB) entre deux sons, rapporte au premier.
fn gap(a: &[[f64; 2]], b: &[[f64; 2]]) -> f64 {
    let d: Vec<[f64; 2]> = a
        .iter()
        .zip(b)
        .map(|(a, b)| [a[0] - b[0], a[1] - b[1]])
        .collect();
    db(rms(&d) / rms(a).max(1e-9))
}

/// L'energie de `y` (a gauche) a `f`, rapportee a la sienne entiere.
fn share(y: &[[f64; 2]], f: f64) -> f64 {
    let (mut c, mut s, mut e) = (0.0, 0.0, 0.0);
    for (i, v) in y.iter().enumerate() {
        let w = std::f64::consts::TAU * f * i as f64 / SR as f64;
        c += v[0] * w.cos();
        s += v[0] * w.sin();
        e += v[0] * v[0];
    }
    2.0 * (c * c + s * s) / (y.len() as f64 * e.max(1e-12))
}

/// `x` tirages reproductibles entre 0 et 1.
fn draws(seed: u64) -> impl FnMut() -> f64 {
    let mut s = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    move || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        (s >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// Le depot d'avant la cle (2026-12-24), et la version de chaque effet le
/// jour ou elle y est entree : une version plus neuve a le droit de sonner
/// autrement.
const BEFORE: &str = "f081a08";

fn version(t: &str) -> f64 {
    t.lines()
        .find_map(|l| l.strip_prefix("version:"))
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(0.0)
}

#[test]
fn without_a_target_nothing_changes() {
    let Some(exe) = eelrun() else { return };
    let kinds: Vec<Kind> = hearing().collect();
    let judged = each(&kinds, |&k| {
        let file = format!("{BEFORE}:crates/cp_module/src/house_jsfx/{}", k.spec().file);
        let old = Command::new("git")
            .args(["show", &file])
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
        let Some(old) = old else {
            println!("{k:?} : le texte d'avant la cle n'est pas la, rien de juge");
            return false;
        };
        if (version(k.text()) - version(&old) - 0.1).abs() > 1e-6 {
            println!("{k:?} : une version plus neuve, rien de juge");
            return false;
        }
        for block in [64, 512, 37] {
            let mut new = Take::new(k, block);
            let mut rnd = draws(k as u64 + 7);
            for part in 0..8 {
                for s in k.sliders().iter().filter(|s| !is_aside(&s.label)) {
                    let v = if part == 0 {
                        s.def
                    } else {
                        s.value(rnd()).unwrap()
                    };
                    new.set(s.n, v);
                }
                let n = 9600;
                new.run(&sound(n, false), &kicks(n, 4800, -6.0));
            }
            let mut was = new.clone();
            was.src = old.clone();
            let same = new.play(&exe).0 == was.play(&exe).0;
            assert!(same, "{k:?}, blocs de {block} : le son a change");
        }
        true
    });
    println!(
        "{} effets au bit pres",
        judged.iter().filter(|x| **x).count()
    );
}

/// Les reglages ou la cible a de la place des deux cotes, et s'entend.
fn context(k: Kind) -> &'static [(usize, f64)] {
    match k {
        Kind::Compressor => &[(1, 0.0)],
        Kind::Delay => &[(1, 120.0)],
        Kind::Gate => &[(1, -60.0)],
        Kind::Tremolo => &[(4, 60.0)],
        Kind::TranceGate => &[(8, 60.0)],
        Kind::Stutter => &[(1, 100.0)],
        _ => &[],
    }
}

fn base(k: Kind, p: usize) -> f64 {
    context(k)
        .iter()
        .find(|(n, _)| *n == p + 1)
        .map_or(k.sliders()[p].def, |c| c.1)
}

/// Une prise prete : ses reglages, la cle sur la cible, son intensite.
fn ready(k: Kind, block: usize, target: f64, amount: f64) -> Take {
    let mut t = Take::new(k, block);
    for (n, v) in context(k) {
        t.set(*n, *v);
    }
    t.key(Field::Target, target).key(Field::Amount, amount);
    t
}

/// La phase d'un oscillateur ou d'une horloge, la tete d'un granulaire : le
/// chemin compte, pas seulement l'arrivee. Ces cibles se jugent a part.
fn wanders(k: Kind, a: Aim) -> bool {
    matches!(
        (k, a),
        (Kind::RingMod, Aim::Param(0))
            | (Kind::Tremolo, Aim::Param(0))
            | (Kind::Bitcrusher, Aim::Param(1))
            | (Kind::Granular, Aim::Param(0))
    )
}

fn jobs() -> Vec<(Kind, usize, Target)> {
    hearing()
        .flat_map(|k| {
            key::targets(k)
                .iter()
                .enumerate()
                .map(move |(i, t)| (k, i + 1, *t))
        })
        .collect()
}

/// L'autre piste tenue : l'effet sonne comme si le bouton avait ete pousse
/// (l'intensite est une part de sa course), puis revient quand elle se tait.
#[test]
fn a_target_goes_where_its_knob_would() {
    let Some(exe) = eelrun() else { return };
    let mut all = Vec::new();
    for j in jobs() {
        if j.2.aim != Aim::Opens && !wanders(j.0, j.2.aim) {
            all.extend([(j, 45.0, 64), (j, -45.0, 512)]);
            if j.1 == 1 {
                all.push((j, 100.0, 512));
            }
        }
    }
    let bad: Vec<String> = each(&all, |&((k, i, tg), amt, block)| {
        // une boucle de retard met du temps a oublier
        let slow = if k == Kind::Delay { 2.0 } else { 1.0 };
        let (hold, rest) = (secs(1.5 * slow), secs(2.0 * slow));
        let x = sound(hold + rest, false);
        let mut t = ready(k, block, i as f64, amt);
        t.run(&x[..hold], &held(hold));
        t.run(&x[hold..], &vec![0.0; rest]);
        let (y, _) = t.play(&exe);
        let mut plain = ready(k, block, 0.0, 0.0);
        plain.run(&x, &vec![0.0; x.len()]);
        let (z, _) = plain.play(&exe);
        let a = tg.sign * amt / 100.0;
        // tenue, puis au repos
        let (on, off) = (hold - SR / 2..hold, hold + rest - SR / 2..hold + rest);
        let want: Vec<[f64; 2]> = match tg.aim {
            Aim::Param(p) => {
                let mut u = ready(k, block, 0.0, 0.0);
                u.set(
                    p + 1,
                    k.value(p, (k.norm(p, base(k, p)) + a).clamp(0.0, 1.0)),
                );
                u.run(&x, &vec![0.0; x.len()]);
                u.play(&exe).0[on.clone()].to_vec()
            }
            // Baisse : -30 dB a fond. A l'envers, ouvert : le reglage.
            Aim::Volume => {
                let g = 10f64.powf(a.min(0.0) * 1.5);
                z[on.clone()].iter().map(|v| [v[0] * g, v[1] * g]).collect()
            }
            Aim::Wet => {
                let mix = k.sliders().iter().find(|s| s.label.starts_with("Mix"));
                let dry = 1.0 - mix.unwrap().def / 100.0;
                let g = 1.0 + a.min(0.0);
                let part = |v: f64, x: f64| dry * x + g * (v - dry * x);
                z[on.clone()]
                    .iter()
                    .zip(&x[on.clone()])
                    .map(|(v, x)| [part(v[0], *x), part(v[1], *x)])
                    .collect()
            }
            Aim::Opens => unreachable!(),
        };
        let there = gap(&want, &y[on]);
        // au repos, une cible a l'envers attend en bas : rien a comparer
        let waits = a > 0.0 && matches!(tg.aim, Aim::Volume | Aim::Wet);
        let back = if waits {
            -200.0
        } else {
            gap(&z[off.clone()], &y[off])
        };
        // le volume du Shaper se lit dans une table de dix-neuf drives
        let near = if k == Kind::Shaper { -34.0 } else { -40.0 };
        (there > near || back > -50.0).then(|| {
            format!(
                "{k:?} {} {amt} % : a {there:.1} dB du bouton, revient a {back:.1} dB",
                tg.name
            )
        })
    })
    .into_iter()
    .flatten()
    .collect();
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn a_rate_follows_the_key() {
    let Some(exe) = eelrun() else { return };
    let n = secs(3.0);
    // Ring Mod : 220 Hz, 20 % de sa course plus haut ; les deux raies.
    let k = Kind::RingMod;
    let mut t = ready(k, 128, aimed(k, Aim::Param(0)), 20.0);
    t.run(&sines(n, &[(3000.0, 0.5)]), &held(n));
    let y = &t.play(&exe).0[n - SR..];
    let f = k.value(0, k.norm(0, 220.0) + 0.2);
    let lines = share(y, 3000.0 - f) + share(y, 3000.0 + f);
    assert!(lines > 0.9, "Ring Mod a {f:.0} Hz : {lines:.2}");
    // Bitcrusher : 11025 Hz, 30 % plus BAS ; les marches se comptent.
    let k = Kind::Bitcrusher;
    let mut t = ready(k, 128, aimed(k, Aim::Param(1)), 30.0);
    t.set(1, 16.0).set(5, 0.0);
    t.run(&sound(n, false), &held(n));
    let y = &t.play(&exe).0[n - SR..];
    let f = k.value(1, k.norm(1, 11025.0) - 0.3);
    let got = y
        .windows(2)
        .filter(|w| (w[0][0] - w[1][0]).abs() > 1e-9)
        .count() as f64;
    assert!((got / f - 1.0).abs() < 0.03, "{got} marches, pas {f:.0}");
    // Tremolo : 4 Hz, 30 % plus haut ; libre, puis cale au temps.
    let k = Kind::Tremolo;
    for (sync, hz) in [(0.0, 4.0), (6.0, 2.0)] {
        let mut t = ready(k, 128, aimed(k, Aim::Param(0)), 30.0);
        t.set(2, sync).set(3, 100.0);
        t.run(&vec![0.5; n], &held(n));
        let y = &t.play(&exe).0[n - 2 * SR..];
        let ups = y.windows(2).filter(|w| w[0][0] < 0.25 && w[1][0] >= 0.25);
        let f = hz * 200f64.powf(0.3);
        let got = ups.count() as f64 / 2.0;
        assert!((got / f - 1.0).abs() < 0.05, "Tremolo {got} Hz, pas {f:.1}");
    }
}

/// Le coup tombe sur le temps, ou l'intervalle commence : il doit compter.
#[test]
fn a_kick_on_the_beat_starts_a_stutter() {
    let Some(exe) = eelrun() else { return };
    let k = Kind::Stutter;
    let n = secs(4.0);
    let x = sound(n, false);
    for block in [64, 512] {
        let mut on = ready(k, block, aimed(k, Aim::Param(0)), 100.0);
        on.set(1, 0.0);
        on.run(&x, &kicks(n, SR / 2, -6.0));
        let mut all = ready(k, block, 0.0, 0.0);
        all.run(&x, &vec![0.0; n]);
        let (a, b) = (all.play(&exe).0, on.play(&exe).0);
        // un temps sur quatre joue ses quatre repetitions : les memes
        let g = gap(&a[SR..], &b[SR..]);
        assert!(g < -40.0, "blocs de {block} : {g:.1} dB");
    }
}

#[test]
fn the_key_freezes_the_grains() {
    let Some(exe) = eelrun() else { return };
    let k = Kind::Granular;
    let n = secs(2.0);
    for (amt, rings) in [(100.0, true), (0.0, false)] {
        let mut t = ready(k, 128, aimed(k, Aim::Param(0)), amt);
        t.set(7, 100.0);
        t.run(&sound(n, false), &vec![0.0; n]);
        t.run(&sound(n / 4, false), &held(n / 4));
        t.run(&vec![0.0; n], &held(n));
        let v = db(rms(&t.play(&exe).0[2 * n..]));
        assert_eq!(v > -40.0, rings, "intensite {amt} : {v:.1} dB");
    }
}

/// L'enveloppe d'un son tenu, par tranches de 10 ms, en dB du son entier.
fn curve(y: &[[f64; 2]], x: &[f64]) -> Vec<f64> {
    let x: Vec<[f64; 2]> = x.iter().map(|v| [*v, *v]).collect();
    y.chunks(480)
        .zip(x.chunks(480))
        .map(|(y, x)| db(rms(y)) - db(rms(x)))
        .collect()
}

#[test]
fn a_gate_opens_when_the_other_track_plays() {
    let Some(exe) = eelrun() else { return };
    let k = Kind::Gate;
    let (n, beat) = (secs(3.0), SR / 2);
    let x = sines(n, &[(1000.0, 0.3)]);
    let play = |amt: f64, sets: &[(usize, f64)], key: &[f64]| {
        let mut t = ready(k, 64, aimed(k, Aim::Opens), amt);
        for (n, v) in sets {
            t.set(*n, *v);
        }
        t.run(&x, key);
        let y = t.play(&exe).0;
        curve(&y[4 * beat..5 * beat], &x[4 * beat..5 * beat])
    };
    let kick = kicks(n, beat, -6.0);
    let c = play(100.0, &[], &kick);
    assert!(c[2] > -1.0 && c[45] < -15.0, "ouvert sur le coup : {c:?}");
    // A moitie : jamais plus bas que -6 dB.
    let c = play(50.0, &[], &kick);
    assert!(c[45] < -4.0 && c.iter().all(|v| *v > -6.3), "{c:?}");
    // Le seuil et le Release du gate comptent : plus sec.
    let tight = play(100.0, &[(1, -6.0), (4, 0.0), (5, 10.0)], &kick);
    assert!(tight[2] > -1.0 && tight[20] < -40.0, "{tight:?}");
    // L'autre piste se tait : ferme, a sa plage.
    let c = play(100.0, &[(6, -20.0)], &vec![0.0; n]);
    assert!(c.iter().all(|v| (v + 20.0).abs() < 0.2), "{c:?}");
    // A l'envers, elle le ferme.
    let c = play(-100.0, &[], &kick);
    assert!(c[3] < -30.0 && c[45] > -3.0, "{c:?}");
}

/// Le fil de la cle (son vu-metre), bloc par bloc.
fn levels(exe: &Path, other: &[f64]) -> Vec<f64> {
    let k = Kind::Compressor;
    let mut t = ready(k, 512, 1.0, 70.0);
    let _ = writeln!(t.text, "trace {}", at(k, Field::Level));
    t.run(&vec![0.1; other.len()], other);
    t.play(exe)
        .1
        .lines()
        .filter_map(|l| l.strip_prefix("trace ")?.split(' ').nth(1)?.parse().ok())
        .collect()
}

#[test]
fn the_level_is_that_of_the_playing_not_of_the_fader() {
    let Some(exe) = eelrun() else { return };
    let n = secs(3.0);
    let x = sound(n, false);
    let k = Kind::Compressor;
    let play = |db: f64| {
        let mut t = ready(k, 128, 1.0, 70.0);
        t.run(&x, &kicks(n, SR / 2, db));
        t.play(&exe).0
    };
    let loud = play(-6.0);
    for d in [-20.0, -30.0] {
        let g = gap(&loud[SR..], &play(d)[SR..]);
        assert!(g < -60.0, "un kick a {d} dB : a {g:.1} dB du kick a -6");
    }
    let top = |l: &[f64]| l.iter().fold(0.0f64, |a, v| a.max(*v));
    // Un souffle seul ne pousse rien ; entre deux coups, rien non plus.
    let l = levels(&exe, &hiss(n, -60.0));
    assert_eq!(top(&l), 0.0, "un souffle a -60 dB");
    let l = levels(&exe, &hiss(n, -50.0));
    assert!(top(&l) < 0.2, "un souffle a -50 dB : {:.2}", top(&l));
    let n = secs(4.0);
    let mix: Vec<f64> = kicks(n, 2 * SR, -6.0)
        .iter()
        .zip(hiss(n, -35.0))
        .map(|(a, b)| a + b)
        .collect();
    let l = levels(&exe, &mix);
    assert!(top(&l) > 0.95 && top(&l[170..185]) < 0.01);
}

#[test]
fn a_mad_input_never_reaches_the_sound() {
    let Some(exe) = eelrun() else { return };
    let n = secs(1.0);
    let mut other = kicks(n, SR / 4, -6.0);
    other[9000..9010].fill(f64::NAN);
    other[15000] = f64::INFINITY;
    other[21000] = 1e300;
    let all: Vec<(Kind, f64)> = hearing()
        .flat_map(|k| [0.0, 1.0, 2.0].map(|b| (k, b)))
        .collect();
    each(&all, |&(k, band)| {
        // Chance est deja a fond : son volume, pour lui
        let to = if k == Kind::Stutter { 3.0 } else { 1.0 };
        let mut t = ready(k, 64, to, 100.0);
        t.key(Field::Band, band);
        t.run(&sound(n, false), &other);
        let y = t.play(&exe).0;
        assert!(
            y.iter().flatten().all(|v| v.is_finite() && v.abs() < 8.0),
            "{k:?}, bande {band}"
        );
        // apres l'accident, la cle vit encore
        let mut calm = ready(k, 64, to, 100.0);
        calm.key(Field::Band, band);
        calm.run(&sound(n, false), &vec![0.0; n]);
        let c = calm.play(&exe).0;
        assert!(y[n - SR / 4..] != c[n - SR / 4..], "{k:?} n'ecoute plus");
    });
}

#[test]
fn listen_plays_the_key_and_is_not_kept() {
    let Some(exe) = eelrun() else { return };
    let k = Kind::Filter;
    let n = secs(1.0);
    let x = sound(n, false);
    // un grave et un aigu, chacun sa bande
    let other = sines(n, &[(60.0, 0.3), (6000.0, 0.3)]);
    for (band, lo, hi) in [(0.0, 0.5, 0.5), (1.0, 1.0, 0.0), (2.0, 0.0, 1.0)] {
        let mut t = ready(k, 128, 1.0, 40.0);
        t.key(Field::Band, band);
        t.run(&x[..512], &other[..512]);
        t.key(Field::Listen, 1.0);
        t.run(&x[512..], &other[512..]);
        let y = &t.play(&exe).0[n / 2..n / 2 + 24000];
        for (f, want) in [(60.0, lo), (6000.0, hi)] {
            let got = share(y, f);
            assert!((got - want).abs() < 0.05, "bande {band}, {f} Hz : {got:.2}");
        }
    }
    // Pose dans le projet, il s'eteint au chargement.
    let play = |ear: f64| {
        let mut t = ready(k, 128, 1.0, 40.0);
        t.key(Field::Listen, ear);
        t.run(&x, &other);
        let _ = writeln!(t.text, "print {}", at(k, Field::Listen));
        t.play(&exe)
    };
    let (kept, said) = play(1.0);
    assert!(kept == play(0.0).0);
    assert!(said.contains(&format!("slider {} = 0", at(k, Field::Listen))));
}

/// Le temps (ms) ou `v` passe `part` du chemin de `from` a `to`.
fn when(v: &[f64], from: f64, to: f64, part: f64) -> f64 {
    let x = from + (to - from) * part;
    let i = v.iter().position(|v| (v - x) * (to - from).signum() >= 0.0);
    i.unwrap_or(v.len()) as f64 * 1000.0 / SR as f64
}

/// Du debut du kick a l'effet. Ce kick-la monte en 1,4 ms (un quart de
/// periode) : c'est compris dans le compte.
#[test]
fn the_answer_is_tight() {
    let Some(exe) = eelrun() else { return };
    let n = secs(2.0);
    let beat = 3 * SR / 2;
    for block in [64, 512] {
        // Volume : le gain lui-meme, sur un son constant.
        let k = Kind::Compressor;
        let mut t = ready(k, block, 1.0, 70.0);
        t.run(&vec![0.1; n], &kicks(n, SR / 2, -6.0));
        let y = t.play(&exe).0;
        let g: Vec<f64> = y[beat..beat + 4800]
            .iter()
            .map(|v| db(v[0] / 0.1))
            .collect();
        let low = g.iter().fold(0.0f64, |a, v| a.min(*v));
        let (a, b) = (when(&g, g[0], low, 0.5), when(&g, g[0], low, 0.9));
        println!("Volume, blocs de {block} : {low:.1} dB ; moitie {a:.2} ms, 90 % {b:.2} ms");
        assert!(low < -20.0 && a < 3.0 && b < 6.0);
        // Cutoff : 500 Hz, un son a 4 kHz qui s'ouvre (l'enveloppe par une
        // paire de sinus en quadrature : une periode, 12 echantillons).
        let k = Kind::Filter;
        let mut t = ready(k, block, 1.0, 40.0);
        t.set(1, 500.0).set(2, 0.0);
        t.run(&sines(n, &[(4000.0, 0.2)]), &kicks(n, SR / 2, -6.0));
        let y = t.play(&exe).0;
        let e: Vec<f64> = (beat..beat + 4800)
            .map(|i| (y[i][0].powi(2) + y[i - 3][0].powi(2)).sqrt())
            .collect();
        let top = e.iter().fold(0.0f64, |a, v| a.max(*v));
        let (a, b) = (when(&e, e[0], top, 0.5), when(&e, e[0], top, 0.9));
        let up = db(top / e[0]);
        println!("Cutoff, blocs de {block} : +{up:.1} dB ; moitie {a:.2} ms, 90 % {b:.2} ms");
        assert!(up > 20.0 && a < 4.0 && b < 8.0);
    }
}

/// Un geste juge : sa fenetre, et les regimes qu'il traverse.
type Shot = (&'static str, (usize, usize), Vec<(usize, usize)>);

/// Le banc des clics d'une cible : l'autre piste tenue a cinq intensites (les
/// regimes), puis des coups, l'intensite qui saute, la cle retiree puis
/// remise, une autre cible et retour.
fn bench(k: Kind, target: usize, amt: f64, low: bool, block: usize) -> (Take, Vec<Shot>) {
    let mut t = Take::new(k, block);
    let (long, short) = (secs(1.2), secs(0.35));
    let x = sound(secs(20.0), low);
    let hold = held(long.max(short));
    for (n, v) in sweet(k) {
        t.set(*n, *v);
    }
    let mut from = 0;
    // le son ne s'arrete jamais : il continue ou il en etait
    let mut go = |t: &mut Take, other: &[f64]| {
        let w = t.run(&x[from..from + other.len()], other);
        from += other.len();
        w
    };
    let end = |w: (usize, usize)| (w.1 - SR.min(w.1 - w.0 - SR / 10), w.1);
    let mut refs = vec![end(go(&mut t, &vec![0.0; long]))];
    t.key(Field::Target, target as f64).key(Field::Amount, 0.0);
    go(&mut t, &vec![0.0; secs(0.1)]);
    for f in [0.12, 0.3, 0.6, 1.0] {
        t.key(Field::Amount, amt * f);
        refs.push(end(go(&mut t, &hold[..long])));
    }
    let mut shots: Vec<Shot> = Vec::new();
    let hits = go(&mut t, &kicks(secs(1.0), SR / 4, -6.0));
    shots.push(("les coups", hits, refs.clone()));
    go(&mut t, &hold[..short]);
    let other = key::targets(k).len();
    let other = if target == other { 1 } else { other };
    let steps: [(&'static str, &[(Field, f64)]); 6] = [
        ("l'intensite a zero", &[(Field::Amount, 0.0)]),
        ("l'intensite d'un coup", &[(Field::Amount, amt)]),
        ("la cle retiree", &[(Field::Target, 0.0)]),
        ("la cle remise", &[(Field::Target, target as f64)]),
        ("une autre cible", &[(Field::Target, other as f64)]),
        ("la cible d'avant", &[(Field::Target, target as f64)]),
    ];
    for (what, sets) in steps {
        for (f, v) in sets {
            t.key(*f, *v);
        }
        let w = go(&mut t, &hold[..short]);
        if what == "une autre cible" {
            refs.push(end(w));
        }
        shots.push((what, w, refs.clone()));
    }
    (t, shots)
}

/// Les reglages ou la cible s'entend (ceux de `clicks.rs`).
fn sweet(k: Kind) -> &'static [(usize, f64)] {
    match k {
        Kind::Compressor => &[(1, -30.0), (2, 8.0)],
        Kind::Delay => &[(1, 120.0), (3, 60.0)],
        Kind::Filter => &[(2, 60.0), (4, 6.0)],
        Kind::Gate => &[(1, -30.0)],
        Kind::PhaseDist => &[(1, 60.0)],
        Kind::Ladder => &[(2, 60.0), (3, 12.0)],
        Kind::NonlinFilter => &[(2, 60.0)],
        Kind::Transient => &[(1, 60.0), (2, 60.0)],
        Kind::Tremolo => &[(3, 60.0), (4, 60.0)],
        _ => &[],
    }
}

/// Le pire de chaque geste (dB au-dessus de ses regimes) : la crete au-dela
/// de 10 kHz et la derivee seconde, comme `clicks.rs`.
fn clicks(y: &[[f64; 2]], shots: &[Shot]) -> Vec<(f64, &'static str)> {
    let mut m = vec![[0.0f64; 3]; y.len()];
    for ch in 0..2 {
        let mut hp = Hp::new(SR as f64);
        let (mut x1, mut x2) = (0.0, 0.0);
        for (m, v) in m.iter_mut().zip(y) {
            let x = v[ch];
            assert!(x.is_finite());
            m[0] = m[0].max(hp.step(x).abs());
            m[1] = m[1].max((x - 2.0 * x1 + x2).abs());
            m[2] = m[2].max(x.abs());
            x2 = x1;
            x1 = x;
        }
    }
    let top = |(a, z): (usize, usize), w: usize| m[a..z].iter().fold(0.0f64, |t, v| t.max(v[w]));
    shots
        .iter()
        .map(|(what, win, refs)| {
            let level = top(*win, 2).max(0.5);
            let worst = [0.00316, 0.0053]
                .iter()
                .enumerate()
                .map(|(w, floor)| {
                    let r = refs
                        .iter()
                        .map(|r| top(*r, w))
                        .fold(floor * level, f64::max);
                    db(top(*win, w) / r)
                })
                .fold(f64::MIN, f64::max);
            (worst, *what)
        })
        .collect()
}

/// Rend le classement ; `loud` : a fond, dans les deux sens.
fn ranking(exe: &Path, blocks: &[usize], loud: bool) -> Vec<(f64, String)> {
    let only = std::env::var("CLICS").unwrap_or_default().to_lowercase();
    let mut all = Vec::new();
    for (k, i, tg) in jobs() {
        let name = k.spec().title.to_lowercase();
        if !only.is_empty() && !only.split(',').any(|o| o == name) {
            continue;
        }
        for &block in blocks {
            for low in [false, true] {
                let a = key::amount0(k);
                for amt in if loud {
                    vec![100.0, -100.0, -a]
                } else {
                    vec![a]
                } {
                    all.push((k, i, tg, amt, low, block));
                }
            }
        }
    }
    let mut f: Vec<(f64, String)> = each(&all, |&(k, i, tg, amt, low, block)| {
        let (t, shots) = bench(k, i, amt, low, block);
        clicks(&t.play(exe).0, &shots)
            .into_iter()
            .map(|(v, what)| {
                let s = if low { "grave" } else { "accord" };
                let line = format!(
                    "{v:5.1} dB  {k:?} {} {amt} %, blocs de {block}, {s} : {what}",
                    tg.name
                );
                (v, line)
            })
            .collect::<Vec<_>>()
    })
    .into_iter()
    .flatten()
    .collect();
    f.sort_by(|a, b| b.0.total_cmp(&a.0));
    f
}

fn lines(f: &[(f64, String)]) -> String {
    let l: Vec<&str> = f.iter().map(|x| x.1.as_str()).collect();
    l.join("\n")
}

/// Au-dela de ce rapport (dB) aux regimes traverses, un geste claque.
const LIMIT: f64 = 6.0;

#[test]
fn nothing_the_key_does_clicks() {
    let Some(exe) = eelrun() else { return };
    let f = ranking(&exe, &[64], false);
    println!("{}", lines(&f[..f.len().min(8)]));
    let bad: Vec<_> = f.into_iter().filter(|x| x.0 > LIMIT).collect();
    assert!(bad.is_empty(), "{}", lines(&bad));
}

/// Le grand banc : 64 et 512, a fond et a l'envers. A fond, un reglage balaie
/// toute sa course en 2 ms : c'est un son, juge de plus loin (le pire, 9,9 dB :
/// le Sustain du Transient, d'un bout a l'autre sous deux sinus graves).
#[test]
#[ignore = "long : a fond, dans les deux sens, deux tailles de bloc"]
fn every_target_at_full_swing() {
    let Some(exe) = eelrun() else { return };
    let f = ranking(&exe, &[64, 512], true);
    println!("{}", lines(&f[..f.len().min(60)]));
    let bad: Vec<_> = f.into_iter().filter(|x| x.0 > LIMIT + 4.0).collect();
    assert!(bad.is_empty(), "{}", lines(&bad));
}
