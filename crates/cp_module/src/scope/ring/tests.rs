//! Le lecteur contre une memoire d'essai, puis contre les VRAIS effets joues
//! par le compilateur EEL2 de Cockos (`eelrun`, variable `EELRUN` ; absent,
//! ces essais-la le disent et passent).

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::*;

/// gmem, et un JSFX qui y ecrit comme `CP_FC_Scope.jsfx-inc`.
#[derive(Default)]
struct Mem {
    v: RefCell<HashMap<usize, f64>>,
}

impl Mem {
    fn get(&self, i: usize) -> f64 {
        self.v.borrow().get(&i).copied().unwrap_or(0.0)
    }

    fn flow(&self, k: usize, me: f64, srate: f64) {
        let h = head(k);
        let t = self.get(h + 3) % RING as f64 + 8192.0;
        for (i, v) in [(2, me), (3, t), (4, srate), (5, t)] {
            self.put(h + i, v);
        }
        self.put(h + 6, self.get(h + 6) + 1.0);
    }

    /// Un bloc : le k-ieme echantillon ecrit vaut son total.
    fn block_of(&self, k: usize, len: usize, pos: f64, playing: bool) {
        let h = head(k);
        let t = self.get(h + 3);
        for i in 0..len {
            let x = t + i as f64;
            let at = x as usize % RING;
            self.put(data(k) + at, x);
            self.put(data(k) + RING + at, -x);
        }
        let n = self.get(h + 7);
        let e = log(k) + 4 * (n as usize % LOGS);
        let end = t + len as f64;
        for (i, v) in [end, pos, playing as u8 as f64, len as f64]
            .into_iter()
            .enumerate()
        {
            self.put(e + i, v);
        }
        self.put(h + 7, n + 1.0);
        self.put(h + 3, end);
    }
}

impl Cells for Mem {
    fn block(&self, from: usize, out: &mut [f64]) {
        for (i, v) in out.iter_mut().enumerate() {
            *v = self.get(from + i);
        }
    }
    fn put(&self, i: usize, v: f64) {
        self.v.borrow_mut().insert(i, v);
    }
}

const SR: f64 = 48_000.0;

fn at(pos: f64, dt: f64) -> Heard {
    Heard {
        playing: true,
        pos,
        rate: 1.0,
        dt,
    }
}

const LIVE: Heard = Heard {
    playing: false,
    pos: 0.0,
    rate: 1.0,
    dt: 0.016,
};

#[test]
fn seule_l_instance_demandee_repond() {
    let (g, mut rd) = (Mem::default(), Reader::new(1));
    let (mut l, mut r) = (Vec::new(), Vec::new());
    assert_eq!(rd.read(&g, 7.0, LIVE, &mut l, &mut r), None);
    assert_eq!((g.get(64), g.get(65)), (7.0, LEASE));
    g.flow(1, 9.0, SR);
    g.block_of(1, 64, 0.0, false);
    assert_eq!(rd.read(&g, 7.0, LIVE, &mut l, &mut r), None);
    rd.stop(&g);
    assert_eq!((g.get(64), g.get(65)), (0.0, 0.0));
}

#[test]
fn en_direct_tout_arrive_une_fois_et_dans_l_ordre() {
    let (g, mut rd) = (Mem::default(), Reader::new(0));
    let (mut l, mut r) = (Vec::new(), Vec::new());
    g.flow(0, 7.0, SR);
    let mut want = 8192.0;
    // Plusieurs tours d'anneau.
    for k in 0..700 {
        let n = [512, 64, 441][k % 3];
        g.block_of(0, n, 0.0, false);
        let got = rd.read(&g, 7.0, LIVE, &mut l, &mut r).unwrap();
        assert_eq!((got.srate, got.gap, got.pos), (SR, false, None));
        assert_eq!((l.len(), r.len()), (n, n));
        for (a, b) in l.iter().zip(&r) {
            assert_eq!((*a as f64, *b as f64), (want, -want));
            want += 1.0;
        }
    }
    assert!(want > 1.5 * RING as f64);
    let got = rd.read(&g, 7.0, LIVE, &mut l, &mut r).unwrap();
    assert!(!got.gap && l.is_empty());
}

