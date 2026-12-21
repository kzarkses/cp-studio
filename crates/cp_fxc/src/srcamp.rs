//! L'AMPLI DE CP SOURCE DANS LA WORKSTATION (21 decembre, la maquette
//! validee `SourceAmpShape.dc.html`) : la bande AMP montre la forme qui joue
//! (`cp_shape::amp`) et la dessine ; ses boutons Delay, A, Hold, D, S, R en
//! sont des raccourcis.
//!
//! « L'enveloppe AMP de Source devrait utiliser Shape, avec des raccourcis
//! pour l'attaque et le reste, mais au fond le meme moteur, parce que
//! j'aimerais faire une enveloppe plus precise. » (Cedric)
//!
//! - [`shape`] : LA FORME QUI JOUE, celle que CP Source fait courir (ses
//!   temps par la loi de ses boutons, ou leurs pas cales au tempo) : la
//!   forme generee, ou l'ampli dessine avec les reglages en raccourcis
//!   (`cp_shape::amp::apply`).
//! - [`knob`] : la loi inverse (un point cle tire tourne son bouton) ;
//!   [`knobs_of`] : les boutons qu'une forme dessinee porte (le grand editeur
//!   tire le sommet : A le suit).
//! - [`PRESETS`] : ADSR, Pluck, Pad, Swell, Gate ; des reglages, et une forme
//!   dessinee pour celui qui en a besoin (Swell, son attaque qui gonfle).
//! - [`follow`] : la forme d'une forme qui suit l'ampli (« follow AMP »,
//!   l'ENV 1 d'avant) : l'ampli dessine s'il y en a un.
//!
//! L'ampli dessine voyage dans la table de la modulation interne
//! ([`crate::srcmod`], la cle de piste [`crate::srcmod::AMP_KEY`]) ; le nom du
//! preset de depart dans [`PRESET_KEY`].

use cp_shape::amp::{self, Times};
use cp_shape::{Mode, Seg, Shape};
use cp_source::{amp_sync_beats, dh_s, env_steps, p, time_s};

use crate::convert::{dh_v, time_v};

/// La cle de la piste ou le module garde le nom du preset de depart de
/// l'ampli (aucun : ADSR).
pub const PRESET_KEY: &str = "CPS_SRCAMP_PRESET";

/// Le preset de depart d'une piste qui n'en a pas choisi.
pub const DEFAULT_PRESET: &str = "ADSR";

/// Une etape de l'enveloppe, et le bouton qui la regle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Dly,
    Atk,
    Hld,
    Dec,
    Sus,
    Rel,
}

impl Stage {
    pub const ALL: [Stage; 6] = [
        Stage::Dly,
        Stage::Atk,
        Stage::Hld,
        Stage::Dec,
        Stage::Sus,
        Stage::Rel,
    ];

    /// Le reglage de CP Source.
    pub fn param(self) -> usize {
        match self {
            Stage::Dly => p::AMP_DELAY,
            Stage::Atk => p::ATTACK,
            Stage::Hld => p::AMP_HOLD,
            Stage::Dec => p::DECAY,
            Stage::Sus => p::SUSTAIN,
            Stage::Rel => p::RELEASE,
        }
    }

    /// L'etape d'un reglage de CP Source.
    pub fn of_param(i: usize) -> Option<Stage> {
        Stage::ALL.into_iter().find(|s| s.param() == i)
    }

    /// Son rang dans [`Knobs::v`].
    fn index(self) -> usize {
        self as usize
    }

    /// Le retard et le maintien suivent `2 v^2` (de 0) ; l'attaque, la chute
    /// et le relachement `0,001 + 5 v^3` (au moins un pas cale).
    fn short(self) -> bool {
        matches!(self, Stage::Dly | Stage::Hld)
    }
}

/// Les boutons de l'ampli (0..1) et sa synchro (la case d'« Amp Sync »).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Knobs {
    pub v: [f64; 6],
    pub sync: usize,
}

