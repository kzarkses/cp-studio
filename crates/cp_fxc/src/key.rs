//! La cle : un effet maison qui ecoute une autre piste (le sidechain de la
//! Session, maquette validee `SideChain.dc.html`).
//!
//! Le contrat entre le son (`house_jsfx/CP_FC_Key.jsfx-inc`, importe par les
//! effets de [`targets`]) et l'ecran (la tranche de la Session) :
//!
//! - l'effet a deux entrees de plus, 3 et 4 : la piste ecoutee y arrive par
//!   un envoi ;
//! - SES CURSEURS SONT LES DERNIERS de l'effet, caches, dans l'ordre de
//!   [`Field`]. `Key Target` a 0 : l'effet n'ecoute rien et sonne au bit pres
//!   comme avant (un vieux projet ne change pas) ;
//! - ROLL, les listes de reglages et les liens n'y touchent jamais
//!   ([`is_key`]) ;
//! - le niveau de la piste ecoutee se rapporte a sa propre crete recente :
//!   un kick a -20 dB pousse autant qu'un kick a -6.

use crate::house::Kind;

/// Ce que la cle bouge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Aim {
    /// Un curseur de l'effet (rang du parametre).
    Param(usize),
    /// Le son de sortie : baisse de `Key Amount` x 30 dB, au plus fort.
    Volume,
    /// Les echos, la queue : la part traitee seule.
    Wet,
    /// Le gate s'ouvre quand l'autre piste sonne (son seuil l'ecoute, elle).
    Opens,
}

/// Une cible : son nom a l'ecran, ce qu'elle bouge, dans quel sens au depart.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    pub name: &'static str,
    pub aim: Aim,
    pub sign: f64,
}

const fn up(name: &'static str, p: usize) -> Target {
    Target {
        name,
        aim: Aim::Param(p),
        sign: 1.0,
    }
}

const fn down(name: &'static str, p: usize) -> Target {
    Target {
        name,
        aim: Aim::Param(p),
        sign: -1.0,
    }
}

const DUCK: Target = Target {
    name: "Volume",
    aim: Aim::Volume,
    sign: -1.0,
};

const fn wet(name: &'static str) -> Target {
    Target {
        name,
        aim: Aim::Wet,
        sign: -1.0,
    }
}

const OPENS: Target = Target {
    name: "Opens",
    aim: Aim::Opens,
    sign: 1.0,
};

/// Les cibles d'un effet, dans l'ordre de l'ecran ; la premiere est celle
/// d'un cable lache sur l'effet. Vide : il n'ecoute pas.
pub const fn targets(kind: Kind) -> &'static [Target] {
    match kind {
        Kind::Compressor => &[DUCK],
        Kind::Gate => &[OPENS, DUCK],
        Kind::Transient => const { &[up("Attack", 0), up("Sustain", 1), DUCK] },
        Kind::Filter => const { &[up("Cutoff", 0), up("Reso", 1), up("Drive", 3), DUCK] },
        Kind::Eq3 => const { &[up("Low", 0), up("Mid", 1), up("High", 2), DUCK] },
        Kind::Ladder => const { &[up("Cutoff", 0), up("Reso", 1), up("Drive", 2), DUCK] },
        Kind::NonlinFilter => const { &[up("Cutoff", 0), up("Reso", 1), up("Drive", 2), DUCK] },
        Kind::Tremolo => const { &[up("Depth", 2), up("Rate", 0), DUCK] },
        Kind::Delay => const { &[wet("Echoes"), up("Feedback", 2), up("Mix", 6), DUCK] },
        Kind::Reverb => const { &[wet("Tail"), up("Mix", 5), DUCK] },
        Kind::Distortion => const { &[up("Drive", 0), up("Tone", 3), up("Mix", 5), DUCK] },
        // Le curseur est en Hz : un coup le DESCEND, il ecrase le son.
        Kind::Bitcrusher => const { &[down("Rate", 1), up("Mix", 3), DUCK] },
        Kind::Shaper => const { &[up("Drive", 0), up("Tone", 3), up("Mix", 4), DUCK] },
        Kind::PhaseDist => const { &[up("Drive", 0), up("Tone", 1), up("Mix", 4), DUCK] },
        // Mix et Depth partent a 100 % : la premiere cible s'entend toujours.
        Kind::RingMod => const { &[up("Freq", 0), up("Mix", 4), DUCK] },
        Kind::TranceGate => const { &[up("Gate", 4), up("Depth", 7), DUCK] },
        Kind::Stutter => const { &[up("Chance", 0), up("Mix", 6), DUCK] },
        Kind::Granular => const { &[up("Mix", 6), up("Freeze", 0), wet("Grains"), DUCK] },
        Kind::Vowel => const { &[up("Vowel", 0), up("Mix", 3), DUCK] },
        _ => &[],
    }
}

