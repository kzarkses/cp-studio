//! LA LIGNE CHORDS du sequenceur (la maquette `SeqChords`, validee le
//! 2026-12-23) : une bande d'accords au-dessus des voies, chacun large comme
//! sa duree, dans la couleur que Harmony lui donne ; dessous, en petit, ce
//! que la boucle joue sous lui.
//!
//! - Un clic sur un accord ouvre son menu : les sept de la gamme en trois
//!   qualites, cinq de dehors, un champ ou l'ecrire, ses renversements.
//! - RIEN NE CHANGE SANS UN CLIC (2026-12-24, « rien que de survoler un
//!   accord ca le lance ») : survoler ne montre rien ailleurs ; tant que ca
//!   joue, la voie PITCH reste sur l'accord qu'on entend, quel que soit celui
//!   qu'on regle ; un accord tire ne s'ecrit qu'au lacher, Echap le rend.
//! - Tirer deplace, Ctrl + tirer copie, Alt + clic retire, le bord regle la
//!   duree (au temps ; Maj : au seizieme), le clic droit ouvre ses verbes.
//! - Key, Tones, Shift : comment la boucle suit (`cp_fxc::chords::Follow`).
//! - Harmony : six suites pour cette boucle, une par humeur.
//!
//! La vue ecrit la suite entiere (`Act::Chords`) ; rien ne sonne ici, la
//! boucle seule joue.

use cp_fxc::chords::{self, Chord, Follow, Key, Mood, Prog, SEV, SUS4, TRI};
use cp_fxc::seqclip::{self, NPV, Pattern, at};
use cp_gfx::text::{Align, TextCache};
use cp_gfx::{Canvas, Color, Path, rgb};
use cp_ui::paint::{Corners, rline, rrect, rrect_c};
use cp_ui::textfield::Edit;
use cp_ui::{Button, Icon, IconCache, Mods, TextField, Tokens, vk};

use crate::build::{B, F, Look};
use crate::draw::put;
use crate::panels::{Tonal, jround, lane_base};
use crate::{Act, Ctl, Data, Drag, Js, R, View};

/// Un controle de la ligne CHORDS ou de ses fenetres (`Ctl::Chord`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum C {
    /// La boucle suit la suite, ou non.
    On,
    Cell(u8),
    /// Le bord droit d'un accord : sa duree.
    Edge(u8),
    Add,
    Follow(u8),
    /// Le bouton Harmony.
    Harmony,
    /// Le de de la ligne (le module tire).
    Roll,
    /// La fenetre ouverte (elle garde la souris).
    Card,
    /// Une case du menu d'un accord ([`picks`]).
    Pick(u8),
    /// Le champ ou l'ecrire.
    Type,
    /// Son renversement (0 : la fondamentale).
    Inv(u8),
    /// Un verbe du clic droit.
    Verb(u8),
    Mood(u8),
    /// Ouvrir CP Harmony (le module).
    OpenHarmony,
}

impl C {
    /// Il vit dans une fenetre (sinon, dans la ligne).
    pub(crate) fn floats(self) -> bool {
        matches!(
            self,
            C::Card | C::Pick(_) | C::Type | C::Inv(_) | C::Verb(_) | C::Mood(_) | C::OpenHarmony
        )
    }
}

/// La fenetre ouverte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Open {
    Pick,
    Verbs,
    Harmony,
}

/// Un accord tire (`Drag::Chord`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChordDrag {
    i: usize,
    x0: f32,
    y0: f32,
    /// La bande : son bord gauche, sa largeur (sans la place du +).
    x: f32,
    w: f32,
    moved: bool,
    copy: bool,
    /// Sa copie est faite (Ctrl).
    taken: bool,
    /// Son bord : la duree et le total au depart.
    edge: Option<(u8, u32)>,
    /// Dans la ligne du panneau CHORDS (`chordpad`), pas celle du
    /// sequenceur.
    pad: bool,
    /// Tire debout : sa hauteur, en crans depuis le depart.
    pub(crate) lift: Option<i32>,
}

impl ChordDrag {
    /// Un appui en `x0, y0` sur l'accord `i` d'une ligne (son bord gauche,
    /// sa largeur).
    pub(crate) fn new(
        i: usize,
        (x0, y0): (f32, f32),
        (x, w): (f32, f32),
        copy: bool,
        edge: Option<(u8, u32)>,
        pad: bool,
    ) -> ChordDrag {
        ChordDrag {
            i,
            x0,
            y0,
            x,
            w,
            moved: false,
            copy,
            taken: false,
            edge,
            pad,
            lift: None,
        }
    }

    pub(crate) fn chord(&self) -> usize {
        self.i
    }

    /// De combien la souris a monte.
    pub(crate) fn up(&self, y: f32) -> f32 {
        self.y0 - y
    }

    pub(crate) fn pad(&self) -> bool {
        self.pad
    }

    /// La longueur de la suite quand on a pris son bord.
    pub(crate) fn total(&self) -> Option<u32> {
        self.edge.map(|e| e.1)
    }
}

/// Le bit de l'etat du sequenceur : les accords se jouent.
pub(crate) const CHORDS_RUN: u32 = 8;

/// Une note du petit dessin : debut et fin (seiziemes), hauteur (0 en haut).
type Dash = (f32, f32, f32);
type Drawn = (Pattern, Vec<Dash>);
type Heard = (Key, Vec<(Option<u8>, f64)>);

/// L'etat de la ligne.
#[derive(Default)]
pub struct ChordUi {
    /// La suite (celle du geste en cours, sinon celle du sequenceur).
    pub(crate) prog: Prog,
    /// Celle du sequenceur.
    pub(crate) base: Prog,
    /// Celle d'avant la derniere ecriture : le sequenceur la joue encore un
    /// bloc ou deux (le nombre d'images ou l'on s'en souvient).
    was: Option<(Prog, u8)>,
    /// La tete, dans la suite montree (seiziemes, sa fraction avec).
    pub(crate) head: Option<f64>,
    pub(crate) key: Option<Key>,
    /// L'accord choisi.
    pub sel: usize,
    pub open: Option<Open>,
    field: TextField,
    pub(crate) typing: bool,
    bad: bool,
    /// Ce que la boucle joue sous la suite montree, et pour quel pattern.
    drawn: Option<Drawn>,
    moods: Vec<Mood>,
    heard: Option<Heard>,
    seq: String,
}

impl ChordUi {
    pub(crate) fn field(&self) -> &TextField {
        &self.field
    }
}

/// La tonalite des accords : la tonique et la gamme du sequenceur.
pub fn key_of(j: &Js) -> Key {
    let t = Tonal::of(j);
    Key::new(jround(j.r(6)) as i32, &t.degs, t.flats)
}

