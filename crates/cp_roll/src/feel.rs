//! FEEL : le JEU d'un clip, a part de ses notes. Transposer, plus fort, plus
//! court, balance, humain, la chance : les notes ecrites ne bougent pas, ce
//! qu'on entend change. « Bake » ecrit le resultat dans les notes et remet
//! tout a zero.
//!
//! Une seule porte entre les notes ecrites et ce qu'on entend
//! ([`Feel::play`]) : la vue (qui dessine les notes jouees et celles
//! d'origine en transparence), la lane qui joue et l'arrangement passent par
//! elle. Le hasard de HUMAN est fixe : la meme note recoit toujours le meme
//! ecart, d'une passe a l'autre et apres un rechargement.

use crate::Scale;

/// La plus courte duree qu'un reglage laisse (noires).
pub const LEN_MIN: f64 = 0.03;

/// Les reglages d'un clip MIDI. Au repos ([`Feel::default`]), rien ne change.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Feel {
    /// Demi-tons, -24..24.
    pub transpose: i32,
    /// Ajoute a la velocite, -64..64.
    pub vel: i32,
    /// La duree des notes, 5..200 %.
    pub gate: f64,
    /// Retarde les doubles-croches impaires, 0..100 %.
    pub swing: f64,
    /// De petits ecarts de temps et de force, 0..100 %.
    pub human: f64,
    /// Multiplie la chance de chaque note, 0..100 %.
    pub chance: f64,
    /// Ramene chaque note dans la gamme du clip.
    pub in_scale: bool,
}

impl Default for Feel {
    fn default() -> Feel {
        Feel {
            transpose: 0,
            vel: 0,
            gate: 100.0,
            swing: 0.0,
            human: 0.0,
            chance: 100.0,
            in_scale: false,
        }
    }
}

/// Une note a jouer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ev {
    /// Son debut depuis celui du clip, et sa duree (noires).
    pub q: f64,
    pub len: f64,
    pub pitch: i32,
    pub chan: i32,
    pub vel: i32,
    /// 0..100.
    pub prob: f64,
}

/// Un hasard toujours pareil, 0..1.
pub(crate) fn hash01(a: u32, b: u32) -> f64 {
    let mut x =
        a.wrapping_add(1).wrapping_mul(374_761_393) ^ b.wrapping_add(1).wrapping_mul(668_265_263);
    x = (x ^ (x >> 13)).wrapping_mul(1_274_126_177);
    (x ^ (x >> 16)) as f64 / 4_294_967_296.0
}

/// Ce qui distingue une note ecrite d'une autre : ou elle est, sa hauteur.
fn key_of(e: &Ev) -> u32 {
    let tick = (e.q * 960.0).round() as i64 as u32;
    tick.wrapping_mul(128).wrapping_add(e.pitch as u32)
}

impl Feel {
    pub fn is_off(&self) -> bool {
        *self == Feel::default()
    }

    /// Chaque reglage dans sa course.
    pub fn clean(self) -> Feel {
        let c = |v: f64, a: f64, b: f64, d: f64| if v.is_finite() { v.clamp(a, b) } else { d };
        Feel {
            transpose: self.transpose.clamp(-24, 24),
            vel: self.vel.clamp(-64, 64),
            gate: c(self.gate, 5.0, 200.0, 100.0),
            swing: c(self.swing, 0.0, 100.0, 0.0),
            human: c(self.human, 0.0, 100.0, 0.0),
            chance: c(self.chance, 0.0, 100.0, 100.0),
            in_scale: self.in_scale,
        }
    }

    /// La hauteur jouee d'une hauteur ecrite.
    pub fn pitch(&self, p: i32, scale: Option<Scale>) -> i32 {
        let p = (p + self.transpose).clamp(0, 127);
        match scale {
            Some(s) if self.in_scale => s.snap(p).clamp(0, 127),
            _ => p,
        }
    }

    /// La hauteur a ecrire pour qu'on entende `p` : une note enregistree
    /// par-dessus un clip transpose garde la hauteur qu'on a jouee.
    pub fn written(&self, p: i32) -> i32 {
        (p - self.transpose).clamp(0, 127)
    }

