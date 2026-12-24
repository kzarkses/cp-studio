//! Les sources de modulation et les effets internes de FX Constellation :
//! le numero d'une source (l'espace d'adresses de l'ancienne version, garde
//! tel quel parce que les projets l'ont sur disque), ce qu'elle lit, son
//! neutre, sa couleur, son nom ; et la carte des curseurs de chaque JSFX.
//!
//! Les numeros (`P_EXT:FXC_ROUTES`, les presets) :
//! - 0 : le pad (selon les pastilles X / Y du parametre) ;
//! - 301..316 : les FORMES de la piste (les 16 slots du JSFX « FX
//!   Constellation - Shapes », [`shapes`]) : les modulateurs d'aujourd'hui ;
//! - 1..8 : la banque locale `CP_Mod LFO` de la piste (d'avant les formes :
//!   lue pour la migration, `crate::migrate`) ;
//! - 101..108 : la banque globale `CP_Mod MIDI` de la piste cachee « CP MOD »
//!   (elle arrive par un CC MIDI 14 bits) ;
//! - 201..204 : les enveloppes ENV 1-4 du JSFX Notes (celles du Sound Gen
//!   tant qu'une piste d'avant n'a pas de JSFX Notes) ; d'avant les formes,
//!   lues pour la migration ;
//! - 211..218 : les macros du bridge ;
//! - 221..222 : MOD A / MOD B du sequenceur ;
//! - 231..234 : les sources de note (NOTE, VEL, RAND, OCT) ;
//! - -1 / -2 : les axes X / Y du pad (une pastille).

/// Ce que vise une source.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Band {
    Pad,
    /// La banque locale, slot 1..8.
    Lfo(u8),
    /// La banque globale, slot 1..8.
    Global(u8),
    /// Les enveloppes ENV 1..4 du JSFX Notes (1 = la copie de l'ampli de CP
    /// Source).
    Env(u8),
    Macro(u8),
    /// MOD A (1) / MOD B (2) du sequenceur.
    Seq(u8),
    /// NOTE (1), VEL (2), RAND (3), OCT (4).
    Note(u8),
    /// Une forme de la piste, slot 1..16 du JSFX Shapes.
    Shape(u8),
    PadX,
    PadY,
}

/// Le decodeur unique. L'ordre des tests est le contrat (le plus haut
/// d'abord) ; un numero hors bande ne vise rien.
pub fn band_of(slot: i32) -> Option<Band> {
    let n = |base: i32, max: i32| {
        let k = slot - base;
        (1..=max).contains(&k).then_some(k as u8)
    };
    match slot {
        -1 => Some(Band::PadX),
        -2 => Some(Band::PadY),
        0 => Some(Band::Pad),
        s if s > 300 => n(300, shapes::SLOTS as i32).map(Band::Shape),
        s if s > 230 => n(230, 4).map(Band::Note),
        s if s > 220 => n(220, 2).map(Band::Seq),
        s if s > 210 => n(210, 8).map(Band::Macro),
        s if s > 200 => n(200, 4).map(Band::Env),
        s if s > 100 => n(100, 8).map(Band::Global),
        s if s > 0 => n(0, 8).map(Band::Lfo),
        _ => None,
    }
}

/// Le numero d'une bande.
pub fn slot_of(b: Band) -> i32 {
    match b {
        Band::Pad => 0,
        Band::Lfo(n) => n as i32,
        Band::Global(n) => 100 + n as i32,
        Band::Env(n) => 200 + n as i32,
        Band::Macro(n) => 210 + n as i32,
        Band::Seq(n) => 220 + n as i32,
        Band::Note(n) => 230 + n as i32,
        Band::Shape(n) => 300 + n as i32,
        Band::PadX => -1,
        Band::PadY => -2,
    }
}

/// Le nom court d'une source (la colonne des sources d'une rangee).
pub fn short_label(slot: i32) -> String {
    match band_of(slot) {
        Some(Band::Pad) => "XY".into(),
        Some(Band::Lfo(n)) => format!("L{n}"),
        Some(Band::Global(n)) => format!("G{n}"),
        Some(Band::Env(n)) => format!("E{n}"),
        Some(Band::Macro(n)) => format!("M{n}"),
        Some(Band::Seq(n)) => format!("S{n}"),
        Some(Band::Note(n)) => ["NT", "VL", "RN", "OC"][(n - 1) as usize].into(),
        Some(Band::Shape(n)) => format!("SH{n}"),
        Some(Band::PadX) => "PX".into(),
        Some(Band::PadY) => "PY".into(),
        None => "?".into(),
    }
}

