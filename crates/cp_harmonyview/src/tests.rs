//! La vue pilotee hors de REAPER : les vraies polices (GDI), des gestes, et
//! des planches PNG dans `%TEMP%` (cp_harmony_*.png).

use cp_gfx::text::TextCache;
use cp_gfx::{Canvas, Scratch, Surface, png};
use cp_harmony::board::{Played, Step};
use cp_harmony::brain::{Home, Reading, propose, scored, tk_of, uniq_readings};
use cp_harmony::melody::harmonize;
use cp_harmony::theory::{Chord, Key, Q};
use cp_harmony::voicing::{chain, voicings};
use cp_harmony::{Board, Cycle, Harmony, Hint, MOODS, Proposal, Style, Voicing};
use cp_sys::font::GdiGlyphs;
use cp_ui::pop::R;
use cp_ui::{Button, Ev, IconCache, Mods, Theme};

use super::*;

struct World {
    mode: Mode,
    map: MapKind,
    board: Board,
    cur: Chord,
    home: Home,
    reads: Vec<Reading>,
    voicing: Option<Voicing>,
    props: Vec<Proposal>,
    pv: Vec<Option<Voicing>>,
    dest: Option<Key>,
    cycle: Option<Cycle>,
    paths: Vec<Vec<Proposal>>,
    mel: Vec<(Option<u8>, f64)>,
    harmony: Option<Harmony>,
    rv: Vec<Option<Voicing>>,
    mood: usize,
}

const EXAMPLE: [(u8, f64); 17] = [
    (76, 3.0),
    (74, 1.0),
    (72, 2.0),
    (71, 1.0),
    (69, 1.0),
    (67, 3.0),
    (69, 1.0),
    (71, 2.0),
    (74, 2.0),
    (72, 3.0),
    (76, 1.0),
    (77, 2.0),
    (76, 1.0),
    (74, 1.0),
    (76, 2.0),
    (67, 2.0),
    (69, 4.0),
];

fn world() -> World {
    let ctx = Key::C;
    let hint = Hint {
        key: ctx,
        role: "I".into(),
    };
    let cur = Chord::new(0, Q::Maj7, false);
    let reads: Vec<Reading> = uniq_readings(&scored(&cur, ctx, Some(&hint), None))
        .into_iter()
        .take(4)
        .collect();
    let r0 = reads[0];
    let home = Home {
        tk: tk_of(r0.key, r0.role),
        func: r0.role.func,
        role: r0.role.name,
        key: r0.key,
    };
    let props = propose(&cur, ctx, Some(&hint), None, Style::Jazz);
    let voicing = voicings(&cur, None).into_iter().next();
    let pv = props
        .iter()
        .take(8)
        .map(|p| voicings(&p.chord, voicing.as_ref()).into_iter().next())
        .collect();
    let mut board = Board::default();
    let e = Key::major(3);
    for (r, q, k, role) in [
        (0, Q::Maj7, ctx, "I"),
        (9, Q::M7, ctx, "vi"),
        (2, Q::M7, ctx, "ii"),
        (7, Q::Dom7, ctx, "V"),
        (5, Q::M7, e, "ii"),
        (10, Q::Dom7, e, "V"),
        (3, Q::Maj7, e, "I"),
        (2, Q::M7, ctx, "ii"),
        (7, Q::Dom7, ctx, "V"),
        (0, Q::Maj7, ctx, "I"),
    ] {
        let c = Chord::new(r, q, false);
        let h = cp_harmony::brain::home_of(&c, k);
        board.play(Played {
            id: 0,
            chord: c,
            ctx: k,
            hint: Some(Hint {
                key: k,
                role: role.into(),
            }),
            tk: h.tk,
            func: h.func,
            label: role.into(),
            frets: None,
        });
    }
    let ids: Vec<u32> = board.played.iter().map(|p| p.id).collect();
    let a = board.keep(&ids[0..4]).unwrap();
    let b = board.keep(&ids[4..7]).unwrap();
    board.rename(a, "Verse");
    board.rename(b, "Bridge");
    let last = board.idea(b).unwrap().steps[2].id;
    board.set_beats(b, &[last], 8);
    for (k, i) in [a, a, b, a].iter().enumerate() {
        board.add_section(*i, k);
    }
    let mel: Vec<(Option<u8>, f64)> = EXAMPLE.iter().map(|&(p, d)| (Some(p), d)).collect();
    let harmony = harmonize(&mel, 4.0, &[]);
    let mood = MOODS.iter().position(|m| m.id == "jazz").unwrap();
    let rv = harmony
        .as_ref()
        .map(|h| {
            let cs: Vec<Chord> = h.routes[mood].chords.iter().map(|c| c.chord).collect();
            chain(&cs, None)
        })
        .unwrap_or_default();
    World {
        mode: Mode::Chords,
        map: MapKind::Orbit,
        board,
        cur,
        home,
        reads,
        voicing,
        props,
        pv,
        dest: None,
        cycle: None,
        paths: Vec::new(),
        mel,
        harmony,
        rv,
        mood,
    }
}

