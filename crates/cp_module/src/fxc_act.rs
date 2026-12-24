//! FX Constellation : ce que font les gestes de la vue, les menus, ROLL,
//! les presets et snapshots (Init : `fxc_init.rs`).

use std::collections::BTreeMap;

use cp_fxc::model::{MAX_SOURCES, Nav, PState, Pad, Track, pkey, split_pkey};
use cp_fxc::preset::{Preset, Snapshot, file_name, next_snapshot_name};
use cp_fxc::roll::{self, AXES, Settings};
use cp_fxc::rollall;
use cp_fxc::rollkind::{KINDS, RollKind, RollSets};
use cp_fxc::slots::{Band, FxKind, band_of, bank, bridge, keys, sg};
use cp_fxcview::chordui::{self, C};
use cp_fxcview::panels::{
    self, ARP_ORDERS, DIRS, KEYS, LANES, PAT_WHEN, RATES, ROOTS, SCALES, SEQ, SPEEDS,
};
use cp_fxcview::{Act, Ctl, PadF, Pin, View};
use cp_sys::fxc::Tk;
use cp_sys::reaper::Reaper;
use cp_sys::ui::{self, MenuEntry};
use cp_ui::pop::{BankAct, BankData, BankItem, BankOut, Out, Pop};

use crate::ask::Ask;
use crate::fxc_settings::{POP_ASK, POP_HELP, POP_SETTINGS, POP_TRACKS, SECTION_PARAMS};
use cp_ui::Mods;

use crate::App;

// ---------------------------------------------------------------------------
// Les preferences
// ---------------------------------------------------------------------------

/// Les reglages de ROLL : le caractere present, puis ceux de chacun (dans
/// l'ordre de `KINDS`).
pub(crate) fn encode_roll(r: &RollSets) -> String {
    let sets = KINDS.map(|k| encode_set(r.set(k)));
    format!("cur={}|{}", r.kind().key(), sets.join("|"))
}

/// Relit [`encode_roll`]. Un texte d'avant les caracteres (un seul jeu de
/// reglages) : il devient Musical si son mode l'etait, sinon Sound design,
/// et reste le present ; les deux autres sont d'origine.
pub(crate) fn decode_roll(t: &str) -> RollSets {
    let mut parts = t.split('|');
    let head = parts.next().unwrap_or("");
    match head.trim().strip_prefix("cur=") {
        Some(k) => {
            let mut next = |k| decode_set(parts.next().unwrap_or(""), Settings::of(k));
            RollSets::new(
                RollKind::from_key(k).unwrap_or_default(),
                KINDS.map(&mut next),
            )
        }
        None => {
            let mut s = decode_set(t, Settings::default());
            let musical = t.split_whitespace().any(|w| w == "mode=mus");
            s.kind = match musical {
                true => RollKind::Musical,
                false => RollKind::Design,
            };
            s.into()
        }
    }
}

fn encode_set(s: &Settings) -> String {
    let armed: String = s.armed.iter().map(|&a| if a { '1' } else { '0' }).collect();
    format!(
        "armed={armed} min={} max={} by={} mo={} ex={} rmin={} rmax={} int={} bmin={} bmax={} lfo={} lsh={} lr={} ls={} lp={} areas={} subs={} count={} mode={} lt={} bn={} bk={} fx={}",
        s.random_min,
        s.random_max,
        s.bypass_pct,
        s.mod_prob,
        s.exclusive_xy as u8,
        s.range_min,
        s.range_max,
        s.intensity,
        s.base_min,
        s.base_max,
        s.lfo_slots,
        s.lfo_shape as u8,
        s.lfo_rate as u8,
        s.lfo_sync as u8,
        s.lfo_phase as u8,
        s.areas,
        s.subs,
        s.count,
        s.mode.key(),
        s.lock_touched as u8,
        s.batch,
        s.batch_knobs as u8,
        s.fx_on as u8
    )
}

/// Un jeu de reglages ; ce qui manque vient de `d`.
fn decode_set(t: &str, d: Settings) -> Settings {
    let m: BTreeMap<&str, &str> = t
        .split_whitespace()
        .filter_map(|p| p.split_once('='))
        .collect();
    let f = |k: &str, def: f64| m.get(k).and_then(|v| v.parse::<f64>().ok()).unwrap_or(def);
    let b = |k: &str, def: bool| m.get(k).map_or(def, |v| *v == "1");
    let mut armed = d.armed;
    if let Some(a) = m.get("armed") {
        for (i, c) in a.chars().take(8).enumerate() {
            armed[i] = c == '1';
        }
    }
    Settings {
        kind: d.kind,
        fx_on: b("fx", d.fx_on),
        armed,
        random_min: f("min", d.random_min as f64).clamp(1.0, 300.0) as usize,
        random_max: f("max", d.random_max as f64).clamp(1.0, 300.0) as usize,
        bypass_pct: f("by", d.bypass_pct).clamp(0.0, 1.0),
        mod_prob: f("mo", d.mod_prob).clamp(0.0, 1.0),
        exclusive_xy: b("ex", d.exclusive_xy),
        range_min: f("rmin", d.range_min).clamp(0.0, 1.0),
        range_max: f("rmax", d.range_max).clamp(0.0, 1.0),
        intensity: f("int", d.intensity).clamp(0.0, 1.0),
        base_min: f("bmin", d.base_min).clamp(0.0, 1.0),
        base_max: f("bmax", d.base_max).clamp(0.0, 1.0),
        lfo_slots: f("lfo", d.lfo_slots as f64).clamp(1.0, 8.0) as usize,
        lfo_shape: b("lsh", d.lfo_shape),
        lfo_rate: b("lr", d.lfo_rate),
        lfo_sync: b("ls", d.lfo_sync),
        lfo_phase: b("lp", d.lfo_phase),
        // ROLL partout : absent (des reglages d'avant), le defaut.
        areas: m
            .get("areas")
            .and_then(|v| v.parse().ok())
            .unwrap_or(d.areas),
        subs: m.get("subs").and_then(|v| v.parse().ok()).unwrap_or(d.subs),
        count: m
            .get("count")
            .and_then(|v| v.parse::<usize>().ok())
            .filter(|n| cp_fxc::rollall::COUNTS.contains(n))
            .unwrap_or(d.count),
        mode: m
            .get("mode")
            .and_then(|v| cp_fxc::rollall::Mode::from_key(v))
            .unwrap_or(d.mode),
        lock_touched: b("lt", d.lock_touched),
        batch: f("bn", d.batch as f64).clamp(1.0, cp_fxc::batch::MAX as f64) as usize,
        batch_knobs: b("bk", d.batch_knobs),
    }
}

pub(crate) fn encode_view(v: &View) -> String {
    let mut ls = v.layouts.clone();
    ls[v.layout_class.min(2)] = v.layout.clone();
    format!(
        "layout0={} layout1={} layout2={} tab={} rack={} fold={} vals={} kb={} trail={} jumps={} snap={} osc={} seqopen={} patch={} ppos={} pexp={} bigtool={} biggrid={} bigsnap={} bigroot={} chlen={} chtake={}",
        ls[0].to_text(),
        ls[1].to_text(),
        ls[2].to_text(),
        v.tab,
        v.rack_tab,
        v.rack_fold as u8,
        v.show_values as u8,
        v.kb_open as u8,
        v.pad_trail as u8,
        v.pad_jumps as u8,
        v.seq_snap as u8,
        v.osc_cards as u8,
        encode_seq_focus(&v.seq_focus),
        v.patch.on as u8,
        encode_patch_pos(&v.patch.pos),
        encode_patch_exposed(&v.patch.exposed),
        (v.big.tool == cp_fxcview::big::Tool::Brush) as u8,
        v.big.grid,
        v.big.snap,
        v.big.root,
        v.play.len,
        v.play.take.chords as u8 | (v.play.take.looped as u8) << 1
    )
}

/// Une cle sans separateur (un GUID, un id de noeud, une cle de parametre
/// n'en ont pas).
fn plain(s: &str) -> bool {
    !s.is_empty() && !s.contains([' ', ',', ';', '|', '>', '@', '='])
}

/// PATCH : les places tirees a la main, par piste : « piste>noeud@x,y;... »
/// separees par « | » ; « - » aucune.
fn encode_patch_pos(list: &[(String, cp_fxcview::patch::Places)]) -> String {
    let t: Vec<String> = list
        .iter()
        .filter(|(t, v)| plain(t) && !v.is_empty())
        .map(|(t, v)| {
            let e: Vec<String> = v
                .iter()
                .filter(|(n, ..)| plain(n))
                .map(|(n, x, y)| format!("{n}@{x:.0},{y:.0}"))
                .collect();
            format!("{t}>{}", e.join(";"))
        })
        .collect();
    if t.is_empty() {
        "-".into()
    } else {
        t.join("|")
    }
}

fn decode_patch_pos(t: &str) -> Vec<(String, cp_fxcview::patch::Places)> {
    t.split('|')
        .filter_map(|p| {
            let (tr, rest) = p.split_once('>')?;
            let v: cp_fxcview::patch::Places = rest
                .split(';')
                .filter_map(|e| {
                    let (n, xy) = e.split_once('@')?;
                    let (x, y) = xy.split_once(',')?;
                    Some((n.to_string(), x.parse().ok()?, y.parse().ok()?))
                })
                .collect();
            (!tr.is_empty() && !v.is_empty()).then(|| (tr.to_string(), v))
        })
        .take(cp_fxcview::patch::TRACKS_MAX)
        .collect()
}

/// PATCH : les parametres montres en plus, par piste : « piste>cle;cle »
/// separees par « | ».
fn encode_patch_exposed(list: &[(String, Vec<String>)]) -> String {
    let t: Vec<String> = list
        .iter()
        .filter(|(t, v)| plain(t) && !v.is_empty())
        .map(|(t, v)| {
            let e: Vec<&str> = v.iter().map(String::as_str).filter(|k| plain(k)).collect();
            format!("{t}>{}", e.join(";"))
        })
        .collect();
    if t.is_empty() {
        "-".into()
    } else {
        t.join("|")
    }
}

fn decode_patch_exposed(t: &str) -> Vec<(String, Vec<String>)> {
    t.split('|')
        .filter_map(|p| {
            let (tr, rest) = p.split_once('>')?;
            let v: Vec<String> = rest
                .split(';')
                .filter(|k| !k.is_empty())
                .map(str::to_string)
                .collect();
            (!tr.is_empty() && !v.is_empty()).then(|| (tr.to_string(), v))
        })
        .take(cp_fxcview::patch::TRACKS_MAX)
        .collect()
}

/// Les voies ouvertes, par sequenceur : « GUID:voie » separes par des
/// virgules (un GUID n'a ni espace, ni virgule, ni deux-points) ; « - »
/// aucune.
fn encode_seq_focus(f: &[(String, u8)]) -> String {
    let t: Vec<String> = f
        .iter()
        .filter(|(g, _)| !g.is_empty() && !g.contains([' ', ',', ':', '=']))
        .map(|(g, l)| format!("{g}:{l}"))
        .collect();
    if t.is_empty() {
        "-".into()
    } else {
        t.join(",")
    }
}

fn decode_seq_focus(t: &str) -> Vec<(String, u8)> {
    t.split(',')
        .filter_map(|p| {
            let (g, l) = p.rsplit_once(':')?;
            let l = l
                .parse::<u8>()
                .ok()
                .filter(|l| (*l as usize) < LANES.len())?;
            (!g.is_empty()).then(|| (g.to_string(), l))
        })
        .take(cp_fxcview::SEQ_FOCUS_MAX)
        .collect()
}

pub(crate) fn decode_view(t: &str, v: &mut View) {
    for (k, val) in t.split_whitespace().filter_map(|p| p.split_once('=')) {
        let n = val.parse::<f32>().unwrap_or(0.0);
        match k {
            // Une disposition par classe de taille (l'ancienne cle unique
            // « layout » est d'avant le design : ignoree).
            "layout0" | "layout1" | "layout2" => {
                if let Some(mut l) = cp_ui::layout::Layout::from_text(val) {
                    // Une disposition d'avant CHORDS : son onglet, sans rien
                    // deplacer.
                    if !t.contains("chlen=") {
                        l.slip("chords", "seq");
                    }
                    let i = (k.as_bytes()[6] - b'0') as usize;
                    v.layouts[i.min(2)] = l;
                }
            }
            "tab" => v.tab = (n as u8).min(2),
            "rack" => v.rack_tab = (n as u8).min(2),
            "fold" => v.rack_fold = n > 0.5,
            "vals" => v.show_values = n > 0.5,
            "kb" => v.kb_open = n > 0.5,
            "trail" => v.pad_trail = n > 0.5,
            "jumps" => v.pad_jumps = n > 0.5,
            "snap" => v.seq_snap = n > 0.5,
            "osc" => v.osc_cards = n > 0.5,
            "seqopen" => v.seq_focus = decode_seq_focus(val),
            "patch" => v.patch.on = n > 0.5,
            "ppos" => v.patch.pos = decode_patch_pos(val),
            "pexp" => v.patch.exposed = decode_patch_exposed(val),
            "bigtool" => {
                v.big.tool = if n > 0.5 {
                    cp_fxcview::big::Tool::Brush
                } else {
                    cp_fxcview::big::Tool::Point
                }
            }
            "biggrid" => v.big.grid = (n as u8).min(cp_fxcview::big::GRIDS.len() as u8 - 1),
            "bigsnap" => v.big.snap = (n as u8).min(cp_fxcview::big::SNAPS - 1),
            "bigroot" => v.big.root = (n as u8).min(11),
            "chlen" => v.play.len = (n as u8).min(2),
            // Bit 0 les accords, bit 1 la boucle ; l'un des deux, toujours.
            "chtake" => {
                let b = n as u8 & 3;
                v.play.take = cp_fxc::seqclip::Take {
                    chords: b != 2,
                    looped: b & 2 != 0,
                };
            }
            _ => {}
        }
    }
    v.layout = v.layouts[v.layout_class.min(2)].clone();
}

fn parse(s: Option<String>) -> Option<f64> {
    s.and_then(|v| v.trim().parse::<f64>().ok())
}

/// Les cles de piste qu'un preset emporte (l'etat `CPS_FXC` a part).
const PRESET_KEYS: [&str; 10] = [
    // Ses formes (le JSFX garde leurs points, jamais leurs noms) et l'ampli
    // dessine de CP Source.
    cp_fxc::mods::TRACK_KEY,
    cp_fxc::srcmod::AMP_KEY,
    cp_fxc::srcamp::PRESET_KEY,
    keys::ROUTES,
    keys::DETACHED,
    keys::LAST,
    keys::PIN,
    "CP_FXC_SG_PARK",
    cp_fxc::slots::seq::PARK,
    cp_fxc::slots::notes::PARK,
];

