//! LA FENETRE D'UN EFFET MAISON : un clic sur lui dans la Session ouvre son
//! device de la WorkStation, seul et en grand (`cp_fxcview::View::solo`), a la
//! place de la fenetre de REAPER.
//!
//! - UNE fenetre par effet, sur n'importe quelle piste, que la WorkStation la
//!   montre ou non. Elle ne tient que deux GUID (la piste, l'effet) et relit
//!   leur place : la chaine peut bouger dessous. L'effet parti, elle se ferme.
//! - ELLE NE GARDE RIEN : ses valeurs viennent de l'effet, ses modulations de
//!   l'etat que la WorkStation range sur la piste. Un bouton tourne s'ecrit
//!   dans l'effet, ou dans la base de son lien (`fxc_put_base`), exactement
//!   comme un bouton de la tranche de la Session.
//! - CE QUI BOUGE SEUL (une modulation, la reduction d'un compresseur) se lit
//!   a chaque image ; le reste au battement ; l'etat de la piste, sa chaine et
//!   ses liens trois fois par seconde.
//! - Un geste : un pas d'annulation, a son nom.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use cp_abi::{VIEW_FLOAT, WM_CP_ACCEL, WM_CP_FRAME};
use cp_fxc::house::Kind;
use cp_fxc::links::{Chain, ChainFx, Ctx, Plan, output_of};
use cp_fxc::model::{Src, Track, pkey, split_pkey};
use cp_fxc::rollkind::RollSets;
use cp_fxc::slots::{FxKind, fx_kind, shapes};
use cp_fxc::srcamp::Tempo;
use cp_fxcview::{Act, AmpData, Ctl, Data, FxRow, KeyUse, ModRow, ParamRow, Pin, View};
use cp_gfx::IRect;
use cp_sys::fxc::Tk;
use cp_sys::module::key_event;
use cp_sys::reaper::Reaper;
use cp_sys::ui;
use cp_sys::win::{self, Hwnd, WinMsg};
use cp_ui::pop::{Entry, Out, Pop};
use cp_ui::{Button, Ev, Theme};

use crate::gtab::LOOK;
use crate::modkey::mods_of;
use crate::{App, SECTION, WinOp, hi16, lo16, msg};

const IDENT: &str = "cp_studio_fxwin";
/// La cle des fenetres ouvertes, d'un chargement du module au suivant.
const KEEP: &str = "fxwins";

/// Le menu du clic droit.
const POP: u32 = 1;
const M_DEFAULT: u32 = 1;
const M_BYPASS: u32 = 2;
const M_STATION: u32 = 3;
const M_PLUGIN: u32 = 4;
const M_CLOSE: u32 = 5;

/// Ce que la fenetre montre, relu dans REAPER.
struct Model {
    /// La piste et l'effet : leurs GUID, leur place a la derniere lecture.
    track: String,
    fx: String,
    at: Option<(Tk, usize)>,
    kind: Kind,
    track_name: String,
    /// L'effet (une rangee, toujours).
    rows: Vec<FxRow>,
    /// L'etat de la WorkStation sur la piste (son texte), et ce qui s'en
    /// deduit.
    text: String,
    t: Track,
    chain: Chain,
    plan: Plan,
    /// Les parametres qu'un lien tient.
    linked: Vec<usize>,
    /// Les sources qui menent un bouton d'ici : leur valeur vive.
    slots: Vec<i32>,
    src: BTreeMap<i32, f64>,
    smooth: crate::fxc_smooth::Smooth,
    mods: Vec<ModRow>,
    alive: Option<(f64, Instant)>,
    /// Du son traverse l'EQ 3 : son spectre bouge.
    eq_live: bool,
    tempo: Tempo,
    /// Rien ici : ce que `Data` demande d'une WorkStation.
    heads: BTreeMap<i32, f64>,
    roll: RollSets,
}

pub(crate) struct FxWin {
    pub hwnd: Hwnd,
    frame: crate::frame::Frame,
    theme: Theme,
    theme_key: Vec<Option<(u8, u8, u8)>>,
    tracking: bool,
    closing: bool,
    releasing: bool,
    tip: Option<crate::tip::Tip>,
    hover: (Ctl, Instant),
    pub view: View,
    m: Model,
    /// Le nom du pas d'annulation ouvert par le geste en cours.
    edit: Option<String>,
    /// Le bouton du menu ouvert.
    menu_on: Option<usize>,
}

/// Les fenetres ouvertes, et celles qu'on attend (ouvrir et fermer se font au
/// battement, jamais pendant un message : [`WinOp`]).
#[derive(Default)]
pub(crate) struct FxWins {
    pub list: Vec<FxWin>,
    ask: Vec<(String, String)>,
    close: Vec<Hwnd>,
    /// La place de la fenetre de chaque effet (son GUID), le temps de la
    /// session.
    places: BTreeMap<String, (i32, i32, i32, i32)>,
    ticks: u32,
}

/// La vue sur ses donnees : seul l'effet, sa piste et ses modulations.
fn data(m: &Model) -> Data<'_> {
    Data {
        track: Some(&m.track_name),
        blank: None,
        track_guid: &m.track,
        peak: None,
        locked: false,
        track_num: 0,
        track_color: None,
        away: None,
        t: &m.t,
        fx: &m.rows,
        inner: &[],
        plan: &m.plan,
        bridge: m.chain.find(FxKind::Bridge).is_some(),
        engine_runs: false,
        heads: &m.heads,
        seq: None,
        source: None,
        source_samples: [""; cp_source::LAYERS],
        source_waves: [&[]; cp_source::LAYERS],
        macros: [0.0; 8],
        preset: "",
        modified: false,
        snapshot_label: String::new(),
        has_preset: false,
        morph: None,
        roll: &m.roll,
        links: 0,
        led: 0,
        src: &m.src,
        msg: None,
        kb_note: None,
        guids: Default::default(),
        capture: 0,
        mods: &m.mods,
        amp: AmpData {
            tempo: m.tempo,
            ..AmpData::default()
        },
        hist: None,
        batch: (None, 0),
        chords: Default::default(),
    }
}