impl World {
    fn data(&self) -> Data<'_> {
        Data {
            mode: self.mode,
            style: Style::Jazz,
            map: self.map,
            cur: self.cur,
            home: self.home,
            readings: &self.reads,
            pin: None,
            voicing: self.voicing.as_ref(),
            vpos: (0, 6),
            props: &self.props,
            prop_voicings: &self.pv,
            dest: self.dest,
            cycle: self.cycle,
            paths: &self.paths,
            board: &self.board,
            playing: Playing::default(),
            hear: true,
            midi: "",
            guitar: "Input 1",
            listen: true,
            sound_in: false,
            can_undo: true,
            msg: None,
            mel: &self.mel,
            rhythm: 4.0,
            dur: 1.0,
            harmony: self.harmony.as_ref(),
            mood: self.mood,
            pins: &[],
            slot: 1,
            route_voicings: &self.rv,
        }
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
            t: TextCache::new(Box::new(GdiGlyphs::new(&[
                "Segoe UI",
                "Consolas",
                "Segoe UI",
                "Segoe UI Symbol",
            ]))),
            icons: IconCache::default(),
            th: Theme::dark(1.0),
        }
    }

    fn draw(&mut self, v: &mut View, d: &Data) {
        let (w, h) = (self.s.w as f32, self.s.h as f32);
        // Les animations jusqu'a leur fin (les places finales).
        for _ in 0..3 {
            let mut cv = Canvas::new(&mut self.s, &mut self.k);
            v.draw(&mut cv, &mut self.t, &mut self.icons, &self.th, d, w, h);
            while v.advance(0.05) {}
        }
        let mut cv = Canvas::new(&mut self.s, &mut self.k);
        v.draw(&mut cv, &mut self.t, &mut self.icons, &self.th, d, w, h);
    }

    fn shot(&mut self, v: &mut View, d: &Data, name: &str) {
        self.draw(v, d);
        let p = std::env::temp_dir().join(format!("cp_harmony_{name}.png"));
        std::fs::write(&p, png::encode(&self.s)).unwrap();
    }
}

fn mid(r: R) -> (f32, f32) {
    (r.x + r.w * 0.5, r.y + r.h * 0.5)
}

const M: Mods = Mods {
    shift: false,
    ctrl: false,
    alt: false,
    win: false,
};

fn press(v: &mut View, d: &Data, th: &Theme, b: Button, at: (f32, f32)) -> Vec<Act> {
    v.event(
        d,
        th,
        &Ev::Down {
            x: at.0,
            y: at.1,
            b,
            dbl: false,
            mods: M,
        },
    )
}

fn release(v: &mut View, d: &Data, th: &Theme, b: Button, at: (f32, f32), mods: Mods) -> Vec<Act> {
    v.event(
        d,
        th,
        &Ev::Up {
            x: at.0,
            y: at.1,
            b,
            mods,
        },
    )
}

fn click(v: &mut View, d: &Data, th: &Theme, at: (f32, f32)) -> Vec<Act> {
    let mut a = press(v, d, th, Button::Left, at);
    a.extend(release(v, d, th, Button::Left, at, M));
    a
}

/// Un glisser, redessine a chaque pas (les cibles suivent).
fn drag(
    bench: &mut Bench,
    v: &mut View,
    d: &Data,
    from: (f32, f32),
    to: (f32, f32),
    mods: Mods,
) -> Vec<Act> {
    let th = bench.th.clone();
    let mut out = press(v, d, &th, Button::Left, from);
    for k in 1..=8 {
        let t = k as f32 / 8.0;
        let (x, y) = (from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t);
        out.extend(v.event(d, &th, &Ev::Move { x, y, mods }));
        bench.draw(v, d);
    }
    out.extend(release(v, d, &th, Button::Left, to, mods));
    out
}

#[test]
fn les_planches_des_quatre_vues() {
    let mut w = world();
    let mut b = Bench::new(1440, 900);
    let mut v = View::new();
    b.shot(&mut v, &w.data(), "orbit");
    w.map = MapKind::Circle;
    w.dest = Some(Key::major(4));
    w.paths = cp_harmony::brain::journey(&w.cur, Key::C, None, Key::major(4), Style::Jazz);
    let mut v = View::new();
    b.shot(&mut v, &w.data(), "circle");
    w.map = MapKind::Tonnetz;
    w.dest = None;
    w.cycle = Some(Cycle::Coltrane);
    w.paths = vec![Cycle::Coltrane.path(&w.cur, Key::C)];
    let mut v = View::new();
    b.shot(&mut v, &w.data(), "tonnetz");
    w.mode = Mode::Melody;
    let mut v = View::new();
    b.shot(&mut v, &w.data(), "melody");
    // Etroite : sans panneau.
    w.mode = Mode::Chords;
    w.map = MapKind::Orbit;
    let mut small = Bench::new(700, 620);
    let mut v = View::new();
    small.shot(&mut v, &w.data(), "narrow");
}