/// L'effet sait-il ecouter une autre piste ?
pub const fn hears(kind: Kind) -> bool {
    !targets(kind).is_empty()
}

/// Les curseurs de la cle, dans l'ordre, A LA FIN de l'effet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    /// 0 : n'ecoute pas ; k : la cible k-1 de [`targets`].
    Target,
    /// -100..100 %, le sens de la cible en plus ; 100 % = toute la course,
    /// jamais au-dela des bouts du curseur. A l'envers (negative), `Volume` et
    /// `Wet` ne montent jamais au-dessus du reglage : le son attend en bas
    /// (1 - |intensite|) et l'autre piste l'ouvre ; `Opens` se ferme quand
    /// elle sonne.
    Amount,
    /// 0,1..100 ms (`:log`).
    Attack,
    /// 10..2000 ms (`:log`).
    Release,
    /// 0 tout, 1 le grave, 2 l'aigu.
    Band,
    /// 1 : la sortie fait entendre ce que l'effet ecoute. Jamais garde : le
    /// JSFX le remet a 0 au chargement.
    Listen,
    /// Sortie : ou en est la cle, 0..1 (un vu-metre).
    Level,
}

impl Field {
    pub const ALL: [Field; 7] = [
        Field::Target,
        Field::Amount,
        Field::Attack,
        Field::Release,
        Field::Band,
        Field::Listen,
        Field::Level,
    ];
    /// Le libelle de son curseur (sans le « - » qui le cache).
    pub const fn label(self) -> &'static str {
        match self {
            Field::Target => "Key Target",
            Field::Amount => "Key Amount (%)",
            Field::Attack => "Key Attack (ms)",
            Field::Release => "Key Release (ms)",
            Field::Band => "Key Band",
            Field::Listen => "Key Listen",
            Field::Level => "Key Level (meter)",
        }
    }
}

/// Le fichier que ces effets importent (`cp_module/src/house_jsfx`).
pub const FILE: &str = "CP_FC_Key.jsfx-inc";

/// Le son d'un effet donne a Scope (EQ 3, la prise des pistes).
pub const SCOPE_FILE: &str = "CP_FC_Scope.jsfx-inc";
pub const SCOPE_TEXT: &str = include_str!("../../cp_module/src/house_jsfx/CP_FC_Scope.jsfx-inc");
/// La fonction de REAPER (7.41) par laquelle un effet connait sa place.
pub const PLACEMENT: &str = "get_host_placement(sc_pos, sc_fl)";

/// Le texte d'un effet avec la cle et Scope DEDANS : REAPER seul sait ouvrir
/// un `import`, l'oreille hors ligne (`eelrun`) joue ce texte-la (la, un effet
/// n'a pas de place : Scope ne lui demande rien).
pub fn inline(text: &str) -> String {
    let scope = SCOPE_TEXT.replace(PLACEMENT, "-9");
    let parts = [
        (
            FILE,
            include_str!("../../cp_module/src/house_jsfx/CP_FC_Key.jsfx-inc"),
        ),
        (SCOPE_FILE, scope.as_str()),
    ];
    let mut out = text.to_string();
    for (file, part) in parts {
        let from = part.find("\n@init\n").map_or(0, |i| i + 7);
        if text.contains(&format!("\nimport {file}")) {
            out = out.replacen("\n@init\n", &format!("\n@init\n{}\n", &part[from..]), 1);
        }
    }
    out
}

/// Un curseur de la cle, a son libelle (d'un de NOS effets : « Key Listen »
/// est aussi un reglage de bien des compresseurs).
pub fn is_key(label: &str) -> bool {
    let l = label.trim_start_matches('-').trim();
    Field::ALL.iter().any(|f| f.label() == l)
}

/// Le rang (parametre REAPER) d'un curseur de la cle, lu dans le vrai texte
/// de l'effet ; aucun : il n'ecoute pas.
pub fn param(kind: Kind, f: Field) -> Option<usize> {
    kind.sliders().iter().position(|s| s.label == f.label())
}

/// Une liste de `had` valeurs est-elle celle d'un effet d'avant la cle, qui
/// en a `has` aujourd'hui (les trois que REAPER ajoute comprises) ?
pub const fn grown(had: usize, has: usize) -> bool {
    had >= 3 && had + Field::ALL.len() == has
}

