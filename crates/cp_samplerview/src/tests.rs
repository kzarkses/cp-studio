//! La vue pilotee hors de REAPER : les vraies polices (GDI), des gestes, et
//! des planches PNG dans `%TEMP%` (cp_sampler_*.png).

use cp_gfx::text::TextCache;
use cp_gfx::{Canvas, Scratch, Surface, png};
use cp_sampler::{Pad, flags, note_name};
use cp_sys::font::GdiGlyphs;
use cp_ui::pop::{Entry, Out, Pop};
use cp_ui::{Button, Ev, IconCache, Mods, Pointer, Theme};

use super::*;

struct Bench {
    s: Surface,
    k: Scratch,
    t: TextCache,
    icons: IconCache,
    th: Theme,
}

impl Bench {
    fn new(w: i32, h: i32) -> Bench {
        Bench::with(w, h, Theme::dark(1.0))
    }

    fn with(w: i32, h: i32, th: Theme) -> Bench {
        Bench {
            s: Surface::new(w, h),
            k: Scratch::default(),
            t: TextCache::new(Box::new(GdiGlyphs::new(&["Segoe UI", "Consolas"]))),
            icons: IconCache::default(),
            th,
        }
    }

    fn draw(&mut self, v: &mut View, d: &Data) {
        let (w, h) = (self.s.w as f32, self.s.h as f32);
        let mut cv = Canvas::new(&mut self.s, &mut self.k);
        v.draw(&mut cv, &mut self.t, &mut self.icons, &self.th, d, w, h);
    }

    fn shot(&mut self, v: &mut View, d: &Data, name: &str) {
        self.draw(v, d);
        let p = std::env::temp_dir().join(format!("cp_sampler_{name}.png"));
        std::fs::write(&p, png::encode(&self.s)).unwrap();
    }
}

/// Un tirage repetable (xorshift), 0..1.
struct Rng(u32);

impl Rng {
    fn next(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        x as f32 / u32::MAX as f32
    }
}

/// Une frappe : du bruit qui decroit.
fn hit_wave(seed: u32, n: usize, decay: f32) -> Vec<(f32, f32)> {
    let mut r = Rng(seed.wrapping_mul(2_654_435_761).max(1));
    (0..n)
        .map(|i| {
            let t = i as f32 / n as f32;
            let env = (-t * decay).exp() * (1.0 - (-t * 400.0).exp() * 0.6);
            let a = env * (0.55 + 0.45 * r.next());
            let b = env * (0.55 + 0.45 * r.next());
            (-a, b)
        })
        .collect()
}

/// Un son tonal : un sinus lent qui module une enveloppe qui s'eteint.
fn tone_wave(n: usize, cycles: f32, decay: f32) -> Vec<(f32, f32)> {
    (0..n)
        .map(|i| {
            let t = i as f32 / n as f32;
            let env = (-t * decay).exp();
            let s = (t * cycles * std::f32::consts::TAU).sin();
            let a = env * (0.55 + 0.45 * s.abs());
            (-a * 0.92, a)
        })
        .collect()
}

/// Un faux kit : des noms, des petites ondes, l'onde du pad choisi.
struct Kit {
    names: Vec<Option<&'static str>>,
    minis: Vec<Vec<(f32, f32)>>,
    wave: Vec<(f32, f32)>,
    pads: Vec<Pad>,
}

fn kit() -> Kit {
    let names = vec![
        Some("Kick 01"),
        Some("Snare Tight"),
        Some("Clap"),
        Some("Rim"),
        Some("Hat Closed"),
        Some("Hat Open"),
        Some("Tom Low"),
        None,
        Some("Crash 18"),
        Some("Ride"),
        None,
        Some("808 Sub Long Tail"),
        Some("Perc Shaker"),
        None,
        None,
        None,
    ];
    let minis = (0..PADS)
        .map(|i| match i {
            0 | 6 => tone_wave(64, 3.0, 4.0),
            11 => tone_wave(80, 9.0, 1.2),
            4 => hit_wave(i as u32 + 1, 48, 14.0),
            8 | 9 | 5 => hit_wave(i as u32 + 1, 64, 2.5),
            _ => hit_wave(i as u32 + 1, 56, 7.0),
        })
        .collect();
    let mut pads: Vec<Pad> = (0..PADS).map(Pad::new).collect();
    for (i, n) in names.iter().enumerate() {
        if let Some(n) = n {
            pads[i].path = Some(format!("C:/Samples/{n}.wav"));
        }
    }
    let k = &mut pads[0];
    k.v[P::Start.k()] = 0.08;
    k.v[P::End.k()] = 0.82;
    k.v[P::Volume.k()] = -3.0;
    k.v[P::Pan.k()] = -0.25;
    k.v[P::Tune.k()] = 2.0;
    k.v[P::Attack.k()] = 5.0;
    k.v[P::Decay.k()] = 350.0;
    k.v[P::Sustain.k()] = 0.6;
    k.v[P::Release.k()] = 120.0;
    k.v[P::Choke.k()] = 1.0;
    k.v[P::Flags.k()] = (flags::REVERSE | flags::LOOP | flags::GATE) as f64;
    pads[8].v[P::Flags.k()] = flags::SOLO as f64;
    pads[9].v[P::Flags.k()] = flags::MUTE as f64;
    pads[11].v[P::KeyHigh.k()] = 127.0;
    pads[11].v[P::Key.k()] = 12.0;
    Kit {
        names,
        minis,
        wave: tone_wave(1200, 7.0, 3.0),
        pads,
    }
}

fn infos(k: &Kit) -> Vec<PadInfo<'_>> {
    (0..PADS)
        .map(|i| {
            let name = k.names[i];
            let pad = &k.pads[i];
            let note = if pad.chromatic() {
                format!(
                    "{}-{}",
                    note_name(pad.get(P::Key) as i32),
                    note_name(pad.get(P::KeyHigh) as i32)
                )
            } else {
                note_name(pad.get(P::Key) as i32)
            };
            PadInfo {
                name,
                note,
                loaded: name.is_some() && i != 3 && i != 6,
                playing: i == 2,
                error: i == 3,
                loading: (i == 6).then_some(0.6),
                mini: (name.is_some() && i != 3 && i != 6).then(|| k.minis[i].as_slice()),
                flags: pad.flags(),
            }
        })
        .collect()
}

