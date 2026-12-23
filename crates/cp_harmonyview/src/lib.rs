//! La vue de CP Harmony.
//!
//! - En haut : le mode (Chords, Melody), le style, la carte (Orbit, Circle,
//!   Tonnetz), une destination, un cycle, l'ecoute au survol, le clavier
//!   MIDI, l'annulation, l'aide.
//! - Au centre : la carte (les propositions autour de l'accord joue), ou en
//!   Melody la carte des routes des six humeurs sous la melodie.
//! - A droite : l'accord joue (ses lectures, son doigte), les huit suivants,
//!   les chemins ; en Melody les humeurs, les doigtes de la route, la mesure
//!   choisie.
//! - En bas : Played (tout ce qui est joue), Ideas, Song ; en Melody la
//!   saisie de la melodie au-dessus.
//!
//! Ce crate ne connait ni Windows ni REAPER : le module lui donne a chaque
//! image ce qu'il faut montrer ([`Data`]), il dessine, et chaque geste rend
//! des [`Act`] que le module execute (le tableau se change par les
//! operations de `cp_harmony::Board`). Tout se teste hors de REAPER
//! (`tests.rs`, planches `%TEMP%\cp_harmony_*.png`).
//!
//! Le modele est la maquette approuvee par Cedric le 2026-12-02 ; les
//! textes de l'interface sont en anglais, sans phrase a l'ecran : ce qui
//! s'explique vient au survol ([`View::tip`]).
//!
//! Ancree, la vue porte au pied les onglets de son docker
//! (`cp_ui::handle::DockTabs`, que le module lui donne) : changer de vue,
//! la tirer vers un autre docker, la fermer par sa croix.

#![allow(clippy::too_many_arguments)]

mod board;
mod draw;
mod map;
mod melody;
mod panel;
#[cfg(test)]
mod tests;

use std::collections::HashMap;

use cp_harmony::brain::{Home, Reading};
use cp_harmony::melody::Pin;
use cp_harmony::theory::{Chord, Fam, Key, Q};
use cp_harmony::{Board, Cycle, Harmony, Hint, MOODS, Proposal, Step, Style, Voicing};
use cp_ui::handle::{DockTabs, HANDLE_DRAG_PX, HANDLE_TIP, Press};
use cp_ui::pop::{Entry, KeyRoute, Out, Pop, R};
use cp_ui::{Button, Ev, Mods, Pointer, Theme};

/// Ce que montre la fenetre.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Mode {
    #[default]
    Chords,
    Melody,
}

/// La carte des accords.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum MapKind {
    #[default]
    Orbit,
    Circle,
    Tonnetz,
}

impl MapKind {
    pub fn id(self) -> &'static str {
        match self {
            MapKind::Orbit => "orbit",
            MapKind::Circle => "circle",
            MapKind::Tonnetz => "tonnetz",
        }
    }

    pub fn from_id(s: &str) -> MapKind {
        match s {
            "circle" => MapKind::Circle,
            "tonnetz" => MapKind::Tonnetz,
            _ => MapKind::Orbit,
        }
    }
}

/// Ce qui joue en ce moment (allume dans le tableau).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Playing {
    pub step: Option<u32>,
    pub section: Option<usize>,
    pub played: Option<u32>,
}

/// Ce que le module donne a chaque image.
#[derive(Clone, Copy)]
pub struct Data<'a> {
    pub mode: Mode,
    pub style: Style,
    pub map: MapKind,
    /// L'accord joue, et ce qu'il est ici.
    pub cur: Chord,
    pub home: Home,
    /// Ses lectures a montrer (quatre au plus, la premiere est celle qui
    /// mene).
    pub readings: &'a [Reading],
    /// La lecture epinglee par Cedric.
    pub pin: Option<&'a Hint>,
    pub voicing: Option<&'a Voicing>,
    /// (le doigte montre, combien il y en a).
    pub vpos: (usize, usize),
    /// Les propositions, la plus naturelle d'abord.
    pub props: &'a [Proposal],
    /// Le doigte des huit premieres.
    pub prop_voicings: &'a [Option<Voicing>],
    pub dest: Option<Key>,
    pub cycle: Option<Cycle>,
    pub paths: &'a [Vec<Proposal>],
    pub board: &'a Board,
    pub playing: Playing,
    /// L'ecoute au survol.
    pub hear: bool,
    /// Le clavier MIDI : ses noms (vide : aucun).
    pub midi: &'a str,
    /// La guitare : l'entree ecoutee (vide : aucune piste armee), si
    /// l'ecoute est allumee, et si du son arrive.
    pub guitar: &'a str,
    pub listen: bool,
    pub sound_in: bool,
    pub can_undo: bool,
    /// Un message bref (en haut a droite).
    pub msg: Option<&'a str>,
    // Melody
    pub mel: &'a [(Option<u8>, f64)],
    /// Une case d'accord tous les `rhythm` temps.
    pub rhythm: f64,
    /// La duree de la prochaine note saisie.
    pub dur: f64,
    pub harmony: Option<&'a Harmony>,
    pub mood: usize,
    pub pins: &'a [Pin],
    /// La case choisie (l'inspecteur).
    pub slot: usize,
    /// Le doigte de chaque accord de la route choisie.
    pub route_voicings: &'a [Option<Voicing>],
}

/// D'ou viennent des accords glisses.
#[derive(Clone, Debug, PartialEq)]
pub enum From {
    Played(Vec<u32>),
    Steps {
        idea: u32,
        ids: Vec<u32>,
    },
    /// La carte, un chemin, une route : une copie.
    Map,
}

/// Ce que le module doit faire.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Mode(Mode),
    Style(Style),
    Map(MapKind),
    /// Jouer cet accord et repartir de lui (une proposition le porte avec sa
    /// raison).
    Commit(Box<Proposal>),
    /// Jouer un chemin jusqu'a un accord (chaque accord entre dans Played).
    CommitPath(Vec<Proposal>),
    /// Repartir d'un accord deja garde.
    Explore(Box<Step>),
    /// Un accord choisi a la main.
    Choose(Chord),
    /// Ecouter (sans le jouer sur la carte).
    Hear(Chord),
    Replay,
    /// La lecture epinglee (None : la lecture automatique).
    Pin(Option<Hint>),
    /// Un autre doigte (+1, -1).
    Voicing(i32),
    Dest(Option<Key>),
    Cycle(Option<Cycle>),
    ListenPath(usize),
    HearToggle,
    /// Ecouter la guitare, ou plus.
    Listen,
    Undo,
    // Le tableau
    Keep(Vec<u32>),
    RemovePlayed(Vec<u32>),
    RemoveSteps {
        idea: u32,
        ids: Vec<u32>,
    },
    Insert {
        idea: u32,
        idx: usize,
        steps: Vec<Step>,
    },
    MoveSteps {
        from: u32,
        ids: Vec<u32>,
        to: u32,
        idx: usize,
    },
    Replace {
        idea: u32,
        step: u32,
        with: Box<Step>,
    },
    Swap {
        idea: u32,
        a: u32,
        b: u32,
    },
    /// Une idee neuve (et sa section a `song_at`) ; `from` : des accords
    /// d'une idee qui la quittent.
    NewIdea {
        steps: Vec<Step>,
        from: Option<(u32, Vec<u32>)>,
        song_at: Option<usize>,
    },
    SetBeats {
        idea: u32,
        ids: Vec<u32>,
        beats: u8,
    },
    Rename {
        idea: u32,
        name: String,
    },
    DupIdea(u32),
    DeleteIdea(u32),
    MoveIdea {
        from: usize,
        to: usize,
    },
    AddSection {
        idea: u32,
        idx: usize,
    },
    MoveSection {
        from: usize,
        to: usize,
        copy: bool,
    },
    RemoveSection(usize),
    PlayIdea(u32),
    PlaySong(usize),
    /// Ecrire une idee, ou le morceau, dans Guitar Tab.
    SendIdea(u32),
    SendSong,
    ClearAll,
    // Melody
    AddNote(u8),
    Rest,
    /// La note `i` de la melodie devient un silence : les autres restent a
    /// leur place.
    MuteNote(usize),
    BackNote,
    ClearMelody,
    Example,
    Duration(f64),
    Rhythm(f64),
    PlayMelody,
    Mood {
        mood: usize,
        play: bool,
    },
    PinChord {
        slot: usize,
        chord: Chord,
    },
    Slot(usize),
    KeepRoute,
    // Le docker
    /// L'onglet de la vue est tire : le module la deplace de docker.
    DockGrab,
    /// Un autre onglet du docker est clique : montrer sa vue.
    DockSwitch(usize),
    /// La croix d'un onglet du docker (ou le bouton du milieu sur lui) :
    /// fermer sa vue.
    DockClose(usize),
    /// Le clic droit sur les onglets : le module ouvre le menu de la vue
    /// (`View::open_place_menu`).
    ViewMenu {
        x: f32,
        y: f32,
    },
    /// Le choix fait dans le menu de la vue.
    PlacePick(u32),
}