/// Ou va la valeur `k` d'une telle liste : les curseurs gardent leur rang,
/// Bypass, Wet et Delta restent les trois derniers.
pub const fn moved(k: usize, had: usize, has: usize) -> usize {
    if has > had && k + 3 >= had {
        k + has - had
    } else {
        k
    }
}

/// L'intensite du depart pour cet effet (%), celle de la maquette.
pub const fn amount0(kind: Kind) -> f64 {
    match kind {
        Kind::Compressor => 70.0,
        Kind::Gate => 100.0,
        Kind::Delay | Kind::Reverb | Kind::Granular => 90.0,
        Kind::Filter | Kind::Ladder | Kind::NonlinFilter => 40.0,
        Kind::Eq3 => 50.0,
        // Toute la course de Freq fait douze octaves.
        Kind::RingMod => 35.0,
        _ => 60.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::house::ALL;
    use crate::jsfx::Shape;

    /// Chaque effet qui ecoute a les sept curseurs, caches, a la fin, dans
    /// l'ordre, et ses deux entrees ; les autres n'ont rien.
    #[test]
    fn every_listening_effect_ends_with_the_key() {
        let mut n = 0;
        for kind in ALL {
            let sl = kind.sliders();
            let t = kind.text();
            let has = |s: &str| t.lines().any(|l| l == s);
            let ears = has("in_pin:key left") && has("in_pin:key right");
            assert_eq!(ears, hears(kind), "{kind:?}");
            assert_eq!(has(&format!("import {FILE}")), hears(kind), "{kind:?}");
            if !hears(kind) {
                assert!(sl.iter().all(|s| !is_key(&s.label)), "{kind:?}");
                assert_eq!(param(kind, Field::Target), None);
                continue;
            }
            n += 1;
            let at = sl.len() - Field::ALL.len();
            for (i, f) in Field::ALL.iter().enumerate() {
                assert_eq!(param(kind, *f), Some(at + i), "{kind:?} {f:?}");
                assert!(has_hidden(t, at + i + 1), "{kind:?} {f:?}");
            }
            assert!(sl[..at].iter().all(|s| !is_key(&s.label)), "{kind:?}");
            let s = |f: Field| &sl[at + f as usize];
            assert_eq!(
                (s(Field::Target).def, s(Field::Target).hi),
                (0.0, targets(kind).len() as f64),
                "{kind:?}"
            );
            assert_eq!(s(Field::Amount).def, amount0(kind), "{kind:?}");
            assert_eq!((s(Field::Amount).lo, s(Field::Amount).hi), (-100.0, 100.0));
            assert_eq!(s(Field::Attack).shape, Shape::Log);
            assert_eq!((s(Field::Attack).lo, s(Field::Attack).hi), (0.1, 100.0));
            assert_eq!(s(Field::Release).shape, Shape::Log);
            assert_eq!((s(Field::Release).lo, s(Field::Release).hi), (10.0, 2000.0));
            assert_eq!(s(Field::Band).hi, 2.0);
            assert_eq!((s(Field::Listen).def, s(Field::Listen).hi), (0.0, 1.0));
            assert_eq!((s(Field::Level).lo, s(Field::Level).hi), (0.0, 1.0));
            // Volume finit la liste ; un reglage vise n'est jamais de la cle.
            assert_eq!(targets(kind).last().map(|t| t.aim), Some(Aim::Volume));
            for t in targets(kind) {
                if let Aim::Param(p) = t.aim {
                    assert!(p < at, "{kind:?} {}", t.name);
                }
            }
        }
        assert_eq!(n, 19);
    }

    fn has_hidden(text: &str, n: usize) -> bool {
        let head = format!("slider{n}:key_");
        text.lines()
            .any(|l| l.starts_with(&head) && l.contains(">-Key "))
    }

    #[test]
    fn a_list_from_before_the_key_keeps_its_places() {
        // Le Filter d'avant : cinq curseurs, Bypass, Wet, Delta.
        let has = crate::house::Kind::Filter.sliders().len() + 3;
        assert!(grown(8, has) && !grown(9, has) && !grown(has, has));
        assert_eq!(moved(4, 8, has), 4);
        assert_eq!(moved(5, 8, has), has - 3);
        assert_eq!(moved(7, 8, has), has - 1);
        assert_eq!(moved(7, has, has), 7);
    }

    #[test]
    fn the_key_goes_inside_the_effect_once() {
        let t = inline(crate::house::Kind::Filter.text());
        assert_eq!(t.matches("function key_block()").count(), 1);
        assert_eq!(t.matches("\n@init\n").count(), 1);
        let g = crate::house::Kind::Gain.text();
        assert_eq!(inline(g), g);
    }
}
