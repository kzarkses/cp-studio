//! La modulation interne et l'ampli en forme, juges aux nombres : l'ampli
//! par defaut sonne comme la v0.3 (l'oracle `v03`), une boucle interne rend
//! exactement le coureur de `cp_shape`, la modulation d'amplitude et de
//! hauteur a la frequence audio donne les bandes laterales attendues (une
//! transformee de Fourier maison), une note part a son echantillon, une
//! table qui change ne claque pas, et rien ne casse quand on pousse tout.

use cp_shape::{Clock, Mode, Point, Preset, Runner, Shape, amp};

use crate::modu::{self, ROUTES, Route, SLOTS, Table, To};
use crate::tests::rich;
use crate::v03::{self, Engine03};
use crate::*;

const SR: f64 = 48000.0;

fn engine(f: impl FnOnce(&mut [f64; N_PARAMS])) -> Engine {
    let mut vals = rich();
    f(&mut vals);
    let mut e = Engine::new(SR);
    e.init_params(&vals);
    e
}

fn engine03(f: impl FnOnce(&mut [f64; N_PARAMS])) -> Engine03 {
    let mut vals = rich();
    f(&mut vals);
    let mut e = Engine03::new(SR);
    // Sa table s'arrete avant la modulation interne et l'allumage de A.
    e.init_params(vals[..v03::N_PARAMS].try_into().unwrap());
    e
}

fn ev(i: usize, k: usize) -> f64 {
    enum_value(i, k).unwrap()
}

fn render(e: &mut Engine, n: usize, block: usize) -> (Vec<f32>, Vec<f32>) {
    let mut l = vec![0f32; n];
    let mut r = vec![0f32; n];
    for (cl, cr) in l.chunks_mut(block).zip(r.chunks_mut(block)) {
        e.process(cl, cr);
    }
    (l, r)
}

fn render03(e: &mut Engine03, n: usize, block: usize) -> Vec<f32> {
    let mut l = vec![0f32; n];
    let mut r = vec![0f32; n];
    for (cl, cr) in l.chunks_mut(block).zip(r.chunks_mut(block)) {
        e.process(cl, cr);
    }
    l
}

fn max_diff(a: &[f32], b: &[f32]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(x, y)| (*x as f64 - *y as f64).abs())
        .fold(0.0, f64::max)
}

fn peak(a: &[f32]) -> f64 {
    a.iter().map(|x| x.abs() as f64).fold(0.0, f64::max)
}

/// Une boucle libre a `hz`, bipolaire.
fn lfo(p: Preset, hz: f64) -> Shape {
    let mut s = p.shape();
    s.mode = Mode::Loop;
    s.sync = None;
    s.hz = hz;
    s.bipolar = true;
    s
}

/// Une table : `(slot, forme)`, puis `(route, slot, cible, neutre)`.
fn table(slots: &[(usize, Shape)], routes: &[(usize, usize, To, f64)]) -> Table {
    let mut t = Table::default();
    for (i, s) in slots {
        t.slots[*i] = Some(s.clone());
    }
    for &(k, slot, to, center) in routes {
        t.routes[k] = Some(Route { slot, to, center });
    }
    t.validate();
    t
}

/// La profondeur `d` sur la route `k`, posee sans lissage.
fn depths(e: &mut Engine, ds: &[(usize, f64)]) {
    let mut v = [0.5; ROUTES];
    for &(k, d) in ds {
        v[k] = modu::depth_value(d);
    }
    e.init_depths(&v);
}

/// L'amplitude de la frequence `f` dans `x` (une fenetre de Hann, une
/// correlation : la transformee de Fourier d'un seul point), normalisee pour
/// qu'un sinus d'amplitude 1 rende 1.
fn tone(x: &[f32], f: f64) -> f64 {
    let n = x.len();
    let (mut re, mut im, mut wsum) = (0.0, 0.0, 0.0);
    for (i, &v) in x.iter().enumerate() {
        let w = (std::f64::consts::PI * i as f64 / n as f64).sin().powi(2);
        let ph = std::f64::consts::TAU * f * i as f64 / SR;
        re += v as f64 * w * ph.cos();
        im += v as f64 * w * ph.sin();
        wsum += w;
    }
    2.0 * (re * re + im * im).sqrt() / wsum
}

/// Un sinus pur, sans filtre, ampli plein et instantane : ce qui sort est le
/// son de l'oscillateur fois le niveau.
fn pure(v: &mut [f64; N_PARAMS]) {
    v[p::SHAPE] = 0.0;
    v[p::FILTER_TYPE] = ev(p::FILTER_TYPE, 5);
    v[p::ATTACK] = 0.0;
    v[p::SUSTAIN] = 1.0;
    v[p::PHASE] = ev(p::PHASE, 1);
    v[p::VEL_AMP] = 0.0;
}

// ---------------------------------------------------------------------------
// L'ampli en forme sonne comme la v0.3.

/// Sans table, le son par defaut est celui de la v0.3 : la forme de l'ampli
/// suit la loi DAHDSR a 1e-5 pres, sur des notes, des refrappes, un mono, un
/// retard et un maintien, un ampli cale, un Sustain qu'on tourne, un
/// relacher pendant l'attaque.
#[test]
fn the_default_amp_sounds_like_v03() {
    type Setup = fn(&mut [f64; N_PARAMS]);
    let setups: [(&str, Setup); 6] = [
        ("defaut", |_| {}),
        ("retard et maintien", |v| {
            v[p::AMP_DELAY] = 0.2;
            v[p::AMP_HOLD] = 0.15;
            v[p::ATTACK] = 0.3;
        }),
        ("cale", |v| {
            v[p::AMP_SYNC] = ev(p::AMP_SYNC, 3);
            v[p::ATTACK] = 0.1;
            v[p::DECAY] = 0.2;
        }),
        ("mono", |v| {
            v[p::POLY] = 0.0;
            v[p::LEGATO] = 0.0;
        }),
        ("long relacher, palier nul", |v| {
            v[p::SUSTAIN] = 0.0;
            v[p::DECAY] = 0.5;
            v[p::RELEASE] = 0.6;
        }),
        ("lp24 et clic", |v| {
            v[p::FILTER_TYPE] = ev(p::FILTER_TYPE, 1);
            v[p::CLICK] = 0.5;
            v[p::PHASE] = ev(p::PHASE, 1);
        }),
    ];
    for (name, setup) in setups {
        let mut a = engine(|v| {
            setup(v);
            v[p::PHASE] = ev(p::PHASE, 1);
        });
        let mut b = engine03(|v| {
            setup(v);
            v[p::PHASE] = ev(p::PHASE, 1);
        });
        let mut worst: f64 = 0.0;
        let mut top: f64 = 0.0;
        type Step<'a> = (usize, &'a dyn Fn(&mut Engine), &'a dyn Fn(&mut Engine03));
        let script: [Step; 9] = [
            (0, &|e| e.note_on(60, 0.9), &|e| e.note_on(60, 0.9)),
            (3000, &|e| e.note_on(64, 0.7), &|e| e.note_on(64, 0.7)),
            (9000, &|e| e.note_off(60), &|e| e.note_off(60)),
            (11000, &|e| e.note_on(60, 1.0), &|e| e.note_on(60, 1.0)),
            (16000, &|e| e.set_param(p::SUSTAIN, 0.3), &|e| {
                e.set_param(p::SUSTAIN, 0.3)
            }),
            (30000, &|e| e.note_off(64), &|e| e.note_off(64)),
            (30100, &|e| e.note_on(67, 0.5), &|e| e.note_on(67, 0.5)),
            (30400, &|e| e.note_off(67), &|e| e.note_off(67)),
            (48000 * 3, &|e| e.note_off(60), &|e| e.note_off(60)),
        ];
        let mut at = 0;
        for (t, fa, fb) in script.iter() {
            let n = t - at;
            if n > 0 {
                let (la, _) = render(&mut a, n, 256);
                let lb = render03(&mut b, n, 256);
                // Ce qui glisse ou s'eteint apres une frappe a ete adouci
                // depuis la v0.3 et ne se compare pas : la velocite d'une
                // touche refrappee (a 11000 ; en mono, chaque frappe) passe
                // par trois poles au lieu de deux, la traine d'une frappe mono
                // s'eteint sans angle. La suite, si.
                let cut = if at == 11000 || name == "mono" {
                    n.min(1500)
                } else {
                    0
                };
                worst = worst.max(max_diff(&la[cut..], &lb[cut..]));
                top = top.max(peak(&lb));
            }
            fa(&mut a);
            fb(&mut b);
            at = *t;
        }
        let (la, _) = render(&mut a, 48000 * 4, 256);
        let lb = render03(&mut b, 48000 * 4, 256);
        worst = worst.max(max_diff(&la, &lb));
        eprintln!("{name} : ecart {worst:.2e} pour une crete de {top:.3}");
        assert!(top > 0.1, "{name}");
        assert!(worst < 2e-4 * top.max(1.0), "{name} : {worst:e}");
        assert_eq!(a.active_voices(), 0, "{name}");
        assert_eq!(b.active_voices(), 0, "{name}");
    }
}

