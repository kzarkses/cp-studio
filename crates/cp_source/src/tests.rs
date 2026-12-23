//! Le moteur juge a l'oreille des nombres : il joue, il ne claque pas, il
//! repond a chaque reglage selon sa loi, un patch v0.2 sonne comme en v0.2
//! (l'oracle `v02`), et il coute moins que la v0.2.

use std::sync::Arc;

use crate::v02::Engine02;
use crate::wavetable::fft;
use crate::*;

const SR: f64 = 48000.0;

fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len().max(1) as f64).sqrt()
}

fn db(a: f64, b: f64) -> f64 {
    20.0 * (a / b).log10()
}

/// Le plus grand pas d'un echantillon au suivant.
fn max_step(x: &[f32]) -> f32 {
    x.windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0f32, f32::max)
}

/// Les passages par zero en montant : la hauteur d'un son simple.
fn crossings(x: &[f32]) -> usize {
    x.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count()
}

fn hz(x: &[f32]) -> f64 {
    crossings(x) as f64 * SR / x.len() as f64
}

fn render(e: &mut Engine, n: usize) -> (Vec<f32>, Vec<f32>) {
    let mut l = vec![0f32; n];
    let mut r = vec![0f32; n];
    for (cl, cr) in l.chunks_mut(256).zip(r.chunks_mut(256)) {
        e.process(cl, cr);
    }
    (l, r)
}

fn render02(e: &mut Engine02, n: usize) -> Vec<f32> {
    let mut l = vec![0f32; n];
    let mut r = vec![0f32; n];
    for (cl, cr) in l.chunks_mut(256).zip(r.chunks_mut(256)) {
        e.process(cl, cr);
    }
    l
}

/// Les reglages de depart de ces mesures : les defauts, et la forme de la
/// v0.3 (0,5) sur chaque couche. Un repliement, un clic, une bande laterale
/// se jugent sur un son riche, pas sur la sinus d'une couche neuve.
pub(crate) fn rich() -> [f64; N_PARAMS] {
    let mut v = defaults();
    for l in 0..LAYERS {
        v[layer_param(l, g::SHAPE)] = 0.5;
    }
    v
}

/// Un moteur a ces reglages, retouches.
fn engine(f: impl FnOnce(&mut [f64; N_PARAMS])) -> Engine {
    let mut vals = rich();
    f(&mut vals);
    let mut e = Engine::new(SR);
    e.init_params(&vals);
    e
}

fn ev(i: usize, k: usize) -> f64 {
    enum_value(i, k).unwrap()
}

fn sine_sample(f: f64, secs: f64) -> Arc<Sample> {
    let data: Vec<f32> = (0..(secs * SR) as usize)
        .map(|i| ((i as f64 * f / SR * std::f64::consts::TAU).sin() * 0.8) as f32)
        .collect();
    Arc::new(Sample::new(data, 1, SR))
}

/// L'energie (spectre d'une fenetre de Hann) sur les harmoniques de `f0` et
/// hors d'elles : ce qui n'est pas une harmonique est du repli.
fn harmonic_split(x: &[f32], f0: f64) -> (f64, f64) {
    let n = 16384;
    let x = &x[x.len() - n..];
    let mut re: Vec<f64> = x
        .iter()
        .enumerate()
        .map(|(i, &v)| {
            let w = (std::f64::consts::PI * i as f64 / n as f64).sin().powi(2);
            v as f64 * w
        })
        .collect();
    let mut im = vec![0.0; n];
    fft(&mut re, &mut im, false);
    let (mut h, mut a) = (0.0, 0.0);
    let bin_hz = SR / n as f64;
    for k in 1..n / 2 {
        let f = k as f64 * bin_hz;
        let e = re[k] * re[k] + im[k] * im[k];
        let nearest = (f / f0).round().max(1.0) * f0;
        if (f - nearest).abs() <= 4.0 * bin_hz {
            h += e;
        } else {
            a += e;
        }
    }
    (h, a)
}

/// La part d'aigu d'un son : l'energie de sa difference sur la sienne.
fn brightness(x: &[f32]) -> f64 {
    let d: Vec<f32> = x.windows(2).map(|w| w[1] - w[0]).collect();
    rms(&d) / rms(x).max(1e-12)
}

// ---------------------------------------------------------------------------
// Ce que la v0.2 savait faire, toujours vrai.

#[test]
fn every_mode_sounds_then_falls_silent() {
    for mode in Mode::ALL {
        let mut e = engine(|v| v[p::MODE] = (mode as usize as f64 + 0.5) / 4.0);
        assert_eq!(Mode::of(e.param(p::MODE)), mode);
        e.set_sample(0, Some(sine_sample(220.0, 1.0)));
        e.note_on(60, 0.9);
        let (l, r) = render(&mut e, 9600);
        assert!(
            rms(&l) > 0.01 && rms(&r) > 0.01,
            "{mode:?} {} {}",
            rms(&l),
            rms(&r)
        );
        assert!(l.iter().chain(&r).all(|x| x.is_finite() && x.abs() < 4.0));
        e.note_off(60);
        let _ = render(&mut e, 48000 * 3);
        assert_eq!(e.active_voices(), 0, "{mode:?}");
        let (l, _) = render(&mut e, 512);
        assert_eq!(rms(&l), 0.0);
        assert!(!e.is_sounding(), "{mode:?}");
    }
}

#[test]
fn the_filter_darkens_and_unison_spreads() {
    let tone = |cut: f64| {
        let mut e = engine(|v| {
            v[p::SHAPE] = 0.67;
            v[p::CUTOFF] = cut;
            v[p::ENV] = 0.0;
            v[p::ATTACK] = 0.0;
        });
        e.note_on(60, 1.0);
        let (l, _) = render(&mut e, 4800);
        brightness(&l[2400..]) * rms(&l[2400..])
    };
    assert!(tone(1.0) > 3.0 * tone(0.3), "{} {}", tone(1.0), tone(0.3));
    let mut e = engine(|v| {
        v[p::VOICES] = 1.0;
        v[p::DETUNE] = 0.6;
    });
    e.note_on(57, 1.0);
    let (l, r) = render(&mut e, 4800);
    let diff: f64 = l.iter().zip(&r).map(|(a, b)| ((a - b) as f64).abs()).sum();
    assert!(diff > 1.0, "{diff}");
}

#[test]
fn three_layers_add_up_and_b_c_wait_to_be_switched_on() {
    let tone = |f: &dyn Fn(&mut [f64; N_PARAMS]), smp: Option<(usize, Arc<Sample>)>| {
        let mut e = engine(|v| {
            v[p::ATTACK] = 0.0;
            f(v);
        });
        if let Some((l, s)) = smp {
            e.set_sample(l, Some(s));
        }
        e.note_on(60, 1.0);
        let (l, _) = render(&mut e, 4800);
        rms(&l[2400..])
    };
    let a = tone(&|_| {}, None);
    // B eteinte par defaut : rien ne change ; allumee (une quinte) : plus.
    assert_eq!(tone(&|v| v[layer_param(1, g::PITCH)] = 0.65, None), a);
    let ab = tone(
        &|v| {
            v[p::B_ON] = 1.0;
            v[layer_param(1, g::PITCH)] = 0.5 + 7.0 / 48.0;
        },
        None,
    );
    assert!(ab > a * 1.08, "{ab} {a}");
    // A muette, C seule en sample avec son propre son.
    let c_only = |v: &mut [f64; N_PARAMS]| {
        v[p::A_LEVEL] = 0.0;
        v[p::C_ON] = 1.0;
        v[layer_param(2, g::MODE)] = 0.6;
    };
    let c = tone(&c_only, Some((2, sine_sample(220.0, 1.0))));
    assert!(c > 0.01, "{c}");
    // Le son de C n'est pas celui de A.
    assert_eq!(tone(&c_only, Some((0, sine_sample(220.0, 1.0)))), 0.0);
}

#[test]
fn a_one_shot_layer_ends_with_a_short_fade_and_frees_the_voice() {
    let mut e = engine(|v| {
        v[p::MODE] = 0.6;
        v[p::LENGTH] = 0.05;
        v[p::ATTACK] = 0.0;
        v[p::RELEASE] = 0.0;
    });
    e.set_sample(0, Some(sine_sample(220.0, 1.0)));
    e.note_on(60, 1.0);
    let (l, _) = render(&mut e, 48000);
    assert!(rms(&l[..2000]) > 0.01);
    assert_eq!(
        e.active_voices(),
        0,
        "la note tenue, le son fini : la voix est rendue"
    );
    assert!(max_step(&l) < 0.2, "{}", max_step(&l));
}

#[test]
fn sixteen_voices_then_a_steal() {
    let mut e = Engine::new(44100.0);
    for k in 0..20u8 {
        e.note_on(40 + k, 0.5);
    }
    assert_eq!(e.active_voices(), MAX_VOICES);
    // Les quatre voix volees s'eteignent en traine.
    assert_eq!(e.tails(), 4);
    let _ = render(&mut e, 441);
    assert_eq!(e.tails(), 0);
    assert_eq!(param_text(p::MODE, 0.3), "WAVETABLE");
    assert_eq!(param_text(p::PITCH, 0.5), "+0 st");
    assert_eq!(unison_of(1.0), MAX_UNISON);
    assert!((cutoff_hz(1.0) - 20000.0).abs() < 1.0);
    let t = Wavetable::builtin();
    assert_eq!(t.frames.len(), WT_FRAMES);
    assert!(t.at(0.25, 0.0) > 0.99);
}

