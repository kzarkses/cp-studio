//! Les devices maison hors de REAPER : chaque effet maison a son device
//! (boutons et affichage, faits de ses vrais curseurs), chaque affichage
//! reagit a ses reglages, les devices et les cartes des effets tiers
//! alternent dans l'ordre de la chaine, les boutons gardent tous leurs
//! gestes ; des planches (`%TEMP%\cp_fxc_house_*.png`) face a la maquette
//! (`HouseFx.dc.html`).

use super::*;
use crate::devdisp::{self, In};
use cp_fxc::house::{self, ALL, Kind};

/// La rangee d'un effet maison : ses curseurs (sans les vu-metres), leurs
/// defauts, ceux de `set` (rang, valeur en unites du JSFX) en plus.
pub(super) fn house_row(g: &str, kind: Kind, set: &[(usize, f64)]) -> FxRow {
    let params = kind
        .sliders()
        .iter()
        .enumerate()
        .filter(|(_, s)| !house::is_aside(&s.label))
        .map(|(i, s)| {
            let v = set
                .iter()
                .find(|(p, _)| *p == i)
                .map_or_else(|| kind.norm_default(i), |(_, x)| kind.norm(i, *x));
            ParamRow {
                key: pkey(g, i),
                index: i,
                name: s.label.clone(),
                live: v,
                text: String::new(),
                steps: 0,
            }
        })
        .collect();
    FxRow {
        guid: g.into(),
        name: format!("CP - {}", kind.spec().title),
        enabled: true,
        detached: false,
        pin: crate::Pin::No,
        params,
        hidden: 0,
        house: true,
        format: "JS".into(),
        meters: kind.meters().map(|i| (i, 0.0)).collect(),
        spec: None,
        tile: None,
        marks: None,
    }
}

pub(super) fn third_row(g: &str, name: &str, n: usize) -> FxRow {
    FxRow {
        guid: g.into(),
        name: name.into(),
        enabled: true,
        detached: false,
        pin: crate::Pin::No,
        params: (0..n)
            .map(|i| ParamRow {
                key: pkey(g, i),
                index: i,
                name: [
                    "Band 1 Freq",
                    "Band 1 Gain",
                    "Band 2 Freq",
                    "Band 2 Gain",
                    "Output",
                ][i % 5]
                    .into(),
                live: [0.3, 0.62, 0.55, 0.45, 0.5][i % 5],
                text: ["120 Hz", "+3.5 dB", "2.4 kHz", "-1.0 dB", "0.0 dB"][i % 5].into(),
                steps: 0,
            })
            .collect(),
        hidden: 0,
        house: false,
        format: "VST3".into(),
        meters: Vec::new(),
        spec: None,
        tile: None,
        marks: None,
    }
}

/// La chaine de la maquette : Filter, Distortion, Compressor, Pro-Q 3,
/// Trance Gate, Delay, Reverb (les reglages de la maquette).
fn mock_world() -> World {
    let mut w = world();
    w.t = Track::default();
    w.fx = vec![
        house_row("{FLT}", Kind::Filter, &[(0, 1000.0), (1, 20.0)]),
        house_row("{DST}", Kind::Distortion, &[(0, 12.0), (1, 2.0)]),
        house_row("{CMP}", Kind::Compressor, &[(0, -18.0), (1, 4.0)]),
        third_row("{PQ3}", "Pro-Q 3", 5),
        house_row("{TG}", Kind::TranceGate, &[(3, 0.42)]),
        house_row("{DLY}", Kind::Delay, &[(1, 4.0), (2, 40.0), (6, 35.0)]),
        house_row("{REV}", Kind::Reverb, &[]),
    ];
    // Le compresseur travaille : 6 dB de reduction, un niveau de -12 dB.
    w.fx[2].meters = vec![(7, -6.2), (8, -12.0), (9, 42.0)];
    // La coupure suit une forme ; Pro-Q 3 a un gain module.
    let mut ps = PState {
        sel: true,
        base: 0.55,
        ..PState::default()
    };
    ps.add_source(301).unwrap();
    ps.srcs[0].depth = 0.25;
    w.t.params.insert(pkey("{FLT}", 0), ps);
    let mut pq = PState {
        sel: true,
        base: 0.62,
        ..PState::default()
    };
    pq.add_source(302).unwrap();
    w.t.params.insert(pkey("{PQ3}", 1), pq);
    w
}

