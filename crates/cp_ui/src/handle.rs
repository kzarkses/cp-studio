//! Les onglets d'une vue ancree, a la REAPER : le nom des vues du docker
//! dans de petits onglets poses sur le coin du bas de la vue, la ou REAPER
//! met les onglets de ses dockers. Un clic sur un autre onglet montre cette
//! vue ; on tire l'onglet de la vue pour la deplacer d'un docker a l'autre
//! (le module dessine les zones de depot et la deplace). Ils ne prennent pas
//! de place : dessines par-dessus le pied de la vue (la ligne d'etat
//! s'ecarte d'eux).
//!
//! Chaque onglet a sa croix, au bout : elle ferme SA vue (Cedric,
//! 2026-12-21 : la bande de REAPER cachee, rien ne fermait une vue ancree ;
//! CP Transport la rouvre). Toujours sur l'onglet de la vue montree, sur
//! les autres au survol, comme dans la plupart des applications. Le bouton
//! du milieu sur un onglet le ferme aussi. Les deux se font au LACHER sur la
//! meme cible (un appui qui s'en va n'a rien ferme) ; le glisser ne part
//! que du corps de l'onglet.
//!
//! Ils se posent dans le coin LOIN du bord qui redimensionne le docker : en
//! bas a gauche, en bas a droite dans un docker de droite (Cedric,
//! 2026-11-24 : un lisere au bord haut touchait le bord qui redimensionne le
//! docker du bas). Le module en decide : une vue seule dans son docker, ou
//! un docker qui ne tient que des vues CP (REAPER y cache alors sa bande
//! d'onglets, que les notres remplacent).
//!
//! Chaque vue les dessine APRES son contenu (ils passent par-dessus) et les
//! teste AVANT lui (ils l'emportent sur ce qu'ils couvrent, le bouton du
//! milieu compris : la main qui fait defiler ne part pas d'un onglet).

use cp_gfx::Canvas;
use cp_gfx::text::{Align, Font, TextCache};

use crate::{Button, Theme};

/// Un rectangle : (x, y, largeur, hauteur).
pub type R4 = (f32, f32, f32, f32);

/// Le coin des onglets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Corner {
    #[default]
    BottomLeft,
    /// Dans un docker de droite (son bord gauche redimensionne).
    BottomRight,
}

/// La hauteur d'un onglet (px a 96 DPI).
pub const TAB_H: f32 = 20.0;

/// La cible de la croix : un carre de 16 px (a 96 DPI), au bout de
/// l'onglet.
pub const CLOSE_HIT: f32 = 16.0;

/// L'air entre la croix et le bord droit de l'onglet (px a 96 DPI).
const CLOSE_PAD: f32 = 2.0;

/// Un glisser commence sur l'onglet au-dela de ce pas (px a 96 DPI) : un
/// simple clic ne deplace rien.
pub const HANDLE_DRAG_PX: f32 = 4.0;

/// La largeur d'un onglet nomme `name` (une estimation du nom : la vue la
/// connait avant de dessiner, et le test de la souris aussi) ; la place de
/// la croix y est toujours (le nom ne bouge pas quand elle parait).
pub fn tab_w(name: &str, scale: f32) -> f32 {
    ((16.0 + CLOSE_HIT + CLOSE_PAD + 6.4 * name.chars().count() as f32) * scale).round()
}

/// La cible de la croix dans l'onglet `tab`, a l'echelle `s`.
pub fn close_rect(tab: R4, s: f32) -> R4 {
    let (x, y, w, h) = tab;
    let c = (CLOSE_HIT * s).round().min(h);
    let pad = (CLOSE_PAD * s).round();
    (x + w - pad - c, y + ((h - c) * 0.5).round(), c, c)
}

fn inside(r: R4, x: f32, y: f32) -> bool {
    x >= r.0 && x < r.0 + r.2 && y >= r.1 && y < r.1 + r.3
}

