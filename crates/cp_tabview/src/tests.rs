//! L'arrangeur pilote hors de REAPER : deux pistes de guitare, de vrais
//! riffs doigtes par le moteur, les vraies polices (GDI), des gestes, et des
//! planches PNG dans `%TEMP%` (cp_tabview_*.png).

use cp_gfx::text::TextCache;
use cp_gfx::{Canvas, Scratch, Surface, png};
use cp_sys::font::GdiGlyphs;
use cp_tab::score::TabNote;
use cp_ui::{Button, Ev, IconCache, Mods, Theme, vk};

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

    fn draw(&mut self, v: &mut Arr) {
        let (w, h) = (self.s.w as f32, self.s.h as f32);
        let mut cv = Canvas::new(&mut self.s, &mut self.k);
        v.draw(&mut cv, &mut self.t, &mut self.icons, &self.th, w, h);
    }

    fn shot(&mut self, v: &mut Arr, name: &str) {
        self.draw(v);
        let p = std::env::temp_dir().join(format!("cp_tabview_{name}.png"));
        std::fs::write(&p, png::encode(&self.s)).unwrap();
    }
}

const OPEN: [i32; 6] = [64, 59, 55, 50, 45, 40];

/// Un item : (mesure, double croche, duree, [(corde 1..6, case)], marque) ;
/// marque « L » legato, « G » fantome.
type Raw = (usize, f64, f64, &'static [(usize, i32)], &'static str);

fn item(guid: &str, name: &str, bar0: usize, bars: usize, raw: &[Raw]) -> Item {
    let o = bar0 as f64 * 4.0;
    let mut notes = Vec::new();
    let mut cands = Vec::new();
    for &(m, t, d, ch, mark) in raw {
        for &(s, f) in ch {
            let n = TabNote {
                qn0: o + m as f64 * 4.0 + t / 4.0 + 0.01,
                qn1: o + m as f64 * 4.0 + (t + d) / 4.0,
                pitch: OPEN[s - 1] + f,
                legato: mark == "L",
                vel: 90,
                ..Default::default()
            };
            if mark == "G" {
                cands.push(n);
            } else {
                notes.push(n);
            }
        }
    }
    let detect = Detect::default();
    let tuning = detect.tuning();
    let (doc, dropped) = cp_tab::doc::finger(&notes, 4, 112.0, &tuning);
    let ghosts = cp_tab::doc::ghosts(&cands, &doc, 4, &tuning);
    let qn1 = o + bars as f64 * 4.0;
    let frames = 600usize;
    let frame_qn: Vec<f64> = (0..frames)
        .map(|f| o + f as f64 * (qn1 - o) / frames as f64)
        .collect();
    let mut env = vec![0.02f32; frames];
    for n in &doc {
        let f0 = ((n.qn0 - o) / (qn1 - o) * frames as f64) as usize;
        for k in 0..40 {
            if f0 + k < frames {
                env[f0 + k] = env[f0 + k].max(0.85 * (-(k as f32) / 12.0).exp());
            }
        }
    }
    let mut it = Item {
        guid: guid.into(),
        take: format!("{guid}-take"),
        name: name.into(),
        qn0: o,
        qn1,
        origin_qn: o,
        sig: (4, 4),
        bpm: 112.0,
        takes: vec![
            TakeInfo {
                name: "take 1".into(),
                done: true,
            },
            TakeInfo {
                name: "take 2".into(),
                done: true,
            },
        ],
        active: 1,
        state: Some(State::Ready),
        midi: true,
        frame_qn,
        env,
        onset: vec![0.0; frames],
        detect,
        dropped,
        ..Item::default()
    };
    it.ghosts = ghosts;
    it.set_doc(doc);
    it
}

fn arranger() -> Arr {
    const EM: &[(usize, i32)] = &[(6, 0), (5, 2), (4, 2), (3, 0), (2, 0), (1, 0)];
    const C: &[(usize, i32)] = &[(5, 3), (4, 2), (3, 0), (2, 1), (1, 0)];
    const G: &[(usize, i32)] = &[(6, 3), (5, 2), (4, 0), (3, 0), (2, 0), (1, 3)];
    const D: &[(usize, i32)] = &[(4, 0), (3, 2), (2, 3), (1, 2)];
    let mut rhythm_a: Vec<Raw> = Vec::new();
    for (m, ch) in [(0usize, EM), (1, C)] {
        for (t, d) in [
            (0.0, 4.0),
            (4.0, 2.0),
            (6.0, 2.0),
            (8.0, 4.0),
            (12.0, 2.0),
            (14.0, 2.0),
        ] {
            rhythm_a.push((m, t, d, ch, ""));
        }
    }
    let mut rhythm_b: Vec<Raw> = Vec::new();
    for (m, ch) in [(0usize, G), (1, D)] {
        for (t, d) in [(0.0, 4.0), (4.0, 2.0), (6.0, 2.0), (8.0, 4.0), (12.0, 2.0)] {
            rhythm_b.push((m, t, d, ch, ""));
        }
    }
    rhythm_b.push((1, 15.0, 1.0, &[(3, 4)], "G"));
    let lead: [Raw; 16] = [
        (0, 0.0, 2.0, &[(3, 0)], ""),
        (0, 2.0, 2.0, &[(3, 2)], ""),
        (0, 4.0, 1.0, &[(2, 0)], ""),
        (0, 5.0, 1.0, &[(2, 1)], "L"),
        (0, 6.0, 1.0, &[(2, 3)], "L"),
        (0, 7.0, 1.0, &[(1, 0)], ""),
        (0, 8.0, 2.0, &[(1, 3)], ""),
        (0, 10.0, 2.0, &[(1, 2)], ""),
        (0, 12.0, 2.0, &[(1, 0)], ""),
        (0, 14.0, 1.0, &[(2, 3)], ""),
        (0, 15.0, 1.0, &[(2, 1)], ""),
        (1, 0.0, 4.0, &[(2, 0)], ""),
        (1, 4.0, 1.0, &[(3, 2)], "G"),
        (1, 5.0, 1.0, &[(3, 0)], ""),
        (1, 6.0, 2.0, &[(4, 2)], ""),
        (1, 8.0, 4.0, &[(3, 0)], ""),
    ];
    let mut v = Arr::new();
    v.bpm = 112.0;
    v.tracks = vec![
        Track {
            head: Head {
                guid: "T1".into(),
                tab_guid: Some("T1tab".into()),
                num: 1,
                name: "Rhythm".into(),
                vol_db: -3.2,
                tab_vol_db: -9.0,
                synth: Some(Synth {
                    sound: Sound::Guitar,
                    tone: 0.55,
                    sustain: 1.2,
                    mono: true,
                }),
                lanes: Lanes([true, true, true, true]),
                ..Head::default()
            },
            items: vec![
                item("A", "Rhythm", 8, 2, &rhythm_a),
                item("B", "Rhythm 2", 10, 2, &rhythm_b),
            ],
        },
        Track {
            head: Head {
                guid: "T2".into(),
                tab_guid: Some("T2tab".into()),
                num: 3,
                name: "Lead".into(),
                armed: true,
                input: "In 2".into(),
                monitor: 1,
                vol_db: -1.5,
                tab_vol_db: -12.0,
                meter: 0.62,
                synth: Some(Synth {
                    sound: Sound::Piano,
                    tone: 0.4,
                    sustain: 2.0,
                    mono: true,
                }),
                lanes: Lanes([true, false, false, true]),
                ..Head::default()
            },
            items: vec![item("C", "Lead", 8, 2, &lead)],
        },
    ];
    v.scroll = 31.6;
    v.playhead = Some(46.5);
    v.rec = vec![Rec {
        track: 1,
        qn0: 40.0,
        env: (0..60)
            .map(|k| (40.0 + k as f64 * 0.1, 0.3 + 0.5 * ((k % 7) as f32 / 7.0)))
            .collect(),
    }];
    v.sel = Some(Sel {
        t: 0,
        i: Some(0),
        n: None,
    });
    v
}

fn click(v: &mut Arr, x: f32, y: f32) -> Option<Act> {
    let a = v.event(&Ev::Down {
        x,
        y,
        b: Button::Left,
        dbl: false,
        mods: Mods::default(),
    });
    let b = v.event(&Ev::Up {
        x,
        y,
        b: Button::Left,
        mods: Mods::default(),
    });
    a.or(b)
}

fn dbl(v: &mut Arr, x: f32, y: f32) -> Option<Act> {
    let a = v.event(&Ev::Down {
        x,
        y,
        b: Button::Left,
        dbl: true,
        mods: Mods::default(),
    });
    v.event(&Ev::Up {
        x,
        y,
        b: Button::Left,
        mods: Mods::default(),
    });
    a
}

fn key(v: &mut Arr, k: u32) -> Option<Act> {
    v.event(&Ev::Key {
        vk: k,
        mods: Mods::default(),
        text: None,
    })
}

fn center(r: (f32, f32, f32, f32)) -> (f32, f32) {
    (r.0 + r.2 * 0.5, r.1 + r.3 * 0.5)
}

fn find(v: &Arr, f: impl Fn(&Hit) -> bool) -> Option<(f32, f32)> {
    v.boxes
        .iter()
        .rev()
        .find(|b| f(&b.4))
        .map(|b| center((b.0, b.1, b.2, b.3)))
}

#[test]
fn l_arrangeur_se_dessine() {
    let mut b = Bench::new(1600, 760);
    let mut v = arranger();
    b.shot(&mut v, "1_pistes");
    // Les deux pistes ont leurs cibles : en-tetes, couches, notes.
    assert!(v.rect_of(Hit::Arm(1)).is_some());
    assert!(v.rect_of(Hit::HScroll).is_some());
    assert!(v.rect_of(Hit::Help).is_some());
    assert!(find(&v, |h| matches!(h, Hit::Note { t: 0, i: 0, .. })).is_some());
    assert!(find(&v, |h| matches!(h, Hit::Note { t: 1, i: 0, .. })).is_some());
    // Les mesures d'un item sont pleines.
    let e = v.tracks[0].items[0].engraved().clone();
    for m in 0..e.measures {
        let sum: i64 = e
            .signs
            .iter()
            .filter(|s| s.measure == m)
            .map(|s| s.dur)
            .sum();
        assert_eq!(sum, e.mlen);
    }
    // Sans piste : l'invitation a en creer une.
    let mut empty = Arr::new();
    b.shot(&mut empty, "2_vide");
    assert!(empty.rect_of(Hit::AddTrack).is_some());
}

#[test]
fn corriger_une_note_dans_un_item() {
    let mut b = Bench::new(1600, 760);
    let mut v = arranger();
    b.draw(&mut v);
    // Une note de la tab du second item de la premiere piste.
    let (x, y) = find(&v, |h| matches!(h, Hit::Note { t: 0, i: 1, .. })).expect("une note");
    assert_eq!(click(&mut v, x, y), None);
    let s = v.sel.expect("choisie");
    assert_eq!((s.t, s.i), (0, Some(1)));
    let n = s.n.expect("une note");
    // 1 puis 2 vite : la case 12, ecrite dans l'item MIDI de cet item.
    assert_eq!(key(&mut v, 0x31), Some(Act::Edited { t: 0, i: 1 }));
    assert_eq!(key(&mut v, 0x32), Some(Act::Edited { t: 0, i: 1 }));
    let it = &v.tracks[0].items[1];
    let note = &it.doc[v.sel.unwrap().n.unwrap_or(n)];
    assert_eq!(note.fret, 12);
    assert!(note.locked);
    // Effacer la note, puis (rien de choisi dans l'item) l'item entier.
    let k = note.key();
    assert_eq!(key(&mut v, vk::DELETE), Some(Act::Edited { t: 0, i: 1 }));
    assert!(v.tracks[0].items[1].suppressed.contains(&k));
    v.select(Some(Sel {
        t: 0,
        i: Some(1),
        n: None,
    }));
    assert_eq!(
        key(&mut v, vk::DELETE),
        Some(Act::DeleteItem { t: 0, i: 1 })
    );
    b.shot(&mut v, "3_corrige");
}

#[test]
fn fantomes_midi_et_couches() {
    let mut b = Bench::new(1600, 760);
    let mut v = arranger();
    b.draw(&mut v);
    // Un fantome garde d'un clic.
    let g0 = v.tracks[0].items[1].ghosts.len();
    let (gx, gy) = find(&v, |h| matches!(h, Hit::Ghost { t: 0, i: 1, .. })).expect("un fantome");
    assert_eq!(click(&mut v, gx, gy), Some(Act::Edited { t: 0, i: 1 }));
    assert_eq!(v.tracks[0].items[1].ghosts.len(), g0 - 1);
    b.draw(&mut v);
    // Double-clic sur le MIDI : l'editeur MIDI.
    let (mx, my) = find(&v, |h| {
        *h == Hit::Item {
            t: 0,
            i: 0,
            lane: Lane::Midi,
        }
    })
    .expect("le MIDI");
    assert_eq!(dbl(&mut v, mx, my), Some(Act::OpenMidi { t: 0, i: 0 }));
    // Cacher la couche MIDI (le menu de la piste) : la piste raccourcit.
    let h0 = draw::track_h(&v.tracks[0], 1.0, v.vzoom);
    assert_eq!(v.toggle_lane(0, Lane::Midi), Some(Act::Lanes { t: 0 }));
    assert!(draw::track_h(&v.tracks[0], 1.0, v.vzoom) < h0);
    assert_eq!(v.tracks[0].head.lanes.to_text(), "1011");
    b.shot(&mut v, "4_sans_midi");
}

/// Les gestes de REAPER chez Cedric, et la barre horizontale.
#[test]
fn naviguer_comme_dans_reaper() {
    let mut b = Bench::new(1600, 760);
    let mut v = arranger();
    v.scroll = 8.0;
    b.draw(&mut v);
    let l = v.lay;
    let (mx, my) = (l.sx + l.sw * 0.5, l.top + l.ruler_h + 60.0);
    let wheel = |v: &mut Arr, dx: f32, dy: f32, m: Mods| {
        v.event(&Ev::Wheel {
            x: mx,
            y: my,
            dx,
            dy,
            mods: m,
        })
    };
    let shift = Mods {
        shift: true,
        ..Mods::default()
    };
    let alt = Mods {
        alt: true,
        ..Mods::default()
    };
    let ctrl = Mods {
        ctrl: true,
        ..Mods::default()
    };
    // Maj + molette : zoom, la noire sous la souris ne bouge pas.
    let q = v.qn_of(mx);
    let z0 = v.zoom;
    wheel(&mut v, 0.0, 1.0, shift);
    assert!(v.zoom > z0);
    assert!((v.qn_of(mx) - q).abs() < 1e-3);
    // Alt + molette : dans le temps, vers le haut la vue avance (comme
    // REAPER chez Cedric) ; la molette seule : verticalement.
    let s0 = v.scroll;
    wheel(&mut v, 0.0, 1.0, alt);
    assert!(v.scroll > s0);
    let s1 = v.scroll;
    wheel(&mut v, 0.0, -1.0, Mods::default());
    assert_eq!(v.scroll, s1);
    // Ctrl + molette : la hauteur des couches audio et MIDI.
    let h0 = draw::track_h(&v.tracks[0], 1.0, v.vzoom);
    wheel(&mut v, 0.0, 2.0, ctrl);
    assert!(draw::track_h(&v.tracks[0], 1.0, v.vzoom) > h0);
    b.draw(&mut v);
    // Le bouton du milieu sur la regle : la vue suit la main.
    let ry = v.lay.top + v.lay.ruler_h * 0.5;
    let q = v.qn_of(mx);
    v.event(&Ev::Down {
        x: mx,
        y: ry,
        b: Button::Middle,
        dbl: false,
        mods: Mods::default(),
    });
    v.event(&Ev::Move {
        x: mx - 120.0,
        y: ry + 2.0,
        mods: Mods::default(),
    });
    assert!(
        (v.qn_of(mx - 120.0) - q).abs() < 1e-3,
        "la noire saisie suit"
    );
    // ... et vers le haut, elle zoome autour d'elle.
    let z1 = v.zoom;
    v.event(&Ev::Move {
        x: mx - 120.0,
        y: ry - 60.0,
        mods: Mods::default(),
    });
    assert!(v.zoom > z1);
    assert!((v.qn_of(mx - 120.0) - q).abs() < 1e-3);
    v.event(&Ev::Up {
        x: mx - 120.0,
        y: ry - 60.0,
        b: Button::Middle,
        mods: Mods::default(),
    });
    // La barre horizontale : un clic au bout ramene la fin.
    b.draw(&mut v);
    let r = v.rect_of(Hit::HScroll).unwrap();
    let s2 = v.scroll;
    click(&mut v, r.0 + r.2 - 2.0, r.1 + r.3 * 0.5);
    assert!(v.scroll > s2);
    // Les infobulles : les mots sont la, pas a l'ecran.
    assert!(v.label(Hit::Help).unwrap().contains("Middle drag"));
    assert!(v.label(Hit::Slider(0)).unwrap().contains("Lower"));
    b.shot(&mut v, "5_navigation");
}

#[test]
fn en_tete_et_ecoute() {
    let mut b = Bench::new(1600, 760);
    let mut v = arranger();
    b.draw(&mut v);
    let (x, y) = center(v.rect_of(Hit::Arm(0)).unwrap());
    assert_eq!(click(&mut v, x, y), Some(Act::Arm { t: 0 }));
    // Le fader de la tab : un clic ne change rien (relatif), un glisser
    // vers la droite le monte.
    let r = v.rect_of(Hit::Fader { t: 0, tab: true }).unwrap();
    let (fx, fy) = (r.0 + r.2 * 0.5, r.1 + r.3 * 0.5);
    assert_eq!(click(&mut v, fx, fy), None);
    v.event(&Ev::Down {
        x: fx,
        y: fy,
        b: Button::Left,
        dbl: false,
        mods: Mods::default(),
    });
    let a = v.event(&Ev::Move {
        x: fx + r.2 * 0.4,
        y: fy,
        mods: Mods::default(),
    });
    v.event(&Ev::Up {
        x: fx + r.2 * 0.4,
        y: fy,
        b: Button::Left,
        mods: Mods::default(),
    });
    match a {
        Some(Act::Volume {
            t: 0,
            tab: true,
            db,
        }) => assert!(db > 0.0, "{db}"),
        other => panic!("{other:?}"),
    }
    // Le son de la tab.
    let (x, y) = center(
        v.rect_of(Hit::SoundPick {
            t: 0,
            s: Sound::Bass,
        })
        .unwrap(),
    );
    assert_eq!(
        click(&mut v, x, y),
        Some(Act::Sound {
            t: 0,
            s: Sound::Bass
        })
    );
    assert_eq!(v.tracks[0].head.synth.unwrap().sound, Sound::Bass);
    // L'ecoute : la tab seule.
    let (x, y) = center(v.rect_of(Hit::Listen(Listen::Tab)).unwrap());
    assert_eq!(click(&mut v, x, y), Some(Act::Listen));
    assert_eq!(v.listen, Listen::Tab);
    // R arme la piste choisie ; Espace joue.
    assert_eq!(key(&mut v, 0x52), Some(Act::Arm { t: 0 }));
    assert_eq!(key(&mut v, vk::SPACE), Some(Act::Play));
}

#[test]
fn reglages_d_un_item_et_selection_retrouvee() {
    let mut b = Bench::new(1600, 760);
    let mut v = arranger();
    b.draw(&mut v);
    // Le curseur de sensibilite de l'item choisi.
    let r = v.rect_of(Hit::Slider(0)).unwrap();
    let a = click(&mut v, r.0 + r.2 * 0.2, r.1 + r.3 * 0.5);
    assert_eq!(
        a,
        Some(Act::Detect {
            t: 0,
            i: 0,
            range: None
        })
    );
    assert!(v.tracks[0].items[0].detect.onset < 0.5);
    // Une prise de l'inspecteur.
    let (x, y) = center(v.rect_of(Hit::Take(0)).unwrap());
    assert_eq!(click(&mut v, x, y), Some(Act::SetTake { t: 0, i: 0, k: 0 }));
    // Le module rafraichit les pistes (un item s'est insere avant) : la
    // selection suit son item.
    v.select(Some(Sel {
        t: 0,
        i: Some(1),
        n: Some(2),
    }));
    let k = v.tracks[0].items[1].doc[2].key();
    let mut extra = v.tracks[0].items[0].clone();
    extra.guid = "Z".into();
    v.tracks[0].items.insert(0, extra);
    v.reselect();
    let s = v.sel.unwrap();
    assert_eq!(s.i, Some(2));
    assert_eq!(v.tracks[0].items[2].doc[s.n.unwrap()].key(), k);
}

#[test]
fn les_reglages_se_relisent() {
    let d = Detect {
        onset: 0.38,
        frame: 0.27,
        min_ms: 58.0,
        grid: 8,
        legato: false,
        ghosts: true,
        tuning: 1,
    };
    assert_eq!(Detect::from_text(&d.to_text()), d);
    assert_eq!(Detect::from_text("rien de lisible"), Detect::default());
    assert_eq!(Lanes::from_text("0000").to_text(), "0001");
    assert_eq!(Lanes::from_text("bad"), Lanes::default());
    assert_eq!(Listen::from_key(Listen::Original.key()), Listen::Original);
}