fn mock_chain(w: &World) -> cp_fxc::links::Chain {
    cp_fxc::links::Chain {
        fx: w
            .fx
            .iter()
            .map(|f| cp_fxc::links::ChainFx {
                guid: f.guid.clone(),
                name: if f.house {
                    format!("JS: {} (FX Constellation)", f.name)
                } else {
                    format!("VST3: {}", f.name)
                },
                kind: Some(fx_kind(&f.name)),
                nparams: f.params.len(),
            })
            .collect(),
    }
}

/// Une vue ou le panneau Effects tient tout le corps (la maquette).
fn fx_only() -> View {
    let mut v = View::new();
    let l = cp_ui::layout::Layout::from_text("tabs(fx)").unwrap();
    v.layout_class = 2;
    v.layout = l.clone();
    v.layouts = [l.clone(), l.clone(), l];
    v
}

#[test]
fn every_house_effect_has_its_device() {
    let th = Theme::dark(1.0);
    for kind in ALL {
        let mut w = world();
        w.fx = vec![house_row("{H}", kind, &[])];
        let p = plan(&w.t, &mock_chain(&w), &Ctx::default());
        let d = data(&w, &p);
        let mut v = fx_only();
        v.layout(&d, &th, 1440.0, 760.0);
        let sp = kind.spec();
        // Ses boutons : ceux de son device, sur les cles de ses curseurs,
        // nommes comme la maquette les nomme.
        for k in sp.knobs {
            let key = pkey("{H}", k.p);
            let it = v
                .items()
                .iter()
                .find(|i| i.ctl == Ctl::Knob(key.clone()))
                .unwrap_or_else(|| panic!("{kind:?} : pas de bouton {}", k.label));
            match &it.look {
                Look::Knob { label, size, .. } => {
                    assert_eq!(label, k.label, "{kind:?}");
                    assert!(*size > 32.0, "{kind:?} : un grand bouton");
                }
                l => panic!("{kind:?} : {l:?}"),
            }
        }
        // Son affichage, et aucune rangee de parametre.
        assert!(
            v.items().iter().any(|i| i.ctl == Ctl::DevBand("{H}".into())
                && matches!(i.look, Look::Device { small: false, .. })),
            "{kind:?} : son affichage"
        );
        assert!(
            !v.items().iter().any(|i| matches!(&i.ctl, Ctl::Sel(_))),
            "{kind:?} : pas de rangee"
        );
        // Sa tete : le nom sans « CP », sa famille.
        let texts: Vec<&str> = v
            .items()
            .iter()
            .filter_map(|i| match &i.look {
                Look::Text { s, .. } => Some(s.as_str()),
                _ => None,
            })
            .collect();
        assert!(texts.contains(&sp.band), "{kind:?}");
        assert!(texts.contains(&sp.cat.label()), "{kind:?}");
        assert!(!sp.band.contains("CP"), "{kind:?}");
    }
}

#[test]
fn every_display_reacts_to_each_of_its_knobs() {
    let tempo = cp_fxc::srcamp::Tempo::default();
    for kind in ALL {
        // Deux reglages au travail : chaque curseur un peu passe le milieu
        // de sa course, puis plus bas (un Tape Stop a 0 % ne voit pas sa
        // courbe, un peigne sans feedback pas son amortissement, un Stutter
        // dont les repetitions couvrent l'intervalle suivant pas sa
        // chance), les temps libres.
        let base_at = |b: f64| {
            let mut base: Vec<Option<f64>> = (0..devdisp::MAXP).map(|_| Some(b)).collect();
            for k in kind.spec().knobs {
                if let Some(q) = k.sync {
                    base[q] = Some(0.0);
                }
            }
            base
        };
        let bases = [base_at(0.62), base_at(0.3)];
        let base = bases[0].clone();
        let at = |p: usize, n: f64| {
            let mut x = base.clone();
            x[p] = Some(n);
            devdisp::panes(&In::of(kind, &x, tempo))
        };
        assert!(!devdisp::panes(&In::of(kind, &base, tempo)).is_empty());
        for k in kind.spec().knobs {
            // Le bouton parcourt sa course : l'affichage change (un Mix et
            // son complement donnent la meme amplitude a un retard :
            // plusieurs valeurs).
            let moves = bases.iter().any(|b| {
                let seen: Vec<_> = [0.05, 0.3, 0.55, 0.8, 0.97]
                    .iter()
                    .map(|n| {
                        let mut x = b.clone();
                        x[k.p] = Some(*n);
                        devdisp::panes(&In::of(kind, &x, tempo))
                    })
                    .collect();
                seen.iter().any(|x| *x != seen[0])
            });
            assert!(moves, "{kind:?} : l'affichage ne voit pas {}", k.label);
        }
        // Les cases de la queue aussi (sauf la reduction, lue au vu-metre).
        for row in kind.spec().tail {
            for t in *row {
                let p = match *t {
                    house::Tail::Seg { p, .. }
                    | house::Tail::Cycle { p, .. }
                    | house::Tail::Sync { p, .. }
                    | house::Tail::Bits { p, .. }
                    | house::Tail::Slider { p, .. } => p,
                    house::Tail::Gr => continue,
                };
                assert_ne!(at(p, 0.0), at(p, 1.0), "{kind:?} : la queue ({p})");
            }
        }
    }
}

