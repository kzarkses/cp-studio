//! Ce que chaque section contient : des lignes de 24 px et des rangees de
//! boutons ronds, toutes sur la meme grille. Aucun dessin ici : la meme
//! description sert a dessiner, a viser et a savoir si le panneau a change.

use cp_roll::beats::{KINDS, PARTS, of_kind};
use cp_roll::make::{Strum, TOOLS, Tool};
use cp_roll::{ArpMode, CHORDS, note_name};

use super::knob::Fam;
use super::{Col, Pb, Sec, Set, TimeOp, icons};
use crate::{Clip, Ed, Hit, grid_name};

/// Le contenu d'une section.
#[derive(Clone, Debug, Default)]
pub(crate) struct Rows {
    pub rows: Vec<Row>,
    /// A droite de son titre (combien de notes).
    pub info: String,
    /// L'interrupteur de son en-tete.
    pub power: Option<bool>,
}

#[derive(Clone, Debug)]
pub(crate) struct Row {
    pub h: f32,
    pub cols: Vec<W>,
    pub cells: Vec<Cell>,
    /// Collee a la ligne d'avant ; au pied de la section.
    pub tight: bool,
    pub foot: bool,
}

/// La largeur d'une colonne : des pixels, ou une part du reste.
#[derive(Clone, Copy, Debug)]
pub(crate) enum W {
    Px(f32),
    Fr(f32),
}

#[derive(Clone, Debug)]
pub(crate) enum Cell {
    Knob(Set, f64, Lamp),
    /// Une valeur qu'on tire.
    Val(Set, String),
    Btn(Btn),
    Text(String, bool),
    Name(String),
    /// Ce que l'outil fait, en petit.
    Pic(Vec<(f32, f32, f32)>, bool),
    /// Un rythme de BEATS : son dessin et son nom ; allume, il est pose.
    Beat(u16, bool),
    Env,
}

/// Comment se montre un reglage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Lamp {
    /// Il fait quelque chose : la couleur du clip.
    On,
    /// Il est a son defaut.
    Rest,
    /// Il dort (l'enveloppe est coupee) : le tourner le reveille.
    Dim,
    /// Il n'a rien a regler.
    Dead,
}

#[derive(Clone, Debug)]
pub(crate) struct Btn {
    pub hit: Hit,
    pub text: String,
    pub icon: &'static str,
    /// Allume (la couleur du clip) ; choisi, mais au repos.
    pub on: bool,
    pub held: bool,
    pub off: bool,
    pub chev: bool,
    pub swatch: bool,
}

impl Btn {
    pub fn new(hit: Hit, text: &str) -> Btn {
        Btn {
            hit,
            text: text.into(),
            icon: "",
            on: false,
            held: false,
            off: false,
            chev: false,
            swatch: false,
        }
    }

    fn pan(p: Pb, text: &str) -> Btn {
        Btn::new(Hit::Pan(p), text)
    }

    fn icon(mut self, d: &'static str) -> Btn {
        self.icon = d;
        self
    }

    pub fn on(mut self, on: bool) -> Btn {
        self.on = on;
        self
    }

    fn held(mut self, on: bool) -> Btn {
        self.held = on;
        self
    }

    fn off(mut self, off: bool) -> Btn {
        self.off = off;
        self
    }

    fn menu(mut self) -> Btn {
        self.chev = true;
        self
    }
}

/// La place des noms a gauche d'une ligne.
const LAB: W = W::Px(44.0);
/// La hauteur d'une ligne.
pub(crate) const LINE: f32 = 24.0;

fn eq(n: usize) -> Vec<W> {
    vec![W::Fr(1.0); n]
}

fn row(cols: Vec<W>, cells: Vec<Cell>) -> Row {
    Row {
        h: LINE,
        cols,
        cells,
        tight: false,
        foot: false,
    }
}

fn btns(v: Vec<Btn>) -> Row {
    row(eq(v.len()), v.into_iter().map(Cell::Btn).collect())
}

fn foot(mut r: Row) -> Row {
    r.foot = true;
    r
}

fn tight(mut r: Row) -> Row {
    r.tight = true;
    r
}

fn lab(t: &str) -> Cell {
    Cell::Text(t.into(), false)
}

