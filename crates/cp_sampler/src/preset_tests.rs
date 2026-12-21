//! Les presets : le texte aller-retour, un son absent, un preset de pad
//! pose ailleurs, le point d'un preset modifie, un seul pas d'annulation.

use super::*;
use crate::{Kit, P, PADS, PER_PAD, flags, param};

/// Un kit qui touche a tout : des chemins etranges, des drapeaux, un pad
/// chromatique, des valeurs qui ne tombent pas juste.
fn odd_kit() -> Kit {
    let mut k = Kit::new(4242);
    k.gain = -4.5;
    k.pads[0].path = Some(r"C:\Samples\Kick 01 = hard.wav".into());
    k.pads[0].preset = Some("Pluck".into());
    k.pads[0].v[P::Volume.k()] = -3.2;
    k.pads[0].v[P::Pan.k()] = -0.25;
    k.pads[0].v[P::Tune.k()] = 2.37;
    k.pads[0].v[P::Start.k()] = 0.0812;
    k.pads[0].v[P::End.k()] = 0.8273;
    k.pads[0].v[P::Attack.k()] = 5.3;
    k.pads[0].v[P::Decay.k()] = 351.7;
    k.pads[0].v[P::Sustain.k()] = 0.613;
    k.pads[0].v[P::Release.k()] = 1234.5;
    k.pads[0].v[P::Choke.k()] = 3.0;
    k.pads[0].v[P::Out.k()] = 2.0;
    k.pads[0].v[P::Flags.k()] = f64::from(flags::REVERSE | flags::GATE | flags::MUTE);
    k.pads[5].path = Some("D:/Échantillons/caisse claire [x].flac".into());
    k.pads[11].path = Some("piano.wav".into());
    k.pads[11].v[P::Key.k()] = 0.0;
    k.pads[11].v[P::KeyHigh.k()] = 127.0;
    k.pads[11].v[P::Root.k()] = 60.0;
    k.pads[15].v[P::Flags.k()] = f64::from(flags::SOLO | flags::LOOP);
    k
}

#[test]
fn un_kit_fait_l_aller_retour_par_le_texte() {
    let k = odd_kit();
    let pr = KitPreset::capture(&k);
    let t = encode_kit(&pr);
    assert!(t.starts_with("cp_sampler_kit 1\n"), "{t}");
    assert!(t.contains("\n[pad 1]\npreset=Pluck\npath=C:\\Samples\\Kick 01 = hard.wav\n"));
    assert!(
        t.contains("flags=reverse hold mute\n"),
        "les drapeaux en mots"
    );
    let back = decode_kit(&t).unwrap();
    assert_eq!(back, pr, "au bit pres");
    assert_eq!(
        encode_kit(&back),
        t,
        "le texte relu se reecrit a l'identique"
    );
    assert!(!back.differs(&k));
    // Les fins de ligne de Windows et une marque d'ordre des octets.
    let crlf = format!("\u{feff}{}", t.replace('\n', "\r\n"));
    assert_eq!(decode_kit(&crlf).unwrap(), pr);
}

#[test]
fn un_pad_fait_l_aller_retour_avec_ou_sans_son() {
    let k = odd_kit();
    let bare = PadPreset::capture(&k.pads[0], false);
    assert_eq!(bare.path, None);
    assert_eq!(bare.get(P::Key), None, "jamais les notes");
    assert_eq!(
        bare.get(P::Flags),
        Some(f64::from(flags::REVERSE | flags::GATE)),
        "ni Mute ni Solo"
    );
    let t = encode_pad(&bare);
    assert!(!t.contains("path="));
    assert!(!t.contains("key="));
    assert_eq!(decode_pad(&t).unwrap(), bare);
    let full = PadPreset::capture(&k.pads[0], true);
    let t = encode_pad(&full);
    assert!(t.contains("path=C:\\Samples\\Kick 01 = hard.wav\n"));
    assert_eq!(decode_pad(&t).unwrap(), full);
    // Les notes et Mute ecrits a la main ne passent pas.
    let hand = "cp_sampler_pad 1\nkey=60\nflags=mute loop\ntune=3\n";
    let p = decode_pad(hand).unwrap();
    assert_eq!(p.get(P::Key), None);
    assert_eq!(p.get(P::Flags), Some(f64::from(flags::LOOP)));
    assert_eq!(p.get(P::Tune), Some(3.0));
}