#[test]
fn a_display_is_cached_until_a_value_moves() {
    let th = Theme::dark(1.0);
    let mut w = mock_world();
    let p = plan(&w.t, &mock_chain(&w), &Ctx::default());
    let mut v = fx_only();
    let look = |v: &View| {
        v.items()
            .iter()
            .find_map(|i| match (&i.ctl, &i.look) {
                (Ctl::DevBand(g), Look::Device { look, .. }) if g == "{DLY}" => Some(look.clone()),
                _ => None,
            })
            .unwrap()
    };
    v.layout(&data(&w, &p), &th, 1440.0, 760.0);
    let a = look(&v);
    v.layout(&data(&w, &p), &th, 1440.0, 760.0);
    assert!(
        std::sync::Arc::ptr_eq(&a, &look(&v)),
        "rien n'a bouge : le meme dessin"
    );
    // Le feedback tourne (une modulation, un geste) : refait.
    w.fx[5].params[2].live = 0.8;
    v.layout(&data(&w, &p), &th, 1440.0, 760.0);
    assert!(!std::sync::Arc::ptr_eq(&a, &look(&v)));
    // Une image qui ne change que ce bouton ne repeint que lui et
    // l'affichage.
    w.fx[5].params[2].live = 0.81;
    v.layout(&data(&w, &p), &th, 1440.0, 760.0);
    let dmg = v.damage().expect("une image partielle");
    let disp = rect(&v, &Ctl::DevBand("{DLY}".into()));
    let area: f32 = dmg.iter().map(|r| r.w * r.h).sum();
    assert!(area < 3.0 * disp.w * disp.h, "{dmg:?}");
}

#[test]
fn devices_and_cards_alternate_in_chain_order() {
    let th = Theme::dark(1.0);
    let w = mock_world();
    let p = plan(&w.t, &mock_chain(&w), &Ctx::default());
    let d = data(&w, &p);
    let mut v = fx_only();
    v.layout(&d, &th, 1440.0, 760.0);
    // L'ordre des en-tetes, de haut en bas.
    let mut heads: Vec<(f32, String)> = v
        .items()
        .iter()
        .filter_map(|i| match &i.ctl {
            Ctl::FxHead(g) => Some((i.r.y, g.clone())),
            _ => None,
        })
        .collect();
    heads.sort_by(|a, b| a.0.total_cmp(&b.0));
    heads.dedup_by(|a, b| a.1 == b.1);
    let order: Vec<&str> = heads.iter().map(|h| h.1.as_str()).collect();
    assert_eq!(
        order,
        vec!["{FLT}", "{DST}", "{CMP}", "{PQ3}", "{TG}", "{DLY}", "{REV}"]
    );
    // L'effet tiers garde sa carte : ses rangees, ses verbes.
    assert!(
        v.items()
            .iter()
            .any(|i| i.ctl == Ctl::Sel(pkey("{PQ3}", 1)))
    );
    assert!(
        v.items()
            .iter()
            .any(|i| i.ctl == Ctl::FxVerb("{PQ3}".into(), 0))
    );
    assert!(
        !v.items()
            .iter()
            .any(|i| i.ctl == Ctl::DevBand("{PQ3}".into()))
    );
    // Au bout, « + Effect » : le menu rapide.
    assert!(
        v.items()
            .iter()
            .any(|i| i.ctl == Ctl::AddFx && matches!(i.look, Look::Panel(build::Shade::Drop)))
    );
}

