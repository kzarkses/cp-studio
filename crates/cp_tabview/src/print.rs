//! La tablature mise en pages : l'export PDF d'un item.
//!
//! Des pages A4 a 300 DPI, noir sur blanc : un en-tete (le titre, le tempo,
//! l'accord des cordes), puis des systemes de quelques mesures, la partition
//! au-dessus de la tab (les couches que la piste montre). Les notes sont
//! dessinees par le code de la fenetre (`draw_score`, `draw_tab`) : la page
//! montre exactement ce que la vue montre, bends et glisses compris.
//!
//! L'espacement suit le temps dans chaque mesure, comme dans la vue. Chaque
//! mesure demande sa place (ses notes les plus serrees ne se touchent pas,
//! une mesure d'accords reste etroite, une mesure de doubles croches
//! s'elargit) ; un systeme prend autant de mesures qu'il en tient, puis
//! s'etire sur la largeur de la page.

use std::cell::Cell;
use std::collections::BTreeSet;

use cp_gfx::pdf::{self, Page};
use cp_gfx::text::{Align, Font, TextCache};
use cp_gfx::{Canvas, Color, Scratch, Surface, hex};
use cp_tab::engrave::Engraved;
use cp_ui::Theme;

use crate::draw::{self, Geo, Warp};
use crate::page::{Layout, NoteBox, PageGeo, PageSetup, Paper, SysGeo, TextBox, free_q};
use crate::{HBox, Hit, Item, Lanes, Track};

/// La resolution du PDF, et celle du plan des pages (l'ecran coupe aux
/// memes endroits, quelle que soit la sienne).
pub const DPI: f32 = 300.0;
/// Les mesures d'un systeme, au plus (quand la ligne les choisit).
const MAX_BARS: i64 = 6;

thread_local! {
    /// Le papier du rendu en cours (l'A4 d'origine hors d'un rendu).
    static PAPER: Cell<Paper> = const { Cell::new(Paper::A4) };
}

fn paper() -> Paper {
    PAPER.with(Cell::get)
}

/// Le papier d'un rendu, le temps de ce rendu.
struct Using(Paper);

impl Using {
    fn new(p: Paper) -> Using {
        Using(PAPER.with(|c| c.replace(p)))
    }
}

impl Drop for Using {
    fn drop(&mut self) {
        PAPER.with(|c| c.set(self.0));
    }
}

/// L'echelle des tailles de la vue (ecrites a 96 DPI) sur la page : une
/// note a la meme taille sur une page a 100 % que sur un ecran a 96 DPI.
fn sc() -> f32 {
    let p = paper();
    p.dpi / 96.0 * p.k
}

fn s(v: f32) -> f32 {
    v * sc()
}

fn mm(v: f32) -> f32 {
    v / 25.4 * paper().dpi
}

fn page_w() -> f32 {
    paper().w_px() as f32
}

fn page_h() -> f32 {
    paper().h_px() as f32
}

fn margin_x() -> f32 {
    mm(paper().margin)
}

fn margin_top() -> f32 {
    mm(paper().margin * 14.0 / 15.0)
}

fn margin_bottom() -> f32 {
    mm(paper().margin * 16.0 / 15.0)
}

/// L'air entre deux systemes.
fn sys_gap() -> f32 {
    s(14.0) * paper().gap
}
/// La place entre deux notes voisines, et la mesure la plus etroite.
const NOTE_GAP: f32 = 18.0;
const MIN_BAR: f32 = 125.0;
/// L'en-tete de chaque systeme (la cle, TAB), et celui du premier (la
/// mesure en plus).
const HEAD: f32 = 34.0;
const HEAD_SIG: f32 = 18.0;
const GAP: f32 = 8.0;
/// L'ecart entre deux alterations de l'armure.
const KEY_STEP: f32 = 6.0;
const TAB_GAP: f32 = 11.0;
/// Une note placee a la main s'arrete avant la barre qui ferme sa mesure
/// (son chiffre ne la touche pas).
pub(crate) const AREA_END: f32 = 14.0;

/// Un systeme : les mesures `m0..m1` sur une ligne, chacune sur sa
/// largeur (apres l'en-tete du systeme).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct System {
    pub(crate) m0: i64,
    pub(crate) m1: i64,
    pub(crate) widths: Vec<f32>,
}

impl System {
    pub(crate) fn width(&self) -> f32 {
        self.widths.iter().sum()
    }
}

/// La largeur des mesures : celle du premier systeme (la mesure en plus dans
/// son en-tete), puis celle des suivants.
pub(crate) fn avail(kw: f32) -> (f32, f32) {
    let cw = page_w() - 2.0 * margin_x();
    (cw - s(HEAD + HEAD_SIG) - kw, cw - s(HEAD) - kw)
}

/// La place de l'armure en tete de chaque systeme (rien sans portee).
fn key_w(fifths: i32, staff: bool) -> f32 {
    let n = fifths.unsigned_abs().min(7);
    if n == 0 || !staff {
        0.0
    } else {
        n as f32 * s(KEY_STEP) + s(GAP) * 0.6
    }
}

/// La place que demande chaque mesure, en pixels par noire : ses notes les
/// plus serrees ne se touchent pas, et elle n'est jamais plus etroite que
/// `MIN_BAR`.
pub(crate) fn need_ppq(eng: &Engraved) -> Vec<f32> {
    let g = eng.grid.max(1);
    let n = eng.measures.max(0) as usize;
    let mut starts: Vec<Vec<i64>> = vec![Vec::new(); n];
    for sg in &eng.signs {
        if let Some(v) = starts.get_mut(sg.measure.max(0) as usize) {
            v.push(sg.start);
        }
    }
    starts
        .into_iter()
        .enumerate()
        .map(|(m, mut v)| {
            v.sort_unstable();
            v.dedup();
            let ml = eng.bar_len(m as i64);
            let bq = ml as f32 / g as f32;
            let end = eng.bar_start(m as i64 + 1);
            let mut gap = ml;
            for w in v.windows(2) {
                gap = gap.min(w[1] - w[0]);
            }
            if let Some(&l) = v.last() {
                gap = gap.min(end - l);
            }
            let gq = gap.max(1) as f32 / g as f32;
            (s(NOTE_GAP) / gq).max(s(MIN_BAR) / bq)
        })
        .collect()
}

/// Les reprises : la prise compactee (chaque passage repris ecrit une
/// fois), ou la prise telle quelle s'il n'y en a pas.
pub fn with_repeats(item: &Item) -> Item {
    let mut it = item.clone();
    let eng = it.engraved().clone();
    let tempos = it
        .meter
        .as_ref()
        .map(|m| m.tempos.clone())
        .unwrap_or_default();
    let reps = cp_tab::repeats::find(&eng, &it.doc, &tempos);
    if reps.is_empty() {
        return it;
    }
    let c = cp_tab::repeats::compact(&eng, &it.doc, &tempos, &reps);
    it.meter = Some(c.meter);
    it.repeats = c.repeats;
    it.set_doc(c.notes);
    it
}

/// La place d'une barre de reprise qui ouvre la mesure `m`.
const REP_W: f32 = 8.0;
pub(crate) fn rep_room(it: &Item, m: i64) -> f32 {
    if it.repeats.iter().any(|r| r.m0 == m) {
        s(REP_W)
    } else {
        0.0
    }
}

/// La place des points d'une reprise qui se ferme a la fin de la mesure
/// `m` (sur sa barre de droite).
pub(crate) fn rep_end_room(it: &Item, m: i64) -> f32 {
    if it.repeats.iter().any(|r| r.m0 + r.len == m + 1) {
        s(REP_W * 0.75)
    } else {
        0.0
    }
}

