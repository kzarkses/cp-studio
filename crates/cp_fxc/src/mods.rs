//! LES MODULATEURS (la WorkStation, 21 decembre) : des FORMES (`cp_shape`).
//! « Un seul modele global, et chaque type devient un preset » : un LFO, une
//! enveloppe, un pas a pas sont des formes, chacune dans un slot du JSFX
//! « FX Constellation - Shapes » de SA piste (la source `300 + slot`).
//!
//! - [`TrackMods`] : les modulateurs d'une piste (`P_EXT:CPS_SHAPES`) : ses
//!   formes (un nom, une couleur, le slot, la forme elle-meme : ses points
//!   et ses reglages, pour l'editeur et la boite aux lettres du JSFX) et ses
//!   sources de note (NOTE, VEL, RAND, OCT, du JSFX Notes). Une forme porte
//!   le numero de sa place (« Shape 3 » dans le slot 3, [`shape_name`]) ; les
//!   quatre premieres places se montrent toujours, vides ou non
//!   ([`idle_slots`]).
//! - [`Mods`] : les formes GLOBALES du projet (ProjExtState), des boucles
//!   (LOOP) seulement : un nom, une couleur, la forme. Sur chaque piste qui
//!   s'en sert, une COPIE vit dans un slot de son JSFX Shapes (REAPER ne lie
//!   un parametre qu'a un effet de sa propre chaine) ; toutes les copies ont
//!   la meme forme et la meme graine (le numero du global), donc la meme
//!   valeur : calees, leur position EST `beat / division` (le coureur le
//!   garantit), et le hasard se hache de la graine et du cycle.
//! - [`SlotMap`] : sur une piste, quel global tient quel slot
//!   (`P_EXT:CPS_SHAPEMAP`).
//! - [`to_shapes`] : la migration d'une piste d'avant (les LFO de la banque
//!   `CP_Mod LFO`, les enveloppes ENV 1-4 du JSFX Notes, leurs noms de
//!   `CPS_TMODS` et `CPS_MODMAP`, [`crate::mods_old`]) vers ses formes.
//!
//! Une forme qui suit les notes (TRIGGER, ONE-SHOT, SUSTAIN) ou une source
//! de note reste a SA piste : seule une boucle devient globale. Une piste
//! porte 16 formes a la fois.

use cp_shape::{Mode, Preset, Shape};

use crate::migrate::{CodeMap, Conv, Env, Lfo, env_shape, lfo_shape};
use crate::model::{Src, Track};
use crate::slots::{Band, band_of, shapes};

/// La section de projet (ProjExtState) et sa cle.
pub const SECTION: &str = "CPS_MODS";
pub const KEY: &str = "list";
/// La cle de projet de la version du modele : [`VERSION`] (les globaux sont
/// des formes). « 2 » : des LFO de la banque, a convertir ; absente : un
/// projet d'avant les modulateurs par piste ([`crate::mods_old`]).
pub const VERSION_KEY: &str = "v";
pub const VERSION: &str = "3";
/// La version d'avant les formes.
pub const VERSION_LFO: &str = "2";
/// La cle de projet de la table des globaux repris de la banque cachee
/// « CP MOD » d'avant : `slot:id,slot:id` (slot 101..108).
pub const GLOBAL_KEY: &str = "global";
/// La cle de piste (`P_EXT`) des modulateurs de la piste ([`TrackMods`]).
pub const TRACK_KEY: &str = "CPS_SHAPES";
/// La cle de piste de la table global -> slot du JSFX Shapes.
pub const MAP_KEY: &str = "CPS_SHAPEMAP";
/// La cle de piste de la table des numeros d'avant vers ceux des formes
/// ([`CodeMap`]) : un instantane ou un preset d'avant se rappelle par elle.
pub const CODES_KEY: &str = "CPS_SHAPE_FROM";

/// Un nom ou une valeur sans les separateurs du texte.
fn clean(s: &str) -> String {
    s.chars()
        .map(|c| {
            if matches!(c, '|' | '\n' | '\r' | ';') {
                ' '
            } else {
                c
            }
        })
        .collect::<String>()
        .trim()
        .to_string()
}

/// Le texte d'une forme sur une seule ligne (`;` a la place des sauts).
pub fn shape_line(s: &Shape) -> String {
    s.to_text().trim_end().replace('\n', ";")
}

/// Une forme relue d'une ligne ([`shape_line`]).
pub fn shape_of_line(s: &str) -> Option<Shape> {
    Shape::from_text(&s.replace(';', "\n"))
}

// ---------------------------------------------------------------------------
// Les globaux du projet
// ---------------------------------------------------------------------------

/// Une forme globale du projet.
#[derive(Clone, Debug, PartialEq)]
pub struct Modulator {
    /// Jamais 0 ; c'est aussi la graine de ses copies.
    pub id: u32,
    pub name: String,
    /// Le rang de sa couleur (la palette des sources).
    pub color: u8,
    /// Sa forme : une boucle (LOOP), sa graine est `id`.
    pub shape: Shape,
    /// Un global d'avant les formes : les reglages normalises d'un slot de la
    /// banque (`mods_old::slot_params`), a convertir ([`Mods::convert_old`]).
    pub old: Option<[f64; crate::mods_old::SETTINGS]>,
}

impl Modulator {
    /// Une forme globale neuve : le sinus, en boucle calee sur la mesure,
    /// bipolaire ; sa graine est son numero.
    pub fn fresh(id: u32, name: &str, color: u8) -> Modulator {
        let mut shape = Preset::Sine.shape();
        shape.seed = id;
        Modulator {
            id,
            name: name.to_string(),
            color,
            shape,
            old: None,
        }
    }
}

/// Une forme globale tient la regle des globaux : une boucle, la graine de
/// son numero.
pub fn as_global(mut s: Shape, id: u32) -> Shape {
    s.mode = Mode::Loop;
    s.seed = id.min(cp_shape::model::SEED_MAX);
    s
}

/// La liste des formes globales du projet.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mods {
    pub list: Vec<Modulator>,
}

