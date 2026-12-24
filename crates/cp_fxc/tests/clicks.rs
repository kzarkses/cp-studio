//! LES CLICS DES EFFETS MAISON : un son tenu les traverse, joues par le vrai
//! compilateur EEL2 (`eelrun`, `tools/eel_real`), et chaque curseur y bouge
//! comme l'app le bouge :
//!
//! - un SAUT d'un bout a l'autre de la course, dans les deux sens ;
//! - des CRANS au rythme de l'interface (un par 21 ms) ;
//! - une MODULATION : une valeur par bloc, ce qu'un lien de REAPER donne ;
//! - chaque valeur d'une LISTE, l'une apres l'autre ;
//! - ROLL : tous les curseurs sautent ensemble ;
//! - le TRANSPORT : depart, arret, saut (une boucle), changement de tempo.
//!
//! LA MESURE. L'entree (un accord de sinus et une dent de scie coupee a
//! 5 kHz) ne porte rien au-dessus de 10 kHz : ce qui y apparait est fabrique.
//! Dans les millisecondes qui suivent un geste, on prend la crete au-dessus de
//! 10 kHz et la plus grande derivee seconde, et on les rapporte a celles du
//! regime etabli AVANT et APRES le geste, et aux reglages ENTRE les deux que
//! le geste traverse (un reglage plus brillant n'est pas un clic) ; pour les
//! crans et la modulation, aussi a celles du MEME geste joue presque en
//! continu (blocs de 16) : ce qui depasse est l'escalier. Le plancher est a
//! -50 dB du niveau de l'entree, ou un clic ne s'entend plus. Une seconde
//! entree, deux sinus graves, ne masque rien : les « pops » s'y mesurent.
//!
//! Le banc court joue les effets a 128 echantillons par bloc ; le grand
//! (`-- --ignored --nocapture`) les joue a 64, 128 et 512, avec plus de
//! tirages, et ecrit le classement entier.
//!
//! eelrun se construit par `tools/eel_real/build.cmd` dans
//! `%TEMP%\cp_eel_real` (ou la variable EELRUN) ; absent, ces tests le disent
//! et passent. Ils n'effacent que les fichiers qu'ils ont ecrits. Pour un seul
//! effet : CLICS=stutter,tremolo ; pour garder ses sons : CLICS_GARDE=1.

use std::fmt::Write as _;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use cp_fxc::house::{ALL, Kind, is_meter};
use cp_fxc::jsfx::Slider;

const SR: usize = 48000;

/// Au-dela de ce rapport (en dB) au regime etabli, un geste CLIQUE.
const LIMIT: f64 = 6.0;

fn eelrun() -> Option<PathBuf> {
    let p = match std::env::var_os("EELRUN") {
        Some(p) => PathBuf::from(p),
        None => std::env::temp_dir().join("cp_eel_real").join("eelrun.exe"),
    };
    p.is_file().then_some(p)
}

/// CLICS_GARDE : les scenarios et les sons restent, pour les regarder.
fn keep() -> bool {
    std::env::var_os("CLICS_GARDE").is_some()
}

/// Un dossier de travail ; il efface ce qu'il a ecrit, fichier par fichier.
struct Work {
    root: PathBuf,
    files: Mutex<Vec<PathBuf>>,
}

