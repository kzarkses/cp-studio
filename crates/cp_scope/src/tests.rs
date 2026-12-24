//! La vue pilotee hors de REAPER, sur la boucle synthetique de la maquette :
//! des planches PNG dans `%TEMP%` (`cp_scope_*.png`), ses gestes, son cout.

use std::f32::consts::TAU;
use std::sync::OnceLock;

use cp_gfx::text::TextCache;
use cp_gfx::{Canvas, Color, Scratch, Surface, png, rgb};
use cp_sys::font::GdiGlyphs;
use cp_ui::Tokens;
use cp_ui::pop::{KeyRoute, R};
use cp_ui::{Button, Ev, IconCache, Mods, Pointer, Theme, vk};

use crate::view::T;
use crate::*;

// --- La boucle de la maquette : quatre pistes et leur mixage, 122 BPM ---

const SR: usize = 44_100;
const STEP: usize = 5422;
const LEN: usize = STEP * 64;
const BAR: usize = STEP * 16;

type Pair = [Vec<f32>; 2];

fn hz(m: i32) -> f32 {
    440.0 * ((m - 69) as f32 / 12.0).exp2()
}

/// Le hasard de la maquette (mulberry32).
struct Rng(u32);

impl Rng {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x6D2B_79F5);
        let a = self.0;
        let mut t = (a ^ (a >> 15)).wrapping_mul(a | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        (t ^ (t >> 14)) as f32 / 4_294_967_296.0
    }
}

fn kick(o: &mut Pair) {
    for s in 0..64 {
        let k = s % 32;
        if k % 4 != 0 && k != 30 {
            continue;
        }
        let mut p = 0.0f32;
        for i in 0..(0.34 * SR as f32) as usize {
            let t = i as f32 / SR as f32;
            p += (47.0 + 140.0 * (-t * 34.0).exp()) / SR as f32;
            let click = if i < 90 {
                (1.0 - i as f32 / 90.0) * 0.18
            } else {
                0.0
            };
            let v = (TAU * p).sin() * (-t * 10.0).exp() * 0.9 + click;
            if s * STEP + i < LEN {
                o[0][s * STEP + i] += v;
                o[1][s * STEP + i] += v;
            }
        }
    }
}

fn bass(o: &mut Pair) {
    let (n, b) = ([36, 36, 48, 36, 43, 36, 48, 46], [0, -4, 0, -2]);
    let (mut a, mut z) = (0.0f32, 0.0f32);
    for s in 0..32 {
        let f = hz(n[s % 8] + b[s >> 3]);
        let len = STEP * 2;
        let mut p = 0.0f32;
        for i in 0..len {
            p = (p + f / SR as f32) % 1.0;
            let x = (2.0 * p - 1.0) * 0.6 + (TAU * p).sin() * 0.6;
            let c = 0.03 + 0.12 * (-(i as f32) / SR as f32 * 9.0).exp();
            let g = (i as f32 / 120.0).min((len - i) as f32 / 300.0).min(1.0);
            a += c * (x - a);
            z += c * (a - z);
            for c in o.iter_mut() {
                c[s * len + i] = z * g * 0.6;
            }
        }
    }
}

fn keys(o: &mut Pair) {
    let c = [
        [60, 63, 67, 70],
        [56, 60, 63, 67],
        [58, 62, 65, 69],
        [55, 58, 62, 65],
    ];
    for (s, notes) in c.iter().enumerate() {
        for (k, m) in notes.iter().enumerate() {
            let (f, w) = (hz(*m), if k % 2 == 1 { 0.85 } else { 0.2 });
            let (mut p, mut q) = (k as f32 * 0.13, k as f32 * 0.31);
            let (mut a, mut b, mut c, mut d) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
            for i in 0..BAR {
                p = (p + f * 1.004 / SR as f32) % 1.0;
                q = (q + f * 0.996 / SR as f32) % 1.0;
                let cut = 0.1 + 0.1 * (TAU * i as f32 / BAR as f32).sin();
                let e = (i as f32 / 900.0).min((BAR - i) as f32 / 1200.0).min(1.0);
                let pump = ((i % (STEP * 4)) as f32 / (STEP * 3) as f32).min(1.0);
                let g = e * 0.12 * (0.55 + 0.45 * pump);
                let (x, y) = (2.0 * p - 1.0, 2.0 * q - 1.0);
                a += cut * (x - a);
                b += cut * (a - b);
                c += cut * (y - c);
                d += cut * (c - d);
                o[0][s * BAR + i] += (b * w + d * (1.0 - w)) * g * 1.7;
                o[1][s * BAR + i] += (d * w + b * (1.0 - w)) * g * 1.7;
            }
        }
    }
}

fn hats(o: &mut Pair) {
    let (mut r, mut q) = (Rng(4), Rng(9));
    for s in 0..64 {
        let (off, sn, odd) = (s % 4 == 2, s % 8 == 4, s % 2 == 1);
        let g = if sn {
            0.34
        } else if off {
            0.2
        } else if odd {
            0.06
        } else {
            0.1
        };
        let d = if sn {
            17.0
        } else if off {
            14.0
        } else {
            60.0
        };
        let pl = if sn {
            0.9
        } else if odd {
            0.45
        } else {
            1.0
        };
        let pr = if sn || odd { 1.0 } else { 0.6 };
        let h = if sn { 0.93 } else { 0.62 };
        let (mut x1, mut y1, mut x2, mut y2) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        for i in 0..(0.3 * SR as f32) as usize {
            if s * STEP + i >= LEN {
                break;
            }
            let u = r.next() * 2.0 - 1.0;
            let v = u * 0.6 + (q.next() * 2.0 - 1.0) * 0.5;
            let t = i as f32 / SR as f32;
            let e = g * (-t * d).exp();
            y1 = h * (y1 + u - x1);
            x1 = u;
            y2 = h * (y2 + v - x2);
            x2 = v;
            let body = if sn {
                (TAU * 190.0 * t).sin() * (-t * 30.0).exp() * 0.3
            } else {
                0.0
            };
            o[0][s * STEP + i] += y1 * e * pl + body;
            o[1][s * STEP + i] += y2 * e * pr + body;
        }
    }
}

