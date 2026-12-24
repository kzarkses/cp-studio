//! PATCH : toute la WorkStation en graphe (la maquette `Patch.dc.html`,
//! validee par Cedric le 2026-12-21). « Une autre vue complete de la
//! WorkStation, pas seulement de la Source : les memes objets, dessines
//! autrement. »
//!
//! Aucun objet nouveau : les noeuds sont ceux de la piste (l'entree MIDI, le
//! clavier, le sequenceur, les notes, la Source, chaque effet, la sortie,
//! chaque modulateur, le pad, les macros, ROLL) ; chaque cable de modulation
//! est un lien du modele (`PState::srcs`), chaque cable du pad un axe suivi
//! (`PState::x / y`), chaque trait de ROLL un parametre qu'il tire. Chaque
//! geste passe par les `Act` de toujours : un lien pose ici est celui que
//! montrent les panneaux, et l'inverse.
//!
//! Les unites du champ sont les pixels de la maquette a 100 % ; la camera
//! ([`Cam`]) les pose a l'ecran (le zoom, le defilement, l'echelle).

use std::collections::BTreeMap;

use cp_fxc::model::{PState, split_pkey};
use cp_fxc::mods::Cat;
use cp_fxc::slots::{Band, band_of, bridge, long_label, shapes};
use cp_gfx::{Color, rgb};
use cp_ui::pop::{FindItem, Out, Pop};
use cp_ui::{Button, Mods, TextField, Theme, Tokens, vk};

use crate::build::{F, src_color_tk};
use crate::{Act, Ctl, Data, Drag, R, View};

/// La zone du champ (ce qu'elle coupe ; elle ne defile pas).
pub const FIELD: u8 = 6;
/// La palette (elle defile).
pub const PALETTE: u8 = 7;
/// L'inspecteur (son contenu propre defile : la carte d'un effet, un
/// modulateur, les liens).
pub const INSPECT: u8 = 8;
/// Le nombre de zones de la vue.
pub const ZONES: usize = 10;

/// Le popover d'un choix de parametre (« + param », un lacher sur un noeud).
pub const POP_PATCH: u32 = 0x5041_7401;

/// Le bleu du MIDI (la maquette : les cables et les ports de notes).
pub fn midi_blue() -> Color {
    rgb(0x5b, 0xb8, 0xe8)
}

/// La hauteur de la bande de titre d'un noeud.
pub const HEAD: f32 = 22.0;
/// Le haut de la ligne de la chaine (la maquette : 232).
pub const FLOW_Y: f32 = 232.0;
/// Le rayon du dernier virage d'un cable dans son couloir.
const RT: f32 = 6.0;
/// Le zoom, borne.
pub const ZOOM_MIN: f32 = 0.35;
pub const ZOOM_MAX: f32 = 2.0;
/// Les pistes dont la vue garde les places et les parametres montres.
pub const TRACKS_MAX: usize = 64;

/// Les trois rangees du graphe : les modulateurs au-dessus, la chaine, les
/// controles dessous.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    Top,
    Flow,
    Bottom,
}

/// Un effet maison (« FX Constellation ») dont le noeud dessine la reponse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum House {
    Filter,
    Eq3,
    /// Un effet maison sans dessin encore : ses rangees, comme un effet
    /// tiers.
    Other,
}

/// Ce qu'est un noeud : un objet de la piste.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Midi,
    Keys,
    Seq,
    Notes,
    Source,
    Fx {
        guid: String,
        house: Option<House>,
        format: String,
        enabled: bool,
    },
    Out,
    /// Un modulateur de la piste (sa source) ou un global sans copie ici
    /// (`slot` absent : un clic l'y pose).
    Mod {
        slot: Option<i32>,
        id: u32,
    },
    Pad,
    Macros,
    Roll,
}

/// Ce que porte un port.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PortKind {
    NotesIn,
    NotesOut,
    AudioIn,
    AudioOut,
    /// La sortie d'une source (son numero : un LFO, SEQ A, NOTE, une macro,
    /// X / Y du pad).
    Out(i32),
    /// La sortie de ROLL (ses traits).
    Roll,
    /// L'entree d'un parametre (sa cle).
    Param,
}

impl PortKind {
    /// Une sortie de source, d'ou l'on tire un lien.
    pub fn slot(self) -> Option<i32> {
        match self {
            PortKind::Out(s) => Some(s),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Port {
    pub kind: PortKind,
    /// Le parametre (cle du modele) d'une entree ; vide sinon.
    pub key: String,
    pub name: String,
    /// Sa place dans le noeud (unites du champ).
    pub x: f32,
    pub y: f32,
}

/// Une rangee de parametre d'un noeud (son port a gauche).
#[derive(Clone, Debug, PartialEq)]
pub struct ParamLine {
    pub key: String,
    pub name: String,
    /// La bande de la Source (« OSC A », « FILTER »), vide ailleurs.
    pub prefix: String,
    /// Suivi par le pad : 0 X, 1 Y.
    pub pad: Option<u8>,
    pub rolled: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub id: String,
    pub kind: Kind,
    pub row: Row,
    pub title: String,
    pub sub: String,
    /// Le titre en capitales espacees (MIDI IN, SOURCE, PAD...).
    pub caps: bool,
    pub dot: Color,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub ports: Vec<Port>,
    pub lines: Vec<ParamLine>,
    /// Le haut des rangees de parametres (relatif).
    pub lines_y: f32,
    /// La hauteur d'une rangee.
    pub line_h: f32,
    /// « + param » : montrer un parametre de plus.
    pub expose: bool,
}

impl Node {
    pub fn port_at(&self, i: usize) -> (f32, f32) {
        let p = &self.ports[i];
        (self.x + p.x, self.y + p.y)
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    /// Le port d'une sortie de source.
    pub fn out_port(&self, slot: i32) -> Option<usize> {
        self.ports
            .iter()
            .position(|p| p.kind == PortKind::Out(slot))
    }
    pub fn param_port(&self, key: &str) -> Option<usize> {
        self.ports
            .iter()
            .position(|p| p.kind == PortKind::Param && p.key == key)
    }
    pub fn modulator_slot(&self) -> Option<i32> {
        match self.kind {
            Kind::Mod { slot, .. } => slot,
            _ => None,
        }
    }
}

/// Ce qu'est un cable.
#[derive(Clone, Debug, PartialEq)]
pub enum CKind {
    Midi,
    Audio,
    /// Un lien de modulation : le parametre, sa source, son rang.
    Mod {
        key: String,
        slot: i32,
        index: usize,
    },
    /// Un axe du pad suivi : 0 X, 1 Y.
    Pad {
        key: String,
        axis: u8,
    },
    Roll {
        key: String,
    },
}

impl CKind {
    /// La profondeur se regle (une poignee au milieu).
    pub fn has_depth(&self) -> bool {
        matches!(self, CKind::Mod { .. } | CKind::Pad { .. })
    }
    /// Le parametre au bout.
    pub fn key(&self) -> Option<&str> {
        match self {
            CKind::Mod { key, .. } | CKind::Pad { key, .. } | CKind::Roll { key } => Some(key),
            _ => None,
        }
    }
    /// Le controle de la profondeur (le chemin de toujours, `LinkDepth`).
    pub fn depth_ctl(&self) -> Option<Ctl> {
        match self {
            CKind::Mod { key, index, .. } => Some(Ctl::LinkDepth(key.clone(), *index)),
            CKind::Pad { key, .. } => Some(Ctl::LinkDepth(key.clone(), 0)),
            _ => None,
        }
    }
    /// Le geste de toujours qui le retire (Suppr).
    pub fn remove_ctl(&self) -> Option<Ctl> {
        match self {
            CKind::Mod { key, index, .. } => Some(Ctl::LinkRemove(key.clone(), *index)),
            CKind::Pad { key, axis } => Some(Ctl::Chip(key.clone(), *axis)),
            _ => None,
        }
    }
}

/// Le coin ou se pose la valeur d'une poignee.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quad {
    UpRight,
    UpLeft,
    DownLeft,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Cable {
    pub id: String,
    pub kind: CKind,
    /// (noeud, port) de depart et d'arrivee.
    pub from: (usize, usize),
    pub to: (usize, usize),
    pub color: Color,
    /// La profondeur signee (-1..1) d'un lien ou du pad.
    pub depth: f64,
    /// Contourne (le lien joue 0).
    pub off: bool,
    /// Son trace (unites du champ) : des points, la poignee, le coin de sa
    /// valeur.
    pub pts: Vec<(f32, f32)>,
    pub handle: (f32, f32),
    pub quad: Quad,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Graph {
    pub nodes: Vec<Node>,
    pub cables: Vec<Cable>,
}

impl Graph {
    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }
    pub fn index(&self, id: &str) -> Option<usize> {
        self.nodes.iter().position(|n| n.id == id)
    }
    pub fn cable(&self, id: &str) -> Option<&Cable> {
        self.cables.iter().find(|c| c.id == id)
    }
    /// La boite de tous les noeuds (unites du champ).
    pub fn bounds(&self) -> Option<R> {
        let mut it = self.nodes.iter();
        let n = it.next()?;
        let (mut x0, mut y0, mut x1, mut y1) = (n.x, n.y, n.right(), n.bottom());
        for n in it {
            x0 = x0.min(n.x);
            y0 = y0.min(n.y);
            x1 = x1.max(n.right());
            y1 = y1.max(n.bottom());
        }
        Some(R::new(x0, y0, x1 - x0, y1 - y0))
    }
}

/// La camera : les unites du champ a l'ecran.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cam {
    /// Le rectangle du champ a l'ecran.
    pub field: R,
    /// Le point du champ au coin haut gauche.
    pub pan: (f32, f32),
    /// Pixels d'ecran par unite (le zoom fois l'echelle).
    pub k: f32,
}

impl Cam {
    pub fn sx(&self, wx: f32) -> f32 {
        self.field.x + (wx - self.pan.0) * self.k
    }
    pub fn sy(&self, wy: f32) -> f32 {
        self.field.y + (wy - self.pan.1) * self.k
    }
    pub fn pt(&self, p: (f32, f32)) -> (f32, f32) {
        (self.sx(p.0), self.sy(p.1))
    }
    pub fn rect(&self, x: f32, y: f32, w: f32, h: f32) -> R {
        R::new(self.sx(x), self.sy(y), w * self.k, h * self.k)
    }
    /// Le point du champ sous un point de l'ecran.
    pub fn world(&self, x: f32, y: f32) -> (f32, f32) {
        let k = self.k.max(1e-3);
        (
            self.pan.0 + (x - self.field.x) / k,
            self.pan.1 + (y - self.field.y) / k,
        )
    }
}

/// Ce qui est choisi.
#[derive(Clone, Debug, PartialEq)]
pub enum Sel {
    Node(String),
    Cable(String),
}

/// Le choix d'un parametre en attente (le popover ouvert).
#[derive(Clone, Debug, PartialEq)]
pub enum Pick {
    /// Montrer ce parametre dans son noeud.
    Expose(Vec<String>),
    /// Le relier a cette source.
    Link(i32, Vec<String>),
}

/// Une liste de parametres demandee.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Want {
    /// « + param » : un parametre de plus dans le noeud.
    Expose,
    /// Un lien lache sur le noeud : a quel parametre.
    Link(i32),
}

/// Ce que cadrer veut dire.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Frame {
    /// A l'arrivee d'une piste : tout le graphe, sans grossir au-dela de
    /// 100 %.
    Arrive,
    /// Le bouton : tout le graphe.
    Fit,
}

/// Un point (ecran ou champ).
pub type Pt = (f32, f32);
/// Les places tirees a la main d'une piste : (noeud, x, y).
pub type Places = Vec<(String, f32, f32)>;

/// L'etat de PATCH (la vue seule : rien du modele).
#[derive(Clone, Debug)]
pub struct Patch {
    /// PATCH montre (sinon PANELS).
    pub on: bool,
    pub zoom: f32,
    /// Le point du champ au coin haut gauche.
    pub pan: (f32, f32),
    pub sel: Option<Sel>,
    /// Les places tirees a la main, par piste (GUID) : (noeud, x, y).
    pub pos: Vec<(String, Places)>,
    /// Les parametres montres en plus, par piste (cles du modele).
    pub exposed: Vec<(String, Vec<String>)>,
    /// La piste montree (la cle des deux listes).
    pub track: String,
    pub frame: Option<Frame>,
    /// La recherche de la palette, et si elle a le clavier.
    pub find: TextField,
    pub find_focus: bool,
    /// Les familles de la palette repliees (un bit chacune).
    pub shut: u16,
    pub pick: Option<Pick>,
    /// Le lien qu'on tire : sa source, d'ou (ecran), ou est la souris.
    pub link: Option<(i32, Pt, Pt)>,
    /// Une liste de parametres a ouvrir a l'image suivante (elle a besoin
    /// des donnees) : quoi, sur quel noeud, ou.
    pub want: Option<(Want, String, f32, f32)>,
    /// Le graphe, la camera, la palette et l'inspecteur de la derniere image.
    pub graph: Graph,
    pub pal: Vec<crate::patch_build::PalFam>,
    pub cam: Cam,
    /// Les effets internes de la piste (un lacher sur l'un de leurs
    /// reglages passe par son bouton de toujours).
    pub guids: crate::Guids,
    pub palette: R,
    pub inspector: R,
}

impl Default for Patch {
    fn default() -> Patch {
        Patch {
            on: false,
            zoom: 1.0,
            pan: (0.0, 0.0),
            sel: None,
            pos: Vec::new(),
            exposed: Vec::new(),
            track: String::new(),
            frame: Some(Frame::Arrive),
            find: TextField::default(),
            find_focus: false,
            shut: 0,
            pick: None,
            link: None,
            want: None,
            graph: Graph::default(),
            pal: Vec::new(),
            cam: Cam::default(),
            guids: crate::Guids::default(),
            palette: R::default(),
            inspector: R::default(),
        }
    }
}

/// Une liste par piste, la plus recente a la fin, bornee.
fn per_track<'a, T>(list: &'a mut Vec<(String, Vec<T>)>, track: &str) -> &'a mut Vec<T> {
    if let Some(i) = list.iter().position(|(t, _)| t == track) {
        let e = list.remove(i);
        list.push(e);
    } else {
        list.push((track.to_string(), Vec::new()));
        if list.len() > TRACKS_MAX {
            list.remove(0);
        }
    }
    &mut list.last_mut().expect("posee").1
}

