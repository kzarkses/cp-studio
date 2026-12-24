//! L'annulation d'une case de la Session dans l'editeur, pure.
//!
//! Une case vit dans la Session, pas dans l'annulation de REAPER : son
//! histoire est ici. Un pas par geste, et un pas aussi pour ce qui la change
//! ailleurs pendant qu'elle est ouverte (la passe d'un overdub, une prise,
//! sa longueur reglee dans la Session).
//!
//! L'histoire suit le CLIP (son numero), pas sa place : ouvrir une autre
//! case puis revenir la garde, une scene renumerotee aussi.

use cp_session::{Clip, Kind};

/// Ce que l'editeur change d'une case : tout ce qu'un pas doit rendre.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CellState {
    name: String,
    color: Option<u8>,
    kind: Kind,
    bars: f64,
    loop_a: f64,
    loop_b: f64,
    sig: Option<(u32, u32)>,
    phase_lock: bool,
    phase: f64,
    once: bool,
    feel: cp_editview::cp_roll::feel::Feel,
    scale: Option<cp_editview::cp_roll::Scale>,
}

impl CellState {
    pub fn of(c: &Clip) -> CellState {
        CellState {
            name: c.name.clone(),
            color: c.color,
            kind: c.kind.clone(),
            bars: c.bars,
            loop_a: c.loop_a,
            loop_b: c.loop_b,
            sig: c.sig,
            phase_lock: c.phase_lock,
            phase: c.phase,
            once: c.once,
            feel: c.feel,
            scale: c.scale,
        }
    }

    /// Une case vide de cette longueur (celle d'une prise qui part).
    pub fn empty(bars: f64) -> CellState {
        CellState::of(&Clip::midi(0, bars, Vec::new()))
    }

    /// Remet le clip dans cet etat (il garde son numero).
    pub fn put(&self, c: &mut Clip) {
        c.name = self.name.clone();
        c.color = self.color;
        c.kind = self.kind.clone();
        c.bars = self.bars;
        c.loop_a = self.loop_a;
        c.loop_b = self.loop_b;
        c.sig = self.sig;
        c.phase_lock = self.phase_lock;
        c.phase = self.phase;
        c.once = self.once;
        c.feel = self.feel;
        c.scale = self.scale;
    }
}

/// Les pas gardes par case, et les cases dont on garde l'histoire.
const STEPS: usize = 200;
const CELLS: usize = 32;

/// L'histoire d'un clip.
#[derive(Debug)]
struct Line {
    /// Le numero du clip (0 : une case encore vide, une prise y vient).
    id: u64,
    now: CellState,
    undo: Vec<CellState>,
    redo: Vec<CellState>,
}

impl Line {
    fn step(&mut self, state: CellState) {
        if self.now == state {
            return;
        }
        self.undo.push(std::mem::replace(&mut self.now, state));
        if self.undo.len() > STEPS {
            self.undo.remove(0);
        }
        self.redo.clear();
    }
}

/// L'histoire des cases ouvertes ; la derniere est celle de l'editeur.
#[derive(Debug, Default)]
pub(crate) struct CellHist {
    lines: Vec<Line>,
}

impl CellHist {
    /// Une case s'ouvre. Rouverte, elle retrouve son histoire ; changee
    /// entre-temps, ce changement est un pas.
    pub fn open(&mut self, id: u64, state: CellState) {
        self.lines.retain(|l| l.id != 0);
        match self.lines.iter().position(|l| l.id == id && id != 0) {
            Some(k) => {
                let mut l = self.lines.remove(k);
                l.step(state);
                self.lines.push(l);
            }
            None => {
                if self.lines.len() >= CELLS {
                    self.lines.remove(0);
                }
                self.lines.push(Line {
                    id,
                    now: state,
                    undo: Vec::new(),
                    redo: Vec::new(),
                });
            }
        }
    }

    /// Une prise s'est posee dans la case ouverte : un autre clip, la meme
    /// histoire (Ctrl+Z rend ce qu'elle a remplace).
    pub fn landed(&mut self, id: u64, state: CellState) {
        match self.lines.last_mut() {
            Some(l) => {
                l.id = id;
                l.step(state);
            }
            None => self.open(id, state),
        }
    }

    /// Ce que la case ouverte contient maintenant : un pas si elle a change.
    /// Un autre clip a sa place (deplace la) a sa propre histoire.
    pub fn follow(&mut self, id: u64, state: CellState) {
        match self.lines.last_mut() {
            Some(l) if l.id == id => l.step(state),
            _ => self.open(id, state),
        }
    }

    /// Le numero du clip ouvert (0 : une case encore vide, ou rien).
    pub fn id(&self) -> u64 {
        self.lines.last().map_or(0, |l| l.id)
    }

    /// Le clip ouvert a son dernier pas : ce qu'il etait avant le geste en
    /// cours.
    pub fn now(&self, id: u64) -> Option<&CellState> {
        self.lines.last().filter(|l| l.id == id).map(|l| &l.now)
    }

    /// La case ouverte telle que l'histoire la connait.
    pub fn is_now(&self, id: u64, c: &Clip) -> bool {
        self.lines
            .last()
            .is_some_and(|l| l.id == id && l.now == CellState::of(c))
    }

