//! Les gestes du panneau : cliquer, tirer (Maj : fin), la molette,
//! double-clic ou Alt + clic pour le defaut, et les infobulles.
//!
//! Un reglage s'ecoute pendant qu'il bouge et s'ecrit une fois : au lacher,
//! ou [`REST`] apres le dernier cran de molette.

use std::time::Instant;

use cp_roll::beats::{ALL_PARTS, BEATS, KINDS, PARTS};
use cp_roll::make::Tool;
use cp_roll::{ArpMode, CHORDS, MIN_LEN, Note};
use cp_ui::Mods;

use super::knob::{Fam, Spec};
use super::rows::{Cell, Lamp};
use super::{EnvPt, FLASH, Pb, REST, Sec, Set, TimeOp, icons};
use crate::{Act, Clip, Drag, Ed, Hit, Pick};

/// La course d'un bouton rond (px a 96 DPI), et avec Maj.
const TRAVEL: f64 = 150.0;
const TRAVEL_FINE: f64 = 1400.0;
/// Un temps, pour une valeur qu'on tire.
const PER_BEAT: f64 = 14.0;

/// Un geste du panneau.
#[derive(Clone, Debug)]
pub(crate) enum PanDrag {
    /// Le bord : la souris et la largeur au depart.
    Seam { x0: f32, w0: f32, moved: bool },
    /// Le defilement d'une colonne.
    Thumb { j: u8, y0: f32, v0: f32 },
    /// Un reglage : la souris et la valeur d'ou part le geste (ils repartent
    /// d'ici quand Maj s'enfonce ou se relache), et le clip au depart.
    Set {
        set: Set,
        x0: f32,
        y0: f32,
        v0: f64,
        fine: bool,
        from: f64,
        base: Vec<(Note, u8)>,
    },
    /// Un point de l'enveloppe, dans le panneau ou sur l'onde.
    Env {
        pt: EnvPt,
        wave: bool,
        x0: f32,
        y0: f32,
        /// Le temps (la place sur la course, ou des secondes) et le niveau.
        t0: f64,
        s0: f64,
        fine: bool,
    },
    /// Un point de la rampe.
    Ramp { pt: u8, fine: Option<(f32, f64)> },
}

impl PanDrag {
    /// Ce que le geste tient.
    pub fn target(&self) -> Pb {
        match self {
            PanDrag::Seam { .. } => Pb::Seam,
            PanDrag::Thumb { j, .. } => Pb::Thumb(*j),
            PanDrag::Set { set, .. } => Pb::Knob(*set),
            PanDrag::Env { pt, .. } => Pb::Env(*pt),
            PanDrag::Ramp { pt, .. } => Pb::Ramp(*pt),
        }
    }
}

impl Ed {
    fn pan_drag(&self) -> Option<&PanDrag> {
        match &self.drag {
            Some(Drag::Pan(d)) => Some(d),
            _ => None,
        }
    }

    pub(super) fn seam_held(&self) -> bool {
        matches!(self.pan_drag(), Some(PanDrag::Seam { .. }))
    }

    pub(super) fn thumb_held(&self, k: usize) -> bool {
        matches!(self.pan_drag(), Some(PanDrag::Thumb { j, .. }) if *j as usize == k)
    }

    pub(super) fn knob_held(&self, s: Set) -> bool {
        matches!(self.pan_drag(), Some(PanDrag::Set { set, .. }) if *set == s)
    }

    pub(crate) fn env_held(&self, p: EnvPt) -> bool {
        matches!(self.pan_drag(), Some(PanDrag::Env { pt, .. }) if *pt == p)
    }

    pub(crate) fn ramp_held(&self, k: u8) -> bool {
        matches!(self.pan_drag(), Some(PanDrag::Ramp { pt, .. }) if *pt == k)
    }

    // -----------------------------------------------------------------------
    // Les valeurs
    // -----------------------------------------------------------------------

    /// Un temps de la signature, en noires.
    fn beat(&self) -> f64 {
        4.0 / self.sig.1.max(1) as f64
    }

    /// Les millisecondes d'une noire.
    pub(crate) fn qn_ms(&self) -> f64 {
        60_000.0 / self.bpm.max(1.0)
    }

    /// La longueur du clip (noires) : la region d'un clip audio.
    pub(crate) fn clip_len(&self) -> f64 {
        match &self.clip {
            Clip::Midi(m) => m.qn1 - m.qn0,
            Clip::Audio(a) => a.qn1 - a.qn0,
            Clip::None => 0.0,
        }
    }

    /// La course d'un reglage sur ce clip.
    pub(crate) fn spec_of(&self, set: Set) -> Spec {
        let mut s = set.spec();
        let len = self.clip_len();
        match set {
            Set::Pitch if !self.is_cell() => (s.lo, s.hi) = (-48.0, 48.0),
            Set::FadeIn | Set::FadeOut => {
                s.hi = (len * self.qn_ms()).clamp(100.0, 10_000.0);
            }
            Set::NoteLen => s.def = self.grid_step(),
            Set::LoopA | Set::LoopB => {
                let end = match &self.clip {
                    Clip::Audio(a) => a.cell.as_ref().map_or(a.qn1, |c| c.src_qn),
                    _ => len,
                };
                s.hi = end.max(0.25);
                s.def = if set == Set::LoopA { 0.0 } else { s.hi };
            }
            _ => {}
        }
        s
    }

    fn grid_step(&self) -> f64 {
        if self.grid > 0.0 { self.grid } else { 0.25 }
    }

