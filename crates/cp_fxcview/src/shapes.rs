//! Les formes dans la vue (la maquette validee, `Main.dc.html`, section
//! MODULATORS) : leur dessin depuis leurs VRAIS points, le glyphe de leur
//! mode (une boucle tourne, une enveloppe s'arrete), et l'editeur compact
//! sous les tuiles (ou dans l'inspecteur de PATCH) : la forme en petit, le
//! mode, le preset, RATE ou TIME, SYNC, UNI / BI, AMOUNT, SMOOTH, RANDOM et
//! son de, le globe, l'interrupteur. Le bouton d'agrandissement ouvre le
//! grand editeur (`crate::big`).

use cp_fxc::slots::shapes::{Field, knob};
use cp_shape::{Mode, Preset, Seg, Shape};
use cp_ui::Icon;

use crate::build::{B, F, Glob, Look, Tone, mod_head, src_color, targets};
use crate::{Ctl, Data, ModRow, R, View};

/// La rangee d'un modulateur de la piste montree.
pub fn row_of<'a>(d: &'a Data, slot: i32) -> Option<&'a ModRow> {
    d.mods.iter().find(|m| m.slot == Some(slot))
}

/// La forme d'une source (une forme de la piste, la copie d'un global).
pub fn shape_of<'a>(d: &'a Data, slot: i32) -> Option<&'a Shape> {
    row_of(d, slot).and_then(|m| m.shape.as_ref())
}

/// LA SOURCE AMP de la piste montree (`mods::amp_place`) : (son numero, elle
/// existe). Rien sans CP Source.
pub fn amp_source(d: &Data) -> Option<(i32, bool)> {
    use cp_fxc::slots::shapes;
    d.source?;
    let (mut own, mut copies) = (Vec::new(), Vec::new());
    for m in d.mods {
        match m.slot.and_then(shapes::slot) {
            Some(n) if m.global() => copies.push(n as u8),
            Some(n) => own.push((n as u8, m.follow_amp == Some(true))),
            None => {}
        }
    }
    let (n, lives) = cp_fxc::mods::amp_place(&own, &copies)?;
    Some((shapes::code(n as usize), lives))
}

/// L'ampli de CP Source, en forme (ce que la source AMP jouera).
pub fn amp_shape(d: &Data) -> Shape {
    let t = d.amp.tempo;
    d.source.map_or_else(Shape::default, |j| {
        cp_fxc::srcamp::follow(&j.norm, d.amp.drawn, t.bar, t.bpm)
    })
}

/// Le dessin d'une forme : une ligne brisee de 0 a 1 (y vers le haut), au
/// plus pres de ses segments (une marche : son palier puis sa contremarche ;
/// une courbe, un arc : des points en nombre selon sa largeur). Une forme au
/// hasard montre un de ses tirages (le premier cycle), pas sa ligne de
/// depart (le hasard lisse serait plat).
pub fn wave_pts(s: &Shape, n: usize) -> Vec<(f32, f32)> {
    if s.random > 0.0 {
        let k = 2 * n;
        let mut out: Vec<(f32, f32)> = Vec::with_capacity(k + 1);
        let mut last: Option<f64> = None;
        for i in 0..=k {
            let x = i as f64 / k as f64;
            let y = s.value_in(x.min(1.0 - 1e-9), 0.0, 0.0);
            // Une marche : sa contremarche droite.
            if let Some(l) = last
                .filter(|l| (l - y).abs() > 1e-9 && s.points().iter().any(|p| p.seg == Seg::Step))
            {
                out.push((x as f32, l as f32));
            }
            out.push((x as f32, y as f32));
            last = Some(y);
        }
        return out;
    }
    let pts = s.points();
    let mut out: Vec<(f32, f32)> = Vec::with_capacity(n + 2 * pts.len());
    for w in pts.windows(2) {
        let (p, q) = (w[0], w[1]);
        out.push((p.x as f32, p.y as f32));
        if p.seg == Seg::Step {
            out.push((q.x as f32, p.y as f32));
            continue;
        }
        let k = (((q.x - p.x) * n as f64).ceil() as usize).max(1);
        for i in 1..k {
            let t = i as f64 / k as f64;
            out.push((
                (p.x + (q.x - p.x) * t) as f32,
                (p.y + (q.y - p.y) * p.seg.f(t)) as f32,
            ));
        }
    }
    if let Some(l) = pts.last() {
        out.push((l.x as f32, l.y as f32));
    }
    out
}