/// Une cible sous la souris (posee en dessinant).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum T {
    Mode(Mode),
    Style(Style),
    Map(MapKind),
    Go,
    Cyc,
    Hear,
    Undo,
    Help,
    Midi,
    Guitar,
    /// Une proposition (carte, carte du panneau).
    Prop(usize),
    Tri(u8, bool),
    KeySec(Key),
    Center,
    Reading(usize),
    VPrev,
    VNext,
    Replay,
    PathPlay(usize),
    PathChord(usize, usize),
    PathClose,
    Played(u32),
    Keep,
    IdeaHead(u32),
    IdeaName(u32),
    IdeaPlay(u32),
    IdeaSend(u32),
    IdeaDup(u32),
    IdeaDel(u32),
    IdeaLane(u32),
    Step(u32, u32),
    StepEdge(u32, u32),
    NewIdea,
    Shelf,
    Section(usize),
    Lane,
    PlaySong,
    SendSong,
    ClearAll,
    Dur(usize),
    Rest,
    Back,
    ClearMel,
    Example,
    Rhythm(u8),
    PlayMel,
    Piano(u8),
    Mood(usize),
    MoodLabel(usize),
    Node(usize, Chord),
    Alt(usize, Chord),
    Neck(usize),
    KeepRoute,
    Note(usize),
}

impl T {
    /// Se glisse (sinon le clic agit tout de suite).
    fn draggable(self) -> bool {
        matches!(
            self,
            T::Prop(_)
                | T::PathChord(..)
                | T::Played(_)
                | T::Step(..)
                | T::IdeaHead(_)
                | T::Section(_)
                | T::Neck(_)
        )
    }
}

/// Ce qui se glisse.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Src {
    Chords { steps: Vec<Step>, from: From },
    Idea(u32),
    Section(usize),
}

/// Ou ca tomberait.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Drop {
    Insert { idea: u32, idx: usize },
    Replace { idea: u32, step: u32 },
    New,
    SongNew(usize),
    Remove,
    Sec(usize),
    Shelf(usize),
    SecMove(usize),
    SecRemove,
}

#[derive(Clone, Debug, PartialEq)]
enum Drag {
    /// Un appui : un glisser commence au-dela de 6 px.
    Press {
        t: T,
        x0: f32,
        y0: f32,
    },
    Dnd {
        src: Src,
        drop: Option<Drop>,
    },
    /// Le bord droit d'un accord d'une idee.
    Resize {
        idea: u32,
        step: u32,
        x0: f32,
        b0: u8,
        beats: u8,
    },
    /// Le clic droit glisse : choisir une plage.
    RightSel {
        zone: Zone,
        a: u32,
        moved: bool,
    },
    /// Un clic droit sur une idee ou une section (le menu au relacher).
    RightOn {
        t: T,
    },
    /// L'onglet de la vue, appuye : au-dela de quelques pixels, le module la
    /// deplace de docker.
    Dock {
        x0: f32,
        y0: f32,
    },
}

/// Ou vit une selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Zone {
    Played,
    Idea(u32),
}

/// Les menus ouverts par la vue (le contexte du popover).
mod ctx {
    pub const CHIP: u32 = 1;
    pub const IDEA: u32 = 2;
    pub const SECTION: u32 = 3;
    pub const RENAME: u32 = 4;
    pub const PICKER: u32 = 5;
    pub const GO: u32 = 6;
    pub const CYCLE: u32 = 7;
    pub const HELP: u32 = 8;
    pub const CLEAR: u32 = 9;
    /// Le menu de la vue (ou elle vit), rempli par le module.
    pub const PLACE: u32 = 10;
}

/// Une position animee (la carte glisse vers sa nouvelle place).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Anim {
    pub x: f32,
    pub y: f32,
    pub a: f32,
    pub tx: f32,
    pub ty: f32,
    pub ta: f32,
}

impl Anim {
    fn at(x: f32, y: f32, a: f32) -> Anim {
        Anim {
            x,
            y,
            a,
            tx: x,
            ty: y,
            ta: a,
        }
    }

    fn step(&mut self, k: f32) -> bool {
        let d =
            (self.tx - self.x).abs() + (self.ty - self.y).abs() + (self.ta - self.a).abs() * 40.0;
        if d < 0.3 {
            self.x = self.tx;
            self.y = self.ty;
            self.a = self.ta;
            return false;
        }
        self.x += (self.tx - self.x) * k;
        self.y += (self.ty - self.y) * k;
        self.a += (self.ta - self.a) * k;
        true
    }
}

/// L'etat de la vue (ce que le modele ne garde pas).
pub struct View {
    pub pop: Option<Pop>,
    pub mouse: (f32, f32),
    /// Les onglets du docker de la vue ancree (le module les pose).
    pub dock: DockTabs,
    pub(crate) hover: Option<T>,
    pub(crate) boxes: Vec<(R, T)>,
    drag: Option<Drag>,
    /// Tout est a redessiner.
    dirty: bool,
    /// Sinon, ces zones seulement (le survol, une animation, un glisser).
    damage: Vec<R>,
    /// La mise en page et l'echelle de la derniere image.
    pub(crate) lay: draw::Lay,
    pub(crate) s: f32,
    /// L'etiquette qui suit la souris pendant un glisser.
    pub(crate) ghost_r: Option<R>,
    /// La carte de la melodie : (x du temps 0, pixels par temps, haut,
    /// hauteur), pour sa tete de lecture.
    pub(crate) ph_geo: Option<(f32, f32, f32, f32)>,
    /// La selection du tableau.
    pub(crate) zone: Option<Zone>,
    pub(crate) sel: Vec<u32>,
    anchor: Option<u32>,
    /// Le contexte d'un menu ouvert (l'idee, la section, la puce).
    menu_on: Option<T>,
    /// La carte Orbit : chaque proposition (fondamentale, famille) glisse.
    pub(crate) orbit: HashMap<(u8, Fam), Anim>,
    pub(crate) center: Anim,
    /// D'ou part le centre (la proposition cliquee).
    center_from: Option<(f32, f32)>,
    pub(crate) last_cur: Option<Chord>,
    /// Le Tonnetz : la place de chaque accord joue, et le centre de la vue.
    pub(crate) tz: Vec<(u32, (f32, f32))>,
    pub(crate) tz_view: Anim,
    pub(crate) w: f32,
    pub(crate) h: f32,
    /// Le cercle des tonalites : (cx, cy, R, R2, R3), pour viser ses secteurs.
    pub(crate) circle_geo: Option<(f32, f32, f32, f32, f32)>,
    /// Les triangles du Tonnetz, pour les viser.
    pub(crate) tris: Vec<([(f32, f32); 3], T)>,
    /// Le tableau, et la rangee du morceau (ce qui en sort se retire).
    pub(crate) board_r: R,
    pub(crate) song_r: R,
}

