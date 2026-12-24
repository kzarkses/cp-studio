//! L'entree (In) et la longueur (Rec) d'une prise, son decompte, et la
//! derniere chose lancee (Space).

use super::*;

/// A joue depuis `beats` noires ; B est la colonne qui prend (audio, ou
/// MIDI).
fn qui_joue(beats: f64, midi: bool) -> (Session, Fake, i64) {
    let (mut s, mut e) = setup();
    if midi {
        s.cols[1].track.input = Input::Midi(-1);
    }
    let a = s.fresh_id();
    s.put(0, 0, Clip::midi(a, 1.0, notes(&[(0.0, 1.0, 60)])));
    s.click(&mut e, 0, 0);
    let t0 = lat();
    e.now = t0 + (beats * FPB) as i64 - lat();
    s.tick(&mut e);
    e.take();
    (s, e, t0)
}

fn starts(c: &[Call]) -> Vec<i64> {
    c.iter()
        .filter_map(|c| match c {
            Call::MidiRecStart { at, .. } | Call::AudioRecStart { at, .. } => Some(*at),
            _ => None,
        })
        .collect()
}

fn clicks(c: &[Call]) -> Vec<(i64, bool)> {
    c.iter()
        .filter_map(|c| match c {
            Call::Click { at, accent, .. } => Some((*at, *accent)),
            _ => None,
        })
        .collect()
}

/// Fait battre la Session jusqu'au frame `to` (30 fois par seconde).
fn run(s: &mut Session, e: &mut Fake, to: i64) {
    while e.now < to {
        e.now = (e.now + 1600).min(to);
        s.tick(e);
    }
}

/// L'attente ne depend que de In : ni de la longueur de la prise, ni de Q.
#[test]
fn l_attente_d_une_prise_en_table() {
    // (noires jouees au clic, In, la mesure ou elle part)
    let cases = [
        (2.0, 0, 1),
        // Juste apres une barre : la suivante (elle ne part pas dans le
        // passe).
        (4.1, 0, 2),
        (2.0, 1, 2),
        (2.0, 2, 3),
        (2.0, 4, 5),
        // Pile sur la barre : In mesures exactement.
        (8.0, 0, 2),
        (8.0, 1, 3),
        (8.0, 4, 6),
        // Un cheveu apres : au plus In + 1.
        (8.1, 1, 4),
    ];
    for q in [Quant::Off, Quant::Beat, Quant::Bar, Quant::Bar4] {
        for rec in [0, 1, 16, 32] {
            for (b, n, bar) in cases {
                let (mut s, mut e, t0) = qui_joue(b, true);
                (s.q, s.rec_bars, s.in_bars) = (q, rec, n);
                assert!(s.record(&mut e, 1, 0));
                let at = starts(&e.take());
                assert_eq!(
                    at,
                    vec![t0 + bar * BAR],
                    "Q {q:?} Rec {rec} In {n} a la noire {b}"
                );
            }
        }
    }
}

#[test]
fn dans_le_silence_la_prise_part_apres_in_mesures_exactement() {
    for (n, rec) in [(0, 16), (1, 16), (2, 1), (4, 0)] {
        let (mut s, mut e) = setup();
        (s.in_bars, s.rec_bars) = (n, rec);
        e.now = 7777;
        assert!(s.record(&mut e, 0, 0));
        let at = starts(&e.take());
        assert_eq!(at, vec![7777 + lat() + n as i64 * BAR], "In {n}");
        assert_eq!(
            s.state(0, 0),
            CellState::RecQueued,
            "elle attend son depart"
        );
    }
}

#[test]
fn seize_mesures_n_en_attendent_plus_seize() {
    let (mut s, mut e, t0) = qui_joue(2.0, true);
    s.rec_bars = 16;
    s.record(&mut e, 1, 0);
    let t = s.cols[1].run.rec.clone().unwrap();
    assert_eq!((t.start_f, t.end_f), (t0 + BAR, t0 + 17 * BAR));
    assert_eq!(t.beats, 64.0);
}