impl Patch {
    /// Les places tirees a la main de la piste montree.
    pub fn positions(&self) -> &[(String, f32, f32)] {
        self.pos
            .iter()
            .find(|(t, _)| *t == self.track)
            .map_or(&[], |(_, v)| v.as_slice())
    }
    pub fn exposed_keys(&self) -> &[String] {
        self.exposed
            .iter()
            .find(|(t, _)| *t == self.track)
            .map_or(&[], |(_, v)| v.as_slice())
    }
    /// Pose un noeud a cette place (la piste montree).
    pub fn place(&mut self, id: &str, x: f32, y: f32) {
        let t = self.track.clone();
        let v = per_track(&mut self.pos, &t);
        v.retain(|(n, ..)| n != id);
        v.push((id.to_string(), x, y));
    }
    /// Montre un parametre de plus (la piste montree).
    pub fn expose(&mut self, key: &str) {
        let t = self.track.clone();
        let v = per_track(&mut self.exposed, &t);
        if !v.iter().any(|k| k == key) {
            v.push(key.to_string());
        }
    }
    /// Retire ce que PATCH retient d'une piste (ses places tirees, ses
    /// parametres montres) : Init l'oublie, Ctrl+Z le rend
    /// ([`Patch::give_track`]). Le graphe se recadre.
    pub fn take_track(&mut self, track: &str) -> (Option<Places>, Option<Vec<String>>) {
        fn take<T>(list: &mut Vec<(String, Vec<T>)>, track: &str) -> Option<Vec<T>> {
            let i = list.iter().position(|(t, _)| t == track)?;
            Some(list.remove(i).1)
        }
        let out = (take(&mut self.pos, track), take(&mut self.exposed, track));
        if track == self.track {
            self.sel = None;
            self.frame = Some(Frame::Arrive);
        }
        out
    }

    /// Rend ce que [`Patch::take_track`] avait retire (a la place de ce que
    /// la piste a depuis).
    pub fn give_track(&mut self, track: &str, pos: Option<Places>, exposed: Option<Vec<String>>) {
        if let Some(v) = pos.filter(|v| !v.is_empty()) {
            *per_track(&mut self.pos, track) = v;
        }
        if let Some(v) = exposed.filter(|v| !v.is_empty()) {
            *per_track(&mut self.exposed, track) = v;
        }
        if track == self.track {
            self.frame = Some(Frame::Arrive);
        }
    }

    /// Oublie les places tirees de la piste montree (« re-arrange »).
    pub fn rearrange(&mut self) {
        let t = self.track.clone();
        self.pos.retain(|(k, _)| *k != t);
        self.frame = Some(Frame::Fit);
    }
    pub fn sel_node(&self) -> Option<&str> {
        match &self.sel {
            Some(Sel::Node(n)) => Some(n),
            _ => None,
        }
    }
    pub fn sel_cable(&self) -> Option<&str> {
        match &self.sel {
            Some(Sel::Cable(c)) => Some(c),
            _ => None,
        }
    }
}

/// Une largeur de texte en unites du champ.
fn tw(tk: &Tokens, role: F, s: &str) -> f32 {
    tk.text_w(role, s) / tk.scale.max(0.1)
}

/// Le titre d'un effet maison : sans « CP - ».
pub fn house_title(name: &str) -> &str {
    name.strip_prefix("CP - ").unwrap_or(name)
}

fn house_of(name: &str) -> House {
    // Par le catalogue (« Comb Filter » n'est pas le filtre).
    match cp_fxc::house::Kind::of_name(name) {
        Some(cp_fxc::house::Kind::Filter) => House::Filter,
        Some(cp_fxc::house::Kind::Eq3) => House::Eq3,
        _ => House::Other,
    }
}

/// Le type d'un filtre maison d'apres son curseur de morphing (0..1 : LP,
/// BP, HP, Notch).
pub fn filter_type_name(morph: f64) -> &'static str {
    match (morph.clamp(0.0, 1.0) * 3.0).round() as u8 {
        0 => "LP",
        1 => "BP",
        2 => "HP",
        _ => "Notch",
    }
}

/// Le noeud d'un parametre (cle du modele), d'apres le GUID de son effet.
pub fn owner(d: &Data, key: &str) -> Option<String> {
    let (g, p) = split_pkey(key)?;
    if d.fx.iter().any(|f| f.guid == g) {
        return Some(format!("fx:{g}"));
    }
    let is = |o: &Option<String>| o.as_deref() == Some(g);
    if is(&d.guids.source) {
        return Some("src".into());
    }
    if is(&d.guids.seq) {
        return Some("seq".into());
    }
    if is(&d.guids.shapes) {
        // Un reglage d'une forme : le noeud de la forme.
        let (s, _) = shapes::field_of(p)?;
        return Some(format!("mod:{}", shapes::code(s + 1)));
    }
    if is(&d.guids.bridge) && (bridge::MACRO_IN..bridge::MACRO_IN + 8).contains(&p) {
        return Some("mac".into());
    }
    None
}

/// Le nom d'un parametre : celui de sa rangee, sinon celui de CP Source,
/// sinon son rang.
pub fn param_name(d: &Data, key: &str) -> String {
    let Some((g, p)) = split_pkey(key) else {
        return key.to_string();
    };
    // Sa rangee d'abord (par le GUID : un effet peut en avoir des milliers).
    if let Some(n) = d
        .named_rows()
        .find(|f| f.guid == g)
        .and_then(|f| f.params.iter().find(|q| q.index == p))
    {
        return n.name.clone();
    }
    if d.guids.source.as_deref() == Some(g) {
        if let Some((n, _)) = cp_source::PARAMS.get(p) {
            return n.to_string();
        }
    }
    format!("Param {}", p + 1)
}

