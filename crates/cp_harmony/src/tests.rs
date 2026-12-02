//! Le cerveau repond comme la maquette approuvee (les sorties de reference
//! viennent de son code, joue par Node le 2026-12-02).

use crate::board::{Board, Played, Step};
use crate::brain::{Cycle, Hint, Style, journey, propose, scored, uniq_readings};
use crate::detect::recognize;
use crate::melody::{MOODS, harmonize};
use crate::theory::{Chord, Func, Key, Q, interval_name};
use crate::voicing::voicings;

const C: Key = Key::C;

fn hint(key: Key, role: &str) -> Hint {
    Hint {
        key,
        role: role.into(),
    }
}

fn names(ps: &[crate::Proposal], n: usize) -> Vec<String> {
    ps.iter()
        .take(n)
        .map(|p| format!("{} [{}]", p.chord.name(), p.label))
        .collect()
}

#[test]
fn cmaj7_propose_dm7_et_le_ii_de_mi_bemol() {
    let c = Chord::new(0, Q::Maj7, false);
    let rs = uniq_readings(&scored(&c, C, Some(&hint(C, "I")), None));
    let r: Vec<String> = rs
        .iter()
        .take(4)
        .map(|r| format!("{}·{}", r.role.name, r.key.name()))
        .collect();
    assert_eq!(r, ["I·C", "♭III·Am", "IV·G", "♭VI·Em"]);
    let ps = propose(&c, C, Some(&hint(C, "I")), None, Style::Jazz);
    assert_eq!(
        names(&ps, 14),
        [
            "Dm7 [ii]",
            "Am7 [vi]",
            "Fmaj7 [IV]",
            "A7♭9 [V/ii]",
            "Em7 [iii]",
            "C7 [V/IV]",
            "Gm7 [ii · F]",
            "Fm7 [ii · E♭]",
            "G13 [V]",
            "B♭m7 [ii · A♭]",
            "C♯°7 [♯I°]",
            "F♯m7♭5 [♯IVø]",
            "E7♭9 [V/vi]",
            "Cm7 [ii · B♭]",
        ]
    );
    let n: Vec<String> = ps.iter().take(4).map(|p| format!("{:.2}", p.n)).collect();
    assert_eq!(n, ["1.00", "0.94", "0.78", "0.67"]);
    let e: Vec<String> = ps
        .iter()
        .take(8)
        .map(|p| format!("{:.2}", p.effort))
        .collect();
    assert_eq!(
        e,
        [
            "0.06", "0.06", "0.07", "0.37", "0.08", "0.38", "0.70", "0.81"
        ]
    );
    // Fm7 est aussi le iv emprunte de C.
    let fm = ps.iter().find(|p| p.chord.name() == "Fm7").unwrap();
    assert!(fm.also.iter().any(|a| a == "iv"), "{:?}", fm.also);
}

#[test]
fn en_pop_jazz_les_couleurs_changent() {
    let c = Chord::new(0, Q::Maj7, false);
    let ps = propose(&c, C, Some(&hint(C, "I")), None, Style::Pop);
    let v: Vec<String> = ps.iter().take(14).map(|p| p.chord.name()).collect();
    assert_eq!(
        v,
        [
            "Dm7",
            "Am9",
            "Fmaj7",
            "Em7",
            "A7",
            "Fm6",
            "G9sus4",
            "B♭9",
            "A♭maj7",
            "C9",
            "E♭maj7",
            "B♭add9",
            "Gm9",
            "F♯m7♭5"
        ]
    );
}

#[test]
fn fm7_comme_ii_de_mi_bemol() {
    let eb = Key::major(3);
    let c = Chord::new(5, Q::M7, false);
    let ps = propose(&c, eb, Some(&hint(eb, "ii")), None, Style::Jazz);
    assert_eq!(
        names(&ps, 8),
        [
            "B♭13 [V]",
            "E7♯11 [subV]",
            "Gm7 [iii]",
            "B♭9sus4 [Vsus]",
            "Em7 [ii ↓½]",
            "F7 [V/V]",
            "G7♭9 [V · Cm]",
            "B♭m7 [ii · A♭]",
        ]
    );
}