/// La suite du pattern courant.
pub fn prog_of(j: &Js) -> Prog {
    Prog::of_values(|i| j.r(Pattern::param_of(at::CHORDS + i)))
}

/// Le sequenceur connait les accords (pas une version d'avant).
pub fn has_chords(j: &Js) -> bool {
    j.has(Pattern::param_of(NPV - 1))
}

/// Le pattern courant.
pub fn pattern_of(j: &Js) -> Pattern {
    Pattern::from_params(|p| j.r(p))
}

/// Keys = Arp : PITCH est un rang dans l'accord tenu, la suite attend.
fn arp(j: &Js) -> bool {
    jround(j.r(10)) as i32 == 2
}

/// Les cases du menu d'un accord : la gamme en triades, septiemes, sus4 (21),
/// puis ceux de dehors.
fn picks(key: &Key) -> Vec<Chord> {
    let mut v: Vec<Chord> = [TRI, SEV, SUS4]
        .into_iter()
        .flat_map(|q| key.row(q))
        .collect();
    v.extend(key.outside());
    v
}

pub(crate) fn color(key: &Key, c: &Chord) -> Color {
    crate::col(key.tint(c).rgb8())
}

/// L'accord montre dans la voie PITCH, et ce qu'il fait des notes ecrites.
pub(crate) struct Shown {
    pub name: String,
    pub color: Color,
    chord: Chord,
    key: Key,
    follow: Follow,
}

impl Shown {
    /// Les demi-tons (au-dessus de la tonique) que joue le degre `d`.
    pub fn semis(&self, tonal: &Tonal, d: f64) -> i32 {
        self.key.under(tonal.semis(d), &self.chord, self.follow)
    }
}

/// La course de la voie PITCH ouverte, elargie a ce que la suite entiere fait
/// jouer (elle ne bouge pas d'un accord a l'autre).
pub(crate) fn widen(v: &View, j: &Js, tonal: &Tonal, (lo, hi): (f64, f64)) -> (f64, f64) {
    let Some(key) = v.chord.key.filter(|_| v.chord.prog.plays() && !arp(j)) else {
        return (lo, hi);
    };
    let base = lane_base(crate::panels::PITCH);
    let (mut a, mut b) = (lo, hi);
    for c in &v.chord.prog.list {
        for k in (0..16).filter(|k| j.r(lane_base(0) + k) > 0.5) {
            let w = key.under(tonal.semis(j.r(base + k)), c, v.chord.prog.follow);
            let d = tonal.place(w);
            a = a.min(d.floor());
            b = b.max(d.ceil());
        }
    }
    (a, b)
}

/// La place `at` (une fraction avec) de `old`, dans `new`.
fn carried(old: &Prog, new: &Prog, at: f64) -> f64 {
    f64::from(chords::carried(old, new, at as u32)) + at.fract()
}

/// La tete que le sequenceur dit (seiziemes) ; rien s'il ne joue pas.
fn head_of(j: &Js) -> Option<f64> {
    let p = cp_fxc::slots::seq::CHORD_AT;
    let at = j.r(p);
    (j.has(p) && at >= 0.0 && jround(j.r(15)) as u32 & (1 | CHORDS_RUN) != 0).then_some(at)
}

impl View {
    /// La tete a bouge d'un pixel entre deux lectures : une image la suit.
    pub fn chord_moves(&self, was: &Js, now: &Js) -> bool {
        // La tete de la ligne, ou celle du rythme (la plus vive).
        let n = f64::from(self.chord.base.total().max(1));
        let px = |j: &Js| {
            let line = self.chord_strip().or_else(|| self.play_strip());
            let line = line.map(|s| f64::from(s.1) / n);
            let per = line.into_iter().chain(self.hits_speed()).reduce(f64::max)?;
            Some((head_of(j)? * per).round() as i64)
        };
        px(was) != px(now)
    }

    /// Ce que la voie PITCH montre : l'accord qui joue, sinon le choisi.
    pub(crate) fn chord_shown(&self, j: &Js) -> Option<Shown> {
        let key = self.chord.key?;
        let p = &self.chord.prog;
        if !p.plays() || arp(j) {
            return None;
        }
        let i = self.chord_live().unwrap_or(self.chord.sel);
        let chord = p.list.get(i).copied()?;
        Some(Shown {
            name: key.name(&chord),
            color: color(&key, &chord),
            chord,
            key,
            follow: p.follow,
        })
    }

    /// Le rang de l'accord qui joue, dans la suite montree.
    pub(crate) fn chord_live(&self) -> Option<usize> {
        self.chord.prog.at(self.chord.head? as u32)
    }

    /// LA TETE DANS LA SUITE MONTREE. Le sequenceur la dit dans la sienne ;
    /// un bloc ou deux apres une ecriture, c'est encore celle d'avant. Des
    /// deux lectures, celle qui continue la derniere image : la tete ne
    /// saute pas quand on modifie.
    fn chord_head(&mut self, j: &Js) {
        let c = &mut self.chord;
        let Some(at) = head_of(j).filter(|_| c.base.total() > 0) else {
            (c.head, c.was) = (None, None);
            return;
        };
        let total = f64::from(c.base.total());
        let mut now = at.min(total - 1e-3);
        if let Some((was, left)) = c.was.take() {
            let late = carried(&was, &c.base, at);
            if let Some(h) = c.head {
                let far = |x: f64| {
                    let d = (x - h).rem_euclid(total);
                    d.min(total - d)
                };
                if far(late) < far(now) {
                    now = late;
                }
            }
            if left > 1 {
                c.was = Some((was, left - 1));
            }
        }
        // Un accord qu'on tire : la tete reste sur celui qu'on entend.
        if c.prog != c.base {
            now = carried(&c.base, &c.prog, now);
        }
        c.head = Some(now);
    }

    pub(crate) fn chord_close(&mut self) -> bool {
        self.chord.typing = false;
        self.chord.bad = false;
        self.chord.field.clear();
        let was = self.chord.open.take().is_some();
        if was {
            self.mark();
        }
        was
    }

