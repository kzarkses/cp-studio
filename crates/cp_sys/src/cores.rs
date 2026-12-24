//! LES COEURS DU PROCESSEUR, et un fil tenu loin du premier.
//!
//! Windows donne presque toutes les interruptions au coeur 0. Un pilote qui y
//! travaille longtemps fige ce qui y tourne : mesure le 2026-12-24, le pilote
//! NVIDIA tenait le coeur 0 jusqu'a 2 ms, quand un bloc de 64 echantillons
//! dure 1,45 ms. Aucune priorite n'y peut rien : une interruption passe avant
//! tous les fils.
//!
//! On ne force rien : les « CPU sets » de Windows 10 sont une preference, que
//! l'ordonnanceur suit et que l'affinite choisie par l'utilisateur emporte.
//! Avant Windows 10, [`all`] rend une liste vide et rien ne change.

use std::ffi::c_void;
use std::sync::OnceLock;

type Raw = *mut c_void;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleA(name: *const u8) -> Raw;
    fn GetProcAddress(h: Raw, name: *const u8) -> Raw;
    fn GetCurrentThread() -> Raw;
    fn GetCurrentThreadId() -> u32;
    fn GetCurrentProcessorNumber() -> u32;
}

/// Un processeur logique.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cpu {
    /// Le nom que Windows lui donne (« CPU set »).
    pub id: u32,
    /// Au-dela de 64 processeurs logiques, Windows les range par groupes.
    pub group: u16,
    /// Son rang dans le groupe (« CPU 0 » du gestionnaire des taches).
    pub index: u8,
    /// Le coeur physique : deux processeurs logiques s'en partagent un.
    pub core: u8,
    /// La puissance du coeur (0 : le plus econome).
    pub class: u8,
}

type GetSets = unsafe extern "system" fn(*mut u8, u32, *mut u32, Raw, u32) -> i32;
type SetSets = unsafe extern "system" fn(Raw, *const u32, u32) -> i32;

struct Api {
    get: GetSets,
    set: SetSets,
}

fn api() -> Option<&'static Api> {
    static A: OnceLock<Option<Api>> = OnceLock::new();
    A.get_or_init(|| {
        // SAFETY: kernel32 est toujours chargee ; noms termines par zero ; les
        // signatures sont celles de processthreadsapi.h.
        unsafe {
            let k = GetModuleHandleA(c"kernel32.dll".as_ptr().cast());
            let g = GetProcAddress(k, c"GetSystemCpuSetInformation".as_ptr().cast());
            let s = GetProcAddress(k, c"SetThreadSelectedCpuSets".as_ptr().cast());
            if g.is_null() || s.is_null() {
                return None;
            }
            Some(Api {
                get: std::mem::transmute::<Raw, GetSets>(g),
                set: std::mem::transmute::<Raw, SetSets>(s),
            })
        }
    })
    .as_ref()
}

/// Les processeurs logiques de ce PC (vide avant Windows 10).
pub fn all() -> Vec<Cpu> {
    let Some(a) = api() else { return Vec::new() };
    let mut need = 0u32;
    // SAFETY: aucun tampon : Windows rend la taille voulue.
    unsafe { (a.get)(std::ptr::null_mut(), 0, &mut need, std::ptr::null_mut(), 0) };
    let mut b = vec![0u8; need as usize];
    // SAFETY: le tampon fait `need` octets ; un processus nul vaut le notre.
    let ok = unsafe { (a.get)(b.as_mut_ptr(), need, &mut need, std::ptr::null_mut(), 0) };
    if ok == 0 {
        return Vec::new();
    }
    b.truncate(need as usize);
    parse(&b)
}

/// Une suite de `SYSTEM_CPU_SET_INFORMATION` : chacune dit sa propre taille.
fn parse(mut b: &[u8]) -> Vec<Cpu> {
    let mut out = Vec::new();
    while b.len() >= 20 {
        let u = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        let size = u(0) as usize;
        if size < 20 || size > b.len() {
            break;
        }
        // Type 0 : CpuSetInformation, le seul defini.
        if u(4) == 0 {
            out.push(Cpu {
                id: u(8),
                group: u16::from_le_bytes([b[12], b[13]]),
                index: b[14],
                core: b[15],
                class: b[18],
            });
        }
        b = &b[size..];
    }
    out
}