/// Glisser une prise audio : dans le temps (calee a la double croche), puis
/// vers l'autre guitare ; un simple clic place seulement le curseur.
#[test]
fn glisser_une_prise() {
    let mut b = Bench::new(1600, 760);
    let mut v = arranger();
    b.draw(&mut v);
    let audio = |h: &Hit| {
        *h == Hit::Item {
            t: 0,
            i: 0,
            lane: Lane::Audio,
        }
    };
    let (x, y) = find(&v, audio).expect("la prise audio");
    // Un clic : le curseur, et l'item de la couche cliquee (ici l'audio) dans
    // REAPER et l'editeur ; sur la couche MIDI, son MIDI.
    assert!(matches!(
        click(&mut v, x, y),
        Some(Act::ClickItem {
            t: 0,
            i: 0,
            lane: Lane::Audio,
            ..
        })
    ));
    let midi = |h: &Hit| {
        *h == Hit::Item {
            t: 0,
            i: 0,
            lane: Lane::Midi,
        }
    };
    let (mx, my) = find(&v, midi).expect("la prise MIDI");
    assert!(matches!(
        click(&mut v, mx, my),
        Some(Act::ClickItem {
            t: 0,
            i: 0,
            lane: Lane::Midi,
            ..
        })
    ));
    // La couche cliquee a le focus : son item est montre choisi.
    assert_eq!(v.focus_lane, Lane::Midi);
    b.shot(&mut v, "10_focus_midi");
    click(&mut v, x, y);
    assert_eq!(v.focus_lane, Lane::Audio);
    let q0 = v.tracks[0].items[0].qn0;
    let px = v.lay.ppq;
    let m = Mods::default();
    v.event(&Ev::Down {
        x,
        y,
        b: Button::Left,
        dbl: false,
        mods: m,
    });
    v.event(&Ev::Move {
        x: x + px * 1.1,
        y,
        mods: m,
    });
    b.draw(&mut v);
    // Vers la guitare du dessous.
    let r1 = v.rect_of(Hit::Arm(1)).unwrap();
    v.event(&Ev::Move {
        x: x + px * 1.1,
        y: r1.1 + 2.0,
        mods: m,
    });
    b.shot(&mut v, "6_glisser");
    let a = v.event(&Ev::Up {
        x: x + px * 1.1,
        y: r1.1 + 2.0,
        b: Button::Left,
        mods: m,
    });
    match a {
        Some(Act::MoveItem {
            t: 0,
            i: 0,
            qn0,
            to: 1,
        }) => {
            assert!((qn0 - (q0 + 1.0)).abs() < 1e-9, "{qn0} (depart {q0})");
        }
        other => panic!("{other:?}"),
    }
}

/// Comme dans l'arrangement : la prise glissee se dessine entiere (son onde)
/// a sa nouvelle place, se cale par le magnetisme de REAPER, Ctrl la copie ;
/// une prise pas encore transcrite montre sa baguette, qui la transcrit.
#[test]
fn glisser_comme_l_arrangement_et_transcrire_sur_demande() {
    let mut b = Bench::new(1600, 760);
    let mut v = arranger();
    // Le magnetisme de REAPER : ici, la mesure entiere.
    v.snapper = Some(Box::new(|q: f64| (q / 4.0).round() * 4.0));
    // La forme d'onde de REAPER sur la premiere prise.
    {
        let it = &mut v.tracks[0].items[0];
        it.peaks = (0..800)
            .map(|k| {
                let a = ((k as f32 * 0.07).sin() * 0.6).abs() * (1.0 - (k % 100) as f32 / 140.0);
                (-a, a)
            })
            .collect();
    }
    // La seconde prise de la seconde guitare n'est pas transcrite.
    {
        let it = &mut v.tracks[1].items[0];
        it.state = Some(State::Idle);
        it.doc.clear();
        it.ghosts.clear();
    }
    b.draw(&mut v);
    let wand = |h: &Hit| matches!(h, Hit::Transcribe { t: 1, i: 0 });
    let (wx, wy) = find(&v, wand).expect("la baguette de la prise pas transcrite");
    assert_eq!(click(&mut v, wx, wy), Some(Act::Transcribe { t: 1, i: 0 }));
    assert!(v.rect_of(Hit::Auto).is_some());
    // Glisser par la couche audio, d'une noire et demie : la mesure la plus
    // proche (le magnetisme), Ctrl : une copie.
    let audio = |h: &Hit| {
        *h == Hit::Item {
            t: 0,
            i: 0,
            lane: Lane::Audio,
        }
    };
    let (x, y) = find(&v, audio).expect("la prise audio");
    let q0 = v.tracks[0].items[0].qn0;
    let px = v.lay.ppq;
    let ctrl = Mods {
        ctrl: true,
        ..Mods::default()
    };
    v.event(&Ev::Down {
        x,
        y,
        b: Button::Left,
        dbl: false,
        mods: ctrl,
    });
    v.event(&Ev::Move {
        x: x + px * 3.0,
        y,
        mods: ctrl,
    });
    b.shot(&mut v, "7_glisser_onde");
    let a = v.event(&Ev::Up {
        x: x + px * 3.0,
        y,
        b: Button::Left,
        mods: ctrl,
    });
    match a {
        Some(Act::CopyItem {
            t: 0,
            i: 0,
            qn0,
            to: 0,
        }) => assert!(
            (qn0 - ((q0 + 3.0) / 4.0).round() * 4.0).abs() < 1e-9,
            "{qn0}"
        ),
        other => panic!("{other:?}"),
    }
}

/// Une longue prise : `qn` noires, `n` notes doigtees (0 : pas transcrite),
/// `g` fantomes, la forme d'onde de REAPER a 16000 colonnes.
fn long_item(guid: &str, qn0: f64, qn: f64, n: usize, g: usize) -> Item {
    let mut notes = Vec::new();
    for k in 0..n {
        let q = qn0 + k as f64 * qn / n.max(1) as f64;
        notes.push(TabNote {
            qn0: q + 0.01,
            qn1: q + 0.5,
            pitch: 40 + ((k * 7) % 30) as i32,
            legato: false,
            vel: 90,
            ..Default::default()
        });
    }
    let mut cands = Vec::new();
    for k in 0..g {
        let q = qn0 + 0.25 + k as f64 * qn / g.max(1) as f64;
        cands.push(TabNote {
            qn0: q,
            qn1: q + 0.25,
            pitch: 45 + ((k * 5) % 20) as i32,
            legato: false,
            vel: 60,
            ..Default::default()
        });
    }
    let detect = Detect::default();
    let tuning = detect.tuning();
    let (doc, dropped) = cp_tab::doc::finger(&notes, 4, 120.0, &tuning);
    let ghosts = cp_tab::doc::ghosts(&cands, &doc, 4, &tuning);
    let peaks: Vec<(f32, f32)> = (0..16000)
        .map(|k| {
            let a = 0.2 + 0.7 * ((k as f32 * 0.013).sin().abs());
            (-a, a * 0.9)
        })
        .collect();
    let mut it = Item {
        guid: guid.into(),
        take: format!("{guid}-take"),
        name: "Long".into(),
        qn0,
        qn1: qn0 + qn,
        origin_qn: qn0,
        sig: (4, 4),
        bpm: 120.0,
        takes: vec![TakeInfo {
            name: "take 1".into(),
            done: n > 0,
        }],
        state: Some(if n > 0 { State::Ready } else { State::Idle }),
        midi: n > 0,
        peaks,
        detect,
        dropped,
        ..Item::default()
    };
    it.ghosts = ghosts;
    if n > 0 {
        it.set_doc(doc);
    }
    it
}

/// Le cout d'une image, comme chez Cedric (2123 x 1310, une longue prise pas
/// transcrite avec ses fantomes, une prise transcrite). `cargo test -p
/// cp_tabview --release -- --ignored --nocapture banc`
#[test]
#[ignore]
fn banc_image_longue_prise() {
    let mut b = Bench::new(2123, 1310);
    let mut v = arranger();
    v.tracks[0].items = vec![long_item("L", 0.0, 283.0, 0, 69)];
    v.tracks[1].items = vec![long_item("M", 0.0, 283.0, 178, 69)];
    v.tracks[1].head.lanes = Lanes([true, true, true, true]);
    v.rec.clear();
    for (name, zoom) in [("loin", 6.0f32), ("moyen", 30.0), ("pres", 120.0)] {
        v.zoom = zoom;
        v.scroll = 40.0;
        b.draw(&mut v);
        let t = std::time::Instant::now();
        let n = 10;
        for k in 0..n {
            v.playhead = Some(41.0 + k as f64 * 0.1);
            v.mark();
            b.draw(&mut v);
        }
        let ms = t.elapsed().as_secs_f64() * 1000.0 / n as f64;
        println!("banc {name} (zoom {zoom}) : {ms:.2} ms par image");
    }
    b.shot(&mut v, "8_banc");
}

#[test]
#[ignore]
fn banc_par_couche() {
    let mut b = Bench::new(2123, 1310);
    let mut v = arranger();
    v.tracks[0].items = vec![long_item("L", 0.0, 283.0, 0, 69)];
    v.tracks[1].items = vec![long_item("M", 0.0, 283.0, 178, 69)];
    v.rec.clear();
    v.zoom = std::env::var("BANC_ZOOM")
        .ok()
        .and_then(|z| z.parse().ok())
        .unwrap_or(30.0);
    v.scroll = 40.0;
    for (name, l) in [
        ("rien", [false, false, false, false]),
        ("audio", [true, false, false, false]),
        ("midi", [false, true, false, false]),
        ("partition", [false, false, true, false]),
        ("tab", [false, false, false, true]),
    ] {
        for t in &mut v.tracks {
            t.head.lanes = Lanes(l);
        }
        b.draw(&mut v);
        let t = std::time::Instant::now();
        for _ in 0..10 {
            v.mark();
            b.draw(&mut v);
        }
        let ms = t.elapsed().as_secs_f64() * 100.0;
        println!("banc {name} : {ms:.2} ms");
    }
}

#[test]
#[ignore]
fn banc_par_prise() {
    let mut b = Bench::new(2123, 1310);
    for (name, n) in [("pas transcrite", 0usize), ("transcrite", 178)] {
        let mut v = arranger();
        v.tracks[0].items = vec![long_item("L", 0.0, 283.0, n, 69)];
        v.tracks[1].items.clear();
        v.rec.clear();
        v.zoom = 30.0;
        v.scroll = 40.0;
        for (ln, l) in [
            ("partition", [false, false, true, false]),
            ("tab", [false, false, false, true]),
        ] {
            v.tracks[0].head.lanes = Lanes(l);
            v.tracks[1].head.lanes = Lanes([false, false, false, false]);
            b.draw(&mut v);
            let t = std::time::Instant::now();
            for _ in 0..10 {
                v.mark();
                b.draw(&mut v);
            }
            let ms = t.elapsed().as_secs_f64() * 100.0;
            println!("banc {name} {ln} : {ms:.2} ms");
        }
    }
}

/// La lecture ne redessine pas la scene : la tete est un trait par-dessus,
/// une image n'envoie que les colonnes qu'elle quitte et prend ; un survol
/// ne redessine que sa cible.
#[test]
fn la_lecture_ne_redessine_pas_la_scene() {
    use cp_gfx::layers::Layers;
    let mut b = Bench::new(2123, 1310);
    let mut v = arranger();
    v.tracks[0].items = vec![long_item("L", 0.0, 283.0, 0, 69)];
    v.rec.clear();
    v.zoom = 30.0;
    v.scroll = 40.0;
    let mut l = Layers::default();
    l.resize(2123, 1310);
    b.draw(&mut v);
    l.scene.px.copy_from_slice(&b.s.px);
    let whole = v.take_damage(2123, 1310);
    assert_eq!(whole.len(), 1);
    l.compose(&whole, &v.strokes(&b.th));
    l.drawn();
    let t = std::time::Instant::now();
    let mut sent = 0i64;
    for k in 0..60 {
        v.set_playhead(Some(42.0 + k as f64 * 0.05), true);
        assert!(!v.needs_draw(), "la tete de lecture salit la scene");
        let rects = l.compose(&v.take_damage(2123, 1310), &v.strokes(&b.th));
        sent += rects.iter().map(|r| r.w as i64 * r.h as i64).sum::<i64>();
    }
    let ms = t.elapsed().as_secs_f64() * 1000.0 / 60.0;
    println!(
        "une image de lecture : {ms:.3} ms, {} pixels envoyes",
        sent / 60
    );
    // Deux colonnes d'un pixel au plus par image (la scene fait 2,8 Mpx).
    assert!(sent / 60 < 4 * 1310, "{}", sent / 60);
    // Un survol : seulement ses deux cibles.
    let (x, y) = find(&v, |h| matches!(h, Hit::Transcribe { .. })).expect("la baguette");
    v.event(&Ev::Move {
        x,
        y,
        mods: Mods::default(),
    });
    let d = v.take_damage(2123, 1310);
    assert!(!d.is_empty());
    let area: i64 = d.iter().map(|r| r.w as i64 * r.h as i64).sum();
    assert!(area < 2123 * 1310 / 20, "le survol redessine {area} pixels");
}

/// Une prise comme dans l'arrangement : son bord se rogne (cale par le
/// magnetisme, a la mesure ici), sa poignee de fondu se tire, les touches au
/// survol (Q, D, S, A, E, Z chez Cedric) visent la prise sous la souris, et le
/// curseur est celui de REAPER pour chaque geste.
#[test]
fn rogner_fondre_et_editer_au_survol() {
    use cp_ui::{HoverEdit as H, Pointer as P};
    let mut b = Bench::new(1600, 900);
    let mut v = arranger();
    v.rec.clear();
    v.snapper = Some(Box::new(|q: f64| (q / 4.0).round() * 4.0));
    b.draw(&mut v);
    let (q0, q1) = (v.tracks[0].items[0].qn0, v.tracks[0].items[0].qn1);
    // Le bord gauche de la couche audio.
    let audio = v
        .rect_of(Hit::Item {
            t: 0,
            i: 0,
            lane: Lane::Audio,
        })
        .expect("la couche audio");
    let (xa, ym) = (v.x_of(q0) + 1.0, audio.1 + audio.3 * 0.6);
    assert_eq!(
        v.hit(xa, ym),
        Hit::ItemEdge {
            t: 0,
            i: 0,
            left: true
        }
    );
    assert_eq!(v.pointer(xa, ym, Mods::default()), P::TrimLeft);
    // Tirer le bord d'une mesure et demie : il tombe sur la mesure.
    v.event(&Ev::Down {
        x: xa,
        y: ym,
        b: Button::Left,
        dbl: false,
        mods: Mods::default(),
    });
    let x2 = xa + v.lay.ppq * 5.0;
    v.event(&Ev::Move {
        x: x2,
        y: ym,
        mods: Mods::default(),
    });
    assert_eq!(v.pointer(x2, ym, Mods::default()), P::TrimLeft);
    b.shot(&mut v, "9_rognage");
    let a = v.event(&Ev::Up {
        x: x2,
        y: ym,
        b: Button::Left,
        mods: Mods::default(),
    });
    assert_eq!(
        a,
        Some(Act::TrimItem {
            t: 0,
            i: 0,
            qn0: q0 + 4.0,
            qn1: q1
        })
    );
    // La poignee du fondu d'entree : en haut, au debut (fondu nul).
    let yt = audio.1 + 4.0;
    assert_eq!(
        v.hit(v.x_of(q0) + 2.0, yt),
        Hit::ItemFade {
            t: 0,
            i: 0,
            fade_in: true
        }
    );
    // Au corps de la prise : la fleche au repos (Ctrl : la copie), deplacer
    // des que la prise bouge, pas a l'appui.
    let xm = v.x_of((q0 + q1) * 0.5);
    let ctrl = Mods {
        ctrl: true,
        ..Mods::default()
    };
    assert_eq!(v.pointer(xm, ym, Mods::default()), P::Arrow);
    assert_eq!(v.pointer(xm, ym, ctrl), P::ItemCopy);
    v.event(&Ev::Down {
        x: xm,
        y: ym,
        b: Button::Left,
        dbl: false,
        mods: Mods::default(),
    });
    assert_eq!(v.pointer(xm, ym, Mods::default()), P::Arrow);
    v.event(&Ev::Move {
        x: xm + 30.0,
        y: ym,
        mods: Mods::default(),
    });
    assert_eq!(v.pointer(xm + 30.0, ym, Mods::default()), P::ItemMove);
    v.event(&Ev::Up {
        x: xm,
        y: ym,
        b: Button::Left,
        mods: Mods::default(),
    });
    // Les touches au survol, la souris au milieu de la prise.
    v.event(&Ev::Move {
        x: xm,
        y: ym,
        mods: Mods::default(),
    });
    let q = v.qn_of(xm);
    let qs = (q / 4.0).round() * 4.0;
    assert_eq!(
        v.hover_edit(H::Split),
        Some(Act::SplitItem { t: 0, i: 0, qn: qs })
    );
    assert_eq!(
        v.hover_edit(H::TrimRight),
        Some(Act::TrimItem {
            t: 0,
            i: 0,
            qn0: q0,
            qn1: qs
        })
    );
    assert_eq!(
        v.hover_edit(H::FadeIn),
        Some(Act::FadeItem {
            t: 0,
            i: 0,
            fade_in: true,
            len: qs - q0
        })
    );
    assert_eq!(
        v.hover_edit(H::Delete),
        Some(Act::DeleteItem { t: 0, i: 0 })
    );
    // Ailleurs que sur une prise : rien.
    v.event(&Ev::Move {
        x: 5.0,
        y: 5.0,
        mods: Mods::default(),
    });
    assert_eq!(v.hover_edit(H::Split), None);
    // Les noms des scripts de Cedric.
    assert_eq!(
        H::of_name("Script: nvk_FOLDER_ITEMS - Trim left edge.lua"),
        Some(H::TrimLeft)
    );
    assert_eq!(
        H::of_name("nvk_FOLDER_ITEMS - Trim right edge.lua"),
        Some(H::TrimRight)
    );
    assert_eq!(H::of_name("nvk_FOLDER_ITEMS - Split.lua"), Some(H::Split));
    assert_eq!(H::of_name("CP_DeleteUnderMouse.lua"), Some(H::Delete));
    assert_eq!(
        H::of_name("LKC - HOVER EDIT D - Fadein.lua"),
        Some(H::FadeIn)
    );
    assert_eq!(
        H::of_name("LKC - HOVER EDIT G - Fadeout.lua"),
        Some(H::FadeOut)
    );
    assert_eq!(H::of_name("Item: Split items at time selection"), None);
    // Chez lui, la virgule efface un point d'enveloppe : pas une prise.
    assert_eq!(
        H::of_name("Custom: me2beats_Delete envelope at mouse.lua"),
        None
    );
}

/// Une vue jamais dessinee (ouverture, rechargement du module) redessine
/// toute sa fenetre : sa taille vient de la fenetre, pas du dernier dessin
/// (0 x 0 : la vue restait noire, 2026-11-22).
#[test]
fn une_vue_neuve_se_dessine_entiere() {
    let mut v = arranger();
    assert_eq!(
        v.take_damage(800, 600),
        vec![cp_gfx::IRect::new(0, 0, 800, 600)]
    );
}

/// Le clic pose le curseur la ou la ligne a la souris le montre : calee par
/// le magnetisme si la ligne l'est, libre avec Maj (ses reglages chez
/// Cedric : guidelines2 = 0x71).
#[test]
fn le_clic_suit_la_ligne_a_la_souris() {
    let mut b = Bench::new(1600, 900);
    let mut v = arranger();
    v.rec.clear();
    v.snapper = Some(Box::new(|q: f64| (q / 4.0).round() * 4.0));
    v.guide = cp_ui::Guide::from_reaper(0x71, None);
    b.draw(&mut v);
    let q0 = v.tracks[0].items[0].qn0;
    let audio = v
        .rect_of(Hit::Item {
            t: 0,
            i: 0,
            lane: Lane::Audio,
        })
        .expect("la couche audio");
    let x = v.x_of(q0 + 2.6);
    let y = audio.1 + audio.3 * 0.6;
    for (m, want) in [
        (Mods::default(), ((q0 + 2.6) / 4.0).round() * 4.0),
        (
            Mods {
                shift: true,
                ..Mods::default()
            },
            v.qn_of(x),
        ),
    ] {
        v.event(&Ev::Move { x, y, mods: m });
        assert_eq!(v.guide_q, Some(want));
        v.event(&Ev::Down {
            x,
            y,
            b: Button::Left,
            dbl: false,
            mods: m,
        });
        let a = v.event(&Ev::Up {
            x,
            y,
            b: Button::Left,
            mods: m,
        });
        match a {
            Some(Act::ClickItem { q, .. }) => assert_eq!(q, want),
            other => panic!("{other:?}"),
        }
    }
}

