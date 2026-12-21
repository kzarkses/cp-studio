//! Les elements de PATCH (la maquette `Patch.dc.html`) : la palette a
//! gauche, le champ (les noeuds, leurs ports, les cables et leurs poignees),
//! l'inspecteur en bas. L'inspecteur ne cree rien : il pose les panneaux de
//! toujours (la carte d'un effet, la Source, le sequenceur, l'editeur d'un
//! modulateur, le pad, les macros, le clavier).

use cp_fxc::links::mod_window;
use cp_fxc::mods::{self, Cat};
use cp_fxc::roll::AXES;
use cp_fxc::slots::{Band, band_of};
use cp_gfx::Color;
use cp_gfx::text::Align;
use cp_ui::{Icon, Theme, Tokens};

use crate::build::{B, Chip, F, Look, Shade, Tone, src_color};
use crate::patch::{
    CKind, FIELD, Graph, HEAD, House, INSPECT, Kind, Node, PALETTE, PalAct, PortKind, Quad, Sel,
    ZONES, midi_blue, pct,
};
use crate::{Ctl, Data, R, View};

/// La largeur de la palette (la maquette : 168).
const PAL_W: f32 = 168.0;
/// La hauteur de l'inspecteur, au moins (la maquette : 150).
const INSP_H: f32 = 150.0;
/// La colonne de gauche de l'inspecteur.
const INSP_COL: f32 = 150.0;

/// Une famille de la palette.
#[derive(Clone, Debug, PartialEq)]
pub struct PalFam {
    pub label: &'static str,
    pub color: Color,
    pub rows: Vec<PalRow>,
}

/// Une rangee de la palette : un objet (son geste) ou un sous-titre.
#[derive(Clone, Debug, PartialEq)]
pub struct PalRow {
    pub label: String,
    pub icon: Option<Icon>,
    pub color: Option<Color>,
    pub sub: bool,
    pub act: PalAct,
    /// Le geste cree quelque chose (un « + » a droite).
    pub plus: bool,
    pub tip: String,
}

fn item(label: &str, icon: Icon, act: PalAct, plus: bool, tip: &str) -> PalRow {
    PalRow {
        label: label.to_string(),
        icon: Some(icon),
        color: None,
        sub: false,
        act,
        plus,
        tip: tip.to_string(),
    }
}

fn sub(label: &str) -> PalRow {
    PalRow {
        label: label.to_string(),
        icon: None,
        color: None,
        sub: true,
        act: PalAct::Nothing,
        plus: false,
        tip: String::new(),
    }
}

/// Les familles de la palette : ce qui existe, et les gestes qui existent
/// deja (ajouter un effet, un modulateur, le sequenceur, la Source).
pub(crate) fn palette(d: &Data, g: &Graph, tk: &Tokens) -> Vec<PalFam> {
    let c = tk.c;
    let has = |id: &str| g.node(id).is_some();
    let reveal = |id: &str| PalAct::Reveal(id.to_string());
    let mut fx = vec![item(
        "Add effect",
        Icon::Plus,
        PalAct::Do(Ctl::AddFx(false)),
        true,
        "The quick add menu: at the end of the chain",
    )];
    if !d.fx.is_empty() {
        fx.push(sub("This track"));
        for f in d.fx {
            let name = if f.house {
                crate::patch::house_title(&f.name).to_string()
            } else {
                f.name.clone()
            };
            let mut r = item(
                &name,
                if f.house {
                    Icon::AudioLines
                } else {
                    Icon::Puzzle
                },
                reveal(&format!("fx:{}", f.guid)),
                false,
                if f.house {
                    "Ours: it draws its own view in its node"
                } else {
                    "Third-party: its linked params become ports"
                },
            );
            r.color = Some(if f.house { c.accent } else { c.label });
            fx.push(r);
        }
    }
    let shapes_n = d
        .mods
        .iter()
        .filter(|m| m.slot.and_then(Cat::of) == Some(Cat::Shape))
        .count();
    let room = shapes_n < cp_fxc::slots::shapes::SLOTS;
    let notes: Vec<i32> = d
        .mods
        .iter()
        .filter_map(|m| m.slot.filter(|s| Cat::of(*s) == Some(Cat::Note)))
        .collect();
    let add = |cat: Cat| PalAct::Do(Ctl::ModAdd(cat.index()));
    let mut m = vec![
        item(
            "Shape",
            Icon::ShapeSine,
            if room {
                add(Cat::Shape)
            } else {
                PalAct::Nothing
            },
            room,
            "A new shape: a loop, an envelope or steps (16 at most)",
        ),
        item(
            "Note source",
            Icon::Music,
            if notes.len() < 4 {
                add(Cat::Note)
            } else {
                PalAct::Nothing
            },
            notes.len() < 4,
            "A source taken from the notes",
        ),
        item(
            "Global shape",
            Icon::Globe,
            add(Cat::Global),
            true,
            "A new global shape: every track sees it",
        ),
    ];
    let mod_nodes: Vec<&Node> = g
        .nodes
        .iter()
        .filter(|n| matches!(n.kind, Kind::Mod { .. }))
        .collect();
    if !mod_nodes.is_empty() {
        m.push(sub("This track"));
        for n in mod_nodes {
            let mut r = item(
                &n.title,
                match n.modulator_slot() {
                    None => Icon::Globe,
                    Some(s) if crate::shapes::glyph_of(d, Some(s), 0) == Some(false) => {
                        Icon::Activity
                    }
                    _ => Icon::ShapeSine,
                },
                reveal(&n.id),
                false,
                "Show it in the field",
            );
            r.color = Some(n.dot);
            m.push(r);
        }
    }
    let ctl = vec![
        item(
            "Pad",
            Icon::Move,
            reveal("pad"),
            false,
            "The pad: X and Y follow params",
        ),
        item(
            "Macros",
            Icon::SlidersVertical,
            reveal("mac"),
            false,
            "The macros: one output each",
        ),
        item(
            "Roll",
            Icon::Dices,
            reveal("roll"),
            false,
            "ROLL: what it rolls",
        ),
    ];
    let input = vec![
        item(
            "MIDI in",
            Icon::Music,
            reveal("midi"),
            false,
            "The notes of the track",
        ),
        item(
            "Keyboard",
            Icon::Piano,
            if has("keys") {
                reveal("keys")
            } else {
                PalAct::Nothing
            },
            false,
            "The window keyboard (it plays real MIDI)",
        ),
        item(
            "Sequencer",
            Icon::Grid,
            if has("seq") {
                reveal("seq")
            } else {
                PalAct::Do(Ctl::SeqAdd)
            },
            !has("seq"),
            "The sequencer: its notes, and SEQ A / SEQ B as sources",
        ),
        item(
            "Notes",
            Icon::Music,
            if has("notes") {
                reveal("notes")
            } else {
                add(Cat::Note)
            },
            !has("notes"),
            "Sources taken from the notes played",
        ),
    ];
    let ins = vec![
        item(
            "Source",
            Icon::AudioLines,
            if d.source.is_some() {
                reveal("src")
            } else {
                PalAct::Do(Ctl::SourceOn)
            },
            d.source.is_none(),
            "The Source of the WorkStation",
        ),
        item(
            "Sampler",
            Icon::Database,
            PalAct::Nothing,
            false,
            "The Sampler lives in its own window",
        ),
        item(
            "Third-party",
            Icon::Puzzle,
            PalAct::Do(Ctl::AddFx(false)),
            true,
            "An instrument from the quick add menu",
        ),
    ];
    vec![
        PalFam {
            label: "EFFECTS",
            color: c.label,
            rows: fx,
        },
        PalFam {
            label: "MODULATION",
            color: src_color_of(tk, 1),
            rows: m,
        },
        PalFam {
            label: "CONTROL",
            color: src_color_of(tk, -1),
            rows: ctl,
        },
        PalFam {
            label: "INPUT",
            color: midi_blue(),
            rows: input,
        },
        PalFam {
            label: "INSTRUMENTS",
            color: c.accent,
            rows: ins,
        },
    ]
}

fn src_color_of(tk: &Tokens, slot: i32) -> Color {
    crate::build::src_color_tk(tk, slot)
}

/// Le geste d'une rangee de la palette (celle de la derniere image).
pub(crate) fn palette_action(v: &View, f: u8, i: u8) -> PalAct {
    v.patch
        .pal
        .get(f as usize)
        .and_then(|fam| fam.rows.get(i as usize))
        .map_or(PalAct::Nothing, |r| r.act.clone())
}

