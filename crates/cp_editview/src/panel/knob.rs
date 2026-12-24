//! Les reglages du panneau : pour chacun, son nom, sa course, son defaut,
//! comment il s'ecrit et ce qu'il fait (l'infobulle). Une seule table : le
//! bouton, la molette, le double-clic et la valeur affichee la lisent.

use cp_roll::make::RATES;

/// Un reglage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Set {
    // FEEL : le jeu du clip.
    Transpose,
    Velocity,
    Gate,
    Swing,
    Human,
    Chance,
    // Les notes choisies.
    NoteVel,
    NoteLen,
    NoteChance,
    // Caler dans le temps.
    Strength,
    GridSwing,
    Ends,
    // MAKE.
    Invert,
    Spread,
    Rate,
    ArpGate,
    Octaves,
    Hits,
    Steps,
    Rotate,
    StrumTime,
    Tilt,
    Loose,
    Cuts,
    ChopGate,
    Slope,
    From,
    To,
    Curve,
    // Le son d'un clip audio.
    Gain,
    Pitch,
    Pan,
    Speed,
    Attack,
    Decay,
    Sustain,
    Release,
    FadeIn,
    FadeOut,
    XFade,
    // Des valeurs qu'on tire (pas des boutons ronds).
    LoopA,
    LoopB,
    Tempo,
}

/// La famille d'un reglage : ce qu'il touche, donc ce qui s'ecrit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fam {
    Feel,
    Notes,
    /// Un outil qui n'ecrit rien avant qu'on le demande.
    Time,
    Make,
    Audio,
    Loop,
    Tempo,
}

/// Comment la valeur se repartit sur la course du bouton.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Travel {
    Line,
    /// Des temps : fin en bas, large en haut.
    Cube,
    /// Deux cotes : le defaut en haut du cadran.
    Mid,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Spec {
    pub name: &'static str,
    /// Un nom plus court, si la colonne est etroite.
    pub short: &'static str,
    pub lo: f64,
    pub def: f64,
    pub hi: f64,
    step: f64,
    /// Un cran de molette, et avec Maj (0 : un cinquantieme de la course).
    notch: f64,
    travel: Travel,
    pub tip: &'static str,
}

impl Set {
    pub(crate) fn fam(self) -> Fam {
        use Set::*;
        match self {
            Transpose | Velocity | Gate | Swing | Human | Chance => Fam::Feel,
            NoteVel | NoteLen | NoteChance => Fam::Notes,
            Strength | GridSwing | Ends => Fam::Time,
            Invert | Spread | Rate | ArpGate | Octaves | Hits | Steps | Rotate | StrumTime
            | Tilt | Loose | Cuts | ChopGate | Slope | From | To | Curve => Fam::Make,
            Gain | Pitch | Pan | Speed | Attack | Decay | Sustain | Release | FadeIn | FadeOut
            | XFade => Fam::Audio,
            LoopA | LoopB => Fam::Loop,
            Tempo => Fam::Tempo,
        }
    }

    /// Un reglage de l'enveloppe : le tourner l'allume.
    pub(crate) fn is_env(self) -> bool {
        matches!(self, Set::Attack | Set::Decay | Set::Sustain | Set::Release)
    }

