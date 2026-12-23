//! LE PUITS DE LA BANDE AMP (la maquette validee
//! `project/SourceAmpShape.dc.html`, son balisage et son `renderVals`) :
//! l'ampli de CP Source en forme (`cp_fxc::srcamp`), dessine et editable sur
//! place, dans la langue du grand editeur (`ShapeEditor.dc.html`).
//!
//! ```text
//! ┌ AMP ────┬ le puits ───────────────────────── 100 ms ├─┤ ┬ Delay A  Hold ┐
//! │ ADSR ▾  │ ·SUSTAIN·                          0 dB --- │ D     S  R     │
//! │ ⤢ ⟲     │   /\__        ·                 ┊           │ Level Click Vel│
//! │         │  /    ``---○~~~~~~~~~~~~~~~○      ┊\__       │ Free ▾  AUTO   │
//! │ ?       │ A    D     S                R               │                │
//! └─────────┴───────────────────────────────────────────────┴────────────────┘
//! ```
//!
//! - LA FORME MONTREE est celle qui joue (`srcamp::shape`) : generee des
//!   boutons, ou l'ampli dessine, ses boutons en raccourcis. La tenue n'a pas
//!   de duree : elle prend une largeur fixe de la vue (16 %), entre le point
//!   SUSTAIN et la fin de la note (un point a part, OFF). La vue suit la
//!   longueur de l'enveloppe par crans (et ne bouge pas pendant un geste).
//! - LES POINTS CLES sont des boutons : DELAY (la fin du retard), A (le
//!   sommet), HOLD (la fin du maintien), D/S (le point SUSTAIN : sa place la
//!   chute, sa hauteur le palier), OFF (le palier), R (la fin) ; les tirer
//!   tourne leurs boutons (`Act::Value`, le chemin d'un bouton tourne).
//! - DESSINER rend l'ampli DESSINE : un clic dans A, D ou R pose un point (et
//!   le tire), un losange courbe son segment, un double-clic enleve un point
//!   ajoute ou redresse une courbe (puis rend celle de la loi). Alt enleve
//!   (un point ajoute, une courbure ; tire, la gomme), Ctrl + tirer copie un
//!   point ajoute, Maj est fin sur une courbure : les gestes du grand
//!   editeur ([`crate::big`]). Chaque geste
//!   par `cp_shape::edit` ; le brouillon vit dans la vue, le module le recoit
//!   une fois par image au plus ([`View::shape_flush`]) et au relachement (le
//!   pas d'annulation), par `Act::ShapeDraw(AMP_SLOT, ..)`.
//! - Les temps se calent sur la grille du puits, a un dixieme de son pas
//!   (Maj : libre) ; calee au tempo, sur ses pas.
//! - LE DESSIN est mis en cache (comme celui du grand editeur) : il ne se
//!   refait que quand la forme, la taille, un survol ou un bouton changent ;
//!   deux images le partagent (`Arc`).

use std::cell::{Cell, RefCell};
use std::sync::Arc;
use std::time::Instant;

use cp_fxc::srcamp::{self, Knobs, Stage, Tempo};
use cp_gfx::path::{Path, Seg as PSeg, pt};
use cp_gfx::text::{Align, TextCache};
use cp_gfx::{Canvas, rgb};
use cp_shape::edit::SAME_X;
use cp_shape::model::K_LINEAR;
use cp_shape::{Seg, Shape, amp};
use cp_source::{AMP_SYNC_NAMES, env_steps, p};
use cp_ui::paint::rrect;
use cp_ui::{Mods, Pointer, Tokens};

use crate::big::{Aim, off_line, pulled};
use crate::build::F;
use crate::draw::put;
use crate::panels::{SRC, secs};
use crate::{Act, Ctl, Data, Drag, Js, R, View};

/// LE PSEUDO-SLOT de l'ampli : le grand editeur ouvert sur lui, et ce qu'il
/// ecrit (`Act::ShapeDraw(AMP_SLOT, ..)` : l'ampli dessine de CP Source).
pub const AMP_SLOT: i32 = -300;

/// Les crans de la largeur de la vue (secondes, la maquette).
const NICE: [f64; 22] = [
    0.25, 0.3, 0.4, 0.5, 0.6, 0.75, 1.0, 1.25, 1.5, 2.0, 2.5, 3.0, 4.0, 5.0, 6.0, 8.0, 10.0, 12.0,
    16.0, 20.0, 24.0, 32.0,
];
/// Les pas de la grille (secondes).
const TICKS: [f64; 13] = [
    0.005, 0.01, 0.02, 0.025, 0.05, 0.1, 0.2, 0.25, 0.5, 1.0, 2.0, 2.5, 5.0,
];
/// La part de la vue que la tenue prend.
const PLATEAU: f64 = 0.16;
/// L'enveloppe tient dans 82 % de la vue (la tenue en plus).
const FILL: f64 = 0.82;
/// L'aimant du temps : un dixieme du pas de la grille (des temps ronds :
/// 50 ms quand la grille marque 500 ms, 8 px au moins).
pub const SNAP_DIV: f64 = 10.0;
/// Un point ajoute reste sous le sommet (au-dessus, il deviendrait le
/// sommet : les sections changeraient).
const UNDER_PEAK: f64 = 1e-3;

/// Les gestes, en une infobulle (la maquette).
pub const HELP: &str = "Drag a point: move it (the DELAY, A, HOLD, D/S and R points turn their knobs)\nClick in A, D or R: one more point · Ctrl+drag it: copy · diamond: bend\nAlt+click: delete a point, straighten a curve · Alt+drag: erase · Ctrl+click a diamond: straight ↔ curved\nShift: no snapping, fine on a bend or a knob · double-click a knob: its default";

/// Une part de l'enveloppe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Dly,
    Atk,
    Hold,
    Dec,
    Sus,
    Rel,
}

impl Phase {
    const ALL: [Phase; 6] = [
        Phase::Dly,
        Phase::Atk,
        Phase::Hold,
        Phase::Dec,
        Phase::Sus,
        Phase::Rel,
    ];

    fn label(self) -> &'static str {
        match self {
            Phase::Dly => "DELAY",
            Phase::Atk => "A",
            Phase::Hold => "HOLD",
            Phase::Dec => "D",
            Phase::Sus => "S",
            Phase::Rel => "R",
        }
    }

    /// Le reglage qui la regle.
    fn param(self) -> usize {
        match self {
            Phase::Dly => p::AMP_DELAY,
            Phase::Atk => p::ATTACK,
            Phase::Hold => p::AMP_HOLD,
            Phase::Dec => p::DECAY,
            Phase::Sus => p::SUSTAIN,
            Phase::Rel => p::RELEASE,
        }
    }
}

/// Le role d'un point du puits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// Le depart d'un retard (fixe).
    Start,
    /// La fin du retard (le debut de l'attaque) : Delay.
    Dly,
    /// Le sommet : A.
    Peak,
    /// La fin du maintien : Hold.
    Hold,
    /// Le point SUSTAIN : D (sa place), S (sa hauteur).
    Sus,
    /// La fin de la note : S.
    Off,
    /// Le dernier point : R.
    End,
    /// Un point ajoute, dans sa part.
    Int(Phase),
}

impl Role {
    /// Les reglages qu'il tourne (la maquette, `ROLE`).
    pub fn params(self) -> &'static [usize] {
        match self {
            Role::Dly => &[p::AMP_DELAY],
            Role::Peak => &[p::ATTACK],
            Role::Hold => &[p::AMP_HOLD],
            Role::Sus => &[p::DECAY, p::SUSTAIN],
            Role::Off => &[p::SUSTAIN],
            Role::End => &[p::RELEASE],
            Role::Start | Role::Int(_) => &[],
        }
    }

    /// La part qu'il regle (son survol la teinte).
    fn phase(self) -> Option<Phase> {
        match self {
            Role::Dly => Some(Phase::Dly),
            Role::Peak => Some(Phase::Atk),
            Role::Hold => Some(Phase::Hold),
            Role::Sus => Some(Phase::Dec),
            Role::Off => Some(Phase::Sus),
            Role::End => Some(Phase::Rel),
            Role::Int(ph) => Some(ph),
            Role::Start => None,
        }
    }
}

