//! La vue de la Session : la grille des cases, les en-tetes, les scenes, la
//! ligne d'arret, la barre d'outils et les tranches de mixage.
//!
//! Ce crate ne connait ni Windows ni REAPER : il lit la [`Session`] (le
//! modele) et les tranches ([`Strip`], lues de REAPER par le module), dessine,
//! et traduit chaque geste en une [`Act`] que le module execute. Tout se
//! teste hors de REAPER (`tests.rs`, planches PNG).
//!
//! Aucune phrase a l'ecran : ce qui s'explique vient au survol
//! ([`View::label`]).

#![allow(clippy::too_many_arguments)]

pub mod bar;
pub mod dev;
mod draw;
pub mod ear;
pub mod route;
mod strip;
#[cfg(test)]
mod tests;

use cp_session::{CellState, Session};
use cp_ui::pop::{Out, Pop};
use cp_ui::topbar::TopBar;
use cp_ui::{Button, Ev, Mods, Theme};

pub use cp_ui::gesture::SoloHow;
pub use dev::{Dial, Ears, FxRow, KeyRow};

/// Les boutons de la barre d'outils.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Clock,
    Quant,
    /// Le decompte avant une prise.
    In,
    /// La longueur d'une prise.
    Rec,
    Overdub,
    StopAll,
    Panic,
    Capture,
    ArrangeRec,
    BackToArrange,
    /// « ... » : ce qui ne tient pas dans la barre, et la vue.
    More,
}

/// Les parties d'une tranche de mixage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// Le nom du master, a la place d'une entree.
    Title,
    Input,
    MidiOut,
    /// Un endroit vide de la tranche : un clic choisit la piste.
    Body,
    /// A droite du fader, comme la console de REAPER : l'armement et
    /// l'ecoute de l'entree.
    Arm,
    Monitor,
    Fx(usize),
    /// Le signe d'un de nos effets : plier, ouvrir ses boutons.
    FxFold(usize),
    /// Son oreille : le panneau de ce qu'il ecoute.
    FxEar(usize),
    /// Un de ses boutons (le rang de l'effet, celui du bouton).
    FxDial(usize, usize),
    /// La ligne de la piste qu'il ecoute.
    FxKey(usize),
    /// « + » : un clic ajoute un effet ; un cable lache la, un Compressor
    /// deja branche. Le vide sous lui : un clic ajoute aussi.
    FxEmpty,
    FxRest,
    /// Plus d'effets que de lignes : ouvrir la chaine.
    FxMore,
    /// Un envoi, et une ligne d'envoi vide (un clic en ajoute un ; on la
    /// glisse sur une piste : un envoi vers elle ; sur un effet : un
    /// sidechain).
    Send(usize),
    SendEmpty,
    /// Le vide sous les envois (la souris y trouve `SendEmpty`).
    SendRest,
    /// Le son du master, en petit : son image stereo (0), son spectre et sa
    /// sonie (1). Un clic ouvre Scope.
    Scope(u8),
    /// La sortie de la tranche (a droite du pan) : on la porte sur une piste
    /// (un envoi) ou sur un effet d'une autre tranche (un sidechain, ses
    /// canaux 3/4).
    Out,
    /// La ligne sous les effets, sous les envois (on la tire).
    SplitFx,
    SplitSends,
    Fader,
    Pan,
    Mute,
    Solo,
    Auto,
}

/// Ce qui est sous la souris.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Hit {
    #[default]
    None,
    /// Quelque chose du popover ouvert (le numero de son infobulle).
    Pop(u32),
    Tool(Tool),
    Header(usize),
    /// La ligne de couleur en haut d'une colonne : un clic la choisit.
    Tint(usize),
    Arm(usize),
    /// Une case : `strip` = sa bande gauche (lancer, arreter, enregistrer).
    Cell {
        col: usize,
        scene: usize,
        strip: bool,
    },
    Scene(usize),
    StopAll,
    StopCol(usize),
    /// La colonne fantome : une piste neuve.
    Ghost,
    /// La couture entre la grille et les tranches.
    Seam,
    Strip(usize, Part),
    /// La barre de defilement des colonnes.
    HScroll,
    /// Le lisere de la vue ancree (la deplacer d'un docker a l'autre).
    DockHandle,
}

/// Une tranche de mixage, lue de REAPER par le module.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Strip {
    /// Celle du master : la derniere, sous les scenes.
    pub master: bool,
    /// Le volume (gain lineaire, 1 = 0 dB).
    pub vol: f64,
    /// -1..1.
    pub pan: f64,
    pub mute: bool,
    pub solo: bool,
    /// Le mode d'automation (0 Trim/Read, 1 Read, 2 Touch, 3 Write, 4 Latch,
    /// 5 Latch Preview).
    pub auto: i32,
    /// L'entree, en court (« In 1/2 », « MIDI All »).
    pub input: String,
    /// La sortie MIDI materielle, en court (vide : aucune).
    pub midi_out: String,
    /// L'ecoute de l'entree : 0 non, 1 oui, 2 auto.
    pub monitor: i32,
    /// Les cretes (gauche, droite), 0..1.
    pub meter: [f32; 2],
    /// L'entree est-elle MIDI, et ce qui y arrive (0..1, la velocite de la
    /// derniere note, qui retombe).
    pub midi_in: bool,
    pub midi: f32,
    /// La piste est choisie dans REAPER (la tranche s'eclaire).
    pub selected: bool,
    /// Les effets.
    pub fx: Vec<FxRow>,
    /// Les envois.
    pub sends: Vec<SendRow>,
    /// Les colonnes ou son signal arrive, de pres ou de loin (envois,
    /// dossiers) : un cable de l'une d'elles vers ici tournerait en rond.
    pub feeds: Vec<usize>,
}

/// Un envoi d'une tranche.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct SendRow {
    /// La piste ou il va.
    pub name: String,
    /// Gain lineaire (1 = 0 dB).
    pub vol: f64,
    pub mute: bool,
    /// Un effet l'ecoute : sa colonne, sa rangee montree.
    pub key: Option<(usize, usize)>,
}

/// Ou un cable porte arriverait.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Land {
    /// Un effet qui ecoute ; pile sur un bouton que sa cle bouge : lui.
    Fx {
        dest: usize,
        fx: usize,
        param: Option<usize>,
    },
    /// Une case vide : un Compressor neuf, deja branche.
    New { dest: usize },
    /// Ailleurs : un envoi qu'on entend.
    Send { dest: usize },
    /// Ca tournerait en rond.
    Loop { dest: usize },
}

/// Ce qu'on colore.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paint {
    Track(usize),
    Cell { col: usize, scene: usize },
    Scene(usize),
}