    /// Ce que vaut un reglage. Les notes choisies : leur moyenne.
    pub(crate) fn val(&self, set: Set) -> f64 {
        use Set::*;
        let mk = &self.pan.make;
        let avg = |f: &dyn Fn(&Note) -> f64, none: f64| {
            let Some(m) = self.midi() else { return none };
            let (mut n, mut t) = (0, 0.0);
            for x in m.roll.notes.iter().filter(|x| x.sel) {
                n += 1;
                t += f(x);
            }
            if n > 0 { t / n as f64 } else { none }
        };
        match set {
            Transpose | Velocity | Gate | Swing | Human | Chance => {
                let Some(f) = self.midi().map(|m| m.feel) else {
                    return set.spec().def;
                };
                match set {
                    Transpose => f.transpose as f64,
                    Velocity => f.vel as f64,
                    Gate => f.gate,
                    Swing => f.swing,
                    Human => f.human,
                    _ => f.chance,
                }
            }
            NoteVel => avg(&|n| n.vel as f64, self.last_vel as f64),
            NoteLen => avg(&|n| n.len, self.grid_step()),
            NoteChance => avg(&|n| self.midi().map_or(100.0, |m| m.prob(n) as f64), 100.0),
            Strength => self.strength * 100.0,
            GridSwing => self.swing * 100.0,
            Ends => self.pan.ends * 100.0,
            Invert => mk.invert as f64,
            Spread => mk.spread as f64,
            Rate => mk.rate as f64,
            ArpGate => mk.arp_gate,
            Octaves => mk.octaves as f64,
            Hits => mk.hits as f64,
            Steps => mk.steps as f64,
            Rotate => mk.rotate as f64,
            StrumTime => mk.time,
            Tilt => mk.tilt,
            Loose => mk.loose,
            Cuts => mk.cuts as f64,
            ChopGate => mk.chop_gate,
            Slope => mk.slope,
            From => mk.from as f64,
            To => mk.to as f64,
            Curve => mk.curve,
            _ => self.audio_val(set),
        }
    }

    fn audio_val(&self, set: Set) -> f64 {
        use Set::*;
        let ms = self.qn_ms();
        let a = match &self.clip {
            Clip::Audio(a) => a,
            Clip::Midi(m) => {
                let (a, b) = m.loop_span();
                return if set == LoopA { a } else { b };
            }
            Clip::None => return set.spec().def,
        };
        let env = a.env.or(self.pan.kept).unwrap_or_default();
        match set {
            Gain => (a.gain_db as f64).max(-60.0),
            Pitch => a.pitch,
            Pan => a.pan * 100.0,
            Speed => a.rate,
            Attack => env.a * 1000.0,
            Decay => env.d * 1000.0,
            Sustain => env.s * 100.0,
            Release => env.r * 1000.0,
            FadeIn => a.fade_in * ms,
            FadeOut => a.fade_out * ms,
            XFade => a.xfade * ms,
            LoopA => a.qn0,
            LoopB => a.qn1,
            _ => a.cell.as_ref().and_then(|c| c.src_bpm).unwrap_or(self.bpm),
        }
    }

    /// Pose une valeur. `base` : les notes d'avant le geste, avec leur
    /// chance (un groupe garde ses ecarts) ; vide : celles d'aujourd'hui.
    fn set_val(&mut self, set: Set, v: f64, base: &[(Note, u8)]) {
        use Set::*;
        self.dirty = true;
        match set.fam() {
            Fam::Notes => return self.set_notes(set, v, base),
            Fam::Audio | Fam::Loop | Fam::Tempo => return self.set_audio(set, v),
            Fam::Time => {
                match set {
                    Strength => self.strength = v / 100.0,
                    GridSwing => self.swing = v / 100.0,
                    _ => self.pan.ends = v / 100.0,
                }
                // Ce que Quantize ferait, tant qu'on y est.
                self.pan.hov = Some(TimeOp::Quantize);
                return;
            }
            _ => {}
        }
        if let Some(f) = self.midi_mut().map(|m| &mut m.feel) {
            match set {
                Transpose => f.transpose = v as i32,
                Velocity => f.vel = v as i32,
                Gate => f.gate = v,
                Swing => f.swing = v,
                Human => f.human = v,
                Chance => f.chance = v,
                _ => {}
            }
        }
        if set.fam() != Fam::Make {
            return;
        }
        self.pan.armed = true;
        let mk = &mut self.pan.make;
        match set {
            Invert => mk.invert = v as u32,
            Spread => mk.spread = v as u32,
            Rate => mk.rate = v as usize,
            ArpGate => mk.arp_gate = v,
            Octaves => mk.octaves = v as u32,
            Hits => mk.hits = v as usize,
            Steps => mk.steps = v as usize,
            Rotate => mk.rotate = v as usize,
            StrumTime => mk.time = v,
            Tilt => mk.tilt = v,
            Loose => mk.loose = v,
            Cuts => mk.cuts = v as usize,
            ChopGate => mk.chop_gate = v,
            Slope => mk.slope = v,
            From => mk.from = v as i32,
            To => mk.to = v as i32,
            _ => mk.curve = v,
        }
    }

    /// Les notes choisies, decalees d'autant que leur moyenne.
    fn set_notes(&mut self, set: Set, v: f64, base: &[(Note, u8)]) {
        let now;
        let base = if base.is_empty() {
            now = self.noted();
            &now[..]
        } else {
            base
        };
        if base.is_empty() {
            if set == Set::NoteVel {
                self.last_vel = v as i32;
            }
            return;
        }
        let k = base.len() as f64;
        let was = |f: &dyn Fn(&(Note, u8)) -> f64| base.iter().map(f).sum::<f64>() / k;
        let Clip::Midi(m) = &mut self.clip else {
            return;
        };
        match set {
            Set::NoteVel => {
                let d = v - was(&|x| x.0.vel as f64);
                for (b, _) in base {
                    if let Some(n) = m.roll.get_mut(b.id) {
                        n.vel = (b.vel as f64 + d).round().clamp(1.0, 127.0) as i32;
                    }
                }
                self.last_vel = v as i32;
            }
            Set::NoteLen => {
                let d = v - was(&|x| x.0.len);
                for (b, _) in base {
                    if let Some(n) = m.roll.get_mut(b.id) {
                        n.len = (b.len + d).max(MIN_LEN);
                    }
                }
                self.last_len = v;
            }
            _ => {
                let d = v - was(&|x| x.1 as f64);
                for (b, p) in base {
                    let p = (*p as f64 + d).round().clamp(0.0, 100.0) as u8;
                    m.probs.insert(b.id, p);
                }
            }
        }
    }

