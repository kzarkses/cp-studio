//! Une piste du Sound Gen convertie en CP Source : les reglages du Sound Gen
//! (le JSFX « FX Constellation - Sound Generator », valeurs brutes) donnent
//! ceux de CP Source (normalises, 0..1), et ses enveloppes ENV 2-4 des
//! formes SUSTAIN de la piste (`cp_shape`, la loi exacte de
//! `migrate::env_shape`, sans detour par un JSFX). Pur : le module lit,
//! appelle, ecrit.
//!
//! LE MEME SON. Chaque loi est celle du code, des deux cotes :
//! - la hauteur : le Sound Gen joue `69 + 12 log2(f / 440) - fine + pm` (+ la
//!   touche moins 69), calee sur sa gamme, puis ses cents ; CP Source joue
//!   `touche + Pitch + Pitch Mod`, calee, puis Fine. Exact, y compris les
//!   oscillateurs relatifs ;
//! - l'ampli : attaque lineaire des deux cotes ; la chute et le relachement
//!   du Sound Gen ont une constante de t/5, ceux de CP Source t/4 : les temps
//!   deviennent `0,8 t` (l'ampli ET les enveloppes ENV 2-4, dont les formes
//!   tirent leur loi) ;
//! - la largeur `w` cents (gauche f/2^(w/1200), droite f 2^(w/1200)) : un
//!   unisson de 2 voix, Detune `w / 50`, Spread 1 (exact jusqu'a 50 cents) ;
//! - le gain : une couche de CP Source sort a `1,4 / sqrt(2) = 0,98995` par
//!   canal (seule, ou en unisson de 2 ecarte), fois `Level / 2` ; le Sound Gen
//!   a `vol x amplitude` : Level = `amplitude / (0,5 x 0,98995)` ;
//! - la FM (OSC 2 vers OSC 1) : meme index `v^2 x 1,5` tours, le modulateur de
//!   CP Source passant par le meme gain 0,98995 ;
//! - le filtre : meme SVF, meme amortissement `2 - 1,98 res`, meme coupure en
//!   octaves au-dessus de 20 Hz ; l'enveloppe de filtre `6 e` octaves devient
//!   `Env x 0,5 x log2(1000)`.
//!
//! Ce qui ne passe pas (ou seulement a peu pres) est dit dans `lost`, en
//! anglais (un toast, le journal).

use cp_source::{
    LAYERS, N_PARAMS, defaults, dh_s, enum_index, enum_value, g, is_modulable, is_saved, layer_on,
    layer_param, layer_x, p, time_s, x,
};

use crate::migrate::{CodeMap, Env, env_shape};
use crate::model::{MAX_SOURCES, PState, pkey, split_pkey};
use crate::mods::{Mods, OldEnv, SlotMap, ToShapes, TrackMods, to_shapes};
use crate::slots::{notes, shapes};

/// Ce qu'une conversion donne.
#[derive(Clone, Debug, PartialEq)]
pub struct SgConversion {
    /// Reglage de CP Source -> valeur normalisee (0..1) : tous ceux que l'etat
    /// garde (`cp_source::is_saved`).
    pub source: Vec<(usize, f64)>,
    /// L'ampli converti, en enveloppe : la loi de la forme qui le suit
    /// (« follow AMP », l'ENV 1 d'avant).
    pub amp: Env,
    /// ENV 2-4 du Sound Gen (rang 0..2), en enveloppes (secondes, palier,
    /// division) : la loi de leurs formes SUSTAIN (`migrate::env_shape`).
    pub envs: [Env; 3],
    /// ENV 2-4 s'ecartent-elles des defauts du Sound Gen ?
    pub tuned: [bool; 3],
    /// Ce qui ne passe pas, ou seulement a peu pres (en anglais).
    pub lost: Vec<String>,
}

impl SgConversion {
    /// Pour un plugin d'avant « A On » (REAPER pas encore relance depuis son
    /// installation) : une couche A eteinte s'y tait par son niveau.
    pub fn without_a_on(&mut self) {
        let off = self.source.iter().any(|&(i, v)| i == p::A_ON && v < 0.5);
        self.source.retain(|&(i, _)| i != p::A_ON);
        if off && let Some(s) = self.source.iter_mut().find(|s| s.0 == p::A_LEVEL) {
            s.1 = 0.0;
        }
    }
}

/// Ou va un reglage du Sound Gen mene par une source (ses liens).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// Un reglage de CP Source.
    Source(usize),
    /// Rien ne l'accueille : le lien se perd (les temps des enveloppes
    /// ENV 2-4 aussi : leur forme les dessine, aucun curseur ne les porte).
    Drop,
}

/// Les curseurs du Sound Gen (indices, 0 d'abord).
pub mod sgi {
    pub const MODE: usize = 0;
    pub const AMPLITUDE: usize = 4;
    pub const RHYTHMIC: usize = 6;
    pub const TICK_RATE: usize = 7;
    pub const DUTY: usize = 8;
    pub const CURVE: usize = 9;
    pub const USE_ADSR: usize = 10;
    pub const ATTACK: usize = 11;
    pub const DECAY: usize = 12;
    pub const SUSTAIN: usize = 13;
    pub const RELEASE: usize = 14;
    pub const MIDI_MODE: usize = 15;
    pub const FILT_TYPE: usize = 41;
    pub const CUTOFF: usize = 42;
    pub const RES: usize = 43;
    pub const FILT_ENV: usize = 44;
    pub const FILT_KEY: usize = 45;
    pub const FILT_VEL: usize = 46;
    pub const GLIDE: usize = 47;
    pub const VEL_AMP: usize = 48;
    pub const RETRIG: usize = 49;
    pub const ANTIALIAS: usize = 50;
    pub const AUTO_GAIN: usize = 51;
    pub const LEGATO: usize = 53;
    pub const POLY: usize = 54;
    pub const CONT_NOTE: usize = 58;
    pub const ENV1_DELAY: usize = 74;
    pub const ENV1_HOLD: usize = 75;
    pub const ENV1_SYNC: usize = 76;
    pub const OSC1_FM: usize = 132;
    pub const SMP_ROOT: usize = 136;
    pub const SMP_RS: usize = 137;
    pub const SMP_RE: usize = 138;
    pub const SMP_START: usize = 139;
    pub const SMP_LOOP: usize = 140;
    pub const SMP_LS: usize = 141;
    pub const SMP_LE: usize = 142;
    pub const SMP_XF: usize = 143;
    pub const SMP_REV: usize = 144;