/// Ce que le module doit faire.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    /// Ce qu'un popover rend : (son contexte, le resultat).
    Pop(u32, Out),
    /// Lancer, annuler, ou arreter a la frontiere (le geste de la case).
    Click {
        col: usize,
        scene: usize,
    },
    Record {
        col: usize,
        scene: usize,
    },
    StopRec(usize),
    /// Ouvrir la case dans l'editeur (une case vide recoit un clip neuf).
    Open {
        col: usize,
        scene: usize,
    },
    Erase {
        col: usize,
        scene: usize,
    },
    Move {
        from: (usize, usize),
        to: (usize, usize),
        copy: bool,
    },
    /// Une case glissee hors de la fenetre (vers l'arrangement).
    DropOut {
        col: usize,
        scene: usize,
        copy: bool,
    },
    /// Une case glissee sur la colonne fantome : une piste neuve.
    DropGhost {
        col: usize,
        scene: usize,
    },
    CellMenu {
        col: usize,
        scene: usize,
        x: f32,
        y: f32,
    },
    HeaderMenu {
        col: usize,
        x: f32,
        y: f32,
    },
    SelectTrack(usize),
    /// Ctrl+clic sur un en-tete ou une tranche : la piste entre dans la
    /// selection de REAPER, ou en sort.
    ToggleTrack(usize),
    Rename(usize),
    MoveTrack {
        from: usize,
        to: usize,
    },
    Arm {
        col: usize,
        add: bool,
    },
    Scene {
        scene: usize,
        keep: bool,
    },
    StopCol(usize),
    StopAll,
    Panic,
    Capture,
    ToggleClock,
    QuantMenu {
        x: f32,
        y: f32,
    },
    InMenu {
        x: f32,
        y: f32,
    },
    RecMenu {
        x: f32,
        y: f32,
    },
    Overdub(usize),
    /// L'overdub d'une case MIDI (elle se lance s'il le faut).
    OverdubCell {
        col: usize,
        scene: usize,
    },
    ArrangeRec,
    BackToArrange,
    Help {
        x: f32,
        y: f32,
    },
    NewTrack,
    /// Clic droit sur « + » : une piste neuve, ou un kit de batterie.
    NewMenu {
        x: f32,
        y: f32,
    },
    Select {
        col: usize,
        scene: usize,
    },
    /// Ctrl+clic : la case entre dans la selection, ou en sort ; Shift+clic
    /// : le rectangle depuis la case choisie.
    SelToggle {
        col: usize,
        scene: usize,
    },
    SelRange {
        col: usize,
        scene: usize,
    },
    /// Ctrl+C, Ctrl+V, Ctrl+D, Suppr : sur la selection.
    Copy,
    Paste,
    Duplicate,
    EraseSel,
    /// Les scenes : inserer une scene vide a cette place, dupliquer,
    /// supprimer ; le menu d'une scene (clic droit).
    InsertScene(usize),
    DuplicateScene(usize),
    DeleteScene(usize),
    SceneMenu {
        scene: usize,
        x: f32,
        y: f32,
    },
    UndoErase,
    /// Un message bref (la case n'a pas pu faire ce qu'on demandait).
    Hint(String),
    // --- les tranches
    SetVol {
        col: usize,
        vol: f64,
        done: bool,
    },
    /// Le menu du pan d'une tranche (recentrer, tout a gauche, a droite).
    PanMenu {
        col: usize,
        x: f32,
        y: f32,
    },
    SetPan {
        col: usize,
        pan: f64,
        done: bool,
    },
    Mute(usize),
    /// Comme le bouton de REAPER : seul, Ctrl toutes les pistes, Alt sans
    /// le routage, Ctrl+Alt exclusif.
    Solo {
        col: usize,
        how: SoloHow,
    },
    /// Le menu du fader (clic droit).
    FaderMenu {
        col: usize,
        x: f32,
        y: f32,
    },
    AutoMenu {
        col: usize,
        x: f32,
        y: f32,
    },
    InputMenu {
        col: usize,
        x: f32,
        y: f32,
    },
    MidiOutMenu {
        col: usize,
        x: f32,
        y: f32,
    },
    Monitor(usize),
    /// Un clic sur un effet : sa fenetre flottante s'ouvre (ou se ferme,
    /// comme la console de REAPER). `fx` : sa rangee montree.
    OpenFx {
        col: usize,
        fx: usize,
    },
    /// Ctrl+clic (ou Shift+clic) : contourner l'effet, ou le rallumer.
    FxBypass {
        col: usize,
        fx: usize,
    },
    /// Alt+clic : retirer l'effet (un pas d'annulation).
    FxRemove {
        col: usize,
        fx: usize,
    },
    /// Un effet porte : avant l'effet montre `to.1` de la colonne `to.0`
    /// (`None` : apres le dernier montre) ; Ctrl au lacher : une copie.
    FxMove {
        from: (usize, usize),
        to: (usize, Option<usize>),
        copy: bool,
    },
    FxMenu {
        col: usize,
        fx: usize,
        x: f32,
        y: f32,
    },
    AddFx(usize),
    /// Un bouton d'un mini-appareil : son parametre, sa place (0..1).
    FxKnob {
        col: usize,
        fx: usize,
        p: usize,
        v: f64,
        done: bool,
    },
    /// Plier un mini-appareil, ou l'ouvrir (garde).
    FxFold {
        col: usize,
        fx: usize,
        fold: bool,
    },
    /// Le panneau de ce que l'effet ecoute (s'il n'ecoute rien, il propose
    /// les pistes).
    KeyOpen {
        col: usize,
        fx: usize,
    },
    /// Combien l'autre piste le pousse (-1..1), tire sur sa ligne.
    KeyAmount {
        col: usize,
        fx: usize,
        v: f64,
        done: bool,
    },
    /// Ne plus ecouter (l'envoi part avec, s'il ne sert plus).
    KeyRemove {
        col: usize,
        fx: usize,
    },
    /// Ouvrir la chaine d'effets de la colonne (plus d'effets que de lignes).
    OpenChain(usize),
    /// Un envoi : son volume (`done` au relachement), couper, retirer ; en
    /// ajouter un (le module montre les pistes).
    SendVol {
        col: usize,
        k: usize,
        vol: f64,
        done: bool,
    },
    SendMute {
        col: usize,
        k: usize,
    },
    /// Un clic sur un envoi : ses reglages (un panneau sous la souris).
    SendOpen {
        col: usize,
        k: usize,
        x: f32,
        y: f32,
    },
    /// Le menu d'un envoi (clic droit).
    SendMenu {
        col: usize,
        k: usize,
        x: f32,
        y: f32,
    },
    SendRemove {
        col: usize,
        k: usize,
    },
    /// Une ligne d'envoi vide glissee sur une autre colonne : un envoi de
    /// `col` vers `dest`.
    SendTo {
        col: usize,
        dest: usize,
    },
    /// La sortie lachee sur un effet d'une autre colonne : il l'ecoute (un
    /// envoi vers une paire libre de sa piste, ses entrees de cle dessus, un
    /// pas d'annulation). `fx` : la rangee montree ; `param` : le bouton
    /// vise.
    Sidechain {
        col: usize,
        dest: usize,
        fx: usize,
        param: Option<usize>,
    },
    /// Lachee sur une case vide : un Compressor neuf qui ecoute deja, et les
    /// recettes.
    SidechainNew {
        col: usize,
        dest: usize,
    },
    AddSend {
        col: usize,
        x: f32,
        y: f32,
    },
    /// L'onglet de la vue est tire : le module la deplace.
    DockGrab,
    /// Un autre onglet du docker est clique : montrer sa vue.
    DockSwitch(usize),
    /// La croix d'un onglet du docker (ou le bouton du milieu sur lui) :
    /// fermer sa vue.
    DockClose(usize),
    /// « ... » : ce que la barre ne montre pas, le master, les couleurs.
    MoreMenu {
        x: f32,
        y: f32,
    },
    /// Ouvrir Scope (un clic sur le son du master, en petit).
    Scope,
    MasterMenu {
        x: f32,
        y: f32,
    },
    /// La palette, sous la souris.
    Colors {
        what: Paint,
        x: f32,
        y: f32,
    },
    /// Le menu de la vue (ou elle vit), sous la souris.
    ViewMenu {
        x: f32,
        y: f32,
    },
}

/// Les boutons a droite du fader, de haut en bas.
pub const FADER_BUTTONS: [Part; 5] = [Part::Arm, Part::Monitor, Part::Mute, Part::Solo, Part::Auto];
/// Ceux du master.
pub const MASTER_BUTTONS: [Part; 2] = [Part::Mute, Part::Auto];

/// Les mesures de la maquette (a 96 DPI).
pub mod geo {
    pub const HEADER: f32 = 26.0;
    pub const GUTTER: f32 = 26.0;
    /// La gouttiere quand une scene a un nom.
    pub const GUTTER_NAMED: f32 = 96.0;
    /// Avec le master dessous.
    pub const MASTER_W: f32 = 78.0;
    pub const COL_W: f32 = 108.0;
    /// La prise de la ligne de couleur d'une colonne.
    pub const TINT: f32 = 7.0;
    pub const GAP: f32 = 3.0;
    pub const CELL_H: f32 = 30.0;
    pub const STRIP_W: f32 = 18.0;
    pub const STOP_H: f32 = 18.0;
    pub const SCROLL_H: f32 = 10.0;
    pub const SEAM: f32 = 5.0;
    pub const STATUS: f32 = 20.0;
    /// La hauteur des tranches par defaut.
    pub const MIXER: f32 = 410.0;
    /// Les hauteurs par defaut des effets et des envois d'une tranche, la
    /// ligne qui les separe, le fader le plus petit.
    pub const FX_H: f32 = 198.0;
    pub const SENDS_H: f32 = 39.0;
    pub const SPLIT: f32 = 7.0;
    /// La marge d'une tranche, de chaque cote.
    pub const PAD: f32 = 2.0;
    /// Un mini-appareil : son en-tete, ses boutons, l'ecart entre deux.
    pub const DEV_HEAD: f32 = 21.0;
    pub const DEV_BODY: f32 = 40.0;
    pub const DEV_GAP: f32 = 3.0;
    /// Dans l'en-tete : le signe, l'oreille.
    pub const DEV_FOLD: f32 = 20.0;
    pub const DEV_EAR: f32 = 20.0;
    /// La largeur qu'il faut a un petit bouton.
    pub const DIAL_MIN: f32 = 29.0;
    /// Une ligne : une ecoute, un envoi, « + ».
    pub const ROW: f32 = 18.0;
    /// Les boutons a droite du fader.
    pub const BTN_W: f32 = 22.0;
    pub const FADER_MIN: f32 = 40.0;
    pub const MIXER_MIN: f32 = 0.0;
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Drag {
    /// Une case pressee : un glisser commence au-dela de 4 px.
    Cell {
        col: usize,
        scene: usize,
        x0: f32,
        y0: f32,
        copy: bool,
        moved: bool,
    },
    Header {
        col: usize,
        x0: f32,
        moved: bool,
    },
    Seam {
        y0: f32,
        h0: f32,
    },
    Fader {
        col: usize,
        y0: f32,
        v0: f64,
    },
    Pan {
        col: usize,
        x0: f32,
        v0: f64,
    },
    /// Un envoi presse : un clic ouvre ses reglages (Ctrl : le couper) ;
    /// au-dela de 4 px, son volume (en dB, relatif ; Shift : fin).
    Send {
        col: usize,
        k: usize,
        x0: f32,
        y0: f32,
        db: f64,
        mute: bool,
        moved: bool,
    },
    /// Un effet presse : un clic ouvre sa fenetre (Ctrl, Shift : le
    /// contourne ; sur son signe, il se plie ; sur son oreille, le panneau
    /// de l'ecoute) ; au-dela de 4 px, on le porte (Ctrl au lacher : une
    /// copie).
    Fx {
        col: usize,
        fx: usize,
        part: Part,
        x0: f32,
        y0: f32,
        toggle: bool,
        moved: bool,
    },
    /// Un bouton d'un mini-appareil : relatif, sans saut (Shift : fin).
    Knob {
        col: usize,
        fx: usize,
        j: usize,
        p: usize,
        y0: f32,
        v: f64,
        moved: bool,
    },
    /// La ligne d'une ecoute : un clic ouvre son panneau, tirer regle
    /// combien.
    Key {
        col: usize,
        fx: usize,
        x0: f32,
        v: f64,
        /// Le sens au depart (l'intensite ne traverse pas zero).
        sign: f64,
        moved: bool,
    },
    /// La sortie ou une ligne d'envoi vide, pressee : au-dela de 4 px, on la
    /// porte vers une piste (un envoi) ou un effet (un sidechain).
    Route {
        col: usize,
        x0: f32,
        y0: f32,
        moved: bool,
    },
    /// Une ligne d'une tranche : 0 sous les effets, 1 sous les envois.
    Split {
        which: u8,
        y0: f32,
        h0: f32,
    },
    HScroll {
        x0: f32,
        s0: usize,
    },
    /// Le lisere, appuye : au-dela de quelques pixels, le glisser passe a
    /// REAPER.
    Handle {
        x0: f32,
        y0: f32,
    },
}

/// L'etat de la vue (ce que le modele ne garde pas).
pub struct View {
    /// Un popover ouvert (menu, saisie d'un nom) : il prend la souris et le
    /// clavier, il se dessine par-dessus.
    pub pop: Option<Pop>,
    /// La premiere colonne montree.
    pub scroll_col: usize,
    /// La premiere scene montree.
    pub scroll_row: usize,
    pub cell_h: f32,
    /// La largeur des colonnes (pixels a 100 %), Shift+molette.
    pub col_w: f32,
    /// La hauteur des tranches.
    pub mixer_h: f32,
    pub hover: Hit,
    /// La souris, pour le fantome d'un glisser.
    pub mouse: (f32, f32),
    drag: Option<Drag>,
    /// La main (bouton du milieu, comme REAPER) : d'ou, et le defilement
    /// d'alors (colonne, scene).
    hand: Option<(f32, f32, usize, usize)>,
    /// La taille de la derniere image.
    pub size: (f32, f32),
    pub scale: f32,
    /// La touche Ctrl tenue (le curseur de copie).
    pub ctrl: bool,
    /// Ce qui a change depuis la derniere image.
    dirty: bool,
    /// Ce que la geometrie retient de chaque tranche.
    shapes: Vec<strip::Shape>,
    /// Le dernier appareil ouvert a la main de chaque colonne : il se plie
    /// en dernier quand la place manque.
    opened: std::collections::BTreeMap<usize, usize>,
    /// Les hauteurs des effets et des envois des tranches (pixels a 100 %).
    pub fx_h: f32,
    pub sends_h: f32,
    /// Les onglets du docker de la vue ancree (le module les pose).
    pub dock: cp_ui::handle::DockTabs,
    /// La largeur de la gouttiere des scenes (pixels a 100 %) : plus large
    /// des qu'une scene a un nom.
    pub gutter_w: f32,
    /// Ce qu'une autre vue porte au-dessus de la Session (le glisser
    /// commun) : le module le pose, la vue montre ou il arriverait.
    pub incoming: Option<Incoming>,
    /// L'envoi dont le panneau est ouvert : un double-clic dessus (hors du
    /// panneau) le ferme et remet l'envoi a 0 dB.
    pub pop_from: Option<Hit>,
    /// Les petites vues du master (le module les nourrit) ; `None` : pas
    /// montrees.
    pub scope: Option<ScopeSlot>,
}

/// Le son du master, en petit : ce qui se dessine, et sa sonie (LUFS).
#[derive(Debug, Default)]
pub struct ScopeSlot {
    pub mini: cp_scope::mini::Mini,
    pub lufs: Option<f32>,
}

/// Une charge d'une autre vue au-dessus de la Session : la souris, ce
/// qu'on dit, la case ou elle arriverait (aucune : pas ici).
#[derive(Clone, Debug, PartialEq)]
pub struct Incoming {
    pub x: f32,
    pub y: f32,
    pub label: String,
    pub cell: Option<(usize, usize)>,
}

impl Default for View {
    fn default() -> View {
        View::new()
    }
}

/// La geometrie d'une image.
#[derive(Clone, Copy, Debug)]
pub struct Layout {
    pub s: f32,
    pub w: f32,
    pub h: f32,
    pub grid_y: f32,
    pub grid_h: f32,
    pub cell_h: f32,
    pub col_w: f32,
    pub gap: f32,
    pub gutter: f32,
    pub header_y: f32,
    pub stop_y: f32,
    pub scroll_y: f32,
    pub seam_y: f32,
    pub mixer_y: f32,
    pub mixer_h: f32,
    pub status_y: f32,
    /// Colonnes et scenes visibles.
    pub cols_vis: usize,
    pub rows_vis: usize,
}

/// « 1 bar », « 16 bars ».
pub fn bars(n: u32) -> String {
    format!("{n} bar{}", if n == 1 { "" } else { "s" })
}

/// Ce que fait In, avec le reglage du moment.
fn in_tip(ses: &Session) -> String {
    match (ses.in_bars, ses.click) {
        (0, _) => "In: a take starts at the next bar, or at once if nothing plays".into(),
        (n, true) => format!("In: {} counted in (click), then the take", bars(n)),
        (n, false) => format!("In: {} to wait, then the take", bars(n)),
    }
}

/// Ce que fait Rec.
fn rec_tip(ses: &Session) -> String {
    match ses.rec_bars {
        0 => "Rec: a take runs until you click it again, up to the bar, then loops".into(),
        n => format!(
            "Rec: a take lasts {}, then loops. In says when it starts",
            bars(n)
        ),
    }
}

impl View {
    pub fn new() -> View {
        View {
            pop: None,
            scroll_col: 0,
            scroll_row: 0,
            cell_h: geo::CELL_H,
            col_w: geo::COL_W,
            mixer_h: geo::MIXER,
            hover: Hit::None,
            mouse: (0.0, 0.0),
            drag: None,
            hand: None,
            size: (0.0, 0.0),
            scale: 1.0,
            ctrl: false,
            dirty: true,
            shapes: Vec::new(),
            opened: std::collections::BTreeMap::new(),
            fx_h: geo::FX_H,
            sends_h: geo::SENDS_H,
            dock: cp_ui::handle::DockTabs::new("Session"),
            gutter_w: geo::GUTTER,
            incoming: None,
            pop_from: None,
            scope: None,
        }
    }