    /// Les notes choisies et leur chance.
    fn noted(&self) -> Vec<(Note, u8)> {
        self.midi().map_or_else(Vec::new, |m| {
            let sel = m.roll.notes.iter().filter(|n| n.sel);
            sel.map(|n| (*n, m.prob(n))).collect()
        })
    }

    fn set_audio(&mut self, set: Set, v: f64) {
        use Set::*;
        let ms = self.qn_ms();
        let a = match &mut self.clip {
            Clip::Audio(a) => a,
            Clip::Midi(m) => {
                let len = m.qn1 - m.qn0;
                let (a, b) = m.loop_span();
                let (a, b) = match set {
                    LoopA => (v.clamp(0.0, (b - 0.25).max(0.0)), b),
                    _ => (a, v.clamp((a + 0.25).min(len), len)),
                };
                m.set_loop(a, b);
                return;
            }
            Clip::None => return,
        };
        let len = a.qn1 - a.qn0;
        let mut env = a.env.or(self.pan.kept).unwrap_or_default();
        match set {
            Gain => a.gain_db = v as f32,
            Pitch => a.pitch = v,
            Pan => a.pan = v / 100.0,
            Speed => a.rate = v,
            Attack => env.a = v / 1000.0,
            Decay => env.d = v / 1000.0,
            Sustain => env.s = v / 100.0,
            Release => env.r = v / 1000.0,
            FadeIn => a.fade_in = (v / ms).min(len),
            FadeOut => a.fade_out = (v / ms).min(len),
            XFade => a.xfade = (v / ms).min(len),
            // La region glisse dans son fichier ; sa fin, elle, la rogne.
            LoopA => {
                let src = a.cell.as_ref().map_or(a.qn1, |c| c.src_qn);
                a.qn0 = v.clamp(0.0, (src - len).max(0.0));
                a.qn1 = a.qn0 + len;
            }
            LoopB => {
                let src = a.cell.as_ref().map_or(a.qn1, |c| c.src_qn);
                a.qn1 = v.max(a.qn0 + 0.25).min(src.max(a.qn0 + MIN_LEN));
            }
            _ => {
                if let Some(c) = &mut a.cell {
                    (c.src_bpm, c.bpm_set) = (Some(v), true);
                }
            }
        }
        if set.is_env() {
            a.env = Some(env.clean());
        }
    }

    /// Ce qui s'entend pendant le geste.
    fn live_of(&self, set: Set) -> Vec<Act> {
        let cell = self.is_cell();
        match (set.fam(), &self.clip) {
            (Fam::Tempo | Fam::Time | Fam::Make, _) => Vec::new(),
            (_, Clip::Audio(_)) => vec![Act::AudioLive],
            (Fam::Notes, _) if !self.midi().is_some_and(|m| m.roll.has_sel()) => Vec::new(),
            (_, Clip::Midi(_)) if cell => vec![Act::CellLive],
            _ => Vec::new(),
        }
    }

    /// Ce qui s'ecrit a la fin, en un pas d'annulation.
    fn commit_of(&mut self, set: Set) -> Vec<Act> {
        let cell = self.is_cell();
        let name = set.spec().name;
        let bpm = || self.audio()?.cell.as_ref()?.src_bpm;
        match (set.fam(), &self.clip) {
            (Fam::Tempo, _) => vec![Act::CellBpm(bpm())],
            (Fam::Time | Fam::Make, _) => Vec::new(),
            (Fam::Loop, Clip::Audio(_)) => vec![Act::AudioCommit("Loop")],
            (Fam::Loop, _) => vec![Act::CellCommit("Loop")],
            (_, Clip::Audio(_)) => vec![Act::AudioCommit(name)],
            (Fam::Notes, _) if !self.midi().is_some_and(|m| m.roll.has_sel()) => Vec::new(),
            (Fam::Notes, _) => self.notes_done(name),
            // FEEL d'un item : un apercu, rien ne s'ecrit.
            _ if cell => vec![Act::CellCommit(name)],
            _ => Vec::new(),
        }
    }

    /// Les notes ont change par le panneau : une case s'ecrit entiere.
    pub(crate) fn notes_done(&mut self, label: &'static str) -> Vec<Act> {
        self.dirty = true;
        vec![if self.is_cell() {
            Act::CellCommit(label)
        } else {
            Act::Commit(label)
        }]
    }

    /// Un reglage a rien a regler ici.
    fn dead(&self, set: Set) -> bool {
        self.pan.cols.iter().any(|c| {
            let s = self.section(c);
            s.rows
                .iter()
                .flat_map(|r| &r.cells)
                .any(|c| matches!(c, Cell::Knob(k, _, Lamp::Dead) if *k == set))
        })
    }

    /// Un reglage revient a son defaut.
    fn reset(&mut self, set: Set) -> Vec<Act> {
        if set == Set::Tempo {
            // Chercher le tempo du fichier a nouveau.
            return vec![Act::CellBpm(None)];
        }
        let d = self.spec_of(set).def;
        self.set_val(set, d, &[]);
        self.pan.hov = None;
        let mut v = self.live_of(set);
        v.extend(self.commit_of(set));
        v
    }

    // -----------------------------------------------------------------------
    // La souris
    // -----------------------------------------------------------------------

    /// Le coin bas gauche d'une cible : la, s'ouvre sa liste.
    pub(crate) fn under(&self, h: Hit, x: f32, y: f32) -> (f32, f32) {
        self.rect_of(h).map_or((x, y), |r| (r.0, r.1 + r.3))
    }