    /// Par oscillateur (1, 2, 3 -> 0, 1, 2).
    pub const WAVE: [usize; 3] = [1, 20, 26];
    pub const FREQ: [usize; 3] = [2, 21, 27];
    pub const WIDTH: [usize; 3] = [3, 22, 28];
    pub const COLOR: [usize; 3] = [5, 24, 30];
    pub const ON: [usize; 3] = [17, 19, 25];
    pub const VOL: [usize; 3] = [18, 23, 29];
    pub const PAN: [usize; 3] = [38, 39, 40];
    pub const PM: [usize; 3] = [86, 87, 88];
    pub const FINE: [usize; 3] = [89, 90, 91];
    pub const SCALE: [usize; 3] = [92, 94, 96];
    pub const ROOT: [usize; 3] = [93, 95, 97];
    pub const SMP: [usize; 3] = [133, 134, 135];
    /// OSC 2 et OSC 3 (rang 1, 2) : relatif, demi-tons, cents.
    pub const REL: [usize; 3] = [usize::MAX, 32, 35];
    pub const SEMI: [usize; 3] = [usize::MAX, 33, 36];
    pub const CENTS: [usize; 3] = [usize::MAX, 34, 37];

    /// ENV 2..4 (rang 0..2) : A, D, S, R, sortie, puis retard, maintien,
    /// synchro (la bande ajoutee apres).
    pub fn env_attack(j: usize) -> usize {
        59 + 5 * j
    }
    pub fn env_decay(j: usize) -> usize {
        60 + 5 * j
    }
    pub fn env_sustain(j: usize) -> usize {
        61 + 5 * j
    }
    pub fn env_release(j: usize) -> usize {
        62 + 5 * j
    }
    pub fn env_delay(j: usize) -> usize {
        77 + 3 * j
    }
    pub fn env_hold(j: usize) -> usize {
        78 + 3 * j
    }
    pub fn env_sync(j: usize) -> usize {
        79 + 3 * j
    }
}

/// L'enveloppe ENV n (2..4) d'un reglage du Sound Gen (son retard, son
/// attaque, son maintien, sa chute, son palier, son relachement, sa
/// synchro) ; aucune pour un autre reglage.
pub fn sg_env_of(sg_index: usize) -> Option<u8> {
    (0..3).find_map(|j| {
        [
            sgi::env_delay(j),
            sgi::env_attack(j),
            sgi::env_hold(j),
            sgi::env_decay(j),
            sgi::env_sustain(j),
            sgi::env_release(j),
            sgi::env_sync(j),
        ]
        .contains(&sg_index)
        .then_some(j as u8 + 2)
    })
}

/// Le nombre de curseurs du Sound Gen.
pub const SG_COUNT: usize = 147;

/// Les defauts du Sound Gen (ceux de ses lignes `sliderN:`), pour un curseur
/// qu'une instance d'avant n'a pas encore.
pub const SG_DEFAULTS: [f64; SG_COUNT] = [
    1.0, 0.0, 440.0, 0.0, 0.5, 0.5, 0.0, 4.0, 0.5, 0.01, //
    1.0, 0.01, 0.1, 0.7, 0.2, 1.0, 0.0, 1.0, 1.0, 0.0, //
    3.0, 220.0, 10.0, 0.5, 0.5, 0.0, 1.0, 880.0, 10.0, 0.5, //
    0.5, 0.0, 0.0, -12.0, 0.0, 0.0, 12.0, 0.0, 0.0, 0.0, //
    0.0, 0.0, 20000.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, //
    0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 100.0, 0.0, 0.01, //
    0.1, 0.7, 0.2, 0.0, 0.01, 0.1, 0.7, 0.2, 0.0, 0.01, //
    0.1, 0.7, 0.2, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, //
    0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, //
    0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, //
    0.0, 1.0, 0.0, 0.5, 0.0, 1.0, 0.0, 0.5, 0.0, 1.0, //
    0.0, 0.5, 0.0, 1.0, 0.0, 0.5, 0.0, 1.0, 0.0, 0.5, //
    0.0, 1.0, 0.0, 0.5, 0.0, 1.0, 0.0, 0.5, 0.0, 1.0, //
    0.0, 0.5, 0.0, 0.0, 0.0, 0.0, 60.0, 0.0, 1.0, 0.0, //
    0.0, 0.0, 1.0, 10.0, 0.0, 0.0, 0.0,
];

/// La synchro du Sound Gen (Free, 1/16, 1/8, 1/4, 1/2, 1 bar, 2 bars, 1/32 :
/// 1/32 ajoute a la fin) vers celle de CP Source et du JSFX Notes (Free,
/// 1/32, 1/16, 1/8, 1/4, 1/2, 1 bar, 2 bars).
pub const SYNC_MAP: [usize; 8] = [0, 2, 3, 4, 5, 6, 7, 1];

/// Le gain d'une couche de CP Source par canal : `1,4 / sqrt(n)` d'unisson,
/// a la balance du centre (`sqrt(0,5)`) ou ecartee a fond en unisson de 2.
const LAYER_GAIN: f64 = 0.989_949_493_661_166_5;
/// L'octave de la coupure : `log2(1000)` (20 Hz a 20 kHz).
const CUT_OCT: f64 = 9.965_784_284_662_087;

/// Le temps normalise de CP Source pour `t` secondes : l'inverse de
/// `cp_source::time_s` (`0,001 + 5 v^3`), borne a 0..1.
pub fn time_v(t: f64) -> f64 {
    ((t - 0.001).max(0.0) / 5.0).cbrt().min(1.0)
}

