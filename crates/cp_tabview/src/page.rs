//! Le mode Pages : la mise en page d'une guitare entiere, faite par Cedric
//! sur la feuille, retenue avec la guitare, et exportee telle quelle.
//!
//! Ici : ses reglages ([`PageSetup`], le panneau, les coupes, les notes
//! placees a la main, l'air des lignes, les textes), le papier d'un rendu
//! ([`Paper`]) et ce que le rendu dit de ses pages ([`Layout`]) : ou sont
//! les systemes, leurs barres, leurs notes, leurs textes. L'ecran et le PDF
//! sont dessines par le meme code (`print.rs`), sur le meme plan (calcule
//! une fois, a 300 DPI) : ce que l'ecran montre est ce que le PDF ecrit.

use std::collections::{BTreeMap, BTreeSet};

use crate::{Lane, Lanes};

/// Deux instants rangés au 1/960 de noire sont le meme.
fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.6 / 960.0
}

/// Un texte pose sur la feuille. Il tient a un instant de la musique (il
/// suit sa ligne quand les coupes changent), decale de `(dx, dy)` depuis
/// cet instant et le haut de son systeme, a l'echelle des portees.
#[derive(Clone, Debug, PartialEq)]
pub struct PText {
    pub q: f64,
    pub dx: f32,
    pub dy: f32,
    pub text: String,
    /// Encadre (un nom de partie : Intro, A, Refrain).
    pub boxed: bool,
}

/// Les reglages de la page d'une guitare, et ce qui est pose a la main.
/// Une coupe tient a un numero de mesure (une note corrigee ne la defait
/// pas) ; en jeu libre, a un instant (en noires de la feuille).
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
    /// En jeu libre : les instants qui n'ouvrent jamais une ligne (des notes
    /// remontees a la ligne d'avant ; elle se resserre s'il le faut).
    pub free_joins: Vec<f64>,
    /// Les notes placees a la main : une colonne (l'instant de ses notes, sur
    /// la feuille) et sa place, de 0 (le debut) a 1 (la fin) de sa mesure (en
    /// mesures) ou de sa ligne (en jeu libre). Le temps ne change pas :
    /// seulement la place sur le papier. Rangees par instant.
    pub places: Vec<(f64, f32)>,
    /// En mesures : la largeur d'une mesure dans sa ligne (1 : celle du
    /// moteur ; la ligne garde sa longueur).
    pub widths: BTreeMap<i64, f32>,
    /// L'air en plus au-dessus d'une ligne (mm ; moins : plus serre), par ce
    /// qui l'ouvre : sa mesure, ou en jeu libre l'instant de sa premiere note.
    pub space: Vec<(f64, f32)>,
    /// Les textes poses sur la feuille.
    pub texts: Vec<PText>,
    /// Ce que la page montre : l'accord, le tempo (ou « ad lib. »), les
    /// numeros de mesure, les numeros de page.
    pub show_tuning: bool,
    pub show_tempo: bool,
    pub bar_numbers: bool,
    pub page_numbers: bool,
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
            free_joins: Vec::new(),
            places: Vec::new(),
            widths: BTreeMap::new(),
            space: Vec::new(),
            texts: Vec::new(),
            show_tuning: true,
            show_tempo: true,
            bar_numbers: true,
            page_numbers: true,
        }
    }
}

/// Un instant de jeu libre, arrondi (deux coupes au meme endroit n'en font
/// qu'une).
pub fn free_q(q: f64) -> f64 {
    (q * 960.0).round() / 960.0
}

/// Un texte sur une ligne de reglage : sans `%`, `;`, `:`, ni fin de ligne.
fn esc(s: &str) -> String {
    s.replace('%', "%25")
        .replace(';', "%3B")
        .replace(':', "%3A")
        .replace(['\t', '\n', '\r'], " ")
}