impl Rows {
    /// Ou tombent les lignes dans une colonne de `ch` de haut (px a 96 DPI,
    /// depuis son haut) : (y, hauteur) de chacune, et le bas du contenu.
    pub fn place(&self, ch: f32, t: bool) -> (Vec<(f32, f32)>, f32) {
        let (top, pad) = (head(t) + pad(t), pad(t));
        let n = self.rows.len();
        let flex = self
            .rows
            .iter()
            .position(|r| matches!(r.cells[0], Cell::Env));
        // La section ne s'etire pas plus haut que ca : au-dela, le vide est
        // sous elle.
        let room = ch.min(if flex.is_some() { 330.0 } else { 252.0 });
        let sum: f32 = self
            .rows
            .iter()
            .enumerate()
            .map(|(i, r)| if flex == Some(i) { 0.0 } else { r.h })
            .sum();
        let near = self.rows.iter().filter(|r| r.tight).count();
        let gaps = n.saturating_sub(1 + near).max(1) as f32;
        let left = room - top - pad - sum - near as f32 * 4.0;
        let (gap, mini) = match flex {
            // Le dessin prend ce qui reste.
            Some(_) => {
                let g = if t { 6.0 } else { 8.0 };
                (g, (left - g * gaps).floor().max(24.0))
            }
            None => ((left / gaps).clamp(5.0, 14.0), 0.0),
        };
        let mut y = top;
        let mut out = Vec::with_capacity(n);
        for (i, r) in self.rows.iter().enumerate() {
            if i > 0 {
                y += if r.tight { 4.0 } else { gap };
            }
            if r.foot {
                y = y.max(room - pad - r.h);
            }
            let h = if flex == Some(i) { mini } else { r.h };
            out.push((y, h));
            y += h;
        }
        (out, y + pad)
    }
}

impl Row {
    /// Les cases de la ligne sur `w` px : (x, largeur) de chacune.
    pub fn split(&self, w: f32) -> Vec<(f32, f32)> {
        let gaps = 4.0 * (self.cols.len() - 1) as f32;
        let (mut px, mut fr) = (0.0, 0.0);
        for c in &self.cols {
            match c {
                W::Px(v) => px += v,
                W::Fr(v) => fr += v,
            }
        }
        let one = ((w - gaps - px) / fr.max(1e-3)).max(0.0);
        let mut x = 0.0;
        self.cols
            .iter()
            .map(|c| {
                let cw = match c {
                    W::Px(v) => *v,
                    W::Fr(v) => v * one,
                };
                let at = (x, cw);
                x += cw + 4.0;
                at
            })
            .collect()
    }
}

/// L'en-tete d'une section, et sa marge.
pub(crate) fn head(tight: bool) -> f32 {
    if tight { 26.0 } else { 28.0 }
}

fn pad(tight: bool) -> f32 {
    if tight { 6.0 } else { 8.0 }
}

impl Ed {
    /// Comment se montre un reglage.
    fn lamp(&self, s: Set) -> Lamp {
        let moved = (self.val(s) - self.spec_of(s).def).abs() > 1e-6;
        let rest = if moved { Lamp::On } else { Lamp::Rest };
        let cell = self.is_cell();
        let any = self.midi().is_some_and(|m| m.roll.has_sel());
        match s {
            // La chance n'existe que dans une case.
            Set::Chance | Set::NoteChance if !cell => Lamp::Dead,
            // Sans rien de choisi : la force des prochaines notes.
            Set::NoteVel => Lamp::On,
            Set::NoteLen | Set::NoteChance => {
                if any {
                    Lamp::On
                } else {
                    Lamp::Dead
                }
            }
            s if s.fam() == Fam::Make => {
                if self.pan.armed {
                    Lamp::On
                } else {
                    Lamp::Rest
                }
            }
            s if s.is_env() && self.audio().is_some_and(|a| a.env.is_none()) => Lamp::Dim,
            _ => rest,
        }
    }

    /// Une rangee de boutons ronds.
    fn knobs(&self, sets: &[Set], n: usize, t: bool) -> Row {
        Row {
            h: if t { 55.0 } else { 62.0 },
            cols: eq(n),
            cells: sets
                .iter()
                .map(|&s| Cell::Knob(s, self.val(s), self.lamp(s)))
                .collect(),
            tight: false,
            foot: false,
        }
    }

