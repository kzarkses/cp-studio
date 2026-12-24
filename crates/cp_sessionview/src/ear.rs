//! Ce qu'un effet entend d'une autre piste, et ce qu'il en fait : les
//! reglages d'une ecoute en clair, le dessin de la mesure, les recettes, et
//! le panneau ([`KeyData`]) des trois sortes d'effets.
//!
//! - Les notres : leurs curseurs de cle ([`cp_fxc::key`]).
//! - Un tiers a quatre entrees : le niveau de l'envoi ; le reste se regle
//!   chez lui.
//! - Un tiers a deux entrees : un de ses reglages suit l'autre piste (la
//!   modulation de REAPER, `param.N.acs.*`).
//!
//! Rien ici ne parle a REAPER : le module lit, et ecrit ce qu'un geste
//! demande ([`KeyEdit`]).

use cp_fxc::house::Kind;
use cp_fxc::key::{self, Aim, Field, Target};
use cp_ui::pop::{Glyph, KeyData, KeyKnob, KeyPlot, KeyRecipe};

use crate::route::{db_text, v_db, vol_v};

// ---------------------------------------------------------------------------
// Les reglages d'une ecoute
// ---------------------------------------------------------------------------

/// Les reglages de la cle d'un de nos effets, en clair.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct KeySet {
    /// 0 : il n'ecoute pas ; k : la cible k-1 de [`key::targets`].
    pub target: usize,
    /// -1..1.
    pub amount: f64,
    /// En ms.
    pub attack: f64,
    pub release: f64,
    pub band: usize,
    pub listen: bool,
}

impl KeySet {
    /// Lus par `get` (la valeur d'un curseur, dans son unite). Rien : cette
    /// version de l'effet n'a pas de cle.
    pub fn read(get: &dyn Fn(Field) -> Option<f64>) -> Option<KeySet> {
        let int = |f| get(f).map(|v| v.round().max(0.0) as usize);
        Some(KeySet {
            target: int(Field::Target)?,
            amount: (get(Field::Amount)? / 100.0).clamp(-1.0, 1.0),
            attack: get(Field::Attack)?,
            release: get(Field::Release)?,
            band: int(Field::Band)?.min(2),
            listen: get(Field::Listen)? >= 0.5,
        })
    }

    /// Ce que la cle bouge (rien : elle est coupee).
    pub fn aim(&self, kind: Kind) -> Option<&'static Target> {
        key::targets(kind).get(self.target.checked_sub(1)?)
    }

    /// Combien, comme l'ecran le dit : un reglage qui descend est negatif,
    /// quel que soit le sens de depart de sa cible (le Rate du Bitcrusher).
    pub fn shown(&self, kind: Kind) -> f64 {
        self.aim(kind).map_or(1.0, sense) * self.amount
    }

    /// Le bouton qu'elle pousse et de combien, sens compris.
    pub fn push(&self, kind: Kind) -> Option<(usize, f64)> {
        match self.aim(kind)?.aim {
            Aim::Param(p) => Some((p, self.shown(kind))),
            _ => None,
        }
    }

    /// Ce que couvre son bouton Amount.
    pub fn span(&self, kind: Kind) -> Span {
        match self.aim(kind) {
            Some(t) if !two_sided(t.aim) => Span::One(self.amount < 0.0),
            _ => Span::Two,
        }
    }

    /// Ce qu'on en lit (« -21 dB », « Opens 70% »).
    pub fn text(&self, kind: Kind) -> String {
        amount_text(self.shown(kind), self.aim(kind).map(|t| t.aim))
    }
}

/// De ce que l'ecran montre a ce que garde le curseur, et retour.
pub fn sense(t: &Target) -> f64 {
    if two_sided(t.aim) { t.sign } else { 1.0 }
}

/// Un reglage qu'on pousse des deux cotes (un curseur). Les autres (le
/// volume, la queue, l'ouverture) ont un sens, qu'on retourne : a l'envers,
/// le son attend en bas et l'autre piste l'ouvre.
pub fn two_sided(a: Aim) -> bool {
    matches!(a, Aim::Param(_))
}

