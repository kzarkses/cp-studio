//! LES DEVICES MAISON (la maquette validee `HouseFx.dc.html`) : dans le
//! panneau Effects, chaque effet maison est une BANDE, dans l'ordre de la
//! chaine, au milieu des cartes des effets tiers.
//!
//! ```text
//! ┌──┬ FILTER ──────┬ l'affichage (il s'etire) ────────────┬ ◯ ◯ ◯ ◯ ────────┬ LP|BP|HP|NT ┐
//! │⋮⋮│ Filter & EQ  │  la reponse, la coupure en tirets     │ Cutoff Reso ...  │             │
//! │  │ ⏻ ✕          │                                       │                  │             │
//! └──┴──────────────┴───────────────────────────────────────┴──────────────────┴─────────────┘
//! ```
//!
//! - LA TETE : le nom sans « CP », sa famille et son signe ; contourner,
//!   retirer. Un clic sur le nom replie la bande en une ligne (comme
//!   l'en-tete d'une carte), la tirer la change de colonne, le clic droit
//!   ouvre le menu de l'effet ; la poignee a gauche change sa place dans la
//!   chaine.
//! - L'AFFICHAGE (`devdisp`) se calcule des valeurs vives ; un clic le
//!   choisit (la bande choisie : un bord d'accent, l'affichage plus haut).
//! - LES BOUTONS sont ceux de toujours (`Ctl::Knob` sur la cle du
//!   parametre) : anneaux de modulation, sources lachees dessus, popover,
//!   double-clic au defaut, suivi du pad et menu du clic droit.
//! - LA QUEUE : les interrupteurs et les listes (`Ctl::FxSet` : un clic pose
//!   la valeur, une source lachee module le parametre), les curseurs
//!   horizontaux, la reduction de gain lue au vu-metre.
//!
//! La bande se range selon la place, comme celles de la Source : en ligne
//! (la tete, l'affichage, les boutons, la queue) ; plus etroite, la queue
//! passe sous les boutons ; etroite, empilee (la tete en ligne, l'affichage
//! sur toute la largeur, les boutons, la queue).

use cp_fxc::house::{self, Kind, Tail};
use cp_fxc::model::pkey;
use cp_gfx::text::Align;
use cp_ui::Icon;

use crate::build::{
    B, Chip, F, Look, Shade, Tone, first_window, knob_depth, param_tip, rings_of, src_color,
};
use crate::devdisp::{self, In, MAXP};
use crate::{Ctl, Data, FxRow, ParamRow, Pin, R, View};

mod solo;

pub(crate) use solo::page as solo_page;
pub use solo::solo_size;

/// L'etat des devices dans la vue.
#[derive(Debug, Default)]
pub struct Devs {
    /// Le device choisi (son GUID) : son affichage grandit.
    pub sel: Option<String>,
    /// La poignee tiree : l'effet, et ou est la souris (y).
    pub(crate) grip: Option<(String, f32)>,
    pub(crate) cache: devdisp::Cache,
}

/// Les mesures d'une bande (px a l'ecran).
struct M {
    /// Dedans : 2 a gauche, 8 a droite, 3 en haut et en bas.
    pl: f32,
    pr: f32,
    py: f32,
    /// Entre deux parts : 8.
    gap: f32,
    /// La poignee : 14 x 40.
    grip_w: f32,
    grip_h: f32,
    /// La colonne de tete : 112.
    head_w: f32,
    /// L'affichage : 200 au moins en ligne, 150 quand la queue passe sous
    /// les boutons ; 64 de haut (100 choisi).
    disp_min: f32,
    disp_mid: f32,
    disp_h: f32,
    disp_sel: f32,
    /// Un bouton : sa case de 64 x 66, 2 entre, un dessin de 40.
    kw: f32,
    kh: f32,
    kg: f32,
    ks: f32,
    /// Une case de la queue : 22, 4 entre.
    ch: f32,
    cg: f32,
    /// Une ligne de 10 px : 13 ; la ligne d'un device replie : 28.
    line: f32,
    fold_h: f32,
}

fn metrics(b: &B) -> M {
    M {
        pl: b.s(2.0),
        pr: b.s(8.0),
        py: b.s(3.0),
        gap: b.tk.sp.x8,
        grip_w: b.s(14.0),
        grip_h: b.s(40.0),
        head_w: b.s(112.0),
        disp_min: b.s(200.0),
        disp_mid: b.s(150.0),
        disp_h: b.s(64.0),
        disp_sel: b.s(100.0),
        kw: b.s(64.0),
        kh: b.s(66.0),
        kg: b.tk.sp.x2,
        ks: b.s(40.0),
        ch: b.tk.h.md,
        cg: b.tk.sp.x4,
        line: b.s(13.0),
        fold_h: b.s(28.0),
    }
}

/// Une part d'une case de la queue, posee depuis le coin de sa case.
struct Piece {
    dx: f32,
    w: f32,
    h: f32,
    ctl: Ctl,
    look: Look,
    tip: String,
}

/// Une case de la queue.
struct Cell {
    w: f32,
    pieces: Vec<Piece>,
}

/// Ce qu'un device lit de l'effet.
struct Dev<'a> {
    f: &'a FxRow,
    kind: Kind,
    /// La valeur jouee (normalisee) de chaque curseur, par son rang.
    live: [Option<f64>; MAXP],
    inp: In,
}

impl Dev<'_> {
    fn row(&self, p: usize) -> Option<&ParamRow> {
        self.f.params.iter().find(|q| q.index == p)
    }
    fn key(&self, p: usize) -> String {
        pkey(&self.f.guid, p)
    }
    /// La valeur d'un curseur (unites du JSFX).
    fn val(&self, p: usize) -> f64 {
        self.inp.v.get(p).copied().unwrap_or(0.0)
    }
    /// Le normalise d'une valeur du curseur `p`.
    fn norm(&self, p: usize, v: f64) -> f64 {
        self.kind.norm(p, v)
    }
}