#[test]
fn device_knobs_keep_every_gesture() {
    let th = Theme::dark(1.0);
    let w = mock_world();
    let p = plan(&w.t, &mock_chain(&w), &Ctx::default());
    let d = data(&w, &p);
    let mut v = fx_only();
    v.layout(&d, &th, 1440.0, 760.0);
    let cut = Ctl::Knob(pkey("{FLT}", 0));
    let kr = rect(&v, &cut);
    // Les anneaux de la modulation.
    match v.items().iter().find(|i| i.ctl == cut).map(|i| &i.look) {
        Some(Look::Knob { rings, .. }) => assert_eq!(rings.len(), 1),
        l => panic!("{l:?}"),
    }
    // Tourner : une valeur, puis la fin du geste.
    let (x, y) = (kr.cx(), kr.cy());
    assert_eq!(v.event(&down(x, y, Button::Left, none())), None);
    let a = v.event(&mv(x, y - 30.0, none()));
    assert!(
        matches!(a, Some(Act::Value(ref c, _)) if *c == cut),
        "{a:?}"
    );
    assert_eq!(
        v.event(&up(x, y - 30.0, Button::Left, none())),
        Some(Act::End(cut.clone()))
    );
    // Le double-clic : le defaut.
    v.layout(&d, &th, 1440.0, 760.0);
    let dbl = Ev::Down {
        x,
        y,
        b: Button::Left,
        dbl: true,
        mods: none(),
    };
    assert_eq!(v.event(&dbl), Some(Act::Reset(cut.clone())));
    v.event(&up(x, y, Button::Left, none()));
    // Le clic droit : le menu commun a tous les boutons (ROLL partout :
    // lancer, verrouiller, la portee, puis moduler, suivre le pad X / Y,
    // remettre).
    assert_eq!(
        v.event(&down(x, y, Button::Right, none())),
        Some(Act::Changed)
    );
    v.event(&up(x, y, Button::Right, none()));
    assert!(v.roll_menu_key().is_some(), "le menu du bouton s'ouvre");
    v.event(&Ev::Key {
        vk: 0x1B,
        mods: none(),
        text: None,
    });
    // Une pastille lachee : la source le module.
    v.layout(&d, &th, 1440.0, 760.0);
    v.carry = Some((303, x, y));
    assert_eq!(
        v.event(&down(x, y, Button::Left, none())),
        Some(Act::Drop(303, cut.clone()))
    );
    v.event(&up(x, y, Button::Left, none()));
    // Une case de la queue pose sa valeur (puis la fin du geste) ; une
    // source lachee dessus module son parametre.
    v.layout(&d, &th, 1440.0, 760.0);
    let bp = Ctl::FxSet(pkey("{FLT}", 2), Kind::Filter.norm(2, 1.0));
    let br = rect(&v, &bp);
    v.event(&down(br.cx(), br.cy(), Button::Left, none()));
    assert_eq!(
        v.event(&up(br.cx(), br.cy(), Button::Left, none())),
        Some(Act::Value(Ctl::Knob(pkey("{FLT}", 2)), 1.0 / 3.0))
    );
    assert_eq!(
        v.take_pending(),
        vec![Act::End(Ctl::Knob(pkey("{FLT}", 2)))]
    );
    v.carry = Some((302, br.cx(), br.cy()));
    assert_eq!(
        v.event(&down(br.cx(), br.cy(), Button::Left, none())),
        Some(Act::Drop(302, Ctl::Knob(pkey("{FLT}", 2))))
    );
    v.event(&up(br.cx(), br.cy(), Button::Left, none()));
    // Contourner, retirer : les verbes de l'effet.
    v.layout(&d, &th, 1440.0, 760.0);
    for k in [1u8, 6] {
        let c = Ctl::FxVerb("{DLY}".into(), k);
        let r = rect(&v, &c);
        v.event(&down(r.cx(), r.cy(), Button::Left, none()));
        assert_eq!(
            v.event(&up(r.cx(), r.cy(), Button::Left, none())),
            Some(Act::Click(c, none()))
        );
    }
}

