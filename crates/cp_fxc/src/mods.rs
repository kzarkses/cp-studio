//! LES MODULATEURS (la WorkStation, 21 decembre) : un modulateur appartient
//! a SA piste ; un LFO peut devenir global sur demande.
//!
//! - [`TrackMods`] : les modulateurs d'une piste (`P_EXT:CPS_TMODS`) : ses
//!   LFO (les slots de SA banque `CP_Mod LFO`), ses enveloppes (ENV 1-4 du
//!   JSFX Notes), ses sources de note (NOTE, VEL, RAND, OCT). Un nom, une
//!   couleur ; la numerotation est celle de la piste (« LFO 1 » d'abord).
//! - [`Mods`] : les modulateurs GLOBAUX du projet (ProjExtState), des LFO
//!   seulement : un nom, une couleur, ses reglages (ceux d'un slot de
//!   `CP_Mod LFO`), une graine. Sur chaque piste qui s'en sert, une COPIE
//!   vit dans un slot de la banque de la piste (REAPER ne lie un parametre
//!   qu'a un effet de sa propre chaine) ; toutes les copies ont les memes
//!   reglages et la meme graine, donc la meme valeur (la phase libre repart
//!   a chaque Play, le hasard est hache du numero de cycle et de la graine).
//! - [`SlotMap`] : sur une piste, quel global tient quel slot
//!   (`P_EXT:CPS_MODMAP`).
//! - [`migrate_track`] / [`migrate_project`] : un projet d'avant (tous les
//!   modulateurs dans le projet, partages) passe au modele par piste.
//!
//! Une enveloppe ou une source de note suit les notes de SA piste : elle
//! n'est jamais globale. Une piste porte 8 LFO a la fois (une banque).

use crate::model::{Src, Track};
use crate::slots::{Band, band_of, bank};

/// La section de projet (ProjExtState) et sa cle.
pub const SECTION: &str = "CPS_MODS";
pub const KEY: &str = "list";
/// La cle de piste (`P_EXT`) de la table global -> slot.
pub const MAP_KEY: &str = "CPS_MODMAP";
/// La cle de piste (`P_EXT`) des modulateurs de la piste ([`TrackMods`]).
pub const TRACK_KEY: &str = "CPS_TMODS";
/// La cle de projet de la version du modele : [`VERSION`], les modulateurs
/// appartiennent a leur piste et la liste du projet ne garde que les
/// globaux (absente : un projet d'avant, a migrer).
pub const VERSION_KEY: &str = "v";
pub const VERSION: &str = "2";
/// La cle de projet de la table des globaux repris de la banque cachee
/// « CP MOD » d'avant : `slot:id,slot:id` (slot 101..108).
pub const GLOBAL_KEY: &str = "global";

/// Les reglages qu'une copie recoit : les curseurs d'un slot de la banque,
/// dans cet ordre (allume, forme, vitesse, synchro, phase, lissage, courbe,
/// mode, polarite, source du S&H, les 4 mots des pas, le nombre de pas).
pub const SETTINGS: usize = 15;

/// Les curseurs du slot `i` (1..8) qui portent ses reglages, dans l'ordre
/// de [`SETTINGS`].
pub fn slot_params(i: usize) -> [usize; SETTINGS] {
    [
        bank::on(i),
        bank::shape(i),
        bank::rate(i),
        bank::sync(i),
        bank::phase(i),
        bank::slew(i),
        bank::curve(i),
        bank::mode(i),
        bank::uni(i),
        bank::sh(i),
        bank::steps(i, 0),
        bank::steps(i, 1),
        bank::steps(i, 2),
        bank::steps(i, 3),
        bank::len(i),
    ]
}

/// Le curseur de la graine du slot `i` (le hasard partage des copies).
pub fn seed_param(i: usize) -> usize {
    147 + i - 1
}

