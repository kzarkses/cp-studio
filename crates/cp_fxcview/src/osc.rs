//! Les trois oscillateurs de la Source (la maquette `Osc.dc.html`) : A, B et
//! C toujours la, chacun son bouton d'allumage, chacun la MEME taille et les
//! memes places dans les quatre modes. Rien ne bouge quand on change de mode.
//!
//! Deux largeurs : une ligne par oscillateur (75 px), ou une carte par
//! oscillateur (238 px), cote a cote tant qu'il y a la place. Dans l'une
//! comme dans l'autre, dans cet ordre : la hauteur en chiffres, l'affichage
//! (il se tire a la souris), les deux grands reglages du mode, les trois qui
//! vont avec lui, la couleur (Noise, Color, FM), la sortie (Pan, Level).
//!
//! Un nombre (la hauteur, l'unisson) est un bouton tourne qui a un autre
//! VISAGE ([`Face`]) : memes gestes, meme menu, memes liens, meme ROLL.
//! Un reglage sans effet a cet instant ([`acts`]) est estompe ; ROLL le
//! laisse. Un oscillateur eteint est voile, sauf s'il module son voisin (la
//! FM se prend avant le niveau).

use cp_fxc::rollsafe;
use cp_gfx::path::Path;
use cp_gfx::text::{Align, TextCache};
use cp_gfx::{Canvas, Color};
use cp_source::{
    FmFrom, FmType, LAYERS, Mode, fine_ct, fm_from, fm_type, g, gen_of, layer_on, layer_param,
    layer_x, p, pitch_st, unison_of, x, x_of,
};
use cp_ui::Tokens;
use cp_ui::paint::{Corners, rline, rline_c, rrect, rrect_c};

use crate::build::{B, Disp, F, Look, Ring, Shade};
use crate::draw::put;
use crate::panels::SRC;
use crate::source::{band, val};
use crate::{Act, Ctl, Data, Drag, Js, Mods, R, View};

/// Le visage d'un bouton tourne : le cadran, ou un nombre.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Face {
    #[default]
    Dial,
    /// Un nombre dans un creux, son unite plus petite ; dessous, sa course.
    Num,
    /// Une note, a la place de KEY : un clic rend KEY.
    Note,
    /// L'unisson : son nombre et sept cases.
    Voices,
}

/// Un cran de molette d'un reglage par pas, et le meme avec Shift (rien : le
/// cran de tous).
pub(crate) fn notch(c: &Ctl) -> Option<(f64, f64)> {
    let Ctl::Js(SRC, i) = c else { return None };
    let same = |q: f64| Some((q, q));
    match (gen_of(*i), x_of(*i)) {
        (Some((_, g::PITCH)), _) => same(1.0 / 48.0),
        (Some((_, g::VOICES)), _) => same(1.0 / 6.0),
        // Cinq cents, un avec Shift.
        (_, Some((_, x::FINE))) => Some((0.025, 0.005)),
        (_, Some((_, x::BASE))) => same(1.0 / 127.0),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Ce qui s'entend

/// D'ou vient la FM d'une couche. Un plugin d'avant n'a pas ce reglage : A
/// par B, B par C, C par elle-meme.
pub(crate) fn fm_src(j: &Js, l: usize) -> FmFrom {
    if j.has(fm_from(l)) {
        FmFrom::of(j.n(fm_from(l)))
    } else {
        FmFrom::Layer((l + 1).min(LAYERS - 1))
    }
}

/// Comment elle agit (un plugin d'avant : la phase).
pub(crate) fn fm_kind(j: &Js, l: usize) -> FmType {
    if j.has(fm_type(l)) {
        FmType::of(j.n(fm_type(l)))
    } else {
        FmType::Phase
    }
}

/// Le nom du bouton de FM : « FM B », « RM C », « AM self », « FM noise ».
fn fm_name(j: &Js, l: usize) -> String {
    let from = match fm_src(j, l) {
        FmFrom::Noise => "noise",
        s if s.own(l) => "self",
        FmFrom::Layer(k) => NAMES[k.min(LAYERS - 1)],
    };
    format!("{} {from}", fm_kind(j, l).short())
}

/// Ce qu'il fait, en clair (son infobulle).
fn fm_tip(j: &Js, l: usize) -> String {
    let to = NAMES[l];
    let from = match fm_src(j, l) {
        FmFrom::Noise => "Noise".to_string(),
        s if s.own(l) => to.to_string(),
        FmFrom::Layer(k) => NAMES[k.min(LAYERS - 1)].to_string(),
    };
    let to = if from == to { "itself" } else { to };
    let how = match fm_kind(j, l) {
        FmType::Phase => "phase",
        FmType::Linear => "frequency, linear",
        FmType::Expo => "frequency, octaves",
        FmType::Ring => "ring",
        FmType::Am => "level",
    };
    format!("{from} modulates {to}: {how}\nRight-click: from what, and how")
}

/// La Source telle qu'elle joue : ses reglages, et ceux qu'un lien bouge
/// (leur base ne dit pas tout).
pub(crate) struct Live<'a> {
    pub j: &'a Js,
    pub moved: &'a dyn Fn(usize) -> bool,
}

impl Live<'_> {
    fn some(&self, i: usize, at: f64) -> bool {
        self.j.n(i) > at || (self.moved)(i)
    }
    fn mode(&self, l: usize) -> Mode {
        Mode::of(self.j.n(layer_param(l, g::MODE)))
    }
    pub fn on(&self, l: usize) -> bool {
        // Un plugin d'avant « A On » n'a pas ce reglage : A y joue toujours.
        !self.j.has(layer_on(l)) || self.j.n(layer_on(l)) >= 0.5
    }
    /// La couche dont `l` prend sa FM, quand elle s'entend (des grains n'ont
    /// ni phase ni vitesse a bouger : l'anneau et l'amplitude seulement).
    fn fed_by(&self, l: usize) -> Option<usize> {
        let deaf = self.mode(l) == Mode::Granular && fm_kind(self.j, l).bends();
        match fm_src(self.j, l) {
            FmFrom::Layer(k) if k != l && !deaf && self.some(layer_x(l, x::FM), 0.005) => Some(k),
            _ => None,
        }
    }
    /// Les couches qui s'entendent : allumees, ou lues par la FM d'une qui
    /// s'entend, de proche en proche.
    fn all_heard(&self) -> [bool; LAYERS] {
        let mut h = std::array::from_fn(|l| self.on(l));
        for _ in 1..LAYERS {
            for l in 0..LAYERS {
                if let Some(k) = self.fed_by(l).filter(|_| h[l]) {
                    h[k] = true;
                }
            }
        }
        h
    }
    /// Les couches (qui s'entendent) que celle-ci module.
    pub fn feeds(&self, l: usize) -> Vec<usize> {
        let h = self.all_heard();
        (0..LAYERS)
            .filter(|&k| h[k] && self.fed_by(k) == Some(l))
            .collect()
    }
    /// S'entend-elle, elle ou ce qu'elle module ?
    pub fn heard(&self, l: usize) -> bool {
        l < LAYERS && self.all_heard()[l]
    }
    /// Le filtre est sur OFF (et rien ne mene son type).
    pub fn no_filter(&self) -> bool {
        rollsafe::filter_off(self.j.n(p::FILTER_TYPE)) && !(self.moved)(p::FILTER_TYPE)
    }
    /// Pourquoi ce reglage n'a pas d'effet dans son mode (rien : il en a).
    pub fn idle(&self, i: usize) -> Option<&'static str> {
        if rollsafe::FILTER_KNOBS.contains(&i) {
            return self.no_filter().then_some("No effect: the filter is OFF");
        }
        let (l, gi, k) = match (gen_of(i), x_of(i)) {
            (Some((l, gi)), _) => (l, Some(gi), None),
            (_, Some((l, k))) => (l, None, Some(k)),
            _ => return None,
        };
        let m = self.mode(l);
        let cyc = matches!(m, Mode::Osc | Mode::Wavetable);
        let snd = matches!(m, Mode::Sample | Mode::Granular);
        let one = !self.some(layer_param(l, g::VOICES), 1.0 / 12.0);
        let no_loop = !self.some(layer_param(l, g::LOOP), 0.499);
        let other = |ok: bool| (!ok).then_some("No effect in this mode");
        match (gi, k) {
            (Some(g::SHAPE), _) => other(m == Mode::Osc),
            (Some(g::VOICES), _) => other(cyc),
            (Some(g::DETUNE), _) | (_, Some(x::SPREAD)) => {
                other(cyc).or(one.then_some("No effect with one voice"))
            }
            (Some(g::POSITION), _) => other(matches!(m, Mode::Wavetable | Mode::Granular)),
            (Some(g::WARP), _) => other(m == Mode::Wavetable),
            (Some(g::START | g::LENGTH | g::LOOP), _) => other(m == Mode::Sample),
            (Some(g::SIZE | g::DENSITY | g::SPRAY), _) => other(m == Mode::Granular),
            (_, Some(x::REVERSE)) => other(snd),
            (_, Some(x::LOOP_START | x::LOOP_END | x::XFADE)) => {
                other(m == Mode::Sample).or(no_loop.then_some("No effect: LOOP is off"))
            }
            (_, Some(x::COLOR)) => {
                (!self.some(layer_x(l, x::NOISE), 0.01)).then_some("No effect without noise")
            }
            (_, Some(x::FM)) => (m == Mode::Granular && fm_kind(self.j, l).bends())
                .then_some("Grains take Ring and AM only\nRight-click: from what, and how"),
            // Le niveau et le panoramique viennent apres la prise de la FM.
            (Some(g::LEVEL), _) | (_, Some(x::PAN)) => {
                (!self.on(l)).then_some("No effect: only its FM is heard")
            }
            _ => None,
        }
    }
    /// Ce reglage s'entend-il, la Source reglee ainsi ?
    pub fn acts(&self, i: usize) -> bool {
        let layer = gen_of(i).map(|q| q.0).or(x_of(i).map(|q| q.0));
        layer.is_none_or(|l| self.heard(l)) && self.idle(i).is_none()
    }
}

