//! LA v0.3, FIGEE (tests seulement) : le moteur tel qu'il etait le 21
//! decembre, avant que l'ampli devienne une forme et que la modulation
//! interne arrive, recopie tel quel. Il sert d'oracle : sans route, le son
//! par defaut doit etre celui de la v0.3 (l'ampli en forme suit la loi
//! DAHDSR a 1e-5 pres).

#![allow(dead_code)]

use std::sync::Arc;

use crate::dsp::{self, CUT_OCT, Decimator, GTable, Rng, TICK, Tables};
use crate::sample::Sample;
use crate::wavetable::{self, WtMips};
use crate::{
    LAYERS, MAX_GRAINS, MAX_UNISON, MAX_VOICES, Mode, bend_range_st, bin, dh_s, fm_turns, g,
    gate_duty, gate_hz, gate_sync_beats, grain_ms, layer_param, layer_x, note_of, p, pitch_mod_st,
    pitch_st, poly_of, time_s, unison_of, x, xfade_ms,
};

// SON LISSAGE, fige avec lui (deux poles de 1,5 ms) : celui du moteur courant
// en a trois.

const ZTAU: f64 = 0.0015;

/// Le coefficient d'un pole pour 1..=32 echantillons (index = longueur).
pub(crate) fn smooth_k(sr: f64) -> [f64; TICK + 1] {
    std::array::from_fn(|n| 1.0 - (-(n as f64) / (ZTAU * sr)).exp())
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Smooth {
    pub target: f64,
    z1: f64,
    /// La valeur lissee (fin du dernier tick).
    pub z: f64,
    pub moving: bool,
}

impl Smooth {
    pub fn at(v: f64) -> Smooth {
        Smooth {
            target: v,
            z1: v,
            z: v,
            moving: false,
        }
    }

    pub fn set(&mut self, v: f64) {
        if v != self.target {
            self.target = v;
            self.moving = true;
        }
    }

    /// Pose la valeur sans lisser.
    pub fn snap(&mut self, v: f64) {
        *self = Smooth::at(v);
    }

    /// Avance d'un tick (coefficient `k` de sa longueur).
    #[inline]
    pub fn tick(&mut self, k: f64) {
        if !self.moving {
            return;
        }
        self.z1 += (self.target - self.z1) * k;
        self.z += (self.z1 - self.z) * k;
        let eps = 1e-9 * (1.0 + self.target.abs());
        if (self.z - self.target).abs() < eps && (self.z1 - self.target).abs() < eps {
            self.z1 = self.target;
            self.z = self.target;
            self.moving = false;
        }
    }
}

/// SA TABLE, figee avec lui (la v0.2 lit la meme) : 128 reglages, chaque
/// couche a la forme 0,5, et A qui joue toujours. Celle du moteur courant
/// change sans que l'oracle bouge.
pub const N_PARAMS: usize = 128;

pub fn defaults() -> [f64; N_PARAMS] {
    std::array::from_fn(|i| match crate::gen_of(i) {
        Some((_, g::SHAPE)) => 0.5,
        _ => crate::PARAMS[i].1,
    })
}

pub const fn layer_on(layer: usize) -> Option<usize> {
    match layer {
        0 => None,
        1 => Some(p::B_ON),
        _ => Some(p::C_ON),
    }
}

const TAILS: usize = 16;
const SLOTS: usize = MAX_VOICES + TAILS;
const STACK: usize = 16;
/// Le lisseur de la roue de hauteur, apres les reglages.
const BEND: usize = N_PARAMS;
/// Le lisseur du gain automatique.
const AGAIN: usize = N_PARAMS + 1;
const N_SM: usize = N_PARAMS + 2;
const TAIL_S: f64 = 0.005;
const DUCK_S: f64 = 0.002;
const CLICK_S: f64 = 0.005;
const FADE_IN_S: f64 = 0.001;
const END_FADE_S: f64 = 0.002;
const RESTART_S: f64 = 0.002;
/// Le temps qu'un accord neuf a pour se poser au bourdon Keys : les notes
/// d'un accord joue a la main arrivent a quelques dizaines de ms l'une de
/// l'autre ; une note de l'accord d'avant rejouee dans ce delai continue
/// sans refrappe. Passe ce delai, l'accord d'avant se relache.
const CHORD_S: f64 = 0.04;
/// Une voix qui relache s'eteint sous ce niveau (-100 dB, comme la v0.2).
const ENV_END: f64 = 1e-5;
/// Le budget d'harmoniques de la table d'ondes, par cycle par echantillon :
/// a l'anti-repliement simple, ce qui se replie retombe au-dessus de 0,45 sr
/// (21,6 kHz a 48 kHz) ; surechantillonne, au-dela de ce que le demi-bande
/// laisse passer.
const WAVE_BUDGET: [f64; 2] = [0.55, 0.7];

/// Le transport de l'hote, pour la porte du bourdon et les enveloppes calees
/// au tempo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transport {
    /// Noires par minute.
    pub tempo: f64,
    pub playing: bool,
    /// La position du debut du bloc, en noires (`None` : l'hote ne la donne
    /// pas).
    pub beats: Option<f64>,
    /// Le debut de la mesure courante, en noires.
    pub bar_start: Option<f64>,
    /// La mesure (numerateur, denominateur).
    pub tsig: (u16, u16),
}

impl Default for Transport {
    /// 120 BPM, 4/4, a l'arret : ce qu'on suppose sans hote.
    fn default() -> Transport {
        Transport {
            tempo: 120.0,
            playing: false,
            beats: None,
            bar_start: None,
            tsig: (4, 4),
        }
    }
}

impl Transport {
    /// La duree d'une mesure, en noires.
    pub fn bar_beats(&self) -> f64 {
        let (n, d) = self.tsig;
        if n == 0 || d == 0 {
            4.0
        } else {
            n as f64 * 4.0 / d as f64
        }
    }

    fn tempo(&self) -> f64 {
        if self.tempo.is_finite() && self.tempo > 1.0 {
            self.tempo
        } else {
            120.0
        }
    }
}

/// Ce que le moteur rend a la fin d'un bloc (les reglages 125..127).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Outputs {
    /// L'enveloppe d'ampli, la plus haute des voix actives (pas une somme :
    /// un accord ne lit pas 4).
    pub env: f64,
    /// La crete de la sortie, qui retombe de 20 dB en 300 ms.
    pub peak: f64,
    /// Les voix actives / 16.
    pub voices: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Delay,
    Attack,
    Hold,
    /// La chute, puis le palier : la voix rejoint Sustain a la vitesse de la
    /// chute (un Sustain qu'on tourne glisse au lieu de sauter).
    Decay,
    Release,
}

#[derive(Clone, Copy, Debug, Default)]
struct Grain {
    on: bool,
    pos: f64,
    step: f32,
    age: f32,
    len: f32,
    gl: f32,
    gr: f32,
}

/// Ce qu'une couche garde dans une voix.
#[derive(Clone, Copy, Debug)]
struct LayerState {
    ph: [f64; MAX_UNISON],
    inc: [f64; MAX_UNISON],
    dinc: [f64; MAX_UNISON],
    /// La phase LUE a l'echantillon d'avant (le pas du PolyBLEP sous FM).
    q: [f64; MAX_UNISON],
    /// Le niveau de la table d'ondes (sombre, clair, part du clair).
    wl: (usize, usize, f64),
    // Le sample : la lecture, son pas (trames par echantillon, signe), le
    // fondu d'entree, l'ancienne lecture d'une note refrappee.
    pos: f64,
    rate: f64,
    drate: f64,
    age: f64,
    opos: f64,
    og: f64,
    /// Le gain de fin de plage, qui ne bouge pas plus vite que 2 ms d'un
    /// bout a l'autre : une plage qui raccourcit sous la lecture s'eteint
    /// en fondu au lieu de couper.
    eg: f64,
    done: bool,
    sl: (usize, f64),
    grains: [Grain; MAX_GRAINS],
    next_grain: f64,
    /// Le bruit : un passe-bas sombre et un clair, par canal.
    nlo: [f64; 2],
    nhi: [f64; 2],
    /// Les deux dernieres sorties (la FM de C sur elle-meme).
    fb: [f64; 2],
    fresh: bool,
}