impl Mods {
    /// Une ligne par global : `id|couleur|nom|forme` (la forme sur une
    /// ligne, [`shape_line`]).
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        for m in &self.list {
            let tail = match &m.old {
                Some(v) => v
                    .iter()
                    .map(|x| format!("{x}"))
                    .collect::<Vec<_>>()
                    .join(";"),
                None => shape_line(&m.shape),
            };
            out.push_str(&format!(
                "{}|{}|{}|{}\n",
                m.id,
                m.color,
                clean(&m.name),
                tail
            ));
        }
        out
    }

    /// Relue. Une ligne d'avant les formes (`v0;v1;...`, les normalises d'un
    /// slot de la banque) garde ses valeurs dans `old` (le module la
    /// convertit, [`Mods::convert_old`]).
    pub fn from_text(s: &str) -> Mods {
        let mut list = Vec::new();
        for l in s.lines() {
            let mut it = l.splitn(4, '|');
            let (Some(id), Some(col), Some(name), Some(tail)) =
                (it.next(), it.next(), it.next(), it.next())
            else {
                continue;
            };
            let Ok(id) = id.trim().parse::<u32>() else {
                continue;
            };
            if id == 0 || list.iter().any(|m: &Modulator| m.id == id) {
                continue;
            }
            let tail = tail.trim();
            let (shape, old) = if tail.starts_with(cp_shape::text::HEADER) {
                match shape_of_line(tail) {
                    Some(s) => (as_global(s, id), None),
                    None => continue,
                }
            } else {
                let mut v = [0.0; crate::mods_old::SETTINGS];
                for (k, x) in tail.split(';').take(v.len()).enumerate() {
                    v[k] = x.trim().parse::<f64>().unwrap_or(0.0);
                }
                (as_global(Shape::default(), id), Some(v))
            };
            list.push(Modulator {
                id,
                name: name.to_string(),
                color: col.trim().parse().unwrap_or(0),
                shape,
                old,
            });
        }
        Mods { list }
    }

    /// LES GLOBAUX D'AVANT LES FORMES deviennent des formes (une boucle : un
    /// « une fois par Play » d'avant reste une boucle). `bar` : la mesure du
    /// projet en noires. Rend, par global converti, ce qui ne s'est pas repris
    /// exactement.
    pub fn convert_old(&mut self, bar: f64) -> Vec<(u32, Vec<String>)> {
        let mut out = Vec::new();
        for m in self.list.iter_mut() {
            let Some(v) = m.old.take() else { continue };
            let lfo = Lfo {
                mode: 0,
                ..Lfo::from_norm(&v, m.id)
            };
            let c = lfo_shape(&lfo, bar);
            m.shape = as_global(c.shape, m.id);
            out.push((m.id, c.approx));
        }
        out
    }

    pub fn get(&self, id: u32) -> Option<&Modulator> {
        self.list.iter().find(|m| m.id == id)
    }

    pub fn get_mut(&mut self, id: u32) -> Option<&mut Modulator> {
        self.list.iter_mut().find(|m| m.id == id)
    }

    /// Un global neuf (sa graine : un numero jamais pris).
    pub fn add(&mut self, name: &str) -> u32 {
        let id = self.list.iter().map(|m| m.id).max().unwrap_or(0) + 1;
        let color = (self.list.len() % 8) as u8;
        self.list.push(Modulator::fresh(id, name, color));
        id
    }

    pub fn remove(&mut self, id: u32) -> bool {
        let n = self.list.len();
        self.list.retain(|m| m.id != id);
        self.list.len() != n
    }

    /// Le premier « base n » libre (« Global 1 », « Global 2 »...).
    pub fn next_name(&self, base: &str) -> String {
        next_numbered(self.list.iter().map(|m| m.name.as_str()), base)
    }

    /// Un nom pas encore pris : « Wobble », « Wobble 2 »...
    pub fn unique_name(&self, base: &str) -> String {
        if !self.list.iter().any(|m| m.name == base) {
            return base.to_string();
        }
        (2..)
            .map(|n| format!("{base} {n}"))
            .find(|n| !self.list.iter().any(|m| &m.name == n))
            .unwrap_or_else(|| base.to_string())
    }
}

/// Sur une piste : quel global tient quel slot (1..16 du JSFX Shapes ; la
/// table d'avant, `CPS_MODMAP`, tenait des slots 1..8 de la banque).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SlotMap {
    pub pairs: Vec<(u32, u8)>,
}

impl SlotMap {
    /// `id:slot,id:slot`.
    pub fn to_text(&self) -> String {
        self.pairs
            .iter()
            .map(|(id, s)| format!("{id}:{s}"))
            .collect::<Vec<_>>()
            .join(",")
    }

    pub fn from_text(s: &str) -> SlotMap {
        let mut pairs: Vec<(u32, u8)> = Vec::new();
        for p in s.split(',') {
            let Some((a, b)) = p.split_once(':') else {
                continue;
            };
            let (Ok(id), Ok(slot)) = (a.trim().parse::<u32>(), b.trim().parse::<u8>()) else {
                continue;
            };
            if id == 0
                || !(1..=shapes::SLOTS as u8).contains(&slot)
                || pairs.iter().any(|q| q.0 == id || q.1 == slot)
            {
                continue;
            }
            pairs.push((id, slot));
        }
        SlotMap { pairs }
    }

    pub fn slot_of(&self, id: u32) -> Option<u8> {
        self.pairs.iter().find(|p| p.0 == id).map(|p| p.1)
    }

    pub fn id_of(&self, slot: u8) -> Option<u32> {
        self.pairs.iter().find(|p| p.1 == slot).map(|p| p.0)
    }

    pub fn forget(&mut self, id: u32) -> Option<u8> {
        let s = self.slot_of(id)?;
        self.pairs.retain(|p| p.0 != id);
        Some(s)
    }
}

// ---------------------------------------------------------------------------
// Les modulateurs de la piste
// ---------------------------------------------------------------------------

/// Les categories du panneau, dans leur ordre (la maquette : SHAPES,
/// SEQUENCER, NOTES, GLOBAL).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cat {
    Shape,
    Seq,
    Note,
    Global,
}

impl Cat {
    pub const ALL: [Cat; 4] = [Cat::Shape, Cat::Seq, Cat::Note, Cat::Global];

    /// Le titre de sa tete.
    pub fn title(self) -> &'static str {
        match self {
            Cat::Shape => "SHAPES",
            Cat::Seq => "SEQUENCER",
            Cat::Note => "NOTES",
            Cat::Global => "GLOBAL",
        }
    }

    /// Son rang (un controle le porte en `u8`).
    pub fn index(self) -> u8 {
        Cat::ALL.iter().position(|c| *c == self).unwrap_or(0) as u8
    }

    pub fn from_index(i: u8) -> Option<Cat> {
        Cat::ALL.get(i as usize).copied()
    }

    /// La categorie d'une source de la piste (un global se range a part :
    /// [`Cat::Global`] vient de la liste du projet, pas du numero).
    pub fn of(slot: i32) -> Option<Cat> {
        match band_of(slot)? {
            Band::Shape(_) => Some(Cat::Shape),
            Band::Seq(_) => Some(Cat::Seq),
            Band::Note(_) => Some(Cat::Note),
            _ => None,
        }
    }
}

/// Les noms des sources de note (231..234) sur leurs tuiles.
pub const NOTE_NAMES: [&str; 4] = ["NOTE", "VEL", "RAND", "OCT"];
/// Leurs noms dans le menu du « + » de NOTES.
pub const NOTE_MENU: [&str; 4] = ["Note", "Velocity", "Random", "Octave"];

/// Le nom par defaut d'une source de la piste.
pub fn default_name(slot: i32) -> String {
    match band_of(slot) {
        Some(Band::Shape(n)) => format!("Shape {n}"),
        Some(Band::Seq(1)) => "SEQ A".into(),
        Some(Band::Seq(_)) => "SEQ B".into(),
        Some(Band::Note(n)) => NOTE_NAMES[(n - 1) as usize].into(),
        _ => crate::slots::long_label(slot),
    }
}