#[test]
fn le_decompte_s_entend_un_clic_par_temps_et_s_arrete_au_depart() {
    let (mut s, mut e) = setup();
    (s.in_bars, s.rec_bars) = (1, 2);
    e.now = 1000;
    s.record(&mut e, 0, 0);
    let t0 = 1000 + lat();
    run(&mut s, &mut e, t0 + 2 * BAR);
    let f = FPB as i64;
    assert_eq!(
        clicks(&e.take()),
        vec![
            (t0, true),
            (t0 + f, false),
            (t0 + 2 * f, false),
            (t0 + 3 * f, false)
        ]
    );
}

#[test]
fn le_decompte_ne_compte_que_ses_mesures_et_suit_la_signature() {
    // Quelque chose joue, l'attente fait 1,5 mesure : le clic seulement sur
    // la derniere. En 6/8 : trois noires par mesure, six clics.
    let (mut s, mut e) = setup();
    s.sync_clock(&mut e, 0, 0.0, FPB, 3.0, false);
    s.unit = 0.5;
    let a = s.fresh_id();
    s.put(0, 0, Clip::midi(a, 1.0, notes(&[(0.0, 1.0, 60)])));
    s.click(&mut e, 0, 0);
    let t0 = lat();
    let bar = 3 * FPB as i64;
    e.now = t0 + bar / 2 - lat();
    s.tick(&mut e);
    s.cols[1].track.input = Input::Midi(-1);
    s.in_bars = 1;
    e.take();
    s.record(&mut e, 1, 0);
    run(&mut s, &mut e, t0 + 2 * bar);
    let c = clicks(&e.take());
    let half = FPB as i64 / 2;
    let at: Vec<(i64, bool)> = (0..6).map(|k| (t0 + bar + k * half, k == 0)).collect();
    assert_eq!(c, at);
}

#[test]
fn sans_click_ou_sans_in_aucun_clic() {
    for (n, on) in [(0, true), (2, false)] {
        let (mut s, mut e, t0) = qui_joue(2.0, true);
        (s.in_bars, s.click) = (n, on);
        s.record(&mut e, 1, 0);
        run(&mut s, &mut e, t0 + 5 * BAR);
        assert!(clicks(&e.take()).is_empty(), "In {n} click {on}");
    }
}

#[test]
fn annuler_le_decompte_fait_taire_ses_clics() {
    let (mut s, mut e) = setup();
    s.in_bars = 2;
    s.record(&mut e, 0, 0);
    run(&mut s, &mut e, lat() + FPB as i64 / 2);
    let c = e.take();
    // Postes une seconde d'avance : ceux d'apres le clic d'annulation se
    // taisent un par un.
    let later: Vec<u32> = c
        .iter()
        .filter_map(|c| match c {
            Call::Click { v, at, .. } if *at > e.now => Some(*v),
            _ => None,
        })
        .collect();
    assert!(!later.is_empty());
    s.record(&mut e, 0, 0);
    let c = e.take();
    for v in later {
        assert!(c.contains(&Call::VoiceStop { v, at: None }), "{c:?}");
    }
    assert!(s.cols[0].run.rec.is_none());
    run(&mut s, &mut e, 3 * BAR);
    assert!(clicks(&e.take()).is_empty());
    // Le silence est revenu : l'horloge libre s'est arretee.
    assert!(!s.tl.running);
    // Stop all annule aussi un decompte.
    s.record(&mut e, 0, 0);
    s.stop_all(&mut e);
    assert!(s.cols[0].run.rec.is_none());
}