/// Les rectangles de PATCH : la palette, le champ, l'inspecteur.
pub(crate) fn rects(v: &View, d: &Data, th: &Theme, w: f32, h: f32) -> (R, R, R) {
    let body = crate::build::ws_body(v, w, h);
    let gap = th.s(6.0);
    let pw = th.s(PAL_W).min((body.w * 0.3).floor());
    let pal = R::new(body.x, body.y, pw, body.h);
    let rx = pal.right() + gap;
    let rw = (body.right() - rx).max(0.0);
    let ih = inspector_h(v, d, th, rw, body.h);
    let field = R::new(rx, body.y, rw, (body.h - ih - gap).max(0.0));
    let insp = R::new(rx, field.bottom() + gap, rw, ih);
    (pal, field, insp)
}

/// La hauteur de l'inspecteur : 150 (la maquette), ou ce que demande le
/// panneau qu'il montre (la Source, le sequenceur...), jusqu'a 45 % du corps.
fn inspector_h(v: &View, d: &Data, th: &Theme, w: f32, body_h: f32) -> f32 {
    let base = th.s(INSP_H);
    let max = (body_h * 0.45).floor().max(base);
    let mut probe = B {
        items: Vec::with_capacity(256),
        th,
        tk: Tokens::of(th),
        clip: None,
        dy: 0.0,
    };
    let r = R::new(0.0, 0.0, w, th.s(4000.0));
    let (inner, _) = insp_frame(&probe, r);
    let mut content = [0.0f32; ZONES];
    match insp_body(&mut probe, v, d, inner, &mut content, true) {
        Some(need) => (need + 2.0).clamp(base, max).round(),
        None => base,
    }
}

/// La partie droite de l'inspecteur (ou vont les panneaux) et sa colonne de
/// gauche.
fn insp_frame(b: &B, r: R) -> (R, R) {
    let tk = b.tk;
    let col = R::new(
        r.x + tk.s(10.0),
        r.y + tk.s(8.0),
        tk.s(INSP_COL),
        (r.h - tk.s(16.0)).max(0.0),
    );
    let sx = col.right() + tk.s(12.0);
    let inner = R::new(
        sx + 1.0,
        r.y + 1.0,
        (r.right() - 1.0 - sx - 1.0).max(0.0),
        (r.h - 2.0).max(0.0),
    );
    (inner, col)
}

/// Construit PATCH ; rend la hauteur de contenu des zones qui defilent.
pub(crate) fn build(b: &mut B, v: &View, d: &Data) -> [f32; ZONES] {
    let mut content = [0.0f32; ZONES];
    content[PALETTE as usize] = palette_items(b, v, v.patch.palette);
    field(b, v, d);
    inspector(b, v, d, v.patch.inspector, &mut content);
    content
}

// ---------------------------------------------------------------------------
// La palette

fn palette_items(b: &mut B, v: &View, r: R) -> f32 {
    let tk = b.tk;
    let c = tk.c;
    if r.w < tk.s(40.0) {
        return 0.0;
    }
    b.panel(r, Shade::Card);
    let pad = tk.inset.panel;
    let inner = R::new(r.x + pad, r.y + pad, r.w - 2.0 * pad, r.h - 2.0 * pad);
    b.push(
        R::new(inner.x, inner.y, inner.w, tk.h.lg),
        Ctl::PalFind,
        Look::Find {
            focus: v.patch.find_focus,
            text: v.patch.find.text.clone(),
            caret: v.patch.find.caret(),
        },
        "Find a node (Esc clears)",
    );
    // Le pied de la maquette : glisser un nom sur le champ.
    let fh = tk.h.sm;
    let foot = R::new(inner.x, inner.bottom() - fh, inner.w, fh);
    b.glyph(
        R::new(foot.x + tk.s(4.0), foot.y, tk.s(11.0), fh),
        Icon::Move,
        c.dim,
    );
    b.text(
        R::new(
            foot.x + tk.s(4.0) + tk.s(11.0) + tk.sp.x6,
            foot.y,
            (foot.w - tk.s(21.0)).max(0.0),
            fh,
        ),
        "Drag onto the field",
        F::Small,
        c.dim,
        Align::Left,
    );
    let list = R::new(
        inner.x,
        inner.y + tk.h.lg + tk.sp.x6,
        inner.w,
        (inner.h - tk.h.lg - 2.0 * tk.sp.x6 - fh).max(0.0),
    );
    b.push(list, Ctl::None, Look::Clip(PALETTE), "");
    b.clip = Some(PALETTE);
    b.dy = v.scroll[PALETTE as usize];
    let q = v.patch.find.text.trim().to_lowercase();
    let rh = tk.h.sm;
    let mut y = list.y;
    for (fi, fam) in v.patch.pal.iter().enumerate() {
        let hit =
            |r: &crate::patch_build::PalRow| q.is_empty() || r.label.to_lowercase().contains(&q);
        let n = fam.rows.iter().filter(|r| !r.sub && hit(r)).count();
        if !q.is_empty() && n == 0 {
            continue;
        }
        let open = !q.is_empty() || v.patch.shut & (1 << fi.min(15)) == 0;
        b.push(
            R::new(list.x, y, list.w, rh),
            Ctl::PalFam(fi as u8),
            Look::Pal {
                label: fam.label.to_string(),
                icon: None,
                color: c.dim,
                indent: 0.0,
                count: n.to_string(),
                head: 1,
                open,
                enabled: true,
                plus: false,
            },
            "Click: fold or unfold",
        );
        y += rh;
        if open {
            let mut in_sub = false;
            for (ri, row) in fam.rows.iter().enumerate() {
                if row.sub {
                    // Un sous-titre, s'il a des rangees montrees.
                    let any = fam.rows[ri + 1..].iter().take_while(|r| !r.sub).any(hit);
                    in_sub = true;
                    if !any {
                        continue;
                    }
                    let k = fam.rows[ri + 1..]
                        .iter()
                        .take_while(|r| !r.sub)
                        .filter(|r| hit(r))
                        .count();
                    b.push(
                        R::new(list.x, y, list.w, rh),
                        Ctl::None,
                        Look::Pal {
                            label: row.label.clone(),
                            icon: None,
                            color: c.dim,
                            indent: tk.s(10.0),
                            count: k.to_string(),
                            head: 2,
                            open: true,
                            enabled: true,
                            plus: false,
                        },
                        "",
                    );
                    y += rh;
                    continue;
                }
                if !hit(row) {
                    continue;
                }
                let enabled = row.act != PalAct::Nothing;
                b.push(
                    R::new(list.x, y, list.w, rh),
                    Ctl::PalItem(fi as u8, ri as u8),
                    Look::Pal {
                        label: row.label.clone(),
                        icon: row.icon,
                        color: row.color.unwrap_or(fam.color),
                        indent: tk.s(if in_sub { 26.0 } else { 15.0 }),
                        count: String::new(),
                        head: 0,
                        open: false,
                        enabled,
                        plus: row.plus,
                    },
                    &if enabled {
                        format!("{}\nClick, or drag onto the field", row.tip)
                    } else {
                        row.tip.clone()
                    },
                );
                y += rh;
            }
        }
        y += tk.sp.x4;
    }
    b.clip = None;
    b.dy = 0.0;
    y - list.y
}

// ---------------------------------------------------------------------------
// Le champ

/// Ce qui est allume quand quelque chose est choisi (la maquette : le reste
/// s'estompe).
struct Lit {
    any: bool,
    sel_cable: Option<String>,
    sel_node: Option<String>,
    hot: Vec<bool>,
    nodes: Vec<bool>,
    roll: bool,
}

fn lit(v: &View, g: &Graph) -> Lit {
    let sel_cable = v.patch.sel_cable().map(str::to_string);
    let sel_node = v.patch.sel_node().map(str::to_string);
    let any = sel_cable.is_some() || sel_node.is_some();
    let sel_idx = sel_node.as_deref().and_then(|n| g.index(n));
    let hot: Vec<bool> = g
        .cables
        .iter()
        .map(|c| match (&sel_cable, sel_idx) {
            (Some(id), _) => c.id == *id,
            (None, Some(i)) => c.from.0 == i || c.to.0 == i,
            _ => false,
        })
        .collect();
    let mut nodes = vec![!any; g.nodes.len()];
    if let Some(i) = sel_idx {
        nodes[i] = true;
    }
    for (c, h) in g.cables.iter().zip(&hot) {
        if *h {
            nodes[c.from.0] = true;
            nodes[c.to.0] = true;
        }
    }
    Lit {
        any,
        roll: sel_node.as_deref() == Some("roll"),
        sel_cable,
        sel_node,
        hot,
        nodes,
    }
}

