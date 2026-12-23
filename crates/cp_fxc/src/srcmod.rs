//! LA TABLE DE LA MODULATION INTERNE de CP Source, faite du plan (pur) : les
//! routes internes du plan ([`crate::links::Plan::internal`]), les formes
//! qu'elles lisent telles qu'elles jouent dans le JSFX de la piste, l'ampli
//! dessine s'il y en a un. Le module l'ecrit dans CP Source (la boite « Mod
//! Table », une profondeur par route) et garde son texte dans la piste
//! ([`TRACK_KEY`]) : une forme d'un global changee sur une autre piste s'y
//! recopie ([`patch_shape`]) sans refaire son plan.
//!
//! CE QUI EST INTERNE, CE QUI RESTE A REAPER (la cadence des blocs) :
//! - interne, a l'echantillon : une forme (301..316, locale ou copie d'un
//!   global) vers un reglage de CP Source que la modulation interne mene
//!   (`cp_source::modu::Dst` : niveaux, balance, hauteur, FM, coupure,
//!   forme, position, gauchissement, bruit, couleur, enveloppe du filtre,
//!   resonance, saturation, clic), et les formes qui menent sa profondeur ;
//! - a REAPER : toute autre source (NOTE, VEL, RAND, OCT, le sequenceur, les
//!   macros, le pad, les LFO d'avant), une forme dont un reglage est mene par
//!   un lien (sa copie interne ne l'entendrait pas), une forme vers un autre
//!   effet ou vers un reglage de CP Source hors de cette liste (les listes,
//!   les interrupteurs, les temps de l'ampli, l'unisson, les grains), et un
//!   reglage ou roule le pad ;
//! - au-dela de 32 routes internes sur une piste : les suivantes ne jouent
//!   pas ([`Built::full`], le module le dit).

use cp_shape::Shape;
use cp_source::modu::{self, ROUTES, Route, Table, To};

use crate::links::IRoute;

/// La cle de la piste ou le module garde le texte de la table ecrite.
pub const TRACK_KEY: &str = "CPS_SRCMOD";
/// La cle de la piste ou le module garde l'ampli dessine (le texte d'une
/// forme).
pub const AMP_KEY: &str = "CPS_SRCAMP";

/// Ce qu'il faut ecrire dans CP Source.
#[derive(Clone, Debug, PartialEq)]
pub struct Built {
    pub table: Table,
    /// La valeur de chaque reglage « Depth k » (0,5 : aucune).
    pub depths: [f64; ROUTES],
    /// Des routes internes n'ont pas eu de place.
    pub full: bool,
}

/// LA TABLE des routes internes vers l'effet `fx`. `shape(n)` : la forme du
/// slot `n` (1..16) telle qu'elle joue (aucune : un slot eteint, ses routes
/// ne jouent pas). Une route menee passe avant celles qui la menent dans le
/// plan ; dans la table, l'ordre s'inverse (une route mene toujours une route
/// de rang plus haut).
pub fn build(
    routes: &[IRoute],
    fx: usize,
    shape: &dyn Fn(usize) -> Option<Shape>,
    amp: Option<&Shape>,
) -> Built {
    let mine: Vec<(usize, &IRoute)> = routes
        .iter()
        .enumerate()
        .filter(|(_, r)| r.fx == fx)
        .collect();
    let m = mine.len().min(ROUTES);
    let mut t = Table {
        amp: amp.cloned(),
        ..Table::default()
    };
    let mut depths = [0.5; ROUTES];
    // Le rang dans le plan -> le rang dans la table.
    let rank = |i: usize| {
        mine[..m]
            .iter()
            .position(|(j, _)| *j == i)
            .map(|q| m - 1 - q)
    };
    for (q, (_, r)) in mine[..m].iter().enumerate() {
        let k = m - 1 - q;
        let to = match r.parent {
            None => To::Param(r.param),
            Some(pi) => match rank(pi) {
                Some(j) => To::Route(j),
                None => continue,
            },
        };
        if !(1..=modu::SLOTS).contains(&r.slot) {
            continue;
        }
        if t.slots[r.slot - 1].is_none() {
            t.slots[r.slot - 1] = shape(r.slot);
        }
        t.routes[k] = Some(Route {
            slot: r.slot - 1,
            to,
            center: r.center,
        });
        depths[k] = modu::depth_value(r.depth);
    }
    t.validate();
    // Une route oubliee (un slot eteint) ne garde pas sa profondeur.
    for (k, d) in depths.iter_mut().enumerate() {
        if t.routes[k].is_none() {
            *d = 0.5;
        }
    }
    Built {
        table: t,
        depths,
        full: mine.len() > ROUTES,
    }
}

