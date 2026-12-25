//! Le moteur de CP Source : seize voix (et seize traines), le jeu (notes,
//! mono, bourdon et sa porte), le rendu au rythme de controle.
//!
//! LE RYTHME. Tout ce qui coute se calcule par TICK de 32 echantillons au
//! plus (le `FTICK` du Sound Gen) : hauteurs (une puissance par couche),
//! coefficients, lissage. Dans le tick, ce qui bouge glisse en ligne droite
//! d'une fin de tick a la suivante. Un evenement (note, reglage, front de la
//! porte) coupe le tick a son echantillon : une note ne joue jamais un tick
//! avec les valeurs de la precedente.
//!
//! RIEN NE CLAQUE.
//! - Une voix volee, une frappe mono non liee : ce qui sonnait part sur une
//!   TRAINE (une copie de la voix entiere, filtre et phases compris) qui
//!   s'eteint en 5 ms ; la voix repart de zero.
//! - CC 120, la remise a zero de l'hote : tout s'eteint en 5 ms.
//! - CE QUI EST POSE ([`Structure`] : le mode d'une couche, son unisson, la
//!   source et la sorte de sa FM, la plage et la boucle de son sample, le
//!   sample lui-meme, le type de filtre, l'anti-repliement) ne glisse pas :
//!   il se FOND. Chaque voix se dedouble ; l'ombre continue avec ce qui
//!   valait (ses phases, ses lectures, son filtre, ses reglages), la voix
//!   prend ce qui vaut, et l'une passe a l'autre en [`XFADE_S`]. Ce qui est
//!   pose pendant le fondu attend sa fin.
//! - TOUT D'UN COUP (un tirage, un etat relu : [`LEAP`]) : le meme fondu,
//!   meme si rien de pose n'a change.
//! - Un reglage continu qui bouge seul passe par trois poles de 2,2 ms.
//! - Une note lachee avec un relacher de quelques ms : le depart de la chute
//!   s'arrondit ([`REL_ROUND_S`]) ; un temps de l'ampli qu'on tourne sous une
//!   note la rejoint sans angle (`Amp::reshape`).
//! - Un sample refrappe : l'ancienne lecture s'eteint en 5 ms sous la neuve,
//!   qui entre au temps de l'attaque ([`LayerState::cut`]).
//!
//! LE BOURDON (Trigger = Drone). Fixed : la voix 0 tient Drone Note, toujours,
//! sans note jouee ; CC 120 et 123 ne l'arretent pas. Keys : les notes jouees
//! S'ACCROCHENT, une voix par note, jusqu'a Poly ; rien ne sonne avant la
//! premiere (Drone Note ne sert pas). Lachees, elles tiennent (aucun
//! relachement au note-off). Une touche enfoncee pendant que d'autres le sont
//! s'ajoute a l'accord ; une touche enfoncee quand toutes etaient lachees
//! ouvre un accord neuf : l'accord d'avant tient encore `CHORD_S` (une de ses
//! notes rejouee dans ce delai continue sans refrappe), puis se relache. Une
//! note remplacee par une seule glisse si Glide est mis ; un accord ne glisse
//! pas. La porte mene toutes les voix accrochees ensemble. CC 123 et 120,
//! quitter le bourdon ou passer en Fixed relachent l'accord ; il ne
//! s'enregistre pas (un etat relu : le silence jusqu'a la prochaine note).
//! L'AMPLI TIENT, LES FORMES SUIVENT LES TOUCHES : une forme qui suit les
//! notes part a la touche (une note commune a deux accords aussi, qui
//! continue sans refrappe) et relache quand la touche se leve, comme sa copie
//! dans le JSFX de la piste (le point que la vue montre) ; Fixed ecoute les
//! touches pour elles seules. La porte, allumee, les mene a leur place.
//!
//! Aucune allocation ici apres `Engine::new` : tableaux fixes, voix en boite.

use std::sync::Arc;

use cp_shape::{Clock, Shape, amp};

use crate::dsp::{self, CUT_OCT, Decimator, GTable, Rng, Smooth, TICK, Tables};
use crate::modrt::{AMP_FIX_S, Amp, ModRt, VoiceMod};
use crate::modu::{self, Dst, ROUTES, Table};
use crate::sample::Sample;
use crate::wavetable::{self, WtMips};
use crate::{
    FmFrom, FmType, LAYERS, MAX_GRAINS, MAX_UNISON, MAX_VOICES, Mode, N_PARAMS, bend_range_st, bin,
    dh_s, fm_blend, fm_depth, fm_from, fm_of, fm_phase, fm_rate, fm_top, fm_type, g, gate_duty,
    gate_hz, gate_sync_beats, grain_ms, layer_on, layer_param, layer_x, note_of, p, pitch_mod_st,
    pitch_st, poly_of, time_s, unison_of, x, xfade_ms,
};

const TAILS: usize = 16;
/// Les ombres d'un fondu : une par voix, rangees apres les traines.
const GHOST: usize = MAX_VOICES + TAILS;
const SLOTS: usize = GHOST + MAX_VOICES;
const STACK: usize = 16;
/// Le lisseur de la roue de hauteur, apres les reglages.
const BEND: usize = N_PARAMS;
/// Le lisseur du gain automatique.
const AGAIN: usize = N_PARAMS + 1;
/// L'ouverture de la saturation ([`dsp::drive_open`]).
const OPEN: usize = N_PARAMS + 2;
const N_SM: usize = N_PARAMS + 3;
const TAIL_S: f64 = 0.005;
/// Le fondu de ce qui est pose : plus court que l'ecart entre deux ecritures
/// d'un bouton qu'on tourne (16 ms), chacune a donc le sien.
const XFADE_S: f64 = 0.012;
/// LE SAUT : tant de reglages qui bougent d'autant au meme instant (un etat
/// relu, un tirage) ne sont pas des boutons qu'on tourne. Lisses ensemble, ils
/// passeraient par un son que personne n'a demande (la FM deja la, le filtre
/// encore ouvert) ; l'ancien son se fond donc, entier, dans le neuf.
const LEAP: (usize, f64) = (4, 0.1);
const CLICK_S: f64 = 0.005;
const FADE_IN_S: f64 = 0.001;
const END_FADE_S: f64 = 0.002;
const RESTART_S: f64 = 0.005;
/// La lecture neuve d'une note refrappee entre au temps de l'attaque, dans
/// ces bornes : une attaque franche le reste, une attaque douce ne claque pas.
const REENTER_S: [f64; 2] = [0.001, 0.005];
/// Un temps de l'ampli tourne sous une note : son niveau rejoint la forme
/// neuve en ce temps.
const AMP_JOIN_S: f64 = 0.008;
/// Un relacher plus court que `REL_SHORT_S[1]` arrondit son depart, tout
/// entier (4 ms) sous `REL_SHORT_S[0]` : une chute de 1 ms coupe une note en
/// un claquement. Au-dessus, la loi de la v0.3 au bit pres.
const REL_ROUND_S: f64 = 0.004;
const REL_SHORT_S: [f64; 2] = [0.005, 0.02];
/// Le temps qu'un accord neuf a pour se poser au bourdon Keys : les notes
/// d'un accord joue a la main arrivent a quelques dizaines de ms l'une de
/// l'autre ; une note de l'accord d'avant rejouee dans ce delai continue
/// sans refrappe. Passe ce delai, l'accord d'avant se relache.
const CHORD_S: f64 = 0.04;
/// La FM lineaire : la moyenne de la source se suit sous cette frequence et
/// s'enleve (la hauteur reste au centre).
const FM_DC_HZ: f64 = 3.0;
/// L'anneau et l'AM : la composante continue de leur produit (deux couches a
/// l'unisson) s'enleve sous cette frequence ; coupee avec la voix ou la
/// couche, elle ferait un pop.
const RING_DC_HZ: f64 = 8.0;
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

#[derive(Clone, Copy, Debug, Default)]
struct Grain {
    on: bool,
    pos: f64,
    step: f32,
    age: f32,
    len: f32,
    /// L'age ou le son finit sous le grain (l'infini : il y tient) : le
    /// grain s'y eteint en douceur au lieu d'etre coupe.
    cut: f32,
    gl: f32,
    gr: f32,
}

/// Une lecture coupee qui s'eteint : sa place, le gain qu'elle avait, ce qui
/// lui reste (de 1 a 0).
#[derive(Clone, Copy, Debug, Default)]
struct Cut {
    pos: f64,
    gain: f64,
    left: f64,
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
    // fondu d'entree (sa longueur : 0, celle d'une note neuve), les lectures
    // coupees d'une note refrappee.
    pos: f64,
    rate: f64,
    drate: f64,
    age: f64,
    enter: f64,
    cuts: [Cut; 2],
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
    /// Ses deux dernieres sorties avant son anneau ou son AM : ce qu'elle
    /// lit quand elle se module elle-meme (son anneau sur lui-meme
    /// s'eteindrait, produit apres produit).
    fb: [f64; 2],
    /// Sa derniere sortie : ce que lit une couche qui se calcule avant elle.
    last: f64,
    /// La moyenne lente de la source d'une FM lineaire.
    fdc: f64,
    /// La composante continue du produit (anneau, AM), par canal.
    rdc: [f64; 2],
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
            enter: 0.0,
            cuts: [Cut::default(); 2],
            eg: 1.0,
            done: false,
            sl: (0, 0.0),
            grains: [Grain::default(); MAX_GRAINS],
            next_grain: 0.0,
            nlo: [0.0; 2],
            nhi: [0.0; 2],
            fb: [0.0; 2],
            last: 0.0,
            fdc: 0.0,
            rdc: [0.0; 2],
            fresh: true,
        }
    }
}