/// Le tempo et la mesure du projet, pour les temps cales.
pub(crate) fn tempo_of(r: &Reaper) -> Tempo {
    let (num, den, bpm) = r.time_sig_at(0.0);
    Tempo {
        bpm: bpm.max(1.0),
        bar: cp_shape::Clock::bar_of(num as f64, den as f64),
    }
}

/// Les vu-metres d'un effet maison. Son compteur « Alive » arrete depuis
/// 400 ms : le DSP ne tourne plus, ils reviennent au repos.
pub(crate) fn read_meters(
    r: &Reaper,
    (t, fx): (Tk, usize),
    kind: Option<Kind>,
    of: &[(usize, f64)],
    seen: &mut Option<(f64, Instant)>,
) -> Vec<(usize, f64)> {
    let now = Instant::now();
    let slider = |i: usize| kind.and_then(|k| k.slider(i));
    let counts = |i: usize| slider(i).is_some_and(|s| s.label.contains("Alive"));
    let mut vals: Vec<(usize, f64)> = of
        .iter()
        .map(|(i, _)| (*i, r.xc_get_raw(t, fx, *i).0))
        .collect();
    let Some(a) = vals.iter().find(|(i, _)| counts(*i)).map(|v| v.1) else {
        return vals;
    };
    let e = seen.get_or_insert((a, now));
    if e.0 != a {
        *e = (a, now);
    }
    if now.duration_since(e.1) > Duration::from_millis(400) {
        for (i, v) in vals.iter_mut().filter(|(i, _)| !counts(*i)) {
            *v = slider(*i).map_or(*v, |s| s.def);
        }
    }
    vals
}

/// Toutes les sources d'un parametre, celles qui modulent ses montants
/// comprises.
fn slots_of(srcs: &[Src], out: &mut Vec<i32>) {
    for s in srcs {
        out.push(s.slot);
        slots_of(&s.dmods, out);
    }
}

/// Ou poser une fenetre neuve de taille `s` : a cote de la Session `host`
/// (x, y, w, h), a la hauteur de la souris, la ou il y a la place ; sinon
/// au-dessus de la souris, ou dessous. Toujours dans l'ecran `work`.
fn spot(
    host: (i32, i32, i32, i32),
    (mx, my): (i32, i32),
    s: (i32, i32),
    work: (i32, i32, i32, i32),
) -> (i32, i32) {
    const GAP: i32 = 8;
    let (wx, wy, ww, wh) = work;
    let (hx, _, hw, _) = host;
    let mid = my - s.1 / 2;
    let (left, right) = (hx - GAP - s.0, hx + hw + GAP);
    let (x, y) = if right + s.0 <= wx + ww {
        (right, mid)
    } else if left >= wx {
        (left, mid)
    } else if my - 24 - s.1 >= wy {
        (mx - s.0 / 2, my - 24 - s.1)
    } else {
        (mx - s.0 / 2, my + 24)
    };
    let top = |lo: i32, len: i32, v: i32, size: i32| v.min(lo + len - size).max(lo);
    (top(wx, ww, x, s.0), top(wy, wh, y, s.1))
}

impl Model {
    fn new(track: String, fx: String, kind: Kind) -> Model {
        Model {
            track,
            fx,
            at: None,
            kind,
            track_name: String::new(),
            rows: Vec::new(),
            text: "?".into(),
            t: Track::default(),
            chain: Chain::default(),
            plan: Plan::default(),
            linked: Vec::new(),
            slots: Vec::new(),
            src: BTreeMap::new(),
            smooth: Default::default(),
            mods: Vec::new(),
            alive: None,
            eq_live: false,
            tempo: Tempo::default(),
            heads: BTreeMap::new(),
            roll: RollSets::default(),
        }
    }

    /// Le titre de la fenetre : l'effet, sa piste.
    fn title(&self) -> String {
        let fx = self.kind.spec().title;
        match self.track_name.as_str() {
            "" => fx.to_string(),
            t => format!("{fx} \u{00b7} {t}"),
        }
    }

    /// Quelque chose bouge-t-il seul ?
    fn moves(&self) -> bool {
        self.eq_live
            || !self.slots.is_empty()
            || self.rows.first().is_some_and(|f| !f.meters.is_empty())
    }

    /// Les sources vives, et ce qu'elles font jouer aux boutons ; vrai si
    /// l'image change.
    fn live(&mut self, r: &Reaper) -> bool {
        let Some((t, fx)) = self.at else { return false };
        let mut moved = false;
        let now = self.smooth.now();
        for &s in &self.slots {
            let Some((sfx, p)) = output_of(s, &self.chain) else {
                continue;
            };
            let raw = r.xc_get_raw(t, sfx, p).0;
            let v = match s {
                -2 | -1 => raw,
                _ => self.smooth.feed(s, raw, now, false),
            };
            moved |= self.src.insert(s, v).is_none_or(|w| (w - v).abs() > 1e-6);
            // Le pad en marche : la position que joue le bridge.
            match s {
                -1 => self.t.pad.x = v.clamp(0.0, 1.0),
                -2 => self.t.pad.y = v.clamp(0.0, 1.0),
                _ => {}
            }
        }
        let lives: Vec<(usize, f64)> = {
            let d = data(self);
            let ps = self.rows.iter().flat_map(|f| f.params.iter());
            ps.enumerate()
                .filter(|(_, p)| self.linked.contains(&p.index))
                .filter_map(|(i, p)| {
                    let ps = self.t.params.get(&p.key)?;
                    Some((i, cp_fxcview::live_of(&d, &p.key, ps)))
                })
                .collect()
        };
        let Some(row) = self.rows.first_mut() else {
            return moved;
        };
        for (i, v) in lives {
            moved |= (row.params[i].live - v).abs() > 1e-6;
            row.params[i].live = v;
        }
        if !row.meters.is_empty() {
            let m = read_meters(r, (t, fx), Some(self.kind), &row.meters, &mut self.alive);
            moved |= m != row.meters;
            row.meters = m;
        }
        moved
    }
}

