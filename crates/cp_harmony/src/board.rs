//! Ce qui se garde : tout ce qui a ete joue (Played), les idees (des suites
//! d'accords avec leurs durees, et la melodie si elles en viennent), et le
//! morceau (des sections qui renvoient a une idee : changer A change tous
//! les A). Le texte que le projet garde.

use crate::brain::Hint;
use crate::melody::MelNote;
use crate::theory::{Chord, Func, Key};

/// Un accord joue.
#[derive(Clone, Debug, PartialEq)]
pub struct Played {
    pub id: u32,
    pub chord: Chord,
    /// La tonalite ou l'on etait apres lui.
    pub ctx: Key,
    /// Le role qu'il avait en arrivant.
    pub hint: Option<Hint>,
    /// Sa couleur.
    pub tk: Key,
    pub func: Func,
    /// Son role, pour l'infobulle.
    pub label: String,
    /// Le doigte joue.
    pub frets: Option<[i8; 6]>,
}

/// Un accord d'une idee, avec sa duree.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub id: u32,
    pub chord: Chord,
    /// Sa duree en temps (4 = une mesure).
    pub beats: u8,
    pub tk: Key,
    pub func: Func,
    pub label: String,
    /// Ou l'on sera apres lui (pour repartir de lui sur la carte).
    pub after: Option<Key>,
    pub hint: Option<Hint>,
}

impl Step {
    /// Un accord joue, garde pour `beats` temps.
    pub fn of_played(p: &Played, beats: u8) -> Step {
        Step {
            id: 0,
            chord: p.chord,
            beats,
            tk: p.tk,
            func: p.func,
            label: p.label.clone(),
            after: Some(p.ctx),
            hint: p.hint.clone(),
        }
    }
}

/// Une idee gardee.
#[derive(Clone, Debug, PartialEq)]
pub struct Idea {
    pub id: u32,
    /// A, B, C…
    pub letter: char,
    pub name: String,
    pub steps: Vec<Step>,
    /// La melodie qu'elle harmonise (vide : aucune), en temps depuis son
    /// debut.
    pub melody: Vec<MelNote>,
}

impl Idea {
    pub fn beats(&self) -> u32 {
        self.steps.iter().map(|s| u32::from(s.beats)).sum()
    }
}

/// Une section du morceau.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Section {
    pub idea: u32,
}

/// Tout ce qui se garde.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Board {
    pub played: Vec<Played>,
    pub ideas: Vec<Idea>,
    pub song: Vec<Section>,
    /// La lettre de la prochaine idee (0 = A).
    pub letter: u8,
    /// Le prochain numero.
    pub next: u32,
}

/// Le plus long que Played garde.
pub const PLAYED_MAX: usize = 400;

impl Board {
    fn id(&mut self) -> u32 {
        self.next += 1;
        self.next
    }

    pub fn idea(&self, id: u32) -> Option<&Idea> {
        self.ideas.iter().find(|i| i.id == id)
    }

    pub fn idea_mut(&mut self, id: u32) -> Option<&mut Idea> {
        self.ideas.iter_mut().find(|i| i.id == id)
    }

    /// Un accord joue s'ajoute ; rend son numero.
    pub fn play(&mut self, mut p: Played) -> u32 {
        p.id = self.id();
        let id = p.id;
        self.played.push(p);
        if self.played.len() > PLAYED_MAX {
            let n = self.played.len() - PLAYED_MAX;
            self.played.drain(..n);
        }
        id
    }

    /// Une idee neuve (sa lettre suit) ; rend son numero.
    pub fn new_idea(&mut self, steps: Vec<Step>, name: &str, melody: Vec<MelNote>) -> u32 {
        let id = self.id();
        let letter = char::from(b'A' + self.letter % 26);
        self.letter = self.letter.wrapping_add(1);
        let steps = steps
            .into_iter()
            .map(|mut s| {
                s.id = self.id();
                s
            })
            .collect();
        self.ideas.push(Idea {
            id,
            letter,
            name: if name.is_empty() {
                "Idea".into()
            } else {
                name.into()
            },
            steps,
            melody,
        });
        id
    }

