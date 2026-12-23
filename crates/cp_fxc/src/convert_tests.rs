//! La conversion Sound Gen -> CP Source, jugee par les decodeurs de CP
//! Source : ce que le Sound Gen jouait, CP Source le rejoue.

use cp_source::{
    AMP_SYNC_NAMES, Mode, N_PARAMS, cutoff_hz, defaults, dh_s, enum_index, fine_ct, fm_turns, g,
    gate_duty, gate_hz, layer_param, layer_x, note_of, p, pitch_mod_st, pitch_st, poly_of, time_s,
    unison_of, x,
};

use crate::convert::{
    SG_COUNT, SG_DEFAULTS, SYNC_MAP, SgConversion, Target, amp_mirror, dh_v, sg_depth_scale,
    sg_env_of, sg_param_target, sg_to_source, sgi, time_v,
};
use crate::migrate::Env;
use crate::slots::{kbd, notes};

fn sg() -> Vec<f64> {
    SG_DEFAULTS.to_vec()
}

/// Les reglages de CP Source apres la conversion (les defauts pour le
/// reste).
fn src(c: &SgConversion) -> [f64; N_PARAMS] {
    let mut v = defaults();
    for &(i, x) in &c.source {
        v[i] = x;
    }
    v
}

/// Un champ (`notes::E_DELAY`..`E_SYNC`) d'une enveloppe convertie : ENV 1
/// (`n` 0, l'ampli) ou ENV 2-4 (`n` 1..3).
fn nt(c: &SgConversion, n: usize, k: usize) -> f64 {
    let e = if n == 0 { c.amp } else { c.envs[n - 1] };
    match k {
        notes::E_DELAY => e.dly,
        notes::E_ATTACK => e.atk,
        notes::E_HOLD => e.hld,
        notes::E_DECAY => e.dec,
        notes::E_SUSTAIN => e.sus,
        notes::E_RELEASE => e.rel,
        notes::E_SYNC => e.sync as f64,
        _ => panic!("ENV {} champ {k} absent", n + 1),
    }
}

#[track_caller]
fn near(a: f64, b: f64, tol: f64) {
    assert!((a - b).abs() <= tol, "{a} != {b} (a {tol} pres)");
}

/// La hauteur d'une couche de CP Source par rapport a la touche, sans
/// calage : Pitch + Pitch Mod + Fine.
fn cp_pitch(v: &[f64; N_PARAMS], l: usize) -> f64 {
    pitch_st(v[layer_param(l, g::PITCH)])
        + pitch_mod_st(v[layer_x(l, x::PITCH_MOD)])
        + fine_ct(v[layer_x(l, x::FINE)]) / 100.0
}

fn lost(c: &SgConversion, what: &str) -> bool {
    c.lost.iter().any(|l| l.contains(what))
}

#[test]
fn the_self_test_scenario_round_trips() {
    // source_flow 13.1 : Triggered + MIDI, OSC 1 Saw 220 Hz, OSC 2 relatif
    // +7 demi-tons allume, LP 2000 Hz, A = 0,1 s.
    let mut s = sg();
    s[sgi::MODE] = 1.0;
    s[sgi::MIDI_MODE] = 1.0;
    s[sgi::WAVE[0]] = 3.0;
    s[sgi::FREQ[0]] = 220.0;
    s[sgi::ON[1]] = 1.0;
    s[sgi::REL[1]] = 1.0;
    s[sgi::SEMI[1]] = 7.0;
    s[sgi::FILT_TYPE] = 1.0;
    s[sgi::CUTOFF] = 2000.0;
    s[sgi::ATTACK] = 0.1;
    let c = sg_to_source(&s);
    let v = src(&c);
    assert_eq!(enum_index(p::TRIGGER, v[p::TRIGGER]), Some(0), "Notes");
    assert_eq!(Mode::of(v[p::MODE]), Mode::Osc);
    near(v[p::MODE], 0.125, 1e-12);
    near(v[p::SHAPE], 2.0 / 3.0, 1e-12);
    // A : une octave sous la touche, en Pitch seul.
    assert_eq!(pitch_st(v[p::PITCH]), -12.0);
    near(cp_pitch(&v, 0), -12.0, 1e-9);
    // B : allume, relatif a A : 7 demi-tons au-dessus d'A, la scie par
    // defaut d'OSC 2, sa largeur de 10 cents (un unisson de 2).
    assert_eq!(v[p::B_ON], 1.0);
    near(cp_pitch(&v, 1), -5.0, 1e-9);
    near(v[layer_param(1, g::SHAPE)], 2.0 / 3.0, 1e-12);
    assert_eq!(unison_of(v[layer_param(1, g::VOICES)]), 2);
    near(v[layer_param(1, g::DETUNE)] * 50.0, 10.0, 1e-9);
    // Le filtre.
    assert_eq!(enum_index(p::FILTER_TYPE, v[p::FILTER_TYPE]), Some(0), "LP");
    near(v[p::CUTOFF], 100f64.ln() / 1000f64.ln(), 1e-12);
    near(cutoff_hz(v[p::CUTOFF]), 2000.0, 1e-6);
    // L'attaque.
    near(v[p::ATTACK], (0.099f64 / 5.0).cbrt(), 1e-12);
    near(time_s(v[p::ATTACK]), 0.1, 1e-12);
    assert!(c.lost.is_empty(), "{:?}", c.lost);
}

#[test]
fn the_defaults_play_the_default_sound_gen() {
    let c = sg_to_source(&SG_DEFAULTS);
    let v = src(&c);
    assert!(c.lost.is_empty(), "{:?}", c.lost);
    // OSC 1 : sinus a 440 Hz, plein volume ; OSC 2 (scie a 220) et OSC 3
    // (triangle a 880) eteints mais accordes.
    near(v[p::SHAPE], 0.0, 0.0);
    near(cp_pitch(&v, 0), 0.0, 1e-9);
    near(v[p::A_LEVEL], 1.0, 0.0);
    assert_eq!((v[p::A_ON], v[p::B_ON], v[p::C_ON]), (1.0, 0.0, 0.0));
    near(cp_pitch(&v, 1), -12.0, 1e-9);
    near(cp_pitch(&v, 2), 12.0, 1e-9);
    near(v[layer_param(2, g::SHAPE)], 1.0 / 3.0, 1e-12);
    // Le filtre coupe, l'ADSR 10 ms / 0,1 s / 0,7 / 0,2 s en t/4.
    assert_eq!(
        enum_index(p::FILTER_TYPE, v[p::FILTER_TYPE]),
        Some(5),
        "Off"
    );
    near(time_s(v[p::ATTACK]), 0.01, 1e-12);
    near(time_s(v[p::DECAY]), 0.08, 1e-12);
    near(v[p::SUSTAIN], 0.7, 0.0);
    near(time_s(v[p::RELEASE]), 0.16, 1e-12);
    assert_eq!(enum_index(p::AMP_SYNC, v[p::AMP_SYNC]), Some(0));
    // Le jeu du Sound Gen : mono legato, phases libres, glide toujours, ni
    // velocite ni roue de hauteur, sans anti-repliement.
    assert_eq!(poly_of(v[p::POLY]), 1);
    assert_eq!(v[p::LEGATO], 1.0);
    assert_eq!(enum_index(p::PHASE, v[p::PHASE]), Some(2), "Free");
    assert_eq!(
        enum_index(p::GLIDE_MODE, v[p::GLIDE_MODE]),
        Some(1),
        "Always"
    );
    assert_eq!(
        (v[p::VEL_AMP], v[p::BEND_RANGE], v[p::GLIDE]),
        (0.0, 0.0, 0.0)
    );
    assert_eq!(enum_index(p::ANTI_ALIAS, v[p::ANTI_ALIAS]), Some(0));
    assert_eq!(note_of(v[p::DRONE_NOTE]), 69);
    // Le gain : 0,5 d'amplitude = Level 1 (a 0,09 dB pres, sous le seuil).
    assert_eq!(v[p::LEVEL], 1.0);
    near(v[p::ENV], 0.0, 0.0);
    // ENV 2-4 : l'ADSR par defaut du Sound Gen, chute et relachement x 0,8 ;
    // a leurs defauts, elles ne demandent pas de forme d'elles-memes.
    for n in 1..4 {
        near(nt(&c, n, notes::E_ATTACK), 0.01, 1e-12);
        near(nt(&c, n, notes::E_DECAY), 0.08, 1e-12);
        near(nt(&c, n, notes::E_SUSTAIN), 0.7, 0.0);
        near(nt(&c, n, notes::E_RELEASE), 0.16, 1e-12);
        assert_eq!(nt(&c, n, notes::E_SYNC), 0.0);
    }
    assert_eq!(c.tuned, [false; 3]);
    // ENV 1 : l'ampli converti, en enveloppe.
    assert_eq!(c.amp, Env::of_amp(&v));
    near(nt(&c, 0, notes::E_DECAY), 0.08, 1e-12);
    // Tout l'etat de CP Source, rien d'autre (ni sorties, ni HOLD, ni
    // boites aux lettres).
    assert!(c.source.iter().all(|&(i, _)| cp_source::is_saved(i)));
    assert_eq!(
        c.source.len(),
        (0..N_PARAMS).filter(|&i| cp_source::is_saved(i)).count()
    );
    assert!(c.source.iter().all(|&(_, x)| (0.0..=1.0).contains(&x)));
}

