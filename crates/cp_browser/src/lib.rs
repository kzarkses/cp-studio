//! Le navigateur de fichiers de CP Studio (jalon 1).
//!
//! Il ne connait ni Windows ni REAPER : il recoit des evenements ([`Ev`]),
//! demande ce qu'il lui faut a un [`Host`] (le moteur audio, l'insertion dans
//! le projet, la persistance), et se dessine dans un `Canvas`. Le module le
//! branche sur une vraie fenetre ; les tests le branchent sur un faux hote et
//! le dessinent en PNG.
//!
//! Ce qu'il fait :
//! - l'arbre des raccourcis de l'Explorateur de REAPER, les dossiers ouverts en
//!   ligne, les en-tetes de dossier qui restent colles en haut, empiles ;
//! - l'ecoute au RELACHEMENT du clic (un glisser reste muet), et des la
//!   selection au clavier ;
//! - la forme d'onde a tout zoom, une section choisie (jusqu'a 1 echantillon)
//!   qui s'ecoute seule ;
//! - la recherche (noms et bases MediaDB), les favoris, le clavier complet.

// Le dessin prend naturellement x, y, w, h, rayon, epaisseur, couleur... : des
// parametres positionnels nombreux sont la forme juste ici.
#![allow(clippy::too_many_arguments)]

pub mod draw;
pub mod model;
pub mod v2;
pub mod wave;

use std::path::{Path, PathBuf};
use std::thread::JoinHandle;

use cp_ui::scroll::Scroll;
use cp_ui::textfield::Edit;
use cp_ui::{Button, Ev, Mods, TextField, vk};

use model::{DbEntry, Kind, Meta, Place, Places, Tree};
use wave::{ClipInfo, Wave};

/// Un chargement en cours, vu du navigateur.
#[derive(Clone, Debug, PartialEq)]
pub enum Loaded {
    Pending,
    Ready(u32),
    Failed(String),
}

/// Ce que le navigateur demande au monde.
pub trait Host {
    fn load(&mut self, path: &str) -> u32;
    fn poll(&mut self, ticket: u32) -> Loaded;
    fn info(&mut self, clip: u32) -> Option<ClipInfo>;
    fn release(&mut self, clip: u32);
    #[allow(clippy::too_many_arguments)]
    fn peaks(
        &mut self,
        clip: u32,
        ch: Option<usize>,
        start: f64,
        fpp: f64,
        min: &mut [f32],
        max: &mut [f32],
    ) -> usize;
    /// Rend la voix (0 = refuse).
    fn play(&mut self, clip: u32, start: i64, end: i64, looped: bool, gain: f64) -> u32;
    fn stop(&mut self, voice: u32, fade_s: f64);
    /// (position en frames, etat) d'une voix vivante.
    fn voice(&mut self, voice: u32) -> Option<(f64, i32)>;
    fn set_gain(&mut self, voice: u32, gain: f64);
    /// Pose le fichier (ou sa section, en secondes) dans le projet.
    fn insert(&mut self, path: &str, section: Option<(f64, f64)>) -> Result<(), String>;
    /// Commence un glisser-deposer Windows (bloquant). Faux si non disponible.
    fn drag_out(&mut self, _path: &str, _section: Option<(f64, f64)>) -> bool {
        false
    }
    fn set_clipboard(&mut self, _s: &str) {}
    fn clipboard(&mut self) -> Option<String> {
        None
    }
    /// Un menu contextuel (x, y dans la vue) ; rend l'identifiant choisi.
    fn menu(&mut self, _x: f32, _y: f32, _items: &[MenuEntry]) -> u32 {
        0
    }
    /// Range un reglage durable.
    fn save(&mut self, _key: &str, _value: &str) {}
    /// Les lignes de menu de la FENETRE (ancrer, fermer...), identifiants
    /// >= 1000, ajoutees a chaque menu contextuel.
    fn window_items(&mut self) -> Vec<MenuEntry> {
        Vec::new()
    }
    fn window_action(&mut self, _id: u32) {}
    /// La poignee de la vue est tiree : passer le glisser a REAPER.
    fn dock_grab(&mut self) {}
    /// Un autre onglet du docker est clique : montrer sa vue.
    fn dock_switch(&mut self, _i: usize) {}
    /// La croix de l'onglet `i` du docker (ou le bouton du milieu sur lui) :
    /// fermer sa vue.
    fn dock_close(&mut self, _i: usize) {}

    // --- V2 (par defaut : absent)
    /// Le tempo du projet.
    fn project_bpm(&mut self) -> f64 {
        0.0
    }
    fn set_rate(&mut self, _voice: u32, _rate: f64) {}
    /// La region `[start, end)` d'un clip etiree a `tempo` sans changer la
    /// hauteur (cuite par l'etireur de REAPER) : un ticket lu par `poll`, 0
    /// si impossible.
    fn stretch(&mut self, _clip: u32, _start: i64, _end: i64, _tempo: f64) -> u32 {
        0
    }
    /// Apres une insertion : la vitesse de l'item pose.
    fn insert_rate(&mut self, _rate: f64) {}
    /// Le fichier et le decalage de l'item choisi dans REAPER.
    fn swap_begin(&mut self) -> Result<(String, f64), String> {
        Err("hot swap is not available".into())
    }
    fn swap(&mut self, _path: &str, _offset: f64) -> Result<(), String> {
        Err("hot swap is not available".into())
    }
    fn installed_fx(&mut self) -> Vec<String> {
        Vec::new()
    }
    /// Les patchs de la WorkStation (les noms de ses presets).
    fn patches(&mut self) -> Vec<String> {
        Vec::new()
    }
    /// Charger un patch dans la WorkStation (la piste qu'elle montre).
    fn load_patch(&mut self, _name: &str) {}
    fn add_fx(&mut self, _name: &str) -> Result<(), String> {
        Err("effects are not available".into())
    }
    /// La vignette d'un fichier : 1 rendue, 0 en cours, -1 impossible.
    fn thumb(&mut self, _path: &str, _min: &mut [f32], _max: &mut [f32]) -> i32 {
        -1
    }

    // --- les dossiers de Cedric
    /// Choisir un dossier (la boite de Windows), qui s'ouvre sur `start`.
    fn pick_folder(&mut self, _start: Option<&Path>) -> Option<PathBuf> {
        None
    }
    /// Montrer un fichier ou un dossier dans l'Explorateur de Windows.
    fn show_in_explorer(&mut self, _p: &Path) {}
    /// Les raccourcis de l'Explorateur de medias de REAPER (dossiers, bases).
    fn reaper_shortcuts(&mut self) -> Vec<Place> {
        Vec::new()
    }
}

/// Une ligne de menu (`id` 0 = separateur).
#[derive(Clone, Debug)]
pub struct MenuEntry {
    pub id: u32,
    pub text: String,
    pub checked: bool,
}

impl MenuEntry {
    pub fn new(id: u32, text: &str, checked: bool) -> MenuEntry {
        MenuEntry {
            id,
            text: text.to_string(),
            checked,
        }
    }
    pub fn sep() -> MenuEntry {
        MenuEntry {
            id: 0,
            text: String::new(),
            checked: false,
        }
    }
}

/// Une ligne de la liste.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    Node(usize),
    Hit(usize),
}

/// Un resultat de recherche.
#[derive(Clone, Debug)]
pub struct Hit {
    pub path: PathBuf,
    pub name: String,
    pub dir: String,
    pub meta: Meta,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    List,
    Search,
}

/// Ce que le module doit faire d'une touche vue par le crochet clavier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyUse {
    /// Le navigateur la traite tout de suite (et REAPER ne la voit pas).
    Eat,
    /// A livrer normalement (saisie de texte : WM_KEYDOWN puis WM_CHAR).
    Text,
    /// Pas pour le navigateur : REAPER la traite (ses raccourcis).
    NotMine,
}

/// La geometrie de la vue, en pixels.
#[derive(Clone, Copy, Debug, Default)]
pub struct Layout {
    pub w: f32,
    pub h: f32,
    pub bar_h: f32,
    pub row_h: f32,
    pub list_y: f32,
    pub list_h: f32,
    pub wave_y: f32,
    pub wave_h: f32,
    pub status_y: f32,
    pub status_h: f32,
    pub scroll_w: f32,
    pub search_x: f32,
    pub search_w: f32,
    pub btn: f32,
    pub loop_x: f32,
    pub play_x: f32,
    /// Lecture et boucle : la largeur des boutons du theme s'il y en a.
    pub loop_w: f32,
    pub play_w: f32,
    pub vol_x: f32,
    pub vol_w: f32,
    pub star_x: f32,
    pub sync_x: f32,
    pub view_x: f32,
    /// La rangee des categories (sous la barre).
    pub cat_y: f32,
    pub cat_h: f32,
}

/// Un appui de souris en cours sur la liste.
#[derive(Clone, Copy, Debug)]
struct Press {
    x: f32,
    y: f32,
    row: Option<usize>,
    dragging: bool,
}

/// Le volume d'ecoute par defaut (-2 dB sur 1), celui d'un double-clic.
const VOLUME: f32 = 0.794;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Grab {
    None,
    Scrollbar,
    Volume,
    Wave,
    WavePan,
    /// La couture entre la liste et la forme d'onde.
    Split,
    /// La poignee de la vue, appuyee : au-dela de quelques pixels, le
    /// glisser passe a REAPER.
    Handle {
        x0: f32,
        y0: f32,
    },
}