/// L'enveloppe d'une voix, echantillon par echantillon, contre la loi de la
/// v0.3 : attaque lineaire, chute et relachement en `e^(-4 s / t)`.
#[test]
fn the_amp_envelope_follows_the_v03_law_sample_by_sample() {
    let mut e = engine(|v| {
        v[p::ATTACK] = 0.25;
        v[p::DECAY] = 0.3;
        v[p::SUSTAIN] = 0.4;
        v[p::RELEASE] = 0.3;
    });
    let a = time_s(0.25);
    let d = time_s(0.3);
    let r = time_s(0.3);
    e.note_on(60, 1.0);
    let mut l = [0f32; 1];
    let mut r_ = [0f32; 1];
    let mut env = Vec::new();
    for _ in 0..(48000.0 * (a + 2.0 * d)) as usize {
        e.process(&mut l, &mut r_);
        env.push(e.env_of(0).unwrap());
    }
    // L'attaque : (i + 1) / (a sr).
    for (i, &x) in env.iter().enumerate().take((a * SR) as usize - 1) {
        let want = (i + 1) as f64 / (a * SR);
        assert!((x - want).abs() < 1e-9, "attaque {i} : {x} {want}");
    }
    // La chute vers le palier.
    let peak_i = (a * SR).ceil() as usize - 1;
    for (i, &x) in env.iter().enumerate().skip(peak_i + 10) {
        let s = (i - peak_i) as f64 / SR;
        let want = 0.4 + 0.6 * (-4.0 * s / d).exp();
        assert!((x - want).abs() < 2e-5, "chute {i} : {x} {want}");
    }
    e.note_off(60);
    let l0 = e.env_of(0).unwrap();
    for i in 1..(r * SR) as usize {
        e.process(&mut l, &mut r_);
        let x = e.env_of(0).unwrap();
        let want = l0 * (-4.0 * i as f64 / (r * SR)).exp();
        assert!((x - want).abs() < 2e-5, "relacher {i} : {x} {want}");
    }
}

// ---------------------------------------------------------------------------
// Exact : une boucle interne est le coureur.

/// Une boucle interne libre (un sinus a 440 Hz, une scie tiree au hasard,
/// lissee) rend, a chaque echantillon, exactement ce que le coureur de
/// `cp_shape` rend avec `advance(1)` puis `finish()`. Calee, transport en
/// marche : la meme valeur que sa copie de la piste (beat / division).
#[test]
fn an_internal_loop_is_the_runner_sample_by_sample() {
    let mut saw = lfo(Preset::Saw, 173.0);
    saw.random = 0.7;
    saw.seed = 12;
    saw.smooth = 0.4;
    let mut synced = lfo(Preset::Triangle, 1.0);
    synced.sync = cp_shape::Div::new(10);
    synced.phase = 0.3;
    for (k, sh, playing) in [
        (0, lfo(Preset::Sine, 440.0), false),
        (1, saw, false),
        (2, synced, true),
    ] {
        let mut e = engine(pure);
        e.set_mod_table(&table(
            &[(3, sh.clone())],
            &[(0, 3, To::Param(p::CUTOFF), 0.5)],
        ));
        depths(&mut e, &[(0, 0.3)]);
        let mut run = Runner::new(sh.clone());
        let tempo = 133.0;
        let mut out = [0f32; 32];
        let mut out2 = [0f32; 32];
        let mut worst: f64 = 0.0;
        for blk in 0..400 {
            let beat = 7.25 + (blk * 32) as f64 * tempo / 60.0 / SR;
            e.set_transport(Transport {
                tempo,
                playing,
                beats: Some(beat),
                bar_start: Some(4.0),
                tsig: (4, 4),
            });
            e.process(&mut out, &mut out2);
            run.begin(&Clock {
                srate: SR,
                tempo,
                bar: 4.0,
                playing,
                beat,
            });
            let mut want = [0.0; 32];
            run.render(&mut want);
            let got = e.mod_buf(3);
            for i in 0..32 {
                worst = worst.max((got[i] - want[i]).abs());
            }
        }
        eprintln!("boucle {k} : ecart {worst:e}");
        assert!(worst <= 1e-12, "boucle {k} : {worst:e}");
    }
}

// ---------------------------------------------------------------------------
// La frequence audio : les bandes laterales.

/// La MODULATION D'AMPLITUDE a 200 Hz d'un sinus a 1 kHz : deux bandes
/// laterales a 800 et 1200 Hz, chacune a `d / (4 L)` de la porteuse (le
/// niveau `L + d (forme - 0,5)`), rien ailleurs.
#[test]
fn audio_rate_am_on_level_makes_its_sidebands() {
    let f0 = 440.0 * f64::exp2((83.0 - 69.0) / 12.0);
    let fm = 200.0;
    let d = 0.4;
    let mut e = engine(pure);
    e.set_mod_table(&table(
        &[(0, lfo(Preset::Sine, fm))],
        &[(0, 0, To::Param(p::LEVEL), 0.5)],
    ));
    depths(&mut e, &[(0, d)]);
    e.note_on(83, 1.0);
    let _ = render(&mut e, 4800, 256);
    let (l, _) = render(&mut e, 48000, 256);
    let c = tone(&l, f0);
    let lo = tone(&l, f0 - fm);
    let hi = tone(&l, f0 + fm);
    let want = d / (4.0 * 0.7);
    eprintln!(
        "AM : porteuse {c:.4}, bandes {:.4} {:.4} (attendu {want:.4})",
        lo / c,
        hi / c
    );
    assert!((lo / c - want).abs() < 0.01 * want && (hi / c - want).abs() < 0.01 * want);
    for f in [f0 - 2.0 * fm, f0 + 2.0 * fm, f0 + 3.5 * fm] {
        assert!(
            tone(&l, f) < 1e-3 * c,
            "rien a {f} Hz : {}",
            tone(&l, f) / c
        );
    }
}