#[test]
fn un_flux_neuf_se_dit_et_ne_melange_rien() {
    let (g, mut rd) = (Mem::default(), Reader::new(0));
    let (mut l, mut r) = (Vec::new(), Vec::new());
    g.flow(0, 7.0, SR);
    g.block_of(0, 100, 0.0, false);
    assert!(!rd.read(&g, 7.0, LIVE, &mut l, &mut r).unwrap().gap);
    g.block_of(0, 100, 0.0, false);
    g.flow(0, 7.0, 96_000.0);
    g.block_of(0, 32, 0.0, false);
    let got = rd.read(&g, 7.0, LIVE, &mut l, &mut r).unwrap();
    assert_eq!((got.gap, got.srate, l.len()), (true, 96_000.0, 32));
    assert_eq!(l[0] as f64, g.get(5));
    // Trop en retard : l'anneau a tourne, on reprend a ce qui est sur.
    for _ in 0..600 {
        g.block_of(0, 512, 0.0, false);
    }
    let slow = Heard { dt: 60.0, ..LIVE };
    let got = rd.read(&g, 7.0, slow, &mut l, &mut r).unwrap();
    assert!(got.gap);
    assert_eq!(l.len(), RING - GUARD as usize);
    assert_eq!(*l.last().unwrap() as f64, g.get(3) - 1.0);
}

/// REAPER a deux dixiemes d'avance : le son ne se montre qu'a son heure, et sa
/// position est exacte.
#[test]
fn le_son_calcule_d_avance_attend_son_heure() {
    let (g, mut rd) = (Mem::default(), Reader::new(0));
    let (mut l, mut r) = (Vec::new(), Vec::new());
    g.flow(0, 7.0, SR);
    let (start, mut made) = (g.get(5), 0usize);
    let mut seen = Vec::new();
    for img in 0..120 {
        let heard = 10.0 + img as f64 * 0.016;
        while 10.0 + made as f64 / SR < heard + 0.2 {
            g.block_of(0, 512, 10.0 + made as f64 / SR, true);
            made += 512;
        }
        let got = rd.read(&g, 7.0, at(heard, 0.016), &mut l, &mut r).unwrap();
        assert!(!got.gap, "image {img}");
        assert_eq!(got.pos, Some(heard));
        seen.extend_from_slice(&l);
        let late = heard - (10.0 + seen.len() as f64 / SR);
        assert!((0.0..1.5 / SR).contains(&late), "image {img} : {late}");
    }
    assert!(
        seen.iter()
            .enumerate()
            .all(|(i, &x)| x as f64 == start + i as f64)
    );
}

/// Une boucle plus courte que rien ne trouble : la tete revient, le son suit.
#[test]
fn une_boucle_ne_perd_ni_ne_repete_rien() {
    let (g, mut rd) = (Mem::default(), Reader::new(0));
    let (mut l, mut r) = (Vec::new(), Vec::new());
    g.flow(0, 7.0, SR);
    // Une boucle d'une demi-seconde, a partir de 4 s.
    let place = |n: f64| 4.0 + (n / SR) % 0.5;
    let (mut made, mut got_n) = (0usize, 0usize);
    for img in 1..400 {
        let heard = img as f64 * 0.016 * SR;
        while (made as f64) < heard + 0.2 * SR {
            let end = (0.5 * SR) as usize;
            let len = 480.min(end - made % end);
            g.block_of(0, len, place(made as f64), true);
            made += len;
        }
        let now = at(place(heard), 0.016);
        let got = rd.read(&g, 7.0, now, &mut l, &mut r).unwrap();
        assert!(!got.gap, "image {img}");
        got_n += l.len();
        assert!((got_n as f64 - heard).abs() < 2.0, "image {img}");
    }
}

/// Un saut de la tete : ce qui etait calcule sans etre entendu ne se montre
/// pas ; un arret non plus.
#[test]
fn ce_qui_n_a_pas_ete_entendu_ne_se_montre_pas() {
    let (g, mut rd) = (Mem::default(), Reader::new(0));
    let (mut l, mut r) = (Vec::new(), Vec::new());
    g.flow(0, 7.0, SR);
    for k in 0..40 {
        g.block_of(0, 512, 1.0 + k as f64 * 512.0 / SR, true);
    }
    rd.read(&g, 7.0, at(1.1, 0.016), &mut l, &mut r);
    for k in 0..40 {
        g.block_of(0, 512, 60.0 + k as f64 * 512.0 / SR, true);
    }
    let got = rd.read(&g, 7.0, at(60.02, 0.016), &mut l, &mut r).unwrap();
    assert!(got.gap && got.pos == Some(60.02));
    assert_eq!(l.len(), 768);
    // L'arret : le direct reprend, sans l'avance jamais jouee.
    g.block_of(0, 512, 60.5, false);
    let got = rd.read(&g, 7.0, LIVE, &mut l, &mut r).unwrap();
    assert!(got.gap && got.pos.is_none());
    assert_eq!(l.len(), 768);
    assert_eq!(*l.last().unwrap() as f64, g.get(3) - 1.0);
}

