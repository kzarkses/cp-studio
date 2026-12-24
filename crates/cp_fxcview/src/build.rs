//! Les elements d'une image : ou est chaque controle, et de quoi il a l'air.
//!
//! La grammaire (2026-11-25, la maquette validee par Cedric) : des cartes
//! posees sur le fond, une marge et une bordure fine ; des icones plutot que
//! des mots, l'explication dans l'infobulle ; des choix segmentes ; le pad
//! sur une grille fixe.

use cp_fxc::links::mod_window;
use cp_fxc::model::{FIGURES, Nav, PState, WALK_SYNCS};
use cp_fxc::mods::{self, Cat};
use cp_fxc::slots::{Band, band_of, color, long_label, short_label, source_center};
use cp_gfx::text::Align;
use cp_gfx::{Color, rgb};
use cp_ui::{Icon, Theme, Tokens};

use crate::osc::Face;
use crate::patch::ZONES;
use crate::{Ctl, Data, PadF, R, View, col};

/// Un arc de modulation sur un bouton : de `lo` a `hi` (0..1, croises pour
/// une profondeur negative).
#[derive(Clone, Debug, PartialEq)]
pub struct Ring {
    pub lo: f64,
    pub hi: f64,
    pub color: Color,
    /// Un arc fin (une source parmi plusieurs).
    pub thin: bool,
    pub dim: bool,
    /// La profondeur de ce lien est modulee (des liens sur lui) : `lo` et
    /// `hi` sont alors ce qu'il parcourt toujours, la fenetre qu'il a a son
    /// plus petit montant.
    pub swell: Option<Swell>,
}

/// Une modulation modulee (la maquette ModPopup) : l'anneau respire entre
/// la fenetre de son plus petit montant (l'arc plein, un fantome dedans) et
/// celle de son plus grand (un fantome dehors). `now` : la fenetre de
/// l'instant, que la source du montant mene (elle respire avec elle).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Swell {
    /// La fenetre au plus grand montant (bas, haut).
    pub max: (f64, f64),
    /// La fenetre de l'instant.
    pub now: (f64, f64),
}

/// Les polices : les roles de texte des jetons (`cp_ui::tokens`).
pub(crate) use cp_ui::Role as F;

/// Les fonds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shade {
    /// Les barres du haut et du bas.
    Bar,
    /// Le fond de la fenetre.
    Zone,
    /// Un panneau seul : coins ronds (6), bordure fine.
    Card,
    /// Un panneau sous ses onglets : le haut droit, le bas rond.
    Sheet,
    /// Un creux (un champ, un affichage).
    Sunk,
    /// La bande de titre d'un panneau (`fx` : celle d'une carte d'effet) :
    /// ses coins du haut suivent ceux de sa carte.
    Head { fx: bool },
    /// Une bande dans un panneau, une carte d'effet (5 px, bordure fine).
    Well,
    /// Une bande choisie (la couche du haut) : son bord d'accent.
    Lit,
    /// La ou l'on depose un en-tete d'effet (tirets).
    Drop,
    /// Une teinte donnee (une case suivie, menee par la source survolee).
    Tint(Color),
    /// Un fond commun de cases (la barre du haut) : 4 px, sans bord.
    Group,
    /// Une teinte plate dans une carte d'effet : ses coins (`Corners`) suivent
    /// ceux de la carte quand elle en touche le bas.
    Flat(Color, u8),
    /// Un trait plein de la couleur des bords (le trait sous les onglets).
    Rule,
    /// Un bord seul, par-dessus une carte (une tuile du lot d'effets).
    Edge(Color),
    /// Rien (une carte d'avant, dont le fond est celui du module).
    Nothing,
}

/// Les sortes de puce (la maquette : chacune a sa police, son rayon, son
/// fond eteint ; allumee, l'accent).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chip {
    /// Une puce posee (PLAY, + Layer) : 11 / 400, 4 px.
    Raised,
    /// ON / OFF : 11 / 700, 4 px.
    Power,
    /// Un axe de ROLL : 10 / 700, 3 px.
    Axis,
    /// Un numero de pattern : creuse, 10 px, 3 px.
    Cell,
    /// X / Y d'une rangee : creuse, 10 px, 3 px.
    Pair,
    /// Un interrupteur en capitales (ON, HOLD, LOOP de la Source) : 10 / 700
    /// espace, 4 px.
    Caps,
}

/// Le ton d'un bouton.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Normal,
    Accent,
    Amber,
    Danger,
    /// Un interrupteur trace (le globe d'un modulateur) : allume, un bord et
    /// une icone d'accent sur un fond transparent.
    Outline,
    /// L'alimentation d'un modulateur (la maquette) : allumee, l'accent
    /// plein ; eteinte, tracee comme [`Tone::Outline`].
    Power,
    /// Une case de la barre du haut (le fond des groupes) ; `on` : rouge.
    Bar,
    /// Une icone discrete sans fond (retirer, eteindre) : le texte estompe,
    /// une case posee au survol.
    Quiet,
    /// [`Tone::Quiet`] allumee : l'icone d'accent, toujours sans fond (la
    /// punaise d'un effet).
    Lit,
    /// Une icone sur une case posee et bordee (retourner, effacer une
    /// forme) : celle d'un bouton nomme.
    Raised,
}

/// L'aspect d'un element.
#[derive(Clone, Debug, PartialEq)]
pub enum Look {
    /// Le son d'une couche (la maquette : bord en tirets, une petite onde,
    /// son nom).
    Sample {
        name: String,
    },
    /// Une puce qui ouvre un menu (la maquette : son nom et une fleche) ;
    /// `small` : 20 px, 10 px, 3 px d'arrondi (la rangee des patterns).
    Menu {
        label: String,
        on: bool,
        enabled: bool,
        small: bool,
    },
    /// Un onglet d'un groupe de panneaux (la maquette).
    Tab {
        label: String,
        active: bool,
        /// La place du petit de de ROLL, a droite du nom (px ; 0 : aucun).
        die: f32,
    },
    Panel(Shade),
    /// Une couture entre deux panneaux (`row` : ils sont cote a cote) et sa
    /// poignee ; `grab` px de chaque cote ne se dessinent pas, ils la
    /// prennent ; `on` : sous la souris, ou tiree.
    Seam {
        row: bool,
        grab: f32,
        on: bool,
    },
    /// Une zone qui defile (son rectangle visible ; rien a dessiner).
    Clip(u8),
    Text {
        s: String,
        font: F,
        color: Color,
        align: Align,
    },
    Button {
        label: String,
        icon: Option<Icon>,
        on: bool,
        enabled: bool,
        tone: Tone,
    },
    /// Une part d'un choix segmente (les coins du dehors arrondis).
    Seg {
        label: String,
        icon: Option<Icon>,
        sel: bool,
        first: bool,
        last: bool,
        font: F,
    },
    /// Le champ d'un preset ou d'un snapshot.
    Field {
        text: String,
        modified: bool,
        muted: bool,
    },
    Knob {
        /// La valeur que le geste change (la base), 0..1.
        v: f64,
        /// La profondeur que Alt + glisser change (signee).
        depth: f64,
        bipolar: bool,
        enabled: bool,
        rings: Vec<Ring>,
        /// La valeur jouee (le point sur l'anneau).
        live: Option<f64>,
        label: String,
        value: String,
        /// Pulse dans cette couleur (la source survolee la mene).
        hl: Option<Color>,
        /// Le diametre du dessin. Un bouton nomme dont la taille est celle
        /// de sa case (ceux de [`B::knob`]) s'arrete a 32 px ; une taille
        /// posee plus petite que sa case est tenue (un device : 40).
        size: f32,
        /// Un parametre que FX Constellation ne suit pas, un reglage sans
        /// effet a cet instant : estompe.
        dim: bool,
        /// Le cadran, ou un nombre (les memes gestes).
        face: Face,
    },
    /// Un element des oscillateurs de la Source.
    Osc(crate::osc::OLook),
    Fader {
        v: f64,
        label: String,
        enabled: bool,
        /// Une profondeur signee (la maquette : une barre de 10 px remplie
        /// depuis le milieu, dans la couleur de la source).
        bi: Option<Color>,
    },
    Range {
        lo: f64,
        hi: f64,
    },
    Pad(PadLook),
    /// Une pastille de source.
    Dot {
        color: Color,
        hollow: bool,
    },
    /// Une pastille qu'on tire, de `d` px au milieu d'une prise plus large.
    DotGrip {
        color: Color,
        hollow: bool,
        d: f32,
    },
    /// Le glyphe du mode d'une forme (vrai : une boucle ; faux : une
    /// enveloppe).
    ModeGlyph {
        loops: bool,
        color: Color,
    },
    /// Une tuile de modulateur : sa petite onde (les vrais points d'une
    /// forme ; vide : le dessin de sa source), le glyphe de son mode (vrai
    /// une boucle, faux une enveloppe), sa tete de lecture. `idle` : une
    /// place vide (rien sur la piste), un contour sans fond.
    Tile {
        title: String,
        color: Color,
        on: bool,
        count: usize,
        pts: Vec<(f32, f32)>,
        glyph: Option<bool>,
        phase: Option<(f32, f32)>,
        sel: bool,
        hl: bool,
        idle: bool,
    },
    Steps {
        n: u8,
        vals: Vec<f64>,
        len: u8,
        play: Option<u8>,
        origin: f64,
        color: Color,
        bools: bool,
    },
    /// Une voie du sequenceur ouverte en grand (`panels::LaneLook`).
    SeqLane(Box<crate::panels::LaneLook>),
    Chip {
        label: String,
        on: bool,
        standby: bool,
        amber: bool,
        enabled: bool,
        kind: Chip,
    },
    /// Le dessin d'une bande de la Source (voir [`Disp`]).
    Display(Box<Disp>),
    /// Une courbe (forme d'onde, enveloppe) : des points 0..1.
    Curve {
        pts: Vec<(f32, f32)>,
        color: Color,
        level: Option<f32>,
    },
    Key {
        black: bool,
        lit: bool,
    },
    Sep,
    /// L'affichage d'un device maison (`devdisp::DevLook`, refait seulement
    /// quand il change ; deux images le partagent) ; `off` : l'effet est
    /// contourne (tout s'estompe) ; `small` : la ligne d'un device replie.
    Device {
        look: std::sync::Arc<crate::devdisp::DevLook>,
        off: bool,
        small: bool,
    },
    /// La poignee d'un device (six points) : la tirer change sa place dans
    /// la chaine.
    Grip,
    /// Le petit signe d'une famille d'effets : un chemin SVG de 12 x 12,
    /// trace (`cp_fxc::house::Cat::glyph`).
    Sign {
        path: &'static str,
        color: Color,
    },
    /// Le curseur horizontal d'un device (la maquette : une piste de 6 px,
    /// l'accent jusqu'a la valeur, un pouce clair de 6 x 14).
    Slider {
        v: f64,
        enabled: bool,
    },
    /// La pastille X / Y / N d'une rangee sans texte (une source : son nom).
    SrcLabel {
        dots: Vec<(Color, bool)>,
        label: String,
    },
    /// Un interrupteur a icone (une forme, un axe de ROLL).
    IconChip {
        icon: Icon,
        on: bool,
        enabled: bool,
        /// La couleur allumee (sinon l'accent).
        color: Option<Color>,
    },
    /// Un axe du pad : sa valeur, ce qui le mene.
    Pill {
        color: Color,
        label: String,
        driven: bool,
    },
    /// Le curseur d'une barre de defilement (debut, longueur dans la piste ;
    /// tire en ce moment).
    Scroll {
        pos: f32,
        len: f32,
        active: bool,
    },
    /// Le champ de recherche : son texte et son curseur (la comparaison des
    /// images voit la frappe).
    Search {
        focus: bool,
        text: String,
        caret: (usize, usize),
    },
    /// Un message dans une pastille (le toast).
    Badge {
        text: String,
        color: Color,
    },
    /// Le compte d'une carte d'effet (la maquette : une pilule creuse, la
    /// valeur vive quand des parametres sont suivis).
    Count {
        text: String,
        lit: bool,
    },
    /// La valeur d'un petit bouton sans nom, en bulle au-dessus de lui : un
    /// element a elle, pose en dernier (rien ne la recouvre), hors de toute
    /// zone qui defile (rien ne la coupe).
    Bubble {
        text: String,
    },
    /// Une icone posee (decor).
    Glyph {
        icon: Icon,
        color: Color,
    },
    /// Le voile du grand editeur : la WorkStation estompee dessous.
    Scrim,
    /// L'ombre portee d'une carte posee par-dessus (le grand editeur) :
    /// l'element couvre toute l'ombre, la carte est `card`.
    Shadow {
        card: R,
    },
    /// Le dessin du grand editeur (`big::AreaLook`, refait seulement quand
    /// il change ; deux images le partagent).
    ShapeArea(std::sync::Arc<crate::big::AreaLook>),
    /// Le puits de la bande AMP (`amp::AmpLook`, refait seulement quand il
    /// change ; deux images le partagent).
    AmpWell(std::sync::Arc<crate::amp::AmpLook>),
    /// La puce du preset de l'ampli (la maquette : un point d'accent quand
    /// la forme est dessinee, le nom, la fleche au bout).
    AmpPreset {
        label: String,
        drawn: bool,
    },
    /// La tete de lecture du grand editeur : son x, la sortie (y), le haut
    /// et le bas de son trait (a l'ecran).
    ShapeHead {
        x: f32,
        y: f32,
        top: f32,
        bottom: f32,
        color: Color,
    },
    /// La forme d'un modulateur en grand, et ou il en est.
    Wave {
        pts: Vec<(f32, f32)>,
        color: Color,
        phase: Option<(f32, f32)>,
    },
    /// PATCH : le champ (un creux et sa grille de points) : le coin de la
    /// grille a l'ecran et son pas.
    Grid {
        ox: f32,
        oy: f32,
        step: f32,
    },
    /// PATCH : la carte d'un noeud (la hauteur de sa bande de titre) ;
    /// choisie, un bord d'accent.
    Node {
        sel: bool,
        head: f32,
    },
    /// PATCH : le voile d'un noeud estompe (un autre objet est choisi).
    Veil,
    /// PATCH : un port (son rond ; sa lueur quand ROLL le montre).
    Port {
        ring: Color,
        fill: Color,
        r: f32,
        glow: Option<Color>,
        alpha: f32,
    },
    /// PATCH : un cable (ses points a l'ecran).
    Cable {
        pts: Vec<(f32, f32)>,
        color: Color,
        width: f32,
        dash: bool,
        halo: bool,
        alpha: f32,
    },
    /// PATCH : la poignee de profondeur d'un cable, et sa valeur.
    Handle {
        color: Color,
        ring: bool,
        alpha: f32,
    },
    Tag {
        text: String,
        color: Color,
        alpha: f32,
    },
    /// PATCH : l'apercu du sequenceur (ses pas, leurs hauteurs, le pas
    /// joue).
    SeqMini {
        trig: Vec<bool>,
        pitch: Vec<f32>,
        play: Option<u8>,
    },
    /// PATCH : une petite courbe (une sortie des notes ; y vers le haut).
    Spark {
        pts: Vec<(f32, f32)>,
        color: Color,
    },
    /// PATCH : le vu-metre de la sortie (la crete, lineaire).
    Meter {
        peak: f32,
    },
    /// PATCH : la reponse d'un effet maison (x et y de 0 a 1, y vers le
    /// bas) : la bande que la modulation parcourt, le repere de coupure.
    Response {
        line: Vec<(f32, f32)>,
        band: Option<(f32, f32)>,
        mark: Option<f32>,
    },
    /// PATCH : le petit pad (son point, sa zone).
    MiniPad {
        x: f64,
        y: f64,
        zone: Option<[f64; 4]>,
    },
    /// La palette : une rangee (`head` : 0 un objet, 1 une famille, 2 un
    /// sous-titre).
    Pal {
        label: String,
        icon: Option<Icon>,
        color: Color,
        indent: f32,
        count: String,
        head: u8,
        open: bool,
        enabled: bool,
        plus: bool,
    },
    /// La recherche de la palette.
    Find {
        focus: bool,
        text: String,
        caret: (usize, usize),
    },
    /// La legende du champ (Audio, MIDI, Modulation, Pad X / Y, Roll,
    /// Depth).
    Legend {
        modc: Color,
        padx: Color,
        pady: Color,
    },
    /// Un lien en puce (l'inspecteur de PATCH) : son point, son nom.
    LinkChip {
        label: String,
        color: Color,
    },
    /// Le popover d'un bouton module, ou le plateau de ses puces (la
    /// maquette ModPopup) : la carte, sa bande de titre (`head` px ; 0 :
    /// aucune), son bec (`caret` : son x dans la carte ; `up` : en haut,
    /// vers le bouton au-dessus ; sinon en bas) ; `tray` : le plateau (un
    /// creux).
    ModCard {
        head: f32,
        caret: f32,
        up: bool,
        tray: bool,
    },
    /// L'ombre d'un popover (celle des menus) : l'element la couvre, la
    /// carte est `card`.
    PopShadow {
        card: R,
    },
    /// Un montant signe, -1..1 (la maquette : une piste de 6 px remplie
    /// depuis le milieu dans la couleur de la source, un trait au milieu, le
    /// pouce).
    Amount {
        v: f64,
        color: Color,
        enabled: bool,
    },
    /// Le coude d'une rangee de lien sur un lien ; `arrow` : la fleche de
    /// son montant.
    Elbow {
        arrow: bool,
    },
    /// RANGE du popover.
    ModRange(Box<crate::modpop::RangeLook>),
    /// ROLL partout : les marques d'un bouton, le menu d'un bouton, les
    /// reglages, la zone ROLL du Pad (`rollui::RLook`).
    Roll(Box<crate::rollui::RLook>),
    /// La ligne CHORDS et ses fenetres (`chordui::CLook`).
    Chord(Box<crate::chordui::CLook>),
    /// Les motifs de base d'une voie (`seqpats::MLook`).
    Motif(Box<crate::seqpats::MLook>),
    /// Le panneau CHORDS (`chordpad::PLook`).
    Play(Box<crate::chordpad::PLook>),
    /// Une puce ou lacher une pastille (un lien du bouton vise) : son point,
    /// « Shape 1 · 35 % ».
    DropChip {
        label: String,
        color: Color,
    },
}