    /// Les accords joues `ids` (dans leur ordre ; aucun : les quatre
    /// derniers) deviennent une idee, une mesure chacun.
    pub fn keep(&mut self, ids: &[u32]) -> Option<u32> {
        let chosen: Vec<Step> = if ids.is_empty() {
            let n = self.played.len().saturating_sub(4);
            self.played[n..]
                .iter()
                .map(|p| Step::of_played(p, 4))
                .collect()
        } else {
            self.played
                .iter()
                .filter(|p| ids.contains(&p.id))
                .map(|p| Step::of_played(p, 4))
                .collect()
        };
        if chosen.is_empty() {
            return None;
        }
        Some(self.new_idea(chosen, "Idea", Vec::new()))
    }

    /// Des accords poses dans une idee a `idx` (copies : numeros neufs).
    pub fn insert(&mut self, idea: u32, idx: usize, steps: Vec<Step>) -> bool {
        let mut fresh = Vec::with_capacity(steps.len());
        for mut s in steps {
            s.id = self.id();
            fresh.push(s);
        }
        let Some(i) = self.idea_mut(idea) else {
            return false;
        };
        let idx = idx.min(i.steps.len());
        i.steps.splice(idx..idx, fresh);
        true
    }

    /// L'accord `step` d'une idee prend la place d'un autre (il garde sa
    /// duree).
    pub fn replace(&mut self, idea: u32, step: u32, mut with: Step) -> bool {
        with.id = self.id();
        let Some(i) = self.idea_mut(idea) else {
            return false;
        };
        let Some(s) = i.steps.iter_mut().find(|s| s.id == step) else {
            return false;
        };
        with.beats = s.beats;
        *s = with;
        true
    }

    /// Deux accords d'une idee s'echangent.
    pub fn swap(&mut self, idea: u32, a: u32, b: u32) -> bool {
        let Some(i) = self.idea_mut(idea) else {
            return false;
        };
        let (Some(x), Some(y)) = (
            i.steps.iter().position(|s| s.id == a),
            i.steps.iter().position(|s| s.id == b),
        ) else {
            return false;
        };
        i.steps.swap(x, y);
        true
    }

    /// Retire des accords d'une idee ; rend ceux retires (dans leur ordre).
    pub fn take_steps(&mut self, idea: u32, ids: &[u32]) -> Vec<Step> {
        let Some(i) = self.idea_mut(idea) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        i.steps.retain(|s| {
            if ids.contains(&s.id) {
                out.push(s.clone());
                false
            } else {
                true
            }
        });
        out
    }

    /// Deplace des accords (d'une idee a une autre, ou dans la meme) :
    /// `idx` compte dans l'idee d'arrivee AVANT le retrait.
    pub fn move_steps(&mut self, from: u32, ids: &[u32], to: u32, idx: usize) -> bool {
        if self.idea(to).is_none() {
            return false;
        }
        let mut idx = idx;
        if from == to {
            if let Some(i) = self.idea(to) {
                idx -= i
                    .steps
                    .iter()
                    .take(idx)
                    .filter(|s| ids.contains(&s.id))
                    .count();
            }
        }
        let moved = self.take_steps(from, ids);
        if moved.is_empty() {
            return false;
        }
        let Some(i) = self.idea_mut(to) else {
            return false;
        };
        let idx = idx.min(i.steps.len());
        i.steps.splice(idx..idx, moved);
        true
    }

    /// La duree de quelques accords d'une idee.
    pub fn set_beats(&mut self, idea: u32, ids: &[u32], beats: u8) -> bool {
        let Some(i) = self.idea_mut(idea) else {
            return false;
        };
        let mut any = false;
        for s in i.steps.iter_mut().filter(|s| ids.contains(&s.id)) {
            s.beats = beats.clamp(1, 32);
            any = true;
        }
        any
    }

    pub fn remove_played(&mut self, ids: &[u32]) -> bool {
        let n = self.played.len();
        self.played.retain(|p| !ids.contains(&p.id));
        self.played.len() != n
    }

    pub fn rename(&mut self, idea: u32, name: &str) -> bool {
        let name: String = name.trim().chars().take(24).collect();
        match self.idea_mut(idea) {
            Some(i) if !name.is_empty() && i.name != name => {
                i.name = name;
                true
            }
            _ => false,
        }
    }

