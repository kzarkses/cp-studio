//! Ce qui change PENDANT qu'une voix sonne ne claque pas : mesure hors ligne,
//! le meme geste avec et sans le fondu (`Param::Soft`), aux petits blocs.

use super::*;
use cp_engine::VoiceH;

const SR: f64 = 48000.0;

/// Des reglages poses ensemble.
type Pose = &'static [(Param, f64)];

fn block(h: &mut AudioHost, frames: usize) -> Vec<f64> {
    let mut out = vec![0.0; frames * 2];
    h.pull(0, 0.0, 2, &mut out);
    h.poll();
    out
}

/// Le plus grand pas d'un echantillon au suivant, et le plus grand eclat dans
/// l'aigu (quatrieme difference : un sinus grave y vaut un milliardieme, une
/// marche y vaut six fois sa hauteur).
fn click(x: &[f64]) -> (f64, f64) {
    let step = x
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0, f64::max);
    let hf = x
        .windows(5)
        .map(|w| (w[0] - 4.0 * w[1] + 6.0 * w[2] - 4.0 * w[3] + w[4]).abs())
        .fold(0.0, f64::max);
    (step, hf)
}

fn low(n: usize) -> Vec<f32> {
    (0..n)
        .map(|i| (std::f64::consts::TAU * 100.0 * i as f64 / SR).sin() as f32 * 0.5)
        .collect()
}

/// Joue un La grave en boucle, applique `sets` au bout de `at` blocs, et rend
/// la mesure (les deux canaux mis bout a bout).
fn gesture(
    soft: bool,
    frames: usize,
    looped: bool,
    before: &[(Param, f64)],
    sets: &[(Param, f64)],
) -> (f64, f64) {
    let mut h = AudioHost::new(None, SR);
    h.set_shift_factory(Box::new(|| Box::new(cp_engine::shift::LinearRt::new(1000))));
    let c = h.load_samples(low(48000), 1, SR).unwrap();
    block(&mut h, frames);
    let v: VoiceH = h.play(0, c, 4800, 43000, looped, 1.0).unwrap();
    if !soft {
        h.set(v, Param::Soft, 0.0);
    }
    for &(p, x) in before {
        h.set(v, p, x);
    }
    // La tete tombe a une crete (le pire moment pour une coupure).
    let lead = (4800 + 120) / frames + 1;
    let (mut l, mut r) = (Vec::new(), Vec::new());
    let mut run = |h: &mut AudioHost, n: usize| {
        for _ in 0..n {
            for f in block(h, frames).chunks(2) {
                l.push(f[0]);
                r.push(f[1]);
            }
        }
    };
    run(&mut h, lead);
    for &(p, x) in sets {
        h.set(v, p, x);
    }
    // (Pas plus loin : le point de boucle d'une region quelconque claque de
    // lui-meme, c'est le reglage « crossfade » qui s'en charge.)
    run(&mut h, 2400 / frames);
    let skip = 600; // l'attaque du depart n'est pas le sujet
    let (a, b) = (click(&l[skip..]), click(&r[skip..]));
    (a.0.max(b.0), a.1.max(b.1))
}