// ---------------------------------------------------------------------------
// La v0.2 comme oracle.

/// Une phrase de notes separees, aux reglages par defaut de la v0.2 (ceux de
/// la v0.3) : memes hauteurs, meme niveau a 0,1 dB pres,
/// fenetre par fenetre, et le meme son echantillon par echantillon. Seule
/// correction voulue qui s'entende ici : la saturation neutre a zero. Les
/// phases partent de zero des deux cotes (le hasard des phases change le
/// niveau d'un relachement rapide d'une fenetre a l'autre).
#[test]
fn a_v02_patch_sounds_like_v02() {
    let mut new = engine(|v| v[p::PHASE] = ev(p::PHASE, 1));
    let mut old = Engine02::new(SR);
    old.clean_drive = true;
    old.phase0 = true;
    let notes = [48u8, 60, 67, 72, 55];
    let (mut a, mut b) = (Vec::new(), Vec::new());
    for (i, &k) in notes.iter().enumerate() {
        let vel = 0.5 + 0.1 * i as f32;
        new.note_on(k, vel);
        old.note_on(k, vel);
        a.extend(render(&mut new, 14400).0);
        b.extend(render02(&mut old, 14400));
        new.note_off(k);
        old.note_off(k);
        a.extend(render(&mut new, 19200).0);
        b.extend(render02(&mut old, 19200));
    }
    assert_eq!((new.active_voices(), old.active_voices()), (0, 0));
    let w = 4800;
    let mut compared = 0;
    for (x, y) in a.chunks(w).zip(b.chunks(w)) {
        let (rx, ry) = (rms(x), rms(y));
        if ry < 1e-3 {
            continue;
        }
        compared += 1;
        assert!(db(rx, ry).abs() < 0.1, "{rx} {ry} {}", db(rx, ry));
        let (cx, cy) = (crossings(x) as i64, crossings(y) as i64);
        assert!((cx - cy).abs() <= 1, "{cx} {cy}");
    }
    assert!(compared >= 20, "{compared}");
    let peak = b.iter().fold(0f32, |m, v| m.max(v.abs()));
    let worst = a
        .iter()
        .zip(&b)
        .map(|(x, y)| (x - y).abs())
        .fold(0f32, f32::max);
    assert!(worst < 0.01 * peak, "{worst} {peak}");
}

/// La v0.3 coute moins que la v0.2 a charge egale (16 voix, trois couches,
/// sept voix d'unisson) : plus de puissance, de sinus, de racine ni de
/// tangente par echantillon.
#[test]
fn the_cpu_cost_is_below_v02() {
    let heavy = |v: &mut [f64]| {
        v[p::VOICES] = 1.0;
        v[p::B_ON] = 1.0;
        v[layer_param(1, g::VOICES)] = 1.0;
        v[p::C_ON] = 1.0;
        v[layer_param(2, g::VOICES)] = 1.0;
        v[p::SUSTAIN] = 1.0;
    };
    let n = 9600;
    let time_new = || {
        let mut e = engine(|v| heavy(v));
        for k in 0..16 {
            e.note_on(40 + k, 0.8);
        }
        let t = std::time::Instant::now();
        let _ = render(&mut e, n);
        t.elapsed().as_secs_f64()
    };
    let time_old = || {
        let mut e = Engine02::new(SR);
        heavy(&mut e.params);
        for k in 0..16 {
            e.note_on(40 + k, 0.8);
        }
        let t = std::time::Instant::now();
        let _ = render02(&mut e, n);
        t.elapsed().as_secs_f64()
    };
    let best = |f: &dyn Fn() -> f64| (0..3).map(|_| f()).fold(f64::MAX, f64::min);
    let (tn, to) = (best(&time_new), best(&time_old));
    eprintln!("cout : v0.3 {tn:.4} s, v0.2 {to:.4} s");
    assert!(tn < 0.7 * to, "v0.3 {tn:.4} s, v0.2 {to:.4} s");
}

// ---------------------------------------------------------------------------
// Jouer : mono, legato, glide, priorite, voix.

#[test]
fn mono_legato_glides_without_a_new_attack() {
    let mut e = engine(|v| {
        v[p::POLY] = 0.0;
        v[p::SHAPE] = 0.0;
        v[p::GLIDE] = (0.1f64 / 2.0).sqrt();
    });
    e.note_on(48, 1.0);
    let _ = render(&mut e, 9600);
    let env0 = e.outputs().env;
    assert!((env0 - 0.7).abs() < 0.01, "{env0}");
    // La seconde touche avant de lacher la premiere : le glisse du sequenceur.
    e.note_on(60, 1.0);
    e.note_off(48);
    let mut envs = Vec::new();
    let mut out = Vec::new();
    for _ in 0..40 {
        let (l, _) = render(&mut e, 256);
        envs.push(e.outputs().env);
        out.extend(l);
    }
    assert_eq!(e.active_voices(), 1);
    assert_eq!(e.tails(), 0, "pas de traine : la voix continue");
    assert!(
        envs.iter().all(|&x| (x - 0.7).abs() < 0.01),
        "aucune attaque : {envs:?}"
    );
    // La hauteur glisse (un pole de 100 ms) : au milieu, entre les deux notes.
    let f_mid = hz(&out[2400..4800]);
    let f_end = {
        let (l, _) = render(&mut e, 24000);
        hz(&l[12000..])
    };
    assert!(f_mid > 140.0 && f_mid < 250.0, "{f_mid}");
    assert!((f_end - 261.6).abs() < 3.0, "{f_end}");
    assert!(max_step(&out) < 0.05, "{}", max_step(&out));
}

#[test]
fn a_mono_retrigger_restarts_from_zero_and_its_tail_dies_in_12_ms() {
    let mut e = engine(|v| {
        v[p::POLY] = 0.0;
        v[p::LEGATO] = 0.0;
        v[p::SHAPE] = 0.0;
        v[p::ATTACK] = 0.3;
    });
    e.note_on(60, 1.0);
    let (mut out, _) = render(&mut e, 24000);
    assert!(e.outputs().env > 0.6);
    e.note_on(64, 1.0);
    assert_eq!(e.tails(), 1);
    let (l, _) = render(&mut e, 64);
    out.extend(&l);
    assert!(
        e.outputs().env < 0.05,
        "la frappe repart de zero : {}",
        e.outputs().env
    );
    let (l, _) = render(&mut e, (0.012 * SR) as usize - 64);
    out.extend(&l);
    assert_eq!(e.tails(), 0, "la traine s'est tue en 12 ms");
    assert_eq!(e.active_voices(), 1);
    assert!(max_step(&out) < 0.03, "{}", max_step(&out));
}

#[test]
fn a_poly_steal_does_not_click() {
    let mut e = engine(|v| {
        v[p::POLY] = 1.0 / 15.0;
        v[p::SHAPE] = 0.0;
        v[p::CUTOFF] = 1.0;
        v[p::SUSTAIN] = 1.0;
    });
    e.note_on(60, 1.0);
    e.note_on(64, 1.0);
    let (steady, _) = render(&mut e, 9600);
    e.note_on(67, 1.0);
    assert_eq!(e.active_voices(), 2);
    let (l, _) = render(&mut e, 4800);
    let s = max_step(&steady);
    assert!(max_step(&l) < 1.5 * s, "{} {s}", max_step(&l));
    // La v0.2 claquait ici (la voix remise a zero).
    let mut old = Engine02::new(SR);
    old.clean_drive = true;
    old.params[p::SHAPE] = 0.0;
    old.params[p::CUTOFF] = 1.0;
    old.params[p::SUSTAIN] = 1.0;
    for k in 0..MAX_VOICES as u8 {
        old.note_on(40 + k, 1.0);
    }
    let _ = render02(&mut old, 9600);
    old.note_on(100, 1.0);
    let l = render02(&mut old, 4800);
    assert!(max_step(&l) > 3.0 * s, "{}", max_step(&l));
}

#[test]
fn a_repeated_key_reuses_its_voice() {
    let mut e = engine(|v| v[p::SHAPE] = 0.0);
    e.note_on(60, 1.0);
    let (a, _) = render(&mut e, 4800);
    e.note_on(60, 0.5);
    let (b, _) = render(&mut e, 4800);
    assert_eq!(e.active_voices(), 1);
    assert_eq!(e.tails(), 0);
    assert!(max_step(&b) < 1.5 * max_step(&a));
    e.note_off(60);
    let _ = render(&mut e, 48000);
    assert_eq!(e.active_voices(), 0);
}