/// La maitre, puis Kick, Bass, Keys, Drums.
fn song() -> &'static [Pair; 5] {
    static S: OnceLock<[Pair; 5]> = OnceLock::new();
    S.get_or_init(|| {
        let new = || [vec![0.0f32; LEN], vec![0.0f32; LEN]];
        let mut t = [new(), new(), new(), new(), new()];
        kick(&mut t[1]);
        bass(&mut t[2]);
        keys(&mut t[3]);
        hats(&mut t[4]);
        let g = [0.8, 0.85, 1.0, 0.8];
        let mut m = new();
        for c in 0..2 {
            for i in 0..LEN {
                let v: f32 = (0..4).map(|k| t[k + 1][c][i] * g[k]).sum();
                m[c][i] = (v * 0.85).tanh() * 0.93;
            }
        }
        t[0] = m;
        t
    })
}

// --- Le banc ---

pub(crate) struct Bench {
    pub v: View,
    s: Surface,
    k: Scratch,
    text: TextCache,
    icons: IconCache,
    th: Theme,
    w: f32,
    h: f32,
    chips: Vec<Chip>,
    srcs: Vec<(u32, Source)>,
    pos: usize,
    /// La boucle joue (sinon, du silence arrive).
    sound: bool,
    playing: bool,
}

/// La, dans la troisieme mesure, tombe l'image de la maquette.
const HERE: usize = (LEN as f64 * 0.638) as usize;

fn chip(id: u32, name: &str, c: Option<Color>) -> Chip {
    Chip {
        id,
        name: name.into(),
        color: c,
        selected: false,
    }
}

impl Bench {
    fn new(w: f32, h: f32, scale: f32, on: &[u32]) -> Bench {
        let faces = ["Segoe UI", "Consolas", "Segoe UI", "Segoe UI Symbol"];
        Bench {
            v: View::new(),
            s: Surface::new(w as i32, h as i32),
            k: Scratch::default(),
            text: TextCache::new(Box::new(GdiGlyphs::new(&faces))),
            icons: IconCache::default(),
            th: Theme {
                bg: rgb(0x32, 0x32, 0x32),
                accent: rgb(0x1a, 0xbc, 0x98),
                ..Theme::dark(scale)
            },
            w,
            h,
            chips: vec![
                chip(0, "Master", None),
                chip(1, "Kick", Some(rgb(0xe0, 0x70, 0x5a))),
                chip(2, "Bass", Some(rgb(0x5a, 0xa0, 0xe0))),
                chip(3, "Keys", Some(rgb(0xa9, 0x85, 0xd8))),
                chip(4, "Drums", Some(rgb(0xd6, 0xb3, 0x4c))),
            ],
            srcs: on.iter().map(|i| (*i, Source::new())).collect(),
            pos: 0,
            sound: true,
            playing: true,
        }
    }

    fn views(mut self, v: [Kind; 5]) -> Bench {
        let n: Vec<String> = v.iter().map(|k| k.name().to_lowercase()).collect();
        self.v
            .set_text(&format!("scope1|views={}|full={}", n.join(","), n[0]));
        self
    }

    fn push(&mut self, n: usize) {
        for (id, s) in &mut self.srcs {
            let [l, r] = &song()[*id as usize];
            let mut i = 0;
            while i < n {
                let m = (n - i).min(256);
                let at = (self.pos + i) % LEN;
                let m = m.min(LEN - at);
                let end = self.pos + i + m - 1;
                let beat = Beat {
                    playing: self.playing,
                    bar: (end / BAR) as i64,
                    in_bar: (end % BAR) as f64 / (STEP * 4) as f64,
                    bar_len: 4.0,
                    bpm: 60.0 * SR as f64 / (STEP * 4) as f64,
                };
                if self.sound {
                    s.push(SR as f64, &l[at..at + m], &r[at..at + m], beat);
                } else {
                    let z = [0.0; 256];
                    s.push(SR as f64, &z[..m], &z[..m], beat);
                }
                i += m;
            }
        }
        self.pos += n;
    }

    fn data<T>(&mut self, f: impl FnOnce(&mut View, &Data, &Theme) -> T) -> T {
        let srcs: Vec<(u32, &Source)> = self.srcs.iter().map(|(i, s)| (*i, s)).collect();
        let d = Data {
            chips: &self.chips,
            srcs: &srcs,
        };
        f(&mut self.v, &d, &self.th)
    }

    /// Une image : ce que fait le module. Rend si ca bouge encore, et les
    /// zones redessinees.
    fn frame(&mut self, dt: f32) -> (bool, Vec<R>) {
        self.push((dt * SR as f32) as usize);
        let more = self.data(|v, d, _| v.advance(d, dt));
        (more, self.paint())
    }

    fn paint(&mut self) -> Vec<R> {
        if !self.v.dirty() {
            return Vec::new();
        }
        let hurt = self.v.take_damage(self.w, self.h);
        let srcs: Vec<(u32, &Source)> = self.srcs.iter().map(|(i, s)| (*i, s)).collect();
        let d = Data {
            chips: &self.chips,
            srcs: &srcs,
        };
        for r in &hurt {
            let mut cv = Canvas::new(&mut self.s, &mut self.k);
            if cv.push_clip(r.x, r.y, r.w, r.h) {
                let (w, h) = (self.w, self.h);
                self.v
                    .draw(&mut cv, &mut self.text, &mut self.icons, &self.th, &d, w, h);
            }
            cv.pop_clip();
        }
        hurt
    }