/// Le plus petit « base n » (n depuis 1) qu'aucun nom ne prend.
pub fn next_numbered<'a>(names: impl Iterator<Item = &'a str> + Clone, base: &str) -> String {
    (1..)
        .map(|n| format!("{base} {n}"))
        .find(|c| !names.clone().any(|m| m == c))
        .unwrap_or_else(|| base.to_string())
}

/// Les places de SHAPES toujours montrees : les formes 1 a 4.
pub const BASE_SHAPES: usize = 4;

/// LES PLACES VIDES de SHAPES, celles qui se montrent sans exister (rien sur
/// la piste) : chaque place 1 a 4 que ni une forme de la piste (`own`) ni la
/// copie d'un global (`copies`) ne tient ; une piste d'avant dont un global
/// tient l'une d'elles en montre d'autres, pour qu'il y ait toujours quatre
/// formes ou places.
pub fn idle_slots(own: &[u8], copies: &[u8]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    for s in 1..=shapes::SLOTS as u8 {
        if s > BASE_SHAPES as u8 && own.len() + out.len() >= BASE_SHAPES {
            break;
        }
        if !own.contains(&s) && !copies.contains(&s) {
            out.push(s);
        }
    }
    out
}

/// Le nom de la source AMP.
pub const AMP_NAME: &str = "AMP";

/// LA SOURCE AMP : l'ampli de CP Source, tire sur un bouton comme une forme.
/// C'est la forme de la piste qui suit l'ampli (`follow_amp` : l'ENV 1 des
/// reglages d'avant en est une), ou la place ou elle naitra : la premiere que
/// SHAPES montre vide, sinon la premiere libre. `own` : (place, suit
/// l'ampli). Rend (la place 1..16, elle existe) ; rien si tout est pris.
pub fn amp_place(own: &[(u8, bool)], copies: &[u8]) -> Option<(u8, bool)> {
    if let Some(n) = own.iter().filter(|o| o.1).map(|o| o.0).min() {
        return Some((n, true));
    }
    let slots: Vec<u8> = own.iter().map(|o| o.0).collect();
    idle_slots(&slots, copies)
        .first()
        .copied()
        .or_else(|| (1..=shapes::SLOTS as u8).find(|n| !slots.contains(n) && !copies.contains(n)))
        .map(|n| (n, false))
}

/// Le nom d'une forme qui nait dans la place `n` : « Shape n ». Un nom qu'une
/// forme de la piste porte deja (`own` : ses places et leurs noms) : le
/// premier numero que ni une forme ni une des quatre premieres places vides
/// ne prend. La tuile d'une place vide et la forme qui y nait disent le meme.
pub fn shape_name(own: &[(u8, &str)], n: u8) -> String {
    let name = |k: usize| format!("Shape {k}");
    let taken = |c: &str| own.iter().any(|o| o.1 == c);
    let idle = |k: usize| k <= BASE_SHAPES && !own.iter().any(|o| o.0 as usize == k);
    let mine = name(n as usize);
    if !taken(&mine) {
        return mine;
    }
    (1..)
        .find(|&k| !idle(k) && !taken(&name(k)))
        .map_or(mine, name)
}

/// Un modulateur de la piste : une forme (301..316) ou une source de note
/// (231..234).
#[derive(Clone, Debug, PartialEq)]
pub struct Own {
    pub slot: i32,
    pub name: String,
    /// Le rang de sa couleur.
    pub color: u8,
    /// La forme (ses points, ses reglages tels qu'ecrits la derniere fois) ;
    /// aucune pour une source de note.
    pub shape: Option<Shape>,
    /// ENV 1 d'avant : la forme copie l'ampli de CP Source tant que
    /// l'utilisateur ne la redessine pas (l'interrupteur « follow AMP » de
    /// l'editeur la rend).
    pub follow_amp: bool,
}

/// Les modulateurs d'une piste (une piste neuve n'en a aucun).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrackMods {
    pub list: Vec<Own>,
}

/// Une source qu'une piste peut tenir en propre.
fn ownable(slot: i32) -> bool {
    matches!(band_of(slot), Some(Band::Shape(_)) | Some(Band::Note(_)))
}

/// La couleur d'un slot de forme (celle des anneaux et des fils).
fn color_of(slot: i32) -> u8 {
    match band_of(slot) {
        Some(Band::Shape(n)) => (n - 1) % 8,
        Some(Band::Note(n)) => n - 1,
        _ => 0,
    }
}