/// La croix d'un onglet, telle qu'elle se dessine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cross {
    /// Absente (un autre onglet, pas survole).
    Hidden,
    /// Estompee (l'onglet de la vue montree, ou un onglet survole).
    Rest,
    /// La souris est dessus.
    Hot,
    /// Appuyee, la souris toujours dessus : la vue se ferme au lacher.
    Pressed,
}

/// Les onglets du docker d'une vue, tels que le module les lui donne.
#[derive(Clone, Debug, PartialEq)]
pub struct DockTabs {
    /// Montres (le module en decide).
    pub shown: bool,
    pub corner: Corner,
    /// Les vues du docker, dans l'ordre des onglets.
    pub names: Vec<String>,
    /// L'onglet de CETTE vue.
    pub active: usize,
    /// L'onglet sous la souris.
    pub hot: Option<usize>,
    /// La souris est sur la croix de l'onglet survole.
    pub hot_close: bool,
    /// Une fermeture armee : l'onglet, et le bouton qui l'a armee (le gauche
    /// sur la croix, celui du milieu sur l'onglet entier). Elle se fait si
    /// ce bouton se leve sur la meme cible (`release`).
    pub armed: Option<(usize, Button)>,
}

/// Ce qu'un appui sur les onglets demande.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    /// Un autre onglet : montrer sa vue.
    Switch(usize),
    /// L'onglet de cette vue : un glisser peut commencer.
    Grab,
    /// La croix d'un onglet (ou le bouton du milieu sur lui) : sa fermeture
    /// est armee, elle se fera au lacher (`release`).
    Close(usize),
}

impl DockTabs {
    /// Les onglets d'une vue nommee `name`, seule (caches).
    pub fn new(name: &str) -> DockTabs {
        DockTabs {
            shown: false,
            corner: Corner::BottomLeft,
            names: vec![name.to_string()],
            active: 0,
            hot: None,
            hot_close: false,
            armed: None,
        }
    }

    /// Chaque onglet, dans une vue de taille `w` x `h` a l'echelle `s`.
    pub fn rects(&self, w: f32, h: f32, s: f32) -> Vec<R4> {
        let th = (TAB_H * s).round();
        let m = (4.0 * s).round();
        let gap = (2.0 * s).round();
        let ws: Vec<f32> = self.names.iter().map(|n| tab_w(n, s)).collect();
        let total = ws.iter().sum::<f32>() + gap * ws.len().saturating_sub(1) as f32;
        let mut x = match self.corner {
            Corner::BottomLeft => m,
            Corner::BottomRight => (w - m - total).max(0.0),
        };
        let y = (h - th).max(0.0);
        ws.iter()
            .map(|&tw| {
                let r = (x, y, tw, th);
                x += tw + gap;
                r
            })
            .collect()
    }

    /// Le rectangle de la rangee entiere.
    pub fn bounds(&self, w: f32, h: f32, s: f32) -> R4 {
        let rs = self.rects(w, h, s);
        match (rs.first(), rs.last()) {
            (Some(a), Some(b)) => (a.0, a.1, b.0 + b.2 - a.0, a.3),
            _ => (0.0, h, 0.0, 0.0),
        }
    }

    /// L'onglet sous le point (montres seulement).
    pub fn at(&self, w: f32, h: f32, s: f32, x: f32, y: f32) -> Option<usize> {
        if !self.shown {
            return None;
        }
        self.rects(w, h, s).iter().position(|r| inside(*r, x, y))
    }

    /// L'onglet dont la croix est sous le point. Sa cible vaut sur chaque
    /// onglet : celle d'un onglet eteint parait des que la souris y entre.
    pub fn on_close(&self, w: f32, h: f32, s: f32, x: f32, y: f32) -> Option<usize> {
        let i = self.at(w, h, s, x, y)?;
        let r = *self.rects(w, h, s).get(i)?;
        inside(close_rect(r, s), x, y).then_some(i)
    }

    /// Le curseur sur les onglets : celui de REAPER pour deplacer, la
    /// fleche sur une croix.
    pub fn pointer(&self, w: f32, h: f32, s: f32, x: f32, y: f32) -> crate::Pointer {
        if self.on_close(w, h, s, x, y).is_some() {
            crate::Pointer::Arrow
        } else {
            crate::Pointer::ItemMove
        }
    }