    /// Joue jusqu'a l'image de la maquette.
    fn play(mut self) -> Bench {
        self.paint();
        let n = 7 * 60;
        self.pos = 2 * LEN + HERE - n * 735;
        for _ in 0..n {
            self.frame(1.0 / 60.0);
        }
        self
    }

    fn ev(&mut self, e: Ev) -> Vec<Act> {
        self.data(|v, d, th| v.event(d, th, &e))
    }

    fn mv(&mut self, x: f32, y: f32) {
        let mods = Mods::default();
        self.ev(Ev::Move { x, y, mods });
    }

    fn click(&mut self, x: f32, y: f32, b: Button, dbl: bool, mods: Mods) -> Vec<Act> {
        self.mv(x, y);
        let mut v = self.ev(Ev::Down { x, y, b, dbl, mods });
        v.extend(self.ev(Ev::Up { x, y, b, mods }));
        v
    }

    fn on(&mut self, t: T) -> Vec<Act> {
        let (x, y) = self
            .v
            .spot(t)
            .unwrap_or_else(|| panic!("{t:?} introuvable"));
        self.click(x, y, Button::Left, false, Mods::default())
    }

    fn key(&mut self, vk: u32) -> Vec<Act> {
        let mods = Mods::default();
        self.ev(Ev::Key {
            vk,
            mods,
            text: None,
        })
    }

    fn shot(&mut self, name: &str) {
        self.v.mark();
        self.paint();
        save(&self.s, name);
    }
}

fn save(s: &Surface, name: &str) {
    let p = std::env::temp_dir().join(format!("cp_scope_{name}.png"));
    std::fs::write(&p, png::encode(s)).unwrap();
    println!("{}", p.display());
}

const MIX: [Kind; 5] = [
    Kind::Spectrum,
    Kind::Goniometer,
    Kind::Spectrogram,
    Kind::Notes,
    Kind::Loudness,
];

// --- Les planches ---

#[test]
fn plates_of_the_window() {
    let mut b = Bench::new(1500.0, 960.0, 1.5, &[0]).views(MIX).play();
    b.shot("mix");
    // Les quatre autres vues, a la meme taille.
    let v = [
        Kind::Wave,
        Kind::Field,
        Kind::Terrain,
        Kind::Bloom,
        Kind::Loudness,
    ];
    Bench::new(1500.0, 960.0, 1.5, &[0])
        .views(v)
        .play()
        .shot("mix2");
    Bench::new(1500.0, 960.0, 1.5, &[1, 2])
        .views(MIX)
        .play()
        .shot("two");
    Bench::new(594.0, 1500.0, 1.5, &[0])
        .views(MIX)
        .play()
        .shot("side");
    Bench::new(396.0, 1000.0, 1.0, &[0])
        .views(MIX)
        .play()
        .shot("396");
    Bench::new(700.0, 500.0, 1.0, &[0])
        .views(MIX)
        .play()
        .shot("700");
    Bench::new(1900.0, 260.0, 1.0, &[0])
        .views(MIX)
        .play()
        .shot("low260");
    Bench::new(1900.0, 180.0, 1.0, &[0])
        .views(MIX)
        .play()
        .shot("low180");
    Bench::new(1900.0, 260.0, 1.5, &[0])
        .views(MIX)
        .play()
        .shot("low260_150");
    let mut b = Bench::new(1500.0, 960.0, 1.5, &[0]).views(MIX);
    b.sound = false;
    b.playing = false;
    b.play().shot("empty");
}

#[test]
fn plates_of_the_full_screen() {
    for k in Kind::ALL {
        let mut b = Bench::new(2160.0, 1215.0, 1.5, &[0]);
        b.v.set_text(&format!("scope1|full={}", k.name().to_lowercase()));
        b.v.set_full(true);
        b = b.play();
        if k == Kind::Bloom {
            b.mv(900.0, 600.0);
        }
        b.shot(&format!("show_{}", k.name().to_lowercase()));
    }
}

// --- Les gestes ---

const CTRL: Mods = Mods {
    shift: false,
    ctrl: true,
    alt: false,
    win: false,
};

fn still(w: f32, h: f32, scale: f32, on: &[u32]) -> Bench {
    let mut b = Bench::new(w, h, scale, on).views(MIX);
    b.pos = LEN + HERE;
    b.paint();
    for _ in 0..12 {
        b.frame(1.0 / 60.0);
    }
    b
}

/// Dessine tout de suite ce qu'un geste a change.
fn seen(b: &mut Bench) {
    b.paint();
}

#[test]
fn a_chip_shows_its_track_alone_and_ctrl_adds_a_second() {
    let mut b = still(1000.0, 640.0, 1.0, &[0]);
    assert_eq!(b.on(T::Chip(1)), [Act::Watch(vec![1])]);
    assert_eq!(b.on(T::Chip(0)), [], "deja seule");
    let (x, y) = b.v.spot(T::Chip(2)).unwrap();
    assert_eq!(
        b.click(x, y, Button::Left, false, CTRL),
        [Act::Watch(vec![0, 2])]
    );
    let mut b = still(1000.0, 640.0, 1.0, &[1, 2]);
    let (x, y) = b.v.spot(T::Chip(1)).unwrap();
    // Ctrl sur l'une des deux l'enleve ; sur une troisieme, elle remplace la
    // seconde ; un clic simple garde elle seule.
    assert_eq!(
        b.click(x, y, Button::Left, false, CTRL),
        [Act::Watch(vec![2])]
    );
    let (x, y) = b.v.spot(T::Chip(4)).unwrap();
    assert_eq!(
        b.click(x, y, Button::Left, false, CTRL),
        [Act::Watch(vec![1, 4])]
    );
    assert_eq!(b.on(T::Chip(2)), [Act::Watch(vec![2])]);
}