/// Le dessin d'un modulateur sur sa tuile ou dans son noeud : sa forme, ou
/// rien (une source de note, la voie d'un sequenceur : leur dessin a eux).
pub fn mini(d: &Data, slot: Option<i32>, id: u32) -> Vec<(f32, f32)> {
    let row = match slot {
        Some(s) => row_of(d, s),
        None => d.mods.iter().find(|m| m.id == id && m.global()),
    };
    row.and_then(|m| m.shape.as_ref())
        .map(|s| wave_pts(s, 48))
        .unwrap_or_default()
}

/// Ou la forme en est : la tete de lecture et la valeur qui sort, ramenee a
/// la forme dessinee (sans amount ni neutre) ; rien quand elle est eteinte.
pub fn head(d: &Data, slot: i32) -> Option<(f32, f32)> {
    let m = row_of(d, slot)?;
    let s = m.shape.as_ref()?;
    if !m.on {
        return None;
    }
    let x = *d.heads.get(&slot)?;
    let y = match d.src.get(&slot) {
        Some(out) if s.amount > 1e-6 => {
            let n = s.neutral();
            n + (out - n) / s.amount
        }
        _ => s.value_at(x),
    };
    Some((x as f32, y.clamp(0.0, 1.0) as f32))
}

/// Le glyphe du mode d'une source : vrai une boucle (LOOP, TRIGGER), faux
/// une enveloppe (ONE-SHOT, SUSTAIN), rien sans forme.
pub fn glyph_of(d: &Data, slot: Option<i32>, id: u32) -> Option<bool> {
    let row = match slot {
        Some(s) => row_of(d, s),
        None => d.mods.iter().find(|m| m.id == id && m.global()),
    };
    row.and_then(|m| m.shape.as_ref()).map(|s| s.mode.loops())
}

/// Le preset dont la forme a les points (aucun : une forme a soi).
pub fn preset_of(s: &Shape) -> Option<Preset> {
    Preset::ALL.into_iter().find(|p| {
        let pts = p.points();
        s.points().len() == pts.len()
            && s.points().iter().zip(&pts).all(|(a, b)| {
                (a.x - b.x).abs() < 1e-9 && (a.y - b.y).abs() < 1e-9 && a.seg == b.seg
            })
            && (s.mode != Mode::Sustain || s.sus == p.sus())
    })
}

/// Le texte de RATE (une boucle) ou de TIME (une forme qui s'arrete) : sa
/// division calee (le nom court : `1/4d`, `1/8t`, `2 bars`), sinon sa
/// vitesse ou sa duree. Le meme partout : les boutons, les noeuds de PATCH.
pub fn rate_text(s: &Shape) -> String {
    match s.sync {
        Some(d) => d.label().to_string(),
        None if s.mode.loops() => {
            if s.hz < 1.0 {
                format!("{:.3} Hz", s.hz)
            } else if s.hz < 100.0 {
                format!("{:.2} Hz", s.hz)
            } else if s.hz < 999.5 {
                format!("{:.0} Hz", s.hz)
            } else {
                format!("{:.1} kHz", s.hz / 1000.0)
            }
        }
        None => {
            if s.ms >= 1000.0 {
                format!("{:.2} s", s.ms / 1000.0)
            } else {
                format!("{:.0} ms", s.ms)
            }
        }
    }
}