impl TrackMods {
    /// Une ligne par modulateur : `source|couleur|drapeaux|nom|forme` (`a` :
    /// suit l'ampli ; la forme sur une ligne, vide pour une source de note).
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        for m in &self.list {
            out.push_str(&format!(
                "{}|{}|{}|{}|{}\n",
                m.slot,
                m.color,
                if m.follow_amp { "a" } else { "" },
                clean(&m.name),
                m.shape.as_ref().map(shape_line).unwrap_or_default()
            ));
        }
        out
    }

    /// Relue ; une source en double, qu'une piste ne tient pas, ou une forme
    /// sans points lisibles est ignoree.
    pub fn from_text(s: &str) -> TrackMods {
        let mut list: Vec<Own> = Vec::new();
        for l in s.lines() {
            let mut it = l.splitn(5, '|');
            let (Some(slot), Some(col), Some(flags), Some(name), Some(tail)) =
                (it.next(), it.next(), it.next(), it.next(), it.next())
            else {
                continue;
            };
            let Ok(slot) = slot.trim().parse::<i32>() else {
                continue;
            };
            if !ownable(slot) || list.iter().any(|m| m.slot == slot) {
                continue;
            }
            let shape = match band_of(slot) {
                Some(Band::Shape(_)) => match shape_of_line(tail.trim()) {
                    Some(s) => Some(s),
                    None => continue,
                },
                _ => None,
            };
            let name = name.trim();
            list.push(Own {
                slot,
                name: if name.is_empty() {
                    default_name(slot)
                } else {
                    name.to_string()
                },
                color: col.trim().parse().unwrap_or(0),
                shape,
                follow_amp: flags.contains('a'),
            });
        }
        list.sort_by_key(|m| m.slot);
        TrackMods { list }
    }

    pub fn get(&self, slot: i32) -> Option<&Own> {
        self.list.iter().find(|m| m.slot == slot)
    }

    pub fn get_mut(&mut self, slot: i32) -> Option<&mut Own> {
        self.list.iter_mut().find(|m| m.slot == slot)
    }

    pub fn has(&self, slot: i32) -> bool {
        self.get(slot).is_some()
    }

    /// La forme d'un modulateur.
    pub fn shape(&self, slot: i32) -> Option<&Shape> {
        self.get(slot).and_then(|m| m.shape.as_ref())
    }

    /// Les slots du JSFX Shapes (1..16) que ses formes tiennent.
    pub fn shape_slots(&self) -> Vec<u8> {
        self.list
            .iter()
            .filter_map(|m| shapes::slot(m.slot))
            .map(|n| n as u8)
            .collect()
    }

    /// Ses formes.
    pub fn shape_count(&self) -> usize {
        self.shape_slots().len()
    }

    /// Les sources de note qu'elle n'a pas encore (231..234).
    pub fn missing_notes(&self) -> Vec<i32> {
        (231..=234).filter(|s| !self.has(*s)).collect()
    }

    /// Le JSFX Notes doit-il rester sur la piste ? Ses sources de note le
    /// demandent.
    pub fn wants_notes(&self) -> bool {
        self.list
            .iter()
            .any(|m| matches!(band_of(m.slot), Some(Band::Note(_))))
    }

    /// Le prochain « base n » de la piste.
    pub fn next_name(&self, base: &str) -> String {
        next_numbered(self.list.iter().map(|m| m.name.as_str()), base)
    }

    /// Le nom d'une forme qui nait dans le slot `n` ([`shape_name`]).
    fn name_at(&self, n: u8) -> String {
        let own: Vec<(u8, &str)> = self
            .list
            .iter()
            .filter_map(|m| Some((shapes::slot(m.slot)? as u8, m.name.as_str())))
            .collect();
        shape_name(&own, n)
    }

    /// Une forme neuve dans le slot `n` (1..16) : « Shape n », la couleur du
    /// slot. Rend son nom (rien : le slot est deja a elle).
    pub fn add_shape(&mut self, n: u8, shape: Shape) -> Option<String> {
        let name = self.name_at(n);
        self.add_named(n, &name, shape).then_some(name)
    }

    /// Une forme qui garde son nom (un global rendu a sa piste, une forme
    /// migree) ; un nom deja pris sur la piste devient « Shape n ». Faux si
    /// le slot est deja a elle.
    pub fn add_named(&mut self, n: u8, name: &str, shape: Shape) -> bool {
        let slot = shapes::code(n as usize);
        if shapes::slot(slot).is_none() || self.has(slot) {
            return false;
        }
        let name = clean(name);
        let name = if name.is_empty() || self.list.iter().any(|m| m.name == name) {
            self.name_at(n)
        } else {
            name
        };
        self.push(slot, name, Some(shape));
        true
    }

    /// Une source de note (231..234) ; faux si elle l'a deja.
    pub fn add_note(&mut self, slot: i32) -> bool {
        if !(231..=234).contains(&slot) || self.has(slot) {
            return false;
        }
        self.push(slot, default_name(slot), None);
        true
    }

    fn push(&mut self, slot: i32, name: String, shape: Option<Shape>) {
        if self.has(slot) || !ownable(slot) {
            return;
        }
        self.list.push(Own {
            slot,
            name,
            color: color_of(slot),
            shape,
            follow_amp: false,
        });
        self.list.sort_by_key(|m| m.slot);
    }

    /// La source AMP nait dans la place `n` : `shape`, l'ampli du moment, et
    /// elle le suit.
    pub fn add_amp(&mut self, n: u8, shape: Shape) -> bool {
        if !self.add_named(n, AMP_NAME, shape) {
            return false;
        }
        if let Some(m) = self.get_mut(shapes::code(n as usize)) {
            m.follow_amp = true;
        }
        true
    }

    /// Une forme redessinee ou reglee : la garde. Un dessin neuf (`drawn`)
    /// cesse de suivre l'ampli.
    pub fn set_shape(&mut self, slot: i32, shape: Shape, drawn: bool) -> bool {
        match self.get_mut(slot) {
            Some(m) if m.shape.is_some() => {
                let changed = m.shape.as_ref() != Some(&shape) || (drawn && m.follow_amp);
                m.shape = Some(shape);
                if drawn {
                    m.follow_amp = false;
                }
                changed
            }
            _ => false,
        }
    }

    pub fn rename(&mut self, slot: i32, name: &str) -> bool {
        let name = clean(name);
        match self.list.iter_mut().find(|m| m.slot == slot) {
            Some(m) if !name.is_empty() && m.name != name => {
                m.name = name;
                true
            }
            _ => false,
        }
    }

    pub fn remove(&mut self, slot: i32) -> bool {
        let n = self.list.len();
        self.list.retain(|m| m.slot != slot);
        self.list.len() != n
    }

    /// LA REPRISE : un slot allume (`lit`, 1..16) qui n'est ni a elle ni a
    /// un global (`map`) devient « Shape n » (sa forme : `shape_of(n)`, les
    /// reglages lus) ; une source de note que ses liens lisent (`used`)
    /// devient a elle. Rend vrai si quelque chose change.
    pub fn adopt(
        &mut self,
        lit: &[u8],
        map: &SlotMap,
        used: &[i32],
        shape_of: &dyn Fn(u8) -> Shape,
    ) -> bool {
        let mut changed = false;
        let mut lit = lit.to_vec();
        lit.sort();
        for s in lit {
            if shapes::slot(shapes::code(s as usize)).is_some()
                && !self.has(shapes::code(s as usize))
                && map.id_of(s).is_none()
            {
                self.add_shape(s, shape_of(s));
                changed = true;
            }
        }
        for &u in used {
            if matches!(band_of(u), Some(Band::Note(_))) && !self.has(u) {
                self.push(u, default_name(u), None);
                changed = true;
            }
        }
        changed
    }
}

/// Le slot d'une forme neuve (la premiere place vide de SHAPES, puis les
/// suivantes) ou de la copie d'un global (`global` : hors des quatre places
/// de SHAPES, tant qu'il en reste d'autres) : ni a une forme de la piste, ni
/// a un global, ni allume ; un slot que des liens lisent encore passe en
/// dernier (ils se reveilleraient). Aucun : les 16 sont pris.
pub fn free_slot(
    own: &TrackMods,
    map: &SlotMap,
    lit: &[u8],
    linked: &[i32],
    global: bool,
) -> Option<u8> {
    let mut free: Vec<u8> = (1..=shapes::SLOTS as u8)
        .filter(|&s| {
            !own.has(shapes::code(s as usize)) && map.id_of(s).is_none() && !lit.contains(&s)
        })
        .collect();
    if global {
        free.sort_by_key(|&s| s <= BASE_SHAPES as u8);
    }
    free.iter()
        .copied()
        .find(|s| !linked.contains(&shapes::code(*s as usize)))
        .or_else(|| free.first().copied())
}

// ---------------------------------------------------------------------------
// Ce qu'une piste lit d'une source
// ---------------------------------------------------------------------------

fn walk(s: &Src, out: &mut Vec<i32>) {
    if !out.contains(&s.slot) {
        out.push(s.slot);
    }
    for d in &s.dmods {
        walk(d, out);
    }
}