/// Les boutons des couches dans l'en-tete, et une guitare glissee par son
/// en-tete a la place d'une autre (comme les pistes de REAPER).
#[test]
fn couches_et_ordre_des_guitares() {
    let mut b = Bench::new(1600, 900);
    let mut v = arranger();
    v.rec.clear();
    b.draw(&mut v);
    // Les quatre boutons de la premiere guitare.
    for lane in Lane::ALL {
        assert!(
            v.rect_of(Hit::LaneToggle { t: 0, lane }).is_some(),
            "{lane:?}"
        );
    }
    let was = v.tracks[0].head.lanes.on(Lane::Midi);
    let (x, y) = center(
        v.rect_of(Hit::LaneToggle {
            t: 0,
            lane: Lane::Midi,
        })
        .unwrap(),
    );
    assert_eq!(click(&mut v, x, y), Some(Act::Lanes { t: 0 }));
    assert_eq!(v.tracks[0].head.lanes.on(Lane::Midi), !was);
    b.shot(&mut v, "11_couches");
    // Glisser l'en-tete de la premiere guitare sur la seconde.
    b.draw(&mut v);
    let h0 = v.rect_of(Hit::Header(0)).unwrap();
    let h1 = v.rect_of(Hit::Header(1)).unwrap();
    let (x0, y0) = (h0.0 + 20.0, h0.1 + 6.0);
    let y1 = h1.1 + h1.3 * 0.5;
    v.event(&Ev::Down {
        x: x0,
        y: y0,
        b: Button::Left,
        dbl: false,
        mods: Mods::default(),
    });
    v.event(&Ev::Move {
        x: x0,
        y: y1,
        mods: Mods::default(),
    });
    assert_eq!(v.track_at(y1), Some(1));
    assert_eq!(
        v.pointer(x0, y1, Mods::default()),
        cp_ui::Pointer::TrackDrag
    );
    b.shot(&mut v, "12_glisser_guitare");
    let a = v.event(&Ev::Up {
        x: x0,
        y: y1,
        b: Button::Left,
        mods: Mods::default(),
    });
    assert_eq!(a, Some(Act::MoveTrack { t: 0, to: 1 }));
    // Un simple clic sur l'en-tete : rien ne bouge.
    assert_eq!(click(&mut v, x0, y0), None);
}

/// Le magnetisme suit la grille de REAPER au zoom de CETTE vue : une
/// double croche reste une double croche tant que ses lignes sont a 8 px ou
/// plus ; en dessous, REAPER double le pas. (SnapToGrid prenait le zoom de
/// l'arrangement de REAPER, cache : toutes les deux mesures.)
#[test]
fn le_magnetisme_suit_la_grille_a_notre_zoom() {
    let g = SnapGrid {
        on: true,
        div_qn: 0.25,
        min_px: 8.0,
    };
    assert_eq!(g.step(40.0), 0.25);
    assert_eq!(g.step(20.0), 0.5);
    assert_eq!(g.step(6.0), 2.0);
    let mut b = Bench::new(1600, 900);
    let mut v = arranger();
    v.rec.clear();
    v.zoom = 64.0;
    v.grid = Some(g);
    v.guide = cp_ui::Guide::from_reaper(0x71, None);
    b.draw(&mut v);
    let x = v.x_of(40.0 + 0.3);
    assert!((v.cursor_q(x, Mods::default()) - 40.25).abs() < 1e-9);
    // Magnetisme coupe dans REAPER : la ou est la souris.
    v.grid = Some(SnapGrid { on: false, ..g });
    assert!((v.cursor_q(x, Mods::default()) - v.qn_of(x)).abs() < 1e-9);
}

/// Une image faite de zones redessinees et de traits deplaces est celle
/// qu'aurait donnee un dessin entier : la souris qui passe sur une selection
/// de temps, avec sa ligne translucide, ne laisse aucune trainee. Deux
/// causes, le 2026-11-22 : un decoupage retire une fois de trop (la suite de
/// l'image sortait de la zone redessinee) et un trait translucide pose deux
/// fois la ou deux zones se recouvraient.
#[test]
fn le_survol_ne_laisse_pas_de_trainee() {
    use cp_gfx::layers::Layers;
    let (w, h) = (1600, 900);
    let mut b = Bench::new(w, h);
    let mut v = arranger();
    v.rec.clear();
    v.range = Some((4.0, 14.0));
    v.guide = cp_ui::Guide::from_reaper(0x71, Some(cp_gfx::rgb(255, 255, 255).with_alpha(120)));
    v.snapper = Some(Box::new(|q: f64| (q * 4.0).round() / 4.0));
    v.edit_cursor = Some(6.0);
    // Comme `Frame::paint` : la vue entiere, coupee a chaque zone.
    let paint = |b: &mut Bench, v: &mut Arr, l: &mut Layers, d: &[cp_gfx::IRect]| {
        for r in d {
            let mut cv = Canvas::new(&mut l.scene, &mut b.k);
            if cv.push_clip(r.x as f32, r.y as f32, r.w as f32, r.h as f32) {
                v.draw(&mut cv, &mut b.t, &mut b.icons, &b.th, w as f32, h as f32);
            }
        }
    };
    let mut l = Layers::default();
    l.resize(w, h);
    let d = v.take_damage(w, h);
    paint(&mut b, &mut v, &mut l, &d);
    l.drawn();
    l.compose(&d, &v.strokes(&b.th));
    let audio = v
        .rect_of(Hit::Item {
            t: 0,
            i: 0,
            lane: Lane::Audio,
        })
        .expect("la couche audio");
    let mut bad = Vec::new();
    // La souris traverse la vue en diagonale, sur la selection et hors d'elle,
    // et repasse sur la prise.
    for k in 0..240 {
        let x = 40.0 + k as f32 * 6.3;
        let y = if k % 3 == 0 {
            audio.1 + audio.3 * 0.5
        } else {
            20.0 + (k as f32 * 3.7) % 860.0
        };
        v.event(&Ev::Move {
            x,
            y,
            mods: Mods::default(),
        });
        let d = v.take_damage(w, h);
        paint(&mut b, &mut v, &mut l, &d);
        let st = v.strokes(&b.th);
        l.compose(&d, &st);
        let mut r = Layers::default();
        r.resize(w, h);
        v.mark();
        let full = v.take_damage(w, h);
        paint(&mut b, &mut v, &mut r, &full);
        r.compose(&full, &st);
        let n = (0..l.out.px.len())
            .filter(|&i| l.out.px[i] != r.out.px[i])
            .count();
        if n > 0 {
            bad.push(format!(
                "pas {k} (souris {x:.0},{y:.0}, survol {:?}) : {n} px",
                v.hover
            ));
            // Repartir de l'image juste : chaque faute comptee une fois.
            l.out.px.copy_from_slice(&r.out.px);
            l.scene.px.copy_from_slice(&r.scene.px);
        }
    }
    assert!(
        bad.is_empty(),
        "{} images fausses :\n{}",
        bad.len(),
        bad[..bad.len().min(12)].join("\n")
    );
}

/// Le clic droit glisse : le lasso de l'arrangement. Dans les couches audio
/// et MIDI il choisit les items qu'il touche (l'audio : l'item audio ; le
/// MIDI : l'item MIDI), Maj en plus, Ctrl en inversant ; un clic droit sans
/// bouger ne change rien. (Dans la partition et la tab, il choisit des notes :
/// `le_lasso_des_notes_et_leur_glisser`.)
#[test]
fn le_lasso_choisit_les_prises() {
    use cp_ui::Pointer as P;
    let mut b = Bench::new(1600, 900);
    let mut v = arranger();
    v.rec.clear();
    v.tracks[0].items[0].midi = true;
    v.tracks[0].head.lanes = Lanes([true, true, true, true]);
    b.draw(&mut v);
    let rect = |v: &Arr, lane| {
        v.rect_of(Hit::Item { t: 0, i: 0, lane })
            .expect("la couche")
    };
    let right = |v: &mut Arr, a: (f32, f32), z: (f32, f32), mods: Mods| {
        v.event(&Ev::Down {
            x: a.0,
            y: a.1,
            b: Button::Right,
            dbl: false,
            mods,
        });
        v.event(&Ev::Move {
            x: z.0,
            y: z.1,
            mods,
        });
        v.event(&Ev::Up {
            x: z.0,
            y: z.1,
            b: Button::Right,
            mods,
        })
    };
    let au = rect(&v, Lane::Audio);
    let x0 = v.x_of(v.tracks[0].items[0].qn0) + 6.0;
    // Dans la couche audio seulement.
    let a = right(
        &mut v,
        (x0, au.1 + 3.0),
        (x0 + 50.0, au.1 + au.3 - 3.0),
        Mods::default(),
    );
    assert_eq!(
        a,
        Some(Act::SelectItems {
            items: vec![(0, 0, true, false)],
            pick: Pick::Replace
        })
    );
    assert_eq!(v.tracks[0].items[0].picked, (true, false));
    // Maj : le MIDI en plus (l'item MIDI).
    let tab = rect(&v, Lane::Midi);
    let shift = Mods {
        shift: true,
        ..Mods::default()
    };
    let a = right(&mut v, (x0, tab.1 + 3.0), (x0 + 50.0, tab.1 + 10.0), shift);
    assert_eq!(
        a,
        Some(Act::SelectItems {
            items: vec![(0, 0, false, true)],
            pick: Pick::Add
        })
    );
    assert_eq!(v.tracks[0].items[0].picked, (true, true));
    // Ctrl : l'audio s'eteint, le MIDI reste.
    let ctrl = Mods {
        ctrl: true,
        ..Mods::default()
    };
    v.event(&Ev::Down {
        x: x0,
        y: au.1 + 3.0,
        b: Button::Right,
        dbl: false,
        mods: ctrl,
    });
    v.event(&Ev::Move {
        x: x0 + 60.0,
        y: au.1 + 20.0,
        mods: ctrl,
    });
    assert_eq!(v.pointer(x0 + 60.0, au.1 + 20.0, ctrl), P::Marquee);
    b.shot(&mut v, "10_lasso");
    v.event(&Ev::Up {
        x: x0 + 60.0,
        y: au.1 + 20.0,
        b: Button::Right,
        mods: ctrl,
    });
    assert_eq!(v.tracks[0].items[0].picked, (false, true));
    // Un clic droit sans bouger : rien.
    let a = right(
        &mut v,
        (x0, au.1 + 3.0),
        (x0 + 1.0, au.1 + 3.0),
        Mods::default(),
    );
    assert_eq!(a, None);
    assert_eq!(v.tracks[0].items[0].picked, (false, true));
    // Un clic sur la prise la choisit seule, sa couche allumee.
    v.event(&Ev::Down {
        x: x0 + 20.0,
        y: au.1 + au.3 * 0.6,
        b: Button::Left,
        dbl: false,
        mods: Mods::default(),
    });
    v.event(&Ev::Up {
        x: x0 + 20.0,
        y: au.1 + au.3 * 0.6,
        b: Button::Left,
        mods: Mods::default(),
    });
    assert_eq!(v.tracks[0].items[0].picked, (true, false));
}

/// Solo comme dans REAPER : seul, Alt (sans le routage), Ctrl (toutes les
/// pistes), Ctrl + Alt (exclusif).
#[test]
fn solo_et_ses_modificateurs() {
    let mut b = Bench::new(1600, 900);
    let mut v = arranger();
    b.draw(&mut v);
    let (x, y) = find(&v, |h| matches!(h, Hit::Solo(0))).expect("le solo");
    for (ctrl, alt, how) in [
        (false, false, SoloHow::Toggle),
        (false, true, SoloHow::IgnoreRouting),
        (true, false, SoloHow::All),
        (true, true, SoloHow::Exclusive),
    ] {
        let mods = Mods {
            ctrl,
            alt,
            ..Mods::default()
        };
        let a = v.event(&Ev::Down {
            x,
            y,
            b: Button::Left,
            dbl: false,
            mods,
        });
        v.event(&Ev::Up {
            x,
            y,
            b: Button::Left,
            mods,
        });
        assert_eq!(a, Some(Act::Solo { t: 0, how }));
    }
}

/// Les bends et les glisses se dessinent : la fleche du bend et sa valeur,
/// le relachement, le trait d'une glisse, celui d'une approche.
#[test]
fn bends_et_glisses_se_dessinent() {
    use cp_tab::doc::{TNote, Tech};
    let mut b = Bench::new(1600, 900);
    let mut v = arranger();
    v.rec.clear();
    let q0 = v.tracks[0].items[0].qn0;
    let note = |q: f64, len: f64, fret: i32| TNote {
        qn0: q0 + q,
        qn1: q0 + q + len,
        pitch: 55 + fret,
        string: 3,
        fret,
        vel: 96,
        ..Default::default()
    };
    let mut d = vec![
        // Une approche d'en dessous.
        TNote {
            bend: vec![(0.0, -2.0), (0.1, 0.0)],
            ..note(0.0, 1.0, 7)
        },
        // Un bend d'un ton, relache.
        TNote {
            bend: vec![(0.0, 0.0), (0.3, 2.0), (1.2, 2.0), (1.6, 0.0)],
            ..note(1.0, 2.0, 7)
        },
        note(3.0, 1.0, 5),
        // Une glisse de 5 a 7.
        TNote {
            tech: Tech::Slide,
            ..note(4.0, 1.0, 7)
        },
    ];
    cp_tab::doc::sort(&mut d);
    v.tracks[0].items[0].set_doc(d);
    v.tracks[0].items[0].ghosts.clear();
    b.shot(&mut v, "11_bends");
    assert_eq!(
        crate::play_text(&v.tracks[0].items[0].doc[1]),
        " \u{00b7} bend full and release"
    );
    assert_eq!(crate::bend_label(1.0), "\u{00bd}");
    assert_eq!(crate::bend_label(3.0), "1\u{00bd}");
    assert_eq!(crate::bend_label(0.5), "\u{00bc}");
}

/// Le clic droit sur une note ouvre sa palette : un bend, son relachement,
/// une glisse depuis la note d'avant, une approche s'y posent en un clic ;
/// Echap la ferme. Alt + clic efface une note ; une note glissee
/// verticalement dans la tablature change de corde.
#[test]
fn la_palette_d_une_note_et_ses_gestes() {
    use cp_tab::doc::{TNote, Tech};
    let mut b = Bench::new(1600, 900);
    let mut v = arranger();
    v.rec.clear();
    let q0 = v.tracks[0].items[0].qn0;
    let note = |q: f64, string: usize, fret: i32| {
        let open = [40, 45, 50, 55, 59, 64][string];
        TNote {
            qn0: q0 + q,
            qn1: q0 + q + 1.0,
            pitch: open + fret,
            string,
            fret,
            vel: 96,
            ..Default::default()
        }
    };
    let d = vec![note(0.0, 3, 5), note(1.0, 3, 7), note(3.0, 4, 3)];
    v.tracks[0].items[0].set_doc(d);
    v.tracks[0].items[0].ghosts.clear();
    b.draw(&mut v);
    // La case d'une note dans la tablature (la plus basse de ses cibles).
    let tab_box = |v: &Arr, n: usize| {
        v.boxes
            .iter()
            .filter(|x| x.4 == Hit::Note { t: 0, i: 0, n })
            .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap())
            .map(|x| (x.0 + x.2 * 0.5, x.1 + x.3 * 0.5))
            .expect("la note dans la tab")
    };
    let none = Mods::default();
    let click = |v: &mut Arr, (x, y): (f32, f32), b: Button, mods: Mods| {
        let a = v.event(&Ev::Down {
            x,
            y,
            b,
            dbl: false,
            mods,
        });
        let u = v.event(&Ev::Up { x, y, b, mods });
        a.or(u)
    };
    let pick = |v: &mut Arr, b: &mut Bench, n: usize, m: Mark| {
        let p = tab_box(v, n);
        click(v, p, Button::Right, Mods::default());
        assert!(v.palette.is_some(), "la palette ne s'ouvre pas");
        b.draw(v);
        // Le groupe de la marque, puis la marque.
        let id = MARK_OPS.iter().find(|x| x.1 == m).expect("une marque").0;
        let want = if id >= 110 {
            cp_palette::Cat::Tech
        } else {
            cp_palette::Cat::Bend
        };
        let cat = cp_palette::Cat::TAB
            .iter()
            .position(|c| *c == want)
            .unwrap() as u8;
        let c = v.rect_of(Hit::PalCat(cat)).expect("le groupe");
        click(
            v,
            (c.0 + c.2 * 0.5, c.1 + c.3 * 0.5),
            Button::Left,
            Mods::default(),
        );
        b.draw(v);
        let r = v.rect_of(Hit::PalOp(id)).expect("la marque");
        let a = click(
            v,
            (r.0 + r.2 * 0.5, r.1 + r.3 * 0.5),
            Button::Left,
            Mods::default(),
        );
        assert!(v.palette.is_none());
        b.draw(v);
        a
    };
    assert_eq!(
        pick(&mut v, &mut b, 1, Mark::Full),
        Some(Act::EditedItems {
            items: vec![(0, 0)],
            label: "CP Guitar Tab: playing technique"
        })
    );
    let n1 = || 1usize;
    assert_eq!(
        v.tracks[0].items[0].doc[n1()].bend_mark().map(|x| x.amount),
        Some(2.0)
    );
    pick(&mut v, &mut b, 1, Mark::Release);
    assert!(
        v.tracks[0].items[0].doc[1]
            .bend_mark()
            .unwrap()
            .release
            .is_some()
    );
    pick(&mut v, &mut b, 1, Mark::Slide);
    assert_eq!(v.tracks[0].items[0].doc[1].tech, Tech::Slide);
    pick(&mut v, &mut b, 1, Mark::InBelow);
    let nb = &v.tracks[0].items[0].doc[1];
    assert_eq!(nb.slide_in(), -3);
    assert!(nb.bend_mark().is_some(), "le bend reste : {:?}", nb.bend);
    // L'approche se pince : la glisse depuis la note d'avant tombe.
    assert_eq!(nb.tech, Tech::Plain);
    assert!(nb.locked);
    // La palette, dessinee (planche), puis Echap la ferme.
    let p1 = tab_box(&v, 1);
    click(&mut v, p1, Button::Right, none);
    b.shot(&mut v, "12_palette");
    v.event(&Ev::Key {
        vk: vk::ESCAPE,
        mods: none,
        text: None,
    });
    assert!(v.palette.is_none());
    // La note d'apres (si sur la corde de Si, case 3) glissee sur la corde de
    // Sol : case 7, meme hauteur.
    b.draw(&mut v);
    let (x, y) = tab_box(&v, 2);
    let gy = v
        .boxes
        .iter()
        .find(|x| x.4 == Hit::TabLine { t: 0, i: 0, s: 3 })
        .map(|x| x.1 + x.3 * 0.5)
        .expect("la corde de sol");
    v.event(&Ev::Down {
        x,
        y,
        b: Button::Left,
        dbl: false,
        mods: none,
    });
    v.event(&Ev::Move {
        x,
        y: gy,
        mods: none,
    });
    v.event(&Ev::Up {
        x,
        y: gy,
        b: Button::Left,
        mods: none,
    });
    let c = &v.tracks[0].items[0].doc[2];
    assert_eq!((c.string, c.fret, c.pitch), (3, 7, 62));
    // Alt + clic : la premiere note s'efface.
    b.draw(&mut v);
    let p = tab_box(&v, 0);
    let a = click(
        &mut v,
        p,
        Button::Left,
        Mods {
            alt: true,
            ..Mods::default()
        },
    );
    assert_eq!(a, Some(Act::Edited { t: 0, i: 0 }));
    assert_eq!(v.tracks[0].items[0].doc.len(), 2);
}

/// Une surface reduite de moitie (pour regarder une page entiere).
fn half(s: &Surface) -> Surface {
    let mut o = Surface::new(s.w / 2, s.h / 2);
    for y in 0..o.h {
        for x in 0..o.w {
            let mut acc = [0u32; 4];
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let p = s.get(2 * x + dx, 2 * y + dy);
                for (k, a) in acc.iter_mut().enumerate() {
                    *a += (p >> (8 * k)) & 0xFF;
                }
            }
            let mut v = 0u32;
            for (k, a) in acc.iter().enumerate() {
                v |= (a / 4) << (8 * k);
            }
            o.px[(y * o.w + x) as usize] = v;
        }
    }
    o
}