#[test]
fn too_many_tracks_hide_behind_a_count() {
    let mut b = Bench::new(700.0, 500.0, 1.0, &[0, 9]).views(MIX);
    b.srcs[1].1 = Source::new();
    for i in 5..40 {
        b.chips
            .push(chip(i, &format!("Track with a name {i}"), None));
    }
    b.chips[30].selected = true;
    let sel = b.chips[30].id;
    b.sound = false;
    b.v.mark();
    b.paint();
    // La maitre, la regardee, la choisie ne se cachent jamais.
    for id in [0, 9, sel] {
        assert!(b.v.spot(T::Chip(id)).is_some(), "{id}");
    }
    assert!(b.v.spot(T::Chip(25)).is_none());
    let (x, y) = b.v.spot(T::More).unwrap();
    let add = |v: &[Act]| match v {
        [Act::Tracks { add, x: ax, y: ay }] => {
            assert!((ax - x).abs() < 2.0 && *ay > y + 20.0);
            *add
        }
        v => panic!("{v:?}"),
    };
    assert!(!add(&b.click(x, y, Button::Left, false, Mods::default())));
    assert!(add(&b.click(x, y, Button::Left, false, CTRL)));
    b.mv(x, y);
    let tip = b.data(|v, d, _| v.tip(d)).unwrap();
    assert!(tip.ends_with("more tracks"), "{tip}");
    b.shot("many");
    // De cote aussi.
    let chips = b.chips.clone();
    let mut b = Bench::new(396.0, 1000.0, 1.0, &[0, 9]).views(MIX);
    b.sound = false;
    b.chips = chips;
    b.paint();
    b.shot("many_side");
    for id in [0, 9, sel] {
        assert!(b.v.spot(T::Chip(id)).is_some(), "{id}");
    }
    let (x, _) = b.v.spot(T::Note).unwrap();
    assert!(x < 396.0 - 80.0);
}

#[test]
fn a_view_is_chosen_in_the_palette_and_never_twice() {
    let mut b = still(1000.0, 640.0, 1.0, &[0]);
    assert_eq!(b.on(T::Title(0)), []);
    seen(&mut b);
    b.shot("palette");
    assert_eq!(b.v.key_route(vk::ESCAPE, Mods::default()), KeyRoute::Eat);
    // Notes etait a la quatrieme place : les deux s'echangent.
    let r = b.v.pal_cell(Kind::Notes as usize);
    let out = b.click(r.x + 5.0, r.y + 5.0, Button::Left, false, Mods::default());
    assert_eq!(out, [Act::Keep]);
    let t = b.v.text();
    assert!(
        t.contains("views=notes,goniometer,spectrogram,spectrum,loudness"),
        "{t}"
    );
    // Echap et un clic dehors ferment sans rien changer.
    for how in 0..2 {
        b.on(T::Title(2));
        let out = if how == 0 {
            b.key(vk::ESCAPE)
        } else {
            b.click(990.0, 630.0, Button::Left, false, Mods::default())
        };
        assert_eq!(out, []);
        assert!(b.v.pal.is_none() && b.v.text() == t);
    }
    // Un chiffre choisit aussi.
    b.on(T::Title(0));
    assert_eq!(b.key(0x39), [Act::Keep]);
    assert!(b.v.text().contains("views=bloom,"));
}

#[test]
fn a_view_grows_and_comes_back() {
    let mut b = still(1000.0, 640.0, 1.0, &[0]);
    b.on(T::Enlarge(2));
    assert_eq!(b.v.lay().cells().len(), 1);
    seen(&mut b);
    b.shot("big");
    assert_eq!(b.v.key_route(vk::ESCAPE, Mods::default()), KeyRoute::Eat);
    b.key(vk::ESCAPE);
    assert_eq!(b.v.lay().cells().len(), 5);
    assert_eq!(b.v.key_route(vk::ESCAPE, Mods::default()), KeyRoute::Pass);
    let (x, y) = (500.0, 300.0);
    b.click(x, y, Button::Left, true, Mods::default());
    assert_eq!(
        b.v.lay().cells(),
        [(0, cp_gfx::IRect::new(6, 44, 988, 590))]
    );
    b.click(x, y, Button::Left, true, Mods::default());
    assert_eq!(b.v.lay().cells().len(), 5);
}

#[test]
fn seams_are_dragged_kept_and_reset() {
    for (w, h) in [
        (1000.0, 640.0),
        (396.0, 1000.0),
        (1900.0, 260.0),
        (700.0, 500.0),
    ] {
        let mut b = still(w, h, 1.0, &[0]);
        let before = b.v.lay().cells().to_vec();
        let (x, y) = b.v.spot(T::Seam(0)).unwrap();
        let mods = Mods::default();
        b.mv(x, y);
        let across = b.data(|v, _, _| v.cursor()) == Pointer::ResizeWE;
        b.ev(Ev::Down {
            x,
            y,
            b: Button::Left,
            dbl: false,
            mods,
        });
        assert!(b.v.holding());
        let (nx, ny) = if across { (x + 40.0, y) } else { (x, y + 40.0) };
        b.mv(nx, ny);
        let out = b.ev(Ev::Up {
            x: nx,
            y: ny,
            b: Button::Left,
            mods,
        });
        assert_eq!(out, [Act::Keep]);
        let after = b.v.lay().cells().to_vec();
        let grown = |(a, b): (&(usize, cp_gfx::IRect), &(usize, cp_gfx::IRect))| {
            if across { a.1.w - b.1.w } else { a.1.h - b.1.h }
        };
        let most = after.iter().zip(&before).map(grown).max().unwrap();
        assert!((39..=41).contains(&most), "{w}x{h} : {most}");
        // Garde, puis relu.
        let t = b.v.text();
        let mut c = View::new();
        c.set_text(&t);
        assert_eq!(c.text(), t);
        // Un clic qui ne tire pas ne change rien ; un double-clic remet.
        assert_eq!(b.click(nx, ny, Button::Left, false, mods), []);
        assert_eq!(b.click(nx, ny, Button::Left, true, mods), [Act::Keep]);
        assert_eq!(b.v.lay().cells(), before);
    }
}

