//! LA DISPOSITION D'UNE VUE A PANNEAUX (la WorkStation) : un arbre de
//! decoupes (rangees, colonnes) dont les feuilles sont des groupes
//! d'onglets. Sans Windows : la vue demande ou va chaque panneau
//! ([`Layout::solve`]), ou tombe un onglet lache ([`zone_at`],
//! [`Layout::move_panel`]), et tire les coutures ([`Layout::drag_seam`]).
//! L'arbre s'ecrit en une ligne de texte ([`Layout::to_text`]) :
//!
//! `row(0.3:tabs(source,macros|0),0.45:col(0.7:tabs(constellation),0.3:tabs(seq)),0.25:tabs(mods))`
//!
//! Un nom de panneau : des minuscules, des chiffres, `_`. Un panneau n'est
//! jamais deux fois dans l'arbre.

use crate::pop::R;

/// Une decoupe : cote a cote (rangee) ou l'une sous l'autre (colonne).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    Row,
    Col,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Split { dir: Dir, kids: Vec<(f32, Node)> },
    Tabs { panels: Vec<String>, active: usize },
}

/// Ou un onglet lache tombe dans un groupe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    /// Dans le groupe (un onglet de plus).
    Center,
    Left,
    Right,
    Top,
    Bottom,
}

/// Un groupe pose : son rectangle, sa barre d'onglets, son contenu.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub path: Vec<usize>,
    pub rect: R,
    pub bar: R,
    pub content: R,
    pub panels: Vec<String>,
    pub active: usize,
}

/// Une couture entre deux enfants d'une decoupe : ce qu'il faut pour la
/// tirer.
#[derive(Clone, Debug, PartialEq)]
pub struct Seam {
    pub path: Vec<usize>,
    /// Entre l'enfant `i` et `i + 1`.
    pub i: usize,
    pub dir: Dir,
    pub rect: R,
    /// Le debut de l'enfant `i` et la place des deux (px, dans l'axe).
    start: f32,
    both: f32,
    mins: (f32, f32),
}

/// La disposition posee dans un rectangle.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Solved {
    pub groups: Vec<Group>,
    pub seams: Vec<Seam>,
}

impl Solved {
    /// Le groupe sous (x, y).
    pub fn group_at(&self, x: f32, y: f32) -> Option<&Group> {
        self.groups.iter().find(|g| g.rect.has(x, y))
    }

    /// La couture sous (x, y) (une marge de `slop` px de chaque cote).
    pub fn seam_at(&self, x: f32, y: f32, slop: f32) -> Option<&Seam> {
        self.seams.iter().find(|s| {
            let r = s.rect;
            x >= r.x - slop && x < r.x + r.w + slop && y >= r.y - slop && y < r.y + r.h + slop
        })
    }

    /// Le rectangle de contenu d'un panneau montre (l'onglet actif de son
    /// groupe).
    pub fn content_of(&self, panel: &str) -> Option<R> {
        self.groups
            .iter()
            .find(|g| g.panels.get(g.active).is_some_and(|p| p == panel))
            .map(|g| g.content)
    }
}

/// Ou tombe un onglet lache en (x, y) sur un groupe : sa barre ou son
/// centre = dedans ; un bord (un quart) = a cote.
pub fn zone_at(g: &Group, x: f32, y: f32) -> Zone {
    if g.bar.has(x, y) {
        return Zone::Center;
    }
    let r = g.content;
    let (fx, fy) = ((x - r.x) / r.w.max(1.0), (y - r.y) / r.h.max(1.0));
    let edge = [
        (fx, Zone::Left),
        (1.0 - fx, Zone::Right),
        (fy, Zone::Top),
        (1.0 - fy, Zone::Bottom),
    ]
    .into_iter()
    .filter(|(d, _)| *d < 0.25)
    .min_by(|a, b| a.0.total_cmp(&b.0));
    edge.map_or(Zone::Center, |e| e.1)
}