#[test]
fn mono_priority_low_and_high() {
    for (prio, want) in [(0, 64.0), (1, 60.0), (2, 64.0)] {
        let mut e = engine(|v| {
            v[p::POLY] = 0.0;
            v[p::PRIORITY] = ev(p::PRIORITY, prio);
        });
        e.note_on(60, 1.0);
        e.note_on(64, 1.0);
        let _ = render(&mut e, 512);
        assert_eq!(e.pitch0(), want, "priorite {prio}");
    }
    // Basse : lacher la plus basse revient a celle qui reste.
    let mut e = engine(|v| {
        v[p::POLY] = 0.0;
        v[p::PRIORITY] = ev(p::PRIORITY, 1);
    });
    e.note_on(64, 1.0);
    e.note_on(60, 1.0);
    e.note_off(60);
    let _ = render(&mut e, 512);
    assert_eq!(e.pitch0(), 64.0);
    e.note_off(64);
    let _ = render(&mut e, 48000);
    assert_eq!(e.active_voices(), 0);
}

#[test]
fn glide_always_slides_between_separate_notes_and_legato_mode_does_not() {
    for (mode, slides) in [(0, false), (1, true)] {
        let mut e = engine(|v| {
            v[p::GLIDE] = 0.3;
            v[p::GLIDE_MODE] = ev(p::GLIDE_MODE, mode);
        });
        e.note_on(48, 1.0);
        let _ = render(&mut e, 2400);
        e.note_off(48);
        e.note_on(60, 1.0);
        let _ = render(&mut e, 256);
        // La nouvelle note part de celle d'avant (Always) ou de la sienne.
        let gliding = e.pitch_of(60).unwrap() < 59.5;
        assert_eq!(gliding, slides, "mode {mode}");
    }
}

#[test]
fn the_bend_follows_its_range() {
    let mut e = engine(|v| {
        v[p::SHAPE] = 0.0;
        v[p::BEND_RANGE] = 12.0 / 24.0;
    });
    e.note_on(57, 1.0);
    e.midi([0xE0, 0x7F, 0x7F]);
    let (l, _) = render(&mut e, 24000);
    let f = hz(&l[4800..]);
    assert!((f - 440.0).abs() < 4.0, "{f}");
}

#[test]
fn the_phase_resets_or_runs_random() {
    let twice = |phase: usize| {
        let mut e = engine(|v| {
            v[p::PHASE] = ev(p::PHASE, phase);
            v[p::SHAPE] = 0.67;
        });
        e.note_on(60, 1.0);
        let (a, _) = render(&mut e, 2000);
        e.note_off(60);
        let _ = render(&mut e, 48000);
        e.note_on(60, 1.0);
        let (b, _) = render(&mut e, 2000);
        a == b
    };
    assert!(twice(1), "Reset : la meme attaque a chaque fois");
    assert!(!twice(0), "Random : jamais deux fois la meme");
}

// ---------------------------------------------------------------------------
// Le bourdon, la porte, HOLD, la pedale.

/// Le bourdon Fixed (inchange) : Drone Note sans note jouee, les touches n'y
/// font rien, CC 123 et 120 ne l'arretent pas.
#[test]
fn the_fixed_drone_sounds_without_notes_and_ignores_the_keys() {
    let mut e = engine(|v| {
        v[p::TRIGGER] = ev(p::TRIGGER, 1);
        v[p::DRONE_PITCH] = ev(p::DRONE_PITCH, 0);
        v[p::SHAPE] = 0.0;
    });
    let (l, _) = render(&mut e, 24000);
    assert_eq!(e.active_voices(), 1);
    assert!(rms(&l[12000..]) > 0.05);
    assert!((hz(&l[12000..]) - 261.6).abs() < 3.0, "{}", hz(&l[12000..]));
    e.note_on(72, 1.0);
    let (l, _) = render(&mut e, 24000);
    assert!((hz(&l[4800..]) - 261.6).abs() < 3.0, "{}", hz(&l[4800..]));
    e.note_off(72);
    assert!(e.latched().is_empty());
    assert_eq!(e.active_voices(), 1);
    // CC 123 et 120 ne tuent pas le bourdon Fixed.
    e.midi([0xB0, 123, 0]);
    e.midi([0xB0, 120, 0]);
    let (l, _) = render(&mut e, 4800);
    assert!(rms(&l) > 0.05);
    assert_eq!(e.active_voices(), 1);
    assert!(e.is_sounding());
    // Drone Note le deplace.
    e.set_param(p::DRONE_NOTE, 69.0 / 127.0);
    let (l, _) = render(&mut e, 24000);
    assert!((hz(&l[4800..]) - 440.0).abs() < 4.0, "{}", hz(&l[4800..]));
    // Quitter le bourdon le relache.
    e.set_param(p::TRIGGER, ev(p::TRIGGER, 0));
    let _ = render(&mut e, 48000);
    assert_eq!(e.active_voices(), 0);
}

/// Le bourdon Keys, en sinus : les reglages du jeu.
fn keys(v: &mut [f64; N_PARAMS]) {
    v[p::TRIGGER] = ev(p::TRIGGER, 1);
    v[p::DRONE_PITCH] = ev(p::DRONE_PITCH, 1);
    v[p::SHAPE] = 0.0;
}

/// Des touches enfoncees ensemble, puis lachees.
fn chord(e: &mut Engine, ks: &[u8]) {
    for &k in ks {
        e.note_on(k, 1.0);
    }
    for &k in ks {
        e.note_off(k);
    }
}

/// Le silence tant qu'aucune note n'est jouee : a l'entree dans le mode, a
/// l'activation, depuis Fixed, et apres un etat relu.
#[test]
fn the_keys_drone_is_silent_until_a_note_is_played() {
    let mut e = engine(keys);
    let (l, r) = render(&mut e, 24000);
    assert_eq!(rms(&l) + rms(&r), 0.0);
    assert_eq!(e.active_voices(), 0);
    assert!(!e.is_sounding(), "sans note, le bourdon Keys dort");
    // HOLD sans note accrochee : rien.
    e.set_param(p::HOLD, 1.0);
    e.set_param(p::HOLD, 0.0);
    let (l, _) = render(&mut e, 4800);
    assert_eq!(rms(&l), 0.0);
    // Entrer dans le mode depuis les notes : la note jouee se relache, puis
    // le silence (Drone Note ne sonne pas).
    let mut e = engine(|v| {
        v[p::DRONE_PITCH] = ev(p::DRONE_PITCH, 1);
        v[p::SHAPE] = 0.0;
    });
    e.note_on(67, 1.0);
    let _ = render(&mut e, 4800);
    e.set_param(p::TRIGGER, ev(p::TRIGGER, 1));
    let _ = render(&mut e, 48000);
    assert_eq!(e.active_voices(), 0);
    let (l, _) = render(&mut e, 512);
    assert_eq!(rms(&l), 0.0);
    // Depuis Fixed : la note fixe se relache.
    let mut e = engine(|v| {
        keys(v);
        v[p::DRONE_PITCH] = ev(p::DRONE_PITCH, 0);
    });
    let _ = render(&mut e, 4800);
    assert_eq!(e.active_voices(), 1);
    e.set_param(p::DRONE_PITCH, ev(p::DRONE_PITCH, 1));
    let _ = render(&mut e, 48000);
    assert_eq!(e.active_voices(), 0);
    let _ = render(&mut e, 96000);
    assert!(!e.is_sounding());
    // Un etat relu (ou l'activation) oublie l'accord accroche.
    let mut e = engine(keys);
    chord(&mut e, &[60, 64]);
    let _ = render(&mut e, 4800);
    assert_eq!(e.active_voices(), 2);
    let mut vals = rich();
    keys(&mut vals);
    e.init_params(&vals);
    assert!(e.latched().is_empty());
    let _ = render(&mut e, 48000);
    assert_eq!(e.active_voices(), 0);
}

/// Une note s'accroche : elle sonne apres son note-off, au palier, sans
/// relachement ; sa velocite passe par Vel Amp comme aux notes.
#[test]
fn a_keys_note_latches_and_keeps_sounding_after_its_note_off() {
    let mut e = engine(keys);
    e.note_on(72, 1.0);
    let (l, _) = render(&mut e, 4800);
    assert!(rms(&l) > 0.05);
    e.note_off(72);
    let (l, _) = render(&mut e, 48000);
    assert_eq!(e.active_voices(), 1);
    assert_eq!(e.latched(), vec![72]);
    assert!((hz(&l[24000..]) - 523.3).abs() < 4.0, "{}", hz(&l[24000..]));
    assert!((e.outputs().env - 0.7).abs() < 0.01, "{}", e.outputs().env);
    assert!(rms(&l[40000..]) > 0.05);
    assert!(e.is_sounding());
    let level = |vel: f32| {
        let mut e = engine(keys);
        e.note_on(60, vel);
        e.note_off(60);
        let (l, _) = render(&mut e, 24000);
        rms(&l[12000..])
    };
    let r = level(0.5) / level(1.0);
    assert!((r - 0.5).abs() < 0.02, "{r}");
}