#[test]
fn ce_qui_change_en_jouant_ne_claque_pas() {
    use Param::*;
    let adsr: Pose = &[(Attack, 0.01), (Decay, 0.02), (Sustain, 0.9), (Env, 1.0)];
    let cases: [(&str, bool, Pose, Pose); 13] = [
        ("balance", true, &[], &[(Pan, -0.9)]),
        ("gain", true, &[], &[(Gain, 0.2)]),
        (
            "enveloppe allumee",
            true,
            &[],
            &[(Attack, 0.2), (Decay, 0.1), (Sustain, 0.4), (Env, 1.0)],
        ),
        ("enveloppe eteinte", true, adsr, &[(Env, 0.0)]),
        ("tenue", true, adsr, &[(Sustain, 0.2)]),
        ("boucle plus courte", true, &[], &[(LoopEnd, 9500.0)]),
        ("debut deplace", true, &[], &[(LoopStart, 20117.0)]),
        ("fin d'une fois", false, &[], &[(LoopEnd, 9500.0)]),
        ("a l'envers", true, &[], &[(Reverse, 1.0)]),
        ("fondu de boucle", true, &[], &[(LoopXfade, 0.05)]),
        (
            "region puis saut",
            true,
            &[],
            &[(LoopEnd, 9000.0), (Pos, 6071.0)],
        ),
        ("etireur prete", true, &[], &[(Tempo, 0.8)]),
        ("etire, balance", true, &[(Tempo, 0.8)], &[(Pan, 0.9)]),
    ];
    let mut bad = Vec::new();
    for frames in [64, 128] {
        for (name, looped, before, sets) in cases {
            let old = gesture(false, frames, looped, before, sets);
            let new = gesture(true, frames, looped, before, sets);
            eprintln!(
                "{name:20} {frames:4} : pas {:.4} -> {:.4}, aigu {:.5} -> {:.5}",
                old.0, new.0, old.1, new.1
            );
            // La pente du sinus fait 0,0065 ; le fondu en ajoute au plus
            // l'ecart / 240.
            if new.0 > 0.013 || new.1 > 0.012 {
                bad.push(name);
            }
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}

/// Un glisser, ce sont des changements a chaque battement, parfois plus
/// rapproches que le fondu : l'ecart se resorbe, il ne saute pas.
#[test]
fn un_glisser_ne_claque_pas() {
    let mut h = AudioHost::new(None, SR);
    let c = h.load_samples(low(48000), 1, SR).unwrap();
    block(&mut h, 64);
    let v = h.play(0, c, 2000, 0, true, 1.0).unwrap();
    // Le point de boucle, lui, est fondu : il n'est pas le sujet.
    h.set(v, Param::LoopXfade, 0.01);
    let mut x = Vec::new();
    for k in 0..400 {
        if k > 20 {
            let t = k as f64 / 400.0;
            h.set(v, Param::Pan, -t);
            h.set(v, Param::LoopStart, 2000.0 + 40.0 * k as f64);
            h.set(v, Param::LoopEnd, 40000.0 - 60.0 * k as f64);
        }
        x.extend(block(&mut h, 64).chunks(2).map(|f| f[0]));
    }
    let (step, hf) = click(&x[600..]);
    eprintln!("glisser : pas {step:.4}, aigu {hf:.5}");
    assert!(step < 0.02 && hf < 0.03, "{step} {hf}");
}

/// Un arret date plus proche que son fondu se raccourcit, il ne commence pas
/// a mi-hauteur ; et il finit a l'heure.
#[test]
fn un_arret_trop_proche_pour_son_fondu_ne_saute_pas() {
    let mut h = AudioHost::new(None, SR);
    let c = h.load_samples(vec![0.5; 96000], 1, SR).unwrap();
    block(&mut h, 64);
    let v = h.play(0, c, 0, 0, true, 1.0).unwrap();
    let mut x = Vec::new();
    for _ in 0..40 {
        x.extend(block(&mut h, 64).chunks(2).map(|f| f[0]));
    }
    // Un fondu d'une demi-seconde demande 20 ms avant l'arret.
    let at = h.core().clock_now() + 960;
    assert!(h.stop_at(v, at, 0.5));
    for _ in 0..40 {
        x.extend(block(&mut h, 64).chunks(2).map(|f| f[0]));
    }
    let (step, _) = click(&x[600..]);
    assert!(step < 0.004, "{step}");
    let last = x.iter().rposition(|v| *v != 0.0).unwrap() as i64;
    assert!((last - (40 * 64 + 960)).abs() < 70, "{last}");
}

/// Les trois courbes que la Session donne a l'enveloppe (les memes nombres
/// que `cp_session::ENV_CURVES`) : ce que l'editeur dessine est ce qui sonne.
#[test]
fn l_enveloppe_passe_ou_on_la_dessine() {
    use Param::*;
    let mut h = AudioHost::new(None, SR);
    // Une matiere constante : on n'entend que l'enveloppe.
    let c = h.load_samples(vec![0.5f32; 48000], 1, SR).unwrap();
    block(&mut h, 256);
    let v: VoiceH = h.play(0, c, 0, 48000, false, 1.0).unwrap();
    for (p, x) in [
        (Attack, 0.1),
        (Decay, 0.2),
        (Sustain, 0.4),
        (Release, 0.3),
        (ACurve, 0.1435),
        (DCurve, -0.5283),
        (RCurve, -0.3406),
        (Env, 1.0),
    ] {
        h.set(v, p, x);
    }
    let mut l = Vec::new();
    while l.len() < 48000 {
        l.extend(block(&mut h, 256).chunks(2).map(|f| f[0]));
    }
    let law = |x: f64, k: f64| x / (x + k * (1.0 - x));
    let full = l[(0.1 * SR) as usize];
    for (t, want) in [
        (0.05, law(0.5, 0.742)),
        (0.15, 1.0 - 0.6 * law(0.25, 1.0 / 3.0)),
        (0.2, 1.0 - 0.6 * law(0.5, 1.0 / 3.0)),
        (0.5, 0.4),
        (0.85, 0.4 * (1.0 - law(0.5, 0.4925))),
    ] {
        let got = l[(t * SR) as usize] / full;
        assert!(
            (got - want).abs() < 0.01,
            "{t} s : {got:.3}, dessine {want:.3}"
        );
    }
}
