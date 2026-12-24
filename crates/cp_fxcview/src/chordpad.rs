//! LE PANNEAU CHORDS (la maquette `ChordsMod`, validee le 2026-12-24) : jouer
//! des accords, les enchainer sur une petite ligne de temps, en faire des
//! clips.
//!
//! - Tenir un pad l'entend ; le glisser dans la ligne l'y pose : au milieu
//!   d'un accord, il le remplace ; pres d'un bord, il s'insere. Les sept
//!   blancs sont la gamme, les cinq noirs viennent d'ailleurs : les touches
//!   d'un clavier MIDI les jouent dans le meme ordre (do a si).
//! - Dans la ligne : un clic choisit (et fait entendre, a l'arret), glisser
//!   de cote deplace, Ctrl + glisser copie, Alt + clic retire, le bord regle
//!   la duree, le clic droit ouvre ses verbes : les gestes de la ligne du
//!   sequenceur (`chordui`), sur la MEME suite. Glisser debout : la hauteur
//!   de cet accord, cran par cran ([`chords::Key::step`]) ; les autres ne
//!   bougent pas.
//! - Inversion, Spread et l'octave reglent l'accord choisi, ou tous.
//! - Rhythm : une liste de coups ([`Rhythm`], la maquette `ChordsHits`). Un
//!   clic en pose un ; de cote, sa place ; debout, sa force ; son bord, sa
//!   longueur ; Maj : hors de la grille. Un pattern garde ses seize pas tant
//!   qu'on n'y touche pas.
//! - REC ecrit ce qu'on joue ([`cp_fxc::chords::record`]).
//! - La pastille « Clip » se tire dans la Session ou l'arrangement.
//! - GLOBAL : les autres pistes peuvent suivre cette suite. Une piste qui
//!   suit la montre et l'edite ; son son, sa boucle et sa facon de jouer
//!   restent a elle.

use cp_fxc::chords::{self, Chord, Col, Hands, Hit, How, Rhythm, Spread};
use cp_fxc::seqclip::{self, Pattern, Take, at};
use cp_fxc::slots::seq as player;
use cp_gfx::text::{Align, Font, TextCache};
use cp_gfx::{Canvas, Color, rgb};
use cp_ui::paint::{Corners, rline, rline_c, rrect, rrect_c};
use cp_ui::tokens::Type;
use cp_ui::{Button, Icon, IconCache, Mods, Tokens};

use crate::build::{B, F, Look};
use crate::chordui::{self, C, ChordDrag, Open};
use crate::draw::put;
use crate::panels::{Flow, ROOTS, SCALES, SEQ};
use crate::{Act, Ctl, Data, Drag, Js, R, View};

/// Sa zone qui defile.
pub(crate) const ZONE: u8 = 9;

/// Un controle du panneau (`Ctl::Play`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum P {
    /// Une piste sans sequenceur : en poser un, sa boucle eteinte.
    Start,
    /// Les accords se jouent, ou se taisent.
    On,
    Rec,
    /// Les autres pistes peuvent suivre cette suite.
    Global,
    /// Suivre la piste Global (vrai), ou sa propre suite.
    From(bool),
    Roll,
    Pattern(u8),
    /// Ce que prend un clip : 0 les accords, 1 la boucle.
    Take(u8),
    /// La pastille qu'on tire.
    Clip,
    /// La colonne des pads.
    Col(u8),
    Pad(u8),
    /// 0 : au plus pres ; 1..=4 : la fondamentale, puis les renversements.
    Inv(u8),
    Spread(u8),
    Bass,
    /// L'octave (vrai : plus haut).
    Oct(bool),
    /// La duree d'un accord qu'on pose ([`LENS`]).
    Len(u8),
    /// La ligne, sous ses accords.
    Line,
    Cell(u8),
    Edge(u8),
    /// Un cran plus haut (vrai) ou plus bas, sur l'accord choisi.
    Lift(bool),
    /// Le meme, dans les reglages.
    Step(bool),
    /// Laisser l'accord choisi : les reglages reviennent a tous.
    All,
    Add,
    How(u8),
    /// Le rythme : sa grille ([`GRIDS`]), sa longueur ([`Rhythm::LENS`]),
    /// un au hasard.
    Grid(u8),
    Span(u8),
    RollHits,
    /// Ses coups : la bande, un coup, son bord.
    Hits,
    Hit(u8),
    HitEnd(u8),
}

/// Les grilles du rythme, en 48es de seizieme.
pub const GRIDS: [u16; 5] = [96, 64, 48, 32, 24];
const GRID_NAMES: [&str; 5] = ["1/8", "1/8T", "1/16", "1/16T", "1/32"];
const SPAN_NAMES: [&str; 3] = ["1/2", "1 bar", "2 bars"];

/// Les durees d'un accord qu'on pose (seiziemes).
pub const LENS: [u8; 3] = [8, 16, 32];
const LEN_NAMES: [&str; 3] = ["1/2 bar", "1 bar", "2 bars"];

/// Ce qu'une piste sait des accords hors de son sequenceur (le module).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ChordsData<'a> {
    /// La piste Global, quand c'en est une autre.
    pub global: Option<&'a str>,
    /// Les pistes qui suivent celle-ci.
    pub followers: &'a [String],
    /// L'accord tenu (un pad, une touche), et les notes qu'il fait sonner.
    pub held: Option<Chord>,
    pub notes: &'a [u8],
    /// Le rythme en coups du pattern courant (aucun : ses seize pas).
    pub rhythm: Option<&'a Rhythm>,
}

/// Ce que le panneau demande d'entendre.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hear {
    /// Un accord, tant qu'on le tient.
    Hold(Chord),
    /// L'accord `i` de la suite, un instant, comme il y sera joue.
    Cell(u8),
    /// Cet accord, un instant (un geste en cours : la suite ne l'a pas
    /// encore).
    Once(Chord),
    Off,
}

/// Ce qu'on tire d'un coup du rythme.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grab {
    New,
    Move,
    End,
}

/// Un geste du panneau (`Drag::Play`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum G {
    Pad {
        c: Chord,
        i: u8,
        x0: f32,
        y0: f32,
        moved: bool,
    },
    /// Le coup `i` de [`PadUi::from`]. Le premier mouvement choisit : debout
    /// (vrai), sa force ; de cote, sa place ou sa longueur.
    Hit {
        i: usize,
        grab: Grab,
        x0: f32,
        y0: f32,
        tall: Option<bool>,
    },
}

/// Ou tomberait un accord : a la place du `i`, ou insere devant lui.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Place {
    pub i: usize,
    pub ins: bool,
}

/// Une note de la ligne : debut et fin (seiziemes de la suite), hauteur.
type Bar = (f32, f32, f32);

/// Ce que la ligne dessine, et pour quoi.
#[derive(Clone, Debug, PartialEq)]
struct Drawn {
    of: (Pattern, bool, f64),
    chords: Vec<Bar>,
    looped: Vec<Bar>,
    /// Les hauteurs montrees (bas, haut).
    span: (f32, f32),
}

/// L'etat du panneau.
pub struct PadUi {
    /// L'accord choisi.
    pub sel: Option<usize>,
    /// La duree d'un accord qu'on pose (son rang dans [`LENS`]).
    pub len: u8,
    pub take: Take,
    /// Les patterns choisis pour un clip (aucun : le courant).
    pub multi: Vec<u8>,
    /// Ce qu'on joue s'ecrit.
    pub rec: bool,
    /// Lus du sequenceur : la colonne des pads, le pattern courant, si les
    /// accords sont allumes, si quelque chose tourne.
    col: Col,
    pat: u8,
    on: bool,
    runs: bool,
    hands: Hands,
    /// La grille du rythme (son rang dans [`GRIDS`]).
    pub grid: u8,
    /// Le rythme montre ; celui du debut du geste, et ce que dit le coup
    /// qu'on tire (sa place, le mot).
    pub(crate) rhythm: Rhythm,
    from: Rhythm,
    hot: Option<(u16, String)>,
    /// Les notes de chaque accord de la suite.
    all: Vec<Vec<u8>>,
    drawn: Option<Drawn>,
    /// L'accord qu'on tire (le point de la souris), et ou il tomberait.
    ghost: Option<(f32, f32, Chord)>,
    place: Option<Place>,
    seq: String,
}

impl Default for PadUi {
    fn default() -> PadUi {
        PadUi {
            sel: None,
            len: 1,
            take: Take {
                chords: true,
                looped: false,
            },
            multi: Vec::new(),
            rec: false,
            col: Col::Triad,
            pat: 0,
            on: false,
            runs: false,
            hands: Hands::default(),
            grid: 2,
            rhythm: Rhythm::of_steps(&Hands::default().steps),
            from: Rhythm::of_steps(&[0; 16]),
            hot: None,
            all: Vec::new(),
            drawn: None,
            ghost: None,
            place: None,
            seq: String::new(),
        }
    }
}

/// Les marques de la piste (`slots::seq::PLAYER_*`).
pub fn flags(j: &Js) -> u32 {
    j.r(player::PLAYER).round().max(0.0) as u32
}

/// La colonne des pads.
fn col_of(j: &Js) -> Col {
    Col::ALL[(flags(j) >> 3 & player::PLAYER_COL) as usize]
}

/// La piste suit la piste Global.
pub(crate) fn follows(d: &Data, j: &Js) -> bool {
    d.chords.global.is_some() && flags(j) & player::PLAYER_FOLLOW != 0
}

/// Les accords ou la boucle tournent.
fn runs(j: &Js) -> bool {
    j.r(15) as u32 & (1 | chordui::CHORDS_RUN) != 0
}

/// La transposition jouee, au plus court.
fn transp(j: &Js) -> i32 {
    let d = (j.r(9).round() as i32).rem_euclid(12);
    if d > 6 { d - 12 } else { d }
}

impl View {
    /// Avant l'image : comment les accords se jouent, leurs notes, ce que la
    /// ligne dessine.
    pub(crate) fn play_prepare(&mut self, d: &Data) {
        let seq = d.guids.seq.clone().unwrap_or_default();
        if seq != self.play.seq {
            self.play.seq = seq;
            self.play.sel = None;
            self.play.rec = false;
            self.play.multi.clear();
        }
        let (Some(j), Some(key)) = (d.seq, self.chord.key) else {
            self.play.drawn = None;
            self.play.all.clear();
            return;
        };
        let h = Hands::of(self.chord.prog.hands, |i| {
            j.r(Pattern::param_of(at::HANDS + i))
        });
        let pulled = matches!(self.drag, Some(Drag::Play(G::Hit { .. })));
        let ui = &mut self.play;
        if !pulled {
            let steps = || Rhythm::of_steps(&h.steps);
            ui.rhythm = d.chords.rhythm.cloned().unwrap_or_else(steps);
        }
        let hits = (pulled || d.chords.rhythm.is_some()).then(|| ui.rhythm.clone());
        ui.hands = h;
        ui.col = col_of(j);
        ui.pat = j.r(player::PAT).round().clamp(0.0, 15.0) as u8;
        ui.on = flags(j) & player::PLAYER_ON != 0;
        ui.runs = runs(j);
        let n = self.chord.prog.list.len();
        self.play.sel = self.play.sel.filter(|i| *i < n);
        if !self.layout.shows("chords") {
            return;
        }
        let mut p = chordui::pattern_of(j).hitting(hits);
        p.set_prog(&self.chord.prog);
        let of = (p, j.r(0) > 0.5, d.amp.tempo.bpm);
        if self.play.drawn.as_ref().is_none_or(|x| x.of != of) {
            self.play.all = key.chain(&self.chord.prog.list, &self.play.hands, transp(j));
            self.play.drawn = Some(drawn(of));
        }
    }