/// La plage qu'une modulation fait parcourir a la coupure (Filter) ou a la
/// frequence (Comb), sur l'axe des frequences de l'affichage.
fn mod_band(d: &Data, f: &FxRow, kind: Kind) -> Option<(f32, f32)> {
    let to_x = match kind {
        Kind::Filter => |n: f64| n as f32,
        Kind::Comb => |n: f64| (n * 250f64.ln() / 1000f64.ln()) as f32,
        _ => return None,
    };
    let (lo, hi) = first_window(d, d.t.params.get(&pkey(&f.guid, 0))?)?;
    Some((to_x(lo), to_x(hi)))
}

fn gather<'a>(d: &Data, f: &'a FxRow, kind: Kind) -> Dev<'a> {
    let mut live = [None; MAXP];
    for p in &f.params {
        if let Some(s) = live.get_mut(p.index) {
            *s = Some(p.live);
        }
    }
    let mut inp = In::of(kind, &live, d.amp.tempo);
    inp.band = mod_band(d, f, kind);
    Dev { f, kind, live, inp }
}

/// La carte d'un effet : un device s'il est des notres, sinon la carte de
/// toujours (`fx_group`). `chain` : dans la chaine du panneau Effects (la
/// poignee) ; sinon l'inspecteur de PATCH. Rend le bas de la carte.
pub(crate) fn card(b: &mut B, v: &View, d: &Data, f: &FxRow, r: R, list: R, chain: bool) -> f32 {
    let end = match house_kind(f) {
        Some(kind) => device(b, v, d, f, kind, r, chain, Some(list)),
        None => crate::build::fx_group(b, v, d, f, r, list),
    };
    // Une tuile du lot : son bord ; gardee, l'accent.
    if let Some(lock) = f.tile {
        let c = b.tk.c;
        let col = if lock { c.accent } else { c.tick };
        b.panel(R::new(r.x, r.y, r.w, end - r.y), Shade::Edge(col));
    }
    end
}

/// L'effet maison d'une rangee (aucun : un effet tiers).
pub fn house_kind(f: &FxRow) -> Option<Kind> {
    if !f.house {
        return None;
    }
    Kind::of_name(&f.name)
}

/// Le nom d'un reglage sans son unite (« Cutoff (Hz) » -> « Cutoff »).
fn bare(label: &str) -> &str {
    label.split(" (").next().unwrap_or(label).trim()
}

/// Les mesures d'une bande empilee.
struct Stack {
    per: usize,
    krows: f32,
    kh_all: f32,
    /// La largeur d'une rangee de boutons.
    row_w: f32,
    /// La queue sur une ligne, ou a cote des boutons.
    one: bool,
    beside: bool,
    /// La hauteur de la queue sous les boutons (0 : a cote ou aucune).
    th: f32,
}

fn stack_geo(m: &M, n: usize, inner: f32, tw: f32, th: f32, fw: f32) -> Stack {
    let per = (((inner + m.kg) / (m.kw + m.kg)).floor() as usize).clamp(1, n.max(1));
    let krows = n.div_ceil(per) as f32;
    let kh_all = krows * m.kh + (krows - 1.0).max(0.0) * m.kg;
    let row_w = per.min(n) as f32 * m.kw + (per.min(n) as f32 - 1.0).max(0.0) * m.kg;
    // Une rangee de boutons et la place a cote : la queue s'y range.
    let beside = krows <= 1.0 && tw > 0.0 && row_w + m.gap + tw <= inner && th <= m.kh;
    let one = tw > 0.0 && fw <= inner;
    let th = if beside {
        0.0
    } else if one {
        m.ch
    } else {
        th
    };
    Stack {
        per,
        krows,
        kh_all,
        row_w,
        one,
        beside,
        th,
    }
}