#[test]
fn un_clic_sur_une_carte_joue_la_proposition() {
    let w = world();
    let d = w.data();
    let mut b = Bench::new(1440, 900);
    let mut v = View::new();
    b.draw(&mut v, &d);
    // La carte Fm7 (ii de E♭) dans la carte Orbit.
    let i = w
        .props
        .iter()
        .position(|p| p.chord.name() == "Fm7")
        .unwrap();
    let r = v.rect_of(T::Prop(i)).expect("la pastille Fm7");
    let a = click(&mut v, &d, &b.th.clone(), mid(r));
    match a.as_slice() {
        [Act::Commit(p)] => assert_eq!(p.label, "ii · E♭"),
        _ => panic!("{a:?}"),
    }
    // Les touches 1..8 jouent les cartes.
    let a = v.event(
        &d,
        &b.th,
        &Ev::Key {
            vk: 0x31,
            mods: M,
            text: None,
        },
    );
    assert!(
        matches!(a.as_slice(), [Act::Commit(p)] if p.chord.name() == "Dm7"),
        "{a:?}"
    );
}

#[test]
fn glisser_un_accord_joue_dans_une_idee() {
    let w = world();
    let d = w.data();
    let mut b = Bench::new(1440, 900);
    let mut v = View::new();
    b.draw(&mut v, &d);
    let last = w.board.played.last().unwrap().id;
    let from = mid(v.rect_of(T::Played(last)).unwrap());
    let a_id = w.board.ideas[0].id;
    let lane = v.rect_of(T::IdeaLane(a_id)).unwrap();
    // A la fin de la ligne de l'idee A.
    let to = (lane.right() - 4.0, lane.y + lane.h * 0.5);
    let acts = drag(&mut b, &mut v, &d, from, to, M);
    match acts.as_slice() {
        [Act::Insert { idea, idx, steps }] => {
            assert_eq!(*idea, a_id);
            assert_eq!(*idx, 4);
            assert_eq!(steps[0].chord.name(), "Cmaj7");
        }
        _ => panic!("{acts:?}"),
    }
}

#[test]
fn sortir_un_accord_d_une_idee_le_retire_et_au_milieu_il_remplace() {
    let w = world();
    let d = w.data();
    let mut b = Bench::new(1440, 900);
    let mut v = View::new();
    b.draw(&mut v, &d);
    let idea = &w.board.ideas[0];
    let s0 = idea.steps[0].id;
    let from = mid(v.rect_of(T::Step(idea.id, s0)).unwrap());
    let acts = drag(&mut b, &mut v, &d, from, (500.0, 300.0), M);
    assert_eq!(
        acts,
        vec![Act::RemoveSteps {
            idea: idea.id,
            ids: vec![s0]
        }]
    );
    // Une proposition posee au milieu d'un accord le remplace.
    let i = w
        .props
        .iter()
        .position(|p| p.chord.name() == "A7♭9")
        .unwrap();
    let from = mid(v.rect_of(T::Prop(i)).unwrap());
    let s2 = idea.steps[2].id;
    let to = mid(v.rect_of(T::Step(idea.id, s2)).unwrap());
    let acts = drag(&mut b, &mut v, &d, from, to, M);
    match acts.as_slice() {
        [
            Act::Replace {
                idea: i,
                step,
                with,
            },
        ] => {
            assert_eq!((*i, *step), (idea.id, s2));
            assert_eq!(with.chord.name(), "A7♭9");
        }
        _ => panic!("{acts:?}"),
    }
}

#[test]
fn une_idee_glissee_dans_le_morceau_et_les_sections() {
    let w = world();
    let d = w.data();
    let mut b = Bench::new(1440, 900);
    let mut v = View::new();
    b.draw(&mut v, &d);
    let bb = w.board.ideas[1].id;
    let from = mid(v.rect_of(T::IdeaHead(bb)).unwrap());
    let s0 = v.rect_of(T::Section(0)).unwrap();
    let acts = drag(&mut b, &mut v, &d, from, (s0.x + 4.0, s0.y + s0.h * 0.5), M);
    assert_eq!(acts, vec![Act::AddSection { idea: bb, idx: 0 }]);
    // Ctrl+glisser une section la copie a la fin ; la sortir la retire.
    let from = mid(v.rect_of(T::Section(0)).unwrap());
    let l = v.rect_of(T::Section(3)).unwrap();
    let ctrl = Mods { ctrl: true, ..M };
    let acts = drag(&mut b, &mut v, &d, from, (l.right() - 3.0, l.y + 5.0), ctrl);
    assert_eq!(
        acts,
        vec![Act::MoveSection {
            from: 0,
            to: 4,
            copy: true
        }]
    );
    let from = mid(v.rect_of(T::Section(1)).unwrap());
    let acts = drag(&mut b, &mut v, &d, from, (500.0, 200.0), M);
    assert_eq!(acts, vec![Act::RemoveSection(1)]);
}

