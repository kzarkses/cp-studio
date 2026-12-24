//! INIT, LE VRAI (2026-12-21) : la piste repart comme si la WorkStation y
//! arrivait pour la premiere fois. Ici, pur : ce que la piste oublie, ce
//! qu'elle garde, ce que CP Source, le sequenceur, le clavier et le bridge
//! recoivent. Le module l'applique dans REAPER en UN pas d'annulation
//! (`cp_module/src/fxc_init.rs`).
//!
//! | quoi | Init |
//! |---|---|
//! | le modele de la piste (parametres suivis, leurs liens et liens sur liens, le pad et ses modes, les noms des macros, le preset, le snapshot, les fondus A/B, les grains, ce que ROLL sait de chaque bouton) | celui d'une piste neuve (`Track::default`) |
//! | nos liens dans REAPER (ceux de CP Source a profondeur nulle, ceux des liens sur liens, ceux de la banque globale d'avant) | relaches, la valeur a sa base |
//! | les effets du pool de ROLL | retires |
//! | les effets DETACHED, les effets proteges (le kit, RS5K), le Sound Gen d'avant | gardes tels quels |
//! | les formes de la piste, ses sources de note, ses copies des globaux, la table des numeros d'avant | oubliees ([`CLEARED_KEYS`]) ; le JSFX Shapes part (refuse : ses slots s'eteignent, a leur forme neuve) |
//! | les formes globales du projet | jamais touchees (seule la copie de la piste part) |
//! | le JSFX Notes, le Mod Mix, la banque d'avant | retires : plus rien ne les demande (refuse : contournes ou remis) |
//! | le JSFX Keys | garde, ses curseurs a leur defaut ([`slider_writes`]) |
//! | CP Source | gardee (l'instrument) et allumee ; chaque reglage a son defaut ([`source_defaults`] : la couche A en sinus, B et C eteintes et en sinus, l'ampli ADSR) ; ses sons retires (`cp_source::mailbox::NONE`) ; l'ampli dessine oublie ; sa table de modulation vide, ses 32 profondeurs neutres ([`crate::srcmod::build`] d'un plan vide) |
//! | le sequenceur | garde et allume ; ses curseurs a leur defaut, un seul pattern ([`seq_reset_patterns`]) ; sa voie ouverte se ferme |
//! | le bridge | garde ; les macros a leur defaut, le pad au centre |
//! | les trois caracteres de ROLL (portee, intensite, axes, nombre, mode, effets neufs) | d'origine, Musical le present ; Ctrl+Z rend les siens |
//! | « Lock what I touched », ce que MO tire, les marques des effets | gardes : des habitudes, pas la piste |
//! | l'histoire de ROLL, les places et parametres montres de PATCH, le device choisi, les replis des effets retires | oublies ; Ctrl+Z les rend (le module les garde en memoire) |
//! | la vue : le modulateur choisi, les popovers, le grand editeur, le mode Map, la couche choisie de la Source ; une capture du pad armee | fermes (la couche : A) ; arretee |
//!
//! UN PAS D'ANNULATION : tout ce que la piste porte (ses cles `P_EXT`, sa
//! chaine, les etats des effets : les points des formes, les patterns du
//! sequenceur, le son et la table de CP Source) est dans l'etat que REAPER
//! annule. Les boites aux lettres ne sont qu'un passage : l'annulation
//! rend l'etat du plugin, qui garde son chemin et sa table.
//!
//! IDEMPOTENT : un Init refait ne change rien. Les ecritures ne portent que
//! ce qui differe (les fonctions d'ici ne rendent rien pour une piste deja
//! neuve), sauf les reglages de CP Source, tous recrits a leur defaut (un
//! plugin CLAP se relit en retard d'un bloc) : la meme valeur.

use crate::jsfx::Slider;
use crate::slots::{kbd, keys, notes, seq};
use crate::{mods, mods_old, srcamp, srcmod};

/// L'ecart sous lequel une valeur est deja la sienne.
const EPS: f64 = 1e-9;