    /// Les accords du panneau, tels que ses pads les montrent.
    fn pad_chord(&self, i: u8) -> Option<Chord> {
        let key = self.chord.key?;
        key.pads(self.play.col).get(usize::from(i)).copied()
    }

    /// Le pad qu'on tient a la souris.
    fn pad_down(&self) -> Option<u8> {
        match self.drag {
            Some(Drag::Play(G::Pad { i, .. })) => Some(i),
            _ => None,
        }
    }

    /// La ligne du panneau : son bord gauche, sa largeur (sans la place du +).
    pub(crate) fn play_strip(&self) -> Option<(f32, f32)> {
        let r = self.rect_of(&Ctl::Play(P::Line))?;
        Some((r.x, (r.w - 40.0 * self.scale).max(1.0)))
    }

    /// Un appui dans le panneau. `None` : pas pour lui, ou un bouton (le
    /// chemin commun).
    pub(crate) fn play_press(
        &mut self,
        c: &Ctl,
        x: f32,
        y: f32,
        b: Button,
        mods: Mods,
    ) -> Option<Option<Act>> {
        let Ctl::Play(p) = *c else { return None };
        let left = b == Button::Left;
        match p {
            P::Pad(i) if left => {
                let c = self.pad_chord(i)?;
                self.drag = Some(Drag::Play(G::Pad {
                    c,
                    i,
                    x0: x,
                    y0: y,
                    moved: false,
                }));
                self.mark();
                Some(Some(Act::Hear(Hear::Hold(c))))
            }
            P::Cell(i) | P::Edge(i) => {
                let edge = matches!(p, P::Edge(_));
                Some(self.line_press(i as usize, edge, (x, y), b, mods))
            }
            P::Hits if left => Some(self.hit_press(None, Grab::New, x, y, mods)),
            P::Hit(i) if left => Some(self.hit_press(Some(i.into()), Grab::Move, x, y, mods)),
            P::HitEnd(i) if left => Some(self.hit_press(Some(i.into()), Grab::End, x, y, mods)),
            P::Pattern(k) if left && mods.ctrl => {
                let cur = self.play.pat;
                let m = &mut self.play.multi;
                if m.is_empty() {
                    m.push(cur);
                }
                match m.iter().position(|q| *q == k) {
                    Some(i) => {
                        m.remove(i);
                    }
                    None => m.push(k),
                }
                m.sort_unstable();
                self.mark();
                Some(Some(Act::Changed))
            }
            P::Pattern(k) if left => {
                self.pattern_down(vec![k], Some(k), self.play.take, x, y);
                Some(None)
            }
            P::Pattern(k) => Some(Some(Act::Menu(Ctl::SeqPattern(k), x, y))),
            P::Clip if left => {
                self.pattern_down(self.play_clip(), None, self.play.take, x, y);
                Some(None)
            }
            P::Clip => Some(Some(Act::Menu(Ctl::Play(P::Clip), x, y))),
            _ if left => None,
            _ => Some(None),
        }
    }

    /// Les patterns du clip, dans l'ordre.
    pub fn play_clip(&self) -> Vec<u8> {
        if self.play.multi.is_empty() {
            vec![self.play.pat]
        } else {
            self.play.multi.clone()
        }
    }

    /// Un appui sur un accord de la ligne, ou sur son bord.
    fn line_press(
        &mut self,
        i: usize,
        edge: bool,
        at: (f32, f32),
        b: Button,
        mods: Mods,
    ) -> Option<Act> {
        let n = self.chord.prog.list.get(i)?.n;
        self.chord_close();
        match b {
            Button::Right => {
                self.chord.sel = i;
                self.play.sel = Some(i);
                self.chord.open = Some(Open::Verbs);
                self.mark();
                Some(Act::Changed)
            }
            Button::Left if mods.alt && !edge => {
                let mut p = self.chord.prog.clone();
                p.list.remove(i);
                self.play.sel = None;
                self.chord_put(p)
            }
            Button::Left => {
                let (sx, w) = self.play_strip()?;
                let total = self.chord.prog.total();
                self.drag = Some(Drag::Chord(ChordDrag::new(
                    i,
                    at,
                    (sx, w),
                    mods.ctrl,
                    edge.then_some((n, total)),
                    true,
                )));
                None
            }
            _ => None,
        }
    }

    /// Un clic sur un accord de la ligne le choisit (ou le laisse) ; a
    /// l'arret, on l'entend.
    pub(crate) fn line_pick(&mut self, i: usize) -> Option<Act> {
        self.mark();
        if self.play.sel == Some(i) {
            self.play.sel = None;
            return Some(Act::Changed);
        }
        self.play.sel = Some(i);
        Some(self.hear_cell(i).unwrap_or(Act::Changed))
    }

    /// L'accord `i` de la suite s'entend, si rien ne joue.
    fn hear_cell(&self, i: usize) -> Option<Act> {
        (!self.play.runs).then_some(Act::Hear(Hear::Cell(i as u8)))
    }

    /// Un accord tire debout : un cran tous les neuf pixels, depuis la ou il
    /// etait.
    pub(crate) fn line_lift(&mut self, mut g: ChordDrag, y: f32) -> Option<Act> {
        let to = (g.up(y) / (9.0 * self.scale)).trunc() as i32;
        let was = g.lift.replace(to);
        self.drag = Some(Drag::Chord(g));
        if was == Some(to) {
            return None;
        }
        let i = g.chord();
        let mut p = self.chord.base.clone();
        let key = self.chord.key?;
        let mut v = key.voices(&p.list, &self.play.hands).get(i)?.clone();
        for _ in 0..to.abs() {
            let Some(c) = key.step(&p.list[i], &v, to > 0) else {
                break;
            };
            v = key.own(&c, &[]);
            p.list[i] = c;
        }
        self.mark();
        let now = p.list[i];
        if self.chord.prog.list.get(i) == Some(&now) {
            return Some(Act::Changed);
        }
        self.chord.prog = p;
        // A l'arret, on l'entend (REC ecrirait ce qu'on entend).
        let hear = !self.play.runs && !self.play.rec;
        Some(if hear {
            Act::Hear(Hear::Once(now))
        } else {
            Act::Changed
        })
    }

    /// Un appui dans la bande des coups : sur un coup (`i`), ou a cote.
    fn hit_press(&mut self, i: Option<usize>, grab: Grab, x: f32, y: f32, m: Mods) -> Option<Act> {
        let r = self.rect_of(&Ctl::Play(P::Hits))?;
        let mut from = self.play.rhythm.clone();
        let room = from.hits.len() < Rhythm::MOST;
        let i = match i {
            Some(i) if m.alt => {
                from.hits.remove(i);
                self.mark();
                return Some(Act::SeqHits(Box::new(from), true));
            }
            Some(i) if m.ctrl && grab == Grab::Move && room => {
                from.hits.push(*from.hits.get(i)?);
                from.hits.len() - 1
            }
            Some(i) => i,
            None if m.alt || !room => return None,
            None => {
                let g = GRIDS[usize::from(self.play.grid)];
                let u = ((x - r.x) / r.w.max(1.0) * f32::from(from.len)).max(0.0) as u16;
                let at = if m.shift { u } else { u / g * g };
                let v = 1.0 - (y - r.y) / r.h.max(1.0);
                from.hits.push(Hit {
                    at: at.min(from.len - g),
                    len: g,
                    force: (v * 127.0).round().clamp(WEAK, 127.0) as u8,
                });
                from.hits.len() - 1
            }
        };
        self.drag = Some(Drag::Play(G::Hit {
            i,
            grab,
            x0: x,
            y0: y,
            tall: None,
        }));
        self.play.from = from;
        self.mark();
        if grab != Grab::New {
            return None;
        }
        let h = self.play.from.hits[i];
        self.hit_set(i, h, len_name(h.len))
    }

    /// Le coup `i` du depart, tel que le geste le veut.
    fn hit_set(&mut self, i: usize, h: Hit, says: String) -> Option<Act> {
        let mut r = self.play.from.clone();
        r.hits.remove(i);
        r.hits.push(h);
        let r = r.tidy();
        self.play.hot = Some((h.at, says));
        self.mark();
        if r == self.play.rhythm {
            return Some(Act::Changed);
        }
        self.play.rhythm = r.clone();
        Some(Act::SeqHits(Box::new(r), false))
    }

    fn hit_drag(&mut self, g: G, x: f32, y: f32, m: Mods) -> Option<Act> {
        let G::Hit {
            i,
            grab,
            x0,
            y0,
            tall,
        } = g
        else {
            return None;
        };
        let r = self.rect_of(&Ctl::Play(P::Hits))?;
        let (dx, dy) = ((x - x0).abs(), (y - y0).abs());
        let tall = match tall {
            Some(t) => t,
            None if dx.max(dy) < 4.0 * self.scale => return None,
            None => grab != Grab::End && dy > dx,
        };
        self.drag = Some(Drag::Play(G::Hit {
            i,
            grab,
            x0,
            y0,
            tall: Some(tall),
        }));
        let len = f32::from(self.play.from.len);
        let mut h = *self.play.from.hits.get(i)?;
        if tall {
            let by = (y0 - y) / r.h.max(1.0) * if m.shift { 0.25 } else { 1.0 };
            h.force = (f32::from(h.force) + by * 127.0).round().clamp(WEAK, 127.0) as u8;
            return self.hit_set(i, h, h.force.to_string());
        }
        let grid = f32::from(GRIDS[usize::from(self.play.grid)]);
        let (u, least) = if m.shift {
            (1.0, f32::from(Rhythm::SHORT))
        } else {
            (grid, grid)
        };
        let snap = |v: f32| (v / u).round() * u;
        let by = (x - x0) / r.w.max(1.0) * len;
        let (at, end) = (f32::from(h.at), f32::from(h.end()));
        if grab == Grab::Move {
            h.at = snap(at + by).clamp(0.0, len - least) as u16;
            let says = place_name(h.at);
            return self.hit_set(i, h, says);
        }
        // Un coup neuf s'etend jusqu'a la case sous la souris.
        let end = match grab {
            Grab::New => snap((x - r.x) / r.w.max(1.0) * len + u / 2.0),
            _ => snap(end + by),
        };
        h.len = (end - at).clamp(least.min(len - at), len - at) as u16;
        self.hit_set(i, h, len_name(h.len))
    }

    /// La longueur du rythme montre.
    pub fn rhythm_len(&self) -> u16 {
        self.play.rhythm.len
    }