#[test]
fn un_texte_abime_ou_d_une_autre_version() {
    assert_eq!(
        decode_kit("cp_sampler_kit 2\ngain=0\n"),
        None,
        "une autre version"
    );
    assert_eq!(decode_kit(""), None);
    assert_eq!(
        decode_pad("cp_sampler_kit 1\n"),
        None,
        "un kit n'est pas un pad"
    );
    // Ce qui manque garde le defaut, l'inconnu s'ignore, l'illisible aussi,
    // le hors plage revient dans la plage.
    let t = "cp_sampler_kit 1\n# un commentaire\ngain=99\ncolor=red\n\
             [pad 3]\nvolume=-6\ntune=abc\nrelease=-5\nwobble=1\n\
             [pad 99]\nvolume=-1\n[groove]\nvolume=-2\n";
    let pr = decode_kit(t).unwrap();
    assert_eq!(pr.gain, 12.0);
    let p = &pr.pads[2];
    assert_eq!(p.get(P::Volume), -6.0);
    assert_eq!(p.get(P::Tune), 0.0, "illisible : le defaut");
    assert_eq!(p.get(P::Release), 0.0, "ramene dans la plage");
    assert_eq!(p.get(P::Key), 38.0, "absente : la note du pad 3");
    assert!(
        pr.pads
            .iter()
            .enumerate()
            .all(|(i, q)| i == 2 || q.get(P::Volume) == 0.0),
        "une section inconnue ne touche a rien"
    );
}

#[test]
fn un_son_absent_garde_son_chemin_et_se_signale() {
    let mut k = Kit::new(1);
    k.pads[0].path = Some("C:/ok/kick.wav".into());
    k.pads[3].path = Some("E:/disque debranche/snare.wav".into());
    k.pads[9].path = Some("E:/disque debranche/hat.wav".into());
    let t = encode_kit(&KitPreset::capture(&k));
    let pr = decode_kit(&t).unwrap();
    let exists = |f: &str| f.starts_with("C:/ok/");
    assert_eq!(pr.missing(exists), vec![3, 9]);
    assert_eq!(
        pr.pads[3].path.as_deref(),
        Some("E:/disque debranche/snare.wav"),
        "le chemin reste : le disque rebranche, le son revient"
    );
    // Pose, le kit les garde aussi (l'effet dira qu'il ne les lit pas).
    let mut dst = Kit::new(7);
    dst.apply_kit(&pr, "Live");
    assert_eq!(dst.pads[9].path, pr.pads[9].path);
    assert_eq!(dst.kid, 7, "le numero du kit (sa boite) ne change pas");
    assert_eq!(dst.mailbox(0).lines().count(), 3);
}