/// Le dessin d'une bande de la Source (la maquette : un creux de 4 px et
/// des couches posees dans une boite de 300 x 60 etiree). Les points vont de
/// 0 a 1, x vers la droite, y vers le BAS.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Disp {
    /// Les cases des voix : (nombre, permises, qui sonnent).
    pub cells: Option<(u8, u8, u8)>,
    /// La plage jouee d'un son (x0, x1), teintee d'accent.
    pub region: Option<(f32, f32)>,
    /// Les barres du son : la crete (0..1) par colonne.
    pub bars: Vec<f32>,
    /// Les barres estompees (GRAIN) plutot que l'accent sombre (SAMPLE).
    pub bars_dim: bool,
    /// Des traits estompes (les images d'une table d'ondes).
    pub dim: Vec<Vec<(f32, f32)>>,
    /// Le trait d'accent.
    pub line: Vec<(f32, f32)>,
    /// Une boucle et son fondu : des traits clairs.
    pub fades: Vec<[(f32, f32); 2]>,
    /// Les reperes ambre : (x, y0, y1).
    pub marks: Vec<(f32, f32, f32)>,
    /// Les grains : (x, y, rayon en px a 100 %).
    pub dots: Vec<(f32, f32, f32)>,
    /// Ce qui joue (une ligne claire, y vers le bas).
    pub level: Option<f32>,
    /// La petite (la ligne d'une bande fermee) : 3 px d'arrondi, un trait
    /// de 1,6, ni plage ni reperes.
    pub small: bool,
}

/// Ce que le pad dessine.
#[derive(Clone, Debug, PartialEq)]
pub struct PadLook {
    pub x: f64,
    pub y: f64,
    pub ax: f64,
    pub ay: f64,
    pub zone: Option<[f64; 4]>,
    pub grains: Vec<(f64, f64)>,
    pub grid: u8,
    pub drive_x: Option<Color>,
    pub drive_y: Option<Color>,
    pub figure: Option<Vec<(f64, f64)>>,
    /// Le pad bouge seul (marche, figure).
    pub runs: bool,
    /// Le sillage, du plus ancien au plus recent : (x, y, vie qui reste
    /// 0..1, debut d'un trait).
    pub trail: Vec<(f64, f64, f32, bool)>,
    /// Les sauts : (de x, de y, a x, a y, avancement 0..1).
    pub jumps: Vec<(f64, f64, f64, f64, f32)>,
}

/// Un element de l'image.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub r: R,
    pub ctl: Ctl,
    pub look: Look,
    pub tip: String,
    /// La zone qui defile qui le coupe.
    pub clip: Option<u8>,
}

/// Le constructeur : pose les elements, une zone a la fois.
pub(crate) struct B<'a> {
    pub items: Vec<Item>,
    pub th: &'a Theme,
    /// Les jetons de dessin du theme (une seule source).
    pub tk: Tokens,
    pub clip: Option<u8>,
    /// Le decalage vertical de la zone qui defile.
    pub dy: f32,
}

impl<'a> B<'a> {
    /// Un constructeur sans element.
    pub fn bare(th: &'a Theme) -> B<'a> {
        B {
            items: Vec::new(),
            th,
            tk: Tokens::of(th),
            clip: None,
            dy: 0.0,
        }
    }
}

impl B<'_> {
    pub fn s(&self, v: f32) -> f32 {
        self.th.s(v)
    }
    /// Une pastille de `d` px centree en `at`, qu'on tire sur un bouton : sa
    /// prise fait `side` px de cote.
    pub fn grip(
        &mut self,
        at: (f32, f32),
        d: f32,
        side: f32,
        ctl: Ctl,
        color: Color,
        hollow: bool,
    ) {
        self.push(
            R::new(at.0 - side / 2.0, at.1 - side / 2.0, side, side),
            ctl,
            Look::DotGrip { color, hollow, d },
            "Drag onto a knob to modulate it",
        );
    }

    pub fn push(&mut self, r: R, ctl: Ctl, look: Look, tip: &str) {
        // Pose sur des pixels entiers (la disposition est fractionnaire) :
        // le fond et le bord d'un element tombent sur les memes pixels, un
        // bord ne s'etale plus sur deux (flou).
        let (x0, y0) = (r.x.round(), (r.y - self.dy).round());
        let (x1, y1) = ((r.x + r.w).round(), (r.y - self.dy + r.h).round());
        let r = R::new(x0, y0, (x1 - x0).max(0.0), (y1 - y0).max(0.0));
        self.items.push(Item {
            r,
            ctl,
            look,
            tip: tip.to_string(),
            clip: self.clip,
        });
    }
    pub fn panel(&mut self, r: R, sh: Shade) {
        self.push(r, Ctl::None, Look::Panel(sh), "");
    }
    /// Le rectangle qu'un element pose en `r` aura a l'ecran (le defilement
    /// retire, des pixels entiers : comme [`B::push`]).
    pub fn placed(&self, r: R) -> R {
        let (x0, y0) = (r.x.round(), (r.y - self.dy).round());
        let (x1, y1) = ((r.x + r.w).round(), (r.y - self.dy + r.h).round());
        R::new(x0, y0, (x1 - x0).max(0.0), (y1 - y0).max(0.0))
    }
    pub fn text(&mut self, r: R, s: &str, font: F, color: Color, align: Align) {
        self.push(
            r,
            Ctl::None,
            Look::Text {
                s: s.to_string(),
                font,
                color,
                align,
            },
            "",
        );
    }
    pub fn button(&mut self, r: R, ctl: Ctl, label: &str, icon: Option<Icon>, on: bool, tip: &str) {
        self.push(
            r,
            ctl,
            Look::Button {
                label: label.to_string(),
                icon,
                on,
                enabled: true,
                tone: Tone::Normal,
            },
            tip,
        );
    }
    /// Un bouton d'icone seule.
    pub fn icon_btn(&mut self, r: R, ctl: Ctl, icon: Icon, on: bool, tip: &str) {
        self.button(r, ctl, "", Some(icon), on, tip);
    }
    #[allow(clippy::too_many_arguments)]
    pub fn button_ex(
        &mut self,
        r: R,
        ctl: Ctl,
        label: &str,
        icon: Option<Icon>,
        on: bool,
        enabled: bool,
        tone: Tone,
        tip: &str,
    ) {
        self.push(
            r,
            ctl,
            Look::Button {
                label: label.to_string(),
                icon,
                on,
                enabled,
                tone,
            },
            tip,
        );
    }
    /// Une puce qui ouvre un menu (son nom et une fleche).
    pub fn menu(&mut self, r: R, ctl: Ctl, label: &str, on: bool, enabled: bool, tip: &str) {
        self.push(
            r,
            ctl,
            Look::Menu {
                label: label.to_string(),
                on,
                enabled,
                small: false,
            },
            tip,
        );
    }
    /// La largeur d'une puce de menu pour son nom (la maquette : 7 px, le
    /// nom, 4, la fleche de 8, 7 px).
    pub fn menu_w(&self, label: &str) -> f32 {
        (self.tk.text_w(F::Label, label) + self.s(26.0) + 2.0).ceil()
    }
    /// Une puce ; ON / OFF sont des interrupteurs d'alimentation (gras).
    pub fn chip(&mut self, r: R, ctl: Ctl, label: &str, on: bool, enabled: bool, tip: &str) {
        let kind = if matches!(label, "ON" | "OFF") {
            Chip::Power
        } else {
            Chip::Raised
        };
        self.chip_k(r, ctl, label, on, enabled, kind, tip);
    }
    #[allow(clippy::too_many_arguments)]
    pub fn chip_k(
        &mut self,
        r: R,
        ctl: Ctl,
        label: &str,
        on: bool,
        enabled: bool,
        kind: Chip,
        tip: &str,
    ) {
        self.push(
            r,
            ctl,
            Look::Chip {
                label: label.to_string(),
                on,
                standby: false,
                amber: false,
                enabled,
                kind,
            },
            tip,
        );
    }
    /// La largeur d'une puce nommee (10 px de chaque cote et son bord).
    pub fn chip_w(&self, label: &str, font: F) -> f32 {
        self.chip_w_pad(label, font, 10.0)
    }
    /// La largeur d'une puce nommee, `pad` px de chaque cote et son bord.
    pub fn chip_w_pad(&self, label: &str, font: F, pad: f32) -> f32 {
        (self.tk.text_w(font, label) + 2.0 * self.s(pad) + 2.0).ceil()
    }
    pub fn icon_chip(&mut self, r: R, ctl: Ctl, icon: Icon, on: bool, tip: &str) {
        self.push(
            r,
            ctl,
            Look::IconChip {
                icon,
                on,
                enabled: true,
                color: None,
            },
            tip,
        );
    }
    pub fn glyph(&mut self, r: R, icon: Icon, color: Color) {
        self.push(r, Ctl::None, Look::Glyph { icon, color }, "");
    }
    /// Un choix segmente a icones (et etiquettes, vides si l'icone suffit),
    /// en parts egales.
    pub fn seg_ic(
        &mut self,
        r: R,
        parts: &[(Option<Icon>, &str)],
        sel: usize,
        ctl: impl Fn(usize) -> Ctl,
        tips: &[&str],
    ) {
        let n = parts.len().max(1) as f32;
        let pw = (r.w / n).floor();
        let ws: Vec<f32> = (0..parts.len())
            .map(|i| {
                if i + 1 == parts.len() {
                    r.w - pw * i as f32
                } else {
                    pw
                }
            })
            .collect();
        let font = seg_font(parts.iter().map(|p| p.1));
        self.seg_at(r.x, r.y, r.h, parts, &ws, sel, ctl, tips, font);
    }
    /// La largeur naturelle d'un choix segmente (chaque part : son nom et
    /// `pad` de chaque cote).
    pub fn seg_widths(&self, labels: &[&str], font: F, pad: f32) -> Vec<f32> {
        labels
            .iter()
            .map(|l| (self.tk.text_w(font, l) + 2.0 * self.s(pad) + 2.0).ceil())
            .collect()
    }
    /// Un choix segmente aux largeurs donnees ; rend son bord droit.
    #[allow(clippy::too_many_arguments)]
    pub fn seg_at(
        &mut self,
        x: f32,
        y: f32,
        h: f32,
        parts: &[(Option<Icon>, &str)],
        ws: &[f32],
        sel: usize,
        ctl: impl Fn(usize) -> Ctl,
        tips: &[&str],
        font: F,
    ) -> f32 {
        let mut x = x;
        for (i, (ic, l)) in parts.iter().enumerate() {
            let w = ws.get(i).copied().unwrap_or(0.0);
            self.push(
                R::new(x, y, w, h),
                ctl(i),
                Look::Seg {
                    label: l.to_string(),
                    icon: *ic,
                    sel: i == sel,
                    first: i == 0,
                    last: i + 1 == parts.len(),
                    font,
                },
                tips.get(i).copied().unwrap_or(""),
            );
            x += w;
        }
        x
    }
    #[allow(clippy::too_many_arguments)]
    pub fn knob(
        &mut self,
        r: R,
        ctl: Ctl,
        v: f64,
        label: &str,
        value: &str,
        enabled: bool,
        bipolar: bool,
        tip: &str,
    ) {
        self.push(
            r,
            ctl,
            Look::Knob {
                v,
                depth: 0.0,
                bipolar,
                enabled,
                rings: Vec::new(),
                live: None,
                label: label.to_string(),
                value: value.to_string(),
                hl: None,
                size: r.w.min(r.h),
                dim: false,
                face: Face::Dial,
            },
            tip,
        );
    }
    /// Le petit bouton de la maquette (« mini ») : 20 px dans sa case, sans
    /// nom ; sa valeur en bulle au survol.
    #[allow(clippy::too_many_arguments)]
    pub fn mini_knob(
        &mut self,
        r: R,
        ctl: Ctl,
        v: f64,
        value: &str,
        enabled: bool,
        bipolar: bool,
        tip: &str,
    ) {
        self.knob(r, ctl, v, "", value, enabled, bipolar, tip);
        if let Some(Item {
            look: Look::Knob { size, .. },
            ..
        }) = self.items.last_mut()
        {
            *size = self.tk.s(20.0);
        }
    }
}

/// La police d'un choix segmente : en capitales, celle des modes (10 / 700,
/// espacee) ; sinon celle des puces.
pub(crate) fn seg_font<'a>(labels: impl Iterator<Item = &'a str>) -> F {
    let (mut upper, mut lower) = (false, false);
    for l in labels {
        upper |= l.chars().any(char::is_uppercase);
        lower |= l.chars().any(char::is_lowercase);
    }
    if upper && !lower { F::Seg } else { F::Label }
}

/// L'ambre de la maquette (un preset modifie, un effet contourne).
pub(crate) fn amber() -> Color {
    rgb(0xe8, 0xa3, 0x3d)
}

fn accent8(th: &Theme) -> (u8, u8, u8) {
    let c = th.accent;
    (c.r, c.g, c.b)
}

/// La couleur d'une source dans ce theme.
pub(crate) fn src_color(th: &Theme, slot: i32) -> Color {
    col(color(slot, accent8(th)))
}

/// La couleur d'une source, d'apres les jetons (leur accent est celui du
/// theme).
pub(crate) fn src_color_tk(tk: &Tokens, slot: i32) -> Color {
    let a = tk.c.accent;
    col(color(slot, (a.r, a.g, a.b)))
}

/// Le nom d'une source : celui de son modulateur (de la piste, ou la copie
/// d'un global), sinon le nom de sa source (« SEQ A », « Macro 2 »).
pub(crate) fn label_of(d: &Data, slot: i32) -> String {
    d.mods
        .iter()
        .find(|m| m.slot == Some(slot))
        .map(|m| m.name.clone())
        .unwrap_or_else(|| match Cat::of(slot) {
            Some(_) if crate::shapes::amp_source(d) == Some((slot, false)) => mods::AMP_NAME.into(),
            Some(_) => mods::default_name(slot),
            None => long_label(slot),
        })
}

/// Les panneaux de la WorkStation : (nom, titre, icone). Leur rang est celui
/// de [`Ctl::PanelTab`].
pub(crate) const PANELS: [(&str, &str, Icon); 8] = [
    ("source", "Source", Icon::AudioLines),
    ("mods", "Modulators", Icon::Activity),
    ("constellation", "Constellation", Icon::Move),
    ("macros", "Macros", Icon::SlidersVertical),
    ("seq", "Sequencer", Icon::Grid),
    ("fx", "Effects", Icon::List),
    ("keys", "Keyboard", Icon::Piano),
    ("chords", "Chords", Icon::Music),
];

/// La place minimale d'un panneau (px a 100 %).
fn panel_min(name: &str) -> (f32, f32) {
    match name {
        "source" => (280.0, 300.0),
        "mods" => (230.0, 220.0),
        "constellation" => (240.0, 260.0),
        "macros" => (220.0, 110.0),
        "seq" => (320.0, 150.0),
        "chords" => (320.0, 150.0),
        "fx" => (280.0, 140.0),
        "keys" => (240.0, 64.0),
        _ => (120.0, 80.0),
    }
}

/// Le corps de la vue (sous la barre de commande, au-dessus de la ligne
/// d'information).
pub(crate) fn ws_body(v: &View, w: f32, h: f32) -> R {
    let s = |x: f32| (x * v.scale).round();
    let (bar_h, foot) = ws_bars(v, w, h);
    let gap = s(6.0);
    R::new(
        gap,
        bar_h + gap,
        (w - 2.0 * gap).max(0.0),
        (h - bar_h - foot - 2.0 * gap).max(0.0),
    )
}

/// La hauteur de la barre du haut (6 px de marge et 32 de barre, deux rangees
/// si la fenetre est etroite) et celle du pied (les onglets du docker,
/// seulement quand ils sont montres).
pub(crate) fn ws_bars(v: &View, w: f32, h: f32) -> (f32, f32) {
    let s = |x: f32| (x * v.scale).round();
    let row = s(32.0);
    let bar_h = s(6.0) + if w < s(820.0) { 2.0 * row } else { row };
    let foot = if v.dock.shown {
        v.dock.bounds(w, h, v.scale).3 + s(4.0)
    } else {
        0.0
    };
    (bar_h, foot)
}

/// La disposition des panneaux posee dans la vue.
pub(crate) fn ws_solve(v: &View, w: f32, h: f32) -> cp_ui::layout::Solved {
    let body = ws_body(v, w, h);
    let sc = v.scale.max(0.1);
    let min = |n: &str| {
        let (a, b) = panel_min(n);
        (a * sc, b * sc)
    };
    v.layout.solve(
        cp_ui::pop::R::new(body.x, body.y, body.w, body.h),
        &min,
        (28.0 * sc).round(),
        (6.0 * sc).round(),
    )
}

