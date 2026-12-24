//! Les kits mesures comme un ingenieur les mesure (personne n'ecoute ici),
//! et des planches dans `%TEMP%` : `cp_drums_<kit>.png` (l'onde et le
//! spectrogramme de chaque coup), `cp_drums_mesures.txt`.

use cp_gfx::text::{Font, TextCache};
use cp_gfx::{Canvas, Color, Scratch, Surface, png};
use cp_sampler::{P, PADS};
use cp_sys::font::GdiGlyphs;

use super::*;

fn synths() -> impl Iterator<Item = (&'static Kit, kits::Recipe)> {
    KITS.iter().filter_map(|k| Some((k, k.make?)))
}

/// Tous les coups synthetises, une fois pour tous les essais.
fn hits() -> &'static [(&'static Kit, Vec<Hit>)] {
    static H: std::sync::OnceLock<Vec<(&'static Kit, Vec<Hit>)>> = std::sync::OnceLock::new();
    H.get_or_init(|| {
        synths()
            .map(|(k, m)| (k, Role::ALL.iter().map(|r| render(m, *r)).collect()))
            .collect()
    })
}

fn repo() -> &'static std::path::Path {
    std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/kits"))
}

/// Les huit kits : les synthetises, et les enregistres relus du depot.
fn all() -> impl Iterator<Item = &'static (&'static Kit, Vec<Hit>)> {
    static R: std::sync::OnceLock<Vec<(&'static Kit, Vec<Hit>)>> = std::sync::OnceLock::new();
    let rec = R.get_or_init(|| {
        let read = |k: &Kit, p: &str| {
            let f = std::fs::read(repo().join(k.name).join(format!("{p}.wav"))).unwrap();
            assert!(wav::untouched(&f), "{} {p}", k.name);
            wav::decode(&f).unwrap()
        };
        KITS.iter()
            .filter(|k| k.make.is_none())
            .map(|k| (k, k.pads.iter().map(|p| read(k, p)).collect()))
            .collect()
    });
    hits().iter().chain(rec)
}

/// Un dossier neuf pour un essai.
fn fresh(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("cp_drums_{name}_{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn le_meme_rendu_a_chaque_fois() {
    for (i, (k, m)) in synths().enumerate() {
        for role in Role::ALL {
            assert_eq!(
                render(m, role),
                hits()[i].1[role.pad()],
                "{} {role:?}",
                k.name
            );
        }
    }
}

#[test]
fn un_coup_part_tout_de_suite_et_finit_a_zero() {
    for (k, v) in all() {
        for (role, h) in Role::ALL.iter().zip(v) {
            let what = format!("{} {role:?}", k.name);
            let late = measure::onset_ms(&h.envelope());
            assert!(late < 1.0, "{what} : {late}");
            for x in [Some(&h.l), h.r.as_ref()].into_iter().flatten() {
                assert!(x.iter().all(|v| v.is_finite()), "{what}");
                assert_eq!(x[0], 0.0, "{what}");
                assert_eq!(x[x.len() - 1], 0.0, "{what}");
                // La fin : la derniere milliseconde ne s'entend plus.
                let end = measure::peak(&x[x.len() - SR / 1000..]);
                assert!(end < 1e-3, "{what} : {end}");
                // Rien de continu.
                let dc = x.iter().map(|v| f64::from(*v)).sum::<f64>() / x.len() as f64;
                assert!(dc.abs() < 0.004, "{what} : {dc}");
            }
            assert!(h.r.as_ref().is_none_or(|r| r.len() == h.l.len()), "{what}");
        }
    }
}

/// La balance : la crete ne passe pas son plafond, et deux coups a la meme
/// place dans deux kits s'entendent aussi fort.
#[test]
fn les_kits_se_valent() {
    for role in Role::ALL {
        let (want, ceil) = role.level();
        for (k, v) in all() {
            let h = &v[role.pad()];
            let (p, l) = (measure::db(h.peak()), h.loudness());
            let what = format!("{} {role:?} : crete {p:.1}, niveau {l:.1}", k.name);
            assert!(p <= ceil + 0.01, "{what}");
            assert!(l <= want + 0.05 && l > want - 2.0, "{what}");
        }
    }
}

/// Des caracteres vraiment differents : la meme place, d'un kit a l'autre,
/// ni la meme brillance ni la meme duree.
#[test]
fn les_kits_ne_se_ressemblent_pas() {
    for role in Role::ALL {
        let v: Vec<(f64, f64)> = hits()
            .iter()
            .map(|(_, v)| &v[role.pad()].l)
            .map(|x| (measure::centroid(x).log2(), measure::length_ms(x).log2()))
            .collect();
        for i in 0..v.len() {
            for j in 0..i {
                let d = (v[i].0 - v[j].0).hypot(v[i].1 - v[j].1);
                assert!(
                    d > 0.08,
                    "{role:?} : {} et {}",
                    hits()[i].0.name,
                    hits()[j].0.name
                );
            }
        }
    }
}

/// La hauteur d'une grosse caisse une fois posee : ses passages par zero.
fn settled(x: &[f32], from: f64, to: f64) -> f64 {
    let at = |s: f64| (s * SR as f64) as usize;
    let mut up = Vec::new();
    for i in at(from)..at(to) {
        let (a, b) = (x[i], x[i + 1]);
        if a < 0.0 && b >= 0.0 {
            up.push(i as f64 + f64::from(-a) / f64::from(b - a));
        }
    }
    (up.len() - 1) as f64 * SR as f64 / (up[up.len() - 1] - up[0])
}

#[test]
fn la_grosse_caisse_du_trap_est_un_fa() {
    let hz = settled(&hits()[3].1[0].l, 0.3, 1.2);
    assert!((hz - 43.654).abs() < 0.3, "{hz}");
}

#[test]
fn seize_places_et_des_presets_justes() {
    for k in &KITS {
        let mut names = k.pads.to_vec();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), PADS, "{} : deux pads du meme nom", k.name);
        assert_eq!(cp_sampler::preset::clean_name(k.name), k.name);
        let pr = preset(k);
        assert_eq!(pr.gain, 0.0);
        for (i, pad) in pr.pads.iter().enumerate() {
            assert_eq!(pad.get(P::Key), 36.0 + i as f64);
            assert_eq!(pad.get(P::Volume), 0.0);
            assert_eq!(pad.get(P::Out), 0.0);
            let p = pad.path.as_deref().unwrap();
            let (kk, ii) = files::of_path(p).unwrap();
            assert_eq!((kk.name, ii), (k.name, i));
        }
        let ch = |r: Role| pr.pads[r.pad()].get(P::Choke);
        assert!(ch(Role::ClosedHat) > 0.0);
        assert_eq!(ch(Role::ClosedHat), ch(Role::OpenHat));
        assert_eq!(ch(Role::PedalHat), ch(Role::OpenHat));
        assert_ne!(ch(Role::Kick), ch(Role::OpenHat));
        // Le preset passe par son texte sans rien perdre.
        let text = cp_sampler::preset::encode_kit(&pr);
        assert_eq!(cp_sampler::preset::decode_kit(&text), Some(pr));
    }
    assert!(files::of_path("CP_Studio/sampler/factory/Eight/Autre.wav").is_none());
    assert!(files::of_path("ailleurs/Eight/Kick.wav").is_none());
    assert!(files::of_path("é").is_none());
}

