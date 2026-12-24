//! LES TROIS CARACTERES DE ROLL (2026-12-24, la maquette `RollKinds`) :
//!
//! - MUSICAL : tout reste juste. Une hauteur tombe sur la gamme du
//!   sequenceur, un temps sur une division droite ou pointee, la Source
//!   garde un timbre sage, les effets sont ceux qui ne sortent pas de la
//!   gamme (mesure : [`crate::rollfx`]) ;
//! - SOUND DESIGN : le timbre va loin, les notes et le rythme ne bougent pas
//!   (le sequenceur est hors de sa portee ; allume, ses pas restent dans la
//!   gamme), les formes montent a 30 Hz ;
//! - APOCALYPSE : tout, l'ordre de la chaine compris, les formes jusqu'a
//!   1 kHz.
//!
//! Chacun garde SES reglages ([`RollSets`]) : la portee, l'intensite, les
//! axes, le nombre, le mode, les effets neufs. Un verrou, « Roll this » et
//! une portee choisie a la main passent toujours avant lui ; les trois
//! familles de surete ([`crate::rollsafe`]) et l'oreille
//! ([`crate::rollear`]) valent pour les trois.

use std::ops::{Deref, DerefMut};

use crate::slots::shapes::{Field, knob};

use crate::roll::{Axis, MODS_FIRST, Settings};
use crate::rollall::{Area, Mode, Sub};
use crate::rollsafe::{self, Safe};

/// Un caractere.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum RollKind {
    #[default]
    Musical,
    Design,
    Apocalypse,
}

pub const KINDS: [RollKind; 3] = [RollKind::Musical, RollKind::Design, RollKind::Apocalypse];

/// Ce que [`RollKind::Design`] et [`RollKind::Apocalypse`] laissent aux
/// formes, en Hz.
pub const DESIGN_HZ: f64 = 30.0;
pub const APOCALYPSE_HZ: f64 = 1000.0;

impl RollKind {
    pub fn index(self) -> usize {
        self as usize
    }

    /// Son bit dans un masque de caracteres (les marques d'un effet).
    pub const fn bit(self) -> u8 {
        1 << self as u8
    }