/// Un clip garde en memoire (les derniers ecoutes).
#[derive(Clone, Debug)]
struct Cached {
    path: String,
    clip: u32,
    info: ClipInfo,
}

const CACHE_MAX: usize = 12;
/// Au plus 1,5 Go de fichiers gardes en memoire.
const CACHE_BYTES: i64 = 1_500_000_000;

pub struct Browser {
    /// Les onglets du docker de la vue ancree (le module les pose).
    pub dock: cp_ui::handle::DockTabs,
    pub tree: Tree,
    pub rows: Vec<Row>,
    pub hits: Vec<Hit>,
    pub search: TextField,
    pub focus: Focus,
    pub scroll: Scroll,
    pub sel: Option<usize>,
    pub hover: Option<usize>,
    pub wave: Wave,
    pub looping: bool,
    /// Position du curseur de volume, 0..1 (le gain en est deduit).
    pub volume: f32,
    /// Le volume tenu avec Maj : la souris et sa valeur alors.
    vol_from: Option<(f32, f32)>,
    pub status: String,
    /// Ou sort l'apercu : la piste qui le recoit (rien : les sorties 1/2).
    pub out: Option<String>,
    pub error: Option<String>,
    pub lay: Layout,
    favorites: Vec<PathBuf>,
    cache: Vec<Cached>,
    /// (chemin, ticket, jouer a l'arrivee, depart, fin).
    pending: Option<(String, u32, bool)>,
    voice: u32,
    voice_path: String,
    /// La voix joue la version etiree : (debut de sa region dans le
    /// fichier, vitesse) ; sa position se ramene au fichier.
    voice_map: Option<(i64, f64)>,
    /// La version etiree du fichier montre (le calage au tempo sans changer
    /// la hauteur).
    pub stretched: Option<v2::Stretched>,
    press: Option<Press>,
    grab: Grab,
    db_job: Option<JoinHandle<Vec<DbEntry>>>,
    db: Option<Vec<DbEntry>>,
    db_wanted: bool,
    mediadb_dir: PathBuf,
    /// Le texte de la derniere recherche faite (pour ne pas la refaire).
    searched: String,
    dirty: bool,
    pub scale: f32,
    /// Le calage au tempo du projet.
    pub sync: bool,
    pub swap: Option<v2::Swap>,
    pub collections: v2::Collections,
    /// Ou ranger les collections.
    pub data_dir: Option<PathBuf>,
    seed: u64,
    /// La hauteur voulue de la forme d'onde (a 96 DPI).
    pub wave_h_pref: f32,
    /// La racine des effets demande sa liste au prochain evenement.
    fx_wanted: bool,
    /// La vue « samples » : une forme d'onde sous chaque fichier.
    pub samples_view: bool,
    /// La categorie montree (la rangee sous la barre).
    pub cat: crate::model::Cat,
    /// Des vignettes visibles sont en cours de calcul (ecrit pendant le
    /// dessin).
    pub thumbs_pending: std::cell::Cell<bool>,
    /// La largeur des boutons de lecture et de boucle du theme de REAPER
    /// (`None` : des boutons carres, icones vectorielles).
    pub theme_btn_w: Option<f32>,
    /// Seule la forme d'onde (et la ligne d'etat) a change.
    wave_dirty: bool,
    /// La derniere surveillance du disque, et la derniere minute affichee
    /// (l'age des enregistrements).
    watched: Option<std::time::Instant>,
    minute: u64,
}

/// Ce qu'il faut redessiner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Redraw {
    None,
    Wave,
    Full,
}

impl Browser {
    /// Ou sortira l'apercu (redessine la ligne d'etat s'il change).
    pub fn set_out(&mut self, out: Option<String>) {
        if self.out != out {
            self.out = out;
            self.dirty = true;
        }
    }

    /// `places` : le dossier d'enregistrement et les dossiers de Cedric ;
    /// `mediadb_dir` : les bases de REAPER (cherchees, plus montrees).
    pub fn new(places: Places, mediadb_dir: &Path, favorites: Vec<PathBuf>) -> Browser {
        let tree = Tree::build(&places, &favorites);
        let mut b = Browser {
            tree,
            rows: Vec::new(),
            hits: Vec::new(),
            search: TextField::default(),
            dock: cp_ui::handle::DockTabs::new("Browser"),
            focus: Focus::List,
            scroll: Scroll::default(),
            sel: None,
            hover: None,
            wave: Wave::default(),
            looping: false,
            volume: VOLUME,
            vol_from: None,
            status: String::new(),
            out: None,
            error: None,
            lay: Layout::default(),
            favorites,
            cache: Vec::new(),
            pending: None,
            voice: 0,
            voice_path: String::new(),
            voice_map: None,
            stretched: None,
            press: None,
            grab: Grab::None,
            db_job: None,
            db: None,
            db_wanted: false,
            mediadb_dir: mediadb_dir.to_path_buf(),
            searched: String::new(),
            dirty: true,
            scale: 1.0,
            sync: false,
            swap: None,
            collections: v2::Collections::new(),
            data_dir: None,
            seed: v2::seed(),
            wave_h_pref: 120.0,
            fx_wanted: false,
            cat: crate::model::Cat::All,
            samples_view: false,
            thumbs_pending: std::cell::Cell::new(false),
            theme_btn_w: None,
            wave_dirty: false,
            watched: None,
            minute: 0,
        };
        b.rebuild();
        b
    }

    // -----------------------------------------------------------------------
    // Le dossier d'enregistrement et les dossiers de Cedric
    // -----------------------------------------------------------------------

    /// Le dossier ou REAPER enregistre a change (un autre projet).
    pub fn set_recordings(&mut self, p: Option<&Path>) {
        if self.tree.set_recordings(p) {
            self.rebuild();
        }
    }

    /// Relit un dossier ouvert en gardant la ligne choisie et les
    /// sous-dossiers ouverts.
    fn reload(&mut self, id: usize) {
        let sel = self.selected_path();
        let mut open = Vec::new();
        let mut stack = self.tree.nodes[id].children.clone().unwrap_or_default();
        while let Some(c) = stack.pop() {
            let n = &self.tree.nodes[c];
            if n.expanded {
                open.push(n.path.clone());
                stack.extend(n.children.clone().unwrap_or_default());
            }
        }
        self.tree.nodes[id].children = None;
        self.tree.nodes[id].error = None;
        self.tree.load(id);
        for p in open {
            self.expand_path(&p);
        }
        self.rebuild();
        if let Some(p) = sel {
            if let Some(i) = self
                .rows
                .iter()
                .position(|&r| self.row_path(r) == Some(p.as_path()))
            {
                self.sel = Some(i);
            }
        }
    }

