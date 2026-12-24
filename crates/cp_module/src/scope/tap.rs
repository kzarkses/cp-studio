//! Les prises de Scope dans le projet : posees au bout de la chaine des
//! pistes regardees, retirees ensuite, balayees quand un projet enregistre ou
//! une annulation en ramene une.
//!
//! - RIEN ICI N'OUVRE UN BLOC D'ANNULATION, rien n'ecrit un parametre : poser
//!   ou retirer la prise n'est pas un geste de l'utilisateur.
//! - Une prise que plus personne ne regarde est inerte tout de suite (elle
//!   n'ecrit que si on la demande). Pendant la lecture, elle ne quitte la
//!   chaine qu'a l'arret : retirer un effet refait la chaine de la piste, et
//!   peut s'entendre (la regle de `fxc_restructure`).
//! - Elle reste la derniere : un effet pose apres elle par REAPER la fait
//!   revenir au bout.

use cp_sys::fxc::Tk;
use cp_sys::fxtap::chain_watch;

use crate::App;

#[derive(Default)]
pub(super) struct Taps {
    /// Les pistes du projet courant ou nous en avons pose une.
    held: Vec<Tk>,
    /// Une prise a existe dans ce projet : une annulation peut la rendre.
    used: bool,
    /// Le compte d'etats du projet a la derniere verification, et au dernier
    /// balayage.
    state: Option<i32>,
    swept: Option<i32>,
    /// Il en reste a retirer a l'arret de la lecture.
    late: bool,
    want: Vec<Tk>,
    /// Pour l'auto-test : (posees, retirees).
    pub count: (u32, u32),
    refused: bool,
}

/// Ce qu'il faut faire de la chaine d'une piste regardee : ses prises, sa
/// longueur entiere.
#[derive(Debug, PartialEq, Eq)]
enum Fix {
    Nothing,
    Add,
    /// Oter celles-ci (de la derniere a la premiere), puis en poser une si
    /// `true`.
    Remove(Vec<usize>, bool),
}

fn fix(at: &[usize], n: usize) -> Fix {
    match at.split_last() {
        None => Fix::Add,
        // Celle du bout reste, les autres partent.
        Some((l, rest)) if l + 1 == n => {
            if rest.is_empty() {
                Fix::Nothing
            } else {
                Fix::Remove(rest.iter().rev().copied().collect(), false)
            }
        }
        Some(_) => Fix::Remove(at.iter().rev().copied().collect(), true),
    }
}

/// Oter ces prises deplace-t-il un autre effet ? (`at` : de la derniere a la
/// premiere.)
fn inside(at: &[usize], n: usize) -> bool {
    at.iter().enumerate().any(|(k, i)| i + k + 1 != n)
}

impl App {
    /// Au debut du battement, avant que nos vues lisent les chaines : un autre
    /// projet est devant. Le sien ne garde rien de nous ; celui-ci en a
    /// peut-etre (enregistre pendant qu'on regardait).
    pub(crate) fn scp_project(&mut self) {
        let id = self.r.project_id();
        if self.scp.project.as_ref() == Some(&id) {
            return;
        }
        chain_watch(true);
        let tab = id.0;
        let old = self.scp.project.replace(id);
        let mut held = std::mem::take(&mut self.scp.tap.held);
        match old {
            Some((p, _)) if p != tab => {
                if !held.is_empty() {
                    self.r.taps_clear_in(p, &held);
                }
                held.clear();
            }
            // Le meme onglet : enregistre sous un autre nom (les pistes sont
            // la), ou un projet ouvert par-dessus (elles n'y sont plus).
            _ => held.retain(|k| !self.r.taps(*k).0.is_empty()),
        }
        self.scp.tap = Taps {
            used: !held.is_empty(),
            held,
            count: self.scp.tap.count,
            ..Taps::default()
        };
        self.scp_other_project();
    }

