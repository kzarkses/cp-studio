//! La vue pilotee hors de REAPER : les vraies polices (GDI), des gestes, et
//! des planches PNG dans `%TEMP%` (cp_session_*.png).

use cp_gfx::text::TextCache;
use cp_gfx::{Canvas, Scratch, Surface, png};
use cp_session::{
    AudioSrc, Clip, Engine, Input, LaneClip, Motion, Note, RecPoll, Session, TrackInfo,
};
use cp_sys::font::GdiGlyphs;
use cp_ui::{Button, Ev, IconCache, Mods, Theme};

use super::*;

mod prises;
mod side;
mod sidechain;

/// Un moteur qui accepte tout et ne joue rien.
struct Null {
    now: i64,
}

impl Engine for Null {
    fn now(&self) -> i64 {
        self.now
    }
    fn srate(&self) -> f64 {
        48000.0
    }
    fn has_lanes(&self) -> bool {
        true
    }
    fn ports(&self) -> u32 {
        128
    }
    fn route(&mut self, _: u32, _: &str) -> bool {
        true
    }
    fn lane_play(&mut self, _: u32, _: &LaneClip, _: f64, _: f64, _: i64) -> bool {
        true
    }
    fn lane_update(&mut self, _: u32, _: &LaneClip) -> bool {
        true
    }
    fn lane_stop(&mut self, _: u32, _: i64) -> bool {
        true
    }
    fn lane_cancel(&mut self, _: u32) {}
    fn lane_rate(&mut self, _: u32, _: f64, _: i64) {}
    fn audio_src(&mut self, _: &str) -> Option<Result<AudioSrc, String>> {
        Some(Ok(AudioSrc {
            clip: 1,
            frames: 96000,
            srate: 48000.0,
            file_bpm: Some(120.0),
        }))
    }
    fn voice_play(
        &mut self,
        _: u32,
        _: &AudioSrc,
        _: i64,
        _: i64,
        _: bool,
        _: f64,
        _: f64,
        _: i64,
    ) -> Option<u32> {
        Some(1)
    }
    fn voice_stop(&mut self, _: u32, _: Option<i64>, _: f64) {}
    fn voice_keep(&mut self, _: u32) {}
    fn voice_rate(&mut self, _: u32, _: f64) {}
    fn midi_rec_start(&mut self, _: i32, _: i64) -> u32 {
        1
    }
    fn midi_rec_stop(&mut self, _: u32, _: i64) {}
    fn midi_rec_take(&mut self, _: u32) -> Option<Vec<(i64, [u8; 3])>> {
        None
    }
    fn audio_rec_start(&mut self, _: i32, _: i32, _: i64) -> u32 {
        1
    }
    fn audio_rec_stop(&mut self, _: u32, _: i64) {}
    fn audio_rec_poll(&mut self, _: u32) -> RecPoll {
        RecPoll::Recording
    }
    fn save_take(&mut self, _: u32, _: &str) -> Option<String> {
        None
    }
}

struct Bench {
    s: Surface,
    k: Scratch,
    t: TextCache,
    icons: IconCache,
    th: Theme,
}

impl Bench {
    fn new(w: i32, h: i32) -> Bench {
        Bench {
            s: Surface::new(w, h),
            k: Scratch::default(),
            t: TextCache::new(Box::new(GdiGlyphs::new(&["Segoe UI", "Consolas"]))),
            icons: IconCache::default(),
            th: Theme::dark(1.0),
        }
    }

    fn draw(&mut self, v: &mut View, ses: &Session, strips: &[Strip], now: i64) {
        let (w, h) = (self.s.w as f32, self.s.h as f32);
        let mut cv = Canvas::new(&mut self.s, &mut self.k);
        v.draw(
            &mut cv,
            &mut self.t,
            &mut self.icons,
            &self.th,
            ses,
            strips,
            now,
            0.0,
            None,
            w,
            h,
        );
    }

    fn shot(&mut self, v: &mut View, ses: &Session, strips: &[Strip], now: i64, name: &str) {
        self.draw(v, ses, strips, now);
        let p = std::env::temp_dir().join(format!("cp_session_{name}.png"));
        std::fs::write(&p, png::encode(&self.s)).unwrap();
    }
}

fn track(g: &str, name: &str, input: Input, color: Option<(u8, u8, u8)>) -> TrackInfo {
    TrackInfo {
        guid: g.into(),
        name: name.into(),
        color,
        armed: false,
        input,
        instrument: false,
        sound: None,
    }
}

fn riff(n: usize) -> Vec<Note> {
    (0..n)
        .map(|k| Note {
            start: k as f64 * 0.5,
            len: 0.4,
            pitch: 48 + (k % 7) as u8,
            vel: 100,
            chan: 0,
            prob: 100,
            mute: false,
        })
        .collect()
}

fn session(e: &mut Null) -> (Session, Vec<Strip>) {
    let mut s = Session::new();
    s.set_tracks(
        e,
        vec![
            track("A", "Drums", Input::Audio(0, 1), Some((0xD0, 0x60, 0x50))),
            track("B", "Bass", Input::Midi(-1), Some((0x50, 0x90, 0xD8))),
            track("C", "Keys", Input::Midi(-1), None),
            track("D", "Guitar", Input::Audio(2, -1), Some((0x6C, 0xC0, 0x5A))),
        ],
    );
    s.sync_clock(e, 0, 0.0, 24000.0, 4.0, false);
    let mut c = Clip::audio(s.fresh_id(), "C:/loops/Beat 120bpm.wav");
    c.bars = 2.0;
    s.put(0, 0, c);
    let mut c = Clip::audio(s.fresh_id(), "C:/loops/Fill.wav");
    c.bars = 1.0;
    c.color = Some(2);
    s.put(0, 1, c);
    for k in 0..3 {
        let mut c = Clip::midi(s.fresh_id(), 1.0 + k as f64, riff(6 + 2 * k));
        c.name = format!("Bass {}", k + 1);
        s.put(1, k, c);
    }
    let mut c = Clip::midi(s.fresh_id(), 4.0, riff(12));
    c.name = "Chords".into();
    c.color = Some(7);
    s.put(2, 0, c);
    s.cols[3].track.armed = true;
    s.cols[1].motion = Motion::MarchWrap;
    let strips = vec![
        Strip {
            vol: 1.0,
            pan: 0.0,
            input: "In 1/2".into(),
            meter: [0.5, 0.45],
            fx: vec![
                ("ReaComp", true).into(),
                ("ReaEQ", false).into(),
                ("ReaDelay", true).into(),
                ("ReaVerb", true).into(),
            ],
            sends: vec![
                SendRow {
                    name: "Reverb bus".into(),
                    vol: 0.5,
                    ..Default::default()
                },
                SendRow {
                    name: "Delay bus".into(),
                    vol: 1.0,
                    mute: true,
                    ..Default::default()
                },
            ],
            ..Default::default()
        },
        Strip {
            vol: 0.5,
            pan: -0.3,
            input: "MIDI All".into(),
            midi_out: "Hydrasynth".into(),
            monitor: 1,
            meter: [0.2, 0.2],
            fx: vec![("Vital", true).into()],
            ..Default::default()
        },
        Strip {
            vol: 0.8,
            pan: 0.4,
            mute: true,
            input: "MIDI All".into(),
            auto: 4,
            ..Default::default()
        },
        Strip {
            vol: 1.2,
            solo: true,
            input: "In 3".into(),
            monitor: 2,
            meter: [0.9, 0.0],
            ..Default::default()
        },
    ];
    (s, strips)
}

