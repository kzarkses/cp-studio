//! L'editeur pilote hors de REAPER : un riff de guitare (canal = corde), un
//! clip audio, les vraies polices (GDI), les gestes de REAPER, et des
//! planches PNG dans `%TEMP%` (cp_editview_*.png).

use cp_gfx::text::TextCache;
use cp_gfx::{Canvas, Scratch, Surface, png};
use cp_roll::Roll;
use cp_sys::font::GdiGlyphs;
use cp_ui::{Button, Ev, IconCache, Mods, Theme, vk};

use super::*;

mod beats;
mod follow;
mod panel;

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
            th: Theme::reaper(1.0, &|k| match k {
                "genlist_bg" => Some((0x32, 0x32, 0x32)),
                "genlist_fg" => Some((0xc8, 0xc8, 0xc8)),
                "col_main_bg2" => Some((0x3e, 0x3e, 0x3e)),
                "col_toolbar_text_on" => Some((0x1a, 0xbc, 0x98)),
                "genlist_selbg" => Some((0x46, 0x61, 0x68)),
                "col_main_editbk" => Some((0x2a, 0x2a, 0x2a)),
                "playcursor_color" => Some((0xfe, 0xc1, 0x3a)),
                _ => None,
            }),
        }
    }

    fn draw(&mut self, v: &mut Ed) {
        let (w, h) = (self.s.w as f32, self.s.h as f32);
        let mut cv = Canvas::new(&mut self.s, &mut self.k);
        v.draw(&mut cv, &mut self.t, &mut self.icons, &self.th, w, h);
    }

    fn shot(&mut self, v: &mut Ed, name: &str) {
        self.draw(v);
        let p = std::env::temp_dir().join(format!("cp_editview_{name}.png"));
        std::fs::write(&p, png::encode(&self.s)).unwrap();
    }
}

/// Le riff de la maquette : quatre mesures, le canal est la corde.
fn riff() -> Ed {
    const N: [(i32, i32, f64, f64, i32); 27] = [
        (40, 5, 0.0, 0.5, 96),
        (40, 5, 0.5, 0.5, 78),
        (40, 5, 1.0, 0.5, 84),
        (43, 5, 1.5, 1.0, 110),
        (50, 4, 1.5, 1.0, 104),
        (45, 4, 2.5, 1.0, 108),
        (52, 3, 2.5, 1.0, 100),
        (40, 5, 3.5, 0.5, 80),
        (40, 5, 4.0, 1.5, 118),
        (47, 4, 4.0, 1.5, 112),
        (52, 3, 4.0, 1.5, 106),
        (50, 4, 5.5, 1.0, 98),
        (57, 3, 5.5, 1.0, 92),
        (48, 4, 6.5, 1.5, 104),
        (55, 3, 6.5, 1.5, 96),
        (59, 1, 8.0, 0.5, 88),
        (62, 1, 8.5, 0.5, 90),
        (64, 0, 9.0, 1.0, 112),
        (67, 0, 10.0, 0.5, 96),
        (64, 0, 10.5, 0.5, 86),
        (62, 1, 11.0, 1.0, 94),
        (69, 0, 12.0, 0.75, 116),
        (67, 0, 12.75, 0.25, 72),
        (64, 0, 13.0, 0.5, 84),
        (71, 0, 13.5, 1.0, 104),
        (74, 0, 14.5, 0.5, 98),
        (71, 0, 15.0, 1.0, 90),
    ];
    let roll = Roll::from_notes(
        N.iter()
            .map(|&(p, c, q, l, v)| (16.0 + q, l, p, c, v, (4.0..5.5).contains(&q), false)),
    );
    let mut e = Ed::new();
    e.open_midi(
        Midi {
            roll,
            name: "Rhythm".into(),
            item: "{ITEM}".into(),
            qn0: 16.0,
            qn1: 32.0,
            ..Midi::default()
        },
        true,
    );
    e.playhead = Some(25.0);
    e
}

fn m0() -> Mods {
    Mods::default()
}

fn down(v: &mut Ed, x: f32, y: f32, b: Button, m: Mods) -> Vec<Act> {
    v.event(&Ev::Down {
        x,
        y,
        b,
        dbl: false,
        mods: m,
    })
}

fn mv(v: &mut Ed, x: f32, y: f32, m: Mods) -> Vec<Act> {
    v.event(&Ev::Move { x, y, mods: m })
}

fn up(v: &mut Ed, x: f32, y: f32, b: Button, m: Mods) -> Vec<Act> {
    v.event(&Ev::Up { x, y, b, mods: m })
}

fn key(v: &mut Ed, k: u32, m: Mods) -> Vec<Act> {
    v.event(&Ev::Key {
        vk: k,
        mods: m,
        text: None,
    })
}

/// Le centre d'une note de hauteur `p` commencant a `q`.
fn note_xy(v: &Ed, p: i32, q: f64) -> (u64, f32, f32) {
    let n = v
        .midi()
        .unwrap()
        .roll
        .notes
        .iter()
        .find(|n| n.pitch == p && (n.qn0 - q).abs() < 1e-9)
        .copied()
        .expect("la note");
    let (x, y, w, h) = v.note_rect(&n).unwrap();
    (n.id, x + w * 0.5, y + h * 0.5)
}

/// Ce que le module dit d'une case ouverte.
fn cell_info() -> CellInfo {
    CellInfo {
        color: (0xa8, 0x80, 0xe0),
        bars: 2.0,
        ..CellInfo::default()
    }
}

/// Choisit une ligne de l'oeil, comme le module.
fn eye(v: &mut Ed, text: &str) -> Vec<Act> {
    let l = v.pick_list(Pick::Eye);
    let i = l.iter().position(|c| c.text == text);
    v.pick(Pick::Eye, i.expect(text))
}

/// Chaque note a son rang dans la vue.
fn all_notes_on_screen(v: &Ed) -> bool {
    v.midi().unwrap().roll.notes.iter().all(|n| {
        let i = v.row_of(n.pitch).unwrap();
        let y = v.row_y(i);
        y >= v.lay.gy - 0.5 && y + v.lay.rh <= v.lay.gy + v.lay.gh + 0.5
    })
}

fn chans(v: &Ed) -> Vec<(i32, i32)> {
    let mut c: Vec<(i32, i32)> = v
        .midi()
        .unwrap()
        .roll
        .notes
        .iter()
        .map(|n| (n.pitch, n.chan))
        .collect();
    c.sort();
    c.dedup();
    c
}

#[test]
fn l_editeur_se_dessine() {
    let mut b = Bench::new(1280, 760);
    let mut v = riff();
    b.shot(&mut v, "1_fit");
    // Tout le clavier, cadre sur les notes (40 a 74) a l'ouverture.
    assert_eq!(v.rows.first(), Some(&127));
    assert_eq!(v.rows.last(), Some(&0));
    assert!(all_notes_on_screen(&v));
    // La barre : ce qui sert tout le temps, et l'oeil pour le reste.
    for h in [
        Hit::ClipName,
        Hit::Play,
        Hit::Snap,
        Hit::GridMenu,
        Hit::ScaleMenu,
        Hit::Follow,
        Hit::Eye,
    ] {
        assert!(v.rect_of(h).is_some(), "{h:?}");
        assert!(v.label(h).is_some(), "{h:?}");
    }
    // Seulement les rangs joues.
    let r = v.rect_of(Hit::Eye).unwrap();
    let (x, y) = (r.0 + 4.0, r.1 + 4.0);
    let a = down(&mut v, x, y, Button::Left, m0());
    let want = Act::Pick {
        what: Pick::Eye,
        x: r.0,
        y: r.1 + r.3,
    };
    assert_eq!(a, vec![want]);
    up(&mut v, x, y, Button::Left, m0());
    eye(&mut v, "Only what plays");
    b.shot(&mut v, "2_notes");
    assert_eq!(v.rows.len(), 16);
    assert!(all_notes_on_screen(&v));
    // L'aide : une carte par-dessus tout, qu'un clic ferme.
    eye(&mut v, "Help");
    b.shot(&mut v, "2_aide");
    assert_eq!(v.hit(x, y), Hit::Help);
    down(&mut v, x, y, Button::Left, m0());
    up(&mut v, x, y, Button::Left, m0());
    b.draw(&mut v);
    assert_eq!(v.hit(x, y), Hit::Eye);
    // Rien d'ouvert : un ecran vide.
    let mut e = Ed::new();
    b.shot(&mut e, "0_vide");
}

#[test]
fn deplacer_copier_garde_le_canal() {
    let mut b = Bench::new(1280, 760);
    let mut v = riff();
    b.draw(&mut v);
    let before = chans(&v);
    // Glisser la note de Mi (64) d'une noire a droite et d'un ton plus haut.
    let (id, x, y) = note_xy(&v, 64, 25.0);
    assert!(matches!(
        down(&mut v, x, y, Button::Left, m0()).first(),
        Some(Act::Audition { pitch: 64, .. })
    ));
    let ppq = v.lay.ppq;
    let rh = v.lay.rh;
    mv(&mut v, x + ppq * 1.02, y - rh * 2.0, m0());
    let a = up(&mut v, x + ppq * 1.02, y - rh * 2.0, Button::Left, m0());
    assert!(a.contains(&Act::Commit("CP Editor: move notes")), "{a:?}");
    let n = *v.midi().unwrap().roll.get(id).unwrap();
    assert_eq!((n.pitch, n.qn0, n.chan), (66, 26.0, 0));
    // Ctrl + glisser : la copie reste, l'original part.
    b.draw(&mut v);
    let (_, x, y) = note_xy(&v, 66, 26.0);
    let ctrl = Mods { ctrl: true, ..m0() };
    down(&mut v, x, y, Button::Left, ctrl);
    mv(&mut v, x + ppq * 2.0, y, ctrl);
    let a = up(&mut v, x + ppq * 2.0, y, Button::Left, ctrl);
    assert!(a.contains(&Act::Commit("CP Editor: copy notes")));
    let r = &v.midi().unwrap().roll;
    assert!(r.notes.iter().any(|n| n.pitch == 66 && n.qn0 == 26.0));
    assert!(
        r.notes
            .iter()
            .any(|n| n.pitch == 66 && n.qn0 == 28.0 && n.chan == 0)
    );
    // Aucun canal n'a change.
    let after = chans(&v);
    for c in &after {
        assert!(before.iter().any(|x| x.1 == c.1), "{c:?}");
    }
}