    /// Les notes ecrites deviennent les notes jouees, dans le meme ordre.
    /// `len` : la longueur du clip ; `span` : la zone qui boucle (une note
    /// qui y est y reste : poussee devant l'accolade, elle ne jouerait plus).
    pub fn play(&self, evs: &mut [Ev], scale: Option<Scale>, len: f64, span: (f64, f64)) {
        if self.is_off() {
            return;
        }
        let (s, h) = (self.swing / 100.0, self.human / 100.0);
        for e in evs.iter_mut() {
            let (q0, key) = (e.q, key_of(e));
            e.pitch = self.pitch(e.pitch, scale);
            if s > 0.0 {
                // Chaque croche se plie en deux moities : la seconde part
                // plus tard (a 100 %, aux trois quarts).
                let b = (e.q * 2.0 + 1e-6).floor();
                let f = (e.q * 2.0 - b).clamp(0.0, 1.0);
                let m = 0.5 + 0.25 * s;
                let f = if f < 0.5 {
                    f * 2.0 * m
                } else {
                    m + (f - 0.5) * 2.0 * (1.0 - m)
                };
                e.q = (b + f) / 2.0;
            }
            let mut vel = (e.vel + self.vel) as f64;
            if h > 0.0 {
                e.q += (hash01(key, 3) - 0.5) * h * 0.2;
                vel += (hash01(key, 7) - 0.5) * h * 50.0;
            }
            let inside = q0 >= span.0 - 1e-9 && q0 < span.1 - 1e-9;
            let (a, b) = if inside { span } else { (0.0, len) };
            e.q = e.q.min(b - 1e-3).max(a);
            e.vel = vel.round().clamp(1.0, 127.0) as i32;
            e.len = (e.len * self.gate / 100.0).max(LEN_MIN);
            e.prob = (e.prob * self.chance / 100.0).clamp(0.0, 100.0);
        }
        // Une note allongee ou deplacee ne recouvre pas la suivante de la
        // meme hauteur (son relachement couperait l'autre).
        if self.gate > 100.0 || s > 0.0 || h > 0.0 || self.in_scale {
            let mut order: Vec<usize> = (0..evs.len()).collect();
            order.sort_by(|&x, &y| {
                let k = |i: usize| (evs[i].chan, evs[i].pitch);
                k(x).cmp(&k(y)).then(evs[x].q.total_cmp(&evs[y].q))
            });
            for w in order.windows(2) {
                let (n, next) = (evs[w[0]], evs[w[1]]);
                if (n.chan, n.pitch) == (next.chan, next.pitch)
                    && next.q > n.q + 0.01
                    && next.q < n.q + n.len
                {
                    evs[w[0]].len = next.q - n.q;
                }
            }
        }
    }

    /// Sa forme ecrite (dans la case) ; vide au repos.
    pub fn to_text(&self) -> String {
        if self.is_off() {
            return String::new();
        }
        format!(
            "{},{},{},{},{},{},{}",
            self.transpose,
            self.vel,
            self.gate,
            self.swing,
            self.human,
            self.chance,
            self.in_scale as u8
        )
    }

    /// Relit [`Feel::to_text`] ; ce qui manque reste au repos.
    pub fn of_text(s: &str) -> Feel {
        let v: Vec<Option<f64>> = s.split(',').map(|x| x.trim().parse().ok()).collect();
        let at = |i: usize, d: f64| v.get(i).copied().flatten().unwrap_or(d);
        Feel {
            transpose: at(0, 0.0) as i32,
            vel: at(1, 0.0) as i32,
            gate: at(2, 100.0),
            swing: at(3, 0.0),
            human: at(4, 0.0),
            chance: at(5, 100.0),
            in_scale: at(6, 0.0) > 0.5,
        }
        .clean()
    }
}

/// L'enveloppe d'un clip audio : des secondes, et le niveau tenu (0..1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Adsr {
    pub a: f64,
    pub d: f64,
    pub s: f64,
    pub r: f64,
}

impl Default for Adsr {
    /// Celle qu'on trouve en l'allumant.
    fn default() -> Adsr {
        Adsr {
            a: 0.0,
            d: 0.4,
            s: 1.0,
            r: 0.12,
        }
    }
}

