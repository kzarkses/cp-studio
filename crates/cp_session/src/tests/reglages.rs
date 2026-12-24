//! Les reglages d'une case (le panneau de l'editeur) : appliques au
//! lancement, et en direct sans relance.

use super::*;
use cp_roll::feel::{Adsr, Feel};

/// Ce que le faux moteur a recu en plus des commandes.
#[derive(Default)]
pub struct Sets {
    /// (voix, reglages, ceux d'avant si elle sonnait).
    pub shapes: Vec<(u32, Shape, Option<Shape>)>,
    /// (voix, tempo, hauteur) demandes a l'etireur.
    pub elastic: Vec<(u32, f64, f64)>,
    pub rates: Vec<(u32, f64)>,
    pub stops: Vec<(u32, Option<i64>, f64)>,
    /// Il reste des etireurs.
    pub shifters: bool,
}

fn edit(s: &mut Session, f: impl FnOnce(&mut Audio)) {
    if let Some(Kind::Audio(a)) = s.clip_mut(1, 0).map(|c| &mut c.kind) {
        f(a);
    }
}

/// Une boucle de quatre mesures dans sa case, avant tout lancement.
fn case(f: impl FnOnce(&mut Clip)) -> (Session, Fake) {
    let (mut s, mut e) = setup();
    e.set.shifters = true;
    e.srcs.insert(
        "C:/x/loop.wav".into(),
        AudioSrc {
            clip: 7,
            frames: 4 * BAR,
            srate: 48000.0,
            file_bpm: Some(120.0),
        },
    );
    let id = s.fresh_id();
    let mut c = Clip::audio(id, "C:/x/loop.wav");
    f(&mut c);
    s.put(1, 0, c);
    (s, e)
}

fn audio(c: &mut Clip) -> &mut Audio {
    match &mut c.kind {
        Kind::Audio(a) => a,
        _ => panic!(),
    }
}

/// Oublie ce qui a ete recu jusqu'ici.
fn clear(e: &mut Fake) {
    e.take();
    e.set = Sets {
        shifters: e.set.shifters,
        ..Sets::default()
    };
}

#[test]
fn un_lancement_en_retard_garde_sa_region_entiere() {
    // Une autre case bat la mesure ; celle-ci se lance 20 ms apres la
    // frontiere : elle entre en phase, mais boucle toujours sur sa region
    // (elle bouclait sur ce qui restait, et glissait a chaque passe).
    let (mut s, mut e) = case(|_| {});
    let id = s.fresh_id();
    s.put(0, 0, Clip::midi(id, 1.0, notes(&[(0.0, 1.0, 60)])));
    s.click(&mut e, 0, 0);
    e.now = lat() + BAR + 960 - lat();
    s.tick(&mut e);
    clear(&mut e);
    s.click(&mut e, 1, 0);
    let c = e.take();
    let Some(Call::VoicePlay { v, start, at, .. }) =
        c.iter().find(|c| matches!(c, Call::VoicePlay { .. }))
    else {
        panic!("{c:?}")
    };
    assert_eq!(*start, 0, "{c:?}");
    let late = at - (lat() + BAR);
    assert!(late > 0, "en retard : {late}");
    assert!(
        c.contains(&Call::VoiceSeek {
            v: *v,
            pos: late as f64
        }),
        "{c:?}"
    );
}

#[test]
fn le_lancement_donne_tous_les_reglages_a_la_voix() {
    let (mut s, mut e) = case(|c| {
        let a = audio(c);
        a.pan = -0.5;
        a.pitch = 12.0;
        a.reverse = true;
        a.fade_in = 0.25;
        a.xfade = 0.02;
        a.env = Some(Adsr {
            a: 0.1,
            d: 0.2,
            s: 0.6,
            r: 0.3,
        });
    });
    s.click(&mut e, 1, 0);
    assert_eq!(
        e.set.shapes,
        vec![(
            1,
            Shape {
                pan: -0.5,
                reverse: true,
                fade_in: 0.25,
                xfade: 0.02,
                env: Some([0.1, 0.2, 0.6, 0.3]),
            },
            None
        )]
    );
    assert_eq!(e.set.elastic, vec![(1, 1.0, 2.0)]);
    // L'arret : l'enveloppe se relache a partir de la frontiere.
    e.now = lat() + 100;
    s.tick(&mut e);
    clear(&mut e);
    s.stop_col(&mut e, 1);
    assert_eq!(e.set.stops, vec![(1, Some(lat() + BAR + 14400), 0.3)]);
}

