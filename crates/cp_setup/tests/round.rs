//! Un paquet de bout en bout : fait d'un petit REAPER invente, pose dans un
//! dossier, deux fois.

use std::path::{Path, PathBuf};

use cp_setup::install::{Places, Progress, Trouble, run};
use cp_setup::pack::{self, Pack, Root, Source};

fn src(root: Root, path: &str, b: &[u8], fix: bool) -> Source {
    Source {
        root,
        path: path.into(),
        from: PathBuf::new(),
        bytes: Some(b.to_vec()),
        time: 1_700_000_000,
        len: b.len() as u64,
        fix,
        note: "Une police (TrueType)".into(),
    }
}

fn noise(n: usize, seed: u32) -> Vec<u8> {
    let mut x = seed;
    (0..n)
        .map(|_| {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (x >> 24) as u8
        })
        .collect()
}

/// Un dossier neuf (rien n'y est efface : le numero du processus le nomme).
fn fresh(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("cp_setup_{name}_{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn build(out: &Path, exe: &[u8]) -> pack::Index {
    let ini = "[REAPER]\r\nwnd_state=1\r\ntheme=C:\\Users\\Ana\\AppData\\Roaming\\REAPER\\ColorThemes\\a.ReaperTheme\r\nbounce_path=c:\\users\\ana\\Music\r\nprog=C:\\Program Files\\REAPER (x64)\\x\r\nrecent01=Q:\\nulle\\part.rpp\r\n[audioconfig]\r\nmode=3\r\nasio_driver_name=\"Un pilote absent\"\r\n";
    let long = format!(r"Data\{}\{}\fin.txt", "a".repeat(120), "b".repeat(120));
    let big = noise(3_000_000, 1);
    let files = vec![
        src(Root::App, "reaper.exe", b"MZ faux", false),
        src(Root::App, "reaper.ini", ini.as_bytes(), true),
        src(Root::App, r"Tools\gros.exe", &big, false),
        src(Root::App, r"Tools\copie\gros.exe", &big, false),
        src(Root::App, r"Data\vide.txt", b"", false),
        src(Root::App, &long, b"loin", false),
        src(Root::App, "Data\\accents \u{2013} é.txt", b"ok", false),
        src(Root::Clap, "CP Source.clap", b"clap", false),
        src(Root::Fonts, "Une.ttf", b"police", false),
    ];
    let from = [
        ("app", r"C:\Users\Ana\AppData\Roaming\REAPER"),
        ("program", r"C:\Program Files\REAPER (x64)"),
        ("home", r"C:\Users\Ana"),
    ]
    .map(|(a, b)| (a.to_string(), b.to_string()))
    .to_vec();
    pack::write(out, exe, files, from, 4).unwrap()
}

#[test]
fn a_package_installs_itself_and_keeps_the_one_before() {
    let d = fresh("round");
    let file = d.join("Setup.exe");
    let index = build(&file, &noise(5000, 9));
    // Deux fichiers pareils ne pesent qu'une fois.
    assert!(std::fs::metadata(&file).unwrap().len() < 3_200_000);
    let p = Pack::open(&file).expect("le paquet s'ouvre");
    assert_eq!(p.index, index);

    let at = Places::within(&d.join("PC é"));
    std::fs::create_dir_all(at.app.parent().unwrap()).unwrap();
    let go = Progress::default();
    let exe = run(&p, &at, &go).expect("installe");
    assert_eq!(exe, at.app.join("reaper.exe"));
    assert_eq!(go.part(), 1.0);
    let read = |r: &str| std::fs::read(at.app.join(r)).unwrap();
    assert_eq!(read(r"Tools\gros.exe"), noise(3_000_000, 1));
    assert_eq!(read(r"Tools\copie\gros.exe"), read(r"Tools\gros.exe"));
    assert_eq!(read(r"Data\vide.txt"), b"");
    assert_eq!(read("Data\\accents \u{2013} é.txt"), b"ok");
    let deep = format!(
        r"\\?\{}\Data\{}\{}\fin.txt",
        at.app.display(),
        "a".repeat(120),
        "b".repeat(120)
    );
    assert_eq!(std::fs::read(deep).unwrap(), b"loin");
    assert_eq!(
        std::fs::read(at.clap.join("CP Source.clap")).unwrap(),
        b"clap"
    );
    assert_eq!(std::fs::read(at.fonts.join("Une.ttf")).unwrap(), b"police");
    assert!(at.links[0].join("CP Studio.lnk").is_file());
    let ini = String::from_utf8(read("reaper.ini")).unwrap();
    let app = at.app.display();
    assert_eq!(
        ini,
        format!(
            "[REAPER]\r\nwnd_state=1\r\ntheme={app}\\ColorThemes\\a.ReaperTheme\r\nbounce_path={}\\Music\r\nprog={app}\\x\r\n[audioconfig]\r\nmode=5\r\nasio_driver_name=\"Un pilote absent\"\r\n",
            at.home.display()
        )
    );

    // Une seconde fois : l'ancienne est gardee, avec ce qu'on y a ajoute.
    std::fs::write(at.app.join("a moi.txt"), b"x").unwrap();
    run(&p, &at, &go).expect("reinstalle");
    assert!(!at.app.join("a moi.txt").exists());
    let kept: Vec<PathBuf> = std::fs::read_dir(at.app.parent().unwrap())
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.join("a moi.txt").exists())
        .collect();
    assert_eq!(kept.len(), 1, "{kept:?}");

    // REAPER ouvert : son fichier est tenu.
    let hold = {
        use std::os::windows::fs::OpenOptionsExt;
        std::fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&exe)
            .unwrap()
    };
    assert_eq!(run(&p, &at, &go), Err(Trouble::Open));
    drop(hold);
}

