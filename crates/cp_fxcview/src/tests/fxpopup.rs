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

/// Les 32 notres et les tiers de la maquette, ses recents et ses favoris.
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
    let plus = rect(&v, &Ctl::AddFx(false));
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