/// Un accord : une voix par note, qui tient ; une touche enfoncee pendant
/// que d'autres le sont (ou que la pedale les tient) s'ajoute ; Poly borne
/// l'accord, la plus ancienne part.
#[test]
fn a_keys_chord_latches_one_voice_per_note_and_grows_while_held() {
    let mut e = engine(keys);
    chord(&mut e, &[60, 64, 67]);
    let _ = render(&mut e, 24000);
    assert_eq!(e.active_voices(), 3);
    assert_eq!(e.latched(), vec![60, 64, 67]);
    assert!((e.outputs().env - 0.7).abs() < 0.01);
    // 64 tenue, 60 lachee : 67 s'ajoute.
    let mut e = engine(keys);
    e.note_on(60, 1.0);
    e.note_on(64, 1.0);
    let _ = render(&mut e, 4800);
    e.note_off(60);
    e.note_on(67, 1.0);
    let _ = render(&mut e, 4800);
    e.note_off(64);
    e.note_off(67);
    let _ = render(&mut e, 24000);
    assert_eq!(e.latched(), vec![60, 64, 67]);
    assert_eq!(e.active_voices(), 3);
    // La pedale tient les touches : la suivante s'ajoute ; levee, l'accord
    // reste, et la touche d'apres en ouvre un neuf.
    let mut e = engine(keys);
    e.midi([0xB0, 64, 127]);
    e.note_on(60, 1.0);
    e.note_off(60);
    e.note_on(64, 1.0);
    e.note_off(64);
    e.midi([0xB0, 64, 0]);
    assert_eq!(e.latched(), vec![60, 64]);
    e.note_on(69, 1.0);
    assert_eq!(e.latched(), vec![69]);
    // Poly 2 : trois notes, les deux dernieres restent.
    let mut e = engine(|v| {
        keys(v);
        v[p::POLY] = 1.0 / 15.0;
    });
    chord(&mut e, &[60, 64, 67]);
    assert_eq!(e.latched(), vec![64, 67]);
    let _ = render(&mut e, 48000);
    assert_eq!(e.active_voices(), 2);
    // Poly qui baisse sous l'accord : les plus anciennes se relachent.
    let mut e = engine(keys);
    chord(&mut e, &[60, 64, 67]);
    e.set_param(p::POLY, 0.0);
    assert_eq!(e.latched(), vec![67]);
    let _ = render(&mut e, 48000);
    assert_eq!(e.active_voices(), 1);
}

/// Un accord neuf apres le relachement remplace l'ancien : l'ancien se
/// relache par son enveloppe, rien ne claque (le seuil de
/// `a_mono_retrigger_restarts_from_zero_and_its_tail_dies_in_12_ms`).
#[test]
fn a_new_keys_chord_replaces_the_old_without_a_click() {
    let mut e = engine(|v| {
        keys(v);
        v[p::CUTOFF] = 1.0;
        v[p::ATTACK] = 0.2;
        v[p::RELEASE] = 0.3;
    });
    let (old, new) = ([36u8, 40, 43], [41u8, 45, 48]);
    chord(&mut e, &old);
    let (mut out, _) = render(&mut e, 24000);
    chord(&mut e, &new);
    // L'ancien tient le temps que le neuf se pose, puis se relache.
    let (l, _) = render(&mut e, 1440);
    out.extend(&l);
    assert_eq!(e.active_voices(), 6);
    let (l, _) = render(&mut e, 48000);
    out.extend(&l);
    assert_eq!(e.latched(), new.to_vec());
    assert_eq!(e.active_voices(), 3);
    assert_eq!(e.tails(), 0, "rien n'est coupe en traine");
    for k in new {
        assert_eq!(e.latched_voice(k).unwrap().3, k as f64, "pas de glide");
    }
    assert!(max_step(&out) < 0.03, "{}", max_step(&out));
    // Un accord neuf pendant que l'ancien se pose encore : l'ancien se
    // relache tout de suite.
    chord(&mut e, &old);
    chord(&mut e, &[38]);
    let (l, _) = render(&mut e, 48000);
    assert_eq!(e.latched(), vec![38]);
    assert_eq!(e.active_voices(), 1);
    assert!(max_step(&l) < 0.03, "{}", max_step(&l));
}

/// Une note des deux accords continue sans refrappe : jouee la premiere,
/// ou dans l'accord joue a la main (20 ms apres la premiere).
#[test]
fn a_note_common_to_both_keys_chords_does_not_retrigger() {
    let mut e = engine(|v| {
        keys(v);
        v[p::ATTACK] = 0.2;
    });
    chord(&mut e, &[60, 64, 67]);
    let _ = render(&mut e, 24000);
    let (slot, age, env, _) = e.latched_voice(64).unwrap();
    assert!((env - 0.7).abs() < 0.01);
    e.note_on(69, 1.0);
    let _ = render(&mut e, 480);
    e.note_on(72, 1.0);
    let _ = render(&mut e, 480);
    e.note_on(64, 1.0);
    let (s, a, env, _) = e.latched_voice(64).unwrap();
    assert_eq!((s, a), (slot, age), "la meme voix, sans refrappe");
    assert!((env - 0.7).abs() < 0.01, "{env}");
    for k in [69, 72, 64] {
        e.note_off(k);
    }
    let _ = render(&mut e, 24000);
    assert_eq!(e.latched(), vec![64, 69, 72]);
    assert_eq!(e.active_voices(), 3);
    let (s, a, env, _) = e.latched_voice(64).unwrap();
    assert_eq!((s, a), (slot, age));
    assert!((env - 0.7).abs() < 0.01, "{env}");
    // Jouee la premiere de l'accord neuf.
    e.note_on(64, 1.0);
    e.note_on(65, 1.0);
    let (s, a, _, _) = e.latched_voice(64).unwrap();
    assert_eq!((s, a), (slot, age));
    e.note_off(64);
    e.note_off(65);
    let _ = render(&mut e, 24000);
    assert_eq!(e.latched(), vec![64, 65]);
    assert_eq!(e.active_voices(), 2);
    assert_eq!(e.tails(), 0);
}

/// Glide : une note remplacee par une seule glisse, sans refrappe (un accord
/// neuf, ou une touche de plus en Poly 1) ; un accord ne glisse pas ; sans
/// Glide, la note neuve repart de zero.
#[test]
fn one_keys_note_replaced_by_one_glides_and_a_chord_does_not() {
    let glide = |v: &mut [f64; N_PARAMS]| {
        keys(v);
        v[p::GLIDE] = (0.1f64 / 2.0).sqrt();
    };
    let mut e = engine(glide);
    chord(&mut e, &[48]);
    let _ = render(&mut e, 9600);
    let (slot, age, _, _) = e.latched_voice(48).unwrap();
    chord(&mut e, &[60]);
    let _ = render(&mut e, 2400);
    let (s, a, env, pitch) = e.latched_voice(60).unwrap();
    assert_eq!((s, a), (slot, age), "la meme voix glisse");
    assert!(pitch > 49.0 && pitch < 59.0, "{pitch}");
    assert!((env - 0.7).abs() < 0.01, "{env}");
    assert_eq!((e.active_voices(), e.tails()), (1, 0));
    // Un pole de 100 ms : arrivee en un peu plus d'une seconde.
    let _ = render(&mut e, 48000);
    assert!((e.latched_voice(60).unwrap().3 - 60.0).abs() < 1e-3);
    // Un accord vers un accord : chaque note neuve part de sa hauteur.
    let mut e = engine(glide);
    chord(&mut e, &[48, 52]);
    let _ = render(&mut e, 9600);
    chord(&mut e, &[60, 64]);
    let _ = render(&mut e, 256);
    assert_eq!(e.latched_voice(60).unwrap().3, 60.0);
    assert_eq!(e.latched_voice(64).unwrap().3, 64.0);
    // Poly 1 : une touche de plus, tenue l'autre, glisse aussi.
    let mut e = engine(|v| {
        glide(v);
        v[p::POLY] = 0.0;
    });
    e.note_on(48, 1.0);
    let _ = render(&mut e, 9600);
    let (slot, age, _, _) = e.latched_voice(48).unwrap();
    e.note_on(60, 1.0);
    let _ = render(&mut e, 2400);
    let (s, a, _, pitch) = e.latched_voice(60).unwrap();
    assert_eq!((s, a), (slot, age));
    assert!(pitch > 49.0 && pitch < 59.0, "{pitch}");
    assert_eq!(e.latched(), vec![60]);
    // Sans Glide : une voix neuve a sa hauteur ; l'ancienne se relache.
    let mut e = engine(keys);
    chord(&mut e, &[48]);
    let _ = render(&mut e, 9600);
    let (_, age, _, _) = e.latched_voice(48).unwrap();
    chord(&mut e, &[60]);
    let _ = render(&mut e, 256);
    let (_, a, _, pitch) = e.latched_voice(60).unwrap();
    assert_ne!(a, age);
    assert_eq!(pitch, 60.0);
    let _ = render(&mut e, 48000);
    assert_eq!(e.active_voices(), 1);
}