pub(crate) fn build(v: &View, d: &Data, th: &Theme, w: f32, h: f32) -> (Vec<Item>, [f32; ZONES]) {
    let mut b = B {
        items: Vec::with_capacity(512),
        th,
        tk: Tokens::of(th),
        clip: None,
        dy: 0.0,
    };
    let tk = b.tk;
    let mut content = [0.0f32; ZONES];
    b.panel(R::new(0.0, 0.0, w, h), Shade::Zone);
    // Un effet seul dans sa fenetre (la Session l'ouvre) : lui, rien d'autre.
    if v.solo {
        crate::device::solo_page(&mut b, v, d, w, h);
        return (b.items, content);
    }
    let (bar_h, foot) = ws_bars(v, w, h);
    let (row, two) = (tk.h.bar, bar_h > b.s(40.0));
    command_bar(&mut b, v, d, w, row, two);
    let Some(_) = d.track else {
        let r = R::new(0.0, bar_h, w, h - bar_h - foot);
        b.text(
            R::new(r.x, r.cy() - b.s(14.0), r.w, b.s(20.0)),
            "No track selected",
            F::Strong,
            tk.c.dim,
            Align::Center,
        );
        toast(&mut b, d, h - foot);
        value_bubble(&mut b, v, d, w, h);
        return (b.items, content);
    };
    if let Some(blank) = &d.blank {
        let body = R::new(0.0, bar_h, w, h - bar_h - foot);
        crate::start::page(&mut b, v, d, body, blank);
        toast(&mut b, d, h - foot);
        value_bubble(&mut b, v, d, w, h);
        return (b.items, content);
    }
    // PATCH : la meme piste, les memes objets, en graphe.
    if v.patch.on {
        let content = crate::patch_build::build(&mut b, v, d);
        scroll_bars(&mut b, v, &content);
        // Le grand editeur, par-dessus (ses boutons s'habillent avec les
        // autres).
        if v.big.is_open() {
            crate::big::overlay(&mut b, v, d, w, h);
        }
        dress_internal(&mut b.items, v, d, th);
        crate::modpop::overlay(&mut b, v, d, w, h);
        crate::rollui::overlay(&mut b, v, d, w, h);
        toast(&mut b, d, h - foot);
        value_bubble(&mut b, v, d, w, h);
        return (b.items, content);
    }
    let solved = ws_solve(v, w, h);
    for g in &solved.groups {
        // Un panneau seul : une carte et sa bande de titre (qu'on tire
        // comme un onglet). Plusieurs : les onglets de la maquette, le trait
        // de leur barre, la carte dessous (le haut droit).
        let single = g.panels.len() == 1;
        let c = if single {
            let card = R::new(
                g.content.x,
                g.bar.y,
                g.content.w,
                g.content.bottom() - g.bar.y,
            );
            b.panel(card, Shade::Card);
            let name = g.panels[0].as_str();
            let i = PANELS.iter().position(|p| p.0 == name).unwrap_or(0);
            let hr = R::new(card.x + 1.0, card.y + 1.0, card.w - 2.0, tk.h.head + 1.0);
            b.push(
                hr,
                Ctl::PanelTab(i as u8),
                Look::Panel(Shade::Head { fx: false }),
                "Drag: move it beside or into another group · right-click: panels",
            );
            let label = tab_label(name);
            let tx = hr.x + tk.inset.head_x;
            let lw = (tk.text_w(F::Caps, label) + 2.0).ceil();
            let mut right = hr.right() - tk.inset.head_x;
            // Le petit de : le caractere de ROLL touche-t-il ce panneau.
            if let Some(a) = crate::kindui::area_of_panel(name) {
                let dw = tk.s(24.0);
                right = hr.right() - tk.s(4.0) - dw;
                let r = R::new(right, hr.y, dw, hr.h - 1.0);
                crate::kindui::area_die(&mut b, d, r, a);
            }
            b.text(
                R::new(tx, hr.y, lw.min(right - tx), hr.h - 1.0),
                label,
                F::Caps,
                tk.c.label,
                Align::Left,
            );
            // La gamme que ROLL suit.
            if name == "seq" && d.seq.is_some() {
                let gx = tx + lw + tk.sp.x8;
                b.text(
                    R::new(gx, hr.y, (right - gx).max(0.0), hr.h - 1.0),
                    &crate::kindui::scale_name(d),
                    F::Label,
                    tk.c.dim,
                    Align::Left,
                );
            }
            R::new(
                card.x + 1.0,
                hr.bottom(),
                card.w - 2.0,
                (card.bottom() - 1.0 - hr.bottom()).max(0.0),
            )
        } else {
            let card = R::new(g.content.x, g.content.y, g.content.w, g.content.h);
            b.panel(card, Shade::Sheet);
            b.panel(
                R::new(g.bar.x, g.bar.y + tk.h.tab, g.bar.w, 1.0),
                Shade::Rule,
            );
            let mut x = g.bar.x;
            for (k, name) in g.panels.iter().enumerate() {
                let Some(i) = PANELS.iter().position(|p| p.0 == name) else {
                    continue;
                };
                let label = tab_label(name);
                let area = crate::kindui::area_of_panel(name);
                let die = area.map_or(0.0, |_| tk.s(20.0));
                let tw0 = (tk.text_w(F::Caps, label) + 2.0 * tk.inset.tab_x + 2.0 + die).ceil();
                if x + tw0 > g.bar.right() + 1.0 {
                    break;
                }
                b.push(
                    R::new(x, g.bar.y, tw0, tk.h.tab),
                    Ctl::PanelTab(i as u8),
                    Look::Tab {
                        label: label.to_string(),
                        active: k == g.active,
                        die,
                    },
                    "Click: show · drag: move it beside or into another group · right-click: panels",
                );
                if let Some(a) = area {
                    let h = tk.s(22.0);
                    let r = R::new(
                        x + tw0 - tk.sp.x4 - die,
                        g.bar.y + (tk.h.tab - h) / 2.0,
                        die,
                        h,
                    );
                    crate::kindui::area_die(&mut b, d, r, a);
                }
                x += tw0 + tk.sp.x2;
            }
            R::new(
                card.x + 1.0,
                card.y + 1.0,
                card.w - 2.0,
                (card.h - 2.0).max(0.0),
            )
        };
        let Some(active) = g.panels.get(g.active) else {
            continue;
        };
        match active.as_str() {
            "fx" => content[0] = fx_panel(&mut b, v, d, c),
            "mods" => content[1] = rack(&mut b, v, d, c),
            "constellation" => content[2] = left_zone(&mut b, v, d, c, 0),
            "macros" => content[5] = left_zone(&mut b, v, d, c, 1),
            "source" => content[3] = crate::source::panel(&mut b, v, d, c),
            "seq" => content[4] = crate::panels::sequencer(&mut b, v, d, c),
            "chords" => {
                let z = crate::chordpad::ZONE as usize;
                content[z] = crate::chordpad::panel(&mut b, v, d, c);
            }
            "keys" => keyboard(&mut b, v, d, c),
            _ => {}
        }
    }
    scroll_bars(&mut b, v, &content);
    // Les coutures (glisser = la place des deux voisins), par-dessus les
    // panneaux : leur prise mord de 2 px sur leur bord, jusqu'a la barre de
    // defilement.
    let grab = b.s(2.0).round().max(2.0);
    for (i, s) in solved.seams.iter().enumerate() {
        let row = s.dir == cp_ui::layout::Dir::Row;
        let (gx, gy) = if row { (grab, 0.0) } else { (0.0, grab) };
        b.push(
            R::new(
                s.rect.x - gx,
                s.rect.y - gy,
                s.rect.w + 2.0 * gx,
                s.rect.h + 2.0 * gy,
            ),
            Ctl::LSeam(i as u8),
            Look::Seam {
                row,
                grab,
                on: v.seam_lit(i as u8, s),
            },
            "Drag: resize · double-click: equal",
        );
    }
    if v.big.is_open() {
        crate::big::overlay(&mut b, v, d, w, h);
    }
    dress_internal(&mut b.items, v, d, th);
    crate::rollui::marks(&mut b.items, v, d, &tk);
    crate::modpop::overlay(&mut b, v, d, w, h);
    crate::rollui::overlay(&mut b, v, d, w, h);
    crate::chordui::overlay(&mut b, v, w, h);
    crate::seqpats::overlay(&mut b, v, w, h);
    toast(&mut b, d, h - foot);
    value_bubble(&mut b, v, d, w, h);
    (b.items, content)
}

/// La bulle de valeur d'un petit bouton sans nom (survole ou tourne) : un
/// element a elle, pose en DERNIER (rien ne la recouvre), hors de toute zone
/// qui defile (rien ne la coupe), toujours present (la liste garde sa
/// longueur : un survol ne repeint que l'ancienne et la nouvelle bulle).
/// Au-dessus de sa case, 2 px plus haut ; sans la place (le haut de sa zone),
/// dessous ; toujours dans sa zone et dans la fenetre.
fn value_bubble(b: &mut B, v: &View, d: &Data, w: f32, h: f32) {
    let tk = b.tk;
    let aimed = |i: &Item| i.ctl != Ctl::None && (v.hover == i.ctl || v.gesture_on(&i.ctl));
    let hot = b.items.iter().rev().find_map(|i| match &i.look {
        Look::Knob { label, value, .. } if label.is_empty() && !value.is_empty() && aimed(i) => {
            Some((i.r, i.clip, value.clone()))
        }
        // Le pas vise d'une voie ouverte : au-dessus de sa valeur.
        Look::SeqLane(lk) if aimed(i) => {
            let n = lk.vals.len();
            let k = crate::step_at(i.r, n as u8, v.mouse.0) as usize;
            let cell = crate::panels::open_cell(i.r, k, n, tk.scale);
            let ay = i.r.y + lk.anchor_y(k, tk.scale) - tk.s(5.0);
            let text = lk.texts.get(k).cloned().unwrap_or_default();
            Some((R::new(cell.x, ay, cell.w, tk.s(10.0)), i.clip, text))
        }
        // Une voie repliee a valeurs : au-dessus de sa case.
        Look::Steps {
            n, bools: false, ..
        } if aimed(i) => {
            let Ctl::SeqLane(l) = i.ctl else {
                return None;
            };
            let k = crate::step_at(i.r, *n, v.mouse.0);
            let text = crate::panels::step_text(d.seq?, l as usize, k as usize);
            let gap = tk.sp.x2;
            let cw = (i.r.w - gap * (*n as f32 - 1.0)) / (*n).max(1) as f32;
            let x = i.r.x + (cw + gap) * k as f32;
            Some((R::new(x, i.r.y, cw, i.r.h), i.clip, text))
        }
        _ => None,
    });
    // Cachee : hors de la fenetre (elle n'abime rien).
    let mut r = R::new(-1000.0, -1000.0, 0.0, 0.0);
    let mut text = String::new();
    if let Some((k, clip, value)) = hot {
        // La zone visible du bouton (sa zone qui defile), dans la fenetre.
        let area = clip
            .and_then(|z| {
                b.items.iter().find_map(|i| match i.look {
                    Look::Clip(c) if c == z => Some(i.r),
                    _ => None,
                })
            })
            .unwrap_or(R::new(0.0, 0.0, w, h));
        let (top, lo, hi) = (area.y.max(0.0), area.x.max(0.0), area.right().min(w));
        // La largeur estimee, un peu large : la bulle dessinee (mesuree)
        // se centre dedans.
        let bw = (tk.text_w(F::Label, &value) + 2.0 * tk.s(6.0) + tk.s(6.0)).ceil();
        let (bh, gap) = (tk.h.bubble, tk.sp.x2);
        let mut y = k.y - gap - bh;
        if y < top {
            y = k.bottom() + gap;
        }
        let y = y.clamp(0.0, (h - bh).max(0.0));
        let x = (k.cx() - bw / 2.0).clamp(lo, (hi - bw).max(lo));
        r = R::new(x.round(), y.round(), bw, bh);
        text = value;
    }
    b.items.push(Item {
        r,
        ctl: Ctl::None,
        look: Look::Bubble { text },
        tip: String::new(),
        clip: None,
    });
}

// Une barre de defilement par zone qui deborde (posee par-dessus).
fn scroll_bars(b: &mut B, v: &View, content: &[f32; ZONES]) {
    let clips: Vec<(u8, R)> = b
        .items
        .iter()
        .filter_map(|i| match i.look {
            Look::Clip(z) => Some((z, i.r)),
            _ => None,
        })
        .collect();
    let bw = b.s(6.0);
    for (z, r) in clips {
        let c = content[z as usize];
        if c <= r.h + 1.0 || r.h < b.s(30.0) {
            continue;
        }
        let len = (r.h * r.h / c).clamp(b.s(24.0).min(r.h), r.h);
        let max = (c - r.h).max(1.0);
        let pos = (r.h - len) * (v.scroll[z as usize] / max).clamp(0.0, 1.0);
        b.push(
            R::new(r.right() - bw - b.s(1.0), r.y, bw, r.h),
            Ctl::ScrollBar(z),
            Look::Scroll {
                pos,
                len,
                active: v.scrolling(z),
            },
            "",
        );
    }
}

// ---------------------------------------------------------------------------
// La barre de commande
// ---------------------------------------------------------------------------

/// L'aide et les reglages, au bout de la barre ; rend le bord gauche des
/// reglages.
fn bar_tools(b: &mut B, w: f32, y: f32, sq: f32) -> f32 {
    let help = w - b.s(8.0) - sq;
    b.icon_btn(
        R::new(help, y, sq, sq),
        Ctl::Help,
        Icon::Help,
        false,
        "Help",
    );
    let x = help - sq - b.tk.sp.x4;
    b.icon_btn(
        R::new(x, y, sq, sq),
        Ctl::Settings,
        Icon::Settings,
        false,
        "Settings",
    );
    x
}