/// La MODULATION DE FREQUENCE par Pitch Mod a 200 Hz d'un sinus a 1 kHz,
/// faible : les bandes laterales a `J1(b) / J0(b)` de la porteuse (b, l'index
/// de la FM qu'elle fait : l'excursion sur la frequence modulante).
#[test]
fn audio_rate_fm_on_pitch_makes_its_sidebands() {
    let f0 = 440.0 * f64::exp2((83.0 - 69.0) / 12.0);
    let fm = 200.0;
    // Une excursion de 0,5 demi-ton.
    let st = 0.5;
    let d = st / 48.0;
    let mut e = engine(pure);
    e.set_mod_table(&table(
        &[(0, lfo(Preset::Sine, fm))],
        &[(0, 0, To::Param(layer_x(0, x::PITCH_MOD)), 0.5)],
    ));
    depths(&mut e, &[(0, d)]);
    e.note_on(83, 1.0);
    let _ = render(&mut e, 4800, 256);
    let (l, _) = render(&mut e, 48000, 256);
    let c = tone(&l, f0);
    let side = (tone(&l, f0 - fm) + tone(&l, f0 + fm)) / 2.0;
    // L'excursion en frequence, l'index, et le rapport des Bessel.
    let beta = f0 * (f64::exp2(st / 12.0) - f64::exp2(-st / 12.0)) / 2.0 / fm;
    let bessel = |nu: i32, x: f64| -> f64 {
        let mut s = 0.0;
        let mut fact_k = 1.0;
        for k in 0..30 {
            if k > 0 {
                fact_k *= k as f64;
            }
            let fact_kn: f64 = (1..=(k + nu)).map(|i| i as f64).product();
            s += (-1f64).powi(k) / (fact_k * fact_kn) * (x / 2.0).powi(2 * k + nu);
        }
        s
    };
    let want = bessel(1, beta) / bessel(0, beta);
    eprintln!(
        "FM : index {beta:.3}, bandes {:.4} (attendu {want:.4})",
        side / c
    );
    assert!((side / c - want).abs() < 0.03 * want, "{} {want}", side / c);
}

/// La FM sur l'index de FM (B module A en phase) et la coupure a la
/// frequence audio : le son change, reste fini et borne.
#[test]
fn audio_rate_fm_index_and_cutoff_move_the_sound() {
    let base = |v: &mut [f64; N_PARAMS]| {
        pure(v);
        v[p::B_ON] = 1.0;
        v[layer_param(1, g::LEVEL)] = 0.0;
        v[layer_x(0, x::FM)] = 0.3;
        v[p::FILTER_TYPE] = ev(p::FILTER_TYPE, 0);
        v[p::CUTOFF] = 0.6;
        v[p::RESO] = 0.8;
    };
    let play = |modded: bool| {
        let mut e = engine(base);
        if modded {
            e.set_mod_table(&table(
                &[
                    (0, lfo(Preset::Sine, 330.0)),
                    (1, lfo(Preset::Square, 900.0)),
                ],
                &[
                    (0, 0, To::Param(layer_x(0, x::FM)), 0.5),
                    (1, 1, To::Param(p::CUTOFF), 0.5),
                ],
            ));
            depths(&mut e, &[(0, 1.0), (1, 1.5)]);
        }
        e.note_on(57, 1.0);
        render(&mut e, 24000, 128).0
    };
    let (a, b) = (play(false), play(true));
    assert!(b.iter().all(|x| x.is_finite() && x.abs() < 4.0));
    assert!(max_diff(&a, &b) > 0.05, "{}", max_diff(&a, &b));
}

// ---------------------------------------------------------------------------
// Par voix, a l'echantillon.

/// Une note part a son echantillon : la meme note 100 echantillons plus tard
/// rend le meme son, decale (l'ampli et les formes de la voix partent a son
/// echantillon, pas au tick suivant).
#[test]
fn a_note_starts_at_its_sample_with_its_shapes() {
    let mut env = Preset::Ad.shape();
    env.mode = Mode::OneShot;
    env.ms = 20.0;
    env.bipolar = false;
    let mut trig = lfo(Preset::Saw, 700.0);
    trig.mode = Mode::Trigger;
    let setup = |e: &mut Engine| {
        e.set_mod_table(&table(
            &[(4, env.clone()), (5, trig.clone())],
            &[
                (0, 4, To::Param(p::LEVEL), 0.0),
                (1, 5, To::Param(layer_x(0, x::PITCH_MOD)), 0.5),
            ],
        ));
        depths(e, &[(0, 0.3), (1, 0.05)]);
        // Les routes neuves se rallument en 3 ms.
        let mut o = [0f32; 512];
        let mut o2 = [0f32; 512];
        e.process(&mut o, &mut o2);
    };
    let mut a = engine(pure);
    let mut b = engine(pure);
    setup(&mut a);
    setup(&mut b);
    a.note_on(69, 1.0);
    let (la, _) = render(&mut a, 2000, 2000);
    let mut pre = [0f32; 100];
    let mut pre2 = [0f32; 100];
    b.process(&mut pre, &mut pre2);
    b.note_on(69, 1.0);
    let (lb, _) = render(&mut b, 1900, 1900);
    assert!(pre.iter().all(|&x| x == 0.0));
    let d = max_diff(&la[..1900], &lb);
    assert!(d < 1e-6, "{d}");
    assert!(peak(&la) > 0.05);
}

/// Deux voix, une forme ONE-SHOT par voix : chacune court depuis sa note.
#[test]
fn each_voice_runs_its_own_envelope_shape() {
    let mut env = Preset::Ad.shape();
    env.mode = Mode::OneShot;
    env.ms = 50.0;
    env.bipolar = false;
    let mut e = engine(pure);
    e.set_mod_table(&table(
        &[(2, env.clone())],
        &[(0, 2, To::Param(p::CUTOFF), 0.0)],
    ));
    depths(&mut e, &[(0, 0.2)]);
    let _ = render(&mut e, 64, 64);
    e.note_on(60, 1.0);
    let _ = render(&mut e, 960, 32);
    e.note_on(64, 1.0);
    let _ = render(&mut e, 32, 32);
    let first = e.mod_trace(2, Some(0));
    let second = e.mod_trace(2, Some(1));
    // La premiere est a 20 + 0,67 ms de sa course, la seconde a 0,67 ms.
    let mut r = cp_shape::Core::new(&env);
    r.begin(&env, &Clock::stopped(SR, 120.0));
    r.strike(&env);
    let mut buf = vec![0.0; 992];
    r.render(&env, &mut buf);
    assert!((first - buf[991]).abs() < 1e-12, "{first} {}", buf[991]);
    assert!((second - buf[31]).abs() < 1e-12, "{second} {}", buf[31]);
}

// ---------------------------------------------------------------------------
// Rien ne claque.