impl Work {
    fn new(name: &str) -> Work {
        let root = std::env::temp_dir().join(format!("cp_fxc_clic_{name}_{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        Work {
            root,
            files: Mutex::new(Vec::new()),
        }
    }

    fn file(&self, name: &str) -> PathBuf {
        let p = self.root.join(name);
        self.files.lock().unwrap().push(p.clone());
        p
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        if keep() {
            println!("garde : {}", self.root.display());
            return;
        }
        for f in self.files.lock().unwrap().iter() {
            let _ = std::fs::remove_file(f);
        }
        let _ = std::fs::remove_dir(&self.root);
    }
}

/// L'entree : une seconde qui boucle (que des frequences entieres), stereo.
/// `low` : deux sinus graves seuls.
fn signal(low: bool) -> Vec<f64> {
    let tau = std::f64::consts::TAU;
    let mut out = vec![0.0; SR * 2];
    let mut add = |f: f64, a: f64, pl: f64, pr: f64| {
        for i in 0..SR {
            let w = tau * f * i as f64 / SR as f64;
            out[2 * i] += a * (w + pl).sin();
            out[2 * i + 1] += a * (w + pr).sin();
        }
    };
    if low {
        add(55.0, 0.3, 0.3, 1.1);
        add(82.0, 0.2, 1.7, 0.2);
        return out;
    }
    add(131.0, 0.12, 0.3, 1.1);
    add(196.0, 0.10, 1.7, 0.2);
    add(330.0, 0.08, 2.9, 2.1);
    // la dent de scie, ses harmoniques eteintes en douceur avant 5 kHz
    for h in 1..=45 {
        let f = 110.0 * h as f64;
        let t = 0.5 + 0.5 * (std::f64::consts::PI * h as f64 / 46.0).cos();
        add(f, 0.16 / h as f64 * t, 0.0, 0.4);
    }
    out
}

/// Un geste a juger : la fenetre ou il s'entend, et ses regimes de reference.
struct Shot {
    what: String,
    win: (usize, usize),
    refs: Vec<(usize, usize)>,
}

/// Le scenario d'un effet, et ses gestes.
struct Bench {
    low: bool,
    /// Ce qu'un tour de l'effet dure de plus que 250 ms (un motif au temps).
    turn: f64,
    text: String,
    at: usize,
    block: usize,
    shots: Vec<Shot>,
}

impl Bench {
    fn line(&mut self, s: &str) {
        self.text.push_str(s);
        self.text.push('\n');
    }

    fn set(&mut self, n: usize, v: f64) {
        let _ = writeln!(self.text, "set {n} {v:.9}");
    }

    /// Joue `s` secondes ; rend la fenetre jouee.
    fn run(&mut self, s: f64) -> (usize, usize) {
        let n = ((s * SR as f64 / 512.0).round().max(1.0) as usize) * 512;
        let _ = writeln!(self.text, "run {n}");
        let a = self.at;
        self.at += n;
        (a, self.at)
    }

    /// Joue jusqu'au regime etabli ; rend sa fin (les 250 dernieres ms, ou un
    /// tour entier d'un effet cale au temps).
    fn settle(&mut self, s: f64) -> (usize, usize) {
        let (_, b) = self.run(s + self.turn);
        (b - SR / 4 - (self.turn * SR as f64) as usize, b)
    }

    /// Un saut, juge entre deux regimes : `go` ecrit le geste.
    fn jump(
        &mut self,
        what: String,
        before: (usize, usize),
        between: &[(usize, usize)],
        go: impl FnOnce(&mut Bench),
    ) -> (usize, usize) {
        go(self);
        let a = self.at;
        let after = self.settle(0.5);
        let mut refs = vec![before, after];
        refs.extend_from_slice(between);
        self.shots.push(Shot {
            what,
            win: (a, a + SR * 12 / 100),
            refs,
        });
        after
    }