fn command_bar(b: &mut B, v: &View, d: &Data, w: f32, row: f32, two: bool) {
    let tk = b.tk;
    let c = tk.c;
    // Une piste sans WorkStation : la barre garde ce qui n'est pas un reglage
    // de la piste (la vue, la piste, le verrou, charger un preset, les
    // reglages, l'aide).
    let live = d.blank.is_none();
    b.panel(
        R::new(0.0, 0.0, w, b.s(6.0) + if two { 2.0 * row } else { row }),
        Shade::Bar,
    );
    // La maquette : des cases de 24 px dans une barre de 32 (6 px de marge,
    // 2 de plus dedans), 6 px entre elles.
    let ch = tk.h.lg;
    let sq = ch;
    let gap = tk.sp.x6;
    let mut y = b.s(6.0) + (row - ch) / 2.0;
    let mut x = b.s(8.0);
    let narrow = w < b.s(1100.0);
    if !narrow {
        let t = "WorkStation";
        let tw0 = tk.text_w(F::Title, t).ceil();
        b.text(
            R::new(x + tk.sp.x2, y, tw0 + 2.0, ch),
            t,
            F::Title,
            c.bright,
            Align::Left,
        );
        x += tk.sp.x2 + tw0 + tk.sp.x4 + gap;
    }
    // PANELS | PATCH (la maquette : juste apres le titre ; 10 / 700, 10 px de
    // chaque cote, les deux parts collees).
    let labels = ["PANELS", "PATCH"];
    let ws = b.seg_widths(&labels, F::Seg, 10.0);
    x = b.seg_at(
        x,
        y,
        ch,
        &[(None, labels[0]), (None, labels[1])],
        &ws,
        v.patch.on as usize,
        |i| Ctl::ViewMode(i as u8),
        &[
            "PANELS: the same track, the same objects, in panels",
            "PATCH: the whole track as nodes and cables",
        ],
        F::Seg,
    ) + tk.sp.x4
        + gap;
    // La piste suivie, et le verrou.
    let name = d.track.map_or("—".to_string(), |t| {
        if t.is_empty() {
            "—".into()
        } else {
            t.to_string()
        }
    });
    let pad = tk.inset.field_x;
    // Pas la place de tout : le nom de la piste cede d'abord la sienne (le
    // verrou et le preset le suivent ; sur une seule rangee, les
    // instantanes, le morph et les cinq gestes aussi).
    let (pmax, smax) = if narrow {
        (130.0, 100.0)
    } else {
        (220.0, 160.0)
    };
    let tools = 5.0 * (sq + tk.sp.x4) + b.s(20.0);
    let morph = d.morph.map_or(0.0, |_| b.s(24.0) + gap);
    let mut after = 2.0 * (sq + gap) + tk.sp.x4 + b.s(40.0 + pmax + 8.0);
    if !two {
        after += gap + b.s(40.0 + smax) + sq + gap + tools + morph;
    }
    let most = (w - x - after).clamp(b.s(60.0), b.s(200.0));
    let fw = (tk.text_w(F::Body, &name) + 2.0 * pad + 2.0)
        .clamp(b.s(60.0), most)
        .ceil();
    b.panel(R::new(x, y, fw, ch), Shade::Group);
    b.text(
        R::new(x + pad, y, fw - 2.0 * pad, ch),
        &name,
        F::Body,
        if d.track.is_none() {
            c.disabled
        } else if d.track == Some("MASTER") {
            c.warn
        } else {
            c.bright
        },
        Align::Left,
    );
    x += fw + gap;
    b.icon_btn(
        R::new(x, y, sq, ch),
        Ctl::Lock,
        if d.locked { Icon::Lock } else { Icon::LockOpen },
        d.locked,
        "Lock: stay on this track whatever REAPER selects",
    );
    x += sq + gap + tk.sp.x4;
    // Un nom de la barre : 6 px, (le point d'un preset modifie,) le nom, la
    // fleche juste apres, 6 px.
    let field_w = |t: &str, dot: bool, max: f32| {
        (tk.s(6.0)
            + if dot { tk.s(6.0) + tk.sp.x5 } else { 0.0 }
            + tk.text_w(F::Body, t)
            + tk.sp.x5
            + tk.icon.sm as f32
            + tk.s(6.0)
            + 2.0)
            .clamp(tk.s(70.0), max)
            .ceil()
    };
    let chev = b.s(20.0);
    // Le preset : ‹ son nom › enregistrer, sur un fond commun.
    let ptxt = if d.preset.is_empty() {
        "No preset".to_string()
    } else {
        d.preset.to_string()
    };
    let pw = field_w(&ptxt, d.modified, b.s(pmax));
    let ends = chev * 2.0 + if live { sq } else { 0.0 };
    // Dans une vue ancree, le nom prend ce qui reste de la rangee.
    let pw = pw.min((w - b.s(8.0) - x - ends).floor().max(b.s(40.0)));
    let gw = ends + pw;
    b.panel(R::new(x, y, gw, ch), Shade::Group);
    b.icon_btn(
        R::new(x, y, chev, ch),
        Ctl::PresetPrev,
        Icon::ChevronLeft,
        false,
        "Previous preset",
    );
    b.push(
        R::new(x + chev, y, pw, ch),
        Ctl::PresetField,
        Look::Field {
            text: ptxt,
            modified: d.modified,
            muted: d.preset.is_empty(),
        },
        &if !live {
            "Load a preset".to_string()
        } else if d.preset.is_empty() {
            "Preset: none\nClick: save, load, init, rename…".to_string()
        } else {
            format!(
                "Preset: {}{}\nClick: save, load, init, rename…",
                d.preset,
                if d.modified { " (modified)" } else { "" }
            )
        },
    );
    b.icon_btn(
        R::new(x + chev + pw, y, chev, ch),
        Ctl::PresetNext,
        Icon::ChevronRight,
        false,
        "Next preset",
    );
    if !live {
        bar_tools(b, w, if two { y + row } else { y }, ch);
        return;
    }
    b.icon_btn(
        R::new(x + 2.0 * chev + pw, y, sq, ch),
        Ctl::PresetSave,
        Icon::Save,
        false,
        "Save the preset",
    );
    x += gw + gap;
    // Les instantanes du preset : ‹ son nom › capturer.
    let sw = field_w(&d.snapshot_label, false, b.s(smax));
    let sw = if two {
        let room = w - b.s(16.0) - 2.0 * chev - sq - gap - tools - morph;
        sw.min(room.floor().max(b.s(40.0)))
    } else {
        sw
    };
    let gw = chev * 2.0 + sw + sq;
    // Pas la place au bout de la premiere rangee : au debut de la seconde,
    // devant les gestes.
    let top = y;
    if two && x + gw + morph > w - b.s(8.0) {
        (x, y) = (b.s(8.0), y + row);
    }
    b.panel(R::new(x, y, gw, ch), Shade::Group);
    b.icon_btn(
        R::new(x, y, chev, ch),
        Ctl::SnapPrev,
        Icon::ChevronLeft,
        false,
        "Previous snapshot",
    );
    b.push(
        R::new(x + chev, y, sw, ch),
        Ctl::SnapField,
        Look::Field {
            text: d.snapshot_label.clone(),
            modified: false,
            muted: !d.has_preset,
        },
        "Snapshots: the mapping and the pad, inside the preset",
    );
    b.icon_btn(
        R::new(x + chev + sw, y, chev, ch),
        Ctl::SnapNext,
        Icon::ChevronRight,
        false,
        "Next snapshot",
    );
    b.button_ex(
        R::new(x + 2.0 * chev + sw, y, sq, ch),
        Ctl::SnapAdd,
        "",
        Some(Icon::Camera),
        false,
        d.has_preset,
        Tone::Normal,
        "Capture a new snapshot",
    );
    x += gw + gap;
    if let Some(m) = d.morph {
        // (Devant les cinq gestes de droite quand ils sont sur sa rangee.)
        let right = if two && y == top {
            w - b.s(8.0)
        } else {
            w - b.s(8.0) - tools - gap
        };
        let mw = (right - x).clamp(b.s(24.0), b.s(100.0));
        b.push(
            R::new(x, y + b.s(8.0), mw, ch - b.s(16.0)),
            Ctl::Morph,
            Look::Fader {
                v: m,
                label: String::new(),
                enabled: true,
                bi: None,
            },
            "Morph between the A and B captures",
        );
    }
    // A droite (la maquette) : les gestes sur le fond des groupes, 4 px
    // entre eux ; les reglages et l'aide sans fond.
    let y = if two { top + row } else { top };
    let ig = tk.sp.x4;
    let mut rx = bar_tools(b, w, y, ch);
    rx -= sq + ig;
    b.button_ex(
        R::new(rx, y, sq, ch),
        Ctl::ReleaseLinks,
        "",
        Some(Icon::Unlink),
        false,
        true,
        Tone::Bar,
        "Release every FX Constellation link of this track (values stay)",
    );
    rx -= sq + ig;
    b.button_ex(
        R::new(rx, y, sq, ch),
        Ctl::StopEngines,
        "",
        Some(Icon::Stop),
        d.engine_runs,
        true,
        Tone::Bar,
        "Stop Walk and Figures on every track (links stay)",
    );
    let cap = if d.capture > 0 {
        d.capture.to_string()
    } else {
        String::new()
    };
    let cw = if d.capture > 0 {
        (tk.s(5.0) + tk.icon.lg as f32 + tk.sp.x5 + tk.text_w(F::Label, &cap) + tk.s(5.0) + 2.0)
            .ceil()
            .max(sq)
    } else {
        sq
    };
    rx -= cw + ig;
    b.button_ex(
        R::new(rx, y, cw, ch),
        Ctl::Capture,
        &cap,
        Some(Icon::Circle),
        d.capture > 0,
        true,
        Tone::Bar,
        "Capture to envelopes: the armed pad axes and macros are written while REAPER plays",
    );
}

// ---------------------------------------------------------------------------
// La barre du bas
// ---------------------------------------------------------------------------

/// Le titre d'un panneau, comme sur la maquette.
pub(crate) fn tab_label(name: &str) -> &'static str {
    match name {
        "constellation" => "PAD",
        "mods" => "MODULATORS",
        "seq" => "SEQUENCER",
        "chords" => "CHORDS",
        "source" => "SOURCE",
        "fx" => "EFFECTS",
        "macros" => "MACROS",
        "keys" => "KEYBOARD",
        _ => "",
    }
}

/// Le message du moment (ce que faisait la ligne d'etat), en bulle en bas a
/// gauche, par-dessus.
fn toast(b: &mut B, d: &Data, bottom: f32) {
    let Some(m) = d.msg else { return };
    let tk = b.tk;
    let w = (tk.text_w(F::Label, m) + 2.0 * tk.sp.x12).ceil();
    let h = tk.h.lg;
    b.push(
        R::new(tk.sp.x12, bottom - h - tk.sp.x12, w, h),
        Ctl::None,
        Look::Badge {
            text: m.to_string(),
            color: tk.c.accent,
        },
        "",
    );
}

// ---------------------------------------------------------------------------
// La colonne de gauche : le pad, son mouvement, ROLL, les macros
// ---------------------------------------------------------------------------

pub(crate) fn left_zone(b: &mut B, v: &View, d: &Data, r: R, part: u8) -> f32 {
    let th = b.th;
    let tk = b.tk;
    let c = tk.c;
    let zone = if part == 0 { 2 } else { 5 };
    b.push(r, Ctl::None, Look::Clip(zone), "");
    b.clip = Some(zone);
    b.dy = v.scroll[zone as usize];
    let p = &d.t.pad;
    let mut y;
    if part == 0 {
        // Le pad de la maquette : une colonne, 6 px de marge et 6 px entre
        // chaque rangee (les modes, le carre, les axes, les boutons, la
        // portee, ROLL, ses axes).
        let cp = tk.inset.panel;
        let gap = tk.sp.x6;
        let (ix, iw) = (r.x + cp, r.w - 2.0 * cp);
        y = r.y + cp;
        let mh = tk.h.md;
        // Le carre de la maquette garde 10 px d'air de chaque cote (196 px
        // dans une colonne de 218).
        // Tout le reste (ROLL, ses caracteres, son histoire) se voit sous
        // lui ; dans un panneau trop court, il garde 220 px tant que l'histoire
        // seule passe sous le bord.
        let side = (iw - b.s(20.0))
            .min((r.h - b.s(413.0)).max((r.h - b.s(343.0)).min(b.s(220.0))))
            .max(b.s(110.0))
            .floor();
        // Les modes du pad, chez lui : Single / Granular, son sillage et
        // ses sauts, Manual / Walk / Figures.
        let kw = b.s(26.0);
        let nw = b.s(28.0);
        b.seg_ic(
            R::new(ix, y, 2.0 * kw, mh),
            &[(Some(Icon::Crosshair), ""), (Some(Icon::Grid), "")],
            p.granular as usize,
            |i| Ctl::Granular(i == 1),
            &[
                "Single: the pad moves each param from its base",
                "Granular: the pad blends random grain points",
            ],
        );
        let nx = ix + iw - 3.0 * nw;
        b.seg_ic(
            R::new(nx, y, 3.0 * nw, mh),
            &[
                (Some(Icon::Hand), ""),
                (Some(Icon::Footprints), ""),
                (Some(Icon::Spline), ""),
            ],
            p.nav as usize,
            |i| Ctl::Nav(i as u8),
            &[
                "Manual: the mouse moves the pad",
                "Walk: the pad wanders on its own (click again to restart it)",
                "Figures: the pad draws a figure (click again to restart it)",
            ],
        );
        let mid = ix + 2.0 * kw + gap;
        if nx - mid >= 2.0 * mh + tk.sp.x4 + gap {
            b.icon_chip(
                R::new(mid, y, mh, mh),
                Ctl::PadTrail,
                Icon::Activity,
                v.pad_trail,
                "Pad trail: the path it leaves, whatever moves it",
            );
            b.icon_chip(
                R::new(mid + mh + tk.sp.x4, y, mh, mh),
                Ctl::PadJumps,
                Icon::Zap,
                v.pad_jumps,
                "Pad leaps: a flash when it jumps (random position, preset)",
            );
        }
        y += mh + gap;
        let pr = R::new((ix + (iw - side) / 2.0).round(), y, side, side);
        let grains = if p.granular {
            d.t.grains.iter().map(|g| (g.x, g.y)).collect()
        } else {
            Vec::new()
        };
        let figure = (p.nav == Nav::Figures).then(|| {
            (0..=96)
                .map(|i| {
                    cp_fxc::pad::figure_point(
                        p.fig_mode,
                        i as f64 / 96.0,
                        p.fig_size,
                        p.zone_ordered(),
                    )
                })
                .collect()
        });
        b.push(
            pr,
            Ctl::Pad,
            Look::Pad(PadLook {
                x: p.x,
                y: p.y,
                ax: p.ax,
                ay: p.ay,
                zone: p.has_zone().then(|| p.zone_ordered()),
                grains,
                grid: p.grid,
                drive_x: d.plan.pad_link_x.then(|| src_color(th, p.src_x)),
                drive_y: d.plan.pad_link_y.then(|| src_color(th, p.src_y)),
                figure,
                runs: d.engine_runs,
                trail: {
                    let now = std::time::Instant::now();
                    let life = crate::TRAIL_LIFE.as_secs_f32();
                    v.trail
                        .iter()
                        .map(|&(x, y, t, start)| {
                            let left = 1.0 - now.duration_since(t).as_secs_f32() / life;
                            // Quantifie : deux images presque pareilles restent pareilles.
                            (x, y, (left.clamp(0.0, 1.0) * 64.0).round() / 64.0, start)
                        })
                        .collect()
                },
                jumps: {
                    let now = std::time::Instant::now();
                    let life = crate::JUMP_LIFE.as_secs_f32();
                    v.jumps
                        .iter()
                        .map(|&(a, z, t)| {
                            let u = now.duration_since(t).as_secs_f32() / life;
                            (
                                a.0,
                                a.1,
                                z.0,
                                z.1,
                                (u.clamp(0.0, 1.0) * 96.0).round() / 96.0,
                            )
                        })
                        .collect()
                },
            }),
            "Drag: move the pad · Shift: fine · right-drag: draw a zone · Alt+click: clear it",
        );
        y += side + gap;
        // Les axes (la maquette) : des pilules de 22 px, 8 px dedans, un
        // point de 7 px, « X 0.70 ».
        let rh = mh;
        let mut px = ix;
        for axis in [0u8, 1u8] {
            let slot = if axis == 0 { p.src_x } else { p.src_y };
            let name = if axis == 0 { "X" } else { "Y" };
            let pv = if axis == 0 { p.x } else { p.y };
            let label = if slot != 0 {
                format!("{name} {}", short_label(slot))
            } else {
                format!("{name} {pv:.2}")
            };
            let ds = tk.s(7.0);
            let pw = (tk.inset.field_x
                + ds
                + tk.sp.x5
                + tk.text_w(F::Label, &label)
                + tk.inset.field_x
                + 2.0)
                .ceil();
            b.push(
                R::new(px, y, pw, rh),
                Ctl::Pill(axis),
                Look::Pill {
                    color: src_color(
                        th,
                        if slot != 0 {
                            slot
                        } else if axis == 0 {
                            -1
                        } else {
                            -2
                        },
                    ),
                    label,
                    driven: slot != 0,
                },
                &if slot != 0 {
                    format!(
                        "Pad {name} is driven by {}\nClick: free it",
                        label_of(d, slot)
                    )
                } else {
                    format!("Pad {name}: {pv:.2}\nDrop a source here to drive it")
                },
            );
            b.push(
                R::new(px + tk.inset.field_x, y + (rh - ds) / 2.0, ds, ds),
                Ctl::AxisDot(axis),
                Look::Dot {
                    color: src_color(th, if axis == 0 { -1 } else { -2 }),
                    hollow: false,
                },
                &format!("Pad {name}: drag onto a knob to modulate it"),
            );
            px += pw + tk.sp.x4;
        }
        let sq = rh;
        b.icon_btn(
            R::new(ix + iw - sq, y, sq, sq),
            Ctl::PadReset,
            Icon::Locate,
            false,
            "Pad and anchor back to the center",
        );
        if p.has_zone() {
            b.icon_btn(
                R::new(ix + iw - 2.0 * sq - tk.sp.x2, y, sq, sq),
                Ctl::ZoneClear,
                Icon::Scan,
                true,
                "Clear the zone (right-drag on the pad draws a new one)",
            );
        }
        y += rh + gap;
        // Le mouvement du pad : des boutons de 54 x 58, 2 px entre eux.
        let kh = b.s(58.0);
        let kw = b.s(54.0).min((iw / 4.0).floor());
        let kp = kw + tk.sp.x2;
        let knob = |b: &mut B, i: usize, y: f32, f: PadF, label: &str, val: String, tip: &str| {
            b.knob(
                R::new(ix + kp * i as f32, y, kw, kh),
                Ctl::PadField(f),
                crate::pad_knob(f, p),
                label,
                &val,
                true,
                false,
                tip,
            );
        };
        // Le glissement des liens, apres les boutons du mode.
        let slew = |b: &mut B, i: usize, y: f32| {
            knob(
                b,
                i,
                y,
                PadF::Slew,
                "SLEW",
                format!("{:.0} ms", p.link_slew * 1000.0),
                "Slew: every modulated knob glides to its value",
            );
        };
        match p.nav {
            Nav::Manual => {
                knob(
                    b,
                    0,
                    y,
                    PadF::Smooth,
                    "SMOOTH",
                    format!("{:.2}", p.smooth),
                    "Smooth: the pad chases the mouse",
                );
                knob(
                    b,
                    1,
                    y,
                    PadF::MaxSpeed,
                    "SPEED",
                    format!("{:.1}", p.max_speed),
                    "Top speed of the smoothed pad",
                );
                slew(b, 2, y);
                y += kh;
            }
            Nav::Walk => {
                let sync_w = b.chip_w(WALK_SYNCS[p.walk_sync as usize % 6], F::Label);
                b.chip(
                    R::new(ix + iw - sync_w, y, sync_w, mh),
                    Ctl::WalkSync,
                    WALK_SYNCS[p.walk_sync as usize % 6],
                    p.walk_sync > 0,
                    true,
                    "Walk timing: free (Hz) or synced to the tempo",
                );
                b.icon_chip(
                    R::new(ix + iw - sync_w - tk.sp.x4 - mh, y, mh, mh),
                    Ctl::WalkJump,
                    Icon::Zap,
                    p.walk_jump,
                    "Jump: teleport to each new point",
                );
                y += mh + gap;
                if p.walk_sync == 0 {
                    knob(
                        b,
                        0,
                        y,
                        PadF::WalkSpeed,
                        "SPEED",
                        format!("{:.1} Hz", p.walk_speed),
                        "Walk speed",
                    );
                    knob(
                        b,
                        1,
                        y,
                        PadF::WalkJitter,
                        "JITTER",
                        format!("{:.2}", p.walk_jitter),
                        "Walk jitter: uneven steps",
                    );
                    slew(b, 2, y);
                } else {
                    slew(b, 0, y);
                }
                y += kh;
            }
            Nav::Figures => {
                let cell = mh;
                for (i, name) in FIGURES.iter().enumerate() {
                    b.chip(
                        R::new(ix + (cell + tk.sp.x4) * i as f32, y, cell, cell),
                        Ctl::Figure(i as u8),
                        &name[..1],
                        p.fig_mode == i as u8,
                        true,
                        name,
                    );
                }
                y += cell + gap;
                knob(
                    b,
                    0,
                    y,
                    PadF::FigSpeed,
                    "SPEED",
                    format!("{:.2} Hz", p.fig_speed),
                    "Figure speed",
                );
                knob(
                    b,
                    1,
                    y,
                    PadF::FigSize,
                    "SIZE",
                    format!("{:.2}", p.fig_size),
                    "Figure size",
                );
                slew(b, 2, y);
                y += kh;
            }
        }
        y += gap;
        // La portee : l'icone, une piste de 6 px, deux poignees de 8 x 14.
        let rrh = b.s(14.0);
        b.glyph(R::new(ix, y, b.s(14.0), rrh), Icon::MoveHorizontal, c.dim);
        let tx = ix + b.s(14.0) + gap + b.s(4.0);
        b.push(
            R::new(tx, y, ix + iw - b.s(4.0) - tx, rrh),
            Ctl::GRange,
            Look::Range {
                lo: p.gmin,
                hi: p.gmax,
            },
            "Range: how far the values may go",
        );
        y += rrh + gap;
        if p.granular {
            let gw = b.chip_w("8x8", F::Label).max(b.s(48.0));
            b.chip(
                R::new(ix, y, gw, mh),
                Ctl::GrainGrid,
                &format!("{0}x{0}", p.grid),
                true,
                true,
                "Grain grid",
            );
            b.icon_btn(
                R::new(ix + gw + tk.sp.x4, y, mh, mh),
                Ctl::GrainRoll,
                Icon::Dices,
                false,
                "New values for every grain",
            );
            y += mh + gap;
        }
        // ROLL et son reglage, ses huit axes, le resume de la portee,
        // l'histoire des tirages (la maquette RollAll).
        y = crate::rollui::pad_area(b, v, d, ix, iw, y) + cp;
    } else {
        // Les macros (la maquette) : 4 / 8 px dedans, des boutons de 54 x 58
        // qui passent a la ligne, 2 px entre eux.
        let (px, py) = (tk.inset.panel_x, tk.s(4.0));
        let (ix, iw) = (r.x + px, r.w - 2.0 * px);
        y = r.y + py;
        let mw = b.s(54.0);
        let mh = b.s(58.0);
        let mg = tk.sp.x2;
        let cols = (((iw + mg) / (mw + mg)).floor() as usize).clamp(1, 8);
        for n in 1..=8u8 {
            let i = (n - 1) as usize;
            let mx = ix + (mw + mg) * (i % cols) as f32;
            let my = y + (mh + mg) * (i / cols) as f32;
            let slot = 210 + n as i32;
            let col = src_color(th, slot);
            let hl = (v.hover == Ctl::TileDot(slot) || v.carry.is_some_and(|c| c.0 == slot))
                .then_some(col);
            // Le nom par defaut s'ecrit comme sur la maquette : « Macro 1 ».
            let name = d.t.macro_name(n as usize);
            let name = if name == format!("MACRO {n}") {
                format!("Macro {n}")
            } else {
                name
            };
            b.push(
                R::new(mx, my, mw, mh),
                Ctl::Macro(n),
                Look::Knob {
                    v: d.macros[i],
                    depth: 0.0,
                    bipolar: false,
                    enabled: d.bridge,
                    rings: Vec::new(),
                    live: None,
                    label: name.clone(),
                    value: format!("{:.0} %", d.macros[i] * 100.0),
                    hl,
                    size: b.s(32.0),
                    dim: false,
                    face: Face::Dial,
                },
                &format!(
                    "{name}  {:.0} %\nRight-click: its ROLL menu · the dot: drag onto a knob to modulate it, right-click to rename",
                    d.macros[i] * 100.0
                ),
            );
            // Sa pastille, dans le coin, loin de l'anneau.
            let ds = tk.s(7.0);
            b.push(
                R::new(mx + mw - ds - tk.sp.x1, my + tk.sp.x2, ds, ds),
                Ctl::MacroDot(n),
                Look::Dot {
                    color: col,
                    hollow: false,
                },
                "Drag onto a knob to modulate it",
            );
        }
        let rows = 8usize.div_ceil(cols);
        y += (mh + mg) * rows as f32 - mg + py;
    }
    b.clip = None;
    b.dy = 0.0;
    y - r.y
}

