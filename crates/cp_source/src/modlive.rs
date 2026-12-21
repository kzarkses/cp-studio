//! LA TABLE DE LA MODULATION PAR LA MEMOIRE PARTAGEE (21 decembre, « la vue
//! Shape claque et rame ») : le module de CP Studio et le plugin « CP
//! Source » sont deux DLL du meme processus, REAPER ; la table passe de l'un
//! a l'autre par une memoire partagee nommee ([`name`], ouverte par
//! `cp_sys::shm`), sans fichier.
//!
//! Avant, chaque table ecrite (25 fois par seconde pendant un geste du grand
//! editeur) etait un fichier neuf (`mod_<n>.txt` dans `%TEMP%`), relu par le
//! plugin, l'ancien efface : un antivirus examine chacun, sur le fil
//! principal de REAPER, celui de l'interface.
//!
//! # Le protocole
//!
//! La porte reste le reglage « Mod Table » (`modu::MAILBOX`) : le module y
//! pose `n`, un numero neuf a chaque table (`crate::mailbox`). Le texte de
//! la table `n` est dans la case `n % RING` d'un anneau de [`RING`] cases
//! (chacune : son numero, sa marque « en cours », sa longueur, le texte).
//!
//! - Poster ([`post`], le module, un seul fil) : la marque `n`, la longueur,
//!   le texte, puis le numero `n`, EN DERNIER.
//! - Prendre ([`fetch`], le plugin, sur son fil principal, quand « Mod
//!   Table » change) : le numero doit etre `n` ; copier ; la marque et le
//!   numero relus doivent encore etre `n` (sinon le module recrivait cette
//!   case pendant la copie : rien). Une case reprise par une table plus
//!   neuve (64 tables plus tard) : rien non plus ; le plugin lit alors le
//!   fichier, s'il y en a un (le module en ecrit un seulement sans memoire
//!   partagee, ou pour une table trop longue).
//! - Le fil audio du plugin n'y touche jamais : la table passe au moteur
//!   par sa case essayee, comme avant. L'etat CPSRC4 garde la table : un
//!   projet rouvert n'a besoin de rien ici.
//!
//! Des cases atomiques de 64 bits, dans l'ordre du programme (`SeqCst`) :
//! aucune barriere a ajouter.
//!
//! UN PLUGIN D'AVANT (installe avant la memoire partagee : un plugin ne se
//! recharge pas a chaud) ne lit que les fichiers. Chaque plugin qui sait
//! lire la memoire s'y annonce ([`announce`], des sa creation) ; tant que
//! personne ne s'y est annonce ([`has_reader`]), le module ecrit aussi le
//! fichier.

use std::sync::atomic::{AtomicU64, Ordering::SeqCst};

/// Les cases de l'anneau.
pub const RING: usize = 64;
/// Le texte d'une table, au plus (octets) : seize formes de 64 points.
pub const CAP: usize = 64 * 1024;
/// L'en-tete de la memoire : un lecteur s'est annonce.
const HDR: usize = 8;
const H_READER: usize = 0;
/// La marque d'un lecteur (« CPSMOD1 »).
const READER: u64 = 0x0031_444F_4D53_5043;
const E_TAG: usize = 0;
const E_WIP: usize = 1;
const E_LEN: usize = 2;
const E_TXT: usize = 3;
/// Une case de l'anneau (en cases de 64 bits).
pub const ENTRY: usize = E_TXT + CAP / 8;
/// Toute la memoire (en cases de 64 bits).
pub const WORDS: usize = HDR + RING * ENTRY;

/// Le nom de la memoire dans ce processus (`Local\` : la session de
/// l'utilisateur ; le numero du processus : deux REAPER ne se melangent
/// pas ; la version de la disposition).
pub fn name(pid: u32) -> String {
    format!("Local\\CP_Studio_SrcMod1_{pid}")
}

/// Un plugin qui lit la memoire s'y annonce (des sa creation).
pub fn announce(m: &[AtomicU64]) {
    if let Some(w) = m.get(H_READER) {
        w.store(READER, SeqCst);
    }
}

/// Un plugin qui lit la memoire s'y est-il annonce ? Sinon le module ecrit
/// aussi le fichier (un plugin d'avant).
pub fn has_reader(m: &[AtomicU64]) -> bool {
    m.get(H_READER).is_some_and(|w| w.load(SeqCst) == READER)
}

fn base(n: u32) -> usize {
    HDR + (n as usize % RING) * ENTRY
}

/// POSTE le texte de la table `n` (le module). Faux : rien n'est poste (un
/// texte trop long, une memoire trop petite, `n` nul).
pub fn post(m: &[AtomicU64], n: u32, text: &str) -> bool {
    let b = text.as_bytes();
    if n == 0 || b.len() > CAP || m.len() < WORDS {
        return false;
    }
    let e = base(n);
    m[e + E_WIP].store(n as u64, SeqCst);
    m[e + E_LEN].store(b.len() as u64, SeqCst);
    for (k, ch) in b.chunks(8).enumerate() {
        let mut w = [0u8; 8];
        w[..ch.len()].copy_from_slice(ch);
        m[e + E_TXT + k].store(u64::from_le_bytes(w), SeqCst);
    }
    m[e + E_TAG].store(n as u64, SeqCst);
    true
}