    /// Une courbe de valeurs jouee pendant `s` secondes, une valeur toutes les
    /// `hold` trames (0 : une par bloc), dans des blocs de `block`.
    fn curve(
        &mut self,
        n: usize,
        s: f64,
        block: usize,
        hold: usize,
        f: impl Fn(f64) -> f64,
    ) -> (usize, usize) {
        let _ = writeln!(self.text, "block {block}");
        let total = ((s * SR as f64) as usize).div_ceil(512) * 512;
        let step = hold.max(block);
        let a = self.at;
        let mut t = 0;
        while t < total {
            self.set(n, f(t as f64 / total as f64));
            let _ = writeln!(self.text, "run {step}");
            t += step;
            self.at += step;
        }
        let _ = writeln!(self.text, "block {}", self.block);
        (a, self.at)
    }
}

/// Un curseur est-il une liste (des noms, ou un pas entier) ?
fn is_list(kind: Kind, n: usize) -> bool {
    let head = format!("slider{n}:");
    kind.text()
        .lines()
        .find(|l| l.starts_with(&head))
        .is_some_and(|l| l.contains('{') || l.contains(",1>"))
}

/// Les reglages ou les gestes d'un effet s'entendent : (curseur, valeur).
fn context(k: Kind) -> &'static [(usize, f64)] {
    match k {
        Kind::Chorus => &[(4, 50.0)],
        Kind::Comb => &[(2, 90.0)],
        Kind::Compressor => &[(1, -30.0), (2, 8.0)],
        Kind::Delay => &[(1, 120.0), (3, 60.0)],
        Kind::Filter => &[(2, 60.0), (4, 6.0)],
        Kind::Flanger => &[(4, 70.0)],
        Kind::FreqShift => &[(2, 50.0)],
        Kind::Gate => &[(1, -30.0)],
        Kind::LoFi => &[(1, 100.0), (4, 0.0), (5, 0.0)],
        Kind::PhaseDist => &[(1, 60.0)],
        Kind::Phaser => &[(4, 60.0)],
        Kind::Disperser => &[(2, 24.0)],
        Kind::Ladder => &[(2, 60.0), (3, 12.0)],
        Kind::NonlinFilter => &[(2, 60.0)],
        Kind::Pitch => &[(1, 5.0)],
        Kind::Reverser => &[(1, 120.0)],
        Kind::Stutter => &[(1, 100.0), (6, 3.0)],
        Kind::TapeStop => &[(1, 40.0)],
        Kind::Transient => &[(1, 60.0), (2, 60.0)],
        Kind::Tremolo => &[(3, 100.0), (4, 60.0)],
        _ => &[],
    }
}

/// Les reglages ou le transport s'entend.
fn synced(k: Kind) -> Option<&'static [(usize, f64)]> {
    match k {
        Kind::Delay => Some(&[(2, 2.0)]),
        Kind::Reverser => Some(&[(2, 1.0)]),
        Kind::Stutter => Some(&[(1, 100.0)]),
        Kind::TranceGate => Some(&[(1, 1.0)]),
        Kind::Tremolo => Some(&[(2, 7.0), (4, 0.0)]),
        _ => None,
    }
}

/// Le rapport (dB) qu'un geste ne depasse pas. Le Bitcrusher FABRIQUE des
/// marches, et les grains du Granular se croisent au hasard, chacun a sa
/// hauteur : leurs gestes se jugent de plus loin. Pres d'un bit, une onde
/// grave bascule entre deux marches de toute l'echelle (le son du reglage).
fn limit(fx: &str, what: &str) -> f64 {
    let is = |k: Kind| fx == k.spec().title;
    if is(Kind::Bitcrusher) && what.starts_with("Bits") && what.ends_with("(grave)") {
        f64::INFINITY
    } else if is(Kind::Bitcrusher) || is(Kind::Granular) {
        2.0 * LIMIT
    } else {
        LIMIT
    }
}