impl App {
    // -----------------------------------------------------------------------
    // Ouvrir, fermer
    // -----------------------------------------------------------------------

    /// La fenetre de cet effet s'ouvre, ou se ferme si elle l'etait.
    pub(crate) fn fxw_toggle(&mut self, track: &str, fx: &str) {
        match self.fxw_at(track, fx) {
            Some(i) => self.fxw.close.push(self.fxw.list[i].hwnd),
            None => self.fxw.ask.push((track.into(), fx.into())),
        }
    }

    /// La meme, mais jamais fermee : le menu « Open ».
    pub(crate) fn fxw_show(&mut self, track: &str, fx: &str) {
        match self.fxw_at(track, fx) {
            Some(i) => {
                win::show(self.fxw.list[i].hwnd);
            }
            None => self.fxw.ask.push((track.into(), fx.into())),
        }
    }

    pub(crate) fn fxw_at(&self, track: &str, fx: &str) -> Option<usize> {
        (self.fxw.list.iter()).position(|w| w.m.fx == fx && w.m.track == track && !w.closing)
    }

    fn fxw_open(&mut self, track: String, fx: String) {
        if let Some(i) = self.fxw_at(&track, &fx) {
            win::show(self.fxw.list[i].hwnd);
            return;
        }
        let r = self.r;
        let Some((t, k)) = r
            .xc_track(&track)
            .and_then(|t| Some((t, r.xc_fx_index(t, &fx)?)))
        else {
            return;
        };
        let Some(kind) = self.fxw_kind(t, k) else {
            return;
        };
        let mut m = Model::new(track, fx, kind);
        self.fxw_read(&mut m, true);
        // Sa taille : la derniere de cet effet, sinon juste ce qu'il lui faut.
        let host = self.ses.win.as_ref().map(|w| w.hwnd);
        let near = host.filter(|h| win::is_window(*h));
        let (mx, my) = ui::cursor_pos();
        let scale = near.map_or(96, ui::dpi) as f32 / 96.0;
        let th = self.reaper_theme(scale);
        let size = {
            let d = data(&m);
            m.rows.first().map(|f| cp_fxcview::solo_size(&d, f, &th))
        };
        let Some((cw, ch)) = size.map(|s| (s.0 as i32, s.1 as i32)) else {
            return;
        };
        // Le cadre, a peu pres (corrige juste apres).
        let (fw, fh) = ((16.0 * scale) as i32, (39.0 * scale) as i32);
        let known = self.fxw.places.get(&m.fx).copied();
        let place = known.unwrap_or_else(|| {
            let s = (cw + fw, ch + fh);
            let rc = near.map_or((mx, my, 0, 0), |h| {
                let r = ui::window_rect(h);
                (r.left, r.top, r.right - r.left, r.bottom - r.top)
            });
            let (mut x, mut y) = spot(rc, (mx, my), s, ui::work_area(mx, my));
            // Une autre y est deja : un pas a cote, en escalier.
            let step = (28.0 * scale) as i32;
            while (self.fxw.list.iter()).any(|w| {
                let o = ui::window_rect(w.hwnd);
                (o.left - x).abs() < step / 2 && (o.top - y).abs() < step / 2
            }) {
                x += step;
                y += step;
            }
            (x, y, s.0, s.1)
        });
        let title = m.title();
        let (x, y, w, h) = place;
        // Une coordonnee negative (un ecran a gauche) : Windows choisirait la
        // place a notre facon de le dire ; on la pose juste apres.
        let Some(hwnd) =
            (self.host).create_view(&title, IDENT, x.max(0), y.max(0), w, h, VIEW_FLOAT)
        else {
            self.host
                .error("la fenetre d'un effet n'a pas pu etre creee");
            return;
        };
        let (rw, rh) = match known {
            Some(_) => (w, h),
            None => {
                let c = ui::client_rect(hwnd);
                (w + cw - (c.right - c.left), h + ch - (c.bottom - c.top))
            }
        };
        ui::move_window(hwnd, x, y, rw, rh);
        self.fxw_adopt(hwnd, m);
        ui::set_focus(hwnd);
    }

    fn fxw_adopt(&mut self, hwnd: Hwnd, m: Model) {
        let r = self.r;
        let scale = ui::dpi(hwnd) as f32 / 96.0;
        self.fxw.list.push(FxWin {
            hwnd,
            frame: Default::default(),
            theme: self.reaper_theme(scale),
            theme_key: LOOK.iter().map(|k| r.theme_color(k)).collect(),
            tracking: false,
            closing: false,
            releasing: false,
            tip: None,
            hover: (Ctl::None, Instant::now()),
            view: View::solo(),
            m,
            edit: None,
            menu_on: None,
        });
        self.fxw_render(self.fxw.list.len() - 1, true);
    }

    fn fxw_close(&mut self, hwnd: Hwnd) {
        let Some(i) = self.fxw.list.iter().position(|w| w.hwnd == hwnd) else {
            return;
        };
        self.fxw_edit_end(i);
        let w = &mut self.fxw.list[i];
        w.closing = true;
        let rc = ui::window_rect(hwnd);
        self.fxw.places.insert(
            w.m.fx.clone(),
            (rc.left, rc.top, rc.right - rc.left, rc.bottom - rc.top),
        );
        self.host.frames(hwnd, false);
        self.host.destroy_window(hwnd);
        self.fxw.list.retain(|w| w.hwnd != hwnd);
    }