    /// Le battement de la surveillance (une fois par seconde au plus) : un
    /// dossier ouvert qui change sur le disque est relu, un enregistrement
    /// neuf apparait en haut. Rend vrai s'il faut redessiner.
    pub fn watch(&mut self) -> bool {
        let now = std::time::Instant::now();
        if self
            .watched
            .is_some_and(|t| now.duration_since(t).as_millis() < 1000)
        {
            return false;
        }
        self.watched = Some(now);
        let mut changed = false;
        for id in self.tree.stale(64) {
            self.reload(id);
            changed = true;
        }
        // L'age des enregistrements (« 3 min ago ») avance d'une minute.
        let minute = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() / 60);
        if minute != self.minute {
            self.minute = minute;
            if self
                .tree
                .recordings
                .is_some_and(|r| self.tree.nodes[r].expanded)
            {
                changed = true;
            }
        }
        if changed {
            self.dirty = true;
        }
        changed
    }

    fn save_places(&self, h: &mut dyn Host) {
        h.save("folders", &Places::folders_text(&self.tree.user_places()));
    }

    /// Ajoute un dossier (la boite de Windows) a ceux de Cedric.
    pub fn add_folder(&mut self, h: &mut dyn Host) {
        let start = self.selected_path().filter(|p| p.is_dir()).or_else(|| {
            self.tree
                .recordings
                .map(|r| self.tree.nodes[r].path.clone())
        });
        let Some(p) = h.pick_folder(start.as_deref()) else {
            return;
        };
        self.add_place(
            h,
            Place {
                path: p,
                title: None,
            },
        );
    }

    fn add_place(&mut self, h: &mut dyn Host, p: Place) {
        let id = self.tree.add_place(&p);
        self.save_places(h);
        self.db = None; // une base ajoutee entre dans la recherche
        self.rebuild();
        self.sel = self.rows.iter().position(|&r| r == Row::Node(id));
        self.status = format!("Added {}", p.path.display());
    }

    /// Des fichiers deposes depuis l'Explorateur de Windows : un dossier
    /// s'ouvre, un fichier se montre dans son dossier et s'ecoute. Un dossier
    /// qui n'est dans aucun des siens est ajoute aux dossiers de Cedric.
    pub fn drop_paths(&mut self, h: &mut dyn Host, paths: &[PathBuf]) {
        // Le premier dossier, ou le premier son (un fichier qui n'est pas un
        // son n'ajoute pas son dossier aux siens).
        let Some(p) = paths
            .iter()
            .find(|p| p.is_dir() || crate::model::is_audio(p))
            .cloned()
        else {
            self.status = "Nothing to play in what was dropped".into();
            return;
        };
        let (dir, file) = if p.is_dir() {
            (p.clone(), None)
        } else {
            match p.parent() {
                Some(d) => (d.to_path_buf(), Some(p.clone())),
                None => return,
            }
        };
        // Un dossier deja lu peut avoir change depuis (un fichier tout
        // neuf) : son plus proche ancetre connu est relu.
        let fresh = |b: &mut Browser, target: &Path| -> Option<usize> {
            if let Some(id) = b.tree.reveal(target) {
                return Some(id);
            }
            let known = target.ancestors().skip(1).find_map(|a| b.tree.reveal(a));
            if let Some(id) = known {
                b.reload(id);
            }
            b.tree.reveal(target)
        };
        if fresh(self, &dir).is_none() {
            self.add_place(
                h,
                Place {
                    path: dir.clone(),
                    title: None,
                },
            );
        }
        let Some(did) = fresh(self, &dir) else {
            return;
        };
        self.tree.load(did);
        self.tree.nodes[did].expanded = true;
        let target = match &file {
            Some(f) => fresh(self, f).unwrap_or(did),
            None => did,
        };
        self.rebuild();
        if let Some(i) = self.rows.iter().position(|&r| r == Row::Node(target)) {
            self.select_row(i, h, file.is_some());
        }
        self.status = format!("Dropped {}", p.display());
    }

    /// Les raccourcis de l'Explorateur de medias de REAPER, ajoutes aux
    /// dossiers de Cedric (sans doublon).
    pub fn import_reaper_shortcuts(&mut self, h: &mut dyn Host) {
        let sc = h.reaper_shortcuts();
        let before = self.tree.user_places().len();
        for p in &sc {
            self.tree.add_place(p);
        }
        let n = self.tree.user_places().len() - before;
        self.save_places(h);
        self.db = None;
        self.rebuild();
        self.status = format!("Imported {n} shortcuts from REAPER's Media Explorer");
    }

    /// Le gain : une loi cubique, 0 dB a 0,794, +6 dB au bout.
    pub fn gain(&self) -> f64 {
        let v = self.volume.clamp(0.0, 1.0) as f64;
        v * v * v * 2.0
    }

    pub fn gain_db(&self) -> f64 {
        let g = self.gain();
        if g <= 1e-6 {
            f64::NEG_INFINITY
        } else {
            20.0 * g.log10()
        }
    }

    pub fn take_dirty(&mut self) -> bool {
        std::mem::replace(&mut self.dirty, false)
    }

    /// Ce qu'il faut redessiner : rien, la forme d'onde et la ligne d'etat
    /// seulement (la tete de lecture, un decodage qui avance), ou tout.
    pub fn take_redraw(&mut self) -> Redraw {
        let full = std::mem::replace(&mut self.dirty, false);
        let wave = std::mem::replace(&mut self.wave_dirty, false);
        if full {
            Redraw::Full
        } else if wave {
            Redraw::Wave
        } else {
            Redraw::None
        }
    }

    /// Seul le bas est a redessiner (un compteur qui change).
    pub fn mark_wave(&mut self) {
        self.wave_dirty = true;
    }

    /// Le bas de la vue (forme d'onde et ligne d'etat), en pixels :
    /// (y, hauteur).
    pub fn wave_band(&self) -> (f32, f32) {
        let y = self.lay.wave_y - 1.0;
        (y, self.lay.h - y)
    }

    pub fn mark(&mut self) {
        self.dirty = true;
    }

    /// Joue-t-on, charge-t-on : faut-il des images a la cadence de l'ecran ?
    pub fn animating(&self) -> bool {
        self.voice != 0
            || self.pending.is_some()
            || self.db_job.is_some()
            || self.grab != Grab::None
            || (self.wave.has() && !self.wave.info.complete())
            || self.thumbs_pending.get()
    }

    // -----------------------------------------------------------------------
    // Les lignes
    // -----------------------------------------------------------------------

    fn searching(&self) -> bool {
        !self.search.text.trim().is_empty()
    }

    /// Recalcule les lignes visibles en gardant la ligne choisie.
    pub fn rebuild(&mut self) {
        let keep = self.sel.and_then(|i| self.rows.get(i).copied());
        if self.searching() {
            let cat = self.cat;
            self.rows = (0..self.hits.len())
                .filter(|&i| match cat {
                    crate::model::Cat::Midi => crate::model::is_midi(&self.hits[i].path),
                    crate::model::Cat::Samples => crate::model::is_audio(&self.hits[i].path),
                    _ => true,
                })
                .map(Row::Hit)
                .collect();
        } else {
            let mut v = Vec::new();
            self.tree.rows_in(&mut v, self.cat);
            self.rows = v.into_iter().map(Row::Node).collect();
        }
        self.sel = keep.and_then(|k| self.rows.iter().position(|&r| r == k));
        self.layout_scroll();
        self.dirty = true;
    }

    fn layout_scroll(&mut self) {
        let content = self.rows.len() as f32 * self.lay.row_h;
        self.scroll.set(content, self.lay.list_h);
    }

    pub fn row_path(&self, r: Row) -> Option<&Path> {
        match r {
            Row::Node(id) => {
                let n = &self.tree.nodes[id];
                (!n.path.as_os_str().is_empty()).then_some(n.path.as_path())
            }
            Row::Hit(i) => self.hits.get(i).map(|h| h.path.as_path()),
        }
    }

    pub fn row_is_file(&self, r: Row) -> bool {
        match r {
            Row::Node(id) => self.tree.nodes[id].kind == Kind::File,
            Row::Hit(_) => true,
        }
    }

    pub fn selected_path_pub(&self) -> Option<PathBuf> {
        self.selected_path()
    }

    pub fn select_row_pub(&mut self, i: usize, h: &mut dyn Host, play: bool) {
        self.select_row(i, h, play)
    }

    pub fn insert_selected_pub(&mut self, h: &mut dyn Host) {
        self.insert_selected(h)
    }

    fn selected_path(&self) -> Option<PathBuf> {
        let r = *self.rows.get(self.sel?)?;
        self.row_path(r).map(Path::to_path_buf)
    }

    // -----------------------------------------------------------------------
    // La geometrie
    // -----------------------------------------------------------------------

    pub fn layout(&mut self, w: f32, h: f32, scale: f32) {
        self.scale = scale;
        let s = |v: f32| (v * scale).round();
        let bar_h = s(34.0);
        let status_h = s(22.0);
        let row_h = if self.samples_view { s(44.0) } else { s(22.0) };
        let wave_h = s(self.wave_h_pref.clamp(40.0, 2000.0))
            .min((h - bar_h - status_h - s(80.0)).max(s(30.0)))
            .max(s(30.0).min(h * 0.3));
        let btn = s(26.0);
        let pad = s(6.0);
        let vol_w = s(70.0);
        let tw = self.theme_btn_w.unwrap_or(btn);
        let star_x = w - pad - btn;
        let vol_x = star_x - s(8.0) - vol_w;
        let play_x = vol_x - s(8.0) - tw;
        let loop_x = play_x - s(2.0) - tw;
        let sync_x = loop_x - s(6.0) - btn;
        let view_x = sync_x - s(4.0) - btn;
        let search_x = pad;
        let search_w = (view_x - s(8.0) - search_x).max(s(40.0));
        let cat_y = bar_h + 1.0;
        let cat_h = s(28.0);
        let list_y = cat_y + cat_h + 1.0;
        let wave_y = h - status_h - wave_h;
        self.lay = Layout {
            w,
            h,
            bar_h,
            row_h,
            list_y,
            list_h: (wave_y - 1.0 - list_y).max(0.0),
            wave_y,
            wave_h,
            status_y: h - status_h,
            status_h,
            scroll_w: s(10.0),
            search_x,
            search_w,
            btn,
            loop_x,
            play_x,
            loop_w: tw,
            play_w: tw,
            vol_x,
            vol_w,
            star_x,
            sync_x,
            view_x,
            cat_y,
            cat_h,
        };
        self.wave.layout(w);
        self.layout_scroll();
        self.dirty = true;
    }

    fn row_at(&self, y: f32) -> Option<usize> {
        let l = &self.lay;
        if y < l.list_y || y >= l.list_y + l.list_h {
            return None;
        }
        let i = ((y - l.list_y + self.scroll.pos) / l.row_h).floor() as usize;
        // Un en-tete colle couvre la ligne dessous : c'est lui qu'on touche.
        let sticky = self.sticky();
        let k = ((y - l.list_y) / l.row_h).floor() as usize;
        if k < sticky.len() {
            return self.rows.iter().position(|&r| r == Row::Node(sticky[k]));
        }
        (i < self.rows.len()).then_some(i)
    }

    /// Les en-tetes colles : les dossiers ouverts dont la ligne est passee
    /// au-dessus du haut de la liste, mais dont des enfants sont encore
    /// visibles. Point fixe : chaque en-tete pose couvre une ligne de plus.
    pub fn sticky(&self) -> Vec<usize> {
        if self.searching() || self.rows.is_empty() || self.lay.row_h <= 0.0 {
            return Vec::new();
        }
        let rh = self.lay.row_h;
        let mut n = 0usize;
        for _ in 0..16 {
            let y = self.scroll.pos + n as f32 * rh;
            let i = (y / rh).floor() as usize;
            let Some(&Row::Node(id)) = self.rows.get(i) else {
                break;
            };
            let mut anc = self.tree.ancestors(id);
            // Un dossier ouvert tout en haut est son propre en-tete.
            if self.tree.nodes[id].expanded
                && self.tree.is_container(id)
                && (i as f32) * rh < self.scroll.pos
            {
                anc.push(id);
            }
            // Seuls les ancetres dont la ligne est hors de vue.
            anc.retain(|&a| {
                self.rows
                    .iter()
                    .position(|&r| r == Row::Node(a))
                    .is_some_and(|ri| (ri as f32) * rh < self.scroll.pos + (n as f32) * rh)
            });
            if anc.len() == n {
                return anc;
            }
            n = anc.len();
        }
        Vec::new()
    }

    // -----------------------------------------------------------------------
    // L'ecoute
    // -----------------------------------------------------------------------

    fn cached(&mut self, path: &str) -> Option<Cached> {
        let i = self.cache.iter().position(|c| c.path == path)?;
        let c = self.cache.remove(i);
        self.cache.push(c.clone());
        Some(c)
    }

    fn remember(&mut self, h: &mut dyn Host, c: Cached) {
        self.cache.retain(|x| x.path != c.path);
        self.cache.push(c);
        let bytes = |v: &Vec<Cached>| {
            v.iter()
                .map(|c| c.info.frames * c.info.nch as i64 * 4)
                .sum::<i64>()
        };
        while self.cache.len() > CACHE_MAX
            || (self.cache.len() > 1 && bytes(&self.cache) > CACHE_BYTES)
        {
            let old = self.cache.remove(0);
            if old.clip != self.wave.clip {
                h.release(old.clip);
            }
        }
    }

    /// Arrete l'ecoute (fondu court).
    pub fn stop(&mut self, h: &mut dyn Host) {
        if self.voice != 0 {
            h.stop(self.voice, 0.01);
            self.voice = 0;
        }
        self.voice_map = None;
        self.wave.playhead = None;
        self.dirty = true;
    }

    /// Montre (et joue si `play`) le fichier choisi.
    pub fn select_file(&mut self, h: &mut dyn Host, play: bool) {
        let Some(p) = self.selected_path() else {
            return;
        };
        let Some(&r) = self.sel.and_then(|i| self.rows.get(i)) else {
            return;
        };
        if !self.row_is_file(r) {
            return;
        }
        let ps = p.to_string_lossy().into_owned();
        self.error = None;
        if self.swap.is_some() && play {
            // En remplacement a chaud, on n'ecoute pas : le fichier va dans
            // l'item, et c'est le projet qui joue.
            self.swap_to_selected(h);
        }
        let play = play && self.swap.is_none();
        if let Some(c) = self.cached(&ps) {
            self.wave.set_clip(c.clip, c.info, &ps);
            self.wave.layout(self.lay.w);
            if play {
                self.play_wave(h, None);
            }
        } else {
            if let Some((old, t, _)) = self.pending.take() {
                // Un chargement abandonne : son clip sera rendu a l'arrivee.
                let _ = (old, t);
            }
            let t = h.load(&ps);
            self.pending = Some((ps, t, play));
            self.status = "Loading…".into();
        }
        self.dirty = true;
    }

    /// Joue le fichier montre : la section, ou a partir de `from` (frames), ou
    /// du debut.
    pub fn play_wave(&mut self, h: &mut dyn Host, from: Option<i64>) {
        if !self.wave.has() {
            return;
        }
        self.stop(h);
        let (a, b) = match (self.wave.sel, from) {
            (Some((a, b)), None) => (a, b),
            (Some((a, b)), Some(f)) if f >= a && f < b => (f, b),
            (_, Some(f)) => (f, 0),
            (None, None) => (0, 0),
        };
        self.voice_path = self.wave.path.clone();
        // Cale au tempo : la version etiree (la hauteur reste) si elle est
        // cuite ; sinon le fichier a la vitesse de calage (la hauteur suit),
        // le temps qu'elle cuise.
        if let Some(r) = self.sync_rate(h).filter(|r| (r - 1.0).abs() > 1e-6) {
            if let Some((sc, ra)) = self.stretch_for(h, r) {
                let off = ((a - ra).max(0) as f64 / r).round() as i64;
                self.voice = h.play(sc, off, 0, self.looping, self.gain());
                if self.voice != 0 {
                    self.voice_map = Some((ra, r));
                    self.dirty = true;
                    return;
                }
            }
        }
        self.voice = h.play(self.wave.clip, a, b, self.looping, self.gain());
        if self.voice != 0 {
            if let Some(r) = self.sync_rate(h) {
                h.set_rate(self.voice, r);
            }
        }
        if self.voice == 0 {
            self.error = Some("the audio engine refused to play".into());
        }
        self.dirty = true;
    }

    pub fn toggle_play(&mut self, h: &mut dyn Host) {
        if self.voice != 0 {
            self.stop(h);
        } else if self.wave.has() {
            self.play_wave(h, None);
        } else {
            self.select_file(h, true);
        }
    }

    // -----------------------------------------------------------------------
    // Le battement : chargements, tete de lecture, base MediaDB
    // -----------------------------------------------------------------------

    pub fn tick(&mut self, h: &mut dyn Host) {
        if let Some((path, t, play)) = self.pending.clone() {
            match h.poll(t) {
                Loaded::Pending => {}
                Loaded::Ready(clip) => {
                    self.pending = None;
                    let info = h.info(clip).unwrap_or_default();
                    let still = self
                        .selected_path()
                        .is_some_and(|p| p.to_string_lossy() == path);
                    self.remember(
                        h,
                        Cached {
                            path: path.clone(),
                            clip,
                            info,
                        },
                    );
                    if still {
                        self.wave.set_clip(clip, info, &path);
                        self.wave.layout(self.lay.w);
                        self.status.clear();
                        if play {
                            self.play_wave(h, None);
                        }
                    }
                    self.dirty = true;
                }
                Loaded::Failed(e) => {
                    self.pending = None;
                    self.error = Some(e);
                    self.status.clear();
                    self.wave.clear();
                    self.dirty = true;
                }
            }
        }
        self.tick_stretch(h);
        if self.voice != 0 {
            // Une voix vit tant que son handle est valide : elle peut etre
            // encore « au repos » juste apres le lancement (le fil audio ne l'a
            // pas encore prise), et le moteur rend le handle quand elle a fini.
            match h.voice(self.voice) {
                Some((pos, st)) => {
                    if st != 0 && self.voice_path == self.wave.path {
                        // La version etiree : sa position ramenee au fichier.
                        let pos = match self.voice_map {
                            Some((ra, r)) => ra as f64 + pos * r,
                            None => pos,
                        };
                        let ph = Some(pos);
                        if ph != self.wave.playhead {
                            self.wave.playhead = ph;
                            // Seule la forme d'onde bouge : pas toute la vue.
                            self.wave_dirty = true;
                        }
                    }
                }
                None => {
                    self.voice = 0;
                    self.voice_map = None;
                    self.wave.playhead = None;
                    self.dirty = true;
                }
            }
        }
        // Un fichier qui se decode encore : sa forme d'onde se complete.
        if self.wave.has() && !self.wave.info.complete() {
            if let Some(i) = h.info(self.wave.clip) {
                if i.decoded != self.wave.info.decoded {
                    self.wave.info = i;
                    if let Some(c) = self.cache.iter_mut().find(|c| c.clip == self.wave.clip) {
                        c.info = i;
                    }
                    self.wave_dirty = true;
                }
            } else {
                self.wave.info.decoded = self.wave.info.frames;
            }
        }
        if self.db_job.as_ref().is_some_and(|j| j.is_finished()) {
            if let Some(j) = self.db_job.take() {
                self.db = Some(j.join().unwrap_or_default());
                self.searched.clear();
                self.run_search();
            }
        }
    }

    // -----------------------------------------------------------------------
    // La recherche
    // -----------------------------------------------------------------------

    fn start_db(&mut self) {
        if self.db.is_some() || self.db_job.is_some() {
            return;
        }
        // Toutes les bases de REAPER (le dossier MediaDB), et celles que
        // Cedric a ajoutees ailleurs.
        let mut files: Vec<PathBuf> = std::fs::read_dir(&self.mediadb_dir)
            .map(|rd| {
                rd.flatten()
                    .map(|e| e.path())
                    .filter(|p| model::is_db(p))
                    .collect()
            })
            .unwrap_or_default();
        for &r in &self.tree.roots {
            let n = &self.tree.nodes[r];
            if n.kind == Kind::Db && !files.contains(&n.path) {
                files.push(n.path.clone());
            }
        }
        self.db_job = std::thread::Builder::new()
            .name("cp_mediadb".into())
            .spawn(move || {
                let mut all = Vec::new();
                for f in files {
                    if let Ok(b) = std::fs::read(&f) {
                        all.extend(model::parse_mediadb(&String::from_utf8_lossy(&b)));
                    }
                }
                all
            })
            .ok();
    }

    /// Tous les mots, sans casse, dans le chemin.
    fn matches(tokens: &[String], path: &str) -> bool {
        let l = path.to_lowercase();
        tokens.iter().all(|t| l.contains(t.as_str()))
    }

    pub fn run_search(&mut self) {
        let q = self.search.text.trim().to_string();
        if q == self.searched {
            return;
        }
        self.searched = q.clone();
        self.hits.clear();
        if !q.is_empty() {
            if !self.db_wanted {
                self.db_wanted = true;
                self.start_db();
            }
            let tokens: Vec<String> = q
                .to_lowercase()
                .split_whitespace()
                .map(str::to_string)
                .collect();
            let mut seen = std::collections::HashSet::new();
            let mut push = |hits: &mut Vec<Hit>, p: &Path, meta: &Meta| {
                let s = p.to_string_lossy();
                if hits.len() >= 5000 || !Self::matches(&tokens, &s) {
                    return;
                }
                if !seen.insert(s.to_lowercase()) {
                    return;
                }
                hits.push(Hit {
                    path: p.to_path_buf(),
                    name: model::display_name(p),
                    dir: p
                        .parent()
                        .map(|d| d.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    meta: meta.clone(),
                });
            };
            for n in &self.tree.nodes {
                if n.kind == Kind::File {
                    push(&mut self.hits, &n.path, &n.meta);
                }
            }
            if let Some(db) = &self.db {
                for e in db {
                    push(&mut self.hits, Path::new(&e.path), &e.meta);
                }
            }
            self.hits.sort_by_cached_key(|h| h.name.to_lowercase());
        }
        self.sel = if self.hits.is_empty() { None } else { Some(0) };
        self.scroll.pos = 0.0;
        self.rebuild();
        if self.searching() && !self.hits.is_empty() {
            self.sel = Some(0);
        }
    }

    pub fn db_loading(&self) -> bool {
        self.db_job.is_some()
    }

    // -----------------------------------------------------------------------
    // L'arbre
    // -----------------------------------------------------------------------

    /// Montre une categorie : sa racine ouverte et remplie.
    pub fn set_cat(&mut self, h: &mut dyn Host, cat: crate::model::Cat) {
        use crate::model::Cat;
        self.cat = cat;
        let root = match cat {
            Cat::Effects | Cat::Instruments => {
                self.ensure_fx(h);
                Some(self.tree.fx_root)
            }
            Cat::Patches => {
                let names = h.patches();
                self.tree.set_patches(&names);
                Some(self.tree.patch_root)
            }
            Cat::Favorites => Some(self.tree.favorites),
            Cat::Recordings => self.tree.recordings,
            _ => None,
        };
        if let Some(r) = root {
            self.tree.nodes[r].expanded = true;
            // Les familles d'effets ouvertes aussi : la liste tout de suite.
            if matches!(cat, Cat::Effects | Cat::Instruments) {
                let kids = self.tree.nodes[r].children.clone().unwrap_or_default();
                for k in kids {
                    self.tree.nodes[k].expanded = true;
                }
            }
        }
        h.save("cat", cat.key());
        self.sel = None;
        self.scroll.pos = 0.0;
        self.rebuild();
    }

    /// Le patch choisi : charge dans la WorkStation.
    pub fn load_selected_patch(&mut self, h: &mut dyn Host) -> bool {
        let Some(Row::Node(id)) = self.sel.and_then(|i| self.rows.get(i).copied()) else {
            return false;
        };
        if self.tree.nodes[id].kind != Kind::Patch {
            return false;
        }
        let name = self.tree.nodes[id].name.clone();
        h.load_patch(&name);
        self.status = format!("Patch {name}");
        self.mark();
        true
    }

    fn toggle(&mut self, id: usize) {
        if !self.tree.is_container(id) {
            return;
        }
        if id == self.tree.fx_root && self.tree.nodes[id].children.is_none() {
            self.fx_wanted = true;
        }
        self.tree.load(id);
        let n = &mut self.tree.nodes[id];
        n.expanded = !n.expanded;
        if let Some(e) = &n.error {
            self.error = Some(e.clone());
        }
        self.rebuild();
    }

    fn set_expanded(&mut self, id: usize, on: bool) {
        if self.tree.is_container(id) && self.tree.nodes[id].expanded != on {
            self.toggle(id);
        }
    }

    pub fn is_favorite(&self, p: &Path) -> bool {
        self.favorites.iter().any(|f| f == p)
    }

    pub fn toggle_favorite(&mut self, h: &mut dyn Host) {
        let Some(p) = self.selected_path() else {
            return;
        };
        if let Some(i) = self.favorites.iter().position(|f| *f == p) {
            self.favorites.remove(i);
        } else {
            self.favorites.push(p);
        }
        self.tree.set_favorites(&self.favorites);
        h.save("favorites", &self.favorites_text());
        self.rebuild();
    }

    pub fn favorites_text(&self) -> String {
        self.favorites
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("|")
    }

    // -----------------------------------------------------------------------
    // La selection
    // -----------------------------------------------------------------------

    fn select_row(&mut self, i: usize, h: &mut dyn Host, play: bool) {
        if self.rows.is_empty() {
            return;
        }
        let i = i.min(self.rows.len() - 1);
        self.sel = Some(i);
        let rh = self.lay.row_h;
        let sticky = self.sticky().len() as f32 * rh;
        let y = i as f32 * rh;
        if y < self.scroll.pos + sticky {
            self.scroll.pos = (y - sticky).max(0.0);
        }
        self.scroll.reveal(y, rh);
        if self.row_is_file(self.rows[i]) {
            self.select_file(h, play);
        }
        self.dirty = true;
    }

    fn move_sel(&mut self, d: i32, h: &mut dyn Host) {
        let n = self.rows.len() as i32;
        if n == 0 {
            return;
        }
        let cur = self.sel.map_or(-1, |s| s as i32);
        let to = (cur + d).clamp(0, n - 1) as usize;
        self.stop(h);
        self.select_row(to, h, true);
    }

    fn insert_selected(&mut self, h: &mut dyn Host) {
        let Some(p) = self.selected_path() else {
            return;
        };
        let sec = if self.wave.path == p.to_string_lossy() {
            self.wave.sel_seconds()
        } else {
            None
        };
        let rate = if self.wave.path == p.to_string_lossy() {
            self.sync_rate(h)
        } else {
            None
        };
        match h.insert(&p.to_string_lossy(), sec) {
            Ok(()) => {
                if let Some(r) = rate {
                    h.insert_rate(r);
                }
                self.status = format!("Inserted {}", model::display_name(&p));
            }
            Err(e) => self.error = Some(e),
        }
        self.dirty = true;
    }

    // -----------------------------------------------------------------------
    // Le clavier
    // -----------------------------------------------------------------------

    /// Que faire de cette touche (vue par le crochet, avant REAPER) ?
    pub fn key_use(&self, k: u32, m: Mods) -> KeyUse {
        if self.focus == Focus::Search {
            return match k {
                vk::ESCAPE | vk::RETURN | vk::UP | vk::DOWN | vk::TAB | vk::PRIOR | vk::NEXT => {
                    KeyUse::Eat
                }
                0x43 | 0x56 | 0x58 | 0x41 if m.ctrl => KeyUse::Eat, // C V X A
                _ => KeyUse::Text,
            };
        }
        match k {
            vk::UP
            | vk::DOWN
            | vk::LEFT
            | vk::RIGHT
            | vk::RETURN
            | vk::SPACE
            | vk::ESCAPE
            | vk::HOME
            | vk::END
            | vk::PRIOR
            | vk::NEXT
            | vk::BACK
            | vk::F5 => KeyUse::Eat,
            0x46 if m.ctrl => KeyUse::Eat,                   // Ctrl+F
            0x43 if m.ctrl => KeyUse::Eat,                   // Ctrl+C : le chemin
            0x46 | 0x4C if !m.ctrl && !m.alt => KeyUse::Eat, // F favori, L boucle
            0x31..=0x37 if !m.ctrl && !m.alt => KeyUse::Eat, // 1-7 collections
            0x52 | 0x51 | 0x54 | 0x57 if !m.ctrl && !m.alt => KeyUse::Eat, // R hasard, Q echange, T tempo, W vue
            _ => KeyUse::NotMine,
        }
    }

    fn key(&mut self, h: &mut dyn Host, k: u32, m: Mods) -> bool {
        if self.focus == Focus::Search {
            match k {
                vk::ESCAPE => {
                    if self.search.text.is_empty() {
                        self.focus = Focus::List;
                    } else {
                        self.search.clear();
                        self.run_search();
                    }
                }
                vk::RETURN | vk::DOWN | vk::TAB => {
                    self.focus = Focus::List;
                    if !self.rows.is_empty() {
                        self.stop(h);
                        self.select_row(self.sel.unwrap_or(0), h, true);
                    }
                }
                0x43 if m.ctrl => h.set_clipboard(self.search.selected()),
                0x58 if m.ctrl => {
                    h.set_clipboard(self.search.selected());
                    self.search.insert("");
                    self.run_search();
                }
                0x56 if m.ctrl => {
                    if let Some(s) = h.clipboard() {
                        self.search.insert(&s);
                        self.run_search();
                    }
                }
                _ => {
                    if self.search.key(k, m) == Edit::Changed {
                        self.run_search();
                    }
                }
            }
            self.dirty = true;
            return true;
        }
        let page = ((self.lay.list_h / self.lay.row_h.max(1.0)).floor() as i32 - 1).max(1);
        match k {
            vk::UP => self.move_sel(-1, h),
            vk::DOWN => self.move_sel(1, h),
            vk::PRIOR => self.move_sel(-page, h),
            vk::NEXT => self.move_sel(page, h),
            vk::HOME => self.move_sel(-(self.rows.len() as i32), h),
            vk::END => self.move_sel(self.rows.len() as i32, h),
            vk::RIGHT => {
                if let Some(Row::Node(id)) = self.sel.and_then(|i| self.rows.get(i).copied()) {
                    if self.tree.is_container(id) {
                        if self.tree.nodes[id].expanded {
                            self.move_sel(1, h);
                        } else {
                            self.set_expanded(id, true);
                        }
                    }
                }
            }
            vk::LEFT | vk::BACK => {
                if let Some(Row::Node(id)) = self.sel.and_then(|i| self.rows.get(i).copied()) {
                    if self.tree.is_container(id) && self.tree.nodes[id].expanded {
                        self.set_expanded(id, false);
                    } else if let Some(p) = self.tree.nodes[id].parent {
                        if let Some(i) = self.rows.iter().position(|&r| r == Row::Node(p)) {
                            self.select_row(i, h, false);
                            if k == vk::BACK {
                                self.set_expanded(p, false);
                            }
                        }
                    }
                }
            }
            vk::RETURN if self.swap.is_some() => {
                self.swap = None;
                self.status = "Hot swap kept".into();
            }
            vk::ESCAPE if self.swap.is_some() => self.swap_cancel(h),
            vk::RETURN if self.add_selected_fx(h) => {}
            vk::RETURN if self.load_selected_patch(h) => {}
            vk::RETURN => {
                if let Some(r) = self.sel.and_then(|i| self.rows.get(i).copied()) {
                    match r {
                        Row::Node(id) if self.tree.nodes[id].kind == Kind::Add => {
                            self.add_folder(h)
                        }
                        Row::Node(id) if self.tree.is_container(id) => self.toggle(id),
                        _ => self.insert_selected(h),
                    }
                }
            }
            vk::SPACE => self.toggle_play(h),
            vk::ESCAPE => self.stop(h),
            vk::F5 => self.refresh(),
            0x46 if m.ctrl => {
                self.focus = Focus::Search;
                self.search.select_all();
            }
            0x43 if m.ctrl => {
                if let Some(p) = self.selected_path() {
                    h.set_clipboard(&p.to_string_lossy());
                    self.status = "Path copied".into();
                }
            }
            0x46 => self.toggle_favorite(h),
            0x31..=0x37 => self.toggle_collection((k - 0x30) as u8),
            0x52 => self.random_pick(h, m.shift),
            0x51 => self.swap_toggle(h),
            0x57 => self.toggle_samples_view(h),
            0x54 => {
                self.sync = !self.sync;
                h.save("sync", if self.sync { "1" } else { "0" });
                self.resync(h);
            }
            0x4C => {
                self.looping = !self.looping;
                h.save("loop", if self.looping { "1" } else { "0" });
            }
            _ => return false,
        }
        self.dirty = true;
        true
    }

    /// Relit les dossiers ouverts (F5).
    pub fn refresh(&mut self) {
        let expanded: Vec<PathBuf> = self
            .tree
            .nodes
            .iter()
            .filter(|n| n.expanded && !n.path.as_os_str().is_empty())
            .map(|n| n.path.clone())
            .collect();
        for n in &mut self.tree.nodes {
            if matches!(n.kind, Kind::Dir | Kind::Drive | Kind::Db) {
                n.children = None;
                n.expanded = false;
                n.error = None;
            }
        }
        for p in expanded {
            self.expand_path(&p);
        }
        self.rebuild();
    }

    /// Rouvre un dossier par son chemin (sans changer la selection).
    fn expand_path(&mut self, p: &Path) {
        let ids: Vec<usize> = self.tree.roots.clone();
        for r in ids {
            if self.tree.nodes[r].path == p {
                self.tree.load(r);
                self.tree.nodes[r].expanded = true;
                return;
            }
        }
        if let Some(id) = self.tree.reveal(p) {
            self.tree.load(id);
            self.tree.nodes[id].expanded = true;
        }
    }

    // -----------------------------------------------------------------------
    // La souris
    // -----------------------------------------------------------------------

    /// W : la vue « samples » (une forme d'onde sous chaque fichier).
    pub fn toggle_samples_view(&mut self, h: &mut dyn Host) {
        // Garder la ligne du haut en vue en changeant la hauteur des lignes.
        let top = (self.scroll.pos / self.lay.row_h.max(1.0)).floor();
        self.samples_view = !self.samples_view;
        h.save("samples", if self.samples_view { "1" } else { "0" });
        let (w, hh, sc) = (self.lay.w, self.lay.h, self.scale);
        self.layout(w, hh, sc);
        self.scroll.pos = top * self.lay.row_h;
        self.scroll.clamp();
    }

    /// Sur la couture entre la liste et la forme d'onde (a 4 px pres).
    pub fn over_split(&self, y: f32) -> bool {
        (y - self.lay.wave_y).abs() <= 4.0 * self.scale
    }

    fn in_wave(&self, y: f32) -> bool {
        y >= self.lay.wave_y && y < self.lay.status_y
    }

    fn on_scrollbar(&self, x: f32, y: f32) -> bool {
        self.scroll.needed()
            && x >= self.lay.w - self.lay.scroll_w - 2.0
            && y >= self.lay.list_y
            && y < self.lay.list_y + self.lay.list_h
    }

    /// Le point est-il sur les onglets de la vue ancree ?
    pub fn on_tab(&self, x: f32, y: f32) -> bool {
        let l = self.lay;
        self.dock.at(l.w, l.h, self.scale, x, y).is_some()
    }

    /// Le point est-il sur la croix d'un onglet ?
    pub fn on_tab_close(&self, x: f32, y: f32) -> bool {
        let l = self.lay;
        self.dock.on_close(l.w, l.h, self.scale, x, y).is_some()
    }

    /// Les onglets de la vue ancree (au pied de la vue, sur la ligne
    /// d'etat) : la rangee entiere.
    pub fn tab_rect(&self) -> (f32, f32, f32, f32) {
        let l = self.lay;
        self.dock.bounds(l.w, l.h, self.scale)
    }

    fn in_search(&self, x: f32, y: f32) -> bool {
        y < self.lay.bar_h && x >= self.lay.search_x && x < self.lay.search_x + self.lay.search_w
    }

    /// L'infobulle de ce qui est sous la souris dans la barre (les mots ne
    /// sont pas a l'ecran) : son texte et le rectangle qu'elle explique.
    /// La categorie sous l'abscisse `x` de la rangee.
    pub fn cat_at(&self, x: f32) -> Option<crate::model::Cat> {
        let n = crate::model::Cat::ALL.len() as f32;
        let w = (self.lay.w / n).max(1.0);
        crate::model::Cat::ALL
            .get((x / w).floor().max(0.0) as usize)
            .copied()
    }

    pub fn tip_at(&self, x: f32, y: f32) -> Option<(String, (f32, f32, f32, f32))> {
        let l = self.lay;
        if y >= l.cat_y && y < l.cat_y + l.cat_h {
            let n = crate::model::Cat::ALL.len() as f32;
            let w = l.w / n;
            let c = self.cat_at(x)?;
            let i = crate::model::Cat::ALL.iter().position(|k| *k == c)? as f32;
            return Some((c.name().to_string(), (i * w, l.cat_y, w, l.cat_h)));
        }
        if self.on_tab(x, y) {
            return Some((cp_ui::handle::HANDLE_TIP.into(), self.tab_rect()));
        }
        if y >= l.bar_h {
            return None;
        }
        let b = |bx: f32, w: f32| (bx, 0.0, w, l.bar_h);
        let on = |v: bool| if v { "on" } else { "off" };
        if self.btn_hit(x, y, l.view_x) {
            return Some((
                format!(
                    "Samples view: one waveform per file ({}) \u{2014} W",
                    on(self.samples_view)
                ),
                b(l.view_x, l.btn),
            ));
        }
        if self.btn_hit(x, y, l.sync_x) {
            return Some((
                format!(
                    "Sync to the project tempo, keeping the pitch ({}) \u{2014} T\nThe tempo is read in the file name (\u{201c}120 bpm\u{201d}).",
                    on(self.sync)
                ),
                b(l.sync_x, l.btn),
            ));
        }
        if self.btn_hit_w(x, y, l.loop_x, l.loop_w) {
            return Some((
                format!("Loop ({}) \u{2014} L", on(self.looping)),
                b(l.loop_x, l.loop_w),
            ));
        }
        if self.btn_hit_w(x, y, l.play_x, l.play_w) {
            return Some(("Play / stop \u{2014} Space".into(), b(l.play_x, l.play_w)));
        }
        if self.btn_hit(x, y, l.star_x) {
            return Some(("Favorite \u{2014} F".into(), b(l.star_x, l.btn)));
        }
        if x >= l.vol_x - 4.0 && x < l.vol_x + l.vol_w + 4.0 {
            return Some((
                format!(
                    "Preview volume: {:.0} % (double-click: default)",
                    self.volume * 100.0
                ),
                b(l.vol_x, l.vol_w),
            ));
        }
        if self.in_search(x, y) {
            return Some((
                "Search names and REAPER's media databases \u{2014} Ctrl+F".into(),
                b(l.search_x, l.search_w),
            ));
        }
        None
    }

    fn btn_hit(&self, x: f32, y: f32, bx: f32) -> bool {
        self.btn_hit_w(x, y, bx, self.lay.btn)
    }

    fn btn_hit_w(&self, x: f32, y: f32, bx: f32, w: f32) -> bool {
        y < self.lay.bar_h && x >= bx && x < bx + w
    }

    /// Maj (`fine`) : dix fois plus fin, depuis la valeur d'avant.
    fn set_volume_x(&mut self, x: f32, fine: bool, h: &mut dyn Host) {
        let v = if fine {
            let (x0, v0) = *self.vol_from.get_or_insert((x, self.volume));
            v0 + (x - x0) / self.lay.vol_w * 0.1
        } else {
            self.vol_from = None;
            (x - self.lay.vol_x) / self.lay.vol_w
        };
        self.set_volume(v, h);
    }

    fn set_volume(&mut self, v: f32, h: &mut dyn Host) {
        self.volume = v.clamp(0.0, 1.0);
        if self.voice != 0 {
            h.set_gain(self.voice, self.gain());
        }
        self.dirty = true;
    }

    /// Un evenement. Rend vrai si la vue doit etre redessinee.
    pub fn event(&mut self, h: &mut dyn Host, ev: &Ev) -> bool {
        let r = self.event_inner(h, ev);
        if self.fx_wanted {
            self.fx_wanted = false;
            self.ensure_fx(h);
            self.rebuild();
            return true;
        }
        r
    }

    fn event_inner(&mut self, h: &mut dyn Host, ev: &Ev) -> bool {
        match *ev {
            Ev::Key { vk: k, mods, .. } => return self.key(h, k, mods),
            Ev::Char(c) => {
                if self.focus == Focus::Search && self.search.char(c) == Edit::Changed {
                    self.run_search();
                    self.dirty = true;
                }
            }
            Ev::Wheel { x, y, dx, dy, mods } => {
                if self.in_wave(y) && self.wave.has() {
                    // Rien ne defile en hauteur ici : la molette zoome, seule
                    // comme avec Maj ; Alt va dans le temps, comme partout.
                    if mods.alt || dx != 0.0 {
                        let d = if dx != 0.0 { dx } else { -dy };
                        self.wave.pan_px(d * 60.0 * self.scale);
                    } else {
                        self.wave.zoom(x, dy);
                    }
                } else {
                    self.scroll.pos -= dy * 3.0 * self.lay.row_h;
                    self.scroll.clamp();
                    self.hover = self.row_at(y);
                }
                self.dirty = true;
            }
            Ev::Move { x, y, mods } => {
                let l = self.lay;
                if self.grab == Grab::None && self.dock.track(l.w, l.h, self.scale, x, y) {
                    self.dirty = true;
                }
                if let Grab::Handle { x0, y0 } = self.grab {
                    let far = cp_ui::handle::HANDLE_DRAG_PX * self.scale;
                    if (x - x0).abs() > far || (y - y0).abs() > far {
                        self.grab = Grab::None;
                        h.dock_grab();
                    }
                    return self.take_dirty();
                }
                match self.grab {
                    Grab::Scrollbar => {
                        let track = self.lay.list_h;
                        self.scroll
                            .drag(y - self.lay.list_y, track, 20.0 * self.scale);
                    }
                    Grab::Volume => self.set_volume_x(x, mods.shift, h),
                    Grab::Wave => self.wave.drag_select(x),
                    Grab::Split => {
                        let bottom = self.lay.status_y;
                        self.wave_h_pref = ((bottom - y) / self.scale).clamp(40.0, 2000.0);
                        let (w, hh, sc) = (self.lay.w, self.lay.h, self.scale);
                        self.layout(w, hh, sc);
                    }
                    Grab::WavePan => {
                        if let Some((x0, s0)) = self.wave.pan {
                            self.wave.start = s0;
                            self.wave.pan_px(x0 - x);
                        }
                    }
                    Grab::Handle { .. } => {}
                    Grab::None => {
                        if let Some(p) = &mut self.press {
                            if !p.dragging
                                && ((x - p.x).abs() > 6.0 * self.scale
                                    || (y - p.y).abs() > 6.0 * self.scale)
                            {
                                p.dragging = true;
                                let row = p.row;
                                self.press = None;
                                self.start_drag_out(h, row);
                            }
                        }
                        let hv = self.row_at(y);
                        if hv != self.hover {
                            self.hover = hv;
                            self.dirty = true;
                        }
                        return self.take_dirty();
                    }
                }
                self.dirty = true;
            }
            Ev::Leave => {
                if self.dock.leave() || self.hover.is_some() {
                    self.hover = None;
                    self.dirty = true;
                }
            }
            Ev::Down { x, y, b, dbl, mods } => self.down(h, x, y, b, dbl, mods),
            Ev::Up { x, y, b, .. } => self.up(h, x, y, b),
        }
        self.take_dirty()
    }

    fn down(&mut self, h: &mut dyn Host, x: f32, y: f32, b: Button, dbl: bool, mods: Mods) {
        self.dirty = true;
        let l = self.lay;
        if self.on_tab(x, y) {
            // Les onglets l'emportent, le bouton du milieu compris (il
            // ferme l'onglet au lacher, la forme d'onde ne defile pas).
            match self.dock.down(b, l.w, l.h, self.scale, x, y) {
                Some(cp_ui::handle::Press::Switch(i)) => h.dock_switch(i),
                Some(cp_ui::handle::Press::Grab) => self.grab = Grab::Handle { x0: x, y0: y },
                // Armee : la vue se ferme au lacher sur la meme cible.
                Some(cp_ui::handle::Press::Close(_)) => {}
                None if b == Button::Right => self.window_menu(h, x, y),
                None => {}
            }
            return;
        }
        if self.in_search(x, y) && b == Button::Left {
            self.focus = Focus::Search;
            return;
        }
        if y < self.lay.bar_h {
            self.focus = Focus::List;
            if b == Button::Right {
                self.window_menu(h, x, y);
                return;
            }
            if b != Button::Left {
                return;
            }
            if self.btn_hit(x, y, self.lay.view_x) {
                self.toggle_samples_view(h);
            } else if self.btn_hit(x, y, self.lay.sync_x) {
                self.sync = !self.sync;
                h.save("sync", if self.sync { "1" } else { "0" });
                self.resync(h);
            } else if self.btn_hit_w(x, y, self.lay.loop_x, self.lay.loop_w) {
                self.looping = !self.looping;
                h.save("loop", if self.looping { "1" } else { "0" });
            } else if self.btn_hit_w(x, y, self.lay.play_x, self.lay.play_w) {
                self.toggle_play(h);
            } else if self.btn_hit(x, y, self.lay.star_x) {
                self.toggle_favorite(h);
            } else if x >= self.lay.vol_x - 4.0 && x < self.lay.vol_x + self.lay.vol_w + 4.0 {
                if dbl {
                    self.set_volume(VOLUME, h);
                    h.save("volume", &format!("{:.4}", self.volume));
                    return;
                }
                self.grab = Grab::Volume;
                self.vol_from = None;
                self.set_volume_x(x, mods.shift, h);
            }
            return;
        }
        if y >= self.lay.cat_y && y < self.lay.cat_y + self.lay.cat_h {
            if b == Button::Left {
                if let Some(c) = self.cat_at(x) {
                    self.set_cat(h, c);
                }
            }
            return;
        }
        self.focus = Focus::List;
        if b == Button::Left && self.over_split(y) {
            self.grab = Grab::Split;
            return;
        }
        if self.in_wave(y) {
            if !self.wave.has() {
                return;
            }
            match b {
                // Alt + clic : la section s'en va, la vue reste ou elle est.
                Button::Left if mods.alt => self.wave.sel = None,
                Button::Left if dbl => {
                    self.wave.sel = None;
                    self.wave.fit();
                }
                Button::Left => {
                    self.grab = Grab::Wave;
                    self.wave.begin_select(x);
                }
                Button::Middle => {
                    self.grab = Grab::WavePan;
                    self.wave.pan = Some((x, self.wave.start));
                }
                Button::Right => {
                    let items = [
                        MenuEntry::new(1, "Clear the section", false),
                        MenuEntry::new(2, "Show the whole file", false),
                    ];
                    match h.menu(x, y, &items) {
                        1 => self.wave.sel = None,
                        2 => {
                            self.wave.sel = None;
                            self.wave.fit();
                        }
                        _ => {}
                    }
                }
            }
            return;
        }
        if self.on_scrollbar(x, y) && b == Button::Left {
            let (t0, tl) = self.scroll.thumb(self.lay.list_h, 20.0 * self.scale);
            let ty = y - self.lay.list_y;
            if ty < t0 || ty > t0 + tl {
                // Page vers le clic.
                let dir = if ty < t0 { -1.0 } else { 1.0 };
                self.scroll.pos += dir * self.lay.list_h;
                self.scroll.clamp();
            }
            self.scroll.grab = Some((ty, self.scroll.pos));
            self.grab = Grab::Scrollbar;
            return;
        }
        let row = self.row_at(y);
        match b {
            Button::Left => {
                if let Some(i) = row {
                    let r = self.rows[i];
                    if let Row::Node(id) = r {
                        if self.tree.nodes[id].kind == Kind::Add {
                            self.sel = Some(i);
                            self.add_folder(h);
                            return;
                        }
                        // Le chevron (ou un double-clic) ouvre et ferme.
                        let d = self.tree.nodes[id].depth as f32;
                        let chev_x1 = (8.0 + d * 14.0 + 16.0) * self.scale;
                        if self.tree.is_container(id) && (x < chev_x1 || dbl) {
                            self.sel = Some(i);
                            self.toggle(id);
                            return;
                        }
                    }
                    if dbl {
                        if let Row::Node(id) = r {
                            if self.tree.nodes[id].kind == Kind::Fx {
                                self.sel = Some(i);
                                self.add_selected_fx(h);
                                return;
                            }
                            if self.tree.nodes[id].kind == Kind::Patch {
                                self.sel = Some(i);
                                self.load_selected_patch(h);
                                return;
                            }
                        }
                    }
                    if dbl && self.row_is_file(r) {
                        self.insert_selected(h);
                        return;
                    }
                    self.sel = Some(i);
                    if self.row_is_file(r) {
                        // On montre tout de suite, on joue au relachement.
                        self.stop(h);
                        self.select_file(h, false);
                    }
                    self.press = Some(Press {
                        x,
                        y,
                        row: Some(i),
                        dragging: false,
                    });
                }
            }
            Button::Right => {
                if let Some(i) = row {
                    self.sel = Some(i);
                    self.context_menu(h, x, y, true);
                } else {
                    self.context_menu(h, x, y, false);
                }
            }
            Button::Middle => {}
        }
    }

    fn window_menu(&mut self, h: &mut dyn Host, x: f32, y: f32) {
        let items = h.window_items();
        if items.is_empty() {
            return;
        }
        let id = h.menu(x, y, &items);
        if id >= 1000 {
            h.window_action(id);
        }
    }

    fn up(&mut self, h: &mut dyn Host, x: f32, y: f32, b: Button) {
        self.dirty = true;
        // Une fermeture armee sur les onglets : lachee sur sa cible, la vue
        // se ferme.
        let l = self.lay;
        if self.dock.armed_by(b) {
            if let Some(i) = self.dock.release(b, l.w, l.h, self.scale, x, y) {
                h.dock_close(i);
            }
            return;
        }
        match std::mem::replace(&mut self.grab, Grab::None) {
            Grab::Scrollbar => {
                self.scroll.grab = None;
                return;
            }
            Grab::Volume => {
                h.save("volume", &format!("{:.4}", self.volume));
                return;
            }
            Grab::WavePan => {
                self.wave.pan = None;
                return;
            }
            Grab::Split => {
                h.save("wave_h", &format!("{:.0}", self.wave_h_pref));
                return;
            }
            Grab::Handle { .. } => return,
            Grab::Wave => {
                let click = self.wave.end_select();
                if b == Button::Left {
                    if click {
                        let f = self.wave.snap(x);
                        self.play_wave(h, Some(f));
                    } else {
                        self.play_wave(h, None);
                    }
                }
                return;
            }
            Grab::None => {}
        }
        if let Some(p) = self.press.take() {
            if !p.dragging && b == Button::Left {
                if let Some(i) = p.row {
                    let r = self.rows.get(i).copied();
                    match r {
                        Some(r) if self.row_is_file(r) => self.play_wave_or_load(h),
                        Some(Row::Node(id)) if self.tree.is_container(id) => self.toggle(id),
                        _ => {}
                    }
                }
            }
        }
    }

    /// Le relachement d'un clic sur un fichier : on joue (des que charge).
    fn play_wave_or_load(&mut self, h: &mut dyn Host) {
        let want = self
            .selected_path()
            .map(|p| p.to_string_lossy().into_owned());
        if want.is_some() && want.as_deref() == Some(self.wave.path.as_str()) && self.wave.has() {
            self.play_wave(h, None);
        } else if let Some(p) = &mut self.pending {
            p.2 = true;
        } else {
            self.select_file(h, true);
        }
    }

    fn start_drag_out(&mut self, h: &mut dyn Host, row: Option<usize>) {
        let Some(i) = row else { return };
        let Some(r) = self.rows.get(i).copied() else {
            return;
        };
        if !self.row_is_file(r) {
            return;
        }
        let Some(p) = self.row_path(r).map(|p| p.to_string_lossy().into_owned()) else {
            return;
        };
        let sec = if self.wave.path == p {
            self.wave.sel_seconds()
        } else {
            None
        };
        self.stop(h);
        if !h.drag_out(&p, sec) {
            self.error = Some("this file cannot be dragged (press Enter to insert it)".into());
        }
        self.dirty = true;
    }

    fn context_menu(&mut self, h: &mut dyn Host, x: f32, y: f32, on_row: bool) {
        let r = if on_row {
            self.sel.and_then(|i| self.rows.get(i).copied())
        } else {
            None
        };
        let path = r.and_then(|r| self.row_path(r)).map(Path::to_path_buf);
        let fav = path.as_ref().is_some_and(|p| self.is_favorite(p));
        let node = match r {
            Some(Row::Node(id)) => Some(id),
            _ => None,
        };
        let user = node.is_some_and(|id| self.tree.nodes[id].user);
        let folder = node.is_some_and(|id| {
            matches!(self.tree.nodes[id].kind, Kind::Dir | Kind::Drive | Kind::Db)
                && !self.tree.nodes[id].user
                && Some(id) != self.tree.recordings
        });
        let mut items = Vec::new();
        if r.is_some_and(|r| self.row_is_file(r)) {
            items.push(MenuEntry::new(1, "Insert into project\tEnter", false));
            items.push(MenuEntry::new(2, "Play\tSpace", false));
            items.push(MenuEntry::sep());
        }
        if path.is_some() {
            items.push(MenuEntry::new(3, "Favorite\tF", fav));
            items.push(MenuEntry::new(4, "Copy path\tCtrl+C", false));
            items.push(MenuEntry::new(6, "Show in Explorer", false));
            items.push(MenuEntry::sep());
        }
        if folder {
            items.push(MenuEntry::new(7, "Add to my folders", false));
        }
        if user {
            items.push(MenuEntry::new(9, "Move up", false));
            items.push(MenuEntry::new(10, "Move down", false));
            items.push(MenuEntry::new(8, "Remove from my folders", false));
        }
        if folder || user {
            items.push(MenuEntry::sep());
        }
        items.push(MenuEntry::new(11, "Add folder…", false));
        items.push(MenuEntry::new(
            12,
            "Import REAPER Media Explorer shortcuts",
            false,
        ));
        items.push(MenuEntry::sep());
        items.push(MenuEntry::new(5, "Refresh\tF5", false));
        let win = h.window_items();
        if !win.is_empty() {
            items.push(MenuEntry::sep());
            items.extend(win);
        }
        match h.menu(x, y, &items) {
            id if id >= 1000 => h.window_action(id),
            1 => self.insert_selected(h),
            2 => {
                self.stop(h);
                self.select_file(h, true);
            }
            3 => self.toggle_favorite(h),
            4 => {
                if let Some(p) = path {
                    h.set_clipboard(&p.to_string_lossy());
                }
            }
            5 => self.refresh(),
            6 => {
                if let Some(p) = path {
                    h.show_in_explorer(&p);
                }
            }
            7 => {
                if let Some(p) = path {
                    self.add_place(
                        h,
                        Place {
                            path: p,
                            title: None,
                        },
                    );
                }
            }
            8 => {
                if let Some(id) = node {
                    self.tree.remove_place(id);
                    self.save_places(h);
                    self.db = None;
                    self.rebuild();
                }
            }
            m @ (9 | 10) => {
                if let Some(id) = node {
                    self.tree.move_place(id, if m == 9 { -1 } else { 1 });
                    self.save_places(h);
                    self.rebuild();
                }
            }
            11 => self.add_folder(h),
            12 => self.import_reaper_shortcuts(h),
            _ => {}
        }
        self.dirty = true;
    }

    // -----------------------------------------------------------------------
    // L'etat entre deux generations du module
    // -----------------------------------------------------------------------

    /// Ce qu'il faut pour retrouver la vue apres un rechargement.
    pub fn save_state(&self) -> String {
        let mut s = String::new();
        for n in &self.tree.nodes {
            if n.expanded && !n.path.as_os_str().is_empty() {
                s += &format!("open\t{}\n", n.path.to_string_lossy());
            }
        }
        if self.tree.nodes[self.tree.favorites].expanded {
            s += "open_favorites\t1\n";
        }
        if let Some(r) = self.tree.recordings {
            if !self.tree.nodes[r].expanded {
                s += "rec_closed\t1\n";
            }
        }
        if let Some(p) = self.selected_path() {
            s += &format!("sel\t{}\n", p.to_string_lossy());
        }
        // Une ligne sans chemin (un titre de section) : son rang.
        if let Some(i) = self.sel {
            s += &format!("selrow\t{i}\n");
        }
        s += &format!("scroll\t{}\n", self.scroll.pos);
        s += &format!("search\t{}\n", self.search.text);
        s
    }

    pub fn restore_state(&mut self, s: &str) {
        let mut sel = None;
        let mut selrow: Option<usize> = None;
        let mut scroll = 0.0;
        for line in s.lines() {
            let Some((k, v)) = line.split_once('\t') else {
                continue;
            };
            match k {
                "open" => self.expand_path(Path::new(v)),
                "open_favorites" => {
                    let f = self.tree.favorites;
                    self.tree.nodes[f].expanded = true;
                }
                "rec_closed" => {
                    if let Some(r) = self.tree.recordings {
                        self.tree.nodes[r].expanded = false;
                    }
                }
                "sel" => sel = Some(PathBuf::from(v)),
                "selrow" => selrow = v.parse().ok(),
                "scroll" => scroll = v.parse().unwrap_or(0.0),
                "search" => self.search.set(v),
                _ => {}
            }
        }
        if self.searching() {
            self.run_search();
        }
        self.rebuild();
        self.sel = match sel {
            Some(p) => self
                .rows
                .iter()
                .position(|&r| self.row_path(r) == Some(p.as_path())),
            None => None,
        }
        .or(selrow.filter(|&i| i < self.rows.len()));
        self.scroll.pos = scroll;
        self.scroll.clamp();
    }

    /// Lache tout ce qui est tenu dans le moteur (avant un rechargement ou a la
    /// fermeture).
    pub fn release_all(&mut self, h: &mut dyn Host) {
        self.stop(h);
        for c in self.cache.drain(..) {
            h.release(c.clip);
        }
        self.wave.clear();
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        // Le fil de la base finit seul (lecture de fichiers) : on l'attend
        // pour qu'aucun fil ne survive au module.
        if let Some(j) = self.db_job.take() {
            let _ = j.join();
        }
    }
}

#[cfg(test)]
mod tests;