    /// La souris bouge : l'onglet survole, et sa croix. Vrai si le dessin
    /// change.
    pub fn track(&mut self, w: f32, h: f32, s: f32, x: f32, y: f32) -> bool {
        let hot = self.at(w, h, s, x, y);
        let close = hot.is_some() && self.on_close(w, h, s, x, y).is_some();
        let changed = hot != self.hot || close != self.hot_close;
        self.hot = hot;
        self.hot_close = close;
        changed
    }

    /// La souris quitte la vue. Vrai si le dessin change. Une fermeture
    /// armee le reste (la souris peut revenir avant le lacher).
    pub fn leave(&mut self) -> bool {
        let changed = self.hot.is_some() || self.hot_close;
        self.hot = None;
        self.hot_close = false;
        changed
    }

    /// Ce qu'un appui du bouton gauche en (x, y) demande : fermer (la
    /// croix), changer de vue (un autre onglet), ou saisir celle-ci.
    pub fn press(&self, w: f32, h: f32, s: f32, x: f32, y: f32) -> Option<Press> {
        let i = self.at(w, h, s, x, y)?;
        Some(if self.on_close(w, h, s, x, y).is_some() {
            Press::Close(i)
        } else if i == self.active {
            Press::Grab
        } else {
            Press::Switch(i)
        })
    }

    /// Un appui du bouton `b` en (x, y). Le gauche : comme `press` ; sur la
    /// croix, la fermeture est armee. Le milieu : arme la fermeture de
    /// l'onglet sous lui. Le droit : rien (la vue ouvre son menu).
    pub fn down(&mut self, b: Button, w: f32, h: f32, s: f32, x: f32, y: f32) -> Option<Press> {
        let p = match b {
            Button::Left => self.press(w, h, s, x, y)?,
            Button::Middle => Press::Close(self.at(w, h, s, x, y)?),
            Button::Right => return None,
        };
        if let Press::Close(i) = p {
            self.armed = Some((i, b));
        }
        Some(p)
    }

    /// Une fermeture est armee par le bouton `b` : son lacher revient aux
    /// onglets (`release`), pas a la vue.
    pub fn armed_by(&self, b: Button) -> bool {
        self.armed.is_some_and(|a| a.1 == b)
    }

    /// Le bouton `b` se leve en (x, y) : l'onglet a fermer, si sa fermeture
    /// etait armee par ce bouton et que le lacher tombe sur la meme cible
    /// (la croix pour le gauche, l'onglet pour le milieu).
    pub fn release(&mut self, b: Button, w: f32, h: f32, s: f32, x: f32, y: f32) -> Option<usize> {
        let (i, by) = self.armed?;
        if by != b {
            return None;
        }
        self.armed = None;
        let on = match b {
            Button::Middle => self.at(w, h, s, x, y),
            _ => self.on_close(w, h, s, x, y),
        };
        (on == Some(i)).then_some(i)
    }

    /// Ce que la souris allume (ce qui change le dessin de la rangee) : la
    /// vue qui ne repeint que ce qui change le compare d'une image a
    /// l'autre.
    pub fn lit(&self) -> (Option<usize>, bool, Option<usize>) {
        (self.hot, self.hot_close, self.armed.map(|a| a.0))
    }

    /// Les onglets que le module donne a la vue remplacent les siens ; la
    /// souris (survol, fermeture armee) reste s'ils nomment les memes vues.
    /// Vrai si quelque chose change.
    pub fn follow(&mut self, mut n: DockTabs) -> bool {
        if self.names == n.names {
            n.hot = self.hot;
            n.hot_close = self.hot_close;
            n.armed = self.armed;
        }
        let changed = *self != n;
        if changed {
            *self = n;
        }
        changed
    }

