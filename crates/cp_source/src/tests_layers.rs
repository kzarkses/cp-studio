//! LES COUCHES (23 decembre) : chacune nait en sinus, s'allume et s'eteint,
//! A comme les autres, sans claquement ; eteinte, elle ne coute que si une
//! autre la lit par sa FM ; un son d'avant l'allumage de A reste le meme.

use crate::v03::{self, Engine03};
use crate::wavetable::fft;
use crate::*;

const SR: f64 = 48000.0;
/// Les tailles de bloc jugees : un defaut de lissage se montre aux petites.
const BLOCKS: [usize; 2] = [64, 512];

type Vals = [f64; N_PARAMS];

/// Trois couches sinus, sans filtre, ampli plein et instantane, phases a
/// zero : ce qui sort est la somme des oscillateurs.
fn bare(v: &mut Vals) {
    for l in 0..LAYERS {
        v[layer_param(l, g::SHAPE)] = 0.0;
        v[layer_param(l, g::LEVEL)] = 0.7;
    }
    v[p::FILTER_TYPE] = enum_value(p::FILTER_TYPE, 5).unwrap();
    v[p::PHASE] = enum_value(p::PHASE, 1).unwrap();
    v[p::ATTACK] = 0.0;
    v[p::SUSTAIN] = 1.0;
}

fn engine(f: impl FnOnce(&mut Vals)) -> Engine {
    let mut vals = defaults();
    bare(&mut vals);
    f(&mut vals);
    let mut e = Engine::new(SR);
    e.init_params(&vals);
    e
}

fn render(e: &mut Engine, n: usize, block: usize) -> Vec<f32> {
    let mut l = vec![0f32; n];
    let mut r = vec![0f32; n];
    for (cl, cr) in l.chunks_mut(block).zip(r.chunks_mut(block)) {
        e.process(cl, cr);
    }
    l
}

fn peak(x: &[f32]) -> f64 {
    x.iter().map(|v| v.abs() as f64).fold(0.0, f64::max)
}

fn max_step(x: &[f32]) -> f64 {
    x.windows(2)
        .map(|w| (w[1] - w[0]).abs() as f64)
        .fold(0.0, f64::max)
}

/// Le spectre d'energie d'une fenetre de Hann (2^k echantillons).
fn spectrum(x: &[f32]) -> Vec<f64> {
    let n = x.len();
    let mut re: Vec<f64> = x
        .iter()
        .enumerate()
        .map(|(i, &v)| v as f64 * (std::f64::consts::PI * i as f64 / n as f64).sin().powi(2))
        .collect();
    let mut im = vec![0.0; n];
    fft(&mut re, &mut im, false);
    (0..n / 2).map(|k| re[k] * re[k] + im[k] * im[k]).collect()
}

/// La part de l'energie au-dessus de 10 kHz (un claquement y va, un fondu
/// non).
fn air(x: &[f32]) -> f64 {
    let s = spectrum(x);
    let cut = (10_000.0 / SR * x.len() as f64) as usize;
    s[cut..].iter().sum::<f64>() / s.iter().sum::<f64>().max(1e-30)
}

/// Une note tenue, une seconde.
fn note(f: impl FnOnce(&mut Vals), block: usize) -> Vec<f32> {
    let mut e = engine(f);
    e.note_on(57, 1.0);
    render(&mut e, 48000, block)
}

#[test]
fn each_layer_has_its_switch_and_the_new_one_sits_at_the_end() {
    assert_eq!(p::A_ON, modu::END);
    for (l, n) in ["A On", "B On", "C On"].iter().enumerate() {
        let i = layer_on(l);
        assert_eq!(PARAMS[i].0, *n);
        assert!(is_toggle(i) && is_saved(i) && is_user(i) && !modu::is_dst(i));
        assert_eq!(param_text(i, 1.0), "On");
        assert_eq!(param_parse(i, "off"), Some(0.0));
    }
    let on: Vec<bool> = (0..LAYERS).map(|l| PARAMS[layer_on(l)].1 >= 0.5).collect();
    assert_eq!(on, [true, false, false]);
    // L'allumage de A ne se module pas.
    assert!(!is_modulable(p::A_ON));
}