fn center(v: &View, ses: &Session, th: &Theme, want: Hit) -> (f32, f32) {
    let (w, h) = v.size;
    let mut y = 0.0;
    while y < h {
        let mut x = 0.0;
        while x < w {
            if v.hit(ses, th, x, y) == want {
                return (x + 3.0, y + 3.0);
            }
            x += 2.0;
        }
        y += 2.0;
    }
    panic!("{want:?} introuvable");
}

fn down(x: f32, y: f32, b: Button, mods: Mods) -> Ev {
    Ev::Down {
        x,
        y,
        b,
        dbl: false,
        mods,
    }
}

fn up(x: f32, y: f32) -> Ev {
    up_m(x, y, Mods::default())
}

fn up_m(x: f32, y: f32, mods: Mods) -> Ev {
    Ev::Up {
        x,
        y,
        b: Button::Left,
        mods,
    }
}

fn mv(x: f32, y: f32, mods: Mods) -> Ev {
    Ev::Move { x, y, mods }
}

fn dbl(x: f32, y: f32) -> Ev {
    Ev::Down {
        x,
        y,
        b: Button::Left,
        dbl: true,
        mods: Mods::default(),
    }
}

const CTRL: Mods = Mods {
    shift: false,
    ctrl: true,
    alt: false,
    win: false,
};
const ALT: Mods = Mods {
    shift: false,
    ctrl: false,
    alt: true,
    win: false,
};
const SHIFT: Mods = Mods {
    shift: true,
    ctrl: false,
    alt: false,
    win: false,
};

#[test]
fn la_grille_au_repos_et_en_jeu() {
    let mut e = Null { now: 0 };
    let (mut ses, strips) = session(&mut e);
    let mut v = View::new();
    let mut b = Bench::new(620, 640);
    b.shot(&mut v, &ses, &strips, 0, "01_au_repos");
    // Une console haute : effets, envois et fader, chacun sa place.
    let mh = v.mixer_h;
    v.mixer_h = 410.0;
    b.shot(&mut v, &ses, &strips, 0, "16_console_haute");
    v.mixer_h = mh;
    // Deux cases lancees, une qui attend, une prise qui attend.
    ses.click(&mut e, 0, 0);
    ses.click(&mut e, 1, 1);
    e.now = 30_000;
    ses.tick(&mut e);
    ses.click(&mut e, 2, 0);
    ses.record(&mut e, 3, 0);
    e.now = 60_000;
    ses.tick(&mut e);
    ses.sel = (1, 1);
    b.shot(&mut v, &ses, &strips, 60_000, "02_en_jeu");
}

#[test]
fn les_gestes_d_une_case() {
    let mut e = Null { now: 0 };
    let (ses, strips) = session(&mut e);
    let mut v = View::new();
    let mut b = Bench::new(620, 640);
    b.draw(&mut v, &ses, &strips, 0);
    let th = Theme::dark(1.0);
    let m = Mods::default();
    // La bande gauche lance.
    let (x, y) = center(
        &v,
        &ses,
        &th,
        Hit::Cell {
            col: 1,
            scene: 0,
            strip: true,
        },
    );
    assert_eq!(
        v.event(&ses, &strips, &th, &down(x, y, Button::Left, m)),
        Some(Act::Click { col: 1, scene: 0 })
    );
    // La bande d'une case vide d'une piste armee enregistre ; pas armee, un
    // message.
    let (x, y) = center(
        &v,
        &ses,
        &th,
        Hit::Cell {
            col: 3,
            scene: 2,
            strip: true,
        },
    );
    assert_eq!(
        v.event(&ses, &strips, &th, &down(x, y, Button::Left, m)),
        Some(Act::Record { col: 3, scene: 2 })
    );
    let (x, y) = center(
        &v,
        &ses,
        &th,
        Hit::Cell {
            col: 2,
            scene: 3,
            strip: true,
        },
    );
    assert!(matches!(
        v.event(&ses, &strips, &th, &down(x, y, Button::Left, m)),
        Some(Act::Hint(_))
    ));
    // Le contenu : un clic ouvre l'editeur.
    let (x, y) = center(
        &v,
        &ses,
        &th,
        Hit::Cell {
            col: 1,
            scene: 0,
            strip: false,
        },
    );
    v.event(&ses, &strips, &th, &down(x + 20.0, y, Button::Left, m));
    assert_eq!(
        v.event(&ses, &strips, &th, &up(x + 20.0, y)),
        Some(Act::Open { col: 1, scene: 0 })
    );
    // Glisser vers une autre case : deplacer ; avec Ctrl : copier.
    let (tx, ty) = center(
        &v,
        &ses,
        &th,
        Hit::Cell {
            col: 2,
            scene: 2,
            strip: false,
        },
    );
    v.event(&ses, &strips, &th, &down(x + 20.0, y, Button::Left, m));
    v.event(
        &ses,
        &strips,
        &th,
        &Ev::Move {
            x: tx + 20.0,
            y: ty,
            mods: m,
        },
    );
    assert!(v.cell_drag().is_some());
    b.shot(&mut v, &ses, &strips, 0, "03_glisser");
    assert_eq!(
        v.event(&ses, &strips, &th, &up(tx + 20.0, ty)),
        Some(Act::Move {
            from: (1, 0),
            to: (2, 2),
            copy: false
        })
    );
    let ctrl = Mods {
        ctrl: true,
        ..Default::default()
    };
    v.event(&ses, &strips, &th, &down(x + 20.0, y, Button::Left, ctrl));
    v.event(
        &ses,
        &strips,
        &th,
        &Ev::Move {
            x: tx + 20.0,
            y: ty,
            mods: ctrl,
        },
    );
    // Ctrl se lit au lacher (comme REAPER) : tenu au lacher, une copie ;
    // relache en route, un deplacement ; enfonce en route, une copie.
    assert!(matches!(
        v.event(&ses, &strips, &th, &up_m(tx + 20.0, ty, ctrl)),
        Some(Act::Move { copy: true, .. })
    ));
    v.event(&ses, &strips, &th, &down(x + 20.0, y, Button::Left, ctrl));
    v.event(&ses, &strips, &th, &mv(tx + 20.0, ty, m));
    assert!(matches!(
        v.event(&ses, &strips, &th, &up(tx + 20.0, ty)),
        Some(Act::Move { copy: false, .. })
    ));
    v.event(&ses, &strips, &th, &down(x + 20.0, y, Button::Left, m));
    v.event(&ses, &strips, &th, &mv(tx + 20.0, ty, ctrl));
    assert_eq!(v.cell_drag(), Some((1, 0, true)), "the ghost says copy");
    assert!(matches!(
        v.event(&ses, &strips, &th, &up_m(tx + 20.0, ty, ctrl)),
        Some(Act::Move { copy: true, .. })
    ));
    // Alt+clic efface ; clic droit : le menu.
    let alt = Mods {
        alt: true,
        ..Default::default()
    };
    assert_eq!(
        v.event(&ses, &strips, &th, &down(x + 20.0, y, Button::Left, alt)),
        Some(Act::Erase { col: 1, scene: 0 })
    );
    assert!(matches!(
        v.event(&ses, &strips, &th, &down(x + 20.0, y, Button::Right, m)),
        Some(Act::CellMenu {
            col: 1,
            scene: 0,
            ..
        })
    ));
    // Glisser hors de la fenetre : vers l'arrangement.
    v.event(&ses, &strips, &th, &down(x + 20.0, y, Button::Left, m));
    v.event(
        &ses,
        &strips,
        &th,
        &Ev::Move {
            x: -40.0,
            y,
            mods: m,
        },
    );
    assert!(matches!(
        v.event(&ses, &strips, &th, &up(-40.0, y)),
        Some(Act::DropOut {
            col: 1,
            scene: 0,
            ..
        })
    ));
}