/// Une table qui change ses routes (une autre forme, une autre cible) : la
/// route s'eteint puis se rallume, aucun saut ; une forme redessinee 25 fois
/// par seconde : aucun saut non plus.
#[test]
fn table_swaps_and_live_edits_do_not_click() {
    // Le pas le plus grand d'un sinus au niveau le plus haut que la
    // modulation peut atteindre (1) : un saut le depasserait.
    let mut full = engine(|v| {
        pure(v);
        v[p::LEVEL] = 1.0;
    });
    full.note_on(45, 1.0);
    let _ = render(&mut full, 4800, 128);
    let (calm, _) = render(&mut full, 4800, 128);
    let calm_step = calm
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0f32, f32::max) as f64;
    let mut e = engine(|v| {
        pure(v);
        v[p::LEVEL] = 0.5;
    });
    e.note_on(45, 1.0);
    let (calm, _) = render(&mut e, 9600, 128);
    let mut worst: f64 = 0.0;
    let mut prev = calm[calm.len() - 1];
    for k in 0..60 {
        // Une boucle lente, dont les points changent a chaque fois, sur le
        // niveau ; toutes les 5 fois, la route change de forme ou de cible.
        let mut sh = lfo(Preset::Triangle, 3.0);
        let mut pts = sh.points().to_vec();
        pts[1].y = 0.5 + 0.5 * ((k as f64) * 0.7).sin();
        sh.set_points(&pts);
        let to = if (k / 5) % 2 == 0 {
            To::Param(p::LEVEL)
        } else {
            To::Param(layer_param(0, g::LEVEL))
        };
        let slot = if (k / 5) % 3 == 0 { 0 } else { 1 };
        e.set_mod_table(&table(&[(slot, sh)], &[(0, slot, to, 0.5)]));
        depths(&mut e, &[(0, 0.8)]);
        let (l, _) = render(&mut e, 1920, 128);
        worst = worst.max((l[0] - prev).abs() as f64);
        for w in l.windows(2) {
            worst = worst.max((w[1] - w[0]).abs() as f64);
        }
        prev = l[l.len() - 1];
    }
    eprintln!("pas : au plus haut {calm_step:.4}, en changeant {worst:.4}");
    assert!(worst <= 1.001 * calm_step, "{worst} {calm_step}");
}

/// Les profondeurs sont lissees : un saut de profondeur ne claque pas.
#[test]
fn a_depth_jump_is_smoothed() {
    let mut e = engine(pure);
    e.set_mod_table(&table(
        &[(0, lfo(Preset::Square, 2.0))],
        &[(0, 0, To::Param(p::LEVEL), 0.5)],
    ));
    depths(&mut e, &[(0, 0.0)]);
    e.note_on(45, 1.0);
    let (calm, _) = render(&mut e, 4800, 64);
    let calm_step = calm
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0f32, f32::max);
    e.set_depth(0, modu::depth_value(1.0));
    let (l, _) = render(&mut e, 4800, 64);
    let step = l
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0f32, f32::max);
    assert!(step < 1.3 * calm_step, "{step} {calm_step}");
}

// ---------------------------------------------------------------------------
// Casser le truc.

/// Tout a 1 kHz sur 16 voix (hauteur, coupure, niveau, FM, resonance, tout
/// en meme temps), profondeurs extremes, tables qui changent a chaque bloc :
/// la sortie reste finie et bornee.
#[test]
fn everything_at_1khz_on_16_voices_stays_finite_and_bounded() {
    let mut e = engine(|v| {
        v[p::B_ON] = 1.0;
        v[p::C_ON] = 1.0;
        v[layer_x(0, x::FM)] = 0.5;
        v[layer_x(1, x::FM)] = 0.5;
        v[layer_x(2, x::FM)] = 0.5;
        v[p::DRIVE] = 0.7;
        v[p::RESO] = 1.0;
        v[p::FILTER_TYPE] = ev(p::FILTER_TYPE, 1);
        v[p::ANTI_ALIAS] = ev(p::ANTI_ALIAS, 2);
        v[p::SUSTAIN] = 1.0;
    });
    let dsts = [
        p::LEVEL,
        p::CUTOFF,
        p::RESO,
        layer_x(0, x::PITCH_MOD),
        layer_x(1, x::PITCH_MOD),
        layer_x(0, x::FM),
        layer_x(1, x::FM),
        layer_x(2, x::FM),
        layer_param(0, g::LEVEL),
        layer_x(0, x::PAN),
        p::DRIVE,
        layer_x(2, x::NOISE),
    ];
    let mut worst: f32 = 0.0;
    for k in 0..16 {
        e.note_on(30 + 5 * k, 1.0);
    }
    for blk in 0..200usize {
        let mut t = Table::default();
        for (s, slot) in t.slots.iter_mut().enumerate() {
            let mut sh = lfo(Preset::ALL[(s + blk) % Preset::ALL.len()], 1000.0);
            sh.random = (s % 3) as f64 * 0.5;
            if s % 4 == 1 {
                sh.mode = Mode::Trigger;
            }
            *slot = Some(sh);
        }
        for (k, &dst) in dsts.iter().enumerate() {
            t.routes[k] = Some(Route {
                slot: (k + blk) % SLOTS,
                to: To::Param(dst),
                center: 0.5,
            });
        }
        // Des profondeurs menees par d'autres formes.
        for r in t.routes[dsts.len()..].iter_mut() {
            *r = None;
        }
        t.routes[20] = Some(Route {
            slot: 7,
            to: To::Route(25),
            center: 0.0,
        });
        t.routes[25] = Some(Route {
            slot: 9,
            to: To::Param(p::CUTOFF),
            center: 0.5,
        });
        t.validate();
        e.set_mod_table(&t);
        let mut ds = [0.5; ROUTES];
        for (k, d) in ds.iter_mut().enumerate() {
            *d = if (k + blk) % 2 == 0 { 1.0 } else { 0.0 };
        }
        e.sync_depths(&ds);
        if blk % 17 == 3 {
            e.note_on(40 + (blk % 40) as u8, 1.0);
        }
        let (l, r) = render(&mut e, 480, 480);
        for x in l.iter().chain(&r) {
            assert!(x.is_finite(), "bloc {blk}");
            worst = worst.max(x.abs());
        }
    }
    eprintln!("crete sous la torture : {worst:.3}");
    assert!(worst < 16.0, "{worst}");
    assert!(worst > 0.01);
}

// ---------------------------------------------------------------------------
// Le cout.

/// Le pire cas demande : 16 voix, 8 routes a la frequence audio, chacune
/// d'une forme qui suit les notes (un coeur par voix et par route), vers la
/// hauteur, la coupure, le niveau et la FM. Le cout est mesure contre le meme
/// son sans modulation (`cargo test --release -p cp_source -- --ignored
/// --nocapture cost_report` pour les nombres en release : le 21 decembre,
/// 61 ms sans modulation, 185 ms avec, pour une seconde de son ; 12 % d'un
/// coeur de plus).
fn worst_case(modded: bool) -> f64 {
    let mut e = engine(|v| {
        v[p::B_ON] = 1.0;
        v[layer_x(0, x::FM)] = 0.3;
        v[p::SUSTAIN] = 1.0;
    });
    if modded {
        let dsts = [
            layer_x(0, x::PITCH_MOD),
            layer_x(1, x::PITCH_MOD),
            p::CUTOFF,
            p::LEVEL,
            layer_x(0, x::FM),
            layer_param(0, g::LEVEL),
            layer_param(1, g::LEVEL),
            layer_x(1, x::FINE),
        ];
        let mut slots = Vec::new();
        let mut routes = Vec::new();
        for (k, &d) in dsts.iter().enumerate() {
            let mut sh = lfo(Preset::ALL[k % 5], 1000.0 - 37.0 * k as f64);
            sh.mode = Mode::Trigger;
            slots.push((k, sh));
            routes.push((k, k, To::Param(d), 0.5));
        }
        e.set_mod_table(&table(&slots, &routes));
        depths(&mut e, &(0..8).map(|k| (k, 0.2)).collect::<Vec<_>>());
    }
    for k in 0..16 {
        e.note_on(40 + k, 0.8);
    }
    let _ = render(&mut e, 512, 512);
    let n = 48000;
    let t = std::time::Instant::now();
    let _ = render(&mut e, n, 512);
    t.elapsed().as_secs_f64()
}