    /// Avant l'image : la suite, la tonalite, ce que la boucle joue dessous,
    /// et les reponses de Harmony quand on les regarde.
    pub(crate) fn chord_prepare(&mut self, d: &Data) {
        let seq = d.guids.seq.clone().unwrap_or_default();
        if seq != self.chord.seq {
            self.chord.seq = seq;
            self.chord.sel = 0;
            self.chord_close();
        }
        let Some(j) = d.seq.filter(|j| has_chords(j)) else {
            self.chord.key = None;
            self.chord.prog = Prog::default();
            self.chord.base = Prog::default();
            (self.chord.head, self.chord.was) = (None, None);
            self.chord_close();
            return;
        };
        let key = key_of(j);
        self.chord.key = Some(key);
        self.chord.base = prog_of(j);
        if !matches!(self.drag, Some(Drag::Chord(_))) {
            self.chord.prog = self.chord.base.clone();
        }
        self.chord_head(j);
        let last = self.chord.prog.list.len().saturating_sub(1);
        self.chord.sel = self.chord.sel.min(last);
        if self.chord.prog.list.is_empty()
            && matches!(self.chord.open, Some(Open::Pick | Open::Verbs))
        {
            self.chord_close();
        }
        // Le petit dessin : la boucle sous la suite montree, allumee ou non.
        let mut show = self.chord.prog.clone();
        show.on = true;
        let mut p = pattern_of(j);
        p.set_prog(&show);
        if self.chord.drawn.as_ref().is_none_or(|(q, _)| *q != p) {
            let v = dashes(&p, &show);
            self.chord.drawn = Some((p.clone(), v));
        }
        if self.chord.open == Some(Open::Harmony) {
            let mel = seqclip::melody(&p);
            let same = |h: &Heard| h.0 == key && h.1 == mel;
            if !self.chord.heard.as_ref().is_some_and(same) {
                self.chord.moods = chords::moods(&key, &mel);
                self.chord.heard = Some((key, mel));
            }
        }
    }

    /// Apres l'image : la ligne n'est plus la, sa fenetre non plus.
    pub(crate) fn chord_after(&mut self) {
        let lines = [Ctl::Chord(C::On), Ctl::Play(crate::chordpad::P::On)];
        if self.chord.open.is_some() && !self.items.iter().any(|i| lines.contains(&i.ctl)) {
            self.chord_close();
        }
    }

    /// Un appui quand une fenetre est ouverte : la sienne le garde, la ligne
    /// le laisse passer, ailleurs il la ferme et s'arrete la.
    pub(crate) fn chord_veil(&mut self, c: &Ctl, b: Button) -> Option<Option<Act>> {
        self.chord.open?;
        match *c {
            Ctl::Chord(c) if c.floats() => {
                if c != C::Type {
                    self.chord.typing = false;
                }
                self.mark();
                Some((b == Button::Left).then(|| self.chord_pick(c)).flatten())
            }
            Ctl::Chord(_) => None,
            _ => {
                self.chord_close();
                Some(Some(Act::Changed))
            }
        }
    }

    /// Un clic dans une fenetre.
    fn chord_pick(&mut self, c: C) -> Option<Act> {
        let key = self.chord.key?;
        let sel = self.chord.sel;
        match c {
            C::Pick(i) => {
                let c = *picks(&key).get(i as usize)?;
                self.chord.field.clear();
                self.chord_set(c)
            }
            C::Type => {
                self.chord.typing = true;
                None
            }
            C::Inv(i) => {
                let mut p = self.chord.prog.clone();
                p.list.get_mut(sel)?.inv = i;
                self.chord_put(p)
            }
            C::Verb(i) => {
                self.play.sel = None;
                let mut p = self.chord.prog.clone();
                let c = *p.list.get(sel)?;
                let n = |n: u32| n.clamp(2, u32::from(chords::LONGEST)) as u8;
                match i {
                    0 if p.list.len() < chords::MAX => {
                        p.list.insert(sel + 1, c);
                        self.chord.sel = sel + 1;
                    }
                    0 => {}
                    1 => p.list[sel].n = n(u32::from(c.n) * 2),
                    2 => p.list[sel].n = n(u32::from(c.n) / 2),
                    _ => {
                        p.list.remove(sel);
                        self.chord.sel = sel.saturating_sub(1);
                    }
                }
                self.chord_close();
                self.chord_put(p)
            }
            C::Mood(i) => {
                let m = self.chord.moods.get(i as usize)?;
                let mut p = self.chord.prog.clone();
                let keep = p.list.len() == m.list.len();
                p.list = m
                    .list
                    .iter()
                    .enumerate()
                    .map(|(i, c)| Chord {
                        n: if keep { p.list[i].n } else { chords::BAR },
                        ..*c
                    })
                    .collect();
                p.on = true;
                self.chord_put(p)
            }
            C::OpenHarmony => {
                self.chord_close();
                Some(Act::Click(Ctl::Chord(C::OpenHarmony), Mods::default()))
            }
            _ => None,
        }
    }

    /// L'accord choisi devient `c` ; sa duree reste, son renversement aussi
    /// sur la meme fondamentale.
    fn chord_set(&mut self, c: Chord) -> Option<Act> {
        let mut p = self.chord.prog.clone();
        let x = p.list.get_mut(self.chord.sel)?;
        let same = (x.d, x.alt) == (c.d, c.alt);
        *x = Chord {
            n: x.n,
            inv: if same { x.inv } else { 0 },
            ..c
        };
        self.chord_put(p)
    }

    /// La suite change (rien si c'est celle du sequenceur).
    pub(crate) fn chord_put(&mut self, p: Prog) -> Option<Act> {
        self.mark();
        let c = &mut self.chord;
        if p == c.base {
            c.prog = p;
            return Some(Act::Changed);
        }
        // La tete, telle qu'elle sera quand le sequenceur la jouera.
        c.head = c.head.map(|h| carried(&c.prog, &p, h));
        let was = std::mem::replace(&mut c.base, p.clone());
        c.was = Some((was, WAIT));
        c.prog = p.clone();
        Some(Act::Chords(Box::new(p)))
    }

    /// La bande : son bord gauche, sa largeur (sans la place du +).
    fn chord_strip(&self) -> Option<(f32, f32)> {
        let x = self.rect_of(&Ctl::Chord(C::Cell(0)))?.x;
        let add = self.rect_of(&Ctl::Chord(C::Add))?.x;
        Some((x, (add - 4.0 * self.scale - x).max(1.0)))
    }

    /// Un appui dans la ligne : un accord se prend, son clic droit ouvre ses
    /// verbes. Ses boutons suivent le chemin commun.
    pub(crate) fn chord_press(
        &mut self,
        c: &Ctl,
        (x, y): (f32, f32),
        b: Button,
        mods: Mods,
    ) -> Option<Option<Act>> {
        let Ctl::Chord(c) = *c else { return None };
        self.chord.typing = false;
        let (i, edge) = match c {
            C::Cell(i) => (i as usize, false),
            C::Edge(i) => (i as usize, true),
            _ if b == Button::Left => return None,
            _ => return Some(None),
        };
        let n = self.chord.prog.list.get(i)?.n;
        match b {
            Button::Right => {
                self.chord_close();
                self.chord.sel = i;
                self.chord.open = Some(Open::Verbs);
                self.mark();
                Some(Some(Act::Changed))
            }
            Button::Left if mods.alt && !edge => {
                self.chord_close();
                let mut p = self.chord.prog.clone();
                p.list.remove(i);
                if i <= self.chord.sel {
                    self.chord.sel = self.chord.sel.saturating_sub(1);
                }
                Some(self.chord_put(p))
            }
            Button::Left => {
                let (sx, w) = self.chord_strip()?;
                self.drag = Some(Drag::Chord(ChordDrag::new(
                    i,
                    (x, y),
                    (sx, w),
                    mods.ctrl,
                    edge.then(|| (n, self.chord.prog.total())),
                    false,
                )));
                Some(None)
            }
            _ => Some(None),
        }
    }