/// L'heure qu'on ne retrouve pas ne fige pas la vue plus d'une demi-seconde.
#[test]
fn une_heure_inconnue_finit_par_se_montrer() {
    let (g, mut rd) = (Mem::default(), Reader::new(0));
    let (mut l, mut r) = (Vec::new(), Vec::new());
    g.flow(0, 7.0, SR);
    let mut first = None;
    for img in 0..80 {
        g.block_of(0, 768, 500.0 + img as f64 * 0.016, true);
        rd.read(&g, 7.0, at(2.0 + img as f64 * 0.016, 0.016), &mut l, &mut r);
        if !l.is_empty() && first.is_none() {
            first = Some(img);
        }
    }
    assert!(first.is_some_and(|i| (25..40).contains(&i)), "{first:?}");
    assert_eq!(l.len(), 768);
}

#[test]
fn la_position_glisse_et_saute() {
    let mut c = Glide::default();
    let step = 0.016;
    let mut worst = 0.0f64;
    // REAPER avance par blocs de 1024 echantillons.
    let seen = |t: f64| (t * SR / 1024.0).floor() * 1024.0 / SR;
    let mut last = c.step(seen(0.0), 0.0, 0.05);
    for k in 1..600 {
        let x = c.step(seen(k as f64 * step), step, 0.05);
        if k > 100 {
            worst = worst.max((x - last - step).abs());
        }
        last = x;
    }
    // Un bloc fait 21 ms ; la vue ne tremble pas d'une milliseconde.
    assert!(worst < 0.001, "{worst}");
    assert_eq!(c.step(3.0, step, 0.05), 3.0);
    c.clear();
    assert_eq!(c.step(1.0, step, 0.05), 1.0);
}

// ---------------------------------------------------------------------------
// Les vrais effets
// ---------------------------------------------------------------------------

fn eelrun() -> Option<PathBuf> {
    let p = std::env::var_os("EELRUN").map_or_else(
        || std::env::temp_dir().join("cp_eel_real").join("eelrun.exe"),
        PathBuf::from,
    );
    if !p.is_file() {
        eprintln!("eelrun absent (tools/eel_real/build.cmd) : essai passe");
    }
    p.is_file().then_some(p)
}

struct Files(Vec<PathBuf>);

impl Drop for Files {
    fn drop(&mut self) {
        for f in &self.0 {
            let _ = std::fs::remove_file(f);
        }
    }
}

struct Out {
    said: String,
    y: Vec<f64>,
}

impl Out {
    fn mem(&self) -> Mem {
        let m = Mem::default();
        for l in self.said.lines() {
            let Some((i, v)) = l.strip_prefix("gmem ").and_then(|s| s.split_once(" = ")) else {
                continue;
            };
            m.put(i.parse().unwrap(), v.parse().unwrap());
        }
        m
    }
}