#[test]
fn the_grip_moves_a_device_in_the_chain() {
    let th = Theme::dark(1.0);
    let w = mock_world();
    let p = plan(&w.t, &mock_chain(&w), &Ctx::default());
    let d = data(&w, &p);
    let mut v = fx_only();
    v.layout(&d, &th, 1440.0, 760.0);
    let g = rect(&v, &Ctl::FxGrip("{DLY}".into()));
    let dst = rect(&v, &Ctl::FxGrip("{DST}".into()));
    v.event(&down(g.cx(), g.cy(), Button::Left, none()));
    // Tiree au-dessus de la Distortion : un trait la ou elle tomberait.
    let ty = dst.y - 4.0;
    v.event(&mv(g.cx(), ty, none()));
    v.layout(&d, &th, 1440.0, 760.0);
    assert!(v.dev.grip.is_some());
    assert_eq!(
        v.event(&up(g.cx(), ty, Button::Left, none())),
        Some(Act::ReorderFx("{DLY}".into(), Some("{DST}".into())))
    );
    assert!(v.dev.grip.is_none());
    // Lachee a sa place : rien ne bouge.
    v.layout(&d, &th, 1440.0, 760.0);
    v.event(&down(g.cx(), g.cy(), Button::Left, none()));
    v.event(&mv(g.cx(), g.cy() + 6.0, none()));
    assert_eq!(
        v.event(&up(g.cx(), g.cy() + 6.0, Button::Left, none())),
        Some(Act::Changed)
    );
}

/// L'en-tete d'un effet, un device ou une carte : le tirer le deplace, Ctrl
/// en pose une copie, Alt+clic le retire, Maj+clic le contourne.
/// Dans une colonne etroite (la sienne), une carte garde son de et sa
/// punaise, et rien n'y deborde.
#[test]
fn a_narrow_card_keeps_its_dice_and_its_pin() {
    let w = mock_world();
    let p = plan(&w.t, &mock_chain(&w), &Ctx::default());
    let d = data(&w, &p);
    let mut v = fx_only();
    let mut b = Bench::new(290, 620);
    b.shot(&mut v, &d, "fx_290");
    let card = rect(&v, &Ctl::FxHead("{PQ3}".into()));
    let mut last = card.x;
    for k in [7u8, 8, 1, 5] {
        let r = rect(&v, &Ctl::FxVerb("{PQ3}".into(), k));
        assert!(r.x >= last && r.right() <= 290.0, "{k} {r:?}");
        last = r.right();
    }
}

#[test]
fn an_effect_header_has_the_same_modifiers_everywhere() {
    let th = Theme::dark(1.0);
    let w = mock_world();
    let p = plan(&w.t, &mock_chain(&w), &Ctx::default());
    let d = data(&w, &p);
    let mut v = fx_only();
    let ctrl = Mods {
        ctrl: true,
        ..none()
    };
    let alt = Mods {
        alt: true,
        ..none()
    };
    let shift = Mods {
        shift: true,
        ..none()
    };
    // Un device, une carte (Pro-Q 3).
    for g in ["{DLY}", "{PQ3}"] {
        let head = Ctl::FxHead(g.into());
        for (m, want) in [
            (none(), head.clone()),
            (alt, Ctl::FxVerb(g.into(), 6)),
            (shift, Ctl::FxVerb(g.into(), 1)),
        ] {
            v.layout(&d, &th, 1440.0, 760.0);
            let r = rect(&v, &head);
            let (x, y) = (r.x + 40.0, r.y + 10.0);
            assert_eq!(v.hit(x, y), head, "{g}");
            v.event(&down(x, y, Button::Left, m));
            assert_eq!(
                v.event(&up(x, y, Button::Left, m)),
                Some(Act::Click(want, m))
            );
        }
        for (m, want) in [
            (none(), Act::ReorderFx(g.into(), Some("{DST}".into()))),
            (ctrl, Act::CopyFx(g.into(), Some("{DST}".into()))),
        ] {
            v.layout(&d, &th, 1440.0, 760.0);
            let r = rect(&v, &head);
            let ty = rect(&v, &Ctl::FxHead("{DST}".into())).y + 2.0;
            v.event(&down(r.x + 40.0, r.y + 10.0, Button::Left, m));
            v.event(&mv(r.x + 40.0, ty, m));
            assert_eq!(v.event(&up(r.x + 40.0, ty, Button::Left, m)), Some(want));
        }
    }
    // Le de et la punaise, sur les deux.
    for g in ["{DLY}", "{PQ3}"] {
        for k in [7u8, 8] {
            v.layout(&d, &th, 1440.0, 760.0);
            let c = Ctl::FxVerb(g.into(), k);
            let r = rect(&v, &c);
            v.event(&down(r.cx(), r.cy(), Button::Left, none()));
            assert_eq!(
                v.event(&up(r.cx(), r.cy(), Button::Left, none())),
                Some(Act::Click(c, none()))
            );
        }
    }
}

