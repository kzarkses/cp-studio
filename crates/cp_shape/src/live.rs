//! LE CANAL VIVANT DES FORMES (21 decembre, « la vue Shape claque et rame ») :
//! les points d'une forme vont du module au JSFX « FX Constellation - Shapes »
//! par la MEMOIRE PARTAGEE de REAPER (gmem, l'espace [`NAME`]), sans fichier.
//!
//! Avant, chaque ecriture d'un geste etait un FICHIER neuf
//! (`Data/CP_Studio/shapes/shape_<n>.txt`) que le JSFX ouvrait et lisait dans
//! @block, sur le FIL AUDIO : une lecture de disque (un antivirus examine
//! chaque fichier neuf) bloquait le bloc, d'ou des trous dans le son
//! qu'aucun raccord n'efface. Ici le fil audio ne lit que de la memoire,
//! sans attente ni verrou.
//!
//! # La memoire ([`NAME`], en nombres de 64 bits)
//!
//! - L'en-tete ([`HDR`] cases) : [`KEYS`], le compteur des cles (chaque
//!   instance du JSFX prend la suivante a son premier @init : un effet
//!   duplique, un projet rouvert en prennent une neuve) ; [`ALLOC`], le
//!   compteur des regions (le module).
//! - [`REGIONS`] regions, une par instance que le module a ecrite. Le module
//!   la donne a l'instance par son curseur « Live region »
//!   ([`crate::jsfx::REGION`]) et ecrit sa cle dans [`OWNER`] ; il lit la
//!   cle de l'instance dans son curseur « Live key » ([`crate::jsfx::KEY`]).
//! - Dans une region, un emplacement par slot : sa VERSION ([`VER`]), sa
//!   marque « en cours » ([`WIP`]), puis DEUX tampons ([`BUF`] cases :
//!   [`B_KEY`] la cle de l'instance a qui il est destine, [`B_CNT`] le
//!   nombre de points, [`B_SUS`] le point SUSTAIN, [`B_PHASE`] la phase,
//!   puis `x y sorte reglage` par point, les valeurs du texte de la boite).
//!
//! # Le protocole (un seul ecrivain, le fil principal ; des lecteurs sans
//! attente, le fil audio)
//!
//! - Ecrire ([`put`]) la version `v + 1` : d'abord la marque « en cours »
//!   `v + 1`, puis le tampon `(v + 1) % 2` (celui que la version `v` ne
//!   designe pas), puis la version `v + 1`, EN DERNIER.
//! - Lire ([`take`], ce que fait le JSFX) : la version `v` (rien si c'est
//!   celle deja vue) ; copier le tampon `v % 2` ; relire la marque : si elle
//!   depasse `v + 1`, l'ecrivain a commence a recrire CE tampon pendant la
//!   copie (deux ecritures pendant une lecture) : la copie ne vaut rien, le
//!   bloc suivant reessaie. Sinon la copie est entiere ; elle ne vaut que si
//!   sa cle est celle de l'instance (une region reprise par une autre, un
//!   effet duplique qui garde le curseur de region : la copie se laisse).
//!   Les ecritures et les lectures de nombres de 64 bits alignes sont
//!   entieres sur x86 et s'y voient dans l'ordre ou elles sont faites (TSO) :
//!   aucune barriere de plus.
//! - Persistance : le JSFX garde ses points dans son etat (@serialize) ; un
//!   projet rouvert n'a besoin de rien ici. Un @serialize ecrit aussi ce que
//!   le canal tient et que @block n'a pas encore pris (le pas d'annulation
//!   pose juste apres l'ecriture de la fin d'un geste le garde).

use crate::jsfx::SLOTS;
use crate::model::{MAX_POINTS, Shape};