#[test]
fn g7_resout_et_se_substitue() {
    let c = Chord::new(7, Q::Dom7, false);
    let ps = propose(&c, C, Some(&hint(C, "V")), None, Style::Jazz);
    assert_eq!(
        names(&ps, 10),
        [
            "Cmaj7 [I]",
            "Am7 [vi]",
            "D♭7♯11 [subV]",
            "C7 [cycle · F]",
            "A♭maj7 [♭VI]",
            "C♯m7 [ii–V ↓½]",
            "Em7 [iii]",
            "Cm6 [i]",
            "D7 [V/V]",
            "Fmaj7 [♭VI · Am]",
        ]
    );
}

#[test]
fn les_chemins_vers_une_tonalite() {
    let c = Chord::new(0, Q::Maj7, false);
    let h = hint(C, "I");
    let to_e: Vec<String> = journey(&c, C, Some(&h), Key::major(4), Style::Jazz)
        .iter()
        .map(|p| {
            p.iter()
                .map(|x| x.chord.name())
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect();
    assert_eq!(
        to_e,
        [
            "Am7 F♯m7 B13 Emaj7",
            "Em7 F♯m7 B13 Emaj7",
            "C7 F♯m7 B13 Emaj7"
        ]
    );
    let to_dm: Vec<String> = journey(&c, C, Some(&h), Key::new(2, true), Style::Jazz)
        .iter()
        .map(|p| {
            p.iter()
                .map(|x| x.chord.name())
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect();
    assert_eq!(to_dm, ["Dm7", "Am7 Dm7", "A7♭9 Dm7"]);
    // Deja la : aucun chemin.
    assert!(journey(&c, C, Some(&h), C, Style::Jazz).is_empty());
}

#[test]
fn le_cycle_de_coltrane() {
    let c = Chord::new(0, Q::Maj7, false);
    let p: Vec<String> = Cycle::Coltrane
        .path(&c, C)
        .iter()
        .map(|x| x.chord.name())
        .collect();
    assert_eq!(p, ["E♭7", "A♭maj7", "B7", "Emaj7", "G7", "Cmaj7"]);
}

#[test]
fn les_doigtes_de_jazz() {
    let first = |r: u8, q: Q| voicings(&Chord::new(r, q, false), None)[0].text();
    assert_eq!(first(0, Q::Maj7), "8x998x");
    assert_eq!(first(2, Q::M7), "x5x565");
    assert_eq!(first(7, Q::Dom13), "3x345x");
    assert_eq!(first(1, Q::Dom7s11), "x4546x");
    assert_eq!(first(5, Q::M6), "1x011x");
    assert_eq!(first(11, Q::Hdim), "7x776x");
    assert_eq!(first(1, Q::Dim7), "6x565x");
    assert_eq!(first(0, Q::Sus9), "x3333x");
    assert_eq!(first(0, Q::Alt), "x3232x");
    assert_eq!(first(0, Q::Add9), "x3x030");
    assert_eq!(first(9, Q::Min), "5x755x");
    assert_eq!(
        voicings(&Chord::new(0, Q::Maj7, false), None)[1].text(),
        "x3545x"
    );
    // Pres de la position d'avant : G7 apres Dm7 en 5e frette reste en
    // bas du manche.
    let dm = voicings(&Chord::new(2, Q::M7, false), None)[0].clone();
    let g = voicings(&Chord::new(7, Q::Dom7, false), Some(&dm))[0].clone();
    assert!(
        (g.avg - dm.avg).abs() <= 3.0,
        "{} apres {}",
        g.text(),
        dm.text()
    );
}

const EXAMPLE: [(u8, f64); 17] = [
    (76, 3.0),
    (74, 1.0),
    (72, 2.0),
    (71, 1.0),
    (69, 1.0),
    (67, 3.0),
    (69, 1.0),
    (71, 2.0),
    (74, 2.0),
    (72, 3.0),
    (76, 1.0),
    (77, 2.0),
    (76, 1.0),
    (74, 1.0),
    (76, 2.0),
    (67, 2.0),
    (69, 4.0),
];

fn mel() -> Vec<(Option<u8>, f64)> {
    EXAMPLE.iter().map(|&(p, d)| (Some(p), d)).collect()
}

fn route(h: &crate::Harmony, id: &str) -> String {
    let m = MOODS.iter().position(|m| m.id == id).unwrap();
    h.routes[m]
        .chords
        .iter()
        .map(|c| c.chord.name())
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn six_humeurs_sous_la_melodie_d_exemple() {
    let h = harmonize(&mel(), 4.0, &[]).unwrap();
    assert_eq!(h.det.name(), "Am");
    assert_eq!(route(&h, "bright"), "Cmaj7 Dm7 G7 Cmaj9 Am7 Dm7 G7 C6");
    assert_eq!(route(&h, "jazz"), "Em7 A7alt Dm7 G7 Cmaj7 Dm7 G13 C6/9");
    assert_eq!(
        route(&h, "dreamy"),
        "Em9 Cmaj7♯11 Am9 Fmaj7♯11 Am11 Fmaj9 Am9 Fmaj7♯11"
    );
    assert_eq!(
        route(&h, "melancholy"),
        "Am9 Dm9 G7♭9 Cmaj7 Dm9 G7♭9 Cmaj7 Am9"
    );
    assert_eq!(route(&h, "soul"), "Am11 D9 G9sus4 Am11 D9 G9sus4 Cmaj9 Dm9");
    assert_eq!(route(&h, "film"), "C Am Fadd9 Am9 Fmaj7♯11 Dm C Am");
    let h2 = harmonize(&mel(), 2.0, &[]).unwrap();
    assert_eq!(
        route(&h2, "jazz"),
        "E7 Am7 D7 G13 Cmaj7 Am7 D13 G7 Cmaj7 Fmaj7 E7♭9 Am7 D13 G7 C13 Fmaj7"
    );
    assert_eq!(
        route(&h2, "bright"),
        "Cmaj7 Fmaj7 Dm7 G9 Cmaj7 Dm7 G7 Cadd9 Am7 D9 G7 Cadd9 Em7 A7 Dm7 C6"
    );
}

#[test]
fn un_accord_epingle_et_la_route_s_adapte() {
    let jazz = MOODS.iter().position(|m| m.id == "jazz").unwrap();
    let pin = Chord::new(1, Q::Dom7s11, false);
    let h = harmonize(&mel(), 4.0, &[(jazz, 3, pin)]).unwrap();
    assert!(h.routes[jazz].chords[3].chord.same(&pin));
    // Le reste reste une route : chaque case a un accord.
    assert_eq!(h.routes[jazz].chords.len(), 8);
}

#[test]
fn le_nom_des_notes_tenues() {
    let n = |ps: &[u8]| recognize(ps, false).map(|c| c.name());
    assert_eq!(n(&[48, 52, 55, 59]).as_deref(), Some("Cmaj7"));
    assert_eq!(n(&[50, 53, 57, 60]).as_deref(), Some("Dm7"));
    assert_eq!(n(&[43, 53, 59, 64]).as_deref(), Some("G13"));
    assert_eq!(n(&[47, 50, 53, 57]).as_deref(), Some("Bm7♭5"));
    assert_eq!(n(&[60, 64]), None);
    assert_eq!(interval_name(Q::Dom7, 3), "♯9");
    assert_eq!(interval_name(Q::M6, 9), "6");
}

fn played(b: &mut Board, r: u8, q: Q) -> u32 {
    b.play(Played {
        id: 0,
        chord: Chord::new(r, q, false),
        ctx: C,
        hint: Some(hint(C, "I")),
        tk: C,
        func: Func::T,
        label: "I".into(),
        frets: Some([-1, 3, 5, 4, 5, -1]),
    })
}

#[test]
fn les_idees_et_le_morceau() {
    let mut b = Board::default();
    let ids: Vec<u32> = [(0, Q::Maj7), (9, Q::M7), (2, Q::M7), (7, Q::Dom7)]
        .iter()
        .map(|&(r, q)| played(&mut b, r, q))
        .collect();
    let a = b.keep(&ids[1..3]).unwrap();
    assert_eq!(b.idea(a).unwrap().letter, 'A');
    assert_eq!(b.idea(a).unwrap().steps.len(), 2);
    // Sans choix : les quatre derniers.
    let bb = b.keep(&[]).unwrap();
    assert_eq!(b.idea(bb).unwrap().letter, 'B');
    assert_eq!(b.idea(bb).unwrap().beats(), 16);
    // Inserer, remplacer, echanger, deplacer, durees.
    let g = b.played[3].clone();
    assert!(b.insert(a, 2, vec![Step::of_played(&g, 2)]));
    let st: Vec<u32> = b.idea(a).unwrap().steps.iter().map(|s| s.id).collect();
    assert!(b.replace(a, st[0], Step::of_played(&b.played[0].clone(), 4)));
    assert_eq!(b.idea(a).unwrap().steps[0].chord.name(), "Cmaj7");
    assert_eq!(b.idea(a).unwrap().steps[2].beats, 2);
    let st: Vec<u32> = b.idea(a).unwrap().steps.iter().map(|s| s.id).collect();
    assert!(b.move_steps(a, &[st[0]], a, 3));
    let v: Vec<String> = b
        .idea(a)
        .unwrap()
        .steps
        .iter()
        .map(|s| s.chord.name())
        .collect();
    assert_eq!(v, ["Dm7", "G7", "Cmaj7"]);
    assert!(b.set_beats(a, &[st[0]], 8));
    // Le morceau : A A B A, une copie, un retrait.
    for (k, i) in [a, a, bb, a].iter().enumerate() {
        assert!(b.add_section(*i, k));
    }
    assert!(b.move_section(2, 0, false));
    assert_eq!(
        b.song.iter().map(|s| s.idea).collect::<Vec<_>>(),
        [bb, a, a, a]
    );
    assert!(b.move_section(0, 4, true));
    assert_eq!(b.song.len(), 5);
    assert!(b.remove_section(4));
    // Une idee copiee garde ses accords, prend une lettre neuve.
    let c = b.dup_idea(a).unwrap();
    assert_eq!(b.idea(c).unwrap().letter, 'C');
    assert_eq!(b.ideas[1].id, c);
    assert!(b.rename(c, "Chorus"));
    // Effacer une idee retire ses sections.
    assert!(b.delete_idea(a));
    assert!(b.song.iter().all(|s| s.idea != a));
    // Le texte se relit a l'identique.
    let t = b.to_text();
    let back = Board::from_text(&t).unwrap();
    assert_eq!(back, b);
    // Une ligne illisible est sautee.
    let broken = format!("{t}S\tx\n");
    assert_eq!(Board::from_text(&broken).unwrap(), b);
    // Tout effacer garde le dernier accord.
    b.clear();
    assert_eq!(b.played.len(), 1);
    assert!(b.ideas.is_empty() && b.song.is_empty());
}

/// Le temps du cerveau (a lancer a la main :
/// `cargo test -p cp_harmony mesure -- --ignored --nocapture`).
#[test]
#[ignore]
fn mesure_le_temps_du_cerveau() {
    use std::time::Instant;
    let c = Chord::new(0, Q::Maj7, false);
    let h = Hint {
        key: Key::C,
        role: "I".into(),
    };
    let t = Instant::now();
    for _ in 0..20 {
        let _ = scored(&c, Key::C, Some(&h), None);
    }
    eprintln!("scored {:.2} ms", t.elapsed().as_secs_f64() * 50.0);
    let t = Instant::now();
    let mut props = Vec::new();
    for _ in 0..20 {
        props = propose(&c, Key::C, Some(&h), None, Style::Jazz);
    }
    eprintln!("propose {:.2} ms", t.elapsed().as_secs_f64() * 50.0);
    let t = Instant::now();
    for _ in 0..5 {
        let _ = journey(&c, Key::C, Some(&h), Key::major(4), Style::Jazz);
    }
    eprintln!("journey {:.2} ms", t.elapsed().as_secs_f64() * 200.0);
    let t = Instant::now();
    let v = voicings(&c, None).into_iter().next();
    for p in props.iter().take(8) {
        let _ = voicings(&p.chord, v.as_ref());
    }
    eprintln!(
        "voicings x8 (froid) {:.2} ms",
        t.elapsed().as_secs_f64() * 1000.0
    );
    let t = Instant::now();
    for p in props.iter().take(8) {
        let _ = voicings(&p.chord, v.as_ref());
    }
    eprintln!(
        "voicings x8 (chaud) {:.2} ms",
        t.elapsed().as_secs_f64() * 1000.0
    );
    let mel: Vec<(Option<u8>, f64)> = [
        76u8, 74, 72, 71, 69, 67, 69, 71, 74, 72, 76, 77, 76, 74, 76, 67, 69,
    ]
    .iter()
    .zip([
        3.0, 1.0, 2.0, 1.0, 1.0, 3.0, 1.0, 2.0, 2.0, 3.0, 1.0, 2.0, 1.0, 1.0, 2.0, 2.0, 4.0,
    ])
    .map(|(&p, d)| (Some(p), d))
    .collect();
    let t = Instant::now();
    for _ in 0..5 {
        let _ = harmonize(&mel, 4.0, &[]);
    }
    eprintln!("harmonize {:.2} ms", t.elapsed().as_secs_f64() * 200.0);
    let _ = MOODS.len();
}