/// La place que demande un panneau : (largeur, hauteur) minimales.
pub type MinOf<'a> = &'a dyn Fn(&str) -> (f32, f32);

#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub root: Node,
}

impl Node {
    fn tabs(panels: &[&str]) -> Node {
        Node::Tabs {
            panels: panels.iter().map(|s| s.to_string()).collect(),
            active: 0,
        }
    }

    fn min(&self, m: MinOf, bar: f32, seam: f32) -> (f32, f32) {
        match self {
            Node::Tabs { panels, .. } => {
                let (w, h) = panels
                    .iter()
                    .map(|p| m(p))
                    .fold((0f32, 0f32), |a, b| (a.0.max(b.0), a.1.max(b.1)));
                (w, h + bar)
            }
            Node::Split { dir, kids } => {
                let mins: Vec<(f32, f32)> = kids.iter().map(|k| k.1.min(m, bar, seam)).collect();
                let gaps = seam * kids.len().saturating_sub(1) as f32;
                match dir {
                    Dir::Row => (
                        mins.iter().map(|x| x.0).sum::<f32>() + gaps,
                        mins.iter().map(|x| x.1).fold(0.0, f32::max),
                    ),
                    Dir::Col => (
                        mins.iter().map(|x| x.0).fold(0.0, f32::max),
                        mins.iter().map(|x| x.1).sum::<f32>() + gaps,
                    ),
                }
            }
        }
    }

    fn find(&self, panel: &str, path: &mut Vec<usize>) -> bool {
        match self {
            Node::Tabs { panels, .. } => panels.iter().any(|p| p == panel),
            Node::Split { kids, .. } => {
                for (i, k) in kids.iter().enumerate() {
                    path.push(i);
                    if k.1.find(panel, path) {
                        return true;
                    }
                    path.pop();
                }
                false
            }
        }
    }

    fn at_mut(&mut self, path: &[usize]) -> Option<&mut Node> {
        match path.split_first() {
            None => Some(self),
            Some((&i, rest)) => match self {
                Node::Split { kids, .. } => kids.get_mut(i)?.1.at_mut(rest),
                Node::Tabs { .. } => None,
            },
        }
    }

    /// Les groupes vides partent, une decoupe d'un seul enfant le devient,
    /// une decoupe dans une decoupe du meme sens s'y fond.
    fn normalize(&mut self) {
        if let Node::Split { dir, kids } = self {
            for k in kids.iter_mut() {
                k.1.normalize();
            }
            kids.retain(|k| !matches!(&k.1, Node::Tabs { panels, .. } if panels.is_empty()));
            kids.retain(|k| !matches!(&k.1, Node::Split { kids, .. } if kids.is_empty()));
            let d = *dir;
            let mut flat: Vec<(f32, Node)> = Vec::new();
            for (w, k) in std::mem::take(kids) {
                match k {
                    Node::Split { dir: kd, kids: sub } if kd == d => {
                        let tot: f32 = sub.iter().map(|x| x.0).sum::<f32>().max(1e-6);
                        flat.extend(sub.into_iter().map(|(sw, n)| (w * sw / tot, n)));
                    }
                    other => flat.push((w, other)),
                }
            }
            *kids = flat;
            if kids.len() == 1 {
                let only = kids.pop().map(|k| k.1);
                if let Some(n) = only {
                    *self = n;
                }
            }
        }
        if let Node::Tabs { panels, active } = self {
            if *active >= panels.len() {
                *active = panels.len().saturating_sub(1);
            }
        }
    }

    fn write(&self, out: &mut String) {
        match self {
            Node::Tabs { panels, active } => {
                out.push_str("tabs(");
                out.push_str(&panels.join(","));
                if *active > 0 {
                    out.push_str(&format!("|{active}"));
                }
                out.push(')');
            }
            Node::Split { dir, kids } => {
                out.push_str(if *dir == Dir::Row { "row(" } else { "col(" });
                for (i, (w, k)) in kids.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    out.push_str(&format!("{}:", (w * 1000.0).round() / 1000.0));
                    k.write(out);
                }
                out.push(')');
            }
        }
    }
}

