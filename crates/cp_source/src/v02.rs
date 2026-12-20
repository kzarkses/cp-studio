//! LA v0.2, FIGEE (tests seulement) : le moteur tel qu'il etait le 20
//! decembre avant la v0.3, recopie operation par operation. Il sert d'oracle :
//! un patch v0.2 doit sonner pareil en v0.3 (memes hauteurs, meme niveau),
//! aux corrections voulues pres, et la v0.3 doit couter moins.
//!
//! Une seule correction voulue s'y choisit (`clean_drive`) : la saturation
//! neutre a zero, sans quoi aucun patch par defaut ne se compare. Et
//! `phase0` part de la phase nulle (le Phase = Reset de la v0.3) : deux rendus
//! alors comparables echantillon par echantillon.

use std::sync::Arc;

use crate::{
    LAYERS, MAX_GRAINS, MAX_UNISON, MAX_VOICES, Mode, N_PARAMS, Sample, Wavetable, cutoff_hz, g,
    grain_ms, layer_on, layer_param, p, pitch_st, time_s, unison_of,
};

/// Les 56 reglages de la v0.2.
const N02: usize = 56;

fn blep(t: f64, dt: f64) -> f64 {
    if t < dt {
        let x = t / dt;
        x + x - x * x - 1.0
    } else if t > 1.0 - dt {
        let x = (t - 1.0) / dt;
        x * x + x + x + 1.0
    } else {
        0.0
    }
}

fn osc(ph: f64, dt: f64, shape: f64) -> f64 {
    let s = shape.clamp(0.0, 1.0) * 3.0;
    let sine = (std::f64::consts::TAU * ph).sin();
    let tri = 1.0 - 4.0 * (ph - 0.5).abs();
    let saw = 2.0 * ph - 1.0 - blep(ph, dt);
    let sq = (if ph < 0.5 { 1.0 } else { -1.0 }) + blep(ph, dt) - blep((ph + 0.5).fract(), dt);
    match s {
        x if x < 1.0 => sine + (tri - sine) * x,
        x if x < 2.0 => tri + (saw - tri) * (x - 1.0),
        x => saw + (sq - saw) * (x - 2.0),
    }
}

/// La lecture lineaire de la v0.2.
fn at(s: &Sample, pos: f64) -> (f32, f32) {
    let n = s.frames();
    if n < 2 || pos < 0.0 || pos >= (n - 1) as f64 {
        return (0.0, 0.0);
    }
    let i = pos.floor() as usize;
    let t = (pos - i as f64) as f32;
    let c = s.channels;
    let l0 = s.data[i * c];
    let l1 = s.data[(i + 1) * c];
    let (r0, r1) = if c > 1 {
        (s.data[i * c + 1], s.data[(i + 1) * c + 1])
    } else {
        (l0, l1)
    };
    (l0 + (l1 - l0) * t, r0 + (r1 - r0) * t)
}

#[derive(Clone, Copy, Debug, Default)]
struct Grain {
    on: bool,
    pos: f64,
    step: f64,
    age: f64,
    len: f64,
    pan: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Idle,
    Attack,
    Decay,
    Sustain,
    Release,
}

#[derive(Clone, Copy, Debug)]
struct LayerState {
    phases: [f64; MAX_UNISON],
    spos: f64,
    grains: [Grain; MAX_GRAINS],
    next_grain: f64,
    done: bool,
}