/// Un device : sa bande ; rend son bas. `clip` : la zone visible (une bande
/// hors d'elle ne pose que son fond et son en-tete).
#[allow(clippy::too_many_arguments)]
pub(crate) fn device(
    b: &mut B,
    v: &View,
    d: &Data,
    f: &FxRow,
    kind: Kind,
    r: R,
    chain: bool,
    clip: Option<R>,
) -> f32 {
    let tk = b.tk;
    let m = metrics(b);
    let sp = kind.spec();
    let dv = gather(d, f, kind);
    // La recherche : un device dont rien ne repond se replie ; ses boutons
    // qui ne repondent pas s'estompent.
    let q = v.search.text.trim().to_lowercase();
    let hit = |s: &str| q.is_empty() || s.to_lowercase().contains(&q);
    let name_hit = hit(sp.title) || hit(sp.band) || hit(&f.name);
    let knob_hit: Vec<bool> = sp
        .knobs
        .iter()
        .map(|k| name_hit || hit(k.label) || kind.slider(k.p).is_some_and(|s| hit(&s.label)))
        .collect();
    let tail_hit = sp.tail.iter().flat_map(|r| r.iter()).any(|t| match *t {
        Tail::Seg { p, .. }
        | Tail::Cycle { p, .. }
        | Tail::Sync { p, .. }
        | Tail::Bits { p, .. }
        | Tail::Slider { p, .. } => kind.slider(p).is_some_and(|s| hit(&s.label)),
        Tail::Gr => false,
    });
    let any = name_hit || tail_hit || knob_hit.iter().any(|h| *h);
    let sel = v.dev.sel.as_deref() == Some(f.guid.as_str());
    let grabbed = v.dev.grip.as_ref().is_some_and(|(g, _)| *g == f.guid);
    // Hors de la vue : son fond et son en-tete (la place d'un lacher), rien
    // d'autre (ni affichage ni boutons : le module ne lit pas ses
    // parametres a l'image).
    let hidden = |b: &mut B, h: f32| {
        let top = r.y - b.dy;
        let out = clip.is_some_and(|l| top > l.bottom() || top + h < l.y);
        if out {
            b.panel(R::new(r.x, r.y, r.w, h), Shade::Well);
            b.push(
                R::new(
                    r.x + 1.0,
                    r.y + 1.0,
                    (r.w - 2.0).max(0.0),
                    (h - 2.0).max(0.0),
                ),
                Ctl::FxHead(f.guid.clone()),
                Look::Panel(Shade::Nothing),
                "",
            );
        }
        out
    };
    if v.folded.contains(&f.guid) || !any {
        if hidden(b, m.fold_h) {
            return r.y + m.fold_h;
        }
        let look = v.dev.cache.get(&f.guid, &dv.inp);
        return folded(b, &m, &dv, r, chain, sel || grabbed, look, any);
    }
    let cells = tail_cells(b, d, &dv);
    let (tw, th) = rows_size(&m, &cells);
    let fw = flat_w(&m, &cells);
    let n = sp.knobs.len();
    let kw_all = n as f32 * m.kw + (n as f32 - 1.0).max(0.0) * m.kg;
    let lead = if chain { m.grip_w + m.gap } else { 0.0 } + m.head_w + m.gap;
    let inner = (r.w - 2.0 - m.pl - m.pr).max(0.0);
    let disp_h = if sel { m.disp_sel } else { m.disp_h };
    let tail_gap = if tw > 0.0 { m.gap + tw } else { 0.0 };
    // Une tuile d'un lot : une rangee de verbes de plus (garder, retirer au
    // sort).
    let vh = b.s(20.0);
    let head_h = m.line
        + tk.sp.x3
        + m.line
        + tk.sp.x5
        + vh
        + if f.tile.is_some() { tk.sp.x2 + vh } else { 0.0 };
    enum Mode {
        Row,
        Mid,
        Stack,
    }
    // Sous les boutons, la queue tient sur une ligne si elle n'est pas plus
    // large qu'eux.
    let one = tw > 0.0 && fw <= kw_all;
    let (uw, uh) = if one { (fw, m.ch) } else { (tw, th) };
    let mode = if inner >= lead + m.disp_min + m.gap + kw_all + tail_gap {
        Mode::Row
    } else if inner >= lead + m.disp_mid + m.gap + kw_all.max(uw) {
        Mode::Mid
    } else {
        Mode::Stack
    };
    let x0 = r.x + 1.0 + m.pl;
    let block_h = match mode {
        Mode::Mid if uh > 0.0 => m.kh + m.cg + uh,
        _ => m.kh,
    };
    let ch = disp_h
        .max(block_h)
        .max(head_h)
        .max(if matches!(mode, Mode::Row) { th } else { 0.0 });
    let sg = stack_geo(&m, n, inner, tw, th, fw);
    let g6 = tk.sp.x6;
    let hl = b.s(20.0);
    let band_h = match mode {
        Mode::Stack => {
            2.0 + 2.0 * m.py
                + hl
                + g6
                + disp_h
                + g6
                + sg.kh_all
                + if sg.th > 0.0 { g6 + sg.th } else { 0.0 }
        }
        _ => ch + 2.0 * m.py + 2.0,
    };
    if hidden(b, band_h) {
        return r.y + band_h;
    }
    let look = v.dev.cache.get(&f.guid, &dv.inp);
    match mode {
        Mode::Row | Mode::Mid => {
            let band = R::new(r.x, r.y, r.w, band_h);
            b.panel(
                band,
                if sel || grabbed {
                    Shade::Lit
                } else {
                    Shade::Well
                },
            );
            let cy = r.y + 1.0 + m.py + ch / 2.0;
            let mut x = x0;
            if chain {
                grip(b, f, R::new(x, cy - m.grip_h / 2.0, m.grip_w, m.grip_h));
                x += m.grip_w + m.gap;
            }
            head_col(
                b,
                &m,
                &dv,
                R::new(x, r.y, m.head_w, band_h),
                cy,
                head_h,
                sel,
            );
            x += m.head_w + m.gap;
            let right = match mode {
                Mode::Row => kw_all + tail_gap,
                _ => kw_all.max(uw),
            };
            let dw = (r.right() - 1.0 - m.pr - right - m.gap - x).max(b.s(40.0));
            let dh = match mode {
                Mode::Row => disp_h,
                _ => ch,
            };
            let dr = R::new(x, cy - dh / 2.0, dw, dh);
            display(b, &dv, dr, &look, false);
            x += dw + m.gap;
            match mode {
                Mode::Row => {
                    knobs(b, v, d, &m, &dv, &knob_hit, x, cy - m.kh / 2.0, n);
                    if tw > 0.0 {
                        place_rows(b, &m, &cells, x + kw_all + m.gap, cy - th / 2.0);
                    }
                }
                _ => {
                    let top = cy - block_h / 2.0;
                    knobs(b, v, d, &m, &dv, &knob_hit, x, top, n);
                    if one {
                        place_line(b, &m, &cells, x, top + m.kh + m.cg);
                    } else if tw > 0.0 {
                        place_rows(b, &m, &cells, x, top + m.kh + m.cg);
                    }
                }
            }
            r.y + band_h
        }
        Mode::Stack => {
            // La tete en ligne, l'affichage sur toute la largeur, les
            // boutons (autant par rangee que la largeur en tient), la queue.
            let Stack {
                per,
                krows,
                kh_all,
                row_w,
                one,
                beside,
                th,
            } = sg;
            let band = R::new(r.x, r.y, r.w, band_h);
            b.panel(
                band,
                if sel || grabbed {
                    Shade::Lit
                } else {
                    Shade::Well
                },
            );
            let mut y = r.y + 1.0 + m.py;
            head_line(b, &m, &dv, R::new(x0, y, inner, hl), chain, sel);
            y += hl + g6;
            display(b, &dv, R::new(x0, y, inner, disp_h), &look, false);
            y += disp_h + g6;
            for row in 0..krows as usize {
                let k0 = row * per;
                let k1 = (k0 + per).min(n);
                knobs_range(
                    b,
                    v,
                    d,
                    &m,
                    &dv,
                    &knob_hit,
                    x0,
                    y + row as f32 * (m.kh + m.kg),
                    k0..k1,
                );
            }
            if beside {
                let (_, h) = rows_size(&m, &cells);
                place_rows(b, &m, &cells, x0 + row_w + m.gap, y + (m.kh - h) / 2.0);
            }
            y += kh_all;
            if one && !beside {
                place_line(b, &m, &cells, x0, y + g6);
            } else if th > 0.0 {
                place_rows(b, &m, &cells, x0, y + g6);
            }
            r.y + band_h
        }
    }
}

