//! La barre du haut dans une vue etroite (ancree sur le cote).

use super::*;

/// De 360 pixels a l'ecran entier : tout est dedans, rien ne se chevauche.
#[test]
fn the_top_bar_never_spills_nor_overlaps() {
    let w = world();
    let p = plan(&w.t, &chain(), &Ctx::default());
    let cases: [(&str, Option<f64>); 3] = [
        ("Bass", None),
        ("A very long name for one track", None),
        ("Synth lead", Some(0.4)),
    ];
    for (track, morph) in cases {
        let mut d = data(&w, &p);
        d.track = Some(track);
        d.morph = morph;
        if track.len() > 12 {
            d.preset = "A very long name for a preset too";
            d.snapshot_label = "And one for its snapshot".into();
        }
        for scale in [1.0, 1.5] {
            let th = Theme::dark(scale);
            for width in (360..1900).step_by(9) {
                let mut v = View::new();
                v.layout(&d, &th, width as f32 * scale, 900.0 * scale);
                let bar = crate::build::ws_bars(&v, width as f32 * scale, 900.0 * scale).0;
                let on: Vec<(Ctl, R)> = (v.items().iter())
                    .filter(|i| i.ctl != Ctl::None && i.r.bottom() <= bar + 1.0)
                    .map(|i| (i.ctl.clone(), i.r))
                    .collect();
                assert!(on.len() >= 15, "{width} : {}", on.len());
                for (k, (c, r)) in on.iter().enumerate() {
                    let ok = r.x >= 0.0 && r.right() <= width as f32 * scale;
                    assert!(ok, "{track} {width} x{scale} : {c:?} {r:?}");
                    for (c2, q) in &on[k + 1..] {
                        let apart = r.right() <= q.x + 0.5
                            || q.right() <= r.x + 0.5
                            || r.bottom() <= q.y + 0.5
                            || q.bottom() <= r.y + 0.5;
                        assert!(apart, "{track} {width} x{scale} : {c:?} / {c2:?}");
                    }
                }
            }
        }
    }
    let mut d = data(&w, &p);
    d.track = Some("Synth lead");
    let mut b = Bench::new(400, 700);
    b.th = his_theme();
    b.shot(&mut View::new(), &d, "topbar_400");
    let mut b = Bench::new(700, 500);
    b.th = his_theme();
    b.shot(&mut View::new(), &d, "topbar_700");
}
