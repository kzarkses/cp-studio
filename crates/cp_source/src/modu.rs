//! LA MODULATION INTERNE (21 decembre) : une forme de la piste (`cp_shape`)
//! liee a un reglage de CP Source court AUSSI dans CP Source, a
//! l'echantillon, par voix ; le lien de REAPER (une valeur par bloc audio)
//! ne la porte plus.
//!
//! « Lance la modulation a la frequence audio. Tout doit etre super serre et
//! reactif. [...] je veux faire du sound design, de l'experimental, aller au
//! bout, essayer de casser le truc et voir comment il reagit. » (Cedric)
//!
//! # Ce qui voyage
//!
//! - LA TABLE ([`Table`]) : les formes de [`SLOTS`] slots (ceux du JSFX des
//!   formes de la piste, 1..16), l'ampli dessine s'il y en a un, et
//!   [`ROUTES`] routes (un slot vers un reglage, ou vers la profondeur d'une
//!   autre route : les liens sur des liens du modele). Elle voyage par une
//!   boite aux lettres, comme un son : le module ecrit son texte
//!   ([`Table::to_text`], versionne) dans `mod_<n>.txt` ([`path`]) puis donne
//!   au reglage « Mod Table » ([`MAILBOX`]) la valeur
//!   `crate::mailbox::value_of(n)`. Le plugin la lit sur son fil principal et
//!   la garde dans son etat (CPSRC4) : un projet rouvert n'a besoin d'aucun
//!   fichier.
//! - LES PROFONDEURS : un reglage par route, « Depth 1 » a « Depth 32 »
//!   ([`DEPTH0`]..) : des parametres CLAP, a l'echantillon et
//!   automatisables, lisses comme les autres ; `profondeur = (2 v - 1) x
//!   DEPTH_MAX` ([`depth_of`]), 0,5 : aucune.
//!
//! # La valeur d'un reglage module
//!
//! Exactement celle d'un lien de REAPER, a l'echantillon : `clamp01(base +
//! somme)`, la base etant la valeur du reglage (lissee), chaque route
//! ajoutant `profondeur x (forme - neutre)` (le neutre de la route :
//! [`Route::center`]). Plusieurs routes vers un reglage, ou une profondeur
//! menee par une autre route, font un BUS, comme le Mod Mix : la somme est
//! bornee a -1..1. Une route vers une route ajoute `profondeur x (forme -
//! neutre)` a la profondeur de sa cible (une route mene toujours une route
//! de rang plus haut : la table se lit dans l'ordre, sans boucle).
//!
//! # Les destinations ([`Dst`])
//!
//! Le niveau (Level, le niveau de chaque couche, sa balance), la hauteur
//! (Pitch Mod et Fine de chaque couche), l'index de FM de chaque couche, la
//! coupure, la forme, la position et le gauchissement de chaque couche, son
//! bruit et sa couleur, l'enveloppe du filtre, la resonance, la saturation,
//! le clic. Ce qui reste a REAPER, a la cadence des blocs : les listes et
//! les interrupteurs (une forme n'y a pas de sens a l'echantillon), les
//! reglages lus une fois par tick ou par note (unisson, desaccord,
//! etalement, temps de l'enveloppe, glide, grains, plage du sample, porte
//! du bourdon), et chaque reglage d'un autre effet.

use std::path::PathBuf;

use cp_shape::Shape;

use crate::{LAYERS, N_PARAMS, N_SOUND, g, layer_param, layer_x, p, x};

/// Les slots de formes (ceux du JSFX de la piste).
pub const SLOTS: usize = 16;
/// Les routes.
pub const ROUTES: usize = 32;
/// Le reglage « Mod Table » : la boite aux lettres de la table (apres les
/// 128 reglages du son).
pub const MAILBOX: usize = N_SOUND;
/// Le premier reglage de profondeur (« Depth 1 »).
pub const DEPTH0: usize = MAILBOX + 1;
/// Les reglages de la modulation : la boite et les profondeurs.
pub const COUNT: usize = 1 + ROUTES;
/// Apres le dernier d'entre eux : un plugin qui a au moins tant de reglages
/// a la table.
pub const END: usize = MAILBOX + COUNT;
/// La plus grande profondeur (un lien de REAPER porte la portee du modele,
/// jusqu'a `gesture_range` fois 1).
pub const DEPTH_MAX: f64 = 2.0;