#[test]
fn deux_pistes_armees_partagent_un_decompte() {
    let (mut s, mut e) = setup();
    s.in_bars = 2;
    s.record(&mut e, 0, 0);
    let t0 = lat();
    run(&mut s, &mut e, t0 + BAR / 3);
    s.record(&mut e, 1, 0);
    run(&mut s, &mut e, t0 + 3 * BAR);
    let c = e.take();
    assert_eq!(starts(&c), vec![t0 + 2 * BAR, t0 + 2 * BAR]);
    assert_eq!(clicks(&c).len(), 8, "un seul clic par temps : {c:?}");
}

#[test]
fn free_court_jusqu_au_second_clic_et_s_arrondit() {
    let (mut s, mut e) = setup();
    s.rec_bars = 0;
    s.record(&mut e, 0, 0);
    let t0 = lat();
    // Sa longueur grandit d'une mesure a la fois.
    e.now = t0 + BAR + BAR / 2;
    s.tick(&mut e);
    assert_eq!(s.rec_live(0, e.now).unwrap().len, 8.0);
    assert_eq!(s.clock_of(0, 0, e.now).unwrap().label(), "2");
    e.takes
        .insert(1, vec![(0, [0x90, 60, 100]), (1000, [0x80, 60, 0])]);
    e.now = t0 + 2 * BAR + BAR / 2;
    s.stop_rec(&mut e, 0);
    s.tick(&mut e);
    assert_eq!(s.clip(0, 0).unwrap().bars, 3.0);
    // Le MIDI tourne deja, en phase avec le debut de la prise.
    assert!(
        e.take()
            .iter()
            .any(|c| matches!(c, Call::LanePlay { at, .. } if *at == t0))
    );
}

#[test]
fn un_second_clic_juste_apres_la_barre_compte_pour_elle() {
    let (mut s, mut e) = setup();
    s.rec_bars = 0;
    s.record(&mut e, 0, 0);
    let t0 = lat();
    // 0,1 noire apres la fin de la mesure 2 : deux mesures, pas trois. La
    // note jouee dans ce dixieme n'est pas du clip.
    let late = (0.1 * FPB) as i64;
    e.takes.insert(
        1,
        vec![(0, [0x90, 60, 100]), (2 * BAR + late / 2, [0x90, 64, 100])],
    );
    e.now = t0 + 2 * BAR + late;
    s.stop_rec(&mut e, 0);
    s.tick(&mut e);
    let c = s.clip(0, 0).unwrap();
    assert_eq!(c.bars, 2.0);
    assert_eq!(c.notes().len(), 1);
    assert_eq!(c.notes()[0].len, 8.0);
}

#[test]
fn l_audio_free_finit_sa_mesure_et_boucle_juste() {
    let (mut s, mut e) = setup();
    s.rec_bars = 0;
    s.record(&mut e, 1, 0);
    let t0 = lat();
    // Clique a 2,3 mesures : la prise va jusqu'a 3, exactement.
    e.now = t0 + 2 * BAR + BAR * 3 / 10;
    s.tick(&mut e);
    e.take();
    s.stop_rec(&mut e, 1);
    assert_eq!(
        e.take(),
        vec![Call::AudioRecStop {
            id: 1,
            at: t0 + 3 * BAR
        }]
    );
    assert_eq!(s.state(1, 0), CellState::Recording);
    assert_eq!(s.clock_of(1, 0, e.now).unwrap().label(), "3/3");
    // Un troisieme clic n'y change rien.
    s.stop_rec(&mut e, 1);
    assert!(e.take().is_empty());
    e.now = t0 + 3 * BAR + 1600;
    s.tick(&mut e);
    let c = s.clip(1, 0).unwrap().clone();
    assert_eq!(c.bars, 3.0);
    let Kind::Audio(a) = &c.kind else { panic!() };
    assert_eq!(a.len, 0.0, "le fichier entier");
    // Clique un cheveu apres la barre : la boucle s'arrete a la barre, le
    // reste du fichier ne tourne pas.
    let (mut s, mut e) = setup();
    s.rec_bars = 0;
    s.record(&mut e, 1, 0);
    e.now = t0 + 2 * BAR + 2000;
    s.stop_rec(&mut e, 1);
    s.tick(&mut e);
    let c = s.clip(1, 0).unwrap().clone();
    assert_eq!(c.bars, 2.0);
    let Kind::Audio(a) = &c.kind else { panic!() };
    assert!((a.len - 4.0).abs() < 1e-9, "{}", a.len);
    let calls = e.take();
    let Some(Call::VoicePlay { start, rate, .. }) =
        calls.iter().find(|c| matches!(c, Call::VoicePlay { .. }))
    else {
        panic!("{calls:?}")
    };
    // En phase : la voix entre la ou en est la grille.
    assert_eq!((*start, *rate), (0, 1.0));
    let pos = calls.iter().find_map(|c| match c {
        Call::VoiceSeek { pos, .. } => Some(*pos),
        _ => None,
    });
    assert_eq!(pos, Some((2000 + lat()) as f64));
}