fn empty_infos() -> Vec<PadInfo<'static>> {
    (0..PADS)
        .map(|i| PadInfo {
            note: note_name(36 + i as i32),
            ..Default::default()
        })
        .collect()
}

fn data<'a>(k: &'a Kit, infos: &'a [PadInfo<'a>], sel: usize) -> Data<'a> {
    Data {
        track: Some("Drums"),
        pinned: false,
        pads: infos,
        sel,
        pad: &k.pads[sel],
        wave: (sel == 0).then_some(k.wave.as_slice()),
        play_pos: None,
        msg: None,
        presets: Presets::default(),
        kits: &[],
    }
}

fn center(r: R) -> (f32, f32) {
    ((r.x + r.w * 0.5).round(), (r.y + r.h * 0.5).round())
}

fn mv(x: f32, y: f32, mods: Mods) -> Ev {
    Ev::Move { x, y, mods }
}

fn down(x: f32, y: f32, b: Button, dbl: bool) -> Ev {
    Ev::Down {
        x,
        y,
        b,
        dbl,
        mods: Mods::default(),
    }
}

fn up(x: f32, y: f32) -> Ev {
    Ev::Up {
        x,
        y,
        b: Button::Left,
        mods: Mods::default(),
    }
}

fn first_line(s: Option<String>) -> String {
    s.unwrap_or_default()
        .lines()
        .next()
        .unwrap_or("")
        .to_string()
}

#[test]
fn planche_sans_kit() {
    let infos = empty_infos();
    let pad = Pad::new(0);
    let d = Data {
        track: None,
        pinned: false,
        pads: &infos,
        sel: 0,
        pad: &pad,
        wave: None,
        play_pos: None,
        msg: None,
        presets: Presets::default(),
        kits: &[],
    };
    let mut v = View::new();
    let mut b = Bench::new(900, 420);
    b.shot(&mut v, &d, "01_empty");
    // Seize pads quand meme (un depot cree le kit).
    for i in 0..PADS {
        let (x, y) = center(v.layout().pad_rect(i));
        assert_eq!(v.pad_at(x, y), Some(i));
    }
}

/// Une piste sans kit : les kits d'usine a un clic, a la place du pad.
#[test]
fn les_kits_d_usine_sans_kit() {
    let kits = [
        ("Eight", "Analog box, round and long"),
        ("Nine", "House and techno, dry and punchy"),
        ("Dust", "Lo-fi, 12 bits and tape"),
        ("Trap", "Long sub kick in F, wide claps, tiny hats"),
        ("Industrial", "Metal, distortion, noise"),
        ("Minimal", "Clicks, blips, small sounds"),
        ("Studio", "Recorded kit, dry and close"),
        ("Jazz", "Recorded kit, open and light"),
    ];
    let infos = empty_infos();
    let pad = Pad::new(0);
    let mut d = Data {
        track: None,
        pinned: false,
        pads: &infos,
        sel: 0,
        pad: &pad,
        wave: None,
        play_pos: None,
        msg: None,
        presets: Presets::default(),
        kits: &kits,
    };
    let th = Theme::dark(1.0);
    for (w, h, name) in [
        (900, 420, "09_kits"),
        (520, 720, "09b_kits_narrow"),
        (360, 480, "09c_kits_tiny"),
    ] {
        let mut v = View::new();
        let mut b = Bench::new(w, h);
        b.draw(&mut v, &d);
        let l = *v.layout();
        for i in 0..kits.len() {
            let r = l.kit_rect(i, kits.len());
            assert!(r.h >= 14.0, "{name} {i} : {r:?}");
            assert!(r.right() <= l.panel.right() && r.bottom() <= l.panel.bottom());
            let (x, y) = center(r);
            assert_eq!(v.hit(&d, x, y), Hit::Kit(i));
        }
        let (x, y) = center(l.kit_rect(3, kits.len()));
        v.event(&d, &th, &mv(x, y, Mods::default()));
        assert!(first_line(v.tip(&d)).starts_with("Long sub"));
        b.shot(&mut v, &d, name);
        assert_eq!(
            v.event(&d, &th, &down(x, y, Button::Left, false)),
            vec![Act::LoadKit(3)]
        );
        // Un pad se touche toujours (un depot y pose un son).
        let (x, y) = center(l.pad_rect(5));
        assert_eq!(v.hit(&d, x, y), Hit::Pad(5));
    }
    // Rien a proposer : le panneau d'avant.
    d.kits = &[];
    let mut v = View::new();
    let mut b = Bench::new(900, 420);
    b.draw(&mut v, &d);
    let (x, y) = center(v.layout().knobs[2]);
    assert_eq!(v.hit(&d, x, y), Hit::Knob(KNOBS[2]));
}

#[test]
fn planche_d_un_kit() {
    let k = kit();
    let infos = infos(&k);
    let mut d = data(&k, &infos, 0);
    d.play_pos = Some(0.3);
    let mut v = View::new();
    let mut b = Bench::new(960, 440);
    b.draw(&mut v, &d);
    // Survol d'un bouton tourne, pour voir son etat.
    let th = Theme::dark(1.0);
    let (x, y) = center(v.layout().knobs[2]);
    v.event(&d, &th, &mv(x, y, Mods::default()));
    b.shot(&mut v, &d, "02_kit");
    // Un message bref, et un pad charge sans onde lue.
    let mut d2 = data(&k, &infos, 5);
    d2.msg = Some("Kit created");
    let mut v2 = View::new();
    b.shot(&mut v2, &d2, "02b_kit_msg");
    // La vue large la plus etroite : les puces tiennent, Choke off entier.
    let mut b = Bench::new(640, 400);
    b.shot(&mut v2, &d2, "02c_min_wide");
    let l = *v2.layout();
    assert!(!l.stacked);
    let last = l.chips[Chip::Out.rank()];
    assert!(last.right() <= l.panel.right() && last.w >= 70.0);
}

