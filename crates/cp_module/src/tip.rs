//! L'infobulle de nos vues, dans le style des popovers : une image posee sur
//! l'ecran (`cp_sys::overlay`, que la souris traverse et que Windows ne
//! rappelle jamais), plus le controle de Windows (sa boite jaune ou grise,
//! sa police a lui).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use cp_gfx::text::TextCache;
use cp_gfx::{Canvas, Color, Scratch, Surface};
use cp_sys::overlay::Overlay;
use cp_sys::ui;
use cp_sys::win::Hwnd;
use cp_ui::Theme;

/// Une infobulle posee : son image, la vue qui la montre, et son muet
/// (partage avec elle).
type Live = (Hwnd, Hwnd, Arc<AtomicBool>);

thread_local! {
    /// Les images d'infobulle posees (pour les cacher toutes quand REAPER
    /// passe derriere une autre application : elles sont au-dessus de tout).
    static LIVE: std::cell::RefCell<Vec<Live>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Cache toutes les infobulles (REAPER n'est plus au premier plan).
pub(crate) fn hide_all() {
    LIVE.with(|l| {
        for (h, _, _) in l.borrow().iter() {
            cp_sys::overlay::hide_window(*h);
        }
    });
}

/// La police des infobulles, a chaque battement : un clic (ou qu'il soit)
/// ou une souris qui n'est plus sur leur vue les cache, et elles restent
/// muettes jusqu'a ce que la vue change de cible (son `hide`). Avant, une
/// bulle restait affichee sous le menu que son bouton venait d'ouvrir.
pub(crate) fn police(click: bool, under: Hwnd) {
    LIVE.with(|l| {
        for (h, owner, muted) in l.borrow().iter() {
            if (click || !ui::is_within(*owner, under)) && !muted.load(Relaxed) {
                cp_sys::overlay::hide_window(*h);
                muted.store(true, Relaxed);
            }
        }
    });
}

pub(crate) struct Tip {
    owner: Hwnd,
    ov: Option<Overlay>,
    surf: Surface,
    /// Ce qui est a l'ecran (le meme texte au meme endroit ne se repeint
    /// pas).
    shown: Option<(String, i32, i32)>,
    /// Cachee par la police (un clic, la souris partie) : plus rien ne se
    /// montre avant que la vue change de cible.
    muted: Arc<AtomicBool>,
}

impl Tip {
    /// Une infobulle pour la vue `owner` (rien n'est cree avant la premiere
    /// pose).
    pub fn new(owner: Hwnd) -> Option<Tip> {
        Some(Tip {
            owner,
            ov: None,
            surf: Surface::new(0, 0),
            shown: None,
            muted: Arc::new(AtomicBool::new(false)),
        })
    }

    /// Montre `s` (une ligne par saut de ligne), son coin haut-gauche au
    /// point d'ecran (`sx`, `sy`) ; elle reste dans l'ecran (au-dessus du
    /// point si elle deborde en bas).
    pub fn show(
        &mut self,
        s: &str,
        sx: i32,
        sy: i32,
        th: &Theme,
        text: &mut TextCache,
        scratch: &mut Scratch,
    ) {
        // Une autre application devant : rien (l'image passerait devant
        // elle).
        if s.trim().is_empty() || !ui::foreground_is_ours() {
            self.hide();
            return;
        }
        if self.muted.load(Relaxed) {
            return;
        }
        if self
            .shown
            .as_ref()
            .is_some_and(|(t, x, y)| t == s && *x == sx && *y == sy)
            && self.ov.as_ref().is_some_and(|o| o.is_shown())
        {
            return;
        }
        let (w, h) = cp_ui::pop::tip_size(th, text, s);
        let m = th.s(12.0).ceil();
        let (iw, ih) = ((w + 2.0 * m) as i32, (h + 2.0 * m) as i32);
        self.surf.resize(iw, ih);
        {
            let mut cv = Canvas::new(&mut self.surf, scratch);
            cv.clear(Color::TRANSPARENT);
            cp_ui::pop::draw_tip(&mut cv, th, text, s, m, m);
        }
        // Dans la zone de travail de l'ecran du point.
        let (ax, ay, aw, ah) = ui::work_area(sx, sy);
        let mut x = sx;
        let mut y = sy;
        if x + w as i32 > ax + aw {
            x = (ax + aw - w as i32).max(ax);
        }
        if y + h as i32 > ay + ah {
            y = (sy - h as i32 - (28.0 * th.scale) as i32).max(ay);
        }
        if self.ov.is_none() {
            self.ov = Overlay::new(self.owner);
            if let Some(o) = &self.ov {
                let h = o.hwnd();
                let m = self.muted.clone();
                LIVE.with(|l| l.borrow_mut().push((h, self.owner, m)));
            }
        }
        if let Some(ov) = &mut self.ov {
            if ov.show(x - m as i32, y - m as i32, iw, ih, &self.surf.px) {
                self.shown = Some((s.to_string(), sx, sy));
            }
        }
    }

    /// La vue change de cible : la bulle se cache, la suivante pourra se
    /// montrer.
    pub fn hide(&mut self) {
        if let Some(ov) = &mut self.ov {
            ov.hide();
        }
        self.shown = None;
        self.muted.store(false, Relaxed);
    }

    pub fn is_shown(&self) -> bool {
        self.ov.as_ref().is_some_and(|o| o.is_shown())
    }
}

impl Drop for Tip {
    fn drop(&mut self) {
        if let Some(o) = &self.ov {
            let h = o.hwnd();
            LIVE.with(|l| l.borrow_mut().retain(|x| x.0 != h));
        }
    }
}