    /// Le module s'en va : ses fenetres restent au chargeur, le suivant les
    /// reprend ([`App::fxw_restore`]).
    pub(crate) fn fxw_shutdown(&mut self) {
        for i in 0..self.fxw.list.len() {
            self.fxw_edit_end(i);
        }
        let mut s = Vec::new();
        for w in &self.fxw.list {
            self.host.frames(w.hwnd, false);
            s.push(format!("{} {} {}", w.hwnd.0, w.m.track, w.m.fx));
        }
        self.r.ext_set(SECTION, KEEP, &s.join(";"), false);
    }

    pub(crate) fn fxw_restore(&mut self) {
        let Some(s) = self.ext(KEEP) else { return };
        self.r.ext_set(SECTION, KEEP, "", false);
        for one in s.split(';') {
            let mut p = one.split(' ');
            let h = p.next().and_then(|v| v.parse::<isize>().ok()).map(Hwnd);
            let (Some(h), Some(track), Some(fx)) = (h, p.next(), p.next()) else {
                continue;
            };
            if h.0 == 0 || !win::is_window(h) {
                continue;
            }
            let r = self.r;
            let kind = r
                .xc_track(track)
                .and_then(|t| Some((t, r.xc_fx_index(t, fx)?)))
                .and_then(|(t, k)| self.fxw_kind(t, k));
            let Some(kind) = kind else {
                self.host.destroy_window(h);
                continue;
            };
            let mut m = Model::new(track.into(), fx.into(), kind);
            self.fxw_read(&mut m, true);
            self.fxw_adopt(h, m);
        }
    }

    fn fxw_kind(&self, t: Tk, fx: usize) -> Option<Kind> {
        let r = self.r;
        let name = cp_fxc::slots::short_fx_name(&r.xc_fx_name(t, fx));
        crate::session::key::kind_of(&r, t, fx, &name)
    }

    // -----------------------------------------------------------------------
    // Lire
    // -----------------------------------------------------------------------

    /// Relit l'effet ; `full` : son etat, sa chaine, ses liens aussi. Faux :
    /// il n'est plus la.
    fn fxw_read(&self, m: &mut Model, full: bool) -> bool {
        let r = self.r;
        let at = r.xc_track(&m.track).and_then(|t| {
            let k = m.at.map(|a| a.1);
            let same = k.filter(|&k| r.xc_fx_guid(t, k).as_deref() == Some(m.fx.as_str()));
            Some((t, same.or_else(|| r.xc_fx_index(t, &m.fx))?))
        });
        let Some((t, fx)) = at else { return false };
        // La chaine a bouge : les liens d'avant visent d'autres places.
        let full = full || m.at != at || m.rows.is_empty();
        m.at = at;
        if full {
            self.fxw_read_all(m, (t, fx));
        }
        let Some(row) = m.rows.first_mut() else {
            return false;
        };
        row.enabled = r.xc_fx_enabled(t, fx);
        for p in row.params.iter_mut() {
            let linked = m.linked.contains(&p.index);
            let v = if linked {
                self.fxc_base(t, fx, p.index)
            } else {
                None
            }
            .unwrap_or_else(|| r.xc_get(t, fx, p.index));
            // Ce que la page montre de lui est sa base.
            if let Some(ps) = m.t.params.get_mut(&p.key) {
                ps.base = v;
            }
            // Sans modele (un lien pose a la main), ce qui joue ne se calcule
            // pas : sa base.
            let led = m.t.params.get(&p.key).is_some_and(|ps| ps.led());
            if !linked || !led {
                p.live = v;
            }
        }
        m.live(&r);
        true
    }

    fn fxw_read_all(&self, m: &mut Model, (t, fx): (Tk, usize)) {
        let r = self.r;
        m.track_name = r.xc_track_name(t).0;
        m.tempo = tempo_of(&r);
        let chain = (0..r.xc_fx_count(t))
            .map(|i| {
                let name = r.xc_fx_name(t, i);
                ChainFx {
                    guid: r.xc_fx_guid(t, i).unwrap_or_default(),
                    kind: Some(fx_kind(&name)),
                    nparams: r.xc_param_count(t, i),
                    name,
                }
            })
            .collect();
        m.chain = Chain { fx: chain };
        let text = self.fxc_stored_at(t, &m.track).unwrap_or_default();
        if text != m.text {
            m.t = cp_fxc::store::decode(&text).unwrap_or_default();
            m.text = text;
        }
        // Les polarites des formes qui menent un bouton d'ici.
        let mine = |k: &str| split_pkey(k).is_some_and(|(g, _)| g == m.fx);
        let mut slots = Vec::new();
        for (_, ps) in m.t.params.iter().filter(|(k, ps)| mine(k) && ps.led()) {
            slots_of(&ps.srcs, &mut slots);
            if ps.x || ps.y {
                slots.extend([-1, -2]);
            }
        }
        slots.sort_unstable();
        slots.dedup();
        m.src.retain(|s, _| slots.contains(s));
        let shapes_fx = m.chain.find(FxKind::Shapes);
        let mut ctx = Ctx::default();
        m.mods.clear();
        for &s in &slots {
            let Some((n, sfx)) = shapes::slot(s).zip(shapes_fx) else {
                continue;
            };
            let bi = r
                .xc_get_raw(t, sfx, shapes::p(n, shapes::Field::Polarity))
                .0
                >= 0.5;
            ctx.suni[n - 1] = !bi;
            let mut shape = cp_shape::Shape::default();
            shape.bipolar = bi;
            m.mods.push(ModRow {
                id: 0,
                name: cp_fxc::mods::default_name(s),
                color: 0,
                slot: Some(s),
                shape: Some(shape),
                on: true,
                follow_amp: None,
            });
        }
        // Les vrais noms, quand la WorkStation les tient.
        if self.fxc.guid == m.track {
            for q in m.mods.iter_mut() {
                if let Some(k) = self.fxc.mods_rows.iter().find(|k| k.slot == q.slot) {
                    q.name.clone_from(&k.name);
                }
            }
        }
        m.slots = slots;
        m.plan = cp_fxc::links::plan(&m.t, &m.chain, &ctx);
        m.linked = m
            .kind
            .sliders()
            .iter()
            .enumerate()
            .filter(|(i, s)| {
                !cp_fxc::house::is_aside(&s.label)
                    && r.xc_cfg(t, fx, &format!("param.{i}.mod.active")).as_deref() == Some("1")
            })
            .map(|(i, _)| i)
            .collect();
        let old = m.rows.pop();
        let params = m
            .kind
            .sliders()
            .iter()
            .enumerate()
            .filter(|(_, s)| !cp_fxc::house::is_aside(&s.label))
            .map(|(i, s)| ParamRow {
                key: pkey(&m.fx, i),
                index: i,
                name: s.label.clone(),
                live: old
                    .as_ref()
                    .and_then(|f| f.params.iter().find(|p| p.index == i))
                    .map_or(0.0, |p| p.live),
                text: String::new(),
                steps: 0,
            })
            .collect();
        let (meters, spec) = match old {
            Some(f) => (f.meters, f.spec),
            None => (m.kind.meters().map(|i| (i, 0.0)).collect(), None),
        };
        m.rows = vec![FxRow {
            guid: m.fx.clone(),
            name: format!("CP - {}", m.kind.spec().title),
            enabled: true,
            detached: false,
            pin: Pin::No,
            params,
            hidden: 0,
            house: true,
            format: "JS".into(),
            meters,
            spec,
            tile: None,
            marks: None,
        }];
    }