/// Une boite autour d'une ligne brisee (son epaisseur en plus).
fn bbox(pts: &[(f32, f32)], pad: f32) -> R {
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for p in pts {
        x0 = x0.min(p.0);
        y0 = y0.min(p.1);
        x1 = x1.max(p.0);
        y1 = y1.max(p.1);
    }
    R::new(x0 - pad, y0 - pad, x1 - x0 + 2.0 * pad, y1 - y0 + 2.0 * pad)
}

fn overlaps(a: R, b: R) -> bool {
    a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom()
}

fn field(b: &mut B, v: &View, d: &Data) {
    let cam = v.patch.cam;
    let f = cam.field;
    if f.w < 2.0 || f.h < 2.0 {
        return;
    }
    let g = &v.patch.graph;
    let tk = b.tk;
    // Le champ coupe tout ce qu'il porte.
    b.push(f, Ctl::None, Look::Clip(FIELD), "");
    // Les elements du champ suivent le zoom : leurs jetons aussi.
    let mut zt = b.th.clone();
    zt.scale = cam.k;
    let mut fb = B {
        items: std::mem::take(&mut b.items),
        th: &zt,
        tk: Tokens::of(&zt),
        clip: Some(FIELD),
        dy: 0.0,
    };
    let ftk = fb.tk;
    let step = 16.0 * cam.k;
    fb.push(
        f,
        Ctl::PatchField,
        Look::Grid {
            ox: cam.sx(0.0),
            oy: cam.sy(0.0),
            step,
        },
        "Click in the empty field: nothing chosen · middle-drag: move · wheel: scroll (Alt: sideways) · Ctrl or Shift + wheel: zoom",
    );
    let lt = lit(v, g);
    // Les cables : les estompes d'abord, ceux qui sont allumes par-dessus.
    let mut order: Vec<usize> = (0..g.cables.len()).collect();
    order.sort_by_key(|&i| lt.hot[i]);
    for &i in &order {
        let c = &g.cables[i];
        let hot = lt.hot[i];
        let roll = matches!(c.kind, CKind::Roll { .. });
        let (mut col, mut w, mut alpha) = match &c.kind {
            CKind::Audio => (ftk.c.faint, 2.5, 1.0),
            CKind::Midi => (midi_blue(), 1.4, 1.0),
            CKind::Roll { .. } => (ftk.c.dim, 1.2, 0.55),
            _ => (c.color, 1.8, if c.off { 0.5 } else { 1.0 }),
        };
        if matches!(c.kind, CKind::Audio) && hot {
            col = ftk.c.accent;
        }
        if roll && (hot || lt.roll) {
            col = ftk.c.accent;
            alpha = 0.95;
        }
        if lt.any && !hot && !(roll && lt.roll) {
            alpha = if roll { 0.14 } else { 0.18 };
        }
        if hot && !roll {
            w += 0.6;
        }
        let pts: Vec<(f32, f32)> = c.pts.iter().map(|p| cam.pt(*p)).collect();
        let r = bbox(&pts, ftk.stroke(5.0).max(4.0));
        if !overlaps(r, f) {
            continue;
        }
        fb.push(
            r,
            Ctl::PatchCable(c.id.clone()),
            Look::Cable {
                pts,
                color: col,
                width: ftk.stroke(w),
                dash: roll,
                halo: hot && !roll,
                alpha,
            },
            &format!(
                "{}{}\nClick: choose · Delete: remove · right-click: the param menu",
                crate::patch::cable_name(g, c),
                if c.kind.has_depth() {
                    format!("  {}", pct(c.depth))
                } else {
                    String::new()
                }
            ),
        );
    }
    // Les noeuds.
    for (i, n) in g.nodes.iter().enumerate() {
        let nr = cam.rect(n.x, n.y, n.w, n.h);
        if !overlaps(nr, f) {
            continue;
        }
        node_items(&mut fb, v, d, g, i, &lt);
        if !lt.nodes[i] {
            fb.push(nr, Ctl::None, Look::Veil, "");
        }
    }
    // Les ports, par-dessus les noeuds.
    let feeds = |ni: usize, pi: usize| -> Option<Color> {
        g.cables
            .iter()
            .find(|c| c.to == (ni, pi) && !matches!(c.kind, CKind::Roll { .. }))
            .map(|c| c.color)
    };
    let used = |ni: usize, pi: usize| g.cables.iter().any(|c| c.from == (ni, pi));
    let rolled_in = |ni: usize, pi: usize| {
        g.cables
            .iter()
            .any(|c| c.to == (ni, pi) && matches!(c.kind, CKind::Roll { .. }))
    };
    for (ni, n) in g.nodes.iter().enumerate() {
        let alpha = if lt.nodes[ni] { 1.0 } else { 0.42 };
        for (pi, p) in n.ports.iter().enumerate() {
            let (px, py) = cam.pt(n.port_at(pi));
            let hr = ftk.s(8.0).max(5.0);
            let pr = R::new(px - hr, py - hr, 2.0 * hr, 2.0 * hr);
            if !overlaps(pr, f) {
                continue;
            }
            let (ring, fill, rad) = match p.kind {
                PortKind::AudioIn | PortKind::AudioOut => {
                    (ftk.c.seam, ftk.c.key_white, ftk.stroke(4.0))
                }
                PortKind::NotesIn | PortKind::NotesOut => {
                    (midi_blue(), ftk.c.field, ftk.stroke(3.25))
                }
                PortKind::Out(s) => {
                    let col = src_color(fb.th, s);
                    (
                        col,
                        if used(ni, pi) { col } else { ftk.c.field },
                        ftk.stroke(3.25),
                    )
                }
                PortKind::Roll => {
                    let col = if lt.roll { ftk.c.accent } else { ftk.c.dim };
                    (
                        col,
                        if lt.roll { col } else { ftk.c.field },
                        ftk.stroke(3.5),
                    )
                }
                PortKind::Param => (
                    feeds(ni, pi).unwrap_or(ftk.c.faint),
                    ftk.c.field,
                    ftk.stroke(3.25),
                ),
            };
            let glow =
                (lt.roll && p.kind == PortKind::Param && rolled_in(ni, pi)).then_some(ftk.c.accent);
            let side = if matches!(
                p.kind,
                PortKind::Param | PortKind::NotesIn | PortKind::AudioIn
            ) {
                "in"
            } else {
                "out"
            };
            fb.push(
                pr,
                Ctl::PatchPort(n.id.clone(), pi as u16),
                Look::Port {
                    ring,
                    fill,
                    r: rad,
                    glow,
                    alpha,
                },
                &if p.kind.slot().is_some() {
                    format!("{} · {side}\nDrag onto a param, or onto a node", p.name)
                } else {
                    format!("{} · {side}", p.name)
                },
            );
        }
    }
    // Les poignees de profondeur et leur valeur.
    for (i, c) in g.cables.iter().enumerate() {
        if !c.kind.has_depth() {
            continue;
        }
        let (hx, hy) = cam.pt(c.handle);
        let hs = ftk.s(14.0).max(8.0);
        let hr = R::new(hx - hs / 2.0, hy - hs / 2.0, hs, hs);
        if !overlaps(hr, f) {
            continue;
        }
        let hot = lt.hot[i];
        let alpha = if lt.any && !hot { 0.25 } else { 1.0 };
        let txt = pct(c.depth);
        let tw = (ftk.text_w(F::Small, &txt) + 2.0 * ftk.s(5.0)).ceil();
        let th = ftk.s(16.0);
        let (tx, ty) = match c.quad {
            Quad::UpRight => (hx + ftk.s(9.0), hy - ftk.s(22.0)),
            Quad::UpLeft => (hx - ftk.s(9.0) - tw, hy - ftk.s(22.0)),
            Quad::DownLeft => (hx - ftk.s(9.0) - tw, hy + ftk.s(6.0)),
        };
        fb.push(
            hr,
            Ctl::PatchHandle(c.id.clone()),
            Look::Handle {
                color: c.color,
                ring: lt.sel_cable.as_deref() == Some(c.id.as_str()),
                alpha,
            },
            &format!(
                "Depth {}  {txt}\nDrag: the depth (Shift: fine) · click: choose the cable · double-click: zero",
                crate::patch::cable_name(g, c)
            ),
        );
        fb.push(
            R::new(tx, ty, tw, th),
            Ctl::None,
            Look::Tag {
                text: txt,
                color: c.color,
                alpha,
            },
            "",
        );
    }
    // Le lien qu'on tire.
    if let Some((slot, a, z)) = v.patch.link {
        let dx = ((z.0 - a.0).abs() / 2.0).max(ftk.s(30.0));
        let pts: Vec<(f32, f32)> = (0..=24)
            .map(|j| {
                crate::patch::bz(
                    [
                        a,
                        (a.0, a.1 + dx * 0.0 + (z.1 - a.1) / 2.0),
                        (z.0 - dx, z.1),
                        z,
                    ],
                    j as f32 / 24.0,
                )
            })
            .collect();
        let r = bbox(&pts, ftk.s(5.0));
        fb.push(
            r,
            Ctl::None,
            Look::Cable {
                pts,
                color: src_color(fb.th, slot),
                width: ftk.stroke(2.0),
                dash: false,
                halo: true,
                alpha: 1.0,
            },
            "",
        );
        // Sur la poignee de profondeur d'un lien : lacher ici module son
        // montant (« Shape 1 amount »).
        if let Ctl::PatchHandle(id) = &v.hover {
            if let Some(CKind::Mod { slot: s, .. }) = g.cable(id).map(|c| &c.kind) {
                let t = format!("{} amount", crate::build::label_of(d, *s));
                let tw = (ftk.text_w(F::Small, &t) + 2.0 * ftk.s(5.0)).ceil();
                fb.push(
                    R::new(z.0 + ftk.s(12.0), z.1 + ftk.s(8.0), tw, ftk.s(16.0)),
                    Ctl::None,
                    Look::Tag {
                        text: t,
                        color: ftk.c.value,
                        alpha: 1.0,
                    },
                    "",
                );
            }
        }
    }
    b.items = fb.items;
    b.clip = None;
    // Par-dessus le champ, hors zoom : la legende, le zoom, cadrer.
    let lh = tk.s(18.0);
    b.push(
        R::new(
            f.x + tk.s(12.0),
            f.bottom() - tk.s(10.0) - lh,
            crate::patch_draw::legend_w(&tk)
                .min(f.w - tk.s(170.0))
                .max(0.0),
            lh,
        ),
        Ctl::None,
        Look::Legend {
            modc: src_color(b.th, 1),
            padx: src_color(b.th, -1),
            pady: src_color(b.th, -2),
        },
        "",
    );
    let bh = tk.s(22.0);
    let by = f.bottom() - tk.s(8.0) - bh;
    let mut x = f.right() - tk.s(8.0) - bh;
    b.icon_chip(
        R::new(x, by, bh, bh),
        Ctl::PatchFit,
        Icon::Maximize,
        false,
        "Frame the whole track",
    );
    let zt = format!("{:.0} %", v.patch.zoom * 100.0);
    let zw = b.menu_w(&zt);
    x -= tk.sp.x4 + zw;
    b.push(
        R::new(x, by, zw, bh),
        Ctl::PatchZoom,
        Look::Menu {
            label: zt,
            on: false,
            enabled: true,
            small: false,
        },
        "Zoom of the field · click: back to 100 % (Ctrl or Shift + wheel: zoom)",
    );
    x -= tk.sp.x4 + bh;
    b.icon_chip(
        R::new(x, by, bh, bh),
        Ctl::PatchArrange,
        Icon::Refresh,
        false,
        "Re-arrange: forget the moved nodes",
    );
}