/// La porte bat toutes les voix accrochees ensemble ; elle repart avec le
/// premier accord. HOLD refrappe l'accord.
#[test]
fn the_gate_pulses_every_latched_voice_together() {
    let mut e = engine(|v| {
        keys(v);
        v[p::GATE] = 1.0;
        v[p::ATTACK] = 0.0;
        v[p::RELEASE] = 0.05;
    });
    let (l, _) = render(&mut e, 4800);
    assert_eq!(rms(&l), 0.0, "pas de note, pas de son");
    chord(&mut e, &[60, 64, 67]);
    let _ = render(&mut e, 64);
    assert!(e.outputs().env >= 0.2, "{}", e.outputs().env);
    let (mut rises, mut prev) = (0, 1.0);
    let (mut open, mut shut) = (0, 0);
    for _ in 0..(48000 / 64) {
        let _ = render(&mut e, 64);
        let env = e.outputs().env;
        if prev < 0.2 && env >= 0.2 {
            rises += 1;
        }
        prev = env;
        // Toutes ensemble : trois voix ou aucune.
        match e.active_voices() {
            3 => open += 1,
            0 => shut += 1,
            n => panic!("{n} voix"),
        }
    }
    assert!((3..=5).contains(&rises), "{rises}");
    assert!(open > 100 && shut > 100, "{open} {shut}");
    assert_eq!(e.latched(), vec![60, 64, 67]);
    assert!(e.is_sounding());
    // HOLD refrappe l'accord (sans porte, au palier bas).
    let mut e = engine(|v| {
        keys(v);
        v[p::SUSTAIN] = 0.2;
    });
    chord(&mut e, &[60, 64]);
    let _ = render(&mut e, 24000);
    assert!(e.outputs().env < 0.25);
    let ages: Vec<u64> = [60, 64]
        .iter()
        .map(|&k| e.latched_voice(k).unwrap().1)
        .collect();
    e.set_param(p::HOLD, 1.0);
    let _ = render(&mut e, 64);
    assert!(e.outputs().env > 0.25, "{}", e.outputs().env);
    for (k, a) in [60, 64].into_iter().zip(ages) {
        assert_ne!(e.latched_voice(k).unwrap().1, a);
    }
    assert_eq!(e.active_voices(), 2);
}

/// CC 123 et 120 vident l'accord accroche : le silence, jusqu'a la note
/// suivante.
#[test]
fn cc123_and_cc120_silence_the_keys_drone() {
    let mut e = engine(keys);
    chord(&mut e, &[60, 64]);
    let _ = render(&mut e, 4800);
    e.midi([0xB0, 123, 0]);
    assert!(e.latched().is_empty());
    let _ = render(&mut e, 48000);
    assert_eq!(e.active_voices(), 0);
    let (l, _) = render(&mut e, 512);
    assert_eq!(rms(&l), 0.0);
    let _ = render(&mut e, 96000);
    assert!(!e.is_sounding());
    chord(&mut e, &[67]);
    let _ = render(&mut e, 4800);
    assert_eq!(e.active_voices(), 1);
    e.midi([0xB0, 120, 0]);
    let (l, _) = render(&mut e, 480);
    assert!(e.latched().is_empty());
    assert_eq!(e.active_voices(), 0);
    assert_eq!(rms(&l[240..]), 0.0);
}

/// Passer en Fixed ou quitter le bourdon relache l'accord, sans claquer.
#[test]
fn leaving_keys_or_the_drone_releases_the_latched_chord() {
    let mut e = engine(|v| {
        keys(v);
        v[p::ATTACK] = 0.2;
    });
    chord(&mut e, &[72]);
    let (mut out, _) = render(&mut e, 9600);
    e.set_param(p::DRONE_PITCH, ev(p::DRONE_PITCH, 0));
    assert!(e.latched().is_empty());
    let (l, _) = render(&mut e, 48000);
    out.extend(&l);
    assert_eq!(e.active_voices(), 1, "seul le bourdon Fixed reste");
    assert_eq!(e.tails(), 0);
    assert!((hz(&l[24000..]) - 261.6).abs() < 3.0, "{}", hz(&l[24000..]));
    assert!(max_step(&out) < 0.03, "{}", max_step(&out));
    // Quitter le bourdon : tout se relache.
    e.set_param(p::DRONE_PITCH, ev(p::DRONE_PITCH, 1));
    chord(&mut e, &[60, 67]);
    let _ = render(&mut e, 4800);
    e.set_param(p::TRIGGER, ev(p::TRIGGER, 0));
    assert!(e.latched().is_empty());
    let _ = render(&mut e, 48000);
    assert_eq!(e.active_voices(), 0);
}

/// Le bourdon Fixed sous sa porte.
fn fixed_drone(v: &mut [f64; N_PARAMS]) {
    v[p::TRIGGER] = ev(p::TRIGGER, 1);
    v[p::DRONE_PITCH] = ev(p::DRONE_PITCH, 0);
}

#[test]
fn the_gate_locks_to_the_beat_with_a_transport() {
    let mut e = engine(|v| {
        fixed_drone(v);
        v[p::SHAPE] = 0.0;
        v[p::GATE] = 1.0;
        v[p::GATE_SYNC] = ev(p::GATE_SYNC, 7);
        v[p::ATTACK] = 0.0;
        v[p::RELEASE] = 0.05;
        v[p::SUSTAIN] = 1.0;
    });
    // 120 BPM : une noire = 24000 echantillons ; le transport part au
    // milieu d'un temps (3,5).
    let mut out = Vec::new();
    let blk = 256;
    for k in 0..300 {
        e.set_transport(Transport {
            tempo: 120.0,
            playing: true,
            beats: Some(3.5 + (k * blk) as f64 / 24000.0),
            bar_start: Some(0.0),
            tsig: (4, 4),
        });
        let (l, _) = render(&mut e, blk);
        out.extend(l);
    }
    // Les fronts montants : a chaque temps (12000, 36000, 60000...).
    let mut onsets = Vec::new();
    let mut quiet = 0;
    for (i, x) in out.iter().enumerate() {
        if x.abs() < 1e-4 {
            quiet += 1;
        } else {
            if quiet > 2400 {
                onsets.push(i);
            }
            quiet = 0;
        }
    }
    assert!(onsets.len() >= 3, "{onsets:?}");
    for (k, &o) in onsets.iter().enumerate() {
        let want = 12000 + 24000 * k;
        assert!(o.abs_diff(want) < 120, "{onsets:?}");
    }
    // Un hote dont la position tremble d'un rien autour des fronts : pas de
    // double frappe (l'horloge du moteur garde la main a quelques
    // echantillons pres). En doubles croches a 120 BPM, une periode fait
    // 6000 echantillons : des blocs de 250 tombent pile sur chaque front.
    let mut e = engine(|v| {
        fixed_drone(v);
        v[p::GATE] = 1.0;
        v[p::GATE_SYNC] = ev(p::GATE_SYNC, 3);
        v[p::ATTACK] = 0.0;
        v[p::RELEASE] = 0.05;
    });
    let mut rises = 0;
    let mut prev = 0.0;
    for k in 0..100 {
        // En retard d'un rien sur chaque front (les blocs pairs), en avance
        // sur les autres.
        let jitter = if k % 2 == 0 { -1e-6 } else { 1e-6 };
        e.set_transport(Transport {
            tempo: 120.0,
            playing: true,
            beats: Some((k * 250) as f64 / 24000.0 + jitter),
            bar_start: Some(0.0),
            tsig: (4, 4),
        });
        let _ = render(&mut e, 250);
        let env = e.outputs().env;
        if prev < 0.2 && env >= 0.2 {
            rises += 1;
        }
        prev = env;
    }
    // 25000 echantillons : les fronts a 0, 6000, 12000, 18000 et 24000.
    assert_eq!(rises, 5);
    // Libre a 4 Hz, sans transport : quatre attaques par seconde.
    let mut e = engine(|v| {
        fixed_drone(v);
        v[p::GATE] = 1.0;
        v[p::ATTACK] = 0.0;
        v[p::RELEASE] = 0.05;
    });
    let mut envs = Vec::new();
    for _ in 0..(48000 / 64) {
        let _ = render(&mut e, 64);
        envs.push(e.outputs().env);
    }
    let rises = envs
        .windows(2)
        .filter(|w| w[0] < 0.2 && w[1] >= 0.2)
        .count();
    assert!((3..=5).contains(&rises), "{rises}");
}

#[test]
fn hold_plays_the_drone_note_at_its_sample() {
    let mut e = engine(|v| {
        v[p::SHAPE] = 0.0;
        v[p::DRONE_NOTE] = 57.0 / 127.0;
    });
    let mut l = vec![0f32; 512];
    let mut r = vec![0f32; 512];
    e.process(&mut l[..100], &mut r[..100]);
    e.set_param(p::HOLD, 1.0);
    e.process(&mut l[100..], &mut r[100..]);
    assert_eq!(rms(&l[..100]), 0.0);
    assert!(rms(&l[100..]) > 0.0);
    let (l, _) = render(&mut e, 24000);
    assert!((hz(&l[4800..]) - 220.0).abs() < 3.0, "{}", hz(&l[4800..]));
    // Un note-off MIDI de la meme touche ne lache pas HOLD.
    e.note_off(57);
    let _ = render(&mut e, 4800);
    assert_eq!(e.active_voices(), 1);
    e.set_param(p::HOLD, 0.0);
    let _ = render(&mut e, 48000);
    assert_eq!(e.active_voices(), 0);
    // Au bourdon Fixed, HOLD refrappe l'enveloppe.
    let mut e = engine(|v| {
        fixed_drone(v);
        v[p::SUSTAIN] = 0.2;
    });
    let _ = render(&mut e, 24000);
    assert!(e.outputs().env < 0.25);
    e.set_param(p::HOLD, 1.0);
    let _ = render(&mut e, 64);
    assert!(e.outputs().env > 0.25, "{}", e.outputs().env);
}