#[test]
fn un_preset_de_pad_pose_sur_un_autre_pad() {
    let k = odd_kit();
    let pr = PadPreset::capture(&k.pads[0], false);
    let mut dst = Kit::new(9);
    dst.pads[5].path = Some("snare.wav".into());
    dst.pads[5].v[P::Flags.k()] = f64::from(flags::SOLO);
    let (w, paths) = dst.apply_pad(5, &pr, "Mine");
    let p = &dst.pads[5];
    assert!(!paths, "sans son, le pad garde le sien");
    assert_eq!(p.path.as_deref(), Some("snare.wav"));
    assert_eq!(p.preset.as_deref(), Some("Mine"));
    assert_eq!(p.get(P::Key), 41.0, "la note du pad 6 reste");
    assert_eq!(p.get(P::Root), 41.0);
    assert_eq!(p.get(P::Tune), 2.37);
    assert_eq!(p.get(P::Release), 1234.5);
    assert_eq!(
        p.flags(),
        flags::SOLO | flags::REVERSE | flags::GATE,
        "le son prend Reverse et Hold, le pad garde son Solo, pas le Mute d'origine"
    );
    assert!(w.contains(&(P::Tune.index(5), 2.37)));
    assert!(
        !w.iter().any(|(i, _)| *i == P::Key.index(5)),
        "aucune note ecrite"
    );
    assert!(
        w.iter()
            .all(|(i, _)| P::of_index(*i).is_some_and(|(pad, _)| pad == 5))
    );
    assert!(!pr.differs(p));
    // Avec son son : le chemin passe.
    let full = PadPreset::capture(&k.pads[0], true);
    let (_, paths) = dst.apply_pad(2, &full, "Mine+");
    assert!(paths);
    assert_eq!(dst.pads[2].path, k.pads[0].path);
    // Un preset d'usine ne touche qu'a ce qu'il porte.
    let before = dst.pads[5].clone();
    let pluck = factory_preset("Pluck").unwrap();
    dst.apply_pad(5, &pluck, "Pluck");
    let p = &dst.pads[5];
    assert_eq!(p.get(P::Sustain), 0.0);
    assert_eq!(
        p.get(P::Tune),
        before.get(P::Tune),
        "Pluck ne change pas la hauteur"
    );
    assert_eq!(p.get(P::Start), before.get(P::Start));
    assert_eq!(
        p.flags(),
        flags::SOLO,
        "Pluck est un one-shot, le Solo reste"
    );
    assert!(dst.apply_pad(PADS, &pluck, "x").0.is_empty());
}

#[test]
fn le_point_d_un_preset_modifie() {
    let k = odd_kit();
    let pr = KitPreset::capture(&k);
    let mut cur = k.clone();
    assert!(!pr.differs(&cur));
    // Un demi-pas : REAPER a pu arrondir, c'est la meme valeur.
    cur.pads[0].v[P::Volume.k()] += 0.04;
    assert!(!pr.differs(&cur));
    cur.pads[0].v[P::Volume.k()] += 0.2;
    assert!(pr.differs(&cur), "un reglage bouge");
    let mut cur = k.clone();
    cur.gain += 1.0;
    assert!(pr.differs(&cur), "le gain");
    let mut cur = k.clone();
    cur.pads[7].path = Some("other.wav".into());
    assert!(pr.differs(&cur), "un son pose");
    let mut cur = k.clone();
    cur.pads[0].v[P::Flags.k()] = f64::from(flags::REVERSE);
    assert!(pr.differs(&cur), "un drapeau");
    let mut cur = k.clone();
    cur.pads[0].preset = Some("Other".into());
    cur.preset = Some("Another".into());
    assert!(!pr.differs(&cur), "les noms ne sont pas le son");
    // Le pad : seulement ce que le preset porte.
    let pp = factory_preset("Octave up").unwrap();
    let mut pad = k.pads[0].clone();
    assert!(pp.differs(&pad));
    pad = pp.applied(&pad);
    assert!(!pp.differs(&pad));
    pad.v[P::Volume.k()] = -20.0;
    assert!(!pp.differs(&pad), "Octave up ne porte pas le volume");
    pad.v[P::Tune.k()] = 11.0;
    assert!(pp.differs(&pad));
    // Mute et Solo ne rendent jamais un preset de pad modifie.
    let pl = factory_preset("Loop").unwrap();
    let mut pad = pl.applied(&k.pads[3]);
    pad.v[P::Flags.k()] = f64::from(pad.flags() | flags::MUTE);
    assert!(!pl.differs(&pad));
    pad.v[P::Flags.k()] = f64::from(flags::MUTE);
    assert!(pl.differs(&pad), "la boucle coupee, si");
    // Avec son son, changer de son l'eloigne.
    let ps = PadPreset::capture(&k.pads[0], true);
    let mut pad = k.pads[0].clone();
    assert!(!ps.differs(&pad));
    pad.path = Some("x.wav".into());
    assert!(ps.differs(&pad));
}