/// L'inverse de `cp_source::dh_s` (`2 v^2`), borne a 0..1.
pub fn dh_v(t: f64) -> f64 {
    (t.max(0.0) / 2.0).sqrt().min(1.0)
}

/// Les pas d'une etape calee du Sound Gen : `max(lo, min(16, round(t 16 /
/// tmax)))` (`env_steps` du JSFX ; tmax 2 s, 5 s pour le relachement).
fn sg_steps(t: f64, tmax: f64, lo: usize) -> usize {
    ((t * 16.0 / tmax + 0.5).floor().clamp(0.0, 16.0) as usize).max(lo)
}

/// Les pas d'une chute ou d'un relachement cales, de t/5 a t/4 : `0,8 x pas`
/// (au moins 1). Vrai si le compte tombe juste.
fn steps_08(s: usize) -> (usize, bool) {
    let k = (0.8 * s as f64).round().max(1.0) as usize;
    (k, s % 5 == 0)
}

/// Les reglages bruts des quatre enveloppes du JSFX Notes pour ENV 1 = l'ampli
/// de CP Source (`src` : ses reglages normalises, au moins jusqu'a Amp Sync) :
/// la copie que le module tient a jour quand CP Source est la.
pub fn amp_mirror(src: &[f64]) -> [(usize, f64); 7] {
    let v = |i: usize| src.get(i).copied().unwrap_or(cp_source::PARAMS[i].1);
    let t = |s: f64| s.clamp(0.001, 5.0);
    [
        (notes::env_p(0, notes::E_DELAY), dh_s(v(p::AMP_DELAY))),
        (notes::env_p(0, notes::E_ATTACK), t(time_s(v(p::ATTACK)))),
        (notes::env_p(0, notes::E_HOLD), dh_s(v(p::AMP_HOLD))),
        (notes::env_p(0, notes::E_DECAY), t(time_s(v(p::DECAY)))),
        (
            notes::env_p(0, notes::E_SUSTAIN),
            v(p::SUSTAIN).clamp(0.0, 1.0),
        ),
        (notes::env_p(0, notes::E_RELEASE), t(time_s(v(p::RELEASE)))),
        (
            notes::env_p(0, notes::E_SYNC),
            enum_index(p::AMP_SYNC, v(p::AMP_SYNC)).unwrap_or(0) as f64,
        ),
    ]
}

/// Un interrupteur de CP Source.
fn tog(b: bool) -> f64 {
    if b { 1.0 } else { 0.0 }
}

/// Une case de liste de CP Source.
fn en(i: usize, k: usize) -> f64 {
    enum_value(i, k).unwrap_or(0.0)
}

/// La hauteur d'une couche : (Pitch, Pitch Mod, Fine) normalises pour `d`
/// demi-tons avant le calage et `c` cents apres. Sans calage, tout s'ajoute :
/// les demi-tons entiers dans Pitch, le reste en Fine. Rend aussi ce qui
/// deborde (en demi-tons).
fn split_pitch(d: f64, c: f64, snap: bool) -> ([f64; 3], f64) {
    let (pre, post) = if snap { (d, c) } else { (d + c / 100.0, 0.0) };
    let st = pre.round().clamp(-24.0, 24.0);
    let mut rest = pre - st;
    let mut cents = post;
    if !snap {
        // Le reste tient en Fine (+-100 cents), sinon les demi-tons entiers
        // vont dans Pitch Mod.
        let whole = if rest.abs() <= 1.0 { 0.0 } else { rest.round() };
        cents = (rest - whole) * 100.0;
        rest = whole;
    }
    let mut over = 0.0;
    if rest.abs() > 48.0 {
        over += rest.abs() - 48.0;
        rest = rest.clamp(-48.0, 48.0);
    }
    if cents.abs() > 100.0 {
        over += (cents.abs() - 100.0) / 100.0;
        cents = cents.clamp(-100.0, 100.0);
    }
    (
        [0.5 + st / 48.0, 0.5 + rest / 96.0, 0.5 + cents / 200.0],
        over,
    )
}

