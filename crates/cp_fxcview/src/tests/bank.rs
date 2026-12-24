//! La liste des presets sur la WorkStation : des planches
//! (`%TEMP%\cp_fxc_bank*.png`), avec les vraies polices et les vrais sons
//! d'usine.

use super::*;
use cp_ui::pop::{BankAct, BankData, BankItem, Pop};

fn sounds(mine: &[&str]) -> BankData {
    let mut items: Vec<BankItem> = mine
        .iter()
        .map(|n| BankItem {
            name: n.to_string(),
            cat: 0,
        })
        .collect();
    items.extend(cp_fxc::factory::names().map(|n| BankItem {
        name: n.to_string(),
        cat: cp_fxc::factory::cat(n).unwrap() + 1,
    }));
    let act = |id, text: &str, on, head| BankAct {
        id,
        text: text.into(),
        on,
        head,
    };
    BankData {
        cats: std::iter::once("Mine")
            .chain(cp_fxc::factory::CATS)
            .map(String::from)
            .collect(),
        cur: items.iter().position(|i| i.name == "Hoover"),
        items,
        acts: vec![
            act(2, "Save", true, true),
            act(3, "Save as…", true, true),
            act(1, "Init…", true, false),
            act(6, "To a new track", true, false),
            act(4, "Rename…", false, false),
            act(5, "Delete…", false, false),
        ],
        cat: None,
    }
}

#[test]
fn the_preset_list_in_categories() {
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let d = data(&w, &p);
    let mine = [
        "Night Bass",
        "Glass Keys",
        "Rain",
        "Sub Two",
        "Old Tape",
        "Choir Dark",
        "Stab",
    ];
    for (name, bw, bh, cat) in [
        ("bank", 1100, 720, None),
        ("bank_bass", 1100, 720, Some(1)),
        ("bank_side", 396, 900, None),
        ("bank_low", 1100, 300, None),
    ] {
        let mut b = Bench::new(bw, bh);
        let mut v = fx_view();
        b.shot(&mut v, &d, &format!("{name}_under"));
        let at = rect(&v, &Ctl::PresetField);
        let data = BankData {
            cat,
            ..sounds(&mine)
        };
        v.open_pop(Pop::bank(1, data, at.x, at.bottom() + 4.0));
        b.shot(&mut v, &d, name);
        let c = v.pop.as_ref().unwrap().rects()[0];
        assert!(c.right() <= bw as f32 && c.bottom() <= bh as f32, "{name}");
        // La souris sur un nom.
        v.event(&Ev::Move {
            x: c.x + c.w * 0.45,
            y: c.y + 130.0f32.min(c.h * 0.6),
            mods: Default::default(),
        });
        b.shot(&mut v, &d, &format!("{name}_hot"));
    }
}