#[test]
fn poser_allonger_effacer() {
    let mut b = Bench::new(1280, 760);
    let mut v = riff();
    b.draw(&mut v);
    let n0 = v.midi().unwrap().roll.notes.len();
    // Une note neuve dans une case vide, glissee sur deux doubles croches.
    let q = 30.25;
    let x = v.x_of(q) + 2.0;
    let i = v.row_of(60).unwrap();
    let y = v.row_y(i) + v.lay.rh * 0.5;
    assert_eq!(v.hit(x, y), Hit::Grid);
    down(&mut v, x, y, Button::Left, m0());
    let x2 = v.x_of(q + 0.4);
    mv(&mut v, x2, y, m0());
    let a = up(&mut v, x2, y, Button::Left, m0());
    assert!(a.contains(&Act::Commit("CP Editor: insert note")));
    let r = &v.midi().unwrap().roll;
    assert_eq!(r.notes.len(), n0 + 1);
    let nn = r.notes.iter().find(|n| n.pitch == 60).unwrap();
    assert!(
        (nn.qn0 - 30.25).abs() < 1e-9 && (nn.len - 0.5).abs() < 1e-9,
        "{nn:?}"
    );
    // Le bord droit d'une note : sa longueur.
    b.draw(&mut v);
    let (id, _, y) = note_xy(&v, 74, 30.5);
    let n = *v.midi().unwrap().roll.get(id).unwrap();
    let (nx, _, nw, _) = v.note_rect(&n).unwrap();
    let xr = nx + nw - 1.0;
    assert!(matches!(
        v.hit(xr, y),
        Hit::Note {
            part: Part::Right,
            ..
        }
    ));
    down(&mut v, xr, y, Button::Left, m0());
    let x2 = xr + v.lay.ppq * 0.5;
    mv(&mut v, x2, y, m0());
    let a = up(&mut v, x2, y, Button::Left, m0());
    assert!(a.contains(&Act::Commit("CP Editor: note length")));
    assert!((v.midi().unwrap().roll.get(id).unwrap().len - 1.0).abs() < 1e-9);
    // Alt + clic : effacer.
    b.draw(&mut v);
    let (_, x, y) = note_xy(&v, 69, 28.0);
    let alt = Mods { alt: true, ..m0() };
    down(&mut v, x, y, Button::Left, alt);
    let a = up(&mut v, x, y, Button::Left, alt);
    assert!(a.contains(&Act::Commit("CP Editor: erase notes")));
    assert!(!v.midi().unwrap().roll.notes.iter().any(|n| n.pitch == 69));
    // Clic droit sur une note : la palette, la note choisie.
    b.draw(&mut v);
    let (id, x, y) = note_xy(&v, 71, 29.5);
    down(&mut v, x, y, Button::Right, m0());
    let a = up(&mut v, x, y, Button::Right, m0());
    assert_eq!(a, vec![Act::AuditionOff]);
    assert!(v.palette.is_some());
    assert!(v.midi().unwrap().roll.get(id).unwrap().sel);
    key(&mut v, vk::ESCAPE, m0());
    assert!(v.palette.is_none());
    b.shot(&mut v, "3_gestes");
}

#[test]
fn lasso_touches_velocite() {
    let mut b = Bench::new(1280, 760);
    let mut v = riff();
    b.draw(&mut v);
    // Le lasso (clic droit glisse) sur la premiere mesure, tout le clavier.
    let (x0, y0) = (v.x_of(15.9), v.lay.gy + 1.0);
    let (x1, y1) = (v.x_of(19.9), v.lay.gy + v.lay.gh - 1.0);
    down(&mut v, x0, y0, Button::Right, m0());
    mv(&mut v, x1, y1, m0());
    up(&mut v, x1, y1, Button::Right, m0());
    assert_eq!(v.midi().unwrap().roll.sel_count(), 8);
    // Fleche haut : un demi-ton, un pas d'annulation.
    let a = key(&mut v, vk::UP, m0());
    assert!(a.contains(&Act::Commit("CP Editor: transpose")));
    // Ctrl+D : la copie tombe sur la mesure suivante.
    let a = key(&mut v, 0x44, Mods { ctrl: true, ..m0() });
    assert!(a.contains(&Act::Commit("CP Editor: duplicate")));
    assert!(
        v.midi()
            .unwrap()
            .roll
            .notes
            .iter()
            .filter(|n| n.sel)
            .all(|n| n.qn0 >= 20.0)
    );
    // Supprimer.
    let a = key(&mut v, vk::DELETE, m0());
    assert!(a.contains(&Act::Commit("CP Editor: delete notes")));
    // La velocite d'une note : tiree vers le haut.
    b.draw(&mut v);
    let n = v
        .midi()
        .unwrap()
        .roll
        .notes
        .iter()
        .find(|n| n.pitch == 64)
        .copied()
        .unwrap();
    let x = v.x_of(n.qn0) + 1.0;
    let yb = v.lay.vel_y + v.lay.vel_h - 20.0;
    assert_eq!(v.hit(x, yb), Hit::Vel(n.id));
    down(&mut v, x, yb, Button::Left, m0());
    let y2 = v.lay.vel_y + 6.0;
    mv(&mut v, x, y2, m0());
    let a = up(&mut v, x, y2, Button::Left, m0());
    assert!(a.contains(&Act::Commit("CP Editor: velocity")));
    assert!(v.midi().unwrap().roll.get(n.id).unwrap().vel > 120);
    // Alt + fleche : la note suivante, entendue.
    let a = key(&mut v, vk::RIGHT, Mods { alt: true, ..m0() });
    assert!(matches!(a.first(), Some(Act::Audition { .. })));
    // Les transformations.
    v.midi_mut().unwrap().roll.select_all();
    assert_eq!(v.transform(51), vec![Act::Commit("CP Editor: length")]);
    assert!(v.palette_ops().iter().any(|o| o.label.contains("REAPER")));
}

#[test]
fn naviguer_comme_dans_reaper() {
    let mut b = Bench::new(1280, 760);
    let mut v = riff();
    b.draw(&mut v);
    let (mx, my) = (v.lay.sx + v.lay.sw * 0.5, v.lay.gy + 50.0);
    let q = v.qn_of(mx);
    let z = v.zoom;
    v.event(&Ev::Wheel {
        x: mx,
        y: my,
        dx: 0.0,
        dy: 1.0,
        mods: Mods {
            shift: true,
            ..m0()
        },
    });
    assert!(v.zoom > z && (v.qn_of(mx) - q).abs() < 1e-3);
    // Ctrl + molette : des rangs plus hauts, qui debordent.
    let rh = v.lay.rh;
    for _ in 0..4 {
        v.event(&Ev::Wheel {
            x: mx,
            y: my,
            dx: 0.0,
            dy: 1.0,
            mods: Mods { ctrl: true, ..m0() },
        });
    }
    b.draw(&mut v);
    assert!(v.lay.rh > rh && v.lay.content_h > v.lay.gh);
    // La molette seule : les rangs defilent.
    let vs = v.vscroll;
    v.event(&Ev::Wheel {
        x: mx,
        y: my,
        dx: 0.0,
        dy: -1.0,
        mods: m0(),
    });
    assert!(v.vscroll > vs);
    // Le cadrage demande : les notes reviennent toutes a l'ecran.
    v.vscroll = 0.0;
    b.draw(&mut v);
    assert!(!all_notes_on_screen(&v));
    v.fit();
    b.draw(&mut v);
    assert!(all_notes_on_screen(&v));
}

/// Le defaut du 2026-11-22 : glisser une note vers le haut l'envoyait en C9
/// (la vue se recadrait sur la note pendant le geste, qui remontait encore).
/// La camera ne bouge plus pendant un geste ; au bord, elle defile.
#[test]
fn glisser_ne_recadre_pas() {
    let mut b = Bench::new(1280, 760);
    let mut v = riff();
    b.draw(&mut v);
    let (rh, vs) = (v.lay.rh, v.vscroll);
    let (id, x, y) = note_xy(&v, 74, 30.5);
    down(&mut v, x, y, Button::Left, m0());
    // Trois rangs plus haut, image apres image.
    for k in 1..=6 {
        mv(&mut v, x, y - rh * 0.5 * k as f32, m0());
        b.draw(&mut v);
    }
    assert_eq!(v.midi().unwrap().roll.get(id).unwrap().pitch, 77);
    assert_eq!((v.lay.rh, v.vscroll), (rh, vs), "la vue n'a pas bouge");
    // Au-dessus de la grille : la vue defile, la note suit, sans zoom.
    let ya = v.lay.gy - 30.0;
    mv(&mut v, x, ya, m0());
    for _ in 0..10 {
        v.tick();
        b.draw(&mut v);
    }
    let p = v.midi().unwrap().roll.get(id).unwrap().pitch;
    assert!(v.vscroll < vs && p > 77 && p < 127, "{p}");
    assert_eq!(v.lay.rh, rh);
    let a = up(&mut v, x, ya, Button::Left, m0());
    assert!(a.contains(&Act::Commit("CP Editor: move notes")));
    // Relu (le meme item) : la camera reste ou elle est.
    let m = v.midi().unwrap().clone();
    let vs2 = v.vscroll;
    v.open_midi(m, false);
    b.draw(&mut v);
    assert_eq!(v.vscroll, vs2);
}

/// La table souris de REAPER (ROADMAP_Editeur.md §2) au-dela du clic et du
/// glisser simples.
#[test]
fn la_table_souris_de_reaper() {
    let mut b = Bench::new(1280, 760);
    let mut v = riff();
    b.draw(&mut v);
    // Un clic : la note choisie, le curseur la ou l'on clique (la ligne de
    // grille la plus proche), pas au debut de la note (Cedric, 2026-11-22).
    let (id, x, y) = note_xy(&v, 64, 25.0);
    down(&mut v, x, y, Button::Left, m0());
    let a = up(&mut v, x, y, Button::Left, m0());
    let want = (v.qn_of(x) / v.grid).round() * v.grid;
    assert!(want > 25.0, "le clic est dans la note, apres son debut");
    assert!(a.contains(&Act::Seek(want)), "{a:?}");
    // Maj+Win : double la longueur ; Ctrl+Win : la divise.
    let sw = Mods {
        shift: true,
        win: true,
        ..m0()
    };
    down(&mut v, x, y, Button::Left, sw);
    let a = up(&mut v, x, y, Button::Left, sw);
    assert!(a.contains(&Act::Commit("CP Editor: double length")));
    assert!((v.midi().unwrap().roll.get(id).unwrap().len - 2.0).abs() < 1e-9);
    let cw = Mods {
        ctrl: true,
        win: true,
        ..m0()
    };
    down(&mut v, x, y, Button::Left, cw);
    up(&mut v, x, y, Button::Left, cw);
    assert!((v.midi().unwrap().roll.get(id).unwrap().len - 1.0).abs() < 1e-9);
    // Ctrl + glisser sur la grille vide : la selection copiee, une mesure
    // plus loin.
    let n0 = v.midi().unwrap().roll.notes.len();
    let (gx, gy) = (
        v.x_of(26.1),
        v.row_y(v.row_of(48).unwrap()) + v.lay.rh * 0.5,
    );
    assert_eq!(v.hit(gx, gy), Hit::Grid);
    let ctrl = Mods { ctrl: true, ..m0() };
    down(&mut v, gx, gy, Button::Left, ctrl);
    let gx2 = gx + v.lay.ppq * 4.0;
    mv(&mut v, gx2, gy, ctrl);
    let a = up(&mut v, gx2, gy, Button::Left, ctrl);
    assert!(a.contains(&Act::Commit("CP Editor: copy notes")), "{a:?}");
    let r = &v.midi().unwrap().roll;
    assert_eq!(r.notes.len(), n0 + 1);
    assert!(
        r.notes
            .iter()
            .any(|n| n.pitch == 64 && (n.qn0 - 29.0).abs() < 1e-9 && n.chan == 0)
    );
    // Un clic Ctrl sur la grille : rien de choisi, le curseur sous la souris.
    b.draw(&mut v);
    down(&mut v, gx, gy, Button::Left, ctrl);
    let a = up(&mut v, gx, gy, Button::Left, ctrl);
    assert!(matches!(a.as_slice(), [Act::Seek(_)]));
    assert_eq!(v.midi().unwrap().roll.sel_count(), 0);
    // Maj+Ctrl+Alt glisser : un accord (trois rangs dans le meme pas).
    let sca = Mods {
        shift: true,
        ctrl: true,
        alt: true,
        win: false,
    };
    let (px, py) = (
        v.x_of(30.05),
        v.row_y(v.row_of(42).unwrap()) + v.lay.rh * 0.5,
    );
    down(&mut v, px, py, Button::Left, sca);
    let py2 = py - v.lay.rh * 2.0;
    mv(&mut v, px + 6.0, py2, sca);
    let a = up(&mut v, px + 6.0, py2, Button::Left, sca);
    assert!(a.contains(&Act::Commit("CP Editor: paint chords")), "{a:?}");
    let chord: Vec<i32> = v
        .midi()
        .unwrap()
        .roll
        .notes
        .iter()
        .filter(|n| n.sel)
        .map(|n| n.pitch)
        .collect();
    assert_eq!(chord, vec![42, 43, 44]);
    // Clic droit sur la grille : la palette.
    down(&mut v, gx, gy, Button::Right, m0());
    let a = up(&mut v, gx, gy, Button::Right, m0());
    assert!(a.is_empty() && v.palette.is_some());
    v.close_palette();
    // L'ecoute coupee : plus d'Audition.
    v.hear = false;
    b.draw(&mut v);
    let (_, x, y) = note_xy(&v, 64, 25.0);
    let a = down(&mut v, x, y, Button::Left, m0());
    assert!(!a.iter().any(|x| matches!(x, Act::Audition { .. })));
    up(&mut v, x, y, Button::Left, m0());
}

