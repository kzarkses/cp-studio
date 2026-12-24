//! Ce qu'on entend, et ce qu'on aurait.
//!
//! - Une case avec FEEL : ses notes se dessinent (et se visent) la ou elles
//!   jouent, passees par [`Feel::play`] ; les notes ecrites restent en
//!   transparence la ou elles different.
//! - Un apercu : ce que donnerait un outil de MAKE arme, une operation de
//!   Time survolee, un rythme de BEATS survole, ou FEEL sur un item (rien n'y joue avant « Apply »). Les
//!   notes qu'il remplacerait s'effacent, les siennes sont en pointilles.
//!
//! Tout se calcule une fois par changement (une empreinte des notes et des
//! reglages), pas a chaque image.

use std::collections::HashSet;
use std::hash::{Hash, Hasher};

use cp_roll::beats::{BEATS, Map, Place};
use cp_roll::feel::Ev;
use cp_roll::make::{Around, Made, Tool};
use cp_roll::{MIN_LEN, Note, Roll};

use super::{Pb, Sec};
use crate::{Act, Clip, Ed, Midi};

/// Les operations de Time : survolees, elles se montrent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimeOp {
    Legato,
    ToGrid,
    Shorter,
    Longer,
    Quantize,
}

impl TimeOp {
    fn label(self) -> &'static str {
        match self {
            TimeOp::Legato => "Legato",
            TimeOp::ToGrid | TimeOp::Shorter | TimeOp::Longer => "Length",
            TimeOp::Quantize => "Quantize",
        }
    }
}

/// Un apercu.
#[derive(Clone, Debug, Default)]
pub(crate) struct Prev {
    /// Les notes ecrites qu'il remplace.
    pub acts: Vec<Note>,
    pub dim: HashSet<u64>,
    /// Ce que « Apply » ecrit, et la meme chose telle qu'on l'entendrait.
    pub raw: Vec<Made>,
    pub out: Vec<Note>,
    /// La rampe de force, de ... a (noires) : elle se tire dans la lane.
    pub ramp: Option<(f64, f64)>,
}

/// Le calcul garde d'une image a l'autre.
#[derive(Clone, Debug, Default)]
pub(crate) struct Heard {
    sig: u64,
    /// Les notes jouees, par numero ; vide : celles qui sont ecrites.
    pub notes: Vec<Note>,
    pub prev: Option<Prev>,
    /// Du plus grave au plus aigu de ce qui se montre.
    span: Option<(i32, i32)>,
    /// Une case d'un seul canal : ses notes prennent la couleur du clip.
    pub one_chan: bool,
}

impl Ed {
    pub(crate) fn is_cell(&self) -> bool {
        match &self.clip {
            Clip::Midi(m) => m.cell,
            Clip::Audio(a) => a.cell.is_some(),
            Clip::None => false,
        }
    }

    /// Une note telle qu'on l'entend : a sa place jouee.
    pub(crate) fn played(&self, n: &Note) -> Note {
        let v = &self.heard.notes;
        match v.binary_search_by_key(&n.id, |x| x.id) {
            // Ce qui se choisit est la note ecrite.
            Ok(i) => Note { sel: n.sel, ..v[i] },
            Err(_) => *n,
        }
    }

    /// Des notes passees par FEEL (dans le meme ordre).
    pub(crate) fn through(&self, m: &Midi, notes: &[Note]) -> Vec<Note> {
        let mut ev: Vec<Ev> = notes
            .iter()
            .map(|n| Ev {
                q: n.qn0 - m.qn0,
                len: n.len,
                pitch: n.pitch,
                chan: n.chan,
                vel: n.vel,
                prob: 100.0,
            })
            .collect();
        m.feel
            .play(&mut ev, m.roll.scale, m.qn1 - m.qn0, m.loop_span());
        notes
            .iter()
            .zip(ev)
            .map(|(n, e)| Note {
                qn0: m.qn0 + e.q,
                anchor: n.anchor + (m.qn0 + e.q - n.qn0),
                len: e.len,
                pitch: e.pitch,
                vel: e.vel,
                ..*n
            })
            .collect()
    }