/// La tablature en pages : la partition sur la tab, des systemes de
/// quelques mesures (moins quand les notes se serrent), les bends et les
/// glisses comme dans la vue, plusieurs pages numerotees ; puis le PDF.
#[test]
fn la_tablature_s_imprime() {
    use cp_tab::doc::Tech;
    const EM: &[(usize, i32)] = &[(6, 0), (5, 2), (4, 2), (3, 0), (2, 0), (1, 0)];
    const C: &[(usize, i32)] = &[(5, 3), (4, 2), (3, 0), (2, 1), (1, 0)];
    const G: &[(usize, i32)] = &[(6, 3), (5, 2), (4, 0), (3, 0), (2, 0), (1, 3)];
    const RUN: [&[(usize, i32)]; 8] = [
        &[(1, 0)],
        &[(1, 3)],
        &[(1, 5)],
        &[(2, 3)],
        &[(2, 5)],
        &[(2, 6)],
        &[(3, 5)],
        &[(3, 7)],
    ];
    const MEL: [&[(usize, i32)]; 4] = [&[(3, 7)], &[(2, 8)], &[(2, 10)], &[(1, 12)]];
    let bars = 26;
    let mut raw: Vec<Raw> = Vec::new();
    for m in 0..bars {
        match m % 4 {
            0 => {
                for (t, ch) in [(0.0, EM), (4.0, C), (8.0, G), (12.0, EM)] {
                    raw.push((m, t, 4.0, ch, ""));
                }
            }
            1 => {
                for k in 0..8 {
                    raw.push((m, k as f64 * 2.0, 2.0, MEL[k % 4], ""));
                }
            }
            2 => {
                for k in 0..16 {
                    let mark = if k % 4 == 1 { "L" } else { "" };
                    raw.push((m, k as f64, 1.0, RUN[k % 8], mark));
                }
            }
            _ => {
                // Une blanche, un soupir, une noire.
                raw.push((m, 0.0, 8.0, &[(2, 8)], ""));
                raw.push((m, 12.0, 4.0, &[(2, 10)], ""));
            }
        }
    }
    let mut it = item("P", "Riff.wav", 0, bars, &raw);
    // Des bends (relache ou non), une approche, une glisse.
    let mut k = 0;
    for n in 0..it.doc.len() {
        let q = it.doc[n].qn0;
        let m = (q / 4.0) as usize;
        if m % 4 == 3 && (q % 4.0) < 0.5 {
            it.doc[n].set_bend(Some(if k % 2 == 0 { 2.0 } else { 1.0 }), k % 2 == 0);
            k += 1;
        }
        if m % 4 == 1 && (q % 4.0) < 0.2 {
            it.doc[n].set_slide_in(-2);
        }
        if m % 4 == 1 && (q % 4.0 - 1.0).abs() < 0.2 {
            it.doc[n].tech = Tech::Slide;
        }
    }
    it.touch();
    let mut b = Bench::new(10, 10);
    let lanes = Lanes([true, false, true, true]);
    let mut n = 0;
    let (measures, systems) = print::render(&it, lanes, &mut b.t, &mut |s| {
        n += 1;
        if n <= 2 {
            let p = std::env::temp_dir().join(format!("cp_tabview_13_print_p{n}.png"));
            std::fs::write(&p, png::encode(&half(s))).unwrap();
        }
        if n == 1 {
            // Le premier systeme a pleine taille.
            let mut top = Surface::new(s.w, 1100);
            top.px.copy_from_slice(&s.px[..(s.w * 1100) as usize]);
            let p = std::env::temp_dir().join("cp_tabview_13_print_zoom.png");
            std::fs::write(&p, png::encode(&top)).unwrap();
        }
    });
    assert_eq!(measures, bars as i64);
    assert!(n >= 2, "{n} page(s)");
    // Les doubles croches demandent plus de place que les accords.
    let eng = it.engraved().clone();
    let need = print::need_ppq(&eng);
    assert!(need[2] > need[0] * 2.0, "{need:?}");
    let (first_w, w) = print::avail(0.0);
    let bq = vec![4.0; need.len()];
    let room = vec![0.0; need.len()];
    let sys = print::systems(&need, &bq, &room, first_w, w);
    assert_eq!(sys.len(), systems);
    assert_eq!(sys.last().map(|s| s.m1), Some(bars as i64));
    assert!(sys.windows(2).all(|w| w[0].m1 == w[1].m0));
    let narrow = sys.iter().find(|s| (s.m0..s.m1).contains(&2)).unwrap();
    assert!(narrow.m1 - narrow.m0 < 6, "{sys:?}");
    // Chaque mesure a sa largeur : les doubles croches plus larges que les
    // accords du meme systeme.
    let first = &sys[0];
    assert!(first.m1 - first.m0 >= 3, "{sys:?}");
    assert!(first.widths[2] > first.widths[0] * 1.5, "{sys:?}");
    assert!((first.width() - first_w).abs() < 1.0);
    // Le PDF : ses pages, son en-tete.
    let p = print::pdf(&it, lanes, &mut b.t);
    assert_eq!(p.pages, n);
    assert!(p.pdf.starts_with(b"%PDF-1.4"));
    assert!(p.pdf.len() < n * 600_000, "{} octets", p.pdf.len());
    std::fs::write(std::env::temp_dir().join("cp_tabview_13_print.pdf"), &p.pdf).unwrap();
}

/// La touche d'ecoute de Cedric (², SWS/BR « Play from mouse cursor position
/// and solo track under mouse ») vise la date sous la souris et la guitare
/// sous elle ; sur la regle, aucune guitare ; hors de la zone qui defile
/// (les en-tetes), rien : la touche reste a REAPER.
#[test]
fn l_ecoute_vise_la_souris() {
    let mut b = Bench::new(1600, 900);
    let mut v = arranger();
    b.draw(&mut v);
    let l = v.lay;
    let x = l.sx + 200.0;
    let row = |t: usize| {
        (0..2000)
            .map(|k| k as f32)
            .find(|&y| v.track_at(y) == Some(t))
            .unwrap()
            + 8.0
    };
    let (q, t) = v.play_target(x, row(0)).unwrap();
    assert_eq!(t, Some(0));
    assert!((q - v.qn_of(x)).abs() < 1e-9);
    assert_eq!(v.play_target(x, row(1)).map(|p| p.1), Some(Some(1)));
    assert_eq!(v.play_target(x, l.top + 2.0).map(|p| p.1), Some(None));
    assert!(v.play_target(l.sx - 5.0, row(0)).is_none());
    assert!(v.play_target(x, l.bottom - 1.0).is_none());
}

/// Le survol ne redessine que ses zones : chaque cible survolee (les
/// en-tetes, l'inspecteur, les prises, la barre) doit donner, redessinee
/// par zones, la meme image qu'un dessin complet. Sinon le survol
/// n'apparait qu'au prochain dessin complet (« il faut attendre »).
#[test]
fn chaque_survol_se_redessine_tout_de_suite() {
    let mut b = Bench::new(1600, 900);
    let mut v = arranger();
    let (w, h) = (1600, 900);
    b.draw(&mut v);
    let _ = v.take_damage(w, h);
    let mut seen: Vec<Hit> = Vec::new();
    let targets: Vec<(f32, f32, Hit)> = v
        .boxes
        .iter()
        .map(|bx| (bx.0 + bx.2 * 0.5, bx.1 + bx.3 * 0.5, bx.4))
        .collect();
    let mut bad: Vec<String> = Vec::new();
    for (x, y, _) in targets {
        let hit = v.hit(x, y);
        if seen.contains(&hit) {
            continue;
        }
        seen.push(hit);
        let prev = v.hover;
        v.event(&Ev::Move {
            x,
            y,
            mods: Mods::default(),
        });
        // Ce que fait la fenetre : chaque zone redessinee seule.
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
                "{prev:?} -> {hit:?} en ({x:.0},{y:.0}) : {} px de ({x0},{y0}) a ({x1},{y1}) ; {:08x} au lieu de {:08x}",
                diff.len(),
                partial[diff[0]],
                full.px[diff[0]]
            ));
            // Repartir d'une image juste.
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

/// Une guitare entiere en une partition : ses items bout a bout (un
/// morceau fait de plusieurs prises), le nom de la piste ; un trou entre
/// deux items devient des mesures de silence ; un item sans tablature ne
/// compte pas.
#[test]
fn une_guitare_entiere_s_exporte() {
    let v = arranger();
    let tr = &v.tracks[0];
    let n: usize = tr.items.iter().map(|it| it.doc.len()).sum();
    let mut it = print::whole_track(tr).unwrap();
    assert_eq!(it.name, "Rhythm");
    assert_eq!(it.doc.len(), n);
    assert!((it.origin_qn - 32.0).abs() < 1e-9);
    // Les items A (mesures 9 et 10) et B (11 et 12) : quatre mesures.
    assert_eq!(it.engraved().measures, 4);
    // B deux mesures plus loin : deux mesures de silence entre eux.
    let mut tr2 = tr.clone();
    let b = &mut tr2.items[1];
    let moved: Vec<_> = b
        .doc
        .iter()
        .cloned()
        .map(|mut x| {
            x.qn0 += 8.0;
            x.qn1 += 8.0;
            x
        })
        .collect();
    b.qn0 += 8.0;
    b.qn1 += 8.0;
    b.set_doc(moved);
    // Dans le desordre : l'ordre du temps decide.
    tr2.items.swap(0, 1);
    tr2.items.push(Item::default());
    let mut it2 = print::whole_track(&tr2).unwrap();
    assert!((it2.origin_qn - 32.0).abs() < 1e-9);
    let eng = it2.engraved().clone();
    assert_eq!(eng.measures, 6);
    let empty: Vec<i64> = (0..eng.measures)
        .filter(|&m| {
            eng.signs
                .iter()
                .filter(|s| s.measure == m)
                .all(|s| eng.events[s.ev].notes.is_empty())
        })
        .collect();
    assert_eq!(empty, vec![2, 3]);
    // Le PDF de la guitare entiere.
    let mut bench = Bench::new(10, 10);
    let p = print::pdf(&it2, tr2.head.lanes, &mut bench.t);
    assert_eq!(p.measures, 6);
    assert!(p.pdf.starts_with(b"%PDF"));
    // Rien a exporter : aucun item transcrit.
    let mut none = tr.clone();
    for it in &mut none.items {
        it.set_doc(Vec::new());
    }
    assert!(print::whole_track(&none).is_none());
}

/// Un temps de triolets, un shuffle, des croches et des doubles croches :
/// la partition porte ses 3 (sur la ligature, ou avec un crochet).
#[test]
fn les_triolets_se_dessinent() {
    use cp_tab::doc::TNote;
    let mut b = Bench::new(1600, 900);
    let mut v = arranger();
    v.rec.clear();
    let q0 = v.tracks[0].items[0].qn0;
    let note = |q: f64, len: f64, fret: i32| TNote {
        qn0: q0 + q,
        qn1: q0 + q + len,
        pitch: 55 + fret,
        string: 3,
        fret,
        vel: 96,
        ..Default::default()
    };
    let t = 1.0 / 3.0;
    let mut d = vec![
        note(0.0, t, 0),
        note(t, t, 2),
        note(2.0 * t, t, 4),
        note(1.0, 0.5, 5),
        note(1.5, 0.5, 7),
        note(2.0, 2.0 * t, 5),
        note(2.0 + 2.0 * t, t, 7),
        note(3.0, 0.25, 0),
        note(3.25, 0.25, 2),
        note(3.5, 0.25, 4),
        note(3.75, 0.25, 5),
        // Un triolet avec un silence au milieu : le crochet.
        note(4.0, t, 7),
        note(4.0 + 2.0 * t, t, 5),
    ];
    cp_tab::doc::sort(&mut d);
    v.tracks[0].items[0].set_doc(d);
    v.tracks[0].items[0].ghosts.clear();
    b.shot(&mut v, "14_triolets");
    let eng = v.tracks[0].items[0].engraved().clone();
    assert_eq!(
        eng.triplets.iter().copied().collect::<Vec<_>>(),
        vec![0, 2, 4]
    );
}

/// Une basse tenue sous une melodie : deux voix, hampes en haut pour la
/// melodie, en bas pour la basse.
#[test]
fn deux_voix_se_dessinent() {
    use cp_tab::doc::TNote;
    let mut b = Bench::new(1600, 900);
    let mut v = arranger();
    v.rec.clear();
    let q0 = v.tracks[0].items[0].qn0;
    let open = [40, 45, 50, 55, 59, 64];
    let note = |q: f64, len: f64, string: usize, fret: i32| TNote {
        qn0: q0 + q,
        qn1: q0 + q + len,
        pitch: open[string] + fret,
        string,
        fret,
        vel: 96,
        ..Default::default()
    };
    let mut d = vec![note(0.0, 2.0, 0, 0), note(2.0, 2.0, 1, 0)];
    for k in 0..8 {
        d.push(note(k as f64 * 0.5, 0.5, 3 + (k % 2), 2));
    }
    cp_tab::doc::sort(&mut d);
    v.tracks[0].items[0].set_doc(d);
    v.tracks[0].items[0].ghosts.clear();
    b.shot(&mut v, "15_deux_voix");
    let eng = v.tracks[0].items[0].engraved().clone();
    assert!(eng.two_voices.contains(&0));
}

/// Une melodie en Si bemol majeur : l'armure (deux bemols) apres la cle,
/// les notes nommees en bemols, le Mi naturel avec son becarre ; et la meme
/// armure sur chaque ligne du PDF.
#[test]
fn l_armure_et_les_bemols() {
    use cp_tab::doc::TNote;
    let mut b = Bench::new(1600, 900);
    let mut v = arranger();
    v.rec.clear();
    let q0 = v.tracks[0].items[0].qn0;
    let note = |q: f64, len: f64, pitch: i32| TNote {
        qn0: q0 + q,
        qn1: q0 + q + len,
        pitch,
        string: 3,
        fret: pitch - 55,
        vel: 96,
        ..Default::default()
    };
    // Si b, Do, Re, Mib, Fa, Sol, La, Si b ; puis l'arpege, puis un Mi
    // naturel et le Mi b qui revient.
    let mut d = Vec::new();
    let mut q = 0.0;
    for p in [58, 60, 62, 63, 65, 67, 69, 70] {
        d.push(note(q, 0.5, p));
        q += 0.5;
    }
    for p in [58, 62, 65, 70, 65, 58] {
        d.push(note(q, 1.0, p));
        q += 1.0;
    }
    d.push(note(q, 0.5, 64));
    d.push(note(q + 0.5, 0.5, 63));
    cp_tab::doc::sort(&mut d);
    v.tracks[0].items[0].set_doc(d);
    v.tracks[0].items[0].ghosts.clear();
    v.tracks[0].items.truncate(1);
    b.shot(&mut v, "16_armure");
    let eng = v.tracks[0].items[0].engraved().clone();
    assert_eq!(eng.key.fifths, -2, "{:?}", eng.key);
    let it = v.tracks[0].items[0].clone();
    let p = print::pdf(&it, v.tracks[0].head.lanes, &mut b.t);
    assert!(p.pages >= 1);
}

/// Les techniques de jeu : P.M. sur un passage, une note morte, un vibrato
/// laisse sonner, une harmonique ; la palette pose le vibrato (et sa courbe,
/// pour l'entendre) puis l'enleve.
#[test]
fn les_techniques_de_jeu_se_dessinent() {
    use cp_tab::doc::TNote;
    let mut b = Bench::new(1600, 900);
    let mut v = arranger();
    v.rec.clear();
    let q0 = v.tracks[0].items[0].qn0;
    let open = [40, 45, 50, 55, 59, 64];
    let note = |q: f64, len: f64, string: usize, fret: i32, marks: u8| TNote {
        qn0: q0 + q,
        qn1: q0 + q + len,
        pitch: open[string] + fret,
        string,
        fret,
        vel: 96,
        marks,
        ..Default::default()
    };
    let mut d = vec![
        note(0.0, 0.5, 0, 3, TNote::PALM),
        note(0.5, 0.5, 0, 3, TNote::PALM),
        note(1.0, 0.5, 0, 3, TNote::PALM | TNote::DEAD),
        note(1.5, 0.5, 0, 5, TNote::PALM),
        note(2.0, 2.0, 4, 8, TNote::VIBRATO | TNote::RING),
        note(4.0, 1.0, 3, 12, TNote::HARMONIC),
        note(5.0, 1.0, 2, 7, 0),
    ];
    cp_tab::doc::sort(&mut d);
    v.tracks[0].items[0].set_doc(d);
    v.tracks[0].items[0].ghosts.clear();
    b.shot(&mut v, "17_techniques");
    // La palette : le vibrato sur la derniere note, entendu (une courbe),
    // puis enleve avec elle.
    let n = v.tracks[0].items[0].doc.len() - 1;
    assert!(v.apply_mark(0, 0, n, Mark::Vibrato).is_some());
    let nt = &v.tracks[0].items[0].doc[n];
    assert!(nt.has(TNote::VIBRATO) && nt.bend.len() > 4);
    assert!(nt.bend_mark().is_none(), "un vibrato n'est pas un bend");
    assert!(v.mark_on(0, 0, n, Mark::Vibrato));
    v.apply_mark(0, 0, n, Mark::Vibrato);
    let nt = &v.tracks[0].items[0].doc[n];
    assert!(!nt.has(TNote::VIBRATO) && nt.bend.is_empty());
    // Morte et harmonique s'excluent.
    v.apply_mark(0, 0, n, Mark::Dead);
    v.apply_mark(0, 0, n, Mark::Harmonic);
    let nt = &v.tracks[0].items[0].doc[n];
    assert!(nt.has(TNote::HARMONIC) && !nt.has(TNote::DEAD));
    // La palette tient ses 14 icones.
    assert_eq!(Mark::ALL.len(), 14);
}

/// La partition cachee : la tablature porte son rythme dessous (hampes,
/// ligatures, silences, triolets), dans la fenetre et dans le PDF.
#[test]
fn la_tab_seule_porte_son_rythme() {
    use cp_tab::doc::TNote;
    let mut b = Bench::new(1600, 900);
    let mut v = arranger();
    v.rec.clear();
    let q0 = v.tracks[0].items[0].qn0;
    let note = |q: f64, len: f64, fret: i32| TNote {
        qn0: q0 + q,
        qn1: q0 + q + len,
        pitch: 55 + fret,
        string: 3,
        fret,
        vel: 96,
        ..Default::default()
    };
    let t = 1.0 / 3.0;
    let mut d = vec![
        note(0.0, 1.0, 5),
        note(1.0, 0.5, 7),
        note(1.5, 0.5, 5),
        note(2.0, 0.25, 7),
        note(2.25, 0.25, 9),
        note(2.5, 0.25, 7),
        note(2.75, 0.25, 5),
        note(3.0, t, 7),
        note(3.0 + t, t, 9),
        note(3.0 + 2.0 * t, t, 10),
        note(5.0, 1.5, 12),
    ];
    cp_tab::doc::sort(&mut d);
    v.tracks[0].items[0].set_doc(d);
    v.tracks[0].items[0].ghosts.clear();
    let h0 = draw::track_h(&v.tracks[0], 1.0, 1.0);
    v.tracks[0].head.lanes.0[Lane::Score as usize] = false;
    let h1 = draw::track_h(&v.tracks[0], 1.0, 1.0);
    // Sans la partition (118 px) mais avec le rythme (26 px).
    assert_eq!(
        h0 - h1,
        (draw::lane_h(Lane::Score) + 1.0 - draw::RHYTHM_H).round()
    );
    b.shot(&mut v, "18_rythme_tab");
    let it = v.tracks[0].items[0].clone();
    let p = print::pdf(&it, v.tracks[0].head.lanes, &mut b.t);
    assert!(p.pages >= 1);
}

#[test]
fn le_chiffrage_qui_change_se_dessine_et_s_imprime() {
    // 4/4 deux mesures, 3/4 deux, 6/8 deux, puis 4/4 : des croches d'un
    // bout a l'autre.
    const MEL: [&[(usize, i32)]; 4] = [&[(3, 7)], &[(2, 8)], &[(2, 10)], &[(1, 12)]];
    let mut raw: Vec<Raw> = Vec::new();
    for m in 0..6 {
        for k in 0..8 {
            raw.push((m, k as f64 * 2.0, 2.0, MEL[k % 4], ""));
        }
    }
    let meter = cp_tab::meter::Meter::new(vec![
        (0.0, (4, 4)),
        (8.0, (3, 4)),
        (14.0, (6, 8)),
        (20.0, (4, 4)),
    ])
    .with_tempos(vec![(0.0, 112.0), (8.0, 96.0), (21.0, 140.0)]);
    let mut it = item("M", "Meter.wav", 0, 6, &raw);
    it.meter = Some(meter.clone());
    it.touch();
    let e = it.engraved().clone();
    assert_eq!(e.bars, vec![0, 16, 32, 44, 56, 68, 80, 96]);
    for m in 0..e.measures {
        let sum: i64 = e
            .signs
            .iter()
            .filter(|s| s.measure == m && s.voice == 1)
            .map(|s| s.dur)
            .sum();
        assert_eq!(sum, e.bar_len(m), "mesure {m}");
    }
    // L'ecran : les barres du projet, numerotees dans l'ordre.
    let mut v = arranger();
    v.meter = meter;
    v.tracks[0].items = vec![it.clone()];
    v.scroll = 0.0;
    let mut b = Bench::new(1600, 760);
    b.shot(&mut v, "14_chiffrages");
    let bars: Vec<(i64, f64)> = v.view_bars().iter().map(|b| (b.index, b.qn)).collect();
    assert!(bars.len() >= 6, "{bars:?}");
    assert_eq!(
        &bars[..6],
        &[
            (0, 0.0),
            (1, 4.0),
            (2, 8.0),
            (3, 11.0),
            (4, 14.0),
            (5, 17.0)
        ]
    );
    // Le papier : le nouveau chiffrage au debut de sa mesure.
    let lanes = Lanes([true, false, true, true]);
    let mut n = 0;
    let (measures, _) = print::render(&it, lanes, &mut b.t, &mut |s| {
        n += 1;
        if n == 1 {
            let mut top = Surface::new(s.w, 1300);
            top.px.copy_from_slice(&s.px[..(s.w * 1300) as usize]);
            let p = std::env::temp_dir().join("cp_tabview_14_print_chiffrages.png");
            std::fs::write(&p, png::encode(&top)).unwrap();
        }
    });
    assert_eq!(measures, 7);
}