/// Un tirage rejouable.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        (z >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn scenario(k: Kind, block: usize, rolls: usize, low: bool) -> Bench {
    let mut b = Bench {
        low,
        turn: if k == Kind::Stutter { 0.75 } else { 0.0 },
        text: String::new(),
        at: 0,
        block,
        shots: Vec::new(),
    };
    let sl: Vec<&Slider> = k.sliders().iter().filter(|s| !is_meter(&s.label)).collect();
    let base = |s: &Slider| -> f64 {
        if let Some((_, v)) = context(k).iter().find(|(n, _)| *n == s.n) {
            *v
        } else if s.label.starts_with("Mix") {
            100.0
        } else {
            s.def
        }
    };
    let _ = writeln!(b.text, "block {block}\nplay 1\nbeat 0");
    for s in &sl {
        b.set(s.n, base(s));
    }
    b.settle(0.6);
    for s in &sl {
        let at = |x: f64| s.value(x).unwrap_or(s.lo + x * (s.hi - s.lo));
        if is_list(k, s.n) {
            let (lo, hi) = (s.lo.round() as i64, s.hi.round() as i64);
            b.set(s.n, s.lo);
            let mut before = b.settle(0.5);
            let mut vals: Vec<i64> = (lo + 1..=hi).collect();
            vals.push(lo);
            let mut from = lo;
            for v in vals {
                before = b.jump(format!("{} {from}->{v}", s.label), before, &[], |b| {
                    b.set(s.n, v as f64)
                });
                from = v;
            }
        } else {
            // les reglages traverses, chacun en regime etabli
            let tour: Vec<(usize, usize)> = [0.75, 0.5, 0.25, 0.0]
                .iter()
                .map(|x| {
                    b.set(s.n, at(*x));
                    b.settle(0.5)
                })
                .collect();
            let hi = b.jump(format!("{} saut bas->haut", s.label), tour[3], &tour, |b| {
                b.set(s.n, s.hi)
            });
            let lo = b.jump(format!("{} saut haut->bas", s.label), hi, &tour, |b| {
                b.set(s.n, s.lo)
            });
            let mut refs = tour;
            refs.extend([hi, lo]);
            // les crans et la modulation, contre les memes presque continus
            let gestures: [(&str, f64, usize, f64); 2] =
                [("crans", 0.2, 1024, 0.25), ("modulation", 0.35, 0, 2.0)];
            for (what, secs, hold, turns) in gestures {
                let f = |t: f64| at(0.5 - 0.5 * (t * turns * 2.0 * std::f64::consts::TAU).cos());
                b.set(s.n, s.lo);
                b.run(0.15);
                let win = b.curve(s.n, secs, block, hold, f);
                b.set(s.n, s.lo);
                b.run(0.15);
                refs.push(b.curve(s.n, secs, 16, 0, f));
                b.shots.push(Shot {
                    what: format!("{} {what}", s.label),
                    win,
                    refs: refs.clone(),
                });
            }
        }
        b.set(s.n, base(s));
        b.run(0.15);
    }
    // ROLL : tout saute a la fois
    let mut rng = Rng(k as u64 * 977 + 5);
    let put = |b: &mut Bench, x: &[f64]| {
        for (s, x) in sl.iter().zip(x) {
            // les bruits du Lo-Fi sont son metier, pas un clic
            let noise = k == Kind::LoFi && (s.n == 4 || s.n == 5);
            let v = s.value(*x).unwrap_or(s.lo + x * (s.hi - s.lo));
            let v = if is_list(k, s.n) { v.round() } else { v };
            b.set(s.n, if noise { 0.0 } else { v });
        }
    };
    let mut from: Vec<f64> = sl.iter().map(|s| s.norm(base(s)).unwrap_or(0.5)).collect();
    let mut before = b.settle(0.5);
    for i in 0..rolls {
        // un tirage sur deux ne bouge qu'un curseur, depuis un reglage tire
        let one = (i % 2 == 1).then(|| (rng.next() * sl.len() as f64) as usize);
        let to: Vec<f64> = sl
            .iter()
            .enumerate()
            .map(|(j, s)| {
                let x = rng.next();
                if one.is_some_and(|o| o != j) {
                    from[j]
                } else if s.label.starts_with("Mix") {
                    // un Mix a zero ne laisse rien entendre
                    0.6 + 0.4 * x
                } else if k == Kind::Stutter && s.n == 6 {
                    // Pitch s'ajoute a chaque repetition : seize fois trois
                    // demi-tons, c'est un son replie, pas un clic
                    0.45 + 0.1 * x
                } else {
                    x
                }
            })
            .collect();
        // deux reglages entre les deux tirages, en regime etabli
        let between: Vec<(usize, usize)> = [0.33, 0.67]
            .iter()
            .map(|t| {
                let x: Vec<f64> = from.iter().zip(&to).map(|(a, z)| a + t * (z - a)).collect();
                put(&mut b, &x);
                b.settle(0.5)
            })
            .collect();
        put(&mut b, &from);
        b.settle(0.5);
        let what = match one {
            Some(o) => format!("{} seul, tirage {i}", sl[o].label),
            None => format!("ROLL {i}"),
        };
        before = b.jump(what, before, &between, |b| put(b, &to));
        from = to;
    }
    if let Some(sync) = synced(k) {
        for s in &sl {
            let v = sync.iter().find(|(n, _)| *n == s.n);
            b.set(s.n, v.map_or(base(s), |(_, v)| *v));
        }
        b.line("beat 0");
        let mut before = b.settle(1.0);
        // l'arret : `beat_position` ne bouge plus, l'horloge de l'effet si
        for (what, cmd) in [
            ("transport : arret", "play 0"),
            ("transport : depart", "play 1\nbeat 0"),
            ("transport : saut", "beat 0.31"),
            ("transport : saut encore", "beat 3.55"),
            ("tempo 120->97", "tempo 97"),
            ("tempo 97->140", "tempo 140"),
        ] {
            before = b.jump(what.to_string(), before, &[], |b| b.line(cmd));
        }
    }
    b
}

