//! Les deux sorties de la carte ou va la maitre, pour Scope : le crochet
//! audio (passage « post ») les copie dans un anneau, le fil principal lit ce
//! qui est neuf depuis son dernier compte. Sans verrou : le fil audio ne fait
//! qu'ecrire des atomiques, et rien du tout quand personne ne lit.
//!
//! Aucun effet n'est pose sur la maitre : c'est ce qui sort de la carte, donc
//! ce qu'on entend, fader de la maitre et apercus compris.

use std::sync::atomic::{AtomicI64, AtomicU32, AtomicU64, Ordering};

use cp_sys::audio::AudioHook;

/// En paires : 2,7 s a 48 kHz, 0,7 s a 192 kHz.
const N: usize = 1 << 17;
/// Ce qui se reecrit peut-etre pendant qu'on lit : jamais relu.
const GUARD: u64 = 16384;
/// Ce que vaut une demande de lecture, en frames : sans nouvelle demande, le
/// crochet cesse de copier.
const LEASE: i64 = 2 * 48_000;

/// Ce que le lecteur tient, et ce qu'on lui rend.
pub use cp_abi::OutRead;

/// Une paire (gauche, droite) dans un seul mot : jamais dechiree.
struct Ring<const M: usize> {
    buf: [AtomicU64; M],
    /// Les paires ecrites depuis le depart.
    wpos: AtomicU64,
    /// La premiere paire du flux courant : avant elle, d'autres sorties, une
    /// autre frequence, ou un temps ou personne ne lisait.
    start: AtomicU64,
    flow: AtomicU32,
    /// Ce qu'on demande (`key`), et ce que le fil audio ecrit.
    ask: AtomicU64,
    done: AtomicU64,
    lease: AtomicI64,
    srate: AtomicU64,
    /// Pour le journal : les blocs copies, les blocs sans sortie, la crete.
    blocks: AtomicU32,
    none: AtomicU32,
    peak: AtomicU32,
}

#[allow(clippy::declare_interior_mutable_const)]
const ZERO: AtomicU64 = AtomicU64::new(0);
static RING: Ring<N> = Ring::new();

/// La paire demandee, en un mot (0 : rien). `ch1` < 0 : mono.
fn key(ch0: i32, ch1: i32) -> u64 {
    if ch0 < 0 {
        return 0;
    }
    (1 << 40) | ((ch0 as u64 & 0xFFFF) << 16) | ((ch1.max(-1) + 1) as u64 & 0xFFFF)
}

fn channels(key: u64) -> (i32, i32) {
    (((key >> 16) & 0xFFFF) as i32, (key & 0xFFFF) as i32 - 1)
}

impl<const M: usize> Ring<M> {
    const fn new() -> Ring<M> {
        Ring {
            buf: [ZERO; M],
            wpos: AtomicU64::new(0),
            start: AtomicU64::new(0),
            flow: AtomicU32::new(0),
            ask: AtomicU64::new(0),
            done: AtomicU64::new(0),
            lease: AtomicI64::new(0),
            srate: AtomicU64::new(0),
            blocks: AtomicU32::new(0),
            none: AtomicU32::new(0),
            peak: AtomicU32::new(0),
        }
    }