    /// Les pixels que la tete du rythme parcourt en un seizieme.
    pub(crate) fn hits_speed(&self) -> Option<f64> {
        let r = self.rect_of(&Ctl::Play(P::Hits))?;
        let steps = f64::from(self.play.rhythm.len) / f64::from(Rhythm::STEP);
        Some(f64::from(r.w) / steps)
    }

    /// Ou tomberait un accord lache la.
    fn place_at(&self, x: f32, y: f32) -> Option<Place> {
        let r = self.rect_of(&Ctl::Play(P::Line))?;
        let m = 10.0 * self.scale;
        if x < r.x - m || x > r.right() + m || y < r.y - m || y > r.bottom() + m {
            return None;
        }
        let p = &self.chord.prog;
        let (sx, w) = self.play_strip()?;
        let total = p.total();
        let end = Place {
            i: p.list.len(),
            ins: true,
        };
        if total == 0 || x > sx + w {
            return Some(end);
        }
        let t = ((x - sx) / w).clamp(0.0, 1.0) * total as f32;
        let i = p.at((t as u32).min(total - 1))?;
        let f = (t - p.start(i) as f32) / f32::from(p.list[i].n);
        Some(if f < 0.22 {
            Place { i, ins: true }
        } else if f > 0.78 {
            Place {
                i: i + 1,
                ins: true,
            }
        } else {
            Place { i, ins: false }
        })
    }

    pub(crate) fn play_drag(&mut self, g: G, x: f32, y: f32, mods: Mods) -> Option<Act> {
        match g {
            G::Hit { .. } => self.hit_drag(g, x, y, mods),
            G::Pad {
                c,
                i,
                x0,
                y0,
                moved,
            } => {
                if !moved && (x - x0).hypot(y - y0) < 7.0 * self.scale {
                    return None;
                }
                self.drag = Some(Drag::Play(G::Pad {
                    c,
                    i,
                    x0,
                    y0,
                    moved: true,
                }));
                self.play.ghost = Some((x, y, c));
                self.play.place = self.place_at(x, y);
                self.mark();
                Some(Act::Changed)
            }
        }
    }

    pub(crate) fn play_up(&mut self, g: G) -> Option<Act> {
        self.mark();
        match g {
            G::Hit { grab, tall, .. } => {
                self.play.hot = None;
                // Un clic sur un coup, sans le tirer : rien.
                let same =
                    grab != Grab::New && tall.is_none() && self.play.rhythm == self.play.from;
                Some(if same {
                    Act::Changed
                } else {
                    Act::SeqHits(Box::new(self.play.rhythm.clone()), true)
                })
            }
            G::Pad { c, moved, .. } => {
                let at = self.play.place.take();
                self.play.ghost = None;
                if let (true, Some(at)) = (moved, at) {
                    let a = self.play_place(c, at);
                    self.pending.extend(a);
                }
                Some(Act::Hear(Hear::Off))
            }
        }
    }

    /// Le geste s'arrete sans lacher : un coup reste ou il est.
    pub(crate) fn play_cancel(&mut self, g: G) -> Option<Act> {
        if let G::Hit { .. } = g {
            return self.play_up(g);
        }
        self.play.ghost = None;
        self.play.place = None;
        self.mark();
        Some(Act::Hear(Hear::Off))
    }

    /// Un accord se pose dans la suite.
    fn play_place(&mut self, c: Chord, at: Place) -> Option<Act> {
        let mut p = self.chord.prog.clone();
        if at.ins {
            if p.list.len() >= chords::MAX {
                return None;
            }
            p.list.insert(at.i, c.long(LENS[self.play.len as usize]));
        } else {
            let x = p.list.get_mut(at.i)?;
            *x = c.long(x.n);
        }
        self.play.sel = Some(at.i);
        self.play_put(p)
    }

    /// La suite du panneau s'ecrit ; la premiere fois, les accords
    /// s'allument et la boucle les suit.
    fn play_put(&mut self, mut p: chords::Prog) -> Option<Act> {
        if self.chord.prog.list.is_empty() && !p.list.is_empty() {
            p.on = true;
            if !self.play.on {
                self.pending
                    .push(Act::Click(Ctl::Play(P::On), Mods::default()));
            }
        }
        self.chord_put(p)
    }

    /// REC : un accord vient d'etre joue, a la place `at` de la suite
    /// (seiziemes ; aucune : rien ne tourne).
    pub fn play_record(&mut self, c: Chord, at: Option<f64>) -> Option<Act> {
        let mut p = self.chord.prog.clone();
        let len = LENS[self.play.len as usize];
        self.play.sel = chords::record(&mut p.list, self.play.sel, at, len, c);
        self.mark();
        self.play_put(p)
    }

    /// Un bouton du panneau, au lacher. `None` : pas pour lui.
    pub(crate) fn play_click(&mut self, c: &Ctl) -> Option<Option<Act>> {
        let Ctl::Play(c) = *c else { return None };
        let ask = |p: P| Some(Some(Act::Click(Ctl::Play(p), Mods::default())));
        let mut p = self.chord.prog.clone();
        let mut h = self.play.hands.clone();
        match c {
            P::Start | P::On | P::Global | P::From(_) | P::Col(_) | P::RollHits => return ask(c),
            P::Rec => self.play.rec = !self.play.rec,
            P::Roll => {
                self.play.sel = None;
                // Les premiers accords : on veut les entendre.
                if p.list.is_empty() && !self.play.on {
                    self.pending
                        .push(Act::Click(Ctl::Play(P::On), Mods::default()));
                }
                return Some(Some(Act::Click(Ctl::Chord(C::Roll), Mods::default())));
            }
            P::Take(i) => {
                let t = &mut self.play.take;
                match i {
                    0 => t.chords = !t.chords,
                    _ => t.looped = !t.looped,
                }
                // L'un des deux, toujours.
                if !t.chords && !t.looped {
                    *t = Take {
                        chords: i != 0,
                        looped: i == 0,
                    };
                }
            }
            P::Len(i) => self.play.len = i.min(2),
            P::Add if p.list.len() < chords::MAX => {
                let c = chords::next(&p.list).long(LENS[self.play.len as usize]);
                p.list.push(c);
                self.play.sel = Some(p.list.len() - 1);
                return Some(self.play_put(p));
            }
            P::Inv(_) | P::Spread(_) => {
                let i = self.play.sel;
                match (c, i.and_then(|i| p.list.get_mut(i))) {
                    (P::Inv(k), Some(x)) => *x = x.at_inv(k.checked_sub(1)),
                    (P::Spread(k), Some(x)) => x.spr = Some(Spread::ALL[usize::from(k.min(2))]),
                    (P::Inv(k), None) => h.inv = k.checked_sub(1),
                    (P::Spread(k), None) => h.spread = Spread::ALL[usize::from(k.min(2))],
                    _ => {}
                }
                if i.is_none() {
                    p.hands = h.bits();
                }
                if !p.list.is_empty() {
                    let a = self.hear_cell(i.unwrap_or(0));
                    self.pending.extend(a);
                }
                return Some(self.chord_put(p));
            }
            P::All => self.play.sel = None,
            P::Lift(up) | P::Step(up) => {
                let i = self.play.sel?;
                let (key, v) = (self.chord.key?, p.list.get(i)?);
                let now = key.voices(&p.list, &h);
                if let Some(x) = key.step(v, &now[i], up) {
                    p.list[i] = x;
                    let a = self.hear_cell(i);
                    self.pending.extend(a);
                    return Some(self.chord_put(p));
                }
            }
            P::Oct(up) if self.play.sel.is_some() => {
                let i = self.play.sel?;
                let x = p.list.get_mut(i)?;
                x.oct = (x.oct + if up { 1 } else { -1 }).clamp(-2, 2);
                let a = self.hear_cell(i);
                self.pending.extend(a);
                return Some(self.chord_put(p));
            }
            P::Grid(i) => self.play.grid = i.min(4),
            P::Span(i) => {
                let r = self
                    .play
                    .rhythm
                    .stretched(Rhythm::LENS[usize::from(i.min(2))]);
                self.mark();
                return Some(Some(Act::SeqHits(Box::new(r), true)));
            }
            P::Bass | P::Oct(_) | P::How(_) => {
                match c {
                    P::Bass => h.bass = !h.bass,
                    P::Oct(up) => h.oct = (h.oct + if up { 1 } else { -1 }).clamp(-2, 2),
                    P::How(i) => h.how = How::ALL[usize::from(i.min(2))],
                    _ => {}
                }
                p.hands = h.bits();
                return Some(self.chord_put(p));
            }
            _ => {}
        }
        self.mark();
        Some(Some(Act::Changed))
    }
}

/// Ce que la ligne dessine : les accords comme un clip les ecrirait, la
/// boucle dessous si on l'entend.
fn drawn(of: (Pattern, bool, f64)) -> Drawn {
    let (p, looped, bpm) = &of;
    let total = p.prog().total() as f32;
    let bars = |r: seqclip::Rendered, tr: f32| -> Vec<Bar> {
        r.notes
            .iter()
            .map(|n| (n.start as f32 * 4.0, (n.start + n.len) as f32 * 4.0, n))
            .filter(|n| n.0 < total)
            .map(|(a, b, n)| (a, b, f32::from(n.pitch) - tr))
            .collect()
    };
    let chords = bars(seqclip::render_chords(p, 0, *bpm), 0.0);
    let looped = if *looped && total > 0.0 {
        let take = Take {
            chords: false,
            looped: true,
        };
        // Des tours de boucle jusqu'au bout de la suite.
        let one = seqclip::clip(p, 0, take, *bpm);
        let step = one.beats as f32 * 4.0 / one.steps.max(1) as f32;
        let steps = (total / step.max(0.01)).ceil().min(4096.0) as usize;
        bars(seqclip::render_span(p, 0, 0, steps), 0.0)
    } else {
        Vec::new()
    };
    // Do 1 a re 6 ; plus large quand des notes en sortent.
    let (mut lo, mut hi) = (34.0f32, 86.0f32);
    for (_, _, m) in chords.iter().chain(&looped) {
        lo = lo.min(m - 2.0);
        hi = hi.max(m + 2.0);
    }
    Drawn {
        of,
        chords,
        looped,
        span: (lo, hi),
    }
}

// ---------------------------------------------------------------------------
// Le panneau
// ---------------------------------------------------------------------------

/// La couleur d'un bouton a part.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tint {
    Plain,
    /// REC.
    Red,
    /// ROLL : toujours l'accent.
    Accent,
}