/// OSC 1 eteint : la couche A s'eteint et garde son niveau (rallumee, elle
/// revient) ; un plugin d'avant « A On » la tait par son niveau.
#[test]
fn a_silent_osc_1_switches_layer_a_off() {
    let mut s = sg();
    s[sgi::ON[0]] = 0.0;
    s[sgi::ON[1]] = 1.0;
    s[sgi::VOL[0]] = 0.6;
    let mut c = sg_to_source(&s);
    let v = src(&c);
    assert_eq!((v[p::A_ON], v[p::B_ON], v[p::C_ON]), (0.0, 1.0, 0.0));
    near(v[p::A_LEVEL], 0.6, 1e-12);
    c.without_a_on();
    assert!(!c.source.iter().any(|&(i, _)| i == p::A_ON));
    assert_eq!(src(&c)[p::A_LEVEL], 0.0);
    // Allume : rien ne change, le reglage inconnu en moins.
    let mut c = sg_to_source(&SG_DEFAULTS);
    let was = c.source.clone();
    c.without_a_on();
    assert_eq!(c.source.len(), was.len() - 1);
    assert!(c.source.iter().all(|s| was.contains(s)));
}

#[test]
fn an_older_or_broken_sound_gen_reads_its_defaults() {
    let full = sg_to_source(&SG_DEFAULTS);
    assert_eq!(sg_to_source(&SG_DEFAULTS[..60]), full);
    let mut s = sg();
    s[sgi::CUTOFF] = f64::NAN;
    assert_eq!(sg_to_source(&s), full);
}

#[test]
fn a_drone_keeps_its_gate_and_its_level() {
    let mut s = sg();
    s[sgi::MODE] = 0.0;
    s[sgi::RHYTHMIC] = 1.0;
    s[sgi::TICK_RATE] = 8.0;
    s[sgi::DUTY] = 0.25;
    s[sgi::CURVE] = 0.5;
    s[sgi::CONT_NOTE] = 1.0;
    let c = sg_to_source(&s);
    let v = src(&c);
    assert_eq!(enum_index(p::TRIGGER, v[p::TRIGGER]), Some(1), "Drone");
    assert_eq!(
        enum_index(p::DRONE_PITCH, v[p::DRONE_PITCH]),
        Some(1),
        "Keys"
    );
    assert_eq!(note_of(v[p::DRONE_NOTE]), 69);
    assert_eq!(v[p::GATE], 1.0);
    near(gate_hz(v[p::GATE_RATE]), 8.0, 1e-9);
    near(gate_duty(v[p::GATE_DUTY]), 0.25, 1e-12);
    assert_eq!(enum_index(p::GATE_SYNC, v[p::GATE_SYNC]), Some(0));
    // Le bourdon tient a 1 ; la porte lissee (un pole de 0,05 s) devient
    // une attaque et un relachement.
    near(v[p::SUSTAIN], 1.0, 0.0);
    near(time_s(v[p::ATTACK]), 0.275 * 0.5, 1e-12);
    near(time_s(v[p::RELEASE]), 0.4 * 0.5, 1e-12);
    // A la note 69 + 0 : la hauteur de l'oscillateur.
    near(cp_pitch(&v, 0), 0.0, 1e-9);
    assert!(lost(&c, "Drone"));
    // Sans porte : une attaque franche.
    s[sgi::RHYTHMIC] = 0.0;
    let v = src(&sg_to_source(&s));
    assert_eq!(v[p::GATE], 0.0);
    near(time_s(v[p::ATTACK]), 0.001, 1e-12);
}

#[test]
fn manual_trigger_plays_the_oscillator_pitch() {
    let mut s = sg();
    s[sgi::MIDI_MODE] = 0.0;
    s[sgi::FREQ[0]] = 330.0;
    let c = sg_to_source(&s);
    let v = src(&c);
    for l in 0..3 {
        assert_eq!(v[layer_x(l, x::FOLLOW)], 0.0, "couche {l}");
        assert_eq!(note_of(v[layer_x(l, x::BASE)]), 69);
    }
    // Base 69 + la hauteur : 330 Hz quelle que soit la touche.
    near(
        69.0 + cp_pitch(&v, 0),
        69.0 + 12.0 * (330.0f64 / 440.0).log2(),
        1e-9,
    );
    assert!(lost(&c, "Manual trigger"));
}

#[test]
fn pitch_fine_and_relative_oscillators_are_exact() {
    let mut s = sg();
    // OSC 1 : 5 demi-tons et 20 cents (la frequence porte deja les cents),
    // plus 1,5 demi-ton de Pitch Mod.
    s[sgi::FINE[0]] = 20.0;
    s[sgi::FREQ[0]] = 440.0 * ((5.0 + 0.2) / 12.0f64).exp2();
    s[sgi::PM[0]] = 1.5;
    // OSC 2 relatif : -30 demi-tons et 90 cents (sous les 24 de Pitch).
    s[sgi::ON[1]] = 1.0;
    s[sgi::REL[1]] = 1.0;
    s[sgi::SEMI[1]] = -30.0;
    s[sgi::CENTS[1]] = 90.0;
    // OSC 3 libre : 37 Hz (sous les -24 demi-tons de Pitch).
    s[sgi::ON[2]] = 1.0;
    s[sgi::FREQ[2]] = 37.0;
    let c = sg_to_source(&s);
    let v = src(&c);
    near(cp_pitch(&v, 0), 5.0 + 1.5 + 0.2, 1e-9);
    // OSC 2 : la note d'OSC 1 sans ses cents, -30, puis les cents d'OSC 1
    // et les siens.
    near(cp_pitch(&v, 1), 5.0 + 1.5 - 30.0 + 0.2 + 0.9, 1e-9);
    near(cp_pitch(&v, 2), 12.0 * (37.0f64 / 440.0).log2(), 1e-9);
    assert_eq!(pitch_st(v[layer_param(2, g::PITCH)]), -24.0);
    assert!(c.lost.is_empty(), "{:?}", c.lost);
}