/// Une barre de reprise sur une portee `[a, b]` : `open` (epaisse, fine,
/// deux points) depuis `x`, ou fermante (deux points, fine, epaisse) jusqu'a
/// `x`. Les points dans les deux interlignes du milieu.
fn repeat_bar(cv: &mut Canvas<'_>, ink: Color, x: f32, a: f32, b: f32, open: bool) {
    let (thick, thin) = (s(1.8), s(0.6));
    let mid = (a + b) * 0.5;
    let dy = ((b - a) / 8.0).max(s(2.0));
    let r = s(0.9);
    let (xt, xn, xd) = if open {
        (x, x + s(2.8), x + s(5.2))
    } else {
        (x - thick, x - s(2.8) - thin, x - s(5.2))
    };
    cv.fill_rect(xt, a, thick, b - a, ink);
    cv.fill_rect(xn, a, thin, b - a, ink);
    for yy in [mid - dy, mid + dy] {
        cv.fill_rect(xd - r, yy - r, 2.0 * r, 2.0 * r, ink);
    }
}

/// La place d'un chiffrage qui change au debut de la mesure `m`.
pub(crate) fn sig_room(eng: &Engraved, m: i64) -> f32 {
    if m > 0 && eng.sig_of(m) != eng.sig_of(m - 1) {
        s(HEAD_SIG)
    } else {
        0.0
    }
}

/// Les systemes : chacun prend les mesures qu'il tient (`first_w` pour le
/// premier, `w` ensuite), puis les etire a la largeur. Le dernier reste a
/// sa largeur naturelle s'il est court. `bq` : les noires de chaque
/// mesure ; `room` : la place de son chiffrage s'il change.
#[cfg(test)]
pub(crate) fn systems(need: &[f32], bq: &[f64], room: &[f32], first_w: f32, w: f32) -> Vec<System> {
    let none = BTreeSet::new();
    systems_with(need, bq, room, first_w, w, &none, &none, 0)
}

/// Les systemes, avec les coupes de Cedric : une mesure de `breaks` ouvre
/// toujours une ligne, une de `joins` jamais ; `per_line` (0 : libre) fixe
/// le nombre de mesures d'une ligne. Une ligne qui en tient plus que sa
/// largeur (recollee a la main) se resserre.
#[allow(clippy::too_many_arguments)]
pub(crate) fn systems_with(
    need: &[f32],
    bq: &[f64],
    room: &[f32],
    first_w: f32,
    w: f32,
    breaks: &BTreeSet<i64>,
    joins: &BTreeSet<i64>,
    per_line: usize,
) -> Vec<System> {
    let n = need.len();
    let nat = |m: usize| {
        need[m] * bq.get(m).copied().unwrap_or(4.0) as f32 + room.get(m).copied().unwrap_or(0.0)
    };
    let mut out: Vec<System> = Vec::new();
    let mut m = 0usize;
    while m < n {
        let avail = if out.is_empty() { first_w } else { w };
        let mut sum = nat(m);
        let mut k = 1usize;
        while m + k < n {
            let next = (m + k) as i64;
            if breaks.contains(&next) {
                break;
            }
            let take = joins.contains(&next)
                || if per_line > 0 {
                    k < per_line
                } else {
                    (k as i64) < MAX_BARS && sum + nat(m + k) <= avail
                };
            if !take {
                break;
            }
            sum += nat(m + k);
            k += 1;
        }
        // Le dernier systeme, s'il est court, garde presque sa largeur
        // naturelle (un peu d'air en plus).
        let short = m + k >= n && sum * 1.2 < avail * 0.75;
        let f = if short { 1.2 } else { avail / sum.max(1e-3) };
        out.push(System {
            m0: m as i64,
            m1: (m + k) as i64,
            widths: (m..m + k).map(|j| nat(j) * f).collect(),
        });
        m += k;
    }
    out
}

/// Les couleurs d'une page : noir sur blanc.
fn paper_theme() -> Theme {
    let mut th = Theme::dark(sc());
    th.bg = hex(0xFFFFFF);
    th.bg_alt = th.bg;
    th.panel = th.bg;
    th.text = hex(0x000000);
    th.text_dim = hex(0x141414);
    th.text_faint = hex(0x6E6E6E);
    th.accent = th.text;
    th
}

const NAMES: [&str; 12] = [
    "C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B",
];

/// Le titre : le nom de l'item, sans l'extension de son fichier.
fn title_of(name: &str) -> String {
    let t = name.trim();
    let low = t.to_ascii_lowercase();
    for ext in [
        ".wav", ".mp3", ".flac", ".aif", ".aiff", ".ogg", ".m4a", ".wv",
    ] {
        if low.ends_with(ext) {
            return t[..t.len() - ext.len()].trim().to_string();
        }
    }
    t.to_string()
}

/// Les hauteurs d'un systeme, depuis son haut : la portee, la tab, le bas.
#[derive(Clone, Copy, Debug)]
struct Rows {
    staff: Option<f32>,
    tab: Option<f32>,
    h: f32,
}

fn rows(score: bool, tab: bool, nstr: usize, rhythm: bool) -> Rows {
    let mut y = s(30.0);
    let staff = score.then_some(y);
    if score {
        y += 4.0 * s(GAP) + s(34.0);
    }
    let tab_top = tab.then(|| {
        if score {
            y += s(20.0);
        }
        y
    });
    if tab {
        y += (nstr.max(1) - 1) as f32 * s(TAB_GAP) + s(14.0);
        // La tablature seule porte son rythme dessous.
        if !score && rhythm {
            y += s(draw::RHYTHM_H);
        }
    }
    Rows {
        staff,
        tab: tab_top,
        h: y,
    }
}

/// Une guitare entiere en une partition : ses items transcrits, bout a
/// bout (un morceau fait de plusieurs prises). Leurs notes sont en noires du
/// projet : elles se rejoignent telles quelles, un trou entre deux items
/// devient des silences. L'origine, la mesure, la grille, le tempo et
/// l'accord sont ceux du premier ; le nom, celui de la piste.
pub fn whole_track(tr: &Track) -> Option<Item> {
    let mut items: Vec<&Item> = tr.items.iter().filter(|it| !it.doc.is_empty()).collect();
    items.sort_by(|a, b| a.qn0.total_cmp(&b.qn0));
    let first = *items.first()?;
    let last = *items.last()?;
    let mut doc: Vec<cp_tab::doc::TNote> =
        items.iter().flat_map(|it| it.doc.iter().cloned()).collect();
    cp_tab::doc::sort(&mut doc);
    let mut it = Item {
        guid: first.guid.clone(),
        take: first.take.clone(),
        name: tr.head.name.clone(),
        qn0: first.qn0,
        qn1: last.qn1,
        origin_qn: first.origin_qn,
        sig: first.sig,
        meter: first.meter.clone(),
        bpm: first.bpm,
        detect: first.detect.clone(),
        dropped: items.iter().map(|it| it.dropped).sum(),
        // Une guitare en jeu libre s'exporte sans mesure (avant, l'item
        // reuni retombait en mesures : Cedric, 2026-11-29).
        free: tr.head.free || items.iter().any(|it| it.free),
        ..Item::default()
    };
    it.set_doc(doc);
    Some(it)
}

/// Ce que la mise en pages a produit.
pub struct Printed {
    pub pdf: Vec<u8>,
    pub pages: usize,
    pub systems: usize,
    pub measures: i64,
}

/// Les pages d'un item, en PDF. `lanes` : les couches que sa piste montre
/// (la partition, la tab ; les deux si elle n'en montre aucune).
pub fn pdf(item: &Item, lanes: Lanes, text: &mut TextCache) -> Printed {
    pdf_with(item, &PageSetup::of_lanes(lanes), text)
}

/// Les pages d'un item avec la mise en page de sa guitare : exactement
/// celles du mode Pages.
pub fn pdf_with(item: &Item, setup: &PageSetup, text: &mut TextCache) -> Printed {
    let mut pages: Vec<Page> = Vec::new();
    let title = Titles::of(setup, &item.name).title;
    let l = render_with(item, setup, DPI, text, &mut |surf| {
        pages.push(Page::of(surf))
    });
    Printed {
        pdf: pdf::write(&pages, setup.paper(DPI).pt(), &title),
        pages: pages.len(),
        systems: l.systems,
        measures: l.measures,
    }
}