impl Knobs {
    /// Depuis les reglages de CP Source (normalises).
    pub fn of(norm: impl Fn(usize) -> f64) -> Knobs {
        Knobs {
            v: Stage::ALL.map(|s| norm(s.param()).clamp(0.0, 1.0)),
            sync: cp_source::enum_index(p::AMP_SYNC, norm(p::AMP_SYNC)).unwrap_or(0),
        }
    }

    pub fn get(&self, s: Stage) -> f64 {
        self.v[s.index()]
    }

    pub fn set(&mut self, s: Stage, v: f64) {
        self.v[s.index()] = v.clamp(0.0, 1.0);
    }
}

/// Le tempo du projet : noires par minute, noires par mesure.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tempo {
    pub bpm: f64,
    pub bar: f64,
}

impl Default for Tempo {
    fn default() -> Tempo {
        Tempo {
            bpm: 120.0,
            bar: 4.0,
        }
    }
}

/// La duree d'un pas cale, en secondes (0 : libre).
pub fn step_s(sync: usize, tempo: Tempo) -> f64 {
    amp_sync_beats(sync, tempo.bar) * 60.0 / tempo.bpm.max(1.0)
}

/// La duree d'une etape de temps pour la position `v` de son bouton : la loi
/// de CP Source, ou ses pas cales (`env_steps` x la division), comme le
/// moteur (`Engine::env_coefs`, sans l'arrondi a l'echantillon). Le palier
/// rend sa hauteur.
pub fn secs(s: Stage, v: f64, sync: usize, tempo: Tempo) -> f64 {
    if s == Stage::Sus {
        return v.clamp(0.0, 1.0);
    }
    let u = step_s(sync, tempo);
    let t = if u > 0.0 {
        env_steps(v, if s.short() { 0 } else { 1 }) as f64 * u
    } else if s.short() {
        dh_s(v)
    } else {
        time_s(v)
    };
    if s.short() { t } else { t.max(1e-4) }
}

/// LA LOI INVERSE : la position du bouton pour une duree voulue (secondes ;
/// le palier : sa hauteur). Calee : le pas le plus proche.
pub fn knob(s: Stage, t: f64, sync: usize, tempo: Tempo) -> f64 {
    if s == Stage::Sus {
        return t.clamp(0.0, 1.0);
    }
    let u = step_s(sync, tempo);
    if u > 0.0 {
        let lo = if s.short() { 0.0 } else { 1.0 };
        return ((t / u).round().clamp(lo, 16.0)) / 16.0;
    }
    if s.short() { dh_v(t) } else { time_v(t) }
}

/// Les temps de l'enveloppe (secondes ; le palier 0..1).
pub fn times(k: &Knobs, tempo: Tempo) -> Times {
    let t = |s: Stage| secs(s, k.get(s), k.sync, tempo);
    Times {
        dly: t(Stage::Dly),
        atk: t(Stage::Atk),
        hld: t(Stage::Hld),
        dec: t(Stage::Dec),
        sus: k.get(Stage::Sus),
        rel: t(Stage::Rel),
    }
}

/// LA FORME QUI JOUE : l'ampli dessine, ses boutons en raccourcis ; sans
/// dessin, la forme generee. Sans allocation.
pub fn shape(k: &Knobs, drawn: Option<&Shape>, tempo: Tempo) -> Shape {
    let t = times(k, tempo);
    match drawn {
        Some(d) => amp::apply(d, &t),
        None => amp::free(&t),
    }
}

/// LES BOUTONS QU'UNE FORME PORTE (ses sections lues, `cp_shape::amp::read`) :
/// une etape dont la duree n'a pas change garde sa position `cur` (rien ne
/// s'ecrit de trop, un pas cale ne saute pas).
pub fn knobs_of(sh: &Shape, cur: &Knobs, tempo: Tempo) -> Knobs {
    let t = amp::read(sh);
    let mut k = *cur;
    for (s, want) in [
        (Stage::Dly, t.dly),
        (Stage::Atk, t.atk),
        (Stage::Hld, t.hld),
        (Stage::Dec, t.dec),
        (Stage::Rel, t.rel),
    ] {
        let now = secs(s, cur.get(s), cur.sync, tempo);
        if (now - want).abs() > 1e-6 + 1e-6 * want.abs() {
            k.set(s, knob(s, want, cur.sync, tempo));
        }
    }
    // Le palier tient au moins `SUS_FLOOR` : une hauteur nulle se lit telle.
    let s_now = cur.get(Stage::Sus).max(amp::SUS_FLOOR);
    if (s_now - t.sus).abs() > 1e-6 {
        k.set(Stage::Sus, t.sus);
    }
    k
}