/// Un reglage de CP Source est-il mene (un lien, un axe du pad) ?
pub(crate) fn moved(t: &cp_fxc::model::Track, guid: Option<&str>, i: usize) -> bool {
    guid.is_some_and(|gd| {
        t.params
            .get(&cp_fxc::model::pkey(gd, cp_source::link_target(i)))
            .is_some_and(cp_fxc::model::PState::led)
    })
}

// ---------------------------------------------------------------------------
// L'affichage

const NAMES: [&str; 3] = ["A", "B", "C"];

/// La forme d'une couche a la phase `q` (l'onde que la FM lit).
fn wave_at(j: &Js, l: usize, q: f64) -> f64 {
    match Mode::of(j.n(layer_param(l, g::MODE))) {
        Mode::Osc => crate::source::morph(q, j.n(layer_param(l, g::SHAPE))),
        Mode::Wavetable => crate::source::table_at(
            q,
            j.n(layer_param(l, g::POSITION)),
            j.n(layer_param(l, g::WARP)),
        ),
        // Un son module aussi, mais son onde ne tient pas dans deux cycles.
        _ => 0.0,
    }
}

/// L'onde `wave` de la couche `l` sous sa FM : `n` + 1 points d'egale
/// distance, `cycles` tours en tout (les lois du moteur, d'ou qu'elle vienne
/// et de quelque facon qu'elle agisse).
pub(crate) fn fm_wave(
    j: &Js,
    l: usize,
    cycles: f64,
    n: usize,
    wave: &dyn Fn(f64) -> f64,
) -> Vec<f64> {
    let v = j.n(layer_x(l, x::FM));
    let step = cycles / n as f64;
    if v <= 0.0 {
        return (0..=n).map(|i| wave(i as f64 * step)).collect();
    }
    let (from, kind) = (fm_src(j, l), fm_kind(j, l));
    let st = |l: usize| {
        pitch_st(j.n(layer_param(l, g::PITCH))) + fine_ct(j.n(layer_x(l, x::FINE))) / 100.0
    };
    let layer = |k: usize| {
        let ratio = ((st(k) - st(l)) / 12.0).exp2();
        move |t: f64| wave_at(j, k, t * ratio)
    };
    let noise = |t: f64| crate::source::hash((t / step) as u32 + 977) as f64;
    let mut out = vec![0.0; n + 1];
    let mut draw = |src: Option<&dyn Fn(f64) -> f64>| {
        cp_source::fm_draw(
            kind,
            cp_source::fm_depth(kind, from.own(l), v),
            step * (n + 1) as f64,
            wave,
            src,
            &mut out,
        )
    };
    match from {
        s if s.own(l) => draw(None),
        FmFrom::Layer(k) => draw(Some(&layer(k))),
        FmFrom::Noise => draw(Some(&noise)),
    }
    out
}

// ---------------------------------------------------------------------------
// Les places

/// Comment les trois se rangent dans une largeur.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Plan {
    pub cards: bool,
    /// Une carte plus etroite que la sienne : ses petits boutons sur trois
    /// rangees de trois.
    tiny: bool,
    /// Par rangee, la largeur et la hauteur de chacun, l'ecart.
    per: usize,
    w: f32,
    h: f32,
    gap: f32,
    pub total: f32,
}

/// Sous cette largeur (px de la maquette), une ligne ne tient pas.
const LINE_MIN: f32 = 810.0;
const CARD: f32 = 298.0;

pub(crate) fn plan(b: &B, w: f32, want_cards: bool) -> Plan {
    let s = |v: f32| b.s(v);
    if !want_cards && w >= s(LINE_MIN) {
        let (h, gap) = (s(75.0), b.tk.sp.x4);
        return Plan {
            cards: false,
            tiny: false,
            per: 1,
            w,
            h,
            gap,
            total: 3.0 * h + 2.0 * gap,
        };
    }
    let gap = b.tk.sp.x6;
    let per = (((w + gap) / (s(CARD) + gap)).floor() as usize).clamp(1, LAYERS);
    let cw = ((w - gap * (per as f32 - 1.0)) / per as f32).floor();
    let rows = LAYERS.div_ceil(per) as f32;
    let tiny = cw < s(270.0);
    let h = s(if tiny { 366.0 } else { 238.0 });
    Plan {
        cards: true,
        tiny,
        per,
        w: cw,
        h,
        gap,
        total: rows * h + (rows - 1.0) * gap,
    }
}

