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

use cp_gfx::pdf::{self, Page};
use cp_gfx::text::{Align, Font, TextCache};
use cp_gfx::{Canvas, Color, Scratch, Surface, hex};
use cp_tab::engrave::Engraved;
use cp_ui::Theme;

use crate::draw::{self, Geo, Warp};
use crate::{HBox, Hit, Item, Lane, Lanes, Track};

pub const DPI: f32 = 300.0;
/// A4 a 300 DPI.
pub const PAGE_W: i32 = 2480;
pub const PAGE_H: i32 = 3508;
/// L'echelle des tailles de la vue (ecrites a 96 DPI) : une note a la meme
/// taille sur la page que sur un ecran a 96 DPI.
const S: f32 = DPI / 96.0;
/// Les mesures d'un systeme, au plus.
const MAX_BARS: i64 = 6;

fn s(v: f32) -> f32 {
    v * S
}

fn mm(v: f32) -> f32 {
    v / 25.4 * DPI
}

const MARGIN_X: f32 = 15.0;
const MARGIN_TOP: f32 = 14.0;
const MARGIN_BOTTOM: f32 = 16.0;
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
    let cw = PAGE_W as f32 - 2.0 * mm(MARGIN_X);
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
pub(crate) fn systems(need: &[f32], bq: &[f64], room: &[f32], first_w: f32, w: f32) -> Vec<System> {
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
        while m + k < n && (k as i64) < MAX_BARS && sum + nat(m + k) <= avail {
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
    let mut th = Theme::dark(S);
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
    let mut pages: Vec<Page> = Vec::new();
    let title = title_of(&item.name);
    let (n, sys) = render(item, lanes, text, &mut |surf| pages.push(Page::of(surf)));
    Printed {
        pdf: pdf::write(&pages, pdf::A4_PT, &title),
        pages: pages.len(),
        systems: sys,
        measures: n,
    }
}

/// Dessine les pages une a une ; `page` recoit chacune des qu'elle est
/// finie. Rend (mesures, systemes).
pub(crate) fn render(
    item: &Item,
    lanes: Lanes,
    text: &mut TextCache,
    page: &mut dyn FnMut(&Surface),
) -> (i64, usize) {
    if item.free {
        return render_free(item, lanes, text, page);
    }
    let th = paper_theme();
    let mut it = item.clone();
    // Les fantomes sont des propositions : pas sur papier.
    it.detect.ghosts = false;
    let eng = it.engraved().clone();
    let tun = it.detect.tuning();
    let nstr = tun.strings.len();
    let (mut score, mut tab) = (lanes.on(Lane::Score), lanes.on(Lane::Tab));
    if !score && !tab {
        (score, tab) = (true, true);
    }
    let r = rows(score, tab, nstr, true);
    let bq: Vec<f64> = (0..eng.measures)
        .map(|m| eng.bar_len(m) as f64 / eng.grid.max(1) as f64)
        .collect();
    let room: Vec<f32> = (0..eng.measures)
        .map(|m| sig_room(&eng, m) + rep_room(&it, m) + rep_end_room(&it, m))
        .collect();
    let x0 = mm(MARGIN_X);
    let cw = PAGE_W as f32 - 2.0 * x0;
    let need = need_ppq(&eng);
    let (first_w, w) = avail(key_w(eng.key.fifths, r.staff.is_some()));
    let sys = systems(&need, &bq, &room, first_w, w);
    let bottom = PAGE_H as f32 - mm(MARGIN_BOTTOM);

    // Combien de pages : les systemes empiles, la premiere sous son en-tete.
    let head_h = s(64.0);
    let sys_gap = s(14.0);
    let mut breaks: Vec<usize> = vec![0];
    let mut y = mm(MARGIN_TOP) + head_h;
    for k in 0..sys.len() {
        if y + r.h > bottom && k > *breaks.last().unwrap_or(&0) {
            breaks.push(k);
            y = mm(MARGIN_TOP);
        }
        y += r.h + sys_gap;
    }
    let npages = breaks.len();

    let mut surf = Surface::new(PAGE_W, PAGE_H);
    let mut scratch = Scratch::default();
    for (p, &k0) in breaks.iter().enumerate() {
        let k1 = breaks.get(p + 1).copied().unwrap_or(sys.len());
        let mut cv = Canvas::new(&mut surf, &mut scratch);
        cv.clear(th.bg);
        let mut y = mm(MARGIN_TOP);
        if p == 0 {
            draw_header(&mut cv, text, &th, &it, &eng, x0, y, cw);
            y += head_h;
        }
        for (k, sy) in sys.iter().enumerate().take(k1).skip(k0) {
            let last = k + 1 == sys.len();
            draw_system(
                &mut cv,
                text,
                &th,
                &mut it,
                &eng,
                sy,
                k == 0,
                last,
                x0,
                y,
                r,
                nstr,
            );
            y += r.h + sys_gap;
        }
        if npages > 1 {
            text.draw_in(
                &mut cv,
                Font::new(0, s(8.5) as u16, 400),
                0.0,
                PAGE_H as f32 - mm(10.0),
                PAGE_W as f32,
                s(12.0),
                &format!("{} / {npages}", p + 1),
                th.text_faint,
                Align::Center,
            );
        }
        drop(cv);
        page(&surf);
    }
    (eng.measures, sys.len())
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
pub(crate) fn free_lines(
    cols: &[(f64, Vec<usize>)],
    ends: &[f64],
    bpm: f64,
    avail: f32,
) -> Vec<(usize, usize, Vec<f32>)> {
    let sec = |q: f64| q * 60.0 / bpm.max(1.0);
    let pps = s(FREE_PPS);
    let step = |k: usize| {
        let dt = (sec(cols[k].0) - sec(cols[k - 1].0)).min(FREE_MAX_GAP_S);
        (dt as f32 * pps).max(s(NOTE_GAP))
    };
    let mut out = Vec::new();
    let mut a = 0usize;
    while a < cols.len() {
        let mut xs = vec![0.0f32];
        let mut end = ends[a];
        let mut silence: Option<usize> = None;
        let mut b = a + 1;
        while b < cols.len() && b - a < FREE_MAX_COLS {
            let x = xs[xs.len() - 1] + step(b);
            if x > avail {
                break;
            }
            if sec(cols[b].0) - sec(end) > cp_tab::score::PHRASE_GAP_S {
                silence = Some(b);
            }
            end = end.max(ends[b]);
            xs.push(x);
            b += 1;
        }
        if b < cols.len() {
            if let Some(c) = silence.filter(|&c| c > a + (b - a) / 3) {
                b = c;
                xs.truncate(b - a);
            }
        }
        out.push((a, b, xs));
        a = b;
    }
    out
}

/// Un jeu libre en pages : ni mesure, ni chiffrage, ni barre. Les notes
/// a leur place dans le temps (un long silence ne prend qu'une seconde),
/// a la meme echelle d'une ligne a l'autre.
fn render_free(
    item: &Item,
    lanes: Lanes,
    text: &mut TextCache,
    page: &mut dyn FnMut(&Surface),
) -> (i64, usize) {
    let th = paper_theme();
    let mut it = item.clone();
    it.detect.ghosts = false;
    let tun = it.detect.tuning();
    let nstr = tun.strings.len();
    let (mut score, mut tab) = (lanes.on(Lane::Score), lanes.on(Lane::Tab));
    if !score && !tab {
        (score, tab) = (true, true);
    }
    let r = rows(score, tab, nstr, false);
    let fifths = it
        .key
        .unwrap_or_else(|| cp_tab::key::detect(&it.doc))
        .fifths;
    let kw = key_w(fifths, r.staff.is_some());
    let x0 = mm(MARGIN_X);
    let cw = PAGE_W as f32 - 2.0 * x0;
    let head = s(HEAD) + kw;
    let pad = s(6.0);
    let avail = cw - head - pad - s(NOTE_GAP);
    let cols = draw::free_columns(&it.doc, it.bpm);
    let ends: Vec<f64> = cols
        .iter()
        .map(|c| c.1.iter().map(|&n| it.doc[n].qn1).fold(f64::MIN, f64::max))
        .collect();
    let lines = free_lines(&cols, &ends, it.bpm, avail);
    let bottom = PAGE_H as f32 - mm(MARGIN_BOTTOM);
    let head_h = s(64.0);
    let sys_gap = s(14.0);
    let mut breaks: Vec<usize> = vec![0];
    let mut y = mm(MARGIN_TOP) + head_h;
    for k in 0..lines.len() {
        if y + r.h > bottom && k > *breaks.last().unwrap_or(&0) {
            breaks.push(k);
            y = mm(MARGIN_TOP);
        }
        y += r.h + sys_gap;
    }
    let npages = breaks.len().max(1);
    let mut surf = Surface::new(PAGE_W, PAGE_H);
    let mut scratch = Scratch::default();
    let ink = th.text;
    let line = s(0.5);
    let gap = s(GAP);
    let tg = s(TAB_GAP);
    for p in 0..npages {
        let k0 = breaks.get(p).copied().unwrap_or(0);
        let k1 = breaks.get(p + 1).copied().unwrap_or(lines.len());
        let mut cv = Canvas::new(&mut surf, &mut scratch);
        cv.clear(th.bg);
        let mut y = mm(MARGIN_TOP);
        if p == 0 {
            draw_free_header(&mut cv, text, &th, &it, x0, y, cw);
            y += head_h;
        }
        for (k, (a, b, xs)) in lines.iter().enumerate().take(k1).skip(k0) {
            let last = k + 1 == lines.len();
            let nat = xs.last().copied().unwrap_or(0.0);
            // Le temps garde la meme echelle d'une ligne a l'autre : seule
            // une ligne presque pleine s'etire jusqu'au bord.
            let f = if !last && nat > avail * 0.85 {
                avail / nat.max(1e-3)
            } else {
                1.0
            };
            let sx = x0 + head;
            let xr = x0 + cw;
            let mut pts: Vec<(f64, f32)> = (*a..*b)
                .zip(xs.iter())
                .map(|(c, &x)| (cols[c].0, sx + x * f))
                .collect();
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
                s: S,
                clip: (sx - 1.0, 0.0, xr - sx + 2.0, PAGE_H as f32),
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
            let mut none: Vec<HBox> = Vec::new();
            let clip = (sx - s(14.0), 0.0, xr - sx + s(14.5), PAGE_H as f32);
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
                        &mut none,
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
                        &mut none,
                        clip,
                        false,
                        false,
                    );
                }
            }
            cv.pop_clip();
            y += r.h + sys_gap;
        }
        if npages > 1 {
            text.draw_in(
                &mut cv,
                Font::new(0, s(8.5) as u16, 400),
                0.0,
                PAGE_H as f32 - mm(10.0),
                PAGE_W as f32,
                s(12.0),
                &format!("{} / {npages}", p + 1),
                th.text_faint,
                Align::Center,
            );
        }
        drop(cv);
        page(&surf);
    }
    (0, lines.len())
}