    pub fn mark(&mut self) {
        self.dirty = true;
    }

    pub fn take_dirty(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }

    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// Le point est-il sur l'onglet de la vue ancree ? (le curseur)
    /// Le curseur de la souris, quand la vue en veut un : la ligne de la
    /// console se tire (en haut et en bas).
    pub fn pointer(&self, ses: &Session, th: &Theme, x: f32, y: f32) -> Option<cp_ui::Pointer> {
        if self.pop.is_some() {
            return None;
        }
        match self.drag {
            Some(Drag::Seam { .. } | Drag::Split { .. }) => return Some(cp_ui::Pointer::ResizeNS),
            Some(Drag::Send { moved: true, .. } | Drag::Key { moved: true, .. }) => {
                return Some(cp_ui::Pointer::ResizeWE);
            }
            Some(_) => return None,
            None => {}
        }
        match self.hit(ses, th, x, y) {
            Hit::Seam | Hit::Strip(_, Part::SplitFx | Part::SplitSends) => {
                Some(cp_ui::Pointer::ResizeNS)
            }
            Hit::Strip(_, Part::Send(_) | Part::FxKey(_)) => Some(cp_ui::Pointer::ResizeWE),
            _ => None,
        }
    }

    pub fn on_tab(&self, x: f32, y: f32) -> bool {
        let (w, h) = self.size;
        self.dock.at(w, h, self.scale, x, y).is_some()
    }

    /// Le curseur sur les onglets (la fleche sur une croix).
    pub fn tab_pointer(&self, x: f32, y: f32) -> cp_ui::Pointer {
        let (w, h) = self.size;
        self.dock.pointer(w, h, self.scale, x, y)
    }

    /// Les onglets de la vue ancree, au pied de la vue (sur la ligne
    /// d'etat) : la rangee.
    pub fn tab_rect(&self) -> (f32, f32, f32, f32) {
        let (w, h) = self.size;
        self.dock.bounds(w, h, self.scale)
    }

    /// L'onglet est saisi.
    pub(crate) fn grabbing_handle(&self) -> bool {
        matches!(self.drag, Some(Drag::Handle { .. }))
    }

    /// Un glisser de case en cours : (colonne, scene, copie). Ctrl se lit
    /// jusqu'au lacher (comme REAPER : on l'enfonce ou le relache en route).
    pub fn cell_drag(&self) -> Option<(usize, usize, bool)> {
        match self.drag {
            Some(Drag::Cell {
                col,
                scene,
                moved: true,
                ..
            }) => Some((col, scene, self.ctrl)),
            _ => None,
        }
    }

    /// Un effet porte : (colonne, rangee montree, copie).
    pub fn fx_drag(&self) -> Option<(usize, usize, bool)> {
        match self.drag {
            Some(Drag::Fx {
                col,
                fx,
                moved: true,
                ..
            }) => Some((col, fx, self.ctrl)),
            _ => None,
        }
    }

    /// Un bouton d'un mini-appareil tenu : (colonne, effet, bouton).
    pub fn knob_drag(&self) -> Option<(usize, usize, usize)> {
        match self.drag {
            Some(Drag::Knob { col, fx, j, .. }) => Some((col, fx, j)),
            _ => None,
        }
    }

    /// La place ou un effet porte arriverait, au point (x, y) : la colonne
    /// et l'effet montre avant lequel il va (`None` : apres le dernier). La
    /// moitie du haut d'un effet : avant lui ; celle du bas : apres.
    /// Hors des effets d'une tranche : nulle part.
    pub fn fx_target(
        &self,
        ses: &Session,
        th: &Theme,
        x: f32,
        y: f32,
    ) -> Option<(usize, Option<usize>)> {
        match self.hit(ses, th, x, y) {
            Hit::Strip(
                c,
                Part::Fx(k)
                | Part::FxFold(k)
                | Part::FxEar(k)
                | Part::FxDial(k, _)
                | Part::FxKey(k),
            ) => {
                let low = self
                    .dev_rect(th, c, k)
                    .is_some_and(|(_, dy, _, dh)| y >= dy + dh * 0.5);
                let n = self.shapes.get(c).map_or(0, |g| g.devs.len());
                let at = k + usize::from(low);
                Some((c, (at < n).then_some(at)))
            }
            Hit::Strip(c, Part::FxEmpty | Part::FxRest | Part::FxMore | Part::SplitFx) => {
                Some((c, None))
            }
            _ => None,
        }
        .filter(|(c, _)| Some(*c) == self.master_col() || ses.cols.get(*c).is_some_and(|k| !k.held))
    }

    /// Le rang de la tranche du master, s'il est montre.
    pub fn master_col(&self) -> Option<usize> {
        self.shapes.iter().rposition(|g| g.master)
    }

    /// Le x d'une tranche : le master vit sous les scenes.
    pub(crate) fn strip_x(&self, l: &Layout, col: usize) -> Option<f32> {
        if Some(col) == self.master_col() {
            return Some(0.0);
        }
        self.col_x(l, col)
    }

    /// La mise en page vue d'une tranche : la largeur du master est a lui.
    pub(crate) fn strip_layout(&self, l: &Layout, col: usize) -> Layout {
        if Some(col) != self.master_col() {
            return *l;
        }
        Layout {
            col_w: l.gutter - l.gap,
            ..*l
        }
    }