/// Les elements d'un noeud : sa carte, sa bande de titre, son corps, ses
/// rangees de parametres.
fn node_items(b: &mut B, v: &View, d: &Data, g: &Graph, i: usize, lt: &Lit) {
    let cam = v.patch.cam;
    let n = &g.nodes[i];
    let tk = b.tk;
    let c = tk.c;
    let at = |dx: f32, dy: f32, w: f32, h: f32| cam.rect(n.x + dx, n.y + dy, w, h);
    let sel = lt.sel_node.as_deref() == Some(n.id.as_str());
    b.push(
        at(0.0, 0.0, n.w, n.h),
        Ctl::PatchNode(n.id.clone()),
        Look::Node {
            sel,
            head: HEAD * cam.k,
        },
        &node_tip(n),
    );
    // La bande de titre : le point de sa couleur (le de de ROLL), le nom, son
    // sous-titre, une icone a droite.
    let mut x = 6.0;
    if matches!(n.kind, Kind::Roll) {
        b.glyph(at(x, 5.0, 12.0, 12.0), Icon::Dices, c.accent);
        x += 17.0;
    } else {
        b.push(
            at(x, 7.5, 7.0, 7.0),
            Ctl::None,
            Look::Dot {
                color: n.dot,
                hollow: matches!(n.kind, Kind::Mod { slot: None, .. })
                    || matches!(n.kind, Kind::Fx { enabled: false, .. }),
            },
            "",
        );
        x += 12.0;
    }
    let role = if n.caps { F::Band } else { F::LabelBold };
    let right_w = match n.kind {
        Kind::Fx { house: None, .. } | Kind::Mod { .. } | Kind::Source => 18.0,
        Kind::Roll => 24.0,
        Kind::Pad => 40.0,
        _ => 0.0,
    };
    let room = (n.w - x - 4.0 - right_w).max(0.0);
    let tw0 = (tk.text_w(role, &n.title) / cam.k.max(0.1) + 2.0).min(room);
    b.text(at(x, 0.0, tw0, HEAD), &n.title, role, c.bright, Align::Left);
    if !n.sub.is_empty() {
        let sx = x + tw0 + 4.0;
        b.text(
            at(sx, 0.0, (n.w - sx - 4.0 - right_w).max(0.0), HEAD),
            &n.sub,
            F::Small,
            c.dim,
            Align::Left,
        );
    }
    match &n.kind {
        Kind::Fx { house: None, .. } => {
            b.glyph(at(n.w - 17.0, 5.5, 11.0, 11.0), Icon::Puzzle, c.dim);
        }
        Kind::Mod { slot, id } => {
            // Un global : le globe d'accent apres son nom.
            if slot.is_some() && d.mods.iter().any(|m| m.slot == *slot && m.global()) {
                b.glyph(at(x + tw0 + 3.0, 5.5, 11.0, 11.0), Icon::Globe, c.accent);
            }
            // Le glyphe de son mode (la maquette) : une boucle ou une
            // enveloppe ; le globe pour un global pas encore ici.
            match (slot, crate::shapes::glyph_of(d, *slot, *id)) {
                (None, _) => b.glyph(at(n.w - 18.0, 5.0, 12.0, 12.0), Icon::Globe, c.dim),
                (_, Some(loops)) => b.push(
                    at(n.w - 17.0, 5.5, 11.0, 11.0),
                    Ctl::None,
                    Look::ModeGlyph {
                        loops,
                        color: c.dim,
                    },
                    "",
                ),
                _ => {}
            }
        }
        Kind::Source => {
            b.icon_btn(
                at(n.w - 21.0, 3.0, 18.0, 16.0),
                Ctl::PatchToPanels,
                Icon::Maximize,
                false,
                "Open the Source in PANELS (its inner grid will come here)",
            );
        }
        Kind::Roll => {
            let k = g
                .cables
                .iter()
                .filter(|c| matches!(c.kind, CKind::Roll { .. }))
                .count();
            b.text(
                at(n.w - 24.0, 0.0, 18.0, HEAD),
                &k.to_string(),
                F::Small,
                c.dim,
                Align::Right,
            );
        }
        Kind::Pad => {
            let nav = match d.t.pad.nav {
                cp_fxc::model::Nav::Manual => Icon::Hand,
                cp_fxc::model::Nav::Walk => Icon::Footprints,
                cp_fxc::model::Nav::Figures => Icon::Spline,
            };
            b.glyph(at(x + tw0 + 4.0, 5.5, 11.0, 11.0), nav, c.dim);
            b.text(
                at(78.0, 0.0, 12.0, HEAD),
                "X",
                F::Micro,
                src_color(b.th, -1),
                Align::Center,
            );
            b.text(
                at(102.0, 0.0, 12.0, HEAD),
                "Y",
                F::Micro,
                src_color(b.th, -2),
                Align::Center,
            );
        }
        _ => {}
    }
    // Le corps.
    match &n.kind {
        Kind::Midi | Kind::Keys => {
            let (ic, label) = if matches!(n.kind, Kind::Midi) {
                (Icon::Music, "Track")
            } else {
                (Icon::Piano, "Keyboard")
            };
            b.glyph(at(6.0, 27.0, 12.0, 18.0), ic, midi_blue());
            b.text(
                at(24.0, 27.0, n.w - 28.0, 18.0),
                label,
                F::Label,
                c.text,
                Align::Left,
            );
        }
        Kind::Seq => {
            if let Some(j) = d.seq {
                let b0 = crate::panels::lane_base(0);
                let b1 = crate::panels::lane_base(1);
                b.push(
                    at(6.0, 28.0, n.w - 12.0, 28.0),
                    Ctl::None,
                    Look::SeqMini {
                        trig: (0..16).map(|k| j.r(b0 + k) > 0.5).collect(),
                        pitch: (0..16).map(|k| j.n(b1 + k) as f32).collect(),
                        play: j.enabled.then(|| crate::panels::lane_pos(j, 0)),
                    },
                    "",
                );
            }
            for (k, l) in ["SEQ A", "SEQ B"].iter().enumerate() {
                b.text(
                    at(0.0, 60.0 + 16.0 * k as f32, n.w - 9.0, 16.0),
                    l,
                    F::Small,
                    c.text,
                    Align::Right,
                );
            }
        }
        Kind::Notes => {
            for (k, l) in mods::NOTE_NAMES.iter().enumerate() {
                let y = 26.0 + 16.0 * k as f32;
                let lw = tk.text_w(F::Small, l) / cam.k.max(0.1);
                b.text(
                    at(0.0, y, n.w - 9.0, 16.0),
                    l,
                    F::Small,
                    c.text,
                    Align::Right,
                );
                let slot = 231 + k as i32;
                b.push(
                    at(n.w - 9.0 - lw - 6.0 - 26.0, y + 3.0, 26.0, 10.0),
                    Ctl::None,
                    Look::Spark {
                        pts: crate::draw::note_pts(slot).to_vec(),
                        color: src_color(b.th, slot),
                    },
                    "",
                );
            }
        }
        Kind::Source => {
            let rows = crate::source::summary(d);
            for (k, (name, sub_t, disp)) in rows.into_iter().enumerate() {
                let y = HEAD + 4.0 + 20.0 * k as f32;
                b.text(
                    at(10.0, y, 44.0, 18.0),
                    &name,
                    F::Band,
                    c.bright,
                    Align::Left,
                );
                b.text(at(60.0, y, 60.0, 18.0), sub_t, F::Small, c.dim, Align::Left);
                b.push(
                    at(n.w - 10.0 - 44.0, y + 2.0, 44.0, 14.0),
                    Ctl::None,
                    Look::Display(Box::new(disp)),
                    "",
                );
            }
            b.panel(
                at(0.0, n.lines_y - 2.0, n.w, 1.0 / cam.k.max(0.1)),
                Shade::Rule,
            );
        }
        Kind::Fx { guid, house, .. } => {
            if let Some(h @ (House::Filter | House::Eq3)) = house {
                if let Some(f) = d.fx.iter().find(|f| f.guid == *guid) {
                    b.push(
                        at(6.0, HEAD + 6.0, n.w - 12.0, 44.0),
                        Ctl::None,
                        response(d, f, *h),
                        "",
                    );
                }
            }
        }
        Kind::Out => {
            let pk = d.peak.unwrap_or(0.0);
            b.push(
                at(6.0, 28.0, n.w - 12.0, 38.0),
                Ctl::None,
                Look::Meter { peak: pk },
                "",
            );
            let db = if pk < 1e-5 {
                "-inf dB".to_string()
            } else {
                format!("{:.1} dB", 20.0 * pk.log10())
            };
            b.text(
                at(0.0, 68.0, n.w, 14.0),
                &db,
                F::Small,
                c.dim,
                Align::Center,
            );
        }
        Kind::Mod { slot, id } => {
            let (pts, phase, mode, rate) = mod_shape(d, *slot, *id);
            let on = slot.is_some_and(|s| crate::shapes::row_of(d, s).is_none_or(|m| m.on));
            b.push(
                at(6.0, 28.0, n.w - 12.0, 40.0),
                Ctl::None,
                Look::Wave {
                    pts,
                    color: if on { n.dot } else { c.disabled },
                    phase,
                },
                "",
            );
            b.text(
                at(7.0, 72.0, 70.0, 16.0),
                &mode,
                F::Micro,
                c.dim,
                Align::Left,
            );
            b.text(
                at(50.0, 72.0, n.w - 57.0, 16.0),
                &rate,
                F::Small,
                c.text,
                Align::Right,
            );
        }
        Kind::Macros => {
            let nm = n
                .ports
                .iter()
                .filter(|p| matches!(p.kind, PortKind::Out(_)))
                .count();
            for k in 1..=nm {
                let x0 = 7.0 + 40.0 * (k - 1) as f32;
                let i = k - 1;
                b.mini_knob(
                    at(x0 + 6.0, 26.0, 28.0, 28.0),
                    Ctl::Macro(k as u8),
                    d.macros.get(i).copied().unwrap_or(0.0),
                    &format!("{:.0} %", d.macros.get(i).copied().unwrap_or(0.0) * 100.0),
                    d.bridge,
                    false,
                    "Drag: the macro · its output: drag it onto a param",
                );
                let name = d.t.macro_name(k);
                let name = if name == format!("MACRO {k}") {
                    format!("Macro {k}")
                } else {
                    name
                };
                b.text(
                    at(x0, 55.0, 40.0, 12.0),
                    &name,
                    F::Tiny,
                    c.dim,
                    Align::Center,
                );
            }
        }
        Kind::Pad => {
            let p = &d.t.pad;
            b.push(
                at(6.0, 28.0, 84.0, 84.0),
                Ctl::None,
                Look::MiniPad {
                    x: p.x,
                    y: p.y,
                    zone: p.has_zone().then(|| p.zone_ordered()),
                },
                "",
            );
            for (k, (val, col)) in [(p.x, src_color(b.th, -1)), (p.y, src_color(b.th, -2))]
                .into_iter()
                .enumerate()
            {
                let y = 30.0 + 18.0 * k as f32;
                b.push(
                    at(96.0, y + 4.0, 6.0, 6.0),
                    Ctl::None,
                    Look::Dot {
                        color: col,
                        hollow: false,
                    },
                    "",
                );
                b.text(
                    at(106.0, y, n.w - 110.0, 14.0),
                    &format!("{val:.2}"),
                    F::Small,
                    c.text,
                    Align::Left,
                );
            }
        }
        Kind::Roll => {
            b.button_ex(
                at(6.0, 28.0, n.w - 12.0, 24.0),
                Ctl::Roll,
                "ROLL",
                None,
                true,
                true,
                Tone::Accent,
                &format!(
                    "Roll every armed axis ({} of 8 armed)",
                    d.roll.armed_count()
                ),
            );
            let aw = (n.w - 12.0 - 3.0 * 3.0) / 4.0;
            for (k, a) in AXES.iter().enumerate() {
                b.chip_k(
                    at(
                        6.0 + (aw + 3.0) * (k % 4) as f32,
                        56.0 + 21.0 * (k / 4) as f32,
                        aw,
                        18.0,
                    ),
                    Ctl::RollAxis(k as u8),
                    a.chip(),
                    d.roll.armed[k],
                    true,
                    Chip::Axis,
                    &format!("{} — click to arm", a.tip()),
                );
            }
        }
    }
    // Les rangees de parametres.
    let sel_target = lt
        .sel_cable
        .as_deref()
        .and_then(|id| g.cable(id))
        .and_then(|cb| (cb.to.0 == i).then(|| g.nodes[i].ports[cb.to.1].key.clone()));
    for (k, l) in n.lines.iter().enumerate() {
        let y = n.lines_y + n.line_h * k as f32;
        let roll_on = lt.roll && l.rolled;
        let target = sel_target.as_deref() == Some(l.key.as_str());
        if roll_on || target {
            b.panel(
                at(1.0, y, n.w - 2.0, n.line_h),
                Shade::Flat(
                    if roll_on {
                        c.accent.fade(0.18)
                    } else {
                        c.raised
                    },
                    0,
                ),
            );
        }
        let mut x = 9.0;
        if !l.prefix.is_empty() {
            let pw = tk.text_w(F::Micro, &l.prefix) / cam.k.max(0.1) + 2.0;
            b.text(
                at(x, y, pw, n.line_h),
                &l.prefix,
                F::Micro,
                c.dim,
                Align::Left,
            );
            x += pw + 4.0;
        }
        let mut right = n.w - 7.0;
        if l.rolled {
            right -= 11.0;
            b.glyph(
                at(right, y + (n.line_h - 10.0) / 2.0, 10.0, 10.0),
                Icon::Dices,
                if roll_on { c.accent } else { c.faint },
            );
            right -= 3.0;
        }
        if let Some(axis) = l.pad {
            right -= 9.0;
            b.text(
                at(right, y, 9.0, n.line_h),
                if axis == 0 { "X" } else { "Y" },
                F::Micro,
                src_color(b.th, -1 - axis as i32),
                Align::Center,
            );
            right -= 3.0;
        }
        b.text(
            at(x, y, (right - x).max(0.0), n.line_h),
            &l.name,
            F::Label,
            if roll_on || target {
                c.bright
            } else {
                c.text_hi
            },
            Align::Left,
        );
    }
    if n.expose {
        let y = n.lines_y + n.line_h * n.lines.len() as f32;
        let w = tk.text_w(F::Small, "param") / cam.k.max(0.1) + 22.0;
        b.button_ex(
            at(6.0, y, w, 16.0),
            Ctl::PatchExpose(n.id.clone()),
            "param",
            Some(Icon::Plus),
            false,
            true,
            Tone::Quiet,
            "Show one more param in the node",
        );
        if matches!(n.kind, Kind::Source) {
            b.text(
                at(9.0, y + 18.0, n.w - 12.0, 16.0),
                "Double-click: open",
                F::Small,
                c.dim,
                Align::Left,
            );
        }
    }
}