    pub(crate) fn chord_drag(
        &mut self,
        mut g: ChordDrag,
        x: f32,
        y: f32,
        mods: Mods,
    ) -> Option<Act> {
        if g.lift.is_some() {
            return self.line_lift(g, y);
        }
        let mut p = self.chord.prog.clone();
        if !g.moved {
            let least = if g.edge.is_some() { 2.0 } else { 5.0 } * self.scale;
            let (dx, dy) = ((x - g.x0).abs(), (y - g.y0).abs());
            // Debout, dans le panneau : sa hauteur.
            let tall = g.pad && g.edge.is_none() && !g.copy && dy > dx;
            if dx.max(if tall { dy } else { 0.0 }) < least {
                return None;
            }
            g.moved = true;
            if tall {
                g.lift = Some(0);
                self.chord_took(&g);
                return self.line_lift(g, y);
            }
            self.drag = Some(Drag::Chord(g));
            if g.edge.is_none() {
                self.chord_close();
            }
            self.chord_took(&g);
        }
        self.mark();
        if let Some((n0, total)) = g.edge {
            // Au temps, un temps au moins ; Maj : au seizieme. Une duree
            // impaire tient tant qu'on n'a pas fait la moitie d'un temps.
            let (u, least) = if mods.shift { (1.0, 2.0) } else { (4.0, 4.0) };
            let by = (x - g.x0) / g.w * total as f32;
            let n = if by.abs() < u / 2.0 {
                n0
            } else {
                let n = f32::from(n0) + by;
                ((n / u).round() * u).clamp(least, f32::from(chords::LONGEST)) as u8
            };
            p.list.get_mut(g.i)?.n = n;
            self.chord.prog = p;
            return None;
        }
        if !g.taken {
            g.taken = true;
            if g.copy && p.list.len() < chords::MAX {
                p.list.insert(g.i + 1, p.list[g.i]);
                g.i += 1;
                self.chord_took(&g);
            }
        }
        let total = p.total();
        let at = ((x - g.x) / g.w).clamp(0.0, 1.0) * total as f32;
        // Un voisin se passe une fois son milieu franchi (rien ne tremble),
        // ceux d'entre deux avec lui (une main rapide).
        let mut to = p.at((at as u32).min(total.saturating_sub(1)))?;
        let mid = p.start(to) as f32 + f32::from(p.list[to].n) / 2.0;
        if to > g.i && at < mid {
            to -= 1;
        } else if to < g.i && at > mid {
            to += 1;
        }
        if to != g.i {
            let c = p.list.remove(g.i);
            p.list.insert(to, c);
            g.i = to;
            self.chord_took(&g);
        }
        self.drag = Some(Drag::Chord(g));
        self.chord.prog = p;
        None
    }

    /// L'accord tire est le choisi de sa ligne.
    fn chord_took(&mut self, g: &ChordDrag) {
        if g.pad {
            self.play.sel = Some(g.i);
        } else {
            self.chord.sel = g.i;
        }
    }

    /// Le lacher : la suite tiree s'ecrit, d'un coup. Sans avoir bouge, un
    /// clic ouvre le menu de l'accord (ou le referme).
    pub(crate) fn chord_up(&mut self, g: ChordDrag) -> Option<Act> {
        self.mark();
        if g.moved {
            let p = self.chord.prog.clone();
            return self.chord_put(p);
        } else if g.pad {
            return if g.edge.is_some() {
                Some(Act::Changed)
            } else {
                self.line_pick(g.i)
            };
        } else {
            let again = self.chord.open == Some(Open::Pick) && self.chord.sel == g.i;
            self.chord_close();
            self.chord.sel = g.i;
            if !again {
                self.chord.open = Some(Open::Pick);
            }
        }
        Some(Act::Changed)
    }

    /// Un bouton de la ligne, au lacher. `None` : pas pour elle.
    pub(crate) fn chord_click(&mut self, c: &Ctl) -> Option<Option<Act>> {
        let Ctl::Chord(c) = *c else { return None };
        let mut p = self.chord.prog.clone();
        match c {
            C::Harmony => {
                let was = self.chord.open == Some(Open::Harmony);
                self.chord_close();
                self.chord.open = (!was).then_some(Open::Harmony);
                self.mark();
                return Some(Some(Act::Changed));
            }
            C::Follow(i) => p.follow = Follow::of(f64::from(i)),
            C::On if !p.list.is_empty() => p.on = !p.on,
            C::On | C::Add if p.list.len() < chords::MAX => {
                p.list.push(chords::next(&p.list));
                p.on = true;
                self.chord_close();
                self.chord.sel = p.list.len() - 1;
                self.chord.open = Some(Open::Pick);
            }
            // Le de : le module tire.
            C::Roll => return None,
            _ => return Some(Some(Act::Changed)),
        }
        Some(self.chord_put(p))
    }

    /// Les touches d'une fenetre ouverte. `None` : pas pour elle.
    pub(crate) fn chord_key(&mut self, k: u32, m: Mods) -> Option<Option<Act>> {
        self.chord.open?;
        if k == vk::ESCAPE {
            self.chord_close();
            return Some(Some(Act::Changed));
        }
        if !self.chord.typing {
            return None;
        }
        match k {
            vk::RETURN => {
                let c = self.chord.key?.typed(&self.chord.field.text);
                self.chord.bad = c.is_none();
                self.mark();
                let Some(c) = c else {
                    return Some(Some(Act::Changed));
                };
                self.chord.field.clear();
                return Some(self.chord_set(c));
            }
            vk::TAB => self.chord.typing = false,
            0x43 if m.ctrl => {
                let s = self.chord.field.selected().to_string();
                return Some((!s.is_empty()).then_some(Act::Clip(s)));
            }
            0x56 if m.ctrl => return Some(Some(Act::Paste)),
            0x5A if m.ctrl => return Some(None),
            k => {
                if self.chord.field.key(k, m) == Edit::Changed {
                    self.chord.bad = false;
                }
            }
        }
        self.mark();
        Some(Some(Act::Changed))
    }