#[test]
fn one_scale_snaps_the_layers_that_had_it() {
    let mut s = sg();
    s[sgi::SCALE[0]] = 2.0;
    s[sgi::ROOT[0]] = 2.0;
    s[sgi::FINE[0]] = 20.0;
    s[sgi::FREQ[0]] = 440.0 * ((5.0 + 0.2) / 12.0f64).exp2();
    s[sgi::ON[1]] = 1.0;
    s[sgi::SCALE[1]] = 3.0;
    s[sgi::ON[2]] = 1.0;
    s[sgi::SCALE[2]] = 2.0;
    s[sgi::ROOT[2]] = 2.0;
    let c = sg_to_source(&s);
    let v = src(&c);
    assert_eq!(enum_index(p::SCALE, v[p::SCALE]), Some(2), "Major");
    assert_eq!(enum_index(p::SCALE_ROOT, v[p::SCALE_ROOT]), Some(2), "D");
    assert_eq!([0, 1, 2].map(|l| v[layer_x(l, x::SNAP)]), [1.0, 0.0, 1.0]);
    // Calee : la hauteur avant le calage en Pitch (+ Pitch Mod), les cents
    // apres, en Fine.
    assert_eq!(pitch_st(v[p::PITCH]), 5.0);
    near(pitch_mod_st(v[layer_x(0, x::PITCH_MOD)]), 0.0, 1e-9);
    near(fine_ct(v[layer_x(0, x::FINE)]), 20.0, 1e-9);
    assert!(lost(&c, "OSC 2 scale"));
    assert!(!lost(&c, "OSC 3 scale"));
}

#[test]
fn fm_pan_width_and_noise() {
    let mut s = sg();
    s[sgi::OSC1_FM] = 0.5;
    s[sgi::PAN[1]] = -0.4;
    s[sgi::WIDTH[0]] = 30.0;
    s[sgi::WAVE[2]] = 4.0;
    s[sgi::COLOR[2]] = 1.0;
    s[sgi::ON[2]] = 1.0;
    s[sgi::WIDTH[2]] = 0.0;
    let c = sg_to_source(&s);
    let v = src(&c);
    // Le meme index de FM, une fois le gain du modulateur de CP Source
    // compte (1,4 / sqrt(2)).
    let gain = 1.4 * 0.5f64.sqrt();
    near(
        fm_turns(0, v[layer_x(0, x::FM)]) * gain,
        0.5 * 0.5 * 1.5,
        1e-12,
    );
    near(2.0 * v[layer_x(1, x::PAN)] - 1.0, -0.4, 1e-12);
    // La largeur de 30 cents : 2 voix a +-30 cents, ecartees a fond.
    assert_eq!(unison_of(v[layer_param(0, g::VOICES)]), 2);
    near(v[layer_param(0, g::DETUNE)] * 0.5 * 100.0, 30.0, 1e-9);
    near(v[layer_x(0, x::SPREAD)], 1.0, 0.0);
    // Sans largeur : une voix.
    assert_eq!(unison_of(v[layer_param(2, g::VOICES)]), 1);
    // Le bruit sombre (couleur 1) : tout bruit, le plus sombre.
    near(v[layer_x(2, x::NOISE)], 1.0, 0.0);
    near(v[layer_x(2, x::COLOR)], 0.0, 0.0);
    // Une largeur de 80 cents : bornee a 50.
    s[sgi::WIDTH[0]] = 80.0;
    let c = sg_to_source(&s);
    near(src(&c)[layer_param(0, g::DETUNE)], 1.0, 0.0);
    assert!(lost(&c, "OSC 1 width"));
}

#[test]
fn filter_level_click_and_the_rest() {
    let mut s = sg();
    s[sgi::FILT_TYPE] = 3.0;
    s[sgi::RES] = 0.4;
    s[sgi::FILT_ENV] = 0.5;
    s[sgi::FILT_KEY] = 0.75;
    s[sgi::FILT_VEL] = -0.5;
    s[sgi::AMPLITUDE] = 0.25;
    s[sgi::WAVE[0]] = 5.0;
    s[sgi::VOL[0]] = 0.6;
    s[sgi::POLY] = 5.0;
    s[sgi::GLIDE] = 0.5;
    s[sgi::RETRIG] = 1.0;
    s[sgi::ANTIALIAS] = 1.0;
    s[sgi::AUTO_GAIN] = 1.0;
    s[sgi::LEGATO] = 0.0;
    s[sgi::VEL_AMP] = 0.3;
    let c = sg_to_source(&s);
    let v = src(&c);
    assert_eq!(enum_index(p::FILTER_TYPE, v[p::FILTER_TYPE]), Some(3), "HP");
    near(v[p::RESO], 0.4, 0.0);
    // 0,5 x 6 octaves = Env x 0,5 x log2(1000).
    near(v[p::ENV] * 0.5 * 1000f64.log2(), 3.0, 1e-9);
    near(v[p::KEY_TRACK], 0.75, 0.0);
    near(2.0 * v[p::VEL_CUTOFF] - 1.0, -0.5, 1e-12);
    // Le gain : vol x amplitude = A Level x 0,98995 x Level / 2.
    near(
        v[p::A_LEVEL] * 1.4 * 0.5f64.sqrt() * v[p::LEVEL] * 0.5,
        0.0,
        0.0,
    );
    near(1.4 * 0.5f64.sqrt() * v[p::LEVEL] * 0.5, 0.25, 1e-12);
    // Le clic : celui de CP Source, a son volume ; la couche se tait.
    near(v[p::CLICK], 0.6, 0.0);
    assert_eq!(poly_of(v[p::POLY]), 5);
    near(dh_s(v[p::GLIDE]), 0.5, 1e-12);
    assert_eq!(enum_index(p::PHASE, v[p::PHASE]), Some(1), "Reset");
    assert_eq!(enum_index(p::ANTI_ALIAS, v[p::ANTI_ALIAS]), Some(1));
    assert_eq!((v[p::AUTO_GAIN], v[p::LEGATO]), (1.0, 0.0));
    near(v[p::VEL_AMP], 0.3, 0.0);
    assert!(lost(&c, "Vel to Amp"));
    // Une enveloppe de filtre negative, ou trop grande.
    s[sgi::FILT_ENV] = -0.3;
    let c = sg_to_source(&s);
    assert_eq!(src(&c)[p::ENV], 0.0);
    assert!(lost(&c, "negative"));
    s[sgi::FILT_ENV] = 1.0;
    let c = sg_to_source(&s);
    assert_eq!(src(&c)[p::ENV], 1.0);
    assert!(lost(&c, "capped"));
    // Une amplitude trop forte pour Level.
    s[sgi::AMPLITUDE] = 1.0;
    assert!(lost(&sg_to_source(&s), "Master Amp"));
}

#[test]
fn envelopes_two_to_four_keep_their_law() {
    let mut s = sg();
    // ENV 2 libre.
    s[sgi::env_delay(0)] = 0.05;
    s[sgi::env_attack(0)] = 0.3;
    s[sgi::env_hold(0)] = 0.1;
    s[sgi::env_decay(0)] = 0.5;
    s[sgi::env_sustain(0)] = 0.4;
    s[sgi::env_release(0)] = 1.0;
    // ENV 3 calee au 1/8 : A 4 pas, D 5 pas (4 en t/4), R 8 pas (6,4 :
    // arrondi), retard 2 pas.
    s[sgi::env_sync(1)] = 2.0;
    s[sgi::env_attack(1)] = 0.5;
    s[sgi::env_decay(1)] = 0.625;
    s[sgi::env_release(1)] = 2.5;
    s[sgi::env_delay(1)] = 0.25;
    // ENV 4 calee au 1/32 (rang 7 du Sound Gen).
    s[sgi::env_sync(2)] = 7.0;
    let c = sg_to_source(&s);
    let e2 = |k| nt(&c, 1, k);
    near(e2(notes::E_DELAY), 0.05, 0.0);
    near(e2(notes::E_ATTACK), 0.3, 0.0);
    near(e2(notes::E_HOLD), 0.1, 0.0);
    near(e2(notes::E_DECAY), 0.4, 1e-12);
    near(e2(notes::E_SUSTAIN), 0.4, 0.0);
    near(e2(notes::E_RELEASE), 0.8, 1e-12);
    assert_eq!(e2(notes::E_SYNC), 0.0);
    // Les pas que le JSFX Notes relira (round(16 v), v le temps normalise).
    let steps = |t: f64, dh: bool| (16.0 * if dh { dh_v(t) } else { time_v(t) }).round();
    let e3 = |k| nt(&c, 2, k);
    assert_eq!(e3(notes::E_SYNC), 3.0, "1/8");
    assert_eq!(AMP_SYNC_NAMES[3], "1/8");
    assert_eq!(steps(e3(notes::E_ATTACK), false), 4.0);
    assert_eq!(steps(e3(notes::E_DECAY), false), 4.0);
    assert_eq!(steps(e3(notes::E_RELEASE), false), 6.0);
    assert_eq!(steps(e3(notes::E_DELAY), true), 2.0);
    assert!(lost(&c, "ENV 3: synced"));
    assert_eq!(nt(&c, 3, notes::E_SYNC), 1.0, "1/32");
    assert_eq!(AMP_SYNC_NAMES[1], "1/32");
    assert!(!lost(&c, "ENV 2"));
    // Chacune reglee loin de son defaut : une forme, meme sans lien.
    assert_eq!(c.tuned, [true; 3]);
    // Dans les bornes des enveloppes d'avant.
    for n in 1..4 {
        for k in 0..notes::E_OUT {
            let (lo, hi) = notes::ENV_RANGE[k];
            let val = nt(&c, n, k);
            assert!((lo..=hi).contains(&val), "ENV {} {k} = {val}", n + 1);
        }
    }
    // Un seul reglage change suffit (la synchro d'ENV 4, ici) ; les autres
    // restent a leur defaut.
    let mut s = sg();
    s[sgi::env_sync(2)] = 1.0;
    assert_eq!(sg_to_source(&s).tuned, [false, false, true]);
}

