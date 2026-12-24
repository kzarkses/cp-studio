//! ROLL, le randomiseur : huit axes, chacun armé ou non, joués dans un ordre
//! fixe (P → B et la portee → MO → XY → N → R, puis le contournement et
//! l'ordre de la chaine). Ces fonctions changent le modele ; le module ecrit
//! ensuite les bases, les contournements et l'ordre dans REAPER. Les valeurs
//! d'abord : un bouton que MO ou XY se mettent a mener part de sa valeur
//! tiree.
//!
//! Ici, les axes sur les parametres d'effets suivis (leur loi d'avant). Les
//! axes de modulation sur chaque bouton de la portee (CP Source, le
//! sequenceur, les formes, les macros) : `crate::rollmod`.
//!
//! Aucun axe ne touche un effet DETACHED (le module ne passe que les
//! parametres et les effets du pool ROLL, [`pool_fx`]), ni un effet du
//! systeme (CP Source, le Sound Gen, le sequenceur...).

use crate::links::Chain;
use crate::model::{Track, split_pkey};
use crate::slots::FxKind;

/// Un effet du pool ROLL, ce qu'Init retire aussi : un effet de
/// l'utilisateur, hors de DETACHED. Un effet du systeme n'en est jamais
/// (CP Source, le Sound Gen, le sequenceur, le kit...) : ROLL ne tire pas
/// ses reglages, ne le contourne pas (BY), ne le deplace pas (OR) ; Init ne
/// retire que ceux qui ne servent plus (les formes, le JSFX Notes, le Mod
/// Mix, la banque d'avant : [`crate::init`]).
pub fn in_pool(kind: FxKind, guid: &str, detached: &[String]) -> bool {
    kind == FxKind::User && !detached.iter().any(|d| d == guid)
}

/// Les effets du pool ROLL, dans l'ordre de la chaine ([`in_pool`]).
pub fn pool_fx(chain: &Chain, detached: &[String]) -> Vec<String> {
    chain
        .fx
        .iter()
        .enumerate()
        .filter(|(i, f)| in_pool(chain.kind(*i), &f.guid, detached))
        .map(|(_, f)| f.guid.clone())
        .collect()
}

/// Un tirage pseudo-aleatoire (xorshift64*), reproductible pour les tests.
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed.max(1).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    /// 0..1.
    pub fn f(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
    /// lo..=hi.
    pub fn int(&mut self, lo: i64, hi: i64) -> i64 {
        if hi <= lo {
            return lo;
        }
        lo + (self.next_u64() % (hi - lo + 1) as u64) as i64
    }
    pub fn chance(&mut self, p: f64) -> bool {
        self.f() < p
    }
    pub fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            let j = self.int(0, i as i64) as usize;
            v.swap(i, j);
        }
    }
}

/// Les axes de ROLL.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Params,
    Bases,
    Ranges,
    Xy,
    Invert,
    Bypass,
    Order,
    Mods,
}

/// L'ordre des pastilles a l'ecran.
pub const AXES: [Axis; 8] = [
    Axis::Params,
    Axis::Bases,
    Axis::Ranges,
    Axis::Xy,
    Axis::Invert,
    Axis::Bypass,
    Axis::Order,
    Axis::Mods,
];