    pub fn undo(&mut self) -> Option<CellState> {
        let l = self.lines.last_mut()?;
        let s = l.undo.pop()?;
        l.redo.push(std::mem::replace(&mut l.now, s.clone()));
        Some(s)
    }

    pub fn redo(&mut self) -> Option<CellState> {
        let l = self.lines.last_mut()?;
        let s = l.redo.pop()?;
        l.undo.push(std::mem::replace(&mut l.now, s.clone()));
        Some(s)
    }

    /// Un autre projet : ses numeros de clips ne sont pas les notres.
    pub fn clear(&mut self) {
        self.lines.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cp_session::Note;

    fn note(start: f64, pitch: u8) -> Note {
        Note {
            start,
            len: 0.25,
            pitch,
            vel: 100,
            chan: 0,
            prob: 100,
            mute: false,
        }
    }

    fn notes(c: &mut Clip) -> &mut Vec<Note> {
        match &mut c.kind {
            Kind::Midi(n) => n,
            Kind::Audio(_) => unreachable!(),
        }
    }

    /// Chaque geste de l'editeur a son pas, la longueur et la boucle
    /// comprises, et l'aller-retour est exact.
    #[test]
    fn chaque_geste_s_annule_et_se_refait() {
        let mut c = Clip::midi(9, 2.0, vec![note(0.0, 60), note(1.0, 64)]);
        let mut h = CellHist::default();
        h.open(c.id, CellState::of(&c));
        let mut seen = vec![c.clone()];
        let gestes: [fn(&mut Clip); 6] = [
            |c| notes(c).push(note(2.0, 67)),
            |c| notes(c)[0].vel = 40,
            |c| notes(c)[1].prob = 50,
            |c| c.bars = 4.0,
            |c| {
                c.loop_a = 4.0;
                c.loop_b = 16.0;
            },
            |c| notes(c).clear(),
        ];
        for g in gestes {
            g(&mut c);
            h.follow(c.id, CellState::of(&c));
            seen.push(c.clone());
        }
        for want in seen.iter().rev().skip(1) {
            h.undo().unwrap().put(&mut c);
            assert_eq!(c, *want);
            // La vue relit la case annulee : ce n'est pas un geste.
            h.follow(c.id, CellState::of(&c));
        }
        assert!(h.undo().is_none());
        for want in &seen[1..] {
            h.redo().unwrap().put(&mut c);
            assert_eq!(c, *want);
        }
        assert!(h.redo().is_none());
    }

    #[test]
    fn revenir_sur_une_case_retrouve_son_annulation() {
        let mut a = Clip::midi(1, 1.0, vec![note(0.0, 60)]);
        let b = Clip::midi(2, 1.0, Vec::new());
        let mut h = CellHist::default();
        h.open(1, CellState::of(&a));
        let was = a.clone();
        notes(&mut a).push(note(0.5, 62));
        h.follow(1, CellState::of(&a));
        h.open(2, CellState::of(&b));
        assert!(h.undo().is_none(), "l'autre case n'a pas de pas");
        h.open(1, CellState::of(&a));
        h.undo().unwrap().put(&mut a);
        assert_eq!(a, was);
        // Changee dans la Session pendant qu'elle etait fermee : un pas.
        h.open(2, CellState::of(&b));
        a.bars = 8.0;
        h.open(1, CellState::of(&a));
        h.undo().unwrap().put(&mut a);
        assert_eq!(a, was);
    }

    /// La passe d'un overdub, puis une prise : Ctrl+Z les retire.
    #[test]
    fn une_prise_se_retire() {
        let mut c = Clip::midi(5, 1.0, vec![note(0.0, 60)]);
        let mut h = CellHist::default();
        h.open(5, CellState::of(&c));
        let was = CellState::of(&c);
        notes(&mut c).push(note(0.5, 72));
        h.follow(5, CellState::of(&c));
        assert_eq!(h.undo(), Some(was.clone()));
        was.put(&mut c);
        // La prise remplace le clip (un autre numero).
        let take = Clip::midi(6, 4.0, vec![note(0.0, 40)]);
        h.landed(6, CellState::of(&take));
        assert_eq!(h.undo(), Some(was));
        assert_eq!(h.redo(), Some(CellState::of(&take)));
        // Dans une case vide : elle redevient vide.
        h.open(0, CellState::empty(4.0));
        h.landed(7, CellState::of(&take));
        assert_eq!(h.undo(), Some(CellState::empty(4.0)));
    }

    /// Un autre clip glisse a la place de celui qu'on edite : l'annulation
    /// de l'un ne s'ecrit jamais dans l'autre.
    #[test]
    fn un_autre_clip_a_sa_place_a_son_histoire() {
        let mut a = Clip::midi(1, 1.0, vec![note(0.0, 60)]);
        let b = Clip::midi(2, 1.0, vec![note(0.0, 30)]);
        let mut h = CellHist::default();
        h.open(1, CellState::of(&a));
        notes(&mut a).push(note(0.5, 62));
        h.follow(1, CellState::of(&a));
        assert!(!h.is_now(2, &b));
        h.follow(2, CellState::of(&b));
        assert!(h.is_now(2, &b) && h.undo().is_none());
    }
}