#[test]
fn choisir_garder_supprimer_et_la_duree() {
    let w = world();
    let d = w.data();
    let mut b = Bench::new(1440, 900);
    let th = b.th.clone();
    let mut v = View::new();
    b.draw(&mut v, &d);
    let ids: Vec<u32> = w.board.played.iter().map(|p| p.id).collect();
    // Clic, puis Maj+clic : trois accords ; K les garde.
    let p7 = mid(v.rect_of(T::Played(ids[7])).unwrap());
    click(&mut v, &d, &th, p7);
    let at = mid(v.rect_of(T::Played(ids[9])).unwrap());
    press(&mut v, &d, &th, Button::Left, at);
    release(&mut v, &d, &th, Button::Left, at, Mods { shift: true, ..M });
    let a = v.event(
        &d,
        &th,
        &Ev::Key {
            vk: 0x4B,
            mods: M,
            text: None,
        },
    );
    assert_eq!(a, vec![Act::Keep(ids[7..10].to_vec())]);
    // Le clic droit glisse choisit une plage ; Suppr la retire.
    b.draw(&mut v, &d);
    let idea = &w.board.ideas[0];
    let (s0, s2) = (idea.steps[0].id, idea.steps[2].id);
    let p0 = mid(v.rect_of(T::Step(idea.id, s0)).unwrap());
    press(&mut v, &d, &th, Button::Right, p0);
    let p2 = mid(v.rect_of(T::Step(idea.id, s2)).unwrap());
    v.event(
        &d,
        &th,
        &Ev::Move {
            x: p2.0,
            y: p2.1,
            mods: M,
        },
    );
    release(&mut v, &d, &th, Button::Right, p2, M);
    assert_eq!(
        v.selection(),
        (Some(idea.id), &[s0, idea.steps[1].id, s2][..])
    );
    let a = v.event(
        &d,
        &th,
        &Ev::Key {
            vk: cp_ui::vk::DELETE,
            mods: M,
            text: None,
        },
    );
    assert_eq!(
        a,
        vec![Act::RemoveSteps {
            idea: idea.id,
            ids: vec![s0, idea.steps[1].id, s2]
        }]
    );
    // Le clic droit sans bouger : le menu ; « 2 bars ».
    b.draw(&mut v, &d);
    let s1 = idea.steps[1].id;
    let at = mid(v.rect_of(T::Step(idea.id, s1)).unwrap());
    press(&mut v, &d, &th, Button::Right, at);
    release(&mut v, &d, &th, Button::Right, at, M);
    assert!(v.pop.is_some());
    v.pop = None;
    // Le bord droit d'un accord : sa duree.
    b.draw(&mut v, &d);
    let er = v.rect_of(T::StepEdge(idea.id, s1)).unwrap();
    let from = mid(er);
    press(&mut v, &d, &th, Button::Left, from);
    v.event(
        &d,
        &th,
        &Ev::Move {
            x: from.0 + 36.0,
            y: from.1,
            mods: M,
        },
    );
    let a = release(&mut v, &d, &th, Button::Left, (from.0 + 36.0, from.1), M);
    assert_eq!(
        a,
        vec![Act::SetBeats {
            idea: idea.id,
            ids: vec![s1],
            beats: 6
        }]
    );
}

#[test]
fn en_melody_un_accord_de_la_carte_s_epingle() {
    let mut w = world();
    w.mode = Mode::Melody;
    let d = w.data();
    let mut b = Bench::new(1440, 900);
    let mut v = View::new();
    b.draw(&mut v, &d);
    let h = w.harmony.as_ref().unwrap();
    // Un autre accord que celui de la route, a la mesure 3.
    let other = h.routes[w.mood].cands[2]
        .iter()
        .find(|c| !c.chord.same(&h.routes[w.mood].chords[2].chord))
        .unwrap()
        .chord;
    let t = v
        .boxes
        .iter()
        .find(|(_, t)| matches!(t, T::Node(2, c) if c.same(&other)))
        .map(|b| b.0);
    if let Some(r) = t {
        let a = click(&mut v, &d, &b.th.clone(), mid(r));
        assert!(
            matches!(a.as_slice(), [Act::PinChord { slot: 2, chord }] if chord.same(&other)),
            "{a:?}"
        );
    }
    // Une touche du clavier ajoute une note.
    let k = v.rect_of(T::Piano(64)).unwrap();
    let a = click(&mut v, &d, &b.th.clone(), mid(k));
    assert_eq!(a, vec![Act::AddNote(64)]);
    // Une humeur : choisie et jouee.
    let m = v.rect_of(T::Mood(0)).unwrap();
    let a = click(&mut v, &d, &b.th.clone(), mid(m));
    assert_eq!(
        a,
        vec![Act::Mood {
            mood: 0,
            play: true
        }]
    );
    let _ = Step::of_played;
}

