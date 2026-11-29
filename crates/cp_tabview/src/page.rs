//! Le mode Pages : la mise en page d'une guitare entiere, faite par Cedric
//! sur la feuille, retenue avec la guitare, et exportee telle quelle.
//!
//! Ici : ses reglages ([`PageSetup`], le panneau et les coupes), le papier
//! d'un rendu ([`Paper`]) et ce que le rendu dit de ses pages ([`Layout`]) :
//! ou sont les systemes, leurs barres, leurs notes. L'ecran et le PDF sont
//! dessines par le meme code (`print.rs`), sur le meme plan (calcule une
//! fois, a 300 DPI) : ce que l'ecran montre est ce que le PDF ecrit.

use std::collections::BTreeSet;

use crate::{Lane, Lanes};

/// Les reglages de la page d'une guitare, et les coupes posees a la main.
/// Une coupe tient a un numero de mesure (une note corrigee ne la defait
/// pas) ; en jeu libre, a un instant (en noires du projet).
#[derive(Clone, Debug, PartialEq)]
pub struct PageSetup {
    /// Letter (sinon A4).
    pub letter: bool,
    pub landscape: bool,
    /// Les portees ecrites : la partition, la tab.
    pub score: bool,
    pub tab: bool,
    /// L'echelle des portees (1 : la taille d'origine).
    pub size: f32,
    /// La marge, en millimetres.
    pub margin: f32,
    /// L'air entre deux systemes (1 : celui d'origine).
    pub spacing: f32,
    /// Les mesures par ligne (0 : celles que la ligne tient).
    pub per_line: u8,
    pub repeats: bool,
    pub title: String,
    pub subtitle: String,
    pub composer: String,
    /// Les mesures qui ouvrent une ligne (posees a la main).
    pub breaks: BTreeSet<i64>,
    /// Les mesures qui n'ouvrent jamais une ligne (une ligne recollee).
    pub joins: BTreeSet<i64>,
    /// Les mesures qui ouvrent une page.
    pub page_breaks: BTreeSet<i64>,
    /// En jeu libre : les instants qui ouvrent une ligne, une page.
    pub free_breaks: Vec<f64>,
    pub free_page_breaks: Vec<f64>,
}

impl Default for PageSetup {
    fn default() -> Self {
        PageSetup {
            letter: false,
            landscape: false,
            score: true,
            tab: true,
            size: 1.0,
            margin: 15.0,
            spacing: 1.0,
            per_line: 0,
            repeats: true,
            title: String::new(),
            subtitle: String::new(),
            composer: String::new(),
            breaks: BTreeSet::new(),
            joins: BTreeSet::new(),
            page_breaks: BTreeSet::new(),
            free_breaks: Vec::new(),
            free_page_breaks: Vec::new(),
        }
    }
}

/// Un instant de jeu libre, arrondi (deux coupes au meme endroit n'en font
/// qu'une).
pub fn free_q(q: f64) -> f64 {
    (q * 960.0).round() / 960.0
}

impl PageSetup {
    /// Les portees que la piste montre (les deux si elle n'en montre aucune).
    pub fn of_lanes(lanes: Lanes) -> PageSetup {
        let (mut score, mut tab) = (lanes.on(Lane::Score), lanes.on(Lane::Tab));
        if !score && !tab {
            (score, tab) = (true, true);
        }
        PageSetup {
            score,
            tab,
            ..PageSetup::default()
        }
    }

    /// Les portees a ecrire (jamais aucune).
    pub fn staves(&self) -> (bool, bool) {
        if !self.score && !self.tab {
            (true, true)
        } else {
            (self.score, self.tab)
        }
    }

    /// Le papier de ce reglage, a `dpi`.
    pub fn paper(&self, dpi: f32) -> Paper {
        let (w, h) = if self.letter {
            (215.9, 279.4)
        } else {
            (210.0, 297.0)
        };
        let (w_mm, h_mm) = if self.landscape { (h, w) } else { (w, h) };
        Paper {
            dpi,
            w_mm,
            h_mm,
            k: self.size.clamp(0.5, 1.6),
            margin: self.margin.clamp(5.0, 35.0),
            gap: self.spacing.clamp(0.3, 4.0),
        }
    }

    /// Plus aucune coupe a la main : le moteur reprend la main.
    pub fn clear_layout(&mut self) {
        self.breaks.clear();
        self.joins.clear();
        self.page_breaks.clear();
        self.free_breaks.clear();
        self.free_page_breaks.clear();
    }

    /// Des coupes a la main ?
    pub fn has_layout(&self) -> bool {
        !(self.breaks.is_empty()
            && self.joins.is_empty()
            && self.page_breaks.is_empty()
            && self.free_breaks.is_empty()
            && self.free_page_breaks.is_empty())
    }