    pub fn layout(&self, th: &Theme, w: f32, h: f32) -> Layout {
        let s = th.scale;
        let k = |v: f32| (v * s).round();
        // La barre du haut et l'air qui la suit : les colonnes partent de la
        // meme hauteur que les panneaux de la WorkStation.
        let header_y = TopBar::at(s).below(1);
        let grid_y = header_y + k(geo::HEADER);
        let status_y = h - k(geo::STATUS);
        // La hauteur d'origine laisse toujours une part a la grille ; tiree a
        // la main, elle est celle qu'on a voulue.
        let room = (status_y - grid_y).max(0.0);
        let most = if self.mixer_h == geo::MIXER {
            (room * 0.7).round()
        } else {
            room
        };
        let mixer_h = k(self.mixer_h)
            .min(most)
            .clamp(0.0, (room - k(80.0)).max(0.0));
        let mixer_y = status_y - mixer_h;
        let seam_y = mixer_y - k(geo::SEAM);
        let scroll_y = seam_y - k(geo::SCROLL_H);
        let stop_y = scroll_y - k(geo::STOP_H);
        let cell_h = k(self.cell_h);
        let grid_h = (stop_y - grid_y).max(0.0);
        let gap = k(geo::GAP);
        let gutter = k(self.gutter_w);
        let mut col_w = k(self.col_w);
        // Une vue etroite montre des colonnes entieres : la largeur voulue
        // s'ajuste un peu, aucune piste n'est coupee au bord.
        let room = w - gutter;
        let n = (room / (col_w + gap)).round().max(1.0);
        let tracks = self.shapes.iter().filter(|g| !g.master).count();
        if n <= 5.0 && tracks as f32 >= n {
            col_w = (room / n).floor() - gap;
        }
        let cols_vis = (((w - gutter) / (col_w + gap)).floor() as usize).max(1);
        let rows_vis = ((grid_h / cell_h).floor() as usize).max(1);
        Layout {
            s,
            w,
            h,
            grid_y,
            grid_h,
            cell_h,
            col_w,
            gap,
            gutter,
            header_y,
            stop_y,
            scroll_y,
            seam_y,
            mixer_y,
            mixer_h,
            status_y,
            cols_vis,
            rows_vis,
        }
    }

    /// Le x d'une colonne (son rang dans la Session).
    pub fn col_x(&self, l: &Layout, col: usize) -> Option<f32> {
        if col < self.scroll_col {
            return None;
        }
        let k = col - self.scroll_col;
        let x = l.gutter + k as f32 * (l.col_w + l.gap);
        // (Un filet de colonne au bord n'est pas une colonne.)
        (k <= l.cols_vis && (k == 0 || x < l.w - (8.0 * l.s))).then_some(x)
    }

    pub fn row_y(&self, l: &Layout, scene: usize) -> Option<f32> {
        if scene < self.scroll_row {
            return None;
        }
        let k = scene - self.scroll_row;
        let y = l.grid_y + k as f32 * l.cell_h;
        (y < l.stop_y).then_some(y)
    }

    /// Ce qui est sous le point (x, y).
    pub fn hit(&self, ses: &Session, th: &Theme, x: f32, y: f32) -> Hit {
        let (w, h) = self.size;
        let l = self.layout(th, w, h);
        // L'onglet passe avant ce qu'il couvre (il est dessine par-dessus).
        if self.on_tab(x, y) {
            return Hit::DockHandle;
        }
        if y < l.header_y {
            let m = TopBar::at(l.s);
            let (y0, y1) = (m.y(0) - m.step, m.y(0) + m.cell + m.step);
            for (t, tx, tw) in self.tools(ses, &l) {
                if x >= tx && x < tx + tw && y >= y0 && y < y1 {
                    return Hit::Tool(t);
                }
            }
            return Hit::None;
        }
        if y >= l.status_y {
            return Hit::None;
        }
        // La ligne entre la grille et la console : une prise plus large
        // que son trait (un peu sur la barre de defilement et sur le haut
        // des tranches), sinon on la rate.
        let grab = (4.0 * l.s).round();
        if y >= l.seam_y - grab && y < l.mixer_y + grab {
            return Hit::Seam;
        }
        if y >= l.scroll_y && y < l.seam_y {
            return Hit::HScroll;
        }
        let ncols = ses.cols.len();
        // La colonne sous x (ou la fantome, juste apres la derniere).
        let col = if x >= l.gutter {
            let k = ((x - l.gutter) / (l.col_w + l.gap)).floor() as usize;
            let cx = l.gutter + k as f32 * (l.col_w + l.gap);
            if x - cx > l.col_w {
                None
            } else {
                Some(self.scroll_col + k)
            }
        } else {
            None
        };
        if y >= l.mixer_y {
            let master = self.master_col().filter(|_| x < l.gutter - l.gap);
            let Some(c) = master.or(col.filter(|&c| c < ncols)) else {
                return Hit::None;
            };
            let cx = self.strip_x(&l, c).unwrap_or(0.0);
            let l = self.strip_layout(&l, c);
            return self.strip_hit(&l, c, x - cx, y - l.mixer_y);
        }
        if y < l.grid_y {
            return match col {
                Some(c) if c < ncols => {
                    let cx = self.col_x(&l, c).unwrap_or(0.0);
                    let r = (7.0 * l.s).round();
                    let held = ses.cols[c].held;
                    if !held && y < l.header_y + (geo::TINT * l.s).round() {
                        Hit::Tint(c)
                    } else if x > cx + l.col_w - 2.0 * r - (4.0 * l.s) {
                        Hit::Arm(c)
                    } else {
                        Hit::Header(c)
                    }
                }
                Some(c) if c == ncols => Hit::Ghost,
                _ => Hit::None,
            };
        }
        if y >= l.stop_y {
            return match col {
                None => Hit::StopAll,
                Some(c) if c < ncols => Hit::StopCol(c),
                _ => Hit::None,
            };
        }
        let scene = self.scroll_row + ((y - l.grid_y) / l.cell_h).floor() as usize;
        match col {
            None => Hit::Scene(scene),
            Some(c) if c < ncols => {
                let cx = self.col_x(&l, c).unwrap_or(0.0);
                Hit::Cell {
                    col: c,
                    scene,
                    strip: x - cx < (geo::STRIP_W * l.s).round(),
                }
            }
            Some(c) if c == ncols => Hit::Ghost,
            _ => Hit::None,
        }
    }

    /// Les noms a montrer au survol (pas de phrase a l'ecran).
    pub fn label(&self, ses: &Session, strips: &[Strip], h: Hit) -> Option<String> {
        Some(match h {
            Hit::None | Hit::HScroll => return None,
            Hit::Pop(k) => return self.pop.as_ref()?.tip().filter(|t| t.0 == k).map(|t| t.1),
            Hit::DockHandle => cp_ui::handle::HANDLE_TIP.into(),
            Hit::Tool(t) => match t {
                Tool::Clock => {
                    "Clock: Free (the Session's own) / Follow (REAPER's transport)".into()
                }
                Tool::Quant => format!("Launch quantization: {}", ses.q.label()),
                Tool::In => in_tip(ses),
                Tool::Rec => rec_tip(ses),
                Tool::Overdub => "Overdub the selected column (MIDI)".into(),
                Tool::StopAll => {
                    "Stop every clip at the boundary · Space: the last thing you launched".into()
                }
                Tool::Panic => "Panic: stop everything now".into(),
                Tool::Capture => {
                    "Capture the playing clips into the first empty scene (Ctrl+Shift+I)".into()
                }
                Tool::ArrangeRec => {
                    "Arrange Rec: write what the Session plays into the arrangement".into()
                }
                Tool::BackToArrange => match ses.hushed.len() {
                    0 => "Back to Arrangement: the arrangement plays".into(),
                    n => format!(
                        "Back to Arrangement: {n} track(s) silenced by the Session get their items back"
                    ),
                },
                Tool::More => "More".into(),
            },
            Hit::Header(c) => {
                let col = ses.cols.get(c)?;
                if col.held {
                    "This column's track is gone: right-click to give its clips a track".into()
                } else {
                    let m = col.motion;
                    if m == cp_session::Motion::Stay {
                        col.track.name.clone()
                    } else {
                        format!("{} · {}", col.track.name, m.label())
                    }
                }
            }
            Hit::Tint(_) => "Track color".into(),
            Hit::Arm(_) => "Arm (Ctrl+Alt: only this column)".into(),
            Hit::Cell { col, scene, strip } => {
                let st = ses.state(col, scene);
                let clip = ses.clip(col, scene);
                if strip {
                    match st {
                        CellState::Empty => {
                            let armed = ses.cols.get(col).is_some_and(|c| c.track.armed);
                            if armed {
                                match ses.rec_bars {
                                    0 => "Record until you click again".into(),
                                    n => format!("Record {}", bars(n)),
                                }
                            } else {
                                "Arm this track to record here".into()
                            }
                        }
                        CellState::RecQueued => "Cancel the take".into(),
                        CellState::Recording => "Finish the take at the bar".into(),
                        _ => {
                            let first = match st {
                                CellState::Playing | CellState::Overdub => "Stop at the boundary",
                                CellState::Queued | CellState::Waiting => "Cancel the launch",
                                _ => "Launch",
                            };
                            let midi = clip.is_some_and(|c| c.is_midi());
                            format!(
                                "{first}\nAlt+click: record over it{}",
                                if midi { " · Ctrl+click: overdub" } else { "" }
                            )
                        }
                    }
                } else {
                    match clip {
                        Some(c) => {
                            let name = if c.name.is_empty() { "Clip" } else { &c.name };
                            format!(
                                "{name} · {} bar(s) — click: edit, drag: move (Ctrl: copy), Alt+click: erase",
                                cp_session::clip::length_label(c.bars)
                            )
                        }
                        None => "Click: a new MIDI clip".into(),
                    }
                }
            }
            Hit::Scene(s) => format!(
                "Launch {} (Ctrl: keep the other columns) · Alt+click: delete · right-click: name, color, insert, duplicate",
                ses.scene_name(s)
                    .map_or_else(|| format!("scene {}", s + 1), |n| format!("« {n} »"))
            ),
            Hit::StopAll => "Stop every clip".into(),
            Hit::StopCol(_) => "Stop this column".into(),
            Hit::Ghost => "A new track · right-click: drum kit".into(),
            Hit::Seam => "Drag: mixer height · double-click: default".into(),
            Hit::Strip(c, p) => match p {
                Part::Title => "Master · right-click: menu".into(),
                Part::Scope(_) => "Scope".into(),
                Part::Input => "Input".into(),
                Part::MidiOut => "MIDI hardware output".into(),
                Part::Body => return None,
                Part::Arm => "Record arm (Ctrl+Alt: only this one)".into(),
                Part::Monitor => "Input monitoring: off, on, auto".into(),
                Part::Fx(_) => {
                    "Click: open · Ctrl+click: bypass · Alt+click: remove · drag: move (Ctrl: copy) · right-click: menu".into()
                }
                Part::FxFold(_) => "Fold or open its knobs".into(),
                Part::FxEar(k) => match &strips.get(c)?.fx.get(k)?.key {
                    Some(q) if q.listen => {
                        "You only hear what it listens to: open its panel, close it to stop".into()
                    }
                    Some(_) => "What it listens to".into(),
                    None => "Sidechain: listen to another track (or drop its Send here)".into(),
                },
                Part::FxDial(k, j) => {
                    let f = strips.get(c)?.fx.get(k)?;
                    let d = f.dials.get(j)?;
                    format!(
                        "{} {}\nDrag, wheel (Shift: fine) · double-click: default",
                        d.label,
                        dev::dial_text(f.kind?, d.p, d.v)
                    )
                }
                Part::FxKey(k) => {
                    let q = strips.get(c)?.fx.get(k)?.key.as_ref()?;
                    format!(
                        "{} → {} {}\nClick: settings · drag: how much (Shift: fine) · Alt+click: stop listening",
                        q.name, q.what, q.text
                    )
                }
                Part::FxEmpty | Part::FxRest => "Add an effect".into(),
                Part::FxMore => "More effects: open the FX chain".into(),
                Part::Send(k) => {
                    let heard = strips
                        .get(c)
                        .and_then(|s| s.sends.get(k))
                        .is_some_and(|s| s.key.is_some());
                    if heard {
                        "An effect listens to this track\nClick: settings · drag: level (Shift: fine) · Ctrl+click: mute · Alt+click: remove".into()
                    } else {
                        "Click: settings · drag: level (Shift: fine) · double-click: 0 dB · Ctrl+click: mute · Alt+click: remove".into()
                    }
                }
                Part::SendEmpty | Part::SendRest => {
                    "Click: add a send · drag onto a track: send · onto an effect: sidechain · onto +: a new compressor that ducks".into()
                }
                Part::Out => {
                    "Output: drag onto a track for a send, onto an effect for a sidechain".into()
                }
                Part::SplitFx | Part::SplitSends => {
                    "Drag: resize · double-click: default".into()
                }
                Part::Fader => {
                    "Volume · drag (Shift: fine) · double-click: 0 dB · right-click: menu".into()
                }
                Part::Pan => "Pan \u{00b7} double-click: center \u{00b7} right-click: menu".into(),
                Part::Mute => "Mute".into(),
                Part::Solo => {
                    "Solo · Ctrl: all tracks · Alt: ignore routing · Ctrl+Alt: exclusive".into()
                }
                Part::Auto => "Automation mode (click: Read/Latch, right-click: all)".into(),
            },
        })
    }