/// Le lecteur de la ligne de texte.
struct Rd<'a> {
    s: &'a [u8],
    i: usize,
}

impl Rd<'_> {
    fn eat(&mut self, t: &str) -> bool {
        if self.s[self.i..].starts_with(t.as_bytes()) {
            self.i += t.len();
            true
        } else {
            false
        }
    }

    fn word(&mut self) -> String {
        let a = self.i;
        while self.i < self.s.len()
            && (self.s[self.i].is_ascii_alphanumeric()
                || self.s[self.i] == b'_'
                || self.s[self.i] == b'.')
        {
            self.i += 1;
        }
        String::from_utf8_lossy(&self.s[a..self.i]).into_owned()
    }

    fn node(&mut self, depth: usize) -> Option<Node> {
        if depth > 16 {
            return None;
        }
        if self.eat("tabs(") {
            let mut panels = Vec::new();
            let mut active = 0;
            loop {
                let w = self.word();
                if w.is_empty() || w.contains('.') {
                    return None;
                }
                panels.push(w);
                if self.eat(",") {
                    continue;
                }
                if self.eat("|") {
                    active = self.word().parse().ok()?;
                }
                break;
            }
            self.eat(")").then_some(Node::Tabs { panels, active })
        } else {
            let dir = if self.eat("row(") {
                Dir::Row
            } else if self.eat("col(") {
                Dir::Col
            } else {
                return None;
            };
            let mut kids = Vec::new();
            loop {
                let w: f32 = self.word().parse().ok()?;
                if !self.eat(":") || !(w.is_finite() && w > 0.0) {
                    return None;
                }
                kids.push((w, self.node(depth + 1)?));
                if !self.eat(",") {
                    break;
                }
            }
            (self.eat(")") && !kids.is_empty()).then_some(Node::Split { dir, kids })
        }
    }
}

/// Les trois tailles de la WorkStation (design du 20 decembre), en pixels
/// logiques : sous `WS_MID` petite, sous `WS_WIDE` moyenne, au-dela large.
pub const WS_MID: f32 = 900.0;
pub const WS_WIDE: f32 = 1300.0;

/// La classe de taille d'une largeur logique : 0 petite, 1 moyenne, 2 large.
pub fn ws_class(w: f32) -> usize {
    if w >= WS_WIDE {
        2
    } else if w >= WS_MID {
        1
    } else {
        0
    }
}

impl Layout {
    /// La disposition par defaut d'une classe de taille (le design du 20
    /// decembre) : le pad et les modulateurs toujours visibles ; le
    /// sequenceur, la Source, les effets et les macros partagent le centre
    /// en onglets, sauf en grand ou le sequenceur a le haut du centre pour
    /// lui. Petite : le pad passe en onglet avec les modulateurs.
    pub fn workstation_for(class: usize) -> Layout {
        let t = match class {
            2 => {
                "col(0.93:row(0.21:tabs(constellation),0.59:col(0.6:tabs(seq,chords),0.4:tabs(source,fx,macros)),0.2:tabs(mods)),0.07:tabs(keys))"
            }
            1 => {
                "row(0.235:tabs(constellation),0.525:tabs(seq,chords,source,fx,macros,keys),0.24:tabs(mods))"
            }
            _ => "row(0.69:tabs(seq,chords,source,fx,macros,keys),0.31:tabs(mods,constellation))",
        };
        Layout::from_text(t).unwrap_or_else(Layout::workstation)
    }

    /// La disposition d'avant le design : celle d'avant la WorkStation (la
    /// Constellation et les macros a gauche, les effets, la Source et le
    /// sequenceur en onglets au centre sur le clavier, les modulateurs a
    /// droite). Chaque panneau se deplace ensuite.
    pub fn workstation() -> Layout {
        Layout::from_text(
            "row(0.27:tabs(constellation,macros),0.47:col(0.9:tabs(fx,source,seq),0.1:tabs(keys)),0.26:tabs(mods))",
        )
        .unwrap_or(Layout {
            root: Node::tabs(&["fx"]),
        })
    }

