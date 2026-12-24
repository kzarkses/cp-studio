//! Ce qui a change d'une image a l'autre : les rectangles a repeindre.
//!
//! La vue est reconstruite a chaque image (c'est bon marche) puis comparee,
//! element par element, a celle d'avant. Seuls les elements qui ont change,
//! et ceux que le survol allume ou eteint, sont repeints : le pad qui bouge
//! ne coute que le pad. Une structure qui change (un element de plus ou de
//! moins), un calque par-dessus (la pastille portee, la zone tiree), ou trop
//! de surface : toute l'image.

use crate::build::{Item, Look};
use crate::{Ctl, R, View};

/// Au-dela de cette part de la fenetre, repeindre tout coute moins cher que
/// de decouper.
const FULL_SHARE: f32 = 0.45;
/// Au-dela de ce nombre de rectangles, on reunit les plus proches.
const MAX_RECTS: usize = 12;

impl View {
    /// Les rectangles a repeindre depuis la derniere image (`None` : tout).
    pub fn damage(&self) -> Option<Vec<R>> {
        let (w, h) = self.size;
        if self.full_now || self.prev.is_empty() || self.prev.len() != self.items.len() {
            return None;
        }
        if self.prev_overlay || self.overlay() || self.prev_dock_hot != self.dock.lit() {
            return None;
        }
        // Un popover qui s'ouvre, se ferme ou change : toute l'image. Ouvert
        // et immobile, il se redessine par-dessus chaque zone repeinte.
        if self.pop_changed {
            return None;
        }
        let clips: Vec<(u8, R)> = self
            .items
            .iter()
            .filter_map(|i| match i.look {
                Look::Clip(z) => Some((z, i.r)),
                _ => None,
            })
            .collect();
        // Ce qui deborde d'un element : la lueur d'une pastille survolee,
        // l'anneau d'un bouton allume.
        let pad0 = self.scale.max(0.5) * 9.0;
        let vis = |it: &Item| -> Option<R> {
            // Les anneaux d'un bouton debordent plus loin quand il en a
            // beaucoup, ou qu'un montant module y ajoute ses fantomes.
            let pad = pad0.max(ring_over(it, self.scale));
            let r = R::new(
                it.r.x - pad,
                it.r.y - pad,
                it.r.w + 2.0 * pad,
                it.r.h + 2.0 * pad,
            );
            let r = match it.clip {
                Some(z) => {
                    let c = clips.iter().find(|c| c.0 == z).map(|c| c.1)?;
                    intersect(r, c)?
                }
                None => r,
            };
            intersect(r, R::new(0.0, 0.0, w, h))
        };
        let hover_moved = self.prev_hover != self.hover;
        let lit = |c: &Ctl| *c != Ctl::None && (*c == self.prev_hover || *c == self.hover);
        // Le grand editeur ouvert : ce qui change sous sa carte ne se voit
        // pas (la tuile qui tourne, l'editeur compact dessous).
        let occl = self.big_occluder();
        let veil = self.big_veil_index().unwrap_or(usize::MAX);
        // Ce qui deborde de la carte : seulement sa part visible (une tuile a
        // cheval sur son bord ne repeint que la marge).
        let seen = |k: usize, r: Option<R>| match (r, occl) {
            (Some(r), Some(o)) if k < veil => outside(r, o),
            _ => r,
        };
        let mut rects: Vec<R> = Vec::new();
        for (k, (a, b)) in self.prev.iter().zip(&self.items).enumerate() {
            if a != b || (hover_moved && (lit(&a.ctl) || lit(&b.ctl))) {
                // Le dessin du grand editeur qui suit un geste : sa seule
                // part changee.
                if let Some(part) = area_part(a, b) {
                    rects.extend((part.w > 0.0 && part.h > 0.0).then_some(part));
                    continue;
                }
                rects.extend(seen(k, vis(a)));
                rects.extend(seen(k, vis(b)));
            }
        }
        let area = (w * h).max(1.0);
        // Ce qui se repeint DANS la carte du grand editeur ne coute que la
        // carte (la WorkStation dessous ne se dessine pas) : il ne pousse pas
        // a tout repeindre.
        let inner = |r: &R| occl.is_some_and(|o| outside(*r, o).is_none());
        let costly: f32 = rects.iter().filter(|r| !inner(r)).map(|r| r.w * r.h).sum();
        if costly > FULL_SHARE * area {
            return None;
        }
        // Des boutons modules aux quatre coins : reunir les voisins, jamais
        // tout d'un coup (un seul rectangle, c'etait toute la fenetre).
        let rects = gather(merge(rects), MAX_RECTS);
        let costly: f32 = rects.iter().filter(|r| !inner(r)).map(|r| r.w * r.h).sum();
        (costly <= FULL_SHARE * area).then_some(rects)
    }