fn node_tip(n: &Node) -> String {
    match &n.kind {
        Kind::Midi => "MIDI IN: the notes of the track".into(),
        Kind::Keys => "The window keyboard: real MIDI".into(),
        Kind::Seq => "The sequencer: its notes, and SEQ A / SEQ B as sources".into(),
        Kind::Notes => "Sources taken from the notes played".into(),
        Kind::Source => "The Source · double-click: open it in PANELS".into(),
        Kind::Fx { house: Some(_), .. } => format!(
            "{} · ours: its own view in the node\nDouble-click: its window · right-click: its menu",
            n.title
        ),
        Kind::Fx { .. } => format!(
            "{} · third-party: only the modulated, pad-tracked or rolled params have a port\nDouble-click: its window · right-click: its menu",
            n.title
        ),
        Kind::Out => "The output of the track".into(),
        Kind::Mod { slot: None, .. } => format!("{} · global, not on this track yet", n.title),
        Kind::Mod { .. } => format!(
            "{}\nDrag its output onto a param · right-click: its menu",
            n.title
        ),
        Kind::Pad => "The Constellation pad: X and Y follow params".into(),
        Kind::Macros => "The macros of the track: one output each".into(),
        Kind::Roll => "ROLL · its dashed lines show what it touches".into(),
    }
}