/// Un modulateur du projet.
#[derive(Clone, Debug, PartialEq)]
pub struct Modulator {
    /// Jamais 0 ; c'est aussi sa graine.
    pub id: u32,
    pub name: String,
    /// Le rang de sa couleur (la palette des sources).
    pub color: u8,
    /// Ses reglages, en valeurs NORMALISEES des curseurs ([`slot_params`]).
    pub vals: [f64; SETTINGS],
}

impl Modulator {
    /// Un LFO neuf : un sinus allume, cale sur la mesure (une mesure),
    /// bipolaire, sans lissage ni courbe (les normalises des curseurs de
    /// `CP_Mod LFO`). Cale sur la mesure, ses copies tournent ensemble.
    pub fn fresh(id: u32, name: &str, color: u8) -> Modulator {
        Modulator {
            id,
            name: name.to_string(),
            color,
            vals: fresh_vals(),
        }
    }
}

/// Les reglages d'un LFO neuf (normalises, dans l'ordre de [`SETTINGS`]) :
/// un sinus allume, cale sur la mesure, bipolaire, sans lissage ni courbe.
pub fn fresh_vals() -> [f64; SETTINGS] {
    // La vitesse (1 Hz) d'un curseur `:log` 0,01..20 Hz.
    let rate = (1.0f64 / 0.01).ln() / (20.0f64 / 0.01).ln();
    // Les pas par defaut du JSFX (8255455 sur 2^24 - 1).
    let st = 8_255_455.0 / 16_777_215.0;
    [
        1.0, 0.0, rate, 0.5, 0.0, 0.0, 0.5, 0.0, 0.0, 0.0, st, st, st, st, 1.0,
    ]
}

/// La liste des modulateurs du projet.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mods {
    pub list: Vec<Modulator>,
}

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

impl Mods {
    /// Une ligne par modulateur : `id|couleur|nom|v0;v1;...`.
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        for m in &self.list {
            let vals: Vec<String> = m.vals.iter().map(|v| format!("{v}")).collect();
            out.push_str(&format!(
                "{}|{}|{}|{}\n",
                m.id,
                m.color,
                clean(&m.name),
                vals.join(";")
            ));
        }
        out
    }

    pub fn from_text(s: &str) -> Mods {
        let mut list = Vec::new();
        for l in s.lines() {
            let mut it = l.splitn(4, '|');
            let (Some(id), Some(col), Some(name), Some(vals)) =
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
            let mut v = [0.0; SETTINGS];
            for (k, x) in vals.split(';').take(SETTINGS).enumerate() {
                v[k] = x.trim().parse::<f64>().unwrap_or(0.0);
            }
            list.push(Modulator {
                id,
                name: name.to_string(),
                color: col.trim().parse().unwrap_or(0),
                vals: v,
            });
        }
        Mods { list }
    }

    pub fn get(&self, id: u32) -> Option<&Modulator> {
        self.list.iter().find(|m| m.id == id)
    }

    pub fn get_mut(&mut self, id: u32) -> Option<&mut Modulator> {
        self.list.iter_mut().find(|m| m.id == id)
    }

    /// Un modulateur neuf (sa graine : un numero jamais pris).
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

/// Sur une piste : quel global tient quel slot de la banque (1..8).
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
            if id == 0 || !(1..=8).contains(&slot) || pairs.iter().any(|q| q.0 == id || q.1 == slot)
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

    /// Le slot du modulateur `id` sur cette piste : le sien, ou le premier
    /// libre (ni pris par un modulateur, ni dans `busy` : un slot que la
    /// piste utilise deja autrement). Rien : la banque est pleine.
    pub fn place(&mut self, id: u32, busy: &[u8]) -> Option<u8> {
        if let Some(s) = self.slot_of(id) {
            return Some(s);
        }
        let s = (1..=8u8).find(|s| self.id_of(*s).is_none() && !busy.contains(s))?;
        self.pairs.push((id, s));
        Some(s)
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

/// Les categories du panneau, dans leur ordre (la maquette : LFO,
/// ENVELOPES, SEQUENCER, NOTES, GLOBAL).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cat {
    Lfo,
    Env,
    Seq,
    Note,
    Global,
}

