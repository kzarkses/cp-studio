//! LES MOTIFS DE BASE d'une voie du sequenceur (demande de Cedric du
//! 2026-12-24 : « avoir des arpeges, des choses ainsi, pour facilement
//! produire un son »).
//!
//! - Au bout de chaque voie, l'escalier ouvre sa carte : des tuiles, chacune
//!   le dessin de ce qu'elle pose, dans la gamme courante.
//! - Un clic pose le motif, LA CARTE RESTE OUVERTE : on en essaie un autre
//!   pendant que la boucle tourne. Survoler ne change rien. Celui que la voie
//!   joue est allume.
//! - Dehors, Echap ou l'escalier la ferment.
//!
//! Le modele est `cp_fxc::seqpat` ; la vue ecrit la voie entiere
//! (`Act::SeqMotif`).

use cp_fxc::seqpat::{self, Motif, PITCH, STEPS, Scale};
use cp_gfx::text::{Align, TextCache};
use cp_gfx::{Canvas, Color};
use cp_ui::paint::{rline, rrect};
use cp_ui::{Button, Tokens, vk};

use crate::build::{B, F, Look, src_color_tk};
use crate::draw::put;
use crate::panels::{LANES, Tonal, lane_base};
use crate::{Act, Ctl, Data, R, View};

/// Un controle de la carte (`Ctl::SeqPats`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum P {
    /// L'escalier d'une voie.
    Open(u8),
    /// La carte (elle garde la souris).
    Card,
    Tile(u8),
}

impl P {
    pub(crate) fn floats(self) -> bool {
        !matches!(self, P::Open(_))
    }
}

/// L'etat de la carte.
#[derive(Default)]
pub struct Pats {
    /// La voie dont elle montre les motifs.
    pub lane: Option<u8>,
    list: Vec<Motif>,
    /// Pour quelle voie, dans quelle gamme.
    of: Option<(u8, Scale)>,
    /// Le motif que la voie joue.
    on: Option<usize>,
    /// Le dernier pose (deux motifs peuvent dire la meme chose).
    last: Option<usize>,
}

impl Pats {
    /// Le motif que la voie de la carte joue (son rang).
    pub fn playing(&self) -> Option<usize> {
        self.on
    }
}

/// Ce qu'une tuile pose.
#[derive(Clone, Debug, PartialEq)]
pub struct TileLook {
    pub name: &'static str,
    pub on: bool,
    /// Les pas, 0 (en bas) a 1 ; `len` sur la largeur de `span`.
    pub vals: [f32; STEPS],
    pub len: u8,
    pub span: u8,
    /// Des notes (un trait court a sa hauteur), sinon des barres.
    pub notes: bool,
    pub color: Color,
}

impl View {
    /// Ouvre la carte d'une voie (son menu y mene aussi).
    pub fn open_motifs(&mut self, lane: u8) {
        self.pats.lane = Some(lane);
        self.pats.last = None;
        self.mark();
    }

    pub(crate) fn pats_close(&mut self) -> bool {
        let was = self.pats.lane.take().is_some();
        if was {
            self.mark();
        }
        was
    }

    /// Avant l'image : les motifs dans la gamme, celui que la voie joue.
    pub(crate) fn pats_prepare(&mut self, d: &Data) {
        let Some(l) = self.pats.lane else { return };
        let Some(j) = d.seq else {
            self.pats_close();
            return;
        };
        let t = Tonal::of(j);
        let of = Some((
            l,
            Scale {
                degs: t.degs,
                arp: t.arp,
            },
        ));
        let p = &mut self.pats;
        if p.of != of {
            p.list = of
                .as_ref()
                .map_or(Vec::new(), |(l, s)| seqpat::motifs(*l as usize, s));
            p.of = of;
            p.last = None;
        }
        let base = lane_base(l as usize);
        let vals: Vec<f64> = (0..STEPS).map(|k| j.r(base + k)).collect();
        let len = j.r(base + 16).round().clamp(1.0, 16.0) as u8;
        let plays = |i: usize| p.list.get(i).is_some_and(|m| m.is(&vals, len));
        let first = (0..p.list.len()).find(|i| plays(*i));
        p.on = p.last.filter(|i| plays(*i)).or(first);
    }

    /// Apres l'image : sa voie n'est plus la, elle non plus.
    pub(crate) fn pats_after(&mut self) {
        let Some(l) = self.pats.lane else { return };
        let c = Ctl::SeqPats(P::Open(l));
        if !self.items.iter().any(|i| i.ctl == c) {
            self.pats_close();
        }
    }