/// Tout sauf le premier coeur PHYSIQUE (ses deux processeurs logiques : ils se
/// partagent le coeur que l'interruption tient). Vide s'il reste moins de
/// trois coeurs : la, en perdre un coute plus que ca ne rapporte.
pub fn away_from_first(cpus: &[Cpu]) -> Vec<Cpu> {
    let Some(first) = cpus.iter().find(|c| c.group == 0 && c.index == 0) else {
        return Vec::new();
    };
    let same = |c: &Cpu| c.group == first.group && c.core == first.core;
    let rest: Vec<Cpu> = cpus.iter().filter(|c| !same(c)).copied().collect();
    let mut cores: Vec<(u16, u8)> = rest.iter().map(|c| (c.group, c.core)).collect();
    cores.sort_unstable();
    cores.dedup();
    if cores.len() < 3 { Vec::new() } else { rest }
}

/// Le fil qui appelle prefere desormais ces processeurs. Un seul appel au
/// systeme, sans allocation : le fil audio peut le faire a son premier bloc.
pub fn prefer(ids: &[u32]) -> bool {
    let Some(a) = api() else { return false };
    // SAFETY: `ids` est vivant pendant l'appel ; Windows le recopie.
    unsafe { (a.set)(GetCurrentThread(), ids.as_ptr(), ids.len() as u32) != 0 }
}

/// Le nom du fil qui appelle (jamais 0).
pub fn thread() -> u32 {
    // SAFETY: aucune precondition.
    unsafe { GetCurrentThreadId() }
}

/// Le rang du processeur logique ou tourne le fil qui appelle.
pub fn here() -> u32 {
    // SAFETY: aucune precondition.
    unsafe { GetCurrentProcessorNumber() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pc(cores: u8, threads: u8) -> Vec<Cpu> {
        (0..cores * threads)
            .map(|i| Cpu {
                id: 256 + i as u32,
                group: 0,
                index: i,
                core: i / threads * threads,
                class: 0,
            })
            .collect()
    }

    #[test]
    fn both_threads_of_the_first_core_are_left() {
        let a = away_from_first(&pc(6, 2));
        assert_eq!(a.len(), 10);
        assert!(a.iter().all(|c| c.index >= 2));
        assert_eq!(away_from_first(&pc(6, 1)).len(), 5);
    }

    #[test]
    fn a_small_pc_keeps_all_its_cores() {
        assert!(away_from_first(&pc(2, 2)).is_empty());
        assert!(away_from_first(&pc(3, 1)).is_empty());
        assert_eq!(away_from_first(&pc(4, 1)).len(), 3);
        assert!(away_from_first(&[]).is_empty());
    }

    #[test]
    fn a_second_group_has_its_own_first_core() {
        let mut p = pc(4, 1);
        p.extend(pc(4, 1).into_iter().map(|c| Cpu { group: 1, ..c }));
        let a = away_from_first(&p);
        assert_eq!(a.len(), 7);
        assert!(a.iter().any(|c| c.group == 1 && c.index == 0));
    }

    #[test]
    fn a_truncated_answer_never_reads_past_its_end() {
        let mut one = vec![0u8; 32];
        one[0] = 32;
        one[8] = 7;
        one[14] = 3;
        let two = [one.clone(), one.clone()].concat();
        assert_eq!(parse(&two).len(), 2);
        assert_eq!(parse(&two[..50]).len(), 1);
        assert_eq!(parse(&two)[0].index, 3);
        one[0] = 0;
        assert!(parse(&one).is_empty());
    }

    /// Le vrai systeme : un fil place n'est plus vu sur le premier coeur.
    #[test]
    fn a_placed_thread_stays_away() {
        let cpus = all();
        let away = away_from_first(&cpus);
        if away.is_empty() {
            return;
        }
        let ids: Vec<u32> = away.iter().map(|c| c.id).collect();
        std::thread::spawn(move || {
            assert!(prefer(&ids));
            std::thread::sleep(std::time::Duration::from_millis(5));
            for _ in 0..200 {
                let h = here();
                assert!(away.iter().any(|c| c.index as u32 == h), "vu sur {h}");
                std::thread::sleep(std::time::Duration::from_micros(300));
            }
        })
        .join()
        .unwrap();
    }
}