/// L'aspect de ses elements (`Look::Play`).
#[derive(Clone, Debug, PartialEq)]
pub enum PLook {
    Btn {
        label: String,
        icon: Option<Icon>,
        on: bool,
        enabled: bool,
        bold: bool,
        tint: Tint,
        /// La premiere et la derniere part d'un choix (seul : les deux).
        ends: (bool, bool),
    },
    Pat {
        n: u8,
        cur: bool,
        full: bool,
        next: bool,
        ring: bool,
    },
    Pill(String),
    Pad {
        name: String,
        roman: String,
        key: &'static str,
        tint: Color,
        lit: bool,
    },
    /// Un point de couleur et un nom.
    Dot {
        name: String,
        tint: Color,
    },
    /// L'octave, entre ses deux boutons.
    Oct(String),
    /// Le numero d'une mesure.
    Mark(u32),
    /// Le creux de la ligne (`rec` : on y ecrit).
    Line {
        rec: bool,
    },
    Cell {
        name: String,
        roman: String,
        len: String,
        tint: Color,
        /// Debut et fin (0..1 de la case), hauteur (0 en haut, 1 en bas).
        chords: Vec<Bar>,
        looped: Vec<Bar>,
        /// Les barres de mesure (0..1 de la case).
        bars: Vec<f32>,
        live: bool,
        sel: bool,
    },
    Edge,
    Plus,
    Head {
        rec: bool,
    },
    /// Ou tomberait l'accord (`ins` : un trait entre deux).
    Place {
        ins: bool,
    },
    Ghost {
        name: String,
        tint: Color,
    },
    /// Comment l'accord part : ses quatre notes (debut, fin, 0..1).
    How {
        notes: [(f32, f32); 4],
        tint: Color,
    },
    /// La bande des coups : ses traits de grille, ses temps (0..1).
    Lane {
        grid: Vec<f32>,
        beats: Vec<f32>,
    },
    /// Un coup : sa force (0..1), s'il tombe sur un temps, ce qu'il dit
    /// quand on le tire.
    Hit {
        v: f32,
        beat: bool,
        says: Option<String>,
    },
    /// Un cran plus haut, plus bas, dans un accord.
    Nudge(bool),
    /// Le clavier (do 1 a do 6) et ses notes qui sonnent.
    Keys {
        on: Vec<u8>,
        tint: Color,
    },
}

const KEY_NAMES: [&str; 12] = [
    "C",
    "D",
    "E",
    "F",
    "G",
    "A",
    "B",
    "C\u{266f}",
    "D\u{266f}",
    "F\u{266f}",
    "G\u{266f}",
    "A\u{266f}",
];

fn item(b: &mut B, r: R, c: Option<P>, l: PLook, tip: &str) {
    let ctl = c.map_or(Ctl::None, Ctl::Play);
    b.push(r, ctl, Look::Play(Box::new(l)), tip);
}

/// Un bouton simple.
fn btn(label: &str, on: bool) -> PLook {
    PLook::Btn {
        label: label.into(),
        icon: None,
        on,
        enabled: true,
        bold: false,
        tint: Tint::Plain,
        ends: (true, true),
    }
}

fn with(l: PLook, ic: Option<Icon>, heavy: bool, of: Tint) -> PLook {
    match l {
        PLook::Btn {
            label,
            on,
            enabled,
            ends,
            ..
        } => PLook::Btn {
            label,
            icon: ic,
            on,
            enabled,
            bold: heavy,
            tint: of,
            ends,
        },
        l => l,
    }
}

/// Des parts qui se touchent : (nom, allumee, controle, infobulle).
fn seg(b: &mut B, r: R, parts: &[(&str, bool, P, &str)], ws: &[f32]) {
    let all: f32 = ws.iter().sum();
    let mut x = r.x;
    for (i, (l, on, c, tip)) in parts.iter().enumerate() {
        let end = r.x + r.w * ws[..=i].iter().sum::<f32>() / all;
        let look = PLook::Btn {
            label: (*l).into(),
            icon: None,
            on: *on,
            enabled: true,
            bold: false,
            tint: Tint::Plain,
            ends: (i == 0, i + 1 == parts.len()),
        };
        item(b, R::new(x, r.y, end - x, r.h), Some(*c), look, tip);
        x = end;
    }
}

/// « A Minor » : la tonalite des accords.
fn key_label(j: &Js) -> String {
    let sc = j.r(7).round().clamp(0.0, 15.0) as usize;
    if sc == 0 {
        return "Chromatic".into();
    }
    let root = j.r(6).round().clamp(0.0, 11.0) as usize;
    format!("{} {}", ROOTS[root], SCALES[sc + 1])
}

/// Le panneau ; rend la hauteur de ce qu'il pose.
pub(crate) fn panel(b: &mut B, v: &View, d: &Data, r: R) -> f32 {
    let tk = b.tk;
    b.push(r, Ctl::None, Look::Clip(ZONE), "");
    b.clip = Some(ZONE);
    b.dy = v.scroll[ZONE as usize];
    let h = match (d.seq, v.chord.key) {
        (Some(j), Some(key)) => body(b, v, d, j, &key, r),
        _ => {
            let w = b.chip_w("ADD CHORDS", F::Label);
            b.button(
                R::new(r.x + tk.s(8.0), r.y + tk.s(8.0), w, tk.h.md),
                Ctl::Play(P::Start),
                "ADD CHORDS",
                None,
                false,
                "Play chords on this track, and chain them",
            );
            tk.s(8.0) * 2.0 + tk.h.md
        }
    };
    b.clip = None;
    b.dy = 0.0;
    h
}