impl Default for LayerState {
    fn default() -> LayerState {
        LayerState {
            phases: [0.0; MAX_UNISON],
            spos: 0.0,
            grains: [Grain::default(); MAX_GRAINS],
            next_grain: 0.0,
            done: false,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Voice {
    key: u8,
    vel: f32,
    stage: Stage,
    env: f64,
    age: u64,
    ic: [[f64; 2]; 2],
    lay: [LayerState; LAYERS],
}

impl Default for Voice {
    fn default() -> Voice {
        Voice {
            key: 0,
            vel: 0.0,
            stage: Stage::Idle,
            env: 0.0,
            age: 0,
            ic: [[0.0; 2]; 2],
            lay: [LayerState::default(); LAYERS],
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Lay {
    on: bool,
    mode: Mode,
    uni: usize,
    det: f64,
    st: f64,
    shape: f64,
    warp: f64,
    pos: f64,
    start: f64,
    len: f64,
    looped: bool,
    size: f64,
    dens: f64,
    spray: f64,
    level: f64,
}

impl Lay {
    fn of(pr: &[f64; N_PARAMS], li: usize, bend: f64) -> Lay {
        let q = |gi: usize| pr[layer_param(li, gi)];
        Lay {
            on: layer_on(li).is_none_or(|i| pr[i] >= 0.5) && q(g::LEVEL) > 0.0,
            mode: Mode::of(q(g::MODE)),
            uni: unison_of(q(g::VOICES)),
            det: q(g::DETUNE) * 0.5,
            st: pitch_st(q(g::PITCH)) + bend,
            shape: q(g::SHAPE),
            warp: q(g::WARP),
            pos: q(g::POSITION),
            start: q(g::START),
            len: q(g::LENGTH),
            looped: q(g::LOOP) >= 0.5,
            size: q(g::SIZE),
            dens: q(g::DENSITY),
            spray: q(g::SPRAY),
            level: q(g::LEVEL),
        }
    }
}

const END_FADE: f64 = 64.0;

#[allow(clippy::too_many_arguments)]
fn layer_sample(
    ly: &Lay,
    st: &mut LayerState,
    key: u8,
    sr: f64,
    wt: &Wavetable,
    sample: Option<&Sample>,
    rnd: f64,
    rnd2: f64,
) -> (f64, f64) {
    let note = key as f64 + ly.st;
    let (mut a, mut b) = (0.0f64, 0.0f64);
    match ly.mode {
        Mode::Osc | Mode::Wavetable => {
            let hz = 440.0 * ((note - 69.0) / 12.0).exp2();
            let uni = ly.uni;
            for (u, ph_u) in st.phases.iter_mut().enumerate().take(uni) {
                let spread = if uni > 1 {
                    u as f64 / (uni - 1) as f64 * 2.0 - 1.0
                } else {
                    0.0
                };
                let f = hz * (spread * ly.det / 12.0).exp2();
                let dt = (f / sr).min(0.5);
                let ph = *ph_u;
                let x = if ly.mode == Mode::Osc {
                    osc(ph, dt, ly.shape)
                } else {
                    let pw = if ly.warp > 0.0 {
                        ph.powf(1.0 + 3.0 * ly.warp)
                    } else {
                        ph
                    };
                    wt.at(pw, ly.pos) as f64
                };
                let pan = 0.5 + 0.5 * spread * 0.8;
                a += x * (1.0 - pan).sqrt();
                b += x * pan.sqrt();
                *ph_u = (ph + dt).fract();
            }
            let norm = 1.0 / (uni as f64).sqrt();
            a *= norm * 1.4;
            b *= norm * 1.4;
        }
        Mode::Sample => {
            if let Some(sm) = sample.filter(|s| s.frames() > 1) {
                let frames = sm.frames() as f64;
                let ratio = ((note - 60.0) / 12.0).exp2() * sm.rate / sr;
                let s0 = ly.start * frames;
                let s1 = (s0 + ly.len.max(0.001) * frames).min(frames - 1.0);
                let mut fade = 1.0;
                if st.spos >= s1 {
                    if ly.looped && s1 > s0 + 1.0 {
                        st.spos = s0 + (st.spos - s1);
                    } else {
                        fade = 1.0 - (st.spos - s1) / (END_FADE * ratio.max(1e-6));
                        if fade <= 0.0 {
                            st.done = true;
                            return (0.0, 0.0);
                        }
                    }
                }
                let (x, y) = at(sm, st.spos);
                a = x as f64 * fade;
                b = y as f64 * fade;
                st.spos += ratio;
            }
        }
        Mode::Granular => {
            if let Some(sm) = sample.filter(|s| s.frames() > 1) {
                let frames = sm.frames() as f64;
                let ratio = ((note - 60.0) / 12.0).exp2() * sm.rate / sr;
                st.next_grain -= 1.0;
                if st.next_grain <= 0.0 {
                    let per_s = 2.0 + 98.0 * ly.dens;
                    st.next_grain = sr / per_s;
                    if let Some(gr) = st.grains.iter_mut().find(|g| !g.on) {
                        let len = grain_ms(ly.size) * 0.001 * sr;
                        let spray = (rnd - 0.5) * ly.spray * 0.5 * frames;
                        *gr = Grain {
                            on: true,
                            pos: (ly.pos * frames + spray).clamp(0.0, frames - 2.0),
                            step: ratio,
                            age: 0.0,
                            len,
                            pan: (0.5 + (rnd2 - 0.5) * ly.spray) as f32,
                        };
                    }
                }
                for gr in st.grains.iter_mut().filter(|g| g.on) {
                    let w = (std::f64::consts::PI * gr.age / gr.len).sin().powi(2);
                    let (x, y) = at(sm, gr.pos);
                    let pan = gr.pan as f64;
                    a += x as f64 * w * (1.0 - pan).sqrt();
                    b += y as f64 * w * pan.sqrt();
                    gr.pos += gr.step;
                    gr.age += 1.0;
                    if gr.age >= gr.len || gr.pos >= frames - 2.0 {
                        gr.on = false;
                    }
                }
                a *= 0.6;
                b *= 0.6;
            }
        }
    }
    (a, b)
}

/// Le moteur v0.2.
pub struct Engine02 {
    pub sr: f64,
    pub params: [f64; N_PARAMS],
    pub bend_st: f64,
    /// La correction voulue n.5 : la saturation neutre a zero.
    pub clean_drive: bool,
    /// Les phases a zero a chaque note (au lieu du hasard).
    pub phase0: bool,
    voices: [Voice; MAX_VOICES],
    clock: u64,
    rng: u64,
    wt: Arc<Wavetable>,
    samples: [Option<Arc<Sample>>; LAYERS],
}

impl Engine02 {
    pub fn new(sr: f64) -> Engine02 {
        let mut params = [0.0; N_PARAMS];
        for (i, (_, d)) in crate::PARAMS.iter().enumerate().take(N02) {
            params[i] = *d;
        }
        Engine02 {
            sr: sr.max(8000.0),
            params,
            bend_st: 0.0,
            clean_drive: false,
            phase0: false,
            voices: [Voice::default(); MAX_VOICES],
            clock: 0,
            rng: 0x2545_F491_4F6C_DD1D,
            wt: Arc::new(Wavetable::builtin()),
            samples: [None, None, None],
        }
    }

    #[allow(dead_code)]
    pub fn set_sample(&mut self, layer: usize, s: Option<Arc<Sample>>) {
        if let Some(x) = self.samples.get_mut(layer) {
            *x = s;
        }
    }

    pub fn active_voices(&self) -> usize {
        self.voices
            .iter()
            .filter(|v| v.stage != Stage::Idle)
            .count()
    }

    fn rand(&mut self) -> f64 {
        self.rng ^= self.rng >> 12;
        self.rng ^= self.rng << 25;
        self.rng ^= self.rng >> 27;
        (self.rng.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f64 / (1u64 << 53) as f64
    }

    pub fn note_on(&mut self, key: u8, vel: f32) {
        self.clock += 1;
        let i = self
            .voices
            .iter()
            .position(|v| v.stage == Stage::Idle)
            .unwrap_or_else(|| {
                (0..MAX_VOICES)
                    .min_by_key(|&i| self.voices[i].age)
                    .unwrap_or(0)
            });
        let mut lay = [LayerState::default(); LAYERS];
        for (li, st) in lay.iter_mut().enumerate() {
            let start = self.params[layer_param(li, g::START)];
            let frames = self.samples[li].as_ref().map_or(0, |s| s.frames());
            st.spos = start * frames as f64;
            for ph in st.phases.iter_mut() {
                let r = self.rand();
                *ph = if self.phase0 { 0.0 } else { r };
            }
        }
        let v = &mut self.voices[i];
        *v = Voice {
            key,
            vel: vel.clamp(0.0, 1.0),
            stage: Stage::Attack,
            env: 0.0,
            age: self.clock,
            lay,
            ..Voice::default()
        };
    }

    pub fn note_off(&mut self, key: u8) {
        for v in self.voices.iter_mut() {
            if v.key == key && v.stage != Stage::Idle && v.stage != Stage::Release {
                v.stage = Stage::Release;
            }
        }
    }

    pub fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let n = l.len().min(r.len());
        l[..n].fill(0.0);
        r[..n].fill(0.0);
        let pr = self.params;
        let sr = self.sr;
        let atk = 1.0 / (time_s(pr[p::ATTACK]) * sr);
        let dec = 1.0 - (-1.0 / (time_s(pr[p::DECAY]) * sr * 0.25)).exp();
        let rel = 1.0 - (-1.0 / (time_s(pr[p::RELEASE]) * sr * 0.25)).exp();
        let sus = pr[p::SUSTAIN];
        let reso = pr[p::RESO].clamp(0.0, 1.0);
        let k = 2.0 - 1.98 * reso;
        let drive = 1.0 + pr[p::DRIVE] * 6.0;
        let clean = self.clean_drive && pr[p::DRIVE] <= 0.0;
        let gain = pr[p::LEVEL] * 0.5;
        let lays: [Lay; LAYERS] = std::array::from_fn(|li| Lay::of(&pr, li, self.bend_st));
        let wt = self.wt.clone();
        let samples = self.samples.clone();
        for vi in 0..MAX_VOICES {
            if self.voices[vi].stage == Stage::Idle {
                continue;
            }
            for s in 0..n {
                let rnd = self.rand();
                let rnd2 = self.rand();
                let v = &mut self.voices[vi];
                match v.stage {
                    Stage::Attack => {
                        v.env += atk;
                        if v.env >= 1.0 {
                            v.env = 1.0;
                            v.stage = Stage::Decay;
                        }
                    }
                    Stage::Decay => {
                        v.env += (sus - v.env) * dec;
                        if (v.env - sus).abs() < 1e-4 {
                            v.stage = Stage::Sustain;
                        }
                    }
                    Stage::Sustain => v.env = sus,
                    Stage::Release => {
                        v.env -= v.env * rel;
                        if v.env < 1e-5 {
                            *v = Voice::default();
                            break;
                        }
                    }
                    Stage::Idle => break,
                }
                let (mut a, mut b) = (0.0f64, 0.0f64);
                let mut sounding = false;
                for (li, ly) in lays.iter().enumerate() {
                    if !ly.on || v.lay[li].done {
                        continue;
                    }
                    let (x, y) = layer_sample(
                        ly,
                        &mut v.lay[li],
                        v.key,
                        sr,
                        &wt,
                        samples[li].as_deref(),
                        rnd,
                        rnd2,
                    );
                    a += x * ly.level;
                    b += y * ly.level;
                    sounding |= !v.lay[li].done;
                }
                if !sounding && v.stage != Stage::Release {
                    v.stage = Stage::Release;
                }
                let cut =
                    cutoff_hz((pr[p::CUTOFF] + pr[p::ENV] * v.env * 0.5).min(1.0)).min(sr * 0.45);
                let g = (std::f64::consts::PI * cut / sr).tan();
                let a1 = 1.0 / (1.0 + g * (g + k));
                for (ch, x) in [&mut a, &mut b].into_iter().enumerate() {
                    let inp = if clean {
                        *x
                    } else {
                        (*x * drive).tanh() / drive
                    };
                    let ic = &mut v.ic[ch];
                    let v1 = a1 * (ic[0] + g * (inp - ic[1]));
                    let v2 = ic[1] + g * v1;
                    ic[0] = 2.0 * v1 - ic[0];
                    ic[1] = 2.0 * v2 - ic[1];
                    *x = v2;
                }
                let amp = v.env * v.vel as f64 * gain;
                l[s] += (a * amp) as f32;
                r[s] += (b * amp) as f32;
            }
        }
    }
}