/// Le nom long d'une source.
pub fn long_label(slot: i32) -> String {
    match band_of(slot) {
        Some(Band::Pad) => "Pad".into(),
        Some(Band::Lfo(n)) => format!("LFO {n}"),
        Some(Band::Global(n)) => format!("Global LFO {n}"),
        Some(Band::Env(1)) => "ENV 1 (amp)".into(),
        Some(Band::Env(n)) => format!("ENV {n}"),
        Some(Band::Macro(n)) => format!("Macro {n}"),
        Some(Band::Seq(1)) => "Seq Mod A".into(),
        Some(Band::Seq(_)) => "Seq Mod B".into(),
        Some(Band::Note(n)) => {
            ["Note", "Velocity", "Random per note", "Note in octave"][(n - 1) as usize].into()
        }
        Some(Band::Shape(n)) => format!("Shape {n}"),
        Some(Band::PadX) => "Pad X".into(),
        Some(Band::PadY) => "Pad Y".into(),
        None => format!("source {slot}"),
    }
}

/// Une couleur 8 bits.
pub type Rgb = (u8, u8, u8);

const PALETTE: [Rgb; 8] = [
    (0x8a, 0x94, 0xdd),
    (0xd9, 0x7f, 0xa8),
    (0x7f, 0xc4, 0xd9),
    (0xc9, 0xd9, 0x7f),
    (0xd9, 0xa3, 0x7f),
    (0x8b, 0xd3, 0xa3),
    (0xe0, 0x8b, 0x7a),
    (0xba, 0xa3, 0xd9),
];
const ENV_PALETTE: [Rgb; 4] = [
    (0xe8, 0xbd, 0x9c),
    (0xe9, 0xd3, 0x92),
    (0xe0, 0xaa, 0x8c),
    (0xf2, 0xc9, 0xb4),
];
const SEQ_PALETTE: [Rgb; 2] = [(0x63, 0xce, 0xbd), (0x7a, 0xb1, 0xe0)];
const NOTE_PALETTE: [Rgb; 4] = [
    (0xe8, 0x8e, 0xce),
    (0xf4, 0x80, 0x9d),
    (0xca, 0x98, 0xf4),
    (0xa7, 0x8d, 0xec),
];

fn scale(c: Rgb, k: f32, add: f32) -> Rgb {
    let f = |v: u8| ((v as f32 / 255.0 * k + add).clamp(0.0, 1.0) * 255.0).round() as u8;
    (f(c.0), f(c.1), f(c.2))
}

/// La couleur d'une source : la meme partout (pastille, anneau, fil, teinte
/// de la rangee). `accent` sert aux axes du pad.
pub fn color(slot: i32, accent: Rgb) -> Rgb {
    match band_of(slot) {
        Some(Band::Lfo(n)) => PALETTE[(n - 1) as usize],
        Some(Band::Global(n)) => scale(PALETTE[(n - 1) as usize], 0.68, 0.0),
        Some(Band::Macro(n)) => scale(PALETTE[(n - 1) as usize], 0.82, 0.16),
        Some(Band::Env(n)) => ENV_PALETTE[(n - 1) as usize],
        Some(Band::Seq(n)) => SEQ_PALETTE[(n - 1) as usize],
        Some(Band::Note(n)) => NOTE_PALETTE[(n - 1) as usize],
        // Une forme : la palette des LFO ; les slots 9..16, plus clairs.
        Some(Band::Shape(n)) => {
            let c = PALETTE[((n - 1) % 8) as usize];
            if n <= 8 { c } else { scale(c, 0.8, 0.22) }
        }
        Some(Band::PadX) | Some(Band::Pad) => accent,
        Some(Band::PadY) => scale(accent, 0.8, 0.2),
        None => (153, 153, 153),
    }
}

/// La polarite d'un lien : son neutre (la valeur de la source qui ne bouge
/// rien).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pol {
    /// Unipolaire : seulement au-dessus de la base (neutre 0).
    Uni,
    /// Bipolaire : autour de la base (neutre 0.5).
    Bi,
}

impl Pol {
    pub fn center(self) -> f64 {
        match self {
            Pol::Uni => 0.0,
            Pol::Bi => 0.5,
        }
    }
    pub fn key(self) -> char {
        match self {
            Pol::Uni => 'u',
            Pol::Bi => 'b',
        }
    }
    pub fn from_key(c: char) -> Option<Pol> {
        match c {
            'u' => Some(Pol::Uni),
            'b' => Some(Pol::Bi),
            _ => None,
        }
    }
}

/// Le neutre propre d'une source (`sourceCenter`) : `uni` dit si le slot de
/// banque est unipolaire (son curseur `lfoI_uni`), ou si la forme l'est (son
/// curseur « Polarity » a 0).
pub fn source_center(slot: i32, uni: bool) -> f64 {
    match band_of(slot) {
        Some(Band::Lfo(_)) | Some(Band::Global(_)) | Some(Band::Shape(_)) => {
            if uni {
                0.0
            } else {
                0.5
            }
        }
        Some(Band::Seq(_)) => 0.5,
        Some(Band::Note(3)) => 0.5,
        Some(Band::PadX) | Some(Band::PadY) => 0.5,
        _ => 0.0,
    }
}

// ---------------------------------------------------------------------------
// Les JSFX : noms et cartes de curseurs (indices de parametre, 0 d'abord)
// ---------------------------------------------------------------------------