#[test]
fn un_bouton_tourne_ne_relance_ni_ne_deplace_rien() {
    let (mut s, mut e, _) = boucle_qui_joue();
    e.set.shifters = true;
    e.pos.insert(1, (BAR + BAR / 2) as f64);
    clear(&mut e);
    edit(&mut s, |a| {
        a.pan = 0.3;
        a.env = Some(Adsr::default());
    });
    s.audio_apply(&mut e, 1, 0);
    assert_eq!(e.take(), vec![], "ni region, ni saut, ni relance");
    assert_eq!(e.set.shapes.len(), 1);
    let (v, new, old) = e.set.shapes[0];
    assert_eq!((v, new.pan, old.unwrap().pan), (1, 0.3, 0.0));
    // Rien n'a change : rien ne part.
    clear(&mut e);
    s.audio_apply(&mut e, 1, 0);
    assert_eq!(e.take(), vec![]);
    assert!(e.set.shapes.is_empty() && e.set.rates.is_empty());
    // Le gain, puis la hauteur : l'etireur est prete en jouant.
    edit(&mut s, |a| a.gain = 0.5);
    s.audio_apply(&mut e, 1, 0);
    assert!(matches!(e.take()[..], [Call::VoiceRegion { v: 1, .. }]));
    edit(&mut s, |a| a.pitch = -12.0);
    s.audio_apply(&mut e, 1, 0);
    assert_eq!(e.take(), vec![]);
    assert_eq!(e.set.elastic, vec![(1, 1.0, 0.5)]);
}

#[test]
fn a_l_envers_en_jouant_la_boucle_reste_sur_la_grille() {
    let (mut s, mut e, _) = boucle_qui_joue();
    e.pos.insert(1, (BAR + BAR / 2) as f64);
    clear(&mut e);
    edit(&mut s, |a| a.reverse = true);
    s.audio_apply(&mut e, 1, 0);
    // A 1,5 mesure de la passe, la tete est a 1,5 mesure de la FIN.
    let want = (4 * BAR - 1 - (BAR + BAR / 2)) as f64;
    assert_eq!(e.take(), vec![Call::VoiceSeek { v: 1, pos: want }]);
    assert!(e.set.shapes[0].1.reverse);
    // Et l'editeur voit la tete reculer.
    let h0 = s.audio_head(1, 0, e.now, 48000.0).unwrap();
    e.now += 4800;
    let h1 = s.audio_head(1, 0, e.now, 48000.0).unwrap();
    assert!((h0 - want / 48000.0).abs() < 1e-6);
    assert!((h0 - h1 - 0.1).abs() < 1e-6, "{h0} {h1}");
}

#[test]
fn le_tempo_declare_change_la_vitesse_en_direct() {
    let (mut s, mut e, _) = boucle_qui_joue();
    e.pos.insert(1, (BAR + BAR / 2) as f64);
    clear(&mut e);
    // La source est en fait a 60 : elle passe deux fois plus vite, et sa
    // passe fait deux mesures.
    edit(&mut s, |a| a.src_bpm = Some(60.0));
    s.audio_changed(&mut e, 1, 0);
    assert_eq!(e.set.rates, vec![(1, 2.0)]);
    assert_eq!(s.clip(1, 0).unwrap().bars, 2.0);
    // Off : le fichier garde sa vitesse.
    clear(&mut e);
    edit(&mut s, |a| a.tempo = TempoMode::None);
    s.audio_changed(&mut e, 1, 0);
    assert_eq!(e.set.rates, vec![(1, 1.0)]);
    assert_eq!(s.clip(1, 0).unwrap().bars, 4.0);
    // Stretch : la hauteur reste, par l'etireur.
    clear(&mut e);
    e.set.shifters = true;
    edit(&mut s, |a| a.tempo = TempoMode::Stretch);
    s.audio_changed(&mut e, 1, 0);
    assert_eq!(e.set.elastic, vec![(1, 2.0, 1.0)]);
    assert!(e.set.rates.is_empty());
}

#[test]
fn un_grand_saut_de_tempo_garde_la_case_sur_la_grille() {
    // Au-dela de 2 %, la case gardait son ancien taux.
    let (mut s, mut e, _) = boucle_qui_joue();
    e.pos.insert(1, (BAR + BAR / 2) as f64);
    clear(&mut e);
    let n = e.now;
    s.sync_clock(&mut e, n, 0.0, FPB / 2.0, 4.0, false);
    assert_eq!(e.set.rates, vec![(1, 2.0)]);
}

#[test]
fn sans_etireur_libre_la_case_change_de_hauteur_et_le_dit() {
    let (mut s, mut e) = case(|c| {
        audio(c).tempo = TempoMode::Stretch;
        audio(c).src_bpm = Some(60.0);
    });
    e.set.shifters = false;
    s.click(&mut e, 1, 0);
    assert!(
        e.take()
            .iter()
            .any(|c| matches!(c, Call::VoicePlay { rate, .. } if *rate == 2.0))
    );
    assert!(
        s.flash
            .as_ref()
            .is_some_and(|f| f.0.contains("changes pitch")),
        "{:?}",
        s.flash.map(|f| f.0)
    );
}

