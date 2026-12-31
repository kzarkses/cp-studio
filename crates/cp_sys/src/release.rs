//! RENDRE LA CARTE SON UN INSTANT.
//!
//! Le gardien d'Audio Check repare le son de Windows en relancant son service.
//! La carte ne repart de zero que si PERSONNE ne la tient : REAPER doit la
//! lacher en meme temps. Les deux programmes se parlent par une petite memoire
//! partagee ([`crate::shm`]), au nom du processus de REAPER :
//!
//! - le gardien demande ([`Guest`]) et attend ; en tombant, il rend la main ;
//! - CP Studio regarde a chaque battement ([`Host`]). Si REAPER joue ou
//!   enregistre, il refuse. Sinon il ferme le son, le dit, et le rouvre des
//!   que la demande tombe, ou apres [`LONGEST`] : le son de REAPER ne reste
//!   jamais ferme.
//!
//! C'est CP Studio qui CREE la memoire : le gardien a plus de droits que lui,
//! et Windows interdirait l'inverse.

use std::sync::atomic::Ordering::SeqCst;
use std::time::{Duration, Instant};

use crate::shm::{Shared, process_id};

const ASK: usize = 0;
const SAY: usize = 1;
const FREE: u64 = 1;
const BUSY: u64 = 2;

/// Au-dela, CP Studio reprend la carte sans attendre.
pub const LONGEST: Duration = Duration::from_secs(10);

fn name(pid: u32) -> String {
    format!("Local\\CP_Studio_release_{pid}")
}

/// Ce que CP Studio doit faire maintenant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// Fermer le son de REAPER, puis le dire ([`Host::freed`]).
    Quit,
    /// Le rouvrir.
    Init,
}

/// Le cote de CP Studio.
pub struct Host {
    shm: Shared,
    since: Option<Instant>,
}

impl Host {
    pub fn new() -> Option<Host> {
        Some(Host {
            shm: Shared::open(&name(process_id()), 2)?,
            since: None,
        })
    }

    /// Un battement. `busy` n'est demande que si quelqu'un veut la carte.
    pub fn step(&mut self, now: Instant, busy: impl FnOnce() -> bool) -> Option<Act> {
        let w = self.shm.words();
        let asked = w[ASK].load(SeqCst) != 0;
        match self.since {
            Some(t) if !asked || now.saturating_duration_since(t) >= LONGEST => {
                self.since = None;
                w[ASK].store(0, SeqCst);
                w[SAY].store(0, SeqCst);
                Some(Act::Init)
            }
            Some(_) => None,
            None if !asked => None,
            None if busy() => {
                w[SAY].store(BUSY, SeqCst);
                None
            }
            None => {
                self.since = Some(now);
                Some(Act::Quit)
            }
        }
    }

    /// Le son de REAPER est ferme.
    pub fn freed(&self) {
        self.shm.words()[SAY].store(FREE, SeqCst);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Free,
    /// REAPER joue ou enregistre.
    Busy,
    /// Personne n'a repondu.
    Silent,
}

/// Le cote du gardien : la demande tient tant que ceci vit.
pub struct Guest {
    shm: Shared,
}

impl Guest {
    /// Demande la carte a ce REAPER. `None` : CP Studio n'y est pas.
    pub fn ask(pid: u32) -> Option<Guest> {
        let shm = Shared::existing(&name(pid), 2)?;
        shm.words()[SAY].store(0, SeqCst);
        shm.words()[ASK].store(1, SeqCst);
        Some(Guest { shm })
    }

    pub fn answer(&self) -> Answer {
        match self.shm.words()[SAY].load(SeqCst) {
            FREE => Answer::Free,
            BUSY => Answer::Busy,
            _ => Answer::Silent,
        }
    }

    /// Attend la reponse.
    pub fn wait(&self, most: Duration) -> Answer {
        let t = Instant::now();
        loop {
            match self.answer() {
                Answer::Silent if t.elapsed() < most => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                a => return a,
            }
        }
    }
}

impl Drop for Guest {
    fn drop(&mut self) {
        self.shm.words()[ASK].store(0, SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un seul essai : la memoire porte le nom de ce processus.
    #[test]
    fn the_card_is_lent_and_always_comes_back() {
        let t = Instant::now();
        assert!(Guest::ask(process_id()).is_none(), "sans CP Studio");
        let mut h = Host::new().unwrap();
        assert_eq!(h.step(t, || panic!("rien n'est demande")), None);

        // Occupe : refuse, puis pret.
        let g = Guest::ask(process_id()).unwrap();
        assert_eq!(g.answer(), Answer::Silent);
        assert_eq!(h.step(t, || true), None);
        assert_eq!(g.answer(), Answer::Busy);
        assert_eq!(h.step(t, || false), Some(Act::Quit));
        h.freed();
        assert_eq!(g.wait(Duration::ZERO), Answer::Free);
        assert_eq!(h.step(t + Duration::from_secs(3), || false), None);
        drop(g);
        assert_eq!(h.step(t, || false), Some(Act::Init));
        assert_eq!(h.step(t, || false), None);

        // Le gardien disparait sans rendre la main : le son revient, et sa
        // vieille demande est oubliee.
        let g = Guest::ask(process_id()).unwrap();
        assert_eq!(g.answer(), Answer::Silent, "la reponse d'avant est effacee");
        assert_eq!(h.step(t, || false), Some(Act::Quit));
        assert_eq!(h.step(t + LONGEST, || false), Some(Act::Init));
        assert_eq!(h.step(t + LONGEST, || false), None);
        drop(g);
    }
}