    /// Une ligne s'ouvre a la mesure `m`.
    pub fn cut(&mut self, m: i64) {
        self.joins.remove(&m);
        self.breaks.insert(m);
    }

    /// La ligne qui s'ouvrait a `m` est recollee a la precedente (sa page
    /// aussi).
    pub fn join(&mut self, m: i64) {
        self.breaks.remove(&m);
        self.page_breaks.remove(&m);
        self.joins.insert(m);
    }

    /// Une page s'ouvre a `m` (ou plus) ; une page qui s'y ouvre ouvre aussi
    /// sa ligne.
    pub fn toggle_page(&mut self, m: i64) {
        if !self.page_breaks.remove(&m) {
            self.page_breaks.insert(m);
            self.cut(m);
        }
    }

    /// En jeu libre : une ligne s'ouvre a l'instant `q` (ou plus).
    pub fn toggle_free_cut(&mut self, q: f64) {
        let q = free_q(q);
        if let Some(k) = self.free_breaks.iter().position(|&x| (x - q).abs() < 1e-6) {
            self.free_breaks.remove(k);
            self.free_page_breaks.retain(|&x| (x - q).abs() >= 1e-6);
        } else {
            self.free_breaks.push(q);
            self.free_breaks.sort_by(f64::total_cmp);
        }
    }

    pub fn toggle_free_page(&mut self, q: f64) {
        let q = free_q(q);
        if let Some(k) = self
            .free_page_breaks
            .iter()
            .position(|&x| (x - q).abs() < 1e-6)
        {
            self.free_page_breaks.remove(k);
        } else {
            self.free_page_breaks.push(q);
            self.free_page_breaks.sort_by(f64::total_cmp);
            if !self.free_breaks.iter().any(|&x| (x - q).abs() < 1e-6) {
                self.free_breaks.push(q);
                self.free_breaks.sort_by(f64::total_cmp);
            }
        }
    }

    /// Le texte rangé avec la guitare : une cle par ligne (`cle<TAB>valeur`).
    pub fn to_text(&self) -> String {
        let b = |v: bool| if v { "1" } else { "0" };
        let set = |s: &BTreeSet<i64>| {
            s.iter()
                .map(|m| m.to_string())
                .collect::<Vec<_>>()
                .join(",")
        };
        let qs = |v: &[f64]| {
            v.iter()
                .map(|q| format!("{q}"))
                .collect::<Vec<_>>()
                .join(",")
        };
        let one = |s: &str| s.replace(['\t', '\n', '\r'], " ");
        format!(
            "v\t1\npaper\t{}\nland\t{}\nscore\t{}\ntab\t{}\nsize\t{}\nmargin\t{}\nspacing\t{}\nper\t{}\nrep\t{}\ntitle\t{}\nsub\t{}\ncomp\t{}\nbr\t{}\njo\t{}\npb\t{}\nfbr\t{}\nfpb\t{}\n",
            if self.letter { "letter" } else { "a4" },
            b(self.landscape),
            b(self.score),
            b(self.tab),
            self.size,
            self.margin,
            self.spacing,
            self.per_line,
            b(self.repeats),
            one(&self.title),
            one(&self.subtitle),
            one(&self.composer),
            set(&self.breaks),
            set(&self.joins),
            set(&self.page_breaks),
            qs(&self.free_breaks),
            qs(&self.free_page_breaks),
        )
    }

    /// Le meme texte sur une ligne (`cle=valeur|...`), pour la piste de
    /// REAPER : `%`, `|` et les fins de ligne d'une valeur sont echappes.
    pub fn to_line(&self) -> String {
        self.to_text()
            .lines()
            .filter_map(|l| l.split_once('\t'))
            .map(|(k, v)| {
                let v = v
                    .replace('%', "%25")
                    .replace('|', "%7C")
                    .replace('\n', "%0A");
                format!("{k}={v}")
            })
            .collect::<Vec<_>>()
            .join("|")
    }

    pub fn from_line(s: &str, base: &PageSetup) -> PageSetup {
        let text: String = s
            .split('|')
            .filter_map(|kv| kv.split_once('='))
            .map(|(k, v)| {
                let v = v
                    .replace("%0A", " ")
                    .replace("%7C", "|")
                    .replace("%25", "%");
                format!("{k}\t{v}\n")
            })
            .collect();
        PageSetup::from_text(&text, base)
    }