    /// La disposition de la maquette du 20 decembre : tout a la fois (la
    /// Source et les macros, la Constellation et le sequenceur, les
    /// modulateurs ; dessous les effets et le clavier).
    pub fn workstation_wide() -> Layout {
        Layout::from_text(
            "col(0.72:row(0.3:col(0.72:tabs(source),0.28:tabs(macros)),0.44:col(0.72:tabs(constellation),0.28:tabs(seq)),0.26:tabs(mods)),0.18:tabs(fx),0.1:tabs(keys))",
        )
        .unwrap_or_else(Layout::workstation)
    }

    pub fn to_text(&self) -> String {
        let mut s = String::new();
        self.root.write(&mut s);
        s
    }

    /// Relit une ligne de [`Layout::to_text`] ; rien si elle est fausse ou
    /// nomme un panneau deux fois.
    pub fn from_text(s: &str) -> Option<Layout> {
        let s: String = s.chars().filter(|c| !c.is_whitespace()).collect();
        let mut rd = Rd {
            s: s.as_bytes(),
            i: 0,
        };
        let root = rd.node(0)?;
        if rd.i != s.len() {
            return None;
        }
        let mut l = Layout { root };
        let all = l.panels();
        let mut seen = std::collections::HashSet::new();
        if !all.iter().all(|p| seen.insert(p.clone())) {
            return None;
        }
        l.root.normalize();
        Some(l)
    }

    /// Les panneaux, dans l'ordre de l'arbre.
    pub fn panels(&self) -> Vec<String> {
        fn walk(n: &Node, out: &mut Vec<String>) {
            match n {
                Node::Tabs { panels, .. } => out.extend(panels.iter().cloned()),
                Node::Split { kids, .. } => kids.iter().for_each(|k| walk(&k.1, out)),
            }
        }
        let mut out = Vec::new();
        walk(&self.root, &mut out);
        out
    }

    pub fn has(&self, panel: &str) -> bool {
        self.root.find(panel, &mut Vec::new())
    }

    /// Le panneau est a l'ecran (l'onglet actif de son groupe).
    pub fn shows(&self, panel: &str) -> bool {
        fn walk(n: &Node, p: &str) -> bool {
            match n {
                Node::Tabs { panels, active } => panels.get(*active).is_some_and(|x| x == p),
                Node::Split { kids, .. } => kids.iter().any(|k| walk(&k.1, p)),
            }
        }
        walk(&self.root, panel)
    }

    /// Un panneau neuf entre dans une disposition d'avant lui : un onglet
    /// juste apres `after`, sans rien montrer ni deplacer d'autre.
    pub fn slip(&mut self, panel: &str, after: &str) {
        let mut path = Vec::new();
        if self.has(panel) || !self.root.find(after, &mut path) {
            return;
        }
        if let Some(Node::Tabs { panels, active }) = self.root.at_mut(&path) {
            if let Some(i) = panels.iter().position(|p| p == after) {
                panels.insert(i + 1, panel.to_string());
                if *active > i {
                    *active += 1;
                }
            }
        }
    }

    /// Montre un panneau (l'onglet actif de son groupe).
    pub fn activate(&mut self, panel: &str) -> bool {
        let mut path = Vec::new();
        if !self.root.find(panel, &mut path) {
            return false;
        }
        if let Some(Node::Tabs { panels, active }) = self.root.at_mut(&path) {
            if let Some(i) = panels.iter().position(|p| p == panel) {
                *active = i;
                return true;
            }
        }
        false
    }