// ---------------------------------------------------------------------------
// Le centre : les onglets, les parametres
// ---------------------------------------------------------------------------

/// Le panneau des effets : sa barre (chercher, cacher, valeurs, replier,
/// tout retirer) et la chaine.
fn fx_panel(b: &mut B, v: &View, d: &Data, r: R) -> f32 {
    // La maquette : 6 / 8 px dedans ; le filtre prend la place, puis les
    // cases de 24 px (cacher, valeurs, replier, tout retirer), 4 px entre.
    let tk = b.tk;
    let (px, py) = (tk.inset.panel_x, tk.inset.panel);
    let r = R::new(r.x + px, r.y + py, r.w - 2.0 * px, (r.h - py).max(0.0));
    let fh = tk.h.field;
    let sq = tk.h.lg;
    let by = r.y + (fh - sq) / 2.0;
    let ig = tk.sp.x4;
    let mut x = r.right() - sq;
    b.icon_btn(
        R::new(x, by, sq, sq),
        Ctl::UntrackAll,
        Icon::ListX,
        false,
        "Untrack every param",
    );
    x -= sq + ig;
    b.icon_btn(
        R::new(x, by, sq, sq),
        Ctl::CollapseAll,
        Icon::Fold,
        false,
        "Fold or unfold every FX",
    );
    x -= sq + ig;
    b.icon_btn(
        R::new(x, by, sq, sq),
        Ctl::Values,
        Icon::Eye,
        v.show_values,
        "Show the values",
    );
    let hidden: usize = d.fx.iter().map(|f| f.hidden).sum();
    let ht = if hidden > 0 {
        hidden.to_string()
    } else {
        String::new()
    };
    let hw = if hidden > 0 {
        (tk.s(7.0) + tk.icon.md as f32 + tk.sp.x4 + tk.text_w(F::Label, &ht) + tk.s(7.0) + 2.0)
            .ceil()
    } else {
        sq
    };
    x -= hw + ig;
    b.button(
        R::new(x, by, hw, sq),
        Ctl::HideMenu,
        &ht,
        Some(Icon::Funnel),
        v.show_hidden,
        &format!(
            "{hidden} params hidden by their name (MIDI, CC…)\nClick: show them, edit the words"
        ),
    );
    x = batch_bar(b, d, r.x + b.s(60.0) + ig, x, by, sq);
    let sw = (x - ig - r.x).max(0.0);
    if sw >= b.s(60.0) {
        b.push(
            R::new(r.x, r.y, sw, fh),
            Ctl::Search,
            Look::Search {
                focus: v.search_focus,
                text: v.search.text.clone(),
                caret: v.search.caret(),
            },
            "Filter the params by name (Esc clears)",
        );
    }
    let top = fh + tk.sp.x6;
    let body = R::new(r.x, r.y + top, r.w, (r.h - top).max(0.0));
    params_tab(b, v, d, body)
}

/// LES LOTS D'EFFETS dans la barre de la chaine (la maquette
/// `FxBatch.dc.html`), a gauche de `x` : le de et son nombre, l'histoire,
/// Keep. Ce qui ne tient pas avant `min` ne se montre pas, le de en dernier
/// (tout est aussi dans le menu d'ajout). Rend le nouveau `x`.
fn batch_bar(b: &mut B, d: &Data, min: f32, x: f32, by: f32, h: f32) -> f32 {
    use crate::batch as k;
    let tk = b.tk;
    let ig = tk.sp.x4;
    let (at, of) = d.batch;
    let die = format!("{} FX", d.roll.batch.clamp(1, cp_fxc::batch::MAX));
    let dw = (tk.s(9.0) + tk.icon.md as f32 + tk.sp.x5 + tk.text_w(F::LabelSemi, &die) + tk.s(9.0))
        .ceil();
    let kw = (tk.text_w(F::LabelSemi, "Keep") + tk.s(18.0) + 2.0).ceil();
    let (aw, nw) = (tk.s(20.0), tk.s(40.0));
    let hw = 2.0 * aw + nw;
    let mut x = x;
    let mut take = |w: f32, after: f32| {
        let ok = x - ig - w - after >= min;
        if ok {
            x -= ig + w;
        }
        ok.then_some(x)
    };
    if of > 0 {
        if let Some(x) = take(kw, ig + hw + ig + dw) {
            b.button(
                R::new(x, by, kw, h),
                Ctl::Batch(k::KEEP),
                "Keep",
                None,
                false,
                "Keep these FX: the next batch goes after them",
            );
        }
        if let Some(x) = take(hw, ig + dw) {
            b.panel(R::new(x, by, hw, h), Shade::Group);
            let can = |back: bool| match at {
                Some(i) if back => i > 0,
                Some(i) => i + 1 < of,
                None => true,
            };
            for (dx, ctl, icon, back, tip) in [
                (0.0, k::PREV, Icon::ChevronLeft, true, "Previous batch"),
                (aw + nw, k::NEXT, Icon::ChevronRight, false, "Next batch"),
            ] {
                b.button_ex(
                    R::new(x + dx, by, aw, h),
                    Ctl::Batch(ctl),
                    "",
                    Some(icon),
                    false,
                    can(back),
                    Tone::Normal,
                    tip,
                );
            }
            b.text(
                R::new(x + aw, by, nw, h),
                &cp_ui::pop::at_text(at, of),
                F::Label,
                tk.c.bright,
                Align::Center,
            );
        }
    }
    let kd = d.roll.kind().label();
    if let Some(x) = take(dw, 0.0) {
        b.button_ex(
            R::new(x, by, dw, h),
            Ctl::Batch(k::ROLL),
            &die,
            Some(cp_ui::kinds::ICONS[d.roll.kind().index()]),
            true,
            true,
            Tone::Accent,
            &if of > 0 {
                format!("Another {kd} batch: it replaces this one, except the FX you lock \u{00b7} right-click: how many")
            } else {
                format!("A {kd} batch of FX at the end of the chain \u{00b7} right-click: how many")
            },
        );
    }
    x
}

pub(crate) fn keyboard(b: &mut B, _v: &View, d: &Data, r: R) {
    // La maquette : une bande de touches (4 / 6 px dedans, 1 px entre les
    // blanches), sur autant d'octaves que la largeur en tient (autour du do
    // central) ; les noires sur 58 % de la hauteur.
    let tk = b.tk;
    let inner = R::new(
        r.x + tk.inset.panel,
        r.y + tk.sp.x4,
        r.w - 2.0 * tk.inset.panel,
        r.h - 2.0 * tk.sp.x4,
    );
    let octaves = ((inner.w / b.s(7.0 * 20.0)).floor() as u8).clamp(2, 7);
    let lo = 60u8.saturating_sub(12 * (octaves / 2));
    let hi = lo + 12 * octaves;
    let ky = inner.y;
    let kh = inner.h;
    let whites: Vec<u8> = (lo..=hi).filter(|n| !is_black(*n)).collect();
    let ww = (inner.w / whites.len() as f32).floor();
    for (i, n) in whites.iter().enumerate() {
        b.push(
            R::new(inner.x + ww * i as f32, ky, ww - 1.0, kh),
            Ctl::Key(*n),
            Look::Key {
                black: false,
                lit: d.kb_note == Some(*n),
            },
            "",
        );
    }
    let bw = (ww * 0.55).round();
    for n in lo..=hi {
        if !is_black(n) {
            continue;
        }
        let below = whites.iter().position(|w| *w == n - 1).unwrap_or(0);
        let bx = (inner.x + ww * (below + 1) as f32 - 0.5 - bw / 2.0).round();
        b.push(
            R::new(bx, ky, bw, (kh * 0.58).round()),
            Ctl::Key(n),
            Look::Key {
                black: true,
                lit: d.kb_note == Some(n),
            },
            "",
        );
    }
}

fn params_tab(b: &mut B, v: &View, d: &Data, r: R) -> f32 {
    let tk = b.tk;
    let c = tk.c;
    // La liste defile dans tout le bas du panneau (ses marges aussi) ; ses
    // colonnes restent dans les marges.
    let clip = R::new(
        r.x - tk.inset.panel_x,
        r.y,
        r.w + 2.0 * tk.inset.panel_x,
        r.h,
    );
    b.push(clip, Ctl::None, Look::Clip(0), "");
    b.clip = Some(0);
    b.dy = v.scroll[0];
    // Une seule liste, dans l'ordre de la chaine ; 4 px entre deux cartes.
    let cg = tk.sp.x4;
    let list = R::new(r.x, r.y, r.w, (r.h - tk.inset.panel).max(0.0));
    let field = R::new(list.x, list.y, list.w, list.h.max(b.s(40.0)));
    // Des effets tires d'une autre vue au-dessus d'elle : elle s'allume.
    let lit = v.ext_drop.is_some_and(|(x, y)| field.has(x, y));
    b.push(
        R::new(field.x, field.y + b.dy, field.w, field.h),
        Ctl::FxList,
        Look::Panel(if lit {
            Shade::Tint(c.accent.fade(0.12))
        } else {
            Shade::Nothing
        }),
        "",
    );
    let mut y = list.y;
    if d.fx.is_empty() {
        let dh = (list.h - tk.sp.x4).max(b.s(80.0)).min(b.s(240.0));
        // La zone vide est un bouton : un clic ouvre le menu d'ajout (elle
        // recoit aussi un depot).
        b.push(
            R::new(list.x, y, list.w, dh),
            Ctl::AddFx,
            Look::Panel(Shade::Drop),
            "Add an FX (or drop one here)",
        );
        b.glyph(R::new(list.x, y, list.w, dh), Icon::Plus, c.disabled);
        y += dh;
    } else {
        // Nos effets en devices, les autres en cartes ; au bout, « + Effect »
        // (le menu rapide).
        for f in d.fx {
            y = crate::device::card(b, v, d, f, R::new(list.x, y, list.w, 0.0), clip, true) + cg;
        }
        y = crate::device::add_row(b, list.x, y, list.w) + cg;
    }
    let tallest = y - list.y;
    // La place du lacher d'un depot venu d'ailleurs : un trait avant l'effet
    // vise (a la fin, la liste allumee suffit).
    if let Some((x, y)) = v.ext_drop {
        if let Some(g) = crate::drop_place(&b.items, x, y) {
            let head = b
                .items
                .iter()
                .filter(|i| i.ctl == Ctl::FxHead(g.clone()))
                .map(|i| i.r)
                .min_by(|a, c| a.y.total_cmp(&c.y));
            if let Some(hr) = head {
                let lh = b.s(3.0).max(2.0);
                let ly = hr.y - cg * 0.5 - lh * 0.5;
                b.push(
                    R::new(hr.x, ly + b.dy, hr.w, lh),
                    Ctl::None,
                    Look::Panel(Shade::Tint(c.accent)),
                    "",
                );
            }
        }
    }
    // La place ou tomberait un effet qu'on tire : un trait.
    if let Some((g, gy)) = &v.dev.grip {
        if let Some(pool) = crate::device::list_span(&b.items) {
            if let (_, Some(ly)) = crate::device::grip_target(&b.items, g, pool, *gy, false) {
                let lh = b.s(2.0).max(2.0);
                b.push(
                    R::new(pool.0, ly - cg * 0.5 - lh * 0.5 + b.dy, pool.1 - pool.0, lh),
                    Ctl::None,
                    Look::Panel(Shade::Tint(c.accent)),
                    "",
                );
            }
        }
    }
    b.clip = None;
    b.dy = 0.0;
    tallest + tk.inset.panel
}

/// Les parametres montres d'un effet : le filtre « seulement les suivis »
/// et la recherche.
fn shown_rows<'a>(v: &View, d: &Data, f: &'a crate::FxRow) -> Vec<&'a crate::ParamRow> {
    let only = d.t.fx_tracked_only.get(&f.guid).copied().unwrap_or(false);
    let q = v.search.text.trim().to_lowercase();
    f.params
        .iter()
        .filter(|p| !only || d.t.params.get(&p.key).is_some_and(|s| s.sel))
        .filter(|p| q.is_empty() || p.name.to_lowercase().contains(&q))
        .collect()
}