/// La poignee (six points) : la tirer change la place de l'effet.
pub(crate) fn grip(b: &mut B, f: &FxRow, r: R) {
    b.push(
        r,
        Ctl::FxGrip(f.guid.clone()),
        Look::Grip,
        "Drag: move it in the chain \u{00b7} Ctrl: a copy",
    );
}

/// Les gestes d'un en-tete d'effet.
pub(crate) const HEAD_TIP: &str = "Click: fold \u{00b7} drag: move (Ctrl: copy) \u{00b7} Shift+click: bypass \u{00b7} Alt+click: remove";

/// Le titre d'un device (la tete) : le nom de la bande, son signe, sa
/// famille.
fn name_tip(dv: &Dev) -> String {
    format!("{}\n{HEAD_TIP}", dv.kind.spec().title)
}

/// La colonne de tete : le signe et le nom, la famille, contourner et
/// retirer. Elle tient toute la hauteur de la bande (l'en-tete qu'on tire).
#[allow(clippy::too_many_arguments)]
fn head_col(b: &mut B, m: &M, dv: &Dev, col: R, cy: f32, hh: f32, sel: bool) {
    let tk = b.tk;
    let c = tk.c;
    let sp = dv.kind.spec();
    b.push(
        R::new(col.x, col.y + 1.0, col.w, (col.h - 2.0).max(0.0)),
        Ctl::FxHead(dv.f.guid.clone()),
        Look::Panel(Shade::Nothing),
        &name_tip(dv),
    );
    let mut y = cy - hh / 2.0;
    let gs = b.s(11.0);
    let name_c = if !dv.f.enabled {
        c.disabled
    } else if sel {
        c.accent
    } else {
        c.bright
    };
    b.push(
        R::new(col.x, y + (m.line - gs) / 2.0, gs, gs),
        Ctl::None,
        Look::Sign {
            path: sp.cat.glyph(),
            color: if dv.f.enabled { c.accent } else { c.disabled },
        },
        "",
    );
    let nx = col.x + gs + tk.sp.x5;
    b.text(
        R::new(nx, y, col.right() - nx, m.line),
        sp.band,
        F::Band,
        name_c,
        Align::Left,
    );
    y += m.line + tk.sp.x3;
    b.text(
        R::new(col.x, y, col.w, m.line),
        sp.cat.label(),
        F::Small,
        c.dim,
        Align::Left,
    );
    y += m.line + tk.sp.x5;
    verbs(b, dv, col.x, y);
    let vh = b.s(20.0);
    tile_verbs(b, dv.f, col.x, y + vh + tk.sp.x2, (b.s(22.0), vh));
}

/// La largeur des quatre verbes d'un device, et des deux d'une tuile.
fn verbs_w(b: &B, f: &FxRow) -> f32 {
    let n = if f.tile.is_some() { 6.0 } else { 4.0 };
    n * b.s(22.0) + (n - 1.0) * b.tk.sp.x4
}

/// Les deux verbes d'une tuile du lot : son cadenas, son de. Rien pour un
/// autre effet.
pub(crate) fn tile_verbs(b: &mut B, f: &FxRow, x: f32, y: f32, (w, h): (f32, f32)) {
    let Some(lock) = f.tile else { return };
    let (icon, tip) = if lock {
        (
            Icon::Lock,
            "Kept: the next batch leaves it \u{00b7} click: let it go",
        )
    } else {
        (Icon::LockOpen, "Keep it in the next batch")
    };
    let ctl = |k| Ctl::BatchTile(f.guid.clone(), k);
    let tone = if lock { Tone::Accent } else { Tone::Quiet };
    b.button_ex(
        R::new(x, y, w, h),
        ctl(0),
        "",
        Some(icon),
        lock,
        true,
        tone,
        tip,
    );
    b.button_ex(
        R::new(x + w + b.tk.sp.x4, y, w, h),
        ctl(1),
        "",
        Some(Icon::Dices),
        false,
        true,
        Tone::Quiet,
        "Another FX here, at random",
    );
}

/// Le de, la punaise, contourner, retirer (22 x 20, 4 entre).
fn verbs(b: &mut B, dv: &Dev, x: f32, y: f32) {
    let (w, h) = (b.s(22.0), b.s(20.0));
    let step = w + b.tk.sp.x4;
    for (i, k) in [7u8, 8, 1, 6].into_iter().enumerate() {
        verb(b, dv.f, R::new(x + step * i as f32, y, w, h), k);
    }
}