#[test]
fn the_sustain_pedal_defers_note_offs() {
    let mut e = Engine::new(SR);
    e.note_on(60, 1.0);
    e.midi([0xB0, 64, 127]);
    e.note_off(60);
    let _ = render(&mut e, 24000);
    assert_eq!(e.active_voices(), 1);
    assert!((e.outputs().env - 0.7).abs() < 0.01);
    e.midi([0xB0, 64, 0]);
    let _ = render(&mut e, 48000);
    assert_eq!(e.active_voices(), 0);
}

#[test]
fn cc120_fades_everything_in_5_ms() {
    let mut e = engine(|v| {
        v[p::SHAPE] = 0.0;
        v[p::CUTOFF] = 1.0;
        v[p::RELEASE] = 1.0;
    });
    for k in [48, 55, 60, 64] {
        e.note_on(k, 1.0);
    }
    let (steady, _) = render(&mut e, 4800);
    e.midi([0xB0, 120, 0]);
    let (l, _) = render(&mut e, 480);
    assert_eq!(e.active_voices(), 0);
    assert!(max_step(&l) <= max_step(&steady) * 1.2);
    assert!(rms(&l[240..]) == 0.0, "{}", rms(&l[240..]));
}

// ---------------------------------------------------------------------------
// Rien ne claque, rien ne crisse.

#[test]
fn jumps_of_level_and_cutoff_are_smoothed() {
    let mut e = engine(|v| {
        v[p::SHAPE] = 0.0;
        v[p::LEVEL] = 0.1;
        v[p::SUSTAIN] = 1.0;
    });
    e.note_on(60, 1.0);
    let (steady, _) = render(&mut e, 9600);
    e.set_param(p::LEVEL, 1.0);
    let (l, _) = render(&mut e, 4800);
    // Le niveau decuple en ~5 ms : le plus grand pas reste celui d'un sinus
    // (dix fois plus fort).
    let s = max_step(&steady);
    assert!(max_step(&l) < 11.0 * s, "{} {s}", max_step(&l));
    let early = rms(&l[..48]);
    let late = rms(&l[2400..]);
    assert!(early < 0.5 * late, "{early} {late}");
    // La coupure qui tombe de 7 kHz a 80 Hz glisse elle aussi.
    let loud = max_step(&l[2400..]);
    e.set_param(p::CUTOFF, 0.2);
    let (l, _) = render(&mut e, 4800);
    assert!(max_step(&l) <= loud * 1.05, "{} {loud}", max_step(&l));
}

#[test]
fn switching_modes_and_filters_does_not_click() {
    let switches: [(usize, f64); 8] = [
        (p::FILTER_TYPE, ev(p::FILTER_TYPE, 3)),
        (p::FILTER_TYPE, ev(p::FILTER_TYPE, 1)),
        (p::MODE, 0.375),
        (p::ANTI_ALIAS, ev(p::ANTI_ALIAS, 2)),
        (p::VOICES, 1.0),
        (p::B_ON, 1.0),
        (p::POLY, 0.0),
        (p::TRIGGER, ev(p::TRIGGER, 1)),
    ];
    for (i, v) in switches {
        let mut e = engine(|v| {
            v[p::SHAPE] = 0.0;
            v[p::CUTOFF] = 0.7;
            v[p::SUSTAIN] = 1.0;
            v[p::RELEASE] = 0.3;
            // Le bourdon Fixed : celui qui part a la bascule.
            v[p::DRONE_PITCH] = ev(p::DRONE_PITCH, 0);
        });
        e.note_on(60, 1.0);
        let (steady, _) = render(&mut e, 9600);
        e.set_param(i, v);
        let (l, _) = render(&mut e, 9600);
        let (after, _) = render(&mut e, 4800);
        // Le pas de la bascule ne depasse pas celui du son d'avant ou d'apres.
        let a = max_step(&l);
        let b = max_step(&steady).max(max_step(&after));
        assert!(a < 1.5 * b + 0.002, "reglage {i} : {a} contre {b}");
        assert!(l.iter().all(|x| x.is_finite()));
    }
}

// ---------------------------------------------------------------------------
// Le son : enveloppe, filtre, couches.

#[test]
fn env_out_is_the_loudest_voice_not_the_sum() {
    let mut e = Engine::new(SR);
    for k in [60, 64, 67] {
        e.note_on(k, 1.0);
    }
    let _ = render(&mut e, 24000);
    let o = e.outputs();
    assert!((o.env - 0.7).abs() < 0.01, "{o:?}");
    assert!((o.voices - 3.0 / 16.0).abs() < 1e-9);
    assert!(o.peak > 0.0);
    // Apres le silence, la crete retombe de 20 dB en 300 ms.
    for k in [60, 64, 67] {
        e.note_off(k);
    }
    let _ = render(&mut e, 48000);
    assert_eq!(e.outputs().voices, 0.0);
    assert!(e.outputs().env == 0.0);
    let p0 = e.outputs().peak;
    let _ = render(&mut e, (0.3 * SR) as usize);
    let p1 = e.outputs().peak;
    if p0 > 1e-6 {
        assert!((db(p1, p0) + 20.0).abs() < 0.5, "{p0} {p1}");
    }
}

#[test]
fn amp_delay_hold_and_sync_follow_their_laws() {
    // Retard de 0,5 s (2 v^2), puis l'attaque.
    let mut e = engine(|v| v[p::AMP_DELAY] = 0.5);
    e.note_on(60, 1.0);
    let _ = render(&mut e, 23000);
    assert_eq!(e.outputs().env, 0.0);
    let _ = render(&mut e, 2000);
    assert!(e.outputs().env > 0.5);
    // Cale au tempo : 1/4 et 4 pas d'attaque (v = 4/16) a 120 BPM : 2 s.
    let att = |tempo: f64| {
        let mut e = engine(|v| {
            v[p::AMP_SYNC] = ev(p::AMP_SYNC, 4);
            v[p::ATTACK] = 4.0 / 16.0;
        });
        e.set_transport(Transport {
            tempo,
            ..Transport::default()
        });
        e.note_on(60, 1.0);
        let _ = render(&mut e, 48000);
        e.outputs().env
    };
    assert!((att(120.0) - 0.5).abs() < 0.01, "{}", att(120.0));
    assert!((att(240.0) - 1.0).abs() < 0.31, "{}", att(240.0));
    assert_eq!(env_steps(0.0, 1), 1);
    assert_eq!(env_steps(0.0, 0), 0);
    assert_eq!(env_steps(1.0, 1), 16);
}

#[test]
fn the_filter_types_shape_the_spectrum() {
    let tone = |ft: usize| {
        let mut e = engine(|v| {
            v[p::SHAPE] = 0.67;
            v[p::FILTER_TYPE] = ev(p::FILTER_TYPE, ft);
            v[p::CUTOFF] = 0.5;
            v[p::ENV] = 0.0;
            v[p::RESO] = 0.0;
        });
        e.note_on(48, 1.0);
        let (l, _) = render(&mut e, 9600);
        let x = &l[4800..];
        (rms(x), brightness(x))
    };
    let (lp, lp24, bp, hp, notch, off) = (tone(0), tone(1), tone(2), tone(3), tone(4), tone(5));
    assert!(hp.1 > lp.1 * 3.0, "{hp:?} {lp:?}");
    assert!(lp24.1 < lp.1, "{lp24:?} {lp:?}");
    assert!(off.1 > lp.1, "{off:?} {lp:?}");
    assert!(bp.0 < off.0 && notch.0 < off.0);
}

#[test]
fn key_track_and_velocity_move_the_cutoff() {
    let tone = |kt: f64, vc: f64, key: u8, vel: f32| {
        let mut e = engine(|v| {
            v[p::SHAPE] = 0.67;
            v[p::CUTOFF] = 0.4;
            v[p::ENV] = 0.0;
            v[p::KEY_TRACK] = kt;
            v[p::VEL_CUTOFF] = vc;
            v[p::VEL_AMP] = 0.0;
        });
        e.note_on(key, vel);
        let (l, _) = render(&mut e, 9600);
        rms(&l[4800..])
    };
    // Le suivi de clavier ouvre le filtre aux notes hautes.
    assert!(tone(1.0, 0.5, 84, 1.0) > 1.5 * tone(0.0, 0.5, 84, 1.0));
    // La velocite ferme la coupure des notes douces.
    assert!(tone(0.0, 1.0, 60, 1.0) > 1.5 * tone(0.0, 1.0, 60, 0.25));
    assert_eq!(tone(0.0, 0.5, 60, 1.0), tone(0.0, 0.5, 60, 0.25));
}