    /// La croix de l'onglet `i`, telle qu'elle se dessine.
    pub fn cross(&self, i: usize) -> Cross {
        let hot = self.hot == Some(i);
        if hot && self.hot_close {
            if self.armed == Some((i, Button::Left)) {
                Cross::Pressed
            } else {
                Cross::Hot
            }
        } else if hot || i == self.active {
            Cross::Rest
        } else {
            Cross::Hidden
        }
    }

    /// La place que la rangee prend sur la ligne du bas : (a gauche, a
    /// droite). La ligne d'etat commence ou finit au-dela.
    pub fn reserve(&self, w: f32, h: f32, s: f32) -> (f32, f32) {
        if !self.shown {
            return (0.0, 0.0);
        }
        let k = self.bounds(w, h, s).2 + (8.0 * s).round();
        match self.corner {
            Corner::BottomLeft => (k, 0.0),
            Corner::BottomRight => (0.0, k),
        }
    }

    /// Dessine la rangee ; `grabbed` : l'onglet de cette vue est tire.
    pub fn draw(
        &self,
        cv: &mut Canvas<'_>,
        text: &mut TextCache,
        th: &Theme,
        w: f32,
        h: f32,
        grabbed: bool,
    ) {
        if !self.shown {
            return;
        }
        let rs = self.rects(w, h, th.scale);
        for (i, (r, name)) in rs.iter().zip(&self.names).enumerate() {
            let active = i == self.active;
            let hot = self.hot == Some(i) || (active && grabbed);
            draw_tab(cv, text, th, *r, name, active, hot, self.cross(i));
        }
    }
}

/// Un onglet pendu sous la vue, comme ceux des dockers de REAPER : le haut
/// droit, les coins du bas arrondis. Celui de la vue montree est plus clair ;
/// survole, un trait d'accent en haut. Le nom se centre a gauche de la
/// croix (sa place est gardee meme quand elle est cachee).
pub fn draw_tab(
    cv: &mut Canvas<'_>,
    text: &mut TextCache,
    th: &Theme,
    r: R4,
    name: &str,
    active: bool,
    hot: bool,
    cross: Cross,
) {
    let (x, y, w, h) = r;
    let rad = th.s(4.0).round();
    let k = match (active, hot) {
        (_, true) => 0.15,
        (true, false) => 0.09,
        (false, false) => 0.04,
    };
    let bg = th.bar.mix(th.text, k);
    cv.fill_round_rect(x, y, w, h, rad, bg);
    cv.fill_rect(x, y, w, (h * 0.5).round(), bg);
    if hot {
        cv.fill_rect(x, y, w, th.s(2.0).round().max(1.0), th.accent);
    }
    let fg = if hot {
        th.text
    } else if active {
        th.text_dim
    } else {
        th.text_faint
    };
    let cr = close_rect(r, th.scale);
    let tw = (cr.0 - x).max(0.0);
    text.draw_in(
        cv,
        Font::new(0, th.s(11.0) as u16, 600),
        x,
        y,
        tw,
        h,
        name,
        fg,
        Align::Center,
    );
    draw_cross(cv, th, cr, bg, cross);
}

/// La croix dans sa cible `r` : estompee au repos, au texte sur un fond
/// leve au survol, a l'accent appuyee.
fn draw_cross(cv: &mut Canvas<'_>, th: &Theme, r: R4, bg: cp_gfx::Color, cross: Cross) {
    let ink = match cross {
        Cross::Hidden => return,
        Cross::Rest => th.text_faint,
        Cross::Hot => th.text,
        Cross::Pressed => th.accent,
    };
    let (x, y, w, h) = r;
    if matches!(cross, Cross::Hot | Cross::Pressed) {
        let k = if cross == Cross::Pressed { 0.2 } else { 0.12 };
        let m = th.s(1.0).round();
        crate::paint::rrect(
            cv,
            x + m,
            y + m,
            w - 2.0 * m,
            h - 2.0 * m,
            th.s(3.0).round(),
            bg.mix(th.text, k),
        );
    }
    // Les deux branches, de 8 px a 96 DPI (la croix de Lucide dans une
    // icone de 16), un trait de 1,25 px qui ne s'arrondit pas.
    let (cx, cy) = (x + w * 0.5, y + h * 0.5);
    let a = (4.0 * th.scale).max(2.5);
    let t = 1.25 * th.scale;
    cv.line(cx - a, cy - a, cx + a, cy + a, t, ink);
    cv.line(cx - a, cy + a, cx + a, cy - a, t, ink);
}