/// Le nom des reglages de la modulation (la cle de l'etat : on n'en renomme
/// jamais un).
pub const NAMES: [&str; COUNT] = [
    "Mod Table",
    "Depth 1",
    "Depth 2",
    "Depth 3",
    "Depth 4",
    "Depth 5",
    "Depth 6",
    "Depth 7",
    "Depth 8",
    "Depth 9",
    "Depth 10",
    "Depth 11",
    "Depth 12",
    "Depth 13",
    "Depth 14",
    "Depth 15",
    "Depth 16",
    "Depth 17",
    "Depth 18",
    "Depth 19",
    "Depth 20",
    "Depth 21",
    "Depth 22",
    "Depth 23",
    "Depth 24",
    "Depth 25",
    "Depth 26",
    "Depth 27",
    "Depth 28",
    "Depth 29",
    "Depth 30",
    "Depth 31",
    "Depth 32",
];

/// La profondeur d'une valeur de reglage : `(2 v - 1) x DEPTH_MAX`.
pub fn depth_of(v: f64) -> f64 {
    (2.0 * v.clamp(0.0, 1.0) - 1.0) * DEPTH_MAX
}

/// La valeur de reglage d'une profondeur (bornee a +-DEPTH_MAX).
pub fn depth_value(d: f64) -> f64 {
    if d.is_finite() {
        (d / DEPTH_MAX * 0.5 + 0.5).clamp(0.0, 1.0)
    } else {
        0.5
    }
}

/// Un reglage de la modulation interne (la boite, une profondeur) : le
/// module seul l'ecrit.
pub const fn owns(i: usize) -> bool {
    MAILBOX <= i && i < END
}

/// La route dont ce reglage est la profondeur.
pub fn route_of(i: usize) -> Option<usize> {
    i.checked_sub(DEPTH0).filter(|&k| k < ROUTES)
}

/// Le fichier de la boite `n` (le dossier des sons, `crate::mailbox::dir`).
pub fn path(n: u32) -> PathBuf {
    crate::mailbox::dir().join(format!("mod_{n}.txt"))
}

// ---------------------------------------------------------------------------
// Les destinations

/// Un reglage que la modulation interne mene, et comment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dst {
    /// Le niveau de sortie : un gain par voix.
    Level,
    /// Le niveau d'une couche.
    LayerLevel(usize),
    /// La balance d'une couche.
    Pan(usize),
    /// Pitch Mod d'une couche (`(2 v - 1) 48` demi-tons) : la hauteur a
    /// l'echantillon.
    Pitch(usize),
    /// Fine d'une couche (`(2 v - 1) 100` cents).
    Fine(usize),
    /// L'index de FM d'une couche (`v^2 x 1,5` tours).
    Fm(usize),
    /// La coupure (en octaves : `9,97 v` au-dessus de 20 Hz).
    Cutoff,
    Shape(usize),
    Position(usize),
    Warp(usize),
    Noise(usize),
    Color(usize),
    /// L'enveloppe du filtre.
    Env,
    Reso,
    Drive,
    Click,
}

impl Dst {
    /// Toutes, dans l'ordre (les tests).
    pub fn all() -> Vec<Dst> {
        (0..N_PARAMS).filter_map(Dst::of).collect()
    }