#[test]
fn the_fm_index_follows_its_law() {
    // B lit un son constant (1) : sa sortie decale la phase de A de
    // FM^2 * 1.5 tours. A FM = 0,5 : 0,375 tour.
    let phase_shift = |fm: f64| {
        let mut e = engine(|v| {
            v[p::SHAPE] = 0.0;
            v[p::PHASE] = ev(p::PHASE, 1);
            v[p::CUTOFF] = 1.0;
            v[p::ENV] = 0.0;
            v[p::B_ON] = 1.0;
            v[layer_param(1, g::LEVEL)] = 0.0;
            v[layer_param(1, g::MODE)] = 0.6;
            v[layer_param(1, g::LOOP)] = 1.0;
            v[layer_x(0, x::FM)] = fm;
        });
        e.set_sample(1, Some(Arc::new(Sample::new(vec![1.0; 48000], 1, SR))));
        e.note_on(57, 1.0);
        let (l, _) = render(&mut e, 9600);
        let x = &l[4800..];
        // La premiere montee par zero, en fraction de periode.
        let i = x
            .windows(2)
            .position(|w| w[0] < 0.0 && w[1] >= 0.0)
            .unwrap();
        let frac = (x[i] as f64).abs() / ((x[i + 1] - x[i]) as f64).abs();
        ((4800 + i) as f64 + frac) * 220.0 / SR
    };
    let shift = (phase_shift(0.0) - phase_shift(0.5)).rem_euclid(1.0);
    assert!((shift - 0.375).abs() < 0.01, "{shift}");
    assert!((fm_turns(0, 0.5) - 0.375).abs() < 1e-12);
    assert!((fm_turns(2, 1.0) - 0.3).abs() < 1e-12);
}

#[test]
fn snap_holds_a_layer_on_its_scale() {
    let mut e = engine(|v| {
        v[p::SHAPE] = 0.0;
        v[p::SCALE] = ev(p::SCALE, 2);
        v[p::SCALE_ROOT] = ev(p::SCALE_ROOT, 0);
        v[layer_x(0, x::SNAP)] = 1.0;
        // + 1,4 demi-ton continu : 61,4 tombe sur re (62).
        v[layer_x(0, x::PITCH_MOD)] = 0.5 + 1.4 / 96.0;
    });
    e.note_on(60, 1.0);
    let (l, _) = render(&mut e, 24000);
    assert!((hz(&l[4800..]) - 293.7).abs() < 3.0, "{}", hz(&l[4800..]));
}

#[test]
fn fine_pan_and_follow() {
    // Fine +100 ct : un demi-ton.
    let mut e = engine(|v| {
        v[p::SHAPE] = 0.0;
        v[layer_x(0, x::FINE)] = 1.0;
    });
    e.note_on(57, 1.0);
    let (l, r) = render(&mut e, 24000);
    assert!((hz(&l[4800..]) - 233.1).abs() < 3.0, "{}", hz(&l[4800..]));
    assert!(
        (rms(&l) - rms(&r)).abs() < 1e-6,
        "au centre, l'unite des deux cotes"
    );
    // Tout a gauche : la droite se tait.
    let mut e = engine(|v| v[layer_x(0, x::PAN)] = 0.0);
    e.note_on(57, 1.0);
    let (l, r) = render(&mut e, 4800);
    assert!(rms(&l) > 0.01 && rms(&r) == 0.0);
    // Sans Follow : la note de Base, quelle que soit la touche.
    let mut e = engine(|v| {
        v[p::SHAPE] = 0.0;
        v[layer_x(0, x::FOLLOW)] = 0.0;
        v[layer_x(0, x::BASE)] = 69.0 / 127.0;
    });
    e.note_on(40, 1.0);
    let (l, _) = render(&mut e, 24000);
    assert!((hz(&l[4800..]) - 440.0).abs() < 4.0, "{}", hz(&l[4800..]));
}

#[test]
fn noise_has_its_color_and_the_click_marks_the_attack() {
    let noise = |col: f64| {
        let mut e = engine(|v| {
            v[layer_x(0, x::NOISE)] = 1.0;
            v[layer_x(0, x::COLOR)] = col;
            v[p::CUTOFF] = 1.0;
            v[p::ENV] = 0.0;
        });
        e.note_on(60, 1.0);
        let (l, _) = render(&mut e, 9600);
        brightness(&l[4800..])
    };
    let (dark, white, bright) = (noise(0.0), noise(0.5), noise(1.0));
    assert!(
        dark < 0.5 * white && white < bright,
        "{dark} {white} {bright}"
    );
    let attack = |click: f64| {
        let mut e = engine(|v| {
            v[p::CLICK] = click;
            v[p::A_LEVEL] = 0.0;
            v[p::CUTOFF] = 1.0;
        });
        e.note_on(60, 1.0);
        let (l, _) = render(&mut e, 960);
        (rms(&l[..240]), rms(&l[480..]))
    };
    assert_eq!(attack(0.0).0, 0.0);
    let (a, b) = attack(1.0);
    assert!(a > 0.01 && b == 0.0, "{a} {b}");
}

#[test]
fn auto_gain_tames_stacked_layers() {
    let level = |auto: f64| {
        let mut e = engine(|v| {
            v[p::AUTO_GAIN] = auto;
            v[p::B_ON] = 1.0;
            v[p::C_ON] = 1.0;
            v[layer_param(1, g::LEVEL)] = 1.0;
            v[layer_param(2, g::LEVEL)] = 1.0;
            v[layer_param(1, g::PITCH)] = 0.5 + 7.0 / 48.0;
            v[layer_param(2, g::PITCH)] = 0.5 + 12.0 / 48.0;
        });
        e.note_on(48, 1.0);
        let (l, _) = render(&mut e, 9600);
        rms(&l[4800..])
    };
    let r = level(1.0) / level(0.0);
    assert!((r - 1.0 / 3.0).abs() < 0.01, "{r}");
}

// ---------------------------------------------------------------------------
// L'anti-repliement.

#[test]
fn a_high_saw_aliases_less_with_mipmaps_and_oversampling() {
    // WAVE, l'image « scie » (3/7) a 5,9 kHz.
    let wave = |aa: usize| {
        let mut e = engine(|v| {
            v[p::MODE] = 0.375;
            v[p::POSITION] = 3.0 / 7.0;
            v[p::CUTOFF] = 1.0;
            v[p::ENV] = 0.0;
            v[p::PHASE] = ev(p::PHASE, 1);
            v[p::ANTI_ALIAS] = ev(p::ANTI_ALIAS, aa);
        });
        e.note_on(114, 1.0);
        let (l, _) = render(&mut e, 32768);
        harmonic_split(&l, 440.0 * ((114.0f64 - 69.0) / 12.0).exp2())
    };
    let (h_off, a_off) = wave(0);
    let (h_on, a_on) = wave(1);
    assert!(
        a_on / h_on < 0.01 * a_off / h_off,
        "{} {}",
        a_on / h_on,
        a_off / h_off
    );
    // OSC, la scie a 3,5 kHz : Off > On > High.
    let saw = |aa: usize| {
        let mut e = engine(|v| {
            v[p::SHAPE] = 2.0 / 3.0;
            v[p::CUTOFF] = 1.0;
            v[p::ENV] = 0.0;
            v[p::ANTI_ALIAS] = ev(p::ANTI_ALIAS, aa);
        });
        e.note_on(105, 1.0);
        let (l, _) = render(&mut e, 32768);
        let (h, a) = harmonic_split(&l, 440.0 * ((105.0f64 - 69.0) / 12.0).exp2());
        a / h
    };
    let (off, on, high) = (saw(0), saw(1), saw(2));
    assert!(on < 0.3 * off && high < 0.3 * on, "{off} {on} {high}");
}

#[test]
fn a_sample_pitched_up_aliases_less_with_its_levels() {
    // Une scie a 1 kHz, harmoniques jusqu'a 24 kHz, jouee deux octaves plus
    // haut.
    let data: Vec<f32> = (0..48000)
        .map(|i| {
            let ph = (i as f64 * 1000.0 / SR).fract();
            (1..24)
                .map(|n| (std::f64::consts::TAU * n as f64 * ph).sin() / n as f64)
                .sum::<f64>() as f32
                * 0.5
        })
        .collect();
    let smp = Arc::new(Sample::new(data, 1, SR));
    let play = |aa: usize| {
        let mut e = engine(|v| {
            v[p::MODE] = 0.6;
            v[p::LOOP] = 1.0;
            v[p::CUTOFF] = 1.0;
            v[p::ENV] = 0.0;
            v[p::ANTI_ALIAS] = ev(p::ANTI_ALIAS, aa);
        });
        e.set_sample(0, Some(smp.clone()));
        // +23 demi-tons : 3,78 kHz, dont les replis tombent entre les
        // harmoniques.
        e.note_on(83, 1.0);
        let (l, _) = render(&mut e, 32768);
        let (h, a) = harmonic_split(&l, 1000.0 * (23.0f64 / 12.0).exp2());
        a / h
    };
    let (raw, levels) = (play(0), play(1));
    assert!(levels < 0.1 * raw, "{levels} {raw}");
}