impl LayerState {
    /// La lecture repart de `pos`, en fondu d'entree.
    fn read_from(&mut self, pos: f64) {
        self.pos = pos;
        self.age = 0.0;
        self.eg = 1.0;
        self.done = false;
    }

    /// Le gain de la lecture : son fondu d'entree (celui d'une note neuve en
    /// ligne droite, l'ampli l'arrondit), sa fin.
    #[inline]
    fn read_gain(&self, fade_in: f64) -> f64 {
        let mut g = ease(self.eg);
        if self.enter > 0.0 {
            if self.age < self.enter {
                g *= ease(self.age / self.enter);
            }
        } else if self.age < fade_in {
            g *= self.age / fade_in;
        }
        g
    }

    /// La note refrappee : la lecture d'avant s'eteint d'ou elle est (du gain
    /// qu'elle a : elle entrait ou finissait peut-etre), a la place de la
    /// plus faible des deux coupees ; la neuve part de `pos` et entre en
    /// `enter` echantillons.
    fn cut(&mut self, pos: f64, enter: f64, fade_in: f64) {
        let gain = if self.done {
            0.0
        } else {
            self.read_gain(fade_in)
        };
        if gain > 0.0 {
            let weight = |c: &Cut| c.gain * c.left;
            let k = usize::from(weight(&self.cuts[1]) < weight(&self.cuts[0]));
            self.cuts[k] = Cut {
                pos: self.pos,
                gain,
                left: 1.0,
            };
        }
        self.read_from(pos);
        self.enter = enter;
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
    /// L'ampli : sa forme qui court, le niveau entendu.
    amp: Amp,
    /// Les formes de la modulation interne qui suivent les notes.
    vm: VoiceMod,
    /// La hauteur jouee (demi-tons MIDI, le glide y vit) et sa cible.
    pitch: f64,
    target: f64,
    /// Le fondu d'une traine ou d'un CC 120 (1 : aucun).
    fade: f64,
    fade_step: f64,
    side: Side,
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
            amp: Amp::default(),
            vm: VoiceMod::default(),
            pitch: 60.0,
            target: 60.0,
            fade: 1.0,
            fade_step: 0.0,
            side: Side::Full,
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

/// Sa place dans le fondu de ce qui est pose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    /// Hors du fondu (une note nee pendant qu'il court).
    Full,
    /// Elle entre, avec ce qui est pose maintenant.
    In,
    /// Elle sort (une ombre, une traine d'avant), avec ce qui l'etait.
    Out,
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

/// CE QUI EST POSE : ce qui ne glisse pas d'une valeur a l'autre et change en
/// fondu (voir le module).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Structure {
    mode: [Mode; LAYERS],
    uni: [usize; LAYERS],
    fm: [(FmFrom, FmType); LAYERS],
    region: [Region; LAYERS],
    ftype: usize,
    aa: usize,
}

/// La plage d'un sample, telle que les reglages la disent (0..1) ; au repos
/// dans les autres modes, qui ne la lisent pas.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Region {
    start: f64,
    length: f64,
    looped: bool,
    from: f64,
    to: f64,
    xfade: f64,
    reverse: bool,
    base: u8,
}

/// Un fondu sans angle : `t^2 (3 - 2 t)`.
#[inline]
fn ease(t: f64) -> f64 {
    t * t * (3.0 - 2.0 * t)
}

/// L'ampli du moment : sa forme (generee des reglages DAHDSR, ou dessinee et
/// menee par eux), le pole du palier (la vitesse de la chute : un Sustain
/// qu'on tourne glisse, jamais plus vite qu'en `AMP_FIX_S`) et celui du
/// relacher (une forme finie qui tient un niveau apres le note-off).
#[derive(Clone, Debug)]
struct AmpC {
    shape: Shape,
    dec: f64,
    rel: f64,
    /// L'attaque, en secondes, et l'arrondi du depart du relacher, en
    /// echantillons.
    atk: f64,
    round: f64,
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
    k_fdc: f64,
    k_rdc: f64,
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
            k_fdc: k(FM_DC_HZ),
            k_rdc: k(RING_DC_HZ),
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
    pub const OPEN: usize = ENV + 5;
    /// L'interrupteur, le niveau et la balance (0..1) de chaque couche, pour
    /// une voix qui les module (ils ne servent pas sans modulation).
    const LAY: usize = ENV + 6;
    pub const fn on(l: usize) -> usize {
        LAY + 3 * l
    }
    pub const fn lev(l: usize) -> usize {
        LAY + 3 * l + 1
    }
    pub const fn pan(l: usize) -> usize {
        LAY + 3 * l + 2
    }
    pub const N: usize = LAY + 3 * crate::LAYERS;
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
    /// La FM : d'ou, comment, et de combien d'octaves elle pousse la lecture
    /// (le niveau de la table d'ondes ou du sample en tient compte).
    from: FmFrom,
    fmt: FmType,
    own: bool,
    fm_oct: f64,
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
            from: FmFrom::Noise,
            fmt: FmType::Phase,
            own: false,
            fm_oct: 0.0,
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
#[derive(Clone)]
struct Ctx {
    n: usize,
    os: usize,
    r0: [f64; r::N],
    rd: [f64; r::N],
    /// Le fondu de ce qui est pose : ou il en est au debut du tick, son pas.
    x0: f64,
    xd: f64,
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
    glide_k: f64,
    kk: f64,
    rc: RateC,
    /// Le multiplicateur de hauteur de chaque couche a l'echantillon (une
    /// voix modulee ; 1 sinon).
    pmul: [f64; LAYERS],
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

    /// Ce qui glisse, de la fin du tick d'avant (`prev`) a la fin de celui-ci
    /// (`rn`), et les couches qui en ont besoin.
    fn glide(&mut self, prev: &mut [f64; r::N], rn: &[f64; r::N], md: &ModRt) {
        for i in 0..r::N {
            self.r0[i] = prev[i];
            self.rd[i] = (rn[i] - prev[i]) / self.n as f64;
        }
        let live = |i: usize| prev[i] != 0.0 || rn[i] != 0.0;
        // Une couche dont le niveau (ou la balance) est module, ou la FM,
        // peut sonner meme a zero.
        let modded = |d: Dst| md.active() && md.dsts[..md.n_dsts].iter().any(|x| x.dst == d);
        self.audible = std::array::from_fn(|l| {
            live(r::at(l, r::GL))
                || live(r::at(l, r::GR))
                || ((modded(Dst::LayerLevel(l)) || modded(Dst::Pan(l))) && live(r::on(l)))
        });
        let fm = std::array::from_fn(|l| live(r::at(l, r::FM)) || modded(Dst::Fm(l)));
        self.needed = needed(&self.lay, self.audible, fm);
        *prev = *rn;
    }
}

/// Ce que le rendu d'une voix lit sans l'ecrire.
#[derive(Clone, Copy)]
struct Shared<'a> {
    gtab: &'a GTable,
    samples: &'a [Option<Arc<Sample>>; LAYERS],
    amp: &'a AmpC,
    md: &'a ModRt,
}

/// Un cote du fondu : ce qui est pose, ses sons, ses reglages.
#[derive(Clone, Copy)]
struct Face<'a> {
    st: &'a Structure,
    samples: &'a [Option<Arc<Sample>>; LAYERS],
    pr: &'a [f64; N_PARAMS],
    sm: &'a [Smooth; N_SM],
}

/// Le moteur : ses voix, ses reglages, ses sons charges.
pub struct Engine {
    sr: f64,
    params: [f64; N_PARAMS],
    sm: [Smooth; N_SM],
    kt: [f64; TICK + 1],
    gtab: GTable,
    tabs: &'static Tables,
    wt: &'static WtMips,
    rc: [RateC; 2],
    voices: Box<[Voice]>,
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
    /// Ce qui est pose, ce qui le sera au prochain fondu, ce qui l'etait
    /// (les ombres y jouent), et ou en est le fondu (1 : aucun).
    cur: Structure,
    want: Structure,
    old: Structure,
    xf: f64,
    pending: [Option<Option<Arc<Sample>>>; LAYERS],
    samples: [Option<Arc<Sample>>; LAYERS],
    old_samples: [Option<Arc<Sample>>; LAYERS],
    /// Les reglages au dernier tick, et si l'un a bouge depuis.
    last: [f64; N_PARAMS],
    touched: bool,
    /// Ceux des ombres : elles suivent ce qui valait avant le fondu.
    old_params: [f64; N_PARAMS],
    old_sm: [Smooth; N_SM],
    tr: Transport,
    beats: f64,
    lock: bool,
    gate_ph: f64,
    gate_open: bool,
    ampc: AmpC,
    /// Le tempo et la mesure de l'ampli calcule (aucun : a refaire).
    env_key: Option<(u64, u64)>,
    /// La modulation interne.
    mrt: ModRt,
    /// Le plan de la modulation est a refaire (le tempo a change).
    mod_dirty: bool,
    /// Le niveau de sortie passait dans les voix au tick d'avant.
    level_pv: bool,
    /// Les formes d'une voix pour le tick (une voix a la fois).
    vbuf: Box<[[f64; TICK]; modu::SLOTS]>,
    rprev: [f64; r::N],
    rprev_old: [f64; r::N],
    rfresh: bool,
    /// Un fondu vient de partir : les valeurs qui dependent de ce qui est
    /// pose ne glissent pas depuis celles d'avant.
    rstruct: bool,
    out: Outputs,
}