impl Default for View {
    fn default() -> View {
        View::new()
    }
}

impl View {
    pub fn new() -> View {
        View {
            pop: None,
            mouse: (0.0, 0.0),
            dock: DockTabs::new("Harmony"),
            hover: None,
            boxes: Vec::new(),
            drag: None,
            dirty: true,
            damage: Vec::new(),
            lay: draw::Lay::default(),
            s: 1.0,
            ghost_r: None,
            ph_geo: None,
            zone: None,
            sel: Vec::new(),
            anchor: None,
            menu_on: None,
            orbit: HashMap::new(),
            center: Anim::at(0.0, 0.0, 1.0),
            center_from: None,
            last_cur: None,
            tz: Vec::new(),
            tz_view: Anim::at(0.0, 0.0, 1.0),
            w: 0.0,
            h: 0.0,
            circle_geo: None,
            tris: Vec::new(),
            board_r: R::default(),
            song_r: R::default(),
        }
    }

    pub fn mark(&mut self) {
        self.dirty = true;
    }

    pub fn dirty(&self) -> bool {
        self.dirty || !self.damage.is_empty()
    }

    /// La hauteur que les onglets prennent au pied de la vue de taille `w`
    /// x `h` (0 sans onglets).
    pub fn foot(&self, w: f32, h: f32, s: f32) -> f32 {
        if self.dock.shown {
            self.dock.bounds(w, h, s).3 + (4.0 * s).round()
        } else {
            0.0
        }
    }

    /// Le point est-il sur les onglets du docker ?
    pub fn on_tab(&self, x: f32, y: f32) -> bool {
        self.dock.at(self.w, self.h, self.s, x, y).is_some()
    }

    /// Les onglets, en rangee (au pied de la vue).
    pub fn tab_rect(&self) -> (f32, f32, f32, f32) {
        self.dock.bounds(self.w, self.h, self.s)
    }

    /// Les onglets se redessinent (leur survol, leur croix).
    fn hurt_tabs(&mut self) {
        let (x, y, w, h) = self.tab_rect();
        let m = 4.0 * self.s;
        self.hurt(R::new(x - m, y - m, w + 2.0 * m, h + 2.0 * m));
    }

    /// Le menu de la vue (ou elle vit), sous le clic droit de ses onglets :
    /// le choix revient en [`Act::PlacePick`].
    pub fn open_place_menu(&mut self, items: Vec<Entry>, x: f32, y: f32) {
        self.open_pop(Pop::menu(ctx::PLACE, items, x, y));
    }

    pub fn clean(&mut self) {
        self.dirty = false;
        self.damage.clear();
    }

    /// Ce qu'il faut redessiner (en pixels), puis plus rien : la vue entiere
    /// (`w` x `h`, la taille de l'image a venir), ou quelques zones. Une vue
    /// jamais dessinee, ou d'une autre taille, se dessine entiere.
    pub fn take_damage(&mut self, w: f32, h: f32) -> Vec<R> {
        let whole = R::new(0.0, 0.0, w, h);
        let out = if self.dirty || self.w != w || self.h != h {
            vec![whole]
        } else {
            let mut v: Vec<R> = Vec::new();
            for r in self.damage.drain(..) {
                if r.w <= 0.0 || r.h <= 0.0 {
                    continue;
                }
                // Deux zones qui se touchent n'en font qu'une.
                if let Some(o) = v.iter_mut().find(|o| touches(o, &r)) {
                    *o = union(o, &r);
                } else {
                    v.push(r);
                }
            }
            if v.len() > 4 {
                let all = v.iter().skip(1).fold(v[0], |a, b| union(&a, b));
                v = vec![all];
            }
            v
        };
        self.clean();
        out
    }

    /// La tete de lecture de la melodie au temps `beat` : un trait pose
    /// par-dessus l'image (elle avance sans rien redessiner).
    pub fn playhead_stroke(&self, beat: f64) -> Option<(R, cp_gfx::Color)> {
        let (x0, xb, y, h) = self.ph_geo?;
        let x = (x0 + beat as f32 * xb).round();
        let w = (1.5 * self.s).round().max(1.0);
        Some((R::new(x, y, w, h), cp_gfx::rgb(255, 255, 255).fade(0.85)))
    }

    /// L'aire a redessiner a la prochaine image (pour les mesures).
    pub fn damage_area(&self, w: f32, h: f32) -> f32 {
        if self.dirty || self.w != w || self.h != h {
            return w * h;
        }
        self.damage.iter().map(|r| r.w * r.h).sum()
    }

    /// Ce qui est sous la souris (pour les mesures).
    pub fn hover_name(&self) -> String {
        format!("{:?}", self.hover)
    }

    /// Le bouton de la guitare change (du son arrive, ou plus).
    pub fn refresh_guitar(&mut self) {
        self.touch(Some(T::Guitar));
    }

    /// Une zone a redessiner.
    fn hurt(&mut self, r: R) {
        if !self.dirty {
            self.damage.push(r);
        }
    }

    /// Ce que montre une cible (elle change d'aspect au survol) : ses boites
    /// de la derniere image, un peu elargies (le trait de survol deborde).
    fn touch(&mut self, t: Option<T>) {
        let Some(t) = t else { return };
        let m = 4.0 * self.s;
        let grow = |r: R| R::new(r.x - m, r.y - m, r.w + 2.0 * m, r.h + 2.0 * m);
        let mut rs: Vec<R> = self
            .boxes
            .iter()
            .filter(|b| b.1 == t)
            .map(|b| grow(b.0))
            .collect();
        for (p, _) in self.tris.iter().filter(|b| b.1 == t) {
            let x0 = p.iter().map(|q| q.0).fold(f32::MAX, f32::min);
            let x1 = p.iter().map(|q| q.0).fold(f32::MIN, f32::max);
            let y0 = p.iter().map(|q| q.1).fold(f32::MAX, f32::min);
            let y1 = p.iter().map(|q| q.1).fold(f32::MIN, f32::max);
            rs.push(grow(R::new(x0, y0, x1 - x0, y1 - y0)));
        }
        if let (T::KeySec(_), Some((cx, cy, big, ..))) = (t, self.circle_geo) {
            rs.push(grow(R::new(cx - big, cy - big, big * 2.0, big * 2.0)));
        }
        if rs.is_empty() {
            self.dirty = true;
        }
        for r in rs {
            self.hurt(r);
        }
    }

    /// Un geste tient la souris.
    pub fn holding(&self) -> bool {
        self.drag.is_some()
    }

    /// Les accords choisis dans le tableau : (idee, numeros) ; idee `None` :
    /// Played.
    pub fn selection(&self) -> (Option<u32>, &[u32]) {
        match self.zone {
            Some(Zone::Idea(i)) => (Some(i), &self.sel),
            Some(Zone::Played) => (None, &self.sel),
            None => (None, &[]),
        }
    }

    /// Une selection qui ne vaut plus (le tableau a change) s'oublie.
    pub fn forget_selection(&mut self) {
        self.zone = None;
        self.sel.clear();
        self.anchor = None;
        self.dirty = true;
    }

    /// Fait avancer les animations de `dt` secondes ; vrai tant que ca
    /// bouge.
    pub fn advance(&mut self, dt: f32) -> bool {
        let k = 1.0 - (-dt.clamp(0.0, 0.1) * 11.0).exp();
        let mut moving = false;
        for a in self.orbit.values_mut() {
            moving |= a.step(k);
        }
        self.orbit.retain(|_, a| a.a > 0.01 || a.ta > 0.0);
        moving |= self.center.step(k);
        moving |= self.tz_view.step(k);
        if moving {
            let m = self.lay.map;
            self.hurt(m);
        }
        moving
    }

