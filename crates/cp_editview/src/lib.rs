//! La fenetre de l'editeur de CP Studio : un item MIDI (piano roll) ou un
//! clip audio (forme d'onde, rognage, fondus, gain, hauteur, vitesse).
//!
//! Sans Windows et sans REAPER : le module lui donne l'item, la vue rend des
//! [`Act`] (ecrire les notes en un pas d'annulation, deplacer le curseur,
//! faire entendre une note...). Tout se dessine dans un `Canvas` et se teste
//! en PNG.
//!
//! - Le « feeling » de REAPER : la table de modificateurs souris de Cedric
//!   (relevee dans son REAPER, ROADMAP_Editeur.md §2), ses raccourcis de
//!   l'editeur MIDI ([`keys`] : les defauts de REAPER et son reaper-kb.ini,
//!   rendus en actions par [`Ed::command`]) et sa molette.
//! - La vue verticale est une CAMERA : tout le clavier defile, la hauteur des
//!   rangs ne change que sur demande (Ctrl + molette). Elle se cadre sur les
//!   notes a l'ouverture d'un item et sur demande, jamais pendant un geste ;
//!   un geste qui sort de la vue la fait defiler (au bord).
//! - « Notes » ne garde que les rangs joues ; la liste est figee pendant un
//!   geste.
//! - Pas de phrase a l'ecran : les explications sont des infobulles
//!   ([`Ed::label`]).

mod bar;
mod draw;
mod hold;
pub mod keys;
pub mod palette;
mod panel;
#[cfg(test)]
mod tests;

pub use cp_roll;
pub use palette::{Cat, Glyph, Op, Palette};
pub use panel::{EnvPt, Pb, Sec, Set, TimeOp};

use cp_roll::expr;
use cp_roll::feel::{Adsr, Feel};
use cp_roll::{MIN_LEN, Note, Roll, Scale, note_name};
use cp_ui::{Button, Ev, Mods, vk};

/// Les rangs montres.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rows {
    /// Tout le clavier, qui defile (cadre sur les notes a l'ouverture).
    Fit,
    /// Seulement les rangs joues.
    Notes,
}

/// La couleur des notes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Colors {
    /// Par canal (une guitare de Guitar Tab : par corde).
    Channel,
    /// Par hauteur : les octaves partagent la couleur.
    Pitch,
    Velocity,
}

impl Colors {
    pub fn key(self) -> &'static str {
        match self {
            Colors::Channel => "channel",
            Colors::Pitch => "pitch",
            Colors::Velocity => "velocity",
        }
    }

    pub fn from_key(s: &str) -> Colors {
        match s {
            "pitch" => Colors::Pitch,
            "velocity" => Colors::Velocity,
            _ => Colors::Channel,
        }
    }

    pub fn next(self) -> Colors {
        match self {
            Colors::Channel => Colors::Pitch,
            Colors::Pitch => Colors::Velocity,
            Colors::Velocity => Colors::Channel,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Colors::Channel => "by channel",
            Colors::Pitch => "by pitch",
            Colors::Velocity => "by velocity",
        }
    }
}

/// Les pas de grille (noires).
pub const GRIDS: [(&str, f64); 9] = [
    ("1/1", 4.0),
    ("1/2", 2.0),
    ("1/4", 1.0),
    ("1/8", 0.5),
    ("1/16", 0.25),
    ("1/32", 0.125),
    ("1/64", 0.0625),
    ("1/8T", 1.0 / 3.0),
    ("1/16T", 1.0 / 6.0),
];

pub fn grid_name(g: f64) -> &'static str {
    GRIDS
        .iter()
        .find(|x| (x.1 - g).abs() < 1e-9)
        .map_or("grid", |x| x.0)
}

/// La grille d'une action « Grid: Set to ... » de l'editeur MIDI (noires).
fn grid_of(cmd: u32) -> Option<f64> {
    Some(match cmd {
        40204 | 41015 => 4.0,
        40203 | 41014 => 2.0,
        40201 | 41013 => 1.0,
        40197 | 41012 => 0.5,
        40192 | 41011 => 0.25,
        40190 | 41010 => 0.125,
        41020 | 41009 => 0.0625,
        41019 | 41008 => 0.03125,
        40205 | 41016 => 8.0,
        40207 | 41017 => 16.0,
        40202 => 4.0 / 3.0,
        40199 => 2.0 / 3.0,
        40193 => 1.0 / 3.0,
        40191 => 1.0 / 6.0,
        40189 => 1.0 / 12.0,
        _ => return None,
    })
}

/// Les rythmes euclidiens de la palette, au depart : (coups, cases).
pub use cp_palette::EUCLID;

/// Allonge les notes choisies (REAPER : rien sans selection).
fn lengthen(r: &mut Roll, d: f64) -> usize {
    let k = r.sel_count();
    if k > 0 {
        r.resize_sel(d);
    }
    k
}

/// Un item MIDI ouvert.
#[derive(Clone, Debug, Default)]
pub struct Midi {
    pub roll: Roll,
    pub name: String,
    /// Le GUID de l'item.
    pub item: String,
    /// L'item dans le projet (noires).
    pub qn0: f64,
    pub qn1: f64,
    /// Les pitch bends et les pedales legato, rattaches aux notes lues : ils
    /// les suivent (et se dessinent sur elles).
    pub expr: cp_roll::expr::Expr,
    /// Une case de la Session (pas un item) : sa longueur se regle ici
    /// (÷2, ×2).
    pub cell: bool,
    /// Une case : la probabilite des notes (%), par numero de note ; une
    /// copie prend celle de sa note d'origine (`src`) ; absente : 100.
    pub probs: std::collections::HashMap<u64, u8>,
    /// Une case : l'accolade (noires). `loop_b <= loop_a` : le clip entier
    /// boucle ; sinon la premiere passe joue depuis le debut, puis
    /// `loop_a..loop_b` tourne.
    pub loop_a: f64,
    pub loop_b: f64,
    /// Le jeu des notes. Une case : vivant (elle le garde, il sonne). Un
    /// item : un apercu, « Apply » l'ecrit dans les notes.
    pub feel: Feel,
}

impl Midi {
    /// La probabilite d'une note (%).
    pub fn prob(&self, n: &Note) -> u8 {
        self.probs
            .get(&n.id)
            .or_else(|| self.probs.get(&n.src))
            .copied()
            .unwrap_or(100)
    }

    /// La boucle d'une case : (debut, fin) en noires.
    pub fn loop_span(&self) -> (f64, f64) {
        let len = self.qn1 - self.qn0;
        let a = self.loop_a.max(0.0);
        let b = self.loop_b.min(len);
        if b > a + 1e-9 { (a, b) } else { (0.0, len) }
    }

    /// Pose la boucle `a..b` d'une case ; tout le clip : aucune accolade
    /// (elle suit la longueur).
    pub fn set_loop(&mut self, a: f64, b: f64) {
        let len = self.qn1 - self.qn0;
        let whole = a <= 1e-9 && b >= len - 1e-9;
        (self.loop_a, self.loop_b) = if whole { (0.0, 0.0) } else { (a, b.min(len)) };
    }

    /// Une autre longueur : la boucle reste dans le clip, et celle qui
    /// allait jusqu'au bout y va encore.
    fn set_len(&mut self, len: f64) {
        let old = self.qn1 - self.qn0;
        let (a, b) = self.loop_span();
        self.qn1 = self.qn0 + len;
        let b = if b >= old - 1e-9 { len } else { b.min(len) };
        self.set_loop(if a < b - 1e-9 { a } else { 0.0 }, b);
    }
}

/// Le presse-papiers d'un clip a l'autre : ses notes, et ce que chacune
/// portait la-bas (sa chance, son expression).
#[derive(Clone, Debug, Default)]
struct Carry {
    notes: Vec<Note>,
    with: Vec<(u8, Vec<expr::Ev>)>,
}

/// Une note d'une prise MIDI qui court (la Session) : montree en rouge
/// par-dessus le clip tant que la prise court. Une note encore tenue finit
/// a la tete de la prise.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiveNote {
    pub qn0: f64,
    pub qn1: f64,
    pub pitch: i32,
    pub vel: i32,
}

/// Un clip audio ouvert. Les durees sont en noires du projet.
#[derive(Clone, Debug, Default)]
pub struct Audio {
    pub name: String,
    pub item: String,
    pub qn0: f64,
    pub qn1: f64,
    pub gain_db: f32,
    pub fade_in: f64,
    pub fade_out: f64,
    /// Demi-tons, et vitesse de lecture.
    pub pitch: f64,
    pub rate: f64,
    pub reverse: bool,
    /// -1 (gauche) .. 1 (droite).
    pub pan: f64,
    /// Le fondu de la boucle, en noires (une case).
    pub xfade: f64,
    /// L'enveloppe d'une case, en secondes.
    pub env: Option<Adsr>,
    /// La forme d'onde : (min, max) par colonne sur `pk.0 .. pk.1` noires.
    pub peaks: Vec<(f32, f32)>,
    pub pk: (f64, f64, usize),
    /// Une case audio de la Session (pas un item) : son fichier entier
    /// s'etale sur `0 .. src_qn`, la region qui joue est `qn0 .. qn1`.
    pub cell: Option<Cell>,
}

/// Ce qu'une case audio ajoute a un clip audio.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cell {
    /// Le fichier entier, en noires (a la vitesse de la case).
    pub src_qn: f64,
    /// Vrai : la region boucle ; faux : elle joue une fois par passe.
    pub looped: bool,
    /// Comment elle suit le tempo : 0 Repitch, 1 Stretch, 2 sans.
    pub tempo: u8,
    /// Le tempo de la source (trouve ou declare), et s'il est declare.
    pub src_bpm: Option<f64>,
    pub bpm_set: bool,
}

/// Ce que la section Clip montre d'une case de la Session.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CellInfo {
    /// Le nom donne au clip (vide : aucun, la vue montre celui par defaut).
    pub named: String,
    /// La couleur a l'ecran (celle du clip, sinon celle de sa piste).
    pub color: (u8, u8, u8),
    /// Sa longueur en mesures, et sa signature (`None` : celle du projet).
    pub bars: f64,
    pub sig: Option<(u32, u32)>,
    /// Vrai : elle entre en phase ; faux : elle part de son debut.
    pub phase: bool,
    /// Vrai : elle joue une fois et se tait.
    pub once: bool,
}

#[derive(Clone, Debug, Default)]
pub enum Clip {
    #[default]
    None,
    Midi(Midi),
    Audio(Audio),
}

/// La partie d'une note sous la souris.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Body,
    Left,
    Right,
}

/// Une cible.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hit {
    None,
    Ruler,
    /// Un rang du clavier.
    Key(i32),
    Note {
        id: u64,
        part: Part,
    },
    /// La grille vide.
    Grid,
    /// La barre de velocite d'une note.
    Vel(u64),
    VelLane,
    VScroll,
    HScroll,
    // La barre
    /// Le nom du clip : ouvre sa section.
    ClipName,
    Play,
    Snap,
    GridMenu,
    ScaleMenu,
    Follow,
    /// L'oeil : ce qu'on montre.
    Eye,
    /// La carte d'aide, ouverte par l'oeil (un clic la ferme).
    Help,
    /// Le panneau de gauche, et ce qu'il pose sur les notes ou sur l'onde.
    Pan(Pb),
    // Le clip audio
    Wave,
    EdgeL,
    EdgeR,
    FadeIn,
    FadeOut,
    Gain,
    Reverse,
    Normalize,
    /// Une case : boucle, ou une fois.
    LoopToggle,
    /// Une case : sa longueur, la moitie, le double.
    LenChip,
    LenHalf,
    LenDouble,
    /// Une case MIDI : la poignee de sa fin, sur la regle (tirer : sa
    /// longueur).
    CellEnd,
    /// Une case MIDI : le debut de sa boucle, sa fin, et elle entiere, sur
    /// la regle.
    CellLoop,
    CellLoopEnd,
    CellLoopBody,
    /// La lane du bas : velocite ou probabilite (une case).
    LaneMode,
    // La palette du clic droit
    /// Un groupe (rang dans [`Cat::EDITOR`]).
    PalCat(u8),
    /// Une operation (son numero).
    PalOp(u32),
    /// Le fond de la palette (le clic n'y fait rien).
    Palette,
    /// Les poignees du bend d'une note : son sommet, son pied.
    BendPeak(u64),
    BendFoot(u64),
    /// La poignee de la vue ancree (la deplacer d'un docker a l'autre).
    DockHandle,
}

/// Les listes que la vue fait ouvrir ([`Act::Pick`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    /// Ce qu'on montre : couleurs, rangs, lane, Hear, le temps de l'item.
    Eye,
    /// Un choix d'un outil de MAKE (son rang dans le panneau).
    Make(u8),
}

/// Une ligne d'une liste.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Choice {
    pub text: String,
    /// Cochee.
    pub on: bool,
    /// Un titre de groupe (ne se choisit pas).
    pub head: bool,
    /// La liste reste ouverte apres le clic (une case a cocher).
    pub stay: bool,
}