/// Ce que la souris touche dans le puits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    /// Un point (son role, son rang dans la forme ; OFF : celui du point
    /// SUSTAIN).
    Pt(Role, usize),
    /// Le losange du segment qui part du point `i`.
    Crv(usize),
}

/// Un geste dans le puits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Grab {
    /// Un point cle (il tourne ses boutons) ; vrai s'il a bouge.
    Key(Role, bool),
    /// Un point ajoute (son rang).
    Point(usize),
    /// Le losange du segment `i`.
    Curve(usize),
    /// Ctrl + tirer un point ajoute : ou la souris l'a pris, sa copie (son
    /// rang) des qu'elle s'en eloigne.
    Copy((f32, f32), Option<usize>),
    /// Alt : la gomme (sa derniere place a l'ecran).
    Erase(f32, f32),
}

/// Ce que le bouton survole ou tourne (ou le point vise) eclaire.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Focus {
    None,
    Phase(Phase),
    /// Level : toute la forme.
    Level,
    /// Vel : la note douce.
    Vel,
}

/// L'etat du puits dans la vue.
#[derive(Debug, Default)]
pub struct AmpView {
    pub(crate) hot: Option<Hit>,
    /// La forme pendant un geste qui dessine (ses points vivent ici), et
    /// celle du debut (le relachement n'ecrit que si elle a change).
    pub(crate) draft: Option<Shape>,
    pub(crate) start: Option<Shape>,
    pub(crate) sent: Option<Instant>,
    pub(crate) unsent: bool,
    /// Un losange tire : la hauteur qu'il vise.
    aim: Aim,
    /// La largeur de la vue tenue pendant un geste (jamais de recadrage).
    pub(crate) hold_v: Option<f64>,
    /// Le dessin et ce dont il depend : refait seulement quand cela change.
    cache: RefCell<Option<(Key, Arc<AmpLook>)>>,
    stamp: Cell<u64>,
}

/// Ce que la bande lit de la piste : les boutons (ceux qu'une source ou le
/// pad mene : leur base), Level, Click, Vel, le tempo, l'ampli dessine.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Input {
    pub knobs: Knobs,
    pub lev: f64,
    pub click: f64,
    pub vel: f64,
    pub tempo: Tempo,
    pub drawn: bool,
    pub preset: srcamp::Preset,
}

/// La valeur d'un reglage de CP Source telle que la bande la montre : sa
/// base s'il est mene (une source, le pad : la valeur lue est modulee). Sans
/// allocation : la cle du modele s'ecrit sur la pile.
fn base(d: &Data, j: &Js, i: usize) -> f64 {
    if d.led > 0 {
        if let Some(g) = d.guids.source.as_deref() {
            let mut buf = [0u8; 128];
            if let Some(ps) = key_in(&mut buf, g, i)
                .and_then(|k| d.t.params.get(k))
                .filter(|ps| ps.led())
            {
                return ps.base;
            }
        }
    }
    j.n(i)
}

/// La cle `GUID#i` du modele (`cp_fxc::model::pkey`) ecrite dans `buf`.
fn key_in<'a>(buf: &'a mut [u8; 128], g: &str, i: usize) -> Option<&'a str> {
    use std::io::Write;
    let mut c = std::io::Cursor::new(&mut buf[..]);
    write!(c, "{g}#{i}").ok()?;
    let n = c.position() as usize;
    std::str::from_utf8(&buf[..n]).ok()
}

/// Ce que la bande lit (voir [`Input`]).
pub(crate) fn input(d: &Data, j: &Js) -> Input {
    let preset = *srcamp::preset(d.amp.preset).unwrap_or(&srcamp::PRESETS[0]);
    Input {
        knobs: Knobs::of(|i| base(d, j, i)),
        lev: base(d, j, p::LEVEL),
        click: base(d, j, p::CLICK),
        vel: base(d, j, p::VEL_AMP),
        tempo: d.amp.tempo,
        drawn: d.amp.drawn.is_some(),
        preset,
    }
}

/// LA FORME QUI JOUE (generee, ou dessinee et ses boutons en raccourcis).
pub(crate) fn effective(d: &Data, j: &Js) -> Shape {
    let k = Knobs::of(|i| base(d, j, i));
    srcamp::shape(&k, d.amp.drawn, d.amp.tempo)
}

/// La geometrie du puits : ou la forme vit, l'echelle du temps.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Geo {
    /// Le puits.
    pub r: R,
    /// La forme dedans (la maquette : 14 / 26 / 14 / 26 a 674 x 274).
    pub plot: R,
    /// La bande des phases (son y), si le puits est assez haut.
    pub strip: Option<f32>,
    /// La largeur de la vue (s), les pixels par seconde.
    pub v: f64,
    pub sc: f64,
    /// La duree de la forme (s), celle de la tenue (s).
    pub total: f64,
    pub plat: f64,
    /// Le niveau (Level) : la hauteur de toute la forme.
    pub lev: f64,
    /// Le rang du point SUSTAIN.
    pub sus: usize,
}

impl Geo {
    fn new(r: R, scale: f32, e: &Shape, lev: f64, hold_v: Option<f64>) -> Geo {
        let s = |v: f32| v * scale;
        let compact = r.h < s(130.0);
        let (top, bottom) = if compact {
            (s(20.0), s(8.0))
        } else {
            (s(26.0), s(26.0))
        };
        let plot = R::new(
            r.x + s(14.0),
            r.y + top,
            (r.w - s(28.0)).max(1.0),
            (r.h - top - bottom).max(1.0),
        );
        let total = (e.ms / 1000.0).max(1e-4);
        let mut v = NICE
            .iter()
            .copied()
            .find(|n| total <= FILL * n)
            .unwrap_or(total / FILL);
        if let Some(h) = hold_v {
            v = v.max(h);
        }
        Geo {
            r,
            plot,
            strip: (!compact).then(|| plot.bottom() + s(5.0)),
            v,
            sc: plot.w as f64 / v,
            total,
            plat: PLATEAU * v,
            lev: lev.clamp(0.0, 1.0),
            sus: e.sus.min(e.len().saturating_sub(1)),
        }
    }

    /// Le temps du point `i` dans la vue (la tenue apres le point SUSTAIN).
    pub fn t_of(&self, e: &Shape, i: usize) -> f64 {
        let x = e.points().get(i).map_or(1.0, |q| q.x);
        x * self.total + if i > self.sus { self.plat } else { 0.0 }
    }

    pub fn x(&self, t: f64) -> f32 {
        self.plot.x + (t * self.sc) as f32
    }

    pub fn y(&self, y: f64) -> f32 {
        self.plot.bottom() - ((y * self.lev).clamp(0.0, 1.0) as f32) * self.plot.h
    }

    /// Le temps sous la souris.
    pub fn t_at(&self, x: f32) -> f64 {
        (x - self.plot.x) as f64 / self.sc.max(1e-9)
    }

    /// La hauteur de forme sous la souris (sans borne ; Level divise).
    pub fn y_at(&self, y: f32) -> f64 {
        ((self.plot.bottom() - y) / self.plot.h.max(1.0)) as f64 / self.lev.max(1e-3)
    }

    /// Le x de la forme pour un temps de la vue (apres la fin de la note :
    /// la tenue retiree).
    pub fn ex(&self, t: f64, after_off: bool) -> f64 {
        let t = if after_off { t - self.plat } else { t };
        (t / self.total).clamp(0.0, 1.0)
    }

    /// La hauteur de la forme au temps `t` de la vue.
    fn value(&self, e: &Shape, t: f64) -> f64 {
        let ts = self.t_of(e, self.sus);
        if t <= ts {
            e.value_at((t / self.total).clamp(0.0, 1.0))
        } else if t <= ts + self.plat {
            e.points()[self.sus].y
        } else {
            e.value_at(((t - self.plat) / self.total).clamp(0.0, 1.0))
        }
    }
}

/// Un point du puits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeyPt {
    pub x: f32,
    pub y: f32,
    pub t: f64,
    pub role: Role,
    /// Son rang dans la forme (OFF : celui du point SUSTAIN).
    pub i: usize,
}