/// Ce que couvre un bouton Amount.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Span {
    /// -1..1, zero au milieu.
    Two,
    /// 0..1 ; vrai : a l'envers. Tirer ne le retourne jamais.
    One(bool),
}

const ATT: (f64, f64) = (0.1, 100.0);
const REL: (f64, f64) = (10.0, 2000.0);

fn log_v(ms: f64, (lo, hi): (f64, f64)) -> f64 {
    ((ms.max(lo) / lo).ln() / (hi / lo).ln()).clamp(0.0, 1.0)
}

fn log_ms(v: f64, (lo, hi): (f64, f64)) -> f64 {
    lo * (hi / lo).powf(v.clamp(0.0, 1.0))
}

/// Ce qu'un geste change a une ecoute, dans son unite.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum KeyEdit {
    /// -1..1.
    Amount(f64),
    /// En ms.
    Attack(f64),
    Release(f64),
}

/// Le bouton `i` du panneau (Amount, Attack, Release) mis a `v` (0..1).
pub fn knob_edit(i: usize, v: f64, span: Span) -> KeyEdit {
    match (i, span) {
        (0, Span::Two) => {
            // Au milieu a un pour cent pres : zero.
            let a = (v * 2.0 - 1.0).clamp(-1.0, 1.0);
            KeyEdit::Amount(if a.abs() < 0.01 { 0.0 } else { a })
        }
        (0, Span::One(false)) => KeyEdit::Amount(v.clamp(0.0, 1.0)),
        // (Jamais tout a fait zero : le sens s'y perdrait.)
        (0, Span::One(true)) => KeyEdit::Amount(-v.clamp(0.01, 1.0)),
        (1, _) => KeyEdit::Attack(log_ms(v, ATT)),
        _ => KeyEdit::Release(log_ms(v, REL)),
    }
}

/// L'attaque et le relachement d'une ecoute neuve (ms).
pub const ATT0: f64 = 1.7;
pub const REL0: f64 = 140.0;

fn ms_text(ms: f64) -> String {
    if ms < 10.0 {
        format!("{ms:.1} ms")
    } else {
        format!("{ms:.0} ms")
    }
}

fn amount_text(a: f64, aim: Option<Aim>) -> String {
    match aim {
        Some(Aim::Volume | Aim::Wet) if a < 0.0 => format!("Opens {:.0}%", -a * 100.0),
        Some(Aim::Opens) if a < 0.0 => format!("Closes {:.0}%", -a * 100.0),
        Some(Aim::Volume) => format!("{:.0} dB", -(a * 30.0).round()),
        Some(Aim::Wet) => format!("{:.0}%", -(a * 100.0).round()),
        Some(Aim::Opens) => format!("{:.0}%", a * 100.0),
        _ => format!("{:+.0}%", a * 100.0),
    }
    .replace("-0", "0")
}

fn knobs(a: f64, a0: f64, aim: Option<Aim>, att: (f64, f64), rel: (f64, f64)) -> Vec<KeyKnob> {
    let bip = aim.is_none_or(two_sided);
    let place = |a: f64| if bip { (a + 1.0) * 0.5 } else { a.abs() };
    let time = |label, (ms, def): (f64, f64), r| KeyKnob {
        label,
        v: log_v(ms, r),
        def: log_v(def, r),
        bip: false,
        flip: false,
        text: ms_text(ms),
    };
    vec![
        KeyKnob {
            label: "Amount",
            v: place(a),
            def: place(a0),
            bip,
            flip: true,
            text: amount_text(a, aim),
        },
        time("Attack", att, ATT),
        time("Release", rel, REL),
    ]
}

// ---------------------------------------------------------------------------
// Une mesure
// ---------------------------------------------------------------------------

/// Les points d'une mesure.
pub const BINS: usize = 128;

