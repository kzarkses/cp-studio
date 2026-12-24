//! Couper une zone de docking en deux.
//!
//! REAPER ne coupe pas un docker : il range ses seize dockers sur les quatre
//! bords, et ceux d'un meme bord se partagent sa longueur (l'un sous l'autre
//! a gauche et a droite, cote a cote en haut et en bas). Leur ordre est leur
//! priorite (`dockerpprio<n>` de reaper.ini, `n`/16 par defaut), leur part
//! leur poids (`dockerwprio<n>`). Aucun des deux ne se regle par l'API
//! (mesure du 2026-12-24, REAPER 7.75) : couper, c'est donc choisir un docker
//! libre dont la priorite tombe au bon endroit, le mettre sur ce bord
//! (« Docker: Show in ... of main window », pour le docker qui a le clavier),
//! puis tirer la separation, ce que REAPER retient.
//!
//! Ici, le calcul : les zones de depot et le docker a prendre. Le reste est
//! dans docking.rs.

use cp_sys::win::{Hwnd, Rect};

/// Les dockers de REAPER ; le dernier est celui des barres d'outils.
pub(crate) const DOCKS: usize = 16;
pub(crate) const TOOLBARS: i32 = 15;

/// Ce que reaper.ini dit des dockers.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Prefs {
    pub prio: [f64; DOCKS],
    /// Combien de fenetres (fermees, souvent) y ont leur place ; les notres
    /// comptent beaucoup plus.
    pub refs: [u32; DOCKS],
}

impl Prefs {
    pub fn parse(ini: &str) -> Prefs {
        let mut p = Prefs {
            prio: std::array::from_fn(|i| i as f64 / DOCKS as f64),
            refs: [0; DOCKS],
        };
        let mut sec = String::new();
        for l in ini.lines() {
            let l = l.trim();
            if let Some(s) = l.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
                sec = s.to_ascii_lowercase();
                continue;
            }
            // (Un nom de script peut contenir « = » : la valeur est apres le
            // dernier.)
            let Some((k, v)) = l.rsplit_once('=') else {
                continue;
            };
            if sec == "reaper" {
                let n = k.strip_prefix("dockerpprio").and_then(|n| n.parse().ok());
                if let (Some(n), Ok(v)) = (n, v.trim().parse::<f64>()) {
                    if let Some(x) = p.prio.get_mut::<usize>(n).filter(|_| v.is_finite()) {
                        *x = v;
                    }
                }
            } else if sec == "reaperdockpref" {
                let d = v.split_whitespace().nth(1).and_then(|d| d.parse().ok());
                if let Some(x) = d.and_then(|d: usize| p.refs.get_mut(d)) {
                    *x += if k.starts_with("cp_studio_") { 20 } else { 1 };
                }
            }
        }
        p
    }
}

/// Un docker montre a l'ecran.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Shown {
    /// Sa boite.
    pub host: Hwnd,
    pub dock: i32,
    /// Son bord : 0 en bas, 1 a gauche, 2 en haut, 3 a droite.
    pub pos: i32,
    pub r: Rect,
    /// Il ne tient que nos vues : elles peuvent changer de docker.
    pub ours: bool,
    /// La vue tiree y est ; elle y est seule.
    pub own: bool,
    pub alone: bool,
}

impl Shown {
    /// Ou il commence et finit le long de son bord.
    pub fn span(&self) -> (i32, i32) {
        if stacks(self.pos) {
            (self.r.top, self.r.bottom)
        } else {
            (self.r.left, self.r.right)
        }
    }
}

/// Ou va la vue lachee.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Drop {
    /// Un onglet de plus dans ce docker.
    Join(i32),
    /// Un docker a elle sur ce bord, a cette place parmi les autres (sans
    /// compter le sien quand elle y est seule) ; elle coupe `near`.
    Place { pos: i32, at: usize, near: usize },
}

/// Une zone : la ou elle se vise, ce qu'elle eclaire.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Zone {
    pub hit: Rect,
    pub show: Rect,
    pub drop: Drop,
}

/// Une part d'un bord : son docker d'aujourd'hui, et s'il peut en changer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Slot {
    cur: Option<i32>,
    fixed: bool,
}