#[test]
fn a_synced_amp_keeps_its_divisions() {
    let mut s = sg();
    s[sgi::ENV1_SYNC] = 1.0;
    s[sgi::ATTACK] = 0.5;
    s[sgi::DECAY] = 0.625;
    s[sgi::RELEASE] = 1.5625;
    s[sgi::ENV1_DELAY] = 0.125;
    let c = sg_to_source(&s);
    let v = src(&c);
    assert_eq!(enum_index(p::AMP_SYNC, v[p::AMP_SYNC]), Some(2), "1/16");
    assert_eq!(cp_source::env_steps(v[p::ATTACK], 1), 4);
    assert_eq!(cp_source::env_steps(v[p::DECAY], 1), 4);
    assert_eq!(cp_source::env_steps(v[p::RELEASE], 1), 4);
    assert_eq!(cp_source::env_steps(v[p::AMP_DELAY], 0), 1);
    assert!(c.lost.is_empty(), "{:?}", c.lost);
    // ENV 1 (l'ampli, que sa forme suit) : les memes pas.
    assert_eq!(nt(&c, 0, notes::E_SYNC), 2.0);
    assert_eq!((16.0 * time_v(nt(&c, 0, notes::E_ATTACK))).round(), 4.0);
    // L'ADSR coupee : une porte franche.
    s[sgi::USE_ADSR] = 0.0;
    let v = src(&sg_to_source(&s));
    assert_eq!(
        [v[p::ATTACK], v[p::DECAY], v[p::SUSTAIN], v[p::RELEASE]],
        [0.0, 0.0, 1.0, 0.0]
    );
    assert_eq!(enum_index(p::AMP_SYNC, v[p::AMP_SYNC]), Some(0));
    assert_eq!(SYNC_MAP, [0, 2, 3, 4, 5, 6, 7, 1]);
}

#[test]
fn the_sample_region_starts_where_the_sound_gen_started() {
    let mut s = sg();
    s[sgi::SMP[0]] = 1.0;
    s[sgi::SMP_ROOT] = 48.0;
    s[sgi::SMP_RS] = 0.2;
    s[sgi::SMP_RE] = 0.8;
    s[sgi::SMP_START] = 0.5;
    s[sgi::SMP_LOOP] = 1.0;
    s[sgi::SMP_LS] = 0.6;
    s[sgi::SMP_LE] = 0.9;
    s[sgi::SMP_XF] = 125.0;
    let c = sg_to_source(&s);
    let v = src(&c);
    assert_eq!(Mode::of(v[p::MODE]), Mode::Sample);
    assert_eq!(note_of(v[layer_x(0, x::BASE)]), 48);
    near(v[p::START], 0.5, 1e-12);
    near(v[p::LENGTH], 0.3, 1e-12);
    assert_eq!(v[p::LOOP], 1.0);
    // La boucle aux memes places du fichier : 0,56..0,74.
    near(0.5 + v[layer_x(0, x::LOOP_START)] * 0.3, 0.56, 1e-12);
    near(0.5 + v[layer_x(0, x::LOOP_END)] * 0.3, 0.74, 1e-12);
    near(cp_source::xfade_ms(v[layer_x(0, x::XFADE)]), 125.0, 1e-9);
    assert!(c.lost.is_empty(), "{:?}", c.lost);
    // OSC 2 ne joue pas le sample.
    assert_eq!(Mode::of(v[layer_param(1, g::MODE)]), Mode::Osc);
    // A l'envers : la plage finit la ou le Sound Gen partait ; une boucle
    // avant le depart se coupe.
    s[sgi::SMP_REV] = 1.0;
    s[sgi::SMP_LS] = 0.1;
    let c = sg_to_source(&s);
    let v = src(&c);
    near(v[p::START], 0.2, 1e-12);
    near(v[p::LENGTH], 0.3, 1e-12);
    assert_eq!(v[layer_x(0, x::REVERSE)], 1.0);
    s[sgi::SMP_REV] = 0.0;
    assert!(lost(&sg_to_source(&s), "Sample loop"));
}

#[test]
fn modulated_knobs_find_their_place_and_depth() {
    use Target::{Drop, Source};
    // PITCH : sur Pitch Mod, la meme excursion en demi-tons.
    for l in 0..3 {
        assert_eq!(
            sg_param_target(sgi::PM[l]),
            Source(layer_x(l, x::PITCH_MOD))
        );
        assert_eq!(
            sg_param_target(sgi::FREQ[l]),
            Source(layer_x(l, x::PITCH_MOD))
        );
        assert_eq!(sg_param_target(sgi::FINE[l]), Source(layer_x(l, x::FINE)));
        assert_eq!(sg_param_target(sgi::PAN[l]), Source(layer_x(l, x::PAN)));
        assert_eq!(
            sg_param_target(sgi::VOL[l]),
            Source(layer_param(l, g::LEVEL))
        );
        assert_eq!(sg_param_target(sgi::WAVE[l]), Drop);
    }
    let pm = sg_depth_scale(sgi::PM[0]);
    near(pitch_mod_st(0.5 + 0.1 * pm), 0.1 * 127.0, 1e-9);
    let fq = sg_depth_scale(sgi::FREQ[1]);
    near(
        pitch_mod_st(0.5 + 0.1 * fq),
        0.1 * 12.0 * 1000f64.log2(),
        1e-9,
    );
    near(
        fine_ct(0.5 + 0.1 * sg_depth_scale(sgi::FINE[2])),
        0.1 * 100.0,
        1e-9,
    );
    assert_eq!(
        sg_param_target(sgi::SEMI[1]),
        Source(layer_x(1, x::PITCH_MOD))
    );
    assert_eq!(sg_param_target(sgi::CENTS[2]), Source(layer_x(2, x::FINE)));
    assert_eq!(sg_param_target(sgi::ON[0]), Drop);
    assert_eq!(sg_param_target(sgi::ON[1]), Source(p::B_ON));
    // La coupure, la porte, le glide, le retard : la meme loi, 1.
    for (i, to) in [
        (sgi::CUTOFF, p::CUTOFF),
        (sgi::TICK_RATE, p::GATE_RATE),
        (sgi::DUTY, p::GATE_DUTY),
        (sgi::GLIDE, p::GLIDE),
        (sgi::ENV1_DELAY, p::AMP_DELAY),
        (sgi::SUSTAIN, p::SUSTAIN),
    ] {
        assert_eq!(sg_param_target(i), Source(to), "{i}");
        assert_eq!(sg_depth_scale(i), 1.0, "{i}");
    }
    assert_eq!(sg_param_target(sgi::AMPLITUDE), Source(p::LEVEL));
    near(
        sg_depth_scale(sgi::AMPLITUDE) * 0.1 * 0.5 * 1.4 * 0.5f64.sqrt(),
        0.1,
        1e-12,
    );
    assert_eq!(sg_param_target(sgi::POLY), Source(p::POLY));
    near(sg_depth_scale(sgi::POLY), 7.0 / 15.0, 0.0);
    // ENV 2-4 : leurs temps ne vont nulle part (leur forme les dessine),
    // dits par leur enveloppe ; les sorties, les gestes, les sorties de
    // mesure : nulle part non plus.
    for j in 0..3 {
        for i in [
            sgi::env_delay(j),
            sgi::env_attack(j),
            sgi::env_hold(j),
            sgi::env_decay(j),
            sgi::env_sustain(j),
            sgi::env_release(j),
            sgi::env_sync(j),
        ] {
            assert_eq!(sg_param_target(i), Drop, "{i}");
            assert_eq!(sg_env_of(i), Some(j as u8 + 2), "{i}");
        }
    }
    assert_eq!(sg_env_of(sgi::ATTACK), None);
    assert_eq!(sg_env_of(63), None, "la sortie d'ENV 2");
    for i in [
        31,
        52,
        63,
        68,
        73,
        16,
        55,
        56,
        57,
        sgi::env_sync(1),
        sgi::ENV1_SYNC,
        98,
        120,
        146,
    ] {
        assert_eq!(sg_param_target(i), Drop, "{i}");
    }
    // Tout ce qui va quelque part est menable.
    for i in 0..SG_COUNT {
        match sg_param_target(i) {
            Source(t) => assert!(cp_source::is_modulable(t), "{i} -> {t}"),
            Drop => {}
        }
    }
}