#[test]
fn planche_etroite() {
    let k = kit();
    let infos = infos(&k);
    let mut d = data(&k, &infos, 0);
    d.play_pos = Some(0.55);
    let mut v = View::new();
    let mut b = Bench::new(520, 720);
    b.shot(&mut v, &d, "03_narrow");
    let l = *v.layout();
    assert!(l.stacked);
    assert!(l.panel.y >= l.grid.bottom());
    assert!(l.chips.iter().all(|c| c.right() <= l.panel.right()));
    // Tres petite : rien ne deborde de la vue.
    let mut b = Bench::new(360, 480);
    b.shot(&mut v, &d, "03b_tiny");
    let l = *v.layout();
    assert!(l.grid.right() <= 360.0 && l.panel.right() <= 360.0);
}

#[test]
fn planche_theme_de_reaper_et_haute_densite() {
    let k = kit();
    let infos = infos(&k);
    let mut d = data(&k, &infos, 0);
    d.play_pos = Some(0.4);
    // Un theme a la REAPER (gris moyen, accent vert).
    let col = |key: &str| -> Option<(u8, u8, u8)> {
        match key {
            "genlist_bg" => Some((0x33, 0x33, 0x33)),
            "genlist_fg" => Some((0xE0, 0xE0, 0xE0)),
            "col_toolbar_text_on" => Some((0x5C, 0xC8, 0x8A)),
            "col_main_bg2" => Some((0x3A, 0x3A, 0x3A)),
            "genlist_grid" => Some((0x26, 0x26, 0x26)),
            "col_main_text" => Some((0xB0, 0xB0, 0xB0)),
            "col_main_text2" => Some((0x80, 0x80, 0x80)),
            "col_main_editbk" => Some((0x26, 0x26, 0x26)),
            _ => None,
        }
    };
    let mut v = View::new();
    let mut b = Bench::with(960, 440, Theme::reaper(1.0, &col));
    b.shot(&mut v, &d, "04_reaper_theme");
    let mut b = Bench::with(1440, 660, Theme::dark(1.5));
    let mut v = View::new();
    b.shot(&mut v, &d, "05_hidpi");
}

#[test]
fn appuyer_sur_un_pad_le_choisit_et_le_joue() {
    let k = kit();
    let infos = infos(&k);
    let d = data(&k, &infos, 0);
    let mut v = View::new();
    let mut b = Bench::new(960, 440);
    b.draw(&mut v, &d);
    let th = Theme::dark(1.0);
    let (x, y) = center(v.layout().pad_rect(6));
    assert_eq!(
        v.event(&d, &th, &down(x, y, Button::Left, false)),
        vec![Act::Select(6), Act::Play(6)]
    );
    assert!(v.holding());
    assert_eq!(v.event(&d, &th, &up(x, y)), vec![Act::Release(6)]);
    assert!(!v.holding());
    // Un clic droit : le menu du pad.
    assert_eq!(
        v.event(&d, &th, &down(x, y, Button::Right, false)),
        vec![Act::Menu { pad: 6, x, y }]
    );
}

#[test]
fn glisser_un_pad_sur_un_autre_les_echange() {
    let k = kit();
    let infos = infos(&k);
    let d = data(&k, &infos, 0);
    let mut v = View::new();
    let mut b = Bench::new(960, 440);
    b.draw(&mut v, &d);
    let th = Theme::dark(1.0);
    let m = Mods::default();
    let (x, y) = center(v.layout().pad_rect(0));
    let (tx, ty) = center(v.layout().pad_rect(5));
    v.event(&d, &th, &down(x, y, Button::Left, false));
    // 4 px : pas encore un glisser.
    v.event(&d, &th, &mv(x + 4.0, y, m));
    assert_eq!(v.pad_drag(), None);
    v.event(&d, &th, &mv(tx, ty, m));
    assert_eq!(v.pad_drag(), Some((0, Some(5))));
    assert_eq!(v.cursor(), Pointer::ItemMove);
    b.shot(&mut v, &d, "06_drag");
    assert_eq!(
        v.event(&d, &th, &up(tx, ty)),
        vec![Act::Release(0), Act::Swap(0, 5)]
    );
    // Relache sur lui-meme ou dans un interstice : pas d'echange.
    v.event(&d, &th, &down(x, y, Button::Left, false));
    v.event(&d, &th, &mv(x + 30.0, y, m));
    let gap_x = v.layout().pad_rect(0).right() + 2.0;
    assert_eq!(v.event(&d, &th, &up(gap_x, y)), vec![Act::Release(0)]);
}

#[test]
fn pad_at_suit_la_convention_mpc() {
    let k = kit();
    let infos = infos(&k);
    let d = data(&k, &infos, 0);
    let mut v = View::new();
    let mut b = Bench::new(960, 440);
    b.draw(&mut v, &d);
    let l = *v.layout();
    // Le pad 1 en bas a gauche, le 4 en bas a droite, 13..16 en haut.
    let (r0, r3, r12, r15) = (l.pad_rect(0), l.pad_rect(3), l.pad_rect(12), l.pad_rect(15));
    assert!(r0.x < r3.x && r0.y == r3.y);
    assert!(r12.y < r0.y && r12.x == r0.x);
    assert!(r15.x == r3.x && r15.y == r12.y);
    assert_eq!(r0.bottom(), l.grid.bottom());
    for i in 0..PADS {
        let (x, y) = center(l.pad_rect(i));
        assert_eq!(v.pad_at(x, y), Some(i), "pad {i}");
    }
    // Les interstices et le panneau ne sont pas des pads.
    assert_eq!(v.pad_at(r0.right() + l.gap * 0.5, r0.y + 5.0), None);
    let (px, py) = center(l.panel);
    assert_eq!(v.pad_at(px, py), None);
}