/// Ce qu'on a entendu de la piste ecoutee, rangee par place dans la mesure.
#[derive(Clone, Debug)]
pub struct Heard {
    bins: [f32; BINS],
    last: Option<usize>,
}

impl Default for Heard {
    fn default() -> Heard {
        Heard {
            bins: [0.0; BINS],
            last: None,
        }
    }
}

impl Heard {
    /// Son niveau (une crete) a la place `phase` (0..1) de la mesure.
    pub fn put(&mut self, phase: f64, level: f32) {
        let i = ((phase.rem_euclid(1.0) * BINS as f64) as usize).min(BINS - 1);
        // Depuis l'image d'avant ; un saut (la tete deplacee) n'ecrit qu'ici.
        let from = self.last.map_or(i, |l| {
            if (i + BINS - l) % BINS <= BINS / 8 {
                (l + 1) % BINS
            } else {
                i
            }
        });
        if self.last != Some(i) {
            let mut k = from;
            loop {
                self.bins[k] = level;
                if k == i {
                    break;
                }
                k = (k + 1) % BINS;
            }
        } else {
            self.bins[i] = self.bins[i].max(level);
        }
        self.last = Some(i);
    }

    /// La mesure, sa crete a 1 ; rien d'entendu encore : un coup par temps,
    /// l'exemple.
    pub fn bar(&self, beats: f64) -> Vec<f32> {
        let top = self.bins.iter().copied().fold(0.0f32, f32::max);
        if top < 0.005 {
            return (0..BINS)
                .map(|i| {
                    let b = (i as f64 / BINS as f64 * beats.max(1.0)).fract();
                    (-b * 9.0).exp() as f32
                })
                .collect();
        }
        self.bins.iter().map(|v| v / top).collect()
    }
}

/// Le suiveur : ce que `heard` donne une fois passe par l'attaque et le
/// relachement (ms), sur une mesure de `bar_s` secondes qui tourne.
pub fn follow(heard: &[f32], bar_s: f64, attack: f64, release: f64) -> Vec<f32> {
    let dt = bar_s.max(0.05) * 1000.0 / heard.len().max(1) as f64;
    let up = 1.0 - (-dt / attack.max(0.05)).exp();
    let down = (-dt / release.max(1.0)).exp();
    let mut e = 0.0f64;
    let mut out = vec![0.0; heard.len()];
    // Deux tours : le premier part du silence.
    for _ in 0..2 {
        for (o, h) in out.iter_mut().zip(heard) {
            let x = f64::from(*h);
            e = if x > e {
                e + (x - e) * up
            } else {
                x + (e - x) * down
            };
            *o = e as f32;
        }
    }
    out
}

/// Ce que la reaction dessine.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Curve {
    /// Un reglage, de sa place `base`, pousse de `by`.
    Knob { base: f64, by: f64 },
    /// Le son qui s'efface sur le coup.
    Down(f64),
    /// Le son qui attend en bas (1 - `a`), et s'ouvre sur le coup.
    Opens(f64),
    /// Le gate a l'envers : il se ferme sur le coup.
    Closes(f64),
}

/// Ou en est une ouverture : grande ouverte des les deux tiers du niveau (le
/// son la calcule ainsi, `CP_FC_Key.jsfx-inc`).
fn open_at(e: f64) -> f64 {
    (1.6 * e).min(1.0)
}

/// La mesure du moment.
#[derive(Clone, Copy, Debug)]
pub struct Bar<'a> {
    pub heard: &'a Heard,
    pub beats: f64,
    pub secs: f64,
    /// La tete de lecture, quand le transport joue.
    pub head: Option<f32>,
}