#[test]
fn scenes_arrets_en_tetes_et_barre() {
    let mut e = Null { now: 0 };
    let (ses, strips) = session(&mut e);
    let mut v = View::new();
    let mut b = Bench::new(620, 640);
    b.draw(&mut v, &ses, &strips, 0);
    let th = Theme::dark(1.0);
    let m = Mods::default();
    let (x, y) = center(&v, &ses, &th, Hit::Scene(2));
    assert_eq!(
        v.event(&ses, &strips, &th, &down(x, y, Button::Left, m)),
        Some(Act::Scene {
            scene: 2,
            keep: false
        })
    );
    let (x, y) = center(&v, &ses, &th, Hit::StopCol(1));
    assert_eq!(
        v.event(&ses, &strips, &th, &down(x, y, Button::Left, m)),
        Some(Act::StopCol(1))
    );
    let (x, y) = center(&v, &ses, &th, Hit::StopAll);
    assert_eq!(
        v.event(&ses, &strips, &th, &down(x, y, Button::Left, m)),
        Some(Act::StopAll)
    );
    // Arm comme REAPER : un clic bascule cette piste seule ; Ctrl+Alt :
    // elle seule parmi les colonnes.
    let (x, y) = center(&v, &ses, &th, Hit::Arm(2));
    assert_eq!(
        v.event(&ses, &strips, &th, &down(x, y, Button::Left, m)),
        Some(Act::Arm { col: 2, add: true })
    );
    let only = Mods {
        ctrl: true,
        alt: true,
        ..Mods::default()
    };
    assert_eq!(
        v.event(&ses, &strips, &th, &down(x, y, Button::Left, only)),
        Some(Act::Arm { col: 2, add: false })
    );
    let (x, y) = center(&v, &ses, &th, Hit::Ghost);
    assert_eq!(
        v.event(&ses, &strips, &th, &down(x, y, Button::Left, m)),
        Some(Act::NewTrack)
    );
    // Son clic droit : le menu ou choisir un kit.
    assert_eq!(
        v.event(&ses, &strips, &th, &down(x, y, Button::Right, m)),
        Some(Act::NewMenu { x, y })
    );
    let (x, y) = center(&v, &ses, &th, Hit::Tool(Tool::Clock));
    assert_eq!(
        v.event(&ses, &strips, &th, &down(x, y, Button::Left, m)),
        Some(Act::ToggleClock)
    );
    // Un en-tete glisse sur un autre : la piste se deplace.
    let (x, y) = center(&v, &ses, &th, Hit::Header(0));
    let (x2, _) = center(&v, &ses, &th, Hit::Header(2));
    assert_eq!(
        v.event(&ses, &strips, &th, &down(x, y, Button::Left, m)),
        Some(Act::SelectTrack(0))
    );
    v.event(&ses, &strips, &th, &Ev::Move { x: x2, y, mods: m });
    assert_eq!(
        v.event(&ses, &strips, &th, &up(x2, y)),
        Some(Act::MoveTrack { from: 0, to: 2 })
    );
    // Le fader suit la souris, et le geste fini se dit.
    let (x, y) = center(&v, &ses, &th, Hit::Strip(1, Part::Fader));
    v.event(&ses, &strips, &th, &down(x, y + 10.0, Button::Left, m));
    let a = v.event(
        &ses,
        &strips,
        &th,
        &Ev::Move {
            x,
            y: y - 10.0,
            mods: m,
        },
    );
    let Some(Act::SetVol {
        col: 1,
        vol,
        done: false,
    }) = a
    else {
        panic!("{a:?}")
    };
    assert!(vol > 0.5);
    assert!(matches!(
        v.event(&ses, &strips, &th, &up(x, y - 10.0)),
        Some(Act::SetVol {
            col: 1,
            done: true,
            ..
        })
    ));
    // Chaque chose survolee a un nom.
    for h in [
        Hit::Tool(Tool::Quant),
        Hit::Tool(Tool::In),
        Hit::Tool(Tool::Rec),
        Hit::Header(1),
        Hit::Cell {
            col: 1,
            scene: 0,
            strip: false,
        },
        Hit::Scene(0),
        Hit::Strip(0, Part::Mute),
    ] {
        assert!(v.label(&ses, &strips, h).is_some(), "{h:?}");
    }
}

#[test]
fn une_scene_nommee_elargit_la_gouttiere() {
    let mut e = Null { now: 0 };
    let (mut ses, strips) = session(&mut e);
    let mut v = View::new();
    let mut b = Bench::new(620, 640);
    b.draw(&mut v, &ses, &strips, 0);
    let th = Theme::dark(1.0);
    let narrow = v.layout(&th, 620.0, 640.0).gutter;
    ses.set_scene_name(1, "Couplet");
    ses.set_scene_color(1, Some(2));
    ses.set_scene_color(3, Some(6));
    b.shot(&mut v, &ses, &strips, 0, "scenes_nommees");
    let wide = v.layout(&th, 620.0, 640.0).gutter;
    assert!(wide > narrow * 3.0, "{narrow} -> {wide}");
    // La scene se lance toujours par sa gouttiere, et son nom est dans
    // l'infobulle.
    let (x, y) = center(&v, &ses, &th, Hit::Scene(1));
    assert_eq!(
        v.event(
            &ses,
            &strips,
            &th,
            &down(x, y, Button::Left, Mods::default())
        ),
        Some(Act::Scene {
            scene: 1,
            keep: false
        })
    );
    let tip = v.label(&ses, &strips, Hit::Scene(1)).unwrap();
    assert!(tip.contains("Couplet") && tip.contains("Alt+click: delete"));
    // Alt + clic l'enleve, meme deux fois de suite (Windows dit alors
    // double clic) ; AltGr compte pour Alt.
    for (dbl, ctrl) in [(false, false), (true, false), (false, true)] {
        let mut d = down(
            x,
            y,
            Button::Left,
            Mods {
                alt: true,
                ctrl,
                ..Mods::default()
            },
        );
        if let Ev::Down { dbl: b, .. } = &mut d {
            *b = dbl;
        }
        assert_eq!(v.event(&ses, &strips, &th, &d), Some(Act::DeleteScene(1)));
    }
    // Plus de nom : la gouttiere revient.
    ses.set_scene_name(1, "");
    b.draw(&mut v, &ses, &strips, 0);
    assert_eq!(v.layout(&th, 620.0, 640.0).gutter, narrow);
}