#[test]
fn what_is_kept_survives_a_damaged_line() {
    let of = |s: &str| {
        let mut v = View::new();
        v.set_text(s);
        v.text()
    };
    let fresh = View::new().text();
    for s in [
        "",
        "scope",
        "harmony|x",
        "scope2|note=0",
        "scope1",
        "scope1|||",
        "scope1|views=notes",
    ] {
        assert_eq!(of(s), fresh, "{s}");
    }
    // Un champ abime garde l'origine, les autres se lisent.
    let t = of("scope1|views=bloom,bloom,wave,field,notes|note=0|target=-15|new=3|full=what");
    assert_eq!(t, fresh.replace("note=1", "note=0"));
    let t = of("scope1|wide=0.5,NaN,0.3,0.4|low=0.2,0.4,0.6,0.8|side=0.9,0.1,0.2,0.3|target=-23");
    assert!(t.contains("low=0.2000,0.4000,0.6000,0.8000") && t.contains("target=-23"));
    assert!(!t.contains("wide=") && !t.contains("side="), "{t}");
}

#[test]
fn a_right_click_opens_the_right_menu() {
    let mut b = still(1000.0, 640.0, 1.0, &[0]);
    let mods = Mods::default();
    let r = b.click(600.0, 20.0, Button::Right, false, mods);
    assert_eq!(r, [Act::PlaceMenu { x: 600.0, y: 20.0 }]);
    // La sonie : remettre a zero, sa cible.
    let pick = |b: &mut Bench, n: usize| {
        let (x, y) = (900.0, 500.0);
        assert_eq!(b.click(x, y, Button::Right, false, mods), []);
        b.paint();
        b.shot("menu");
        let r = b.v.pop.as_ref().unwrap().rects()[0];
        let row = 24.0;
        b.click(
            r.x + 20.0,
            r.y + 4.0 + row * (n as f32 + 0.5),
            Button::Left,
            false,
            mods,
        )
    };
    assert_eq!(pick(&mut b, 0), [Act::ResetLoudness]);
    assert!(b.v.pop.is_none());
    // Un menu demande par le module rend son choix.
    b.v.open_place_menu(vec![cp_ui::pop::Entry::item(7, "Dock")], 50.0, 50.0);
    b.paint();
    let r = b.v.pop.as_ref().unwrap().rects()[0];
    let out = b.click(r.x + 20.0, r.y + 12.0, Button::Left, false, mods);
    assert_eq!(out, [Act::PlacePick(7)]);
}

#[test]
fn the_full_screen_shows_one_view_and_hides_its_bar() {
    let mut b = still(1000.0, 640.0, 1.0, &[0]);
    assert_eq!(b.on(T::Full), [Act::Full(true)]);
    b.v.set_full(true);
    b.paint();
    assert_eq!(b.v.lay().cells().len(), 1);
    assert_eq!(b.key(0x31), [], "elle y est deja");
    assert_eq!(b.key(0x34), [Act::Keep]);
    assert!(b.v.text().contains("full=wave"));
    assert_eq!(b.key(0x31), [Act::Keep]);
    assert_eq!(b.key(vk::LEFT), [Act::Keep]);
    assert!(b.v.text().contains("full=bloom"));
    assert_eq!(b.key(vk::RIGHT), [Act::Keep]);
    assert_eq!(b.key(vk::ESCAPE), [Act::Full(false)]);
    for k in [0x31, 0x39, vk::LEFT, vk::RIGHT, vk::ESCAPE] {
        assert_eq!(b.v.key_route(k, Mods::default()), KeyRoute::Eat);
        assert_eq!(b.v.key_route(k, CTRL), KeyRoute::Pass);
    }
    assert_eq!(b.v.key_route(vk::SPACE, Mods::default()), KeyRoute::Pass);
    // La barre : la souris l'amene, deux secondes l'effacent, meme figee.
    b.mv(500.0, 300.0);
    assert_eq!(b.v.show, 1.0);
    assert_eq!(b.on(T::Show(6)), [Act::Keep]);
    b.mv(500.0, 300.0);
    let mut t = 0.0;
    while b.v.show > 0.0 {
        assert!(b.frame(1.0 / 60.0).0);
        t += 1.0 / 60.0;
        assert!(t < 3.0);
    }
    assert!(t > 2.0, "{t}");
    // Windows redit la meme place : elle ne revient pas.
    b.mv(500.0, 300.0);
    assert_eq!(b.v.show, 0.0);
    b.mv(501.0, 300.0);
    assert_eq!(b.v.show, 1.0);
    assert_eq!(b.on(T::ShowExit), [Act::Full(false)]);
    assert_eq!(
        b.click(500.0, 200.0, Button::Left, true, Mods::default()),
        [Act::Full(false)]
    );
    b.v.set_full(false);
    assert_eq!(b.v.lay().cells().len(), 5);
}