/// Les raccourcis : les defauts de REAPER, puis reaper-kb.ini (les lignes de
/// Cedric), puis l'action rendue en operation.
#[test]
fn les_raccourcis_de_reaper() {
    use crate::keys::{Bind, KeyMap, Named, named};
    // Trois defauts (la vraie liste vient de REAPER).
    let defs = [(0x802E, 40667, 1), (0x8026, 40138, 1), (0x51, 40469, 1)];
    let ini = concat!(
        "KEY 1 32806 40177 32060\t\t # MIDI Editor : HAUT : OVERRIDE DEFAULT : Edit: Move notes up one semitone\n",
        "KEY 1 81 40009 32060\t\t # MIDI Editor : Q : OVERRIDE DEFAULT : Quantize...\n",
        "KEY 255 248 40432 32060\t\t # MIDI Editor : Mousewheel\n",
        "KEY 1 8 0 32060\n",
        "KEY 9 68 _RS7d3c_fbfb 32060\t\t # MIDI Editor : Ctrl+D : Script\n",
        "KEY 1 90 _f988 32060\t\t # MIDI Editor : Z : Custom: Delete note under mouse cursor\n",
        "KEY 1 90 40001 0\n",
        "SCR 4 32060 RS7d3c_fbfb \"Custom: zaibuyidao_Duplicate Musical.lua\" \"x/y.lua\"\n",
        "ACT 0 32060 \"f988\" \"Custom: Delete note under mouse cursor\" 40001 40002\n",
    );
    let km = KeyMap::build(&defs, ini);
    // Retablir : Ctrl+Y aussi, que REAPER ne lie pas dans cette section (elle
    // partait a la fenetre principale) ; `reaper-kb.ini` peut la reprendre.
    let c = Mods { ctrl: true, ..m0() };
    assert_eq!(km.get(0x59, false, c), Some(&Bind::Cmd(40014)));
    let own = KeyMap::build(&defs, "KEY 9 89 40001 32060\n");
    assert_eq!(own.get(0x59, false, c), Some(&Bind::Cmd(40001)));
    let off = KeyMap::build(&defs, "KEY 9 89 0 32060\n");
    assert_eq!(off.get(0x59, false, c), None);
    assert!(KeyMap::build(&[], "").is_empty(), "sans REAPER : rien");
    let mut v = Ed::new();
    assert_eq!(v.command(40013), Some(vec![Act::Undo]));
    assert_eq!(v.command(40014), Some(vec![Act::Redo]));
    assert_eq!(km.get(vk::DELETE, true, m0()), Some(&Bind::Cmd(40667)));
    assert_eq!(
        km.get(vk::UP, true, m0()),
        Some(&Bind::Cmd(40177)),
        "remplace le defaut"
    );
    assert_eq!(km.get(0x51, false, m0()), Some(&Bind::Cmd(40009)));
    assert_eq!(km.get(vk::UP, false, m0()), None, "le pave numerique");
    let d = km.get(0x44, false, Mods { ctrl: true, ..m0() }).cloned();
    assert_eq!(
        d,
        Some(Bind::Named(
            "Custom: zaibuyidao_Duplicate Musical.lua".into()
        ))
    );
    let z = km.get(0x5A, false, m0()).cloned();
    assert_eq!(
        z,
        Some(Bind::Named("Custom: Delete note under mouse cursor".into()))
    );
    assert_eq!(
        named("Custom: zaibuyidao_Duplicate Musical.lua"),
        Some(Named::Duplicate)
    );
    assert_eq!(
        named(
            "Script: FTC_MeMagic (2-3) Horizontally zoom to item + Vertically zoom to all notes in item.lua"
        ),
        Some(Named::Fit)
    );
    // Les actions, sur le riff.
    let mut b = Bench::new(1280, 760);
    let mut v = riff();
    b.draw(&mut v);
    let sel = |v: &Ed| -> Vec<i32> {
        v.midi()
            .unwrap()
            .roll
            .notes
            .iter()
            .filter(|n| n.sel)
            .map(|n| n.pitch)
            .collect()
    };
    let s0 = sel(&v);
    let a = v.command(40177).unwrap();
    assert!(a.contains(&Act::Commit("CP Editor: transpose")));
    assert_eq!(sel(&v), s0.iter().map(|p| p + 1).collect::<Vec<_>>());
    assert_eq!(v.command(40016), Some(vec![Act::Play]));
    v.command(40197);
    assert!((v.grid - 0.5).abs() < 1e-9);
    assert!(
        v.command(40055)
            .unwrap()
            .contains(&Act::Commit("CP Editor: mute"))
    );
    assert!(
        v.midi()
            .unwrap()
            .roll
            .notes
            .iter()
            .filter(|n| n.sel)
            .all(|n| n.mute)
    );
    assert_eq!(v.command(99999), None);
    let a = v.named_cmd(Named::Duplicate);
    assert!(a.contains(&Act::Commit("CP Editor: duplicate")));
}

#[test]
fn le_clip_audio() {
    let mut b = Bench::new(1280, 560);
    let mut e = Ed::new();
    let wave = |n: usize| -> Vec<(f32, f32)> {
        (0..n)
            .map(|k| {
                let t = k as f32 / n as f32;
                let env = (1.0 - (t * 8.0).fract()).powf(2.0) * 0.8;
                (-env, env)
            })
            .collect()
    };
    e.open_audio(
        Audio {
            name: "Guitar 1 \u{00b7} Audio-03".into(),
            item: "{A}".into(),
            qn0: 8.0,
            qn1: 24.0,
            gain_db: -3.0,
            fade_in: 0.5,
            fade_out: 2.0,
            pitch: 0.0,
            rate: 1.0,
            reverse: false,
            peaks: Vec::new(),
            pk: (0.0, 0.0, 0),
            ..Audio::default()
        },
        true,
    );
    b.draw(&mut e);
    let (q0, q1, cols) = e.peaks_wanted().expect("des cretes");
    assert!(cols > 100);
    e.set_peaks(q0, q1, wave(cols));
    b.shot(&mut e, "4_audio");
    assert!(e.peaks_wanted().is_none());
    // Rogner le debut d'une mesure (calee).
    let x = e.x_of(8.0);
    let y = e.lay.gy + e.lay.gh * 0.6;
    assert_eq!(e.hit(x, y), Hit::EdgeL);
    down(&mut e, x, y, Button::Left, m0());
    let x2 = x + e.lay.ppq * 4.1;
    let a = mv(&mut e, x2, y, m0());
    assert_eq!(a, vec![Act::AudioLive]);
    let a = up(&mut e, x2, y, Button::Left, m0());
    assert_eq!(a, vec![Act::AudioCommit("CP Editor: trim")]);
    assert!((e.audio().unwrap().qn0 - 12.0).abs() < 1e-9);
    // La ligne du gain, tiree vers le bas.
    b.draw(&mut e);
    let gy = e.gain_y(-3.0);
    let gx = e.x_of(16.0);
    assert_eq!(e.hit(gx, gy), Hit::Gain);
    down(&mut e, gx, gy, Button::Left, m0());
    mv(&mut e, gx, gy + 40.0, m0());
    up(&mut e, gx, gy + 40.0, Button::Left, m0());
    assert!(e.audio().unwrap().gain_db < -3.0);
    // Maj : fin et sans saut, en plein geste aussi ; la hauteur au centieme.
    let shift = Mods {
        shift: true,
        ..m0()
    };
    b.draw(&mut e);
    let (px, py) = find_hit(&e, Hit::Pan(Pb::Knob(Set::Pitch)), 1280, 560).unwrap();
    down(&mut e, px, py, Button::Left, m0());
    mv(&mut e, px, py - 10.0, m0());
    let p = e.audio().unwrap().pitch;
    assert!(p >= 2.0 && p.fract() == 0.0, "{p}");
    mv(&mut e, px, py - 10.0, shift);
    assert_eq!(e.audio().unwrap().pitch, p);
    mv(&mut e, px, py - 13.0, shift);
    let a = up(&mut e, px, py - 13.0, Button::Left, shift);
    assert_eq!(a, vec![Act::AudioCommit("Pitch")]);
    let d = e.audio().unwrap().pitch - p;
    assert!(d > 0.05 && d < 0.6 && d.fract() != 0.0, "{d}");
    // Alt + clic enleve un fondu ; l'autre reste.
    b.draw(&mut e);
    let (fx, fy) = find_hit(&e, Hit::FadeOut, 1280, 560).unwrap();
    let alt = Mods { alt: true, ..m0() };
    assert_eq!(
        down(&mut e, fx, fy, Button::Left, alt),
        vec![Act::AudioLive, Act::AudioCommit("CP Editor: fade")]
    );
    assert!(up(&mut e, fx, fy, Button::Left, alt).is_empty());
    let a = e.audio().unwrap();
    assert_eq!((a.fade_in, a.fade_out), (0.5, 0.0));
}