/// La bande de la Source d'un reglage (la tete de sa rangee) et son nom
/// court.
fn source_line(name: &str, p: usize) -> (String, String) {
    use cp_source::p as sp;
    let layer = cp_source::gen_of(p)
        .map(|(l, _)| l)
        .or_else(|| cp_source::x_of(p).map(|(l, _)| l));
    if let Some(l) = layer {
        let short = name
            .strip_prefix(["A ", "B ", "C "][l.min(2)])
            .unwrap_or(name);
        return (
            format!("OSC {}", ["A", "B", "C"][l.min(2)]),
            short.to_string(),
        );
    }
    let band = if [
        sp::CUTOFF,
        sp::RESO,
        sp::DRIVE,
        sp::ENV,
        sp::KEY_TRACK,
        sp::VEL_CUTOFF,
        sp::FILTER_TYPE,
    ]
    .contains(&p)
    {
        "FILTER"
    } else if cp_source::AMP_ENV.contains(&p) || [sp::CLICK, sp::LEVEL].contains(&p) {
        "AMP"
    } else {
        "PLAY"
    };
    (band.to_string(), name.to_string())
}

/// Un parametre que ROLL tire : suivi, sur un effet de l'utilisateur dont le
/// de est allume.
pub fn rolled(d: &Data, key: &str, ps: &PState) -> bool {
    ps.sel && split_pkey(key).is_some_and(|(g, _)| d.fx.iter().any(|f| f.guid == g && !f.detached))
}

/// Un parametre qui a un port : module, suivi par le pad, ou tire par ROLL.
pub fn worthy(d: &Data, key: &str, ps: &PState) -> bool {
    ps.sel && (!ps.srcs.is_empty() || ps.x || ps.y || rolled(d, key, ps))
}

/// Le noeud qui emet une source (son id) : un modulateur, le sequenceur, les
/// notes, les macros, le pad.
fn emitter(slot: i32) -> Option<String> {
    match band_of(slot)? {
        Band::Lfo(_) | Band::Global(_) | Band::Env(_) | Band::Shape(_) => {
            Some(format!("mod:{slot}"))
        }
        Band::Macro(_) => Some("mac".into()),
        Band::Seq(_) => Some("seq".into()),
        Band::Note(_) => Some("notes".into()),
        Band::PadX | Band::PadY => Some("pad".into()),
        Band::Pad => None,
    }
}

/// Le nombre de macros montrees : quatre, ou jusqu'a la derniere nommee ou
/// reliee.
fn macro_count(d: &Data) -> usize {
    let mut n = 4;
    for k in 1..=8usize {
        let slot = 210 + k as i32;
        let named = !d.t.macro_names[k - 1].is_empty();
        if named || d.t.dest_count(slot) > 0 {
            n = n.max(k);
        }
    }
    n
}