/// Les sources qu'une piste lit (les liens des parametres suivis, les liens
/// sur liens, les axes du pad), triees.
pub fn used_sources(t: &Track) -> Vec<i32> {
    let mut out = Vec::new();
    for ps in t.params.values().filter(|p| p.sel) {
        for s in &ps.srcs {
            walk(s, &mut out);
        }
    }
    for s in [t.pad.src_x, t.pad.src_y] {
        if s != 0 && !out.contains(&s) {
            out.push(s);
        }
    }
    out.sort();
    out
}

/// Relache chaque lien de la source `slot` sur la piste (les liens, les
/// liens sur liens, les axes du pad). Rend le nombre de liens retires.
pub fn release(t: &mut Track, slot: i32) -> usize {
    fn prune(v: &mut Vec<Src>, slot: i32) -> usize {
        let n = v.len();
        v.retain(|s| s.slot != slot);
        let mut k = n - v.len();
        for s in v.iter_mut() {
            k += prune(&mut s.dmods, slot);
        }
        k
    }
    let mut n = 0;
    for ps in t.params.values_mut() {
        // Le premier lien porte la portee du parametre : `remove_source`
        // la reporte sur le suivant.
        while let Some(i) = ps.index_of(slot) {
            ps.remove_source(i);
            n += 1;
        }
        for s in ps.srcs.iter_mut() {
            n += prune(&mut s.dmods, slot);
        }
    }
    if t.pad.src_x == slot {
        t.pad.src_x = 0;
        n += 1;
    }
    if t.pad.src_y == slot {
        t.pad.src_y = 0;
        n += 1;
    }
    n
}

/// Une forme retiree (la place `n`, dans le JSFX Shapes `guid`) : plus rien
/// ne mene ses reglages. La forme qui renait a sa place est un sinus, rien
/// d'autre.
pub fn release_settings(t: &mut Track, guid: &str, n: usize) {
    for f in shapes::MODULABLE {
        if let Some(ps) = t.params.get_mut(&crate::model::pkey(guid, shapes::p(n, f))) {
            ps.srcs.clear();
            ps.sel = false;
        }
    }
}

/// Chaque lien de la source `slot` (et ses liens sur liens).
fn links_of(t: &mut Track, slot: i32) -> Vec<&mut Src> {
    fn collect<'a>(v: &'a mut [Src], slot: i32, out: &mut Vec<&'a mut Src>) {
        for s in v.iter_mut() {
            if s.slot == slot {
                out.push(s);
            } else {
                collect(&mut s.dmods, slot, out);
            }
        }
    }
    let mut out = Vec::new();
    for ps in t.params.values_mut().filter(|p| p.sel) {
        collect(&mut ps.srcs, slot, &mut out);
    }
    out
}

/// La source mene quelque chose et tous ses liens sont coupes (son
/// interrupteur, pour une source qui n'en a pas en propre : note,
/// sequenceur).
pub fn muted(t: &Track, slot: i32) -> bool {
    // (des liens, l'un d'eux joue)
    fn scan(v: &[Src], slot: i32, acc: &mut (bool, bool)) {
        for s in v {
            if s.slot == slot {
                acc.0 = true;
                acc.1 |= !s.off;
            } else {
                scan(&s.dmods, slot, acc);
            }
        }
    }
    let mut acc = (false, false);
    for ps in t.params.values().filter(|p| p.sel) {
        scan(&ps.srcs, slot, &mut acc);
    }
    acc.0 && !acc.1
}

/// Coupe (ou rallume) chaque lien de la source. Rend le nombre change.
pub fn set_muted(t: &mut Track, slot: i32, off: bool) -> usize {
    let mut n = 0;
    for s in links_of(t, slot) {
        if s.off != off {
            s.off = off;
            n += 1;
        }
    }
    n
}

// ---------------------------------------------------------------------------
// La migration d'une piste vers ses formes
// ---------------------------------------------------------------------------

/// Un slot de la banque d'avant a reprendre.
#[derive(Clone, Debug, PartialEq)]
pub struct OldLfo {
    /// Le slot de la banque (1..8).
    pub slot: u8,
    pub lfo: Lfo,
    /// Son nom (un LFO de la piste d'avant, `CPS_TMODS`).
    pub name: Option<String>,
    /// La copie d'un global (`CPS_MODMAP` d'avant).
    pub global: Option<u32>,
}

/// Une enveloppe d'avant a reprendre.
#[derive(Clone, Debug, PartialEq)]
pub struct OldEnv {
    /// ENV n (1..4).
    pub n: u8,
    pub env: Env,
    pub name: Option<String>,
    /// ENV 1 copiait l'ampli de CP Source.
    pub follow_amp: bool,
}

/// Ce qu'une piste migree devient.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ToShapes {
    /// Ses modulateurs : ses formes, puis ses sources de note d'avant.
    pub own: TrackMods,
    /// Ses copies des globaux.
    pub map: SlotMap,
    /// Les numeros d'avant vers ceux des formes.
    pub codes: CodeMap,
    /// Les formes a ecrire dans le JSFX Shapes : (slot 1..16, forme,
    /// allumee).
    pub write: Vec<(u8, Shape, bool)>,
    /// Ce qui ne s'est pas repris exactement (une ligne par source).
    pub approx: Vec<String>,
}