impl Adsr {
    pub fn clean(self) -> Adsr {
        let c = |v: f64, b: f64| if v.is_finite() { v.clamp(0.0, b) } else { 0.0 };
        Adsr {
            a: c(self.a, 2.0),
            d: c(self.d, 4.0),
            s: c(self.s, 1.0),
            r: c(self.r, 4.0),
        }
    }

    /// La montee, `x` de 0 a 1 ; la chute et la fin, de 1 a 0. Les courbes
    /// du moteur, une fraction par echantillon : `x / (x + k (1 - x))`.
    pub fn rise(x: f64) -> f64 {
        bend(x, 0.742)
    }

    pub fn drop(x: f64) -> f64 {
        1.0 - bend(x, 1.0 / 3.0)
    }

    pub fn fall(x: f64) -> f64 {
        1.0 - bend(x, 0.4925)
    }

    /// Le niveau (0..1) a la seconde `t`, tant que le son est tenu.
    pub fn held(&self, t: f64) -> f64 {
        if t < self.a {
            Adsr::rise(t / self.a)
        } else if t < self.a + self.d {
            self.s + (1.0 - self.s) * Adsr::drop((t - self.a) / self.d)
        } else {
            self.s
        }
    }

    /// Le niveau d'un son de `len` secondes : la fin tombe a son bout, d'ou
    /// qu'elle parte.
    pub fn at(&self, t: f64, len: f64) -> f64 {
        let r = self.r.min(len);
        if r > 0.0 && t > len - r {
            self.held(len - r) * Adsr::fall((t - len + r) / r)
        } else {
            self.held(t)
        }
    }

    /// Le niveau d'un son arrete a `len` secondes : la fin vient apres.
    pub fn stopped(&self, t: f64, len: f64) -> f64 {
        if t <= len {
            self.held(t)
        } else if self.r > 0.0 {
            self.held(len) * Adsr::fall((t - len) / self.r)
        } else {
            0.0
        }
    }
}