impl Cat {
    pub const ALL: [Cat; 5] = [Cat::Lfo, Cat::Env, Cat::Seq, Cat::Note, Cat::Global];

    /// Le titre de sa tete.
    pub fn title(self) -> &'static str {
        match self {
            Cat::Lfo => "LFO",
            Cat::Env => "ENVELOPES",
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
            Band::Lfo(_) => Some(Cat::Lfo),
            Band::Env(_) => Some(Cat::Env),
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
        Some(Band::Lfo(n)) => format!("LFO {n}"),
        Some(Band::Env(n)) => format!("ENV {n}"),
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

/// Un modulateur de la piste : sa source (1..8 un LFO de la banque de la
/// piste, 201..204 une enveloppe du JSFX Notes, 231..234 une source de
/// note), son nom, le rang de sa couleur.
#[derive(Clone, Debug, PartialEq)]
pub struct Own {
    pub slot: i32,
    pub name: String,
    pub color: u8,
}

/// Les modulateurs d'une piste (une piste neuve n'en a aucun).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrackMods {
    pub list: Vec<Own>,
}

/// Une source qu'une piste peut tenir en propre.
fn ownable(slot: i32) -> bool {
    matches!(
        band_of(slot),
        Some(Band::Lfo(_)) | Some(Band::Env(_)) | Some(Band::Note(_))
    )
}

impl TrackMods {
    /// Une ligne par modulateur : `source|couleur|nom`.
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        for m in &self.list {
            out.push_str(&format!("{}|{}|{}\n", m.slot, m.color, clean(&m.name)));
        }
        out
    }

    /// Relu ; une source en double ou qu'une piste ne tient pas est ignoree.
    pub fn from_text(s: &str) -> TrackMods {
        let mut list: Vec<Own> = Vec::new();
        for l in s.lines() {
            let mut it = l.splitn(3, '|');
            let (Some(slot), Some(col), Some(name)) = (it.next(), it.next(), it.next()) else {
                continue;
            };
            let Ok(slot) = slot.trim().parse::<i32>() else {
                continue;
            };
            if !ownable(slot) || list.iter().any(|m| m.slot == slot) {
                continue;
            }
            let name = name.trim();
            list.push(Own {
                slot,
                name: if name.is_empty() {
                    default_name(slot)
                } else {
                    name.to_string()
                },
                color: col.trim().parse().unwrap_or(0),
            });
        }
        TrackMods { list }
    }

    pub fn get(&self, slot: i32) -> Option<&Own> {
        self.list.iter().find(|m| m.slot == slot)
    }

    pub fn has(&self, slot: i32) -> bool {
        self.get(slot).is_some()
    }

    /// Les slots de la banque que ses LFO tiennent.
    pub fn lfo_slots(&self) -> Vec<u8> {
        self.list
            .iter()
            .filter(|m| (1..=8).contains(&m.slot))
            .map(|m| m.slot as u8)
            .collect()
    }

    /// Ses enveloppes.
    pub fn env_count(&self) -> usize {
        self.list
            .iter()
            .filter(|m| (201..=204).contains(&m.slot))
            .count()
    }

    /// Les sources de note qu'elle n'a pas encore (231..234).
    pub fn missing_notes(&self) -> Vec<i32> {
        (231..=234).filter(|s| !self.has(*s)).collect()
    }

    /// Le JSFX Notes doit-il rester sur la piste ? Ses sources de note le
    /// demandent ; ses enveloppes aussi, sauf sur une piste d'avant dont le
    /// Sound Gen les porte encore (`sound_gen`).
    pub fn wants_notes(&self, sound_gen: bool) -> bool {
        self.list.iter().any(|m| {
            matches!(band_of(m.slot), Some(Band::Note(_)))
                || (!sound_gen && matches!(band_of(m.slot), Some(Band::Env(_))))
        })
    }

    /// Le prochain « base n » de la piste.
    pub fn next_name(&self, base: &str) -> String {
        next_numbered(self.list.iter().map(|m| m.name.as_str()), base)
    }