/// Le titre, « ad lib. » (pas de tempo), l'accord.
fn draw_free_header(
    cv: &mut Canvas<'_>,
    text: &mut TextCache,
    th: &Theme,
    it: &Item,
    x0: f32,
    y: f32,
    cw: f32,
) {
    let ink = th.text;
    text.draw_in(
        cv,
        Font::new(0, s(21.0) as u16, 700),
        x0,
        y,
        cw,
        s(30.0),
        &title_of(&it.name),
        ink,
        Align::Center,
    );
    let yi = y + s(38.0);
    let fi = Font::new(0, s(10.0) as u16, 400);
    text.draw_in(
        cv,
        Font::new(0, s(11.0) as u16, 400),
        x0,
        yi - s(1.0),
        s(120.0),
        s(15.0),
        "ad lib.",
        ink,
        Align::Left,
    );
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
fn draw_header(
    cv: &mut Canvas<'_>,
    text: &mut TextCache,
    th: &Theme,
    it: &Item,
    eng: &Engraved,
    x0: f32,
    y: f32,
    cw: f32,
) {
    let ink = th.text;
    text.draw_in(
        cv,
        Font::new(0, s(21.0) as u16, 700),
        x0,
        y,
        cw,
        s(30.0),
        &title_of(&it.name),
        ink,
        Align::Center,
    );
    let yi = y + s(38.0);
    let fi = Font::new(0, s(10.0) as u16, 400);
    // Le tempo : une noire, puis sa valeur.
    let fq = Font::new(3, s(15.0) as u16, 400);
    let note = '\u{2669}'.to_string();
    let nw = text.measure(fq, &note);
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
    if it.bpm > 0.0 {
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
    sy: &System,
    first: bool,
    last: bool,
    x0: f32,
    y: f32,
    r: Rows,
    nstr: usize,
) {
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
    let geo = Geo {
        sx,
        scroll: bstart(sy.m0),
        ppq: (width as f64 / span) as f32,
        s: S,
        // Seules les notes du systeme : celles de la mesure voisine sont
        // sur la ligne d'avant ou d'apres.
        clip: (sx + pad - 0.5, 0.0, width, PAGE_H as f32),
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
    if let Some(mt) = it.meter.clone() {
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
    if !first {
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
    // coupe au bord, comme sur une partition).
    let mut none: Vec<HBox> = Vec::new();
    let clip = (sx - s(14.0), 0.0, xr - sx + s(14.5), PAGE_H as f32);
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
                &mut none,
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
                &mut none,
                clip,
                staff.is_none(),
                false,
            );
        }
    }
    cv.pop_clip();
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