pub(crate) fn fx_group(b: &mut B, v: &View, d: &Data, f: &crate::FxRow, r: R, list: R) -> f32 {
    // La carte d'effet de la maquette : #373737, bord fin, 5 px ; son
    // en-tete de 26 px et son trait ; des rangees de 30 px et leur trait.
    let tk = b.tk;
    let c = tk.c;
    let hh = tk.h.fx_head;
    let head_h = hh + 2.0;
    let folded = v.folded.contains(&f.guid);
    let rows = shown_rows(v, d, f);
    let cols = ((r.w / b.s(250.0)).floor() as usize).clamp(1, 4);
    let cell_h = tk.h.xl + 1.0;
    let n_rows = rows.len().div_ceil(cols);
    let body_h = if folded {
        0.0
    } else if rows.is_empty() {
        b.s(22.0)
    } else {
        cell_h * n_rows as f32
    };
    let card_h = if folded {
        head_h
    } else {
        head_h + body_h + 1.0
    };
    let y = r.y;
    b.panel(R::new(r.x, y, r.w, card_h), Shade::Well);
    b.push(
        R::new(r.x + 1.0, y + 1.0, r.w - 2.0, hh + 1.0),
        Ctl::FxHead(f.guid.clone()),
        Look::Panel(if folded {
            Shade::Nothing
        } else {
            Shade::Head { fx: true }
        }),
        &format!("{}\n{}", f.name, crate::device::HEAD_TIP),
    );
    let tracked = f
        .params
        .iter()
        .filter(|p| d.t.params.get(&p.key).is_some_and(|s| s.sel))
        .count();
    // L'en-tete : 6 px, le chevron de 10, 5 px, le nom, sa pilule ; les
    // verbes a droite (20 px, 4 px a droite).
    let hy = y + 1.0;
    let g5 = tk.sp.x5;
    let gw = tk.s(14.0);
    let gh = tk.s(18.0);
    crate::device::grip(b, f, R::new(r.x + tk.s(3.0), hy + (hh - gh) / 2.0, gw, gh));
    let mut x = r.x + tk.s(3.0) + gw + tk.sp.x4;
    let isz = tk.icon.sm as f32;
    b.glyph(
        R::new(x, hy, isz, hh),
        if folded {
            Icon::ChevronRight
        } else {
            Icon::ChevronDown
        },
        c.dim,
    );
    x += isz + g5;
    let ic = tk.h.sm;
    let vg = tk.sp.x4;
    let name_min = b.s(90.0);
    let badge = format!("{tracked} / {}", f.params.len());
    let bw = (tk.text_w(F::Small, &badge) + 2.0 * tk.s(5.0) + 2.0).ceil();
    // Etroite, la carte garde le de et la punaise tant que le nom se lit.
    // Une tuile d'un lot : son cadenas et son de d'abord.
    let tw = if f.tile.is_some() {
        2.0 * (ic + vg) + tk.sp.x4
    } else {
        0.0
    };
    let left = |n: f32| r.w - (x - r.x) - tw - n * (ic + vg) - b.s(12.0);
    let short = tk.text_w(F::Strong, &f.name).min(b.s(48.0)) + bw + 2.0 * g5;
    let verbs: &[u8] = if left(6.0) >= name_min + b.s(60.0) {
        &[0, 7, 8, 1, 5, 6]
    } else if left(4.0) >= short {
        &[7, 8, 1, 5]
    } else if left(3.0) >= short {
        &[7, 1, 5]
    } else {
        &[1, 5]
    };
    let verbs_w = tw + verbs.len() as f32 * (ic + vg);
    let avail = (r.w - (x - r.x) - verbs_w - b.s(8.0)).max(b.s(40.0));
    let hid = if f.hidden > 0 && avail > name_min + bw + b.s(70.0) {
        tk.sp.x8 + tk.icon.md as f32 + tk.sp.x4 + tk.text_w(F::Small, &f.hidden.to_string())
    } else {
        0.0
    };
    let name_w = (avail - bw - hid - 2.0 * g5)
        .min(tk.text_w(F::Strong, &f.name).ceil() + 2.0)
        .max(b.s(30.0));
    b.push(
        R::new(x, hy, name_w, hh),
        Ctl::FxHead(f.guid.clone()),
        Look::Text {
            s: f.name.clone(),
            font: F::Strong,
            color: if f.enabled { c.bright } else { c.disabled },
            align: Align::Left,
        },
        &format!("{}\n{}", f.name, crate::device::HEAD_TIP),
    );
    x += name_w + g5;
    let ph = tk.s(14.0);
    b.push(
        R::new(x, hy + ((hh - ph) / 2.0).round(), bw, ph),
        Ctl::None,
        Look::Count {
            text: badge,
            lit: tracked > 0,
        },
        "",
    );
    x += bw + tk.sp.x8;
    if hid > 0.0 {
        b.glyph(
            R::new(x, hy, tk.icon.md as f32, hh),
            Icon::Funnel,
            c.disabled,
        );
        let t = f.hidden.to_string();
        let tx = x + tk.icon.md as f32 + tk.sp.x4;
        b.text(
            R::new(tx, hy, tk.text_w(F::Small, &t) + 4.0, hh),
            &t,
            F::Small,
            c.disabled,
            Align::Left,
        );
    }
    let nv = verbs.len();
    for (j, &k) in verbs.iter().enumerate() {
        let ix = r.right() - 1.0 - tk.sp.x4 - ic - (ic + vg) * (nv - 1 - j) as f32;
        crate::device::verb(b, f, R::new(ix, hy + (hh - ic) / 2.0, ic, ic), k);
    }
    let ix = r.right() - 1.0 - tk.sp.x4 - verbs_w + vg;
    crate::device::tile_verbs(b, f, ix, hy + (hh - ic) / 2.0, (ic, ic));
    if folded {
        return y + card_h;
    }
    let y0 = y + head_h;
    let iw = r.w - 2.0;
    let cw = (iw / cols as f32).floor();
    for (i, p) in rows.iter().enumerate() {
        let row = i / cols;
        let col = i % cols;
        let last = row + 1 == n_rows;
        let w = if col + 1 == cols {
            iw - cw * col as f32
        } else {
            cw
        };
        let rr = R::new(
            r.x + 1.0 + cw * col as f32,
            y0 + cell_h * row as f32,
            w,
            cell_h,
        );
        // Seules les cases visibles se posent.
        let vis_y = rr.y - b.dy;
        if vis_y + rr.h < list.y || vis_y > list.bottom() {
            continue;
        }
        // La derniere rangee suit les coins du bas de la carte.
        let mut k = 0u8;
        if last && col == 0 {
            k |= cp_ui::paint::Corners::BL;
        }
        if last && col + 1 == cols {
            k |= cp_ui::paint::Corners::BR;
        }
        param_row(b, v, d, p, rr, k);
    }
    if rows.is_empty() {
        b.text(
            R::new(r.x + tk.sp.x8, y0, r.w - 2.0 * tk.sp.x8, b.s(22.0)),
            if v.search.text.trim().is_empty() {
                "—"
            } else {
                "no match"
            },
            F::Label,
            c.disabled,
            Align::Left,
        );
    }
    y + card_h
}

/// Une rangee de parametre (la maquette) : 30 px et son trait, 4 px dedans ;
/// le petit bouton, le nom et la valeur sur deux lignes de 13 px, les
/// pastilles X / Y a droite. `k` : les coins de la carte qu'elle touche.
fn param_row(b: &mut B, v: &View, d: &Data, p: &crate::ParamRow, r: R, k: u8) {
    let th = b.th;
    let tk = b.tk;
    let c = tk.c;
    let ps = d.t.params.get(&p.key).cloned().unwrap_or_default();
    let standby = d.plan.standby.contains(&p.key);
    // La teinte : suivie (le fond d'une case posee), ou menee par la source
    // survolee (sa couleur).
    let hover_slot = v.hover.source().or(v.carry.map(|c| c.0));
    let driven_by_hover = hover_slot.is_some_and(|s| ps.sel && ps.srcs.iter().any(|x| x.slot == s));
    if driven_by_hover {
        b.push(
            r,
            Ctl::None,
            Look::Panel(Shade::Flat(
                src_color(th, hover_slot.unwrap_or(0)).fade(0.22),
                k,
            )),
            "",
        );
    } else if ps.sel {
        b.push(r, Ctl::None, Look::Panel(Shade::Flat(c.raised, k)), "");
    }
    // Le trait du bas (plus court la ou la carte s'arrondit).
    let rk = tk.r.band;
    let (sl, sr) = (
        if k & cp_ui::paint::Corners::BL != 0 {
            rk
        } else {
            0.0
        },
        if k & cp_ui::paint::Corners::BR != 0 {
            rk
        } else {
            0.0
        },
    );
    b.push(
        R::new(r.x + sl, r.bottom() - 1.0, r.w - sl - sr, 1.0),
        Ctl::None,
        Look::Sep,
        "",
    );
    let row = R::new(r.x, r.y, r.w, r.h - 1.0);
    let key = p.key.clone();
    let kc = tk.h.row;
    let kx = row.x + tk.sp.x4;
    let rings = rings_of(d, th, &ps, standby);
    let hl = hover_slot
        .filter(|s| ps.srcs.iter().any(|x| x.slot == *s))
        .map(|s| src_color(th, s));
    let base = if ps.sel || !ps.srcs.is_empty() {
        ps.base
    } else {
        p.live
    };
    let tip = param_tip(d, p, &ps, standby);
    b.push(
        R::new(kx, (row.cy() - kc / 2.0).round(), kc, kc),
        Ctl::Knob(key.clone()),
        Look::Knob {
            v: base,
            depth: knob_depth(v, d, &ps),
            bipolar: false,
            enabled: true,
            rings,
            live: Some(p.live),
            label: String::new(),
            value: String::new(),
            hl,
            size: tk.s(20.0),
            dim: !ps.sel && ps.srcs.is_empty(),
            face: Face::Dial,
        },
        &tip,
    );
    // Les axes du pad, a droite : X, Y (creuses, 18 px, 3), inverser.
    let aw = tk.h.xs;
    let ag = tk.sp.x2;
    let axes = row.w >= b.s(200.0);
    let ax0 = if axes {
        row.right() - tk.sp.x4 - 3.0 * aw - 2.0 * ag
    } else {
        row.right()
    };
    let pad_writes =
        ps.pad_drives() || (!ps.srcs.is_empty() && !standby && d.plan.bus_of.contains_key(&p.key));
    for i in (0..3u8).filter(|_| axes) {
        let on = match i {
            0 => ps.x,
            1 => ps.y,
            _ => ps.inv,
        };
        let live = ps.sel || on;
        let rr = R::new(
            ax0 + (aw + ag) * i as f32,
            (row.cy() - aw / 2.0).round(),
            aw,
            aw,
        );
        let tip = match i {
            0 => "X: the pad's X axis moves this param",
            1 => "Y: the pad's Y axis moves this param",
            _ => "Invert",
        };
        if i == 2 {
            b.push(
                rr,
                Ctl::Chip(key.clone(), i),
                Look::IconChip {
                    icon: Icon::FlipVertical,
                    on,
                    enabled: live,
                    color: Some(amber()),
                },
                tip,
            );
        } else {
            b.push(
                rr,
                Ctl::Chip(key.clone(), i),
                Look::Chip {
                    label: if i == 0 { "X".into() } else { "Y".into() },
                    on: on && ps.sel && pad_writes,
                    standby: on && ps.sel && !pad_writes,
                    amber: false,
                    enabled: live,
                    kind: Chip::Pair,
                },
                tip,
            );
        }
    }
    // Le nom (un clic : suivi), la valeur, les sources : deux lignes de 13
    // px centrees ; une seule ligne, centree.
    let nx = kx + kc + tk.sp.x6;
    let nw = (ax0 - nx - tk.sp.x6).max(b.s(20.0));
    let line = tk.s(13.0);
    let two = v.show_values || !ps.srcs.is_empty();
    let top = if two {
        row.y + ((row.h - 2.0 * line) / 2.0).round()
    } else {
        row.y + ((row.h - line) / 2.0).round()
    };
    b.push(
        R::new(nx, top, nw, line),
        Ctl::Sel(key.clone()),
        Look::Text {
            s: p.name.clone(),
            font: F::Label,
            color: c.text_hi,
            align: Align::Left,
        },
        if ps.sel {
            "Tracked: click to untrack"
        } else {
            "Click to track this param"
        },
    );
    let mut x = nx;
    if v.show_values {
        let t = match p.steps {
            2 => {
                if p.live >= 0.5 {
                    "On".to_string()
                } else {
                    "Off".to_string()
                }
            }
            _ => p.text.clone(),
        };
        let vw = (tk.text_w(F::Small, &t) + 4.0).min(nw * 0.6).max(b.s(20.0));
        b.text(
            R::new(x, top + line, vw, line),
            &t,
            F::Small,
            c.dim,
            Align::Left,
        );
        x += vw + tk.sp.x6;
    }
    if !two {
        return;
    }
    // Les sources : leurs pastilles (un clic : leur menu).
    let dots: Vec<(Color, bool)> = ps
        .srcs
        .iter()
        .map(|s| (src_color(th, s.slot), s.off))
        .collect();
    let label = if ps.srcs.len() == 1 {
        short_label(ps.srcs[0].slot)
    } else {
        String::new()
    };
    let sw = (nx + nw - x).max(b.s(16.0));
    b.push(
        R::new(x, top + line, sw, line),
        Ctl::Src(key),
        Look::SrcLabel { dots, label },
        "Sources: click for the source menu",
    );
}

fn is_black(n: u8) -> bool {
    matches!(n % 12, 1 | 3 | 6 | 8 | 10)
}

/// Le nom d'une note (60 = C4).
pub fn note_name(n: u8) -> String {
    const N: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    format!("{}{}", N[(n % 12) as usize], (n / 12) as i32 - 1)
}

/// La profondeur que tire Alt + glisser : la premiere source, ou en mode Map
/// celle de la source choisie dans le rack (0 si elle n'y est pas encore).
pub(crate) fn knob_depth(v: &View, d: &Data, ps: &PState) -> f64 {
    let g = d.t.pad.gesture_range;
    if v.map {
        ps.index_of(v.sel_slot).map_or(0.0, |i| ps.span(i, g))
    } else {
        ps.span(0, g)
    }
}

/// Le pad ajoute-t-il son mouvement a ce parametre que des sources menent (le
/// quatrieme passager d'un bus de somme) ? La regle du plan (`pad_rides`).
fn pad_rides(d: &Data, key: &str, ps: &PState) -> bool {
    !ps.srcs.is_empty()
        && ps.srcs.len() < 4
        && (ps.x || ps.y)
        && d.bridge
        && !d.t.pad.granular
        && d.plan.bus_of.contains_key(key)
        && !d.plan.standby.contains(key)
}

/// Ce qu'un parametre mene joue a l'instant, calcule du modele (la loi du
/// module, `fxc_live`) : la base, et ce qu'y ajoutent les sources (leurs
/// montants modules compris) ou le pad.
pub fn live_of(d: &Data, key: &str, ps: &PState) -> f64 {
    let pad = &d.t.pad;
    let g = pad.gesture_range;
    if ps.srcs.is_empty() {
        // Le pad seul ; sans le bridge, ou en grains (il ecrit les bases),
        // aucun lien ne joue.
        if !d.bridge || pad.granular {
            return ps.base;
        }
        return cp_fxc::pad::pad_value(ps.base, ps.span(0, g), ps.x, ps.y, pad);
    }
    let mut sum = 0.0;
    for (i, s) in ps.srcs.iter().enumerate().filter(|(_, s)| !s.off) {
        if let Some(sv) = d.src.get(&s.slot) {
            let (_, _, now) = span_reach(d, ps, i);
            sum += now * (sv - link_center(d, s.slot, s.pol));
        }
    }
    if pad_rides(d, key, ps) {
        sum += ps.span(0, g) * cp_fxc::pad::pad_delta(ps.x, ps.y, pad);
    }
    (ps.base + sum).clamp(0.0, 1.0)
}

/// Ce que l'infobulle dit du pad : ses axes, et la course qu'il donne.
fn pad_line(d: &Data, ps: &PState) -> String {
    let axis = match (ps.x, ps.y) {
        (true, true) => "Pad XY",
        (true, false) => "Pad X",
        _ => "Pad Y",
    };
    format!(
        "{axis}  {:+.0} %",
        ps.span(0, d.t.pad.gesture_range) * 100.0
    )
}