    /// Relu ; ce qui manque ou ne se lit pas garde sa valeur de `base`.
    pub fn from_text(s: &str, base: &PageSetup) -> PageSetup {
        let mut p = base.clone();
        let set = |v: &str| -> BTreeSet<i64> {
            v.split(',')
                .filter_map(|x| x.trim().parse::<i64>().ok())
                .filter(|&m| m >= 0)
                .collect()
        };
        let qs = |v: &str| -> Vec<f64> {
            let mut out: Vec<f64> = v
                .split(',')
                .filter_map(|x| x.trim().parse::<f64>().ok())
                .filter(|q| q.is_finite())
                .map(free_q)
                .collect();
            out.sort_by(f64::total_cmp);
            out.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
            out
        };
        let num = |v: &str, lo: f32, hi: f32, d: f32| {
            v.trim()
                .parse::<f32>()
                .ok()
                .filter(|x| x.is_finite())
                .map_or(d, |x| x.clamp(lo, hi))
        };
        for l in s.lines() {
            let Some((k, v)) = l.split_once('\t') else {
                continue;
            };
            match k {
                "paper" => p.letter = v.trim() == "letter",
                "land" => p.landscape = v.trim() == "1",
                "score" => p.score = v.trim() == "1",
                "tab" => p.tab = v.trim() == "1",
                "size" => p.size = num(v, 0.5, 1.6, base.size),
                "margin" => p.margin = num(v, 5.0, 35.0, base.margin),
                "spacing" => p.spacing = num(v, 0.3, 4.0, base.spacing),
                "per" => p.per_line = v.trim().parse::<u8>().map_or(0, |x| x.min(12)),
                "rep" => p.repeats = v.trim() == "1",
                "title" => p.title = v.to_string(),
                "sub" => p.subtitle = v.to_string(),
                "comp" => p.composer = v.to_string(),
                "br" => p.breaks = set(v),
                "jo" => p.joins = set(v),
                "pb" => p.page_breaks = set(v),
                "fbr" => p.free_breaks = qs(v),
                "fpb" => p.free_page_breaks = qs(v),
                _ => {}
            }
        }
        p
    }
}

/// Le papier d'un rendu : sa resolution, sa taille, l'echelle des portees,
/// la marge, l'air entre les systemes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paper {
    pub dpi: f32,
    pub w_mm: f32,
    pub h_mm: f32,
    pub k: f32,
    pub margin: f32,
    pub gap: f32,
}

impl Paper {
    /// L'A4 d'origine, a 300 DPI.
    pub const A4: Paper = Paper {
        dpi: 300.0,
        w_mm: 210.0,
        h_mm: 297.0,
        k: 1.0,
        margin: 15.0,
        gap: 1.0,
    };

    pub fn w_px(&self) -> i32 {
        (self.w_mm / 25.4 * self.dpi).round() as i32
    }

    pub fn h_px(&self) -> i32 {
        (self.h_mm / 25.4 * self.dpi).round() as i32
    }

    /// La taille du PDF, en points.
    pub fn pt(&self) -> (f32, f32) {
        (self.w_mm / 25.4 * 72.0, self.h_mm / 25.4 * 72.0)
    }
}

/// Un systeme sur sa page (pixels du rendu).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SysGeo {
    /// Le haut et le bas de ses portees.
    pub top: f32,
    pub bot: f32,
    /// Son bord gauche (la marge) et la fin de sa derniere mesure.
    pub x0: f32,
    pub x1: f32,
    /// Ses mesures `m0..m1` (en jeu libre : ses colonnes).
    pub m0: i64,
    pub m1: i64,
    /// Le debut de chaque mesure, et la fin de la derniere (m1 - m0 + 1).
    pub bars: Vec<f32>,
    /// L'axe du temps (noires -> x) : la tete de lecture.
    pub pts: Vec<(f64, f32)>,
    /// En jeu libre : chaque colonne de notes (noires, x).
    pub cols: Vec<(f64, f32)>,
    /// Il s'ouvre sur une coupe posee a la main.
    pub manual: bool,
}

impl SysGeo {
    /// Le x d'un instant du systeme, s'il y est.
    pub fn x_of(&self, q: f64) -> Option<f32> {
        let p = &self.pts;
        if p.len() < 2 || q < p[0].0 - 1e-9 || q > p[p.len() - 1].0 + 1e-9 {
            return None;
        }
        let k = p.partition_point(|x| x.0 <= q).clamp(1, p.len() - 1);
        let (a, b) = (p[k - 1], p[k]);
        let t = if b.0 > a.0 {
            ((q - a.0) / (b.0 - a.0)) as f32
        } else {
            0.0
        };
        Some(a.1 + (b.1 - a.1) * t)
    }
}

/// Une note sur sa page : son cadre (x, y, l, h) et sa cle (`TNote::key`).
pub type NoteBox = ((f32, f32, f32, f32), (i64, i32));

/// Une page : ses systemes, ses notes (leur cadre et leur cle), et si elle
/// s'ouvre sur un saut de page pose a la main.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PageGeo {
    pub systems: Vec<SysGeo>,
    pub notes: Vec<NoteBox>,
    pub manual: bool,
}

/// Ce que le rendu dit de ses pages.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    pub pages: Vec<PageGeo>,
    /// La taille d'une page (pixels du rendu).
    pub w: f32,
    pub h: f32,
    pub measures: i64,
    pub systems: usize,
    pub free: bool,
}