#[test]
fn le_clavier() {
    let mut e = Null { now: 0 };
    let (mut ses, strips) = session(&mut e);
    let mut v = View::new();
    let mut b = Bench::new(620, 640);
    b.draw(&mut v, &ses, &strips, 0);
    let th = Theme::dark(1.0);
    let key = |v: &mut View, ses: &Session, vk: u32, m: Mods| v.key(ses, &th, vk, m);
    let m = Mods::default();
    use cp_ui::vk::*;
    assert_eq!(
        key(&mut v, &ses, RIGHT, m),
        Some(Act::Select { col: 1, scene: 0 })
    );
    ses.sel = (1, 0);
    assert_eq!(
        key(&mut v, &ses, RETURN, m),
        Some(Act::Click { col: 1, scene: 0 })
    );
    ses.sel = (1, 5);
    assert_eq!(key(&mut v, &ses, RETURN, m), Some(Act::StopCol(1)));
    assert_eq!(
        key(&mut v, &ses, RETURN, Mods { shift: true, ..m }),
        Some(Act::Scene {
            scene: 5,
            keep: false
        })
    );
    assert_eq!(
        key(&mut v, &ses, NEXT, m),
        Some(Act::Select { col: 1, scene: 2 })
    );
    // Suppr efface la selection (la case choisie seule s'il n'y en a pas).
    assert_eq!(key(&mut v, &ses, DELETE, m), Some(Act::EraseSel));
    let ctrl = Mods {
        ctrl: true,
        ..Mods::default()
    };
    assert_eq!(key(&mut v, &ses, 0x43, ctrl), Some(Act::Copy));
    assert_eq!(key(&mut v, &ses, 0x56, ctrl), Some(Act::Paste));
    assert_eq!(key(&mut v, &ses, 0x44, ctrl), Some(Act::Duplicate));
    assert_eq!(
        key(&mut v, &ses, 0x49, ctrl),
        Some(Act::InsertScene(ses.sel.1 + 1))
    );
    assert_eq!(
        key(&mut v, &ses, 0x5A, Mods { ctrl: true, ..m }),
        Some(Act::UndoErase)
    );
    assert_eq!(
        key(
            &mut v,
            &ses,
            0x49,
            Mods {
                ctrl: true,
                shift: true,
                ..m
            }
        ),
        Some(Act::Capture)
    );
    // Espace n'est pas a la Session : REAPER le garde.
    assert_eq!(key(&mut v, &ses, SPACE, m), None);
}

#[test]
fn beaucoup_de_colonnes_defilent() {
    let mut e = Null { now: 0 };
    let mut ses = Session::new();
    let tracks: Vec<TrackInfo> = (0..20)
        .map(|k| {
            track(
                &format!("T{k}"),
                &format!("Track {}", k + 1),
                Input::Midi(-1),
                None,
            )
        })
        .collect();
    ses.set_tracks(&mut e, tracks);
    assert_eq!(ses.cols[19].port, 20);
    let mut v = View::new();
    let mut b = Bench::new(620, 480);
    b.draw(&mut v, &ses, &[], 0);
    let th = Theme::dark(1.0);
    for _ in 0..30 {
        v.event(
            &ses,
            &[],
            &th,
            &Ev::Wheel {
                x: 300.0,
                y: 100.0,
                dx: 0.0,
                dy: -1.0,
                // La molette de REAPER chez Cedric : Alt = horizontal.
                mods: Mods {
                    alt: true,
                    ..Mods::default()
                },
            },
        );
    }
    let l = v.layout(&th, 620.0, 480.0);
    assert_eq!(v.scroll_col, 21 - l.cols_vis);
    b.shot(&mut v, &ses, &[], 0, "04_defilement");
}

/// L'onglet de la vue ancree : en bas a gauche, sur la ligne d'etat (les
/// outils ne bougent pas) ; un clic ne fait rien, un glisser passe la main a
/// REAPER, un clic droit ouvre le menu de la vue.
#[test]
fn l_onglet_de_la_vue_ancree() {
    let mut e = Null { now: 0 };
    let (ses, strips) = session(&mut e);
    let mut v = View::new();
    let mut b = Bench::new(620, 640);
    let th = Theme::dark(1.0);
    let m = Mods::default();
    b.draw(&mut v, &ses, &strips, 0);
    let (tx, _) = center(&v, &ses, &th, Hit::Tool(Tool::Clock));
    let (x, y) = (12.0, 630.0);
    assert_ne!(v.hit(&ses, &th, x, y), Hit::DockHandle);
    v.dock.shown = true;
    b.draw(&mut v, &ses, &strips, 0);
    let r = v.tab_rect();
    assert!(r.0 < 10.0 && r.1 + r.3 == 640.0);
    assert_eq!(v.hit(&ses, &th, x, y), Hit::DockHandle);
    assert!(v.on_tab(x, y) && !v.on_tab(300.0, 1.0));
    assert_eq!(center(&v, &ses, &th, Hit::Tool(Tool::Clock)).0, tx);
    assert!(
        v.label(&ses, &strips, Hit::DockHandle)
            .unwrap()
            .contains("another docker")
    );
    // Un clic : rien.
    assert_eq!(
        v.event(&ses, &strips, &th, &down(x, y, Button::Left, m)),
        None
    );
    let mv =
        |v: &mut View, x: f32, y: f32| v.event(&ses, &strips, &th, &Ev::Move { x, y, mods: m });
    assert_eq!(mv(&mut v, x + 2.0, y), None);
    assert_eq!(v.event(&ses, &strips, &th, &up(x + 2.0, y)), None);
    // Un glisser : une fois.
    v.event(&ses, &strips, &th, &down(x, y, Button::Left, m));
    assert_eq!(mv(&mut v, x + 12.0, y + 6.0), Some(Act::DockGrab));
    assert_eq!(mv(&mut v, x + 40.0, y + 30.0), None);
    assert!(!v.dragging());
    // Le clic droit : le menu de la vue.
    assert_eq!(
        v.event(&ses, &strips, &th, &down(x, y, Button::Right, m)),
        Some(Act::ViewMenu { x, y })
    );
    // La croix : la vue se ferme au lacher dessus, pas lachee ailleurs.
    let c = cp_ui::handle::close_rect(v.dock.rects(620.0, 640.0, 1.0)[0], 1.0);
    let (cx, cy) = (c.0 + c.2 * 0.5, c.1 + c.3 * 0.5);
    assert!(v.on_tab(cx, cy));
    assert_eq!(v.tab_pointer(cx, cy), cp_ui::Pointer::Arrow);
    assert_eq!(v.tab_pointer(x, y), cp_ui::Pointer::ItemMove);
    assert_eq!(
        v.event(&ses, &strips, &th, &down(cx, cy, Button::Left, m)),
        None
    );
    assert_eq!(
        v.event(&ses, &strips, &th, &up(cx, cy)),
        Some(Act::DockClose(0))
    );
    v.event(&ses, &strips, &th, &down(cx, cy, Button::Left, m));
    assert_eq!(v.event(&ses, &strips, &th, &up(300.0, 300.0)), None);
    // Le bouton du milieu sur l'onglet : il ferme, la grille ne defile pas.
    assert_eq!(
        v.event(&ses, &strips, &th, &down(x, y, Button::Middle, m)),
        None
    );
    assert!(v.hand.is_none());
    let mid_up = Ev::Up {
        x,
        y,
        b: Button::Middle,
        mods: m,
    };
    assert_eq!(
        v.event(&ses, &strips, &th, &mid_up),
        Some(Act::DockClose(0))
    );
}