fn bend(x: f64, k: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x / (x + k * (1.0 - x))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(q: f64, len: f64, pitch: i32) -> Ev {
        Ev {
            q,
            len,
            pitch,
            chan: 0,
            vel: 100,
            prob: 100.0,
        }
    }

    fn sixteenths() -> Vec<Ev> {
        (0..16)
            .map(|k| ev(k as f64 * 0.25, 0.25, 60 + k % 5))
            .collect()
    }

    fn play(f: Feel, v: &[Ev]) -> Vec<Ev> {
        let mut o = v.to_vec();
        f.play(&mut o, None, 4.0, (0.0, 4.0));
        o
    }

    #[test]
    fn at_rest_nothing_changes() {
        let v = sixteenths();
        assert_eq!(play(Feel::default(), &v), v);
        assert_eq!(Feel::default().to_text(), "");
        assert!(Feel::of_text("").is_off());
    }

    #[test]
    fn each_control_does_its_own_thing() {
        let v = sixteenths();
        let f = Feel::default();
        let o = play(Feel { transpose: 12, ..f }, &v);
        assert!(o.iter().zip(&v).all(|(a, b)| a.pitch == b.pitch + 12));
        let o = play(Feel { gate: 50.0, ..f }, &v);
        assert!(o.iter().all(|e| (e.len - 0.125).abs() < 1e-12));
        let o = play(Feel { vel: 60, ..f }, &v);
        assert!(o.iter().all(|e| e.vel == 127));
        let o = play(Feel { chance: 25.0, ..f }, &v);
        assert!(o.iter().all(|e| e.prob == 25.0));
        // Le balancement : les paires restent, les impaires attendent.
        let o = play(Feel { swing: 100.0, ..f }, &v);
        for (k, e) in o.iter().enumerate() {
            let want = k as f64 * 0.25 + if k % 2 == 1 { 0.125 } else { 0.0 };
            assert!((e.q - want).abs() < 1e-9, "{k} : {}", e.q);
        }
    }

    /// Le meme ecart a chaque passe ; borne ; aucune note ne quitte le clip
    /// ni la zone qui boucle.
    #[test]
    fn human_is_always_the_same_and_stays_inside() {
        let f = Feel {
            human: 100.0,
            ..Feel::default()
        };
        let v = sixteenths();
        let (a, b) = (play(f, &v), play(f, &v));
        assert_eq!(a, b);
        assert!(a.iter().zip(&v).any(|(x, y)| (x.q - y.q).abs() > 0.02));
        assert!(
            a.iter()
                .zip(&v)
                .all(|(x, y)| (x.q - y.q).abs() <= 0.1 + 1e-9)
        );
        assert!(a.iter().all(|e| e.q >= 0.0 && e.q < 4.0));
        let mut o = v.clone();
        f.play(&mut o, None, 4.0, (1.0, 2.0));
        for (x, y) in o.iter().zip(&v) {
            let inside = |q: f64| (1.0..2.0).contains(&q);
            assert!(!inside(y.q) || inside(x.q), "{} -> {}", y.q, x.q);
        }
    }

    #[test]
    fn a_longer_gate_stops_at_the_next_note_of_the_same_pitch() {
        let v = [ev(0.0, 0.5, 60), ev(0.5, 0.5, 60), ev(0.5, 0.5, 64)];
        let o = play(
            Feel {
                gate: 200.0,
                ..Feel::default()
            },
            &v,
        );
        assert!((o[0].len - 0.5).abs() < 1e-9);
        assert!((o[1].len - 1.0).abs() < 1e-9 && (o[2].len - 1.0).abs() < 1e-9);
    }

    #[test]
    fn in_scale_brings_each_note_home() {
        let c_minor = Scale { root: 0, kind: 2 };
        let f = Feel {
            transpose: 1,
            in_scale: true,
            ..Feel::default()
        };
        let mut o: Vec<Ev> = (0..12).map(|k| ev(k as f64 * 0.25, 0.25, 60 + k)).collect();
        f.play(&mut o, Some(c_minor), 4.0, (0.0, 4.0));
        assert!(o.iter().all(|e| c_minor.contains(e.pitch)));
        assert_eq!(f.written(61), 60);
    }

    #[test]
    fn its_text_comes_back() {
        let f = Feel {
            transpose: -7,
            vel: 12,
            gate: 62.5,
            swing: 33.0,
            human: 8.0,
            chance: 80.0,
            in_scale: true,
        };
        assert_eq!(Feel::of_text(&f.to_text()), f);
        let wild = Feel::of_text("900,x,-4,NaN,1e9,50,1");
        assert_eq!(wild, wild.clean());
        assert_eq!((wild.transpose, wild.vel, wild.chance), (24, 0, 50.0));
    }

    #[test]
    fn the_envelope_goes_through_its_points() {
        let e = Adsr {
            a: 0.1,
            d: 0.4,
            s: 0.5,
            r: 0.5,
        };
        for (t, v) in [
            (0.0, 0.0),
            (0.1, 1.0),
            (0.5, 0.5),
            (1.0, 0.5),
            (1.5, 0.5),
            (2.0, 0.0),
        ] {
            assert!((e.at(t, 2.0) - v).abs() < 1e-9, "{t}: {}", e.at(t, 2.0));
        }
        // Un son plus court que sa fin : elle part du debut.
        assert!(e.at(0.05, 0.2) <= 1.0 && e.at(0.2, 0.2).abs() < 1e-9);
        // Un son qui boucle, arrete a 2 s : tenu jusque-la, puis la fin.
        for (t, v) in [(0.1, 1.0), (1.9, 0.5), (2.0, 0.5), (2.5, 0.0), (3.0, 0.0)] {
            assert!((e.stopped(t, 2.0) - v).abs() < 1e-9, "{t}");
        }
        // A mi-chemin, les courbes d'une oreille : la montee se bombe, la
        // chute et la fin plongent.
        assert!((Adsr::rise(0.5) - 0.574).abs() < 1e-3);
        assert!((Adsr::drop(0.5) - 0.25).abs() < 1e-3);
        assert!((Adsr::fall(0.5) - 0.33).abs() < 1e-3);
        // Eteinte d'usine : plein niveau jusqu'a la fin.
        assert!((Adsr::default().at(0.0, 2.0) - 1.0).abs() < 1e-9);
    }
}