    /// Du texte (frappe, colle) pour le champ ; vrai s'il l'a pris.
    pub(crate) fn chord_text(&mut self, s: &str) -> bool {
        if !self.chord.typing {
            return false;
        }
        self.chord.field.insert(s);
        self.chord.bad = false;
        self.mark();
        true
    }
}

/// Ce que la boucle joue sous la suite, une fois : chaque note a sa date.
/// L'echelle ne tient qu'a la boucle ecrite (survoler un accord ne la bouge
/// pas).
fn dashes(p: &Pattern, prog: &Prog) -> Vec<Dash> {
    let total = f64::from(prog.total());
    if total < 1.0 {
        return Vec::new();
    }
    let mel = seqclip::melody(p);
    let step = mel.first().map_or(0.25, |m| m.1).max(1e-3);
    let steps = (total / 4.0 / step).ceil() as usize;
    let plain: Vec<f32> = mel.iter().filter_map(|m| m.0).map(f32::from).collect();
    let lo = plain.iter().copied().fold(f32::MAX, f32::min) - 7.0;
    let hi = plain.iter().copied().fold(f32::MIN, f32::max) + 7.0;
    let (mid, span) = ((lo + hi) / 2.0, (hi - lo).max(30.0));
    seqclip::render_span(p, 0, 0, steps)
        .notes
        .iter()
        .filter(|n| n.start * 4.0 < total)
        .map(|n| {
            let y = 0.5 - (f32::from(n.pitch) - mid) / span;
            let (a, b) = (n.start * 4.0, (n.start + n.len) * 4.0);
            (a as f32, b as f32, y.clamp(0.0, 1.0))
        })
        .collect()
}

// ---------------------------------------------------------------------------
// La ligne
// ---------------------------------------------------------------------------

/// L'aspect de ses elements (`Look::Chord`).
#[derive(Clone, Debug, PartialEq)]
pub enum CLook {
    Cell {
        name: String,
        roman: String,
        len: String,
        tint: Color,
        n: u8,
        /// Les notes (debut, fin en seiziemes de la case ; hauteur).
        notes: Vec<Dash>,
        /// Les barres de mesure (seiziemes de la case).
        bars: Vec<u8>,
        live: bool,
        sel: bool,
    },
    Edge,
    Plus,
    /// La tete de lecture.
    Head,
    /// Ce qui dort : le fond par-dessus.
    Sleep,
    /// Le bouton Harmony (son signe, son nom).
    Harmony {
        on: bool,
    },
    /// Le fond d'une fenetre (`head` : sa bande de titre).
    Card {
        head: f32,
    },
    /// Une case d'accord.
    Chip {
        name: String,
        tint: Color,
        on: bool,
        bold: bool,
    },
    Field {
        text: String,
        caret: (usize, usize),
        focus: bool,
        bad: bool,
    },
    Verb {
        label: &'static str,
        key: &'static str,
    },
    /// Le fond d'une humeur (la suite de la ligne : `on`).
    Mood {
        name: &'static str,
        on: bool,
    },
}

fn item(b: &mut B, r: R, c: Option<C>, l: CLook, tip: &str) {
    b.push(
        r,
        c.map_or(Ctl::None, Ctl::Chord),
        Look::Chord(Box::new(l)),
        tip,
    );
}

/// La ligne, a `y` ; rend sa hauteur (0 : un sequenceur d'avant).
pub(crate) fn row(b: &mut B, v: &View, d: &Data, j: &Js, r: R) -> f32 {
    let Some(key) = v.chord.key else { return 0.0 };
    let tk = b.tk;
    let p = &v.chord.prog;
    let waits = arp(j);
    let on = p.plays() && !waits;
    let h = tk.s(44.0);
    let bh = tk.h.sm;
    let g = tk.sp.x6;
    let (lw, rw, dw) = (tk.s(102.0), tk.s(112.0), tk.h.md);
    let w = (tk.text_w(F::Band, "CHORDS") + tk.s(16.0) + 2.0).ceil();
    b.chip_k(
        R::new(r.x, r.y, w, bh),
        Ctl::Chord(C::On),
        "CHORDS",
        on,
        !waits,
        crate::build::Chip::Axis,
        if waits {
            "Keys = Arp plays the held chord: the progression waits"
        } else if p.list.is_empty() {
            "Add a chord: the loop follows it"
        } else if on {
            "The loop follows the chords"
        } else {
            "The loop ignores the chords"
        },
    );
    let total = p.total();
    if let Some(name) = d.chords.global {
        // Une piste Global : d'ou viennent les accords.
        let fr = R::new(r.x, r.y + bh + tk.sp.x4, lw, bh);
        crate::chordpad::from_seg(b, fr, name, crate::chordpad::follows(d, j), &[1.0, 1.15]);
    } else if total > 0 {
        b.text(
            R::new(r.x + tk.s(2.0), r.y + bh + tk.sp.x4, lw, tk.s(14.0)),
            &chords::len_text(total),
            F::Small,
            tk.c.dim,
            Align::Left,
        );
    }
    // La bande : une case par accord, large comme sa duree, puis le +.
    let sx = r.x + lw + g;
    let sw = (r.w - lw - rw - dw - 3.0 * g).max(b.s(160.0));
    let pw = tk.s(24.0);
    let bw = sw - pw - tk.sp.x4;
    let live = v.chord_live().filter(|_| on);
    // Un bord qu'on tire : l'echelle reste, il suit la souris (la suite plus
    // longue que la bande la resserre).
    let span = match v.drag {
        Some(Drag::Chord(ChordDrag {
            edge: Some((_, t0)),
            ..
        })) => total.max(t0),
        _ => total.max(1),
    };
    let x_of = |at: u32| sx + bw * at as f32 / span as f32;
    let none = Vec::new();
    let dashes = v.chord.drawn.as_ref().map_or(&none, |d| &d.1);
    let mut from = 0u32;
    for (i, c) in p.list.iter().enumerate() {
        let to = from + u32::from(c.n);
        let sel = i == v.chord.sel;
        let (x0, x1) = (x_of(from), x_of(to));
        let name = key.name(c);
        let len = chords::len_text(to - from);
        let mine = |d: &&Dash| d.0 >= from as f32 && d.0 < to as f32;
        let f = from as f32;
        item(
            b,
            R::new(x0, r.y, (x1 - x0 - tk.sp.x2).max(1.0), h),
            Some(C::Cell(i as u8)),
            CLook::Cell {
                roman: key.roman(c),
                tint: color(&key, c),
                n: (to - from) as u8,
                notes: dashes
                    .iter()
                    .filter(mine)
                    .map(|d| (d.0 - f, d.1.min(to as f32) - f, d.2))
                    .collect(),
                bars: (from + 1..to)
                    .filter(|g| g % u32::from(chords::BAR) == 0)
                    .map(|g| (g - from) as u8)
                    .collect(),
                live: live == Some(i),
                sel: sel && matches!(v.chord.open, Some(Open::Pick | Open::Verbs)),
                name,
                len,
            },
            "Click: choose · drag: move · Ctrl+drag: copy · Alt+click: remove · right-click: more",
        );
        // Son bord : 8 px, moins dans une case etroite (elle se clique encore).
        let ew = tk.s(8.0).min((x1 - x0) * 0.35);
        item(
            b,
            R::new(x1 - tk.s(1.0) - ew, r.y, ew, h),
            Some(C::Edge(i as u8)),
            CLook::Edge,
            "Length, by beats · Shift: by sixteenths",
        );
        from = to;
    }
    if let Some(at) = v.chord.head.filter(|_| on && live.is_some()) {
        let x = (sx + bw * at as f32 / span as f32).round();
        item(b, R::new(x, r.y, tk.sp.x2, h), None, CLook::Head, "");
    }
    let (ax, aw) = if p.list.is_empty() {
        (sx, sw)
    } else {
        (sx + sw - pw, pw)
    };
    item(
        b,
        R::new(ax, r.y, aw, h),
        Some(C::Add),
        CLook::Plus,
        "Add a chord",
    );
    // La loi, Harmony, le de.
    let rx = sx + sw + g;
    let third = rw / 3.25;
    let ws = [third, third * 1.25, rw - third * 2.25];
    b.seg_at(
        rx,
        r.y,
        bh,
        &Follow::ALL.map(|f| (None, f.label())),
        &ws,
        p.follow as usize,
        |i| Ctl::Chord(C::Follow(i as u8)),
        &[
            "Key: the loop slides by degrees and stays in the scale",
            "Tones: each note goes to the nearest note of the chord",
            "Shift: the whole loop moves with the root",
        ],
        F::SmallSemi,
    );
    item(
        b,
        R::new(rx, r.y + bh + tk.sp.x4, rw, bh),
        Some(C::Harmony),
        CLook::Harmony {
            on: v.chord.open == Some(Open::Harmony),
        },
        "Chords for this loop",
    );
    if !on {
        // Eteinte : le fond par-dessus (le + reste vif).
        let (w, x) = (ax - tk.sp.x4 - sx, sx);
        if !p.list.is_empty() {
            item(b, R::new(x, r.y, w, h), None, CLook::Sleep, "");
        }
        item(b, R::new(rx, r.y, rw, bh), None, CLook::Sleep, "");
    }
    b.icon_btn(
        R::new(rx + rw + g, r.y, dw, dw),
        Ctl::Chord(C::Roll),
        Icon::Dices,
        false,
        "Roll the chords, in the scale. Their lengths stay",
    );
    h
}