/// « FX Constellation Bridge » : le pad (le moteur tourne dans son @block)
/// et les 8 macros.
pub mod bridge {
    pub const NAME: &str = "FX Constellation Bridge";
    pub const ADD: &str = "JS:FX Constellation Bridge.jsfx";
    pub const X_POS: usize = 0;
    pub const Y_POS: usize = 1;
    pub const SLEW: usize = 2;
    pub const X_OUT: usize = 3;
    pub const Y_OUT: usize = 4;
    pub const XY_MIX: usize = 5;
    /// La valeur d'une macro (l'entree, aussi destination d'un lien).
    pub const MACRO_IN: usize = 6;
    /// La sortie lissee d'une macro (la source des slots 211..218).
    pub const MACRO_OUT: usize = 14;
    pub const ENG_MODE: usize = 22;
    pub const ENG_MASK: usize = 23;
    pub const WALK_RATE: usize = 24;
    pub const WALK_JIT: usize = 25;
    pub const WALK_JUMP: usize = 26;
    pub const WALK_SYNC: usize = 27;
    pub const FIG_MODE: usize = 28;
    pub const FIG_RATE: usize = 29;
    pub const FIG_SIZE: usize = 30;
    pub const ZONE: usize = 31;
    pub const COUNT: usize = 35;
}

/// `CP_Mod LFO` (sur la piste) et `CP_Mod MIDI` (sur « CP MOD ») : 8 slots.
pub mod bank {
    pub const LFO_NAME: &str = "CP_Mod LFO";
    pub const MIDI_NAME: &str = "CP_Mod MIDI";
    pub const LFO_ADD: &str = "JS:CP_Mod LFO.jsfx";
    pub const MIDI_ADD: &str = "JS:CP_Mod MIDI.jsfx";
    /// Le nom exact de la piste cachee qui porte la banque globale.
    pub const MOD_TRACK: &str = "CP MOD";
    pub fn on(i: usize) -> usize {
        (i - 1) * 5
    }
    pub fn shape(i: usize) -> usize {
        (i - 1) * 5 + 1
    }
    /// `:log`, 0.01..20 Hz : passer par le normalise.
    pub fn rate(i: usize) -> usize {
        (i - 1) * 5 + 2
    }
    pub fn sync(i: usize) -> usize {
        (i - 1) * 5 + 3
    }
    pub fn phase(i: usize) -> usize {
        (i - 1) * 5 + 4
    }
    /// LA sortie qu'un lien lit.
    pub fn out(i: usize) -> usize {
        40 + i - 1
    }
    /// La phase du cycle (affichage).
    pub fn pho(i: usize) -> usize {
        48 + i - 1
    }
    /// `:sqr`, 0..2 s : passer par le normalise.
    pub fn slew(i: usize) -> usize {
        56 + (i - 1) * 4
    }
    pub fn curve(i: usize) -> usize {
        57 + (i - 1) * 4
    }
    pub fn mode(i: usize) -> usize {
        58 + (i - 1) * 4
    }
    pub fn trig(i: usize) -> usize {
        59 + (i - 1) * 4
    }
    pub fn uni(i: usize) -> usize {
        88 + i - 1
    }
    pub fn sh(i: usize) -> usize {
        96 + i - 1
    }
    /// Les pas 4k+1..4k+4, 6 bits chacun.
    pub fn steps(i: usize, k: usize) -> usize {
        104 + (i - 1) * 4 + k
    }
    pub fn len(i: usize) -> usize {
        136 + i - 1
    }
    pub const SHAPED_MARK: usize = 144;
    pub const FAST_CH: usize = 145;
    pub const FAST_MASK: usize = 146;
    pub const EXT_COUNT: usize = 88;
    pub const UNI_COUNT: usize = 96;
    pub const SH_COUNT: usize = 104;
    pub const ST_COUNT: usize = 136;
    /// Avec les graines des 8 slots (148..155, le hasard partage des
    /// copies d'un modulateur).
    pub const COUNT: usize = 155;
    pub const SHAPES: [&str; 8] = [
        "Sine", "Triangle", "Saw Up", "Saw Down", "Square", "Random", "S&H", "Steps",
    ];
    pub const SYNCS: [&str; 11] = [
        "Free", "1/16", "1/8", "1/4", "1/2", "1 bar", "2 bars", "4 bars", "8 bars", "16 bars",
        "32 bars",
    ];
    pub const MODES: [&str; 3] = ["Loop", "One-shot", "Loop resync"];
    /// Le CC MIDI (le MSB) du slot global i ; le LSB est a +32.
    pub fn cc(i: usize) -> u8 {
        (16 + i - 1) as u8
    }
    /// Les 16 pas d'un slot depuis ses 4 curseurs (0..63 chacun).
    pub fn unpack_steps(v: [f64; 4]) -> [u8; 16] {
        let mut out = [0u8; 16];
        for (k, w) in v.iter().enumerate() {
            let w = w.max(0.0).round() as u64;
            for j in 0..4 {
                out[k * 4 + j] = ((w >> (6 * j)) & 63) as u8;
            }
        }
        out
    }
    pub fn pack_steps(s: &[u8; 16]) -> [f64; 4] {
        let mut out = [0.0; 4];
        for (k, o) in out.iter_mut().enumerate() {
            let mut w = 0u64;
            for j in 0..4 {
                w |= ((s[k * 4 + j] & 63) as u64) << (6 * j);
            }
            *o = w as f64;
        }
        out
    }
}