#[test]
fn un_bouton_tourne_suit_la_souris() {
    let k = kit();
    let infos = infos(&k);
    let d = data(&k, &infos, 0);
    let mut v = View::new();
    let mut b = Bench::new(960, 440);
    b.draw(&mut v, &d);
    let th = Theme::dark(1.0);
    let m = Mods::default();
    let (x, y) = center(v.layout().knobs[0]);
    assert_eq!(v.hit(&d, x, y), Hit::Knob(P::Volume));
    let a = v.event(&d, &th, &down(x, y, Button::Left, false));
    assert_eq!(
        a,
        vec![Act::Set {
            pad: 0,
            p: P::Volume,
            v: -3.0,
            phase: Phase::Begin
        }]
    );
    assert_eq!(v.cursor(), Pointer::ResizeNS);
    // Vers le haut : plus.
    let a = v.event(&d, &th, &mv(x, y - 20.0, m));
    let [
        Act::Set {
            pad: 0,
            p: P::Volume,
            v: v1,
            phase: Phase::Move,
        },
    ] = a[..]
    else {
        panic!("{a:?}")
    };
    // 20 px sur 200 : 10 % de 72 dB.
    assert!((v1 - (-3.0 + 7.2)).abs() < 1e-6, "{v1}");
    // La valeur montree est celle du geste, tout de suite.
    assert_eq!(v.value(&d, P::Volume), v1);
    // Maj : dix fois plus fin, sans saut.
    let fine = Mods { shift: true, ..m };
    let a = v.event(&d, &th, &mv(x, y - 40.0, fine));
    let [Act::Set { v: v2, .. }] = a[..] else {
        panic!("{a:?}")
    };
    assert!((v2 - (v1 + 0.72)).abs() < 1e-6, "{v2}");
    // Tres haut : au bout de la plage, et le retour repart tout de suite.
    let a = v.event(&d, &th, &mv(x, y - 2000.0, m));
    let [Act::Set { v: v3, .. }] = a[..] else {
        panic!("{a:?}")
    };
    assert_eq!(v3, 12.0);
    let a = v.event(&d, &th, &mv(x, y - 1990.0, m));
    let [Act::Set { v: v4, .. }] = a[..] else {
        panic!("{a:?}")
    };
    assert!(v4 < 12.0);
    assert_eq!(
        v.event(&d, &th, &up(x, y - 1990.0)),
        vec![Act::Set {
            pad: 0,
            p: P::Volume,
            v: v4,
            phase: Phase::End
        }]
    );
    // Vers le bas, loin : au plus bas.
    v.event(&d, &th, &down(x, y, Button::Left, false));
    let a = v.event(&d, &th, &mv(x, y + 3000.0, m));
    assert!(matches!(a[..], [Act::Set { v, .. }] if v == -60.0));
    v.event(&d, &th, &up(x, y + 3000.0));
    // Le double-clic : la valeur par defaut, en un pas.
    let (dx, dy) = center(v.layout().knobs[4]);
    assert_eq!(
        v.event(&d, &th, &down(dx, dy, Button::Left, true)),
        vec![
            Act::Set {
                pad: 0,
                p: P::Decay,
                v: 200.0,
                phase: Phase::Begin
            },
            Act::Set {
                pad: 0,
                p: P::Decay,
                v: 200.0,
                phase: Phase::End
            }
        ]
    );
    assert!(!v.holding());
    // La molette : un pas, en un geste.
    let a = v.event(
        &d,
        &th,
        &Ev::Wheel {
            x: dx,
            y: dy,
            dx: 0.0,
            dy: 1.0,
            mods: m,
        },
    );
    let [
        Act::Set {
            p: P::Decay,
            v: w0,
            phase: Phase::Begin,
            ..
        },
        Act::Set {
            v: w1,
            phase: Phase::End,
            ..
        },
    ] = a[..]
    else {
        panic!("{a:?}")
    };
    assert!(w0 == w1 && w0 > 350.0);
    // La hauteur : un demi-ton par cran.
    let (tx, ty) = center(v.layout().knobs[2]);
    let a = v.event(
        &d,
        &th,
        &Ev::Wheel {
            x: tx,
            y: ty,
            dx: 0.0,
            dy: -1.0,
            mods: m,
        },
    );
    assert!(matches!(a[..], [Act::Set { p: P::Tune, v, .. }, _] if (v - 1.0).abs() < 1e-9));
}

#[test]
fn les_temps_ont_une_course_en_cube() {
    for p in [P::Attack, P::Decay, P::Release] {
        let (_, hi) = p.range();
        assert_eq!(knob_value(p, 0.0), 0.0);
        assert_eq!(knob_value(p, 1.0), hi);
        for v in [1.0, 30.0, 200.0, 1500.0] {
            assert!((knob_value(p, knob_pos(p, v)) - v).abs() < 1e-6);
        }
    }
    // 200 ms de 10 s : au quart de la course, pas a 2 %.
    assert!(knob_pos(P::Decay, 200.0) > 0.25);
    assert_eq!(knob_pos(P::Pan, 0.0), 0.5);
}