impl Axis {
    pub fn chip(self) -> &'static str {
        match self {
            Axis::Params => "P",
            Axis::Bases => "B",
            Axis::Ranges => "R",
            Axis::Xy => "XY",
            Axis::Invert => "N",
            Axis::Bypass => "BY",
            Axis::Order => "OR",
            Axis::Mods => "MO",
        }
    }
    pub fn tip(self) -> &'static str {
        match self {
            Axis::Params => "Params: track a random set of params",
            Axis::Bases => "Bases: new base values",
            Axis::Ranges => "Ranges: new ranges and link depths",
            Axis::Xy => "X / Y: new pad axes, and which knobs follow the pad",
            Axis::Invert => "Invert: flip at random",
            Axis::Bypass => "Bypass: bypass FX at random",
            Axis::Order => "Order: shuffle the chain",
            Axis::Mods => "Modulators: link knobs to the track's shapes",
        }
    }
    /// Son nom, dans l'en-tete de sa carte.
    pub fn name(self) -> &'static str {
        match self {
            Axis::Params => "Params",
            Axis::Bases => "Bases",
            Axis::Ranges => "Ranges",
            Axis::Xy => "X / Y",
            Axis::Invert => "Invert",
            Axis::Bypass => "Bypass",
            Axis::Order => "Order",
            Axis::Mods => "Modulators",
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            Axis::Params => "params",
            Axis::Bases => "bases",
            Axis::Ranges => "ranges",
            Axis::Xy => "xy",
            Axis::Invert => "invert",
            Axis::Bypass => "bypass",
            Axis::Order => "order",
            Axis::Mods => "mods",
        }
    }
    pub fn from_key(k: &str) -> Option<Axis> {
        AXES.iter().copied().find(|a| a.key() == k)
    }
}

/// Les reglages de ROLL (des preferences, pour toute la machine).
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// Le caractere dont ce sont les reglages ([`crate::rollkind`]).
    pub kind: crate::rollkind::RollKind,
    /// ROLL pose aussi un lot d'effets neufs (« + 4 FX » ; combien :
    /// `batch`).
    pub fx_on: bool,
    /// Les axes armes (dans l'ordre de [`AXES`]).
    pub armed: [bool; 8],
    pub random_min: usize,
    pub random_max: usize,
    pub bypass_pct: f64,
    pub mod_prob: f64,
    pub exclusive_xy: bool,
    pub range_min: f64,
    pub range_max: f64,
    pub intensity: f64,
    pub base_min: f64,
    pub base_max: f64,
    /// Les slots 1..n du JSFX Shapes (1..8) que remplit la post-insertion du
    /// navigateur (« Modulated »). MO, lui, lie les formes de la piste
    /// (`crate::rollmod`) et n'en pose qu'une, sur une piste qui n'en a pas.
    pub lfo_slots: usize,
    pub lfo_shape: bool,
    pub lfo_rate: bool,
    pub lfo_sync: bool,
    pub lfo_phase: bool,
    /// ROLL partout (`crate::rollall`) : les zones allumees hors Effects et
    /// Chain (qui sont les axes B, OR et BY), un bit par `Area::index`.
    pub areas: u8,
    /// Les parties allumees, un bit par `Sub::bit` (ORDER et BYPASS : les
    /// axes).
    pub subs: u16,
    /// Les boutons par tirage (0 : tous ceux de la portee).
    pub count: usize,
    pub mode: crate::rollall::Mode,
    /// Un bouton tourne a la main se verrouille.
    pub lock_touched: bool,
    /// Les lots d'effets (`crate::batch`) : combien un tirage en pose, et si
    /// leurs boutons se tirent aussi.
    pub batch: usize,
    pub batch_knobs: bool,
}

impl Default for Settings {
    /// Les reglages d'avant les caracteres (ceux qu'une ligne ancienne
    /// complete) ; ceux d'un caractere : [`Settings::of`].
    fn default() -> Settings {
        Settings {
            kind: crate::rollkind::RollKind::Design,
            fx_on: false,
            armed: [false, true, true, true, true, true, true, false],
            random_min: 3,
            random_max: 8,
            bypass_pct: 0.3,
            mod_prob: 0.0,
            exclusive_xy: true,
            range_min: 0.0,
            range_max: 1.0,
            intensity: 0.3,
            base_min: 0.0,
            base_max: 1.0,
            lfo_slots: 8,
            lfo_shape: true,
            lfo_rate: true,
            lfo_sync: false,
            lfo_phase: false,
            areas: 0,
            subs: crate::rollall::DEFAULT_SUBS,
            count: 0,
            mode: crate::rollall::Mode::Variation,
            lock_touched: false,
            batch: crate::batch::COUNT,
            batch_knobs: true,
        }
    }
}