/// Les temps des parts dans la vue (debut, fin), dans l'ordre de [`Phase::ALL`].
fn spans(g: &Geo, e: &Shape) -> [(f64, f64); 6] {
    let sec = amp::sections(e);
    let t = |i: usize| g.t_of(e, i);
    let ts = t(sec.sus());
    [
        (0.0, t(sec.delay.1)),
        (t(sec.attack.0), t(sec.attack.1)),
        (t(sec.hold.0), t(sec.hold.1)),
        (t(sec.decay.0), ts),
        (ts, ts + g.plat),
        (ts + g.plat, t(e.len() - 1)),
    ]
}

/// Les points de la forme et leur role (les sections de `cp_shape::amp`).
fn key_points(g: &Geo, e: &Shape) -> Vec<KeyPt> {
    let sec = amp::sections(e);
    let pts = e.points();
    let n = pts.len();
    let s = sec.sus();
    let mut out = Vec::with_capacity(n + 1);
    for (i, q) in pts.iter().enumerate() {
        let role = if i == s {
            Role::Sus
        } else if sec.delay.1 > sec.delay.0 && i == 0 {
            Role::Start
        } else if i == sec.attack.0 {
            Role::Dly
        } else if i == sec.attack.1 {
            Role::Peak
        } else if sec.hold.1 > sec.hold.0 && i == sec.hold.1 {
            Role::Hold
        } else if i == n - 1 {
            Role::End
        } else if i < sec.attack.1 {
            Role::Int(Phase::Atk)
        } else if i < s {
            Role::Int(Phase::Dec)
        } else {
            Role::Int(Phase::Rel)
        };
        let t = g.t_of(e, i);
        out.push(KeyPt {
            x: g.x(t),
            y: g.y(q.y),
            t,
            role,
            i,
        });
        // La fin de la note : un point a part, a la hauteur du palier.
        if i == s {
            let t = t + g.plat;
            out.push(KeyPt {
                x: g.x(t),
                y: g.y(q.y),
                t,
                role: Role::Off,
                i,
            });
        }
    }
    out
}

/// La part d'un segment (celui qui part du point `i`) : l'attaque, la chute
/// ou le relachement ; le retard et le maintien n'ont pas de losange.
fn seg_phase(e: &Shape, i: usize) -> Option<Phase> {
    let sec = amp::sections(e);
    if i >= sec.attack.0 && i < sec.attack.1 {
        Some(Phase::Atk)
    } else if i >= sec.decay.0 && i < sec.decay.1 {
        Some(Phase::Dec)
    } else if i >= sec.release.0 && i < sec.release.1 {
        Some(Phase::Rel)
    } else {
        None
    }
}

/// Le losange du segment `i` (son milieu ; une marche : son palier), s'il a
/// la place (22 px) et une pente (2 %).
fn diamond(g: &Geo, e: &Shape, i: usize, scale: f32) -> Option<(f32, f32, bool)> {
    seg_phase(e, i)?;
    let pts = e.points();
    let (a, b) = (pts.get(i)?, pts.get(i + 1)?);
    let t0 = g.t_of(e, i) + if i == g.sus { g.plat } else { 0.0 };
    let (x0, x1) = (g.x(t0), g.x(g.t_of(e, i + 1)));
    if x1 - x0 < 22.0 * scale || (b.y - a.y).abs() < 0.02 {
        return None;
    }
    let step = a.seg == Seg::Step;
    let y = if step {
        a.y
    } else {
        a.y + (b.y - a.y) * a.seg.f(0.5)
    };
    Some(((x0 + x1) / 2.0, g.y(y), step))
}

/// Le trace de la forme dans la vue (la tenue comprise), en points : une
/// courbe en pas de `step` px (4 a 60), une marche palier puis
/// contremarche. `yf` : la hauteur a l'ecran ; `only` : seulement les
/// segments de cette part (des morceaux separes : `cut` marque leur debut).
fn trace(
    g: &Geo,
    e: &Shape,
    yf: &dyn Fn(f64) -> f32,
    step: f32,
    only: Option<Phase>,
    out: &mut Path,
) {
    let pts = e.points();
    let sp = spans(g, e);
    let in_phase = |t0: f64, t1: f64| match only {
        None => true,
        Some(ph) => {
            let (a, b) = sp[Phase::ALL.iter().position(|q| *q == ph).unwrap_or(0)];
            t0 >= a - 1e-12 && t1 <= b + 1e-12 && b - a > 1e-12
        }
    };
    let mut pen = false;
    let seg = |out: &mut Path, x0: f32, y0: f32, x1: f32, y1: f32, pen: &mut bool| {
        if !*pen {
            out.move_to(x0, y0);
            *pen = true;
        }
        out.line_to(x1, y1);
    };
    for i in 0..pts.len().saturating_sub(1) {
        let (a, b) = (pts[i], pts[i + 1]);
        let mut t0 = g.t_of(e, i);
        // La tenue : un plat du point SUSTAIN a la fin de la note.
        if i == g.sus {
            let t1 = t0 + g.plat;
            if in_phase(t0, t1) {
                let (x0, x1) = (g.x(t0), g.x(t1));
                seg(out, x0, yf(a.y), x1, yf(a.y), &mut pen);
            } else {
                pen = false;
            }
            t0 = t1;
        }
        let t1 = g.t_of(e, i + 1);
        if !in_phase(t0, t1) {
            pen = false;
            continue;
        }
        let (x0, x1) = (g.x(t0), g.x(t1));
        match a.seg {
            Seg::Step => {
                seg(out, x0, yf(a.y), x1, yf(a.y), &mut pen);
                out.line_to(x1, yf(b.y));
            }
            Seg::Curve(k) if k.abs() < K_LINEAR || x1 - x0 < 1.5 => {
                seg(out, x0, yf(a.y), x1, yf(b.y), &mut pen);
            }
            sg => {
                let n = (((x1 - x0) / step).round() as usize).clamp(4, 60);
                let mut px = x0;
                let mut py = yf(a.y);
                for j in 1..=n {
                    let u = j as f64 / n as f64;
                    let x = x0 + (x1 - x0) * u as f32;
                    let y = yf(a.y + (b.y - a.y) * sg.f(u));
                    seg(out, px, py, x, y, &mut pen);
                    px = x;
                    py = y;
                }
            }
        }
    }
}

/// Le temps lisible (la maquette : `secT`).
fn sec_t(s: f64) -> String {
    if s >= 1.0 {
        format!("{s:.2} s")
    } else {
        format!("{} ms", (s * 1000.0).round() as i64)
    }
}

fn pct(v: f64) -> String {
    format!("{} %", (v * 100.0).round() as i64)
}

/// La valeur d'un bouton de temps (les formats de la bande : calee, ses
/// pas).
fn stage_text(k: &Knobs, s: Stage, tempo: Tempo) -> String {
    if s == Stage::Sus {
        return pct(k.get(s));
    }
    if k.sync > 0 {
        let lo = if matches!(s, Stage::Dly | Stage::Hld) {
            0
        } else {
            1
        };
        return format!(
            "{} × {}",
            env_steps(k.get(s), lo),
            AMP_SYNC_NAMES[k.sync.min(7)]
        );
    }
    secs(srcamp::secs(s, k.get(s), k.sync, tempo))
}

/// Ce dont le dessin depend.
#[derive(Clone, Debug, PartialEq)]
struct Key {
    shape: Shape,
    input: Input,
    r: R,
    scale: f32,
    c: cp_ui::tokens::Colors,
    hot: Option<Hit>,
    grab: Option<Grab>,
    focus: Focus,
    hold_v: Option<f64>,
}

