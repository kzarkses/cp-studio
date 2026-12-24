//! Le menu rapide d'ajout d'effet sur la WorkStation : des planches
//! (`%TEMP%\cp_fxc_fxpopup*.png`) face a la maquette (`FxPopup.dc.html`),
//! avec les vraies polices.

use super::*;
use cp_ui::pop::{Glyph, Pop, QuickData, QuickGroup, QuickItem};

const FAMS: [&str; 9] = [
    "Dynamics",
    "Filter & EQ",
    "Modulation",
    "Delay & Reverb",
    "Distortion & Lo-fi",
    "Pitch & Frequency",
    "Rhythm & Glitch",
    "Stereo & Utility",
    "Texture",
];

/// Les caracteres de ROLL d'un des notres (la table mesuree).
fn ours_mask(n: &str) -> u8 {
    let k = cp_fxc::house::ALL
        .into_iter()
        .find(|k| k.spec().title == n || (n == "Vowel" && k.spec().title.starts_with(n)));
    cp_fxc::rollfx::mask(k.unwrap_or_else(|| panic!("{n}")))
}

/// Les notres et les tiers de la maquette, ses recents et ses favoris.
fn mock() -> QuickData {
    let ours: [(&str, u16); 32] = [
        ("Compressor", 0),
        ("Gate", 0),
        ("Limiter", 0),
        ("Transient Shaper", 0),
        ("Filter", 1),
        ("3-Band EQ", 1),
        ("Chorus", 2),
        ("Ensemble", 2),
        ("Flanger", 2),
        ("Phaser", 2),
        ("Tremolo", 2),
        ("Delay", 3),
        ("Reverb", 3),
        ("Bitcrusher", 4),
        ("Distortion", 4),
        ("Lo-Fi", 4),
        ("Phase Distortion", 4),
        ("Slew Limiter", 4),
        ("Frequency Shifter", 5),
        ("Pitch Shifter", 5),
        ("Ring Mod", 5),
        ("Reverser", 6),
        ("Stutter", 6),
        ("Tape Stop", 6),
        ("Trance Gate", 6),
        ("Gain", 7),
        ("Haas", 7),
        ("Stereo", 7),
        ("Comb Filter", 8),
        ("Granular", 8),
        ("Resonator", 8),
        ("Vowel", 8),
    ];
    let types = [
        "Instruments",
        "EQ",
        "Dynamics",
        "Delay & Reverb",
        "Pitch",
        "Distortion",
        "Utility",
    ];
    let third: [(&str, &str, usize, &str); 23] = [
        ("ReaSynth", "Cockos", 0, "VST"),
        ("ReaSamplOmatic5000", "Cockos", 0, "VST"),
        ("Vital", "Vital Audio", 0, "VST3"),
        ("Surge XT", "Surge Synth Team", 0, "CLAP"),
        ("Pro-Q 3", "FabFilter", 1, "VST3"),
        ("ReaEQ", "Cockos", 1, "VST"),
        ("Pro-C 2", "FabFilter", 2, "VST3"),
        ("Pro-L 2", "FabFilter", 2, "VST3"),
        ("ReaComp", "Cockos", 2, "VST"),
        ("ReaXcomp", "Cockos", 2, "VST"),
        ("ReaGate", "Cockos", 2, "VST"),
        ("ReaLimit", "Cockos", 2, "VST"),
        ("ReaDelay", "Cockos", 3, "VST"),
        ("ReaVerbate", "Cockos", 3, "VST"),
        ("ReaVerb", "Cockos", 3, "VST"),
        ("ValhallaSupermassive", "Valhalla DSP", 3, "VST3"),
        ("Pro-R", "FabFilter", 3, "VST3"),
        ("Timeless 3", "FabFilter", 3, "VST3"),
        ("ReaPitch", "Cockos", 4, "VST"),
        ("ReaTune", "Cockos", 4, "VST"),
        ("Saturn 2", "FabFilter", 5, "VST3"),
        ("ReaFIR", "Cockos", 6, "VST"),
        ("ReaControlMIDI", "Cockos", 6, "VST"),
    ];
    let mut vendors: Vec<&str> = third.iter().map(|t| t.1).collect();
    vendors.sort();
    vendors.dedup();
    let mut items: Vec<QuickItem> = ours
        .iter()
        .enumerate()
        .map(|(i, (n, f))| QuickItem {
            id: i as u32 + 1,
            name: n.to_string(),
            tag: FAMS[*f as usize].into(),
            fmt: String::new(),
            glyph: Glyph::FAMILIES[*f as usize],
            ours: true,
            group: *f,
            vendor: 0,
            fav: false,
            rolls: true,
            kinds: ours_mask(n),
            hears: false,
            hay: format!("{n} {}", FAMS[*f as usize]).to_lowercase(),
        })
        .collect();
    for (i, (n, v, t, f)) in third.iter().enumerate() {
        items.push(QuickItem {
            id: 100 + i as u32,
            name: n.to_string(),
            tag: v.to_string(),
            fmt: f.to_string(),
            glyph: if *t == 0 {
                Glyph::Instrument
            } else {
                Glyph::Plug
            },
            ours: false,
            group: *t as u16,
            vendor: vendors.iter().position(|x| x == v).unwrap() as u16,
            fav: false,
            rolls: true,
            kinds: cp_fxc::rollfx::THIRD,
            hears: false,
            hay: format!("{n} {v} {}", types[*t]).to_lowercase(),
        });
    }
    let at = |items: &[QuickItem], n: &str| items.iter().position(|it| it.name == n).unwrap();
    let recent = [
        "Filter",
        "Pro-Q 3",
        "Compressor",
        "Trance Gate",
        "ReaDelay",
        "Granular",
    ]
    .iter()
    .map(|n| at(&items, n))
    .collect();
    for n in ["Compressor", "Delay", "Pro-Q 3", "Trance Gate"] {
        let k = at(&items, n);
        items[k].fav = true;
    }
    QuickData {
        items,
        ours: FAMS
            .iter()
            .zip(Glyph::FAMILIES)
            .map(|(l, g)| QuickGroup {
                label: l.to_string(),
                glyph: g,
            })
            .collect(),
        types: types
            .iter()
            .map(|l| QuickGroup {
                label: l.to_string(),
                glyph: Glyph::of_category(l),
            })
            .collect(),
        vendors: vendors
            .iter()
            .map(|l| QuickGroup {
                label: l.to_string(),
                glyph: Glyph::Plug,
            })
            .collect(),
        recent,
        ours_first: true,
        by_vendor: false,
        size: None,
        batch: None,
    }
}