/// CHAQUE COUCHE NAIT EN SINUS : aux defauts du plugin, une seule raie, que
/// ce soit A (le plugin neuf), B ou C seule, ou les trois ensemble.
#[test]
fn a_fresh_layer_is_a_sine() {
    for l in 0..LAYERS {
        assert_eq!(PARAMS[layer_param(l, g::MODE)].1, 0.0);
        assert_eq!(PARAMS[layer_param(l, g::SHAPE)].1, 0.0);
    }
    // La part de l'energie hors de la raie de la note (la, 220 Hz), au
    // palier.
    let beside = |on: [bool; LAYERS], shape: Option<f64>, block: usize| {
        let mut vals = defaults();
        for l in 0..LAYERS {
            vals[layer_on(l)] = f64::from(u8::from(on[l]));
            if let Some(s) = shape {
                vals[layer_param(l, g::SHAPE)] = s;
            }
        }
        let mut e = Engine::new(SR);
        e.init_params(&vals);
        e.note_on(57, 1.0);
        let out = render(&mut e, 96000, block);
        let s = spectrum(&out[96000 - 16384..]);
        let k = (220.0 / SR * 16384.0).round() as usize;
        // (Large de 32 cases : les lobes de la fenetre de Hann.)
        let line: f64 = s[k - 32..=k + 32].iter().sum();
        let all: f64 = s.iter().sum();
        assert!(all > 1.0);
        (all - line) / all
    };
    let (yes, no) = (true, false);
    for block in BLOCKS {
        for on in [[yes, no, no], [no, yes, no], [no, no, yes], [yes, yes, yes]] {
            let b = beside(on, None, block);
            assert!(b < 1e-9, "{on:?}, bloc {block} : {b:e}");
        }
        // Le defaut d'avant avait des harmoniques.
        assert!(beside([yes, no, no], Some(0.5), block) > 0.1);
    }
}

/// Un son d'avant l'allumage de A (il n'en dit rien : A allumee) reste celui
/// de la v0.3, couches, FM et bascules de B et C comprises. (Le fondu d'une
/// bascule est plus doux que le sien, trois poles pour deux : les 50 ms qui la
/// suivent ne se comparent pas ; et une couche dont plus rien ne se sert
/// arrete sa phase, un peu plus tard qu'avant : rallumee, elle ne se compare
/// que si une autre s'en servait.)
#[test]
fn a_sound_from_before_the_a_switch_is_unchanged() {
    type Setup = fn(&mut Vals);
    let setups: [(&str, Setup); 3] = [
        ("trois couches", |v| {
            v[p::B_ON] = 1.0;
            v[p::C_ON] = 1.0;
            v[layer_param(1, g::PITCH)] = 0.5 + 7.0 / 48.0;
        }),
        ("FM, B et C eteintes", |v| {
            v[layer_x(0, x::FM)] = 0.5;
            v[layer_x(1, x::FM)] = 0.4;
            v[layer_x(2, x::FM)] = 0.6;
        }),
        ("gain automatique", |v| {
            v[p::AUTO_GAIN] = 1.0;
            v[p::B_ON] = 1.0;
        }),
    ];
    for (name, setup) in setups {
        for block in BLOCKS {
            let mut vals = defaults();
            bare(&mut vals);
            for l in 0..LAYERS {
                vals[layer_param(l, g::SHAPE)] = 0.5;
            }
            setup(&mut vals);
            assert_eq!(vals[p::A_ON], 1.0);
            let mut a = Engine::new(SR);
            a.init_params(&vals);
            let mut b = Engine03::new(SR);
            b.init_params(vals[..v03::N_PARAMS].try_into().unwrap());
            a.note_on(57, 0.9);
            b.note_on(57, 0.9);
            let mut worst: f64 = 0.0;
            let mut top: f64 = 0.0;
            for (k, on) in [1.0, 0.0, 1.0].into_iter().enumerate() {
                if k == 2 && !name.starts_with("FM") {
                    break;
                }
                a.set_param(p::B_ON, on);
                b.set_param(p::B_ON, on);
                let la = render(&mut a, 9600, block);
                let (mut lb, mut rb) = (vec![0f32; 9600], vec![0f32; 9600]);
                for (cl, cr) in lb.chunks_mut(block).zip(rb.chunks_mut(block)) {
                    b.process(cl, cr);
                }
                for (x, y) in la.iter().zip(&lb).skip(2400) {
                    worst = worst.max((x - y).abs() as f64);
                }
                top = top.max(peak(&lb));
            }
            assert!(top > 0.1, "{name}");
            assert!(worst < 1e-5 * top, "{name}, bloc {block} : {worst:e}");
        }
    }
}