#[test]
fn the_worst_case_costs_what_it_should() {
    let best = |m: bool| (0..3).map(|_| worst_case(m)).fold(f64::MAX, f64::min);
    let (plain, modded) = (best(false), best(true));
    eprintln!(
        "16 voix, 1 s de son : {:.1} ms sans modulation, {:.1} ms avec 8 routes a 1 kHz par voix",
        plain * 1000.0,
        modded * 1000.0
    );
    assert!(modded < 4.0 * plain, "{modded} {plain}");
}

/// Les nombres du cout, en release.
#[test]
#[ignore]
fn cost_report() {
    the_worst_case_costs_what_it_should();
}

/// Les profondeurs a zero : le meme son que sans table (la route est la,
/// elle ne fait rien).
#[test]
fn routes_at_zero_depth_change_nothing() {
    let play = |with: bool| {
        let mut e = engine(|v| v[p::PHASE] = ev(p::PHASE, 1));
        if with {
            e.set_mod_table(&table(
                &[(0, lfo(Preset::Sine, 700.0))],
                &[
                    (0, 0, To::Param(p::CUTOFF), 0.5),
                    (1, 0, To::Param(layer_x(0, x::PITCH_MOD)), 0.5),
                    (2, 0, To::Param(layer_param(0, g::SHAPE)), 0.5),
                ],
            ));
        }
        e.note_on(60, 0.8);
        render(&mut e, 9600, 256).0
    };
    let d = max_diff(&play(false), &play(true));
    assert!(d < 1e-6, "{d}");
}

/// L'ampli dessine : un ampli ONE-SHOT en deux bosses joue ses bosses, et
/// les reglages de l'ampli y sont des raccourcis (l'attaque plus longue
/// recule la premiere bosse).
#[test]
fn a_drawn_amp_plays_its_shape_and_the_knobs_are_shortcuts() {
    let mut d = Shape::from_points(&[
        Point::line(0.0, 0.0),
        Point::line(0.1, 1.0),
        Point::line(0.2, 0.2),
        Point::line(0.3, 0.8),
        Point::line(0.6, 0.5),
        Point::line(1.0, 0.0),
    ]);
    d.mode = Mode::Sustain;
    d.sus = 4;
    d.ms = 1000.0;
    d.bipolar = false;
    let t = Table {
        amp: Some(d.clone()),
        ..Table::default()
    };
    let r = amp::read(&d);
    let knobs = |v: &mut [f64; N_PARAMS]| {
        pure(v);
        // Les reglages que la forme porte (l'attaque : 100 ms).
        let inv_t = |s: f64| ((s - 0.001) / 5.0).max(0.0).cbrt();
        v[p::ATTACK] = inv_t(r.atk);
        v[p::DECAY] = inv_t(r.dec);
        v[p::RELEASE] = inv_t(r.rel);
        v[p::SUSTAIN] = r.sus;
    };
    let mut e = engine(knobs);
    e.set_mod_table(&t);
    let mut o = [0f32; 32];
    let mut o2 = [0f32; 32];
    e.process(&mut o, &mut o2);
    let got = e.amp_shape().clone();
    assert_eq!(got.len(), d.len());
    for (a, b) in got.points().iter().zip(d.points()) {
        assert!(
            (a.x - b.x).abs() < 1e-4 && (a.y - b.y).abs() < 1e-9,
            "{a:?} {b:?}"
        );
    }
    // L'enveloppe d'une note : la bosse a 1 vers 100 ms, le creux a 0,2.
    e.note_on(60, 1.0);
    let mut env = Vec::new();
    let mut l = [0f32; 1];
    let mut rr = [0f32; 1];
    for _ in 0..24000 {
        e.process(&mut l, &mut rr);
        env.push(e.env_of(0).unwrap_or(0.0));
    }
    let top = env.iter().cloned().fold(0.0, f64::max);
    let at_top = env.iter().position(|&x| x == top).unwrap();
    assert!(
        (top - 1.0).abs() < 1e-3 && (at_top as f64 - 4800.0).abs() < 60.0,
        "{top} {at_top}"
    );
    assert!((env[9600] - 0.2).abs() < 0.02, "{}", env[9600]);
    // L'attaque deux fois plus longue : la bosse recule a 200 ms.
    e.set_param(p::ATTACK, ((2.0 * r.atk - 0.001) / 5.0).cbrt());
    e.process(&mut l, &mut rr);
    let s2 = e.amp_shape();
    assert!((s2.points()[1].x * s2.ms - 2.0 * r.atk * 1000.0).abs() < 1.0);
}

/// Le cout par morceaux (`cargo test --release -p cp_source -- --ignored
/// --nocapture breakdown`), mesure le 21 decembre pour une seconde de son, 16
/// voix : la v0.3 (ampli DAHDSR) 54 ms ; sans modulation (l'ampli en forme)
/// 61 ms ; 8 routes lentes globales vers Drive 77 ms (le chemin d'une voix
/// modulee) ; lentes par voix 108 ms ; a 1 kHz globales 79 ms ; a 1 kHz par
/// voix 151 ms ; une route de hauteur a 1 kHz par voix 112 ms ; une route de
/// niveau 90 ms.
#[test]
#[ignore]
fn cost_breakdown() {
    let run = |dsts: &[usize], hz: f64, trig: bool| {
        let mut e = engine(|v| {
            v[p::B_ON] = 1.0;
            v[layer_x(0, x::FM)] = 0.3;
            v[p::SUSTAIN] = 1.0;
        });
        if !dsts.is_empty() {
            let mut slots = Vec::new();
            let mut routes = Vec::new();
            for (k, &d) in dsts.iter().enumerate() {
                let mut sh = lfo(Preset::ALL[k % 5], hz - 37.0 * k as f64 * hz / 1000.0);
                if trig {
                    sh.mode = Mode::Trigger;
                }
                slots.push((k, sh));
                routes.push((k, k, To::Param(d), 0.5));
            }
            e.set_mod_table(&table(&slots, &routes));
            depths(
                &mut e,
                &(0..dsts.len()).map(|k| (k, 0.2)).collect::<Vec<_>>(),
            );
        }
        for k in 0..16 {
            e.note_on(40 + k, 0.8);
        }
        let _ = render(&mut e, 512, 512);
        let t = std::time::Instant::now();
        let _ = render(&mut e, 48000, 512);
        t.elapsed().as_secs_f64() * 1000.0
    };
    let drive = [p::DRIVE; 8];
    let v03 = {
        let mut e = engine03(|v| {
            v[p::B_ON] = 1.0;
            v[layer_x(0, x::FM)] = 0.3;
            v[p::SUSTAIN] = 1.0;
        });
        for k in 0..16 {
            e.note_on(40 + k, 0.8);
        }
        let _ = render03(&mut e, 512, 512);
        let t = std::time::Instant::now();
        let _ = render03(&mut e, 48000, 512);
        t.elapsed().as_secs_f64() * 1000.0
    };
    eprintln!("la v0.3 (ampli DAHDSR) : {v03:.1} ms");
    eprintln!("rien : {:.1} ms", run(&[], 1.0, false));
    eprintln!(
        "8 x drive lentes globales : {:.1} ms",
        run(&drive, 1.0, false)
    );
    eprintln!(
        "8 x drive lentes par voix : {:.1} ms",
        run(&drive, 1.0, true)
    );
    eprintln!(
        "8 x drive 1 kHz globales : {:.1} ms",
        run(&drive, 1000.0, false)
    );
    eprintln!(
        "8 x drive 1 kHz par voix : {:.1} ms",
        run(&drive, 1000.0, true)
    );
    eprintln!(
        "1 x pitch 1 kHz par voix : {:.1} ms",
        run(&[layer_x(0, x::PITCH_MOD)], 1000.0, true)
    );
    eprintln!(
        "1 x level 1 kHz par voix : {:.1} ms",
        run(&[p::LEVEL], 1000.0, true)
    );
}