    /// Un appui, la carte ouverte : la sienne le garde ; un escalier le
    /// laisse passer ; ailleurs il la ferme et s'arrete la.
    pub(crate) fn pats_veil(&mut self, c: &Ctl, b: Button) -> Option<Option<Act>> {
        let lane = self.pats.lane?;
        match *c {
            Ctl::SeqPats(P::Open(_)) => None,
            Ctl::SeqPats(P::Tile(i)) if b == Button::Left => {
                let m = self.pats.list.get(i as usize)?;
                let act = Act::SeqMotif(lane, Box::new(m.clone()));
                self.pats.last = Some(i as usize);
                self.mark();
                Some(Some(act))
            }
            Ctl::SeqPats(_) => Some(None),
            _ => {
                self.pats_close();
                Some(Some(Act::Changed))
            }
        }
    }

    /// L'escalier, au lacher ; vrai si c'en etait un.
    pub(crate) fn pats_click(&mut self, c: &Ctl) -> bool {
        let Ctl::SeqPats(P::Open(l)) = *c else {
            return false;
        };
        if self.pats.lane == Some(l) {
            self.pats_close();
        } else {
            self.open_motifs(l);
        }
        true
    }

    pub(crate) fn pats_key(&mut self, k: u32) -> bool {
        k == vk::ESCAPE && self.pats_close()
    }
}

/// La carte, sous sa voie (dessus sans la place dessous) : quatre tuiles de
/// front, ou huit quand la hauteur manque.
pub(crate) fn overlay(b: &mut B, v: &View, w: f32, h: f32) {
    let Some(l) = v.pats.lane else { return };
    let tk = b.tk;
    let find = |b: &B, c: Ctl| b.items.iter().find(|i| i.ctl == c).map(|i| i.r);
    let Some(btn) = find(b, Ctl::SeqPats(P::Open(l))) else {
        return;
    };
    // La voie reste visible : elle montre ce qu'on vient de poser.
    let lane = find(b, Ctl::SeqLane(l)).unwrap_or(btn);
    let (top, bottom) = (lane.y.min(btn.y), lane.bottom().max(btn.bottom()));
    let list = &v.pats.list;
    let (tw, th, g) = (tk.s(80.0), tk.s(43.0), tk.s(4.0));
    let (pad, cap, m) = (tk.s(8.0), tk.s(17.0), tk.s(4.0));
    // Les familles, dans l'ordre.
    let mut groups: Vec<(&str, Vec<usize>)> = Vec::new();
    for (i, x) in list.iter().enumerate() {
        match groups.last_mut().filter(|(n, _)| *n == x.group) {
            Some((_, v)) => v.push(i),
            None => groups.push((x.group, vec![i])),
        }
    }
    let size = |cols: usize| {
        let ch: f32 = groups
            .iter()
            .map(|(n, v)| {
                let lines = v.len().div_ceil(cols) as f32;
                lines * (th + g) + if n.is_empty() { 0.0 } else { cap }
            })
            .sum();
        let cw = cols as f32 * (tw + g) - g + 2.0 * pad;
        (cw.round(), (ch - g + 2.0 * pad).round())
    };
    let gap = tk.s(5.0);
    let below = h - m - (bottom + gap);
    let above = top - gap - m;
    let fits = |c: &usize| {
        let (cw, ch) = size(*c);
        cw <= w - 2.0 * m && ch <= below.max(above)
    };
    let cols = [4, 8].into_iter().find(fits).unwrap_or(8);
    let (cw, ch) = size(cols);
    let x = (btn.right() - cw).min(w - cw - m).max(m).round();
    let y = if ch <= below {
        bottom + gap
    } else if ch <= above {
        top - gap - ch
    } else {
        (h - m - ch).max(m)
    };
    let card = R::new(x, y.round(), cw, ch);
    let sh = tk.s(12.0);
    b.push(
        R::new(
            card.x - sh,
            card.y - sh,
            card.w + 2.0 * sh,
            card.h + 2.0 * sh,
        ),
        Ctl::None,
        Look::PopShadow { card },
        "",
    );
    b.push(
        card,
        Ctl::SeqPats(P::Card),
        Look::Motif(Box::new(MLook::Card)),
        "",
    );
    let lane = l as usize;
    let color = match lane {
        7 => src_color_tk(&tk, 221),
        8 => src_color_tk(&tk, 222),
        _ => tk.c.accent,
    };
    // PITCH montre son dessin en grand : chaque motif se cadre sur lui (une
    // octave au moins), un tour ou deux ; les autres voies, leurs seize pas
    // sur leur course.
    let octave = v.pats.of.as_ref().map_or(7, |(_, s)| s.degs.len().max(3));
    let frame = |m: &Motif| -> (f64, f64, u8, u8) {
        if lane != PITCH {
            let x = &LANES[lane.min(8)];
            return (x.min, x.max, m.len, STEPS as u8);
        }
        let lo = m.vals.iter().copied().fold(f64::MAX, f64::min);
        let hi = m.vals.iter().copied().fold(f64::MIN, f64::max);
        let n = match m.cycle {
            1 | 2 | 4 => 8,
            3 => 6,
            n => n,
        };
        (lo, hi.max(lo + octave as f64), n, n)
    };
    let mut y = card.y + pad;
    for (name, v_) in &groups {
        if !name.is_empty() {
            b.text(
                R::new(card.x + pad, y, card.w - 2.0 * pad, tk.s(12.0)),
                name,
                F::CapsSm,
                tk.c.dim,
                Align::Left,
            );
            y += cap;
        }
        for (k, i) in v_.iter().enumerate() {
            let m = &list[*i];
            let r = R::new(
                card.x + pad + (tw + g) * (k % cols) as f32,
                y + (th + g) * (k / cols) as f32,
                tw,
                th,
            );
            let (lo, hi, len, span) = frame(m);
            let vals = m.vals.map(|x| ((x - lo) / (hi - lo).max(1e-9)) as f32);
            b.push(
                r,
                Ctl::SeqPats(P::Tile(*i as u8)),
                Look::Motif(Box::new(MLook::Tile(TileLook {
                    name: m.name,
                    on: v.pats.on == Some(*i),
                    vals,
                    len,
                    span,
                    notes: lane == PITCH || lane == seqpat::OCT,
                    color,
                }))),
                "",
            );
        }
        y += v_.len().div_ceil(cols) as f32 * (th + g);
    }
}