/// Les quatre boutons d'une forme (l'editeur compact et le grand) : (rang
/// de `Ctl::ShapeKnob`, position 0..1, nom, valeur, permis). RATE (une
/// boucle) ou TIME (une forme qui s'arrete) : libre, sa vitesse ou sa
/// duree ; CALEE, sa division, le bouton parcourant les trente divisions de
/// la plus lente a la plus rapide (`cp_shape::rate`, une mesure de `bar`
/// noires) ; AMOUNT, SMOOTH, RANDOM.
pub(crate) fn knob_specs(s: &Shape, bar: f64) -> [(u8, f64, &'static str, String, bool); 4] {
    let first = if s.mode.loops() {
        Field::Rate
    } else {
        Field::Time
    };
    let first_raw = if s.mode.loops() { s.hz } else { s.ms };
    let pos = match s.sync {
        Some(d) => cp_shape::rate::knob_of(d, bar),
        None => knob(first, first_raw),
    };
    [
        (
            0,
            pos,
            if s.mode.loops() { "RATE" } else { "TIME" },
            rate_text(s),
            true,
        ),
        (
            1,
            knob(Field::Amount, s.amount),
            "AMOUNT",
            format!("{:.0} %", s.amount * 100.0),
            true,
        ),
        (
            2,
            knob(Field::Smooth, s.smooth),
            "SMOOTH",
            if s.smooth <= 0.0 {
                "Off".into()
            } else {
                format!("{:.0} ms", s.smooth)
            },
            true,
        ),
        (
            3,
            knob(Field::Random, s.random),
            "RANDOM",
            format!("{:.0} %", s.random * 100.0),
            true,
        ),
    ]
}

/// L'infobulle d'un bouton d'une forme : le premier, cale, parcourt les
/// divisions.
pub(crate) fn knob_tip(s: &Shape, k: u8) -> &'static str {
    if k == 0 && s.sync.is_some() {
        "Synced: turn to step through the divisions, slow to fast · Shift: finer · double-click: 1 bar"
    } else {
        "Drop a source here to modulate it · double-click: default"
    }
}

/// Les modes, dans l'ordre du segment.
pub(crate) const MODE_TIPS: [&str; 4] = [
    "Loop: it cycles forever (synced: locked to the bar)",
    "Trigger: it cycles, and restarts at each note",
    "One-shot: each note plays it once, it holds its end",
    "Sustain: each note plays it to the sustain point, held while the note lasts",
];