/// Un passe-haut de Butterworth d'ordre 8 a 10 kHz : 56 dB a 5 kHz.
struct Hp {
    c: [[f64; 5]; 4],
    z: [[f64; 2]; 4],
}

impl Hp {
    fn new() -> Hp {
        let w = std::f64::consts::TAU * 10000.0 / SR as f64;
        let mut c = [[0.0; 5]; 4];
        for (i, c) in c.iter_mut().enumerate() {
            let q = 1.0 / (2.0 * (std::f64::consts::PI * (2 * i + 1) as f64 / 16.0).cos());
            let (sn, cs) = w.sin_cos();
            let al = sn / (2.0 * q);
            let a0 = 1.0 + al;
            *c = [
                (1.0 + cs) / 2.0 / a0,
                -(1.0 + cs) / a0,
                (1.0 + cs) / 2.0 / a0,
                -2.0 * cs / a0,
                (1.0 - al) / a0,
            ];
        }
        Hp {
            c,
            z: [[0.0; 2]; 4],
        }
    }

    fn step(&mut self, mut x: f64) -> f64 {
        for (c, z) in self.c.iter().zip(self.z.iter_mut()) {
            let y = c[0] * x + z[0];
            z[0] = c[1] * x - c[3] * y + z[1];
            z[1] = c[2] * x - c[4] * y;
            x = y;
        }
        x
    }
}

/// Un geste mesure : le pire rapport (dB) au regime etabli.
struct Found {
    fx: String,
    block: usize,
    what: String,
    db: f64,
    /// La crete au-dessus de 10 kHz, en dB sous le niveau de l'entree.
    hf: f64,
    /// Sa place apres le geste, en ms, et dans le son joue.
    at_ms: f64,
    frame: usize,
}

/// Les deux entrees : l'accord et la dent de scie, les deux graves.
const IN: [&str; 2] = ["accord.f64", "grave.f64"];