    /// Le contenu d'une colonne.
    pub(crate) fn section(&self, c: &Col) -> Rows {
        // La largeur utile (px a 96 DPI).
        let cw = c.w / self.scale.max(0.5) - 16.0;
        let mut out = Rows::default();
        match (c.sec, &self.clip) {
            (Sec::Clip, _) => self.sec_clip(&mut out, cw),
            (Sec::Feel, _) => self.sec_feel(&mut out, c.tight),
            (Sec::Notes, _) => self.sec_notes(&mut out, cw, c.tight),
            (Sec::Time, Clip::Midi(_)) => self.sec_time(&mut out, c.tight),
            (Sec::Time, _) => self.sec_tempo(&mut out, cw, c.tight),
            (Sec::Make, _) => self.sec_make(&mut out, cw, c.tight),
            (Sec::Sound, _) => self.sec_sound(&mut out, cw, c.tight),
            (Sec::Amp, _) => self.sec_amp(&mut out, c.tight),
            (Sec::Beats, _) => self.sec_beats(&mut out, cw, c.h / self.scale.max(0.5), c.tight),
        }
        out
    }

    fn sec_clip(&self, out: &mut Rows, cw: f32) {
        let r = &mut out.rows;
        let name = self.name();
        let lock = Btn::pan(Pb::Lock, "")
            .icon(if self.lock { icons::LOCK } else { icons::OPEN })
            .on(self.lock);
        let sq = W::Px(LINE);
        let Some(info) = &self.info else {
            r.push(row(
                vec![W::Fr(1.0), sq],
                vec![Cell::Name(name), Cell::Btn(lock)],
            ));
            return;
        };
        let mut color = Btn::pan(Pb::Color, "");
        color.swatch = true;
        r.push(row(
            vec![sq, W::Fr(1.0), sq],
            vec![Cell::Btn(color), Cell::Name(name), Cell::Btn(lock)],
        ));
        // La longueur.
        let bars = (self.clip_len() / self.bar_qn().max(1e-6) * 100.0).round() / 100.0;
        let len = match (cw > 160.0, bars == 1.0) {
            (true, true) => "1 bar".to_string(),
            (true, false) => format!("{bars} bars"),
            _ => bars.to_string(),
        };
        r.push(row(
            vec![LAB, W::Fr(1.7), W::Fr(1.0), W::Fr(1.0)],
            vec![
                lab("Length"),
                Cell::Btn(Btn::new(Hit::LenChip, &len).menu()),
                Cell::Btn(Btn::new(Hit::LenHalf, "\u{00f7}2")),
                Cell::Btn(Btn::new(Hit::LenDouble, "\u{00d7}2")),
            ],
        ));
        // La boucle.
        let on = match &self.clip {
            Clip::Audio(a) => a.cell.as_ref().is_some_and(|c| c.looped),
            _ => !info.once,
        };
        let pos = |s: Set| Cell::Val(s, self.pos_text(self.val(s)));
        r.push(row(
            vec![LAB, sq, W::Fr(1.0), W::Fr(1.0)],
            vec![
                lab("Loop"),
                Cell::Btn(Btn::new(Hit::LoopToggle, "").icon(icons::LOOP).on(on)),
                pos(Set::LoopA),
                pos(Set::LoopB),
            ],
        ));
        r.push(row(
            vec![LAB, W::Fr(1.0), W::Fr(1.0)],
            vec![
                lab("Launch"),
                Cell::Btn(Btn::pan(Pb::Start, "Start").on(!info.phase)),
                Cell::Btn(Btn::pan(Pb::Phase, "Phase").on(info.phase)),
            ],
        ));
        let sig = info.sig.map_or_else(
            || format!("{}/{}", self.sig.0, self.sig.1),
            |s| format!("{}/{}", s.0, s.1),
        );
        r.push(row(
            vec![LAB, W::Fr(1.0)],
            vec![lab("Meter"), Cell::Btn(Btn::pan(Pb::Sig, &sig).menu())],
        ));
    }

    /// Une place dans le clip, comme la regle la compte : mesure, temps,
    /// double-croche.
    fn pos_text(&self, q: f64) -> String {
        let (bar, beat) = (self.bar_qn().max(1e-6), 4.0 / self.sig.1.max(1) as f64);
        let m = (q / bar + 1e-6).floor();
        let r = q - m * bar;
        let t = (r / beat + 1e-6).floor();
        let f = ((r - t * beat) / 0.25).round();
        let mut s = format!("{}.{}", m + 1.0, t + 1.0);
        if f > 0.0 {
            s += &format!(".{}", f + 1.0);
        }
        s
    }