/// Pose les trois oscillateurs dans la largeur de `r`, depuis `r.y`.
pub(crate) fn place(b: &mut B, d: &Data, j: &Js, r: R, pl: &Plan) {
    let guid = d.guids.source.clone();
    let is_moved = |i: usize| moved(d.t, guid.as_deref(), i);
    let live = Live {
        j,
        moved: &is_moved,
    };
    for l in 0..LAYERS {
        let (c, row) = (l % pl.per, l / pl.per);
        let at = R::new(
            r.x + (pl.w + pl.gap) * c as f32,
            r.y + (pl.h + pl.gap) * row as f32,
            pl.w,
            pl.h,
        );
        one(b, d, &live, l, at, pl);
    }
}

/// Un reglage a poser : son rang, son nom, bipolaire.
#[derive(Clone, Copy)]
struct K(usize, &'static str, bool);

fn one(b: &mut B, d: &Data, lv: &Live, l: usize, r: R, pl: &Plan) {
    let (cards, tiny) = (pl.cards, pl.tiny);
    let tk = b.tk;
    let j = lv.j;
    let s = |v: f32| tk.s(v);
    let q = |gi: usize| layer_param(l, gi);
    let xk = |k: usize| layer_x(l, k);
    let mode = lv.mode(l);
    let (on, feeds) = (lv.on(l), lv.feeds(l));
    let lit = on || !feeds.is_empty();
    // Toute la carte : la ou un son depose va a cette couche.
    b.push(
        r,
        Ctl::SourceBand(band::GEN + l as u8),
        Look::Panel(Shade::Well),
        "",
    );
    let g6 = tk.sp.x6;
    let pad = s(5.0);
    let bh = s(22.0);

    // La tete : l'allumage, la lettre, ce qu'elle module, le mode.
    let (hx, hy) = (r.x + pad, if cards { r.y + s(6.0) } else { r.y + s(11.0) });
    b.push(
        R::new(hx, hy, bh, bh),
        Ctl::SourceLayerSwitch(l as u8),
        Look::Osc(OLook::Power { on }),
        match (on, !feeds.is_empty()) {
            (true, _) => "Switch this oscillator off",
            (_, true) => "Switch this oscillator on (off, it still modulates)",
            _ => "Switch this oscillator on",
        },
    );
    let nx = hx + bh + g6;
    let nw = tk.text_w(F::Title, NAMES[l]).ceil() + 2.0;
    b.text(
        R::new(nx, hy, nw, bh),
        NAMES[l],
        F::Title,
        if lit { tk.c.bright } else { tk.c.faint },
        Align::Left,
    );
    if let Some(&first) = feeds.first() {
        let to: String = feeds.iter().map(|&k| NAMES[k]).collect();
        let t = if cards && !tiny {
            format!("{} → {to}", fm_kind(j, first).short())
        } else {
            format!("→{to}")
        };
        let tw = tk.text_w(F::SmallBold, &t).ceil() + s(10.0);
        let th = s(15.0);
        b.push(
            R::new(nx + nw + s(4.0), hy + ((bh - th) / 2.0).round(), tw, th),
            Ctl::None,
            Look::Osc(OLook::Tag(t)),
            "",
        );
    }
    let (mw, mh) = (if cards && !tiny { s(29.0) } else { s(19.0) }, s(20.0));
    let (mx, my) = if cards {
        (r.right() - pad - mw * 4.0, r.y + s(7.0))
    } else {
        (hx, r.y + s(43.0))
    };
    let cur = Mode::ALL.iter().position(|m| *m == mode).unwrap_or(0);
    for (i, tip) in [
        "Oscillator: one shape that morphs",
        "Wavetable: eight shapes, glide from one to the next",
        "Sample: the sound played at the note's pitch",
        "Granular: grains of the sound",
    ]
    .into_iter()
    .enumerate()
    {
        b.push(
            R::new(mx + mw * i as f32, my, mw, mh),
            Ctl::JsSet(SRC, q(g::MODE), i as i32),
            Look::Osc(OLook::Mode {
                k: i as u8,
                sel: i == cur,
                lit,
            }),
            tip,
        );
    }
    let veil_from = b.items.len();

    // La hauteur : des chiffres qu'on tire, KEY et SNAP.
    let body = s(67.0);
    let (px, py) = if cards {
        (r.x + pad + 1.0, r.y + s(32.0))
    } else {
        (hx + s(78.0) + g6, r.y + s(4.0))
    };
    let pw = s(64.0);
    face(
        b,
        j,
        R::new(px, py, pw, s(25.0)),
        K(q(g::PITCH), "Pitch", true),
        Face::Num,
        "Semitones",
    );
    face(
        b,
        j,
        R::new(px, py + s(27.0), pw, s(19.0)),
        K(xk(x::FINE), "Fine", true),
        Face::Num,
        "Cents",
    );
    let (ky, kh) = (py + s(48.0), s(18.0));
    let half = ((pw - s(2.0)) / 2.0).floor();
    let follow = j.n(xk(x::FOLLOW)) >= 0.5;
    if follow {
        mini(
            b,
            R::new(px, ky, half, kh),
            xk(x::FOLLOW),
            "KEY",
            true,
            false,
            "Follows the note played · click: a fixed note",
        );
    } else {
        face(
            b,
            j,
            R::new(px, ky, half, kh),
            K(xk(x::BASE), "Base", false),
            Face::Note,
            "A fixed note: drag it · click: follow the note played",
        );
    }
    mini(
        b,
        R::new(px + pw - half, ky, half, kh),
        xk(x::SNAP),
        "SNAP",
        j.n(xk(x::SNAP)) >= 0.5,
        false,
        "Snap the pitch to the scale",
    );

    // Les largeurs des quatre blocs : douze cases, la meme pour toutes.
    let u = if tiny {
        ((r.w - 2.0 * pad - 2.0) / 3.0).floor()
    } else if cards {
        ((r.w - 2.0 * pad - 2.0 - g6) / 6.0).floor()
    } else {
        // 46, un peu moins quand l'affichage n'a plus ses 118.
        ((r.w - s(306.0)) / 12.0).floor().clamp(s(42.0), s(46.0))
    };
    // L'affichage : le seul qui s'etire.
    let dx = px + pw + g6;
    let dr = if cards {
        R::new(dx, py, r.right() - pad - 1.0 - dx, body)
    } else {
        let right = r.right() - pad - 12.0 * u - 4.0 * g6;
        R::new(dx, py, (right - dx).max(s(60.0)), body)
    };
    b.push(
        dr,
        Ctl::OscArea(l as u8),
        Look::Display(Box::new(crate::source::gen_disp(
            j,
            l,
            mode,
            d.source_waves[l],
        ))),
        match mode {
            Mode::Osc => "Drag: the shape",
            Mode::Wavetable => "Drag: the place in the table",
            Mode::Sample => "Drag a mark: start, end, loop",
            Mode::Granular => "Drag: where the grains come from",
        },
    );
    if matches!(mode, Mode::Sample | Mode::Granular) {
        strip(b, d, j, l, mode, follow, dr);
    }

    // Les quatre blocs.
    let (rows, ys): ([(f32, f32); 4], f32) = if tiny {
        let (x0, y) = (r.x + pad + 1.0, |k: f32| r.y + s(103.0 + 64.0 * k + 4.0));
        (
            [
                (x0, r.y + s(103.0)),
                (x0, y(1.0)),
                (x0, y(2.0)),
                (x0, y(3.0)),
            ],
            s(64.0),
        )
    } else if cards {
        let (x0, y1, y2) = (r.x + pad + 1.0, r.y + s(103.0), r.y + s(171.0));
        let x1 = x0 + 4.0 * u + g6;
        let x2 = x0 + 3.0 * u + g6;
        ([(x0, y1), (x0, y2), (x2, y2), (x1, y1)], s(64.0))
    } else {
        let x0 = dr.right() + g6;
        let y = py;
        (
            [
                (x0, y),
                (x0 + 4.0 * u + g6, y),
                (x0 + 7.0 * u + 2.0 * g6, y),
                (x0 + 10.0 * u + 3.0 * g6, y),
            ],
            body,
        )
    };
    // Le fond du bloc du mode, ses deux moities.
    let (x0, y0) = rows[0];
    let hw = if tiny { 1.5 * u } else { 2.0 * u };
    b.push(
        R::new(x0, y0, 2.0 * hw, ys),
        Ctl::None,
        Look::Panel(Shade::Flat(tk.c.raised.fade(0.45), Corners::ALL.0)),
        "",
    );
    let big = |b: &mut B, i: usize, k: K| {
        let w = s(64.0);
        let cx = x0 + hw * (i as f32 + 0.5);
        dial(
            b,
            lv,
            R::new((cx - w / 2.0).round(), y0, w, ys),
            k,
            38.0,
            "",
        );
    };
    match mode {
        Mode::Osc => {
            big(b, 0, K(q(g::SHAPE), "Shape", false));
            waves(b, j, l, R::new(x0 + hw, y0, hw, ys));
        }
        Mode::Wavetable => {
            big(b, 0, K(q(g::POSITION), "Pos", false));
            big(b, 1, K(q(g::WARP), "Warp", false));
        }
        Mode::Sample => {
            big(b, 0, K(q(g::START), "Start", false));
            big(b, 1, K(q(g::LENGTH), "Length", false));
        }
        Mode::Granular => {
            big(b, 0, K(q(g::POSITION), "Pos", false));
            big(b, 1, K(q(g::SIZE), "Size", false));
        }
    }
    // Un bouton de 58 dans sa rangee : son nom a la hauteur des grands.
    let dy = if cards { s(0.0) } else { s(6.0) };
    let small = |b: &mut B, at: (f32, f32), i: f32, w: f32, y: f32, k: K, tip: &str| {
        let cell = R::new((at.0 + w * i).round(), at.1 + y, w, s(58.0));
        dial(b, lv, cell, k, 32.0, tip);
    };
    let at = rows[1];
    match mode {
        Mode::Osc | Mode::Wavetable => {
            face(
                b,
                j,
                R::new(at.0, at.1 + dy, u, s(58.0)),
                K(q(g::VOICES), "Voices", false),
                Face::Voices,
                "Unison voices",
            );
            small(b, at, 1.0, u, dy, K(q(g::DETUNE), "Detune", false), "");
            small(b, at, 2.0, u, dy, K(xk(x::SPREAD), "Spread", false), "");
        }
        Mode::Sample => {
            small(b, at, 0.0, u, dy, K(xk(x::LOOP_START), "Loop S", false), "");
            small(b, at, 1.0, u, dy, K(xk(x::LOOP_END), "Loop E", false), "");
            small(b, at, 2.0, u, dy, K(xk(x::XFADE), "X-Fade", false), "");
        }
        Mode::Granular => {
            let w = 1.5 * u;
            small(b, at, 0.0, w, dy, K(q(g::DENSITY), "Density", false), "");
            small(b, at, 1.0, w, dy, K(q(g::SPRAY), "Spray", false), "");
        }
    }
    let at = rows[2];
    small(b, at, 0.0, u, dy, K(xk(x::NOISE), "Noise", false), "");
    small(b, at, 1.0, u, dy, K(xk(x::COLOR), "Color", true), "");
    let cell = R::new((at.0 + 2.0 * u).round(), at.1 + dy, u, s(58.0));
    dial(b, lv, cell, K(xk(x::FM), "", false), 32.0, &fm_tip(j, l));
    if let Some(Look::Knob { label, .. }) = b.items.last_mut().map(|i| &mut i.look) {
        *label = fm_name(j, l);
    }
    let at = rows[3];
    let dy = s(6.0);
    let w = if tiny { 1.5 * u } else { u };
    small(b, at, 0.0, w, dy, K(xk(x::PAN), "Pan", true), "");
    small(b, at, 1.0, w, dy, K(q(g::LEVEL), "Level", false), "");

    // Eteint : un voile sur tout sauf la tete (ses reglages se tournent
    // quand meme).
    if !lit && b.items.len() > veil_from {
        let e = 1.0;
        let v = if cards {
            let y = r.y + s(31.0);
            R::new(r.x + e, y, r.w - 2.0 * e, r.bottom() - e - y)
        } else {
            R::new(
                px - s(2.0),
                r.y + e,
                r.right() - e - px + s(2.0),
                r.h - 2.0 * e,
            )
        };
        b.push(
            v,
            Ctl::None,
            Look::Panel(Shade::Flat(tk.c.bar.fade(0.6), Corners::ALL.0)),
            "",
        );
    }
}

/// Un cadran, estompe quand il est sans effet (son infobulle dit pourquoi).
fn dial(b: &mut B, lv: &Live, r: R, k: K, size: f32, tip: &str) {
    let idle = lv.idle(k.0);
    let tip = match (idle, tip) {
        (Some(why), _) => why,
        (None, "") => "Drop a source here to modulate it",
        (None, t) => t,
    };
    b.knob(
        r,
        Ctl::Js(SRC, k.0),
        lv.j.n(k.0),
        k.1,
        &val(lv.j, k.0),
        true,
        k.2,
        tip,
    );
    let sz = b.s(size);
    if let Some(Look::Knob { size, dim, .. }) = b.items.last_mut().map(|i| &mut i.look) {
        *size = sz;
        *dim = idle.is_some();
    }
}

/// Un nombre : un bouton tourne d'un autre visage.
fn face(b: &mut B, j: &Js, r: R, k: K, f: Face, tip: &str) {
    b.knob(
        r,
        Ctl::Js(SRC, k.0),
        j.n(k.0),
        k.1,
        &val(j, k.0),
        true,
        k.2,
        tip,
    );
    let sz = b.s(20.0);
    if let Some(Look::Knob { face, size, .. }) = b.items.last_mut().map(|i| &mut i.look) {
        *face = f;
        *size = sz;
    }
}

/// Un petit interrupteur en capitales (`over` : pose sur l'affichage).
fn mini(b: &mut B, r: R, i: usize, label: &str, on: bool, over: bool, tip: &str) {
    b.push(
        r,
        Ctl::JsToggle(SRC, i),
        Look::Osc(OLook::Mini {
            label: label.to_string(),
            on,
            over,
        }),
        tip,
    );
}

/// Les quatre ondes a cote de Shape : un clic y va droit.
fn waves(b: &mut B, j: &Js, l: usize, r: R) {
    let (w, h, gp) = (b.s(36.0), b.s(22.0), b.s(3.0));
    let v = j.n(layer_param(l, g::SHAPE));
    let x0 = (r.cx() - w - gp / 2.0).round();
    let y0 = (r.cy() - h - gp / 2.0).round();
    for (i, tip) in ["Sine", "Triangle", "Saw", "Square"]
        .into_iter()
        .enumerate()
    {
        b.push(
            R::new(
                x0 + (w + gp) * (i % 2) as f32,
                y0 + (h + gp) * (i / 2) as f32,
                w,
                h,
            ),
            Ctl::OscWave(l as u8, i as u8),
            Look::Osc(OLook::Wave {
                k: i as u8,
                on: (v - i as f64 / 3.0).abs() < 0.01,
            }),
            tip,
        );
    }
}

/// La bande au bas de l'affichage d'un son : son nom, sa note, LOOP, REV.
fn strip(b: &mut B, d: &Data, j: &Js, l: usize, mode: Mode, follow: bool, dr: R) {
    let tk = b.tk;
    let s = |v: f32| tk.s(v);
    let h = s(15.0);
    let gp = s(3.0);
    let y = dr.bottom() - h - gp;
    let mut right = dr.right() - s(4.0);
    let put_right = |b: &mut B, i: usize, label: &str, tip: &str, right: &mut f32| {
        let w = tk.text_w(F::Micro, label).ceil() + s(10.0);
        *right -= w;
        mini(
            b,
            R::new(*right, y, w, h),
            i,
            label,
            j.n(i) >= 0.5,
            true,
            tip,
        );
        *right -= gp;
    };
    put_right(b, layer_x(l, x::REVERSE), "REV", "Reversed", &mut right);
    if mode == Mode::Sample {
        put_right(
            b,
            layer_param(l, g::LOOP),
            "LOOP",
            "Loop the region while the note is held",
            &mut right,
        );
        // Sa note d'origine (sans KEY, elle est deja a gauche).
        let w = s(26.0);
        if follow && right - w > dr.x + s(4.0) {
            right -= w;
            face(
                b,
                j,
                R::new(right, y, w, h),
                K(layer_x(l, x::BASE), "Root", false),
                Face::Note,
                "The note this sound was played at",
            );
            right -= gp;
        }
    }
    let name = d.source_samples.get(l).copied().unwrap_or("");
    let (name, empty) = match name {
        "" => ("Drop a WAV", true),
        n => (n, false),
    };
    let x0 = dr.x + s(4.0);
    let w = (tk.text_w(F::Small, name).ceil() + s(12.0)).min(right - x0);
    if w > s(16.0) {
        b.push(
            R::new(x0, y, w, h),
            Ctl::SourceSample(l as u8),
            Look::Osc(OLook::File {
                name: name.to_string(),
                empty,
            }),
            "The sound of this oscillator: drop a WAV here, or click to take the file selected in the browser",
        );
    }
}

/// Le choix entre les deux largeurs (a droite de la rangee du haut).
pub(crate) fn layout_seg(b: &mut B, x: f32, y: f32, h: f32, cards: bool) {
    let w = b.s(28.0);
    for (i, tip) in ["Full width: one line each", "Small width: one card each"]
        .into_iter()
        .enumerate()
    {
        b.push(
            R::new(x + w * i as f32, y, w, h),
            Ctl::OscCards(i == 1),
            Look::Osc(OLook::Lay {
                cards: i == 1,
                sel: cards == (i == 1),
            }),
            tip,
        );
    }
}

// ---------------------------------------------------------------------------
// Les gestes de l'affichage

/// Ce qu'on tient dans l'affichage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Grab {
    /// Le grand reglage du mode (Shape, Pos), en glissant n'importe ou.
    Main(usize),
    Start,
    End,
    LoopS,
    LoopE,
}

