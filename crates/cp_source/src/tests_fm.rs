//! LA FM DE CHAQUE COUCHE (23 decembre) : d'ou elle vient (une couche,
//! elle-meme, un bruit), comment elle agit (phase, lineaire, octaves, anneau,
//! amplitude). Aux defauts, la chaine d'avant : les oracles `v02` et `v03` la
//! jugent.

use std::sync::Arc;

use crate::wavetable::fft;
use crate::*;

const SR: f64 = 48000.0;

type Vals = [f64; N_PARAMS];

/// Trois couches sinus, phases a zero, sans filtre, ampli plein : A seule
/// s'entend.
fn engine(f: impl FnOnce(&mut Vals)) -> Engine {
    let mut v = defaults();
    v[p::FILTER_TYPE] = enum_value(p::FILTER_TYPE, 5).unwrap();
    v[p::PHASE] = enum_value(p::PHASE, 1).unwrap();
    v[p::ATTACK] = 0.0;
    v[p::SUSTAIN] = 1.0;
    f(&mut v);
    let mut e = Engine::new(SR);
    e.init_params(&v);
    e
}

fn render(e: &mut Engine, n: usize) -> Vec<f32> {
    let mut l = vec![0f32; n];
    let mut r = vec![0f32; n];
    for (cl, cr) in l.chunks_mut(256).zip(r.chunks_mut(256)) {
        e.process(cl, cr);
    }
    l
}

fn note(key: u8, n: usize, f: impl FnOnce(&mut Vals)) -> Vec<f32> {
    let mut e = engine(f);
    let smp: Vec<f32> = (0..96000)
        .map(|i| (i as f64 * 220.0 / SR * std::f64::consts::TAU).sin() as f32)
        .collect();
    let smp = Arc::new(Sample::new(smp, 1, SR));
    for l in 0..LAYERS {
        e.set_sample(l, Some(smp.clone()));
    }
    e.note_on(key, 1.0);
    render(&mut e, n)
}

/// La FM de la couche `l` : sa source (0 A, 1 B, 2 C, 3 bruit), sa sorte.
fn fm(v: &mut Vals, l: usize, from: usize, ty: FmType, amount: f64) {
    v[fm_from(l)] = enum_value(fm_from(l), from).unwrap();
    let k = FmType::ALL.iter().position(|t| *t == ty).unwrap();
    v[fm_type(l)] = enum_value(fm_type(l), k).unwrap();
    v[layer_x(l, x::FM)] = amount;
}

fn mode(v: &mut Vals, l: usize, m: Mode) {
    let k = Mode::ALL.iter().position(|x| *x == m).unwrap();
    v[layer_param(l, g::MODE)] = enum_value(layer_param(l, g::MODE), k).unwrap();
    v[layer_param(l, g::LOOP)] = 1.0;
    v[layer_x(l, x::BASE)] = 57.0 / 127.0;
    v[layer_param(l, g::POSITION)] = if m == Mode::Wavetable { 0.0 } else { 0.3 };
}

fn semis(st: f64) -> f64 {
    0.5 + st / 48.0
}

/// Le spectre d'energie des 16384 derniers echantillons.
fn spectrum(x: &[f32]) -> Vec<f64> {
    let n = 16384;
    let x = &x[x.len() - n..];
    let mut re: Vec<f64> = (0..n)
        .map(|i| x[i] as f64 * (std::f64::consts::PI * i as f64 / n as f64).sin().powi(2))
        .collect();
    let mut im = vec![0.0; n];
    fft(&mut re, &mut im, false);
    (0..n / 2).map(|k| re[k] * re[k] + im[k] * im[k]).collect()
}

/// La part de l'energie hors des multiples de `f0`.
fn beside(x: &[f32], f0: f64) -> f64 {
    let s = spectrum(x);
    let hz = SR / 16384.0;
    let (mut on, mut off) = (0.0, 0.0);
    for (k, e) in s.iter().enumerate().skip(1) {
        let f = k as f64 * hz;
        if (f - (f / f0).round() * f0).abs() <= 5.0 * hz {
            on += e;
        } else {
            off += e;
        }
    }
    off / (on + off)
}