/// LE DESSIN DU PUITS, pret a peindre : refait seulement quand sa [`Key`]
/// change ; sa comparaison ne lit que sa generation.
#[derive(Debug, Default)]
pub struct AmpLook {
    stamp: u64,
    pub geo: Geo,
    /// La forme montree (celle qui joue, ou le brouillon d'un geste).
    pub shape: Shape,
    pub knobs: Option<Knobs>,
    pub tempo: Tempo,
    pub preset: Option<srcamp::Preset>,
    /// Les points et leur role.
    pub pts: Vec<KeyPt>,
    /// Le pas de la grille (s).
    pub tick: f64,
    // Ce qui se peint.
    tint: Option<(f32, f32)>,
    plat: (f32, f32),
    grid_x: Vec<f32>,
    grid_y: Vec<f32>,
    off_x: f32,
    sus_x: f32,
    ghost: Path,
    ghost_a: f32,
    fill: Path,
    curve: Path,
    hi: Path,
    spike: Path,
    s_guide: Option<f32>,
    strip: Option<(f32, f32, f32, Vec<f32>)>,
    labels: Vec<(f32, f32, &'static str, bool)>,
    scale: Option<(f32, String)>,
    /// Les points a peindre : (x, y, 0 repos, 1 survole, 2 tire, 3 fixe).
    dots: Vec<(f32, f32, u8)>,
    /// Les losanges : (x, y, segment, une marche, allume).
    pub dias: Vec<(f32, f32, usize, bool, bool)>,
    bubble: Option<(f32, f32, String)>,
}

impl PartialEq for AmpLook {
    fn eq(&self, o: &AmpLook) -> bool {
        self.stamp == o.stamp
    }
}

impl AmpLook {
    /// Ce que la souris touche (la maquette : un point a 10 px, un losange
    /// a 8).
    pub fn hit(&self, x: f32, y: f32, scale: f32) -> Option<Hit> {
        let mut best = None;
        let mut bd = (10.0 * scale).powi(2);
        for k in &self.pts {
            if k.role == Role::Start {
                continue;
            }
            let d = (k.x - x).powi(2) + (k.y - y).powi(2);
            if d <= bd {
                bd = d;
                best = Some(Hit::Pt(k.role, k.i));
            }
        }
        if best.is_some() {
            return best;
        }
        self.dias
            .iter()
            .find(|(hx, hy, ..)| (hx - x).powi(2) + (hy - y).powi(2) <= (8.0 * scale).powi(2))
            .map(|d| Hit::Crv(d.2))
    }

    /// Le point d'un role.
    pub fn point(&self, role: Role) -> Option<&KeyPt> {
        self.pts.iter().find(|k| k.role == role)
    }

    /// La part (A, D ou R) ou un clic pose un point, et son temps.
    fn phase_at(&self, t: f64) -> Option<Phase> {
        let sp = spans(&self.geo, &self.shape);
        [
            (Phase::Atk, sp[1]),
            (Phase::Dec, sp[3]),
            (Phase::Rel, sp[5]),
        ]
        .into_iter()
        .find(|(_, (a, b))| t > *a && t < *b)
        .map(|(ph, _)| ph)
    }

    /// Le temps cale sur la grille, a un dixieme de son pas pres
    /// ([`SNAP_DIV`] ; le relachement : depuis la fin de la note) ; libre
    /// avec Maj, ou cale au tempo (ses pas le calent).
    pub fn snap(&self, t: f64, after_off: bool, free: bool) -> f64 {
        if free || self.knobs.is_some_and(|k| k.sync > 0) || self.tick <= 0.0 {
            return t;
        }
        let o = if after_off {
            spans(&self.geo, &self.shape)[5].0
        } else {
            0.0
        };
        let q = self.tick / SNAP_DIV;
        o + ((t - o) / q).round() * q
    }
}

/// Le focus de la vue : le bouton de l'ampli survole ou tourne, sinon le
/// point (ou le losange) vise.
fn focus_of(v: &View, hot: Option<Hit>, e: &Shape) -> Focus {
    let knob = match &v.drag {
        Some(Drag::Knob { ctl, .. }) => Some(ctl),
        _ => Some(&v.hover),
    };
    if let Some(Ctl::Js(SRC, i)) = knob {
        match *i {
            p::LEVEL => return Focus::Level,
            p::VEL_AMP => return Focus::Vel,
            i => {
                if let Some(ph) = Phase::ALL.into_iter().find(|ph| ph.param() == i) {
                    return Focus::Phase(ph);
                }
            }
        }
    }
    match hot {
        Some(Hit::Pt(role, _)) => role.phase().map_or(Focus::None, Focus::Phase),
        Some(Hit::Crv(i)) => seg_phase(e, i).map_or(Focus::None, Focus::Phase),
        None => Focus::None,
    }
}

/// Les reglages que le point vise tourne (leurs boutons s'allument).
pub(crate) fn lit_params(v: &View) -> &'static [usize] {
    match v.amp.hot {
        Some(Hit::Pt(Role::Int(ph), _)) => match ph {
            Phase::Atk => &[p::ATTACK],
            Phase::Dec => &[p::DECAY],
            _ => &[p::RELEASE],
        },
        Some(Hit::Pt(role, _)) => role.params(),
        Some(Hit::Crv(i)) => {
            let Some(l) = v.amp_look() else { return &[] };
            match seg_phase(&l.shape, i) {
                Some(Phase::Atk) => &[p::ATTACK],
                Some(Phase::Dec) => &[p::DECAY],
                Some(_) => &[p::RELEASE],
                None => &[],
            }
        }
        None => &[],
    }
}

