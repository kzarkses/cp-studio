//! Le protocole du canal vivant ([`crate::live`]) hors de REAPER : les
//! versions, la cle, les deux tampons, la copie dechiree refusee, et un
//! ecrivain qui ecrit sans arret pendant qu'un lecteur lit (deux fils) :
//! jamais une copie acceptee faite de deux ecritures.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::live::{self, Mem, Take};
use crate::{Point, Preset, Seg, Shape};

/// Une memoire partagee de test : des cases de 64 bits, lues et ecrites
/// dans l'ordre du programme (comme gmem sur x86).
struct Shared(Vec<AtomicU64>);

impl Shared {
    fn new(n: usize) -> Shared {
        Shared((0..n).map(|_| AtomicU64::new(0)).collect())
    }
}

impl Mem for Shared {
    fn read(&self, i: usize) -> f64 {
        f64::from_bits(self.0[i].load(Ordering::SeqCst))
    }
    fn write(&self, i: usize, v: f64) {
        self.0[i].store(v.to_bits(), Ordering::SeqCst);
    }
}

/// Une memoire juste assez grande pour les premieres regions.
fn mem() -> Shared {
    Shared::new(live::region_base(4) + live::REGION)
}

/// Une forme dont chaque hauteur dit `y` (une copie melangee se voit).
fn flat(n: usize, y: f64) -> Shape {
    let pts: Vec<Point> = (0..n)
        .map(|i| Point::new(i as f64 / (n - 1) as f64, y, Seg::Curve(0.5)))
        .collect();
    Shape::from_points(&pts)
}

#[test]
fn a_shape_goes_through_whole_with_its_version() {
    let m = mem();
    let mut s = Preset::Adsr.shape();
    s.phase = 0.25;
    s.sus = 2;
    assert_eq!(live::take(&m, 2, 5, 7.0, 0), Take::Nothing, "rien d'ecrit");
    assert_eq!(live::put(&m, 2, 5, 7.0, &s), 1);
    let w = match live::take(&m, 2, 5, 7.0, 0) {
        Take::Mine(1, w) => w,
        t => panic!("{t:?}"),
    };
    assert_eq!(w, live::words(&s));
    // Les memes nombres que la boite aux lettres, la meme forme relue.
    let back = live::shape_of(&Preset::Adsr.shape(), &w).unwrap();
    assert_eq!(back, s);
    // Deja vue : rien ; la suivante, dans l'autre tampon.
    assert_eq!(live::take(&m, 2, 5, 7.0, 1), Take::Nothing);
    let s2 = flat(9, 0.3);
    assert_eq!(live::put(&m, 2, 5, 7.0, &s2), 2);
    assert_ne!(live::buf_base(2, 5, 1), live::buf_base(2, 5, 2));
    assert_eq!(
        live::take(&m, 2, 5, 7.0, 1),
        Take::Mine(2, live::words(&s2))
    );
    // Les autres slots, les autres regions : rien.
    assert_eq!(live::take(&m, 2, 4, 7.0, 0), Take::Nothing);
    assert_eq!(live::take(&m, 3, 5, 7.0, 0), Take::Nothing);
    // 64 points, la plus grande forme : entiere.
    let big = flat(64, 0.9);
    let v = live::put(&m, 2, 5, 7.0, &big);
    assert_eq!(
        live::take(&m, 2, 5, 7.0, 2),
        Take::Mine(v, live::words(&big))
    );
}

#[test]
fn the_space_has_one_name() {
    assert_eq!(live::NAME_Z.to_str(), Ok(live::NAME));
    // Le JSFX declare le meme espace, et la meme disposition.
    let js = include_str!("../../cp_module/src/fxc_jsfx/FX Constellation - Shapes.jsfx");
    assert!(js.contains(&format!("gmem={}", live::NAME)));
    for (name, v) in [
        ("G_HDR", live::HDR),
        ("G_KEYS", live::KEYS),
        ("G_RHDR", live::RHDR),
        ("G_NREG", live::REGIONS),
    ] {
        assert!(js.contains(&format!("{name} = {v};")), "{name}");
    }
    assert!(js.contains("G_BUF = 4 + MAXP * 4;") && live::BUF == 4 + 4 * crate::MAX_POINTS);
    assert!(js.contains("G_SLOT = 2 + 2 * G_BUF;") && live::SLOT == 2 + 2 * live::BUF);
    assert!(js.contains("G_REGION = G_RHDR + NS * G_SLOT;"));
}