    /// L'empreinte de ce dont dependent les notes montrees ; `None` : rien a
    /// calculer (FEEL au repos, aucun apercu).
    fn heard_sig(&self) -> Option<u64> {
        let m = self.midi()?;
        let op = self.pan.hov;
        let make = self.make_on();
        let beat = self.pan.beat;
        if m.feel.is_off() && op.is_none() && beat.is_none() && !make {
            return None;
        }
        let mut h = std::hash::DefaultHasher::new();
        for n in &m.roll.notes {
            (n.id, n.qn0.to_bits(), n.len.to_bits()).hash(&mut h);
            (n.pitch, n.chan, n.vel, n.sel, n.mute).hash(&mut h);
        }
        let s = m.loop_span();
        for v in [m.qn0, m.qn1, s.0, s.1, self.grid, self.origin(), self.bpm] {
            v.to_bits().hash(&mut h);
        }
        for v in [self.strength, self.swing, self.pan.ends] {
            v.to_bits().hash(&mut h);
        }
        m.feel.to_text().hash(&mut h);
        m.roll.scale.map(|s| (s.root, s.kind)).hash(&mut h);
        op.map(|o| o as u8).hash(&mut h);
        if beat.is_some() {
            (beat, self.pan.parts, &self.row_names).hash(&mut h);
            self.range
                .map(|r| (r.0.to_bits(), r.1.to_bits()))
                .hash(&mut h);
            self.bar_qn().to_bits().hash(&mut h);
        }
        if make {
            format!("{:?}", self.pan.make).hash(&mut h);
        }
        Some(h.finish().max(1))
    }

    /// Les notes montrees, d'accord avec le clip et les reglages (au debut
    /// de chaque dessin).
    pub(crate) fn heard_refresh(&mut self) {
        let sig = self.heard_sig().unwrap_or(0);
        if sig != self.heard.sig {
            let mut h = Heard {
                sig,
                ..Heard::default()
            };
            if let Some(m) = self.midi().filter(|_| sig != 0) {
                if m.cell && !m.feel.is_off() {
                    h.notes = self.through(m, &m.roll.notes);
                    h.notes.sort_by_key(|n| n.id);
                }
                h.prev = self.preview();
                let made = h.prev.iter().flat_map(|p| &p.out);
                let kept = match h.notes.is_empty() {
                    true => &m.roll.notes,
                    false => &h.notes,
                };
                h.span = kept
                    .iter()
                    .chain(made)
                    .fold(None, |s: Option<(i32, i32)>, n| {
                        let (a, b) = s.unwrap_or((n.pitch, n.pitch));
                        Some((a.min(n.pitch), b.max(n.pitch)))
                    });
            }
            // D'autres hauteurs : elles se montrent (un rythme survole ne
            // deplace pas la vue ; pose, si).
            if self.pan.beat.is_some() {
                h.span = self.heard.span;
            } else if h.span.is_some() && h.span != self.heard.span && !self.frozen() {
                self.want_span = h.span;
            }
            self.heard = h;
        }
        let one = self.info.is_some()
            && self.midi().is_some_and(|m| {
                let c = m.roll.notes.first().map(|n| n.chan);
                m.roll.notes.iter().all(|n| Some(n.chan) == c)
            });
        self.heard.one_chan = one;
    }

    /// MAKE est visible et un outil est arme.
    pub(crate) fn make_on(&self) -> bool {
        self.pan.armed && self.midi().is_some() && self.shown(Sec::Make)
    }

    fn around(&self, m: &Midi) -> Around {
        Around {
            scale: m.roll.scale,
            bpm: self.bpm,
            end: m.qn1,
        }
    }

    /// Ce que l'apercu demande donnerait sur les notes d'aujourd'hui.
    pub(crate) fn preview(&self) -> Option<Prev> {
        let m = self.midi()?;
        if let Some(b) = self.pan.beat {
            return self.beat_prev(m, b);
        }
        let acts = m.roll.acting();
        if acts.is_empty() {
            return None;
        }
        let mut ramp = None;
        let raw = if let Some(op) = self.pan.hov {
            self.time_op(op, &acts)
        } else if self.make_on() {
            if self.pan.make.tool == Tool::Ramp {
                let a = acts.iter().map(|n| n.qn0).fold(f64::INFINITY, f64::min);
                let b = acts.iter().map(|n| n.qn0).fold(a, f64::max);
                ramp = Some((a, b.max(a + 0.01)));
            }
            self.pan.make.run(&acts, &self.around(m))
        } else if !m.cell && !m.feel.is_off() {
            // FEEL sur un item : toutes ses notes, choisies ou non.
            let out = self.through(m, &m.roll.notes);
            let same = |(a, b): (&Note, &Note)| a == b;
            if out.iter().zip(&m.roll.notes).all(same) {
                return None;
            }
            return Some(Prev {
                dim: m.roll.notes.iter().map(|n| n.id).collect(),
                acts: m.roll.notes.clone(),
                raw: out.iter().map(|n| Made { n: *n, of: n.id }).collect(),
                out,
                ramp: None,
            });
        } else {
            return None;
        };
        let mut out: Vec<Note> = raw.iter().map(|m| m.n).collect();
        if m.cell && !m.feel.is_off() {
            out = self.through(m, &out);
        }
        Some(Prev {
            dim: acts.iter().map(|n| n.id).collect(),
            acts,
            raw,
            out,
            ramp,
        })
    }