    /// Ce que la geometrie retient des tranches, pose par le module avec
    /// elles.
    pub fn set_strips(&mut self, strips: &[Strip]) {
        self.shapes = strips.iter().map(strip::Shape::of).collect();
    }

    /// Fait voir la case choisie.
    pub fn reveal(&mut self, th: &Theme, col: usize, scene: usize) {
        let l = self.layout(th, self.size.0, self.size.1);
        if col < self.scroll_col {
            self.scroll_col = col;
        } else if col >= self.scroll_col + l.cols_vis {
            self.scroll_col = col + 1 - l.cols_vis;
        }
        if scene < self.scroll_row {
            self.scroll_row = scene;
        } else if scene >= self.scroll_row + l.rows_vis {
            self.scroll_row = scene + 1 - l.rows_vis;
        }
        self.dirty = true;
    }

    fn clamp_scroll(&mut self, ses: &Session, l: &Layout) {
        let cols = ses.cols.len() + 1;
        self.scroll_col = self.scroll_col.min(cols.saturating_sub(l.cols_vis));
        self.scroll_row = self.scroll_row.min(ses.scenes.saturating_sub(l.rows_vis));
    }

    /// Un evenement. `strips` : les tranches (le fader part de leur valeur).
    /// Ouvre un popover (il remplace celui qui l'etait) ; le geste en cours
    /// s'arrete.
    pub fn open_pop(&mut self, p: Pop) {
        self.drag = None;
        self.pop = Some(p);
        self.pop_from = None;
        self.hover = Hit::None;
        self.dirty = true;
    }

    /// Un evenement pour le popover ouvert : ce qu'il rend devient une
    /// [`Act::Pop`] ; ferme, il se retire.
    pub fn pop_event(&mut self, ev: &Ev) -> Option<Act> {
        let p = self.pop.as_mut()?;
        if let Ev::Move { x, y, .. } = *ev {
            self.mouse = (x, y);
        }
        let before = p.stamp();
        let out = p.event(ev);
        let ctx = p.ctx;
        if matches!(ev, Ev::Move { .. } | Ev::Leave) {
            self.hover = p.tip().map_or(Hit::None, |t| Hit::Pop(t.0));
        }
        if p.stamp() != before {
            self.dirty = true;
        }
        let o = out?;
        if o.closes() {
            self.pop = None;
            self.pop_from = None;
        }
        self.dirty = true;
        Some(Act::Pop(ctx, o))
    }

    /// Un caractere tape (une saisie de popover).
    pub fn char(&mut self, c: char) -> Option<Act> {
        self.pop.as_ref()?;
        self.pop_event(&Ev::Char(c))
    }

    /// Colle du texte dans la saisie d'un popover.
    pub fn paste(&mut self, s: &str) {
        if let Some(p) = self.pop.as_mut() {
            if p.wants_text() {
                p.paste(s);
                self.dirty = true;
            }
        }
    }

    pub fn event(&mut self, ses: &Session, strips: &[Strip], th: &Theme, ev: &Ev) -> Option<Act> {
        if self.pop.is_some() {
            // Le second appui d'un double-clic sur l'envoi dont le panneau
            // vient de s'ouvrir (le premier clic) : 0 dB, le panneau se ferme.
            // Windows ne dit « double » que pres du premier clic : c'est
            // l'envoi qui est double-clique, meme si le panneau le couvre.
            if let (
                Ev::Down {
                    x,
                    y,
                    b: Button::Left,
                    dbl: true,
                    ..
                },
                Some(Hit::Strip(col, Part::Send(k))),
            ) = (ev, self.pop_from)
            {
                if self.hit(ses, th, *x, *y) == Hit::Strip(col, Part::Send(k)) {
                    self.pop = None;
                    self.pop_from = None;
                    self.dirty = true;
                    return Some(Act::SendVol {
                        col,
                        k,
                        vol: 1.0,
                        done: true,
                    });
                }
            }
            return self.pop_event(ev);
        }
        let (w, h) = self.size;
        let l = self.layout(th, w, h);
        // Une fermeture armee sur les onglets : son lacher leur revient (la
        // vue se ferme s'il tombe sur la meme cible).
        if let Ev::Up { x, y, b, .. } = *ev {
            if self.dock.armed_by(b) {
                self.dirty = true;
                return self
                    .dock
                    .release(b, w, h, self.scale, x, y)
                    .map(Act::DockClose);
            }
        }
        // Le bouton du milieu : la main fait defiler la grille (pas depuis
        // un onglet : il le ferme au lacher).
        match ev {
            Ev::Down {
                x,
                y,
                b: Button::Middle,
                ..
            } => {
                if self
                    .dock
                    .down(Button::Middle, w, h, self.scale, *x, *y)
                    .is_some()
                {
                    self.dirty = true;
                    return None;
                }
                self.hand = Some((*x, *y, self.scroll_col, self.scroll_row));
                return None;
            }
            Ev::Up {
                b: Button::Middle, ..
            } => {
                self.hand = None;
                return None;
            }
            Ev::Move { x, y, .. } if self.hand.is_some() => {
                let (x0, y0, c0, r0) = self.hand.unwrap_or_default();
                let dc = ((x0 - x) / (l.col_w + l.gap).max(1.0)).round() as i32;
                let dr = ((y0 - y) / l.cell_h.max(1.0)).round() as i32;
                self.scroll_col = (c0 as i32 + dc).max(0) as usize;
                self.scroll_row = (r0 as i32 + dr).max(0) as usize;
                self.clamp_scroll(ses, &l);
                self.dirty = true;
                return None;
            }
            _ => {}
        }
        match ev {
            Ev::Move { x, y, mods } => {
                self.mouse = (*x, *y);
                self.ctrl = mods.ctrl;
                let hv = self.hit(ses, th, *x, *y);
                if hv != self.hover {
                    self.hover = hv;
                    self.dirty = true;
                }
                if self.dock.track(w, h, self.scale, *x, *y) {
                    self.dirty = true;
                }
                self.drag_move(ses, strips, &l, *x, *y, *mods)
            }
            Ev::Down { x, y, b, dbl, mods } => {
                self.down(ses, strips, th, &l, *x, *y, *b, *dbl, *mods)
            }
            Ev::Up { x, y, b, mods } => self.up(ses, th, &l, *x, *y, *b, *mods),
            Ev::Wheel { x, y, dy, dx, mods } => {
                let n = if *dy > 0.0 { -1i32 } else { 1 };
                // La molette horizontale de REAPER : nue = defiler les
                // colonnes ; Alt = zoom horizontal (Ctrl : inverse).
                if *dx != 0.0 && *dy == 0.0 {
                    let n = if *dx > 0.0 { 1 } else { -1 };
                    if mods.alt || mods.ctrl {
                        let n = if mods.ctrl { -n } else { n };
                        self.col_w = (self.col_w + 8.0 * n as f32).clamp(64.0, 240.0);
                    } else {
                        self.scroll_col = (self.scroll_col as i32 + n).max(0) as usize;
                    }
                    self.clamp_scroll(ses, &l);
                    self.dirty = true;
                    return None;
                }
                // Sur un reglage de la tranche, la molette le tourne d'un cran
                // (Shift : fin), comme sur un fader de REAPER.
                if *dy != 0.0 {
                    if let Hit::Strip(col, part) = self.hit(ses, th, *x, *y) {
                        let fine = if mods.shift { 0.1 } else { 1.0 };
                        let up = if *dy > 0.0 { 1.0 } else { -1.0 } * fine;
                        let st = strips.get(col).cloned().unwrap_or_default();
                        let row = |k: usize| st.fx.get(k);
                        let a = match part {
                            Part::FxDial(fx, j) => {
                                row(fx).and_then(|f| f.dials.get(j)).map(|d| Act::FxKnob {
                                    col,
                                    fx,
                                    p: d.p,
                                    v: (d.v + 0.02 * up).clamp(0.0, 1.0),
                                    done: true,
                                })
                            }
                            Part::FxKey(fx) => row(fx).and_then(|f| f.key.as_ref()).map(|q| {
                                let sg = if q.amount < 0.0 { -1.0 } else { 1.0 };
                                Act::KeyAmount {
                                    col,
                                    fx,
                                    v: (q.amount.abs() + 0.02 * up).clamp(0.0, 1.0) * sg,
                                    done: true,
                                }
                            }),
                            Part::Fader => Some(Act::SetVol {
                                col,
                                vol: vol_of((db_of(st.vol) + 0.5 * up).clamp(-150.0, 12.0)),
                                done: true,
                            }),
                            Part::Pan => Some(Act::SetPan {
                                col,
                                pan: (st.pan + 0.05 * up).clamp(-1.0, 1.0),
                                done: true,
                            }),
                            Part::Send(k) => st.sends.get(k).map(|sd| Act::SendVol {
                                col,
                                k,
                                vol: vol_of((db_of(sd.vol) + 0.5 * up).clamp(-60.0, 12.0)),
                                done: true,
                            }),
                            _ => None,
                        };
                        if a.is_some() {
                            return a;
                        }
                    }
                }
                // Ailleurs, la molette de REAPER chez Cedric : nue = les
                // scenes (vertical), Alt = les colonnes, Ctrl = la hauteur
                // des cases (zoom vertical), Shift = la largeur des colonnes
                // (zoom horizontal).
                if mods.ctrl {
                    self.cell_h = (self.cell_h + 2.0 * -n as f32).clamp(18.0, 72.0);
                } else if mods.shift {
                    self.col_w = (self.col_w + 8.0 * -n as f32).clamp(64.0, 240.0);
                } else if mods.alt {
                    self.scroll_col = (self.scroll_col as i32 + n).max(0) as usize;
                } else if *dy != 0.0 {
                    self.scroll_row = (self.scroll_row as i32 + n).max(0) as usize;
                }
                self.clamp_scroll(ses, &l);
                self.dirty = true;
                None
            }
            Ev::Key { vk, mods, .. } => self.key(ses, th, *vk, *mods),
            Ev::Leave => {
                if self.dock.leave() || self.hover != Hit::None {
                    self.hover = Hit::None;
                    self.dirty = true;
                }
                None
            }
            Ev::Char(_) => None,
        }
    }

