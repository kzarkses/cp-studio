//! LA TABLE DE LA MODULATION PAR LA MEMOIRE PARTAGEE : le module de CP Studio
//! et le plugin « CP Source » sont deux DLL du meme processus, REAPER ; la
//! table passe de l'un a l'autre par une memoire partagee nommee ([`name`],
//! ouverte par `cp_sys::shm`), sans fichier NI REGLAGE ECRIT.
//!
//! Avant (21 decembre), le module donnait le numero d'une table neuve au
//! reglage « Mod Table ». Or REAPER fait un pas d'annulation, « Edit FX
//! parameter », 0,4 s apres un reglage ecrit hors d'un bloc : une forme tiree
//! en laissait un au milieu du geste, montrer une autre piste en laissait un
//! aussi, et chacun effacait ce que « Refaire » aurait rendu (mesure du
//! 23 decembre). La table se deduit de la piste : elle n'a pas a s'annuler.
//!
//! # Le protocole
//!
//! - Un plugin prend un numero a sa naissance ([`register`]), jamais
//!   enregistre : deux instances vivantes n'ont jamais le meme (une piste
//!   dupliquee, un projet rouvert : une instance neuve, un numero neuf).
//! - Sa reponse ([`reply`]) est dans le texte de « Mod Table »
//!   (`TrackFX_GetFormattedParamValue`) : son numero, et l'empreinte
//!   ([`hash`]) de la table qu'il joue.
//! - Le module lit la reponse ([`parse`]). L'empreinte est celle de sa table :
//!   rien a faire. Sinon il poste ([`post`]) dans la case `numero % RING`,
//!   puis redemande la reponse : LE PLUGIN PREND LA TABLE EN REPONDANT
//!   ([`fetch`]), sur le meme fil, tout de suite. L'etat qu'un pas
//!   d'annulation garde juste apres la contient donc.
//! - Ctrl+Z, un preset, un projet relu rendent au plugin la table de son
//!   etat : l'empreinte le dit, le module reposte s'il le faut.
//!
//! Tout se passe sur le fil principal ; le fil audio du plugin n'y touche
//! jamais (la table passe au moteur par sa case essayee). Le compte d'une
//! case ([`E_SEQ`]) est impair pendant une ecriture : une copie melangee se
//! refuse quand meme. Deux instances sur la meme case (64 numeros d'ecart) :
//! la marque dit pour qui elle est, l'autre garde la sienne.
//!
//! SANS MEMOIRE PARTAGEE, ou un plugin d'avant (sa reponse ne dit pas de
//! numero) : le reglage « Mod Table » et un fichier, comme avant.

use std::sync::atomic::{AtomicU64, Ordering::SeqCst};

/// Les cases.
pub const RING: usize = 64;
/// Le texte d'une table, au plus (octets) : seize formes de 64 points.
pub const CAP: usize = 64 * 1024;
/// L'en-tete de la memoire : le dernier numero donne.
const HDR: usize = 8;
const H_LAST: usize = 0;
const E_TAG: usize = 0;
const E_SEQ: usize = 1;
const E_LEN: usize = 2;
const E_TXT: usize = 3;
/// Une case (en cases de 64 bits).
pub const ENTRY: usize = E_TXT + CAP / 8;
/// Toute la memoire (en cases de 64 bits).
pub const WORDS: usize = HDR + RING * ENTRY;

/// Le nom de la memoire dans ce processus (`Local\` : la session de
/// l'utilisateur ; le numero du processus : deux REAPER ne se melangent
/// pas ; la version de la disposition).
pub fn name(pid: u32) -> String {
    format!("Local\\CP_Studio_SrcMod2_{pid}")
}

/// Le numero d'un plugin qui nait (1, 2, 3...) ; 0 : une memoire trop
/// petite.
pub fn register(m: &[AtomicU64]) -> u64 {
    if m.len() < WORDS {
        return 0;
    }
    m[H_LAST].fetch_add(1, SeqCst) + 1
}

/// L'empreinte d'un texte (FNV-1a).
pub fn hash(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ b as u64).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// La reponse d'un plugin : combien de routes, son numero, l'empreinte de sa
/// table (`2 routes #7:0123456789abcdef`).
pub fn reply(routes: usize, id: u64, hash: u64) -> String {
    format!("{routes} routes #{id}:{hash:016x}")
}