impl Settings {
    pub fn is_armed(&self, a: Axis) -> bool {
        AXES.iter()
            .position(|&x| x == a)
            .is_some_and(|i| self.armed[i])
    }
    pub fn armed_count(&self) -> usize {
        self.armed.iter().filter(|&&a| a).count()
    }

    /// Le reglage d'un axe, sur sa pastille : deux bornes (P : combien de
    /// parametres ; B, R : l'etendue des tirages) ou une part (BY, MO) ;
    /// aucun : l'axe se tire sans reglage (N, OR) ou n'a qu'un choix (XY).
    pub fn dial(&self, a: Axis) -> Option<Dial> {
        let n = |v: usize| (v.clamp(1, TRACK_MAX) - 1) as f64 / (TRACK_MAX - 1) as f64;
        match a {
            Axis::Params => Some(Dial::Span(n(self.random_min), n(self.random_max))),
            Axis::Bases => Some(Dial::Span(self.base_min, self.base_max)),
            Axis::Ranges => Some(Dial::Span(self.range_min, self.range_max)),
            Axis::Bypass => Some(Dial::Part(self.bypass_pct)),
            Axis::Mods => Some(Dial::Part(self.mod_prob)),
            Axis::Xy | Axis::Invert | Axis::Order => None,
        }
    }

    /// Pose le reglage d'un axe (les bornes dans l'ordre, au centieme ; P :
    /// au parametre pres). Une part ne lit que `hi`.
    pub fn set_dial(&mut self, a: Axis, lo: f64, hi: f64) {
        let c = |v: f64| (v.clamp(0.0, 1.0) * 100.0).round() / 100.0;
        let (lo, hi) = (lo.min(hi), hi);
        let n = |v: f64| 1 + (v.clamp(0.0, 1.0) * (TRACK_MAX - 1) as f64).round() as usize;
        match a {
            Axis::Params => (self.random_min, self.random_max) = (n(lo), n(hi)),
            Axis::Bases => (self.base_min, self.base_max) = (c(lo), c(hi)),
            Axis::Ranges => (self.range_min, self.range_max) = (c(lo), c(hi)),
            Axis::Bypass => self.bypass_pct = c(hi),
            Axis::Mods => self.mod_prob = c(hi),
            Axis::Xy | Axis::Invert | Axis::Order => {}
        }
    }

    /// Le reglage d'un axe comme au premier jour de son caractere (MO : la
    /// part que son armement pose).
    pub fn reset_dial(&mut self, a: Axis) {
        match Settings::of(self.kind).dial(a) {
            Some(Dial::Span(lo, hi)) => self.set_dial(a, lo, hi),
            Some(Dial::Part(v)) => {
                let v = if a == Axis::Mods { MODS_FIRST } else { v };
                self.set_dial(a, v, v);
            }
            None => {}
        }
    }

    /// Ce que la pastille d'un axe ecrit : « 3–8 », « 20–80 », « 30 % ».
    pub fn dial_text(&self, a: Axis) -> String {
        let p = |v: f64| format!("{:.0}", v * 100.0);
        match (a, self.dial(a)) {
            (Axis::Params, _) if self.random_min == self.random_max => self.random_max.to_string(),
            (Axis::Params, _) => format!("{}–{}", self.random_min, self.random_max),
            (_, Some(Dial::Span(lo, hi))) => format!("{}–{}", p(lo), p(hi)),
            (_, Some(Dial::Part(v))) => format!("{} %", p(v)),
            _ => String::new(),
        }
    }

    /// L'axe est arme et son reglage est a zero : ROLL n'en fera rien (R : des
    /// liens sans profondeur ; MO : aucun lien ; BY : aucun effet coupe). C'est
    /// permis, et la pastille le MONTRE : arme et a zero se ressemblaient trop.
    pub fn idle(&self, a: Axis) -> bool {
        let hi = match (a, self.dial(a)) {
            (Axis::Ranges, Some(Dial::Span(_, hi))) => hi,
            (_, Some(Dial::Part(v))) => v,
            _ => return false,
        };
        self.is_armed(a) && hi <= 0.0
    }