fn body(b: &mut B, v: &View, d: &Data, j: &Js, key: &chords::Key, outer: R) -> f32 {
    let tk = b.tk;
    let s = |x: f32| tk.s(x);
    let ui = &v.play;
    let prog = &v.chord.prog;
    let hands = &ui.hands;
    let gap = s(9.0);
    let (x0, w) = (outer.x + s(8.0), (outer.w - s(16.0)).max(0.0));
    // Assez large : trois colonnes, comme la maquette ; sinon les reglages
    // des cotes passent en rangees.
    let wide = w >= s(620.0);
    let mut y = outer.y + s(8.0);

    // ---- En haut : jouer, la tonalite, la boucle, Global, ROLL -------------
    let fl = flags(j);
    let on = fl & player::PLAYER_ON != 0;
    let glob = fl & player::PLAYER_GLOBAL != 0;
    let looped = j.r(0) > 0.5;
    let run = j.r(1) > 0.5;
    let can = (on || looped) && j.r(2).round() as i32 != 1;
    let bh = s(24.0);
    let tw = |l: &str, pad: f32| (tk.text_w(F::LabelBold, l) + s(pad)).ceil();
    let kl = key_label(j);
    let other = d.chords.global;
    let from = other.map(|n| (n, tw("Track", 18.0), tw(n, 18.0).min(s(110.0))));
    let (gw, rw) = (tw("Global", 17.0 + 18.0), tw("ROLL", 17.0 + 20.0));
    let mut fl = Flow::new(x0, y, w, bh, s(4.0));
    let r = fl.place(tw("OFF", 20.0));
    let look = with(
        btn(if on { "ON" } else { "OFF" }, on),
        None,
        true,
        Tint::Plain,
    );
    item(b, r, Some(P::On), look, "The chords play, or stay silent");
    let r = fl.place(s(58.0));
    let (l, ic) = if run && can {
        ("STOP", Icon::Stop)
    } else {
        ("PLAY", Icon::Play)
    };
    let look = match with(btn(l, run && can), Some(ic), false, Tint::Plain) {
        PLook::Btn {
            label,
            icon,
            on,
            bold,
            tint,
            ends,
            ..
        } => PLook::Btn {
            label,
            icon,
            on,
            enabled: can,
            bold,
            tint,
            ends,
        },
        l => l,
    };
    b.push(
        r,
        Ctl::JsToggle(SEQ, 1),
        Look::Play(Box::new(look)),
        "Hear the chords while REAPER is stopped",
    );
    let r = fl.place(s(52.0));
    item(
        b,
        r,
        Some(P::Rec),
        with(btn("REC", ui.rec), Some(Icon::Circle), true, Tint::Red),
        "What you play is written: at the beat you hear, or one chord after the other when stopped",
    );
    fl.x += s(4.0);
    let r = fl.place((tk.text_w(F::LabelSemi, &kl) + s(30.0)).ceil());
    b.push(
        r,
        Ctl::JsMenu(SEQ, 7),
        Look::Menu {
            label: kl,
            on: false,
            enabled: true,
            small: false,
        },
        "The key: every chord follows it",
    );
    let r = fl.place(tw("Seq", 17.0 + 18.0));
    b.push(
        r,
        Ctl::JsToggle(SEQ, 0),
        Look::Play(Box::new(with(
            btn("Seq", looped),
            Some(Icon::Bars),
            false,
            Tint::Plain,
        ))),
        "The sequencer's loop, under the same chords",
    );
    // A droite quand la place y est, sinon a la suite.
    let need = gw + s(4.0) + rw + from.map_or(0.0, |f| f.1 + f.2 + s(8.0));
    if fl.room() >= need {
        fl.x = x0 + w - need;
    }
    if let Some((name, a, z)) = from {
        let r = fl.place(a + z);
        let f = follows(d, j);
        from_seg(b, r, name, f, &[a, z]);
        fl.x += s(4.0);
    }
    let r = fl.place(gw);
    let who = match d.chords.followers {
        [] => "Lend these chords to the other tracks".to_string(),
        [a] => format!("{a} follows these chords"),
        l => format!("{} follow these chords", l.join(" + ")),
    };
    item(
        b,
        r,
        Some(P::Global),
        with(btn("Global", glob), Some(Icon::Globe), false, Tint::Plain),
        &who,
    );
    let r = fl.place(rw);
    item(
        b,
        r,
        Some(P::Roll),
        with(btn("ROLL", true), Some(Icon::Dices), true, Tint::Accent),
        "Random chords in the key. Their lengths stay",
    );
    y = fl.bottom() + gap;

    // ---- Les patterns, le clip ---------------------------------------------
    let ph = s(22.0);
    let mut fl = Flow::new(x0, y, w, ph, s(2.0));
    let r = fl.place(s(54.0));
    b.text(r, "PATTERN", F::CapsSm, tk.c.dim, Align::Left);
    let cur = j.r(player::PAT).round() as i64;
    let mask = j.r(player::MASK) as u64;
    let next = j.r(221).round() as i64;
    for k in 0..16u8 {
        let r = fl.place(s(21.0));
        item(
            b,
            R::new(r.x, r.y, r.w, s(21.0)),
            Some(P::Pattern(k)),
            PLook::Pat {
                n: k + 1,
                cur: cur == i64::from(k),
                full: mask & (1 << k) != 0,
                next: next == i64::from(k),
                ring: ui.multi.len() > 1 && ui.multi.contains(&k),
            },
            "Click: play · Ctrl+click: choose several · drag: a MIDI clip · right-click: more",
        );
    }
    let clip = {
        let l: Vec<String> = v.play_clip().iter().map(|k| (k + 1).to_string()).collect();
        format!("Clip {}", l.join(" + "))
    };
    let (cw, lw) = (tw("Chords", 18.0), tw("Loop", 18.0));
    let pw = (tk.text_w(F::LabelSemi, &clip) + s(32.0)).ceil();
    let need = cw + lw + s(4.0) + pw;
    if fl.room() >= need {
        fl.x = x0 + w - need;
    }
    let r = fl.place(cw + lw);
    seg(
        b,
        r,
        &[
            (
                "Chords",
                ui.take.chords,
                P::Take(0),
                "The chords, in the clip",
            ),
            (
                "Loop",
                ui.take.looped,
                P::Take(1),
                "The Seq loop, in the clip",
            ),
        ],
        &[cw, lw],
    );
    fl.x += s(2.0);
    let r = fl.place(pw);
    item(
        b,
        r,
        Some(P::Clip),
        PLook::Pill(clip),
        "Drag into the Session or the arrangement: a MIDI clip. Several patterns: end to end · right-click: send",
    );
    y = fl.bottom() + gap;

    // ---- Ce qui s'etire : la ligne d'abord ----------------------------------
    // La maquette : 152, 160, 112, 64. Plus bas, chacun rend ce qu'il peut,
    // le jeu d'abord.
    let left = outer.bottom() - s(8.0) - y;
    let full = s(152.0 + 160.0 + 74.0 + 64.0) + 3.0 * gap;
    let (mut pads_h, mut line_h, mut keys_h) = (s(152.0), s(160.0), s(64.0));
    let mut hh = s(74.0);
    if wide {
        let how = (left - full).clamp(0.0, s(38.0));
        hh += how;
        let more = left - full - how;
        line_h += more.clamp(-s(46.0), s(160.0));
        if more > s(160.0) {
            pads_h += (more - s(160.0)).min(s(60.0));
        }
        let less = (-more - s(46.0)).max(0.0);
        let k = less.min(s(18.0));
        pads_h -= k;
        keys_h -= (less - k).min(s(20.0));
    }
    let side = if wide { s(86.0) } else { 0.0 };
    let rside = if wide { s(148.0) } else { 0.0 };
    let cg = if wide { s(10.0) } else { 0.0 };
    let (mx, mw) = (x0 + side + cg, w - side - rside - 2.0 * cg);
    let rx = x0 + w - rside;

    // ---- Les pads ------------------------------------------------------------
    let col = col_of(j);
    let cur_c = ui.sel.and_then(|i| prog.list.get(i));
    let cols = [
        "Three notes",
        "With the seventh",
        "With the ninth",
        "Suspended: neither major nor minor",
    ];
    let col_part = |i: usize| {
        let c = Col::ALL[i];
        (c.label(), c == col, P::Col(i as u8), cols[i])
    };
    let inv = match cur_c {
        Some(c) => c.own_inv().or(hands.inv),
        None => hands.inv,
    };
    let invs: Vec<(&str, bool, P, &str)> = [
        ("Auto", "The notes move as little as possible"),
        ("R", "The root at the bottom"),
        ("1", "The third at the bottom"),
        ("2", "The fifth at the bottom"),
        ("3", "The seventh at the bottom"),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (l, tip))| {
        let on = inv.map_or(0, |k| usize::from(k) + 1) == i;
        (l, on, P::Inv(i as u8), tip)
    })
    .collect();
    let spr = cur_c.and_then(|c| c.spr).unwrap_or(hands.spread);
    let sprs: Vec<(&str, bool, P, &str)> = [
        "Close together",
        "The second note goes up an octave",
        "Wide open",
    ]
    .into_iter()
    .enumerate()
    .map(|(i, tip)| {
        let x = Spread::ALL[i];
        (x.label(), x == spr, P::Spread(i as u8), tip)
    })
    .collect();
    let dot = PLook::Dot {
        name: cur_c.map_or("All chords".into(), |c| key.name(c)),
        tint: cur_c.map_or(tk.c.faint, |c| chordui::color(key, c)),
    };
    let oct = cur_c.map_or(hands.oct, |c| c.oct);
    let oct = format!("{}{oct} oct", if oct > 0 { "+" } else { "" });
    // Un accord choisi : ses crans, a la place de la basse de tous.
    let bass = |b: &mut B, r: R| {
        if cur_c.is_some() {
            for (up, tip) in [
                (false, "Lower, one note at a time"),
                (true, "Higher, one note at a time"),
            ] {
                let ic = if up {
                    Icon::ChevronUp
                } else {
                    Icon::ChevronDown
                };
                let look = match with(btn("", false), Some(ic), false, Tint::Plain) {
                    PLook::Btn {
                        label,
                        icon,
                        on,
                        enabled,
                        bold,
                        tint,
                        ..
                    } => PLook::Btn {
                        label,
                        icon,
                        on,
                        enabled,
                        bold,
                        tint,
                        ends: (!up, up),
                    },
                    l => l,
                };
                let half = (r.w / 2.0).round();
                let (x, w) = if up {
                    (r.x + half, r.w - half)
                } else {
                    (r.x, half)
                };
                item(b, R::new(x, r.y, w, r.h), Some(P::Step(up)), look, tip);
            }
            return;
        }
        item(
            b,
            r,
            Some(P::Bass),
            btn("Bass", hands.bass),
            "The root, an octave below",
        );
    };
    let all = |b: &mut B, r: R| {
        item(
            b,
            r,
            Some(P::All),
            btn("All", false),
            "Back to all the chords",
        );
    };
    let octave = |b: &mut B, r: R| {
        item(b, r, None, PLook::Oct(oct.clone()), "");
        let e = s(20.0);
        for (up, x) in [(false, r.x), (true, r.right() - e)] {
            b.push(
                R::new(x, r.y, e, r.h),
                Ctl::Play(P::Oct(up)),
                Look::Panel(crate::build::Shade::Nothing),
                if up { "An octave up" } else { "An octave down" },
            );
        }
    };
    let ch = s(22.0);
    if wide {
        let mut cy = y + s(42.0).min(pads_h - s(97.0));
        for i in 0..4 {
            let p = col_part(i);
            item(b, R::new(x0, cy, side, ch), Some(p.2), btn(p.0, p.1), p.3);
            cy += ch + s(3.0);
        }
        let aw = if cur_c.is_some() { s(28.0) } else { 0.0 };
        item(b, R::new(rx, y, rside - aw, s(16.0)), None, dot, "");
        if cur_c.is_some() {
            all(b, R::new(rx + rside - aw, y - s(1.0), aw, s(18.0)));
        }
        let mut cy = y + s(21.0);
        for (name, parts, ws) in [
            ("Inversion", &invs, &[1.6, 1.0, 1.0, 1.0, 1.0][..]),
            ("Spread", &sprs, &[1.0, 1.0, 1.0][..]),
        ] {
            let nr = R::new(rx, cy, rside, s(13.0));
            b.text(nr, name, F::Small, tk.c.label, Align::Left);
            seg(b, R::new(rx, cy + s(15.0), rside, ch), parts, ws);
            cy += s(42.0);
        }
        cy += s(2.0);
        let bw = ((rside - s(4.0)) / 2.3).round();
        bass(b, R::new(rx, cy, bw, ch));
        octave(b, R::new(rx + bw + s(4.0), cy, rside - bw - s(4.0), ch));
    } else {
        let mut fl = Flow::new(x0, y, w, ch, s(6.0));
        let r = fl.place(s(168.0).min(w));
        seg(b, r, &[0, 1, 2, 3].map(col_part), &[1.0; 4]);
        let r = fl.place(s(148.0).min(w));
        seg(b, r, &invs, &[1.6, 1.0, 1.0, 1.0, 1.0]);
        let r = fl.place(s(148.0).min(w));
        seg(b, r, &sprs, &[1.0; 3]);
        let r = fl.place(s(44.0));
        bass(b, r);
        let r = fl.place(s(84.0));
        octave(b, r);
        if cur_c.is_some() {
            let r = fl.place(s(28.0));
            all(b, r);
        }
        y = fl.bottom() + gap;
    }
    let live = v.chord_live().filter(|_| ui.runs);
    let held = d.chords.held;
    let down = v.pad_down();
    let pads = key.pads(col);
    let step = mw / 7.0;
    for (i, c) in pads.iter().enumerate() {
        let lit = match (down, held) {
            (Some(k), _) => usize::from(k) == i,
            (_, Some(h)) => key.same(&h, c),
            _ => live.is_some_and(|k| key.same(&prog.list[k], c)),
        };
        let (r, roman) = if i < 7 {
            (
                R::new(
                    mx + step * i as f32 + s(2.0),
                    y + s(40.0),
                    step - s(4.0),
                    pads_h - s(40.0),
                ),
                key.roman(c),
            )
        } else {
            let bw = s(92.0).min(step * 0.9);
            let at = [1.0, 2.0, 4.0, 5.0, 6.0][i - 7];
            (
                R::new(mx + step * at - bw / 2.0, y, bw, s(36.0)),
                String::new(),
            )
        };
        item(
            b,
            r,
            Some(P::Pad(i as u8)),
            PLook::Pad {
                name: key.name(c),
                roman,
                key: KEY_NAMES[i],
                tint: chordui::color(key, c),
                lit,
            },
            "Hold: hear it · drag into the line: put it there · the letter: its key on a MIDI keyboard",
        );
    }
    y += pads_h + gap;

    // ---- La ligne ------------------------------------------------------------
    let len_part = |i: usize| {
        (
            LEN_NAMES[i],
            usize::from(ui.len) == i,
            P::Len(i as u8),
            "The length of a chord you put down",
        )
    };
    if wide {
        let mut cy = y + s(16.0);
        let nr = R::new(x0, cy, side, s(13.0));
        b.text(nr, "Next chord", F::Small, tk.c.label, Align::Left);
        cy += s(16.0);
        for i in 0..3 {
            let p = len_part(i);
            item(b, R::new(x0, cy, side, ch), Some(p.2), btn(p.0, p.1), p.3);
            cy += ch + s(3.0);
        }
    } else {
        let mut fl = Flow::new(x0, y, w, ch, s(6.0));
        let r = fl.place(tk.text_w(F::Small, "Next chord").ceil() + s(2.0));
        b.text(r, "Next chord", F::Small, tk.c.label, Align::Left);
        let r = fl.place(s(168.0).min(w));
        seg(b, r, &[0, 1, 2].map(len_part), &[1.0; 3]);
        y = fl.bottom() + s(4.0);
    }
    line(b, v, key, R::new(mx, y, x0 + w - mx, line_h));
    y += line_h + gap;

    // ---- Comment ils partent --------------------------------------------------
    let tips = [
        "The chord holds",
        "The notes follow each other, like a strum",
        "A rhythm: where each hit falls, how long, how hard",
    ];
    let how_part = |i: usize| {
        let h = How::ALL[i];
        (h.label(), h == hands.how, P::How(i as u8), tips[i])
    };
    let knobs_w = s(148.0);
    let (wx, ww, kx) = if wide {
        let mut cy = y;
        for i in 0..3 {
            let p = how_part(i);
            item(b, R::new(x0, cy, side, ch), Some(p.2), btn(p.0, p.1), p.3);
            cy += ch + s(3.0);
        }
        (mx, mw, rx)
    } else {
        let hw = s(168.0).min(w);
        seg(
            b,
            R::new(x0, y, hw, ch),
            &[0, 1, 2].map(how_part),
            &[1.0; 3],
        );
        y += ch + s(4.0);
        if hands.how == How::Rhythm {
            rhythm_tools(b, ui, R::new(x0, y, w, ch));
            y += ch + s(5.0);
        }
        (x0, w - knobs_w - s(8.0), x0 + w - knobs_w)
    };
    let (now, tint) = sounding(v, d, key, live);
    let mut well = R::new(wx, y, ww, hh);
    if hands.how == How::Rhythm {
        if wide {
            rhythm_tools(b, ui, R::new(wx, y, ww, ch));
            let top = ch + s(5.0);
            well = R::new(wx, y + top, ww, hh - top);
        }
        let head = v.chord.head.filter(|_| live.is_some());
        lane(b, ui, well, head);
    } else {
        let end = 0.05 + 0.93 * (0.35 + 0.65 * hands.gate as f32);
        let lag = match hands.how {
            How::Strum => 0.01 + 0.07 * hands.strum as f32,
            _ => 0.0,
        };
        let notes = [0.0, 1.0, 2.0, 3.0].map(|i| (0.015 + i * lag, end));
        item(b, well, None, PLook::How { notes, tint }, "");
    }
    let kw = (knobs_w - s(4.0)) / 3.0;
    let ms = (hands.lag() * 1000.0).round();
    for (i, (name, val, tip)) in [
        (
            "Strum",
            format!("{ms:.0} ms"),
            "The time from one note to the next (Strum)",
        ),
        (
            "Gate",
            format!("{:.0} %", hands.gate * 100.0),
            "How long the chord holds",
        ),
        (
            "Velocity",
            format!("{}", hands.velocity(1.0)),
            "How hard the chords play",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let p = Pattern::param_of(at::HANDS + i);
        b.knob(
            R::new(kx + (kw + s(2.0)) * i as f32, y, kw, s(66.0)),
            Ctl::Js(SEQ, p),
            j.n(p),
            name,
            &val,
            true,
            false,
            tip,
        );
        if let Some(Look::Knob { size, .. }) = b.items.last_mut().map(|i| &mut i.look) {
            *size = s(36.0);
        }
    }
    y += hh + gap + s(1.0);

    // ---- Les notes ---------------------------------------------------------------
    item(
        b,
        R::new(x0, y, w, keys_h),
        None,
        PLook::Keys { on: now, tint },
        "",
    );
    y += keys_h;
    // L'accord qu'on tire, par-dessus.
    if let Some((x, gy, c)) = &ui.ghost {
        let name = key.name(c);
        let nw = (tk.text_w(F::Title, &name) * 1.2 + s(24.0)).ceil();
        let r = R::new(x + s(8.0), gy + s(6.0) + b.dy, nw, s(30.0));
        let x = r.x.min(outer.right() - nw).max(outer.x);
        item(
            b,
            R::new(x, r.y, r.w, r.h),
            None,
            PLook::Ghost {
                name,
                tint: chordui::color(key, c),
            },
            "",
        );
    }
    y - outer.y + s(8.0)
}