    pub fn label(self) -> &'static str {
        match self {
            RollKind::Musical => "Musical",
            RollKind::Design => "Sound design",
            RollKind::Apocalypse => "Apocalypse",
        }
    }

    pub fn tip(self) -> &'static str {
        match self {
            RollKind::Musical => "Everything stays in key and in time",
            RollKind::Design => "The sound goes far, the notes and the rhythm stay",
            RollKind::Apocalypse => "Anything can move, the notes too",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            RollKind::Musical => "mus",
            RollKind::Design => "des",
            RollKind::Apocalypse => "apo",
        }
    }

    pub fn from_key(k: &str) -> Option<RollKind> {
        KINDS.into_iter().find(|x| x.key() == k)
    }

    /// Les hauteurs de cette zone tombent sur la gamme : partout en Musical,
    /// dans le sequenceur en Sound design.
    pub fn in_key(self, a: Area) -> bool {
        match self {
            RollKind::Musical => true,
            RollKind::Design => a == Area::Seq,
            RollKind::Apocalypse => false,
        }
    }

    /// Ce que le caractere fait d'une zone, en deux mots (les reglages) ;
    /// `scale` : le nom de la gamme. Vide : rien a en dire.
    pub fn word(self, a: Area, scale: &str) -> String {
        let w = match (self, a) {
            (RollKind::Musical, Area::Fx) => "in key",
            (RollKind::Musical, Area::Src) => "in tune",
            (RollKind::Musical, Area::Seq) => scale,
            (RollKind::Musical, Area::Shp) => "in time",
            (RollKind::Design, Area::Fx) => "timbre",
            (RollKind::Design, Area::Src) => "far",
            (RollKind::Design, Area::Seq) => "in key",
            (RollKind::Design, Area::Shp) => "up to 30 Hz",
            (RollKind::Apocalypse, Area::Fx | Area::Src | Area::Seq) => "anything",
            (RollKind::Apocalypse, Area::Shp) => "up to 1 kHz",
            _ => "",
        };
        w.to_string()
    }

    /// La vitesse la plus rapide qu'il laisse a une forme (Hz) ; Musical :
    /// aucune, les divisions la bornent.
    pub fn top_hz(self) -> f64 {
        match self {
            RollKind::Design => DESIGN_HZ,
            _ => APOCALYPSE_HZ,
        }
    }

    /// Un reglage de CP Source : la portee sure ([`rollsafe::src`]),
    /// resserree par le caractere (la maquette, `SPAN`).
    pub fn src(self, i: usize, step: Option<f64>) -> Safe {
        let s = rollsafe::src(i, step);
        self.src_span(i).map_or(s, |(lo, hi)| s.within(lo, hi))
    }

    /// Jusqu'ou il pousse un reglage de CP Source (0..1) ; aucune : la
    /// surete seule.
    fn src_span(self, i: usize) -> Option<(f64, f64)> {
        use cp_source::{g, gen_of, p, x, x_of};
        let m = self == RollKind::Musical;
        let of = |mus: (f64, f64), des: (f64, f64)| match self {
            RollKind::Musical => Some(mus),
            RollKind::Design => Some(des),
            RollKind::Apocalypse => None,
        };
        if let Some((_, gi)) = gen_of(i) {
            return match gi {
                // Le desaccord total est de 50 centiemes : 16, 30, tout.
                g::DETUNE => of((0.0, 0.32), (0.0, 0.6)),
                _ => None,
            };
        }
        if let Some((_, k)) = x_of(i) {
            return match k {
                x::FM => of((0.0, 0.55), (0.25, 1.0)),
                x::NOISE => of((0.0, 0.1), (0.0, 0.45)),
                // L'accord fin : 8 centiemes au plus.
                x::FINE if m => Some((0.46, 0.54)),
                _ => None,
            };
        }
        match i {
            p::CUTOFF if m => Some((0.0, 0.85)),
            p::RESO if m => Some((0.0, 0.65)),
            p::ENV if m => Some((0.1, 0.8)),
            p::DECAY if m => Some((0.3, 0.8)),
            _ => None,
        }
    }

    /// La coupure de CP Source pour ce type de filtre.
    pub fn cutoff(self, filter: usize) -> Safe {
        let s = rollsafe::cutoff(filter);
        let i = cp_source::p::CUTOFF;
        self.src_span(i).map_or(s, |(lo, hi)| s.within(lo, hi))
    }

    /// Un parametre d'un effet tiers, par son nom : Musical ne touche pas a
    /// une hauteur (personne ne sait ou elle tomberait).
    pub fn named(self, name: &str) -> Safe {
        match self == RollKind::Musical && tonal(name) {
            true => Safe::Never(0.0, 1.0),
            false => rollsafe::named(name),
        }
    }

    /// La vitesse libre d'une forme (la position du bouton).
    pub fn rate(self) -> Safe {
        match self {
            RollKind::Musical => Safe::Range(0.0, knob(Field::Rate, 16.0)),
            _ => Safe::Range(0.0, knob(Field::Rate, self.top_hz())),
        }
    }
}

/// Le nom d'un parametre dit-il une hauteur ? (« Pitch », « Semitones »,
/// « Fine Tune », « Freq Shift », « Transpose »...)
pub fn tonal(name: &str) -> bool {
    const WORDS: [&str; 13] = [
        "pitch",
        "pitches",
        "pitchshift",
        "semi",
        "semis",
        "semitone",
        "semitones",
        "tune",
        "tuning",
        "detune",
        "shift",
        "transpose",
        "transposition",
    ];
    let low = name.to_lowercase();
    low.split(|c: char| !c.is_alphabetic())
        .any(|w| WORDS.contains(&w))
}

impl Settings {
    /// Les reglages d'origine d'un caractere (la maquette, `CFG` ; les effets
    /// neufs, eteints).
    pub fn of(kind: RollKind) -> Settings {
        let base = Settings {
            kind,
            armed: [false; 8],
            mod_prob: MODS_FIRST,
            count: 0,
            fx_on: false,
            areas: 0,
            subs: Sub::Gen.bit()
                | Sub::Filter.bit()
                | Sub::Amp.bit()
                | Sub::Lanes.bit()
                | Sub::Steps.bit()
                | Sub::Points.bit()
                | Sub::Rate.bit(),
            ..Settings::default()
        };
        let mut s = base;
        let (areas, axes): (&[Area], &[Axis]) = match kind {
            RollKind::Musical => {
                (s.intensity, s.mode) = (0.6, Mode::Variation);
                // Une forme colore, elle ne defait pas : a mi-course au plus.
                s.range_max = 0.5;
                (
                    &[Area::Src, Area::Seq, Area::Shp, Area::Pad],
                    &[Axis::Bases, Axis::Ranges, Axis::Mods],
                )
            }
            RollKind::Design => {
                (s.intensity, s.mode) = (0.8, Mode::Fresh);
                s.subs |= Sub::Set.bit();
                (
                    &[Area::Src, Area::Shp, Area::Mac, Area::Pad],
                    &[
                        Axis::Params,
                        Axis::Bases,
                        Axis::Ranges,
                        Axis::Xy,
                        Axis::Mods,
                    ],
                )
            }
            RollKind::Apocalypse => {
                (s.intensity, s.mode) = (1.0, Mode::Fresh);
                s.subs |= Sub::Set.bit();
                (
                    &[Area::Src, Area::Seq, Area::Shp, Area::Mac, Area::Pad],
                    &crate::roll::AXES,
                )
            }
        };
        areas.iter().for_each(|a| s.set_area(*a, true));
        axes.iter().for_each(|a| s.arm(*a, true));
        s
    }