#[test]
fn une_prise_audio_trop_longue_s_arrete_a_une_mesure_au_lieu_de_se_perdre() {
    let (mut s, mut e) = setup();
    // Le moteur garde 5,5 mesures.
    e.take_max = 5 * BAR + BAR / 2;
    s.rec_bars = 16;
    s.record(&mut e, 1, 0);
    let t = s.cols[1].run.rec.clone().unwrap();
    assert_eq!(t.beats, 20.0);
    assert!(s.flash.as_ref().unwrap().0.contains("5 bars"));
    // Sans longueur : pareil, elle se pose et tourne, et dit pourquoi.
    s.rec_bars = 0;
    s.record(&mut e, 1, 1);
    s.stop_all(&mut e);
    s.record(&mut e, 1, 1);
    let end = s.cols[1].run.rec.as_ref().unwrap().end_f;
    e.now = end + 10;
    s.tick(&mut e);
    assert_eq!(s.clip(1, 1).unwrap().bars, 5.0);
    assert!(s.flash.as_ref().unwrap().0.contains("5 bars"));
    s.rec_bars = 16;
    // Le MIDI n'a pas cette limite.
    s.record(&mut e, 0, 0);
    assert_eq!(s.cols[0].run.rec.as_ref().unwrap().beats, 64.0);
}

#[test]
fn l_ecran_dit_l_attente_puis_la_mesure() {
    let (mut s, mut e) = setup();
    (s.in_bars, s.rec_bars) = (4, 16);
    s.record(&mut e, 0, 0);
    let t0 = lat();
    let lab = |s: &Session, b: f64| {
        s.clock_of(0, 0, t0 + (b * FPB) as i64)
            .map(|c| c.label())
            .unwrap_or_default()
    };
    let got: Vec<String> = [0.0, 5.0, 11.9, 12.0, 13.5, 15.9, 16.0, 24.0, 79.9]
        .iter()
        .map(|&b| lab(&s, b))
        .collect();
    assert_eq!(
        got,
        [
            "4 bars", "3 bars", "2 bars", "4", "3", "1", "1/16", "3/16", "16/16"
        ]
    );
    // La colonne d'a cote n'attend rien.
    assert!(s.clock_of(1, 0, t0).is_none());
}