impl Bar<'_> {
    fn plot(&self, curve: Curve, attack: f64, release: f64) -> KeyPlot {
        let heard = self.heard.bar(self.beats);
        let env = follow(&heard, self.secs, attack, release);
        let reacts: Vec<f32> = env
            .iter()
            .map(|&e| {
                let e = f64::from(e);
                let y = match curve {
                    Curve::Knob { base, by } => base + by * e,
                    Curve::Down(a) => 1.0 - a * e,
                    Curve::Opens(a) => 1.0 - a * (1.0 - open_at(e)),
                    Curve::Closes(a) => 1.0 - a * open_at(e),
                };
                y.clamp(0.0, 1.0) as f32
            })
            .collect();
        // Le point : apres le premier coup, la ou la reaction est a moitie
        // retombee.
        let quarter = &env[..env.len() / 4];
        let top = |s: &[f32]| (0..s.len()).fold(0, |k, i| if s[i] > s[k] + 1e-6 { i } else { k });
        let mut pk = top(quarter);
        if env.get(pk).copied().unwrap_or(0.0) < 0.3 {
            pk = top(&env);
        }
        // (Une ouverture ne redescend que sous les deux tiers.)
        let half = match curve {
            Curve::Opens(_) | Curve::Closes(_) => 0.36,
            _ => 0.6,
        };
        let mut at = pk;
        while at + 1 < env.len() && env[at] > env[pk] * half && at < pk + BINS / 4 {
            at += 1;
        }
        KeyPlot {
            point: (
                at as f32 / env.len().max(1) as f32,
                reacts.get(at).copied().unwrap_or(0.0),
            ),
            heard,
            reacts,
            head: self.head,
            up: matches!(curve, Curve::Knob { .. }),
        }
    }
}

// ---------------------------------------------------------------------------
// Les panneaux
// ---------------------------------------------------------------------------

/// Le panneau d'un de nos effets ; `base` : la place du reglage vise.
pub fn house_panel(kind: Kind, k: &KeySet, base: f64, bar: &Bar<'_>) -> KeyData {
    let aim = k.aim(kind);
    let curve = match aim.map(|t| t.aim) {
        Some(Aim::Param(_)) => Curve::Knob {
            base,
            by: k.shown(kind),
        },
        Some(Aim::Opens) if k.amount < 0.0 => Curve::Closes(-k.amount),
        Some(Aim::Opens) => Curve::Opens(k.amount),
        _ if k.amount < 0.0 => Curve::Opens(-k.amount),
        _ => Curve::Down(k.amount),
    };
    KeyData {
        listen: Some(k.listen),
        plot: Some(bar.plot(curve, k.attack, k.release)),
        moves: key::targets(kind)
            .iter()
            .map(|t| t.name.to_string())
            .collect(),
        mv: k.target.checked_sub(1),
        knobs: knobs(
            k.shown(kind),
            aim.map_or(1.0, sense) * key::amount0(kind) / 100.0,
            aim.map(|t| t.aim),
            (k.attack, ATT0),
            (k.release, REL0),
        ),
        hears: Some(k.band),
        ..KeyData::default()
    }
}

/// Un reglage d'un tiers qui suit l'autre piste.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Follow {
    /// -1..1.
    pub amount: f64,
    /// En ms.
    pub attack: f64,
    pub release: f64,
    /// La place du reglage au repos.
    pub base: f64,
}

pub fn follow_panel(moves: Vec<String>, mv: Option<usize>, f: &Follow, bar: &Bar<'_>) -> KeyData {
    KeyData {
        plot: Some(bar.plot(
            Curve::Knob {
                base: f.base,
                by: f.amount,
            },
            f.attack,
            f.release,
        )),
        moves,
        mv,
        knobs: knobs(
            f.amount,
            FOLLOW0,
            None,
            (f.attack, FOLLOW_ATT0),
            (f.release, FOLLOW_REL0),
        ),
        ..KeyData::default()
    }
}

/// Combien, au depart, et les temps (ms) d'un reglage qui suit.
pub const FOLLOW0: f64 = 0.5;
pub const FOLLOW_ATT0: f64 = 5.0;
pub const FOLLOW_REL0: f64 = 120.0;