/// La lane du bas : Maj est fin et part de la valeur ; le double-clic et
/// Alt + clic rendent celle de depart (la velocite, la chance).
#[test]
fn la_lane_du_bas_est_fine_et_revient() {
    let mut b = Bench::new(1280, 760);
    let mut v = riff();
    b.draw(&mut v);
    let n = *v
        .midi()
        .unwrap()
        .roll
        .notes
        .iter()
        .find(|n| n.pitch == 64)
        .unwrap();
    let vel = |v: &Ed| v.midi().unwrap().roll.get(n.id).unwrap().vel;
    let x = v.x_of(n.qn0) + 1.0;
    let y = v.lay.vel_y + v.lay.vel_h - 20.0;
    assert_eq!(v.hit(x, y), Hit::Vel(n.id));
    let shift = Mods {
        shift: true,
        ..m0()
    };
    let alt = Mods { alt: true, ..m0() };
    // Appuye loin de la valeur : elle ne saute pas, puis bouge peu.
    let v0 = vel(&v);
    down(&mut v, x, y, Button::Left, shift);
    assert_eq!(vel(&v), v0);
    mv(&mut v, x, y + 20.0, shift);
    let d = v0 - vel(&v);
    assert!((1..=10).contains(&d), "{d}");
    up(&mut v, x, y + 20.0, Button::Left, shift);
    let commit = |s| vec![Act::Commit(s)];
    assert_eq!(
        down(&mut v, x, y, Button::Left, alt),
        commit("CP Editor: velocity")
    );
    assert_eq!(vel(&v), 100);
    assert!(up(&mut v, x, y, Button::Left, alt).is_empty());
    assert!(v.midi().unwrap().roll.get(n.id).is_some());
    // La chance : tiree, puis rendue.
    v.midi_mut().unwrap().cell = true;
    v.lane_chance = true;
    b.draw(&mut v);
    assert!(v.chance_lane());
    let (x, y) = (v.x_of(n.qn0) + 1.0, v.lay.vel_y + v.lay.vel_h - 20.0);
    assert_eq!(v.hit(x, y), Hit::Vel(n.id));
    down(&mut v, x, y, Button::Left, m0());
    up(&mut v, x, y, Button::Left, m0());
    let chance = |v: &Ed| {
        let m = v.midi().unwrap();
        m.prob(m.roll.get(n.id).unwrap())
    };
    assert!(chance(&v) < 100);
    let a = v.event(&Ev::Down {
        x,
        y,
        b: Button::Left,
        dbl: true,
        mods: m0(),
    });
    assert_eq!(a, commit("CP Editor: chance"));
    assert_eq!(chance(&v), 100);
}

/// La premiere place ou la vue rend cette cible (en-tete compris).
fn find_hit(e: &Ed, h: Hit, w: i32, hgt: i32) -> Option<(f32, f32)> {
    for y in (0..hgt).step_by(2) {
        for x in (0..w).step_by(2) {
            if e.hit(x as f32, y as f32) == h {
                return Some((x as f32, y as f32));
            }
        }
    }
    None
}

#[test]
fn une_case_audio_de_la_session() {
    let mut b = Bench::new(1280, 560);
    let mut e = Ed::new();
    // Un fichier de 8 mesures ; la case en joue 4, qui bouclent.
    e.open_audio(
        Audio {
            name: "Drums 120".into(),
            item: "cell:{B}:0".into(),
            qn0: 0.0,
            qn1: 16.0,
            rate: 1.0,
            cell: Some(Cell {
                src_qn: 32.0,
                looped: true,
                ..Cell::default()
            }),
            ..Audio::default()
        },
        true,
    );
    b.draw(&mut e);
    // Le cadrage montre tout le fichier, et les cretes le couvrent.
    let (q0, q1, cols) = e.peaks_wanted().expect("des cretes");
    assert!(q0 <= 1e-9 && q1 >= 31.9, "{q0} {q1}");
    let wave: Vec<(f32, f32)> = (0..cols)
        .map(|k| {
            let t = k as f32 / cols as f32;
            let env = (1.0 - (t * 32.0).fract()).powf(3.0) * 0.8;
            (-env, env)
        })
        .collect();
    e.set_peaks(q0, q1, wave);
    b.shot(&mut e, "4b_case_audio");
    // Ses fondus se tirent, comme ceux d'un item.
    let y = e.lay.gy + 6.0;
    assert_eq!(e.hit(e.x_of(0.0) + 1.0, y), Hit::FadeIn);
    // On tire la region : elle avance d'une mesure (calee), sa longueur
    // reste.
    let x = e.x_of(6.0);
    let y = e.lay.gy + e.lay.gh * 0.7;
    assert_eq!(e.hit(x, y), Hit::Wave);
    down(&mut e, x, y, Button::Left, m0());
    let x2 = x + e.lay.ppq * 4.1;
    assert_eq!(mv(&mut e, x2, y, m0()), vec![Act::AudioLive]);
    let a = up(&mut e, x2, y, Button::Left, m0());
    assert_eq!(a, vec![Act::AudioCommit("CP Editor: move loop")]);
    let au = e.audio().unwrap();
    assert!((au.qn0 - 4.0).abs() < 1e-9 && (au.qn1 - 20.0).abs() < 1e-9);
    // Le bord droit ne passe pas la fin du fichier.
    b.draw(&mut e);
    let xr = e.x_of(20.0);
    assert_eq!(e.hit(xr, y), Hit::EdgeR);
    let far = xr + e.lay.ppq * 40.0;
    down(&mut e, xr, y, Button::Left, m0());
    mv(&mut e, far, y, m0());
    up(&mut e, far, y, Button::Left, m0());
    assert!((e.audio().unwrap().qn1 - 32.0).abs() < 1e-9);
    // La moitie, puis le double ; la boucle s'eteint (section Clip).
    e.info = Some(cell_info());
    e.pick_sec(Sec::Clip);
    b.draw(&mut e);
    let (hx, hy) = find_hit(&e, Hit::LenHalf, 1280, 560).expect("÷2");
    let a = down(&mut e, hx, hy, Button::Left, m0());
    assert_eq!(a, vec![Act::AudioLive, Act::AudioCommit("Length")]);
    up(&mut e, hx, hy, Button::Left, m0());
    assert!((e.audio().unwrap().qn1 - 18.0).abs() < 1e-9);
    b.draw(&mut e);
    let (dx, dy) = find_hit(&e, Hit::LenDouble, 1280, 560).expect("×2");
    down(&mut e, dx, dy, Button::Left, m0());
    up(&mut e, dx, dy, Button::Left, m0());
    assert!((e.audio().unwrap().qn1 - 32.0).abs() < 1e-9);
    b.draw(&mut e);
    let (lx, ly) = find_hit(&e, Hit::LoopToggle, 1280, 560).expect("boucle");
    down(&mut e, lx, ly, Button::Left, m0());
    up(&mut e, lx, ly, Button::Left, m0());
    assert!(!e.audio().unwrap().cell.as_ref().unwrap().looped);
    b.shot(&mut e, "4c_case_audio_one_shot");
}

/// Le cout d'une image de l'editeur, ancre en bas (2123 x 560) : entiere,
/// puis en tirant une note, comme le module dessine (les zones a refaire
/// seulement). `cargo test -p cp_editview --release -- --ignored --nocapture
/// banc`
#[test]
#[ignore]
fn banc_image_editeur() {
    let (w, h) = (2123, 560);
    let mut b = Bench::new(w, h);
    let mut v = riff();
    let ms = |t: std::time::Instant, n: f64| t.elapsed().as_secs_f64() * 1000.0 / n;
    b.draw(&mut v);
    let t = std::time::Instant::now();
    for _ in 0..20 {
        v.mark();
        b.draw(&mut v);
    }
    println!("banc editeur : {:.2} ms par image", ms(t, 20.0));
    let _ = v.take_damage(w, h);
    let id = v.midi().unwrap().roll.notes[3].id;
    let hit = Hit::Note {
        id,
        part: Part::Body,
    };
    let (x, y, _, _) = v.rect_of(hit).unwrap();
    let (x, y) = (x + 4.0, y + 3.0);
    down(&mut v, x, y, Button::Left, m0());
    let t = std::time::Instant::now();
    for k in 0..40 {
        mv(&mut v, x + k as f32 * 3.0, y - k as f32, m0());
        for r in v.take_damage(w, h) {
            let mut cv = Canvas::new(&mut b.s, &mut b.k);
            if cv.push_clip(r.x as f32, r.y as f32, r.w as f32, r.h as f32) {
                v.draw(&mut cv, &mut b.t, &mut b.icons, &b.th, w as f32, h as f32);
            }
        }
    }
    println!("banc glisser : {:.2} ms par mouvement", ms(t, 40.0));
}

/// Une vue jamais dessinee redessine toute sa fenetre (elle restait noire).
#[test]
fn une_vue_neuve_se_dessine_entiere() {
    let mut v = riff();
    assert_eq!(
        v.take_damage(640, 480),
        vec![cp_gfx::IRect::new(0, 0, 640, 480)]
    );
}

/// Le survol ne redessine que ses zones : chaque cible survolee doit donner,
/// redessinee par zones, la meme image qu'un dessin complet (sinon il
/// n'apparait qu'au prochain dessin complet).
#[test]
fn chaque_survol_se_redessine_tout_de_suite() {
    let (w, h) = (1400, 760);
    let mut b = Bench::new(w, h);
    let mut v = riff();
    b.draw(&mut v);
    let _ = v.take_damage(w, h);
    let targets: Vec<(f32, f32)> = v
        .boxes
        .iter()
        .map(|bx| (bx.0 + bx.2 * 0.5, bx.1 + bx.3 * 0.5))
        .collect();
    let mut seen: Vec<Hit> = Vec::new();
    let mut bad: Vec<String> = Vec::new();
    for (x, y) in targets {
        let hit = v.hit(x, y);
        if seen.contains(&hit) {
            continue;
        }
        seen.push(hit);
        let prev = v.hover;
        mv(&mut v, x, y, m0());
        for r in v.take_damage(w, h) {
            let mut cv = Canvas::new(&mut b.s, &mut b.k);
            if cv.push_clip(r.x as f32, r.y as f32, r.w as f32, r.h as f32) {
                v.draw(&mut cv, &mut b.t, &mut b.icons, &b.th, w as f32, h as f32);
            }
        }
        let partial = b.s.px.clone();
        let mut full = Surface::new(w, h);
        {
            let mut cv = Canvas::new(&mut full, &mut b.k);
            v.draw(&mut cv, &mut b.t, &mut b.icons, &b.th, w as f32, h as f32);
        }
        let _ = v.take_damage(w, h);
        let diff: Vec<usize> = (0..partial.len())
            .filter(|&k| partial[k] != full.px[k])
            .collect();
        if !diff.is_empty() {
            let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
            for &k in &diff {
                let (px, py) = (k as i32 % w, k as i32 / w);
                x0 = x0.min(px);
                y0 = y0.min(py);
                x1 = x1.max(px);
                y1 = y1.max(py);
            }
            bad.push(format!(
                "{prev:?} -> {hit:?} en ({x:.0},{y:.0}) : {} px de ({x0},{y0}) a ({x1},{y1})",
                diff.len()
            ));
            b.s.px.copy_from_slice(&full.px);
        }
    }
    assert!(
        bad.is_empty(),
        "{} survols en retard :\n{}",
        bad.len(),
        bad.join("\n")
    );
}