/// L'espace de la memoire partagee (`options:gmem=` du JSFX). Une autre
/// disposition prendra un autre nom.
pub const NAME: &str = "CP_Studio_Shapes_1";
/// Le meme, termine par zero (pour `gmem_attach`).
pub const NAME_Z: &std::ffi::CStr = c"CP_Studio_Shapes_1";
/// Les cases de l'en-tete.
pub const HDR: usize = 16;
/// Le compteur des cles des instances (le JSFX, a son premier @init).
pub const KEYS: usize = 2;
/// Le compteur des regions (le module).
pub const ALLOC: usize = 3;
/// L'en-tete d'une region : la cle de l'instance a qui elle est.
pub const RHDR: usize = 4;
pub const OWNER: usize = 0;
/// Un tampon : la cle, le nombre de points, le point SUSTAIN, la phase,
/// puis quatre nombres par point.
pub const BUF: usize = 4 + 4 * MAX_POINTS;
pub const B_KEY: usize = 0;
pub const B_CNT: usize = 1;
pub const B_SUS: usize = 2;
pub const B_PHASE: usize = 3;
pub const B_PTS: usize = 4;
/// Un emplacement de slot : la version, la marque « en cours », deux
/// tampons.
pub const SLOT: usize = 2 + 2 * BUF;
pub const VER: usize = 0;
pub const WIP: usize = 1;
/// Une region : son en-tete et seize emplacements.
pub const REGION: usize = RHDR + SLOTS * SLOT;
/// Les regions (de 1 a `REGIONS`) : 1024 instances ecrites dans une session
/// de REAPER avant qu'une region ne resserve (la cle departage alors).
pub const REGIONS: usize = 1024;
/// Toute la memoire du canal (sous les 2^25 cases d'un espace nomme).
pub const SIZE: usize = HDR + REGIONS * REGION;

const _: () = assert!(SIZE < 1 << 25, "gmem nomme : 2^25 cases au plus");

/// La memoire partagee vue par le canal : gmem dans REAPER, un tableau
/// d'atomiques dans les tests.
pub trait Mem {
    fn read(&self, i: usize) -> f64;
    fn write(&self, i: usize, v: f64);
}

/// La premiere case de la region `r` (1..=REGIONS).
pub fn region_base(r: usize) -> usize {
    HDR + (r.clamp(1, REGIONS) - 1) * REGION
}

/// La premiere case de l'emplacement du slot `slot` (0..16) de la region `r`.
pub fn slot_base(r: usize, slot: usize) -> usize {
    region_base(r) + RHDR + slot.min(SLOTS - 1) * SLOT
}

/// La premiere case du tampon que la version `v` designe.
pub fn buf_base(r: usize, slot: usize, v: u64) -> usize {
    slot_base(r, slot) + 2 + (v % 2) as usize * BUF
}

/// Une region valable ?
pub fn is_region(r: f64) -> Option<usize> {
    let r = r.round();
    (r >= 1.0 && r <= REGIONS as f64).then_some(r as usize)
}

/// Une cle valable (celle qu'une instance montre dans son curseur) ?
pub fn is_key(k: f64) -> Option<f64> {
    (k.is_finite() && k >= 1.0).then_some(k.round())
}

/// La region `r` est-elle a l'instance de cle `key` ?
pub fn owned(m: &impl Mem, r: usize, key: f64) -> bool {
    m.read(region_base(r) + OWNER) == key
}

/// Une region neuve pour l'instance de cle `key` : la suivante du compteur
/// (en boucle), marquee a elle. Le module donne ensuite son numero a
/// l'instance (son curseur « Live region »).
pub fn claim(m: &impl Mem, key: f64) -> usize {
    let c = m.read(ALLOC).max(0.0).round() as u64;
    m.write(ALLOC, (c + 1) as f64);
    let r = (c % REGIONS as u64) as usize + 1;
    m.write(region_base(r) + OWNER, key);
    r
}