fn far(a: &[f32], b: &[f32]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y).abs() as f64)
        .fold(0.0, f64::max)
}

/// LES LOIS, et leurs aides pour la vue : ce qu'elles valent aux deux bouts,
/// a mi-course, et sans FM (rien ne bouge).
#[test]
fn each_type_has_its_depth_law() {
    let want = [
        (FmType::Phase, false, 0.375, 1.5, "0.38 turns"),
        (FmType::Phase, true, 0.075, 0.3, "0.07 turns"),
        (FmType::Linear, false, 2.0, 8.0, "x2.0"),
        (FmType::Linear, true, 0.25, 1.0, "x0.2"),
        (FmType::Expo, false, 0.75, 3.0, "0.75 oct"),
        (FmType::Expo, true, 0.25, 1.0, "0.25 oct"),
        (FmType::Ring, false, 0.5, 1.0, "50 %"),
        (FmType::Am, true, 0.5, 1.0, "50 %"),
    ];
    for (ty, own, half, top, text) in want {
        assert_eq!(fm_depth(ty, own, 0.0), 0.0);
        assert!((fm_depth(ty, own, 0.5) - half).abs() < 1e-12, "{ty:?}");
        assert!((fm_depth(ty, own, 1.0) - top).abs() < 1e-12, "{ty:?}");
        assert_eq!(fm_depth_text(ty, own, 0.5), text);
        assert_eq!(fm_phase(ty, 0.0, 0.7), 0.0);
        assert_eq!(fm_rate(ty, 0.0, 0.7), 1.0);
        assert_eq!(fm_mix(ty, 0.0, 0.3, 0.7), 0.3);
    }
    // La chaine par defaut : ce que `fm_turns` disait.
    for (l, own) in [(0, false), (1, false), (2, true)] {
        for v in [0.0, 0.31, 0.77, 1.0] {
            assert_eq!(fm_turns(l, v), fm_depth(FmType::Phase, own, v));
        }
    }
    assert_eq!(fm_rate(FmType::Linear, 2.0, -1.0), -1.0);
    assert!((fm_rate(FmType::Expo, 2.0, -1.0) - 0.25).abs() < 1e-9);
    assert_eq!(fm_mix(FmType::Ring, 1.0, 0.5, -1.0), -0.5);
    // L'AM a fond : ouverte (1), fermee (-1), jamais plus qu'ouverte.
    assert_eq!(fm_mix(FmType::Am, 1.0, 0.5, -1.0), 0.0);
    assert_eq!(fm_mix(FmType::Am, 1.0, 0.5, 1.0), 0.5);
    assert_eq!(fm_mix(FmType::Am, 1.0, 0.5, 2.0), 0.5);
}

/// Chaque source et chaque sorte, sur chaque mode : le bouton a zero, le son
/// ne bouge pas d'un bit ; ouvert, il change (sauf la phase et la frequence
/// sur des grains, qui n'y font rien) et reste borne.
#[test]
fn every_source_and_type_acts_on_every_mode() {
    for m in Mode::ALL {
        let run = |from: usize, ty: FmType, amt: f64| {
            note(57, 9600, |v| {
                mode(v, 0, m);
                v[layer_param(1, g::PITCH)] = semis(7.0);
                fm(v, 0, from, ty, amt);
            })
        };
        let dry = run(1, FmType::Phase, 0.0);
        assert!(far(&dry, &vec![0.0; dry.len()]) > 0.05, "{m:?}");
        for from in 0..4 {
            for ty in FmType::ALL {
                let who = format!("{m:?} par {from} en {ty:?}");
                assert_eq!(run(from, ty, 0.0), dry, "{who}");
                let wet = run(from, ty, 0.8);
                let d = far(&wet, &dry);
                if m == Mode::Granular && ty.bends() && from != 3 {
                    assert_eq!(d, 0.0, "{who}");
                } else {
                    assert!(d > 0.02, "{who} : {d}");
                }
                assert!(wet.iter().all(|x| x.is_finite() && x.abs() < 1.5), "{who}");
            }
        }
    }
}