    fn sec_feel(&self, out: &mut Rows, t: bool) {
        use Set::*;
        let r = &mut out.rows;
        r.push(self.knobs(&[Transpose, Velocity, Gate], 3, t));
        r.push(self.knobs(&[Swing, Human, Chance], 3, t));
        let Some(m) = self.midi() else { return };
        let any = !m.feel.is_off();
        let done = self.flashing(Pb::Bake);
        r.push(foot(btns(vec![
            Btn::pan(Pb::InScale, "In scale")
                .on(m.feel.in_scale)
                .off(m.roll.scale.is_none() && !m.feel.in_scale),
            Btn::pan(Pb::Bake, if m.cell { "Bake" } else { "Apply" })
                .icon(if done { icons::CHECK } else { icons::DOWN })
                .on(any)
                .off(!any),
        ])));
    }

    fn sec_notes(&self, out: &mut Rows, cw: f32, t: bool) {
        let Some(m) = self.midi() else { return };
        let sel: Vec<_> = m.roll.notes.iter().filter(|n| n.sel).collect();
        let n = sel.len();
        if n > 0 {
            out.info = n.to_string();
        }
        let r = &mut out.rows;
        // La plus haute, telle qu'on l'entend.
        let top = sel.iter().map(|n| self.played(n).pitch).max();
        let name = top.map_or("\u{2013}".into(), note_name);
        let b = |p, t: &str| Cell::Btn(Btn::pan(p, t).off(n == 0));
        let mut v = vec![
            b(Pb::SemiDown, "\u{2212}1"),
            Cell::Text(name, true),
            b(Pb::SemiUp, "+1"),
        ];
        if cw > 150.0 {
            v.insert(0, b(Pb::OctDown, "\u{2212}12"));
            v.push(b(Pb::OctUp, "+12"));
        }
        r.push(row(eq(v.len()), v));
        r.push(self.knobs(&[Set::NoteVel, Set::NoteLen, Set::NoteChance], 3, t));
        let mute = n > 0 && sel.iter().all(|n| n.mute);
        let i = |p, d, off| Btn::pan(p, "").icon(d).off(off);
        r.push(foot(btns(vec![
            i(Pb::Mute, icons::MUTE, n == 0).on(mute),
            i(Pb::Split, icons::SPLIT, n == 0),
            i(Pb::Glue, icons::GLUE, n < 2),
            i(Pb::Delete, icons::TRASH, n == 0),
        ])));
    }

    fn sec_time(&self, out: &mut Rows, t: bool) {
        let r = &mut out.rows;
        r.push(self.knobs(&[Set::Strength, Set::GridSwing, Set::Ends], 3, t));
        let b = |p, t: &str, op| {
            let b = Btn::pan(p, t).held(self.pan.hov == Some(op));
            if self.flashing(p) {
                b.icon(icons::CHECK)
            } else {
                b
            }
        };
        let grid = format!("= {}", grid_name(self.grid));
        r.push(btns(vec![
            b(Pb::Legato, "Legato", TimeOp::Legato),
            b(Pb::ToGrid, &grid, TimeOp::ToGrid),
        ]));
        r.push(tight(btns(vec![
            b(Pb::Shorter, "\u{00f7}2", TimeOp::Shorter),
            b(Pb::Longer, "\u{00d7}2", TimeOp::Longer),
        ])));
        let mut q = b(Pb::Quantize, "Quantize", TimeOp::Quantize);
        if q.icon.is_empty() {
            q.icon = icons::MAGNET;
        }
        r.push(foot(btns(vec![q])));
    }

