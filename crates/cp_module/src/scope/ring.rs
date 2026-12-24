//! Le son d'une piste (la prise) ou de ce qui entre dans EQ 3, lu dans gmem :
//! le contrat de `house_jsfx/CP_FC_Scope.jsfx-inc`, et l'heure a laquelle
//! chaque echantillon s'entend. Aucun appel a REAPER.
//!
//! REAPER calcule les pistes EN AVANCE (deux dixiemes de seconde par defaut) :
//! montre tel quel, le son d'une piste devancerait celui de la maitre et ce
//! qu'on entend. Chaque bloc dit sa `play_position` ; on ne lit que jusqu'a
//! celle que REAPER fait sortir maintenant.

use std::ffi::CStr;

pub(crate) const GMEM: &CStr = c"CP_Scope";
/// Les creneaux : deux pistes, puis EQ 3.
pub(crate) const EQ: usize = 2;

const RING: usize = 131_072;
/// Ce que l'effet reecrit peut-etre pendant qu'on lit.
const GUARD: f64 = 16_384.0;
/// Le bail d'une demande, en frames : l'effet se tait seul ensuite.
const LEASE: f64 = 96_000.0;
const LOGS: usize = 256;
/// Des echantillons jamais entendus (la lecture a saute) : au-dela de ce que
/// le temps passe explique, ils ne se montrent pas.
const SKIP_S: f64 = 0.1;

const HEAD: usize = 8;
const fn head(k: usize) -> usize {
    64 * k
}
const fn log(k: usize) -> usize {
    1024 * (k + 1)
}
const fn data(k: usize) -> usize {
    65_536 * (4 * k + 2)
}

/// Les cases de gmem ([`cp_sys::fxc::Gmem`], ou une memoire d'essai).
pub(crate) trait Cells {
    fn block(&self, from: usize, out: &mut [f64]);
    fn put(&self, i: usize, v: f64);
}

impl Cells for cp_sys::fxc::Gmem {
    fn block(&self, from: usize, out: &mut [f64]) {
        self.read_block(from, out);
    }
    fn put(&self, i: usize, v: f64) {
        self.write(i, v);
    }
}

/// La cle d'un effet a sa place (`sc_here` du JSFX) : le numero de la piste
/// (0 la maitre), son rang dans la chaine.
pub(crate) fn place_key(track: i32, fx: usize) -> f64 {
    1.0 + 4096.0 * track.max(0) as f64 + fx as f64
}

/// Ce que REAPER fait sortir en ce moment.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Heard {
    pub playing: bool,
    /// Le bloc que REAPER calcule pour la carte (`GetPlayPosition2`), s.
    pub pos: f64,
    pub rate: f64,
    /// Le temps passe depuis la derniere lecture, s.
    pub dt: f64,
}

/// Ce qu'une lecture a rendu (les echantillons sont dans `l` et `r`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Got {
    pub srate: f64,
    /// Ces echantillons ne suivent pas les precedents.
    pub gap: bool,
    /// Ou en est le projet (s) au dernier echantillon ; aucun : la piste se
    /// calcule en direct (lecture arretee).
    pub pos: Option<f64>,
}

#[derive(Clone, Copy, Debug)]
struct Block {
    end: f64,
    pos: f64,
    playing: bool,
    len: f64,
}

/// Un lecteur : une instance demandee dans un creneau.
#[derive(Debug, Default)]
pub(crate) struct Reader {
    slot: usize,
    flow: f64,
    total: f64,
    /// Rien n'est arrive a l'heure depuis (s) : l'heure est inconnue.
    late: f64,
    /// Rendus a chaque image, jamais realloues.
    buf: Vec<f64>,
    log: Vec<f64>,
}

impl Reader {
    pub fn new(slot: usize) -> Reader {
        Reader {
            slot,
            ..Reader::default()
        }
    }

    /// Plus personne ne lit ce creneau : l'effet se tait au bloc suivant.
    pub fn stop(&mut self, g: &impl Cells) {
        g.put(head(self.slot), 0.0);
        g.put(head(self.slot) + 1, 0.0);
    }