    /// Un clic sur le panneau.
    pub(crate) fn pan_down(&mut self, b: Pb, x: f32, y: f32, dbl: bool, m: Mods) -> Vec<Act> {
        self.pan_touch = true;
        let (ux, uy) = self.under(Hit::Pan(b), x, y);
        let def = dbl || m.alt;
        match b {
            Pb::Back => Vec::new(),
            Pb::Rail(s) => {
                self.pick_sec(s);
                self.mark();
                vec![Act::PanelKeep]
            }
            Pb::Pin(s) => {
                self.pin_sec(s);
                self.mark();
                vec![Act::PanelKeep]
            }
            Pb::Seam if dbl => {
                self.seam_reset();
                self.mark();
                vec![Act::PanelKeep]
            }
            Pb::Seam => {
                let w0 = self.seam_w();
                self.drag = Some(Drag::Pan(PanDrag::Seam {
                    x0: x,
                    w0,
                    moved: false,
                }));
                Vec::new()
            }
            Pb::Thumb(j) => {
                let Some(c) = self.pan.cols.get(j as usize) else {
                    return Vec::new();
                };
                let v0 = self.pan.scroll[c.sec as usize];
                self.drag = Some(Drag::Pan(PanDrag::Thumb { j, y0: y, v0 }));
                Vec::new()
            }
            Pb::Knob(set) => {
                if self.dead(set) {
                    return Vec::new();
                }
                if def {
                    return self.reset(set);
                }
                let v0 = self.val(set);
                self.drag = Some(Drag::Pan(PanDrag::Set {
                    set,
                    x0: x,
                    y0: y,
                    v0,
                    fine: m.shift,
                    from: v0,
                    base: if set.fam() == Fam::Notes {
                        self.noted()
                    } else {
                        Vec::new()
                    },
                }));
                Vec::new()
            }
            Pb::Env(pt) | Pb::Wave(pt) => {
                let wave = matches!(b, Pb::Wave(_));
                let set = env_set(pt);
                if def {
                    if pt != EnvPt::Attack && !(wave && self.env_tail().is_some()) {
                        self.set_val(Set::Sustain, Set::Sustain.spec().def, &[]);
                    }
                    return self.reset(set);
                }
                self.env_grab(pt, wave, x, y, m.shift);
                Vec::new()
            }
            Pb::Ramp(pt) => {
                if def {
                    return self.reset(ramp_set(pt));
                }
                self.drag = Some(Drag::Pan(PanDrag::Ramp { pt, fine: None }));
                Vec::new()
            }
            Pb::Color => vec![Act::CellColor { x: ux, y: uy }],
            Pb::Name => vec![Act::CellName { x: ux, y: uy }],
            Pb::Sig => vec![Act::CellSig { x: ux, y: uy }],
            Pb::Lock => {
                self.lock = !self.lock;
                self.mark();
                vec![Act::Lock(self.lock)]
            }
            Pb::Start | Pb::Phase => {
                let on = b == Pb::Phase;
                match &mut self.info {
                    Some(i) if i.phase != on => {
                        i.phase = on;
                        vec![Act::CellCommit("Launch")]
                    }
                    _ => Vec::new(),
                }
            }
            Pb::InScale => {
                let Some(md) = self.midi_mut() else {
                    return Vec::new();
                };
                if md.roll.scale.is_none() && !md.feel.in_scale {
                    return Vec::new();
                }
                md.feel.in_scale = !md.feel.in_scale;
                self.dirty = true;
                if self.is_cell() {
                    vec![Act::CellCommit("In scale")]
                } else {
                    Vec::new()
                }
            }
            Pb::Bake => self.bake(),
            Pb::OctDown => self.shift_notes(-12),
            Pb::SemiDown => self.shift_notes(-1),
            Pb::SemiUp => self.shift_notes(1),
            Pb::OctUp => self.shift_notes(12),
            Pb::Mute | Pb::Split | Pb::Glue | Pb::Delete => self.edit_notes(b),
            Pb::Legato => self.apply_time(TimeOp::Legato),
            Pb::ToGrid => self.apply_time(TimeOp::ToGrid),
            Pb::Shorter => self.apply_time(TimeOp::Shorter),
            Pb::Longer => self.apply_time(TimeOp::Longer),
            Pb::Quantize => self.apply_time(TimeOp::Quantize),
            Pb::Tempo(i) => {
                let Some(c) = self.audio_mut().and_then(|a| a.cell.as_mut()) else {
                    return Vec::new();
                };
                if c.tempo == i {
                    return Vec::new();
                }
                c.tempo = i;
                self.dirty = true;
                vec![Act::CellTempo(i)]
            }
            Pb::BpmHalf | Pb::BpmDouble => {
                let known = |a: &crate::Audio| a.cell.as_ref()?.src_bpm;
                let Some(v) = self.audio().and_then(known) else {
                    return Vec::new();
                };
                let sp = Set::Tempo.spec();
                let v = sp.snap(if b == Pb::BpmHalf { v * 0.5 } else { v * 2.0 });
                self.set_val(Set::Tempo, v, &[]);
                self.commit_of(Set::Tempo)
            }
            Pb::Tool(t) => {
                let p = &mut self.pan;
                p.armed = !(p.armed && p.make.tool == t);
                p.make.tool = t;
                self.dirty = true;
                Vec::new()
            }
            Pb::Dir(i) => {
                let mk = &mut self.pan.make;
                if mk.tool == Tool::Strum {
                    use cp_roll::make::Strum::*;
                    mk.strum = [Down, Up, Alternate][(i as usize).min(2)];
                } else {
                    use ArpMode::*;
                    mk.arp = [Up, Down, UpDown, Random][(i as usize).min(3)];
                }
                self.pan.armed = true;
                self.dirty = true;
                Vec::new()
            }
            Pb::Chord => vec![Act::Pick {
                what: Pick::Make(0),
                x: ux,
                y: uy,
            }],
            Pb::Dice => {
                self.roll_dice();
                Vec::new()
            }
            Pb::Apply => self.apply_make(),
            Pb::Kind(k) => {
                if self.pan.kind == k {
                    return Vec::new();
                }
                self.pan.kind = k;
                self.pan.scroll[Sec::Beats as usize] = 0.0;
                self.mark();
                vec![Act::PanelKeep]
            }
            Pb::Part(i) => {
                // Un groupe seul, encore : tous. Ctrl l'ajoute ou l'enleve.
                let (bit, p) = (1u8 << i.min(3), self.pan.parts);
                let to = match (m.ctrl, p == bit) {
                    (true, _) => p ^ bit,
                    (_, true) => ALL_PARTS,
                    _ => bit,
                };
                self.pan.parts = if to == 0 { ALL_PARTS } else { to };
                Vec::new()
            }
            Pb::Beat(i) => self.apply_beat(i),
            Pb::Power => {
                let kept = self.pan.kept;
                let Some(a) = self.audio_mut() else {
                    return Vec::new();
                };
                // Eteinte, elle se retient : la rallumer la retrouve.
                let old = a.env.take();
                if old.is_none() {
                    a.env = Some(kept.unwrap_or_default());
                }
                self.pan.kept = old.or(kept);
                self.dirty = true;
                vec![Act::AudioLive, Act::AudioCommit("Envelope")]
            }
        }
    }