// ---------------------------------------------------------------------------
// Ses fenetres
// ---------------------------------------------------------------------------

const INV: [&str; 4] = ["Root", "1st", "2nd", "3rd"];
const INV_TIP: &str = "Inversion: the loop climbs the chord";

/// Les images ou l'on attend que le sequenceur ait pris une suite ecrite.
const WAIT: u8 = 12;

const VERBS: [(&str, &str); 4] = [
    ("Duplicate", "Ctrl drag"),
    ("Twice as long", ""),
    ("Half as long", ""),
    ("Delete", "Alt click"),
];

/// La fenetre ouverte, sous son accord (dessus sans la place dessous).
pub(crate) fn overlay(b: &mut B, v: &View, w: f32, h: f32) {
    let (Some(open), Some(key)) = (v.chord.open, v.chord.key) else {
        return;
    };
    let tk = b.tk;
    let find = |b: &B, c: C| b.items.iter().find(|i| i.ctl == Ctl::Chord(c)).map(|i| i.r);
    let anchor = match open {
        Open::Harmony => find(b, C::Roll),
        _ => find(b, C::Cell(v.chord.sel as u8)).or_else(|| {
            // La ligne du panneau CHORDS.
            let c = Ctl::Play(crate::chordpad::P::Cell(v.chord.sel as u8));
            b.items.iter().find(|i| i.ctl == c).map(|i| i.r)
        }),
    };
    let Some(a) = anchor else { return };
    let row_h = a.h.max(tk.s(44.0));
    let (cw, ch) = match open {
        Open::Pick => (
            372.0,
            6.0 + 14.0 + 3.0 + 3.0 * 29.0 + 3.0 + 26.0 + 9.0 + 22.0 + 6.0,
        ),
        Open::Verbs => (148.0, 8.0 + 4.0 * 24.0),
        Open::Harmony => (420.0, 29.0 + 10.0 + 6.0 * 30.0 + 5.0 * 3.0),
    };
    let (cw, ch) = (tk.s(cw), tk.s(ch).round());
    let m = tk.s(4.0);
    let x = if open == Open::Harmony {
        a.right() - cw
    } else {
        a.x
    };
    let x = x.min(w - cw - m).max(m).round();
    let mut y = a.y + row_h + tk.s(5.0);
    if y + ch > h - m {
        y = (a.y - tk.s(5.0) - ch).max(m);
    }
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
    let head = if open == Open::Harmony {
        tk.s(28.0)
    } else {
        0.0
    };
    item(b, card, Some(C::Card), CLook::Card { head }, "");
    match open {
        Open::Pick => pick(b, v, &key, card),
        Open::Verbs => {
            let rh = tk.s(24.0);
            for (i, (label, k)) in VERBS.into_iter().enumerate() {
                item(
                    b,
                    R::new(card.x + m, card.y + m + rh * i as f32, cw - 2.0 * m, rh),
                    Some(C::Verb(i as u8)),
                    CLook::Verb { label, key: k },
                    "",
                );
            }
        }
        Open::Harmony => harmony(b, v, &key, card, head),
    }
}