    pub(crate) fn spec(self) -> Spec {
        use Set::*;
        use Travel::*;
        let s = |name, short, lo, def, hi, step, notch, travel, tip| Spec {
            name,
            short,
            lo,
            def,
            hi,
            step,
            notch,
            travel,
            tip,
        };
        match self {
            Transpose => s(
                "Transpose",
                "Pitch",
                -24.,
                0.,
                24.,
                1.,
                1.,
                Mid,
                "Transpose the whole clip",
            ),
            Velocity => s(
                "Velocity",
                "Vel",
                -64.,
                0.,
                64.,
                1.,
                5.,
                Mid,
                "Louder or softer",
            ),
            Gate => s(
                "Gate",
                "",
                5.,
                100.,
                200.,
                1.,
                5.,
                Mid,
                "How long the notes hold",
            ),
            Swing => s(
                "Swing",
                "",
                0.,
                0.,
                100.,
                1.,
                5.,
                Line,
                "Delay every other sixteenth",
            ),
            Human => s(
                "Human",
                "",
                0.,
                0.,
                100.,
                1.,
                5.,
                Line,
                "Small changes of time and force, the same on each pass",
            ),
            Chance => s(
                "Chance",
                "",
                0.,
                100.,
                100.,
                1.,
                5.,
                Line,
                "How often the notes play",
            ),
            NoteVel => s(
                "Velocity",
                "Vel",
                1.,
                100.,
                127.,
                1.,
                5.,
                Line,
                "How hard the selected notes hit",
            ),
            NoteLen => s(
                "Length",
                "Len",
                1. / 64.,
                0.25,
                16.,
                1. / 96.,
                0.,
                Cube,
                "How long the selected notes hold",
            ),
            NoteChance => s(
                "Chance",
                "",
                0.,
                100.,
                100.,
                1.,
                5.,
                Line,
                "How often the selected notes play",
            ),
            Strength => s(
                "Strength",
                "Amount",
                0.,
                100.,
                100.,
                1.,
                5.,
                Line,
                "How far to go towards the grid",
            ),
            GridSwing => s(
                "Swing",
                "",
                0.,
                0.,
                100.,
                1.,
                5.,
                Line,
                "A grid that swings",
            ),
            Ends => s(
                "Length",
                "Len",
                0.,
                0.,
                100.,
                1.,
                5.,
                Line,
                "Snap the ends of the notes too",
            ),
            Invert => s(
                "Invert",
                "",
                0.,
                0.,
                3.,
                1.,
                1.,
                Line,
                "Inversion: the lowest note goes up an octave",
            ),
            Spread => s(
                "Spread",
                "",
                0.,
                0.,
                2.,
                1.,
                1.,
                Line,
                "Space the voices apart",
            ),
            Rate => s("Rate", "", 0., 3., 5., 1., 1., Line, "Speed"),
            ArpGate => s(
                "Gate",
                "",
                10.,
                90.,
                150.,
                1.,
                5.,
                Line,
                "How long the notes hold",
            ),
            Octaves => s(
                "Octaves",
                "Oct",
                1.,
                1.,
                3.,
                1.,
                1.,
                Line,
                "How many octaves it climbs",
            ),
            Hits => s("Hits", "", 1., 5., 16., 1., 1., Line, "How many hits"),
            Steps => s(
                "Steps",
                "",
                2.,
                8.,
                16.,
                1.,
                1.,
                Line,
                "Over how many sixteenths",
            ),
            Rotate => s(
                "Rotate",
                "Rot",
                0.,
                0.,
                15.,
                1.,
                1.,
                Line,
                "Turn the pattern",
            ),
            StrumTime => s(
                "Time",
                "",
                0.,
                35.,
                160.,
                1.,
                5.,
                Line,
                "From one string to the next",
            ),
            Tilt => s(
                "Tilt",
                "",
                -100.,
                0.,
                100.,
                1.,
                5.,
                Mid,
                "Softer and softer, or louder and louder",
            ),
            Loose => s("Loose", "", 0., 0., 100., 1., 5., Line, "Less even"),
            Cuts => s("Cuts", "", 2., 4., 12., 1., 1., Line, "How many pieces"),
            ChopGate => s(
                "Gate",
                "",
                10.,
                80.,
                100.,
                1.,
                5.,
                Line,
                "How long each piece holds",
            ),
            Slope => s(
                "Slope",
                "",
                -100.,
                0.,
                100.,
                1.,
                5.,
                Mid,
                "Force, from the first piece to the last",
            ),
            From => s(
                "From",
                "",
                1.,
                40.,
                127.,
                1.,
                5.,
                Line,
                "Force at the start",
            ),
            To => s("To", "", 1., 120., 127., 1., 5., Line, "Force at the end"),
            Curve => s("Curve", "", -100., 0., 100., 1., 5., Mid, "Bend the ramp"),
            Gain => s("Gain", "", -60., 0., 24., 0.1, 0.5, Mid, "Clip volume"),
            Pitch => s(
                "Pitch",
                "",
                -24.,
                0.,
                24.,
                1.,
                1.,
                Mid,
                "Pitch, same length (Shift: cents)",
            ),
            Pan => s("Pan", "", -100., 0., 100., 1., 5., Mid, "Left or right"),
            Speed => s("Rate", "", 0.1, 1., 4., 0.01, 0.05, Mid, "Playback rate"),
            Attack => s(
                "Attack",
                "A",
                0.,
                0.,
                2000.,
                1.,
                0.,
                Cube,
                "How long it rises",
            ),
            Decay => s(
                "Decay",
                "D",
                0.,
                400.,
                4000.,
                1.,
                0.,
                Cube,
                "How long it falls to the sustain",
            ),
            Sustain => s(
                "Sustain",
                "S",
                0.,
                100.,
                100.,
                1.,
                5.,
                Line,
                "The level it holds",
            ),
            Release => s(
                "Release",
                "R",
                0.,
                120.,
                4000.,
                1.,
                0.,
                Cube,
                "How long it dies",
            ),
            FadeIn => s(
                "Fade in",
                "In",
                0.,
                0.,
                2000.,
                1.,
                0.,
                Cube,
                "Fade at the start",
            ),
            FadeOut => s(
                "Fade out",
                "Out",
                0.,
                0.,
                2000.,
                1.,
                0.,
                Cube,
                "Fade at the end",
            ),
            XFade => s(
                "X-fade",
                "Loop",
                0.,
                0.,
                500.,
                1.,
                0.,
                Cube,
                "Melt the end of the loop into its start",
            ),
            LoopA => s("Start", "", 0., 0., 512., 1., 1., Line, "Loop start"),
            LoopB => s("End", "", 0., 0., 512., 1., 1., Line, "Loop end"),
            Tempo => s(
                "Tempo",
                "",
                30.,
                120.,
                300.,
                0.1,
                1.,
                Line,
                "Tempo of the file",
            ),
        }
    }