/// Ou les lignes et les pages commencent (des mesures), pour le MusicXML :
/// le meme plan que les pages. Rien en jeu libre.
pub fn plan_breaks(item: &Item, setup: &PageSetup) -> (Vec<i64>, Vec<i64>) {
    if item.free {
        return (Vec::new(), Vec::new());
    }
    let mut it = item.clone();
    let eng = it.engraved().clone();
    let titles = Titles::of(setup, &it.name);
    let plan = plan_bars(&eng, &mut it, setup, &titles);
    let lines = plan.sys.iter().skip(1).map(|s| s.m0).collect();
    let pages = plan
        .pages
        .iter()
        .skip(1)
        .filter_map(|&k| plan.sys.get(k).map(|s| s.m0))
        .collect();
    (lines, pages)
}

/// Le titre, le sous-titre, l'auteur d'une page.
pub(crate) struct Titles {
    pub(crate) title: String,
    sub: String,
    comp: String,
    /// L'en-tete montre l'accord, le tempo (ou « ad lib. »).
    tuning: bool,
    tempo: bool,
}

impl Titles {
    fn of(setup: &PageSetup, name: &str) -> Titles {
        let t = setup.title.trim();
        Titles {
            title: if t.is_empty() {
                title_of(name)
            } else {
                t.to_string()
            },
            sub: setup.subtitle.trim().to_string(),
            comp: setup.composer.trim().to_string(),
            tuning: setup.show_tuning,
            tempo: setup.show_tempo,
        }
    }

    /// La place en plus d'un sous-titre ou d'un auteur.
    fn extra(&self) -> f32 {
        if self.sub.is_empty() && self.comp.is_empty() {
            0.0
        } else {
            s(18.0)
        }
    }
}

/// La hauteur de l'en-tete de la premiere page (sans l'accord ni le
/// tempo, plus courte).
fn head_h(t: &Titles) -> f32 {
    let info = if t.tuning || t.tempo { s(20.0) } else { 0.0 };
    s(44.0) + info + t.extra()
}

/// L'air pose a la main au-dessus de la ligne `key` (pixels du rendu ; un
/// air negatif ne fait jamais chevaucher deux lignes).
fn space_px(setup: &PageSetup, key: f64) -> f32 {
    mm(setup.space_of(key)).max(-(sys_gap() + s(10.0)))
}

/// Les pages : un systeme ouvre une page quand il ne tient plus sous le
/// precedent, ou quand `forced` le dit (un saut de page pose a la main).
/// `extra` : l'air pose a la main au-dessus de chaque systeme.
fn paginate(
    starts: &[i64],
    extra: &[f32],
    h: f32,
    head: f32,
    forced: &dyn Fn(i64) -> bool,
) -> Vec<usize> {
    let bottom = page_h() - margin_bottom();
    let gap = sys_gap();
    let mut out = vec![0usize];
    let mut y = margin_top() + head;
    for (k, &m) in starts.iter().enumerate() {
        let last = *out.last().unwrap_or(&0);
        let need = extra.get(k).copied().unwrap_or(0.0) + h;
        if k > last && (y + need > bottom || forced(m)) {
            out.push(k);
            y = margin_top();
        }
        y += need + gap;
    }
    out
}

/// Les largeurs posees a la main : chaque mesure d'une ligne prend sa part,
/// la ligne garde sa longueur (deux mesures voisines s'echangent la place).
fn apply_widths(sys: &mut [System], setup: &PageSetup) {
    if setup.widths.is_empty() {
        return;
    }
    for sy in sys {
        let total = sy.width();
        let mut w: Vec<f32> = sy
            .widths
            .iter()
            .enumerate()
            .map(|(j, w)| w * setup.width_of(sy.m0 + j as i64))
            .collect();
        let sum: f32 = w.iter().sum();
        if sum > 1e-3 {
            for x in &mut w {
                *x *= total / sum;
            }
        }
        sy.widths = w;
    }
}

/// La place des colonnes d'une ligne de jeu libre : `base` (celle du
/// moteur), `pin` (celle posee a la main), entre `lo` et `hi`. Une place a
/// la main qui croiserait la precedente est oubliee ; entre deux places
/// tenues, les colonnes libres gardent leurs proportions ; avant la
/// premiere et apres la derniere, leurs ecarts.
pub(crate) fn place_cols(base: &[f32], pin: &[Option<f32>], lo: f32, hi: f32) -> Vec<f32> {
    let n = base.len();
    let mut anchors: Vec<(usize, f32)> = Vec::new();
    for (k, p) in pin.iter().enumerate().take(n) {
        let Some(x) = *p else { continue };
        let x = x.clamp(lo, hi.max(lo));
        if anchors
            .last()
            .is_none_or(|&(j, xj)| x > xj + 0.25 * (k - j) as f32)
        {
            anchors.push((k, x));
        }
    }
    let Some(&(a0, x0)) = anchors.first() else {
        return base.to_vec();
    };
    // La premiere et la derniere colonne, libres, restent a leur place si
    // elles ne croisent rien.
    if a0 > 0 && base[0] < x0 - 0.25 * a0 as f32 {
        anchors.insert(0, (0, base[0]));
    }
    let (al, xl) = anchors[anchors.len() - 1];
    if al + 1 < n && base[n - 1] > xl + 0.25 * (n - 1 - al) as f32 {
        anchors.push((n - 1, base[n - 1]));
    }
    let mut out = base.to_vec();
    let (a0, x0) = anchors[0];
    for k in 0..a0 {
        out[k] = (base[k] - base[a0] + x0).max(lo);
    }
    for w in anchors.windows(2) {
        let ((a, xa), (b, xb)) = (w[0], w[1]);
        let span = base[b] - base[a];
        for (k, o) in out.iter_mut().enumerate().take(b + 1).skip(a) {
            let t = if span > 1e-3 {
                (base[k] - base[a]) / span
            } else {
                (k - a) as f32 / (b - a).max(1) as f32
            };
            *o = xa + t * (xb - xa);
        }
    }
    let (al, xl) = anchors[anchors.len() - 1];
    for k in al + 1..n {
        out[k] = (base[k] - base[al] + xl).min(hi.max(xl));
    }
    out
}

/// Les textes poses sur la feuille dont l'instant est dans `[qa, qb)` : a
/// `xq(q)` plus leur decalage, depuis le haut `top` du systeme. Leurs
/// cadres sont retenus (ils se saisissent a l'ecran).
#[allow(clippy::too_many_arguments)]
fn draw_texts(
    cv: &mut Canvas<'_>,
    text: &mut TextCache,
    ink: Color,
    setup: &PageSetup,
    qa: f64,
    qb: f64,
    xq: &dyn Fn(f64) -> f32,
    top: f32,
    out: &mut Vec<TextBox>,
) {
    for (i, t) in setup.texts.iter().enumerate() {
        if t.text.trim().is_empty() || t.q < qa - 1e-9 || t.q >= qb - 1e-9 {
            continue;
        }
        let (x, y) = (xq(t.q) + s(t.dx), top + s(t.dy));
        // Un nom de partie : gras, encadre ; une indication : italique.
        let (f, px) = if t.boxed {
            (Font::new(0, s(11.0) as u16, 700), s(4.0))
        } else {
            (Font::new(0, s(10.5) as u16, 401), s(1.0))
        };
        let h = if t.boxed { s(18.0) } else { s(16.0) };
        let w = text.measure(f, &t.text).ceil() + 2.0 * px;
        if t.boxed {
            cv.stroke_rect(x, y, w, h, s(0.8).max(1.0), ink);
        }
        text.draw_in(cv, f, x + px, y, w, h, &t.text, ink, Align::Left);
        out.push(((x, y, w, h), i));
    }
}

/// Le plan d'une partition en mesures : ses systemes (largeurs a 300 DPI)
/// et le premier systeme de chaque page.
struct Plan {
    sys: Vec<System>,
    pages: Vec<usize>,
}