/// Le Mi (64, corde 1) du riff porte un bend d'un ton (Guitar Tab : canal
/// de la corde, etendue 12) : il se dessine au-dessus de la note, et la suit
/// quand on la glisse.
#[test]
fn le_bend_se_dessine_et_suit_la_note() {
    use cp_roll::expr::{Ev as Xe, Expr};
    let mut b = Bench::new(1280, 760);
    let mut v = riff();
    b.draw(&mut v);
    let (id, x, y) = note_xy(&v, 64, 25.0);
    let rh = v.lay.rh;
    let ppq = v.lay.ppq;
    // Ou la courbe passe : aux quatre cinquiemes de la note, deux rangs
    // au-dessus de son milieu (quelques pixels autour).
    let probe = |v: &Ed, b: &Bench| -> Vec<u32> {
        let n = *v.midi().unwrap().roll.get(id).unwrap();
        let (nx, ny, nw, nh) = v.note_rect(&n).unwrap();
        let px = (nx + nw * 0.8) as i32;
        let py = (ny + nh * 0.5 - 2.0 * rh).round() as i32;
        (-2..=2).map(|d| b.s.get(px, py + d)).collect()
    };
    let flat = probe(&v, &b);
    let mut evs = vec![
        Xe::cc(16.0, 0, 101, 0),
        Xe::cc(16.0, 0, 100, 0),
        Xe::cc(16.0, 0, 6, 12),
        Xe::pitch_bend(25.0 - 1.0 / 960.0, 0, 0.0),
    ];
    for k in 1..=8 {
        let t = k as f32 / 8.0;
        evs.push(Xe::pitch_bend(25.0 + 0.4 * t as f64, 0, 2.0 / 12.0 * t));
    }
    evs.push(Xe::pitch_bend(26.5, 0, 0.0));
    {
        let m = v.midi_mut().unwrap();
        m.expr = Expr::new(&m.roll.notes, &evs);
    }
    v.mark();
    b.shot(&mut v, "8_bend");
    assert_ne!(probe(&v, &b), flat, "le bend se voit au-dessus de la note");
    // Glisser la note d'une noire : la courbe suit, et l'ecriture aussi.
    down(&mut v, x, y, Button::Left, m0());
    mv(&mut v, x + ppq * 1.02, y, m0());
    let a = up(&mut v, x + ppq * 1.02, y, Button::Left, m0());
    assert!(a.contains(&Act::Commit("CP Editor: move notes")), "{a:?}");
    b.draw(&mut v);
    let moved = probe(&v, &b);
    // Sans la courbe, au meme endroit : le fond.
    let bare = {
        let m = v.midi_mut().unwrap();
        let keep = std::mem::take(&mut m.expr);
        v.mark();
        b.draw(&mut v);
        let p = probe(&v, &b);
        v.midi_mut().unwrap().expr = keep;
        p
    };
    assert_ne!(moved, bare, "la courbe a suivi la note");
    let m = v.midi().unwrap();
    let out = m.expr.carry(&m.roll.notes);
    let top = out
        .iter()
        .filter(|e| e.bend().is_some_and(|x| x > 0.15))
        .map(|e| e.qn)
        .fold(f64::MIN, f64::max);
    assert!((top - 26.4).abs() < 1e-9, "{top}");
}

/// Le menu des notes porte les generateurs de l'ancien editeur : accords,
/// arpeges, rythmes euclidiens ; chacun s'ecrit en un pas d'annulation et
/// garde le canal (la corde).
#[test]
fn accords_arpeges_et_euclides_du_menu() {
    let mut v = riff();
    let ops = v.palette_ops();
    let has = |t: &str| ops.iter().any(|o| o.label.starts_with(t));
    assert!(has("Chord: Major") && has("Arpeggio up-down") && has("Euclid 5/16"));
    // Le Mi (64, canal 0) choisi seul : un accord majeur.
    let id = v
        .midi()
        .unwrap()
        .roll
        .notes
        .iter()
        .find(|n| n.pitch == 64 && (n.qn0 - 25.0).abs() < 1e-9)
        .unwrap()
        .id;
    v.midi_mut().unwrap().roll.select_only(id);
    let a = v.transform(71);
    assert_eq!(a, vec![Act::Commit("CP Editor: chord")]);
    let sel: Vec<(i32, i32)> = v
        .midi()
        .unwrap()
        .roll
        .notes
        .iter()
        .filter(|n| n.sel)
        .map(|n| (n.pitch, n.chan))
        .collect();
    assert_eq!(sel, vec![(64, 0), (68, 0), (71, 0)]);
    // Puis arpege, montant : la noire de l'accord en doubles croches.
    v.set_grid(0.25);
    assert_eq!(v.transform(80), vec![Act::Commit("CP Editor: arpeggio")]);
    let arp: Vec<i32> = v
        .midi()
        .unwrap()
        .roll
        .notes
        .iter()
        .filter(|n| n.sel)
        .map(|n| n.pitch)
        .collect();
    assert_eq!(&arp[..3], &[64, 68, 71]);
    // Un euclide 3/8 sur la mesure du curseur, a la hauteur choisie.
    assert_eq!(v.transform(90), vec![Act::Commit("CP Editor: euclid")]);
    let n = v
        .midi()
        .unwrap()
        .roll
        .notes
        .iter()
        .filter(|n| n.sel)
        .count();
    assert_eq!(n, 3);
}

#[test]
fn la_saisie_pas_a_pas() {
    let mut v = riff();
    v.set_grid(0.5);
    v.edit_cursor = Some(40.0);
    // Eteinte : rien.
    assert!(v.step_notes(&[0x90 | 60 << 8 | 100 << 16]).is_empty());
    let ops = v.palette_ops();
    assert!(ops.iter().any(|o| o.id == 61 && o.setting == Some(false)));
    assert_eq!(v.transform(61), vec![Act::StepListen(true)]);
    // Une note : posee au curseur, longue d'un pas, le curseur avance.
    let a = v.step_notes(&[0x90 | 60 << 8 | 90 << 16, 0x80 | 60 << 8]);
    assert_eq!(
        a,
        vec![Act::Commit("CP Editor: step input"), Act::Seek(40.5)]
    );
    let at = |v: &Ed, q: f64| -> Vec<(i32, i32)> {
        let mut x: Vec<(i32, i32)> = v
            .midi()
            .unwrap()
            .roll
            .notes
            .iter()
            .filter(|n| (n.qn0 - q).abs() < 1e-9 && (n.len - 0.5).abs() < 1e-9)
            .map(|n| (n.pitch, n.vel))
            .collect();
        x.sort();
        x
    };
    assert_eq!(at(&v, 40.0), vec![(60, 90)]);
    // Trois notes ensemble : un accord au pas suivant, le curseur avance une
    // fois.
    let later = std::time::Instant::now() + std::time::Duration::from_millis(400);
    let a = v.step_notes_at(
        &[
            0x90 | 64 << 8 | 80 << 16,
            0x90 | 67 << 8 | 80 << 16,
            0x90 | 72 << 8 | 80 << 16,
        ],
        later,
    );
    assert_eq!(
        a,
        vec![Act::Commit("CP Editor: step input"), Act::Seek(41.0)]
    );
    assert_eq!(at(&v, 40.5), vec![(64, 80), (67, 80), (72, 80)]);
    // Pendant la lecture : rien.
    v.playing = true;
    assert!(v.step_notes(&[0x90 | 62 << 8 | 80 << 16]).is_empty());
    v.playing = false;
    assert_eq!(v.transform(61), vec![Act::StepListen(false)]);
}

#[test]
fn la_saisie_pas_a_pas_avance_sur_une_note_deja_la() {
    // La note jouee existe deja au curseur : pas de doublon, mais le curseur
    // avance. Et un trait rapide n'est pas un accord : la fenetre part de
    // la premiere note.
    let mut v = riff();
    v.set_grid(0.5);
    v.edit_cursor = Some(40.0);
    v.transform(61);
    let t0 = std::time::Instant::now();
    v.step_notes_at(&[0x90 | 60 << 8 | 90 << 16], t0);
    v.edit_cursor = Some(40.0);
    let a = v.step_notes_at(
        &[0x90 | 60 << 8 | 90 << 16],
        t0 + std::time::Duration::from_millis(300),
    );
    assert_eq!(
        a,
        vec![Act::Seek(40.5)],
        "pas de doublon, le curseur avance"
    );
    let t1 = t0 + std::time::Duration::from_millis(600);
    v.step_notes_at(&[0x90 | 62 << 8 | 90 << 16], t1);
    v.step_notes_at(
        &[0x90 | 64 << 8 | 90 << 16],
        t1 + std::time::Duration::from_millis(40),
    );
    // La troisieme note, a 80 ms de la premiere : un nouveau pas.
    let a = v.step_notes_at(
        &[0x90 | 65 << 8 | 90 << 16],
        t1 + std::time::Duration::from_millis(80),
    );
    assert!(a.iter().any(|x| matches!(x, Act::Seek(_))), "{a:?}");
}