#[test]
fn a_loop_with_its_crossfade_has_no_seam_and_reverse_plays_backwards() {
    // Un sinus de 100 Hz, boucle de 0,2 (un zero) a 0,7325 de la plage (une
    // crete) : sans fondu, la couture saute d'une crete a zero.
    let smp = sine_sample(100.0, 1.0);
    let seam = |xf: f64| {
        let mut e = engine(|v| {
            v[p::MODE] = 0.6;
            v[p::LOOP] = 1.0;
            v[layer_x(0, x::LOOP_START)] = 0.2;
            v[layer_x(0, x::LOOP_END)] = 0.7325;
            v[layer_x(0, x::XFADE)] = xf;
            v[p::CUTOFF] = 1.0;
            v[p::ENV] = 0.0;
            v[p::SUSTAIN] = 1.0;
        });
        e.set_sample(0, Some(smp.clone()));
        e.note_on(60, 1.0);
        let (l, _) = render(&mut e, 96000);
        max_step(&l[4800..])
    };
    let (hard, soft) = (seam(0.0), seam(0.3));
    assert!(soft < 0.3 * hard, "{soft} {hard}");
    // A l'envers : une rampe qui monte se lit en descendant.
    let ramp: Vec<f32> = (0..48000).map(|i| i as f32 / 48000.0).collect();
    let mut e = engine(|v| {
        v[p::MODE] = 0.6;
        v[layer_x(0, x::REVERSE)] = 1.0;
        v[p::FILTER_TYPE] = ev(p::FILTER_TYPE, 5);
        v[p::ATTACK] = 0.0;
        v[p::SUSTAIN] = 1.0;
    });
    e.set_sample(0, Some(Arc::new(Sample::new(ramp, 1, SR))));
    e.note_on(60, 1.0);
    let (l, _) = render(&mut e, 4800);
    // Le son lu a l'envers part de la fin de la rampe (1, x Level 0,35).
    assert!(
        l[1000] > l[4000] && l[4000] > 0.3,
        "{} {}",
        l[1000],
        l[4000]
    );
}

#[test]
fn a_region_that_shrinks_under_the_read_fades_out() {
    let mut e = engine(|v| {
        v[p::MODE] = 0.6;
        v[p::CUTOFF] = 1.0;
        v[p::ENV] = 0.0;
        v[p::SUSTAIN] = 1.0;
    });
    e.set_sample(0, Some(sine_sample(220.0, 2.0)));
    e.note_on(60, 1.0);
    let (steady, _) = render(&mut e, 24000);
    // La lecture est a 0,5 s ; la plage tombe a 0,1 s (0,2 du son).
    e.set_param(p::LENGTH, 0.1);
    let (l, _) = render(&mut e, 4800);
    assert!(max_step(&l) <= max_step(&steady) * 1.05, "{}", max_step(&l));
    assert!(
        rms(&l[..48]) > 0.01,
        "elle s'eteint en fondu, pas d'un coup"
    );
    // (Le fondu de la plage dure 12 ms.)
    assert_eq!(rms(&l[600..]), 0.0);
    // Le son fini relache la voix (son relachement s'acheve en silence).
    let _ = render(&mut e, 24000);
    assert_eq!(e.active_voices(), 0);
}

// ---------------------------------------------------------------------------
// Les reglages, leurs noms, leurs cases.

#[test]
fn every_param_has_a_unique_name_a_default_and_a_text() {
    let mut names: Vec<&str> = PARAMS.iter().map(|x| x.0).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), N_PARAMS);
    for (i, (n, d)) in PARAMS.iter().enumerate() {
        assert!((0.0..=1.0).contains(d), "{n}");
        assert!(!param_text(i, *d).is_empty(), "{n}");
        // Une liste : le defaut au centre d'une case, chaque case relue.
        if let Some(b) = bins(i) {
            let names = enum_names(i).unwrap();
            assert_eq!(names.len(), b);
            for (k, name) in names.iter().enumerate() {
                let v = enum_value(i, k).unwrap();
                assert_eq!(enum_index(i, v), Some(k), "{n} {k}");
                assert_eq!(param_text(i, v), *name);
                assert_eq!(param_parse(i, name), Some(v));
            }
            if i >= p::TRIGGER {
                let k = enum_index(i, *d).unwrap();
                assert!((enum_value(i, k).unwrap() - d).abs() < 1e-12, "{n}");
            }
        }
        if is_toggle(i) {
            assert_eq!(enum_index(i, 0.49), Some(0));
            assert_eq!(enum_index(i, 0.5), Some(1));
        }
    }
    // Les rangs de la carte v0.3.
    assert_eq!(PARAMS[p::TRIGGER].0, "Trigger");
    assert_eq!(PARAMS[p::HOLD].0, "Hold");
    assert_eq!(PARAMS[p::ANTI_ALIAS].0, "Anti-Alias");
    assert_eq!(PARAMS[p::VEL_CUTOFF].0, "Vel Cutoff");
    assert_eq!(PARAMS[layer_x(0, x::FINE)].0, "A Fine");
    assert_eq!(PARAMS[layer_x(1, x::FINE)].0, "B Fine");
    assert_eq!(PARAMS[layer_x(2, x::XFADE)].0, "C X-Fade");
    assert_eq!(layer_x(2, x::XFADE), 124);
    assert_eq!(PARAMS[p::ENV_OUT].0, "Env Out");
    assert_eq!(PARAMS[p::VOICES_OUT].0, "Voices Out");
    assert_eq!(x_of(layer_x(1, x::PAN)), Some((1, x::PAN)));
    assert_eq!(x_of(p::LAYER_X - 1), None);
    assert_eq!(x_of(p::ENV_OUT), None);
    // Les lois et les defauts de la carte.
    assert_eq!(poly_of(PARAMS[p::POLY].1), 16);
    assert_eq!(bend_range_st(PARAMS[p::BEND_RANGE].1), 2.0);
    assert_eq!(note_of(PARAMS[p::DRONE_NOTE].1), 60);
    assert!((gate_hz(PARAMS[p::GATE_RATE].1) - 4.0).abs() < 1e-9);
    assert!((gate_duty(PARAMS[p::GATE_DUTY].1) - 0.5).abs() < 1e-12);
    assert_eq!(param_text(p::DRONE_NOTE, PARAMS[p::DRONE_NOTE].1), "C4");
    assert_eq!(param_text(p::POLY, 0.0), "Mono");
    assert_eq!(param_text(layer_x(0, x::PAN), 0.5), "C");
    assert_eq!(param_text(layer_x(0, x::PAN), 0.0), "L100");
    assert_eq!(param_text(p::FILTER_TYPE, 0.2), "LP24");
    assert_eq!(param_text(p::GLIDE, 0.0), "Off");
    assert_eq!(param_text(p::GLIDE, 0.5), "500 ms");
    // Ce qui s'enregistre, se tire au sort, se module.
    for i in 0..N_PARAMS {
        let out = (125..=127).contains(&i);
        assert_eq!(is_output(i), out);
        let ours = (128..=160).contains(&i);
        assert_eq!(modu::owns(i), ours);
        assert_eq!(
            is_saved(i),
            !out && !ours && i != p::HOLD && !is_mailbox(i),
            "{i}"
        );
    }
    assert!(is_gesture(p::HOLD) && !is_saved(p::HOLD));
    assert!(!is_user(layer_x(1, x::PITCH_MOD)) && is_saved(layer_x(1, x::PITCH_MOD)));
    assert!(is_user(p::CUTOFF) && is_modulable(p::CUTOFF));
    assert!(!is_modulable(p::PEAK_OUT) && !is_modulable(mailbox::PARAM));
    assert_eq!(
        link_target(layer_param(2, g::PITCH)),
        layer_x(2, x::PITCH_MOD)
    );
    assert_eq!(link_target(p::CUTOFF), p::CUTOFF);
    assert_eq!(steps(p::POLY), Some(16));
    assert_eq!(steps(layer_param(1, g::PITCH)), Some(49));
    assert_eq!(steps(p::CUTOFF), None);
    assert_eq!(AMP_ENV[0], p::AMP_DELAY);
    // Les reglages de la v0.2 disent ce qu'ils disaient.
    assert_eq!(layer_param(0, g::MODE), p::MODE);
    assert_eq!(layer_param(0, g::LEVEL), p::A_LEVEL);
    assert_eq!(gen_of(layer_param(1, g::SPRAY)), Some((1, g::SPRAY)));
    assert_eq!(param_text(layer_param(2, g::MODE), 0.6), "SAMPLE");
    assert_eq!(param_text(p::B_ON, 1.0), "On");
    for (l, &m) in mailbox::PARAMS.iter().enumerate() {
        assert_eq!(mailbox::layer_of(m), Some(l));
        assert!(PARAMS[m].0.starts_with("Sample"));
        assert!(gen_of(m).is_none());
    }
}