// ---------------------------------------------------------------------------
// Les tables contre les vrais JSFX.

/// Les lignes `sliderN:nom=defaut<min,max,pas{...}>libelle` d'un JSFX, par
/// indice (0 d'abord) : (nom, defaut, min, max, libelle, course en texte).
type Slider = (String, f64, f64, f64, String, String);

fn sliders(file: &str) -> Vec<Slider> {
    let path = format!(
        "{}/../cp_module/src/fxc_jsfx/{file}",
        env!("CARGO_MANIFEST_DIR")
    );
    let src = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let mut out = Vec::new();
    for line in src.lines() {
        let Some(rest) = line.strip_prefix("slider") else {
            continue;
        };
        let Some((num, def)) = rest.split_once(':') else {
            continue;
        };
        let Ok(n) = num.parse::<usize>() else {
            continue;
        };
        let (name, rest) = def.split_once('=').unwrap();
        let (dv, rest) = rest.split_once('<').unwrap();
        let (range, label) = rest.split_once('>').unwrap();
        let mut r = range.split(',');
        let lo: f64 = r.next().unwrap().parse().unwrap();
        let hi: f64 = r.next().unwrap().parse().unwrap();
        assert_eq!(n, out.len() + 1, "{file} : slider{n} hors de son rang");
        out.push((
            name.to_string(),
            dv.parse().unwrap(),
            lo,
            hi,
            label.to_string(),
            range.to_string(),
        ));
    }
    out
}

#[test]
fn the_sound_gen_table_is_the_jsfx() {
    let sl = sliders("FX Constellation - Sound Generator.jsfx");
    assert_eq!(sl.len(), SG_COUNT);
    for (i, s) in sl.iter().enumerate() {
        assert_eq!(SG_DEFAULTS[i], s.1, "defaut de {} ({i})", s.0);
    }
    let name = |i: usize| sl[i].0.as_str();
    for l in 0..3 {
        let o = l + 1;
        assert_eq!(name(sgi::WAVE[l]), format!("osc{o}_wave"));
        assert_eq!(name(sgi::FREQ[l]), format!("osc{o}_freq"));
        assert_eq!(name(sgi::WIDTH[l]), format!("osc{o}_width"));
        assert_eq!(name(sgi::COLOR[l]), format!("osc{o}_color"));
        assert_eq!(name(sgi::ON[l]), format!("osc{o}_on"));
        assert_eq!(name(sgi::VOL[l]), format!("osc{o}_vol"));
        assert_eq!(name(sgi::PAN[l]), format!("osc{o}_pan"));
        assert_eq!(name(sgi::PM[l]), format!("osc{o}_pm"));
        assert_eq!(name(sgi::FINE[l]), format!("osc{o}_fine"));
        assert_eq!(name(sgi::SCALE[l]), format!("osc{o}_scale"));
        assert_eq!(name(sgi::ROOT[l]), format!("osc{o}_root"));
        assert_eq!(name(sgi::SMP[l]), format!("osc{o}_smp"));
        if l > 0 {
            assert_eq!(name(sgi::REL[l]), format!("osc{o}_rel"));
            assert_eq!(name(sgi::SEMI[l]), format!("osc{o}_semi"));
            assert_eq!(name(sgi::CENTS[l]), format!("osc{o}_cents"));
        }
    }
    for j in 0..3 {
        let e = j + 2;
        assert_eq!(name(sgi::env_attack(j)), format!("env{e}_attack"));
        assert_eq!(name(sgi::env_decay(j)), format!("env{e}_decay"));
        assert_eq!(name(sgi::env_sustain(j)), format!("env{e}_sustain"));
        assert_eq!(name(sgi::env_release(j)), format!("env{e}_release"));
        assert_eq!(name(sgi::env_delay(j)), format!("env{e}_delay"));
        assert_eq!(name(sgi::env_hold(j)), format!("env{e}_hold"));
        assert_eq!(name(sgi::env_sync(j)), format!("env{e}_sync"));
    }
    for (i, n) in [
        (sgi::MODE, "mode"),
        (sgi::AMPLITUDE, "amplitude"),
        (sgi::RHYTHMIC, "rhythmic"),
        (sgi::TICK_RATE, "tick_rate"),
        (sgi::DUTY, "duty_cycle"),
        (sgi::CURVE, "rhythmic_curve"),
        (sgi::USE_ADSR, "use_adsr"),
        (sgi::ATTACK, "attack"),
        (sgi::DECAY, "decay"),
        (sgi::SUSTAIN, "sustain"),
        (sgi::RELEASE, "release"),
        (sgi::MIDI_MODE, "midi_mode"),
        (sgi::FILT_TYPE, "filt_type"),
        (sgi::CUTOFF, "filt_cutoff"),
        (sgi::RES, "filt_res"),
        (sgi::FILT_ENV, "filt_env"),
        (sgi::FILT_KEY, "filt_key"),
        (sgi::FILT_VEL, "filt_vel"),
        (sgi::GLIDE, "glide"),
        (sgi::VEL_AMP, "vel_amp"),
        (sgi::RETRIG, "retrig"),
        (sgi::ANTIALIAS, "antialias"),
        (sgi::AUTO_GAIN, "auto_gain"),
        (sgi::LEGATO, "legato"),
        (sgi::POLY, "poly"),
        (sgi::CONT_NOTE, "cont_note"),
        (sgi::ENV1_DELAY, "env1_delay"),
        (sgi::ENV1_HOLD, "env1_hold"),
        (sgi::ENV1_SYNC, "env1_sync"),
        (sgi::OSC1_FM, "osc1_fm"),
        (sgi::SMP_ROOT, "smp_root"),
        (sgi::SMP_RS, "smp_rs"),
        (sgi::SMP_RE, "smp_re"),
        (sgi::SMP_START, "smp_start"),
        (sgi::SMP_LOOP, "smp_loop"),
        (sgi::SMP_LS, "smp_ls"),
        (sgi::SMP_LE, "smp_le"),
        (sgi::SMP_XF, "smp_xf"),
        (sgi::SMP_REV, "smp_rev"),
    ] {
        assert_eq!(name(i), n, "{i}");
    }
    // Les sorties des enveloppes que l'ancien plan lisait.
    assert_eq!(
        crate::slots::sg::ENV_OUT.map(|i| name(i).to_string()),
        ["env_out", "env2_out", "env3_out", "env4_out"].map(String::from)
    );
}