/// LES CLES DE PISTE (`P_EXT`) QU'INIT VIDE :
/// - les modulateurs de la piste (ses formes, ses sources de note), sa table
///   global -> slot (ses copies des globaux), la table des numeros d'avant
///   vers les formes (plus aucune forme ne les tient) ;
/// - la liste et la table d'avant les formes (une migration qui attendait
///   n'a plus rien a reprendre) ;
/// - l'ampli dessine de CP Source et son preset de depart ;
/// - ce que la piste rangeait des effets internes retires (le sequenceur,
///   le JSFX Notes, le clavier) : un effet repose part de ses defauts ;
/// - le modele des liens de l'ancienne version (plus rien ne le lit).
///
/// GARDEES : `CPS_FXC` (l'etat, reecrit neuf), `CP_FXC_detached` (les
/// effets gardes), `CP_FXC_last` (elaguee des effets partis),
/// `CP_FXC_SG_PARK` (le Sound Gen converti, une archive que rien ne relit),
/// `CPS_SRCMOD` (le texte de la table que tient CP Source : refait avec
/// elle ; sans CP Source, vide).
pub const CLEARED_KEYS: [&str; 11] = [
    mods::TRACK_KEY,
    mods::MAP_KEY,
    mods::CODES_KEY,
    mods_old::TRACK_KEY,
    mods_old::MAP_KEY,
    srcmod::AMP_KEY,
    srcamp::PRESET_KEY,
    seq::PARK,
    notes::PARK,
    kbd::PARK,
    keys::ROUTES,
];

/// LES CLES QUI DISENT QU'UNE PISTE A UNE WORKSTATION, avec ses effets
/// ([`crate::links::Chain::has_ours`]) : son etat (celui d'une piste neuve
/// compte : « Effects » l'ecrit, Init aussi), ses effets hors de ROLL, et
/// tout ce qu'Init vide. Pas `CP_FXC_last` (coller un effet en fin de chaine
/// se fait sur n'importe quelle piste).
pub fn work_keys() -> impl Iterator<Item = &'static str> {
    [keys::STATE, keys::DETACHED]
        .into_iter()
        .chain(CLEARED_KEYS)
}

/// CP SOURCE A SA NAISSANCE : chaque reglage que son etat garde, et HOLD,
/// a son defaut (`cp_source::PARAMS`). Ni les boites aux lettres (les sons
/// partent par la leur), ni les sorties, ni la table et ses profondeurs
/// (refaites du plan, vide).
pub fn source_defaults() -> Vec<(usize, f64)> {
    (0..cp_source::N_PARAMS)
        .filter(|&i| cp_source::is_saved(i) || cp_source::is_gesture(i))
        .map(|i| (i, cp_source::PARAMS[i].1))
        .collect()
}

/// Ceux de [`source_defaults`] qui different de maintenant (`cur`) : rien
/// pour une Source deja neuve.
pub fn source_writes(cur: &dyn Fn(usize) -> f64) -> Vec<(usize, f64)> {
    source_defaults()
        .into_iter()
        .filter(|&(i, d)| (cur(i) - d).abs() > EPS)
        .collect()
}

/// Les curseurs d'un JSFX a leur defaut (valeurs brutes) : ceux que `keep`
/// ne garde pas, et seulement ceux qui different (`cur` : la valeur brute
/// de maintenant, par indice de parametre).
pub fn slider_writes(
    sliders: &[Slider],
    keep: &dyn Fn(usize) -> bool,
    cur: &dyn Fn(usize) -> f64,
) -> Vec<(usize, f64)> {
    sliders
        .iter()
        .filter_map(|s| s.n.checked_sub(1).map(|p| (p, s.def)))
        .filter(|&(p, d)| !keep(p) && (cur(p) - d).abs() > EPS)
        .collect()
}

/// Le sequenceur a ses defauts : chaque curseur sauf les internes
/// ([`seq::INTERNAL`]).
pub fn seq_writes(sliders: &[Slider], cur: &dyn Fn(usize) -> f64) -> Vec<(usize, f64)> {
    slider_writes(sliders, &|p| seq::INTERNAL.contains(&p), cur)
}