/// Ce que le module doit faire.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    /// Ecrire les notes dans l'item, en un pas d'annulation.
    Commit(&'static str),
    Seek(f64),
    Play,
    Undo,
    Redo,
    /// Faire entendre une note (tenue jusqu'a `AuditionOff` si `hold`).
    Audition {
        pitch: i32,
        chan: i32,
        vel: i32,
        hold: bool,
    },
    AuditionOff,
    GridMenu {
        x: f32,
        y: f32,
    },
    ScaleMenu {
        x: f32,
        y: f32,
    },
    /// Clic droit sur la barre : la place de la fenetre.
    ViewMenu {
        x: f32,
        y: f32,
    },
    /// Ouvrir l'item dans l'editeur MIDI de REAPER.
    OpenReaper,
    /// Une action de la fenetre principale de REAPER (le transport).
    Main(u32),
    /// Fermer l'editeur (« File: Close window »).
    Close,
    /// Le clip audio : poser ses valeurs (pendant le geste, sans annulation),
    /// puis un pas d'annulation a la fin.
    AudioLive,
    AudioCommit(&'static str),
    /// Une case MIDI : le menu des longueurs, sous la puce.
    LenMenu {
        x: f32,
        y: f32,
    },
    AudioReverse,
    AudioNormalize,
    /// Une case MIDI : l'appelant ecrit TOUT ce que la vue en tient (notes,
    /// chances, longueur, boucle, FEEL, gamme, et de [`Ed::info`] : phase et
    /// « une fois »). `CellLive` pendant un geste, sans pas d'annulation ;
    /// `CellCommit` a la fin, en un pas.
    CellLive,
    CellCommit(&'static str),
    /// Un choix du panneau ou de la barre : l'appelant montre
    /// [`Ed::pick_list`] sous ce point, puis rend le rang choisi a
    /// [`Ed::pick`].
    Pick {
        what: Pick,
        x: f32,
        y: f32,
    },
    /// La section Clip : taper un nom, le menu des couleurs, celui des
    /// signatures, sous leur bouton.
    CellName {
        x: f32,
        y: f32,
    },
    CellColor {
        x: f32,
        y: f32,
    },
    CellSig {
        x: f32,
        y: f32,
    },
    /// Une case audio : comment elle suit le tempo ([`Cell::tempo`]), le
    /// tempo declare de sa source (`None` : le rechercher).
    CellTempo(u8),
    CellBpm(Option<f64>),
    /// Le cadenas : l'editeur garde ce clip quoi qu'on choisisse ailleurs.
    Lock(bool),
    /// L'etat du panneau (la section ouverte, sa largeur, l'epingle) a
    /// change : l'appelant le garde ([`Ed::panel_text`]).
    PanelKeep,
    /// La saisie pas a pas : ecouter (ou plus) les claviers MIDI.
    StepListen(bool),
    /// La poignee de la vue est tiree : passer le glisser a REAPER.
    DockGrab,
    /// Un autre onglet du docker est clique : montrer sa vue.
    DockSwitch(usize),
    /// La croix d'un onglet du docker (ou le bouton du milieu sur lui) :
    /// fermer sa vue.
    DockClose(usize),
}

/// Une cible de la barre : rectangle et ce qu'elle est.
pub type HBox = (f32, f32, f32, f32, Hit);

/// Les zones (calculees au dessin).
#[derive(Clone, Copy, Debug, Default)]
pub struct Lay {
    pub w: f32,
    pub h: f32,
    pub bar_h: f32,
    /// Le haut de la regle.
    pub top: f32,
    pub ruler_h: f32,
    /// Le contenu qui defile : son bord gauche et sa largeur.
    pub sx: f32,
    pub sw: f32,
    /// La zone des rangs (ou de l'onde) : son haut et sa hauteur.
    pub gy: f32,
    pub gh: f32,
    /// La couche de velocite.
    pub vel_y: f32,
    pub vel_h: f32,
    /// La barre horizontale.
    pub hs_y: f32,
    pub hs_h: f32,
    /// Pixels par noire, hauteur d'un rang, hauteur de tous les rangs.
    pub ppq: f32,
    pub rh: f32,
    pub content_h: f32,
}

#[derive(Clone, Debug)]
enum Drag {
    /// Un appui pas encore decide (clic ou glisser) : sur une note (`id`) ou
    /// sur la grille vide.
    Press {
        x0: f32,
        y0: f32,
        id: Option<u64>,
        mods: Mods,
        right: bool,
    },
    Move {
        x0: f32,
        y0: f32,
        /// La noire sous la souris a l'appui (le geste se compte en noires :
        /// le defilement au bord ne le fausse pas).
        qp: f64,
        base: Vec<Note>,
        /// La note saisie (l'arpege s'ecarte autour d'elle).
        id: u64,
        /// Le debut de la note saisie, et le rang de reference de la souris.
        anchor_q: f64,
        anchor_p: i32,
        /// La hauteur de la note saisie (celle qu'on entend).
        pitch0: i32,
        snap: bool,
        /// 0 libre, 1 temps seul, 2 hauteur seule, 3 a decider.
        axis: u8,
        copy: bool,
        /// Les hauteurs hors de la gamme (REAPER : « ignoring scale/key »).
        free: bool,
        /// Ecarter les debuts selon la hauteur (« arpeggiate »).
        arp: bool,
        heard: i32,
    },
    /// Peindre des notes et des accords : une case par pas de grille, et
    /// chaque hauteur traversee dans un meme pas fait un accord.
    Chords {
        cells: Vec<(f64, i32)>,
        /// La derniere case : (pas, hauteur).
        at: Option<(f64, i32)>,
    },
    Edge {
        qp: f64,
        base: Vec<Note>,
        id: u64,
        left: bool,
        snap: bool,
        solo: bool,
        stretch: bool,
    },
    Insert {
        id: u64,
        q0: f64,
        heard: i32,
    },
    Erase {
        any: bool,
    },
    /// Le lasso : son coin de depart dans le contenu (noire, et ordonnee
    /// dans les rangs), son coin courant a l'ecran.
    Marquee {
        q0: f64,
        cy0: f32,
        x1: f32,
        y1: f32,
        add: bool,
    },
    Paint {
        q0: f64,
        p0: i32,
        q1: f64,
        p1: i32,
    },
    /// Maj : `fine`, la souris et la valeur d'ou part le geste fin.
    Vel {
        base: Vec<Note>,
        id: u64,
        fine: Option<(f32, f64)>,
    },
    Range {
        q0: f64,
    },
    Hand {
        y0: f32,
        v0: f32,
        z0: f32,
        q: f64,
        ruler: bool,
        zooming: bool,
    },
    HScroll {
        x0: f32,
        s0: f64,
    },
    VScroll {
        y0: f32,
        v0: f32,
    },
    /// Le clip audio : la poignee, la souris et la valeur au depart ; Maj :
    /// un reglage va dix fois plus fin.
    Audio {
        what: Hit,
        x0: f32,
        y0: f32,
        v0: f64,
        fine: bool,
    },
    /// La fin d'une case MIDI, tiree sur la regle : sa fin au depart, et
    /// l'ecart entre elle et la souris (en noires : le defilement au bord ne
    /// fausse pas le geste).
    CellLen {
        off: f64,
        v0: f64,
    },
    /// La boucle d'une case, tiree sur la regle (son debut, sa fin, ou elle
    /// entiere) : l'ecart entre ce bord et la souris, et la boucle au depart.
    CellLoop {
        what: Hit,
        off: f64,
        from: (f64, f64),
        moved: bool,
    },
    /// La probabilite des notes choisies, tiree dans la lane du bas : celles
    /// d'avant le geste.
    Chance {
        base: std::collections::HashMap<u64, u8>,
        p0: u8,
        id: u64,
        fine: Option<(f32, f64)>,
    },
    /// Un geste du panneau.
    Pan(panel::PanDrag),
    /// La poignee de la vue, appuyee : un glisser au-dela de quelques
    /// pixels la passe a REAPER.
    Handle {
        x0: f32,
        y0: f32,
    },
    /// Une poignee du bend d'une note : le sommet (de combien, et quand il
    /// y arrive) ou le pied (quand il part). La courbe au depart, relative a
    /// la note, et ses deux poignees (noires depuis la note, demi-tons).
    Bend {
        id: u64,
        peak: bool,
        x0: f32,
        y0: f32,
        orig: Vec<(f64, f32)>,
        foot: Option<(f64, f32)>,
        top: (f64, f32),
        moved: bool,
    },
}

/// La velocite d'une note neuve, et celle que rend le double-clic.
const VEL_DEFAULT: i32 = 100;

pub struct Ed {
    pub clip: Clip,
    pub sig: (i32, i32),
    pub bpm: f64,
    /// Pixels par noire a 96 DPI.
    pub zoom: f32,
    /// La noire au bord gauche.
    pub scroll: f64,
    pub vscroll: f32,
    pub rows_mode: Rows,
    /// Le mode choisi par l'utilisateur (ce qui se garde) : un kit ouvre en
    /// mode Notes sans le changer.
    pub rows_pref: Rows,
    /// Les noms des notes que l'instrument porte (les sons d'un kit du
    /// Sampler) : en mode Notes, ces rangs se montrent meme vides, nommes.
    pub row_names: Vec<(i32, String)>,
    pub colors: Colors,
    pub snap: bool,
    pub grid: f64,
    /// La quantification : force et swing (0..1).
    pub strength: f64,
    pub swing: f64,
    pub vel_lane: bool,
    pub follow: bool,
    pub playhead: Option<f64>,
    pub playing: bool,
    /// Le curseur d'edition de REAPER (montre aussi pendant la lecture).
    pub edit_cursor: Option<f64>,
    /// La ligne verticale a la souris (les reglages de REAPER) et sa place.
    pub guide: cp_ui::Guide,
    pub guide_q: Option<f64>,
    /// Le passage choisi sur la regle (noires).
    pub range: Option<(f64, f64)>,
    /// La boucle de REAPER, allumee (noires du projet) : celle d'un item.
    pub repeat: Option<(f64, f64)>,
    pub status: String,
    pub lay: Lay,
    pub scale: f32,
    /// Entendre la note qu'on touche (par la piste de l'item).
    pub hear: bool,
    /// La hauteur d'un rang (px a 96 DPI) : elle change sur demande (Ctrl +
    /// molette, un cadrage), et suit la hauteur de la vue ([`hold`]).
    pub row_h: f32,
    /// Ce que la vue montre, quelle que soit sa taille.
    pub(crate) hold: hold::Hold,
    /// Le cadrage vertical a faire des que la hauteur de la vue est connue.
    want_fit: bool,
    /// ... ou seulement ramener les notes a l'ecran si aucune n'y est.
    want_reveal: bool,
    /// Une prise MIDI qui court sur la case ouverte : ce qu'elle a deja pris
    /// (`Some` des son depart, meme vide : la regle passe au rouge).
    pub live: Option<Vec<LiveNote>>,
    /// Une note neuve de la prise : son rang a l'ecran.
    want_live: bool,
    /// La lane du bas montre la probabilite des notes (une case) au lieu de
    /// leur velocite.
    pub lane_chance: bool,
    /// Les rangs montres, du haut vers le bas.
    pub(crate) rows: Vec<i32>,
    pub(crate) boxes: Vec<HBox>,
    pub(crate) hover: Hit,
    drag: Option<Drag>,
    /// La derniere position de la souris (le defilement au bord, les actions
    /// « sous la souris »).
    mouse: (f32, f32, Mods),
    last_len: f64,
    last_vel: i32,
    last_chan: i32,
    /// Le hasard reproductible des arpeges (un tirage par geste).
    gen_seed: u64,
    /// La saisie pas a pas depuis un clavier MIDI.
    pub step_input: bool,
    /// Le dernier pas pose : sa place, sa longueur, son heure (les notes
    /// jouees ensemble font un accord).
    step: Option<(f64, f64, std::time::Instant)>,
    /// Les notes, la barre et la regle sont a redessiner ; le panneau aussi
    /// s'il montre autre chose (voir [`Ed::take_damage`]).
    dirty: bool,
    /// Toute la vue est a redessiner.
    full: bool,
    /// Seul le panneau a pu changer.
    pan_touch: bool,
    /// Le dernier dessin portait une palette ou la carte d'aide.
    over: bool,
    /// Les zones a redessiner quand tout ne l'est pas (un survol).
    damage: Vec<cp_gfx::IRect>,
    /// Le panneau de gauche.
    pub(crate) pan: panel::Panel,
    /// Ce qu'on entend, et ce qu'un outil donnerait.
    pub(crate) heard: panel::Heard,
    /// Montrer ces hauteurs, si elles tiennent (l'apercu d'un accord, une
    /// transposition).
    want_span: Option<(i32, i32)>,
    carry: Carry,
    /// La palette du clic droit, ouverte.
    pub palette: Option<Palette>,
    /// Le groupe qu'elle ouvre (le dernier utilise).
    pub pal_last: Cat,
    /// Les rythmes euclidiens de la palette (la molette les change).
    pub euclid: [(usize, usize); 6],
    /// La note dont on montre les poignees du bend (survolee, ou qu'on
    /// vient de quitter vers une poignee).
    pub(crate) bend_note: Option<u64>,
    /// Les onglets du docker de la vue ancree (le module les pose).
    pub dock: cp_ui::handle::DockTabs,
    /// La timeline de l'item seul : les mesures comptees depuis son debut
    /// (la grille, le magnetisme, la quantification aussi), la vue bornee a
    /// l'item ; sinon la timeline du projet.
    pub isolate: bool,
    /// Une case ouverte : ce que montre la section Clip (`None` : un item).
    pub info: Option<CellInfo>,
    /// Le cadenas est ferme.
    pub lock: bool,
}

/// La hauteur d'un rang par defaut, et ses bornes (px a 96 DPI).
pub const ROW_H: f32 = 14.0;
const ROW_MIN: f32 = 5.0;
const ROW_MAX: f32 = 64.0;
/// Les bornes du zoom (px par noire a 96 DPI).
const ZOOM_MIN: f32 = 4.0;
const ZOOM_MAX: f32 = 1600.0;

impl Default for Ed {
    fn default() -> Self {
        Ed::new()
    }
}

const EPS: f64 = 1e-9;

impl Ed {
    pub fn new() -> Ed {
        Ed {
            clip: Clip::None,
            sig: (4, 4),
            bpm: 120.0,
            zoom: 80.0,
            scroll: 0.0,
            vscroll: 0.0,
            rows_mode: Rows::Fit,
            rows_pref: Rows::Fit,
            row_names: Vec::new(),
            colors: Colors::Channel,
            snap: true,
            grid: 0.25,
            strength: 1.0,
            swing: 0.0,
            vel_lane: true,
            follow: true,
            playhead: None,
            playing: false,
            range: None,
            repeat: None,
            status: String::new(),
            lay: Lay::default(),
            scale: 1.0,
            hear: true,
            row_h: ROW_H,
            hold: hold::Hold::default(),
            want_fit: true,
            want_reveal: false,
            live: None,
            want_live: false,
            lane_chance: false,
            rows: Vec::new(),
            boxes: Vec::new(),
            hover: Hit::None,
            drag: None,
            mouse: (0.0, 0.0, Mods::default()),
            last_len: 0.25,
            last_vel: VEL_DEFAULT,
            last_chan: 0,
            gen_seed: 0,
            step_input: false,
            step: None,
            dirty: true,
            full: true,
            pan_touch: false,
            over: false,
            pan: panel::Panel::default(),
            heard: panel::Heard::default(),
            want_span: None,
            carry: Carry::default(),
            edit_cursor: None,
            guide: cp_ui::Guide::default(),
            guide_q: None,
            damage: Vec::new(),
            palette: None,
            pal_last: Cat::default(),
            euclid: EUCLID,
            bend_note: None,
            dock: cp_ui::handle::DockTabs::new("Editor"),
            isolate: false,
            info: None,
            lock: false,
        }
    }

    /// Tout est a redessiner.
    pub fn mark(&mut self) {
        self.full = true;
        self.dirty = true;
    }

    pub fn take_dirty(&mut self) -> bool {
        self.damage.clear();
        self.full = false;
        std::mem::take(&mut self.pan_touch) | std::mem::take(&mut self.dirty)
    }

    /// Quelque chose est a redessiner (tout, ou des zones).
    pub fn needs_draw(&self) -> bool {
        self.dirty || self.pan_touch || !self.damage.is_empty()
    }

    /// Les zones de la scene a redessiner : toute la vue, ou celles d'un
    /// survol ; vide : rien.
    /// `w x h` : la taille de la fenetre (pas celle du dernier dessin, qui
    /// n'existe pas encore apres une ouverture ou un rechargement : la vue
    /// restait noire).
    ///
    /// Le panneau ne coute rien quand il montre la meme chose : pendant un
    /// geste sur les notes, elles seules se redessinent.
    pub fn take_damage(&mut self, w: i32, h: i32) -> Vec<cp_gfx::IRect> {
        let full = std::mem::take(&mut self.full);
        let dirty = std::mem::take(&mut self.dirty);
        let touch = std::mem::take(&mut self.pan_touch);
        let over = self.over || self.palette.is_some() || self.pan.help;
        if full || (dirty && over) {
            self.damage.clear();
            return vec![cp_gfx::IRect::new(0, 0, w, h)];
        }
        let edge = self.pan.right as i32;
        if dirty {
            self.damage.push(cp_gfx::IRect::new(edge, 0, w - edge, h));
        }
        if (dirty || touch) && self.pan_sig(w, h) != self.pan.drawn {
            self.damage.push(cp_gfx::IRect::new(0, 0, edge, h));
        }
        let v = cp_gfx::layers::merge(std::mem::take(&mut self.damage));
        if v.len() > 4 {
            return vec![v.iter().fold(cp_gfx::IRect::default(), |a, r| a.union(r))];
        }
        v
    }

    /// La cible survolee change : seules ses deux places se redessinent.
    fn set_hover(&mut self, h: Hit) {
        if h == self.hover {
            return;
        }
        let pad = (3.0 * self.scale).ceil();
        let old = self.hover;
        let two = [old, h].map(|h| match h {
            Hit::Pan(Pb::Back) => None,
            h => self.rect_of(h),
        });
        for r in two.into_iter().flatten() {
            let r = (r.0 - pad, r.1 - pad, r.2 + 2.0 * pad, r.3 + 2.0 * pad);
            self.damage.push(irect(r));
        }
        let wide = |h: Hit| match h {
            // Le bord du panneau, la fin et la boucle du clip : des traits
            // sans boite.
            Hit::None | Hit::Pan(Pb::Back) | Hit::Grid | Hit::Ruler => false,
            h => self.rect_of(h).is_none(),
        };
        if wide(old) || wide(h) {
            self.dirty = true;
        }
        self.hover = h;
        self.pan_hover(h);
    }

    /// Les traits qui bougent seuls par-dessus la scene : la ligne a la
    /// souris, le curseur d'edition, la tete de lecture (un pixel, comme
    /// REAPER), de la regle au bas de la grille.
    pub fn strokes(&self, th: &cp_ui::Theme) -> Vec<cp_gfx::layers::Stroke> {
        use cp_gfx::layers::Stroke;
        let l = self.lay;
        let (top, bot) = (l.top as i32, l.hs_y as i32);
        let mut out = Vec::new();
        let mut line = |q: f64, c: cp_gfx::Color| {
            let x = self.x_of(q).round();
            if x >= l.sx && x < l.sx + l.sw && bot > top {
                out.push(Stroke {
                    r: cp_gfx::IRect::new(x as i32, top, 1, bot - top),
                    c,
                });
            }
        };
        if let (true, Some(q)) = (self.guide.on, self.guide_q) {
            line(q, self.guide.color.unwrap_or(th.text_faint));
        }
        if let Some(q) = self.edit_cursor {
            line(q, th.rp.m_edit_cursor);
        }
        if let (true, Some(q)) = (self.playing, self.playhead) {
            line(
                q,
                if self.live.is_some() {
                    th.error
                } else {
                    th.playhead
                },
            );
        }
        out
    }

    /// Une edition au survol (les touches de l'arrangement de Cedric : Q, D,
    /// S, Z, A, E) : sur la note sous la souris, a la souris calee sur la
    /// grille (Maj : sans) ; dans un clip audio, ses bords et ses fondus.
    pub fn hover_edit(&mut self, e: cp_ui::HoverEdit) -> Vec<Act> {
        use cp_ui::HoverEdit as H;
        self.dirty = true;
        let (mx, my, m) = self.mouse;
        let q = self.snap_near(self.qn_of(mx), !m.shift);
        if let Some(a) = self.audio_mut() {
            let (q0, q1) = (a.qn0, a.qn1);
            if q <= q0 + 1e-6 || q >= q1 - 1e-6 {
                return Vec::new();
            }
            let label = match e {
                H::TrimLeft => {
                    a.qn0 = q;
                    a.fade_in = a.fade_in.min(q1 - q);
                    "CP Editor: trim clip start"
                }
                H::TrimRight => {
                    a.qn1 = q;
                    a.fade_out = a.fade_out.min(q - q0);
                    "CP Editor: trim clip end"
                }
                H::FadeIn => {
                    a.fade_in = q - q0;
                    "CP Editor: fade in"
                }
                H::FadeOut => {
                    a.fade_out = q1 - q;
                    "CP Editor: fade out"
                }
                H::Split | H::Delete => return Vec::new(),
            };
            return vec![Act::AudioLive, Act::AudioCommit(label)];
        }
        match e {
            H::Delete => self.named_cmd(keys::Named::DeleteUnderMouse),
            H::Split => self.named_cmd(keys::Named::Split),
            H::TrimLeft | H::TrimRight => {
                let Some((id, _)) = self.note_at(mx, my) else {
                    return Vec::new();
                };
                let left = e == H::TrimLeft;
                let heard: Vec<Note> = self
                    .midi()
                    .map(|m| m.roll.notes.iter().map(|n| self.played(n)).collect())
                    .unwrap_or_default();
                let Some(md) = self.midi_mut() else {
                    return Vec::new();
                };
                // La note sous la souris ; choisie, toutes les choisies que la
                // souris traverse.
                let sel = md.roll.get(id).is_some_and(|n| n.sel);
                // Ce qui se coupe est ce qu'on entend ; ce qui s'ecrit
                // tient compte de Gate.
                let gate = md.feel.gate / 100.0;
                let heard: Vec<Note> = heard
                    .iter()
                    .filter(|n| sel || n.id == id)
                    .copied()
                    .collect();
                let mut k = 0;
                for p in heard {
                    if (sel && !p.sel) || q <= p.qn0 + 1e-6 || q >= p.end() - 1e-6 {
                        continue;
                    }
                    let Some(n) = md.roll.get_mut(p.id) else {
                        continue;
                    };
                    if left {
                        n.qn0 = q;
                        n.len = (p.end() - q) / gate;
                    } else {
                        n.len = (q - p.qn0) / gate;
                    }
                    k += 1;
                }
                self.commit_if(
                    k,
                    if left {
                        "CP Editor: trim note start"
                    } else {
                        "CP Editor: trim note end"
                    },
                )
            }
            H::FadeIn | H::FadeOut => Vec::new(),
        }
    }

    /// Le curseur de REAPER a montrer : celui du geste en cours, sinon celui
    /// que ferait un geste ici avec ces touches (Ctrl sur une note : la
    /// copie ; Alt : la gomme ; un bord : la longueur...), comme l'editeur MIDI
    /// de REAPER et la table souris de Cedric.
    pub fn pointer(&self, x: f32, y: f32, m: Mods) -> cp_ui::Pointer {
        use cp_ui::Pointer as P;
        if let Some(d) = &self.drag {
            match d {
                Drag::Hand { .. } => return P::HandScroll,
                Drag::Marquee { .. } => return P::Marquee,
                Drag::Move {
                    copy, axis, arp, ..
                } => {
                    return if *arp {
                        P::NoteArp
                    } else if *copy {
                        P::NoteCopy
                    } else {
                        match axis {
                            1 => P::NoteMoveH,
                            2 => P::NoteMoveV,
                            _ => P::Arrow,
                        }
                    };
                }
                Drag::Edge { left, stretch, .. } => {
                    return match (*left, *stretch) {
                        (true, false) => P::NoteEdgeLeft,
                        (false, false) => P::NoteEdgeRight,
                        (true, true) => P::NoteStretchLeft,
                        (false, true) => P::NoteStretchRight,
                    };
                }
                Drag::Insert { .. } => return P::NoteDraw,
                Drag::Paint { .. } => return P::NotePaint,
                Drag::Chords { .. } => return P::NoteChord,
                Drag::Erase { .. } => return P::NoteErase,
                Drag::Vel { .. } => return P::NoteVel,
                Drag::Range { .. } => return P::TimeSelEdge,
                Drag::CellLen { .. } => return P::TrimRight,
                Drag::CellLoop { what, .. } => return loop_pointer(*what),
                Drag::Pan(d) => return self.pan_pointer(d.target()),
                Drag::Chance { .. } => return P::NoteVel,
                Drag::HScroll { .. } | Drag::VScroll { .. } => return P::Arrow,
                Drag::Audio { what, .. } => return self.audio_pointer(*what),
                Drag::Bend { peak, .. } => {
                    return if *peak { P::NoteMoveV } else { P::NoteMoveH };
                }
                Drag::Handle { .. } => return P::ItemMove,
                Drag::Press { .. } => {}
            }
        }
        match self.hit(x, y) {
            Hit::Note { part, .. } => match part {
                Part::Left if m.alt => P::NoteStretchLeft,
                Part::Right if m.alt => P::NoteStretchRight,
                Part::Left => P::NoteEdgeLeft,
                Part::Right => P::NoteEdgeRight,
                Part::Body => match (m.shift, m.ctrl, m.alt, m.win) {
                    (true, true, true, false) => P::NoteMoveV,
                    (_, true, false, true) => P::NoteArp,
                    (false, true, false, false) => P::NoteCopy,
                    (_, false, true, false) => P::NoteErase,
                    _ => P::Arrow,
                },
            },
            Hit::Grid => match (m.shift, m.ctrl, m.alt) {
                (true, true, true) => P::NoteChord,
                (false, true, true) => P::NotePaint,
                (_, false, true) => P::NoteErase,
                (false, true, false) => P::NoteCopy,
                _ => P::NoteDraw,
            },
            Hit::Pan(b) => self.pan_pointer(b),
            Hit::FadeIn | Hit::FadeOut if m.alt => P::NoteErase,
            Hit::CellLoop | Hit::CellLoopEnd if m.alt => P::NoteErase,
            Hit::Vel(_) | Hit::VelLane => P::NoteVel,
            Hit::BendPeak(_) if m.alt => P::NoteErase,
            Hit::BendFoot(_) if m.alt => P::NoteErase,
            Hit::BendPeak(_) => P::NoteMoveV,
            Hit::DockHandle => {
                let l = self.lay;
                self.dock.pointer(l.w, l.h, self.scale, x, y)
            }
            Hit::CellEnd => P::TrimRight,
            h @ (Hit::CellLoop | Hit::CellLoopEnd | Hit::CellLoopBody) => loop_pointer(h),
            Hit::BendFoot(_) => P::NoteMoveH,
            h @ (Hit::Wave | Hit::EdgeL | Hit::EdgeR | Hit::FadeIn | Hit::FadeOut | Hit::Gain) => {
                self.audio_pointer(h)
            }
            _ => P::Arrow,
        }
    }

    fn audio_pointer(&self, h: Hit) -> cp_ui::Pointer {
        use cp_ui::Pointer as P;
        let cell = self.audio().is_some_and(|a| a.cell.is_some());
        match h {
            // Une case : la region se tire.
            Hit::Wave if cell => P::ItemMove,
            Hit::EdgeL => P::TrimLeft,
            Hit::EdgeR => P::TrimRight,
            Hit::FadeIn => P::FadeIn,
            Hit::FadeOut => P::FadeOut,
            Hit::Gain => P::ItemVol,
            Hit::Wave => P::IBeam,
            _ => P::Arrow,
        }
    }

    /// La ligne a la souris : sur la grille et la regle, calee sur la grille
    /// si le magnetisme est la (la ou un clic poserait le curseur).
    fn guide_at(&mut self, x: f32, y: f32) {
        let l = self.lay;
        let over = x >= l.sx && x < l.sx + l.sw && y >= l.top && y < l.hs_y;
        self.guide_q = if self.guide.on && over && !matches!(self.clip, Clip::None) {
            let q = self.qn_of(x);
            Some(self.snap_near(q, self.guide.snaps(self.mouse.2)))
        } else {
            None
        };
    }

    /// Une position calee sur la ligne de grille la plus proche (le curseur
    /// d'edition, la ligne a la souris : comme REAPER).
    pub fn snap_near(&self, q: f64, snap: bool) -> f64 {
        if snap && self.snap && self.grid > 0.0 {
            let o = self.origin();
            o + ((q - o) / self.grid).round() * self.grid
        } else {
            q
        }
    }

    /// Ou partent les mesures et la grille : le debut de l'item dans sa
    /// propre timeline, sinon le debut du projet.
    pub fn origin(&self) -> f64 {
        if self.isolate {
            self.span().map_or(0.0, |s| s.0)
        } else {
            0.0
        }
    }

    /// Ce que la vue peut montrer (noires) : l'item et une marge dans sa
    /// propre timeline ; sinon du debut du projet a la fin du contenu.
    pub fn hrange(&self) -> (f64, f64) {
        match self.span().filter(|_| self.isolate) {
            Some((a, b)) => {
                let m = ((b - a) * 0.03).max(0.05);
                (a - m, b + m)
            }
            None => (0.0, self.end_qn()),
        }
    }

    /// Dans la timeline de l'item : la vue ne sort pas de l'item (ni en
    /// defilant, ni en dezoomant au-dela de sa longueur).
    pub(crate) fn bound_view(&mut self) {
        if !self.isolate || self.span().is_none() {
            return;
        }
        let (lo, hi) = self.hrange();
        let sw = self.lay.sw.max(1.0);
        let s = self.scale.max(0.5);
        let min_zoom = (sw / s) / ((hi - lo).max(1e-3) as f32);
        if self.zoom < min_zoom - 1e-3 {
            self.zoom = min_zoom.min(1600.0);
            self.lay.ppq = self.zoom * s;
        }
        let v = self.view_qn();
        let max_s = (hi - v).max(lo);
        let ns = self.scroll.clamp(lo, max_s);
        if (ns - self.scroll).abs() > 1e-9 {
            self.scroll = ns;
        }
    }

    pub fn midi(&self) -> Option<&Midi> {
        match &self.clip {
            Clip::Midi(m) => Some(m),
            _ => None,
        }
    }

    pub fn midi_mut(&mut self) -> Option<&mut Midi> {
        match &mut self.clip {
            Clip::Midi(m) => Some(m),
            _ => None,
        }
    }

    pub fn audio(&self) -> Option<&Audio> {
        match &self.clip {
            Clip::Audio(a) => Some(a),
            _ => None,
        }
    }

    pub fn audio_mut(&mut self) -> Option<&mut Audio> {
        match &mut self.clip {
            Clip::Audio(a) => Some(a),
            _ => None,
        }
    }

    /// L'item ouvert (son GUID).
    pub fn item(&self) -> Option<&str> {
        match &self.clip {
            Clip::Midi(m) => Some(&m.item),
            Clip::Audio(a) => Some(&a.item),
            Clip::None => None,
        }
    }

    /// Ouvre un item MIDI. `fresh` : un autre item que celui d'avant (la vue
    /// se recadre ; sinon elle reste ou elle est).
    pub fn open_midi(&mut self, mut m: Midi, fresh: bool) {
        if let Some(n) = m.roll.notes.first() {
            self.last_chan = n.chan;
        }
        self.leave_clip(fresh);
        if !m.roll.has_clip() {
            m.roll.give_clip(self.carry.notes.clone());
        }
        if fresh && m.cell && !self.edit_cursor.is_some_and(|q| q >= m.qn0 && q < m.qn1) {
            // Une case a son propre temps : le curseur d'un autre clip n'y
            // veut rien dire.
            self.edit_cursor = Some(m.qn0);
        }
        self.clip = Clip::Midi(m);
        if fresh {
            self.fit();
        } else {
            // Le meme item relu (un geste ecrit, une annulation, une
            // modification ailleurs) : la camera ne bouge pas, sauf si plus
            // aucune note n'est a l'ecran.
            self.want_reveal = true;
        }
    }

    /// Le clip montre s'en va (`fresh` : pour un autre). Ce qu'on y a copie
    /// se collera dans le suivant.
    fn leave_clip(&mut self, fresh: bool) {
        self.drag = None;
        self.mark();
        self.pan.hov = None;
        self.pan.beat = None;
        if fresh {
            self.pan.wheel = None;
            self.pan.kept = None;
        }
        let Clip::Midi(m) = &mut self.clip else {
            return;
        };
        let notes = m.roll.take_clip();
        // (Un presse-papiers venu d'ailleurs, jamais remplace ici : il garde
        // ce qu'il portait deja.)
        if notes.first().is_none_or(|n| n.src == 0) {
            return;
        }
        let with = notes.iter().map(|n| (m.prob(n), m.expr.own(n))).collect();
        self.carry = Carry { notes, with };
    }

    /// Colle a `at` : les notes d'ici, ou celles d'un autre clip avec leur
    /// chance (dans une case) ou leur expression (dans un item).
    fn paste_at(&mut self, at: f64) -> usize {
        let Clip::Midi(m) = &mut self.clip else {
            return 0;
        };
        let ids = m.roll.paste_ids(at);
        for (i, id) in ids.iter().enumerate() {
            let Some(n) = m.roll.get(*id).copied().filter(|n| n.src == n.id) else {
                break;
            };
            let Some((prob, evs)) = self.carry.with.get(i) else {
                break;
            };
            if m.cell {
                if *prob < 100 {
                    m.probs.insert(n.id, *prob);
                }
            } else if !evs.is_empty() {
                // Les evenements sont comptes depuis le debut de la copie.
                m.expr.adopt(n.src, n.anchor - at, evs.clone());
            }
        }
        ids.len()
    }

    /// Ou l'on colle : le curseur d'edition d'une case ; dans un item, la
    /// tete de lecture (a l'arret, c'est le curseur de REAPER).
    fn cursor(&self) -> f64 {
        let c = if self.is_cell() {
            self.edit_cursor.or(self.playhead)
        } else {
            self.playhead.or(self.edit_cursor)
        };
        c.unwrap_or(0.0)
    }

    /// La prise MIDI qui court sur la case ouverte (rien : aucune).
    pub fn set_live(&mut self, live: Option<Vec<LiveNote>>) {
        if live == self.live {
            return;
        }
        let before = self.live.as_ref().map_or(0, Vec::len);
        let grew = live.as_ref().is_some_and(|l| l.len() > before);
        self.live = live;
        self.want_live |= grew;
        self.dirty = true;
    }

    /// Une case : sa longueur (noires), choisie dans la vue ou hors d'elle
    /// (le menu de la puce). Ses notes ne bougent pas ; celles au-dela de la
    /// fin se taisent.
    pub fn set_cell_len(&mut self, len: f64) -> Vec<Act> {
        self.dirty = true;
        let len = len.clamp(0.25, 32.0 * 16.0);
        match &mut self.clip {
            Clip::Midi(m) if m.cell => {
                m.set_len(len);
                vec![Act::CellCommit("Length")]
            }
            Clip::Audio(a) if a.cell.is_some() => {
                let src = a.cell.as_ref().map_or(a.qn1, |c| c.src_qn);
                a.qn1 = (a.qn0 + len).min(src.max(a.qn0 + MIN_LEN));
                vec![Act::AudioLive, Act::AudioCommit("Length")]
            }
            _ => Vec::new(),
        }
    }

    /// x2 : la suite recoit une copie des notes si elle est vide.
    /// /2 : la moitie, les notes restent ecrites.
    fn half_double(&mut self, double: bool) -> Vec<Act> {
        self.dirty = true;
        let len = self.clip_len();
        let new = if double { len * 2.0 } else { len * 0.5 };
        let Some(m) = self.midi_mut().filter(|m| m.cell) else {
            return self.set_cell_len(new);
        };
        let new = new.clamp(0.25, 32.0 * 16.0);
        if (new - len).abs() < 1e-9 {
            return Vec::new();
        }
        let q0 = m.qn0;
        let born = if double && new >= 2.0 * len - 1e-9 {
            m.roll.twice(q0, len)
        } else {
            Vec::new()
        };
        m.set_len(new);
        self.inherit(&born);
        vec![Act::CellCommit(if double {
            "Double length"
        } else {
            "Half length"
        })]
    }

    /// La lane du bas montre-t-elle la probabilite ?
    pub fn chance_lane(&self) -> bool {
        // (La rampe de MAKE se tire sur les forces.)
        self.lane_chance && self.midi().is_some_and(|m| m.cell) && !self.ramp_on()
    }

    /// La rampe de MAKE se montre dans la lane du bas.
    pub(crate) fn ramp_on(&self) -> bool {
        self.pan.make.tool == cp_roll::make::Tool::Ramp && self.make_on()
    }

    /// Le pas d'une longueur tiree sur la regle : les mesures ; Maj : la
    /// grille.
    fn rule_step(&self, fine: bool) -> f64 {
        if !fine {
            self.bar_qn().max(1e-6)
        } else if self.grid > 0.0 {
            self.grid
        } else {
            4.0 / self.sig.1.max(1) as f64
        }
    }

    /// La boucle d'une case pendant qu'on la tire : `what` (son debut, sa
    /// fin, elle entiere) va vers `q` (noires depuis le debut du clip).
    fn loop_drag(&mut self, what: Hit, q: f64, from: (f64, f64), fine: bool) {
        let step = self.rule_step(fine);
        let Some(m) = self.midi_mut() else { return };
        let len = m.qn1 - m.qn0;
        let (a, b) = from;
        let v = (q / step).round() * step;
        let (a, b) = match what {
            Hit::CellLoop => {
                // Au moins un pas de boucle.
                let max = ((b - step) / step + 1e-6).floor() * step;
                (v.clamp(0.0, max.max(0.0)), b)
            }
            Hit::CellLoopEnd => (a, v.max(a + step.min(len - a)).min(len)),
            _ => {
                let a = v.clamp(0.0, (len - (b - a)).max(0.0));
                (a, a + from.1 - from.0)
            }
        };
        m.set_loop(a, b);
    }

    /// La probabilite sous la souris, posee sur les notes choisies (les
    /// ecarts du groupe gardes).
    fn chance_drag(&mut self, y: f32, shift: bool) {
        let Some(Drag::Chance { base, p0, id, fine }) = self.drag.clone() else {
            return;
        };
        let cur = self
            .midi()
            .and_then(|m| Some(m.prob(m.roll.get(id)?)))
            .unwrap_or(p0);
        let fine = shift.then(|| fine.unwrap_or((y, cur as f64)));
        let v = self.lane_value(y, 100.0, fine).round().clamp(0.0, 100.0) as i32;
        if let Some(Drag::Chance { fine: f, .. }) = &mut self.drag {
            *f = fine;
        }
        let d = v - p0 as i32;
        let Some(md) = self.midi_mut() else { return };
        let sel: Vec<u64> = md
            .roll
            .notes
            .iter()
            .filter(|n| n.sel)
            .map(|n| n.id)
            .collect();
        for id in sel {
            let b = base.get(&id).copied().unwrap_or(100) as i32;
            md.probs.insert(id, (b + d).clamp(0, 100) as u8);
        }
    }

    /// La valeur de la lane du bas sous la souris (`top` en haut) ; fin :
    /// relative, dix fois moins vite, sans saut.
    fn lane_value(&self, y: f32, top: f64, fine: Option<(f32, f64)>) -> f64 {
        let l = self.lay;
        let per = top / (l.vel_h - 10.0 * self.scale).max(1.0) as f64;
        match fine {
            Some((y0, v0)) => v0 + (y0 - y) as f64 * per * 0.1,
            None => (l.vel_y + l.vel_h - 4.0 * self.scale - y) as f64 * per,
        }
    }

    /// Double-clic ou Alt + clic dans la lane du bas : la valeur de depart
    /// de cette note, et de celles choisies avec elle.
    fn lane_reset(&mut self, id: u64) -> Vec<Act> {
        let chance = self.chance_lane();
        let Some(md) = self.midi_mut() else {
            return Vec::new();
        };
        if !md.roll.get(id).is_some_and(|n| n.sel) {
            md.roll.select_only(id);
        }
        if chance {
            let sel: Vec<u64> = md
                .roll
                .notes
                .iter()
                .filter(|n| n.sel)
                .map(|n| n.id)
                .collect();
            md.probs.extend(sel.into_iter().map(|id| (id, 100)));
            return vec![Act::Commit("CP Editor: chance")];
        }
        for n in md.roll.notes.iter_mut().filter(|n| n.sel) {
            n.vel = VEL_DEFAULT;
        }
        self.last_vel = VEL_DEFAULT;
        vec![Act::Commit("CP Editor: velocity")]
    }

    /// La longueur d'une case MIDI tiree a `q` (sa fin) : calee sur les
    /// mesures, ou sur la grille avec Maj (au moins un pas).
    fn cell_len_at(&self, q0: f64, q: f64, fine: bool) -> f64 {
        let g = self.rule_step(fine);
        (((q - q0) / g).round() * g)
            .max(g.max(0.25))
            .min(32.0 * 16.0)
    }

    pub fn open_audio(&mut self, a: Audio, fresh: bool) {
        self.leave_clip(fresh);
        self.clip = Clip::Audio(a);
        if fresh {
            self.fit();
        }
    }

    pub fn close(&mut self) {
        self.leave_clip(true);
        self.clip = Clip::None;
    }

    /// Un geste est-il en cours (le module ne recharge pas l'item pendant) :
    /// un reglage tourne a la molette compte jusqu'a ce qu'il s'ecrive.
    pub fn busy(&self) -> bool {
        self.drag.is_some() || self.pan.wheel.is_some()
    }

    /// Le battement a quelque chose a faire ([`Ed::tick`]).
    pub fn dragging(&self) -> bool {
        self.drag.is_some() || self.pan_waits()
    }

    /// Les rangs et la camera ne bougent pas : un geste sur les notes. (Un
    /// geste du panneau, lui, change ce qu'on voit.)
    pub(crate) fn frozen(&self) -> bool {
        self.drag.is_some() && !matches!(self.drag, Some(Drag::Pan(_)))
    }

    pub fn hovered(&self) -> Hit {
        self.hover
    }

    /// Les noires d'une mesure.
    pub fn bar_qn(&self) -> f64 {
        self.sig.0.max(1) as f64 * 4.0 / self.sig.1.max(1) as f64
    }

    /// L'item dans le projet (noires).
    pub fn span(&self) -> Option<(f64, f64)> {
        match &self.clip {
            Clip::Midi(m) => Some((m.qn0, m.qn1)),
            Clip::Audio(a) => Some(match &a.cell {
                Some(c) => (0.0, c.src_qn.max(a.qn1)),
                None => (a.qn0, a.qn1),
            }),
            Clip::None => None,
        }
    }

    /// Le cadrage : tout l'item dans la largeur ; en hauteur, les notes au
    /// milieu (fait au prochain dessin, quand la hauteur de la vue est
    /// connue). Seulement a l'ouverture d'un item et sur demande.
    pub fn fit(&mut self) {
        self.frame_time(self.span());
    }

    /// Le meme cadrage, sur la boucle seule ([`Ed::loop_of`]).
    pub fn fit_loop(&mut self) {
        self.frame_time(self.loop_of(None));
    }

    /// Ce qui boucle, en noires de la vue : l'accolade d'une case, la region
    /// d'une case audio, la part de l'item que la boucle de REAPER repasse.
    /// Sans boucle : le clip. `at` : la tete ; avant l'accolade, la premiere
    /// passe part du debut du clip ; hors de la boucle de REAPER, l'item se
    /// joue jusqu'au bout.
    pub fn loop_of(&self, at: Option<f64>) -> Option<(f64, f64)> {
        match &self.clip {
            Clip::None => None,
            Clip::Midi(m) if m.cell => {
                let (a, b) = m.loop_span();
                let (a, b) = (m.qn0 + a, m.qn0 + b);
                Some(if at.is_some_and(|p| p < a) {
                    (m.qn0, b)
                } else {
                    (a, b)
                })
            }
            Clip::Audio(a) if a.cell.is_some() => Some((a.qn0, a.qn1)),
            _ => {
                let (a, b) = self.span()?;
                let Some((c, d)) = self.repeat else {
                    return Some((a, b));
                };
                let (c, d) = (c.max(a), d.min(b));
                let out = d < c + 1e-6 || at.is_some_and(|p| p < c || p > d);
                Some(if out { (a, b) } else { (c, d) })
            }
        }
    }

    fn frame_time(&mut self, span: Option<(f64, f64)>) {
        self.want_fit = true;
        if let Some((a, b)) = span {
            let w = if self.lay.sw > 10.0 {
                self.lay.sw
            } else {
                1000.0 * self.scale
            };
            let len = (b - a).max(1.0);
            self.zoom = ((w / self.scale.max(0.5)) / (len as f32 * 1.06)).clamp(6.0, 800.0);
            if self.lay.sw <= 10.0 {
                // La fenetre n'a pas encore de taille : ce qu'il faudra
                // montrer, a sa premiere image.
                self.hold.qn = len * 1.06;
            }
            self.lay.ppq = self.zoom * self.scale;
            self.scroll = (a - len * 0.03).max(0.0);
        }
        self.dirty = true;
    }

    // -----------------------------------------------------------------------
    // La geometrie
    // -----------------------------------------------------------------------

    pub fn x_of(&self, qn: f64) -> f32 {
        self.lay.sx + ((qn - self.scroll) as f32) * self.lay.ppq
    }

    pub fn qn_of(&self, x: f32) -> f64 {
        self.scroll + ((x - self.lay.sx) / self.lay.ppq.max(1e-3)) as f64
    }

    pub fn view_qn(&self) -> f64 {
        (self.lay.sw / self.lay.ppq.max(1e-3)) as f64
    }

    /// Les rangs : du plus aigu au plus grave. Tout le clavier, ou (mode
    /// Notes) les hauteurs jouees. Ne depend des notes qu'en mode Notes, et
    /// la vue ne les recalcule pas pendant un geste.
    pub(crate) fn compute_rows(&self) -> Vec<i32> {
        let Some(m) = self.midi() else {
            return Vec::new();
        };
        if self.rows_mode == Rows::Notes {
            // Les rangs joues, et ceux qui portent un son (nommes).
            let mut used: Vec<i32> = m
                .roll
                .notes
                .iter()
                .map(|n| self.played(n).pitch)
                .chain(self.previewed().map(|n| n.pitch))
                .chain(self.live.iter().flatten().map(|n| n.pitch))
                .chain(self.row_names.iter().map(|r| r.0))
                .filter(|p| (0..=127).contains(p))
                .collect();
            if !used.is_empty() {
                used.sort_unstable();
                used.dedup();
                used.reverse();
                return used;
            }
        }
        (0..=127).rev().collect()
    }

    /// Le nom d'un rang (le son d'un kit), s'il en a un.
    pub fn row_name(&self, p: i32) -> Option<&str> {
        self.row_names
            .iter()
            .find(|r| r.0 == p)
            .map(|r| r.1.as_str())
    }

    /// Les hauteurs extremes des notes (ou de la selection), ou rien.
    fn note_span(&self, sel_only: bool) -> Option<(i32, i32)> {
        let m = self.midi()?;
        let it = m.roll.notes.iter().filter(|n| !sel_only || n.sel);
        let (lo, hi) = it
            .map(|n| self.played(n).pitch)
            .fold((i32::MAX, i32::MIN), |(a, b), p| (a.min(p), b.max(p)));
        (lo <= hi).then_some((lo, hi))
    }

    /// Les notes de l'apercu du panneau.
    fn previewed(&self) -> impl Iterator<Item = &Note> {
        self.heard.prev.iter().flat_map(|p| &p.out)
    }

    /// Le cadrage vertical, la hauteur de la vue etant connue : les rangs de
    /// `lo` a `hi` (et deux de marge) remplissent la vue, dans les bornes de
    /// hauteur ; l'ensemble est centre.
    pub(crate) fn frame_rows(&mut self, lo: i32, hi: i32) {
        let s = self.scale.max(0.5);
        let gh = self.lay.gh;
        if gh <= 10.0 || self.rows.is_empty() {
            return;
        }
        let (a, b) = (
            self.row_of(hi + 2).or(self.row_of(hi)),
            self.row_of(lo - 2).or(self.row_of(lo)),
        );
        let (a, b) = match (a, b) {
            (Some(a), Some(b)) => (a.min(b), a.max(b)),
            _ => (0, self.rows.len() - 1),
        };
        let n = (b - a + 1).max(12) as f32;
        let rh = (gh / n).clamp(ROW_MIN * s, 22.0 * s);
        self.row_h = rh / s;
        self.lay.rh = rh;
        self.lay.content_h = self.rows.len() as f32 * rh;
        let mid = (a + b + 1) as f32 * 0.5 * rh;
        self.vscroll = (mid - gh * 0.5).clamp(0.0, self.max_vscroll());
        self.dirty = true;
    }

    /// Apres le calcul de la vue : le cadrage demande, ou les notes ramenees
    /// a l'ecran si aucune n'y est (sans changer la hauteur des rangs).
    pub(crate) fn apply_camera(&mut self) {
        if self.lay.gh <= 10.0 || self.midi().is_none() {
            return;
        }
        if std::mem::take(&mut self.want_fit) {
            self.want_reveal = false;
            let (lo, hi) = self.note_span(false).unwrap_or((54, 66));
            self.frame_rows(lo, hi);
            return;
        }
        if std::mem::take(&mut self.want_live) {
            let last = self.live.as_ref().and_then(|l| l.last()).map(|n| n.pitch);
            if let Some(i) = last.and_then(|p| self.row_of(p)) {
                let y = self.row_y(i);
                let (gy, gh, rh) = (self.lay.gy, self.lay.gh, self.lay.rh.max(1.0));
                if y < gy || y + rh > gy + gh {
                    self.vscroll = (i as f32 * rh - gh * 0.5).clamp(0.0, self.max_vscroll());
                    self.dirty = true;
                }
            }
        }
        if let Some((lo, hi)) = self.want_span.take() {
            // Ce qu'on entend a change de hauteur : on defile juste ce qu'il
            // faut, si tout peut tenir.
            if let (Some(a), Some(b)) = (self.row_of(hi), self.row_of(lo)) {
                let rh = self.lay.rh.max(1.0);
                let (ya, yb) = (a.min(b) as f32 * rh, (a.max(b) + 1) as f32 * rh);
                if yb - ya <= self.lay.gh {
                    let v = self.vscroll.min(ya).max(yb - self.lay.gh);
                    self.vscroll = v.clamp(0.0, self.max_vscroll());
                }
            }
            self.want_reveal = true;
        }
        if std::mem::take(&mut self.want_reveal) {
            let Some(m) = self.midi() else { return };
            let any = m.roll.notes.iter().any(|n| {
                self.row_of(self.played(n).pitch).is_some_and(|i| {
                    let y = self.row_y(i);
                    y + self.lay.rh > self.lay.gy && y < self.lay.gy + self.lay.gh
                })
            });
            if !any && !m.roll.notes.is_empty() {
                self.reveal(None);
            }
        }
    }

    /// Fait defiler (sans zoomer) pour montrer les notes (ou la selection).
    fn reveal(&mut self, sel: Option<bool>) {
        let Some((lo, hi)) = self.note_span(sel.unwrap_or(false)) else {
            return;
        };
        let (Some(a), Some(b)) = (self.row_of(hi), self.row_of(lo)) else {
            return;
        };
        let rh = self.lay.rh.max(1.0);
        let (ya, yb) = (a.min(b) as f32 * rh, (a.max(b) + 1) as f32 * rh);
        let gh = self.lay.gh;
        let v = self.vscroll;
        let nv = if yb - ya > gh {
            (ya + yb) * 0.5 - gh * 0.5
        } else if ya < v {
            ya - rh
        } else if yb > v + gh {
            yb - gh + rh
        } else {
            v
        };
        self.vscroll = nv.clamp(0.0, self.max_vscroll());
        self.dirty = true;
    }

    /// Le haut d'un rang, au pixel pres (des bords entiers : des traits nets
    /// d'un pixel, et le remplissage rapide).
    pub(crate) fn row_y(&self, idx: usize) -> f32 {
        (self.lay.gy + idx as f32 * self.lay.rh - self.vscroll).round()
    }

    /// La hauteur a l'ecran du rang `idx` (jusqu'au haut du suivant).
    pub(crate) fn row_h(&self, idx: usize) -> f32 {
        self.row_y(idx + 1) - self.row_y(idx)
    }

    pub(crate) fn row_of(&self, pitch: i32) -> Option<usize> {
        self.rows.iter().position(|&p| p == pitch)
    }

    /// Le rang sous `y` (borne aux rangs montres).
    pub(crate) fn idx_at(&self, y: f32) -> usize {
        let k = ((y - self.lay.gy + self.vscroll) / self.lay.rh.max(1.0)).floor();
        (k.max(0.0) as usize).min(self.rows.len().saturating_sub(1))
    }

    pub(crate) fn pitch_at(&self, y: f32) -> i32 {
        self.rows.get(self.idx_at(y)).copied().unwrap_or(60)
    }

    /// Le rectangle d'une note : x, y, largeur, hauteur.
    pub(crate) fn note_rect(&self, n: &Note) -> Option<(f32, f32, f32, f32)> {
        let idx = self.row_of(n.pitch)?;
        let x0 = self.x_of(n.qn0).round();
        let x1 = self.x_of(n.end()).round().max(x0 + 2.0);
        Some((x0, self.row_y(idx), x1 - x0, self.row_h(idx)))
    }

    fn max_vscroll(&self) -> f32 {
        (self.lay.content_h - self.lay.gh).max(0.0)
    }

    /// La fin du contenu (noires), pour la barre horizontale.
    pub fn end_qn(&self) -> f64 {
        let v = self.view_qn();
        let e = self
            .span()
            .map_or(0.0, |s| s.1)
            .max(self.playhead.unwrap_or(0.0));
        (e + v * 0.5).max(v).max(self.scroll + v)
    }

    pub fn hthumb(&self) -> (f32, f32) {
        let l = self.lay;
        let (lo, hi) = self.hrange();
        let len = (hi - lo).max(1e-6);
        let tw = ((self.view_qn() / len) as f32 * l.sw).clamp((24.0 * self.scale).min(l.sw), l.sw);
        let room = (l.sw - tw).max(0.0);
        let maxs = (len - self.view_qn()).max(1e-6);
        let t = ((self.scroll - lo) / maxs).clamp(0.0, 1.0) as f32;
        (l.sx + room * t, tw)
    }

    fn zoom_at(&mut self, z: f32, q: f64, x: f32) {
        self.zoom = z.clamp(ZOOM_MIN, ZOOM_MAX);
        self.lay.ppq = self.zoom * self.scale;
        self.scroll = (q - ((x - self.lay.sx) / self.lay.ppq) as f64).max(0.0);
        self.dirty = true;
    }

    fn unfollow(&mut self) {
        if self.playing {
            self.follow = false;
        }
        self.dirty = true;
    }

    /// Cale `q` sur la grille (au plus pres).
    fn snap_q(&self, q: f64, snap: bool) -> f64 {
        self.snap_near(q, snap)
    }

    /// La case sous `q` (une note posee tombe dans la case du pointeur).
    fn snap_floor(&self, q: f64, snap: bool) -> f64 {
        if snap && self.snap && self.grid > 0.0 {
            let o = self.origin();
            o + ((q - o) / self.grid + 1e-4).floor() * self.grid
        } else {
            q
        }
    }

    /// Le battement : la tete de lecture suit, la page tourne.
    pub fn set_playhead(&mut self, qn: Option<f64>, playing: bool) {
        if qn != self.playhead || playing != self.playing {
            // Un trait par-dessus la scene : il ne la salit que si la fin du
            // contenu (la barre horizontale) bouge.
            let end = self.end_qn();
            if playing != self.playing {
                self.damage.extend(self.rect_of(Hit::Play).map(irect));
            }
            self.playhead = qn;
            self.playing = playing;
            if (self.end_qn() - end).abs() > 1e-9 {
                self.dirty = true;
            }
        }
        if let (true, true, Some(p)) = (self.follow, playing, qn) {
            self.follow_to(p);
        }
    }

    /// La page tourne sous la tete `p`, jamais au-dela de ce qui boucle : la
    /// fin de la boucle a l'ecran, la vue attend que la tete revienne (elle
    /// montrait du vide, puis repartait au debut). Une boucle qui tient dans
    /// la vue s'y pose entiere et n'en bouge plus ; une tete sortie du clip
    /// ne l'emmene pas.
    fn follow_to(&mut self, p: f64) {
        let v = self.view_qn();
        let Some((a, b)) = self.loop_of(Some(p)) else {
            return;
        };
        // Une prise qui court allonge ce qu'on voit.
        let b = if self.live.is_some() {
            f64::INFINITY
        } else {
            b
        };
        if v <= 0.0 || self.frozen() || p < a - 1e-6 || p > b + 1e-6 {
            return;
        }
        if a >= self.scroll && b <= self.scroll + v {
            return;
        }
        // Un peu d'air de chaque cote.
        let m = v * 0.03;
        let (first, last) = ((a - m).max(0.0), b + m - v);
        let to = if last <= first {
            self.scroll.clamp(last, first)
        } else if p < self.scroll || p > self.scroll + v * 0.85 {
            // La page d'apres, qui s'arrete a la fin.
            (p - v * 0.1).clamp(first, last)
        } else {
            return;
        };
        // La derniere page est deja la (ou plus loin : on y voit la tete).
        let seen = p >= self.scroll && p <= self.scroll + v;
        if seen && last > first && to <= self.scroll {
            return;
        }
        if (to - self.scroll).abs() > 1e-9 {
            self.scroll = to.max(0.0);
            self.dirty = true;
        }
    }

    // -----------------------------------------------------------------------
    // Les cibles
    // -----------------------------------------------------------------------

    /// Les onglets de la vue ancree, au pied de la vue : la rangee.
    pub fn tab_rect(&self) -> (f32, f32, f32, f32) {
        let l = self.lay;
        self.dock.bounds(l.w, l.h, self.scale)
    }

    pub fn rect_of(&self, h: Hit) -> Option<(f32, f32, f32, f32)> {
        if let Some(b) = self.boxes.iter().rev().find(|b| b.4 == h) {
            return Some((b.0, b.1, b.2, b.3));
        }
        if let Hit::Note { id, .. } = h {
            let n = self.midi()?.roll.get(id)?;
            return self.note_rect(&self.played(n));
        }
        None
    }

    /// La note sous la souris (la plus haute dans l'ordre du dessin).
    fn note_at(&self, x: f32, y: f32) -> Option<(u64, Part)> {
        let m = self.midi()?;
        for n in m.roll.notes.iter().rev() {
            let Some((nx, ny, nw, nh)) = self.note_rect(&self.played(n)) else {
                continue;
            };
            if x >= nx && x < nx + nw && y >= ny && y < ny + nh {
                let hw = (nw * 0.3).clamp(1.5 * self.scale, 6.0 * self.scale);
                let part = if nw < 5.0 * self.scale {
                    Part::Body
                } else if x < nx + hw {
                    Part::Left
                } else if x >= nx + nw - hw {
                    Part::Right
                } else {
                    Part::Body
                };
                return Some((n.id, part));
            }
        }
        None
    }

    /// La barre de velocite la plus proche (les choisies d'abord).
    fn vel_at(&self, x: f32) -> Option<u64> {
        let m = self.midi()?;
        let tol = 6.0 * self.scale;
        m.roll
            .notes
            .iter()
            .map(|n| (n, (self.x_of(self.played(n).qn0) - x).abs()))
            .filter(|(_, d)| *d <= tol)
            .min_by(|a, b| (!a.0.sel).cmp(&!b.0.sel).then(a.1.total_cmp(&b.1)))
            .map(|(n, _)| n.id)
    }

    pub fn hit(&self, x: f32, y: f32) -> Hit {
        if let Some(b) = self
            .boxes
            .iter()
            .rev()
            .find(|b| x >= b.0 && x < b.0 + b.2 && y >= b.1 && y < b.1 + b.3)
        {
            return b.4;
        }
        if let Some(h) = self.bend_hit(x, y) {
            return h;
        }
        let l = self.lay;
        if y < l.top {
            return Hit::None;
        }
        if y >= l.hs_y && y < l.hs_y + l.hs_h && x >= l.sx && x < l.sx + l.sw {
            return Hit::HScroll;
        }
        if y < l.top + l.ruler_h {
            if x < l.sx {
                return Hit::None;
            }
            if let Some(m) = self.midi().filter(|m| m.cell) {
                // En haut : la fin du clip. En bas : les deux bords de la
                // boucle, et sa bande, qui la glisse entiere.
                let (near, far) = (4.0 * self.scale, 9.0 * self.scale);
                let xb = self.x_of(m.qn1);
                if y < l.top + l.ruler_h * 0.5 {
                    if x >= xb - far && x <= xb + near {
                        return Hit::CellEnd;
                    }
                    return Hit::Ruler;
                }
                let span = m.loop_span();
                let (la, lb) = (self.x_of(m.qn0 + span.0), self.x_of(m.qn0 + span.1));
                if x >= lb - far && x <= lb + near {
                    return Hit::CellLoopEnd;
                }
                if x >= la - near && x <= la + far {
                    return Hit::CellLoop;
                }
                let whole = span == (0.0, m.qn1 - m.qn0);
                let foot = l.top + l.ruler_h - 8.0 * self.scale;
                if !whole && y >= foot && x > la && x < lb {
                    return Hit::CellLoopBody;
                }
            }
            return Hit::Ruler;
        }
        match &self.clip {
            Clip::Midi(_) => {
                let gb = l.gy + l.gh;
                if y >= l.gy && y < gb {
                    if x >= l.sx + l.sw {
                        return if self.max_vscroll() > 0.0 {
                            Hit::VScroll
                        } else {
                            Hit::None
                        };
                    }
                    if x < l.sx {
                        return Hit::Key(self.pitch_at(y));
                    }
                    return match self.note_at(x, y) {
                        Some((id, part)) => Hit::Note { id, part },
                        None => Hit::Grid,
                    };
                }
                if l.vel_h > 0.0
                    && y >= l.vel_y
                    && y < l.vel_y + l.vel_h
                    && x < l.sx
                    && self.midi().is_some_and(|m| m.cell)
                {
                    return Hit::LaneMode;
                }
                if l.vel_h > 0.0 && y >= l.vel_y && y < l.vel_y + l.vel_h && x >= l.sx {
                    return match self.vel_at(x) {
                        Some(id) => Hit::Vel(id),
                        None => Hit::VelLane,
                    };
                }
                Hit::None
            }
            Clip::Audio(a) => {
                if y < l.gy || y >= l.gy + l.gh || x < l.sx {
                    return Hit::None;
                }
                let (xa, xb) = (self.x_of(a.qn0), self.x_of(a.qn1));
                let hs = 7.0 * self.scale;
                let (fi, fo) = self.fade_xs(a);
                let fy = self.fade_y();
                if y >= fy - 3.0 * self.scale && y < fy + 12.0 * self.scale {
                    // (Les carres sont vers l'interieur de la region.)
                    let far = 11.0 * self.scale;
                    let k = if self.mirrored() { -1.0 } else { 1.0 };
                    let near = |d: f32| d >= -hs * 0.5 && d <= far;
                    if near((x - fi) * k) {
                        return Hit::FadeIn;
                    }
                    if near((fo - x) * k) {
                        return Hit::FadeOut;
                    }
                }
                if (x - xa).abs() <= hs * 0.8 {
                    return Hit::EdgeL;
                }
                if (x - xb).abs() <= hs * 0.8 {
                    return Hit::EdgeR;
                }
                if x > xa && x < xb {
                    let gy = self.gain_y(a.gain_db);
                    if (y - gy).abs() <= 5.0 * self.scale {
                        return Hit::Gain;
                    }
                    return Hit::Wave;
                }
                Hit::None
            }
            Clip::None => Hit::None,
        }
    }

    // -----------------------------------------------------------------------
    // Le clip audio : le gain sur la hauteur
    // -----------------------------------------------------------------------

    /// La place d'un gain sur la hauteur de l'onde (0 dB aux trois quarts).
    pub(crate) fn gain_y(&self, db: f32) -> f32 {
        let l = self.lay;
        let pos = if db <= -60.0 {
            0.0
        } else {
            ((db + 60.0) / 72.0).clamp(0.0, 1.0).powf(1.0 / 0.75)
        };
        l.gy + l.gh * (1.0 - pos)
    }

    /// Le haut des poignees des fondus : en haut de l'onde ; en bas quand
    /// l'enveloppe y pose les siennes.
    pub(crate) fn fade_y(&self) -> f32 {
        let (l, s) = (self.lay, self.scale);
        if self.env_shown() {
            l.gy + l.gh - 13.0 * s
        } else {
            l.gy + 4.0 * s
        }
    }

    /// Ou finit le fondu d'entree, ou commence celui de sortie (px). Une case
    /// a l'envers se lit de droite a gauche.
    pub(crate) fn fade_xs(&self, a: &Audio) -> (f32, f32) {
        if self.mirrored() {
            (self.x_of(a.qn1 - a.fade_in), self.x_of(a.qn0 + a.fade_out))
        } else {
            (self.x_of(a.qn0 + a.fade_in), self.x_of(a.qn1 - a.fade_out))
        }
    }

    /// L'enveloppe se montre sur l'onde.
    pub(crate) fn env_shown(&self) -> bool {
        self.pan.env
            && self
                .audio()
                .is_some_and(|a| a.cell.is_some() && a.env.is_some())
    }

    fn gain_of_y(&self, y: f32) -> f32 {
        let l = self.lay;
        let t = (1.0 - (y - l.gy) / l.gh.max(1.0)).clamp(0.0, 1.0);
        if t <= 0.005 {
            -150.0
        } else {
            ((-60.0 + 72.0 * t.powf(0.75)) * 10.0).round() / 10.0
        }
    }

    /// Les crêtes que la vue voudrait : (debut, fin, colonnes), ou rien si
    /// celles qu'elle a suffisent.
    pub fn peaks_wanted(&self) -> Option<(f64, f64, usize)> {
        let a = self.audio()?;
        // Une case : tout le fichier (la region est dedans).
        let (s0, s1) = match &a.cell {
            Some(c) => (0.0, c.src_qn),
            None => (a.qn0, a.qn1),
        };
        let q0 = s0.max(self.scroll);
        let q1 = s1.min(self.scroll + self.view_qn());
        if q1 <= q0 {
            return None;
        }
        let cols = ((q1 - q0) as f32 * self.lay.ppq).ceil().max(1.0) as usize;
        let same = (a.pk.0 - q0).abs() < 1e-6 && (a.pk.1 - q1).abs() < 1e-6 && a.pk.2 == cols;
        (!same).then_some((q0, q1, cols))
    }

    pub fn set_peaks(&mut self, q0: f64, q1: f64, peaks: Vec<(f32, f32)>) {
        if let Some(a) = self.audio_mut() {
            a.pk = (q0, q1, peaks.len());
            a.peaks = peaks;
        }
        self.dirty = true;
    }

    // -----------------------------------------------------------------------
    // Les evenements
    // -----------------------------------------------------------------------

    pub fn event(&mut self, ev: &Ev) -> Vec<Act> {
        // Un reglage tourne a la molette s'ecrit avant tout autre geste, ou
        // quand la souris s'en va.
        let mut out = match ev {
            Ev::Down { .. } | Ev::Key { .. } | Ev::Leave => self.pan_flush(),
            _ => Vec::new(),
        };
        out.extend(self.event_on(ev));
        out
    }

    fn event_on(&mut self, ev: &Ev) -> Vec<Act> {
        match *ev {
            Ev::Move { x, y, mods } => self.on_move(x, y, mods),
            Ev::Leave => {
                self.set_hover(Hit::None);
                if self.dock.leave() {
                    self.mark();
                }
                self.guide_q = None;
                Vec::new()
            }
            Ev::Down {
                x,
                y,
                b: Button::Middle,
                ..
            } => {
                let l = self.lay;
                // Sur un onglet : sa fermeture, au lacher (la main ne part
                // pas d'un onglet).
                if self.hit(x, y) == Hit::DockHandle {
                    self.dock.down(Button::Middle, l.w, l.h, self.scale, x, y);
                    self.mark();
                    return Vec::new();
                }
                if x >= l.sx && y >= l.top && y < l.hs_y {
                    self.drag = Some(Drag::Hand {
                        y0: y,
                        v0: self.vscroll,
                        z0: self.zoom,
                        q: self.qn_of(x),
                        ruler: y < l.top + l.ruler_h,
                        zooming: false,
                    });
                }
                Vec::new()
            }
            Ev::Down { x, y, b, dbl, mods } => self.on_down(x, y, b, dbl, mods),
            Ev::Up { x, y, b, mods } => self.on_up(x, y, b, mods),
            Ev::Wheel {
                x, y, dx, dy, mods, ..
            } => self.on_wheel(x, y, dx, dy, mods),
            Ev::Key { vk: k, mods, .. } => self.key(k, mods),
            Ev::Char(_) => Vec::new(),
        }
    }

    fn on_wheel(&mut self, x: f32, y: f32, dx: f32, dy: f32, mods: Mods) -> Vec<Act> {
        if self.palette.is_some() {
            match self.hit(x, y) {
                Hit::PalOp(id) if (90..=95).contains(&id) => {
                    let up = if dy != 0.0 { dy > 0.0 } else { dx > 0.0 };
                    self.pal_wheel(id, up, mods.shift);
                    return Vec::new();
                }
                Hit::PalOp(_) | Hit::PalCat(_) | Hit::Palette => return Vec::new(),
                _ => {}
            }
        }
        match self.hit(x, y) {
            Hit::Help => return Vec::new(),
            Hit::Pan(b @ (Pb::Wave(_) | Pb::Ramp(_))) => {
                let _ = b;
            }
            Hit::Pan(b) => return self.pan_wheel(b, x, y, dy, mods),
            Hit::LenChip if dy != 0.0 => {
                let bq = self.bar_qn().max(1e-6);
                let bars = (self.clip_len() / bq).round() + if dy > 0.0 { 1.0 } else { -1.0 };
                return self.set_cell_len(bars.max(1.0) * bq);
            }
            // Le reste du panneau.
            _ if x < self.pan.right => return self.pan_wheel(Pb::Back, x, y, dy, mods),
            _ => {}
        }
        let l = self.lay;
        let _ = y;
        let x = x.clamp(l.sx, l.sx + l.sw);
        if dx != 0.0 {
            if mods.alt || mods.ctrl {
                let k = if mods.ctrl { -dx } else { dx };
                let q = self.qn_of(x);
                self.zoom_at(self.zoom * 1.25f32.powf(k), q, x);
            } else {
                self.scroll = (self.scroll + dx as f64 * self.view_qn() * 0.15).max(0.0);
            }
        } else if mods.shift {
            let q = self.qn_of(x);
            self.zoom_at(self.zoom * 1.25f32.powf(dy), q, x);
        } else if mods.alt {
            // Comme REAPER chez Cedric (Alt+molette = « View: Scroll
            // horizontally », 988) : vers le haut, la vue avance.
            self.scroll = (self.scroll + dy as f64 * self.view_qn() * 0.15).max(0.0);
        } else if mods.ctrl {
            // La hauteur des rangs, autour du rang pointe.
            if self.midi().is_some() {
                let before = (y - l.gy + self.vscroll) / l.rh.max(1.0);
                let rh =
                    (l.rh * 1.15f32.powf(dy)).clamp(ROW_MIN * self.scale, ROW_MAX * self.scale);
                self.row_h = rh / self.scale;
                self.lay.rh = rh;
                self.lay.content_h = self.rows.len() as f32 * rh;
                self.vscroll = (before * rh - (y - l.gy)).clamp(0.0, self.max_vscroll());
                self.dirty = true;
            }
            return Vec::new();
        } else {
            self.vscroll = (self.vscroll - dy * 3.0 * l.rh.max(6.0)).clamp(0.0, self.max_vscroll());
            self.dirty = true;
            return Vec::new();
        }
        self.unfollow();
        Vec::new()
    }

    fn on_down(&mut self, x: f32, y: f32, b: Button, dbl: bool, m: Mods) -> Vec<Act> {
        let h = self.hit(x, y);
        if h == Hit::Help {
            self.pan.help = false;
            self.mark();
            return Vec::new();
        }
        if let (Hit::Pan(p), None) = (h, &self.palette) {
            return match b {
                Button::Left => self.pan_down(p, x, y, dbl, m),
                // Une liste s'ouvre aussi du bouton droit ; ailleurs, la
                // place de la fenetre.
                Button::Right if matches!(p, Pb::Chord | Pb::Sig | Pb::Color) => {
                    self.pan_down(p, x, y, false, m)
                }
                Button::Right if matches!(p, Pb::Rail(_) | Pb::Back) => {
                    vec![Act::ViewMenu { x, y }]
                }
                _ => Vec::new(),
            };
        }
        self.dirty = true;
        // La palette ouverte : ses clics ; ailleurs, elle se ferme (un clic
        // droit ailleurs la rouvre la).
        if self.palette.is_some() {
            match h {
                Hit::PalCat(_) | Hit::PalOp(_) => {
                    return if b == Button::Left {
                        self.pal_click(h, m.shift)
                    } else {
                        Vec::new()
                    };
                }
                Hit::Palette => return Vec::new(),
                _ => {
                    self.close_palette();
                    if b != Button::Right {
                        return Vec::new();
                    }
                }
            }
        }
        if b == Button::Left {
            if let Hit::BendPeak(id) | Hit::BendFoot(id) = h {
                return self.down_bend(id, matches!(h, Hit::BendPeak(_)), x, y, m);
            }
            if h == Hit::DockHandle {
                let l = self.lay;
                match self.dock.down(Button::Left, l.w, l.h, self.scale, x, y) {
                    Some(cp_ui::handle::Press::Switch(i)) => return vec![Act::DockSwitch(i)],
                    // Armee : la vue se ferme au lacher sur la croix.
                    Some(cp_ui::handle::Press::Close(_)) => return Vec::new(),
                    _ => {}
                }
                self.drag = Some(Drag::Handle { x0: x, y0: y });
                return Vec::new();
            }
        }
        if b == Button::Right {
            // Clic droit : le menu ; glisser : le lasso (comme REAPER).
            return match h {
                Hit::Note { id, .. } => {
                    self.drag = Some(Drag::Press {
                        x0: x,
                        y0: y,
                        id: Some(id),
                        mods: m,
                        right: true,
                    });
                    Vec::new()
                }
                Hit::Grid => {
                    self.drag = Some(Drag::Press {
                        x0: x,
                        y0: y,
                        id: None,
                        mods: m,
                        right: true,
                    });
                    Vec::new()
                }
                Hit::Key(p) => self.audition(p, false),
                Hit::DockHandle => vec![Act::ViewMenu { x, y }],
                Hit::LenChip | Hit::GridMenu | Hit::ScaleMenu | Hit::Eye => {
                    self.on_down(x, y, Button::Left, false, m)
                }
                _ if y < self.lay.bar_h => vec![Act::ViewMenu { x, y }],
                _ => Vec::new(),
            };
        }
        if b != Button::Left {
            return Vec::new();
        }
        match h {
            Hit::Note { id, part } => self.down_note(x, y, id, part, m),
            Hit::Grid => self.down_grid(x, y, m),
            Hit::Key(p) => {
                // Les notes qu'on entend sur ce rang.
                self.select_where(m.ctrl, |n| n.pitch == p);
                self.audition(p, true)
            }
            Hit::Vel(id) if dbl || m.alt => self.lane_reset(id),
            Hit::Vel(id) if self.chance_lane() => {
                let Some(md) = self.midi_mut() else {
                    return Vec::new();
                };
                if !md.roll.get(id).is_some_and(|n| n.sel) {
                    md.roll.select_only(id);
                }
                let base = md
                    .roll
                    .notes
                    .iter()
                    .map(|n| (n.id, md.prob(n)))
                    .collect::<std::collections::HashMap<_, _>>();
                let p0 = base.get(&id).copied().unwrap_or(100);
                self.drag = Some(Drag::Chance {
                    base,
                    p0,
                    id,
                    fine: None,
                });
                self.chance_drag(y, m.shift);
                Vec::new()
            }
            Hit::Vel(id) => {
                let Some(md) = self.midi_mut() else {
                    return Vec::new();
                };
                if !md.roll.get(id).is_some_and(|n| n.sel) {
                    md.roll.select_only(id);
                }
                let base = md.roll.notes.clone();
                self.drag = Some(Drag::Vel {
                    base,
                    id,
                    fine: None,
                });
                self.vel_drag(y, m.shift);
                Vec::new()
            }
            Hit::LaneMode => {
                self.lane_chance = !self.lane_chance;
                self.dirty = true;
                Vec::new()
            }
            Hit::CellLoop | Hit::CellLoopEnd | Hit::CellLoopBody => {
                let q = self.qn_of(x);
                let Some(md) = self.midi_mut() else {
                    return Vec::new();
                };
                let from = md.loop_span();
                if dbl || m.alt {
                    // Double-clic, Alt + clic : tout le clip boucle.
                    md.set_loop(0.0, md.qn1 - md.qn0);
                    return if from == md.loop_span() {
                        Vec::new()
                    } else {
                        vec![Act::CellCommit("Loop")]
                    };
                }
                let edge = if h == Hit::CellLoopEnd {
                    from.1
                } else {
                    from.0
                };
                self.drag = Some(Drag::CellLoop {
                    what: h,
                    off: md.qn0 + edge - q,
                    from,
                    moved: false,
                });
                Vec::new()
            }
            Hit::Ruler => {
                let q = self.qn_of(x);
                if m.alt {
                    self.range = None;
                    return Vec::new();
                }
                if m.shift {
                    if let (Some((a, b)), Some(md)) = (self.range, self.midi_mut()) {
                        md.roll.select_in(a, b, false);
                    }
                    return Vec::new();
                }
                // Sur la regle, c'est Ctrl qui ignore le magnetisme (REAPER) ;
                // la ligne de grille la plus proche.
                let q = self.snap_near(q, !m.ctrl).max(0.0);
                self.range = None;
                self.drag = Some(Drag::Range { q0: q });
                vec![Act::Seek(q)]
            }
            Hit::VScroll => {
                self.drag = Some(Drag::VScroll {
                    y0: y,
                    v0: self.vscroll,
                });
                Vec::new()
            }
            Hit::HScroll => {
                let (tx, tw) = self.hthumb();
                if x < tx || x > tx + tw {
                    let (lo, hi) = self.hrange();
                    let k = (hi - lo) / self.lay.sw.max(1.0) as f64;
                    self.scroll = (lo + (x - self.lay.sx - tw * 0.5) as f64 * k).clamp(lo, hi);
                    self.unfollow();
                }
                self.drag = Some(Drag::HScroll {
                    x0: x,
                    s0: self.scroll,
                });
                Vec::new()
            }
            Hit::Snap => {
                self.snap = !self.snap;
                Vec::new()
            }
            Hit::GridMenu | Hit::ScaleMenu | Hit::Eye | Hit::LenChip => {
                let (x, y) = self.under(h, x, y);
                vec![match h {
                    Hit::GridMenu => Act::GridMenu { x, y },
                    Hit::ScaleMenu => Act::ScaleMenu { x, y },
                    Hit::LenChip => Act::LenMenu { x, y },
                    _ => Act::Pick {
                        what: Pick::Eye,
                        x,
                        y,
                    },
                }]
            }
            Hit::Play => vec![Act::Play],
            Hit::ClipName => {
                if self.shown(Sec::Clip) {
                    return Vec::new();
                }
                self.pick_sec(Sec::Clip);
                self.mark();
                vec![Act::PanelKeep]
            }
            Hit::Follow => {
                self.follow = !self.follow;
                Vec::new()
            }
            Hit::Help
            | Hit::Pan(_)
            | Hit::None
            | Hit::VelLane
            | Hit::PalCat(_)
            | Hit::PalOp(_)
            | Hit::Palette
            | Hit::BendPeak(_)
            | Hit::BendFoot(_)
            | Hit::DockHandle => Vec::new(),
            // Le clip audio.
            Hit::Wave => {
                // Une case : on tire la region (sa longueur reste).
                if let Some(q0) = self.audio().filter(|a| a.cell.is_some()).map(|a| a.qn0) {
                    self.drag = Some(Drag::Audio {
                        what: h,
                        x0: x,
                        y0: y,
                        v0: q0,
                        fine: false,
                    });
                    return Vec::new();
                }
                vec![Act::Seek(self.snap_q(self.qn_of(x), !m.shift))]
            }
            Hit::LoopToggle => match (&mut self.clip, &mut self.info) {
                (Clip::Audio(a), _) => {
                    if let Some(c) = &mut a.cell {
                        c.looped = !c.looped;
                    }
                    vec![Act::AudioLive, Act::AudioCommit("CP Editor: loop")]
                }
                (Clip::Midi(_), Some(i)) => {
                    i.once = !i.once;
                    vec![Act::CellCommit("Loop")]
                }
                _ => Vec::new(),
            },
            Hit::LenHalf | Hit::LenDouble => self.half_double(h == Hit::LenDouble),
            Hit::CellEnd => {
                let Some(m) = self.midi() else {
                    return Vec::new();
                };
                let off = m.qn1 - self.qn_of(x);
                self.drag = Some(Drag::CellLen { off, v0: m.qn1 });
                Vec::new()
            }
            Hit::EdgeL | Hit::EdgeR | Hit::FadeIn | Hit::FadeOut | Hit::Gain => {
                let Some(a) = self.audio() else {
                    return Vec::new();
                };
                if dbl && h == Hit::Gain {
                    if let Some(a) = self.audio_mut() {
                        a.gain_db = 0.0;
                    }
                    return vec![Act::AudioLive, Act::AudioCommit("CP Editor: gain")];
                }
                // Un fondu s'enleve comme tout le reste.
                if (dbl || m.alt) && matches!(h, Hit::FadeIn | Hit::FadeOut) {
                    if let Some(a) = self.audio_mut() {
                        match h {
                            Hit::FadeIn => a.fade_in = 0.0,
                            _ => a.fade_out = 0.0,
                        }
                    }
                    return vec![Act::AudioLive, Act::AudioCommit("CP Editor: fade")];
                }
                self.drag = Some(Drag::Audio {
                    what: h,
                    x0: x,
                    y0: y,
                    v0: audio_value(a, h),
                    fine: m.shift,
                });
                Vec::new()
            }
            Hit::Reverse => {
                let Some(a) = self.audio_mut() else {
                    return Vec::new();
                };
                a.reverse = !a.reverse;
                if a.cell.is_some() {
                    vec![Act::AudioLive, Act::AudioCommit("Reverse")]
                } else {
                    vec![Act::AudioReverse]
                }
            }
            Hit::Normalize => vec![Act::AudioNormalize],
        }
    }

    fn audition(&self, pitch: i32, hold: bool) -> Vec<Act> {
        if !self.hear {
            return Vec::new();
        }
        let (chan, vel) = self
            .midi()
            .and_then(|m| {
                let mut it = m.roll.notes.iter().map(|n| self.played(n));
                it.find(|n| n.pitch == pitch)
            })
            .map_or((self.last_chan, self.last_vel), |n| (n.chan, n.vel));
        vec![Act::Audition {
            pitch,
            chan,
            vel,
            hold,
        }]
    }

    /// Choisit les notes dont ce qu'on entend repond a `f`.
    fn select_where(&mut self, add: bool, f: impl Fn(&Note) -> bool) {
        let Some(m) = self.midi() else { return };
        let on: Vec<bool> = m.roll.notes.iter().map(|n| f(&self.played(n))).collect();
        if let Some(m) = self.midi_mut() {
            for (n, on) in m.roll.notes.iter_mut().zip(on) {
                n.sel = on || (add && n.sel);
            }
        }
    }

    /// La hauteur a ecrire pour entendre `p`, et ce que Gate fait d'une
    /// duree.
    fn written(&self, p: i32) -> i32 {
        self.midi()
            .filter(|m| m.cell)
            .map_or(p, |m| m.feel.written(p))
    }

    fn gate(&self) -> f64 {
        self.midi()
            .filter(|m| m.cell)
            .map_or(1.0, |m| m.feel.gate / 100.0)
    }

    fn down_note(&mut self, x: f32, y: f32, id: u64, part: Part, m: Mods) -> Vec<Act> {
        let qp = self.qn_of(x);
        let Some(md) = self.midi_mut() else {
            return Vec::new();
        };
        let Some(n) = md.roll.get(id).copied() else {
            return Vec::new();
        };
        // Les bords : la longueur (Ctrl : cette note seule ; Alt : etirer).
        if part != Part::Body {
            if !n.sel {
                md.roll.select_only(id);
            }
            let base = md.roll.notes.clone();
            self.drag = Some(Drag::Edge {
                qp,
                base,
                id,
                left: part == Part::Left,
                snap: !m.shift,
                solo: m.ctrl,
                stretch: m.alt,
            });
            return Vec::new();
        }
        // Alt seul : effacer (un clic efface la note, glisser efface ce qu'on
        // traverse).
        if m.alt && !m.shift && !m.ctrl && !m.win {
            md.roll.delete(id);
            self.drag = Some(Drag::Erase { any: true });
            return Vec::new();
        }
        // Sans modificateur, une note pas choisie l'est tout de suite : la
        // glisser deplace elle seule.
        if m == Mods::default() && !n.sel {
            md.roll.select_only(id);
        }
        self.last_vel = n.vel;
        self.last_chan = n.chan;
        self.last_len = n.len;
        // Le clic et le glisser font deux choses differentes : on attend.
        self.drag = Some(Drag::Press {
            x0: x,
            y0: y,
            id: Some(id),
            mods: m,
            right: false,
        });
        self.audition(self.played(&n).pitch, true)
    }

    fn down_grid(&mut self, x: f32, y: f32, m: Mods) -> Vec<Act> {
        let q = self.qn_of(x);
        let p = self.pitch_at(y);
        let (s, c, a) = (m.shift, m.ctrl, m.alt);
        // Ctrl+Alt : une ligne de notes.
        if c && a && !s {
            let q0 = self.snap_floor(q, true);
            self.drag = Some(Drag::Paint {
                q0,
                p0: p,
                q1: q0,
                p1: p,
            });
            return Vec::new();
        }
        // Alt seul : tout deselectionner ; glisser efface.
        if a && !s && !c {
            if let Some(md) = self.midi_mut() {
                md.roll.clear_sel();
            }
            self.drag = Some(Drag::Erase { any: false });
            return Vec::new();
        }
        // Ctrl, Maj+Alt, Maj+Ctrl+Alt : le clic et le glisser different.
        if c || a {
            self.drag = Some(Drag::Press {
                x0: x,
                y0: y,
                id: None,
                mods: m,
                right: false,
            });
            return Vec::new();
        }
        // Une note neuve dans la case du pointeur (Maj : sans magnetisme) ;
        // glisser regle sa longueur, et sa hauteur tant qu'elle est neuve.
        let Some(id) = self.insert_note(q, p, !s) else {
            return Vec::new();
        };
        let q0 = self
            .midi()
            .and_then(|md| md.roll.get(id))
            .map_or(q, |n| n.qn0);
        self.drag = Some(Drag::Insert { id, q0, heard: p });
        self.audition(p, true)
    }

    /// Une note neuve, choisie seule : rend son identifiant.
    fn insert_note(&mut self, q: f64, p: i32, snap: bool) -> Option<u64> {
        let q0 = self.snap_floor(q, snap).max(0.0);
        let len = if self.snap {
            self.grid.max(self.last_len.min(self.grid * 4.0))
        } else {
            self.last_len
        };
        let (chan, vel) = (self.last_chan, self.last_vel);
        let p = self.written(p);
        let md = self.midi_mut()?;
        let id = md.roll.insert(q0, len, p, chan, vel);
        md.roll.select_only(id);
        Some(id)
    }

    /// Le geste decide sur une note : selon les modificateurs de l'appui.
    #[allow(clippy::too_many_arguments)]
    fn start_note_drag(
        &mut self,
        x0: f32,
        y0: f32,
        id: u64,
        m: Mods,
        x: f32,
        y: f32,
        mods: Mods,
    ) -> Vec<Act> {
        // (magnetisme, axe, copie, hors gamme, arpege)
        let g = match (m.shift, m.ctrl, m.alt, m.win) {
            (false, false, false, _) => (true, 0, false, false, false),
            (true, false, false, _) => (false, 0, false, false, false),
            (false, true, false, false) => (true, 0, true, false, false),
            (true, true, false, false) => (true, 3, false, false, false),
            (true, true, true, false) => (true, 2, false, true, false),
            (false, true, false, true) => (true, 0, false, false, true),
            (true, true, false, true) => (false, 0, false, false, true),
            // Maj+Alt, Ctrl+Alt : des clics, rien a glisser.
            _ => {
                self.drag = None;
                return vec![Act::AuditionOff];
            }
        };
        let (snap, axis, copy, free, arp) = g;
        let qp = self.qn_of(x0);
        let Some(md) = self.midi_mut() else {
            return Vec::new();
        };
        let Some(n) = md.roll.get(id).copied() else {
            return Vec::new();
        };
        if !n.sel {
            md.roll.add_sel(id);
        }
        if copy {
            md.roll.stamp_sel();
        }
        let base = md.roll.notes.clone();
        let heard = self.played(&n).pitch;
        self.drag = Some(Drag::Move {
            x0,
            y0,
            qp,
            base,
            id,
            anchor_q: n.qn0,
            anchor_p: heard,
            pitch0: heard,
            snap,
            axis,
            copy,
            free,
            arp,
            heard,
        });
        self.on_move(x, y, mods)
    }

    /// Le geste decide sur la grille vide.
    #[allow(clippy::too_many_arguments)]
    fn start_grid_drag(
        &mut self,
        x0: f32,
        y0: f32,
        m: Mods,
        x: f32,
        y: f32,
        mods: Mods,
    ) -> Vec<Act> {
        let (s, c, a) = (m.shift, m.ctrl, m.alt);
        if s && c && a {
            // Des notes et des accords.
            self.drag = Some(Drag::Chords {
                cells: Vec::new(),
                at: None,
            });
            self.chords_add(x0, y0);
            return self.on_move(x, y, mods);
        }
        if a {
            // Maj+Alt : effacer.
            if let Some(md) = self.midi_mut() {
                md.roll.clear_sel();
            }
            self.drag = Some(Drag::Erase { any: false });
            return self.on_move(x, y, mods);
        }
        // Ctrl : la selection copiee, menee par la souris ; l'ecart entre
        // l'appui et la premiere note reste, son debut se cale.
        let qp = self.qn_of(x0);
        let p_at = self.pitch_at(y0);
        let Some(md) = self.midi_mut() else {
            return Vec::new();
        };
        let Some(f) = md
            .roll
            .notes
            .iter()
            .filter(|n| n.sel)
            .min_by(|a, b| a.qn0.total_cmp(&b.qn0))
            .copied()
        else {
            self.drag = None;
            return Vec::new();
        };
        md.roll.stamp_sel();
        let base = md.roll.notes.clone();
        let heard = self.played(&f).pitch;
        self.drag = Some(Drag::Move {
            x0,
            y0,
            qp,
            base,
            id: f.id,
            anchor_q: f.qn0,
            anchor_p: p_at,
            pitch0: heard,
            snap: !s,
            axis: 0,
            copy: true,
            free: false,
            arp: false,
            heard,
        });
        self.on_move(x, y, mods)
    }

    /// Peindre des notes et des accords : la case du pointeur, et dans un
    /// meme pas toutes les hauteurs traversees.
    fn chords_add(&mut self, x: f32, y: f32) {
        let q = self.snap_floor(self.qn_of(x), true).max(0.0);
        let p = self.pitch_at(y);
        let notes_mode = self.rows_mode == Rows::Notes;
        let shown = self.rows.clone();
        let Some(Drag::Chords { cells, at }) = &mut self.drag else {
            return;
        };
        let from = at.filter(|c| (c.0 - q).abs() < 1e-9).map(|c| c.1);
        let span: Vec<i32> = match from {
            Some(f) if f <= p => (f..=p).collect(),
            Some(f) => (p..=f).collect(),
            None => vec![p],
        };
        for pp in span {
            if notes_mode && !shown.contains(&pp) {
                continue;
            }
            if !cells.iter().any(|c| (c.0 - q).abs() < 1e-9 && c.1 == pp) {
                cells.push((q, pp));
            }
        }
        *at = Some((q, p));
    }

    fn on_move(&mut self, x: f32, y: f32, mods: Mods) -> Vec<Act> {
        self.mouse = (x, y, mods);
        self.guide_at(x, y);
        let Some(d) = self.drag.clone() else {
            let h = self.hit(x, y);
            self.set_hover(h);
            let l = self.lay;
            if self.dock.track(l.w, l.h, self.scale, x, y) {
                self.mark();
            }
            if self.palette.is_some() {
                match h {
                    // Un groupe s'ouvre apres un court arret dessus
                    // (`cp_palette::DWELL`) : passer dessus en allant vers
                    // les icones du groupe ouvert ne l'ouvre plus.
                    Hit::PalCat(k) => {
                        let now = std::time::Instant::now();
                        if self.palette.as_mut().is_some_and(|p| p.hover_cat(k, now)) {
                            self.dirty = true;
                        }
                    }
                    Hit::PalOp(id) => {
                        if let Some(p) = &mut self.palette {
                            p.leave_cats();
                        }
                        self.pal_hover(Some(id))
                    }
                    Hit::Palette => {
                        if let Some(p) = &mut self.palette {
                            p.leave_cats();
                        }
                    }
                    _ => {
                        if let Some(p) = &mut self.palette {
                            p.leave_cats();
                        }
                        self.pal_hover(None)
                    }
                }
                return Vec::new();
            }
            self.track_bend_note(h, x, y);
            return Vec::new();
        };
        if matches!(d, Drag::Pan(_)) {
            return self.pan_move(x, y, mods);
        }
        self.dirty = true;
        match d {
            Drag::Pan(_) => Vec::new(),
            Drag::Handle { x0, y0 } => {
                let far = cp_ui::handle::HANDLE_DRAG_PX * self.scale;
                if (x - x0).abs() > far || (y - y0).abs() > far {
                    self.drag = None;
                    return vec![Act::DockGrab];
                }
                Vec::new()
            }
            Drag::Bend {
                id,
                peak,
                x0,
                y0,
                orig,
                foot,
                top,
                ..
            } => {
                self.bend_drag(id, peak, x - x0, y - y0, &orig, foot, top, mods.shift);
                if let Some(Drag::Bend { moved, .. }) = &mut self.drag {
                    *moved = true;
                }
                Vec::new()
            }
            Drag::Press {
                x0,
                y0,
                id,
                mods: m,
                right,
            } => {
                if (x - x0).abs() < 4.0 * self.scale && (y - y0).abs() < 4.0 * self.scale {
                    return Vec::new();
                }
                if right {
                    self.drag = Some(Drag::Marquee {
                        q0: self.qn_of(x0),
                        cy0: y0 - self.lay.gy + self.vscroll,
                        x1: x,
                        y1: y,
                        add: m.ctrl,
                    });
                    return Vec::new();
                }
                match id {
                    Some(id) => self.start_note_drag(x0, y0, id, m, x, y, mods),
                    None => self.start_grid_drag(x0, y0, m, x, y, mods),
                }
            }
            Drag::Move {
                x0,
                y0,
                qp,
                base,
                id,
                anchor_q,
                anchor_p,
                pitch0,
                snap,
                axis,
                copy,
                free,
                arp,
                heard,
            } => {
                let mut axis = axis;
                if axis == 3 {
                    let (dx, dy) = ((x - x0).abs(), (y - y0).abs());
                    if dx.max(dy) > 6.0 * self.scale {
                        axis = if dx >= dy { 1 } else { 2 };
                    }
                }
                // En noires (pas en pixels) : le defilement au bord garde la
                // note sous la souris.
                let raw = anchor_q + (self.qn_of(x) - qp);
                let mut dq = self.snap_q(raw, snap) - anchor_q;
                let mut dp = self.pitch_at(y) - anchor_p;
                match axis {
                    1 => dp = 0,
                    2 => dq = 0.0,
                    3 => {
                        dp = 0;
                        dq = 0.0;
                    }
                    _ => {}
                }
                if arp {
                    dp = 0;
                }
                let now = (pitch0 + dp).clamp(0, 127);
                let Some(md) = self.midi_mut() else {
                    return Vec::new();
                };
                md.roll.notes = base.clone();
                if arp {
                    md.roll.arpeggiate(id, dq);
                } else if free {
                    md.roll.move_sel_free(dq, dp);
                } else {
                    md.roll.move_sel(dq, dp);
                }
                self.drag = Some(Drag::Move {
                    x0,
                    y0,
                    qp,
                    base,
                    id,
                    anchor_q,
                    anchor_p,
                    pitch0,
                    snap,
                    axis,
                    copy,
                    free,
                    arp,
                    heard: now,
                });
                if now != heard {
                    return self.audition(now, true);
                }
                Vec::new()
            }
            Drag::Edge {
                qp,
                base,
                id,
                left,
                snap,
                solo,
                stretch,
            } => {
                // La souris suit ce qu'on entend ; ce qui s'ecrit tient
                // compte de Gate.
                let k = if left { 1.0 } else { self.gate() };
                let dq_raw = (self.qn_of(x) - qp) / k;
                let Some(n) = base.iter().find(|n| n.id == id).copied() else {
                    return Vec::new();
                };
                let sel: Vec<&Note> = base.iter().filter(|b| b.sel).collect();
                let g0 = sel.iter().map(|b| b.qn0).fold(f64::INFINITY, f64::min);
                let g1 = sel
                    .iter()
                    .map(|b| b.end())
                    .fold(f64::NEG_INFINITY, f64::max);
                let target_end = self.snap_q(n.end() + dq_raw, snap);
                let target_start = self.snap_q(n.qn0 + dq_raw, snap);
                let Some(md) = self.midi_mut() else {
                    return Vec::new();
                };
                md.roll.notes = base.clone();
                if solo {
                    if let Some(nn) = md.roll.get_mut(id) {
                        if left {
                            let end = nn.end();
                            nn.qn0 = target_start.clamp(0.0, end - MIN_LEN);
                            nn.len = end - nn.qn0;
                        } else {
                            nn.len = (target_end - nn.qn0).max(MIN_LEN);
                        }
                    }
                    md.roll.sort();
                } else if stretch {
                    if left {
                        let span = (g1 - n.qn0).max(EPS);
                        let k = (g1 - target_start) / span;
                        md.roll.stretch_sel(g1, k.max(0.05));
                    } else {
                        let span = (n.end() - g0).max(EPS);
                        let k = (target_end - g0) / span;
                        md.roll.stretch_sel(g0, k.max(0.05));
                    }
                } else if left {
                    md.roll.trim_start_sel(target_start - n.qn0);
                } else {
                    md.roll.resize_sel(target_end - n.end());
                }
                Vec::new()
            }
            Drag::Insert { id, q0, heard } => {
                let q = self.qn_of(x);
                let end = if self.snap && !mods.shift && self.grid > 0.0 {
                    ((q / self.grid).ceil() * self.grid).max(q0 + self.grid)
                } else {
                    q.max(q0 + MIN_LEN)
                };
                let p = self.pitch_at(y);
                let keep = self.last_len;
                let to = self.written(p);
                let Some(md) = self.midi_mut() else {
                    return Vec::new();
                };
                if let Some(n) = md.roll.get_mut(id) {
                    n.len = (end - q0).max(MIN_LEN);
                    n.pitch = to;
                }
                md.roll.sort();
                let len = md.roll.get(id).map_or(keep, |n| n.len);
                self.last_len = len;
                self.drag = Some(Drag::Insert { id, q0, heard: p });
                if p != heard {
                    return self.audition(p, true);
                }
                Vec::new()
            }
            Drag::Erase { any } => {
                let mut any = any;
                if let Some((id, _)) = self.note_at(x, y) {
                    if let Some(md) = self.midi_mut() {
                        any |= md.roll.delete(id);
                    }
                }
                self.drag = Some(Drag::Erase { any });
                Vec::new()
            }
            Drag::Marquee { q0, cy0, add, .. } => {
                self.drag = Some(Drag::Marquee {
                    q0,
                    cy0,
                    x1: x,
                    y1: y,
                    add,
                });
                Vec::new()
            }
            Drag::Paint { q0, p0, .. } => {
                let q1 = self.snap_floor(self.qn_of(x), !mods.shift);
                let p1 = self.pitch_at(y);
                self.drag = Some(Drag::Paint { q0, p0, q1, p1 });
                Vec::new()
            }
            Drag::Chords { .. } => {
                self.chords_add(x, y);
                Vec::new()
            }
            Drag::Vel { .. } => {
                self.vel_drag(y, mods.shift);
                Vec::new()
            }
            Drag::Chance { .. } => {
                self.chance_drag(y, mods.shift);
                Vec::new()
            }
            Drag::CellLoop {
                what, off, from, ..
            } => {
                let q0 = self.midi().map_or(0.0, |m| m.qn0);
                self.loop_drag(what, self.qn_of(x) + off - q0, from, mods.shift);
                if let Some(Drag::CellLoop { moved, .. }) = &mut self.drag {
                    *moved = true;
                }
                Vec::new()
            }
            Drag::Range { q0 } => {
                let q = self.snap_q(self.qn_of(x), !mods.ctrl).max(0.0);
                self.range = Some((q0.min(q), q0.max(q)));
                Vec::new()
            }
            Drag::CellLen { off, .. } => {
                let q = self.qn_of(x) + off;
                let Some(q0) = self.midi().map(|m| m.qn0) else {
                    return Vec::new();
                };
                let len = self.cell_len_at(q0, q, mods.shift);
                if let Some(m) = self.midi_mut() {
                    m.set_len(len);
                }
                Vec::new()
            }
            Drag::Hand {
                y0,
                v0,
                z0,
                q,
                ruler,
                zooming,
            } => {
                let dy = y - y0;
                if ruler {
                    let zooming = zooming || dy.abs() > 6.0 * self.scale;
                    let z = if zooming {
                        z0 * (-dy / (120.0 * self.scale)).exp2()
                    } else {
                        z0
                    };
                    self.zoom_at(z, q, x);
                    self.drag = Some(Drag::Hand {
                        y0,
                        v0,
                        z0,
                        q,
                        ruler,
                        zooming,
                    });
                } else {
                    self.zoom_at(self.zoom, q, x);
                    self.vscroll = (v0 - dy).clamp(0.0, self.max_vscroll());
                }
                self.unfollow();
                Vec::new()
            }
            Drag::HScroll { x0, s0 } => {
                let (lo, hi) = self.hrange();
                let k = (hi - lo) / self.lay.sw.max(1.0) as f64;
                self.scroll = (s0 + (x - x0) as f64 * k).clamp(lo, hi);
                self.unfollow();
                Vec::new()
            }
            Drag::VScroll { y0, v0 } => {
                let k = self.lay.content_h / self.lay.gh.max(1.0);
                self.vscroll = (v0 + (y - y0) * k).clamp(0.0, self.max_vscroll());
                Vec::new()
            }
            Drag::Audio {
                what,
                x0,
                y0,
                v0,
                fine,
            } => {
                // Maj appuye ou relache en plein geste : un reglage repart
                // d'ici, sans saut (un bord, lui, suit la souris).
                let knob = what == Hit::Gain;
                let from = match self.audio() {
                    Some(a) if knob && mods.shift != fine => (x, y, audio_value(a, what)),
                    _ => (x0, y0, v0),
                };
                self.drag = Some(Drag::Audio {
                    what,
                    x0: from.0,
                    y0: from.1,
                    v0: from.2,
                    fine: mods.shift,
                });
                self.audio_drag(what, x - from.0, y, from.1, from.2, mods)
            }
        }
    }

    /// Le battement : pendant un geste, la souris hors de la grille fait
    /// defiler la vue (comme REAPER), et le geste suit. Rien d'autre ne
    /// bouge la camera pendant un geste.
    ///
    /// Le panneau y ecrit aussi ce que la molette a tourne, une fois au
    /// repos : a appeler tant que [`Ed::dragging`].
    pub fn tick(&mut self) -> Vec<Act> {
        let mut out = self.pan_tick(std::time::Instant::now());
        out.extend(self.edge_scroll());
        out
    }

    fn edge_scroll(&mut self) -> Vec<Act> {
        let vertical = matches!(
            self.drag,
            Some(
                Drag::Move { .. }
                    | Drag::Insert { .. }
                    | Drag::Marquee { .. }
                    | Drag::Paint { .. }
                    | Drag::Chords { .. }
                    | Drag::Erase { .. }
            )
        );
        let horizontal = vertical
            || matches!(
                self.drag,
                Some(
                    Drag::Edge { .. }
                        | Drag::Range { .. }
                        | Drag::CellLen { .. }
                        | Drag::CellLoop { .. }
                )
            );
        if !horizontal || self.midi().is_none() {
            return Vec::new();
        }
        let (x, y, m) = self.mouse;
        let l = self.lay;
        let s = self.scale.max(0.5);
        let speed = |d: f32, max: f32| d.signum() * (d.abs() * 0.35).clamp(2.0 * s, max * s);
        let mut moved = false;
        if vertical {
            let d = if y < l.gy {
                y - l.gy
            } else if y > l.gy + l.gh {
                y - (l.gy + l.gh)
            } else {
                0.0
            };
            if d != 0.0 {
                let v = (self.vscroll + speed(d, 30.0)).clamp(0.0, self.max_vscroll());
                if (v - self.vscroll).abs() > 0.01 {
                    self.vscroll = v;
                    moved = true;
                }
            }
        }
        let d = if x < l.sx {
            x - l.sx
        } else if x > l.sx + l.sw {
            x - (l.sx + l.sw)
        } else {
            0.0
        };
        if d != 0.0 {
            let dq = (speed(d, 40.0) / l.ppq.max(1e-3)) as f64;
            let ns = (self.scroll + dq).max(0.0);
            if (ns - self.scroll).abs() > 1e-9 {
                self.scroll = ns;
                moved = true;
            }
        }
        if !moved {
            return Vec::new();
        }
        self.dirty = true;
        self.on_move(x, y, m)
    }
    /// La velocite sous la souris ; un groupe choisi garde ses ecarts.
    fn vel_drag(&mut self, y: f32, shift: bool) {
        let Some(Drag::Vel { base, id, fine }) = self.drag.clone() else {
            return;
        };
        let cur = self
            .midi()
            .and_then(|m| Some(self.played(m.roll.get(id)?).vel));
        let fine = shift.then(|| fine.unwrap_or((y, cur.unwrap_or(VEL_DEFAULT) as f64)));
        let v = self.lane_value(y, 127.0, fine).round().clamp(1.0, 127.0) as i32;
        if let Some(Drag::Vel { fine: f, .. }) = &mut self.drag {
            *f = fine;
        }
        let Some(b) = base.iter().find(|n| n.id == id).copied() else {
            return;
        };
        // La barre suit la souris : l'ecart se compte sur ce qu'on entend.
        let off = self.midi().filter(|m| m.cell).map_or(0, |m| m.feel.vel);
        let v = (v - off).clamp(1, 127);
        let Some(md) = self.midi_mut() else { return };
        let d = v - b.vel;
        md.roll.notes = base.clone();
        for n in md.roll.notes.iter_mut().filter(|n| n.sel) {
            n.vel = (n.vel + d).clamp(1, 127);
        }
        self.last_vel = v;
    }

    fn audio_drag(&mut self, what: Hit, dx: f32, y: f32, y0: f32, v0: f64, m: Mods) -> Vec<Act> {
        self.pan_touch = true;
        let dq = (dx / self.lay.ppq.max(1e-3)) as f64;
        let snap = !m.shift;
        let k = if m.shift { 0.1 } else { 1.0 };
        let gain = if m.shift {
            let g = v0 as f32 + (self.gain_of_y(y) - self.gain_of_y(y0)) * k;
            (g * 10.0).round() / 10.0
        } else {
            self.gain_of_y(y)
        };
        let sq_l = self.snap_q(v0 + dq, snap);
        let dir = if self.mirrored() { -1.0 } else { 1.0 };
        let Some(a) = self.audio_mut() else {
            return Vec::new();
        };
        // Une case : la region reste dans son fichier.
        let src = a.cell.as_ref().map(|c| c.src_qn.max(MIN_LEN));
        match what {
            Hit::EdgeL => a.qn0 = sq_l.clamp(0.0, a.qn1 - MIN_LEN),
            Hit::EdgeR => {
                a.qn1 = sq_l.max(a.qn0 + MIN_LEN);
                if let Some(src) = src {
                    a.qn1 = a.qn1.min(src.max(a.qn0 + MIN_LEN));
                }
            }
            Hit::Wave => {
                if let Some(src) = src {
                    let len = a.qn1 - a.qn0;
                    a.qn0 = sq_l.clamp(0.0, (src - len).max(0.0));
                    a.qn1 = a.qn0 + len;
                }
            }
            // (A l'envers, un fondu se tire dans l'autre sens.)
            Hit::FadeIn => a.fade_in = (v0 + dq * dir).clamp(0.0, a.qn1 - a.qn0),
            Hit::FadeOut => a.fade_out = (v0 - dq * dir).clamp(0.0, a.qn1 - a.qn0),
            Hit::Gain => a.gain_db = gain,
            _ => {}
        }
        vec![Act::AudioLive]
    }

    fn on_up(&mut self, x: f32, y: f32, b: Button, _mods: Mods) -> Vec<Act> {
        self.mouse.0 = x;
        self.mouse.1 = y;
        // Une fermeture armee sur les onglets : lachee sur sa cible, la vue
        // se ferme.
        if self.dock.armed_by(b) {
            let l = self.lay;
            self.mark();
            return self
                .dock
                .release(b, l.w, l.h, self.scale, x, y)
                .map(|i| vec![Act::DockClose(i)])
                .unwrap_or_default();
        }
        let Some(d) = self.drag.take() else {
            return Vec::new();
        };
        if !matches!(d, Drag::Pan(_)) {
            self.dirty = true;
        }
        let _ = b;
        match d {
            Drag::Handle { .. } => Vec::new(),
            Drag::Pan(d) => self.pan_up(d),
            Drag::Bend { moved, .. } => {
                if moved {
                    return vec![Act::Commit("CP Editor: bend")];
                }
                Vec::new()
            }
            // Un clic sur une note, selon les modificateurs (REAPER).
            Drag::Press {
                id: Some(id),
                mods: m,
                right,
                x0,
                ..
            } => {
                let bar = self.bar_qn();
                let q_mouse = self.qn_of(x0).max(0.0);
                let q_snap = self.snap_near(q_mouse, true).max(0.0);
                let Some(md) = self.midi_mut() else {
                    return Vec::new();
                };
                let Some(n) = md.roll.get(id).copied() else {
                    return vec![Act::AuditionOff];
                };
                if right {
                    if !n.sel {
                        md.roll.select_only(id);
                    }
                    self.open_palette(x, y);
                    return vec![Act::AuditionOff];
                }
                let mut out = vec![Act::AuditionOff];
                match (m.shift, m.ctrl, m.alt, m.win) {
                    // Choisir la note ; le curseur la ou l'on clique (cale sur
                    // la grille), pas au debut de la note.
                    (false, false, false, false) => {
                        md.roll.select_only(id);
                        out.push(Act::Seek(q_snap));
                    }
                    (true, false, false, false) => md.roll.select_range_to(id),
                    (false, true, false, false) => md.roll.toggle(id),
                    // ... le curseur sous la souris, sans magnetisme.
                    (true, true, false, false) => {
                        md.roll.select_only(id);
                        out.push(Act::Seek(q_mouse));
                    }
                    (true, false, true, false) => {
                        md.roll.select_measure(n.qn0, bar);
                    }
                    (false, true, true, false) => {
                        md.roll.select_from(n.qn0);
                    }
                    // Doubler (Maj+Win) ou diviser (Ctrl+Win) la longueur.
                    (s, c, false, true) if s != c => {
                        if !n.sel {
                            md.roll.select_only(id);
                        }
                        let k = if s { 2.0 } else { 0.5 };
                        if md.roll.scale_len(k) > 0 {
                            out.push(Act::Commit(if s {
                                "CP Editor: double length"
                            } else {
                                "CP Editor: halve length"
                            }));
                        }
                    }
                    _ => {}
                }
                out
            }
            // Un clic sur la grille vide.
            Drag::Press {
                id: None,
                mods: m,
                right,
                x0,
                y0,
            } => {
                if right {
                    self.open_palette(x, y);
                    return Vec::new();
                }
                let q = self.qn_of(x0);
                let p = self.pitch_at(y0);
                if m.ctrl && !m.alt {
                    // Tout deselectionner, le curseur sous la souris (sans
                    // magnetisme).
                    if let Some(md) = self.midi_mut() {
                        md.roll.clear_sel();
                    }
                    return vec![Act::Seek(q.max(0.0))];
                }
                if m.alt {
                    // Maj+Alt : une note sans magnetisme ; Maj+Ctrl+Alt : une
                    // note.
                    if self.insert_note(q, p, m.ctrl).is_some() {
                        let mut v = self.audition(p, false);
                        v.push(Act::Commit("CP Editor: insert note"));
                        return v;
                    }
                }
                Vec::new()
            }
            Drag::Move { base, copy, .. } => {
                let same = self.midi().is_some_and(|m| m.roll.notes == base);
                let mut v = vec![Act::AuditionOff];
                if !same || copy {
                    v.push(Act::Commit(if copy {
                        "CP Editor: copy notes"
                    } else {
                        "CP Editor: move notes"
                    }));
                }
                v
            }
            Drag::Edge { base, .. } => {
                if self.midi().is_some_and(|m| m.roll.notes == base) {
                    Vec::new()
                } else {
                    vec![Act::Commit("CP Editor: note length")]
                }
            }
            Drag::Insert { .. } => vec![Act::AuditionOff, Act::Commit("CP Editor: insert note")],
            Drag::Erase { any } => {
                if any {
                    vec![Act::Commit("CP Editor: erase notes")]
                } else {
                    Vec::new()
                }
            }
            Drag::Marquee { q0, cy0, add, .. } => {
                let qb = self.qn_of(x);
                let pa = self.pitch_at(self.lay.gy + cy0 - self.vscroll);
                let pb = self.pitch_at(y);
                let (qa, qb) = (q0.min(qb), q0.max(qb));
                let (lo, hi) = (pa.min(pb), pa.max(pb));
                self.select_where(add, |n| {
                    n.qn0 < qb && n.end() > qa && n.pitch >= lo && n.pitch <= hi
                });
                Vec::new()
            }
            Drag::Paint { q0, p0, q1, p1 } => {
                let g = if self.grid > 0.0 { self.grid } else { 0.25 };
                let (chan, vel) = (self.last_chan, self.last_vel);
                let (a, b, pa, pb) = if q1 >= q0 {
                    (q0, q1, p0, p1)
                } else {
                    (q1, q0, p1, p0)
                };
                let steps = ((b - a) / g).round() as i64;
                let (pa, pb) = (self.written(pa), self.written(pb));
                let Some(md) = self.midi_mut() else {
                    return Vec::new();
                };
                md.roll.clear_sel();
                for k in 0..=steps {
                    let t = if steps == 0 {
                        0.0
                    } else {
                        k as f64 / steps as f64
                    };
                    let p = (pa as f64 + (pb - pa) as f64 * t).round() as i32;
                    let id = md.roll.insert(a + k as f64 * g, g, p, chan, vel);
                    md.roll.add_sel(id);
                }
                vec![Act::Commit("CP Editor: paint notes")]
            }
            Drag::Chords { cells, .. } => {
                let g = if self.grid > 0.0 { self.grid } else { 0.25 };
                let (chan, vel) = (self.last_chan, self.last_vel);
                let feel = self.midi().filter(|m| m.cell).map(|m| m.feel);
                let Some(md) = self.midi_mut() else {
                    return Vec::new();
                };
                if cells.is_empty() {
                    return Vec::new();
                }
                md.roll.clear_sel();
                for (q, p) in cells {
                    let p = feel.map_or(p, |f| f.written(p));
                    let id = md.roll.insert(q, g, p, chan, vel);
                    md.roll.add_sel(id);
                }
                vec![Act::Commit("CP Editor: paint chords")]
            }
            Drag::Vel { base, .. } => {
                if self.midi().is_some_and(|m| m.roll.notes == base) {
                    Vec::new()
                } else {
                    vec![Act::Commit("CP Editor: velocity")]
                }
            }
            Drag::Range { .. } => {
                if self.range.is_some_and(|(a, b)| b - a < 1e-6) {
                    self.range = None;
                }
                Vec::new()
            }
            Drag::Chance { .. } => vec![Act::Commit("CP Editor: chance")],
            Drag::CellLoop {
                what: Hit::CellLoopBody,
                moved: false,
                ..
            } => {
                // Un clic sur la bande : la regle, comme ailleurs.
                vec![Act::Seek(self.snap_near(self.qn_of(x), true).max(0.0))]
            }
            Drag::CellLoop { from, .. } => match self.midi() {
                Some(m) if m.loop_span() != from => vec![Act::CellCommit("Loop")],
                _ => Vec::new(),
            },
            Drag::CellLen { v0, .. } => match self.midi() {
                Some(m) if (m.qn1 - v0).abs() > 1e-9 => vec![Act::CellCommit("Length")],
                _ => Vec::new(),
            },
            Drag::Audio { what, .. } => vec![Act::AudioCommit(match what {
                Hit::EdgeL | Hit::EdgeR => "CP Editor: trim",
                Hit::Wave => "CP Editor: move loop",
                Hit::FadeIn | Hit::FadeOut => "CP Editor: fade",
                _ => "CP Editor: gain",
            })],
            Drag::Hand { .. } | Drag::HScroll { .. } | Drag::VScroll { .. } => Vec::new(),
        }
    }

    // -----------------------------------------------------------------------
    // Les touches et les transformations
    // -----------------------------------------------------------------------

    fn commit_if(&self, k: usize, label: &'static str) -> Vec<Act> {
        if k > 0 {
            vec![Act::Commit(label)]
        } else {
            Vec::new()
        }
    }

    /// Cale les notes sur la grille (Q, la palette, le bouton de Time : le
    /// meme geste).
    pub fn quantize(&mut self) -> Vec<Act> {
        if self.grid <= 0.0 {
            return Vec::new();
        }
        self.apply_time(TimeOp::Quantize)
    }

    pub fn transform(&mut self, id: u32) -> Vec<Act> {
        match id {
            40..=47 => {
                cp_palette::set_setting(id, &mut self.strength, &mut self.swing);
                return Vec::new();
            }
            60 => return vec![Act::OpenReaper],
            61 => {
                self.step_input = !self.step_input;
                self.step = None;
                return vec![Act::StepListen(self.step_input)];
            }
            _ => {}
        }
        self.dirty = true;
        let seed = self.seed_bump();
        let mut md = match &mut self.clip {
            Clip::Midi(m) => std::mem::take(m),
            _ => return Vec::new(),
        };
        let (k, label) = self.op_on(id, &mut md, seed);
        if let Clip::Midi(m) = &mut self.clip {
            *m = md;
        }
        self.commit_if(k, label)
    }

    /// L'operation `id` de la palette sur des notes (les vraies, ou une
    /// copie pour l'apercu) : (combien de notes, le nom du pas
    /// d'annulation ; vide : rien a ecrire).
    pub(crate) fn op_on(&self, id: u32, md: &mut Midi, seed: u64) -> (usize, &'static str) {
        if (100..=107).contains(&id) {
            return (self.bend_op(id, md), "CP Editor: bend");
        }
        cp_palette::apply(id, &mut md.roll, &self.pal_ctx(), seed)
    }

    /// Les bends de la palette sur les notes choisies : `id` 100..=106 une
    /// courbe, 107 l'enleve. Rend combien de notes ont change.
    fn bend_op(&self, id: u32, md: &mut Midi) -> usize {
        let ids: Vec<u64> = md
            .roll
            .notes
            .iter()
            .filter(|n| n.sel)
            .map(|n| n.id)
            .collect();
        let mut k = 0;
        for nid in ids {
            let Some(n) = md.roll.get(nid).copied() else {
                continue;
            };
            let had = !md.expr.curve(&n).is_empty();
            if id == 107 && !had {
                continue;
            }
            let pts = if id == 107 {
                Vec::new()
            } else {
                palette::bend_curve(id, n.len, self.bpm)
            };
            let n = own_expression(md, n);
            md.expr.set_bend(&n, &pts);
            k += 1;
        }
        k
    }

    /// Les poignees du bend sous la souris : celles de la note retenue et
    /// des notes choisies.
    fn bend_hit(&self, x: f32, y: f32) -> Option<Hit> {
        let m = self.midi()?;
        let l = self.lay;
        if y < l.gy || y >= l.gy + l.gh || x < l.sx {
            return None;
        }
        let r = 7.0 * self.scale;
        let cands = self
            .bend_note
            .into_iter()
            .chain(m.roll.notes.iter().filter(|n| n.sel).take(64).map(|n| n.id));
        for id in cands {
            let Some(n) = m.roll.get(id) else { continue };
            let Some((foot, peak)) = self.bend_points(n) else {
                continue;
            };
            if (peak.0 - x).hypot(peak.1 - y) <= r {
                return Some(Hit::BendPeak(id));
            }
            if foot.is_some_and(|f| (f.0 - x).hypot(f.1 - y) <= r) {
                return Some(Hit::BendFoot(id));
            }
        }
        None
    }

    /// Les poignees du bend d'une note a l'ecran : (pied, sommet).
    pub(crate) fn bend_points(&self, n: &Note) -> Option<palette::Handles<f32>> {
        let m = self.midi()?;
        let c = m.expr.curve(n);
        let (foot, peak) = palette::bend_handles(&c)?;
        let (_, y, _, h) = self.note_rect(n)?;
        let yc = y + h * 0.5;
        let at = |(q, v): (f64, f32)| (self.x_of(q), yc - v * self.lay.rh);
        Some((foot.map(at), at(peak)))
    }

    /// Les poignees se montrent sur la note survolee qui a un bend, et le
    /// restent tant que la souris va vers elles.
    fn track_bend_note(&mut self, h: Hit, x: f32, y: f32) {
        let keep = match h {
            Hit::Note { id, .. } => self
                .midi()
                .and_then(|m| m.roll.get(id))
                .and_then(|n| self.bend_points(n))
                .map(|_| id),
            Hit::BendPeak(id) | Hit::BendFoot(id) => Some(id),
            _ => self.bend_note.filter(|&id| {
                let Some(n) = self.midi().and_then(|m| m.roll.get(id)) else {
                    return false;
                };
                let (Some(r), Some((foot, peak))) = (self.note_rect(n), self.bend_points(n)) else {
                    return false;
                };
                let pad = 18.0 * self.scale;
                let mut x0 = r.0.min(peak.0);
                let mut x1 = (r.0 + r.2).max(peak.0);
                let mut y0 = r.1.min(peak.1);
                let mut y1 = (r.1 + r.3).max(peak.1);
                if let Some(f) = foot {
                    x0 = x0.min(f.0);
                    x1 = x1.max(f.0);
                    y0 = y0.min(f.1);
                    y1 = y1.max(f.1);
                }
                x >= x0 - pad && x <= x1 + pad && y >= y0 - pad && y <= y1 + pad
            }),
        };
        if keep != self.bend_note {
            self.bend_note = keep;
            self.dirty = true;
        }
    }

    /// Saisir une poignee : le geste commence (Alt : le bend s'en va).
    fn down_bend(&mut self, id: u64, peak: bool, x: f32, y: f32, m: Mods) -> Vec<Act> {
        let Some(md) = self.midi_mut() else {
            return Vec::new();
        };
        let Some(n) = md.roll.get(id).copied() else {
            return Vec::new();
        };
        let n = own_expression(md, n);
        if m.alt {
            md.expr.set_bend(&n, &[]);
            self.bend_note = None;
            return vec![Act::Commit("CP Editor: remove bend")];
        }
        let c = md.expr.curve(&n);
        let Some((foot, top)) = palette::bend_handles(&c) else {
            return Vec::new();
        };
        let rel = |(q, v): (f64, f32)| (q - n.qn0, v);
        self.drag = Some(Drag::Bend {
            id,
            peak,
            x0: x,
            y0: y,
            orig: palette::rel_curve(&n, &c),
            foot: foot.map(rel),
            top: rel(top),
            moved: false,
        });
        self.bend_note = Some(id);
        Vec::new()
    }

    /// Le geste sur une poignee : le sommet monte ou descend (cale au quart
    /// de ton, Maj : libre) et avance ou recule ; le pied deplace tout le
    /// bend dans la note.
    #[allow(clippy::too_many_arguments)]
    fn bend_drag(
        &mut self,
        id: u64,
        peak: bool,
        dx: f32,
        dy: f32,
        orig: &[(f64, f32)],
        foot: Option<(f64, f32)>,
        top: (f64, f32),
        free: bool,
    ) {
        let (rh, ppq) = (self.lay.rh.max(1.0), self.lay.ppq.max(1e-3));
        let Some(md) = self.midi_mut() else { return };
        let Some(n) = md.roll.get(id).copied() else {
            return;
        };
        let len = n.len.max(1.0 / 64.0);
        let range = md.expr.range(n.chan);
        let dq = (dx / ppq) as f64;
        let edge = 1.0 / 128.0;
        let pts: Vec<(f64, f32)> = if peak {
            let (tp, vp) = top;
            let tf = foot.map_or(tp, |f| f.0);
            let mut nv = vp - dy / rh;
            if !free {
                nv = (nv * 2.0).round() / 2.0;
            }
            let nv = nv.clamp(-range, range);
            let kf = if vp.abs() > 1e-3 { nv / vp } else { 1.0 };
            let ntp = (tp + dq).clamp((tf + edge).min(len - edge), len - edge);
            orig.iter()
                .map(|&(t, v)| {
                    let t2 = if t <= tf + 1e-9 {
                        t
                    } else if t <= tp + 1e-9 && tp > tf + 1e-9 {
                        tf + (t - tf) * (ntp - tf) / (tp - tf)
                    } else if t > tp {
                        (t + (ntp - tp)).min(len - 1e-3)
                    } else {
                        t
                    };
                    (t2, v * kf)
                })
                .collect()
        } else {
            let moving = |t: f64| t > 1e-9;
            let lo = orig
                .iter()
                .filter(|p| moving(p.0))
                .map(|p| p.0)
                .fold(f64::MAX, f64::min);
            let hi = orig
                .iter()
                .filter(|p| moving(p.0))
                .map(|p| p.0)
                .fold(f64::MIN, f64::max);
            if lo > hi {
                return;
            }
            let dq = dq.clamp(-lo + 1e-3, len - 1e-3 - hi);
            orig.iter()
                .map(|&(t, v)| if moving(t) { (t + dq, v) } else { (t, v) })
                .collect()
        };
        md.expr.set_bend(&n, &pts);
        let shown = if peak {
            pts.iter()
                .map(|p| p.1)
                .fold(0.0f32, |a, b| if b.abs() > a.abs() { b } else { a })
        } else {
            top.1
        };
        self.status = format!("Bend {}", bend_label(shown));
        self.dirty = true;
    }

    /// La saisie pas a pas : chaque note jouee sur un clavier MIDI se pose
    /// au curseur d'edition, longue d'un pas de grille, et le curseur avance
    /// d'autant ; des notes jouees ensemble (60 ms) font un accord. Rien
    /// pendant la lecture. `ev` : (statut, note, velocite) en octets.
    pub fn step_notes(&mut self, ev: &[u32]) -> Vec<Act> {
        self.step_notes_at(ev, std::time::Instant::now())
    }

    /// `step_notes`, a l'heure `now` (les essais).
    pub fn step_notes_at(&mut self, ev: &[u32], now: std::time::Instant) -> Vec<Act> {
        if !self.step_input || self.playing || ev.is_empty() {
            return Vec::new();
        }
        let len = if self.grid > 0.0 {
            self.grid
        } else {
            self.last_len.max(1.0 / 64.0)
        };
        let mut out = Vec::new();
        let mut n = 0;
        for &e in ev {
            let (st, p, v) = (e & 0xFF, (e >> 8 & 0x7F) as i32, (e >> 16 & 0x7F) as i32);
            if st & 0xF0 != 0x90 || v == 0 {
                continue;
            }
            let chord = self
                .step
                .filter(|s| now.duration_since(s.2) < std::time::Duration::from_millis(60));
            let (q, len) = match chord {
                Some((q, l, _)) => (q, l),
                None => (self.edit_cursor.unwrap_or(0.0).max(0.0), len),
            };
            let chan = self.last_chan;
            let p = self.written(p);
            let Some(md) = self.midi_mut() else {
                return Vec::new();
            };
            // La meme note deja la : on la garde (pas de doublon), mais le
            // pas compte : le curseur avance quand meme.
            let dup = md
                .roll
                .notes
                .iter()
                .find(|x| x.pitch == p && (x.qn0 - q).abs() < EPS)
                .map(|x| x.id);
            let id = match dup {
                Some(id) => id,
                None => {
                    n += 1;
                    md.roll.insert(q, len, p, chan, v)
                }
            };
            if chord.is_none() {
                md.roll.select_only(id);
                out.push(Act::Seek(q + len));
                self.edit_cursor = Some(q + len);
                // La fenetre d'un accord part de sa premiere note (elle ne
                // s'allonge pas a chaque note : un trait rapide n'est pas un
                // accord).
                self.step = Some((q, len, now));
            } else {
                md.roll.add_sel(id);
            }
            self.last_vel = v;
        }
        if n > 0 {
            self.dirty = true;
            out.insert(0, Act::Commit("CP Editor: step input"));
        }
        out
    }

    /// Un nouveau tirage pour un generateur.
    fn seed_bump(&mut self) -> u64 {
        self.gen_seed = self.gen_seed.wrapping_add(1);
        self.gen_seed
    }

    pub fn set_grid(&mut self, g: f64) {
        self.grid = g;
        self.dirty = true;
    }

    /// La gamme du clip. Une case la garde (FEEL et MAKE la suivent) :
    /// l'appelant l'ecrit ensuite.
    pub fn set_scale(&mut self, s: Option<Scale>) {
        self.dirty = true;
        if let Some(m) = self.midi_mut() {
            m.roll.scale = s;
        }
    }

    pub fn scale_of(&self) -> Option<Scale> {
        self.midi().and_then(|m| m.roll.scale)
    }

    /// Aller de note en note (Alt + fleches), et l'entendre.
    fn walk(&mut self, k: u32, extend: bool) -> Vec<Act> {
        let Some(md) = self.midi_mut() else {
            return Vec::new();
        };
        let notes = &md.roll.notes;
        if notes.is_empty() {
            return Vec::new();
        }
        let cur = notes.iter().position(|n| n.sel).unwrap_or(0);
        let c = notes[cur];
        let next = match k {
            vk::RIGHT => (cur + 1).min(notes.len() - 1),
            vk::LEFT => cur.saturating_sub(1),
            // Haut / bas : la note la plus proche au-dessus / au-dessous,
            // au meme moment d'abord.
            _ => {
                let up = k == vk::UP;
                notes
                    .iter()
                    .enumerate()
                    .filter(|(_, n)| {
                        if up {
                            n.pitch > c.pitch
                        } else {
                            n.pitch < c.pitch
                        }
                    })
                    .min_by(|a, b| {
                        (a.1.qn0 - c.qn0)
                            .abs()
                            .total_cmp(&(b.1.qn0 - c.qn0).abs())
                            .then(
                                (a.1.pitch - c.pitch)
                                    .abs()
                                    .cmp(&(b.1.pitch - c.pitch).abs()),
                            )
                    })
                    .map_or(cur, |(i, _)| i)
            }
        };
        let id = notes[next].id;
        let p = notes[next].pitch;
        let q = notes[next].qn0;
        if extend {
            md.roll.add_sel(id);
        } else {
            md.roll.select_only(id);
        }
        // La note reste a l'ecran.
        let v = self.view_qn();
        if q < self.scroll || q > self.scroll + v * 0.9 {
            self.scroll = (q - v * 0.2).max(0.0);
        }
        self.dirty = true;
        self.audition(p, false)
    }

    fn key(&mut self, k: u32, m: Mods) -> Vec<Act> {
        self.dirty = true;
        if k == vk::ESCAPE && self.pan.help {
            self.pan.help = false;
            self.mark();
            return Vec::new();
        }
        if k == vk::ESCAPE && self.palette.is_some() {
            self.close_palette();
            return Vec::new();
        }
        if k == vk::ESCAPE && self.pan.armed && self.make_on() {
            // L'apercu s'en va, rien n'est ecrit.
            self.pan.armed = false;
            return Vec::new();
        }
        match k {
            vk::SPACE => return vec![Act::Play],
            0x5A if m.ctrl && m.shift => return vec![Act::Redo],
            0x5A if m.ctrl => return vec![Act::Undo],
            0x59 if m.ctrl => return vec![Act::Redo],
            vk::HOME => {
                if m.shift {
                    self.fit_loop();
                } else {
                    self.fit();
                }
                return Vec::new();
            }
            0x46 if !m.ctrl => {
                self.follow = !self.follow;
                return Vec::new();
            }
            _ => {}
        }
        if self.midi().is_none() {
            return Vec::new();
        }
        if m.alt && matches!(k, vk::LEFT | vk::RIGHT | vk::UP | vk::DOWN) {
            return self.walk(k, m.shift);
        }
        let (g, bar) = (self.grid, self.bar_qn());
        if k == 0x56 && m.ctrl {
            let n = self.paste_at(self.cursor());
            return self.commit_if(n, "CP Editor: paste");
        }
        let Some(md) = self.midi_mut() else {
            return Vec::new();
        };
        let r = &mut md.roll;
        let (n, label): (usize, &'static str) = match k {
            vk::ESCAPE => {
                r.clear_sel();
                self.range = None;
                return Vec::new();
            }
            vk::DELETE | vk::BACK => (r.delete_sel(), "CP Editor: delete notes"),
            0x41 if m.ctrl => {
                r.select_all();
                return Vec::new();
            }
            0x43 if m.ctrl => {
                r.copy();
                return Vec::new();
            }
            0x58 if m.ctrl => (r.cut(), "CP Editor: cut"),
            0x44 if m.ctrl => {
                let d = r.dup_offset(bar, g);
                (r.duplicate(d, 0), "CP Editor: duplicate")
            }
            0x51 if !m.ctrl => return self.quantize(),
            vk::UP | vk::DOWN => {
                let dir = if k == vk::UP { 1 } else { -1 };
                let n = if m.ctrl {
                    r.transpose_scale(dir)
                } else if m.shift {
                    r.transpose(12 * dir)
                } else {
                    r.transpose(dir)
                };
                let p = r.notes.iter().find(|x| x.sel).map(|x| x.pitch);
                let mut v = self.commit_if(n, "CP Editor: transpose");
                if let Some(p) = p {
                    v.extend(self.audition(p, false));
                }
                return v;
            }
            vk::LEFT | vk::RIGHT => {
                let dir = if k == vk::RIGHT { 1.0 } else { -1.0 };
                (r.nudge(g * dir), "CP Editor: nudge")
            }
            _ => return Vec::new(),
        };
        self.commit_if(n, label)
    }

    /// Les touches que la fenetre garde (les autres vont a REAPER).
    pub fn wants_key(&self, k: u32, m: Mods) -> bool {
        let midi = self.midi().is_some();
        match k {
            vk::SPACE | vk::HOME => true,
            vk::ESCAPE if self.pan.help => true,
            0x5A | 0x59 if m.ctrl => true,
            0x46 if !m.ctrl => true,
            vk::ESCAPE | vk::DELETE | vk::BACK => midi,
            0x41 | 0x43 | 0x58 | 0x56 | 0x44 if m.ctrl => midi,
            0x51 if !m.ctrl => midi,
            vk::UP | vk::DOWN | vk::LEFT | vk::RIGHT => midi,
            _ => false,
        }
    }

    // -----------------------------------------------------------------------
    // Les actions de l'editeur MIDI de REAPER (ses raccourcis, tels quels)
    // -----------------------------------------------------------------------

    /// Une action de la section « MIDI Editor » de REAPER (son numero), ou
    /// rien si l'editeur ne la connait pas.
    pub fn command(&mut self, cmd: u32) -> Option<Vec<Act>> {
        self.dirty = true;
        // Le transport et la vue, sans item aussi.
        let main = |c: u32| Some(vec![Act::Main(c)]);
        match cmd {
            // Lecture/arret : la case ouverte, sinon le transport.
            40016 => return Some(vec![Act::Play]),
            1140 => return main(1007),   // lecture
            1142 => return main(1016),   // arret
            40017 => return main(40073), // lecture/pause
            1141 => return main(1008),   // pause
            1139 => return main(1068),   // boucle
            1005 => return main(40026),  // enregistrer le projet
            40420 => return main(40605), // la liste des actions
            40013 => return Some(vec![Act::Undo]),
            40014 => return Some(vec![Act::Redo]),
            2 => return Some(vec![Act::Close]),
            40041 => {
                self.hear = !self.hear;
                return Some(if self.hear {
                    Vec::new()
                } else {
                    vec![Act::AuditionOff]
                });
            }
            40750 => {
                self.follow = !self.follow;
                return Some(Vec::new());
            }
            1014 => {
                self.snap = !self.snap;
                return Some(Vec::new());
            }
            1012 | 1011 => {
                let x = self.lay.sx + self.lay.sw * 0.5;
                let q = self.qn_of(x);
                let k = if cmd == 1012 { 1.25 } else { 0.8 };
                self.zoom_at(self.zoom * k, q, x);
                return Some(Vec::new());
            }
            40111 | 40112 => {
                let l = self.lay;
                let y = l.gy + l.gh * 0.5;
                let before = (y - l.gy + self.vscroll) / l.rh.max(1.0);
                let k = if cmd == 40111 { 1.15 } else { 1.0 / 1.15 };
                let rh = (l.rh * k).clamp(ROW_MIN * self.scale, ROW_MAX * self.scale);
                self.row_h = rh / self.scale;
                self.lay.rh = rh;
                self.lay.content_h = self.rows.len() as f32 * rh;
                self.vscroll = (before * rh - (y - l.gy)).clamp(0.0, self.max_vscroll());
                return Some(Vec::new());
            }
            40138 | 40139 => {
                let d = self.lay.rh * 4.0 * if cmd == 40138 { -1.0 } else { 1.0 };
                self.vscroll = (self.vscroll + d).clamp(0.0, self.max_vscroll());
                return Some(Vec::new());
            }
            40140 | 40141 => {
                let d = self.view_qn() * 0.2 * if cmd == 40140 { -1.0 } else { 1.0 };
                self.scroll = (self.scroll + d).max(0.0);
                return Some(Vec::new());
            }
            40466 => {
                self.fit();
                return Some(Vec::new());
            }
            _ => {}
        }
        if let Some(g) = grid_of(cmd) {
            self.set_grid(g);
            return Some(Vec::new());
        }
        let (g, bar) = (self.grid.max(1.0 / 64.0), self.bar_qn());
        let cursor = self.playhead.unwrap_or(0.0);
        let span = self.span();
        let px = 1.0 / self.lay.ppq.max(1e-3) as f64;
        let (mx, my) = (self.mouse.0, self.mouse.1);
        let mouse_q = self.qn_of(mx);
        let mouse_p = self.pitch_at(my);
        // La vue et le curseur.
        match cmd {
            40036 | 40037 => {
                let (a, b) = span?;
                let q = if cmd == 40036 { a } else { b };
                let v = self.view_qn();
                if q < self.scroll || q > self.scroll + v {
                    self.scroll = (q - v * 0.05).max(0.0);
                }
                return Some(vec![Act::Seek(q)]);
            }
            40151 | 40150 => {
                let v = self.view_qn();
                self.scroll = (cursor - v * 0.3).max(0.0);
                return Some(Vec::new());
            }
            40047 | 40048 => {
                let q = (cursor / g).round() * g + if cmd == 40048 { g } else { -g };
                return Some(vec![Act::Seek(q.max(0.0))]);
            }
            40682 | 40683 => {
                let q = (cursor / bar).floor() * bar + if cmd == 40682 { bar } else { -bar };
                return Some(vec![Act::Seek(q.max(0.0))]);
            }
            40684 => return Some(vec![Act::Seek((cursor / bar).floor() * bar)]),
            40185 | 40186 => {
                let d = if cmd == 40186 { px } else { -px };
                return Some(vec![Act::Seek((cursor + d).max(0.0))]);
            }
            40451 => return Some(vec![Act::Seek(((cursor / bar).floor() + 1.0) * bar)]),
            40725 => {
                self.fit_selection();
                return Some(Vec::new());
            }
            _ => {}
        }
        self.midi()?;
        if matches!(cmd, 40413 | 40414) {
            let k = if cmd == 40413 { vk::RIGHT } else { vk::LEFT };
            return Some(self.walk(k, false));
        }
        if matches!(cmd, 40440 | 40639 | 40872 | 40873) {
            let m = self.midi()?;
            let sel = m.roll.notes.iter().filter(|n| n.sel);
            let q = if matches!(cmd, 40440 | 40872) {
                sel.map(|n| n.qn0).fold(f64::INFINITY, f64::min)
            } else {
                sel.map(|n| n.end()).fold(f64::NEG_INFINITY, f64::max)
            };
            return Some(if q.is_finite() {
                vec![Act::Seek(q)]
            } else {
                Vec::new()
            });
        }
        if matches!(cmd, 40011 | 40429 | 40889 | 40890) {
            let n = self.paste_at(self.cursor());
            return Some(self.commit_if(n, "CP Editor: paste"));
        }
        let mouse_p = self.written(mouse_p);
        let (strength, swing) = (self.strength, self.swing);
        let last = (self.last_chan, self.last_vel, self.last_len);
        let range = self.range;
        let (grid_raw, snap_on) = (self.grid, self.snap);
        let md = self.midi_mut()?;
        let r = &mut md.roll;
        let (n, label): (usize, &'static str) = match cmd {
            40667 | 40002 => (r.delete_sel(), "CP Editor: delete notes"),
            40006 | 40003 => {
                r.select_all();
                (0, "")
            }
            40214 => {
                r.clear_sel();
                (0, "")
            }
            40501 => {
                r.invert_sel();
                (0, "")
            }
            41140 | 41723 => {
                r.select_measure(cursor, bar);
                (0, "")
            }
            40746 | 40877 | 40875 | 40876 => {
                if let Some((a, b)) = range {
                    r.select_in(a, b, false);
                }
                (0, "")
            }
            40010 | 40733 | 40731 => {
                r.copy();
                (0, "")
            }
            40012 | 40734 | 40732 => (r.cut(), "CP Editor: cut"),
            40882 | 40883 | 40886 | 40887 | 40888 => {
                let d = r.dup_offset(bar, g);
                (r.duplicate(d, 0), "CP Editor: duplicate")
            }
            40884 => (r.duplicate(0.0, 12), "CP Editor: duplicate"),
            40885 => (r.duplicate(0.0, -12), "CP Editor: duplicate"),
            // Avec une gamme, REAPER reste dans la gamme ; « ignoring
            // scale/key » non.
            40177 => (r.transpose_scale(1), "CP Editor: transpose"),
            40178 => (r.transpose_scale(-1), "CP Editor: transpose"),
            41026 => (r.transpose(1), "CP Editor: transpose"),
            41027 => (r.transpose(-1), "CP Editor: transpose"),
            40179 => (r.transpose(12), "CP Editor: transpose"),
            40180 => (r.transpose(-12), "CP Editor: transpose"),
            40183 => (r.nudge(-g), "CP Editor: nudge"),
            40184 => (r.nudge(g), "CP Editor: nudge"),
            40181 => (r.nudge(-px), "CP Editor: nudge"),
            40182 => (r.nudge(px), "CP Editor: nudge"),
            40446 => (lengthen(r, g), "CP Editor: length"),
            40447 => (lengthen(r, -g), "CP Editor: length"),
            40444 => (lengthen(r, px), "CP Editor: length"),
            40445 => (lengthen(r, -px), "CP Editor: length"),
            40773 => (r.scale_len(2.0), "CP Editor: length"),
            40774 => (r.scale_len(0.5), "CP Editor: length"),
            40633 => (r.set_len(grid_raw.max(MIN_LEN)), "CP Editor: length"),
            40462 => (r.vel_add(1), "CP Editor: velocity"),
            40463 => (r.vel_add(10), "CP Editor: velocity"),
            40464 => (r.vel_add(-1), "CP Editor: velocity"),
            40465 => (r.vel_add(-10), "CP Editor: velocity"),
            40055 => (r.mute_sel(None), "CP Editor: mute"),
            40057 => (r.mute_sel(Some(true)), "CP Editor: mute"),
            40058 => (r.mute_sel(Some(false)), "CP Editor: unmute"),
            40046 => (r.split_at(cursor), "CP Editor: split"),
            40052 => (r.split_at(mouse_q), "CP Editor: split"),
            40641 => (r.split_grid(g), "CP Editor: split"),
            40456 => (r.glue(), "CP Editor: join notes"),
            40765 | 40766 => (r.legato(), "CP Editor: legato"),
            40905..=40908 => (r.invert_pitch(), "CP Editor: invert"),
            40019 | 40902 | 40904 => (r.reverse(), "CP Editor: reverse"),
            40469 | 40729 | 40728 | 40406 | 40727 | 41768 | 40009 => {
                (r.quantize(g, strength, swing), "CP Editor: quantize")
            }
            41769..=41773 => {
                let q = [1.0 / 16.0, 0.125, 0.25, 0.5, 1.0][(cmd - 41769) as usize];
                (r.quantize(q, strength, swing), "CP Editor: quantize")
            }
            40457 => (r.humanize(2, g * 0.12, 10), "CP Editor: humanize"),
            40790 | 40791 => {
                let mut k = 0;
                for n in r.notes.iter_mut().filter(|n| n.sel) {
                    let end = n.end();
                    if cmd == 40790 && cursor < end - MIN_LEN {
                        n.qn0 = cursor.max(0.0);
                        n.len = end - n.qn0;
                        k += 1;
                    } else if cmd == 40791 && cursor > n.qn0 + MIN_LEN {
                        n.len = cursor - n.qn0;
                        k += 1;
                    }
                }
                r.sort();
                (k, "CP Editor: trim")
            }
            40051 | 1000 | 40001 => {
                let (q, p) = if cmd == 40001 {
                    (mouse_q, mouse_p)
                } else {
                    let p = r.notes.iter().find(|n| n.sel).map_or(60, |n| n.pitch);
                    (cursor, p)
                };
                let q0 = if snap_on { (q / g).floor() * g } else { q };
                let id = r.insert(q0.max(0.0), last.2.max(MIN_LEN), p, last.0, last.1);
                r.select_only(id);
                (1, "CP Editor: insert note")
            }
            40754 => {
                let Some((a, b)) = range else {
                    return Some(Vec::new());
                };
                let (s0, s1) = r
                    .notes
                    .iter()
                    .filter(|n| n.sel)
                    .fold((f64::INFINITY, f64::NEG_INFINITY), |(x, y), n| {
                        (x.min(n.qn0), y.max(n.end()))
                    });
                if s1 > s0 {
                    let k = (b - a) / (s1 - s0);
                    r.nudge(a - s0);
                    r.stretch_sel(a, k);
                    (1, "CP Editor: fit to time selection")
                } else {
                    (0, "")
                }
            }
            _ => return None,
        };
        let audit = matches!(cmd, 40177 | 40178 | 41026 | 41027 | 40179 | 40180);
        let p = r.notes.iter().find(|x| x.sel).map(|x| x.pitch);
        let mut v = self.commit_if(n, label);
        if audit {
            // La transposition s'entend, et la selection reste a l'ecran.
            self.reveal(Some(true));
            if let Some(p) = p {
                v.extend(self.audition(p, false));
            }
        }
        Some(v)
    }

    /// Ce que veut dire une action personnalisee ou un script (par son nom).
    pub fn named_cmd(&mut self, n: keys::Named) -> Vec<Act> {
        self.dirty = true;
        let (g, bar) = (self.grid.max(1.0 / 64.0), self.bar_qn());
        let (mx, my) = (self.mouse.0, self.mouse.1);
        match n {
            keys::Named::Fit => {
                self.fit();
                Vec::new()
            }
            keys::Named::PlayFromItemStart => match self.span() {
                Some((a, _)) => vec![Act::Seek(a), Act::Main(1007)],
                None => Vec::new(),
            },
            keys::Named::Duplicate => {
                let Some(md) = self.midi_mut() else {
                    return Vec::new();
                };
                let d = md.roll.dup_offset(bar, g);
                let k = md.roll.duplicate(d, 0);
                self.commit_if(k, "CP Editor: duplicate")
            }
            keys::Named::DeleteUnderMouse => {
                let Some((id, _)) = self.note_at(mx, my) else {
                    return Vec::new();
                };
                let Some(md) = self.midi_mut() else {
                    return Vec::new();
                };
                let k = md.roll.delete(id) as usize;
                self.commit_if(k, "CP Editor: delete note")
            }
            keys::Named::Split => {
                // La note sous la souris, a la souris ; sinon les choisies au
                // curseur.
                let mut q = self.qn_of(mx);
                let under = self.note_at(mx, my).map(|x| x.0);
                if let Some(n) = under.and_then(|id| self.midi()?.roll.get(id)) {
                    // La souris montre une place dans ce qu'on entend.
                    q = n.qn0 + (q - self.played(n).qn0) / self.gate();
                }
                let cursor = self.playhead.unwrap_or(0.0);
                let Some(md) = self.midi_mut() else {
                    return Vec::new();
                };
                let k = match under {
                    Some(id) => {
                        md.roll.select_only(id);
                        md.roll.split_at(q)
                    }
                    None => md.roll.split_at(cursor),
                };
                self.commit_if(k, "CP Editor: split")
            }
        }
    }

    /// Cadre la selection (REAPER : « zoom to selected notes »).
    fn fit_selection(&mut self) {
        let Some(m) = self.midi() else { return };
        let sel: Vec<&Note> = m.roll.notes.iter().filter(|n| n.sel).collect();
        if sel.is_empty() {
            self.fit();
            return;
        }
        let a = sel.iter().map(|n| n.qn0).fold(f64::INFINITY, f64::min);
        let b = sel
            .iter()
            .map(|n| n.end())
            .fold(f64::NEG_INFINITY, f64::max);
        let (lo, hi) = self.note_span(true).unwrap_or((60, 60));
        let w = self.lay.sw.max(100.0);
        let len = (b - a).max(0.25);
        self.zoom = ((w / self.scale.max(0.5)) / (len as f32 * 1.1)).clamp(ZOOM_MIN, ZOOM_MAX);
        self.lay.ppq = self.zoom * self.scale;
        self.scroll = (a - len * 0.05).max(0.0);
        self.frame_rows(lo, hi);
    }

    // -----------------------------------------------------------------------
    // Les infobulles
    // -----------------------------------------------------------------------

    pub fn label(&self, h: Hit) -> Option<String> {
        Some(match h {
            Hit::Note { id, .. } => {
                let n = self.played(self.midi()?.roll.get(id)?);
                format!(
                    "{} \u{00b7} channel {} \u{00b7} velocity {}",
                    self.row_name(n.pitch)
                        .map_or_else(|| note_name(n.pitch), str::to_string),
                    n.chan + 1,
                    n.vel
                )
            }
            Hit::Key(p) => {
                let out = self
                    .scale_of()
                    .is_some_and(|s| !s.contains(p));
                let name = match self.row_name(p) {
                    Some(n) => format!("{n} \u{00b7} {}", note_name(p)),
                    None => note_name(p),
                };
                format!(
                    "{}{}\nClick: select the row \u{00b7} right click: hear it",
                    name,
                    if out { " \u{00b7} out of scale" } else { "" }
                )
            }
            Hit::Vel(id) if self.chance_lane() => {
                let m = self.midi()?;
                let n = m.roll.get(id)?;
                format!("Chance {} %", m.prob(n))
            }
            Hit::Vel(id) => {
                let n = self.played(self.midi()?.roll.get(id)?);
                format!("Velocity {}", n.vel)
            }
            Hit::LaneMode => if self.chance_lane() {
                "Chance: how often each note plays (click: velocity)"
            } else {
                "Velocity (click: chance, how often each note plays)"
            }
            .into(),
            Hit::Pan(b) => return self.pan_label(b),
            Hit::ClipName => "The clip: its name, length, loop".into(),
            Hit::Play => if self.playing { "Stop (Space)" } else { "Play (Space)" }.into(),
            Hit::Eye => "What you see: colours, rows, lane, help".into(),
            Hit::CellLoopEnd => "Loop end \u{00b7} drag (Shift: on the grid) \u{00b7} double-click: the whole clip".into(),
            Hit::CellLoopBody => "Drag: move the loop (Shift: on the grid)".into(),
            Hit::CellLoop => "Loop start \u{00b7} drag: the first pass plays the whole clip, then the loop repeats from here (Shift: on the grid) \u{00b7} double-click: the whole clip".into(),
            Hit::Snap => format!(
                "Snap to grid ({}) \u{00b7} Shift while dragging: without",
                if self.snap { "on" } else { "off" }
            ),
            Hit::GridMenu => "Grid".into(),
            Hit::ScaleMenu => "Key and scale (out-of-scale rows are tinted)".into(),
            Hit::PalCat(k) => self.palette.as_ref()?.cat_at(k)?.label().into(),
            Hit::PalOp(id) => self.palette_ops().into_iter().find(|o| o.id == id)?.label,
            Hit::BendPeak(_) => {
                "Drag: how far and how fast it bends (Shift: free) \u{00b7} Alt+click: remove".into()
            }
            Hit::BendFoot(_) => "Drag: when the bend starts \u{00b7} Alt+click: remove".into(),
            Hit::DockHandle => cp_ui::handle::HANDLE_TIP.into(),
            Hit::Follow => "Follow playback (F)".into(),
            Hit::Ruler => "Click: edit cursor \u{00b7} drag: time selection\nShift+click: select the notes in it \u{00b7} Alt+click: clear".into(),
            Hit::Grid => "Click: new note \u{00b7} drag: its length".into(),
            Hit::EdgeL | Hit::EdgeR => "Trim (Shift: no snap)".into(),
            Hit::FadeIn => "Fade in \u{00b7} Alt+click: remove".into(),
            Hit::FadeOut => "Fade out \u{00b7} Alt+click: remove".into(),
            Hit::Gain => {
                let a = self.audio()?;
                format!("Gain {:+.1} dB (Shift: fine) \u{00b7} double-click: 0 dB", a.gain_db)
            }
            Hit::Reverse => "Play it backwards".into(),
            Hit::Normalize => "As loud as it can be: peaks at 0 dB".into(),
            Hit::Wave if self.audio().is_some_and(|a| a.cell.is_some()) => {
                "Drag: move the loop (Shift: no snap)".into()
            }
            Hit::LoopToggle => {
                let on = match &self.clip {
                    Clip::Audio(a) => a.cell.as_ref().is_some_and(|c| c.looped),
                    _ => !self.info.as_ref().is_some_and(|i| i.once),
                };
                if on { "Loops (click: play once)" } else { "Plays once (click: loop)" }.into()
            }
            Hit::LenChip => "Clip length \u{00b7} wheel: a bar more or less".into(),
            Hit::CellEnd => "Clip end \u{00b7} drag: its length in bars (Shift: on the grid)".into(),
            Hit::LenHalf => "Half the length".into(),
            Hit::LenDouble if self.midi().is_some() => {
                "Twice the length, the notes copied if the rest is empty".into()
            }
            Hit::LenDouble => "Twice the length".into(),
            _ => return None,
        })
    }

    /// Le marquee en cours (pour le dessin) : x0, y0, x1, y1.
    pub(crate) fn marquee(&self) -> Option<(f32, f32, f32, f32)> {
        match self.drag {
            Some(Drag::Marquee {
                q0, cy0, x1, y1, ..
            }) => Some((self.x_of(q0), self.lay.gy + cy0 - self.vscroll, x1, y1)),
            _ => None,
        }
    }

    /// Les cases peintes en cours (notes et accords).
    pub(crate) fn chord_cells(&self) -> Option<&[(f64, i32)]> {
        match &self.drag {
            Some(Drag::Chords { cells, .. }) => Some(cells),
            _ => None,
        }
    }

    /// La ligne peinte en cours : (debut, hauteur) -> (fin, hauteur).
    pub(crate) fn paint(&self) -> Option<(f64, i32, f64, i32)> {
        match self.drag {
            Some(Drag::Paint { q0, p0, q1, p1 }) => Some((q0, p0, q1, p1)),
            _ => None,
        }
    }

    pub(crate) fn hscroll_hot(&self) -> bool {
        matches!(self.drag, Some(Drag::HScroll { .. }))
    }

    pub(crate) fn audio_drag_hit(&self) -> Option<Hit> {
        match self.drag {
            Some(Drag::Audio { what, .. }) => Some(what),
            _ => None,
        }
    }
}

/// Les pixels que touche un rectangle.
fn irect(r: (f32, f32, f32, f32)) -> cp_gfx::IRect {
    cp_gfx::IRect::new(
        r.0.floor() as i32,
        r.1.floor() as i32,
        r.2.ceil() as i32 + 1,
        r.3.ceil() as i32 + 1,
    )
}

/// Le curseur de souris d'un bord de la boucle, sur la regle.
fn loop_pointer(h: Hit) -> cp_ui::Pointer {
    match h {
        Hit::CellLoop => cp_ui::Pointer::TrimLeft,
        Hit::CellLoopEnd => cp_ui::Pointer::TrimRight,
        _ => cp_ui::Pointer::ItemMove,
    }
}

/// Ce que regle une poignee du clip audio.
fn audio_value(a: &Audio, h: Hit) -> f64 {
    match h {
        Hit::EdgeL => a.qn0,
        Hit::EdgeR => a.qn1,
        Hit::FadeIn => a.fade_in,
        Hit::FadeOut => a.fade_out,
        _ => a.gain_db as f64,
    }
}

/// Une note dont on change le bend : si d'autres portent la meme
/// expression (une copie, un morceau coupe), elle prend la sienne (ce
/// qu'elle porte aujourd'hui), pour ne pas changer les autres.
pub(crate) fn own_expression(md: &mut Midi, n: Note) -> Note {
    let shared = md.roll.notes.iter().any(|o| o.id != n.id && o.src == n.src);
    if !shared {
        return n;
    }
    let evs = md.expr.own(&n);
    // Un numero neuf : son id peut etre celui que les copies portent.
    let fresh = md.roll.mint();
    let mut out = n;
    if let Some(x) = md.roll.notes.iter_mut().find(|x| x.id == n.id) {
        x.src = fresh;
        x.anchor = x.qn0;
        out = *x;
    }
    md.expr.adopt(out.src, out.anchor, evs);
    out
}

/// Un bend comme la tablature l'ecrit, en tons : « ¼ », « ½ », « full »,
/// « 1½ »... (en demi-tons au-dela des valeurs simples).
pub fn bend_label(semis: f32) -> String {
    let t = semis.abs() / 2.0;
    let q = (t * 4.0).round() / 4.0;
    let sign = if semis < -1e-3 { "-" } else { "" };
    let txt = match ((q * 4.0) as i32, (t - q).abs() < 0.02) {
        (1, true) => "\u{00bc}".to_string(),
        (2, true) => "\u{00bd}".to_string(),
        (3, true) => "\u{00be}".to_string(),
        (4, true) => "full".to_string(),
        (6, true) => "1\u{00bd}".to_string(),
        (8, true) => "2".to_string(),
        _ => format!("{:.2} st", semis.abs()),
    };
    format!("{sign}{txt}")
}