    /// Au battement : les prises sont ou il faut, et nulle part ailleurs.
    /// `want` : les pistes regardees.
    pub(super) fn scp_taps(&mut self, want: Vec<Tk>) {
        let r = self.r;
        let state = r.state_count();
        // En pause aussi, les pistes ne se calculent plus d'avance.
        let still = r.play_state() & 5 == 0;
        let t = &mut self.scp.tap;
        let moved = t.want != want;
        let changed = t.state != Some(state) || moved;
        if moved {
            t.want.clone_from(&want);
        }
        if changed {
            for k in &want {
                self.scp_tap_keep(*k);
            }
            self.scp.tap.state = Some(r.state_count());
        }
        let t = &self.scp.tap;
        // Un glisser de fader change l'etat a chaque battement : le projet
        // entier ne se relit que deux fois par seconde.
        let due = moved
            || (t.late && still)
            || (t.swept != t.state && (t.used || t.swept.is_none()) && self.ticks % 15 == 0);
        if due {
            self.scp_tap_sweep(&want, still);
        }
    }

    /// La prise de cette piste est au bout, une seule.
    fn scp_tap_keep(&mut self, k: Tk) {
        let r = self.r;
        // Effacee : les cases le verront.
        if r.xc_track_number(k) < 0 {
            return;
        }
        let (at, n) = r.taps(k);
        let add = match fix(&at, n) {
            Fix::Nothing => return,
            Fix::Add => true,
            Fix::Remove(at, add) => {
                self.scp_untap(k, &at, n);
                add
            }
        };
        if !add {
            return;
        }
        super::install_jsfx(&r, &self.host);
        let t = &mut self.scp.tap;
        if r.tap_add(k).is_some() {
            t.used = true;
            t.count.0 += 1;
            if !t.held.contains(&k) {
                t.held.push(k);
            }
        } else if !std::mem::replace(&mut t.refused, true) {
            self.host
                .error("Scope : la prise n'a pas pu etre posee (cp_scope_tap.jsfx)");
        }
    }

    /// Retire ces prises (`at` : de la derniere a la premiere). Une prise au
    /// milieu de la chaine (une annulation, un effet pose apres elle) :
    /// l'enlever decale les effets d'apres, donc les liens de la WorkStation
    /// se recalent.
    fn scp_untap(&mut self, k: Tk, at: &[usize], n: usize) {
        let snap = inside(at, n).then(|| self.fxc_snapshot_links(k));
        for &i in at {
            self.r.xc_fx_delete(k, i);
            self.scp.tap.count.1 += 1;
        }
        if let Some(s) = snap {
            self.fxc_repair_links(k, &s);
        }
    }

    /// Les prises que plus personne ne regarde.
    fn scp_tap_sweep(&mut self, want: &[Tk], still: bool) {
        let r = self.r;
        let all = (0..r.xc_track_count())
            .filter_map(|i| r.xc_track_index(i))
            .chain(r.xc_track(cp_sys::fxb::MASTER));
        let (mut found, mut late) = (!want.is_empty(), false);
        for k in all {
            if want.contains(&k) {
                continue;
            }
            let (mut at, n) = r.taps(k);
            if at.is_empty() {
                continue;
            }
            found = true;
            if still {
                at.reverse();
                self.scp_untap(k, &at, n);
                self.scp.tap.held.retain(|h| *h != k);
            } else {
                late = true;
            }
        }
        let t = &mut self.scp.tap;
        t.late = late;
        t.used |= found;
        t.state = Some(r.state_count());
        t.swept = t.state;
        // Aucune prise n'a jamais ete la : nos comptes d'effets ne lisent plus
        // de nom pour rien.
        chain_watch(t.used);
    }

    /// Le module s'en va : rien de lui ne reste dans le projet.
    pub(super) fn scp_taps_stop(&mut self) {
        for k in std::mem::take(&mut self.scp.tap.held) {
            let (mut at, n) = self.r.taps(k);
            at.reverse();
            if !at.is_empty() {
                self.scp_untap(k, &at, n);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_prise_reste_une_et_au_bout() {
        assert_eq!(fix(&[], 0), Fix::Add);
        assert_eq!(fix(&[], 4), Fix::Add);
        assert_eq!(fix(&[4], 5), Fix::Nothing);
        // Deux prises (une piste degelee, une annulation) : celle du bout
        // reste.
        assert_eq!(fix(&[1, 3, 4], 5), Fix::Remove(vec![3, 1], false));
        // Un effet pose apres elle : elle repart au bout.
        assert_eq!(fix(&[2], 5), Fix::Remove(vec![2], true));
    }

    #[test]
    fn oter_celle_du_bout_ne_deplace_personne() {
        assert!(!inside(&[4], 5));
        assert!(!inside(&[4, 3], 5));
        assert!(inside(&[3], 5));
        assert!(inside(&[4, 1], 5));
    }
}