    /// Le fil audio : un bloc. `out(ch)` rend une sortie de la carte.
    fn block<'a>(&self, frames: i32, srate: f64, out: impl Fn(i32) -> Option<&'a [f64]>) {
        let ask = self.ask.load(Ordering::Acquire);
        let left = self.lease.load(Ordering::Relaxed);
        if ask == 0 || left <= 0 || frames <= 0 {
            // Personne ne lit : la prochaine demande repart d'un flux neuf.
            if self.done.load(Ordering::Relaxed) != 0 {
                self.done.store(0, Ordering::Release);
            }
            return;
        }
        self.lease.store(left - frames as i64, Ordering::Relaxed);
        let (c0, c1) = channels(ask);
        let Some(l) = out(c0) else {
            self.none.fetch_add(1, Ordering::Relaxed);
            return;
        };
        let r = out(c1).unwrap_or(l);
        let mut w = self.wpos.load(Ordering::Relaxed);
        if self.done.load(Ordering::Relaxed) != ask
            || self.srate.load(Ordering::Relaxed) != srate.to_bits()
        {
            self.srate.store(srate.to_bits(), Ordering::Relaxed);
            self.start.store(w, Ordering::Relaxed);
            self.flow.fetch_add(1, Ordering::Relaxed);
            self.done.store(ask, Ordering::Release);
        }
        let mut peak = f32::from_bits(self.peak.load(Ordering::Relaxed));
        for (&a, &b) in l.iter().zip(r) {
            let (a, b) = (a as f32, b as f32);
            peak = peak.max(a.abs()).max(b.abs());
            let v = ((a.to_bits() as u64) << 32) | b.to_bits() as u64;
            self.buf[w as usize % M].store(v, Ordering::Relaxed);
            w += 1;
        }
        self.wpos.store(w, Ordering::Release);
        self.blocks.fetch_add(1, Ordering::Relaxed);
        self.peak.store(peak.to_bits(), Ordering::Relaxed);
    }

    /// Le fil principal : les paires neuves depuis `io.total`, au plus la
    /// longueur de `l` et `r` ; le reste au prochain appel. `ch0` < 0 : arrete.
    fn read(&self, ch0: i32, ch1: i32, io: &mut OutRead, l: &mut [f32], r: &mut [f32]) -> usize {
        let k = key(ch0, ch1);
        self.ask.store(k, Ordering::Release);
        self.lease
            .store(if k == 0 { 0 } else { LEASE }, Ordering::Relaxed);
        io.gap = 0;
        if k == 0 || self.done.load(Ordering::Acquire) != k {
            // Le fil audio n'a pas encore pris cette demande.
            return 0;
        }
        io.srate = f64::from_bits(self.srate.load(Ordering::Relaxed));
        let w = self.wpos.load(Ordering::Acquire);
        let mut first = self.start.load(Ordering::Relaxed);
        first = first.max(w.saturating_sub(M as u64 - GUARD.min(M as u64 / 4)));
        let flow = self.flow.load(Ordering::Relaxed);
        if io.flow != flow || io.total < first || io.total > w {
            // Le premier flux d'un lecteur neuf ne suit rien : pas un trou.
            io.gap = (io.flow != 0) as i32;
            io.flow = flow;
            io.total = first;
        }
        let n = ((w - io.total) as usize).min(l.len()).min(r.len());
        for (i, (a, b)) in l[..n].iter_mut().zip(r[..n].iter_mut()).enumerate() {
            let v = self.buf[(io.total as usize + i) % M].load(Ordering::Relaxed);
            *a = f32::from_bits((v >> 32) as u32);
            *b = f32::from_bits(v as u32);
        }
        io.total += n as u64;
        n
    }
}

/// Dans le crochet, passage « post » : les sorties telles que REAPER les a
/// laissees.
pub(crate) fn on_block(frames: i32, srate: f64) {
    RING.block(frames, srate, |ch| AudioHook::output(ch, frames));
}

/// Les echantillons neufs de la paire demandee (`ch1` < 0 : mono, `ch0` < 0 :
/// arrete) ; rend combien. Un trou ou un flux neuf se dit dans `io.gap`.
pub fn read(ch0: i32, ch1: i32, io: &mut OutRead, l: &mut [f32], r: &mut [f32]) -> usize {
    RING.read(ch0, ch1, io, l, r)
}