    // -----------------------------------------------------------------------
    // Dessiner
    // -----------------------------------------------------------------------

    fn fxw_render(&mut self, i: usize, force: bool) {
        let Some(hwnd) = self.fxw.list.get(i).map(|w| w.hwnd) else {
            return;
        };
        if !win::is_window(hwnd) {
            return;
        }
        let rc = ui::client_rect(hwnd);
        let (cw, ch) = (rc.right - rc.left, rc.bottom - rc.top);
        if cw <= 0 || ch <= 0 {
            return;
        }
        let scale = ui::dpi(hwnd) as f32 / 96.0;
        if (scale - self.fxw.list[i].theme.scale).abs() > 0.01 {
            self.fxw.list[i].theme = self.reaper_theme(scale);
            self.fxw.list[i].view.mark_full();
        }
        let w = &mut self.fxw.list[i];
        if w.frame.resize(cw, ch) || force {
            w.view.mark_full();
        }
        if !w.view.take_dirty() {
            w.frame.show(hwnd, &[], &[]);
            return;
        }
        w.view.layout(&data(&w.m), &w.theme, cw as f32, ch as f32);
        w.view.layout_pop(&w.theme, &mut self.text);
        let damage: Vec<IRect> = match w.view.damage() {
            None => vec![IRect::new(0, 0, cw, ch)],
            Some(rs) => rs
                .iter()
                .map(|r| {
                    let (x0, y0) = (r.x.floor() as i32, r.y.floor() as i32);
                    let (x1, y1) = ((r.x + r.w).ceil() as i32, (r.y + r.h).ceil() as i32);
                    IRect::new(x0, y0, x1 - x0, y1 - y0)
                })
                .collect(),
        };
        if !damage.is_empty() {
            let (view, th) = (&w.view, &w.theme);
            let (text, icons) = (&mut self.text, &mut self.icons);
            w.frame.paint(&damage, &mut self.scratch, |cv| {
                view.draw(cv, text, icons, th);
            });
        }
        w.frame.show(hwnd, &damage, &[]);
    }

    /// EQ 3 : ce qui entre, derriere sa courbe.
    fn fxw_eq(&mut self, i: usize) {
        let m = &self.fxw.list[i].m;
        let (Kind::Eq3, Some((_, at))) = (m.kind, m.at) else {
            return;
        };
        let (track, fx) = (m.track.clone(), m.fx.clone());
        let (spec, live) = self.mini_eq(&track, &fx, at);
        let w = &mut self.fxw.list[i];
        w.m.eq_live = live;
        if let Some(f) = w.m.rows.first_mut() {
            if f.spec.as_ref().map(std::sync::Arc::as_ptr)
                != spec.as_ref().map(std::sync::Arc::as_ptr)
            {
                f.spec = spec;
                w.view.mark();
            }
        }
    }

    fn fxw_frames(&mut self, i: usize, on: bool) {
        let w = &mut self.fxw.list[i];
        if on {
            w.frame.wake();
        }
        if w.frame.frames_on != on {
            w.frame.frames_on = on;
            self.host.frames(w.hwnd, on);
        }
    }

    pub(crate) fn fxw_kick(&mut self, i: usize) {
        if !self.fxw.list[i].frame.frames_on {
            self.fxw_render(i, false);
        }
        self.fxw_frames(i, true);
    }

    fn fxw_tip(&mut self, i: usize) {
        let w = &mut self.fxw.list[i];
        let h = w.view.hover.clone();
        if h != w.hover.0 {
            w.hover = (h, Instant::now());
            if let Some(t) = &mut w.tip {
                t.hide();
            }
            return;
        }
        let shown = w.tip.as_ref().is_some_and(|t| t.is_shown());
        let busy = w.view.dragging() || w.view.pop.is_some();
        if busy && shown {
            if let Some(t) = &mut w.tip {
                t.hide();
            }
        }
        if shown || busy || w.hover.1.elapsed().as_secs_f64() < 0.6 {
            return;
        }
        let text = w.view.label(&h);
        if text.is_empty() {
            return;
        }
        let (sx, sy) = ui::cursor_pos();
        if w.tip.is_none() {
            w.tip = crate::tip::Tip::new(w.hwnd);
        }
        if let Some(t) = &mut w.tip {
            let (x, y) = (sx + 12, sy + 20);
            t.show(&text, x, y, &w.theme, &mut self.text, &mut self.scratch);
        }
    }