/// Une forme du slot `n` (1..16) a change (la copie d'un global, sur une
/// piste qui n'est pas montree) : le texte de la table qui la lit, avec la
/// nouvelle (aucun : la table ne la lit pas).
pub fn patch_shape(text: &str, n: usize, s: &Shape) -> Option<String> {
    let mut t = Table::from_text(text)?;
    let slot = t.slots.get_mut(n.checked_sub(1)?)?;
    if slot.is_none() || slot.as_ref() == Some(s) {
        return None;
    }
    *slot = Some(s.clone());
    t.validate();
    Some(t.to_text())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::links::{Chain, ChainFx, Ctx, LSrc, plan};
    use crate::model::{PState, Src, Track, pkey};
    use crate::slots::{Pol, fx_kind, shapes};
    use cp_shape::{Mode, Preset};
    use cp_source::{layer_x, p, x};

    fn fx(guid: &str, name: &str, n: usize) -> ChainFx {
        ChainFx {
            guid: guid.into(),
            name: name.into(),
            kind: Some(fx_kind(name)),
            nparams: n,
        }
    }

    /// Une piste de la WorkStation : le JSFX Notes (0), les formes (1), CP
    /// Source (2), le Mod Mix (3).
    fn chain() -> Chain {
        Chain {
            fx: vec![
                fx("{N}", "JS: FX Constellation - Notes", 46),
                fx("{H}", "JS: FX Constellation - Shapes", shapes::COUNT),
                fx("{S}", "CLAPi: CP Source (CP Studio)", cp_source::N_PARAMS),
                fx("{M}", "JS: FX Constellation - Mod Mix", 240),
            ],
        }
    }

    fn led(srcs: &[(i32, f64)]) -> PState {
        let mut ps = PState {
            sel: true,
            base: 0.4,
            range: 0.5,
            ..PState::default()
        };
        for (i, &(slot, d)) in srcs.iter().enumerate() {
            ps.add_source(slot).unwrap();
            if i == 0 {
                ps.range = d.abs();
                ps.inv = d < 0.0;
            } else {
                ps.srcs[i].depth = d;
            }
        }
        ps
    }

    fn lfo() -> Shape {
        let mut s = Preset::Sine.shape();
        s.sync = None;
        s.hz = 500.0;
        s
    }

    /// UN LIEN D'UNE FORME VERS CP SOURCE DEVIENT INTERNE : le lien de REAPER
    /// reste a profondeur nulle (il porte la base), la route va dans la
    /// table, sa profondeur dans « Depth 1 ». Retirer la source rend tout :
    /// plus de route, plus de lien (le module le relache, la valeur revient a
    /// sa base).
    #[test]
    fn a_shape_link_to_cp_source_becomes_internal_and_comes_back() {
        let c = chain();
        let cut = pkey("{S}", p::CUTOFF);
        let mut t = Track::default();
        t.params.insert(cut.clone(), led(&[(shapes::code(3), 0.6)]));
        let pl = plan(&t, &c, &Ctx::default());
        let l = pl
            .links
            .iter()
            .find(|l| l.fx == 2 && l.param == p::CUTOFF)
            .unwrap();
        assert_eq!(
            l.src,
            LSrc::Fx {
                fx: 1,
                param: shapes::out(3)
            }
        );
        assert_eq!((l.scale, l.offset, l.baseline), (0.0, 0.0, 0.4));
        assert_eq!(pl.internal.len(), 1);
        let r = &pl.internal[0];
        assert_eq!((r.fx, r.param, r.slot, r.parent), (2, p::CUTOFF, 3, None));
        assert!((r.depth - 0.6).abs() < 1e-12 && r.center == 0.5);
        assert!(pl.internal_keys.contains(&cut));
        let b = build(&pl.internal, 2, &|n| (n == 3).then(lfo), None);
        assert_eq!(
            b.table.routes[0],
            Some(Route {
                slot: 2,
                to: To::Param(p::CUTOFF),
                center: 0.5,
            })
        );
        assert_eq!(b.table.slots[2], Some(lfo()));
        assert!((modu::depth_of(b.depths[0]) - 0.6).abs() < 1e-12);
        assert!(b.depths[1..].iter().all(|&d| d == 0.5));
        // Sans la source : ni route ni lien.
        t.params.get_mut(&cut).unwrap().srcs.clear();
        let pl = plan(&t, &c, &Ctx::default());
        assert!(pl.internal.is_empty());
        assert!(!pl.links.iter().any(|l| l.fx == 2));
        let b = build(&pl.internal, 2, &|_| Some(lfo()), None);
        assert!(b.table.is_empty() && b.depths.iter().all(|&d| d == 0.5));
        // Un CP Source qui a la table mais pas les reglages venus apres
        // (REAPER pas encore relance) : la route reste interne.
        t.params.insert(cut.clone(), led(&[(shapes::code(3), 0.6)]));
        let mut old = chain();
        old.fx[2].nparams = modu::END;
        assert_eq!(plan(&t, &old, &Ctx::default()).internal.len(), 1);
        // Un CP Source d'avant la table : le lien reste a REAPER, entier.
        old.fx[2].nparams = modu::MAILBOX;
        let pl = plan(&t, &old, &Ctx::default());
        assert!(pl.internal.is_empty());
        let l = pl.links.iter().find(|l| l.fx == 2).unwrap();
        assert!((l.scale - 0.6).abs() < 1e-12);
    }

    /// Une forme et une source de note sur le meme reglage : la forme est
    /// interne, la note reste un lien de REAPER (la premiere source restante
    /// porte sa profondeur) ; une forme dont un reglage est mene reste a
    /// REAPER ; une forme vers un reglage que la modulation interne ne mene
    /// pas (une liste) aussi.
    #[test]
    fn only_shapes_to_internal_destinations_go_inside() {
        let c = chain();
        let fm = pkey("{S}", layer_x(0, x::FM));
        let mut t = Track::default();
        t.params
            .insert(fm.clone(), led(&[(shapes::code(1), 0.3), (232, -0.4)]));
        // Le filtre (une liste) : a REAPER.
        t.params
            .insert(pkey("{S}", p::FILTER_TYPE), led(&[(shapes::code(2), 0.5)]));
        // La forme 7, dont le montant suit le pad : a REAPER aussi (sa copie
        // dans CP Source n'entendrait pas le pad).
        t.params
            .insert(pkey("{S}", p::RESO), led(&[(shapes::code(7), 0.5)]));
        t.params.insert(
            pkey("{H}", shapes::p(7, cp_shape::jsfx::Field::Amount)),
            led(&[]),
        );
        // La forme 5, dont la vitesse est menee par la forme 6 : a REAPER.
        t.params
            .insert(pkey("{S}", p::DRIVE), led(&[(shapes::code(5), 0.5)]));
        t.params.insert(
            pkey("{H}", shapes::p(5, cp_shape::jsfx::Field::Rate)),
            led(&[(shapes::code(6), 0.2)]),
        );
        let pl = plan(&t, &c, &Ctx::default());
        assert_eq!(pl.internal.len(), 1);
        assert_eq!(pl.internal[0].slot, 1);
        let on = |param: usize| pl.links.iter().find(|l| l.fx == 2 && l.param == param);
        // La note seule, a sa profondeur, directement (pas de bus).
        let l = on(layer_x(0, x::FM)).unwrap();
        assert_eq!(l.src, LSrc::Fx { fx: 0, param: 1 });
        assert!((l.scale + 0.4).abs() < 1e-12, "{}", l.scale);
        assert!(on(p::FILTER_TYPE).unwrap().scale != 0.0);
        assert!(on(p::DRIVE).unwrap().scale != 0.0);
        assert!(on(p::RESO).unwrap().scale != 0.0);
    }

    /// Plusieurs formes, une profondeur menee par une autre forme : toutes
    /// internes ; dans la table, la route menee a un rang plus haut que
    /// celle qui la mene ; un bus borne les profondeurs a -1..1.
    #[test]
    fn several_shapes_and_a_depth_modulation_make_a_bus() {
        let c = chain();
        let lev = pkey("{S}", p::LEVEL);
        let mut ps = led(&[(shapes::code(1), 1.0), (shapes::code(2), -0.5)]);
        let mut dm = Src::new(shapes::code(4), 0.25);
        dm.pol = Some(Pol::Uni);
        ps.srcs[0].dmods.push(dm);
        let mut t = Track::default();
        t.pad.gesture_range = 1.5;
        t.params.insert(lev.clone(), ps);
        let pl = plan(&t, &c, &Ctx::default());
        assert_eq!(pl.internal.len(), 3);
        assert_eq!(pl.internal[1].parent, Some(0));
        // La premiere : 1 x 1,5 borne a 1 dans le bus.
        assert_eq!(pl.internal[0].depth, 1.0);
        assert!((pl.internal[1].depth - 0.375).abs() < 1e-12);
        assert!((pl.internal[2].depth + 0.75).abs() < 1e-12);
        assert_eq!(pl.internal[1].center, 0.0);
        let l = pl
            .links
            .iter()
            .find(|l| l.fx == 2 && l.param == p::LEVEL)
            .unwrap();
        assert_eq!(l.scale, 0.0);
        let b = build(&pl.internal, 2, &|_| Some(lfo()), None);
        // Le plan [A, dA, B] devient la table [B, dA, A] : dA mene A (rang 2).
        assert_eq!(b.table.routes[2].unwrap().to, To::Param(p::LEVEL));
        assert_eq!(b.table.routes[1].unwrap().to, To::Route(2));
        assert_eq!(b.table.routes[0].unwrap().to, To::Param(p::LEVEL));
        // Une forme eteinte : sa route ne joue pas, sa profondeur non plus.
        let b = build(&pl.internal, 2, &|n| (n != 4).then(lfo), None);
        assert!(b.table.routes[1].is_none() && b.depths[1] == 0.5);
        // Le texte relu est la meme table.
        assert_eq!(Table::from_text(&b.table.to_text()).unwrap(), b.table);
    }

    /// La copie d'un global changee sur une autre piste : sa table se recopie
    /// avec la nouvelle forme, rien si la table ne la lit pas.
    #[test]
    fn a_global_copy_patches_the_table_of_its_track() {
        let mut t = Table::default();
        t.slots[6] = Some(lfo());
        t.routes[0] = Some(Route {
            slot: 6,
            to: To::Param(p::CUTOFF),
            center: 0.5,
        });
        let text = t.to_text();
        let mut s2 = lfo();
        s2.hz = 7.0;
        let back = Table::from_text(&patch_shape(&text, 7, &s2).unwrap()).unwrap();
        assert_eq!(back.slots[6].as_ref().unwrap().hz, 7.0);
        assert!(patch_shape(&text, 3, &s2).is_none());
        assert!(patch_shape(&text, 7, &lfo()).is_none());
        // L'ampli dessine voyage avec la table.
        let mut a = Preset::Adsr.shape();
        a.mode = Mode::Sustain;
        let b = build(&[], 2, &|_| None, Some(&a));
        assert!(b.table.amp.is_some() && !b.table.is_empty());
    }

    /// L'AMPLI DESSINE DE LA BANDE AMP part dans la boite aux lettres : le
    /// texte de la table le porte tel quel, et CP Source, la table posee,
    /// fait jouer ce dessin (ses reglages en raccourcis : la forme de la
    /// bande).
    #[test]
    fn the_drawn_amp_of_the_band_reaches_cp_source() {
        use crate::srcamp::{self, Knobs, Tempo};
        use cp_source::{Engine, N_PARAMS, PARAMS};
        let mut vals = [0.0; N_PARAMS];
        for (i, v) in vals.iter_mut().enumerate() {
            *v = PARAMS[i].1;
        }
        // Le preset ADSR (un maintien), puis un point de plus dans la chute
        // (le geste de la bande).
        let pr = srcamp::preset("ADSR").unwrap();
        for st in srcamp::Stage::ALL {
            vals[st.param()] = pr.v[st as usize];
        }
        let k = Knobs::of(|i| vals[i]);
        let mut e = srcamp::shape(&k, None, Tempo::default());
        let sec = cp_shape::amp::sections(&e);
        let (a, b) = (e.points()[sec.decay.0].x, e.points()[sec.decay.1].x);
        e.add_point(0.5 * (a + b), 0.1).unwrap();
        let d = srcamp::normalize(&e);
        let built = build(&[], 2, &|_| None, Some(&d));
        let text = built.table.to_text();
        assert!(text.contains("amp\n"), "{text}");
        let back = Table::from_text(&text).unwrap();
        assert_eq!(back.amp.as_ref(), Some(&d));
        let mut eng = Engine::new(48000.0);
        eng.init_params(&vals);
        eng.set_mod_table(&back);
        let (mut l, mut r) = ([0f32; 16], [0f32; 16]);
        eng.process(&mut l, &mut r);
        let got = eng.amp_shape();
        let want = srcamp::shape(&k, Some(&d), Tempo::default());
        assert_eq!(got.len(), want.len());
        for (p, q) in got.points().iter().zip(want.points()) {
            assert!(
                (p.x - q.x).abs() < 1e-4 && (p.y - q.y).abs() < 1e-9,
                "{p:?} {q:?}"
            );
        }
    }
}
