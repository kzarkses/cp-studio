//! Les popovers de CP Studio, dessines dans la vue, jamais un menu ou une
//! boite de Windows (regle de Cedric, 2026-11-25) : un menu (sous-menus,
//! coches, gestes), la saisie d'un nom, une confirmation, et le panneau de
//! reglages (des sections a gauche ; interrupteurs, choix segmentes,
//! curseurs, puces, compteurs, listes a cocher).
//!
//! Le popover ne sait rien de l'application. L'appelant le construit, lui
//! donne la taille de la vue et les mesures du texte ([`Pop::layout`]), le
//! dessine en dernier ([`Pop::draw`]), lui passe les evenements d'abord
//! ([`Pop::event`]) et recoit un [`Out`] qu'il applique. Rien ne bloque : un
//! menu de Windows tient le fil jusqu'au choix (et le module ne peut pas
//! s'appeler lui-meme pendant ce temps) ; celui-ci rend la main tout de
//! suite, le choix revient comme un geste.
//!
//! Tant qu'il est ouvert, il prend la souris et le clavier de la vue (un
//! clic dehors le ferme, comme un menu).

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// Le temps qu'un sous-menu attend avant de s'ouvrir ou de changer (la
/// souris qui passe ne fait rien basculer).
pub const SUB_DELAY: Duration = Duration::from_millis(200);

use cp_gfx::text::{Align, TextCache};
use cp_gfx::{Canvas, Color};

mod bank;
mod key;
mod quick;
mod shelf;
mod tracks;
pub use bank::{BankAct, BankData, BankItem, BankOut};
pub use key::{KEY_BANDS, KeyData, KeyKnob, KeyOut, KeyPlot, KeyRecipe, plain_track};
pub use quick::batch::{BATCH_MAX, QuickBatch, QuickTile, at_text};
pub use quick::{
    Glyph, QUICK_RECENT, QUICK_SIZE, QuickData, QuickGroup, QuickItem, QuickOut, draw_ear,
};
pub use tracks::{NEW_TRACK, TrackRow};

use crate::paint::{Corners, rline, rline_c, rrect, rrect_c};
use crate::tokens::Type;
use crate::{Button, Ev, Icon, IconCache, Role, TextField, Theme, Tokens, vk};

/// Un rectangle de la vue.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct R {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl R {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> R {
        R { x, y, w, h }
    }
    pub fn has(&self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn cy(&self) -> f32 {
        self.y + self.h * 0.5
    }
    fn shift(&self, dy: f32) -> R {
        R::new(self.x, self.y + dy, self.w, self.h)
    }
}

// ---------------------------------------------------------------------------
// Ce que l'appelant construit
// ---------------------------------------------------------------------------

/// Une ligne de menu.
#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    Item(Item),
    Sep,
    /// Un titre de groupe (discret, pas cliquable).
    Head(String),
    Sub {
        text: String,
        icon: Option<Icon>,
        entries: Vec<Entry>,
    },
    /// Des pastilles de couleur, a meme le menu : un clic rend `base` + le
    /// rang de la pastille (`Pick`).
    Colors {
        base: u32,
        colors: Vec<(u8, u8, u8)>,
        cols: usize,
        /// Celle d'aujourd'hui.
        on: Option<usize>,
    },
}

/// Un choix de menu.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: u32,
    pub text: String,
    pub icon: Option<Icon>,
    /// Une coche a droite.
    pub checked: bool,
    pub enabled: bool,
    /// Un geste qui detruit (supprimer) : rouge au survol.
    pub danger: bool,
    /// Le geste ou la touche qui fait la meme chose (a droite, discret).
    pub hint: String,
}

impl Entry {
    pub fn item(id: u32, text: impl Into<String>) -> Entry {
        Entry::Item(Item {
            id,
            text: text.into(),
            icon: None,
            checked: false,
            enabled: true,
            danger: false,
            hint: String::new(),
        })
    }
    pub fn check(id: u32, text: impl Into<String>, on: bool) -> Entry {
        let mut e = Entry::item(id, text);
        if let Entry::Item(i) = &mut e {
            i.checked = on;
        }
        e
    }
    pub fn head(text: impl Into<String>) -> Entry {
        Entry::Head(text.into())
    }
    pub fn sub(text: impl Into<String>, entries: Vec<Entry>) -> Entry {
        Entry::Sub {
            text: text.into(),
            icon: None,
            entries,
        }
    }
    /// Avec une icone devant.
    pub fn icon(mut self, ic: Icon) -> Entry {
        match &mut self {
            Entry::Item(i) => i.icon = Some(ic),
            Entry::Sub { icon, .. } => *icon = Some(ic),
            _ => {}
        }
        self
    }
    pub fn danger(mut self) -> Entry {
        if let Entry::Item(i) = &mut self {
            i.danger = true;
        }
        self
    }
    pub fn enabled(mut self, on: bool) -> Entry {
        if let Entry::Item(i) = &mut self {
            i.enabled = on;
        }
        self
    }
    pub fn hint(mut self, h: impl Into<String>) -> Entry {
        if let Entry::Item(i) = &mut self {
            i.hint = h.into();
        }
        self
    }
}

/// Une ligne du panneau de reglages.
#[derive(Clone, Debug, PartialEq)]
pub enum Row {
    /// Un titre de groupe.
    Head(String),
    Toggle {
        id: u32,
        label: String,
        on: bool,
    },
    /// Un choix parmi peu (boutons segmentes).
    Seg {
        id: u32,
        label: String,
        opts: Vec<String>,
        cur: usize,
    },
    /// Un curseur, `v` en 0..1 ; `text` : la valeur montree.
    Slider {
        id: u32,
        label: String,
        v: f64,
        text: String,
    },
    /// Une etendue (deux poignees, 0..1).
    Range {
        id: u32,
        label: String,
        lo: f64,
        hi: f64,
        text: String,
    },
    /// Un compteur (- valeur +).
    Step {
        id: u32,
        label: String,
        text: String,
    },
    /// Des puces allumees ou non.
    Chips {
        id: u32,
        label: String,
        chips: Vec<(String, bool)>,
    },
    /// Une liste a cocher : (texte, coche, a droite discret). `add` : le
    /// texte d'invite d'une saisie pour ajouter (vide : pas de saisie).
    Checks {
        id: u32,
        items: Vec<(String, bool, String)>,
        add: String,
        removable: bool,
    },
}

/// Une section du panneau (un onglet du rail de gauche).
#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub label: String,
    pub icon: Icon,
    pub rows: Vec<Row>,
}

/// Le panneau de reglages.
#[derive(Clone, Debug, PartialEq)]
pub struct Panel {
    pub title: String,
    pub icon: Icon,
    pub sections: Vec<Section>,
}

/// Ou va une touche quand un popover est ouvert.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyRoute {
    /// Au popover (la vue la prend, REAPER ne la voit pas).
    Eat,
    /// Du texte pour une saisie : la fenetre la recoit (WM_KEYDOWN puis
    /// WM_CHAR).
    Text,
    /// A REAPER (ses raccourcis restent actifs, comme sous un menu).
    Pass,
}

/// Ce que le popover rend a l'appelant.
#[derive(Clone, Debug, PartialEq)]
pub enum Out {
    /// Un geste du panneau d'une ecoute ([`Pop::key_panel`]).
    Key(KeyOut),
    /// Un choix de menu (le popover se ferme).
    Pick(u32),
    /// Le nom saisi (Entree ou le bouton ; le popover se ferme).
    Text(String),
    /// La confirmation (le popover se ferme).
    Yes,
    /// Ferme sans rien (Echap, un clic dehors, Annuler).
    Closed,
    // Le panneau (il reste ouvert ; l'appelant applique et le remet a jour
    // par `set_panel`).
    Toggle(u32),
    Seg(u32, usize),
    /// Un curseur bouge (0..1) ; `done` au relachement.
    Slide {
        id: u32,
        v: f64,
        done: bool,
    },
    Range {
        id: u32,
        lo: f64,
        hi: f64,
        done: bool,
    },
    /// Un pas du compteur (-1 ou +1).
    Step(u32, i32),
    Chip(u32, usize),
    Check(u32, usize),
    Remove(u32, usize),
    Add(u32, String),
    /// Le menu rapide d'ajout d'effet (il reste ouvert ; l'appelant garde
    /// le reglage).
    Quick(QuickOut),
    /// Les lots du menu rapide (il reste ouvert ; l'appelant pose les
    /// effets, puis [`Pop::set_batch`]).
    Batch(BatchOut),
    /// La liste des presets ([`Pop::bank`]) : charger sans fermer.
    Bank(BankOut),
}

/// Un geste des lots d'effets. Un effet du catalogue : son numero de ligne ;
/// une tuile : son `uid`. La reserve : ce que la liste montrait.
#[derive(Clone, Debug, PartialEq)]
pub enum BatchOut {
    Roll(Vec<u32>),
    /// Retirer une seule tuile au hasard.
    One(u32, Vec<u32>),
    /// Cet effet entre dans le lot, garde.
    Into(u32),
    Lock(u32),
    Remove(u32),
    Count(u8),
    Knobs(bool),
    /// Le caractere de ROLL (0..2, [`crate::kinds`]).
    Kind(u8),
    /// Le lot d'avant (-1) ou d'apres (1).
    Go(i32),
    /// Le lot quitte la chaine, l'histoire se vide.
    Drop,
    /// Le lot reste, le prochain s'ajoute apres.
    Keep,
}

impl Out {
    /// Le popover se ferme apres ce resultat.
    pub fn closes(&self) -> bool {
        matches!(
            self,
            Out::Pick(_)
                | Out::Text(_)
                | Out::Yes
                | Out::Closed
                | Out::Bank(BankOut::Load { close: true, .. })
        )
    }
}

// ---------------------------------------------------------------------------
// L'etat
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
enum Hit {
    None,
    Item(usize, usize),
    Ok,
    Cancel,
    Field,
    Close,
    Rail(usize),
    Toggle(u32),
    Seg(u32, usize),
    Track(u32),
    Minus(u32),
    Plus(u32),
    Chip(u32, usize),
    Check(u32, usize),
    Remove(u32, usize),
    AddField(u32),
    AddBtn(u32),
    /// Une pastille de couleur (son numero de choix).
    Swatch(u32),
    /// Une ligne d'une liste a chercher (son rang parmi celles montrees).
    Found(usize),
}

#[derive(Clone, Debug)]
struct Level {
    entries: Vec<Entry>,
    r: R,
    rows: Vec<R>,
    hot: Option<usize>,
    /// Le choix du niveau d'avant qui a ouvert celui-ci.
    from: Option<usize>,
}

#[derive(Clone, Debug)]
struct PanelState {
    p: Panel,
    cur: usize,
    scroll: f32,
    content_h: f32,
    adds: BTreeMap<u32, TextField>,
    focus: Option<u32>,
    content: R,
}

#[derive(Clone, Debug)]
enum Kind {
    Menu(Vec<Level>),
    Ask {
        title: String,
        field: TextField,
        ok: String,
    },
    Confirm {
        title: String,
        ok: String,
        danger: bool,
    },
    Panel(Box<PanelState>),
    /// Une liste a chercher : un champ deja actif, les lignes qui
    /// repondent ; fleches et Entree, ou un clic (`Pick` de son numero).
    Finder {
        field: TextField,
        items: Vec<FindItem>,
        /// Le rang choisi parmi les lignes montrees.
        hot: usize,
    },
    /// Le menu rapide d'ajout d'effet ([`Pop::quick`]).
    Quick(Box<quick::Quick>),
    /// Le panneau d'une ecoute ([`Pop::key_panel`]).
    Key(Box<key::KeyPan>),
    /// Le menu d'ajout de la Session ([`Pop::shelf`]).
    Shelf(Box<shelf::Shelf>),
    /// La liste des presets ([`Pop::bank`]).
    Bank(Box<bank::Bank>),
    /// La liste des pistes ([`Pop::tracks`]).
    Tracks(Box<tracks::Tracks>),
    /// Des pastilles de couleur, en grille : un clic choisit (`Pick` de son
    /// rang + 1), « Default » rend [`SWATCH_DEFAULT`].
    Swatches {
        title: String,
        colors: Vec<(u8, u8, u8)>,
        cols: usize,
        cur: Option<usize>,
    },
}

/// Le choix « Default » d'une grille de couleurs.
pub const SWATCH_DEFAULT: u32 = 1000;

/// Une ligne d'une liste a chercher ([`Pop::finder`]).
#[derive(Clone, Debug, PartialEq)]
pub struct FindItem {
    pub id: u32,
    pub text: String,
    /// A droite, discret (une categorie, un type).
    pub hint: String,
    /// Son groupe quand rien n'est tape (« FAVORITES », « RECENT ») ; vide :
    /// seulement trouve par la recherche.
    pub group: String,
    /// Toujours montree, en bas, recherche ou non (« All effects… »).
    pub pinned: bool,
}

/// Les lignes qu'on voit au plus dans une liste a chercher.
pub const FIND_ROWS: usize = 14;