    /// La destination d'un reglage (`None` : il reste au lien de REAPER).
    pub fn of(i: usize) -> Option<Dst> {
        match i {
            p::LEVEL => return Some(Dst::Level),
            p::CUTOFF => return Some(Dst::Cutoff),
            p::ENV => return Some(Dst::Env),
            p::RESO => return Some(Dst::Reso),
            p::DRIVE => return Some(Dst::Drive),
            p::CLICK => return Some(Dst::Click),
            _ => {}
        }
        for l in 0..LAYERS {
            let d = match i {
                _ if i == layer_param(l, g::LEVEL) => Dst::LayerLevel(l),
                _ if i == layer_param(l, g::SHAPE) => Dst::Shape(l),
                _ if i == layer_param(l, g::POSITION) => Dst::Position(l),
                _ if i == layer_param(l, g::WARP) => Dst::Warp(l),
                _ if i == layer_x(l, x::PAN) => Dst::Pan(l),
                _ if i == layer_x(l, x::PITCH_MOD) => Dst::Pitch(l),
                _ if i == layer_x(l, x::FINE) => Dst::Fine(l),
                _ if i == layer_x(l, x::FM) => Dst::Fm(l),
                _ if i == layer_x(l, x::NOISE) => Dst::Noise(l),
                _ if i == layer_x(l, x::COLOR) => Dst::Color(l),
                _ => continue,
            };
            return Some(d);
        }
        None
    }

    /// Le reglage qu'elle mene.
    pub fn param(self) -> usize {
        match self {
            Dst::Level => p::LEVEL,
            Dst::Cutoff => p::CUTOFF,
            Dst::Env => p::ENV,
            Dst::Reso => p::RESO,
            Dst::Drive => p::DRIVE,
            Dst::Click => p::CLICK,
            Dst::LayerLevel(l) => layer_param(l, g::LEVEL),
            Dst::Shape(l) => layer_param(l, g::SHAPE),
            Dst::Position(l) => layer_param(l, g::POSITION),
            Dst::Warp(l) => layer_param(l, g::WARP),
            Dst::Pan(l) => layer_x(l, x::PAN),
            Dst::Pitch(l) => layer_x(l, x::PITCH_MOD),
            Dst::Fine(l) => layer_x(l, x::FINE),
            Dst::Fm(l) => layer_x(l, x::FM),
            Dst::Noise(l) => layer_x(l, x::NOISE),
            Dst::Color(l) => layer_x(l, x::COLOR),
        }
    }

    /// Une destination qui s'entend a l'echantillon (la hauteur, la FM,
    /// l'amplitude, la coupure) : la forme qui la mene se calcule toujours a
    /// l'echantillon. Les autres se contentent du rythme de controle quand la
    /// forme est lente.
    pub fn audio(self) -> bool {
        matches!(
            self,
            Dst::Level
                | Dst::LayerLevel(_)
                | Dst::Pan(_)
                | Dst::Pitch(_)
                | Dst::Fine(_)
                | Dst::Fm(_)
                | Dst::Cutoff
        )
    }
}

/// Un reglage que la modulation interne sait mener.
pub fn is_dst(i: usize) -> bool {
    Dst::of(i).is_some()
}

// ---------------------------------------------------------------------------
// La table

/// Ou une route va.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum To {
    /// Un reglage de CP Source (une [`Dst`]).
    Param(usize),
    /// La profondeur d'une autre route (son rang, 0..), plus haut que celle
    /// qui la mene.
    Route(usize),
}

/// Une route : un slot (0..16) vers sa cible, autour de son neutre.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Route {
    pub slot: usize,
    pub to: To,
    /// Le neutre : la valeur de la forme qui ne module rien (0 unipolaire,
    /// 0,5 bipolaire, ou la polarite propre du lien).
    pub center: f64,
}

/// La table de la modulation interne (voir le module).
#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    pub slots: [Option<Shape>; SLOTS],
    /// L'ampli dessine (aucun : la forme generee des reglages DAHDSR).
    pub amp: Option<Shape>,
    pub routes: [Option<Route>; ROUTES],
}

impl Default for Table {
    fn default() -> Table {
        Table {
            slots: std::array::from_fn(|_| None),
            amp: None,
            routes: [None; ROUTES],
        }
    }
}

/// La version du texte.
pub const VERSION: u32 = 1;
/// Le mot de tete.
pub const HEADER: &str = "cpsrcmod";

impl Table {
    /// Aucune route, aucun ampli dessine.
    pub fn is_empty(&self) -> bool {
        self.amp.is_none() && self.routes.iter().all(Option::is_none)
    }