/// Construit le graphe de la piste (les places automatiques, puis celles
/// tirees a la main ; les traces des cables).
pub(crate) fn graph(d: &Data, v: &View, tk: &Tokens) -> Graph {
    let c = tk.c;
    let mut nodes: Vec<Node> = Vec::new();
    // Les parametres qui ont un port, par noeud.
    let mut lines: BTreeMap<String, Vec<(usize, String)>> = BTreeMap::new();
    let mut add_line = |key: &str| {
        if let (Some(n), Some((_, p))) = (owner(d, key), split_pkey(key)) {
            let l = lines.entry(n).or_default();
            if !l.iter().any(|(_, k)| k == key) {
                l.push((p, key.to_string()));
            }
        }
    };
    for (k, ps) in &d.t.params {
        if worthy(d, k, ps) {
            add_line(k);
        }
    }
    for k in v.patch.exposed_keys() {
        add_line(k);
    }
    for l in lines.values_mut() {
        l.sort();
    }
    let line_of = |key: &str| -> ParamLine {
        let ps = d.t.params.get(key);
        let name = param_name(d, key);
        let (prefix, name) = match split_pkey(key) {
            Some((g, p)) if d.guids.source.as_deref() == Some(g) => source_line(&name, p),
            _ => (String::new(), name),
        };
        ParamLine {
            key: key.to_string(),
            name,
            prefix,
            pad: ps
                .filter(|p| p.pad_drives())
                .map(|p| if p.x { 0 } else { 1 }),
            rolled: ps.is_some_and(|p| rolled(d, key, p)),
        }
    };
    let rows_for = |id: &str| -> Vec<ParamLine> {
        lines
            .get(id)
            .map(|l| l.iter().map(|(_, k)| line_of(k)).collect())
            .unwrap_or_default()
    };
    // Une rangee de parametre : son port a gauche, au milieu de la rangee.
    let param_ports = |ls: &[ParamLine], y0: f32, lh: f32| -> Vec<Port> {
        ls.iter()
            .enumerate()
            .map(|(i, l)| Port {
                kind: PortKind::Param,
                key: l.key.clone(),
                name: if l.prefix.is_empty() {
                    l.name.clone()
                } else {
                    format!("{} {}", l.prefix, l.name)
                },
                x: 0.0,
                y: y0 + lh * i as f32 + lh / 2.0,
            })
            .collect()
    };
    let port = |kind: PortKind, name: &str, x: f32, y: f32| Port {
        kind,
        key: String::new(),
        name: name.to_string(),
        x,
        y,
    };
    let caps_node =
        |id: &str, kind: Kind, row: Row, title: &str, dot: Color, w: f32, h: f32| Node {
            id: id.to_string(),
            kind,
            row,
            title: title.to_string(),
            sub: String::new(),
            caps: true,
            dot,
            x: 0.0,
            y: 0.0,
            w,
            h,
            ports: Vec::new(),
            lines: Vec::new(),
            lines_y: 0.0,
            line_h: 18.0,
            expose: false,
        };
    // Les rangees d'un noeud au corps fixe (le sequenceur, un modulateur,
    // les macros) : sous son corps, 18 chacune.
    let with_lines = |mut n: Node, ls: Vec<ParamLine>| {
        if !ls.is_empty() {
            n.lines_y = n.h - 2.0;
            n.ports.extend(param_ports(&ls, n.lines_y, 18.0));
            n.h += 18.0 * ls.len() as f32 + 2.0;
            n.lines = ls;
        }
        n
    };
    // ---- La chaine.
    let blue = midi_blue();
    let mut m = caps_node("midi", Kind::Midi, Row::Flow, "MIDI IN", blue, 88.0, 50.0);
    m.ports.push(port(PortKind::NotesOut, "Notes", 88.0, 12.0));
    nodes.push(m);
    if d.guids.keys.is_some() {
        let mut k = caps_node("keys", Kind::Keys, Row::Flow, "KEYS", blue, 88.0, 50.0);
        k.ports.push(port(PortKind::NotesIn, "Notes", 0.0, 12.0));
        k.ports.push(port(PortKind::NotesOut, "Notes", 88.0, 12.0));
        nodes.push(k);
    }
    if d.seq.is_some() {
        let mut s = caps_node("seq", Kind::Seq, Row::Flow, "SEQUENCER", blue, 124.0, 96.0);
        s.ports.push(port(PortKind::NotesIn, "Notes", 0.0, 12.0));
        s.ports.push(port(PortKind::NotesOut, "Notes", 124.0, 12.0));
        s.ports.push(port(PortKind::Out(221), "SEQ A", 124.0, 69.0));
        s.ports.push(port(PortKind::Out(222), "SEQ B", 124.0, 85.0));
        nodes.push(with_lines(s, rows_for("seq")));
    }
    let has_notes = d.guids.notes.is_some()
        || d.mods
            .iter()
            .any(|m| m.slot.is_some_and(|s| Cat::of(s) == Some(Cat::Note)));
    if has_notes {
        let pink = src_color_tk(tk, 231);
        let mut n = caps_node("notes", Kind::Notes, Row::Flow, "NOTES", pink, 88.0, 94.0);
        n.ports.push(port(PortKind::NotesIn, "Notes", 0.0, 12.0));
        n.ports.push(port(PortKind::NotesOut, "Notes", 88.0, 12.0));
        for (i, nm) in cp_fxc::mods::NOTE_NAMES.iter().enumerate() {
            n.ports.push(port(
                PortKind::Out(231 + i as i32),
                nm,
                88.0,
                35.0 + 16.0 * i as f32,
            ));
        }
        nodes.push(n);
    }
    // La Source : un resume de ses bandes, ses rangees, « + param », le rappel
    // du double-clic.
    {
        let bands = crate::source::summary(d).len() as f32;
        let ls = rows_for("src");
        let mut s = caps_node(
            "src",
            Kind::Source,
            Row::Flow,
            "SOURCE",
            c.accent,
            172.0,
            0.0,
        );
        s.line_h = 16.0;
        s.lines_y = HEAD + 4.0 + 20.0 * bands - 2.0 + 4.0 + 2.0;
        s.ports.push(port(PortKind::NotesIn, "Notes", 0.0, 12.0));
        s.ports.push(port(PortKind::AudioOut, "Audio", 172.0, 12.0));
        s.ports.extend(param_ports(&ls, s.lines_y, 16.0));
        s.h = s.lines_y + 16.0 * ls.len() as f32 + 16.0 + 2.0 + 16.0 + 4.0;
        s.lines = ls;
        s.expose = true;
        if d.source.is_none() {
            s.sub = "off".into();
        }
        nodes.push(s);
    }
    for f in d.fx {
        let house = f.house.then(|| house_of(&f.name));
        let ls = rows_for(&format!("fx:{}", f.guid));
        let title = if f.house {
            house_title(&f.name).to_string()
        } else {
            f.name.clone()
        };
        let sub = match house {
            Some(House::Filter) => f
                .params
                .iter()
                .find(|p| p.index == 2)
                .map_or("", |p| filter_type_name(p.live))
                .to_string(),
            Some(House::Eq3) => "3 bands".into(),
            Some(House::Other) => String::new(),
            None => f.format.clone(),
        };
        let draws = matches!(house, Some(House::Filter | House::Eq3));
        let names = ls
            .iter()
            .map(|l| tw(tk, F::Label, &l.name) + 69.0)
            .fold(0.0f32, f32::max);
        let head = tw(tk, F::LabelBold, &title) + tw(tk, F::Small, &sub) + 44.0;
        let w = if draws {
            152.0
        } else {
            names.max(head).clamp(112.0, 200.0).round()
        };
        let lines_y = if draws {
            HEAD + 6.0 + 44.0 + 4.0
        } else {
            HEAD + 4.0
        };
        let mut n = Node {
            id: format!("fx:{}", f.guid),
            kind: Kind::Fx {
                guid: f.guid.clone(),
                house,
                format: f.format.clone(),
                enabled: f.enabled,
            },
            row: Row::Flow,
            title,
            sub,
            caps: false,
            dot: if f.house { c.accent } else { c.label },
            x: 0.0,
            y: 0.0,
            w,
            h: lines_y + 18.0 * ls.len() as f32 + 16.0 + 4.0,
            ports: vec![
                port(PortKind::AudioIn, "Audio", 0.0, 12.0),
                port(PortKind::AudioOut, "Audio", w, 12.0),
            ],
            lines: Vec::new(),
            lines_y,
            line_h: 18.0,
            expose: true,
        };
        n.ports.extend(param_ports(&ls, lines_y, 18.0));
        n.lines = ls;
        nodes.push(n);
    }
    let mut o = caps_node("out", Kind::Out, Row::Flow, "OUT", c.label, 60.0, 86.0);
    o.ports.push(port(PortKind::AudioIn, "Audio", 0.0, 12.0));
    nodes.push(o);
    // ---- Les modulateurs (au-dessus) : ceux du panneau, puis les sources
    // reliees qui n'y sont pas (rien ne se cache).
    let mut mods: Vec<(Option<i32>, u32, String, Color)> = Vec::new();
    for m in d.mods {
        if m.slot.is_some_and(|s| Cat::of(s) == Some(Cat::Note)) {
            continue;
        }
        let col = match m.slot {
            Some(s) => src_color_tk(tk, s),
            None => src_color_tk(tk, shapes::code(m.color as usize % 8 + 1)),
        };
        mods.push((m.slot, m.id, m.name.clone(), col));
    }
    for ps in d.t.params.values().filter(|p| p.sel) {
        for s in &ps.srcs {
            let own = matches!(
                band_of(s.slot),
                Some(Band::Lfo(_) | Band::Global(_) | Band::Env(_) | Band::Shape(_))
            );
            if own && !mods.iter().any(|m| m.0 == Some(s.slot)) {
                mods.push((
                    Some(s.slot),
                    0,
                    long_label(s.slot),
                    src_color_tk(tk, s.slot),
                ));
            }
        }
    }
    for (slot, id, name, col) in mods {
        let nid = match slot {
            Some(s) => format!("mod:{s}"),
            None => format!("glob:{id}"),
        };
        let mut n = Node {
            id: nid.clone(),
            kind: Kind::Mod { slot, id },
            row: Row::Top,
            title: name,
            sub: String::new(),
            caps: false,
            dot: col,
            x: 0.0,
            y: 0.0,
            w: 132.0,
            h: 96.0,
            ports: Vec::new(),
            lines: Vec::new(),
            lines_y: 0.0,
            line_h: 18.0,
            expose: false,
        };
        if let Some(s) = slot {
            n.ports.push(port(PortKind::Out(s), "Out", 66.0, 96.0));
        }
        let n = with_lines(n, rows_for(&nid));
        // La sortie reste en bas.
        let mut n = n;
        let h = n.h;
        if let Some(p) = n
            .ports
            .iter_mut()
            .find(|p| matches!(p.kind, PortKind::Out(_)))
        {
            p.y = h;
        }
        nodes.push(n);
    }
    // ---- Les controles (dessous) : les macros, le pad, ROLL.
    let nm = macro_count(d);
    let mut mac = caps_node(
        "mac",
        Kind::Macros,
        Row::Bottom,
        "MACROS",
        src_color_tk(tk, 211),
        14.0 + 40.0 * nm as f32,
        74.0,
    );
    for k in 1..=nm {
        mac.ports.push(port(
            PortKind::Out(210 + k as i32),
            &format!("Macro {k}"),
            28.0 + 40.0 * (k - 1) as f32,
            0.0,
        ));
    }
    nodes.push(with_lines(mac, rows_for("mac")));
    let mut pad = caps_node(
        "pad",
        Kind::Pad,
        Row::Bottom,
        "PAD",
        src_color_tk(tk, -1),
        140.0,
        118.0,
    );
    pad.ports.push(port(PortKind::Out(-1), "X", 84.0, 0.0));
    pad.ports.push(port(PortKind::Out(-2), "Y", 108.0, 0.0));
    nodes.push(pad);
    let mut roll = caps_node("roll", Kind::Roll, Row::Bottom, "ROLL", c.dim, 124.0, 102.0);
    roll.ports.push(port(PortKind::Roll, "Out", 62.0, 0.0));
    nodes.push(roll);

    // ---- Les cables.
    let mut cables: Vec<Cable> = Vec::new();
    let flow: Vec<usize> = (0..nodes.len())
        .filter(|&i| nodes[i].row == Row::Flow)
        .collect();
    let find = |nodes: &[Node], id: &str| nodes.iter().position(|n| n.id == id);
    let mk =
        |id: String, kind: CKind, from: (usize, usize), to: (usize, usize), color: Color| Cable {
            id,
            kind,
            from,
            to,
            color,
            depth: 0.0,
            off: false,
            pts: Vec::new(),
            handle: (0.0, 0.0),
            quad: Quad::UpRight,
        };
    // Le MIDI, jusqu'a la Source ; l'audio, de la Source a la sortie.
    for w in flow.windows(2) {
        let (a, b) = (w[0], w[1]);
        let (na, nb) = (&nodes[a], &nodes[b]);
        let midi_out = na.ports.iter().position(|p| p.kind == PortKind::NotesOut);
        let midi_in = nb.ports.iter().position(|p| p.kind == PortKind::NotesIn);
        let audio_out = na.ports.iter().position(|p| p.kind == PortKind::AudioOut);
        let audio_in = nb.ports.iter().position(|p| p.kind == PortKind::AudioIn);
        if let (Some(o), Some(i)) = (midi_out, midi_in) {
            cables.push(mk(
                format!("n:{}>{}", na.id, nb.id),
                CKind::Midi,
                (a, o),
                (b, i),
                blue,
            ));
        } else if let (Some(o), Some(i)) = (audio_out, audio_in) {
            cables.push(mk(
                format!("a:{}>{}", na.id, nb.id),
                CKind::Audio,
                (a, o),
                (b, i),
                c.faint,
            ));
        }
    }
    let g = d.t.pad.gesture_range;
    let roll_i = find(&nodes, "roll");
    let pad_i = find(&nodes, "pad");
    for (key, ps) in &d.t.params {
        let Some(tid) = owner(d, key) else { continue };
        let Some(ti) = find(&nodes, &tid) else {
            continue;
        };
        let Some(tp) = nodes[ti].param_port(key) else {
            continue;
        };
        if ps.sel {
            for (i, s) in ps.srcs.iter().enumerate() {
                let Some(fi) = emitter(s.slot).and_then(|e| find(&nodes, &e)) else {
                    continue;
                };
                let Some(fp) = nodes[fi].out_port(s.slot) else {
                    continue;
                };
                let mut cb = mk(
                    format!("m:{key}:{}", s.slot),
                    CKind::Mod {
                        key: key.clone(),
                        slot: s.slot,
                        index: i,
                    },
                    (fi, fp),
                    (ti, tp),
                    src_color_tk(tk, s.slot),
                );
                cb.depth = ps.span(i, g);
                cb.off = s.off;
                cables.push(cb);
            }
            if ps.pad_drives() {
                if let Some(pi) = pad_i {
                    for (axis, on) in [(0u8, ps.x), (1u8, ps.y)] {
                        if !on {
                            continue;
                        }
                        let slot = -1 - axis as i32;
                        let Some(fp) = nodes[pi].out_port(slot) else {
                            continue;
                        };
                        let mut cb = mk(
                            format!("{}:{key}", if axis == 0 { "x" } else { "y" }),
                            CKind::Pad {
                                key: key.clone(),
                                axis,
                            },
                            (pi, fp),
                            (ti, tp),
                            src_color_tk(tk, slot),
                        );
                        cb.depth = ps.span(0, g);
                        cables.push(cb);
                    }
                }
            }
            if rolled(d, key, ps) {
                if let Some(ri) = roll_i {
                    cables.push(mk(
                        format!("r:{key}"),
                        CKind::Roll { key: key.clone() },
                        (ri, 0),
                        (ti, tp),
                        c.dim,
                    ));
                }
            }
        }
    }
    let mut gr = Graph { nodes, cables };
    auto_layout(&mut gr);
    for (id, x, y) in v.patch.positions() {
        if let Some(n) = gr.nodes.iter_mut().find(|n| n.id == *id) {
            n.x = *x;
            n.y = *y;
        }
    }
    route_all(&mut gr);
    gr
}

/// Le chemin d'un cable vers une cible de la chaine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Via {
    /// Directement (deux voisins, deux noeuds hors de la chaine).
    Direct,
    /// Du dessus : il descend dans l'ecart a gauche de sa cible.
    Down,
    /// Du dessous : il remonte dans l'ecart.
    Up,
    /// De la chaine, de loin : il passe sous la chaine, puis remonte.
    Under,
}

fn via(g: &Graph, c: &Cable) -> Via {
    let (a, b) = (&g.nodes[c.from.0], &g.nodes[c.to.0]);
    if matches!(c.kind, CKind::Midi | CKind::Audio) || b.row != Row::Flow {
        return Via::Direct;
    }
    match a.row {
        Row::Top => Via::Down,
        Row::Bottom => Via::Up,
        Row::Flow => {
            // Le voisin de gauche dans la chaine : un S dans l'ecart.
            let flow: Vec<usize> = (0..g.nodes.len())
                .filter(|&i| g.nodes[i].row == Row::Flow)
                .collect();
            let ia = flow.iter().position(|&i| i == c.from.0);
            let ib = flow.iter().position(|&i| i == c.to.0);
            match (ia, ib) {
                (Some(x), Some(y)) if x + 1 == y => Via::Direct,
                _ => Via::Under,
            }
        }
    }
}