/// Le temps d'une image entiere, vue par vue (a lancer a la main :
/// `cargo test -p cp_harmonyview mesure -- --ignored --nocapture`).
#[test]
#[ignore]
fn mesure_le_temps_d_une_image() {
    let mut w = world();
    let (bw, bh) = std::env::var("CP_BENCH")
        .ok()
        .and_then(|s| {
            let (a, b) = s.split_once('x')?;
            Some((a.parse().ok()?, b.parse().ok()?))
        })
        .unwrap_or((1100, 720));
    let mut b = Bench::new(bw, bh);
    let views: [(&str, Mode, MapKind); 4] = [
        ("orbit", Mode::Chords, MapKind::Orbit),
        ("circle", Mode::Chords, MapKind::Circle),
        ("tonnetz", Mode::Chords, MapKind::Tonnetz),
        ("melody", Mode::Melody, MapKind::Orbit),
    ];
    for (name, mode, map) in views {
        w.mode = mode;
        w.map = map;
        let d = w.data();
        let mut v = View::new();
        b.draw(&mut v, &d);
        let n = 40;
        let t = std::time::Instant::now();
        for _ in 0..n {
            let (cw, ch) = (b.s.w as f32, b.s.h as f32);
            let mut cv = Canvas::new(&mut b.s, &mut b.k);
            v.draw(&mut cv, &mut b.t, &mut b.icons, &b.th, &d, cw, ch);
        }
        let ms = t.elapsed().as_secs_f64() * 1000.0 / f64::from(n);
        let th = b.th.clone();
        let t = std::time::Instant::now();
        for k in 0..400 {
            let x = 100.0 + (k % 200) as f32 * 4.0;
            let y = 100.0 + (k / 2 % 100) as f32 * 4.0;
            v.event(&d, &th, &Ev::Move { x, y, mods: M });
        }
        let mv = t.elapsed().as_secs_f64() * 1000.0 / 400.0;
        eprintln!("{name}: image {ms:.2} ms, mouvement {mv:.3} ms");
    }
}

/// Redessine seulement les zones que la vue demande, comme le module ; rend
/// leur aire.
fn redraw_damage(b: &mut Bench, v: &mut View, d: &Data) -> f32 {
    let (w, h) = (b.s.w as f32, b.s.h as f32);
    let mut area = 0.0;
    for r in v.take_damage(w, h) {
        let (x0, y0) = (r.x.floor(), r.y.floor());
        let (x1, y1) = (r.right().ceil(), r.bottom().ceil());
        area += (x1 - x0) * (y1 - y0);
        let mut cv = Canvas::new(&mut b.s, &mut b.k);
        if cv.push_clip(x0, y0, x1 - x0, y1 - y0) {
            v.draw(&mut cv, &mut b.t, &mut b.icons, &b.th, d, w, h);
        }
    }
    area
}

/// L'image entiere, dessinee a neuf ailleurs (la meme vue).
fn full_image(b: &mut Bench, v: &mut View, d: &Data) -> Vec<u32> {
    let (w, h) = (b.s.w, b.s.h);
    let mut s = Surface::new(w, h);
    let mut cv = Canvas::new(&mut s, &mut b.k);
    v.draw(
        &mut cv,
        &mut b.t,
        &mut b.icons,
        &b.th,
        d,
        w as f32,
        h as f32,
    );
    s.px
}

/// Deux pixels pareils a l'oeil : deux niveaux d'ecart au plus par canal
/// (l'anticrenelage d'un bord coupe s'arrondit parfois d'un niveau).
fn near(a: u32, c: u32) -> bool {
    (0..4).all(|k| ((a >> (k * 8)) & 255).abs_diff((c >> (k * 8)) & 255) <= 2)
}

fn same_as_full(b: &mut Bench, v: &mut View, d: &Data, what: &str) {
    let full = full_image(b, v, d);
    let bad =
        b.s.px
            .iter()
            .zip(&full)
            .filter(|(a, c)| !near(**a, **c))
            .count();
    if let Some(i) = b.s.px.iter().zip(&full).position(|(a, c)| !near(*a, *c)) {
        let w = b.s.w as usize;
        eprintln!(
            "premier pixel faux : ({}, {}) {:08x} au lieu de {:08x}",
            i % w,
            i / w,
            b.s.px[i],
            full[i]
        );
    }
    if bad > 0 {
        let p = std::env::temp_dir().join("cp_harmony_partial.png");
        std::fs::write(&p, png::encode(&b.s)).unwrap();
    }
    assert_eq!(
        bad, 0,
        "{what} : {bad} pixels differents d'une image entiere"
    );
}