/// Les presets : ceux de l'utilisateur, puis ceux d'usine
/// (`cp_fxc::factory`), qu'un preset du meme nom cache. Rend les noms et
/// combien sont a l'utilisateur.
pub(crate) fn presets(r: &Reaper) -> (Vec<String>, usize) {
    let mut v: Vec<String> = crate::fxc_sync::preset_dir(r)
        .and_then(|d| std::fs::read_dir(d).ok())
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| {
                    let n = e.file_name().to_string_lossy().into_owned();
                    n.strip_suffix(".fxc").map(str::to_string)
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by_key(|s| s.to_lowercase());
    let n = v.len();
    for f in cp_fxc::factory::names() {
        if !v[..n].iter().any(|u| u.eq_ignore_ascii_case(f)) {
            v.push(f.to_string());
        }
    }
    (v, n)
}

/// Le sequenceur dans la chaine d'une piste.
const SEQ_FILE: &str = "FX Constellation - Sequencer.jsfx";

/// Un choix de menu : les identifiants de chaque famille.
const M_SRC: u32 = 1000;
const M_REMOVE: u32 = 2000;
const M_BYPASS: u32 = 3000;
/// « Modulate a depth » : 5000 + rang·1000 + (source + 500).
const M_DMOD: u32 = 5000;
const M_DCLEAR: u32 = 9900;

/// Le rythme en coups, parmi les reglages d'un sequenceur retire.
const PARK_HITS: &str = "hits=";

impl App {
    pub(crate) fn fxc_t(&self) -> Option<Tk> {
        self.fxc.tk.filter(|&t| self.r.xc_guid(t).is_some())
    }

    fn fxc_hwnd(&self) -> cp_sys::win::Hwnd {
        self.fxc
            .win
            .as_ref()
            .map_or(cp_sys::win::Hwnd(0), |w| w.hwnd)
    }

    /// Un menu a la souris, en popover : 0 tant que le choix n'est pas
    /// fait (le geste s'arrete) ; le choix rejoue le geste et rend ici son
    /// numero (`crate::ask`).
    pub(crate) fn fxc_popup(&mut self, x: f32, y: f32, entries: &[MenuEntry]) -> u32 {
        match self.fxc.ask.pick(entries) {
            Ask::Ready(id) => id,
            Ask::Open => {
                let e = entries.iter().map(MenuEntry::to_pop).collect();
                self.fxc.view.open_pop(Pop::menu(POP_ASK, e, x, y));
                self.fxc_kick();
                0
            }
            Ask::Skip => 0,
        }
    }

    /// Le menu rapide d'ajout d'effet, en popover (meme rejeu que
    /// [`App::fxc_popup`]).
    pub(crate) fn fxc_quick(&mut self, x: f32, y: f32, d: cp_ui::pop::QuickData) -> u32 {
        let entries = crate::fxquick::quick_entries(&d);
        match self.fxc.ask.pick(&entries) {
            Ask::Ready(id) => id,
            Ask::Open => {
                self.fxc.view.open_pop(Pop::quick(POP_ASK, d, x, y));
                self.fxc_kick();
                0
            }
            Ask::Skip => 0,
        }
    }

    /// Un nom, en popover (meme rejeu que [`App::fxc_popup`]).
    pub(crate) fn fxc_ask(&mut self, title: &str, _caption: &str, cur: &str) -> Option<String> {
        match self.fxc.ask.text() {
            Ask::Ready(t) => Some(t.trim().to_string()).filter(|s| !s.is_empty()),
            Ask::Open => {
                let (x, y) = self.fxc.view.mouse;
                self.fxc
                    .view
                    .open_pop(Pop::ask(POP_ASK, title, cur, "OK", x, y));
                self.fxc_kick();
                None
            }
            Ask::Skip => None,
        }
    }

    /// Une confirmation, en popover (meme rejeu) : vrai une fois confirmee.
    pub(crate) fn fxc_confirm(&mut self, question: &str, ok: &str, danger: bool) -> bool {
        match self.fxc.ask.yes() {
            Ask::Ready(()) => true,
            Ask::Open => {
                let (x, y) = self.fxc.view.mouse;
                self.fxc
                    .view
                    .open_pop(Pop::confirm(POP_ASK, question, ok, danger, x, y));
                self.fxc_kick();
                false
            }
            Ask::Skip => false,
        }
    }

    /// La liste des presets, en popover : ses boutons se rejouent comme un
    /// menu, un nom se charge sans la fermer ([`App::fxc_bank_out`]).
    fn fxc_bank(&mut self, x: f32, y: f32, d: BankData) -> u32 {
        let entries: Vec<MenuEntry> = d
            .acts
            .iter()
            .map(|a| MenuEntry::item(a.id, a.text.clone()))
            .collect();
        match self.fxc.ask.pick(&entries) {
            Ask::Ready(id) => id,
            Ask::Open => {
                self.fxc.view.open_pop(Pop::bank(POP_ASK, d, x, y));
                self.fxc_kick();
                0
            }
            Ask::Skip => 0,
        }
    }

    /// Un preset choisi dans la liste, qui reste ouverte.
    pub(crate) fn fxc_bank_out(&mut self, out: BankOut) {
        match out {
            BankOut::Cat(c) => self.fxc.bank_cat = c,
            BankOut::Load { name, close } => {
                self.fxc_load_preset(&name);
                if close {
                    self.fxc.ask.cancel();
                } else if let Some(p) = &mut self.fxc.view.pop {
                    p.set_bank_cur(&name);
                }
            }
        }
    }

    /// Ce qu'un popover rend : un reglage du panneau, ou la reponse a une
    /// question (le geste qui l'a posee se rejoue).
    fn fxc_pop_out(&mut self, ctx: u32, out: Out) {
        if ctx == POP_SETTINGS {
            self.fxc_settings_out(out);
            return;
        }
        if ctx == POP_TRACKS {
            self.fxc_track_out(&out);
            return;
        }
        // Une etoile, l'ordre, la taille du menu rapide : il reste ouvert.
        if let Out::Quick(q) = &out {
            self.fx_quick_keep(q);
            return;
        }
        if let Out::Batch(b) = out {
            self.fxc_batch_out(b);
            return;
        }
        if let Out::Bank(b) = out {
            self.fxc_bank_out(b);
            return;
        }
        if out == Out::Closed {
            self.fxc.ask.cancel();
            return;
        }
        if let Some(a) = self.fxc.ask.answer(&out) {
            self.fxc_act(a);
        }
    }

    /// (piste, effet, parametre) d'une cle du modele.
    fn fxc_loc(&self, key: &str) -> Option<(Tk, usize, usize)> {
        let t = self.fxc_t()?;
        let (g, p) = split_pkey(key)?;
        Some((t, self.fxc.chain.index_of(g)?, p))
    }

    /// Le lien de ce parametre est-il voulu (la base va dans le lien) ?
    fn fxc_linked(&self, key: &str) -> bool {
        let Some((_, fx, p)) = self.fxc_loc(key) else {
            return false;
        };
        self.fxc
            .plan
            .links
            .iter()
            .any(|l| l.fx == fx && l.param == p)
    }

    /// La base d'un parametre : le modele, puis le lien ou l'effet.
    pub(crate) fn fxc_set_base(&mut self, key: &str, v: f64) {
        let v = v.clamp(0.0, 1.0);
        let linked = self.fxc_linked(key);
        self.fxc.t.param_mut(key).base = v;
        if let Some((t, fx, p)) = self.fxc_loc(key) {
            if linked {
                self.fxc_put_base(t, fx, p, v);
                self.fxc.seen_base.insert(key.to_string(), v);
            } else {
                self.r.xc_set(t, fx, p, v);
            }
            // La rangee suit la souris tout de suite (sa valeur et son texte),
            // sans attendre la relecture du battement.
            let live = if linked {
                self.fxc_live(key, v, true)
            } else {
                v
            };
            let text = self
                .r
                .xc_format_at(t, fx, p, live)
                .unwrap_or_else(|| self.r.xc_format(t, fx, p));
            if let Some(row) = self
                .fxc
                .rows
                .iter_mut()
                .find_map(|r| r.params.iter_mut().find(|q| q.key == key))
            {
                row.live = live;
                row.text = text;
            }
            self.fxc.view.mark();
        }
        self.fxc_changed();
    }

    /// Le parametre qu'un bouton d'un effet interne tient.
    fn fxc_ikey(&self, c: &Ctl) -> Option<String> {
        // Calee, le premier bouton d'une forme parcourt les divisions : aucun
        // curseur mene (`cp_fxcview::First`).
        let first = cp_fxcview::First::of(self.sel_shape().as_ref().map(|s| &s.3));
        cp_fxcview::internal_key(c, &self.fxc_guids(), self.fxc.view.sel_slot, first)
    }

    /// Ce parametre est-il mene, par des sources ou par le pad ? Un geste
    /// ecrit alors sa base ([`App::fxc_set_base`]) : le lien reecrirait le
    /// parametre aussitot, le bouton ne tournerait pas.
    fn fxc_led(&self, key: &str) -> bool {
        self.fxc.t.params.get(key).is_some_and(PState::led)
    }

    /// Le neutre propre d'une source (sans polarite de lien) : celui que le
    /// plan pose (une forme unipolaire : 0).
    fn fxc_natural_center(&self, slot: i32) -> f64 {
        use cp_fxc::slots::shapes;
        let uni = shapes::slot(slot).is_some_and(|n| {
            self.fxc
                .shapes
                .as_ref()
                .is_some_and(|j| j.r(shapes::p(n, shapes::Field::Polarity)) < 0.5)
        });
        cp_fxc::slots::source_center(slot, uni)
    }

    /// Le popover d'un bouton module dit ses valeurs (base, valeur jouee,
    /// RANGE) dans les unites de l'effet : REAPER les met en texte, au plus
    /// une fois par battement et seulement quand elles ont change.
    pub(crate) fn fxc_modpop_texts(&mut self) {
        let Some((key, vals)) = self
            .fxc
            .view
            .modpop_wants()
            .map(|(k, v)| (k.to_string(), v))
        else {
            return;
        };
        let Some((t, fx, p)) = self.fxc_loc(&key) else {
            return;
        };
        let texts = vals.map(|v| self.r.xc_format_at(t, fx, p, v).unwrap_or_default());
        self.fxc.view.set_modpop_texts(&key, vals, texts);
    }

    /// La valeur qu'un parametre a dans REAPER (sa base s'il est lie).
    pub(crate) fn fxc_read_norm(&self, key: &str) -> f64 {
        self.fxc_loc(key)
            .map_or(0.5, |(t, fx, p)| self.r.xc_get(t, fx, p))
    }

    // -----------------------------------------------------------------------
    // Les gestes
    // -----------------------------------------------------------------------

    pub(crate) fn fxc_act(&mut self, a: Act) {
        if let Act::Pop(ctx, out) = a {
            self.fxc_pop_out(ctx, out);
            return;
        }
        // Un geste apres un tirage : ses valeurs se relisent.
        if !matches!(a, Act::Click(Ctl::Roll, _)) {
            self.fxc.roll_at = None;
        }
        // Le geste que rejouera une question (menu, nom, confirmation).
        let top = self.fxc.ask.begin(&a);
        // Un geste a la main sur des liens : « Lock what I touched » le voit.
        let links = self.fxc_roll_watch(&a);
        self.fxc_act_one(a);
        if let Some(before) = links {
            self.fxc_roll_touched_links(&before);
        }
        self.fxc.ask.end(top);
    }

    fn fxc_act_one(&mut self, a: Act) {
        if self.fxc_act_dock(&a) {
            return;
        }
        match a {
            // Rendu par `fxc_act` avant d'arriver ici.
            Act::Pop(..) => {}
            Act::Changed => self.fxc.prefs_dirty = true,
            Act::TrackStep { by, wrap } => self.fxc_track_step(by, wrap),
            Act::TrackName => self.fxc_track_rename(),
            Act::Click(c, m) => self.fxc_click(c, m),
            Act::Menu(c, x, y) => self.fxc_menu(c, x, y),
            Act::Value(c, v) => self.fxc_value(c, v),
            Act::Values(all) => {
                for (c, v) in all {
                    self.fxc_value(c, v);
                }
            }
            Act::Depth(c, d) => self.fxc_depth(c, d),
            Act::End(c) => {
                if let Ctl::Knob(k) = &c {
                    if let Some((t, fx, p)) = self.fxc_loc(k) {
                        self.r.xc_end_edit(t, fx, p);
                    }
                }
                // Tourne a la main : « Lock what I touched » le verrouille.
                self.fxc_roll_touched(&c);
                self.fxc.dirty_at = Some(std::time::Instant::now());
            }
            Act::Roll(op) => self.fxc_roll_op(&op),
            Act::RollBack(i) => self.fxc_roll_back(i),
            Act::RollAxis(i) => {
                if let Some(&a) = AXES.get(i as usize) {
                    self.fxc_roll(Some(a));
                }
            }
            Act::Reset(c) => self.fxc_reset(c),
            Act::Drop(slot, c) => self.fxc_drop(slot, c),
            Act::MapToggle(c) => self.fxc_map_toggle(c),
            Act::PadPress(x, y) => {
                self.fxc.t.pad.nav_on = false;
                self.fxc_pad_aim(x, y);
            }
            Act::PadDrag(x, y) => self.fxc_pad_aim(x, y),
            Act::PadRelease => self.fxc.dirty_at = Some(std::time::Instant::now()),
            Act::Zone(z) => {
                self.fxc.pad_target = None;
                if (z[1] - z[0]).abs() > 0.03 && (z[3] - z[2]).abs() > 0.03 {
                    self.fxc.t.pad.zone = z;
                    let (x, y) = self
                        .fxc
                        .t
                        .pad
                        .clamp_to_zone(self.fxc.t.pad.x, self.fxc.t.pad.y);
                    self.fxc_pad_to(x, y);
                } else {
                    self.fxc.t.pad.zone = [0.0, 1.0, 0.0, 1.0];
                }
                self.fxc_changed();
            }
            Act::Range(lo, hi) => {
                self.fxc.t.pad.gmin = lo;
                self.fxc.t.pad.gmax = hi;
                self.fxc_changed();
            }
            Act::Step(c, k, v) => self.fxc_step(c, k, v),
            Act::Chords(p) => self.fxc_chords_put(&p),
            Act::SeqMotif(l, m) => self.fxc_seq_motif(l, &m),
            Act::SeqHits(h, done) => self.chords_hits(*h, done),
            Act::Hear(h) => self.chords_hear(h),
            Act::Note(n, on) => self.fxc_key_gesture(n, on),
            Act::ReorderFx(g, before) => self.fxc_reorder(&g, before.as_deref()),
            Act::CopyFx(g, before) => self.fxc_copy_fx(&g, before.as_deref()),
            Act::DockGrab | Act::DockSwitch(_) | Act::DockClose(_) | Act::ViewMenu(..) => {}
            Act::Clip(s) => {
                let h = self.fxc_hwnd();
                ui::set_clipboard_text(h, &s);
            }
            Act::Paste => {
                let h = self.fxc_hwnd();
                if let Some(t) = ui::clipboard_text(h) {
                    self.fxc.view.paste(&t);
                }
            }
            Act::ShapeDraw(slot, s, end) => self.shape_draw(slot, &s, end),
        }
        self.fxc.view.mark();
    }

    /// La souris vise ce point : le pad y va (lisse : il la rattrape).
    fn fxc_pad_aim(&mut self, x: f64, y: f64) {
        if self.fxc.t.pad.smooth > 0.0 && !self.fxc.t.pad.granular {
            self.fxc.pad_target = Some(self.fxc.t.pad.clamp_to_zone(x, y));
        } else {
            self.fxc.pad_target = None;
            self.fxc_pad_to(x, y);
        }
    }

    /// Le pad a ce point (les axes menes par une source n'obeissent pas).
    pub(crate) fn fxc_pad_to(&mut self, x: f64, y: f64) {
        let (x, y) = self.fxc.t.pad.clamp_to_zone(x, y);
        let (lx, ly) = (self.fxc.plan.pad_link_x, self.fxc.plan.pad_link_y);
        if lx && ly {
            self.fxc_say("Pad X and Y follow modulators: click the X / Y pills below to free them");
            return;
        }
        if !lx {
            self.fxc.t.pad.x = x;
        }
        if !ly {
            self.fxc.t.pad.y = y;
        }
        if self.fxc.t.pad.granular {
            let vals = cp_fxc::pad::granular_values(
                &self.fxc.t.grains,
                self.fxc.t.pad.grid,
                self.fxc.t.pad.x,
                self.fxc.t.pad.y,
            );
            for (k, v) in vals {
                if self.fxc.t.params.get(&k).is_some_and(|p| p.sel) {
                    self.fxc_set_base(&k, v);
                }
            }
            return;
        }
        let Some(t) = self.fxc_t() else { return };
        if let Some(b) = self.fxc.chain.find(FxKind::Bridge) {
            if !lx {
                self.r.xc_set_raw(t, b, bridge::X_POS, self.fxc.t.pad.x);
            }
            if !ly {
                self.r.xc_set_raw(t, b, bridge::Y_POS, self.fxc.t.pad.y);
            }
            // Les boutons que le pad mene suivent au meme geste (pas au
            // battement suivant) ; un axe mene garde ce que joue le bridge.
            if !lx {
                self.fxc.src.insert(-1, self.fxc.t.pad.x);
            }
            if !ly {
                self.fxc.src.insert(-2, self.fxc.t.pad.y);
            }
            self.fxc_relive();
        } else if self.fxc.t.tracked_count() > 0 {
            self.fxc_ensure_bridge();
            self.fxc.links_dirty = true;
        }
    }

    fn fxc_click(&mut self, c: Ctl, m: Mods) {
        if m.alt || m.shift {
            if let Some(k) = self.fxc_ikey(&c) {
                self.fxc_click(Ctl::Knob(k), m);
                return;
            }
        }
        // ALT ENLEVE ce qu'on a pose (jamais une place vide).
        if m.alt {
            match c {
                Ctl::Tile(s) => return self.mods_erase(Some(s), None),
                Ctl::ModTile(id) => return self.mods_erase(None, Some(id)),
                Ctl::SeqPattern(k) => return self.fxc_seq_request(3, k as u32),
                _ => {}
            }
        }
        match c {
            Ctl::StartSynth => self.fxc_start(true),
            Ctl::StartFx => self.fxc_start(false),
            Ctl::PresetPrev | Ctl::PresetNext => {
                let list = presets(&self.r).0;
                let cur = list.iter().position(|n| *n == self.fxc.t.preset);
                let n = list.len() as i64;
                let i = match (cur, c == Ctl::PresetNext) {
                    (None, true) => 0,
                    (None, false) => n - 1,
                    (Some(i), true) => (i as i64 + 1) % n,
                    (Some(i), false) => (i as i64 - 1 + n) % n,
                };
                let name = list[i as usize].clone();
                self.fxc_load_preset(&name);
            }
            Ctl::PresetSave => {
                let name = if self.fxc.t.preset.is_empty() {
                    self.fxc_ask("Save the FX Constellation preset", "Name", "")
                } else {
                    Some(self.fxc.t.preset.clone())
                };
                if let Some(n) = name {
                    self.fxc_save_preset(&n);
                }
            }
            Ctl::SnapPrev | Ctl::SnapNext => {
                let Some(p) = &self.fxc.preset else {
                    self.fxc_say("A snapshot lives inside a preset");
                    return;
                };
                let list: Vec<String> = p.snapshots.keys().cloned().collect();
                if list.is_empty() {
                    return;
                }
                let cur = list.iter().position(|n| *n == self.fxc.t.snapshot);
                let n = list.len() as i64;
                let i = match (cur, c == Ctl::SnapNext) {
                    (None, true) => 0,
                    (None, false) => n - 1,
                    (Some(i), true) => (i as i64 + 1) % n,
                    (Some(i), false) => (i as i64 - 1 + n) % n,
                };
                let name = list[i as usize].clone();
                self.fxc_recall_snapshot(&name);
            }
            Ctl::SnapAdd => {
                if let Some(p) = &self.fxc.preset {
                    let n = next_snapshot_name(p);
                    self.fxc_capture_snapshot(&n);
                }
            }
            Ctl::Lock => {
                self.fxc.locked = !self.fxc.locked;
            }
            Ctl::TrackPrev => self.fxc_track_step(-1, true),
            Ctl::TrackNext => self.fxc_track_step(1, true),
            Ctl::TrackField => self.fxc_track_list(),
            Ctl::TrackAway => self.fxc_track_join(),
            Ctl::Capture => {
                let (x, y) = self.fxc.view.mouse;
                self.fxc_capture_menu(x, y);
            }
            Ctl::PadTrail => {
                self.fxc.view.pad_trail = !self.fxc.view.pad_trail;
                self.fxc.prefs_dirty = true;
            }
            Ctl::PadJumps => {
                self.fxc.view.pad_jumps = !self.fxc.view.pad_jumps;
                self.fxc.prefs_dirty = true;
            }
            Ctl::Granular(on) => {
                self.fxc.t.pad.granular = on;
                if on && self.fxc.t.grains.is_empty() {
                    self.fxc_init_grains();
                }
                self.fxc_changed();
            }
            Ctl::Nav(i) => {
                let pad = &mut self.fxc.t.pad;
                pad.nav = Nav::from_i(i as i64);
                pad.nav_on = pad.nav != Nav::Manual;
                if pad.nav_on {
                    self.fxc_ensure_bridge();
                }
                self.fxc_changed();
            }
            Ctl::Settings => {
                let sec = self.fxc.settings_section;
                self.fxc_settings_open(sec, &Ctl::Settings);
            }
            Ctl::Help => {
                // Les gestes, en popover (plus de boite de Windows).
                let g = |t: &str, h: &str| MenuEntry::item(0, format!("{t}\t{h}"));
                let e = vec![
                    MenuEntry::off("Pad"),
                    g("Track a parameter", "Square of its row"),
                    g("Draw a zone", "Right-drag on the pad"),
                    MenuEntry::Sep,
                    MenuEntry::off("Knob"),
                    g("Base", "Drag"),
                    g("Depth", "Alt+drag"),
                    g("Fine", "Shift+drag"),
                    g("Back to its default", "Double-click"),
                    g("Release its sources", "Alt+click"),
                    g("Bypass its sources", "Shift+click"),
                    MenuEntry::Sep,
                    MenuEntry::off("Sources"),
                    g("Modulate", "Drag a dot onto a knob"),
                    g("Remove", "Alt+click"),
                    MenuEntry::Sep,
                    MenuEntry::off("Roll"),
                    g(RollKind::Musical.label(), RollKind::Musical.tip()),
                    g(RollKind::Design.label(), RollKind::Design.tip()),
                    g(RollKind::Apocalypse.label(), RollKind::Apocalypse.tip()),
                    g("How far", "Drag the kind"),
                    g("What it touches", "Right-click the kind"),
                    g("New effects too", "+ n FX"),
                    g("Roll one axis", "Right-click the axis"),
                    MenuEntry::Sep,
                    MenuEntry::off("Chords"),
                    g("Hear a chord", "Hold its pad, or a MIDI key"),
                    g("Write it", "Drag the pad into the line"),
                    g("Several patterns in a clip", "Ctrl+click their numbers"),
                    g("Arrange it", "Drag Clip onto a track or a Session slot"),
                    MenuEntry::Sep,
                    MenuEntry::off("Batch of FX"),
                    g("How many, knobs, keep", "Right-click the dice"),
                    g("Keep one in the next roll", "Its padlock"),
                    g("Draw from some families", "Ctrl+click them in + Effect"),
                    g("Which kinds draw an effect", "Its three marks in + Effect"),
                ];
                let (x, y) = self.fxc.view.mouse;
                let pop_e = e.iter().map(help_line).collect();
                self.fxc.view.open_pop(Pop::menu(POP_HELP, pop_e, x, y));
                self.fxc_kick();
            }
            Ctl::ZoneClear => {
                self.fxc.t.pad.zone = [0.0, 1.0, 0.0, 1.0];
                self.fxc_changed();
            }
            Ctl::PadReset => {
                let p = &mut self.fxc.t.pad;
                p.x = 0.5;
                p.y = 0.5;
                p.ax = 0.5;
                p.ay = 0.5;
                self.fxc_pad_to(0.5, 0.5);
                self.fxc_changed();
            }
            Ctl::WalkJump => {
                self.fxc.t.pad.walk_jump = !self.fxc.t.pad.walk_jump;
                self.fxc_changed();
            }
            Ctl::Figure(i) => {
                self.fxc.t.pad.fig_mode = i;
                self.fxc.t.pad.nav_on = true;
                self.fxc_changed();
            }
            Ctl::GrainRoll => {
                let keys: Vec<String> = self.fxc.t.tracked().map(|(k, _)| k.clone()).collect();
                let pad = self.fxc.t.pad.clone();
                cp_fxc::pad::reroll_grains(&mut self.fxc.t.grains, &keys, &pad, &mut self.fxc.rng);
                self.fxc_changed();
            }
            Ctl::Roll => self.fxc_roll(None),
            Ctl::RollAxis(i) => {
                if let Some(&a) = AXES.get(i as usize) {
                    self.fxc_roll_op(&rollall::Op::Axis(roll::AxisOp::Arm(a)));
                }
            }
            Ctl::MacroDot(n) => self.fxc.view.sel_slot = 210 + n as i32,
            Ctl::Tab(i) => {
                self.fxc.view.tab = i;
                self.fxc
                    .view
                    .show_panel(["fx", "source", "seq"][(i as usize).min(2)]);
                self.fxc.prefs_dirty = true;
            }
            Ctl::AddFx => {
                if !self.fxc.guid.is_empty() {
                    let g = self.fxc.guid.clone();
                    let mut d = self.fx_quick_data();
                    d.batch = Some(self.fxc_batch_ui());
                    let (x, y) = self.fxc.view.mouse;
                    let id = self.fxc_quick(x, y, d);
                    if id != 0 {
                        self.fx_quick_pick(id, &g);
                    }
                }
            }
            Ctl::Batch(k) => self.fxc_batch_bar(k),
            Ctl::BatchTile(g, k) => self.fxc_batch_tile(&g, k),
            Ctl::CollapseAll => {
                let all: Vec<String> = self.fxc.rows.iter().map(|r| r.guid.clone()).collect();
                if all.iter().all(|g| self.fxc.view.folded.contains(g)) {
                    self.fxc.view.folded.clear();
                } else {
                    self.fxc.view.folded.extend(all);
                }
            }
            Ctl::UntrackAll => {
                for p in self.fxc.t.params.values_mut() {
                    p.sel = false;
                }
                self.fxc_changed();
            }
            Ctl::Values => {
                self.fxc.view.show_values = !self.fxc.view.show_values;
                self.fxc.prefs_dirty = true;
            }
            Ctl::FxHead(g) => {
                if !self.fxc.view.folded.remove(&g) {
                    self.fxc.view.folded.insert(g);
                }
            }
            Ctl::FxVerb(g, k) => self.fxc_fx_verb(&g, k),
            Ctl::Sel(k) => {
                let on = !self.fxc.t.params.get(&k).is_some_and(|p| p.sel);
                let read = self.fxc_read_norm(&k);
                let ps = self.fxc.t.param_mut(&k);
                ps.sel = on;
                if on && ps.srcs.is_empty() {
                    ps.base = read;
                    if self.fxc.roll.exclusive_xy && ps.x && ps.y {
                        ps.y = false;
                    }
                }
                if on && !self.fxc.t.pad.granular {
                    self.fxc_ensure_bridge();
                }
                self.fxc_count("track");
                self.fxc_changed();
            }
            Ctl::Knob(k) => {
                let ps = self.fxc.t.param_mut(&k);
                if m.alt && !ps.srcs.is_empty() {
                    ps.srcs.clear();
                    self.fxc_changed();
                } else if m.alt && ps.pad_drives() {
                    // Sans source, c'est le pad qu'on relache (un reglage de
                    // la Source n'a pas de nom a cliquer pour le quitter).
                    ps.sel = false;
                    self.fxc_changed();
                } else if m.shift && !ps.srcs.is_empty() {
                    let all = ps.srcs.iter().all(|s| s.off);
                    for s in ps.srcs.iter_mut() {
                        s.off = !all;
                    }
                    self.fxc_changed();
                }
            }
            Ctl::Chip(k, i) => {
                let ex = self.fxc.roll.exclusive_xy;
                let ps = self.fxc.t.param_mut(&k);
                match i {
                    0 => {
                        ps.x = !ps.x;
                        if ex && ps.x {
                            ps.y = false;
                        }
                    }
                    1 => {
                        ps.y = !ps.y;
                        if ex && ps.y {
                            ps.x = false;
                        }
                    }
                    _ => ps.inv = !ps.inv,
                }
                self.fxc_changed();
            }
            Ctl::Src(k) => {
                let (x, y) = self.fxc.view.mouse;
                self.fxc_source_menu(&k, x, y);
            }
            Ctl::RackTab(i) => {
                self.fxc.view.rack_tab = i;
                // Rien n'est choisi : pas d'editeur fantome.
                self.fxc.view.sel_slot = 0;
                self.fxc.prefs_dirty = true;
            }
            Ctl::Map => self.fxc.view.map = !self.fxc.view.map,
            Ctl::Fold => {
                self.fxc.view.rack_fold = !self.fxc.view.rack_fold;
                self.fxc.view.map = false;
                self.fxc.prefs_dirty = true;
            }
            Ctl::ModTile(id) => {
                if let Some(s) = self.mods_place(id) {
                    self.fxc.view.sel_slot = cp_fxc::slots::shapes::code(s as usize);
                }
            }
            Ctl::ModAdd(c) => {
                if let Some(cat) = cp_fxc::mods::Cat::from_index(c) {
                    self.mods_add(cat);
                }
            }
            Ctl::ModGlobal => self.mods_toggle_global(),
            Ctl::ShapesRoll => self.fxc_shapes_dice(None),
            // Une place vide de SHAPES : sa forme nait la, son editeur s'ouvre.
            Ctl::Tile(s) if self.mods_idle(s) => {
                self.mods_new_shape((s - cp_fxc::slots::shapes::BASE) as u8)
            }
            Ctl::Tile(s) => {
                // Un clic choisit la tuile, un second ne choisit plus rien.
                self.mods_pick(s);
                if self.fxc.view.sel_slot != s {
                    return;
                }
                if let Some(Band::Seq(_)) = band_of(s) {
                    self.fxc.view.show_panel("seq");
                }
            }
            // Une forme : son interrupteur ; une note, une voie : ses liens.
            Ctl::SlotOn => self.mods_power(self.fxc.view.sel_slot),
            Ctl::ShapeMode(m) => {
                if let Some(mode) = cp_shape::Mode::from_index(m) {
                    // Une forme qui suit l'ampli tient son mode de lui.
                    self.shape_edit(false, |s| {
                        s.mode = mode;
                        mode != cp_shape::Mode::Sustain
                    });
                }
            }
            Ctl::ShapePol(uni) => self.shape_edit(false, |s| {
                s.bipolar = !uni;
                false
            }),
            Ctl::ShapeSeed => self.shape_dice(),
            Ctl::ShapeFollow => self.shape_follow_toggle(),
            Ctl::ShapeSyncOn => self.shape_sync_toggle(),
            Ctl::LinkRemove(k, i) => {
                self.fxc.t.param_mut(&k).remove_source(i);
                self.fxc_changed();
            }
            Ctl::DmodRemove(k, i, j) => {
                if let Some(s) = self.fxc.t.param_mut(&k).srcs.get_mut(i) {
                    if j < s.dmods.len() {
                        s.dmods.remove(j);
                    }
                }
                self.fxc_changed();
            }
            // UNI / BI d'un lien, d'un lien sur un lien (le popover d'un
            // bouton module).
            Ctl::LinkPol(k, i) => {
                let Some(slot) = self
                    .fxc
                    .t
                    .params
                    .get(&k)
                    .and_then(|p| p.srcs.get(i))
                    .map(|s| s.slot)
                else {
                    return;
                };
                let natural = self.fxc_natural_center(slot);
                if let Some(s) = self.fxc.t.param_mut(&k).srcs.get_mut(i) {
                    s.toggle_pol(natural);
                }
                self.fxc_count("link_pol");
                self.fxc_changed();
            }
            Ctl::DmodPol(k, i, j) => {
                let Some(slot) = self
                    .fxc
                    .t
                    .params
                    .get(&k)
                    .and_then(|p| p.srcs.get(i))
                    .and_then(|s| s.dmods.get(j))
                    .map(|d| d.slot)
                else {
                    return;
                };
                let natural = self.fxc_natural_center(slot);
                if let Some(d) = self
                    .fxc
                    .t
                    .param_mut(&k)
                    .srcs
                    .get_mut(i)
                    .and_then(|s| s.dmods.get_mut(j))
                {
                    d.toggle_pol(natural);
                }
                self.fxc_count("link_pol");
                self.fxc_changed();
            }
            Ctl::Pill(axis) => {
                if axis == 0 {
                    self.fxc.t.pad.src_x = 0;
                } else {
                    self.fxc.t.pad.src_y = 0;
                }
                self.fxc_changed();
            }
            Ctl::StopEngines => {
                let mut n = 0;
                for i in 0..self.r.xc_track_count() {
                    let Some(t) = self.r.xc_track_index(i) else {
                        continue;
                    };
                    for fx in 0..self.r.xc_fx_count(t) {
                        if self.r.xc_fx_name(t, fx).contains(bridge::NAME)
                            && self.r.xc_param_count(t, fx) >= 31
                            && self.r.xc_get_raw(t, fx, bridge::ENG_MODE).0 > 0.5
                        {
                            self.r.xc_set_raw(t, fx, bridge::ENG_MODE, 0.0);
                            n += 1;
                        }
                    }
                }
                self.fxc.t.pad.nav_on = false;
                self.fxc.eng_cache.clear();
                self.fxc_say(if n == 0 {
                    "no engine running".to_string()
                } else {
                    format!("{n} engine(s) stopped")
                });
            }
            Ctl::ReleaseLinks => {
                let n = self.fxc.plan.links.len();
                for p in self.fxc.t.params.values_mut() {
                    p.sel = false;
                    p.srcs.clear();
                }
                self.fxc.t.pad.src_x = 0;
                self.fxc.t.pad.src_y = 0;
                self.fxc_changed();
                self.fxc_say(if n == 0 {
                    "no link to release".to_string()
                } else {
                    format!("{n} link(s) released")
                });
            }
            Ctl::JsToggle(panels::SRC, p) => {
                if self.fxc_js_ready(panels::SRC).is_some() {
                    let on = self.fxc_src_value(p) > 0.5;
                    self.fxc_src_put(p, if on { 0.0 } else { 1.0 });
                    self.fxc_read_values(true);
                }
            }
            Ctl::JsToggle(panel, p) => {
                if let Some((t, fx)) = self.fxc_js_ready(panel) {
                    let v = self.r.xc_get_raw(t, fx, p).0;
                    self.r.xc_set_raw(t, fx, p, if v > 0.5 { 0.0 } else { 1.0 });
                    self.fxc_read_values(true);
                }
            }
            Ctl::JsSet(panel, p, i) => {
                if let Some((t, fx)) = self.fxc_js_ready(panel) {
                    if panel == panels::SRC {
                        // Une liste de CP Source : le milieu de la case.
                        if let Some(v) = cp_source::enum_value(p, i.max(0) as usize) {
                            self.fxc_src_put(p, v);
                        }
                    } else {
                        self.r.xc_set_raw(t, fx, p, i as f64);
                    }
                    self.fxc_read_values(true);
                }
            }
            Ctl::SourceOn => self.fxc_source_toggle(),
            Ctl::SourceSample(l) => self.fxc_source_from_browser(l as usize),
            // Une onde : Shape y va droit, comme un bouton tourne.
            Ctl::OscWave(l, k) => {
                let i = cp_source::layer_param(l as usize, cp_source::g::SHAPE);
                self.fxc_act(Act::Value(Ctl::Js(panels::SRC, i), k.min(3) as f64 / 3.0));
                self.fxc_act(Act::End(Ctl::Js(panels::SRC, i)));
            }
            Ctl::SourceLayerSwitch(l) => self.fxc_source_layer_switch(l as usize),
            Ctl::SourceRemove => self.fxc_source_remove(),
            Ctl::AmpReset => self.amp_reset(),
            Ctl::SeqAdd => self.fxc_seq_add(),
            Ctl::SeqRemove => self.fxc_seq_remove(),
            Ctl::SeqPattern(k) => self.fxc_seq_request(1, k as u32),
            Ctl::SeqRoll(l) => self.fxc_seq_roll(1 << l),
            Ctl::SeqRollAll => self.fxc_seq_roll(511),
            Ctl::Play(c) => self.chords_click(c),
            Ctl::Chord(C::Roll) => self.fxc_chords_roll(),
            Ctl::Chord(C::OpenHarmony) => self.fxc_chords_open(),
            Ctl::KbFold => {
                self.fxc.view.kb_open = !self.fxc.view.kb_open;
                self.fxc.prefs_dirty = true;
            }
            Ctl::HideMenu => self.fxc_settings_open(SECTION_PARAMS, &Ctl::HideMenu),
            // Les choix a plusieurs valeurs s'ouvrent en menu au clic.
            c @ (Ctl::WalkSync
            | Ctl::GrainGrid
            | Ctl::ShapePreset
            | Ctl::ShapeSync
            | Ctl::JsMenu(..)
            | Ctl::SourceMore
            | Ctl::AmpPreset
            | Ctl::PresetField
            | Ctl::SnapField) => {
                let (x, y) = self.fxc.view.mouse;
                self.fxc_menu(c, x, y);
            }
            _ => {}
        }
    }

    // -----------------------------------------------------------------------
    // Valeurs, profondeurs, retours
    // -----------------------------------------------------------------------

    pub(crate) fn fxc_value(&mut self, c: Ctl, v: f64) {
        if let Some(k) = self.fxc_ikey(&c) {
            let own = match &c {
                Ctl::Js(_, p) => k.ends_with(&format!("#{p}")),
                _ => true,
            };
            if own && self.fxc_led(&k) {
                // Un reglage de forme : le bouton suit sa loi
                // (`shapes::knob`), le lien parle le normalise de REAPER
                // (lineaire sur la course du curseur).
                let v = match (&c, split_pkey(&k)) {
                    (Ctl::ShapeKnob(_), Some((_, p))) => {
                        use cp_fxc::slots::shapes;
                        match shapes::field_of(p) {
                            Some((_, f)) => shapes::norm(p, shapes::from_knob(f, v)),
                            None => v,
                        }
                    }
                    _ => v,
                };
                self.fxc_set_base(&k, v);
                return;
            }
        }
        match c {
            Ctl::Knob(k) => self.fxc_set_base(&k, v),
            Ctl::PadField(f) => {
                let p = &mut self.fxc.t.pad;
                match f {
                    PadF::Smooth => p.smooth = v,
                    PadF::MaxSpeed => p.max_speed = 0.1 + v * 9.9,
                    PadF::WalkSpeed => p.walk_speed = 0.1 + v * 9.9,
                    PadF::WalkJitter => p.walk_jitter = v,
                    PadF::FigSpeed => p.fig_speed = 0.01 + v * 9.99,
                    PadF::FigSize => p.fig_size = 0.1 + v * 0.9,
                    PadF::Slew => p.link_slew = (v * v * 2000.0).round() / 1000.0,
                }
                self.fxc_changed();
            }
            Ctl::Morph => {
                self.fxc.morph = v;
                self.fxc_apply_morph(v);
            }
            Ctl::Macro(n) => {
                if let (Some(t), Some(b)) = (self.fxc_t(), self.fxc.chain.find(FxKind::Bridge)) {
                    self.r
                        .xc_set_raw(t, b, bridge::MACRO_IN + n as usize - 1, v);
                    self.fxc.macros[n as usize - 1] = v;
                }
            }
            Ctl::AxisKnob(a) => {
                self.fxc.pad_target = None;
                let p = &mut self.fxc.t.pad;
                if a == 0 {
                    p.x = v;
                    p.ax = v;
                } else {
                    p.y = v;
                    p.ay = v;
                }
                let (x, y) = (p.x, p.y);
                self.fxc_pad_to(x, y);
                self.fxc_changed();
            }
            Ctl::ShapeKnob(k) => self.shape_knob(k, v),
            Ctl::LinkDepth(k, i) => {
                let g = self.fxc.t.pad.gesture_range;
                self.fxc.t.param_mut(&k).set_span(i, v * 2.0 - 1.0, g);
                self.fxc_changed();
            }
            Ctl::DmodDepth(k, i, j) => {
                if let Some(d) = self
                    .fxc
                    .t
                    .param_mut(&k)
                    .srcs
                    .get_mut(i)
                    .and_then(|s| s.dmods.get_mut(j))
                {
                    d.depth = (v * 2.0 - 1.0).clamp(-1.0, 1.0);
                }
                self.fxc_changed();
            }
            Ctl::Js(panel, p) => self.fxc_js_value(panel, p, v),
            Ctl::SeqLen(l) => {
                if let Some((t, fx)) = self.fxc_js(SEQ) {
                    let len = cp_fxcview::len_of(v);
                    self.r
                        .xc_set_raw(t, fx, panels::lane_base(l as usize) + 16, len);
                    self.fxc_refresh_js(FxKind::Seq);
                }
            }
            _ => {}
        }
    }

    fn fxc_depth(&mut self, c: Ctl, d: f64) {
        let k = match c {
            Ctl::Knob(k) => k,
            other => match self.fxc_ikey(&other) {
                Some(k) => k,
                None => return,
            },
        };
        let g = self.fxc.t.pad.gesture_range;
        if self.fxc.view.map {
            // Map : la profondeur de la source choisie dans le rack.
            let slot = self.fxc.view.sel_slot;
            if slot == 0 {
                return;
            }
            let read = self.fxc_read_norm(&k);
            let ps = self.fxc.t.param_mut(&k);
            let i = match ps.index_of(slot) {
                Some(i) => i,
                None => {
                    if d.abs() < 0.005 {
                        return;
                    }
                    if !ps.sel && ps.srcs.is_empty() {
                        // Un parametre pas encore suivi part de sa valeur,
                        // sans le pad.
                        ps.base = read;
                        ps.x = false;
                        ps.y = false;
                    }
                    if ps.add_source(slot).is_err() {
                        return;
                    }
                    ps.srcs.len() - 1
                }
            };
            ps.set_span(i, d, g);
            self.fxc_arm(slot);
            self.fxc_changed();
            return;
        }
        let ps = self.fxc.t.param_mut(&k);
        if ps.srcs.len() > 1 {
            // Plusieurs sources : toutes ensemble, en proportion.
            let old = ps.span(0, g);
            let ratio = if old.abs() < 1e-6 { 1.0 } else { d / old };
            for i in 1..ps.srcs.len() {
                ps.srcs[i].depth = (ps.srcs[i].depth * ratio).clamp(-1.0, 1.0);
            }
        }
        ps.set_span(0, d, g);
        self.fxc_changed();
    }

    /// Le double-clic : le controle revient a son defaut, par le chemin de
    /// son geste (un reglage que des sources menent les garde : sa base y
    /// revient), en un pas d'annulation. Chaque bouton de la WorkStation : un
    /// parametre d'effet, un reglage de CP Source, du sequenceur, d'une
    /// enveloppe, d'un LFO, une macro, un reglage du pad ; une profondeur
    /// revient a zero, la course du pad a toute la course.
    fn fxc_reset(&mut self, c: Ctl) {
        match c {
            Ctl::LinkDepth(k, i) => {
                let g = self.fxc.t.pad.gesture_range;
                self.fxc.t.param_mut(&k).set_span(i, 0.0, g);
                self.fxc_changed();
            }
            Ctl::GRange => {
                let d = Pad::default();
                self.fxc.t.pad.gmin = d.gmin;
                self.fxc.t.pad.gmax = d.gmax;
                self.fxc_changed();
            }
            // RATE ou TIME : le defaut depend du mode de la forme.
            Ctl::ShapeKnob(0) => {
                let k = self.fxc_ikey(&Ctl::ShapeKnob(0));
                if k.as_deref().is_some_and(|k| self.fxc_led(k)) {
                    let loops = self.sel_shape().is_none_or(|s| s.3.mode.loops());
                    let d = cp_shape::Shape::default();
                    let env = cp_shape::Preset::Adsr.shape();
                    let (f, raw) = if loops {
                        (cp_fxc::slots::shapes::Field::Rate, d.hz)
                    } else {
                        (cp_fxc::slots::shapes::Field::Time, env.ms)
                    };
                    self.fxc_value(Ctl::ShapeKnob(0), cp_fxc::slots::shapes::knob(f, raw));
                } else {
                    self.shape_knob_reset(0);
                }
                self.fxc_count("reset");
            }
            c => {
                // Un effet interne absent : l'onglet montre deja ses defauts
                // (le double-clic ne le pose pas).
                if let Ctl::Js(panel, _) = &c {
                    if self.fxc_js(*panel).is_none() {
                        return;
                    }
                }
                let v = match &c {
                    Ctl::Knob(k) => self.fxc_param_default(k),
                    other => knob_default(other),
                };
                let Some(v) = v else {
                    return;
                };
                self.fxc_count("reset");
                self.fxc_value(c.clone(), v);
                // La fin du geste : un pas d'annulation, l'etat garde.
                if let Ctl::Knob(k) = &c {
                    if let Some((t, fx, p)) = self.fxc_loc(k) {
                        self.r.xc_end_edit(t, fx, p);
                    }
                }
                self.fxc.dirty_at = Some(std::time::Instant::now());
            }
        }
    }

    /// Le defaut normalise d'un parametre d'effet (cle du modele) : celui de
    /// la table de CP Source, celui du curseur d'un JSFX (ce que REAPER
    /// remet) ; sinon (REAPER ne dit pas le defaut d'un VST ni d'un CLAP) la
    /// valeur que l'effet avait a son arrivee, vue la premiere fois.
    fn fxc_param_default(&mut self, key: &str) -> Option<f64> {
        let (t, fx, p) = self.fxc_loc(key)?;
        if self.fxc.chain.fx.get(fx).and_then(|f| f.kind) == Some(FxKind::Source) {
            return cp_source::PARAMS.get(p).map(|d| d.1);
        }
        self.fxc_js_default(t, fx, p)
            .or_else(|| self.fxc.scan.get(key).copied())
    }

    // -----------------------------------------------------------------------
    // Les sources
    // -----------------------------------------------------------------------

    /// Rend une source disponible (le JSFX des formes pose, la forme
    /// allumee, le bridge pose).
    pub(crate) fn fxc_arm(&mut self, slot: i32) {
        match band_of(slot) {
            // Une forme eteinte qu'on relie s'allume (le JSFX pose s'il
            // manque) ; une place vide (une tuile inactive de SHAPES) : sa
            // forme nait, un sinus.
            Some(Band::Shape(n)) => {
                if let (Some(t), Some(fx)) = (self.fxc_t(), self.fxc_ensure_shapes()) {
                    let p = cp_fxc::slots::shapes::p(n as usize, cp_shape::jsfx::Field::On);
                    if self.r.xc_get_raw(t, fx, p).0 < 0.5 {
                        if self.mods_idle(slot) {
                            self.mods_wake(n);
                            return;
                        }
                        self.r.xc_set_raw(t, fx, p, 1.0);
                        self.fxc_read_shapes(true);
                        self.mods_refresh_rows();
                    }
                }
            }
            Some(Band::Macro(_)) | Some(Band::PadX) | Some(Band::PadY) => {
                self.fxc_ensure_bridge();
            }
            // Une source de note devient a la piste ; le plan pose le JSFX
            // Notes.
            Some(Band::Note(_)) => self.mods_own_note(slot),
            Some(Band::Seq(_)) if self.fxc.chain.find(FxKind::Seq).is_none() => {
                self.fxc_say("no sequencer on this track");
            }
            _ => {}
        }
    }

    /// Le mode Map : un clic sur un bouton lie la source choisie, ou la
    /// delie si elle le mene deja (le meme geste pour tous les boutons).
    fn fxc_map_toggle(&mut self, c: Ctl) {
        let slot = self.fxc.view.sel_slot;
        if slot <= 0 {
            self.fxc_say("choose a source first");
            return;
        }
        let key = match &c {
            Ctl::Knob(k) | Ctl::Src(k) | Ctl::Sel(k) => Some(k.clone()),
            _ => self.fxc_ikey(&c),
        };
        let linked = key
            .as_ref()
            .and_then(|k| self.fxc.t.params.get(k))
            .and_then(|ps| ps.index_of(slot));
        match (key, linked) {
            (Some(k), Some(i)) => {
                self.fxc.t.param_mut(&k).remove_source(i);
                self.fxc_count("map_unlink");
                self.fxc_changed();
                self.fxc_say("link released");
            }
            _ => {
                self.fxc_count("map_link");
                self.fxc_drop(slot, c);
            }
        }
    }

    /// Une source lachee sur `c` (ou le mode Map). UN PAS D'ANNULATION : ce
    /// que la source demande (son effet, sa forme), le lien, la chaine qu'il
    /// demande et l'etat de la piste. Un refus se dit, et n'en ouvre pas.
    fn fxc_drop(&mut self, slot: i32, c: Ctl) {
        match self.fxc_drop_refused(slot, &c) {
            Some("") => {}
            Some(e) => self.fxc_say(e),
            None => self.fxc_in_one_step("WorkStation: link", |app| app.fxc_drop_in(slot, c)),
        }
    }

    /// Ce qui empeche ce lacher (vide : un lacher sans effet), lu du modele.
    fn fxc_drop_refused(&self, slot: i32, c: &Ctl) -> Option<&'static str> {
        let full = |k: &str| -> Option<&'static str> {
            let ps = self.fxc.t.params.get(k)?;
            ps.clone().add_source(slot).err()
        };
        match c {
            Ctl::DmodDrop(..) if slot == 0 => Some(""),
            Ctl::DmodDrop(k, i) => {
                let mut t = self.fxc.t.clone();
                cp_fxc::links::add_dmod(&mut t, &self.fxc.plan, k, *i, slot).err()
            }
            // Un axe du pad (`slot` < 0) remplace les sources.
            Ctl::Knob(k) | Ctl::Src(k) | Ctl::Sel(k) if slot > 0 => full(k),
            Ctl::Knob(_) | Ctl::Src(_) | Ctl::Sel(_) => (slot == 0).then_some(""),
            Ctl::Pill(_) => (slot <= 0).then_some("a pad axis cannot drive the pad"),
            Ctl::Macro(_) | Ctl::ShapeKnob(_) | Ctl::Js(..) => {
                if cp_fxcview::self_source(c, slot, self.fxc.view.sel_slot) {
                    return Some("a source cannot drive its own settings");
                }
                match (self.fxc_ikey(c), c) {
                    (Some(k), _) => full(&k),
                    // Le premier geste les pose.
                    (None, Ctl::Macro(_) | Ctl::Js(panels::SRC, _)) => None,
                    (None, Ctl::ShapeKnob(0))
                        if self.sel_shape().is_some_and(|s| s.3.sync.is_some()) =>
                    {
                        Some("synced: RATE steps through the divisions (SYNC off to modulate it)")
                    }
                    (None, Ctl::ShapeKnob(_)) => Some("no shape chosen here"),
                    (None, Ctl::Js(SEQ, _)) => Some("this sequencer setting cannot be modulated"),
                    _ => Some("nothing to modulate here"),
                }
            }
            _ => Some(""),
        }
    }

    /// UN GESTE QUI CHANGE LA CHAINE, en UN pas d'annulation : `f`, puis les
    /// liens, les effets internes qu'ils demandent (un a la fois) et l'etat
    /// de la piste. Ctrl+Z defait le tout.
    pub(crate) fn fxc_in_one_step(&mut self, label: &str, f: impl FnOnce(&mut App)) {
        rollall::one_step(self, label, |app| {
            f(app);
            app.fxc_apply();
            for _ in 0..4 {
                if !app.fxc_restructure() {
                    break;
                }
                app.fxc_apply();
            }
            app.fxc_save_now();
        });
    }

    fn fxc_drop_in(&mut self, slot: i32, c: Ctl) {
        match c {
            // Une puce sous un bouton module : la source module le montant
            // de CE lien (une voie de profondeur du Mod Mix).
            Ctl::DmodDrop(k, i) => {
                match cp_fxc::links::add_dmod(&mut self.fxc.t, &self.fxc.plan, &k, i, slot) {
                    Ok(()) => {
                        self.fxc_arm(slot);
                        self.fxc_count("dmod_drop");
                        self.fxc_changed();
                    }
                    Err(e) => self.fxc_say(e),
                }
            }
            Ctl::Knob(k) | Ctl::Src(k) | Ctl::Sel(k) => {
                if slot < 0 {
                    // Un axe du pad : le parametre suit le pad sur cet axe.
                    let read = self.fxc_read_norm(&k);
                    let ps = self.fxc.t.param_mut(&k);
                    if !ps.sel && ps.srcs.is_empty() {
                        ps.base = read;
                    }
                    let pad_only = ps.sel && ps.srcs.is_empty();
                    ps.srcs.clear();
                    ps.sel = true;
                    if !pad_only {
                        ps.x = false;
                        ps.y = false;
                    }
                    if slot == -1 {
                        ps.x = true;
                    } else {
                        ps.y = true;
                    }
                    self.fxc_ensure_bridge();
                } else {
                    let read = self.fxc_read_norm(&k);
                    let ps = self.fxc.t.param_mut(&k);
                    if !ps.sel && ps.srcs.is_empty() {
                        ps.base = read;
                        ps.x = false;
                        ps.y = false;
                    }
                    if let Err(e) = ps.add_source(slot) {
                        self.fxc_say(e);
                        return;
                    }
                    self.fxc_arm(slot);
                }
                self.fxc_count("drop");
                self.fxc_changed();
            }
            Ctl::Pill(axis) => {
                if axis == 0 {
                    self.fxc.t.pad.src_x = slot;
                } else {
                    self.fxc.t.pad.src_y = slot;
                }
                self.fxc_arm(slot);
                self.fxc_ensure_bridge();
                self.fxc_changed();
            }
            c @ (Ctl::Macro(_) | Ctl::ShapeKnob(_) | Ctl::Js(..)) => {
                match c {
                    Ctl::Macro(_) => {
                        self.fxc_ensure_bridge();
                    }
                    // Une source lachee sur la Source : le premier geste la
                    // pose.
                    Ctl::Js(panel @ panels::SRC, _) => {
                        self.fxc_js_ready(panel);
                    }
                    _ => {}
                }
                // (les autres refus : `fxc_drop_refused`)
                let Some(k) = self.fxc_ikey(&c) else {
                    self.fxc_say("nothing to modulate here");
                    return;
                };
                let read = self.fxc_read_norm(&k);
                let ps = self.fxc.t.param_mut(&k);
                if slot < 0 && ps.pad_drives() {
                    // Deja sous le pad (ROLL) : l'axe s'ajoute, pas une
                    // source de plus qui le jouerait deux fois.
                    if slot == -1 {
                        ps.x = true;
                    } else {
                        ps.y = true;
                    }
                    self.fxc_count("drop_internal");
                    self.fxc_changed();
                    return;
                }
                if !ps.sel && ps.srcs.is_empty() {
                    ps.base = read;
                    ps.x = false;
                    ps.y = false;
                    // Un reglage de source module : une portee moderee.
                    ps.range = 0.5;
                }
                if let Err(e) = ps.add_source(slot) {
                    self.fxc_say(e);
                    return;
                }
                self.fxc_arm(slot);
                self.fxc_count("drop_internal");
                self.fxc_changed();
            }
            _ => {}
        }
    }

    fn fxc_source_menu(&mut self, key: &str, x: f32, y: f32) {
        let ps = self.fxc.t.params.get(key).cloned().unwrap_or_default();
        let g = self.fxc.t.pad.gesture_range;
        let mut e = Vec::new();
        // Le nom : une rangee de EFFECTS, sinon un effet interne cache (CP
        // Source...).
        let name = self
            .fxc
            .rows
            .iter()
            .chain(self.fxc.inner_rows.iter())
            .flat_map(|r| r.params.iter())
            .find(|p| p.key == key)
            .map_or("Parameter".to_string(), |p| p.name.clone());
        e.push(MenuEntry::off(name));
        if !ps.srcs.is_empty() {
            for (i, s) in ps.srcs.iter().enumerate() {
                e.push(MenuEntry::check(
                    M_BYPASS + i as u32,
                    format!(
                        "{}   {:+.0} %",
                        self.mods_name(s.slot),
                        ps.span(i, g) * 100.0
                    ),
                    !s.off,
                ));
            }
            let mut rm: Vec<MenuEntry> = ps
                .srcs
                .iter()
                .enumerate()
                .map(|(i, s)| MenuEntry::item(M_REMOVE + i as u32, self.mods_name(s.slot)))
                .collect();
            rm.push(MenuEntry::Sep);
            rm.push(MenuEntry::item(M_REMOVE + 99, "All sources"));
            e.push(MenuEntry::Sub("Remove source".into(), rm));
            // Moduler la profondeur d'un lien par une autre source : les
            // formes de la piste (par leur nom), les macros, les voies, les
            // notes.
            let cands: Vec<(i32, String)> = self
                .mods_shapes()
                .into_iter()
                .chain((211..=218).map(|n| (n, self.fxc.t.macro_name((n - 210) as usize))))
                .chain((221..=222).map(|n| (n, self.mods_name(n))))
                .chain((231..=234).map(|n| (n, self.mods_name(n))))
                .chain([(-1, "Pad X".to_string()), (-2, "Pad Y".to_string())])
                .collect();
            let dm: Vec<MenuEntry> = ps
                .srcs
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    MenuEntry::Sub(
                        format!("Depth of {}", self.mods_name(s.slot)),
                        cands
                            .iter()
                            .map(|(c, l)| {
                                MenuEntry::check(
                                    M_DMOD + i as u32 * 1000 + (c + 500) as u32,
                                    l.clone(),
                                    s.dmods.iter().any(|d| d.slot == *c),
                                )
                            })
                            .collect(),
                    )
                })
                .collect();
            e.push(MenuEntry::Sub("Modulate a depth".into(), dm));
            if ps.srcs.iter().any(|s| !s.dmods.is_empty()) {
                e.push(MenuEntry::item(M_DCLEAR, "Clear the depth modulations"));
            }
            e.push(MenuEntry::Sep);
        }
        let pad_only = ps.srcs.is_empty() && ps.sel;
        e.push(MenuEntry::check(
            10,
            "Follow Pad X",
            pad_only && ps.x && !ps.y,
        ));
        e.push(MenuEntry::check(
            11,
            "Follow Pad Y",
            pad_only && ps.y && !ps.x,
        ));
        e.push(MenuEntry::check(
            12,
            "Follow Pad XY",
            pad_only && ps.x && ps.y,
        ));
        let has = |s: i32| ps.srcs.iter().any(|x| x.slot == s);
        let family = |name: &str, slots: Vec<(i32, String)>| {
            MenuEntry::Sub(
                name.into(),
                slots
                    .into_iter()
                    .map(|(s, l)| MenuEntry::check(M_SRC + (s + 500) as u32, l, has(s)))
                    .collect(),
            )
        };
        // Les formes de la piste et les copies des globaux, par leur nom.
        let sh = self.mods_shapes();
        if !sh.is_empty() {
            e.push(family("Shape", sh));
        }
        e.push(family(
            "Macro",
            (211..=218)
                .map(|n| (n, self.fxc.t.macro_name((n - 210) as usize)))
                .collect(),
        ));
        e.push(family(
            "Sequencer",
            (221..=222).map(|n| (n, self.mods_name(n))).collect(),
        ));
        e.push(family(
            "Note",
            (231..=234).map(|n| (n, self.mods_name(n))).collect(),
        ));
        let id = self.fxc_popup(x, y, &e);
        let read = self.fxc_read_norm(key);
        let ps = self.fxc.t.param_mut(key);
        match id {
            0 => return,
            // Decocher : le pad le lache.
            10..=12 if ps.pad_drives() && (ps.x, ps.y) == (id != 11, id != 10) => ps.sel = false,
            10..=12 => {
                if !ps.sel && ps.srcs.is_empty() {
                    ps.base = read;
                }
                ps.srcs.clear();
                ps.sel = true;
                ps.x = id != 11;
                ps.y = id != 10;
                self.fxc_ensure_bridge();
            }
            i if (M_BYPASS..M_BYPASS + MAX_SOURCES as u32).contains(&i) => {
                if let Some(s) = ps.srcs.get_mut((i - M_BYPASS) as usize) {
                    s.off = !s.off;
                }
            }
            i if i == M_REMOVE + 99 => ps.srcs.clear(),
            i if (M_REMOVE..M_REMOVE + MAX_SOURCES as u32).contains(&i) => {
                ps.remove_source((i - M_REMOVE) as usize)
            }
            M_DCLEAR => {
                for s in ps.srcs.iter_mut() {
                    s.dmods.clear();
                }
            }
            i if (M_DMOD..M_DMOD + 4000).contains(&i) => {
                let r = (i - M_DMOD) / 1000;
                let slot = ((i - M_DMOD) % 1000) as i32 - 500;
                let had = ps
                    .srcs
                    .get(r as usize)
                    .and_then(|s| s.dmods.iter().position(|d| d.slot == slot));
                match had {
                    Some(j) => {
                        if let Some(s) = ps.srcs.get_mut(r as usize) {
                            s.dmods.remove(j);
                        }
                    }
                    // Le chemin du lacher sur une puce : memes limites.
                    None => {
                        let (k, i) = (key.to_string(), r as usize);
                        match cp_fxc::links::add_dmod(&mut self.fxc.t, &self.fxc.plan, &k, i, slot)
                        {
                            Ok(()) => {
                                self.fxc_arm(slot);
                                self.fxc_count("dmod");
                            }
                            Err(e) => self.fxc_say(e),
                        }
                    }
                }
            }
            i if (M_SRC..M_SRC + 1000).contains(&i) => {
                let slot = i as i32 - M_SRC as i32 - 500;
                match ps.index_of(slot) {
                    Some(k) => ps.remove_source(k),
                    None => {
                        let read = self.fxc_read_norm(key);
                        let ps = self.fxc.t.param_mut(key);
                        if !ps.sel && ps.srcs.is_empty() {
                            ps.base = read;
                            ps.x = false;
                            ps.y = false;
                        }
                        if let Err(e) = ps.add_source(slot) {
                            self.fxc_say(e);
                            return;
                        }
                        self.fxc_arm(slot);
                    }
                }
            }
            _ => {}
        }
        self.fxc_changed();
    }

    // -----------------------------------------------------------------------
    // Les menus
    // -----------------------------------------------------------------------

    fn fxc_menu(&mut self, c: Ctl, x: f32, y: f32) {
        match c {
            Ctl::Knob(k) | Ctl::Src(k) | Ctl::Sel(k) | Ctl::Chip(k, _) => {
                self.fxc_source_menu(&k, x, y)
            }
            Ctl::PanelTab(i) => {
                let all = [
                    "source",
                    "mods",
                    "constellation",
                    "macros",
                    "seq",
                    "fx",
                    "keys",
                ];
                let titles = [
                    "Source",
                    "Modulators",
                    "Constellation",
                    "Macros",
                    "Sequencer",
                    "Effects",
                    "Keyboard",
                ];
                let me = all[(i as usize).min(all.len() - 1)];
                let mut e = vec![MenuEntry::item(1, "Close")];
                let closed: Vec<usize> = (0..all.len())
                    .filter(|&k| !self.fxc.view.layout.has(all[k]))
                    .collect();
                if !closed.is_empty() {
                    e.push(MenuEntry::Sep);
                    for &k in &closed {
                        e.push(MenuEntry::item(
                            10 + k as u32,
                            format!("Open {} here", titles[k]),
                        ));
                    }
                }
                e.push(MenuEntry::Sep);
                e.push(MenuEntry::item(2, "Default layout for this size"));
                match self.fxc_popup(x, y, &e) {
                    1 => {
                        self.fxc.view.layout.remove(me);
                    }
                    2 => {
                        let c = self.fxc.view.layout_class;
                        self.fxc.view.layout = cp_ui::layout::Layout::workstation_for(c);
                    }
                    k if k >= 10 => {
                        let k = (k - 10) as usize;
                        if let Some(&p) = all.get(k) {
                            self.fxc.view.layout.add(p, Some(me));
                        }
                    }
                    _ => return,
                }
                self.fxc.prefs_dirty = true;
                self.fxc.view.mark();
            }
            // ROLL : tirer, ses reglages, son caractere, ses effets neufs.
            Ctl::Roll => {
                let cur = self.fxc.roll.kind();
                let mut e = vec![
                    MenuEntry::item(1, "Roll now"),
                    MenuEntry::item(2, "ROLL settings…"),
                    MenuEntry::Sep,
                ];
                e.extend(
                    KINDS.map(|k| MenuEntry::check(10 + k.index() as u32, k.label(), k == cur)),
                );
                e.push(MenuEntry::Sep);
                let (n, on) = (self.fxc.roll.batch, self.fxc.roll.fx_on);
                e.push(MenuEntry::check(20, format!("+ {n} FX"), on));
                match self.fxc_popup(x, y, &e) {
                    1 => self.fxc_roll(None),
                    2 => self.fxc.view.open_roll_settings(),
                    i @ 10..=12 => {
                        self.fxc_roll_op(&rollall::Op::Kind(KINDS[(i - 10) as usize]));
                    }
                    20 => self.fxc_roll_op(&rollall::Op::FxOn),
                    _ => {}
                }
            }
            c @ (Ctl::Js(..) | Ctl::ShapeKnob(_))
                if self.fxc_ikey(&c).is_some_and(|k| self.fxc_led(&k)) =>
            {
                if let Some(k) = self.fxc_ikey(&c) {
                    self.fxc_source_menu(&k, x, y);
                }
            }
            Ctl::Macro(n)
                if self
                    .fxc_ikey(&Ctl::Macro(n))
                    .is_some_and(|k| self.fxc_led(&k)) =>
            {
                if let Some(k) = self.fxc_ikey(&Ctl::Macro(n)) {
                    self.fxc_source_menu(&k, x, y);
                }
            }
            Ctl::Macro(n) | Ctl::MacroDot(n) => {
                let e = vec![
                    MenuEntry::item(1, "Rename…"),
                    MenuEntry::item(2, "Default name"),
                ];
                match self.fxc_popup(x, y, &e) {
                    1 => {
                        let cur = self.fxc.t.macro_names[n as usize - 1].clone();
                        if let Some(s) = self.fxc_ask("Rename the macro", "Name", &cur) {
                            self.fxc.t.macro_names[n as usize - 1] = s;
                            self.fxc_changed();
                        }
                    }
                    2 => {
                        self.fxc.t.macro_names[n as usize - 1].clear();
                        self.fxc_changed();
                    }
                    _ => {}
                }
            }
            Ctl::FxHead(g) | Ctl::FxVerb(g, _) => self.fxc_fx_menu(&g, x, y),
            Ctl::Batch(_) => self.fxc_batch_menu(x, y),
            Ctl::PresetField => self.fxc_preset_menu(x, y),
            Ctl::TrackField => self.fxc_track_list(),
            Ctl::SnapField => self.fxc_snap_menu(x, y),
            Ctl::WalkSync => {
                let cur = self.fxc.t.pad.walk_sync;
                let e: Vec<MenuEntry> = cp_fxc::model::WALK_SYNCS
                    .iter()
                    .enumerate()
                    .map(|(i, l)| MenuEntry::check(i as u32 + 1, *l, cur == i as u8))
                    .collect();
                let id = self.fxc_popup(x, y, &e);
                if id > 0 {
                    self.fxc.t.pad.walk_sync = (id - 1) as u8;
                    self.fxc_changed();
                }
            }
            Ctl::GrainGrid => {
                let cur = self.fxc.t.pad.grid;
                let e: Vec<MenuEntry> = (2..=4)
                    .map(|g| MenuEntry::check(g, format!("{g}x{g}"), cur as u32 == g))
                    .collect();
                let id = self.fxc_popup(x, y, &e);
                if id > 0 {
                    self.fxc.t.pad.grid = id as u8;
                    self.fxc_init_grains();
                    self.fxc_changed();
                }
            }
            Ctl::ShapePreset => self.shape_preset_menu(x, y),
            Ctl::ShapeSync => self.shape_sync_menu(x, y),
            Ctl::ModTile(id) => self.mods_menu(None, Some(id), x, y),
            Ctl::Tile(s) if self.mods_has_menu(&c) => self.mods_menu(Some(s), None, x, y),
            Ctl::JsMenu(panel, p) => self.fxc_js_menu(panel, p, x, y),
            Ctl::SourceMore => self.fxc_source_more(x, y),
            Ctl::AmpPreset => self.amp_preset_menu(x, y),
            Ctl::SeqLane(l) => self.fxc_lane_menu(l, x, y),
            Ctl::SeqPattern(k) => {
                let take = cp_fxc::seqclip::Take {
                    chords: false,
                    looped: true,
                };
                let head = vec![
                    MenuEntry::off(format!("Pattern {}", k + 1)),
                    MenuEntry::item(1, "Copy to the current pattern"),
                    MenuEntry::item(2, "Clear"),
                    MenuEntry::Sep,
                ];
                match self.fxc_clip_menu(head, &[k], take, x, y) {
                    1 => {
                        let cur = self.fxc.seq.as_ref().map_or(0, |j| j.r(219) as u32);
                        self.fxc_seq_request(2, (k as u32) * 16 + cur);
                    }
                    2 => self.fxc_seq_request(3, k as u32),
                    _ => {}
                }
            }
            Ctl::Play(cp_fxcview::chordpad::P::Clip) => {
                let (ks, take) = (self.fxc.view.play_clip(), self.fxc.view.play.take);
                let head = vec![MenuEntry::off(cp_fxc::seqclip::clip_name(&ks))];
                self.fxc_clip_menu(head, &ks, take, x, y);
            }
            _ => {}
        }
    }

    /// Le menu d'un clip a envoyer (des patterns du sequenceur), sous
    /// `head` : la colonne de la piste et ses cases libres (la grille se lit
    /// si la Session est fermee), ou le curseur d'edition. Rend un choix de
    /// `head` (1..9), 0 sinon.
    fn fxc_clip_menu(
        &mut self,
        mut head: Vec<MenuEntry>,
        ks: &[u8],
        take: cp_fxc::seqclip::Take,
        x: f32,
        y: f32,
    ) -> u32 {
        let track = self.fxc.guid.clone();
        let slots = self.ses_free_slots(&track);
        head.push(match &slots {
            Some((_, free)) => {
                let mut v = vec![MenuEntry::item(10, "Next free slot"), MenuEntry::Sep];
                v.extend(
                    free.iter()
                        .map(|&s| MenuEntry::item(100 + s as u32, format!("Scene {}", s + 1))),
                );
                MenuEntry::Sub("Send to Session".into(), v)
            }
            None => MenuEntry::off("Send to Session (no Session column)"),
        });
        head.push(MenuEntry::item(11, "Insert at the edit cursor"));
        let id = self.fxc_popup(x, y, &head);
        if id == 11 {
            let q = self.r.time_to_qn(self.r.cursor_position());
            self.chords_insert(ks, take, &track, q);
        } else if let (10.., Some((col, free))) = (id, slots) {
            let scene = if id >= 100 {
                Some((id - 100) as usize)
            } else {
                free.first().copied()
            };
            if let Some(scene) = scene {
                match self.ses_put_pattern(&track, ks, take, col, scene) {
                    Ok(m) => {
                        self.ses_say(m.clone());
                        self.fxc_say(m);
                    }
                    Err(m) => self.fxc_say(m),
                }
            }
        }
        if id < 10 { id } else { 0 }
    }

    fn fxc_fx_menu(&mut self, g: &str, x: f32, y: f32) {
        let Some(t) = self.fxc_t() else { return };
        let Some(fx) = self.fxc.chain.index_of(g) else {
            return;
        };
        let row = self.fxc.rows.iter().find(|r| r.guid == g).cloned();
        let det = row.as_ref().is_some_and(|r| r.detached);
        let only = self.fxc.t.fx_tracked_only.get(g).copied().unwrap_or(false);
        let max = self.fxc.t.fx_random_max.get(g).copied().unwrap_or(3);
        let pin = self.fxc_pin_of(t, g);
        let e = vec![
            MenuEntry::off(row.as_ref().map_or("FX".to_string(), |r| r.name.clone())),
            MenuEntry::check(1, "ROLL changes it", !det),
            MenuEntry::check(12, "Pin it here", pin == Pin::Here),
            MenuEntry::check(11, "Pin it last", pin == Pin::Last),
            MenuEntry::check(2, "Show tracked only", only),
            MenuEntry::Sep,
            MenuEntry::item(3, "Track all"),
            MenuEntry::item(4, "Track continuous only"),
            MenuEntry::item(5, "Track none"),
            MenuEntry::item(6, "Track at random"),
            MenuEntry::Sub(
                "Random count".into(),
                (1..=10)
                    .map(|n| MenuEntry::check(100 + n, n.to_string(), max as u32 == n))
                    .collect(),
            ),
            MenuEntry::Sep,
            MenuEntry::item(7, "Roll X / Y here"),
            MenuEntry::item(8, "Roll ranges here"),
            MenuEntry::item(9, "Roll bases here"),
            MenuEntry::Sep,
            MenuEntry::item(10, "Open the plugin window"),
        ];
        let id = self.fxc_popup(x, y, &e);
        let keys: Vec<String> = row
            .as_ref()
            .map(|r| r.params.iter().map(|p| p.key.clone()).collect())
            .unwrap_or_default();
        match id {
            1 => self.fxc_set_detached(g, !det),
            11 | 12 => {
                let want = if id == 11 { Pin::Last } else { Pin::Here };
                self.fxc_set_pin(t, g, if pin == want { Pin::No } else { want });
                return;
            }
            2 => {
                self.fxc.t.fx_tracked_only.insert(g.to_string(), !only);
            }
            3..=5 => {
                let rows: Vec<(String, u8)> = row
                    .as_ref()
                    .map(|r| r.params.iter().map(|p| (p.key.clone(), p.steps)).collect())
                    .unwrap_or_default();
                for (k, steps) in rows {
                    let on = match id {
                        3 => true,
                        4 => steps == 0,
                        _ => false,
                    };
                    let read = self.fxc_read_norm(&k);
                    let ps = self.fxc.t.param_mut(&k);
                    if on && !ps.sel && ps.srcs.is_empty() {
                        ps.base = read;
                    }
                    ps.sel = on;
                }
                if id != 5 {
                    self.fxc_ensure_bridge();
                }
            }
            6 => {
                roll::select_fx(&mut self.fxc.t, &keys, max as usize, &mut self.fxc.rng);
                for k in &keys {
                    if self
                        .fxc
                        .t
                        .params
                        .get(k)
                        .is_some_and(|p| p.sel && p.srcs.is_empty())
                    {
                        let v = self.fxc_read_norm(k);
                        self.fxc.t.param_mut(k).base = v;
                    }
                }
                self.fxc_ensure_bridge();
            }
            i @ 101..=110 => {
                self.fxc
                    .t
                    .fx_random_max
                    .insert(g.to_string(), (i - 100) as u8);
            }
            7 => roll::xy(
                &mut self.fxc.t,
                &keys,
                self.fxc.roll.exclusive_xy,
                &mut self.fxc.rng,
            ),
            8 => {
                let s = (*self.fxc.roll).clone();
                roll::ranges(&mut self.fxc.t, &keys, &s, &mut self.fxc.rng);
            }
            9 => {
                let out = roll::bases_uniform(&mut self.fxc.t, &keys, &mut self.fxc.rng);
                for (k, v) in out {
                    self.fxc_set_base(&k, v);
                }
            }
            10 => self.r.xc_fx_float(t, fx, true),
            _ => return,
        }
        self.fxc_changed();
    }

    /// Les effets colles en fin de chaine d'une piste.
    pub(crate) fn fxc_last_of(&self, t: Tk) -> Vec<String> {
        self.r
            .xc_track_ext(t, keys::LAST)
            .unwrap_or_default()
            .split_whitespace()
            .map(str::to_string)
            .collect()
    }

    /// La place du premier effet colle en fin de chaine d'une piste (un
    /// ajout se pose avant lui).
    pub(crate) fn fxc_last_index(&self, track: &str) -> Option<usize> {
        let r = self.r;
        let t = r.xc_track(track)?;
        self.fxc_last_of(t)
            .iter()
            .filter_map(|g| r.xc_fx_index(t, g))
            .min()
    }

    /// Les effets punaises la ou ils sont.
    pub(crate) fn fxc_pinned_here(&self, t: Tk) -> Vec<String> {
        self.r
            .xc_track_ext(t, keys::PIN)
            .unwrap_or_default()
            .split_whitespace()
            .map(str::to_string)
            .collect()
    }

    /// La punaise d'un effet.
    pub(crate) fn fxc_pin_of(&self, t: Tk, g: &str) -> Pin {
        if self.fxc_last_of(t).iter().any(|x| x == g) {
            Pin::Last
        } else if self.fxc_pinned_here(t).iter().any(|x| x == g) {
            Pin::Here
        } else {
            Pin::No
        }
    }

    /// Punaise un effet (ou le libere) ; en fin de chaine, l'y range.
    pub(crate) fn fxc_set_pin(&mut self, t: Tk, g: &str, pin: Pin) {
        let r = self.r;
        for (key, list, on) in [
            (keys::LAST, self.fxc_last_of(t), pin == Pin::Last),
            (keys::PIN, self.fxc_pinned_here(t), pin == Pin::Here),
        ] {
            // Seulement les effets encore la (un effet efface sort de la
            // liste).
            let mut v: Vec<String> = list
                .into_iter()
                .filter(|x| x != g && r.xc_fx_index(t, x).is_some())
                .collect();
            if on {
                v.push(g.to_string());
            }
            r.xc_set_track_ext(t, key, &v.join(" "));
        }
        self.fxc_keep_last_on(t);
        self.fxc_scan_chain();
        self.fxc_say(match pin {
            Pin::No => "Released",
            Pin::Here => "Pinned here",
            Pin::Last => "Pinned last",
        });
    }

    /// Les effets colles reviennent en fin de chaine, dans leur ordre, si
    /// quelque chose s'est pose apres eux (un ajout de REAPER, un glisser).
    /// Les liens suivent leur effet (par GUID).
    pub(crate) fn fxc_keep_last(&mut self) {
        if let Some(t) = self.fxc_t() {
            self.fxc_keep_last_on(t);
        }
    }

    /// [`App::fxc_keep_last`], sur une piste quelconque.
    fn fxc_keep_last_on(&mut self, t: Tk) {
        let last = self.fxc_last_of(t);
        if last.is_empty() {
            return;
        }
        let r = self.r;
        let n = r.xc_fx_count(t);
        let pinned: Vec<String> = (0..n)
            .filter_map(|i| r.xc_fx_guid(t, i))
            .filter(|g| last.contains(g))
            .collect();
        let at_end = pinned
            .iter()
            .enumerate()
            .all(|(k, g)| r.xc_fx_index(t, g) == Some(n - pinned.len() + k));
        if pinned.is_empty() || at_end {
            return;
        }
        let snap = self.fxc_snapshot_for_move(t);
        for g in &pinned {
            if let Some(cur) = r.xc_fx_index(t, g) {
                // La place d'arrivee se compte AVANT le retrait : n = au bout.
                r.xc_fx_move(t, cur, n);
            }
        }
        self.fxc_repair_after_move(t, &snap);
        self.fxc_scan_chain();
    }

    /// Le de d'un effet : eteint, ROLL le laisse (ses reglages, son etat, sa
    /// place). Ses modulations, ses liens et le pad continuent.
    pub(crate) fn fxc_set_detached(&mut self, g: &str, det: bool) {
        let Some(t) = self.fxc_t() else { return };
        let mut d: Vec<String> = self
            .r
            .xc_track_ext(t, keys::DETACHED)
            .unwrap_or_default()
            .split_whitespace()
            .map(str::to_string)
            .collect();
        if det {
            d.push(g.to_string());
        } else {
            d.retain(|x| x != g);
        }
        d.sort();
        d.dedup();
        self.r.xc_set_track_ext(t, keys::DETACHED, &d.join(" "));
        self.fxc_scan_chain();
        self.fxc_changed();
    }

    // -----------------------------------------------------------------------
    // Le glisser commun : des effets tires d'une autre vue
    // -----------------------------------------------------------------------

    /// FX Constellation prend cette charge (il montre une piste).
    pub(crate) fn fxc_takes(&self, p: &crate::carry::Payload) -> bool {
        match p {
            crate::carry::Payload::Plugins(v) => !v.is_empty() && self.fxc_t().is_some(),
            crate::carry::Payload::Pattern { .. } => false,
        }
    }

    /// Des effets au-dessus de la fenetre : l'onglet des parametres se
    /// montre, la colonne et la place du lacher s'allument.
    pub(crate) fn fxc_carry_over(&mut self, x: f32, y: f32) {
        if self.fxc.view.ext_drop == Some((x, y)) {
            return;
        }
        if self.fxc.view.tab != 0 {
            self.fxc.view.tab = 0;
            self.fxc.view.show_panel("fx");
            self.fxc.prefs_dirty = true;
        }
        self.fxc.view.ext_drop = Some((x, y));
        self.fxc.view.mark();
        self.fxc_kick();
    }

    pub(crate) fn fxc_carry_leave(&mut self) {
        if self.fxc.view.ext_drop.take().is_some() {
            self.fxc.view.mark();
            self.fxc_kick();
        }
    }

    /// PAR QUOI COMMENCER sur une piste sans WorkStation : « Synth » pose la
    /// Source, « Effects » montre sa chaine. L'etat d'une piste neuve, ecrit
    /// tout de suite, est la marque du choix : la piste la garde (un autre
    /// jour, un autre projet), un seul Ctrl+Z la reprend avec la Source.
    pub(crate) fn fxc_start(&mut self, synth: bool) {
        if !self.fxc_blank() {
            return;
        }
        self.r.xc_undo_begin();
        let on = !synth || self.fxc_source_add().is_some();
        if on {
            if !synth {
                self.fxc.view.tab = 0;
                self.fxc.view.show_panel("fx");
                self.fxc.prefs_dirty = true;
            }
            self.fxc_changed();
            self.fxc_save_now();
            self.fxc_count("start");
        }
        self.r.xc_undo_end(if synth {
            "WorkStation: Synth"
        } else {
            "WorkStation: Effects"
        });
        self.fxc.view.mark_full();
    }

    /// Les effets laches : a la place montree (avant l'effet vise, ou a la
    /// fin). La post-insertion du navigateur s'applique.
    pub(crate) fn fxc_carry_drop(&mut self, p: crate::carry::Payload, x: f32, y: f32) -> bool {
        let crate::carry::Payload::Plugins(plugins) = p else {
            return false;
        };
        let Some(t) = self.fxc_t() else {
            return false;
        };
        let r = self.r;
        // Sur une piste sans WorkStation, le depot vaut choix : l'effet et la
        // marque dans le meme pas d'annulation.
        let first = self.fxc_blank();
        if first {
            r.xc_undo_begin();
        }
        let before = self.fxc.view.drop_place(x, y);
        let guid = self.fxc.guid.clone();
        let last = self.fxc_last_of(t);
        let n = r.xc_fx_count(t);
        let place_of = |g: &str| (0..n).find(|&i| r.xc_fx_guid(t, i).as_deref() == Some(g));
        // Avant l'effet vise ; sinon apres le dernier effet de l'utilisateur
        // qui n'est pas punaise en fin de chaine.
        let at = before.as_deref().and_then(place_of).unwrap_or_else(|| {
            (0..n)
                .rev()
                .filter(|&i| fx_kind_at(&r, t, i) == FxKind::User)
                .find(|&i| r.xc_fx_guid(t, i).is_some_and(|g| !last.contains(&g)))
                .map_or(n, |i| i + 1)
        });
        self.fxb_add_to(&plugins, Some(at), Some(guid), false, true);
        self.fxc_scan_chain();
        self.fxc_count("carry_drop");
        self.fxc_changed();
        if first {
            self.fxc_save_now();
            r.xc_undo_end("WorkStation: Effects");
        }
        true
    }

    /// Les effets hors de ROLL d'une piste quelconque (GUID d'effets).
    pub(crate) fn fxc_detached_of(&self, track: &str) -> Vec<String> {
        self.r
            .xc_track(track)
            .and_then(|t| self.r.xc_track_ext(t, keys::DETACHED))
            .unwrap_or_default()
            .split_whitespace()
            .map(str::to_string)
            .collect()
    }

    /// Le de d'un effet d'une piste quelconque : la piste montree passe par
    /// `fxc_set_detached`, une autre garde la liste.
    pub(crate) fn fxc_set_detached_on(&mut self, track: &str, g: &str, det: bool) {
        let r = self.r;
        let Some(t) = r.xc_track(track) else { return };
        if self.fxc_t() == Some(t) && self.fxc.guid == track {
            self.fxc_set_detached(g, det);
            return;
        }
        let mut d = self.fxc_detached_of(track);
        if det {
            d.push(g.to_string());
        } else {
            d.retain(|x| x != g);
        }
        d.sort();
        d.dedup();
        r.xc_set_track_ext(t, keys::DETACHED, &d.join(" "));
    }

    pub(crate) fn fxc_fx_verb(&mut self, g: &str, k: u8) {
        let Some(t) = self.fxc_t() else { return };
        let Some(fx) = self.fxc.chain.index_of(g) else {
            return;
        };
        let keys: Vec<String> = self
            .fxc
            .rows
            .iter()
            .find(|r| r.guid == g)
            .map(|r| r.params.iter().map(|p| p.key.clone()).collect())
            .unwrap_or_default();
        match k {
            0 => self.r.xc_fx_float(t, fx, true),
            1 => {
                let on = self.r.xc_fx_enabled(t, fx);
                self.fxc_bypass(t, fx, !on);
                self.fxc_read_values(true);
            }
            2 => {
                roll::xy(
                    &mut self.fxc.t,
                    &keys,
                    self.fxc.roll.exclusive_xy,
                    &mut self.fxc.rng,
                );
                self.fxc_changed();
            }
            3 => {
                let s = (*self.fxc.roll).clone();
                roll::ranges(&mut self.fxc.t, &keys, &s, &mut self.fxc.rng);
                self.fxc_changed();
            }
            4 => {
                let out = roll::bases_uniform(&mut self.fxc.t, &keys, &mut self.fxc.rng);
                for (k, v) in out {
                    self.fxc_set_base(&k, v);
                }
            }
            6 => self.fxc_remove_fx(t, fx),
            7 => {
                let det = self.fxc.rows.iter().any(|r| r.guid == g && r.detached);
                self.fxc_set_detached(g, !det);
            }
            8 => {
                // Le dernier de la chaine se punaise la : ce qu'on ajoute
                // passe devant lui. Un autre garde sa place.
                let end = self.fxc.rows.last().is_some_and(|r| r.guid == g);
                let pin = match self.fxc_pin_of(t, g) {
                    Pin::No if end => Pin::Last,
                    Pin::No => Pin::Here,
                    _ => Pin::No,
                };
                self.fxc_set_pin(t, g, pin);
            }
            _ => {
                let (x, y) = self.fxc.view.mouse;
                self.fxc_fx_menu(g, x, y);
            }
        }
    }

    /// Contourne un effet ou le rallume, sans marche, en un pas d'annulation.
    pub(crate) fn fxc_bypass(&mut self, t: Tk, fx: usize, on: bool) {
        let r = self.r;
        r.xc_undo(if on { "Enable FX" } else { "Bypass FX" }, || {
            crate::fxc_soft::switch(&r, t, &[(fx, on)]);
        });
    }

    /// Retire un effet de la chaine (le x d'un device) : un pas
    /// d'annulation, les liens des autres recales.
    fn fxc_remove_fx(&mut self, t: Tk, fx: usize) {
        let r = self.r;
        r.xc_undo_begin();
        let snap = self.fxc_snapshot_links(t);
        crate::fxc_soft::delete(&r, t, fx);
        self.fxc_repair_links(t, &snap);
        r.xc_undo_end("Remove FX");
        self.fxc_count("fx_remove");
        self.fxc_scan_chain();
        self.fxc.links_dirty = true;
        self.fxc_changed();
    }

    /// La place ou tombe un effet qu'on tire (comptee avant le geste) :
    /// juste avant `before` (aucun : apres le dernier).
    fn fxc_place_for(&self, t: Tk, g: &str, before: Option<&str>) -> Option<usize> {
        let r = self.r;
        match before {
            Some(b) => r.xc_fx_index(t, b),
            None => self
                .fxc
                .rows
                .iter()
                .filter(|x| x.guid != g)
                .filter_map(|x| r.xc_fx_index(t, &x.guid))
                .max()
                .map(|i| i + 1),
        }
    }

    /// Ctrl et tirer : une copie de l'effet, ses reglages compris, a la place
    /// lachee. Un pas d'annulation ; ses liens restent a l'original.
    pub(crate) fn fxc_copy_fx(&mut self, g: &str, before: Option<&str>) {
        let Some(t) = self.fxc_t() else { return };
        let r = self.r;
        let Some(cur) = r.xc_fx_index(t, g) else {
            return;
        };
        let dest = match before {
            Some(b) => r.xc_fx_index(t, b),
            None => self.fxc_place_for(t, "", None),
        };
        let Some(dest) = dest else { return };
        r.xc_undo_begin();
        let snap = self.fxc_snapshot_for_move(t);
        r.xc_fx_copy_to(t, cur, t, dest, false);
        self.fxc_repair_after_move(t, &snap);
        r.xc_undo_end("Copy FX");
        self.fxc_count("fx_copy");
        self.fxc_scan_chain();
        self.fxc_keep_last();
        self.fxc_changed();
    }

    /// Un effet tire : sa nouvelle place. Un pas d'annulation ; les liens
    /// suivent leur effet ; les effets punaises en fin de chaine y restent.
    pub(crate) fn fxc_reorder(&mut self, g: &str, before: Option<&str>) {
        let Some(t) = self.fxc_t() else { return };
        let r = self.r;
        let Some(cur) = r.xc_fx_index(t, g) else {
            return;
        };
        let dest = self.fxc_place_for(t, g, before);
        let Some(dest) = dest else { return };
        if dest == cur || dest == cur + 1 {
            return;
        }
        r.xc_undo_begin();
        let snap = self.fxc_snapshot_for_move(t);
        r.xc_fx_move(t, cur, dest);
        self.fxc_repair_after_move(t, &snap);
        r.xc_undo_end("Move FX");
        self.fxc_count("fx_reorder");
        self.fxc_scan_chain();
        self.fxc_keep_last();
        self.fxc_changed();
    }

    // -----------------------------------------------------------------------
    // ROLL
    // -----------------------------------------------------------------------

    /// Les parametres et les effets du pool ROLL ([`roll::pool_fx`] : jamais
    /// un effet du systeme, CP Source comprise).
    pub(crate) fn fxc_pool(&self) -> (Vec<String>, Vec<String>) {
        let detached: Vec<String> = self
            .fxc
            .rows
            .iter()
            .filter(|r| r.detached)
            .map(|r| r.guid.clone())
            .collect();
        let fx = roll::pool_fx(&self.fxc.chain, &detached);
        let keys = self
            .fxc
            .rows
            .iter()
            .filter(|r| fx.contains(&r.guid))
            .flat_map(|r| r.params.iter().map(|p| p.key.clone()))
            .filter(|k| !self.fxc.unlinkable.contains(k))
            .collect();
        (keys, fx)
    }

    /// Un nouvel ordre pour les effets du pool (les autres ne bougent pas).
    pub(crate) fn fxc_shuffle(&mut self, fxs: &[String]) {
        let Some(t) = self.fxc_t() else { return };
        let r = self.r;
        // Seulement les effets encore sur la piste (la liste a pu vieillir),
        // autour de ceux qui sont punaises.
        let fxs: Vec<String> = fxs
            .iter()
            .filter(|g| r.xc_fx_index(t, g).is_some() && self.fxc_pin_of(t, g) == Pin::No)
            .cloned()
            .collect();
        let perm = roll::order(fxs.len(), &mut self.fxc.rng);
        let order: Vec<String> = perm.iter().map(|&i| fxs[i].clone()).collect();
        self.fxc_put_order(&fxs, &order);
    }

    /// Les effets `fxs` (du pool) reprennent leurs places dans l'ordre
    /// `order` (les autres effets ne bougent pas) ; leurs liens suivent.
    pub(crate) fn fxc_put_order(&mut self, fxs: &[String], order: &[String]) {
        let Some(t) = self.fxc_t() else { return };
        let r = self.r;
        let mut slots: Vec<usize> = fxs.iter().filter_map(|g| r.xc_fx_index(t, g)).collect();
        slots.sort();
        if slots.len() != fxs.len() || order.len() != fxs.len() {
            return;
        }
        let snap = self.fxc_snapshot_for_move(t);
        for (k, g) in order.iter().enumerate() {
            let dest = slots[k];
            let Some(cur) = r.xc_fx_index(t, g) else {
                continue;
            };
            if cur > dest {
                // Echange : cur vient a dest, celui de dest va a cur.
                r.xc_fx_move(t, cur, dest);
                r.xc_fx_move(t, dest + 1, cur + 1);
            }
        }
        self.fxc_repair_after_move(t, &snap);
    }

    // -----------------------------------------------------------------------
    // Les formes tirees (MO sur une piste sans forme, la post-insertion)
    // -----------------------------------------------------------------------

    /// La forme du slot `n` (1..16) tiree : une boucle a la piste (« Shape
    /// k », posee si le slot n'en a pas ; une copie d'un global garde sa
    /// forme), son preset, sa vitesse ou sa division, sa phase.
    pub(crate) fn fxc_roll_shape(&mut self, n: u8, rr: &roll::SlotRoll) {
        use cp_fxc::slots::shapes;
        let (Some(t), Some(fx)) = (self.fxc_t(), self.fxc.chain.find(FxKind::Shapes)) else {
            return;
        };
        if self.mods_map(t).id_of(n).is_some() {
            return;
        }
        let code = shapes::code(n as usize);
        self.own_load();
        let mut s = match self.fxc.own.shape(code) {
            Some(pts) => self.shape_get(t, fx, n as usize, pts),
            None => cp_shape::Preset::Sine.shape(),
        };
        roll::apply_roll(&mut s, rr);
        self.shape_put(t, fx, n as usize, &s, true, Some(true));
        if self.fxc.own.has(code) {
            self.fxc.own.set_shape(code, s, true);
        } else {
            self.fxc.own.add_shape(n, s);
        }
        self.own_save();
        self.mods_refresh_rows();
    }

    // -----------------------------------------------------------------------
    // Les pas peints
    // -----------------------------------------------------------------------

    fn fxc_step(&mut self, c: Ctl, k: u8, v: f64) {
        if let Ctl::SeqLane(l) = c {
            let Some((t, fx)) = self.fxc_js(SEQ) else {
                return;
            };
            // La loi de la vue (`panels::lane_raw`) : la valeur qu'elle
            // montre est celle qu'on ecrit.
            let raw = panels::lane_raw(l as usize, v);
            self.r
                .xc_set_raw(t, fx, panels::lane_base(l as usize) + k as usize, raw);
            if let Some(j) = self.fxc.seq.as_mut() {
                let p = panels::lane_base(l as usize) + k as usize;
                if p < j.raw.len() {
                    j.raw[p] = raw;
                }
            }
            self.fxc.view.mark();
        }
    }

    // -----------------------------------------------------------------------
    // Les effets internes : CP Source, le sequenceur, le JSFX des notes
    // -----------------------------------------------------------------------

    pub(crate) fn fxc_js(&self, panel: u8) -> Option<(Tk, usize)> {
        let t = self.fxc_t()?;
        if panel == panels::SRC {
            return Some((t, self.fxc_source_fx()?));
        }
        let k = match panel {
            SEQ => FxKind::Seq,
            _ => return None,
        };
        Some((t, self.fxc.chain.find(k)?))
    }

    /// L'effet d'un onglet, pose s'il manque : le premier geste sur la
    /// Source pose CP Source, puis le geste s'applique. Le sequenceur ne se
    /// pose que par son bouton.
    fn fxc_js_ready(&mut self, panel: u8) -> Option<(Tk, usize)> {
        if panel == panels::SRC && self.fxc_source_fx().is_none() {
            self.fxc_source_add()?;
        }
        self.fxc_js(panel)
    }

    fn fxc_js_value(&mut self, panel: u8, p: usize, v: f64) {
        let Some((t, fx)) = self.fxc_js_ready(panel) else {
            return;
        };
        let r = self.r;
        if panel == panels::SRC {
            // CP Source : chaque reglage va de 0 a 1. Seul ce reglage se
            // relit (le geste tourne a la cadence de la souris).
            r.xc_set(t, fx, p, v);
            match self.fxc.source.as_mut().filter(|j| p < j.norm.len()) {
                Some(j) => {
                    let got = r.xc_get(t, fx, p);
                    j.norm[p] = got;
                    j.raw[p] = got;
                }
                None => self.fxc_refresh_js(FxKind::Source),
            }
            self.fxc.view.mark();
            return;
        }
        if panel == SEQ {
            let (t, fx) = self.fxc_seq_home(p).unwrap_or((t, fx));
            // Sa course telle que REAPER la lit : 0 est au milieu d'un LO de
            // -7 a 14.
            let (lo, hi, mid) = r.xc_span(t, fx, p);
            if hi - lo >= 2.0 {
                let v = cp_fxc::links::Unit::new(lo, hi, mid).raw(v);
                r.xc_set_raw(t, fx, p, v.round().clamp(lo, hi));
            } else {
                r.xc_set(t, fx, p, v);
            }
        } else {
            r.xc_set(t, fx, p, v);
        }
        self.fxc_refresh_js(FxKind::Seq);
    }

    /// La cle du modele d'un reglage de CP Source, s'il est mene.
    fn fxc_src_led(&self, fx: usize, p: usize) -> Option<String> {
        let k = cp_fxc::model::pkey(&self.fxc.chain.fx.get(fx)?.guid, p);
        self.fxc_led(&k).then_some(k)
    }

    /// La valeur d'un reglage de CP Source : la sienne (sa base, mene), ou
    /// son defaut tant qu'elle n'est pas posee (un menu se lit avant que le
    /// choix la pose).
    fn fxc_src_value(&self, p: usize) -> f64 {
        match self.fxc_js(panels::SRC) {
            Some((t, fx)) => match self.fxc_src_led(fx, p) {
                Some(k) => self.fxc.t.params.get(&k).map_or(0.0, |ps| ps.base),
                None => self.r.xc_get(t, fx, p),
            },
            None => cp_source::PARAMS.get(p).map_or(0.0, |d| d.1),
        }
    }

    /// Un choix de CP Source (une liste, un interrupteur) : ROLL met aussi
    /// ceux-la sous le pad ou sous une forme, le choix devient leur base.
    fn fxc_src_put(&mut self, p: usize, v: f64) {
        let Some((t, fx)) = self.fxc_js_ready(panels::SRC) else {
            return;
        };
        match self.fxc_src_led(fx, p) {
            Some(k) => self.fxc_set_base(&k, v),
            None => {
                self.r.xc_set(t, fx, p, v);
            }
        }
    }

    fn fxc_js_menu(&mut self, panel: u8, p: usize, x: f32, y: f32) {
        // CP Source : les cases d'une liste (`cp_source::enum_names`) ; la
        // gamme garde sa tonique (un autre reglage) en sous-menu. Absente,
        // le menu montre ses defauts et le choix la pose.
        if panel == panels::SRC {
            use cp_source::{ROOT_NAMES, enum_index, enum_names, enum_value, p as sp};
            let Some(names) = enum_names(p) else {
                return;
            };
            let cur = enum_index(p, self.fxc_src_value(p)).unwrap_or(0);
            let mut e: Vec<MenuEntry> = names
                .iter()
                .enumerate()
                .map(|(i, n)| MenuEntry::check(1 + i as u32, *n, i == cur))
                .collect();
            if p == sp::SCALE {
                let rp = sp::SCALE_ROOT;
                let root = enum_index(rp, self.fxc_src_value(rp)).unwrap_or(0);
                e.push(MenuEntry::Sub(
                    format!("Root  {}", ROOT_NAMES[root.min(11)]),
                    ROOT_NAMES
                        .iter()
                        .enumerate()
                        .map(|(i, rt)| MenuEntry::check(100 + i as u32, *rt, i == root))
                        .collect(),
                ));
            }
            let (pi, v) = match self.fxc_popup(x, y, &e) {
                i @ 1..=99 => (p, enum_value(p, i as usize - 1)),
                i @ 100..=111 => (sp::SCALE_ROOT, enum_value(sp::SCALE_ROOT, i as usize - 100)),
                _ => return,
            };
            if let Some(v) = v {
                self.fxc_src_put(pi, v);
            }
            self.fxc_read_values(true);
            return;
        }
        // La tonalite des accords peut etre celle de la piste Global.
        let Some((t, fx)) = self.fxc_seq_home(p) else {
            return;
        };
        let cur = self.r.xc_get_raw(t, fx, p).0.round() as i64;
        let opts: Vec<(i64, String)> = {
            match p {
                3 => RATES
                    .iter()
                    .enumerate()
                    .map(|(i, s)| (i as i64, s.to_string()))
                    .collect(),
                5 => DIRS
                    .iter()
                    .enumerate()
                    .map(|(i, s)| (i as i64, s.to_string()))
                    .collect(),
                7 => {
                    let root = self.r.xc_get_raw(t, fx, 6).0.round() as i64;
                    let mut e: Vec<MenuEntry> = SCALES[1..]
                        .iter()
                        .enumerate()
                        .map(|(i, s)| MenuEntry::check(1 + i as u32, *s, cur == i as i64))
                        .collect();
                    e.push(MenuEntry::Sub(
                        format!("Root  {}", ROOTS[root.clamp(0, 11) as usize]),
                        ROOTS
                            .iter()
                            .enumerate()
                            .map(|(i, rt)| MenuEntry::check(100 + i as u32, *rt, root == i as i64))
                            .collect(),
                    ));
                    let was = self.fxc.seq.as_ref().map(chordui::key_of);
                    match self.fxc_popup(x, y, &e) {
                        i @ 1..=16 => {
                            self.r.xc_set_raw(t, fx, p, (i - 1) as f64);
                        }
                        i @ 100..=111 => {
                            self.r.xc_set_raw(t, fx, 6, (i - 100) as f64);
                        }
                        _ => {}
                    };
                    self.fxc_read_values(true);
                    if let Some(was) = was {
                        self.fxc_chords_rekey(&was);
                    }
                    return;
                }
                8 => (0..=8).map(|i| (i, format!("Oct {i}"))).collect(),
                10 => KEYS
                    .iter()
                    .enumerate()
                    .map(|(i, s)| (i as i64, s.to_string()))
                    .collect(),
                11 => (1..=16).map(|i| (i, format!("Ch {i}"))).collect(),
                223 => std::iter::once((0, "Off".to_string()))
                    .chain((1..=10).map(|i| (i, format!("C{}", i - 2))))
                    .collect(),
                224 => PAT_WHEN
                    .iter()
                    .enumerate()
                    .map(|(i, s)| (i as i64, s.to_string()))
                    .collect(),
                227 => ARP_ORDERS
                    .iter()
                    .enumerate()
                    .map(|(i, s)| (i as i64, s.to_string()))
                    .collect(),
                228 => (1..=4).map(|i| (i, format!("{i} oct"))).collect(),
                p if p >= 20 && (p - 20) % 22 == 17 => SPEEDS
                    .iter()
                    .enumerate()
                    .map(|(i, s)| (i as i64, s.to_string()))
                    .collect(),
                _ => return,
            }
        };
        let e: Vec<MenuEntry> = opts
            .iter()
            .map(|(v, l)| MenuEntry::check((*v + 1000) as u32, l.clone(), *v == cur))
            .collect();
        let id = self.fxc_popup(x, y, &e);
        if id >= 1 {
            self.r.xc_set_raw(t, fx, p, id as f64 - 1000.0);
            self.fxc_read_values(true);
        }
    }

    /// Le menu « ··· » de PLAY (CP Source) : Glide Mode, Priority, Phase.
    fn fxc_source_more(&mut self, x: f32, y: f32) {
        use cp_source::{enum_index, enum_names, enum_value, p};
        let ps = [
            (p::GLIDE_MODE, "Glide"),
            (p::PRIORITY, "Priority"),
            (p::PHASE, "Phase"),
        ];
        let e: Vec<MenuEntry> = ps
            .iter()
            .enumerate()
            .map(|(k, (pi, title))| {
                let names = enum_names(*pi).unwrap_or(&[]);
                let cur = enum_index(*pi, self.fxc_src_value(*pi)).unwrap_or(0);
                MenuEntry::Sub(
                    format!("{title}  {}", names.get(cur).copied().unwrap_or("")),
                    names
                        .iter()
                        .enumerate()
                        .map(|(i, n)| {
                            MenuEntry::check(100 * (k as u32 + 1) + i as u32, *n, i == cur)
                        })
                        .collect(),
                )
            })
            .collect();
        let id = self.fxc_popup(x, y, &e);
        let (k, i) = ((id / 100) as usize, (id % 100) as usize);
        if let Some((pi, _)) = k.checked_sub(1).and_then(|k| ps.get(k)) {
            if let Some(v) = enum_value(*pi, i) {
                self.fxc_src_put(*pi, v);
                self.fxc_read_values(true);
            }
        }
    }

    /// Une voie du sequenceur : la rouler, la remettre, la decaler.
    fn fxc_lane_menu(&mut self, l: u8, x: f32, y: f32) {
        let Some((t, fx)) = self.fxc_js(SEQ) else {
            return;
        };
        let lane = &LANES[l as usize % 9];
        let base = panels::lane_base(l as usize);
        let len = self
            .r
            .xc_get_raw(t, fx, base + 16)
            .0
            .round()
            .clamp(1.0, 16.0) as usize;
        let mut e = vec![
            MenuEntry::off(lane.name),
            MenuEntry::item(8, "Patterns"),
            MenuEntry::item(1, "Roll lane"),
            MenuEntry::item(2, "Reset lane"),
            MenuEntry::item(3, "Shift left"),
            MenuEntry::item(4, "Shift right"),
        ];
        if lane.bools {
            e.push(MenuEntry::Sep);
            e.push(MenuEntry::item(5, "All on"));
            e.push(MenuEntry::item(6, "All off"));
            e.push(MenuEntry::item(7, "Invert"));
        }
        let id = self.fxc_popup(x, y, &e);
        let read = |a: &App, k: usize| a.r.xc_get_raw(t, fx, base + k).0;
        let mut v: Vec<f64> = (0..16).map(|k| read(self, k)).collect();
        let default = match l {
            0 => 1.0,
            3 => 100.0,
            4 => 50.0,
            5 => 100.0,
            7 | 8 => 0.5,
            _ => 0.0,
        };
        match id {
            1 => {
                self.fxc_seq_roll(1 << l);
                return;
            }
            8 => {
                self.fxc.view.open_motifs(l);
                return;
            }
            2 => v.iter_mut().for_each(|x| *x = default),
            3 => v[..len].rotate_left(1),
            4 => v[..len].rotate_right(1),
            5 => v.iter_mut().for_each(|x| *x = 1.0),
            6 => v.iter_mut().for_each(|x| *x = 0.0),
            7 => v
                .iter_mut()
                .for_each(|x| *x = if *x > 0.5 { 0.0 } else { 1.0 }),
            _ => return,
        }
        for (k, x) in v.iter().enumerate() {
            self.r.xc_set_raw(t, fx, base + k, *x);
        }
        self.fxc_read_values(true);
    }

    /// Un motif de base sur une voie : ses seize pas et sa longueur, rien
    /// d'autre. Seul ce qui change s'ecrit (un seul pas d'annulation, celui
    /// que REAPER pose apres la rafale).
    pub(crate) fn fxc_seq_motif(&mut self, l: u8, m: &cp_fxc::seqpat::Motif) {
        let Some((t, fx)) = self.fxc_js(SEQ) else {
            return;
        };
        let r = self.r;
        let base = panels::lane_base(l as usize % LANES.len());
        let len = (base + 16, f64::from(m.len));
        let steps = m.vals.iter().enumerate().map(|(k, v)| (base + k, *v));
        for (p, v) in steps.chain([len]) {
            if (r.xc_get_raw(t, fx, p).0 - v).abs() > 1e-6 {
                r.xc_set_raw(t, fx, p, v);
            }
            if let Some(x) = self.fxc.seq.as_mut().and_then(|j| j.raw.get_mut(p)) {
                *x = v;
            }
        }
        self.fxc.view.mark();
        self.fxc_count("seq_motif");
    }

    /// Le sequenceur, apres le clavier (le MIDI du clavier passe par ses
    /// modes Keys), avant le JSFX Notes et l'instrument.
    pub(crate) fn fxc_seq_add(&mut self) {
        let Some(t) = self.fxc_t() else { return };
        if self.fxc.chain.find(FxKind::Seq).is_some() {
            return;
        }
        let at = self.fxc.chain.find(FxKind::Keys).map_or(0, |i| i + 1);
        if let Some(fx) = self.fxc_insert(cp_fxc::slots::seq::ADD, Some(at)) {
            if let Some(park) = self.r.xc_track_ext(t, cp_fxc::slots::seq::PARK) {
                for kv in park.split(';') {
                    if let Some(w) = kv.strip_prefix(PARK_HITS) {
                        let w: Vec<f64> = w.split(' ').filter_map(|x| x.parse().ok()).collect();
                        let at = |i: usize| w.get(i).copied().unwrap_or(0.0);
                        if let Some(h) = cp_fxc::chords::Rhythm::of_words(at) {
                            self.chords_write_rhythm(t, fx, &h, true);
                        }
                    } else if let Some((p, v)) = kv.split_once('=') {
                        if let (Ok(p), Ok(v)) = (p.parse::<usize>(), v.parse::<f64>()) {
                            if p != 1 {
                                self.r.xc_set_raw(t, fx, p, v);
                            }
                        }
                    }
                }
                self.r.xc_set_track_ext(t, cp_fxc::slots::seq::PARK, "");
            }
            self.r.xc_set_raw(t, fx, 1, 0.0);
            // CP Source joue la sequence : Trigger = Notes (Poly ne bouge
            // pas).
            // Ecrit toujours : un reglage de plugin CLAP ecrit a l'instant
            // (le bourdon choisi juste avant) se relit encore a son ancienne
            // valeur ; se fier a la lecture laissait le bourdon gagner.
            if let Some(sfx) = self.fxc_source_fx() {
                use cp_source::{enum_index, enum_value, p as sp};
                let trig = enum_index(sp::TRIGGER, self.r.xc_get(t, sfx, sp::TRIGGER));
                if let Some(v) = enum_value(sp::TRIGGER, 0) {
                    self.r.xc_set(t, sfx, sp::TRIGGER, v);
                }
                if trig != Some(0) {
                    self.fxc_say("Source set to Notes so it plays the sequence");
                }
            }
            self.fxc_count("seq_add");
        }
        self.fxc_read_values(true);
    }

    fn fxc_seq_remove(&mut self) {
        let Some(t) = self.fxc_t() else { return };
        let Some(fx) = self.fxc.chain.find(FxKind::Seq) else {
            return;
        };
        // Les seize patterns vivent dans la memoire du JSFX, qu'une extension
        // ne lit pas : seul le pattern courant reste avec la piste.
        let mask = self
            .r
            .xc_get_raw(t, fx, cp_fxc::slots::seq::MASK)
            .0
            .max(0.0) as u32;
        let n = mask.count_ones();
        if n > 1
            && !crate::gtab::selftest()
            && !self.fxc_confirm(
                &format!("Remove the sequencer and {} other patterns?", n - 1),
                "Remove",
                true,
            )
        {
            return;
        }
        let mut park: Vec<String> = (0..self.r.xc_param_count(t, fx))
            .filter(|p| !cp_fxc::slots::seq::INTERNAL.contains(p))
            .map(|p| format!("{p}={:.9}", self.r.xc_get_raw(t, fx, p).0))
            .collect();
        if let Some(h) = &self.fxc.chords.rhythm {
            let w: Vec<String> = h.words().iter().map(f64::to_string).collect();
            park.push(format!("{PARK_HITS}{}", w.join(" ")));
        }
        match self.fxc_retire(fx) {
            Ok(()) => {
                self.r
                    .xc_set_track_ext(t, cp_fxc::slots::seq::PARK, &park.join(";"));
                self.fxc_say("sequencer removed; its settings stay with the track");
                self.fxc_count("seq_remove");
            }
            Err(e) => self.fxc_say(format!("the sequencer stays: {e}")),
        }
        self.fxc_read_values(true);
    }

    /// Une requete de pattern : `nonce·4096 + op·256 + arg`.
    pub(crate) fn fxc_seq_request(&mut self, op: u32, arg: u32) {
        let Some((t, fx)) = self.fxc_js(SEQ) else {
            return;
        };
        let req = cp_fxc::slots::seq::REQ;
        let cur = self.r.xc_get_raw(t, fx, req).0 as u64;
        let nonce = ((cur / 4096 + 1) % 1024).max(1);
        let v = nonce * 4096 + op as u64 * 256 + (arg as u64 & 255);
        self.r.xc_set_raw(t, fx, req, v as f64);
    }

    /// Une requete de des : `nonce·512 + masque des voies`.
    fn fxc_seq_roll(&mut self, mask: u32) {
        let Some((t, fx)) = self.fxc_js(SEQ) else {
            return;
        };
        let cur = self.r.xc_get_raw(t, fx, 19).0 as u64;
        let nonce = ((cur / 512 + 1) % 1024).max(1);
        self.r
            .xc_set_raw(t, fx, 19, (nonce * 512 + (mask as u64 & 511)) as f64);
        self.fxc_count("seq_roll");
    }

    // -----------------------------------------------------------------------
    // Le granulaire, le fondu
    // -----------------------------------------------------------------------

    fn fxc_init_grains(&mut self) {
        let keys: Vec<String> = self.fxc.t.tracked().map(|(k, _)| k.clone()).collect();
        let pad = self.fxc.t.pad.clone();
        self.fxc.t.grains = cp_fxc::pad::init_grains(pad.grid, &keys, &pad, &mut self.fxc.rng);
    }

    fn fxc_capture_morph(&self) -> BTreeMap<String, f64> {
        self.fxc
            .t
            .tracked()
            .map(|(k, p)| (k.clone(), p.base))
            .collect()
    }

    fn fxc_apply_morph(&mut self, v: f64) {
        let (Some(a), Some(b)) = (self.fxc.t.morph_a.clone(), self.fxc.t.morph_b.clone()) else {
            return;
        };
        for (k, va) in a {
            if let Some(vb) = b.get(&k) {
                self.fxc_set_base(&k, va * (1.0 - v) + vb * v);
            }
        }
    }

    // -----------------------------------------------------------------------
    // Les presets et les snapshots
    // -----------------------------------------------------------------------

    fn fxc_preset_path(&self, name: &str) -> Option<std::path::PathBuf> {
        crate::fxc_sync::preset_dir(&self.r).map(|d| d.join(file_name(name)))
    }

    /// Le preset de l'utilisateur, relu de son fichier.
    fn fxc_user_preset(&self, name: &str) -> Option<Preset> {
        self.fxc_preset_path(name)
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|b| cp_fxc::preset::decode(&String::from_utf8_lossy(&b)))
    }

    /// Un preset par son nom, et s'il est d'usine : celui de l'utilisateur
    /// d'abord.
    fn fxc_preset_named(&self, name: &str) -> Option<(Preset, bool)> {
        let own = self.fxc_user_preset(name).map(|p| (p, false));
        own.or_else(|| {
            let p = cp_fxc::preset::decode(cp_fxc::factory::text(name)?)?;
            Some((p, true))
        })
    }

    pub(crate) fn fxc_read_preset(&mut self) {
        let name = self.fxc.t.preset.clone();
        self.fxc.preset = if name.is_empty() {
            None
        } else {
            self.fxc_preset_named(&name).map(|p| p.0)
        };
    }

    /// Ce que la piste fait entendre, en preset : sa chaine telle que REAPER
    /// la range (chaque effet, son etat entier, les donnees des JSFX -- les
    /// patterns du sequenceur --, l'ordre, les liens), l'etat de FX
    /// Constellation et les cles de la piste. Le rappel rend le meme son.
    pub(crate) fn fxc_capture(&self) -> Option<Preset> {
        let t = self.fxc_t()?;
        let r = self.r;
        let chunk = r.xc_chunk(t)?;
        let exts = PRESET_KEYS
            .iter()
            .filter_map(|&k| {
                let v = match k {
                    cp_fxc::mods::TRACK_KEY => Some(self.mods_for_preset(t)),
                    k => r.xc_track_ext(t, k),
                };
                v.filter(|v| !v.is_empty()).map(|v| (k.to_string(), v))
            })
            .collect();
        Some(Preset {
            pad: self.fxc.t.pad.clone(),
            macros: self.fxc.macros,
            macro_names: self.fxc.t.macro_names.clone(),
            chain: Some(cp_fxc::chain::chain_lines(&chunk)),
            state: Some(cp_fxc::store::encode(&self.fxc.t)),
            exts,
            ..Preset::default()
        })
    }

    /// Pose un preset exact sur une piste : sa chaine a la place de la
    /// sienne (les effets prennent des identifiants neufs, recales dans
    /// l'etat et les cles), ses cles, son etat. La piste n'est pas relue ici
    /// (`fxc_arrive` le fait, comme a l'ouverture d'un projet).
    ///
    /// `keep_seq` (un son d'usine, qui n'en a pas) : le sequenceur de la piste
    /// reste, ses patterns et ses accords avec lui ; un sequenceur range aussi.
    fn fxc_put_preset(&mut self, t: Tk, p: &Preset, name: &str, keep_seq: bool) -> bool {
        let r = self.r;
        let Some(chunk) = r.xc_chunk(t) else {
            return false;
        };
        let mut inner = p.chain.clone().unwrap_or_default();
        let n = cp_fxc::chain::fx_ids(&inner).len();
        let fresh: Option<Vec<String>> = (0..n).map(|_| r.xc_new_guid()).collect();
        let map = match fresh {
            Some(v) => {
                let mut it = v.into_iter();
                cp_fxc::chain::renew_ids(&mut inner, || it.next().unwrap_or_default())
            }
            None => Vec::new(),
        };
        if keep_seq {
            let here = cp_fxc::chain::chain_lines(&chunk);
            if let Some(s) = cp_fxc::chain::effect(&here, SEQ_FILE) {
                inner = cp_fxc::chain::put_first(&inner, &s);
            }
        }
        let t0 = std::time::Instant::now();
        let role = self.chords_role(t);
        // Le texte de la piste, lu avant le fondu, porte son volume.
        let vol = crate::fxc_soft::fade_out(&r, t);
        let ok = r.xc_set_chunk(t, &cp_fxc::chain::with_chain(&chunk, &inner));
        if let Some(v) = vol {
            r.xc_set_track_value(t, "D_VOL", v);
        }
        if !ok {
            return false;
        }
        self.chords_keep_role(t, role);
        for k in PRESET_KEYS {
            if keep_seq && k == cp_fxc::slots::seq::PARK {
                continue;
            }
            let v = p
                .exts
                .get(k)
                .map(|v| cp_fxc::chain::remap(v, &map))
                .unwrap_or_default();
            r.xc_set_track_ext(t, k, &v);
        }
        // Les slots de la chaine d'avant ne sont plus des copies de globaux.
        r.xc_set_track_ext(t, cp_fxc::mods::MAP_KEY, "");
        let guid = r.xc_guid(t).unwrap_or_default();
        let mut st = p
            .state
            .as_deref()
            .map(|s| cp_fxc::chain::remap(s, &map))
            .and_then(|s| cp_fxc::store::decode(&s))
            .unwrap_or_default();
        st.preset = name.to_string();
        self.fxc_write_state(t, &guid, &cp_fxc::store::encode(&st));
        self.fxc.unsaved.remove(&guid);
        self.host.info(&format!(
            "FX Constellation : preset « {name} » pose ({} effets, {} lignes) en {} ms",
            n,
            inner.len(),
            t0.elapsed().as_millis()
        ));
        true
    }

    /// La post-insertion : des effets que le navigateur vient de poser sur
    /// la piste `track` recoivent des parametres suivis (tous, les continus,
    /// ou N au hasard -- jamais un parametre cache ni ceux que REAPER ajoute),
    /// puis, selon les reglages, un axe, une portee, une base, une inversion
    /// tires comme ROLL les tire. La piste montree change en place ; une
    /// autre garde le resultat dans son etat (ses liens se posent quand FX
    /// Constellation y vient).
    pub(crate) fn fxc_post_insert(
        &mut self,
        track: &str,
        fx_guids: &[String],
        post: &cp_fxlist::PostInsert,
    ) {
        use cp_fxlist::PostParams;
        let r = self.r;
        let Some(t) = r.xc_track(track) else { return };
        let here = self.fxc_t() == Some(t) && self.fxc.guid == track;
        if here {
            self.fxc_scan_chain();
        }
        // Les effets poses, par place (jamais un effet du coeur).
        let places: Vec<(usize, String)> = (0..r.xc_fx_count(t))
            .filter_map(|i| {
                let g = r.xc_fx_guid(t, i)?;
                (fx_guids.contains(&g) && fx_kind_at(&r, t, i) == FxKind::User).then_some((i, g))
            })
            .collect();
        if places.is_empty() {
            return;
        }
        if post.bypass {
            for (i, _) in &places {
                r.xc_fx_set_enabled(t, *i, false);
            }
        }
        if post.params == PostParams::None {
            return;
        }
        // Les candidats : (cle, continu).
        let words = self.fxc.hide_words.clone();
        let mut cands: Vec<(String, bool)> = Vec::new();
        for (i, g) in &places {
            let n = r.xc_param_count(t, *i);
            let tail = n.saturating_sub(3);
            let house = cp_fxc::house::Kind::of_name(&r.xc_fx_name(t, *i)).is_some();
            for k in 0..n {
                let nm = r.xc_param_name(t, *i, k);
                if k >= tail && matches!(nm.as_str(), "Bypass" | "Wet" | "Delta") {
                    continue;
                }
                if nm.to_lowercase().contains("(meter)")
                    || (house && cp_fxc::key::is_key(&nm))
                    || words.iter().any(|w| nm.contains(w.as_str()))
                {
                    continue;
                }
                let steps = r.xc_step_count(t, *i, k);
                cands.push((pkey(g, k), steps == 0 || steps > 10));
            }
        }
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(7, |d| d.as_nanos() as u64);
        let mut rng = roll::Rng::new(seed);
        let mut pool: Vec<String> = match post.params {
            PostParams::None => Vec::new(),
            PostParams::All => cands.iter().map(|c| c.0.clone()).collect(),
            PostParams::Continuous => cands.iter().filter(|c| c.1).map(|c| c.0.clone()).collect(),
            PostParams::Random(n) => {
                let mut v: Vec<String> = cands.iter().map(|c| c.0.clone()).collect();
                rng.shuffle(&mut v);
                v.truncate(n as usize);
                v
            }
        };
        pool.sort();
        let settings = (*self.fxc.roll).clone();
        // De la modulation : une part des parametres suivis recevra une
        // forme de la piste, tiree au hasard (comme l'axe MO de ROLL).
        // Seulement sur la piste suivie ; le JSFX des formes s'y pose d'abord
        // (avant de prendre le modele), et les slots que rien ne tient
        // recoivent une boucle tiree (sinon toutes se ressembleraient).
        let mut shapes_ok = false;
        if post.mods > 0.0 && here && !pool.is_empty() && self.fxc_ensure_shapes().is_some() {
            let map = self.mods_map(t);
            self.own_load();
            for i in 1..=settings.lfo_slots.clamp(1, 8) as u8 {
                let code = cp_fxc::slots::shapes::code(i as usize);
                if !self.fxc.own.has(code) && map.id_of(i).is_none() {
                    let rr = roll::roll_slot(&settings, &mut rng);
                    self.fxc_roll_shape(i, &rr);
                }
            }
            shapes_ok = true;
        }
        let index_of = |g: &str| places.iter().find(|p| p.1 == g).map(|p| p.0);
        let mut model = if here {
            std::mem::take(&mut self.fxc.t)
        } else {
            self.fxc_stored_at(t, track)
                .and_then(|s| cp_fxc::store::decode(&s))
                .unwrap_or_default()
        };
        for k in &pool {
            let Some((g, pi)) = split_pkey(k) else {
                continue;
            };
            let Some(i) = index_of(g) else { continue };
            let p = model.param_mut(k);
            p.sel = true;
            // L'ancre : la valeur ou l'effet arrive (le son ne saute pas).
            p.base = r.xc_get(t, i, pi);
        }
        if post.xy {
            roll::xy(&mut model, &pool, settings.exclusive_xy, &mut rng);
        }
        if post.range {
            roll::ranges(&mut model, &pool, &settings, &mut rng);
        }
        if post.invert {
            roll::invert(&mut model, &pool, &mut rng);
        }
        if post.base {
            for (k, v) in roll::bases(&mut model, &pool, &settings, &mut rng) {
                if let Some((g, pi)) = split_pkey(&k) {
                    if let Some(i) = index_of(g) {
                        r.xc_set(t, i, pi, v);
                    }
                }
            }
        }
        let mut modulated = 0;
        if shapes_ok {
            let mut s = settings.clone();
            s.mod_prob = post.mods;
            roll::mods(&mut model, &pool, &s, &mut rng);
            modulated = pool
                .iter()
                .filter(|k| model.params.get(*k).is_some_and(|p| !p.srcs.is_empty()))
                .count();
        }
        let n = pool.len();
        if here {
            self.fxc.t = model;
            self.fxc_count("post_insert");
            self.fxc_changed();
            self.fxc_say(if modulated > 0 {
                format!("{n} parameter(s) tracked on the new FX, {modulated} modulated")
            } else {
                format!("{n} parameter(s) tracked on the new FX")
            });
        } else {
            self.fxc_write_state(t, track, &cp_fxc::store::encode(&model));
            self.host.info(&format!(
                "FX Constellation : post-insertion, {n} parametre(s) suivi(s) sur une autre piste"
            ));
        }
    }

    /// Toute la constellation (chaine, etat) sur une piste neuve, choisie ;
    /// la piste d'origine est videe. Pour la maitre surtout : elle est suivie
    /// des qu'on clique sa tranche seule.
    fn fxc_move_to_new_track(&mut self) {
        let Some(src) = self.fxc_t() else { return };
        let Some(p) = self.fxc_capture() else {
            self.fxc_say("The track could not be read");
            return;
        };
        let r = self.r;
        let src_guid = self.fxc.guid.clone();
        // Un instrument du systeme (le Sound Gen, CP Source) : la piste neuve
        // ecoute le MIDI.
        let instrument = self.fxc.chain.find(FxKind::SoundGen).is_some()
            || self.fxc.chain.find(FxKind::Source).is_some();
        let name = if self.fxc.t.preset.is_empty() {
            "WorkStation".to_string()
        } else {
            self.fxc.t.preset.clone()
        };
        r.xc_undo_begin();
        self.fxc.dirty_at = None;
        let after = (src_guid != "MASTER").then_some(src_guid.as_str());
        let Some(dst_guid) = r.fx_new_track(&name, after, instrument) else {
            r.xc_undo_end("Move FX Constellation to a new track");
            self.fxc_say("No new track");
            return;
        };
        let Some(dst) = r.xc_track(&dst_guid) else {
            r.xc_undo_end("Move FX Constellation to a new track");
            return;
        };
        let preset = self.fxc.t.preset.clone();
        if !self.fxc_put_preset(dst, &p, &preset, false) {
            r.xc_undo_end("Move FX Constellation to a new track");
            self.fxc_say("REAPER refused the chain");
            return;
        }
        // La meme musique, le meme projet : ses copies des globaux le restent.
        const SHAPES: [&str; 2] = [cp_fxc::mods::TRACK_KEY, cp_fxc::mods::MAP_KEY];
        for k in SHAPES {
            let v = r.xc_track_ext(src, k).unwrap_or_default();
            r.xc_set_track_ext(dst, k, &v);
        }
        // La piste d'origine se vide : ses effets, son etat, ses cles.
        for i in (0..r.xc_fx_count(src)).rev() {
            r.xc_fx_delete(src, i);
        }
        for k in PRESET_KEYS.iter().chain(&SHAPES).chain([&crate::fxc::PROJ]) {
            r.xc_set_track_ext(src, k, "");
        }
        if r.xc_proj_ext(crate::fxc::PROJ, &src_guid).is_some() {
            r.xc_set_proj_ext(crate::fxc::PROJ, &src_guid, "");
        }
        self.fxc.unsaved.remove(&src_guid);
        self.fxc.last_saved.clear();
        self.fxc.locked = false;
        self.fxc_arrive(Some(dst), dst_guid);
        r.xc_undo_end("Move FX Constellation to a new track");
        self.fxc_count("move_track");
        self.fxc_say(format!("Moved to the new track '{name}'"));
    }

    pub(crate) fn fxc_save_preset(&mut self, name: &str) {
        let Some(mut p) = self.fxc_capture() else {
            return;
        };
        // Une capture ne dit rien des snapshots : ceux du preset restent.
        if let Some(old) = self.fxc_user_preset(name) {
            p.snapshots = old.snapshots;
        }
        let Some(path) = self.fxc_preset_path(name) else {
            return;
        };
        if let Some(d) = path.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        match std::fs::write(&path, cp_fxc::preset::encode(&p)) {
            Ok(()) => {
                self.fxc.t.preset = name.to_string();
                self.fxc.preset = Some(p);
                self.fxc.preset_modified = false;
                self.fxc_count("preset_save");
                self.fxc_say(format!("Preset '{name}' saved"));
                self.fxc_changed();
            }
            Err(e) => self.fxc_say(format!("Preset not saved: {e}")),
        }
    }

    /// Rappelle un preset : la chaine telle qu'elle etait (version 2), puis
    /// la piste relue comme a l'ouverture d'un projet.
    pub(crate) fn fxc_load_preset(&mut self, name: &str) {
        let Some((p, factory)) = self.fxc_preset_named(name) else {
            self.fxc_say(format!("Preset '{name}' not found"));
            return;
        };
        if p.chain.is_none() {
            self.fxc_load_preset_v1(name, p);
            return;
        }
        let Some(t) = self.fxc_t() else { return };
        let r = self.r;
        r.xc_undo_begin();
        // L'ancien modele ne s'ecrit plus par-dessus le preset.
        self.fxc.dirty_at = None;
        let ok = self.fxc_put_preset(t, &p, name, factory);
        let guid = self.fxc.guid.clone();
        self.fxc.last_saved.clear();
        self.fxc_arrive(Some(t), guid);
        // Un preset qui rend un Sound Gen : converti dans le meme pas
        // d'annulation (les enveloppes que lisent le preset et ses
        // snapshots deviennent des formes).
        if self.fxc.sg_convert {
            self.fxc.sg_convert = false;
            let also = self.fxc_preset_sources();
            self.fxc_convert_sg(false, &also);
        }
        // Tout se pose dans ce pas (les formes d'un vieux preset, reprises de
        // leur JSFX, les liens, la table de CP Source et ses profondeurs) :
        // ecrit au battement suivant, REAPER en ferait un pas de plus, et un
        // premier Ctrl+Z ne rendrait rien ; et une piste sans ses formes
        // jouait un instant sans modulation.
        self.mods_tick();
        self.fxc_sync_tick(false);
        r.xc_undo_end(&format!("Load FX Constellation preset: {name}"));
        self.fxc_count("preset_load");
        if ok {
            self.fxc_say(format!("Preset '{name}'"));
        } else {
            self.fxc_say(format!("Preset '{name}': REAPER refused the chain"));
        }
    }

    /// Un preset de version 1 : la chaine de ROLL refaite, chaque effet par
    /// son nom d'origine et son etat entier, le pad, les macros, le mapping.
    fn fxc_load_preset_v1(&mut self, name: &str, p: Preset) {
        let Some(t) = self.fxc_t() else { return };
        let r = self.r;
        r.xc_undo_begin();
        let mute = r.xc_track_value(t, "B_MUTE");
        let vol = crate::fxc_soft::fade_out(&r, t);
        r.xc_set_track_value(t, "B_MUTE", 1.0);
        // Les effets de l'utilisateur partent (les internes restent).
        let snap = self.fxc_snapshot_links(t);
        for i in (0..r.xc_fx_count(t)).rev() {
            if fx_kind_at(&r, t, i) == FxKind::User {
                r.xc_fx_delete(t, i);
            }
        }
        self.fxc_repair_links(t, &snap);
        let mut missing = Vec::new();
        let mut model: BTreeMap<String, PState> = BTreeMap::new();
        let mut detached = Vec::new();
        for f in &p.fx {
            let at = r.xc_fx_count(t);
            let idx = self
                .fxc_quiet_add(t, &f.ident, Some(at))
                .or_else(|| self.fxc_quiet_add(t, &f.name, Some(at)));
            let Some(i) = idx else {
                missing.push(f.name.clone());
                continue;
            };
            if !f.renamed.is_empty() {
                r.xc_set_cfg(t, i, "renamed_name", &f.renamed);
            }
            r.xc_fx_set_enabled(t, i, f.enabled);
            let mut stated = false;
            if let Some((k, d)) = &f.chunk {
                stated = r.xc_set_cfg(t, i, k, d);
            }
            // Un preset d'avant la cle : nos effets ont gagne ses curseurs.
            let (had, has) = (f.raw.len(), r.xc_param_count(t, i));
            let ours = cp_fxc::house::Kind::of_name(&r.xc_fx_name(t, i));
            let same = had == has || (ours.is_some() && cp_fxc::key::grown(had, has));
            if !stated && same {
                for (k, v) in f.raw.iter().enumerate() {
                    r.xc_set(t, i, cp_fxc::key::moved(k, had, has), *v);
                }
            }
            let g = r.xc_fx_guid(t, i).unwrap_or_default();
            if f.detached {
                detached.push(g.clone());
            }
            for (k, (_, ps)) in &f.params {
                model.insert(pkey(&g, *k), ps.clone());
            }
        }
        detached.sort();
        r.xc_set_track_ext(t, keys::DETACHED, &detached.join(" "));
        self.fxc_scan_chain();
        // Le Sound Gen d'un preset v1 : pose avec ses reglages le temps de
        // passer par la conversion (CP Source, les formes des enveloppes que
        // le preset lit), dans le meme pas d'annulation.
        let mut env_codes = None;
        if let Some((on, vals)) = &p.sg {
            let fx = match self.fxc.chain.find(FxKind::SoundGen) {
                Some(fx) => Some(fx),
                None => {
                    let at = self.fxc_notes_at();
                    self.fxc_insert(sg::ADD, Some(at))
                }
            };
            if let Some(fx) = fx {
                for (k, v) in vals.iter().enumerate() {
                    if ![16, 31, 52, 55, 56, 57, 63, 68, 73].contains(&k) && k < 145 {
                        r.xc_set(t, fx, k, *v);
                    }
                }
                r.xc_fx_set_enabled(t, fx, *on);
                env_codes = self.fxc_convert_sg(false, &cp_fxc::preset::preset_sources(&p));
            }
        }
        if let Some(vals) = &p.seq {
            if self.fxc.chain.find(FxKind::Seq).is_none() {
                self.fxc_insert(cp_fxc::slots::seq::ADD, Some(0));
            }
            if let Some(fx) = self.fxc.chain.find(FxKind::Seq) {
                for (k, v) in vals.iter().enumerate() {
                    if !(12..=19).contains(&k) && !(218..=226).contains(&k) {
                        r.xc_set_raw(t, fx, k, *v);
                    }
                }
                r.xc_set_raw(t, fx, 1, 0.0);
            }
        }
        // La banque d'un preset de la version 1 : posee comme elle etait,
        // puis la piste migre vers ses formes (au meme son).
        if let Some(vals) = &p.bank {
            let fx = match self.fxc.chain.find(FxKind::Bank) {
                Some(fx) => Some(fx),
                None => self.fxc_insert(bank::LFO_ADD, None),
            };
            if let Some(fx) = fx {
                for (k, v) in vals.iter().enumerate() {
                    if !(40..56).contains(&k) && k < 144 {
                        r.xc_set(t, fx, k, *v);
                    }
                }
                self.fxc.shape_migrate = true;
            }
        }
        r.xc_set_track_ext(t, keys::ROUTES, &p.routes);
        // Le pad, les macros, le mapping (les reglages internes aussi).
        self.fxc.t.params = model;
        self.fxc_internal_restore(&p.internal);
        self.fxc.t.pad = p.pad.clone();
        // Son modele, pose apres la conversion : ses liens sur ENV 1-4
        // lisent les formes qu'elle vient d'en faire.
        if let Some(c) = &env_codes {
            c.apply(&mut self.fxc.t);
        }
        self.fxc.pad_target = None;
        self.fxc.t.macro_names = p.macro_names.clone();
        self.fxc.t.preset = name.to_string();
        self.fxc.t.snapshot.clear();
        if let Some(b) = self.fxc.chain.find(FxKind::Bridge).or_else(|| {
            (self.fxc.t.tracked_count() > 0)
                .then(|| self.fxc_ensure_bridge())
                .flatten()
        }) {
            for (n, v) in p.macros.iter().enumerate() {
                r.xc_set_raw(t, b, bridge::MACRO_IN + n, *v);
            }
            r.xc_set_raw(t, b, bridge::X_POS, p.pad.x);
            r.xc_set_raw(t, b, bridge::Y_POS, p.pad.y);
        }
        if let Some(v) = vol {
            r.xc_set_track_value(t, "D_VOL", v);
        }
        r.xc_set_track_value(t, "B_MUTE", mute);
        self.fxc.preset = Some(p);
        self.fxc.preset_modified = false;
        self.fxc.eng_cache.clear();
        self.fxc_scan_chain();
        self.fxc_count("preset_load");
        self.fxc_apply();
        if self.fxc_restructure() {
            self.fxc_apply();
        }
        self.fxc_save_now();
        r.xc_undo_end(&format!("Load FX Constellation preset: {name}"));
        if missing.is_empty() {
            self.fxc_say(format!("Preset '{name}'"));
        } else {
            self.fxc_say(format!(
                "Preset '{name}': not installed here -- {}",
                missing.join(", ")
            ));
        }
        self.fxc_changed();
    }

    /// Le nom d'un effet de l'utilisateur dans un snapshot : son nom, et
    /// « #2 », « #3 »... pour les instances suivantes du meme effet.
    fn fxc_fx_labels(&self) -> Vec<Option<String>> {
        let mut seen: BTreeMap<String, usize> = BTreeMap::new();
        self.fxc
            .chain
            .fx
            .iter()
            .map(|f| {
                if f.kind != Some(FxKind::User) {
                    return None;
                }
                let n = seen.entry(f.name.clone()).or_insert(0);
                *n += 1;
                Some(if *n == 1 {
                    f.name.clone()
                } else {
                    format!("{}#{}", f.name, n)
                })
            })
            .collect()
    }

    fn fxc_capture_snapshot(&mut self, name: &str) {
        let Some(t) = self.fxc_t() else { return };
        let mut s = Snapshot {
            pad: self.fxc.t.pad.clone(),
            macros: self.fxc.macros,
            macro_names: self.fxc.t.macro_names.clone(),
            ..Snapshot::default()
        };
        let labels = self.fxc_fx_labels();
        for (i, f) in self.fxc.chain.fx.iter().enumerate() {
            let Some(label) = labels.get(i).cloned().flatten() else {
                continue;
            };
            s.fx.push((label.clone(), !self.r.xc_fx_enabled(t, i)));
            let names = self.fxc.names.get(&(f.guid.clone(), f.nparams));
            for k in 0..f.nparams {
                if let Some(ps) = self.fxc.t.params.get(&pkey(&f.guid, k)) {
                    if ps.sel || !ps.srcs.is_empty() {
                        let nm = names
                            .and_then(|n| n.get(k))
                            .map_or(String::new(), |n| n.0.clone());
                        s.params.insert(format!("{label}||{nm}"), ps.clone());
                    }
                }
            }
        }
        // Les formes de la piste (les siennes et les copies des globaux) :
        // leurs points et leurs reglages.
        for m in &self.fxc.mods_rows {
            if let (Some(code), Some(sh)) = (m.slot, m.shape.as_ref()) {
                s.shapes.insert(code, cp_fxc::mods::shape_line(sh));
            }
        }
        let _ = t;
        s.internal = self.fxc_internal_capture();
        let name = name.to_string();
        if let Some(p) = self.fxc.preset.as_mut() {
            p.snapshots.insert(name.clone(), s);
            let pr = p.clone();
            if let Some(path) = self.fxc_preset_path(&self.fxc.t.preset.clone()) {
                let _ = std::fs::write(path, cp_fxc::preset::encode(&pr));
            }
            self.fxc.t.snapshot = name.clone();
            self.fxc_count("snap_save");
            self.fxc_say(format!("Snapshot '{name}' captured"));
            self.fxc_changed();
        }
    }

    /// Un snapshot ne touche que les effets qu'il connait.
    fn fxc_recall_snapshot(&mut self, name: &str) {
        let Some(mut s) = self
            .fxc
            .preset
            .as_ref()
            .and_then(|p| p.snapshots.get(name))
            .cloned()
        else {
            return;
        };
        let Some(t) = self.fxc_t() else { return };
        // Un snapshot d'avant les formes : ses numeros (LFO 1..8, ENV
        // 201..204) se recalent par la table de la piste migree.
        self.fxc_snapshot_to_shapes(t, &mut s);
        let r = self.r;
        let known: Vec<String> = s.fx.iter().map(|f| f.0.clone()).collect();
        let labels = self.fxc_fx_labels();
        let source = self
            .fxc
            .chain
            .find(FxKind::Source)
            .and_then(|i| self.fxc.chain.fx.get(i))
            .cloned();
        let mut missing = Vec::new();
        let mut set = Vec::new();
        for (n, by) in &s.fx {
            match labels.iter().position(|l| l.as_deref() == Some(n.as_str())) {
                Some(i) => set.push((i, !by)),
                // Un snapshot d'avant rangeait CP Source avec les effets de
                // l'utilisateur : elle n'y manque pas (ses liens reviennent
                // plus bas ; son contournement, comme celui du Sound Gen,
                // n'est plus celui d'un snapshot).
                None if source.is_some() && cp_fxc::slots::is_source(n) => {}
                None => missing.push(n.clone()),
            }
        }
        crate::fxc_soft::switch(&r, t, &set);
        for (fi, f) in self.fxc.chain.fx.clone().iter().enumerate() {
            let Some(label) = labels.get(fi).cloned().flatten() else {
                continue;
            };
            if !known.contains(&label) {
                continue;
            }
            let names = self.fxc.names.get(&(f.guid.clone(), f.nparams)).cloned();
            for k in 0..f.nparams {
                let nm = names
                    .as_ref()
                    .and_then(|n| n.get(k))
                    .map_or(String::new(), |n| n.0.clone());
                let key = pkey(&f.guid, k);
                match s.params.get(&format!("{label}||{nm}")) {
                    Some(ps) => {
                        self.fxc.t.params.insert(key.clone(), ps.clone());
                        if ps.srcs.is_empty() && !ps.sel {
                            continue;
                        }
                    }
                    None => {
                        if let Some(p) = self.fxc.t.params.get_mut(&key) {
                            p.sel = false;
                            p.srcs.clear();
                        }
                    }
                }
            }
        }
        self.fxc.t.pad = s.pad.clone();
        self.fxc.pad_target = None;
        self.fxc.t.macro_names = s.macro_names.clone();
        self.fxc_internal_restore(&s.internal);
        // Un snapshot d'avant : les reglages menes de CP Source, par leur
        // nom.
        if let Some(f) = &source {
            let names: Vec<String> = self
                .fxc
                .names
                .get(&(f.guid.clone(), f.nparams))
                .map(|v| v.iter().map(|n| n.0.clone()).collect())
                .unwrap_or_default();
            for (i, ps) in cp_fxc::preset::legacy_source(&s, &names) {
                self.fxc.t.params.insert(pkey(&f.guid, i), ps);
            }
        }
        if let Some(b) = self.fxc.chain.find(FxKind::Bridge) {
            for (n, v) in s.macros.iter().enumerate() {
                r.xc_set_raw(t, b, bridge::MACRO_IN + n, *v);
            }
            r.xc_set_raw(t, b, bridge::X_POS, s.pad.x);
            r.xc_set_raw(t, b, bridge::Y_POS, s.pad.y);
        }
        if let (Some(vals), Some(fx)) = (&s.bank, self.fxc.chain.find(FxKind::Bank)) {
            for (k, v) in vals.iter().enumerate() {
                if !(40..56).contains(&k) && k < 144 {
                    r.xc_set(t, fx, k, *v);
                }
            }
        }
        // Les formes du snapshot : celles que la piste tient reprennent
        // leurs points et leurs reglages.
        self.fxc_snapshot_shapes(t, &s.shapes);
        self.fxc.t.snapshot = name.to_string();
        self.fxc.eng_cache.clear();
        self.fxc_count("snap_load");
        if !missing.is_empty() {
            self.fxc_say(format!(
                "Snapshot '{name}': missing -- {}",
                missing.join(", ")
            ));
        }
        self.fxc_changed();
    }

    /// La liste des presets ([`cp_ui::pop::Pop::bank`]) : les siens, puis
    /// ceux d'usine par categorie ; ses gestes en boutons.
    fn fxc_preset_menu(&mut self, x: f32, y: f32) {
        let (list, users) = presets(&self.r);
        let cur = self.fxc.t.preset.clone();
        // Une piste sans WorkStation : charger, rien d'autre. Un son d'usine
        // ne se renomme ni ne se supprime.
        let own = list[..users].contains(&cur);
        let acts = if self.fxc_blank() {
            Vec::new()
        } else {
            [
                (2, "Save", true, true),
                (3, "Save as…", true, true),
                (1, "Init…", true, false),
                (6, "To a new track", true, false),
                (4, "Rename…", own, false),
                (5, "Delete…", own, false),
            ]
            .map(|(id, text, on, head)| BankAct {
                id,
                text: text.into(),
                on,
                head,
            })
            .to_vec()
        };
        let cats = std::iter::once("Mine")
            .chain(cp_fxc::factory::CATS)
            .map(String::from)
            .collect();
        let item = |(i, n): (usize, &String)| BankItem {
            name: n.clone(),
            cat: match i < users {
                true => 0,
                false => cp_fxc::factory::cat(n).map_or(0, |c| c + 1),
            },
        };
        let d = BankData {
            cats,
            items: list.iter().enumerate().map(item).collect(),
            cur: list.iter().position(|n| *n == cur),
            acts,
            cat: self.fxc.bank_cat,
        };
        match self.fxc_bank(x, y, d) {
            1 => self.fxc_init(),
            6 => self.fxc_move_to_new_track(),
            2 => {
                let n = if cur.is_empty() {
                    self.fxc_ask("Save the FX Constellation preset", "Name", "")
                } else {
                    Some(cur)
                };
                if let Some(n) = n {
                    self.fxc_save_preset(&n);
                }
            }
            3 => {
                if let Some(n) = self.fxc_ask("Save the preset as", "Name", &cur) {
                    self.fxc_save_preset(&n);
                }
            }
            4 => {
                if let Some(n) = self.fxc_ask("Rename the preset", "Name", &cur) {
                    if let (Some(a), Some(b)) =
                        (self.fxc_preset_path(&cur), self.fxc_preset_path(&n))
                    {
                        if std::fs::rename(a, b).is_ok() {
                            self.fxc.t.preset = n;
                            self.fxc_changed();
                        }
                    }
                }
            }
            5 if self.fxc_confirm(&format!("Delete the preset '{cur}'?"), "Delete", true) => {
                if let Some(a) = self.fxc_preset_path(&cur) {
                    let _ = std::fs::remove_file(a);
                }
                self.fxc.t.preset.clear();
                self.fxc.preset = None;
                self.fxc_changed();
            }
            _ => {}
        }
    }

    fn fxc_snap_menu(&mut self, x: f32, y: f32) {
        let Some(p) = self.fxc.preset.clone() else {
            let e = vec![
                MenuEntry::off("A snapshot lives inside a preset"),
                MenuEntry::item(1, "Save a new preset…"),
            ];
            if self.fxc_popup(x, y, &e) == 1 {
                if let Some(n) = self.fxc_ask("Save the FX Constellation preset", "Name", "") {
                    self.fxc_save_preset(&n);
                }
            }
            return;
        };
        let cur = self.fxc.t.snapshot.clone();
        let next = next_snapshot_name(&p);
        let names: Vec<String> = p.snapshots.keys().cloned().collect();
        let mut e = vec![
            MenuEntry::off(format!("Snapshots of {}", self.fxc.t.preset)),
            MenuEntry::item(1, format!("Capture as '{next}'")),
            MenuEntry::item(2, "Capture as…"),
            MenuEntry::Item {
                id: 3,
                text: format!("Overwrite '{cur}'"),
                checked: false,
                enabled: !cur.is_empty(),
            },
            MenuEntry::Sep,
        ];
        for (i, n) in names.iter().enumerate() {
            e.push(MenuEntry::check(100 + i as u32, n.clone(), *n == cur));
        }
        e.push(MenuEntry::Sep);
        e.push(MenuEntry::Item {
            id: 4,
            text: format!("Delete '{cur}'"),
            checked: false,
            enabled: !cur.is_empty(),
        });
        e.push(MenuEntry::Sep);
        e.push(MenuEntry::item(5, "Set A = now"));
        e.push(MenuEntry::item(6, "Set B = now"));
        e.push(MenuEntry::item(7, "Clear A / B"));
        match self.fxc_popup(x, y, &e) {
            1 => self.fxc_capture_snapshot(&next),
            2 => {
                if let Some(n) = self.fxc_ask("Capture a snapshot", "Name", &next) {
                    self.fxc_capture_snapshot(&n);
                }
            }
            3 => self.fxc_capture_snapshot(&cur),
            4 => {
                if let Some(pr) = self.fxc.preset.as_mut() {
                    pr.snapshots.remove(&cur);
                    let pr = pr.clone();
                    if let Some(path) = self.fxc_preset_path(&self.fxc.t.preset.clone()) {
                        let _ = std::fs::write(path, cp_fxc::preset::encode(&pr));
                    }
                }
                self.fxc.t.snapshot.clear();
                self.fxc_changed();
            }
            5 => {
                self.fxc.t.morph_a = Some(self.fxc_capture_morph());
                self.fxc_changed();
            }
            6 => {
                self.fxc.t.morph_b = Some(self.fxc_capture_morph());
                self.fxc_changed();
            }
            7 => {
                self.fxc.t.morph_a = None;
                self.fxc.t.morph_b = None;
                self.fxc_changed();
            }
            i if i >= 100 => {
                if let Some(n) = names.get((i - 100) as usize).cloned() {
                    self.fxc_recall_snapshot(&n);
                }
            }
            _ => {}
        }
    }

    /// Les reglages des effets internes menes (CP Source, le Sound Gen, le
    /// sequenceur, la banque, les macros), par genre d'effet (les GUID
    /// changent d'une piste ou d'un rappel a l'autre).
    fn fxc_internal_capture(&self) -> BTreeMap<(String, usize), PState> {
        cp_fxc::preset::internal_capture(&self.fxc.t, &self.fxc_internals())
    }

    fn fxc_internal_restore(&mut self, int: &BTreeMap<(String, usize), PState>) {
        // La banque et le bridge se posent si un reglage les demande ; puis
        // ce que les effets internes portaient s'en va, et chaque reglage
        // retrouve son effet par son genre (jamais un autre effet).
        let wants = |kind: &str| int.keys().any(|(k, _)| k == kind);
        if wants("shapes") && self.fxc.chain.find(FxKind::Shapes).is_none() {
            self.fxc_ensure_shapes();
        }
        if wants("bridge") && self.fxc.chain.find(FxKind::Bridge).is_none() {
            self.fxc_ensure_bridge();
        }
        let fx = self.fxc_internals();
        // Un reglage du Sound Gen sur une piste convertie : sa base est la
        // valeur que sa cible a (CP Source), lue d'abord.
        let mut vals: BTreeMap<(&'static str, usize), f64> = BTreeMap::new();
        if let Some(t) = self.fxc_t() {
            use cp_fxc::convert::{Target, sg_param_target};
            for (_, i) in int.keys().filter(|(k, _)| k == "sg") {
                let (kind, fk, j) = match sg_param_target(*i) {
                    Target::Source(j) => ("source", FxKind::Source, j),
                    Target::Drop => continue,
                };
                if let Some(f) = self.fxc.chain.find(fk) {
                    vals.insert((kind, j), self.r.xc_get(t, f, j));
                }
            }
        }
        let base = |kind: &str, j: usize| {
            vals.iter()
                .find(|((k, i), _)| *k == kind && *i == j)
                .map(|(_, v)| *v)
        };
        cp_fxc::preset::internal_restore_with(&mut self.fxc.t, &fx, int, &base);
    }

    /// Les liens de la piste avant de deplacer des effets (par GUID).
    fn fxc_snapshot_for_move(&self, t: Tk) -> Vec<(String, usize, String)> {
        let r = self.r;
        let n = r.xc_fx_count(t);
        let guids: Vec<String> = (0..n)
            .map(|i| r.xc_fx_guid(t, i).unwrap_or_default())
            .collect();
        let mut out = Vec::new();
        for (i, g) in guids.iter().enumerate() {
            for p in 0..r.xc_param_count(t, i) {
                if r.xc_cfg(t, i, &format!("param.{p}.plink.active"))
                    .as_deref()
                    != Some("1")
                {
                    continue;
                }
                let e = parse(r.xc_cfg(t, i, &format!("param.{p}.plink.effect"))).unwrap_or(-1.0)
                    as i64;
                if e >= 0 && (e as usize) < n {
                    out.push((g.clone(), p, guids[e as usize].clone()));
                }
            }
        }
        out
    }

    fn fxc_repair_after_move(&self, t: Tk, snap: &[(String, usize, String)]) {
        let r = self.r;
        for (g, p, src) in snap {
            let (Some(i), Some(s)) = (r.xc_fx_index(t, g), r.xc_fx_index(t, src)) else {
                continue;
            };
            let key = format!("param.{p}.plink.effect");
            if parse(r.xc_cfg(t, i, &key)).map(|e| e as i64) != Some(s as i64) {
                r.xc_set_cfg(t, i, &key, &s.to_string());
            }
        }
    }
}