/// Fait traverser `src` a `x` (entrelace, `ch` canaux) ; `scen` : ce que le
/// scenario fait, l'entree et la sortie posees.
fn play(exe: &Path, src: &str, ch: usize, x: &[f64], scen: &str) -> Out {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static N: AtomicUsize = AtomicUsize::new(0);
    let tag = format!(
        "cp_scope_{}_{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    );
    let f = Files(
        ["jsfx", "in", "out", "txt"]
            .map(|e| std::env::temp_dir().join(format!("{tag}.{e}")))
            .to_vec(),
    );
    std::fs::write(&f.0[0], src).unwrap();
    let raw: Vec<u8> = x.iter().flat_map(|v| v.to_le_bytes()).collect();
    std::fs::write(&f.0[1], raw).unwrap();
    let text = format!(
        "srate 48000\nblock 256\ninput {} {ch}\ndump {} {ch}\n{scen}",
        f.0[1].display(),
        f.0[2].display()
    );
    std::fs::write(&f.0[3], text).unwrap();
    let out = Command::new(exe)
        .args([&f.0[0], &f.0[3]])
        .output()
        .expect("eelrun");
    let said = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(
        said.contains("ok frames") && !said.contains("ERREUR"),
        "{said}"
    );
    let y = std::fs::read(&f.0[2])
        .unwrap()
        .chunks_exact(8)
        .map(|c| f64::from_le_bytes(c.try_into().unwrap()))
        .collect();
    Out { said, y }
}

/// La memoire du creneau `k` : sa tete, son journal, `n` paires des `from`.
fn ask_mem(k: usize, from: usize, n: usize) -> String {
    let mut s = String::new();
    let side = data(k) + from;
    for (a, len) in [
        (head(k), HEAD),
        (log(k), LOGS * 4),
        (side, n),
        (side + RING, n),
    ] {
        let v: Vec<usize> = (a..a + len).collect();
        for c in v.chunks(256) {
            s.push_str("gprint");
            for i in c {
                let _ = write!(s, " {i}");
            }
            s.push('\n');
        }
    }
    s
}

/// Un effet tel que le module l'installe, ses imports dedans ; l'essai donne
/// l'horloge, la position de lecture (10 s, puis bloc a bloc) et la place.
fn text_of(src: &str, place: &str) -> String {
    let scope = cp_fxc::key::SCOPE_TEXT;
    assert!(scope.contains(cp_fxc::key::PLACEMENT));
    let inner = &scope[scope.find("\n@init\n").unwrap() + 7..];
    let inner = inner.replace(cp_fxc::key::PLACEMENT, place);
    let whole = src.replace(&format!("import {}\n", cp_fxc::key::SCOPE_FILE), "");
    assert_ne!(whole, src, "l'effet importe la prise");
    let whole = cp_fxc::key::inline(&whole)
        .replace("time_precise()", "0.0005")
        .replacen("\n@init\n", &format!("\n@init\ntst = 10;\n{inner}\n"), 1)
        .replacen(
            "\n@block\n",
            "\n@block\nplay_position = tst; tst += samplesblock / srate;\n",
            1,
        );
    let cut = whole.find("\n@gfx").map_or(whole.len(), |i| i + 1);
    whole[..cut].to_string()
}

fn noise(n: usize) -> Vec<f64> {
    let mut x = 0x9E37_79B9_7F4A_7C15u64;
    (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
        })
        .collect()
}

const TAP: &str = include_str!("../../cp_scope_tap.jsfx");
/// L'identite que l'horloge de l'essai donne a la premiere instance.
const ME: f64 = 8_000_002.0;

#[test]
fn la_prise_laisse_passer_le_son_au_bit_pres_sans_retard() {
    let Some(exe) = eelrun() else { return };
    let src = text_of(TAP, "-9");
    for ch in [2, 4] {
        let x = noise(4096 * ch);
        for slot in [0, 1] {
            let ask = format!("gmem {} {ME} {LEASE}\n", head(slot));
            for ask in ["", ask.as_str()] {
                let o = play(&exe, &src, ch, &x, &format!("{ask}run 4096\nprint 1\n"));
                assert_eq!(o.y.len(), x.len());
                let same = o.y.iter().zip(&x).all(|(a, b)| a.to_bits() == b.to_bits());
                assert!(same, "{ch} canaux, creneau {slot}");
                assert!(o.said.contains("slider 1 = 8000002.000000"), "{}", o.said);
            }
        }
    }
}