/// Les patterns du sequenceur sont-ils a refaire (un autre pattern que le
/// premier, ou plus d'un de defini) ? Alors la demande « tout effacer »
/// ([`seq::OP_RESET`]) : les curseurs, eux, sont le pattern courant.
pub fn seq_reset_patterns(cur: f64, mask: f64) -> bool {
    cur.round() != 0.0 || mask.round() != 1.0
}

/// Les macros du bridge a leur defaut (les huit entrees, rien d'autre).
pub fn macro_writes(sliders: &[Slider], cur: &dyn Fn(usize) -> f64) -> Vec<(usize, f64)> {
    use crate::slots::bridge::MACRO_IN;
    slider_writes(sliders, &|p| !(MACRO_IN..MACRO_IN + 8).contains(&p), cur)
}

/// Les sources de note du JSFX Notes a leur defaut, s'il reste (une
/// automation le tient) : l'etendue, les quatre glisses.
pub fn notes_writes(cur: &dyn Fn(usize) -> f64) -> Vec<(usize, f64)> {
    notes::NOTE_SET_DEFAULTS
        .iter()
        .enumerate()
        .map(|(k, &d)| (notes::LO + k, d))
        .filter(|&(p, d)| (cur(p) - d).abs() > EPS)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::links::{Chain, ChainFx, Ctx, plan};
    use crate::migrate::CodeMap;
    use crate::model::{PState, Src, Track, pkey};
    use crate::mods::{SlotMap, TrackMods};
    use crate::rollall::Knob;
    use crate::slots::{FxKind, bridge};
    use crate::store;
    use cp_source::{LAYERS, Mode, g, layer_on, layer_param, mailbox, modu, p as sp};

    /// Les cles videes : chaque cle de piste des modulateurs, de l'ampli et
    /// des effets ranges, une fois ; jamais l'etat, les effets gardes ni les
    /// cles qu'Init garde.
    #[test]
    fn init_empties_the_per_track_keys_and_only_those() {
        for k in [
            "CPS_SHAPES",
            "CPS_SHAPEMAP",
            "CPS_SHAPE_FROM",
            "CPS_TMODS",
            "CPS_MODMAP",
            "CPS_SRCAMP",
            "CPS_SRCAMP_PRESET",
            "CP_FXC_SEQ_PARK",
            "CP_FXC_NOTES_PARK",
            "CP_FXC_KEYS_PARK",
            "FXC_ROUTES",
        ] {
            assert!(CLEARED_KEYS.contains(&k), "{k}");
        }
        let mut v = CLEARED_KEYS.to_vec();
        v.sort();
        v.dedup();
        assert_eq!(v.len(), CLEARED_KEYS.len(), "une cle en double");
        for k in [
            keys::STATE,
            keys::DETACHED,
            keys::LAST,
            keys::PIN,
            "CP_FXC_SG_PARK",
            srcmod::TRACK_KEY,
        ] {
            assert!(!CLEARED_KEYS.contains(&k), "{k}");
        }
    }

    /// Une cle videe se relit comme une piste neuve : aucune forme, aucune
    /// source de note, aucune copie d'un global, aucun numero d'avant,
    /// aucun ampli dessine.
    #[test]
    fn an_empty_key_reads_as_a_fresh_track() {
        assert!(TrackMods::from_text("").list.is_empty());
        assert!(!TrackMods::from_text("").wants_notes());
        assert!(SlotMap::from_text("").pairs.is_empty());
        assert_eq!(CodeMap::from_text("").map(202), 202);
        assert!(crate::mods_old::TrackMods::from_text("").list.is_empty());
        assert!(cp_shape::Shape::from_text("").is_none());
    }

    /// Le modele d'une piste neuve : rien de suivi, aucun lien, aucun
    /// reglage de ROLL par bouton, un pad au centre ; il s'ecrit et se
    /// relit tel quel.
    #[test]
    fn the_fresh_model_has_no_link_and_no_roll_setting() {
        let mut old = Track::default();
        let mut ps = PState {
            sel: true,
            ..PState::default()
        };
        let mut s = Src::new(301, 0.5);
        s.dmods.push(Src::new(302, 0.25));
        ps.srcs.push(s);
        old.params.insert(pkey("{SRC}", sp::CUTOFF), ps);
        old.rk.insert(
            crate::rollall::key::src(sp::DRIVE),
            Knob {
                lock: true,
                ..Knob::default()
            },
        );
        old.pad.x = 0.9;
        old.macro_names[0] = "Cut".into();
        old.preset = "Big".into();
        let fresh = Track::default();
        assert_ne!(old, fresh);
        let text = store::encode(&fresh);
        assert!(
            !text
                .lines()
                .any(|l| l.starts_with("p ") || l.starts_with("rk ") || l.starts_with("macro")),
            "{text}"
        );
        assert_eq!(store::decode(&text), Some(fresh.clone()));
        assert!(fresh.rk.is_empty() && fresh.params.is_empty());
        assert!(crate::mods::used_sources(&fresh).is_empty());
        assert_eq!((fresh.pad.x, fresh.pad.y), (0.5, 0.5));
    }

    fn fx(kind: FxKind, guid: &str, n: usize) -> ChainFx {
        ChainFx {
            guid: guid.into(),
            name: format!("{kind:?}"),
            kind: Some(kind),
            nparams: n,
        }
    }

    /// Le plan d'un modele neuf sur une chaine pleine : aucun lien, aucune
    /// route interne de CP Source ; le Mod Mix et le JSFX Notes ne servent
    /// plus (ils partent), rien ne manque (rien ne se pose).
    #[test]
    fn the_fresh_plan_releases_everything_and_wants_nothing() {
        let chain = Chain {
            fx: vec![
                fx(FxKind::Mix, "{MIX}", crate::slots::mix::COUNT),
                fx(FxKind::Keys, "{KEYS}", kbd::COUNT),
                fx(FxKind::Seq, "{SEQ}", 250),
                fx(FxKind::Notes, "{NOTES}", notes::COUNT),
                fx(FxKind::Shapes, "{SHAPES}", crate::slots::shapes::COUNT),
                fx(FxKind::Source, "{SRC}", cp_source::N_PARAMS),
                fx(FxKind::Bridge, "{BR}", bridge::COUNT),
            ],
        };
        let p = plan(&Track::default(), &chain, &Ctx::default());
        assert!(p.links.is_empty());
        assert!(p.internal.is_empty() && p.internal_keys.is_empty());
        assert!(p.mix_unused && p.notes_unused);
        assert!(!p.mix_missing && !p.notes_missing && !p.shapes_missing && !p.bank_missing);
        assert!(!p.wants_global);
    }

    /// LA TABLE DE CP SOURCE d'une piste neuve : aucune route, aucun ampli
    /// dessine (l'ADSR des boutons), chaque profondeur neutre.
    #[test]
    fn the_fresh_mod_table_is_empty_and_its_depths_neutral() {
        let b = srcmod::build(&[], 5, &|_| Some(cp_shape::Shape::default()), None);
        assert!(b.table.is_empty(), "{:?}", b.table);
        assert!(b.table.amp.is_none());
        assert!(!b.full);
        assert!(b.depths.iter().all(|&d| d == 0.5));
        assert_eq!(modu::depth_of(0.5), 0.0);
        // Son texte se relit vide (ce que le plugin recoit).
        let back = modu::Table::from_text(&b.table.to_text()).unwrap();
        assert!(back.is_empty());
    }

    /// LES DEFAUTS DE CP SOURCE : une Source deja neuve ne recoit rien ;
    /// une Source tournee partout recoit chaque reglage garde (et HOLD),
    /// jamais une boite aux lettres ni une sortie ; une fois ecrits, une
    /// couche sinus (A), B et C eteintes et sinus aussi, l'ampli ADSR, en
    /// notes.
    #[test]
    fn the_source_goes_back_to_its_defaults() {
        let d = cp_source::defaults();
        assert!(source_writes(&|i| d[i]).is_empty());
        assert_eq!(
            source_defaults().len(),
            source_writes(&|i| d[i] + 0.5).len()
        );
        let moved = |i: usize| 1.0 - d[i] * 0.5 + 0.013;
        let w = source_writes(&moved);
        for i in 0..cp_source::N_PARAMS {
            let wanted = cp_source::is_saved(i) || cp_source::is_gesture(i);
            assert_eq!(w.iter().any(|(k, _)| *k == i), wanted, "reglage {i}");
        }
        for &l in &mailbox::PARAMS {
            assert!(!w.iter().any(|(k, _)| *k == l));
        }
        for o in cp_source::OUTPUTS {
            assert!(!w.iter().any(|(k, _)| *k == o));
        }
        // Applique : la Source d'un projet neuf.
        let mut v: Vec<f64> = (0..cp_source::N_PARAMS).map(moved).collect();
        for (i, x) in &w {
            v[*i] = *x;
        }
        assert!(source_writes(&|i| v[i]).is_empty(), "idempotent");
        for l in 0..LAYERS {
            assert_eq!(Mode::of(v[layer_param(l, g::MODE)]), Mode::Osc, "{l}");
            assert_eq!(v[layer_param(l, g::SHAPE)], 0.0, "couche {l} en sinus");
            assert_eq!(v[layer_on(l)] >= 0.5, l == 0, "couche {l}");
        }
        assert_eq!(v[sp::HOLD], 0.0);
        assert_eq!(cp_source::enum_index(sp::TRIGGER, v[sp::TRIGGER]), Some(0));
        for st in crate::srcamp::Stage::ALL {
            let p = st.param();
            assert_eq!(v[p], cp_source::PARAMS[p].1, "ampli {p}");
        }
    }

    fn js(text: &str) -> Vec<Slider> {
        crate::jsfx::sliders(text)
    }

    /// Les curseurs d'un JSFX : ceux qui different reprennent leur defaut ;
    /// les internes du sequenceur ne bougent jamais ; deja a leur defaut,
    /// rien.
    #[test]
    fn sliders_go_back_to_their_defaults_but_the_internal_ones() {
        let mut text = String::from("desc:t\n");
        for n in 1..=256 {
            text.push_str(&format!("slider{n}:s{n}={}<0,1000,1>S{n}\n", n % 7));
        }
        let sl = js(&text);
        assert_eq!(sl.len(), 256);
        let def = |p: usize| ((p + 1) % 7) as f64;
        assert!(seq_writes(&sl, &def).is_empty());
        let moved = |p: usize| def(p) + 3.0;
        let w = seq_writes(&sl, &moved);
        assert_eq!(w.len(), 256 - seq::INTERNAL.len());
        assert!(
            w.iter()
                .all(|(p, v)| !seq::INTERNAL.contains(p) && *v == def(*p))
        );
        // Les macros du bridge : les huit entrees seulement.
        let w = macro_writes(&sl, &moved);
        let ps: Vec<usize> = w.iter().map(|(p, _)| *p).collect();
        assert_eq!(
            ps,
            (bridge::MACRO_IN..bridge::MACRO_IN + 8).collect::<Vec<_>>()
        );
    }

    /// Un seul pattern defini, le premier : rien a refaire ; un autre
    /// courant ou d'autres definis : la demande « tout effacer ».
    #[test]
    fn the_patterns_reset_only_when_needed() {
        assert!(!seq_reset_patterns(0.0, 1.0));
        assert!(seq_reset_patterns(3.0, 9.0));
        assert!(seq_reset_patterns(0.0, 3.0));
        assert!(seq_reset_patterns(2.0, 1.0));
    }

    /// Le JSFX Notes qui reste : son etendue et ses glisses a leur defaut.
    #[test]
    fn the_note_sources_go_back_to_their_defaults() {
        let d = |p: usize| match p {
            notes::LO => 24.0,
            notes::HI => 96.0,
            _ => 0.0,
        };
        assert!(notes_writes(&d).is_empty());
        let w = notes_writes(&|p| d(p) + 5.0);
        assert_eq!(w.len(), 6);
        assert_eq!(w[0], (notes::LO, 24.0));
        assert_eq!(w[1], (notes::HI, 96.0));
    }
}