/// Un geste dans l'affichage d'un oscillateur : relatif, Shift dix fois plus
/// fin, sans saut.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AreaDrag {
    pub l: usize,
    grab: Grab,
    x0: f32,
    /// La place tenue au depart (0..1 de l'affichage, ou la valeur).
    v0: f64,
    /// Debut, longueur, boucle au depart.
    at: [f64; 4],
    fine: bool,
    moved: bool,
}

impl View {
    fn js_v(&self, i: usize) -> Option<(f64, bool)> {
        self.items.iter().find_map(|it| match (&it.ctl, &it.look) {
            (Ctl::Js(SRC, p), Look::Knob { v, dim, .. }) if *p == i => Some((*v, *dim)),
            _ => None,
        })
    }

    /// Le reglage que l'affichage d'une couche mene (son menu, un lacher).
    pub(crate) fn osc_main(&self, l: usize) -> Option<Ctl> {
        [g::SHAPE, g::POSITION, g::START]
            .into_iter()
            .map(|gi| layer_param(l, gi))
            .find(|&i| self.js_v(i).is_some())
            .map(|i| Ctl::Js(SRC, i))
    }

    /// Un clic sur la note fixe (a la place de KEY) rend KEY.
    pub(crate) fn key_back(&self, c: &Ctl) -> Option<Act> {
        let Ctl::Js(SRC, i) = c else { return None };
        let (l, k) = x_of(*i)?;
        let key = Ctl::JsToggle(SRC, layer_x(l, x::FOLLOW));
        let shown = self.items.iter().any(|i| i.ctl == key);
        (k == x::BASE && !shown).then(|| Act::Click(key, Mods::default()))
    }