/// La forme d'un modulateur dans son noeud : ses points (y vers le haut),
/// ou il en est, son mode, sa vitesse.
type ModShape = (Vec<(f32, f32)>, Option<(f32, f32)>, String, String);

/// La forme d'un modulateur dans son noeud (voir [`ModShape`]) : ses
/// vrais points, sa tete de lecture, son mode, sa vitesse ou sa duree.
fn mod_shape(d: &Data, slot: Option<i32>, id: u32) -> ModShape {
    let row = match slot {
        Some(s) => crate::shapes::row_of(d, s),
        None => d.mods.iter().find(|m| m.id == id && m.global()),
    };
    match row.and_then(|m| m.shape.as_ref()) {
        Some(s) => (
            crate::shapes::wave_pts(s, 64),
            slot.and_then(|sl| crate::shapes::head(d, sl)),
            if slot.is_none() {
                "GLOBAL".into()
            } else {
                s.mode.label().into()
            },
            crate::shapes::rate_text(s),
        ),
        None => (
            vec![(0.0, 0.5), (1.0, 0.5)],
            None,
            slot.map_or("GLOBAL".into(), cp_fxc::slots::long_label),
            "—".into(),
        ),
    }
}

/// La valeur jouee (0..1) d'un parametre d'un effet par son rang.
fn live(f: &crate::FxRow, i: usize, def: f64) -> f64 {
    f.params
        .iter()
        .find(|p| p.index == i)
        .map_or(def, |p| p.live)
}

/// La reponse d'un effet maison : le filtre (Simper, LP-BP-HP-Notch en
/// continu) ou l'egaliseur a trois bandes. x de 20 Hz a 20 kHz, y vers le
/// bas.
fn response(d: &Data, f: &crate::FxRow, h: House) -> Look {
    let fx = |t: f64| 20.0 * 1000f64.powf(t);
    match h {
        House::Filter => {
            let cut = live(f, 0, 0.5);
            let fc = fx(cut);
            let q = 0.5 * 50f64.powf(live(f, 1, 0.2).clamp(0.0, 1.0));
            let m = live(f, 2, 0.0).clamp(0.0, 1.0) * 3.0;
            let line = (0..=96)
                .map(|i| {
                    let t = i as f64 / 96.0;
                    let xr = fx(t) / fc;
                    let den = ((1.0 - xr * xr).powi(2) + (xr / q).powi(2))
                        .sqrt()
                        .max(1e-9);
                    let mags = [
                        1.0 / den,
                        (xr / q) / den,
                        xr * xr / den,
                        (1.0 - xr * xr).abs() / den,
                    ];
                    let k = (m.floor() as usize).min(2);
                    let fr = m - k as f64;
                    let mag = mags[k] * (1.0 - fr) + mags[(k + 1).min(3)] * fr;
                    let db = 20.0 * mag.max(1e-6).log10();
                    (
                        t as f32,
                        ((14.0 - db * 44.0 / 48.0).clamp(2.0, 58.0) / 60.0) as f32,
                    )
                })
                .collect();
            // La bande que la modulation parcourt (la coupure menee).
            let key = cp_fxc::model::pkey(&f.guid, 0);
            let band = d.t.params.get(&key).filter(|p| p.sel).and_then(|ps| {
                let s = ps.srcs.first()?;
                let c = crate::build::link_center(d, s.slot, s.pol);
                let (lo, hi) = mod_window(ps.base, ps.span(0, d.t.pad.gesture_range), c);
                Some((lo as f32, hi as f32))
            });
            Look::Response {
                line,
                band,
                mark: Some(cut as f32),
            }
        }
        _ => {
            let g = |i: usize| -24.0 + 36.0 * live(f, i, 24.0 / 36.0);
            let (lo, mid, hi) = (g(0), g(1), g(2));
            let lf = 40.0 * 25f64.powf(live(f, 3, 0.5));
            let hf = 1000.0 * 12f64.powf(live(f, 4, 0.5));
            let line = (0..=96)
                .map(|i| {
                    let t = i as f64 / 96.0;
                    let fr = fx(t);
                    let wl = 1.0 / (1.0 + (fr / lf).powi(4));
                    let wh = 1.0 / (1.0 + (hf / fr).powi(4));
                    let wm = (1.0 - wl - wh).max(0.0);
                    let db = lo * wl + hi * wh + mid * wm;
                    (t as f32, (0.5 - db / 56.0).clamp(0.04, 0.96) as f32)
                })
                .collect();
            Look::Response {
                line,
                band: None,
                mark: None,
            }
        }
    }
}

// ---------------------------------------------------------------------------
// L'inspecteur

fn inspector(b: &mut B, v: &View, d: &Data, r: R, content: &mut [f32; ZONES]) {
    let tk = b.tk;
    let c = tk.c;
    if r.w < tk.s(40.0) || r.h < tk.s(40.0) {
        return;
    }
    b.panel(r, Shade::Card);
    let (inner, col) = insp_frame(b, r);
    // La colonne de gauche : le point, le nom, son genre, ce qu'il faut
    // savoir ; les boutons en bas.
    let (dot, title, kind, info, buttons) = insp_head(v, d, c.accent);
    let mut y = col.y;
    let ds = tk.s(8.0);
    b.push(
        R::new(col.x, y + (tk.s(18.0) - ds) / 2.0, ds, ds),
        Ctl::None,
        Look::Dot {
            color: dot,
            hollow: false,
        },
        "",
    );
    b.text(
        R::new(col.x + ds + tk.sp.x6, y, col.w - ds - tk.sp.x6, tk.s(18.0)),
        &title,
        F::Strong,
        c.bright,
        Align::Left,
    );
    y += tk.s(18.0) + tk.sp.x3;
    b.text(
        R::new(col.x, y, col.w, tk.s(15.0)),
        &kind,
        F::Label,
        c.text,
        Align::Left,
    );
    y += tk.s(15.0) + tk.sp.x3;
    for line in info.lines() {
        if y + tk.s(13.0) > col.bottom() - tk.h.md - tk.sp.x4 {
            break;
        }
        b.text(
            R::new(col.x, y, col.w, tk.s(13.0)),
            line,
            F::Small,
            c.dim,
            Align::Left,
        );
        y += tk.s(13.0);
    }
    let mut bx = col.x;
    let bh = tk.h.md;
    for (ctl, label, icon, tip) in buttons {
        let w = (tk.text_w(F::Label, label) + tk.icon.md as f32 + tk.sp.x5 + 2.0 * tk.s(8.0) + 2.0)
            .ceil();
        // Retirer un cable : en haut a droite (la maquette) ; les autres en
        // bas de la colonne.
        let at = if ctl == Ctl::PatchRemove {
            R::new(r.right() - tk.s(10.0) - w, r.y + tk.s(8.0), w, bh)
        } else {
            let at = R::new(bx, col.bottom() - bh, w, bh);
            bx += w + tk.sp.x4;
            at
        };
        b.button(at, ctl, label, Some(icon), false, tip);
    }
    b.panel(
        R::new(
            col.right() + tk.s(12.0),
            r.y + tk.s(8.0),
            1.0,
            (r.h - tk.s(16.0)).max(0.0),
        ),
        Shade::Rule,
    );
    let _ = insp_body(b, v, d, inner, content, false);
}