#[test]
fn les_poignees_de_l_onde() {
    let k = kit();
    let infos = infos(&k);
    let d = data(&k, &infos, 0);
    let mut v = View::new();
    let mut b = Bench::new(960, 440);
    b.draw(&mut v, &d);
    let th = Theme::dark(1.0);
    let m = Mods::default();
    let l = *v.layout();
    let sx = l.wave_x(0.08);
    let y = l.wave.y + l.wave.h * 0.6;
    assert_eq!(v.hit(&d, sx, y), Hit::Handle(P::Start));
    assert_eq!(v.hit(&d, l.wave_x(0.82), y), Hit::Handle(P::End));
    // Loin des poignees : rien.
    let mx = l.wave_x(0.45);
    assert_eq!(v.hit(&d, mx, y), Hit::Wave);
    assert_eq!(v.event(&d, &th, &down(mx, y, Button::Left, false)), vec![]);
    v.event(&d, &th, &up(mx, y));
    // Start suit la souris : la fraction de la largeur de l'onde.
    v.event(&d, &th, &mv(sx, y, m));
    assert_eq!(v.cursor(), Pointer::ResizeWE);
    assert_eq!(first_line(v.tip(&d)), "Start: 8.0%");
    assert_eq!(
        v.event(&d, &th, &down(sx, y, Button::Left, false)),
        vec![Act::Set {
            pad: 0,
            p: P::Start,
            v: 0.08,
            phase: Phase::Begin
        }]
    );
    let x = l.wave.x + l.wave.w * 0.25;
    let a = v.event(&d, &th, &mv(x, y, m));
    let [
        Act::Set {
            p: P::Start,
            v: f,
            phase: Phase::Move,
            ..
        },
    ] = a[..]
    else {
        panic!("{a:?}")
    };
    assert!((f - 0.25).abs() < 1e-3, "{f}");
    b.shot(&mut v, &d, "07_handle");
    // Il ne passe jamais End.
    let a = v.event(&d, &th, &mv(l.wave.right() + 50.0, y, m));
    let [Act::Set { v: f, .. }] = a[..] else {
        panic!("{a:?}")
    };
    assert!((f - (0.82 - 0.001)).abs() < 1e-9, "{f}");
    // Shift en plein geste : dix fois plus fin, sans saut.
    let at = |a: Vec<Act>| match a[..] {
        [Act::Set { v, .. }] => v,
        _ => panic!("{a:?}"),
    };
    let fine = Mods {
        shift: true,
        ..Mods::default()
    };
    let x = l.wave.x + l.wave.w * 0.25;
    assert!((at(v.event(&d, &th, &mv(x, y, m))) - 0.25).abs() < 1e-3);
    assert_eq!(v.event(&d, &th, &mv(x, y, fine)), vec![]);
    let f = at(v.event(&d, &th, &mv(x + l.wave.w * 0.2, y, fine)));
    assert!((f - 0.27).abs() < 1e-3, "{f}");
    assert!(matches!(
        v.event(&d, &th, &up(l.wave.right(), y))[..],
        [Act::Set {
            p: P::Start,
            phase: Phase::End,
            ..
        }]
    ));
    // End ne passe pas Start.
    let ex = l.wave_x(0.82);
    v.event(&d, &th, &down(ex - 1.0, y, Button::Left, false));
    let a = v.event(&d, &th, &mv(l.wave.x - 40.0, y, m));
    assert!(matches!(a[..], [Act::Set { p: P::End, v, .. }] if (v - 0.081).abs() < 1e-9));
    v.event(&d, &th, &up(l.wave.x, y));
    // Un pad vide n'a pas de poignees.
    let d7 = data(&k, &infos, 7);
    assert_eq!(v.hit(&d7, l.wave_x(0.0), y), Hit::Wave);
}

#[test]
fn les_puces() {
    let k = kit();
    let infos = infos(&k);
    let d = data(&k, &infos, 0);
    let mut v = View::new();
    let mut b = Bench::new(960, 440);
    b.draw(&mut v, &d);
    let th = Theme::dark(1.0);
    let l = *v.layout();
    for (c, f) in [
        (Chip::Reverse, flags::REVERSE),
        (Chip::Hold, flags::GATE),
        (Chip::Loop, flags::LOOP),
        (Chip::Mute, flags::MUTE),
        (Chip::Solo, flags::SOLO),
    ] {
        let (x, y) = center(l.chips[c.rank()]);
        assert_eq!(v.hit(&d, x, y), Hit::Chip(c));
        assert_eq!(
            v.event(&d, &th, &down(x, y, Button::Left, false)),
            vec![Act::Toggle(0, f)]
        );
        v.event(&d, &th, &up(x, y));
    }
    let r = l.chips[Chip::Choke.rank()];
    let (x, y) = center(r);
    assert_eq!(
        v.event(&d, &th, &down(x, y, Button::Left, false)),
        vec![Act::ChokeMenu {
            pad: 0,
            x: r.x,
            y: r.bottom()
        }]
    );
    let r = l.chips[Chip::Out.rank()];
    let (x, y) = center(r);
    assert_eq!(
        v.event(&d, &th, &down(x, y, Button::Left, false)),
        vec![Act::OutMenu {
            pad: 0,
            x: r.x,
            y: r.bottom()
        }]
    );
    // L'aide, dans l'en-tete.
    let (x, y) = center(l.help);
    assert!(matches!(
        v.event(&d, &th, &down(x, y, Button::Left, false))[..],
        [Act::Help { .. }]
    ));
    // Rien ne se recouvre.
    for (i, a) in l.chips.iter().enumerate() {
        for b in &l.chips[i + 1..] {
            assert!(a.right() <= b.x || b.right() <= a.x, "{a:?} {b:?}");
        }
    }
}

#[test]
fn les_infobulles() {
    let k = kit();
    let infos = infos(&k);
    let d = data(&k, &infos, 0);
    let mut v = View::new();
    let mut b = Bench::new(960, 440);
    b.draw(&mut v, &d);
    let th = Theme::dark(1.0);
    let m = Mods::default();
    let l = *v.layout();
    let mut tip_at = |r: R| {
        let (x, y) = center(r);
        v.event(&d, &th, &mv(x, y, m));
        v.tip(&d)
    };
    assert_eq!(first_line(tip_at(l.pad_rect(0))), "Kick 01 · C2");
    assert_eq!(
        first_line(tip_at(l.pad_rect(7))),
        format!("Empty · {}: drop a sound", note_name(43))
    );
    assert!(tip_at(l.pad_rect(3)).unwrap().contains("File not found"));
    assert_eq!(first_line(tip_at(l.knobs[0])), "Volume: -3.0 dB");
    assert_eq!(first_line(tip_at(l.knobs[1])), "Pan: 25L");
    assert_eq!(
        first_line(tip_at(l.chips[Chip::Hold.rank()])),
        "Hold: the pad stops when the key is released"
    );
    assert_eq!(first_line(tip_at(l.chips[Chip::Choke.rank()])), "Choke: 1");
    assert_eq!(first_line(tip_at(l.name)), "Drums");
    assert!(first_line(tip_at(l.pin)).starts_with("Pin: "));
    assert_eq!(first_line(tip_at(l.help)), "Keys and gestures");
    // Loin de tout : rien.
    assert_eq!(tip_at(R::new(l.w - 4.0, l.h - 4.0, 1.0, 1.0)), None);
    // Sans kit, l'en-tete le dit au survol.
    let mut d2 = d;
    d2.track = None;
    let (x, y) = center(l.track);
    v.event(&d2, &th, &mv(x.min(60.0), y, m));
    assert_eq!(first_line(v.tip(&d2)), "No kit");
}