    /// Le rythme `i` pose sur le clip : ce qu'il ecrit, ce qu'il remplace ;
    /// rien s'il y est deja.
    fn beat_prev(&self, m: &Midi, i: u16) -> Option<Prev> {
        let b = BEATS.get(i as usize)?;
        let (from, to) = match self.range {
            Some((a, b)) if b.min(m.qn1) > a.max(m.qn0) + 1e-6 => (a.max(m.qn0), b.min(m.qn1)),
            _ => (m.qn0, m.qn1),
        };
        let at = Place {
            from,
            to,
            bar: self.bar_qn(),
            origin: if m.cell { m.qn0 } else { self.origin() },
        };
        let map = Map::of(&self.row_names);
        let parts = self.pan.parts;
        let laid = b.lay(&at, &map, parts);
        let acts: Vec<Note> = m
            .roll
            .notes
            .iter()
            .filter(|n| b.takes(&at, &map, parts, &laid, n.qn0, n.pitch))
            .copied()
            .collect();
        let near = |a: f64, b: f64| (a - b).abs() < 2e-3;
        let same = acts.len() == laid.len()
            && laid.iter().all(|l| {
                acts.iter().any(|n| {
                    near(n.qn0, l.q) && near(n.len, l.len) && (n.pitch, n.vel) == (l.pitch, l.vel)
                })
            });
        if same {
            return None;
        }
        let raw: Vec<Made> = laid
            .iter()
            .map(|l| Made {
                n: Note {
                    qn0: l.q,
                    len: l.len,
                    pitch: l.pitch,
                    vel: l.vel,
                    chan: self.last_chan,
                    id: 0,
                    sel: false,
                    mute: false,
                    src: 0,
                    anchor: l.q,
                },
                of: 0,
            })
            .collect();
        let mut out: Vec<Note> = raw.iter().map(|m| m.n).collect();
        if m.cell && !m.feel.is_off() {
            out = self.through(m, &out);
        }
        Some(Prev {
            dim: acts.iter().map(|n| n.id).collect(),
            acts,
            raw,
            out,
            ramp: None,
        })
    }

    /// Un clic sur un rythme : il s'ecrit, en un pas d'annulation, a la
    /// place des memes sons ; le suivant prendra la sienne.
    pub(crate) fn apply_beat(&mut self, i: u16) -> Vec<Act> {
        let Some(p) = self.midi().and_then(|m| self.beat_prev(m, i)) else {
            return Vec::new();
        };
        let Some(m) = self.midi_mut() else {
            return Vec::new();
        };
        let born = m.roll.put_made(&p.acts, &p.raw);
        for (id, _) in born {
            if let Some(n) = m.roll.get_mut(id) {
                n.sel = false;
            }
        }
        self.pan.placed = self.notes_mark().map(|h| (i, h));
        let ps = || p.raw.iter().map(|m| m.n.pitch);
        self.want_span = ps().min().zip(ps().max());
        self.notes_done("Beat")
    }

    /// Le rythme dont les notes sont encore telles qu'il les a posees.
    pub(crate) fn beat_lit(&self) -> Option<u16> {
        let (i, h) = self.pan.placed?;
        (self.notes_mark() == Some(h)).then_some(i)
    }

    /// Une empreinte des notes, sans leurs numeros (un clip relu garde la
    /// sienne).
    fn notes_mark(&self) -> Option<u64> {
        let m = self.midi()?;
        let mut h = std::hash::DefaultHasher::new();
        m.item.hash(&mut h);
        let mut v: Vec<(i64, i32, i32)> = m
            .roll
            .notes
            .iter()
            .map(|n| ((n.qn0 * 100.0).round() as i64, n.pitch, n.vel))
            .collect();
        v.sort_unstable();
        v.hash(&mut h);
        Some(h.finish())
    }