/// La conversion. `sg_raw` : les curseurs du Sound Gen en unites du JSFX
/// (hertz, secondes...), par indice (0 d'abord) ; un curseur absent (une
/// instance d'avant) vaut son defaut.
pub fn sg_to_source(sg_raw: &[f64]) -> SgConversion {
    let r = |i: usize| {
        sg_raw
            .get(i)
            .copied()
            .filter(|v| v.is_finite())
            .unwrap_or(SG_DEFAULTS[i])
    };
    let on = |i: usize| r(i) >= 0.5;
    let idx = |i: usize, max: usize| (r(i).round().max(0.0) as usize).min(max);
    let mut v = defaults();
    let mut lost: Vec<String> = Vec::new();

    // --- Le jeu.
    let drone = !on(sgi::MODE);
    let manual = !drone && !on(sgi::MIDI_MODE);
    v[p::TRIGGER] = en(p::TRIGGER, usize::from(drone));
    // La note du bourdon libre, et celle de HOLD (le declenchement manuel du
    // Sound Gen joue 69) ; les couches s'accordent par rapport a elle.
    v[p::DRONE_NOTE] = 69.0 / 127.0;
    v[p::DRONE_PITCH] = en(p::DRONE_PITCH, usize::from(on(sgi::CONT_NOTE)));
    if manual {
        lost.push("Manual trigger: track MIDI now plays it too".into());
    }
    v[p::GATE] = tog(on(sgi::RHYTHMIC));
    v[p::GATE_RATE] = (r(sgi::TICK_RATE).clamp(0.1, 20.0) / 0.1).ln() / 200f64.ln();
    v[p::GATE_DUTY] = (r(sgi::DUTY).clamp(0.01, 0.99) - 0.01) / 0.98;
    v[p::GATE_SYNC] = en(p::GATE_SYNC, 0);
    v[p::POLY] = (r(sgi::POLY).round().clamp(1.0, 8.0) - 1.0) / 15.0;
    v[p::LEGATO] = tog(on(sgi::LEGATO));
    v[p::GLIDE] = dh_v(r(sgi::GLIDE).clamp(0.0, 2.0));
    // Le Sound Gen glisse depuis la note d'avant, liee ou non.
    v[p::GLIDE_MODE] = en(p::GLIDE_MODE, 1);
    v[p::PRIORITY] = en(p::PRIORITY, 0);
    // Retrig Off : les phases courent (Free) ; On : remises a zero (Reset).
    v[p::PHASE] = en(p::PHASE, if on(sgi::RETRIG) { 1 } else { 2 });
    // Le Sound Gen ignore la roue de hauteur.
    v[p::BEND_RANGE] = 0.0;
    let va = r(sgi::VEL_AMP).clamp(0.0, 1.0);
    v[p::VEL_AMP] = va;
    if va > 0.0 {
        lost.push("Vel to Amp: linear curve now (was squared)".into());
    }

    // --- Le son.
    v[p::ANTI_ALIAS] = en(p::ANTI_ALIAS, usize::from(on(sgi::ANTIALIAS)));
    v[p::AUTO_GAIN] = tog(on(sgi::AUTO_GAIN));
    let amp = r(sgi::AMPLITUDE).clamp(0.0, 1.0) / (0.5 * LAYER_GAIN);
    v[p::LEVEL] = amp.min(1.0);
    if amp > 1.0 {
        let db = 20.0 * amp.log10();
        if db > 0.5 {
            lost.push(format!("Master Amp: {db:.1} dB quieter"));
        }
    }
    v[p::CLICK] = 0.0;

    // --- Le filtre.
    v[p::FILTER_TYPE] = en(p::FILTER_TYPE, [5, 0, 2, 3, 4][idx(sgi::FILT_TYPE, 4)]);
    v[p::CUTOFF] = (r(sgi::CUTOFF).clamp(20.0, 20000.0) / 20.0).ln() / 1000f64.ln();
    v[p::RESO] = r(sgi::RES).clamp(0.0, 1.0);
    let fe = r(sgi::FILT_ENV).clamp(-1.0, 1.0) * 6.0 / (0.5 * CUT_OCT);
    v[p::ENV] = fe.clamp(0.0, 1.0);
    if fe < 0.0 {
        lost.push("Filter Env: negative amount".into());
    } else if fe > 1.0 + 1e-9 {
        lost.push("Filter Env: capped at +5 octaves".into());
    }
    v[p::KEY_TRACK] = r(sgi::FILT_KEY).clamp(0.0, 1.0);
    v[p::VEL_CUTOFF] = (r(sgi::FILT_VEL).clamp(-1.0, 1.0) + 1.0) / 2.0;

    // --- Les couches : OSC 1, 2, 3 -> A, B, C.
    let osc_on = |l: usize| on(sgi::ON[l]);
    let scale = |l: usize| (idx(sgi::SCALE[l], 16), idx(sgi::ROOT[l], 11));
    // Une seule gamme dans CP Source : celle du premier oscillateur allume
    // qui en a une (sinon du premier qui en a une).
    let chosen = (0..LAYERS)
        .filter(|&l| osc_on(l))
        .chain(0..LAYERS)
        .map(scale)
        .find(|s| s.0 > 0);
    if let Some((sc, rt)) = chosen {
        v[p::SCALE] = en(p::SCALE, sc);
        v[p::SCALE_ROOT] = en(p::SCALE_ROOT, rt);
    } else {
        v[p::SCALE] = en(p::SCALE, 0);
        v[p::SCALE_ROOT] = en(p::SCALE_ROOT, 0);
    }
    // La hauteur avant le calage (demi-tons, par rapport a la touche) et les
    // cents apres, comme le Sound Gen les compose.
    let nb = |l: usize| {
        12.0 * (r(sgi::FREQ[l]).max(1.0) / 440.0).log2() - r(sgi::FINE[l]) / 100.0 + r(sgi::PM[l])
    };
    let rel = |l: usize| l > 0 && on(sgi::REL[l]);
    let d1 = nb(0);
    let pitch_of = |l: usize| -> (f64, f64) {
        if rel(l) {
            (
                d1 + r(sgi::SEMI[l]) + r(sgi::PM[l]),
                r(sgi::FINE[0]) + r(sgi::CENTS[l]),
            )
        } else {
            (nb(l), r(sgi::FINE[l]))
        }
    };
    let sample_any = (0..LAYERS).any(|l| on(sgi::SMP[l]));
    let mut click: f64 = 0.0;
    for l in 0..LAYERS {
        let name = format!("OSC {}", l + 1);
        let lp = |gi: usize| layer_param(l, gi);
        let lx = |k: usize| layer_x(l, k);
        let sample = on(sgi::SMP[l]);
        let wave = idx(sgi::WAVE[l], 5);
        let vol = r(sgi::VOL[l]).clamp(0.0, 1.0);
        let mut level = vol;
        v[lp(g::MODE)] = en(lp(g::MODE), if sample { 2 } else { 0 });
        if !sample {
            match wave {
                0 => v[lp(g::SHAPE)] = 0.0,
                1 => v[lp(g::SHAPE)] = 1.0 / 3.0,
                2 => v[lp(g::SHAPE)] = 1.0,
                3 => v[lp(g::SHAPE)] = 2.0 / 3.0,
                4 => {
                    // Le bruit : blanc a 0, assombri a 1 ; CP Source : sombre
                    // a 0, blanc a 0,5.
                    v[lx(x::NOISE)] = 1.0;
                    v[lx(x::COLOR)] = 0.5 - 0.5 * r(sgi::COLOR[l]).clamp(0.0, 1.0);
                }
                _ => {
                    // Le clic : celui de CP Source, a la note ; la couche se tait.
                    if osc_on(l) {
                        click = click.max(vol);
                    }
                    level = 0.0;
                }
            }
        }
        v[layer_on(l)] = tog(osc_on(l));
        v[lp(g::LEVEL)] = level;
        // La largeur : un unisson de 2 ecarte a fond.
        let w = r(sgi::WIDTH[l]).clamp(0.0, 100.0);
        if w > 0.0 {
            v[lp(g::VOICES)] = 1.0 / 6.0;
            v[lp(g::DETUNE)] = (w / 50.0).min(1.0);
            v[lx(x::SPREAD)] = 1.0;
            if w > 50.0 && osc_on(l) {
                lost.push(format!("{name} width: capped at 50 ct"));
            }
        }
        v[lx(x::PAN)] = (r(sgi::PAN[l]).clamp(-1.0, 1.0) + 1.0) / 2.0;
        // La gamme.
        let s = scale(l);
        let snap = s.0 > 0 && Some(s) == chosen;
        v[lx(x::SNAP)] = tog(snap);
        if s.0 > 0 && !snap && osc_on(l) {
            lost.push(format!("{name} scale: one scale for all layers now"));
        }
        if rel(l) && scale(0).0 > 0 && osc_on(l) {
            lost.push(format!("{name} relative to a snapped OSC 1: approximate"));
        }
        // La note de reference : la touche (suivie), sinon Base (le
        // declenchement manuel joue la hauteur de l'oscillateur, sans touche).
        let base = if sample {
            r(sgi::SMP_ROOT).round().clamp(0.0, 127.0)
        } else if manual {
            69.0
        } else {
            cp_source::note_of(v[lx(x::BASE)]) as f64
        };
        v[lx(x::BASE)] = base / 127.0;
        v[lx(x::FOLLOW)] = tog(!manual);
        let (d, c) = pitch_of(l);
        let d = if manual { d + 69.0 - base } else { d };
        let ([pv, pm, fv], over) = split_pitch(d, c, snap);
        v[lp(g::PITCH)] = pv;
        v[lx(x::PITCH_MOD)] = pm;
        v[lx(x::FINE)] = fv;
        if over > 0.01 && osc_on(l) {
            lost.push(format!("{name} pitch: out of range"));
        }
    }
    v[p::CLICK] = click;
    // La FM : OSC 2 module la phase d'OSC 1 (B -> A), meme index une fois le
    // gain du modulateur compte.
    v[layer_x(0, x::FM)] = (r(sgi::OSC1_FM).clamp(0.0, 1.0) / LAYER_GAIN.sqrt()).min(1.0);

    // --- Le sample : un seul son pour tout le Sound Gen, et ses reglages.
    if sample_any {
        let (ra, rb) = (r(sgi::SMP_RS), r(sgi::SMP_RE));
        let (a, b) = (ra.min(rb).clamp(0.0, 1.0), ra.max(rb).clamp(0.0, 1.0));
        let st = r(sgi::SMP_START).clamp(0.0, 1.0);
        let rev = on(sgi::SMP_REV);
        // CP Source part du bout de sa plage : la plage commence (ou finit, a
        // l'envers) la ou le Sound Gen partait.
        let (s0, s1) = if rev {
            (a, b - st * (b - a))
        } else {
            (a + st * (b - a), b)
        };
        let (ls, le) = (r(sgi::SMP_LS), r(sgi::SMP_LE));
        let la = a + ls.min(le).clamp(0.0, 1.0) * (b - a);
        let lb = a + ls.max(le).clamp(0.0, 1.0) * (b - a);
        let span = (s1 - s0).max(1e-9);
        let fa = (la - s0) / span;
        let fb = (lb - s0) / span;
        let looped = on(sgi::SMP_LOOP);
        if looped && (fa < -1e-9 || fb > 1.0 + 1e-9) {
            lost.push("Sample loop: clipped by the start point".into());
        }
        for l in (0..LAYERS).filter(|&l| on(sgi::SMP[l])) {
            v[layer_param(l, g::START)] = s0;
            v[layer_param(l, g::LENGTH)] = (s1 - s0).max(0.001);
            v[layer_param(l, g::LOOP)] = tog(looped);
            v[layer_x(l, x::LOOP_START)] = fa.clamp(0.0, 1.0);
            v[layer_x(l, x::LOOP_END)] = fb.clamp(0.0, 1.0);
            v[layer_x(l, x::XFADE)] = (r(sgi::SMP_XF).clamp(0.0, 500.0) / 500.0).sqrt();
            v[layer_x(l, x::REVERSE)] = tog(rev);
        }
    }

    // --- L'ampli (ENV 1).
    let rhythmic = on(sgi::RHYTHMIC);
    if drone {
        // Le bourdon du Sound Gen n'a pas d'ADSR : il tient a 1, ou suit la
        // porte rythmique lissee par un pole de 0,1 x courbe secondes.
        let c = r(sgi::CURVE).clamp(0.0, 1.0);
        let (a, rl) = if rhythmic {
            (0.275 * c, 0.4 * c)
        } else {
            (0.001, 0.8 * r(sgi::RELEASE))
        };
        v[p::ATTACK] = time_v(a);
        v[p::DECAY] = time_v(0.8 * r(sgi::DECAY));
        v[p::SUSTAIN] = 1.0;
        v[p::RELEASE] = time_v(rl);
        v[p::AMP_DELAY] = 0.0;
        v[p::AMP_HOLD] = 0.0;
        v[p::AMP_SYNC] = en(p::AMP_SYNC, 0);
        if on(sgi::USE_ADSR) {
            lost.push("Drone: the ADSR is not carried over".into());
        }
    } else if !on(sgi::USE_ADSR) {
        // ADSR coupee : une porte franche.
        v[p::ATTACK] = 0.0;
        v[p::DECAY] = 0.0;
        v[p::SUSTAIN] = 1.0;
        v[p::RELEASE] = 0.0;
        v[p::AMP_DELAY] = 0.0;
        v[p::AMP_HOLD] = 0.0;
        v[p::AMP_SYNC] = en(p::AMP_SYNC, 0);
    } else {
        let sy = idx(sgi::ENV1_SYNC, 7);
        let (a, dc, s, rl) = (
            r(sgi::ATTACK),
            r(sgi::DECAY),
            r(sgi::SUSTAIN).clamp(0.0, 1.0),
            r(sgi::RELEASE),
        );
        let (dl, hd) = (r(sgi::ENV1_DELAY), r(sgi::ENV1_HOLD));
        v[p::SUSTAIN] = s;
        v[p::AMP_SYNC] = en(p::AMP_SYNC, SYNC_MAP[sy]);
        if sy == 0 {
            v[p::ATTACK] = time_v(a);
            v[p::DECAY] = time_v(0.8 * dc);
            v[p::RELEASE] = time_v(0.8 * rl);
            v[p::AMP_DELAY] = dh_v(dl);
            v[p::AMP_HOLD] = dh_v(hd);
        } else {
            let (kd, ed) = steps_08(sg_steps(dc, 2.0, 1));
            let (kr, er) = steps_08(sg_steps(rl, 5.0, 1));
            v[p::ATTACK] = sg_steps(a, 2.0, 1) as f64 / 16.0;
            v[p::DECAY] = kd as f64 / 16.0;
            v[p::RELEASE] = kr as f64 / 16.0;
            v[p::AMP_DELAY] = sg_steps(dl, 2.0, 0) as f64 / 16.0;
            v[p::AMP_HOLD] = sg_steps(hd, 2.0, 0) as f64 / 16.0;
            if !(ed && er) {
                lost.push("ENV 1: synced decay/release rounded".into());
            }
        }
    }

    // --- ENV 2-4 : des enveloppes (secondes, palier, division), la loi de
    //     leurs formes. Les memes bornes que les enveloppes d'avant.
    let envs: [Env; 3] = std::array::from_fn(|j| {
        let sy = idx(sgi::env_sync(j), 7);
        let (a, dc, s, rl) = (
            r(sgi::env_attack(j)),
            r(sgi::env_decay(j)),
            r(sgi::env_sustain(j)).clamp(0.0, 1.0),
            r(sgi::env_release(j)),
        );
        let (dl, hd) = (r(sgi::env_delay(j)), r(sgi::env_hold(j)));
        let t = |s: f64| s.clamp(0.001, 5.0);
        if sy == 0 {
            Env {
                dly: dl.clamp(0.0, 2.0),
                atk: t(a),
                hld: hd.clamp(0.0, 2.0),
                dec: t(0.8 * dc),
                sus: s,
                rel: t(0.8 * rl),
                sync: 0,
            }
        } else {
            let (kd, ed) = steps_08(sg_steps(dc, 2.0, 1));
            let (kr, er) = steps_08(sg_steps(rl, 5.0, 1));
            if !(ed && er) {
                lost.push(format!("ENV {}: synced decay/release rounded", j + 2));
            }
            let st = |k: usize| k as f64 / 16.0;
            Env {
                dly: dh_s(st(sg_steps(dl, 2.0, 0))),
                atk: t(time_s(st(sg_steps(a, 2.0, 1)))),
                hld: dh_s(st(sg_steps(hd, 2.0, 0))),
                dec: t(time_s(st(kd))),
                sus: s,
                rel: t(time_s(st(kr))),
                sync: SYNC_MAP[sy] as u8,
            }
        }
    });
    // Une enveloppe reglee (un reglage loin de son defaut) devient une forme
    // meme sans lien : son reglage ne se perd pas.
    let tuned: [bool; 3] = std::array::from_fn(|j| {
        [
            sgi::env_delay(j),
            sgi::env_attack(j),
            sgi::env_hold(j),
            sgi::env_decay(j),
            sgi::env_sustain(j),
            sgi::env_release(j),
            sgi::env_sync(j),
        ]
        .iter()
        .any(|&i| (r(i) - SG_DEFAULTS[i]).abs() > 1e-6 * SG_DEFAULTS[i].abs().max(1.0))
    });

    SgConversion {
        source: (0..N_PARAMS)
            .filter(|&i| is_saved(i))
            .map(|i| (i, v[i]))
            .collect(),
        amp: Env::of_amp(&v),
        envs,
        tuned,
        lost,
    }
}