#[test]
fn les_reprises_s_impriment() {
    // A A A B C D C D : A x3 et CD x2, ecrits une fois.
    const A: [&[(usize, i32)]; 4] = [&[(3, 0)], &[(3, 2)], &[(3, 4)], &[(2, 5)]];
    const B: [&[(usize, i32)]; 4] = [&[(2, 7)], &[(2, 5)], &[(3, 4)], &[(3, 2)]];
    const C: [&[(usize, i32)]; 4] = [&[(4, 0)], &[(4, 0)], &[(4, 2)], &[(4, 2)]];
    const D: [&[(usize, i32)]; 4] = [&[(4, 4)], &[(4, 4)], &[(4, 5)], &[(4, 5)]];
    let mut raw: Vec<Raw> = Vec::new();
    for (m, pat) in [A, A, A, B, C, D, C, D].into_iter().enumerate() {
        for k in 0..8 {
            raw.push((m, k as f64 * 2.0, 2.0, pat[k % 4], ""));
        }
    }
    let it = item("R", "Repeats.wav", 0, 8, &raw);
    let rep = print::with_repeats(&it);
    assert_eq!(rep.repeats.len(), 2);
    let mut b = Bench::new(10, 10);
    let lanes = Lanes([true, false, true, true]);
    let mut n = 0;
    let (measures, _) = print::render(&rep, lanes, &mut b.t, &mut |s| {
        n += 1;
        if n == 1 {
            let mut top = Surface::new(s.w, 900);
            top.px.copy_from_slice(&s.px[..(s.w * 900) as usize]);
            let p = std::env::temp_dir().join("cp_tabview_15_print_reprises.png");
            std::fs::write(&p, png::encode(&top)).unwrap();
        }
    });
    assert_eq!(measures, 4, "A, B, C, D");
}

#[test]
fn quatre_reprises_dans_un_systeme() {
    // A x2 | B x2 | C x2 | D x2 : chaque barre porte ses points de reprise ;
    // l'axe en avait 8 au plus, et les notes des dernieres mesures tombaient
    // hors de la page.
    const P: [[&[(usize, i32)]; 4]; 4] = [
        [&[(3, 0)], &[(3, 2)], &[(3, 4)], &[(2, 5)]],
        [&[(2, 7)], &[(2, 5)], &[(3, 4)], &[(3, 2)]],
        [&[(4, 0)], &[(4, 2)], &[(4, 4)], &[(4, 5)]],
        [&[(1, 3)], &[(1, 5)], &[(1, 7)], &[(1, 8)]],
    ];
    let mut raw: Vec<Raw> = Vec::new();
    for (m, k) in [0, 0, 1, 1, 2, 2, 3, 3].into_iter().enumerate() {
        for j in 0..8 {
            raw.push((m, j as f64 * 2.0, 2.0, P[k][j % 4], ""));
        }
    }
    let it = item("Q", "Quatre.wav", 0, 8, &raw);
    let rep = print::with_repeats(&it);
    assert!(rep.repeats.len() >= 3, "{:?}", rep.repeats);
    let mut b = Bench::new(10, 10);
    let lanes = Lanes([true, false, true, true]);
    let mut n = 0;
    let mut ink_cols: Vec<usize> = Vec::new();
    print::render(&rep, lanes, &mut b.t, &mut |s| {
        n += 1;
        if n == 1 {
            let mut top = Surface::new(s.w, 900);
            top.px.copy_from_slice(&s.px[..(s.w * 900) as usize]);
            std::fs::write(
                std::env::temp_dir().join("cp_tabview_16_quatre_reprises.png"),
                png::encode(&top),
            )
            .unwrap();
            // L'encre des notes de la tab, par quart de largeur de page.
            let w = s.w as usize;
            ink_cols = (0..4)
                .map(|q| {
                    (500..900)
                        .flat_map(|y| (w * q / 4 + 40..w * (q + 1) / 4 - 40).map(move |x| (x, y)))
                        .filter(|&(x, y)| (s.px[y * w + x] & 0xFF) < 100)
                        .count()
                })
                .collect();
        }
    });
    assert!(
        ink_cols.iter().all(|&c| c > 200),
        "chaque quart de la ligne a ses notes : {ink_cols:?}"
    );
}

/// Le jeu libre : chaque chiffre a la date de sa note (pas sur une grille),
/// et aucune barre de mesure dans la tablature.
#[test]
fn jeu_libre_chaque_note_a_sa_date_sans_barre() {
    use cp_tab::doc::TNote;
    let mut b = Bench::new(1600, 900);
    let mut v = arranger();
    v.rec.clear();
    let q0 = v.tracks[0].items[0].qn0;
    let note = |q: f64, string: usize, fret: i32| {
        let open = [40, 45, 50, 55, 59, 64][string];
        TNote {
            qn0: q0 + q,
            qn1: q0 + q + 0.4,
            pitch: open + fret,
            string,
            fret,
            vel: 96,
            ..Default::default()
        }
    };
    // Des dates hors de toute grille.
    let d = vec![note(0.13, 3, 5), note(0.71, 3, 7), note(1.93, 4, 3)];
    v.tracks[0].items[0].set_doc(d.clone());
    v.tracks[0].items[0].ghosts.clear();
    let tab_box = |v: &Arr, n: usize| {
        v.boxes
            .iter()
            .filter(|x| x.4 == Hit::Note { t: 0, i: 0, n })
            .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap())
            .map(|x| (x.0 + x.2 * 0.5, x.1 + x.3 * 0.5))
            .expect("la note dans la tab")
    };
    // Avec mesures : la premiere tombe sur sa double croche.
    b.draw(&mut v);
    let grid_x = tab_box(&v, 0).0;
    let (_, y_line) = tab_box(&v, 0);
    let w = b.s.w as usize;
    let bar_x = v.x_of(q0 + 4.0).round() as usize;
    let probe_y = (y_line + 5.5).round() as usize;
    let with_bar = b.s.px[probe_y * w + bar_x];
    assert!(v.toggle_free(0).is_some());
    b.shot(&mut v, "17_jeu_libre");
    for (n, nt) in d.iter().enumerate() {
        let x = tab_box(&v, n).0;
        let want = v.x_of(nt.qn0) + 5.0;
        assert!((x - want).abs() < 2.5, "note {n} : {x} au lieu de {want}");
    }
    assert!(
        (grid_x - tab_box(&v, 0).0).abs() > 3.0,
        "le mode mesures calait la note sur la grille"
    );
    // La barre de la mesure 2 a disparu : le fond, comme a cote.
    let free_px = b.s.px[probe_y * w + bar_x];
    let beside = b.s.px[probe_y * w + bar_x + 4];
    assert_ne!(with_bar, free_px, "la barre etait la avec mesures");
    assert_eq!(free_px, beside, "plus de barre en jeu libre");
    // La regle compte en secondes : toutes les guitares jouent libre.
    assert!(!v.all_free());
    assert!(v.toggle_free(1).is_some());
    assert!(v.all_free());
}

/// Le magnetisme du jeu libre : les attaques de l'audio, a 50 ms au plus.
#[test]
fn jeu_libre_le_magnetisme_vise_les_attaques() {
    let mut it = Item {
        bpm: 120.0,
        free: true,
        ..Item::default()
    };
    // 600 trames de 0,01 noire (5 ms a 120 BPM).
    it.frame_qn = (0..600).map(|f| f as f64 * 0.01).collect();
    it.onset = vec![0.0; 600];
    it.onset[100] = 0.9;
    // 10 ms apres : la meme attaque (la plus forte reste).
    it.onset[102] = 0.5;
    it.onset[300] = 0.4;
    // Sous le seuil des fantomes : rien.
    it.onset[400] = 0.2;
    it.refresh_attacks();
    assert_eq!(it.attacks.len(), 2, "{:?}", it.attacks);
    assert!((it.attacks[0] - 1.0).abs() < 1e-9);
    assert!((it.attacks[1] - 3.0).abs() < 1e-9);
    // 0,05 noire = 25 ms : calee ; 0,2 noire = 100 ms : laissee.
    assert!((it.snap(1.05) - 1.0).abs() < 1e-9);
    assert!((it.snap(2.0) - 2.0).abs() < 1e-9);
    // Avec mesures, la grille.
    it.free = false;
    assert!((it.snap(1.05) - 1.0).abs() < 1e-9);
    assert!((it.snap(1.2) - 1.25).abs() < 1e-9);
}

/// Le PDF d'un jeu libre : une ligne pleine passe a la ligne dans son
/// dernier silence ; les pages se font sans mesure.
#[test]
fn jeu_libre_le_pdf_va_a_la_ligne_dans_un_silence() {
    use cp_tab::doc::TNote;
    // 120 BPM : deux phrases de 12 notes (une tous les quarts de seconde),
    // 1,5 s de silence entre elles.
    let mut cols: Vec<(f64, Vec<usize>)> = Vec::new();
    let mut ends = Vec::new();
    for k in 0..24 {
        let q = if k < 12 {
            k as f64 * 0.5
        } else {
            5.5 + 0.4 + 3.0 + (k - 12) as f64 * 0.5
        };
        cols.push((q, vec![k]));
        ends.push(q + 0.4);
    }
    let lines = print::free_lines(&cols, &ends, 120.0, 2000.0);
    assert_eq!((lines[0].0, lines[0].1), (0, 12), "{lines:?}");
    assert_eq!(lines[1].0, 12);
    // Une prise libre entiere, en pages.
    let mut b = Bench::new(64, 64);
    let mut it = Item {
        name: "Ad lib.wav".into(),
        bpm: 120.0,
        free: true,
        ..Item::default()
    };
    let doc: Vec<TNote> = cols
        .iter()
        .map(|(q, _)| TNote {
            qn0: *q,
            qn1: q + 0.4,
            pitch: 64,
            string: 5,
            fret: 0,
            vel: 90,
            ..Default::default()
        })
        .collect();
    it.set_doc(doc);
    let mut pages = 0;
    let (measures, systems) =
        print::render(&it, Lanes([true, false, true, true]), &mut b.t, &mut |s| {
            pages += 1;
            if pages == 1 {
                std::fs::write(
                    std::env::temp_dir().join("cp_tabview_18_pdf_libre.png"),
                    png::encode(s),
                )
                .unwrap();
            }
        });
    assert_eq!(measures, 0);
    assert_eq!(systems, 2);
    assert_eq!(pages, 1);
}

/// L'onglet de la vue ancree : en bas a gauche, au pied des en-tetes des
/// pistes, sans place prise ; un glisser passe la main a REAPER, un clic
/// droit ouvre le menu de la vue.
#[test]
fn l_onglet_de_la_vue_ancree() {
    let mut b = Bench::new(1600, 900);
    let mut v = arranger();
    b.draw(&mut v);
    let before: Vec<_> = v.boxes.iter().map(|b| (b.0, b.1, b.2, b.3)).collect();
    v.dock.shown = true;
    b.draw(&mut v);
    let r = v
        .boxes
        .iter()
        .find(|b| b.4 == Hit::DockHandle)
        .expect("l'onglet");
    assert!(r.0 < 10.0 && r.1 + r.3 == 900.0 && r.3 >= 18.0 && r.2 < 120.0);
    // Rien d'autre n'a bouge.
    let after: Vec<_> = v
        .boxes
        .iter()
        .filter(|b| b.4 != Hit::DockHandle)
        .map(|b| (b.0, b.1, b.2, b.3))
        .collect();
    assert_eq!(before, after);
    let (x, y) = (r.0 + 10.0, r.1 + r.3 * 0.5);
    assert_eq!(v.hit(x, y), Hit::DockHandle);
    assert_eq!(v.pointer(x, y, Mods::default()), cp_ui::Pointer::ItemMove);
    let mods = Mods::default();
    let down = |v: &mut Arr, x: f32, y: f32, b: Button| {
        v.event(&Ev::Down {
            x,
            y,
            b,
            dbl: false,
            mods,
        })
    };
    assert!(down(&mut v, x, y, Button::Left).is_none());
    assert!(
        v.event(&Ev::Move {
            x: x + 2.0,
            y,
            mods
        })
        .is_none()
    );
    assert_eq!(
        v.event(&Ev::Move {
            x: x + 14.0,
            y: y + 8.0,
            mods
        }),
        Some(Act::DockGrab)
    );
    v.event(&Ev::Up {
        x: x + 14.0,
        y: y + 8.0,
        b: Button::Left,
        mods,
    });
    assert!(matches!(
        down(&mut v, x, y, Button::Right),
        Some(Act::ViewMenu { .. })
    ));
    b.shot(&mut v, "19_poignee");
}

/// Le lasso dans la tablature choisit des notes (pas des prises) ; un
/// glisser gauche les deplace ensemble ; Ctrl + clic en retire une ; Suppr
/// efface les choisies ; la palette du clic droit (celle de l'editeur) pose
/// un accord sur des cordes distinctes, et son apercu se dessine.
#[test]
fn le_lasso_des_notes_et_leur_glisser() {
    use cp_tab::doc::TNote;
    let mut b = Bench::new(1600, 900);
    let mut v = arranger();
    v.rec.clear();
    let q0 = v.tracks[0].items[0].qn0;
    let note = |q: f64, string: usize, fret: i32| {
        let open = [40, 45, 50, 55, 59, 64][string];
        TNote {
            qn0: q0 + q,
            qn1: q0 + q + 0.5,
            pitch: open + fret,
            string,
            fret,
            vel: 96,
            ..Default::default()
        }
    };
    let d = vec![
        note(0.0, 3, 5),
        note(1.0, 3, 7),
        note(2.0, 4, 3),
        note(6.0, 2, 2),
    ];
    v.tracks[0].items[0].set_doc(d);
    v.tracks[0].items[0].ghosts.clear();
    b.draw(&mut v);
    let none = Mods::default();
    let tab_box = |v: &Arr, n: usize| {
        v.boxes
            .iter()
            .filter(|x| x.4 == Hit::Note { t: 0, i: 0, n })
            .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap())
            .map(|x| (x.0 + x.2 * 0.5, x.1 + x.3 * 0.5))
            .expect("la note dans la tab")
    };
    let tab = v
        .rect_of(Hit::Item {
            t: 0,
            i: 0,
            lane: Lane::Tab,
        })
        .expect("la tab");
    let picked = v.tracks[0].items[0].picked;
    // Le lasso sur les trois premieres notes.
    let (xa, _) = tab_box(&v, 0);
    let (xc, _) = tab_box(&v, 2);
    v.event(&Ev::Down {
        x: xa - 8.0,
        y: tab.1 + 2.0,
        b: Button::Right,
        dbl: false,
        mods: none,
    });
    v.event(&Ev::Move {
        x: xc + 8.0,
        y: tab.1 + tab.3 - 2.0,
        mods: none,
    });
    b.shot(&mut v, "20_lasso_des_notes");
    let a = v.event(&Ev::Up {
        x: xc + 8.0,
        y: tab.1 + tab.3 - 2.0,
        b: Button::Right,
        mods: none,
    });
    assert_eq!(a, None);
    assert_eq!(
        v.tracks[0].items[0].picked, picked,
        "les prises ne changent pas"
    );
    assert_eq!(v.tracks[0].items[0].chosen(), vec![0, 1, 2]);
    assert!(v.palette.is_none());
    // Glissees ensemble d'une noire (la note saisie se cale).
    b.draw(&mut v);
    let (x, y) = tab_box(&v, 1);
    let ppq = v.lay.ppq;
    v.event(&Ev::Down {
        x,
        y,
        b: Button::Left,
        dbl: false,
        mods: none,
    });
    v.event(&Ev::Move {
        x: x + ppq,
        y,
        mods: none,
    });
    let a = v.event(&Ev::Up {
        x: x + ppq,
        y,
        b: Button::Left,
        mods: none,
    });
    assert_eq!(a, Some(Act::Edited { t: 0, i: 0 }));
    let it = &v.tracks[0].items[0];
    let starts: Vec<f64> = it.doc.iter().map(|n| n.qn0 - q0).collect();
    assert_eq!(starts, vec![1.0, 2.0, 3.0, 6.0]);
    assert_eq!(it.chosen(), vec![0, 1, 2]);
    assert!(it.doc[0].locked && !it.doc[3].locked);
    // Un simple clic sur une note choisie : elle seule reste choisie.
    b.draw(&mut v);
    let p = tab_box(&v, 2);
    v.event(&Ev::Down {
        x: p.0,
        y: p.1,
        b: Button::Left,
        dbl: false,
        mods: none,
    });
    v.event(&Ev::Up {
        x: p.0,
        y: p.1,
        b: Button::Left,
        mods: none,
    });
    assert_eq!(v.tracks[0].items[0].chosen(), vec![2]);
    // Ctrl + clic : en plus, puis en moins.
    let ctrl = Mods { ctrl: true, ..none };
    let p0 = tab_box(&v, 0);
    for _ in 0..2 {
        v.event(&Ev::Down {
            x: p0.0,
            y: p0.1,
            b: Button::Left,
            dbl: false,
            mods: ctrl,
        });
        v.event(&Ev::Up {
            x: p0.0,
            y: p0.1,
            b: Button::Left,
            mods: ctrl,
        });
    }
    assert_eq!(v.tracks[0].items[0].chosen(), vec![2]);
    v.event(&Ev::Down {
        x: p0.0,
        y: p0.1,
        b: Button::Left,
        dbl: false,
        mods: ctrl,
    });
    assert_eq!(v.tracks[0].items[0].chosen(), vec![0, 2]);
    // Suppr : les deux s'effacent, un pas d'annulation.
    let a = v.event(&Ev::Key {
        vk: vk::DELETE,
        mods: none,
        text: None,
    });
    assert_eq!(
        a,
        Some(Act::EditedItems {
            items: vec![(0, 0)],
            label: "CP Guitar Tab: delete notes"
        })
    );
    assert_eq!(v.tracks[0].items[0].doc.len(), 2);
    assert_eq!(v.tracks[0].items[0].suppressed.len(), 2);
    // La palette sur une note : l'accord majeur, des cordes distinctes.
    b.draw(&mut v);
    let p = tab_box(&v, 0);
    v.event(&Ev::Down {
        x: p.0,
        y: p.1,
        b: Button::Right,
        dbl: false,
        mods: none,
    });
    v.event(&Ev::Up {
        x: p.0,
        y: p.1,
        b: Button::Right,
        mods: none,
    });
    assert!(v.palette.is_some());
    assert_eq!(v.tracks[0].items[0].chosen(), vec![0]);
    b.draw(&mut v);
    let chords = cp_palette::Cat::TAB
        .iter()
        .position(|c| *c == cp_palette::Cat::Chord)
        .unwrap() as u8;
    let c = v
        .rect_of(Hit::PalCat(chords))
        .expect("le groupe des accords");
    v.event(&Ev::Down {
        x: c.0 + 4.0,
        y: c.1 + 4.0,
        b: Button::Left,
        dbl: false,
        mods: none,
    });
    b.draw(&mut v);
    let m = v.rect_of(Hit::PalOp(71)).expect("l'accord majeur");
    v.event(&Ev::Move {
        x: m.0 + 4.0,
        y: m.1 + 4.0,
        mods: none,
    });
    assert!(v.palette.as_ref().unwrap().preview.is_some(), "l'apercu");
    b.shot(&mut v, "21_palette_de_la_tab");
    let a = v.event(&Ev::Down {
        x: m.0 + 4.0,
        y: m.1 + 4.0,
        b: Button::Left,
        dbl: false,
        mods: none,
    });
    assert!(matches!(a, Some(Act::EditedItems { .. })), "{a:?}");
    assert!(v.palette.is_none());
    let it = &v.tracks[0].items[0];
    assert_eq!(it.doc.len(), 4);
    let q = it.doc[0].qn0;
    let mut strings: Vec<usize> = it
        .doc
        .iter()
        .filter(|n| (n.qn0 - q).abs() < 1e-9)
        .map(|n| n.string)
        .collect();
    strings.sort_unstable();
    strings.dedup();
    assert_eq!(strings.len(), 3);
    for n in &it.doc {
        assert_eq!(n.pitch, [40, 45, 50, 55, 59, 64][n.string] + n.fret);
    }
    assert_eq!(it.chosen().len(), 3);
}

/// Les cibles (en-tetes, prises, notes, panneau) se posent en dessinant : une
/// image partielle (un survol, une zone abimee) ne doit en perdre aucune.
/// Avant, une zone a redessiner qui ne touchait pas le panneau en retirait les
/// curseurs : apres un clic sur une prise, la souris filait vers un curseur
/// du panneau et le clic tombait dans le vide tant qu'une image entiere
/// n'etait pas passee (Cedric, 2026-11-29 : « je dois d'abord attendre un
/// moment avant que le curseur vise correctement les boutons et sliders »).
#[test]
fn les_cibles_ne_dependent_pas_de_la_zone_redessinee() {
    let (w, h) = (1600, 900);
    let mut b = Bench::new(w, h);
    let mut v = arranger();
    v.select(Some(Sel {
        t: 0,
        i: Some(0),
        n: None,
    }));
    b.draw(&mut v);
    let full = v.boxes.clone();
    assert!(
        full.iter().any(|x| matches!(x.4, Hit::Slider(_))),
        "le panneau montre ses curseurs"
    );
    assert!(full.iter().any(|x| matches!(x.4, Hit::Note { .. })));
    let l = v.lay;
    // Des zones a redessiner : dans le panneau, dans une piste, dans la barre,
    // et un pixel tout en bas a gauche.
    let zones = [
        (l.panel_x + 10.0, l.top + 40.0, 30.0, 20.0),
        (l.sx + 200.0, l.top + 120.0, 24.0, 24.0),
        (8.0, 4.0, 40.0, 20.0),
        (0.0, h as f32 - 1.0, 1.0, 1.0),
    ];
    for z in zones {
        let mut cv = Canvas::new(&mut b.s, &mut b.k);
        cv.push_clip(z.0, z.1, z.2, z.3);
        v.draw(&mut cv, &mut b.t, &mut b.icons, &b.th, w as f32, h as f32);
        let lost: Vec<_> = full.iter().filter(|x| !v.boxes.contains(x)).collect();
        assert!(lost.is_empty(), "zone {z:?} : cibles perdues {lost:?}");
        assert_eq!(v.boxes.len(), full.len(), "zone {z:?}");
    }
}

