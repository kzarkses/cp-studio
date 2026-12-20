//! LA SOURCE DE LA WORKSTATION : le moteur sonore du plugin « CP Source »
//! (decide le 20 decembre : un plugin en Rust plutot que le Sound Gen en
//! JSFX, plus rapide, polyphonique, pereenne). Pur : ni REAPER, ni plugin,
//! ni allocation dans [`Engine::process`].
//!
//! Quatre modes de generation, puis un filtre et une enveloppe par voix :
//! - [`Mode::Osc`] : une forme qui se transforme (sinus, triangle, scie,
//!   carre ; scie et carre adoucis par PolyBLEP), en unisson desaccorde ;
//! - [`Mode::Wavetable`] : huit images d'onde, la position glisse de l'une
//!   a l'autre ([`Wavetable::builtin`]) ;
//! - [`Mode::Sample`] : un son charge, joue a la hauteur de la note (debut,
//!   longueur, boucle) ;
//! - [`Mode::Granular`] : des grains du meme son (position, taille,
//!   densite, dispersion), fenetre de Hann.
//!
//! Trois couches (A, B, C) se superposent : chacune a son mode, son
//! generateur, son niveau et son son ; le filtre et l'enveloppe sont
//! partages. A joue toujours, B et C quand on les allume.
//!
//! Chaque reglage est un nombre de 0 a 1 ([`PARAMS`]) : le plugin les
//! expose tels quels a REAPER, la WorkStation et ses modulateurs les menent.
//! Les rangs de A sont ceux d'avant les couches (0 a 22) : B et C viennent
//! apres ([`layer_param`]).

use std::sync::Arc;

pub const MAX_VOICES: usize = 16;
pub const MAX_UNISON: usize = 7;
pub const MAX_GRAINS: usize = 24;
/// La taille d'une image de la table d'ondes.
pub const WT_LEN: usize = 2048;
pub const WT_FRAMES: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Osc,
    Wavetable,
    Sample,
    Granular,
}

impl Mode {
    pub const ALL: [Mode; 4] = [Mode::Osc, Mode::Wavetable, Mode::Sample, Mode::Granular];
    pub fn of(v: f64) -> Mode {
        Mode::ALL[((v * 4.0).floor().max(0.0) as usize).min(3)]
    }
    /// Le nom court (les boutons de la WorkStation).
    pub fn short(self) -> &'static str {
        match self {
            Mode::Osc => "OSC",
            Mode::Wavetable => "WAVE",
            Mode::Sample => "SAMPLE",
            Mode::Granular => "GRAIN",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Mode::Osc => "OSC",
            Mode::Wavetable => "WAVETABLE",
            Mode::Sample => "SAMPLE",
            Mode::Granular => "GRANULAR",
        }
    }
}

/// Les couches qui se superposent.
pub const LAYERS: usize = 3;

/// Les reglages, tous de 0 a 1 (leur sens : [`PARAMS`]).
pub const N_PARAMS: usize = 56;