/// LES ENVELOPPES QUI DEVIENNENT DES FORMES, au meme son : ENV 1 (l'ampli
/// converti, que sa forme suit) si une source la lit ; ENV 2-4 si une source
/// les lit, si elles s'ecartent des defauts du Sound Gen ([`SgConversion::tuned`])
/// ou si la piste d'avant les nommait. `used` : les sources que la piste lit
/// (ses liens, ses axes du pad, ceux de ses snapshots) ; `name` : le nom
/// d'avant d'une source 201..204.
pub fn sg_envs(
    c: &SgConversion,
    used: &[i32],
    name: &dyn Fn(i32) -> Option<String>,
) -> Vec<OldEnv> {
    let mut out = Vec::new();
    let amp_name = name(201);
    if used.contains(&201) || amp_name.is_some() {
        out.push(OldEnv {
            n: 1,
            env: c.amp,
            name: amp_name,
            follow_amp: true,
        });
    }
    for j in 0..3 {
        let code = 202 + j as i32;
        let nm = name(code);
        if used.contains(&code) || c.tuned[j] || nm.is_some() {
            out.push(OldEnv {
                n: j as u8 + 2,
                env: c.envs[j],
                name: nm,
                follow_amp: false,
            });
        }
    }
    out
}

/// LES FORMES DES ENVELOPPES d'une piste convertie (`envs`, de [`sg_envs`]) :
/// une forme SUSTAIN chacune, la loi exacte (`migrate::env_shape`), nommee
/// « ENV n » (ou de son nom d'avant), et la table des numeros (201..204 vers
/// 301..316) qui recale leurs liens. IDEMPOTENTE : une enveloppe qu'une
/// conversion a deja faite (la table `done` de la piste la mene a une forme
/// que la piste tient encore) se reecrit dans son slot ; les autres prennent
/// un slot libre (ni a `own`, ni a `map`, ni dans `busy`). `bar`, `tempo` :
/// ceux du projet.
pub fn sg_env_shapes(
    envs: &[OldEnv],
    done: &CodeMap,
    own: &TrackMods,
    map: &SlotMap,
    busy: &[u8],
    bar: f64,
    tempo: f64,
) -> ToShapes {
    let mut own = own.clone();
    let mut write = Vec::new();
    let mut codes = CodeMap::default();
    let mut approx = Vec::new();
    let mut fresh = Vec::new();
    for e in envs {
        let old = 200 + e.n as i32;
        let to = done.map(old);
        let slot = shapes::slot(to).filter(|_| to != old && own.shape(to).is_some());
        let Some(n) = slot else {
            fresh.push(e.clone());
            continue;
        };
        let c = env_shape(&e.env, bar, tempo);
        let who = own.get(to).map_or_else(String::new, |m| m.name.clone());
        approx.extend(c.approx.iter().map(|a| format!("{who}: {a}")));
        own.set_shape(to, c.shape.clone(), false);
        if let Some(m) = own.get_mut(to) {
            m.follow_amp = e.follow_amp;
        }
        write.push((n as u8, c.shape, true));
        codes.add(old, to);
    }
    let res = to_shapes(
        &[],
        &fresh,
        &[],
        &Mods::default(),
        &own,
        map,
        busy,
        bar,
        tempo,
    );
    write.extend(res.write);
    for &(a, b) in &res.codes.pairs {
        codes.add(a, b);
    }
    approx.extend(res.approx);
    ToShapes {
        own: res.own,
        map: res.map,
        codes,
        write,
        approx,
    }
}