#[test]
fn a_frozen_picture_stays_and_can_be_read() {
    let mut b = still(1000.0, 640.0, 1.0, &[0]);
    b.on(T::Freeze);
    b.paint();
    let was = b.s.px.clone();
    for _ in 0..20 {
        let (more, hurt) = b.frame(1.0 / 60.0);
        assert!(!more && hurt.is_empty());
    }
    b.v.mark();
    b.paint();
    assert!(b.s.px == was, "l'image a bouge");
    // Le survol lit, et ne redessine que son panneau.
    b.mv(300.0, 200.0);
    let hurt = b.paint();
    assert_eq!(hurt.len(), 2, "{hurt:?}");
    assert!(b.s.px != was);
    b.shot("frozen_hover");
    // Une autre vue, choisie sur l'image figee, se remplit de ce son.
    for (k, c) in Kind::ALL.iter().enumerate() {
        b.on(T::Title(0));
        b.key(0x31 + k as u32);
        b.paint();
        b.shot(&format!("frozen_{k}"));
        let r = b.v.lay().cells()[0].1;
        // Tout ce qui n'est pas la teinte la plus courante, le fond.
        let mut n = std::collections::HashMap::new();
        for y in (r.y + 40..r.bottom() - 4).step_by(3) {
            for x in (r.x + 4..r.right() - 4).step_by(3) {
                *n.entry(b.s.get(x, y)).or_insert(0) += 1;
            }
        }
        let ink = n.values().sum::<i32>() - n.values().max().unwrap();
        assert!(ink > 60, "{c:?} est vide ({ink})");
    }
    b.on(T::Freeze);
    assert!(b.frame(1.0 / 60.0).0);
}

#[test]
fn silence_falls_and_stops_and_the_sound_wakes_it() {
    for views in [
        MIX,
        [
            Kind::Wave,
            Kind::Field,
            Kind::Terrain,
            Kind::Bloom,
            Kind::Loudness,
        ],
    ] {
        let mut b = Bench::new(1000.0, 640.0, 1.0, &[0, 3]).views(views);
        b.pos = LEN + HERE;
        b.paint();
        for _ in 0..90 {
            assert!(b.frame(1.0 / 60.0).0);
        }
        b.sound = false;
        let mut n = 0;
        while b.frame(1.0 / 60.0).0 {
            n += 1;
            assert!(n < 60 * 14, "ne s'arrete jamais");
        }
        // Rien ne revient tout seul, et le tic lent dit « rien ».
        for _ in 0..10 {
            let (more, hurt) = b.frame(1.0 / 60.0);
            assert!(!more && hurt.is_empty(), "{hurt:?}");
        }
        b.push(700);
        assert!(!b.data(|v, d, _| v.advance(d, 0.0)));
        b.shot(if views == MIX { "silence" } else { "silence2" });
        b.sound = true;
        b.push(700);
        assert!(b.data(|v, d, _| v.advance(d, 0.0)), "le son revient");
        assert!(b.frame(1.0 / 60.0).0);
    }
    // Rien n'arrive plus du tout (le moteur s'est arrete) : tout retombe
    // aussi.
    let mut b = still(1000.0, 640.0, 1.0, &[0]);
    let mut n = 0;
    while b.data(|v, d, _| v.advance(d, 1.0 / 60.0)) {
        b.paint();
        n += 1;
        assert!(n < 60 * 14, "ne s'arrete jamais");
    }
    assert!(n > 20);
}

#[test]
fn another_track_starts_clean() {
    let mut b = still(1000.0, 640.0, 1.0, &[0]);
    b.srcs = vec![(3, Source::new())];
    b.sound = false;
    let mut fresh = Bench::new(1000.0, 640.0, 1.0, &[3]).views(MIX);
    fresh.sound = false;
    for x in [&mut b, &mut fresh] {
        x.pos = 0;
        x.playing = false;
        x.mv(-1.0, -1.0);
        x.ev(Ev::Leave);
        x.frame(1.0 / 60.0);
        x.v.mark();
        x.paint();
    }
    assert!(b.s.px == fresh.s.px, "il reste de l'ancienne");
    // La meme piste qui recommence (le module a vide sa source).
    let mut b = still(1000.0, 640.0, 1.0, &[0]);
    b.srcs[0].1.reset();
    b.sound = false;
    b.frame(1.0 / 60.0);
    assert!(!b.v.data_left());
}

#[test]
fn only_what_moves_is_redrawn() {
    let mut b = still(1000.0, 640.0, 1.0, &[0]);
    // Le nom d'une piste sous la souris : la barre seule, image figee.
    b.on(T::Freeze);
    b.paint();
    let (x, y) = b.v.spot(T::Chip(3)).unwrap();
    b.mv(x, y);
    let hurt = b.paint();
    assert!(hurt.iter().all(|r| r.bottom() <= 44.0), "{hurt:?}");
    // Un dessin partiel rend la meme image qu'un dessin entier.
    b.on(T::Freeze);
    for _ in 0..30 {
        b.frame(1.0 / 60.0);
    }
    let part = b.s.px.clone();
    b.v.mark();
    b.paint();
    let bad = part.iter().zip(&b.s.px).filter(|(a, b)| a != b).count();
    assert_eq!(bad, 0);
}

