//! Une case audio ecrite dans l'arrangement : les items qu'il faut, avec ce
//! que REAPER sait en porter. Pur : le module pose, ici on compte.
//!
//! Ce qui ne passe pas dans un item : la chute de l'enveloppe (l'attaque et
//! le relachement deviennent des fondus, la tenue un volume) et le fondu du
//! point de boucle.

use crate::clip::{Audio, TempoMode};
use crate::session::Played;

/// Un item a poser.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    /// Sa place et sa fin, en noires depuis le depart du clip.
    pub q0: f64,
    pub q1: f64,
    /// Sa longueur la plus grande, en secondes (la matiere s'arrete la).
    pub max_s: f64,
    /// Ou il commence dans le fichier (dans le fichier RETOURNE si
    /// `reverse`), en secondes.
    pub offs: f64,
    pub rate: f64,
    /// Demi-tons, et si la vitesse laisse la hauteur en place.
    pub pitch: f64,
    pub keep_pitch: bool,
    pub vol: f64,
    pub pan: f64,
    pub reverse: bool,
    /// Secondes.
    pub fade_in: f64,
    pub fade_out: f64,
}

/// Les items d'une case audio jouee. `total` : la longueur du fichier (s) ;
/// `secs` : les secondes entre deux noires comptees du depart (la carte de
/// tempo du projet).
pub fn pieces(p: &Played, a: &Audio, total: f64, secs: impl Fn(f64, f64) -> f64) -> Vec<Piece> {
    let (Some((s0, s1, sr, rate, looped)), Some(end)) = (p.audio, p.end_b) else {
        return Vec::new();
    };
    let dur = end - p.start_b;
    let (sr, rate) = (sr.max(1.0), rate.max(1e-6));
    let (r0, r1) = (s0 as f64 / sr, s1 as f64 / sr);
    let region = (r1 - r0) / rate;
    let pass_s = secs(0.0, p.len).max(1e-6);
    // Une boucle tourne sur SA region ; un one-shot repart a chaque passe.
    let step = if looped && (region - pass_s).abs() > 5e-4 {
        region / pass_s * p.len
    } else {
        p.len
    }
    .max(1e-3);
    let env = a.env.unwrap_or(cp_roll::feel::Adsr {
        a: 0.0,
        d: 0.0,
        s: 1.0,
        r: 0.0,
    });
    // Une enveloppe qui s'eteint (tenue a zero) est un fondu de sortie.
    let dying = env.s < 0.05;
    let vol = if dying { a.gain } else { a.gain * env.s };
    let f_in = if a.fade_in > 0.0 { a.fade_in } else { env.a };
    let f_out = if a.fade_out > 0.0 { a.fade_out } else { env.r };
    let one = |q0: f64, q1: f64, into: f64, first: bool, last: bool| {
        let left = region - into;
        let mut max_s = left;
        let mut fade_out = if last || !looped { f_out } else { 0.0 };
        let on = first || !looped;
        if dying && on {
            max_s = left.min((env.a + env.d).max(0.005));
            fade_out = env.d;
        }
        Piece {
            q0,
            q1,
            max_s,
            // Retourne, le fichier commence par sa fin.
            offs: if a.reverse { total - r1 } else { r0 } + into * rate,
            rate,
            pitch: a.pitch,
            keep_pitch: a.tempo == TempoMode::Stretch,
            vol,
            pan: a.pan,
            reverse: a.reverse,
            fade_in: if on && into <= 1e-6 { f_in } else { 0.0 },
            fade_out,
        }
    };
    let mut v = Vec::new();
    // Pris en cours de passe (Arrange Rec lance pendant qu'il jouait, un
    // verrou de phase) : le premier morceau part de la ou en etait la
    // matiere.
    let mut k = -(p.from.max(0.0).rem_euclid(p.len.max(1e-6)));
    let mut guard = 0;
    while k < dur - 1e-6 && guard < 20_000 {
        guard += 1;
        let q1 = (k + step).min(dur);
        if q1 > 1e-6 {
            let q0 = k.max(0.0);
            let into = if k < -1e-9 { secs(k, 0.0) } else { 0.0 };
            // (Un one-shot fini avant ce morceau : rien.)
            if into < region - 1e-4 && !(dying && looped && !v.is_empty()) {
                v.push(one(q0, q1, into, v.is_empty(), q1 >= dur - 1e-6));
            }
        }
        k += step;
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clip::{Clip, Kind};
    use cp_roll::feel::Adsr;

    /// 120 BPM : une demi-seconde par noire.
    fn secs(a: f64, b: f64) -> f64 {
        (b - a) * 0.5
    }

    fn played(f: impl FnOnce(&mut Audio), from: f64, dur: f64, looped: bool) -> (Played, Audio) {
        let mut c = Clip::audio(1, "C:/x/a.wav");
        if let Kind::Audio(a) = &mut c.kind {
            a.looped = looped;
            f(a);
        }
        let Kind::Audio(a) = c.kind.clone() else {
            panic!()
        };
        // La region : 1 s a 3 s d'un fichier de 10 s, une mesure a 120.
        let p = Played {
            track: "T".into(),
            clip: c,
            from,
            span: (0.0, 4.0),
            len: 4.0,
            start_b: 16.0,
            end_b: Some(16.0 + dur),
            audio: Some((48000, 144000, 48000.0, 1.0, looped)),
        };
        (p, a)
    }

    #[test]
    fn une_boucle_fait_un_item_par_tour_et_ses_fondus_aux_bouts() {
        let (p, a) = played(
            |a| {
                (a.gain, a.pan, a.pitch) = (0.5, -0.25, 3.0);
                (a.fade_in, a.fade_out) = (0.1, 0.2);
                a.tempo = TempoMode::Stretch;
            },
            0.0,
            10.0,
            true,
        );
        let v = pieces(&p, &a, 10.0, secs);
        assert_eq!(v.len(), 3);
        let at: Vec<(f64, f64)> = v.iter().map(|x| (x.q0, x.q1)).collect();
        assert_eq!(at, vec![(0.0, 4.0), (4.0, 8.0), (8.0, 10.0)]);
        assert!(v.iter().all(|x| x.offs == 1.0 && x.keep_pitch));
        assert!(
            v.iter()
                .all(|x| (x.vol, x.pan, x.pitch) == (0.5, -0.25, 3.0))
        );
        let f: Vec<(f64, f64)> = v.iter().map(|x| (x.fade_in, x.fade_out)).collect();
        assert_eq!(f, vec![(0.1, 0.0), (0.0, 0.0), (0.0, 0.2)]);
    }

    #[test]
    fn un_one_shot_a_ses_fondus_a_chaque_passe() {
        let (p, a) = played(|a| a.fade_out = 0.2, 0.0, 8.0, false);
        let v = pieces(&p, &a, 10.0, secs);
        assert_eq!(v.len(), 2);
        assert!(v.iter().all(|x| x.fade_out == 0.2 && x.max_s == 2.0));
    }

    #[test]
    fn pris_en_route_il_part_de_la_ou_il_en_etait() {
        let (p, a) = played(|a| a.fade_in = 0.1, 1.0, 4.0, true);
        let v = pieces(&p, &a, 10.0, secs);
        assert_eq!(v.len(), 2);
        assert_eq!((v[0].q0, v[0].q1, v[0].offs), (0.0, 3.0, 1.5));
        // Son depart est deja passe : pas de fondu d'entree.
        assert_eq!((v[0].fade_in, v[1].fade_in), (0.0, 0.0));
        assert_eq!((v[1].q0, v[1].q1, v[1].offs), (3.0, 4.0, 1.0));
    }

    #[test]
    fn a_l_envers_l_item_lit_le_fichier_retourne() {
        // La region 1..3 s d'un fichier de 10 s est, retournee, a 7..9 s.
        let (p, a) = played(|a| a.reverse = true, 0.0, 4.0, true);
        let v = pieces(&p, &a, 10.0, secs);
        assert_eq!((v[0].offs, v[0].reverse), (7.0, true));
    }

    #[test]
    fn une_region_plus_courte_que_sa_passe_tourne_dedans() {
        let (mut p, a) = played(|_| {}, 0.0, 4.0, true);
        p.audio = Some((48000, 48000 + 36000, 48000.0, 1.0, true));
        let v = pieces(&p, &a, 10.0, secs);
        let at: Vec<f64> = v.iter().map(|x| x.q0).collect();
        assert_eq!(at, vec![0.0, 1.5, 3.0]);
    }

    #[test]
    fn l_enveloppe_devient_fondus_et_volume() {
        let env = |a, d, s, r| Some(Adsr { a, d, s, r });
        let (p, a) = played(|x| x.env = env(0.1, 0.3, 0.5, 0.4), 0.0, 4.0, true);
        let v = pieces(&p, &a, 10.0, secs);
        assert_eq!((v[0].vol, v[0].fade_in, v[0].fade_out), (0.5, 0.1, 0.4));
        // Une percussion (tenue a zero) : un fondu, pas un item muet.
        let (p, a) = played(|x| x.env = env(0.0, 0.3, 0.0, 0.0), 0.0, 4.0, false);
        let v = pieces(&p, &a, 10.0, secs);
        assert_eq!((v[0].vol, v[0].max_s, v[0].fade_out), (1.0, 0.3, 0.3));
    }
}