    /// La couche sous un point (la ou un son depose va).
    pub fn osc_at(&self, x: f32, y: f32) -> Option<usize> {
        self.items.iter().find_map(|i| match i.ctl {
            Ctl::SourceBand(id) if i.r.has(x, y) => crate::band_layer(id),
            _ => None,
        })
    }

    pub(crate) fn osc_down(&mut self, l: usize, x: f32, dbl: bool, mods: Mods) -> Option<Act> {
        let r = self.rect_of(&Ctl::OscArea(l as u8))?;
        let t = ((x - r.x) / r.w.max(1.0)).clamp(0.0, 1.0) as f64;
        let n = |v: &View, i: usize| v.js_v(i).map(|q| q.0);
        let (grab, v0, at) = match n(self, layer_param(l, g::START)) {
            Some(st) => {
                let len = n(self, layer_param(l, g::LENGTH))?;
                let end = (st + len).min(1.0);
                let (ls, idle) = self.js_v(layer_x(l, x::LOOP_START))?;
                let le = n(self, layer_x(l, x::LOOP_END))?;
                let mut hs = vec![(Grab::Start, st), (Grab::End, end)];
                if !idle {
                    hs.push((Grab::LoopS, st + (end - st) * ls));
                    hs.push((Grab::LoopE, st + (end - st) * le));
                }
                let near = hs
                    .into_iter()
                    .min_by(|a, b| (a.1 - t).abs().total_cmp(&(b.1 - t).abs()))?;
                (near.0, near.1, [st, end, ls, le])
            }
            None => {
                let Ctl::Js(_, i) = self.osc_main(l)? else {
                    return None;
                };
                (Grab::Main(i), n(self, i)?, [0.0; 4])
            }
        };
        if dbl && !mods.shift && !mods.alt {
            return Some(Act::Reset(Ctl::Js(SRC, self.grab_param(l, grab))));
        }
        self.drag = Some(Drag::Osc(AreaDrag {
            l,
            grab,
            x0: x,
            v0,
            at,
            fine: mods.shift,
            moved: false,
        }));
        None
    }