#[test]
fn le_clavier_et_le_popover() {
    let k = kit();
    let infos = infos(&k);
    let d = data(&k, &infos, 5);
    let mut v = View::new();
    let mut b = Bench::new(960, 440);
    b.draw(&mut v, &d);
    let th = Theme::dark(1.0);
    let m = Mods::default();
    use cp_ui::vk::*;
    let key = |v: &mut View, vk: u32| {
        v.event(
            &d,
            &th,
            &Ev::Key {
                vk,
                mods: m,
                text: None,
            },
        )
    };
    // Le pad 6 (5) : le haut est 10 (9), le bas 2 (1).
    assert_eq!(key(&mut v, UP), vec![Act::Select(9)]);
    assert_eq!(key(&mut v, DOWN), vec![Act::Select(1)]);
    assert_eq!(key(&mut v, LEFT), vec![Act::Select(4)]);
    assert_eq!(key(&mut v, RIGHT), vec![Act::Select(6)]);
    assert_eq!(key(&mut v, SPACE), vec![]);
    assert_eq!(v.key_route(LEFT, m), cp_ui::pop::KeyRoute::Eat);
    assert_eq!(v.key_route(SPACE, m), cp_ui::pop::KeyRoute::Pass);
    // Un popover ouvert prend tout ; Echap le ferme.
    v.open_pop(Pop::menu(
        7,
        vec![Entry::item(1, "Clear"), Entry::item(2, "Rename")],
        300.0,
        200.0,
    ));
    b.shot(&mut v, &d, "08_menu");
    let (x, y) = center(v.layout().pad_rect(0));
    assert_eq!(v.tip(&d), None);
    let a = key(&mut v, ESCAPE);
    assert_eq!(a, vec![Act::Pop(7, Out::Closed)]);
    assert!(v.pop.is_none());
    assert_eq!(
        v.event(&d, &th, &down(x, y, Button::Left, false)),
        vec![Act::Select(0), Act::Play(0)]
    );
}

#[test]
fn la_vue_dit_quand_elle_doit_se_repeindre() {
    let k = kit();
    let infos = infos(&k);
    let d = data(&k, &infos, 0);
    let mut v = View::new();
    let mut b = Bench::new(960, 440);
    b.draw(&mut v, &d);
    let th = Theme::dark(1.0);
    let m = Mods::default();
    v.clean();
    assert!(!v.dirty());
    let (x, y) = center(v.layout().pad_rect(2));
    v.event(&d, &th, &mv(x, y, m));
    assert!(v.dirty());
    v.clean();
    // La meme chose survolee : rien a repeindre.
    v.event(&d, &th, &mv(x + 1.0, y, m));
    assert!(!v.dirty());
    v.mark();
    assert!(v.dirty());
}

/// Le cout d'une image entiere (mesure ; `--ignored --nocapture`).
#[test]
#[ignore]
fn le_cout_d_une_image() {
    let k = kit();
    let infos = infos(&k);
    let mut d = data(&k, &infos, 0);
    d.play_pos = Some(0.3);
    let mut v = View::new();
    for (w, h) in [(960, 440), (1920, 900)] {
        let mut b = Bench::new(w, h);
        b.draw(&mut v, &d);
        let t0 = std::time::Instant::now();
        let n = 30;
        for _ in 0..n {
            b.draw(&mut v, &d);
        }
        let ms = t0.elapsed().as_secs_f64() * 1000.0 / n as f64;
        println!("sampler {w}x{h} : {ms:.2} ms par image");
    }
}

#[test]
fn les_fleches_parcourent_le_dossier_du_son() {
    let k = kit();
    let infos = infos(&k);
    let d = data(&k, &infos, 0);
    let mut v = View::new();
    let mut b = Bench::new(960, 440);
    b.draw(&mut v, &d);
    let th = Theme::dark(1.0);
    let [prev, next] = v.layout().browse_rects();
    let (x, y) = center(next);
    v.event(&d, &th, &mv(x, y, Mods::default()));
    b.shot(&mut v, &d, "09_fleches");
    assert!(first_line(v.tip(&d)).contains("Next"));
    assert_eq!(
        v.event(&d, &th, &down(x, y, Button::Left, false)),
        vec![Act::Browse { pad: 0, dir: 1 }]
    );
    let (x, y) = center(prev);
    assert_eq!(
        v.event(&d, &th, &down(x, y, Button::Left, false)),
        vec![Act::Browse { pad: 0, dir: -1 }]
    );
}

