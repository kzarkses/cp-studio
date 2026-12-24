//! Les motifs de base d'une voie (`seqpats`) : l'escalier, la carte, un clic
//! qui pose, la carte qui reste ; planches `%TEMP%\cp_fxc_motifs_*.png`.

use super::chord::mock;
use super::*;
use crate::panels::lane_base;
use crate::seqpats::P;
use cp_fxc::seqpat::Motif;

struct T {
    w: World,
    v: View,
    b: Bench,
}

impl T {
    fn new(w: i32, h: i32) -> T {
        let mut b = Bench::new(w, h);
        b.th = his_theme();
        let mut v = View::new();
        v.show_panel("seq");
        let mut t = T { w: mock(), v, b };
        t.shot("strip");
        t
    }
    fn shot(&mut self, n: &str) {
        let p = plan(&self.w.t, &chain(), &Ctx::default());
        let d = data(&self.w, &p);
        self.b.shot(&mut self.v, &d, &format!("motifs_{n}"));
    }
    fn click(&mut self, c: Ctl) -> Option<Act> {
        let r = self.v.rect_of(&c).unwrap_or_else(|| panic!("{c:?}"));
        let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
        self.at(x, y)
    }
    fn at(&mut self, x: f32, y: f32) -> Option<Act> {
        let (b, mods) = (Button::Left, Mods::default());
        self.v.event(&Ev::Move { x, y, mods });
        let dbl = false;
        let a = self.v.event(&Ev::Down { x, y, b, dbl, mods });
        let u = self.v.event(&Ev::Up { x, y, b, mods });
        let act = [a, u]
            .into_iter()
            .flatten()
            .find(|a| !matches!(a, Act::Changed));
        if let Some(Act::SeqMotif(l, m)) = &act {
            self.put(*l, m);
        }
        self.shot("strip");
        act
    }
    /// Ce que le module fait d'un motif.
    fn put(&mut self, l: u8, m: &Motif) {
        let base = lane_base(l as usize);
        self.w.seq.raw[base..base + 16].copy_from_slice(&m.vals);
        self.w.seq.raw[base + 16] = f64::from(m.len);
    }
    fn lane(&self, l: usize) -> Vec<f64> {
        self.w.seq.raw[lane_base(l)..lane_base(l) + 17].to_vec()
    }
}

#[test]
fn a_click_lays_a_motif_and_the_card_stays() {
    let mut t = T::new(1000, 640);
    let before = t.w.seq.raw.clone();
    t.click(Ctl::SeqPats(P::Open(1)));
    t.shot("pitch");
    assert_eq!(t.v.pats.lane, Some(1));
    assert_eq!(t.w.seq.raw, before, "ouvrir ne pose rien");
    // Survoler ne change rien.
    let r = t.v.rect_of(&Ctl::SeqPats(P::Tile(3))).unwrap();
    let mods = Mods::default();
    let (x, y) = (r.x + 9.0, r.y + 9.0);
    let a = t.v.event(&Ev::Move { x, y, mods });
    assert!(!matches!(a, Some(Act::SeqMotif(..))));
    // Un clic pose, la carte reste, un autre clic en essaie un autre.
    let a = t.click(Ctl::SeqPats(P::Tile(0)));
    assert!(matches!(a, Some(Act::SeqMotif(1, _))), "{a:?}");
    // (la mineur : 1 3 5 8 = les degres 0 2 4 7)
    assert_eq!(t.lane(1)[..4], [0.0, 2.0, 4.0, 7.0]);
    assert_eq!(t.lane(1)[16], 16.0);
    assert_eq!(t.v.pats.lane, Some(1));
    t.shot("pitch_up");
    t.click(Ctl::SeqPats(P::Tile(2)));
    assert_eq!(t.lane(1)[16], 12.0);
    // Seule sa voie a bouge.
    for (i, (a, b)) in before.iter().zip(&t.w.seq.raw).enumerate() {
        let own = (lane_base(1)..lane_base(1) + 17).contains(&i);
        assert!(own || a == b, "{i}");
    }
    // Un autre escalier change de voie ; dehors ferme, sans rien toucher.
    t.click(Ctl::SeqPats(P::Open(0)));
    assert_eq!(t.v.pats.lane, Some(0));
    t.shot("trig");
    let now = t.w.seq.raw.clone();
    t.at(3.0, 300.0);
    assert_eq!(t.v.pats.lane, None);
    assert_eq!(t.w.seq.raw, now);
}

/// Chaque voie a sa carte, dans la fenetre, sans deux tuiles l'une sur
/// l'autre ; la voie ouverte en grand reste visible.
#[test]
fn every_lane_shows_its_motifs() {
    for (w, h) in [(1000, 640), (1786, 1000), (1000, 420)] {
        let mut t = T::new(w, h);
        for l in 0..9u8 {
            for tall in [false, true] {
                if tall {
                    t.v.toggle_focus(l);
                    t.shot("strip");
                }
                if t.v.rect_of(&Ctl::SeqPats(P::Open(l))).is_none() {
                    continue;
                }
                t.v.open_motifs(l);
                t.shot(&format!("{w}x{h}_{l}{}", if tall { "_tall" } else { "" }));
                let card = t.v.rect_of(&Ctl::SeqPats(P::Card)).unwrap();
                let tiles: Vec<R> = (0..32)
                    .filter_map(|i| t.v.rect_of(&Ctl::SeqPats(P::Tile(i))))
                    .collect();
                assert!(tiles.len() >= 8, "{l}");
                for (i, r) in tiles.iter().enumerate() {
                    assert!(r.x >= card.x && r.right() <= card.right(), "{l}");
                    assert!(r.y >= card.y && r.bottom() <= card.bottom(), "{l}");
                    for o in &tiles[..i] {
                        let apart = r.x >= o.right()
                            || o.x >= r.right()
                            || r.y >= o.bottom()
                            || o.y >= r.bottom();
                        assert!(apart, "{l} {i}");
                    }
                }
                let inside = card.x >= 0.0 && card.right() <= w as f32;
                assert!(inside && card.y >= 0.0, "{l} {card:?}");
                if h >= 640 {
                    let lane = t.v.rect_of(&Ctl::SeqLane(l)).unwrap();
                    assert!(card.bottom() <= h as f32, "{l} {card:?}");
                    let clear = card.y >= lane.bottom() || card.bottom() <= lane.y;
                    assert!(clear, "{w} {l} {tall} {card:?} {lane:?}");
                }
                t.v.shut();
                if tall {
                    t.v.toggle_focus(l);
                }
                t.shot("strip");
            }
        }
    }
}