/// Les boutons des effets internes menes (par des sources ou par le pad) :
/// leurs anneaux, leur profondeur (Alt + glisser), et ce qu'ils jouent.
fn dress_internal(items: &mut [Item], v: &View, d: &Data, th: &Theme) {
    let first = crate::First::of(crate::shapes::shape_of(d, v.sel_slot));
    for it in items.iter_mut() {
        let Some(key) = crate::internal_key(&it.ctl, &d.guids, v.sel_slot, first) else {
            continue;
        };
        let Some(ps) = d.t.params.get(&key) else {
            continue;
        };
        if !ps.led() {
            continue;
        }
        // Un reglage module ailleurs que sur lui-meme (le PITCH d'une couche
        // de CP Source, par son PITCH MOD) : le bouton garde sa valeur, ses
        // anneaux se posent autour d'elle, a l'echelle du bouton.
        let own = match &it.ctl {
            crate::Ctl::Js(_, p) => key.ends_with(&format!("#{p}")),
            _ => true,
        };
        if let Look::Knob {
            v: kv,
            depth,
            rings,
            live,
            hl,
            ..
        } = &mut it.look
        {
            // Le bouton montre sa base, le point la valeur jouee (comme un
            // parametre d'effet) : la valeur lue sur le JSFX est deja modulee,
            // le bouton suivait le point a chaque relecture.
            let k = if own { 1.0 } else { landing_scale(&it.ctl) };
            let mut shown = ps.clone();
            if !own {
                shown.base = *kv;
                // La portee est la profondeur du premier lien (ou du pad).
                shown.range *= k;
                for s in shown.srcs.iter_mut() {
                    s.depth *= k;
                }
            }
            *kv = shown.base;
            *rings = rings_of(d, th, &shown, false);
            *depth = knob_depth(v, d, ps);
            *live = Some(live_of(d, &key, &shown));
            // Un reglage de forme : le modele et ses liens parlent le
            // normalise de REAPER (lineaire sur la course du curseur), le
            // bouton sa loi (`shapes::knob` : logarithmique pour la vitesse
            // et la duree) ; la base, le point joue et les bords des anneaux
            // passent de l'un a l'autre.
            if let (crate::Ctl::ShapeKnob(_), Some((_, p))) =
                (&it.ctl, cp_fxc::model::split_pkey(&key))
            {
                use cp_fxc::slots::shapes::{field_of, knob, raw};
                if let Some((_, fld)) = field_of(p) {
                    let k = |lin: f64| knob(fld, raw(p, lin));
                    *kv = k(*kv);
                    for r in rings.iter_mut() {
                        r.lo = k(r.lo);
                        r.hi = k(r.hi);
                    }
                    *live = live.map(k);
                }
            }
            let hover = v.hover.source().or(v.carry.map(|c| c.0));
            *hl = hover
                .filter(|s| ps.srcs.iter().any(|x| x.slot == *s))
                .map(|s| src_color(th, s));
            let g = d.t.pad.gesture_range;
            for (i, s) in ps.srcs.iter().enumerate() {
                let dep = ps.span(i, g) * 100.0;
                it.tip
                    .push_str(&format!("\n{} {dep:+.0} %", label_of(d, s.slot)));
            }
            if ps.pad_drives() || pad_rides(d, &key, ps) {
                it.tip.push_str(&format!("\n{}", pad_line(d, ps)));
            }
            it.tip.push_str(if ps.srcs.is_empty() {
                "\nAlt+drag: depth · Alt+click: release"
            } else {
                "\nAlt+drag: depth · Alt+click: release · Shift+click: bypass"
            });
        }
    }
}

/// L'echelle d'une profondeur posee sur la piste d'atterrissage d'un bouton,
/// en course de ce bouton : PITCH MOD (+-48 demi-tons) sous PITCH (+-24).
fn landing_scale(c: &crate::Ctl) -> f64 {
    match c {
        crate::Ctl::Js(crate::panels::SRC, p) if *p != cp_source::link_target(*p) => 2.0,
        _ => 1.0,
    }
}

/// Le neutre d'un lien (sa polarite, sinon celle de sa source).
pub(crate) fn link_center(d: &Data, slot: i32, pol: Option<cp_fxc::slots::Pol>) -> f64 {
    if let Some(p) = pol {
        return p.center();
    }
    let uni = match band_of(slot) {
        Some(Band::Shape(_)) => crate::shapes::shape_of(d, slot).is_some_and(|s| !s.bipolar),
        _ => false,
    };
    source_center(slot, uni)
}

/// La fenetre que parcourt ce qui mene d'abord un parametre : sa premiere
/// source, sinon le pad. Aucune : rien ne le mene.
pub(crate) fn first_window(d: &Data, ps: &PState) -> Option<(f64, f64)> {
    let pad = &d.t.pad;
    let c = match ps.srcs.first() {
        Some(s) => link_center(d, s.slot, s.pol),
        None => match (ps.x, ps.y) {
            (true, true) => (pad.ax + pad.ay) / 2.0,
            (true, false) => pad.ax,
            _ => pad.ay,
        },
    };
    ps.led()
        .then(|| mod_window(ps.base, ps.span(0, pad.gesture_range), c))
}

/// Les anneaux d'un parametre : la fenetre de chaque source, ou celle du
/// pad.
pub(crate) fn rings_of(d: &Data, th: &Theme, ps: &PState, standby: bool) -> Vec<Ring> {
    let g = d.t.pad.gesture_range;
    let mut out = Vec::new();
    if ps.srcs.is_empty() {
        if let Some((lo, hi)) = first_window(d, ps) {
            out.push(Ring {
                lo,
                hi,
                color: th.accent,
                thin: false,
                dim: false,
                swell: None,
            });
        }
        return out;
    }
    let many = ps.srcs.len() > 1;
    for (i, s) in ps.srcs.iter().enumerate() {
        let c = link_center(d, s.slot, s.pol);
        let (mut lo, mut hi) = mod_window(ps.base, ps.span(i, g), c);
        let mut swell = None;
        if s.dmods.iter().any(|m| !m.off) {
            // Un montant module : ce qu'il parcourt toujours (l'arc plein),
            // la fenetre la plus large, celle de l'instant.
            let (a, b, now) = span_reach(d, ps, i);
            let w = |x: f64| {
                let (p, q) = mod_window(ps.base, x, c);
                (p.min(q), p.max(q))
            };
            let small = if a * b <= 0.0 {
                0.0
            } else if a > 0.0 {
                a
            } else {
                b
            };
            (lo, hi) = mod_window(ps.base, small, c);
            let (wa, wb) = (w(a), w(b));
            swell = Some(Swell {
                max: (wa.0.min(wb.0), wa.1.max(wb.1)),
                now: w(now),
            });
        }
        out.push(Ring {
            lo,
            hi,
            color: src_color(th, s.slot),
            thin: many,
            dim: s.off,
            swell,
        });
    }
    let _ = standby;
    out
}

/// Ce que vaut la profondeur effective de la source `i` (multipliee par
/// `gesture_range`) quand des liens sur elle la modulent : (la plus basse,
/// la plus haute, celle de l'instant, que les sources vives menent).
pub(crate) fn span_reach(d: &Data, ps: &PState, i: usize) -> (f64, f64, f64) {
    let g = d.t.pad.gesture_range;
    let Some(s) = ps.srcs.get(i) else {
        return (0.0, 0.0, 0.0);
    };
    let span = ps.span(i, g);
    cp_fxc::links::depth_reach(
        s,
        span,
        g,
        &|slot, pol| link_center(d, slot, pol),
        &|slot| d.src.get(&slot).copied(),
    )
}

pub(crate) fn param_tip(d: &Data, p: &crate::ParamRow, ps: &PState, standby: bool) -> String {
    let mut t = p.name.clone();
    if ps.srcs.is_empty() {
        if ps.pad_drives() {
            t.push_str(&format!("\n{}", pad_line(d, ps)));
        } else if ps.sel {
            t.push_str("\n(tracked)");
        } else {
            t.push_str("\n(not tracked)");
        }
    } else {
        for (i, s) in ps.srcs.iter().enumerate() {
            let dep = ps.span(i, d.t.pad.gesture_range) * 100.0;
            t.push_str(&format!(
                "\n{}  {:+.0} %{}",
                label_of(d, s.slot),
                dep,
                if s.off { " (bypassed)" } else { "" }
            ));
        }
        if standby {
            t.push_str("\npad axis standing by - no room left on a sum bus");
        }
    }
    if ps.inv {
        t.push_str("\n[INVERTED]");
    }
    t.push_str("\nDrag: base · Alt+drag: depth · Shift: fine\nAlt+click: release · Shift+click: bypass the sources");
    t
}

fn links_tab(b: &mut B, _v: &View, d: &Data, r: R) -> f32 {
    // Les liens de la piste (la maquette : des rangees de 22 px, un point de
    // 7 px, le nom, la profondeur) : le parametre, puis chaque source, sa
    // profondeur et son retrait.
    let th = b.th;
    let tk = b.tk;
    let c = tk.c;
    let mut y = r.y;
    let lh = tk.h.md;
    let names: std::collections::BTreeMap<&str, (&str, &str)> = d
        .named_rows()
        .flat_map(|f| {
            f.params
                .iter()
                .map(move |p| (p.key.as_str(), (p.name.as_str(), f.name.as_str())))
        })
        .collect();
    let mut n = 0;
    let ds = tk.s(7.0);
    let vw = tk.s(40.0);
    for (k, ps) in
        d.t.params
            .iter()
            .filter(|(_, p)| p.sel && !p.srcs.is_empty())
    {
        let (pn, fxn) = names.get(k.as_str()).copied().unwrap_or(("?", "?"));
        b.text(
            R::new(r.x, y, r.w, lh),
            &format!("{pn} · {fxn}"),
            F::Strong,
            c.bright,
            Align::Left,
        );
        y += lh;
        for (i, s) in ps.srcs.iter().enumerate() {
            let col = src_color(th, s.slot);
            b.push(
                R::new(r.x + tk.sp.x4, y + (lh - ds) / 2.0, ds, ds),
                Ctl::None,
                Look::Dot {
                    color: col,
                    hollow: s.off,
                },
                "",
            );
            let lx = r.x + tk.sp.x4 + ds + tk.sp.x6;
            let lw = (r.w * 0.33).floor();
            b.text(
                R::new(lx, y, lw, lh),
                &label_of(d, s.slot),
                F::Label,
                c.text,
                Align::Left,
            );
            let fx = lx + lw + tk.sp.x6;
            let fw = (r.right() - lh - tk.sp.x4 - vw - tk.sp.x6 - fx).max(b.s(20.0));
            let dep = ps.span(i, 1.0);
            b.push(
                R::new(fx, y, fw, lh),
                Ctl::LinkDepth(k.clone(), i),
                Look::Fader {
                    v: (dep + 1.0) / 2.0,
                    label: String::new(),
                    enabled: !s.off,
                    bi: Some(col),
                },
                "Depth (double-click: zero)",
            );
            b.text(
                R::new(fx + fw + tk.sp.x6, y, vw, lh),
                &format!("{:+.0} %", dep * 100.0),
                F::Label,
                c.dim,
                Align::Right,
            );
            b.button(
                R::new(r.right() - lh, y, lh, lh),
                Ctl::LinkRemove(k.clone(), i),
                "",
                Some(Icon::X),
                false,
                "Remove this link",
            );
            y += lh;
            // Ce qui module la profondeur de ce lien.
            for (j, dm) in s.dmods.iter().enumerate() {
                let dc = src_color(th, dm.slot);
                let ix = r.x + tk.sp.x8 + ds;
                b.push(
                    R::new(ix, y + (lh - ds) / 2.0, ds, ds),
                    Ctl::None,
                    Look::Dot {
                        color: dc,
                        hollow: dm.off,
                    },
                    "",
                );
                b.text(
                    R::new(ix + ds + tk.sp.x6, y, lx + lw - ix - ds - tk.sp.x6, lh),
                    &format!("↳ {}", label_of(d, dm.slot)),
                    F::Label,
                    c.dim,
                    Align::Left,
                );
                b.push(
                    R::new(fx, y, fw, lh),
                    Ctl::DmodDepth(k.clone(), i, j),
                    Look::Fader {
                        v: (dm.depth + 1.0) / 2.0,
                        label: String::new(),
                        enabled: !dm.off,
                        bi: Some(dc),
                    },
                    "How much this source moves the depth above (double-click: zero)",
                );
                b.text(
                    R::new(fx + fw + tk.sp.x6, y, vw, lh),
                    &format!("{:+.0} %", dm.depth * 100.0),
                    F::Label,
                    c.dim,
                    Align::Right,
                );
                b.button(
                    R::new(r.right() - lh, y, lh, lh),
                    Ctl::DmodRemove(k.clone(), i, j),
                    "",
                    Some(Icon::X),
                    false,
                    "Remove this link on the link",
                );
                y += lh;
            }
        }
        y += tk.sp.x6;
        n += 1;
    }
    if n == 0 {
        b.text(
            R::new(r.x, y, r.w, lh),
            "no link on this track",
            F::Label,
            c.dim,
            Align::Left,
        );
        y += lh;
    }
    y - r.y
}

// ---------------------------------------------------------------------------
// Le rack des sources
// ---------------------------------------------------------------------------

fn rack(b: &mut B, v: &View, d: &Data, r: R) -> f32 {
    let tk = b.tk;
    if v.rack_fold {
        b.button(
            R::new(r.x, r.y, r.w, r.h),
            Ctl::Fold,
            "",
            Some(Icon::ChevronLeft),
            false,
            "Show the sources",
        );
        return 0.0;
    }
    // La maquette : 6 px dedans ; Mods / Links, un choix de 22 px a sa
    // taille (11 / 600, 12 px de chaque cote) ; a droite, le mode Map,
    // replier. Les « + » sont dans les tetes des categories.
    let pad = tk.inset.panel;
    let bh = tk.h.md;
    let row = R::new(r.x + pad, r.y + pad, r.w - 2.0 * pad, bh);
    let labels: &[&str] = &["Mods", "Links"];
    let sel = if v.rack_tab == 2 { 1 } else { 0 };
    let tips: &[&str] = &["The modulators of this track", "Every link of this track"];
    let mut ws = b.seg_widths(labels, F::LabelSemi, 12.0);
    // Un panneau etroit : le choix se resserre devant les deux boutons.
    if ws.iter().sum::<f32>() > row.w - 2.0 * (bh + tk.sp.x4) {
        ws = b.seg_widths(labels, F::LabelSemi, 6.0);
    }
    let parts: Vec<(Option<Icon>, &str)> = labels.iter().map(|l| (None, *l)).collect();
    b.seg_at(
        row.x,
        row.y,
        bh,
        &parts,
        &ws,
        sel,
        |i| Ctl::RackTab(if i == 1 { 2 } else { 0 }),
        tips,
        F::LabelSemi,
    );
    let ig = tk.sp.x4;
    b.icon_btn(
        R::new(row.right() - bh, row.y, bh, bh),
        Ctl::Fold,
        Icon::ChevronRight,
        false,
        "Fold the sources",
    );
    b.icon_btn(
        R::new(row.right() - 2.0 * bh - ig, row.y, bh, bh),
        Ctl::Map,
        Icon::Magnet,
        v.map,
        "Map: dragging any knob sets the selected source's depth (Esc leaves)",
    );
    let top = pad + bh + tk.sp.x6;
    let body = R::new(r.x, r.y + top, r.w, (r.h - top).max(0.0));
    b.push(body, Ctl::None, Look::Clip(1), "");
    b.clip = Some(1);
    b.dy = v.scroll[1];
    let inner = R::new(body.x + pad, body.y, body.w - 2.0 * pad, 0.0);
    let h = match v.rack_tab {
        2 => links_tab(b, v, d, inner) + pad,
        _ => sources_tab(b, v, d, inner) + pad,
    };
    b.clip = None;
    b.dy = 0.0;
    h
}

/// L'etat du globe d'un editeur de modulateur.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Glob {
    /// Un global du projet : un clic le rend a cette piste.
    Global,
    /// Une boucle de la piste : un clic la rend globale.
    Local,
    /// Il reste a sa piste (il suit ses notes, il vient du sequenceur) :
    /// l'aide dit pourquoi.
    Fixed(&'static str),
}

/// Le globe d'un editeur de modulateur : (allume, permis, aide).
pub(crate) fn glob_state(glob: Glob) -> (bool, bool, &'static str) {
    match glob {
        Glob::Global => (
            true,
            true,
            "Global: every track sees it · click: give it back to this track",
        ),
        Glob::Local => (false, true, "Make it global: every track will see it"),
        Glob::Fixed(t) => (false, false, t),
    }
}

/// Le globe d'une forme : un global du projet, une boucle de la piste (elle
/// peut le devenir), ou une forme qui suit les notes de sa piste.
pub(crate) fn shape_glob(m: &crate::ModRow) -> Glob {
    if m.global() {
        Glob::Global
    } else if m
        .shape
        .as_ref()
        .is_some_and(|s| s.mode == cp_shape::Mode::Loop)
    {
        Glob::Local
    } else {
        Glob::Fixed(NOT_GLOBAL_SHAPE)
    }
}

/// Un modulateur qui suit les notes de sa piste.
pub(crate) const NOT_GLOBAL_NOTES: &str = "It follows this track's notes: it stays on this track";

/// La tete d'un editeur de modulateur (la maquette) : le point de sa
/// couleur, son nom, le globe, l'interrupteur (22 x 20, 6 px entre eux).
/// Le point se tire sur un bouton, comme celui de la tuile de `slot`.
/// `reserve` : la place a laisser a gauche du globe (la puce AMP d'ENV 1).
/// Rend le bord gauche de cette place.
#[allow(clippy::too_many_arguments)]
pub(crate) fn mod_head(
    b: &mut B,
    r: R,
    slot: i32,
    title: &str,
    on: bool,
    power: bool,
    glob: Glob,
    reserve: f32,
) -> f32 {
    let tk = b.tk;
    let c = tk.c;
    let bh = tk.h.sm;
    let pw = tk.h.md;
    let g = tk.sp.x6;
    let ds = tk.s(7.0);
    b.grip(
        (r.x + ds / 2.0, r.y + bh / 2.0),
        ds,
        tk.s(20.0),
        Ctl::HeadDot(slot),
        src_color(b.th, slot),
        !on,
    );
    let px = r.right() - pw;
    b.button_ex(
        R::new(px, r.y, pw, bh),
        Ctl::SlotOn,
        "",
        Some(Icon::Power),
        on,
        power,
        Tone::Power,
        if power {
            "Turn this modulator on or off"
        } else {
            "Nothing to turn off: it drives nothing yet"
        },
    );
    let gx = px - g - pw;
    let (gon, gok, gtip) = glob_state(glob);
    b.button_ex(
        R::new(gx, r.y, pw, bh),
        Ctl::ModGlobal,
        "",
        Some(Icon::Globe),
        gon,
        gok,
        Tone::Outline,
        gtip,
    );
    let rx = gx - g - reserve;
    let tx = r.x + ds + g;
    b.text(
        R::new(tx, r.y, (rx - g - tx).max(0.0), bh),
        title,
        F::Strong,
        c.bright,
        Align::Left,
    );
    rx
}