/// CE QU'ON DESSINE EST CE QU'ON ENTEND : un tour de A sous B (une octave
/// au-dessus, ou elle-meme), le dessin de `fm_draw` contre le moteur.
#[test]
fn the_drawn_wave_is_the_heard_one() {
    // 187,5 Hz : 256 echantillons par tour ; B a l'octave, 128.
    let key = 57.0 + 12.0 * (187.5f64 / 220.0).log2();
    let sine = |ph: f64| (std::f64::consts::TAU * ph).sin();
    for ty in [FmType::Phase, FmType::Linear, FmType::Expo] {
        for own in [false, true] {
            let mut e = engine(|v| {
                v[layer_x(0, x::FOLLOW)] = 0.0;
                v[layer_x(1, x::FOLLOW)] = 0.0;
                for l in 0..2 {
                    v[layer_x(l, x::BASE)] = 54.0 / 127.0;
                    v[layer_x(l, x::FINE)] = 0.5 + (key - 54.0) / 2.0;
                }
                v[layer_param(1, g::PITCH)] = semis(12.0);
                fm(v, 0, if own { 0 } else { 1 }, ty, 0.5);
            });
            e.note_on(60, 1.0);
            // Le moteur a eu le temps de recentrer sa moyenne.
            let heard = render(&mut e, 48000);
            let heard = &heard[48000 - 256..];
            let d = fm_depth(ty, own, 0.5);
            let src = |t: f64| sine(2.0 * t);
            let src: Option<&dyn Fn(f64) -> f64> = if own { None } else { Some(&src) };
            // Le meme tour, a l'instant et a la phase de depart pres : une FM
            // en frequence integre, elle garde l'ecart de phase du depart.
            let mut best = f64::MAX;
            for k in 0..64 {
                let wave = |ph: f64| sine(ph + k as f64 / 64.0);
                let mut drawn = [0.0; 256 * 24];
                fm_draw(ty, d, 24.0, &wave, src, &mut drawn);
                for at in 256 * 4..256 * 23 {
                    let mut far: f64 = 0.0;
                    for (h, x) in heard.iter().zip(&drawn[at..]) {
                        far = far.max((*h as f64 / 0.3465 - x).abs());
                        if far > best {
                            break;
                        }
                    }
                    best = best.min(far);
                }
            }
            eprintln!("{ty:?} own {own} : ecart {best:.3}");
            assert!(best < 0.08, "{ty:?} own {own} : {best}");
        }
    }
    // L'anneau et l'AM : le melange, a la composante continue pres.
    let mut out = [0.0; 64];
    fm_draw(FmType::Ring, 1.0, 1.0, &sine, Some(&|_| 0.5), &mut out);
    assert!((out[16] - 0.5).abs() < 1e-3, "{}", out[16]);
}

/// LA FM LINEAIRE GARDE LA HAUTEUR AU CENTRE, meme sous une source a
/// composante continue (une couche sur elle-meme, une source elle-meme
/// modulee) : rien hors des multiples de la note.
#[test]
fn linear_fm_keeps_the_pitch_centred() {
    for m in [Mode::Osc, Mode::Wavetable, Mode::Sample] {
        for amt in [0.4, 0.7, 1.0] {
            let by_b = note(57, 48000, |v| {
                mode(v, 0, m);
                fm(v, 0, 1, FmType::Linear, amt);
            });
            let own = note(57, 48000, |v| {
                mode(v, 0, m);
                fm(v, 0, 0, FmType::Linear, amt);
            });
            // B, modulee par elle-meme, a une composante continue.
            let skew = note(57, 48000, |v| {
                mode(v, 0, m);
                fm(v, 0, 1, FmType::Linear, amt);
                fm(v, 1, 1, FmType::Phase, 0.8);
            });
            for (who, x) in [("B", by_b), ("elle-meme", own), ("B tordue", skew)] {
                let b = beside(&x, 220.0);
                assert!(b < 1e-3, "{m:?} par {who} a {amt} : {b:e}");
            }
        }
    }
}