    // -----------------------------------------------------------------------
    // Le battement
    // -----------------------------------------------------------------------

    pub(crate) fn fxw_tick(&mut self) {
        for (t, fx) in std::mem::take(&mut self.fxw.ask) {
            self.fxw_open(t, fx);
        }
        for h in std::mem::take(&mut self.fxw.close) {
            self.fxw_close(h);
        }
        if self.fxw.list.is_empty() {
            return;
        }
        self.fxw.ticks = self.fxw.ticks.wrapping_add(1);
        let full = self.fxw.ticks % 10 == 0;
        let look: Option<Vec<_>> =
            full.then(|| LOOK.iter().map(|k| self.r.theme_color(k)).collect());
        for i in 0..self.fxw.list.len() {
            // Le modele sort le temps de la lecture : elle demande tout `App`.
            let w = &mut self.fxw.list[i];
            let empty = Model::new(String::new(), String::new(), w.m.kind);
            let mut m = std::mem::replace(&mut w.m, empty);
            let title = m.title();
            let before = m.rows.clone();
            let held = w.view.dragging();
            // Jamais de relecture de l'etat sous un geste.
            let there = self.fxw_read(&mut m, full && !held);
            let moved = m.rows != before;
            let new = (m.title() != title).then(|| m.title());
            let w = &mut self.fxw.list[i];
            w.m = m;
            if !there {
                self.fxw.close.push(w.hwnd);
                continue;
            }
            if let Some(t) = new {
                ui::set_title(w.hwnd, &t);
            }
            if moved || full {
                w.view.mark();
            }
            if let Some(key) = look.as_ref().filter(|k| **k != w.theme_key) {
                let (sc, key) = (w.theme.scale, key.clone());
                let th = self.reaper_theme(sc);
                let w = &mut self.fxw.list[i];
                w.theme = th;
                w.theme_key = key;
                w.view.mark_full();
            }
            // Un geste coupe ne laisse pas son pas d'annulation ouvert.
            if !self.fxw.list[i].view.dragging() {
                self.fxw_edit_end(i);
            }
            let w = &self.fxw.list[i];
            if !ui::is_shown(w.hwnd) {
                continue;
            }
            if !w.frame.frames_on {
                self.fxw_eq(i);
            }
            let moves = self.fxw.list[i].m.moves();
            self.fxw_tip(i);
            if moves {
                self.fxw_frames(i, true);
            }
            if !self.fxw.list[i].frame.frames_on {
                self.fxw_render(i, false);
            }
        }
    }

    // -----------------------------------------------------------------------
    // Les gestes
    // -----------------------------------------------------------------------

    pub(crate) fn fxw_feed(&mut self, i: usize, ev: Ev) {
        let a = self.fxw.list[i].view.event(&ev);
        let more = self.fxw.list[i].view.take_pending();
        for a in a.into_iter().chain(more) {
            self.fxw_act(i, a);
        }
        self.fxw_kick(i);
    }

    /// Le parametre d'une cle de cette fenetre.
    fn fxw_param(&self, i: usize, key: &str) -> Option<(Tk, usize, usize)> {
        let m = &self.fxw.list[i].m;
        let (g, p) = split_pkey(key)?;
        let (t, fx) = m.at.filter(|_| g == m.fx)?;
        Some((t, fx, p))
    }

    fn fxw_edit_end(&mut self, i: usize) {
        if let Some(name) = self.fxw.list[i].edit.take() {
            self.r.xc_undo_end(&name);
        }
    }

    /// Le nom d'un pas : « Filter: Cutoff ».
    fn fxw_step(&self, i: usize, p: usize) -> String {
        let k = self.fxw.list[i].m.kind;
        let what = k.slider(p).map_or("", |s| s.label.as_str());
        let what = what.split(" (").next().unwrap_or(what);
        format!("{}: {what}", k.spec().title)
    }

    /// Ecrit un bouton : sa base s'il est tenu par un lien. `held` : un geste
    /// qui dure, un seul pas d'annulation jusqu'a sa fin.
    fn fxw_put(&mut self, i: usize, key: &str, v: f64, held: bool) {
        let Some((t, fx, p)) = self.fxw_param(i, key) else {
            return;
        };
        let (r, v) = (self.r, v.clamp(0.0, 1.0));
        let name = self.fxw_step(i, p);
        let linked = self.fxw.list[i].m.linked.contains(&p);
        if held && self.fxw.list[i].edit.is_none() {
            r.xc_undo_begin();
            self.fxw.list[i].edit = Some(name.clone());
        }
        match (linked, held) {
            (true, true) => self.fxc_put_base(t, fx, p, v),
            (true, false) => r.xc_undo(&name, || self.fxc_put_base(t, fx, p, v)),
            // Hors d'un geste, REAPER fait son pas lui-meme.
            _ => {
                r.xc_set(t, fx, p, v);
            }
        }
        // L'image suit la souris, sans attendre la relecture.
        let m = &mut self.fxw.list[i].m;
        if let Some(ps) = m.t.params.get_mut(key) {
            ps.base = v;
        }
        if let Some(q) = (m.rows.iter_mut())
            .flat_map(|f| f.params.iter_mut())
            .find(|q| q.key == key)
        {
            q.live = v;
        }
        m.live(&r);
        self.fxw.list[i].view.mark();
    }

    fn fxw_put_end(&mut self, i: usize, key: &str) {
        if let Some((t, fx, p)) = self.fxw_param(i, key) {
            if !self.fxw.list[i].m.linked.contains(&p) {
                self.r.xc_end_edit(t, fx, p);
            }
        }
        self.fxw_edit_end(i);
    }

    fn fxw_reset(&mut self, i: usize, p: usize) {
        let m = &self.fxw.list[i].m;
        let (key, v) = (pkey(&m.fx, p), m.kind.norm_default(p));
        self.fxw_put(i, &key, v, false);
        self.fxw_put_end(i, &key);
    }