    fn grab_param(&self, l: usize, grab: Grab) -> usize {
        match grab {
            Grab::Main(i) => i,
            Grab::Start => layer_param(l, g::START),
            Grab::End => layer_param(l, g::LENGTH),
            Grab::LoopS => layer_x(l, x::LOOP_START),
            Grab::LoopE => layer_x(l, x::LOOP_END),
        }
    }

    /// Le reglage que le geste de l'affichage tourne (son bouton le montre).
    pub(crate) fn osc_turns(&self, dg: &AreaDrag, c: &Ctl) -> bool {
        dg.moved && *c == Ctl::Js(SRC, self.grab_param(dg.l, dg.grab))
    }

    pub(crate) fn osc_move(&mut self, mut dg: AreaDrag, x: f32, mods: Mods) -> Option<Act> {
        if !dg.moved && (x - dg.x0).abs() < 2.0 {
            return None;
        }
        let r = self.rect_of(&Ctl::OscArea(dg.l as u8))?;
        dg.moved = true;
        let k = if dg.fine { 0.1 } else { 1.0 };
        let t = (dg.v0 + ((x - dg.x0) / r.w.max(1.0)) as f64 * k).clamp(0.0, 1.0);
        if mods.shift != dg.fine {
            (dg.x0, dg.v0, dg.fine) = (x, t, mods.shift);
        }
        let [st, end, ls, le] = dg.at;
        const MIN: f64 = 0.02;
        let one = |i: usize, v: f64| Act::Value(Ctl::Js(SRC, i), v.clamp(0.0, 1.0));
        let i = self.grab_param(dg.l, dg.grab);
        let rel = |t: f64| ((t - st) / (end - st).max(1e-6)).clamp(0.0, 1.0);
        let act = match dg.grab {
            Grab::Main(_) => one(i, t),
            Grab::Start => {
                // La fin ne bouge pas.
                let s = t.min((end - MIN).max(0.0));
                Act::Values(vec![
                    (Ctl::Js(SRC, i), s),
                    (Ctl::Js(SRC, layer_param(dg.l, g::LENGTH)), end - s),
                ])
            }
            Grab::End => one(i, (t - st).max(MIN)),
            Grab::LoopS => one(i, rel(t).min((le - MIN).max(0.0))),
            Grab::LoopE => one(i, rel(t).max((ls + MIN).min(1.0))),
        };
        self.drag = Some(Drag::Osc(dg));
        self.mark();
        Some(act)
    }

    pub(crate) fn osc_up(&mut self, dg: &AreaDrag) -> Option<Act> {
        self.mark();
        dg.moved
            .then(|| Act::End(Ctl::Js(SRC, self.grab_param(dg.l, dg.grab))))
    }
}

// ---------------------------------------------------------------------------
// Le dessin

/// L'aspect des elements des oscillateurs (`Look::Osc`).
#[derive(Clone, Debug, PartialEq)]
pub enum OLook {
    Power {
        on: bool,
    },
    /// Un mode : son icone (`lit` : l'oscillateur s'entend).
    Mode {
        k: u8,
        sel: bool,
        lit: bool,
    },
    /// Une onde (0 sinus, 1 triangle, 2 scie, 3 carre).
    Wave {
        k: u8,
        on: bool,
    },
    /// « FM -> A ».
    Tag(String),
    Mini {
        label: String,
        on: bool,
        over: bool,
    },
    File {
        name: String,
        empty: bool,
    },
    Lay {
        cards: bool,
        sel: bool,
    },
}

/// Le fond d'un petit interrupteur allume.
fn lit_bg(tk: &Tokens) -> Color {
    tk.c.field.mix(tk.c.accent, 0.3)
}

/// Une ligne brisee dans une boite de `bw` x `bh` unites centree sur `r`.
fn glyph(
    cv: &mut Canvas<'_>,
    r: R,
    k: f32,
    (bw, bh): (f32, f32),
    pts: &[(f32, f32)],
    w: f32,
    c: Color,
) {
    let (x0, y0) = (r.cx() - bw * k / 2.0, r.cy() - bh * k / 2.0);
    let mut path = Path::new();
    for (i, (x, y)) in pts.iter().enumerate() {
        let (x, y) = (x0 + x * k, y0 + y * k);
        if i == 0 {
            path.move_to(x, y);
        } else {
            path.line_to(x, y);
        }
    }
    cv.stroke_path(&path, w, c);
}

fn sine(x0: f32, x1: f32, y: f32, amp: f32, cycles: f32) -> Vec<(f32, f32)> {
    (0..=24)
        .map(|i| {
            let t = i as f32 / 24.0;
            let a = std::f32::consts::TAU * cycles * t;
            (x0 + (x1 - x0) * t, y - amp * a.sin())
        })
        .collect()
}