/// Le menu d'un accord.
fn pick(b: &mut B, v: &View, key: &Key, card: R) {
    let tk = b.tk;
    let (pad, g) = (tk.s(6.0), tk.s(3.0));
    let (x0, iw) = (card.x + pad, card.w - 2.0 * pad);
    let (rh, hh) = (tk.s(26.0), tk.s(14.0));
    let cw = (iw - 6.0 * g) / 7.0;
    let mut y = card.y + pad;
    for (d, c) in key.row(TRI).iter().enumerate() {
        b.text(
            R::new(x0 + (cw + g) * d as f32, y, cw, hh),
            &key.roman(c),
            F::Small,
            tk.c.dim,
            Align::Center,
        );
    }
    y += hh + g;
    let cur = v.chord.prog.list.get(v.chord.sel);
    let all = picks(key);
    let fw = tk.s(72.0);
    let outs = all.len() - 21;
    let ow = (iw - fw - g * outs as f32) / outs.max(1) as f32;
    let oy = y + 3.0 * (rh + g) + g;
    for (i, c) in all.iter().enumerate() {
        let on = cur.is_some_and(|x| key.same(x, c));
        let r = if i < 21 {
            let (col, line) = ((i % 7) as f32, (i / 7) as f32);
            R::new(x0 + (cw + g) * col, y + (rh + g) * line, cw, rh)
        } else {
            R::new(x0 + (ow + g) * (i - 21) as f32, oy, ow, rh)
        };
        item(
            b,
            r,
            Some(C::Pick(i as u8)),
            CLook::Chip {
                name: key.name(c),
                tint: color(key, c),
                on,
                bold: i < 21,
            },
            if i < 21 { "" } else { "Out of the scale" },
        );
    }
    let f = &v.chord.field;
    item(
        b,
        R::new(x0 + iw - fw, oy, fw, rh),
        Some(C::Type),
        CLook::Field {
            text: f.text.clone(),
            caret: f.caret(),
            focus: v.chord.typing,
            bad: v.chord.bad,
        },
        "Write a chord, Enter",
    );
    // Ses renversements, chacun sa basse.
    if let Some(c) = cur {
        let n = key.ladder(c).len();
        let names: Vec<String> = (0..n)
            .map(|i| format!("{}  {}", INV[i], key.bass(c, i)))
            .collect();
        let parts: Vec<(Option<Icon>, &str)> = names.iter().map(|s| (None, s.as_str())).collect();
        b.seg_at(
            x0,
            oy + rh + tk.s(9.0),
            tk.h.md,
            &parts,
            &vec![iw / n as f32; n],
            key.inversion(c),
            |i| Ctl::Chord(C::Inv(i as u8)),
            &["The loop starts from the root", INV_TIP, INV_TIP, INV_TIP],
            F::SmallSemi,
        );
    }
}

/// Ce que Harmony repond a la boucle.
fn harmony(b: &mut B, v: &View, key: &Key, card: R, head: f32) {
    let tk = b.tk;
    let bs = tk.h.md;
    b.text(
        R::new(card.x + tk.s(10.0), card.y, card.w - tk.s(40.0), head),
        "HARMONY",
        F::Caps,
        tk.c.label,
        Align::Left,
    );
    b.icon_btn(
        R::new(
            card.right() - tk.s(4.0) - bs,
            card.y + ((head - bs) / 2.0).round(),
            bs,
            bs,
        ),
        Ctl::Chord(C::OpenHarmony),
        Icon::Maximize,
        false,
        "Open the loop in Harmony",
    );
    let (pad, g, rh) = (tk.s(5.0), tk.s(3.0), tk.s(30.0));
    let (x, w) = (card.x + pad, card.w - 2.0 * pad);
    let mut y = card.y + head + 1.0 + pad;
    if v.chord.moods.is_empty() {
        b.text(
            R::new(x, y, w, card.bottom() - y - pad),
            "The loop has no note yet",
            F::Label,
            tk.c.dim,
            Align::Center,
        );
    }
    let now = &v.chord.prog.list;
    for (i, mood) in v.chord.moods.iter().enumerate() {
        let same = |(a, b): (&Chord, &Chord)| key.same(a, b);
        let on = mood.list.len() == now.len() && mood.list.iter().zip(now).all(same);
        let ctl = C::Mood(i as u8);
        item(
            b,
            R::new(x, y, w, rh),
            Some(ctl),
            CLook::Mood {
                name: mood.name,
                on,
            },
            mood.tip,
        );
        let nw = tk.s(86.0);
        let n = mood.list.len().max(1) as f32;
        let x0 = x + tk.s(6.0) + nw + g;
        let cw = (x + w - tk.s(4.0) - x0 - g * (n - 1.0)) / n;
        for (k, c) in mood.list.iter().enumerate() {
            item(
                b,
                R::new(x0 + (cw + g) * k as f32, y + tk.s(4.0), cw, tk.s(22.0)),
                Some(ctl),
                CLook::Chip {
                    name: key.name(c),
                    tint: color(key, c),
                    on: false,
                    bold: true,
                },
                mood.tip,
            );
        }
        y += rh + g;
    }
}

// ---------------------------------------------------------------------------
// Le dessin
// ---------------------------------------------------------------------------