    fn sec_make(&self, out: &mut Rows, cw: f32, t: bool) {
        let r = &mut out.rows;
        let (mk, on) = (&self.pan.make, self.pan.armed);
        for (k, l) in TOOLS.chunks(3).enumerate() {
            let v = btns(
                l.iter()
                    .map(|&x| {
                        Btn::pan(Pb::Tool(x), x.name())
                            .on(on && x == mk.tool)
                            .held(x == mk.tool)
                    })
                    .collect(),
            );
            r.push(if k > 0 { tight(v) } else { v });
        }
        let dirs = |l: &[&'static str], cur: usize| {
            btns(
                l.iter()
                    .enumerate()
                    .map(|(i, d)| {
                        Btn::pan(Pb::Dir(i as u8), "")
                            .icon(d)
                            .on(on && i == cur)
                            .held(i == cur)
                    })
                    .collect(),
            )
        };
        let pic = |v| row(eq(1), vec![Cell::Pic(v, on)]);
        let cut = |n: usize, i: usize| {
            let w = (cw + 2.0) / n as f32;
            (w * i as f32, w - 2.0)
        };
        use Set::*;
        let sets: &[Set] = match mk.tool {
            Tool::Chord => {
                let name = CHORDS[mk.chord.min(CHORDS.len() - 1)].0;
                r.push(btns(vec![Btn::pan(Pb::Chord, name).menu()]));
                &[Invert, Spread]
            }
            Tool::Arp => {
                let cur = match mk.arp {
                    ArpMode::Up => 0,
                    ArpMode::Down => 1,
                    ArpMode::UpDown => 2,
                    ArpMode::Random => 3,
                };
                r.push(dirs(&icons::ARP, cur));
                &[Rate, ArpGate, Octaves]
            }
            Tool::Euclid => {
                // Une case par pas : pleine, elle joue (hauteur negative :
                // eteinte).
                let pat = cp_roll::make::euclid(mk.hits, mk.steps.max(1), mk.rotate);
                let v = pat.iter().enumerate().map(|(i, &h)| {
                    let (x, w) = cut(pat.len(), i);
                    (x, w, if h { 1.0 } else { -1.0 })
                });
                r.push(pic(v.collect()));
                &[Hits, Steps, Rotate]
            }
            Tool::Strum => {
                let cur = match mk.strum {
                    Strum::Down => 0,
                    Strum::Up => 1,
                    Strum::Alternate => 2,
                };
                r.push(dirs(&icons::STRUM, cur));
                &[StrumTime, Tilt, Loose]
            }
            Tool::Chop => {
                let v = (0..mk.cuts).map(|i| {
                    let (x, w) = cut(mk.cuts, i);
                    let g = mk.chop_gate as f32 / 100.0;
                    (x, (w * g).max(1.0), mk.chop_at(i) as f32)
                });
                r.push(pic(v.collect()));
                &[Cuts, ChopGate, Slope]
            }
            Tool::Ramp => {
                let n = (cw / 3.0).max(8.0) as usize;
                let v = (0..n).map(|i| {
                    let w = cw / n as f32;
                    let t = i as f64 / (n - 1) as f64;
                    (w * i as f32, w + 0.5, (mk.ramp_at(t) / 127.0) as f32)
                });
                r.push(pic(v.collect()));
                &[From, To, Curve]
            }
        };
        r.push(self.knobs(sets, 3, t));
        let ok = self.make_on() && self.midi().is_some_and(|m| !m.roll.notes.is_empty());
        r.push(foot(row(
            vec![W::Px(32.0), W::Fr(1.0)],
            vec![
                Cell::Btn(Btn::pan(Pb::Dice, "").icon(icons::DICE)),
                Cell::Btn(
                    Btn::pan(Pb::Apply, "Apply")
                        .icon(icons::CHECK)
                        .on(ok)
                        .off(!ok),
                ),
            ],
        )));
    }