#[test]
fn a_cut_or_spoiled_package_says_so() {
    let d = fresh("cut");
    let file = d.join("Setup.exe");
    let index = build(&file, b"programme");
    let b = std::fs::read(&file).unwrap();
    let cut = d.join("coupe.exe");
    std::fs::write(&cut, &b[..b.len() / 2]).unwrap();
    assert!(Pack::open(&cut).is_none());
    let mut c = b.clone();
    let k = (index.blocks[0].at + index.blocks[0].packed / 2) as usize;
    c[k] ^= 0x55;
    std::fs::write(&cut, &c).unwrap();
    let p = Pack::open(&cut).expect("l'index est entier");
    let at = Places::within(&d.join("PC"));
    std::fs::create_dir_all(at.app.parent().unwrap()).unwrap();
    assert_eq!(run(&p, &at, &Progress::default()), Err(Trouble::Damaged));
    assert!(!at.app.exists());
}

/// Le VRAI paquet, sans fenetre : `CP_SETUP=<le fichier> CP_INTO=<un dossier>
/// cargo test --release -p cp_setup -- --ignored`.
#[test]
#[ignore = "demande un paquet fait par cargo xtask bundle"]
fn the_real_package_installs() {
    let env = |k: &str| PathBuf::from(std::env::var_os(k).expect(k));
    let p = Pack::open(&env("CP_SETUP")).expect("le paquet s'ouvre");
    let at = Places::within(&env("CP_INTO"));
    std::fs::create_dir_all(at.app.parent().unwrap()).unwrap();
    let t = std::time::Instant::now();
    run(&p, &at, &Progress::default()).expect("installe");
    println!(
        "{} fichiers en {:.0} s",
        p.index.files.len(),
        t.elapsed().as_secs_f32()
    );
    for f in p
        .index
        .files
        .iter()
        .filter(|f| f.root == Root::App && !f.fix)
    {
        let q = format!(r"\\?\{}\{}", at.app.display(), f.path);
        assert_eq!(std::fs::metadata(&q).expect(&q).len(), f.len, "{q}");
    }
}