/// Un tiers a quatre entrees : le niveau de l'envoi, et sa fenetre.
pub fn pins_panel(vol: f64, name: &str) -> KeyData {
    let db = crate::db_of(vol);
    KeyData {
        knobs: vec![KeyKnob {
            label: "Send",
            v: vol_v(db),
            def: vol_v(0.0),
            bip: false,
            flip: false,
            text: db_text(v_db(vol_v(db))),
        }],
        open: Some(format!("Open {name}")),
        ..KeyData::default()
    }
}

/// Une crete (0..1 et plus) sur un petit vu-metre : -48 dB en bas.
pub fn meter(peak: f32) -> f32 {
    if peak <= 0.0 {
        return 0.0;
    }
    ((20.0 * peak.log10() + 48.0) / 48.0).clamp(0.0, 1.0)
}

// ---------------------------------------------------------------------------
// Les reglages d'un tiers
// ---------------------------------------------------------------------------

/// Les reglages qu'on propose de faire suivre, du plus parlant au moins.
const WORDS: [&str; 17] = [
    "mix", "wet", "cutoff", "drive", "thresh", "decay", "feedback", "gain", "output", "volume",
    "level", "amount", "depth", "freq", "size", "tone", "rate",
];

/// Ce que REAPER ajoute a tout effet, ou ce qui ne se module pas.
fn never(name: &str) -> bool {
    let n = name.to_lowercase();
    matches!(n.as_str(), "bypass" | "delta" | "") || n.starts_with("midi") || n.contains("program")
}

/// Les reglages proposes sous MOVES (quatre au plus) : celui qui suit deja,
/// le dernier qu'on a touche, puis les plus parlants. `held` : tenu par un
/// lien, on n'y touche pas.
pub fn moves(
    names: &[String],
    cur: Option<usize>,
    touched: Option<usize>,
    held: &dyn Fn(usize) -> bool,
) -> Vec<usize> {
    let mut out = ranked(names, cur, touched, held);
    // Dans l'ordre de l'effet : les boutons ne changent pas de place quand
    // on en choisit un autre.
    out.sort_unstable();
    out
}

/// Le reglage qui suit d'abord : celui qu'on vient de toucher, sinon le plus
/// parlant.
pub fn best_move(
    names: &[String],
    touched: Option<usize>,
    held: &dyn Fn(usize) -> bool,
) -> Option<usize> {
    ranked(names, None, touched, held).first().copied()
}

fn ranked(
    names: &[String],
    cur: Option<usize>,
    touched: Option<usize>,
    held: &dyn Fn(usize) -> bool,
) -> Vec<usize> {
    let mut out: Vec<usize> = Vec::new();
    let mut add = |p: usize| {
        let ok = names.get(p).is_some_and(|n| !never(n)) && !out.contains(&p) && out.len() < 4;
        if ok && (cur == Some(p) || !held(p)) {
            out.push(p);
        }
    };
    cur.into_iter().chain(touched).for_each(&mut add);
    // Les siens d'abord ; le Wet que REAPER ajoute a tout effet (avant-dernier)
    // sert a defaut.
    let own = match names {
        [own @ .., b, w, d] if b == "Bypass" && w == "Wet" && d == "Delta" => own.len(),
        _ => names.len(),
    };
    for w in WORDS {
        let mine = names[..own].iter();
        if let Some(p) = mine.map(|n| n.to_lowercase()).position(|n| n.contains(w)) {
            add(p);
        }
    }
    if own < names.len() {
        add(own + 1);
    }
    if out.is_empty() {
        (0..names.len()).for_each(|p| {
            if out.is_empty() && !never(&names[p]) && !held(p) {
                out.push(p);
            }
        });
    }
    out
}

/// Le sens de depart : ce qui prend de la place s'efface, le reste monte.
pub fn move_sign(name: &str) -> f64 {
    let n = name.to_lowercase();
    let down = [
        "mix", "wet", "thresh", "gain", "output", "volume", "level", "decay", "feedback", "size",
    ];
    if down.iter().any(|w| n.contains(w)) {
        -1.0
    } else {
        1.0
    }
}