#[test]
fn le_wav_se_relit_et_sa_marque_aussi() {
    for h in [&hits()[0].1[1], &hits()[0].1[3]] {
        let f = wav::encode(h, 7);
        assert_eq!(wav::mark(&f).unwrap().version, 7);
        assert_eq!(wav::mark(&f[..200]), wav::mark(&f));
        assert!(wav::untouched(&f));
        let back = wav::decode(&f).unwrap();
        assert_eq!(back.l.len(), h.l.len());
        assert_eq!(back.r.is_some(), h.r.is_some());
        let far = back
            .l
            .iter()
            .zip(&h.l)
            .fold(0f32, |a, (x, y)| a.max((x - y).abs()));
        assert!(far < 2e-7 * 4.0, "{far}");
        let mut other = f.clone();
        let at = other.len() - 200;
        other[at] ^= 0x10;
        assert!(!wav::untouched(&other));
    }
    assert!(wav::mark(b"RIFF").is_none());
    assert!(wav::mark(&[0; 300]).is_none());
}

#[test]
fn les_fichiers_se_font_se_refont_et_ne_s_ecrasent_pas() {
    let data = fresh("fichiers");
    let kit = Kit::find("minimal").unwrap();
    let all: Vec<usize> = (0..PADS).collect();
    assert!(files::ready(&data, kit));
    assert!(!files::ready(&data, Kit::find("Jazz").unwrap()));
    assert_eq!(files::ensure(&data, kit, &all).unwrap(), 16);
    let at = |i: usize| data.join(files::path(kit, i));
    for i in 0..PADS {
        let f = std::fs::read(at(i)).unwrap();
        assert_eq!(wav::mark(&f).unwrap().version, VERSION);
        assert!(!at(i).with_extension("part").exists());
    }
    // Rien a refaire.
    assert_eq!(files::ensure(&data, kit, &all).unwrap(), 0);
    // Un fichier efface revient, lui seul.
    std::fs::remove_file(at(3)).unwrap();
    assert_eq!(files::ensure(&data, kit, &all).unwrap(), 1);
    // Une vieille version se refait ; la meme, retouchee, reste.
    let old = wav::encode(&hits()[0].1[0], VERSION + 1);
    std::fs::write(at(0), &old).unwrap();
    let mut mine = old.clone();
    let n = mine.len();
    mine[n - 400] ^= 0x20;
    std::fs::write(at(1), &mine).unwrap();
    // Un fichier d'ailleurs reste, meme sans rien de lisible.
    std::fs::write(at(2), b"a moi").unwrap();
    assert_eq!(files::ensure(&data, kit, &all).unwrap(), 1);
    assert_eq!(std::fs::read(at(1)).unwrap(), mine);
    assert_eq!(std::fs::read(at(2)).unwrap(), b"a moi");
    assert_eq!(
        wav::mark(&std::fs::read(at(0)).unwrap()).unwrap().version,
        VERSION
    );
}