/// Joue le scenario d'un JSFX et juge ses gestes.
fn judge(exe: &std::path::Path, work: &Work, fx: &str, src: &str, b: &Bench) -> Vec<Found> {
    let tag = format!("{}_{}_{}", fx.replace([' ', '/'], ""), b.block, b.low);
    // la fenetre de l'effet importe un fichier que REAPER seul sait trouver
    let cut = src.find("\n@gfx").map_or(src, |i| &src[..i + 1]);
    let jsfx = work.file(&format!("{tag}.jsfx"));
    std::fs::write(&jsfx, cut).unwrap();
    let input = work.root.join(IN[usize::from(b.low)]);
    let dump = work.file(&format!("{tag}.f64"));
    let sc = work.file(&format!("{tag}.txt"));
    let text = format!(
        "srate {SR}\ninput {} 2\ndump {} 2\n{}",
        input.display(),
        dump.display(),
        b.text
    );
    std::fs::write(&sc, text).unwrap();
    let out = Command::new(exe)
        .arg(&jsfx)
        .arg(&sc)
        .current_dir(&work.root)
        .output()
        .expect("eelrun");
    let said = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(!said.contains("ERREUR"), "{fx} : {said}");
    assert!(
        said.contains(&format!("input {SR}")),
        "eelrun ne connait pas `input` : le reconstruire (tools/eel_real/build.cmd)"
    );
    let raw = std::fs::read(&dump).unwrap();
    if !keep() {
        let _ = std::fs::remove_file(&dump);
    }
    let y: Vec<f64> = raw
        .chunks_exact(8)
        .map(|c| f64::from_le_bytes(c.try_into().unwrap()))
        .collect();
    let frames = y.len() / 2;
    assert_eq!(frames, b.at, "{fx} : trames jouees");
    // par trame, le pire des deux canaux : [crete > 10 kHz, derivee seconde,
    // niveau]
    let mut m = vec![[0.0f32; 3]; frames];
    for ch in 0..2 {
        let mut hp = Hp::new();
        let (mut x1, mut x2) = (0.0, 0.0);
        for (i, m) in m.iter_mut().enumerate() {
            let x = y[2 * i + ch];
            assert!(x.is_finite(), "{fx} : la sortie n'est plus un nombre");
            let h = hp.step(x).abs() as f32;
            let d = (x - 2.0 * x1 + x2).abs() as f32;
            x2 = x1;
            x1 = x;
            m[0] = m[0].max(h);
            m[1] = m[1].max(d);
            m[2] = m[2].max(x.abs() as f32);
        }
    }
    let top = |(a, z): (usize, usize), w: usize| -> (f64, usize) {
        let mut best = (0.0f32, a);
        for (i, v) in m[a.min(frames)..z.min(frames)].iter().enumerate() {
            if v[w] > best.0 {
                best = (v[w], a + i);
            }
        }
        (f64::from(best.0), best.1)
    };
    // -50 dB sous la crete du son ; une marche de hauteur 1 donne une derivee
    // seconde de 1 et une crete aigue de 0,6
    let floor = [0.00316, 0.0053];
    b.shots
        .iter()
        .map(|s| {
            let mut worst = (f64::MIN, 0);
            // le niveau de l'entree, ou celui de la sortie si elle est plus forte
            let level = top(s.win, 2).0.max(0.5);
            for (w, floor) in floor.iter().enumerate() {
                let r = s
                    .refs
                    .iter()
                    .map(|r| top(*r, w).0)
                    .fold(floor * level, f64::max);
                let (v, at) = top(s.win, w);
                let db = 20.0 * (v.max(1e-12) / r).log10();
                if db > worst.0 {
                    worst = (db, at);
                }
            }
            Found {
                fx: fx.to_string(),
                block: b.block,
                what: format!("{}{}", s.what, if b.low { " (grave)" } else { "" }),
                db: worst.0,
                hf: 20.0 * (top(s.win, 0).0.max(1e-9) / 0.5).log10(),
                at_ms: (worst.1 - s.win.0) as f64 * 1000.0 / SR as f64,
                frame: worst.1,
            }
        })
        .collect()
}

/// Joue des travaux sur trois fils.
fn all(jobs: Vec<(String, String, Bench)>, exe: &std::path::Path, work: &Work) -> Vec<Found> {
    let next = AtomicUsize::new(0);
    let found = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..3 {
            s.spawn(|| {
                while let Some((fx, src, b)) = jobs.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let f = judge(exe, work, fx, src, b);
                    found.lock().unwrap().extend(f);
                }
            });
        }
    });
    let mut f = found.into_inner().unwrap();
    f.sort_by(|a, b| b.db.total_cmp(&a.db));
    f
}

fn table(f: &[Found]) -> String {
    let mut s = String::from("  dB   >10k dB   a ms  bloc  effet : geste (trame)\n");
    for x in f {
        let _ = writeln!(
            s,
            "{:5.1}  {:7.1}  {:6.1}  {:4}  {} : {} ({})",
            x.db, x.hf, x.at_ms, x.block, x.fx, x.what, x.frame
        );
    }
    s
}