#[test]
fn another_key_is_seen_and_left() {
    let m = mem();
    live::put(&m, 1, 0, 3.0, &flat(4, 0.5));
    // Une autre instance (un effet duplique garde le curseur de region) :
    // la version est vue, la forme laissee.
    assert_eq!(live::take(&m, 1, 0, 4.0, 0), Take::Other(1));
    assert!(matches!(live::take(&m, 1, 0, 3.0, 0), Take::Mine(1, _)));
}

#[test]
fn regions_are_claimed_in_turn_and_marked() {
    let m = mem();
    let a = live::claim(&m, 11.0);
    let b = live::claim(&m, 12.0);
    assert_eq!((a, b), (1, 2));
    assert!(live::owned(&m, a, 11.0) && live::owned(&m, b, 12.0));
    assert!(!live::owned(&m, a, 12.0));
    // Le compteur boucle : la region 1 resservira apres REGIONS autres.
    m.write(live::ALLOC, live::REGIONS as f64);
    assert_eq!(live::claim(&m, 13.0), 1);
    assert!(
        !live::owned(&m, 1, 11.0),
        "reprise : l'ancienne cle ne l'a plus"
    );
    assert_eq!(live::is_region(3.0), Some(3));
    assert_eq!(live::is_region(0.0), None);
    assert_eq!(live::is_region((live::REGIONS + 1) as f64), None);
    assert_eq!(live::is_key(0.0), None);
    assert_eq!(live::is_key(42.0), Some(42.0));
}

/// UNE COPIE DECHIREE : pendant que le lecteur copie la version 2 (tampon
/// 0), l'ecrivain publie la version 3 (tampon 1, sans danger) puis commence
/// la 4 (tampon 0 : celui qu'on copie). La marque le dit : la copie est
/// refusee, la version reste a voir ; relue ensuite, la 4 est entiere.
#[test]
fn a_copy_overwritten_while_read_is_refused() {
    let m = mem();
    let key = 5.0;
    live::put(&m, 1, 3, key, &flat(8, 0.1));
    live::put(&m, 1, 3, key, &flat(8, 0.2));
    // Une version publiee pendant la copie (l'autre tampon) : la copie
    // tient.
    let t = live::take_with(&m, 1, 3, key, 1, |k| {
        if k == 5 {
            live::put(&m, 1, 3, key, &flat(8, 0.3));
        }
    });
    assert_eq!(t, Take::Mine(2, live::words(&flat(8, 0.2))));
    // Deux ecritures pendant la copie : la seconde recrit le tampon copie.
    let t = live::take_with(&m, 1, 3, key, 2, |k| {
        if k == 5 {
            live::put(&m, 1, 3, key, &flat(8, 0.4));
            live::put(&m, 1, 3, key, &flat(8, 0.5));
        }
    });
    assert_eq!(t, Take::Torn);
    // La lecture suivante prend la derniere, entiere.
    assert_eq!(
        live::take(&m, 1, 3, key, 2),
        Take::Mine(5, live::words(&flat(8, 0.5)))
    );
    // Une ecriture COMMENCEE (sa marque posee, son tampon a moitie) pendant
    // la copie : refusee aussi.
    let t = live::take_with(&m, 1, 3, key, 4, |k| {
        if k == 3 {
            let sb = live::slot_base(1, 3);
            m.write(sb + live::WIP, 7.0);
            m.write(live::buf_base(1, 3, 7) + live::B_PTS + 1, 0.99);
        }
    });
    assert_eq!(t, Take::Torn);
}