fn plan_bars(eng: &Engraved, it: &mut Item, setup: &PageSetup, titles: &Titles) -> Plan {
    let _p = Using::new(setup.paper(DPI));
    let nstr = it.detect.tuning().strings.len();
    let (score, tab) = setup.staves();
    let r = rows(score, tab, nstr, true);
    let bq: Vec<f64> = (0..eng.measures)
        .map(|m| eng.bar_len(m) as f64 / eng.grid.max(1) as f64)
        .collect();
    let room: Vec<f32> = (0..eng.measures)
        .map(|m| sig_room(eng, m) + rep_room(it, m) + rep_end_room(it, m))
        .collect();
    let need = need_ppq(eng);
    let (first_w, w) = avail(key_w(eng.key.fifths, r.staff.is_some()));
    let mut sys = systems_with(
        &need,
        &bq,
        &room,
        first_w,
        w,
        &setup.breaks,
        &setup.joins,
        setup.per_line as usize,
    );
    apply_widths(&mut sys, setup);
    let starts: Vec<i64> = sys.iter().map(|s| s.m0).collect();
    let extra: Vec<f32> = sys.iter().map(|s| space_px(setup, s.m0 as f64)).collect();
    let pages = paginate(&starts, &extra, r.h, head_h(titles), &|m| {
        setup.page_breaks.contains(&m)
    });
    Plan { sys, pages }
}

/// Les notes posees sur la page : leur cadre et leur cle (`doc` : les notes
/// que le dessin a numerotees).
fn note_boxes(boxes: &[HBox], doc: &[cp_tab::doc::TNote]) -> Vec<NoteBox> {
    boxes
        .iter()
        .filter_map(|b| match b.4 {
            Hit::Note { n, .. } => doc.get(n).map(|x| ((b.0, b.1, b.2, b.3), x.key())),
            _ => None,
        })
        .collect()
}

/// Dessine les pages une a une ; `page` recoit chacune des qu'elle est
/// finie. Rend (mesures, systemes).
#[cfg(test)]
pub(crate) fn render(
    item: &Item,
    lanes: Lanes,
    text: &mut TextCache,
    page: &mut dyn FnMut(&Surface),
) -> (i64, usize) {
    let l = render_with(item, &PageSetup::of_lanes(lanes), DPI, text, page);
    (l.measures, l.systems)
}

/// Les pages d'un item selon `setup`, a `dpi` (300 : le PDF ; moins : l'ecran
/// du mode Pages). Le plan (ou les lignes et les pages se coupent) est
/// calcule a 300 DPI : l'ecran et le PDF coupent aux memes endroits. Rend ce
/// que chaque page porte (systemes, barres, notes).
pub fn render_with(
    item: &Item,
    setup: &PageSetup,
    dpi: f32,
    text: &mut TextCache,
    page: &mut dyn FnMut(&Surface),
) -> Layout {
    render_pages(item, setup, dpi, text, &|_| true, &mut |_, s| page(s))
}

/// Les pages que `want` demande seulement (les autres gardent leur place
/// dans le plan, sans dessin ni geometrie) : un geste sur la feuille ne
/// refait que celles a l'ecran. `page` recoit (rang, image).
pub fn render_pages(
    item: &Item,
    setup: &PageSetup,
    dpi: f32,
    text: &mut TextCache,
    want: &dyn Fn(usize) -> bool,
    page: &mut dyn FnMut(usize, &Surface),
) -> Layout {
    if item.free {
        return render_free(item, setup, dpi, text, want, page);
    }
    let mut it = item.clone();
    // Les fantomes sont des propositions : pas sur papier.
    it.detect.ghosts = false;
    let eng = it.engraved().clone();
    let nstr = it.detect.tuning().strings.len();
    let (score, tab) = setup.staves();
    let titles = Titles::of(setup, &it.name);
    let plan = plan_bars(&eng, &mut it, setup, &titles);
    let paper = setup.paper(dpi);
    let _p = Using::new(paper);
    let f = dpi / DPI;
    let th = paper_theme();
    let r = rows(score, tab, nstr, true);
    let x0 = margin_x();
    let cw = page_w() - 2.0 * x0;
    let gap = sys_gap();
    let mut layout = Layout {
        pages: Vec::new(),
        w: page_w(),
        h: page_h(),
        measures: eng.measures,
        systems: plan.sys.len(),
        free: false,
        plan: Vec::new(),
    };
    let npages = plan.pages.len();
    let mut surf = Surface::new(paper.w_px(), paper.h_px());
    let mut scratch = Scratch::default();
    for (p, &k0) in plan.pages.iter().enumerate() {
        let k1 = plan.pages.get(p + 1).copied().unwrap_or(plan.sys.len());
        layout.plan.push((k0, k1));
        if !want(p) {
            layout.pages.push(PageGeo::default());
            continue;
        }
        let mut cv = Canvas::new(&mut surf, &mut scratch);
        cv.clear(th.bg);
        let mut y = margin_top();
        if p == 0 {
            draw_header(&mut cv, text, &th, &it, &titles, &eng, x0, y, cw);
            y += head_h(&titles);
        }
        let mut pg = PageGeo {
            manual: k0 > 0
                && plan
                    .sys
                    .get(k0)
                    .is_some_and(|s| setup.page_breaks.contains(&s.m0)),
            ..PageGeo::default()
        };
        let mut boxes: Vec<HBox> = Vec::new();
        for k in k0..k1 {
            let mut sy = plan.sys[k].clone();
            for w in &mut sy.widths {
                *w *= f;
            }
            y += space_px(setup, sy.m0 as f64);
            let last = k + 1 == plan.sys.len();
            let mut g = draw_system(
                &mut cv,
                text,
                &th,
                &mut it,
                &eng,
                setup,
                &sy,
                k == 0,
                last,
                x0,
                y,
                r,
                nstr,
                &mut boxes,
            );
            g.manual = k > 0 && setup.breaks.contains(&sy.m0);
            // Les textes de la ligne (avant la premiere : sur elle ; apres
            // la derniere : sur elle).
            let qa = if k == 0 {
                f64::NEG_INFINITY
            } else {
                eng.qn(eng.bar_start(sy.m0))
            };
            let qb = if last {
                f64::INFINITY
            } else {
                eng.qn(eng.bar_start(sy.m1))
            };
            let (q_lo, q_hi) = (
                g.pts.first().map_or(0.0, |p| p.0),
                g.pts.last().map_or(0.0, |p| p.0),
            );
            let pad = s(6.0);
            let xq = |q: f64| g.x_of(q.clamp(q_lo, q_hi)).unwrap_or(g.x0) + pad;
            draw_texts(
                &mut cv,
                text,
                th.text,
                setup,
                qa,
                qb,
                &xq,
                g.top,
                &mut pg.texts,
            );
            pg.systems.push(g);
            y += r.h + gap;
        }
        if setup.page_numbers {
            page_number(&mut cv, text, &th, p, npages);
        }
        pg.notes = note_boxes(&boxes, &it.doc);
        drop(cv);
        page(p, &surf);
        layout.pages.push(pg);
    }
    layout
}

/// « 2 / 3 » au pied de la page (s'il y en a plusieurs).
fn page_number(cv: &mut Canvas<'_>, text: &mut TextCache, th: &Theme, p: usize, n: usize) {
    if n > 1 {
        text.draw_in(
            cv,
            Font::new(0, s(8.5) as u16, 400),
            0.0,
            page_h() - mm(10.0),
            page_w(),
            s(12.0),
            &format!("{} / {n}", p + 1),
            th.text_faint,
            Align::Center,
        );
    }
}

/// Un jeu libre sur la page : la place d'une seconde (a 96 DPI), le plus
/// long silence ecrit (au-dela, il ne prend pas plus de place), et la
/// longueur d'une ligne en colonnes au plus (les points de son axe).
const FREE_PPS: f32 = 110.0;
const FREE_MAX_GAP_S: f64 = 1.0;
const FREE_MAX_COLS: usize = draw::WARP_N - 2;

/// Les lignes d'un jeu libre : les colonnes `a..b` de chacune, et leur
/// place depuis le debut de la ligne. Une ligne prend ce qu'elle tient ;
/// pleine, elle se coupe plutot dans son dernier silence (passe son premier
/// tiers).
#[cfg(test)]
pub(crate) fn free_lines(
    cols: &[(f64, Vec<usize>)],
    ends: &[f64],
    bpm: f64,
    avail: f32,
) -> Vec<(usize, usize, Vec<f32>)> {
    free_lines_with(cols, ends, bpm, avail, &BTreeSet::new(), &BTreeSet::new())
}