#[test]
fn la_prise_ecrit_ses_canaux_1_et_2_quand_on_la_demande() {
    let Some(exe) = eelrun() else { return };
    let src = text_of(TAP, "-9");
    let (ch, n) = (4, 3000);
    let x = noise(n * ch);
    for slot in [0, 1] {
        // Le premier demi-tour sans demande : rien ne s'ecrit.
        let scen = format!(
            "run 1000\ngprint {h}\ngprint {t}\ngmem {h} {ME} {LEASE}\nrun 2000\n{}",
            ask_mem(slot, 8192, 2000),
            h = head(slot),
            t = head(slot) + 3,
        );
        let o = play(&exe, &src, ch, &x, &scen);
        assert!(o.said.contains(&format!("gmem {} = 0", head(slot) + 3)));
        let g = o.mem();
        let mut rd = Reader::new(slot);
        let (mut l, mut r) = (Vec::new(), Vec::new());
        // Mille echantillons joues avant la demande, a partir de 10 s : on
        // entend le millieme de ceux d'apres.
        let heard = 10.0 + 2000.0 / SR;
        let got = rd.read(&g, ME, at(heard, 1.0), &mut l, &mut r).unwrap();
        assert_eq!((got.srate, got.gap, got.pos), (SR, false, Some(heard)));
        assert!((999..=1000).contains(&l.len()), "{}", l.len());
        for (i, (a, b)) in l.iter().zip(&r).enumerate() {
            let f = &x[(1000 + i) * ch..];
            assert_eq!((*a, *b), (f[0] as f32, f[1] as f32), "echantillon {i}");
        }
        // Le reste, plus tard.
        let rest = l.len();
        rd.read(&g, ME, at(heard + 1.0, 1.0), &mut l, &mut r);
        assert_eq!(rest + l.len(), 2000);
        // Le bail a baisse de ce qui s'est joue.
        assert_eq!(o.mem().get(head(slot) + 1), LEASE - 2000.0);
    }
}

#[test]
fn une_autre_cle_et_un_bail_fini_ne_font_rien_ecrire() {
    let Some(exe) = eelrun() else { return };
    let src = text_of(TAP, "-9");
    let x = noise(4096);
    let scen = format!("gmem 0 123 {LEASE}\nrun 2048\n{}", ask_mem(0, 8192, 4));
    let g = play(&exe, &src, 2, &x, &scen).mem();
    assert_eq!((g.get(1), g.get(2), g.get(3)), (LEASE, 0.0, 0.0));
    let scen = format!("gmem 0 {ME} 600\nrun 2048\n{}", ask_mem(0, 8192, 4));
    let g = play(&exe, &src, 2, &x, &scen).mem();
    // Trois blocs de 256, puis plus rien.
    assert_eq!((g.get(3), g.get(7)), (8192.0 + 768.0, 3.0));
}

/// Un projet rouvert, une piste dupliquee, une annulation rendent un ancien
/// curseur : l'instance remet le sien, et n'ecrit pas sous un autre nom.
#[test]
fn l_identite_se_reaffirme() {
    let Some(exe) = eelrun() else { return };
    let src = text_of(TAP, "-9");
    let x = noise(4096);
    let o = play(&exe, &src, 2, &x, "run 256\nset 1 777\nrun 256\nprint 1\n");
    assert!(o.said.contains("slider 1 = 8000002.000000"), "{}", o.said);
}

/// EQ 3 donne ce qui ENTRE, seulement a sa place dans le projet ; son son ne
/// change pas d'un bit, demande ou non.
#[test]
fn eq3_donne_son_entree_sans_changer_son_son() {
    let Some(exe) = eelrun() else { return };
    let eq = cp_fxc::house::Kind::Eq3.text();
    // La quatrieme piste (rang 3), le cinquieme effet.
    let src = text_of(eq, "(sc_pos = 4; 3)");
    let x = noise(6000);
    let set = "set 1 6\nset 2 -9\nset 3 3\n";
    let bare = play(&exe, &src, 2, &x, &format!("{set}run 3000\n")).y;
    let key = place_key(4, 4);
    let ask = |key: f64| {
        format!(
            "{set}gmem {} {key} {LEASE}\nrun 3000\n{}",
            head(EQ),
            ask_mem(EQ, 8192, 3000)
        )
    };
    let o = play(&exe, &src, 2, &x, &ask(key));
    assert!(
        o.y.iter()
            .zip(&bare)
            .all(|(a, b)| a.to_bits() == b.to_bits())
    );
    assert!(
        o.y.iter().zip(&x).any(|(a, b)| (a - b).abs() > 0.1),
        "il egalise"
    );
    let (g, mut rd) = (o.mem(), Reader::new(EQ));
    let (mut l, mut r) = (Vec::new(), Vec::new());
    rd.read(&g, key, at(10.0 + 3000.0 / SR, 1.0), &mut l, &mut r)
        .unwrap();
    assert!(l.len() >= 2999, "{}", l.len());
    for (i, f) in x.chunks_exact(2).take(l.len()).enumerate() {
        assert_eq!((l[i], r[i]), (f[0] as f32, f[1] as f32));
    }
    // L'effet d'a cote ne repond pas.
    let g = play(&exe, &src, 2, &x, &ask(place_key(4, 5))).mem();
    assert_eq!(g.get(head(EQ) + 3), 0.0);
}