    /// Une copie de l'idee, juste apres elle ; rend son numero.
    pub fn dup_idea(&mut self, idea: u32) -> Option<u32> {
        let src = self.idea(idea)?.clone();
        let at = self.ideas.iter().position(|i| i.id == idea)? + 1;
        let id = self.new_idea(src.steps, &src.name, src.melody);
        let new = self.ideas.pop()?;
        self.ideas.insert(at, new);
        Some(id)
    }

    /// Une idee disparait, et ses sections avec elle.
    pub fn delete_idea(&mut self, idea: u32) -> bool {
        let n = self.ideas.len();
        self.ideas.retain(|i| i.id != idea);
        self.song.retain(|s| s.idea != idea);
        self.ideas.len() != n
    }

    /// L'idee a l'index `from` va a `to` (compte avant le retrait).
    pub fn move_idea(&mut self, from: usize, to: usize) -> bool {
        if from >= self.ideas.len() {
            return false;
        }
        let i = self.ideas.remove(from);
        let to = if to > from { to - 1 } else { to };
        self.ideas.insert(to.min(self.ideas.len()), i);
        true
    }

    pub fn add_section(&mut self, idea: u32, idx: usize) -> bool {
        if self.idea(idea).is_none() {
            return false;
        }
        let idx = idx.min(self.song.len());
        self.song.insert(idx, Section { idea });
        true
    }

    /// Une section deplacee (ou copiee) a `to` (compte avant le retrait).
    pub fn move_section(&mut self, from: usize, to: usize, copy: bool) -> bool {
        let Some(&s) = self.song.get(from) else {
            return false;
        };
        if copy {
            self.song.insert(to.min(self.song.len()), s);
        } else {
            self.song.remove(from);
            let to = if to > from { to - 1 } else { to };
            self.song.insert(to.min(self.song.len()), s);
        }
        true
    }

    pub fn remove_section(&mut self, i: usize) -> bool {
        if i < self.song.len() {
            self.song.remove(i);
            true
        } else {
            false
        }
    }

    /// Tout s'efface, sauf le dernier accord joue (on reste ou l'on est).
    pub fn clear(&mut self) {
        let n = self.played.len().saturating_sub(1);
        self.played.drain(..n);
        self.ideas.clear();
        self.song.clear();
        self.letter = 0;
    }

    /// Les accords du morceau, dans l'ordre : (section, accord).
    pub fn song_steps(&self) -> Vec<(usize, &Step)> {
        let mut out = Vec::new();
        for (k, s) in self.song.iter().enumerate() {
            if let Some(i) = self.idea(s.idea) {
                for st in &i.steps {
                    out.push((k, st));
                }
            }
        }
        out
    }

    // -----------------------------------------------------------------------
    // Le texte du projet
    // -----------------------------------------------------------------------

    /// Une ligne par chose, champs separes par des tabulations.
    pub fn to_text(&self) -> String {
        let mut s = format!("cph\t1\t{}\t{}\n", self.next, self.letter);
        let hint = |h: &Option<Hint>| match h {
            Some(h) => format!("{}\t{}", h.key.to_text(), esc(&h.role)),
            None => "-\t-".into(),
        };
        for p in &self.played {
            let frets = p.frets.map_or("-".to_string(), |f| {
                f.iter()
                    .map(|x| x.to_string())
                    .collect::<Vec<_>>()
                    .join(",")
            });
            s += &format!(
                "P\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
                p.id,
                p.chord.to_text(),
                p.ctx.to_text(),
                hint(&p.hint),
                p.tk.to_text(),
                p.func.ch(),
                frets,
                esc(&p.label)
            );
        }
        for i in &self.ideas {
            s += &format!("I\t{}\t{}\t{}\n", i.id, i.letter, esc(&i.name));
            for st in &i.steps {
                s += &format!(
                    "S\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
                    st.id,
                    st.chord.to_text(),
                    st.beats,
                    st.tk.to_text(),
                    st.func.ch(),
                    st.after.map_or("-".to_string(), |k| k.to_text()),
                    hint(&st.hint),
                    esc(&st.label)
                );
            }
            for n in &i.melody {
                s += &format!("M\t{}\t{}\t{}\n", n.p, n.s, n.d);
            }
        }
        for sec in &self.song {
            s += &format!("G\t{}\n", sec.idea);
        }
        s
    }