/// (nom court, defaut) de chaque reglage, dans l'ordre de leur numero.
pub const PARAMS: [(&str, f64); N_PARAMS] = [
    ("Mode", 0.0),
    ("Shape", 0.5),
    ("Detune", 0.2),
    ("Voices", 0.0),
    ("Pitch", 0.5),
    ("Position", 0.0),
    ("Warp", 0.0),
    ("Start", 0.0),
    ("Length", 1.0),
    ("Loop", 0.0),
    ("Size", 0.3),
    ("Density", 0.5),
    ("Spray", 0.2),
    ("Cutoff", 0.85),
    ("Reso", 0.1),
    ("Drive", 0.0),
    ("Env", 0.3),
    ("Attack", 0.02),
    ("Decay", 0.3),
    ("Sustain", 0.7),
    ("Release", 0.25),
    ("Level", 0.7),
    ("Sample", 0.0),
    ("A Level", 1.0),
    ("B On", 0.0),
    ("B Mode", 0.0),
    ("B Shape", 0.5),
    ("B Detune", 0.2),
    ("B Voices", 0.0),
    ("B Pitch", 0.5),
    ("B Position", 0.0),
    ("B Warp", 0.0),
    ("B Start", 0.0),
    ("B Length", 1.0),
    ("B Loop", 0.0),
    ("B Size", 0.3),
    ("B Density", 0.5),
    ("B Spray", 0.2),
    ("B Level", 0.7),
    ("Sample B", 0.0),
    ("C On", 0.0),
    ("C Mode", 0.0),
    ("C Shape", 0.5),
    ("C Detune", 0.2),
    ("C Voices", 0.0),
    ("C Pitch", 0.5),
    ("C Position", 0.0),
    ("C Warp", 0.0),
    ("C Start", 0.0),
    ("C Length", 1.0),
    ("C Loop", 0.0),
    ("C Size", 0.3),
    ("C Density", 0.5),
    ("C Spray", 0.2),
    ("C Level", 0.7),
    ("Sample C", 0.0),
];

/// Le rang des reglages de la couche A et des reglages partages.
pub mod p {
    pub const MODE: usize = 0;
    pub const SHAPE: usize = 1;
    pub const DETUNE: usize = 2;
    pub const VOICES: usize = 3;
    pub const PITCH: usize = 4;
    pub const POSITION: usize = 5;
    pub const WARP: usize = 6;
    pub const START: usize = 7;
    pub const LENGTH: usize = 8;
    pub const LOOP: usize = 9;
    pub const SIZE: usize = 10;
    pub const DENSITY: usize = 11;
    pub const SPRAY: usize = 12;
    pub const CUTOFF: usize = 13;
    pub const RESO: usize = 14;
    pub const DRIVE: usize = 15;
    pub const ENV: usize = 16;
    pub const ATTACK: usize = 17;
    pub const DECAY: usize = 18;
    pub const SUSTAIN: usize = 19;
    pub const RELEASE: usize = 20;
    pub const LEVEL: usize = 21;
    pub const A_LEVEL: usize = 23;
    pub const B_ON: usize = 24;
    pub const C_ON: usize = 40;
}

/// Les reglages d'une couche (son generateur), par leur place dans son bloc.
pub mod g {
    pub const MODE: usize = 0;
    pub const SHAPE: usize = 1;
    pub const DETUNE: usize = 2;
    pub const VOICES: usize = 3;
    pub const PITCH: usize = 4;
    pub const POSITION: usize = 5;
    pub const WARP: usize = 6;
    pub const START: usize = 7;
    pub const LENGTH: usize = 8;
    pub const LOOP: usize = 9;
    pub const SIZE: usize = 10;
    pub const DENSITY: usize = 11;
    pub const SPRAY: usize = 12;
    pub const LEVEL: usize = 13;
    pub const COUNT: usize = 14;
}

/// Le rang d'un reglage `gi` ([`g`]) de la couche `layer` (0 A, 1 B, 2 C).
pub const fn layer_param(layer: usize, gi: usize) -> usize {
    match layer {
        0 => {
            if gi == g::LEVEL {
                p::A_LEVEL
            } else {
                gi
            }
        }
        1 => p::B_ON + 1 + gi,
        _ => p::C_ON + 1 + gi,
    }
}

/// Le reglage qui allume la couche (A joue toujours).
pub const fn layer_on(layer: usize) -> Option<usize> {
    match layer {
        0 => None,
        1 => Some(p::B_ON),
        _ => Some(p::C_ON),
    }
}

/// La couche et la place dans son bloc d'un reglage de generateur.
pub fn gen_of(i: usize) -> Option<(usize, usize)> {
    (0..LAYERS)
        .flat_map(|l| (0..g::COUNT).map(move |gi| (l, gi)))
        .find(|&(l, gi)| layer_param(l, gi) == i)
}