fn unesc(s: &str) -> String {
    s.replace("%3A", ":")
        .replace("%3B", ";")
        .replace("%25", "%")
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

    /// Plus rien de pose a la main (coupes, places, largeurs, air) : le
    /// moteur reprend la main. Les textes restent (ils sont du contenu).
    pub fn clear_layout(&mut self) {
        self.breaks.clear();
        self.joins.clear();
        self.page_breaks.clear();
        self.free_breaks.clear();
        self.free_page_breaks.clear();
        self.free_joins.clear();
        self.places.clear();
        self.widths.clear();
        self.space.clear();
    }

    /// Quelque chose de pose a la main ?
    pub fn has_layout(&self) -> bool {
        !(self.breaks.is_empty()
            && self.joins.is_empty()
            && self.page_breaks.is_empty()
            && self.free_breaks.is_empty()
            && self.free_page_breaks.is_empty()
            && self.free_joins.is_empty()
            && self.places.is_empty()
            && self.widths.is_empty()
            && self.space.is_empty())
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

    /// La coupe posee a la main a `m` s'en va (le moteur decide a nouveau).
    pub fn unbreak(&mut self, m: i64) {
        self.breaks.remove(&m);
        self.page_breaks.remove(&m);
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
        if let Some(k) = self.free_breaks.iter().position(|&x| near(x, q)) {
            self.free_breaks.remove(k);
            self.free_page_breaks.retain(|&x| !near(x, q));
        } else {
            self.free_breaks.push(q);
            self.free_breaks.sort_by(f64::total_cmp);
            self.free_joins.retain(|&x| !near(x, q));
        }
    }

    /// En jeu libre : la note a `q` ne commence plus jamais une ligne (elle
    /// reste sur la ligne d'avant).
    pub fn join_free(&mut self, q: f64) {
        let q = free_q(q);
        self.unbreak_free(q);
        if !self.free_joins.iter().any(|&x| near(x, q)) {
            self.free_joins.push(q);
            self.free_joins.sort_by(f64::total_cmp);
        }
    }

    /// En jeu libre : les notes de `[q0, q1)` ne sont plus recollees.
    pub fn unjoin_free(&mut self, q0: f64, q1: f64) {
        let (a, b) = (q0 - 0.6 / 960.0, q1 - 0.6 / 960.0);
        self.free_joins.retain(|&x| x < a || x >= b);
    }

    /// En jeu libre : une ligne s'ouvre a `q` (rien si elle s'y ouvre deja).
    pub fn cut_free(&mut self, q: f64) {
        if !self.free_breaks.iter().any(|&x| near(x, q)) {
            self.toggle_free_cut(q);
        }
    }

    /// En jeu libre : la coupe a `q` s'en va.
    pub fn unbreak_free(&mut self, q: f64) {
        self.free_breaks.retain(|&x| !near(x, q));
        self.free_page_breaks.retain(|&x| !near(x, q));
    }

    pub fn toggle_free_page(&mut self, q: f64) {
        let q = free_q(q);
        if let Some(k) = self.free_page_breaks.iter().position(|&x| near(x, q)) {
            self.free_page_breaks.remove(k);
        } else {
            self.free_page_breaks.push(q);
            self.free_page_breaks.sort_by(f64::total_cmp);
            if !self.free_breaks.iter().any(|&x| near(x, q)) {
                self.free_breaks.push(q);
                self.free_breaks.sort_by(f64::total_cmp);
            }
            self.free_joins.retain(|&x| !near(x, q));
        }
    }

    /// La place posee a la main de la colonne a `q`.
    pub fn place_of(&self, q: f64) -> Option<f32> {
        let k = self.places.partition_point(|p| p.0 < q - 0.6 / 960.0);
        self.places.get(k).filter(|p| near(p.0, q)).map(|p| p.1)
    }

    /// La colonne a `q` posee a `u` (0..1) de sa mesure ou de sa ligne.
    pub fn set_place(&mut self, q: f64, u: f32) {
        let q = free_q(q);
        let u = if u.is_finite() {
            u.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let k = self.places.partition_point(|p| p.0 < q - 0.6 / 960.0);
        match self.places.get_mut(k) {
            Some(p) if near(p.0, q) => p.1 = u,
            _ => self.places.insert(k, (q, u)),
        }
    }

    /// Les colonnes de `[q0, q1)` reprennent la place du moteur.
    pub fn clear_places(&mut self, q0: f64, q1: f64) {
        let (a, b) = (q0 - 0.6 / 960.0, q1 - 0.6 / 960.0);
        self.places.retain(|p| p.0 < a || p.0 >= b);
    }

    /// La largeur posee a la main de la mesure `m` (1 : celle du moteur).
    pub fn width_of(&self, m: i64) -> f32 {
        self.widths.get(&m).copied().unwrap_or(1.0)
    }

    pub fn set_width(&mut self, m: i64, w: f32) {
        let w = if w.is_finite() {
            w.clamp(0.2, 5.0)
        } else {
            1.0
        };
        if (w - 1.0).abs() < 1e-3 {
            self.widths.remove(&m);
        } else {
            self.widths.insert(m, w);
        }
    }

    /// L'air en plus au-dessus de la ligne qui s'ouvre a `key` (mm).
    pub fn space_of(&self, key: f64) -> f32 {
        self.space
            .iter()
            .find(|s| near(s.0, key))
            .map_or(0.0, |s| s.1)
    }

    pub fn set_space(&mut self, key: f64, mm: f32) {
        let key = free_q(key);
        let mm = if mm.is_finite() {
            (mm * 2.0).round() / 2.0
        } else {
            0.0
        }
        .clamp(-30.0, 150.0);
        self.space.retain(|s| !near(s.0, key));
        if mm != 0.0 {
            self.space.push((key, mm));
            self.space.sort_by(|a, b| a.0.total_cmp(&b.0));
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
        let pairs = |v: &[(f64, f32)]| {
            v.iter()
                .map(|(q, u)| format!("{q}:{u}"))
                .collect::<Vec<_>>()
                .join(",")
        };
        let widths = self
            .widths
            .iter()
            .map(|(m, w)| format!("{m}:{w}"))
            .collect::<Vec<_>>()
            .join(",");
        let texts = self
            .texts
            .iter()
            .map(|t| format!("{}:{}:{}:{}:{}", t.q, t.dx, t.dy, b(t.boxed), esc(&t.text)))
            .collect::<Vec<_>>()
            .join(";");
        let one = |s: &str| s.replace(['\t', '\n', '\r'], " ");
        format!(
            "v\t2\npaper\t{}\nland\t{}\nscore\t{}\ntab\t{}\nsize\t{}\nmargin\t{}\nspacing\t{}\nper\t{}\nrep\t{}\ntitle\t{}\nsub\t{}\ncomp\t{}\nbr\t{}\njo\t{}\npb\t{}\nfbr\t{}\nfpb\t{}\nfjo\t{}\npl\t{}\nwd\t{}\nsp\t{}\ntx\t{}\nshow\t{}{}{}{}\n",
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
            qs(&self.free_joins),
            pairs(&self.places),
            widths,
            pairs(&self.space),
            texts,
            b(self.show_tuning),
            b(self.show_tempo),
            b(self.bar_numbers),
            b(self.page_numbers),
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
        let pairs = |v: &str| -> Vec<(f64, f32)> {
            let mut out: Vec<(f64, f32)> = v
                .split(',')
                .filter_map(|x| {
                    let (a, b) = x.split_once(':')?;
                    let q = a.trim().parse::<f64>().ok().filter(|q| q.is_finite())?;
                    let u = b.trim().parse::<f32>().ok().filter(|u| u.is_finite())?;
                    Some((free_q(q), u))
                })
                .collect();
            out.sort_by(|a, b| a.0.total_cmp(&b.0));
            out.dedup_by(|a, b| near(a.0, b.0));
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
                "fjo" => p.free_joins = qs(v),
                "pl" => {
                    p.places = pairs(v)
                        .into_iter()
                        .map(|(q, u)| (q, u.clamp(0.0, 1.0)))
                        .collect();
                }
                "wd" => {
                    p.widths = v
                        .split(',')
                        .filter_map(|x| {
                            let (a, b) = x.split_once(':')?;
                            let m = a.trim().parse::<i64>().ok().filter(|&m| m >= 0)?;
                            let w = b.trim().parse::<f32>().ok().filter(|w| w.is_finite())?;
                            Some((m, w.clamp(0.2, 5.0)))
                        })
                        .collect();
                }
                "sp" => {
                    p.space = pairs(v)
                        .into_iter()
                        .map(|(k, mm)| (k, mm.clamp(-30.0, 150.0)))
                        .collect();
                }
                "tx" => {
                    p.texts = v
                        .split(';')
                        .filter_map(|e| {
                            let mut f = e.splitn(5, ':');
                            let q = f.next()?.trim().parse::<f64>().ok()?;
                            let dx = f.next()?.trim().parse::<f32>().ok()?;
                            let dy = f.next()?.trim().parse::<f32>().ok()?;
                            let boxed = f.next()?.trim() == "1";
                            let text = unesc(f.next()?);
                            (q.is_finite() && dx.is_finite() && dy.is_finite()).then_some(PText {
                                q,
                                dx: dx.clamp(-2000.0, 2000.0),
                                dy: dy.clamp(-2000.0, 2000.0),
                                text,
                                boxed,
                            })
                        })
                        .collect();
                }
                "show" => {
                    let c: Vec<bool> = v.trim().chars().map(|c| c == '1').collect();
                    if c.len() >= 4 {
                        (p.show_tuning, p.show_tempo, p.bar_numbers, p.page_numbers) =
                            (c[0], c[1], c[2], c[3]);
                    }
                }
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
    /// Ce qui ouvre la ligne (sa mesure ; en jeu libre, l'instant de sa
    /// premiere colonne) : la cle de son air ([`PageSetup::space`]).
    pub key: f64,
    /// Le debut de chaque mesure, et la fin de la derniere (m1 - m0 + 1).
    pub bars: Vec<f32>,
    /// L'instant de chaque barre de `bars`.
    pub bar_q: Vec<f64>,
    /// Ou les notes peuvent se placer : chaque mesure (en jeu libre, la
    /// ligne), du debut a la fin (x de l'axe).
    pub areas: Vec<(f32, f32)>,
    /// L'axe du temps (noires -> x) : la tete de lecture.
    pub pts: Vec<(f64, f32)>,
    /// Chaque colonne de notes (noires, x de l'axe ; une note se dessine un
    /// peu apres).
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

    /// L'instant sous un x du systeme (borne a ses bouts).
    pub fn q_at(&self, x: f32) -> f64 {
        let p = &self.pts;
        let Some(first) = p.first() else {
            return 0.0;
        };
        if p.len() < 2 || x <= first.1 {
            return first.0;
        }
        for w in p.windows(2) {
            let (a, b) = (w[0], w[1]);
            if x <= b.1 {
                if b.1 - a.1 <= 1e-3 {
                    return b.0;
                }
                return a.0 + (b.0 - a.0) * ((x - a.1) / (b.1 - a.1)) as f64;
            }
        }
        p[p.len() - 1].0
    }

    /// La zone ou se place la colonne a `q` : (rang de la zone, debut, fin).
    pub fn area_of(&self, q: f64) -> Option<(usize, f32, f32)> {
        if self.bar_q.len() < 2 {
            return self.areas.first().map(|a| (0, a.0, a.1));
        }
        let j = self
            .bar_q
            .partition_point(|&b| b <= q + 1e-9)
            .saturating_sub(1)
            .min(self.areas.len().saturating_sub(1));
        self.areas.get(j).map(|a| (j, a.0, a.1))
    }
}

/// Une note sur sa page : son cadre (x, y, l, h) et sa cle (`TNote::key`).
pub type NoteBox = ((f32, f32, f32, f32), (i64, i32));

/// Un texte sur sa page : son cadre et son rang dans [`PageSetup::texts`].
pub type TextBox = ((f32, f32, f32, f32), usize);

/// Une page : ses systemes, ses notes (leur cadre et leur cle), ses textes
/// (leur cadre et leur rang dans [`PageSetup::texts`]), et si elle s'ouvre
/// sur un saut de page pose a la main.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PageGeo {
    pub systems: Vec<SysGeo>,
    pub notes: Vec<NoteBox>,
    pub texts: Vec<TextBox>,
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
    /// Les systemes de chaque page (`k0..k1`), meme celles qu'un rendu
    /// partiel n'a pas dessinees.
    pub plan: Vec<(usize, usize)>,
}