/// Le prix d'une image partielle (un survol dans le panneau) : la vue entiere
/// est parcourue pour poser ses cibles, seule la zone est peinte.
#[test]
#[ignore]
fn banc_survol_partiel() {
    let (w, h) = (2560, 1300);
    let mut b = Bench::new(w, h);
    let mut v = arranger();
    v.select(Some(Sel {
        t: 0,
        i: Some(0),
        n: None,
    }));
    b.draw(&mut v);
    let l = v.lay;
    for (name, z) in [
        ("panneau", (l.panel_x + 10.0, l.top + 40.0, 30.0, 20.0)),
        ("piste", (l.sx + 200.0, l.top + 120.0, 24.0, 24.0)),
    ] {
        let n = 200;
        let t0 = std::time::Instant::now();
        for _ in 0..n {
            let mut cv = Canvas::new(&mut b.s, &mut b.k);
            cv.push_clip(z.0, z.1, z.2, z.3);
            v.draw(&mut cv, &mut b.t, &mut b.icons, &b.th, w as f32, h as f32);
        }
        let ms = t0.elapsed().as_secs_f64() * 1000.0 / n as f64;
        println!("banc survol {name} : {ms:.3} ms");
    }
}

#[test]
fn le_nom_court_d_un_effet() {
    let f = |n: &str| TrackFx {
        name: n.into(),
        on: true,
        idx: 0,
    };
    assert_eq!(f("VST3: Amp Room (Vendor Inc)").short(), "Amp Room");
    assert_eq!(f("JS: CP Studio/eq").short(), "CP Studio/eq");
    assert_eq!(f("ReaComp").short(), "ReaComp");
    assert_eq!(f("Mon effet: version 2").short(), "Mon effet: version 2");
}

/// Les effets de la guitare dans le panneau, et les reglages par defaut :
/// retenus depuis un item, rendus a un autre, marques sous les curseurs.
#[test]
fn les_effets_et_les_reglages_par_defaut_du_panneau() {
    let (w, h) = (1600, 900);
    let mut b = Bench::new(w, h);
    let mut v = arranger();
    v.tracks[0].head.fx = vec![
        TrackFx {
            name: "VST3: Amp Room (Vendor)".into(),
            on: true,
            idx: 1,
        },
        TrackFx {
            name: "ReaVerbate".into(),
            on: false,
            idx: 2,
        },
    ];
    v.select(Some(Sel {
        t: 0,
        i: Some(0),
        n: None,
    }));
    b.shot(&mut v, "22_effets_et_defauts");
    let none = Mods::default();
    let click = |v: &mut Arr, hit: Hit| {
        let r = v.rect_of(hit).unwrap_or_else(|| panic!("{hit:?} montre"));
        v.event(&Ev::Down {
            x: r.0 + r.2 * 0.5,
            y: r.1 + r.3 * 0.5,
            b: Button::Left,
            dbl: false,
            mods: none,
        })
    };
    // Le bouton FX de l'en-tete : la chaine ; clic droit : son menu.
    assert_eq!(click(&mut v, Hit::Fx(0)), Some(Act::TrackFx { t: 0 }));
    let r = v.rect_of(Hit::Fx(0)).unwrap();
    let (fx, fy) = (r.0 + r.2 * 0.5, r.1 + r.3 * 0.5);
    let a = v.event(&Ev::Down {
        x: fx,
        y: fy,
        b: Button::Right,
        dbl: false,
        mods: none,
    });
    assert_eq!(a, Some(Act::FxBtnMenu { t: 0, x: fx, y: fy }));
    v.event(&Ev::Up {
        x: fx,
        y: fy,
        b: Button::Right,
        mods: none,
    });
    // Un effet : l'ouvrir, le couper (sa vraie place dans la chaine).
    assert_eq!(
        click(&mut v, Hit::FxRow(0)),
        Some(Act::FxOpen { t: 0, idx: 1 })
    );
    assert_eq!(
        click(&mut v, Hit::FxPower(1)),
        Some(Act::FxEnable {
            t: 0,
            idx: 2,
            on: true
        })
    );
    assert!(v.tracks[0].head.fx[1].on);
    assert_eq!(click(&mut v, Hit::FxAdd), Some(Act::FxAdd { t: 0 }));
    // Les defauts : d'usine, l'item les a ; on en change un, on retient.
    assert!(v.rect_of(Hit::LoadDefaults).is_none(), "deja les defauts");
    v.tracks[0].items[0].detect.onset = 0.3;
    v.mark();
    b.draw(&mut v);
    assert!(v.rect_of(Hit::LoadDefaults).is_some());
    let a = click(&mut v, Hit::SaveDefaults);
    let Some(Act::SetDefaults(d)) = a else {
        panic!("{a:?}")
    };
    assert_eq!(d.onset, 0.3);
    assert_eq!(v.defaults.onset, 0.3);
    // Un autre item revient a ces defauts.
    v.select(Some(Sel {
        t: 0,
        i: Some(1),
        n: None,
    }));
    b.draw(&mut v);
    assert_eq!(
        click(&mut v, Hit::LoadDefaults),
        Some(Act::Detect {
            t: 0,
            i: 1,
            range: None
        })
    );
    assert_eq!(v.tracks[0].items[1].detect.onset, 0.3);
}

/// Plusieurs notes choisies (au lasso, sans note retenue) : la fleche
/// change leur corde a toutes, en un pas ; la fleche de cote les deplace
/// toutes d'un pas de grille ; une case tapee les change toutes. Avant, les
/// fleches allaient a REAPER (pas de note retenue) ou ne touchaient qu'une
/// note (Cedric, 2026-11-29).
#[test]
fn les_touches_agissent_sur_toutes_les_notes_choisies() {
    let mut v = arranger();
    let none = Mods::default();
    v.select(None);
    // Trois notes de l'accord de Mi, une seule au-dessus de la corde la plus
    // aigue (elles peuvent toutes monter).
    let it = &v.tracks[0].items[0];
    let q = it.doc[0].qn0;
    let chord: Vec<usize> = (0..it.doc.len())
        .filter(|&n| (it.doc[n].qn0 - q).abs() < 1e-9 && it.doc[n].string >= 2)
        .take(3)
        .collect();
    assert_eq!(chord.len(), 3);
    for &n in &chord {
        v.choose(0, 0, n, Pick::Add);
    }
    assert!(v.wants_key(vk::UP, none));
    assert!(v.wants_key(vk::RIGHT, none));
    let before: Vec<(usize, i32)> = v.tracks[0].items[0]
        .chosen()
        .iter()
        .map(|&n| {
            let x = &v.tracks[0].items[0].doc[n];
            (x.string, x.pitch)
        })
        .collect();
    let key = |v: &mut Arr, k: u32| {
        v.event(&Ev::Key {
            vk: k,
            mods: Mods::default(),
            text: None,
        })
    };
    let a = key(&mut v, vk::DOWN);
    assert!(
        matches!(a, Some(Act::EditedItems { ref items, .. }) if items == &vec![(0, 0)]),
        "{a:?}"
    );
    let after: Vec<(usize, i32)> = v.tracks[0].items[0]
        .chosen()
        .iter()
        .map(|&n| {
            let x = &v.tracks[0].items[0].doc[n];
            (x.string, x.pitch)
        })
        .collect();
    assert_eq!(after.len(), 3, "toujours choisies");
    for (b, a) in before.iter().zip(&after) {
        assert_eq!(a.1, b.1, "meme hauteur");
        assert_eq!(a.0 + 1, b.0, "une corde plus grave");
    }
    // De cote : toutes d'un pas.
    let q0: Vec<f64> = v.tracks[0].items[0]
        .chosen()
        .iter()
        .map(|&n| v.tracks[0].items[0].doc[n].qn0)
        .collect();
    let a = key(&mut v, vk::RIGHT);
    assert!(matches!(a, Some(Act::EditedItems { .. })), "{a:?}");
    let mut q1: Vec<f64> = v.tracks[0].items[0]
        .chosen()
        .iter()
        .map(|&n| v.tracks[0].items[0].doc[n].qn0)
        .collect();
    q1.sort_by(f64::total_cmp);
    assert_eq!(q1.len(), 3);
    for (a, b) in q0.iter().zip(&q1) {
        assert!((b - a - 0.25).abs() < 1e-9, "{a} -> {b}");
    }
    // Une case : toutes la prennent, sur leur corde.
    let a = key(&mut v, 0x33);
    assert!(matches!(a, Some(Act::EditedItems { .. })), "{a:?}");
    let it = &v.tracks[0].items[0];
    let ch = it.chosen();
    assert_eq!(ch.len(), 3);
    assert!(ch.iter().all(|&n| it.doc[n].fret == 3));
}

/// Des prises choisies dans REAPER (ici leur MIDI) : en glisser une les
/// emmene toutes, du meme pas, en un geste.
#[test]
fn les_prises_choisies_glissent_ensemble() {
    let (w, h) = (1600, 900);
    let mut b = Bench::new(w, h);
    let mut v = arranger();
    v.tracks[0].items[0].picked = (false, true);
    v.tracks[0].items[1].picked = (false, true);
    v.tracks[1].items[0].picked = (false, true);
    b.draw(&mut v);
    let r = v
        .rect_of(Hit::Item {
            t: 0,
            i: 0,
            lane: Lane::Audio,
        })
        .expect("la prise");
    let (x, y) = (r.0 + r.2 * 0.5, r.1 + r.3 * 0.5);
    let none = Mods::default();
    let q0: Vec<f64> = [(0, 0), (0, 1), (1, 0)]
        .iter()
        .map(|&(t, i)| v.tracks[t].items[i].qn0)
        .collect();
    v.event(&Ev::Down {
        x,
        y,
        b: Button::Left,
        dbl: false,
        mods: none,
    });
    let dx = v.zoom * v.scale * 2.0;
    v.event(&Ev::Move {
        x: x + dx,
        y,
        mods: Mods {
            shift: true,
            ..none
        },
    });
    // Pendant le geste, les trois se dessinent a leur nouvelle place.
    assert_eq!(v.item_drags().len(), 3);
    b.draw(&mut v);
    let a = v.event(&Ev::Up {
        x: x + dx,
        y,
        b: Button::Left,
        mods: Mods {
            shift: true,
            ..none
        },
    });
    let Some(Act::MoveItems { moves }) = a else {
        panic!("{a:?}")
    };
    assert_eq!(moves.len(), 3);
    let d = moves[0].2 - q0[0];
    assert!((d - 2.0).abs() < 1e-6, "{d}");
    for (k, m) in moves.iter().enumerate() {
        assert!((m.2 - q0[k] - d).abs() < 1e-9, "{m:?}");
    }
    // Une prise non choisie glisse seule.
    v.tracks[0].items[0].picked = (false, false);
    assert!(v.drag_group(0, 0, q0[0] + 1.0).is_empty());
}

/// La guitare entiere en jeu libre s'exporte sans mesure.
#[test]
fn la_guitare_entiere_en_jeu_libre_s_exporte_sans_mesure() {
    let mut v = arranger();
    v.tracks[0].head.free = true;
    let it = print::whole_track(&v.tracks[0]).unwrap();
    assert!(it.free);
    let mut b = Bench::new(10, 10);
    let p = print::pdf(&it, v.tracks[0].head.lanes, &mut b.t);
    assert_eq!(p.measures, 0, "aucune mesure");
    v.tracks[0].head.free = false;
    let it = print::whole_track(&v.tracks[0]).unwrap();
    assert!(!it.free);
    assert!(print::pdf(&it, v.tracks[0].head.lanes, &mut b.t).measures > 0);
}

// ---------------------------------------------------------------------------
// Le mode Pages
// ---------------------------------------------------------------------------

/// Une guitare d'une seule longue prise : des accords et des croches qui
/// alternent (les mesures n'ont pas toutes la meme largeur).
fn long_track(bars: usize) -> Arr {
    const EM: &[(usize, i32)] = &[(6, 0), (5, 2), (4, 2), (3, 0), (2, 0), (1, 0)];
    const RUN: [&[(usize, i32)]; 4] = [&[(1, 0)], &[(1, 3)], &[(2, 1)], &[(3, 2)]];
    let mut raw: Vec<Raw> = Vec::new();
    for m in 0..bars {
        if m % 2 == 0 {
            for k in 0..4 {
                raw.push((m, k as f64 * 4.0, 4.0, EM, ""));
            }
        } else {
            for k in 0..8 {
                raw.push((m, k as f64 * 2.0, 2.0, RUN[k % 4], ""));
            }
        }
    }
    let mut v = arranger();
    v.tracks.truncate(1);
    v.tracks[0].items = vec![item("L", "Long", 0, bars, &raw)];
    // Sans reprises : la feuille a le temps des prises (le motif se
    // repete, il tiendrait sinon en deux mesures).
    v.tracks[0].head.page = page::PageSetup {
        repeats: false,
        ..page::PageSetup::default()
    };
    v.rec.clear();
    v.playhead = None;
    v
}

fn starts(l: &page::Layout) -> Vec<i64> {
    l.pages
        .iter()
        .flat_map(|p| p.systems.iter().map(|s| s.m0))
        .collect()
}

#[test]
fn la_mise_en_page_se_range_sur_une_ligne() {
    let mut p = page::PageSetup {
        letter: true,
        landscape: true,
        size: 1.2,
        per_line: 4,
        title: "Riff | 1 % = ok".into(),
        composer: "Moi".into(),
        ..page::PageSetup::default()
    };
    p.breaks.extend([4, 8]);
    p.joins.insert(5);
    p.page_breaks.insert(12);
    p.free_breaks = vec![1.5, 3.25];
    p.join_free(4.5);
    p.join_free(4.75);
    p.set_place(2.5, 0.25);
    p.set_place(1.0, 0.75);
    p.set_width(3, 1.4);
    p.set_space(4.0, -3.5);
    p.texts.push(page::PText {
        q: 2.0,
        dx: -3.5,
        dy: -20.0,
        text: "Intro ; let ring : 100% | ok".into(),
        boxed: true,
    });
    p.bar_numbers = false;
    let line = p.to_line();
    assert!(!line.contains('\n'));
    let back = page::PageSetup::from_line(&line, &page::PageSetup::default());
    assert_eq!(back, p);
    // Une ligne illisible garde la base.
    let base = page::PageSetup {
        repeats: false,
        ..page::PageSetup::default()
    };
    assert_eq!(page::PageSetup::from_line("rien", &base), base);
}

/// Le moteur : les coupes, les recollages, les mesures par ligne, les sauts
/// de page ; et le meme plan a la resolution de l'ecran et a celle du PDF.
#[test]
fn les_coupes_font_les_lignes_et_les_pages() {
    let v = long_track(24);
    let it = print::whole_track(&v.tracks[0]).unwrap();
    let mut b = Bench::new(10, 10);
    let base = page::PageSetup::default();
    let mut render =
        |s: &page::PageSetup, dpi: f32| print::render_with(&it, s, dpi, &mut b.t, &mut |_| {});
    let l0 = render(&base, 300.0);
    let s0 = starts(&l0);
    assert!(s0.len() >= 4, "{s0:?}");
    assert_eq!(
        starts(&render(&base, 60.0)),
        s0,
        "l'ecran coupe comme le PDF"
    );
    assert_eq!(starts(&render(&base, 133.0)), s0);
    // Une coupe au milieu de la premiere ligne.
    let first = l0.pages[0].systems[0].clone();
    assert!(first.m1 - first.m0 >= 2, "{first:?}");
    let mut s = base.clone();
    s.cut(first.m0 + 1);
    let s1 = starts(&render(&s, 300.0));
    assert!(s1.contains(&(first.m0 + 1)), "{s1:?}");
    assert!(render(&s, 300.0).pages[0].systems[1].manual);
    // La deuxieme ligne recollee a la premiere.
    let mut s = base.clone();
    s.join(s0[1]);
    assert!(!starts(&render(&s, 300.0)).contains(&s0[1]));
    // Deux mesures par ligne.
    let mut s = base.clone();
    s.per_line = 2;
    let l = render(&s, 300.0);
    let sys: Vec<&page::SysGeo> = l.pages.iter().flat_map(|p| p.systems.iter()).collect();
    assert!(sys.iter().all(|g| g.m1 - g.m0 == 2), "{:?}", starts(&l));
    // Un saut de page a la troisieme ligne.
    let mut s = base.clone();
    s.toggle_page(s0[2]);
    let l = render(&s, 300.0);
    assert_eq!(l.pages[1].systems[0].m0, s0[2]);
    assert!(l.pages[1].manual);
    // Ses barres : une par mesure, et la fin.
    let g = &l0.pages[0].systems[0];
    assert_eq!(g.bars.len() as i64, g.m1 - g.m0 + 1);
    assert!(g.x_of(g.pts[0].0).is_some());
    // Le MusicXML porte les memes coupes.
    let (lines, pages) = print::plan_breaks(&it, &s);
    assert_eq!(lines, starts(&l)[1..].to_vec());
    assert_eq!(pages, vec![s0[2]]);
    let xml = "<part>\n    <measure number=\"1\">\n    </measure>\n    <measure number=\"2\">\n    </measure>\n    <measure number=\"3\">\n    </measure>\n</part>\n";
    let out = cp_tab::score::with_breaks(xml, &[1], &[2]);
    assert!(
        out.contains("<measure number=\"2\">\n      <print new-system=\"yes\"/>"),
        "{out}"
    );
    assert!(
        out.contains("<measure number=\"3\">\n      <print new-page=\"yes\"/>"),
        "{out}"
    );
}

/// Un clic (bouger, appuyer, lacher) sur le mode Pages : ce qu'il demande.
fn pclick(v: &mut Arr, x: f32, y: f32, b: Button, mods: Mods, dbl: bool) -> Option<Act> {
    v.event(&Ev::Move { x, y, mods });
    let a = v.event(&Ev::Down { x, y, b, dbl, mods });
    let u = v.event(&Ev::Up { x, y, b, mods });
    a.or(u)
}

/// Un glisser de `from` a `to` en quelques pas : ce que le lacher demande.
fn pdrag(v: &mut Arr, b: Button, from: (f32, f32), to: (f32, f32), mods: Mods) -> Option<Act> {
    v.event(&Ev::Move {
        x: from.0,
        y: from.1,
        mods,
    });
    v.event(&Ev::Down {
        x: from.0,
        y: from.1,
        b,
        dbl: false,
        mods,
    });
    for k in 1..=4 {
        let f = k as f32 / 4.0;
        v.event(&Ev::Move {
            x: from.0 + (to.0 - from.0) * f,
            y: from.1 + (to.1 - from.1) * f,
            mods,
        });
    }
    v.event(&Ev::Up {
        x: to.0,
        y: to.1,
        b,
        mods,
    })
}

/// La premiere feuille a l'ecran, ses systemes, ses notes.
fn sheet_geo(v: &Arr) -> ((f32, f32, f32, f32), Vec<page::SysGeo>, Vec<page::NoteBox>) {
    let pg = v.pages.as_ref().unwrap();
    let c = pg.cache.as_ref().expect("les feuilles rendues");
    (
        pg.rects[0],
        c.lay.pages[0].systems.clone(),
        c.lay.pages[0].notes.clone(),
    )
}

/// Un point de la ligne `k` de la premiere feuille hors des notes (a
/// l'ecran) : la tete de lecture s'y pose.
fn line_spot(v: &Arr, k: usize) -> (f32, f32) {
    let (r, sys, _) = sheet_geo(v);
    let g = &sys[k];
    let y = r.1 + g.top - 6.0;
    let mut x = r.0 + g.x0 + (g.x1 - g.x0) * 0.3;
    while x < r.0 + g.x1 {
        if matches!(v.pages_hit(x, y), pages::PHit::Line { .. }) {
            return (x, y);
        }
        x += 2.0;
    }
    panic!("aucun point libre sur la ligne {k}");
}

/// La note de la feuille (a l'ecran) d'une colonne de la ligne `k`.
fn note_at_col(v: &Arr, k: usize, j: usize) -> ((f32, f32), (i64, i32)) {
    let (r, sys, notes) = sheet_geo(v);
    let q = sys[k].cols[j].0;
    let d = |key: &(i64, i32)| (key.0 as f64 / 960.0 - q).abs();
    let (b, key) = notes
        .iter()
        .filter(|(b, _)| b.1 > sys[k].top - 60.0 && b.1 < sys[k].bot + 20.0)
        .min_by(|a, b| d(&a.1).total_cmp(&d(&b.1)))
        .copied()
        .filter(|n| d(&n.1) < 0.05)
        .expect("une note de la colonne");
    ((r.0 + b.0 + b.2 * 0.5, r.1 + b.1 + b.3 * 0.5), key)
}

