//! LES MODULATEURS DU PROJET (la WorkStation, 20 decembre) : un seul modele,
//! ni piste ni global. Un modulateur appartient au projet : un nom, une
//! couleur, ses reglages (ceux d'un slot de `CP_Mod LFO`), une graine. Sur
//! chaque piste qu'il module, une COPIE vit dans un slot de la banque de la
//! piste (REAPER ne lie un parametre qu'a un effet de sa propre chaine) ;
//! toutes les copies ont les memes reglages et la meme graine, donc la meme
//! valeur (la phase libre repart a chaque Play, le hasard est hache du
//! numero de cycle et de la graine).
//!
//! - [`Mods`] : la liste du projet, ecrite en texte (ProjExtState).
//! - [`SlotMap`] : sur une piste, quel modulateur tient quel slot
//!   (`P_EXT:CPS_MODMAP`).
//!
//! Une piste porte 8 modulateurs a la fois (une banque) ; le projet, autant
//! qu'il veut.

use crate::slots::bank;

/// La section de projet (ProjExtState) et sa cle.
pub const SECTION: &str = "CPS_MODS";
pub const KEY: &str = "list";
/// La cle de piste (`P_EXT`) de la table modulateur -> slot.
pub const MAP_KEY: &str = "CPS_MODMAP";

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
        // La vitesse (1 Hz) d'un curseur `:log` 0,01..20 Hz.
        let rate = (1.0f64 / 0.01).ln() / (20.0f64 / 0.01).ln();
        // Les pas par defaut du JSFX (8255455 sur 2^24 - 1).
        let st = 8_255_455.0 / 16_777_215.0;
        Modulator {
            id,
            name: name.to_string(),
            color,
            vals: [
                1.0, 0.0, rate, 0.5, 0.0, 0.0, 0.5, 0.0, 0.0, 0.0, st, st, st, st, 1.0,
            ],
        }
    }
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

/// Sur une piste : quel modulateur tient quel slot de la banque (1..8).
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
}