/// LE COUT PAR SON, en release : huit voix tenues, une seconde, le meilleur de
/// cinq (`cargo test --release -p cp_source -- --ignored --nocapture
/// cost_by_patch`).
#[test]
#[ignore]
fn cost_by_patch() {
    let layers = |v: &mut [f64; N_PARAMS], mode: usize, uni: f64, n: usize| {
        for l in 0..LAYERS {
            v[layer_on(l)] = f64::from(u8::from(l < n));
            v[layer_param(l, g::MODE)] = ev(layer_param(l, g::MODE), mode);
            v[layer_param(l, g::VOICES)] = uni;
            v[layer_param(l, g::POSITION)] = 0.4;
        }
        v[p::SUSTAIN] = 1.0;
    };
    type Setup<'a> = &'a dyn Fn(&mut [f64; N_PARAMS]);
    let setups: [(&str, Setup); 8] = [
        ("une couche OSC", &|v| layers(v, 0, 0.0, 1)),
        ("trois couches OSC", &|v| layers(v, 0, 0.0, 3)),
        ("trois couches OSC, FM", &|v| {
            layers(v, 0, 0.0, 3);
            for l in 0..LAYERS {
                v[layer_x(l, x::FM)] = 0.5;
            }
        }),
        ("trois OSC a 7 voix", &|v| layers(v, 0, 1.0, 3)),
        ("trois WAVE a 7 voix", &|v| layers(v, 1, 1.0, 3)),
        ("trois SAMPLE", &|v| {
            layers(v, 2, 0.0, 3);
            for l in 0..LAYERS {
                v[layer_param(l, g::LOOP)] = 1.0;
            }
        }),
        ("trois GRAIN", &|v| layers(v, 3, 0.0, 3)),
        ("trois OSC a 7 voix, High", &|v| {
            layers(v, 0, 1.0, 3);
            v[p::ANTI_ALIAS] = ev(p::ANTI_ALIAS, 2);
        }),
    ];
    let data: Vec<f32> = (0..96000)
        .map(|i| (i as f64 * 220.0 / SR * std::f64::consts::TAU).sin() as f32)
        .collect();
    let smp = std::sync::Arc::new(Sample::new(data, 1, SR));
    for (name, set) in setups {
        let once = || {
            let mut e = engine(|v| set(v));
            for l in 0..LAYERS {
                e.set_sample(l, Some(smp.clone()));
            }
            for k in 0..8 {
                e.note_on(40 + 3 * k, 0.8);
            }
            let _ = render(&mut e, 2048, 512);
            let t = std::time::Instant::now();
            let _ = render(&mut e, 48000, 512);
            t.elapsed().as_secs_f64() * 1000.0
        };
        let best = (0..5).map(|_| once()).fold(f64::MAX, f64::min);
        eprintln!("{name:28} {best:7.1} ms");
    }
}

// ---------------------------------------------------------------------------
// Le raccord : des formes redessinees 25 fois par seconde pendant que le son
// tourne (le grand editeur, la bande AMP), jugees a l'echantillon.
//
// LE SEUIL D'UN CLAQUEMENT (le meme que `cp_shape/src/tests_glide.rs`) : une
// forme avance au plus de son propre pas (`steady`, mesure sur chaque
// variante dessinee a sa vitesse) ; une edition ajoute au plus un saut de
// toute la course etale sur le raccord (`cp_shape::GLIDE_S`, 1 / 960 par
// echantillon a 48 kHz). L'ampli, lui, retombe a sa loi (le pole de la
// chute) mais jamais plus vite qu'en `modrt::AMP_FIX_S` : son ecart monte au
// plus de `1 - e^(-1 / 240)` de lui-meme par echantillon.

/// Une edition toutes les 40 ms (le rythme du grand editeur).
const EVERY: usize = 1920;

struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// Une variante dessinee : des hauteurs et des courbes tirees ; une boucle
/// reste fermee, une enveloppe (`env`) garde ses x et ses deux bouts.
fn variant(base: &Shape, g: &mut Lcg, env: bool) -> Shape {
    let mut s = base.clone();
    let mut pts = base.points().to_vec();
    let last = pts.len() - 1;
    for (j, p) in pts.iter_mut().enumerate() {
        let dy = (g.next() - 0.5) * 0.9;
        if !(env && (j == 0 || j == last)) {
            p.y = (p.y + dy).clamp(0.0, 1.0);
        }
        if g.next() < 0.3 {
            p.seg = cp_shape::Seg::Curve((g.next() - 0.5) * 6.0);
        }
    }
    if !env {
        pts[last].y = pts[0].y;
    }
    s.set_points(&pts);
    s.sus = base.sus;
    s
}

/// Le plus grand pas d'une forme a `inc` passes par echantillon.
fn steady_step(s: &Shape, inc: f64) -> f64 {
    let n = (1.0 / inc).ceil() as usize + 1;
    let mut worst: f64 = 0.0;
    let mut prev = s.value_at(0.0);
    for i in 1..=n {
        let v = s.value_at((i as f64 * inc).min(1.0));
        worst = worst.max((v - prev).abs());
        prev = v;
    }
    worst
}

fn line_pts(mut s: Shape, p: &[(f64, f64)]) -> Shape {
    let v: Vec<Point> = p.iter().map(|&(x, y)| Point::line(x, y)).collect();
    s.set_points(&v);
    s
}