#[test]
fn a_device_folds_to_one_line_and_the_search_finds_its_knobs() {
    let th = Theme::dark(1.0);
    let w = mock_world();
    let p = plan(&w.t, &mock_chain(&w), &Ctx::default());
    let d = data(&w, &p);
    let mut v = fx_only();
    v.layout(&d, &th, 1440.0, 760.0);
    let open_h = rect(&v, &Ctl::FxHead("{DLY}".into())).h;
    // Un clic sur le nom : le module replie (comme une carte).
    let hr = rect(&v, &Ctl::FxHead("{DLY}".into()));
    v.event(&down(hr.x + 30.0, hr.y + 10.0, Button::Left, none()));
    assert_eq!(
        v.event(&up(hr.x + 30.0, hr.y + 10.0, Button::Left, none())),
        Some(Act::Click(Ctl::FxHead("{DLY}".into()), none()))
    );
    v.folded.insert("{DLY}".into());
    v.layout(&d, &th, 1440.0, 760.0);
    assert!(rect(&v, &Ctl::FxHead("{DLY}".into())).h < open_h / 2.0);
    assert!(
        !v.items()
            .iter()
            .any(|i| i.ctl == Ctl::Knob(pkey("{DLY}", 2)))
    );
    assert!(
        v.items()
            .iter()
            .any(|i| i.ctl == Ctl::DevBand("{DLY}".into())
                && matches!(i.look, Look::Device { small: true, .. }))
    );
    v.folded.clear();
    // La recherche : un device sans reponse se replie ; ses boutons qui ne
    // repondent pas s'estompent.
    v.search.set("cutoff");
    v.layout(&d, &th, 1440.0, 760.0);
    let dim = |v: &View, k: Ctl| match v.items().iter().find(|i| i.ctl == k).map(|i| &i.look) {
        Some(Look::Knob { dim, .. }) => Some(*dim),
        _ => None,
    };
    assert_eq!(dim(&v, Ctl::Knob(pkey("{FLT}", 0))), Some(false));
    assert_eq!(dim(&v, Ctl::Knob(pkey("{FLT}", 1))), Some(true));
    assert_eq!(dim(&v, Ctl::Knob(pkey("{DLY}", 2))), None, "replie");
}

#[test]
fn the_patch_inspector_shows_the_device() {
    let th = Theme::dark(1.0);
    let w = mock_world();
    let p = plan(&w.t, &mock_chain(&w), &Ctx::default());
    let d = data(&w, &p);
    let mut v = fx_view();
    v.patch.on = true;
    v.layout(&d, &th, 1500.0, 900.0);
    v.patch.sel = Some(crate::patch::Sel::Node("fx:{CMP}".into()));
    v.layout(&d, &th, 1500.0, 900.0);
    assert!(
        v.items()
            .iter()
            .any(|i| i.ctl == Ctl::DevBand("{CMP}".into()))
    );
    assert!(
        v.items()
            .iter()
            .any(|i| i.ctl == Ctl::Knob(pkey("{CMP}", 0)))
    );
    // Pas de poignee : l'inspecteur n'est pas la chaine.
    assert!(
        !v.items()
            .iter()
            .any(|i| i.ctl == Ctl::FxGrip("{CMP}".into()))
    );
    let mut b = Bench::new(1500, 900);
    b.shot(&mut v, &d, "house_patch");
    // Un effet tiers garde sa carte.
    v.patch.sel = Some(crate::patch::Sel::Node("fx:{PQ3}".into()));
    v.layout(&d, &th, 1500.0, 900.0);
    assert!(
        v.items()
            .iter()
            .any(|i| i.ctl == Ctl::Sel(pkey("{PQ3}", 0)))
    );
}