impl Default for LayerState {
    fn default() -> LayerState {
        LayerState {
            ph: [0.0; MAX_UNISON],
            inc: [0.0; MAX_UNISON],
            dinc: [0.0; MAX_UNISON],
            q: [0.0; MAX_UNISON],
            wl: (0, 0, 0.0),
            pos: 0.0,
            rate: 0.0,
            drate: 0.0,
            age: 0.0,
            opos: 0.0,
            og: 0.0,
            eg: 1.0,
            done: false,
            sl: (0, 0.0),
            grains: [Grain::default(); MAX_GRAINS],
            next_grain: 0.0,
            nlo: [0.0; 2],
            nhi: [0.0; 2],
            fb: [0.0; 2],
            fresh: true,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Voice {
    active: bool,
    key: u8,
    vel: f64,
    /// Une note de HOLD : un note-off MIDI de la meme touche ne la relache pas.
    from_hold: bool,
    /// Sa touche est enfoncee.
    held: bool,
    age: u64,
    stage: Stage,
    env: f64,
    count: u32,
    /// La hauteur jouee (demi-tons MIDI, le glide y vit) et sa cible.
    pitch: f64,
    target: f64,
    /// Le fondu d'une traine ou d'un CC 120 (1 : aucun).
    fade: f64,
    fade_step: f64,
    vg: Smooth,
    vg_prev: f64,
    fb_prev: f64,
    fresh: bool,
    /// Le filtre (TPT SVF) : deux etages (LP24) de deux etats, par canal.
    ic: [[f64; 4]; 2],
    /// L'age du clic, en echantillons du taux des generateurs.
    click: f64,
    rng: Rng,
    dec: Decimator,
    lay: [LayerState; LAYERS],
}

impl Default for Voice {
    fn default() -> Voice {
        Voice {
            active: false,
            key: 0,
            vel: 0.0,
            from_hold: false,
            held: false,
            age: 0,
            stage: Stage::Release,
            env: 0.0,
            count: 0,
            pitch: 60.0,
            target: 60.0,
            fade: 1.0,
            fade_step: 0.0,
            vg: Smooth::at(1.0),
            vg_prev: 1.0,
            fb_prev: 0.0,
            fresh: true,
            ic: [[0.0; 4]; 2],
            click: f64::MAX,
            rng: Rng::new(1),
            dec: Decimator::default(),
            lay: [LayerState::default(); LAYERS],
        }
    }
}

/// Une note accrochee au bourdon Keys : sa touche, sa velocite, son rang (la
/// plus ancienne part la premiere quand Poly est atteint).
#[derive(Clone, Copy, Debug)]
struct Latch {
    key: u8,
    vel: f64,
    order: u64,
}

/// Une touche tenue (la pile du mono).
#[derive(Clone, Copy, Debug, Default)]
struct Held {
    key: u8,
    vel: f64,
    hold: bool,
}

/// Les touches tenues, la plus recente au sommet (le Sound Gen, `hold`).
#[derive(Clone, Copy, Debug, Default)]
struct Stack {
    items: [Held; STACK],
    n: usize,
}

impl Stack {
    fn remove(&mut self, key: u8, hold: bool) -> bool {
        let Some(f) = self.items[..self.n]
            .iter()
            .position(|h| h.key == key && h.hold == hold)
        else {
            return false;
        };
        self.items.copy_within(f + 1..self.n, f);
        self.n -= 1;
        true
    }

    /// Deja tenue : remontee au sommet. Pleine : la plus ancienne tombe.
    fn push(&mut self, h: Held) {
        self.remove(h.key, h.hold);
        if self.n == STACK {
            self.items.copy_within(1..STACK, 0);
            self.n -= 1;
        }
        self.items[self.n] = h;
        self.n += 1;
    }

    /// La touche qui joue : la derniere (0), la plus basse (1), la plus
    /// haute (2) ; a egalite, la plus recente.
    fn prio(&self, mode: usize) -> Option<Held> {
        let it = &self.items[..self.n];
        match mode {
            1 => it.iter().rev().min_by_key(|h| h.key).copied(),
            2 => it.iter().rev().max_by_key(|h| h.key).copied(),
            _ => it.last().copied(),
        }
    }

    fn is_empty(&self) -> bool {
        self.n == 0
    }

    fn clear(&mut self) {
        self.n = 0;
    }
}

/// Ce qui ne change qu'au fond d'un plongeon (voir le module).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Structure {
    mode: [Mode; LAYERS],
    uni: [usize; LAYERS],
    ftype: usize,
    aa: usize,
}

/// Les coefficients de l'enveloppe, par bloc.
#[derive(Clone, Copy, Debug, Default)]
struct EnvC {
    atk: f64,
    dec: f64,
    rel: f64,
    delay: u32,
    hold: u32,
}

/// Ce qui depend du taux des generateurs (x1, ou x2 surechantillonne).
#[derive(Clone, Copy, Debug, Default)]
struct RateC {
    sr: f64,
    fade_in: f64,
    end_fade: f64,
    restart_step: f64,
    click_len: f64,
    k_lo: f64,
    k_hi: f64,
    n_lo: f64,
    n_hi: f64,
}

impl RateC {
    fn new(sr: f64) -> RateC {
        let k = |f: f64| 1.0 - (-std::f64::consts::TAU * f / sr).exp();
        let (k_lo, k_hi) = (k(150.0), k(2700.0));
        RateC {
            sr,
            fade_in: (FADE_IN_S * sr).max(1.0),
            end_fade: (END_FADE_S * sr).max(1.0),
            restart_step: 1.0 / (RESTART_S * sr).max(1.0),
            click_len: CLICK_S * sr,
            k_lo,
            k_hi,
            // Le sombre perd sa puissance (variance k / (2 - k)) : on la lui
            // rend ; le clair (w - lp) aussi.
            n_lo: ((2.0 - k_lo) / k_lo).sqrt(),
            n_hi: 1.0 / (1.0 - 2.0 * k_hi + k_hi / (2.0 - k_hi)).sqrt(),
        }
    }
}

/// Les valeurs qui glissent dans un tick, par leur rang (voir [`Ctx::v`]).
mod r {
    use crate::MAX_UNISON;
    pub const GL: usize = 0;
    pub const GR: usize = 1;
    pub const SHAPE: usize = 2;
    pub const POS: usize = 3;
    pub const WARP: usize = 4;
    pub const NOISE: usize = 5;
    pub const COLOR: usize = 6;
    pub const FM: usize = 7;
    const UG: usize = 8;
    const PER: usize = UG + 2 * MAX_UNISON;
    pub const fn at(l: usize, k: usize) -> usize {
        l * PER + k
    }
    pub const fn ug(l: usize, u: usize, ch: usize) -> usize {
        l * PER + UG + 2 * u + ch
    }
    pub const ENV: usize = 3 * PER;
    pub const K: usize = ENV + 1;
    pub const DRIVE: usize = ENV + 2;
    pub const CLICK: usize = ENV + 3;
    pub const MASTER: usize = ENV + 4;
    pub const DUCK: usize = ENV + 5;
    pub const N: usize = ENV + 6;
}

/// Ce qu'une couche lit pendant un tick.
#[derive(Clone, Copy, Debug)]
struct LayCtl {
    mode: Mode,
    uni: usize,
    ufac: [f64; MAX_UNISON],
    /// Pitch + Pitch Mod (demi-tons, lisses), Fine (demi-tons).
    pitch: f64,
    fine: f64,
    follow: bool,
    base: f64,
    snap: bool,
    // Le sample : sa geometrie, en trames.
    frames: f64,
    a: f64,
    b: f64,
    la: f64,
    lb: f64,
    ll: f64,
    xn: f64,
    looped: bool,
    dir: f64,
    /// Trames par cycle de la note de base (la FM d'un sample).
    smp_k: f64,
    // Les grains.
    period: f64,
    glen: f64,
    spray: f64,
}

impl Default for LayCtl {
    fn default() -> LayCtl {
        LayCtl {
            mode: Mode::Osc,
            uni: 1,
            ufac: [1.0; MAX_UNISON],
            pitch: 0.0,
            fine: 0.0,
            follow: true,
            base: 60.0,
            snap: false,
            frames: 0.0,
            a: 0.0,
            b: 0.0,
            la: 0.0,
            lb: 0.0,
            ll: 0.0,
            xn: 0.0,
            looped: false,
            dir: 1.0,
            smp_k: 1.0,
            period: 1.0,
            glen: 1.0,
            spray: 0.0,
        }
    }
}

/// Un tick : ce qui glisse (debut et pas) et ce qui est pose.
struct Ctx {
    n: usize,
    os: usize,
    r0: [f64; r::N],
    rd: [f64; r::N],
    lay: [LayCtl; LAYERS],
    needed: [bool; LAYERS],
    audible: [bool; LAYERS],
    cut_oct: f64,
    key_track: f64,
    vel_cut: f64,
    vel_amp: f64,
    bend: f64,
    scale: usize,
    root: usize,
    ftype: usize,
    aa: usize,
    sus: f64,
    glide_k: f64,
    kk: f64,
    env: EnvC,
    rc: RateC,
    /// log2 du budget d'harmoniques a la note 69 (la table d'ondes).
    lam: f64,
    tabs: &'static Tables,
    wt: &'static WtMips,
}

impl Ctx {
    /// La valeur glissante `i` a l'echantillon `s` du tick.
    #[inline]
    fn v(&self, i: usize, s: usize) -> f64 {
        self.r0[i] + self.rd[i] * (s + 1) as f64
    }
}

/// Ce que le rendu d'une voix lit sans l'ecrire.
struct Shared<'a> {
    gtab: &'a GTable,
    samples: &'a [Option<Arc<Sample>>; LAYERS],
}

/// Le moteur : ses voix, ses reglages, ses sons charges.
pub struct Engine03 {
    sr: f64,
    params: [f64; N_PARAMS],
    sm: [Smooth; N_SM],
    kt: [f64; TICK + 1],
    gtab: GTable,
    tabs: &'static Tables,
    wt: &'static WtMips,
    rc: [RateC; 2],
    voices: Box<[Voice; SLOTS]>,
    stack: Stack,
    clock: u64,
    notes: u64,
    drone: bool,
    mono: bool,
    /// Drone Pitch = Keys : au bourdon, les notes jouees s'accrochent.
    keys: bool,
    /// L'accord accroche, par voix : la note que tient la voix `i`.
    latch: [Option<Latch>; MAX_VOICES],
    /// Les voix de l'accord d'avant (bit `i` : la voix `i`), qui tiennent
    /// encore le temps qu'un accord neuf se pose.
    outgoing: u32,
    /// Les echantillons avant que l'accord d'avant se relache.
    chord_wait: usize,
    /// Les touches enfoncees au bourdon Keys (aucune : la prochaine ouvre un
    /// accord neuf).
    down: [u64; 2],
    /// Le rang de la derniere note accrochee.
    order: u64,
    hold_on: bool,
    hold_key: u8,
    pedal: bool,
    deferred: [u64; 2],
    last_note: Option<f64>,
    bend: f64,
    cur: Structure,
    want: Structure,
    duck: f64,
    ducking: bool,
    pending: [Option<Option<Arc<Sample>>>; LAYERS],
    samples: [Option<Arc<Sample>>; LAYERS],
    tr: Transport,
    beats: f64,
    lock: bool,
    gate_ph: f64,
    gate_open: bool,
    envc: EnvC,
    env_key: Option<(u64, u64)>,
    rprev: [f64; r::N],
    rfresh: bool,
    out: Outputs,
}

impl Engine03 {
    /// Un moteur a ces reglages par defaut (hors du fil audio : il batit ses
    /// tables).
    pub fn new(sr: f64) -> Engine03 {
        let sr = sr.max(8000.0);
        let params = defaults();
        let mut e = Engine03 {
            sr,
            params,
            sm: [Smooth::default(); N_SM],
            kt: smooth_k(sr),
            gtab: GTable::new(sr),
            tabs: dsp::tables(),
            wt: wavetable::mips(),
            rc: [RateC::new(sr), RateC::new(2.0 * sr)],
            voices: Box::new([Voice::default(); SLOTS]),
            stack: Stack::default(),
            clock: 0,
            notes: 0,
            drone: false,
            mono: false,
            keys: false,
            latch: [None; MAX_VOICES],
            outgoing: 0,
            chord_wait: 0,
            down: [0; 2],
            order: 0,
            hold_on: false,
            hold_key: 60,
            pedal: false,
            deferred: [0; 2],
            last_note: None,
            bend: 0.0,
            cur: structure(&params),
            want: structure(&params),
            duck: 1.0,
            ducking: false,
            pending: [None, None, None],
            samples: [None, None, None],
            tr: Transport::default(),
            beats: 0.0,
            lock: false,
            gate_ph: 0.0,
            gate_open: false,
            envc: EnvC::default(),
            env_key: None,
            rprev: [0.0; r::N],
            rfresh: true,
            out: Outputs::default(),
        };
        e.init_params(&params);
        e
    }

    /// La frequence d'echantillonnage.
    pub fn sr(&self) -> f64 {
        self.sr
    }

    /// La valeur courante d'un reglage (0..1) ; les sorties disent la
    /// derniere valeur rendue.
    pub fn param(&self, i: usize) -> f64 {
        match i {
            p::ENV_OUT => self.out.env,
            p::PEAK_OUT => self.out.peak,
            p::VOICES_OUT => self.out.voices,
            _ => self.params.get(i).copied().unwrap_or(0.0),
        }
    }

    /// Tous les reglages d'un coup, SANS lissage ni front (l'activation, un
    /// etat relu) : un geste deja tenu est consomme, l'accord accroche du
    /// bourdon Keys s'oublie.
    pub fn init_params(&mut self, vals: &[f64; N_PARAMS]) {
        for (i, v) in vals.iter().enumerate() {
            self.params[i] = v.clamp(0.0, 1.0);
        }
        for i in 0..N_PARAMS {
            if let Some(d) = domain(i, self.params[i]) {
                self.sm[i].snap(d);
            }
        }
        self.sm[BEND].snap(self.bend * bend_range_st(self.params[p::BEND_RANGE]));
        self.sm[AGAIN].snap(self.auto_gain_target());
        self.want = structure(&self.params);
        self.cur = self.want;
        self.env_key = None;
        self.env_coefs();
        self.rfresh = true;
        self.hold_on = self.params[p::HOLD] >= 0.5;
        self.forget_latch();
        let drone = bin(self.params[p::TRIGGER], 2) == 1;
        let mono = poly_of(self.params[p::POLY]) == 1;
        let keys = bin(self.params[p::DRONE_PITCH], 2) == 1;
        if drone != self.drone || mono != self.mono || (drone && keys != self.keys) {
            self.release_notes();
            self.drone = drone;
            self.mono = mono;
            self.keys = keys;
            if drone {
                self.drone_start();
            }
        } else {
            self.keys = keys;
        }
    }

    /// L'accord accroche du bourdon Keys s'oublie (un etat relu : il ne
    /// s'enregistre pas) : ses voix se relachent, le silence jusqu'a la
    /// prochaine note.
    pub fn forget_latch(&mut self) {
        for i in 0..MAX_VOICES {
            if self.latch[i].is_some() || self.outgoing & (1 << i) != 0 {
                self.release(i);
            }
        }
        self.clear_latch();
    }