/// Une prise partie a la mesure 2 et longue de 4 : en Phase lock, relancee
/// sur la grille, elle retombe la ou elle a ete jouee.
#[test]
fn une_prise_garde_sa_place_dans_la_grille_en_phase_lock() {
    let (mut s, mut e, t0) = qui_joue(2.0, true);
    s.rec_bars = 4;
    s.record(&mut e, 1, 0);
    e.takes
        .insert(1, vec![(0, [0x90, 60, 100]), (1000, [0x80, 60, 0])]);
    e.now = t0 + 5 * BAR + 10;
    s.tick(&mut e);
    s.tick(&mut e);
    assert_eq!(s.clip(1, 0).unwrap().phase, 4.0);
    s.clip_mut(1, 0).unwrap().phase_lock = true;
    s.click(&mut e, 1, 0);
    e.now = t0 + 6 * BAR + 10;
    s.tick(&mut e);
    e.take();
    // Relancee a la mesure 8 (noire 28) : son debut tombe aux noires 4, 20,
    // 36 ; elle y est a 24 - 16 = 8.
    e.now = t0 + 6 * BAR + BAR / 2;
    s.click(&mut e, 1, 0);
    let c = e.take();
    let from = c.iter().find_map(|c| match c {
        Call::LanePlay { from, at, .. } => Some((*from, *at)),
        _ => None,
    });
    assert_eq!(from, Some((8.0, t0 + 7 * BAR)));
    // Et le texte du projet la garde.
    let cl = s.clip(1, 0).unwrap().clone();
    let back = Clip::from_cpc1(&cl.to_cpc1(), &mut || 1).unwrap();
    assert_eq!(back.phase, 4.0);
    assert!(!Clip::midi(3, 1.0, vec![]).to_cpc1().contains("phase"));
}

/// Seule dans le silence, elle part de son debut : rien sur quoi la caler.
#[test]
fn en_phase_lock_dans_le_silence_un_clip_part_de_son_debut() {
    for q in [Quant::Off, Quant::Bar, Quant::Bar2] {
        let (mut s, mut e) = setup();
        s.q = q;
        let id = s.fresh_id();
        let mut c = Clip::midi(id, 3.0, notes(&[(0.0, 1.0, 60)]));
        c.phase_lock = true;
        c.phase = 4.0;
        s.put(0, 0, c.clone());
        // Sa voisine, prise a la mesure 0 : elles gardent leur ecart.
        let id2 = s.fresh_id();
        let mut d = Clip::midi(id2, 3.0, notes(&[(0.0, 1.0, 62)]));
        d.phase_lock = true;
        s.put(1, 0, d);
        s.launch_scene(&mut e, 0, false);
        let v: Vec<(f64, i64)> = e
            .take()
            .iter()
            .filter_map(|c| match c {
                Call::LanePlay { from, at, .. } => Some((*from, *at)),
                _ => None,
            })
            .collect();
        assert_eq!(v, vec![(0.0, lat()), (4.0, lat())], "{q:?}");
    }
}

#[test]
fn en_follow_le_decompte_se_compte_du_depart_du_transport() {
    let (mut s, mut e) = setup();
    s.clock = ClockMode::Follow;
    (s.in_bars, s.rec_bars) = (1, 4);
    s.record(&mut e, 0, 0);
    assert_eq!(s.state(0, 0), CellState::RecQueued);
    assert!(s.waits_transport());
    assert!(s.clock_of(0, 0, e.now).is_none(), "rien de date encore");
    assert!(e.take().is_empty());
    // Le transport part de la barre 4, vu 25 ms plus tard.
    e.now = 50_000;
    let seen = 1200;
    s.sync_clock(&mut e, 50_000, 16.0 + seen as f64 / FPB, FPB, 4.0, true);
    let zero = 50_000 - seen;
    let c = e.take();
    assert_eq!(starts(&c), vec![zero + BAR]);
    // Le premier clic, a peine en retard, sonne tout de suite.
    assert_eq!(clicks(&c)[0], (50_000 + lat() / 4, true));
    let first = clicks(&c).len();
    for _ in 0..80 {
        e.now += 1600;
        let n = e.now;
        s.sync_clock(&mut e, n, 16.0 + (n - zero) as f64 / FPB, FPB, 4.0, true);
        s.tick(&mut e);
    }
    assert_eq!(first + clicks(&e.take()).len(), 4);
}