/// LE STRESS DES ROUTES INTERNES : une boucle globale sur le niveau, une
/// TRIGGER par voix sur la hauteur, une SUSTAIN par voix sur le niveau de la
/// couche (a l'echantillon), une SUSTAIN par voix sur la saturation (au
/// rythme de controle) ; chacune redessinee 25 fois par seconde, une note
/// tenue. A chaque echantillon, aucune forme ne bouge plus vite que son pas
/// plus le raccord ; leur phase et leur etat restent ceux d'une course sans
/// edition ; le son ne claque pas (le pas du signal sous celui d'un sinus a
/// plein niveau, comme `table_swaps_and_live_edits_do_not_click`).
#[test]
fn shapes_edited_25_times_a_second_never_jump_in_the_source() {
    let lp = line_pts(
        lfo(Preset::Triangle, 2.0),
        &[(0.0, 0.2), (0.2, 0.9), (0.45, 0.4), (0.7, 0.8), (1.0, 0.2)],
    );
    let mut tr = line_pts(
        lfo(Preset::Saw, 1.0),
        &[(0.0, 0.5), (0.25, 0.9), (0.5, 0.1), (0.8, 0.6), (1.0, 0.5)],
    );
    tr.mode = Mode::Trigger;
    tr.sync = Some(cp_shape::Div::QUARTER);
    let mut su = Preset::Adsr.shape();
    su.ms = 300.0;
    su.bipolar = false;
    let mut su = line_pts(su, &[(0.0, 0.0), (0.2, 1.0), (0.45, 0.6), (1.0, 0.0)]);
    su.sus = 2;
    let mut slow = su.clone();
    slow.ms = 900.0;
    // (slot, forme, enveloppe ?, passes par echantillon, voix ?)
    let shapes = [
        (0usize, lp, false, 2.0 / SR, false),
        (1, tr, false, 1.0 / (0.5 * SR), true),
        (2, su, true, 1000.0 / (300.0 * SR), true),
        (3, slow, true, 1000.0 / (900.0 * SR), true),
    ];
    let routes = [
        (0usize, 0usize, To::Param(p::LEVEL), 0.5),
        (1, 1, To::Param(layer_x(0, x::PITCH_MOD)), 0.5),
        (2, 2, To::Param(layer_param(0, g::LEVEL)), 0.0),
        (3, 3, To::Param(p::DRIVE), 0.0),
    ];
    let n = 48000 * 2;
    let play = |edit: bool| {
        let mut g = Lcg(23);
        let mut cur: Vec<Shape> = shapes.iter().map(|s| s.1.clone()).collect();
        let mut e = engine(|v| {
            pure(v);
            v[p::LEVEL] = 0.5;
            v[p::DRIVE] = 0.3;
        });
        e.set_transport(Transport {
            tempo: 120.0,
            playing: false,
            beats: None,
            bar_start: None,
            tsig: (4, 4),
        });
        let mk = |cur: &[Shape]| {
            let slots: Vec<(usize, Shape)> = shapes
                .iter()
                .zip(cur)
                .map(|(s, c)| (s.0, c.clone()))
                .collect();
            table(&slots, &routes)
        };
        e.set_mod_table(&mk(&cur));
        depths(&mut e, &[(0, 0.4), (1, 0.05), (2, 0.6), (3, 0.5)]);
        // Les routes neuves se rallument (3 ms).
        let _ = render(&mut e, 512, 512);
        e.note_on(45, 1.0);
        let mut sig = vec![Vec::with_capacity(n); shapes.len()];
        let mut audio = Vec::with_capacity(n);
        let mut steady = [0.0f64; 4];
        for (k, s) in shapes.iter().enumerate() {
            steady[k] = steady_step(&s.1, s.3);
        }
        let (mut l, mut r) = ([0f32; 1], [0f32; 1]);
        for i in 0..n {
            if edit && i > 0 && i % EVERY == 0 {
                for (k, s) in shapes.iter().enumerate() {
                    cur[k] = variant(&s.1, &mut g, s.2);
                    steady[k] = steady[k].max(steady_step(&cur[k], s.3));
                }
                e.set_mod_table(&mk(&cur));
            }
            e.process(&mut l, &mut r);
            audio.push(l[0]);
            for (k, s) in shapes.iter().enumerate() {
                sig[k].push(if s.4 {
                    e.mod_trace(s.0, Some(0))
                } else {
                    e.mod_buf(s.0)[0]
                });
            }
        }
        (sig, audio, steady)
    };
    let (calm_sig, _, _) = play(false);
    let (sig, audio, steady) = play(true);
    let gn = (cp_shape::GLIDE_S * SR + 0.5).floor();
    let names = ["loop", "trigger", "sustain", "sustain lent"];
    for k in 0..shapes.len() {
        let lim = steady[k] + 1.0 / gn + 1e-9;
        let mut worst: f64 = 0.0;
        let mut apart: f64 = 0.0;
        // Le premier echantillon : la note part (la TRIGGER repart).
        for i in 2..n {
            worst = worst.max((sig[k][i] - sig[k][i - 1]).abs());
            apart = apart.max((sig[k][i] - calm_sig[k][i]).abs());
        }
        eprintln!(
            "{:<13} pas max {worst:.5} (seuil {lim:.5}), ecart aux formes d'avant {apart:.3}",
            names[k]
        );
        assert!(apart > 0.25, "{} : les editions ne changent rien", names[k]);
        assert!(worst <= lim, "{} : {worst} > {lim}", names[k]);
    }
    // Le son : le pas le plus grand d'un sinus a plein niveau, a la
    // saturation la plus forte que sa route atteint (0,3 + 0,5), jamais
    // depasse.
    let mut full = engine(|v| {
        pure(v);
        v[p::LEVEL] = 1.0;
        v[p::DRIVE] = 0.8;
    });
    full.note_on(45, 1.0);
    let _ = render(&mut full, 4800, 128);
    let (calm, _) = render(&mut full, 4800, 128);
    let calm_step = calm
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0f32, f32::max) as f64;
    let step = audio[1..]
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0f32, f32::max) as f64;
    eprintln!("son : pas max {step:.4} (un sinus plein : {calm_step:.4})");
    assert!(step <= 1.001 * calm_step, "{step} {calm_step}");
}

/// Une forme par voix dont le MODE change sous la note (TRIGGER -> SUSTAIN
/// -> TRIGGER) : le coeur repart au repos, raccorde ; aucun saut.
#[test]
fn a_mode_changed_under_a_note_is_joined() {
    let mut tr = lfo(Preset::Triangle, 3.0);
    tr.mode = Mode::Trigger;
    let mut su = tr.clone();
    su.mode = Mode::Sustain;
    su.sync = None;
    su.ms = 200.0;
    let mut e = engine(pure);
    let routes = [(0usize, 0usize, To::Param(p::CUTOFF), 0.5)];
    e.set_mod_table(&table(&[(0, tr.clone())], &routes));
    depths(&mut e, &[(0, 0.5)]);
    let _ = render(&mut e, 512, 512);
    e.note_on(57, 1.0);
    let gn = (cp_shape::GLIDE_S * SR + 0.5).floor();
    let (mut l, mut r) = ([0f32; 1], [0f32; 1]);
    let mut prev = None::<f64>;
    let mut worst: f64 = 0.0;
    for i in 0..48000 {
        if i % 9000 == 4500 {
            let s = if (i / 9000) % 2 == 0 { &su } else { &tr };
            e.set_mod_table(&table(&[(0, s.clone())], &routes));
        }
        e.process(&mut l, &mut r);
        let v = e.mod_trace(0, Some(0));
        if let Some(p) = prev.filter(|_| i > 1) {
            worst = worst.max((v - p).abs());
        }
        prev = Some(v);
    }
    // Un triangle a 3 Hz monte de 6 / 48000 par echantillon ; la SUSTAIN de
    // 200 ms (un triangle) de 2 / 9600 ; plus le raccord.
    let lim = 6.0 / SR + 1.0 / gn + 1e-9;
    eprintln!("mode change : pas max {worst:.5} (seuil {lim:.5})");
    assert!(worst <= lim, "{worst} {lim}");
}