#[test]
fn le_survol_ne_redessine_que_ce_qui_change_et_juste() {
    let mut w = world();
    let mut b = Bench::new(1440, 900);
    let th = b.th.clone();
    let whole = 1440.0 * 900.0;
    for (name, mode, map) in [
        ("orbit", Mode::Chords, MapKind::Orbit),
        ("circle", Mode::Chords, MapKind::Circle),
        ("tonnetz", Mode::Chords, MapKind::Tonnetz),
        ("melody", Mode::Melody, MapKind::Orbit),
    ] {
        w.mode = mode;
        w.map = map;
        let d = w.data();
        let mut v = View::new();
        b.draw(&mut v, &d);
        v.take_damage(1440.0, 900.0);
        // Le centre de chaque cible, quelques triangles, des points du cercle.
        let mut pts: Vec<(f32, f32)> = v.boxes.iter().map(|x| mid(x.0)).collect();
        pts.extend(v.tris.iter().step_by(9).map(|(p, _)| {
            (
                (p[0].0 + p[1].0 + p[2].0) / 3.0,
                (p[0].1 + p[1].1 + p[2].1) / 3.0,
            )
        }));
        if let Some((cx, cy, big, ..)) = v.circle_geo {
            for k in 0..24 {
                let a = k as f32 * std::f32::consts::PI / 12.0 + 0.1;
                let rr = big * if k % 2 == 0 { 0.92 } else { 0.7 };
                pts.push((cx + a.cos() * rr, cy + a.sin() * rr));
            }
        }
        assert!(pts.len() > 10, "{name}");
        let mut small = 0;
        for (k, p) in pts.iter().enumerate() {
            v.event(
                &d,
                &th,
                &Ev::Move {
                    x: p.0,
                    y: p.1,
                    mods: M,
                },
            );
            let area = redraw_damage(&mut b, &mut v, &d);
            if area > 0.0 && area < whole * 0.5 {
                small += 1;
            }
            same_as_full(&mut b, &mut v, &d, &format!("{name}, survol {k} en {p:?}"));
        }
        assert!(
            small > pts.len() / 2,
            "{name} : {small} survols partiels sur {}",
            pts.len()
        );
    }
}

#[test]
fn ecrire_une_idee_ou_le_morceau_dans_guitar_tab() {
    let w = world();
    let d = w.data();
    let mut b = Bench::new(1440, 900);
    let th = b.th.clone();
    let mut v = View::new();
    b.draw(&mut v, &d);
    let a = w.board.ideas[0].id;
    let r = v.rect_of(T::IdeaSend(a)).expect("le bouton de l'idee");
    assert_eq!(click(&mut v, &d, &th, mid(r)), vec![Act::SendIdea(a)]);
    b.draw(&mut v, &d);
    let r = v.rect_of(T::SendSong).expect("le bouton du morceau");
    assert_eq!(click(&mut v, &d, &th, mid(r)), vec![Act::SendSong]);
}

#[test]
fn une_vue_neuve_se_dessine_entiere() {
    let w = world();
    let d = w.data();
    let mut b = Bench::new(640, 480);
    let mut v = View::new();
    let area = redraw_damage(&mut b, &mut v, &d);
    assert_eq!(area, 640.0 * 480.0);
    assert!(v.dirty() || !v.boxes.is_empty());
    // Une autre taille : entiere encore.
    let mut b2 = Bench::new(700, 500);
    let area = redraw_damage(&mut b2, &mut v, &d);
    assert_eq!(area, 700.0 * 500.0);
    assert_eq!(redraw_damage(&mut b2, &mut v, &d), 0.0);
}