    /// La valeur, telle qu'elle s'ecrit. `tight` : sans unite longue (une
    /// colonne etroite).
    pub(crate) fn text(self, v: f64, tight: bool) -> String {
        use Set::*;
        let sign = |v: f64| match v {
            v if v > 0.0 => "+",
            v if v < 0.0 => "\u{2212}",
            _ => "",
        };
        let ms = |v: f64| {
            if v >= 1000.0 {
                format!("{:.2} s", v / 1000.0)
            } else if tight {
                format!("{:.0}", v)
            } else {
                format!("{:.0} ms", v)
            }
        };
        let pct = |v: f64| {
            if tight {
                format!("{:.0}%", v)
            } else {
                format!("{:.0} %", v)
            }
        };
        match self {
            Transpose => format!("{}{:.0} st", sign(v), v.abs()),
            Pitch if v.fract().abs() > 1e-6 => format!("{}{:.2}", sign(v), v.abs()),
            Pitch => format!("{}{:.0} st", sign(v), v.abs()),
            Velocity | Curve => format!("{}{:.0}", sign(v), v.abs()),
            Tilt | Slope => format!("{}{}", sign(v), pct(v.abs())),
            Gate | Swing | Human | Chance | NoteChance | Strength | GridSwing | Ends | ArpGate
            | Loose | ChopGate | Sustain => pct(v),
            NoteVel | Invert | Octaves | Hits | Steps | Rotate | From | To => format!("{v:.0}"),
            // En temps : ce que la regle compte.
            NoteLen => {
                let t = format!("{v:.2}");
                let t = t.trim_end_matches('0').trim_end_matches('.');
                format!("{t} b")
            }
            Spread => ["Close", "Open", "Wide"][(v as usize).min(2)].into(),
            Rate => RATES[(v as usize).min(RATES.len() - 1)].0.into(),
            Cuts => format!("\u{00d7}{v:.0}"),
            StrumTime | Attack | Decay | Release | FadeIn | FadeOut | XFade => ms(v),
            Gain if v <= -60.0 => "\u{2212}inf".into(),
            Gain => format!("{}{:.1} dB", sign(v), v.abs()),
            Pan if v.round() == 0.0 => "C".into(),
            Pan => format!("{} {:.0}", if v < 0.0 { "L" } else { "R" }, v.abs()),
            Speed => format!("{v:.2}\u{00d7}"),
            LoopA | LoopB => format!("{v:.2}"),
            Tempo => format!("{v:.1}"),
        }
    }
}

impl Spec {
    /// La place de l'aiguille, 0..1.
    pub fn to_n(self, v: f64) -> f64 {
        let v = v.clamp(self.lo, self.hi);
        let (a, b) = (self.lo, self.hi);
        match self.travel {
            Travel::Line => (v - a) / (b - a),
            Travel::Cube => ((v - a) / (b - a)).cbrt(),
            Travel::Mid if v < self.def => 0.5 * (v - a) / (self.def - a),
            Travel::Mid => 0.5 + 0.5 * (v - self.def) / (b - self.def),
        }
    }