/// L'aspect de la carte et de ses tuiles.
#[derive(Clone, Debug, PartialEq)]
pub enum MLook {
    Card,
    Tile(TileLook),
}

pub(crate) fn draw(
    cv: &mut Canvas<'_>,
    text: &mut TextCache,
    tk: &Tokens,
    r: R,
    l: &MLook,
    hov: bool,
) {
    let c = &tk.c;
    let t = match l {
        MLook::Card => {
            let rr = tk.r.panel;
            rrect(cv, r.x, r.y, r.w, r.h, rr, c.bar);
            rline(cv, r.x, r.y, r.w, r.h, rr, 1.0, c.seam);
            return;
        }
        MLook::Tile(t) => t,
    };
    let rr = tk.r.chip;
    let bg = match (t.on, hov) {
        (true, _) => c.field.mix(t.color, 0.16),
        (_, true) => tk.hover(c.field),
        _ => c.field,
    };
    rrect(cv, r.x, r.y, r.w, r.h, rr, bg);
    let line = if t.on { t.color } else { c.seam };
    rline(cv, r.x, r.y, r.w, r.h, rr, 1.0, line);
    // Le nom en bas, les pas au-dessus.
    let nh = tk.s(14.0);
    put(
        text,
        cv,
        tk.font(F::Small),
        r.x + 1.0,
        r.bottom() - nh - tk.s(1.0),
        r.w - 2.0,
        nh,
        t.name,
        match (t.on, hov) {
            (true, _) => t.color,
            (_, true) => c.bright,
            _ => c.text,
        },
        Align::Center,
    );
    let (px, py) = (tk.s(6.0), tk.s(6.0));
    let (x0, w) = (r.x + px, r.w - 2.0 * px);
    let (y0, h) = (r.y + py, r.h - nh - py - tk.s(3.0));
    let n = f32::from(t.span.max(1));
    let thick = tk.s(2.0).round().max(1.0);
    for (k, v) in t.vals.iter().enumerate().take(t.len as usize) {
        let xa = (x0 + w * k as f32 / n).round();
        let xb = (x0 + w * (k + 1) as f32 / n).round();
        let cw = (xb - xa - 1.0).max(1.0);
        let v = v.clamp(0.0, 1.0);
        // Une bascule eteinte, une valeur nulle : sa place au sol.
        let col = if k % 4 == 0 {
            t.color
        } else {
            t.color.fade(0.8)
        };
        let y = (y0 + (h - thick) * (1.0 - v)).round();
        let foot = (y0 + h).round();
        if t.notes {
            cv.fill_rect(xa, y, cw, foot - y, t.color.fade(0.16));
            cv.fill_rect(xa, y, cw, thick, col);
        } else if v <= 0.0 {
            cv.fill_rect(xa, foot - 1.0, cw, 1.0, c.tick);
        } else {
            cv.fill_rect(xa, y, cw, foot - y, col);
        }
    }
}