    fn down(
        &mut self,
        ses: &Session,
        strips: &[Strip],
        th: &Theme,
        l: &Layout,
        x: f32,
        y: f32,
        b: Button,
        dbl: bool,
        mods: Mods,
    ) -> Option<Act> {
        let hit = self.hit(ses, th, x, y);
        self.dirty = true;
        if b == Button::Right {
            return match hit {
                Hit::Cell { col, scene, .. } => Some(Act::CellMenu { col, scene, x, y }),
                Hit::Scene(scene) => Some(Act::SceneMenu { scene, x, y }),
                Hit::Header(col) => Some(Act::HeaderMenu { col, x, y }),
                Hit::Tint(col) => Some(Act::Colors {
                    what: Paint::Track(col),
                    x,
                    y,
                }),
                Hit::Strip(_, Part::Title | Part::Scope(_)) => Some(Act::MasterMenu { x, y }),
                Hit::Strip(col, Part::Body) if Some(col) == self.master_col() => {
                    Some(Act::MasterMenu { x, y })
                }
                Hit::Strip(col, Part::Auto) => Some(Act::AutoMenu { col, x, y }),
                Hit::Strip(
                    col,
                    Part::Fx(fx) | Part::FxFold(fx) | Part::FxDial(fx, _) | Part::FxEar(fx),
                ) => Some(Act::FxMenu { col, fx, x, y }),
                Hit::Strip(col, Part::FxKey(fx)) => Some(Act::KeyOpen { col, fx }),
                Hit::Strip(col, Part::Pan) => Some(Act::PanMenu { col, x, y }),
                Hit::Strip(col, Part::Send(k)) => Some(Act::SendMenu { col, k, x, y }),
                Hit::Strip(col, Part::Fader) => Some(Act::FaderMenu { col, x, y }),
                Hit::Strip(col, Part::Input) => Some(Act::InputMenu { col, x, y }),
                Hit::Strip(col, Part::MidiOut) => Some(Act::MidiOutMenu { col, x, y }),
                Hit::Strip(col, Part::Out | Part::SendEmpty) => Some(Act::AddSend { col, x, y }),
                // La tranche, comme la console de REAPER : le menu de la piste.
                Hit::Strip(col, Part::Body) => Some(Act::HeaderMenu { col, x, y }),
                Hit::Tool(Tool::Quant) => Some(Act::QuantMenu { x, y }),
                Hit::Tool(Tool::In) => Some(Act::InMenu { x, y }),
                Hit::Tool(Tool::Rec) => Some(Act::RecMenu { x, y }),
                Hit::DockHandle => Some(Act::ViewMenu { x, y }),
                Hit::Ghost => Some(Act::NewMenu { x, y }),
                _ => None,
            };
        }
        if b != Button::Left {
            return None;
        }
        match hit {
            Hit::DockHandle => {
                let (w, h) = self.size;
                match self.dock.down(Button::Left, w, h, self.scale, x, y) {
                    Some(cp_ui::handle::Press::Switch(i)) => return Some(Act::DockSwitch(i)),
                    // Armee : la vue se ferme au lacher sur la croix.
                    Some(cp_ui::handle::Press::Close(_)) => return None,
                    _ => {}
                }
                self.drag = Some(Drag::Handle { x0: x, y0: y });
                None
            }
            Hit::Tool(t) => Some(match t {
                Tool::Clock => Act::ToggleClock,
                Tool::Quant => Act::QuantMenu { x, y: l.header_y },
                Tool::In => Act::InMenu { x, y: l.header_y },
                Tool::Rec => Act::RecMenu { x, y: l.header_y },
                Tool::Overdub => Act::Overdub(ses.sel.0),
                Tool::StopAll => Act::StopAll,
                Tool::Panic => Act::Panic,
                Tool::Capture => Act::Capture,
                Tool::ArrangeRec => Act::ArrangeRec,
                Tool::BackToArrange => Act::BackToArrange,
                Tool::More => Act::MoreMenu { x, y: l.header_y },
            }),
            Hit::Cell { col, scene, strip } => {
                if strip {
                    // Le second appui d'un double-clic n'annule pas le
                    // premier.
                    if dbl {
                        return None;
                    }
                    let st = ses.state(col, scene);
                    let armed = ses.cols.get(col).is_some_and(|c| c.track.armed);
                    let busy = matches!(st, CellState::Recording | CellState::RecQueued);
                    if let (Some(c), false) = (ses.clip(col, scene), busy) {
                        // Une case pleine : Alt+clic enregistre par-dessus
                        // (le clip d'avant revient par Ctrl+Z), Ctrl+clic
                        // ajoute des notes au clip MIDI (overdub).
                        if mods.alt {
                            return Some(if armed {
                                Act::Record { col, scene }
                            } else {
                                Act::Hint("Arm this track to record over this clip".into())
                            });
                        }
                        if mods.ctrl && c.is_midi() {
                            return Some(Act::OverdubCell { col, scene });
                        }
                    }
                    return Some(match st {
                        CellState::Recording | CellState::RecQueued => Act::StopRec(col),
                        CellState::Empty => {
                            if ses.cols.get(col).is_some_and(|c| c.track.armed) {
                                Act::Record { col, scene }
                            } else {
                                Act::Hint("Arm this track to record".into())
                            }
                        }
                        _ => Act::Click { col, scene },
                    });
                }
                if mods.alt {
                    return Some(Act::Erase { col, scene });
                }
                // La selection, comme dans REAPER : Shift etend depuis
                // l'ancre ; Ctrl bascule (au lacher, s'il n'y a pas eu de
                // glisser : Ctrl+glisser copie).
                if mods.shift {
                    return Some(Act::SelRange { col, scene });
                }
                if ses.clip(col, scene).is_none() {
                    if mods.ctrl {
                        return Some(Act::SelToggle { col, scene });
                    }
                    return Some(Act::Open { col, scene });
                }
                self.drag = Some(Drag::Cell {
                    col,
                    scene,
                    x0: x,
                    y0: y,
                    copy: mods.ctrl,
                    moved: false,
                });
                if mods.ctrl {
                    return None;
                }
                Some(Act::Select { col, scene })
            }
            Hit::Tint(col) => Some(Act::Colors {
                what: Paint::Track(col),
                x,
                y: l.header_y + (geo::TINT * l.s).round(),
            }),
            Hit::Header(col) => {
                if dbl {
                    self.drag = None;
                    return Some(Act::Rename(col));
                }
                if ses.cols.get(col).is_some_and(|c| c.held) {
                    return Some(Act::HeaderMenu { col, x, y });
                }
                // Ctrl+clic : basculer (la grammaire commune).
                if mods.ctrl {
                    return Some(Act::ToggleTrack(col));
                }
                self.drag = Some(Drag::Header {
                    col,
                    x0: x,
                    moved: false,
                });
                Some(Act::SelectTrack(col))
            }
            // Comme REAPER : un clic arme ou desarme cette piste seule ;
            // Ctrl+Alt : elle seule parmi les colonnes.
            Hit::Arm(col) => Some(Act::Arm {
                col,
                add: !(mods.ctrl && mods.alt),
            }),
            Hit::Scene(scene) if mods.alt => Some(Act::DeleteScene(scene)),
            Hit::Scene(scene) => Some(Act::Scene {
                scene,
                keep: mods.ctrl,
            }),
            Hit::StopAll => Some(Act::StopAll),
            Hit::StopCol(c) => Some(Act::StopCol(c)),
            Hit::Ghost => Some(Act::NewTrack),
            Hit::Seam => {
                if dbl {
                    self.mixer_h = geo::MIXER;
                    return None;
                }
                self.drag = Some(Drag::Seam {
                    y0: y,
                    h0: l.mixer_h / l.s,
                });
                None
            }
            Hit::HScroll => {
                self.drag = Some(Drag::HScroll {
                    x0: x,
                    s0: self.scroll_col,
                });
                None
            }
            Hit::Strip(col, p) => {
                let st = strips.get(col).cloned().unwrap_or_default();
                match p {
                    Part::Input => Some(Act::InputMenu { col, x, y }),
                    Part::MidiOut => Some(Act::MidiOutMenu { col, x, y }),
                    Part::Body | Part::Title => Some(if mods.ctrl {
                        Act::ToggleTrack(col)
                    } else {
                        Act::SelectTrack(col)
                    }),
                    Part::Arm => Some(Act::Arm {
                        col,
                        add: !(mods.ctrl && mods.alt),
                    }),
                    Part::Monitor => Some(Act::Monitor(col)),
                    // Un effet, comme la console de REAPER et la grammaire
                    // commune : Alt+clic le retire ; un clic ouvre sa
                    // fenetre, Ctrl+clic (ou Shift) le contourne, decides au
                    // lacher (au-dela de 4 px, on le porte).
                    Part::FxKey(fx) if mods.alt => Some(Act::KeyRemove { col, fx }),
                    Part::FxKey(fx) if !(mods.ctrl || mods.shift) => {
                        let v = st
                            .fx
                            .get(fx)
                            .and_then(|f| f.key.as_ref())
                            .map_or(0.0, |q| q.amount);
                        self.drag = Some(Drag::Key {
                            col,
                            fx,
                            x0: x,
                            v: v.abs(),
                            sign: if v < 0.0 { -1.0 } else { 1.0 },
                            moved: false,
                        });
                        None
                    }
                    // Un bouton : on le tourne (Shift : fin), le defaut au
                    // double-clic. Alt et Ctrl restent a l'effet.
                    Part::FxDial(fx, j) if !(mods.alt || mods.ctrl) => {
                        let d = *st.fx.get(fx)?.dials.get(j)?;
                        if dbl {
                            return Some(Act::FxKnob {
                                col,
                                fx,
                                p: d.p,
                                v: d.def,
                                done: true,
                            });
                        }
                        self.drag = Some(Drag::Knob {
                            col,
                            fx,
                            j,
                            p: d.p,
                            y0: y,
                            v: d.v,
                            moved: false,
                        });
                        None
                    }
                    Part::Fx(fx)
                    | Part::FxFold(fx)
                    | Part::FxEar(fx)
                    | Part::FxKey(fx)
                    | Part::FxDial(fx, _) => {
                        if mods.alt {
                            return Some(Act::FxRemove { col, fx });
                        }
                        // Le second appui d'un double-clic : le premier a
                        // deja ouvert la fenetre.
                        if dbl {
                            return None;
                        }
                        self.drag = Some(Drag::Fx {
                            col,
                            fx,
                            part: p,
                            x0: x,
                            y0: y,
                            toggle: mods.ctrl || mods.shift,
                            moved: false,
                        });
                        None
                    }
                    Part::FxEmpty | Part::FxRest => Some(Act::AddFx(col)),
                    Part::Scope(_) => Some(Act::Scope),
                    Part::FxMore => Some(Act::OpenChain(col)),
                    // Un envoi : Alt+clic le retire, double-clic 0 dB ; un
                    // clic ouvre ses reglages, Ctrl+clic le coupe (au
                    // lacher) ; glisse, son niveau (Shift : fin).
                    Part::Send(k) => {
                        if mods.alt {
                            return Some(Act::SendRemove { col, k });
                        }
                        if dbl {
                            return Some(Act::SendVol {
                                col,
                                k,
                                vol: 1.0,
                                done: true,
                            });
                        }
                        let v0 = st.sends.get(k).map_or(1.0, |s| s.vol);
                        self.drag = Some(Drag::Send {
                            col,
                            k,
                            x0: x,
                            y0: y,
                            db: db_of(v0),
                            mute: mods.ctrl,
                            moved: false,
                        });
                        None
                    }
                    Part::SendEmpty | Part::SendRest | Part::Out => {
                        self.drag = Some(Drag::Route {
                            col,
                            x0: x,
                            y0: y,
                            moved: false,
                        });
                        None
                    }
                    Part::SplitFx | Part::SplitSends => {
                        let fx = p == Part::SplitFx;
                        if dbl {
                            if fx {
                                self.fx_h = geo::FX_H;
                            } else {
                                self.sends_h = geo::SENDS_H;
                            }
                            self.dirty = true;
                            return None;
                        }
                        self.drag = Some(Drag::Split {
                            which: if fx { 0 } else { 1 },
                            y0: y,
                            h0: if fx { self.fx_h } else { self.sends_h },
                        });
                        None
                    }
                    Part::Fader => {
                        if dbl {
                            return Some(Act::SetVol {
                                col,
                                vol: 1.0,
                                done: true,
                            });
                        }
                        self.drag = Some(Drag::Fader {
                            col,
                            y0: y,
                            v0: st.vol,
                        });
                        None
                    }
                    Part::Pan => {
                        if dbl {
                            return Some(Act::SetPan {
                                col,
                                pan: 0.0,
                                done: true,
                            });
                        }
                        self.drag = Some(Drag::Pan {
                            col,
                            x0: x,
                            v0: st.pan,
                        });
                        None
                    }
                    Part::Mute => Some(Act::Mute(col)),
                    Part::Solo => Some(Act::Solo {
                        col,
                        how: SoloHow::of(mods),
                    }),
                    Part::Auto => Some(Act::AutoMenu { col, x, y }),
                }
            }
            Hit::None | Hit::Pop(_) => None,
        }
    }

