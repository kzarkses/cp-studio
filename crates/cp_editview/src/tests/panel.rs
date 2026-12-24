//! Le panneau de gauche, pilote comme a la souris, et ses planches aux
//! tailles qui comptent (un docker en bas : tres large, peu haut).

use cp_roll::Scale;
use cp_roll::feel::Adsr;
use cp_roll::make::Tool;

use super::*;

/// Le clip de la maquette : quatre mesures en do mineur ; quelques notes
/// tombent a cote de la grille.
type Hit4 = (f64, f64, &'static [i32], i32);
const RIFF: [Hit4; 26] = [
    (0.0, 1.25, &[60, 63, 67, 70], 104),
    (1.75, 0.25, &[67], 74),
    (2.0, 0.5, &[70], 96),
    (2.75, 0.25, &[72], 84),
    (3.25, 0.25, &[70], 66),
    (3.5, 0.5, &[67], 98),
    (4.0, 1.25, &[60, 63, 67, 68], 100),
    (5.75, 0.25, &[68], 72),
    (6.0, 0.5, &[72], 102),
    (6.75, 0.25, &[70], 80),
    (7.25, 0.25, &[67], 62),
    (7.5, 0.5, &[63], 94),
    (8.0, 0.75, &[60, 63, 65, 68], 106),
    (9.0, 0.25, &[60, 63, 65, 68], 78),
    (9.81, 0.25, &[70], 70),
    (10.09, 0.5, &[72], 100),
    (10.8, 0.25, &[70], 82),
    (11.25, 0.25, &[68], 64),
    (11.57, 0.43, &[65], 90),
    (12.0, 1.25, &[59, 62, 65, 67], 108),
    (13.75, 0.25, &[65], 70),
    (14.0, 0.5, &[67], 88),
    (14.5, 0.25, &[65], 74),
    (14.75, 0.25, &[67], 82),
    (15.25, 0.25, &[71], 96),
    (15.5, 0.5, &[72], 112),
];

fn riff_midi(cell: bool) -> Midi {
    let notes = RIFF.iter().flat_map(|&(q, l, ps, v)| {
        ps.iter()
            .enumerate()
            .map(move |(i, &p)| (q, l, p, 0, v - 3 * i as i32, false, false))
    });
    let mut roll = Roll::from_notes(notes);
    roll.scale = Some(Scale { root: 0, kind: 2 });
    Midi {
        roll,
        name: "Riff".into(),
        item: if cell { "cell:{B}:0" } else { "{ITEM}" }.into(),
        qn0: 0.0,
        qn1: 16.0,
        cell,
        ..Midi::default()
    }
}

fn info() -> CellInfo {
    CellInfo {
        named: "Riff".into(),
        color: (0xa8, 0x80, 0xe0),
        bars: 4.0,
        ..CellInfo::default()
    }
}

/// Une case MIDI de la Session.
fn cell() -> Ed {
    let mut e = Ed::new();
    e.info = Some(info());
    e.bpm = 100.0;
    e.open_midi(riff_midi(true), true);
    e
}

/// Des cordes pincees : une attaque, puis une longue queue.
fn guitar(cols: usize, len: f64) -> Vec<(f32, f32)> {
    const HITS: [(f64, f32); 9] = [
        (0.0, 1.0),
        (1.5, 0.5),
        (2.5, 0.7),
        (3.5, 0.42),
        (4.0, 0.95),
        (5.5, 0.55),
        (6.5, 0.66),
        (7.0, 0.4),
        (7.5, 0.5),
    ];
    let mut k = 9u32;
    (0..cols)
        .map(|c| {
            let q = (c as f64 / cols as f64 * len).rem_euclid(8.0);
            let (q0, a) = HITS.iter().rev().find(|h| h.0 <= q).unwrap();
            k = k.wrapping_mul(1_103_515_245).wrapping_add(12345);
            let grain = 0.7 + 0.3 * ((k >> 16) & 255) as f32 / 255.0;
            let v = a * (-(q - q0) as f32 * 1.1).exp() * 0.82 * grain;
            (-v, v * 0.96)
        })
        .collect()
}

/// Une case audio : un fichier de six mesures, quatre qui bouclent.
fn audio_cell() -> Ed {
    let mut e = Ed::new();
    e.info = Some(CellInfo {
        named: "Guitar".into(),
        color: (0xde, 0x9a, 0x56),
        ..info()
    });
    e.bpm = 100.0;
    e.open_audio(
        Audio {
            name: "Guitar 100".into(),
            item: "cell:{B}:1".into(),
            qn1: 16.0,
            rate: 1.0,
            cell: Some(Cell {
                src_qn: 24.0,
                looped: true,
                tempo: 1,
                src_bpm: Some(100.0),
                ..Cell::default()
            }),
            ..Audio::default()
        },
        true,
    );
    e
}

fn wave(b: &mut Bench, e: &mut Ed) {
    b.draw(e);
    if let Some((q0, q1, cols)) = e.peaks_wanted() {
        e.set_peaks(q0, q1, guitar(cols, q1 - q0));
    }
}

/// Le centre d'une cible montree.
fn at(e: &Ed, h: Hit) -> (f32, f32) {
    let r = e.rect_of(h).unwrap_or_else(|| panic!("{h:?} n'est pas la"));
    (r.0 + r.2 * 0.5, r.1 + r.3 * 0.5)
}

fn pan(b: Pb) -> Hit {
    Hit::Pan(b)
}

fn knob(s: Set) -> Hit {
    Hit::Pan(Pb::Knob(s))
}

/// Montre une section.
fn open(b: &mut Bench, e: &mut Ed, sec: Sec) {
    b.draw(e);
    if !e.shown(sec) {
        e.pick_sec(sec);
        e.mark();
        b.draw(e);
    }
}

/// Un clic, bouton leve ; ce que le module aurait a faire.
fn click(b: &mut Bench, e: &mut Ed, h: Hit) -> Vec<Act> {
    b.draw(e);
    let (x, y) = at(e, h);
    assert_eq!(e.hit(x, y), h);
    let mut a = down(e, x, y, Button::Left, m0());
    a.extend(up(e, x, y, Button::Left, m0()));
    b.draw(e);
    a
}

fn dbl(e: &mut Ed, h: Hit) -> Vec<Act> {
    let (x, y) = at(e, h);
    let mut a = e.event(&Ev::Down {
        x,
        y,
        b: Button::Left,
        dbl: true,
        mods: m0(),
    });
    a.extend(up(e, x, y, Button::Left, m0()));
    a
}

/// Tire une cible de (dx, dy) : les actes du geste, puis ceux du lacher.
fn drag(b: &mut Bench, e: &mut Ed, h: Hit, d: (f32, f32), m: Mods) -> (Vec<Act>, Vec<Act>) {
    b.draw(e);
    let (x, y) = at(e, h);
    assert_eq!(e.hit(x, y), h);
    let mut live = down(e, x, y, Button::Left, m);
    live.extend(mv(e, x + d.0 * 0.5, y + d.1 * 0.5, m));
    live.extend(mv(e, x + d.0, y + d.1, m));
    let end = up(e, x + d.0, y + d.1, Button::Left, m);
    b.draw(e);
    (live, end)
}

fn sel(e: &mut Ed, f: impl Fn(&Note) -> bool) {
    for n in &mut e.midi_mut().unwrap().roll.notes {
        n.sel = f(n);
    }
}

fn notes(e: &Ed) -> &[Note] {
    &e.midi().unwrap().roll.notes
}

/// Les planches : les deux clips, chaque section, aux tailles qui comptent.
#[test]
fn planches_du_panneau() {
    let sizes = [(1900, 420), (1900, 300), (900, 900), (700, 420), (396, 900)];
    for (w, h) in sizes {
        let mut b = Bench::new(w, h);
        for sec in Sec::list(false) {
            let mut e = cell();
            open(&mut b, &mut e, *sec);
            let m = e.midi_mut().unwrap();
            (m.feel.swing, m.feel.gate) = (45.0, 70.0);
            sel(&mut e, |n| (8.0..9.0).contains(&n.qn0));
            let n = sec.name().to_lowercase();
            b.shot(&mut e, &format!("p_{w}x{h}_midi_{n}"));
        }
        for sec in Sec::list(true) {
            let mut e = audio_cell();
            open(&mut b, &mut e, *sec);
            let a = e.audio_mut().unwrap();
            (a.gain_db, a.xfade, a.pan) = (2.0, 0.5, -0.2);
            a.env = Some(Adsr {
                a: 0.3,
                d: 2.0,
                s: 0.6,
                r: 1.5,
            });
            wave(&mut b, &mut e);
            let n = sec.name().to_lowercase();
            b.shot(&mut e, &format!("p_{w}x{h}_audio_{n}"));
        }
        // Deux sections, et le panneau replie.
        let mut e = cell();
        b.draw(&mut e);
        e.pin_sec(Sec::Feel);
        e.pick_sec(Sec::Clip);
        b.shot(&mut e, &format!("p_{w}x{h}_midi_deux"));
        let mut e = audio_cell();
        wave(&mut b, &mut e);
        e.pin_sec(Sec::Sound);
        wave(&mut b, &mut e);
        b.shot(&mut e, &format!("p_{w}x{h}_audio_deux"));
        let mut e = cell();
        b.draw(&mut e);
        e.pick_sec(Sec::Feel);
        b.shot(&mut e, &format!("p_{w}x{h}_midi_replie"));
    }
}

/// Tres bas, avec l'onglet du docker au pied : tout tient ou defile.
#[test]
fn planches_basses() {
    for (w, h) in [(1900, 260), (1900, 200)] {
        let mut b = Bench::new(w, h);
        for audio in [false, true] {
            for sec in Sec::list(audio) {
                let mut e = if audio { audio_cell() } else { cell() };
                e.dock.shown = true;
                e.dock.names = vec!["Editor".into(), "Session".into()];
                wave(&mut b, &mut e);
                open(&mut b, &mut e, *sec);
                let n = sec.name().to_lowercase();
                let k = if audio { "audio" } else { "midi" };
                b.shot(&mut e, &format!("p_{w}x{h}_{k}_{n}"));
                // Ce qui depasse se rejoint a la molette.
                if e.rect_of(pan(Pb::Thumb(0))).is_some() {
                    e.event(&Ev::Wheel {
                        x: 150.0,
                        y: 40.0,
                        dx: 0.0,
                        dy: -20.0,
                        mods: m0(),
                    });
                    b.shot(&mut e, &format!("p_{w}x{h}_{k}_{n}_bas"));
                }
            }
        }
    }
}

/// Un item de l'arrangement (pas une case) : ses sections a lui.
#[test]
fn planches_d_un_item() {
    let mut b = Bench::new(1900, 420);
    for audio in [false, true] {
        for sec in Sec::list(audio) {
            let mut e = Ed::new();
            if audio {
                let a = Audio {
                    name: "Take 3".into(),
                    qn0: 8.0,
                    qn1: 24.0,
                    rate: 1.0,
                    fade_in: 0.5,
                    fade_out: 2.0,
                    gain_db: -3.0,
                    ..Audio::default()
                };
                e.open_audio(a, true);
            } else {
                e.open_midi(riff_midi(false), true);
            }
            wave(&mut b, &mut e);
            open(&mut b, &mut e, *sec);
            let n = sec.name().to_lowercase();
            let k = if audio { "audio" } else { "midi" };
            b.shot(&mut e, &format!("i_{k}_{n}"));
            // Rien de ce qui n'existe que dans une case.
            for h in [Hit::LenChip, Hit::LenDouble, pan(Pb::Color), pan(Pb::Power)] {
                assert!(e.rect_of(h).is_none(), "{k} {n} : {h:?}");
            }
        }
    }
}

/// Un reglage : tire, fin avec Maj, rendu d'un double-clic, tourne a la
/// molette (ecrite au repos). Les notes ecrites ne bougent pas.
#[test]
fn un_reglage_se_tire_et_revient() {
    let mut b = Bench::new(1900, 420);
    let mut e = cell();
    let before = {
        b.draw(&mut e);
        notes(&e).to_vec()
    };
    let gate = |e: &Ed| e.midi().unwrap().feel.gate;
    let shift = Mods {
        shift: true,
        ..m0()
    };
    // Vers le bas : plus court. En direct pendant le geste, un pas a la fin.
    b.draw(&mut e);
    let (x, y) = at(&e, knob(Set::Gate));
    assert!(down(&mut e, x, y, Button::Left, m0()).is_empty());
    assert!(e.dragging() && e.busy());
    assert_eq!(mv(&mut e, x, y + 30.0, m0()), vec![Act::CellLive]);
    let g = gate(&e);
    assert!(g < 90.0, "{g}");
    // Maj en plein geste : il ne saute pas, puis avance peu.
    mv(&mut e, x, y + 30.0, shift);
    assert_eq!(gate(&e), g);
    mv(&mut e, x, y + 50.0, shift);
    assert!(gate(&e) < g && gate(&e) > g - 6.0, "{} / {g}", gate(&e));
    let a = up(&mut e, x, y + 50.0, Button::Left, shift);
    assert_eq!(a, vec![Act::CellCommit("Gate")]);
    assert!(!e.dragging());
    // Ce qu'on entend a change, pas ce qui est ecrit.
    b.draw(&mut e);
    assert_eq!(notes(&e), before);
    assert!(e.played(&before[0]).len < before[0].len);
    assert!(e.is_on(Sec::Feel));
    // Double-clic, ou Alt + clic : le defaut.
    let a = dbl(&mut e, knob(Set::Gate));
    assert_eq!(a, vec![Act::CellLive, Act::CellCommit("Gate")]);
    assert_eq!(gate(&e), 100.0);
    assert!(!e.is_on(Sec::Feel));
    // Un clic sans bouger n'ecrit rien.
    assert!(click(&mut b, &mut e, knob(Set::Gate)).is_empty());
    // La molette : en direct ; un seul pas, quand elle se repose.
    let turn = |e: &mut Ed, m: Mods| {
        e.event(&Ev::Wheel {
            x,
            y,
            dx: 0.0,
            dy: 1.0,
            mods: m,
        })
    };
    assert_eq!(turn(&mut e, m0()), vec![Act::CellLive]);
    turn(&mut e, shift);
    assert_eq!(gate(&e), 106.0);
    assert!(e.dragging(), "le battement doit l'ecrire");
    assert!(e.tick().is_empty());
    let late = std::time::Instant::now() + std::time::Duration::from_secs(1);
    assert_eq!(e.pan_tick(late), vec![Act::CellCommit("Gate")]);
    assert!(!e.dragging() && e.pan_tick(late).is_empty());
    // Un autre geste l'ecrit avant lui.
    turn(&mut e, m0());
    let a = key(&mut e, vk::HOME, m0());
    assert_eq!(a.first(), Some(&Act::CellCommit("Gate")));
    // Le panneau n'est jamais traverse : la molette n'y defile pas les notes.
    let (vs, z) = (e.vscroll, e.zoom);
    e.event(&Ev::Wheel {
        x: 100.0,
        y: 330.0,
        dx: 0.0,
        dy: -1.0,
        mods: m0(),
    });
    assert_eq!((e.vscroll, e.zoom), (vs, z));
}

/// La bande d'icones, l'epingle, le bord droit ; et le texte garde.
#[test]
fn plier_epingler_elargir() {
    let mut b = Bench::new(1900, 420);
    let mut e = cell();
    b.draw(&mut e);
    let rail = |s| pan(Pb::Rail(s));
    let keep = vec![Act::PanelKeep];
    assert_eq!((e.pan.right, e.lay.sx), (250.0, 311.0));
    // Re-cliquer replie : les notes prennent la place. Puis une autre.
    assert_eq!(click(&mut b, &mut e, rail(Sec::Feel)), keep);
    assert_eq!((e.pan.right, e.lay.sx), (34.0, 95.0));
    assert!(e.panel_text().contains("open=0"));
    assert_eq!(click(&mut b, &mut e, rail(Sec::Clip)), keep);
    assert!(e.shown(Sec::Clip) && e.pan.cols.len() == 1);
    // L'epingle : trop bas pour deux etages, cote a cote ; elle reste.
    assert_eq!(click(&mut b, &mut e, pan(Pb::Pin(Sec::Clip))), keep);
    assert_eq!(e.pan.cols.len(), 2);
    assert_eq!(e.pan.right, 420.0);
    click(&mut b, &mut e, rail(Sec::Notes));
    assert!(e.shown(Sec::Notes) && e.shown(Sec::Clip));
    let kept = e.panel_text();
    // Haut et etroit : l'une sous l'autre.
    let mut tall = Bench::new(700, 900);
    e.pan.w = 250.0;
    tall.draw(&mut e);
    assert_eq!(e.pan.cols.len(), 2);
    assert!(e.pan.cols[1].y > 300.0 && e.pan.cols[1].x == e.pan.cols[0].x);
    // L'epingle a nouveau : une seule section, a sa largeur d'avant.
    b.draw(&mut e);
    e.set_panel_text(&kept);
    click(&mut b, &mut e, pan(Pb::Pin(Sec::Clip)));
    assert_eq!((e.pan.cols.len(), e.pan.right), (1, 250.0));
    // Le bord : tire, borne, replie quand il est pousse a fond.
    let seam = pan(Pb::Seam);
    let (live, end) = drag(&mut b, &mut e, seam, (70.0, 0.0), m0());
    assert!(live.is_empty());
    assert_eq!(end, keep);
    assert_eq!(e.pan.right, 320.0);
    drag(&mut b, &mut e, seam, (600.0, 0.0), m0());
    assert_eq!(e.pan.right, 420.0);
    drag(&mut b, &mut e, seam, (-400.0, 0.0), m0());
    assert_eq!(e.pan.right, 34.0);
    dbl(&mut e, seam);
    b.draw(&mut e);
    assert_eq!(e.pan.right, 250.0);
    // Garde, relu ; un vieux texte, ou rien : le panneau d'origine.
    let mut f = cell();
    f.set_panel_text(&kept);
    assert_eq!(f.panel_text(), kept);
    let first = cell().panel_text();
    for t in ["", "v0;open=0", "v1;w=abc;midi=amp,sound;audio=x", "v1;pin"] {
        f.set_panel_text(&kept);
        f.set_panel_text(t);
        assert_eq!(f.panel_text(), first, "{t:?}");
    }
    // Rien d'ouvert : la bande seule, sans cible.
    let mut e = Ed::new();
    b.draw(&mut e);
    assert_eq!(e.pan.right, 34.0);
    assert!(e.rect_of(rail(Sec::Clip)).is_none());
}

/// La liste de l'oeil, et celle des accords, comme le module les montre.
#[test]
fn les_listes_font_ce_qu_elles_disent() {
    let mut b = Bench::new(1900, 420);
    let mut e = cell();
    b.draw(&mut e);
    let on = |e: &Ed, t: &str| {
        let l = e.pick_list(Pick::Eye);
        l.iter()
            .find(|c| c.text == t)
            .unwrap_or_else(|| panic!("{t}"))
            .on
    };
    assert!(on(&e, "Bottom lane"));
    eye(&mut e, "Bottom lane");
    b.draw(&mut e);
    assert!(!on(&e, "Bottom lane") && e.lay.vel_h == 0.0);
    // La chance rouvre la voie du bas.
    eye(&mut e, "Chance in the lane");
    assert!(e.chance_lane() && e.vel_lane);
    let was = e.hear;
    let a = eye(&mut e, "Hear the notes");
    assert_eq!((e.hear, a.is_empty()), (!was, !was));
    eye(&mut e, "Velocity");
    assert!(on(&e, "Velocity") && !on(&e, "Clip"));
    // Un titre ne se choisit pas.
    let l = e.pick_list(Pick::Eye);
    let t = e.panel_text();
    for (i, c) in l.iter().enumerate().filter(|x| x.1.head) {
        assert!(e.pick(Pick::Eye, i).is_empty(), "{c:?}");
    }
    assert!(e.pick(Pick::Eye, 999).is_empty());
    assert_eq!(e.panel_text(), t);
    // Les accords.
    open(&mut b, &mut e, Sec::Make);
    click(&mut b, &mut e, pan(Pb::Tool(Tool::Chord)));
    let a = click(&mut b, &mut e, pan(Pb::Chord));
    let [Act::Pick { what, .. }] = a[..] else {
        panic!("{a:?}")
    };
    let l = e.pick_list(what);
    assert_eq!(l.len(), cp_roll::CHORDS.len());
    e.pick(what, 3);
    assert!(e.pick_list(what)[3].on);
    // Audio : l'enveloppe sur l'onde se cache.
    let mut e = audio_cell();
    e.audio_mut().unwrap().env = Some(Adsr::default());
    b.draw(&mut e);
    assert!(e.env_shown());
    assert_eq!(eye(&mut e, "Envelope"), vec![Act::PanelKeep]);
    assert!(!e.env_shown());
}

/// Chaque outil de MAKE : ce qu'il ferait se montre, rien n'est ecrit avant
/// « Apply », et ce qui s'ecrit est ce qu'on voyait, dans la gamme.
#[test]
fn make_montre_puis_ecrit() {
    let mut b = Bench::new(1900, 420);
    for (k, tool) in cp_roll::make::TOOLS.into_iter().enumerate() {
        for in_cell in [true, false] {
            let mut e = cell();
            if !in_cell {
                e.info = None;
                e.open_midi(riff_midi(false), true);
            }
            open(&mut b, &mut e, Sec::Make);
            // L'accord et l'euclide partent d'une note, le reste d'accords.
            let one = matches!(tool, Tool::Chord | Tool::Euclid);
            sel(&mut e, |n| match one {
                true => n.pitch == 67,
                false => n.qn0 < 4.5,
            });
            let before = notes(&e).to_vec();
            assert!(click(&mut b, &mut e, pan(Pb::Tool(tool))).is_empty());
            let p = e.heard.prev.clone().expect("un apercu");
            assert!(!p.out.is_empty() && e.make_on(), "{tool:?}");
            assert_eq!(notes(&e), before);
            if in_cell {
                b.shot(&mut e, &format!("m_{k}_{}", tool.name()));
            }
            // Le de change l'apercu, toujours sans rien ecrire.
            click(&mut b, &mut e, pan(Pb::Dice));
            assert_eq!(notes(&e), before);
            let p = e.heard.prev.clone().unwrap();
            let a = click(&mut b, &mut e, pan(Pb::Apply));
            let want = if in_cell {
                Act::CellCommit(tool.name())
            } else {
                Act::Commit(tool.name())
            };
            if a.is_empty() {
                // (Un de qui redonne les memes notes n'ecrit rien.)
                assert_eq!(notes(&e), before);
                continue;
            }
            assert_eq!(a, vec![want], "{tool:?}");
            let now = notes(&e);
            for m in &p.raw {
                let same = |n: &&Note| {
                    n.pitch == m.n.pitch && (n.qn0 - m.n.qn0).abs() < 1e-9 && n.vel == m.n.vel
                };
                assert!(now.iter().find(same).is_some(), "{tool:?} {:?}", m.n);
            }
            // Les autres notes n'ont pas bouge.
            for n in before.iter().filter(|n| !p.dim.contains(&n.id)) {
                assert!(now.contains(n), "{tool:?} {n:?}");
            }
            // Dans la gamme (le riff a un seul si naturel, a lui).
            let sc = Scale { root: 0, kind: 2 };
            let new = now.iter().filter(|n| !before.iter().any(|o| o.id == n.id));
            for n in new.filter(|_| tool != Tool::Chop) {
                assert!(sc.contains(n.pitch), "{tool:?} {}", n.pitch);
            }
            // Fait : l'outil se desarme.
            assert!(e.heard.prev.is_none() && !e.make_on());
        }
    }
}

/// Time : survoler montre, quitter efface, cliquer ecrit.
#[test]
fn time_se_montre_au_survol() {
    let mut b = Bench::new(1900, 420);
    let mut e = cell();
    open(&mut b, &mut e, Sec::Time);
    let before = notes(&e).to_vec();
    let q = pan(Pb::Quantize);
    let (x, y) = at(&e, q);
    mv(&mut e, x, y, m0());
    b.draw(&mut e);
    assert!(e.heard.prev.is_some());
    b.shot(&mut e, "t_quantize");
    mv(&mut e, 900.0, 200.0, m0());
    b.draw(&mut e);
    assert!(e.heard.prev.is_none());
    assert_eq!(notes(&e), before);
    let a = click(&mut b, &mut e, q);
    assert_eq!(a, vec![Act::CellCommit("Quantize")]);
    let on_grid = |n: &Note| (n.qn0 / 0.25 - (n.qn0 / 0.25).round()).abs() < 1e-9;
    assert!(notes(&e).iter().all(on_grid));
    // Deja en place : rien a ecrire.
    assert!(click(&mut b, &mut e, q).is_empty());
    // Legato : chacune va jusqu'a la suivante.
    let a = click(&mut b, &mut e, pan(Pb::Legato));
    assert_eq!(a, vec![Act::CellCommit("Legato")]);
    let n = notes(&e).iter().find(|n| n.qn0 == 2.75).unwrap();
    assert!((n.len - 0.5).abs() < 1e-9, "{n:?}");
}

/// FEEL s'ecrit dans les notes quand on le demande : ce qu'on entendait
/// devient ce qui est ecrit. Dans un item, tourner n'ecrit jamais.
#[test]
fn feel_s_ecrit_dans_les_notes() {
    let mut b = Bench::new(1900, 420);
    for in_cell in [true, false] {
        let mut e = cell();
        if !in_cell {
            e.info = None;
            e.open_midi(riff_midi(false), true);
        }
        let mut said = Vec::new();
        for (set, d) in [(Set::Transpose, -20.0), (Set::Swing, -60.0)] {
            let (l, u) = drag(&mut b, &mut e, knob(set), (0.0, d), m0());
            said.extend(l);
            said.extend(u);
        }
        assert_eq!(said.is_empty(), !in_cell, "{said:?}");
        let m = e.midi().unwrap();
        let mut want = e.through(m, &m.roll.notes);
        assert!(want.iter().zip(notes(&e)).any(|(a, b)| a.qn0 != b.qn0));
        b.shot(&mut e, if in_cell { "f_case" } else { "f_item" });
        let a = click(&mut b, &mut e, pan(Pb::Bake));
        let act = match in_cell {
            true => Act::CellCommit("Bake"),
            false => Act::Commit("Feel"),
        };
        assert_eq!(a, vec![act]);
        assert!(e.midi().unwrap().feel.is_off());
        want.sort_by_key(|n| n.id);
        let mut now = notes(&e).to_vec();
        now.sort_by_key(|n| n.id);
        assert_eq!(now, want);
    }
}

/// ×2 : la seconde moitie vide recoit la copie des notes, avec leur chance ;
/// en un seul pas. Occupee, elle reste telle quelle.
#[test]
fn doubler_recopie_les_notes() {
    let mut b = Bench::new(1900, 420);
    let mut e = cell();
    let id = notes(&e)[0].id;
    e.midi_mut().unwrap().probs.insert(id, 30);
    open(&mut b, &mut e, Sec::Clip);
    let n = notes(&e).len();
    let a = click(&mut b, &mut e, Hit::LenDouble);
    assert_eq!(a, vec![Act::CellCommit("Double length")]);
    let m = e.midi().unwrap();
    assert_eq!((m.qn1, m.loop_span()), (32.0, (0.0, 32.0)));
    assert_eq!(notes(&e).len(), 2 * n);
    let first = *m.roll.get(id).unwrap();
    let copy = m
        .roll
        .notes
        .iter()
        .find(|x| (x.pitch, x.qn0) == (first.pitch, first.qn0 + 16.0));
    assert_eq!(m.prob(copy.expect("la copie")), 30);
    // Moitie : les notes d'apres restent, muettes ; doubler les retrouve.
    let a = click(&mut b, &mut e, Hit::LenHalf);
    assert_eq!(a, vec![Act::CellCommit("Half length")]);
    assert_eq!((e.midi().unwrap().qn1, notes(&e).len()), (16.0, 2 * n));
    click(&mut b, &mut e, Hit::LenDouble);
    assert_eq!(notes(&e).len(), 2 * n);
}

/// Les deux bords de la boucle, et sa bande, sur la regle.
#[test]
fn la_boucle_se_tire_sur_la_regle() {
    let mut b = Bench::new(1900, 420);
    let mut e = cell();
    b.draw(&mut e);
    let y = e.lay.top + e.lay.ruler_h - 3.0;
    let commit = vec![Act::CellCommit("Loop")];
    let go = |b: &mut Bench, e: &mut Ed, q0: f64, dx: f32, to: f64, h: Hit| {
        b.draw(e);
        let x = e.x_of(q0) + dx;
        assert_eq!(e.hit(x, y), h);
        down(e, x, y, Button::Left, m0());
        let x1 = x + (to - q0) as f32 * e.lay.ppq;
        mv(e, x1, y, m0());
        b.draw(e);
        up(e, x1, y, Button::Left, m0())
    };
    let a = go(&mut b, &mut e, 16.0, -2.0, 8.1, Hit::CellLoopEnd);
    assert_eq!(a, commit);
    assert_eq!(e.midi().unwrap().loop_span(), (0.0, 8.0));
    // La bande la deplace entiere.
    let a = go(&mut b, &mut e, 5.0, 0.0, 9.1, Hit::CellLoopBody);
    assert_eq!(a, commit);
    assert_eq!(e.midi().unwrap().loop_span(), (4.0, 12.0));
    // Le point sur l'icone Clip : la boucle n'est plus tout le clip.
    assert!(e.is_on(Sec::Clip));
    b.shot(&mut e, "l_boucle");
}

/// Copier dans un clip, coller dans un autre : de l'item a la case, avec la
/// chance entre deux cases.
#[test]
fn coller_d_un_clip_a_l_autre() {
    let mut b = Bench::new(1900, 420);
    let ctrl = Mods { ctrl: true, ..m0() };
    let (c, v) = (0x43, 0x56);
    let mut e = Ed::new();
    e.open_midi(riff_midi(false), true);
    b.draw(&mut e);
    sel(&mut e, |n| n.qn0 < 4.0);
    let k = e.midi().unwrap().roll.sel_count();
    key(&mut e, c, ctrl);
    // Une case, vide : les notes y tombent au debut.
    let empty = |item: &str| Midi {
        roll: Roll::from_notes([]),
        item: item.into(),
        ..riff_midi(true)
    };
    e.info = Some(info());
    e.open_midi(empty("cell:{B}:3"), true);
    b.draw(&mut e);
    let a = key(&mut e, v, ctrl);
    assert!(matches!(a[..], [Act::Commit(_)]), "{a:?}");
    assert_eq!(notes(&e).len(), k);
    assert_eq!(notes(&e)[0].qn0, 0.0);
    let p: Vec<i32> = notes(&e).iter().map(|n| n.pitch).collect();
    assert!(p.contains(&60) && p.contains(&72));
    // De case en case : la chance suit. En passant par un clip audio.
    let id = notes(&e)[0].id;
    e.midi_mut().unwrap().probs.insert(id, 40);
    sel(&mut e, |n| n.id == id);
    key(&mut e, c, ctrl);
    let au = audio_cell();
    e.open_audio(au.audio().unwrap().clone(), true);
    e.open_midi(empty("cell:{B}:4"), true);
    b.draw(&mut e);
    key(&mut e, v, ctrl);
    let m = e.midi().unwrap();
    assert_eq!(m.roll.notes.len(), 1);
    assert_eq!(m.prob(&m.roll.notes[0]), 40);
}

/// L'enveloppe se tire en petit et sur l'onde ; eteinte, elle se retient.
#[test]
fn l_enveloppe_se_tire_sur_l_onde() {
    let mut b = Bench::new(1900, 420);
    let mut e = audio_cell();
    wave(&mut b, &mut e);
    open(&mut b, &mut e, Sec::Amp);
    let env = |e: &Ed| e.audio().unwrap().env;
    assert_eq!(env(&e), None);
    let on = vec![Act::AudioLive, Act::AudioCommit("Envelope")];
    assert_eq!(click(&mut b, &mut e, pan(Pb::Power)), on);
    // L'attaque, tiree sur l'onde de deux temps : 1,2 s a 100 a la minute.
    let d = e.lay.ppq * 2.0;
    let h = pan(Pb::Wave(EnvPt::Attack));
    let (live, end) = drag(&mut b, &mut e, h, (d, 0.0), m0());
    assert!(live.iter().all(|a| *a == Act::AudioLive) && !live.is_empty());
    assert_eq!(end, vec![Act::AudioCommit("Envelope")]);
    assert!((env(&e).unwrap().a - 1.2).abs() < 0.01, "{:?}", env(&e));
    // La tenue, vers le bas.
    let h = pan(Pb::Wave(EnvPt::Decay));
    drag(&mut b, &mut e, h, (0.0, 60.0), m0());
    let s = env(&e).unwrap().s;
    assert!(s > 0.5 && s < 0.8, "{s}");
    // Une boucle : la fin vient apres l'arret, vers la droite.
    let h = pan(Pb::Wave(EnvPt::Release));
    assert!(at(&e, h).0 > e.x_of(16.0));
    let r = env(&e).unwrap().r;
    drag(&mut b, &mut e, h, (d, 40.0), m0());
    let now = env(&e).unwrap();
    assert!((now.r - r - 1.2).abs() < 0.01 && now.s == s, "{now:?}");
    // Une fois par passe : elle tombe au bout de la region.
    e.audio_mut().unwrap().cell.as_mut().unwrap().looped = false;
    b.draw(&mut e);
    assert!(at(&e, h).0 < e.x_of(16.0));
    drag(&mut b, &mut e, h, (-d, 0.0), m0());
    assert!((env(&e).unwrap().r - now.r - 1.2).abs() < 0.01);
    // En petit, le meme point.
    let r = env(&e).unwrap().a;
    let h = pan(Pb::Env(EnvPt::Attack));
    drag(&mut b, &mut e, h, (-15.0, 0.0), m0());
    assert!(env(&e).unwrap().a < r);
    let kept = env(&e);
    click(&mut b, &mut e, pan(Pb::Power));
    assert_eq!(env(&e), None);
    click(&mut b, &mut e, pan(Pb::Power));
    assert_eq!(env(&e), kept);
    // A l'envers : tout se lit de droite a gauche.
    let a = e.audio_mut().unwrap();
    (a.reverse, a.fade_in) = (true, 2.0);
    b.draw(&mut e);
    let h = pan(Pb::Wave(EnvPt::Attack));
    assert!(at(&e, h).0 > e.x_of(12.0));
    let a0 = env(&e).unwrap().a;
    drag(&mut b, &mut e, h, (-d * 0.5, 0.0), m0());
    assert!(env(&e).unwrap().a > a0);
    let x = e.x_of(14.0);
    let y = e.fade_y() + 3.0;
    assert_eq!(e.hit(x - 2.0, y), Hit::FadeIn);
    down(&mut e, x - 2.0, y, Button::Left, m0());
    mv(&mut e, x - 2.0 - d * 0.5, y, m0());
    up(&mut e, x - 2.0 - d * 0.5, y, Button::Left, m0());
    assert!(e.audio().unwrap().fade_in > 2.5);
    b.shot(&mut e, "a_envers");
}

/// Une enveloppe a peine allumee : ses poignees aux bords de l'onde.
#[test]
fn l_enveloppe_du_depart() {
    let mut b = Bench::new(1900, 420);
    let mut e = audio_cell();
    wave(&mut b, &mut e);
    open(&mut b, &mut e, Sec::Amp);
    click(&mut b, &mut e, pan(Pb::Power));
    for p in [EnvPt::Attack, EnvPt::Decay, EnvPt::Release] {
        let h = pan(Pb::Wave(p));
        let (x, y) = at(&e, h);
        assert_eq!(e.hit(x, y), h, "{p:?} est couverte");
    }
    b.shot(&mut e, "a_depart");
}

/// Une section plus haute que le panneau : son curseur se tire, et
/// s'arrete aux deux bouts.
#[test]
fn le_curseur_du_panneau_se_tire() {
    let mut b = Bench::new(1900, 200);
    let mut e = cell();
    let mut seen = 0;
    for sec in [Sec::Clip, Sec::Feel, Sec::Notes, Sec::Time, Sec::Make] {
        open(&mut b, &mut e, sec);
        let h = pan(Pb::Thumb(0));
        if e.rect_of(h).is_none() {
            continue;
        }
        seen += 1;
        let y0 = at(&e, h).1;
        let (live, end) = drag(&mut b, &mut e, h, (0.0, 20.0), m0());
        assert!(live.is_empty() && end.is_empty(), "defiler n'ecrit rien");
        assert!(at(&e, h).1 > y0, "{sec:?}");
        drag(&mut b, &mut e, h, (0.0, 900.0), m0());
        let low = at(&e, h).1;
        drag(&mut b, &mut e, h, (0.0, 900.0), m0());
        assert_eq!(at(&e, h).1, low, "{sec:?} depasse");
        drag(&mut b, &mut e, h, (0.0, -900.0), m0());
        assert_eq!(at(&e, h).1, y0);
    }
    assert!(seen > 0, "aucune section ne defile a 200 px");
}

/// La rampe se tire dans la voie du bas.
#[test]
fn la_rampe_se_tire_dans_la_voie() {
    let mut b = Bench::new(1900, 420);
    let mut e = cell();
    open(&mut b, &mut e, Sec::Make);
    click(&mut b, &mut e, pan(Pb::Tool(Tool::Ramp)));
    let v = e.pan.make.from;
    let h = pan(Pb::Ramp(0));
    let (_, end) = drag(&mut b, &mut e, h, (0.0, -20.0), m0());
    assert!(end.is_empty() && e.pan.make.from > v);
    let c = e.pan.make.curve;
    drag(&mut b, &mut e, pan(Pb::Ramp(1)), (0.0, 10.0), m0());
    assert!(e.pan.make.curve != c);
    let a = click(&mut b, &mut e, pan(Pb::Apply));
    assert_eq!(a, vec![Act::CellCommit("Ramp")]);
    let first = notes(&e).iter().find(|n| n.qn0 == 0.0).unwrap();
    assert_eq!(first.vel, e.pan.make.from);
}

/// Ce que la vue dit de redessiner suffit : dessine par morceaux, l'ecran est
/// au pixel celui d'un dessin entier, a chaque etape d'une vraie seance. Et
/// tirer une note ne touche pas au panneau.
#[test]
fn le_dessin_par_morceaux_est_exact() {
    struct Screen {
        b: Bench,
        w: i32,
        h: i32,
    }
    impl Screen {
        /// Rend la surface redessinee (px), le panneau compris ou non.
        fn step(&mut self, e: &mut Ed, what: &str) -> Vec<cp_gfx::IRect> {
            let (w, h) = (self.w, self.h);
            let b = &mut self.b;
            let zones = e.take_damage(w, h);
            for r in &zones {
                let mut cv = Canvas::new(&mut b.s, &mut b.k);
                if cv.push_clip(r.x as f32, r.y as f32, r.w as f32, r.h as f32) {
                    e.draw(&mut cv, &mut b.t, &mut b.icons, &b.th, w as f32, h as f32);
                }
            }
            let mut full = Surface::new(w, h);
            let mut cv = Canvas::new(&mut full, &mut b.k);
            e.draw(&mut cv, &mut b.t, &mut b.icons, &b.th, w as f32, h as f32);
            let bad: Vec<(i32, i32)> = (0..full.px.len())
                .filter(|&k| full.px[k] != b.s.px[k])
                .map(|k| (k as i32 % w, k as i32 / w))
                .collect();
            if let Some(p) = bad.first() {
                let d = std::env::temp_dir();
                std::fs::write(d.join("cp_editview_bad.png"), png::encode(&b.s)).unwrap();
                std::fs::write(d.join("cp_editview_good.png"), png::encode(&full)).unwrap();
                panic!("{what} : {} px faux, le premier en {p:?}", bad.len());
            }
            zones
        }
    }
    let (w, h) = (1200, 420);
    let mut s = Screen {
        b: Bench::new(w, h),
        w,
        h,
    };
    let left = |z: &[cp_gfx::IRect], e: &Ed| z.iter().any(|r| r.x < e.pan.right as i32 - 1);
    let mut e = cell();
    s.step(&mut e, "ouvrir");
    // Tirer une note : le panneau (FEEL) ne se redessine pas.
    let (_, x, y) = note_xy(&e, 72, 2.75);
    down(&mut e, x, y, Button::Left, m0());
    s.step(&mut e, "appui");
    for k in 1..6 {
        mv(&mut e, x + 9.0 * k as f32, y, m0());
        let z = s.step(&mut e, "glisser");
        assert!(!z.is_empty() && !left(&z, &e), "{z:?}");
    }
    up(&mut e, x + 45.0, y, Button::Left, m0());
    s.step(&mut e, "lacher");
    // La lecture qui avance ne redessine rien ici (des traits a part).
    e.set_playhead(Some(1.0), true);
    s.step(&mut e, "lecture");
    e.set_playhead(Some(1.1), true);
    assert!(s.step(&mut e, "la tete avance").is_empty());
    e.set_playhead(Some(1.1), false);
    s.step(&mut e, "arret");
    // Un reglage : le panneau et les notes.
    let (x, y) = at(&e, knob(Set::Swing));
    mv(&mut e, x, y, m0());
    s.step(&mut e, "survol d'un reglage");
    down(&mut e, x, y, Button::Left, m0());
    mv(&mut e, x, y - 40.0, m0());
    let z = s.step(&mut e, "tourner");
    assert!(left(&z, &e));
    up(&mut e, x, y - 40.0, Button::Left, m0());
    s.step(&mut e, "tourne");
    // Chaque section, chaque outil, le survol de Time, les choix.
    for sec in Sec::list(false) {
        if !e.shown(*sec) {
            let (x, y) = at(&e, pan(Pb::Rail(*sec)));
            down(&mut e, x, y, Button::Left, m0());
            up(&mut e, x, y, Button::Left, m0());
        }
        s.step(&mut e, sec.name());
        let all: Vec<Hit> = e.boxes.iter().map(|b| b.4).collect();
        for h in all {
            // (Seulement ce qui ne quitte pas la section.)
            let Hit::Pan(p) = h else { continue };
            if matches!(p, Pb::Rail(_) | Pb::Pin(_) | Pb::Seam | Pb::Back) {
                continue;
            }
            let Some(r) = e.rect_of(h) else { continue };
            let (x, y) = (r.0 + r.2 * 0.5, r.1 + r.3 * 0.5);
            if e.hit(x, y) != h {
                continue;
            }
            mv(&mut e, x, y, m0());
            s.step(&mut e, &format!("survol {h:?}"));
            down(&mut e, x, y, Button::Left, m0());
            s.step(&mut e, &format!("appui {h:?}"));
            up(&mut e, x, y, Button::Left, m0());
            s.step(&mut e, &format!("clic {h:?}"));
        }
    }
    // La palette, l'aide, le bord du panneau.
    let (x, y) = (900.0, 150.0);
    down(&mut e, x, y, Button::Right, m0());
    up(&mut e, x, y, Button::Right, m0());
    s.step(&mut e, "palette");
    key(&mut e, vk::ESCAPE, m0());
    s.step(&mut e, "palette fermee");
    eye(&mut e, "Help");
    s.step(&mut e, "aide");
    key(&mut e, vk::ESCAPE, m0());
    s.step(&mut e, "aide fermee");
    let (x, y) = at(&e, pan(Pb::Seam));
    down(&mut e, x, y, Button::Left, m0());
    mv(&mut e, x + 60.0, y, m0());
    s.step(&mut e, "bord");
    up(&mut e, x + 60.0, y, Button::Left, m0());
    s.step(&mut e, "bord lache");
    // Un clip audio : l'enveloppe tiree sur l'onde.
    let au = audio_cell();
    e.info = au.info.clone();
    e.open_audio(au.audio().unwrap().clone(), true);
    s.step(&mut e, "audio");
    let (q0, q1, n) = e.peaks_wanted().unwrap();
    e.set_peaks(q0, q1, guitar(n, q1 - q0));
    e.audio_mut().unwrap().env = Some(Adsr::default());
    e.mark();
    s.step(&mut e, "onde");
    for h in [
        pan(Pb::Wave(EnvPt::Attack)),
        pan(Pb::Wave(EnvPt::Decay)),
        Hit::Gain,
        Hit::EdgeR,
        Hit::FadeOut,
        pan(Pb::Knob(Set::Gain)),
        pan(Pb::Knob(Set::Pan)),
    ] {
        let (x, y) = find_hit(&e, h, w, h_of(&e)).unwrap_or_else(|| panic!("{h:?}"));
        mv(&mut e, x, y, m0());
        s.step(&mut e, &format!("survol {h:?}"));
        down(&mut e, x, y, Button::Left, m0());
        mv(&mut e, x - 20.0, y + 12.0, m0());
        s.step(&mut e, &format!("tire {h:?}"));
        up(&mut e, x - 20.0, y + 12.0, Button::Left, m0());
        s.step(&mut e, &format!("lache {h:?}"));
    }
    mv(&mut e, 700.0, 120.0, m0());
    e.event(&Ev::Leave);
    s.step(&mut e, "la souris s'en va");
}

fn h_of(e: &Ed) -> i32 {
    e.lay.h as i32
}

/// Toute cible du panneau s'explique, et tient dans sa colonne.
#[test]
fn chaque_cible_a_son_infobulle() {
    for (w, h) in [(1900, 420), (1900, 260), (396, 900)] {
        let mut b = Bench::new(w, h);
        for audio in [false, true] {
            for sec in Sec::list(audio) {
                let mut e = if audio { audio_cell() } else { cell() };
                open(&mut b, &mut e, *sec);
                for bx in &e.boxes {
                    let Hit::Pan(p) = bx.4 else { continue };
                    if matches!(p, Pb::Back | Pb::Thumb(_) | Pb::Wave(_)) {
                        continue;
                    }
                    let t = e.label(bx.4);
                    assert!(t.is_some_and(|t| t.is_ascii() || !t.is_empty()), "{p:?}");
                    assert!(bx.0 >= 0.0 && bx.0 + bx.2 <= e.pan.right + 1.0, "{p:?}");
                    assert!(bx.1 + bx.3 <= h as f32 + 0.5, "{p:?}");
                }
            }
        }
    }
}

/// Une case n'a que des notes : sa palette n'offre pas de bend ; un item, si.
#[test]
fn la_palette_d_une_case_est_sans_bend() {
    let mut b = Bench::new(1900, 420);
    for in_cell in [true, false] {
        let mut e = cell();
        if !in_cell {
            e.info = None;
            e.open_midi(riff_midi(false), true);
        }
        b.draw(&mut e);
        down(&mut e, 900.0, 200.0, Button::Right, m0());
        up(&mut e, 900.0, 200.0, Button::Right, m0());
        b.draw(&mut e);
        let tabs: Vec<String> = e
            .boxes
            .iter()
            .filter(|b| matches!(b.4, Hit::PalCat(_)))
            .filter_map(|b| e.label(b.4))
            .collect();
        assert!(tabs.len() >= 8, "{tabs:?}");
        assert_eq!(tabs.iter().any(|t| t.contains("Bend")), !in_cell);
    }
}