type Buttons = Vec<(Ctl, &'static str, Icon, &'static str)>;

/// La tete de l'inspecteur : (point, titre, genre, informations, boutons).
fn insp_head(v: &View, d: &Data, accent: Color) -> (Color, String, String, String, Buttons) {
    let g = &v.patch.graph;
    let th_accent = |n: &Node| n.dot;
    let many = |n: usize, w: &str| format!("{n} {w}{}", if n == 1 { "" } else { "s" });
    let links_of = |i: usize| {
        g.cables
            .iter()
            .filter(|c| {
                (c.from.0 == i || c.to.0 == i)
                    && matches!(c.kind, CKind::Mod { .. } | CKind::Pad { .. })
            })
            .count()
    };
    if let Some(cb) = v.patch.sel_cable().and_then(|id| g.cable(id)) {
        let kind = match cb.kind {
            CKind::Audio => "Audio",
            CKind::Midi => "MIDI",
            CKind::Mod { .. } => "Modulation",
            CKind::Pad { .. } => "Pad",
            CKind::Roll { .. } => "Roll",
        };
        let mut info = crate::patch::cable_name(g, cb).replace(" \u{2192} ", "\n\u{2192} ");
        if cb.kind.has_depth() {
            info.push_str(&format!("\nDepth {}", pct(cb.depth)));
        }
        let buttons: Buttons = if cb.kind.remove_ctl().is_some() {
            vec![(
                Ctl::PatchRemove,
                "Remove",
                Icon::Trash,
                "Remove this cable (Delete)",
            )]
        } else {
            Vec::new()
        };
        return (cb.color, "Cable".into(), kind.into(), info, buttons);
    }
    if let Some((i, n)) = v
        .patch
        .sel_node()
        .and_then(|id| g.index(id).map(|i| (i, &g.nodes[i])))
    {
        let links = many(links_of(i), "link");
        return match &n.kind {
            Kind::Fx {
                guid,
                house,
                format,
                ..
            } => {
                let f = d.fx.iter().find(|f| f.guid == *guid);
                let total = f.map_or(0, |f| f.params.len());
                (
                    th_accent(n),
                    n.title.clone(),
                    if house.is_some() {
                        "Effect · ours".into()
                    } else {
                        "Effect · third-party".into()
                    },
                    format!(
                        "{}{} / {total} shown\n{links}",
                        if format.is_empty() {
                            String::new()
                        } else {
                            format!("{format} · ")
                        },
                        n.lines.len()
                    ),
                    vec![(
                        Ctl::FxVerb(guid.clone(), 0),
                        "Plugin",
                        Icon::Maximize,
                        "Open the plugin window",
                    )],
                )
            }
            Kind::Source => {
                let bands: Vec<String> = crate::source::summary(d)
                    .iter()
                    .filter(|(n, ..)| n.starts_with("GEN"))
                    .map(|(n, s, _)| format!("{n} {s}"))
                    .collect();
                (
                    n.dot,
                    "SOURCE".into(),
                    "Instrument".into(),
                    format!("{}\n{links}", bands.join(" · ")),
                    vec![(
                        Ctl::PatchToPanels,
                        "Panels",
                        Icon::Maximize,
                        "Open the Source in PANELS (its inner grid will come here)",
                    )],
                )
            }
            Kind::Mod { slot, id } => {
                let outs: Vec<String> = g
                    .cables
                    .iter()
                    .filter(|c| c.from.0 == i)
                    .map(|c| format!("\u{2192} {}", crate::patch::end_name(g, c.to.0, c.to.1)))
                    .collect();
                let global = slot.is_none() || d.mods.iter().any(|m| m.slot == *slot && m.global());
                let mode = crate::shapes::shape_of(d, slot.unwrap_or(0)).map(|s| s.mode.label());
                let kind = match (global, mode) {
                    (true, _) => "Global shape".to_string(),
                    (false, Some(m)) => format!("Shape · {}", m.to_lowercase()),
                    (false, None) => "Shape".to_string(),
                };
                // Un global sans copie ici : le poser (le geste de sa tuile).
                let buttons: Buttons = if slot.is_none() {
                    vec![(
                        Ctl::ModTile(*id),
                        "Use here",
                        Icon::Plus,
                        "Not on this track yet: use it here",
                    )]
                } else {
                    Vec::new()
                };
                (
                    n.dot,
                    n.title.clone(),
                    kind,
                    if outs.is_empty() {
                        "No link".into()
                    } else {
                        outs.join("\n")
                    },
                    buttons,
                )
            }
            Kind::Roll => {
                let k = g
                    .cables
                    .iter()
                    .filter(|c| matches!(c.kind, CKind::Roll { .. }))
                    .count();
                let armed: Vec<&str> = AXES
                    .iter()
                    .enumerate()
                    .filter(|(k, _)| d.roll.armed[*k])
                    .map(|(_, a)| a.chip())
                    .collect();
                (
                    accent,
                    "ROLL".into(),
                    "Randomize".into(),
                    format!(
                        "{} touched\nArmed: {}",
                        many(k, "param"),
                        if armed.is_empty() {
                            "none".to_string()
                        } else {
                            armed.join(" ")
                        }
                    ),
                    Vec::new(),
                )
            }
            Kind::Pad => (
                n.dot,
                "PAD".into(),
                "Constellation".into(),
                format!("X {:.2} · Y {:.2}\n{links}", d.t.pad.x, d.t.pad.y),
                Vec::new(),
            ),
            Kind::Macros => (n.dot, "MACROS".into(), "Control".into(), links, Vec::new()),
            Kind::Seq => (
                n.dot,
                "SEQUENCER".into(),
                "Sequencer".into(),
                format!("SEQ A, SEQ B\n{links}"),
                Vec::new(),
            ),
            Kind::Notes => (
                n.dot,
                "NOTES".into(),
                "Note sources".into(),
                links,
                Vec::new(),
            ),
            Kind::Midi => (
                n.dot,
                "MIDI IN".into(),
                "Input".into(),
                "Notes in: track MIDI".into(),
                Vec::new(),
            ),
            Kind::Keys => (
                n.dot,
                "KEYS".into(),
                "Input".into(),
                "The window keyboard".into(),
                Vec::new(),
            ),
            Kind::Out => (
                n.dot,
                "OUT".into(),
                "Output".into(),
                match d.peak {
                    Some(p) if p > 1e-5 => format!("{:.1} dB · to the track", 20.0 * p.log10()),
                    _ => "To the track".into(),
                },
                Vec::new(),
            ),
        };
    }
    let links = g.cables.iter().filter(|c| c.kind.has_depth()).count();
    (
        accent,
        d.track.unwrap_or("").to_string(),
        format!("Track · {}", many(links, "link")),
        format!(
            "{} · {}\nClick a node or a cable",
            many(g.nodes.len(), "node"),
            many(g.cables.len(), "cable")
        ),
        Vec::new(),
    )
}