/// L'infobulle des onglets.
pub const HANDLE_TIP: &str = "Click: show this view \u{00b7} drag: move the view to another docker \u{00b7} \u{00d7} or middle-click: close \u{00b7} right-click: the view's menu";

#[cfg(test)]
mod tests {
    use super::*;

    fn tabs(names: &[&str], active: usize) -> DockTabs {
        DockTabs {
            shown: true,
            corner: Corner::BottomLeft,
            names: names.iter().map(|s| s.to_string()).collect(),
            active,
            hot: None,
            hot_close: false,
            armed: None,
        }
    }

    fn mid(r: R4) -> (f32, f32) {
        (r.0 + r.2 * 0.5, r.1 + r.3 * 0.5)
    }

    #[test]
    fn une_rangee_d_onglets_dans_son_coin() {
        let t = tabs(&["Browser"], 0);
        let l = t.rects(400.0, 700.0, 1.0)[0];
        assert_eq!((l.0, l.1, l.3), (4.0, 680.0, 20.0));
        assert!(l.2 > 70.0 && l.2 < 100.0, "{}", l.2);
        let mut r = t.clone();
        r.corner = Corner::BottomRight;
        let rr = r.rects(400.0, 700.0, 1.0)[0];
        assert_eq!(rr.0 + rr.2, 396.0);
        assert_eq!(t.at(400.0, 700.0, 1.0, 10.0, 690.0), Some(0));
        assert_eq!(t.at(400.0, 700.0, 1.0, 10.0, 679.0), None);
        // Cachee : rien sous la souris, aucune place prise.
        let mut c = t.clone();
        c.shown = false;
        assert_eq!(c.at(400.0, 700.0, 1.0, 10.0, 690.0), None);
        assert_eq!(c.reserve(400.0, 700.0, 1.0), (0.0, 0.0));
        // A 150 % : tout suit l'echelle.
        let b = t.rects(600.0, 1050.0, 1.5)[0];
        assert_eq!((b.0, b.1, b.3), (6.0, 1020.0, 30.0));
    }

    #[test]
    fn deux_vues_dans_un_docker() {
        let t = tabs(&["Browser", "FX Browser"], 1);
        let rs = t.rects(450.0, 700.0, 1.0);
        assert_eq!(rs.len(), 2);
        assert!(rs[1].0 > rs[0].0 + rs[0].2);
        let (a, b) = (rs[0], rs[1]);
        // L'autre onglet : montrer sa vue ; le sien : saisir.
        assert_eq!(
            t.press(450.0, 700.0, 1.0, a.0 + 5.0, a.1 + 5.0),
            Some(Press::Switch(0))
        );
        assert_eq!(
            t.press(450.0, 700.0, 1.0, b.0 + 5.0, b.1 + 5.0),
            Some(Press::Grab)
        );
        let bd = t.bounds(450.0, 700.0, 1.0);
        assert_eq!((bd.0, bd.0 + bd.2), (a.0, b.0 + b.2));
        assert_eq!(t.reserve(450.0, 700.0, 1.0).0, bd.2 + 8.0);
        let mut m = t.clone();
        assert!(m.track(450.0, 700.0, 1.0, a.0 + 5.0, a.1 + 5.0));
        assert_eq!(m.hot, Some(0));
        assert!(!m.track(450.0, 700.0, 1.0, a.0 + 6.0, a.1 + 5.0));
    }