/// La tete d'une categorie (la maquette : 14 px, 10 / 700 espace, le
/// compte en 10 / 400 estompe, le « + » de 18 x 16 a droite).
fn cat_head(b: &mut B, r: R, cat: Cat, n: usize, add: Option<&str>) {
    let tk = b.tk;
    let c = tk.c;
    let g = tk.sp.x5;
    let mut x = r.x;
    if cat == Cat::Global {
        let isz = tk.icon.sm as f32;
        b.glyph(R::new(x, r.y, isz, r.h), Icon::Globe, c.dim);
        x += isz + g;
    }
    let t = cat.title();
    let tw = (tk.text_w(F::Band, t) + 1.0).ceil();
    b.text(R::new(x, r.y, tw, r.h), t, F::Band, c.dim, Align::Left);
    x += tw + g;
    if n > 0 {
        let s = n.to_string();
        let nw = (tk.text_w(F::Small, &s) + 2.0).ceil();
        b.text(R::new(x, r.y, nw, r.h), &s, F::Small, c.faint, Align::Left);
    }
    if let Some(tip) = add {
        let (bw, bh) = (tk.s(18.0), tk.s(16.0));
        b.icon_btn(
            R::new(r.right() - bw, r.y + (r.h - bh) / 2.0, bw, bh),
            Ctl::ModAdd(cat.index()),
            Icon::Plus,
            false,
            tip,
        );
        if cat == Cat::Shape {
            b.icon_btn(
                R::new(r.right() - 2.0 * bw, r.y + (r.h - bh) / 2.0, bw, bh),
                Ctl::ShapesRoll,
                Icon::Dices,
                false,
                "New shapes: every loop is redrawn, its links stay",
            );
        }
    }
}

/// Une tuile a montrer.
struct TileOf {
    /// La source sur cette piste (aucune : un global sans copie ici).
    slot: Option<i32>,
    id: u32,
    name: String,
    /// La couleur d'un global sans copie (son rang).
    color: u8,
    /// Une place vide de SHAPES (`mods::idle_slots`) : rien sur la piste ;
    /// un clic, ou sa pastille tiree sur un bouton, y fait naitre un sinus.
    idle: bool,
    /// La source AMP, pas encore nee : son dessin est l'ampli de Source.
    amp: bool,
}

/// Les places vides de SHAPES sur la piste montree : (la place 1..16, le nom
/// qu'aura sa forme). Elles ne sont que montrees : rien d'autre (PATCH, ROLL,
/// les menus) ne les voit.
fn idle_shapes(d: &Data) -> Vec<(u8, String)> {
    let slot = |m: &crate::ModRow| cp_fxc::slots::shapes::slot(m.slot?).map(|n| n as u8);
    let (mut own, mut copies) = (Vec::new(), Vec::new());
    for m in d.mods {
        match slot(m) {
            Some(n) if m.global() => copies.push(n),
            Some(n) => own.push((n, m.name.as_str())),
            None => {}
        }
    }
    let mine: Vec<u8> = own.iter().map(|o| o.0).collect();
    mods::idle_slots(&mine, &copies)
        .into_iter()
        .map(|n| (n, mods::shape_name(&own, n)))
        .collect()
}

fn sources_tab(b: &mut B, v: &View, d: &Data, r: R) -> f32 {
    // Les tuiles de la maquette : quatre de front, 3 px entre elles, 36 px.
    let tk = b.tk;
    let mut y = r.y;
    let (ix, iw) = (r.x, r.w);
    let tg = tk.sp.x3;
    let cols = (((iw + tg) / (b.s(50.0) + tg)).floor() as usize).clamp(2, 4);
    let tw0 = ((iw - tg * (cols - 1) as f32) / cols as f32).floor();
    let th0 = tk.h.tile;
    let ds = tk.s(6.0);
    let tile = |b: &mut B, i: usize, y0: f32, t: &TileOf| {
        let x = ix + (tw0 + tg) * (i % cols) as f32;
        let yy = y0 + (th0 + tg) * (i / cols) as f32;
        let Some(slot) = t.slot else {
            // Un global qui n'est pas encore ici (eteint) : un clic l'y pose.
            b.push(
                R::new(x, yy, tw0, th0),
                Ctl::ModTile(t.id),
                Look::Tile {
                    title: t.name.clone(),
                    color: src_color(b.th, cp_fxc::slots::shapes::code(t.color as usize % 8 + 1)),
                    on: false,
                    count: 0,
                    pts: crate::shapes::mini(d, None, t.id),
                    glyph: crate::shapes::glyph_of(d, None, t.id),
                    phase: None,
                    sel: false,
                    hl: v.hover == Ctl::ModTile(t.id),
                    idle: false,
                },
                "Not on this track yet · click: use it here",
            );
            return;
        };
        let col = src_color(b.th, slot);
        let on = match band_of(slot) {
            _ if t.idle => false,
            Some(Band::Shape(_)) => crate::shapes::row_of(d, slot).is_some_and(|m| m.on),
            _ => !mods::muted(d.t, slot),
        };
        b.push(
            R::new(x, yy, tw0, th0),
            Ctl::Tile(slot),
            Look::Tile {
                title: t.name.clone(),
                color: col,
                on,
                count: d.t.use_count(slot),
                pts: if t.amp {
                    crate::shapes::wave_pts(&crate::shapes::amp_shape(d), 48)
                } else if t.idle {
                    crate::shapes::wave_pts(&cp_shape::Shape::default(), 48)
                } else {
                    crate::shapes::mini(d, Some(slot), 0)
                },
                glyph: if t.idle {
                    Some(!t.amp)
                } else {
                    crate::shapes::glyph_of(d, Some(slot), 0)
                },
                phase: crate::shapes::head(d, slot),
                sel: v.sel_slot == slot && !t.idle,
                hl: v.hover.source() == Some(slot),
                idle: t.idle,
            },
            if t.amp {
                "The amp of Source · drag its dot onto a knob · click: add it"
            } else if t.idle {
                "Not used yet · click: add this shape · drag its dot onto a knob"
            } else {
                "Click: edit · Alt+click: remove · drag the dot onto a knob · right-click: more"
            },
        );
        b.grip(
            (x + tk.s(5.0) + ds / 2.0, yy + tk.s(10.0)),
            ds,
            tk.s(16.0),
            Ctl::TileDot(slot),
            col,
            !on,
        );
    };
    let grid = |n: usize| (th0 + tg) * n.div_ceil(cols) as f32 - tg;
    // LES CATEGORIES, dans l'ordre de la maquette (SHAPES, SEQUENCER, NOTES,
    // GLOBAL). Une categorie ou l'on cree montre toujours sa tete et son
    // « + » ; SHAPES, toujours quatre tuiles (ses places vides attenuees, un
    // sinus chacune ; le compte ne dit que les formes) ; NOTES, toujours ses
    // quatre sources (rien a creer, rien a compter : leur effet se pose quand
    // on en tire une sur un bouton) ; SEQUENCER n'a ni « + » ni tete sans
    // sequenceur.
    let hh = tk.s(14.0);
    let mut first = true;
    for cat in Cat::ALL {
        let mut tiles: Vec<TileOf> = d
            .mods
            .iter()
            .filter(|m| {
                if cat == Cat::Global {
                    m.global()
                } else {
                    !m.global() && m.slot.and_then(Cat::of) == Some(cat)
                }
            })
            .map(|m| TileOf {
                slot: m.slot,
                id: m.id,
                name: m.name.clone(),
                color: m.color,
                idle: false,
                amp: false,
            })
            .collect();
        let fixed = |s: i32| TileOf {
            slot: Some(s),
            id: 0,
            name: mods::default_name(s),
            color: 0,
            idle: false,
            amp: false,
        };
        match cat {
            Cat::Shape => {
                tiles.extend(idle_shapes(d).into_iter().map(|(n, name)| TileOf {
                    name,
                    idle: true,
                    ..fixed(cp_fxc::slots::shapes::code(n as usize))
                }));
                // L'AMPLI DE SOURCE, toujours la : dans la premiere place
                // vide, ou apres les formes s'il n'y en a plus.
                if let Some((s, false)) = crate::shapes::amp_source(d) {
                    let amp = TileOf {
                        name: mods::AMP_NAME.into(),
                        idle: true,
                        amp: true,
                        ..fixed(s)
                    };
                    match tiles.iter_mut().find(|t| t.slot == Some(s)) {
                        Some(t) => *t = amp,
                        None => tiles.push(amp),
                    }
                }
                tiles.sort_by_key(|t| t.slot);
            }
            Cat::Seq if d.seq.is_some() => tiles.extend([221, 222].map(fixed)),
            Cat::Note => {
                for s in 231..=234 {
                    if !tiles.iter().any(|t| t.slot == Some(s)) {
                        tiles.push(fixed(s));
                    }
                }
                tiles.sort_by_key(|t| t.slot);
            }
            _ => {}
        }
        let count = match cat {
            Cat::Note => 0,
            _ => tiles.iter().filter(|t| !t.idle).count(),
        };
        let shapes_here = d
            .mods
            .iter()
            .filter(|m| m.slot.and_then(Cat::of) == Some(Cat::Shape))
            .count();
        let add = match cat {
            Cat::Shape => (shapes_here < cp_fxc::slots::shapes::SLOTS)
                .then_some("A new shape: a loop, an envelope or steps"),
            Cat::Global => Some("A new global shape: every track sees it"),
            Cat::Seq | Cat::Note => None,
        };
        if cat == Cat::Seq && tiles.is_empty() {
            continue;
        }
        if !first {
            y += tk.sp.x6;
        }
        first = false;
        cat_head(b, R::new(ix, y, iw, hh), cat, count, add);
        y += hh;
        if tiles.is_empty() {
            continue;
        }
        y += tk.sp.x3;
        for (i, t) in tiles.iter().enumerate() {
            tile(b, i, y, t);
        }
        y += grid(tiles.len());
    }
    // L'editeur sous les tuiles (la maquette) : un trait, 6 px, l'editeur ;
    // seulement pour un modulateur qui existe et qui est choisi (les sources
    // de note sont toujours la).
    let sel = v.sel_slot;
    let there = match band_of(sel) {
        Some(Band::Seq(_)) => d.seq.is_some(),
        Some(Band::Note(_)) => true,
        _ => d.mods.iter().any(|m| m.slot == Some(sel)),
    };
    if !there {
        return y - r.y;
    }
    b.panel(R::new(r.x, y + tk.sp.x6, r.w, 1.0), Shade::Rule);
    y += tk.sp.x6 + 1.0 + tk.sp.x6;
    y = mod_editor(b, v, d, sel, R::new(ix, y, iw, 0.0));
    y - r.y
}

/// Un modulateur qui suit les notes de sa piste (une forme qui n'est pas
/// une boucle).
pub(crate) const NOT_GLOBAL_SHAPE: &str =
    "It follows this track's notes: only a loop can become global";

/// L'editeur d'un modulateur (une forme, une source de note, une voie du
/// sequenceur) : sous les tuiles, ou dans l'inspecteur de PATCH (le meme).
/// Rend le bas.
pub(crate) fn mod_editor(b: &mut B, v: &View, d: &Data, sel: i32, er: R) -> f32 {
    let row = d.mods.iter().find(|m| m.slot == Some(sel));
    let title = row.map_or_else(|| mods::default_name(sel), |m| m.name.clone());
    match band_of(sel) {
        Some(Band::Shape(_)) => {
            let glob = row.map_or(Glob::Fixed(NOT_GLOBAL_SHAPE), shape_glob);
            crate::shapes::shape_editor(b, v, d, sel, &title, glob, er)
        }
        _ => src_editor(b, d, sel, &title, er),
    }
}

/// L'editeur d'une source de note ou d'une voie du sequenceur : sa tete, ce
/// qu'elle mene. Rend le bas.
fn src_editor(b: &mut B, d: &Data, slot: i32, title: &str, r: R) -> f32 {
    let tk = b.tk;
    let col = src_color(b.th, slot);
    let live = mods::used_sources(d.t).contains(&slot);
    let glob = Glob::Fixed(if matches!(band_of(slot), Some(Band::Seq(_))) {
        "It comes with the sequencer: it stays on this track"
    } else {
        NOT_GLOBAL_NOTES
    });
    mod_head(
        b,
        R::new(r.x, r.y, r.w, tk.h.sm),
        slot,
        title,
        !mods::muted(d.t, slot),
        live,
        glob,
        0.0,
    );
    let mut y = r.y + tk.h.sm + tk.sp.x5;
    // Son dessin en grand (44 px, celui de sa tuile).
    let pts: Vec<(f32, f32)> = match band_of(slot) {
        Some(Band::Seq(n)) => crate::draw::seq_heights(n)
            .iter()
            .enumerate()
            .flat_map(|(i, h)| [(i as f32 / 8.0, *h), ((i + 1) as f32 / 8.0, *h)])
            .collect(),
        _ => crate::draw::note_pts(slot).to_vec(),
    };
    let wh = tk.s(44.0);
    let on = !mods::muted(d.t, slot);
    b.push(
        R::new(r.x, y, r.w, wh),
        Ctl::None,
        Look::Wave {
            pts,
            color: if on { col } else { tk.c.disabled.fade(0.6) },
            phase: None,
        },
        "",
    );
    y += wh + tk.sp.x5;
    targets(b, d, slot, col, r, y)
}

/// Ce que la source `slot` mene, et de combien (la maquette : le nom, une
/// barre de 10 px remplie depuis le milieu, la valeur dans 36 px a droite) ;
/// rien : une ligne estompee. Rend le bas.
pub(crate) fn targets(b: &mut B, d: &Data, slot: i32, col: Color, r: R, y0: f32) -> f32 {
    let tk = b.tk;
    let c = tk.c;
    let bh = tk.h.sm;
    let mut y = y0;
    let names: std::collections::BTreeMap<&str, &str> = d
        .named_rows()
        .flat_map(|f| f.params.iter().map(|p| (p.key.as_str(), p.name.as_str())))
        .collect();
    let lw = if r.w >= tk.s(300.0) {
        tk.s(120.0)
    } else {
        tk.s(92.0)
    };
    let vw = tk.s(36.0);
    let fx = r.x + lw + tk.sp.x6;
    let fw = (r.right() - vw - tk.sp.x6 - fx).max(tk.s(20.0));
    for (k, ps) in d.t.params.iter().filter(|(_, p)| p.sel) {
        let direct = ps.index_of(slot);
        // Les montants que cette source module (la maquette ModPopup :
        // « Shape 1 · Cutoff » sous un coude).
        let nested = ps.srcs.iter().enumerate().flat_map(|(i, s)| {
            s.dmods
                .iter()
                .enumerate()
                .filter(|(_, m)| m.slot == slot)
                .map(move |(j, m)| (i, j, s.slot, m.depth))
        });
        if direct.is_none() && nested.clone().next().is_none() {
            continue;
        }
        // Un reglage qu'aucune rangee ne nomme (la Source sans ses noms) :
        // celui de sa table.
        let name = names
            .get(k.as_str())
            .map_or_else(|| crate::patch::param_name(d, k), |n| n.to_string());
        let row = |b: &mut B, y: f32, label: &str, ctl: Ctl, dep: f64, tip: &str, elbow: bool| {
            let mut lx = r.x;
            if elbow {
                let ew = tk.s(10.0);
                b.push(
                    R::new(lx, y + ((bh - tk.s(14.0)) / 2.0).round(), ew, tk.s(14.0)),
                    Ctl::None,
                    Look::Elbow { arrow: false },
                    "",
                );
                lx += ew + tk.sp.x3;
            }
            b.push(
                R::new(lx, y, r.x + lw - lx, bh),
                Ctl::None,
                Look::Text {
                    s: label.to_string(),
                    font: F::Label,
                    color: c.text,
                    align: Align::Left,
                },
                tip,
            );
            b.push(
                R::new(fx, y, fw, bh),
                ctl,
                Look::Fader {
                    v: (dep + 1.0) / 2.0,
                    label: String::new(),
                    enabled: true,
                    bi: Some(col),
                },
                "Depth (double-click: zero)",
            );
            b.text(
                R::new(r.right() - vw, y, vw, bh),
                &format!("{:+.0} %", dep * 100.0),
                F::Label,
                c.dim,
                Align::Right,
            );
        };
        if let Some(i) = direct {
            row(
                b,
                y,
                &name,
                Ctl::LinkDepth(k.clone(), i),
                ps.span(i, 1.0),
                "",
                false,
            );
            y += bh;
        }
        for (i, j, parent, dep) in nested {
            let pn = label_of(d, parent);
            row(
                b,
                y,
                &format!("{pn} · {name}"),
                Ctl::DmodDepth(k.clone(), i, j),
                dep,
                &format!("The amount of {pn} on {name}"),
                true,
            );
            y += bh;
        }
    }
    if y == y0 {
        b.text(
            R::new(r.x, y, r.w, bh),
            "Drag the dot onto a knob",
            F::Label,
            c.dim,
            Align::Left,
        );
        y += bh;
    }
    y
}