/// « FX Constellation - Shapes » : les 16 formes d'une piste (`cp_shape`,
/// sa carte de curseurs : `cp_shape::jsfx`). Une forme du slot `n` (1..16)
/// est la source `300 + n` ; un lien lit son curseur « Out ».
///
/// Une forme tourne jusqu'a 1 kHz, mais un lien de REAPER lit « Out » une
/// fois par bloc audio : au-dela de 50 a 80 Hz, un effet tiers recoit une
/// valeur par bloc, en marches. La modulation a la frequence audio passera
/// par un chemin interne (CV), dans une etape suivante.
pub mod shapes {
    use cp_shape::jsfx::param;
    pub use cp_shape::jsfx::{ADD, COUNT, Field, NAME, PER_SLOT, field_of};

    /// Les slots.
    pub const SLOTS: usize = cp_shape::jsfx::SLOTS;
    /// Le premier numero de source, moins un.
    pub const BASE: i32 = 300;

    /// Le numero de source du slot `n` (1..16).
    pub fn code(n: usize) -> i32 {
        BASE + n as i32
    }

    /// Le slot (1..16) d'un numero de source.
    pub fn slot(code: i32) -> Option<usize> {
        let n = code - BASE;
        (1..=SLOTS as i32).contains(&n).then_some(n as usize)
    }

    /// Le curseur `f` du slot `n` (1..16).
    pub fn p(n: usize, f: Field) -> usize {
        param(n - 1, f)
    }

    /// LA sortie qu'un lien lit.
    pub fn out(n: usize) -> usize {
        p(n, Field::Out)
    }

    /// Les reglages d'une forme qu'une source peut mener : la vitesse, la
    /// duree, amount, le lissage, le hasard (pas le mode, la synchro, la
    /// polarite, ni les curseurs caches).
    pub const MODULABLE: [Field; 5] = [
        Field::Rate,
        Field::Time,
        Field::Amount,
        Field::Smooth,
        Field::Random,
    ];

    /// Un curseur que les liens peuvent mener.
    pub fn modulable(p: usize) -> bool {
        field_of(p).is_some_and(|(_, f)| MODULABLE.contains(&f))
    }

    /// La valeur normalisee de REAPER d'une valeur brute : les curseurs du
    /// JSFX n'ont pas de forme (lineaires sur leur course).
    pub fn norm(p: usize, raw: f64) -> f64 {
        match field_of(p) {
            Some((_, f)) => {
                let (lo, hi) = f.range();
                ((raw - lo) / (hi - lo)).clamp(0.0, 1.0)
            }
            None => raw,
        }
    }

    /// La valeur brute d'une valeur normalisee ([`norm`]).
    pub fn raw(p: usize, v: f64) -> f64 {
        match field_of(p) {
            Some((_, f)) => {
                let (lo, hi) = f.range();
                lo + v.clamp(0.0, 1.0) * (hi - lo)
            }
            None => v,
        }
    }

    /// La position (0..1) du bouton d'un reglage brut : la vitesse (0,01 Hz
    /// a 1 kHz, sept decades) et la duree en echelle logarithmique (une
    /// vitesse lente, un temps court se reglent finement), le lissage en
    /// racine, le reste lineaire (comme le curseur).
    pub fn knob(f: Field, raw: f64) -> f64 {
        let (lo, hi) = f.range();
        let v = match f {
            Field::Rate | Field::Time => (raw.max(lo) / lo).ln() / (hi / lo).ln(),
            Field::Smooth => (raw.max(0.0) / hi).sqrt(),
            _ => (raw - lo) / (hi - lo),
        };
        v.clamp(0.0, 1.0)
    }

    /// La valeur brute d'une position de bouton ([`knob`]).
    pub fn from_knob(f: Field, v: f64) -> f64 {
        let (lo, hi) = f.range();
        let v = v.clamp(0.0, 1.0);
        match f {
            Field::Rate | Field::Time => lo * (hi / lo).powf(v),
            Field::Smooth => hi * v * v,
            _ => lo + v * (hi - lo),
        }
    }
}