/// Pour le journal : (blocs copies, blocs sans sortie, crete) depuis le
/// dernier appel.
pub fn take_stats() -> (u32, u32, f32) {
    (
        RING.blocks.swap(0, Ordering::Relaxed),
        RING.none.swap(0, Ordering::Relaxed),
        f32::from_bits(RING.peak.swap(0, Ordering::Relaxed)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f64 = 48_000.0;

    /// Un bloc ou la sortie `c` porte `t + 1000 c`.
    fn feed<const M: usize>(g: &Ring<M>, t: &mut f64, n: usize, outs: i32) {
        let bufs: Vec<Vec<f64>> = (0..outs)
            .map(|c| (0..n).map(|i| *t + i as f64 + 1000.0 * c as f64).collect())
            .collect();
        g.block(n as i32, SR, |c| {
            usize::try_from(c)
                .ok()
                .and_then(|c| bufs.get(c))
                .map(|b| b.as_slice())
        });
        *t += n as f64;
    }

    fn ring() -> Box<Ring<1024>> {
        Box::new(Ring::new())
    }

    #[test]
    fn rien_ne_s_ecrit_quand_personne_ne_lit() {
        let g = ring();
        let mut t = 0.0;
        feed(&g, &mut t, 64, 2);
        assert_eq!(g.wpos.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn chaque_echantillon_arrive_une_fois_et_dans_l_ordre() {
        let g = ring();
        let mut t = 0.0;
        let mut io = OutRead::default();
        let (mut l, mut r) = ([0f32; 100], [0f32; 100]);
        assert_eq!(g.read(0, 1, &mut io, &mut l, &mut r), 0);
        let mut want = 0.0f32;
        for n in [64usize, 128, 441, 1, 300, 512] {
            feed(&g, &mut t, n, 2);
            loop {
                let got = g.read(0, 1, &mut io, &mut l, &mut r);
                assert_eq!((io.gap, io.srate), (0, SR));
                for i in 0..got {
                    assert_eq!((l[i], r[i]), (want, want + 1000.0));
                    want += 1.0;
                }
                if got == 0 {
                    break;
                }
            }
        }
        assert_eq!(want, 1446.0);
    }

    #[test]
    fn un_lecteur_en_retard_saute_et_le_sait() {
        let g = ring();
        let mut t = 0.0;
        let mut io = OutRead::default();
        let (mut l, mut r) = (vec![0f32; 4096], vec![0f32; 4096]);
        g.read(0, 1, &mut io, &mut l, &mut r);
        feed(&g, &mut t, 100, 2);
        assert_eq!(g.read(0, 1, &mut io, &mut l, &mut r), 100);
        for _ in 0..30 {
            feed(&g, &mut t, 100, 2);
        }
        let n = g.read(0, 1, &mut io, &mut l, &mut r);
        // Le dernier quart de l'anneau, que le fil audio reecrit, est laisse.
        assert_eq!((n, io.gap), (768, 1));
        assert_eq!(l[n - 1], 3099.0);
        assert_eq!(l[0], 3100.0 - 768.0);
        feed(&g, &mut t, 10, 2);
        assert_eq!(g.read(0, 1, &mut io, &mut l, &mut r), 10);
        assert_eq!(io.gap, 0);
    }

    #[test]
    fn une_autre_paire_ne_melange_rien() {
        let g = ring();
        let mut t = 0.0;
        let mut io = OutRead::default();
        let (mut l, mut r) = ([0f32; 512], [0f32; 512]);
        g.read(0, 1, &mut io, &mut l, &mut r);
        feed(&g, &mut t, 64, 6);
        assert_eq!(g.read(0, 1, &mut io, &mut l, &mut r), 64);
        assert_eq!(io.gap, 0);
        feed(&g, &mut t, 64, 6);
        // Ces 64 de la premiere paire ne sont jamais lus par la seconde.
        assert_eq!(g.read(4, 5, &mut io, &mut l, &mut r), 0);
        feed(&g, &mut t, 32, 6);
        assert_eq!(g.read(4, 5, &mut io, &mut l, &mut r), 32);
        assert_eq!((l[0], r[0], io.gap), (4128.0, 5128.0, 1));
        // Mono : la meme des deux cotes.
        g.read(2, -1, &mut io, &mut l, &mut r);
        feed(&g, &mut t, 8, 6);
        assert_eq!(g.read(2, -1, &mut io, &mut l, &mut r), 8);
        assert_eq!((l[0], r[0], io.gap), (2160.0, 2160.0, 1));
    }

    #[test]
    fn une_sortie_absente_se_tait() {
        let g = ring();
        let mut t = 0.0;
        let mut io = OutRead::default();
        let (mut l, mut r) = ([0f32; 512], [0f32; 512]);
        g.read(6, 7, &mut io, &mut l, &mut r);
        feed(&g, &mut t, 64, 2);
        assert_eq!(g.read(6, 7, &mut io, &mut l, &mut r), 0);
        assert_eq!(g.none.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn la_copie_s_arrete_seule_et_repart_en_le_disant() {
        let g = ring();
        let mut t = 0.0;
        let mut io = OutRead::default();
        let (mut l, mut r) = ([0f32; 512], [0f32; 512]);
        g.read(0, 1, &mut io, &mut l, &mut r);
        feed(&g, &mut t, 512, 2);
        assert_eq!(g.read(0, 1, &mut io, &mut l, &mut r), 512);
        for _ in 0..299 {
            feed(&g, &mut t, 512, 2);
        }
        let w = g.wpos.load(Ordering::Relaxed) - 512;
        assert!((LEASE as u64..LEASE as u64 + 512).contains(&w), "{w}");
        assert_eq!(g.read(0, 1, &mut io, &mut l, &mut r), 0);
        feed(&g, &mut t, 64, 2);
        assert_eq!(g.read(0, 1, &mut io, &mut l, &mut r), 64);
        assert_eq!((l[0], io.gap), (300.0 * 512.0, 1));
        // Arret demande : plus rien ne s'ecrit.
        g.read(-1, -1, &mut io, &mut l, &mut r);
        let w = g.wpos.load(Ordering::Relaxed);
        feed(&g, &mut t, 64, 2);
        assert_eq!(g.wpos.load(Ordering::Relaxed), w);
    }

    #[test]
    fn lu_pendant_qu_on_ecrit_rien_n_est_dechire() {
        static G: Ring<16384> = Ring::new();
        let mut io = OutRead::default();
        let (mut l, mut r) = (vec![0f32; 4096], vec![0f32; 4096]);
        G.read(0, 1, &mut io, &mut l, &mut r);
        std::thread::scope(|s| {
            let h = s.spawn(|| {
                let mut t = 0.0;
                for _ in 0..4000 {
                    feed(&G, &mut t, 64, 2);
                }
            });
            let mut last = -1.0f32;
            while !h.is_finished() {
                let n = G.read(0, 1, &mut io, &mut l, &mut r);
                for i in 0..n {
                    assert_eq!(r[i], l[i] + 1000.0);
                    assert!(l[i] > last || (io.gap == 1 && i == 0));
                    last = l[i];
                }
            }
        });
    }
}