/// Ou vont les liens d'un reglage du Sound Gen mene par une source. Les
/// listes et interrupteurs sans equivalent sur la meme course (formes
/// d'onde, type de filtre, synchros, gammes...) ne vont nulle part, ni les
/// temps des enveloppes ENV 2-4 : leur forme les dessine ([`sg_env_of`]).
pub fn sg_param_target(sg_index: usize) -> Target {
    use Target::{Drop, Source};
    let osc = |a: &[usize; 3]| a.iter().position(|&i| i == sg_index);
    if let Some(l) = osc(&sgi::FREQ).or_else(|| osc(&sgi::PM)) {
        return Source(layer_x(l, x::PITCH_MOD));
    }
    if let Some(l) = osc(&sgi::FINE) {
        return Source(layer_x(l, x::FINE));
    }
    if let Some(l) = osc(&sgi::SEMI) {
        return Source(layer_x(l, x::PITCH_MOD));
    }
    if let Some(l) = osc(&sgi::CENTS) {
        return Source(layer_x(l, x::FINE));
    }
    if let Some(l) = osc(&sgi::WIDTH) {
        return Source(layer_param(l, g::DETUNE));
    }
    if let Some(l) = osc(&sgi::COLOR) {
        return Source(layer_x(l, x::COLOR));
    }
    if let Some(l) = osc(&sgi::PAN) {
        return Source(layer_x(l, x::PAN));
    }
    if let Some(l) = osc(&sgi::VOL) {
        return Source(layer_param(l, g::LEVEL));
    }
    if let Some(l) = osc(&sgi::ON) {
        // (Pas celui d'OSC 1 : l'allumage de A ne se module pas.)
        let i = layer_on(l);
        return if is_modulable(i) { Source(i) } else { Drop };
    }
    match sg_index {
        sgi::AMPLITUDE => Source(p::LEVEL),
        sgi::RHYTHMIC => Source(p::GATE),
        sgi::TICK_RATE => Source(p::GATE_RATE),
        sgi::DUTY => Source(p::GATE_DUTY),
        sgi::ATTACK => Source(p::ATTACK),
        sgi::DECAY => Source(p::DECAY),
        sgi::SUSTAIN => Source(p::SUSTAIN),
        sgi::RELEASE => Source(p::RELEASE),
        sgi::ENV1_DELAY => Source(p::AMP_DELAY),
        sgi::ENV1_HOLD => Source(p::AMP_HOLD),
        sgi::CUTOFF => Source(p::CUTOFF),
        sgi::RES => Source(p::RESO),
        sgi::FILT_ENV => Source(p::ENV),
        sgi::FILT_KEY => Source(p::KEY_TRACK),
        sgi::FILT_VEL => Source(p::VEL_CUTOFF),
        sgi::GLIDE => Source(p::GLIDE),
        sgi::VEL_AMP => Source(p::VEL_AMP),
        sgi::AUTO_GAIN => Source(p::AUTO_GAIN),
        sgi::LEGATO => Source(p::LEGATO),
        sgi::POLY => Source(p::POLY),
        sgi::CONT_NOTE => Source(p::DRONE_PITCH),
        sgi::OSC1_FM => Source(layer_x(0, x::FM)),
        _ => Drop,
    }
}