#[test]
fn une_version_cuite_qu_on_regle_repasse_par_le_fichier_puis_se_recuit() {
    let (mut s, mut e) = case(|c| {
        audio(c).tempo = TempoMode::Stretch;
        audio(c).src_bpm = Some(60.0);
    });
    e.baked = true;
    s.click(&mut e, 1, 0);
    assert!(e.set.elastic.is_empty(), "la version cuite d'emblee");
    e.now = lat() + BAR / 2;
    s.tick(&mut e);
    e.pos.insert(1, 100.0);
    clear(&mut e);
    // La balance ne touche pas a la version cuite.
    edit(&mut s, |a| a.pan = 1.0);
    s.audio_apply(&mut e, 1, 0);
    assert_eq!(e.take(), vec![]);
    // La hauteur, si : le fichier par l'etireur, a sa place, en croisant.
    clear(&mut e);
    edit(&mut s, |a| a.pitch = 12.0);
    s.audio_apply(&mut e, 1, 0);
    let c = e.take();
    assert!(
        c.contains(&Call::VoiceSeek {
            v: 2,
            // Une demi-mesure entendue, et l'avance : deux fois plus vite.
            pos: (BAR + 2 * lat()) as f64
        }),
        "{c:?}"
    );
    assert_eq!(e.set.elastic, vec![(2, 2.0, 2.0)]);
    let sh = e.set.shapes[0].1;
    assert_eq!((sh.pan, sh.fade_in), (1.0, 0.005));
    // Pendant le geste, rien ne se cuit ; une demi-seconde apres, si.
    clear(&mut e);
    e.now += 4800;
    s.tick(&mut e);
    assert_eq!(e.take(), vec![]);
    e.now += 24000;
    s.tick(&mut e);
    // (Le faux moteur ne cuit pas de hauteur : la case garde l'etireur.)
    assert_eq!(e.take(), vec![]);
}

#[test]
fn un_one_shot_finit_en_fondu_et_un_arret_annule_le_garde() {
    let (mut s, mut e) = case(|c| {
        let a = audio(c);
        (a.len, a.looped, a.fade_out) = (1.0, false, 0.4);
    });
    s.click(&mut e, 1, 0);
    let end = lat() + 48000;
    assert_eq!(e.set.stops, vec![(1, Some(end), 0.4)]);
    e.now = lat() + 20000;
    s.tick(&mut e);
    let id = s.fresh_id();
    s.put(1, 1, Clip::audio(id, "C:/x/loop.wav"));
    clear(&mut e);
    // Une autre case prendrait la suite ; on l'annule : la fin datee revient.
    s.click(&mut e, 1, 1);
    s.click(&mut e, 1, 1);
    assert!(e.take().contains(&Call::VoiceKeep { v: 1 }));
    assert_eq!(e.set.stops.last(), Some(&(1, Some(end), 0.4)));
}

#[test]
fn une_case_audio_une_fois_se_tait_a_la_fin_de_sa_passe() {
    let (mut s, mut e) = case(|c| c.once = true);
    s.click(&mut e, 1, 0);
    let end = lat() + 4 * BAR;
    assert_eq!(e.set.stops, vec![(1, Some(end), 0.005)]);
    e.now = end - 1000;
    s.tick(&mut e);
    e.now = end + 10;
    s.tick(&mut e);
    assert!(s.cols[1].run.play.is_none());
    assert_eq!(s.state(1, 0), CellState::Stopped);
}

#[test]
fn une_case_midi_une_fois_se_tait_et_se_change_en_jouant() {
    let (mut s, mut e) = setup();
    let id = s.fresh_id();
    s.put(0, 0, Clip::midi(id, 1.0, notes(&[(0.0, 1.0, 60)])));
    s.click(&mut e, 0, 0);
    // A la troisieme passe, « une fois » : elle finit celle-ci.
    e.now = lat() + 2 * BAR + 1000;
    s.tick(&mut e);
    e.take();
    s.clip_mut(0, 0).unwrap().once = true;
    s.clip_changed(&mut e, 0, 0);
    e.now = lat() + 3 * BAR - 1000;
    s.tick(&mut e);
    assert!(e.take().contains(&Call::LaneStop {
        port: 1,
        at: lat() + 3 * BAR
    }),);
    e.now = lat() + 3 * BAR + 10;
    s.tick(&mut e);
    assert_eq!(s.state(0, 0), CellState::Stopped);
}

#[test]
fn un_overdub_dans_une_case_transposee_range_la_note_ecrite() {
    let (mut s, mut e) = setup();
    let id = s.fresh_id();
    let mut c = Clip::midi(id, 1.0, notes(&[(0.0, 1.0, 60)]));
    c.feel = Feel {
        transpose: 7,
        vel: 10,
        ..Feel::default()
    };
    s.put(0, 0, c);
    s.click(&mut e, 0, 0);
    e.now = lat() + 10;
    s.tick(&mut e);
    assert!(s.overdub(&mut e, 0));
    let (rec, end) = {
        let t = s.cols[0].run.dub.as_ref().unwrap().takes[0];
        (t.0, t.2)
    };
    // On joue un sol (67) : la case, transposee de 7, range un do.
    e.takes
        .insert(rec, vec![(24000, [0x90, 67, 100]), (36000, [0x80, 67, 0])]);
    e.now = end + 10;
    s.tick(&mut e);
    let c = s.clip(0, 0).unwrap();
    let n = c.notes().iter().find(|n| n.start > 0.5).unwrap();
    assert_eq!((n.pitch, n.vel), (60, 90));
    let p = c.played(4.0);
    assert!(
        p.iter()
            .any(|n| n.start > 0.5 && (n.pitch, n.vel) == (67, 100))
    );
}