/// Un bord qui empile (gauche, droite), ou qui met cote a cote.
pub(crate) fn stacks(pos: i32) -> bool {
    matches!(pos, 1 | 3)
}

/// La part `a..b` d'un rectangle le long de son bord.
fn part(pos: i32, r: &Rect, a: i32, b: i32) -> Rect {
    if stacks(pos) {
        Rect {
            top: a,
            bottom: b,
            ..*r
        }
    } else {
        Rect {
            left: a,
            right: b,
            ..*r
        }
    }
}

/// Les dockers d'un bord, dans l'ordre de l'ecran, sans celui que la vue
/// tiree laissera vide.
pub(crate) fn side(boxes: &[Shown], pos: i32) -> Vec<Shown> {
    let mut v: Vec<Shown> = boxes
        .iter()
        .filter(|b| b.pos == pos && !(b.own && b.alone))
        .copied()
        .collect();
    v.sort_by_key(Shown::span);
    v
}

/// La recherche du docker de chaque part d'un bord : les priorites montent,
/// ceux qui ne peuvent pas bouger restent, le moins de fenetres possible
/// change de docker, et on evite les places que d'autres ont retenues.
struct Search<'a> {
    slots: &'a [Slot],
    free: &'a [i32],
    prefs: &'a Prefs,
    cost: &'a dyn Fn(i32) -> u32,
    best: Option<(u32, Vec<i32>)>,
}

impl Search<'_> {
    fn go(&mut self, cur: &mut Vec<i32>, last: f64, sum: u32) {
        if self.best.as_ref().is_some_and(|b| b.0 <= sum) {
            return;
        }
        let Some(&s) = self.slots.get(cur.len()) else {
            self.best = Some((sum, cur.clone()));
            return;
        };
        let mut to: Vec<(i32, u32)> = s.cur.iter().map(|&d| (d, 0)).collect();
        if !s.fixed {
            let moved = if s.cur.is_some() { 1000 } else { 0 };
            to.extend(self.free.iter().map(|&d| (d, (self.cost)(d) + moved)));
        }
        for (d, c) in to {
            let p = self.prefs.prio[d as usize % DOCKS];
            if p > last + 1e-6 && !cur.contains(&d) {
                cur.push(d);
                self.go(cur, p, sum + c);
                cur.pop();
            }
        }
    }
}

/// Le plan d'un depot « a sa place » : pour chaque docker du bord, dans
/// l'ordre de l'ecran, celui qu'il a et celui qu'il aura ; la vue tiree est
/// la part sans docker. `used` : les dockers qui tiennent une fenetre ;
/// `at_pos` : le bord d'un docker ; `banned` : ceux qui n'ont pas marche.
pub(crate) fn plan(
    boxes: &[Shown],
    used: &[i32],
    pos: i32,
    at: usize,
    prefs: &Prefs,
    at_pos: &dyn Fn(i32) -> i32,
    banned: &[i32],
) -> Option<Vec<(Option<i32>, i32)>> {
    let mut slots: Vec<Slot> = side(boxes, pos)
        .iter()
        .map(|b| Slot {
            cur: Some(b.dock),
            fixed: !b.ours,
        })
        .collect();
    slots.insert(
        at.min(slots.len()),
        Slot {
            cur: None,
            fixed: false,
        },
    );
    // Le docker que la vue laisse vide est libre, et c'est le sien.
    let mine = boxes.iter().find(|b| b.own && b.alone).map(|b| b.dock);
    let free: Vec<i32> = (0..DOCKS as i32)
        .filter(|d| *d != TOOLBARS)
        .filter(|d| (!used.contains(d) || mine == Some(*d)) && !banned.contains(d))
        .collect();
    let cost = |d: i32| {
        if mine == Some(d) {
            return 0;
        }
        let there = at_pos(d);
        let far = match there {
            p if p == pos => 0,
            0..=3 => 2,
            // (Un docker flottant garde une fenetre a lui.)
            _ => 200,
        };
        1 + far + 3 * prefs.refs[d as usize % DOCKS].min(60)
    };
    let mut find = Search {
        slots: &slots,
        free: &free,
        prefs,
        cost: &cost,
        best: None,
    };
    find.go(&mut Vec::new(), f64::NEG_INFINITY, 0);
    let to = find.best?.1;
    Some(slots.iter().map(|s| s.cur).zip(to).collect())
}