/// Le chemin du sample d'un Sound Gen, depuis ses donnees `@serialize`
/// (`chain::js_ser`) : un drapeau (`smp_ser`, au moins 1 quand un chemin
/// suit), puis le chemin, un code de caractere par valeur, 1024 au plus,
/// fini par 0. REAPER range chaque valeur en flottant de 32 bits ; une
/// lecture en 64 bits est essayee si la premiere ne tient pas. `None` :
/// aucun chemin.
pub fn sg_sample_path(ser: &[u8]) -> Option<String> {
    fn read(vals: &[f64]) -> Option<String> {
        let (&flag, rest) = vals.split_first()?;
        if !(flag.is_finite() && flag >= 1.0) {
            return None;
        }
        let mut s = String::new();
        for &v in rest.iter().take(1024) {
            if v == 0.0 {
                break;
            }
            if !(v.is_finite() && v >= 1.0 && v.fract() == 0.0) {
                return None;
            }
            s.push(char::from_u32(v as u32)?);
        }
        (!s.trim().is_empty()).then_some(s)
    }
    let f32s: Vec<f64> = ser
        .chunks_exact(4)
        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]) as f64)
        .collect();
    read(&f32s).or_else(|| {
        let f64s: Vec<f64> = ser
            .chunks_exact(8)
            .map(|c| f64::from_le_bytes([c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]]))
            .collect();
        read(&f64s)
    })
}