/// Les couloirs dans l'ecart a gauche d'une cible de la chaine : ROLL au
/// plus pres, puis un couloir par noeud source. Rend (cable, x relatif au
/// bord gauche de la cible) et le nombre de couloirs par cible.
fn lanes(g: &Graph) -> (Vec<Option<f32>>, BTreeMap<usize, usize>) {
    let mut out = vec![None; g.cables.len()];
    let mut count: BTreeMap<usize, usize> = BTreeMap::new();
    let mut by_target: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (i, c) in g.cables.iter().enumerate() {
        if via(g, c) != Via::Direct {
            by_target.entry(c.to.0).or_default().push(i);
        }
    }
    for (t, list) in by_target {
        let mut sources: Vec<usize> = Vec::new();
        let mut roll = false;
        // Du dessus d'abord, de gauche a droite ; puis du dessous.
        let mut order = list.clone();
        order.sort_by(|&a, &b| {
            let (ca, cb) = (&g.cables[a], &g.cables[b]);
            let ra = g.nodes[ca.from.0].row != Row::Top;
            let rb = g.nodes[cb.from.0].row != Row::Top;
            ra.cmp(&rb)
                .then(g.nodes[ca.from.0].x.total_cmp(&g.nodes[cb.from.0].x))
        });
        for &i in &order {
            let c = &g.cables[i];
            if matches!(c.kind, CKind::Roll { .. }) {
                roll = true;
                out[i] = Some(-12.0);
                continue;
            }
            let k = match sources.iter().position(|&s| s == c.from.0) {
                Some(k) => k,
                None => {
                    sources.push(c.from.0);
                    sources.len() - 1
                }
            };
            out[i] = Some(-18.0 - 6.0 * k as f32);
        }
        count.insert(t, sources.len() + roll as usize);
    }
    (out, count)
}

/// Les places automatiques (la maquette) : la chaine sur une ligne, dans
/// son ordre, l'ecart a gauche de chaque noeud elargi par ses couloirs ; les
/// modulateurs au-dessus, chacun a gauche du couloir ou il descend ; les
/// macros, le pad et ROLL dessous, sous la Source.
pub(crate) fn auto_layout(g: &mut Graph) {
    let (_, count) = lanes(g);
    let mut x = 14.0f32;
    let mut first = true;
    for i in 0..g.nodes.len() {
        if g.nodes[i].row != Row::Flow {
            continue;
        }
        if !first {
            x += 32.0 + 6.0 * count.get(&i).copied().unwrap_or(0) as f32;
        }
        first = false;
        g.nodes[i].x = x;
        g.nodes[i].y = FLOW_Y;
        x += g.nodes[i].w;
    }
    let (wt, wb) = corridors(g);
    // Au-dessus : chaque modulateur vise le couloir de sa premiere cible.
    let mut top: Vec<(usize, f32)> = Vec::new();
    let mut loose: Vec<usize> = Vec::new();
    for i in 0..g.nodes.len() {
        if g.nodes[i].row != Row::Top {
            continue;
        }
        let lane = g
            .cables
            .iter()
            .filter(|c| c.from.0 == i && g.nodes[c.to.0].row == Row::Flow)
            .map(|c| g.nodes[c.to.0].x - 20.0)
            .fold(f32::MAX, f32::min);
        if lane < f32::MAX {
            top.push((i, lane - g.nodes[i].w / 2.0 - 94.0));
        } else {
            loose.push(i);
        }
    }
    top.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut right = f32::MIN;
    for (i, want) in top {
        let x = want.max(right + 48.0).max(14.0);
        g.nodes[i].x = x;
        right = x + g.nodes[i].w;
    }
    if right == f32::MIN {
        right = 14.0 - 48.0;
    }
    for i in loose {
        let x = right + 48.0;
        g.nodes[i].x = x;
        right = x + g.nodes[i].w;
    }
    for n in g.nodes.iter_mut().filter(|n| n.row == Row::Top) {
        // Le bas a 84 au-dessus du couloir du haut (la maquette : 136).
        n.y = wt - 84.0 - n.h;
    }
    // Dessous : sous la Source, dans l'ordre ; ROLL un peu a l'ecart (la
    // maquette : 28 puis 80).
    let x0 = g.node("src").map_or(14.0, |n| n.x + 14.0);
    let mut x = x0;
    for n in g.nodes.iter_mut().filter(|n| n.row == Row::Bottom) {
        if matches!(n.kind, Kind::Roll) {
            x += 52.0;
        }
        n.x = x;
        n.y = wb + 52.0;
        x += n.w + 28.0;
    }
}

/// Les deux couloirs : au-dessus de la chaine (12 plus haut) et dessous (24
/// plus bas que le plus haut de ses noeuds).
pub(crate) fn corridors(g: &Graph) -> (f32, f32) {
    let flow = g.nodes.iter().filter(|n| n.row == Row::Flow);
    let top = flow.clone().map(|n| n.y).fold(f32::MAX, f32::min);
    let bottom = flow.map(|n| n.bottom()).fold(f32::MIN, f32::max);
    if top == f32::MAX {
        return (FLOW_Y - 12.0, FLOW_Y + 200.0);
    }
    (top - 12.0, bottom + 24.0)
}