/// PREND le texte de la table `n` s'il est entier (le plugin, hors du fil
/// audio : il alloue) ; `between` est appele entre deux cases de la copie
/// (les tests y glissent un ecrivain).
pub fn fetch_with(m: &[AtomicU64], n: u32, mut between: impl FnMut(usize)) -> Option<String> {
    if n == 0 || m.len() < WORDS {
        return None;
    }
    let e = base(n);
    if m[e + E_TAG].load(SeqCst) != n as u64 {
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
    if m[e + E_WIP].load(SeqCst) != n as u64 || m[e + E_TAG].load(SeqCst) != n as u64 {
        return None;
    }
    String::from_utf8(bytes).ok()
}

/// [`fetch_with`] sans ecrivain glisse.
pub fn fetch(m: &[AtomicU64], n: u32) -> Option<String> {
    fetch_with(m, n, |_| {})
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;

    fn mem() -> Vec<AtomicU64> {
        (0..WORDS).map(|_| AtomicU64::new(0)).collect()
    }

    #[test]
    fn a_reader_announces_itself() {
        let m = mem();
        assert!(!has_reader(&m), "personne encore : le fichier aussi");
        announce(&m);
        assert!(has_reader(&m));
        // L'annonce ne touche pas l'anneau.
        assert!(post(&m, 1, "x"));
        assert_eq!(fetch(&m, 1).as_deref(), Some("x"));
        assert!(has_reader(&m));
    }

    #[test]
    fn a_table_goes_through_whole() {
        let m = mem();
        assert_eq!(fetch(&m, 5), None, "rien de poste");
        let t = "cpsrcmod 1\nslot 3\ncpshape 1\np 0 0.5 0 0\np 1 0.5 0 0\nend\nroute 1 3 p13 0.5\n";
        assert!(post(&m, 5, t));
        assert_eq!(fetch(&m, 5).as_deref(), Some(t));
        // Un autre numero : rien (meme case : 5 + RING).
        assert_eq!(fetch(&m, 6), None);
        assert_eq!(fetch(&m, 5 + RING as u32), None);
        // Reprise par une table plus neuve : l'ancienne n'y est plus.
        assert!(post(&m, 5 + RING as u32, "autre"));
        assert_eq!(fetch(&m, 5), None);
        assert_eq!(fetch(&m, 5 + RING as u32).as_deref(), Some("autre"));
        // Les longueurs qui ne tombent pas sur 8 octets, le texte vide, le
        // plus long.
        for len in [0usize, 1, 7, 8, 9, 1000, CAP] {
            let s: String = (0..len).map(|i| (b'a' + (i % 26) as u8) as char).collect();
            assert!(post(&m, 9, &s));
            assert_eq!(fetch(&m, 9).as_deref(), Some(s.as_str()), "{len}");
        }
        // Trop long, ou le numero nul : rien n'est poste.
        assert!(!post(&m, 9, &"x".repeat(CAP + 1)));
        assert!(!post(&m, 0, "x"));
        assert!(!post(&m[..10], 9, "x"));
    }

    /// Une case recrite pendant la copie (la table `n + RING`) : rien.
    #[test]
    fn a_table_overwritten_while_read_is_refused() {
        let m = mem();
        assert!(post(&m, 7, &"a".repeat(200)));
        let got = fetch_with(&m, 7, |k| {
            if k == 10 {
                post(&m, 7 + RING as u32, &"b".repeat(200));
            }
        });
        assert_eq!(got, None);
        // Une ecriture d'une AUTRE case pendant la copie : sans effet.
        assert!(post(&m, 7, &"c".repeat(200)));
        let got = fetch_with(&m, 7, |k| {
            if k == 10 {
                post(&m, 8, "d");
            }
        });
        assert_eq!(got.as_deref(), Some("c".repeat(200).as_str()));
        // Une ecriture commencee (sa marque posee) pendant la copie : rien.
        let got = fetch_with(&m, 7, |k| {
            if k == 3 {
                m[base(7) + E_WIP].store(7 + RING as u64, SeqCst);
            }
        });
        assert_eq!(got, None);
    }

    /// DEUX FILS : un ecrivain qui poste sans arret des tables dont chaque
    /// octet dit leur numero, un lecteur qui prend sans arret une des
    /// dernieres annoncees (jusqu'a celles que l'anneau reprend pendant
    /// qu'il les lit) : jamais un texte melange.
    #[test]
    fn a_reader_never_takes_a_mixed_table() {
        let m: Arc<Vec<AtomicU64>> = Arc::new(mem());
        let last = Arc::new(AtomicU64::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let text = |n: u32| {
            let c = (b'a' + (n % 26) as u8) as char;
            std::iter::repeat_n(c, 64 + (n as usize * 37) % 4000).collect::<String>()
        };
        let w = {
            let (m, last, stop) = (m.clone(), last.clone(), stop.clone());
            std::thread::spawn(move || {
                let mut n = 0u32;
                while !stop.load(SeqCst) {
                    n = n % 4095 + 1;
                    assert!(post(&m, n, &text(n)));
                    last.store(n as u64, SeqCst);
                }
            })
        };
        let (mut whole, mut missed) = (0u32, 0u32);
        let t0 = std::time::Instant::now();
        let mut back = 0u32;
        while t0.elapsed() < std::time::Duration::from_millis(300) {
            let l = last.load(SeqCst) as u32;
            back = (back + 1) % 70;
            if l <= back {
                continue;
            }
            let n = l - back;
            match fetch(&m, n) {
                Some(s) => {
                    assert_eq!(s, text(n), "la table {n} melangee");
                    whole += 1;
                }
                None => missed += 1,
            }
        }
        stop.store(true, SeqCst);
        w.join().unwrap();
        println!("{whole} tables entieres, {missed} refusees");
        assert!(whole > 100, "{whole}");
    }
}