#[test]
fn boards_of_the_effects_panel() {
    let w = mock_world();
    let p = plan(&w.t, &mock_chain(&w), &Ctx::default());
    let d = data(&w, &p);
    // A la taille de la maquette, le panneau seul ; la Compressor choisie.
    let mut v = fx_only();
    v.dev.sel = Some("{CMP}".into());
    let mut b = Bench::new(1440, 760);
    b.shot(&mut v, &d, "house_mock");
    // A la taille de Cedric, la disposition de toujours.
    let mut v = fx_view();
    v.dev.sel = Some("{CMP}".into());
    let mut b = Bench::new(1786, 1310);
    b.shot(&mut v, &d, "house_his");
    // Plus etroit : la queue sous les boutons, puis empile.
    let mut v = fx_only();
    let mut b = Bench::new(820, 760);
    b.shot(&mut v, &d, "house_mid");
    let mut b = Bench::new(520, 900);
    b.shot(&mut v, &d, "house_narrow");
}

#[test]
fn boards_of_every_device() {
    // Tous, six par planche, a leurs reglages par defaut.
    for (n, chunk) in ALL.chunks(6).enumerate() {
        let mut w = mock_world();
        w.fx = chunk
            .iter()
            .enumerate()
            .map(|(i, k)| house_row(&format!("{{H{i}}}"), *k, &[]))
            .collect();
        w.fx.iter_mut()
            .filter(|f| f.name.contains("Compressor"))
            .for_each(|f| f.meters = vec![(7, -4.5), (8, -14.0), (9, 7.0)]);
        let p = plan(&w.t, &mock_chain(&w), &Ctx::default());
        let d = data(&w, &p);
        let mut v = fx_only();
        let mut b = Bench::new(1440, 760);
        b.shot(&mut v, &d, &format!("house_all{n}"));
    }
}

#[test]
fn boards_of_device_states() {
    let mut w = mock_world();
    // La Distortion contournee.
    w.fx[1].enabled = false;
    w.fx[2].detached = true;
    w.fx[2].pin = crate::Pin::Here;
    w.fx.last_mut().unwrap().pin = crate::Pin::Last;
    let p = plan(&w.t, &mock_chain(&w), &Ctx::default());
    let d = data(&w, &p);
    let th = Theme::dark(1.0);
    let mut v = fx_only();
    // Le Delay replie ; la Reverb tiree au-dessus du Compressor ; un de
    // eteint, deux punaises.
    v.folded.insert("{DLY}".into());
    v.layout(&d, &th, 1440.0, 760.0);
    let cmp = rect(&v, &Ctl::FxGrip("{CMP}".into()));
    v.dev.grip = Some(("{REV}".into(), cmp.y - 6.0));
    let mut b = Bench::new(1440, 760);
    b.shot(&mut v, &d, "house_states");
    // La recherche : « time ».
    v.dev.grip = None;
    v.folded.clear();
    v.search.set("time");
    b.shot(&mut v, &d, "house_search");
}

#[test]
fn a_device_out_of_sight_poses_only_its_place() {
    let th = Theme::dark(1.0);
    let mut w = mock_world();
    // Douze devices : les derniers sont sous le bas du panneau.
    w.fx = ALL[..12]
        .iter()
        .enumerate()
        .map(|(i, k)| house_row(&format!("{{H{i}}}"), *k, &[]))
        .collect();
    let p = plan(&w.t, &mock_chain(&w), &Ctx::default());
    let d = data(&w, &p);
    let mut v = fx_only();
    v.layout(&d, &th, 1440.0, 760.0);
    let last = "{H11}".to_string();
    // Ni affichage ni boutons (le module ne lit pas ses parametres a
    // l'image) ; son en-tete reste (un lacher trouve sa place).
    assert!(
        !v.items()
            .iter()
            .any(|i| i.ctl == Ctl::DevBand(last.clone()))
    );
    assert!(!v.items().iter().any(|i| i.ctl == Ctl::Knob(pkey(&last, 0))));
    assert!(v.items().iter().any(|i| i.ctl == Ctl::FxHead(last.clone())));
    // Le defilement l'amene : il se pose entier.
    v.scroll[0] = 10_000.0;
    v.layout(&d, &th, 1440.0, 760.0);
    v.layout(&d, &th, 1440.0, 760.0);
    assert!(
        v.items()
            .iter()
            .any(|i| i.ctl == Ctl::DevBand(last.clone()))
    );
    assert!(
        !v.items()
            .iter()
            .any(|i| i.ctl == Ctl::DevBand("{H0}".into()))
    );
}