/// Le reglage mene d'un curseur du Sound Gen, porte sur sa cible : chaque
/// profondeur (la portee de la premiere source, signee, puis les autres) a
/// l'echelle de [`sg_depth_scale`], bornee a +-1 ; la base est celle de la
/// cible (sa valeur convertie).
pub fn sg_remap_state(ps: &PState, sg_index: usize, base: f64) -> PState {
    let k = sg_depth_scale(sg_index);
    let mut out = ps.clone();
    let first = ps.range * if ps.inv { -1.0 } else { 1.0 } * k;
    let first = first.clamp(-1.0, 1.0);
    out.range = first.abs();
    out.inv = first < 0.0;
    for s in out.srcs.iter_mut().skip(1) {
        s.depth = (s.depth * k).clamp(-1.0, 1.0);
    }
    out.base = base.clamp(0.0, 1.0);
    out
}

/// Ce que le modele d'une piste convertie est devenu.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Remapped {
    /// Les reglages menes portes sur CP Source.
    pub moved: usize,
    /// Ceux que rien n'accueille (leurs liens se perdent).
    pub dropped: usize,
    /// ENV 2..4 (rang 0..2) : un de leurs temps etait mene (il se perd, la
    /// forme le dessine).
    pub env_times: [bool; 3],
}

/// Le modele d'une piste dont le Sound Gen (`sg`, son GUID) devient CP Source
/// (`src`) : chaque reglage mene « {sg}#i » part sur sa cible
/// ([`sg_param_target`]), « {src}#j », ses profondeurs a l'echelle, sa base
/// donnee par `base` (la valeur convertie de la cible, normalisee comme
/// REAPER la lit). Deux reglages vers la meme cible (la frequence et le
/// decalage d'un oscillateur) : le premier garde sa base, les sources du
/// second s'ajoutent (quatre au plus). Les cles du Sound Gen quittent le
/// modele, menees ou non.
pub fn remap_sg_model(
    params: &mut std::collections::BTreeMap<String, PState>,
    sg: &str,
    src: &str,
    base: &dyn Fn(Target) -> f64,
) -> Remapped {
    let mut out = Remapped::default();
    let keys: Vec<(String, usize)> = params
        .keys()
        .filter_map(|k| {
            split_pkey(k)
                .filter(|(g, _)| *g == sg)
                .map(|(_, i)| (k.clone(), i))
        })
        .collect();
    for (k, i) in keys {
        let Some(ps) = params.remove(&k) else {
            continue;
        };
        let led = (ps.sel && !ps.srcs.is_empty()) || ps.pad_drives();
        if !led {
            continue;
        }
        let tgt = sg_param_target(i);
        let dest = match tgt {
            Target::Source(j) => Some(pkey(src, j)),
            Target::Drop => None,
        };
        let Some(dest) = dest else {
            out.dropped += 1;
            if let Some(n) = sg_env_of(i) {
                out.env_times[(n - 2) as usize] = true;
            }
            continue;
        };
        let moved = sg_remap_state(&ps, i, base(tgt));
        match params.get_mut(&dest) {
            Some(have) if have.sel && (!have.srcs.is_empty() || have.pad_drives()) => {
                for (r, s) in moved.srcs.iter().enumerate() {
                    if have.srcs.len() >= MAX_SOURCES {
                        break;
                    }
                    if have.index_of(s.slot).is_some() {
                        continue;
                    }
                    let mut s = s.clone();
                    s.depth = moved.span(r, 1.0).clamp(-1.0, 1.0);
                    have.srcs.push(s);
                }
            }
            _ => {
                params.insert(dest, moved);
            }
        }
        out.moved += 1;
    }
    out
}

/// Le facteur d'une profondeur de lien (en unites normalisees) quand la
/// course differe : la meme excursion de l'autre cote. Exact pour les lois
/// lineaires (hauteur, cents, balance, coupure, gate...) ; pour les temps
/// (racine du Sound Gen contre cube de CP Source), la course entiere du
/// Sound Gen sur la meme duree. 1 quand le reglage ne va nulle part. Le
/// module borne le resultat a +-1.
pub fn sg_depth_scale(sg_index: usize) -> f64 {
    let osc = |a: &[usize; 3]| a.contains(&sg_index);
    // Une unite de CP Source : 96 demi-tons de Pitch Mod, 200 cents de Fine.
    if osc(&sgi::FREQ) {
        // `:log` 20..20000 Hz : une unite = log2(1000) octaves.
        return 12.0 * CUT_OCT / 96.0;
    }
    if osc(&sgi::PM) {
        return 127.0 / 96.0;
    }
    if osc(&sgi::FINE) {
        return 100.0 / 200.0;
    }
    if osc(&sgi::SEMI) || osc(&sgi::CENTS) {
        // +-48 demi-tons sur 96, +-100 cents sur 200 : la meme course.
        return 1.0;
    }
    if osc(&sgi::WIDTH) {
        // 100 cents de largeur ; Detune : +-50 v cents.
        return 2.0;
    }
    if osc(&sgi::COLOR) {
        return -0.5;
    }
    match sg_index {
        sgi::AMPLITUDE => 1.0 / (0.5 * LAYER_GAIN),
        sgi::ATTACK => time_v(2.0),
        sgi::DECAY => time_v(0.8 * 2.0),
        sgi::RELEASE => time_v(0.8 * 5.0),
        // -1..1 : e x 6 octaves ; Env : v x 0,5 x log2(1000).
        sgi::FILT_ENV => 2.0 * 6.0 / (0.5 * CUT_OCT),
        sgi::POLY => 7.0 / 15.0,
        sgi::OSC1_FM => 1.0 / LAYER_GAIN.sqrt(),
        _ => 1.0,
    }
}