/// Le corps de l'inspecteur : le panneau de toujours de l'objet choisi.
/// `measure` : la hauteur que ce panneau demande (aucune : la hauteur de la
/// maquette suffit).
fn insp_body(
    b: &mut B,
    v: &View,
    d: &Data,
    r: R,
    content: &mut [f32; ZONES],
    measure: bool,
) -> Option<f32> {
    let g = &v.patch.graph;
    let tk = b.tk;
    // Une zone a nous (qui defile) : la carte d'un effet, un modulateur, les
    // liens, ROLL.
    let own = |b: &mut B, f: &dyn Fn(&mut B, R) -> f32, content: &mut [f32; ZONES]| -> f32 {
        b.push(r, Ctl::None, Look::Clip(INSPECT), "");
        b.clip = Some(INSPECT);
        b.dy = v.scroll[INSPECT as usize];
        let pad = tk.s(8.0);
        let inner = R::new(r.x + pad, r.y + pad, (r.w - 2.0 * pad).max(0.0), 0.0);
        let h = f(b, inner) + 2.0 * pad;
        b.clip = None;
        b.dy = 0.0;
        content[INSPECT as usize] = h;
        h
    };
    match &v.patch.sel {
        None => {
            own(b, &|b, ir| links_chips(b, g, ir), content);
            None
        }
        Some(Sel::Cable(id)) => {
            let cb = g.cable(id)?;
            if cb.kind.has_depth() {
                own(b, &|b, ir| depth_row(b, g, cb, ir), content);
            }
            None
        }
        Some(Sel::Node(id)) => {
            let n = g.node(id)?;
            match &n.kind {
                Kind::Fx { guid, .. } => {
                    let f = d.fx.iter().find(|f| f.guid == *guid)?;
                    let h = own(
                        b,
                        &|b, ir| crate::build::fx_group(b, v, d, f, ir, r) - ir.y,
                        content,
                    );
                    Some(h)
                }
                Kind::Source => {
                    let h = crate::source::panel(b, v, d, r);
                    content[3] = h;
                    Some(h)
                }
                Kind::Seq => {
                    let h = crate::panels::sequencer(b, v, d, r);
                    content[4] = h;
                    Some(h)
                }
                Kind::Pad => {
                    // Le panneau du pad est fait pour une colonne : il
                    // garde sa largeur.
                    let pr = R::new(r.x, r.y, r.w.min(tk.s(300.0)), r.h);
                    let h = crate::build::left_zone(b, v, d, pr, 0);
                    content[2] = h;
                    Some(h)
                }
                Kind::Macros => {
                    let h = crate::build::left_zone(b, v, d, r, 1);
                    content[5] = h;
                    Some(h)
                }
                Kind::Mod { slot: Some(s), .. } => {
                    let s = *s;
                    let h = own(
                        b,
                        &|b, ir| {
                            // L'editeur d'un modulateur est fait pour une
                            // colonne : il garde sa largeur.
                            let ir = R::new(ir.x, ir.y, ir.w.min(tk.s(460.0)), 0.0);
                            crate::build::mod_editor(b, v, d, s, ir) - ir.y
                        },
                        content,
                    );
                    Some(h)
                }
                Kind::Notes => {
                    own(b, &|b, ir| notes_body(b, v, d, ir), content);
                    None
                }
                Kind::Roll => {
                    own(b, &|b, ir| roll_body(b, d, g, ir), content);
                    None
                }
                Kind::Midi | Kind::Keys => {
                    if !measure {
                        let kr = R::new(
                            r.x,
                            r.y + tk.s(8.0),
                            r.w,
                            (r.h - tk.s(16.0)).min(tk.s(72.0)),
                        );
                        crate::build::keyboard(b, v, d, kr);
                    }
                    None
                }
                Kind::Out => {
                    // Le vu-metre en grand (la maquette : 64 x 112).
                    let mh = (r.h - tk.s(16.0)).clamp(0.0, tk.s(112.0));
                    b.push(
                        R::new(r.x + tk.s(8.0), r.y + tk.s(8.0), tk.s(64.0), mh),
                        Ctl::None,
                        Look::Meter {
                            peak: d.peak.unwrap_or(0.0),
                        },
                        "",
                    );
                    None
                }
                Kind::Mod { slot: None, .. } => None,
            }
        }
    }
}

/// Une puce de lien (la maquette : son point, « source → cible  +30 % ») ;
/// un clic choisit le cable.
fn links_chips(b: &mut B, g: &Graph, r: R) -> f32 {
    let tk = b.tk;
    let c = tk.c;
    let (mut x, mut y) = (r.x, r.y);
    let h = tk.h.md;
    let gap = tk.sp.x4;
    let mut any = false;
    for cb in g.cables.iter().filter(|c| c.kind.has_depth()) {
        any = true;
        let label = format!("{}  {}", crate::patch::cable_name(g, cb), pct(cb.depth));
        let w = (tk.text_w(F::Label, &label) + tk.s(7.0) + tk.sp.x5 + 2.0 * tk.s(8.0) + 2.0)
            .ceil()
            .min(r.w);
        if x > r.x && x + w > r.right() {
            x = r.x;
            y += h + gap;
        }
        b.push(
            R::new(x, y, w, h),
            Ctl::PatchCable(cb.id.clone()),
            Look::LinkChip {
                label,
                color: cb.color,
            },
            "Choose this cable",
        );
        x += w + gap;
    }
    if !any {
        b.text(
            R::new(r.x, y, r.w, h),
            "No link",
            F::Label,
            c.dim,
            Align::Left,
        );
    }
    y + h - r.y
}

/// La profondeur d'un cable : la rangee de l'onglet des liens (sa barre,
/// sa valeur), par le meme `LinkDepth`.
fn depth_row(b: &mut B, g: &Graph, cb: &crate::patch::Cable, r: R) -> f32 {
    let tk = b.tk;
    let c = tk.c;
    let Some(ctl) = cb.kind.depth_ctl() else {
        return 0.0;
    };
    let lh = tk.h.md;
    b.text(
        R::new(r.x, r.y, r.w, lh),
        &crate::patch::cable_name(g, cb),
        F::Strong,
        c.bright,
        Align::Left,
    );
    let y = r.y + lh + tk.sp.x4;
    let vw = tk.s(48.0);
    let lw = tk.s(56.0);
    b.text(
        R::new(r.x, y, lw, lh),
        "Depth",
        F::Label,
        c.text,
        Align::Left,
    );
    let fw = (r.w.min(tk.s(420.0)) - lw - vw - tk.sp.x6 * 2.0).max(tk.s(40.0));
    b.push(
        R::new(r.x + lw + tk.sp.x6, y, fw, lh),
        ctl,
        Look::Fader {
            v: (cb.depth + 1.0) / 2.0,
            label: String::new(),
            enabled: !cb.off,
            bi: Some(cb.color),
        },
        "Depth (double-click: zero)",
    );
    b.text(
        R::new(r.x + lw + fw + 2.0 * tk.sp.x6, y, vw, lh),
        &pct(cb.depth),
        F::Label,
        c.dim,
        Align::Left,
    );
    y + lh - r.y
}

/// Les notes : leurs quatre sorties en puces ; la choisie, son editeur de
/// toujours.
fn notes_body(b: &mut B, v: &View, d: &Data, r: R) -> f32 {
    let tk = b.tk;
    let h = tk.h.md;
    let mut x = r.x;
    for (k, nm) in mods::NOTE_NAMES.iter().enumerate() {
        let slot = 231 + k as i32;
        let w = (tk.text_w(F::Label, nm) + tk.s(7.0) + tk.sp.x5 + 2.0 * tk.s(8.0) + 2.0).ceil();
        b.push(
            R::new(x, r.y, w, h),
            Ctl::PatchMod(slot),
            Look::LinkChip {
                label: nm.to_string(),
                color: src_color(b.th, slot),
            },
            "Edit this source",
        );
        x += w + tk.sp.x4;
    }
    let mut y = r.y + h + tk.sp.x6;
    if matches!(band_of(v.sel_slot), Some(Band::Note(_))) {
        y = crate::build::mod_editor(
            b,
            v,
            d,
            v.sel_slot,
            R::new(r.x, y, r.w.min(tk.s(420.0)), 0.0),
        );
    }
    y - r.y
}

/// ROLL : le bouton, ses huit axes, ce qu'il tire (une puce par parametre :
/// un clic choisit son noeud).
fn roll_body(b: &mut B, d: &Data, g: &Graph, r: R) -> f32 {
    let tk = b.tk;
    let h = tk.h.md;
    let rw = tk.s(90.0);
    b.button_ex(
        R::new(r.x, r.y, rw, h),
        Ctl::Roll,
        "ROLL",
        Some(Icon::Dices),
        true,
        true,
        Tone::Accent,
        "Roll every armed axis now",
    );
    let mut x = r.x + rw + tk.sp.x8;
    let aw = tk.s(30.0);
    for (k, a) in AXES.iter().enumerate() {
        b.chip_k(
            R::new(x, r.y, aw, h),
            Ctl::RollAxis(k as u8),
            a.chip(),
            d.roll.armed[k],
            true,
            Chip::Axis,
            &format!("{} — click to arm", a.tip()),
        );
        x += aw + tk.sp.x3;
    }
    let mut y = r.y + h + tk.sp.x6;
    let mut x = r.x;
    for cb in g
        .cables
        .iter()
        .filter(|c| matches!(c.kind, CKind::Roll { .. }))
    {
        let label = crate::patch::end_name(g, cb.to.0, cb.to.1);
        let w = (tk.text_w(F::Label, &label) + tk.s(7.0) + tk.sp.x5 + 2.0 * tk.s(8.0) + 2.0)
            .ceil()
            .min(r.w);
        if x > r.x && x + w > r.right() {
            x = r.x;
            y += h + tk.sp.x4;
        }
        b.push(
            R::new(x, y, w, h),
            Ctl::PatchNode(g.nodes[cb.to.0].id.clone()),
            Look::LinkChip {
                label,
                color: tk.c.dim,
            },
            "Choose this node",
        );
        x += w + tk.sp.x4;
    }
    y + h - r.y
}