/// Le cout d'une image entiere, grande vue, deux cases qui jouent (mesure ;
/// `--ignored --nocapture`).
#[test]
#[ignore]
fn le_cout_d_une_image_entiere() {
    let mut e = Null { now: 0 };
    let (mut ses, strips) = session(&mut e);
    ses.click(&mut e, 0, 0);
    ses.click(&mut e, 1, 1);
    e.now = 30_000;
    ses.tick(&mut e);
    let mut v = View::new();
    for (w, h) in [(1280, 720), (2560, 1300)] {
        let mut b = Bench::new(w, h);
        b.draw(&mut v, &ses, &strips, 30_000);
        let t0 = std::time::Instant::now();
        let n = 30;
        for k in 0..n {
            b.draw(&mut v, &ses, &strips, 30_000 + k * 400);
        }
        let ms = t0.elapsed().as_secs_f64() * 1000.0 / n as f64;
        println!("session {w}x{h} : {ms:.2} ms par image");
    }
}

/// Des pistes tues par la Session : Back to Arrangement s'allume, sa bulle
/// dit combien (`cp_session_15_arrangement_tu.png`).
#[test]
fn back_to_arrangement_s_allume_quand_la_session_tient_des_pistes() {
    let mut e = Null { now: 0 };
    let (mut ses, strips) = session(&mut e);
    let mut v = View::new();
    let mut b = Bench::new(620, 300);
    b.draw(&mut v, &ses, &strips, 0);
    let th = Theme::dark(1.0);
    let shown = |v: &View, ses: &Session| {
        let l = v.layout(&th, 620.0, 300.0);
        v.tools(ses, &l).iter().any(|t| t.0 == Tool::BackToArrange)
    };
    assert!(!shown(&v, &ses), "rien a rendre : il ne parait pas");
    assert_eq!(
        v.label(&ses, &strips, Hit::Tool(Tool::BackToArrange))
            .as_deref(),
        Some("Back to Arrangement: the arrangement plays")
    );
    ses.hushed.push(cp_session::Hush {
        track: "A".into(),
        mode: 0,
        plays: vec![],
    });
    b.shot(&mut v, &ses, &strips, 0, "15_arrangement_tu");
    assert!(shown(&v, &ses));
    center(&v, &ses, &th, Hit::Tool(Tool::BackToArrange));
    assert!(
        v.label(&ses, &strips, Hit::Tool(Tool::BackToArrange))
            .is_some_and(|t| t.contains("1 track(s)"))
    );
}

#[test]
fn le_clic_droit_du_pan_ouvre_un_menu() {
    let mut e = Null { now: 0 };
    let (ses, strips) = session(&mut e);
    let mut v = View::new();
    let mut b = Bench::new(620, 640);
    b.draw(&mut v, &ses, &strips, 0);
    let th = Theme::dark(1.0);
    let (x, y) = center(&v, &ses, &th, Hit::Strip(1, Part::Pan));
    assert_eq!(
        v.event(
            &ses,
            &strips,
            &th,
            &down(x, y, Button::Right, Mods::default())
        ),
        Some(Act::PanMenu { col: 1, x, y })
    );
}

#[test]
fn la_tranche_comme_la_console_de_reaper() {
    let mut e = Null { now: 0 };
    let (mut ses, mut strips) = session(&mut e);
    ses.cols[1].track.armed = true;
    strips[1].midi_in = true;
    strips[1].midi = 0.8;
    strips[2].midi_in = true;
    strips[2].selected = true;
    let mut v = View::new();
    v.mixer_h = 410.0;
    let mut b = Bench::new(620, 640);
    b.shot(&mut v, &ses, &strips, 0, "17_tranche_reaper");
    let th = b.th.clone();
    let m = Mods::default();
    // A droite du fader : l'armement et l'ecoute, au-dessus de M et S.
    let (x, y) = center(&v, &ses, &th, Hit::Strip(1, Part::Arm));
    assert_eq!(
        v.event(&ses, &strips, &th, &down(x, y, Button::Left, m)),
        Some(Act::Arm { col: 1, add: true })
    );
    let (x, y) = center(&v, &ses, &th, Hit::Strip(1, Part::Monitor));
    assert_eq!(
        v.event(&ses, &strips, &th, &down(x, y, Button::Left, m)),
        Some(Act::Monitor(1))
    );
    // Des lignes d'effets vides : un clic ajoute un effet.
    let (x, y) = center(&v, &ses, &th, Hit::Strip(1, Part::FxEmpty));
    assert_eq!(
        v.event(&ses, &strips, &th, &down(x, y, Button::Left, m)),
        Some(Act::AddFx(1))
    );
    // Une ligne d'envoi vide : cliquee, le choix d'une piste ; glissee sur
    // une autre colonne, un envoi vers elle.
    let (x, y) = center(&v, &ses, &th, Hit::Strip(0, Part::SendEmpty));
    v.event(&ses, &strips, &th, &down(x, y, Button::Left, m));
    assert!(matches!(
        v.event(&ses, &strips, &th, &up(x, y)),
        Some(Act::AddSend { col: 0, .. })
    ));
    let (x2, y2) = center(&v, &ses, &th, Hit::Header(2));
    v.event(&ses, &strips, &th, &down(x, y, Button::Left, m));
    v.event(
        &ses,
        &strips,
        &th,
        &Ev::Move {
            x: x2,
            y: y2,
            mods: m,
        },
    );
    b.shot(&mut v, &ses, &strips, 0, "18_envoi_porte");
    assert_eq!(
        v.event(&ses, &strips, &th, &up(x2, y2)),
        Some(Act::SendTo { col: 0, dest: 2 })
    );
    // Un endroit vide de la tranche (a cote du fader) : la piste est
    // choisie.
    let (_, fy) = center(&v, &ses, &th, Hit::Strip(3, Part::Fader));
    let l = v.layout(&th, v.size.0, v.size.1);
    let (x, y) = (v.col_x(&l, 3).unwrap() + 6.0, fy + 20.0);
    assert_eq!(v.hit(&ses, &th, x, y), Hit::Strip(3, Part::Body));
    assert_eq!(
        v.event(&ses, &strips, &th, &down(x, y, Button::Left, m)),
        Some(Act::SelectTrack(3))
    );
    for p in [Part::Arm, Part::Monitor, Part::FxEmpty, Part::SendEmpty] {
        assert!(v.label(&ses, &strips, Hit::Strip(0, p)).is_some(), "{p:?}");
    }
}