// ---------------------------------------------------------------------------
// Les recettes
// ---------------------------------------------------------------------------

/// Un de nos effets, deja branche et regle, a la place du Compressor qu'un
/// cable lache sur une case vide vient de poser.
#[derive(Clone, Copy, Debug)]
pub struct Recipe {
    pub label: &'static str,
    pub kind: Kind,
    pub tip: &'static str,
    /// Ses boutons (parametre, place 0..1).
    pub vals: &'static [(usize, f64)],
}

pub const RECIPES: [Recipe; 5] = [
    Recipe {
        label: "Duck",
        kind: Kind::Compressor,
        tip: "Duck: steps back on every hit (Compressor)",
        vals: &[],
    },
    Recipe {
        label: "Dirt",
        kind: Kind::Distortion,
        tip: "Dirt: drives on every hit (Distortion)",
        vals: &[(0, 0.1), (3, 0.62), (5, 0.9)],
    },
    Recipe {
        label: "Open",
        kind: Kind::Filter,
        tip: "Open: opens on every hit (Filter)",
        vals: &[(0, 0.3), (1, 0.4), (3, 0.2)],
    },
    Recipe {
        label: "Gate",
        kind: Kind::Gate,
        tip: "Gate: only sounds with it (Gate)",
        vals: &[],
    },
    Recipe {
        label: "Space",
        kind: Kind::Reverb,
        tip: "Space: the tail fills the gaps (Reverb)",
        vals: &[],
    },
];

/// Les recettes, comme le panneau les montre.
pub fn recipes() -> Vec<KeyRecipe> {
    RECIPES
        .iter()
        .map(|r| KeyRecipe {
            label: r.label,
            // (Le Gate a le signe du rythme : Duck a deja celui de leur
            // famille.)
            glyph: match r.kind {
                Kind::Gate => Glyph::Rhythm,
                k => glyph(k),
            },
            tip: r.tip,
        })
        .collect()
}