    /// Retire un panneau de l'arbre (fermer un panneau ne detruit rien :
    /// l'appelant le garde de cote).
    pub fn remove(&mut self, panel: &str) -> bool {
        let mut path = Vec::new();
        if !self.root.find(panel, &mut path) {
            return false;
        }
        // Le dernier panneau reste : une vue n'est jamais vide.
        if self.panels().len() <= 1 {
            return false;
        }
        if let Some(Node::Tabs { panels, active }) = self.root.at_mut(&path) {
            if let Some(i) = panels.iter().position(|p| p == panel) {
                panels.remove(i);
                if *active > i || *active >= panels.len() {
                    *active = active.saturating_sub(1);
                }
            }
        }
        self.root.normalize();
        true
    }

    /// Ajoute un panneau absent : un onglet du groupe de `beside` (ou du
    /// premier groupe), montre.
    pub fn add(&mut self, panel: &str, beside: Option<&str>) {
        if self.has(panel) {
            self.activate(panel);
            return;
        }
        let anchor = beside
            .filter(|b| self.has(b))
            .map(str::to_string)
            .or_else(|| self.panels().first().cloned());
        let Some(a) = anchor else {
            self.root = Node::tabs(&[panel]);
            return;
        };
        let mut path = Vec::new();
        self.root.find(&a, &mut path);
        if let Some(Node::Tabs { panels, active }) = self.root.at_mut(&path) {
            panels.push(panel.to_string());
            *active = panels.len() - 1;
        }
    }

    /// Un onglet lache sur le groupe qui montre `onto` : dedans, ou a cote
    /// (un nouveau groupe, la place du groupe partagee en deux).
    pub fn move_panel(&mut self, panel: &str, onto: &str, zone: Zone) -> bool {
        if panel == onto && zone == Zone::Center {
            return false;
        }
        if !self.has(panel) || !self.has(onto) {
            return false;
        }
        // Seul dans son groupe et lache a cote de lui-meme : rien ne change.
        let mut pp = Vec::new();
        self.root.find(panel, &mut pp);
        let mut po = Vec::new();
        self.root.find(onto, &mut po);
        let alone =
            matches!(self.root.at_mut(&pp), Some(Node::Tabs { panels, .. }) if panels.len() == 1);
        if pp == po && (zone == Zone::Center || alone) {
            return false;
        }
        // Le retirer, puis retrouver le groupe d'arrivee (les chemins ont pu
        // changer).
        if let Some(Node::Tabs { panels, active }) = self.root.at_mut(&pp) {
            panels.retain(|p| p != panel);
            if *active >= panels.len() {
                *active = panels.len().saturating_sub(1);
            }
        }
        self.root.normalize();
        let mut path = Vec::new();
        if !self.root.find(onto, &mut path) {
            return false;
        }
        let Some(target) = self.root.at_mut(&path) else {
            return false;
        };
        match zone {
            Zone::Center => {
                if let Node::Tabs { panels, active } = target {
                    panels.push(panel.to_string());
                    *active = panels.len() - 1;
                }
            }
            z => {
                let dir = if matches!(z, Zone::Left | Zone::Right) {
                    Dir::Row
                } else {
                    Dir::Col
                };
                let old = std::mem::replace(target, Node::tabs(&[]));
                let new = Node::tabs(&[panel]);
                let kids = if matches!(z, Zone::Left | Zone::Top) {
                    vec![(0.5, new), (0.5, old)]
                } else {
                    vec![(0.5, old), (0.5, new)]
                };
                *target = Node::Split { dir, kids };
            }
        }
        self.root.normalize();
        true
    }

    /// Pose l'arbre dans `r` : chaque groupe a sa barre d'onglets (`bar`
    /// px) et les coutures font `seam` px. Les places suivent les poids,
    /// jamais sous le minimum d'un panneau (tant que la place le permet).
    pub fn solve(&self, r: R, min: MinOf, bar: f32, seam: f32) -> Solved {
        let mut out = Solved::default();
        let mut path = Vec::new();
        place(&self.root, r, min, bar, seam, &mut path, &mut out);
        out
    }

    /// Les deux voisins d'une couture a la meme taille (le double-clic),
    /// chacun au moins a son minimum.
    pub fn even_seam(&mut self, s: &Seam) {
        self.drag_seam(s, s.start + s.both / 2.0);
    }

