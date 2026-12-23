//! ALLUMER, ETEINDRE, RETIRER UN EFFET SANS MARCHE.
//!
//! REAPER contourne un effet d'un bloc a l'autre : le son saute du traite au
//! sec, et un delai ou un filtre qui sonne claque. Chaque effet a son Wet
//! (un parametre que REAPER ajoute) : il glisse d'abord, le contournement
//! tombe quand il n'y a plus rien a entendre, puis le Wet revient. Tout se
//! fait dans le geste (24 ms) : aucun etat du milieu ne reste dans le projet
//! ni dans l'annulation (l'appelant ouvre le pas).
//!
//! Refaire toute la chaine (un preset) : la piste descend d'abord.
//!
//! Deplacer un effet ne passe pas par la : le sec du milieu (un limiteur
//! retire un instant) serait pire que le saut.

use cp_sys::fxc::Tk;
use cp_sys::reaper::Reaper;

const STEPS: usize = 8;
const STEP: std::time::Duration = std::time::Duration::from_millis(3);

/// Un Wet qu'on peut mener.
struct Way {
    fx: usize,
    p: usize,
    wet: f64,
    on: bool,
}

/// Le Wet de `fx`, s'il est libre : ni lie, ni automatise, ni deja a zero.
fn way(r: &Reaper, t: Tk, fx: usize, on: bool) -> Option<Way> {
    let n = r.xc_param_count(t, fx);
    let p = (n.saturating_sub(3)..n).find(|&k| r.xc_param_name(t, fx, k) == "Wet")?;
    let led = r.xc_cfg(t, fx, &format!("param.{p}.mod.active")).as_deref() == Some("1");
    let wet = r.xc_get(t, fx, p);
    (!led && !r.xc_has_envelope(t, fx, p) && wet > 0.0).then_some(Way { fx, p, wet, on })
}

/// La part du Wet au pas `k` (1..=STEPS) d'un effet qui s'allume.
fn part(k: usize) -> f64 {
    0.5 - 0.5 * (std::f64::consts::PI * k as f64 / STEPS as f64).cos()
}

/// Les Wet glissent ensemble ; le dernier pas a le temps d'etre joue.
fn glide(r: &Reaper, t: Tk, ways: &[Way]) {
    if ways.is_empty() {
        return;
    }
    for k in 1..=STEPS {
        for w in ways {
            let x = if w.on { part(k) } else { 1.0 - part(k) };
            r.xc_set(t, w.fx, w.p, w.wet * x);
        }
        std::thread::sleep(STEP);
    }
}

/// Une piste qui ecrit son automation garderait le glisse dans une
/// enveloppe : le geste s'y fait d'un coup.
fn quiet(r: &Reaper, t: Tk) -> bool {
    r.xc_track_value(t, "I_AUTOMODE") < 2.0
}

/// Allume ou eteint des effets d'une piste, ensemble.
pub(crate) fn switch(r: &Reaper, t: Tk, set: &[(usize, bool)]) {
    let set: Vec<(usize, bool)> = set
        .iter()
        .copied()
        .filter(|&(fx, on)| r.xc_fx_enabled(t, fx) != on)
        .collect();
    let ways: Vec<Way> = if quiet(r, t) {
        set.iter()
            .filter(|(fx, _)| !r.xc_fx_offline(t, *fx))
            .filter_map(|&(fx, on)| way(r, t, fx, on))
            .collect()
    } else {
        Vec::new()
    };
    for w in ways.iter().filter(|w| w.on) {
        r.xc_set(t, w.fx, w.p, 0.0);
    }
    for (fx, _) in set.iter().filter(|(_, on)| *on) {
        r.xc_fx_set_enabled(t, *fx, true);
    }
    glide(r, t, &ways);
    for (fx, _) in set.iter().filter(|(_, on)| !*on) {
        r.xc_fx_set_enabled(t, *fx, false);
    }
    // Le Wet tel qu'il etait, au bit pres.
    for w in &ways {
        r.xc_set(t, w.fx, w.p, w.wet);
    }
}

/// Le volume de la piste descend a zero avant qu'on lui refasse sa chaine ;
/// rend celui qu'elle avait, a remettre.
pub(crate) fn fade_out(r: &Reaper, t: Tk) -> Option<f64> {
    let vol = r.xc_track_value(t, "D_VOL");
    if !quiet(r, t) || vol <= 0.0 {
        return None;
    }
    for k in 1..=STEPS {
        r.xc_set_track_value(t, "D_VOL", vol * (1.0 - part(k)));
        std::thread::sleep(STEP);
    }
    Some(vol)
}

/// Retire un effet : le son est deja le sec quand il part. Faux si REAPER
/// l'a garde (son Wet lui est rendu).
pub(crate) fn delete(r: &Reaper, t: Tk, fx: usize) -> bool {
    let heard = quiet(r, t) && r.xc_fx_enabled(t, fx) && !r.xc_fx_offline(t, fx);
    let ways: Vec<Way> = heard
        .then(|| way(r, t, fx, false))
        .flatten()
        .into_iter()
        .collect();
    glide(r, t, &ways);
    let n = r.xc_fx_count(t);
    let gone = r.xc_fx_delete(t, fx) && r.xc_fx_count(t) < n;
    if !gone {
        for w in &ways {
            r.xc_set(t, w.fx, w.p, w.wet);
        }
    }
    gone
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_glide_ends_exactly_and_never_steps_hard() {
        assert_eq!(part(STEPS), 1.0);
        let mut last = 0.0;
        for k in 1..=STEPS {
            assert!(part(k) - last > 0.0 && part(k) - last < 0.2, "{k}");
            last = part(k);
        }
    }
}