    fn drag_move(
        &mut self,
        ses: &Session,
        _strips: &[Strip],
        l: &Layout,
        x: f32,
        y: f32,
        mods: Mods,
    ) -> Option<Act> {
        let thr = 4.0 * l.s;
        match self.drag.as_mut()? {
            Drag::Cell { x0, y0, moved, .. } => {
                if !*moved && ((x - *x0).abs() > thr || (y - *y0).abs() > thr) {
                    *moved = true;
                }
                self.dirty = true;
                None
            }
            Drag::Header { x0, moved, .. } => {
                if (x - *x0).abs() > thr {
                    *moved = true;
                }
                self.dirty = true;
                None
            }
            Drag::Route { x0, y0, moved, .. } | Drag::Fx { x0, y0, moved, .. } => {
                if !*moved && ((x - *x0).abs() > thr || (y - *y0).abs() > thr) {
                    *moved = true;
                }
                self.dirty = true;
                None
            }
            Drag::Knob {
                col,
                fx,
                p,
                y0,
                v,
                moved,
                ..
            } => {
                // Un clic ne change rien ; puis le geste part de la ou est
                // la souris (pas de saut).
                if !*moved {
                    if (y - *y0).abs() <= 2.0 * l.s {
                        return None;
                    }
                    *moved = true;
                    *y0 = y;
                    return None;
                }
                let fine = if mods.shift { 0.1 } else { 1.0 };
                *v = (*v + (*y0 - y) as f64 / l.s as f64 / 140.0 * fine).clamp(0.0, 1.0);
                *y0 = y;
                self.dirty = true;
                Some(Act::FxKnob {
                    col: *col,
                    fx: *fx,
                    p: *p,
                    v: *v,
                    done: false,
                })
            }
            Drag::Key {
                col,
                fx,
                x0,
                v,
                sign,
                moved,
            } => {
                if !*moved {
                    if (x - *x0).abs() <= thr {
                        return None;
                    }
                    *moved = true;
                    *x0 = x;
                    return None;
                }
                let fine = if mods.shift { 0.1 } else { 1.0 };
                *v = (*v + (x - *x0) as f64 / l.s as f64 / 70.0 * fine).clamp(0.0, 1.0);
                *x0 = x;
                self.dirty = true;
                Some(Act::KeyAmount {
                    col: *col,
                    fx: *fx,
                    v: *v * *sign,
                    done: false,
                })
            }
            Drag::Seam { y0, h0 } => {
                self.mixer_h = (*h0 + (*y0 - y) / l.s).max(geo::MIXER_MIN);
                self.dirty = true;
                None
            }
            Drag::Fader { col, y0, v0 } => {
                let fine = if mods.shift { 0.1 } else { 1.0 };
                let db0 = db_of(*v0);
                let db = (db0 + (*y0 - y) as f64 * 0.25 * fine).clamp(-150.0, 12.0);
                let vol = vol_of(db);
                let col = *col;
                *y0 = y;
                *v0 = vol;
                Some(Act::SetVol {
                    col,
                    vol,
                    done: false,
                })
            }
            Drag::Send {
                col,
                k,
                x0,
                y0,
                db,
                moved,
                ..
            } => {
                // Un clic ne change rien : le niveau part au-dela de 4 px,
                // de la ou la souris est alors (pas de saut).
                if !*moved {
                    if (x - *x0).abs() <= thr && (y - *y0).abs() <= thr {
                        return None;
                    }
                    *moved = true;
                    *x0 = x;
                    return None;
                }
                let fine = if mods.shift { 0.1 } else { 1.0 };
                let d = (*db + (x - *x0) as f64 / l.s as f64 * 0.25 * fine).clamp(-60.0, 12.0);
                *x0 = x;
                *db = d;
                Some(Act::SendVol {
                    col: *col,
                    k: *k,
                    vol: vol_of(d),
                    done: false,
                })
            }
            Drag::Split { which, y0, h0 } => {
                let h = (*h0 + (y - *y0) / l.s).max(0.0);
                if *which == 0 {
                    self.fx_h = h;
                } else {
                    self.sends_h = h;
                }
                self.dirty = true;
                None
            }
            Drag::Pan { col, x0, v0 } => {
                let fine = if mods.shift { 0.1 } else { 1.0 };
                let pan = (*v0 + (x - *x0) as f64 / (80.0 * l.s) as f64 * fine).clamp(-1.0, 1.0);
                let col = *col;
                *x0 = x;
                *v0 = pan;
                Some(Act::SetPan {
                    col,
                    pan,
                    done: false,
                })
            }
            Drag::Handle { x0, y0 } => {
                let far = cp_ui::handle::HANDLE_DRAG_PX * l.s;
                if (x - *x0).abs() > far || (y - *y0).abs() > far {
                    self.drag = None;
                    self.dirty = true;
                    return Some(Act::DockGrab);
                }
                None
            }
            Drag::HScroll { x0, s0 } => {
                let per = l.col_w + l.gap;
                let n = ((x - *x0) / per).round() as i32;
                self.scroll_col = (*s0 as i32 + n).max(0) as usize;
                self.clamp_scroll(ses, l);
                self.dirty = true;
                None
            }
        }
    }