pub(crate) fn draw(
    cv: &mut Canvas<'_>,
    text: &mut TextCache,
    tk: &Tokens,
    r: R,
    l: &OLook,
    hov: bool,
) {
    let c = &tk.c;
    let s = tk.scale;
    let label = |cv: &mut Canvas<'_>,
                 text: &mut TextCache,
                 f: F,
                 t: &str,
                 col: Color,
                 al: Align,
                 m: f32| {
        put(
            text,
            cv,
            tk.font(f),
            r.x + m,
            r.y,
            r.w - 2.0 * m,
            r.h,
            t,
            col,
            al,
        );
    };
    match l {
        OLook::Power { on } => {
            let rad = r.w.min(r.h) / 2.0;
            let fg = if *on {
                let bg = if hov { c.accent_hover } else { c.accent };
                cv.fill_circle(r.cx(), r.cy(), rad, bg);
                c.on_accent
            } else {
                if hov {
                    cv.fill_circle(r.cx(), r.cy(), rad, c.raised);
                }
                cv.stroke_circle(r.cx(), r.cy(), rad, s, c.tick);
                if hov { c.bright } else { c.dim }
            };
            // Un arc ouvert en haut, un trait dedans.
            let pts: Vec<(f32, f32)> = (0..=24)
                .map(|i| {
                    let a = (-50.0 + 280.0 * i as f32 / 24.0).to_radians();
                    (6.0 + 4.1 * a.cos(), 6.3 + 4.1 * a.sin())
                })
                .collect();
            glyph(cv, r, s, (12.0, 12.0), &pts, 1.5 * s, fg);
            glyph(
                cv,
                r,
                s,
                (12.0, 12.0),
                &[(6.0, 1.2), (6.0, 5.6)],
                1.5 * s,
                fg,
            );
        }
        OLook::Mode { k, sel, lit } => {
            let cn = Corners::seg(*k == 0, *k == 3);
            let bg = match (*sel, *lit) {
                (true, true) => c.accent,
                (true, false) => c.tick,
                _ if hov => tk.hover(c.raised),
                _ => c.raised,
            };
            rrect_c(cv, r.x, r.y, r.w, r.h, tk.r.ctl, cn, bg);
            let bw = if *k == 3 { r.w } else { r.w + 1.0 };
            rline_c(cv, r.x, r.y, bw, r.h, tk.r.ctl, 1.0, cn, c.seam);
            let fg = match (*sel, hov) {
                (true, _) => c.on_accent,
                (_, true) => c.bright,
                _ => c.text,
            };
            let w = 1.4 * s;
            match k {
                0 => glyph(
                    cv,
                    r,
                    s,
                    (13.0, 12.0),
                    &sine(1.0, 12.0, 6.0, 4.2, 1.0),
                    w,
                    fg,
                ),
                1 => {
                    glyph(
                        cv,
                        r,
                        s,
                        (13.0, 12.0),
                        &sine(1.0, 10.0, 4.0, 2.4, 1.0),
                        w,
                        fg,
                    );
                    glyph(
                        cv,
                        r,
                        s,
                        (13.0, 12.0),
                        &sine(3.0, 12.0, 8.2, 2.4, 1.0),
                        w,
                        fg,
                    );
                }
                2 => {
                    for (i, h) in [2.0, 7.0, 4.0, 10.0, 3.0].into_iter().enumerate() {
                        let x = 1.5 + 2.5 * i as f32;
                        let ln = [(x, 6.0 - h / 2.0), (x, 6.0 + h / 2.0)];
                        glyph(cv, r, s, (13.0, 12.0), &ln, w, fg);
                    }
                }
                _ => {
                    let (x0, y0) = (r.cx() - 6.5 * s, r.cy() - 6.0 * s);
                    for (x, y, q) in [
                        (3.3, 3.0, 1.3),
                        (8.0, 2.5, 1.0),
                        (6.5, 6.5, 1.5),
                        (2.0, 8.5, 1.0),
                        (10.3, 9.0, 1.3),
                        (10.8, 5.5, 0.8),
                    ] {
                        cv.fill_circle(x0 + x * s, y0 + y * s, q * s, fg);
                    }
                }
            }
        }
        OLook::Wave { k, on } => {
            let bg = match (*on, hov) {
                (true, _) => lit_bg(tk),
                (_, true) => tk.hover(c.raised),
                _ => c.raised,
            };
            rrect(cv, r.x, r.y, r.w, r.h, tk.r.ctl, bg);
            let edge = if *on { c.accent } else { c.seam };
            rline(cv, r.x, r.y, r.w, r.h, tk.r.ctl, 1.0, edge);
            let fg = match (*on, hov) {
                (true, _) => c.value,
                (_, true) => c.bright,
                _ => c.label,
            };
            let pts: Vec<(f32, f32)> = match k {
                0 => sine(2.0, 18.0, 6.0, 4.0, 1.0),
                1 => vec![(2.0, 6.0), (6.0, 2.0), (14.0, 10.0), (18.0, 6.0)],
                2 => vec![
                    (2.0, 10.0),
                    (10.0, 2.0),
                    (10.0, 10.0),
                    (18.0, 2.0),
                    (18.0, 10.0),
                ],
                _ => vec![
                    (2.0, 10.0),
                    (2.0, 2.0),
                    (10.0, 2.0),
                    (10.0, 10.0),
                    (18.0, 10.0),
                    (18.0, 2.0),
                ],
            };
            glyph(cv, r, s, (20.0, 12.0), &pts, 1.5 * s, fg);
        }
        OLook::Tag(t) => {
            rrect(cv, r.x, r.y, r.w, r.h, tk.r.chip, lit_bg(tk));
            label(cv, text, F::SmallBold, t, c.value, Align::Center, 0.0);
        }
        OLook::Mini { label: t, on, over } => {
            let bg = match (*on, *over, hov) {
                (true, ..) => lit_bg(tk),
                (_, _, true) => tk.hover(c.raised),
                (_, true, _) => c.badge,
                _ => c.raised,
            };
            rrect(cv, r.x, r.y, r.w, r.h, tk.r.chip, bg);
            let fg = match (*on, hov) {
                (true, _) => c.value,
                (_, true) => c.bright,
                _ => c.dim,
            };
            label(cv, text, F::Micro, t, fg, Align::Center, 0.0);
        }
        OLook::File { name, empty } => {
            rrect(
                cv,
                r.x,
                r.y,
                r.w,
                r.h,
                tk.r.chip,
                if hov { c.raised } else { c.badge },
            );
            let fg = match (hov, *empty) {
                (true, _) => c.bright,
                (_, true) => c.dim,
                _ => c.text,
            };
            label(cv, text, F::Small, name, fg, Align::Left, tk.s(5.0));
        }
        OLook::Lay { cards, sel } => {
            let cn = Corners::seg(!*cards, *cards);
            let bg = match (*sel, hov) {
                (true, _) => c.accent,
                (_, true) => tk.hover(c.raised),
                _ => c.raised,
            };
            rrect_c(cv, r.x, r.y, r.w, r.h, tk.r.ctl, cn, bg);
            let bw = if *cards { r.w } else { r.w + 1.0 };
            rline_c(cv, r.x, r.y, bw, r.h, tk.r.ctl, 1.0, cn, c.seam);
            let fg = match (*sel, hov) {
                (true, _) => c.on_accent,
                (_, true) => c.bright,
                _ => c.text,
            };
            let (x0, y0) = ((r.cx() - 6.0 * s).round(), (r.cy() - 5.0 * s).round());
            for i in 0..3 {
                let o = i as f32 * 4.0 * s;
                if *cards {
                    cv.fill_rect((x0 + o).round(), y0, (3.0 * s).round(), 10.0 * s, fg);
                } else {
                    cv.fill_rect(x0, (y0 + o).round(), 12.0 * s, (2.0 * s).round(), fg);
                }
            }
        }
    }
}

/// Ce qu'un nombre montre, et ce qui se passe autour de lui.
pub(crate) struct FaceLook<'a> {
    pub face: Face,
    pub v: f64,
    pub rings: &'a [Ring],
    pub live: Option<f64>,
    pub label: &'a str,
    pub value: &'a str,
    pub hl: Option<Color>,
    pub bipolar: bool,
    pub gesture: bool,
    pub hov: bool,
    /// Une pastille portee qu'il peut prendre : sa couleur.
    pub carry: Option<Color>,
}