    /// La croix : 16 px au bout de l'onglet, dans l'onglet ; elle l'emporte
    /// sur le corps, et le corps garde le reste (le nom, le glisser).
    #[test]
    fn la_croix_contre_le_corps_de_l_onglet() {
        let (w, h) = (450.0, 700.0);
        for s in [1.0, 1.5, 2.0] {
            let t = tabs(&["Browser", "Session"], 0);
            for (i, r) in t.rects(w, h, s).into_iter().enumerate() {
                let c = close_rect(r, s);
                assert_eq!((c.2, c.3), ((16.0 * s).round(), (16.0 * s).round()));
                // Dans l'onglet, au bout, sans le deborder.
                assert!(c.0 > r.0 + r.2 * 0.5 && c.0 + c.2 <= r.0 + r.2);
                assert!(c.1 >= r.1 && c.1 + c.3 <= r.1 + r.3);
                let (cx, cy) = mid(c);
                assert_eq!(t.on_close(w, h, s, cx, cy), Some(i));
                assert_eq!(t.press(w, h, s, cx, cy), Some(Press::Close(i)));
                // Les bords de la cible.
                assert_eq!(t.on_close(w, h, s, c.0, cy), Some(i));
                assert_eq!(t.on_close(w, h, s, c.0 - 1.0, cy), None);
                // Le corps : saisir (le sien) ou changer de vue (l'autre).
                let body = (r.0 + (4.0 * s).round(), cy);
                assert_eq!(t.on_close(w, h, s, body.0, body.1), None);
                let want = if i == 0 {
                    Press::Grab
                } else {
                    Press::Switch(i)
                };
                assert_eq!(t.press(w, h, s, body.0, body.1), Some(want));
                assert_eq!(t.press(w, h, s, c.0 - 1.0, cy), Some(want));
            }
            // Le nom tient a gauche de la croix : sa place (16 px de marge
            // comprise) est celle de l'onglet d'avant la croix.
            let r = t.rects(w, h, s)[0];
            let c = close_rect(r, s);
            assert!(c.0 - r.0 >= ((16.0 + 6.4 * 7.0) * s).floor());
        }
        // Cachee : pas de croix.
        let mut t = tabs(&["Browser"], 0);
        t.shown = false;
        assert_eq!(t.on_close(w, h, 1.0, 60.0, 690.0), None);
    }

    /// La croix parait sur l'onglet de la vue montree, et au survol sur les
    /// autres ; elle s'allume sous la souris, et appuyee.
    #[test]
    fn la_croix_se_montre_a_l_onglet_montre_et_au_survol() {
        let (w, h) = (450.0, 700.0);
        let mut t = tabs(&["Browser", "Session"], 0);
        assert_eq!((t.cross(0), t.cross(1)), (Cross::Rest, Cross::Hidden));
        let rs = t.rects(w, h, 1.0);
        let (bx, by) = (rs[1].0 + 4.0, rs[1].1 + 10.0);
        assert!(t.track(w, h, 1.0, bx, by));
        assert_eq!((t.cross(0), t.cross(1)), (Cross::Rest, Cross::Rest));
        let (cx, cy) = mid(close_rect(rs[1], 1.0));
        assert!(t.track(w, h, 1.0, cx, cy), "la croix s'allume");
        assert_eq!(t.cross(1), Cross::Hot);
        assert_eq!(t.lit(), (Some(1), true, None));
        assert!(!t.track(w, h, 1.0, cx + 1.0, cy));
        t.down(Button::Left, w, h, 1.0, cx, cy);
        assert_eq!(t.cross(1), Cross::Pressed);
        assert_eq!(t.lit(), (Some(1), true, Some(1)));
        // La souris s'en va : la croix s'eteint, l'appui reste arme.
        assert!(t.leave());
        assert_eq!((t.cross(0), t.cross(1)), (Cross::Rest, Cross::Hidden));
        assert_eq!(t.armed, Some((1, Button::Left)));
        assert!(!t.leave());
    }