/// Le contenu d'un tampon pour une forme (sans la cle) : le nombre de
/// points, le point SUSTAIN, la phase, puis `x y sorte reglage` par point
/// (les memes nombres que le texte de la boite aux lettres).
pub fn words(s: &Shape) -> Vec<f64> {
    let mut w = Vec::with_capacity(3 + 4 * s.len());
    w.push(s.len() as f64);
    w.push(s.sus as f64);
    w.push(s.phase);
    for p in s.points() {
        w.extend([p.x, p.y, p.seg.kind() as f64, p.seg.param()]);
    }
    w
}

/// ECRIT les points de `s` dans le slot `slot` (0..16) de la region `r`
/// pour l'instance de cle `key` (voir le protocole). Rend la version
/// ecrite.
pub fn put(m: &impl Mem, r: usize, slot: usize, key: f64, s: &Shape) -> u64 {
    let sb = slot_base(r, slot);
    let v = m.read(sb + VER).max(0.0).round() as u64;
    let nv = v + 1;
    m.write(sb + WIP, nv as f64);
    let b = buf_base(r, slot, nv);
    m.write(b + B_KEY, key);
    for (k, x) in words(s).into_iter().enumerate() {
        m.write(b + B_CNT + k, x);
    }
    m.write(sb + VER, nv as f64);
    nv
}

/// Ce qu'une lecture rend.
#[derive(Clone, Debug, PartialEq)]
pub enum Take {
    /// Rien de neuf (la version deja vue, ou rien d'ecrit).
    Nothing,
    /// L'ecrivain recrivait ce tampon pendant la copie : rien n'est pris, la
    /// version reste a voir (le bloc suivant reessaie).
    Torn,
    /// Une version entiere, pour une autre instance : vue, laissee.
    Other(u64),
    /// Une version entiere pour cette instance : ses mots (comme
    /// [`words`]).
    Mine(u64, Vec<f64>),
}

/// LIT le slot `slot` de la region `r` comme le JSFX : la version, la copie
/// du tampon qu'elle designe, la marque relue apres la copie. `seen` : la
/// version deja vue. `between` est appele entre deux cases de la copie (les
/// tests y glissent un ecrivain).
pub fn take_with(
    m: &impl Mem,
    r: usize,
    slot: usize,
    key: f64,
    seen: u64,
    mut between: impl FnMut(usize),
) -> Take {
    let sb = slot_base(r, slot);
    let vf = m.read(sb + VER);
    if vf < 1.0 || vf.round() as u64 == seen {
        return Take::Nothing;
    }
    let v = vf.round() as u64;
    let b = buf_base(r, slot, v);
    let k = m.read(b + B_KEY);
    between(0);
    let n = m.read(b + B_CNT).round().clamp(0.0, MAX_POINTS as f64) as usize;
    let mut w = Vec::with_capacity(3 + 4 * n);
    w.push(n as f64);
    for j in 0..2 + 4 * n {
        between(j + 1);
        w.push(m.read(b + B_SUS + j));
    }
    let wip = m.read(sb + WIP).round() as u64;
    if wip > v + 1 {
        return Take::Torn;
    }
    if k == key {
        Take::Mine(v, w)
    } else {
        Take::Other(v)
    }
}

/// [`take_with`] sans ecrivain glisse.
pub fn take(m: &impl Mem, r: usize, slot: usize, key: f64, seen: u64) -> Take {
    take_with(m, r, slot, key, seen, |_| {})
}

/// La forme que des mots designent : les points, le point SUSTAIN et la
/// phase de `w` ([`words`]) sur les reglages de `base`.
pub fn shape_of(base: &Shape, w: &[f64]) -> Option<Shape> {
    let n = *w.first()? as usize;
    if n < 2 || w.len() < 3 + 4 * n {
        return None;
    }
    let pts: Vec<crate::model::Point> = (0..n)
        .map(|i| {
            let q = &w[3 + 4 * i..];
            crate::model::Point::new(q[0], q[1], crate::model::Seg::from_code(q[2], q[3]))
        })
        .collect();
    let mut s = base.clone();
    s.set_points(&pts);
    s.sus = w[1].max(0.0) as usize;
    s.phase = w[2];
    s.validate();
    Some(s)
}