/// La grille, la longueur et le de du rythme, sur une rangee.
fn rhythm_tools(b: &mut B, ui: &PadUi, r: R) {
    let tk = b.tk;
    let s = |x: f32| tk.s(x);
    let grids: Vec<(&str, bool, P, &str)> = GRID_NAMES
        .iter()
        .enumerate()
        .map(|(i, l)| {
            let i = i as u8;
            (*l, ui.grid == i, P::Grid(i), "The grid · Shift: off it")
        })
        .collect();
    let spans: Vec<(&str, bool, P, &str)> = SPAN_NAMES
        .iter()
        .enumerate()
        .map(|(i, l)| {
            let on = ui.rhythm.len == Rhythm::LENS[i];
            (*l, on, P::Span(i as u8), "The length of the rhythm")
        })
        .collect();
    let die = R::new(r.right() - s(26.0), r.y, s(26.0), r.h);
    let gw = [1.0, 1.05, 1.0, 1.15, 1.0];
    let (gr, sr) = if r.w >= s(540.0) {
        let lw = s(162.0);
        let sr = R::new(die.x - s(8.0) - lw, r.y, lw, r.h);
        let tw = tk.text_w(F::CapsSm, "LENGTH").ceil() + s(8.0);
        let (gl, sl) = (
            R::new(r.x, r.y, s(33.0), r.h),
            R::new(sr.x - tw, r.y, tw, r.h),
        );
        b.text(gl, "GRID", F::CapsSm, tk.c.dim, Align::Left);
        b.text(sl, "LENGTH", F::CapsSm, tk.c.dim, Align::Left);
        (R::new(gl.right(), r.y, s(240.0), r.h), sr)
    } else {
        let w = (die.x - r.x - 2.0 * s(6.0)).max(0.0);
        let g = (w * 0.58).round();
        (
            R::new(r.x, r.y, g, r.h),
            R::new(r.x + g + s(6.0), r.y, w - g, r.h),
        )
    };
    seg(b, gr, &grids, &gw);
    seg(b, sr, &spans, &[0.9, 1.0, 1.1]);
    item(
        b,
        die,
        Some(P::RollHits),
        with(btn("", true), Some(Icon::Dices), true, Tint::Accent),
        "A random rhythm, on this grid",
    );
}

/// La bande des coups ; `head` : la place dans la suite (seiziemes).
fn lane(b: &mut B, ui: &PadUi, r: R, head: Option<f64>) {
    let tk = b.tk;
    let s = |x: f32| tk.s(x);
    let (rh, len) = (&ui.rhythm, f32::from(ui.rhythm.len));
    let every = |u: u16| -> Vec<f32> {
        let l = (1..rh.len.div_ceil(u)).map(|k| f32::from(k * u) / len);
        l.collect()
    };
    let beat = 4 * Rhythm::STEP;
    item(
        b,
        r,
        Some(P::Hits),
        PLook::Lane {
            grid: every(GRIDS[usize::from(ui.grid)]),
            beats: every(beat),
        },
        "Click: a hit · drag: its length · Shift: off the grid",
    );
    for (i, h) in rh.hits.iter().enumerate().filter(|(_, h)| h.at < rh.len) {
        let x = r.x + r.w * f32::from(h.at) / len;
        let to = r.x + r.w * f32::from(h.end().min(rh.len)) / len;
        let w = (to - x - s(2.0)).max(2.0);
        let hot = ui.hot.as_ref().filter(|t| t.0 == h.at);
        item(
            b,
            R::new(x, r.y, w, r.h),
            Some(P::Hit(i as u8)),
            PLook::Hit {
                v: f32::from(h.force) / 127.0,
                beat: h.at % beat == 0,
                says: hot.map(|t| t.1.clone()),
            },
            "Sideways: move · up, down: force · its edge: length · Ctrl+drag: copy · Alt+click: remove",
        );
        let e = s(8.0).min(w * 0.4);
        b.push(
            R::new(x + w - e, r.y, e, r.h),
            Ctl::Play(P::HitEnd(i as u8)),
            Look::Panel(crate::build::Shade::Nothing),
            "Its length · Shift: off the grid",
        );
    }
    if let Some(at) = head {
        let f = (at * f64::from(Rhythm::STEP) / f64::from(len)).fract() as f32;
        let hr = R::new((r.x + r.w * f).round(), r.y, tk.sp.x2, r.h);
        item(b, hr, None, PLook::Head { rec: false }, "");
    }
}

/// « Track | <la piste Global> » : d'ou viennent les accords.
pub(crate) fn from_seg(b: &mut B, r: R, name: &str, follow: bool, ws: &[f32]) {
    seg(
        b,
        r,
        &[
            ("Track", !follow, P::From(false), "Chords from this track"),
            (
                name,
                follow,
                P::From(true),
                "Chords from the Global track: editing them here edits them there",
            ),
        ],
        ws,
    );
}

/// Les notes qu'on entend (sinon celles de l'accord choisi) et leur couleur.
fn sounding(v: &View, d: &Data, key: &chords::Key, live: Option<usize>) -> (Vec<u8>, Color) {
    let of = |i: usize| {
        let c = v.chord.prog.list.get(i)?;
        Some((v.play.all.get(i)?.clone(), chordui::color(key, c)))
    };
    if let Some(c) = &d.chords.held {
        return (d.chords.notes.to_vec(), chordui::color(key, c));
    }
    live.or(v.play.sel)
        .and_then(of)
        .unwrap_or((Vec::new(), rgb(0x1a, 0xbc, 0x98)))
}

/// La petite ligne de temps.
fn line(b: &mut B, v: &View, key: &chords::Key, r: R) {
    let tk = b.tk;
    let s = |x: f32| tk.s(x);
    let ui = &v.play;
    let prog = &v.chord.prog;
    let top = s(16.0);
    let well = R::new(r.x, r.y + top, r.w, r.h - top);
    let total = prog.total();
    // Un bord qu'on tire : l'echelle reste, il suit la souris.
    let span = match v.drag {
        Some(Drag::Chord(g)) if g.pad() => g.total().map_or(total, |t| total.max(t)),
        _ => total,
    }
    .max(1);
    let lw = r.w - s(40.0);
    let x_of = |at: f32| r.x + lw * at / span as f32;
    for i in 0..total.div_ceil(u32::from(chords::BAR)) {
        let x = x_of((i * u32::from(chords::BAR)) as f32);
        let mr = R::new(x, r.y, s(30.0), s(14.0));
        item(b, mr, None, PLook::Mark(i + 1), "");
    }
    item(b, well, Some(P::Line), PLook::Line { rec: ui.rec }, "");
    let live = v.chord_live().filter(|_| v.play.runs);
    let none = Vec::new();
    let (all, loops, (lo, hi)) = ui.drawn.as_ref().map_or((&none, &none, (34.0, 86.0)), |d| {
        (&d.chords, &d.looped, d.span)
    });
    let mut from = 0u32;
    for (i, c) in prog.list.iter().enumerate() {
        let to = from + u32::from(c.n);
        let (f, n) = (from as f32, f32::from(c.n));
        // Ce qui commence dans cet accord, dans sa case.
        let mine = |v: &Vec<Bar>, trim: f32| -> Vec<Bar> {
            v.iter()
                .filter(|x| x.0 >= f - 1e-3 && x.0 < to as f32 - 1e-3)
                .map(|x| {
                    let (a, z) = (x.0 - f, (x.1 - trim).min(to as f32 - 0.15) - f);
                    let y = 1.0 - (x.2 - lo) / (hi - lo);
                    ((a + 0.12) / n, z.max(a + 0.4) / n, y)
                })
                .collect()
        };
        let (a, z) = (x_of(f), x_of(to as f32));
        // Le renversement de tous se lit aussi dans son nom.
        let shown = c.at_inv(c.own_inv().or(ui.hands.inv));
        item(
            b,
            R::new(a, well.y, (z - a - s(3.0)).max(1.0), well.h),
            Some(P::Cell(i as u8)),
            PLook::Cell {
                name: key.name(&shown),
                roman: key.roman(c),
                len: chords::len_text(u32::from(c.n)),
                tint: chordui::color(key, c),
                chords: mine(all, 0.15),
                looped: mine(loops, 0.1),
                bars: (from + 1..to)
                    .filter(|g| g % u32::from(chords::BAR) == 0)
                    .map(|g| (g as f32 - f) / n)
                    .collect(),
                live: live == Some(i),
                sel: ui.sel == Some(i),
            },
            "Click: choose · up, down: its height · sideways: move · Ctrl+drag: copy · Alt+click: remove · right-click: more",
        );
        let ew = s(10.0).min((z - a) * 0.35);
        item(
            b,
            R::new(z - s(1.0) - ew, well.y, ew, well.h),
            Some(P::Edge(i as u8)),
            PLook::Edge,
            "Length, by beats · Shift: by sixteenths",
        );
        from = to;
    }
    // Les crans de l'accord choisi, pres de son bord.
    if let Some(i) = ui.sel.filter(|i| *i < prog.list.len()) {
        let to = x_of((prog.start(i) + u32::from(prog.list[i].n)) as f32);
        let room = to - x_of(prog.start(i) as f32);
        let (nw, nh) = (s(24.0), s(22.0));
        if room >= s(62.0) && well.h >= s(86.0) {
            let (x, y) = (to - s(3.0 + 10.0) - nw, well.bottom() - s(6.0) - 2.0 * nh);
            for (up, y, tip) in [
                (true, y, "Higher, one note at a time"),
                (false, y + nh, "Lower, one note at a time"),
            ] {
                let nr = R::new(x, y, nw, nh);
                item(b, nr, Some(P::Lift(up)), PLook::Nudge(up), tip);
            }
        }
    }
    let pw = if prog.list.is_empty() { r.w } else { s(34.0) };
    item(
        b,
        R::new(r.right() - pw, well.y, pw, well.h),
        Some(P::Add),
        PLook::Plus,
        "Add a chord",
    );
    if let Some(p) = ui.place {
        let at = x_of(prog.start(p.i) as f32);
        let w = match prog.list.get(p.i) {
            Some(c) if !p.ins => lw * f32::from(c.n) / span as f32 - s(3.0),
            _ => s(4.0),
        };
        let x = if p.ins { at - s(3.0) } else { at };
        let pr = R::new(x, well.y - s(2.0), w, well.h + s(4.0));
        item(b, pr, None, PLook::Place { ins: p.ins }, "");
    }
    if let Some(at) = v.chord.head.filter(|_| live.is_some()) {
        let x = x_of(at as f32).round();
        let hr = R::new(x, r.y, tk.sp.x2, r.h);
        item(b, hr, None, PLook::Head { rec: ui.rec }, "");
    }
}