/// Les lignes d'un jeu libre, avec les coupes de Cedric : une colonne de
/// `starts` ouvre toujours une ligne, une de `joins` jamais.
///
/// Chaque ligne finit la ou le moteur la finirait sans les coupes (pleine,
/// dans son dernier silence), ou avant, a une coupe de Cedric : une coupe
/// posee plus loin ne change jamais une ligne d'avant (Cedric, 2026-11-29 :
/// couper la fin d'une ligne faisait remonter des notes dans la precedente).
/// Les colonnes recollees suivent leur ligne, qui se resserre s'il le faut.
pub(crate) fn free_lines_with(
    cols: &[(f64, Vec<usize>)],
    ends: &[f64],
    bpm: f64,
    avail: f32,
    starts: &BTreeSet<usize>,
    joins: &BTreeSet<usize>,
) -> Vec<(usize, usize, Vec<f32>)> {
    let sec = |q: f64| q * 60.0 / bpm.max(1.0);
    let pps = s(FREE_PPS);
    let step = |k: usize| {
        let dt = (sec(cols[k].0) - sec(cols[k - 1].0)).min(FREE_MAX_GAP_S);
        (dt as f32 * pps).max(s(NOTE_GAP))
    };
    let n = cols.len();
    let mut out = Vec::new();
    let mut a = 0usize;
    while a < n {
        // La fin du moteur : pleine, la ligne se coupe plutot dans son
        // dernier silence (passe son premier tiers).
        let mut x = 0.0f32;
        let mut end = ends[a];
        let mut silence: Option<usize> = None;
        let mut b = a + 1;
        while b < n && b - a < FREE_MAX_COLS {
            let nx = x + step(b);
            if nx > avail {
                break;
            }
            if sec(cols[b].0) - sec(end) > cp_tab::score::PHRASE_GAP_S {
                silence = Some(b);
            }
            end = end.max(ends[b]);
            x = nx;
            b += 1;
        }
        if b < n {
            if let Some(c) = silence.filter(|&c| c > a + (b - a) / 3) {
                b = c;
            }
        }
        // Une coupe de Cedric avant elle : la ligne s'y arrete.
        if let Some(&c) = starts.range(a + 1..b).next() {
            b = c;
        }
        // Les notes recollees a la main restent sur la ligne.
        while b < n && b - a < FREE_MAX_COLS && joins.contains(&b) && !starts.contains(&b) {
            b += 1;
        }
        let mut xs = vec![0.0f32];
        for k in a + 1..b {
            xs.push(xs[xs.len() - 1] + step(k));
        }
        out.push((a, b, xs));
        a = b;
    }
    out
}

/// La premiere colonne de chaque coupe de jeu libre (un instant : la
/// colonne qui y est ou juste apres).
fn free_starts(cols: &[(f64, Vec<usize>)], qs: &[f64]) -> BTreeSet<usize> {
    qs.iter()
        .filter_map(|&q| {
            // Une coupe est rangee au 1/960 de noire pres (`page::free_q`) :
            // la colonne visee est a moins d'un demi-pas.
            let k = cols.partition_point(|c| c.0 < q - 0.6 / 960.0);
            (k > 0 && k < cols.len()).then_some(k)
        })
        .collect()
}

