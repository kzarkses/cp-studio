//! Le kit, et sa correspondance avec l'effet tel qu'il est ecrit.

use super::*;

/// Les lignes `sliderN:defaut<lo,hi,pas>-Nom` de l'effet.
fn sliders() -> Vec<(usize, f64, f64, f64, String)> {
    let src = include_str!("../../cp_module/src/cp_sampler.jsfx");
    let mut v = Vec::new();
    for ln in src.lines() {
        let Some(rest) = ln.strip_prefix("slider") else {
            continue;
        };
        let Some((n, def)) = rest.split_once(':') else {
            continue;
        };
        let Ok(n) = n.parse::<usize>() else { continue };
        let (d, r) = def.split_once('<').unwrap();
        let (rng, name) = r.split_once('>').unwrap();
        let mut it = rng.split(',');
        let lo: f64 = it.next().unwrap().parse().unwrap();
        let hi: f64 = it.next().unwrap().parse().unwrap();
        v.push((n - 1, d.parse().unwrap(), lo, hi, name.to_string()));
    }
    v
}

#[test]
fn chaque_parametre_est_a_sa_place_dans_l_effet() {
    let s = sliders();
    assert_eq!(s.len(), param::COUNT, "le nombre de parametres de l'effet");
    for (i, def, lo, hi, name) in &s {
        if let Some((pad, p)) = P::of_index(*i) {
            assert_eq!(p.index(pad), *i);
            assert_eq!(p.range(), (*lo, *hi), "{name}");
            assert_eq!(p.default_for(pad), *def, "{name}");
            assert!(name.starts_with(&format!("-Pad {} ", pad + 1)), "{name}");
        }
    }
    let name = |i: usize| s.iter().find(|x| x.0 == i).map(|x| x.4.clone()).unwrap();
    assert_eq!(name(param::KIT), "-Kit");
    assert_eq!(name(param::REV), "-Revision");
    assert_eq!(name(param::LOADED), "-Loaded");
    assert_eq!(name(param::MAILBOX), "-Mailbox read");
    assert_eq!(name(P::Flags.index(15)), "-Pad 16 Flags");
}

#[test]
fn la_piste_garde_le_numero_et_les_chemins() {
    let mut k = Kit::new(4242);
    k.pads[0].path = Some(r"C:\Samples\Kick 01.wav".into());
    k.pads[5].path = Some("D:/x/snare=hard.flac".into());
    let t = k.to_ext();
    let back = Kit::from_ext(&t).unwrap();
    assert_eq!(back.kid, 4242);
    assert_eq!(back.pads[0].path, k.pads[0].path);
    assert_eq!(back.pads[5].path, k.pads[5].path, "un « = » dans le chemin");
    assert_eq!(back.pads[1].path, None);
    assert_eq!(Kit::from_ext("v2\nkid=1\n"), None, "une autre version");
    assert_eq!(Kit::from_ext("v1\n"), None, "sans numero");
}

#[test]
fn la_boite_aux_lettres_nomme_les_pads_charges() {
    let mut k = Kit::new(7);
    k.pads[0].path = Some(r"C:\a b\kick.wav".into());
    k.pads[15].path = Some("C:/z.wav".into());
    assert_eq!(k.mailbox(0), "0 C:\\a b\\kick.wav\n15 C:/z.wav\n");
    assert_eq!(k.mailbox(1), "16 C:\\a b\\kick.wav\n31 C:/z.wav\n");
}

#[test]
fn echanger_deux_pads_garde_les_notes() {
    let mut k = Kit::new(1);
    k.pads[0].path = Some("kick.wav".into());
    k.pads[0].v[P::Tune.k()] = 3.0;
    k.pads[2].path = Some("snare.wav".into());
    k.pads[2].v[P::Volume.k()] = -6.0;
    let w = k.swap(0, 2);
    assert_eq!(k.pads[0].path.as_deref(), Some("snare.wav"));
    assert_eq!(k.pads[2].path.as_deref(), Some("kick.wav"));
    assert_eq!(k.pads[0].get(P::Key), 36.0, "la note reste a sa place");
    assert_eq!(k.pads[2].get(P::Key), 38.0);
    assert_eq!(k.pads[0].get(P::Volume), -6.0, "le reglage suit le son");
    assert_eq!(k.pads[2].get(P::Tune), 3.0);
    assert!(w.contains(&(P::Volume.index(0), -6.0)));
    assert!(w.contains(&(P::Tune.index(2), 3.0)));
    assert!(!w.iter().any(|(i, _)| *i == P::Key.index(0)));
    assert!(k.swap(3, 3).is_empty());
}