#[test]
fn un_tempo_ou_un_saut_revise_la_prise_qui_attend() {
    let (mut s, mut e) = setup();
    s.in_bars = 2;
    s.record(&mut e, 0, 0);
    let t0 = lat();
    e.now = t0 + BAR;
    s.tick(&mut e);
    e.take();
    // Deux fois plus vite au milieu du decompte : la mesure qui reste dure
    // la moitie.
    let n = e.now;
    s.sync_clock(&mut e, n, 0.0, FPB / 2.0, 4.0, false);
    let c = e.take();
    assert_eq!(starts(&c), vec![t0 + BAR + BAR / 2]);
    assert_eq!(s.cols[0].run.rec.as_ref().unwrap().start_b, 8.0);
    // Follow : l'arrangement boucle sur deux mesures ; le decompte de quatre
    // finit quand meme.
    let (mut s, mut e) = setup();
    s.clock = ClockMode::Follow;
    (s.in_bars, s.rec_bars) = (4, 8);
    s.sync_clock(&mut e, 0, 0.0, FPB, 4.0, true);
    s.record(&mut e, 0, 0);
    let mut t = 0;
    while t < 6 * BAR {
        t += 1600;
        e.now = t;
        let qn = (t as f64 / FPB) % 8.0;
        s.sync_clock(&mut e, t, qn, FPB, 4.0, true);
        s.tick(&mut e);
    }
    let r = s.cols[0].run.rec.clone().unwrap();
    assert!(
        (r.start_f - 5 * BAR).abs() <= 1,
        "{} pour {}",
        r.start_f,
        5 * BAR
    );
    // Et un clic par temps, pas deux quand la boucle repasse.
    assert_eq!(clicks(&e.take()).len(), 16);
}

#[test]
fn l_arret_du_transport_garde_la_prise_sans_la_lancer() {
    let (mut s, mut e) = setup();
    s.clock = ClockMode::Follow;
    s.rec_bars = 0;
    s.sync_clock(&mut e, 0, 0.0, FPB, 4.0, true);
    s.record(&mut e, 0, 0);
    s.record(&mut e, 1, 0);
    e.takes
        .insert(1, vec![(0, [0x90, 60, 100]), (1000, [0x80, 60, 0])]);
    e.now = BAR + 2 * BAR + BAR / 2;
    let n = e.now;
    s.sync_clock(&mut e, n, n as f64 / FPB, FPB, 4.0, true);
    s.tick(&mut e);
    s.sync_clock(&mut e, n, n as f64 / FPB, FPB, 4.0, false);
    e.take();
    s.tick(&mut e);
    // Le MIDI : trois mesures (arrondi au-dessus) ; l'audio : ses deux
    // mesures entieres.
    assert_eq!(s.clip(0, 0).unwrap().bars, 3.0);
    let c = s.clip(1, 0).unwrap();
    assert_eq!(c.bars, 2.0);
    let Kind::Audio(a) = &c.kind else { panic!() };
    assert!((a.len - 4.0).abs() < 1e-9);
    assert_eq!(s.state(0, 0), CellState::Stopped);
    assert!(
        e.take()
            .iter()
            .all(|c| !matches!(c, Call::LanePlay { .. } | Call::VoicePlay { .. }))
    );
}

#[test]
fn une_vieille_session_se_relit_sans_decompte() {
    // Ce qu'ecrivait la version d'avant.
    let old = "v=1|q=bar|rec=16|clock=free|scenes=8|next=1000003";
    let mut s = Session::new();
    (s.in_bars, s.click) = (4, false);
    s.load(&|k| (k == "cfg").then(|| old.to_string()));
    assert_eq!((s.rec_bars, s.in_bars, s.click), (16, 0, true));
    // Et ce qu'ecrit celle-ci se relit.
    (s.rec_bars, s.in_bars, s.click) = (0, 2, false);
    let saved: HashMap<&str, String> = s.save().into_iter().collect();
    let mut t = Session::new();
    t.load(&|k| saved.get(k).cloned());
    assert_eq!((t.rec_bars, t.in_bars, t.click), (0, 2, false));
}