    /// Arme ou desarme un axe. MO arme a 0 % ne lierait rien : il prend sa
    /// premiere part.
    pub fn arm(&mut self, a: Axis, on: bool) {
        if let Some(i) = AXES.iter().position(|x| *x == a) {
            self.armed[i] = on;
        }
        if on && a == Axis::Mods && self.mod_prob <= 0.0 {
            self.mod_prob = MODS_FIRST;
        }
    }
}

/// P tire de 1 a 40 parametres.
pub const TRACK_MAX: usize = 40;
/// La part que MO prend quand on l'arme sans l'avoir reglee.
pub const MODS_FIRST: f64 = 0.25;

/// Le reglage d'un axe de ROLL (0..1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dial {
    /// Deux bornes.
    Span(f64, f64),
    /// Une part.
    Part(f64),
}

/// Un geste sur la pastille d'un axe ou dans sa carte.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AxisOp {
    /// Arme, ou desarme.
    Arm(Axis),
    /// Lui seul.
    Only(Axis),
    /// Tous.
    All,
    /// Son reglage (une part ne lit que la seconde borne).
    Dial(Axis, f64, f64),
    Reset(Axis),
    /// XY : un parametre suit X ou Y, jamais les deux.
    Exclusive,
    /// MO : ce qui se tire d'une forme neuve (0 forme, 1 vitesse, 2
    /// division, 3 phase).
    Shape(u8),
}

impl AxisOp {
    pub fn apply(&self, s: &mut Settings) {
        match *self {
            AxisOp::Arm(a) => s.arm(a, !s.is_armed(a)),
            AxisOp::Only(a) => {
                s.armed = [false; 8];
                s.arm(a, true);
            }
            AxisOp::All => AXES.iter().for_each(|a| s.arm(*a, true)),
            AxisOp::Dial(a, lo, hi) => s.set_dial(a, lo, hi),
            AxisOp::Reset(a) => s.reset_dial(a),
            AxisOp::Exclusive => s.exclusive_xy = !s.exclusive_xy,
            AxisOp::Shape(0) => s.lfo_shape = !s.lfo_shape,
            AxisOp::Shape(1) => s.lfo_rate = !s.lfo_rate,
            AxisOp::Shape(2) => s.lfo_sync = !s.lfo_sync,
            AxisOp::Shape(_) => s.lfo_phase = !s.lfo_phase,
        }
    }
}

/// P : de nouveaux parametres suivis. `pool` = tous les parametres des
/// effets du pool ROLL (cles du modele).
pub fn select(t: &mut Track, pool: &[String], s: &Settings, rng: &mut Rng) {
    for k in pool {
        t.param_mut(k).sel = false;
    }
    if pool.is_empty() {
        return;
    }
    let hi = s.random_max.min(pool.len()).max(1);
    let lo = s.random_min.min(hi).max(1);
    let n = rng.int(lo as i64, hi as i64) as usize;
    let mut v: Vec<&String> = pool.iter().collect();
    rng.shuffle(&mut v);
    for k in v.into_iter().take(n) {
        t.param_mut(k).sel = true;
    }
}

/// Un parametre suivi qui appartient au pool.
fn tracked<'a>(t: &'a Track, pool: &'a [String]) -> impl Iterator<Item = &'a String> + 'a {
    pool.iter()
        .filter(move |k| t.params.get(*k).is_some_and(|p| p.sel))
}

/// XY : de nouveaux axes pour les parametres suivis sans source.
pub fn xy(t: &mut Track, pool: &[String], exclusive: bool, rng: &mut Rng) {
    let keys: Vec<String> = tracked(t, pool).cloned().collect();
    for k in keys {
        let p = t.param_mut(&k);
        if !p.srcs.is_empty() {
            continue;
        }
        crate::rollmod::pick_axes(p, exclusive, rng);
    }
}

/// N : l'inversion tiree a pile ou face.
pub fn invert(t: &mut Track, pool: &[String], rng: &mut Rng) {
    let keys: Vec<String> = tracked(t, pool).cloned().collect();
    for k in keys {
        t.param_mut(&k).inv = rng.chance(0.5);
    }
}