/// Ce qu'une liste a chercher montre pour `query` : les rangs dans `items`,
/// et le titre de groupe a poser avant chacun (vide : aucun). Rien de tape :
/// les groupes, dans l'ordre ; sinon les lignes dont le texte et l'indice
/// contiennent chaque mot tape, sans doublon. Les lignes epinglees ferment
/// la liste.
pub fn find_shown(items: &[FindItem], query: &str) -> Vec<(usize, String)> {
    let words: Vec<String> = query.split_whitespace().map(|w| w.to_lowercase()).collect();
    let mut out: Vec<(usize, String)> = Vec::new();
    let mut seen: Vec<u32> = Vec::new();
    let mut last_group = String::new();
    for (i, it) in items.iter().enumerate() {
        if it.pinned || seen.contains(&it.id) {
            continue;
        }
        if out.len() >= FIND_ROWS {
            break;
        }
        if words.is_empty() {
            if it.group.is_empty() {
                continue;
            }
            let head = if it.group != last_group {
                last_group = it.group.clone();
                it.group.clone()
            } else {
                String::new()
            };
            seen.push(it.id);
            out.push((i, head));
        } else {
            let hay = format!("{} {}", it.text, it.hint).to_lowercase();
            if words.iter().all(|w| hay.contains(w.as_str())) {
                seen.push(it.id);
                out.push((i, String::new()));
            }
        }
    }
    for (i, it) in items.iter().enumerate() {
        if it.pinned {
            out.push((i, String::new()));
        }
    }
    out
}

/// Un geste de curseur en cours.
#[derive(Clone, Copy, Debug)]
struct Slide {
    id: u32,
    /// 0 : un curseur simple ; 1 : la poignee basse ; 2 : la haute.
    which: u8,
    track: R,
    other: f64,
}

/// Un popover ouvert.
#[derive(Clone, Debug)]
pub struct Pop {
    /// A quoi sert ce popover, pour l'appelant (rendu tel quel).
    pub ctx: u32,
    kind: Kind,
    at: (f32, f32),
    size: (f32, f32),
    /// Les corps dessines (un menu et ses sous-menus) : un clic hors de tous
    /// ferme.
    bodies: Vec<R>,
    hits: Vec<(R, Hit)>,
    hover: Hit,
    slide: Option<Slide>,
    /// Un bouton presse dans le popover depuis son ouverture (un menu ne
    /// choisit qu'au relachement d'un clic a lui, ou au bout d'un glisser).
    armed: bool,
    moved: bool,
    laid: bool,
    stamp: u32,
    /// La souris a l'evenement d'avant (la direction du geste).
    last: (f32, f32),
    /// Un sous-menu qui doit s'ouvrir (ou changer) : le niveau, le choix,
    /// depuis quand.
    pending: Option<(usize, usize, Instant)>,
}

impl Pop {
    fn new(ctx: u32, kind: Kind, x: f32, y: f32) -> Pop {
        Pop {
            ctx,
            kind,
            at: (x, y),
            size: (0.0, 0.0),
            bodies: Vec::new(),
            hits: Vec::new(),
            hover: Hit::None,
            slide: None,
            armed: false,
            moved: false,
            laid: false,
            stamp: 1,
            last: (x, y),
            pending: None,
        }
    }

    /// Une liste a chercher sous (x, y) : on tape, les lignes suivent ;
    /// fleches et Entree, ou un clic, choisissent (`Out::Pick(id)`).
    pub fn finder(ctx: u32, items: Vec<FindItem>, x: f32, y: f32) -> Pop {
        Pop::new(
            ctx,
            Kind::Finder {
                field: TextField::default(),
                items,
                hot: 0,
            },
            x,
            y,
        )
    }

    /// Le menu rapide d'ajout d'effet sous (x, y) (le bouton qui l'ouvre) :
    /// tout le catalogue, la recherche deja active. Un choix rend
    /// `Out::Pick(id)` ; une etoile, l'ordre, le rangement des tiers ou la
    /// taille rendent `Out::Quick` sans fermer.
    pub fn quick(ctx: u32, data: QuickData, x: f32, y: f32) -> Pop {
        Pop::new(ctx, Kind::Quick(Box::new(quick::Quick::new(data))), x, y)
    }

    /// Le panneau d'une ecoute : son bord gauche en `x` (a droite de la
    /// tranche) ; s'il n'y tient pas, son bord droit en `left` ; son haut en
    /// `y`.
    pub fn key_panel(ctx: u32, data: KeyData, x: f32, left: f32, y: f32) -> Pop {
        Pop::new(ctx, Kind::Key(Box::new(key::KeyPan::new(data, left))), x, y)
    }

    /// Le panneau d'une ecoute relit ses donnees (rien si c'est un autre
    /// popover).
    pub fn set_key(&mut self, data: KeyData) {
        if let Kind::Key(k) = &mut self.kind {
            if k.set(data) {
                self.stamp += 1;
            }
        }
    }

    /// Ce que montre le panneau d'une ecoute.
    pub fn key_data(&self) -> Option<&KeyData> {
        match &self.kind {
            Kind::Key(k) => Some(k.data()),
            _ => None,
        }
    }

    /// Un bouton du popover est tenu (son geste n'est pas fini).
    pub fn holding(&self) -> bool {
        match &self.kind {
            Kind::Key(k) => k.dragging(),
            _ => self.slide.is_some(),
        }
    }

    /// Le menu d'ajout de la Session (tous nos effets d'un regard, puis les
    /// tiers) sous (x, y).
    pub fn shelf(ctx: u32, data: QuickData, x: f32, y: f32) -> Pop {
        Pop::new(ctx, Kind::Shelf(Box::new(shelf::Shelf::new(data))), x, y)
    }

    /// La liste des presets, rangee par categorie, sous (x, y).
    pub fn bank(ctx: u32, data: BankData, x: f32, y: f32) -> Pop {
        Pop::new(ctx, Kind::Bank(Box::new(bank::Bank::new(data))), x, y)
    }

    /// Le preset charge a change pendant que la liste est ouverte.
    pub fn set_bank_cur(&mut self, name: &str) {
        if let Kind::Bank(b) = &mut self.kind {
            b.set_cur(name);
            self.stamp += 1;
        }
    }

    /// La liste des presets ouverte : combien de noms elle porte (meme avant
    /// son premier dessin), et le nom charge.
    pub fn bank_holds(&self) -> Option<(usize, Option<&str>)> {
        match &self.kind {
            Kind::Bank(b) => Some((b.d.items.len(), b.cur_name())),
            _ => None,
        }
    }

    /// Les presets que la liste montre, dans l'ordre.
    pub fn bank_shown(&self) -> Vec<String> {
        match &self.kind {
            Kind::Bank(b) => b.shown(),
            _ => Vec::new(),
        }
    }

    /// Les noms que ce menu montre en clair (ce qui repond).
    pub fn shelf_shown(&mut self) -> Vec<String> {
        match &mut self.kind {
            Kind::Shelf(s) => s.shown(),
            _ => Vec::new(),
        }
    }

    /// Les pistes du projet sous (x, y), `cur` la presente ; un choix rend
    /// son `id`, la derniere ligne [`NEW_TRACK`].
    pub fn tracks(ctx: u32, rows: Vec<TrackRow>, cur: Option<u32>, x: f32, y: f32) -> Pop {
        Pop::new(
            ctx,
            Kind::Tracks(Box::new(tracks::Tracks::new(rows, cur))),
            x,
            y,
        )
    }

    /// La liste des pistes, sans « New track ».
    pub fn no_new(mut self) -> Pop {
        if let Kind::Tracks(t) = &mut self.kind {
            t.no_new = true;
        }
        self
    }

    /// La liste des pistes est ouverte.
    pub fn is_tracks(&self) -> bool {
        matches!(self.kind, Kind::Tracks(_))
    }

    /// Les noms que la liste des pistes montre, dans l'ordre.
    pub fn track_names(&self) -> Vec<String> {
        match &self.kind {
            Kind::Tracks(t) => t.names(),
            _ => Vec::new(),
        }
    }

    /// Un point de la ligne de cette piste (les essais) ; elle est visible.
    pub fn track_spot(&self, id: u32) -> Option<(f32, f32)> {
        match &self.kind {
            Kind::Tracks(t) => t.spot(id),
            _ => None,
        }
    }

    /// L'infobulle de ce qui est sous la souris : un numero (il change avec
    /// elle), le texte.
    pub fn tip(&self) -> Option<(u32, String)> {
        match &self.kind {
            Kind::Key(k) => k.tip(),
            Kind::Shelf(s) => s.tip(),
            _ => None,
        }
    }

    /// L'etat des lots a change : le menu rapide ouvert le montre.
    pub fn set_batch(&mut self, b: Option<QuickBatch>) {
        if let Kind::Quick(q) = &mut self.kind {
            if q.set_batch(b) {
                self.stamp += 1;
            }
        }
    }

    /// Le menu rapide est ouvert.
    pub fn is_quick(&self) -> bool {
        matches!(self.kind, Kind::Quick(_))
    }

    /// Le menu rapide ouvert (les essais) : ou un tirage pioche, et combien.
    pub fn quick_pool(&mut self) -> Option<(String, usize)> {
        match &mut self.kind {
            Kind::Quick(q) => {
                let n = q.pool_ids().len();
                Some((q.pool_name().to_string(), n))
            }
            _ => None,
        }
    }

    /// Le menu rapide ouvert (les essais) : les noms montres, dans l'ordre.
    pub fn quick_rows(&mut self) -> Vec<String> {
        match &mut self.kind {
            Kind::Quick(q) => q.shown(),
            _ => Vec::new(),
        }
    }