/// Un ampli dessine tel qu'il voyage : SUSTAIN (une forme qui tourne n'est
/// pas un ampli), unipolaire, plein, libre (sa duree est celle de ses
/// sections).
pub fn normalize(s: &Shape) -> Shape {
    let mut a = s.clone();
    a.mode = Mode::Sustain;
    a.bipolar = false;
    a.amount = 1.0;
    a.smooth = 0.0;
    a.random = 0.0;
    a.phase = 0.0;
    a.sync = None;
    a.validate();
    a
}

/// Un preset de l'ampli (la maquette) : les boutons Delay, A, Hold, D, S, R,
/// la courbe de son attaque (le double-clic sur un losange y revient) ; une
/// attaque qui n'est pas droite dans la forme generee demande un dessin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Preset {
    pub name: &'static str,
    pub tip: &'static str,
    pub v: [f64; 6],
    pub atk_k: f64,
    /// Sa forme est dessinee (l'attaque courbee).
    pub drawn: bool,
}

/// Les presets, dans l'ordre du menu.
pub const PRESETS: [Preset; 5] = [
    Preset {
        name: "ADSR",
        tip: "ADSR: attack, hold, decay, sustain, release",
        v: [0.0, 0.28, 0.1, 0.4, 0.6, 0.45],
        atk_k: -2.0,
        drawn: false,
    },
    Preset {
        name: "Pluck",
        tip: "Pluck: a dry attack, then the fall to silence",
        v: [0.0, 0.03, 0.0, 0.45, 0.0, 0.3],
        atk_k: -2.0,
        drawn: false,
    },
    Preset {
        name: "Pad",
        tip: "Pad: a slow rise, a long release",
        v: [0.0, 0.6, 0.0, 0.5, 0.75, 0.66],
        atk_k: 0.8,
        drawn: false,
    },
    Preset {
        name: "Swell",
        tip: "Swell: the sound swells, faster and faster",
        v: [0.15, 0.72, 0.2, 0.3, 0.9, 0.5],
        atk_k: 3.5,
        drawn: true,
    },
    Preset {
        name: "Gate",
        tip: "Gate: all or nothing",
        v: [0.0, 0.02, 0.0, 0.05, 1.0, 0.06],
        atk_k: 0.0,
        drawn: false,
    },
];

/// Le preset de ce nom.
pub fn preset(name: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|p| p.name == name)
}

impl Preset {
    /// Ses boutons (la synchro reste celle de la piste).
    pub fn knobs(&self, sync: usize) -> Knobs {
        Knobs { v: self.v, sync }
    }

    /// La courbe que le double-clic rend a un segment droit de son attaque
    /// (un preset a l'attaque droite : celle de l'ADSR de la maquette).
    pub fn attack_curve(&self) -> f64 {
        if self.atk_k.abs() < 1e-3 {
            PRESETS[0].atk_k
        } else {
            self.atk_k
        }
    }

    /// Sa forme dessinee, s'il en a une : la forme generee de ses boutons,
    /// l'attaque courbee.
    pub fn shape(&self, sync: usize, tempo: Tempo) -> Option<Shape> {
        if !self.drawn {
            return None;
        }
        let mut s = amp::free(&times(&self.knobs(sync), tempo));
        let sec = amp::sections(&s);
        for i in sec.attack.0..sec.attack.1 {
            s.set_seg(i, Seg::Curve(self.atk_k));
        }
        Some(normalize(&s))
    }
}