#[test]
fn le_dernier_port_reste_au_decompte() {
    let (mut s, mut e) = setup();
    let many: Vec<TrackInfo> = (0..200)
        .map(|k| track(&format!("T{k}"), Input::None))
        .collect();
    s.set_tracks(&mut e, many);
    let top = s.cols.iter().map(|c| c.port).max().unwrap();
    assert_eq!(top, 126, "le 127 est celui du clic");
}

// ---------------------------------------------------------------------------
// La derniere chose lancee
// ---------------------------------------------------------------------------

/// Deux colonnes MIDI, deux scenes pleines.
fn quatre() -> (Session, Fake) {
    let (mut s, mut e) = setup();
    s.cols[1].track.input = Input::Midi(-1);
    for c in 0..2 {
        for sc in 0..2 {
            let id = s.fresh_id();
            s.put(c, sc, Clip::midi(id, 1.0, notes(&[(0.0, 1.0, 60)])));
        }
    }
    e.now = 0;
    (s, e)
}

fn states(s: &Session) -> Vec<CellState> {
    [(0, 0), (1, 0), (0, 1), (1, 1)]
        .iter()
        .map(|&(c, r)| s.state(c, r))
        .collect()
}

#[test]
fn space_arrete_la_derniere_chose_lancee_et_la_relance() {
    use CellState::*;
    let (mut s, mut e) = quatre();
    s.click(&mut e, 0, 0);
    run(&mut s, &mut e, BAR / 2);
    s.click(&mut e, 1, 1);
    run(&mut s, &mut e, 2 * BAR);
    assert_eq!(states(&s), [Playing, Stopped, Stopped, Playing]);
    // La derniere lancee (B2) s'arrete a la frontiere, l'autre continue.
    s.stop_last(&mut e);
    assert_eq!(states(&s), [Playing, Stopped, Stopped, Stopping]);
    run(&mut s, &mut e, 4 * BAR);
    assert_eq!(states(&s), [Playing, Stopped, Stopped, Stopped]);
    // Puis l'autre, puis plus rien : la derniere arretee revient.
    s.stop_last(&mut e);
    run(&mut s, &mut e, 6 * BAR);
    assert_eq!(s.last_alive(), None);
    assert!(s.has_kept());
    s.relaunch(&mut e);
    run(&mut s, &mut e, 7 * BAR);
    assert_eq!(states(&s), [Playing, Stopped, Stopped, Stopped]);
}

#[test]
fn space_prend_une_scene_entiere() {
    use CellState::*;
    let (mut s, mut e) = quatre();
    // A1 joue deja quand la scene 1 part : elle en est aussi.
    s.click(&mut e, 0, 0);
    run(&mut s, &mut e, BAR / 2);
    s.launch_scene(&mut e, 0, false);
    run(&mut s, &mut e, 2 * BAR);
    assert_eq!(states(&s), [Playing, Playing, Stopped, Stopped]);
    s.stop_last(&mut e);
    assert_eq!(states(&s), [Stopping, Stopping, Stopped, Stopped]);
    run(&mut s, &mut e, 4 * BAR);
    s.relaunch(&mut e);
    run(&mut s, &mut e, 5 * BAR);
    assert_eq!(states(&s), [Playing, Playing, Stopped, Stopped]);
    // Elles restent un seul geste.
    s.stop_last(&mut e);
    assert_eq!(states(&s), [Stopping, Stopping, Stopped, Stopped]);
}