    /// Le menu rapide ouvert : les titres de ses sections.
    pub fn quick_sections(&mut self) -> Vec<&'static str> {
        match &mut self.kind {
            Kind::Quick(q) => q.sections(),
            _ => Vec::new(),
        }
    }

    /// Le menu rapide ouvert : le numero de la ligne choisie.
    pub fn quick_selected(&mut self) -> Option<u32> {
        match &mut self.kind {
            Kind::Quick(q) => q.selected(),
            _ => None,
        }
    }

    /// Le menu rapide ouvert : nos effets passent-ils d'abord ?
    pub fn quick_ours_first(&self) -> Option<bool> {
        match &self.kind {
            Kind::Quick(q) => Some(q.ours_first()),
            _ => None,
        }
    }

    /// Ce que montre une liste a chercher ouverte (les essais) : les textes.
    pub fn finder_rows(&self) -> Vec<String> {
        match &self.kind {
            Kind::Finder { field, items, .. } => find_shown(items, &field.text)
                .into_iter()
                .map(|(i, _)| items[i].text.clone())
                .collect(),
            _ => Vec::new(),
        }
    }

    /// Une grille de couleurs, son coin haut-gauche en (x, y) : un clic sur
    /// une pastille la choisit (`Out::Pick(rang + 1)`), « Default » rend
    /// [`SWATCH_DEFAULT`] ; Echap ou un clic dehors ferment.
    pub fn swatches(
        ctx: u32,
        title: &str,
        colors: Vec<(u8, u8, u8)>,
        cols: usize,
        cur: Option<usize>,
        x: f32,
        y: f32,
    ) -> Pop {
        Pop::new(
            ctx,
            Kind::Swatches {
                title: title.to_string(),
                colors,
                cols: cols.max(1),
                cur,
            },
            x,
            y,
        )
    }

    /// Un menu, son coin haut-gauche en (x, y) (il se recale dans la vue).
    pub fn menu(ctx: u32, entries: Vec<Entry>, x: f32, y: f32) -> Pop {
        let lv = Level {
            entries,
            r: R::default(),
            rows: Vec::new(),
            hot: None,
            from: None,
        };
        Pop::new(ctx, Kind::Menu(vec![lv]), x, y)
    }

    /// La saisie d'un nom (le texte de depart tout choisi).
    pub fn ask(ctx: u32, title: &str, value: &str, ok: &str, x: f32, y: f32) -> Pop {
        let mut field = TextField::default();
        field.set(value);
        field.select_all();
        Pop::new(
            ctx,
            Kind::Ask {
                title: title.into(),
                field,
                ok: ok.into(),
            },
            x,
            y,
        )
    }

    /// Une confirmation (`danger` : le bouton est rouge).
    pub fn confirm(ctx: u32, title: &str, ok: &str, danger: bool, x: f32, y: f32) -> Pop {
        Pop::new(
            ctx,
            Kind::Confirm {
                title: title.into(),
                ok: ok.into(),
                danger,
            },
            x,
            y,
        )
    }

    /// Le panneau de reglages ; (x, y) : sous le bouton qui l'ouvre (le
    /// panneau s'aligne a sa droite).
    pub fn panel(ctx: u32, p: Panel, x: f32, y: f32) -> Pop {
        Pop::new(
            ctx,
            Kind::Panel(Box::new(PanelState {
                p,
                cur: 0,
                scroll: 0.0,
                content_h: 0.0,
                adds: BTreeMap::new(),
                focus: None,
                content: R::default(),
            })),
            x,
            y,
        )
    }

    /// Remplace le contenu du panneau (apres un reglage applique), en
    /// gardant la section, le defilement et les saisies.
    pub fn set_panel(&mut self, p: Panel) {
        if let Kind::Panel(st) = &mut self.kind {
            if st.p != p {
                st.cur = st.cur.min(p.sections.len().saturating_sub(1));
                st.p = p;
                self.stamp += 1;
            }
        }
    }

    /// La section montree du panneau.
    pub fn section(&self) -> Option<usize> {
        match &self.kind {
            Kind::Panel(st) => Some(st.cur),
            _ => None,
        }
    }

    pub fn set_section(&mut self, i: usize) {
        if let Kind::Panel(st) = &mut self.kind {
            st.cur = i.min(st.p.sections.len().saturating_sub(1));
            st.scroll = 0.0;
            self.stamp += 1;
        }
    }

    pub fn is_panel(&self) -> bool {
        matches!(self.kind, Kind::Panel(_))
    }

    /// Change a chaque fois que l'image du popover change.
    pub fn stamp(&self) -> u32 {
        self.stamp
    }

    /// Les rectangles qu'il couvre (la vue les repeint quand il change).
    pub fn rects(&self) -> &[R] {
        &self.bodies
    }

    /// Une saisie a le clavier (la vue rend les touches de texte au
    /// popover, pas a REAPER).
    pub fn wants_text(&self) -> bool {
        match &self.kind {
            Kind::Ask { .. }
            | Kind::Finder { .. }
            | Kind::Quick(_)
            | Kind::Shelf(_)
            | Kind::Bank(_)
            | Kind::Tracks(_) => true,
            Kind::Panel(st) => st.focus.is_some(),
            _ => false,
        }
    }

    /// Ou va une touche (la meme regle pour toutes les vues).
    pub fn key_route(&self, k: u32, m: crate::Mods) -> KeyRoute {
        let text = self.wants_text();
        match k {
            vk::ESCAPE | vk::RETURN | vk::TAB | vk::UP | vk::DOWN | vk::LEFT | vk::RIGHT => {
                KeyRoute::Eat
            }
            vk::SPACE if !text => KeyRoute::Eat,
            _ if !text => KeyRoute::Pass,
            // AltGr (Ctrl + Alt) : un caractere (@, #, [, ]...).
            _ if m.ctrl && m.alt && !m.win => KeyRoute::Text,
            // Les raccourcis d'une saisie : a nous, jamais a REAPER.
            0x41 | 0x43 | 0x56 | 0x58 | 0x5A if m.ctrl && !m.alt => KeyRoute::Eat,
            _ if m.ctrl || m.alt || m.win => KeyRoute::Pass,
            vk::HOME | vk::END | vk::BACK | vk::DELETE => KeyRoute::Eat,
            _ => KeyRoute::Text,
        }
    }

    /// Colle du texte dans la saisie qui a le clavier.
    pub fn paste(&mut self, s: &str) {
        let one = s.lines().next().unwrap_or("");
        let done = self.field_mut().map(|f| f.insert(one)).is_some();
        if done {
            self.stamp += 1;
            match &mut self.kind {
                Kind::Quick(q) => q.pasted(),
                Kind::Shelf(s) => s.pasted(),
                Kind::Bank(b) => b.pasted(),
                Kind::Tracks(t) => t.pasted(),
                _ => {}
            }
        }
    }

    /// Le texte choisi de la saisie (Ctrl+C).
    pub fn selected_text(&self) -> String {
        match &self.kind {
            Kind::Ask { field, .. } => field.selected().to_string(),
            Kind::Quick(q) => q.field.selected().to_string(),
            Kind::Shelf(s) => s.field.selected().to_string(),
            Kind::Bank(b) => b.field.selected().to_string(),
            Kind::Tracks(t) => t.field.selected().to_string(),
            Kind::Panel(st) => st
                .focus
                .and_then(|id| st.adds.get(&id))
                .map(|f| f.selected().to_string())
                .unwrap_or_default(),
            _ => String::new(),
        }
    }

    fn field_mut(&mut self) -> Option<&mut TextField> {
        match &mut self.kind {
            Kind::Ask { field, .. } | Kind::Finder { field, .. } => Some(field),
            Kind::Quick(q) => Some(&mut q.field),
            Kind::Shelf(s) => Some(&mut s.field),
            Kind::Bank(b) => Some(&mut b.field),
            Kind::Tracks(t) => Some(&mut t.field),
            Kind::Panel(st) => {
                let id = st.focus?;
                Some(st.adds.entry(id).or_default())
            }
            _ => None,
        }
    }

    // -----------------------------------------------------------------------
    // La geometrie
    // -----------------------------------------------------------------------

    /// Calcule la geometrie pour une vue de `w` x `h` (a chaque image, avant
    /// le dessin ; les evenements la relisent).
    pub fn layout(&mut self, th: &Theme, text: &mut TextCache, w: f32, h: f32) {
        let tk = Tokens::of(th);
        self.size = (w, h);
        self.bodies.clear();
        self.hits.clear();
        let m = th.s(6.0);
        match &mut self.kind {
            Kind::Menu(levels) => {
                for li in 0..levels.len() {
                    let (bw, bh, rows) = menu_size(th, text, &levels[li].entries);
                    let (x, y) = if li == 0 {
                        place(bw, bh, self.at.0, self.at.1, w, h, m)
                    } else {
                        let parent = &levels[li - 1];
                        let row = levels[li]
                            .from
                            .and_then(|k| parent.rows.get(k))
                            .copied()
                            .unwrap_or(parent.r);
                        let pad = th.s(5.0);
                        let right = parent.r.right() - th.s(3.0);
                        let x = if right + bw <= w - m {
                            right
                        } else {
                            (parent.r.x - bw + th.s(3.0)).max(m)
                        };
                        place(bw, bh, x, row.y - pad, w, h, m)
                    };
                    let lv = &mut levels[li];
                    lv.r = R::new(x, y, bw, bh);
                    lv.rows = rows.iter().map(|r| r.shift(y).with_x(x)).collect();
                    self.bodies.push(lv.r);
                    for (k, r) in lv.rows.iter().enumerate() {
                        if let Entry::Colors {
                            base, colors, cols, ..
                        } = &lv.entries[k]
                        {
                            for i in 0..colors.len() {
                                let c = chip_rect(&tk, *r, *cols, i);
                                self.hits.push((c, Hit::Swatch(base + i as u32)));
                            }
                        }
                        let pickable = match &lv.entries[k] {
                            Entry::Item(i) => i.enabled,
                            Entry::Sub { .. } => true,
                            _ => false,
                        };
                        if pickable {
                            self.hits.push((*r, Hit::Item(li, k)));
                        }
                    }
                }
            }
            k @ (Kind::Ask { .. } | Kind::Confirm { .. }) => {
                let ask = matches!(k, Kind::Ask { .. });
                let bw = th.s(300.0).min(w - 2.0 * m);
                let bh = if ask { th.s(112.0) } else { th.s(92.0) };
                let (x, y) = place(bw, bh, self.at.0, self.at.1, w, h, m);
                let r = R::new(x, y, bw, bh);
                self.bodies.push(r);
                // Les jetons : 12 px dedans, des boutons de 24 px.
                let p = th.s(12.0);
                let bh2 = th.s(24.0);
                let by = r.bottom() - p - bh2;
                let okw = th.s(80.0);
                let ok = R::new(r.right() - p - okw, by, okw, bh2);
                let cancel = R::new(ok.x - th.s(6.0) - okw, by, okw, bh2);
                self.hits.push((ok, Hit::Ok));
                self.hits.push((cancel, Hit::Cancel));
                if ask {
                    let f = R::new(x + p, y + p + th.s(22.0), bw - 2.0 * p, th.s(26.0));
                    self.hits.push((f, Hit::Field));
                }
            }
            Kind::Finder { field, items, hot } => {
                let shown = find_shown(items, &field.text);
                if *hot >= shown.len() {
                    *hot = shown.len().saturating_sub(1);
                }
                let (pad, row, head, fh) = (th.s(4.0), th.s(24.0), th.s(20.0), th.s(26.0));
                let heads = shown.iter().filter(|(_, g)| !g.is_empty()).count();
                let pins = shown.iter().filter(|(i, _)| items[*i].pinned).count();
                let bw = th.s(300.0).min(w - 2.0 * m);
                let bh = pad * 3.0
                    + fh
                    + shown.len().max(1) as f32 * row
                    + heads as f32 * head
                    + if pins > 0 { th.s(7.0) } else { 0.0 };
                let (x, y) = place(bw, bh, self.at.0, self.at.1, w, h, m);
                let r = R::new(x, y, bw, bh);
                self.bodies.push(r);
                self.hits
                    .push((R::new(x + pad, y + pad, bw - 2.0 * pad, fh), Hit::Field));
                let mut yy = y + pad * 2.0 + fh;
                for (k, (i, g)) in shown.iter().enumerate() {
                    if !g.is_empty() {
                        yy += head;
                    }
                    if items[*i].pinned && (k == 0 || !items[shown[k - 1].0].pinned) {
                        yy += th.s(7.0);
                    }
                    self.hits
                        .push((R::new(x + pad, yy, bw - 2.0 * pad, row), Hit::Found(k)));
                    yy += row;
                }
            }
            Kind::Quick(q) => {
                q.layout(th, text, w, h, self.at);
                self.bodies.push(q.card);
            }
            Kind::Key(k) => {
                k.layout(th, w, h, self.at);
                self.bodies.push(k.card);
            }
            Kind::Shelf(s) => {
                s.layout(th, text, w, h, self.at);
                self.bodies.push(s.card);
            }
            Kind::Bank(b) => {
                b.layout(th, text, w, h, self.at);
                self.bodies.push(b.card);
            }
            Kind::Tracks(t) => {
                t.layout(th, w, h, self.at);
                self.bodies.push(t.card);
            }
            Kind::Swatches { colors, cols, .. } => {
                let (cell, gap, pad, head) = (th.s(22.0), th.s(4.0), th.s(10.0), th.s(24.0));
                let rows = colors.len().div_ceil(*cols).max(1);
                let gw = *cols as f32 * (cell + gap) - gap;
                let bw = gw + 2.0 * pad;
                let foot = th.s(30.0);
                let bh = head + rows as f32 * (cell + gap) - gap + gap + foot + pad;
                let (x, y) = place(bw, bh, self.at.0, self.at.1, w, h, m);
                let r = R::new(x, y, bw, bh);
                self.bodies.push(r);
                for i in 0..colors.len() {
                    let (cx, cy) = (i % *cols, i / *cols);
                    let sr = R::new(
                        x + pad + cx as f32 * (cell + gap),
                        y + head + cy as f32 * (cell + gap),
                        cell,
                        cell,
                    );
                    self.hits.push((sr, Hit::Swatch(i as u32 + 1)));
                }
                let dr = R::new(
                    x + pad,
                    r.bottom() - pad - th.s(24.0),
                    bw - 2.0 * pad,
                    th.s(24.0),
                );
                self.hits.push((dr, Hit::Swatch(SWATCH_DEFAULT)));
            }
            Kind::Panel(st) => {
                let head = th.s(40.0);
                // Une seule section : pas de rail, une carte a la hauteur de
                // ses rangees, posee a la souris comme un menu (le reglage
                // d'un envoi de la Session, une region audio).
                let single = st.p.sections.len() == 1;
                let (x, y, bw, bh) = if single {
                    let rows_h: f32 = st.p.sections[0]
                        .rows
                        .iter()
                        .map(|row| {
                            row_h(&tk, row)
                                + if matches!(row, Row::Head(_)) {
                                    0.0
                                } else {
                                    th.s(2.0)
                                }
                        })
                        .sum();
                    let bw = th.s(320.0).min(w - 2.0 * m);
                    let bh = (head + th.s(24.0) + rows_h)
                        .min(h - 2.0 * m)
                        .max(th.s(120.0).min(h));
                    let (x, y) = place(bw, bh, self.at.0, self.at.1, w, h, m);
                    (x, y, bw, bh)
                } else {
                    let bw = th.s(660.0).min(w - 2.0 * m).max(th.s(240.0).min(w));
                    let bh = th.s(600.0).min(h - 2.0 * m).max(th.s(160.0).min(h));
                    let x = (self.at.0 + th.s(20.0) - bw).clamp(m, (w - bw - m).max(m));
                    let y = self.at.1.clamp(m, (h - bh - m).max(m));
                    (x, y, bw, bh)
                };
                let r = R::new(x, y, bw, bh);
                self.bodies.push(r);
                let cx = R::new(
                    r.right() - th.s(32.0),
                    y + th.s(8.0),
                    th.s(24.0),
                    th.s(24.0),
                );
                self.hits.push((cx, Hit::Close));
                let compact = bw < th.s(480.0);
                let rail_w = if single {
                    0.0
                } else if compact {
                    th.s(48.0)
                } else {
                    th.s(168.0)
                };
                let pad = if single { th.s(14.0) } else { th.s(20.0) };
                let ih = th.s(30.0);
                for i in (0..st.p.sections.len()).filter(|_| !single) {
                    let rr = R::new(
                        x + th.s(8.0),
                        y + head + th.s(10.0) + i as f32 * (ih + th.s(2.0)),
                        rail_w - th.s(16.0),
                        ih,
                    );
                    self.hits.push((rr, Hit::Rail(i)));
                }
                let content = R::new(
                    x + rail_w + pad,
                    y + head + th.s(14.0),
                    bw - rail_w - 2.0 * pad,
                    bh - head - th.s(24.0),
                );
                st.content = content;
                let rows =
                    st.p.sections
                        .get(st.cur)
                        .map(|s| s.rows.clone())
                        .unwrap_or_default();
                let mut yy = 0.0;
                let mut hits = Vec::new();
                for row in &rows {
                    let rh = row_h(&tk, row);
                    let rr = R::new(content.x, content.y + yy - st.scroll, content.w, rh);
                    row_hits(&tk, text, row, rr, &mut hits);
                    yy += rh
                        + if matches!(row, Row::Head(_)) {
                            0.0
                        } else {
                            th.s(2.0)
                        };
                }
                st.content_h = yy;
                st.scroll = st.scroll.clamp(0.0, (yy - content.h).max(0.0));
                // Ce qui sort de la zone qui defile ne se touche pas.
                for (hr, hh) in hits {
                    if hr.y >= content.y - 1.0 && hr.bottom() <= content.bottom() + 1.0 {
                        self.hits.push((hr, hh));
                    }
                }
            }
        }
        self.laid = true;
    }

    fn hit(&self, x: f32, y: f32) -> Hit {
        self.hits
            .iter()
            .rev()
            .find(|(r, _)| r.has(x, y))
            .map_or(Hit::None, |(_, h)| *h)
    }

    fn inside(&self, x: f32, y: f32) -> bool {
        self.bodies.iter().any(|r| r.has(x, y))
    }

    /// Un menu (pas une saisie, une confirmation ni un panneau).
    pub fn is_menu(&self) -> bool {
        matches!(self.kind, Kind::Menu(_))
    }

    /// Le rectangle qui contient tout ce qui est dessine (un menu et ses
    /// sous-menus), une fois pose.
    pub fn bounds(&self) -> Option<R> {
        let mut it = self.bodies.iter();
        let f = *it.next()?;
        let (mut x0, mut y0, mut x1, mut y1) = (f.x, f.y, f.right(), f.bottom());
        for r in it {
            x0 = x0.min(r.x);
            y0 = y0.min(r.y);
            x1 = x1.max(r.right());
            y1 = y1.max(r.bottom());
        }
        Some(R::new(x0, y0, x1 - x0, y1 - y0))
    }

    /// Le temps passe : un sous-menu qui attendait s'ouvre (ou change).
    /// `true` : a redessiner. A appeler a chaque battement tant qu'il est
    /// ouvert.
    pub fn tick(&mut self) -> bool {
        match self.pending {
            Some((_, _, t)) if t.elapsed() >= SUB_DELAY => self.settle(),
            _ => false,
        }
    }

    /// Fait la bascule qui attendait : les niveaux plus profonds se ferment,
    /// le sous-menu du choix s'ouvre.
    fn settle(&mut self) -> bool {
        let Some((li, k, _)) = self.pending.take() else {
            return false;
        };
        let Kind::Menu(levels) = &mut self.kind else {
            return false;
        };
        if li >= levels.len() || levels[li].hot != Some(k) {
            return false;
        }
        if levels.get(li + 1).is_some_and(|l| l.from == Some(k)) {
            return false;
        }
        levels.truncate(li + 1);
        if let Some(Entry::Sub { entries, .. }) = levels[li].entries.get(k) {
            let e = entries.clone();
            levels.push(Level {
                entries: e,
                r: R::default(),
                rows: Vec::new(),
                hot: None,
                from: Some(k),
            });
            // La geometrie du nouveau niveau vient au prochain `layout`
            // (avant le dessin).
            self.laid = false;
        }
        self.stamp += 1;
        true
    }

    // -----------------------------------------------------------------------
    // Les evenements
    // -----------------------------------------------------------------------

    /// Un evenement de la vue. Tant que le popover est ouvert, il les prend
    /// tous ; `Some` : ce que l'appelant doit appliquer (un [`Out`] qui
    /// `closes()` : il le retire).
    pub fn event(&mut self, ev: &Ev) -> Option<Out> {
        // Le menu rapide tient ses propres gestes.
        if let Kind::Quick(q) = &mut self.kind {
            // La souris parle de la geometrie : pas avant la mise en page.
            // Le clavier, lui, compte des l'ouverture.
            let mouse = !matches!(ev, Ev::Key { .. } | Ev::Char(_));
            if mouse && !self.laid {
                return None;
            }
            let (out, changed) = q.event(ev);
            if changed {
                self.stamp += 1;
            }
            return out;
        }
        if let Kind::Key(_) | Kind::Shelf(_) | Kind::Bank(_) | Kind::Tracks(_) = &self.kind {
            let mouse = !matches!(ev, Ev::Key { .. } | Ev::Char(_));
            if mouse && !self.laid {
                return None;
            }
            let (out, changed) = match &mut self.kind {
                Kind::Key(k) => k.event(ev),
                Kind::Shelf(s) => s.event(ev),
                Kind::Bank(b) => b.event(ev),
                Kind::Tracks(t) => t.event(ev),
                _ => (None, false),
            };
            if changed {
                self.stamp += 1;
            }
            return out;
        }
        match ev {
            Ev::Move { x, y, .. } => self.mouse_move(*x, *y),
            Ev::Down { x, y, b, .. } => self.mouse_down(*x, *y, *b),
            Ev::Up { x, y, .. } => self.mouse_up(*x, *y),
            Ev::Wheel { x, y, dy, .. } => {
                if let Kind::Panel(st) = &mut self.kind {
                    if st.content.has(*x, *y) {
                        let max = (st.content_h - st.content.h).max(0.0);
                        st.scroll = (st.scroll - dy * 48.0).clamp(0.0, max);
                        self.stamp += 1;
                    }
                }
                None
            }
            Ev::Key { vk, mods, .. } => self.key(*vk, *mods),
            Ev::Char(c) => {
                let changed = !c.is_control()
                    && self
                        .field_mut()
                        .is_some_and(|f| f.char(*c) != crate::textfield::Edit::None);
                if changed {
                    self.stamp += 1;
                    if let Kind::Finder { hot, .. } = &mut self.kind {
                        *hot = 0;
                    }
                }
                None
            }
            Ev::Leave => {
                if self.hover != Hit::None && self.slide.is_none() {
                    self.hover = Hit::None;
                    self.stamp += 1;
                }
                None
            }
        }
    }

    fn mouse_move(&mut self, x: f32, y: f32) -> Option<Out> {
        if !self.laid {
            return None;
        }
        if let Some(s) = self.slide {
            let v = ((x - s.track.x) / s.track.w.max(1.0)).clamp(0.0, 1.0) as f64;
            self.stamp += 1;
            return Some(slide_out(s, v, false));
        }
        let prev = self.last;
        self.last = (x, y);
        let dx = x - self.at.0;
        let dy = y - self.at.1;
        if dx * dx + dy * dy > 36.0 {
            self.moved = true;
        }
        let h = self.hit(x, y);
        if let (Kind::Menu(levels), Hit::Item(li, k)) = (&mut self.kind, h) {
            // Revenu dans un sous-menu ouvert : la bascule qui attendait au
            // niveau d'avant s'annule, son choix se rallume.
            if let Some((pli, _, _)) = self.pending {
                if li > pli && pli + 1 < levels.len() {
                    self.pending = None;
                    levels[pli].hot = levels[pli + 1].from;
                    self.stamp += 1;
                }
            }
            if levels[li].hot != Some(k) {
                // En route vers le sous-menu ouvert (en diagonale, par-dessus
                // les autres choix) : rien ne bascule.
                let aiming = levels
                    .get(li + 1)
                    .is_some_and(|sub| sub.from.is_some() && aims_at(prev, (x, y), sub.r));
                if aiming {
                    return None;
                }
                // Le survol s'allume tout de suite ; le sous-menu s'ouvre (et
                // les niveaux plus profonds se ferment) apres SUB_DELAY.
                levels[li].hot = Some(k);
                let is_sub = matches!(levels[li].entries.get(k), Some(Entry::Sub { .. }));
                if is_sub || levels.len() > li + 1 {
                    self.pending = Some((li, k, Instant::now()));
                }
                self.stamp += 1;
            }
        }
        if let (Kind::Finder { hot, .. }, Hit::Found(k)) = (&mut self.kind, h) {
            if *hot != k {
                *hot = k;
                self.stamp += 1;
            }
        }
        if h != self.hover {
            self.hover = h;
            self.stamp += 1;
        }
        None
    }

    fn mouse_down(&mut self, x: f32, y: f32, b: Button) -> Option<Out> {
        if !self.inside(x, y) {
            return Some(Out::Closed);
        }
        self.armed = true;
        if b != Button::Left && !matches!(self.kind, Kind::Menu(_)) {
            return None;
        }
        let h = self.hit(x, y);
        // Un clic sur un choix qui a un sous-menu l'ouvre tout de suite.
        if let (Kind::Menu(levels), Hit::Item(li, k)) = (&mut self.kind, h) {
            let sub = matches!(
                levels.get(li).and_then(|l| l.entries.get(k)),
                Some(Entry::Sub { .. })
            );
            if sub {
                levels[li].hot = Some(k);
                self.pending = Some((li, k, Instant::now()));
                self.settle();
                return None;
            }
        }
        match (&mut self.kind, h) {
            (Kind::Swatches { .. }, Hit::Swatch(id)) => Some(Out::Pick(id)),
            (Kind::Finder { field, items, .. }, Hit::Found(k)) => find_shown(items, &field.text)
                .get(k)
                .map(|(i, _)| Out::Pick(items[*i].id)),
            (Kind::Finder { .. }, _) => None,
            (Kind::Ask { .. }, Hit::Field) => None,
            (Kind::Panel(st), _) => {
                st.focus = match h {
                    Hit::AddField(id) => Some(id),
                    _ => None,
                };
                self.stamp += 1;
                match h {
                    Hit::Close => Some(Out::Closed),
                    Hit::Rail(i) => {
                        st.cur = i;
                        st.scroll = 0.0;
                        None
                    }
                    Hit::Toggle(id) => Some(Out::Toggle(id)),
                    Hit::Seg(id, i) => Some(Out::Seg(id, i)),
                    Hit::Minus(id) => Some(Out::Step(id, -1)),
                    Hit::Plus(id) => Some(Out::Step(id, 1)),
                    Hit::Chip(id, i) => Some(Out::Chip(id, i)),
                    Hit::Check(id, i) => Some(Out::Check(id, i)),
                    Hit::Remove(id, i) => Some(Out::Remove(id, i)),
                    Hit::AddBtn(id) => {
                        let t = st
                            .adds
                            .get_mut(&id)
                            .map(|f| {
                                let t = f.text.trim().to_string();
                                f.clear();
                                t
                            })
                            .unwrap_or_default();
                        (!t.is_empty()).then_some(Out::Add(id, t))
                    }
                    Hit::Track(id) => {
                        let row = find_row(&st.p, st.cur, id)?;
                        let track = self
                            .hits
                            .iter()
                            .find(|(_, hh)| *hh == Hit::Track(id))
                            .map(|(r, _)| *r)?;
                        let v = ((x - track.x) / track.w.max(1.0)).clamp(0.0, 1.0) as f64;
                        let s = match row {
                            Row::Range { lo, hi, .. } => {
                                // La poignee la plus proche.
                                if (v - lo).abs() <= (v - hi).abs() {
                                    Slide {
                                        id,
                                        which: 1,
                                        track,
                                        other: *hi,
                                    }
                                } else {
                                    Slide {
                                        id,
                                        which: 2,
                                        track,
                                        other: *lo,
                                    }
                                }
                            }
                            _ => Slide {
                                id,
                                which: 0,
                                track,
                                other: 0.0,
                            },
                        };
                        self.slide = Some(s);
                        Some(slide_out(s, v, false))
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }

    fn mouse_up(&mut self, x: f32, y: f32) -> Option<Out> {
        if let Some(s) = self.slide.take() {
            let v = ((x - s.track.x) / s.track.w.max(1.0)).clamp(0.0, 1.0) as f64;
            self.stamp += 1;
            return Some(slide_out(s, v, true));
        }
        let h = self.hit(x, y);
        match &mut self.kind {
            Kind::Menu(levels) => {
                // Le relachement du clic qui a ouvert le menu ne choisit
                // rien, sauf au bout d'un glisser.
                if !self.armed && !self.moved {
                    return None;
                }
                if let Hit::Swatch(id) = h {
                    return Some(Out::Pick(id));
                }
                let Hit::Item(li, k) = h else { return None };
                match levels.get(li).and_then(|l| l.entries.get(k)) {
                    Some(Entry::Item(i)) if i.enabled => Some(Out::Pick(i.id)),
                    _ => None,
                }
            }
            Kind::Ask { field, .. } => match h {
                Hit::Ok => {
                    let t = field.text.trim().to_string();
                    (!t.is_empty()).then_some(Out::Text(t))
                }
                Hit::Cancel => Some(Out::Closed),
                _ => None,
            },
            Kind::Confirm { .. } => match h {
                Hit::Ok => Some(Out::Yes),
                Hit::Cancel => Some(Out::Closed),
                _ => None,
            },
            Kind::Panel(_)
            | Kind::Swatches { .. }
            | Kind::Finder { .. }
            | Kind::Quick(_)
            | Kind::Key(_)
            | Kind::Shelf(_)
            | Kind::Bank(_)
            | Kind::Tracks(_) => None,
        }
    }

    fn key(&mut self, k: u32, mods: crate::Mods) -> Option<Out> {
        if k == vk::ESCAPE {
            // Un sous-menu se ferme d'abord.
            if let Kind::Menu(levels) = &mut self.kind {
                if levels.len() > 1 {
                    levels.pop();
                    self.stamp += 1;
                    return None;
                }
            }
            if let Kind::Panel(st) = &mut self.kind {
                if st.focus.take().is_some() {
                    self.stamp += 1;
                    return None;
                }
            }
            return Some(Out::Closed);
        }
        self.stamp += 1;
        match &mut self.kind {
            Kind::Menu(levels) => {
                let li = levels.len() - 1;
                let pickable: Vec<usize> = levels[li]
                    .entries
                    .iter()
                    .enumerate()
                    .filter(|(_, e)| match e {
                        Entry::Item(i) => i.enabled,
                        Entry::Sub { .. } => true,
                        _ => false,
                    })
                    .map(|(i, _)| i)
                    .collect();
                if pickable.is_empty() {
                    return None;
                }
                let pos = levels[li]
                    .hot
                    .and_then(|h| pickable.iter().position(|&p| p == h));
                match k {
                    vk::DOWN => {
                        let n = pos.map_or(0, |p| (p + 1) % pickable.len());
                        levels[li].hot = Some(pickable[n]);
                    }
                    vk::UP => {
                        let n = pos.map_or(pickable.len() - 1, |p| {
                            (p + pickable.len() - 1) % pickable.len()
                        });
                        levels[li].hot = Some(pickable[n]);
                    }
                    vk::LEFT if li > 0 => {
                        levels.pop();
                    }
                    vk::RIGHT | vk::RETURN | vk::SPACE => {
                        let hot = levels[li].hot?;
                        match levels[li].entries[hot].clone() {
                            Entry::Item(i) if k != vk::RIGHT => return Some(Out::Pick(i.id)),
                            Entry::Sub { entries, .. } => {
                                let first = entries.iter().position(|e| {
                                    matches!(e, Entry::Item(i) if i.enabled)
                                        || matches!(e, Entry::Sub { .. })
                                });
                                levels.push(Level {
                                    entries,
                                    r: R::default(),
                                    rows: Vec::new(),
                                    hot: first,
                                    from: Some(hot),
                                });
                                self.laid = false;
                            }
                            _ => {}
                        }
                    }
                    _ => {}
                }
                None
            }
            Kind::Ask { field, .. } => {
                if k == vk::RETURN {
                    let t = field.text.trim().to_string();
                    return (!t.is_empty()).then_some(Out::Text(t));
                }
                field.key(k, mods);
                None
            }
            Kind::Confirm { .. } => (k == vk::RETURN).then_some(Out::Yes),
            Kind::Swatches { .. }
            | Kind::Quick(_)
            | Kind::Key(_)
            | Kind::Shelf(_)
            | Kind::Bank(_)
            | Kind::Tracks(_) => None,
            Kind::Finder { field, items, hot } => {
                let n = find_shown(items, &field.text).len();
                match k {
                    vk::DOWN if n > 0 => {
                        *hot = (*hot + 1) % n;
                        None
                    }
                    vk::UP if n > 0 => {
                        *hot = (*hot + n - 1) % n;
                        None
                    }
                    vk::RETURN => find_shown(items, &field.text)
                        .get(*hot)
                        .map(|(i, _)| Out::Pick(items[*i].id)),
                    _ => {
                        if field.key(k, mods) != crate::textfield::Edit::None {
                            *hot = 0;
                        }
                        None
                    }
                }
            }
            Kind::Panel(st) => {
                let id = st.focus?;
                let f = st.adds.entry(id).or_default();
                if k == vk::RETURN {
                    let t = f.text.trim().to_string();
                    f.clear();
                    return (!t.is_empty()).then_some(Out::Add(id, t));
                }
                f.key(k, mods);
                None
            }
        }
    }

    // -----------------------------------------------------------------------
    // Le dessin
    // -----------------------------------------------------------------------

    /// Dessine le popover (en dernier, par-dessus la vue ; dans la decoupe
    /// courante du canevas). [`Pop::layout`] d'abord.
    pub fn draw(
        &self,
        cv: &mut Canvas<'_>,
        th: &Theme,
        text: &mut TextCache,
        icons: &mut IconCache,
    ) {
        if !self.laid {
            return;
        }
        let p = Pal::of(th);
        // Le menu rapide pose son voile sous son ombre.
        if let Kind::Quick(q) = &self.kind {
            q.draw(cv, &p, th, text, icons);
            return;
        }
        if let Kind::Key(k) = &self.kind {
            k.draw(cv, &p, text, icons);
            return;
        }
        if let Kind::Shelf(s) = &self.kind {
            s.draw(cv, &p, th, text, icons);
            return;
        }
        if let Kind::Bank(b) = &self.kind {
            b.draw(cv, &p, text, icons);
            return;
        }
        if let Kind::Tracks(t) = &self.kind {
            t.draw(cv, &p, text, icons);
            return;
        }
        for b in &self.bodies {
            shadow(cv, &p, *b);
        }
        match &self.kind {
            Kind::Menu(levels) => {
                for (li, lv) in levels.iter().enumerate() {
                    body(cv, &p, lv.r);
                    // Une colonne d'icones : chaque texte s'aligne dessus.
                    let col = lv.entries.iter().any(|e| {
                        matches!(
                            e,
                            Entry::Item(Item { icon: Some(_), .. })
                                | Entry::Sub { icon: Some(_), .. }
                        )
                    });
                    for (k, (e, r)) in lv.entries.iter().zip(&lv.rows).enumerate() {
                        let hot = lv.hot == Some(k) || self.hover == Hit::Item(li, k);
                        draw_entry(cv, text, icons, &p, e, *r, hot, col);
                        if let Entry::Colors {
                            base,
                            colors,
                            cols,
                            on,
                        } = e
                        {
                            for (i, &c) in colors.iter().enumerate() {
                                let hot = self.hover == Hit::Swatch(base + i as u32);
                                let r = chip_rect(&p.tk, *r, *cols, i);
                                swatch(cv, &p, r, c, *on == Some(i), hot);
                            }
                        }
                    }
                }
            }
            Kind::Ask { title, field, ok } => {
                let r = self.bodies[0];
                body(cv, &p, r);
                let pad = p.tk.s(12.0);
                put(
                    text,
                    cv,
                    p.tk.font(Role::Label),
                    r.x + pad,
                    r.y + pad,
                    r.w - 2.0 * pad,
                    p.tk.s(16.0),
                    title,
                    p.dim,
                    Align::Left,
                );
                if let Some((fr, _)) = self.hits.iter().find(|(_, h)| *h == Hit::Field) {
                    draw_field(cv, text, &p, field, *fr, true, "");
                }
                self.buttons(cv, text, &p, ok, false);
            }
            Kind::Confirm { title, ok, danger } => {
                let r = self.bodies[0];
                body(cv, &p, r);
                let pad = p.tk.s(12.0);
                put(
                    text,
                    cv,
                    p.tk.font(Role::Strong),
                    r.x + pad,
                    r.y + pad,
                    r.w - 2.0 * pad,
                    p.tk.s(20.0),
                    title,
                    p.text,
                    Align::Left,
                );
                self.buttons(cv, text, &p, ok, *danger);
            }
            Kind::Panel(st) => self.draw_panel(cv, text, icons, &p, st),
            Kind::Quick(_) | Kind::Key(_) | Kind::Shelf(_) | Kind::Bank(_) | Kind::Tracks(_) => {}
            Kind::Finder { field, items, hot } => {
                let r = self.bodies[0];
                body(cv, &p, r);
                let tk = &p.tk;
                let shown = find_shown(items, &field.text);
                if let Some((fr, _)) = self.hits.iter().find(|(_, h)| *h == Hit::Field) {
                    draw_field(cv, text, &p, field, *fr, true, "Search");
                }
                let body_f = tk.font(Role::Body);
                let hint_f = tk.font(Role::Label);
                for (rr, h) in &self.hits {
                    let Hit::Found(k) = *h else { continue };
                    let Some((i, g)) = shown.get(k) else { continue };
                    let it = &items[*i];
                    if !g.is_empty() {
                        put(
                            text,
                            cv,
                            tk.font(Role::CapsSm),
                            rr.x + tk.inset.pop_item_x,
                            rr.y - tk.s(20.0),
                            rr.w,
                            tk.s(20.0),
                            g,
                            p.dim,
                            Align::Left,
                        );
                    }
                    if k == *hot {
                        rrect(cv, rr.x, rr.y, rr.w, rr.h, tk.r.ctl, p.hover);
                    }
                    let hw = if it.hint.is_empty() {
                        0.0
                    } else {
                        text.measure_t(hint_f.font, &it.hint, hint_f.track) + tk.s(8.0)
                    };
                    put(
                        text,
                        cv,
                        body_f,
                        rr.x + tk.inset.pop_item_x,
                        rr.y,
                        rr.w - 2.0 * tk.inset.pop_item_x - hw,
                        rr.h,
                        &it.text,
                        if it.pinned { p.accent } else { p.text },
                        Align::Left,
                    );
                    if hw > 0.0 {
                        put(
                            text,
                            cv,
                            hint_f,
                            rr.right() - hw - tk.s(4.0),
                            rr.y,
                            hw,
                            rr.h,
                            &it.hint,
                            p.dim,
                            Align::Right,
                        );
                    }
                }
                if shown.is_empty() {
                    put(
                        text,
                        cv,
                        body_f,
                        r.x + tk.s(12.0),
                        r.bottom() - tk.s(28.0),
                        r.w,
                        tk.s(24.0),
                        "Nothing found",
                        p.faint,
                        Align::Left,
                    );
                }
            }
            Kind::Swatches {
                title, colors, cur, ..
            } => {
                let r = self.bodies[0];
                body(cv, &p, r);
                let tk = &p.tk;
                let pad = tk.s(10.0);
                put(
                    text,
                    cv,
                    tk.font(Role::Label),
                    r.x + pad,
                    r.y + tk.s(4.0),
                    r.w - 2.0 * pad,
                    tk.s(18.0),
                    title,
                    p.dim,
                    Align::Left,
                );
                for (sr, h) in &self.hits {
                    let Hit::Swatch(id) = *h else { continue };
                    let hot = self.hover == *h;
                    if id == SWATCH_DEFAULT {
                        let bg = if hot { tk.hover(p.raised) } else { p.raised };
                        rrect(cv, sr.x, sr.y, sr.w, sr.h, tk.r.ctl, bg);
                        rline(cv, sr.x, sr.y, sr.w, sr.h, tk.r.ctl, 1.0, p.line);
                        put(
                            text,
                            cv,
                            tk.font(Role::Label),
                            sr.x,
                            sr.y,
                            sr.w,
                            sr.h,
                            "Default",
                            p.text,
                            Align::Center,
                        );
                        continue;
                    }
                    let k = id as usize - 1;
                    if let Some(&c) = colors.get(k) {
                        swatch(cv, &p, *sr, c, *cur == Some(k), hot);
                    }
                }
            }
        }
    }

    fn buttons(&self, cv: &mut Canvas<'_>, text: &mut TextCache, p: &Pal, ok: &str, danger: bool) {
        // Les boutons des jetons : OK l'accent plein (le rouge s'il detruit),
        // Annuler une case posee bordee ; 4 px.
        let tk = &p.tk;
        for (r, h) in &self.hits {
            let hot = self.hover == *h;
            let (label, bg, line, fg, f) = match h {
                Hit::Ok => (
                    ok,
                    match (danger, hot) {
                        (true, false) => p.danger,
                        (true, true) => p.danger.mix(p.bright, 0.12),
                        (false, false) => p.accent,
                        (false, true) => tk.c.accent_hover,
                    },
                    None,
                    if danger { p.on_danger } else { p.on_accent },
                    tk.font(Role::LabelBold),
                ),
                Hit::Cancel => (
                    "Cancel",
                    if hot { tk.hover(p.raised) } else { p.raised },
                    Some(p.line),
                    if hot { p.bright } else { p.text },
                    tk.font(Role::Label),
                ),
                _ => continue,
            };
            rrect(cv, r.x, r.y, r.w, r.h, tk.r.ctl, bg);
            if let Some(l) = line {
                rline(cv, r.x, r.y, r.w, r.h, tk.r.ctl, 1.0, l);
            }
            put(text, cv, f, r.x, r.y, r.w, r.h, label, fg, Align::Center);
        }
    }

    fn draw_panel(
        &self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        icons: &mut IconCache,
        p: &Pal,
        st: &PanelState,
    ) {
        // Le panneau des reglages, comme une carte de la WorkStation : le
        // corps (6 px), une bande de titre (#373737, ses coins du haut ceux
        // du corps), le rail, le contenu.
        let tk = &p.tk;
        let r = self.bodies[0];
        let rad = tk.r.panel;
        body(cv, p, r);
        let head = tk.s(40.0);
        rrect_c(
            cv,
            r.x + 1.0,
            r.y + 1.0,
            r.w - 2.0,
            head - 1.0,
            rad - 1.0,
            Corners::TOP,
            p.head,
        );
        cv.fill_rect(r.x + 1.0, r.y + head, r.w - 2.0, 1.0, p.line);
        let isz = tk.s(14.0);
        icons.draw(
            cv,
            st.p.icon,
            (r.x + tk.s(12.0)).round(),
            (r.y + (head - isz) * 0.5).round(),
            isz as u16,
            p.accent,
            false,
        );
        put(
            text,
            cv,
            tk.font(Role::Strong),
            r.x + tk.s(34.0),
            r.y,
            r.w - tk.s(80.0),
            head,
            &st.p.title,
            p.bright,
            Align::Left,
        );
        if let Some((cr, _)) = self.hits.iter().find(|(_, h)| *h == Hit::Close) {
            if self.hover == Hit::Close {
                rrect(cv, cr.x, cr.y, cr.w, cr.h, tk.r.ctl, p.raised);
            }
            icon_in(
                cv,
                icons,
                Icon::X,
                *cr,
                if self.hover == Hit::Close {
                    p.bright
                } else {
                    p.dim
                },
                tk.icon.lg as f32,
            );
        }
        // Le rail.
        let rails: Vec<(R, usize)> = self
            .hits
            .iter()
            .filter_map(|(rr, h)| match h {
                Hit::Rail(i) => Some((*rr, *i)),
                _ => None,
            })
            .collect();
        let rail_w = rails.first().map_or(0.0, |(rr, _)| rr.w + tk.s(16.0));
        // Une seule section : pas de rail.
        if !rails.is_empty() {
            rrect_c(
                cv,
                r.x + 1.0,
                r.y + head + 1.0,
                rail_w - 1.0,
                r.h - head - 2.0,
                rad - 1.0,
                Corners(Corners::BL),
                p.rail,
            );
            cv.fill_rect(
                r.x + rail_w,
                r.y + head + 1.0,
                1.0,
                r.h - head - 2.0,
                p.line,
            );
        }
        let compact = rail_w < tk.s(100.0);
        for (rr, i) in rails {
            let Some(s) = st.p.sections.get(i) else {
                continue;
            };
            let on = i == st.cur;
            if on {
                rrect(cv, rr.x, rr.y, rr.w, rr.h, tk.r.ctl, p.raised);
            } else if self.hover == Hit::Rail(i) {
                rrect(cv, rr.x, rr.y, rr.w, rr.h, tk.r.ctl, tk.hover(p.rail));
            }
            let ic = if compact {
                R::new(rr.x, rr.y, rr.w, rr.h)
            } else {
                R::new(rr.x + tk.s(4.0), rr.y, tk.s(24.0), rr.h)
            };
            icon_in(
                cv,
                icons,
                s.icon,
                ic,
                if on { p.accent } else { p.dim },
                tk.s(14.0),
            );
            if !compact {
                put(
                    text,
                    cv,
                    tk.font(Role::Body),
                    rr.x + tk.s(34.0),
                    rr.y,
                    rr.w - tk.s(38.0),
                    rr.h,
                    &s.label,
                    if on { p.bright } else { p.dim },
                    Align::Left,
                );
            }
        }
        // Le contenu.
        let c = st.content;
        if !cv.push_clip(
            c.x - tk.s(4.0),
            c.y - tk.s(4.0),
            c.w + tk.s(8.0),
            c.h + tk.s(8.0),
        ) {
            cv.pop_clip();
            return;
        }
        let rows =
            st.p.sections
                .get(st.cur)
                .map(|s| &s.rows[..])
                .unwrap_or(&[]);
        let mut yy = 0.0;
        for row in rows {
            let rh = row_h(tk, row);
            let rr = R::new(c.x, c.y + yy - st.scroll, c.w, rh);
            if rr.bottom() >= c.y - tk.s(4.0) && rr.y <= c.bottom() + tk.s(4.0) {
                self.draw_row(cv, text, icons, p, st, row, rr);
            }
            yy += rh
                + if matches!(row, Row::Head(_)) {
                    0.0
                } else {
                    tk.s(2.0)
                };
        }
        cv.pop_clip();
        // La barre de defilement (celle de la WorkStation).
        if st.content_h > c.h + 1.0 {
            let k = c.h / st.content_h;
            let th_h = (c.h * k).max(tk.s(24.0));
            let ty = c.y + (c.h - th_h) * (st.scroll / (st.content_h - c.h).max(1.0));
            let bw = tk.s(6.0);
            rrect(
                cv,
                r.right() - tk.s(8.0),
                ty,
                bw,
                th_h,
                bw / 2.0,
                p.text.fade(0.2),
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_row(
        &self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        icons: &mut IconCache,
        p: &Pal,
        st: &PanelState,
        row: &Row,
        r: R,
    ) {
        let tk = &p.tk;
        let f = tk.font(Role::Body);
        let label = |cv: &mut Canvas<'_>, text: &mut TextCache, s: &str| {
            put(
                text,
                cv,
                f,
                r.x,
                r.y,
                r.w * 0.5,
                r.h,
                s,
                p.text,
                Align::Left,
            );
        };
        match row {
            Row::Head(s) => {
                put(
                    text,
                    cv,
                    tk.font(Role::CapsSm),
                    r.x,
                    r.y + tk.s(6.0),
                    r.w,
                    r.h - tk.s(6.0),
                    &s.to_uppercase(),
                    p.dim,
                    Align::Left,
                );
            }
            Row::Toggle { id, label: l, on } => {
                label(cv, text, l);
                if let Some(sr) = self.hit_rect(Hit::Toggle(*id)) {
                    switch(cv, p, sr, *on, self.hover == Hit::Toggle(*id));
                }
            }
            Row::Seg {
                id,
                label: l,
                opts,
                cur,
            } => {
                label(cv, text, l);
                // Le choix segmente de la WorkStation : des cases jointes, un
                // bord commun, les coins du dehors arrondis.
                let segs: Vec<(R, usize)> = self
                    .hits
                    .iter()
                    .filter_map(|(sr, h)| match h {
                        Hit::Seg(i, k) if i == id => Some((*sr, *k)),
                        _ => None,
                    })
                    .collect();
                let n = segs.len();
                for (j, (sr, k)) in segs.into_iter().enumerate() {
                    let on = k == *cur;
                    let hot = self.hover == Hit::Seg(*id, k);
                    let corners = Corners::seg(j == 0, j + 1 == n);
                    let bg = if on {
                        p.accent
                    } else if hot {
                        tk.hover(p.raised)
                    } else {
                        p.raised
                    };
                    rrect_c(cv, sr.x, sr.y, sr.w, sr.h, tk.r.ctl, corners, bg);
                    let bw = if j + 1 == n { sr.w } else { sr.w + 1.0 };
                    rline_c(cv, sr.x, sr.y, bw, sr.h, tk.r.ctl, 1.0, corners, p.line);
                    let s = opts.get(k).map(String::as_str).unwrap_or("");
                    put(
                        text,
                        cv,
                        tk.font(Role::Label),
                        sr.x,
                        sr.y,
                        sr.w,
                        sr.h,
                        s,
                        if on {
                            p.on_accent
                        } else if hot {
                            p.bright
                        } else {
                            p.text
                        },
                        Align::Center,
                    );
                }
            }
            Row::Slider {
                id,
                label: l,
                v,
                text: t,
            } => {
                label(cv, text, l);
                if let Some(tr) = self.hit_rect(Hit::Track(*id)) {
                    track(cv, p, tr, 0.0, *v, &[*v]);
                    value(cv, text, p, tr, t);
                }
            }
            Row::Range {
                id,
                label: l,
                lo,
                hi,
                text: t,
            } => {
                label(cv, text, l);
                if let Some(tr) = self.hit_rect(Hit::Track(*id)) {
                    track(cv, p, tr, *lo, *hi, &[*lo, *hi]);
                    value(cv, text, p, tr, t);
                }
            }
            Row::Step {
                id,
                label: l,
                text: t,
            } => {
                label(cv, text, l);
                if let (Some(a), Some(b)) = (
                    self.hit_rect(Hit::Minus(*id)),
                    self.hit_rect(Hit::Plus(*id)),
                ) {
                    let box_r = R::new(a.x, a.y, b.right() - a.x, a.h);
                    rrect(cv, box_r.x, box_r.y, box_r.w, box_r.h, tk.r.ctl, p.sunk);
                    rline(
                        cv, box_r.x, box_r.y, box_r.w, box_r.h, tk.r.ctl, 1.0, p.line,
                    );
                    for (rr, ic, h) in [
                        (a, Icon::Minus, Hit::Minus(*id)),
                        (b, Icon::Plus, Hit::Plus(*id)),
                    ] {
                        let c = if self.hover == h { p.bright } else { p.dim };
                        icon_in(cv, icons, ic, rr, c, tk.icon.lg as f32);
                    }
                    put(
                        text,
                        cv,
                        tk.font(Role::Mono),
                        a.right(),
                        a.y,
                        b.x - a.right(),
                        a.h,
                        t,
                        p.text,
                        Align::Center,
                    );
                }
            }
            Row::Chips {
                id,
                label: l,
                chips,
            } => {
                label(cv, text, l);
                // Les puces de la WorkStation : allumee, l'accent plein.
                for (k, (s, on)) in chips.iter().enumerate() {
                    if let Some(cr) = self.hit_rect(Hit::Chip(*id, k)) {
                        let hot = self.hover == Hit::Chip(*id, k);
                        let (bg, line, fg) = if *on {
                            (
                                if hot { tk.c.accent_hover } else { p.accent },
                                None,
                                p.on_accent,
                            )
                        } else {
                            (
                                if hot { tk.hover(p.raised) } else { p.raised },
                                Some(p.line),
                                if hot { p.bright } else { p.text },
                            )
                        };
                        rrect(cv, cr.x, cr.y, cr.w, cr.h, tk.r.ctl, bg);
                        if let Some(l) = line {
                            rline(cv, cr.x, cr.y, cr.w, cr.h, tk.r.ctl, 1.0, l);
                        }
                        put(
                            text,
                            cv,
                            tk.font(Role::Label),
                            cr.x,
                            cr.y,
                            cr.w,
                            cr.h,
                            s,
                            fg,
                            Align::Center,
                        );
                    }
                }
            }
            Row::Checks {
                id,
                items,
                add,
                removable,
            } => {
                rrect(cv, r.x, r.y, r.w, r.h, tk.r.ctl, p.list);
                rline(cv, r.x, r.y, r.w, r.h, tk.r.ctl, 1.0, p.line);
                let ih = tk.s(30.0);
                for (k, (s, on, right)) in items.iter().enumerate() {
                    let yy = r.y + k as f32 * ih;
                    if k > 0 {
                        cv.fill_rect(r.x + 1.0, yy, r.w - 2.0, 1.0, p.line);
                    }
                    let row_hot = matches!(self.hover, Hit::Check(i, kk) | Hit::Remove(i, kk) if i == *id && kk == k);
                    if let Some(cb) = self.hit_rect(Hit::Check(*id, k)) {
                        let bx = R::new(
                            cb.x + tk.s(10.0),
                            yy + (ih - tk.s(16.0)) * 0.5,
                            tk.s(16.0),
                            tk.s(16.0),
                        );
                        checkbox(cv, icons, p, bx, *on, row_hot);
                    }
                    put(
                        text,
                        cv,
                        f,
                        r.x + tk.s(36.0),
                        yy,
                        r.w - tk.s(120.0),
                        ih,
                        s,
                        if *on { p.text } else { p.dim },
                        Align::Left,
                    );
                    let rx = r.right() - tk.s(if *removable { 40.0 } else { 12.0 });
                    put(
                        text,
                        cv,
                        tk.font(Role::Mono),
                        rx - tk.s(70.0),
                        yy,
                        tk.s(70.0),
                        ih,
                        right,
                        p.faint,
                        Align::Right,
                    );
                    if *removable && row_hot {
                        if let Some(xr) = self.hit_rect(Hit::Remove(*id, k)) {
                            if self.hover == Hit::Remove(*id, k) {
                                rrect(cv, xr.x, xr.y, xr.w, xr.h, tk.r.ctl, p.raised);
                            }
                            icon_in(cv, icons, Icon::X, xr, p.dim, tk.icon.md as f32);
                        }
                    }
                }
                if !add.is_empty() {
                    let yy = r.y + items.len() as f32 * ih;
                    cv.fill_rect(r.x + 1.0, yy, r.w - 2.0, 1.0, p.line);
                    icon_in(
                        cv,
                        icons,
                        Icon::Plus,
                        R::new(r.x + tk.s(8.0), yy, tk.s(20.0), ih),
                        p.faint,
                        tk.icon.lg as f32,
                    );
                    if let Some(fr) = self.hit_rect(Hit::AddField(*id)) {
                        let fld = st.adds.get(id).cloned().unwrap_or_default();
                        let focused = st.focus == Some(*id);
                        draw_field_bare(cv, text, p, &fld, fr, focused, add);
                    }
                    if let Some(br) = self.hit_rect(Hit::AddBtn(*id)) {
                        let hov = self.hover == Hit::AddBtn(*id);
                        rrect(
                            cv,
                            br.x,
                            br.y,
                            br.w,
                            br.h,
                            tk.r.ctl,
                            if hov { tk.c.accent_hover } else { p.accent },
                        );
                        put(
                            text,
                            cv,
                            tk.font(Role::LabelBold),
                            br.x,
                            br.y,
                            br.w,
                            br.h,
                            "Add",
                            p.on_accent,
                            Align::Center,
                        );
                    }
                }
            }
        }
    }

    fn hit_rect(&self, h: Hit) -> Option<R> {
        self.hits.iter().find(|(_, hh)| *hh == h).map(|(r, _)| *r)
    }
}

fn slide_out(s: Slide, v: f64, done: bool) -> Out {
    match s.which {
        1 => Out::Range {
            id: s.id,
            lo: v.min(s.other),
            hi: s.other,
            done,
        },
        2 => Out::Range {
            id: s.id,
            lo: s.other,
            hi: v.max(s.other),
            done,
        },
        _ => Out::Slide { id: s.id, v, done },
    }
}

fn find_row(p: &Panel, cur: usize, id: u32) -> Option<&Row> {
    p.sections.get(cur)?.rows.iter().find(|r| match r {
        Row::Slider { id: i, .. } | Row::Range { id: i, .. } => *i == id,
        _ => false,
    })
}

impl R {
    fn with_x(&self, x: f32) -> R {
        R::new(self.x + x, self.y, self.w, self.h)
    }
}

/// Le coin d'un corps de `w` x `h` voulu en (x, y), recale dans la vue.
fn place(w: f32, h: f32, x: f32, y: f32, vw: f32, vh: f32, m: f32) -> (f32, f32) {
    let x = x.min(vw - w - m).max(m);
    let y = if y + h > vh - m {
        (vh - h - m).max(m)
    } else {
        y.max(m)
    };
    (x.round(), y.round())
}

/// La taille d'un menu et ses rangees (relatives a son coin) : les jetons
/// (4 px de tour, des rangees de 24 px, le texte en 12 px, une colonne
/// d'icones de 12 px).
fn menu_size(th: &Theme, text: &mut TextCache, entries: &[Entry]) -> (f32, f32, Vec<R>) {
    let tk = Tokens::of(th);
    let pad = tk.inset.pop;
    let f = tk.font(Role::Body);
    let hf = tk.font(Role::Label);
    let head_f = tk.font(Role::CapsSm);
    let icons = entries.iter().any(|e| {
        matches!(
            e,
            Entry::Item(Item { icon: Some(_), .. }) | Entry::Sub { icon: Some(_), .. }
        )
    });
    let ix = tk.inset.pop_item_x;
    let mut wmax: f32 = 0.0;
    for e in entries {
        let w = match e {
            Entry::Item(i) => {
                let hint = if i.hint.is_empty() {
                    0.0
                } else {
                    text.measure_t(hf.font, &i.hint, hf.track) + tk.s(16.0)
                };
                let check = if i.checked { tk.s(20.0) } else { 0.0 };
                text.measure_t(f.font, &i.text, f.track) + hint + check
            }
            Entry::Sub { text: t, .. } => text.measure_t(f.font, t, f.track) + tk.s(24.0),
            Entry::Head(t) => text.measure_t(head_f.font, &t.to_uppercase(), head_f.track),
            Entry::Sep => 0.0,
            // Les pastilles prennent la place des icones aussi.
            Entry::Colors { cols, .. } => *cols as f32 * tk.s(CHIP + CHIP_GAP) - tk.s(CHIP_GAP),
        };
        wmax = wmax.max(w);
    }
    let col = if icons {
        tk.icon.lg as f32 + tk.s(8.0)
    } else {
        0.0
    };
    let w = (wmax + 2.0 * ix + col + 2.0 * pad)
        .clamp(tk.s(150.0), tk.s(440.0))
        .round();
    let mut rows = Vec::with_capacity(entries.len());
    let mut y = pad;
    for e in entries {
        let h = match e {
            Entry::Sep => tk.s(7.0),
            Entry::Head(_) => tk.s(22.0),
            Entry::Colors { colors, cols, .. } => {
                let n = colors.len().div_ceil((*cols).max(1)) as f32;
                n * tk.s(CHIP + CHIP_GAP) + tk.s(CHIP_GAP)
            }
            _ => tk.h.menu,
        };
        rows.push(R::new(pad, y, w - 2.0 * pad, h));
        y += h;
    }
    (w, (y + pad).round(), rows)
}

fn row_h(tk: &Tokens, row: &Row) -> f32 {
    match row {
        Row::Head(_) => tk.s(28.0),
        Row::Checks { items, add, .. } => {
            tk.s(30.0) * (items.len() + usize::from(!add.is_empty())) as f32
        }
        _ => tk.s(32.0),
    }
}

/// Les zones qui se touchent d'une rangee du panneau.
fn row_hits(tk: &Tokens, text: &mut TextCache, row: &Row, r: R, out: &mut Vec<(R, Hit)>) {
    let cy = r.cy();
    let lf = tk.font(Role::Label);
    match row {
        Row::Head(_) => {}
        Row::Toggle { id, .. } => {
            let (w, h) = (tk.s(30.0), tk.s(18.0));
            out.push((R::new(r.right() - w, cy - h * 0.5, w, h), Hit::Toggle(*id)));
        }
        Row::Seg { id, opts, .. } => {
            // Des cases jointes (le choix segmente de la WorkStation).
            let h = tk.h.md;
            let ws: Vec<f32> = opts
                .iter()
                .map(|o| {
                    (text.measure_t(lf.font, o, lf.track) + tk.s(20.0))
                        .max(tk.s(28.0))
                        .round()
                })
                .collect();
            let total: f32 = ws.iter().sum::<f32>();
            let mut x = r.right() - total;
            for (k, w) in ws.iter().enumerate() {
                out.push((R::new(x, cy - h * 0.5, *w, h), Hit::Seg(*id, k)));
                x += w;
            }
        }
        Row::Slider { id, .. } | Row::Range { id, .. } => {
            let tw = tk.s(190.0).min(r.w * 0.42);
            let vw = tk.s(72.0);
            out.push((
                R::new(
                    r.right() - vw - tk.s(10.0) - tw,
                    cy - tk.s(9.0),
                    tw,
                    tk.s(18.0),
                ),
                Hit::Track(*id),
            ));
        }
        Row::Step { id, .. } => {
            let b = tk.h.lg;
            let vw = tk.s(44.0);
            let x0 = r.right() - (2.0 * b + vw);
            out.push((R::new(x0, cy - b * 0.5, b, b), Hit::Minus(*id)));
            out.push((R::new(x0 + b + vw, cy - b * 0.5, b, b), Hit::Plus(*id)));
        }
        Row::Chips { id, chips, .. } => {
            let h = tk.h.md;
            let ws: Vec<f32> = chips
                .iter()
                .map(|(s, _)| (text.measure_t(lf.font, s, lf.track) + tk.s(20.0)).round())
                .collect();
            let g = tk.sp.x4;
            let total: f32 = ws.iter().sum::<f32>() + g * (ws.len().saturating_sub(1)) as f32;
            let mut x = r.right() - total;
            for (k, w) in ws.iter().enumerate() {
                out.push((R::new(x, cy - h * 0.5, *w, h), Hit::Chip(*id, k)));
                x += w + g;
            }
        }
        Row::Checks {
            id,
            items,
            add,
            removable,
        } => {
            let ih = tk.s(30.0);
            for k in 0..items.len() {
                let y = r.y + k as f32 * ih;
                let right = if *removable { tk.s(34.0) } else { 0.0 };
                out.push((R::new(r.x, y, r.w - right, ih), Hit::Check(*id, k)));
                if *removable {
                    let s = tk.h.md;
                    out.push((
                        R::new(r.right() - tk.s(8.0) - s, y + (ih - s) * 0.5, s, s),
                        Hit::Remove(*id, k),
                    ));
                }
            }
            if !add.is_empty() {
                let y = r.y + items.len() as f32 * ih;
                let bw = tk.s(48.0);
                let h = tk.h.md;
                out.push((
                    R::new(
                        r.x + tk.s(30.0),
                        y + (ih - h) * 0.5,
                        r.w - tk.s(30.0) - bw - tk.s(14.0),
                        h,
                    ),
                    Hit::AddField(*id),
                ));
                out.push((
                    R::new(r.right() - tk.s(8.0) - bw, y + (ih - h) * 0.5, bw, h),
                    Hit::AddBtn(*id),
                ));
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Les pieces dessinees
// ---------------------------------------------------------------------------

/// Les couleurs d'un popover : celles des jetons (le corps d'un panneau de
/// la WorkStation, ses bords, son texte, son accent et le texte pose dessus).
struct Pal {
    tk: Tokens,
    bg: Color,
    head: Color,
    rail: Color,
    line: Color,
    hover: Color,
    raised: Color,
    sunk: Color,
    list: Color,
    bright: Color,
    text: Color,
    dim: Color,
    faint: Color,
    disabled: Color,
    accent: Color,
    on_accent: Color,
    on_danger: Color,
    danger: Color,
}

impl Pal {
    fn of(th: &Theme) -> Pal {
        let tk = Tokens::of(th);
        let c = tk.c;
        Pal {
            tk,
            bg: c.panel,
            head: c.bar,
            rail: c.bar,
            line: c.seam,
            hover: c.raised,
            raised: c.raised,
            sunk: c.field,
            list: c.field,
            bright: c.bright,
            text: c.text,
            dim: c.dim,
            faint: c.faint,
            disabled: c.disabled,
            accent: c.accent,
            on_accent: c.on_accent,
            on_danger: cp_gfx::rgb(255, 255, 255),
            danger: c.danger,
        }
    }
}

/// Un texte dans sa boite, avec la police et l'espacement de son role.
#[allow(clippy::too_many_arguments)]
fn put(
    text: &mut TextCache,
    cv: &mut Canvas<'_>,
    t: Type,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    s: &str,
    c: Color,
    align: Align,
) {
    text.draw_in_t(cv, t.font, x, y, w, h, s, c, align, t.track);
}

fn shadow(cv: &mut Canvas<'_>, p: &Pal, r: R) {
    // Des anneaux de plus en plus pales : une ombre sans tramer la surface.
    let tk = &p.tk;
    let rad = tk.r.panel;
    for (k, a) in [(1.0, 60u8), (2.0, 36), (4.0, 20), (7.0, 10)] {
        let d = tk.s(k);
        rline(
            cv,
            r.x - d,
            r.y - d + tk.s(k * 0.6),
            r.w + 2.0 * d,
            r.h + 2.0 * d,
            rad + d,
            tk.s(1.0).max(1.0) + d * 0.5,
            Color {
                r: 0,
                g: 0,
                b: 0,
                a,
            },
        );
    }
}

// ---------------------------------------------------------------------------
// L'infobulle
// ---------------------------------------------------------------------------

/// La largeur au-dela de laquelle une ligne d'infobulle passe a la ligne.
const TIP_MAX_W: f32 = 320.0;

/// Les lignes d'une infobulle (un saut de ligne, ou le retour-saut d'un
/// texte de Windows), coupees aux mots au-dela de 320 px : (texte, c'est la
/// premiere ligne du texte d'origine, ecrite en clair).
fn tip_rows(tk: &Tokens, text: &mut TextCache, s: &str) -> Vec<(String, bool)> {
    let f = tk.font(Role::Label);
    let max = tk.s(TIP_MAX_W);
    let mut out = Vec::new();
    for (i, l) in s.lines().map(str::trim_end).enumerate() {
        if text.measure_t(f.font, l, f.track) <= max {
            out.push((l.to_string(), i == 0));
            continue;
        }
        let mut cur = String::new();
        for w in l.split(' ') {
            let next = if cur.is_empty() {
                w.to_string()
            } else {
                format!("{cur} {w}")
            };
            if !cur.is_empty() && text.measure_t(f.font, &next, f.track) > max {
                out.push((std::mem::take(&mut cur), i == 0));
                cur = w.to_string();
            } else {
                cur = next;
            }
        }
        out.push((cur, i == 0));
    }
    out
}

/// La taille d'une infobulle dans le style des popovers (une ligne par saut
/// de ligne, les longues coupees aux mots ; la premiere en clair, les
/// suivantes estompees).
pub fn tip_size(th: &Theme, text: &mut TextCache, s: &str) -> (f32, f32) {
    let tk = Tokens::of(th);
    let f = tk.font(Role::Label);
    let (px, py, lh) = (tk.inset.tip_x, tk.inset.tip_y, tk.s(16.0));
    let rows = tip_rows(&tk, text, s);
    let w = rows
        .iter()
        .map(|l| text.measure_t(f.font, &l.0, f.track))
        .fold(0.0f32, f32::max);
    (
        (w + 2.0 * px).ceil(),
        (rows.len().max(1) as f32 * lh + 2.0 * py).ceil(),
    )
}

/// Dessine une infobulle, son coin haut-gauche en (`x`, `y`) ; son ombre
/// deborde de 12 px.
pub fn draw_tip(cv: &mut Canvas<'_>, th: &Theme, text: &mut TextCache, s: &str, x: f32, y: f32) {
    let (w, h) = tip_size(th, text, s);
    let p = Pal::of(th);
    let tk = &p.tk;
    let r = R::new(x, y, w, h);
    shadow(cv, &p, r);
    body(cv, &p, r);
    let f = tk.font(Role::Label);
    let (px, py, lh) = (tk.inset.tip_x, tk.inset.tip_y, tk.s(16.0));
    for (i, (l, first)) in tip_rows(tk, text, s).iter().enumerate() {
        put(
            text,
            cv,
            f,
            x + px,
            y + py + i as f32 * lh,
            w - 2.0 * px,
            lh,
            l,
            if *first { p.bright } else { p.dim },
            Align::Left,
        );
    }
}

/// Une pastille d'un menu, l'ecart entre deux.
const CHIP: f32 = 16.0;
const CHIP_GAP: f32 = 5.0;

/// La pastille `i` d'une rangee `r` de couleurs.
fn chip_rect(tk: &Tokens, r: R, cols: usize, i: usize) -> R {
    let cols = cols.max(1);
    let (z, step) = (tk.s(CHIP), tk.s(CHIP + CHIP_GAP));
    R::new(
        r.x + tk.inset.pop_item_x + (i % cols) as f32 * step,
        r.y + tk.s(CHIP_GAP) + (i / cols) as f32 * step,
        z,
        z,
    )
}

/// Une pastille de couleur : cerclee si c'est celle d'aujourd'hui, ou sous
/// la souris.
fn swatch(cv: &mut Canvas<'_>, p: &Pal, r: R, (cr, cg, cb): (u8, u8, u8), on: bool, hot: bool) {
    let rad = p.tk.r.ctl;
    if on || hot {
        let g = p.tk.s(2.0);
        let ring = if on { p.bright } else { p.dim };
        rrect(
            cv,
            r.x - g,
            r.y - g,
            r.w + 2.0 * g,
            r.h + 2.0 * g,
            rad + g,
            ring,
        );
    }
    rrect(cv, r.x, r.y, r.w, r.h, rad, cp_gfx::rgb(cr, cg, cb));
}

/// Le corps d'un popover : le fond d'un panneau, son bord, 6 px.
fn body(cv: &mut Canvas<'_>, p: &Pal, r: R) {
    let rad = p.tk.r.panel;
    rrect(cv, r.x, r.y, r.w, r.h, rad, p.bg);
    rline(cv, r.x, r.y, r.w, r.h, rad, 1.0, p.line);
}

fn icon_in(cv: &mut Canvas<'_>, icons: &mut IconCache, ic: Icon, r: R, c: Color, size: f32) {
    let sz = size.min(r.h).min(r.w).max(6.0) as u16;
    icons.draw(
        cv,
        ic,
        (r.x + (r.w - sz as f32) * 0.5).round(),
        (r.y + (r.h - sz as f32) * 0.5).round(),
        sz,
        c,
        false,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_entry(
    cv: &mut Canvas<'_>,
    text: &mut TextCache,
    icons: &mut IconCache,
    p: &Pal,
    e: &Entry,
    r: R,
    hot: bool,
    col: bool,
) {
    // Une rangee de menu : survolee, le fond d'une case posee (4 px) ; le
    // texte en 12 px, les indications en 11, les icones en 12.
    let tk = &p.tk;
    let ix = tk.inset.pop_item_x;
    let isz = tk.icon.lg as f32;
    match e {
        // Dessinees par le menu (il sait laquelle est sous la souris).
        Entry::Colors { .. } => {}
        Entry::Sep => cv.fill_rect(
            r.x + tk.s(4.0),
            r.cy().round(),
            r.w - tk.s(8.0),
            1.0,
            p.line,
        ),
        Entry::Head(t) => put(
            text,
            cv,
            tk.font(Role::CapsSm),
            r.x + ix,
            r.y + tk.s(2.0),
            r.w - 2.0 * ix,
            r.h - tk.s(2.0),
            &t.to_uppercase(),
            p.dim,
            Align::Left,
        ),
        Entry::Item(i) => {
            let danger_hot = hot && i.danger && i.enabled;
            if hot && i.enabled {
                rrect(
                    cv,
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    tk.r.ctl,
                    if danger_hot {
                        p.danger.fade(0.16)
                    } else {
                        p.hover
                    },
                );
            }
            let fg = if !i.enabled {
                p.disabled
            } else if danger_hot {
                p.danger
            } else if hot {
                p.bright
            } else {
                p.text
            };
            let mut x = r.x + ix;
            if let Some(ic) = i.icon {
                icon_in(
                    cv,
                    icons,
                    ic,
                    R::new(x, r.y, isz, r.h),
                    if danger_hot {
                        p.danger
                    } else if hot {
                        p.bright
                    } else {
                        p.dim
                    },
                    isz,
                );
            }
            if col {
                x += isz + tk.s(8.0);
            }
            let right = r.right() - ix;
            let mut tw = right - x;
            if i.checked {
                icon_in(
                    cv,
                    icons,
                    Icon::Check,
                    R::new(right - isz, r.y, isz, r.h),
                    p.accent,
                    isz,
                );
                tw -= isz + tk.s(8.0);
            }
            if !i.hint.is_empty() {
                let hf = tk.font(Role::Label);
                let hw = text.measure_t(hf.font, &i.hint, hf.track);
                let hx = right - if i.checked { isz + tk.s(8.0) } else { 0.0 } - hw;
                put(
                    text,
                    cv,
                    hf,
                    hx,
                    r.y,
                    hw + 1.0,
                    r.h,
                    &i.hint,
                    p.faint,
                    Align::Right,
                );
                tw = hx - tk.s(8.0) - x;
            }
            put(
                text,
                cv,
                tk.font(Role::Body),
                x,
                r.y,
                tw.max(0.0),
                r.h,
                &i.text,
                fg,
                Align::Left,
            );
        }
        Entry::Sub { text: t, icon, .. } => {
            if hot {
                rrect(cv, r.x, r.y, r.w, r.h, tk.r.ctl, p.hover);
            }
            let mut x = r.x + ix;
            if let Some(ic) = icon {
                icon_in(
                    cv,
                    icons,
                    *ic,
                    R::new(x, r.y, isz, r.h),
                    if hot { p.bright } else { p.dim },
                    isz,
                );
            }
            if col {
                x += isz + tk.s(8.0);
            }
            let csz = tk.icon.sm as f32;
            let right = r.right() - ix;
            icon_in(
                cv,
                icons,
                Icon::ChevronRight,
                R::new(right - csz, r.y, csz, r.h),
                p.dim,
                csz,
            );
            put(
                text,
                cv,
                tk.font(Role::Body),
                x,
                r.y,
                right - csz - tk.s(8.0) - x,
                r.h,
                t,
                if hot { p.bright } else { p.text },
                Align::Left,
            );
        }
    }
}

fn switch(cv: &mut Canvas<'_>, p: &Pal, r: R, on: bool, hot: bool) {
    let tk = &p.tk;
    let rad = r.h * 0.5;
    if on {
        rrect(
            cv,
            r.x,
            r.y,
            r.w,
            r.h,
            rad,
            if hot { tk.c.accent_hover } else { p.accent },
        );
    } else {
        rrect(cv, r.x, r.y, r.w, r.h, rad, p.sunk);
        rline(
            cv,
            r.x,
            r.y,
            r.w,
            r.h,
            rad,
            1.0,
            if hot { p.dim } else { p.line },
        );
    }
    let k = r.h - tk.s(6.0);
    let kx = if on {
        r.right() - tk.s(3.0) - k
    } else {
        r.x + tk.s(3.0)
    };
    cv.fill_circle(
        kx + k * 0.5,
        r.cy(),
        k * 0.5,
        if on { p.on_accent } else { p.dim },
    );
}

/// Un curseur (la portee de la WorkStation) : une piste creuse de 6 px,
/// l'accent entre les poignees de 8 x 14.
fn track(cv: &mut Canvas<'_>, p: &Pal, r: R, a: f64, b: f64, thumbs: &[f64]) {
    let tk = &p.tk;
    let t6 = tk.s(6.0).max(2.0);
    let ty = (r.cy() - t6 * 0.5).round();
    rrect(cv, r.x, ty, r.w, t6, t6 * 0.5, p.sunk);
    let (xa, xb) = (r.x + r.w * a as f32, r.x + r.w * b as f32);
    if xb > xa {
        rrect(cv, xa, ty, xb - xa, t6, t6 * 0.5, p.accent);
    }
    let (hw, hh) = (tk.s(8.0), tk.s(14.0));
    for t in thumbs {
        let x = r.x + r.w * *t as f32;
        rrect(
            cv,
            (x - hw * 0.5).round(),
            (r.cy() - hh * 0.5).round(),
            hw,
            hh,
            tk.r.cell,
            tk.c.text_hi,
        );
    }
}

fn value(cv: &mut Canvas<'_>, text: &mut TextCache, p: &Pal, tr: R, t: &str) {
    let tk = &p.tk;
    put(
        text,
        cv,
        tk.font(Role::Mono),
        tr.right() + tk.s(10.0),
        tr.y - tk.s(4.0),
        tk.s(72.0),
        tr.h + tk.s(8.0),
        t,
        p.text,
        Align::Right,
    );
}

fn checkbox(cv: &mut Canvas<'_>, icons: &mut IconCache, p: &Pal, r: R, on: bool, hot: bool) {
    let tk = &p.tk;
    let rad = tk.r.chip;
    if on {
        rrect(cv, r.x, r.y, r.w, r.h, rad, p.accent);
        icon_in(cv, icons, Icon::Check, r, p.on_accent, tk.icon.lg as f32);
    } else {
        rrect(cv, r.x, r.y, r.w, r.h, rad, p.sunk);
        rline(
            cv,
            r.x,
            r.y,
            r.w,
            r.h,
            rad,
            1.0,
            if hot { p.dim } else { p.line },
        );
    }
}

/// Une saisie dessinee (lecture seule de son etat : le curseur reste
/// visible en faisant defiler le texte) : le champ des jetons, un creux de
/// 4 px borde, l'accent quand il a le clavier.
fn draw_field(
    cv: &mut Canvas<'_>,
    text: &mut TextCache,
    p: &Pal,
    f: &TextField,
    r: R,
    focused: bool,
    placeholder: &str,
) {
    let rad = p.tk.r.ctl;
    rrect(cv, r.x, r.y, r.w, r.h, rad, p.sunk);
    rline(
        cv,
        r.x,
        r.y,
        r.w,
        r.h,
        rad,
        1.0,
        if focused { p.accent } else { p.line },
    );
    draw_field_bare(
        cv,
        text,
        p,
        f,
        R::new(r.x + p.tk.s(2.0), r.y, r.w - p.tk.s(4.0), r.h),
        focused,
        placeholder,
    );
}

fn draw_field_bare(
    cv: &mut Canvas<'_>,
    text: &mut TextCache,
    p: &Pal,
    f: &TextField,
    r: R,
    focused: bool,
    placeholder: &str,
) {
    let tk = &p.tk;
    let font = tk.font(Role::Body).font;
    let pad = tk.s(6.0);
    let (ix, iw) = (r.x + pad, (r.w - 2.0 * pad).max(0.0));
    let m = text.metrics(font);
    let base = r.y + (r.h - (m.ascent + m.descent)) * 0.5 + m.ascent;
    let (cur, anchor) = f.caret();
    let cx = text.measure(font, &f.text[..cur.min(f.text.len())]);
    let scroll = (cx - iw).max(0.0);
    if !cv.push_clip(ix, r.y, iw + 1.0, r.h) {
        cv.pop_clip();
        return;
    }
    if f.text.is_empty() {
        text.draw(cv, font, ix, base, placeholder, p.faint);
    }
    let (a, b) = (cur.min(anchor), cur.max(anchor).min(f.text.len()));
    if focused && a != b {
        let xa = text.measure(font, &f.text[..a]) - scroll;
        let xb = text.measure(font, &f.text[..b]) - scroll;
        cv.fill_rect(
            ix + xa,
            r.y + tk.s(4.0),
            xb - xa,
            r.h - tk.s(8.0),
            p.accent.fade(0.35),
        );
    }
    text.draw(cv, font, ix - scroll, base, &f.text, p.bright);
    if focused {
        cv.fill_rect(
            (ix + cx - scroll).round(),
            r.y + tk.s(5.0),
            tk.s(1.0).max(1.0),
            r.h - tk.s(10.0),
            p.bright,
        );
    }
    cv.pop_clip();
}

/// La souris va de `a` a `b` vers le rectangle `r` (un sous-menu) : `b` est
/// dans le triangle forme par `a` et le bord de `r` qui lui fait face.
fn aims_at(a: (f32, f32), b: (f32, f32), r: R) -> bool {
    if (b.0 - a.0).abs() + (b.1 - a.1).abs() < 0.5 {
        return false;
    }
    let ex = if r.x >= a.0 { r.x } else { r.right() };
    let (c1, c2) = ((ex, r.y - 4.0), (ex, r.bottom() + 4.0));
    let cross = |p: (f32, f32), q: (f32, f32), t: (f32, f32)| {
        (q.0 - p.0) * (t.1 - p.1) - (q.1 - p.1) * (t.0 - p.0)
    };
    let d1 = cross(a, c1, b);
    let d2 = cross(c1, c2, b);
    let d3 = cross(c2, a, b);
    let neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(neg && pos)
}

#[cfg(test)]
mod tests;