/// Le mode Pages en mesures, a la souris et au clavier : la barre l'ouvre ;
/// un clic choisit une note, ailleurs il pose la tete de lecture ; le clic
/// droit ouvre le menu (la coupe y est) ; la marque d'une coupe se clique
/// pour la retirer ; Entree coupe avant la note choisie ; une barre se
/// tire ; la poignee passe une mesure a la ligne suivante ; le lasso
/// choisit ; un double-clic ramene aux pistes.
#[test]
fn le_mode_pages_se_met_en_page_a_la_souris() {
    let (w, h) = (1600, 1000);
    let mut b = Bench::new(w, h);
    let mut v = long_track(24);
    let none = Mods::default();
    let ctrl = Mods {
        ctrl: true,
        ..Mods::default()
    };
    b.draw(&mut v);
    let r = v.rect_of(Hit::ViewPages).expect("le bouton Pages");
    pclick(
        &mut v,
        r.0 + r.2 * 0.5,
        r.1 + r.3 * 0.5,
        Button::Left,
        none,
        false,
    );
    assert!(v.pages_on());
    b.draw(&mut v);
    b.shot(&mut v, "23_pages");
    let (r, sys, _) = sheet_geo(&v);
    let g = sys[0].clone();
    assert!(g.m1 - g.m0 >= 3, "{g:?}");
    assert_eq!(g.bar_q.len(), g.bars.len());
    assert_eq!(g.areas.len() + 1, g.bars.len());
    assert!(!g.cols.is_empty());
    // Survoler la deuxieme barre : elle se vise (elle se tire).
    let (bx, by) = (r.0 + g.bars[1], r.1 + (g.top + g.bot) * 0.5);
    v.event(&Ev::Move {
        x: bx,
        y: by,
        mods: none,
    });
    assert_eq!(
        v.pages.as_ref().unwrap().hover,
        pages::PHit::Bar {
            p: 0,
            k: 0,
            m: g.m0 + 1
        }
    );
    // Un clic sur une note : choisie, sur la feuille et dans sa prise.
    let j2 = g
        .cols
        .iter()
        .position(|c| c.0 >= g.bar_q[1] + 0.1)
        .expect("une colonne de la 2e mesure");
    let ((nx, ny), key) = note_at_col(&v, 0, j2);
    assert_eq!(pclick(&mut v, nx, ny, Button::Left, none, false), None);
    assert!(v.pages_chosen().contains(&key));
    assert!(v.tracks[0].items[0].sel_notes.contains(&key));
    b.draw(&mut v);
    b.shot(&mut v, "24_pages_choisie");
    // Ailleurs sur la ligne : la tete de lecture y va, plus rien de choisi.
    let (ex, ey) = line_spot(&v, 0);
    let a = pclick(&mut v, ex, ey, Button::Left, none, false);
    assert!(matches!(a, Some(Act::Seek(q)) if q > g.bar_q[0]), "{a:?}");
    assert!(v.pages_chosen().is_empty());
    assert!(v.tracks[0].items[0].sel_notes.is_empty());
    // Le clic droit sur la deuxieme barre : le menu ; « Break line here ».
    let a = pclick(&mut v, bx, by, Button::Right, none, false);
    let Some(Act::PageMenu { spot, .. }) = a else {
        panic!("{a:?}")
    };
    assert_eq!(spot.m, g.m0 + 1);
    let menu = v.pages_menu(&spot);
    assert!(menu.iter().flatten().any(|l| l.id == 1 && l.enabled));
    assert!(menu.iter().flatten().any(|l| l.id == 7));
    assert_eq!(
        v.pages_menu_pick(&spot, 1, bx, by),
        Some(Act::PageDone { t: 0 })
    );
    assert!(v.tracks[0].head.page.breaks.contains(&(g.m0 + 1)));
    b.draw(&mut v);
    let (_, sys, _) = sheet_geo(&v);
    assert_eq!(
        sys[0].m1,
        g.m0 + 1,
        "la premiere ligne n'a plus qu'une mesure"
    );
    assert!(sys[1].manual);
    // Sa marque, dans la marge de la ligne coupee : un clic la retire.
    let mk = v.break_mark_rect(0, 1).expect("la marque de la coupe");
    let a = pclick(
        &mut v,
        mk.0 + mk.2 * 0.5,
        mk.1 + mk.3 * 0.5,
        Button::Left,
        none,
        false,
    );
    assert_eq!(a, Some(Act::PageDone { t: 0 }));
    assert!(!v.tracks[0].head.page.has_layout());
    b.draw(&mut v);
    // Entree : la ligne s'ouvre a la mesure de la note choisie.
    let (_, sys, _) = sheet_geo(&v);
    assert_eq!(sys[0].m1, g.m1);
    let ((nx, ny), _) = note_at_col(&v, 0, j2);
    pclick(&mut v, nx, ny, Button::Left, none, false);
    assert!(v.wants_key(vk::RETURN, none));
    let a = v.event(&Ev::Key {
        vk: vk::RETURN,
        mods: none,
        text: None,
    });
    assert_eq!(a, Some(Act::PageDone { t: 0 }));
    assert!(v.tracks[0].head.page.breaks.contains(&(g.m0 + 1)));
    v.tracks[0].head.page.clear_layout();
    b.draw(&mut v);
    // Une barre tiree vers la droite : la mesure d'avant s'elargit, la
    // ligne garde sa longueur.
    let (r, sys, _) = sheet_geo(&v);
    let g = sys[0].clone();
    let (bx, by) = (r.0 + g.bars[1], r.1 + (g.top + g.bot) * 0.5);
    let a = pdrag(&mut v, Button::Left, (bx, by), (bx + 30.0, by), none);
    assert_eq!(a, Some(Act::PageDone { t: 0 }));
    b.draw(&mut v);
    let (_, sys, _) = sheet_geo(&v);
    assert!(
        (sys[0].bars[1] - (g.bars[1] + 30.0)).abs() < 1.5,
        "{} -> {}",
        g.bars[1],
        sys[0].bars[1]
    );
    assert!(
        (sys[0].bars[2] - g.bars[2]).abs() < 1.5,
        "la barre suivante ne bouge pas"
    );
    assert!((sys[0].x1 - g.x1).abs() < 1.0);
    assert_eq!(sys[0].m1, g.m1, "les lignes ne changent pas");
    v.tracks[0].head.page.clear_layout();
    b.draw(&mut v);
    // La poignee tiree vers la gauche : la derniere mesure descend.
    let (_, sys, _) = sheet_geo(&v);
    let g = sys[0].clone();
    let n0 = g.m1 - g.m0;
    let gr = v.grip_rect(0, 0).expect("la poignee");
    let (gx, gy) = (gr.0 + gr.2 * 0.5, gr.1 + gr.3 * 0.5);
    v.event(&Ev::Move {
        x: gx,
        y: gy,
        mods: none,
    });
    assert!(matches!(
        v.pages.as_ref().unwrap().hover,
        pages::PHit::Grip { .. }
    ));
    let last_w = g.bars[g.bars.len() - 1] - g.bars[g.bars.len() - 2];
    let a = pdrag(
        &mut v,
        Button::Left,
        (gx, gy),
        (gx - last_w * 0.7, gy),
        none,
    );
    assert_eq!(a, Some(Act::PageDone { t: 0 }));
    b.draw(&mut v);
    let (_, sys, _) = sheet_geo(&v);
    assert_eq!(sys[0].m1 - sys[0].m0, n0 - 1, "une mesure de moins");
    v.tracks[0].head.page.clear_layout();
    b.draw(&mut v);
    // Le lasso (clic droit glisse) sur la premiere mesure : ses notes.
    let (r, sys, notes) = sheet_geo(&v);
    let g = sys[0].clone();
    let in_bar0: Vec<(i64, i32)> = notes
        .iter()
        .filter(|(b, _)| b.0 > g.bars[0] && b.0 + b.2 < g.bars[1] && b.1 < g.bot + 40.0)
        .map(|n| n.1)
        .collect();
    assert!(!in_bar0.is_empty());
    let a = pdrag(
        &mut v,
        Button::Right,
        (r.0 + g.bars[0] + 2.0, r.1 + g.top - 40.0),
        (r.0 + g.bars[1] - 2.0, r.1 + g.bot + 8.0),
        none,
    );
    assert_eq!(a, None, "un lasso n'ouvre pas le menu");
    let chosen = v.pages_chosen();
    for k in &in_bar0 {
        assert!(chosen.contains(k), "{k:?}");
    }
    assert!(v.pages.as_ref().unwrap().lasso.is_none());
    // Ctrl+clic : une note de plus, une de moins.
    let ((nx, ny), key) = note_at_col(&v, 0, j2);
    pclick(&mut v, nx, ny, Button::Left, ctrl, false);
    assert!(v.pages_chosen().contains(&key));
    pclick(&mut v, nx, ny, Button::Left, ctrl, false);
    assert!(!v.pages_chosen().contains(&key));
    // Un double-clic sur une note : retour aux pistes, la note choisie.
    let ((nx, ny), key) = note_at_col(&v, 0, 2);
    pclick(&mut v, nx, ny, Button::Left, none, true);
    assert!(!v.pages_on());
    let s = v.sel.expect("une note choisie");
    let it = &v.tracks[0].items[s.i.unwrap()];
    assert_eq!(it.doc[s.n.unwrap()].key(), key);
}

/// Placer les notes, en mesures : glissees, elles changent de place dans
/// leur mesure (leurs voisines restent), jamais de temps ; le PDF les met
/// au meme endroit de la mesure ; les fleches les poussent ; G les serre
/// en paquet ; le menu les remet a leur place.
#[test]
fn les_notes_choisies_se_placent_sans_changer_de_temps() {
    let (w, h) = (1600, 1000);
    let mut b = Bench::new(w, h);
    let mut v = long_track(12);
    let none = Mods::default();
    v.set_pages(Some(0));
    b.draw(&mut v);
    let times: Vec<(f64, f64)> = v.tracks[0].items[0]
        .doc
        .iter()
        .map(|n| (n.qn0, n.qn1))
        .collect();
    let (_, sys, _) = sheet_geo(&v);
    let g = sys[0].clone();
    // La 2e mesure a huit colonnes : la 3e glisse de 5 pixels.
    let cols1: Vec<usize> = (0..g.cols.len())
        .filter(|&j| g.cols[j].0 >= g.bar_q[1] - 1e-9 && g.cols[j].0 < g.bar_q[2] - 1e-9)
        .collect();
    assert!(cols1.len() >= 6, "{cols1:?}");
    let j = cols1[2];
    let ((nx, ny), _) = note_at_col(&v, 0, j);
    let a = pdrag(&mut v, Button::Left, (nx, ny), (nx + 5.0, ny), none);
    assert_eq!(a, Some(Act::PageDone { t: 0 }));
    b.draw(&mut v);
    b.shot(&mut v, "26_pages_placee");
    let (_, sys, _) = sheet_geo(&v);
    let g2 = sys[0].clone();
    assert!(
        (g2.cols[j].1 - (g.cols[j].1 + 5.0)).abs() < 0.8,
        "{} -> {}",
        g.cols[j].1,
        g2.cols[j].1
    );
    for &jj in &cols1 {
        if jj != j {
            assert!(
                (g2.cols[jj].1 - g.cols[jj].1).abs() < 0.8,
                "la colonne {jj} a bouge"
            );
        }
    }
    assert_eq!(g2.bars, g.bars, "les barres restent");
    let after: Vec<(f64, f64)> = v.tracks[0].items[0]
        .doc
        .iter()
        .map(|n| (n.qn0, n.qn1))
        .collect();
    assert_eq!(after, times, "le temps ne change pas");
    // Le PDF : la meme place dans la mesure.
    let it = print::whole_track(&v.tracks[0]).unwrap();
    let setup = v.tracks[0].head.page.clone();
    let l300 = print::render_with(&it, &setup, 300.0, &mut b.t, &mut |_| {});
    let p300 = &l300.pages[0].systems[0];
    let u = |sg: &page::SysGeo, j: usize| {
        let (_, a0, a1) = sg.area_of(sg.cols[j].0).unwrap();
        (sg.cols[j].1 - a0) / (a1 - a0)
    };
    assert!(
        (u(p300, j) - u(&g2, j)).abs() < 0.01,
        "{} {}",
        u(p300, j),
        u(&g2, j)
    );
    // Glissee trop loin : elle s'arrete avant sa voisine.
    let ((nx, ny), _) = note_at_col(&v, 0, j);
    pdrag(&mut v, Button::Left, (nx, ny), (nx + 400.0, ny), none);
    b.draw(&mut v);
    let (_, sys, _) = sheet_geo(&v);
    assert!(
        sys[0].cols[j].1 < sys[0].cols[cols1[3]].1,
        "jamais au-dela de sa voisine"
    );
    // Les fleches : un millimetre.
    let (pxmm, _) = v.pages_px().unwrap();
    let x0 = sys[0].cols[cols1[1]].1;
    let ((nx, ny), _) = note_at_col(&v, 0, cols1[1]);
    pclick(&mut v, nx, ny, Button::Left, none, false);
    let a = v.event(&Ev::Key {
        vk: vk::LEFT,
        mods: none,
        text: None,
    });
    assert_eq!(a, Some(Act::PageDone { t: 0 }));
    b.draw(&mut v);
    let (_, sys, _) = sheet_geo(&v);
    assert!(
        (sys[0].cols[cols1[1]].1 - (x0 - pxmm)).abs() < 0.8,
        "{x0} -> {}",
        sys[0].cols[cols1[1]].1
    );
    // G : trois colonnes voisines serrees en paquet.
    v.tracks[0].head.page.clear_layout();
    b.draw(&mut v);
    let mods_add = Mods {
        shift: true,
        ..Mods::default()
    };
    for (n, &jj) in cols1[3..6].iter().enumerate() {
        let ((nx, ny), _) = note_at_col(&v, 0, jj);
        pclick(
            &mut v,
            nx,
            ny,
            Button::Left,
            if n == 0 { none } else { mods_add },
            false,
        );
    }
    assert_eq!(v.chosen_cols().len(), 3);
    let a = v.event(&Ev::Key {
        vk: 0x47,
        mods: none,
        text: None,
    });
    assert_eq!(a, Some(Act::PageDone { t: 0 }));
    b.draw(&mut v);
    b.shot(&mut v, "27_pages_paquet");
    let (_, sys, _) = sheet_geo(&v);
    let (_, k) = v.pages_px().unwrap();
    let c = &sys[0].cols;
    for w in cols1[3..6].windows(2) {
        let d = c[w[1]].1 - c[w[0]].1;
        assert!((d - 14.0 * k).abs() < 0.8, "un paquet serre : {d}");
    }
    // Le menu : les notes choisies reprennent leur place.
    let (mx, my) = nx_of(&v, cols1[4]);
    let a = pclick(&mut v, mx, my, Button::Right, none, false);
    let Some(Act::PageMenu { spot, .. }) = a else {
        panic!("{a:?}")
    };
    assert_eq!(
        v.pages_menu_pick(&spot, 6, 0.0, 0.0),
        Some(Act::PageDone { t: 0 })
    );
    assert!(
        v.tracks[0]
            .head
            .page
            .places
            .iter()
            .all(|p| p.0 < spot.q0 - 1e-9 || p.0 >= spot.q1 - 1e-9)
    );
}

/// L'ecran de la note d'une colonne de la premiere ligne.
fn nx_of(v: &Arr, j: usize) -> (f32, f32) {
    note_at_col(v, 0, j).0
}

/// En jeu libre : Entree coupe avant la note choisie ; une note glissee
/// change de place dans sa ligne ; un texte se pose par le menu, se
/// deplace ; la poignee d'air donne de l'air a une ligne.
#[test]
fn en_jeu_libre_la_mise_en_page_se_fait_a_la_main() {
    let (w, h) = (1600, 1000);
    let mut b = Bench::new(w, h);
    let mut v = long_track(8);
    v.tracks[0].head.free = true;
    for it in &mut v.tracks[0].items {
        it.free = true;
    }
    let none = Mods::default();
    v.set_pages(Some(0));
    b.draw(&mut v);
    let c = v.pages.as_ref().unwrap().cache.as_ref().unwrap();
    assert!(c.lay.free);
    let (_, sys, _) = sheet_geo(&v);
    let g = sys[0].clone();
    assert!(g.cols.len() >= 8);
    assert_eq!(g.areas.len(), 1);
    // Une note glissee de 12 pixels : ses voisines restent.
    let ((nx, ny), _) = note_at_col(&v, 0, 4);
    let a = pdrag(&mut v, Button::Left, (nx, ny), (nx + 12.0, ny), none);
    assert_eq!(a, Some(Act::PageDone { t: 0 }));
    b.draw(&mut v);
    let (_, sys, _) = sheet_geo(&v);
    assert!((sys[0].cols[4].1 - (g.cols[4].1 + 12.0)).abs() < 0.8);
    assert!((sys[0].cols[3].1 - g.cols[3].1).abs() < 0.8);
    assert!((sys[0].cols[5].1 - g.cols[5].1).abs() < 0.8);
    // Entree avec la 6e colonne choisie : la ligne suivante s'ouvre sur
    // elle.
    let q6 = g.cols[6].0;
    let ((nx, ny), _) = note_at_col(&v, 0, 6);
    pclick(&mut v, nx, ny, Button::Left, none, false);
    let a = v.event(&Ev::Key {
        vk: vk::RETURN,
        mods: none,
        text: None,
    });
    assert_eq!(a, Some(Act::PageDone { t: 0 }));
    assert_eq!(v.tracks[0].head.page.free_breaks, vec![page::free_q(q6)]);
    b.draw(&mut v);
    let (_, sys, _) = sheet_geo(&v);
    assert!((sys[1].cols[0].0 - q6).abs() < 1e-6);
    assert!(sys[1].manual);
    // Ce qui passe a la ligne reprend la place du moteur : la ligne
    // suivante commence au debut de la portee.
    assert!(
        (sys[1].cols[0].1 - sys[1].areas[0].0).abs() < 1.0,
        "{:?}",
        sys[1].cols
    );
    // La colonne placee a la main avant la coupe garde sa place.
    assert!((sys[0].cols[4].1 - (g.cols[4].1 + 12.0)).abs() < 0.8);
    // Un texte par le menu, au clic droit.
    let (ex, ey) = line_spot(&v, 1);
    let a = pclick(&mut v, ex, ey - 20.0, Button::Right, none, false);
    let Some(Act::PageMenu { spot, x, y, .. }) = a else {
        panic!("{a:?}")
    };
    let a = v.pages_menu_pick(&spot, 7, x, y);
    assert!(matches!(a, Some(Act::PageLabel { i: None, .. })), "{a:?}");
    assert_eq!(
        v.pages_set_text(0, None, &spot, "let ring"),
        Some(Act::PageDone { t: 0 })
    );
    b.draw(&mut v);
    b.shot(&mut v, "25_pages_libre");
    let pg = v.pages.as_ref().unwrap();
    let (r, _, _) = sheet_geo(&v);
    let texts = &pg.cache.as_ref().unwrap().lay.pages[0].texts;
    assert_eq!(texts.len(), 1);
    let tb = texts[0].0;
    assert!(
        (r.0 + tb.0 - ex).abs() < 3.0 && (r.1 + tb.1 - (ey - 20.0)).abs() < 3.0,
        "le texte ou le clic l'a pose : {tb:?} {ex} {ey}"
    );
    // Il se deplace.
    let (tx, ty) = (r.0 + tb.0 + tb.2 * 0.5, r.1 + tb.1 + tb.3 * 0.5);
    let a = pdrag(&mut v, Button::Left, (tx, ty), (tx + 20.0, ty + 10.0), none);
    assert_eq!(a, Some(Act::PageDone { t: 0 }));
    b.draw(&mut v);
    let pg = v.pages.as_ref().unwrap();
    let tb2 = pg.cache.as_ref().unwrap().lay.pages[0].texts[0].0;
    assert!((tb2.0 - (tb.0 + 20.0)).abs() < 1.5 && (tb2.1 - (tb.1 + 10.0)).abs() < 1.5);
    // Suppr l'efface (il est choisi).
    assert!(v.wants_key(vk::DELETE, none));
    let a = v.event(&Ev::Key {
        vk: vk::DELETE,
        mods: none,
        text: None,
    });
    assert_eq!(a, Some(Act::PageDone { t: 0 }));
    assert!(v.tracks[0].head.page.texts.is_empty());
    b.draw(&mut v);
    // L'air au-dessus de la deuxieme ligne : sa poignee tiree vers le bas.
    let (_, sys, _) = sheet_geo(&v);
    let top1 = sys[1].top;
    let sr = v.space_rect(0, 1).expect("la poignee d'air");
    let (sx, sy) = (sr.0 + sr.2 * 0.5, sr.1 + sr.3 * 0.5);
    v.event(&Ev::Move {
        x: sx,
        y: sy,
        mods: none,
    });
    assert!(matches!(
        v.pages.as_ref().unwrap().hover,
        pages::PHit::Space { k: 1, .. }
    ));
    let a = pdrag(&mut v, Button::Left, (sx, sy), (sx, sy + 24.0), none);
    assert_eq!(a, Some(Act::PageDone { t: 0 }));
    let (pxmm, _) = v.pages_px().unwrap();
    let mm = v.tracks[0].head.page.space_of(sys[1].key);
    assert!((mm - 24.0 / pxmm).abs() < 0.6, "{mm}");
    b.draw(&mut v);
    let (_, sys, _) = sheet_geo(&v);
    assert!(
        (sys[1].top - (top1 + mm * pxmm)).abs() < 1.5,
        "{top1} -> {}",
        sys[1].top
    );
}