/// Tout eteint : le silence exact, sans erreur, les voix rendues au
/// relachement ; rallumee en pleine note, une couche s'entend.
#[test]
fn every_layer_off_is_silence_and_nothing_breaks() {
    for block in BLOCKS {
        let mut e = engine(|v| {
            v[p::A_ON] = 0.0;
            v[p::RELEASE] = 0.1;
            v[p::AUTO_GAIN] = 1.0;
            for l in 0..LAYERS {
                v[layer_x(l, x::FM)] = 0.7;
            }
        });
        e.note_on(57, 1.0);
        let l = render(&mut e, 9600, block);
        assert_eq!(peak(&l), 0.0);
        assert_eq!(e.active_voices(), 1);
        e.set_param(p::A_ON, 1.0);
        let l = render(&mut e, 9600, block);
        assert!(peak(&l) > 0.1 && l.iter().all(|x| x.is_finite()));
        e.set_param(p::A_ON, 0.0);
        let _ = render(&mut e, 9600, block);
        assert_eq!(peak(&render(&mut e, 4800, block)), 0.0);
        e.note_off(57);
        let _ = render(&mut e, 48000, block);
        assert_eq!(e.active_voices(), 0);
        assert!(!e.is_sounding());
    }
}

/// A eteinte, B allumee : B seule, au bit pres celle d'une A de niveau nul
/// (la seule facon de la taire en v0.3).
#[test]
fn a_off_leaves_b_alone() {
    let b = |v: &mut Vals| {
        v[p::B_ON] = 1.0;
        v[layer_param(1, g::PITCH)] = 0.5 + 12.0 / 48.0;
    };
    for block in BLOCKS {
        let off = note(
            |v| {
                b(v);
                v[p::A_ON] = 0.0;
            },
            block,
        );
        let mute = note(
            |v| {
                b(v);
                v[p::A_LEVEL] = 0.0;
            },
            block,
        );
        assert_eq!(off, mute);
        // Une octave au-dessus de la (220 Hz) : rien a 220.
        let s = spectrum(&off[16384..32768]);
        let at = |f: f64| {
            let k = (f / SR * 16384.0).round() as usize;
            s[k - 3..=k + 3].iter().sum::<f64>()
        };
        assert!(at(440.0) > 1e4 * at(220.0), "{} {}", at(440.0), at(220.0));
    }
}

