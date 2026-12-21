//! LES MODULATEURS D'AVANT LES FORMES (2026-12-20/21), lus pour la
//! migration (`crate::mods::to_shapes`) : les LFO d'une piste etaient des
//! slots de SA banque `CP_Mod LFO` (`P_EXT:CPS_TMODS` : `slot|couleur|nom`,
//! 1..8 ; ENV 201..204 ; notes 231..234), les globaux des LFO du projet
//! copies dans la banque de chaque piste (`P_EXT:CPS_MODMAP` : `id:slot`).
//! Plus tot encore (v1), tous les modulateurs etaient dans le projet :
//! [`migrate_track`] / [`migrate_project`] les rendent a leur piste.
//!
//! Rien ici n'ecrit un modele d'aujourd'hui : on lit, on convertit.

use crate::mods::{Mods, SlotMap};
use crate::slots::{Band, band_of, bank};

/// La cle de piste (`P_EXT`) de la table global -> slot de la banque.
pub const MAP_KEY: &str = "CPS_MODMAP";
/// La cle de piste (`P_EXT`) des modulateurs de la piste ([`TrackMods`]).
pub const TRACK_KEY: &str = "CPS_TMODS";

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

// ---------------------------------------------------------------------------
// Les modulateurs de la piste
// ---------------------------------------------------------------------------

/// Le nom par defaut d'une source de la piste d'avant.
pub fn default_name(slot: i32) -> String {
    match band_of(slot) {
        Some(Band::Lfo(n)) => format!("LFO {n}"),
        Some(Band::Env(n)) => format!("ENV {n}"),
        _ => crate::mods::default_name(slot),
    }
}

fn next_numbered<'a>(names: impl Iterator<Item = &'a str> + Clone, base: &str) -> String {
    crate::mods::next_numbered(names, base)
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
    fn an_old_track_list_reads_back() {
        let mut t = TrackMods::default();
        assert_eq!(t.add_lfo(3), "LFO 1");
        assert_eq!(t.add_lfo(1), "LFO 2");
        assert_eq!(t.lfo_slots(), vec![1, 3]);
        assert_eq!(t.get(3).unwrap().color, 2);
        let r = TrackMods::from_text("221|0|SEQ\n1|0|A\n1|0|B\n0|0|Pad\n202|1|\n233|2|RAND\n");
        assert_eq!(r.list.len(), 3);
        assert_eq!(r.get(202).unwrap().name, "ENV 2");
        assert_eq!(TrackMods::from_text(&t.to_text()), t);
        assert_eq!(slot_params(2)[0], bank::on(2));
        assert_eq!(seed_param(8), 154);
        let f = fresh_vals();
        assert_eq!((f[0], f[3], f[14]), (1.0, 0.5, 1.0));
    }

    #[test]
    fn a_v1_project_gives_each_copy_back_to_its_track() {
        let mut list = Mods::default();
        let wob = list.add("Wobble");
        let sine = list.add("Sine 2");
        let glob = list.add("Saw Up");
        let globals = [glob];
        let mut own_a = TrackMods::default();
        let mut map_a = SlotMap::from_text(&format!("{wob}:4,{sine}:1,{glob}:2,99:6"));
        let mut own_b = TrackMods::default();
        own_b.add_lfo(1);
        let mut map_b = SlotMap::from_text(&format!("{wob}:7,{sine}:3"));
        let ma = migrate_track(&list, &globals, &mut own_a, &mut map_a, &[1, 4]);
        let mb = migrate_track(&list, &globals, &mut own_b, &mut map_b, &[7]);
        assert!(ma.changed && ma.off.is_empty());
        assert_eq!(mb.off, vec![3]);
        assert_eq!(own_a.get(1).unwrap().name, "LFO 1");
        assert_eq!(own_a.get(4).unwrap().name, "Wobble");
        assert_eq!(map_a.pairs, vec![(glob, 2)]);
        assert_eq!(own_b.get(7).unwrap().name, "Wobble");
        assert!(migrate_project(&mut list, &globals));
        assert_eq!(list.list.len(), 1);
        // Idempotente.
        assert_eq!(
            migrate_track(&list, &globals, &mut own_a, &mut map_a, &[1, 4]),
            Migrated::default()
        );
        assert!(!migrate_project(&mut list, &globals));
        let p = parse_globals("101:3, 104:9,x:2,105");
        assert_eq!(p, vec![(101, 3), (104, 9)]);
        assert_eq!(parse_globals(&globals_text(&p)), p);
        assert!(shape_name("Saw Up 3") && shape_name("S&H") && !shape_name("Wobble"));
    }
}