#[test]
fn les_kits_enregistres_se_posent_sans_rien_ecraser() {
    let data = fresh("installes");
    let jazz = Kit::find("Jazz").unwrap();
    assert_eq!(files::install(repo(), &data).unwrap(), 32);
    assert!(files::ready(&data, jazz));
    for f in files::PAPERS {
        assert!(data.join(files::DIR).join(f).is_file());
    }
    assert_eq!(files::install(repo(), &data).unwrap(), 0);
    // Le notre, d'une autre version : remplace. Le sien : garde.
    let at = |i: usize| data.join(files::path(jazz, i));
    std::fs::copy(at(5), at(0)).unwrap();
    std::fs::write(at(1), b"a moi").unwrap();
    assert_eq!(files::install(repo(), &data).unwrap(), 1);
    assert_ne!(std::fs::read(at(0)).unwrap(), std::fs::read(at(5)).unwrap());
    assert_eq!(std::fs::read(at(1)).unwrap(), b"a moi");
    // Le depot reste leger.
    let size: u64 = KITS
        .iter()
        .filter(|k| k.make.is_none())
        .flat_map(|k| {
            k.pads
                .iter()
                .map(|p| repo().join(k.name).join(format!("{p}.wav")))
        })
        .map(|p| std::fs::metadata(p).unwrap().len())
        .sum();
    assert!(size < 6_000_000, "{size}");
}

/// Le premier clic sur un kit attend ce rendu.
#[test]
#[ignore = "une mesure de temps : a lancer seule"]
fn un_kit_se_fait_en_un_clin_d_oeil() {
    let data = fresh("temps");
    let all: Vec<usize> = (0..PADS).collect();
    for (k, _) in synths() {
        let t = std::time::Instant::now();
        files::ensure(&data, k, &all).unwrap();
        let ms = t.elapsed().as_millis();
        println!("{} : {ms} ms", k.name);
        assert!(ms < 500, "{} : {ms} ms", k.name);
    }
}

// ---------------------------------------------------------------------------
// Les mesures et les planches
// ---------------------------------------------------------------------------

fn row(kit: &Kit, role: Role, h: &Hit) -> String {
    format!(
        "{:11}{:12}{}  {:6.1}  {:6.1}  {:7.0}  {:7.0}  {:7.0}  {:5.2}\n",
        kit.name,
        kit.pads[role.pad()],
        if h.r.is_some() { 2 } else { 1 },
        measure::db(h.peak()),
        h.loudness(),
        measure::centroid(&h.l),
        measure::strongest(&h.l),
        measure::length_ms(&h.envelope()),
        measure::onset_ms(&h.envelope()),
    )
}

#[test]
fn mesures() {
    let mut s = String::from(
        "Kit        Pad         ch  crete    LUFS   centre  hauteur    duree  depart\n\
         \x20                          dB  (100ms)       Hz       Hz       ms      ms\n",
    );
    for (k, v) in all() {
        for (role, h) in Role::ALL.iter().zip(v) {
            s.push_str(&row(k, *role, h));
        }
        s.push('\n');
    }
    std::fs::write(std::env::temp_dir().join("cp_drums_mesures.txt"), &s).unwrap();
    println!("{s}");
}

/// Du noir au blanc par le violet et l'orange : 80 dB.
fn heat(db: f64) -> u32 {
    let u = ((db + 80.0) / 80.0).clamp(0.0, 1.0) as f32;
    let stops = [
        (0.0, [6.0, 6.0, 12.0]),
        (0.35, [72.0, 20.0, 110.0]),
        (0.65, [214.0, 70.0, 66.0]),
        (0.85, [252.0, 176.0, 66.0]),
        (1.0, [255.0, 252.0, 224.0]),
    ];
    let k = (1..stops.len()).find(|k| u <= stops[*k].0).unwrap_or(4);
    let (a, b) = (stops[k - 1], stops[k]);
    let t = (u - a.0) / (b.0 - a.0);
    let c: Vec<u32> = (0..3)
        .map(|i| (a.1[i] + (b.1[i] - a.1[i]) * t) as u32)
        .collect();
    0xFF00_0000 | c[0] << 16 | c[1] << 8 | c[2]
}