#[test]
fn the_notes_jsfx_has_the_contract_layout() {
    let sl = sliders("FX Constellation - Notes.jsfx");
    assert_eq!(sl.len(), notes::COUNT);
    assert_eq!(notes::COUNT, notes::COUNT_ENV);
    assert_eq!(sl[notes::KGATE].0, "ns_kgate");
    let fields = [
        "Delay (s)",
        "Attack (s)",
        "Hold (s)",
        "Decay (s)",
        "Sustain",
        "Release (s)",
        "Sync",
        "Out (mod source)",
    ];
    for n in 0..4 {
        assert_eq!(notes::ENV_OUT[n], notes::env_p(n, notes::E_OUT));
        for (k, f) in fields.iter().enumerate() {
            let s = &sl[notes::env_p(n, k)];
            let hidden = k == notes::E_OUT;
            let label = format!("{}ENV {} {f}", if hidden { "-" } else { "" }, n + 1);
            assert!(s.4.ends_with(&label), "{} : {}", s.4, label);
            assert_eq!((s.2, s.3), notes::ENV_RANGE[k], "{label}");
            assert_eq!(notes::env_of(notes::env_p(n, k)), Some((n, k)));
            assert_eq!(notes::is_env_setting(notes::env_p(n, k)), !hidden);
        }
        // La synchro : les cases de l'ampli de CP Source.
        let sync = &sl[notes::env_p(n, notes::E_SYNC)].5;
        assert!(
            sync.ends_with(&format!("{{{}}}", AMP_SYNC_NAMES.join(","))),
            "{sync}"
        );
    }
    assert_eq!(notes::env_of(notes::ENV_BASE - 1), None);
    assert_eq!(notes::env_of(notes::COUNT_ENV), None);
    let def = |n: usize, k: usize| sl[notes::env_p(n, k)].1;
    // ENV 1 : l'ampli de CP Source par defaut.
    for (i, val) in amp_mirror(&defaults()) {
        let (n, k) = notes::env_of(i).unwrap();
        near(def(n, k), val, 1e-12);
    }
    // ENV 2 pluck, ENV 3 swell, ENV 4 l'ADSR par defaut du Sound Gen.
    assert_eq!(
        [1, 2, 3].map(|n| [
            notes::E_ATTACK,
            notes::E_DECAY,
            notes::E_SUSTAIN,
            notes::E_RELEASE
        ]
        .map(|k| def(n, k))),
        [
            [0.001, 0.4, 0.0, 0.3],
            [0.8, 1.0, 1.0, 1.0],
            [
                SG_DEFAULTS[sgi::ATTACK],
                SG_DEFAULTS[sgi::DECAY],
                SG_DEFAULTS[sgi::SUSTAIN],
                SG_DEFAULTS[sgi::RELEASE]
            ],
        ]
    );
    // Le parc garde les reglages des notes puis ceux des enveloppes, jamais
    // une sortie ; une liste d'avant (6 valeurs) se relit telle quelle.
    let parked: Vec<usize> = (0..notes::PARK_LEN).filter_map(notes::parked).collect();
    assert_eq!(parked.len(), notes::PARK_LEN);
    assert_eq!(&parked[..6], &[4, 5, 6, 7, 8, 9]);
    assert!(parked[6..].iter().all(|&i| notes::is_env_setting(i)));
    assert_eq!(parked[6..].len(), 28);
    assert_eq!(notes::parked(notes::PARK_LEN), None);
}

#[test]
fn the_keys_jsfx_has_the_contract_layout() {
    let sl = sliders("FX Constellation - Keys.jsfx");
    assert_eq!(sl.len(), kbd::COUNT);
    let label = |i: usize| sl[i].4.as_str();
    assert!(label(kbd::NOTE).starts_with('-') && sl[kbd::NOTE].3 == 127.0);
    assert!(label(kbd::GATE).starts_with('-') && sl[kbd::GATE].3 == 1.0);
    assert!(label(kbd::VEL).starts_with('-') && (sl[kbd::VEL].2, sl[kbd::VEL].3) == (1.0, 127.0));
    assert!(!label(kbd::CHAN).starts_with('-'));
    assert_eq!(
        (sl[kbd::CHAN].1, sl[kbd::CHAN].2, sl[kbd::CHAN].3),
        (1.0, 1.0, 16.0)
    );
    assert_eq!(kbd::ADD, format!("JS:{}.jsfx", kbd::NAME));
}

// ---------------------------------------------------------------------------
// La conversion dans le module : le sample, le modele, les snapshots.

#[test]
fn the_sample_path_comes_back_from_the_serialized_data() {
    use crate::convert::sg_sample_path;
    let path = "C:\\Sons\\Pad ünï.wav";
    // Ce que REAPER range : le drapeau, puis un code par caractere, en
    // flottants de 32 bits, 1024 valeurs, fini par 0.
    let f32s: Vec<u8> = std::iter::once(1.0f32)
        .chain(path.chars().map(|c| c as u32 as f32))
        .chain(std::iter::repeat_n(0.0, 1024 - path.chars().count()))
        .flat_map(|v| v.to_le_bytes())
        .collect();
    assert_eq!(sg_sample_path(&f32s).as_deref(), Some(path));
    // Lu en 64 bits si la lecture en 32 ne tient pas.
    let f64s: Vec<u8> = std::iter::once(1.0f64)
        .chain(path.chars().map(|c| c as u32 as f64))
        .chain([0.0])
        .flat_map(|v| v.to_le_bytes())
        .collect();
    assert_eq!(sg_sample_path(&f64s).as_deref(), Some(path));
    // Aucun chemin : le drapeau a 0, ou rien.
    let none: Vec<u8> = [0.0f32, 65.0, 0.0]
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .collect();
    assert_eq!(sg_sample_path(&none), None);
    assert_eq!(sg_sample_path(&[]), None);
    // Le meme chemin, passe par le base 64 du bloc `<JS_SER` d'une chaine.
    let b64 = {
        const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut s = String::new();
        for c in f32s.chunks(3) {
            let n = c
                .iter()
                .enumerate()
                .fold(0u32, |a, (i, b)| a | (*b as u32) << (16 - 8 * i));
            for k in 0..=c.len() {
                s.push(A[((n >> (18 - 6 * k)) & 63) as usize] as char);
            }
            for _ in c.len()..3 {
                s.push('=');
            }
        }
        s
    };
    let chain: Vec<String> = [
        "BYPASS 0 0 0",
        "<JS \"FX Constellation - Sound Generator.jsfx\" \"\"",
        "1 0 440",
        ">",
        "<JS_SER",
    ]
    .iter()
    .map(|s| s.to_string())
    .chain(
        b64.as_bytes()
            .chunks(128)
            .map(|c| String::from_utf8_lossy(c).into_owned()),
    )
    .chain(
        [">", "FLOATPOS 0 0 0 0", "FXID {SG}", "WAK 0 0"]
            .iter()
            .map(|s| s.to_string()),
    )
    .collect();
    let ser = crate::chain::js_ser(&chain, "{SG}").unwrap();
    assert_eq!(sg_sample_path(&ser).as_deref(), Some(path));
}

#[test]
fn a_modulated_knob_carries_its_depths_and_takes_the_converted_base() {
    use crate::convert::sg_remap_state;
    use crate::model::{PState, Src};
    let mut ps = PState {
        sel: true,
        base: 0.3,
        range: 0.2,
        inv: true,
        x: false,
        y: false,
        srcs: vec![Src::new(1, 0.0), Src::new(2, 0.5)],
    };
    ps.srcs[1].pol = Some(crate::slots::Pol::Bi);
    // Le decalage de hauteur : 127 demi-tons de course contre 96.
    let k = sg_depth_scale(sgi::PM[0]);
    let out = sg_remap_state(&ps, sgi::PM[0], 0.61);
    near(out.base, 0.61, 0.0);
    near(out.range, 0.2 * k, 1e-12);
    assert!(out.inv);
    near(out.srcs[1].depth, (0.5 * k).min(1.0), 1e-12);
    assert_eq!(out.srcs[1].pol, Some(crate::slots::Pol::Bi));
    // Borne a +-1.
    ps.range = 0.9;
    let out = sg_remap_state(&ps, sgi::FREQ[0], 0.5);
    let kf = sg_depth_scale(sgi::FREQ[0]);
    assert!(kf > 1.0 / 0.9);
    near(out.range, 1.0, 0.0);
    // La couleur du bruit s'inverse : la portee change de signe.
    ps.range = 0.4;
    ps.inv = false;
    let out = sg_remap_state(&ps, sgi::COLOR[0], 0.5);
    near(out.range, 0.2, 1e-12);
    assert!(out.inv);
}