/// Ancree, la vue porte les onglets de son docker au pied : la grille et le
/// panneau s'arretent au-dessus. Un clic sur un autre onglet le montre, le
/// sien se tire, sa croix (ou le bouton du milieu) ferme au lacher, le clic
/// droit ouvre le menu de la vue.
#[test]
fn les_onglets_du_docker() {
    use cp_ui::handle::close_rect;
    let k = kit();
    let infos = infos(&k);
    let d = data(&k, &infos, 0);
    let th = Theme::dark(1.0);
    let mut v = View::new();
    let mut b = Bench::new(960, 470);
    b.draw(&mut v, &d);
    let free = *v.layout();
    assert!(!v.on_tab(12.0, 460.0));
    v.dock.shown = true;
    v.dock.names = vec!["Sampler".into(), "Harmony".into()];
    b.draw(&mut v, &d);
    let l = *v.layout();
    let r = v.tab_rect();
    assert!(r.0 < 10.0 && r.1 + r.3 == 470.0);
    // Rien ne passe sous les onglets.
    assert!(l.grid.bottom() <= r.1 && l.panel.bottom() <= r.1);
    assert!(l.grid.h < free.grid.h || l.panel.h < free.panel.h);
    let rs = v.dock.rects(960.0, 470.0, 1.0);
    let mid = |r: (f32, f32, f32, f32)| (r.0 + r.2 * 0.5, r.1 + r.3 * 0.5);
    let (c0, c1) = (mid(close_rect(rs[0], 1.0)), mid(close_rect(rs[1], 1.0)));
    assert_eq!(v.hit(&d, c0.0, c0.1), Hit::DockHandle);
    let m = Mods::default();
    v.event(&d, &th, &mv(c1.0, c1.1, m));
    assert_eq!(v.hover, Hit::DockHandle);
    assert!(v.tip(&d).unwrap().contains("another docker"));
    assert_eq!(v.cursor(), Pointer::Arrow);
    // La croix de l'autre onglet : rien a l'appui, fermee au lacher.
    assert!(
        v.event(&d, &th, &down(c1.0, c1.1, Button::Left, false))
            .is_empty()
    );
    b.shot(&mut v, &d, "10_onglets");
    assert_eq!(v.event(&d, &th, &up(c1.0, c1.1)), vec![Act::DockClose(1)]);
    // Lachee ailleurs : rien.
    v.event(&d, &th, &down(c0.0, c0.1, Button::Left, false));
    assert!(v.event(&d, &th, &up(300.0, 200.0)).is_empty());
    // Le bouton du milieu sur un onglet.
    let b1 = (rs[1].0 + 6.0, c1.1);
    assert!(
        v.event(&d, &th, &down(b1.0, b1.1, Button::Middle, false))
            .is_empty()
    );
    let mup = Ev::Up {
        x: b1.0,
        y: b1.1,
        b: Button::Middle,
        mods: m,
    };
    assert_eq!(v.event(&d, &th, &mup), vec![Act::DockClose(1)]);
    // Le corps de l'autre onglet : le montrer.
    assert_eq!(
        v.event(&d, &th, &down(b1.0, b1.1, Button::Left, false)),
        vec![Act::DockSwitch(1)]
    );
    v.event(&d, &th, &up(b1.0, b1.1));
    // Le corps du sien : un clic ne fait rien, un glisser part une fois.
    let b0 = (rs[0].0 + 6.0, c0.1);
    assert!(
        v.event(&d, &th, &down(b0.0, b0.1, Button::Left, false))
            .is_empty()
    );
    v.event(&d, &th, &mv(b0.0 + 1.0, b0.1, m));
    assert!(v.event(&d, &th, &up(b0.0 + 1.0, b0.1)).is_empty());
    v.event(&d, &th, &down(b0.0, b0.1, Button::Left, false));
    v.event(&d, &th, &mv(b0.0 + 2.0, b0.1, m));
    assert_eq!(v.cursor(), Pointer::ItemMove);
    assert_eq!(
        v.event(&d, &th, &mv(b0.0 + 30.0, b0.1 - 40.0, m)),
        vec![Act::DockGrab]
    );
    assert!(!v.holding());
    // Le clic droit : le menu de la vue.
    assert_eq!(
        v.event(&d, &th, &down(b0.0, b0.1, Button::Right, false)),
        vec![Act::ViewMenu { x: b0.0, y: b0.1 }]
    );
}

/// Les presets d'une planche : un kit modifie, un pad tel quel.
fn presets() -> Presets<'static> {
    Presets {
        kit: Some("808 Dry Room"),
        kit_modified: true,
        pad: Some("Pluck"),
        pad_modified: false,
    }
}

/// Les groupes tiennent dans la barre, l'un apres l'autre, avant l'aide.
fn bars_fit(l: &Layout) {
    let [k, p] = l.bars;
    for b in [k, p] {
        assert!(b.group.x >= 0.0 && b.group.right() <= l.help.x, "{b:?}");
        assert!(b.group.y >= l.header.y && b.group.bottom() <= l.header.bottom());
        assert!(b.field.w >= 40.0, "{b:?}");
        assert_eq!(b.prev.right(), b.field.x);
        assert_eq!(b.field.right(), b.next.x);
        assert_eq!(b.next.right(), b.save.x);
        assert_eq!(b.save.right(), b.group.right());
    }
    assert!(k.group.right() < p.group.x, "KIT puis PAD");
    assert!(l.name.right() <= l.pin.x && l.pin.right() <= k.group.x);
    assert!(l.pin.w >= 18.0 && l.track.right() <= l.pin.x);
}

/// L'epingle bascule ; le nom ouvre la liste des kits.
#[test]
fn l_epingle_et_le_nom() {
    let k = kit();
    let infos = infos(&k);
    let mut d = data(&k, &infos, 0);
    let th = Theme::dark(1.0);
    let mut v = View::new();
    let mut b = Bench::new(960, 440);
    b.draw(&mut v, &d);
    let l = *v.layout();
    let mut click = |r: R| {
        let (x, y) = center(r);
        v.event(&d, &th, &down(x, y, Button::Left, false))
    };
    assert_eq!(click(l.pin), [Act::Pin]);
    assert!(matches!(click(l.name)[..], [Act::TrackMenu { .. }]));
    d.pinned = true;
    b.shot(&mut v, &d, "11_pinned");
    assert_eq!(*v.layout(), l, "rien ne bouge quand on epingle");
    // Sans kit : rien a epingler.
    d.track = None;
    d.pinned = false;
    v.mark();
    b.draw(&mut v, &d);
    assert_eq!(v.layout().pin.w, 0.0);
}