    /// Une couture tiree jusqu'a `pos` (px, dans son axe) : les deux
    /// voisins se partagent leur place, chacun au moins a son minimum.
    pub fn drag_seam(&mut self, s: &Seam, pos: f32) {
        let Some(Node::Split { kids, .. }) = self.root.at_mut(&s.path) else {
            return;
        };
        if s.i + 1 >= kids.len() {
            return;
        }
        let both = s.both.max(1.0);
        let lo = s.mins.0.min(both);
        let hi = (both - s.mins.1).max(lo);
        let a = (pos - s.start).clamp(lo, hi);
        let tot = kids[s.i].0 + kids[s.i + 1].0;
        kids[s.i].0 = (tot * a / both).max(1e-3);
        kids[s.i + 1].0 = (tot - kids[s.i].0).max(1e-3);
    }
}

/// Les tailles des enfants d'une decoupe dans `avail` px : les poids, puis
/// les minimums respectes en prenant aux autres (au-dessus de leur
/// minimum) ; si la place manque, les minimums a l'echelle.
fn sizes(weights: &[f32], mins: &[f32], avail: f32) -> Vec<f32> {
    let n = weights.len();
    let total_min: f32 = mins.iter().sum();
    if total_min >= avail {
        let k = if total_min > 0.0 {
            avail / total_min
        } else {
            0.0
        };
        return mins.iter().map(|m| m * k).collect();
    }
    let wsum: f32 = weights.iter().sum::<f32>().max(1e-6);
    let mut size: Vec<f32> = weights.iter().map(|w| avail * w / wsum).collect();
    let mut fixed = vec![false; n];
    for _ in 0..n {
        let mut changed = false;
        for i in 0..n {
            if !fixed[i] && size[i] < mins[i] {
                size[i] = mins[i];
                fixed[i] = true;
                changed = true;
            }
        }
        if !changed {
            break;
        }
        let used: f32 = (0..n).filter(|&i| fixed[i]).map(|i| size[i]).sum();
        let free_w: f32 = (0..n)
            .filter(|&i| !fixed[i])
            .map(|i| weights[i])
            .sum::<f32>()
            .max(1e-6);
        let rest = (avail - used).max(0.0);
        for i in 0..n {
            if !fixed[i] {
                size[i] = rest * weights[i] / free_w;
            }
        }
    }
    size
}