/// Un jeu libre en pages : ni mesure, ni chiffrage, ni barre. Les notes
/// a leur place dans le temps (un long silence ne prend qu'une seconde),
/// a la meme echelle d'une ligne a l'autre.
fn render_free(
    item: &Item,
    setup: &PageSetup,
    dpi: f32,
    text: &mut TextCache,
    want: &dyn Fn(usize) -> bool,
    page: &mut dyn FnMut(usize, &Surface),
) -> Layout {
    let mut it = item.clone();
    it.detect.ghosts = false;
    let tun = it.detect.tuning();
    let nstr = tun.strings.len();
    let (score, tab) = setup.staves();
    let titles = Titles::of(setup, &it.name);
    let fifths = it
        .key
        .unwrap_or_else(|| cp_tab::key::detect(&it.doc))
        .fifths;
    let cols = draw::free_columns(&it.doc, it.bpm);
    let ends: Vec<f64> = cols
        .iter()
        .map(|c| c.1.iter().map(|&n| it.doc[n].qn1).fold(f64::MIN, f64::max))
        .collect();
    let cuts = free_starts(&cols, &setup.free_breaks);
    let page_cuts = free_starts(&cols, &setup.free_page_breaks);
    let joins = free_starts(&cols, &setup.free_joins);
    let mut starts = cuts.clone();
    starts.extend(page_cuts.iter().copied());
    // Le plan, a 300 DPI.
    let (lines, pages) = {
        let _p = Using::new(setup.paper(DPI));
        let r = rows(score, tab, nstr, false);
        let kw = key_w(fifths, r.staff.is_some());
        let cw = page_w() - 2.0 * margin_x();
        let avail = cw - (s(HEAD) + kw) - s(6.0) - s(NOTE_GAP);
        let lines = free_lines_with(&cols, &ends, it.bpm, avail, &starts, &joins);
        let keys: Vec<i64> = lines.iter().map(|l| l.0 as i64).collect();
        let extra: Vec<f32> = lines
            .iter()
            .map(|l| space_px(setup, free_q(cols[l.0].0)))
            .collect();
        let pages = paginate(&keys, &extra, r.h, head_h(&titles), &|a| {
            page_cuts.contains(&(a as usize))
        });
        (lines, pages)
    };
    let paper = setup.paper(dpi);
    let _p = Using::new(paper);
    let fd = dpi / DPI;
    let th = paper_theme();
    let r = rows(score, tab, nstr, false);
    let kw = key_w(fifths, r.staff.is_some());
    let x0 = margin_x();
    let cw = page_w() - 2.0 * x0;
    let head = s(HEAD) + kw;
    let pad = s(6.0);
    let avail = cw - head - pad - s(NOTE_GAP);
    let sgap = sys_gap();
    let npages = pages.len().max(1);
    let mut layout = Layout {
        pages: Vec::new(),
        w: page_w(),
        h: page_h(),
        measures: 0,
        systems: lines.len(),
        free: true,
        plan: Vec::new(),
    };
    let mut surf = Surface::new(paper.w_px(), paper.h_px());
    let mut scratch = Scratch::default();
    let ink = th.text;
    let line = s(0.5);
    let gap = s(GAP);
    let tg = s(TAB_GAP);
    for p in 0..npages {
        let k0 = pages.get(p).copied().unwrap_or(0);
        let k1 = pages.get(p + 1).copied().unwrap_or(lines.len());
        layout.plan.push((k0, k1));
        if !want(p) {
            layout.pages.push(PageGeo::default());
            continue;
        }
        let mut cv = Canvas::new(&mut surf, &mut scratch);
        cv.clear(th.bg);
        let mut y = margin_top();
        if p == 0 {
            draw_free_header(&mut cv, text, &th, &it, &titles, x0, y, cw);
            y += head_h(&titles);
        }
        let mut pg = PageGeo {
            manual: k0 > 0 && lines.get(k0).is_some_and(|l| page_cuts.contains(&l.0)),
            ..PageGeo::default()
        };
        for (k, (a, b, xs0)) in lines.iter().enumerate().take(k1).skip(k0) {
            let key = free_q(cols[*a].0);
            y += space_px(setup, key);
            let xs: Vec<f32> = xs0.iter().map(|x| x * fd).collect();
            let last = k + 1 == lines.len();
            let nat = xs.last().copied().unwrap_or(0.0);
            // Le temps garde la meme echelle d'une ligne a l'autre : seule
            // une ligne presque pleine s'etire jusqu'au bord ; une ligne trop
            // longue (des notes recollees) se resserre.
            let f = if nat > avail || (!last && nat > avail * 0.85) {
                avail / nat.max(1e-3)
            } else {
                1.0
            };
            let sx = x0 + head;
            let xr = x0 + cw;
            // Les colonnes a la place du moteur, puis a celle posee a la
            // main (le temps ne change pas, seulement la place).
            let base: Vec<f32> = xs.iter().map(|&x| sx + x * f).collect();
            let pins: Vec<Option<f32>> = (*a..*b)
                .map(|c| setup.place_of(cols[c].0).map(|u| sx + u * avail))
                .collect();
            let placed = place_cols(&base, &pins, sx, sx + avail);
            let mut pts: Vec<(f64, f32)> = (*a..*b)
                .zip(placed.iter())
                .map(|(c, &x)| (cols[c].0, x))
                .collect();
            let col_pts = pts.clone();
            // Apres la derniere colonne : la fin de ses notes, a sa place.
            let q_last = cols[b - 1].0;
            let q_end = ends[*a..*b].iter().copied().fold(q_last, f64::max);
            let dt = ((q_end - q_last) * 60.0 / it.bpm.max(1.0)).min(FREE_MAX_GAP_S);
            pts.push((
                q_end.max(q_last + 1e-3),
                pts.last().map_or(sx, |l| l.1) + (dt as f32 * s(FREE_PPS) * f).max(s(4.0)),
            ));
            if pts.len() < 2 {
                pts.insert(0, (q_last - 1.0, sx - s(FREE_PPS)));
            }
            let geo = Geo {
                sx,
                scroll: 0.0,
                ppq: 1.0,
                s: sc(),
                clip: (sx - 1.0, 0.0, xr - sx + 2.0, page_h()),
                pad,
                lw: s(0.65),
                margin: 0.0,
                warp: Warp::new(&pts),
            };
            // Les notes de la ligne seules (une liaison qui passe a la
            // ligne n'est pas ecrite).
            let mut sub = it.clone();
            let keep: Vec<usize> = (*a..*b).flat_map(|c| cols[c].1.iter().copied()).collect();
            let mut doc: Vec<cp_tab::doc::TNote> =
                keep.iter().map(|&n| it.doc[n].clone()).collect();
            cp_tab::doc::sort(&mut doc);
            sub.set_doc(doc);
            let staff = r.staff.map(|o| (y + o, y + o + 4.0 * gap));
            let tabs = r
                .tab
                .map(|o| (y + o, y + o + (nstr.max(1) - 1) as f32 * tg));
            if let Some((top, _)) = staff {
                for k in 0..5 {
                    cv.fill_rect(x0, top + k as f32 * gap - line * 0.5, xr - x0, line, ink);
                }
                text.draw(
                    &mut cv,
                    Font::new(3, s(40.0) as u16, 400),
                    x0 + s(3.0),
                    top + 4.0 * gap + s(8.0),
                    &draw::CLEF.to_string(),
                    ink,
                );
                text.draw(
                    &mut cv,
                    Font::new(0, s(8.0) as u16, 700),
                    x0 + s(12.0),
                    top + 4.0 * gap + s(19.0),
                    "8",
                    ink,
                );
                draw::key_sig(
                    &mut cv,
                    text,
                    x0 + s(HEAD) - s(6.0),
                    top,
                    gap,
                    s(KEY_STEP),
                    fifths,
                    ink,
                );
            }
            if let Some((top, _)) = tabs {
                for k in 0..nstr {
                    cv.fill_rect(x0, top + k as f32 * tg - line * 0.5, xr - x0, line, ink);
                }
                let ft = Font::new(0, s(11.0) as u16, 700);
                let h = (nstr.max(2) - 1) as f32 * tg;
                for (k, c) in ["T", "A", "B"].iter().enumerate() {
                    let cy = top + h * (0.2 + 0.3 * k as f32);
                    cv.fill_rect(x0 + s(5.0), cy - s(5.5), s(12.0), s(11.0), th.bg);
                    text.draw_in(
                        &mut cv,
                        ft,
                        x0 + s(3.0),
                        cy - s(7.0),
                        s(16.0),
                        s(14.0),
                        c,
                        ink,
                        Align::Center,
                    );
                }
            }
            let mut boxes: Vec<HBox> = Vec::new();
            let clip = (sx - s(14.0), 0.0, xr - sx + s(14.5), page_h());
            if cv.push_clip(clip.0, clip.1, clip.2, clip.3) {
                if let Some((top, _)) = staff {
                    draw::draw_score(
                        &mut cv,
                        text,
                        &th,
                        &mut sub,
                        0,
                        0,
                        geo,
                        top,
                        None,
                        Hit::None,
                        &mut boxes,
                        clip,
                    );
                }
                if let Some((top, _)) = tabs {
                    draw::draw_tab(
                        &mut cv,
                        text,
                        &th,
                        &mut sub,
                        0,
                        0,
                        geo,
                        top,
                        tg,
                        None,
                        Hit::None,
                        &mut boxes,
                        clip,
                        false,
                        false,
                    );
                }
            }
            cv.pop_clip();
            pg.notes.extend(note_boxes(&boxes, &sub.doc));
            let top = staff.or(tabs).map_or(y, |v| v.0);
            let bot = tabs.or(staff).map_or(y, |v| v.1);
            let g = SysGeo {
                top,
                bot,
                x0,
                x1: xr,
                m0: *a as i64,
                m1: *b as i64,
                key,
                bars: Vec::new(),
                bar_q: Vec::new(),
                areas: vec![(sx, sx + avail)],
                pts,
                cols: col_pts,
                manual: k > 0 && starts.contains(a),
            };
            // Les textes de la ligne.
            let qa = if k == 0 {
                f64::NEG_INFINITY
            } else {
                cols[*a].0
            };
            let qb = cols.get(*b).map_or(f64::INFINITY, |c| c.0);
            let (q_lo, q_hi) = (
                g.pts.first().map_or(0.0, |p| p.0),
                g.pts.last().map_or(0.0, |p| p.0),
            );
            let fp = draw::free_pad(&geo);
            let xq = |q: f64| g.x_of(q.clamp(q_lo, q_hi)).unwrap_or(sx) + fp;
            draw_texts(&mut cv, text, ink, setup, qa, qb, &xq, top, &mut pg.texts);
            pg.systems.push(g);
            y += r.h + sgap;
        }
        if setup.page_numbers {
            page_number(&mut cv, text, &th, p, npages);
        }
        drop(cv);
        page(p, &surf);
        layout.pages.push(pg);
    }
    layout
}

/// Le titre, « ad lib. » (pas de tempo), l'accord.
fn draw_free_header(
    cv: &mut Canvas<'_>,
    text: &mut TextCache,
    th: &Theme,
    it: &Item,
    titles: &Titles,
    x0: f32,
    y: f32,
    cw: f32,
) {
    let ink = th.text;
    draw_titles(cv, text, ink, titles, x0, y, cw);
    let yi = y + s(38.0) + titles.extra();
    let fi = Font::new(0, s(10.0) as u16, 400);
    if titles.tempo {
        text.draw_in(
            cv,
            Font::new(0, s(11.0) as u16, 401),
            x0,
            yi - s(1.0),
            s(120.0),
            s(15.0),
            "ad lib.",
            ink,
            Align::Left,
        );
    }
    if !titles.tuning {
        return;
    }
    let tun = it.detect.tuning();
    let names: Vec<&str> = tun
        .strings
        .iter()
        .map(|&p| NAMES[p.rem_euclid(12) as usize])
        .collect();
    text.draw_in(
        cv,
        fi,
        x0,
        yi,
        cw,
        s(14.0),
        &format!("Tuning: {}", names.join(" ")),
        ink,
        Align::Right,
    );
}

/// Le titre, le tempo, l'accord.
/// Le titre, et dessous le sous-titre (au milieu) et l'auteur (a droite).
fn draw_titles(
    cv: &mut Canvas<'_>,
    text: &mut TextCache,
    ink: Color,
    t: &Titles,
    x0: f32,
    y: f32,
    cw: f32,
) {
    text.draw_in(
        cv,
        Font::new(0, s(21.0) as u16, 700),
        x0,
        y,
        cw,
        s(30.0),
        &t.title,
        ink,
        Align::Center,
    );
    if !t.sub.is_empty() {
        text.draw_in(
            cv,
            Font::new(0, s(12.5) as u16, 400),
            x0,
            y + s(31.0),
            cw,
            s(17.0),
            &t.sub,
            ink,
            Align::Center,
        );
    }
    if !t.comp.is_empty() {
        text.draw_in(
            cv,
            Font::new(0, s(10.0) as u16, 400),
            x0,
            y + s(33.0),
            cw,
            s(14.0),
            &t.comp,
            ink,
            Align::Right,
        );
    }
}