    /// Ce qui est sous un point (la derniere cible posee gagne).
    pub(crate) fn target(&self, x: f32, y: f32) -> Option<T> {
        if let Some(b) = self.boxes.iter().rev().find(|(r, _)| r.has(x, y)) {
            return Some(b.1);
        }
        if let Some(t) = map::tri_hit(&self.tris, x, y) {
            return Some(t);
        }
        self.circle_geo
            .and_then(|g| map::circle_hit(g, x, y))
            .map(T::KeySec)
    }

    #[cfg(test)]
    pub(crate) fn rect_of(&self, t: T) -> Option<R> {
        self.boxes.iter().find(|b| b.1 == t).map(|b| b.0)
    }

    pub(crate) fn put(&mut self, r: R, t: T) {
        self.boxes.push((r, t));
    }

    /// Ouvre un popover ; le geste en cours s'arrete.
    pub fn open_pop(&mut self, p: Pop) {
        self.drag = None;
        self.pop = Some(p);
        self.dirty = true;
    }

    /// Ou va une touche.
    pub fn key_route(&self, vk: u32, m: Mods) -> KeyRoute {
        if let Some(p) = &self.pop {
            return p.key_route(vk, m);
        }
        use cp_ui::vk::*;
        const K: u32 = 0x4B;
        const Z: u32 = 0x5A;
        match vk {
            Z if m.ctrl && !m.alt => KeyRoute::Eat,
            BACK | DELETE | ESCAPE | SPACE | K if !(m.ctrl || m.alt || m.win) => KeyRoute::Eat,
            0x31..=0x38 if !(m.ctrl || m.alt || m.win) => KeyRoute::Eat,
            _ => KeyRoute::Pass,
        }
    }

    /// Un evenement (en pixels de la vue). Rend ce qu'il a produit.
    pub fn event(&mut self, d: &Data, th: &Theme, ev: &Ev) -> Vec<Act> {
        if self.pop.is_some() {
            return self.pop_event(d, ev);
        }
        // Une fermeture armee sur les onglets : son lacher leur revient (la
        // vue se ferme s'il tombe sur la meme cible).
        if let Ev::Up { x, y, b, .. } = *ev {
            if self.dock.armed_by(b) {
                self.mouse = (x, y);
                self.hurt_tabs();
                let (w, h, s) = (self.w, self.h, self.s);
                return self
                    .dock
                    .release(b, w, h, s, x, y)
                    .map(Act::DockClose)
                    .into_iter()
                    .collect();
            }
        }
        match *ev {
            Ev::Move { x, y, mods } => {
                self.mouse = (x, y);
                let (w, h, s) = (self.w, self.h, self.s);
                if self.dock.track(w, h, s, x, y) {
                    self.hurt_tabs();
                }
                let out = self.drag_move(d, th, x, y, mods);
                // Sur les onglets : rien de dessous n'est survole.
                let hv = if matches!(self.drag, Some(Drag::Dnd { .. })) || self.on_tab(x, y) {
                    None
                } else {
                    self.target(x, y)
                };
                if hv != self.hover {
                    let old = self.hover;
                    self.hover = hv;
                    self.touch(old);
                    self.touch(hv);
                }
                out
            }
            Ev::Down { x, y, b, dbl, mods } => {
                self.mouse = (x, y);
                self.dirty = true;
                self.down(d, x, y, b, dbl, mods)
            }
            Ev::Up { x, y, b, mods } => {
                self.mouse = (x, y);
                self.dirty = true;
                self.up(d, x, y, b, mods)
            }
            Ev::Wheel { .. } => Vec::new(),
            Ev::Key { vk, mods, .. } => self.key(d, vk, mods),
            Ev::Leave => {
                if self.dock.leave() {
                    self.hurt_tabs();
                }
                if self.drag.is_none() && self.hover.is_some() {
                    self.hover = None;
                    self.dirty = true;
                }
                Vec::new()
            }
            Ev::Char(_) => Vec::new(),
        }
    }

    fn down(&mut self, d: &Data, x: f32, y: f32, b: Button, dbl: bool, mods: Mods) -> Vec<Act> {
        // Les onglets d'abord (ils sont dessines par-dessus) : changer de
        // vue, la tirer, la fermer (la croix, ou le bouton du milieu), son
        // menu.
        if self.on_tab(x, y) {
            if b == Button::Right {
                return vec![Act::ViewMenu { x, y }];
            }
            let (w, h, s) = (self.w, self.h, self.s);
            return match self.dock.down(b, w, h, s, x, y) {
                Some(Press::Switch(i)) => vec![Act::DockSwitch(i)],
                Some(Press::Grab) => {
                    self.drag = Some(Drag::Dock { x0: x, y0: y });
                    Vec::new()
                }
                // Armee : la vue se ferme au lacher sur la meme cible.
                Some(Press::Close(_)) | None => Vec::new(),
            };
        }
        let Some(t) = self.target(x, y) else {
            if b == Button::Left {
                self.forget_selection();
            }
            return Vec::new();
        };
        if b == Button::Right {
            match t {
                T::Played(u) | T::Step(_, u) => {
                    let zone = zone_of(t);
                    if !(self.zone == Some(zone) && self.sel.contains(&u)) {
                        self.zone = Some(zone);
                        self.sel = vec![u];
                        self.anchor = Some(u);
                    }
                    self.drag = Some(Drag::RightSel {
                        zone,
                        a: u,
                        moved: false,
                    });
                }
                T::IdeaHead(_) | T::IdeaName(_) | T::Section(_) => {
                    self.drag = Some(Drag::RightOn { t });
                }
                _ => {}
            }
            return Vec::new();
        }
        if b != Button::Left {
            return Vec::new();
        }
        // Alt + clic enleve ce qu'il vise, avant le double-clic (deux de
        // suite) ; ailleurs, il ne fait rien de plus qu'un clic.
        if mods.alt {
            let gone = match t {
                T::Played(u) => Some(Act::RemovePlayed(vec![u])),
                T::Step(idea, s) | T::StepEdge(idea, s) => {
                    let ids = vec![s];
                    Some(Act::RemoveSteps { idea, ids })
                }
                T::IdeaHead(i) | T::IdeaName(i) => Some(Act::DeleteIdea(i)),
                T::Section(i) => Some(Act::RemoveSection(i)),
                T::Note(i) => Some(Act::MuteNote(i)),
                _ => None,
            };
            if let Some(a) = gone {
                self.forget_selection();
                return vec![a];
            }
        }
        if dbl {
            match t {
                // Une mesure : la duree d'un accord neuf.
                T::StepEdge(idea, s) => {
                    let ids = vec![s];
                    return vec![Act::SetBeats {
                        idea,
                        ids,
                        beats: 4,
                    }];
                }
                T::Played(u) => {
                    if let Some(p) = d.board.played.iter().find(|p| p.id == u) {
                        return vec![Act::Explore(Box::new(Step::of_played(p, 4)))];
                    }
                }
                T::Step(i, s) => {
                    if let Some(st) = d
                        .board
                        .idea(i)
                        .and_then(|i| i.steps.iter().find(|x| x.id == s))
                    {
                        return vec![Act::Explore(Box::new(st.clone()))];
                    }
                }
                T::IdeaName(i) => {
                    self.rename(d, i, x, y);
                    return Vec::new();
                }
                _ => {}
            }
        }
        if let T::StepEdge(idea, step) = t {
            let b0 = d
                .board
                .idea(idea)
                .and_then(|i| i.steps.iter().find(|s| s.id == step))
                .map_or(4, |s| s.beats);
            self.drag = Some(Drag::Resize {
                idea,
                step,
                x0: x,
                b0,
                beats: b0,
            });
            return Vec::new();
        }
        if t.draggable() {
            self.drag = Some(Drag::Press { t, x0: x, y0: y });
            return Vec::new();
        }
        self.click(d, t, x, y, mods)
    }