fn place(n: &Node, r: R, min: MinOf, bar: f32, seam: f32, path: &mut Vec<usize>, out: &mut Solved) {
    match n {
        Node::Tabs { panels, active } => {
            let bar_r = R::new(r.x, r.y, r.w, bar.min(r.h));
            out.groups.push(Group {
                path: path.clone(),
                rect: r,
                bar: bar_r,
                content: R::new(r.x, r.y + bar_r.h, r.w, (r.h - bar_r.h).max(0.0)),
                panels: panels.clone(),
                active: (*active).min(panels.len().saturating_sub(1)),
            });
        }
        Node::Split { dir, kids } => {
            let row = *dir == Dir::Row;
            let gaps = seam * kids.len().saturating_sub(1) as f32;
            let avail = (if row { r.w } else { r.h } - gaps).max(0.0);
            let mins: Vec<f32> = kids
                .iter()
                .map(|k| {
                    let m = k.1.min(min, bar, seam);
                    if row { m.0 } else { m.1 }
                })
                .collect();
            let weights: Vec<f32> = kids.iter().map(|k| k.0).collect();
            let sz = sizes(&weights, &mins, avail);
            let mut at = if row { r.x } else { r.y };
            for (i, (k, s)) in kids.iter().zip(&sz).enumerate() {
                let kr = if row {
                    R::new(at, r.y, *s, r.h)
                } else {
                    R::new(r.x, at, r.w, *s)
                };
                path.push(i);
                place(&k.1, kr, min, bar, seam, path, out);
                path.pop();
                at += s;
                if i + 1 < kids.len() {
                    let next = sz[i + 1];
                    out.seams.push(Seam {
                        path: path.clone(),
                        i,
                        dir: *dir,
                        rect: if row {
                            R::new(at, r.y, seam, r.h)
                        } else {
                            R::new(r.x, at, r.w, seam)
                        },
                        start: at - s,
                        both: s + next,
                        mins: (mins[i], mins[i + 1]),
                    });
                    at += seam;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn min(p: &str) -> (f32, f32) {
        match p {
            "mods" => (240.0, 200.0),
            "keys" => (200.0, 60.0),
            _ => (120.0, 80.0),
        }
    }

    #[test]
    fn la_ligne_de_texte_se_relit() {
        let d = Layout::workstation();
        assert_eq!(d.panels().len(), 7);
        assert!(
            d.to_text()
                .starts_with("row(0.27:tabs(constellation,macros)")
        );
        let l = Layout::workstation_wide();
        let t = l.to_text();
        assert!(t.starts_with("col(0.72:row("), "{t}");
        assert_eq!(Layout::from_text(&t), Some(l.clone()));
        assert_eq!(
            l.panels(),
            vec![
                "source",
                "macros",
                "constellation",
                "seq",
                "mods",
                "fx",
                "keys"
            ]
        );
        // Fausse, ou un panneau deux fois : rien.
        assert!(Layout::from_text("row(1:tabs(a),1:tabs(a))").is_none());
        assert!(Layout::from_text("row(1:tabs(a)").is_none());
        assert!(Layout::from_text("tabs()").is_none());
        // Un groupe actif garde son onglet.
        let l = Layout::from_text("row(1:tabs(a,b|1),2:tabs(c))").unwrap();
        assert_eq!(l.to_text(), "row(1:tabs(a,b|1),2:tabs(c))");
    }

    #[test]
    fn chaque_panneau_a_sa_place_et_son_minimum() {
        let d = Layout::workstation();
        assert_eq!(d.panels().len(), 7);
        assert!(
            d.to_text()
                .starts_with("row(0.27:tabs(constellation,macros)")
        );
        let l = Layout::workstation_wide();
        let s = l.solve(R::new(0.0, 0.0, 1400.0, 880.0), &min, 28.0, 4.0);
        assert_eq!(s.groups.len(), 7);
        let c = s.content_of("constellation").unwrap();
        let m = s.content_of("mods").unwrap();
        assert!(c.w > m.w && m.w >= 240.0, "{c:?} {m:?}");
        // Les groupes ne se chevauchent pas et tiennent dans la vue.
        for (i, a) in s.groups.iter().enumerate() {
            assert!(a.rect.x >= 0.0 && a.rect.right() <= 1400.5 && a.rect.bottom() <= 880.5);
            for b in &s.groups[i + 1..] {
                let ov = a.rect.x < b.rect.right() - 0.5
                    && b.rect.x < a.rect.right() - 0.5
                    && a.rect.y < b.rect.bottom() - 0.5
                    && b.rect.y < a.rect.bottom() - 0.5;
                assert!(!ov, "{a:?} {b:?}");
            }
        }
        // Une vue etroite : les modulateurs gardent leur minimum.
        let s = l.solve(R::new(0.0, 0.0, 700.0, 880.0), &min, 28.0, 4.0);
        assert!(s.content_of("mods").unwrap().w >= 239.0);
    }

    #[test]
    fn les_deux_voisins_d_une_couture_a_la_meme_taille() {
        let r = R::new(0.0, 0.0, 1008.0, 400.0);
        let mut l = Layout::from_text("row(1:tabs(a),5:tabs(b),2:tabs(c))").unwrap();
        let w = |l: &Layout, p: &str| l.solve(r, &min, 28.0, 4.0).content_of(p).unwrap().w;
        let c = w(&l, "c");
        let seam = l.solve(r, &min, 28.0, 4.0).seams[0].clone();
        l.even_seam(&seam);
        assert!((w(&l, "a") - w(&l, "b")).abs() < 0.5, "{}", l.to_text());
        assert!((w(&l, "c") - c).abs() < 0.5, "le troisieme ne bouge pas");
        // La moitie ne suffit pas a l'un : il garde son minimum.
        let r = R::new(0.0, 0.0, 404.0, 400.0);
        let mut l = Layout::from_text("row(3:tabs(a),1:tabs(mods))").unwrap();
        let s = l.solve(r, &min, 28.0, 4.0);
        l.even_seam(&s.seams[0].clone());
        let s = l.solve(r, &min, 28.0, 4.0);
        assert!((s.content_of("mods").unwrap().w - 240.0).abs() < 0.5);
        assert!((s.content_of("a").unwrap().w - 160.0).abs() < 0.5);
    }

    #[test]
    fn une_couture_se_tire_sans_passer_les_minimums() {
        let mut l = Layout::from_text("row(1:tabs(a),1:tabs(mods))").unwrap();
        let r = R::new(0.0, 0.0, 1000.0, 400.0);
        let s = l.solve(r, &min, 28.0, 4.0);
        let seam = s.seam_at(498.0, 100.0, 3.0).unwrap().clone();
        l.drag_seam(&seam, 300.0);
        let s = l.solve(r, &min, 28.0, 4.0);
        assert!((s.content_of("a").unwrap().w - 300.0).abs() < 1.0);
        // Trop loin : les modulateurs gardent 240 px.
        let seam = s.seams[0].clone();
        l.drag_seam(&seam, 990.0);
        let s = l.solve(r, &min, 28.0, 4.0);
        assert!((s.content_of("mods").unwrap().w - 240.0).abs() < 1.0);
    }

    #[test]
    fn un_onglet_lache_change_de_groupe_ou_partage_la_place() {
        let mut l = Layout::workstation_wide();
        // Les macros rejoignent les modulateurs : la colonne de gauche
        // n'a plus qu'un groupe, et se fond.
        assert!(l.move_panel("macros", "mods", Zone::Center));
        assert!(
            l.to_text().contains("tabs(mods,macros|1)"),
            "{}",
            l.to_text()
        );
        assert!(l.to_text().contains("0.3:tabs(source)"), "{}", l.to_text());
        // Le sequenceur a droite de la Source : une rangee dans la rangee
        // se fond (trois voisins).
        assert!(l.move_panel("seq", "source", Zone::Right));
        let t = l.to_text();
        assert!(t.contains("tabs(source),0.15:tabs(seq)"), "{t}");
        // Le clavier au-dessus des effets : une colonne dans la colonne.
        assert!(l.move_panel("keys", "fx", Zone::Top));
        assert_eq!(l.panels().len(), 7);
        // Lache sur lui-meme : rien.
        assert!(!l.move_panel("fx", "fx", Zone::Center));
        assert!(!l.move_panel("fx", "fx", Zone::Left));
        // Ferme puis rouvert a cote des effets.
        assert!(l.remove("keys"));
        assert!(!l.has("keys"));
        l.add("keys", Some("fx"));
        assert!(l.to_text().contains("tabs(fx,keys|1)"), "{}", l.to_text());
        assert_eq!(Layout::from_text(&l.to_text()), Some(l));
    }

    #[test]
    fn la_zone_du_lacher() {
        let s = Layout::from_text("tabs(a)").unwrap().solve(
            R::new(0.0, 0.0, 400.0, 328.0),
            &min,
            28.0,
            4.0,
        );
        let g = &s.groups[0];
        assert_eq!(zone_at(g, 200.0, 10.0), Zone::Center);
        assert_eq!(zone_at(g, 200.0, 180.0), Zone::Center);
        assert_eq!(zone_at(g, 20.0, 180.0), Zone::Left);
        assert_eq!(zone_at(g, 390.0, 180.0), Zone::Right);
        assert_eq!(zone_at(g, 200.0, 40.0), Zone::Top);
        assert_eq!(zone_at(g, 200.0, 320.0), Zone::Bottom);
    }
}