/// Le dessin, pret a peindre.
fn build_look(stamp: u64, k: &Key, tk: &Tokens) -> AmpLook {
    let e = &k.shape;
    let inp = &k.input;
    let g = Geo::new(k.r, k.scale, e, inp.lev, k.hold_v);
    let s = |v: f32| v * k.scale;
    let pr = g.plot;
    let px = |t: f64| g.x(t);
    let mut a = AmpLook {
        stamp,
        geo: g,
        shape: e.clone(),
        knobs: Some(inp.knobs),
        tempo: inp.tempo,
        preset: Some(inp.preset),
        ..AmpLook::default()
    };
    let sp = spans(&g, e);
    let (ts, to) = sp[4];
    let te = sp[5].1;
    // La grille : un trait par pas, avant la tenue, puis depuis la fin de la
    // note.
    let tick = TICKS
        .iter()
        .copied()
        .find(|t| *t >= g.v / 8.0)
        .unwrap_or(5.0);
    a.tick = tick;
    for n in 1..200 {
        let t = n as f64 * tick;
        if t >= ts - 1e-9 {
            break;
        }
        a.grid_x.push(px(t).round());
    }
    for n in 1..200 {
        let x = px(to + n as f64 * tick);
        if x > pr.right() + 0.5 {
            break;
        }
        a.grid_x.push(x.round());
    }
    for y in [0.25f32, 0.5, 0.75, 1.0] {
        a.grid_y.push((pr.bottom() - y * pr.h).round());
    }
    a.grid_y.push(pr.bottom().round());
    a.off_x = px(to).round();
    a.sus_x = px(ts).round();
    a.plat = (px(ts), px(to));
    a.pts = key_points(&g, e);
    // Ce que le bouton survole (ou le point vise) regle.
    if let Focus::Phase(ph) = k.focus {
        let (t0, t1) = sp[Phase::ALL.iter().position(|q| *q == ph).unwrap_or(0)];
        let (x0, x1) = (px(t0), px(t1));
        if x1 - x0 > 0.5 {
            a.tint = Some((x0, x1));
        }
    }
    let yf = |y: f64| g.y(y);
    match k.focus {
        Focus::Level => trace(&g, e, &yf, s(4.0), None, &mut a.hi),
        Focus::Phase(ph) => trace(&g, e, &yf, s(3.0), Some(ph), &mut a.hi),
        _ => {}
    }
    // La forme, son aire, la note douce (Vel), la pointe (Click).
    trace(&g, e, &yf, s(4.0), None, &mut a.curve);
    a.fill = a.curve.clone();
    a.fill
        .line_to(px(te), pr.bottom())
        .line_to(px(0.0), pr.bottom())
        .close();
    if inp.vel > 0.01 {
        let soft = 1.0 - inp.vel * 0.6;
        let ys = |y: f64| pr.bottom() - ((y * g.lev * soft).clamp(0.0, 1.0) as f32) * pr.h;
        let mut line = Path::new();
        trace(&g, e, &ys, s(6.0), None, &mut line);
        crate::big::dashes(&path_points(&line), s(3.0), s(4.0), &mut a.ghost);
        a.ghost_a = if k.focus == Focus::Vel { 0.85 } else { 0.35 };
    }
    if inp.click > 0.005 {
        let t0 = sp[1].0;
        let x = px(t0);
        let v1 = g.value(e, t0 + s(1.5) as f64 / g.sc);
        let v2 = g.value(e, t0 + s(6.0) as f64 / g.sc);
        a.spike
            .move_to(x, g.y(0.0))
            .line_to(x + s(1.5), g.y((v1 + inp.click).clamp(0.0, 1.0)))
            .line_to(x + s(6.0), g.y(v2));
    }
    a.s_guide = (k.focus == Focus::Phase(Phase::Sus)).then(|| g.y(e.points()[g.sus].y));
    // La bande des phases, sous la forme.
    if let Some(sy) = g.strip {
        let mut ticks = Vec::with_capacity(8);
        for (q, ph) in Phase::ALL.iter().enumerate() {
            let (t0, t1) = sp[q];
            let (x0, x1) = (px(t0), px(t1));
            let w = x1 - x0;
            if w < 0.5 {
                continue;
            }
            ticks.push(x0.round());
            let tw = tk.text_w(F::Micro, ph.label()) + s(4.0);
            if w >= tw {
                let lit = k.focus == Focus::Phase(*ph);
                a.labels.push((x0, w, ph.label(), lit));
            }
        }
        ticks.push(px(te).round());
        a.strip = Some((px(0.0), px(te), sy, ticks));
    }
    // L'echelle : un pas de la grille, en haut a droite.
    let len = (tick * g.sc) as f32;
    if len < pr.w * 0.5 && k.r.w > s(200.0) {
        a.scale = Some((pr.right() - len, sec_t(tick)));
    }
    // Les points et les losanges.
    let grab_pt = |kp: &KeyPt| match k.grab {
        Some(Grab::Key(role, _)) => kp.role == role,
        Some(Grab::Point(i) | Grab::Copy(_, Some(i))) => {
            matches!(kp.role, Role::Int(_)) && kp.i == i
        }
        _ => false,
    };
    for kp in &a.pts {
        let st = if kp.role == Role::Start {
            3
        } else if grab_pt(kp) {
            2
        } else if k.grab.is_none() && k.hot == Some(Hit::Pt(kp.role, kp.i)) {
            1
        } else {
            0
        };
        a.dots.push((kp.x, kp.y, st));
    }
    for i in 0..e.len().saturating_sub(1) {
        if let Some((x, y, step)) = diamond(&g, e, i, k.scale) {
            let lit = k.hot == Some(Hit::Crv(i)) || k.grab == Some(Grab::Curve(i));
            a.dias.push((x, y, i, step, lit));
        }
    }
    // La bulle : la valeur du point tire, sinon survole.
    let bp = a
        .pts
        .iter()
        .find(|kp| grab_pt(kp))
        .or_else(|| match (k.grab, k.hot) {
            (None, Some(Hit::Pt(role, i))) => a.pts.iter().find(|q| q.role == role && q.i == i),
            _ => None,
        })
        .filter(|kp| kp.role != Role::Start)
        .copied();
    if let Some(kp) = bp {
        let kn = &inp.knobs;
        let st = |s: Stage| stage_text(kn, s, inp.tempo);
        let t = match kp.role {
            Role::Dly => format!("Delay {}", st(Stage::Dly)),
            Role::Peak => format!("A {}", st(Stage::Atk)),
            Role::Hold => format!("Hold {}", st(Stage::Hld)),
            Role::Sus => format!("D {} · S {}", st(Stage::Dec), st(Stage::Sus)),
            Role::Off => format!("S {}", st(Stage::Sus)),
            Role::End => format!("R {}", st(Stage::Rel)),
            Role::Int(ph) => {
                let y = e.points()[kp.i].y;
                if ph == Phase::Rel {
                    format!("off +{} · {}", sec_t(kp.t - to), pct(y))
                } else {
                    format!("{} · {}", sec_t(kp.t), pct(y))
                }
            }
            Role::Start => String::new(),
        };
        let r = k.r;
        let x =
            kp.x.clamp(r.x + s(56.0), (r.right() - s(56.0)).max(r.x + s(56.0)));
        let bottom = if kp.y < r.y + s(50.0) {
            kp.y + s(32.0)
        } else {
            kp.y - s(10.0)
        };
        a.bubble = Some((x, bottom, t));
    }
    a
}

/// Les points d'un chemin fait de traits (pour les tirets).
fn path_points(p: &Path) -> Vec<(f32, f32)> {
    p.segs
        .iter()
        .filter_map(|s| match s {
            PSeg::Move(q) | PSeg::Line(q) => Some((q.x, q.y)),
            _ => None,
        })
        .collect()
}

/// Le petit dessin de l'ampli (la ligne d'une bande fermee, le noeud de
/// PATCH) : la forme qui joue, sa tenue, dans la boite de 300 x 60 (y vers
/// le bas).
pub(crate) fn small_line(e: &Shape) -> Vec<(f32, f32)> {
    let r = R::new(2.0, 4.0, 296.0, 54.0);
    let mut g = Geo::new(R::new(0.0, 0.0, 300.0, 60.0), 1.0, e, 1.0, None);
    g.plot = r;
    let total = g.total;
    g.v = total / (1.0 - PLATEAU);
    g.plat = PLATEAU * g.v;
    g.sc = r.w as f64 / g.v;
    let mut path = Path::new();
    trace(&g, e, &|y: f64| g.y(y), 3.0, None, &mut path);
    path_points(&path)
        .into_iter()
        .map(|(x, y)| (x / 300.0, y / 60.0))
        .collect()
}

impl View {
    /// Le dessin du puits pour cette image : celui d'avant s'il n'a pas
    /// change, sinon refait (et garde).
    pub(crate) fn amp_prepare(&self, d: &Data, j: &Js, tk: &Tokens, r: R) -> Arc<AmpLook> {
        let inp = input(d, j);
        let shape = match &self.amp.draft {
            Some(s) => s.clone(),
            None => srcamp::shape(&inp.knobs, d.amp.drawn, inp.tempo),
        };
        let grab = match self.drag {
            // La gomme ne se dessine pas : elle ne refait rien en passant.
            Some(Drag::Amp(Grab::Erase(..))) => None,
            Some(Drag::Amp(g)) => Some(g),
            _ => None,
        };
        let focus = focus_of(self, self.amp.hot, &shape);
        let key = Key {
            shape,
            input: inp,
            r,
            scale: tk.scale,
            c: tk.c,
            hot: self.amp.hot,
            grab,
            focus,
            hold_v: self.amp.hold_v,
        };
        let mut cache = self.amp.cache.borrow_mut();
        if let Some((k, l)) = cache.as_ref() {
            if *k == key {
                return l.clone();
            }
        }
        let stamp = self.amp.stamp.get() + 1;
        self.amp.stamp.set(stamp);
        let l = Arc::new(build_look(stamp, &key, tk));
        *cache = Some((key, l.clone()));
        l
    }

    /// Une autre piste : rien du puits d'avant ne reste vise, tire ni en
    /// brouillon.
    pub fn amp_forget(&mut self) {
        self.amp.hot = None;
        self.amp.hold_v = None;
        self.amp.draft = None;
        self.amp.start = None;
        self.amp.unsent = false;
        if matches!(self.drag, Some(Drag::Amp(_))) {
            self.drag = None;
        }
        self.mark();
    }

    /// Le dessin du puits de la derniere image.
    pub(crate) fn amp_look(&self) -> Option<Arc<AmpLook>> {
        self.amp.cache.borrow().as_ref().map(|(_, l)| l.clone())
    }

    /// Un geste commence : la vue ne bouge plus (sa largeur tenue).
    fn amp_hold(&mut self) {
        if let Some(l) = self.amp_look() {
            self.amp.hold_v = Some(l.geo.v);
        }
    }

    /// Un bouton de l'ampli qu'on tourne : la vue ne bouge plus pendant le
    /// geste (la maquette : `holdV`).
    pub(crate) fn amp_knob_down(&mut self, c: &Ctl) {
        if let Ctl::Js(SRC, i) = c {
            if Stage::of_param(*i).is_some() {
                self.amp_hold();
            }
        }
    }

    /// Le brouillon d'un geste qui dessine a change : l'image suivante
    /// l'ecrit ([`View::shape_flush`]), rien ne part a ce mouvement.
    fn amp_write(&mut self) -> Option<Act> {
        self.amp.unsent = true;
        self.mark();
        None
    }

    /// L'ecriture d'un geste qui dessine, une fois par image au plus : le
    /// dernier brouillon, s'il a change depuis la derniere.
    pub(crate) fn amp_flush(&mut self, now: Instant) -> Option<Act> {
        match self.drag {
            // Un point cle n'ecrit pas la forme : il n'a rien a envoyer.
            Some(Drag::Amp(_)) if self.amp.unsent => {
                let s = self.amp.draft.clone()?;
                self.amp.sent = Some(now);
                self.amp.unsent = false;
                Some(Act::ShapeDraw(AMP_SLOT, Box::new(s), false))
            }
            _ => None,
        }
    }