/// Un verbe d'un effet (`Ctl::FxVerb`), le meme sur un device et sur une
/// carte : 0 sa fenetre, 1 contourner, 5 tout ce qu'il sait faire, 6
/// retirer, 7 son de, 8 sa punaise.
pub(crate) fn verb(b: &mut B, f: &FxRow, r: R, k: u8) {
    let ctl = Ctl::FxVerb(f.guid.clone(), k);
    if k == 7 {
        let on = !f.detached;
        let look = crate::rollui::RLook::FxDice { on };
        let tip = if on {
            "ROLL changes this FX \u{00b7} click: leave it alone"
        } else {
            "ROLL leaves this FX alone (its modulations still play) \u{00b7} click: roll it"
        };
        return crate::rollui::roll_item(b, r, ctl, look, tip);
    }
    let (icon, on, tone, tip) = match k {
        0 => (Icon::Maximize, false, Tone::Quiet, "Open the plugin window"),
        1 if f.enabled => (Icon::Power, true, Tone::Power, "Bypass this FX"),
        1 => (
            Icon::Power,
            false,
            Tone::Power,
            "Bypassed \u{00b7} click: switch it back on",
        ),
        5 => (
            Icon::Ellipsis,
            false,
            Tone::Quiet,
            "Everything this FX can do",
        ),
        8 => match f.pin {
            Pin::No => (
                Icon::Pin,
                false,
                Tone::Quiet,
                "Pin it: it keeps its place in the chain",
            ),
            Pin::Here => (
                Icon::Pin,
                true,
                Tone::Lit,
                "Pinned: ROLL never moves it \u{00b7} click: release it",
            ),
            Pin::Last => (
                Icon::Pin,
                true,
                Tone::Lit,
                "Pinned last: a new FX goes before it \u{00b7} click: release it",
            ),
        },
        _ => (
            Icon::X,
            false,
            Tone::Quiet,
            "Remove it from the chain (Ctrl+Z brings it back)",
        ),
    };
    b.button_ex(r, ctl, "", Some(icon), on, true, tone, tip);
}

/// La tete en ligne (empilee, repliee) : poignee, signe, nom, famille ; a
/// droite contourner et retirer. Rend le x ou finit la place libre.
fn head_line(b: &mut B, m: &M, dv: &Dev, r: R, chain: bool, sel: bool) -> f32 {
    let tk = b.tk;
    let c = tk.c;
    let sp = dv.kind.spec();
    let mut x = r.x;
    if chain {
        let gh = r.h.min(m.grip_h);
        grip(b, dv.f, R::new(x, r.cy() - gh / 2.0, m.grip_w, gh));
        x += m.grip_w + tk.sp.x4;
    }
    let vx = r.right() - verbs_w(b, dv.f);
    b.push(
        R::new(x, r.y, (vx - tk.sp.x6 - x).max(0.0), r.h),
        Ctl::FxHead(dv.f.guid.clone()),
        Look::Panel(Shade::Nothing),
        &name_tip(dv),
    );
    let gs = b.s(11.0);
    b.push(
        R::new(x, r.cy() - gs / 2.0, gs, gs),
        Ctl::None,
        Look::Sign {
            path: sp.cat.glyph(),
            color: if dv.f.enabled { c.accent } else { c.disabled },
        },
        "",
    );
    x += gs + tk.sp.x5;
    let nw = tk.text_w(F::Band, sp.band).ceil() + 2.0;
    b.text(
        R::new(x, r.y, nw.min((vx - x).max(0.0)), r.h),
        sp.band,
        F::Band,
        if !dv.f.enabled {
            c.disabled
        } else if sel {
            c.accent
        } else {
            c.bright
        },
        Align::Left,
    );
    x += nw + tk.sp.x6;
    let cw = tk.text_w(F::Small, sp.cat.label()).ceil() + 2.0;
    if x + cw < vx - tk.sp.x6 {
        b.text(
            R::new(x, r.y, cw, r.h),
            sp.cat.label(),
            F::Small,
            c.dim,
            Align::Left,
        );
        x += cw + tk.sp.x8;
    }
    let (vw, vh) = (b.s(22.0), b.s(20.0));
    let mut fx = vx;
    if dv.f.tile.is_some() {
        tile_verbs(b, dv.f, vx, r.cy() - b.s(10.0), (vw, vh));
        fx += 2.0 * (vw + tk.sp.x4);
    }
    verbs(b, dv, fx, r.cy() - b.s(10.0));
    x.min(vx)
}

/// Un device replie : une ligne (la tete, un petit affichage, les verbes).
#[allow(clippy::too_many_arguments)]
fn folded(
    b: &mut B,
    m: &M,
    dv: &Dev,
    r: R,
    chain: bool,
    lit: bool,
    look: std::sync::Arc<devdisp::DevLook>,
    any: bool,
) -> f32 {
    let tk = b.tk;
    let band = R::new(r.x, r.y, r.w, m.fold_h);
    b.panel(band, if lit { Shade::Lit } else { Shade::Well });
    let inner = R::new(
        r.x + 1.0 + m.pl,
        r.y + 1.0,
        (r.w - 2.0 - m.pl - m.pr).max(0.0),
        m.fold_h - 2.0,
    );
    let free = head_line(b, m, dv, inner, chain, lit);
    // Le petit affichage, avant les verbes (s'il reste la place).
    let vx = inner.right() - verbs_w(b, dv.f) - tk.sp.x8;
    let w = (vx - free).min(b.s(160.0));
    if any && w >= b.s(48.0) {
        let h = b.s(18.0);
        display(
            b,
            dv,
            R::new(vx - w, inner.cy() - h / 2.0, w, h),
            &look,
            true,
        );
    }
    r.y + m.fold_h
}