    /// Le texte de la table :
    ///
    /// ```text
    /// cpsrcmod 1
    /// slot 3
    /// cpshape 1
    /// ...
    /// end
    /// amp
    /// cpshape 1
    /// ...
    /// end
    /// route 1 3 p13 0.5
    /// route 2 4 r1 0
    /// ```
    ///
    /// Un slot et une route se numerotent de 1 ; la cible d'une route est
    /// `p<reglage>` ou `r<route>`.
    pub fn to_text(&self) -> String {
        let mut s = format!("{HEADER} {VERSION}\n");
        for (i, sh) in self.slots.iter().enumerate() {
            if let Some(sh) = sh {
                s.push_str(&format!("slot {}\n", i + 1));
                s.push_str(&sh.to_text());
                s.push_str("end\n");
            }
        }
        if let Some(a) = &self.amp {
            s.push_str("amp\n");
            s.push_str(&a.to_text());
            s.push_str("end\n");
        }
        for (k, r) in self.routes.iter().enumerate() {
            if let Some(r) = r {
                let to = match r.to {
                    To::Param(i) => format!("p{i}"),
                    To::Route(j) => format!("r{}", j + 1),
                };
                s.push_str(&format!(
                    "route {} {} {to} {}\n",
                    k + 1,
                    r.slot + 1,
                    r.center
                ));
            }
        }
        s
    }

    /// Relue et VALIDEE (hors du fil audio : elle alloue) ; rien sans la
    /// tete. Une route qui vise un reglage que la modulation ne mene pas, un
    /// slot sans forme, une route de rang plus bas ou absente, s'oublie
    /// (une route qui la menait aussi). Une ligne inconnue est ignoree.
    pub fn from_text(text: &str) -> Option<Table> {
        let mut lines = text.lines().map(str::trim);
        let head = lines.next()?;
        let (h, v) = head.split_once(' ')?;
        if h != HEADER || v.trim().parse::<u32>().ok()? < 1 {
            return None;
        }
        let mut t = Table::default();
        let mut block: Option<(Option<usize>, String)> = None;
        for line in lines {
            if let Some((slot, buf)) = block.as_mut() {
                if line == "end" {
                    let sh = Shape::from_text(buf);
                    match *slot {
                        Some(i) => t.slots[i] = sh,
                        None => t.amp = sh,
                    }
                    block = None;
                } else {
                    buf.push_str(line);
                    buf.push('\n');
                }
                continue;
            }
            let mut w = line.split_whitespace();
            match w.next() {
                Some("slot") => {
                    if let Some(i) = w
                        .next()
                        .and_then(|v| v.parse::<usize>().ok())
                        .filter(|i| (1..=SLOTS).contains(i))
                    {
                        block = Some((Some(i - 1), String::new()));
                    }
                }
                Some("amp") => block = Some((None, String::new())),
                Some("route") => {
                    let k = w.next().and_then(|v| v.parse::<usize>().ok());
                    let sl = w.next().and_then(|v| v.parse::<usize>().ok());
                    let to = w.next().and_then(|v| {
                        let n = v.get(1..)?.parse::<usize>().ok()?;
                        match v.as_bytes().first()? {
                            b'p' => Some(To::Param(n)),
                            b'r' => n.checked_sub(1).map(To::Route),
                            _ => None,
                        }
                    });
                    let c = w
                        .next()
                        .and_then(|v| v.parse::<f64>().ok())
                        .filter(|c| c.is_finite());
                    if let (Some(k), Some(sl), Some(to), Some(c)) = (k, sl, to, c)
                        && (1..=ROUTES).contains(&k)
                        && (1..=SLOTS).contains(&sl)
                    {
                        t.routes[k - 1] = Some(Route {
                            slot: sl - 1,
                            to,
                            center: c.clamp(0.0, 1.0),
                        });
                    }
                }
                _ => {}
            }
        }
        t.validate();
        Some(t)
    }