/// Un bouton tourne qui a le visage d'un nombre.
pub(crate) fn draw_face(
    cv: &mut Canvas<'_>,
    text: &mut TextCache,
    tk: &Tokens,
    r: R,
    k: &FaceLook<'_>,
) {
    let c = &tk.c;
    let s = tk.scale;
    // Le creux : toute la case, ou une boite de la taille d'un cadran.
    let w = if k.face == Face::Voices {
        let bw = tk.s(32.0);
        R::new((r.cx() - bw / 2.0).round(), r.y + tk.s(5.0), bw, bw)
    } else {
        r
    };
    if k.gesture && k.face == Face::Voices {
        rrect(cv, r.x, r.y, r.w, r.h, tk.r.band, c.select);
    }
    let bg = match (k.gesture, k.hov) {
        (true, _) => c.select,
        (_, true) => c.field.mix(c.raised, 0.6),
        _ => c.field,
    };
    rrect(cv, w.x, w.y, w.w, w.h, tk.r.ctl, bg);
    if let Some(col) = k.carry {
        if k.hov {
            rrect(cv, w.x, w.y, w.w, w.h, tk.r.ctl, col.fade(0.18));
        }
        rline(cv, w.x, w.y, w.w, w.h, tk.r.ctl, 1.5 * s, col);
    } else if let Some(col) = k.hl {
        rline(cv, w.x, w.y, w.w, w.h, tk.r.ctl, 1.5 * s, col.fade(0.9));
    }
    let live_txt = k.gesture || k.hov;
    let num_c = if live_txt { c.value } else { c.bright };
    let bar_h = 2.0 * s;
    let (bx, bw) = (w.x + tk.s(6.0), w.w - tk.s(12.0));
    let at = |v: f64| bx + bw * v.clamp(0.0, 1.0) as f32;
    let seg = |cv: &mut Canvas<'_>, y: f32, a: f64, b: f64, col: Color| {
        let (x0, x1) = (at(a.min(b)), at(a.max(b)));
        rrect(cv, x0 - s, y, x1 - x0 + 2.0 * s, bar_h, bar_h / 2.0, col);
    };
    match k.face {
        Face::Voices => {
            let th = w.h - tk.s(11.0);
            put(
                text,
                cv,
                tk.font(F::Title),
                w.x,
                w.y + tk.s(1.0),
                w.w,
                th,
                k.value,
                num_c,
                Align::Center,
            );
            let n = unison_of(k.v);
            let (cw, step) = (2.0 * s, 3.6 * s);
            let x0 = w.cx() - (6.0 * step + cw) / 2.0;
            for i in 0..7 {
                let col = if i < n { c.accent } else { c.dim_line };
                cv.fill_rect(
                    x0 + step * i as f32,
                    w.bottom() - tk.s(8.0),
                    cw,
                    4.0 * s,
                    col,
                );
            }
            put(
                text,
                cv,
                tk.font(F::Label),
                r.x - tk.s(8.0),
                r.y + tk.s(44.0),
                r.w + tk.s(16.0),
                tk.s(14.0),
                k.label,
                c.label,
                Align::Center,
            );
        }
        Face::Note => {
            put(
                text,
                cv,
                tk.font(F::SmallSemi),
                w.x,
                w.y,
                w.w,
                w.h,
                k.value,
                num_c,
                Align::Center,
            );
        }
        _ => {
            // La course ne se dessine que la ou elle tient ; un lien la
            // montre toujours.
            let tall = w.h >= tk.s(23.0);
            let track = tall || !k.rings.is_empty();
            let th = match (track, tall) {
                (true, true) => w.h - tk.s(3.0),
                (true, false) => w.h - tk.s(4.0),
                _ => w.h,
            };
            let (num, unit) = k.value.rsplit_once(' ').unwrap_or((k.value, ""));
            let f = if tall { F::Title } else { F::Label };
            let (nf, uf) = (tk.font(f), tk.font(F::Small));
            let nw = text.measure_t(nf.font, num, nf.track);
            let uw = text.measure_t(uf.font, unit, uf.track);
            let gp = tk.s(3.0);
            let x0 = (w.cx() - (nw + gp + uw) / 2.0).round();
            put(text, cv, nf, x0, w.y, nw + 2.0, th, num, num_c, Align::Left);
            put(
                text,
                cv,
                uf,
                x0 + nw + gp,
                w.y + if tall { s } else { 0.0 },
                uw + 2.0,
                th,
                unit,
                c.dim,
                Align::Left,
            );
            if track {
                // Basse, elle n'a qu'un trait : la course du lien.
                let y = w.bottom() - tk.s(if tall { 4.0 } else { 3.0 });
                let up = if tall { 3.0 * s } else { 0.0 };
                seg(cv, y, 0.0, 1.0, c.raised);
                seg(cv, y, if k.bipolar { 0.5 } else { 0.0 }, k.v, c.accent);
                for (i, g) in k.rings.iter().take(2).enumerate() {
                    let col = if g.dim { c.disabled.fade(0.6) } else { g.color };
                    seg(cv, y - (i as f32 + 1.0) * up, g.lo, g.hi, col);
                }
                if let Some(lv) = k.live.filter(|_| !k.rings.is_empty()) {
                    let dot = if tall { 2.2 } else { 1.8 };
                    cv.fill_circle(at(lv), y + bar_h / 2.0, dot * s, c.bright);
                }
            }
        }
    }
}

/// L'affichage : les traits d'une boucle et son fondu (0..1, y vers le bas).
pub(crate) fn loop_lines(d: &mut Disp, s: f32, e: f32, ls: f32, le: f32, xf: f32) {
    let (a, b) = (s + (e - s) * ls, s + (e - s) * le);
    let low = 48.0 / 66.0;
    let w = (0.02 + 0.2 * xf).min((b - a).max(0.0));
    d.fades = vec![
        [(a, 0.0), (a, low)],
        [(b, 0.0), (b, low)],
        [(b - w, 0.03), (b, low)],
        [(b - w, low), (b, 0.03)],
    ];
}

/// Les couches qui s'entendent, la Source reglee ainsi (sans ses liens).
pub(crate) fn heard(j: &Js) -> Vec<usize> {
    let lv = Live {
        j,
        moved: &|_| false,
    };
    (0..LAYERS).filter(|&l| lv.heard(l)).collect()
}

/// Un reglage de la Source que ROLL peut entendre.
pub(crate) fn rolls(j: &Js, t: &cp_fxc::model::Track, guid: Option<&str>, i: usize) -> bool {
    let is_moved = |i: usize| moved(t, guid, i);
    let lv = Live {
        j,
        moved: &is_moved,
    };
    // Les boutons d'un filtre eteint se tirent : il peut se rallumer.
    i == p::LEVEL || rollsafe::FILTER_KNOBS.contains(&i) || lv.acts(i)
}

/// Un reglage de la Source que ROLL tire mais qu'aucun lien ne ferait
/// entendre (le filtre est sur OFF).
pub(crate) fn mute(j: &Js, t: &cp_fxc::model::Track, guid: Option<&str>, i: usize) -> bool {
    let is_moved = |i: usize| moved(t, guid, i);
    let lv = Live {
        j,
        moved: &is_moved,
    };
    rollsafe::FILTER_KNOBS.contains(&i) && lv.no_filter()
}