/// Une tranche haute : les quatre effets de la premiere colonne se montrent.
fn tall(v: &mut View) {
    v.mixer_h = 410.0;
    v.fx_h = 150.0;
}

#[test]
fn les_effets_comme_la_console_et_la_grammaire() {
    let mut e = Null { now: 0 };
    let (ses, strips) = session(&mut e);
    let mut v = View::new();
    tall(&mut v);
    let mut b = Bench::new(620, 700);
    b.draw(&mut v, &ses, &strips, 0);
    let th = b.th.clone();
    let m = Mods::default();
    let fx = |k| Hit::Strip(0, Part::Fx(k));
    // Un clic (au lacher) ouvre la fenetre de l'effet.
    let (x, y) = center(&v, &ses, &th, fx(1));
    assert_eq!(
        v.event(&ses, &strips, &th, &down(x, y, Button::Left, m)),
        None
    );
    assert_eq!(
        v.event(&ses, &strips, &th, &up(x, y)),
        Some(Act::OpenFx { col: 0, fx: 1 })
    );
    // Le second appui d'un double-clic ne la referme pas.
    assert_eq!(v.event(&ses, &strips, &th, &dbl(x, y)), None);
    assert_eq!(v.event(&ses, &strips, &th, &up(x, y)), None);
    // Ctrl+clic (et Shift+clic) : contourner ; Alt+clic : retirer.
    for md in [CTRL, SHIFT] {
        v.event(&ses, &strips, &th, &down(x, y, Button::Left, md));
        assert_eq!(
            v.event(&ses, &strips, &th, &up_m(x, y, md)),
            Some(Act::FxBypass { col: 0, fx: 1 })
        );
    }
    assert_eq!(
        v.event(&ses, &strips, &th, &down(x, y, Button::Left, ALT)),
        Some(Act::FxRemove { col: 0, fx: 1 })
    );
    // Clic droit : son menu.
    assert!(matches!(
        v.event(&ses, &strips, &th, &down(x, y, Button::Right, m)),
        Some(Act::FxMenu { col: 0, fx: 1, .. })
    ));
    // Glisse : deplacer dans la chaine (avant l'effet vise), Ctrl au lacher :
    // copier ; dans une autre tranche ; apres le dernier (une ligne vide).
    let (x0, y0) = center(&v, &ses, &th, fx(0));
    let (x3, y3) = center(&v, &ses, &th, fx(3));
    v.event(&ses, &strips, &th, &down(x0, y0, Button::Left, m));
    v.event(&ses, &strips, &th, &mv(x3, y3, m));
    assert_eq!(v.fx_drag(), Some((0, 0, false)));
    b.shot(&mut v, &ses, &strips, 0, "19_effet_porte");
    assert_eq!(
        v.event(&ses, &strips, &th, &up(x3, y3)),
        Some(Act::FxMove {
            from: (0, 0),
            to: (0, Some(3)),
            copy: false
        })
    );
    v.event(&ses, &strips, &th, &down(x0, y0, Button::Left, m));
    v.event(&ses, &strips, &th, &mv(x3, y3, CTRL));
    assert_eq!(
        v.event(&ses, &strips, &th, &up_m(x3, y3, CTRL)),
        Some(Act::FxMove {
            from: (0, 0),
            to: (0, Some(3)),
            copy: true
        })
    );
    let (xb, yb) = center(&v, &ses, &th, Hit::Strip(1, Part::Fx(0)));
    v.event(&ses, &strips, &th, &down(x0, y0, Button::Left, m));
    v.event(&ses, &strips, &th, &mv(xb, yb, m));
    assert_eq!(
        v.event(&ses, &strips, &th, &up(xb, yb)),
        Some(Act::FxMove {
            from: (0, 0),
            to: (1, Some(0)),
            copy: false
        })
    );
    let (xe, ye) = center(&v, &ses, &th, Hit::Strip(1, Part::FxEmpty));
    v.event(&ses, &strips, &th, &down(x0, y0, Button::Left, m));
    v.event(&ses, &strips, &th, &mv(xe, ye, m));
    assert_eq!(
        v.event(&ses, &strips, &th, &up(xe, ye)),
        Some(Act::FxMove {
            from: (0, 0),
            to: (1, None),
            copy: false
        })
    );
    // Lache a sa propre place (sur lui, juste avant le suivant) : rien.
    let (x1, y1) = center(&v, &ses, &th, fx(1));
    for (tx, ty) in [(x0 + 30.0, y0), (x1, y1)] {
        v.event(&ses, &strips, &th, &down(x0, y0, Button::Left, m));
        v.event(&ses, &strips, &th, &mv(tx, ty + 6.0, m));
        assert_eq!(v.event(&ses, &strips, &th, &up(tx, ty + 6.0)), None);
    }
}