    fn time_op(&self, op: TimeOp, acts: &[Note]) -> Vec<Made> {
        let g = if self.grid > 0.0 { self.grid } else { 0.25 };
        // Une copie ou elles sont seules : les operations de `Roll` y
        // agissent sur toutes.
        let mut r = Roll::new();
        r.notes = acts.to_vec();
        match op {
            TimeOp::Legato => {
                let end = self.span().map_or(0.0, |s| s.1);
                let all = self.midi().map_or(&[][..], |m| &m.roll.notes);
                cp_roll::make::legato(&mut r.notes, all, end);
            }
            TimeOp::ToGrid => r.notes.iter_mut().for_each(|n| n.len = g),
            TimeOp::Shorter | TimeOp::Longer => {
                let k = if op == TimeOp::Longer { 2.0 } else { 0.5 };
                for n in &mut r.notes {
                    n.len = (n.len * k).max(MIN_LEN);
                }
            }
            TimeOp::Quantize => {
                for n in &mut r.notes {
                    n.sel = false;
                }
                r.quantize_from(self.origin(), g, self.strength, self.swing);
                for n in &mut r.notes {
                    let to = (n.len / g).round().max(1.0) * g;
                    n.len += (to - n.len) * self.pan.ends;
                }
            }
        }
        let sel: HashSet<u64> = acts.iter().filter(|n| n.sel).map(|n| n.id).collect();
        r.notes
            .iter()
            .map(|n| Made {
                n: Note {
                    sel: sel.contains(&n.id),
                    ..*n
                },
                of: n.id,
            })
            .collect()
    }

    /// Des notes neuves prennent la chance de celle dont elles viennent.
    pub(crate) fn inherit(&mut self, born: &[(u64, u64)]) {
        let Some(m) = self.midi_mut() else { return };
        for (id, of) in born {
            if let Some(p) = m.probs.get(of).copied() {
                m.probs.insert(*id, p);
            }
        }
    }

    /// Ecrit un apercu dans les notes.
    fn write(&mut self, p: &Prev, label: &'static str) -> Vec<Act> {
        let same = p.raw.len() == p.acts.len()
            && p.raw
                .iter()
                .all(|m| p.acts.iter().any(|a| a.id == m.n.id && *a == m.n));
        if same {
            return Vec::new();
        }
        let Some(m) = self.midi_mut() else {
            return Vec::new();
        };
        let born = m.roll.put_made(&p.acts, &p.raw);
        self.inherit(&born);
        self.notes_done(label)
    }

    /// « Apply » de MAKE : les notes en pointille deviennent les notes.
    pub(crate) fn apply_make(&mut self) -> Vec<Act> {
        if !self.make_on() {
            return Vec::new();
        }
        self.pan.hov = None;
        let Some(p) = self.preview() else {
            return Vec::new();
        };
        let label = self.pan.make.tool.name();
        self.pan.armed = false;
        self.blink(Pb::Apply);
        self.write(&p, label)
    }

    /// Une operation de Time, cliquee.
    pub(crate) fn apply_time(&mut self, op: TimeOp) -> Vec<Act> {
        self.pan.hov = Some(op);
        let p = self.preview();
        // (L'apercu ne reste pas : l'operation est faite, la repeter sur
        // place montrerait encore autre chose.)
        self.pan.hov = None;
        let Some(p) = p else { return Vec::new() };
        self.blink(match op {
            TimeOp::Legato => Pb::Legato,
            TimeOp::ToGrid => Pb::ToGrid,
            TimeOp::Shorter => Pb::Shorter,
            TimeOp::Longer => Pb::Longer,
            TimeOp::Quantize => Pb::Quantize,
        });
        self.write(&p, op.label())
    }

    /// FEEL s'ecrit dans les notes et revient au repos (« Bake » d'une case,
    /// « Apply » d'un item).
    pub(crate) fn bake(&mut self) -> Vec<Act> {
        let Some(m) = self.midi().filter(|m| !m.feel.is_off()) else {
            return Vec::new();
        };
        let out = self.through(m, &m.roll.notes);
        let (cell, chance) = (m.cell, m.feel.chance);
        let probs: Vec<(u64, u8)> = if cell && chance < 100.0 {
            m.roll
                .notes
                .iter()
                .map(|n| (n.id, (m.prob(n) as f64 * chance / 100.0).round() as u8))
                .collect()
        } else {
            Vec::new()
        };
        let Some(m) = self.midi_mut() else {
            return Vec::new();
        };
        m.roll.notes = out;
        m.roll.sort();
        m.probs.extend(probs);
        m.feel = Default::default();
        self.dirty = true;
        self.blink(Pb::Bake);
        vec![if cell {
            Act::CellCommit("Bake")
        } else {
            Act::Commit("Feel")
        }]
    }
}