fn fx_kind_at(r: &cp_sys::reaper::Reaper, t: Tk, i: usize) -> FxKind {
    cp_fxc::slots::fx_kind(&r.xc_fx_name(t, i))
}

/// La position (0..1) que prend au double-clic un bouton d'un effet interne
/// ou de la fenetre (celle que `fxc_value` recoit d'un geste) : le defaut de
/// son curseur (le texte du JSFX, la table de CP Source), le reglage d'un pad
/// neuf, une profondeur nulle. Aucune : un parametre d'effet (`Ctl::Knob`,
/// `fxc_param_default`) ou un controle sans defaut.
pub(crate) fn knob_default(c: &Ctl) -> Option<f64> {
    use crate::fxc_sync::{JS_BRIDGE, JS_SEQ, own_slider};
    match c {
        Ctl::Js(panels::SRC, p) => cp_source::PARAMS.get(*p).map(|d| d.1),
        Ctl::Js(SEQ, p) => own_slider(JS_SEQ, *p)?.norm_default(),
        Ctl::Macro(n) => {
            let m = (*n as usize).checked_sub(1)?;
            own_slider(JS_BRIDGE, bridge::MACRO_IN + m)?.norm_default()
        }
        // AMOUNT, SMOOTH, RANDOM : ceux d'une forme neuve (RATE ou TIME
        // dependent de son mode : `shape_knob_reset`).
        Ctl::ShapeKnob(k @ 1..=3) => {
            use cp_fxc::slots::shapes::{Field, knob};
            let s = cp_shape::Shape::default();
            Some(match k {
                1 => knob(Field::Amount, s.amount),
                2 => knob(Field::Smooth, s.smooth),
                _ => knob(Field::Random, s.random),
            })
        }
        Ctl::PadField(f) => Some(cp_fxcview::pad_knob(*f, &Pad::default())),
        Ctl::AxisKnob(a) => {
            let d = Pad::default();
            Some(if *a == 0 { d.x } else { d.y })
        }
        // Une profondeur de lien sur un lien : zero, le milieu du curseur.
        Ctl::DmodDepth(..) => Some(0.5),
        _ => None,
    }
}