/// L'affichage, et ce qui y vit a l'image (la reduction et le niveau du
/// compresseur, lus a son vu-metre).
fn display(b: &mut B, dv: &Dev, r: R, look: &std::sync::Arc<devdisp::DevLook>, small: bool) {
    let sp = dv.kind.spec();
    let spec = (dv.kind == Kind::Eq3 && !small)
        .then_some(dv.f.spec.as_ref())
        .flatten()
        .map(|pre| std::sync::Arc::new(devdisp::Spec::eq3(pre, &dv.inp.v)));
    b.push(
        r,
        Ctl::DevBand(dv.f.guid.clone()),
        Look::Device {
            look: look.clone(),
            off: !dv.f.enabled,
            small,
            spec,
        },
        &format!("{} \u{00b7} click: choose it", sp.title),
    );
    if small || dv.kind != Kind::Compressor {
        return;
    }
    let tk = b.tk;
    let panes = devdisp::pane_rects(&tk, r, &look.panes);
    let meter = |i: usize| dv.f.meters.iter().find(|(p, _)| *p == i).map(|(_, v)| *v);
    let gr = (-meter(7).unwrap_or(0.0)).max(0.0);
    let lev = meter(8).unwrap_or(-120.0);
    // Le vu-metre : la reduction vive, de haut en bas (2,2 px par dB sur 60).
    if let Some(mr) = panes.get(2) {
        let h = ((gr * 2.2 / 60.0).min(1.0) as f32 * mr.h).round();
        if h >= 1.0 {
            b.push(
                R::new(mr.x + (mr.w * 0.2).round(), mr.y, (mr.w * 0.6).round(), h),
                Ctl::None,
                Look::Panel(Shade::Tint(tk.c.warn)),
                "",
            );
        }
    }
    // Le niveau du detecteur, sur la courbe.
    if let (Some(tr), true) = (panes.first(), lev > -119.0) {
        let v = &dv.inp.v;
        let x = ((lev + 60.0) / 60.0).clamp(0.0, 1.0) as f32;
        let out = devdisp::comp_out(v, lev);
        let y = ((-out) / 60.0).clamp(0.0, 1.0) as f32;
        let ds = b.s(6.0);
        b.push(
            R::new(
                tr.x + tr.w * x - ds / 2.0,
                tr.y + tr.h * y - ds / 2.0,
                ds,
                ds,
            ),
            Ctl::None,
            Look::Dot {
                color: tk.c.value,
                hollow: false,
            },
            "",
        );
    }
}

/// Les boutons `k0..k1`, en rangee depuis (x, y).
#[allow(clippy::too_many_arguments)]
fn knobs_range(
    b: &mut B,
    v: &View,
    d: &Data,
    m: &M,
    dv: &Dev,
    hit: &[bool],
    x: f32,
    y: f32,
    ks: std::ops::Range<usize>,
) {
    let k0 = ks.start;
    for j in ks {
        let r = R::new(x + (j - k0) as f32 * (m.kw + m.kg), y, m.kw, m.kh);
        knob(b, v, d, m, dv, j, r, hit.get(j).copied().unwrap_or(true));
    }
}

#[allow(clippy::too_many_arguments)]
fn knobs(b: &mut B, v: &View, d: &Data, m: &M, dv: &Dev, hit: &[bool], x: f32, y: f32, n: usize) {
    knobs_range(b, v, d, m, dv, hit, x, y, 0..n);
}

/// Un bouton du device : le bouton de toujours (`Ctl::Knob` sur la cle de
/// son parametre), plus grand, son nom musical dessous (sa valeur au survol
/// et au geste). Un temps cale tient sa division.
#[allow(clippy::too_many_arguments)]
fn knob(b: &mut B, v: &View, d: &Data, m: &M, dv: &Dev, j: usize, r: R, hit: bool) {
    let th = b.th;
    let kn = dv.kind.spec().knobs[j];
    let p = match kn.sync {
        Some(q) if dv.val(q).round() > 0.0 => q,
        _ => kn.p,
    };
    let key = dv.key(p);
    let fallback;
    let row = match dv.row(p) {
        Some(r) => r,
        None => {
            fallback = ParamRow {
                key: key.clone(),
                index: p,
                name: dv
                    .kind
                    .slider(p)
                    .map_or(kn.label.to_string(), |s| s.label.clone()),
                live: dv.live[p].unwrap_or_else(|| dv.kind.norm_default(p)),
                text: String::new(),
                steps: 0,
            };
            &fallback
        }
    };
    let ps = d.t.params.get(&key).cloned().unwrap_or_default();
    let standby = d.plan.standby.contains(&key);
    let base = if ps.sel || !ps.srcs.is_empty() {
        ps.base
    } else {
        row.live
    };
    let hover_slot = v.hover.source().or(v.carry.map(|c| c.0));
    let hl = hover_slot
        .filter(|s| ps.srcs.iter().any(|x| x.slot == *s))
        .map(|s| src_color(th, s));
    let value = house::text(dv.kind, p, dv.kind.value(p, base));
    b.push(
        r,
        Ctl::Knob(key),
        Look::Knob {
            v: base,
            depth: knob_depth(v, d, &ps),
            bipolar: kn.bip,
            enabled: true,
            rings: rings_of(d, th, &ps, standby),
            live: Some(row.live),
            label: kn.label.to_string(),
            value,
            hl,
            size: m.ks,
            dim: !dv.f.enabled || !hit,
            face: crate::osc::Face::Dial,
        },
        &if v.solo {
            solo::tip(d, row, &ps)
        } else {
            param_tip(d, row, &ps, standby)
        },
    );
}