#[test]
fn les_envois_un_clic_ouvre_leurs_reglages() {
    let mut e = Null { now: 0 };
    let (ses, strips) = session(&mut e);
    let mut v = View::new();
    tall(&mut v);
    v.sends_h = 60.0;
    let mut b = Bench::new(620, 700);
    b.draw(&mut v, &ses, &strips, 0);
    let th = b.th.clone();
    let m = Mods::default();
    let send = Hit::Strip(0, Part::Send(0));
    let (x, y) = center(&v, &ses, &th, send);
    // Un clic : le panneau ; Ctrl+clic : couper ; Alt+clic : retirer.
    v.event(&ses, &strips, &th, &down(x, y, Button::Left, m));
    assert!(matches!(
        v.event(&ses, &strips, &th, &up(x, y)),
        Some(Act::SendOpen { col: 0, k: 0, .. })
    ));
    v.event(&ses, &strips, &th, &down(x, y, Button::Left, CTRL));
    assert_eq!(
        v.event(&ses, &strips, &th, &up_m(x, y, CTRL)),
        Some(Act::SendMute { col: 0, k: 0 })
    );
    assert_eq!(
        v.event(&ses, &strips, &th, &down(x, y, Button::Left, ALT)),
        Some(Act::SendRemove { col: 0, k: 0 })
    );
    assert!(matches!(
        v.event(&ses, &strips, &th, &down(x, y, Button::Right, m)),
        Some(Act::SendMenu { col: 0, k: 0, .. })
    ));
    // Glisse : le niveau, relatif et sans saut (le seuil passe ne compte
    // pas) ; Shift : dix fois plus fin.
    let level = |v: &mut View, md: Mods| -> f64 {
        v.event(&ses, &strips, &th, &down(x, y, Button::Left, md));
        assert_eq!(v.event(&ses, &strips, &th, &mv(x + 6.0, y, md)), None);
        let a = v.event(&ses, &strips, &th, &mv(x + 26.0, y, md));
        let Some(Act::SendVol {
            vol, done: false, ..
        }) = a
        else {
            panic!("{a:?}");
        };
        assert!(matches!(
            v.event(&ses, &strips, &th, &up_m(x + 26.0, y, md)),
            Some(Act::SendVol { done: true, .. })
        ));
        db_of(vol) - db_of(0.5)
    };
    let coarse = level(&mut v, m);
    let fine = level(&mut v, SHIFT);
    assert!((coarse - 5.0).abs() < 1e-6, "{coarse}");
    assert!((fine - 0.5).abs() < 1e-6, "{fine}");
    // Le panneau ouvert (le module le pose) : le second appui d'un
    // double-clic sur l'envoi, hors du panneau, le ferme et rend 0 dB.
    let st = route::SendState {
        dest: "Reverb bus".into(),
        vol: 0.5,
        src_n: 2,
        dst_n: 2,
        ..Default::default()
    };
    v.open_pop(Pop::panel(3, route::send_panel(&st), x + 12.0, y + 12.0));
    v.pop_from = Some(send);
    b.shot(&mut v, &ses, &strips, 0, "20_panneau_envoi");
    assert_eq!(
        v.event(&ses, &strips, &th, &dbl(x, y)),
        Some(Act::SendVol {
            col: 0,
            k: 0,
            vol: 1.0,
            done: true
        })
    );
    assert!(v.pop.is_none() && v.pop_from.is_none());
}

#[test]
fn la_sortie_portee_fait_un_envoi_ou_un_sidechain() {
    let mut e = Null { now: 0 };
    let (ses, mut strips) = session(&mut e);
    // ReaComp a quatre entrees : il peut ecouter une autre piste.
    strips[0].fx[0].ears = Ears::Pins;
    let mut v = View::new();
    tall(&mut v);
    let mut b = Bench::new(620, 700);
    b.draw(&mut v, &ses, &strips, 0);
    let th = b.th.clone();
    let m = Mods::default();
    // La sortie de la basse (colonne 1), a droite de son pan.
    let (ox, oy) = center(&v, &ses, &th, Hit::Strip(1, Part::Out));
    assert!(v.label(&ses, &strips, Hit::Strip(1, Part::Out)).is_some());
    // Un clic : la liste des pistes (un envoi).
    v.event(&ses, &strips, &th, &down(ox, oy, Button::Left, m));
    assert!(matches!(
        v.event(&ses, &strips, &th, &up(ox, oy)),
        Some(Act::AddSend { col: 1, .. })
    ));
    // Portee sur le compresseur de la batterie : un sidechain (3/4).
    let (cx, cy) = center(&v, &ses, &th, Hit::Strip(0, Part::Fx(0)));
    v.event(&ses, &strips, &th, &down(ox, oy, Button::Left, m));
    v.event(&ses, &strips, &th, &mv(cx, cy, m));
    assert_eq!(v.route_drag(), Some(1));
    assert_eq!(
        v.route_target(&ses, &th, 1, cx, cy),
        Some(Land::Fx {
            dest: 0,
            fx: 0,
            param: None
        })
    );
    b.shot(&mut v, &ses, &strips, 0, "21_sidechain");
    assert_eq!(
        v.event(&ses, &strips, &th, &up(cx, cy)),
        Some(Act::Sidechain {
            col: 1,
            dest: 0,
            fx: 0,
            param: None
        })
    );
    // Portee ailleurs sur une colonne (son en-tete, sa tranche) : un envoi.
    let (hx, hy) = center(&v, &ses, &th, Hit::Header(2));
    v.event(&ses, &strips, &th, &down(ox, oy, Button::Left, m));
    v.event(&ses, &strips, &th, &mv(hx, hy, m));
    b.shot(&mut v, &ses, &strips, 0, "22_envoi_porte");
    assert_eq!(
        v.event(&ses, &strips, &th, &up(hx, hy)),
        Some(Act::SendTo { col: 1, dest: 2 })
    );
    // Sur sa propre colonne : rien.
    let (sx, sy) = center(&v, &ses, &th, Hit::Strip(1, Part::Fx(0)));
    v.event(&ses, &strips, &th, &down(ox, oy, Button::Left, m));
    v.event(&ses, &strips, &th, &mv(sx, sy, m));
    assert_eq!(v.event(&ses, &strips, &th, &up(sx, sy)), None);
    // Une ligne d'envoi vide se porte de meme (sur un effet : sidechain).
    let (ex, ey) = center(&v, &ses, &th, Hit::Strip(2, Part::SendEmpty));
    v.event(&ses, &strips, &th, &down(ex, ey, Button::Left, m));
    v.event(&ses, &strips, &th, &mv(cx, cy, m));
    assert_eq!(
        v.event(&ses, &strips, &th, &up(cx, cy)),
        Some(Act::Sidechain {
            col: 2,
            dest: 0,
            fx: 0,
            param: None
        })
    );
    // Clic droit sur la sortie : la liste des pistes aussi (un menu).
    assert!(matches!(
        v.event(&ses, &strips, &th, &down(ox, oy, Button::Right, m)),
        Some(Act::AddSend { col: 1, .. })
    ));
}

