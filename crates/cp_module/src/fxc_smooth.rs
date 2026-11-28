//! Les sources a l'ecran, lissees entre deux blocs audio.
//!
//! Une sortie de JSFX (un LFO, une enveloppe, une macro menee) ne change
//! qu'a la fin d'un bloc audio : avec un grand tampon de carte son (1024
//! echantillons a 48 kHz, 47 blocs par seconde), le point avancait par
//! a-coups meme a 120 images par seconde. Chaque valeur montree glisse vers
//! la derniere lue en une periode de bloc. Le bloc lu se joue un bloc plus
//! tard : le point montre ce qu'on entend. Un saut (la dent de scie qui
//! retombe, un carre, un echantillonne-bloque, une phase recalee) reste un
//! saut.

use std::collections::HashMap;
use std::time::Instant;

/// La cle de la phase d'une case de banque (les sources ont leurs numeros :
/// 1..8, 101..108, 201.., -1, -2).
pub(crate) const PHASE_KEY: i32 = 10_000;

#[derive(Default)]
pub(crate) struct Smooth {
    lanes: HashMap<i32, Lane>,
    t0: Option<Instant>,
}

struct Lane {
    /// La valeur montree au dernier bloc arrive, et celle de ce bloc.
    from: f64,
    to: f64,
    /// L'arrivee du dernier bloc (s).
    at: f64,
    /// La periode des blocs, mesuree (s).
    period: f64,
    /// Le pas du dernier bloc.
    last_d: f64,
}

/// L'ecart de `a` a `b` sur un cercle de tour 1 (une phase), dans [-1/2, 1/2].
fn wrap_d(a: f64, b: f64) -> f64 {
    let d = b - a;
    d - d.round()
}

impl Smooth {
    /// L'instant courant (s), sur une horloge propre.
    pub(crate) fn now(&mut self) -> f64 {
        self.t0
            .get_or_insert_with(Instant::now)
            .elapsed()
            .as_secs_f64()
    }

    /// La valeur a montrer pour `key` a l'instant `now`, `raw` venant d'etre
    /// lue (la meme valeur relue : rien de neuf). `wrap` : une phase.
    pub(crate) fn feed(&mut self, key: i32, raw: f64, now: f64, wrap: bool) -> f64 {
        let e = self.lanes.entry(key).or_insert(Lane {
            from: raw,
            to: raw,
            at: now,
            period: 0.02,
            last_d: 0.0,
        });
        let f = ((now - e.at) / e.period).clamp(0.0, 1.0);
        let shown = if wrap {
            (e.from + wrap_d(e.from, e.to) * f).rem_euclid(1.0)
        } else {
            e.from + (e.to - e.from) * f
        };
        if raw == e.to || !raw.is_finite() {
            return shown;
        }
        let dt = now - e.at;
        let d = if wrap { wrap_d(e.to, raw) } else { raw - e.to };
        // Les blocs arrivent a intervalles reguliers ; une image peut en
        // manquer un (deux periodes), la moyenne s'en remet.
        if (0.002..0.1).contains(&dt) {
            e.period = (0.7 * e.period + 0.3 * dt).clamp(0.004, 0.06);
        }
        // Un saut : un pas bien plus grand que le precedent, ou une valeur
        // qui reprend apres un arret.
        let jump = dt >= 0.1 || (d.abs() > 0.25 && d.abs() > 3.0 * e.last_d.abs());
        e.last_d = d;
        e.from = if jump { raw } else { shown };
        e.to = raw;
        e.at = now;
        e.from
    }

    /// Tout oublier (une autre piste).
    pub(crate) fn clear(&mut self) {
        self.lanes.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un LFO sinus lu par blocs de 21 ms (1024 echantillons a 48 kHz),
    /// montre a 120 images par seconde : la valeur montree avance a chaque
    /// image, sans palier, et suit le signal a un bloc pres.
    #[test]
    fn un_lfo_lu_par_gros_blocs_avance_a_chaque_image() {
        let mut s = Smooth::default();
        let block = 1024.0 / 48_000.0;
        let lfo = |t: f64| 0.5 + 0.5 * (std::f64::consts::TAU * 0.5 * t).sin();
        let mut last_shown = None;
        let mut flat = 0;
        let mut worst: f64 = 0.0;
        for i in 0..240 {
            let now = i as f64 / 120.0;
            // La sortie du JSFX : la valeur du dernier bloc fini.
            let blk = (now / block).floor() * block;
            let shown = s.feed(1, lfo(blk), now, false);
            if i > 20 {
                if last_shown == Some(shown) {
                    flat += 1;
                }
                worst = worst.max((shown - lfo(now - block)).abs());
            }
            last_shown = Some(shown);
        }
        assert_eq!(flat, 0, "des images sans mouvement");
        // A 0,5 Hz, un bloc vaut 0,034 de course : l'ecart reste de cet ordre.
        assert!(worst < 0.04, "{worst}");
    }

    #[test]
    fn la_dent_de_scie_qui_retombe_saute() {
        let mut s = Smooth::default();
        let mut v = 0.0;
        let mut now = 0.0;
        for _ in 0..40 {
            v += 0.02;
            now += 0.01;
            s.feed(3, v, now, false);
        }
        // Retombee : montree tout de suite, pas un balayage a l'envers.
        now += 0.01;
        assert_eq!(s.feed(3, 0.0, now, false), 0.0);
    }

    #[test]
    fn une_phase_passe_par_le_tour() {
        let mut s = Smooth::default();
        s.feed(PHASE_KEY, 0.9, 0.0, true);
        s.feed(PHASE_KEY, 0.98, 0.01, true);
        s.feed(PHASE_KEY, 0.06, 0.02, true);
        // A mi-chemin de 0,98 a 0,06 : 0,02, pas 0,52.
        let mid = s.feed(PHASE_KEY, 0.06, 0.025, true);
        assert!(!(0.1..0.9).contains(&mid), "{mid}");
    }
}