    /// Demande l'instance `key` et rend son son neuf, jusqu'a ce qui s'entend.
    /// `None` : elle n'a encore rien ecrit.
    pub fn read(
        &mut self,
        g: &impl Cells,
        key: f64,
        now: Heard,
        l: &mut Vec<f32>,
        r: &mut Vec<f32>,
    ) -> Option<Got> {
        l.clear();
        r.clear();
        let h = head(self.slot);
        g.put(h + 1, LEASE);
        g.put(h, key);
        let mut v = [0.0; HEAD];
        g.block(h, &mut v);
        let [_, _, who, total, srate, start, flow, logs] = v;
        if who != key || srate <= 0.0 {
            return None;
        }
        let mut got = Got {
            srate,
            ..Got::default()
        };
        if flow != self.flow || total < self.total {
            // Le premier flux d'un lecteur neuf ne suit rien.
            got.gap = self.flow != 0.0;
            self.flow = flow;
            self.total = start;
            self.late = 0.0;
        }
        let oldest = start.max(total - RING as f64 + GUARD);
        if self.total < oldest {
            got.gap = true;
            self.total = oldest;
        }
        let (end, pos) = self.audible(g, total, srate, logs, now);
        got.pos = pos;
        if end - self.total > (now.dt + SKIP_S) * srate {
            got.gap = true;
            self.total = (end - now.dt * srate).floor();
        }
        let n = (end - self.total).max(0.0) as usize;
        self.copy(g, 0, n, l);
        self.copy(g, 1, n, r);
        self.total += n as f64;
        Some(got)
    }

    /// Jusqu'ou le son s'entend deja (en total), et la position du projet la.
    fn audible(
        &mut self,
        g: &impl Cells,
        total: f64,
        srate: f64,
        logs: f64,
        now: Heard,
    ) -> (f64, Option<f64>) {
        self.log.resize(LOGS * 4, 0.0);
        g.block(log(self.slot), &mut self.log);
        let count = (logs.max(0.0) as usize).min(LOGS);
        let newest = logs.max(0.0) as usize;
        // Du plus recent au plus ancien.
        let blocks = (0..count).map(|k| {
            let c = &self.log[(newest - 1 - k) % LOGS * 4..][..4];
            Block {
                end: c[0],
                pos: c[1],
                playing: c[2] as i64 & 1 != 0,
                len: c[3],
            }
        });
        let per_s = srate / now.rate.max(0.01);
        let mut found = None;
        let mut ahead = false;
        let mut next = total;
        for (k, b) in blocks.enumerate() {
            // Un autre flux : ses comptes ne sont pas les notres.
            if b.end != next {
                break;
            }
            next = b.end - b.len;
            if k == 0 && !(b.playing && now.playing) {
                break;
            }
            // Deja rendu, ou d'avant l'arret : on n'ira pas plus loin.
            if !b.playing || b.end <= self.total {
                break;
            }
            let into = (now.pos - b.pos) * per_s;
            ahead |= into < 0.0;
            if (0.0..=b.len).contains(&into) {
                // Le plus ancien gagne : une boucle courte passe deux fois
                // au meme endroit dans l'avance.
                let end = (b.end - b.len + into).floor();
                found = Some((end.max(self.total), Some(now.pos)));
            } else if k == 0 && into > b.len && into - b.len < 0.25 * srate {
                // Pas d'avance : le dernier bloc sort deja.
                return (total, Some(b.pos + b.len / per_s));
            }
        }
        if let Some(f) = found {
            self.late = 0.0;
            return f;
        }
        if ahead && now.playing && self.late < 0.5 {
            // Calcule d'avance, pas encore entendu.
            self.late += now.dt;
            return (self.total, None);
        }
        (total, None)
    }

    fn copy(&mut self, g: &impl Cells, side: usize, n: usize, out: &mut Vec<f32>) {
        let base = data(self.slot) + side * RING;
        let from = (self.total % RING as f64) as usize;
        let first = n.min(RING - from);
        for (at, len) in [(from, first), (0, n - first)] {
            if len > 0 {
                self.buf.clear();
                self.buf.resize(len, 0.0);
                g.block(base + at, &mut self.buf);
                out.extend(self.buf.iter().map(|&v| v as f32));
            }
        }
    }
}

/// Une position qui avance avec le son. Celle de REAPER avance par blocs
/// (dix millisecondes d'un coup) ; le compte des echantillons est exact : on
/// suit le compte, tire tout doucement vers la mesure.
#[derive(Debug, Default)]
pub(crate) struct Glide(Option<f64>);

impl Glide {
    /// `step` : l'avance de ces echantillons ; `snap` : au-dela, c'est un saut
    /// (une boucle, un clic dans la regle).
    pub fn step(&mut self, seen: f64, step: f64, snap: f64) -> f64 {
        let x = match self.0 {
            Some(x) if (seen - x - step).abs() <= snap => {
                let p = x + step;
                p + (seen - p) * 0.03
            }
            _ => seen,
        };
        self.0 = Some(x);
        x
    }

    pub fn clear(&mut self) {
        self.0 = None;
    }
}

#[cfg(test)]
mod tests;