    /// BEATS : la famille, les groupes de sons, puis ses rythmes dessines.
    fn sec_beats(&self, out: &mut Rows, cw: f32, ch: f32, t: bool) {
        let r = &mut out.rows;
        let per = match cw {
            w if w >= 340.0 => KINDS.len(),
            w if w >= 185.0 => 4,
            w if w >= 145.0 => 3,
            _ => 2,
        };
        let all: Vec<u8> = (0..KINDS.len() as u8).collect();
        for (n, l) in all.chunks(per).enumerate() {
            let mut v = btns(
                l.iter()
                    .map(|&k| {
                        let b = Btn::pan(Pb::Kind(k), KINDS[k as usize]);
                        b.held(k == self.pan.kind)
                    })
                    .collect(),
            );
            // Un mot long prend plus de place.
            for (c, &k) in v.cols.iter_mut().zip(l) {
                *c = W::Fr(KINDS[k as usize].len() as f32 + 2.5);
            }
            r.push(if n > 0 { tight(v) } else { v });
        }
        let wide = if cw >= 300.0 {
            3
        } else if cw >= 145.0 {
            2
        } else {
            1
        };
        let lit = self.beat_lit();
        let ids: Vec<u16> = of_kind(self.pan.kind).map(|i| i as u16).collect();
        // Une fenetre basse : des dessins plus bas, que tout y tienne.
        let two = cw < 150.0;
        let lines = ids.len().div_ceil(wide) as f32;
        let rest = KINDS.len().div_ceil(per) + if two { 2 } else { 1 };
        let used = head(t) + 2.0 * pad(t) + rest as f32 * (LINE + 4.0) + 4.0;
        let high = ((ch - used) / lines - 4.0).floor().clamp(34.0, 48.0);
        for (n, l) in ids.chunks(wide).enumerate() {
            let mut v = row(
                eq(wide),
                l.iter().map(|&i| Cell::Beat(i, lit == Some(i))).collect(),
            );
            v.h = high;
            r.push(if n > 0 { tight(v) } else { v });
        }
        // Ce qu'on pose.
        let parts: Vec<Btn> = PARTS
            .iter()
            .enumerate()
            .map(|(i, name)| {
                let on = self.pan.parts & (1 << i) != 0;
                Btn::pan(Pb::Part(i as u8), name).on(on)
            })
            .collect();
        for (n, l) in parts.chunks(if two { 2 } else { 4 }).enumerate() {
            let v = btns(l.to_vec());
            r.push(if n > 0 { tight(v) } else { v });
        }
    }

    fn sec_sound(&self, out: &mut Rows, cw: f32, t: bool) {
        let Some(a) = self.audio() else { return };
        out.rows
            .push(self.knobs(&[Set::Gain, Set::Pitch, Set::Pan], 3, t));
        let (rev, norm) = if cw > 150.0 {
            ("Reverse", "Normalize")
        } else {
            ("Rev", "Norm")
        };
        out.rows.push(btns(vec![
            Btn::new(Hit::Reverse, rev)
                .icon(icons::REVERSE)
                .on(a.reverse),
            Btn::new(Hit::Normalize, norm).icon(icons::NORMALIZE),
        ]));
    }

    fn sec_amp(&self, out: &mut Rows, t: bool) {
        use Set::*;
        let Some(a) = self.audio() else { return };
        // Un item n'a que ses fondus.
        if a.cell.is_none() {
            out.rows.push(self.knobs(&[FadeIn, FadeOut], 3, t));
            return;
        }
        out.power = Some(a.env.is_some());
        out.rows.push(row(eq(1), vec![Cell::Env]));
        out.rows
            .push(self.knobs(&[Attack, Decay, Sustain, Release], 4, t));
        out.rows.push(self.knobs(&[FadeIn, FadeOut, XFade], 4, t));
    }

    fn sec_tempo(&self, out: &mut Rows, cw: f32, t: bool) {
        let Some(a) = self.audio() else { return };
        let Some(c) = &a.cell else {
            out.rows.push(self.knobs(&[Set::Speed], 3, t));
            return;
        };
        let modes = ["Repitch", "Stretch", "Off"];
        let v = modes.iter().enumerate();
        let mut r = btns(
            v.map(|(i, n)| Btn::pan(Pb::Tempo(i as u8), n).on(c.tempo as usize == i))
                .collect(),
        );
        if cw <= 150.0 {
            r.cols = vec![W::Px(48.0), W::Px(48.0), W::Fr(1.0)];
        }
        out.rows.push(r);
        let bpm = match c.src_bpm {
            Some(b) if cw > 160.0 => format!("{b:.1}"),
            Some(b) => format!("{b:.0}"),
            None => "\u{2013}".into(),
        };
        let off = c.src_bpm.is_none();
        out.rows.push(row(
            vec![LAB, W::Fr(1.7), W::Fr(1.0), W::Fr(1.0)],
            vec![
                lab("Tempo"),
                Cell::Val(Set::Tempo, bpm),
                Cell::Btn(Btn::pan(Pb::BpmHalf, "\u{00f7}2").off(off)),
                Cell::Btn(Btn::pan(Pb::BpmDouble, "\u{00d7}2").off(off)),
            ],
        ));
    }
}
