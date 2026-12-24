//! LE FIL AUDIO LOIN DU COEUR 0 (voir `cp_sys::cores` pour la raison).
//!
//! Le crochet audio s'execute sur le fil qui rend le son : c'est donc lui qui
//! se place, a son premier bloc. Changer de carte son ou de tampon fait un fil
//! neuf : on le reconnait a son nom, et il se place a son tour.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};

use cp_sys::cores;

struct Plan {
    /// Les processeurs permis (« CPU sets »).
    ids: Vec<u32>,
    /// Les rangs du premier coeur, un bit chacun.
    first: u64,
    /// Coeurs gardes, coeurs du PC.
    kept: (usize, usize),
}

static PLAN: OnceLock<Plan> = OnceLock::new();
/// Le fil deja place.
static DONE: AtomicU32 = AtomicU32::new(0);
static OK: AtomicBool = AtomicBool::new(false);
static BLOCKS: AtomicU64 = AtomicU64::new(0);
static ON_FIRST: AtomicU64 = AtomicU64::new(0);

/// Ce que le placement a donne.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placed {
    pub thread: u32,
    pub ok: bool,
    /// Processeurs logiques gardes, et ceux du PC.
    pub kept: (usize, usize),
    /// Les blocs rendus depuis, et ceux vus sur le premier coeur.
    pub blocks: u64,
    pub on_first: u64,
}

/// Fil principal, une fois : choisit les processeurs.
pub fn prepare() {
    let cpus = cores::all();
    let away = cores::away_from_first(&cpus);
    if away.is_empty() {
        return;
    }
    let first = cpus
        .iter()
        .filter(|c| c.group == 0 && c.index < 64 && !away.contains(c))
        .fold(0u64, |m, c| m | 1 << c.index);
    let _ = PLAN.set(Plan {
        ids: away.iter().map(|c| c.id).collect(),
        first,
        kept: (away.len(), cpus.len()),
    });
}

/// Fil audio, a chaque bloc : une comparaison, sauf sur un fil neuf.
pub fn on_block() {
    let Some(p) = PLAN.get() else { return };
    let me = cores::thread();
    if DONE.load(Relaxed) != me {
        OK.store(cores::prefer(&p.ids), Relaxed);
        BLOCKS.store(0, Relaxed);
        ON_FIRST.store(0, Relaxed);
        DONE.store(me, Relaxed);
        return;
    }
    BLOCKS.fetch_add(1, Relaxed);
    let h = cores::here();
    if h < 64 && p.first >> h & 1 == 1 {
        ON_FIRST.fetch_add(1, Relaxed);
    }
}

/// Le fil audio s'est-il place ? (`None` : rien a faire sur ce PC, ou aucun
/// bloc encore.)
pub fn placed() -> Option<Placed> {
    let p = PLAN.get()?;
    let thread = DONE.load(Relaxed);
    (thread != 0).then(|| Placed {
        thread,
        ok: OK.load(Relaxed),
        kept: p.kept,
        blocks: BLOCKS.load(Relaxed),
        on_first: ON_FIRST.load(Relaxed),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Deux fils de suite : chacun se place, et aucun bloc sur le coeur 0.
    #[test]
    fn each_new_audio_thread_places_itself() {
        prepare();
        if PLAN.get().is_none() {
            return;
        }
        let run = || {
            std::thread::spawn(|| {
                for _ in 0..200 {
                    on_block();
                    std::thread::sleep(std::time::Duration::from_micros(300));
                }
                cores::thread()
            })
            .join()
            .unwrap()
        };
        for _ in 0..2 {
            let t = run();
            let p = placed().unwrap();
            assert!(p.ok);
            assert_eq!((p.thread, p.blocks), (t, 199));
            assert!(p.on_first <= 1, "{} blocs sur le coeur 0", p.on_first);
        }
    }
}