/// B : de nouvelles bases, autour du centre de l'etendue. Rend les bases
/// changees (cle, valeur) pour que le module les ecrive.
pub fn bases(t: &mut Track, pool: &[String], s: &Settings, rng: &mut Rng) -> Vec<(String, f64)> {
    let (lo, hi) = (s.base_min.min(s.base_max), s.base_min.max(s.base_max));
    let c = (lo + hi) / 2.0;
    let h = (hi - lo) / 2.0;
    let keys: Vec<String> = tracked(t, pool).cloned().collect();
    let mut out = Vec::new();
    for k in keys {
        let v = (c + (rng.f() * 2.0 - 1.0) * h * s.intensity).clamp(lo, hi);
        t.param_mut(&k).base = v;
        out.push((k, v));
    }
    out
}

/// Les bases d'un seul effet, tirees sur toute la course (le verbe de
/// l'en-tete d'un effet).
pub fn bases_uniform(t: &mut Track, keys: &[String], rng: &mut Rng) -> Vec<(String, f64)> {
    let mut out = Vec::new();
    for k in keys {
        if t.params.get(k).is_some_and(|p| p.sel) {
            let v = rng.f();
            t.param_mut(k).base = v;
            out.push((k.clone(), v));
        }
    }
    out
}

/// R : de nouvelles portees (le verbe de l'en-tete d'un effet, la
/// post-insertion ; l'axe R de ROLL : `crate::rollmod::ranges`, la meme loi
/// fois le menu du bouton, et les profondeurs des liens).
pub fn ranges(t: &mut Track, pool: &[String], s: &Settings, rng: &mut Rng) {
    let (lo, hi) = (s.range_min.min(s.range_max), s.range_min.max(s.range_max));
    let keys: Vec<String> = tracked(t, pool).cloned().collect();
    for k in keys {
        t.param_mut(&k).range = lo + rng.f() * (hi - lo);
    }
}

/// Une forme de la piste (les slots 1..n du JSFX Shapes, des boucles tirees
/// par [`roll_slot`]) pour certains parametres suivis ; les autres reviennent
/// au pad. Rend vrai si les formes sont voulues. La post-insertion du
/// navigateur (« Modulated ») ; l'axe MO de ROLL : `crate::rollmod::mods`.
pub fn mods(t: &mut Track, pool: &[String], s: &Settings, rng: &mut Rng) -> bool {
    if s.mod_prob <= 0.0 {
        return false;
    }
    let n = s.lfo_slots.clamp(1, 8) as i64;
    let keys: Vec<String> = tracked(t, pool).cloned().collect();
    let mut any = false;
    for k in keys {
        let p = t.param_mut(&k);
        if rng.chance(s.mod_prob) {
            let slot = crate::slots::shapes::code(rng.int(1, n) as usize);
            let d = p.range * if p.inv { -1.0 } else { 1.0 };
            p.srcs = vec![crate::model::Src::new(slot, d)];
            any = true;
        } else {
            p.srcs.clear();
        }
    }
    any
}

/// Le reglage tire d'une forme : une boucle (celle que MO pose sur une piste
/// sans forme, celles de la post-insertion).
#[derive(Clone, Debug, PartialEq)]
pub struct SlotRoll {
    /// 0..4 : Sine, Triangle, Ramp, Saw, Square ([`ROLL_PRESETS`]).
    pub shape: Option<u8>,
    /// Hz (libre).
    pub rate: Option<f64>,
    /// 0 libre, 1..6 : 1/16, 1/8, 1/4, 1/2, 1 mesure, 2 mesures.
    pub sync: Option<u8>,
    pub phase: Option<f64>,
}

/// Les formes que MO tire.
pub const ROLL_PRESETS: [cp_shape::Preset; 5] = [
    cp_shape::Preset::Sine,
    cp_shape::Preset::Triangle,
    cp_shape::Preset::Ramp,
    cp_shape::Preset::Saw,
    cp_shape::Preset::Square,
];