/// « FX Constellation - Mod Mix » : 16 bus de 4 entrees, 8 voies de
/// profondeur. Toujours en tete de chaine.
pub mod mix {
    pub const NAME: &str = "FX Constellation - Mod Mix";
    pub const ADD: &str = "JS:FX Constellation - Mod Mix.jsfx";
    pub const BUSES: usize = 16;
    pub const INPUTS: usize = 4;
    pub const VOICES: usize = 8;
    pub fn out(b: usize) -> usize {
        b - 1
    }
    pub fn input(b: usize, k: usize) -> usize {
        16 + (b - 1) * 4 + k - 1
    }
    pub fn amt(b: usize, k: usize) -> usize {
        80 + (b - 1) * 4 + k - 1
    }
    pub fn ctr(b: usize, k: usize) -> usize {
        144 + (b - 1) * 4 + k - 1
    }
    pub fn dm_tgt(d: usize) -> usize {
        208 + d - 1
    }
    pub fn dm_in(d: usize) -> usize {
        216 + d - 1
    }
    pub fn dm_amt(d: usize) -> usize {
        224 + d - 1
    }
    pub fn dm_ctr(d: usize) -> usize {
        232 + d - 1
    }
    pub const COUNT: usize = 240;
}

/// « FX Constellation - Notes » : les sources de note.
pub mod notes {
    pub const NAME: &str = "FX Constellation - Notes";
    pub const ADD: &str = "JS:FX Constellation - Notes.jsfx";
    pub const LO: usize = 4;
    pub const HI: usize = 5;
    pub const GLIDE: usize = 6;
    pub const KNOTE: usize = 10;
    pub const KGATE: usize = 11;
    pub const KVEL: usize = 12;
    /// Le nombre de curseurs (le bloc ENV 1-4 compris, `COUNT_ENV`).
    pub const COUNT: usize = 45;
    pub const PARK: &str = "CP_FXC_NOTES_PARK";

    /// ENV 1..4 : des enveloppes de note DAHDSR globales, apres le clavier.
    /// L'enveloppe `n` (0..3), champ `k` : `ENV_BASE + ENV_STRIDE * n + k`.
    /// La loi est celle de CP Source (attaque lineaire, chute et relachement
    /// exponentiels de constante t/4, le maintien glisse).
    pub const ENV_BASE: usize = 13;
    pub const ENV_STRIDE: usize = 8;
    pub const E_DELAY: usize = 0;
    pub const E_ATTACK: usize = 1;
    pub const E_HOLD: usize = 2;
    pub const E_DECAY: usize = 3;
    pub const E_SUSTAIN: usize = 4;
    pub const E_RELEASE: usize = 5;
    /// La division (0..7, les noms de `cp_source::AMP_SYNC_NAMES`) : une
    /// etape calee vaut `max(1, round(16 v)) x division`, v le temps normalise.
    pub const E_SYNC: usize = 6;
    /// La sortie (curseur cache) : la source 201..204.
    pub const E_OUT: usize = 7;
    /// Les bornes brutes (unites du JSFX) de chaque champ.
    pub const ENV_RANGE: [(f64, f64); 8] = [
        (0.0, 2.0),
        (0.001, 5.0),
        (0.0, 2.0),
        (0.001, 5.0),
        (0.0, 1.0),
        (0.001, 5.0),
        (0.0, 7.0),
        (0.0, 1.0),
    ];
    /// Les sorties des quatre enveloppes.
    pub const ENV_OUT: [usize; 4] = [20, 28, 36, 44];
    /// Le nombre de curseurs avec le bloc ENV 1-4.
    pub const COUNT_ENV: usize = 45;
    pub fn env_p(n: usize, k: usize) -> usize {
        ENV_BASE + ENV_STRIDE * n + k
    }

    /// L'enveloppe (0..3) et le champ ([`E_DELAY`]..[`E_OUT`]) d'un curseur
    /// du bloc ENV.
    pub fn env_of(p: usize) -> Option<(usize, usize)> {
        let r = p.checked_sub(ENV_BASE)?;
        (r < 4 * ENV_STRIDE).then_some((r / ENV_STRIDE, r % ENV_STRIDE))
    }

    /// Un reglage d'enveloppe (pas sa sortie) : une destination possible.
    pub fn is_env_setting(p: usize) -> bool {
        env_of(p).is_some_and(|(_, k)| k != E_OUT)
    }

    /// Ce que la piste garde quand le JSFX Notes est retire (`PARK`, des
    /// valeurs brutes separees par des virgules) : les reglages des sources
    /// de note (4..9), puis ceux des quatre enveloppes. La place `k` de la
    /// liste vise le curseur `parked(k)` ; une liste d'avant (6 valeurs) se
    /// relit telle quelle.
    pub fn parked(k: usize) -> Option<usize> {
        const NOTE_SET: usize = 6;
        if k < NOTE_SET {
            return Some(LO + k);
        }
        let k = k - NOTE_SET;
        (k < 4 * E_OUT).then(|| env_p(k / E_OUT, k % E_OUT))
    }

    /// La longueur de la liste de `PARK`.
    pub const PARK_LEN: usize = 6 + 4 * E_OUT;

    /// Les valeurs brutes que `PARK` garde quand il n'y a encore rien : les
    /// defauts des sources de note (bas, haut, quatre glisses).
    pub const NOTE_SET_DEFAULTS: [f64; 6] = [24.0, 96.0, 0.0, 0.0, 0.0, 0.0];