/// Le titre, le tempo, l'accord.
#[allow(clippy::too_many_arguments)]
fn draw_header(
    cv: &mut Canvas<'_>,
    text: &mut TextCache,
    th: &Theme,
    it: &Item,
    titles: &Titles,
    eng: &Engraved,
    x0: f32,
    y: f32,
    cw: f32,
) {
    let ink = th.text;
    draw_titles(cv, text, ink, titles, x0, y, cw);
    let yi = y + s(38.0) + titles.extra();
    let fi = Font::new(0, s(10.0) as u16, 400);
    // Le tempo : une noire, puis sa valeur.
    let fq = Font::new(3, s(15.0) as u16, 400);
    let note = '\u{2669}'.to_string();
    let nw = text.measure(fq, &note);
    if titles.tempo {
        text.draw_in(
            cv,
            fq,
            x0,
            yi - s(3.0),
            nw,
            s(18.0),
            &note,
            ink,
            Align::Left,
        );
    }
    if titles.tempo && it.bpm > 0.0 {
        let bpm = if (it.bpm - it.bpm.round()).abs() < 0.05 {
            format!("{}", it.bpm.round() as i64)
        } else {
            format!("{:.1}", it.bpm)
        };
        text.draw_in(
            cv,
            fi,
            x0 + nw + s(3.0),
            yi,
            s(120.0),
            s(14.0),
            &format!("= {bpm}"),
            ink,
            Align::Left,
        );
    }
    // L'accord, de la plus grave a la plus aigue.
    let tun = it.detect.tuning();
    let names: Vec<&str> = tun
        .strings
        .iter()
        .map(|&p| NAMES[p.rem_euclid(12) as usize])
        .collect();
    if titles.tuning {
        text.draw_in(
            cv,
            fi,
            x0,
            yi,
            cw,
            s(14.0),
            &format!("Tuning: {}", names.join(" ")),
            ink,
            Align::Right,
        );
    }
    let _ = eng;
}