    /// Un geste d'un coup (double-clic) : ecrit tout de suite, son pas
    /// d'annulation.
    fn amp_commit(&mut self, s: Shape, from: &Shape) -> Option<Act> {
        self.mark();
        (s != *from).then(|| Act::ShapeDraw(AMP_SLOT, Box::new(s), true))
    }

    /// Un bouton presse dans le puits.
    pub(crate) fn amp_down(&mut self, x: f32, y: f32, dbl: bool, mods: Mods) -> Option<Act> {
        let l = self.amp_look()?;
        let sc = self.scale.max(0.1);
        let h = l.hit(x, y, sc);
        let e = &l.shape;
        // Avant le double-clic : deux Alt + clic rapides en font un.
        if mods.alt {
            return self.amp_alt(e, h, x, y);
        }
        match h {
            // Une copie : elle nait quand la souris quitte le point.
            Some(Hit::Pt(Role::Int(_), _)) if mods.ctrl => {
                self.amp_hold();
                self.amp.hot = h;
                self.amp_begin(e.clone(), e.clone(), Grab::Copy((x, y), None));
                return None;
            }
            // Un losange : une courbe redevient droite, une droite prend la
            // courbe de la loi (la chute, le relachement : celle de l'ampli
            // a sa part ; l'attaque : celle du preset).
            Some(Hit::Crv(i)) if dbl || mods.ctrl => {
                let mut s = e.clone();
                let cur = e.points()[i].seg;
                let straight = matches!(cur, Seg::Curve(k) if k.abs() < K_LINEAR);
                let seg = if !straight {
                    Seg::LINE
                } else {
                    Seg::Curve(natural_curve(e, i, l.preset.unwrap_or(srcamp::PRESETS[0])))
                };
                s.set_seg(i, seg);
                return self.amp_commit(s, e);
            }
            // Un point ajoute part ; un point cle reste.
            Some(Hit::Pt(Role::Int(_), i)) if dbl => {
                let mut s = e.clone();
                if !s.delete_point(i) {
                    return None;
                }
                self.amp.hot = None;
                return self.amp_commit(s, e);
            }
            _ if dbl => return None,
            _ => {}
        }
        match h {
            Some(Hit::Pt(Role::Start, _)) => None,
            Some(Hit::Pt(Role::Int(_), i)) => {
                self.amp_hold();
                self.amp.hot = h;
                self.amp_begin(e.clone(), e.clone(), Grab::Point(i));
                None
            }
            Some(Hit::Pt(role, _)) => {
                self.amp_hold();
                self.amp.hot = h;
                self.drag = Some(Drag::Amp(Grab::Key(role, false)));
                self.mark();
                None
            }
            Some(Hit::Crv(i)) => {
                self.amp_hold();
                self.amp.hot = h;
                let my = l.geo.y_at(y);
                let on = l.dias.iter().find(|d| d.2 == i);
                let on = on.map_or(my, |d| l.geo.y_at(d.1));
                self.amp.aim = Aim::new(my, on, mods.shift);
                self.amp_begin(e.clone(), e.clone(), Grab::Curve(i));
                None
            }
            None => {
                // Un clic dans A, D ou R : un point de plus (l'ampli devient
                // dessine), aussitot tire.
                let g = l.geo;
                let m = 10.0 * sc;
                if y < g.plot.y - m || y > g.plot.bottom() + m {
                    return None;
                }
                let (s, i, ph) = amp_add(&l, e, x, y, mods.shift)?;
                self.amp_hold();
                self.amp.hot = Some(Hit::Pt(Role::Int(ph), i));
                self.amp_begin(e.clone(), s, Grab::Point(i));
                self.amp_write()
            }
        }
    }

    /// ALT ENLEVE, comme dans le grand editeur : un point ajoute part (un
    /// point cle reste, et rien ne se tire), un losange redevient droit ;
    /// tenu, la gomme.
    fn amp_alt(&mut self, e: &Shape, h: Option<Hit>, x: f32, y: f32) -> Option<Act> {
        let mut s = e.clone();
        match h {
            Some(Hit::Crv(i)) => {
                s.set_seg(i, Seg::LINE);
                return self.amp_commit(s, e);
            }
            Some(Hit::Pt(Role::Int(_), i)) => {
                if !s.delete_point(i) {
                    return None;
                }
            }
            Some(Hit::Pt(..)) => return None,
            None => {}
        }
        self.amp_hold();
        self.amp.hot = None;
        let gone = s != *e;
        self.amp_begin(e.clone(), s, Grab::Erase(x, y));
        if gone { self.amp_write() } else { None }
    }

    /// La gomme passe de `a` a `b` (a l'ecran) : les points ajoutes sous
    /// elle partent, jamais un point cle.
    fn amp_erase(&mut self, geo: &Geo, a: (f32, f32), b: (f32, f32)) -> Option<Act> {
        let near = (10.0 * self.scale.max(0.1)).powi(2);
        self.drag = Some(Drag::Amp(Grab::Erase(b.0, b.1)));
        let draft = self.amp.draft.as_mut()?;
        let n = draft.len();
        while let Some(k) = key_points(geo, draft)
            .into_iter()
            .find(|k| matches!(k.role, Role::Int(_)) && off_line((k.x, k.y), a, b) <= near)
        {
            if !draft.delete_point(k.i) {
                break;
            }
        }
        if draft.len() == n {
            return None;
        }
        self.amp_write()
    }

    fn amp_begin(&mut self, start: Shape, draft: Shape, g: Grab) {
        self.amp.start = Some(start);
        self.amp.draft = Some(draft);
        self.amp.sent = None;
        self.amp.unsent = false;
        self.drag = Some(Drag::Amp(g));
        self.mark();
    }

    /// La souris bouge pendant un geste du puits.
    pub(crate) fn amp_drag(&mut self, g: Grab, x: f32, y: f32, mods: Mods) -> Option<Act> {
        let l = self.amp_look()?;
        let geo = l.geo;
        let free = mods.shift;
        match g {
            Grab::Key(role, _) => {
                self.drag = Some(Drag::Amp(Grab::Key(role, true)));
                self.mark();
                self.amp_key(&l, role, x, y, free)
            }
            Grab::Point(i) => {
                let draft = self.amp.draft.as_mut()?;
                let ph = match key_points(&geo, draft)
                    .iter()
                    .find(|k| k.i == i && matches!(k.role, Role::Int(_)))
                {
                    Some(KeyPt {
                        role: Role::Int(ph),
                        ..
                    }) => *ph,
                    _ => return None,
                };
                let rel = ph == Phase::Rel;
                let t = l.snap(geo.t_at(x), rel, free);
                let ex = geo.ex(t, rel);
                let ys = clamp_y(draft, ph, geo.y_at(y));
                let before = draft.points().get(i).copied();
                draft.move_point(i, ex, ys);
                if draft.points().get(i).copied() == before {
                    return None;
                }
                self.amp_write()
            }
            Grab::Curve(i) => {
                let draft = self.amp.draft.as_mut()?;
                let before = draft.points().get(i).map(|q| q.seg);
                let end = |k: usize| draft.points().get(k).map_or(0.0, |q| q.y);
                let ty = self.amp.aim.at(geo.y_at(y), free, end(i), end(i + 1));
                draft.bend(i, ty);
                if draft.points().get(i).map(|q| q.seg) == before {
                    return None;
                }
                self.amp_write()
            }
            // La copie suit la souris dans A, D et R ; ailleurs, ou sur un
            // point deja la (le sien d'abord), elle attend ou elle est.
            Grab::Copy(from, at) => {
                if at.is_none() && !pulled(from, (x, y), self.scale) {
                    return None;
                }
                let start = self.amp.start.clone()?;
                let (s, i, ph) = amp_add(&l, &start, x, y, free)?;
                if self.amp.draft.as_ref() == Some(&s) {
                    return None;
                }
                self.amp.draft = Some(s);
                self.amp.hot = Some(Hit::Pt(Role::Int(ph), i));
                self.drag = Some(Drag::Amp(Grab::Copy(from, Some(i))));
                self.amp_write()
            }
            Grab::Erase(x0, y0) => self.amp_erase(&geo, (x0, y0), (x, y)),
        }
    }