/// La palette du clic droit : neuf groupes ; le survol d'un groupe l'ouvre,
/// le survol d'une icone montre son resultat sans rien toucher, une icone
/// qui ne changerait rien est eteinte ; un clic applique (un pas
/// d'annulation) et ferme, Maj+clic la garde ; la molette change un rythme
/// euclidien ; le dernier groupe revient.
#[test]
fn la_palette_du_clic_droit() {
    let mut b = Bench::new(1280, 760);
    let mut v = riff();
    b.draw(&mut v);
    // Le Mi (64) choisi, clic droit dessus.
    let (id, x, y) = note_xy(&v, 64, 25.0);
    down(&mut v, x, y, Button::Right, m0());
    up(&mut v, x, y, Button::Right, m0());
    assert!(v.palette.is_some());
    assert!(v.midi().unwrap().roll.get(id).unwrap().sel);
    b.draw(&mut v);
    let cell = |v: &Ed, h: Hit| {
        v.boxes
            .iter()
            .rev()
            .find(|b| b.4 == h)
            .map(|b| (b.0 + b.2 * 0.5, b.1 + b.3 * 0.5))
            .unwrap_or_else(|| panic!("{h:?} n'est pas dessinee"))
    };
    // Neuf groupes ; les arpeges ouverts d'office.
    let cats = v
        .boxes
        .iter()
        .filter(|b| matches!(b.4, Hit::PalCat(_)))
        .count();
    assert_eq!(cats, 9);
    assert_eq!(v.palette.as_ref().unwrap().cat, Cat::Arp);
    // Passer sur les accords ne les ouvre pas (« super jumpy », 2026-11-29) ;
    // s'y arreter un instant, si.
    let (cx, cy) = cell(&v, Hit::PalCat(4));
    mv(&mut v, cx - 30.0, cy, m0());
    mv(&mut v, cx, cy, m0());
    assert_eq!(v.palette.as_ref().unwrap().cat, Cat::Arp);
    assert!(!v.pal_poll());
    std::thread::sleep(cp_palette::DWELL + std::time::Duration::from_millis(20));
    assert!(v.pal_poll());
    assert_eq!(v.palette.as_ref().unwrap().cat, Cat::Chord);
    b.draw(&mut v);
    // Une seule note choisie : « Major » l'apercoit, rien ne change encore.
    let before = v.midi().unwrap().roll.notes.len();
    let (mx, my) = cell(&v, Hit::PalOp(71));
    mv(&mut v, mx, my, m0());
    let pv = v
        .palette
        .as_ref()
        .unwrap()
        .preview
        .as_ref()
        .expect("un apercu");
    assert_eq!(pv.0, 71);
    assert_eq!(pv.1.roll.notes.len(), before + 2);
    assert_eq!(v.midi().unwrap().roll.notes.len(), before);
    b.shot(&mut v, "20_palette_apercu");
    // Le clic : applique, ferme.
    let a = down(&mut v, mx, my, Button::Left, m0());
    assert_eq!(a, vec![Act::Commit("CP Editor: chord")]);
    assert!(v.palette.is_none());
    assert_eq!(v.midi().unwrap().roll.notes.len(), before + 2);
    // Rouverte : sur les accords (le dernier groupe utilise).
    v.open_palette(x, y);
    assert_eq!(v.palette.as_ref().unwrap().cat, Cat::Chord);
    // Rien de choisi : les operations portent sur toutes les notes (comme
    // REAPER). Sans gamme, « caler sur la gamme » ne ferait rien, ni
    // « enlever le bend » sans bend : eteintes.
    v.midi_mut().unwrap().roll.clear_sel();
    v.pal_refresh();
    let ok = &v.palette.as_ref().unwrap().ok;
    assert!(!ok.contains(&15) && !ok.contains(&107));
    assert!(ok.contains(&1) && ok.contains(&11));
    // Maj+clic : applique et reste ouverte.
    v.palette.as_mut().unwrap().cat = Cat::Select;
    b.draw(&mut v);
    let (sx, sy) = cell(&v, Hit::PalOp(1));
    down(
        &mut v,
        sx,
        sy,
        Button::Left,
        Mods {
            shift: true,
            ..m0()
        },
    );
    assert!(v.palette.is_some());
    assert!(v.midi().unwrap().roll.notes.iter().all(|n| n.sel));
    // La molette sur un euclide : un coup de plus.
    v.palette.as_mut().unwrap().cat = Cat::Euclid;
    b.draw(&mut v);
    let (ex, ey) = cell(&v, Hit::PalOp(90));
    assert_eq!(v.euclid[0], (3, 8));
    v.event(&Ev::Wheel {
        x: ex,
        y: ey,
        dx: 0.0,
        dy: 1.0,
        mods: m0(),
    });
    assert_eq!(v.euclid[0], (4, 8));
    b.shot(&mut v, "21_palette_euclide");
    // Un clic hors de la palette la ferme, sans rien faire d'autre.
    let n0 = v.midi().unwrap().roll.notes.len();
    let a = down(&mut v, 700.0, 400.0, Button::Left, m0());
    assert!(a.is_empty() && v.palette.is_none());
    assert_eq!(v.midi().unwrap().roll.notes.len(), n0);
}

/// Un bend pose par la palette, puis ses poignees : le sommet monte d'un
/// ton (cale au quart de ton), Alt+clic l'enleve ; une copie de la note ne
/// change pas avec elle.
#[test]
fn les_bends_de_l_editeur_et_leurs_poignees() {
    let mut b = Bench::new(1280, 760);
    let mut v = riff();
    // Une etendue de 12 demi-tons sur la corde 0 (comme Guitar Tab).
    {
        let md = v.midi_mut().unwrap();
        let evs = [
            cp_roll::expr::Ev::cc(0.0, 0, 101, 0),
            cp_roll::expr::Ev::cc(0.0, 0, 100, 0),
            cp_roll::expr::Ev::cc(0.0, 0, 6, 12),
        ];
        md.expr = cp_roll::expr::Expr::new(&md.roll.notes, &evs);
    }
    b.draw(&mut v);
    let (id, _, _) = note_xy(&v, 64, 25.0);
    v.midi_mut().unwrap().roll.select_only(id);
    // Un bend d'un ton.
    assert_eq!(v.transform(101), vec![Act::Commit("CP Editor: bend")]);
    let n = *v.midi().unwrap().roll.get(id).unwrap();
    let c = v.midi().unwrap().expr.curve(&n);
    let top = c.iter().map(|p| p.1).fold(0.0f32, f32::max);
    assert!((top - 2.0).abs() < 0.01, "{c:?}");
    b.draw(&mut v);
    // La poignee du sommet : on la tire d'un rang vers le haut, un demi-ton.
    let (_, peak) = v.bend_points(&n).expect("les poignees");
    assert_eq!(v.hit(peak.0, peak.1), Hit::BendPeak(id));
    let rh = v.lay.rh;
    down(&mut v, peak.0, peak.1, Button::Left, m0());
    mv(&mut v, peak.0, peak.1 - rh * 2.1, m0());
    b.shot(&mut v, "22_bend_poignee");
    let a = up(&mut v, peak.0, peak.1 - rh * 2.1, Button::Left, m0());
    assert_eq!(a, vec![Act::Commit("CP Editor: bend")]);
    let n = *v.midi().unwrap().roll.get(id).unwrap();
    let c = v.midi().unwrap().expr.curve(&n);
    let top = c.iter().map(|p| p.1).fold(0.0f32, f32::max);
    assert!((top - 4.0).abs() < 0.01, "cale au quart de ton : {top}");
    assert_eq!(bend_label(top), "2");
    // Une copie de la note (meme expression) : son bend ne bouge pas quand
    // on change celui de l'original.
    {
        let md = v.midi_mut().unwrap();
        let mut cp = *md.roll.get(id).unwrap();
        cp.id = 9_999;
        cp.qn0 += 4.0;
        cp.anchor += 4.0;
        cp.sel = false;
        md.roll.notes.push(cp);
    }
    let copy = *v.midi().unwrap().roll.get(9_999).unwrap();
    let copy_top = |v: &Ed| {
        v.midi()
            .unwrap()
            .expr
            .curve(&copy)
            .iter()
            .map(|p| p.1)
            .fold(0.0f32, f32::max)
    };
    assert!((copy_top(&v) - 4.0).abs() < 0.01);
    // Alt+clic sur le sommet : l'original redevient droit, la copie garde
    // son bend.
    b.draw(&mut v);
    let n = *v.midi().unwrap().roll.get(id).unwrap();
    let (_, peak) = v.bend_points(&n).expect("les poignees");
    let a = down(
        &mut v,
        peak.0,
        peak.1,
        Button::Left,
        Mods { alt: true, ..m0() },
    );
    assert_eq!(a, vec![Act::Commit("CP Editor: remove bend")]);
    let n = *v.midi().unwrap().roll.get(id).unwrap();
    assert!(v.midi().unwrap().expr.curve(&n).is_empty());
    assert!((copy_top(&v) - 4.0).abs() < 0.01, "la copie garde son bend");
    // Au-dela de l'etendue (2 demi-tons sans reglage), « 1½ » est eteint.
    let mut w = riff();
    b.draw(&mut w);
    let (id2, x2, y2) = note_xy(&w, 64, 25.0);
    w.midi_mut().unwrap().roll.select_only(id2);
    w.open_palette(x2, y2);
    let ok = &w.palette.as_ref().unwrap().ok;
    assert!(ok.contains(&101) && !ok.contains(&102));
}

/// L'onglet de la vue ancree : en bas a gauche, au pied du clavier, sans
/// place prise (la barre ne bouge pas), le curseur de deplacement ; un clic
/// ne fait rien, un glisser de quelques pixels passe la main a REAPER ; un
/// clic droit ouvre le menu de la vue.
#[test]
fn l_onglet_de_la_vue_ancree() {
    let mut b = Bench::new(1280, 760);
    let mut v = riff();
    b.draw(&mut v);
    let snap = v.rect_of(Hit::Snap).unwrap();
    v.dock.shown = true;
    b.draw(&mut v);
    let r = v.rect_of(Hit::DockHandle).expect("l'onglet");
    assert!(r.0 < 10.0 && r.1 + r.3 == 760.0 && r.3 >= 18.0 && r.2 < 100.0);
    assert_eq!(v.rect_of(Hit::Snap).unwrap(), snap);
    let (x, y) = (r.0 + 10.0, r.1 + r.3 * 0.5);
    assert_eq!(v.hit(x, y), Hit::DockHandle);
    assert_eq!(v.pointer(x, y, m0()), cp_ui::Pointer::ItemMove);
    assert!(v.label(Hit::DockHandle).unwrap().contains("another docker"));
    down(&mut v, x, y, Button::Left, m0());
    assert!(mv(&mut v, x + 2.0, y, m0()).is_empty());
    assert!(up(&mut v, x + 2.0, y, Button::Left, m0()).is_empty());
    down(&mut v, x, y, Button::Left, m0());
    assert_eq!(mv(&mut v, x + 12.0, y + 6.0, m0()), vec![Act::DockGrab]);
    assert!(mv(&mut v, x + 40.0, y + 30.0, m0()).is_empty());
    let a = down(&mut v, x, y, Button::Right, m0());
    assert!(matches!(a.as_slice(), [Act::ViewMenu { .. }]), "{a:?}");
    b.shot(&mut v, "23_poignee");
}

/// La timeline de l'item seul (le bouton de la barre) : la regle et la grille
/// partent du debut de l'item, le magnetisme et la quantification aussi ; la
/// vue ne defile pas hors de l'item et ne dezoome pas au-dela de lui.
#[test]
fn la_timeline_de_l_item_seul() {
    let mut b = Bench::new(1280, 760);
    let mut v = riff();
    // L'item commence hors de la grille du projet (un jeu libre).
    let d = 0.37;
    if let Clip::Midi(m) = &mut v.clip {
        m.qn0 += d;
        m.qn1 += d;
        for n in &mut m.roll.notes {
            n.qn0 += d;
            n.anchor += d;
        }
    }
    v.fit();
    b.draw(&mut v);
    assert_eq!(v.origin(), 0.0);
    // La grille du projet : la noire 16 attire, pas le debut de l'item.
    assert!((v.snap_near(16.01, true) - 16.0).abs() < 1e-9);
    eye(&mut v, "Bars from the item");
    assert!(v.isolate);
    b.draw(&mut v);
    let (a, z) = v.span().unwrap();
    assert!((v.origin() - a).abs() < 1e-9);
    // Le magnetisme part du debut de l'item.
    let g = v.grid;
    assert!((v.snap_near(a + g * 1.1, true) - (a + g)).abs() < 1e-9);
    // La vue reste sur l'item : ni a gauche, ni plus large que lui.
    let (lo, hi) = v.hrange();
    assert!(lo < a && hi > z && hi - lo < (z - a) * 1.1);
    v.scroll = 0.0;
    v.zoom = 1.0;
    b.draw(&mut v);
    assert!(v.scroll >= lo - 1e-9, "{} < {lo}", v.scroll);
    assert!(v.view_qn() <= hi - lo + 1e-6);
    v.scroll = 500.0;
    b.draw(&mut v);
    assert!(v.scroll + v.view_qn() <= hi + 1e-6);
    // La quantification aussi : une note a un tic du debut y revient.
    if let Clip::Midi(m) = &mut v.clip {
        for n in &mut m.roll.notes {
            n.sel = false;
        }
        let n = &mut m.roll.notes[0];
        n.sel = true;
        n.qn0 = a + 0.02;
    }
    v.quantize();
    let q = v
        .midi()
        .unwrap()
        .roll
        .notes
        .iter()
        .find(|n| n.sel)
        .unwrap()
        .qn0;
    assert!((q - a).abs() < 1e-9, "{q} != {a}");
    v.fit();
    b.shot(&mut v, "24_timeline_de_l_item");
}