/// LA MIGRATION D'UNE PISTE (pure, idempotente par construction : une piste
/// sans LFO ni enveloppe d'avant ne change pas). Chaque slot de la banque
/// (`lfos` : allume, a elle, la copie d'un global, ou lu par un lien) et
/// chaque enveloppe (`envs` : lue par un lien ou a elle) devient une forme
/// dans un slot libre du JSFX Shapes (ni a `own`, ni a `map`, ni dans
/// `busy`), avec son nom. Une copie d'un global prend la forme du global
/// (`globals`). Les sources de note d'avant (`notes`) restent. `bar`,
/// `tempo` : ceux du projet.
#[allow(clippy::too_many_arguments)]
pub fn to_shapes(
    lfos: &[(OldLfo, bool)],
    envs: &[OldEnv],
    notes: &[(i32, String)],
    globals: &Mods,
    own: &TrackMods,
    map: &SlotMap,
    busy: &[u8],
    bar: f64,
    tempo: f64,
) -> ToShapes {
    let mut out = ToShapes {
        own: own.clone(),
        map: map.clone(),
        ..ToShapes::default()
    };
    let mut taken: Vec<u8> = busy.to_vec();
    taken.extend(own.shape_slots());
    taken.extend(map.pairs.iter().map(|p| p.1));
    let next = |taken: &mut Vec<u8>| -> Option<u8> {
        let s = (1..=shapes::SLOTS as u8).find(|s| !taken.contains(s))?;
        taken.push(s);
        Some(s)
    };
    let note = |who: &str, c: &Conv, out: &mut ToShapes| {
        for a in &c.approx {
            out.approx.push(format!("{who}: {a}"));
        }
    };
    for (o, lit) in lfos {
        let old = o.slot as i32;
        // Une copie d'un global : la copie de la forme globale.
        if let Some(id) = o.global.filter(|id| globals.get(*id).is_some()) {
            let s = match out.map.slot_of(id) {
                Some(s) => s,
                None => match next(&mut taken) {
                    Some(s) => {
                        out.map.pairs.push((id, s));
                        s
                    }
                    None => {
                        out.approx.push(format!("global {id}: no free shape slot"));
                        continue;
                    }
                },
            };
            let g = globals.get(id).map(|m| m.shape.clone()).unwrap_or_default();
            out.write.push((s, as_global(g, id), *lit));
            out.codes.add(old, shapes::code(s as usize));
            continue;
        }
        let Some(s) = next(&mut taken) else {
            out.approx.push(format!("LFO {old}: no free shape slot"));
            continue;
        };
        let c = lfo_shape(&o.lfo, bar);
        let name = o.name.clone().unwrap_or_else(|| out.own.next_name("LFO"));
        note(&name, &c, &mut out);
        out.own.add_named(s, &name, c.shape.clone());
        out.write.push((s, c.shape, *lit));
        out.codes.add(old, shapes::code(s as usize));
    }
    for e in envs {
        let old = 200 + e.n as i32;
        let Some(s) = next(&mut taken) else {
            out.approx.push(format!("ENV {}: no free shape slot", e.n));
            continue;
        };
        let c = env_shape(&e.env, bar, tempo);
        let name = e.name.clone().unwrap_or_else(|| format!("ENV {}", e.n));
        note(&name, &c, &mut out);
        out.own.add_named(s, &name, c.shape.clone());
        if let Some(m) = out.own.get_mut(shapes::code(s as usize)) {
            m.follow_amp = e.follow_amp;
        }
        out.write.push((s, c.shape, true));
        out.codes.add(old, shapes::code(s as usize));
    }
    for (slot, name) in notes {
        if out.own.add_note(*slot) {
            out.own.rename(*slot, name);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::PState;
    use cp_shape::Div;

    #[test]
    fn the_project_list_reads_back_and_converts_the_old_lines() {
        let mut m = Mods::default();
        let a = m.add("Wobble");
        let b = m.add(&m.unique_name("Wobble"));
        assert_eq!((a, b), (1, 2));
        assert_eq!(m.get(b).unwrap().name, "Wobble 2");
        assert_eq!(m.get(a).unwrap().shape.seed, 1);
        m.get_mut(a).unwrap().shape.hz = 3.5;
        m.get_mut(a).unwrap().shape.sync = None;
        m.get_mut(a).unwrap().name = "Kick | duck;".into();
        let r = Mods::from_text(&m.to_text());
        assert_eq!(r.list.len(), 2);
        assert_eq!(r.get(a).unwrap().name, "Kick   duck");
        assert_eq!(r.get(a).unwrap().shape, m.get(a).unwrap().shape);
        assert_eq!(r.get(b).unwrap().color, 1);
        // Une ligne d'avant les formes (les normalises d'un slot) : gardee,
        // puis convertie en boucle, graine = son numero.
        let mut old = Mods::from_text(&format!(
            "7|2|Old|{}\n",
            crate::mods_old::fresh_vals()
                .iter()
                .map(|v| v.to_string())
                .collect::<Vec<_>>()
                .join(";")
        ));
        assert!(old.list[0].old.is_some());
        // Tant qu'elle n'est pas convertie, elle se reecrit telle quelle.
        assert_eq!(Mods::from_text(&old.to_text()), old);
        let notes = old.convert_old(4.0);
        assert_eq!(notes.len(), 1);
        let g = &old.list[0];
        assert!(g.old.is_none() && g.shape.mode == Mode::Loop && g.shape.seed == 7);
        assert_eq!(g.shape.sync, Some(Div::BAR));
        assert!(old.convert_old(4.0).is_empty());
        assert!(Mods::from_text("0|0|x|1\nabc\n").list.is_empty());
    }

    #[test]
    fn a_shape_is_named_after_its_place() {
        let mut t = TrackMods::default();
        assert_eq!(t.add_shape(3, Shape::default()).as_deref(), Some("Shape 3"));
        assert_eq!(
            t.add_shape(1, Preset::Adsr.shape()).as_deref(),
            Some("Shape 1")
        );
        assert!(t.add_shape(1, Shape::default()).is_none());
        assert!(t.remove(303));
        assert_eq!(t.add_shape(5, Shape::default()).as_deref(), Some("Shape 5"));
        assert_eq!(t.shape_slots(), vec![1, 5]);
        assert_eq!(t.get(305).unwrap().color, 4);
        assert_eq!(t.shape(301).unwrap().mode, Mode::Sustain);
        // Les sources de note : chacune une fois.
        assert_eq!(t.missing_notes(), vec![231, 232, 233, 234]);
        assert!(t.add_note(232) && !t.add_note(232) && !t.add_note(240));
        assert!(t.wants_notes());
        // Un nom deja pris devient « Shape n ».
        assert!(t.add_named(9, "Shape 1", Shape::default()));
        assert_eq!(t.get(309).unwrap().name, "Shape 9");
        // Un dessin neuf cesse de suivre l'ampli ; un reglage, non.
        t.get_mut(301).unwrap().follow_amp = true;
        let mut s = t.shape(301).unwrap().clone();
        s.amount = 0.5;
        assert!(t.set_shape(301, s.clone(), false));
        assert!(t.get(301).unwrap().follow_amp);
        s.set_points(&Preset::Pluck.points());
        assert!(t.set_shape(301, s, true));
        assert!(!t.get(301).unwrap().follow_amp);
        // Relue telle quelle (triee par source).
        t.get_mut(305).unwrap().follow_amp = true;
        assert!(t.rename(305, "Wob|ble"));
        let r = TrackMods::from_text(&t.to_text());
        assert_eq!(r, t);
        assert_eq!(r.get(305).unwrap().name, "Wob ble");
        // Ignores : une source qu'une piste ne tient pas, un double, une
        // forme illisible.
        let r = TrackMods::from_text(
            "221|0||SEQ|\n1|0||LFO|\n232|1||VEL|\n232|1||X|\n302|0||Y|garbage\n",
        );
        assert_eq!(r.list.len(), 1);
    }

    #[test]
    fn the_takeover_names_shape_n_and_a_new_shape_finds_a_free_slot() {
        let mut t = TrackMods::default();
        let mut map = SlotMap::default();
        map.pairs.push((9, 2));
        // Les slots 2 (un global), 3 et 6 sont allumes ; VEL est lue.
        assert!(t.adopt(&[6, 3, 2], &map, &[232, 221, 307], &|_| Shape::default()));
        assert_eq!(t.get(303).unwrap().name, "Shape 3");
        assert_eq!(t.get(306).unwrap().name, "Shape 6");
        assert!(!t.has(302) && !t.has(307) && t.has(232));
        assert!(!t.adopt(&[6, 3, 2], &map, &[232], &|_| Shape::default()));
        // 1 a la piste, 2 a un global, 3 allume ; 4 a encore des liens.
        let mut own = TrackMods::default();
        own.add_shape(1, Shape::default());
        assert_eq!(free_slot(&own, &map, &[3], &[304], false), Some(5));
        for s in 5..=16 {
            own.add_shape(s, Shape::default());
        }
        assert_eq!(free_slot(&own, &map, &[3], &[304], false), Some(4));
        assert_eq!(free_slot(&own, &map, &[3], &[304], true), Some(4));
        own.add_shape(4, Shape::default());
        assert_eq!(free_slot(&own, &map, &[3], &[304], false), None);
        assert_eq!(SlotMap::from_text("1:16,2:17,3:16").pairs, vec![(1, 16)]);
    }

    #[test]
    fn four_places_always_wait_in_shapes() {
        // Une piste neuve : quatre places vides ; elles se remplissent, la
        // cinquieme forme s'ajoute apres.
        assert_eq!(idle_slots(&[], &[]), [1, 2, 3, 4]);
        assert_eq!(idle_slots(&[2], &[]), [1, 3, 4]);
        assert!(idle_slots(&[1, 2, 3, 4], &[]).is_empty());
        // Une des quatre retiree, meme avec d'autres apres : elle attend de
        // nouveau.
        assert_eq!(idle_slots(&[1, 3, 4, 5, 6], &[]), [2]);
        // Une piste d'avant : un global tient la place 1 ; quatre formes ou
        // places quand meme.
        assert_eq!(idle_slots(&[], &[1]), [2, 3, 4, 5]);
        assert_eq!(idle_slots(&[3], &[1, 2, 5]), [4, 6, 7]);
        // Une forme neuve prend la premiere place vide ; la copie d'un global
        // laisse les quatre a SHAPES tant qu'elle le peut.
        let (mut own, map) = (TrackMods::default(), SlotMap::default());
        own.add_shape(2, Shape::default());
        assert_eq!(free_slot(&own, &map, &[], &[], false), Some(1));
        assert_eq!(free_slot(&own, &map, &[], &[], true), Some(5));
        for s in 5..=16 {
            own.add_shape(s, Shape::default());
        }
        assert_eq!(free_slot(&own, &map, &[], &[], true), Some(1));
    }

    #[test]
    fn an_idle_place_says_the_name_its_shape_will_have() {
        // Le nom de la place 3, puis celui de la forme qui y nait.
        assert_eq!(shape_name(&[], 3), "Shape 3");
        // Une piste d'avant (la forme de la place 2 s'appelle « Shape 1 ») :
        // la place 1 n'en prend ni le nom, ni celui d'une autre place vide.
        let mut t = TrackMods::default();
        t.add_named(2, "Shape 1", Shape::default());
        let own = [(2, "Shape 1")];
        assert_eq!(shape_name(&own, 1), "Shape 2");
        assert_eq!(shape_name(&own, 3), "Shape 3");
        assert_eq!(t.add_shape(1, Shape::default()).as_deref(), Some("Shape 2"));
        // Un nom choisi ne deplace pas les autres.
        assert!(t.rename(302, "Wob"));
        assert_eq!(t.add_shape(4, Shape::default()).as_deref(), Some("Shape 4"));
    }

    fn linked_track() -> Track {
        let mut t = Track::default();
        let mut a = PState::default();
        a.add_source(303).unwrap();
        a.add_source(231).unwrap();
        a.srcs[1].depth = -0.4;
        a.srcs[1].dmods.push(Src::new(303, 0.2));
        t.params.insert("{A}#1".into(), a);
        let mut b = PState::default();
        b.add_source(231).unwrap();
        t.params.insert("{A}#2".into(), b);
        t.pad.src_y = 231;
        t
    }

    #[test]
    fn a_removed_shape_leaves_nothing_on_its_settings() {
        // L'amount de la forme 2 mene par une autre : la forme retiree, plus
        // rien ne le mene ; la forme 3 garde le sien.
        let mut t = Track::default();
        let key = |n: usize| crate::model::pkey("{H}", shapes::p(n, shapes::Field::Amount));
        for n in [2, 3] {
            let mut ps = PState::default();
            ps.add_source(301).unwrap();
            t.params.insert(key(n), ps);
        }
        release_settings(&mut t, "{H}", 2);
        assert!(!t.params[&key(2)].sel && t.params[&key(2)].srcs.is_empty());
        assert!(t.params[&key(3)].sel);
        assert_eq!(used_sources(&t), vec![301]);
    }

    #[test]
    fn a_source_mutes_and_releases() {
        let mut t = linked_track();
        assert_eq!(used_sources(&t), vec![231, 303]);
        assert!(!muted(&t, 231) && !muted(&t, 305));
        assert_eq!(set_muted(&mut t, 231, true), 2);
        assert!(muted(&t, 231) && !muted(&t, 303));
        assert_eq!(set_muted(&mut t, 231, false), 2);
        assert_eq!(release(&mut t, 231), 3);
        assert_eq!(t.pad.src_y, 0);
        let mut u = linked_track();
        assert_eq!(release(&mut u, 303), 2);
        let a = &u.params["{A}#1"];
        assert_eq!(a.srcs[0].slot, 231);
        assert!((a.range - 0.4).abs() < 1e-9 && a.inv);
    }

    #[test]
    fn an_old_track_becomes_its_shapes_with_the_same_links() {
        let mut globals = Mods::default();
        let g = globals.add("Wobble");
        globals.get_mut(g).unwrap().shape.hz = 2.5;
        let lfos = vec![
            (
                OldLfo {
                    slot: 2,
                    lfo: Lfo {
                        shape: 2,
                        ..Lfo::default()
                    },
                    name: Some("Sweep".into()),
                    global: None,
                },
                true,
            ),
            (
                OldLfo {
                    slot: 5,
                    lfo: Lfo::default(),
                    name: None,
                    global: Some(g),
                },
                true,
            ),
            // Eteint mais lu par un lien : repris eteint (le lien lit son
            // neutre).
            (
                OldLfo {
                    slot: 7,
                    lfo: Lfo {
                        on: false,
                        mode: 1,
                        ..Lfo::default()
                    },
                    name: None,
                    global: None,
                },
                false,
            ),
        ];
        let envs = vec![OldEnv {
            n: 1,
            env: Env::of_amp(&[]),
            name: Some("ENV 1".into()),
            follow_amp: true,
        }];
        let notes = vec![(232, "VEL".to_string())];
        // Le slot 1 du JSFX est deja allume (rien a lui) : il est evite.
        let r = to_shapes(
            &lfos,
            &envs,
            &notes,
            &globals,
            &TrackMods::default(),
            &SlotMap::default(),
            &[1],
            4.0,
            120.0,
        );
        assert_eq!(
            r.codes.pairs,
            vec![(2, 302), (5, 303), (7, 304), (201, 305)]
        );
        assert_eq!(r.own.get(302).unwrap().name, "Sweep");
        assert_eq!(r.own.get(304).unwrap().name, "LFO 1");
        assert!(r.own.get(305).unwrap().follow_amp);
        assert_eq!(r.own.shape(305).unwrap().mode, Mode::Sustain);
        assert!(r.own.has(232) && !r.own.has(303));
        assert_eq!(r.map.pairs, vec![(g, 3)]);
        // La copie du global : sa forme, sa graine.
        let copy = &r.write.iter().find(|w| w.0 == 3).unwrap().1;
        assert_eq!((copy.hz, copy.seed), (2.5, g));
        assert!(!r.write.iter().find(|w| w.0 == 4).unwrap().2, "eteint");
        assert!(r.approx.iter().any(|a| a.starts_with("LFO 1: One-shot")));
        // Les liens suivent la table, profondeurs et liens sur liens.
        let mut t = Track::default();
        let mut a = PState::default();
        a.add_source(2).unwrap();
        a.add_source(201).unwrap();
        a.srcs[1].dmods.push(Src::new(5, 0.3));
        t.params.insert("{A}#1".into(), a.clone());
        r.codes.apply(&mut t);
        let b = &t.params["{A}#1"];
        assert_eq!(
            (b.srcs[0].slot, b.srcs[1].slot, b.srcs[1].dmods[0].slot),
            (302, 305, 303)
        );
        assert_eq!(
            (b.range, b.srcs[1].depth, b.srcs[1].dmods[0].depth),
            (a.range, a.srcs[1].depth, 0.3)
        );
        // IDEMPOTENTE : une piste deja migree (plus rien d'avant) ne change
        // pas.
        let again = to_shapes(&[], &[], &[], &globals, &r.own, &r.map, &[], 4.0, 120.0);
        assert_eq!((again.own, again.map), (r.own.clone(), r.map.clone()));
        assert!(again.write.is_empty() && again.codes.pairs.is_empty());
    }

    #[test]
    fn a_global_plays_the_same_value_on_every_track() {
        use cp_shape::{Clock, Edge, Preset, Runner};
        // Un global au hasard (une valeur tiree par cycle, rejointe en S),
        // cale sur la noire : ses copies sur deux pistes ont la meme forme et
        // la meme graine (celle du global).
        let mut list = Mods::default();
        let id = list.add("Drift");
        let mut s = Preset::RandomSmooth.shape();
        s.sync = cp_shape::Div::from_name("1/4");
        list.get_mut(id).unwrap().shape = as_global(s, id);
        let back = Mods::from_text(&list.to_text());
        let g = back.get(id).unwrap().shape.clone();
        assert_eq!(g.seed, id);
        // Deux pistes : des blocs de 64 et de 100, une note sur l'une (une
        // boucle ne l'entend pas), le transport en marche depuis la noire 2.
        let mut a = Runner::new(g.clone());
        let mut b = Runner::new(g.clone());
        let sr = 48000.0;
        let bps = 120.0 / (60.0 * sr);
        let clock = |frame: u32| Clock {
            srate: sr,
            tempo: 120.0,
            bar: 4.0,
            playing: true,
            beat: 2.0 + frame as f64 * bps,
        };
        let (mut fa, mut fb) = (0u32, 0u32);
        let mut seen = Vec::new();
        while fa < 96_000 {
            a.block(&clock(fa), 64, &[(10, Edge::Strike)]);
            fa += 64;
            while fb < fa {
                b.block(&clock(fb), 100, &[]);
                fb += 100;
            }
            if fa == fb {
                // Le meme instant : la meme valeur (aux arrondis pres).
                assert!((a.output() - b.output()).abs() < 1e-12, "{fa}");
                seen.push(a.output());
            }
        }
        seen.sort_by(f64::total_cmp);
        seen.dedup_by(|x, y| (*x - *y).abs() < 1e-6);
        assert!(seen.len() > 20, "elle bouge : {}", seen.len());
    }

    #[test]
    fn the_amp_has_its_place_among_the_shapes() {
        // Une piste vide : la premiere place ; elle ne bouge pas en naissant.
        assert_eq!(amp_place(&[], &[]), Some((1, false)));
        let mut t = TrackMods::default();
        assert!(t.add_amp(1, Shape::default()));
        let m = t.get(301).unwrap();
        assert!(m.follow_amp && m.name == "AMP");
        assert_eq!(amp_place(&[(1, true)], &[]), Some((1, true)));
        assert!(!t.add_amp(1, Shape::default()));
        // L'ENV 1 d'avant en est une, ou qu'elle soit.
        assert_eq!(amp_place(&[(1, false), (6, true)], &[2]), Some((6, true)));
        // Les quatre places prises : la suivante ; seize : plus rien.
        let own: Vec<_> = (1..=4).map(|n| (n, false)).collect();
        assert_eq!(amp_place(&own, &[5]), Some((6, false)));
        let own: Vec<_> = (1..=16).map(|n| (n, false)).collect();
        assert_eq!(amp_place(&own, &[]), None);
        // Redessinee, elle n'est plus l'ampli : une autre peut naitre, sous
        // un autre nom.
        t.set_shape(301, Preset::Saw.shape(), true);
        assert!(!t.get(301).unwrap().follow_amp);
        assert!(t.add_amp(2, Shape::default()));
        assert_eq!(t.get(302).unwrap().name, "Shape 2");
    }

    #[test]
    fn env1_follows_the_source_amp_until_redrawn() {
        use cp_source::{PARAMS, p};
        // L'ampli par defaut de CP Source, puis une attaque plus lente : la
        // forme suivie change avec lui, au meme son que l'ENV 1 d'avant (la
        // copie `convert::amp_mirror`).
        let mut src: Vec<f64> = PARAMS.iter().map(|d| d.1).collect();
        let a = env_shape(&Env::of_amp(&src), 4.0, 120.0).shape;
        src[p::ATTACK] = 0.6;
        let b = env_shape(&Env::of_amp(&src), 4.0, 120.0).shape;
        assert_ne!(a.points(), b.points());
        let mirror = crate::convert::amp_mirror(&src);
        let e = Env::of_amp(&src);
        assert_eq!(e.atk, mirror[1].1);
        assert_eq!(b.mode, Mode::Sustain);
        // La piste la suit ; un dessin neuf (un preset) l'arrete ; un
        // reglage (amount) non.
        let mut t = TrackMods::default();
        t.add_named(4, "ENV 1", a.clone());
        t.get_mut(304).unwrap().follow_amp = true;
        let mut s = b.clone();
        s.amount = 0.7;
        assert!(t.set_shape(304, s.clone(), false));
        assert!(t.get(304).unwrap().follow_amp);
        Preset::Pluck.apply(&mut s);
        assert!(t.set_shape(304, s, true));
        assert!(!t.get(304).unwrap().follow_amp);
        // Relue, la marque tient.
        t.get_mut(304).unwrap().follow_amp = true;
        assert!(
            TrackMods::from_text(&t.to_text())
                .get(304)
                .unwrap()
                .follow_amp
        );
    }
}