    /// Un point cle tire : ses boutons tournent (la loi inverse, ou le pas
    /// le plus proche) ; un seul geste peut en tourner deux (D et S).
    fn amp_key(&mut self, l: &AmpLook, role: Role, x: f32, y: f32, free: bool) -> Option<Act> {
        let g = l.geo;
        let k = l.knobs?;
        let tempo = l.tempo;
        let sp = spans(&g, &l.shape);
        let kk = amp::k() / 4.0;
        let after_off = role == Role::End;
        let t = l.snap(g.t_at(x), after_off, free);
        let sus = (g.y_at(y)).clamp(0.0, 1.0);
        let want: [(Stage, f64); 2] = match role {
            Role::Dly => [(Stage::Dly, t.clamp(0.0, 2.0)), (Stage::Dly, f64::NAN)],
            Role::Peak => [(Stage::Atk, t - sp[1].0), (Stage::Atk, f64::NAN)],
            Role::Hold => [(Stage::Hld, t - sp[2].0), (Stage::Hld, f64::NAN)],
            Role::Sus => [(Stage::Dec, (t - sp[3].0) / kk), (Stage::Sus, sus)],
            Role::Off => [(Stage::Sus, sus), (Stage::Sus, f64::NAN)],
            Role::End => [(Stage::Rel, (t - sp[5].0) / kk), (Stage::Rel, f64::NAN)],
            Role::Start | Role::Int(_) => return None,
        };
        let mut out = Vec::with_capacity(2);
        for (s, w) in want {
            if w.is_nan() {
                continue;
            }
            let v = srcamp::knob(s, w.max(0.0), k.sync, tempo);
            if (v - k.get(s)).abs() > 1e-9 {
                out.push(Act::Value(Ctl::Js(SRC, s.param()), v));
            }
        }
        let first = (!out.is_empty()).then(|| out.remove(0));
        self.pending.extend(out);
        first
    }

    /// La fin d'un geste du puits : un point cle rend la fin du geste de ses
    /// boutons ; un dessin, l'ecriture qui fait le pas d'annulation.
    pub(crate) fn amp_end(&mut self, g: Grab) -> Option<Act> {
        self.amp.hold_v = None;
        self.mark();
        match g {
            Grab::Key(role, moved) => {
                if !moved {
                    return None;
                }
                let mut ends = role.params().iter().map(|&i| Act::End(Ctl::Js(SRC, i)));
                let first = ends.next();
                self.pending.extend(ends);
                first
            }
            Grab::Point(_) | Grab::Curve(_) | Grab::Copy(..) | Grab::Erase(..) => {
                let s = self.amp.draft.take()?;
                let start = self.amp.start.take();
                let sent = self.amp.sent.take().is_some();
                self.amp.unsent = false;
                if start.as_ref() == Some(&s) {
                    // Revenu a son depart : ce qui est parti se defait.
                    return sent.then(|| Act::ShapeDraw(AMP_SLOT, Box::new(s), false));
                }
                Some(Act::ShapeDraw(AMP_SLOT, Box::new(s), true))
            }
        }
    }

    /// Le survol du puits (sans geste) : le point ou le losange vise.
    pub(crate) fn amp_hover(&mut self, x: f32, y: f32) {
        let hot = if self.hover == Ctl::AmpWell {
            self.amp_look()
                .and_then(|l| l.hit(x, y, self.scale.max(0.1)))
        } else {
            None
        };
        if hot != self.amp.hot {
            self.amp.hot = hot;
            self.mark();
        }
    }

    /// La souris du puits (le module la pose a chaque survol) : ce que
    /// ferait un geste ici, les touches comprises.
    pub fn amp_pointer(&self, m: Mods) -> Pointer {
        let g = match self.drag {
            Some(Drag::Amp(g)) => Some(g),
            _ => None,
        };
        match (g, self.amp.hot) {
            (Some(Grab::Erase(..)), _) => return Pointer::NoteErase,
            (Some(Grab::Copy(..)), _) => return Pointer::NoteCopy,
            (None, _) if m.alt => return Pointer::NoteErase,
            (None, Some(Hit::Pt(Role::Int(_), _))) if m.ctrl => return Pointer::NoteCopy,
            _ => {}
        }
        let role = match (g, self.amp.hot) {
            (Some(Grab::Curve(_)), _) | (None, Some(Hit::Crv(_))) => return Pointer::ResizeNS,
            (Some(Grab::Key(r, _)), _) | (None, Some(Hit::Pt(r, _))) => Some(r),
            (Some(Grab::Point(_)), _) => Some(Role::Int(Phase::Dec)),
            _ => None,
        };
        match role {
            Some(Role::Off) => Pointer::ResizeNS,
            Some(Role::Dly | Role::Peak | Role::Hold | Role::End) => Pointer::ResizeWE,
            Some(Role::Start) => Pointer::Arrow,
            Some(_) => Pointer::HandScroll,
            None => Pointer::NoteDraw,
        }
    }
}

/// Un point de plus dans A, D ou R, la ou est la souris (cale, sauf Maj) :
/// la forme, son rang, sa part. Rien ailleurs, ni sur un point deja la.
fn amp_add(l: &AmpLook, e: &Shape, x: f32, y: f32, free: bool) -> Option<(Shape, usize, Phase)> {
    let g = l.geo;
    let t = g.t_at(x);
    let ph = l.phase_at(t)?;
    let rel = ph == Phase::Rel;
    let ex = g.ex(l.snap(t, rel, free), rel);
    if e.points().iter().any(|q| (q.x - ex).abs() < 2.0 * SAME_X) {
        return None;
    }
    let ys = clamp_y(e, ph, g.y_at(y));
    let mut s = e.clone();
    let i = s.add_point(ex, ys)?;
    // Le point tombe dans sa part (sinon : rien).
    (seg_phase(&s, i.saturating_sub(1)) == Some(ph)).then_some((s, i, ph))
}

/// La hauteur permise a un point ajoute : sous le sommet dans l'attaque et
/// la chute (au-dessus, il deviendrait le sommet), libre dans le
/// relachement.
fn clamp_y(e: &Shape, ph: Phase, y: f64) -> f64 {
    let peak = e.points()[amp::sections(e).peak()].y;
    match ph {
        Phase::Atk | Phase::Dec => y.clamp(0.0, (peak - UNDER_PEAK).max(0.0)),
        _ => y.clamp(0.0, 1.0),
    }
}

/// La courbe de la loi pour le segment `i` : la chute et le relachement,
/// `-ln(1e5)` a la part du segment dans sa section ; l'attaque, celle du
/// preset.
fn natural_curve(e: &Shape, i: usize, pr: srcamp::Preset) -> f64 {
    let sec = amp::sections(e);
    let pts = e.points();
    let share = |(a, b): (usize, usize)| {
        let span = pts[b].x - pts[a].x;
        if span > 1e-12 {
            (pts[i + 1].x - pts[i].x) / span
        } else {
            1.0
        }
    };
    match seg_phase(e, i) {
        Some(Phase::Atk) => pr.attack_curve(),
        Some(Phase::Dec) => -amp::k() * share(sec.decay),
        _ => -amp::k() * share(sec.release),
    }
}

/// LE PUITS a l'ecran (voir [`AmpLook`]).
pub(crate) fn draw_well(cv: &mut Canvas<'_>, text: &mut TextCache, tk: &Tokens, r: R, a: &AmpLook) {
    rrect(cv, r.x, r.y, r.w, r.h, tk.r.ctl, tk.c.field);
    if cv.push_clip(r.x, r.y, r.w, r.h) {
        draw_in(cv, text, tk, r, a);
    }
    cv.pop_clip();
}