#[test]
fn the_quick_add_popup_as_on_the_mockup() {
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = data(&w, &p);
    let mut b = Bench::new(1100, 720);
    let mut v = fx_view();
    v.layout_class = 1;
    v.layout = v.layouts[1].clone();
    v.show_panel("fx");
    b.shot(&mut v, &d, "fxpopup_under");
    let plus = rect(&v, &Ctl::AddFx);
    v.open_pop(Pop::quick(0, mock(), plus.x + plus.w * 0.5, plus.bottom()));
    b.shot(&mut v, &d, "fxpopup");
    // La recherche : la meme rangee dans chaque section, surlignee.
    for c in "rea".chars() {
        v.char(c);
    }
    b.shot(&mut v, &d, "fxpopup_search");
    // Les tiers d'abord, par editeur, deplies.
    let mut d2 = mock();
    d2.ours_first = false;
    d2.by_vendor = true;
    v.open_pop(Pop::quick(0, d2, plus.x + plus.w * 0.5, plus.bottom()));
    b.shot(&mut v, &d, "fxpopup_third");
    // Rien ne repond.
    for c in "zzq".chars() {
        v.char(c);
    }
    b.shot(&mut v, &d, "fxpopup_empty");
    let pop = v.pop.as_mut().unwrap();
    assert!(pop.quick_rows().is_empty());
    // Aux couleurs de la maquette (fond #323232, accent #1abc98).
    let mut b = Bench::new(1100, 720);
    b.th.bg = cp_gfx::hex(0x323232);
    b.th.accent = cp_gfx::hex(0x1abc98);
    v.open_pop(Pop::quick(0, mock(), plus.x + plus.w * 0.5, plus.bottom()));
    b.shot(&mut v, &d, "fxpopup_mock");
}

// ---------------------------------------------------------------------------
// Les lots d'effets (la maquette `FxBatch.dc.html`)
// ---------------------------------------------------------------------------