#[test]
fn the_tabs_of_the_docker_switch_close_and_pull() {
    let mut b = still(1000.0, 640.0, 1.0, &[0]);
    b.v.dock.shown = true;
    b.v.dock.names = vec!["Scope".into(), "Harmony".into()];
    b.v.dock.active = 0;
    b.v.mark();
    b.paint();
    b.shot("tabs");
    let (x, y, w, h) = b.v.tab_rect();
    // Les panneaux s'arretent au-dessus.
    let foot =
        b.v.lay()
            .cells()
            .iter()
            .map(|c| c.1.bottom())
            .max()
            .unwrap();
    assert!(foot as f32 <= y, "{foot} {y}");
    let mods = Mods::default();
    let (hx, hy) = (x + w - 40.0, y + h * 0.5);
    assert!(b.v.on_tab(hx, hy));
    assert_eq!(
        b.click(hx, hy, Button::Left, false, mods),
        [Act::DockSwitch(1)]
    );
    assert_eq!(
        b.click(hx, hy, Button::Right, false, mods),
        [Act::PlaceMenu { x: hx, y: hy }]
    );
    assert_eq!(
        b.click(hx, hy, Button::Middle, false, mods),
        [Act::DockClose(1)]
    );
    let (gx, gy) = (x + 20.0, hy);
    b.mv(gx, gy);
    b.ev(Ev::Down {
        x: gx,
        y: gy,
        b: Button::Left,
        dbl: false,
        mods,
    });
    let out = b.ev(Ev::Move {
        x: gx + 60.0,
        y: gy - 60.0,
        mods,
    });
    assert_eq!(out, [Act::DockGrab]);
}

/// Le survol lit : une planche par vue, la souris dedans.
#[test]
fn plates_of_the_hover() {
    let mut b = Bench::new(1500.0, 960.0, 1.5, &[1, 2]).views(MIX).play();
    b.mv(380.0, 300.0);
    b.shot("hover_two");
    let all = [
        (0, 420.0, 300.0, "spectrum"),
        (1, 1240.0, 350.0, "gonio"),
        (2, 200.0, 800.0, "gram"),
        (3, 690.0, 705.0, "notes"),
        (4, 1150.0, 850.0, "loud"),
    ];
    let mut b = Bench::new(1500.0, 960.0, 1.5, &[0]).views(MIX).play();
    for (i, x, y, n) in all {
        b.mv(x, y);
        assert_eq!(b.v.hover, Some(T::Body(i)));
        b.shot(&format!("hover_{n}"));
    }
    let v = [
        Kind::Wave,
        Kind::Field,
        Kind::Terrain,
        Kind::Bloom,
        Kind::Loudness,
    ];
    let mut b = Bench::new(1500.0, 960.0, 1.5, &[0]).views(v).play();
    for (x, y, n) in [
        (420.0, 300.0, "wave"),
        (1100.0, 400.0, "field"),
        (250.0, 860.0, "terrain"),
    ] {
        b.mv(x, y);
        b.shot(&format!("hover_{n}"));
    }
}

/// Les petites vues, aux places de la maquette (transport, Master, EQ 3).
#[test]
fn plates_of_the_minis() {
    let s = 1.5;
    let mut b = Bench::new(396.0, 300.0, 1.0, &[0]);
    let mut m = mini::Mini::default();
    for _ in 0..240 {
        b.push(SR / 60);
        m.advance(&b.srcs[0].1, 1.0 / 60.0);
    }
    let tk = Tokens::of(&Theme::dark(s));
    let mut out = Surface::new(1100, 360);
    let mut k = Scratch::default();
    let mut cv = Canvas::new(&mut out, &mut k);
    cv.fill_rect(0.0, 0.0, 1100.0, 360.0, cp_gfx::rgb(58, 58, 58));
    let at = |x: f32, y: f32, w: f32, h: f32| R::new(x * s, y * s, w * s, h * s);
    let bed = |cv: &mut Canvas, r: R| {
        cv.fill_rect(r.x, r.y, r.w, r.h, cp_gfx::rgb(36, 36, 36));
    };
    bed(&mut cv, at(10.0, 10.0, 240.0, 28.0));
    m.bars(&mut cv, &tk, at(12.0, 13.0, 236.0, 23.0), None);
    bed(&mut cv, at(256.0, 10.0, 28.0, 28.0));
    m.gonio(&mut cv, &tk, at(256.0, 10.0, 28.0, 28.0), tk.c.accent);
    bed(&mut cv, at(10.0, 60.0, 70.0, 70.0));
    m.gonio(&mut cv, &tk, at(10.0, 60.0, 70.0, 70.0), tk.c.accent);
    bed(&mut cv, at(10.0, 136.0, 70.0, 34.0));
    m.bars(&mut cv, &tk, at(12.0, 139.0, 67.0, 29.0), None);
    bed(&mut cv, at(100.0, 60.0, 160.0, 34.0));
    m.bars(
        &mut cv,
        &tk,
        at(102.0, 63.0, 156.0, 29.0),
        Some(tk.c.accent),
    );
    // La courbe, comme derriere un egaliseur.
    let r = at(300.0, 10.0, 420.0, 220.0);
    bed(&mut cv, r);
    let mut c = vec![0.0f32; r.w as usize];
    m.curve(20.0, 20_000.0, &mut c);
    for (x, v) in c.iter().enumerate() {
        let y = r.h * (1.0 - ((v + 66.0) / 66.0).clamp(0.0, 1.0));
        cv.fill_rect(r.x + x as f32, r.y + y, 1.0, r.h - y, tk.c.accent.fade(0.3));
    }
    save(&out, "minis");
}