    /// La valeur a la place `n`, sur son pas.
    pub fn of_n(self, n: f64) -> f64 {
        let n = n.clamp(0.0, 1.0);
        let (a, b, d) = (self.lo, self.hi, self.def);
        self.snap(match self.travel {
            Travel::Line => a + (b - a) * n,
            Travel::Cube => a + (b - a) * n * n * n,
            Travel::Mid if n < 0.5 => a + (d - a) * n * 2.0,
            Travel::Mid => d + (b - d) * (n - 0.5) * 2.0,
        })
    }

    pub fn snap(self, v: f64) -> f64 {
        // Les deux bouts se touchent, meme hors du pas.
        if v <= self.lo || v >= self.hi {
            return v.clamp(self.lo, self.hi);
        }
        // (Un pas de 1/96 ou de 0,1 ne tombe pas juste : on arrondit ce qui
        // reste, sinon le defaut ne se retrouve pas.)
        let v = (v / self.step).round() * self.step;
        ((v * 1e6).round() / 1e6).clamp(self.lo, self.hi)
    }

    /// D'ou part l'arc du bouton.
    pub fn from(self) -> f64 {
        if self.travel == Travel::Mid { 0.5 } else { 0.0 }
    }

    /// `k` crans de molette plus loin ; Maj : le plus petit pas.
    pub fn notch(self, v: f64, k: f64, fine: bool) -> f64 {
        if self.notch == 0.0 {
            let step = if fine { 0.004 } else { 0.02 };
            // Toujours au moins un pas : en bas de la course, un cube en
            // avale plusieurs crans.
            let w = self.of_n(self.to_n(v) + k * step);
            return if (w - v).abs() < self.step * 0.5 {
                self.snap(v + k * self.step)
            } else {
                w
            };
        }
        self.snap(v + k * if fine { self.step } else { self.notch })
    }

    /// Un pas plus fin (Maj sur la hauteur : les centiemes).
    pub fn with_step(mut self, step: f64) -> Spec {
        self.step = step;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) const ALL: [Set; 43] = {
        use Set::*;
        [
            Transpose, Velocity, Gate, Swing, Human, Chance, NoteVel, NoteLen, NoteChance,
            Strength, GridSwing, Ends, Invert, Spread, Rate, ArpGate, Octaves, Hits, Steps, Rotate,
            StrumTime, Tilt, Loose, Cuts, ChopGate, Slope, From, To, Curve, Gain, Pitch, Pan,
            Speed, Attack, Decay, Sustain, Release, FadeIn, FadeOut, XFade, LoopA, LoopB, Tempo,
        ]
    };

    #[test]
    fn chaque_reglage_tient_sa_course() {
        for set in ALL {
            let s = set.spec();
            assert!(s.lo <= s.def && s.def <= s.hi, "{set:?}");
            for v in [s.lo, s.def, s.hi] {
                let back = s.of_n(s.to_n(v));
                assert!((back - v).abs() < 1e-3, "{set:?} : {v} -> {back}");
                assert!(!set.text(v, true).is_empty());
            }
            // La molette avance toujours, et s'arrete au bout.
            for fine in [false, true] {
                let mut v = s.lo;
                for _ in 0..20 {
                    let w = s.notch(v, 1.0, fine);
                    assert!(w > v || v >= s.hi, "{set:?} bloque a {v}");
                    v = w;
                }
                assert_eq!(s.notch(s.lo, -1.0, fine), s.lo);
                assert_eq!(s.notch(s.hi, 1.0, fine), s.hi);
            }
            assert!(s.tip.is_ascii() && s.name.is_ascii());
        }
    }

    #[test]
    fn les_valeurs_s_ecrivent_court() {
        for (set, v, t) in [
            (Set::Transpose, -12.0, "\u{2212}12 st"),
            (Set::Gate, 70.0, "70 %"),
            (Set::NoteLen, 1.25, "1.25 b"),
            (Set::NoteLen, 1.0, "1 b"),
            (Set::Pan, -30.0, "L 30"),
            (Set::Pan, 0.0, "C"),
            (Set::Decay, 1200.0, "1.20 s"),
            (Set::Attack, 90.0, "90 ms"),
            (Set::Pitch, 2.15, "+2.15"),
            (Set::Gain, -60.0, "\u{2212}inf"),
            (Set::Rate, 3.0, "1/16"),
            (Set::Spread, 2.0, "Wide"),
        ] {
            assert_eq!(set.text(v, false), t);
        }
    }
}