// ---------------------------------------------------------------------------
// Le dessin
// ---------------------------------------------------------------------------

/// La force la plus faible d'un coup.
const WEAK: f32 = 6.0;

/// La longueur d'un coup, en valeur de note quand elle en a une.
fn len_name(n: u16) -> String {
    let of = [
        (768, "1 bar"),
        (384, "1/2"),
        (288, "1/4."),
        (192, "1/4"),
        (144, "1/8."),
        (128, "1/4T"),
        (96, "1/8"),
        (72, "1/16."),
        (64, "1/8T"),
        (48, "1/16"),
        (32, "1/16T"),
        (24, "1/32"),
    ];
    match of.iter().find(|x| x.0 == n) {
        Some(x) => x.1.into(),
        None => {
            let t = format!("{:.2}", f32::from(n) / f32::from(Rhythm::STEP));
            format!("{}/16", t.trim_end_matches('0').trim_end_matches('.'))
        }
    }
}

/// La place d'un coup : son temps, et ce qui en depasse (« 2 + .25 »).
fn place_name(at: u16) -> String {
    let beat = 4 * Rhythm::STEP;
    let (n, f) = (at / beat + 1, f32::from(at % beat) / f32::from(beat));
    if f == 0.0 {
        return n.to_string();
    }
    let t = format!("{f:.2}");
    format!("{n} + {}", t.trim_start_matches('0').trim_end_matches('0'))
}

/// L'encre sur une couleur d'accord.
const INK: Color = rgb(0x0b, 0x0c, 0x0e);
const RED: Color = rgb(0xd8, 0x45, 0x2f);
const RED_TEXT: Color = rgb(0xff, 0x9a, 0x88);
const WHITE: Color = rgb(0xff, 0xff, 0xff);

/// Une police a la taille de la maquette.
fn ft(tk: &Tokens, px: f32, weight: u16) -> Type {
    Type {
        font: Font::new(0, (px * tk.scale).round().max(6.0) as u16, weight),
        track: 0.0,
    }
}