#[test]
fn les_modificateurs_de_la_tranche_et_de_la_molette() {
    let mut e = Null { now: 0 };
    let (mut ses, strips) = session(&mut e);
    // Assez de scenes pour defiler.
    let id = ses.fresh_id();
    ses.put(1, 20, Clip::midi(id, 1.0, riff(4)));
    let ses = ses;
    let mut v = View::new();
    tall(&mut v);
    let mut b = Bench::new(620, 700);
    b.draw(&mut v, &ses, &strips, 0);
    let th = b.th.clone();
    let m = Mods::default();
    // Solo comme REAPER : seul, Ctrl toutes les pistes, Alt sans le
    // routage, Ctrl+Alt exclusif.
    let (x, y) = center(&v, &ses, &th, Hit::Strip(2, Part::Solo));
    for (md, how) in [
        (m, SoloHow::Toggle),
        (CTRL, SoloHow::All),
        (ALT, SoloHow::IgnoreRouting),
        (
            Mods {
                ctrl: true,
                alt: true,
                ..m
            },
            SoloHow::Exclusive,
        ),
    ] {
        assert_eq!(
            v.event(&ses, &strips, &th, &down(x, y, Button::Left, md)),
            Some(Act::Solo { col: 2, how })
        );
    }
    // Le fader : double-clic 0 dB, clic droit un menu, Shift fin et relatif.
    let (fx, fy) = center(&v, &ses, &th, Hit::Strip(1, Part::Fader));
    assert!(matches!(
        v.event(&ses, &strips, &th, &down(fx, fy, Button::Right, m)),
        Some(Act::FaderMenu { col: 1, .. })
    ));
    assert_eq!(
        v.event(
            &ses,
            &strips,
            &th,
            &Ev::Down {
                x: fx,
                y: fy,
                b: Button::Left,
                dbl: true,
                mods: m
            }
        ),
        Some(Act::SetVol {
            col: 1,
            vol: 1.0,
            done: true
        })
    );
    v.event(&ses, &strips, &th, &up(fx, fy));
    let drag = |v: &mut View, md: Mods| -> f64 {
        v.event(&ses, &strips, &th, &down(fx, fy, Button::Left, md));
        let Some(Act::SetVol { vol, .. }) = v.event(&ses, &strips, &th, &mv(fx, fy - 8.0, md))
        else {
            panic!("fader");
        };
        v.event(&ses, &strips, &th, &up_m(fx, fy - 8.0, md));
        db_of(vol) - db_of(0.5)
    };
    assert!((drag(&mut v, m) - 2.0).abs() < 1e-6);
    assert!((drag(&mut v, SHIFT) - 0.2).abs() < 1e-6);
    // Ctrl+clic sur un en-tete ou le vide d'une tranche : basculer la piste
    // dans la selection.
    let (hx, hy) = center(&v, &ses, &th, Hit::Header(2));
    assert_eq!(
        v.event(&ses, &strips, &th, &down(hx, hy, Button::Left, CTRL)),
        Some(Act::ToggleTrack(2))
    );
    // Le vide d'une tranche, clic droit : le menu de la piste.
    let l = v.layout(&th, v.size.0, v.size.1);
    let (bx, by) = (v.col_x(&l, 3).unwrap() + 6.0, fy + 20.0);
    assert_eq!(v.hit(&ses, &th, bx, by), Hit::Strip(3, Part::Body));
    assert!(matches!(
        v.event(&ses, &strips, &th, &down(bx, by, Button::Right, m)),
        Some(Act::HeaderMenu { col: 3, .. })
    ));
    assert_eq!(
        v.event(&ses, &strips, &th, &down(bx, by, Button::Left, CTRL)),
        Some(Act::ToggleTrack(3))
    );
    // La molette de REAPER sur la grille : nue = scenes, Alt = colonnes,
    // Shift = largeur (zoom horizontal), Ctrl = hauteur (zoom vertical) ;
    // la molette horizontale : nue = colonnes, Alt = zoom.
    let (gx, gy) = center(
        &v,
        &ses,
        &th,
        Hit::Cell {
            col: 1,
            scene: 1,
            strip: false,
        },
    );
    let wheel = |v: &mut View, dx: f32, dy: f32, mods: Mods| {
        v.event(
            &ses,
            &strips,
            &th,
            &Ev::Wheel {
                x: gx + 20.0,
                y: gy,
                dx,
                dy,
                mods,
            },
        );
    };
    let s0 = (v.scroll_row, v.scroll_col, v.col_w, v.cell_h);
    wheel(&mut v, 0.0, -1.0, m);
    assert_eq!(v.scroll_row, s0.0 + 1);
    wheel(&mut v, 0.0, 1.0, m);
    wheel(&mut v, 0.0, 1.0, SHIFT);
    assert!(v.col_w > s0.2);
    wheel(&mut v, 0.0, -1.0, SHIFT);
    wheel(&mut v, 0.0, 1.0, CTRL);
    assert!(v.cell_h > s0.3);
    wheel(&mut v, 0.0, -1.0, CTRL);
    wheel(&mut v, 1.0, 0.0, ALT);
    assert!(v.col_w > s0.2, "Alt + molette horizontale : zoom");
    wheel(&mut v, 1.0, 0.0, CTRL);
    assert_eq!(v.col_w, s0.2, "Ctrl : zoom inverse");
    assert_eq!((v.scroll_row, v.cell_h), (s0.0, s0.3));
}

#[test]
fn un_pattern_porte_d_une_autre_vue_arrive_dans_une_case_libre() {
    let mut e = Null { now: 0 };
    let (ses, strips) = session(&mut e);
    let mut v = View::new();
    let mut b = Bench::new(620, 860);
    b.draw(&mut v, &ses, &strips, 0);
    let th = b.th.clone();
    let cell = |col, scene| Hit::Cell {
        col,
        scene,
        strip: false,
    };
    // Sans colonne a lui : la colonne sous la souris, la premiere case libre
    // a partir de la scene visee (la basse a des clips en 0, 1, 2).
    let (x, y) = center(&v, &ses, &th, cell(1, 0));
    assert_eq!(v.landing(&ses, &th, x + 20.0, y, None), Some((1, 3)));
    let (x5, y5) = center(&v, &ses, &th, cell(1, 5));
    assert_eq!(v.landing(&ses, &th, x5 + 20.0, y5, None), Some((1, 5)));
    // Sa piste a une colonne : il y va, a la scene visee.
    let (x, y) = center(&v, &ses, &th, cell(1, 1));
    assert_eq!(v.landing(&ses, &th, x + 20.0, y, Some(2)), Some((2, 1)));
    // L'en-tete d'une colonne : sa premiere case libre (la batterie : 2).
    let (hx, hy) = center(&v, &ses, &th, Hit::Header(0));
    assert_eq!(v.landing(&ses, &th, hx, hy, None), Some((0, 2)));
    // La gouttiere des scenes : sans colonne a lui, nulle part.
    let (gx, gy) = center(&v, &ses, &th, Hit::Scene(4));
    assert_eq!(v.landing(&ses, &th, gx, gy, None), None);
    assert_eq!(v.landing(&ses, &th, gx, gy, Some(3)), Some((3, 4)));
    assert_eq!(first_free(&ses, 1, 0), 3);
    // La case visee s'eclaire, la pastille dit ou il va.
    let (x, y) = center(&v, &ses, &th, cell(2, 2));
    v.incoming = Some(Incoming {
        x: x + 20.0,
        y,
        label: "Pattern 3 \u{2192} Keys \u{00b7} 3".into(),
        cell: v.landing(&ses, &th, x + 20.0, y, None),
    });
    b.shot(&mut v, &ses, &strips, 0, "23_pattern_arrive");
}