/// La valeur lisible d'un reglage (ce que REAPER montre).
pub fn param_text(i: usize, v: f64) -> String {
    let on_off = |v: f64| if v >= 0.5 { "On" } else { "Off" }.to_string();
    if let Some((_, gi)) = gen_of(i) {
        return match gi {
            g::MODE => Mode::of(v).name().to_string(),
            g::VOICES => format!("{}", unison_of(v)),
            g::PITCH => format!("{:+.0} st", pitch_st(v)),
            g::SIZE => format!("{:.0} ms", grain_ms(v)),
            g::LOOP => on_off(v),
            _ => format!("{:.0} %", v * 100.0),
        };
    }
    match i {
        p::CUTOFF => format!("{:.0} Hz", cutoff_hz(v)),
        p::ATTACK | p::DECAY | p::RELEASE => format!("{:.0} ms", time_s(v) * 1000.0),
        p::B_ON | p::C_ON => on_off(v),
        _ => format!("{:.0} %", v * 100.0),
    }
}

pub fn unison_of(v: f64) -> usize {
    1 + ((v * (MAX_UNISON - 1) as f64).round() as usize).min(MAX_UNISON - 1)
}
pub fn pitch_st(v: f64) -> f64 {
    ((v - 0.5) * 48.0).round()
}
pub fn cutoff_hz(v: f64) -> f64 {
    20.0 * (1000.0f64).powf(v.clamp(0.0, 1.0))
}
/// 1 ms a 5 s, en courbe.
pub fn time_s(v: f64) -> f64 {
    0.001 + 5.0 * v.clamp(0.0, 1.0).powi(3)
}
pub fn grain_ms(v: f64) -> f64 {
    10.0 + 390.0 * v.clamp(0.0, 1.0)
}

/// Un son charge (mono ou stereo, entrelace), a sa frequence.
#[derive(Clone, Debug, Default)]
pub struct Sample {
    pub data: Vec<f32>,
    pub channels: usize,
    pub rate: f64,
}

impl Sample {
    /// Lit un WAV (PCM 8/16/24/32 bits, flottant 32/64 bits, format
    /// etendu compris). `None` si ce n'en est pas un.
    pub fn from_wav(b: &[u8]) -> Option<Sample> {
        let u16_at = |i: usize| Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?));
        let u32_at = |i: usize| Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?));
        if b.get(0..4)? != b"RIFF" || b.get(8..12)? != b"WAVE" {
            return None;
        }
        let (mut fmt, mut channels, mut rate, mut bits) = (0u16, 0usize, 0u32, 0u16);
        let mut data: Option<&[u8]> = None;
        let mut i = 12;
        while i + 8 <= b.len() {
            let id = &b[i..i + 4];
            let len = u32_at(i + 4)? as usize;
            let body = i + 8;
            let end = (body + len).min(b.len());
            if id == b"fmt " {
                fmt = u16_at(body)?;
                channels = u16_at(body + 2)? as usize;
                rate = u32_at(body + 4)?;
                bits = u16_at(body + 14)?;
                if fmt == 0xFFFE {
                    // WAVE_FORMAT_EXTENSIBLE : le vrai format est au debut du
                    // sous-format.
                    fmt = u16_at(body + 24)?;
                }
            } else if id == b"data" {
                data = Some(&b[body..end]);
            }
            i = body + len + (len & 1);
        }
        let data = data?;
        if channels == 0 || rate == 0 {
            return None;
        }
        let out: Vec<f32> = match (fmt, bits) {
            (1, 8) => data.iter().map(|&x| (x as f32 - 128.0) / 128.0).collect(),
            (1, 16) => data
                .chunks_exact(2)
                .map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0)
                .collect(),
            (1, 24) => data
                .chunks_exact(3)
                .map(|c| (i32::from_le_bytes([0, c[0], c[1], c[2]]) >> 8) as f32 / 8_388_608.0)
                .collect(),
            (1, 32) => data
                .chunks_exact(4)
                .map(|c| i32::from_le_bytes([c[0], c[1], c[2], c[3]]) as f32 / 2_147_483_648.0)
                .collect(),
            (3, 32) => data
                .chunks_exact(4)
                .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                .collect(),
            (3, 64) => data
                .chunks_exact(8)
                .map(|c| f64::from_le_bytes(c.try_into().unwrap_or([0; 8])) as f32)
                .collect(),
            _ => return None,
        };
        let whole = out.len() / channels * channels;
        let mut out = out;
        out.truncate(whole);
        Some(Sample {
            data: out,
            channels,
            rate: rate as f64,
        })
    }

    pub fn frames(&self) -> usize {
        self.data.len().checked_div(self.channels).unwrap_or(0)
    }

    /// Le son a la position `pos` (en images, fractionnaire), interpole ;
    /// (gauche, droite).
    fn at(&self, pos: f64) -> (f32, f32) {
        let n = self.frames();
        if n < 2 || pos < 0.0 || pos >= (n - 1) as f64 {
            return (0.0, 0.0);
        }
        let i = pos.floor() as usize;
        let t = (pos - i as f64) as f32;
        let c = self.channels;
        let l0 = self.data[i * c];
        let l1 = self.data[(i + 1) * c];
        let (r0, r1) = if c > 1 {
            (self.data[i * c + 1], self.data[(i + 1) * c + 1])
        } else {
            (l0, l1)
        };
        (l0 + (l1 - l0) * t, r0 + (r1 - r0) * t)
    }
}