#[test]
fn une_case_midi_regle_sa_longueur() {
    let mut b = Bench::new(1280, 560);
    let mut e = Ed::new();
    e.open_midi(
        Midi {
            roll: Roll::from_notes([(0.0, 1.0, 60, 0, 100, false, false)]),
            name: "Clip 1".into(),
            item: "cell:{B}:0".into(),
            qn0: 0.0,
            qn1: 8.0,
            cell: true,
            ..Midi::default()
        },
        true,
    );
    e.info = Some(cell_info());
    e.pick_sec(Sec::Clip);
    b.draw(&mut e);
    b.shot(&mut e, "4d_case_midi");
    let (x, y) = find_hit(&e, Hit::LenDouble, 1280, 560).expect("×2");
    let a = down(&mut e, x, y, Button::Left, m0());
    assert_eq!(a, vec![Act::CellCommit("Double length")]);
    up(&mut e, x, y, Button::Left, m0());
    assert!((e.midi().unwrap().qn1 - 16.0).abs() < 1e-9);
    b.draw(&mut e);
    let (x, y) = find_hit(&e, Hit::LenHalf, 1280, 560).expect("÷2");
    assert_eq!(
        down(&mut e, x, y, Button::Left, m0()),
        vec![Act::CellCommit("Half length")]
    );
    assert!((e.midi().unwrap().qn1 - 8.0).abs() < 1e-9);
}

#[test]
fn la_fin_d_une_case_se_tire_sur_la_regle() {
    let mut b = Bench::new(1280, 560);
    let mut e = Ed::new();
    e.open_midi(
        Midi {
            roll: Roll::from_notes([(0.0, 1.0, 60, 0, 100, false, false)]),
            name: "Clip 1".into(),
            item: "cell:{B}:0".into(),
            qn0: 0.0,
            qn1: 8.0,
            cell: true,
            ..Midi::default()
        },
        true,
    );
    b.draw(&mut e);
    // La poignee de fin, en haut de la regle ; la boucle est en bas.
    let ry = e.lay.top + e.lay.ruler_h * 0.25;
    let xb = e.x_of(8.0);
    assert_eq!(e.hit(xb - 2.0, ry), Hit::CellEnd);
    assert_eq!(e.hit(e.x_of(4.0), ry), Hit::Ruler);
    // Tiree d'une mesure et un peu : calee sur la mesure.
    assert!(down(&mut e, xb - 2.0, ry, Button::Left, m0()).is_empty());
    let bar = e.lay.ppq * 4.0;
    mv(&mut e, xb - 2.0 + bar * 1.2, ry, m0());
    assert!((e.midi().unwrap().qn1 - 12.0).abs() < 1e-9);
    b.draw(&mut e);
    b.shot(&mut e, "4e_case_fin_tiree");
    let a = up(&mut e, xb - 2.0 + bar * 1.2, ry, Button::Left, m0());
    let commit = vec![Act::CellCommit("Length")];
    assert_eq!(a, commit);
    // Jamais moins d'une mesure.
    b.draw(&mut e);
    let xb = e.x_of(12.0);
    let far = e.lay.sx - 50.0;
    down(&mut e, xb - 2.0, ry, Button::Left, m0());
    mv(&mut e, far, ry, m0());
    assert_eq!(up(&mut e, far, ry, Button::Left, m0()), commit);
    assert!((e.midi().unwrap().qn1 - 4.0).abs() < 1e-9);
    // Maj : sur la grille.
    b.draw(&mut e);
    e.grid = 1.0;
    let xb = e.x_of(4.0);
    let sh = Mods {
        shift: true,
        ..m0()
    };
    let to = xb - 2.0 + e.lay.ppq * 1.1;
    down(&mut e, xb - 2.0, ry, Button::Left, sh);
    mv(&mut e, to, ry, sh);
    assert_eq!(up(&mut e, to, ry, Button::Left, sh), commit);
    assert!((e.midi().unwrap().qn1 - 5.0).abs() < 1e-9);
    // La puce : un clic ouvre le menu, la molette ajoute une mesure.
    e.info = Some(cell_info());
    e.pick_sec(Sec::Clip);
    b.draw(&mut e);
    let (x, y) = find_hit(&e, Hit::LenChip, 1280, 560).expect("longueur");
    assert!(matches!(
        down(&mut e, x, y, Button::Left, m0())[..],
        [Act::LenMenu { .. }]
    ));
    up(&mut e, x, y, Button::Left, m0());
    let a = e.event(&Ev::Wheel {
        x,
        y,
        dx: 0.0,
        dy: 1.0,
        mods: m0(),
    });
    assert_eq!(a, commit);
    assert!((e.midi().unwrap().qn1 - 8.0).abs() < 1e-9);
    assert_eq!(e.set_cell_len(16.0), commit);
}

#[test]
fn la_chance_des_notes_et_le_debut_de_la_boucle() {
    let mut b = Bench::new(1280, 560);
    let mut e = Ed::new();
    let mut probs = std::collections::HashMap::new();
    probs.insert(2u64, 40u8);
    e.open_midi(
        Midi {
            roll: Roll::from_notes([
                (0.0, 1.0, 60, 0, 100, false, false),
                (1.0, 1.0, 64, 0, 100, false, false),
            ]),
            name: "Clip 1".into(),
            item: "cell:{B}:0".into(),
            qn0: 0.0,
            qn1: 8.0,
            cell: true,
            probs,
            ..Midi::default()
        },
        true,
    );
    b.draw(&mut e);
    // La lane du bas passe en probabilite par son icone.
    let (lx, ly) = (e.lay.sx - 20.0, e.lay.vel_y + e.lay.vel_h * 0.5);
    assert_eq!(e.hit(lx, ly), Hit::LaneMode);
    down(&mut e, lx, ly, Button::Left, m0());
    up(&mut e, lx, ly, Button::Left, m0());
    assert!(e.chance_lane());
    b.draw(&mut e);
    b.shot(&mut e, "4g_chance_et_boucle");
    let id2 = e.midi().unwrap().roll.notes[1].id;
    assert_eq!(e.label(Hit::Vel(id2)).as_deref(), Some("Chance 40 %"));
    // Tirer la barre de la premiere note vers le bas : la chance baisse ;
    // relachee, la case s'ecrit.
    let x = e.x_of(0.0) + 1.0;
    let top = e.lay.vel_y + 6.0 * e.scale;
    let id1 = e.midi().unwrap().roll.notes[0].id;
    assert_eq!(e.hit(x, top), Hit::Vel(id1));
    down(&mut e, x, top, Button::Left, m0());
    let mid = e.lay.vel_y + e.lay.vel_h * 0.5;
    mv(&mut e, x, mid, m0());
    let a = up(&mut e, x, mid, Button::Left, m0());
    assert_eq!(a, vec![Act::Commit("CP Editor: chance")]);
    let m = e.midi().unwrap();
    let p = m.prob(&m.roll.notes[0]);
    assert!((40..=60).contains(&p), "{p}");
    // La seconde n'a pas bouge (elle n'etait pas choisie).
    assert_eq!(m.prob(&m.roll.notes[1]), 40);
    // Le debut de la boucle : la poignee au pied de la regle, tiree d'une
    // mesure.
    let ry = e.lay.top + e.lay.ruler_h - 3.0;
    let x0 = e.x_of(0.0) + 2.0;
    assert_eq!(e.hit(x0, ry), Hit::CellLoop);
    down(&mut e, x0, ry, Button::Left, m0());
    let x1 = x0 + e.lay.ppq * 4.2;
    mv(&mut e, x1, ry, m0());
    assert_eq!(
        up(&mut e, x1, ry, Button::Left, m0()),
        vec![Act::CellCommit("Loop")]
    );
    assert_eq!(e.midi().unwrap().loop_span(), (4.0, 8.0));
    b.draw(&mut e);
    // Double-clic : tout le clip boucle.
    let xa = e.x_of(4.0) + 2.0;
    assert_eq!(e.hit(xa, ry), Hit::CellLoop);
    let a = e.event(&Ev::Down {
        x: xa,
        y: ry,
        b: Button::Left,
        dbl: true,
        mods: m0(),
    });
    assert_eq!(a, vec![Act::CellCommit("Loop")]);
    assert_eq!(e.midi().unwrap().loop_span(), (0.0, 8.0));
}

#[test]
fn une_prise_se_voit_en_direct() {
    let mut b = Bench::new(1280, 560);
    let mut e = Ed::new();
    e.rows_mode = Rows::Notes;
    e.open_midi(
        Midi {
            roll: Roll::from_notes([(0.0, 1.0, 60, 0, 100, false, false)]),
            name: "Clip 1".into(),
            item: "cell:{B}:0".into(),
            qn0: 0.0,
            qn1: 8.0,
            cell: true,
            ..Midi::default()
        },
        true,
    );
    b.draw(&mut e);
    assert!(!e.rows.contains(&72));
    e.set_live(Some(vec![
        LiveNote {
            qn0: 1.0,
            qn1: 1.5,
            pitch: 72,
            vel: 110,
        },
        LiveNote {
            qn0: 2.0,
            qn1: 3.25,
            pitch: 64,
            vel: 60,
        },
    ]));
    e.set_playhead(Some(3.25), true);
    b.draw(&mut e);
    b.shot(&mut e, "4f_prise_en_direct");
    // Les hauteurs jouees ont leur rang, meme en mode Notes.
    assert!(e.rows.contains(&72) && e.rows.contains(&64));
    // La prise finie : les rangs reviennent.
    e.set_live(None);
    b.draw(&mut e);
    assert!(!e.rows.contains(&72));
}

#[test]
fn un_kit_montre_ses_sons() {
    let mut b = Bench::new(1280, 760);
    let mut v = riff();
    // Les sons d'un kit (le Sampler) : en mode Notes, leurs rangs se
    // montrent meme vides, nommes ; les rangs joues restent.
    v.row_names = vec![
        (36, "Kick 808".into()),
        (38, "Snare Tight".into()),
        (42, "Hat Closed".into()),
        (100, "Crash Long Tail Wide".into()),
    ];
    v.rows_mode = Rows::Notes;
    v.mark();
    b.shot(&mut v, "3_kit");
    for p in [36, 38, 42, 100] {
        assert!(v.rows.contains(&p), "{p}");
    }
    assert_eq!(v.rows.len(), 20);
    assert!(v.label(Hit::Key(36)).unwrap().contains("Kick 808"));
    // Le mode choisi ne bouge pas.
    assert_eq!(v.rows_pref, Rows::Fit);
}

// ---------------------------------------------------------------------------
// Le zoom suit la taille de la fenetre
// ---------------------------------------------------------------------------