/// Des accords joues (trois harmoniques par note), nommes par la vue.
#[test]
fn played_chords_are_named() {
    let songs: [(&[i32], &str); 6] = [
        (&[38, 53, 57, 60], "Dm7"),
        (&[43, 58, 62, 65], "Gm7"),
        (&[36, 52, 55, 59], "Cmaj7"),
        (&[43, 59, 62, 65], "G7"),
        (&[45, 57, 60, 64], "Am"),
        (&[53, 57, 60], "F"),
    ];
    for sr in [44_100, 48_000, 96_000] {
        for (notes, name) in songs {
            let mut b = Bench::new(396.0, 700.0, 1.0, &[0]).views(MIX);
            b.sound = false;
            let n = sr / 60;
            let mut x = vec![0.0f32; n];
            for k in 0..150 {
                for (i, x) in x.iter_mut().enumerate() {
                    let t = (k * n + i) as f64 / sr as f64;
                    *x = notes
                        .iter()
                        .flat_map(|m| (1..4).map(move |h| (*m, h)))
                        .map(|(m, h)| {
                            let f = hz(m) as f64 * h as f64;
                            ((f * t).fract() as f32 * TAU).sin() * 0.12 / (h * h) as f32
                        })
                        .sum();
                }
                b.srcs[0].1.push(sr as f64, &x, &x, Beat::default());
                b.data(|v, d, _| v.advance(d, 1.0 / 60.0));
                b.paint();
            }
            assert_eq!(b.v.chord().as_deref(), Some(name), "{sr} Hz");
        }
    }
}

/// Ce que coute une image, dessinee entiere (la copie a l'ecran en plus).
/// `cargo test -p cp_scope --release -- --ignored --nocapture cost`
#[test]
#[ignore = "une mesure, pas une verite"]
fn cost_of_a_frame() {
    let run = |name: &str, mut b: Bench| {
        b.pos = LEN;
        b.paint();
        for _ in 0..90 {
            b.frame(1.0 / 60.0);
        }
        let mut t = Vec::new();
        for _ in 0..240 {
            b.push(SR / 60);
            let t0 = std::time::Instant::now();
            b.data(|v, d, _| v.advance(d, 1.0 / 60.0));
            let t1 = t0.elapsed();
            b.paint();
            t.push((t0.elapsed().as_secs_f64() * 1e3, t1.as_secs_f64() * 1e3));
        }
        t.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (m, w) = (t[t.len() / 2], t[t.len() * 95 / 100]);
        println!(
            "{name:<34} {:6.2} ms  (calcul {:5.2})  95 % {:6.2}",
            m.0, m.1, w.0
        );
    };
    for k in Kind::ALL {
        let mut b = Bench::new(480.0, 300.0, 1.0, &[0]);
        b.v.set_full(true);
        b.v.set_text(&format!("scope1|full={}", k.name().to_lowercase()));
        run(&format!("{} 480x300", k.name()), b);
    }
    let rest = [
        Kind::Wave,
        Kind::Field,
        Kind::Terrain,
        Kind::Bloom,
        Kind::Loudness,
    ];
    run(
        "Fenetre 1500x960",
        Bench::new(1500.0, 960.0, 1.5, &[0]).views(MIX),
    );
    run(
        "  les autres vues",
        Bench::new(1500.0, 960.0, 1.5, &[0]).views(rest),
    );
    run(
        "  deux sources",
        Bench::new(1500.0, 960.0, 1.5, &[1, 2]).views(MIX),
    );
    run(
        "Docker 1900x260",
        Bench::new(1900.0, 260.0, 1.0, &[0]).views(MIX),
    );
    for k in Kind::ALL {
        let mut b = Bench::new(2560.0, 1440.0, 1.5, &[0]);
        b.v.set_full(true);
        b.v.set_text(&format!("scope1|full={}", k.name().to_lowercase()));
        run(&format!("{} 2560x1440", k.name()), b);
    }
    // Les petites vues, et le repos.
    let mut b = Bench::new(396.0, 300.0, 1.0, &[0]);
    let mut m = mini::Mini::default();
    let mut t = std::time::Duration::ZERO;
    for _ in 0..240 {
        b.push(SR / 60);
        let t0 = std::time::Instant::now();
        m.advance(&b.srcs[0].1, 1.0 / 60.0);
        t += t0.elapsed();
    }
    println!(
        "mini, une image                    {:6.3} ms",
        t.as_secs_f64() * 1e3 / 240.0
    );
    let mut s = Source::new();
    let (l, r) = (&song()[0][0], &song()[0][1]);
    let t0 = std::time::Instant::now();
    s.push(SR as f64, l, r, Beat::default());
    let n = l.len() as f64 / SR as f64;
    println!(
        "Source::push, une seconde de son   {:6.3} ms",
        t0.elapsed().as_secs_f64() * 1e3 / n
    );
}

/// La lumiere garde sa presence quand la surface grandit : la part de pixels
/// nettement allumes, d'un petit panneau au plein ecran.
#[test]
fn light_keeps_its_presence_in_large() {
    let share = |k: Kind, w: f32, h: f32, s: f32| {
        let mut b = Bench::new(w, h, s, &[0]);
        b.v.set_full(true);
        b.v.set_text(&format!("scope1|full={}", k.name().to_lowercase()));
        let b = b.play();
        // Plus clair que le fond et que ses reperes.
        let lit = |p: &&u32| (0..3).any(|c| (**p >> (8 * c)) & 255 > 84);
        b.s.px.iter().filter(lit).count() as f32 / b.s.px.len() as f32
    };
    for k in [Kind::Goniometer, Kind::Field, Kind::Notes] {
        let small = share(k, 480.0, 300.0, 1.0);
        for (w, h, s) in [(2160.0, 1215.0, 1.5), (1920.0, 1080.0, 1.0)] {
            let big = share(k, w, h, s);
            println!("{} : {small:.4} -> {big:.4}", k.name());
            assert!(big > small * 0.7, "{k:?} s'eteint : {small} -> {big}");
        }
    }
}