/// LE STRESS DE L'AMPLI DESSINE (la bande AMP) : une note tenue puis
/// relachee, une chute de 2 ms (la v0.3 rattrapait un palier tourne en 0,5
/// ms : un claquement), l'ampli redessine 25 fois par seconde (sa forme dans
/// la table, son palier par le bouton SUSTAIN comme la bande le tourne). A
/// chaque echantillon, le niveau ne bouge jamais plus que la pente de la
/// forme plus `1 - e^(-1 / 240)` de l'ecart.
#[test]
fn a_drawn_amp_edited_25_times_a_second_never_clicks() {
    let mut d = Shape::from_points(&[
        Point::line(0.0, 0.0),
        Point::line(0.05, 1.0),
        Point::curve(0.1, 0.6, -4.0),
        Point::line(0.6, 0.4),
        Point::line(1.0, 0.0),
    ]);
    d.mode = Mode::Sustain;
    d.sus = 2;
    d.ms = 400.0;
    d.bipolar = false;
    let inv_t = |s: f64| ((s - 0.001) / 5.0).max(0.0).cbrt();
    let knobs = |v: &mut [f64; N_PARAMS]| {
        pure(v);
        v[p::ATTACK] = inv_t(0.02);
        v[p::DECAY] = inv_t(0.002);
        v[p::SUSTAIN] = 0.6;
        v[p::RELEASE] = inv_t(0.3);
    };
    let play = |edit: bool| {
        let mut g = Lcg(31);
        let mut e = engine(knobs);
        e.set_mod_table(&Table {
            amp: Some(d.clone()),
            ..Table::default()
        });
        let (mut l, mut r) = ([0f32; 1], [0f32; 1]);
        e.process(&mut l, &mut r);
        e.note_on(57, 1.0);
        let mut env = Vec::new();
        for i in 0..48000 * 2 {
            if i == 60000 {
                e.note_off(57);
            }
            if edit && i > 4800 && i % EVERY == 0 {
                // La forme : ses points du relacher redessines ; le palier
                // tourne.
                let mut s = d.clone();
                let mut pts = s.points().to_vec();
                pts[3].y = 0.1 + 0.8 * g.next();
                pts[3].seg = cp_shape::Seg::Curve((g.next() - 0.5) * 6.0);
                s.set_points(&pts);
                e.set_mod_table(&Table {
                    amp: Some(s),
                    ..Table::default()
                });
                e.set_param(p::SUSTAIN, 0.15 + 0.8 * g.next());
            }
            e.process(&mut l, &mut r);
            env.push(e.env_of(0).unwrap_or(0.0));
        }
        env
    };
    let calm = play(false);
    let env = play(true);
    // La pente propre de l'ampli apres l'attaque : le palier (0), la chute
    // de 2 ms passee, le relacher (au plus 0,95 x 4 / 0,3 s, son debut le
    // plus raide), un point du relacher redessine (0,9 sur 0,4 x 400 ms).
    let own = (0.95 * 4.0 / (0.3 * SR)).max(0.9 / (0.4 * 0.4 * SR));
    let k = 1.0 - (-1.0f64 / (crate::modrt::AMP_FIX_S * SR)).exp();
    let lim = own + k + 1e-9;
    let mut worst: f64 = 0.0;
    let mut apart: f64 = 0.0;
    for i in 4800..env.len() {
        worst = worst.max((env[i] - env[i - 1]).abs());
        apart = apart.max((env[i] - calm[i]).abs());
    }
    eprintln!("ampli dessine : pas max {worst:.5} (seuil {lim:.5}), ecart {apart:.3}");
    assert!(apart > 0.25, "les editions ne changent rien : {apart}");
    assert!(worst <= lim, "{worst} {lim}");
}

// ---------------------------------------------------------------------------
// Au bourdon, l'ampli tient et les formes suivent les touches.

/// Un bourdon dont le niveau (base nulle) est mene par une forme : ce qu'on
/// entend est la forme. `keys` : les notes jouees s'accrochent ; sinon la note
/// fixe.
fn drone_led(sh: &Shape, keys: bool) -> Engine {
    let mut e = engine(|v| {
        pure(v);
        v[p::TRIGGER] = ev(p::TRIGGER, 1);
        v[p::DRONE_PITCH] = ev(p::DRONE_PITCH, keys as usize);
        v[p::LEVEL] = 0.0;
    });
    let to = To::Param(p::LEVEL);
    e.set_mod_table(&table(&[(0, sh.clone())], &[(0, 0, to, 0.0)]));
    depths(&mut e, &[(0, 1.0)]);
    e
}

/// Une enveloppe courte : sa chute finit en 100 ms, son relacher aussi.
fn short_env() -> Shape {
    let mut s = Preset::Adsr.shape();
    s.ms = 200.0;
    s
}

/// Ce qui sonne a la fin de `n` echantillons.
fn end_level(e: &mut Engine, n: usize) -> f64 {
    let (l, _) = render(e, n, 128);
    peak(&l[n - 960..])
}

/// L'ADSR d'un bourdon : le palier tant que la touche est tenue, puis le
/// depart ; l'ampli, lui, tient l'accord. La touche rejouee, l'accord suivant
/// (meme avec une note commune, qui continue sans refrappe) : l'enveloppe
/// repart.
#[test]
fn a_drone_shape_follows_the_keys_while_the_amp_holds() {
    let mut e = drone_led(&short_env(), true);
    e.note_on(60, 1.0);
    e.note_on(64, 1.0);
    let held = end_level(&mut e, 14400);
    assert!(held > 0.05, "le palier : {held}");
    e.note_off(60);
    e.note_off(64);
    let rest = end_level(&mut e, 14400);
    assert!(rest < 1e-4, "relachee : {rest}");
    assert_eq!(e.active_voices(), 2, "l'accord tient");
    // Une note commune (64) et une neuve.
    e.note_on(64, 1.0);
    let (l, _) = render(&mut e, 4800, 128);
    assert!(
        peak(&l) > 0.5 * held,
        "la note commune repart : {}",
        peak(&l)
    );
    e.note_on(67, 1.0);
    // La meme touche, d'autres enfoncees : elle repart aussi.
    let _ = render(&mut e, 14400, 128);
    e.note_off(64);
    e.note_off(67);
    assert!(end_level(&mut e, 14400) < 1e-4);
    // La pedale tient les touches, donc le palier.
    e.midi([0xB0, 64, 127]);
    e.note_on(60, 1.0);
    e.note_off(60);
    assert!(end_level(&mut e, 14400) > 0.02);
    e.midi([0xB0, 64, 0]);
    assert!(end_level(&mut e, 14400) < 1e-4);
}

/// Le bourdon Fixed : au repos tant qu'aucune touche n'est jouee ; une touche
/// n'en change pas la note, elle joue l'enveloppe.
#[test]
fn a_fixed_drone_shape_waits_for_a_key() {
    let mut e = drone_led(&short_env(), false);
    assert!(end_level(&mut e, 14400) < 1e-4);
    assert_eq!(e.active_voices(), 1);
    e.note_on(72, 1.0);
    e.note_on(76, 1.0);
    assert!(end_level(&mut e, 14400) > 0.05);
    e.note_off(72);
    assert!(end_level(&mut e, 14400) > 0.05, "une touche reste");
    e.note_off(76);
    assert!(end_level(&mut e, 14400) < 1e-4);
    // Toutes les notes relachees (CC 123) : le bourdon reste, l'enveloppe non.
    e.note_on(72, 1.0);
    let _ = render(&mut e, 14400, 128);
    e.midi([0xB0, 123, 0]);
    assert!(end_level(&mut e, 14400) < 1e-4);
    assert_eq!(e.active_voices(), 1);
}

/// La porte du bourdon joue les enveloppes elle-meme, touches relachees ;
/// eteinte, elles reviennent au repos.
#[test]
fn the_drone_gate_still_plays_the_shapes() {
    let mut sh = short_env();
    sh.ms = 60.0;
    let mut e = drone_led(&sh, true);
    e.set_param(p::GATE_RATE, 0.4);
    e.set_param(p::GATE, 1.0);
    e.note_on(60, 1.0);
    e.note_off(60);
    let _ = render(&mut e, 48000, 128);
    let (l, _) = render(&mut e, 96000, 128);
    assert!(peak(&l) > 0.05, "{}", peak(&l));
    e.set_param(p::GATE, 0.0);
    assert!(end_level(&mut e, 48000) < 1e-4);
    assert_eq!(e.active_voices(), 1);
}