fn draw_in(cv: &mut Canvas<'_>, text: &mut TextCache, tk: &Tokens, r: R, a: &AmpLook) {
    let c = &tk.c;
    let g = a.geo;
    let p = g.plot;
    let s = |v: f32| tk.s(v);
    let acc = c.accent;
    // La part reglee, la tenue (la maquette : l'accent a 7 %, du blanc a
    // 2,5 %).
    if let Some((x0, x1)) = a.tint {
        cv.fill_rect(x0, p.y, x1 - x0, p.h, acc.fade(0.07));
    }
    let (px0, px1) = a.plat;
    cv.fill_rect(px0, p.y, (px1 - px0).max(0.0), p.h, c.bright.fade(0.025));
    // La grille (#333).
    for x in &a.grid_x {
        cv.fill_rect(*x, p.y, 1.0, p.h, c.bg);
    }
    for y in &a.grid_y {
        cv.fill_rect(p.x, *y, p.w, 1.0, c.bg);
    }
    // 0 dB (le haut : Level a fond), la fin de la note, le point SUSTAIN.
    cv.dash_h(
        p.x,
        p.right(),
        p.y.round(),
        s(4.0),
        s(3.0),
        c.dim_line.mix(c.tick, 0.3),
    );
    cv.dash_v(
        a.off_x,
        p.y,
        p.bottom(),
        s(3.0),
        s(3.0),
        c.dim_line.mix(c.tick, 0.5),
    );
    let tag_y = if g.strip.is_some() { s(5.0) } else { s(2.0) };
    let tag_h = s(15.0);
    cv.dash_v(
        a.sus_x,
        r.y + tag_y + tag_h,
        p.bottom(),
        s(5.0),
        s(4.0),
        acc,
    );
    // La note douce (Vel), l'aire, le palier vise, la forme, la part
    // reglee, la pointe (Click).
    cv.stroke_path(&a.ghost, tk.stroke(1.2), acc.fade(a.ghost_a));
    cv.fill_path(&a.fill, acc.fade(0.10));
    if let Some(y) = a.s_guide {
        cv.dash_h(p.x, p.right(), y.round(), s(5.0), s(4.0), c.value);
    }
    cv.stroke_path(&a.curve, tk.stroke(2.0), acc);
    cv.stroke_path(&a.hi, tk.stroke(3.0), c.value);
    cv.stroke_path(&a.spike, tk.stroke(1.6), c.value);
    // La bande des phases.
    if let Some((x0, x1, y, ticks)) = &a.strip {
        cv.fill_rect(*x0, y.round(), (x1 - x0).max(0.0), 1.0, c.select);
        for x in ticks {
            cv.fill_rect(*x, (y - s(3.0)).round(), 1.0, s(6.0), c.select);
        }
    }
    // L'echelle (un pas de la grille).
    if let Some((sx, _)) = &a.scale {
        let (y0, x1) = (r.y + s(9.0), p.right());
        cv.fill_rect(sx.round(), y0, 1.0, s(6.0), c.dim);
        cv.fill_rect(sx.round(), y0 + s(3.0), x1 - sx, 1.0, c.dim);
        cv.fill_rect(x1.round(), y0, 1.0, s(6.0), c.dim);
    }
    // Les losanges (une marche : un carre).
    let lw = tk.stroke(1.2);
    for (x, y, _, step, lit) in &a.dias {
        let (fill, line) = if *lit {
            (acc, c.value)
        } else {
            (c.panel, c.label)
        };
        if *step {
            let h = tk.stroke(3.5);
            cv.fill_rect(
                x - h - lw / 2.0,
                y - h - lw / 2.0,
                2.0 * h + lw,
                2.0 * h + lw,
                line,
            );
            cv.fill_rect(
                x - h + lw / 2.0,
                y - h + lw / 2.0,
                2.0 * h - lw,
                2.0 * h - lw,
                fill,
            );
        } else {
            let (ro, ri) = (tk.stroke(5.0) + lw / 2.0, tk.stroke(5.0) - lw / 2.0);
            let dia = |q: f32| [pt(*x, y - q), pt(x + q, *y), pt(*x, y + q), pt(x - q, *y)];
            cv.fill_convex(&dia(ro), line);
            cv.fill_convex(&dia(ri), fill);
        }
    }
    // Les points (fixe : petit et gris ; survole : plein ; tire : clair, son
    // halo).
    let pw = tk.stroke(1.6);
    let pr = tk.s(4.0);
    for (x, y, st) in &a.dots {
        match st {
            3 => {
                let r3 = tk.s(3.0);
                let w = tk.stroke(1.4);
                cv.fill_circle(*x, *y, r3 + w / 2.0, c.tick);
                cv.fill_circle(*x, *y, r3 - w / 2.0, c.field);
            }
            2 => {
                cv.fill_circle(*x, *y, tk.s(9.0), c.bright.fade(0.16));
                cv.fill_circle(*x, *y, pr + lw / 2.0, rgb(255, 255, 255));
                cv.fill_circle(*x, *y, pr - lw / 2.0, c.bright);
            }
            1 => cv.fill_circle(*x, *y, pr + pw / 2.0, acc),
            _ => {
                cv.fill_circle(*x, *y, pr + pw / 2.0, acc);
                cv.fill_circle(*x, *y, pr - pw / 2.0, c.field);
            }
        }
    }
    // Les textes : l'echelle, 0 dB, les phases, SUSTAIN, la bulle.
    let small = tk.font(F::Small);
    let micro = tk.font(F::Micro);
    let lh = s(12.0);
    if let Some((sx, t)) = &a.scale {
        let w = text.measure_t(small.font, t, small.track) + 2.0;
        put(
            text,
            cv,
            small,
            sx - s(6.0) - w,
            r.y + s(6.0),
            w,
            lh,
            t,
            c.dim,
            Align::Right,
        );
    }
    let zw = text.measure_t(small.font, "0 dB", small.track) + 2.0;
    put(
        text,
        cv,
        small,
        p.right() - s(2.0) - zw,
        p.y + s(2.0),
        zw,
        lh,
        "0 dB",
        c.dim,
        Align::Right,
    );
    if let Some(sy) = g.strip {
        for (x, w, t, lit) in &a.labels {
            put(
                text,
                cv,
                micro,
                *x,
                sy + s(4.0),
                *w,
                lh,
                t,
                if *lit { c.value } else { c.dim },
                Align::Center,
            );
        }
    }
    let t = "SUSTAIN";
    let w = (text.measure_t(micro.font, t, micro.track) + 2.0 * s(6.0)).ceil();
    let x = (a.sus_x - w / 2.0).round();
    let y = r.y + tag_y;
    rrect(cv, x, y, w, tag_h, tk.r.chip, acc);
    put(
        text,
        cv,
        micro,
        x,
        y,
        w,
        tag_h,
        t,
        c.on_accent,
        Align::Center,
    );
    if let Some((x, bottom, t)) = &a.bubble {
        let f = tk.font(F::Label);
        let w = text.measure_t(f.font, t, f.track) + 2.0 * s(6.0);
        let h = tk.h.bubble;
        let bx = (x - w / 2.0).round();
        let by = (bottom - h).round();
        rrect(cv, bx, by, w, h, tk.r.chip, c.badge);
        put(text, cv, f, bx, by, w, h, t, c.value, Align::Center);
    }
}

/// L'aspect de la puce du preset (la maquette : un point d'accent quand la
/// forme est dessinee, le nom, la fleche au bout).
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_preset(
    cv: &mut Canvas<'_>,
    text: &mut TextCache,
    icons: &mut cp_ui::IconCache,
    tk: &Tokens,
    r: R,
    hov: bool,
    label: &str,
    drawn: bool,
) {
    let c = &tk.c;
    let bg = if hov { tk.hover(c.raised) } else { c.raised };
    rrect(cv, r.x, r.y, r.w, r.h, tk.r.ctl, bg);
    cp_ui::paint::rline(cv, r.x, r.y, r.w, r.h, tk.r.ctl, 1.0, c.seam);
    let pad = tk.s(6.0);
    let mut x = r.x + pad;
    if drawn {
        let d = tk.s(5.0);
        cv.fill_circle(x + d / 2.0, r.cy(), d / 2.0, c.accent);
        x += d + tk.s(4.0);
    }
    let isz = tk.icon.xs;
    let f = tk.font(F::Label);
    let room = (r.right() - pad - isz as f32 - tk.s(4.0) - x).max(0.0);
    put(
        text,
        cv,
        f,
        x,
        r.y,
        room,
        r.h,
        label,
        c.text_hi,
        Align::Left,
    );
    icons.draw(
        cv,
        cp_ui::Icon::ChevronDown,
        r.right() - pad - isz as f32,
        r.cy() - isz as f32 / 2.0,
        isz,
        c.dim,
        false,
    );
}