/// LA FM SE PREND AVANT LE NIVEAU : une couche eteinte module encore celle
/// d'avant, exactement comme allumee a niveau nul. A n'est la source de
/// personne : eteinte, ni elle ni ce qui ne modulait qu'elle ne tourne.
#[test]
fn a_layer_that_is_off_still_modulates_the_one_before() {
    let same = |set: fn(&mut Vals), l: usize| {
        for block in BLOCKS {
            let off = note(set, block);
            let mute = note(
                |v| {
                    set(v);
                    v[layer_on(l)] = 1.0;
                    v[layer_param(l, g::LEVEL)] = 0.0;
                },
                block,
            );
            assert_eq!(off, mute, "couche {l}, bloc {block}");
        }
        note(set, 512)
    };
    let far = |a: &[f32], b: &[f32]| {
        let d: Vec<f32> = a.iter().zip(b).map(|(x, y)| x - y).collect();
        peak(&d) > 0.05
    };
    // B eteinte module A.
    let ba = same(|v| v[layer_x(0, x::FM)] = 0.5, 1);
    assert!(far(&ba, &note(|_| {}, 512)));
    // C eteinte module B, qui sonne seule (A eteinte).
    let only_b = |v: &mut Vals| {
        v[p::A_ON] = 0.0;
        v[p::B_ON] = 1.0;
    };
    let cb = same(
        |v| {
            v[p::A_ON] = 0.0;
            v[p::B_ON] = 1.0;
            v[layer_x(1, x::FM)] = 0.5;
        },
        2,
    );
    assert!(far(&cb, &note(only_b, 512)));
    // La chaine entiere, B et C eteintes : C module B, qui module A.
    let chain = same(
        |v| {
            v[layer_x(0, x::FM)] = 0.5;
            v[layer_x(1, x::FM)] = 0.6;
        },
        2,
    );
    assert!(far(&chain, &ba));

    // Ce qui tourne : une phase qui avance.
    let runs = |f: &dyn Fn(&mut Vals)| -> [bool; LAYERS] {
        let mut e = engine(f);
        e.note_on(57, 1.0);
        let _ = render(&mut e, 32, 32);
        let was: [f64; LAYERS] = std::array::from_fn(|l| e.phase_of(l));
        let _ = render(&mut e, 32, 32);
        std::array::from_fn(|l| e.phase_of(l) != was[l])
    };
    let fm = |v: &mut Vals| {
        for l in 0..LAYERS {
            v[layer_x(l, x::FM)] = 0.5;
        }
    };
    assert_eq!(runs(&|_| {}), [true, false, false]);
    assert_eq!(runs(&fm), [true, true, true]);
    let a_off = |v: &mut Vals| {
        fm(v);
        v[p::A_ON] = 0.0;
    };
    assert_eq!(runs(&a_off), [false; LAYERS]);
    let b_alone = |v: &mut Vals| {
        a_off(v);
        v[p::B_ON] = 1.0;
    };
    assert_eq!(runs(&b_alone), [false, true, true]);
}

/// Une bascule en pleine note est un fondu : pas de saut au-dela du pas du
/// son lui-meme, et rien au-dessus de 10 kHz (-80 dB : la sinus n'y a rien,
/// un claquement y serait), pour chaque couche, dans les deux sens, avec ou
/// sans FM, aux petits blocs comme aux grands.
#[test]
fn switching_a_layer_never_clicks() {
    for l in 0..LAYERS {
        for (fm, block) in BLOCKS.iter().flat_map(|&b| [(0.0, b), (0.3, b)]) {
            let mut e = engine(|v| {
                v[p::A_ON] = 0.0;
                v[layer_on(l)] = 1.0;
                v[layer_x(l, x::FM)] = fm;
            });
            e.note_on(57, 1.0);
            let step = max_step(&render(&mut e, 9600, block)[4800..]);
            for to in [0.0, 1.0, 0.0, 1.0] {
                // La bascule au milieu de la fenetre jugee.
                let mut w = render(&mut e, 4096, block);
                e.set_param(layer_on(l), to);
                w.extend(render(&mut e, 4096, block));
                let who = format!("couche {l} -> {to}, FM {fm}, bloc {block}");
                assert!(max_step(&w) <= 1.05 * step, "{who} : {}", max_step(&w));
                assert!(air(&w) < 1e-8, "{who} : {:e}", air(&w));
                assert_eq!(peak(&w[7000..]) > 0.0, to > 0.5, "{who}");
            }
        }
    }
}