#[test]
fn the_model_of_a_converted_track_follows_cp_source() {
    use crate::convert::{Remapped, remap_sg_model};
    use crate::model::{PState, Src, pkey};
    use std::collections::BTreeMap;
    let led = |slot: i32, range: f64| PState {
        sel: true,
        base: 0.4,
        range,
        inv: false,
        x: false,
        y: false,
        srcs: vec![Src::new(slot, 0.0)],
    };
    let mut m: BTreeMap<String, PState> = BTreeMap::new();
    // La coupure (LFO 1), la frequence et le decalage d'OSC 1 (deux liens
    // vers Pitch Mod), l'attaque d'ENV 2 (nulle part : sa forme la
    // dessine), une forme d'onde (nulle part), un reglage suivi sans source
    // (oublie), un effet de l'utilisateur (intouche).
    m.insert(pkey("{G}", sgi::CUTOFF), led(1, 0.3));
    m.insert(pkey("{G}", sgi::FREQ[0]), led(2, 0.1));
    m.insert(pkey("{G}", sgi::PM[0]), led(3, 0.2));
    m.insert(pkey("{G}", sgi::env_attack(0)), led(4, 0.5));
    m.insert(pkey("{G}", sgi::WAVE[1]), led(5, 0.5));
    m.insert(
        pkey("{G}", sgi::RES),
        PState {
            sel: true,
            ..PState::default()
        },
    );
    m.insert(pkey("{G}", sgi::DUTY), PState::default());
    m.insert(pkey("{U}", 3), led(6, 0.5));
    let base = |t: Target| match t {
        Target::Source(j) if j == p::CUTOFF => 0.66,
        _ => 0.5,
    };
    let r = remap_sg_model(&mut m, "{G}", "{S}", &base);
    // RES : suivi par le pad (x et y par defaut) : porte lui aussi.
    assert_eq!(
        r,
        Remapped {
            moved: 4,
            dropped: 2,
            env_times: [true, false, false],
        }
    );
    assert!(m.keys().all(|k| !k.starts_with("{G}")));
    let cut = &m[&pkey("{S}", p::CUTOFF)];
    near(cut.base, 0.66, 0.0);
    near(cut.range, 0.3, 1e-12);
    assert_eq!(cut.srcs[0].slot, 1);
    // Deux liens sur Pitch Mod : le premier (la frequence) garde sa base,
    // la source du second s'ajoute, a son echelle.
    let pm = &m[&pkey("{S}", layer_x(0, x::PITCH_MOD))];
    let slots: Vec<i32> = pm.srcs.iter().map(|s| s.slot).collect();
    assert_eq!(slots, vec![2, 3]);
    near(pm.range, 0.1 * sg_depth_scale(sgi::FREQ[0]), 1e-12);
    near(pm.srcs[1].depth, 0.2 * sg_depth_scale(sgi::PM[0]), 1e-12);
    assert!(m.contains_key(&pkey("{S}", cp_source::p::RESO)));
    assert_eq!(m[&pkey("{U}", 3)].srcs[0].slot, 6);
    assert_eq!(m.len(), 4);
    // Le temps d'ENV 4 mene : perdu, dit par son enveloppe.
    let mut m2: BTreeMap<String, PState> = BTreeMap::new();
    m2.insert(pkey("{G}", sgi::env_decay(2)), led(1, 0.2));
    let r = remap_sg_model(&mut m2, "{G}", "{S}", &base);
    assert_eq!((r.dropped, r.env_times), (1, [false, false, true]));
    assert!(m2.is_empty());
}

#[test]
fn a_snapshot_of_the_sound_gen_lands_on_cp_source() {
    use crate::model::{PState, Src, Track, pkey};
    use crate::preset::{Internals, internal_capture, internal_restore_with};
    let led = PState {
        sel: true,
        base: 0.4,
        range: 0.25,
        inv: false,
        x: false,
        y: false,
        srcs: vec![Src::new(2, 0.0)],
    };
    let mut t = Track::default();
    t.params.insert(pkey("{G}", sgi::CUTOFF), led.clone());
    t.params
        .insert(pkey("{G}", sgi::env_release(1)), led.clone());
    t.params.insert(pkey("{G}", sgi::WAVE[0]), led.clone());
    let old = Internals {
        sg: Some("{G}".into()),
        ..Internals::default()
    };
    let int = internal_capture(&t, &old);
    assert_eq!(int.len(), 3);
    // Rappele sur une piste convertie : CP Source ; le temps d'ENV 3 ne
    // va nulle part (sa forme le dessine), meme avec un JSFX Notes.
    let here = Internals {
        source: Some("{S}".into()),
        notes: Some("{N}".into()),
        ..Internals::default()
    };
    let mut t2 = Track::default();
    let base = |kind: &str, j: usize| match (kind, j) {
        ("source", j) if j == p::CUTOFF => Some(0.7),
        _ => None,
    };
    internal_restore_with(&mut t2, &here, &int, &base);
    let cut = &t2.params[&pkey("{S}", p::CUTOFF)];
    near(cut.base, 0.7, 0.0);
    assert_eq!(cut.srcs[0].slot, 2);
    assert_eq!(t2.params.len(), 1);
    // Une piste qui garde son Sound Gen (contourne) : il reprend les siens.
    let both = Internals {
        sg: Some("{G2}".into()),
        source: Some("{S}".into()),
        ..Internals::default()
    };
    let mut t3 = Track::default();
    internal_restore_with(&mut t3, &both, &int, &base);
    assert_eq!(t3.params.len(), 3);
    assert!(t3.params.keys().all(|k| k.starts_with("{G2}")));
    // Les enveloppes du JSFX Notes se gardent par leur genre.
    let mut t4 = Track::default();
    t4.params
        .insert(pkey("{N}", notes::env_p(1, notes::E_DECAY)), led.clone());
    let int4 = internal_capture(&t4, &here);
    assert_eq!(
        int4.keys().cloned().collect::<Vec<_>>(),
        vec![("notes".to_string(), notes::env_p(1, notes::E_DECAY))]
    );
}

#[test]
fn an_envelope_knob_follows_the_cp_source_law() {
    use notes::{
        E_ATTACK, E_DECAY, E_DELAY, E_HOLD, E_RELEASE, E_SUSTAIN, E_SYNC, env_from_knob,
        env_from_norm, env_knob, env_norm, env_p,
    };
    for n in 0..4 {
        for k in [E_ATTACK, E_DECAY, E_RELEASE] {
            let pi = env_p(n, k);
            // Un temps court se regle : 10 ms ne tient pas dans le premier
            // centieme de la course.
            assert!(env_knob(pi, 0.010) > 0.1);
            near(env_knob(pi, time_s(0.37)), 0.37, 1e-12);
            near(env_from_knob(pi, 0.37), time_s(0.37), 1e-12);
            near(env_from_knob(pi, 0.0), 0.001, 1e-12);
            near(env_from_knob(pi, 1.0), 5.0, 1e-12);
        }
        for k in [E_DELAY, E_HOLD] {
            let pi = env_p(n, k);
            near(env_knob(pi, dh_s(0.6)), 0.6, 1e-12);
            near(env_from_knob(pi, 0.6), dh_s(0.6), 1e-12);
        }
        let s = env_p(n, E_SUSTAIN);
        near(env_knob(s, 0.7), 0.7, 1e-12);
        near(env_from_knob(s, 0.7), 0.7, 1e-12);
        let y = env_p(n, E_SYNC);
        near(env_knob(y, 7.0), 1.0, 1e-12);
        // Un lien parle la valeur normalisee de REAPER : lineaire.
        let a = env_p(n, E_ATTACK);
        near(env_norm(a, 0.001), 0.0, 1e-12);
        near(env_norm(a, 5.0), 1.0, 1e-12);
        near(env_from_norm(a, env_norm(a, 1.25)), 1.25, 1e-12);
    }
    // Hors du bloc des enveloppes : tel quel.
    near(env_knob(3, 0.25), 0.25, 0.0);
    let _ = (kbd::NOTE, AMP_SYNC_NAMES.len(), dh_v(0.0));
}

