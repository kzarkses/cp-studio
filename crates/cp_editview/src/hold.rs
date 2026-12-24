//! LE ZOOM SUIT LA TAILLE DE LA FENETRE : les memes rangs et les memes noires
//! a l'ecran, plus grands dans un docker plus grand.
//!
//! La vue garde ce qu'elle MONTRE (combien de rangs, le premier, combien de
//! noires, la premiere) en nombres reels ; une autre taille en deduit la
//! hauteur des rangs, le zoom et le defilement. Tout part toujours de cette
//! reference, jamais de la taille d'avant : une rafale de tailles ne derive
//! pas, un aller-retour rend l'etat de depart exact, et une borne touchee
//! s'oublie en revenant.
//!
//! La reference ne change que quand on zoome ou defile (la molette, un
//! ascenseur, un cadrage, la page qui tourne) : on le voit aux champs de la
//! camera, qui ne sont plus tels que la taille les a laisses.

use crate::{Ed, ROW_MAX, ROW_MIN, ZOOM_MAX, ZOOM_MIN};

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Hold {
    /// Les rangs montres, et celui du haut.
    rows: f64,
    top: f64,
    /// Les noires montrees, et celle de gauche.
    pub qn: f64,
    left: f64,
    /// Une borne de hauteur montre plus ou moins de rangs que voulu : de
    /// combien le haut s'ecarte (le milieu reste au milieu).
    over: f64,
    /// La taille pour laquelle les champs de la camera valent (0 : jamais
    /// dessinee).
    gh: f32,
    sw: f32,
    scale: f32,
    /// Ces champs, tels qu'on les a laisses.
    row_h: f32,
    vscroll: f32,
    zoom: f32,
    scroll: f64,
}

impl Ed {
    /// Ce que quelqu'un a change a la camera devient la reference.
    pub(crate) fn hold_note(&mut self) {
        let h = &mut self.hold;
        if h.gh <= 0.0 {
            return;
        }
        let rh = (self.row_h * h.scale) as f64;
        if self.row_h != h.row_h {
            h.rows = self.lay.gh as f64 / rh;
            h.over = 0.0;
            h.top = self.vscroll as f64 / rh;
        } else if self.vscroll != h.vscroll {
            h.top = self.vscroll as f64 / rh - h.over;
        }
        if self.zoom != h.zoom {
            h.qn = self.lay.sw as f64 / (self.zoom * h.scale) as f64;
        }
        if self.scroll != h.scroll {
            h.left = self.scroll;
        }
        self.hold_seen();
    }

    /// Les champs de la camera, tels qu'ils sont : rien n'a ete change.
    pub(crate) fn hold_seen(&mut self) {
        let h = &mut self.hold;
        h.row_h = self.row_h;
        h.vscroll = self.vscroll;
        h.zoom = self.zoom;
        h.scroll = self.scroll;
    }

    /// La zone des notes va mesurer `sw` x `gh` : la camera qui y montre la
    /// meme chose. Rend vrai si la taille a change. Jamais pendant un geste
    /// (la note glissee reste sous la souris) : a son lacher.
    pub(crate) fn hold_size(&mut self, sw: f32, gh: f32, s: f32) -> bool {
        let first = self.hold.gh <= 0.0;
        self.hold_note();
        let h = self.hold;
        if !first && (self.frozen() || (h.sw, h.gh, h.scale) == (sw, gh, s)) {
            return false;
        }
        (self.hold.sw, self.hold.gh, self.hold.scale) = (sw, gh, s);
        let (w, k) = (sw as f64, s.max(0.5) as f64);
        if h.qn > 0.0 {
            // (La premiere image : un cadrage demande avant de connaitre la
            // largeur.)
            self.zoom = ((w / h.qn / k) as f32).clamp(ZOOM_MIN, ZOOM_MAX);
        }
        if first {
            return false;
        }
        self.scroll = h.left;
        if h.rows > 0.0 {
            let g = gh as f64;
            let want = g / h.rows;
            let rh = want.clamp(ROW_MIN as f64 * k, ROW_MAX as f64 * k);
            let over = if rh == want {
                0.0
            } else {
                (h.rows - g / rh) * 0.5
            };
            self.hold.over = over;
            self.row_h = (rh / k) as f32;
            self.vscroll = ((h.top + over) * rh) as f32;
        }
        true
    }
}