    /// Les reglages du plugin, compares un par un : seuls ceux qui ont bouge
    /// passent par [`Engine03::set_param`] (les sorties et les boites aux
    /// lettres ne sont pas des entrees).
    pub fn sync(&mut self, vals: &[f64; N_PARAMS]) {
        for (i, &v) in vals.iter().enumerate() {
            if !crate::is_output(i) && !crate::is_mailbox(i) && v != self.params[i] {
                self.set_param(i, v);
            }
        }
    }

    /// Un reglage qui arrive, a l'echantillon courant (entre deux
    /// `process`) : sa cible de lissage, un front de HOLD, un changement de
    /// mode ou de structure.
    pub fn set_param(&mut self, i: usize, v: f64) {
        if i >= N_PARAMS || crate::is_output(i) {
            return;
        }
        let v = if v.is_finite() {
            v.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let old = self.params[i];
        if v == old {
            return;
        }
        self.params[i] = v;
        if let Some(d) = domain(i, v) {
            self.sm[i].set(d);
        }
        match i {
            p::TRIGGER | p::POLY | p::DRONE_PITCH => self.decide(),
            p::HOLD => {
                let on = v >= 0.5;
                if on != self.hold_on {
                    self.hold_on = on;
                    self.hold_edge(on);
                }
            }
            p::DRONE_NOTE => {
                if self.drone && !self.keys {
                    self.retarget_drone();
                }
            }
            p::GATE => {
                if self.drone {
                    if v >= 0.5 {
                        self.gate_start();
                    } else {
                        self.gate_open = false;
                        // Sans porte, le bourdon tient : on le refrappe
                        // depuis son niveau.
                        self.drone_strike();
                    }
                }
            }
            p::BEND_RANGE => {
                let t = self.bend * bend_range_st(v);
                self.sm[BEND].set(t);
            }
            p::ATTACK | p::DECAY | p::RELEASE | p::AMP_DELAY | p::AMP_HOLD | p::AMP_SYNC => {
                self.env_key = None;
            }
            _ => {}
        }
        if is_structural(i) {
            self.want = structure(&self.params);
            self.restructure();
        }
    }

    /// Le son d'une couche (0 A, 1 B, 2 C) ; il arrive au fond d'un plongeon
    /// si quelque chose sonne.
    pub fn set_sample(&mut self, layer: usize, s: Option<Arc<Sample>>) {
        if layer >= LAYERS {
            return;
        }
        self.pending[layer] = Some(s);
        self.restructure();
    }

    /// La couche a-t-elle un son (arrive ou en route) ?
    pub fn has_sample(&self, layer: usize) -> bool {
        let s = match self.pending.get(layer) {
            Some(Some(s)) => s.as_ref(),
            _ => self.samples.get(layer).and_then(|s| s.as_ref()),
        };
        s.is_some_and(|s| s.frames() > 1)
    }

    /// Le transport du bloc a venir.
    pub fn set_transport(&mut self, t: Transport) {
        if t.tempo != self.tr.tempo || t.tsig != self.tr.tsig {
            self.env_key = None;
        }
        self.tr = t;
        if let Some(b) = t.beats {
            self.beats = b;
        }
        self.lock = true;
    }

    /// Les voix qui jouent (sans les traines).
    pub fn active_voices(&self) -> usize {
        self.voices[..MAX_VOICES]
            .iter()
            .filter(|v| v.active)
            .count()
    }

    /// Faut-il encore rendre (des voix, des traines, un bourdon Fixed ou un
    /// accord accroche, une crete qui retombe) ? Le bourdon Keys sans note
    /// dort.
    pub fn is_sounding(&self) -> bool {
        let drone = self.drone && (!self.keys || self.latch.iter().any(Option::is_some));
        drone || self.voices.iter().any(|v| v.active) || self.out.peak > 1e-4
    }

    /// Les sorties a la fin du dernier bloc (les reglages 125..127).
    pub fn outputs(&self) -> Outputs {
        self.out
    }

    /// Les traines qui s'eteignent encore (tests).
    #[cfg(test)]
    pub(crate) fn tails(&self) -> usize {
        self.voices[MAX_VOICES..]
            .iter()
            .filter(|v| v.active)
            .count()
    }

    /// La hauteur jouee par la voix 0 (tests).
    #[cfg(test)]
    pub(crate) fn pitch0(&self) -> f64 {
        self.voices[0].pitch
    }

    /// La hauteur jouee par la voix tenue de cette touche (tests).
    #[cfg(test)]
    pub(crate) fn pitch_of(&self, key: u8) -> Option<f64> {
        self.voices[..MAX_VOICES]
            .iter()
            .find(|v| v.active && v.held && v.key == key)
            .map(|v| v.pitch)
    }

    /// Les notes accrochees au bourdon Keys, de la plus basse a la plus
    /// haute (tests).
    #[cfg(test)]
    pub(crate) fn latched(&self) -> Vec<u8> {
        let mut k: Vec<u8> = self.latch.iter().flatten().map(|l| l.key).collect();
        k.sort_unstable();
        k
    }

    /// La voix accrochee de cette touche : sa place, son age (il change a
    /// chaque frappe), son enveloppe et sa hauteur (tests).
    #[cfg(test)]
    pub(crate) fn latched_voice(&self, key: u8) -> Option<(usize, u64, f64, f64)> {
        (0..MAX_VOICES)
            .find(|&i| self.latch[i].is_some_and(|l| l.key == key))
            .map(|i| {
                let v = &self.voices[i];
                (i, v.age, v.env, v.pitch)
            })
    }

    // -----------------------------------------------------------------------
    // Les notes.

    /// Une note (MIDI ou CLAP).
    pub fn note_on(&mut self, key: u8, vel: f32) {
        let key = key.min(127);
        self.deferred[(key / 64) as usize] &= !(1u64 << (key % 64));
        self.note_on_from(key, (vel as f64).clamp(0.0, 1.0), false);
    }

    /// La fin d'une note ; differee tant que la pedale tient.
    pub fn note_off(&mut self, key: u8) {
        let key = key.min(127);
        if self.pedal {
            self.deferred[(key / 64) as usize] |= 1u64 << (key % 64);
            return;
        }
        self.note_off_from(key, false);
    }

    /// Un message MIDI (omni) : notes, roue de hauteur, pedale (CC 64),
    /// CC 120 (tout se tait en 5 ms), CC 121 (roue et pedale au repos),
    /// CC 123 (toutes les notes relachees) ; 120 et 123 vident l'accord
    /// accroche du bourdon Keys.
    pub fn midi(&mut self, data: [u8; 3]) {
        let [st, d1, d2] = data;
        match st & 0xF0 {
            0x90 if d2 > 0 => self.note_on(d1 & 0x7F, d2 as f32 / 127.0),
            0x80 | 0x90 => self.note_off(d1 & 0x7F),
            0xE0 => {
                let v = (((d2 as i32 & 0x7F) << 7) | (d1 as i32 & 0x7F)) - 8192;
                self.set_bend(v as f64 / 8192.0);
            }
            0xB0 => match d1 {
                64 => self.set_pedal(d2 >= 64),
                120 => self.all_off(),
                121 => {
                    self.set_bend(0.0);
                    self.set_pedal(false);
                }
                123 => self.release_all(),
                _ => {}
            },
            _ => {}
        }
    }

    /// La roue de hauteur, de -1 a 1 (multipliee par Bend Range).
    pub fn set_bend(&mut self, norm: f64) {
        self.bend = norm.clamp(-1.0, 1.0);
        let t = self.bend * bend_range_st(self.params[p::BEND_RANGE]);
        self.sm[BEND].set(t);
    }

    /// La pedale de maintien : levee, les fins de notes retenues tombent.
    pub fn set_pedal(&mut self, down: bool) {
        if down == self.pedal {
            return;
        }
        self.pedal = down;
        if !down {
            let d = self.deferred;
            self.deferred = [0; 2];
            for k in 0..128u8 {
                if d[(k / 64) as usize] & (1u64 << (k % 64)) != 0 {
                    self.note_off_from(k, false);
                }
            }
        }
    }

    /// Relache toutes les notes (CC 123), et l'accord accroche du bourdon
    /// Keys : le silence. Le bourdon Fixed n'est pas une note : il continue.
    pub fn release_all(&mut self) {
        self.stack.clear();
        self.deferred = [0; 2];
        if self.fixed() {
            return;
        }
        self.clear_latch();
        for i in 0..MAX_VOICES {
            self.release(i);
        }
    }

    /// Tout se tait en 5 ms (CC 120), l'accord accroche compris, puis les
    /// voix se rendent. Le bourdon Fixed, qui n'est pas une note, continue.
    pub fn all_off(&mut self) {
        self.stack.clear();
        self.deferred = [0; 2];
        self.clear_latch();
        let step = 1.0 / (TAIL_S * self.sr);
        let fixed = self.fixed();
        for (i, v) in self.voices.iter_mut().enumerate() {
            if v.active && v.fade_step == 0.0 && !(fixed && i == 0) {
                v.fade_step = step;
                v.held = false;
            }
        }
    }

    /// Le silence tout de suite (la remise a zero de l'hote) ; le bourdon
    /// repart de zero (Keys : sur l'accord accroche).
    pub fn kill(&mut self) {
        for v in self.voices.iter_mut() {
            v.active = false;
            v.dec.clear();
        }
        self.stack.clear();
        self.deferred = [0; 2];
        self.outgoing = 0;
        self.chord_wait = 0;
        self.out = Outputs::default();
        if self.drone {
            self.drone_start();
        }
    }

    fn note_on_from(&mut self, key: u8, vel: f64, from_hold: bool) {
        if self.drone {
            if !from_hold && self.keys {
                self.latch_on(key, vel);
            }
            return;
        }
        if self.mono {
            self.mono_on(key, vel, from_hold);
        } else {
            self.poly_on(key, vel, from_hold);
        }
        self.last_note = Some(key as f64);
    }

    fn note_off_from(&mut self, key: u8, from_hold: bool) {
        if self.drone {
            // Keys : la note reste accrochee ; seule la touche se leve.
            if !from_hold && self.keys {
                self.down[(key / 64) as usize] &= !(1u64 << (key % 64));
            }
            return;
        }
        if self.mono {
            self.stack.remove(key, from_hold);
            match self.stack.prio(self.priority()) {
                // Il reste une touche : la voix y revient, sans refrapper.
                Some(h) => {
                    let v = &mut self.voices[0];
                    if v.active && v.held {
                        v.key = h.key;
                        v.target = h.key as f64;
                        v.vel = h.vel;
                        v.from_hold = h.hold;
                    }
                }
                None => {
                    if self.voices[0].held {
                        self.release(0);
                    }
                }
            }
        } else {
            for i in 0..MAX_VOICES {
                let v = &self.voices[i];
                if v.active
                    && v.held
                    && v.key == key
                    && v.from_hold == from_hold
                    && v.fade_step == 0.0
                {
                    self.release(i);
                }
            }
        }
    }

    fn priority(&self) -> usize {
        bin(self.params[p::PRIORITY], 3)
    }

    fn glide_always(&self) -> bool {
        bin(self.params[p::GLIDE_MODE], 2) == 1
    }

    /// Polyphonie : la voix de cette touche (refrappee depuis son niveau),
    /// sinon une libre, sinon la plus ancienne qui relache, sinon la plus
    /// ancienne tenue ; ce qu'une voix prise sonnait part en traine.
    fn poly_on(&mut self, key: u8, vel: f64, from_hold: bool) {
        let poly = poly_of(self.params[p::POLY]);
        let others = self.voices[..MAX_VOICES]
            .iter()
            .any(|v| v.active && v.held && v.fade_step == 0.0);
        let glide_from = if self.glide_always() || others {
            self.last_note
        } else {
            None
        };
        let same = (0..poly).find(|&i| {
            let v = &self.voices[i];
            v.active && v.key == key && v.from_hold == from_hold && v.fade_step == 0.0
        });
        if let Some(i) = same {
            self.restrike(i, vel);
            return;
        }
        let vs = &self.voices[..poly];
        let i = vs
            .iter()
            .position(|v| !v.active)
            .or_else(|| {
                (0..poly)
                    .filter(|&i| !vs[i].held || vs[i].fade_step > 0.0)
                    .min_by_key(|&i| vs[i].age)
            })
            .or_else(|| (0..poly).min_by_key(|&i| vs[i].age))
            .unwrap_or(0);
        if self.voices[i].active {
            self.make_tail(i);
        }
        self.start(i, key, vel, from_hold, glide_from);
    }

    /// Monophonie (le Sound Gen, porte) : une pile de touches, une priorite ;
    /// une touche liee change la hauteur sans refrapper (legato), sinon la
    /// voix repart de zero et ce qu'elle sonnait part en traine.
    fn mono_on(&mut self, key: u8, vel: f64, from_hold: bool) {
        let was_empty = self.stack.is_empty();
        self.stack.push(Held {
            key,
            vel,
            hold: from_hold,
        });
        let Some(h) = self.stack.prio(self.priority()) else {
            return;
        };
        if h.key != key || h.hold != from_hold {
            // Une touche qui ne prend pas la priorite ne change rien.
            return;
        }
        let legato = self.params[p::LEGATO] >= 0.5 && !was_empty && self.voices[0].active;
        if legato {
            let v = &mut self.voices[0];
            v.key = key;
            v.target = key as f64;
            v.vel = vel;
            v.held = true;
            v.from_hold = from_hold;
            v.fade_step = 0.0;
            v.fade = 1.0;
            return;
        }
        let v0 = &self.voices[0];
        let had_pitch = v0.active || self.last_note.is_some();
        let from = if v0.active {
            v0.pitch
        } else {
            self.last_note.unwrap_or(key as f64)
        };
        let glide_from = (had_pitch && (self.glide_always() || !was_empty)).then_some(from);
        if self.voices[0].active {
            self.make_tail(0);
        }
        self.start(0, key, vel, from_hold, glide_from);
    }

    fn release(&mut self, i: usize) {
        let v = &mut self.voices[i];
        if v.active {
            v.held = false;
            v.stage = Stage::Release;
        }
    }

    /// Relache toutes les voix de notes et l'accord accroche (une frontiere
    /// de mode).
    fn release_notes(&mut self) {
        for i in 0..MAX_VOICES {
            self.release(i);
        }
        self.stack.clear();
        self.deferred = [0; 2];
        self.last_note = None;
        self.clear_latch();
    }

    /// Ce que la voix `i` sonnait part sur une traine qui s'eteint en 5 ms.
    fn make_tail(&mut self, i: usize) {
        let t = (MAX_VOICES..SLOTS)
            .find(|&t| !self.voices[t].active)
            .or_else(|| {
                (MAX_VOICES..SLOTS).min_by(|&a, &b| {
                    self.voices[a]
                        .fade
                        .partial_cmp(&self.voices[b].fade)
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
            })
            .unwrap_or(MAX_VOICES);
        let mut v = self.voices[i];
        v.held = false;
        if v.fade_step == 0.0 {
            v.fade_step = 1.0 / (TAIL_S * self.sr);
        }
        self.voices[t] = v;
        self.voices[i].active = false;
    }

    /// Une voix qui part de zero : enveloppe, phases (selon Phase), lecture
    /// au debut du son, filtre vide, clic arme.
    fn start(&mut self, i: usize, key: u8, vel: f64, from_hold: bool, glide_from: Option<f64>) {
        self.env_coefs();
        self.clock += 1;
        self.notes += 1;
        let seed = ((i as u64) << 40) ^ self.notes;
        let phase = bin(self.params[p::PHASE], 3);
        let env = self.envc;
        let geo: [(f64, f64); LAYERS] = std::array::from_fn(|l| self.read_start(l));
        let vg = 1.0 - vel_amp(&self.sm) * (1.0 - vel);
        let v = &mut self.voices[i];
        let keep_ph: [[f64; MAX_UNISON]; LAYERS] = std::array::from_fn(|l| v.lay[l].ph);
        *v = Voice {
            active: true,
            key,
            vel,
            from_hold,
            held: true,
            age: self.clock,
            stage: if env.delay > 0 {
                Stage::Delay
            } else {
                Stage::Attack
            },
            env: 0.0,
            count: env.delay,
            pitch: glide_from.unwrap_or(key as f64),
            target: key as f64,
            vg: Smooth::at(vg),
            vg_prev: vg,
            click: 0.0,
            rng: Rng::new(seed),
            ..Voice::default()
        };
        for (l, ls) in v.lay.iter_mut().enumerate() {
            for u in 0..MAX_UNISON {
                ls.ph[u] = match phase {
                    0 => v.rng.next(),
                    1 => 0.0,
                    _ => keep_ph[l][u],
                };
                ls.q[u] = ls.ph[u];
            }
            ls.pos = geo[l].0;
        }
    }

    /// La voix `i` refrappee depuis son niveau (la meme touche, un front de
    /// la porte, HOLD au bourdon) : les phases continuent, les sons repartent
    /// du debut en fondu par-dessus leur ancienne lecture, le clic se rearme.
    /// Une voix qui s'est tue ne se refrappe pas (le bourdon la relance :
    /// [`Engine03::drone_strike`]).
    fn restrike(&mut self, i: usize, vel: f64) {
        if !self.voices[i].active {
            return;
        }
        self.env_coefs();
        self.clock += 1;
        let env = self.envc;
        let geo: [(f64, f64); LAYERS] = std::array::from_fn(|l| self.read_start(l));
        let v = &mut self.voices[i];
        v.age = self.clock;
        v.vel = vel;
        v.held = true;
        v.stage = if env.delay > 0 {
            Stage::Delay
        } else {
            Stage::Attack
        };
        v.count = env.delay;
        v.click = 0.0;
        for (l, ls) in v.lay.iter_mut().enumerate() {
            if !ls.done && ls.age > 0.0 {
                ls.opos = ls.pos;
                ls.og = 1.0;
            }
            ls.pos = geo[l].0;
            ls.age = 0.0;
            ls.eg = 1.0;
            ls.done = false;
        }
    }

    /// La position de depart du son de la couche `l` (trames) et le sens.
    fn read_start(&self, l: usize) -> (f64, f64) {
        let Some(s) = self.samples[l].as_ref() else {
            return (0.0, 1.0);
        };
        let c = geometry(&self.params, l, s);
        (c.start, c.dir)
    }

    // -----------------------------------------------------------------------
    // Le bourdon.

    /// Notes ou bourdon, mono ou poly, Fixed ou Keys : le jeu qui change.
    fn decide(&mut self) {
        let drone = bin(self.params[p::TRIGGER], 2) == 1;
        let mono = poly_of(self.params[p::POLY]) == 1;
        let keys = bin(self.params[p::DRONE_PITCH], 2) == 1;
        if drone && self.drone {
            // Le bourdon reste le bourdon. Fixed <-> Keys : l'accord se
            // relache ; Fixed rallume la voix 0, Keys relache la note fixe et
            // attend une note. Poly borne l'accord.
            self.mono = mono;
            if keys != self.keys {
                self.forget_latch();
                self.keys = keys;
                if keys {
                    self.release(0);
                } else {
                    self.drone_start();
                }
            } else if keys {
                self.latch_trim(poly_of(self.params[p::POLY]));
            }
            return;
        }
        self.keys = keys;
        if drone == self.drone && mono == self.mono {
            return;
        }
        self.release_notes();
        let was = self.drone;
        self.drone = drone;
        self.mono = mono;
        if drone && !was {
            self.drone_start();
        }
    }

    /// Le bourdon Fixed : une note qui tient, sans note jouee.
    fn fixed(&self) -> bool {
        self.drone && !self.keys
    }

    /// La note que tient la voix `i` au bourdon, et sa velocite (`None` :
    /// aucune) : Fixed, la voix 0 sur Drone Note ; Keys, sa note accrochee.
    fn drone_note(&self, i: usize) -> Option<(u8, f64)> {
        if self.keys {
            self.latch[i].map(|l| (l.key, l.vel))
        } else {
            (i == 0).then(|| (note_of(self.params[p::DRONE_NOTE]), 1.0))
        }
    }

    /// Le bourdon part : Fixed, la voix 0 sur Drone Note (ce qu'elle
    /// sonnait garde son relachement sur une voix libre, sinon part en
    /// traine) ; Keys, les notes accrochees (aucune : le silence). La porte
    /// repart avec lui.
    fn drone_start(&mut self) {
        if !self.keys && self.voices[0].active {
            match (1..MAX_VOICES).find(|&j| !self.voices[j].active && self.latch[j].is_none()) {
                Some(j) => {
                    self.voices[j] = self.voices[0];
                    self.voices[0].active = false;
                }
                None => self.make_tail(0),
            }
        }
        self.drone_strike();
        if self.gate_active() && !self.gate_reset() {
            self.drone_release();
        }
    }

    /// Le bourdon refrappe (la porte s'ouvre ou s'eteint, HOLD) : chaque voix
    /// du bourdon depuis son niveau, ou de zero si elle s'etait tue.
    fn drone_strike(&mut self) {
        for i in 0..MAX_VOICES {
            let Some((key, vel)) = self.drone_note(i) else {
                continue;
            };
            let v = &self.voices[i];
            if v.active && v.fade_step == 0.0 {
                self.restrike(i, vel);
            } else {
                if v.active {
                    self.make_tail(i);
                }
                self.start(i, key, vel, false, None);
            }
        }
    }

    /// Les voix du bourdon se relachent (la porte se ferme).
    fn drone_release(&mut self) {
        for i in 0..MAX_VOICES {
            if self.drone_note(i).is_some() {
                self.release(i);
            }
        }
    }

    /// Fixed : la voix 0 rejoint Drone Note, sans refrappe (Glide la fait
    /// glisser).
    fn retarget_drone(&mut self) {
        let k = note_of(self.params[p::DRONE_NOTE]);
        let v = &mut self.voices[0];
        v.key = k;
        v.target = k as f64;
    }

    /// Keys : une note jouee s'accroche. Si des touches sont enfoncees, elle
    /// s'ajoute a l'accord ; sinon elle ouvre un accord neuf, et l'accord
    /// d'avant tient encore `CHORD_S` avant de se relacher (une de ses notes
    /// jouee dans ce delai continue sans refrappe). Au-dela de Poly, la plus
    /// ancienne se relache. Une note remplacee par une seule glisse (Glide).
    fn latch_on(&mut self, key: u8, vel: f64) {
        let fresh = self.down == [0; 2];
        self.down[(key / 64) as usize] |= 1u64 << (key % 64);
        let poly = poly_of(self.params[p::POLY]);
        let was_empty = self.latch.iter().all(Option::is_none);
        if fresh {
            self.chord_close();
            for i in 0..MAX_VOICES {
                if self.latch[i].take().is_some() {
                    self.outgoing |= 1 << i;
                }
            }
            self.chord_wait = ((CHORD_S * self.sr).round() as usize).max(1);
        }
        if self.latch.iter().flatten().any(|l| l.key == key) {
            return;
        }
        self.order += 1;
        let entry = Latch {
            key,
            vel,
            order: self.order,
        };
        // Une note de l'accord d'avant : sa voix continue, sans refrappe.
        let back = (0..MAX_VOICES).find(|&i| {
            let v = &self.voices[i];
            self.outgoing & (1 << i) != 0 && v.active && v.fade_step == 0.0 && v.key == key
        });
        if let Some(i) = back {
            self.outgoing &= !(1 << i);
            self.latch[i] = Some(entry);
            self.voices[i].vel = vel;
            self.latch_trim(poly);
            self.gate_wait(i);
            return;
        }
        // Une note remplacee par une seule : la voix glisse vers la nouvelle,
        // sans refrappe. Un accord ne glisse pas.
        if dh_s(self.params[p::GLIDE]) > 0.0 {
            let from = if fresh && self.outgoing.count_ones() == 1 {
                Some(self.outgoing.trailing_zeros() as usize)
            } else if !fresh && poly == 1 {
                (0..MAX_VOICES).find(|&i| self.latch[i].is_some())
            } else {
                None
            };
            if let Some(i) = from
                && self.voices[i].active
                && self.voices[i].fade_step == 0.0
            {
                self.outgoing &= !(1 << i);
                self.latch[i] = Some(entry);
                let v = &mut self.voices[i];
                v.key = key;
                v.target = key as f64;
                v.vel = vel;
                self.gate_wait(i);
                return;
            }
        }
        if poly == 1 {
            // Mono : rien a attendre, la note d'avant se relache tout de suite.
            self.chord_close();
        }
        self.latch_trim(poly - 1);
        let i = self.latch_slot();
        self.outgoing &= !(1 << i);
        if self.voices[i].active {
            self.make_tail(i);
        }
        self.start(i, key, vel, false, None);
        self.latch[i] = Some(entry);
        // Un bourdon qui part du silence : la porte repart avec lui.
        if was_empty && self.gate_active() {
            self.gate_reset();
        }
        self.gate_wait(i);
    }

    /// Porte fermee : la voix accrochee `i` se relache et attend qu'elle
    /// s'ouvre (toutes les voix du bourdon battent ensemble).
    fn gate_wait(&mut self, i: usize) {
        if self.gate_active() && !self.gate_open {
            self.release(i);
        }
    }

    /// L'accord garde au plus `max` notes : les plus anciennes se relachent.
    fn latch_trim(&mut self, max: usize) {
        while self.latch.iter().flatten().count() > max {
            let Some(i) = (0..MAX_VOICES)
                .filter(|&i| self.latch[i].is_some())
                .min_by_key(|&i| self.latch[i].map_or(0, |l| l.order))
            else {
                break;
            };
            self.latch[i] = None;
            self.release(i);
        }
    }

    /// La voix d'une note qui s'accroche : une libre, sinon la plus ancienne
    /// qui relache hors de l'accord, sinon la plus ancienne de l'accord
    /// d'avant ; ce qu'elle sonnait part en traine.
    fn latch_slot(&self) -> usize {
        let vs = &self.voices[..MAX_VOICES];
        let mine = |i: usize| self.latch[i].is_some();
        let leaving = |i: usize| self.outgoing & (1 << i) != 0;
        (0..MAX_VOICES)
            .find(|&i| !vs[i].active && !mine(i))
            .or_else(|| {
                (0..MAX_VOICES)
                    .filter(|&i| !mine(i) && !leaving(i))
                    .min_by_key(|&i| vs[i].age)
            })
            .or_else(|| {
                (0..MAX_VOICES)
                    .filter(|&i| !mine(i))
                    .min_by_key(|&i| vs[i].age)
            })
            .unwrap_or(0)
    }

    /// L'accord d'avant se relache (son delai est passe, ou un autre accord
    /// s'ouvre).
    fn chord_close(&mut self) {
        for i in 0..MAX_VOICES {
            if self.outgoing & (1 << i) != 0 {
                self.release(i);
            }
        }
        self.outgoing = 0;
        self.chord_wait = 0;
    }

    /// Le delai de l'accord d'avant avance de `n` echantillons.
    fn chord_advance(&mut self, n: usize) {
        if self.outgoing != 0 {
            self.chord_wait = self.chord_wait.saturating_sub(n);
            if self.chord_wait == 0 {
                self.chord_close();
            }
        }
    }

    /// L'accord accroche se vide, sans toucher aux voix (relachees ou
    /// eteintes a part).
    fn clear_latch(&mut self) {
        self.latch = [None; MAX_VOICES];
        self.outgoing = 0;
        self.chord_wait = 0;
        self.down = [0; 2];
    }

    fn hold_edge(&mut self, on: bool) {
        if self.drone {
            if on {
                self.drone_strike();
            }
            return;
        }
        if on {
            self.hold_key = note_of(self.params[p::DRONE_NOTE]);
            self.note_on_from(self.hold_key, 1.0, true);
        } else {
            self.note_off_from(self.hold_key, true);
        }
    }

    /// La porte repart : ouverte au debut de son cycle, ou la ou le transport
    /// la place s'il joue. Rend son etat.
    fn gate_reset(&mut self) -> bool {
        self.gate_ph = self.gate_locked().unwrap_or(0.0);
        self.gate_open = self.gate_ph < gate_duty(self.params[p::GATE_DUTY]);
        self.gate_open
    }

    /// La porte s'allume sous un bourdon qui sonne : il se refrappe si elle
    /// s'ouvre, relache sinon.
    fn gate_start(&mut self) {
        if self.gate_reset() {
            self.drone_strike();
        } else {
            self.drone_release();
        }
    }

    /// La division de la porte calee au tempo, en noires (`None` : libre).
    fn gate_div(&self) -> Option<f64> {
        let k = bin(self.params[p::GATE_SYNC], 10);
        let d = gate_sync_beats(k, self.tr.bar_beats());
        (d > 0.0).then_some(d)
    }

    /// La phase de la porte dictee par la position du transport.
    fn gate_locked(&self) -> Option<f64> {
        let div = self.gate_div()?;
        if !self.tr.playing {
            return None;
        }
        let b = self.tr.beats.map(|_| self.beats)?;
        let origin = self.tr.bar_start.unwrap_or(0.0);
        Some(((b - origin) / div).rem_euclid(1.0))
    }

    fn gate_inc(&self) -> f64 {
        match self.gate_div() {
            Some(div) => self.tr.tempo() / 60.0 / div / self.sr,
            None => gate_hz(self.params[p::GATE_RATE]) / self.sr,
        }
    }

    fn gate_active(&self) -> bool {
        self.drone && self.params[p::GATE] >= 0.5
    }

    /// Les echantillons avant le prochain front de la porte.
    fn gate_next(&self) -> Option<usize> {
        if !self.gate_active() {
            return None;
        }
        let inc = self.gate_inc();
        if inc <= 0.0 {
            return None;
        }
        let duty = gate_duty(self.params[p::GATE_DUTY]);
        let to = if self.gate_open { duty } else { 1.0 };
        Some((((to - self.gate_ph) / inc).ceil().max(0.0)) as usize)
    }

    /// Avance la porte de `n` echantillons ; un front atteint se joue.
    fn gate_advance(&mut self, n: usize) {
        if !self.gate_active() {
            return;
        }
        self.gate_ph += self.gate_inc() * n as f64;
        self.gate_edges();
    }

    fn gate_edges(&mut self) {
        let duty = gate_duty(self.params[p::GATE_DUTY]);
        if self.gate_ph >= 1.0 - 1e-12 {
            self.gate_ph = (self.gate_ph - 1.0).max(0.0);
            self.gate_open = true;
            self.drone_strike();
        } else if self.gate_open && self.gate_ph >= duty - 1e-12 {
            self.gate_open = false;
            self.drone_release();
        }
    }

    /// Le transport arrive : la porte calee se recale sur la position. Notre
    /// propre horloge suit le tempo : a quelques echantillons pres elle a
    /// raison (la recaler a chaque bloc ferait des doubles frappes autour
    /// d'un front) ; un vrai saut (le depart de la lecture, un deplacement,
    /// une boucle) la replace, ouverte ou fermee selon la nouvelle phase.
    fn gate_relock(&mut self) {
        if !self.gate_active() {
            return;
        }
        let Some(ph) = self.gate_locked() else {
            return;
        };
        let d = (ph - self.gate_ph + 0.5).rem_euclid(1.0) - 0.5;
        if d.abs() <= 4.0 * self.gate_inc() {
            return;
        }
        self.gate_ph = ph;
        let open = ph < gate_duty(self.params[p::GATE_DUTY]);
        if open && !self.gate_open {
            self.gate_open = true;
            self.drone_strike();
        } else if !open && self.gate_open {
            self.gate_open = false;
            self.drone_release();
        }
    }

    // -----------------------------------------------------------------------
    // La structure (ce qui change au fond d'un plongeon).

    fn restructure(&mut self) {
        let change = self.want != self.cur || self.pending.iter().any(|x| x.is_some());
        if !change {
            return;
        }
        if self.voices.iter().any(|v| v.active) {
            self.ducking = true;
        } else {
            self.apply_structure();
        }
    }

    fn apply_structure(&mut self) {
        let old = self.cur;
        self.cur = self.want;
        let mut fresh = [false; LAYERS];
        for (l, slot) in self.pending.iter_mut().enumerate() {
            if let Some(s) = slot.take() {
                self.samples[l] = s;
                fresh[l] = true;
            }
            fresh[l] |= old.mode[l] != self.cur.mode[l];
        }
        let geo: [(f64, f64); LAYERS] = std::array::from_fn(|l| self.read_start(l));
        let os_change = old.aa != self.cur.aa;
        let reseed: [bool; LAYERS] =
            std::array::from_fn(|l| fresh[l] || os_change || old.uni[l] != self.cur.uni[l]);
        for v in self.voices.iter_mut() {
            if os_change {
                v.dec.clear();
            }
            for (l, ls) in v.lay.iter_mut().enumerate() {
                if reseed[l] {
                    ls.fresh = true;
                }
                if fresh[l] {
                    ls.pos = geo[l].0;
                    ls.age = 0.0;
                    ls.og = 0.0;
                    ls.eg = 1.0;
                    ls.done = false;
                    for gr in ls.grains.iter_mut() {
                        gr.on = false;
                    }
                    ls.next_grain = 0.0;
                }
            }
        }
        self.ducking = false;
    }

    fn auto_gain_target(&self) -> f64 {
        if self.params[p::AUTO_GAIN] < 0.5 {
            return 1.0;
        }
        let sum: f64 = (0..LAYERS)
            .map(|l| {
                let on = layer_on(l).map_or(1.0, |i| self.sm[i].z);
                on * self.sm[layer_param(l, g::LEVEL)].z
            })
            .sum();
        if sum > 1.0 { 1.0 / sum } else { 1.0 }
    }

    // -----------------------------------------------------------------------
    // Le rendu.

    fn env_coefs(&mut self) {
        let tempo = self.tr.tempo();
        let key = (tempo.to_bits(), self.tr.bar_beats().to_bits());
        if self.env_key == Some(key) {
            return;
        }
        self.env_key = Some(key);
        let pr = &self.params;
        let sr = self.sr;
        let sync = bin(pr[p::AMP_SYNC], 8);
        let div = crate::amp_sync_beats(sync, self.tr.bar_beats()) * 60.0 / tempo;
        let t = |i: usize, lo: usize, law: fn(f64) -> f64| {
            if sync > 0 {
                crate::env_steps(pr[i], lo) as f64 * div
            } else {
                law(pr[i])
            }
        };
        let a = t(p::ATTACK, 1, time_s).max(1e-4);
        let d = t(p::DECAY, 1, time_s).max(1e-4);
        let rl = t(p::RELEASE, 1, time_s).max(1e-4);
        let dl = t(p::AMP_DELAY, 0, dh_s);
        let hd = t(p::AMP_HOLD, 0, dh_s);
        self.envc = EnvC {
            atk: 1.0 / (a * sr),
            dec: 1.0 - (-4.0 / (d * sr)).exp(),
            rel: 1.0 - (-4.0 / (rl * sr)).exp(),
            delay: (dl * sr).round() as u32,
            hold: (hd * sr).round() as u32,
        };
    }

    /// Remplit `l` et `r` (ecrases). Aucune allocation.
    pub fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let n = l.len().min(r.len());
        l[..n].fill(0.0);
        r[..n].fill(0.0);
        self.env_coefs();
        if self.lock {
            self.lock = false;
            self.gate_relock();
        }
        let mut at = 0;
        while at < n {
            let mut len = (n - at).min(TICK);
            if let Some(e) = self.gate_next() {
                if e == 0 {
                    self.gate_edges();
                    if self.gate_next() == Some(0) {
                        // Une porte plus courte qu'un echantillon : on avance.
                        self.gate_ph += self.gate_inc();
                    }
                    continue;
                }
                len = len.min(e);
            }
            if self.outgoing != 0 {
                // L'accord d'avant se relache a son echantillon.
                len = len.min(self.chord_wait.max(1));
            }
            self.tick(&mut l[at..at + len], &mut r[at..at + len]);
            self.gate_advance(len);
            self.chord_advance(len);
            if self.tr.playing && self.tr.beats.is_some() {
                self.beats += self.tr.tempo() / 60.0 * len as f64 / self.sr;
            }
            at += len;
        }
        self.outputs_update(&l[..n], &r[..n]);
    }

    fn outputs_update(&mut self, l: &[f32], r: &[f32]) {
        let mut env: f64 = 0.0;
        let mut count = 0;
        for v in self.voices[..MAX_VOICES].iter().filter(|v| v.active) {
            env = env.max(v.env * v.fade);
            count += 1;
        }
        let blk = l.iter().chain(r.iter()).fold(0f32, |m, x| m.max(x.abs())) as f64;
        // -20 dB en 300 ms.
        let d = (-std::f64::consts::LN_10 * l.len() as f64 / (0.3 * self.sr)).exp();
        let mut peak = (self.out.peak * d).max(blk);
        if peak < 1e-9 {
            peak = 0.0;
        }
        self.out = Outputs {
            env: env.min(1.0),
            peak: peak.min(1.0),
            voices: count as f64 / MAX_VOICES as f64,
        };
    }

    /// Un tick (32 echantillons au plus) : les lisseurs, ce qui glisse, puis
    /// chaque voix.
    fn tick(&mut self, out_l: &mut [f32], out_r: &mut [f32]) {
        let n = out_l.len();
        if n == 0 {
            return;
        }
        let kk = self.kt[n];
        // Le plongeon : au fond, la structure change.
        let duck0 = self.duck;
        let step = n as f64 / (DUCK_S * self.sr);
        if self.ducking {
            self.duck = (self.duck - step).max(0.0);
            if self.duck <= 0.0 {
                self.apply_structure();
            }
        } else if self.duck < 1.0 {
            self.duck = (self.duck + step).min(1.0);
        }
        let duck1 = self.duck;
        self.sm[AGAIN].set(self.auto_gain_target());
        for s in self.sm.iter_mut() {
            s.tick(kk);
        }
        if !self.voices.iter().any(|v| v.active) {
            // Rien ne sonne : la sortie est deja nulle, et le prochain tick
            // qui sonne repart des valeurs du moment, sans glissade.
            self.rfresh = true;
            return;
        }
        let mut c = self.ctx(n, kk);
        // Ce qui glisse : de la fin du tick d'avant a la fin de celui-ci.
        let mut rn = [0.0; r::N];
        self.ramps(&c, &mut rn);
        rn[r::DUCK] = duck1;
        if self.rfresh {
            self.rprev = rn;
            self.rprev[r::DUCK] = duck0;
            self.rfresh = false;
        }
        self.rprev[r::DUCK] = duck0;
        for i in 0..r::N {
            c.r0[i] = self.rprev[i];
            c.rd[i] = (rn[i] - self.rprev[i]) / n as f64;
        }
        self.rprev = rn;
        let live = |i: usize| c.r0[i] != 0.0 || rn[i] != 0.0;
        let audible: [bool; LAYERS] =
            std::array::from_fn(|l| live(r::at(l, r::GL)) || live(r::at(l, r::GR)));
        let fm: [bool; LAYERS] = std::array::from_fn(|l| live(r::at(l, r::FM)));
        c.audible = audible;
        c.needed[0] = audible[0];
        c.needed[1] = audible[1] || (c.needed[0] && fm[0]);
        c.needed[2] = audible[2] || (c.needed[1] && fm[1]);

        let mut acc = [[0.0f64; TICK]; 2];
        let sh = Shared {
            gtab: &self.gtab,
            samples: &self.samples,
        };
        for v in self.voices.iter_mut() {
            if v.active {
                render_voice(v, &c, &sh, &mut acc);
            }
        }
        for s in 0..n {
            let g = c.v(r::MASTER, s) * c.v(r::DUCK, s);
            out_l[s] = (acc[0][s] * g) as f32;
            out_r[s] = (acc[1][s] * g) as f32;
        }
    }

    /// Ce qui est pose pour le tick.
    fn ctx(&self, n: usize, kk: f64) -> Ctx {
        let pr = &self.params;
        let os = if self.cur.aa == 2 { 2 } else { 1 };
        let rc = self.rc[os - 1];
        let sm = |i: usize| self.sm[i].z;
        let glide = dh_s(pr[p::GLIDE]);
        let lay: [LayCtl; LAYERS] = std::array::from_fn(|l| {
            let q = |gi: usize| pr[layer_param(l, gi)];
            let xq = |k: usize| pr[layer_x(l, k)];
            let mode = self.cur.mode[l];
            let uni = self.cur.uni[l];
            let det = sm(layer_param(l, g::DETUNE)) * 0.5;
            let ufac = std::array::from_fn(|u| {
                if u < uni && uni > 1 {
                    let spread = u as f64 / (uni - 1) as f64 * 2.0 - 1.0;
                    (spread * det / 12.0).exp2()
                } else {
                    1.0
                }
            });
            let mut c = LayCtl {
                mode,
                uni,
                ufac,
                pitch: sm(layer_param(l, g::PITCH)) + sm(layer_x(l, x::PITCH_MOD)),
                fine: sm(layer_x(l, x::FINE)) / 100.0,
                follow: xq(x::FOLLOW) >= 0.5,
                base: note_of(xq(x::BASE)) as f64,
                snap: xq(x::SNAP) >= 0.5,
                ..LayCtl::default()
            };
            if let Some(s) = self.samples[l].as_ref().filter(|s| s.frames() > 1) {
                let geo = geometry(pr, l, s);
                c = LayCtl {
                    period: rc.sr / (2.0 + 98.0 * q(g::DENSITY)),
                    glen: grain_ms(q(g::SIZE)) * 0.001 * rc.sr,
                    spray: q(g::SPRAY),
                    ..geo.with(c)
                };
            }
            c
        });
        let lam = (WAVE_BUDGET[os - 1] * rc.sr / 440.0).log2();
        Ctx {
            n,
            os,
            r0: [0.0; r::N],
            rd: [0.0; r::N],
            lay,
            needed: [false; LAYERS],
            audible: [false; LAYERS],
            cut_oct: CUT_OCT * sm(p::CUTOFF),
            key_track: sm(p::KEY_TRACK),
            vel_cut: 2.0 * sm(p::VEL_CUTOFF) - 1.0,
            vel_amp: sm(p::VEL_AMP),
            bend: sm(BEND),
            scale: bin(pr[p::SCALE], 17),
            root: bin(pr[p::SCALE_ROOT], 12),
            ftype: self.cur.ftype,
            aa: self.cur.aa,
            sus: pr[p::SUSTAIN],
            glide_k: if glide <= 0.0 {
                1.0
            } else {
                1.0 - (-(n as f64) / (glide * self.sr)).exp()
            },
            kk,
            env: self.envc,
            rc,
            lam,
            tabs: self.tabs,
            wt: self.wt,
        }
    }

    /// Les valeurs qui glissent, a la fin du tick.
    fn ramps(&self, c: &Ctx, rn: &mut [f64; r::N]) {
        let sm = |i: usize| self.sm[i].z;
        for (l, lc) in c.lay.iter().enumerate() {
            let on = layer_on(l).map_or(1.0, sm);
            let level = on * sm(layer_param(l, g::LEVEL));
            let pan = 2.0 * sm(layer_x(l, x::PAN)) - 1.0;
            let bl = if pan <= 0.0 { 1.0 } else { 1.0 - pan };
            let br = if pan >= 0.0 { 1.0 } else { 1.0 + pan };
            rn[r::at(l, r::GL)] = level * bl;
            rn[r::at(l, r::GR)] = level * br;
            rn[r::at(l, r::SHAPE)] = sm(layer_param(l, g::SHAPE));
            rn[r::at(l, r::POS)] = sm(layer_param(l, g::POSITION));
            rn[r::at(l, r::WARP)] = sm(layer_param(l, g::WARP));
            rn[r::at(l, r::NOISE)] = sm(layer_x(l, x::NOISE));
            rn[r::at(l, r::COLOR)] = sm(layer_x(l, x::COLOR));
            rn[r::at(l, r::FM)] = sm(layer_x(l, x::FM));
            let spread = sm(layer_x(l, x::SPREAD));
            let uni = lc.uni;
            let norm = 1.4 / (uni as f64).sqrt();
            for u in 0..MAX_UNISON {
                let (gl, gr) = if u < uni {
                    let sp = if uni > 1 {
                        u as f64 / (uni - 1) as f64 * 2.0 - 1.0
                    } else {
                        0.0
                    };
                    let pan = 0.5 + 0.5 * sp * spread;
                    ((1.0 - pan).sqrt() * norm, pan.sqrt() * norm)
                } else {
                    (0.0, 0.0)
                };
                rn[r::ug(l, u, 0)] = gl;
                rn[r::ug(l, u, 1)] = gr;
            }
        }
        rn[r::ENV] = sm(p::ENV) * 0.5 * CUT_OCT;
        rn[r::K] = 2.0 - 1.98 * sm(p::RESO).clamp(0.0, 1.0);
        rn[r::DRIVE] = sm(p::DRIVE);
        rn[r::CLICK] = sm(p::CLICK);
        rn[r::MASTER] = sm(p::LEVEL) * 0.5 * sm(AGAIN);
    }
}

/// La geometrie du son d'une couche (le Sound Gen, « la geometrie »).
#[derive(Clone, Copy, Debug)]
struct Geo {
    frames: f64,
    a: f64,
    b: f64,
    la: f64,
    lb: f64,
    ll: f64,
    xn: f64,
    looped: bool,
    dir: f64,
    start: f64,
    smp_k: f64,
}

impl Geo {
    fn with(self, c: LayCtl) -> LayCtl {
        LayCtl {
            frames: self.frames,
            a: self.a,
            b: self.b,
            la: self.la,
            lb: self.lb,
            ll: self.ll,
            xn: self.xn,
            looped: self.looped,
            dir: self.dir,
            smp_k: self.smp_k,
            ..c
        }
    }
}

/// La plage jouee (Start, Length : fractions du son), la boucle (Loop
/// Start/End : fractions de la plage) et son fondu, le sens.
fn geometry(pr: &[f64; N_PARAMS], l: usize, s: &Sample) -> Geo {
    let q = |gi: usize| pr[layer_param(l, gi)];
    let xq = |k: usize| pr[layer_x(l, k)];
    let frames = s.frames() as f64;
    let mut a = q(g::START) * frames;
    let b = (a + q(g::LENGTH).max(0.001) * frames).min(frames - 1.0);
    if a > b - 2.0 {
        a = (b - 2.0).max(0.0);
    }
    let dir = if xq(x::REVERSE) >= 0.5 { -1.0 } else { 1.0 };
    let (ls, le) = (xq(x::LOOP_START), xq(x::LOOP_END));
    let la = a + ls.min(le) * (b - a);
    let lb = a + ls.max(le) * (b - a);
    let xn = (xfade_ms(xq(x::XFADE)) * 0.001 * s.rate).min((lb - la) * 0.5);
    let base = note_of(xq(x::BASE)) as f64;
    Geo {
        frames,
        a,
        b,
        la,
        lb,
        ll: lb - la - xn,
        xn,
        looped: q(g::LOOP) >= 0.5 && lb - la >= 2.0,
        dir,
        start: if dir > 0.0 { a } else { b },
        smp_k: s.rate / (440.0 * ((base - 69.0) / 12.0).exp2()),
    }
}

/// Ce qui ne change qu'au fond d'un plongeon.
fn structure(pr: &[f64; N_PARAMS]) -> Structure {
    Structure {
        mode: std::array::from_fn(|l| Mode::of(pr[layer_param(l, g::MODE)])),
        uni: std::array::from_fn(|l| unison_of(pr[layer_param(l, g::VOICES)])),
        ftype: bin(pr[p::FILTER_TYPE], 6),
        aa: bin(pr[p::ANTI_ALIAS], 3),
    }
}

fn is_structural(i: usize) -> bool {
    if let Some((_, gi)) = crate::gen_of(i) {
        return gi == g::MODE || gi == g::VOICES;
    }
    matches!(i, p::FILTER_TYPE | p::ANTI_ALIAS)
}

/// La valeur que lisse le lisseur d'un reglage (`None` : pas lisse). Pitch
/// se lisse en demi-tons (ses pas glissent), la FM en tours, B On et C On
/// en 0/1 (une couche entre et sort en fondu).
fn domain(i: usize, v: f64) -> Option<f64> {
    if let Some((_, gi)) = crate::gen_of(i) {
        return match gi {
            g::PITCH => Some(pitch_st(v)),
            g::SHAPE | g::DETUNE | g::POSITION | g::WARP | g::LEVEL => Some(v),
            _ => None,
        };
    }
    if let Some((l, k)) = crate::x_of(i) {
        return match k {
            x::FINE => Some(crate::fine_ct(v)),
            x::PITCH_MOD => Some(pitch_mod_st(v)),
            x::FM => Some(fm_turns(l, v)),
            x::PAN | x::SPREAD | x::NOISE | x::COLOR => Some(v),
            _ => None,
        };
    }
    match i {
        p::B_ON | p::C_ON => Some(if v >= 0.5 { 1.0 } else { 0.0 }),
        p::CUTOFF
        | p::RESO
        | p::DRIVE
        | p::ENV
        | p::LEVEL
        | p::VEL_AMP
        | p::CLICK
        | p::KEY_TRACK
        | p::VEL_CUTOFF => Some(v),
        _ => None,
    }
}

fn vel_amp(sm: &[Smooth; N_SM]) -> f64 {
    sm[p::VEL_AMP].z
}

// ---------------------------------------------------------------------------
// Le rendu d'une voix, pour un tick.

fn render_voice(v: &mut Voice, c: &Ctx, sh: &Shared, acc: &mut [[f64; TICK]; 2]) {
    let n = c.n;
    // Le glide : un pole par tick (le Sound Gen, au bloc).
    if v.pitch != v.target {
        v.pitch += (v.target - v.pitch) * c.glide_k;
        if (v.target - v.pitch).abs() < 1e-4 {
            v.pitch = v.target;
        }
    }
    let fb_end =
        c.cut_oct + c.key_track * (v.pitch - 69.0) / 12.0 + c.vel_cut * (v.vel - 1.0) * 4.0;
    v.vg.set(1.0 - c.vel_amp * (1.0 - v.vel));
    v.vg.tick(c.kk);
    if v.fresh {
        v.fb_prev = fb_end;
        v.vg_prev = v.vg.z;
    }
    let dfb = (fb_end - v.fb_prev) / n as f64;
    let dvg = (v.vg.z - v.vg_prev) / n as f64;
    let nsub = (n * c.os) as f64;
    for l in 0..LAYERS {
        if c.needed[l] {
            layer_prep(v, l, c, sh, nsub);
        }
    }
    v.fresh = false;
    let (fb0, vg0) = (v.fb_prev, v.vg_prev);
    v.fb_prev = fb_end;
    v.vg_prev = v.vg.z;
    let e = c.env;
    let one_shot = (0..LAYERS).any(|l| c.audible[l] && c.lay[l].mode == Mode::Sample);

    for s in 0..n {
        // L'enveloppe.
        match v.stage {
            Stage::Delay => {
                if v.count <= 1 {
                    v.stage = Stage::Attack;
                } else {
                    v.count -= 1;
                }
            }
            Stage::Attack => {
                v.env += e.atk;
                if v.env >= 1.0 {
                    v.env = 1.0;
                    if e.hold > 0 {
                        v.count = e.hold;
                        v.stage = Stage::Hold;
                    } else {
                        v.stage = Stage::Decay;
                    }
                }
            }
            Stage::Hold => {
                if v.count <= 1 {
                    v.stage = Stage::Decay;
                } else {
                    v.count -= 1;
                }
            }
            Stage::Decay => {
                v.env += (c.sus - v.env) * e.dec;
                if c.sus <= 0.0 && v.env < ENV_END {
                    v.active = false;
                    return;
                }
            }
            Stage::Release => {
                v.env -= v.env * e.rel;
                if v.env < ENV_END {
                    v.active = false;
                    return;
                }
            }
        }
        // Les generateurs, au taux de base ou surechantillonnes.
        let (a, b) = if c.os == 2 {
            let (a0, b0) = gen_step(v, c, sh, s);
            let (a1, b1) = gen_step(v, c, sh, s);
            let d = c.v(r::DRIVE, s);
            v.dec.push(
                [dsp::drive(a0, d), dsp::drive(a1, d)],
                [dsp::drive(b0, d), dsp::drive(b1, d)],
            )
        } else {
            let (a, b) = gen_step(v, c, sh, s);
            let d = c.v(r::DRIVE, s);
            (dsp::drive(a, d), dsp::drive(b, d))
        };
        // Tout ce qui jouait une fois a fini : la voix se relache.
        if one_shot
            && v.stage != Stage::Release
            && (0..LAYERS).all(|l| !c.audible[l] || c.lay[l].mode != Mode::Sample || v.lay[l].done)
            && (0..LAYERS).all(|l| !c.audible[l] || c.lay[l].mode == Mode::Sample)
        {
            v.stage = Stage::Release;
        }
        // Le filtre (TPT SVF), sa coupure en octaves.
        let oct = fb0 + dfb * (s + 1) as f64 + c.v(r::ENV, s) * v.env;
        let gg = sh.gtab.at(oct);
        let k = c.v(r::K, s);
        let (a, b) = filter(&mut v.ic, c.ftype, gg, k, a, b);
        // L'ampli.
        let mut amp = v.env * (vg0 + dvg * (s + 1) as f64);
        if v.fade_step > 0.0 {
            v.fade -= v.fade_step;
            if v.fade <= 0.0 {
                v.active = false;
                return;
            }
            amp *= v.fade;
        }
        acc[0][s] += a * amp;
        acc[1][s] += b * amp;
    }
}

/// Le filtre d'une voix : LP, LP24, BP, HP, Notch ou rien.
#[inline]
fn filter(ic: &mut [[f64; 4]; 2], ftype: usize, g: f64, k: f64, a: f64, b: f64) -> (f64, f64) {
    if ftype == 5 {
        return (a, b);
    }
    let a1 = 1.0 / (1.0 + g * (g + k));
    let mut out = [a, b];
    for (ch, x) in out.iter_mut().enumerate() {
        let st = &mut ic[ch];
        if ftype == 1 {
            // LP24 : un premier etage de Butterworth, le second porte la
            // resonance.
            let k1 = std::f64::consts::SQRT_2;
            let a0 = 1.0 / (1.0 + g * (g + k1));
            let v1 = a0 * (st[0] + g * (*x - st[1]));
            let v2 = st[1] + g * v1;
            st[0] = 2.0 * v1 - st[0];
            st[1] = 2.0 * v2 - st[1];
            let w1 = a1 * (st[2] + g * (v2 - st[3]));
            let w2 = st[3] + g * w1;
            st[2] = 2.0 * w1 - st[2];
            st[3] = 2.0 * w2 - st[3];
            *x = w2;
        } else {
            let v1 = a1 * (st[0] + g * (*x - st[1]));
            let v2 = st[1] + g * v1;
            st[0] = 2.0 * v1 - st[0];
            st[1] = 2.0 * v2 - st[1];
            *x = match ftype {
                2 => v1,
                3 => *x - k * v1 - v2,
                4 => *x - k * v1,
                _ => v2,
            };
        }
    }
    (out[0], out[1])
}

/// Ce qu'une couche pose pour le tick : ses increments (ou son pas de
/// lecture) en fin de tick, et la pente pour y aller.
fn layer_prep(v: &mut Voice, l: usize, c: &Ctx, sh: &Shared, nsub: f64) {
    let lc = &c.lay[l];
    let key = if lc.follow { v.pitch } else { lc.base };
    let mut note = key + lc.pitch;
    if lc.snap && c.scale > 0 {
        note = dsp::snap(note, c.scale, c.root);
    }
    note += lc.fine + c.bend;
    let ls = &mut v.lay[l];
    match lc.mode {
        Mode::Osc | Mode::Wavetable => {
            let inc_c = 440.0 * ((note - 69.0) / 12.0).exp2() / c.rc.sr;
            for u in 0..lc.uni {
                let inc = (inc_c * lc.ufac[u]).min(0.5);
                if ls.fresh {
                    ls.inc[u] = inc;
                }
                ls.dinc[u] = (inc - ls.inc[u]) / nsub;
            }
            ls.wl = if c.aa == 0 {
                (wavetable::WT_LEVELS - 1, wavetable::WT_LEVELS - 1, 0.0)
            } else {
                wavetable::level_of(c.lam - (note - 69.0) / 12.0)
            };
        }
        Mode::Sample | Mode::Granular => {
            if let Some(s) = sh.samples[l].as_ref().filter(|s| s.frames() > 1) {
                let rate = ((note - lc.base) / 12.0).exp2() * s.rate / c.rc.sr * lc.dir;
                if ls.fresh {
                    ls.rate = rate;
                }
                ls.drate = (rate - ls.rate) / nsub;
                ls.sl = if c.aa == 0 {
                    (0, 0.0)
                } else {
                    s.level_for(rate)
                };
            }
        }
    }
    ls.fresh = false;
}

/// Un pas des generateurs d'une voix : C, B puis A (la FM descend de l'une a
/// l'autre), le bruit de chaque couche, le clic ; avant la saturation.
#[inline]
fn gen_step(v: &mut Voice, c: &Ctx, sh: &Shared, s: usize) -> (f64, f64) {
    let mut m = [0.0f64; LAYERS];
    let (mut a, mut b) = (0.0, 0.0);
    for l in (0..LAYERS).rev() {
        if !c.needed[l] {
            continue;
        }
        let fm = c.v(r::at(l, r::FM), s);
        let pm = if fm <= 0.0 {
            0.0
        } else {
            match l {
                2 => fm * 0.5 * (v.lay[2].fb[0] + v.lay[2].fb[1]),
                _ => fm * m[l + 1],
            }
        };
        let (x, y) = layer_step(v, l, c, sh, s, pm);
        let mono = 0.5 * (x + y);
        m[l] = mono;
        if l == 2 {
            let fb = &mut v.lay[2].fb;
            fb[1] = fb[0];
            fb[0] = mono;
        }
        if c.audible[l] {
            a += x * c.v(r::at(l, r::GL), s);
            b += y * c.v(r::at(l, r::GR), s);
        }
    }
    // Le clic : 5 ms de bruit qui retombe, a chaque note et chaque front.
    if v.click < c.rc.click_len {
        let amt = c.v(r::CLICK, s);
        if amt > 0.0 {
            let e = 1.0 - v.click / c.rc.click_len;
            let n = v.rng.bi() * e * e * amt;
            a += n;
            b += n;
        }
        v.click += 1.0;
    }
    (a, b)
}

/// Un pas d'une couche : le son de son mode, puis son bruit.
#[inline]
fn layer_step(v: &mut Voice, l: usize, c: &Ctx, sh: &Shared, s: usize, pm: f64) -> (f64, f64) {
    let lc = &c.lay[l];
    let (mut x, mut y) = match lc.mode {
        Mode::Osc | Mode::Wavetable => osc_layer(&mut v.lay[l], lc, c, l, s, pm),
        Mode::Sample => match sh.samples[l].as_ref() {
            Some(sm) if sm.frames() > 1 => sample_layer(&mut v.lay[l], lc, c, sm, pm),
            _ => (0.0, 0.0),
        },
        Mode::Granular => match sh.samples[l].as_ref() {
            Some(sm) if sm.frames() > 1 => grain_layer(&mut v.lay[l], &mut v.rng, c, sm, l, s),
            _ => (0.0, 0.0),
        },
    };
    let nz = c.v(r::at(l, r::NOISE), s);
    if nz > 0.0 {
        let col = c.v(r::at(l, r::COLOR), s);
        let rc = &c.rc;
        let ls = &mut v.lay[l];
        let stereo = lc.uni > 1;
        let wl = v.rng.bi();
        let wr = if stereo { v.rng.bi() } else { wl };
        let mut out = [0.0; 2];
        for (ch, w) in [wl, wr].into_iter().enumerate() {
            ls.nlo[ch] += (w - ls.nlo[ch]) * rc.k_lo;
            ls.nhi[ch] += (w - ls.nhi[ch]) * rc.k_hi;
            out[ch] = if col < 0.5 {
                let d = ls.nlo[ch] * rc.n_lo;
                d + (w - d) * (2.0 * col)
            } else {
                let br = (w - ls.nhi[ch]) * rc.n_hi;
                w + (br - w) * (2.0 * col - 1.0)
            };
        }
        // Le bruit a la puissance d'une scie : 0,99 comme un unisson seul.
        x += (out[0] * 0.99 - x) * nz;
        y += (out[1] * 0.99 - y) * nz;
    }
    (x, y)
}

/// L'oscillateur qui se transforme, ou la table d'ondes, en unisson.
#[inline]
fn osc_layer(ls: &mut LayerState, lc: &LayCtl, c: &Ctx, l: usize, s: usize, pm: f64) -> (f64, f64) {
    let aa = c.aa > 0;
    let shape = c.v(r::at(l, r::SHAPE), s);
    let (pos, warp) = (c.v(r::at(l, r::POS), s), c.v(r::at(l, r::WARP), s));
    let (mut a, mut b) = (0.0, 0.0);
    for u in 0..lc.uni {
        let inc = ls.inc[u];
        ls.inc[u] = inc + ls.dinc[u];
        let ph = ls.ph[u];
        let (q, dq) = if pm != 0.0 {
            let q = (ph + pm).rem_euclid(1.0);
            let mut d = q - ls.q[u];
            d -= (d + 0.5).floor();
            (q, d)
        } else {
            (ph, inc)
        };
        ls.q[u] = q;
        let val = if lc.mode == Mode::Osc {
            morph(q, dq, shape, aa, c.tabs)
        } else {
            wave(q, pos, warp, ls.wl, c)
        };
        a += val * c.v(r::ug(l, u, 0), s);
        b += val * c.v(r::ug(l, u, 1), s);
        let mut np = ph + inc;
        if np >= 1.0 {
            np -= np.floor();
        }
        ls.ph[u] = np;
    }
    (a, b)
}

/// La forme qui se transforme : sinus (0), triangle (1/3), scie (2/3), carre
/// (1) ; seules les deux voisines se calculent.
#[inline]
fn morph(q: f64, dq: f64, shape: f64, aa: bool, tabs: &Tables) -> f64 {
    let s = shape.clamp(0.0, 1.0) * 3.0;
    let tri = || 1.0 - 4.0 * (q - 0.5).abs();
    let saw = || 2.0 * q - 1.0 + if aa { dsp::blep_saw(q, dq) } else { 0.0 };
    if s < 1.0 {
        let sine = tabs.sin(q);
        sine + (tri() - sine) * s
    } else if s < 2.0 {
        let t = tri();
        t + (saw() - t) * (s - 1.0)
    } else {
        let w = saw();
        let sq = (if q < 0.5 { 1.0 } else { -1.0 }) + if aa { dsp::blep_sq(q, dq) } else { 0.0 };
        w + (sq - w) * (s - 2.0)
    }
}

/// La table d'ondes a la phase `q` (gauchie), entre deux images et deux
/// niveaux.
#[inline]
fn wave(q: f64, pos: f64, warp: f64, wl: (usize, usize, f64), c: &Ctx) -> f64 {
    let qw = if warp > 0.0 { c.tabs.warp(q, warp) } else { q };
    let fp = pos.clamp(0.0, 1.0) * (crate::WT_FRAMES - 1) as f64;
    let f0 = (fp as usize).min(crate::WT_FRAMES - 2);
    let ft = fp - f0 as f64;
    let (h0, h1, w) = wl;
    let rd = |f: usize| {
        let x = c.wt.read(f, h0, qw);
        if w > 0.0 {
            x + (c.wt.read(f, h1, qw) - x) * w
        } else {
            x
        }
    };
    let x0 = rd(f0);
    if ft > 0.0 {
        x0 + (rd(f0 + 1) - x0) * ft
    } else {
        x0
    }
}

/// La valeur du canal `ch` a la position `p` (decalee de `pm` trames), avec
/// le fondu de boucle (le Sound Gen, `smp_at`).
#[inline]
fn smp_at(sm: &Sample, lc: &LayCtl, sl: (usize, f64), ch: usize, p: f64, pm: f64) -> f64 {
    let mut a = sm.val(ch, p + pm, sl.0, sl.1);
    if lc.looped && lc.xn > 0.0 {
        let xs = if lc.dir > 0.0 {
            p - (lc.lb - lc.xn)
        } else {
            (lc.la + lc.xn) - p
        };
        if xs > 0.0 && xs <= lc.xn {
            let o = if lc.dir > 0.0 { lc.la + xs } else { lc.lb - xs };
            a += (sm.val(ch, o + pm, sl.0, sl.1) - a) * (xs / lc.xn);
        }
    }
    a
}

/// Avance une lecture de `r` trames, avec le repli de la boucle (le Sound
/// Gen, `smp_adv`).
#[inline]
fn smp_adv(lc: &LayCtl, p: f64, r: f64) -> f64 {
    let mut p = p + r;
    if lc.looped {
        if lc.dir > 0.0 {
            if p >= lc.lb {
                p -= lc.ll;
                if p >= lc.lb {
                    p = lc.la + lc.xn;
                }
            }
        } else if p < lc.la {
            p += lc.ll;
            if p < lc.la {
                p = lc.lb - lc.xn;
            }
        }
    }
    p
}

/// Une couche en SAMPLE (le Sound Gen, `smp_osc`) : la lecture, son fondu
/// d'entree (1 ms), sa fin sans boucle (2 ms), l'ancienne lecture d'une note
/// refrappee qui s'eteint en 2 ms.
#[inline]
fn sample_layer(ls: &mut LayerState, lc: &LayCtl, c: &Ctx, sm: &Sample, pm: f64) -> (f64, f64) {
    let rate = ls.rate;
    ls.rate += ls.drate;
    let rc = &c.rc;
    let pmf = pm * lc.smp_k;
    let (mut l, mut r) = (0.0, 0.0);
    if !ls.done {
        let p = ls.pos;
        // La fin de la plage (sans boucle) : la cible tombe a zero sur les
        // 2 dernieres ms de lecture, le gain la suit sans jamais sauter.
        let target = if lc.looped {
            1.0
        } else {
            let left = if lc.dir > 0.0 { lc.b - p } else { p - lc.a };
            (left / (rate.abs() * rc.end_fade).max(1e-9)).clamp(0.0, 1.0)
        };
        let step = 1.0 / rc.end_fade;
        ls.eg = if target < ls.eg {
            (ls.eg - step).max(target)
        } else {
            (ls.eg + step).min(target)
        };
        if ls.eg <= 0.0 && target <= 0.0 {
            ls.done = true;
        } else {
            l = smp_at(sm, lc, ls.sl, 0, p, pmf);
            r = if sm.channels > 1 {
                smp_at(sm, lc, ls.sl, 1, p, pmf)
            } else {
                l
            };
            let mut g = ls.eg;
            if ls.age < rc.fade_in {
                g *= ls.age / rc.fade_in;
                ls.age += 1.0;
            }
            l *= g;
            r *= g;
            ls.pos = smp_adv(lc, p, rate);
        }
    }
    if ls.og > 0.0 {
        let o = ls.opos;
        let ol = smp_at(sm, lc, ls.sl, 0, o, 0.0);
        let or = if sm.channels > 1 {
            smp_at(sm, lc, ls.sl, 1, o, 0.0)
        } else {
            ol
        };
        l += ol * ls.og;
        r += or * ls.og;
        ls.opos = smp_adv(lc, o, rate);
        ls.og = (ls.og - rc.restart_step).max(0.0);
    }
    (l, r)
}

/// Une couche en GRAIN : des grains du son, fenetre de Hann, lus par le
/// meme lecteur (un grain monte ne replie plus).
#[inline]
fn grain_layer(
    ls: &mut LayerState,
    rng: &mut Rng,
    c: &Ctx,
    sm: &Sample,
    l: usize,
    s: usize,
) -> (f64, f64) {
    let lc = &c.lay[l];
    let frames = lc.frames;
    let rate = ls.rate;
    ls.rate += ls.drate;
    ls.next_grain -= 1.0;
    if ls.next_grain <= 0.0 {
        ls.next_grain = lc.period;
        if let Some(gr) = ls.grains.iter_mut().find(|g| !g.on) {
            let (r1, r2) = (rng.next(), rng.next());
            let pos = c.v(r::at(l, r::POS), s);
            let spray = (r1 - 0.5) * lc.spray * 0.5 * frames;
            let pan = 0.5 + (r2 - 0.5) * lc.spray;
            *gr = Grain {
                on: true,
                pos: (pos * frames + spray).clamp(0.0, frames - 2.0),
                step: rate as f32,
                age: 0.0,
                len: lc.glen.max(1.0) as f32,
                gl: (1.0 - pan).max(0.0).sqrt() as f32,
                gr: pan.max(0.0).sqrt() as f32,
            };
        }
    }
    let (mut a, mut b) = (0.0, 0.0);
    for gr in ls.grains.iter_mut().filter(|g| g.on) {
        let w = c.tabs.hann(gr.age as f64 / gr.len as f64);
        let x = sm.val(0, gr.pos, ls.sl.0, ls.sl.1);
        let y = if sm.channels > 1 {
            sm.val(1, gr.pos, ls.sl.0, ls.sl.1)
        } else {
            x
        };
        a += x * w * gr.gl as f64;
        b += y * w * gr.gr as f64;
        gr.pos += gr.step as f64;
        gr.age += 1.0;
        if gr.age >= gr.len || gr.pos >= frames - 2.0 || gr.pos < 0.0 {
            gr.on = false;
        }
    }
    (a * 0.6, b * 0.6)
}