    fn drag_move(&mut self, d: &Data, th: &Theme, x: f32, y: f32, _mods: Mods) -> Vec<Act> {
        let Some(dr) = self.drag.clone() else {
            return Vec::new();
        };
        match dr {
            Drag::Dock { x0, y0 } => {
                let far = HANDLE_DRAG_PX * self.s;
                if (x - x0).abs() > far || (y - y0).abs() > far {
                    self.drag = None;
                    self.hurt_tabs();
                    return vec![Act::DockGrab];
                }
            }
            Drag::Press { t, x0, y0 } => {
                let thr = th.s(6.0);
                if (x - x0).abs() > thr || (y - y0).abs() > thr {
                    if let Some(src) = self.src_of(d, t) {
                        let drop = self.find_drop(d, &src, x, y);
                        self.drag = Some(Drag::Dnd { src, drop });
                        self.dirty = true;
                    }
                }
            }
            Drag::Dnd { src, .. } => {
                let drop = self.find_drop(d, &src, x, y);
                self.drag = Some(Drag::Dnd { src, drop });
                // L'etiquette quitte sa place et prend la nouvelle ; les
                // marques de depot sont dans le tableau.
                let b = self.lay.board;
                self.hurt(b);
                match self.ghost_r {
                    Some(g) => {
                        let s = self.s;
                        self.hurt(g);
                        self.hurt(R::new(x + 12.0 * s, y + 12.0 * s, g.w, g.h));
                    }
                    None => self.dirty = true,
                }
            }
            Drag::Resize {
                idea, step, x0, b0, ..
            } => {
                let per = th.s(18.0).max(1.0);
                let beats = (f32::from(b0) + ((x - x0) / per).round()).clamp(1.0, 32.0) as u8;
                self.drag = Some(Drag::Resize {
                    idea,
                    step,
                    x0,
                    b0,
                    beats,
                });
                let b = self.lay.board;
                self.hurt(b);
            }
            Drag::RightSel { zone, a, .. } => {
                if let Some(t @ (T::Played(u) | T::Step(_, u))) = self.target(x, y) {
                    if zone_of(t) == zone && u != a {
                        self.select_range(d, zone, a, u);
                        self.drag = Some(Drag::RightSel {
                            zone,
                            a,
                            moved: true,
                        });
                    }
                }
            }
            Drag::RightOn { .. } => {}
        }
        Vec::new()
    }