#[test]
fn glisser_animer_et_le_menu_se_redessinent_juste() {
    let w = world();
    let d = w.data();
    let mut b = Bench::new(1440, 900);
    let th = b.th.clone();
    let mut v = View::new();
    b.draw(&mut v, &d);
    v.take_damage(1440.0, 900.0);
    // Un accord joue glisse jusque sur la carte, image apres image.
    let last = w.board.played.last().unwrap().id;
    let from = mid(v.rect_of(T::Played(last)).unwrap());
    press(&mut v, &d, &th, Button::Left, from);
    redraw_damage(&mut b, &mut v, &d);
    for k in 1..=12 {
        let t = k as f32 / 12.0;
        let p = (from.0 + (500.0 - from.0) * t, from.1 + (300.0 - from.1) * t);
        v.event(
            &d,
            &th,
            &Ev::Move {
                x: p.0,
                y: p.1,
                mods: M,
            },
        );
        redraw_damage(&mut b, &mut v, &d);
        same_as_full(&mut b, &mut v, &d, &format!("glisser, pas {k}"));
    }
    release(&mut v, &d, &th, Button::Left, (500.0, 300.0), M);
    redraw_damage(&mut b, &mut v, &d);
    same_as_full(&mut b, &mut v, &d, "glisser, lache");
    // Un autre accord : la carte s'anime, seule.
    let mut w2 = world();
    let c = w2.props[3].chord;
    w2.cur = c;
    w2.props = propose(&c, Key::C, None, None, Style::Jazz);
    let d2 = w2.data();
    v.mark();
    redraw_damage(&mut b, &mut v, &d2);
    let mut frames = 0;
    while v.advance(0.016) {
        let area = redraw_damage(&mut b, &mut v, &d2);
        assert!(
            area < 1440.0 * 900.0 * 0.9,
            "une animation redessine la fenetre"
        );
        same_as_full(&mut b, &mut v, &d2, &format!("animation, image {frames}"));
        frames += 1;
        assert!(frames < 200);
    }
    assert!(frames > 3, "{frames}");
    // Le menu d'un accord : son survol redessine ses cadres.
    let s1 = w.board.played[1].id;
    let at = mid(v.rect_of(T::Played(s1)).unwrap());
    press(&mut v, &d, &th, Button::Right, at);
    release(&mut v, &d, &th, Button::Right, at, M);
    assert!(v.pop.is_some());
    redraw_damage(&mut b, &mut v, &d);
    let pr = v.pop.as_ref().unwrap().rects()[0];
    for k in 0..8 {
        let p = (pr.x + pr.w * 0.5, pr.y + 6.0 + k as f32 * pr.h / 8.0);
        v.event(
            &d,
            &th,
            &Ev::Move {
                x: p.0,
                y: p.1,
                mods: M,
            },
        );
        redraw_damage(&mut b, &mut v, &d);
        same_as_full(&mut b, &mut v, &d, &format!("menu, survol {k}"));
    }
}

/// Ancree, la vue porte les onglets de son docker au pied (le tableau
/// s'arrete au-dessus) ; leur survol ne redessine qu'eux, et juste. La croix
/// (ou le bouton du milieu) ferme au lacher, l'autre onglet se montre, le
/// sien se tire, le clic droit ouvre le menu de la vue que le module
/// remplit (son choix revient en `PlacePick`).
#[test]
fn les_onglets_du_docker() {
    use cp_ui::handle::close_rect;
    use cp_ui::pop::Entry;
    let w = world();
    let d = w.data();
    let mut b = Bench::new(1440, 900);
    let th = b.th.clone();
    let mut v = View::new();
    b.draw(&mut v, &d);
    let free = v.lay.board;
    v.dock.shown = true;
    v.dock.names = vec!["Sampler".into(), "Harmony".into()];
    v.dock.active = 1;
    v.mark();
    b.draw(&mut v, &d);
    v.take_damage(1440.0, 900.0);
    let r = v.tab_rect();
    assert!(r.0 < 10.0 && r.1 + r.3 == 900.0);
    assert!(v.lay.board.bottom() <= r.1 && v.lay.board.bottom() < free.bottom());
    let rs = v.dock.rects(1440.0, 900.0, 1.0);
    let at = |r: (f32, f32, f32, f32)| (r.0 + r.2 * 0.5, r.1 + r.3 * 0.5);
    let (c0, c1) = (at(close_rect(rs[0], 1.0)), at(close_rect(rs[1], 1.0)));
    // Le survol : l'onglet, puis sa croix ; seulement eux, et juste.
    for (k, p) in [(rs[0].0 + 6.0, c0.1), c0, c1, (300.0, 300.0)]
        .into_iter()
        .enumerate()
    {
        v.event(
            &d,
            &th,
            &Ev::Move {
                x: p.0,
                y: p.1,
                mods: M,
            },
        );
        let area = redraw_damage(&mut b, &mut v, &d);
        assert!(area < 1440.0 * 900.0 * 0.1, "survol {k} : {area}");
        same_as_full(&mut b, &mut v, &d, &format!("onglets, survol {k}"));
    }
    v.event(
        &d,
        &th,
        &Ev::Move {
            x: c1.0,
            y: c1.1,
            mods: M,
        },
    );
    assert!(v.hover.is_none(), "rien de dessous n'est survole");
    assert!(v.tip(&d).unwrap().contains("another docker"));
    assert_eq!(v.cursor(), Pointer::Arrow);
    // La croix : rien a l'appui, fermee au lacher ; lachee ailleurs, rien.
    assert!(press(&mut v, &d, &th, Button::Left, c0).is_empty());
    b.shot(&mut v, &d, "onglets");
    assert_eq!(
        release(&mut v, &d, &th, Button::Left, c0, M),
        vec![Act::DockClose(0)]
    );
    press(&mut v, &d, &th, Button::Left, c1);
    assert!(release(&mut v, &d, &th, Button::Left, (300.0, 300.0), M).is_empty());
    // Le bouton du milieu sur un onglet.
    let b0 = (rs[0].0 + 6.0, c0.1);
    assert!(press(&mut v, &d, &th, Button::Middle, b0).is_empty());
    assert_eq!(
        release(&mut v, &d, &th, Button::Middle, b0, M),
        vec![Act::DockClose(0)]
    );
    // L'autre onglet : le montrer ; le sien : un glisser.
    assert_eq!(
        press(&mut v, &d, &th, Button::Left, b0),
        vec![Act::DockSwitch(0)]
    );
    release(&mut v, &d, &th, Button::Left, b0, M);
    let b1 = (rs[1].0 + 6.0, c1.1);
    assert!(press(&mut v, &d, &th, Button::Left, b1).is_empty());
    assert_eq!(v.cursor(), Pointer::ItemMove);
    let mv = Ev::Move {
        x: b1.0 + 30.0,
        y: b1.1 - 40.0,
        mods: M,
    };
    assert_eq!(v.event(&d, &th, &mv), vec![Act::DockGrab]);
    assert!(!v.holding());
    release(&mut v, &d, &th, Button::Left, (b1.0 + 30.0, b1.1 - 40.0), M);
    // Le clic droit : le menu de la vue ; son choix revient au module.
    assert_eq!(
        press(&mut v, &d, &th, Button::Right, b1),
        vec![Act::ViewMenu { x: b1.0, y: b1.1 }]
    );
    v.open_place_menu(vec![Entry::item(4, "Close Harmony")], 200.0, 200.0);
    b.draw(&mut v, &d);
    let pr = v.pop.as_ref().unwrap().rects()[0];
    let row = (pr.x + pr.w * 0.5, pr.y + pr.h * 0.5);
    let mv = Ev::Move {
        x: row.0,
        y: row.1,
        mods: M,
    };
    v.event(&d, &th, &mv);
    let mut a = press(&mut v, &d, &th, Button::Left, row);
    a.extend(release(&mut v, &d, &th, Button::Left, row, M));
    assert_eq!(a, vec![Act::PlacePick(4)]);
    assert!(v.pop.is_none());
}