#[test]
fn planche_des_presets() {
    let k = kit();
    let infos = infos(&k);
    let mut d = data(&k, &infos, 0);
    d.presets = presets();
    let th = Theme::dark(1.0);
    let mut v = View::new();
    let mut b = Bench::new(960, 440);
    b.draw(&mut v, &d);
    let l = *v.layout();
    bars_fit(&l);
    assert!(
        l.bars[0].label.w > 0.0 && l.name.w > 0.0,
        "tout tient a 960"
    );
    // Le champ du kit survole : son infobulle dit le preset modifie.
    let (x, y) = center(l.bars[Level::Kit as usize].field);
    v.event(&d, &th, &mv(x, y, Mods::default()));
    assert_eq!(v.hover, Hit::Preset(Level::Kit, Part::Field));
    assert_eq!(first_line(v.tip(&d)), "Kit preset: 808 Dry Room (modified)");
    b.shot(&mut v, &d, "10_presets");
    // Un message bref passe apres les groupes.
    let mut d2 = d;
    d2.msg = Some("Kit '808 Dry Room' · 2 samples missing");
    b.shot(&mut v, &d2, "10a_presets_msg");
    // Etroite, puis toute petite : le nom se tait, puis les mots, les
    // champs se serrent ; rien ne deborde.
    for (w, h, name) in [
        (640, 400, "10b_presets_640"),
        (520, 720, "10c_presets_narrow"),
        (360, 480, "10d_presets_tiny"),
    ] {
        let mut b = Bench::new(w, h);
        b.shot(&mut v, &d, name);
        bars_fit(v.layout());
    }
    let l = *v.layout();
    assert_eq!(l.name.w, 0.0, "a 360 px le nom se tait");
    assert_eq!(l.bars[0].label.w, 0.0, "et les mots aussi");
    // Haute densite : les memes regles, a l'echelle.
    let mut b = Bench::with(1440, 660, Theme::dark(1.5));
    let mut v = View::new();
    b.shot(&mut v, &d, "10e_presets_hidpi");
    bars_fit(v.layout());
    // Sans preset : « No preset », en retrait.
    let mut d3 = data(&k, &infos, 0);
    d3.presets = Presets::default();
    let mut b = Bench::new(960, 440);
    let mut v = View::new();
    b.draw(&mut v, &d3);
    let (x, y) = center(v.layout().bars[Level::Pad as usize].field);
    v.event(&d3, &th, &mv(x, y, Mods::default()));
    assert_eq!(first_line(v.tip(&d3)), "Pad 1 preset: none");
}

#[test]
fn les_gestes_des_presets() {
    let k = kit();
    let infos = infos(&k);
    let mut d = data(&k, &infos, 4);
    d.presets = presets();
    let th = Theme::dark(1.0);
    let mut v = View::new();
    let mut b = Bench::new(960, 440);
    b.draw(&mut v, &d);
    let l = *v.layout();
    let click = |v: &mut View, r: R, b: Button| {
        let (x, y) = center(r);
        let a = v.event(&d, &th, &down(x, y, b, false));
        v.event(
            &d,
            &th,
            &Ev::Up {
                x,
                y,
                b,
                mods: Mods::default(),
            },
        );
        a
    };
    for lv in [Level::Kit, Level::Pad] {
        let g = l.bars[lv as usize];
        assert_eq!(
            click(&mut v, g.prev, Button::Left),
            vec![Act::PresetStep(lv, -1)]
        );
        assert_eq!(
            click(&mut v, g.next, Button::Left),
            vec![Act::PresetStep(lv, 1)]
        );
        assert_eq!(
            click(&mut v, g.save, Button::Left),
            vec![Act::PresetSave(lv)]
        );
        assert_eq!(
            click(&mut v, g.field, Button::Left),
            vec![Act::PresetMenu {
                level: lv,
                x: g.field.x,
                y: g.field.bottom()
            }]
        );
        // Clic droit n'importe ou sur le groupe : renommer, supprimer.
        for r in [g.field, g.prev, g.save] {
            let (x, y) = center(r);
            assert_eq!(
                click(&mut v, r, Button::Right),
                vec![Act::PresetContext { level: lv, x, y }]
            );
        }
        // Le mot n'est pas un bouton.
        assert_eq!(click(&mut v, g.label, Button::Left), vec![]);
    }
    // Les infobulles de chaque part.
    let tip = |v: &mut View, r: R| {
        let (x, y) = center(r);
        v.event(&d, &th, &mv(x, y, Mods::default()));
        first_line(v.tip(&d))
    };
    let [kb, pb] = l.bars;
    assert_eq!(tip(&mut v, kb.prev), "Previous kit preset");
    assert_eq!(tip(&mut v, kb.next), "Next kit preset");
    assert_eq!(tip(&mut v, kb.save), "Save the kit preset");
    assert_eq!(tip(&mut v, pb.save), "Save the pad preset");
    assert_eq!(tip(&mut v, pb.field), "Pad 5 preset: Pluck");
    assert_eq!(tip(&mut v, l.name), "Drums");
    // Un survol pose son fond : la vue le dit.
    v.clean();
    v.event(
        &d,
        &th,
        &mv(center(pb.next).0, center(pb.next).1, Mods::default()),
    );
    assert!(v.dirty());
    assert_eq!(v.hover, Hit::Preset(Level::Pad, Part::Next));
    b.shot(&mut v, &d, "10f_pad_next_hover");
}

#[test]
fn planche_du_menu_des_presets() {
    let k = kit();
    let infos = infos(&k);
    let mut d = data(&k, &infos, 0);
    d.presets = presets();
    let mut v = View::new();
    let mut b = Bench::new(960, 520);
    b.draw(&mut v, &d);
    let f = v.layout().bars[Level::Pad as usize].field;
    // Le menu tel que le module le construit pour un pad.
    let e = vec![
        Entry::item(0, "Pluck").enabled(false),
        Entry::item(2, "Save…"),
        Entry::item(3, "Save as…"),
        Entry::item(4, "Save with the sample…"),
        Entry::Sep,
        Entry::check(100, "Kick Tight", false),
        Entry::check(101, "Snare Long", false),
        Entry::Sep,
        Entry::item(0, "Factory").enabled(false),
        Entry::check(200, "Init", false),
        Entry::check(201, "Pluck", true),
        Entry::check(202, "Long", false),
        Entry::check(203, "Reverse", false),
        Entry::check(204, "Chop", false),
        Entry::Sep,
        Entry::item(5, "Rename…").enabled(false),
        Entry::item(6, "Delete…").enabled(false),
    ];
    v.open_pop(Pop::menu(0, e, f.x, f.bottom()));
    b.shot(&mut v, &d, "11_preset_menu");
    // Le nom a donner, au-dessus de la vue.
    v.open_pop(Pop::ask(
        0,
        "Save the kit preset",
        "808 Dry Room",
        "OK",
        f.x,
        f.bottom(),
    ));
    b.shot(&mut v, &d, "12_preset_name");
    assert_eq!(
        v.key_route(cp_ui::vk::SPACE, Mods::default()),
        cp_ui::pop::KeyRoute::Text,
        "la saisie prend ses touches"
    );
}