#[test]
fn a_tail_slider_turns_its_parameter() {
    let th = Theme::dark(1.0);
    let w = mock_world();
    let p = plan(&w.t, &mock_chain(&w), &Ctx::default());
    let d = data(&w, &p);
    let mut v = fx_only();
    v.layout(&d, &th, 1440.0, 760.0);
    // WIDTH de la Reverb : un curseur horizontal sur son parametre.
    let k = Ctl::Knob(pkey("{REV}", 4));
    let r = rect(&v, &k);
    assert!(matches!(
        v.items().iter().find(|i| i.ctl == k).map(|i| &i.look),
        Some(Look::Slider { .. })
    ));
    v.event(&down(r.cx(), r.cy(), Button::Left, none()));
    let a = v.event(&mv(r.x + 4.0, r.cy(), none()));
    assert!(
        matches!(a, Some(Act::Value(ref c, x)) if *c == k && x < 0.95),
        "{a:?}"
    );
    assert_eq!(
        v.event(&up(r.x + 4.0, r.cy(), Button::Left, none())),
        Some(Act::End(k.clone()))
    );
    // Le clic droit : le menu de son parametre.
    v.layout(&d, &th, 1440.0, 760.0);
    assert_eq!(
        v.event(&down(r.cx(), r.cy(), Button::Right, none())),
        Some(Act::Menu(k, r.cx(), r.cy()))
    );
}

/// Ce que les quatre derniers effets dessinent est ce qu'ils font (les memes
/// chiffres que `cp_fxc/tests/effects.rs` mesure sur leur son).
#[test]
fn the_new_filters_draw_what_they_do() {
    let v = |x: &[f64]| {
        let mut v = [0.0; devdisp::MAXP];
        v[..x.len()].copy_from_slice(x);
        v
    };
    for (slope, poles) in [(6.0, 1.0), (12.0, 2.0), (18.0, 3.0), (24.0, 4.0)] {
        let l = |ty, f| devdisp::ladder_db(&v(&[1000.0, 0.0, 0.0, ty, slope, 0.0, 100.0]), f);
        assert!((l(0.0, 1000.0) + 3.01 * poles).abs() < 0.05, "{slope}");
        assert!(l(0.0, 30.0).abs() < 0.1 && l(0.0, 8000.0) < -17.0 * poles);
        assert!(l(2.0, 18000.0).abs() < 0.2 && l(2.0, 100.0) < -19.0 * poles);
    }
    let n = |ty, f| devdisp::nonlin_db(&v(&[1000.0, 30.0, 0.0, ty, 0.0, 100.0]), f);
    assert!(n(0.0, 30.0).abs() < 0.1 && n(0.0, 8000.0) < -30.0);
    assert!(n(2.0, 100.0) < -30.0 && n(3.0, 1000.0) < -40.0);
    // Au centre, chaque passe-tout retarde de 4 Pinch / pulsation.
    let d = |a, f| devdisp::disperser_ms(&v(&[1000.0, a, 2.0, 100.0]), f);
    let one = 8.0 / (std::f64::consts::TAU * 1000.0) * 1000.0;
    assert!((d(16.0, 1000.0) / (16.0 * one) - 1.0).abs() < 0.02);
    assert!(d(0.0, 1000.0).abs() < 1e-9 && d(16.0, 60.0) < 0.15 * d(16.0, 1000.0));
    // Six courbes, bornees, et qui passent par zero (sauf le redresseur).
    for m in 0..6 {
        let c = |x| devdisp::shaper_curve(x, f64::from(m));
        for i in -400..=400 {
            assert!(c(f64::from(i) * 0.05).abs() <= 1.0 + 1e-9, "forme {m}");
        }
        assert!(c(0.0).abs() < 1e-9 && c(0.6).abs() > 0.4, "forme {m}");
    }
}