    fn up(
        &mut self,
        ses: &Session,
        th: &Theme,
        l: &Layout,
        x: f32,
        y: f32,
        b: Button,
        mods: Mods,
    ) -> Option<Act> {
        if b != Button::Left {
            return None;
        }
        let d = self.drag.take()?;
        self.dirty = true;
        match d {
            Drag::Cell {
                col,
                scene,
                copy,
                moved,
                ..
            } => {
                if !moved {
                    // Ctrl+clic sans glisser : la selection, pas l'editeur.
                    return Some(if copy {
                        Act::SelToggle { col, scene }
                    } else {
                        Act::Open { col, scene }
                    });
                }
                // Ctrl se lit au lacher : on peut l'enfoncer ou le relacher en
                // route, comme dans REAPER.
                let copy = mods.ctrl;
                if x < 0.0 || y < 0.0 || x >= l.w || y >= l.h {
                    return Some(Act::DropOut { col, scene, copy });
                }
                match self.hit(ses, th, x, y) {
                    Hit::Cell {
                        col: c2, scene: s2, ..
                    } => Some(Act::Move {
                        from: (col, scene),
                        to: (c2, s2),
                        copy,
                    }),
                    Hit::Ghost => Some(Act::DropGhost { col, scene }),
                    _ => None,
                }
            }
            Drag::Header { col, moved, .. } => {
                if !moved {
                    return None;
                }
                let to = match self.hit(ses, th, x, l.header_y + 1.0) {
                    Hit::Header(c) | Hit::Tint(c) | Hit::Arm(c) => c,
                    Hit::Ghost => ses.cols.len().saturating_sub(1),
                    _ => return None,
                };
                (to != col).then_some(Act::MoveTrack { from: col, to })
            }
            Drag::Route {
                col, x0, y0, moved, ..
            } => {
                if !moved {
                    return Some(Act::AddSend { col, x: x0, y: y0 });
                }
                Some(match self.route_target(ses, th, col, x, y)? {
                    Land::Fx { dest, fx, param } => Act::Sidechain {
                        col,
                        dest,
                        fx,
                        param,
                    },
                    Land::New { dest } => Act::SidechainNew { col, dest },
                    Land::Send { dest } => Act::SendTo { col, dest },
                    Land::Loop { .. } => {
                        Act::Hint("No loop: that track already feeds this one".into())
                    }
                })
            }
            Drag::Knob {
                col,
                fx,
                p,
                v,
                moved,
                ..
            } => moved.then_some(Act::FxKnob {
                col,
                fx,
                p,
                v,
                done: true,
            }),
            Drag::Key {
                col,
                fx,
                v,
                sign,
                moved,
                ..
            } => Some(if moved {
                Act::KeyAmount {
                    col,
                    fx,
                    v: v * sign,
                    done: true,
                }
            } else {
                Act::KeyOpen { col, fx }
            }),
            Drag::Fx {
                col,
                fx,
                part,
                toggle,
                moved,
                ..
            } => {
                if !moved {
                    return Some(match part {
                        _ if toggle => Act::FxBypass { col, fx },
                        Part::FxFold(_) => self.toggle_fold(l, col, fx),
                        Part::FxEar(_) => Act::KeyOpen { col, fx },
                        _ => Act::OpenFx { col, fx },
                    });
                }
                let copy = mods.ctrl;
                let (c2, at) = self.fx_target(ses, th, x, y)?;
                // Lache a sa propre place : rien ne bouge.
                let last = self.shapes.get(col).map_or(0, |g| g.devs.len());
                let same = at == Some(fx) || at == Some(fx + 1) || (at.is_none() && fx + 1 >= last);
                if c2 == col && !copy && same {
                    return None;
                }
                Some(Act::FxMove {
                    from: (col, fx),
                    to: (c2, at),
                    copy,
                })
            }
            Drag::Fader { col, v0, .. } => Some(Act::SetVol {
                col,
                vol: v0,
                done: true,
            }),
            Drag::Pan { col, v0, .. } => Some(Act::SetPan {
                col,
                pan: v0,
                done: true,
            }),
            Drag::Send {
                col,
                k,
                db,
                mute,
                moved,
                ..
            } => Some(if !moved {
                if mute {
                    Act::SendMute { col, k }
                } else {
                    Act::SendOpen { col, k, x, y }
                }
            } else {
                Act::SendVol {
                    col,
                    k,
                    vol: vol_of(db),
                    done: true,
                }
            }),
            Drag::Split { .. } => None,
            Drag::Seam { .. } | Drag::HScroll { .. } | Drag::Handle { .. } => None,
        }
    }

    /// Le signe d'un appareil : ouvert, il se plie ; plie (a la main, ou
    /// faute de place), il s'ouvre et les autres lui font la place.
    fn toggle_fold(&mut self, l: &Layout, col: usize, fx: usize) -> Act {
        let open = self.strip_rows(l, col).iter().any(|r| {
            r.0 == Part::Fx(fx) && r.2 >= ((geo::DEV_HEAD + geo::DEV_BODY) * l.s).round() - 1.0
        });
        if open {
            self.opened.remove(&col);
        } else {
            self.opened.insert(col, fx);
        }
        Act::FxFold {
            col,
            fx,
            fold: open,
        }
    }

    /// La colonne (une vraie piste) sous un point, ou qu'il soit dans la
    /// colonne : son en-tete, ses cases, sa tranche.
    pub fn col_under(&self, ses: &Session, th: &Theme, x: f32, y: f32) -> Option<usize> {
        let c = match self.hit(ses, th, x, y) {
            Hit::Header(c) | Hit::Tint(c) | Hit::Arm(c) | Hit::StopCol(c) | Hit::Strip(c, _) => c,
            Hit::Cell { col, .. } => col,
            _ => return None,
        };
        ses.cols.get(c).filter(|k| !k.held).map(|_| c)
    }

    /// La sortie (ou une ligne d'envoi vide) portee : sa colonne.
    pub fn route_drag(&self) -> Option<usize> {
        match self.drag {
            Some(Drag::Route {
                col, moved: true, ..
            }) => Some(col),
            _ => None,
        }
    }

    /// La case libre ou un clip apporte d'ailleurs arrive (un pattern de la
    /// WorkStation), au point (x, y) : la colonne de sa piste si elle en a
    /// une (`home`), sinon celle sous la souris ; la scene sous la souris
    /// (hors de la grille : la premiere), puis la premiere libre en dessous.
    /// `None` : ni colonne a lui, ni colonne sous la souris.
    pub fn landing(
        &self,
        ses: &Session,
        th: &Theme,
        x: f32,
        y: f32,
        home: Option<usize>,
    ) -> Option<(usize, usize)> {
        let (under, scene) = match self.hit(ses, th, x, y) {
            Hit::Cell { col, scene, .. } => (Some(col), scene),
            Hit::Scene(s) => (None, s),
            _ => (self.col_under(ses, th, x, y), 0),
        };
        let col = home.or(under)?;
        if ses.cols.get(col).is_none_or(|c| c.held) {
            return None;
        }
        Some((col, first_free(ses, col, scene)))
    }

    /// Ce que la touche C colore : ce qui est sous la souris (une case vide :
    /// sa piste).
    pub fn paint_under(&self, ses: &Session) -> Option<Paint> {
        let track = |c: usize| {
            let there = ses.cols.get(c).is_some_and(|k| !k.held);
            there.then_some(Paint::Track(c))
        };
        match self.hover {
            Hit::Cell { col, scene, .. } if ses.clip(col, scene).is_some() => {
                Some(Paint::Cell { col, scene })
            }
            Hit::Cell { col, .. } => track(col),
            Hit::Header(c) | Hit::Tint(c) | Hit::Arm(c) | Hit::StopCol(c) | Hit::Strip(c, _) => {
                track(c)
            }
            Hit::Scene(s) => Some(Paint::Scene(s)),
            _ => None,
        }
    }

    /// Le clavier de l'ancienne Session. `None` : pas a elle (REAPER garde
    /// ses raccourcis, Espace compris).
    pub fn key(&mut self, ses: &Session, th: &Theme, vk: u32, m: Mods) -> Option<Act> {
        if self.pop.is_some() {
            return self.pop_event(&Ev::Key {
                vk,
                mods: m,
                text: None,
            });
        }
        use cp_ui::vk::*;
        let (c, s) = ses.sel;
        let ncols = ses.cols.len().max(1);
        let nsc = ses.scenes.max(1);
        let sel = |col: usize, scene: usize| Some(Act::Select { col, scene });
        let act = match vk {
            LEFT if !m.ctrl => sel((c + ncols - 1) % ncols, s),
            RIGHT if !m.ctrl => sel((c + 1) % ncols, s),
            UP if !m.ctrl => sel(c, (s + nsc - 1) % nsc),
            DOWN if !m.ctrl => sel(c, (s + 1) % nsc),
            PRIOR => sel(c, 0),
            NEXT => {
                let last = (0..ses.scenes)
                    .rev()
                    .find(|&k| ses.clip(c, k).is_some())
                    .unwrap_or(0);
                sel(c, last)
            }
            RETURN if m.shift || m.ctrl => Some(Act::Scene {
                scene: s,
                keep: m.ctrl,
            }),
            RETURN => {
                if ses.clip(c, s).is_some() {
                    Some(Act::Click { col: c, scene: s })
                } else {
                    Some(Act::StopCol(c))
                }
            }
            DELETE => Some(Act::EraseSel),
            ESCAPE => Some(Act::Select { col: c, scene: s }),
            0x43 if m.ctrl && !m.shift => Some(Act::Copy),
            // La touche C de REAPER (les couleurs) : ici, ce qui est sous la
            // souris ; rien dessous, elle reste a REAPER.
            0x43 if !(m.ctrl || m.shift || m.alt || m.win) => {
                let (x, y) = self.mouse;
                (self.paint_under(ses)).map(|what| Act::Colors { what, x, y })
            }
            0x56 if m.ctrl && !m.shift => Some(Act::Paste),
            0x44 if m.ctrl && !m.shift => Some(Act::Duplicate),
            0x49 if m.ctrl && !m.shift => Some(Act::InsertScene(s + 1)),
            0x5A if m.ctrl && !m.shift => Some(Act::UndoErase),
            0x49 if m.ctrl && m.shift => Some(Act::Capture),
            _ => None,
        };
        if let Some(Act::Select { col, scene }) = act {
            self.reveal(th, col, scene);
        }
        act
    }
}

/// La premiere case libre de la colonne `col` a partir de la scene `from`
/// (la rangee du bas est toujours vide : il y en a une).
pub fn first_free(ses: &Session, col: usize, from: usize) -> usize {
    (from..)
        .find(|&s| ses.clip(col, s).is_none())
        .unwrap_or(from)
}

/// Le volume d'un gain lineaire, en dB.
pub fn db_of(vol: f64) -> f64 {
    if vol <= 1e-8 {
        -150.0
    } else {
        20.0 * vol.log10()
    }
}

pub fn vol_of(db: f64) -> f64 {
    if db <= -149.0 {
        0.0
    } else {
        10f64.powf(db / 20.0)
    }
}

pub use draw::Ink;