fn house(blocks: &[usize], rolls: usize) -> Option<Vec<Found>> {
    let Some(exe) = eelrun() else {
        println!("eelrun absent (tools/eel_real/build.cmd) : le banc des clics ne juge rien");
        return None;
    };
    let work = Work::new(&format!("maison{}", blocks.len()));
    for (low, name) in [(false, IN[0]), (true, IN[1])] {
        let bytes: Vec<u8> = signal(low).iter().flat_map(|v| v.to_le_bytes()).collect();
        std::fs::write(work.file(name), bytes).unwrap();
    }
    let only = std::env::var("CLICS").unwrap_or_default().to_lowercase();
    let mut jobs = Vec::new();
    for k in ALL {
        let name = k.spec().title;
        if !only.is_empty() && !only.split(',').any(|o| o == name.to_lowercase()) {
            continue;
        }
        for &block in blocks {
            for low in [false, true] {
                jobs.push((
                    name.to_string(),
                    k.text().to_string(),
                    scenario(k, block, rolls, low),
                ));
            }
        }
    }
    Some(all(jobs, &exe, &work))
}

#[test]
fn no_slider_of_a_house_effect_clicks() {
    let Some(f) = house(&[128], 10) else { return };
    let bad: Vec<Found> = f
        .into_iter()
        .filter(|x| x.db > limit(&x.fx, &x.what))
        .collect();
    assert!(
        bad.is_empty(),
        "{} gestes cliquent (plus de {LIMIT} dB au-dessus du regime etabli) :\n{}",
        bad.len(),
        table(&bad)
    );
}

/// Le grand banc : trois tailles de bloc, plus de tirages, le classement.
#[test]
#[ignore = "long : le classement entier, trois tailles de bloc"]
fn every_block_size_and_the_whole_ranking() {
    let Some(f) = house(&[64, 128, 512], 32) else {
        return;
    };
    println!("{}", table(&f[..f.len().min(120)]));
    let bad = f.iter().filter(|x| x.db > limit(&x.fx, &x.what)).count();
    assert_eq!(bad, 0, "gestes qui cliquent");
}

/// Le bridge : le moteur du pad, une figure, une macro ou le transport font
/// sauter sa cible ; ses sorties y vont en 20 ms, et y arrivent juste.
#[test]
fn a_pad_jump_is_spread() {
    let Some(exe) = eelrun() else { return };
    let jsfx = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../cp_module/src/fxc_jsfx/FX Constellation Bridge.jsfx"
    );
    let work = Work::new("bridge");
    let sc = work.file("bridge.txt");
    // un clic sur le pad, une macro ; le cercle, le carre, plus rien ; le
    // depart du transport en marche
    let text = "srate 48000\nblock 128\ntrace 4 5 15\nplay 0\nrun 4800\n\
        set 1 1\nset 2 0\nset 7 1\nrun 1920\n\
        set 23 2\nset 24 3\nset 31 1\nrun 9600\nset 29 1\nrun 9600\n\
        play 1\ninit\nrun 9600\nset 23 0\nrun 9600\n";
    std::fs::write(&sc, text).unwrap();
    let out = Command::new(exe)
        .arg(jsfx)
        .arg(&sc)
        .output()
        .expect("eelrun");
    let said = String::from_utf8_lossy(&out.stdout).into_owned();
    let rows: Vec<Vec<f64>> = said
        .lines()
        .filter_map(|l| l.strip_prefix("trace "))
        .map(|l| {
            l.split_whitespace()
                .filter_map(|x| x.parse().ok())
                .collect()
        })
        .collect();
    // la fin des 40 ms qui suivent le clic
    let there = rows.iter().find(|r| r[0] == 6720.0).expect("la trame 6720");
    assert_eq!(there[1..], [1.0, 0.0, 1.0]);
    assert!(rows.len() > 300);
    let most = 128.0 / (0.02 * 48000.0) + 1e-9;
    for w in rows.windows(2) {
        for (a, z) in w[0][1..].iter().zip(&w[1][1..]) {
            assert!((z - a).abs() <= most, "trame {} : {a} -> {z}", w[1][0]);
        }
    }
}