/// Les cases de la queue d'un device.
fn tail_cells(b: &B, d: &Data, dv: &Dev) -> Vec<Vec<Cell>> {
    let tk = b.tk;
    let kind = dv.kind;
    let ch = tk.h.md;
    let mut rows = Vec::new();
    for row in kind.spec().tail {
        let mut cells = Vec::new();
        for t in *row {
            match *t {
                Tail::Seg { p, parts, per_row } => {
                    let cur = dv.val(p);
                    let sel = parts
                        .iter()
                        .enumerate()
                        .min_by(|a, b| (a.1.1 - cur).abs().total_cmp(&(b.1.1 - cur).abs()))
                        .map_or(0, |(i, _)| i);
                    let what = kind.slider(p).map_or("", |s| bare(&s.label));
                    for (ci, chunk) in parts.chunks(per_row.max(1)).enumerate() {
                        let labels: Vec<&str> = chunk.iter().map(|x| x.0).collect();
                        let ws = b.seg_widths(&labels, F::Seg, 8.0);
                        let mut dx = 0.0;
                        let mut pieces = Vec::new();
                        for (i, (label, val)) in chunk.iter().enumerate() {
                            let gi = ci * per_row.max(1) + i;
                            pieces.push(Piece {
                                dx,
                                w: ws[i],
                                h: ch,
                                ctl: Ctl::FxSet(dv.key(p), dv.norm(p, *val)),
                                look: Look::Seg {
                                    label: label.to_string(),
                                    icon: None,
                                    sel: gi == sel,
                                    first: i == 0,
                                    last: i + 1 == chunk.len(),
                                    font: F::Seg,
                                },
                                tip: format!("{what}: {}", house::text(kind, p, *val)),
                            });
                            dx += ws[i];
                        }
                        // Chaque rangee du choix est une case a elle.
                        if ci > 0 {
                            rows.push(std::mem::take(&mut cells));
                        }
                        cells.push(Cell { w: dx, pieces });
                    }
                }
                Tail::Cycle {
                    p,
                    vals,
                    names,
                    what,
                    after,
                } => {
                    let cur = dv.val(p);
                    let t = match names
                        .get((cur - kind.slider(p).map_or(0.0, |s| s.lo)).round() as usize)
                    {
                        Some(n) if !names.is_empty() => n.to_string(),
                        _ => house::text(kind, p, cur),
                    };
                    let label = match (what.is_empty(), after) {
                        (true, _) => t,
                        (false, true) => format!("{t} {what}"),
                        (false, false) => format!("{what} {t}"),
                    };
                    let next = vals
                        .iter()
                        .copied()
                        .find(|x| *x > cur + 1e-6)
                        .unwrap_or_else(|| vals.first().copied().unwrap_or(0.0));
                    let w = b.menu_w(&label);
                    let tip = format!(
                        "{}: {} \u{00b7} click: {}",
                        kind.slider(p).map_or("", |s| bare(&s.label)),
                        house::text(kind, p, cur),
                        house::text(kind, p, next)
                    );
                    cells.push(Cell {
                        w,
                        pieces: vec![Piece {
                            dx: 0.0,
                            w,
                            h: ch,
                            ctl: Ctl::FxSet(dv.key(p), dv.norm(p, next)),
                            look: Look::Menu {
                                label,
                                on: false,
                                enabled: true,
                                small: false,
                            },
                            tip,
                        }],
                    });
                }
                Tail::Sync { p, on } => {
                    let cur = dv.val(p).round();
                    let synced = cur > 0.0;
                    let labels = ["FREE", "SYNC"];
                    let ws = b.seg_widths(&labels, F::Seg, 8.0);
                    let set = [0.0, if synced { cur } else { on }];
                    let tips = [
                        "The time in milliseconds",
                        "The time in divisions of the tempo",
                    ];
                    let mut dx = 0.0;
                    let mut pieces = Vec::new();
                    for i in 0..2 {
                        pieces.push(Piece {
                            dx,
                            w: ws[i],
                            h: ch,
                            ctl: Ctl::FxSet(dv.key(p), dv.norm(p, set[i])),
                            look: Look::Seg {
                                label: labels[i].to_string(),
                                icon: None,
                                sel: (i == 1) == synced,
                                first: i == 0,
                                last: i == 1,
                                font: F::Seg,
                            },
                            tip: tips[i].to_string(),
                        });
                        dx += ws[i];
                    }
                    cells.push(Cell { w: dx, pieces });
                }
                Tail::Bits { p, labels } => {
                    let cur = dv.val(p).round().max(0.0) as i64;
                    let mut dx = 0.0;
                    let mut pieces = Vec::new();
                    for (k, label) in labels.iter().enumerate() {
                        let w = b.seg_widths(&[label], F::Seg, 8.0)[0];
                        let on = cur & (1 << k) != 0;
                        pieces.push(Piece {
                            dx,
                            w,
                            h: ch,
                            ctl: Ctl::FxSet(dv.key(p), dv.norm(p, (cur ^ (1 << k)) as f64)),
                            look: Look::Chip {
                                label: label.to_string(),
                                on,
                                standby: false,
                                amber: false,
                                enabled: true,
                                kind: Chip::Caps,
                            },
                            tip: format!(
                                "Invert the polarity of {}",
                                if k == 0 { "the left" } else { "the right" }
                            ),
                        });
                        dx += w + tk.sp.x4;
                    }
                    cells.push(Cell {
                        w: (dx - tk.sp.x4).max(0.0),
                        pieces,
                    });
                }
                Tail::Slider { p, label } => {
                    let key = dv.key(p);
                    // Comme un bouton : la base d'un parametre suivi ou
                    // module (le geste part d'elle), sinon ce qui joue.
                    let live = dv.live[p].unwrap_or_else(|| kind.norm_default(p));
                    let base = match d.t.params.get(&key) {
                        Some(ps) if ps.sel || !ps.srcs.is_empty() => ps.base,
                        _ => live,
                    };
                    let lw = tk.text_w(F::Band, label).ceil() + 2.0;
                    let sw = b.s(64.0);
                    let vt = house::text(kind, p, kind.value(p, base));
                    let vw = tk.text_w(F::Label, &vt).ceil() + 2.0;
                    let g6 = tk.sp.x6;
                    let what = kind.slider(p).map_or("", |s| bare(&s.label));
                    cells.push(Cell {
                        w: lw + g6 + sw + g6 + vw,
                        pieces: vec![
                            Piece {
                                dx: 0.0,
                                w: lw,
                                h: ch,
                                ctl: Ctl::None,
                                look: Look::Text {
                                    s: label.to_string(),
                                    font: F::Band,
                                    color: tk.c.dim,
                                    align: Align::Left,
                                },
                                tip: String::new(),
                            },
                            Piece {
                                dx: lw + g6,
                                w: sw,
                                h: b.s(16.0),
                                ctl: Ctl::Knob(key),
                                look: Look::Slider {
                                    v: base,
                                    enabled: true,
                                },
                                tip: format!("{what} \u{00b7} {vt} \u{00b7} drag (Shift: fine)"),
                            },
                            Piece {
                                dx: lw + g6 + sw + g6,
                                w: vw,
                                h: ch,
                                ctl: Ctl::None,
                                look: Look::Text {
                                    s: vt,
                                    font: F::Label,
                                    color: tk.c.dim,
                                    align: Align::Left,
                                },
                                tip: String::new(),
                            },
                        ],
                    });
                }
                Tail::Gr => {
                    let gr =
                        dv.f.meters
                            .iter()
                            .find(|(p, _)| *p == 7)
                            .map_or(0.0, |(_, v)| (-v).max(0.0));
                    let t = format!("GR -{gr:.1} dB");
                    let w = b.chip_w_pad("GR -24.0 dB", F::Small, 7.0);
                    cells.push(Cell {
                        w,
                        pieces: vec![Piece {
                            dx: 0.0,
                            w,
                            h: ch,
                            ctl: Ctl::None,
                            look: Look::Count {
                                text: t,
                                lit: gr > 0.05,
                            },
                            tip: String::new(),
                        }],
                    });
                }
            }
        }
        rows.push(cells);
    }
    rows.retain(|r| !r.is_empty());
    rows
}