#[test]
fn noms_valeurs_et_numeros() {
    assert_eq!(note_name(60), "C4");
    assert_eq!(note_name(36), "C2");
    assert_eq!(note_name(37), "C#2");
    assert_eq!(P::Volume.format(-60.0), "-inf dB");
    assert_eq!(P::Volume.format(-3.04), "-3.0 dB");
    assert_eq!(P::Pan.format(-0.25), "25L");
    assert_eq!(P::Pan.format(0.0), "C");
    assert_eq!(P::Release.format(1500.0), "1.50 s");
    assert_eq!(P::Out.format(1.0), "3/4");
    assert_eq!(P::Choke.clamp(3.4), 3.0);
    assert_eq!(P::Tune.clamp(99.0), 48.0);
    assert_eq!(P::Start.clamp(f64::NAN), 0.0);
    let mut p = Pad::new(0);
    p.path = Some(r"C:\Kits\808\Kick.Long.wav".into());
    assert_eq!(p.name().as_deref(), Some("Kick.Long"));
    assert!(!p.chromatic());
    p.v[P::KeyHigh.k()] = 127.0;
    assert!(p.chromatic());
    for s in 0..2000u64 {
        let k = kid_from(s);
        assert!((1..16_777_215).contains(&k));
    }
    assert_ne!(kid_from(1), kid_from(2));
}

#[test]
fn copier_un_pad_garde_la_note_de_l_arrivee() {
    let mut k = Kit::new(1);
    k.pads[0].path = Some("kick.wav".into());
    k.pads[0].v[P::Volume.k()] = -6.0;
    let w = k.copy(0, 5);
    assert_eq!(k.pads[5].path.as_deref(), Some("kick.wav"));
    assert_eq!(
        k.pads[0].path.as_deref(),
        Some("kick.wav"),
        "la source reste"
    );
    assert_eq!(k.pads[5].get(P::Volume), -6.0);
    assert_eq!(k.pads[5].get(P::Key), 41.0, "la note de l'arrivee reste");
    assert!(w.contains(&(P::Volume.index(5), -6.0)));
    assert!(!w.iter().any(|(i, _)| *i == P::Key.index(5)));
    assert!(k.copy(2, 2).is_empty());
}

#[test]
fn le_pas_de_chaque_reglage_est_celui_de_l_effet() {
    let src = include_str!("../../cp_module/src/cp_sampler.jsfx");
    let mut seen = 0;
    for ln in src.lines() {
        let Some((n, def)) = ln.strip_prefix("slider").and_then(|r| r.split_once(':')) else {
            continue;
        };
        let Ok(n) = n.parse::<usize>() else { continue };
        let Some((pad, p)) = P::of_index(n - 1) else {
            continue;
        };
        let rng = def.split_once('<').unwrap().1.split_once('>').unwrap().0;
        let step: f64 = rng.split(',').nth(2).unwrap().parse().unwrap();
        assert_eq!(p.step(), step, "pad {} {}", pad + 1, p.key());
        seen += 1;
    }
    assert_eq!(seen, PADS * PER_PAD);
    for p in P::ALL {
        assert_eq!(P::from_key(p.key()), Some(p));
    }
    assert_eq!(P::from_key("volume "), None);
}

#[test]
fn la_piste_garde_les_noms_des_presets() {
    let mut k = Kit::new(12);
    k.preset = Some("808 Dry".into());
    k.pads[0].path = Some("C:/kick.wav".into());
    k.pads[0].preset = Some("Pluck".into());
    k.pads[3].preset = Some("Long = tail".into());
    let t = k.to_ext();
    let back = Kit::from_ext(&t).unwrap();
    assert_eq!(back.preset.as_deref(), Some("808 Dry"));
    assert_eq!(back.pads[0].preset.as_deref(), Some("Pluck"));
    assert_eq!(back.pads[3].preset.as_deref(), Some("Long = tail"));
    assert_eq!(back.pads[3].path, None, "un nom n'est pas un son");
    assert_eq!(back.pads[0].path.as_deref(), Some("C:/kick.wav"));
    // Le texte d'avant les presets se lit toujours.
    let old = Kit::from_ext("v1\nkid=3\n0=C:/a.wav\n").unwrap();
    assert_eq!(old.preset, None);
    assert_eq!(old.pads[0].preset, None);
    // Echanger et copier emportent le nom avec le son.
    let w = k.swap(0, 3);
    assert!(!w.is_empty());
    assert_eq!(k.pads[3].preset.as_deref(), Some("Pluck"));
    assert_eq!(k.pads[0].preset.as_deref(), Some("Long = tail"));
    k.copy(3, 9);
    assert_eq!(k.pads[9].preset.as_deref(), Some("Pluck"));
}