    /// Un LFO neuf dans le slot `slot` (1..8) : « LFO n », la couleur du
    /// slot. Rend son nom.
    pub fn add_lfo(&mut self, slot: u8) -> String {
        let name = self.next_name("LFO");
        self.push(slot as i32, name.clone());
        name
    }

    /// Un LFO qui garde son nom (un global rendu a sa piste) ; un nom deja
    /// pris sur la piste devient « LFO n ». Faux si le slot est deja a elle.
    pub fn add_named(&mut self, slot: u8, name: &str) -> bool {
        if !(1..=8).contains(&slot) || self.has(slot as i32) {
            return false;
        }
        let name = clean(name);
        let name = if name.is_empty() || self.list.iter().any(|m| m.name == name) {
            self.next_name("LFO")
        } else {
            name
        };
        self.push(slot as i32, name);
        true
    }

    /// La premiere enveloppe que la piste n'a pas (aucune : elle a les 4).
    pub fn add_env(&mut self) -> Option<i32> {
        let s = (201..=204).find(|s| !self.has(*s))?;
        self.push(s, default_name(s));
        Some(s)
    }

    /// Une source de note (231..234) ; faux si elle l'a deja.
    pub fn add_note(&mut self, slot: i32) -> bool {
        if !(231..=234).contains(&slot) || self.has(slot) {
            return false;
        }
        self.push(slot, default_name(slot));
        true
    }