/// L'EDITEUR COMPACT d'une forme (la maquette) : des rangees de 20 px, 5 px
/// entre elles. Rend le bas.
pub(crate) fn shape_editor(
    b: &mut B,
    _v: &View,
    d: &Data,
    slot: i32,
    title: &str,
    glob: Glob,
    r: R,
) -> f32 {
    let tk = b.tk;
    let c = tk.c;
    let bh = tk.h.sm;
    let gap = tk.sp.x5;
    let col = src_color(b.th, slot);
    let row = row_of(d, slot);
    let fallback = Shape::default();
    let s = row.and_then(|m| m.shape.as_ref()).unwrap_or(&fallback);
    let on = row.is_some_and(|m| m.on);
    let global = row.is_some_and(|m| m.global());
    let mut y = r.y;
    // La tete : le point, le nom, l'agrandissement, le globe, l'interrupteur.
    let pw = tk.h.md;
    let rx = mod_head(
        b,
        R::new(r.x, y, r.w, bh),
        slot,
        title,
        on,
        true,
        glob,
        pw + tk.sp.x6,
    );
    b.button_ex(
        R::new(rx, y, pw, bh),
        Ctl::ShapeExpand,
        "",
        Some(Icon::Maximize),
        false,
        true,
        Tone::Outline,
        "Big editor: points, curves, brush, grid (double-click the tile too)",
    );
    y += bh + gap;
    // La forme en petit, et ou elle en est.
    let wh = tk.s(44.0);
    b.push(
        R::new(r.x, y, r.w, wh),
        Ctl::None,
        Look::Wave {
            pts: wave_pts(s, 96),
            color: if on { col } else { c.disabled.fade(0.6) },
            phase: head(d, slot),
        },
        "",
    );
    y += wh + gap;
    // Le mode : un seul choix (une forme globale tourne toujours).
    let modes: Vec<(Option<Icon>, &str)> = Mode::ALL.iter().map(|m| (None, m.label())).collect();
    let tips: Vec<&str> = if global {
        vec!["A global shape always loops: every track plays it in time"; 4]
    } else {
        MODE_TIPS.to_vec()
    };
    b.seg_ic(
        R::new(r.x, y, r.w, bh),
        &modes,
        s.mode.index() as usize,
        |i| Ctl::ShapeMode(i as u8),
        &tips,
    );
    y += bh + gap;
    // Le preset, la synchro, la polarite ; a droite le de (et, pour l'ENV 1
    // d'avant, suivre l'ampli).
    let preset = preset_of(s).map_or("Custom", |p| p.name());
    let mw = b.menu_w(preset).min((r.w * 0.36).floor());
    b.menu(
        R::new(r.x, y, mw, bh),
        Ctl::ShapePreset,
        preset,
        false,
        true,
        "Presets: one model, each shape a setting",
    );
    let mut x = r.x + mw + tk.sp.x4;
    let sync = s.sync.map_or("Free", |d| d.label());
    let syw =
        (tk.s(8.0) + tk.icon.md as f32 + tk.sp.x5 + tk.text_w(F::Label, sync) + tk.s(8.0) + 2.0)
            .ceil();
    b.push(
        R::new(x, y, syw, bh),
        Ctl::ShapeSync,
        Look::Button {
            label: sync.to_string(),
            icon: Some(if s.sync.is_some() {
                Icon::Music
            } else {
                Icon::Clock
            }),
            on: s.sync.is_some(),
            enabled: true,
            tone: Tone::Normal,
        },
        "Free, or one pass per division of the tempo",
    );
    x += syw + tk.sp.x4;
    let pp = tk.s(24.0);
    b.seg_at(
        x,
        y,
        bh,
        &[(None, "±"), (None, "+")],
        &[pp, pp],
        (!s.bipolar) as usize,
        |i| Ctl::ShapePol(i == 1),
        &[
            "Bipolar: swings around the base",
            "Unipolar: only above the base",
        ],
        F::Label,
    );
    let ib = tk.h.md;
    let mut rx = r.right() - ib;
    b.button_ex(
        R::new(rx, y, ib, bh),
        Ctl::ShapeSeed,
        "",
        Some(Icon::Dices),
        false,
        !global,
        Tone::Normal,
        &if global {
            "A global keeps its seed: every track draws the same values".to_string()
        } else {
            format!("New random values (seed {})", s.seed)
        },
    );
    if let Some(f) = row.and_then(|m| m.follow_amp) {
        let aw = b.chip_w("AMP", F::Label);
        rx -= aw + tk.sp.x2;
        b.chip(
            R::new(rx, y, aw, bh),
            Ctl::ShapeFollow,
            "AMP",
            f,
            true,
            if f {
                "It follows the Source amp (ADSR) · click: stop following"
            } else {
                "Follow the Source amp again (redraws it from the ADSR)"
            },
        );
    }
    y += bh + gap;
    // Les quatre boutons : 54 x 58, 2 px entre eux.
    let kw = tk.s(54.0).min(((r.w - 3.0 * tk.sp.x2) / 4.0).floor());
    let kh = tk.s(58.0);
    let knobs = knob_specs(s, d.amp.tempo.bar);
    for (i, (k, val, label, txt, en)) in knobs.into_iter().enumerate() {
        b.knob(
            R::new(r.x + (kw + tk.sp.x2) * i as f32, y, kw, kh),
            Ctl::ShapeKnob(k),
            val,
            label,
            &txt,
            en,
            false,
            knob_tip(s, k),
        );
    }
    y += kh + gap;
    targets(b, d, slot, col, r, y)
}