/// Un point d'une cubique.
pub fn bz(b: [(f32, f32); 4], t: f32) -> (f32, f32) {
    let u = 1.0 - t;
    let (a, bb, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
    (
        a * b[0].0 + bb * b[1].0 + c * b[2].0 + d * b[3].0,
        a * b[0].1 + bb * b[1].1 + c * b[2].1 + d * b[3].1,
    )
}

fn push_cubic(pts: &mut Vec<(f32, f32)>, b: [(f32, f32); 4], n: usize) {
    for j in 1..=n {
        pts.push(bz(b, j as f32 / n as f32));
    }
}

/// Un virage arrondi : de `a` au coin `c` puis vers `e` (une quadratique).
fn push_corner(pts: &mut Vec<(f32, f32)>, c: (f32, f32), e: (f32, f32)) {
    let a = *pts.last().unwrap_or(&c);
    for j in 1..=4 {
        let t = j as f32 / 4.0;
        let u = 1.0 - t;
        pts.push((
            u * u * a.0 + 2.0 * u * t * c.0 + t * t * e.0,
            u * u * a.1 + 2.0 * u * t * c.1 + t * t * e.1,
        ));
    }
}

/// Les traces de tous les cables (les places posees).
pub(crate) fn route_all(g: &mut Graph) {
    let (lane_of, _) = lanes(g);
    let (wt, wb) = corridors(g);
    for i in 0..g.cables.len() {
        let c = &g.cables[i];
        let p1 = g.nodes[c.from.0].port_at(c.from.1);
        let p2 = g.nodes[c.to.0].port_at(c.to.1);
        let target_x = g.nodes[c.to.0].x;
        let from_kind = g.nodes[c.from.0].ports[c.from.1].kind;
        let from_row = g.nodes[c.from.0].row;
        let mode = via(g, c);
        let lx = lane_of[i].map(|o| target_x + o);
        let (pts, handle, quad) = match (mode, lx) {
            (Via::Down, Some(lx)) => {
                let k = (wt - p1.1).abs() / 2.0;
                let b = [p1, (p1.0, p1.1 + k), (lx, wt - k), (lx, wt)];
                let mut pts = vec![p1];
                push_cubic(&mut pts, b, 18);
                pts.push((lx, p2.1 - RT));
                push_corner(&mut pts, (lx, p2.1), (lx + RT, p2.1));
                pts.push(p2);
                (pts, bz(b, 0.5), Quad::UpRight)
            }
            (Via::Up, Some(lx)) => {
                let k = (p1.1 - wb).abs() / 2.0;
                let b = [p1, (p1.0, p1.1 - k), (lx, wb + k), (lx, wb)];
                let mut pts = vec![p1];
                push_cubic(&mut pts, b, 18);
                pts.push((lx, p2.1 + RT));
                push_corner(&mut pts, (lx, p2.1), (lx + RT, p2.1));
                pts.push(p2);
                let t = if matches!(c.kind, CKind::Pad { axis: 1, .. }) {
                    0.7
                } else {
                    0.5
                };
                (pts, bz(b, t), Quad::DownLeft)
            }
            (Via::Under, Some(lx)) => {
                let x1 = p1.0 + 18.0;
                let mut pts = vec![p1, (x1 - RT, p1.1)];
                push_corner(&mut pts, (x1, p1.1), (x1, p1.1 + RT));
                pts.push((x1, wb - RT));
                push_corner(&mut pts, (x1, wb), (x1 + RT, wb));
                pts.push((lx - RT, wb));
                push_corner(&mut pts, (lx, wb), (lx, wb - RT));
                pts.push((lx, p2.1 + RT));
                push_corner(&mut pts, (lx, p2.1), (lx + RT, p2.1));
                pts.push(p2);
                (pts, ((x1 + lx) / 2.0, wb), Quad::UpRight)
            }
            _ => {
                // Direct : droit sur une ligne, sinon un S ; une sortie du
                // bas ou du haut d'un noeud part a la verticale.
                if (p1.1 - p2.1).abs() < 0.5 && p2.0 > p1.0 {
                    let h = ((p1.0 + p2.0) / 2.0, p1.1);
                    (vec![p1, p2], h, Quad::DownLeft)
                } else {
                    let dx = ((p2.0 - p1.0).abs() / 2.0).max(30.0);
                    let c1 = match (from_kind, from_row) {
                        (PortKind::Out(_), Row::Top) => (p1.0, p1.1 + dx),
                        (PortKind::Out(_) | PortKind::Roll, Row::Bottom) => (p1.0, p1.1 - dx),
                        _ => (p1.0 + dx, p1.1),
                    };
                    let b = [p1, c1, (p2.0 - dx, p2.1), p2];
                    let mut pts = vec![p1];
                    push_cubic(&mut pts, b, 24);
                    (pts, bz(b, 0.5), Quad::DownLeft)
                }
            }
        };
        let c = &mut g.cables[i];
        c.pts = pts;
        c.handle = handle;
        c.quad = quad;
    }
}

/// Le cadrage du graphe dans le champ : (zoom, decalage).
pub fn fit(g: &Graph, field: R, scale: f32, cap: f32) -> (f32, (f32, f32)) {
    let Some(b) = g.bounds() else {
        return (1.0, (0.0, 0.0));
    };
    let m = 12.0;
    let s = scale.max(0.1);
    let zoom = (field.w / ((b.w + 2.0 * m) * s))
        .min(field.h / ((b.h + 2.0 * m) * s))
        .clamp(ZOOM_MIN, cap);
    let k = zoom * s;
    (
        zoom,
        (b.cx() - field.w / (2.0 * k), b.cy() - field.h / (2.0 * k)),
    )
}

/// Un pourcentage signe (la maquette : « +30 % »).
pub fn pct(d: f64) -> String {
    let n = (d * 100.0).round() as i64;
    if n > 0 {
        format!("+{n} %")
    } else {
        format!("{n} %")
    }
}

/// La distance d'un point a une ligne brisee.
pub fn dist_to(pts: &[(f32, f32)], x: f32, y: f32) -> f32 {
    let mut best = f32::MAX;
    for s in pts.windows(2) {
        let (a, b) = (s[0], s[1]);
        let (vx, vy) = (b.0 - a.0, b.1 - a.1);
        let l2 = vx * vx + vy * vy;
        let t = if l2 > 1e-9 {
            (((x - a.0) * vx + (y - a.1) * vy) / l2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let (dx, dy) = (x - a.0 - t * vx, y - a.1 - t * vy);
        best = best.min((dx * dx + dy * dy).sqrt());
    }
    best
}

/// Le nom d'un bout de cable (la maquette : « Pro-Q 3 · Band 2 Freq »).
pub fn end_name(g: &Graph, node: usize, port: usize) -> String {
    let n = &g.nodes[node];
    let p = &n.ports[port];
    match (&n.kind, p.kind) {
        (Kind::Macros, _) => p.name.clone(),
        (_, PortKind::Param | PortKind::Out(_)) if !matches!(n.kind, Kind::Mod { .. }) => {
            format!("{} · {}", n.title, p.name)
        }
        _ => n.title.clone(),
    }
}

/// Le nom d'un cable : « source → cible ».
pub fn cable_name(g: &Graph, c: &Cable) -> String {
    format!(
        "{} \u{2192} {}",
        end_name(g, c.from.0, c.from.1),
        end_name(g, c.to.0, c.to.1)
    )
}

impl View {
    /// La vue est-elle en PATCH ?
    pub fn patch_on(&self) -> bool {
        self.patch.on
    }

    /// PANELS ou PATCH. Rien d'autre ne change : la disposition, les
    /// defilements et le modulateur choisi restent.
    pub fn set_patch(&mut self, on: bool) {
        if self.patch.on != on {
            self.patch.on = on;
            self.patch.link = None;
            self.patch.find_focus = false;
            self.mark_full();
        }
    }

    /// Le graphe et la camera de l'image (avant la construction des
    /// elements) : la piste, son graphe, les rectangles, le cadrage.
    pub(crate) fn patch_prepare(&mut self, d: &Data, th: &Theme, w: f32, h: f32) {
        let tk = Tokens::of(th);
        let track = d.track_guid.to_string();
        if track != self.patch.track {
            self.patch.track = track;
            self.patch.sel = None;
            self.patch.link = None;
            self.patch.frame = Some(Frame::Arrive);
        }
        let g = graph(d, self, &tk);
        self.patch.pal = crate::patch_build::palette(d, &g, &tk);
        self.patch.graph = g;
        self.patch.guids = d.guids.clone();
        // Un choix qui n'existe plus s'oublie.
        let gone = match &self.patch.sel {
            Some(Sel::Node(n)) => self.patch.graph.node(n).is_none(),
            Some(Sel::Cable(c)) => self.patch.graph.cable(c).is_none(),
            None => false,
        };
        if gone {
            self.patch.sel = None;
        }
        if let Some((want, node, x, y)) = self.patch.want.take() {
            let link = matches!(want, Want::Link(_));
            let list = self.patch_params_of(d, &node, link);
            let keys: Vec<String> = list.iter().map(|(k, _)| k.clone()).collect();
            let pick = match want {
                Want::Expose => Pick::Expose(keys),
                Want::Link(s) => Pick::Link(s, keys),
            };
            self.patch_open_pick(list, pick, x, y);
        }
        let (pal, field, insp) = crate::patch_build::rects(self, d, th, w, h);
        self.patch.palette = pal;
        self.patch.inspector = insp;
        // L'inspecteur grandit ou rapetisse (un autre objet choisi) : le
        // noeud choisi reste dans le champ.
        let before = self.patch.cam.field;
        if before.h > 0.0 && (before.h - field.h).abs() > 0.5 && self.patch.frame.is_none() {
            self.patch_keep_in_view(field, th.scale);
        }
        if let Some(f) = self.patch.frame.take() {
            let cap = if f == Frame::Fit { 1.5 } else { 1.0 };
            let (z, p) = fit(&self.patch.graph, field, th.scale, cap);
            self.patch.zoom = z;
            self.patch.pan = p;
        }
        self.patch.zoom = self.patch.zoom.clamp(ZOOM_MIN, ZOOM_MAX);
        self.patch.cam = Cam {
            field,
            pan: self.patch.pan,
            k: self.patch.zoom * th.scale,
        };
    }

    /// Fait defiler le champ pour que le noeud choisi y soit entier.
    fn patch_keep_in_view(&mut self, field: R, scale: f32) {
        let Some(n) = self
            .patch
            .sel_node()
            .and_then(|id| self.patch.graph.node(id))
        else {
            return;
        };
        let k = (self.patch.zoom * scale).max(1e-3);
        let m = 16.0 / k;
        let (vh, vw) = (field.h / k, field.w / k);
        let (mut px, mut py) = self.patch.pan;
        if n.bottom() + m > py + vh {
            py = n.bottom() + m - vh;
        }
        if n.y - m < py {
            py = n.y - m;
        }
        if n.right() + m > px + vw {
            px = n.right() + m - vw;
        }
        if n.x - m < px {
            px = n.x - m;
        }
        self.patch.pan = (px, py);
    }

    /// Le controle de toujours d'un parametre (cle du modele), pour un
    /// lacher : un reglage de la Source ou du sequenceur (`Ctl::Js`), une
    /// macro ; sinon le bouton d'un effet ou d'une forme (`Ctl::Knob`). Le
    /// module y pose ce qu'il pose depuis les panneaux (la Source absente,
    /// une portee moderee, « une source ne se mene pas »).
    pub(crate) fn patch_drop_ctl(&self, key: &str) -> Ctl {
        use crate::panels::{SEQ, SRC};
        let g = &self.patch.guids;
        if let Some((gd, p)) = split_pkey(key) {
            let is = |o: &Option<String>| o.as_deref() == Some(gd);
            if is(&g.source) {
                return Ctl::Js(SRC, p);
            }
            if is(&g.seq) {
                return Ctl::Js(SEQ, p);
            }
            if is(&g.bridge) && (bridge::MACRO_IN..bridge::MACRO_IN + 8).contains(&p) {
                return Ctl::Macro((p - bridge::MACRO_IN + 1) as u8);
            }
        }
        Ctl::Knob(key.to_string())
    }

    /// Le cable choisi, son genre.
    fn patch_sel_kind(&self) -> Option<CKind> {
        let id = self.patch.sel_cable()?;
        self.patch.graph.cable(id).map(|c| c.kind.clone())
    }

    /// Choisit un noeud ; un modulateur choisi l'est aussi dans le panneau
    /// des modulateurs (le meme objet).
    pub(crate) fn patch_select_node(&mut self, id: &str) {
        self.patch.sel = Some(Sel::Node(id.to_string()));
        if let Some(n) = self.patch.graph.node(id) {
            match n.kind {
                Kind::Mod { slot: Some(s), .. } => self.sel_slot = s,
                Kind::Notes if !matches!(band_of(self.sel_slot), Some(Band::Note(_))) => {
                    self.sel_slot = 0;
                }
                _ => {}
            }
        }
        self.mark();
    }

    /// Montre un noeud au milieu du champ (une rangee de la palette).
    fn patch_reveal(&mut self, id: &str) {
        let Some(n) = self.patch.graph.node(id) else {
            return;
        };
        let cam = self.patch.cam;
        let k = cam.k.max(1e-3);
        let (cx, cy) = (n.x + n.w / 2.0, n.y + n.h / 2.0);
        let vis = R::new(
            self.patch.pan.0,
            self.patch.pan.1,
            cam.field.w / k,
            cam.field.h / k,
        );
        if !vis.has(cx, cy) {
            self.patch.pan = (cx - vis.w / 2.0, cy - vis.h / 2.0);
        }
        let id = id.to_string();
        self.patch_select_node(&id);
    }

    /// Le zoom autour d'un point de l'ecran (ce point ne bouge pas).
    fn patch_zoom_at(&mut self, x: f32, y: f32, z: f32) {
        let cam = self.patch.cam;
        let (wx, wy) = cam.world(x, y);
        let z = z.clamp(ZOOM_MIN, ZOOM_MAX);
        let k = cam.k / self.patch.zoom.max(1e-3) * z;
        self.patch.zoom = z;
        self.patch.pan = (
            wx - (x - cam.field.x) / k.max(1e-3),
            wy - (y - cam.field.y) / k.max(1e-3),
        );
        self.mark();
    }

    /// Les parametres qu'un noeud peut montrer ou recevoir : (cle, nom).
    pub(crate) fn patch_params_of(
        &self,
        d: &Data,
        id: &str,
        linkable: bool,
    ) -> Vec<(String, String)> {
        let Some(n) = self.patch.graph.node(id) else {
            return Vec::new();
        };
        let rows: Vec<(String, String)> = match &n.kind {
            Kind::Fx { guid, .. } => {
                d.fx.iter()
                    .find(|f| f.guid == *guid)
                    .map(|f| {
                        f.params
                            .iter()
                            .map(|p| (p.key.clone(), p.name.clone()))
                            .collect()
                    })
                    .unwrap_or_default()
            }
            Kind::Source => {
                let Some(g) = d.guids.source.as_deref() else {
                    return Vec::new();
                };
                (0..cp_source::N_PARAMS)
                    .filter(|&p| cp_source::is_modulable(p) && cp_fxc::slots::source_modulable(p))
                    .filter(|&p| cp_source::link_target(p) == p)
                    .map(|p| {
                        let k = cp_fxc::model::pkey(g, p);
                        let nm = param_name(d, &k);
                        let (band, short) = source_line(&nm, p);
                        (k, format!("{band} {short}"))
                    })
                    .collect()
            }
            Kind::Seq => {
                let Some(g) = d.guids.seq.as_deref() else {
                    return Vec::new();
                };
                (0..250)
                    .filter(|&p| crate::seq_modulable(p))
                    .map(|p| {
                        let k = cp_fxc::model::pkey(g, p);
                        let nm = param_name(d, &k);
                        (k, nm)
                    })
                    .collect()
            }
            _ => Vec::new(),
        };
        let shown: Vec<&str> = n.lines.iter().map(|l| l.key.as_str()).collect();
        rows.into_iter()
            .filter(|(k, _)| linkable || !shown.contains(&k.as_str()))
            .collect()
    }

    /// Ouvre la liste des parametres d'un noeud (le popover a chercher de
    /// toujours).
    pub(crate) fn patch_open_pick(
        &mut self,
        list: Vec<(String, String)>,
        pick: Pick,
        x: f32,
        y: f32,
    ) {
        if list.is_empty() {
            return;
        }
        let items: Vec<FindItem> = list
            .iter()
            .enumerate()
            .map(|(i, (_, name))| FindItem {
                id: i as u32 + 1,
                text: name.clone(),
                hint: String::new(),
                group: "PARAMS".into(),
                pinned: false,
            })
            .collect();
        self.patch.pick = Some(pick);
        self.open_pop(Pop::finder(POP_PATCH, items, x, y));
    }

    /// Ce que rend le popover d'un choix de parametre.
    pub(crate) fn patch_pop_out(&mut self, out: Out) -> Option<Act> {
        let i = match out {
            Out::Pick(id) => (id as usize).checked_sub(1),
            o if o.closes() => {
                self.patch.pick = None;
                return Some(Act::Changed);
            }
            _ => return Some(Act::Changed),
        };
        let pick = self.patch.pick.take()?;
        let i = i?;
        match pick {
            Pick::Expose(keys) => {
                let k = keys.get(i)?.clone();
                self.patch.expose(&k);
                self.mark();
                Some(Act::Changed)
            }
            Pick::Link(slot, keys) => {
                let k = keys.get(i)?.clone();
                Some(Act::Drop(slot, self.patch_drop_ctl(&k)))
            }
        }
    }

    /// Le clic droit sur un controle de PATCH : le menu de toujours de
    /// l'objet (un effet, un modulateur, un parametre). `None` : ce n'est pas
    /// un controle de PATCH ; `Some(None)` : pas de menu.
    pub(crate) fn patch_menu_ctl(&self, c: &Ctl) -> Option<Option<Ctl>> {
        let g = &self.patch.graph;
        let node_menu = |id: &str| -> Option<Ctl> {
            match &g.node(id)?.kind {
                Kind::Fx { guid, .. } => Some(Ctl::FxHead(guid.clone())),
                Kind::Mod { slot: Some(s), .. } => Some(Ctl::Tile(*s)),
                Kind::Mod { slot: None, id } => Some(Ctl::ModTile(*id)),
                _ => None,
            }
        };
        Some(match c {
            Ctl::PatchNode(id) => node_menu(id),
            Ctl::PatchPort(id, p) => {
                let n = g.node(id)?;
                match n.ports.get(*p as usize) {
                    Some(port) if port.kind == PortKind::Param => Some(Ctl::Knob(port.key.clone())),
                    _ => node_menu(id),
                }
            }
            Ctl::PatchCable(id) | Ctl::PatchHandle(id) => {
                g.cable(id).and_then(|cb| match &cb.kind {
                    CKind::Mod { key, .. } | CKind::Pad { key, .. } => Some(Ctl::Knob(key.clone())),
                    _ => None,
                })
            }
            Ctl::PatchField
            | Ctl::PatchExpose(_)
            | Ctl::PatchFit
            | Ctl::PatchZoom
            | Ctl::PatchArrange
            | Ctl::PalFind
            | Ctl::PalFam(_)
            | Ctl::PalItem(..)
            | Ctl::ViewMode(_) => None,
            _ => return None,
        })
    }

    /// Les clics que PATCH tient seul (choisir, cadrer, la palette) ; `None`
    /// : ce n'en etait pas un.
    pub(crate) fn patch_click(&mut self, c: &Ctl, m: Mods) -> Option<Option<Act>> {
        let a = match c {
            Ctl::ViewMode(k) => {
                self.set_patch(*k == 1);
                Some(Act::Changed)
            }
            Ctl::PatchField => {
                self.patch.sel = None;
                self.mark();
                Some(Act::Changed)
            }
            Ctl::PatchNode(id) => {
                let id = id.clone();
                self.patch_select_node(&id);
                Some(Act::Changed)
            }
            Ctl::PatchPort(id, _) => {
                let id = id.clone();
                self.patch_select_node(&id);
                Some(Act::Changed)
            }
            Ctl::PatchCable(id) | Ctl::PatchHandle(id) => {
                self.patch.sel = Some(Sel::Cable(id.clone()));
                self.mark();
                Some(Act::Changed)
            }
            Ctl::PatchExpose(n) => {
                let (x, y) = self.mouse;
                self.patch.want = Some((Want::Expose, n.clone(), x, y));
                self.mark();
                Some(Act::Changed)
            }
            Ctl::PatchMod(s) => {
                self.sel_slot = *s;
                self.mark();
                Some(Act::Changed)
            }
            Ctl::PatchFit => {
                self.patch.frame = Some(Frame::Fit);
                self.mark();
                Some(Act::Changed)
            }
            Ctl::PatchZoom => {
                let f = self.patch.cam.field;
                self.patch_zoom_at(f.cx(), f.cy(), 1.0);
                Some(Act::Changed)
            }
            Ctl::PatchArrange => {
                self.patch.rearrange();
                self.mark();
                Some(Act::Changed)
            }
            Ctl::PatchToPanels => {
                self.set_patch(false);
                self.show_panel("source");
                Some(Act::Changed)
            }
            Ctl::PatchRemove => {
                let k = self.patch_sel_kind()?;
                self.patch.sel = None;
                self.mark();
                k.remove_ctl().map(|c| Act::Click(c, m))
            }
            Ctl::PalFind => {
                self.patch.find_focus = true;
                self.mark();
                Some(Act::Changed)
            }
            Ctl::PalFam(f) => {
                self.patch.shut ^= 1 << (*f).min(15);
                self.mark();
                Some(Act::Changed)
            }
            Ctl::PalItem(f, i) => {
                let r = crate::patch_build::palette_action(self, *f, *i);
                self.mark();
                match r {
                    PalAct::Reveal(id) => {
                        self.patch_reveal(&id);
                        Some(Act::Changed)
                    }
                    PalAct::Do(c) => Some(Act::Click(c, m)),
                    PalAct::Nothing => Some(Act::Changed),
                }
            }
            _ => return None,
        };
        Some(a)
    }

    /// Alt + clic enleve : un cable, l'effet ou le modulateur d'un noeud ;
    /// l'entree d'un parametre lache ses sources, comme son bouton. Le reste
    /// (les noeuds du systeme) ne bouge pas : `None`, pas un objet de PATCH.
    fn patch_erase(&mut self, c: &Ctl) -> Option<Option<Act>> {
        let g = &self.patch.graph;
        let plain = Mods::default();
        let alt = Mods { alt: true, ..plain };
        let a = match c {
            Ctl::PatchCable(id) | Ctl::PatchHandle(id) => {
                let c = g.cable(id).and_then(|cb| cb.kind.remove_ctl());
                if c.is_some() {
                    self.patch.sel = None;
                }
                c.map(|c| Act::Click(c, plain))
            }
            Ctl::PatchPort(id, p) => match g.node(id)?.ports.get(*p as usize)? {
                port if port.kind == PortKind::Param => {
                    Some(Act::Click(Ctl::Knob(port.key.clone()), alt))
                }
                _ => return None,
            },
            Ctl::PatchNode(id) => match &g.node(id)?.kind {
                Kind::Fx { guid, .. } => Some(Act::Click(Ctl::FxVerb(guid.clone(), 6), plain)),
                Kind::Mod { slot: Some(s), .. } => Some(Act::Click(Ctl::Tile(*s), alt)),
                Kind::Mod { slot: None, id } => Some(Act::Click(Ctl::ModTile(*id), alt)),
                _ => None,
            },
            _ => return None,
        };
        self.mark();
        Some(a)
    }

    /// Un bouton presse dans PATCH (le gauche) : un geste commence, ou
    /// `None` si ce n'est pas un controle de PATCH.
    pub(crate) fn patch_down(
        &mut self,
        x: f32,
        y: f32,
        dbl: bool,
        mods: Mods,
        c: &Ctl,
    ) -> Option<Option<Act>> {
        if mods.alt {
            if let Some(a) = self.patch_erase(c) {
                return Some(a);
            }
        }
        match c {
            Ctl::PatchNode(id) => {
                if dbl {
                    return Some(self.patch_double(id));
                }
                let n = self.patch.graph.node(id)?;
                self.drag = Some(Drag::PatchNode {
                    id: id.clone(),
                    x0: x,
                    y0: y,
                    nx: n.x,
                    ny: n.y,
                    moved: false,
                });
                Some(None)
            }
            Ctl::PatchPort(id, p) => {
                let n = self.patch.graph.node(id)?;
                let port = n.ports.get(*p as usize)?;
                if let Some(slot) = port.kind.slot() {
                    let at = self.patch.cam.pt(n.port_at(*p as usize));
                    self.drag = Some(Drag::PatchLink {
                        slot,
                        node: id.clone(),
                        from: at,
                        x0: x,
                        y0: y,
                        moved: false,
                    });
                } else {
                    self.drag = Some(Drag::Press {
                        ctl: c.clone(),
                        mods: Mods::default(),
                    });
                }
                Some(None)
            }
            Ctl::PatchHandle(id) => {
                let cb = self.patch.graph.cable(id)?;
                let ctl = cb.kind.depth_ctl()?;
                if dbl {
                    return Some(Some(Act::Reset(ctl)));
                }
                self.drag = Some(Drag::PatchDepth {
                    id: id.clone(),
                    ctl,
                    y0: y,
                    d0: cb.depth,
                    moved: false,
                    fine: mods.shift,
                });
                Some(None)
            }
            _ => None,
        }
    }

    /// Le double-clic sur un noeud : la Source s'ouvre dans PANELS, un effet
    /// tiers ouvre sa fenetre, une forme son grand editeur.
    fn patch_double(&mut self, id: &str) -> Option<Act> {
        let n = self.patch.graph.node(id)?;
        match &n.kind {
            // TODO : la grille interne de la Source (CableGrid.dc.html)
            // n'existe pas encore ; en attendant, son panneau dans PANELS.
            Kind::Source => {
                self.set_patch(false);
                self.show_panel("source");
                Some(Act::Changed)
            }
            // Un effet (tiers ou maison) : sa fenetre, comme l'icone de sa
            // carte.
            Kind::Fx { guid, .. } => {
                Some(Act::Click(Ctl::FxVerb(guid.clone(), 0), Mods::default()))
            }
            // Un global sans copie sur cette piste : l'y poser (le clic de
            // sa tuile dans le panneau).
            Kind::Mod { slot: None, id } => Some(Act::Click(Ctl::ModTile(*id), Mods::default())),
            // Une forme : le grand editeur, par-dessus PATCH.
            Kind::Mod { slot: Some(s), .. } if matches!(band_of(*s), Some(Band::Shape(_))) => {
                let (id, s) = (id.to_string(), *s);
                self.patch_select_node(&id);
                self.open_big(s);
                Some(Act::Changed)
            }
            _ => {
                let id = id.to_string();
                self.patch_select_node(&id);
                Some(Act::Changed)
            }
        }
    }

    /// Un geste de PATCH en cours, la souris bouge.
    pub(crate) fn patch_drag_move(&mut self, x: f32, y: f32, mods: Mods) -> Option<Option<Act>> {
        let d = self.drag.clone()?;
        let k = self.patch.cam.k.max(1e-3);
        match d {
            Drag::PatchNode {
                id,
                x0,
                y0,
                nx,
                ny,
                moved,
            } => {
                if !moved && (x - x0).abs() + (y - y0).abs() < 4.0 * self.scale {
                    return Some(None);
                }
                self.drag = Some(Drag::PatchNode {
                    id: id.clone(),
                    x0,
                    y0,
                    nx,
                    ny,
                    moved: true,
                });
                let (px, py) = ((nx + (x - x0) / k).round(), (ny + (y - y0) / k).round());
                self.patch.place(&id, px, py);
                self.mark();
                Some(Some(Act::Changed))
            }
            Drag::PatchLink {
                slot,
                node,
                from,
                x0,
                y0,
                moved,
            } => {
                if !moved && (x - x0).abs() + (y - y0).abs() < 4.0 * self.scale {
                    return Some(None);
                }
                self.drag = Some(Drag::PatchLink {
                    slot,
                    node,
                    from,
                    x0,
                    y0,
                    moved: true,
                });
                self.patch.link = Some((slot, from, (x, y)));
                self.hover = self.hit(x, y);
                self.mark();
                Some(Some(Act::Changed))
            }
            Drag::PatchDepth {
                id,
                ctl,
                y0,
                d0,
                moved,
                fine,
            } => {
                let dy = y0 - y;
                if !moved && dy.abs() < 2.0 {
                    return Some(None);
                }
                let per = if fine { 600.0 } else { 150.0 } * self.scale.max(0.5);
                let v = ((d0 + (dy / per) as f64).clamp(-1.0, 1.0) * 100.0).round() / 100.0;
                // Shift appuye ou relache en plein geste : on repart d'ici,
                // la valeur ne saute pas.
                let (y0, d0, fine) = if mods.shift != fine {
                    (y, v, mods.shift)
                } else {
                    (y0, d0, fine)
                };
                self.drag = Some(Drag::PatchDepth {
                    id: id.clone(),
                    ctl: ctl.clone(),
                    y0,
                    d0,
                    moved: true,
                    fine,
                });
                self.patch.sel = Some(Sel::Cable(id));
                self.mark();
                Some(Some(Act::Value(ctl, (v + 1.0) / 2.0)))
            }
            Drag::PatchPan { x0, y0, p0 } => {
                self.patch.pan = (p0.0 - (x - x0) / k, p0.1 - (y - y0) / k);
                self.mark();
                Some(Some(Act::Changed))
            }
            _ => None,
        }
    }

    /// Le bouton relache sur un geste de PATCH.
    pub(crate) fn patch_up(&mut self, d: &Drag, x: f32, y: f32) -> Option<Option<Act>> {
        match d {
            Drag::PatchNode { id, moved, .. } => {
                if *moved {
                    self.mark();
                    return Some(Some(Act::Changed));
                }
                let id = id.clone();
                self.patch_select_node(&id);
                Some(Some(Act::Changed))
            }
            Drag::PatchLink {
                slot, node, moved, ..
            } => {
                self.patch.link = None;
                self.mark();
                if !*moved {
                    let node = node.clone();
                    self.patch_select_node(&node);
                    return Some(Some(Act::Changed));
                }
                let target = self.hit(x, y);
                // La poignee de profondeur d'un lien : la source module le
                // montant de ce lien (comme une puce sous un bouton).
                if let Ctl::PatchHandle(_) = &target {
                    return Some(match self.drop_ctl(target) {
                        Some(c @ Ctl::DmodDrop(..)) => Some(Act::Drop(*slot, c)),
                        _ => None,
                    });
                }
                let node = match &target {
                    Ctl::PatchNode(n) | Ctl::PatchPort(n, _) | Ctl::PatchExpose(n) => n.clone(),
                    _ => return Some(None),
                };
                if let Ctl::PatchPort(n, p) = &target {
                    if let Some(port) = self
                        .patch
                        .graph
                        .node(n)
                        .and_then(|nd| nd.ports.get(*p as usize))
                    {
                        if port.kind == PortKind::Param {
                            let c = self.patch_drop_ctl(&port.key);
                            return Some(Some(Act::Drop(*slot, c)));
                        }
                    }
                }
                // Lache sur un noeud : la liste de ses parametres s'ouvre a
                // l'image suivante (elle a besoin des donnees).
                self.patch.want = Some((Want::Link(*slot), node, x, y));
                Some(Some(Act::Changed))
            }
            Drag::PatchDepth { id, ctl, moved, .. } => {
                if *moved {
                    return Some(Some(Act::End(ctl.clone())));
                }
                self.patch.sel = Some(Sel::Cable(id.clone()));
                self.mark();
                Some(Some(Act::Changed))
            }
            Drag::PatchPan { .. } => Some(None),
            _ => None,
        }
    }

    /// La molette sur le champ (les gestes de Cedric dans REAPER) :
    /// verticale ; Alt, horizontale ; Ctrl ou Maj, le zoom autour de la
    /// souris. La molette horizontale defile de cote.
    pub(crate) fn patch_wheel(&mut self, x: f32, y: f32, dx: f32, dy: f32, m: Mods) -> Option<Act> {
        let k = self.patch.cam.k.max(1e-3);
        let step = 48.0 * self.scale / k;
        if m.ctrl || m.shift {
            let z = self.patch.zoom * 1.1f32.powf(dy);
            self.patch_zoom_at(x, y, z);
        } else if m.alt {
            self.patch.pan.0 -= dy * step;
        } else {
            self.patch.pan.1 -= dy * step;
            self.patch.pan.0 += dx * step;
        }
        self.mark();
        Some(Act::Changed)
    }

    /// Une touche dans PATCH : Suppr retire le lien choisi, Echap rend le
    /// choix.
    pub(crate) fn patch_key(&mut self, vk_code: u32) -> Option<Act> {
        match vk_code {
            vk::DELETE | vk::BACK => {
                let k = self.patch_sel_kind()?;
                let c = k.remove_ctl()?;
                self.patch.sel = None;
                self.mark();
                Some(Act::Click(c, Mods::default()))
            }
            vk::ESCAPE => {
                if self.patch.sel.take().is_some() || self.patch.link.take().is_some() {
                    self.drag = None;
                    self.mark();
                    return Some(Act::Changed);
                }
                None
            }
            _ => None,
        }
    }

    /// Cette touche est-elle a PATCH ?
    pub(crate) fn patch_wants_key(&self, vk_code: u32) -> bool {
        match vk_code {
            vk::DELETE | vk::BACK => self
                .patch_sel_kind()
                .is_some_and(|k| k.remove_ctl().is_some()),
            vk::ESCAPE => self.patch.sel.is_some() || self.patch.link.is_some(),
            _ => false,
        }
    }

    /// Le bouton du milieu sur le champ : la main.
    pub(crate) fn patch_hand(&mut self, x: f32, y: f32, b: Button) -> bool {
        if b != Button::Middle || !self.patch.cam.field.has(x, y) {
            return false;
        }
        self.drag = Some(Drag::PatchPan {
            x0: x,
            y0: y,
            p0: self.patch.pan,
        });
        true
    }
}

/// Ce que fait une rangee de la palette.
#[derive(Clone, Debug, PartialEq)]
pub enum PalAct {
    /// Montrer ce noeud (et le choisir).
    Reveal(String),
    /// Le geste de toujours.
    Do(Ctl),
    Nothing,
}