fn wheel(v: &mut Ed, dy: f32, m: Mods) {
    let (x, y) = (v.lay.sx + v.lay.sw * 0.4, v.lay.gy + v.lay.gh * 0.4);
    v.event(&Ev::Wheel {
        x,
        y,
        dx: 0.0,
        dy,
        mods: m,
    });
}

fn ctrl() -> Mods {
    Mods { ctrl: true, ..m0() }
}

impl Bench {
    fn size(&mut self, v: &mut Ed, w: i32, h: i32) {
        self.s = Surface::new(w, h);
        self.draw(v);
    }
}

/// Ce que la vue montre : le premier rang et le dernier, la premiere noire et
/// la derniere, en nombres reels.
fn shown(v: &Ed) -> [f64; 4] {
    let l = v.lay;
    let (rh, vs) = (l.rh as f64, v.vscroll as f64);
    [
        vs / rh,
        (vs + l.gh as f64) / rh,
        v.scroll,
        v.scroll + v.view_qn(),
    ]
}

fn camera(v: &Ed) -> (f32, f32, f32, f64) {
    (v.row_h, v.vscroll, v.zoom, v.scroll)
}

fn near(a: [f64; 4], b: [f64; 4]) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() < 2e-3)
}

/// Une vue reglee a la main dans un docker du bas : zoomee, defilee.
fn reglee(b: &mut Bench, w: i32, h: i32) -> Ed {
    let mut v = riff();
    b.size(&mut v, w, h);
    wheel(&mut v, 3.0, ctrl());
    wheel(
        &mut v,
        1.0,
        Mods {
            shift: true,
            ..m0()
        },
    );
    wheel(&mut v, -1.0, m0());
    b.draw(&mut v);
    v
}

/// Le docker s'agrandit : les memes notes, plus grandes. Une rafale de
/// tailles ne derive pas, et le retour est exact.
#[test]
fn la_taille_change_les_memes_notes_restent() {
    let mut b = Bench::new(1900, 420);
    let mut v = reglee(&mut b, 1900, 420);
    aller_retour(&mut b, &mut v);
    // Dans la timeline de l'item (la vue bornee a lui) aussi.
    v.isolate = true;
    v.zoom = 1.0;
    b.draw(&mut v);
    aller_retour(&mut b, &mut v);
}

fn aller_retour(b: &mut Bench, v: &mut Ed) {
    let (cam, see) = (camera(v), shown(v));
    let rh = v.lay.rh;
    b.size(v, 1900, 700);
    assert!(near(shown(v), see), "{:?} / {see:?}", shown(v));
    assert!(v.lay.rh > rh * 1.8, "{} -> {}", rh, v.lay.rh);
    // Tirer le bord : des centaines de tailles, puis celle du depart.
    let mut k = 7u32;
    for _ in 0..400 {
        k = k.wrapping_mul(1_103_515_245).wrapping_add(12345);
        let (w, h) = (900 + (k >> 8) % 1700, 380 + (k >> 20) % 420);
        b.size(v, w as i32, h as i32);
        assert!(near(shown(v), see), "{w}x{h} : {:?} / {see:?}", shown(v));
    }
    b.size(v, 1900, 420);
    assert_eq!(camera(v), cam, "l'aller-retour est exact");
    // Les rangs restent des pixels entiers.
    for i in 0..v.rows.len() {
        assert_eq!(v.row_y(i).fract(), 0.0);
    }
}

/// Une borne touchee n'est pas un choix : le milieu reste au milieu, et la
/// vue d'avant revient avec la place.
#[test]
fn une_borne_touchee_s_oublie_en_revenant() {
    let mut b = Bench::new(1900, 420);
    let mut v = reglee(&mut b, 1900, 420);
    let (cam, see) = (camera(&v), shown(&v));
    let mid = |v: &Ed| {
        let s = shown(v);
        (s[0] + s[1]) * 0.5
    };
    let m = mid(&v);
    for h in [200, 60, 170, 2600, 1] {
        b.size(&mut v, 1900, h);
        assert!((ROW_MIN..=ROW_MAX).contains(&v.row_h), "{h} : {}", v.row_h);
        if h > 100 {
            assert!((mid(&v) - m).abs() < 0.01, "{h} : {} / {m}", mid(&v));
        }
    }
    b.size(&mut v, 1900, 420);
    assert_eq!(camera(&v), cam);
    // Trop basse, on defile dans le temps : la hauteur d'avant revient quand
    // meme, la ou l'on est alle.
    b.size(&mut v, 1900, 180);
    assert_eq!(v.row_h, ROW_MIN);
    wheel(&mut v, 1.0, Mods { alt: true, ..m0() });
    let left = v.scroll;
    b.draw(&mut v);
    b.size(&mut v, 1900, 420);
    assert_eq!((v.row_h, v.vscroll), (cam.0, cam.1));
    assert!(v.scroll == left && left > see[2]);
    // ... ou dans les hauteurs : autant de rangs qu'avant, ailleurs.
    b.size(&mut v, 1900, 180);
    let vs = v.vscroll;
    wheel(&mut v, 1.0, m0());
    assert!(v.vscroll < vs);
    b.draw(&mut v);
    b.size(&mut v, 1900, 420);
    assert_eq!(v.row_h, cam.0);
    assert!(((cam.1 - v.vscroll) / v.lay.rh - 3.6).abs() < 0.1);
}

/// La molette, un cadrage et la page qui tourne changent ce qu'on montre :
/// c'est ce qui se garde ensuite.
#[test]
fn zoomer_a_la_main_change_ce_qui_se_garde() {
    let mut b = Bench::new(1900, 420);
    let mut v = reglee(&mut b, 1900, 420);
    b.size(&mut v, 1900, 600);
    let was = shown(&v);
    wheel(&mut v, -2.0, ctrl());
    wheel(
        &mut v,
        -2.0,
        Mods {
            shift: true,
            ..m0()
        },
    );
    let see = shown(&v);
    assert!(see[1] - see[0] > was[1] - was[0] && see[3] - see[2] > was[3] - was[2]);
    b.draw(&mut v);
    b.size(&mut v, 1300, 420);
    assert!(near(shown(&v), see), "{:?} / {see:?}", shown(&v));
    // Le cadrage : a la taille du moment, puis garde.
    v.fit();
    b.draw(&mut v);
    assert!(all_notes_on_screen(&v));
    let see = shown(&v);
    b.size(&mut v, 1900, 640);
    assert!(near(shown(&v), see) && all_notes_on_screen(&v));
    // La lecture qui suit : la page tourne, la meme largeur de temps ; la
    // taille ne la fait pas tourner.
    v.zoom *= 4.0;
    b.draw(&mut v);
    v.set_playhead(Some(28.0), true);
    let page = v.scroll;
    assert!(page > 16.0);
    b.draw(&mut v);
    b.size(&mut v, 1000, 500);
    v.set_playhead(Some(28.1), true);
    assert_eq!(v.scroll, page);
}

/// Aucun recadrage pendant un geste : la note glissee reste sous la souris,
/// la vue prend sa taille au lacher.
#[test]
fn la_taille_attend_la_fin_d_un_geste() {
    let mut b = Bench::new(1900, 420);
    let mut v = riff();
    b.draw(&mut v);
    let (rh, see) = (v.lay.rh, shown(&v));
    let (_, x, y) = note_xy(&v, 64, 25.0);
    down(&mut v, x, y, Button::Left, m0());
    mv(&mut v, x, y - rh * 2.0, m0());
    b.size(&mut v, 1900, 600);
    assert_eq!(v.lay.rh, rh);
    up(&mut v, x, y - rh * 2.0, Button::Left, m0());
    b.draw(&mut v);
    assert!(near(shown(&v), see) && v.lay.rh > rh * 1.5);
}

/// Le panneau de velocite, un autre ecran, le mode Notes d'un kit : les
/// memes rangs et le meme temps.
#[test]
fn le_panneau_l_ecran_et_le_kit_gardent_la_vue() {
    let mut b = Bench::new(1900, 420);
    let mut v = reglee(&mut b, 1900, 420);
    let (cam, see) = (camera(&v), shown(&v));
    v.vel_lane = false;
    b.draw(&mut v);
    assert!(near(shown(&v), see) && v.row_h > cam.0);
    v.vel_lane = true;
    b.draw(&mut v);
    assert_eq!(camera(&v), cam);
    // Un ecran a 150 % : la fenetre grandit d'autant.
    b.th.scale = 1.5;
    b.size(&mut v, 2850, 630);
    assert!(near(shown(&v), see), "{:?} / {see:?}", shown(&v));
    b.th.scale = 1.0;
    b.size(&mut v, 1900, 420);
    assert_eq!(camera(&v), cam);
    // Un kit : son clavier plus large mange de la largeur, pas du temps ; ses
    // seuls rangs grandissent ensemble.
    v.row_names = vec![(36, "Kick".into()), (38, "Snare".into())];
    v.rows_mode = Rows::Notes;
    v.fit();
    b.draw(&mut v);
    let see = shown(&v);
    let n = v.rows.len();
    b.size(&mut v, 1900, 700);
    assert!(near(shown(&v), see) && v.rows.len() == n);
}

/// Un clip ouvert avant que la fenetre ait une taille : il tient dans sa
/// largeur des la premiere image (il en remplissait la moitie).
#[test]
fn un_clip_ouvert_avant_la_fenetre_la_remplit() {
    for w in [700, 1900, 2560] {
        let mut b = Bench::new(w, 400);
        let mut v = riff();
        b.draw(&mut v);
        let (a, z) = (v.x_of(16.0) - v.lay.sx, v.x_of(32.0) - v.lay.sx);
        assert!(a > 0.0 && z < v.lay.sw && z - a > v.lay.sw * 0.9, "{w}");
    }
}

/// Un clip audio : l'onde remplit la hauteur, le temps montre reste.
#[test]
fn un_clip_audio_garde_son_temps() {
    let mut b = Bench::new(1900, 260);
    let mut v = Ed::new();
    v.open_audio(
        Audio {
            name: "Loop".into(),
            item: "{A}".into(),
            qn0: 0.0,
            qn1: 8.0,
            rate: 1.0,
            ..Audio::default()
        },
        true,
    );
    b.draw(&mut v);
    wheel(
        &mut v,
        3.0,
        Mods {
            shift: true,
            ..m0()
        },
    );
    b.draw(&mut v);
    let (cam, see) = ((v.zoom, v.scroll), (v.scroll, v.view_qn()));
    for (w, h) in [(1100, 260), (2560, 400), (1900, 700), (640, 200)] {
        b.size(&mut v, w, h);
        assert!((v.scroll - see.0).abs() < 1e-9 && (v.view_qn() - see.1).abs() < 1e-3);
    }
    b.size(&mut v, 1900, 260);
    assert_eq!((v.zoom, v.scroll), cam);
}

/// Les planches : la meme vue dans un docker du bas, a ses vraies tailles.
#[test]
fn planches_des_tailles() {
    let mut b = Bench::new(1900, 260);
    let mut v = riff();
    b.draw(&mut v);
    for (w, h) in [(1900, 260), (1900, 420), (1900, 700), (2560, 400)] {
        b.s = Surface::new(w, h);
        b.shot(&mut v, &format!("taille_{w}x{h}"));
    }
}