/// La plus grande de ces tailles ou `s` tient dans `w`.
fn fitting(text: &mut TextCache, tk: &Tokens, s: &str, w: f32, px: &[f32], weight: u16) -> Type {
    let mut f = ft(tk, px[0], weight);
    for p in px {
        f = ft(tk, *p, weight);
        if text.measure(f.font, s) <= w {
            break;
        }
    }
    f
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw(
    cv: &mut Canvas<'_>,
    text: &mut TextCache,
    icons: &mut IconCache,
    tk: &Tokens,
    r: R,
    l: &PLook,
    hov: bool,
) {
    let c = &tk.c;
    let s = |x: f32| tk.s(x);
    match l {
        PLook::Btn {
            label,
            icon,
            on,
            enabled,
            bold,
            tint,
            ends,
        } => {
            let k = Corners::seg(ends.0, ends.1);
            let (bg, fg) = match (*tint, *on) {
                (Tint::Red, true) => (RED, WHITE),
                (_, true) => (c.accent, c.on_accent),
                (Tint::Red, false) => (c.raised, RED_TEXT),
                _ => (c.raised, c.bright),
            };
            let bg = if hov && *enabled { tk.hover(bg) } else { bg };
            let fg = if *enabled { fg } else { c.disabled };
            rrect_c(cv, r.x, r.y, r.w, r.h, tk.r.ctl, k, bg);
            let bw = if ends.1 { r.w } else { r.w + 1.0 };
            rline_c(cv, r.x, r.y, bw, r.h, tk.r.ctl, 1.0, k, c.seam);
            let f = tk.font(if *bold { F::LabelBold } else { F::LabelSemi });
            let Some(ic) = icon else {
                let w = r.w - 4.0;
                put(
                    text,
                    cv,
                    f,
                    r.x + 2.0,
                    r.y,
                    w,
                    r.h,
                    label,
                    fg,
                    Align::Center,
                );
                return;
            };
            let sz = match ic {
                Icon::Play | Icon::Stop | Icon::Circle => s(9.0),
                _ => s(12.0),
            };
            let lw = text.measure_t(f.font, label, f.track).ceil() + 1.0;
            let whole = if label.is_empty() {
                sz
            } else {
                sz + s(5.0) + lw
            };
            let x = (r.cx() - whole / 2.0).round();
            let iy = (r.cy() - sz / 2.0).round();
            icons.draw(cv, *ic, x, iy, sz as u16, fg, matches!(sz as u16, 0..=9));
            let tx = x + sz + s(5.0);
            put(text, cv, f, tx, r.y, lw, r.h, label, fg, Align::Left);
        }
        PLook::Pat {
            n,
            cur,
            full,
            next,
            ring,
        } => {
            let (bg, fg) = match (*cur, *full) {
                (true, _) => (c.accent, c.on_accent),
                (_, true) => (rgb(0x56, 0x56, 0x56), c.bright),
                _ => (c.panel.mix(c.field, 0.16), c.dim),
            };
            let bg = if hov { tk.hover(bg) } else { bg };
            let rr = tk.r.chip;
            if *ring {
                let d = s(2.0);
                let (w, h) = (r.w + 2.0 * d, r.h + 2.0 * d);
                rrect(cv, r.x - d, r.y - d, w, h, rr + d, c.bright);
            }
            rrect(cv, r.x, r.y, r.w, r.h, rr, bg);
            let line = if *next { c.accent } else { c.seam };
            rline(cv, r.x, r.y, r.w, r.h, rr, 1.0, line);
            let f = tk.font(if *cur || *full {
                F::SmallBold
            } else {
                F::Small
            });
            let t = n.to_string();
            put(text, cv, f, r.x, r.y, r.w, r.h, &t, fg, Align::Center);
        }
        PLook::Pill(label) => {
            let bg = if hov { tk.hover(c.field) } else { c.field };
            rrect(cv, r.x, r.y, r.w, r.h, tk.r.ctl, bg);
            rline(cv, r.x, r.y, r.w, r.h, tk.r.ctl, 1.0, c.accent);
            // La prise : deux colonnes de trois points.
            let d = 1.8 * tk.scale;
            for i in 0..6 {
                let (a, k) = ((i % 2) as f32, (i / 2) as f32);
                let x = r.x + s(6.0) + (2.5 + 4.0 * a) * tk.scale;
                let y = r.cy() + (k - 1.0) * 3.5 * tk.scale;
                rrect(cv, x - d / 2.0, y - d / 2.0, d, d, d / 2.0, c.accent);
            }
            let f = tk.font(F::LabelSemi);
            let x = r.x + s(21.0);
            let w = r.right() - s(6.0) - x;
            put(text, cv, f, x, r.y, w, r.h, label, c.bright, Align::Left);
        }
        PLook::Pad {
            name,
            roman,
            key,
            tint,
            lit,
        } => {
            let rr = tk.r.panel;
            if *lit {
                let d = s(3.0);
                let (w, h) = (r.w + 2.0 * d, r.h + 2.0 * d);
                rrect(cv, r.x - d, r.y - d, w, h, rr + d, c.bright);
            }
            let bg = if hov && !lit {
                tint.mix(c.bright, 0.14)
            } else {
                *tint
            };
            rrect(cv, r.x, r.y, r.w, r.h, rr, bg);
            let black = roman.is_empty();
            let kf = ft(tk, 11.0, 600);
            let kw = text.measure(kf.font, key).ceil() + 1.0;
            let x = r.x + s(10.0);
            let room = if black {
                r.right() - s(8.0) - kw - s(3.0) - x
            } else {
                r.right() - s(4.0) - x
            };
            let px: &[f32] = if black {
                &[14.0, 12.0, 11.0, 10.0]
            } else if name.chars().count() > 5 {
                &[18.0, 15.0, 13.0, 11.0, 10.0]
            } else {
                &[22.0, 18.0, 15.0, 13.0, 11.0]
            };
            let f = fitting(text, tk, name, room, px, 700);
            let (ny, nh) = if black {
                (r.y, r.h)
            } else {
                (r.y + s(9.0), s(27.0))
            };
            put(
                text,
                cv,
                f,
                x,
                ny,
                room + s(3.0),
                nh,
                name,
                INK,
                Align::Left,
            );
            let ky = if black {
                r.y
            } else {
                r.bottom() - s(7.0) - s(14.0)
            };
            let kh = if black { r.h } else { s(14.0) };
            let kx = r.right() - s(8.0) - kw;
            put(text, cv, kf, kx, ky, kw, kh, key, INK, Align::Right);
            if !black {
                let f = ft(tk, 12.0, 600);
                let w = (kx - x - 2.0).max(0.0);
                put(text, cv, f, x, ky, w, kh, roman, INK, Align::Left);
            }
        }
        PLook::Dot { name, tint } => {
            let d = s(8.0);
            rrect(cv, r.x, r.cy() - d / 2.0, d, d, d / 2.0, *tint);
            let f = tk.font(F::LabelSemi);
            let x = r.x + d + s(6.0);
            let w = r.right() - x;
            put(text, cv, f, x, r.y, w, r.h, name, c.bright, Align::Left);
        }
        PLook::Oct(t) => {
            rrect(cv, r.x, r.y, r.w, r.h, tk.r.ctl, c.raised);
            rline(cv, r.x, r.y, r.w, r.h, tk.r.ctl, 1.0, c.seam);
            let f = tk.font(F::Label);
            put(text, cv, f, r.x, r.y, r.w, r.h, t, c.bright, Align::Center);
            let f = tk.font(F::Body);
            let e = s(20.0);
            let rx = r.right() - e;
            let m = "\u{2212}";
            put(text, cv, f, r.x, r.y, e, r.h, m, c.bright, Align::Center);
            put(text, cv, f, rx, r.y, e, r.h, "+", c.bright, Align::Center);
        }
        PLook::Mark(n) => {
            cv.fill_rect(r.x, r.y, 1.0, r.h, rgb(0x5a, 0x5a, 0x5a));
            let f = tk.font(F::Small);
            let x = r.x + s(5.0);
            let t = n.to_string();
            put(text, cv, f, x, r.y, r.w, r.h, &t, c.dim, Align::Left);
        }
        PLook::Line { rec } => {
            let rr = tk.r.band;
            if *rec {
                let d = s(2.0);
                let (w, h) = (r.w + 2.0 * d, r.h + 2.0 * d);
                rrect(cv, r.x - d, r.y - d, w, h, rr + d, RED);
            }
            rrect(cv, r.x, r.y, r.w, r.h, rr, c.field);
        }
        PLook::Cell {
            name,
            roman,
            len,
            tint,
            chords,
            looped,
            bars,
            live,
            sel,
        } => {
            let rr = tk.r.band;
            let bg = match (*live, hov) {
                (true, _) => rgb(0x40, 0x40, 0x40),
                (_, true) => tk.hover(rgb(0x33, 0x33, 0x33)),
                _ => rgb(0x33, 0x33, 0x33),
            };
            rrect(cv, r.x, r.y, r.w, r.h, rr, bg);
            let hh = s(26.0);
            rrect_c(cv, r.x, r.y, r.w, hh, rr, Corners::TOP, *tint);
            let (ny, nh) = (r.y + s(30.0), (r.h - s(34.0)).max(1.0));
            let at = |t: f32| r.x + r.w * t;
            for t in bars {
                cv.fill_rect(at(*t).round(), ny, 1.0, nh, rgb(0x44, 0x44, 0x44));
            }
            for (list, h, col) in [(looped, 2.0, c.faint), (chords, 4.0, *tint)] {
                let h = h * tk.scale;
                for (a, z, y) in list {
                    let (a, z) = (at(*a), at(*z).min(r.right() - 1.0));
                    let y = ny + (nh - h) * y.clamp(0.0, 1.0);
                    cv.fill_rect(a, y, (z - a).max(1.5 * tk.scale), h, col);
                }
            }
            if *sel {
                rline(cv, r.x, r.y, r.w, r.h, rr, s(2.0).max(2.0), c.bright);
            } else {
                rline(cv, r.x, r.y, r.w, r.h, rr, 1.0, c.seam);
            }
            // Le nom, le degre, la duree : ce qui tient, dans cet ordre.
            let x = r.x + s(8.0);
            let end = r.right() - s(12.0);
            let f = fitting(
                text,
                tk,
                name,
                end - x + s(6.0),
                &[15.0, 13.0, 11.0, 10.0],
                700,
            );
            let nw = text.measure(f.font, name).ceil() + 1.0;
            let w = nw.min(r.right() - s(3.0) - x).max(0.0);
            put(text, cv, f, x, r.y, w, hh, name, INK, Align::Left);
            let f = ft(tk, 11.0, 600);
            let dx = x + nw + s(6.0);
            let dw = text.measure(f.font, roman).ceil() + 1.0;
            let ty = r.y + s(1.0);
            if dx + dw > end || r.w < s(80.0) {
                return;
            }
            put(text, cv, f, dx, ty, dw, hh, roman, INK, Align::Left);
            let lw = text.measure(f.font, len).ceil() + 1.0;
            if dx + dw + s(10.0) + lw <= end && r.w > s(150.0) {
                put(text, cv, f, end - lw, r.y, lw, hh, len, INK, Align::Right);
            }
        }
        PLook::Edge => {
            let (w, h) = (tk.sp.x2, s(28.0));
            let col = if hov { c.bright } else { c.faint };
            let (x, y) = ((r.cx() - w / 2.0).round(), (r.cy() - h / 2.0).round());
            rrect(cv, x, y, w, h, 1.0, col);
        }
        PLook::Plus => {
            let col = if hov { c.bright } else { c.tick };
            rrect(cv, r.x, r.y, r.w, r.h, tk.r.band, c.panel);
            let d = 3.0 * tk.scale;
            cv.dash_rect(r.x, r.y, r.w, r.h, d, d, col);
            let sz = s(14.0);
            let (x, y) = ((r.cx() - sz / 2.0).round(), (r.cy() - sz / 2.0).round());
            icons.draw(cv, Icon::Plus, x, y, sz as u16, c.bright, false);
        }
        PLook::Head { rec } => {
            let col = if *rec {
                rgb(0xff, 0x8a, 0x75)
            } else {
                c.bright
            };
            cv.fill_rect(r.x, r.y, r.w, r.h, col);
        }
        PLook::Place { ins } => {
            if *ins {
                rrect(cv, r.x, r.y, r.w, r.h, r.w / 2.0, c.bright);
            } else {
                rrect(cv, r.x, r.y, r.w, r.h, tk.r.panel, c.bright.fade(0.18));
                let t = s(2.0).max(2.0);
                rline(cv, r.x, r.y, r.w, r.h, tk.r.panel, t, c.bright);
            }
        }
        PLook::Ghost { name, tint } => {
            rrect(cv, r.x, r.y, r.w, r.h, tk.r.band, *tint);
            let f = ft(tk, 15.0, 700);
            put(text, cv, f, r.x, r.y, r.w, r.h, name, INK, Align::Center);
        }
        PLook::How { notes, tint } => {
            rrect(cv, r.x, r.y, r.w, r.h, tk.r.band, c.field);
            let h = s(6.0);
            for (i, (a, z)) in notes.iter().enumerate() {
                let y = r.y + r.h * (62.0 - 16.0 * i as f32) / 74.0 - h / 2.0;
                let (a, z) = (r.x + r.w * a, r.x + r.w * z);
                cv.fill_rect(a, y, (z - a).max(1.0), h, *tint);
            }
        }
        PLook::Lane { grid, beats } => {
            rrect(cv, r.x, r.y, r.w, r.h, tk.r.band, c.field);
            for (l, col) in [
                (grid, rgb(0x38, 0x38, 0x38)),
                (beats, rgb(0x56, 0x56, 0x56)),
            ] {
                for t in l {
                    cv.fill_rect((r.x + r.w * t).round(), r.y, 1.0, r.h, col);
                }
            }
        }
        PLook::Hit { v, beat, says } => {
            let base = if *beat { c.accent_beat } else { c.accent };
            let col = match (says.is_some(), hov) {
                (true, _) => base.mix(c.bright, 0.5),
                (_, true) => base.mix(c.bright, 0.15),
                _ => base,
            };
            let h = (r.h * v).max(3.0 * tk.scale).min(r.h);
            let y = r.bottom() - h;
            rrect_c(cv, r.x, y, r.w, h, s(2.0), Corners::ALL, col);
            cv.fill_rect(r.x, y, r.w, tk.sp.x2, col.mix(WHITE, 0.75));
            if let Some(t) = says {
                let f = ft(tk, 10.0, 700);
                let w = text.measure(f.font, t).ceil() + 1.0;
                // Dans la barre quand elle est assez haute, sinon dessus.
                let (ty, ink) = if h >= s(18.0) {
                    (y + s(4.0), INK)
                } else {
                    (y - s(14.0), c.bright)
                };
                let x = r.x + s(3.0);
                put(text, cv, f, x, ty, w, s(12.0), t, ink, Align::Left);
            }
        }
        PLook::Nudge(up) => {
            let k = if *up { Corners::TOP } else { Corners::BOTTOM };
            let bg = rgb(0x4a, 0x4a, 0x4a);
            let bg = if hov { tk.hover(bg) } else { bg };
            rrect_c(cv, r.x, r.y, r.w, r.h, tk.r.ctl, k, bg);
            rline_c(cv, r.x, r.y, r.w, r.h, tk.r.ctl, 1.0, k, c.seam);
            let sz = s(12.0);
            let ic = if *up {
                Icon::ChevronUp
            } else {
                Icon::ChevronDown
            };
            let (x, y) = ((r.cx() - sz / 2.0).round(), (r.cy() - sz / 2.0).round());
            icons.draw(cv, ic, x, y, sz as u16, c.bright, false);
        }
        PLook::Keys { on, tint } => keys(cv, text, tk, r, on, *tint),
    }
}

/// Le clavier : do 1 (36) a do 6 (96).
fn keys(cv: &mut Canvas<'_>, text: &mut TextCache, tk: &Tokens, r: R, on: &[u8], tint: Color) {
    let c = &tk.c;
    let black = |m: u8| matches!(m % 12, 1 | 3 | 6 | 8 | 10);
    let rr = tk.s(3.0);
    rrect_c(cv, r.x, r.y, r.w, r.h, tk.r.ctl, Corners::BOTTOM, c.seam);
    let ww = r.w / 36.0;
    let f = tk.font(F::Tiny);
    let mut i = 0;
    for m in (36..=96u8).filter(|m| !black(*m)) {
        let (a, z) = (
            (r.x + ww * i as f32).round(),
            (r.x + ww * (i + 1) as f32).round(),
        );
        let bg = if on.contains(&m) { tint } else { c.key_white };
        rrect_c(cv, a, r.y, z - a - 1.0, r.h, rr, Corners::BOTTOM, bg);
        if m % 12 == 0 {
            let (y, h) = (r.bottom() - tk.s(13.0), tk.s(11.0));
            let t = format!("C{}", m / 12 - 1);
            let ink = rgb(0x3a, 0x3a, 0x3a);
            put(text, cv, f, a, y, z - a - 1.0, h, &t, ink, Align::Center);
        }
        i += 1;
    }
    i = 0;
    let (bw, bh) = ((ww * 0.6).round(), (r.h * 0.61).round());
    for m in 36..=96u8 {
        if !black(m) {
            i += 1;
            continue;
        }
        let x = (r.x + ww * i as f32 - bw / 2.0).round();
        let bg = if on.contains(&m) { tint } else { c.key_black };
        rrect_c(cv, x, r.y, bw, bh, tk.s(2.0), Corners::BOTTOM, bg);
    }
}