    fn push(&mut self, slot: i32, name: String) {
        if self.has(slot) || !ownable(slot) {
            return;
        }
        // La couleur du slot (celle des anneaux et des fils).
        let color = match band_of(slot) {
            Some(Band::Lfo(n)) | Some(Band::Env(n)) | Some(Band::Note(n)) => n - 1,
            _ => 0,
        };
        self.list.push(Own { slot, name, color });
        self.list.sort_by_key(|m| m.slot);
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

    /// LA REPRISE : un slot allume (`lit`) qui n'est ni a elle ni a un
    /// global (`map`) devient « LFO n » (jamais le nom de sa forme) ; une
    /// enveloppe ou une source de note que ses liens lisent (`used`) devient
    /// a elle. Rend vrai si quelque chose change.
    pub fn adopt(&mut self, lit: &[u8], map: &SlotMap, used: &[i32]) -> bool {
        let mut changed = false;
        let mut lit = lit.to_vec();
        lit.sort();
        for s in lit {
            if (1..=8).contains(&s) && !self.has(s as i32) && map.id_of(s).is_none() {
                self.add_lfo(s);
                changed = true;
            }
        }
        for &u in used {
            if matches!(band_of(u), Some(Band::Env(_)) | Some(Band::Note(_))) && !self.has(u) {
                self.push(u, default_name(u));
                changed = true;
            }
        }
        changed
    }
}

/// Le slot d'un LFO neuf (ou d'une copie d'un global) : ni a un LFO de la
/// piste, ni a un global, ni allume ; un slot que des liens lisent encore
/// passe en dernier (ils se reveilleraient). Aucun : la banque est pleine.
pub fn free_slot(own: &TrackMods, map: &SlotMap, lit: &[u8], linked: &[i32]) -> Option<u8> {
    let free: Vec<u8> = (1..=8u8)
        .filter(|&s| !own.has(s as i32) && map.id_of(s).is_none() && !lit.contains(&s))
        .collect();
    free.iter()
        .copied()
        .find(|s| !linked.contains(&(*s as i32)))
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
/// interrupteur, pour une source qui n'en a pas en propre : enveloppe,
/// note, sequenceur).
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
// La migration d'un projet d'avant
// ---------------------------------------------------------------------------

/// La table des globaux repris de CP MOD : (slot 101..108, modulateur).
pub fn parse_globals(s: &str) -> Vec<(i32, u32)> {
    s.split(',')
        .filter_map(|p| {
            let (a, b) = p.split_once(':')?;
            Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
        })
        .collect()
}

pub fn globals_text(pairs: &[(i32, u32)]) -> String {
    pairs
        .iter()
        .map(|(g, id)| format!("{g}:{id}"))
        .collect::<Vec<_>>()
        .join(",")
}

/// Un nom que la reprise d'avant tirait de la forme du slot (« Sine »,
/// « Saw Up 2 ») : il devient « LFO n ».
fn shape_name(name: &str) -> bool {
    let base = match name.rsplit_once(' ') {
        Some((b, n)) if n.parse::<u32>().is_ok() => b,
        _ => name,
    };
    bank::SHAPES.contains(&base)
}

/// Ce qu'une piste migree demande encore a REAPER.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Migrated {
    /// Sa table ou ses modulateurs ont change (a ecrire).
    pub changed: bool,
    /// Les slots a eteindre : la reprise d'avant y avait fait un modulateur
    /// de rien (un slot allume par defaut, nomme d'apres sa forme, qui ne
    /// mene rien) ; allumes, ils seraient repris.
    pub off: Vec<u8>,
}

/// LA MIGRATION D'UNE PISTE : chaque modulateur du projet (`list`) qui a
/// une copie ici et n'est pas global (`globals`) devient un LFO de la piste,
/// dans le MEME slot (ses liens lisent le slot : ils ne bougent pas), avec
/// son nom (un nom de forme devient « LFO n ») et la couleur de son slot.
/// Sa paire quitte la table. Un modulateur que la reprise d'avant avait
/// nomme d'apres sa forme et qui ne mene rien ici (`used` : les sources que
/// la piste lit) etait un slot allume par defaut : il disparait et son slot
/// s'eteint. Une paire perimee (un modulateur disparu) s'oublie ; le slot,
/// s'il est allume, sera repris. Idempotente.
pub fn migrate_track(
    list: &Mods,
    globals: &[u32],
    own: &mut TrackMods,
    map: &mut SlotMap,
    used: &[i32],
) -> Migrated {
    let mut pairs = map.pairs.clone();
    pairs.sort_by_key(|p| p.1);
    let mut out = Migrated::default();
    for (id, slot) in pairs {
        if globals.contains(&id) && list.get(id).is_some() {
            continue;
        }
        map.forget(id);
        out.changed = true;
        let Some(m) = list.get(id) else {
            continue;
        };
        if own.has(slot as i32) {
            continue;
        }
        if shape_name(&m.name) && !used.contains(&(slot as i32)) {
            out.off.push(slot);
            continue;
        }
        let name = if shape_name(&m.name) || own.list.iter().any(|o| o.name == m.name) {
            own.next_name("LFO")
        } else {
            m.name.clone()
        };
        own.push(slot as i32, name);
    }
    out
}

/// LA MIGRATION DU PROJET (apres celle de chaque piste) : la liste ne garde
/// que les globaux. Rend vrai si elle change.
pub fn migrate_project(list: &mut Mods, globals: &[u32]) -> bool {
    let n = list.list.len();
    list.list.retain(|m| globals.contains(&m.id));
    list.list.len() != n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_liste_du_projet_se_relit() {
        let mut m = Mods::default();
        let a = m.add("Wobble");
        let b = m.add(&m.unique_name("Wobble"));
        assert_eq!((a, b), (1, 2));
        assert_eq!(m.get(b).unwrap().name, "Wobble 2");
        m.get_mut(a).unwrap().vals[2] = 0.375;
        m.get_mut(a).unwrap().name = "Kick | duck;".into();
        let t = m.to_text();
        let r = Mods::from_text(&t);
        assert_eq!(r.list.len(), 2);
        assert_eq!(r.get(a).unwrap().name, "Kick   duck");
        assert_eq!(r.get(a).unwrap().vals[2], 0.375);
        assert_eq!(r.get(b).unwrap().color, 1);
        // Un numero n'est jamais repris : retire, le suivant monte.
        let mut r = r;
        assert!(r.remove(b));
        assert_eq!(r.add("X"), 2);
        assert!(Mods::from_text("0|0|x|1\nabc\n").list.is_empty());
    }

    #[test]
    fn une_piste_place_ses_copies_dans_les_slots_libres() {
        let mut s = SlotMap::from_text("7:2, 9:2, x:1, 3:9, 4:1");
        // Un slot pris deux fois, un numero faux, un slot hors banque :
        // ignores.
        assert_eq!(s.pairs, vec![(7, 2), (4, 1)]);
        // Le slot 3 est deja utilise par la piste (un LFO a elle).
        assert_eq!(s.place(12, &[3]), Some(4));
        assert_eq!(s.place(12, &[3]), Some(4));
        assert_eq!(s.slot_of(7), Some(2));
        assert_eq!(s.id_of(1), Some(4));
        let t = s.to_text();
        assert_eq!(SlotMap::from_text(&t), s);
        assert_eq!(s.forget(7), Some(2));
        // Pleine : rien.
        let mut full = SlotMap::default();
        for id in 1..=8 {
            assert!(full.place(id, &[]).is_some());
        }
        assert_eq!(full.place(99, &[]), None);
        assert_eq!(slot_params(2)[0], bank::on(2));
        let f = Modulator::fresh(3, "LFO", 0);
        assert_eq!((f.vals[0], f.vals[3], f.vals[14]), (1.0, 0.5, 1.0));
        assert!((f.vals[2] - 0.6058).abs() < 1e-3);
        assert_eq!(seed_param(8), 154);
    }

    #[test]
    fn une_piste_neuve_compte_depuis_un() {
        let mut t = TrackMods::default();
        assert!(t.list.is_empty());
        assert_eq!(t.add_lfo(3), "LFO 1");
        assert_eq!(t.add_lfo(1), "LFO 2");
        // Un trou se rebouche : la numerotation repart du plus petit libre.
        assert!(t.remove(3));
        assert_eq!(t.add_lfo(5), "LFO 1");
        assert_eq!(t.lfo_slots(), vec![1, 5]);
        // La couleur est celle du slot (celle des anneaux et des fils).
        assert_eq!(t.get(5).unwrap().color, 4);
        // Les enveloppes : ENV 1..4, puis plus rien.
        assert_eq!(t.add_env(), Some(201));
        assert_eq!(t.add_env(), Some(202));
        assert!(t.remove(201));
        assert_eq!(t.add_env(), Some(201));
        assert_eq!(t.add_env(), Some(203));
        assert_eq!(t.add_env(), Some(204));
        assert_eq!(t.add_env(), None);
        assert_eq!(t.env_count(), 4);
        assert_eq!(t.get(203).unwrap().name, "ENV 3");
        // Les sources de note : chacune une fois.
        assert_eq!(t.missing_notes(), vec![231, 232, 233, 234]);
        assert!(t.add_note(232));
        assert!(!t.add_note(232));
        assert!(!t.add_note(240));
        assert_eq!(t.get(232).unwrap().name, "VEL");
        assert_eq!(t.missing_notes(), vec![231, 233, 234]);
        // Un global rendu a la piste garde son nom, sauf s'il est pris.
        let mut g = t.clone();
        assert!(g.add_named(6, "Wobble") && g.get(6).unwrap().name == "Wobble");
        assert!(g.add_named(7, "Wobble") && g.get(7).unwrap().name == "LFO 3");
        assert!(!g.add_named(6, "Other"));
        // Renommer.
        assert!(t.rename(1, "Wob|ble"));
        assert!(!t.rename(1, "  "));
        // Relue telle quelle (triee par source).
        let r = TrackMods::from_text(&t.to_text());
        assert_eq!(r, t);
        assert_eq!(r.get(1).unwrap().name, "Wob ble");
        // Une source qu'une piste ne tient pas, un double : ignores.
        let r = TrackMods::from_text("221|0|SEQ\n1|0|A\n1|0|B\n0|0|Pad\n202|1|\n");
        assert_eq!(r.list.len(), 2);
        assert_eq!(r.get(202).unwrap().name, "ENV 2");
    }

    #[test]
    fn le_jsfx_notes_suit_ce_que_la_piste_tient() {
        let mut t = TrackMods::default();
        t.add_lfo(1);
        assert!(!t.wants_notes(false));
        t.add_env();
        assert!(t.wants_notes(false));
        // Une piste d'avant : son Sound Gen porte encore les enveloppes.
        assert!(!t.wants_notes(true));
        t.add_note(233);
        assert!(t.wants_notes(true));
    }

    #[test]
    fn la_reprise_nomme_lfo_n_jamais_une_forme() {
        let mut t = TrackMods::default();
        let mut map = SlotMap::default();
        map.pairs.push((9, 2));
        // Les slots 2 (un global), 3 et 6 sont allumes ; ENV 2 et VEL sont
        // lus par des liens, comme le slot 7 (eteint : pas repris).
        assert!(t.adopt(&[6, 3, 2], &map, &[7, 202, 232, 221]));
        assert_eq!(t.get(3).unwrap().name, "LFO 1");
        assert_eq!(t.get(6).unwrap().name, "LFO 2");
        assert!(!t.has(2) && !t.has(7) && !t.has(221));
        assert!(t.has(202) && t.has(232));
        // Idempotente.
        assert!(!t.adopt(&[6, 3, 2], &map, &[7, 202, 232, 221]));
    }

    #[test]
    fn un_lfo_neuf_prend_un_slot_libre() {
        let mut own = TrackMods::default();
        own.add_lfo(1);
        let mut map = SlotMap::default();
        map.pairs.push((4, 2));
        // 1 a la piste, 2 a un global, 3 allume ; 4 a encore des liens.
        assert_eq!(free_slot(&own, &map, &[3], &[4]), Some(5));
        // Sans autre choix, un slot lie sert quand meme.
        for s in 5..=8 {
            own.add_lfo(s);
        }
        assert_eq!(free_slot(&own, &map, &[3], &[4]), Some(4));
        own.add_lfo(4);
        assert_eq!(free_slot(&own, &map, &[3], &[4]), None);
    }

    fn linked_track() -> Track {
        use crate::model::PState;
        let mut t = Track::default();
        let mut a = PState::default();
        a.add_source(3).unwrap();
        a.add_source(201).unwrap();
        a.srcs[1].depth = -0.4;
        a.srcs[1].dmods.push(Src::new(3, 0.2));
        t.params.insert("{A}#1".into(), a);
        let mut b = PState::default();
        b.add_source(201).unwrap();
        t.params.insert("{A}#2".into(), b);
        t.pad.src_y = 201;
        t
    }

    #[test]
    fn une_source_se_coupe_et_se_relache() {
        let mut t = linked_track();
        assert_eq!(used_sources(&t), vec![3, 201]);
        assert!(!muted(&t, 201));
        assert!(!muted(&t, 5), "rien a couper");
        assert_eq!(set_muted(&mut t, 201, true), 2);
        assert!(muted(&t, 201));
        assert!(!muted(&t, 3));
        assert_eq!(set_muted(&mut t, 201, false), 2);
        // Retirer ENV 1 : ses deux liens et l'axe Y du pad ; le premier lien
        // de {A}#1 (le slot 3) garde sa portee.
        assert_eq!(release(&mut t, 201), 3);
        assert_eq!(t.pad.src_y, 0);
        assert_eq!(t.params["{A}#1"].srcs.len(), 1);
        assert!(t.params["{A}#2"].srcs.is_empty());
        // Le slot 3 : son lien et son lien sur lien (deja parti avec ENV 1).
        let mut u = linked_track();
        assert_eq!(release(&mut u, 3), 2);
        // ENV 1 devient la premiere source : sa profondeur devient la portee.
        let a = &u.params["{A}#1"];
        assert_eq!(a.srcs[0].slot, 201);
        assert!((a.range - 0.4).abs() < 1e-9 && a.inv);
        assert_eq!(used_sources(&u), vec![201]);
    }

    #[test]
    fn la_migration_rend_chaque_copie_a_sa_piste() {
        let mut list = Mods::default();
        let wob = list.add("Wobble");
        let sine = list.add("Sine 2");
        let glob = list.add("Saw Up");
        let lost = list.add("Nobody");
        let globals = [glob];
        // Piste A : Wobble au slot 4, la reprise d'avant (« Sine 2 », qui
        // mene un parametre) au 1, le global au 2, une paire perimee au 6.
        let mut own_a = TrackMods::default();
        let mut map_a = SlotMap::from_text(&format!("{wob}:4,{sine}:1,{glob}:2,99:6"));
        // Piste B : Wobble au slot 7, et deja un LFO a elle (slot 1) ; la
        // reprise d'avant au 3, qui ne mene rien : un slot allume par defaut.
        let mut own_b = TrackMods::default();
        own_b.add_lfo(1);
        let mut map_b = SlotMap::from_text(&format!("{wob}:7,{sine}:3"));
        let ma = migrate_track(&list, &globals, &mut own_a, &mut map_a, &[1, 4]);
        let mb = migrate_track(&list, &globals, &mut own_b, &mut map_b, &[7]);
        assert!(ma.changed && ma.off.is_empty());
        assert_eq!(
            mb,
            Migrated {
                changed: true,
                off: vec![3]
            }
        );
        assert!(!own_b.has(3));
        // A : les memes slots (les liens les lisent), la forme devient LFO n.
        assert_eq!(own_a.get(1).unwrap().name, "LFO 1");
        assert_eq!(own_a.get(4).unwrap().name, "Wobble");
        assert_eq!(own_a.get(4).unwrap().color, 3);
        assert!(!own_a.has(2) && !own_a.has(6));
        assert_eq!(map_a.pairs, vec![(glob, 2)]);
        // B : Wobble a son slot, son LFO 1 intact.
        assert_eq!(own_b.get(7).unwrap().name, "Wobble");
        assert_eq!(own_b.get(1).unwrap().name, "LFO 1");
        assert!(map_b.pairs.is_empty());
        // Le projet ne garde que les globaux.
        assert!(migrate_project(&mut list, &globals));
        assert_eq!(list.list.len(), 1);
        assert_eq!(list.list[0].id, glob);
        assert!(list.get(lost).is_none());
        // Idempotente : une deuxieme passe ne change rien.
        let (a, ma, b, mb) = (own_a.clone(), map_a.clone(), own_b.clone(), map_b.clone());
        assert_eq!(
            migrate_track(&list, &globals, &mut own_a, &mut map_a, &[1, 4]),
            Migrated::default()
        );
        assert_eq!(
            migrate_track(&list, &globals, &mut own_b, &mut map_b, &[7]),
            Migrated::default()
        );
        assert!(!migrate_project(&mut list, &globals));
        assert_eq!((own_a, map_a, own_b, map_b), (a, ma, b, mb));
        // Sans banque CP MOD reprise : plus aucun global.
        let mut l2 = Mods::default();
        l2.add("X");
        assert!(migrate_project(&mut l2, &[]));
        assert!(l2.list.is_empty());
    }

    #[test]
    fn la_table_des_globaux_se_relit_et_les_noms_se_numerotent() {
        let p = parse_globals("101:3, 104:9,x:2,105");
        assert_eq!(p, vec![(101, 3), (104, 9)]);
        assert_eq!(parse_globals(&globals_text(&p)), p);
        let mut m = Mods::default();
        assert_eq!(m.next_name("Global"), "Global 1");
        m.add("Global 1");
        assert_eq!(m.next_name("Global"), "Global 2");
        assert_eq!(Cat::of(3), Some(Cat::Lfo));
        assert_eq!(Cat::of(222), Some(Cat::Seq));
        assert_eq!(Cat::of(101), None);
        assert_eq!(Cat::from_index(Cat::Note.index()), Some(Cat::Note));
        assert_eq!(default_name(222), "SEQ B");
        assert!(shape_name("Saw Up 3") && shape_name("S&H") && !shape_name("Wobble"));
    }
}