/// Une couche lue par une autre tourne, eteinte ou pas, quel que soit le
/// chemin : A par C, C par B ; personne d'autre.
#[test]
fn a_source_runs_when_someone_reads_it_and_only_then() {
    let runs = |f: &dyn Fn(&mut Vals)| -> [bool; LAYERS] {
        let mut e = engine(f);
        e.note_on(57, 1.0);
        let _ = render(&mut e, 32);
        let was: [f64; LAYERS] = std::array::from_fn(|l| e.phase_of(l));
        let _ = render(&mut e, 32);
        std::array::from_fn(|l| e.phase_of(l) != was[l])
    };
    let none = |v: &mut Vals| {
        v[p::A_ON] = 0.0;
        fm(v, 0, 2, FmType::Ring, 0.5);
        fm(v, 2, 1, FmType::Am, 0.5);
    };
    assert_eq!(runs(&none), [false; LAYERS]);
    let ac = |v: &mut Vals| fm(v, 0, 2, FmType::Ring, 0.5);
    assert_eq!(runs(&ac), [true, false, true]);
    let acb = |v: &mut Vals| {
        ac(v);
        fm(v, 2, 1, FmType::Am, 0.5);
    };
    assert_eq!(runs(&acb), [true, true, true]);
    // C seule allumee, lue par B, lue par A : elles tournent a l'envers.
    let cba = |v: &mut Vals| {
        v[p::A_ON] = 0.0;
        v[p::C_ON] = 1.0;
        fm(v, 2, 1, FmType::Phase, 0.5);
        fm(v, 1, 0, FmType::Phase, 0.5);
    };
    assert_eq!(runs(&cba), [true, true, true]);
    let noise = |v: &mut Vals| fm(v, 0, 3, FmType::Phase, 0.5);
    assert_eq!(runs(&noise), [true, false, false]);
}

/// L'anneau de deux couches a l'unisson n'a pas de composante continue : elle
/// ferait un pop a chaque note coupee.
#[test]
fn ring_and_am_leave_no_offset() {
    for ty in [FmType::Ring, FmType::Am] {
        for from in [0, 1] {
            let x = note(57, 24000, |v| fm(v, 0, from, ty, 1.0));
            let x = &x[12000..];
            let mean = x.iter().map(|&v| v as f64).sum::<f64>() / x.len() as f64;
            let top = far(x, &vec![0.0; x.len()]);
            assert!(top > 0.1, "{ty:?} par {from} : {top}");
            assert!(mean.abs() < 2e-3, "{ty:?} par {from} : {mean}");
        }
    }
}

/// LE REPLIEMENT RESTE TENU : une scie a 880 Hz sous une source a l'unisson,
/// anti-repliement simple et haut.
#[test]
fn fm_aliasing_stays_reasonable() {
    let run = |m: Mode, ty: FmType, amt: f64, aa: usize| {
        let x = note(81, 48000, |v| {
            mode(v, 0, m);
            v[p::SHAPE] = 2.0 / 3.0;
            v[p::POSITION] = 3.0 / 7.0;
            v[p::ANTI_ALIAS] = enum_value(p::ANTI_ALIAS, aa).unwrap();
            fm(v, 0, 1, ty, amt);
        });
        10.0 * beside(&x, 880.0).log10()
    };
    for (ty, amt) in [
        (FmType::Linear, 0.6),
        (FmType::Linear, 1.0),
        (FmType::Ring, 1.0),
        (FmType::Am, 1.0),
    ] {
        for m in [Mode::Osc, Mode::Wavetable] {
            let (off, on, high) = (run(m, ty, amt, 0), run(m, ty, amt, 1), run(m, ty, amt, 2));
            let who = format!("{m:?} {ty:?} {amt} : {off:.1} {on:.1} {high:.1} dB");
            assert!(on < -20.0 && high < -28.0, "{who}");
            assert!(ty == FmType::Ring || on < off - 10.0, "{who}");
        }
    }
}