/// Le lot de la maquette : quatre des notres, le premier garde.
fn lot() -> cp_ui::pop::QuickBatch {
    let tile =
        |uid: u32, name: &str, fam: usize, lock: bool, bars: [f32; 4]| cp_ui::pop::QuickTile {
            uid,
            name: name.into(),
            glyph: Glyph::FAMILIES[fam],
            ours: true,
            lock,
            bars: bars.to_vec(),
        };
    cp_ui::pop::QuickBatch {
        kind: 1,
        count: 4,
        knobs: true,
        tiles: vec![
            tile(1, "Distortion", 4, true, [0.7, 0.3, 0.9, 0.5]),
            tile(2, "Resonator", 8, false, [0.2, 0.6, 0.4, 0.8]),
            tile(3, "Chorus", 2, false, [0.5, 0.5, 0.3, 0.9]),
            tile(4, "Delay", 3, false, [0.9, 0.2, 0.6, 0.4]),
        ],
        at: Some(2),
        of: 3,
    }
}

/// La chaine : un tiers, puis les quatre tuiles.
fn chain_rows() -> Vec<FxRow> {
    use cp_fxc::house::Kind;
    let tile = |g: &str, k: Kind, lock: bool| FxRow {
        tile: Some(lock),
        ..super::device::house_row(g, k, &[])
    };
    vec![
        super::device::third_row("{Q}", "Pro-Q 3", 6),
        tile("{D}", Kind::Distortion, true),
        tile("{R}", Kind::Resonator, false),
        tile("{C}", Kind::Chorus, false),
        FxRow {
            tile: Some(false),
            ..super::device::third_row("{T}", "Timeless 3", 4)
        },
    ]
}

/// LES BOUTONS D'UN LOT : chacun de nos effets, tire cent fois, reste dans sa
/// portee sure, s'entend (son dosage), et change ; un effet tiers bavard n'a
/// que quelques boutons tires, jamais ses sorties.
#[test]
fn a_batch_draws_safe_knobs() {
    use crate::rollui::{batch_values, fx_safe};
    use cp_fxc::roll::{Rng, Settings};
    use cp_fxc::rollfx;
    use cp_fxc::rollkind::{KINDS, RollKind};
    let ctx = cp_fxc::rollall::Ctx::default();
    let mut rng = Rng::new(5);
    for roll in KINDS {
        let mut s = Settings::of(roll);
        // La portee de ROLL ne compte pas : le de du lot tire ses effets.
        s.set_area(cp_fxc::rollall::Area::Fx, false);
        for kind in cp_fxc::house::ALL {
            let r = super::device::house_row("{A}", kind, &[]);
            let title = kind.spec().title;
            let mut moved = false;
            for _ in 0..100 {
                let read = |p: usize| kind.norm_default(p);
                for (p, v) in batch_values(&r, &read, &s, &ctx, &mut rng) {
                    let row = r.params.iter().find(|x| x.index == p).expect("a row");
                    // En Musical, un effet pose expres garde sa portee juste.
                    let safe = match roll {
                        RollKind::Musical => rollfx::tuned(kind, p),
                        _ => fx_safe(roll, &r, row),
                    };
                    let (lo, hi) = safe.span().unwrap_or((0.0, 1.0));
                    assert!(
                        v >= lo.min(hi) - 1e-9 && v <= hi + 1e-9,
                        "{title} {} {v}: {lo}..{hi}",
                        row.name
                    );
                    if row.name.to_lowercase().starts_with("mix") && hi > 0.35 {
                        assert!(v > 0.349, "{title} mix {v}");
                    }
                    moved |= (v - read(p)).abs() > 0.02;
                }
            }
            assert!(moved, "{title} never changes");
        }
    }
    // Un egaliseur de 300 parametres, et ses sorties.
    let mut big = super::device::third_row("{B}", "VST3: Big EQ (X)", 300);
    for (i, n) in [(0, "Output Gain"), (1, "Bypass"), (2, "Wet")] {
        big.params[i].name = n.into();
    }
    for _ in 0..50 {
        let v = batch_values(&big, &|_| 0.5, &Settings::default(), &ctx, &mut rng);
        assert!((1..=8).contains(&v.len()), "{}", v.len());
        assert!(v.iter().all(|x| x.0 > 1), "{v:?}");
    }
}