const TILE: (i32, i32) = (300, 196);
/// Le temps que montre une tuile : le meme pour tout le kit.
const SPAN: f64 = 0.6;

pub(crate) fn sheet(name: &str, pads: &[&str], v: &[Hit]) {
    let (tw, th) = TILE;
    let (w, h) = (tw * 4, th * 4 + 24);
    let mut s = Surface::new(w, h);
    s.px.fill(0xFF16_161A);
    let wave = 44;
    for (i, hit) in v.iter().enumerate() {
        let (x0, y0) = (i as i32 % 4 * tw + 6, i as i32 / 4 * th + 24 + 18);
        let (pw, ph) = (tw - 12, th - 24 - wave);
        let col = SPAN * SR as f64 / f64::from(pw);
        // L'onde, en -1..1.
        for x in 0..pw {
            let a = (f64::from(x) * col) as usize;
            let b = ((f64::from(x) + 1.0) * col) as usize;
            let part = hit.l.get(a..b.min(hit.l.len()).max(a)).unwrap_or(&[]);
            let (lo, hi) = part
                .iter()
                .fold((0f32, 0f32), |(l, h), v| (l.min(*v), h.max(*v)));
            let mid = wave as f32 / 2.0;
            for y in (mid - hi * mid) as i32..=(mid - lo * mid) as i32 {
                s.px[((y0 + y.clamp(0, wave - 1)) * w + x0 + x) as usize] = 0xFF8F_B8D8;
            }
        }
        // Le spectrogramme : 30 Hz a 20 kHz en octaves, 80 dB sous la crete.
        let cols: Vec<Vec<f64>> = (0..pw)
            .map(|x| {
                let c = (f64::from(x) * col) as usize;
                // Deux tranches : longue pour le grave, courte pour l'aigu.
                let long = measure::spectrum(&hit.l, c, 4096);
                let short = measure::spectrum(&hit.l, c, 512);
                (0..ph)
                    .map(|y| {
                        let u = 1.0 - f64::from(y) / f64::from(ph);
                        let hz = 30.0 * (20_000.0f64 / 30.0).powf(u);
                        let of = |sp: &[f64], n: f64| {
                            sp[((hz * n / SR as f64).round() as usize).min(sp.len() - 1)]
                        };
                        // D'une tranche a l'autre en deux octaves ; un souffle
                        // s'etale sur huit fois plus de raies dans la longue.
                        let u = ((hz / 600.0).log2() / 2.0).clamp(0.0, 1.0);
                        of(&long, 4096.0).powf(1.0 - u) * (of(&short, 512.0) / 4.0).powf(u)
                    })
                    .collect()
            })
            .collect();
        let top = cols.iter().flatten().fold(1e-12f64, |a, b| a.max(*b));
        for (x, c) in cols.iter().enumerate() {
            for (y, p) in c.iter().enumerate() {
                let at = (y0 + wave + 2 + y as i32) * w + x0 + x as i32;
                s.px[at as usize] = heat(10.0 * (p / top).max(1e-12).log10());
            }
        }
    }
    let mut k = Scratch::default();
    let mut t = TextCache::new(Box::new(GdiGlyphs::new(&["Segoe UI", "Consolas"])));
    let mut cv = Canvas::new(&mut s, &mut k);
    let f = Font::new(0, 12, 600);
    let white = Color {
        r: 235,
        g: 235,
        b: 238,
        a: 255,
    };
    t.draw(
        &mut cv,
        f,
        8.0,
        16.0,
        &format!("{name}   ({SPAN} s, 30 Hz - 20 kHz, 80 dB)"),
        white,
    );
    for (i, hit) in v.iter().enumerate() {
        let (x0, y0) = (i as i32 % 4 * tw + 6, i as i32 / 4 * th + 24);
        let text = format!(
            "{}  {}   {:.1} dB  {:.1} LUFS  {:.0} ms",
            36 + i,
            pads[i],
            measure::db(hit.peak()),
            hit.loudness(),
            measure::length_ms(&hit.l)
        );
        t.draw(&mut cv, f, x0 as f32, y0 as f32 + 12.0, &text, white);
    }
    let p = std::env::temp_dir().join(format!("cp_drums_{}.png", name.to_lowercase()));
    std::fs::write(p, png::encode(&s)).unwrap();
}

#[test]
fn planches() {
    std::thread::scope(|sc| {
        for (k, v) in all() {
            sc.spawn(|| sheet(k.name, &k.pads, v));
        }
    });
}