    /// Un calque par-dessus les elements (la pastille portee, la zone tiree,
    /// la place d'un onglet qu'on tire) : il bouge sans que les elements le
    /// sachent. (La bulle d'une valeur, elle, est un element : la comparaison
    /// la voit.)
    pub(crate) fn overlay(&self) -> bool {
        self.carry.is_some()
            || self.zone_preview.is_some()
            || self.drop_preview.is_some()
            || self.pattern_carry().is_some()
    }
}

/// Le dessin du grand editeur d'une image a la suivante, quand il a ete
/// refait a partir de celui d'avant (`AreaLook::base`) : la seule part qui
/// a change (vide : rien de visible). `None` : pas ce cas.
fn area_part(a: &Item, b: &Item) -> Option<R> {
    let (Look::ShapeArea(la), Look::ShapeArea(lb)) = (&a.look, &b.look) else {
        return None;
    };
    (a.r == b.r && a.ctl == b.ctl && a.tip == b.tip && a.clip == b.clip && lb.base == la.stamp())
        .then_some(lb.dirty?)
}

/// Jusqu'ou les anneaux d'un bouton depassent sa case (px) : leur premier
/// rayon, le pas de chacun, la place des fantomes d'un montant module, le
/// fantome du dehors (le dessin de `draw`, borne par le haut).
pub(crate) fn ring_over(it: &Item, scale: f32) -> f32 {
    let Look::Knob { rings, size, .. } = &it.look else {
        return 0.0;
    };
    if rings.is_empty() {
        return 0.0;
    }
    let s = scale.max(0.5);
    let reach: f32 = rings
        .iter()
        .map(|r| {
            let step = if r.thin { 2.0 } else { 3.0 };
            step + if r.swell.is_some() { 3.0 } else { 0.0 }
        })
        .sum::<f32>()
        * s
        + 4.0 * s;
    (size / 2.0 + 2.0 * s + reach - it.r.w.min(it.r.h) / 2.0).max(0.0)
}

/// La part de `r` hors de `o` (ce qu'une carte opaque `o` laisse voir) :
/// rien si `o` couvre tout ; un seul morceau quand `o` couvre `r` sur toute sa
/// hauteur (ou sa largeur) d'un cote ; sinon `r` entier (plusieurs morceaux :
/// on ne decoupe pas).
fn outside(r: R, o: R) -> Option<R> {
    let (rx1, ry1, ox1, oy1) = (r.right(), r.bottom(), o.right(), o.bottom());
    if r.x >= o.x && r.y >= o.y && rx1 <= ox1 && ry1 <= oy1 {
        return None;
    }
    if intersect(r, o).is_none() {
        return Some(r);
    }
    let mut out = r;
    if o.y <= r.y && oy1 >= ry1 {
        if o.x <= r.x {
            out = R::new(ox1, r.y, rx1 - ox1, r.h);
        } else if ox1 >= rx1 {
            out = R::new(r.x, r.y, o.x - r.x, r.h);
        }
    } else if o.x <= r.x && ox1 >= rx1 {
        if o.y <= r.y {
            out = R::new(r.x, oy1, r.w, ry1 - oy1);
        } else if oy1 >= ry1 {
            out = R::new(r.x, r.y, r.w, o.y - r.y);
        }
    }
    Some(out)
}

fn intersect(a: R, b: R) -> Option<R> {
    let x0 = a.x.max(b.x);
    let y0 = a.y.max(b.y);
    let x1 = (a.x + a.w).min(b.x + b.w);
    let y1 = (a.y + a.h).min(b.y + b.h);
    (x1 > x0 && y1 > y0).then(|| R::new(x0, y0, x1 - x0, y1 - y0))
}