#[test]
fn the_batches_as_on_the_mockup() {
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let rows = chain_rows();
    let d = Data {
        fx: &rows,
        batch: (Some(2), 3),
        ..data(&w, &p)
    };
    let mut b = Bench::new(1100, 900);
    let mut v = fx_view();
    v.layout_class = 1;
    v.layout = v.layouts[1].clone();
    v.show_panel("fx");
    b.shot(&mut v, &d, "fxbatch_chain");
    // Chaque tuile a son cadenas et son de ; l'effet d'avant, non.
    let has = |v: &View, c: &Ctl| v.items().iter().any(|i| i.ctl == *c);
    for g in ["{D}", "{R}", "{C}", "{T}"] {
        assert!(has(&v, &Ctl::BatchTile(g.into(), 0)), "{g}");
        assert!(has(&v, &Ctl::BatchTile(g.into(), 1)), "{g}");
    }
    assert!(!has(&v, &Ctl::BatchTile("{Q}".into(), 0)));
    let bar = [
        crate::batch::ROLL,
        crate::batch::PREV,
        crate::batch::NEXT,
        crate::batch::KEEP,
    ];
    for k in bar {
        assert!(has(&v, &Ctl::Batch(k)), "{k}");
    }
    // Aucun bouton de la barre ne passe sur un autre.
    let r: Vec<R> = bar.iter().map(|k| rect(&v, &Ctl::Batch(*k))).collect();
    for (i, a) in r.iter().enumerate() {
        assert!(
            r[i + 1..]
                .iter()
                .all(|c| a.right() <= c.x || c.right() <= a.x)
        );
        assert!(a.x >= rect(&v, &Ctl::Search).right());
    }
    // Repliees.
    for f in &rows {
        v.folded.insert(f.guid.clone());
    }
    b.shot(&mut v, &d, "fxbatch_folded");
    v.folded.clear();
    let plus = rect(&v, &Ctl::AddFx);
    let mut q = mock();
    q.batch = Some(lot());
    v.open_pop(Pop::quick(0, q.clone(), plus.x + plus.w * 0.5, 300.0));
    b.shot(&mut v, &d, "fxbatch_pop");
    // Aux couleurs de la maquette ; puis au depart, sans lot.
    let mut b = Bench::new(1100, 720);
    b.th.bg = cp_gfx::hex(0x323232);
    b.th.accent = cp_gfx::hex(0x1abc98);
    v.open_pop(Pop::quick(0, q.clone(), plus.x + plus.w * 0.5, 100.0));
    b.shot(&mut v, &d, "fxbatch_mock");
    q.batch = Some(cp_ui::pop::QuickBatch {
        count: 4,
        knobs: true,
        ..Default::default()
    });
    let d0 = data(&w, &p);
    v.open_pop(Pop::quick(0, q, plus.x + plus.w * 0.5, 100.0));
    b.shot(&mut v, &d0, "fxbatch_first");
}

/// La barre a toutes les largeurs : le de reste le dernier, rien ne se
/// recouvre, la recherche garde sa place.
#[test]
fn the_batch_bar_folds_before_the_search() {
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let rows = chain_rows();
    let d = Data {
        fx: &rows,
        batch: (Some(0), 1),
        ..data(&w, &p)
    };
    let mut seen = [false; 3];
    for wpx in [420, 500, 640, 800, 1000, 1500] {
        let mut b = Bench::new(wpx, 700);
        let mut v = fx_view();
        v.layout_class = 1;
        v.layout = v.layouts[1].clone();
        v.show_panel("fx");
        b.shot(&mut v, &d, &format!("fxbatch_{wpx}"));
        let at = |c: &Ctl| v.items().iter().find(|i| i.ctl == *c).map(|i| i.r);
        let Some(s) = at(&Ctl::Search) else { continue };
        let die = at(&Ctl::Batch(crate::batch::ROLL));
        let hist = at(&Ctl::Batch(crate::batch::PREV));
        let keep = at(&Ctl::Batch(crate::batch::KEEP));
        assert!(s.w >= 60.0);
        assert!(die.is_some() || hist.is_none(), "{wpx} : le de d'abord");
        seen = [
            seen[0] | die.is_some(),
            seen[1] | hist.is_some(),
            seen[2] | keep.is_some(),
        ];
    }
    assert_eq!(seen, [true; 3]);
}