    /// La valeur normalisee de REAPER d'un reglage d'enveloppe : lineaire sur
    /// ses bornes (le curseur n'a pas de forme). Celle d'un lien.
    pub fn env_norm(p: usize, raw: f64) -> f64 {
        match env_of(p) {
            Some((_, k)) => {
                let (lo, hi) = ENV_RANGE[k];
                ((raw - lo) / (hi - lo)).clamp(0.0, 1.0)
            }
            None => raw,
        }
    }

    /// La valeur brute d'une valeur normalisee de REAPER ([`env_norm`]).
    pub fn env_from_norm(p: usize, v: f64) -> f64 {
        match env_of(p) {
            Some((_, k)) => {
                let (lo, hi) = ENV_RANGE[k];
                lo + v.clamp(0.0, 1.0) * (hi - lo)
            }
            None => v,
        }
    }

    /// La position du bouton d'un reglage d'enveloppe (0..1) : la loi de CP
    /// Source, pour qu'un temps court se regle (l'attaque, la chute et le
    /// relachement : l'inverse de `0,001 + 5 v^3` ; le retard et le maintien :
    /// l'inverse de `2 v^2`). Le palier, la synchro et la sortie : lineaires.
    pub fn env_knob(p: usize, raw: f64) -> f64 {
        match env_of(p) {
            Some((_, E_ATTACK | E_DECAY | E_RELEASE)) => crate::convert::time_v(raw),
            Some((_, E_DELAY | E_HOLD)) => crate::convert::dh_v(raw),
            _ => env_norm(p, raw),
        }
    }

    /// La valeur brute d'une position de bouton ([`env_knob`]), bornee a la
    /// course du curseur.
    pub fn env_from_knob(p: usize, v: f64) -> f64 {
        let v = v.clamp(0.0, 1.0);
        match env_of(p) {
            Some((_, k @ (E_ATTACK | E_DECAY | E_RELEASE))) => {
                cp_source::time_s(v).clamp(ENV_RANGE[k].0, ENV_RANGE[k].1)
            }
            Some((_, k @ (E_DELAY | E_HOLD))) => {
                cp_source::dh_s(v).clamp(ENV_RANGE[k].0, ENV_RANGE[k].1)
            }
            _ => env_from_norm(p, v),
        }
    }
}

/// « FX Constellation - Keys » : le clavier de la fenetre en vrai MIDI, en
/// tete de la chaine (avant le sequenceur). Une note a l'arete montante de
/// GATE, sa fin a l'arete descendante ; une autre NOTE sous un GATE tenu est
/// la fin de l'ancienne puis la nouvelle.
pub mod kbd {
    pub const NAME: &str = "FX Constellation - Keys";
    pub const ADD: &str = "JS:FX Constellation - Keys.jsfx";
    /// 0..127 (brut).
    pub const NOTE: usize = 0;
    /// 0 / 1 : le geste.
    pub const GATE: usize = 1;
    /// 1..127 (brut).
    pub const VEL: usize = 2;
    /// Le canal MIDI, 1..16 (brut).
    pub const CHAN: usize = 3;
    pub const COUNT: usize = 4;
    pub const PARK: &str = "CP_FXC_KEYS_PARK";
}