/// Un systeme : ses portees, ses barres, puis les notes (le dessin de la
/// vue, sur l'axe du systeme).
#[allow(clippy::too_many_arguments)]
fn draw_system(
    cv: &mut Canvas<'_>,
    text: &mut TextCache,
    th: &Theme,
    it: &mut Item,
    eng: &Engraved,
    setup: &PageSetup,
    sy: &System,
    first: bool,
    last: bool,
    x0: f32,
    y: f32,
    r: Rows,
    nstr: usize,
    boxes: &mut Vec<HBox>,
) -> SysGeo {
    let ink = th.text;
    let line = s(0.5);
    let bar_w = s(0.6);
    let kw = key_w(eng.key.fifths, r.staff.is_some());
    let head = s(HEAD) + kw + if first { s(HEAD_SIG) } else { 0.0 };
    let sx = x0 + head;
    let width = sy.width();
    let xr = sx + width;
    let bstart = |m: i64| eng.qn(eng.bar_start(m));
    let span = (bstart(sy.m1) - bstart(sy.m0)).max(1e-6);
    let pad = s(6.0);
    // Les barres de mesure du systeme, et l'axe qui passe par chacune ; un
    // chiffrage qui change ouvre sa mesure (deux points a la meme noire :
    // les notes commencent apres lui).
    let mut bar_x = vec![sx];
    let mut x = sx;
    for w in &sy.widths {
        x += w;
        bar_x.push(x);
    }
    let mut pts = Vec::new();
    for (j, &bx) in bar_x.iter().enumerate() {
        let m = sy.m0 + j as i64;
        // Les points d'une reprise qui se ferme : la mesure d'avant finit
        // avant eux.
        if j > 0 {
            let end = rep_end_room(it, m - 1);
            if end > 0.0 {
                pts.push((bstart(m), bx - end));
            }
        }
        pts.push((bstart(m), bx));
        let room = sig_room(eng, m) + rep_room(it, m);
        if j + 1 < bar_x.len() && room > 0.0 {
            pts.push((bstart(m), bx + room));
        }
    }
    // Les colonnes de notes du systeme, et ou chacune peut se placer : sa
    // mesure, de sa premiere note a un peu avant la barre qui la ferme.
    let mut onsets: Vec<f64> = eng
        .signs
        .iter()
        .filter(|sg| sg.measure >= sy.m0 && sg.measure < sy.m1)
        .filter(|sg| eng.events.get(sg.ev).is_some_and(|e| !e.notes.is_empty()))
        .map(|sg| eng.qn(sg.start))
        .collect();
    onsets.sort_by(f64::total_cmp);
    onsets.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    let bar_q: Vec<f64> = (0..bar_x.len()).map(|j| bstart(sy.m0 + j as i64)).collect();
    let areas: Vec<(f32, f32)> = (0..bar_x.len().saturating_sub(1))
        .map(|j| {
            let m = sy.m0 + j as i64;
            let a0 = bar_x[j] + sig_room(eng, m) + rep_room(it, m);
            let a1 = (bar_x[j + 1] - rep_end_room(it, m) - s(AREA_END)).max(a0 + 1.0);
            (a0, a1)
        })
        .collect();
    // Les notes placees a la main : un point de plus sur l'axe (apres ceux
    // du meme instant : la barre, son chiffrage). Une place qui croiserait
    // sa voisine est oubliee.
    for &q in &onsets {
        let Some(u) = setup.place_of(q) else {
            continue;
        };
        if pts.len() + 1 >= draw::WARP_N {
            break;
        }
        let j = bar_q
            .partition_point(|&b| b <= q + 1e-9)
            .saturating_sub(1)
            .min(areas.len().saturating_sub(1));
        let Some(&(a0, a1)) = areas.get(j) else {
            continue;
        };
        let x = a0 + u * (a1 - a0);
        let k = pts.partition_point(|p| p.0 <= q + 1e-9);
        let prev = if k > 0 { pts[k - 1].1 } else { f32::MIN };
        let next = pts.get(k).map_or(f32::MAX, |p| p.1);
        if x >= prev && x < next - 0.5 {
            pts.insert(k, (q, x));
        }
    }
    let geo = Geo {
        sx,
        scroll: bstart(sy.m0),
        ppq: (width as f64 / span) as f32,
        s: sc(),
        // Seules les notes du systeme : celles de la mesure voisine sont
        // sur la ligne d'avant ou d'apres.
        clip: (sx + pad - 0.5, 0.0, width, page_h()),
        pad,
        lw: s(0.65),
        margin: 0.0,
        warp: Warp::new(&pts),
    };
    let gap = s(GAP);
    let tg = s(TAB_GAP);
    // Les staves : (haut, bas).
    let staff = r.staff.map(|o| (y + o, y + o + 4.0 * gap));
    let tabs = r
        .tab
        .map(|o| (y + o, y + o + (nstr.max(1) - 1) as f32 * tg));
    let (sig_n, sig_d) = eng.sig;
    if let Some((top, _)) = staff {
        for k in 0..5 {
            cv.fill_rect(x0, top + k as f32 * gap - line * 0.5, xr - x0, line, ink);
        }
        // La cle de sol, l'octave en dessous (la guitare sonne une octave
        // plus bas qu'elle ne s'ecrit).
        text.draw(
            cv,
            Font::new(3, s(40.0) as u16, 400),
            x0 + s(3.0),
            top + 4.0 * gap + s(8.0),
            &draw::CLEF.to_string(),
            ink,
        );
        text.draw(
            cv,
            Font::new(0, s(8.0) as u16, 700),
            x0 + s(12.0),
            top + 4.0 * gap + s(19.0),
            "8",
            ink,
        );
        // L'armure, sur chaque systeme.
        draw::key_sig(
            cv,
            text,
            x0 + s(HEAD) - s(6.0),
            top,
            gap,
            s(KEY_STEP),
            eng.key.fifths,
            ink,
        );
        if first {
            time_sig(
                cv,
                text,
                ink,
                x0 + s(HEAD) + kw - s(2.0),
                top,
                2.0 * gap,
                sig_n,
                sig_d,
            );
        }
    }
    if let Some((top, _)) = tabs {
        for k in 0..nstr {
            cv.fill_rect(x0, top + k as f32 * tg - line * 0.5, xr - x0, line, ink);
        }
        let ft = Font::new(0, s(11.0) as u16, 700);
        let h = (nstr.max(2) - 1) as f32 * tg;
        for (k, c) in ["T", "A", "B"].iter().enumerate() {
            let cy = top + h * (0.2 + 0.3 * k as f32);
            cv.fill_rect(x0 + s(5.0), cy - s(5.5), s(12.0), s(11.0), th.bg);
            text.draw_in(
                cv,
                ft,
                x0 + s(3.0),
                cy - s(7.0),
                s(16.0),
                s(14.0),
                c,
                ink,
                Align::Center,
            );
        }
        if first && staff.is_none() {
            time_sig(
                cv,
                text,
                ink,
                x0 + s(HEAD) - s(2.0),
                top,
                h * 0.5,
                sig_n,
                sig_d,
            );
        }
    }
    // Le trait qui ouvre le systeme, d'une portee a l'autre.
    let top = staff.or(tabs).map_or(y, |v| v.0);
    let bot = tabs.or(staff).map_or(y, |v| v.1);
    cv.fill_rect(x0, top, bar_w, bot - top, ink);
    // Les reprises qui s'ouvrent (avant un chiffrage qui change).
    for m in sy.m0..sy.m1 {
        if rep_room(it, m) <= 0.0 {
            continue;
        }
        let bx = bar_x[(m - sy.m0) as usize];
        for (a, b) in [staff, tabs].into_iter().flatten() {
            repeat_bar(cv, ink, bx, a, b, true);
        }
    }
    // Les chiffrages qui changent, au debut de leur mesure.
    for m in sy.m0..sy.m1 {
        if sig_room(eng, m) <= 0.0 {
            continue;
        }
        let (n, d) = eng.sig_of(m);
        let bx = bar_x[(m - sy.m0) as usize] + s(1.0) + rep_room(it, m);
        if let Some((top, _)) = staff {
            time_sig(cv, text, ink, bx, top, 2.0 * gap, n, d);
        } else if let Some((top, _)) = tabs {
            let h = (nstr.max(2) - 1) as f32 * tg;
            time_sig(cv, text, ink, bx, top, h * 0.5, n, d);
        }
    }
    // Les marques au-dessus de la portee (tempo, « x3 ») passent au-dessus
    // de la note la plus haute du systeme.
    let mark_y = {
        let top = staff.or(tabs).map_or(y, |v| v.0);
        match staff {
            Some((st, _)) => {
                let maxpos = eng
                    .signs
                    .iter()
                    .filter(|sg| sg.measure >= sy.m0 && sg.measure < sy.m1)
                    .flat_map(|sg| eng.events[sg.ev].notes.iter())
                    .filter_map(|&n| it.doc.get(n))
                    .map(|n| cp_tab::key::spell(n.pitch + 12, eng.key.fifths).staff_pos())
                    .max()
                    .unwrap_or(8);
                let note_top = st + 4.0 * gap - maxpos as f32 * gap * 0.5 - gap;
                note_top.min(top) - s(15.0)
            }
            None => top - s(15.0),
        }
    };
    // Les barres de mesure ; la double barre a la fin du morceau ; la
    // reprise qui se ferme (« x3 » au-dessus quand elle se joue plus de deux
    // fois).
    for m in sy.m0 + 1..=sy.m1 {
        let x = bar_x[(m - sy.m0) as usize].min(xr);
        if let Some(rp) = it.repeats.iter().find(|r| r.m0 + r.len == m).copied() {
            for (a, b) in [staff, tabs].into_iter().flatten() {
                repeat_bar(cv, ink, x, a, b, false);
            }
            if rp.times > 2 {
                text.draw_in(
                    cv,
                    Font::new(0, s(9.0) as u16, 700),
                    x - s(40.0),
                    mark_y,
                    s(40.0),
                    s(12.0),
                    &format!("\u{00d7}{}", rp.times),
                    ink,
                    Align::Right,
                );
            }
            continue;
        }
        for (a, b) in [staff, tabs].into_iter().flatten() {
            if m == sy.m1 && last {
                cv.fill_rect(xr - s(2.4), a, s(2.4), b - a, ink);
                cv.fill_rect(xr - s(5.4), a, bar_w, b - a, ink);
            } else {
                cv.fill_rect(x - bar_w, a, bar_w, b - a, ink);
            }
        }
    }
    // Les changements de tempo du systeme : une noire et sa valeur,
    // au-dessus de la portee, a leur place.
    if let Some(mt) = it.meter.clone().filter(|_| setup.show_tempo) {
        let (q0, q1) = (eng.qn(eng.bar_start(sy.m0)), eng.qn(eng.bar_start(sy.m1)));
        for &(q, bpm) in mt
            .tempos
            .iter()
            .filter(|t| t.0 >= q0 - 1e-9 && t.0 < q1 - 1e-9 && t.0 > eng.origin_qn + 1e-9)
        {
            let tx = geo.x(q) + geo.pad;
            let fq = Font::new(3, s(12.0) as u16, 400);
            let note = '\u{2669}'.to_string();
            let nw = text.measure(fq, &note);
            let ty = mark_y;
            text.draw_in(
                cv,
                fq,
                tx,
                ty - s(2.0),
                nw,
                s(15.0),
                &note,
                ink,
                Align::Left,
            );
            let b = if (bpm - bpm.round()).abs() < 0.05 {
                format!("= {}", bpm.round() as i64)
            } else {
                format!("= {bpm:.1}")
            };
            text.draw_in(
                cv,
                Font::new(0, s(9.0) as u16, 700),
                tx + nw + s(2.0),
                ty,
                s(60.0),
                s(12.0),
                &b,
                ink,
                Align::Left,
            );
        }
    }
    // Le numero de la premiere mesure (des la deuxieme ligne).
    if !first && setup.bar_numbers {
        text.draw_in(
            cv,
            Font::new(0, s(8.0) as u16, 400),
            x0,
            top - s(19.0),
            s(40.0),
            s(11.0),
            &(sy.m0 + 1).to_string(),
            th.text_faint,
            Align::Left,
        );
    }
    // Les notes, rognees au systeme (une glisse ou un bend qui en sort est
    // coupe au bord, comme sur une partition) ; leurs cibles retenues.
    let clip = (sx - s(14.0), 0.0, xr - sx + s(14.5), page_h());
    if cv.push_clip(clip.0, clip.1, clip.2, clip.3) {
        if let Some((top, _)) = staff {
            draw::draw_score(
                cv,
                text,
                th,
                it,
                0,
                0,
                geo,
                top,
                None,
                Hit::None,
                boxes,
                clip,
            );
        }
        if let Some((top, _)) = tabs {
            draw::draw_tab(
                cv,
                text,
                th,
                it,
                0,
                0,
                geo,
                top,
                tg,
                None,
                Hit::None,
                boxes,
                clip,
                staff.is_none(),
                false,
            );
        }
    }
    cv.pop_clip();
    let cols = onsets.iter().map(|&q| (q, geo.x(q))).collect();
    SysGeo {
        top,
        bot,
        x0,
        x1: xr,
        m0: sy.m0,
        m1: sy.m1,
        key: sy.m0 as f64,
        bars: bar_x,
        bar_q,
        areas,
        pts,
        cols,
        manual: false,
    }
}

/// La mesure (4 sur 4) : deux chiffres l'un sur l'autre, chacun sur `half`
/// de hauteur.
#[allow(clippy::too_many_arguments)]
fn time_sig(
    cv: &mut Canvas<'_>,
    text: &mut TextCache,
    ink: Color,
    x: f32,
    top: f32,
    half: f32,
    n: i32,
    d: i32,
) {
    let f = Font::new(0, (half * 1.35) as u16, 700);
    let w = s(16.0);
    for (k, v) in [n, d].into_iter().enumerate() {
        text.draw_in(
            cv,
            f,
            x,
            top + k as f32 * half - half * 0.12,
            w,
            half,
            &v.to_string(),
            ink,
            Align::Center,
        );
    }
}
