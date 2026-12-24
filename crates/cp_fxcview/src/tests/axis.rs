//! Les huit axes de ROLL portent leur reglage (`axisui`) : tirer la
//! pastille, sa carte au clic droit ; planches `%TEMP%\cp_fxc_axis_*.png`.

use super::*;
use crate::axisui::ax;
use cp_fxc::roll::{AXES, Axis, AxisOp, Settings};
use cp_fxc::rollall::{self, Op};
use cp_fxc::rollkind::RollSets;

fn chip_of(a: Axis) -> Ctl {
    Ctl::RollAxis(AXES.iter().position(|x| *x == a).unwrap() as u8)
}

/// Le reglage que rend un geste, applique.
fn apply(act: Option<Act>, w: &World, s: &mut RollSets) -> bool {
    let Some(Act::Roll(op)) = act else {
        return false;
    };
    rollall::apply(&op, &mut w.t.clone(), s);
    true
}

#[test]
fn an_axis_is_set_on_its_own_button() {
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let mut s = RollSets::from(Settings::default());
    let mut bench = Bench::new(1500, 1000);
    let mut v = fx_view();
    v.show_panel("constellation");
    macro_rules! shot {
        ($n:expr) => {
            bench.shot(
                &mut v,
                &Data {
                    roll: &s,
                    ..data(&w, &p)
                },
                $n,
            )
        };
    }
    // Armes et a zero, R et MO se voient (un contour, le zero en orange).
    let kept = s.clone();
    s.set_dial(Axis::Ranges, 0.0, 0.0);
    s.arm(Axis::Mods, true);
    s.set_dial(Axis::Mods, 0.0, 0.0);
    shot!("axis_idle");
    s = kept;
    shot!("axis_chips");
    // Un clic arme (au lacher).
    let mo = rect(&v, &chip_of(Axis::Mods));
    assert_eq!(v.event(&down(mo.cx(), mo.cy(), Button::Left, none())), None);
    assert_eq!(
        v.event(&up(mo.cx(), mo.cy(), Button::Left, none())),
        Some(Act::Click(chip_of(Axis::Mods), none()))
    );
    // Tirer regle : la part de BY monte vers la droite, et rien ne bascule.
    let by = rect(&v, &chip_of(Axis::Bypass));
    v.event(&down(by.cx(), by.cy(), Button::Left, none()));
    v.event(&mv(by.cx() + 6.0, by.cy(), none()));
    let a = v.event(&mv(by.cx() + 6.0 + 48.0 * v.scale, by.cy(), none()));
    assert!(apply(a, &w, &mut s));
    assert!((s.bypass_pct - 0.6).abs() < 0.011, "{}", s.bypass_pct);
    let a = v.event(&up(by.cx() + 54.0, by.cy(), Button::Left, none()));
    assert_eq!(a, Some(Act::Changed));
    // P : la borne haute, jamais sous un parametre.
    let pr = rect(&v, &chip_of(Axis::Params));
    v.event(&down(pr.cx(), pr.cy(), Button::Left, none()));
    v.event(&mv(pr.cx() - 6.0, pr.cy(), none()));
    let a = v.event(&mv(pr.cx() - 900.0, pr.cy(), none()));
    assert!(apply(a, &w, &mut s));
    assert_eq!((s.random_min, s.random_max), (1, 1));
    v.event(&up(0.0, 0.0, Button::Left, none()));
    // N n'a rien a regler : la tirer ne rend rien.
    let n = rect(&v, &chip_of(Axis::Invert));
    v.event(&down(n.cx(), n.cy(), Button::Left, none()));
    v.event(&mv(n.cx() + 9.0, n.cy(), none()));
    assert_eq!(v.event(&mv(n.cx() + 90.0, n.cy(), none())), None);
    v.event(&up(n.cx() + 90.0, n.cy(), Button::Left, none()));
    // Le clic droit : la carte de MO, contre sa pastille.
    s = Settings::default().into();
    shot!("axis_chips2");
    v.event(&down(mo.cx(), mo.cy(), Button::Right, none()));
    v.event(&up(mo.cx(), mo.cy(), Button::Right, none()));
    AxisOp::Arm(Axis::Mods).apply(&mut s);
    shot!("axis_card_mods");
    let card = rect(&v, &Ctl::RollCard(true));
    assert!(card.y >= mo.bottom() && card.y - mo.bottom() < 12.0);
    let d = rect(&v, &Ctl::RollPop(ax::DIAL));
    let a = v.event(&down(d.x + d.w * 0.75, d.cy(), Button::Left, none()));
    assert!(apply(a, &w, &mut s));
    assert_eq!(s.mod_prob, 0.75);
    let a = v.event(&mv(d.x + d.w * 0.5, d.cy(), none()));
    assert!(apply(a, &w, &mut s));
    assert_eq!(s.mod_prob, 0.5);
    v.event(&up(d.x, d.cy(), Button::Left, none()));
    // Un double-clic : son defaut.
    let a = v.event(&Ev::Down {
        x: d.cx(),
        y: d.cy(),
        b: Button::Left,
        dbl: true,
        mods: none(),
    });
    assert_eq!(a, Some(Act::Roll(Op::Axis(AxisOp::Reset(Axis::Mods)))));
    v.event(&up(d.cx(), d.cy(), Button::Left, none()));
    // Ce qui se tire d'une forme neuve, la tirer tout de suite.
    let ph = rect(&v, &Ctl::RollPop(ax::SHAPE + 3));
    let a = v.event(&down(ph.cx(), ph.cy(), Button::Left, none()));
    assert!(apply(a, &w, &mut s));
    assert!(s.lfo_phase);
    v.event(&up(ph.cx(), ph.cy(), Button::Left, none()));
    let now = rect(&v, &Ctl::RollPop(ax::NOW));
    let a = v.event(&down(now.cx(), now.cy(), Button::Left, none()));
    assert_eq!(a, Some(Act::RollAxis(7)));
    v.event(&up(now.cx(), now.cy(), Button::Left, none()));
    assert!(v.roll.axis.is_none(), "la carte se ferme");
    // Le clic droit d'une autre pastille, la carte ouverte : la sienne. Un
    // appui ailleurs la ferme, sans rien toucher.
    for a in [Axis::Xy, Axis::Ranges] {
        shot!("axis_chips2");
        let r = rect(&v, &chip_of(a));
        v.event(&down(r.cx(), r.cy(), Button::Right, none()));
        v.event(&up(r.cx(), r.cy(), Button::Right, none()));
        shot!(&format!("axis_card_{}", a.key()));
        assert!(v.roll.axis.is_some());
    }
    let d = rect(&v, &Ctl::RollPop(ax::DIAL));
    let a = v.event(&down(d.x + d.w * 0.2, d.cy(), Button::Left, none()));
    assert!(apply(a, &w, &mut s));
    assert_eq!((s.range_min, s.range_max), (0.2, 1.0));
    v.event(&up(d.x, d.cy(), Button::Left, none()));
    let ro = rect(&v, &Ctl::Roll);
    let a = v.event(&down(ro.cx(), ro.cy(), Button::Left, none()));
    assert_eq!(a, Some(Act::Changed), "ROLL ne part pas");
    assert!(v.roll.axis.is_none());
    v.event(&up(ro.cx(), ro.cy(), Button::Left, none()));
}