/// Les zones de depot dans une image de `w` x `h` (la fenetre de REAPER) a
/// l'echelle `s`. Un docker montre en a trois : ses deux bouts le coupent en
/// deux, son milieu ajoute un onglet. Un bord sans docker a une bande, dans
/// ce que les autres laissent. `can` : ce depot a un plan.
pub(crate) fn zones(
    w: i32,
    h: i32,
    s: f32,
    boxes: &[Shown],
    can: &dyn Fn(i32, usize) -> bool,
) -> Vec<Zone> {
    let mut out = Vec::new();
    // Ce que les dockers laissent.
    let mut mid = Rect {
        left: 0,
        top: 0,
        right: w,
        bottom: h,
    };
    for pos in 0..4 {
        let all = side(boxes, pos);
        // La vue y est deja seule : sa place parmi les autres.
        let here = boxes
            .iter()
            .find(|b| b.pos == pos && b.own && b.alone)
            .map(|b| all.iter().filter(|x| x.span() < b.span()).count());
        for b in boxes.iter().filter(|b| b.pos == pos) {
            match pos {
                0 => mid.bottom = mid.bottom.min(b.r.top),
                1 => mid.left = mid.left.max(b.r.right),
                2 => mid.top = mid.top.max(b.r.bottom),
                _ => mid.right = mid.right.min(b.r.left),
            }
        }
        for (i, b) in all.iter().enumerate() {
            let (a, z) = b.span();
            let len = z - a;
            let end = if (len as f32) < 140.0 * s {
                0
            } else {
                (len as f32 * 0.32) as i32
            };
            let half = a + len / 2;
            let ends = [
                (i, (a, a + end), (a, half)),
                (i + 1, (z - end, z), (half, z)),
            ];
            // Le milieu : ce que les bouts laissent.
            let mut join = (a, z);
            for (at, hit, show) in ends {
                if end == 0 || here == Some(at) || !can(pos, at) {
                    continue;
                }
                if at == i {
                    join.0 = hit.1;
                } else {
                    join.1 = hit.0;
                }
                out.push(Zone {
                    hit: part(pos, &b.r, hit.0, hit.1),
                    show: part(pos, &b.r, show.0, show.1),
                    drop: Drop::Place { pos, at, near: i },
                });
            }
            if !b.own {
                out.push(Zone {
                    hit: part(pos, &b.r, join.0, join.1),
                    show: b.r,
                    drop: Drop::Join(b.dock),
                });
            }
        }
    }
    // Les bords vides.
    let (mw, mh) = (mid.right - mid.left, mid.bottom - mid.top);
    let bw = ((mw as f32 * 0.18).min(260.0 * s)).round() as i32;
    let bh = ((mh as f32 * 0.22).min(200.0 * s)).round() as i32;
    if mw <= 0 || mh <= 0 {
        return out;
    }
    let bands = [
        Rect {
            left: mid.left + bw,
            right: mid.right - bw,
            top: mid.bottom - bh,
            ..mid
        },
        Rect {
            right: mid.left + bw,
            ..mid
        },
        Rect {
            left: mid.left + bw,
            right: mid.right - bw,
            bottom: mid.top + bh,
            ..mid
        },
        Rect {
            left: mid.right - bw,
            ..mid
        },
    ];
    for (pos, r) in (0..4).zip(bands) {
        if !boxes.iter().any(|b| b.pos == pos) && can(pos, 0) {
            // REAPER donne toute la hauteur aux cotes, et le reste au haut et
            // au bas.
            let show = if stacks(pos) {
                Rect {
                    top: 0,
                    bottom: h,
                    ..r
                }
            } else {
                Rect {
                    left: mid.left,
                    right: mid.right,
                    ..r
                }
            };
            out.push(Zone {
                hit: r,
                show,
                drop: Drop::Place {
                    pos,
                    at: 0,
                    near: 0,
                },
            });
        }
    }
    out
}