    fn up(&mut self, d: &Data, x: f32, y: f32, b: Button, mods: Mods) -> Vec<Act> {
        let Some(dr) = self.drag.take() else {
            return Vec::new();
        };
        match dr {
            Drag::Press { t, .. } if b == Button::Left => self.click(d, t, x, y, mods),
            Drag::Dnd { src, drop } if b == Button::Left => {
                self.forget_selection();
                self.drop_acts(d, src, drop, mods.ctrl)
            }
            Drag::Resize {
                idea,
                step,
                b0,
                beats,
                ..
            } => {
                if beats == b0 {
                    return Vec::new();
                }
                let ids = if self.zone == Some(Zone::Idea(idea)) && self.sel.contains(&step) {
                    self.sel.clone()
                } else {
                    vec![step]
                };
                vec![Act::SetBeats { idea, ids, beats }]
            }
            Drag::RightSel { moved: false, .. } if b == Button::Right => {
                self.chip_menu(d, x, y);
                Vec::new()
            }
            Drag::RightOn { t } if b == Button::Right => {
                self.side_menu(d, t, x, y);
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    /// Un clic sur une cible.
    fn click(&mut self, d: &Data, t: T, x: f32, y: f32, mods: Mods) -> Vec<Act> {
        match t {
            T::Mode(m) => vec![Act::Mode(m)],
            T::Style(s) => vec![Act::Style(s)],
            T::Map(m) => vec![Act::Map(m)],
            T::Go => {
                self.go_menu(d, x, y);
                Vec::new()
            }
            T::Cyc => {
                self.cycle_menu(d, x, y);
                Vec::new()
            }
            T::Hear => vec![Act::HearToggle],
            T::Undo => vec![Act::Undo],
            T::Help => {
                self.help(d, x, y);
                Vec::new()
            }
            T::Midi => Vec::new(),
            T::Guitar => vec![Act::Listen],
            T::Prop(i) => match d.props.get(i) {
                Some(p) => {
                    if d.map == MapKind::Orbit {
                        if let Some(a) = self.orbit.get(&(p.chord.root, p.chord.fam().base())) {
                            self.center_from = Some((a.x, a.y));
                        }
                    }
                    vec![Act::Commit(Box::new(p.clone()))]
                }
                None => Vec::new(),
            },
            T::Tri(r, major) => {
                let q = match (major, d.style) {
                    (true, Style::Jazz) => Q::Maj7,
                    (true, Style::Pop) => Q::Add9,
                    (false, Style::Jazz) => Q::M7,
                    (false, Style::Pop) => Q::M9,
                };
                vec![Act::Choose(Chord::new(r, q, d.home.key.sharp()))]
            }
            T::KeySec(k) => vec![Act::Dest(if d.dest == Some(k) { None } else { Some(k) })],
            T::Center => {
                self.picker(d, x, y);
                Vec::new()
            }
            T::Reading(i) => match d.readings.get(i) {
                Some(r) => {
                    let h = Hint {
                        key: r.key,
                        role: r.role.name.to_string(),
                    };
                    vec![Act::Pin(if d.pin == Some(&h) { None } else { Some(h) })]
                }
                None => Vec::new(),
            },
            T::VPrev => vec![Act::Voicing(-1)],
            T::VNext => vec![Act::Voicing(1)],
            T::Replay => vec![Act::Replay],
            T::PathPlay(i) => vec![Act::ListenPath(i)],
            T::PathChord(i, j) => match d.paths.get(i) {
                Some(p) => vec![Act::CommitPath(p[..=j.min(p.len() - 1)].to_vec())],
                None => Vec::new(),
            },
            T::PathClose => vec![if d.dest.is_some() {
                Act::Dest(None)
            } else {
                Act::Cycle(None)
            }],
            T::Played(u) | T::Step(_, u) => {
                let zone = zone_of(t);
                if mods.ctrl && self.zone == Some(zone) {
                    if let Some(k) = self.sel.iter().position(|&s| s == u) {
                        self.sel.remove(k);
                    } else {
                        self.sel.push(u);
                    }
                } else if mods.shift && self.zone == Some(zone) && self.anchor.is_some() {
                    let a = self.anchor.unwrap_or(u);
                    self.select_range(d, zone, a, u);
                } else {
                    self.zone = Some(zone);
                    self.sel = vec![u];
                    self.anchor = Some(u);
                }
                match chip_chord(d, zone, u) {
                    Some(c) => vec![Act::Hear(c)],
                    None => Vec::new(),
                }
            }
            T::Keep => vec![Act::Keep(self.played_sel())],
            T::IdeaPlay(i) => vec![Act::PlayIdea(i)],
            T::IdeaSend(i) => vec![Act::SendIdea(i)],
            T::SendSong => vec![Act::SendSong],
            T::IdeaDup(i) => vec![Act::DupIdea(i)],
            T::IdeaDel(i) => vec![Act::DeleteIdea(i)],
            T::IdeaHead(_) | T::IdeaName(_) | T::IdeaLane(_) | T::Shelf | T::Lane => Vec::new(),
            T::StepEdge(..) | T::NewIdea => Vec::new(),
            T::Section(i) => vec![Act::PlaySong(i)],
            T::PlaySong => vec![Act::PlaySong(0)],
            T::ClearAll => {
                self.open_pop(Pop::confirm(
                    ctx::CLEAR,
                    "Clear everything played and kept?",
                    "Clear",
                    true,
                    x,
                    y,
                ));
                Vec::new()
            }
            T::Dur(i) => vec![Act::Duration(melody::DURS[i.min(melody::DURS.len() - 1)])],
            T::Rest => vec![Act::Rest],
            T::Back => vec![Act::BackNote],
            T::ClearMel => vec![Act::ClearMelody],
            T::Example => vec![Act::Example],
            T::Rhythm(r) => vec![Act::Rhythm(f64::from(r))],
            T::PlayMel => vec![Act::PlayMelody],
            T::Piano(p) => vec![Act::AddNote(p)],
            T::Mood(m) => vec![Act::Mood {
                mood: m,
                play: true,
            }],
            T::MoodLabel(m) => vec![Act::Mood {
                mood: m,
                play: false,
            }],
            T::Node(slot, chord) | T::Alt(slot, chord) => vec![Act::PinChord { slot, chord }],
            T::Neck(i) => vec![Act::Slot(i)],
            T::KeepRoute => vec![Act::KeepRoute],
            T::Note(_) => Vec::new(),
        }
    }

    fn played_sel(&self) -> Vec<u32> {
        if self.zone == Some(Zone::Played) {
            self.sel.clone()
        } else {
            Vec::new()
        }
    }

    fn select_range(&mut self, d: &Data, zone: Zone, a: u32, b: u32) {
        let ids: Vec<u32> = match zone {
            Zone::Played => d.board.played.iter().map(|p| p.id).collect(),
            Zone::Idea(i) => d
                .board
                .idea(i)
                .map(|i| i.steps.iter().map(|s| s.id).collect())
                .unwrap_or_default(),
        };
        let (Some(x), Some(y)) = (
            ids.iter().position(|&v| v == a),
            ids.iter().position(|&v| v == b),
        ) else {
            return;
        };
        self.zone = Some(zone);
        self.sel = ids[x.min(y)..=x.max(y)].to_vec();
        let b = self.lay.board;
        self.hurt(b);
    }

    fn key(&mut self, d: &Data, vk: u32, m: Mods) -> Vec<Act> {
        use cp_ui::vk::*;
        const K: u32 = 0x4B;
        const Z: u32 = 0x5A;
        self.dirty = true;
        match vk {
            Z if m.ctrl => vec![Act::Undo],
            ESCAPE => {
                self.forget_selection();
                Vec::new()
            }
            DELETE | BACK => {
                if let Some(a) = self.delete_selection() {
                    return vec![a];
                }
                if vk == BACK {
                    return vec![if d.mode == Mode::Melody {
                        Act::BackNote
                    } else {
                        Act::Undo
                    }];
                }
                Vec::new()
            }
            K => vec![if d.mode == Mode::Melody {
                Act::KeepRoute
            } else {
                Act::Keep(self.played_sel())
            }],
            SPACE => vec![if d.mode == Mode::Melody {
                Act::PlayMelody
            } else {
                Act::Replay
            }],
            0x31..=0x38 if d.mode == Mode::Chords => {
                let i = (vk - 0x31) as usize;
                match d.props.get(i) {
                    Some(p) => vec![Act::Commit(Box::new(p.clone()))],
                    None => Vec::new(),
                }
            }
            _ => Vec::new(),
        }
    }

    fn delete_selection(&mut self) -> Option<Act> {
        if self.sel.is_empty() {
            return None;
        }
        let ids = std::mem::take(&mut self.sel);
        let a = match self.zone? {
            Zone::Played => Act::RemovePlayed(ids),
            Zone::Idea(idea) => Act::RemoveSteps { idea, ids },
        };
        self.forget_selection();
        Some(a)
    }

    // -----------------------------------------------------------------------
    // Les menus
    // -----------------------------------------------------------------------

    fn chip_menu(&mut self, d: &Data, x: f32, y: f32) {
        let n = self.sel.len();
        let mut e = vec![Entry::item(1, "Explore from here")];
        match self.zone {
            Some(Zone::Played) => e.push(Entry::item(2, "Keep as a new idea")),
            Some(Zone::Idea(_)) => {
                e.push(Entry::Sep);
                e.push(Entry::item(10, "½ bar"));
                e.push(Entry::item(11, "1 bar"));
                e.push(Entry::item(12, "2 bars"));
            }
            None => return,
        }
        e.push(Entry::Sep);
        e.push(
            Entry::item(
                3,
                if n > 1 {
                    format!("Delete {n} chords")
                } else {
                    "Delete".into()
                },
            )
            .danger(),
        );
        let _ = d;
        self.menu_on = None;
        self.open_pop(Pop::menu(ctx::CHIP, e, x, y));
    }

    fn side_menu(&mut self, d: &Data, t: T, x: f32, y: f32) {
        let (c, e) = match t {
            T::IdeaHead(_) | T::IdeaName(_) => (
                ctx::IDEA,
                vec![
                    Entry::item(20, "Play"),
                    Entry::item(21, "Add to the song"),
                    Entry::item(22, "Rename"),
                    Entry::item(23, "Duplicate"),
                    Entry::Sep,
                    Entry::item(24, "Delete").danger(),
                ],
            ),
            T::Section(_) => (
                ctx::SECTION,
                vec![
                    Entry::item(30, "Play from here"),
                    Entry::item(31, "Duplicate"),
                    Entry::Sep,
                    Entry::item(32, "Remove from the song").danger(),
                ],
            ),
            _ => return,
        };
        let _ = d;
        self.menu_on = Some(t);
        self.open_pop(Pop::menu(c, e, x, y));
    }

    fn rename(&mut self, d: &Data, idea: u32, x: f32, y: f32) {
        let name = d.board.idea(idea).map_or("", |i| i.name.as_str());
        self.menu_on = Some(T::IdeaHead(idea));
        self.open_pop(Pop::ask(
            ctx::RENAME,
            "Name of the idea",
            name,
            "Rename",
            x,
            y,
        ));
    }

    fn picker(&mut self, d: &Data, x: f32, y: f32) {
        let sharp = d.home.key.sharp();
        let e = (0..12u8)
            .map(|r| {
                Entry::sub(
                    cp_harmony::theory::root_name(r, sharp),
                    Q::ALL
                        .iter()
                        .enumerate()
                        .map(|(k, q)| {
                            Entry::item(
                                1000 + u32::from(r) * 32 + k as u32,
                                Chord::new(r, *q, sharp).name(),
                            )
                        })
                        .collect(),
                )
            })
            .collect();
        self.open_pop(Pop::menu(ctx::PICKER, e, x, y));
    }

    fn go_menu(&mut self, d: &Data, x: f32, y: f32) {
        let mut e = vec![Entry::head("Major")];
        for p in 0..12u8 {
            let k = Key::major((p * 7) % 12);
            e.push(Entry::check(
                2000 + u32::from(k.t),
                k.name(),
                d.dest == Some(k),
            ));
        }
        e.push(Entry::head("Minor"));
        for p in 0..12u8 {
            let k = Key::new((p * 7 + 9) % 12, true);
            e.push(Entry::check(
                2100 + u32::from(k.t),
                k.name(),
                d.dest == Some(k),
            ));
        }
        if d.dest.is_some() {
            e.push(Entry::Sep);
            e.push(Entry::item(2200, "No destination"));
        }
        self.open_pop(Pop::menu(ctx::GO, e, x, y));
    }

    fn cycle_menu(&mut self, d: &Data, x: f32, y: f32) {
        let mut e: Vec<Entry> = Cycle::ALL
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let chain: Vec<String> = c
                    .path(&d.cur, d.home.key)
                    .iter()
                    .map(|p| p.chord.name())
                    .collect();
                Entry::check(3000 + i as u32, c.name(), d.cycle == Some(*c)).hint(chain.join(" "))
            })
            .collect();
        if d.cycle.is_some() {
            e.push(Entry::Sep);
            e.push(Entry::item(3100, "No cycle"));
        }
        self.open_pop(Pop::menu(ctx::CYCLE, e, x, y));
    }

    fn help(&mut self, d: &Data, x: f32, y: f32) {
        let lines: &[(&str, &str)] = if d.mode == Mode::Melody {
            &[
                ("Keys below", "add a note (MIDI keyboard too)"),
                ("Alt+click", "a note: make it a rest"),
                ("Moods", "each one a route of chords under the melody"),
                ("Chord on the map", "use it at that bar; the route adapts"),
                (
                    "Note colours",
                    "white: chord note, colour: tension, red: rubs",
                ),
                ("K", "keep the route as an idea, with its melody"),
                ("Space", "play the melody and its chords"),
            ]
        } else {
            &[
                ("Colour", "the key a chord leads to (around the fifths)"),
                ("Distance", "how far it takes you; brightness: tension"),
                ("Click", "play a chord and move on (1-8: a card)"),
                ("Reading", "hear the chord as another degree"),
                ("Played", "everything you play; K keeps the selection"),
                ("Drag", "into an idea, onto a chord, out to remove"),
                ("Alt+click", "remove a chord, an idea, a section"),
                ("Idea title", "drag it into the song; Ctrl+drag copies"),
                ("Right-drag", "select; right-click: menu; Ctrl+Z: undo"),
            ]
        };
        let e = lines
            .iter()
            .map(|(g, w)| Entry::item(0, *w).hint(*g))
            .collect();
        self.open_pop(Pop::menu(ctx::HELP, e, x, y));
    }

    /// Un evenement pour le popover ouvert ; ce qu'il rend se traduit ici.
    fn pop_event(&mut self, d: &Data, ev: &Ev) -> Vec<Act> {
        let Some(p) = self.pop.as_mut() else {
            return Vec::new();
        };
        if let Ev::Move { x, y, .. } = *ev {
            self.mouse = (x, y);
        }
        let before = p.stamp();
        let was: Vec<R> = p.rects().to_vec();
        let out = p.event(ev);
        let c = p.ctx;
        if p.stamp() != before {
            // Le menu change (survol, sous-menu) : ses cadres d'avant et
            // d'apres.
            let now: Vec<R> = p.rects().to_vec();
            let m = 3.0 * self.s;
            for r in was.into_iter().chain(now) {
                self.hurt(R::new(r.x - m, r.y - m, r.w + 2.0 * m, r.h + 2.0 * m));
            }
        }
        let Some(o) = out else {
            return Vec::new();
        };
        if o.closes() {
            self.pop = None;
        }
        self.dirty = true;
        let menu_on = self.menu_on.take();
        match (c, o) {
            (ctx::CHIP, Out::Pick(id)) => {
                let ids = self.sel.clone();
                let zone = self.zone;
                match (id, zone) {
                    (1, Some(z)) => ids
                        .first()
                        .and_then(|&u| explore_of(d, z, u))
                        .map(|s| vec![Act::Explore(Box::new(s))])
                        .unwrap_or_default(),
                    (2, Some(Zone::Played)) => vec![Act::Keep(ids)],
                    (10..=12, Some(Zone::Idea(idea))) => vec![Act::SetBeats {
                        idea,
                        ids,
                        beats: [2, 4, 8][(id - 10) as usize],
                    }],
                    (3, _) => self.delete_selection().into_iter().collect(),
                    _ => Vec::new(),
                }
            }
            (ctx::IDEA, Out::Pick(id)) => {
                let Some(T::IdeaHead(i) | T::IdeaName(i)) = menu_on else {
                    return Vec::new();
                };
                match id {
                    20 => vec![Act::PlayIdea(i)],
                    21 => vec![Act::AddSection {
                        idea: i,
                        idx: d.board.song.len(),
                    }],
                    22 => {
                        let (x, y) = self.mouse;
                        self.rename(d, i, x, y);
                        Vec::new()
                    }
                    23 => vec![Act::DupIdea(i)],
                    24 => vec![Act::DeleteIdea(i)],
                    _ => Vec::new(),
                }
            }
            (ctx::SECTION, Out::Pick(id)) => {
                let Some(T::Section(i)) = menu_on else {
                    return Vec::new();
                };
                match id {
                    30 => vec![Act::PlaySong(i)],
                    31 => vec![Act::MoveSection {
                        from: i,
                        to: i + 1,
                        copy: true,
                    }],
                    32 => vec![Act::RemoveSection(i)],
                    _ => Vec::new(),
                }
            }
            (ctx::RENAME, Out::Text(name)) => match menu_on {
                Some(T::IdeaHead(i)) => vec![Act::Rename { idea: i, name }],
                _ => Vec::new(),
            },
            (ctx::PICKER, Out::Pick(id)) if id >= 1000 => {
                let k = id - 1000;
                let r = (k / 32) as u8;
                match Q::ALL.get((k % 32) as usize) {
                    Some(q) if r < 12 => vec![Act::Choose(Chord::new(r, *q, d.home.key.sharp()))],
                    _ => Vec::new(),
                }
            }
            (ctx::GO, Out::Pick(id)) => match id {
                2000..=2011 => vec![Act::Dest(Some(Key::major((id - 2000) as u8)))],
                2100..=2111 => vec![Act::Dest(Some(Key::new((id - 2100) as u8, true)))],
                2200 => vec![Act::Dest(None)],
                _ => Vec::new(),
            },
            (ctx::CYCLE, Out::Pick(id)) => match id {
                3000..=3003 => vec![Act::Cycle(Cycle::ALL.get((id - 3000) as usize).copied())],
                3100 => vec![Act::Cycle(None)],
                _ => Vec::new(),
            },
            (ctx::CLEAR, Out::Yes) => vec![Act::ClearAll],
            (ctx::PLACE, Out::Pick(id)) => vec![Act::PlacePick(id)],
            _ => Vec::new(),
        }
    }

    // -----------------------------------------------------------------------
    // Les infobulles, le curseur, l'ecoute au survol
    // -----------------------------------------------------------------------

    /// L'accord a faire entendre sous la souris (l'ecoute au survol).
    pub fn hover_chord(&self, d: &Data) -> Option<Chord> {
        if self.pop.is_some() || self.drag.is_some() {
            return None;
        }
        match self.hover? {
            T::Prop(i) => d.props.get(i).map(|p| p.chord),
            T::PathChord(i, j) => d.paths.get(i).and_then(|p| p.get(j)).map(|p| p.chord),
            T::Tri(r, major) => Some(Chord::new(r, if major { Q::Maj7 } else { Q::M7 }, false)),
            T::Node(_, c) | T::Alt(_, c) => Some(c),
            T::Neck(i) => d
                .harmony
                .and_then(|h| h.routes.get(d.mood))
                .and_then(|r| r.chords.get(i))
                .map(|c| c.chord),
            _ => None,
        }
    }

    /// Le texte de l'infobulle.
    pub fn tip(&self, d: &Data) -> Option<String> {
        if self.pop.is_some() || self.drag.is_some() {
            return None;
        }
        if self.on_tab(self.mouse.0, self.mouse.1) {
            return Some(HANDLE_TIP.into());
        }
        Some(match self.hover? {
            T::Mode(Mode::Chords) => "Explore chords".into(),
            T::Mode(Mode::Melody) => "Harmonize a melody in six moods".into(),
            T::Style(Style::Jazz) => "Jazz: ii–V, substitutions, altered colours".into(),
            T::Style(Style::Pop) => "Pop jazz: sung, ninths and sus, fewer surprises".into(),
            T::Map(MapKind::Orbit) => "What can come next, around the chord you play".into(),
            T::Map(MapKind::Circle) => "The keys around the fifths, and your journey".into(),
            T::Map(MapKind::Tonnetz) => "The fabric of triads: neighbours share two notes".into(),
            T::Go => "Find a way to a key".into(),
            T::Cyc => "Ride a cycle from here".into(),
            T::Hear => format!(
                "Hear chords on hover: {}",
                if d.hear { "on" } else { "off" }
            ),
            T::Undo => "Undo (Ctrl+Z)".into(),
            T::Help => "How to read it".into(),
            T::Guitar => {
                if d.guitar.is_empty() {
                    "No guitar: arm a track with an audio input".into()
                } else if d.listen {
                    format!("Guitar: {} (click: stop listening)", d.guitar)
                } else {
                    format!("Guitar: {} (off)", d.guitar)
                }
            }
            T::Midi => {
                if d.midi.is_empty() {
                    "No MIDI keyboard".into()
                } else {
                    format!("MIDI: {}", d.midi)
                }
            }
            T::Prop(i) => {
                let p = d.props.get(i)?;
                let mut s = format!("{}: {}", p.chord.name(), p.label);
                if !p.also.is_empty() {
                    s += &format!(
                        "\nalso {}",
                        p.also
                            .iter()
                            .take(3)
                            .cloned()
                            .collect::<Vec<_>>()
                            .join(", ")
                    );
                }
                s + "\nClick: play it · drag: into an idea"
            }
            T::Tri(r, major) => format!(
                "{}{}",
                cp_harmony::theory::root_name(r, false),
                if major { "" } else { "m" }
            ),
            T::KeySec(k) => {
                if d.dest == Some(k) {
                    format!("Destination: {}", k.name())
                } else {
                    format!("Find a way to {}", k.name())
                }
            }
            T::Center => "Choose a chord".into(),
            T::Reading(i) => {
                let r = d.readings.get(i)?;
                format!("Hear it as {} of {}", r.role.name, r.key.name())
            }
            T::VPrev | T::VNext => "Another place on the neck".into(),
            T::Replay => "Play (Space)".into(),
            T::PathPlay(_) => "Listen to this path".into(),
            T::PathChord(i, j) => {
                let p = d.paths.get(i)?.get(j)?;
                format!(
                    "{}: {}\nClick: play up to here · drag: into an idea",
                    p.chord.name(),
                    p.label
                )
            }
            T::PathClose => "Close".into(),
            T::Played(u) => {
                let p = d.board.played.iter().find(|p| p.id == u)?;
                format!(
                    "{} · {} in {}\nDrag into an idea · double-click: explore from here · Alt+click: remove",
                    p.chord.name(),
                    p.label,
                    p.ctx.name()
                )
            }
            T::Keep => {
                "Keep the selected chords as a new idea (K)\nNothing selected: the last four".into()
            }
            T::IdeaHead(_) => "Drag into the song · Alt+click: delete · right-click: more".into(),
            T::IdeaName(_) => "Double-click to rename".into(),
            T::IdeaPlay(_) => "Play".into(),
            T::IdeaSend(_) | T::SendSong => "Write to Guitar Tab, at the edit cursor".into(),
            T::IdeaDup(_) => "Duplicate".into(),
            T::IdeaDel(_) => "Delete".into(),
            T::Step(i, s) => {
                let st = d.board.idea(i)?.steps.iter().find(|x| x.id == s)?;
                format!(
                    "{} · {}\nDrag to move · Alt+click: remove · its right edge: length",
                    st.chord.name(),
                    beats_text(st.beats)
                )
            }
            T::StepEdge(..) => "Drag to change the length · double-click: 1 bar".into(),
            T::NewIdea => "Drop chords here to start a new idea".into(),
            T::Section(_) => {
                "Click: play from here · drag to move, Ctrl+drag to copy · Alt+click: remove".into()
            }
            T::PlaySong => "Play the song".into(),
            T::ClearAll => "Clear everything".into(),
            T::Dur(i) => melody::DUR_NAMES[i.min(4)].into(),
            T::Rest => "Rest".into(),
            T::Back => "Remove the last note (Backspace)".into(),
            T::ClearMel => "Clear the melody".into(),
            T::Example => "Load the example melody".into(),
            T::Rhythm(4) => "One chord per bar".into(),
            T::Rhythm(_) => "Two chords per bar".into(),
            T::PlayMel => "Melody and chords (Space)".into(),
            T::Piano(p) => cp_harmony::theory::note_name(p, false),
            T::Mood(m) | T::MoodLabel(m) => MOODS.get(m)?.tip.into(),
            T::Node(_, c) => format!("{} · click: use it at this bar (again: free it)", c.name()),
            T::Alt(_, c) => format!("{} here", c.name()),
            T::Neck(_) => "Drag into an idea".into(),
            T::KeepRoute => "Keep as an idea, with its melody (K)".into(),
            T::Note(i) => melody::note_tip(d, i)?,
            T::IdeaLane(_) | T::Shelf | T::Lane => return None,
        })
    }

    /// Le curseur a montrer.
    pub fn cursor(&self) -> Pointer {
        if self.pop.is_some() {
            return Pointer::Arrow;
        }
        match &self.drag {
            Some(Drag::Dnd { drop, .. }) => match drop {
                Some(Drop::Remove | Drop::SecRemove) => Pointer::Delete,
                _ => Pointer::ItemMove,
            },
            Some(Drag::Resize { .. }) => Pointer::ResizeWE,
            Some(Drag::Dock { .. }) => Pointer::ItemMove,
            _ if self.on_tab(self.mouse.0, self.mouse.1) => {
                let (x, y) = self.mouse;
                self.dock.pointer(self.w, self.h, self.s, x, y)
            }
            _ => match self.hover {
                Some(T::StepEdge(..)) => Pointer::ResizeWE,
                _ => Pointer::Arrow,
            },
        }
    }

    /// Ce qui se glisse en ce moment (pour le dessin).
    pub(crate) fn dnd(&self) -> Option<(&Src, Option<Drop>)> {
        match &self.drag {
            Some(Drag::Dnd { src, drop }) => Some((src, *drop)),
            _ => None,
        }
    }

    /// La duree montree d'un accord pendant qu'on tire son bord.
    pub(crate) fn live_beats(&self, idea: u32, step: u32) -> Option<u8> {
        match self.drag {
            Some(Drag::Resize {
                idea: i,
                step: s,
                beats,
                ..
            }) if i == idea
                && (s == step
                    || (self.zone == Some(Zone::Idea(idea))
                        && self.sel.contains(&step)
                        && self.sel.contains(&s))) =>
            {
                Some(beats)
            }
            _ => None,
        }
    }
}

pub(crate) fn zone_of(t: T) -> Zone {
    match t {
        T::Step(i, _) | T::StepEdge(i, _) => Zone::Idea(i),
        _ => Zone::Played,
    }
}

/// L'accord d'une puce du tableau.
fn chip_chord(d: &Data, zone: Zone, u: u32) -> Option<Chord> {
    match zone {
        Zone::Played => d.board.played.iter().find(|p| p.id == u).map(|p| p.chord),
        Zone::Idea(i) => d
            .board
            .idea(i)?
            .steps
            .iter()
            .find(|s| s.id == u)
            .map(|s| s.chord),
    }
}

/// D'ou repartir pour une puce.
fn explore_of(d: &Data, zone: Zone, u: u32) -> Option<Step> {
    match zone {
        Zone::Played => d
            .board
            .played
            .iter()
            .find(|p| p.id == u)
            .map(|p| Step::of_played(p, 4)),
        Zone::Idea(i) => d.board.idea(i)?.steps.iter().find(|s| s.id == u).cloned(),
    }
}

/// « 1 bar », « ½ bar », « 3 beats ».
pub(crate) fn beats_text(b: u8) -> String {
    match b {
        2 => "½ bar".into(),
        4 => "1 bar".into(),
        b if b % 4 == 0 => format!("{} bars", b / 4),
        1 => "1 beat".into(),
        b => format!("{b} beats"),
    }
}

/// Une proposition devenue un accord d'idee.
pub(crate) fn step_of(p: &Proposal, beats: u8) -> Step {
    Step {
        id: 0,
        chord: p.chord,
        beats,
        tk: p.tk,
        func: p.func,
        label: p.label.clone(),
        after: Some(p.after),
        hint: Some(p.hint()),
    }
}

fn touches(a: &R, b: &R) -> bool {
    a.x <= b.right() && b.x <= a.right() && a.y <= b.bottom() && b.y <= a.bottom()
}

fn union(a: &R, b: &R) -> R {
    let x = a.x.min(b.x);
    let y = a.y.min(b.y);
    R::new(
        x,
        y,
        a.right().max(b.right()) - x,
        a.bottom().max(b.bottom()) - y,
    )
}