/// Relit une reponse : le numero et l'empreinte (`None` : un plugin d'avant,
/// ou sans memoire partagee).
pub fn parse(text: &str) -> Option<(u64, u64)> {
    let (id, h) = text.split_once('#')?.1.split_once(':')?;
    let id = id.parse().ok().filter(|&i| i != 0)?;
    Some((id, u64::from_str_radix(h.trim(), 16).ok()?))
}

fn base(id: u64) -> usize {
    HDR + (id % RING as u64) as usize * ENTRY
}

/// POSTE le texte d'une table pour le plugin `id` (le module). Faux : rien
/// n'est poste (un texte trop long, une memoire trop petite, `id` nul).
pub fn post(m: &[AtomicU64], id: u64, text: &str) -> bool {
    let b = text.as_bytes();
    if id == 0 || b.len() > CAP || m.len() < WORDS {
        return false;
    }
    let e = base(id);
    let odd = m[e + E_SEQ].load(SeqCst) | 1;
    m[e + E_SEQ].store(odd, SeqCst);
    m[e + E_TAG].store(id, SeqCst);
    m[e + E_LEN].store(b.len() as u64, SeqCst);
    for (k, ch) in b.chunks(8).enumerate() {
        let mut w = [0u8; 8];
        w[..ch.len()].copy_from_slice(ch);
        m[e + E_TXT + k].store(u64::from_le_bytes(w), SeqCst);
    }
    m[e + E_SEQ].store(odd.wrapping_add(1), SeqCst);
    true
}

/// PREND la table postee pour le plugin `id`, si elle n'est pas celle deja
/// prise (`seen`, le compte rendu avec elle) : le compte, le texte. Hors du
/// fil audio (elle alloue) ; `between` est appele entre deux cases de la
/// copie (les tests y glissent un ecrivain).
pub fn fetch_with(
    m: &[AtomicU64],
    id: u64,
    seen: u64,
    mut between: impl FnMut(usize),
) -> Option<(u64, String)> {
    if id == 0 || m.len() < WORDS {
        return None;
    }
    let e = base(id);
    let seq = m[e + E_SEQ].load(SeqCst);
    if seq % 2 == 1 || seq == seen || m[e + E_TAG].load(SeqCst) != id {
        return None;
    }
    let len = m[e + E_LEN].load(SeqCst) as usize;
    if len > CAP {
        return None;
    }
    let mut bytes = Vec::with_capacity(len.div_ceil(8) * 8);
    for k in 0..len.div_ceil(8) {
        between(k);
        bytes.extend_from_slice(&m[e + E_TXT + k].load(SeqCst).to_le_bytes());
    }
    bytes.truncate(len);
    if m[e + E_SEQ].load(SeqCst) != seq {
        return None;
    }
    String::from_utf8(bytes).ok().map(|t| (seq, t))
}