/// « FX Constellation - Sequencer ».
pub mod seq {
    pub const NAME: &str = "FX Constellation - Sequencer";
    pub const ADD: &str = "JS:FX Constellation - Sequencer.jsfx";
    /// MOD A, MOD B : les sorties lues par les liens.
    pub const MOD_OUT: [usize; 2] = [16, 17];
    pub const PARK: &str = "CP_FXC_SEQ_PARK";
    /// Le pattern courant (0..15), le masque des patterns definis, la
    /// demande de pattern (`nonce·4096 + op·256 + arg`).
    pub const PAT: usize = 219;
    pub const MASK: usize = 220;
    pub const REQ: usize = 222;
    /// La place dans la suite d'accords (seiziemes ; -1 : rien ne la suit).
    pub const CHORD_AT: usize = 249;
    /// LES ACCORDS JOUES : les marques de la piste (`PLAYER_*`).
    pub const PLAYER: usize = 250;
    /// Allumes.
    pub const PLAYER_ON: u32 = 1;
    /// Leur grille est celle de toutes les pistes qui la suivent.
    pub const PLAYER_GLOBAL: u32 = 2;
    /// La piste suit la grille globale.
    pub const PLAYER_FOLLOW: u32 = 4;
    /// La colonne des pads (`chords::Col`), sur deux bits.
    pub const PLAYER_COL: u32 = 3;
    /// La case de gmem que ce sequenceur tient ([`super::seq::zone`]) : il la
    /// choisit et la montre.
    pub const ZONE: usize = 225;
    /// LE RYTHME EN COUPS (`chords::Rhythm`) n'a pas de curseur : il passe par
    /// gmem. Une demande s'ecrit dans sa case ([`ask`] : son jeton, puis ses
    /// mots), puis son jeton dans ce curseur ; le sequenceur la prend, et
    /// montre le rythme de son pattern courant ([`shown`] : la version,
    /// impaire tant qu'il ecrit ; le dernier jeton pris ; les mots). Un geste
    /// en cours ecrit son jeton dans sa case ([`Z_RHYTHM`]), pas le curseur :
    /// un seul pas d'annulation, au lacher.
    pub const RHYTHM: usize = 226;
    /// Le plus grand jeton.
    pub const TOKENS: u32 = 16_777_215;
    const HITS: usize = 4_456_448;
    pub const fn ask(token: u32) -> usize {
        HITS + (token as usize & 63) * (crate::chords::Rhythm::WORDS + 1)
    }
    pub const fn shown(n: usize) -> usize {
        HITS + 16_384 + n * (crate::chords::Rhythm::WORDS + 2)
    }
    /// L'espace de gmem du sequenceur, et la case d'un numero (`zp` du JSFX).
    pub const GMEM: &std::ffi::CStr = c"CP_FXC_FAST";
    pub const fn zone(n: usize) -> usize {
        4_194_304 + n * 256
    }
    /// Dans sa case : la piste a suivre (0 : la derniere globale qui parle ;
    /// -1 : aucune), la file des pads (son compte ; huit accords et leur
    /// force), ce que l'accord tenu fait sonner (version, compte, notes), et
    /// l'histoire des appuis (son compte ; accord, place, qui, force).
    /// Un pad negatif, -1 - i, montre l'accord i de la suite comme elle le
    /// joue ; l'histoire le dit [`BY_CELL`].
    pub const Z_FOLLOW: usize = 5;
    pub const Z_HELD: usize = 4;
    pub const Z_PADS: usize = 160;
    pub const Z_NOTES: usize = 200;
    pub const Z_HITS: usize = 220;
    pub const Z_RHYTHM: usize = 140;
    /// Qui a joue, dans l'histoire : un pad de la fenetre, un accord de la
    /// ligne qu'on ecoute ; sinon la touche MIDI.
    pub const BY_PAD: f64 = -1.0;
    pub const BY_CELL: f64 = -3.0;
    /// La demande « tout effacer » : seize patterns a leurs defauts, un seul
    /// defini, le premier (`pt_resetall` du JSFX).
    pub const OP_RESET: u32 = 6;
    /// Les curseurs internes (la revision, les tetes, l'etat, les sorties, la
    /// derniere note, la demande de des, le canal rapide, le pattern courant,
    /// son masque, le suivant, la demande, le canal et le jeton du
    /// rythme, la tete des accords) : ni ranges quand le sequenceur part, ni
    /// remis par Init.
    pub const INTERNAL: [usize; 16] = [
        12, 13, 14, 15, 16, 17, 18, 19, 218, 219, 220, 221, 222, 225, RHYTHM, CHORD_AT,
    ];
}

/// « FX Constellation - Sound Generator ».
pub mod sg {
    pub const NAME: &str = "FX Constellation - Sound Generator";
    pub const ADD: &str = "JS:FX Constellation - Sound Generator.jsfx";
    /// Les sorties des enveloppes 1..4 (une table, pas un calcul).
    pub const ENV_OUT: [usize; 4] = [31, 63, 68, 73];
    pub const EXTRA_COUNT: usize = 74;
    /// « Continuous Pitch » : le bourdon suit la note accrochee au clavier.
    pub const CONT_NOTE: usize = 58;
}

/// Les cles de piste (`P_EXT`) et de projet de l'ancienne version, reprises.
pub mod keys {
    /// Le modele des liens internes (`ModGraph`).
    pub const ROUTES: &str = "FXC_ROUTES";
    /// Le canal rapide de la piste : « ch|GUID ».
    pub const FAST_CH: &str = "FXC_FASTCH";
    /// Les effets que ROLL laisse, leur de eteint (GUID separes par des espaces, tries).
    pub const DETACHED: &str = "CP_FXC_detached";
    /// Les effets colles en fin de chaine (GUID separes par des espaces) :
    /// un ajout se pose avant eux, et ils y reviennent si on les pousse.
    pub const LAST: &str = "CP_FXC_last";
    /// Les effets punaises la ou ils sont (GUID separes par des espaces) :
    /// ROLL melange la chaine autour d'eux.
    pub const PIN: &str = "CP_FXC_pin";
    /// L'etat CP Studio de la piste (le nouveau format).
    pub const STATE: &str = "CPS_FXC";
    /// Section de projet (ExtState de projet) de l'ancienne version.
    pub const PROJ: &str = "CP_FXConstellation";
}