/// L'encre sur une couleur d'accord.
const INK: Color = rgb(0x11, 0x13, 0x16);

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw(
    cv: &mut Canvas<'_>,
    text: &mut TextCache,
    icons: &mut IconCache,
    tk: &Tokens,
    r: R,
    l: &CLook,
    field: &TextField,
    hov: bool,
) {
    let c = &tk.c;
    let s = tk.scale;
    match l {
        CLook::Cell {
            name,
            roman,
            len,
            tint,
            n,
            notes,
            bars,
            live,
            sel,
        } => {
            let rr = tk.r.ctl;
            // Celui qu'on entend prend sa couleur ; un survol ne lui
            // ressemble pas.
            let bg = match (*live, hov) {
                (true, _) => c.field.mix(*tint, 0.28),
                (_, true) => tk.hover(c.field),
                _ => c.field,
            };
            // Le trait de couleur, puis le corps dessous.
            let top = tk.s(3.0).round();
            rrect(cv, r.x, r.y, r.w, r.h, rr, *tint);
            rrect_c(cv, r.x, r.y + top, r.w, r.h - top, rr, Corners::BOTTOM, bg);
            let ny = r.bottom() - tk.s(22.0);
            let nh = tk.s(20.0);
            let at = |x: f32| r.x + r.w * x / f32::from((*n).max(1));
            for k in bars {
                cv.fill_rect(at(f32::from(*k)).round(), ny, 1.0, nh, c.raised);
            }
            let dh = 2.5 * s;
            for (a, z, y) in notes {
                let (x0, x1) = (at(*a), at(*z).min(r.right() - 1.0));
                let y = ny + dh / 2.0 + (nh - 2.0 * dh) * y;
                cv.fill_rect(x0, y, (x1 - x0 - s).max(1.5 * s), dh, *tint);
            }
            let line = if *sel {
                c.accent
            } else if *live {
                c.tick
            } else {
                c.seam
            };
            rline(cv, r.x, r.y, r.w, r.h, rr, 1.0, line);
            // Le nom, le degre, la duree : ce qui tient, dans cet ordre.
            let (tf, sf) = (tk.font(F::Title), tk.font(F::Small));
            let x = r.x + tk.s(7.0);
            let end = r.right() - tk.s(9.0);
            let (ty, th) = (r.y + tk.s(5.0), tk.s(16.0));
            let nw = text.measure_t(tf.font, name, tf.track).ceil();
            let fits = nw <= end - x;
            let f = if fits { tf } else { tk.font(F::LabelBold) };
            put(
                text,
                cv,
                f,
                x,
                ty,
                (end - x).max(0.0),
                th,
                name,
                c.bright,
                Align::Left,
            );
            let dx = x + nw + tk.s(5.0);
            let dw = text.measure_t(sf.font, roman, sf.track).ceil() + 1.0;
            if dx + dw <= end {
                put(text, cv, sf, dx, ty + s, dw, th, roman, c.dim, Align::Left);
            }
            let lw = text.measure_t(sf.font, len, sf.track).ceil() + 1.0;
            if dx + dw + tk.s(8.0) + lw <= end {
                put(text, cv, sf, end - lw, ty, lw, th, len, c.dim, Align::Right);
            }
        }
        CLook::Edge => {
            let (w, h) = (tk.sp.x2, tk.s(16.0));
            let col = if hov { c.bright } else { c.tick };
            rrect(
                cv,
                (r.cx() - w / 2.0).round(),
                (r.cy() - h / 2.0).round(),
                w,
                h,
                1.0,
                col,
            );
        }
        CLook::Plus => {
            let col = if hov { c.bright } else { c.tick };
            cv.dash_rect(r.x, r.y, r.w, r.h, 3.0 * s, 3.0 * s, col);
            let sz = tk.icon.md;
            icons.draw(
                cv,
                Icon::Plus,
                (r.cx() - sz as f32 / 2.0).round(),
                (r.cy() - sz as f32 / 2.0).round(),
                sz,
                if hov { c.bright } else { c.text },
                false,
            );
        }
        CLook::Head => cv.fill_rect(r.x, r.y, r.w, r.h, c.bright),
        CLook::Sleep => cv.fill_rect(r.x, r.y, r.w, r.h, c.panel.fade(0.6)),
        CLook::Harmony { on } => {
            let rr = tk.r.chip;
            let bg = match (*on, hov) {
                (true, _) => c.select.mix(c.bright, 0.08),
                (_, true) => tk.hover(c.raised),
                _ => c.raised,
            };
            rrect(cv, r.x, r.y, r.w, r.h, rr, bg);
            rline(cv, r.x, r.y, r.w, r.h, rr, 1.0, c.seam);
            let f = tk.font(F::SmallSemi);
            let (d, g) = (tk.s(11.0), tk.sp.x5);
            let lw = text.measure_t(f.font, "Harmony", f.track).ceil() + 1.0;
            let x = (r.cx() - (d + g + lw) / 2.0).round();
            let k = d / 12.0;
            let (ox, oy) = (x, r.cy() - d / 2.0);
            let fg = if hov || *on { c.bright } else { c.text };
            // Un cercle, un accord dedans.
            let mut p = Path::new();
            for i in 0..=32 {
                let a = std::f32::consts::TAU * i as f32 / 32.0;
                let (px, py) = (
                    ox + k * (6.0 + 4.5 * a.cos()),
                    oy + k * (6.0 + 4.5 * a.sin()),
                );
                if i == 0 {
                    p.move_to(px, py);
                } else {
                    p.line_to(px, py);
                }
            }
            p.move_to(ox + 6.0 * k, oy + 1.5 * k);
            p.line_to(ox + 9.9 * k, oy + 8.2 * k);
            p.line_to(ox + 2.1 * k, oy + 8.2 * k);
            p.close();
            cv.stroke_path(&p, 1.1 * s, fg);
            put(
                text,
                cv,
                f,
                x + d + g,
                r.y,
                lw,
                r.h,
                "Harmony",
                fg,
                Align::Left,
            );
        }
        CLook::Card { head } => {
            let rr = tk.r.panel;
            rrect(cv, r.x, r.y, r.w, r.h, rr, c.bar);
            if *head > 0.0 {
                cv.fill_rect(r.x + 1.0, r.y + head, r.w - 2.0, 1.0, c.seam);
            }
            rline(cv, r.x, r.y, r.w, r.h, rr, 1.0, c.seam);
        }
        CLook::Chip {
            name,
            tint,
            on,
            bold,
        } => {
            let rr = tk.r.chip;
            if *on {
                let d = tk.sp.x2;
                rrect(
                    cv,
                    r.x - d,
                    r.y - d,
                    r.w + 2.0 * d,
                    r.h + 2.0 * d,
                    rr + d,
                    c.bright,
                );
                rrect(cv, r.x, r.y, r.w, r.h, rr, *tint);
            } else {
                let bg = if hov { tint.mix(c.bright, 0.22) } else { *tint };
                rrect(cv, r.x, r.y, r.w, r.h, rr, bg);
            }
            let role = match (*on, *bold) {
                (true, _) => F::LabelBold,
                (_, true) => F::LabelSemi,
                _ => F::Label,
            };
            let f = tk.font(role);
            // Un nom long (maj7♯11) dans une petite case : plus petit.
            let wide = text.measure_t(f.font, name, f.track) > r.w - tk.s(4.0);
            let f = if wide { tk.font(F::Small) } else { f };
            put(text, cv, f, r.x, r.y, r.w, r.h, name, INK, Align::Center);
        }
        CLook::Field { focus, bad, .. } => {
            let rr = tk.r.chip;
            rrect(cv, r.x, r.y, r.w, r.h, rr, c.field);
            let line = match (*bad, *focus) {
                (true, _) => c.warn,
                (_, true) => c.accent,
                _ if hov => tk.hover(c.seam),
                _ => c.seam,
            };
            rline(cv, r.x, r.y, r.w, r.h, rr, 1.0, line);
            let m = tk.s(7.0);
            field.clone().draw_bare(
                cv,
                text,
                tk,
                r.x + m,
                r.y + 1.0,
                r.w - 2.0 * m,
                r.h - 2.0,
                *focus,
                "F#m7",
            );
        }
        CLook::Verb { label, key } => {
            if hov {
                rrect(cv, r.x, r.y, r.w, r.h, tk.r.chip, c.raised);
            }
            let m = tk.s(8.0);
            let w = r.w - 2.0 * m;
            let f = tk.font(F::Body);
            put(
                text,
                cv,
                f,
                r.x + m,
                r.y,
                w,
                r.h,
                label,
                c.text,
                Align::Left,
            );
            let f = tk.font(F::Small);
            put(text, cv, f, r.x + m, r.y, w, r.h, key, c.dim, Align::Right);
        }
        CLook::Mood { name, on } => {
            if *on || hov {
                rrect(cv, r.x, r.y, r.w, r.h, tk.r.ctl, c.select);
            }
            let f = tk.font(F::Body);
            let x = r.x + tk.s(6.0);
            put(
                text,
                cv,
                f,
                x,
                r.y,
                tk.s(86.0),
                r.h,
                name,
                c.text,
                Align::Left,
            );
        }
    }
}