/// [`fetch_with`] sans ecrivain glisse.
pub fn fetch(m: &[AtomicU64], id: u64, seen: u64) -> Option<(u64, String)> {
    fetch_with(m, id, seen, |_| {})
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;

    fn mem() -> Vec<AtomicU64> {
        (0..WORDS).map(|_| AtomicU64::new(0)).collect()
    }

    fn text_of(m: &[AtomicU64], id: u64) -> Option<String> {
        fetch(m, id, 0).map(|x| x.1)
    }

    #[test]
    fn every_plugin_has_its_own_number_and_says_it() {
        let m = mem();
        assert_eq!((register(&m), register(&m), register(&m)), (1, 2, 3));
        assert_eq!(register(&m[..10]), 0, "sans memoire, aucun numero");
        let h = hash("une table");
        assert_ne!(h, hash("une tablf"));
        assert_eq!(parse(&reply(2, 7, h)), Some((7, h)));
        assert!(reply(2, 7, h).starts_with("2 routes "));
        assert!(reply(32, u64::MAX, h).len() < 64, "tient dans la reponse");
        // Un plugin d'avant, ou sans memoire.
        assert_eq!(parse("2 routes"), None);
        assert_eq!(parse(&reply(2, 0, h)), None);
        assert_eq!(parse(""), None);
    }

    #[test]
    fn a_table_goes_through_whole_and_once() {
        let m = mem();
        assert_eq!(fetch(&m, 5, 0), None, "rien de poste");
        let t = "cpsrcmod 1\nslot 3\ncpshape 1\np 0 0.5 0 0\np 1 0.5 0 0\nend\nroute 1 3 p13 0.5\n";
        assert!(post(&m, 5, t));
        let (seen, got) = fetch(&m, 5, 0).unwrap();
        assert_eq!(got, t);
        // Deja prise : rien ; repostee (la meme ou une autre) : a prendre.
        assert_eq!(fetch(&m, 5, seen), None);
        assert!(post(&m, 5, "autre"));
        assert_eq!(fetch(&m, 5, seen).unwrap().1, "autre");
        // Un autre plugin, meme sur la meme case : pas pour lui.
        assert_eq!(fetch(&m, 6, 0), None);
        assert_eq!(fetch(&m, 5 + RING as u64, 0), None);
        assert!(post(&m, 5 + RING as u64, "la sienne"));
        assert_eq!(fetch(&m, 5, 0), None);
        assert_eq!(text_of(&m, 5 + RING as u64).as_deref(), Some("la sienne"));
        // Les longueurs qui ne tombent pas sur 8 octets, le texte vide, le
        // plus long.
        for len in [0usize, 1, 7, 8, 9, 1000, CAP] {
            let s: String = (0..len).map(|i| (b'a' + (i % 26) as u8) as char).collect();
            assert!(post(&m, 9, &s));
            assert_eq!(text_of(&m, 9).as_deref(), Some(s.as_str()), "{len}");
        }
        // Trop long, ou le numero nul : rien n'est poste.
        assert!(!post(&m, 9, &"x".repeat(CAP + 1)));
        assert!(!post(&m, 0, "x"));
        assert!(!post(&m[..10], 9, "x"));
    }

    /// Une case recrite pendant la copie : rien.
    #[test]
    fn a_table_overwritten_while_read_is_refused() {
        let m = mem();
        assert!(post(&m, 7, &"a".repeat(200)));
        let got = fetch_with(&m, 7, 0, |k| {
            if k == 10 {
                post(&m, 7, &"b".repeat(200));
            }
        });
        assert_eq!(got, None);
        // Une ecriture d'une AUTRE case pendant la copie : sans effet.
        assert!(post(&m, 7, &"c".repeat(200)));
        let got = fetch_with(&m, 7, 0, |k| {
            if k == 10 {
                post(&m, 8, "d");
            }
        });
        assert_eq!(got.unwrap().1, "c".repeat(200));
        // Une ecriture commencee et pas finie : rien.
        let s = m[base(7) + E_SEQ].load(SeqCst);
        m[base(7) + E_SEQ].store(s | 1, SeqCst);
        assert_eq!(fetch(&m, 7, 0), None);
        // Une ecriture reprise par-dessus (le module recharge) la rend.
        assert!(post(&m, 7, "e"));
        assert_eq!(text_of(&m, 7).as_deref(), Some("e"));
    }

    /// DEUX FILS : un ecrivain qui poste sans arret des tables d'une seule
    /// lettre, un lecteur qui prend sans arret : jamais un texte melange.
    #[test]
    fn a_reader_never_takes_a_mixed_table() {
        let m: Arc<Vec<AtomicU64>> = Arc::new(mem());
        let stop = Arc::new(AtomicBool::new(false));
        let w = {
            let (m, stop) = (m.clone(), stop.clone());
            std::thread::spawn(move || {
                let mut n = 0u64;
                while !stop.load(SeqCst) {
                    n += 1;
                    let c = (b'a' + (n % 26) as u8) as char;
                    let t: String = std::iter::repeat_n(c, 64 + (n as usize * 37) % 4000).collect();
                    assert!(post(&m, 3, &t));
                    if n % 4 == 0 {
                        std::thread::sleep(std::time::Duration::from_micros(200));
                    }
                }
            })
        };
        let (mut whole, mut seen) = (0u32, 0u64);
        let t0 = std::time::Instant::now();
        while t0.elapsed() < std::time::Duration::from_millis(300) {
            if let Some((s, t)) = fetch(&m, 3, seen) {
                assert!(s > seen, "une table plus neuve a chaque prise");
                seen = s;
                let b = t.as_bytes();
                assert!(b.iter().all(|c| *c == b[0]), "une table melangee");
                whole += 1;
            }
        }
        stop.store(true, SeqCst);
        w.join().unwrap();
        assert!(whole > 20, "{whole}");
    }
}