/// DEUX FILS : un ecrivain qui publie sans arret des formes dont toutes les
/// hauteurs disent leur version, un lecteur qui lit sans arret. Chaque
/// copie acceptee est entiere (toutes ses hauteurs sont celles de la
/// version qu'elle annonce) ; les versions vues ne reculent jamais.
#[test]
fn a_reader_never_accepts_a_mixed_copy_under_a_running_writer() {
    let m = Arc::new(mem());
    let stop = Arc::new(AtomicBool::new(false));
    let key = 9.0;
    let y_of = |v: u64| (v % 997) as f64 / 997.0;
    let w = {
        let (m, stop) = (m.clone(), stop.clone());
        std::thread::spawn(move || {
            let mut v = 0u64;
            while !stop.load(Ordering::Relaxed) {
                v += 1;
                // La version qui sera ecrite est v (le compteur suit).
                let s = flat(2 + (v % 63) as usize, y_of(v));
                assert_eq!(live::put(&*m, 2, 7, key, &s), v);
            }
            v
        })
    };
    let (mut seen, mut whole, mut torn) = (0u64, 0u32, 0u32);
    let t0 = std::time::Instant::now();
    while t0.elapsed() < std::time::Duration::from_millis(400) {
        match live::take(&*m, 2, 7, key, seen) {
            Take::Mine(v, wd) => {
                assert!(v > seen, "une version qui recule : {v} apres {seen}");
                let n = wd[0] as usize;
                assert_eq!(n, 2 + (v % 63) as usize, "le nombre de la version {v}");
                for i in 0..n {
                    assert_eq!(wd[3 + 4 * i + 1], y_of(v), "version {v}, point {i}");
                }
                seen = v;
                whole += 1;
            }
            Take::Torn => torn += 1,
            Take::Nothing => {}
            Take::Other(_) => panic!("une seule cle"),
        }
    }
    stop.store(true, Ordering::Relaxed);
    let written = w.join().unwrap();
    println!("{written} ecritures, {whole} copies entieres, {torn} refusees");
    assert!(whole > 100, "le lecteur a lu ({whole})");
    assert!(written > 1000, "l'ecrivain a ecrit ({written})");
}

/// LE COUT D'UNE ECRITURE PAR LA BOITE AUX LETTRES, sur cette machine (son
/// antivirus compris) : ce que le module faisait a chaque ecriture d'un
/// geste (le dossier, un fichier neuf, l'ancien efface), et ce que le JSFX
/// faisait ensuite sur le fil audio (l'ouvrir, le lire). Contre le canal
/// vivant (`put` dans une memoire). `cargo test -p cp_shape --lib
/// write_cost -- --ignored --nocapture`.
#[test]
#[ignore]
fn write_cost_mailbox_against_live() {
    use std::time::Instant;
    let dir = std::env::temp_dir().join(format!("cp_shape_cost_{}", std::process::id()));
    let s = flat(24, 0.4);
    let text = crate::mailbox::text(&s);
    let n = 200;
    let (mut w_sum, mut w_max, mut r_sum, mut r_max) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    let mut prev: Option<std::path::PathBuf> = None;
    for k in 1..=n {
        let p = dir.join(format!("shape_{k}.txt"));
        let t = Instant::now();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&p, &text).unwrap();
        if let Some(o) = prev.take() {
            let _ = std::fs::remove_file(o);
        }
        let d = t.elapsed().as_secs_f64() * 1e3;
        w_sum += d;
        w_max = w_max.max(d);
        let t = Instant::now();
        let back = std::fs::read_to_string(&p).unwrap();
        let d = t.elapsed().as_secs_f64() * 1e3;
        assert_eq!(back.len(), text.len());
        r_sum += d;
        r_max = r_max.max(d);
        prev = Some(p);
    }
    if let Some(o) = prev {
        let _ = std::fs::remove_file(o);
    }
    let _ = std::fs::remove_dir(&dir);
    let m = mem();
    let t = Instant::now();
    for _ in 0..n {
        live::put(&m, 1, 0, 1.0, &s);
    }
    let live_ms = t.elapsed().as_secs_f64() * 1e3 / n as f64;
    println!(
        "boite aux lettres : ecrire {:.3} ms (pire {:.3}), relire {:.3} ms (pire {:.3}) ; canal vivant : {:.4} ms",
        w_sum / n as f64,
        w_max,
        r_sum / n as f64,
        r_max,
        live_ms
    );
}