fn union(a: R, b: R) -> R {
    let x0 = a.x.min(b.x);
    let y0 = a.y.min(b.y);
    let x1 = (a.x + a.w).max(b.x + b.w);
    let y1 = (a.y + a.h).max(b.y + b.h);
    R::new(x0, y0, x1 - x0, y1 - y0)
}

/// Reunit les rectangles qui se touchent (jusqu'a ce qu'aucun ne touche un
/// autre).
fn merge(mut rs: Vec<R>) -> Vec<R> {
    loop {
        let mut merged = false;
        let mut out: Vec<R> = Vec::with_capacity(rs.len());
        for r in rs {
            if let Some(o) = out.iter_mut().find(|o| touch(**o, r)) {
                *o = union(*o, r);
                merged = true;
            } else {
                out.push(r);
            }
        }
        rs = out;
        if !merged {
            return rs;
        }
    }
}

/// Au plus `n` rectangles qui couvrent tout ce que `rs` couvre : a chaque
/// tour, les deux dont l'union repeint le moins de surface en trop.
fn gather(mut rs: Vec<R>, n: usize) -> Vec<R> {
    // Beaucoup : les voisins dans l'ordre de la vue d'abord (il suit les
    // panneaux), le reste coute le carre du nombre.
    while rs.len() > 4 * n {
        rs = merge(rs.chunks(2).map(|c| union(c[0], c[c.len() - 1])).collect());
    }
    while rs.len() > n {
        let mut best = (f32::MAX, 0, 1);
        for i in 0..rs.len() {
            for j in i + 1..rs.len() {
                let (a, b) = (rs[i], rs[j]);
                let u = union(a, b);
                let more = u.w * u.h - a.w * a.h - b.w * b.h;
                if more < best.0 {
                    best = (more, i, j);
                }
            }
        }
        let b = rs.swap_remove(best.2);
        rs[best.1] = union(rs[best.1], b);
        rs = merge(rs);
    }
    rs
}

fn touch(a: R, b: R) -> bool {
    a.x <= b.x + b.w && b.x <= a.x + a.w && a.y <= b.y + b.h && b.y <= a.y + a.h
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Des boutons epars : peu de rectangles, qui couvrent tout, et une
    /// petite part de la fenetre (une image entiere coutait 6 ms au lieu de
    /// 2 des que onze boutons bougeaient).
    #[test]
    fn des_boutons_epars_ne_repeignent_pas_la_fenetre() {
        let (w, h) = (1300.0f32, 760.0f32);
        for n in [11usize, 24, 60, 200] {
            let rs: Vec<R> = (0..n)
                .map(|k| {
                    let (a, b) = (
                        (k * 379 % 997) as f32 / 997.0,
                        (k * 613 % 991) as f32 / 991.0,
                    );
                    // Quatre panneaux dans les coins, comme la WorkStation.
                    let (px, py) = ((k % 2) as f32 * 0.8, (k / 2 % 2) as f32 * 0.75);
                    R::new((px + a * 0.17) * w, (py + b * 0.2) * h, 28.0, 28.0)
                })
                .collect();
            let out = gather(merge(rs.clone()), MAX_RECTS);
            assert!(out.len() <= MAX_RECTS, "{n} : {}", out.len());
            for r in &rs {
                assert!(
                    out.iter().any(|o| r.x >= o.x - 0.01
                        && r.y >= o.y - 0.01
                        && r.right() <= o.right() + 0.01
                        && r.bottom() <= o.bottom() + 0.01),
                    "{n} : un bouton hors de tout"
                );
            }
            let sum: f32 = out.iter().map(|r| r.w * r.h).sum();
            assert!(sum < 0.2 * w * h, "{n} : {:.0} %", 100.0 * sum / (w * h));
        }
    }

    #[test]
    fn rien_ou_peu_ne_change_pas() {
        assert!(gather(Vec::new(), MAX_RECTS).is_empty());
        let one = vec![R::new(1.0, 2.0, 3.0, 4.0)];
        assert_eq!(gather(one.clone(), MAX_RECTS), one);
    }
}