impl Engine {
    /// Un moteur a ces reglages par defaut (hors du fil audio : il batit ses
    /// tables).
    pub fn new(sr: f64) -> Engine {
        let sr = sr.max(8000.0);
        let params = crate::defaults();
        let mut e = Engine {
            sr,
            params,
            sm: [Smooth::default(); N_SM],
            kt: dsp::smooth_k(sr),
            gtab: GTable::new(sr),
            tabs: dsp::tables(),
            wt: wavetable::mips(),
            rc: [RateC::new(sr), RateC::new(2.0 * sr)],
            // (Sur le tas d'emblee : un tableau de cette taille passerait
            // par la pile du fil de l'hote.)
            voices: vec![Voice::default(); SLOTS].into_boxed_slice(),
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
            old: structure(&params),
            xf: 1.0,
            pending: [None, None, None],
            samples: [None, None, None],
            old_samples: [None, None, None],
            last: params,
            touched: false,
            old_params: params,
            old_sm: [Smooth::default(); N_SM],
            tr: Transport::default(),
            beats: 0.0,
            lock: false,
            gate_ph: 0.0,
            gate_open: false,
            ampc: AmpC {
                shape: amp::free(&amp::Times {
                    dly: 0.0,
                    atk: 0.001,
                    hld: 0.0,
                    dec: 0.1,
                    sus: 0.5,
                    rel: 0.1,
                }),
                dec: 0.0,
                rel: 0.0,
                atk: 0.001,
                round: 0.0,
            },
            env_key: None,
            mrt: ModRt::new(sr),
            mod_dirty: false,
            level_pv: false,
            vbuf: Box::new([[0.0; TICK]; modu::SLOTS]),
            rprev: [0.0; r::N],
            rprev_old: [0.0; r::N],
            rfresh: true,
            rstruct: false,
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
        self.sm[OPEN].snap(dsp::drive_open(self.params[p::DRIVE]));
        self.end_cross();
        self.want = structure(&self.params);
        self.cur = self.want;
        self.last = self.params;
        self.touched = false;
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
    /// passent par [`Engine::set_param`] (les sorties, les boites aux
    /// lettres et la modulation interne ne sont pas des entrees d'ici).
    pub fn sync(&mut self, vals: &[f64]) {
        for (i, &v) in vals.iter().take(N_PARAMS).enumerate() {
            let ours = crate::is_output(i) || crate::is_mailbox(i) || modu::owns(i);
            if !ours && v != self.params[i] {
                self.set_param(i, v);
            }
        }
    }

    /// Un reglage qui arrive, a l'echantillon courant (entre deux
    /// `process`) : sa cible de lissage, un front de HOLD, un changement de
    /// mode ou de structure.
    pub fn set_param(&mut self, i: usize, v: f64) {
        if i >= N_PARAMS || crate::is_output(i) || modu::owns(i) {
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
        self.touched = true;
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
                        // depuis son niveau ; ses formes reviennent aux
                        // touches.
                        self.drone_strike(false);
                        self.shapes_follow_keys();
                    }
                }
            }
            p::DRIVE => self.sm[OPEN].set(dsp::drive_open(v)),
            p::BEND_RANGE => {
                let t = self.bend * bend_range_st(v);
                self.sm[BEND].set(t);
            }
            p::ATTACK
            | p::DECAY
            | p::SUSTAIN
            | p::RELEASE
            | p::AMP_DELAY
            | p::AMP_HOLD
            | p::AMP_SYNC => {
                self.env_key = None;
            }
            _ => {}
        }
        if is_structural(i) {
            self.want = structure(&self.params);
        }
    }

    /// Le son d'une couche (0 A, 1 B, 2 C) ; il arrive en fondu si quelque
    /// chose sonne.
    pub fn set_sample(&mut self, layer: usize, s: Option<Arc<Sample>>) {
        if layer >= LAYERS {
            return;
        }
        self.pending[layer] = Some(s);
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
            self.mod_dirty = true;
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

    /// La phase de l'oscillateur de la couche `l`, voix 0 (tests : une
    /// couche qui ne sert a rien ne tourne pas).
    #[cfg(test)]
    pub(crate) fn phase_of(&self, l: usize) -> f64 {
        self.voices[0].lay[l].ph[0]
    }

    /// Les traines qui s'eteignent encore (tests).
    #[cfg(test)]
    pub(crate) fn tails(&self) -> usize {
        self.voices[MAX_VOICES..GHOST]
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
                (i, v.age, v.amp.env, v.pitch)
            })
    }

    // -----------------------------------------------------------------------
    // Les notes.

    /// Une note (MIDI ou CLAP).
    pub fn note_on(&mut self, key: u8, vel: f32) {
        let key = key.min(127);
        // Le rang de cette note depuis le Play : le hasard des formes qui
        // suivent les notes (la n-ieme note tire comme dans la copie de la
        // piste).
        self.mrt.rank += 1.0;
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
            self.down = [0; 2];
            self.shapes_follow_keys();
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
        self.shapes_follow_keys();
        let step = 1.0 / (TAIL_S * self.sr);
        let fixed = self.fixed();
        for (i, v) in self.voices.iter_mut().enumerate() {
            if v.active && v.fade_step == 0.0 && !(fixed && i == 0) {
                v.fade_step = step;
                v.held = false;
            }
        }
    }

    /// La remise a zero de l'hote : tout s'eteint en 5 ms (coupe net, ce qui
    /// sonne claquerait) ; le bourdon repart de zero (Keys : sur l'accord
    /// accroche).
    pub fn kill(&mut self) {
        let step = 1.0 / (TAIL_S * self.sr);
        for v in self.voices.iter_mut().filter(|v| v.active) {
            v.held = false;
            if v.fade_step == 0.0 {
                v.fade_step = step;
            }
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
            } else if !from_hold {
                // Fixed : la note ne change rien, les formes l'entendent.
                self.down[(key / 64) as usize] |= 1u64 << (key % 64);
                self.shapes_strike(0);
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
            // La note reste accrochee ; seule la touche se leve.
            if !from_hold {
                self.down[(key / 64) as usize] &= !(1u64 << (key % 64));
                self.shapes_follow_keys();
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
            self.restrike(i, vel, true);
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
            v.amp.release(&self.ampc.shape, self.ampc.round);
            self.mrt.voice_release(&mut v.vm);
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
        let t = (MAX_VOICES..GHOST)
            .find(|&t| !self.voices[t].active)
            .or_else(|| {
                (MAX_VOICES..GHOST).min_by(|&a, &b| {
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
        self.restructure();
        self.clock += 1;
        self.notes += 1;
        let seed = ((i as u64) << 40) ^ self.notes;
        let phase = bin(self.params[p::PHASE], 3);
        let clock = self.mod_clock();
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
            pitch: glide_from.unwrap_or(key as f64),
            target: key as f64,
            vg: Smooth::at(vg),
            vg_prev: vg,
            click: 0.0,
            rng: Rng::new(seed),
            ..Voice::default()
        };
        v.amp.start(&self.ampc.shape, &clock);
        self.mrt.voice_start(&mut v.vm);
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
    /// [`Engine::drone_strike`]). `shapes` : ses formes aussi.
    fn restrike(&mut self, i: usize, vel: f64, shapes: bool) {
        if !self.voices[i].active {
            return;
        }
        self.env_coefs();
        self.restructure();
        self.clock += 1;
        let geo: [(f64, f64); LAYERS] = std::array::from_fn(|l| self.read_start(l));
        let rc = self.rc[oversampling(self.cur.aa) - 1];
        let enter = self.ampc.atk.clamp(REENTER_S[0], REENTER_S[1]) * rc.sr;
        let v = &mut self.voices[i];
        v.age = self.clock;
        v.vel = vel;
        v.held = true;
        v.amp.restrike(&self.ampc.shape);
        if shapes {
            self.mrt.voice_restrike(&mut v.vm);
        }
        v.click = 0.0;
        for (l, ls) in v.lay.iter_mut().enumerate() {
            ls.cut(geo[l].0, enter, rc.fade_in);
        }
    }

    /// La position de depart du son de la couche `l` (trames) et le sens.
    fn read_start(&self, l: usize) -> (f64, f64) {
        let Some(s) = self.samples[l].as_ref() else {
            return (0.0, 1.0);
        };
        let c = geometry(&self.cur.region[l], s);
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
        self.drone_strike(self.gate_active());
        if self.gate_active() && !self.gate_reset() {
            self.drone_release();
        }
    }

    /// Le bourdon refrappe (la porte s'ouvre ou s'eteint, HOLD) : chaque voix
    /// du bourdon depuis son niveau, ou de zero si elle s'etait tue.
    /// `shapes` : ses formes partent avec elle ; sinon elles attendent une
    /// touche.
    fn drone_strike(&mut self, shapes: bool) {
        for i in 0..MAX_VOICES {
            let Some((key, vel)) = self.drone_note(i) else {
                continue;
            };
            let v = &self.voices[i];
            if v.active && v.fade_step == 0.0 {
                self.restrike(i, vel, shapes);
            } else {
                if v.active {
                    self.make_tail(i);
                }
                self.start(i, key, vel, false, None);
                if !shapes && !self.key_down(i) {
                    self.mrt.voice_rest(&mut self.voices[i].vm);
                }
            }
        }
    }

    /// La touche de la voix `i` du bourdon est enfoncee (Fixed : une touche,
    /// n'importe laquelle).
    fn key_down(&self, i: usize) -> bool {
        if !self.keys {
            return self.down != [0; 2];
        }
        let k = self.voices[i].key;
        self.down[(k / 64) as usize] & (1u64 << (k % 64)) != 0
    }

    /// Une touche joue les formes de la voix `i` du bourdon, qui continue.
    /// La porte, allumee, les mene.
    fn shapes_strike(&mut self, i: usize) {
        if !self.gate_active() && self.voices[i].active {
            self.mrt.voice_restrike(&mut self.voices[i].vm);
        }
    }

    /// Les formes des voix du bourdon dont la touche est levee jouent leur
    /// fin (celles qui l'ont deja jouee n'y font rien).
    fn shapes_follow_keys(&mut self) {
        if !self.drone || self.gate_active() {
            return;
        }
        for i in 0..MAX_VOICES {
            let mine = if self.keys {
                self.latch[i].is_some() || self.outgoing & (1 << i) != 0
            } else {
                i == 0
            };
            if mine && self.voices[i].active && !self.key_down(i) {
                self.mrt.voice_release(&mut self.voices[i].vm);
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
        // Deja dans l'accord : sa voix tient, ses formes repartent.
        if let Some(i) = (0..MAX_VOICES).find(|&i| self.latch[i].is_some_and(|l| l.key == key)) {
            self.shapes_strike(i);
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
            self.shapes_strike(i);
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
                self.shapes_strike(i);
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
                self.drone_strike(true);
            } else {
                self.shapes_follow_keys();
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
            self.drone_strike(true);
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
            self.drone_strike(true);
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
            self.drone_strike(true);
        } else if !open && self.gate_open {
            self.gate_open = false;
            self.drone_release();
        }
    }

    // -----------------------------------------------------------------------
    // Ce qui est pose, et son fondu.

    /// Assez de reglages ont bouge d'assez, d'un coup ([`LEAP`]) ?
    fn leaps(&self) -> bool {
        let (count, by) = LEAP;
        self.touched
            && (0..N_PARAMS)
                .filter(|&i| (self.params[i] - self.last[i]).abs() > by && domain(i, 0.0).is_some())
                .count()
                >= count
    }

    /// Ce qui est pose a change (ou tout a bouge) : tout de suite si rien ne
    /// sonne, sinon en fondu. Ce qui bouge au meme instant change avec : les
    /// ombres gardent l'ancienne valeur, les voix ont la neuve d'emblee, a
    /// poids nul. Appele quand il faut le savoir (un tick, une note) et pas a
    /// chaque reglage : ce qui arrive ensemble change ensemble.
    fn restructure(&mut self) {
        if self.xf < 1.0 {
            return;
        }
        let change = self.want != self.cur || self.pending.iter().any(|x| x.is_some());
        if !change && !self.leaps() {
            return;
        }
        let sounding = self.voices.iter().any(|v| v.active);
        self.old = self.cur;
        self.cur = self.want;
        let (old, cur) = (&self.old, &self.cur);
        let mut fresh: [bool; LAYERS] = std::array::from_fn(|l| old.mode[l] != cur.mode[l]);
        for (l, slot) in self.pending.iter_mut().enumerate() {
            // (Le fil principal garde une copie de chaque son : rien ne se
            // libere ici.)
            self.old_samples[l] = self.samples[l].clone();
            if let Some(s) = slot.take() {
                self.samples[l] = s;
                fresh[l] = true;
            }
        }
        if !sounding {
            self.old_samples = [None, None, None];
            return;
        }
        let geo: [(f64, f64); LAYERS] = std::array::from_fn(|l| self.read_start(l));
        // Les ombres et les traines gardent ce qui etait pose.
        let (main, rest) = self.voices.split_at_mut(MAX_VOICES);
        let (tails, ghosts) = rest.split_at_mut(TAILS);
        for t in tails.iter_mut().filter(|t| t.active) {
            t.side = Side::Out;
        }
        let (old, cur) = (&self.old, &self.cur);
        // Le taux des generateurs, d'une fois a l'autre.
        let os = oversampling(cur.aa) as f64 / oversampling(old.aa) as f64;
        for (v, g) in main.iter_mut().zip(ghosts.iter_mut()) {
            g.active = v.active;
            if !v.active {
                continue;
            }
            *g = *v;
            g.side = Side::Out;
            v.side = Side::In;
            if os != 1.0 {
                v.dec.clear();
                v.click *= os;
            }
            for (l, ls) in v.lay.iter_mut().enumerate() {
                ls.fresh |= fresh[l]
                    || os != 1.0
                    || old.uni[l] != cur.uni[l]
                    || old.region[l].base != cur.region[l].base;
                if old.fm[l] != cur.fm[l] {
                    ls.fdc = 0.0;
                    ls.rdc = [0.0; 2];
                }
                if fresh[l] {
                    ls.read_from(geo[l].0);
                    ls.cuts = [Cut::default(); 2];
                    for gr in ls.grains.iter_mut() {
                        gr.on = false;
                    }
                    ls.next_grain = 0.0;
                } else if os != 1.0 {
                    ls.age *= os;
                    ls.enter *= os;
                    ls.next_grain *= os;
                    for gr in ls.grains.iter_mut() {
                        gr.step /= os as f32;
                        gr.age *= os as f32;
                        gr.len *= os as f32;
                        gr.cut *= os as f32;
                    }
                }
            }
        }
        self.old_params = self.last;
        self.old_sm = self.sm;
        for i in 0..N_PARAMS {
            if self.params[i] == self.last[i] {
                continue;
            }
            if let Some(z) = domain(i, self.last[i]) {
                self.old_sm[i].set(z);
            }
            // (Le niveau de sortie est sur la somme des deux ; un reglage que
            // la modulation mene n'a qu'une base, pour les deux.)
            if i != p::LEVEL
                && !self.mrt.leads(i)
                && let Some(z) = domain(i, self.params[i])
            {
                self.sm[i].snap(z);
            }
            if i == p::DRIVE {
                self.old_sm[OPEN].set(dsp::drive_open(self.last[i]));
                self.sm[OPEN].snap(dsp::drive_open(self.params[i]));
            }
        }
        self.xf = 0.0;
        self.rstruct = true;
        self.rprev_old = self.rprev;
    }

    /// Le fondu finit : les ombres se taisent.
    fn end_cross(&mut self) {
        self.xf = 1.0;
        self.old_samples = [None, None, None];
        for v in self.voices.iter_mut() {
            if v.side == Side::Out {
                v.active = false;
            }
            v.side = Side::Full;
        }
    }

    fn auto_gain_target(&self) -> f64 {
        if self.params[p::AUTO_GAIN] < 0.5 {
            return 1.0;
        }
        let sum: f64 = (0..LAYERS)
            .map(|l| self.sm[layer_on(l)].z * self.sm[layer_param(l, g::LEVEL)].z)
            .sum();
        if sum > 1.0 { 1.0 / sum } else { 1.0 }
    }

    // -----------------------------------------------------------------------
    // Le rendu.

    /// L'AMPLI : sa forme, refaite quand un de ses reglages change (ou le
    /// tempo, cale), ou qu'un ampli dessine arrive. Les temps sont ceux de
    /// la v0.3 (le retard et le maintien en echantillons entiers) ; la forme
    /// generee suit sa loi a 1e-5 pres (`cp_shape::amp`). Une voix qui sonne
    /// garde sa place dans la nouvelle forme. Sans allocation.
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
        let mut times = amp::Times {
            dly: (dl * sr).round() / sr,
            atk: a,
            hld: (hd * sr).round() / sr,
            dec: d,
            sus: pr[p::SUSTAIN],
            rel: rl,
        };
        let shape = match self.mrt.table.amp.as_ref() {
            Some(drawn) => amp::apply(drawn, &times),
            None => {
                // La v0.3 atteint le sommet a un echantillon entier (la
                // rampe y est bornee a 1) et chute a partir de lui : le reste
                // de l'echantillon tient le sommet.
                let at = a * sr;
                times.hld += (at.ceil() - at) / sr;
                amp::free(&times)
            }
        };
        // Le pole de la chute, borne : l'ecart d'un ampli qui change sous une
        // note ne retombe jamais plus vite qu'en AMP_FIX_S (une chute de 2 ms
        // rattrapait un point tire en un claquement).
        self.ampc.dec = (1.0 - (-4.0 / (d * sr)).exp()).min(1.0 - (-1.0 / (AMP_FIX_S * sr)).exp());
        self.ampc.rel = 1.0 - (-4.0 / (rl * sr)).exp();
        self.ampc.atk = a;
        let [lo, hi] = REL_SHORT_S;
        self.ampc.round = REL_ROUND_S * sr * ((hi - rl) / (hi - lo)).clamp(0.0, 1.0);
        if shape != self.ampc.shape {
            let old = std::mem::replace(&mut self.ampc.shape, shape);
            for v in self.voices.iter_mut().filter(|v| v.active) {
                v.amp.reshape(&old, &self.ampc.shape, AMP_JOIN_S * self.sr);
            }
        }
    }

    /// La forme de l'ampli du moment (tests, l'interface a venir).
    pub fn amp_shape(&self) -> &Shape {
        &self.ampc.shape
    }

    // -----------------------------------------------------------------------
    // La modulation interne.

    /// UNE TABLE ARRIVE (une copie, sans allocation) : elle se pose tout de
    /// suite, ou au debut du tick qui suit le fondu des routes qui changent.
    pub fn set_mod_table(&mut self, t: &Table) {
        // Aucune route a eteindre d'abord : elle se pose tout de suite (une
        // note du meme bloc la trouve).
        if self.mrt.offer(t) {
            self.mod_settle();
        }
    }

    /// La table qui joue.
    pub fn mod_table(&self) -> &Table {
        &self.mrt.table
    }

    /// La profondeur d'une route (son reglage 0..1), lissee, a l'echantillon
    /// courant.
    pub fn set_depth(&mut self, k: usize, v: f64) {
        let v = if v.is_finite() {
            v.clamp(0.0, 1.0)
        } else {
            0.5
        };
        self.mrt.set_depth(k, v);
    }

    /// Les profondeurs d'un coup, sans lissage (l'activation, un etat relu).
    pub fn init_depths(&mut self, d: &[f64]) {
        for (k, &v) in d.iter().take(ROUTES).enumerate() {
            let v = if v.is_finite() {
                v.clamp(0.0, 1.0)
            } else {
                0.5
            };
            self.mrt.snap_depth(k, v);
        }
    }

    /// Les profondeurs du plugin, comparees une par une.
    pub fn sync_depths(&mut self, d: &[f64]) {
        for (k, &v) in d.iter().take(ROUTES).enumerate() {
            if v != self.mrt.raw_depth(k) {
                self.set_depth(k, v);
            }
        }
    }

    /// La valeur de reglage d'une profondeur.
    pub fn depth(&self, k: usize) -> f64 {
        self.mrt.raw_depth(k)
    }

    /// Le transport tel que les formes le lisent (un transport sans position
    /// fait courir les formes calees au tempo, sans se caler).
    fn mod_clock(&self) -> Clock {
        Clock {
            srate: self.sr,
            tempo: self.tr.tempo(),
            bar: self.tr.bar_beats(),
            playing: self.tr.playing && self.tr.beats.is_some(),
            beat: self.beats,
        }
    }

    /// Une table qui attendait se pose : le plan, les formes des voix, l'ampli
    /// s'il a change.
    fn mod_settle(&mut self) {
        if !self.mrt.settle() {
            return;
        }
        self.mrt.compile(self.tr.tempo(), self.tr.bar_beats());
        self.mrt.reshape_globals();
        for v in self.voices.iter_mut().filter(|v| v.active) {
            self.mrt.voice_reshape(&mut v.vm);
        }
        if self.mrt.previous().amp != self.mrt.table.amp {
            self.env_key = None;
            self.env_coefs();
        }
    }

    /// La valeur des formes d'un slot au dernier tick, par echantillon (les
    /// tests) : globale, ou de la voix `v`.
    #[cfg(test)]
    pub(crate) fn mod_trace(&self, slot: usize, voice: Option<usize>) -> f64 {
        match voice {
            None => self.mrt.gbuf[slot][0],
            Some(v) => self.voices[v].vm.prev[slot],
        }
    }

    #[cfg(test)]
    pub(crate) fn mod_buf(&self, slot: usize) -> [f64; TICK] {
        self.mrt.gbuf[slot]
    }

    /// Le niveau d'ampli de la voix `i` (tests).
    #[cfg(test)]
    pub(crate) fn env_of(&self, i: usize) -> Option<f64> {
        let v = &self.voices[i];
        v.active.then_some(v.amp.env)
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
            env = env.max(v.amp.env * v.fade);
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
        // Ce qui est pose : un fondu part, ou avance.
        self.restructure();
        let x0 = self.xf;
        self.xf = (x0 + n as f64 / (XFADE_S * self.sr)).min(1.0);
        let crossing = x0 < 1.0;
        self.sm[AGAIN].set(self.auto_gain_target());
        for s in self.sm.iter_mut() {
            s.tick(kk);
        }
        if crossing {
            for s in self.old_sm.iter_mut() {
                s.tick(kk);
            }
            // La roue est un geste, pas un reglage : elle mene tout.
            self.old_sm[BEND] = self.sm[BEND];
        }
        if self.touched {
            self.touched = false;
            self.last = self.params;
        }
        // La modulation interne : une table qui attend se pose, les formes
        // globales avancent (meme sans voix : une boucle court toujours).
        self.mod_settle();
        if self.mod_dirty {
            self.mod_dirty = false;
            self.mrt.compile(self.tr.tempo(), self.tr.bar_beats());
        }
        let level_pv = self.mrt.level_pv;
        {
            let clock = self.mod_clock();
            let sm = &self.sm;
            let base = |i: usize| norm_of(sm, i);
            let heard = self.voices.iter().any(|v| v.active);
            self.mrt.tick(n, clock, kk, heard, &base);
        }
        if !self.voices.iter().any(|v| v.active) {
            // Rien ne sonne : la sortie est deja nulle, et le prochain tick
            // qui sonne repart des valeurs du moment, sans glissade.
            self.rfresh = true;
            return;
        }
        let face = Face {
            st: &self.cur,
            samples: &self.samples,
            pr: &self.params,
            sm: &self.sm,
        };
        let mut c = self.ctx(n, kk, face);
        let mut rn = [0.0; r::N];
        self.ramps(&c, face.sm, &mut rn);
        if self.rfresh {
            self.rprev = rn;
            self.rprev_old = rn;
        } else if level_pv != self.level_pv {
            // Le niveau passe dans les voix (ou en revient) : le gain de
            // sortie saute avec lui, sans glisser (le produit ne bouge pas).
            self.rprev[r::MASTER] = rn[r::MASTER];
        }
        self.rfresh = false;
        self.level_pv = level_pv;
        if std::mem::take(&mut self.rstruct) {
            let master = self.rprev[r::MASTER];
            self.rprev = rn;
            self.rprev[r::MASTER] = master;
        }
        c.x0 = x0;
        c.xd = (self.xf - x0) / n as f64;
        c.glide(&mut self.rprev, &rn, &self.mrt);
        // Les ombres : ce qui valait avant.
        let ghost = crossing.then(|| {
            let face = Face {
                st: &self.old,
                samples: &self.old_samples,
                pr: &self.old_params,
                sm: &self.old_sm,
            };
            let mut g = self.ctx(n, kk, face);
            self.ramps(&g, face.sm, &mut rn);
            (g.x0, g.xd) = (c.x0, c.xd);
            g.glide(&mut self.rprev_old, &rn, &self.mrt);
            g
        });

        let mut acc = [[0.0f64; TICK]; 2];
        let sh = Shared {
            gtab: &self.gtab,
            samples: &self.samples,
            amp: &self.ampc,
            md: &self.mrt,
        };
        let sh_old = Shared {
            samples: &self.old_samples,
            ..sh
        };
        for v in self.voices.iter_mut().filter(|v| v.active) {
            match &ghost {
                Some(g) if v.side == Side::Out => {
                    render_voice(v, g, &sh_old, &mut acc, &mut self.vbuf)
                }
                _ => render_voice(v, &c, &sh, &mut acc, &mut self.vbuf),
            }
        }
        for s in 0..n {
            let g = c.v(r::MASTER, s);
            out_l[s] = (acc[0][s] * g) as f32;
            out_r[s] = (acc[1][s] * g) as f32;
        }
        if crossing && self.xf >= 1.0 {
            self.end_cross();
        }
    }

    /// Ce que les voix d'un cote du fondu lisent pour le tick.
    fn ctx(&self, n: usize, kk: f64, face: Face) -> Ctx {
        let Face {
            st,
            samples,
            pr,
            sm,
        } = face;
        let os = oversampling(st.aa);
        let rc = self.rc[os - 1];
        let sm = |i: usize| sm[i].z;
        let glide = dh_s(pr[p::GLIDE]);
        let lay: [LayCtl; LAYERS] = std::array::from_fn(|l| {
            let q = |gi: usize| pr[layer_param(l, gi)];
            let xq = |k: usize| pr[layer_x(l, k)];
            let mode = st.mode[l];
            let uni = st.uni[l];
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
                base: if mode == Mode::Sample {
                    st.region[l].base as f64
                } else {
                    note_of(xq(x::BASE)) as f64
                },
                snap: xq(x::SNAP) >= 0.5,
                from: st.fm[l].0,
                fmt: st.fm[l].1,
                own: st.fm[l].0.own(l),
                ..LayCtl::default()
            };
            // La moitie de l'excursion : au plus vite, ce qui replie est
            // bref ; au plus lent, le son garde ses aigus.
            let fm = fm_depth_z(c.fmt, c.own, sm(layer_x(l, x::FM)));
            c.fm_oct = match c.fmt {
                // (Rien ne bouge la lecture d'un grain.)
                _ if mode == Mode::Granular => 0.0,
                FmType::Linear => (1.0 + 0.5 * fm).log2(),
                FmType::Expo => 0.5 * fm,
                _ => 0.0,
            };
            if let Some(s) = samples[l].as_ref().filter(|s| s.frames() > 1) {
                let geo = geometry(&st.region[l], s);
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
            x0: 1.0,
            xd: 0.0,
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
            ftype: st.ftype,
            aa: st.aa,
            glide_k: if glide <= 0.0 {
                1.0
            } else {
                1.0 - (-(n as f64) / (glide * self.sr)).exp()
            },
            kk,
            rc,
            pmul: [1.0; LAYERS],
            lam,
            tabs: self.tabs,
            wt: self.wt,
        }
    }

    /// Les valeurs qui glissent, a la fin du tick.
    fn ramps(&self, c: &Ctx, sm: &[Smooth; N_SM], rn: &mut [f64; r::N]) {
        let sm = |i: usize| sm[i].z;
        for (l, lc) in c.lay.iter().enumerate() {
            let on = sm(layer_on(l));
            let level = on * sm(layer_param(l, g::LEVEL));
            let pan = 2.0 * sm(layer_x(l, x::PAN)) - 1.0;
            let bl = if pan <= 0.0 { 1.0 } else { 1.0 - pan };
            let br = if pan >= 0.0 { 1.0 } else { 1.0 + pan };
            rn[r::at(l, r::GL)] = level * bl;
            rn[r::at(l, r::GR)] = level * br;
            rn[r::on(l)] = on;
            rn[r::lev(l)] = sm(layer_param(l, g::LEVEL));
            rn[r::pan(l)] = sm(layer_x(l, x::PAN));
            rn[r::at(l, r::SHAPE)] = sm(layer_param(l, g::SHAPE));
            rn[r::at(l, r::POS)] = sm(layer_param(l, g::POSITION));
            rn[r::at(l, r::WARP)] = sm(layer_param(l, g::WARP));
            rn[r::at(l, r::NOISE)] = sm(layer_x(l, x::NOISE));
            rn[r::at(l, r::COLOR)] = sm(layer_x(l, x::COLOR));
            rn[r::at(l, r::FM)] = fm_depth_z(lc.fmt, lc.own, sm(layer_x(l, x::FM)));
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
        rn[r::OPEN] = sm(OPEN);
        rn[r::CLICK] = sm(p::CLICK);
        // Le niveau mene par la modulation interne passe dans chaque voix.
        let level = if self.mrt.level_pv { 1.0 } else { sm(p::LEVEL) };
        rn[r::MASTER] = level * 0.5 * sm(AGAIN);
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
fn geometry(r: &Region, s: &Sample) -> Geo {
    let frames = s.frames() as f64;
    let mut a = r.start * frames;
    let b = (a + r.length.max(0.001) * frames).min(frames - 1.0);
    if a > b - 2.0 {
        a = (b - 2.0).max(0.0);
    }
    let dir = if r.reverse { -1.0 } else { 1.0 };
    let la = a + r.from.min(r.to) * (b - a);
    let lb = a + r.from.max(r.to) * (b - a);
    let xn = (xfade_ms(r.xfade) * 0.001 * s.rate).min((lb - la) * 0.5);
    Geo {
        frames,
        a,
        b,
        la,
        lb,
        ll: lb - la - xn,
        xn,
        looped: r.looped && lb - la >= 2.0,
        dir,
        start: if dir > 0.0 { a } else { b },
        smp_k: s.rate / (440.0 * ((r.base as f64 - 69.0) / 12.0).exp2()),
    }
}

/// Ce qui est pose, lu dans les reglages.
fn structure(pr: &[f64; N_PARAMS]) -> Structure {
    let mode: [Mode; LAYERS] = std::array::from_fn(|l| Mode::of(pr[layer_param(l, g::MODE)]));
    Structure {
        mode,
        uni: std::array::from_fn(|l| unison_of(pr[layer_param(l, g::VOICES)])),
        fm: std::array::from_fn(|l| (FmFrom::of(pr[fm_from(l)]), FmType::of(pr[fm_type(l)]))),
        region: std::array::from_fn(|l| {
            if mode[l] != Mode::Sample {
                return Region::default();
            }
            let q = |gi: usize| pr[layer_param(l, gi)];
            let xq = |k: usize| pr[layer_x(l, k)];
            Region {
                start: q(g::START),
                length: q(g::LENGTH),
                looped: q(g::LOOP) >= 0.5,
                from: xq(x::LOOP_START),
                to: xq(x::LOOP_END),
                xfade: xq(x::XFADE),
                reverse: xq(x::REVERSE) >= 0.5,
                base: note_of(xq(x::BASE)),
            }
        }),
        ftype: bin(pr[p::FILTER_TYPE], 6),
        aa: bin(pr[p::ANTI_ALIAS], 3),
    }
}

/// Les pas des generateurs par echantillon (« Anti-Alias High » : 2).
fn oversampling(aa: usize) -> usize {
    if aa == 2 { 2 } else { 1 }
}

/// Un reglage que [`Structure`] garde.
fn is_structural(i: usize) -> bool {
    if let Some((_, gi)) = crate::gen_of(i) {
        return matches!(gi, g::MODE | g::VOICES | g::START | g::LENGTH | g::LOOP);
    }
    if let Some((_, k)) = crate::x_of(i) {
        return matches!(
            k,
            x::LOOP_START | x::LOOP_END | x::XFADE | x::REVERSE | x::BASE
        );
    }
    matches!(i, p::FILTER_TYPE | p::ANTI_ALIAS) || fm_of(i).is_some()
}

/// La profondeur de la FM pour la valeur lissee `z` de son bouton (`v^2`, voir
/// [`domain`]) : la loi de [`fm_depth`], au bit pres.
fn fm_depth_z(ty: FmType, own: bool, z: f64) -> f64 {
    match ty {
        FmType::Ring | FmType::Am => z.max(0.0).sqrt(),
        _ => z * fm_top(ty, own),
    }
}

/// Les couches a calculer : celles qui s'entendent, et tout ce qu'elles lisent
/// par leur FM, de proche en proche.
fn needed(lay: &[LayCtl; LAYERS], audible: [bool; LAYERS], fm: [bool; LAYERS]) -> [bool; LAYERS] {
    let mut out = audible;
    for _ in 1..LAYERS {
        for l in 0..LAYERS {
            if out[l]
                && fm[l]
                && let FmFrom::Layer(k) = lay[l].from
            {
                out[k] = true;
            }
        }
    }
    out
}

/// La valeur que lisse le lisseur d'un reglage (`None` : pas lisse). Pitch
/// se lisse en demi-tons (ses pas glissent), la FM au carre (la loi de ses
/// profondeurs), l'allumage d'une couche en 0/1 (elle entre et sort en fondu).
fn domain(i: usize, v: f64) -> Option<f64> {
    if let Some((_, gi)) = crate::gen_of(i) {
        return match gi {
            g::PITCH => Some(pitch_st(v)),
            g::SHAPE | g::DETUNE | g::POSITION | g::WARP | g::LEVEL => Some(v),
            _ => None,
        };
    }
    if let Some((_, k)) = crate::x_of(i) {
        return match k {
            x::FINE => Some(crate::fine_ct(v)),
            x::PITCH_MOD => Some(pitch_mod_st(v)),
            x::FM => Some(v * v),
            x::PAN | x::SPREAD | x::NOISE | x::COLOR => Some(v),
            _ => None,
        };
    }
    match i {
        p::A_ON | p::B_ON | p::C_ON => Some(if v >= 0.5 { 1.0 } else { 0.0 }),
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

/// La valeur lissee d'un reglage, ramenee a 0..1 (la base d'une destination
/// de la modulation interne) : l'inverse de [`domain`].
fn norm_of(sm: &[Smooth; N_SM], i: usize) -> f64 {
    let z = sm[i].z;
    let v = match Dst::of(i) {
        Some(Dst::Pitch(_)) => (z / 48.0 + 1.0) * 0.5,
        Some(Dst::Fine(_)) => (z / 100.0 + 1.0) * 0.5,
        Some(Dst::Fm(_)) => z.max(0.0).sqrt(),
        _ => z,
    };
    v.clamp(0.0, 1.0)
}

// ---------------------------------------------------------------------------
// Le rendu d'une voix, pour un tick.

fn render_voice(
    v: &mut Voice,
    c0: &Ctx,
    sh: &Shared,
    acc: &mut [[f64; TICK]; 2],
    vbuf: &mut [[f64; TICK]; modu::SLOTS],
) {
    let n = c0.n;
    // Le glide : un pole par tick (le Sound Gen, au bloc).
    if v.pitch != v.target {
        v.pitch += (v.target - v.pitch) * c0.glide_k;
        if (v.target - v.pitch).abs() < 1e-4 {
            v.pitch = v.target;
        }
    }
    let fb_end =
        c0.cut_oct + c0.key_track * (v.pitch - 69.0) / 12.0 + c0.vel_cut * (v.vel - 1.0) * 4.0;
    v.vg.set(1.0 - c0.vel_amp * (1.0 - v.vel));
    v.vg.tick(c0.kk);
    if v.fresh {
        v.fb_prev = fb_end;
        v.vg_prev = v.vg.z;
    }
    let dfb = (fb_end - v.fb_prev) / n as f64;
    let dvg = (v.vg.z - v.vg_prev) / n as f64;
    let nsub = (n * c0.os) as f64;
    // La modulation interne : les formes de la voix pour le tick, et sa copie
    // du tick, que les routes menent a chaque echantillon.
    let md = sh.md;
    let mut sums = [0.0f64; ROUTES];
    let mut own: Option<Ctx> = None;
    if md.active() {
        md.voice_tick(&mut v.vm, n, vbuf);
        let mut o = c0.clone();
        voice_prep(&mut o, md, vbuf, n, &mut sums);
        own = Some(o);
    }
    // Un etat de filtre qui n'est plus un nombre, ou qui tombe dans les
    // denormaux : a zero.
    for st in v.ic.iter_mut().flatten() {
        if !st.is_finite() || st.abs() < 1e-30 {
            *st = 0.0;
        }
    }
    for l in 0..LAYERS {
        if c0.needed[l] {
            layer_prep(v, l, own.as_ref().unwrap_or(c0), sh, nsub);
        }
    }
    v.fresh = false;
    let (fb0, vg0) = (v.fb_prev, v.vg_prev);
    v.fb_prev = fb_end;
    v.vg_prev = v.vg.z;
    let one_shot = (0..LAYERS).any(|l| c0.audible[l] && c0.lay[l].mode == Mode::Sample);
    let ampc = sh.amp;
    // L'ampli du tick, d'un trait.
    let mut envs = [0.0f64; TICK];
    let alive = v
        .amp
        .render(&ampc.shape, ampc.dec, ampc.rel, &mut envs[..n]);
    let mut done = false;

    for s in 0..n {
        // Les routes a cet echantillon : le niveau et la coupure de la voix,
        // le reste dans sa copie du tick.
        let (lev, cut) = match own.as_mut() {
            Some(o) => voice_mods(o, md, vbuf, s, &mut sums),
            None => (1.0, 0.0),
        };
        let c: &Ctx = own.as_ref().unwrap_or(c0);
        let env = envs[s];
        // Les generateurs, au taux de base ou surechantillonnes.
        let (a, b) = if c.os == 2 {
            let (a0, b0) = gen_step(v, c, sh, s);
            let (a1, b1) = gen_step(v, c, sh, s);
            let (d, o) = (c.v(r::DRIVE, s), c.v(r::OPEN, s));
            v.dec.push(
                [dsp::drive_by(a0, d, o), dsp::drive_by(a1, d, o)],
                [dsp::drive_by(b0, d, o), dsp::drive_by(b1, d, o)],
            )
        } else {
            let (a, b) = gen_step(v, c, sh, s);
            let (d, o) = (c.v(r::DRIVE, s), c.v(r::OPEN, s));
            (dsp::drive_by(a, d, o), dsp::drive_by(b, d, o))
        };
        // Tout ce qui jouait une fois a fini : la voix se relache (au bout
        // du tick : elle ne sonne deja plus).
        if one_shot
            && !done
            && !v.amp.rel
            && (0..LAYERS).all(|l| !c.audible[l] || c.lay[l].mode != Mode::Sample || v.lay[l].done)
            && (0..LAYERS).all(|l| !c.audible[l] || c.lay[l].mode == Mode::Sample)
        {
            done = true;
        }
        // Le filtre (TPT SVF), sa coupure en octaves.
        let oct = fb0 + dfb * (s + 1) as f64 + c.v(r::ENV, s) * env + cut;
        let gg = sh.gtab.at(oct);
        let k = c.v(r::K, s).clamp(0.01, 2.0);
        let (a, b) = filter(&mut v.ic, c.ftype, gg, k, a, b);
        // L'ampli.
        let mut amp = env * (vg0 + dvg * (s + 1) as f64) * lev;
        if v.fade_step > 0.0 {
            v.fade -= v.fade_step;
            if v.fade <= 0.0 {
                v.active = false;
                return;
            }
            amp *= ease(v.fade);
        }
        // Le fondu de ce qui est pose.
        if v.side != Side::Full {
            let x = ease((c.x0 + c.xd * (s + 1) as f64).min(1.0));
            amp *= if v.side == Side::In { x } else { 1.0 - x };
        }
        acc[0][s] += a * amp;
        acc[1][s] += b * amp;
    }
    if done {
        v.amp.release(&ampc.shape, ampc.round);
    }
    if !alive {
        v.active = false;
    }
}

/// La copie du tick d'une voix modulee : ce que les routes menent cesse de
/// glisser (chaque echantillon le pose) ; la hauteur d'une couche calee sur
/// sa gamme se module au rythme de controle (calee avant la gamme, comme en
/// v0.3).
fn voice_prep(
    o: &mut Ctx,
    md: &ModRt,
    vbuf: &[[f64; TICK]; modu::SLOTS],
    n: usize,
    sums: &mut [f64; ROUTES],
) {
    let mut snap_mod = false;
    for d in &md.dsts[..md.n_dsts] {
        for i in dst_ramps(d.dst) {
            o.rd[i] = 0.0;
        }
        if let Dst::Pitch(l) = d.dst {
            snap_mod |= o.lay[l].snap && o.scale > 0;
        }
    }
    if snap_mod {
        md.sums(n - 1, vbuf, sums);
        for (di, d) in md.dsts[..md.n_dsts].iter().enumerate() {
            if let Dst::Pitch(l) = d.dst
                && o.lay[l].snap
                && o.scale > 0
            {
                let b = md.base(di, n - 1);
                let u = (b + sums[di]).clamp(0.0, 1.0);
                o.lay[l].pitch += 96.0 * (u - b);
            }
        }
    }
}

/// Les valeurs glissantes qu'une destination remplace.
fn dst_ramps(d: Dst) -> impl Iterator<Item = usize> {
    let (a, b) = match d {
        Dst::LayerLevel(l) | Dst::Pan(l) => (r::at(l, r::GL), Some(r::at(l, r::GR))),
        Dst::Fm(l) => (r::at(l, r::FM), None),
        Dst::Shape(l) => (r::at(l, r::SHAPE), None),
        Dst::Position(l) => (r::at(l, r::POS), None),
        Dst::Warp(l) => (r::at(l, r::WARP), None),
        Dst::Noise(l) => (r::at(l, r::NOISE), None),
        Dst::Color(l) => (r::at(l, r::COLOR), None),
        Dst::Env => (r::ENV, None),
        Dst::Reso => (r::K, None),
        Dst::Drive => (r::DRIVE, Some(r::OPEN)),
        Dst::Click => (r::CLICK, None),
        Dst::Level | Dst::Pitch(_) | Dst::Fine(_) | Dst::Cutoff => (usize::MAX, None),
    };
    [a].into_iter().chain(b).filter(|&i| i != usize::MAX)
}

/// LES ROUTES A UN ECHANTILLON pour une voix : chaque destination prend
/// `clamp01(base + somme)` dans sa loi ; rend le niveau de la voix et le
/// decalage de sa coupure (octaves).
#[inline]
fn voice_mods(
    o: &mut Ctx,
    md: &ModRt,
    vbuf: &[[f64; TICK]; modu::SLOTS],
    s: usize,
    sums: &mut [f64; ROUTES],
) -> (f64, f64) {
    md.sums(s, vbuf, sums);
    let mut lev = 1.0;
    let mut cut = 0.0;
    let mut pd = [0.0f64; LAYERS];
    let mut ll: [Option<f64>; LAYERS] = [None; LAYERS];
    let mut lp: [Option<f64>; LAYERS] = [None; LAYERS];
    for (di, d) in md.dsts[..md.n_dsts].iter().enumerate() {
        let b = md.base(di, s);
        let u = (b + sums[di]).clamp(0.0, 1.0);
        match d.dst {
            Dst::Level => lev = u,
            Dst::LayerLevel(l) => ll[l] = Some(u),
            Dst::Pan(l) => lp[l] = Some(u),
            Dst::Pitch(l) => {
                if !(o.lay[l].snap && o.scale > 0) {
                    pd[l] += 96.0 * (u - b);
                }
            }
            Dst::Fine(l) => pd[l] += 2.0 * (u - b),
            Dst::Fm(l) => {
                let lc = &o.lay[l];
                o.r0[r::at(l, r::FM)] = fm_depth(lc.fmt, lc.own, u);
            }
            Dst::Cutoff => cut = CUT_OCT * (u - b),
            Dst::Shape(l) => o.r0[r::at(l, r::SHAPE)] = u,
            Dst::Position(l) => o.r0[r::at(l, r::POS)] = u,
            Dst::Warp(l) => o.r0[r::at(l, r::WARP)] = u,
            Dst::Noise(l) => o.r0[r::at(l, r::NOISE)] = u,
            Dst::Color(l) => o.r0[r::at(l, r::COLOR)] = u,
            Dst::Env => o.r0[r::ENV] = u * 0.5 * CUT_OCT,
            Dst::Reso => o.r0[r::K] = 2.0 - 1.98 * u,
            Dst::Drive => {
                o.r0[r::DRIVE] = u;
                o.r0[r::OPEN] = dsp::drive_open(u);
            }
            Dst::Click => o.r0[r::CLICK] = u,
        }
    }
    for l in 0..LAYERS {
        if ll[l].is_some() || lp[l].is_some() {
            let on = o.v(r::on(l), s);
            let level = ll[l].unwrap_or_else(|| o.v(r::lev(l), s));
            let pan = 2.0 * lp[l].unwrap_or_else(|| o.v(r::pan(l), s)) - 1.0;
            let bl = if pan <= 0.0 { 1.0 } else { 1.0 - pan };
            let br = if pan >= 0.0 { 1.0 } else { 1.0 + pan };
            o.r0[r::at(l, r::GL)] = on * level * bl;
            o.r0[r::at(l, r::GR)] = on * level * br;
        }
        o.pmul[l] = if pd[l] != 0.0 {
            dsp::exp2_fast(pd[l] / 12.0)
        } else {
            1.0
        };
    }
    (lev, cut)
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
                wavetable::level_of(c.lam - (note - 69.0) / 12.0 - lc.fm_oct)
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
                    s.level_for(rate * lc.fm_oct.exp2())
                };
            }
        }
    }
    ls.fresh = false;
}

/// Un pas des generateurs d'une voix : C, B puis A, chacune sous sa FM, le
/// bruit de chaque couche, le clic ; avant la saturation. Une couche lue par
/// une autre se prend avant son niveau ; si elle se calcule apres (A pour B),
/// ou si c'est elle-meme, c'est sa sortie d'avant qui se lit (elle-meme : la
/// moyenne des deux dernieres, ce qui calme la boucle).
#[inline]
fn gen_step(v: &mut Voice, c: &Ctx, sh: &Shared, s: usize) -> (f64, f64) {
    let mut m = [0.0f64; LAYERS];
    let (mut a, mut b) = (0.0, 0.0);
    for l in (0..LAYERS).rev() {
        if !c.needed[l] {
            continue;
        }
        let lc = &c.lay[l];
        let fm = c.v(r::at(l, r::FM), s);
        let on = fm > 0.0;
        let mut src = 0.0;
        // Le decalage de la lecture et sa vitesse (la hauteur modulee
        // comprise).
        let (mut pm, mut mul) = (0.0, c.pmul[l]);
        if on {
            src = match lc.from {
                FmFrom::Layer(k) if k == l => 0.5 * (v.lay[l].fb[0] + v.lay[l].fb[1]),
                FmFrom::Layer(k) if k > l => m[k],
                FmFrom::Layer(k) => v.lay[k].last,
                FmFrom::Noise => v.rng.bi(),
            };
            match lc.fmt {
                FmType::Phase => pm = fm_phase(lc.fmt, fm, src),
                FmType::Linear => {
                    let ls = &mut v.lay[l];
                    ls.fdc += (src - ls.fdc) * c.rc.k_fdc;
                    mul *= fm_rate(lc.fmt, fm, src - ls.fdc);
                }
                FmType::Expo => mul *= fm_rate(lc.fmt, fm, src),
                FmType::Ring | FmType::Am => {}
            }
        }
        let (mut x, mut y) = layer_step(v, l, c, sh, s, pm, mul);
        let ls = &mut v.lay[l];
        ls.fb = [0.5 * (x + y), ls.fb[0]];
        if on && !lc.fmt.bends() {
            let (dry, wet, src) = fm_blend(lc.fmt, fm, src);
            for (o, dc) in [&mut x, &mut y].into_iter().zip(ls.rdc.iter_mut()) {
                let pr = *o * src;
                *dc += (pr - *dc) * c.rc.k_rdc;
                *o = *o * dry + (pr - *dc) * wet;
            }
        }
        m[l] = 0.5 * (x + y);
        ls.last = m[l];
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
fn layer_step(
    v: &mut Voice,
    l: usize,
    c: &Ctx,
    sh: &Shared,
    s: usize,
    pm: f64,
    mul: f64,
) -> (f64, f64) {
    let lc = &c.lay[l];
    let (mut x, mut y) = match lc.mode {
        Mode::Osc | Mode::Wavetable => osc_layer(&mut v.lay[l], lc, c, l, s, (pm, mul)),
        Mode::Sample => match sh.samples[l].as_ref() {
            Some(sm) if sm.frames() > 1 => sample_layer(&mut v.lay[l], lc, c, sm, pm, mul),
            _ => (0.0, 0.0),
        },
        Mode::Granular => match sh.samples[l].as_ref() {
            Some(sm) if sm.frames() > 1 => {
                grain_layer(&mut v.lay[l], &mut v.rng, c, sm, l, s, c.pmul[l])
            }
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

/// L'oscillateur qui se transforme, ou la table d'ondes, en unisson. `pm` : le
/// decalage de la lecture (tours) ; `mul` : sa vitesse (negative : a
/// l'envers).
#[inline]
fn osc_layer(
    ls: &mut LayerState,
    lc: &LayCtl,
    c: &Ctx,
    l: usize,
    s: usize,
    (pm, mul): (f64, f64),
) -> (f64, f64) {
    let aa = c.aa > 0;
    let shape = c.v(r::at(l, r::SHAPE), s);
    let (pos, warp) = (c.v(r::at(l, r::POS), s), c.v(r::at(l, r::WARP), s));
    let (mut a, mut b) = (0.0, 0.0);
    // Sous une FM en frequence comme en phase, le pas du PolyBLEP est celui
    // que la lecture vient de faire.
    let bent = mul != c.pmul[l];
    for u in 0..lc.uni {
        let inc0 = ls.inc[u];
        ls.inc[u] = inc0 + ls.dinc[u];
        // La hauteur modulee a l'echantillon (bornee a la moitie d'un tour).
        let inc = if mul == 1.0 {
            inc0
        } else {
            (inc0 * mul).clamp(-0.5, 0.5)
        };
        let ph = ls.ph[u];
        let (q, dq) = if pm != 0.0 || bent {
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
        if !(0.0..1.0).contains(&np) {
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
    let at = |f: usize, h: usize| {
        let x = c.wt.read(f, h, qw);
        if warp > 0.0 {
            x - c.wt.mean(f, h, warp)
        } else {
            x
        }
    };
    let rd = |f: usize| {
        let x = at(f, h0);
        if w > 0.0 { x + (at(f, h1) - x) * w } else { x }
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
/// d'entree (1 ms), sa fin sans boucle (2 ms), les lectures coupees d'une
/// note refrappee ([`LayerState::cut`]).
#[inline]
fn sample_layer(
    ls: &mut LayerState,
    lc: &LayCtl,
    c: &Ctx,
    sm: &Sample,
    pm: f64,
    mul: f64,
) -> (f64, f64) {
    let rate = if mul == 1.0 { ls.rate } else { ls.rate * mul };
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
            // (Le plus souvent, la lecture est entree et ne finit pas.)
            let entering = ls.age < rc.fade_in || ls.age < ls.enter;
            if entering || ls.eg < 1.0 {
                let g = ls.read_gain(rc.fade_in);
                if entering {
                    ls.age += 1.0;
                }
                l *= g;
                r *= g;
            }
            ls.pos = smp_adv(lc, p, rate);
        }
    }
    if ls.cuts[0].left > 0.0 || ls.cuts[1].left > 0.0 {
        let (a, b) = cut_reads(ls, lc, rc, sm, pmf, rate);
        l += a;
        r += b;
    }
    (l, r)
}

/// Les lectures coupees d'une note refrappee, qui s'eteignent. (A part : elles
/// durent 5 ms, le chemin d'un sample tenu n'a pas a les porter.)
#[cold]
#[inline(never)]
fn cut_reads(
    ls: &mut LayerState,
    lc: &LayCtl,
    rc: &RateC,
    sm: &Sample,
    pmf: f64,
    rate: f64,
) -> (f64, f64) {
    let (mut l, mut r) = (0.0, 0.0);
    for k in 0..ls.cuts.len() {
        let c = ls.cuts[k];
        if c.left <= 0.0 {
            continue;
        }
        let g = c.gain * ease(c.left);
        let ol = smp_at(sm, lc, ls.sl, 0, c.pos, pmf);
        l += ol * g;
        r += g * if sm.channels > 1 {
            smp_at(sm, lc, ls.sl, 1, c.pos, pmf)
        } else {
            ol
        };
        ls.cuts[k].pos = smp_adv(lc, c.pos, rate);
        ls.cuts[k].left = c.left - rc.restart_step;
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
    pmul: f64,
) -> (f64, f64) {
    let lc = &c.lay[l];
    let frames = lc.frames;
    let rate = if pmul == 1.0 { ls.rate } else { ls.rate * pmul };
    ls.rate += ls.drate;
    ls.next_grain -= 1.0;
    if ls.next_grain <= 0.0 {
        ls.next_grain = lc.period;
        if let Some(gr) = ls.grains.iter_mut().find(|g| !g.on) {
            let (r1, r2) = (rng.next(), rng.next());
            let pos = c.v(r::at(l, r::POS), s);
            let spray = (r1 - 0.5) * lc.spray * 0.5 * frames;
            let pan = 0.5 + (r2 - 0.5) * lc.spray;
            let pos = (pos * frames + spray).clamp(0.0, frames - 2.0);
            let left = (frames - 2.0 - pos) / rate.max(1e-9);
            *gr = Grain {
                on: true,
                pos,
                step: rate as f32,
                age: 0.0,
                len: lc.glen.max(1.0) as f32,
                cut: if left < lc.glen {
                    left as f32
                } else {
                    f32::INFINITY
                },
                gl: (1.0 - pan).max(0.0).sqrt() as f32,
                gr: pan.max(0.0).sqrt() as f32,
            };
        }
    }
    let fade = 1.0 / c.rc.restart_step as f32;
    let (mut a, mut b) = (0.0, 0.0);
    for gr in ls.grains.iter_mut().filter(|g| g.on) {
        let mut w = c.tabs.hann(gr.age as f64 / gr.len as f64);
        if gr.age > gr.cut - fade {
            w *= ease(((gr.cut - gr.age) / fade).max(0.0) as f64);
        }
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
