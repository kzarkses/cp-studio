//! LES TOUCHES DE MODIFICATION, vues de la souris.
//!
//! La meme grammaire vaut dans toutes les vues (Maj fin, Ctrl copie, Alt
//! supprime) : encore faut-il que la touche arrive juste, et qu'elle ne
//! fasse rien d'autre au passage.
//!
//! - AltGr : Windows l'annonce Ctrl + Alt. Pour la souris c'est Alt, tout
//!   court ; pour le clavier rien ne change (AltGr ecrit des caracteres).
//!   L'editeur, Guitar Tab et la Session, ou Ctrl + Alt a un sens a lui
//!   (celui de REAPER : une ligne de notes, cette piste seule), le gardent.
//! - Alt relache seul ouvre la barre de menus : Windows ne sait pas que
//!   nous avons pris le clic ou la molette entre les deux. Le relachement
//!   qui suit un geste est donc a nous.

use cp_abi::WM_CP_ACCEL;
use cp_sys::module::key_event;
use cp_sys::win::WinMsg;
use cp_ui::Mods;

use crate::msg;

const VK_ALT: usize = 0x12;
/// `lp` d'une touche : elle etait deja enfoncee (la repetition).
const REPEAT: isize = 1 << 30;

/// Les touches de modification d'un message : telles quelles pour une
/// touche, celles de la main pour tout le reste.
pub(crate) fn mods_of(m: &WinMsg) -> Mods {
    if is_key(m.msg) {
        crate::mods()
    } else {
        crate::hand_mods()
    }
}

/// Celles d'une vue qui reprend les gestes Ctrl + Alt de REAPER : seule la
/// molette n'en a pas.
pub(crate) fn reaper_mods_of(m: &WinMsg) -> Mods {
    if matches!(m.msg, msg::MOUSEWHEEL | msg::MOUSEHWHEEL) {
        crate::hand_mods()
    } else {
        crate::mods()
    }
}

fn is_key(m: u32) -> bool {
    m == WM_CP_ACCEL || (msg::KEYDOWN..=msg::SYSCHAR).contains(&m)
}

/// Alt a servi a un geste : son relachement n'ouvrira pas les menus.
#[derive(Default)]
pub(crate) struct AltKey {
    used: bool,
}

impl AltKey {
    /// Un message d'une de nos vues, avant elle. `Some` : la reponse, la vue
    /// ne le voit pas.
    pub(crate) fn see(&mut self, m: &WinMsg) -> Option<isize> {
        if let Some(k) = key_event(m) {
            // Le crochet : 1 = mangee.
            return self.key(k.message, k.wp, k.lp).then_some(1);
        }
        match m.msg {
            msg::LBUTTONDOWN..=msg::MOUSEHWHEEL => {
                let gesture = !matches!(m.msg, msg::LBUTTONUP | msg::RBUTTONUP | msg::MBUTTONUP);
                self.used |= gesture && crate::hand_mods().alt;
                None
            }
            _ => self.key(m.msg, m.wp, m.lp).then_some(0),
        }
    }

    /// Une touche ; `true` : elle est a nous.
    fn key(&mut self, message: u32, vk: usize, lp: isize) -> bool {
        if vk != VK_ALT {
            return false;
        }
        match message {
            // Un nouvel appui : le geste d'avant a fini ailleurs.
            msg::KEYDOWN | msg::SYSKEYDOWN if lp & REPEAT == 0 => {
                self.used = false;
                false
            }
            msg::KEYUP | msg::SYSKEYUP => std::mem::take(&mut self.used),
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alt_apres_un_geste_n_ouvre_pas_les_menus() {
        let mut a = AltKey::default();
        // Alt seul : a REAPER, comme toujours.
        assert!(!a.key(msg::SYSKEYDOWN, VK_ALT, 0));
        assert!(!a.key(msg::SYSKEYUP, VK_ALT, 0));
        // Un clic entre les deux : le relachement est a nous, une fois ; la
        // repetition de la touche n'y change rien.
        assert!(!a.key(msg::SYSKEYDOWN, VK_ALT, 0));
        a.used = true;
        assert!(!a.key(msg::SYSKEYDOWN, VK_ALT, REPEAT));
        assert!(!a.key(msg::SYSKEYUP, 0x41, 0));
        assert!(a.key(msg::SYSKEYUP, VK_ALT, 0));
        assert!(!a.key(msg::SYSKEYUP, VK_ALT, 0));
        // Relache ailleurs : l'appui suivant repart de zero.
        a.used = true;
        assert!(!a.key(msg::SYSKEYDOWN, VK_ALT, 0));
        assert!(!a.key(msg::SYSKEYUP, VK_ALT, 0));
    }

    #[test]
    fn altgr_n_est_alt_que_pour_la_souris() {
        assert!(is_key(WM_CP_ACCEL) && is_key(msg::SYSCHAR) && is_key(msg::KEYDOWN));
        assert!(!is_key(msg::LBUTTONDOWN) && !is_key(msg::MOUSEWHEEL));
        assert!(!is_key(msg::SETCURSOR));
    }
}