/// Le signe d'un de nos effets : sa famille.
pub fn glyph(kind: Kind) -> Glyph {
    Glyph::FAMILIES[kind.spec().cat as usize]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(target: usize, amount: f64) -> KeySet {
        KeySet {
            target,
            amount,
            attack: 1.0,
            release: 100.0,
            band: 0,
            listen: false,
        }
    }

    #[test]
    fn the_sliders_of_a_key_read_in_clear() {
        // Un double : les curseurs, dans l'ordre de `Field`.
        let vals = [2.0, -40.0, 1.5, 250.0, 1.0, 0.0, 0.7];
        let k = KeySet::read(&|f| Some(vals[f as usize])).unwrap();
        assert_eq!((k.target, k.amount, k.band, k.listen), (2, -0.4, 1, false));
        assert_eq!((k.attack, k.release), (1.5, 250.0));
        // La deuxieme cible du Filter : Reso, poussee vers le bas.
        assert_eq!(k.aim(Kind::Filter).unwrap().name, "Reso");
        assert_eq!(k.push(Kind::Filter), Some((1, -0.4)));
        // Coupee, ou un effet sans cle.
        assert_eq!(set(0, 0.5).aim(Kind::Filter), None);
        assert_eq!(set(1, 0.7).push(Kind::Compressor), None);
        assert_eq!(KeySet::read(&|_| None), None);
    }

    #[test]
    fn the_panel_says_what_each_kind_does() {
        let h = Heard::default();
        let bar = Bar {
            heard: &h,
            beats: 4.0,
            secs: 2.0,
            head: None,
        };
        let d = house_panel(Kind::Compressor, &set(1, 0.7), 0.0, &bar);
        assert_eq!(d.moves, ["Volume"]);
        assert_eq!((d.mv, d.hears, d.listen), (Some(0), Some(0), Some(false)));
        assert_eq!(d.knobs[0].text, "-21 dB");
        assert!(!d.knobs[0].bip && (d.knobs[0].v - 0.7).abs() < 1e-9);
        let p = d.plot.unwrap();
        assert!(!p.up);
        // Il s'efface sur le coup, revient avant le suivant ; le point est
        // sur la courbe, entre les deux.
        assert!(p.reacts[0] < 0.45 && p.reacts[31] > 0.85, "{:?}", p.reacts);
        assert!(p.point.0 > 0.0 && p.point.0 < 0.25);
        // Un reglage pousse : de sa place, des deux cotes.
        let d = house_panel(Kind::Filter, &set(1, 0.4), 0.3, &bar);
        assert_eq!(d.knobs[0].text, "+40%");
        assert!(d.knobs[0].bip && (d.knobs[0].v - 0.7).abs() < 1e-9);
        let p = d.plot.unwrap();
        assert!(p.up && p.reacts[0] > 0.55 && p.reacts[31] < 0.4);
        let d = house_panel(Kind::Filter, &set(1, -0.4), 0.3, &bar);
        assert_eq!(d.knobs[0].text, "-40%");
        assert!(d.plot.unwrap().reacts[0] < 0.05);
        // Rien : pas de signe devant zero.
        let d = house_panel(Kind::Compressor, &set(1, 0.0), 0.0, &bar);
        assert_eq!(d.knobs[0].text, "0 dB");
        let d = pins_panel(1.0, "ReaComp");
        assert_eq!(
            (d.knobs.len(), d.open.as_deref()),
            (1, Some("Open ReaComp"))
        );
        assert_eq!(d.knobs[0].v, d.knobs[0].def);
    }

    #[test]
    fn a_knob_goes_there_and_back() {
        for (i, v) in [(1, 0.0), (1, 0.37), (2, 1.0), (2, 0.5)] {
            let (ms, r) = match knob_edit(i, v, Span::Two) {
                KeyEdit::Attack(m) => (m, ATT),
                KeyEdit::Release(m) => (m, REL),
                KeyEdit::Amount(_) => unreachable!(),
            };
            assert!((log_v(ms, r) - v).abs() < 1e-9);
        }
        assert_eq!(knob_edit(0, 0.25, Span::Two), KeyEdit::Amount(-0.5));
        assert_eq!(knob_edit(0, 0.503, Span::Two), KeyEdit::Amount(0.0));
        let one = |v, back| knob_edit(0, v, Span::One(back));
        assert_eq!(one(0.25, false), KeyEdit::Amount(0.25));
        // A l'envers il le reste, meme tire tout en bas.
        assert_eq!(one(0.25, true), KeyEdit::Amount(-0.25));
        assert_eq!(one(0.0, true), KeyEdit::Amount(-0.01));
    }

    /// L'ecran dit le sens qu'on entend, quel que soit celui de la cible.
    #[test]
    fn what_goes_down_reads_down() {
        let h = Heard::default();
        let bar = Bar {
            heard: &h,
            beats: 4.0,
            secs: 2.0,
            head: None,
        };
        // Le Rate du Bitcrusher descend : l'arc, le texte et le dessin aussi.
        let k = set(1, 0.6);
        assert_eq!(k.push(Kind::Bitcrusher), Some((1, -0.6)));
        let d = house_panel(Kind::Bitcrusher, &k, 0.9, &bar);
        assert_eq!(d.knobs[0].text, "-60%");
        assert!((d.knobs[0].v - 0.2).abs() < 1e-9 && d.knobs[0].v == d.knobs[0].def);
        let p = d.plot.unwrap();
        assert!(p.up && p.reacts[0] < p.reacts[31]);
        // Le volume a l'envers : il attend en bas, le coup l'ouvre, jamais
        // plus haut que le reglage.
        let k = set(1, -0.7);
        assert_eq!(k.span(Kind::Compressor), Span::One(true));
        let d = house_panel(Kind::Compressor, &k, 0.0, &bar);
        assert_eq!(d.knobs[0].text, "Opens 70%");
        assert!((d.knobs[0].v - 0.7).abs() < 1e-9 && d.knobs[0].flip);
        let p = d.plot.unwrap();
        assert!(p.reacts[0] > 0.9 && p.reacts[31] < 0.5);
        assert!(p.reacts.iter().all(|v| (0.29..=1.0).contains(v)));
        // Le gate : ouvert par le coup, ou ferme par lui.
        let r = |a| house_panel(Kind::Gate, &set(1, a), 0.0, &bar);
        assert_eq!(r(1.0).knobs[0].text, "100%");
        assert!(r(1.0).plot.unwrap().reacts[0] > 0.9);
        assert_eq!(r(-1.0).knobs[0].text, "Closes 100%");
        assert!(r(-1.0).plot.unwrap().reacts[0] < 0.1);
    }

    /// La premiere cible d'un effet est un de ses boutons : l'arc se voit.
    #[test]
    fn the_first_target_shows_on_a_knob() {
        for kind in cp_fxc::house::ALL {
            if let Some(Aim::Param(p)) = key::targets(kind).first().map(|t| t.aim) {
                let d = crate::dev::dials(kind, &|p| kind.norm_default(p));
                assert!(d.iter().any(|q| q.p == p), "{kind:?}");
            }
        }
    }

    #[test]
    fn a_bar_is_what_was_heard() {
        let mut h = Heard::default();
        // Un exemple tant que rien n'a sonne : un coup par temps.
        let b = h.bar(4.0);
        assert!(b[0] > 0.99 && b[32] > 0.99 && b[30] < 0.1);
        // Des images espacees : rien ne manque entre deux.
        for i in 0..40 {
            h.put(i as f64 / 40.0, if i < 4 { 0.25 } else { 0.05 });
        }
        let b = h.bar(4.0);
        assert!((b[0] - 1.0).abs() < 1e-6 && (b[8] - 1.0).abs() < 1e-6);
        assert!(b[20..120].iter().all(|v| (v - 0.2).abs() < 1e-6));
        // Un saut n'efface pas la moitie de la mesure.
        h.put(0.5, 0.1);
        assert!((h.bar(4.0)[30] - 0.2).abs() < 1e-6);
    }

    #[test]
    fn what_a_plugin_offers_to_move() {
        let names: Vec<String> = [
            "Predelay",
            "Decay",
            "Size",
            "Dry/Wet Mix",
            "MIDI CC 1",
            "Bypass",
            "Wet",
            "Delta",
        ]
        .map(String::from)
        .to_vec();
        let free = |_: usize| false;
        assert_eq!(moves(&names, None, None, &free), [1, 2, 3, 6]);
        // Celui qu'on vient de toucher, et celui qui suit deja, y sont.
        assert_eq!(moves(&names, None, Some(0), &free), [0, 1, 2, 3]);
        assert_eq!(moves(&names, Some(6), Some(0), &free), [0, 1, 3, 6]);
        // Un reglage tenu par un lien, ou qui ne se module pas : non.
        assert_eq!(moves(&names, None, Some(5), &|p| p == 3), [1, 2, 6]);
        assert_eq!(
            moves(&["A".into(), "Bypass".into()], None, None, &free),
            [0]
        );
        // Seul, le plus parlant ; ou celui qu'on vient de toucher.
        assert_eq!(best_move(&names, None, &free), Some(3));
        assert_eq!(best_move(&names, Some(2), &free), Some(2));
        assert_eq!(best_move(&[], None, &free), None);
        assert_eq!(move_sign("Dry/Wet Mix"), -1.0);
        assert_eq!(move_sign("Cutoff"), 1.0);
    }

    #[test]
    fn every_recipe_listens() {
        for r in RECIPES {
            assert!(key::hears(r.kind), "{}", r.label);
            for (p, v) in r.vals {
                assert!(r.kind.spec().knobs.iter().any(|k| k.p == *p), "{}", r.label);
                assert!((0.0..=1.0).contains(v));
            }
        }
        assert_eq!(recipes().len(), 5);
    }
}