/// Alt + clic enleve ce qu'il vise (un accord, une idee, une section, une
/// note de la melodie), deux coups de suite compris ; un double-clic sur le
/// bord d'un accord lui rend sa mesure.
#[test]
fn alt_clic_enleve() {
    let mut w = world();
    let mut b = Bench::new(1440, 900);
    let th = b.th.clone();
    let mut v = View::new();
    let alt = Mods { alt: true, ..M };
    let down = |v: &mut View, d: &Data, t: T, mods: Mods, dbl: bool| {
        let (x, y) = mid(v.rect_of(t).unwrap_or_else(|| panic!("{t:?}")));
        let b = Button::Left;
        v.event(d, &th, &Ev::Move { x, y, mods });
        let mut a = v.event(d, &th, &Ev::Down { x, y, b, dbl, mods });
        a.extend(v.event(d, &th, &Ev::Up { x, y, b, mods }));
        a
    };
    {
        let d = w.data();
        b.draw(&mut v, &d);
        let (u, i) = (w.board.played[7].id, w.board.ideas[0].id);
        let s1 = w.board.ideas[0].steps[1].id;
        let step = vec![Act::RemoveSteps {
            idea: i,
            ids: vec![s1],
        }];
        for dbl in [false, true] {
            assert_eq!(
                down(&mut v, &d, T::Played(u), alt, dbl),
                vec![Act::RemovePlayed(vec![u])]
            );
            assert_eq!(down(&mut v, &d, T::Step(i, s1), alt, dbl), step);
            assert_eq!(
                down(&mut v, &d, T::IdeaName(i), alt, dbl),
                vec![Act::DeleteIdea(i)]
            );
            assert_eq!(
                down(&mut v, &d, T::Section(1), alt, dbl),
                vec![Act::RemoveSection(1)]
            );
        }
        assert!(v.pop.is_none() && v.drag.is_none());
        assert_eq!(
            down(&mut v, &d, T::StepEdge(i, s1), M, true),
            vec![Act::SetBeats {
                idea: i,
                ids: vec![s1],
                beats: 4
            }]
        );
    }
    w.mode = Mode::Melody;
    let d = w.data();
    b.draw(&mut v, &d);
    assert_eq!(
        down(&mut v, &d, T::Note(3), alt, false),
        vec![Act::MuteNote(3)]
    );
}