    fn fxw_bypass(&mut self, i: usize) {
        let r = self.r;
        let m = &self.fxw.list[i].m;
        let Some((t, fx)) = m.at else { return };
        let on = r.xc_fx_enabled(t, fx);
        let name = format!(
            "{}: {}",
            m.kind.spec().title,
            if on { "bypass" } else { "enable" }
        );
        r.xc_undo(&name, || crate::fxc_soft::switch(&r, t, &[(fx, !on)]));
        if let Some(f) = self.fxw.list[i].m.rows.first_mut() {
            f.enabled = !on;
        }
        self.fxw.list[i].view.mark();
    }

    /// La WorkStation montre-t-elle la piste de cette fenetre ?
    fn fxw_in_station(&self, i: usize) -> bool {
        self.fxc.win.is_some() && self.fxc.guid == self.fxw.list[i].m.track && !self.fxc_blank()
    }

    fn fxw_act(&mut self, i: usize, a: Act) {
        match a {
            Act::Value(Ctl::Knob(k), v) => {
                let held = self.fxw.list[i].view.dragging();
                self.fxw_put(i, &k, v, held);
            }
            Act::End(Ctl::Knob(k)) => self.fxw_put_end(i, &k),
            Act::Reset(Ctl::Knob(k)) => {
                if let Some((_, _, p)) = self.fxw_param(i, &k) {
                    self.fxw_reset(i, p);
                }
            }
            Act::Click(Ctl::FxVerb(_, 1), _) => self.fxw_bypass(i),
            Act::Click(Ctl::FxVerb(_, 0), _) => self.fxw_plugin(i),
            // Une modulation (Alt : sa profondeur, la relacher ; Maj : la
            // contourner) : la WorkStation la tient, si elle montre la piste.
            Act::Depth(Ctl::Knob(_), _) | Act::Click(Ctl::Knob(_), _) if self.fxw_in_station(i) => {
                self.fxc_act(a);
            }
            Act::Menu(c, x, y) => self.fxw_menu(i, &c, x, y),
            Act::Pop(POP, Out::Pick(id)) => self.fxw_pick(i, id),
            _ => {}
        }
    }

    /// La fenetre de REAPER de cet effet.
    fn fxw_plugin(&self, i: usize) {
        if let Some((t, fx)) = self.fxw.list[i].m.at {
            let open = self.r.xc_fx_floating(t, fx);
            self.r.xc_fx_float(t, fx, !open);
        }
    }

    fn fxw_menu(&mut self, i: usize, c: &Ctl, x: f32, y: f32) {
        let on = match c {
            Ctl::Knob(k) => self.fxw_param(i, k).map(|q| q.2),
            _ => None,
        };
        let w = &mut self.fxw.list[i];
        w.menu_on = on;
        let off = w.m.rows.first().is_some_and(|f| !f.enabled);
        let mut e = Vec::new();
        if on.is_some() {
            e.push(Entry::item(M_DEFAULT, "Default"));
            e.push(Entry::Sep);
        }
        e.extend([
            Entry::check(M_BYPASS, "Bypass", off),
            Entry::item(M_STATION, "Show in the WorkStation"),
            Entry::item(M_PLUGIN, "Plugin window"),
            Entry::Sep,
            Entry::item(M_CLOSE, "Close").hint("Esc"),
        ]);
        w.view.open_pop(Pop::menu(POP, e, x, y));
    }

    fn fxw_pick(&mut self, i: usize, id: u32) {
        match id {
            M_DEFAULT => {
                if let Some(p) = self.fxw.list[i].menu_on {
                    self.fxw_reset(i, p);
                }
            }
            M_BYPASS => self.fxw_bypass(i),
            M_STATION => {
                let m = &self.fxw.list[i].m;
                let (track, fx) = (m.track.clone(), m.fx.clone());
                self.r.select_only_track(&track);
                // Verrouillee sur une autre piste, elle n'y viendrait pas.
                if self.fxc.guid != track {
                    self.fxc.locked = false;
                }
                self.fxc.view.dev.sel = Some(fx);
                self.fxc.view.show_panel("fx");
                self.queue(WinOp::FxcOpen);
            }
            M_PLUGIN => self.fxw_plugin(i),
            M_CLOSE => self.fxw.close.push(self.fxw.list[i].hwnd),
            _ => {}
        }
    }

    // -----------------------------------------------------------------------
    // Les messages
    // -----------------------------------------------------------------------