/// LA FORME D'UNE FORME QUI SUIT L'AMPLI (« follow AMP ») : l'ampli dessine,
/// les reglages de CP Source en raccourcis (cales : en noires, au tempo
/// `tempo`) ; sans dessin, la forme generee de l'enveloppe migree (calee sur
/// une division s'il le faut, `crate::migrate::env_shape`). `src` : les
/// reglages normalises de CP Source (ceux qu'une source mene : leur base).
pub fn follow(src: &[f64], drawn: Option<&Shape>, bar: f64, tempo: f64) -> Shape {
    let env = crate::migrate::Env::of_amp(src);
    match drawn {
        Some(d) => {
            let (tm, synced) = crate::migrate::env_times(&env, bar);
            let k = if synced { 60.0 / tempo.max(1.0) } else { 1.0 };
            let t = Times {
                dly: tm[0] * k,
                atk: tm[1] * k,
                hld: tm[2] * k,
                dec: tm[3] * k,
                sus: env.sus,
                rel: tm[4] * k,
            };
            amp::apply(d, &t)
        }
        None => crate::migrate::env_shape(&env, bar, tempo).shape,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cp_source::PARAMS;

    fn defaults() -> Vec<f64> {
        PARAMS.iter().map(|(_, v)| *v).collect()
    }

    /// LA FORME QUI JOUE EST CELLE DE CP SOURCE : les temps de la loi de ses
    /// boutons, ou leurs pas cales ; generee, dessinee.
    #[test]
    fn the_shape_is_the_one_cp_source_plays() {
        let n = defaults();
        let k = Knobs::of(|i| n[i]);
        let tempo = Tempo::default();
        let t = times(&k, tempo);
        assert!((t.atk - time_s(n[p::ATTACK])).abs() < 1e-12);
        assert!((t.dec - time_s(n[p::DECAY])).abs() < 1e-12);
        assert_eq!(t.dly, 0.0);
        assert_eq!(shape(&k, None, tempo), amp::free(&t));
        // Calee a la noire (case 4) : 120 BPM, un pas = 0,5 s.
        let mut ks = k;
        ks.sync = 4;
        ks.set(Stage::Atk, 3.0 / 16.0);
        let ts = times(&ks, tempo);
        assert!((ts.atk - 1.5).abs() < 1e-12);
        assert!((ts.dly - 0.0).abs() < 1e-12);
        // Le bouton d'une duree voulue : la loi inverse, le pas le plus proche.
        for s in [Stage::Dly, Stage::Atk, Stage::Hld, Stage::Dec, Stage::Rel] {
            for v in [0.0, 0.13, 0.5, 0.91] {
                let back = knob(s, secs(s, v, 0, tempo), 0, tempo);
                assert!(
                    (secs(s, back, 0, tempo) - secs(s, v, 0, tempo)).abs() < 1e-9,
                    "{s:?} {v}"
                );
            }
        }
        assert_eq!(knob(Stage::Atk, 1.4, 4, tempo), 3.0 / 16.0);
        assert_eq!(knob(Stage::Atk, 0.0, 4, tempo), 1.0 / 16.0);
        assert_eq!(knob(Stage::Dly, 0.0, 4, tempo), 0.0);
        // Dessine : les reglages en raccourcis.
        let mut d = amp::free(&t);
        d.add_point(d.points()[2].x * 0.5, 0.7).unwrap();
        let got = shape(&k, Some(&d), tempo);
        assert_eq!(got, amp::apply(&d, &t));
        assert_eq!(got.len(), d.len());
    }

    /// LES BOUTONS QU'UNE FORME PORTE : le sommet tire plus loin donne une
    /// attaque plus longue, le reste garde sa position (rien ne s'ecrit de
    /// trop) ; la forme refaite de ces boutons est la forme tiree.
    #[test]
    fn a_dragged_key_point_turns_only_its_knob() {
        let n = defaults();
        let k = Knobs::of(|i| n[i]);
        let tempo = Tempo::default();
        let e = shape(&k, None, tempo);
        assert_eq!(knobs_of(&e, &k, tempo), k);
        // Le sommet (rang 1) deux fois plus loin dans la forme.
        let sec = amp::sections(&e);
        let mut moved = e.clone();
        let pk = sec.peak();
        let total = e.ms / 1000.0;
        let atk = time_s(n[p::ATTACK]);
        let x = moved.points()[pk].x;
        moved.move_point(pk, x + atk / total, 1.0);
        let k2 = knobs_of(&moved, &k, tempo);
        assert!((secs(Stage::Atk, k2.get(Stage::Atk), 0, tempo) - 2.0 * atk).abs() < 1e-9);
        for s in [Stage::Dly, Stage::Hld, Stage::Sus, Stage::Rel] {
            assert_eq!(k2.get(s), k.get(s), "{s:?}");
        }
        // Le point SUSTAIN plus bas : S le suit.
        let mut low = e.clone();
        let s = sec.sus();
        let xs = low.points()[s].x;
        low.move_point(s, xs, 0.25);
        let k3 = knobs_of(&low, &k, tempo);
        assert!((k3.get(Stage::Sus) - 0.25).abs() < 1e-12);
        // Un palier nul se lit tel (SUS_FLOOR).
        let mut z = k;
        z.set(Stage::Sus, 0.0);
        let ez = shape(&z, None, tempo);
        assert_eq!(knobs_of(&ez, &z, tempo), z);
    }

    /// LES PRESETS : des reglages ; Swell dessine son attaque qui gonfle.
    #[test]
    fn presets_write_knobs_and_swell_draws_its_attack() {
        let tempo = Tempo::default();
        assert_eq!(
            PRESETS.map(|p| p.name),
            ["ADSR", "Pluck", "Pad", "Swell", "Gate"]
        );
        for pr in &PRESETS {
            let k = pr.knobs(0);
            assert_eq!(k.v, pr.v);
            match pr.shape(0, tempo) {
                None => assert!(!pr.drawn, "{}", pr.name),
                Some(s) => {
                    assert!(pr.drawn);
                    assert_eq!(s.mode, Mode::Sustain);
                    // Ses boutons la rendent telle quelle.
                    assert_eq!(knobs_of(&s, &k, tempo), k);
                    let sec = amp::sections(&s);
                    assert_eq!(s.points()[sec.attack.0].seg, Seg::Curve(pr.atk_k));
                    // L'attaque gonfle : sous la droite a mi-chemin.
                    let (a, b) = (s.points()[sec.attack.0], s.points()[sec.attack.1]);
                    let mid = s.value_at((a.x + b.x) / 2.0);
                    assert!(mid < 0.5 * (a.y + b.y) - 0.1, "{mid}");
                }
            }
        }
        assert_eq!(preset("Swell").unwrap().atk_k, 3.5);
        assert!(preset("Nope").is_none());
        assert_eq!(preset("Gate").unwrap().attack_curve(), -2.0);
    }

    /// UNE FORME QUI SUIT L'AMPLI prend l'ampli dessine (ses points), ses
    /// reglages en raccourcis ; sans dessin, la forme generee.
    #[test]
    fn a_follower_takes_the_drawn_amp() {
        let n = defaults();
        let k = Knobs::of(|i| n[i]);
        let tempo = Tempo::default();
        let gene = follow(&n, None, 4.0, 120.0);
        let mut d = shape(&k, None, tempo);
        let x = 0.5 * (d.points()[1].x + d.points()[2].x);
        let i = d.add_point(x, 0.8).unwrap();
        let d = normalize(&d);
        let f = follow(&n, Some(&d), 4.0, 120.0);
        assert_eq!(f.len(), d.len());
        assert_ne!(f.points(), gene.points());
        assert!((f.points()[i].y - 0.8).abs() < 1e-12);
        assert_eq!(f.mode, Mode::Sustain);
        // Sans dessin : la forme generee, au meme son que l'ampli.
        assert_eq!(gene.len(), amp::free(&times(&k, tempo)).len());
        // Un point de plus en ONE-SHOT : le dessin redevient SUSTAIN.
        let mut one = d.clone();
        one.mode = Mode::Loop;
        one.bipolar = true;
        let one = normalize(&one);
        assert_eq!(one.mode, Mode::Sustain);
        assert!(!one.bipolar && one.sync.is_none());
    }
}