#[test]
fn space_annule_ce_qui_attend_et_finit_une_prise() {
    let (mut s, mut e) = quatre();
    s.click(&mut e, 0, 0);
    run(&mut s, &mut e, BAR / 2);
    s.click(&mut e, 1, 1);
    s.stop_last(&mut e);
    assert_eq!(s.state(1, 1), CellState::Stopped);
    assert_eq!(s.state(0, 0), CellState::Playing);
    // Une prise dans son decompte s'annule ; en cours, elle finit et tourne.
    s.in_bars = 1;
    s.rec_bars = 0;
    s.record(&mut e, 1, 3);
    s.stop_last(&mut e);
    assert!(s.cols[1].run.rec.is_none());
    s.in_bars = 0;
    s.record(&mut e, 1, 3);
    let t = s.cols[1].run.rec.clone().unwrap();
    run(&mut s, &mut e, t.start_f + BAR / 2);
    e.takes
        .insert(t.id, vec![(0, [0x90, 60, 100]), (1000, [0x80, 60, 0])]);
    s.stop_last(&mut e);
    s.tick(&mut e);
    s.tick(&mut e);
    assert_eq!(s.state(1, 3), CellState::Playing);
    assert_eq!(s.state(0, 0), CellState::Playing);
    // Elle est toujours la derniere : Space l'arrete.
    s.stop_last(&mut e);
    assert_eq!(s.state(1, 3), CellState::Stopping);
}

#[test]
fn space_oublie_une_case_effacee_et_suit_une_case_deplacee() {
    let (mut s, mut e) = quatre();
    s.click(&mut e, 0, 0);
    run(&mut s, &mut e, BAR / 2);
    s.stop_last(&mut e);
    run(&mut s, &mut e, 2 * BAR);
    s.move_cell(&mut e, (0, 0), (0, 5), false);
    s.relaunch(&mut e);
    run(&mut s, &mut e, 3 * BAR);
    assert_eq!(s.state(0, 5), CellState::Playing);
    s.stop_last(&mut e);
    run(&mut s, &mut e, 5 * BAR);
    s.erase(&mut e, 0, 5);
    assert!(!s.has_kept());
}

/// En Follow, le transport porte les cases : il les arrete toutes, et elles
/// reviennent toutes avec lui.
#[test]
fn en_follow_space_retient_tout_ce_que_le_transport_porte() {
    let (mut s, mut e) = quatre();
    s.clock = ClockMode::Follow;
    let beat = |s: &mut Session, e: &mut Fake, on: bool| {
        let n = e.now;
        s.sync_clock(e, n, n as f64 / FPB, FPB, 4.0, on);
        s.tick(e);
    };
    beat(&mut s, &mut e, true);
    s.click(&mut e, 0, 0);
    s.click(&mut e, 1, 1);
    for _ in 0..70 {
        e.now += 1600;
        beat(&mut s, &mut e, true);
    }
    beat(&mut s, &mut e, false);
    assert_eq!(s.last_alive(), None);
    assert!(s.has_kept());
    s.relaunch(&mut e);
    assert!(s.waits_transport());
    e.now = 8 * BAR;
    beat(&mut s, &mut e, true);
    e.now += 1600;
    beat(&mut s, &mut e, true);
    assert_eq!(s.state(0, 0), CellState::Playing);
    assert_eq!(s.state(1, 1), CellState::Playing);
    // Arretees a la main, le transport continue seul : plus rien a rendre.
    s.stop_all(&mut e);
    for _ in 0..70 {
        e.now += 1600;
        beat(&mut s, &mut e, true);
    }
    beat(&mut s, &mut e, false);
    assert!(!s.has_kept());
}

/// La case editee : lancer, arreter ; une prise finit.
#[test]
fn la_case_editee_se_lance_s_arrete_et_finit_sa_prise() {
    let (mut s, mut e) = quatre();
    s.toggle_cell(&mut e, 0, 1);
    run(&mut s, &mut e, BAR / 2);
    assert_eq!(s.state(0, 1), CellState::Playing);
    s.toggle_cell(&mut e, 0, 1);
    assert_eq!(s.state(0, 1), CellState::Stopping);
    s.record(&mut e, 1, 4);
    s.toggle_cell(&mut e, 1, 4);
    assert!(s.cols[1].run.rec.is_none(), "annulee dans son attente");
}