    /// Les routes qui ne tiennent pas s'oublient (de la plus haute a la plus
    /// basse : une route qui en mene une oubliee l'est aussi). Les formes
    /// sont validees ; l'ampli dessine ne boucle pas (une forme qui tourne
    /// devient SUSTAIN) et ne sort jamais bipolaire.
    pub fn validate(&mut self) {
        for k in (0..ROUTES).rev() {
            let Some(r) = self.routes[k] else { continue };
            let ok = r.slot < SLOTS
                && self.slots[r.slot].is_some()
                && match r.to {
                    To::Param(i) => is_dst(i),
                    To::Route(j) => j > k && j < ROUTES && self.routes[j].is_some(),
                };
            if !ok {
                self.routes[k] = None;
            }
        }
        for sh in self.slots.iter_mut().flatten() {
            sh.validate();
        }
        if let Some(a) = self.amp.as_mut() {
            if a.mode.loops() {
                a.mode = cp_shape::Mode::Sustain;
            }
            a.bipolar = false;
            a.amount = 1.0;
            a.validate();
        }
    }

    /// Les routes qui menent ce reglage, directement.
    pub fn routes_to(&self, i: usize) -> impl Iterator<Item = (usize, &Route)> {
        self.routes
            .iter()
            .enumerate()
            .filter_map(move |(k, r)| r.as_ref().filter(|r| r.to == To::Param(i)).map(|r| (k, r)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cp_shape::{Mode, Preset};

    #[test]
    fn every_destination_maps_back_to_its_param() {
        let all = Dst::all();
        assert_eq!(all.len(), 6 + 10 * LAYERS);
        for d in all {
            assert_eq!(Dst::of(d.param()), Some(d));
            assert!(crate::is_modulable(d.param()));
            assert_eq!(crate::link_target(d.param()), d.param());
        }
        // Les listes, les interrupteurs, les temps : a REAPER.
        for i in [
            p::MODE,
            p::TRIGGER,
            p::ATTACK,
            p::SUSTAIN,
            p::FILTER_TYPE,
            p::GLIDE,
        ] {
            assert!(!is_dst(i), "{i}");
        }
        assert!(Dst::Cutoff.audio() && !Dst::Shape(0).audio());
    }

    #[test]
    fn the_table_round_trips_and_drops_what_does_not_hold() {
        let mut t = Table::default();
        t.slots[2] = Some(Preset::Sine.shape());
        let mut env = Preset::Adsr.shape();
        env.ms = 750.0;
        t.slots[5] = Some(env);
        t.amp = Some(Preset::Pluck.shape());
        t.routes[0] = Some(Route {
            slot: 2,
            to: To::Route(3),
            center: 0.5,
        });
        t.routes[3] = Some(Route {
            slot: 5,
            to: To::Param(p::CUTOFF),
            center: 0.0,
        });
        let back = Table::from_text(&t.to_text()).unwrap();
        assert_eq!(back, t);
        // Une route vers un reglage que la modulation ne mene pas, vers un
        // slot vide, vers une route plus basse : oubliees, et ce qui les
        // menait avec.
        let mut bad = t.clone();
        bad.routes[3] = Some(Route {
            slot: 5,
            to: To::Param(p::ATTACK),
            center: 0.0,
        });
        bad.routes[7] = Some(Route {
            slot: 9,
            to: To::Param(p::CUTOFF),
            center: 0.0,
        });
        bad.routes[8] = Some(Route {
            slot: 2,
            to: To::Route(1),
            center: 0.0,
        });
        let back = Table::from_text(&bad.to_text()).unwrap();
        assert!(back.routes.iter().all(Option::is_none), "{:?}", back.routes);
        assert!(Table::from_text("cpshape 1\n").is_none());
        // Un ampli qui tourne devient SUSTAIN.
        let lp = Table {
            amp: Some(Preset::Sine.shape()),
            ..Table::default()
        };
        let back = Table::from_text(&lp.to_text()).unwrap();
        let a = back.amp.unwrap();
        assert_eq!((a.mode, a.bipolar), (Mode::Sustain, false));
        assert_eq!(depth_of(depth_value(-0.7)), -0.7);
        assert_eq!(depth_value(0.0), 0.5);
        assert_eq!(route_of(DEPTH0 + 31), Some(31));
        assert_eq!(route_of(MAILBOX), None);
    }
}