/// Le placement d'une ligne de jeu libre : les places posees a la main
/// tiennent, les colonnes libres entre elles gardent leurs proportions, une
/// place qui croiserait la precedente est oubliee.
#[test]
fn les_places_a_la_main_se_rangent_dans_leur_ligne() {
    let base = [0.0, 10.0, 20.0, 30.0, 40.0];
    let none = [None; 5];
    assert_eq!(print::place_cols(&base, &none, 0.0, 100.0), base.to_vec());
    // La 3e a 30 : la 2e se range entre la 1re et elle, la 4e et la 5e
    // gardent leurs ecarts (la derniere reste a sa place).
    let pin = [None, None, Some(30.0), None, None];
    let x = print::place_cols(&base, &pin, 0.0, 100.0);
    assert_eq!(x[0], 0.0);
    assert!((x[1] - 15.0).abs() < 1e-4);
    assert_eq!(x[2], 30.0);
    assert!((x[3] - 35.0).abs() < 1e-4, "{x:?}");
    assert_eq!(x[4], 40.0);
    // Une place qui croiserait la precedente : oubliee.
    let pin = [None, Some(30.0), Some(20.0), None, None];
    let x = print::place_cols(&base, &pin, 0.0, 100.0);
    assert_eq!(x[1], 30.0);
    assert!(x[2] > x[1] && x[3] > x[2] && x[4] > x[3], "{x:?}");
}

/// Pendant un geste sur la feuille, seules les feuilles a l'ecran se
/// refont (le geste reste fluide sur un long morceau) ; toutes se refont
/// quand il finit.
#[test]
fn un_geste_ne_refait_que_les_feuilles_a_l_ecran() {
    let mut b = Bench::new(1600, 1000);
    let mut v = long_track(48);
    let none = Mods::default();
    v.set_pages(Some(0));
    b.draw(&mut v);
    let n = v
        .pages
        .as_ref()
        .unwrap()
        .cache
        .as_ref()
        .unwrap()
        .surfs
        .len();
    assert!(n >= 3, "{n} feuilles");
    let ((nx, ny), _) = note_at_col(&v, 0, 5);
    v.event(&Ev::Move {
        x: nx,
        y: ny,
        mods: none,
    });
    v.event(&Ev::Down {
        x: nx,
        y: ny,
        b: Button::Left,
        dbl: false,
        mods: none,
    });
    v.event(&Ev::Move {
        x: nx + 4.0,
        y: ny,
        mods: none,
    });
    b.draw(&mut v);
    let c = v.pages.as_ref().unwrap().cache.as_ref().unwrap();
    assert!(c.partial, "pendant le geste : en partie");
    assert_eq!(c.surfs.len(), n);
    assert!(
        !c.lay.pages[n - 1].systems.is_empty(),
        "la derniere garde sa geometrie"
    );
    v.event(&Ev::Up {
        x: nx + 4.0,
        y: ny,
        b: Button::Left,
        mods: none,
    });
    b.draw(&mut v);
    let c = v.pages.as_ref().unwrap().cache.as_ref().unwrap();
    assert!(!c.partial, "le geste fini : toutes refaites");
}

/// Un jeu libre fait de phrases : dix croches, puis trois temps de
/// silence. Chaque ligne y tient une phrase et finit dans le vide (le cas
/// de Cedric, 2026-11-29).
fn phrases_track(n: usize) -> Arr {
    const RUN: [&[(usize, i32)]; 5] = [&[(1, 3)], &[(1, 5)], &[(2, 3)], &[(2, 5)], &[(3, 2)]];
    let mut raw: Vec<Raw> = Vec::new();
    for ph in 0..n {
        for k in 0..10 {
            raw.push((ph * 2, k as f64 * 2.0, 2.0, RUN[k % 5], ""));
        }
    }
    let mut v = arranger();
    v.tracks.truncate(1);
    let mut it = item("P", "Phrases", 0, n * 2, &raw);
    it.free = true;
    v.tracks[0].items = vec![it];
    v.tracks[0].head.free = true;
    v.tracks[0].head.page = page::PageSetup {
        repeats: false,
        ..page::PageSetup::default()
    };
    v.rec.clear();
    v.playhead = None;
    v
}

/// Les lignes de toutes les feuilles : (premiere colonne, colonnes (q, x)).
fn all_lines(v: &Arr) -> Vec<Vec<(f64, f32)>> {
    let c = v.pages.as_ref().unwrap().cache.as_ref().unwrap();
    c.lay
        .pages
        .iter()
        .flat_map(|p| p.systems.iter().map(|s| s.cols.clone()))
        .collect()
}

/// Le moteur du jeu libre : une coupe posee n'importe ou ne change jamais
/// les lignes d'avant celle qu'elle coupe.
#[test]
fn en_jeu_libre_une_coupe_ne_change_pas_les_lignes_d_avant() {
    let mut cols: Vec<(f64, Vec<usize>)> = Vec::new();
    let mut ends = Vec::new();
    // Des phrases de longueurs diverses, des silences de longueurs diverses.
    let mut q = 0.0;
    let mut k = 0;
    for ph in 0..9 {
        for _ in 0..(6 + ph % 4 * 3) {
            cols.push((q, vec![k]));
            ends.push(q + 0.4);
            q += 0.5;
            k += 1;
        }
        q += 1.0 + (ph % 3) as f64;
    }
    let none = std::collections::BTreeSet::new();
    let base = print::free_lines_with(&cols, &ends, 120.0, 2000.0, &none, &none);
    assert!(base.len() >= 4, "{base:?}");
    for s in 1..cols.len() {
        let starts: std::collections::BTreeSet<usize> = [s].into();
        let l = print::free_lines_with(&cols, &ends, 120.0, 2000.0, &starts, &none);
        for (a, b) in base.iter().zip(&l) {
            if b.0 > s || a.1 > s {
                break;
            }
            assert_eq!(
                (a.0, a.1),
                (b.0, b.1),
                "une coupe a {s} change une ligne d'avant"
            );
        }
        assert!(l.iter().any(|x| x.0 == s), "la coupe a {s} ouvre une ligne");
    }
    // Recollees : les colonnes d'une ligne remontent a la precedente.
    let (a, b) = (base[1].0, base[1].1);
    let joins: std::collections::BTreeSet<usize> = (a..b).collect();
    let l = print::free_lines_with(&cols, &ends, 120.0, 2000.0, &none, &joins);
    assert_eq!((l[0].0, l[0].1), (base[0].0, b));
}

/// La poignee au bout d'une ligne, en jeu libre : lachee dans le vide apres
/// ses notes, les premieres de la ligne suivante remontent la ou elle est
/// lachee ; lachee dans ses notes, celles d'apres descendent. Rien
/// d'autre ne bouge. Le menu : couper, recoller.
#[test]
fn en_jeu_libre_la_poignee_fait_remonter_la_suite_la_ou_on_la_lache() {
    let mut b = Bench::new(1600, 1000);
    let mut v = phrases_track(8);
    let none = Mods::default();
    v.set_pages(Some(0));
    b.draw(&mut v);
    b.shot(&mut v, "28_pages_phrases");
    let before = all_lines(&v);
    assert!(before.len() >= 5, "{}", before.len());
    assert!(before.iter().all(|l| l.len() == 10), "une phrase par ligne");
    let (r, sys, _) = sheet_geo(&v);
    let g = sys[1].clone();
    let last = g.cols[9].1;
    assert!(last < g.areas[0].1 * 0.7, "la ligne finit dans le vide");
    // Lachee dans le vide, 40 pixels apres la derniere note.
    let gr = v.grip_rect(0, 1).unwrap();
    let (gx, gy) = (gr.0 + gr.2 * 0.5, gr.1 + gr.3 * 0.5);
    let rel = last + 40.0;
    let a = pdrag(&mut v, Button::Left, (gx, gy), (r.0 + rel, gy), none);
    assert_eq!(a, Some(Act::PageDone { t: 0 }));
    b.draw(&mut v);
    b.shot(&mut v, "29_pages_remontees");
    let after = all_lines(&v);
    assert_eq!(after[0], before[0], "la ligne d'avant ne bouge pas");
    let l1 = &after[1];
    assert!(l1.len() > 10, "des notes sont remontees : {}", l1.len());
    for j in 0..10 {
        assert!(
            (l1[j].1 - before[1][j].1).abs() < 0.8,
            "la note {j} de la ligne reste"
        );
    }
    assert!((l1[10].0 - before[2][0].0).abs() < 1e-6);
    assert!((l1[10].1 - rel).abs() < 1.0, "{} ou {rel}", l1[10].1);
    let pulled = l1.len() - 10;
    // Les autres gardent leurs ecarts.
    for j in 1..pulled.min(5) {
        let d0 = before[2][j].1 - before[2][0].1;
        assert!((l1[10 + j].1 - l1[10].1 - d0).abs() < 0.8);
    }
    // La suite : ce qui n'est pas remonte ouvre la ligne suivante.
    assert!((after[2][0].0 - before[2].get(pulled).map_or(before[3][0].0, |c| c.0)).abs() < 1e-6);
    // Lachee dans ses notes (entre la 4e et la 5e) : celles d'apres
    // descendent, la ligne d'avant ne bouge pas.
    let (r, sys, _) = sheet_geo(&v);
    let g = sys[1].clone();
    let rel = (g.cols[3].1 + g.cols[4].1) * 0.5;
    let gr = v.grip_rect(0, 1).unwrap();
    let (gx, gy) = (gr.0 + gr.2 * 0.5, gr.1 + gr.3 * 0.5);
    let a = pdrag(&mut v, Button::Left, (gx, gy), (r.0 + rel, gy), none);
    assert_eq!(a, Some(Act::PageDone { t: 0 }));
    b.draw(&mut v);
    let after2 = all_lines(&v);
    assert_eq!(after2[0], before[0]);
    assert_eq!(after2[1].len(), 4);
    assert!((after2[2][0].0 - g.cols[4].0).abs() < 1e-6);
    // « Break line here » au milieu de la 4e ligne : les trois premieres
    // ne bougent pas.
    let (ex, ey) = {
        let (r, sys, _) = sheet_geo(&v);
        let g = &sys[3];
        (r.0 + (g.cols[5].1 + g.cols[6].1) * 0.5, r.1 + g.top - 6.0)
    };
    let top3 = all_lines(&v)[..3].to_vec();
    let a = pclick(&mut v, ex, ey, Button::Right, none, false);
    let Some(Act::PageMenu { spot, .. }) = a else {
        panic!("{a:?}")
    };
    assert_eq!(
        v.pages_menu_pick(&spot, 1, ex, ey),
        Some(Act::PageDone { t: 0 })
    );
    b.draw(&mut v);
    let l = all_lines(&v);
    assert_eq!(
        l[..3].to_vec(),
        top3,
        "couper plus bas ne change pas le haut"
    );
    assert_eq!(l[3].len(), 6);
    // « Join with previous line » sur la 4e (sa moitie coupee) : elle
    // remonte entiere sur la 3e.
    let (ex, ey) = {
        let (r, sys, _) = sheet_geo(&v);
        let g = &sys[3];
        (r.0 + g.cols[1].1, r.1 + g.top - 6.0)
    };
    let n2 = l[2].len();
    let a = pclick(&mut v, ex, ey, Button::Right, none, false);
    let Some(Act::PageMenu { spot, .. }) = a else {
        panic!("{a:?}")
    };
    assert!(
        v.pages_menu(&spot)
            .iter()
            .flatten()
            .any(|m| m.id == 3 && m.enabled)
    );
    assert_eq!(
        v.pages_menu_pick(&spot, 3, ex, ey),
        Some(Act::PageDone { t: 0 })
    );
    b.draw(&mut v);
    let l2 = all_lines(&v);
    assert_eq!(l2[..2].to_vec(), top3[..2].to_vec());
    assert_eq!(l2[2].len(), n2 + 6, "la ligne recollee");
    let (_, sys, _) = sheet_geo(&v);
    assert!(
        sys[2].cols.last().unwrap().1 <= sys[2].areas[0].1 + 0.5,
        "elle se resserre"
    );
}

/// Le prix d'un nouveau rendu des feuilles (a chaque coupe, chaque reglage) :
/// 24 mesures, a la taille d'une page entiere sur l'ecran.
#[test]
#[ignore]
fn banc_les_feuilles() {
    let v = long_track(48);
    let mut it = print::whole_track(&v.tracks[0]).unwrap();
    it.doc.truncate(it.doc.len());
    let mut b = Bench::new(10, 10);
    let s = page::PageSetup {
        repeats: false,
        ..page::PageSetup::default()
    };
    for dpi in [60.0f32, 90.0, 300.0] {
        let t0 = std::time::Instant::now();
        let mut n = 0;
        let l = print::render_with(&it, &s, dpi, &mut b.t, &mut |_| n += 1);
        println!(
            "banc feuilles {dpi} dpi : {n} page(s), {} systemes, {:.1} ms",
            l.systems,
            t0.elapsed().as_secs_f64() * 1000.0
        );
    }
}

/// Alt + clic efface ce qu'il vise, deux coups de suite compris : la prise
/// (par son audio), un fondu, un effet, la plage de la regle.
#[test]
fn alt_clic_efface_dans_les_pistes() {
    let mut b = Bench::new(1600, 760);
    let mut v = arranger();
    v.tracks[0].head.fx = vec![TrackFx {
        name: "ReaVerbate".into(),
        on: true,
        idx: 3,
    }];
    v.mark();
    b.draw(&mut v);
    let alt = Mods {
        alt: true,
        ..Mods::default()
    };
    let shift = Mods {
        shift: true,
        ..Mods::default()
    };
    // L'effet : Alt l'enleve, Maj le coupe, sans l'ouvrir.
    let (x, y) = center(v.rect_of(Hit::FxRow(0)).unwrap());
    let del = Some(Act::FxDelete { t: 0, idx: 3 });
    assert_eq!(pclick(&mut v, x, y, Button::Left, alt, false), del);
    assert_eq!(pclick(&mut v, x, y, Button::Left, alt, true), del);
    assert_eq!(
        pclick(&mut v, x, y, Button::Left, shift, false),
        Some(Act::FxEnable {
            t: 0,
            idx: 3,
            on: false
        })
    );
    // La prise ; rien ne se met a glisser.
    let (q0, q1) = {
        let it = &v.tracks[0].items[0];
        (it.qn0, it.qn1)
    };
    let xm = v.x_of((q0 + q1) * 0.5);
    let audio = v
        .rect_of(Hit::Item {
            t: 0,
            i: 0,
            lane: Lane::Audio,
        })
        .expect("la prise");
    let ya = audio.1 + audio.3 * 0.6;
    assert_eq!(
        pclick(&mut v, xm, ya, Button::Left, alt, false),
        Some(Act::DeleteItem { t: 0, i: 0 })
    );
    assert!(v.drag.is_none());
    // Son fondu : Alt ou un double-clic, il revient a zero.
    v.tracks[0].items[0].fade_in = 0.5;
    v.mark();
    b.draw(&mut v);
    let (fx, fy) = (v.x_of(q0 + 0.5), audio.1 + 4.0);
    let zero = Some(Act::FadeItem {
        t: 0,
        i: 0,
        fade_in: true,
        len: 0.0,
    });
    assert_eq!(pclick(&mut v, fx, fy, Button::Left, alt, false), zero);
    assert_eq!(dbl(&mut v, fx, fy), zero);
    // La plage de la regle : elle s'en va, la lecture ne bouge pas.
    v.range = Some((q0, q1));
    let (_, ry) = center(v.rect_of(Hit::Ruler).unwrap());
    assert_eq!(pclick(&mut v, xm, ry, Button::Left, alt, false), None);
    assert_eq!(v.range, None);
}

/// Les curseurs du panneau : Maj est dix fois plus fin et ne saute pas, un
/// double-clic rend au synthe son defaut.
#[test]
fn les_curseurs_du_panneau_sont_fins_avec_maj() {
    let mut b = Bench::new(1600, 760);
    let mut v = arranger();
    b.draw(&mut v);
    let shift = Mods {
        shift: true,
        ..Mods::default()
    };
    let tone = |v: &Arr| v.tracks[0].head.synth.unwrap().tone;
    let r = v.rect_of(Hit::SynthSlider(1)).expect("le timbre");
    let (x, y) = (r.0 + r.2 * 0.8, r.1 + r.3 * 0.5);
    v.event(&Ev::Down {
        x,
        y,
        b: Button::Left,
        dbl: false,
        mods: shift,
    });
    assert!((tone(&v) - 0.55).abs() < 0.011, "{}", tone(&v));
    v.event(&Ev::Move {
        x: x - r.2 * 0.5,
        y,
        mods: shift,
    });
    let t = tone(&v);
    assert!(t < 0.54 && t > 0.44, "{t}");
    v.event(&Ev::Up {
        x,
        y,
        b: Button::Left,
        mods: shift,
    });
    let a = dbl(&mut v, x, y);
    assert_eq!(
        a,
        Some(Act::Synth {
            t: 0,
            p: 1,
            v: 0.55
        })
    );
    assert_eq!(tone(&v), 0.55);
    // La sensibilite de l'item : a l'appui, elle ne bouge pas.
    let was = v.tracks[0].items[0].detect.onset;
    let r = v.rect_of(Hit::Slider(0)).unwrap();
    v.event(&Ev::Down {
        x: r.0 + r.2 * 0.1,
        y: r.1 + r.3 * 0.5,
        b: Button::Left,
        dbl: false,
        mods: shift,
    });
    assert!((v.tracks[0].items[0].detect.onset - was).abs() < 0.011);
}

/// Les memes gestes en mode Pages : Alt enleve la note visee (elle seule) et
/// un texte, une barre deplacee reprend sa place, la taille son defaut.
#[test]
fn alt_clic_efface_dans_les_pages() {
    let mut b = Bench::new(1600, 1000);
    let mut v = long_track(24);
    let none = Mods::default();
    let alt = Mods { alt: true, ..none };
    let shift = Mods {
        shift: true,
        ..none
    };
    v.set_pages(Some(0));
    b.draw(&mut v);
    let (r, sys, _) = sheet_geo(&v);
    let g = sys[0].clone();
    // Deux notes choisies : Alt sur une troisieme n'enleve qu'elle.
    let n0 = v.tracks[0].items[0].doc.len();
    let (_, keep) = note_at_col(&v, 0, 0);
    v.tracks[0].items[0].sel_notes = [keep].into_iter().collect();
    let ((nx, ny), key) = note_at_col(&v, 0, 2);
    assert_ne!(key, keep);
    assert!(pclick(&mut v, nx, ny, Button::Left, alt, false).is_some());
    let doc = &v.tracks[0].items[0].doc;
    assert_eq!(doc.len(), n0 - 1);
    assert!(doc.iter().any(|n| n.key() == keep));
    assert!(!doc.iter().any(|n| n.key() == key));
    // Une barre tiree, puis remise par un double-clic (ou Alt).
    let (bx, by) = (r.0 + g.bars[1], r.1 + (g.top + g.bot) * 0.5);
    for (m, d) in [(none, true), (alt, false)] {
        v.tracks[0].head.page.set_width(g.m0, 1.3);
        let a = pclick(&mut v, bx, by, Button::Left, m, d);
        assert_eq!(a, Some(Act::PageDone { t: 0 }));
        assert!(!v.tracks[0].head.page.has_layout());
    }
    // Un texte pose.
    v.tracks[0].head.page.texts.push(page::PText {
        q: g.bar_q[1],
        dx: 0.0,
        dy: 0.0,
        text: "Intro".into(),
        boxed: false,
    });
    v.mark();
    b.draw(&mut v);
    let (mut at, mut y) = (None, r.1);
    while at.is_none() && y < r.1 + g.bot + 40.0 {
        let mut x = r.0;
        while x < r.0 + r.2 {
            if matches!(v.pages_hit(x, y), pages::PHit::Text { .. }) {
                at = Some((x + 2.0, y + 2.0));
                break;
            }
            x += 4.0;
        }
        y += 3.0;
    }
    let (tx, ty) = at.expect("le texte sur la feuille");
    let a = pclick(&mut v, tx, ty, Button::Left, alt, true);
    assert_eq!(a, Some(Act::PageDone { t: 0 }));
    assert!(v.tracks[0].head.page.texts.is_empty());
    // La taille : fine avec Maj, son defaut au double-clic.
    b.draw(&mut v);
    v.tracks[0].head.page.size = 1.3;
    let sl = v.rect_of(Hit::PgSlider(0)).expect("la taille");
    let (sx, sy) = (sl.0 + sl.2 * 0.1, sl.1 + sl.3 * 0.5);
    pclick(&mut v, sx, sy, Button::Left, shift, false);
    assert!((v.tracks[0].head.page.size - 1.3).abs() < 1e-3);
    pclick(&mut v, sx, sy, Button::Left, none, true);
    assert_eq!(v.tracks[0].head.page.size, 1.0);
    // La molette avec Maj zoome la feuille, comme avec Ctrl.
    let z = v.pages.as_ref().unwrap().zoom;
    v.event(&Ev::Wheel {
        x: bx,
        y: by,
        dx: 0.0,
        dy: 1.0,
        mods: shift,
    });
    assert!(v.pages.as_ref().unwrap().zoom != z);
}