    pub(crate) fn fxw_wnd(&mut self, m: &WinMsg) -> Option<isize> {
        let i = self.fxw.list.iter().position(|w| w.hwnd == m.hwnd)?;
        let hwnd = m.hwnd;
        let (x, y) = (lo16(m.lp), hi16(m.lp));
        let md = mods_of(m);
        match m.msg {
            WM_CP_FRAME => {
                let r = self.r;
                let shown = ui::is_shown(hwnd);
                if shown {
                    self.fxw_eq(i);
                }
                let w = &mut self.fxw.list[i];
                let moving = shown && w.m.moves();
                if moving && w.m.live(&r) {
                    w.view.mark();
                }
                if w.view.dragging() {
                    w.view.mark();
                }
                self.fxw_render(i, false);
                let w = &self.fxw.list[i];
                if !w.view.dragging() && w.frame.idle() && !moving {
                    self.fxw_frames(i, false);
                }
                Some(0)
            }
            WM_CP_ACCEL => {
                let Some(k) = key_event(m) else {
                    return Some(0);
                };
                let vk = k.wp as u32;
                let down = matches!(k.message, msg::KEYDOWN | msg::SYSKEYDOWN);
                let usage = self.fxw.list[i].view.key_use(vk, md);
                // Echap ferme le menu, sinon la fenetre ; le reste est a
                // REAPER.
                let esc = vk == cp_ui::vk::ESCAPE && self.fxw.list[i].view.pop.is_none();
                Some(match (usage, down) {
                    (KeyUse::Eat, true) => {
                        self.fxw_feed(
                            i,
                            Ev::Key {
                                vk,
                                mods: md,
                                text: None,
                            },
                        );
                        1
                    }
                    (KeyUse::Eat, false) => 1,
                    _ if esc && down => {
                        self.fxw.close.push(hwnd);
                        1
                    }
                    _ => 0,
                })
            }
            msg::GETDLGCODE => Some(0x0004 | 0x0080 | 0x0001),
            msg::SIZE => {
                self.fxw_render(i, true);
                Some(0)
            }
            msg::PAINT => {
                drop(win::Paint::begin(hwnd));
                if !self.fxw.list[i].frame.repaint(hwnd) {
                    self.fxw_render(i, true);
                }
                Some(0)
            }
            msg::ERASEBKGND => Some(1),
            msg::MOUSEMOVE => {
                let w = &mut self.fxw.list[i];
                if !w.tracking {
                    w.tracking = true;
                    ui::track_leave(hwnd);
                }
                self.fxw_feed(i, Ev::Move { x, y, mods: md });
                Some(0)
            }
            msg::MOUSELEAVE => {
                let w = &mut self.fxw.list[i];
                w.tracking = false;
                if !w.view.dragging() {
                    self.fxw_feed(i, Ev::Leave);
                }
                Some(0)
            }
            msg::LBUTTONDOWN
            | msg::LBUTTONDBLCLK
            | msg::RBUTTONDOWN
            | msg::RBUTTONDBLCLK
            | msg::MBUTTONDOWN
            | msg::MBUTTONDBLCLK => {
                ui::set_focus(hwnd);
                ui::capture(hwnd);
                let b = match m.msg {
                    msg::LBUTTONDOWN | msg::LBUTTONDBLCLK => Button::Left,
                    msg::RBUTTONDOWN | msg::RBUTTONDBLCLK => Button::Right,
                    _ => Button::Middle,
                };
                if let Some(t) = &mut self.fxw.list[i].tip {
                    t.hide();
                }
                let dbl = matches!(
                    m.msg,
                    msg::LBUTTONDBLCLK | msg::RBUTTONDBLCLK | msg::MBUTTONDBLCLK
                );
                self.fxw_feed(
                    i,
                    Ev::Down {
                        x,
                        y,
                        b,
                        dbl,
                        mods: md,
                    },
                );
                Some(0)
            }
            msg::LBUTTONUP | msg::RBUTTONUP | msg::MBUTTONUP => {
                let b = match m.msg {
                    msg::LBUTTONUP => Button::Left,
                    msg::RBUTTONUP => Button::Right,
                    _ => Button::Middle,
                };
                self.fxw_feed(i, Ev::Up { x, y, b, mods: md });
                let w = &mut self.fxw.list[i];
                if !w.view.dragging() && ui::has_capture(hwnd) {
                    w.releasing = true;
                    ui::release_capture();
                    self.fxw.list[i].releasing = false;
                }
                Some(0)
            }
            // La souris part ailleurs pendant un geste : il finit.
            0x0215 if !self.fxw.list[i].releasing && m.lp != hwnd.0 => {
                if self.fxw.list[i].view.dragging() {
                    self.fxw.list[i].view.cancel();
                    for a in self.fxw.list[i].view.take_pending() {
                        self.fxw_act(i, a);
                    }
                    self.fxw_kick(i);
                }
                Some(0)
            }
            msg::MOUSEWHEEL | msg::MOUSEHWHEEL => {
                let (cx, cy) = ui::screen_to_client(hwnd, x as i32, y as i32);
                let d = ((m.wp >> 16) & 0xFFFF) as u16 as i16 as f32 / 120.0;
                let (dx, dy) = if m.msg == msg::MOUSEWHEEL {
                    (0.0, d)
                } else {
                    (d, 0.0)
                };
                self.fxw_feed(
                    i,
                    Ev::Wheel {
                        x: cx as f32,
                        y: cy as f32,
                        dx,
                        dy,
                        mods: md,
                    },
                );
                Some(0)
            }
            msg::CLOSE => {
                self.fxw.close.push(hwnd);
                Some(0)
            }
            msg::DESTROY => {
                if !self.fxw.list[i].closing {
                    self.fxw_edit_end(i);
                    self.fxw.list.remove(i);
                }
                None
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_window_never_covers_the_session() {
        let work = (0, 0, 2560, 1400);
        let s = (480, 370);
        // Ancree a droite (une vue etroite) : a sa gauche, a la hauteur de la
        // souris.
        assert_eq!(
            spot((2160, 0, 400, 1400), (2300, 700), s, work),
            (1672, 515)
        );
        // Ancree a gauche : a sa droite.
        assert_eq!(spot((0, 0, 400, 1400), (200, 700), s, work), (408, 515));
        // En bas de l'ecran sur toute la largeur : au-dessus de la souris.
        let (x, y) = spot((0, 900, 2560, 500), (1200, 1000), s, work);
        assert_eq!((x, y), (960, 606));
        // Tout l'ecran, la souris en haut : dessous.
        assert_eq!(spot((0, 0, 2560, 1400), (1200, 100), s, work).1, 124);
        // Toujours dans l'ecran, un second a gauche compris.
        let left = (-1920, 0, 1920, 1080);
        for m in [(-1900, 5), (-5, 1075), (-900, 500)] {
            let (x, y) = spot((-1920, 0, 1920, 1080), m, s, left);
            assert!(x >= -1920 && x + 480 <= 0 && y >= 0 && y + 370 <= 1080);
        }
    }

    #[test]
    fn a_page_reads_the_sources_of_its_sources() {
        let mut a = Src::new(301, 0.5);
        a.dmods.push(Src::new(231, 0.2));
        let mut out = Vec::new();
        slots_of(&[a, Src::new(211, 0.1)], &mut out);
        assert_eq!(out, vec![301, 231, 211]);
    }
}