/// Un faux REAPER : il note chaque appel, dans l'ordre.
#[derive(Default)]
struct Fake {
    kit: Option<Kit>,
    log: Vec<String>,
    params: Vec<(usize, f64)>,
}

impl Host for Fake {
    fn begin(&mut self) -> Option<Kit> {
        self.log.push("begin".into());
        self.kit.clone()
    }
    fn set(&mut self, index: usize, v: f64) {
        self.log.push("set".into());
        self.params.push((index, v));
    }
    fn keep(&mut self, kit: &Kit, paths: bool) {
        self.log.push(format!("keep paths={paths}"));
        self.kit = Some(kit.clone());
    }
    fn end(&mut self, what: &str) {
        self.log.push(format!("end {what}"));
    }
}

/// Le journal a UN pas d'annulation : un `begin` en tete, un `end` au
/// bout, tout le reste entre les deux.
fn one_step(log: &[String]) -> bool {
    log.first().map(String::as_str) == Some("begin")
        && log.last().is_some_and(|l| l.starts_with("end "))
        && log.iter().filter(|l| *l == "begin").count() == 1
        && log.iter().filter(|l| l.starts_with("end ")).count() == 1
}

#[test]
fn charger_un_kit_tient_en_un_pas_d_annulation() {
    let pr = KitPreset::capture(&odd_kit());
    let mut h = Fake {
        kit: Some(Kit::new(77)),
        ..Default::default()
    };
    let kit = load_kit(&pr, "Studio", &mut h).unwrap();
    assert!(one_step(&h.log), "{:?}", h.log);
    assert_eq!(h.log.last().unwrap(), "end CP Sampler: kit preset 'Studio'");
    assert_eq!(h.log[h.log.len() - 2], "keep paths=true", "les sons avec");
    assert_eq!(
        h.params.len(),
        PADS * PER_PAD + 1,
        "chaque reglage, et le gain"
    );
    assert!(h.params.contains(&(param::GAIN, -4.5)));
    assert!(h.params.contains(&(P::Release.index(0), 1234.5)));
    assert!(
        h.params.contains(&(P::Key.index(11), 0.0)),
        "les notes aussi"
    );
    assert_eq!(kit.kid, 77, "la boite du kit reste la sienne");
    assert_eq!(kit.preset.as_deref(), Some("Studio"));
    assert_eq!(kit.pads[0].preset.as_deref(), Some("Pluck"));
    assert!(!pr.differs(&kit));
    // Pas de kit possible : le pas s'ouvre et se ferme, rien d'autre.
    let mut h = Fake::default();
    assert!(load_kit(&pr, "Studio", &mut h).is_none());
    assert_eq!(h.log, ["begin", "end CP Sampler: kit preset 'Studio'"]);
}

#[test]
fn poser_un_preset_de_pad_tient_en_un_pas_d_annulation() {
    let mut h = Fake {
        kit: Some(Kit::new(5)),
        ..Default::default()
    };
    let pr = factory_preset("Swell").unwrap();
    let kit = load_pad(4, &pr, "Swell", &mut h).unwrap();
    assert!(one_step(&h.log), "{:?}", h.log);
    assert_eq!(
        h.log[h.log.len() - 2],
        "keep paths=false",
        "le son ne change pas"
    );
    assert_eq!(h.params.len(), 5, "A, D, S, R et le mode");
    assert_eq!(kit.pads[4].preset.as_deref(), Some("Swell"));
    assert_eq!(kit.pads[4].get(P::Attack), 800.0);
    // Avec un son : la boite aux lettres aussi.
    let mut src = Kit::new(1).pads[0].clone();
    src.path = Some("C:/a.wav".into());
    let mut h = Fake {
        kit: Some(Kit::new(5)),
        ..Default::default()
    };
    load_pad(0, &PadPreset::capture(&src, true), "A", &mut h).unwrap();
    assert!(one_step(&h.log));
    assert!(h.log.contains(&"keep paths=true".to_string()));
    // Un pad qui n'existe pas : rien.
    let mut h = Fake {
        kit: Some(Kit::new(5)),
        ..Default::default()
    };
    assert!(load_pad(PADS, &pr, "Swell", &mut h).is_none());
    assert_eq!(h.log.len(), 2);
}