    /// Ce que les trois caracteres partagent (des habitudes, pas un
    /// caractere) : « Lock what I touched », XY exclusif, ce que MO tire
    /// d'une forme neuve, les boutons des lots.
    fn share_from(&mut self, o: &Settings) {
        self.lock_touched = o.lock_touched;
        self.exclusive_xy = o.exclusive_xy;
        self.lfo_slots = o.lfo_slots;
        self.lfo_shape = o.lfo_shape;
        self.lfo_rate = o.lfo_rate;
        self.lfo_sync = o.lfo_sync;
        self.lfo_phase = o.lfo_phase;
        self.batch_knobs = o.batch_knobs;
    }

    /// Ce caractere n'est plus tel qu'a l'origine (« Reset Musical » se
    /// montre).
    pub fn edited(&self) -> bool {
        let mut d = Settings::of(self.kind);
        d.share_from(self);
        d != *self
    }
}

/// LES REGLAGES DE ROLL : ceux des trois caracteres et le present. Il se lit
/// et s'ecrit comme ceux du caractere present ([`Deref`]).
#[derive(Clone, Debug, PartialEq)]
pub struct RollSets {
    cur: RollKind,
    sets: [Settings; 3],
}

impl Default for RollSets {
    fn default() -> RollSets {
        RollSets {
            cur: RollKind::Musical,
            sets: KINDS.map(Settings::of),
        }
    }
}

impl Deref for RollSets {
    type Target = Settings;
    fn deref(&self) -> &Settings {
        &self.sets[self.cur.index()]
    }
}

impl DerefMut for RollSets {
    fn deref_mut(&mut self) -> &mut Settings {
        &mut self.sets[self.cur.index()]
    }
}

impl From<Settings> for RollSets {
    /// Ces reglages, pour leur caractere, qui devient le present ; les deux
    /// autres d'origine.
    fn from(s: Settings) -> RollSets {
        let mut r = RollSets {
            cur: s.kind,
            ..RollSets::default()
        };
        *r = s;
        r.shared()
    }
}

impl RollSets {
    /// Les reglages lus un par un (dans l'ordre de [`KINDS`]).
    pub fn new(cur: RollKind, mut sets: [Settings; 3]) -> RollSets {
        for (s, k) in sets.iter_mut().zip(KINDS) {
            s.kind = k;
        }
        RollSets { cur, sets }.shared()
    }

    /// Ce que le present partage, donne aux deux autres.
    fn shared(mut self) -> RollSets {
        let c = self.sets[self.cur.index()].clone();
        self.sets.iter_mut().for_each(|s| s.share_from(&c));
        self
    }

    pub fn kind(&self) -> RollKind {
        self.cur
    }

    pub fn set(&self, k: RollKind) -> &Settings {
        &self.sets[k.index()]
    }

    /// Choisir un caractere. Vrai : ce n'etait pas lui.
    pub fn choose(&mut self, k: RollKind) -> bool {
        let was = std::mem::replace(&mut self.cur, k);
        let c = self.sets[was.index()].clone();
        self.sets[k.index()].share_from(&c);
        was != k
    }

    /// L'intensite d'un caractere, present ou non (au centieme).
    pub fn set_intensity(&mut self, k: RollKind, v: f64) {
        self.sets[k.index()].intensity = (v.clamp(0.0, 1.0) * 100.0).round() / 100.0;
    }

    /// Les trois comme au premier jour, Musical present (Init) ; ce qu'ils
    /// partagent reste.
    pub fn fresh(&self) -> RollSets {
        let mut r = self.clone();
        KINDS.into_iter().for_each(|k| r.reset(k));
        r.choose(RollKind::Musical);
        r
    }

    /// Un caractere comme au premier jour (ce que les trois partagent reste).
    pub fn reset(&mut self, k: RollKind) {
        let mut d = Settings::of(k);
        d.share_from(&self.sets[k.index()]);
        self.sets[k.index()] = d;
    }
}

#[cfg(test)]
#[path = "rollkind_tests.rs"]
mod tests;