/// Le genre d'un effet de la chaine pour FX Constellation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FxKind {
    Bridge,
    /// `CP_Mod LFO` (ou `CP_Mod MIDI` sur la piste CP MOD) : la banque
    /// d'avant les formes.
    Bank,
    /// « FX Constellation - Shapes » : les formes de la piste, un effet du
    /// systeme (jamais liste, jamais tire) dont les reglages se menent. Init
    /// le retire avec les formes ([`crate::init`]).
    Shapes,
    Mix,
    Notes,
    /// « FX Constellation - Keys », le clavier de la fenetre en MIDI : un
    /// effet du systeme comme Notes (jamais liste, jamais tire, garde par
    /// Init, son canal remis), sans reglage mene ni sortie.
    Keys,
    Seq,
    SoundGen,
    /// « CP Source », l'instrument de la WorkStation (plugin CLAP) : un effet
    /// du systeme, comme le Sound Gen. Jamais liste (ni EFFECTS, ni la
    /// chaine du navigateur, ni la Session), jamais tire, contourne ni
    /// deplace par ROLL, gardee par Init (a ses defauts) et les presets v1 ;
    /// ses reglages se menent (le plan, l'adoption), sauf ses boites aux
    /// lettres.
    Source,
    /// Un effet protege (jamais liste ni deplace) : RS5K, et tout autre effet
    /// du systeme (`cp_fxlist::is_internal` : le kit CP Sampler, le synthe de
    /// Guitar Tab).
    Protected,
    /// Un effet de l'utilisateur.
    User,
}

impl FxKind {
    /// Un effet de la WorkStation : la piste qui en porte un en a une
    /// ([`crate::links::Chain::has_ours`]). Ni ceux de l'utilisateur, ni les
    /// proteges (le kit CP Sampler, RS5K, le synthe de Guitar Tab : d'autres
    /// outils les posent).
    pub fn ours(self) -> bool {
        match self {
            FxKind::Bridge
            | FxKind::Bank
            | FxKind::Shapes
            | FxKind::Mix
            | FxKind::Notes
            | FxKind::Keys
            | FxKind::Seq
            | FxKind::SoundGen
            | FxKind::Source => true,
            FxKind::Protected | FxKind::User => false,
        }
    }
}

/// Le genre d'un effet d'apres son nom (`TrackFX_GetFXName`).
pub fn fx_kind(name: &str) -> FxKind {
    let l = name.to_lowercase();
    if l.contains("fx constellation bridge") {
        FxKind::Bridge
    } else if l.contains("fx constellation - shapes") {
        FxKind::Shapes
    } else if l.contains("cp_mod") {
        FxKind::Bank
    } else if l.contains("fx constellation - mod mix") {
        FxKind::Mix
    } else if l.contains("fx constellation - notes") {
        FxKind::Notes
    } else if l.contains("fx constellation - keys") {
        FxKind::Keys
    } else if l.contains("fx constellation - sequencer") {
        FxKind::Seq
    } else if l.contains("sound generator") {
        FxKind::SoundGen
    } else if is_source(name) {
        // Avant les effets proteges : `is_internal` la compte parmi eux, mais
        // ses reglages se menent.
        FxKind::Source
    } else if l.contains("reasamplomatic") || cp_fxlist::is_internal(name) {
        FxKind::Protected
    } else {
        FxKind::User
    }
}

/// « CP Source », la Source de la WorkStation en plugin CLAP : un instrument
/// du systeme ([`FxKind::Source`]), que seul l'onglet Source montre. Lu
/// comme `cp_fxlist::is_internal` le lit (sans casse, `_` valant une
/// espace ; le nom montre ou l'identifiant CLAP).
pub fn is_source(name: &str) -> bool {
    let l = name.to_lowercase().replace('_', " ");
    l.contains("cp source") || l.contains("studio.cp.source")
}

/// Un reglage de CP Source qu'une source peut mener (le plan, l'adoption) :
/// tous ceux du son, sauf les boites aux lettres de ses sons (une valeur
/// menee ferait charger un autre son ; l'onglet Source ne les montre pas) ;
/// jamais ceux de la modulation interne (la table, les profondeurs : le
/// module les ecrit), ni l'allumage de la couche A, ni le chemin de la FM.
pub fn source_modulable(p: usize) -> bool {
    p < cp_source::N_PARAMS
        && cp_source::mailbox::layer_of(p).is_none()
        && !cp_source::modu::owns(p)
        && p != cp_source::p::A_ON
        && cp_source::fm_of(p).is_none()
}

/// Le nom court d'un effet : sans « VST3: », sans parentheses, 25 signes.
pub fn short_fx_name(full: &str) -> String {
    let s = match full.split_once(": ") {
        Some((pre, rest)) if pre.len() <= 6 && !pre.contains(' ') => rest,
        _ => full,
    };
    let mut out = String::new();
    let mut depth = 0;
    for c in s.chars() {
        match c {
            '(' => depth += 1,
            ')' if depth > 0 => depth -= 1,
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    let t = out.trim().to_string();
    if t.chars().count() > 25 {
        let mut c: String = t.chars().take(22).collect();
        c.push_str("...");
        c
    } else if t.is_empty() {
        full.to_string()
    } else {
        t
    }
}