/// La zone sous un point.
pub(crate) fn zone_at(z: &[Zone], x: i32, y: i32) -> Option<usize> {
    z.iter()
        .position(|z| x >= z.hit.left && x < z.hit.right && y >= z.hit.top && y < z.hit.bottom)
}

/// La longueur que chaque part du bord doit prendre : la vue lachee prend la
/// moitie de sa voisine, les autres gardent la leur. `lens` : les longueurs
/// d'avant, sans elle ; `at` : sa place ; `near` : celle qu'elle coupe ;
/// `total` : la longueur du bord maintenant.
pub(crate) fn shares(lens: &[i32], at: usize, near: usize, total: i32) -> Vec<i32> {
    let mut v: Vec<f64> = lens.iter().map(|l| (*l).max(1) as f64).collect();
    let half = v.get(near).map_or(1.0, |l| l * 0.5);
    if let Some(l) = v.get_mut(near) {
        *l = half;
    }
    v.insert(at.min(v.len()), half);
    let sum: f64 = v.iter().sum();
    v.iter()
        .map(|l| (l / sum * total as f64).round() as i32)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rc(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect {
            left,
            top,
            right,
            bottom,
        }
    }

    fn shown(dock: i32, pos: i32, r: Rect) -> Shown {
        Shown {
            host: Hwnd(0),
            dock,
            pos,
            r,
            ours: true,
            own: false,
            alone: false,
        }
    }

    /// Une fenetre de 2000 x 1000 : la Session a droite, l'editeur en bas.
    fn desk() -> Vec<Shown> {
        vec![
            shown(2, 3, rc(1600, 0, 2000, 1000)),
            shown(1, 0, rc(0, 700, 1600, 1000)),
        ]
    }

    fn all(_: i32, _: usize) -> bool {
        true
    }

    #[test]
    fn reaper_ini_se_lit() {
        let p = Prefs::parse(
            "[REAPER]\ndockermode1=0\ndockerpprio1=1.12500000\ndockerpprio4=-1.0\n\
             dockerpprio99=3\n[REAPERdockpref]\nexplorer=1.00000000 6\n\
             a=b.lua=0.5 6\ncp_studio_browser=0.50000000 3\nbad=0.5\n[x]\ndockerpprio2=9\n",
        );
        assert_eq!((p.prio[1], p.prio[4], p.prio[2]), (1.125, -1.0, 0.125));
        assert_eq!((p.refs[6], p.refs[3], p.refs[0]), (2, 20, 0));
    }

    #[test]
    fn un_docker_se_coupe_par_ses_bouts() {
        let z = zones(2000, 1000, 1.0, &desk(), &all);
        let at = |x, y| zone_at(&z, x, y).map(|i| (z[i].drop, z[i].show));
        // A droite : en haut, au milieu, en bas.
        let place = |pos, at| Drop::Place { pos, at, near: 0 };
        assert_eq!(at(1800, 100), Some((place(3, 0), rc(1600, 0, 2000, 500))));
        assert_eq!(
            at(1800, 500),
            Some((Drop::Join(2), rc(1600, 0, 2000, 1000)))
        );
        assert_eq!(
            at(1800, 900),
            Some((place(3, 1), rc(1600, 500, 2000, 1000)))
        );
        // En bas : a gauche, a droite.
        assert_eq!(at(100, 900), Some((place(0, 0), rc(0, 700, 800, 1000))));
        assert_eq!(at(1500, 900), Some((place(0, 1), rc(800, 700, 1600, 1000))));
        // Les bords vides, dans ce qui reste.
        assert_eq!(at(50, 300), Some((place(1, 0), rc(0, 0, 260, 1000))));
        assert_eq!(at(800, 20), Some((place(2, 0), rc(0, 0, 1600, 154))));
        assert_eq!(at(800, 400), None);
    }

    #[test]
    fn la_vue_tiree_ne_se_vise_pas_elle_meme() {
        // Seule dans son docker : rien sur lui, et sa voisine ne propose pas
        // la place qu'elle a deja.
        let mut b = desk();
        b.push(shown(7, 3, rc(1600, 600, 2000, 1000)));
        b[0].r.bottom = 600;
        (b[2].own, b[2].alone) = (true, true);
        let z = zones(2000, 1000, 1.0, &b, &all);
        let at = |x, y| zone_at(&z, x, y).map(|i| z[i].drop);
        assert_eq!(at(1800, 900), None);
        assert_eq!(
            at(1800, 50),
            Some(Drop::Place {
                pos: 3,
                at: 0,
                near: 0
            })
        );
        assert_eq!(at(1800, 590), Some(Drop::Join(2)));
        // Avec une autre dans le meme docker : elle peut le couper.
        let mut b = desk();
        b[0].own = true;
        let z = zones(2000, 1000, 1.0, &b, &all);
        let at = |x, y| zone_at(&z, x, y).map(|i| z[i].drop);
        assert_eq!(at(1800, 500), None);
        assert_eq!(
            at(1800, 900),
            Some(Drop::Place {
                pos: 3,
                at: 1,
                near: 0
            })
        );
    }

    #[test]
    fn un_petit_docker_ne_se_coupe_pas() {
        let b = [shown(2, 3, rc(1600, 0, 2000, 120))];
        let z = zones(2000, 1000, 1.0, &b, &all);
        assert_eq!(z[0].drop, Drop::Join(2));
    }

    #[test]
    fn le_docker_libre_tombe_au_bon_endroit() {
        let p = Prefs::parse("");
        let at_pos = |_: i32| 0;
        let go = |b: &[Shown], pos, at, ban: &[i32]| {
            let used: Vec<i32> = b.iter().map(|b| b.dock).collect();
            plan(b, &used, pos, at, &p, &at_pos, ban)
        };
        // Sous la Session (docker 2) : un numero plus grand ; dessus : un
        // plus petit, sans la deplacer.
        assert_eq!(go(&desk(), 3, 1, &[]).unwrap(), [(Some(2), 2), (None, 3)]);
        assert_eq!(go(&desk(), 3, 0, &[]).unwrap(), [(None, 0), (Some(2), 2)]);
        // Un docker qui n'a pas marche s'evite.
        assert_eq!(go(&desk(), 3, 1, &[3]).unwrap()[1], (None, 4));
        // Rien avant le docker 0 : nos vues passent dans un autre.
        let b = [shown(0, 0, rc(0, 700, 1600, 1000))];
        assert_eq!(go(&b, 0, 0, &[]).unwrap(), [(None, 1), (Some(0), 2)]);
        // Une fenetre de REAPER ne bouge pas : pas de place, pas de zone.
        let b = [Shown {
            ours: false,
            ..b[0]
        }];
        assert_eq!(go(&b, 0, 0, &[]), None);
        assert!(go(&b, 0, 1, &[]).is_some());
        // Seule dans un docker : elle garde le sien quand il convient.
        let mut b = desk();
        b.push(Shown {
            own: true,
            alone: true,
            ..shown(9, 1, rc(0, 0, 300, 700))
        });
        assert_eq!(go(&b, 3, 1, &[]).unwrap()[1], (None, 9));
        // Jamais le docker des barres d'outils.
        let ban: Vec<i32> = (0..15).collect();
        assert_eq!(go(&desk(), 3, 1, &ban), None);
    }

    #[test]
    fn les_places_retenues_s_evitent() {
        let p = Prefs::parse(
            "[REAPER]\ndockerpprio3=0.05\n[REAPERdockpref]\ncp_studio_browser=0.5 4\nmixer=0.5 5\n",
        );
        let at_pos = |d: i32| if d == 7 { 3 } else { 0 };
        let d = plan(&desk(), &[1, 2], 3, 1, &p, &at_pos, &[]).unwrap();
        // 3 passe avant 2 ; 4 est a notre Browser, 5 au mixer ; 7 est deja
        // sur ce bord.
        assert_eq!(d[1], (None, 7));
    }

    #[test]
    fn la_moitie_de_la_voisine() {
        assert_eq!(shares(&[1000], 1, 0, 1000), [500, 500]);
        assert_eq!(shares(&[600, 400], 1, 0, 1000), [300, 300, 400]);
        assert_eq!(shares(&[600, 400], 2, 1, 1000), [600, 200, 200]);
        // Elle vient du meme bord : le reste grandit d'autant.
        assert_eq!(shares(&[400], 0, 0, 1000), [500, 500]);
    }
}