/// La table d'ondes : huit images, du sinus au plus riche.
#[derive(Clone, Debug)]
pub struct Wavetable {
    pub frames: Vec<[f32; WT_LEN]>,
}

impl Wavetable {
    /// Sinus, triangle, scie douce, scie, carre, impulsion, voyelle,
    /// cloche : chaque image normalisee, sans composante continue.
    pub fn builtin() -> Wavetable {
        let mut frames = Vec::with_capacity(WT_FRAMES);
        for f in 0..WT_FRAMES {
            let mut w = [0f32; WT_LEN];
            for (i, s) in w.iter_mut().enumerate() {
                let ph = i as f64 / WT_LEN as f64;
                let tau = std::f64::consts::TAU;
                // Des harmoniques additionnes : pas de repliement aux aigus.
                let v: f64 = match f {
                    0 => (tau * ph).sin(),
                    1 => (0..12)
                        .map(|k| {
                            let n = (2 * k + 1) as f64;
                            let sg = if k % 2 == 0 { 1.0 } else { -1.0 };
                            sg * (tau * n * ph).sin() / (n * n)
                        })
                        .sum(),
                    2 => (1..8).map(|n| (tau * n as f64 * ph).sin() / n as f64).sum(),
                    3 => (1..40)
                        .map(|n| (tau * n as f64 * ph).sin() / n as f64)
                        .sum(),
                    4 => (0..20)
                        .map(|k| {
                            let n = (2 * k + 1) as f64;
                            (tau * n * ph).sin() / n
                        })
                        .sum(),
                    5 => (1..32)
                        .map(|n| {
                            (tau * n as f64 * ph).sin()
                                * (n as f64 * 0.25 * std::f64::consts::PI).sin()
                                / n as f64
                        })
                        .sum(),
                    6 => [
                        (1.0, 1.0),
                        (3.0, 0.6),
                        (7.0, 0.45),
                        (11.0, 0.25),
                        (16.0, 0.1),
                    ]
                    .iter()
                    .map(|(n, a)| a * (tau * n * ph).sin())
                    .sum(),
                    _ => [(1.0, 1.0), (2.76, 0.5), (5.4, 0.3), (8.93, 0.2)]
                        .iter()
                        .map(|(n, a)| a * (tau * (n * ph).fract() * n.round()).sin())
                        .sum(),
                };
                *s = v as f32;
            }
            let mean = w.iter().sum::<f32>() / WT_LEN as f32;
            let peak = w
                .iter()
                .map(|x| (x - mean).abs())
                .fold(0f32, f32::max)
                .max(1e-6);
            for s in w.iter_mut() {
                *s = (*s - mean) / peak;
            }
            frames.push(w);
        }
        Wavetable { frames }
    }