/// La taille de la queue : la rangee la plus large, les rangees empilees.
fn rows_size(m: &M, cells: &[Vec<Cell>]) -> (f32, f32) {
    if cells.is_empty() {
        return (0.0, 0.0);
    }
    let w = cells
        .iter()
        .map(|r| r.iter().map(|c| c.w).sum::<f32>() + m.cg * (r.len() as f32 - 1.0).max(0.0))
        .fold(0.0f32, f32::max);
    let n = cells.len() as f32;
    (w, n * m.ch + (n - 1.0) * m.cg)
}

/// La largeur de la queue posee sur une seule ligne.
fn flat_w(m: &M, cells: &[Vec<Cell>]) -> f32 {
    let n = cells.iter().map(|r| r.len()).sum::<usize>() as f32;
    cells.iter().flatten().map(|c| c.w).sum::<f32>() + m.cg * (n - 1.0).max(0.0)
}

/// Les cases d'une rangee, depuis (x, y).
fn place_cells<'a>(b: &mut B, m: &M, row: impl Iterator<Item = &'a Cell>, x: f32, y: f32) {
    let mut xx = x;
    for cell in row {
        for pc in &cell.pieces {
            b.push(
                R::new(xx + pc.dx, y + (m.ch - pc.h) / 2.0, pc.w, pc.h),
                pc.ctl.clone(),
                pc.look.clone(),
                &pc.tip,
            );
        }
        xx += cell.w + m.cg;
    }
}

/// Les rangees de la queue, depuis (x, y).
fn place_rows(b: &mut B, m: &M, cells: &[Vec<Cell>], x: f32, y: f32) {
    for (i, row) in cells.iter().enumerate() {
        place_cells(b, m, row.iter(), x, y + i as f32 * (m.ch + m.cg));
    }
}

/// Toute la queue sur une ligne, depuis (x, y).
fn place_line(b: &mut B, m: &M, cells: &[Vec<Cell>], x: f32, y: f32) {
    place_cells(b, m, cells.iter().flatten(), x, y);
}

/// La rangee « + Effect » au bas de la liste : le menu rapide d'ajout.
pub(crate) fn add_row(b: &mut B, x: f32, y: f32, w: f32) -> f32 {
    let tk = b.tk;
    let h = b.s(30.0);
    let r = R::new(x, y, w, h);
    b.push(
        r,
        Ctl::AddFx,
        Look::Panel(Shade::Drop),
        "Add an FX: the quick menu, with everything in it",
    );
    let label = "Effect";
    let iw = tk.icon.md as f32;
    let lw = tk.text_w(F::LabelSemi, label).ceil() + 2.0;
    let total = iw + tk.sp.x6 + lw;
    let x0 = (r.cx() - total / 2.0).round();
    b.glyph(R::new(x0, y, iw, h), Icon::Plus, tk.c.text);
    b.text(
        R::new(x0 + iw + tk.sp.x6, y, lw, h),
        label,
        F::LabelSemi,
        tk.c.text,
        Align::Left,
    );
    y + h
}

/// Ou tomberait l'effet qu'on tire, dans la liste `pool` (x0, x1) : avant
/// quel effet (aucun : au bout) et le y du trait (a l'ecran) ; `copy` : il
/// reste la, sa copie peut se poser contre lui. Les en-tetes (`Ctl::FxHead`) disent les cartes ; la rangee
/// « + Effect » dit le bout.
pub(crate) fn grip_target(
    items: &[crate::build::Item],
    guid: &str,
    pool: (f32, f32),
    y: f32,
    copy: bool,
) -> (Option<String>, Option<f32>) {
    let inside = |r: &R| r.x >= pool.0 - 0.5 && r.x < pool.1;
    let mut heads: Vec<(R, &str)> = items
        .iter()
        .filter_map(|i| match &i.ctl {
            Ctl::FxHead(g) if inside(&i.r) => Some((i.r, g.as_str())),
            _ => None,
        })
        .collect();
    heads.sort_by(|a, b| a.0.y.total_cmp(&b.0.y));
    // Une carte a plusieurs en-tetes (un device : sa colonne de tete ; une
    // carte : sa bande et son nom) : le plus haut de chacune.
    heads.dedup_by(|a, b| a.1 == b.1);
    let before = heads
        .iter()
        .find(|(r, g)| (copy || *g != guid) && r.cy() > y)
        .map(|(r, g)| (g.to_string(), r.y));
    match before {
        Some((g, top)) => (Some(g), Some(top - 1.0)),
        None => {
            let end = items
                .iter()
                .filter(|i| i.ctl == Ctl::AddFx && inside(&i.r) && i.r.h > 24.0)
                .map(|i| i.r.y)
                .fold(f32::MAX, f32::min);
            (None, (end < f32::MAX).then_some(end))
        }
    }
}

/// Les bords (x) de la liste des effets.
pub(crate) fn list_span(items: &[crate::build::Item]) -> Option<(f32, f32)> {
    items
        .iter()
        .find(|i| i.ctl == Ctl::FxList)
        .map(|i| (i.r.x, i.r.right()))
}