/// Les divisions que MO tire (1..6).
const ROLL_SYNCS: [&str; 6] = ["1/16", "1/8", "1/4", "1/2", "1 bar", "2 bars"];

/// Le tirage pose sur une forme : une boucle, son preset, sa vitesse ou sa
/// division, sa phase ; le reste (polarite, amount, lissage, graine) reste.
pub fn apply_roll(s: &mut cp_shape::Shape, rr: &SlotRoll) {
    s.mode = cp_shape::Mode::Loop;
    if let Some(k) = rr.shape {
        ROLL_PRESETS[(k as usize).min(4)].apply(s);
    }
    if let Some(hz) = rr.rate {
        s.hz = hz;
    }
    match rr.sync {
        Some(0) => s.sync = None,
        Some(k) => s.sync = cp_shape::Div::from_name(ROLL_SYNCS[(k as usize).clamp(1, 6) - 1]),
        None => {}
    }
    if let Some(p) = rr.phase {
        s.phase = p;
    }
    s.validate();
}

/// Une forme neuve, selon le caractere (`rollall::new_pace`) : Musical, une
/// division, sa phase sur un quart ; Sound design jusqu'a 30 Hz, Apocalypse
/// jusqu'a 1 kHz.
pub fn roll_slot(s: &Settings, rng: &mut Rng) -> SlotRoll {
    use crate::rollkind::RollKind;
    let musical = s.kind == RollKind::Musical;
    let (lo, hi, free): (f64, f64, f64) = match s.kind {
        RollKind::Apocalypse => (0.5, s.kind.top_hz(), 0.75),
        _ => (0.05, s.kind.top_hz(), 0.55),
    };
    let shape = s.lfo_shape.then(|| rng.int(0, 4) as u8);
    let free_rate = |rng: &mut Rng| (rng.f() * (hi.ln() - lo.ln()) + lo.ln()).exp();
    let (rate, sync) = match (s.lfo_rate, s.lfo_sync) {
        (true, _) | (_, true) if musical => (None, Some(rng.int(1, 6) as u8)),
        (true, true) => {
            if rng.chance(free) {
                (Some(free_rate(rng)), Some(0))
            } else {
                (None, Some(rng.int(1, 6) as u8))
            }
        }
        (true, false) => (Some(free_rate(rng)), Some(0)),
        (false, true) => (None, Some(rng.int(0, 6) as u8)),
        _ => (None, None),
    };
    SlotRoll {
        shape,
        rate,
        sync,
        phase: s.lfo_phase.then(|| match musical {
            true => rng.int(0, 3) as f64 / 4.0,
            false => rng.f(),
        }),
    }
}

/// BY : quels effets du pool restent allumes.
pub fn bypass(n: usize, pct: f64, rng: &mut Rng) -> Vec<bool> {
    (0..n).map(|_| !rng.chance(pct)).collect()
}

/// OR : un nouvel ordre pour les places mobiles (une permutation de
/// 0..n).
pub fn order(n: usize, rng: &mut Rng) -> Vec<usize> {
    let mut v: Vec<usize> = (0..n).collect();
    rng.shuffle(&mut v);
    v
}

/// « Track at random » d'un effet : 1..max parametres.
pub fn select_fx(t: &mut Track, keys: &[String], max: usize, rng: &mut Rng) {
    for k in keys {
        t.param_mut(k).sel = false;
    }
    if keys.is_empty() {
        return;
    }
    let n = rng.int(1, max.clamp(1, keys.len()) as i64) as usize;
    let mut v: Vec<&String> = keys.iter().collect();
    rng.shuffle(&mut v);
    for k in v.into_iter().take(n) {
        t.param_mut(k).sel = true;
    }
}

/// Les cles d'un effet parmi une liste.
pub fn keys_of_fx(keys: &[String], fx_guid: &str) -> Vec<String> {
    keys.iter()
        .filter(|k| split_pkey(k).is_some_and(|(g, _)| g == fx_guid))
        .cloned()
        .collect()
}