    /// Relit le texte ; ce qui ne se lit pas est saute.
    pub fn from_text(text: &str) -> Option<Board> {
        let mut lines = text.lines();
        let head: Vec<&str> = lines.next()?.split('\t').collect();
        if head.first() != Some(&"cph") {
            return None;
        }
        let mut b = Board {
            next: head.get(2).and_then(|v| v.parse().ok()).unwrap_or(0),
            letter: head.get(3).and_then(|v| v.parse().ok()).unwrap_or(0),
            ..Board::default()
        };
        let hint = |k: &str, r: &str| {
            Key::from_text(k).map(|key| Hint {
                key,
                role: unesc(r),
            })
        };
        for l in lines {
            let f: Vec<&str> = l.split('\t').collect();
            let g = |i: usize| f.get(i).copied().unwrap_or("");
            match g(0) {
                "P" => {
                    let (Ok(id), Some(chord), Some(ctx), Some(tk)) = (
                        g(1).parse(),
                        Chord::from_text(g(2)),
                        Key::from_text(g(3)),
                        Key::from_text(g(6)),
                    ) else {
                        continue;
                    };
                    let frets = {
                        let v: Vec<i8> = g(8).split(',').filter_map(|x| x.parse().ok()).collect();
                        <[i8; 6]>::try_from(v).ok()
                    };
                    b.played.push(Played {
                        id,
                        chord,
                        ctx,
                        hint: hint(g(4), g(5)),
                        tk,
                        func: Func::from_ch(g(7).chars().next().unwrap_or('T')),
                        label: unesc(g(9)),
                        frets,
                    });
                }
                "I" => {
                    let Ok(id) = g(1).parse() else { continue };
                    b.ideas.push(Idea {
                        id,
                        letter: g(2).chars().next().unwrap_or('A'),
                        name: unesc(g(3)),
                        steps: Vec::new(),
                        melody: Vec::new(),
                    });
                }
                "S" => {
                    let (Ok(id), Some(chord), Ok(beats), Some(tk)) = (
                        g(1).parse(),
                        Chord::from_text(g(2)),
                        g(3).parse::<u8>(),
                        Key::from_text(g(4)),
                    ) else {
                        continue;
                    };
                    if let Some(i) = b.ideas.last_mut() {
                        i.steps.push(Step {
                            id,
                            chord,
                            beats: beats.clamp(1, 32),
                            tk,
                            func: Func::from_ch(g(5).chars().next().unwrap_or('T')),
                            after: Key::from_text(g(6)),
                            hint: hint(g(7), g(8)),
                            label: unesc(g(9)),
                        });
                    }
                }
                "M" => {
                    let (Ok(p), Ok(s), Ok(d)) = (g(1).parse(), g(2).parse(), g(3).parse()) else {
                        continue;
                    };
                    if let Some(i) = b.ideas.last_mut() {
                        i.melody.push(MelNote { p, s, d });
                    }
                }
                "G" => {
                    if let Ok(idea) = g(1).parse() {
                        b.song.push(Section { idea });
                    }
                }
                _ => {}
            }
        }
        let max = b
            .played
            .iter()
            .map(|p| p.id)
            .chain(b.ideas.iter().map(|i| i.id))
            .chain(b.ideas.iter().flat_map(|i| i.steps.iter().map(|s| s.id)))
            .max()
            .unwrap_or(0);
        b.next = b.next.max(max);
        let ideas: Vec<u32> = b.ideas.iter().map(|i| i.id).collect();
        b.song.retain(|s| ideas.contains(&s.idea));
        Some(b)
    }
}

fn esc(s: &str) -> String {
    s.replace('%', "%25")
        .replace('\t', "%09")
        .replace('\n', "%0A")
        .replace('\r', "")
}

fn unesc(s: &str) -> String {
    s.replace("%0A", "\n")
        .replace("%09", "\t")
        .replace("%25", "%")
}
