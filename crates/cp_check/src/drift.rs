//! LE SON DE WINDOWS VA-T-IL A LA VITESSE DE LA CARTE ? Pur.
//!
//! Le mal que le gardien soigne (mesure les 26 et 31 decembre 2026) : la carte
//! tourne a 44 100 Hz, et Windows lui envoie 47 771 ou 48 706 echantillons par
//! seconde. Le surplus est jete : le son craque sans arret, sur toutes les
//! sorties Windows de la carte, jusqu'a ce que quelqu'un la fasse repartir.

/// Au-dela de cet ecart, ce n'est plus de la mesure (elle tremble de 1 %).
const OFF: f64 = 0.04;
/// Combien de secondes l'ecart doit tenir. Trop vite : c'est la panne, on est
/// sur en trois secondes. Trop lent : un PC a genoux le fait aussi, on
/// patiente.
const FAST: u32 = 2;
const SLOW: u32 = 10;
/// Une mesure porte sur les deux dernieres secondes.
const SPAN: usize = 3;
/// Un trou dans les mesures (PC en veille, ou bloque) : on recommence.
const HOLE: f64 = 1.8;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pace {
    /// Pas encore de quoi dire.
    Wait,
    Good(f64),
    /// Hors de vitesse, et ca dure : echantillons par seconde.
    Off(f64),
}

pub struct Drift {
    want: f64,
    seen: Vec<(f64, u64)>,
    fast: u32,
    slow: u32,
}

impl Drift {
    /// `want` : les echantillons par seconde qu'on attend.
    pub fn new(want: u32) -> Drift {
        Drift {
            want: want as f64,
            seen: Vec::with_capacity(SPAN + 1),
            fast: 0,
            slow: 0,
        }
    }

    /// A `t` secondes, Windows en a puise `eaten` en tout.
    pub fn feed(&mut self, t: f64, eaten: u64) -> Pace {
        if self.seen.last().is_some_and(|l| t - l.0 > HOLE) {
            self.seen.clear();
            (self.fast, self.slow) = (0, 0);
        }
        self.seen.push((t, eaten));
        if self.seen.len() < SPAN {
            return Pace::Wait;
        }
        if self.seen.len() > SPAN {
            self.seen.remove(0);
        }
        let (t0, e0) = self.seen[0];
        let rate = eaten.saturating_sub(e0) as f64 / (t - t0).max(0.1);
        let off = rate / self.want - 1.0;
        self.fast = if off > OFF { self.fast + 1 } else { 0 };
        self.slow = if off < -OFF { self.slow + 1 } else { 0 };
        if self.fast >= FAST || self.slow >= SLOW {
            Pace::Off(rate)
        } else if self.fast + self.slow > 0 {
            Pace::Wait
        } else {
            Pace::Good(rate)
        }
    }
}

/// Quand reessayer : tout de suite la premiere fois, puis de plus en plus
/// tard. Une panne qu'on ne sait pas reparer ne coupe pas le son en boucle.
#[derive(Default)]
pub struct Retry {
    tries: usize,
    last: f64,
}

impl Retry {
    const WAITS: [f64; 3] = [15.0, 300.0, 1800.0];
    /// Le son tient depuis ce temps : la panne suivante est une neuve.
    const HEALED: f64 = 600.0;

    pub fn may(&self, now: f64) -> bool {
        match self.tries {
            0 => true,
            n => now - self.last >= Retry::WAITS[(n - 1).min(Retry::WAITS.len() - 1)],
        }
    }

    pub fn tried(&mut self, now: f64) {
        self.tries += 1;
        self.last = now;
    }

    pub fn good(&mut self, now: f64) {
        if now - self.last >= Retry::HEALED {
            self.tries = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Windows puise par blocs de 10 ms : la mesure tremble d'autant.
    fn run(d: &mut Drift, from: f64, rate: f64, secs: u32) -> Vec<Pace> {
        (0..secs)
            .map(|i| {
                let t = from + i as f64 * 1.003;
                let blocks = (t * rate / 441.0) as u64;
                let shake = [0, 2, 1][i as usize % 3];
                d.feed(t, (blocks + shake) * 441)
            })
            .collect()
    }

    #[test]
    fn a_healthy_card_is_never_accused() {
        let v = run(&mut Drift::new(44100), 0.0, 44100.0, 600);
        assert_eq!(v[..2], [Pace::Wait, Pace::Wait]);
        assert!(v[2..].iter().all(|p| matches!(p, Pace::Good(_))));
    }

    #[test]
    fn the_real_faults_are_seen_in_three_seconds() {
        for r in [47771.0, 48706.0] {
            let v = run(&mut Drift::new(44100), 0.0, r, 5);
            let i = v.iter().position(|p| matches!(p, Pace::Off(_))).unwrap();
            assert_eq!(i, 3, "{r} : {v:?}");
            let Pace::Off(seen) = v[i] else { panic!() };
            assert!((seen / r - 1.0).abs() < 0.015);
            assert!(!v.iter().any(|p| matches!(p, Pace::Good(_))));
        }
    }

    #[test]
    fn a_pc_on_its_knees_is_given_time() {
        let mut d = Drift::new(44100);
        let v = run(&mut d, 0.0, 30000.0, 9);
        assert!(v.iter().all(|p| *p == Pace::Wait));
        let v = run(&mut Drift::new(44100), 0.0, 0.0, 20);
        assert!(matches!(v[19], Pace::Off(_)));
    }

    #[test]
    fn a_nap_is_not_a_fault() {
        let mut d = Drift::new(44100);
        run(&mut d, 0.0, 44100.0, 5);
        // Une heure de veille : rien n'a ete puise.
        assert_eq!(d.feed(3600.0, 44100 * 6), Pace::Wait);
        assert_eq!(d.feed(3601.0, 44100 * 7), Pace::Wait);
        assert!(matches!(d.feed(3602.0, 44100 * 8), Pace::Good(_)));
    }

    #[test]
    fn repairs_space_out_and_start_over_once_healed() {
        let mut r = Retry::default();
        let (mut t, mut at) = (0.0, Vec::new());
        while t < 7200.0 {
            if r.may(t) {
                r.tried(t);
                at.push(t);
            }
            t += 1.0;
        }
        assert_eq!(at, [0.0, 15.0, 315.0, 2115.0, 3915.0, 5715.0]);
        r.good(5800.0);
        assert!(!r.may(5801.0), "une seconde de bon son ne prouve rien");
        r.good(5715.0 + 600.0);
        assert!(r.may(5715.0 + 600.0));
    }
}