#[allow(dead_code)]
fn _unused(_: Track) {}

/// Une ligne de l'aide : « ce qu'on fait\tle geste » (le geste a droite,
/// discret) ; rien ne se choisit.
fn help_line(e: &MenuEntry) -> cp_ui::pop::Entry {
    match e {
        MenuEntry::Item {
            text,
            enabled: true,
            ..
        } => {
            let (t, h) = text.split_once('\t').unwrap_or((text.as_str(), ""));
            cp_ui::pop::Entry::item(0, t).hint(h)
        }
        MenuEntry::Item { text, .. } => cp_ui::pop::Entry::head(text.clone()),
        other => other.to_pop(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Les voies ouvertes (par sequenceur) et l'aimant passent un
    /// redemarrage ; « rien d'ouvert » se relit vide.
    #[test]
    fn the_open_lanes_and_the_snap_survive_a_restart() {
        let mut v = View::new();
        v.seq_snap = false;
        v.seq_focus = vec![("{A1-B2}".into(), 1), ("{C3-D4}".into(), 3)];
        let mut w = View::new();
        decode_view(&encode_view(&v), &mut w);
        assert!(!w.seq_snap);
        assert_eq!(w.seq_focus, v.seq_focus);
        let mut w = View::new();
        w.seq_focus = vec![("{X}".into(), 2)];
        decode_view(&encode_view(&View::new()), &mut w);
        assert!(w.seq_focus.is_empty() && w.seq_snap);
        // Une voie qui n'existe pas, un morceau sans GUID : ignores.
        decode_view("seqopen={A}:12,:3,{B}:x,{C}:4", &mut w);
        assert_eq!(w.seq_focus, vec![("{C}".to_string(), 4)]);
    }

    /// Une disposition d'avant CHORDS recoit son onglet juste apres le
    /// sequenceur, sans rien montrer d'autre ; fermee depuis, elle le reste.
    #[test]
    fn the_chords_tab_slips_into_an_older_layout() {
        let old = "layout0=row(0.7:tabs(source,seq,fx),0.3:tabs(mods)) tab=1 bigroot=3";
        let mut v = View::new();
        decode_view(old, &mut v);
        let l = &v.layouts[0];
        assert!(l.has("chords") && l.shows("source") && !l.shows("chords"));
        assert!(l.to_text().contains("seq,chords,fx"), "{}", l.to_text());
        let now = "layout0=row(0.7:tabs(source,seq,fx),0.3:tabs(mods)) chlen=2 chtake=2";
        decode_view(now, &mut v);
        assert!(!v.layouts[0].has("chords"));
        assert_eq!(v.play.len, 2);
        assert!(v.play.take.looped && !v.play.take.chords);
        // Aller et retour ; rien de choisi vaut les accords.
        let mut w = View::new();
        decode_view(&encode_view(&v), &mut w);
        assert_eq!((w.play.len, w.play.take), (2, v.play.take));
        decode_view("chtake=0", &mut w);
        assert!(w.play.take.chords);
    }

    /// Les reglages de ROLL (chaque caractere les siens) passent un
    /// redemarrage.
    #[test]
    fn roll_settings_survive_a_restart() {
        use cp_fxc::rollall::{Area, Mode, Sub};
        let mut r = RollSets::default();
        r.lock_touched = true;
        r.set_intensity(RollKind::Musical, 0.42);
        r.choose(RollKind::Apocalypse);
        r.set_area(Area::Mac, false);
        r.toggle_sub(Sub::Order);
        r.choose(RollKind::Design);
        (r.mode, r.count, r.fx_on, r.batch) = (Mode::Variation, 8, true, 6);
        let back = decode_roll(&encode_roll(&r));
        assert_eq!(back, r);
        assert_eq!(back.kind(), RollKind::Design);
        assert_eq!(back.set(RollKind::Musical).intensity, 0.42);
        assert!(!back.set(RollKind::Apocalypse).area_on(Area::Mac));
        // Un nombre qui n'est pas une case du popover : celui d'origine ; un
        // caractere qui manque aussi.
        let r = decode_roll("cur=apo|count=7 int=0.5");
        assert_eq!((r.kind(), r.count), (RollKind::Apocalypse, 0));
        assert_eq!(r.set(RollKind::Musical).intensity, 0.5);
        assert_eq!(*r, Settings::of(RollKind::Apocalypse));
        // Jamais lance : les trois, d'origine, Musical d'abord.
        assert_eq!(decode_roll("cur=mus"), RollSets::default());
    }

    /// Ses reglages d'avant les caracteres : rien de ce qu'il avait regle ne
    /// se perd, dans Musical si son mode l'etait, sinon dans Sound design.
    #[test]
    fn older_roll_settings_become_a_kind() {
        use cp_fxc::rollall::{Area, Mode};
        let old = "armed=11110001 min=2 max=5 by=0.2 mo=0.7 ex=0 rmin=0.1 rmax=0.6 int=0.45 bmin=0 bmax=1 lfo=3 lsh=1 lr=1 ls=1 lp=0 areas=14 subs=31 count=8";
        for (mode, kind, m) in [
            ("fresh", RollKind::Design, Mode::Fresh),
            ("mus", RollKind::Musical, Mode::Variation),
            ("var", RollKind::Design, Mode::Variation),
        ] {
            let r = decode_roll(&format!("{old} mode={mode} lt=1 bn=6 bk=0"));
            assert_eq!((r.kind(), r.mode), (kind, m), "{mode}");
            assert_eq!((r.intensity, r.mod_prob, r.count), (0.45, 0.7, 8));
            assert_eq!((r.random_min, r.random_max, r.batch), (2, 5, 6));
            assert_eq!((r.areas, r.subs, r.range_max), (14, 31, 0.6));
            assert!(r.lock_touched && !r.fx_on && !r.exclusive_xy && !r.batch_knobs);
            // Les autres, d'origine (ce qu'ils partagent, le sien).
            let other = match kind {
                RollKind::Musical => RollKind::Design,
                _ => RollKind::Musical,
            };
            assert_eq!(r.set(other).intensity, Settings::of(other).intensity);
            assert!(r.set(other).lock_touched);
            assert_eq!(decode_roll(&encode_roll(&r)), r);
        }
        let bare = decode_roll("armed=01111110 min=3 max=8 int=0.3");
        assert_eq!(*bare, Settings::default());
        assert!(bare.area_on(Area::Fx) && !bare.area_on(Area::Src));
    }

    /// PATCH, ses places tirees et ses parametres montres (par piste)
    /// passent un redemarrage.
    #[test]
    fn patch_and_its_places_survive_a_restart() {
        let mut v = View::new();
        v.set_patch(true);
        v.patch.track = "{T1}".into();
        v.patch.place("fx:{A-1}", 120.0, -40.0);
        v.patch.place("mod:3", 300.0, 20.0);
        v.patch.expose("{A-1}#12");
        v.patch.track = "{T2}".into();
        v.patch.place("src", 10.0, 232.0);
        let mut w = View::new();
        decode_view(&encode_view(&v), &mut w);
        assert!(w.patch_on());
        assert_eq!(w.patch.pos, v.patch.pos);
        assert_eq!(w.patch.exposed, v.patch.exposed);
        // PANELS, rien de tire : se relit vide.
        let mut w = View::new();
        w.set_patch(true);
        decode_view(&encode_view(&View::new()), &mut w);
        assert!(!w.patch_on() && w.patch.pos.is_empty() && w.patch.exposed.is_empty());
    }
}