    /// Fermer se fait au lacher : sur la croix (gauche) ou sur l'onglet
    /// (milieu). Un lacher ailleurs n'a rien ferme ; le bouton droit n'arme
    /// rien ; le glisser ne part que du corps.
    #[test]
    fn fermer_au_lacher_sur_la_meme_cible() {
        let (w, h) = (450.0, 700.0);
        let mut t = tabs(&["Browser", "Session", "Editor"], 1);
        let rs = t.rects(w, h, 1.0);
        let c2 = mid(close_rect(rs[2], 1.0));
        // La croix d'un AUTRE onglet ferme cette vue-la, pas la sienne.
        assert_eq!(
            t.down(Button::Left, w, h, 1.0, c2.0, c2.1),
            Some(Press::Close(2))
        );
        assert_eq!(t.armed, Some((2, Button::Left)));
        // Un autre bouton ne la lache pas.
        assert_eq!(t.release(Button::Middle, w, h, 1.0, c2.0, c2.1), None);
        assert_eq!(t.release(Button::Left, w, h, 1.0, c2.0, c2.1), Some(2));
        assert_eq!(t.armed, None);
        assert_eq!(t.release(Button::Left, w, h, 1.0, c2.0, c2.1), None);
        // Appuyee puis lachee sur le corps : rien.
        t.down(Button::Left, w, h, 1.0, c2.0, c2.1);
        assert_eq!(
            t.release(Button::Left, w, h, 1.0, rs[2].0 + 4.0, c2.1),
            None
        );
        assert_eq!(t.armed, None);
        // La croix de sa propre vue.
        let c1 = mid(close_rect(rs[1], 1.0));
        t.down(Button::Left, w, h, 1.0, c1.0, c1.1);
        assert_eq!(t.release(Button::Left, w, h, 1.0, c1.0, c1.1), Some(1));
        // Le milieu : tout l'onglet, corps compris.
        let b0 = (rs[0].0 + 4.0, rs[0].1 + 10.0);
        assert_eq!(
            t.down(Button::Middle, w, h, 1.0, b0.0, b0.1),
            Some(Press::Close(0))
        );
        assert_eq!(
            t.release(Button::Middle, w, h, 1.0, b0.0 + 8.0, b0.1),
            Some(0)
        );
        // Lache sur un autre onglet : rien.
        t.down(Button::Middle, w, h, 1.0, b0.0, b0.1);
        assert_eq!(
            t.release(Button::Middle, w, h, 1.0, rs[1].0 + 4.0, b0.1),
            None
        );
        // Hors des onglets : rien d'arme.
        assert_eq!(t.down(Button::Middle, w, h, 1.0, 200.0, 300.0), None);
        assert_eq!(t.armed, None);
        // Le droit : rien (la vue ouvre son menu).
        assert_eq!(t.down(Button::Right, w, h, 1.0, c1.0, c1.1), None);
        assert_eq!(t.armed, None);
        // Le corps : le glisser (le sien) ou changer de vue (un autre),
        // rien d'arme.
        let b1 = (rs[1].0 + 4.0, rs[1].1 + 10.0);
        assert_eq!(
            t.down(Button::Left, w, h, 1.0, b1.0, b1.1),
            Some(Press::Grab)
        );
        assert_eq!(
            t.down(Button::Left, w, h, 1.0, b0.0, b0.1),
            Some(Press::Switch(0))
        );
        assert_eq!(t.armed, None);
    }

    /// Les onglets que le module redonne gardent la souris s'ils nomment
    /// les memes vues ; une autre rangee la perd.
    #[test]
    fn la_souris_survit_aux_onglets_redonnes() {
        let mut t = tabs(&["Browser", "Session"], 0);
        t.hot = Some(1);
        t.hot_close = true;
        t.armed = Some((1, Button::Left));
        assert!(!t.follow(tabs(&["Browser", "Session"], 0)));
        assert_eq!(t.lit(), (Some(1), true, Some(1)));
        assert!(t.follow(tabs(&["Browser", "Session"], 1)));
        assert_eq!((t.active, t.lit()), (1, (Some(1), true, Some(1))));
        assert!(t.follow(tabs(&["Browser"], 0)));
        assert_eq!(t.lit(), (None, false, None));
    }
}