#[test]
fn the_envelopes_a_track_reads_become_shapes_with_their_exact_law() {
    use crate::convert::{sg_env_shapes, sg_envs};
    use crate::migrate::{CodeMap, env_shape};
    use crate::mods::{SlotMap, TrackMods};
    let mut s = sg();
    // ENV 3 reglee loin de son defaut.
    s[sgi::env_attack(1)] = 0.3;
    let c = sg_to_source(&s);
    // ENV 1 et ENV 2 lues par des liens, ENV 3 reglee : des formes ; ENV 4
    // a son defaut, sans lien : rien.
    let no_name = |_: i32| None;
    let envs = sg_envs(&c, &[3, 201, 202], &no_name);
    assert_eq!(envs.iter().map(|e| e.n).collect::<Vec<_>>(), vec![1, 2, 3]);
    assert!(envs[0].follow_amp && !envs[1].follow_amp && !envs[2].follow_amp);
    assert_eq!(
        (envs[0].env, envs[1].env, envs[2].env),
        (c.amp, c.envs[0], c.envs[1])
    );
    // Un nom d'avant la garde, meme sans lien.
    let named = |code: i32| (code == 204).then(|| "Swell".to_string());
    assert!(
        sg_envs(&c, &[], &named)
            .iter()
            .any(|e| e.n == 4 && e.name.as_deref() == Some("Swell"))
    );
    // Les formes : des slots libres (2 est allume, 1 a la piste), la loi
    // EXACTE de chaque enveloppe, une forme SUSTAIN allumee.
    let mut own = TrackMods::default();
    own.add_shape(1, cp_shape::Shape::default());
    let map = SlotMap::default();
    let res = sg_env_shapes(&envs, &CodeMap::default(), &own, &map, &[2], 4.0, 120.0);
    assert_eq!(
        res.write.iter().map(|w| w.0).collect::<Vec<_>>(),
        vec![3, 4, 5]
    );
    for (e, w) in envs.iter().zip(&res.write) {
        let law = env_shape(&e.env, 4.0, 120.0).shape;
        assert_eq!(law.mode, cp_shape::Mode::Sustain);
        assert!(w.1 == law && w.2, "ENV {}", e.n);
        let code = 300 + w.0 as i32;
        assert_eq!(res.own.shape(code), Some(&law));
        assert_eq!(res.codes.map(200 + e.n as i32), code);
    }
    let m3 = res.own.get(303).unwrap();
    assert!(m3.name == "ENV 1" && m3.follow_amp);
    assert_eq!(res.own.get(304).unwrap().name, "ENV 2");
    assert!(res.own.has(301) && res.approx.is_empty());
    // IDEMPOTENTE : refaite sur la piste convertie (sa table, ses formes),
    // les memes slots, rien de neuf ; une loi changee se reecrit a sa place.
    let mut s2 = s.clone();
    s2[sgi::env_attack(0)] = 0.5;
    let c2 = sg_to_source(&s2);
    let envs2 = sg_envs(&c2, &[3, 201, 202], &no_name);
    let again = sg_env_shapes(
        &envs2,
        &res.codes,
        &res.own,
        &map,
        &[2, 3, 4, 5],
        4.0,
        120.0,
    );
    assert_eq!(
        again.write.iter().map(|w| w.0).collect::<Vec<_>>(),
        vec![3, 4, 5]
    );
    assert_eq!(again.codes, res.codes);
    assert_eq!(again.own.list.len(), res.own.list.len());
    let law2 = env_shape(&c2.envs[0], 4.0, 120.0).shape;
    assert_eq!(again.own.shape(304), Some(&law2));
    assert_ne!(res.own.shape(304), Some(&law2));
    // Une forme que la piste ne tient plus : un slot libre, la table suit.
    let mut gone = res.own.clone();
    assert!(gone.remove(304));
    let re = sg_env_shapes(&envs, &res.codes, &gone, &map, &[2, 3, 4, 5], 4.0, 120.0);
    assert_eq!(
        re.write.iter().map(|w| w.0).collect::<Vec<_>>(),
        vec![3, 5, 6]
    );
    assert_eq!(re.codes.map(202), 306);
    let mut table = res.codes.clone();
    for &(a, b) in &re.codes.pairs {
        table.set(a, b);
    }
    assert_eq!(
        (table.map(201), table.map(202), table.map(203)),
        (303, 306, 305)
    );
    // Aucune enveloppe : rien.
    let none = sg_env_shapes(&[], &CodeMap::default(), &own, &map, &[], 4.0, 120.0);
    assert!(none.write.is_empty() && none.codes.pairs.is_empty() && none.own == own);
}

#[test]
fn a_converted_link_on_an_envelope_reads_its_shape() {
    use crate::migrate::CodeMap;
    use crate::model::{PState, Src, Track, pkey};
    use crate::slots::Pol;
    // ENV 2 sur ReaEQ (profondeur, polarite, un lien sur ce lien), ENV 3 sur
    // l'axe X du pad.
    let mut t = Track::default();
    let mut ps = PState {
        sel: true,
        ..PState::default()
    };
    let mut e2 = Src::new(202, -0.4);
    e2.pol = Some(Pol::Bi);
    e2.dmods.push(Src::new(203, 0.2));
    ps.srcs.push(e2);
    t.params.insert(pkey("{EQ}", 0), ps);
    t.pad.src_x = 203;
    let mut m = CodeMap::default();
    m.add(202, 304);
    m.add(203, 305);
    assert_eq!(m.apply(&mut t), 3);
    let l = &t.params[&pkey("{EQ}", 0)].srcs[0];
    assert_eq!((l.slot, l.depth, l.pol), (304, -0.4, Some(Pol::Bi)));
    assert_eq!((l.dmods[0].slot, l.dmods[0].depth), (305, 0.2));
    assert_eq!(t.pad.src_x, 305);
    // `set` remplace une paire perimee, `add` la garde.
    m.add(202, 309);
    assert_eq!(m.map(202), 304);
    m.set(202, 309);
    assert_eq!((m.map(202), m.pairs.len()), (309, 2));
    m.set(204, 310);
    assert_eq!(m.map(204), 310);
}

#[test]
fn a_preset_names_the_sources_it_and_its_snapshots_read() {
    use crate::model::{PState, Src};
    use crate::preset::{Preset, PresetFx, Snapshot, preset_sources};
    let led = |slot: i32| PState {
        sel: true,
        srcs: vec![Src::new(slot, 0.5)],
        ..PState::default()
    };
    let mut p = Preset::default();
    let mut f = PresetFx::default();
    let mut l = led(202);
    l.srcs[0].dmods.push(Src::new(5, 0.1));
    f.params.insert(0, ("Gain".into(), l));
    // Un parametre relache ne lit rien.
    f.params.insert(
        1,
        (
            "Freq".into(),
            PState {
                sel: false,
                ..led(204)
            },
        ),
    );
    p.fx.push(f);
    p.internal.insert(("sg".into(), sgi::CUTOFF), led(301));
    p.pad.src_y = 231;
    let mut snap = Snapshot::default();
    snap.params.insert("ReaEQ||Gain".into(), led(203));
    snap.pad.src_x = 201;
    p.snapshots.insert("A".into(), snap);
    assert_eq!(preset_sources(&p), vec![5, 201, 202, 203, 231, 301]);
    assert!(preset_sources(&Preset::default()).is_empty());
}