#[test]
fn les_presets_d_usine() {
    let f = factory();
    assert!(f.len() >= 6);
    for name in ["Pluck", "Long", "Reverse", "Chop"] {
        assert!(factory_preset(name).is_some(), "{name}");
    }
    let mut names: Vec<&str> = f.iter().map(|(n, _)| *n).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), f.len(), "des noms uniques");
    let any = odd_kit();
    for (n, p) in &f {
        // Le texte ne les change pas, ils ne portent ni son ni note.
        assert_eq!(&decode_pad(&encode_pad(p)).unwrap(), p, "{n}");
        assert_eq!(p.path, None, "{n}");
        assert_eq!(p.get(P::Key), None, "{n}");
        for (i, pad) in any.pads.iter().enumerate() {
            let q = p.applied(pad);
            assert_eq!(q.path, pad.path, "{n} sur le pad {i}");
            assert_eq!(q.get(P::Key), pad.get(P::Key));
            assert!(!p.differs(&q), "{n} pose n'est pas modifie");
            if *n != "Init" {
                assert_eq!(q.get(P::Volume), pad.get(P::Volume), "{n}");
                assert_eq!(q.get(P::Start), pad.get(P::Start), "{n}");
            }
        }
    }
    assert_eq!(factory_preset("pluck"), factory_preset("Pluck"));
    assert_eq!(
        factory_preset("Reverse").unwrap().get(P::Flags),
        Some(f64::from(flags::REVERSE))
    );
}

#[test]
fn noms_fichiers_et_listes() {
    assert_eq!(clean_name("  My Kit  "), "My Kit");
    assert_eq!(clean_name("A/B:C*?"), "A_B_C__");
    assert_eq!(clean_name("trailing..."), "trailing");
    assert_eq!(clean_name("   "), "");
    assert_eq!(clean_name(&"x".repeat(100)).len(), 64);
    assert_eq!(file_name("808 (dry)"), "808 (dry).txt");
    assert_eq!(name_of("808 (dry).txt").as_deref(), Some("808 (dry)"));
    assert_eq!(name_of("notes.md"), None);
    assert_eq!(name_of(".txt"), None);
    let user = vec!["Kick Tight".to_string(), "pluck".to_string()];
    let l = pad_list(&user);
    assert_eq!(l[0], ("Kick Tight".to_string(), false));
    assert_eq!(l[1], ("pluck".to_string(), false));
    assert!(
        !l.iter().any(|(n, f)| *f && n == "Pluck"),
        "le sien cache celui d'usine"
    );
    assert!(l.iter().any(|(n, f)| *f && n == "Reverse"));
    let names = ["a", "b", "c"];
    assert_eq!(step(&names, Some("b"), 1), Some(2));
    assert_eq!(step(&names, Some("c"), 1), Some(0), "elle boucle");
    assert_eq!(step(&names, Some("a"), -1), Some(2));
    assert_eq!(step(&names, None, 1), Some(0));
    assert_eq!(step(&names, None, -1), Some(2));
    assert_eq!(step(&names, Some("gone"), 1), Some(0));
    assert_eq!(step::<&str>(&[], None, 1), None);
}