    fn roll_dice(&mut self) {
        let p = &mut self.pan;
        if p.seed == 0 {
            let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
            p.seed = t.map_or(1, |d| d.as_nanos() as u64);
        }
        // Le de tombe toujours sur autre chose.
        let was = p.make;
        for _ in 0..8 {
            p.seed = p.seed.wrapping_add(1);
            let mut n = p.make;
            n.dice(p.seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
            p.make = n;
            if n != was {
                break;
            }
        }
        p.armed = true;
        self.dirty = true;
    }

    /// Les notes choisies, plus haut ou plus bas.
    fn shift_notes(&mut self, d: i32) -> Vec<Act> {
        let Some(md) = self.midi_mut().filter(|m| m.roll.has_sel()) else {
            return Vec::new();
        };
        if md.roll.transpose(d) == 0 {
            return Vec::new();
        }
        let sel = md.roll.notes.iter().filter(|n| n.sel);
        let top = sel.max_by_key(|n| n.pitch).copied();
        let p = top.map(|n| self.played(&n).pitch);
        self.reveal(Some(true));
        let mut v = self.notes_done("Transpose");
        if let Some(p) = p {
            v.extend(self.audition(p, false));
        }
        v
    }

    fn edit_notes(&mut self, b: Pb) -> Vec<Act> {
        let Some(md) = self.midi_mut().filter(|m| m.roll.has_sel()) else {
            return Vec::new();
        };
        let r = &mut md.roll;
        let (n, label) = match b {
            Pb::Mute => {
                let all = r.notes.iter().filter(|n| n.sel).all(|n| n.mute);
                (r.mute_sel(Some(!all)), "Mute")
            }
            Pb::Glue => {
                // Celles de meme hauteur n'en font qu'une, de la premiere a
                // la derniere.
                let sel: Vec<Note> = r.notes.iter().filter(|n| n.sel).copied().collect();
                let mut kept: Vec<Note> = Vec::new();
                for n in &sel {
                    match kept
                        .iter_mut()
                        .find(|k| (k.chan, k.pitch) == (n.chan, n.pitch))
                    {
                        Some(k) => {
                            k.len = k.end().max(n.end()) - k.qn0;
                            r.delete(n.id);
                        }
                        None => kept.push(*n),
                    }
                }
                for k in &kept {
                    if let Some(n) = r.get_mut(k.id) {
                        n.len = k.len;
                    }
                }
                (sel.len() - kept.len(), "Join notes")
            }
            Pb::Delete => (r.delete_sel(), "Delete notes"),
            _ => {
                // Chaque note en deux moities.
                let sel: Vec<Note> = r.notes.iter().filter(|n| n.sel).copied().collect();
                let mut born = Vec::new();
                for n in sel.iter().filter(|n| n.len >= 2.0 * MIN_LEN) {
                    let half = n.len * 0.5;
                    if let Some(x) = r.get_mut(n.id) {
                        x.len = half;
                    }
                    let id = r.mint();
                    r.notes.push(Note {
                        id,
                        qn0: n.qn0 + half,
                        len: half,
                        ..*n
                    });
                    born.push((id, n.id));
                }
                r.sort();
                self.inherit(&born);
                (born.len(), "Split")
            }
        };
        if n > 0 {
            self.notes_done(label)
        } else {
            Vec::new()
        }
    }

    /// La souris bouge pendant un geste du panneau.
    pub(crate) fn pan_move(&mut self, x: f32, y: f32, m: Mods) -> Vec<Act> {
        let s = self.scale.max(0.5);
        let Some(Drag::Pan(d)) = &self.drag else {
            return Vec::new();
        };
        match d.clone() {
            PanDrag::Seam { x0, w0, moved } => {
                if !moved && (x - x0).abs() < 2.0 {
                    return Vec::new();
                }
                self.seam_to(w0 + (x - x0) / s);
                if let Some(Drag::Pan(PanDrag::Seam { moved, .. })) = &mut self.drag {
                    *moved = true;
                }
                self.mark();
                Vec::new()
            }
            PanDrag::Thumb { j, y0, v0 } => {
                let Some(c) = self.pan.cols.get(j as usize).copied() else {
                    return Vec::new();
                };
                // Une hauteur de colonne de souris fait une hauteur de
                // contenu.
                let bottom = self.section(&c).place(c.h / s, c.tight).1;
                self.pan.scroll[c.sec as usize] = v0 + (y - y0) / c.h.max(1.0) * bottom;
                self.pan_touch = true;
                Vec::new()
            }
            PanDrag::Set {
                set,
                x0,
                y0,
                v0,
                fine,
                base,
                ..
            } => {
                let (mut x0, mut y0, mut v0) = (x0, y0, v0);
                if m.shift != fine {
                    // Maj en plein geste : il repart d'ici, sans saut.
                    (x0, y0, v0) = (x, y, self.val(set));
                }
                if let Some(Drag::Pan(PanDrag::Set {
                    x0: a,
                    y0: b,
                    v0: c,
                    fine: f,
                    ..
                })) = &mut self.drag
                {
                    (*a, *b, *c, *f) = (x0, y0, v0, m.shift);
                }
                let (dx, dy) = (((x - x0) / s) as f64, ((y - y0) / s) as f64);
                let v = self.dragged(set, v0, dx, dy, m.shift);
                if (v - self.val(set)).abs() < 1e-9 {
                    return Vec::new();
                }
                self.set_val(set, v, &base);
                self.live_of(set)
            }
            PanDrag::Env { .. } => self.env_move(x, y, m.shift),
            PanDrag::Ramp { pt, fine } => {
                let set = ramp_set(pt);
                let mk = self.pan.make;
                let now = mk.ramp_at([0.0, 0.5, 1.0][(pt as usize).min(2)]);
                let fine = m.shift.then(|| fine.unwrap_or((y, now)));
                if let Some(Drag::Pan(PanDrag::Ramp { fine: f, .. })) = &mut self.drag {
                    *f = fine;
                }
                let v = self.lane_value(y, 127.0, fine).clamp(1.0, 127.0);
                let v = if pt == 1 {
                    // La courbe qui passe par la souris au milieu.
                    let (a, b) = (mk.from as f64, mk.to as f64);
                    if (b - a).abs() < 1.0 {
                        return Vec::new();
                    }
                    let c = ((v - a) / (b - a)).clamp(0.02, 0.98);
                    -100.0 * (c.ln() / 0.5f64.ln()).ln() / 3f64.ln()
                } else {
                    v
                };
                let v = set.spec().snap(v);
                self.set_val(set, v, &[]);
                Vec::new()
            }
        }
    }

    /// Ou mene un geste de (dx, dy) px sur un reglage parti de `v0`.
    fn dragged(&self, set: Set, v0: f64, dx: f64, dy: f64, fine: bool) -> f64 {
        let sp = self.spec_of(set);
        match set.fam() {
            Fam::Tempo => {
                let k = if fine { 0.05 } else { 0.5 };
                sp.snap(v0 + (dx - dy) * k)
            }
            Fam::Loop => {
                let k = self.beat() * if fine { 0.25 } else { 1.0 };
                (v0 + ((dx - dy) / PER_BEAT).round() * k).clamp(sp.lo, sp.hi)
            }
            _ => {
                // La hauteur, avec Maj : les centiemes.
                let sp = if set == Set::Pitch && fine {
                    sp.with_step(0.01)
                } else {
                    sp
                };
                let t = if fine { TRAVEL_FINE } else { TRAVEL };
                sp.of_n(sp.to_n(v0) - dy / t)
            }
        }
    }

    /// Prend un point de l'enveloppe.
    fn env_grab(&mut self, pt: EnvPt, wave: bool, x: f32, y: f32, fine: bool) {
        let set = env_set(pt);
        let v = self.val(set);
        let t0 = if wave {
            v / 1000.0
        } else {
            self.spec_of(set).to_n(v)
        };
        self.drag = Some(Drag::Pan(PanDrag::Env {
            pt,
            wave,
            x0: x,
            y0: y,
            t0,
            s0: self.val(Set::Sustain),
            fine,
        }));
    }

    fn env_move(&mut self, x: f32, y: f32, shift: bool) -> Vec<Act> {
        if let Some(Drag::Pan(PanDrag::Env { pt, wave, fine, .. })) = &self.drag {
            if *fine != shift {
                let (pt, wave) = (*pt, *wave);
                self.env_grab(pt, wave, x, y, shift);
            }
        }
        let Some(Drag::Pan(PanDrag::Env {
            pt,
            wave,
            x0,
            y0,
            t0,
            s0,
            ..
        })) = self.drag
        else {
            return Vec::new();
        };
        let set = env_set(pt);
        let k = if shift { 0.1 } else { 1.0 };
        let (dx, dy) = ((x - x0) as f64 * k, (y - y0) as f64 * k);
        // La fin se compte depuis le bout ; celle qui deborde, vers dehors.
        let tail = wave && pt == EnvPt::Release && self.env_tail().is_some();
        let back = pt == EnvPt::Release && !tail;
        let (t, up) = if wave {
            let sec = dx / self.lay.ppq.max(1e-3) as f64 * self.qn_ms() / 1000.0;
            // A l'envers, l'enveloppe se lit de droite a gauche.
            let sec = if self.mirrored() != back { -sec } else { sec };
            ((t0 + sec) * 1000.0, self.lay.gh as f64 * 0.46)
        } else {
            let r = self.pan.env_box;
            let share = match pt {
                EnvPt::Attack => 0.27,
                EnvPt::Decay => 0.34,
                EnvPt::Release => -0.27,
            };
            let w = (r.2 - 12.0 * self.scale).max(1.0) as f64;
            let v = self.spec_of(set).of_n(t0 + dx / (share * w));
            (v, (r.3 - 13.0 * self.scale) as f64)
        };
        self.set_val(set, self.spec_of(set).snap(t), &[]);
        if pt != EnvPt::Attack && !tail {
            let v = s0 - dy / up.max(1.0) * 100.0;
            self.set_val(Set::Sustain, Set::Sustain.spec().snap(v), &[]);
        }
        self.live_of(set)
    }

    /// Une case audio jouee a l'envers : son onde reste dans le sens du
    /// fichier, le temps y va de droite a gauche.
    pub(crate) fn mirrored(&self) -> bool {
        self.audio().is_some_and(|a| a.reverse && a.cell.is_some())
    }

    /// Le bouton se leve.
    pub(crate) fn pan_up(&mut self, d: PanDrag) -> Vec<Act> {
        self.pan_touch = true;
        match d {
            PanDrag::Seam { moved: true, .. } => {
                self.mark();
                vec![Act::PanelKeep]
            }
            PanDrag::Seam { .. } | PanDrag::Thumb { .. } | PanDrag::Ramp { .. } => Vec::new(),
            PanDrag::Set { set, from, .. } => {
                if self.pan.hov.take().is_some() {
                    self.dirty = true;
                }
                if (self.val(set) - from).abs() < 1e-9 {
                    return Vec::new();
                }
                self.commit_of(set)
            }
            PanDrag::Env { .. } => vec![Act::AudioCommit("Envelope")],
        }
    }

    /// La molette sur le panneau.
    pub(crate) fn pan_wheel(&mut self, b: Pb, x: f32, y: f32, dy: f32, m: Mods) -> Vec<Act> {
        if dy == 0.0 {
            return Vec::new();
        }
        if let Pb::Knob(set) = b {
            if self.dead(set) {
                return Vec::new();
            }
            let mut out = Vec::new();
            if self.pan.wheel.is_some_and(|w| w.0 != set) {
                out = self.pan_flush();
            }
            // Un pave tactile envoie des miettes de cran.
            let acc = &mut self.pan.crumbs;
            if *acc * dy < 0.0 {
                *acc = 0.0;
            }
            *acc += dy;
            let k = acc.trunc();
            *acc -= k;
            if k == 0.0 {
                return out;
            }
            let (v0, k) = (self.val(set), k as f64);
            let sp = self.spec_of(set);
            let v = match set.fam() {
                Fam::Loop => {
                    let step = self.beat() * if m.shift { 0.25 } else { 1.0 };
                    (v0 + k * step).clamp(sp.lo, sp.hi)
                }
                _ if set == Set::Pitch && m.shift => sp.with_step(0.01).notch(v0, k, true),
                _ => sp.notch(v0, k, m.shift),
            };
            if (v - v0).abs() < 1e-9 {
                return out;
            }
            self.set_val(set, v, &[]);
            self.pan.wheel = Some((set, Instant::now()));
            out.extend(self.live_of(set));
            return out;
        }
        if b == Pb::Chord {
            let n = CHORDS.len();
            let c = self.pan.make.chord;
            self.pan.make.chord = if dy > 0.0 { c + n - 1 } else { c + 1 } % n;
            self.pan.armed = true;
            self.dirty = true;
            return Vec::new();
        }
        // Ailleurs : la section defile (les notes, jamais).
        if let Some(c) = self.pan.cols.iter().find(|c| c.has(x, y)).copied() {
            let at = &mut self.pan.scroll[c.sec as usize];
            *at = (*at - dy * 36.0).max(0.0);
            self.pan_touch = true;
        }
        Vec::new()
    }

    /// Ce que la molette a tourne s'ecrit maintenant (un autre geste
    /// commence, la souris s'en va).
    pub(crate) fn pan_flush(&mut self) -> Vec<Act> {
        self.pan.crumbs = 0.0;
        let Some((set, _)) = self.pan.wheel.take() else {
            return Vec::new();
        };
        if self.pan.hov.take().is_some() {
            self.dirty = true;
        }
        self.commit_of(set)
    }

    /// Le battement : la molette au repos s'ecrit, une coche s'efface.
    pub(crate) fn pan_tick(&mut self, now: Instant) -> Vec<Act> {
        if self
            .pan
            .flash
            .is_some_and(|f| now.saturating_duration_since(f.1) >= FLASH)
        {
            self.pan.flash = None;
            self.pan_touch = true;
        }
        match self.pan.wheel {
            Some((_, t)) if now.saturating_duration_since(t) >= REST => self.pan_flush(),
            _ => Vec::new(),
        }
    }

    /// La souris passe sur une cible : une operation de Time se montre.
    pub(crate) fn pan_hover(&mut self, h: Hit) {
        let op = match h {
            Hit::Pan(Pb::Legato) => Some(TimeOp::Legato),
            Hit::Pan(Pb::ToGrid) => Some(TimeOp::ToGrid),
            Hit::Pan(Pb::Shorter) => Some(TimeOp::Shorter),
            Hit::Pan(Pb::Longer) => Some(TimeOp::Longer),
            Hit::Pan(Pb::Quantize) => Some(TimeOp::Quantize),
            _ if self.pan.wheel.is_some_and(|w| w.0.fam() == Fam::Time) => self.pan.hov,
            _ => None,
        };
        if op != self.pan.hov {
            self.pan.hov = op;
            self.dirty = true;
        }
        let beat = match h {
            Hit::Pan(Pb::Beat(i)) => Some(i),
            _ => None,
        };
        if beat != self.pan.beat {
            self.pan.beat = beat;
            self.dirty = true;
        }
    }

    /// Le curseur de souris sur le panneau.
    pub(crate) fn pan_pointer(&self, b: Pb) -> cp_ui::Pointer {
        use cp_ui::Pointer as P;
        match b {
            Pb::Seam => P::ResizeWE,
            Pb::Knob(s) if matches!(s.fam(), Fam::Loop | Fam::Tempo) => P::ResizeWE,
            Pb::Knob(s) if self.dead(s) => P::Arrow,
            Pb::Knob(_) => P::ResizeNS,
            Pb::Env(_) | Pb::Wave(_) => P::ItemMove,
            Pb::Ramp(_) => P::NoteVel,
            _ => P::Arrow,
        }
    }

    /// L'infobulle d'une cible du panneau.
    pub(crate) fn pan_label(&self, b: Pb) -> Option<String> {
        let cell = self.is_cell();
        let any = self.midi().is_some_and(|m| m.roll.has_sel());
        let what = if any {
            "the selected notes"
        } else {
            "all the notes"
        };
        Some(match b {
            Pb::Back | Pb::Thumb(_) => return None,
            Pb::Rail(s) => s.tip(self.is_audio()).into(),
            Pb::Pin(s) => {
                let two = self.pan.cols.len() == 2 && self.pan.cols[1].sec == s;
                if two {
                    "Unpin"
                } else {
                    "Keep this section beside"
                }
                .into()
            }
            Pb::Seam => "Drag: width \u{00b7} double-click: default".into(),
            Pb::Knob(Set::Tempo) => {
                "Tempo of the file \u{00b7} drag (Shift: fine) \u{00b7} double-click: find it again"
                    .into()
            }
            Pb::Knob(s) => {
                let sp = self.spec_of(s);
                let tip = match s {
                    Set::NoteVel if !any => "How hard the next notes hit",
                    Set::LoopA if self.audio().is_some() => "Where it starts in the file",
                    Set::LoopB if self.audio().is_some() => "Where it ends in the file",
                    _ => sp.tip,
                };
                if matches!(s, Set::LoopA | Set::LoopB) {
                    return Some(format!("{tip} \u{00b7} drag (Shift: fine)"));
                }
                let (v, d) = (s.text(self.val(s), false), s.text(sp.def, false));
                format!("{tip} \u{00b7} {v}\nDouble-click: {d}")
            }
            Pb::Color => "Colour of the clip".into(),
            Pb::Name => "Rename".into(),
            Pb::Lock => if self.lock {
                "The editor stays on this clip"
            } else {
                "Keep this clip open, even if you pick another one"
            }
            .into(),
            Pb::Start => "Starts from its beginning".into(),
            Pb::Phase => "Starts in place, as if it had always been running".into(),
            Pb::Sig => "Time signature of the clip".into(),
            Pb::InScale => match self.scale_of() {
                Some(s) => format!("Keep every note in {}", s.name()),
                None => "Pick a scale in the top bar first".into(),
            },
            Pb::Bake => if cell {
                "Write it into the notes, and reset the knobs"
            } else {
                "Write it into the notes (until then, only a preview)"
            }
            .into(),
            Pb::OctDown => "An octave down".into(),
            Pb::SemiDown => "A semitone down".into(),
            Pb::SemiUp => "A semitone up".into(),
            Pb::OctUp => "An octave up".into(),
            Pb::Mute => "Mute".into(),
            Pb::Split => "Cut in two".into(),
            Pb::Glue => "Join notes of the same pitch".into(),
            Pb::Delete => "Delete".into(),
            Pb::Legato => format!("Hold until the next note \u{00b7} {what}"),
            Pb::ToGrid => format!("As long as the grid \u{00b7} {what}"),
            Pb::Shorter => format!("Half as long \u{00b7} {what}"),
            Pb::Longer => format!("Twice as long \u{00b7} {what}"),
            Pb::Quantize => format!("Snap to the grid (Q) \u{00b7} {what}"),
            Pb::Tempo(0) => "Follow the tempo like a tape: the pitch moves".into(),
            Pb::Tempo(1) => "Follow the tempo, same pitch".into(),
            Pb::Tempo(_) => "Do not follow the tempo".into(),
            Pb::BpmHalf => "Half the tempo".into(),
            Pb::BpmDouble => "Twice the tempo".into(),
            Pb::Tool(t) => {
                let on = self.pan.armed && self.pan.make.tool == t;
                let more = if on { " (click again: cancel)" } else { "" };
                format!("{} \u{00b7} {what}{more}", icons::tool_tip(t))
            }
            Pb::Dir(i) => {
                let i = i as usize;
                if self.pan.make.tool == Tool::Strum {
                    ["Low to high", "High to low", "One way, then the other"].get(i)?
                } else {
                    ["Up", "Down", "Up and down", "Random"].get(i)?
                }
                .to_string()
            }
            Pb::Chord => "Which chord, on the lowest note".into(),
            Pb::Dice => "Roll the dice".into(),
            Pb::Apply => if self.make_on() {
                "Write the dashed notes"
            } else {
                "Pick a tool first"
            }
            .into(),
            Pb::Kind(k) => match KINDS.get(k as usize)? {
                &"Fills" => "Fills, for the last bar".into(),
                n => format!("{n} beats"),
            },
            Pb::Part(i) => {
                let bit = 1u8 << i.min(3);
                let name = PARTS[i.min(3) as usize].to_lowercase();
                if self.pan.parts == bit {
                    "Place every sound".into()
                } else {
                    format!("Place only the {name} \u{00b7} Ctrl + click: one more, one less")
                }
            }
            Pb::Beat(i) => {
                let b = BEATS.get(i as usize)?;
                let on = match (b.is_fill(), self.range.is_some()) {
                    (true, _) => "on the last bar",
                    (_, true) => "on the range",
                    _ => "on the whole clip",
                };
                let tempo = if b.is_fill() {
                    String::new()
                } else {
                    format!(" \u{00b7} {}\u{2013}{} BPM", b.bpm.0, b.bpm.1)
                };
                format!("{}{tempo}\nClick: place it {on}", b.name)
            }
            Pb::Ramp(1) => "Bend the ramp".into(),
            Pb::Ramp(_) => format!("Force {:.0}", self.val(ramp_set_of(b))),
            Pb::Power => if self.audio().is_some_and(|a| a.env.is_some()) {
                "Turn the envelope off"
            } else {
                "Turn the envelope on"
            }
            .into(),
            Pb::Env(p) | Pb::Wave(p) => match p {
                EnvPt::Attack => "Attack \u{00b7} drag sideways",
                EnvPt::Decay => "Decay and sustain",
                // Une boucle tient : la fin ne sonne qu'apres le stop.
                EnvPt::Release if self.env_tail().is_some() => "Release \u{00b7} after the stop",
                EnvPt::Release => "Release and sustain",
            }
            .into(),
        })
    }
}

/// Le temps que regle un point de l'enveloppe.
fn env_set(p: EnvPt) -> Set {
    match p {
        EnvPt::Attack => Set::Attack,
        EnvPt::Decay => Set::Decay,
        EnvPt::Release => Set::Release,
    }
}

fn ramp_set(p: u8) -> Set {
    [Set::From, Set::Curve, Set::To][(p as usize).min(2)]
}

fn ramp_set_of(b: Pb) -> Set {
    match b {
        Pb::Ramp(p) => ramp_set(p),
        _ => Set::From,
    }
}