    /// La table a la phase `ph` (0..1), position `pos` (0..1) entre ses
    /// images.
    pub fn at(&self, ph: f64, pos: f64) -> f32 {
        let fp = pos.clamp(0.0, 1.0) * (self.frames.len() - 1) as f64;
        let f0 = fp.floor() as usize;
        let f1 = (f0 + 1).min(self.frames.len() - 1);
        let ft = (fp - f0 as f64) as f32;
        let x = ph.rem_euclid(1.0) * WT_LEN as f64;
        let i = x.floor() as usize % WT_LEN;
        let j = (i + 1) % WT_LEN;
        let t = (x - x.floor()) as f32;
        let a = self.frames[f0][i] + (self.frames[f0][j] - self.frames[f0][i]) * t;
        let b = self.frames[f1][i] + (self.frames[f1][j] - self.frames[f1][i]) * t;
        a + (b - a) * ft
    }
}

/// La correction PolyBLEP d'une discontinuite (phase `t`, pas `dt`).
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

/// L'oscillateur qui se transforme : sinus (0), triangle (1/3), scie (2/3),
/// carre (1).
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

/// Ce qu'une couche garde dans une voix.
#[derive(Clone, Copy, Debug)]
struct LayerState {
    phases: [f64; MAX_UNISON],
    spos: f64,
    grains: [Grain; MAX_GRAINS],
    next_grain: f64,
    /// Un son joue une fois et fini (apres son court fondu).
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
    /// Le filtre (TPT SVF) : deux etats par canal.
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

/// Les reglages d'une couche, lus une fois par bloc.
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

/// Le fondu d'un son joue une fois qui arrive au bout de sa plage.
const END_FADE: f64 = 64.0;

/// Un echantillon d'une couche (stereo), avant le filtre.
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
                    // Le gauchissement replie la phase.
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
                let ratio = (note - 60.0).exp2_semi() * sm.rate / sr;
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
                let (x, y) = sm.at(st.spos);
                a = x as f64 * fade;
                b = y as f64 * fade;
                st.spos += ratio;
            }
        }
        Mode::Granular => {
            if let Some(sm) = sample.filter(|s| s.frames() > 1) {
                let frames = sm.frames() as f64;
                let ratio = (note - 60.0).exp2_semi() * sm.rate / sr;
                // Un grain neuf a sa cadence.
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
                    let (x, y) = sm.at(gr.pos);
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

/// Le moteur : ses voix, ses reglages, son son charge.
pub struct Engine {
    pub sr: f64,
    pub params: [f64; N_PARAMS],
    /// La roue de hauteur, en demi-tons (le plugin la lit du MIDI).
    pub bend_st: f64,
    voices: [Voice; MAX_VOICES],
    clock: u64,
    rng: u64,
    wt: Arc<Wavetable>,
    samples: [Option<Arc<Sample>>; LAYERS],
}

impl Engine {
    pub fn new(sr: f64) -> Engine {
        let mut params = [0.0; N_PARAMS];
        for (i, (_, d)) in PARAMS.iter().enumerate() {
            params[i] = *d;
        }
        Engine {
            sr: sr.max(8000.0),
            params,
            bend_st: 0.0,
            voices: [Voice::default(); MAX_VOICES],
            clock: 0,
            rng: 0x2545_F491_4F6C_DD1D,
            wt: Arc::new(Wavetable::builtin()),
            samples: [None, None, None],
        }
    }

    /// Le son d'une couche (0 A, 1 B, 2 C).
    pub fn set_sample(&mut self, layer: usize, s: Option<Arc<Sample>>) {
        if let Some(x) = self.samples.get_mut(layer) {
            *x = s;
        }
    }

    pub fn has_sample(&self, layer: usize) -> bool {
        self.samples
            .get(layer)
            .and_then(|s| s.as_ref())
            .is_some_and(|s| s.frames() > 1)
    }

    pub fn active_voices(&self) -> usize {
        self.voices
            .iter()
            .filter(|v| v.stage != Stage::Idle)
            .count()
    }

    fn rand(&mut self) -> f64 {
        // xorshift64*
        self.rng ^= self.rng >> 12;
        self.rng ^= self.rng << 25;
        self.rng ^= self.rng >> 27;
        (self.rng.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f64 / (1u64 << 53) as f64
    }

    /// Une note : une voix libre, sinon la plus ancienne.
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
                *ph = self.rand();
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

    /// Relache toutes les notes (CC 123).
    pub fn release_all(&mut self) {
        for v in self.voices.iter_mut() {
            if v.stage != Stage::Idle {
                v.stage = Stage::Release;
            }
        }
    }

    pub fn all_off(&mut self) {
        for v in self.voices.iter_mut() {
            *v = Voice::default();
        }
    }

    /// Remplit `l` et `r` (ecrases). Aucune allocation.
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
                // L'enveloppe.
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
                // Les couches, additionnees.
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
                // Tout ce qui jouait une fois a fini : la voix se relache.
                if !sounding && v.stage != Stage::Release {
                    v.stage = Stage::Release;
                }
                // Le filtre passe-bas (TPT SVF), ouvert par l'enveloppe.
                let cut =
                    cutoff_hz((pr[p::CUTOFF] + pr[p::ENV] * v.env * 0.5).min(1.0)).min(sr * 0.45);
                let g = (std::f64::consts::PI * cut / sr).tan();
                let a1 = 1.0 / (1.0 + g * (g + k));
                for (ch, x) in [&mut a, &mut b].into_iter().enumerate() {
                    // Une saturation douce, neutre aux petits niveaux.
                    let inp = (*x * drive).tanh() / drive;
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

trait Semi {
    fn exp2_semi(self) -> f64;
}

impl Semi for f64 {
    /// 2^(x/12).
    fn exp2_semi(self) -> f64 {
        (self / 12.0).exp2()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rms(x: &[f32]) -> f64 {
        (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len().max(1) as f64).sqrt()
    }

    fn render(e: &mut Engine, n: usize) -> (Vec<f32>, Vec<f32>) {
        let mut l = vec![0f32; n];
        let mut r = vec![0f32; n];
        for (cl, cr) in l.chunks_mut(256).zip(r.chunks_mut(256)) {
            e.process(cl, cr);
        }
        (l, r)
    }

    fn sample() -> Arc<Sample> {
        let sr = 48000.0;
        let data: Vec<f32> = (0..48000)
            .map(|i| ((i as f64 * 220.0 / sr * std::f64::consts::TAU).sin() * 0.8) as f32)
            .collect();
        Arc::new(Sample {
            data,
            channels: 1,
            rate: sr,
        })
    }

    #[test]
    fn every_mode_sounds_then_falls_silent() {
        for mode in Mode::ALL {
            let mut e = Engine::new(48000.0);
            e.params[p::MODE] = (mode as usize as f64 + 0.5) / 4.0;
            assert_eq!(Mode::of(e.params[p::MODE]), mode);
            e.set_sample(0, Some(sample()));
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
        }
    }

    #[test]
    fn the_filter_darkens_and_unison_spreads() {
        let tone = |cut: f64| {
            let mut e = Engine::new(48000.0);
            e.params[p::SHAPE] = 0.67;
            e.params[p::CUTOFF] = cut;
            e.params[p::ENV] = 0.0;
            e.params[p::ATTACK] = 0.0;
            e.note_on(60, 1.0);
            let (l, _) = render(&mut e, 4800);
            // L'energie des aigus : la difference d'un echantillon a l'autre.
            let d: Vec<f32> = l.windows(2).map(|w| w[1] - w[0]).collect();
            rms(&d[2400..])
        };
        assert!(tone(1.0) > 3.0 * tone(0.3), "{} {}", tone(1.0), tone(0.3));
        // L'unisson : la gauche et la droite different.
        let mut e = Engine::new(48000.0);
        e.params[p::VOICES] = 1.0;
        e.params[p::DETUNE] = 0.6;
        e.note_on(57, 1.0);
        let (l, r) = render(&mut e, 4800);
        let diff: f64 = l.iter().zip(&r).map(|(a, b)| ((a - b) as f64).abs()).sum();
        assert!(diff > 1.0, "{diff}");
    }

    #[test]
    fn a_wav_is_read_whatever_its_format() {
        let wav = |fmt: u16, bits: u16, ch: u16, body: &[u8]| {
            let mut b = Vec::new();
            b.extend(b"RIFF");
            b.extend(((36 + body.len()) as u32).to_le_bytes());
            b.extend(b"WAVEfmt ");
            b.extend(16u32.to_le_bytes());
            b.extend(fmt.to_le_bytes());
            b.extend(ch.to_le_bytes());
            b.extend(44100u32.to_le_bytes());
            b.extend((44100 * (bits / 8) as u32 * ch as u32).to_le_bytes());
            b.extend(((bits / 8) * ch).to_le_bytes());
            b.extend(bits.to_le_bytes());
            b.extend(b"data");
            b.extend((body.len() as u32).to_le_bytes());
            b.extend(body);
            b
        };
        let s = Sample::from_wav(&wav(1, 16, 2, &[0, 0x40, 0, 0xC0])).unwrap();
        assert_eq!((s.channels, s.frames(), s.rate), (2, 1, 44100.0));
        assert_eq!(s.data, vec![0.5, -0.5]);
        let s = Sample::from_wav(&wav(1, 24, 1, &[0, 0, 0x40])).unwrap();
        assert_eq!(s.data, vec![0.5]);
        let s = Sample::from_wav(&wav(3, 32, 1, &0.25f32.to_le_bytes())).unwrap();
        assert_eq!(s.data, vec![0.25]);
        assert!(Sample::from_wav(b"RIFF....WAVEjunk").is_none());
        assert!(Sample::from_wav(b"not a wav").is_none());
    }

    #[test]
    fn three_layers_add_up_and_b_c_wait_to_be_switched_on() {
        let tone = |f: &dyn Fn(&mut Engine)| {
            let mut e = Engine::new(48000.0);
            e.params[p::ATTACK] = 0.0;
            f(&mut e);
            e.note_on(60, 1.0);
            let (l, _) = render(&mut e, 4800);
            rms(&l[2400..])
        };
        let a = tone(&|_| {});
        // B eteinte par defaut : rien ne change ; allumee (une quinte) : plus.
        assert_eq!(tone(&|e| e.params[layer_param(1, g::PITCH)] = 0.65), a);
        let ab = tone(&|e| {
            e.params[p::B_ON] = 1.0;
            e.params[layer_param(1, g::PITCH)] = 0.5 + 7.0 / 48.0;
        });
        assert!(ab > a * 1.08, "{ab} {a}");
        // A muette, C seule en sample avec son propre son.
        let c = tone(&|e| {
            e.params[p::A_LEVEL] = 0.0;
            e.params[p::C_ON] = 1.0;
            e.params[layer_param(2, g::MODE)] = 0.6;
            e.set_sample(2, Some(sample()));
        });
        assert!(c > 0.01, "{c}");
        // Le son de C n'est pas celui de A.
        let none = tone(&|e| {
            e.params[p::A_LEVEL] = 0.0;
            e.params[p::C_ON] = 1.0;
            e.params[layer_param(2, g::MODE)] = 0.6;
            e.set_sample(0, Some(sample()));
        });
        assert_eq!(none, 0.0);
        // Les rangs : A comme avant, B et C apres, une boite par couche.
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
        let mut names: Vec<&str> = PARAMS.iter().map(|x| x.0).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), N_PARAMS);
    }

    #[test]
    fn a_one_shot_layer_ends_with_a_short_fade_and_frees_the_voice() {
        let mut e = Engine::new(48000.0);
        e.params[p::MODE] = 0.6;
        e.params[p::LENGTH] = 0.05;
        e.params[p::ATTACK] = 0.0;
        e.params[p::RELEASE] = 0.0;
        e.set_sample(0, Some(sample()));
        e.note_on(60, 1.0);
        let (l, _) = render(&mut e, 48000);
        assert!(rms(&l[..2000]) > 0.01);
        assert_eq!(
            e.active_voices(),
            0,
            "la note tenue, le son fini : la voix est rendue"
        );
        // Pas de saut : le dernier pas avant le silence reste petit.
        let jump = l
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0f32, f32::max);
        assert!(jump < 0.2, "{jump}");
    }

    #[test]
    fn sixteen_voices_then_the_oldest_is_taken() {
        let mut e = Engine::new(44100.0);
        for k in 0..20u8 {
            e.note_on(40 + k, 0.5);
        }
        assert_eq!(e.active_voices(), MAX_VOICES);
        assert_eq!(param_text(p::MODE, 0.3), "WAVETABLE");
        assert_eq!(param_text(p::PITCH, 0.5), "+0 st");
        assert_eq!(unison_of(1.0), MAX_UNISON);
        assert!((cutoff_hz(1.0) - 20000.0).abs() < 1.0);
        let t = Wavetable::builtin();
        assert_eq!(t.frames.len(), WT_FRAMES);
        assert!(t.at(0.25, 0.0) > 0.99);
    }
}

/// La boite aux lettres d'un son : le module ecrit le chemin du fichier dans
/// `slot_<n>.txt` puis donne au reglage « Sample » la valeur
/// [`mailbox::value_of`]`(n)` ; le plugin lit la boite sur son fil principal
/// et garde le chemin dans son etat (le projet rouvert le retrouve sans
/// boite). Le dossier temporaire : le plugin et le module vivent dans le meme
/// processus REAPER.
pub mod mailbox {
    use std::path::PathBuf;

    /// Le reglage « Sample » de la couche A (avant les couches : le dernier).
    pub const PARAM: usize = 22;
    pub const SLOTS: u32 = 4096;

    pub fn dir() -> PathBuf {
        std::env::temp_dir().join("cp_studio_source")
    }

    /// Le reglage « Sample » de chaque couche.
    pub const PARAMS: [usize; super::LAYERS] = [22, 39, 55];

    /// La couche dont ce reglage est la boite aux lettres.
    pub fn layer_of(i: usize) -> Option<usize> {
        PARAMS.iter().position(|&x| x == i)
    }

    pub fn path(n: u32) -> PathBuf {
        dir().join(format!("slot_{n}.txt"))
    }

    /// La boite designee par une valeur du reglage (0 : aucune).
    pub fn slot_of(v: f64) -> u32 {
        ((v.clamp(0.0, 1.0) * SLOTS as f64).round() as u32).min(SLOTS - 1)
    }

    pub fn value_of(n: u32) -> f64 {
        (n % SLOTS) as f64 / SLOTS as f64
    }

    /// La boite suivante, jamais 0 ni la courante.
    pub fn next(current: u32) -> u32 {
        let n = (current + 1) % SLOTS;
        if n == 0 { 1 } else { n }
    }

    #[cfg(test)]
    #[test]
    fn a_slot_survives_the_round_trip() {
        for n in [1, 2, 77, SLOTS - 1] {
            assert_eq!(slot_of(value_of(n)), n);
        }
        assert_eq!(next(SLOTS - 1), 1);
        assert_eq!(slot_of(0.0), 0);
    }
}
