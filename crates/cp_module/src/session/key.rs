//! L'ecoute d'une autre piste (le sidechain), dans REAPER : reconnaitre ce
//! qui ecoute, brancher, debrancher, regler.
//!
//! LE BRANCHEMENT. Un envoi de la source (1/2, sans MIDI, avant son fader)
//! vers une paire libre de la piste qui ecoute ; les entrees 3 et 4 de
//! l'effet sur cette paire ; et ce que la piste donne a son dossier s'arrete
//! avant ([`route::key_plan`]). Puis, selon l'effet :
//!
//! - un des notres : ses curseurs de cle ([`cp_fxc::key`]) ;
//! - un tiers a quatre entrees : rien de plus, le reste se regle chez lui ;
//! - un tiers a deux entrees : un de ses reglages suit l'audio de la paire
//!   (la modulation de REAPER, `param.N.acs.*`).
//!
//! RIEN N'EST GARDE A PART : tout se lit dans le projet a chaque passe des
//! effets. Un branchement fait a la main dans REAPER se montre pareil, une
//! annulation aussi.
//!
//! ⚠ `param.N.mod.active` porte a la fois cette modulation, les LFO de REAPER
//! et les liens de FX Constellation : on ne l'eteint que si personne d'autre
//! ne s'en sert, et on ne propose jamais un reglage deja tenu par un lien.

use std::collections::{HashMap, HashSet};

use cp_fxc::house::Kind;
use cp_fxc::key::{self, Field};
use cp_sessionview::ear::{self, Bar, Follow, Heard, KeyEdit, KeySet, Span};
use cp_sessionview::route::{self, Arrive, Room};
use cp_sessionview::{Ears, FxRow, Hit, KeyRow, Part, SendRow, db_of, dev, vol_of};
use cp_sys::fxb::MASTER;
use cp_sys::fxc::Tk;
use cp_sys::reaper::Reaper;
use cp_sys::sess::SessTrack;
use cp_sys::transport::play;
use cp_ui::pop::{KeyData, KeyOut, Out, Pop, plain_track};

use crate::App;

/// Le panneau d'une ecoute.
pub(super) const POP_KEY: u32 = 4;
/// Les reglages d'un tiers qu'on lit (un synthe en a des milliers).
const PARAMS: usize = 400;
/// Les effets a deux entrees laterales de REAPER, connus d'avance ; les
/// autres s'apprennent en les voyant (`ses_ears`).
const KNOWN_EARS: [&str; 2] = ["VST: ReaComp (Cockos)", "VST: ReaGate (Cockos)"];

/// Un envoi du projet.
#[derive(Clone, Copy, Debug)]
struct Wire {
    src: Tk,
    i: usize,
    dest: Tk,
    /// `I_SRCCHAN`, `I_DSTCHAN`.
    from: i32,
    to: i32,
    mute: bool,
}

/// Comment un effet ecoute.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum How {
    House(Kind),
    Pins,
    /// Le reglage qui suit.
    Follow(usize),
}

/// Un envoi qui arrive sur la paire d'un effet.
#[derive(Clone, Debug)]
pub(super) struct Src {
    pub t: Tk,
    pub i: usize,
    pub guid: String,
}

/// Une ecoute, lue dans REAPER.
#[derive(Clone, Debug)]
pub(super) struct KeyAt {
    pub how: How,
    /// 2 : 3/4.
    pub pair: Option<i32>,
    pub srcs: Vec<Src>,
    /// La place au repos du reglage qui suit.
    rest: f64,
}

/// Un effet montre, dans REAPER.
#[derive(Clone, Debug)]
pub(super) struct DevAt {
    /// Son GUID, sa vraie place dans la chaine a la derniere passe.
    pub id: String,
    pub fx: usize,
    pub kind: Option<Kind>,
    pub ears: Ears,
    /// Les reglages de ses boutons qu'un lien tient : on montre leur base.
    pub linked: Vec<usize>,
    pub key: Option<KeyAt>,
}

/// Une tranche, dans REAPER.
#[derive(Clone, Debug, Default)]
pub(super) struct ColAt {
    pub t: Option<Tk>,
    pub devs: Vec<DevAt>,
}

/// Le panneau ouvert.
pub(super) struct KeyPop {
    /// La piste et l'effet (leurs GUID).
    track: String,
    fx: String,
    recipes: bool,
    recipe: Option<usize>,
    /// Ce qu'on a entendu, et de qui.
    heard: Heard,
    of: String,
    /// Les reglages proposes (un tiers a deux entrees).
    moves: Vec<(usize, String)>,
    /// Les pistes de FROM.
    froms: Vec<String>,
}

// ---------------------------------------------------------------------------
// Lire
// ---------------------------------------------------------------------------

fn wires(r: &Reaper) -> Vec<Wire> {
    let mut out = Vec::new();
    for t in (0..r.xc_track_count()).filter_map(|i| r.xc_track_index(i)) {
        for (i, s) in r.xc_sends(t).into_iter().enumerate() {
            out.push(Wire {
                src: t,
                i,
                dest: s.dest,
                from: r.xc_send_get(t, i, c"I_SRCCHAN") as i32,
                to: r.xc_send_get(t, i, c"I_DSTCHAN") as i32,
                mute: s.mute,
            });
        }
    }
    out
}

/// Pour chaque colonne, celles ou son signal arrive, de pres ou de loin.
fn feeds(r: &Reaper, ws: &[Wire], cols: &[Option<Tk>]) -> Vec<Vec<usize>> {
    let all: Vec<Tk> = (0..r.xc_track_count())
        .filter_map(|i| r.xc_track_index(i))
        .collect();
    let at: HashMap<Tk, usize> = all.iter().enumerate().map(|(i, t)| (*t, i)).collect();
    let depth: Vec<i32> = all
        .iter()
        .map(|t| r.xc_track_value(*t, "I_FOLDERDEPTH") as i32)
        .collect();
    let mut edges: Vec<(usize, usize)> = ws
        .iter()
        .filter_map(|w| Some((*at.get(&w.src)?, *at.get(&w.dest)?)))
        .collect();
    for (i, up) in route::parents(&depth).into_iter().enumerate() {
        if let Some(p) = up.filter(|_| r.xc_track_value(all[i], "B_MAINSEND") != 0.0) {
            edges.push((i, p));
        }
    }
    let cols: Vec<Option<usize>> = cols
        .iter()
        .map(|t| t.and_then(|t| at.get(&t).copied()))
        .collect();
    route::feeds(&cols, &edges)
}

/// Un des notres ? Par son nom de REAPER ; renomme dans la chaine, par son
/// fichier. (Le titre seul ne suffit pas : bien des tiers s'appellent
/// « Compressor ».)
pub(crate) fn kind_of(r: &Reaper, t: Tk, fx: usize, short: &str) -> Option<Kind> {
    if short.starts_with("CP - ") {
        return Kind::of_name(short);
    }
    let file = r.xc_cfg(t, fx, "fx_ident")?;
    let k = cp_fxlist::house::find(&file)?;
    Kind::of_name(cp_fxlist::house::HOUSE[k].name)
}

fn on(r: &Reaper, t: Tk, fx: usize, p: usize, what: &str) -> bool {
    r.xc_cfg(t, fx, &format!("param.{p}.{what}")).as_deref() == Some("1")
}

fn num(r: &Reaper, t: Tk, fx: usize, p: usize, what: &str) -> Option<f64> {
    r.xc_cfg(t, fx, &format!("param.{p}.{what}"))?
        .trim()
        .parse()
        .ok()
}

/// La paire laterale de l'entree 3 d'un effet.
fn pin_pair(r: &Reaper, t: Tk, fx: usize) -> Option<i32> {
    let m = r.xc_fx_pin(t, fx, false, 2).filter(|m| *m != 0)?;
    Some(m.trailing_zeros() as i32 & !1).filter(|p| *p >= 2)
}

/// Le parametre d'un curseur de cle, si cet exemplaire de l'effet l'a (un
/// effet charge avant la mise a jour en a moins).
fn slot(r: &Reaper, t: Tk, fx: usize, kind: Kind, f: Field) -> Option<usize> {
    key::param(kind, f).filter(|p| p + 3 < r.xc_param_count(t, fx))
}

fn key_set(r: &Reaper, t: Tk, fx: usize, kind: Kind) -> Option<KeySet> {
    KeySet::read(&|f| {
        let p = slot(r, t, fx, kind, f)?;
        Some(kind.value(p, r.xc_get(t, fx, p)))
    })
}

fn put_key(r: &Reaper, t: Tk, fx: usize, kind: Kind, f: Field, v: f64) {
    if let Some(p) = slot(r, t, fx, kind, f) {
        r.xc_set(t, fx, p, kind.norm(p, v));
    }
}

/// Le reglage qui suit l'audio, et sa paire (`param.N.acs.*`).
fn find_follow(r: &Reaper, t: Tk, fx: usize) -> Option<(usize, i32)> {
    let p = (0..r.xc_param_count(t, fx).min(PARAMS)).find(|p| on(r, t, fx, *p, "acs.active"))?;
    let ch = num(r, t, fx, p, "acs.chan").unwrap_or(0.0) as i32;
    Some((p, ch & !1))
}

/// Ce qu'un effet ecoute. `follow` : le reglage qui suit (sa recherche est
/// longue, l'appelant la garde).
fn key_at(
    r: &Reaper,
    t: Tk,
    fx: usize,
    kind: Option<Kind>,
    ears: Ears,
    ws: &[Wire],
    follow: &mut dyn FnMut() -> Option<(usize, i32)>,
) -> Option<KeyAt> {
    let from = |pair: i32| -> Vec<Src> {
        ws.iter()
            .filter(|w| w.dest == t && route::side_pair(w.from, w.to) == Some(pair))
            .map(|w| Src {
                t: w.src,
                i: w.i,
                guid: r.xc_guid(w.src).unwrap_or_default(),
            })
            .collect()
    };
    let made = |how, pair: Option<i32>, rest| KeyAt {
        how,
        pair,
        srcs: pair.map(from).unwrap_or_default(),
        rest,
    };
    match (ears, kind) {
        (Ears::House, Some(k)) => {
            if key_set(r, t, fx, k).is_some_and(|s| s.aim(k).is_some()) {
                return Some(made(How::House(k), pin_pair(r, t, fx), 0.0));
            }
        }
        (Ears::Pins, _) => {
            let q = made(How::Pins, pin_pair(r, t, fx), 0.0);
            if !q.srcs.is_empty() {
                return Some(q);
            }
        }
        _ => {}
    }
    // Rien n'arrive sur une paire laterale : aucun reglage n'y suit rien.
    if !ws
        .iter()
        .any(|w| w.dest == t && route::side_pair(w.from, w.to).is_some())
    {
        return None;
    }
    let (p, pair) = follow()?;
    let (lo, hi, mid) = r.xc_span(t, fx, p);
    let rest = num(r, t, fx, p, "mod.baseline")
        .map_or(0.0, |b| cp_fxc::links::Unit::new(lo, hi, mid).norm(b));
    let q = made(How::Follow(p), Some(pair), rest);
    (!q.srcs.is_empty()).then_some(q)
}

/// Ce que l'ecoute fait en ce moment, 0..1.
fn level(
    r: &Reaper,
    t: Tk,
    fx: usize,
    q: &KeyAt,
    amount: f64,
    peaks: &HashMap<String, [f32; 2]>,
) -> f32 {
    match q.how {
        How::House(k) => slot(r, t, fx, k, Field::Level)
            .map_or(0.0, |p| r.xc_get(t, fx, p) as f32)
            .clamp(0.0, 1.0),
        How::Pins => ear::meter(heard(q, peaks)),
        How::Follow(p) if amount.abs() > 1e-3 => {
            (((r.xc_get(t, fx, p) - q.rest) / amount) as f32).clamp(0.0, 1.0)
        }
        How::Follow(_) => 0.0,
    }
}

/// La crete de ce qui arrive.
fn heard(q: &KeyAt, peaks: &HashMap<String, [f32; 2]>) -> f32 {
    q.srcs
        .iter()
        .filter_map(|s| peaks.get(&s.guid))
        .map(|p| p[0].max(p[1]))
        .fold(0.0, f32::max)
}

// ---------------------------------------------------------------------------
// Ecrire (l'appelant ouvre le pas d'annulation)
// ---------------------------------------------------------------------------

/// Ce que la piste `b` est deja, vue de `a` qu'on va brancher sur son effet
/// `fx`.
fn room(r: &Reaper, a: Tk, b: Tk, fx: usize, ws: &[Wire]) -> Room {
    let (mut filled, mut listened) = (0, 0);
    for k in (0..r.xc_fx_count(b)).filter(|k| *k != fx) {
        let Some((ins, outs)) = r.xc_fx_io(b, k) else {
            continue;
        };
        if k < fx {
            filled |= route::pairs_of(
                (0..outs.clamp(0, 64) as usize).filter_map(|p| r.xc_fx_pin(b, k, true, p)),
            );
        }
        let name = r.xc_fx_name(b, k);
        if ins < 4 || cp_fxlist::is_internal(&name) {
            continue;
        }
        // Un des notres n'ecoute que si sa cle est mise.
        let deaf = kind_of(r, b, k, &cp_sys::sess::short_fx(&name))
            .is_some_and(|q| key_set(r, b, k, q).is_none_or(|s| s.target == 0));
        if !deaf {
            listened |= route::pairs_of(
                (2..ins.min(64) as usize).filter_map(|p| r.xc_fx_pin(b, k, false, p)),
            );
        }
    }
    Room {
        nchan: r.xc_track_value(b, "I_NCHAN") as i32,
        main: r.xc_track_value(b, "B_MAINSEND") != 0.0,
        main_n: r.xc_track_value(b, "C_MAINSEND_NCH") as i32,
        arrives: ws
            .iter()
            .filter(|w| w.dest == b)
            .map(|w| Arrive {
                mine: (w.src == a).then_some(w.i),
                src: w.from,
                dst: w.to,
                mute: w.mute,
            })
            .collect(),
        filled,
        heard: listened,
    }
}

/// `a` arrive sur une paire a elle de `b`. Rend la paire, et l'envoi s'il
/// vient de naitre.
fn wire(r: &Reaper, a: Tk, b: Tk, fx: usize) -> Option<(i32, Option<usize>)> {
    let plan = route::key_plan(&room(r, a, b, fx, &wires(r)))?;
    let mut new = None;
    if plan.reuse.is_none() {
        let i = r.xc_send_add(a, b)?;
        new = Some(i);
        for (k, v) in [
            (c"I_SRCCHAN", route::KEY_SRC),
            (c"I_DSTCHAN", plan.pair),
            (c"I_MIDIFLAGS", route::KEY_MIDI),
            (c"I_SENDMODE", route::KEY_MODE),
            (c"D_VOL", 1),
        ] {
            r.xc_send_set(a, i, k, f64::from(v));
        }
    }
    if let Some(n) = plan.nchan {
        r.xc_set_track_value(b, "I_NCHAN", f64::from(n));
    }
    if let Some(n) = plan.main {
        r.xc_set_track_value(b, "C_MAINSEND_NCH", f64::from(n));
    }
    Some((plan.pair, new))
}

/// Les entrees 3 et 4 de l'effet sur sa paire, RELUES : un exemplaire pose
/// avant qu'il sache ecouter peut n'en avoir garde que deux.
fn put_pins(r: &Reaper, t: Tk, fx: usize, pair: i32) -> bool {
    for (pin, mask) in route::pins_on(pair) {
        r.xc_fx_set_pin(t, fx, false, pin, mask);
    }
    route::pins_on(pair)
        .iter()
        .all(|(pin, mask)| r.xc_fx_pin(t, fx, false, *pin) == Some(*mask))
}

fn put_acs(r: &Reaper, t: Tk, fx: usize, p: usize, what: &str, v: f64) {
    let v = format!("{v:.6}");
    let v = v.trim_end_matches('0').trim_end_matches('.');
    r.xc_set_cfg(t, fx, &format!("param.{p}.acs.{what}"), v);
}

fn put_amount(r: &Reaper, t: Tk, fx: usize, p: usize, a: f64) {
    put_acs(r, t, fx, p, "strength", a.abs().min(1.0));
    put_acs(r, t, fx, p, "dir", if a < 0.0 { -1.0 } else { 1.0 });
}

impl App {
    /// La place au repos d'un reglage : sa base s'il est module.
    fn key_rest(&self, t: Tk, fx: usize, p: usize) -> f64 {
        on(&self.r, t, fx, p, "mod.active")
            .then(|| self.fxc_base(t, fx, p))
            .flatten()
            .unwrap_or_else(|| self.r.xc_get(t, fx, p))
    }

    fn follow_read(&self, t: Tk, fx: usize, p: usize) -> Follow {
        let g = |k: &str| num(&self.r, t, fx, p, &format!("acs.{k}"));
        let down = g("dir").is_some_and(|d| d < 0.0);
        Follow {
            amount: g("strength").unwrap_or(0.0) * if down { -1.0 } else { 1.0 },
            attack: g("attack").unwrap_or(ear::FOLLOW_ATT0),
            release: g("release").unwrap_or(ear::FOLLOW_REL0),
            base: self.key_rest(t, fx, p),
        }
    }

    /// Le reglage `p` suit la paire `pair` : tout se regle, puis il part.
    fn follow_start(&self, t: Tk, fx: usize, p: usize, pair: i32, f: &Follow) {
        let r = self.r;
        let led = on(&r, t, fx, p, "mod.active");
        for (k, v) in [
            ("chan", f64::from(pair)),
            ("stereo", 1.0),
            ("attack", f.attack),
            ("release", f.release),
            ("dblo", -36.0),
            ("dbhi", -6.0),
        ] {
            put_acs(&r, t, fx, p, k, v);
        }
        put_amount(&r, t, fx, p, f.amount);
        if !led {
            // Sa base : la ou il est.
            self.fxc_put_base(t, fx, p, f.base);
        }
        put_acs(&r, t, fx, p, "active", 1.0);
        r.xc_set_cfg(t, fx, &format!("param.{p}.mod.active"), "1");
    }

    /// Le reglage ne suit plus rien et revient ou il etait ; un LFO ou un
    /// lien qui le tient aussi garde la main.
    fn follow_stop(&self, t: Tk, fx: usize, p: usize) {
        let r = self.r;
        let base = self.fxc_base(t, fx, p);
        put_acs(&r, t, fx, p, "active", 0.0);
        if on(&r, t, fx, p, "lfo.active") || on(&r, t, fx, p, "plink.active") {
            return;
        }
        r.xc_set_cfg(t, fx, &format!("param.{p}.mod.active"), "0");
        if let Some(b) = base {
            r.xc_set(t, fx, p, b);
        }
    }

    /// Les noms des reglages d'un tiers, et le dernier qu'on a touche.
    fn follow_names(&self, t: Tk, fx: usize) -> (Vec<String>, Option<usize>) {
        let r = self.r;
        let n = r.xc_param_count(t, fx);
        // Les premiers, et les trois que REAPER ajoute a la fin.
        let names = (0..n)
            .map(|p| {
                if p < PARAMS || p + 3 >= n {
                    r.xc_param_name(t, fx, p)
                } else {
                    String::new()
                }
            })
            .collect();
        let touched = r
            .xc_last_touched()
            .filter(|q| q.track == r.xc_track_number(t) && q.fx == fx as i32)
            .map(|q| q.param.max(0) as usize);
        (names, touched)
    }

    fn follow_moves(&self, t: Tk, fx: usize, cur: Option<usize>) -> Vec<(usize, String)> {
        let r = self.r;
        let (names, touched) = self.follow_names(t, fx);
        ear::moves(&names, cur, touched, &|p| on(&r, t, fx, p, "plink.active"))
            .into_iter()
            .map(|p| (p, names[p].clone()))
            .collect()
    }

    /// Branche `a` sur l'effet `fx` de `b`. `old` : ce qu'il ecoute deja (il
    /// garde ses reglages) ; `aim` : la cible (rang de [`key::targets`]).
    /// Rend faux si rien n'a pu se faire.
    fn key_connect(
        &self,
        a: Tk,
        (b, fx): (Tk, usize),
        (kind, ears): (Option<Kind>, Ears),
        old: Option<&How>,
        aim: Option<usize>,
    ) -> bool {
        let r = self.r;
        // Un exemplaire d'avant la cle : rien a brancher.
        let set = kind.and_then(|k| key_set(&r, b, fx, k));
        if ears == Ears::House && set.is_none() {
            return false;
        }
        let Some((pair, new)) = wire(&r, a, b, fx) else {
            return false;
        };
        if ears != Ears::Follow && !put_pins(&r, b, fx, pair) {
            // Il n'entendrait rien : rien ne reste derriere.
            if let Some(i) = new {
                r.xc_send_remove(a, i);
            }
            return false;
        }
        match (ears, kind, set) {
            (Ears::House, Some(k), Some(set)) => {
                let fresh = set.target == 0;
                let to = aim.map_or(set.target.max(1), |i| i + 1);
                if fresh {
                    put_key(&r, b, fx, k, Field::Amount, key::amount0(k));
                    put_key(&r, b, fx, k, Field::Listen, 0.0);
                }
                if to != set.target {
                    self.key_target(b, fx, k, to);
                }
            }
            (Ears::Pins, ..) => {}
            _ => match old {
                // (Une copie peut arriver sans sa modulation : elle repart de
                // ses valeurs de depart.)
                Some(How::Follow(p)) if on(&r, b, fx, *p, "acs.active") => {
                    put_acs(&r, b, fx, *p, "chan", f64::from(pair));
                }
                _ => {
                    let (names, touched) = self.follow_names(b, fx);
                    let held = |p: usize| on(&r, b, fx, p, "plink.active");
                    let Some(p) = ear::best_move(&names, touched, &held) else {
                        return false;
                    };
                    let f = Follow {
                        amount: ear::FOLLOW0 * ear::move_sign(&names[p]),
                        attack: ear::FOLLOW_ATT0,
                        release: ear::FOLLOW_REL0,
                        base: self.key_rest(b, fx, p),
                    };
                    self.follow_start(b, fx, p, pair, &f);
                }
            },
        }
        true
    }

    /// La cible `to` (1 : la premiere) d'un de nos effets. Une cible a un
    /// seul sens ne garde pas une intensite negative, et rien ne se vise
    /// sans que cela s'entende.
    fn key_target(&self, t: Tk, fx: usize, kind: Kind, to: usize) {
        let r = self.r;
        let Some(aim) = key::targets(kind).get(to - 1).map(|q| q.aim) else {
            return;
        };
        let a = key_set(&r, t, fx, kind).map_or(0.0, |s| s.amount);
        let mut to_a = if ear::two_sided(aim) { a } else { a.abs() };
        if to_a.abs() < 0.005 {
            to_a = 0.5;
        }
        if (to_a - a).abs() > 1e-6 {
            put_key(&r, t, fx, kind, Field::Amount, to_a * 100.0);
        }
        put_key(&r, t, fx, kind, Field::Target, to as f64);
    }

    /// L'effet n'ecoute plus rien.
    fn key_stop(&self, t: Tk, fx: usize, how: How) {
        let r = self.r;
        match how {
            How::House(k) => {
                put_key(&r, t, fx, k, Field::Listen, 0.0);
                put_key(&r, t, fx, k, Field::Target, 0.0);
            }
            How::Pins => {
                for pin in [2, 3] {
                    r.xc_fx_set_pin(t, fx, false, pin, 0);
                }
            }
            How::Follow(p) => self.follow_stop(t, fx, p),
        }
    }

    /// Les envois de cette ecoute s'en vont, si aucun autre effet de la
    /// colonne n'ecoute la meme paire.
    fn key_prune(&self, col: usize, id: &str, q: &KeyAt) {
        let others = self.ses.at.get(col).is_some_and(|c| {
            c.devs
                .iter()
                .any(|d| d.id != id && d.key.as_ref().is_some_and(|k| k.pair == q.pair))
        });
        if others {
            return;
        }
        let mut v: Vec<(Tk, usize)> = q.srcs.iter().map(|s| (s.t, s.i)).collect();
        // Les derniers d'abord : les rangs d'avant ne bougent pas.
        v.sort_by_key(|s| std::cmp::Reverse(s.1));
        for (t, i) in v {
            self.r.xc_send_remove(t, i);
        }
    }

    // -----------------------------------------------------------------------
    // Les rangees d'une tranche
    // -----------------------------------------------------------------------

    /// Les effets que l'utilisateur a plies (leurs GUID), gardes avec le
    /// projet.
    fn ses_folds(&mut self) -> &mut HashSet<String> {
        let r = self.r;
        self.ses.folds.get_or_insert_with(|| {
            r.proj_ext_get(cp_session::SECTION, "folds")
                .unwrap_or_default()
                .split_whitespace()
                .map(str::to_string)
                .collect()
        })
    }

    /// Les effets de chaque colonne, relus : leurs rangees, leur vraie
    /// place, ce qu'ils ecoutent.
    pub(super) fn ses_rows(&mut self, tr: &HashMap<String, SessTrack>) -> Vec<Vec<FxRow>> {
        let r = self.r;
        let ws = wires(&r);
        let sc = r.state_count();
        let folds = self.ses_folds().clone();
        let guids = self.ses_strip_guids();
        let tks: Vec<Option<Tk>> = guids.iter().map(|g| r.xc_track(g)).collect();
        self.ses.feeds = feeds(&r, &ws, &tks);
        let mut seen = std::mem::take(&mut self.ses.follow);
        let mut kept = HashMap::new();
        let mut learned = false;
        let (mut rows, mut map, mut at) = (Vec::new(), Vec::new(), Vec::new());
        for (g, t) in guids.iter().zip(tks) {
            let (shown, real) = tr
                .get(g)
                .map(|x| crate::fxb::shown_fx(&x.fx))
                .unwrap_or_default();
            let mut line = Vec::with_capacity(shown.len());
            let mut devs = Vec::with_capacity(shown.len());
            for ((name, enabled), &fx) in shown.into_iter().zip(&real) {
                let Some(t) = t else { break };
                let id = r.xc_fx_guid(t, fx).unwrap_or_default();
                let kind = kind_of(&r, t, fx, &name);
                let ears = match kind {
                    // Aucun envoi n'arrive au master : rien a ecouter.
                    _ if g == MASTER => Ears::None,
                    Some(k) if key::hears(k) => Ears::House,
                    Some(_) => Ears::None,
                    None if r.xc_fx_io(t, fx).is_some_and(|io| io.0 >= 4) => Ears::Pins,
                    None => Ears::Follow,
                };
                if ears == Ears::Pins {
                    learned |= self.ses.ears.insert(r.xc_fx_name(t, fx));
                }
                let key = key_at(&r, t, fx, kind, ears, &ws, &mut || {
                    let known = seen.remove(&id).filter(|k| k.0 == sc);
                    let k = known.unwrap_or_else(|| (sc, find_follow(&r, t, fx)));
                    kept.insert(id.clone(), k);
                    k.1
                });
                let led = |p: usize| on(&r, t, fx, p, "mod.active");
                let dials = kind.map_or(Vec::new(), |k| {
                    dev::dials(k, &|p| {
                        let base = led(p).then(|| self.fxc_base(t, fx, p)).flatten();
                        base.unwrap_or_else(|| r.xc_get(t, fx, p))
                    })
                });
                let d = DevAt {
                    id: id.clone(),
                    fx,
                    kind,
                    ears,
                    linked: dials.iter().map(|d| d.p).filter(|p| led(*p)).collect(),
                    key,
                };
                line.push(FxRow {
                    name: match kind {
                        Some(k) => dev::nick(k).to_string(),
                        None => name,
                    },
                    on: enabled,
                    kind,
                    dials,
                    ears,
                    key: d.key.as_ref().map(|q| self.key_row(t, &d, q)),
                    fold: folds.contains(&id),
                });
                devs.push(d);
            }
            rows.push(line);
            map.push(real);
            at.push(ColAt { t, devs });
        }
        self.ses.follow = kept;
        self.ses.strip_fx = map;
        self.ses.at = at;
        if learned {
            let v: Vec<&str> = self.ses.ears.iter().map(String::as_str).collect();
            self.ses_keep("ses_ears", &v.join("\t"));
        }
        rows
    }

    /// La ligne sous un effet qui ecoute.
    fn key_row(&self, t: Tk, d: &DevAt, q: &KeyAt) -> KeyRow {
        let r = self.r;
        let first = q.srcs.first();
        let (name, color) = first.map_or((String::new(), None), |s| r.xc_track_name(s.t));
        let mut row = KeyRow {
            src: first.and_then(|s| self.ses.ses.col_of(&s.guid)),
            name: match q.srcs.len() {
                0 => "No track".into(),
                1 => name,
                n => format!("{name} +{}", n - 1),
            },
            color: color.map_or_else(
                || plain_track(&self.ses_theme()),
                |(r, g, b)| cp_gfx::rgb(r, g, b),
            ),
            ..KeyRow::default()
        };
        match q.how {
            How::House(k) => {
                if let Some(s) = key_set(&r, t, d.fx, k) {
                    row.what = s.aim(k).map_or("", |a| a.name).to_string();
                    row.amount = s.shown(k);
                    row.text = s.text(k);
                    row.push = s.push(k);
                    row.listen = s.listen;
                }
            }
            How::Pins => {
                let vol = first.map_or(0.0, |s| r.xc_send_get(s.t, s.i, c"D_VOL"));
                row.what = "Sidechain".into();
                row.amount = route::vol_v(db_of(vol));
                row.text = route::db_text(db_of(vol));
            }
            How::Follow(p) => {
                row.what = r.xc_param_name(t, d.fx, p);
                row.amount = self.follow_read(t, d.fx, p).amount;
                row.text = format!("{:+.0}%", row.amount * 100.0);
            }
        }
        row
    }

    /// Les envois d'une piste, et l'effet qui en ecoute un.
    pub(super) fn ses_send_rows(&self, t: Tk) -> Vec<SendRow> {
        let r = self.r;
        r.xc_sends(t)
            .into_iter()
            .enumerate()
            .map(|(i, s)| {
                let mut ears = self.ses.at.iter().enumerate().flat_map(|(c, a)| {
                    a.devs.iter().enumerate().filter_map(move |(k, d)| {
                        let q = d.key.as_ref()?;
                        q.srcs
                            .iter()
                            .any(|x| x.t == t && x.i == i)
                            .then_some((c, k))
                    })
                });
                let key = ears.next();
                let more = ears.count();
                let name = r.xc_track_name(s.dest).0;
                let fx = key.and_then(|(c, k)| self.ses.strips.get(c)?.fx.get(k));
                SendRow {
                    name: match fx {
                        Some(f) if more > 0 => format!("{name} · {} +{more}", f.name),
                        Some(f) => format!("{name} · {}", f.name),
                        None => name,
                    },
                    vol: s.vol,
                    mute: s.mute,
                    key,
                }
            })
            .collect()
    }

    /// Ce qui bouge seul dans les tranches : les boutons (une enveloppe, la
    /// fenetre de l'effet), ou en est chaque ecoute, le panneau ouvert.
    pub(super) fn ses_live(&mut self, peaks: &HashMap<String, [f32; 2]>) {
        let r = self.r;
        let mut changed = false;
        let ses = &mut self.ses;
        for (at, st) in ses.at.iter().zip(ses.strips.iter_mut()) {
            let Some(t) = at.t else { continue };
            for (d, f) in at.devs.iter().zip(st.fx.iter_mut()) {
                if !f.fold {
                    for q in f.dials.iter_mut().filter(|q| !d.linked.contains(&q.p)) {
                        let v = r.xc_get(t, d.fx, q.p);
                        if (v - q.v).abs() > 1e-5 {
                            q.v = v;
                            changed = true;
                        }
                    }
                }
                if let (Some(q), Some(row)) = (&d.key, &mut f.key) {
                    let v = level(&r, t, d.fx, q, row.amount, peaks);
                    if (v - row.level).abs() > 0.004 {
                        row.level = v;
                        changed = true;
                    }
                }
            }
        }
        if changed {
            ses.view.mark();
        }
        self.ses_key_live(peaks);
    }

    // -----------------------------------------------------------------------
    // Les boutons d'une tranche
    // -----------------------------------------------------------------------

    /// Un geste qui dure : UN pas d'annulation, ouvert a son premier
    /// mouvement, ferme quand on lache ([`App::ses_edit_end`]).
    fn ses_edit(&mut self, name: &'static str) {
        if self.ses.edit.is_none() {
            self.r.xc_undo_begin();
            self.ses.edit = Some(name);
        }
    }

    pub(super) fn ses_edit_end(&mut self) {
        if let Some(name) = self.ses.edit.take() {
            self.r.xc_undo_end(name);
        }
    }

    /// Un geste coupe (la souris perdue, un panneau ferme) ne laisse pas son
    /// pas ouvert.
    pub(super) fn ses_edit_guard(&mut self) {
        let held = self.ses.view.dragging()
            || (self.ses.view.pop.as_ref()).is_some_and(|p| p.ctx == POP_KEY && p.holding());
        if self.ses.edit.is_some() && !held {
            self.ses_edit_end();
        }
    }

    /// Un bouton d'un mini-appareil. Tenu par un lien : c'est sa base qu'on
    /// tourne.
    pub(super) fn ses_fx_knob(&mut self, col: usize, shown: usize, p: usize, v: f64, done: bool) {
        let r = self.r;
        let Some((t, d)) = self.dev_now(col, shown) else {
            return;
        };
        let fx = d.fx;
        self.ses_edit("CP Session: FX knob");
        let linked = d.linked.contains(&p);
        if linked {
            self.fxc_put_base(t, fx, p, v);
        } else {
            r.xc_set(t, fx, p, v);
        }
        if let Some(d) = (self.ses.strips.get_mut(col))
            .and_then(|s| s.fx.get_mut(shown))
            .and_then(|f| f.dials.iter_mut().find(|d| d.p == p))
        {
            d.v = v;
        }
        if done {
            if !linked {
                r.xc_end_edit(t, fx, p);
            }
            self.ses_edit_end();
        }
    }

    /// Plier un appareil, ou l'ouvrir : garde avec le projet.
    pub(super) fn ses_fx_fold(&mut self, col: usize, shown: usize, fold: bool) {
        let r = self.r;
        let id = self
            .ses_tk(col)
            .zip(self.ses_real_fx(col, shown))
            .and_then(|(t, fx)| r.xc_fx_guid(t, fx));
        let Some(id) = id else { return };
        let folds = self.ses_folds();
        if fold {
            folds.insert(id);
        } else {
            folds.remove(&id);
        }
        // Les effets partis ne s'accumulent pas.
        if folds.len() > 64 {
            let live: HashSet<String> = (0..r.xc_track_count())
                .filter_map(|i| r.xc_track_index(i))
                .flat_map(|t| (0..r.xc_fx_count(t)).filter_map(move |k| r.xc_fx_guid(t, k)))
                .collect();
            folds.retain(|g| live.contains(g));
        }
        let mut v: Vec<&str> = folds.iter().map(String::as_str).collect();
        v.sort_unstable();
        r.xc_set_proj_ext(cp_session::SECTION, "folds", &v.join(" "));
        if let Some(f) = (self.ses.strips.get_mut(col)).and_then(|s| s.fx.get_mut(shown)) {
            f.fold = fold;
        }
    }

    // -----------------------------------------------------------------------
    // Le cable
    // -----------------------------------------------------------------------

    fn dev_at(&self, col: usize, shown: usize) -> Option<(Tk, &DevAt)> {
        let c = self.ses.at.get(col)?;
        Some((c.t?, c.devs.get(shown)?))
    }

    /// Le meme, a sa place d'aujourd'hui : la chaine a pu bouger dans REAPER
    /// depuis la derniere passe (une demi-seconde au plus).
    pub(super) fn dev_now(&self, col: usize, shown: usize) -> Option<(Tk, DevAt)> {
        let (t, d) = self.dev_at(col, shown)?;
        let r = self.r;
        let fx = if r.xc_fx_guid(t, d.fx).as_ref() == Some(&d.id) {
            d.fx
        } else {
            r.xc_fx_index(t, &d.id)?
        };
        Some((t, DevAt { fx, ..d.clone() }))
    }

    /// La piste `a` ecoutee par l'effet `shown` de la colonne `dest`, a la
    /// place de celle qu'il ecoutait. Un pas d'annulation.
    fn key_from(&mut self, a: Tk, dest: usize, shown: usize, aim: Option<usize>) -> bool {
        let r = self.r;
        let Some((b, d)) = self.dev_now(dest, shown) else {
            return false;
        };
        let ok = r.xc_undo("CP Session: sidechain", || {
            if let Some(q) = &d.key {
                // La meme piste : son envoi reste, avec son niveau.
                if !q.srcs.iter().any(|s| s.t == a) {
                    self.key_prune(dest, &d.id, q);
                }
            }
            let how = d.key.as_ref().map(|q| q.how);
            self.key_connect(a, (b, d.fx), (d.kind, d.ears), how.as_ref(), aim)
        });
        self.ses_strips(true);
        if !ok {
            // Un des notres, charge avant de savoir ecouter.
            let old = d.kind.is_some_and(|k| {
                key::param(k, Field::Target).is_some() && key_set(&r, b, d.fx, k).is_none()
            });
            self.ses_say(if old {
                "Old version of this effect: reopen the project"
            } else {
                "No sidechain"
            });
        }
        ok
    }

    /// La sortie de `col` lachee sur l'effet montre `shown` de `dest`, pile
    /// sur un de ses boutons s'il y a `param` : il l'ecoute, et son panneau
    /// s'ouvre.
    pub(super) fn ses_sidechain(
        &mut self,
        col: usize,
        dest: usize,
        shown: usize,
        param: Option<usize>,
    ) {
        let Some(a) = self.ses_tk(col) else { return };
        let kind = self.dev_at(dest, shown).and_then(|(_, d)| d.kind);
        let aim = kind.zip(param).and_then(|(k, p)| dev::target_of(k, p));
        if self.key_from(a, dest, shown, aim) {
            self.ses_key_open(dest, shown, false);
        }
    }

    /// Lachee sur une case vide : un Compressor neuf qui l'ecoute deja, et
    /// les recettes en haut de son panneau.
    pub(super) fn ses_sidechain_new(&mut self, col: usize, dest: usize) {
        let r = self.r;
        let (Some(a), Some(b)) = (self.ses_tk(col), self.ses_tk(dest)) else {
            return;
        };
        let at = self.ses_real_slot(dest, None, r.xc_fx_count(b));
        let kind = Kind::Compressor;
        let made = r.xc_undo("CP Session: sidechain", || {
            let fx = r.xc_fx_add(b, &add_name(kind), Some(at))?;
            if self.key_connect(a, (b, fx), (Some(kind), Ears::House), None, None) {
                return Some(fx);
            }
            r.xc_fx_delete(b, fx);
            None
        });
        self.ses_strips(true);
        let shown = made.and_then(|fx| self.ses.strip_fx.get(dest)?.iter().position(|k| *k == fx));
        match shown {
            Some(k) => self.ses_key_open(dest, k, true),
            None => self.ses_say("No sidechain"),
        }
    }

    /// L'effet n'ecoute plus ; l'envoi part avec, s'il ne sert plus.
    pub(super) fn ses_key_remove(&mut self, col: usize, shown: usize) {
        let r = self.r;
        let Some((t, d)) = self.dev_now(col, shown) else {
            return;
        };
        if let Some(q) = &d.key {
            r.xc_undo("CP Session: remove sidechain", || {
                self.key_stop(t, d.fx, q.how);
                self.key_prune(col, &d.id, q);
            });
            self.ses_strips(true);
        }
    }

    /// Un effet s'en va : l'envoi qu'il etait seul a ecouter aussi (dans le
    /// pas d'annulation de l'appelant).
    pub(super) fn ses_key_gone(&self, col: usize, shown: usize) {
        if let Some((d, q)) = self
            .dev_at(col, shown)
            .and_then(|(_, d)| Some((d, d.key.as_ref()?)))
        {
            self.key_prune(col, &d.id, q);
        }
    }

    /// Un effet qui ecoute arrive dans une autre piste (`to` : sa piste, sa
    /// place) : la meme source l'y suit, sinon il n'ecoute plus. `left` : il
    /// a quitte la colonne `from`.
    pub(super) fn ses_key_moved(
        &self,
        from: usize,
        shown: usize,
        to_col: usize,
        to: (Tk, usize),
        left: bool,
    ) {
        let Some((_, d)) = self.dev_at(from, shown) else {
            return;
        };
        let Some(q) = &d.key else { return };
        let src = q.srcs.first().filter(|s| {
            let round =
                (self.ses.ses.col_of(&s.guid)).is_some_and(|c| self.ses.view.loops(c, to_col));
            s.t != to.0 && !round
        });
        let ok =
            src.is_some_and(|s| self.key_connect(s.t, to, (d.kind, d.ears), Some(&q.how), None));
        if !ok {
            self.key_stop(to.0, to.1, q.how);
        }
        if left {
            self.key_prune(from, &d.id, q);
        }
    }

    /// Un envoi retire : l'effet qui n'ecoutait que lui n'ecoute plus.
    pub(super) fn ses_send_remove(&mut self, col: usize, k: usize) {
        let r = self.r;
        let Some(t) = self.ses_tk(col) else { return };
        r.xc_undo("CP Session: remove send", || {
            for c in &self.ses.at {
                let Some(b) = c.t else { continue };
                for (d, q) in c.devs.iter().filter_map(|d| Some((d, d.key.as_ref()?))) {
                    if matches!(&q.srcs[..], [s] if s.t == t && s.i == k) {
                        self.key_stop(b, d.fx, q.how);
                    }
                }
            }
            r.xc_send_remove(t, k);
        });
        self.ses_strips(true);
    }

    // -----------------------------------------------------------------------
    // Regler
    // -----------------------------------------------------------------------

    /// (Combien se dit dans le sens qu'on entend, [`KeySet::shown`].)
    fn key_edit(&self, t: Tk, fx: usize, q: &KeyAt, e: KeyEdit) {
        let r = self.r;
        match (q.how, e) {
            (How::House(k), KeyEdit::Amount(a)) => {
                let s = key_set(&r, t, fx, k).and_then(|s| s.aim(k));
                let a = a * s.map_or(1.0, ear::sense);
                put_key(&r, t, fx, k, Field::Amount, a * 100.0);
            }
            (How::House(k), KeyEdit::Attack(ms)) => put_key(&r, t, fx, k, Field::Attack, ms),
            (How::House(k), KeyEdit::Release(ms)) => put_key(&r, t, fx, k, Field::Release, ms),
            (How::Follow(p), KeyEdit::Amount(a)) => put_amount(&r, t, fx, p, a),
            (How::Follow(p), KeyEdit::Attack(ms)) => put_acs(&r, t, fx, p, "attack", ms),
            (How::Follow(p), KeyEdit::Release(ms)) => put_acs(&r, t, fx, p, "release", ms),
            (How::Pins, KeyEdit::Amount(a)) => {
                for s in &q.srcs {
                    r.xc_send_set(s.t, s.i, c"D_VOL", vol_of(route::v_db(a.abs())));
                }
            }
            (How::Pins, _) => {}
        }
    }

    /// La ligne de l'effet apres un reglage : la meme passe, sans tout
    /// relire.
    fn key_touch(&mut self, col: usize, shown: usize) {
        let Some((t, d)) = self.dev_now(col, shown) else {
            return;
        };
        let Some(q) = &d.key else { return };
        let row = self.key_row(t, &d, q);
        if let Some(f) = (self.ses.strips.get_mut(col)).and_then(|s| s.fx.get_mut(shown)) {
            let level = f.key.as_ref().map_or(0.0, |k| k.level);
            f.key = Some(KeyRow { level, ..row });
        }
        self.ses.view.mark();
    }

    /// Des reglages d'une ecoute : un geste, un pas.
    fn key_edits(&mut self, col: usize, shown: usize, edits: &[KeyEdit], done: bool) {
        let Some((t, d)) = self.dev_now(col, shown) else {
            return;
        };
        let Some(q) = &d.key else { return };
        self.ses_edit("CP Session: sidechain amount");
        for e in edits {
            self.key_edit(t, d.fx, q, *e);
        }
        self.key_touch(col, shown);
        if done {
            self.ses_edit_end();
        }
    }

    /// Combien, tire sur la ligne de l'effet.
    pub(super) fn ses_key_amount(&mut self, col: usize, shown: usize, v: f64, done: bool) {
        self.key_edits(col, shown, &[KeyEdit::Amount(v)], done);
    }

    // -----------------------------------------------------------------------
    // Le panneau
    // -----------------------------------------------------------------------

    /// Ouvre le panneau de l'effet `shown` ; il n'ecoute rien : la liste des
    /// pistes qu'il peut ecouter.
    pub(super) fn ses_key_open(&mut self, col: usize, shown: usize, recipes: bool) {
        let r = self.r;
        self.ses_key_close();
        let Some(track) = self.ses_guid(col) else {
            return;
        };
        let Some((t, fx, how)) = self
            .dev_at(col, shown)
            .map(|(t, d)| (t, d.fx, d.key.as_ref().map(|q| q.how)))
        else {
            return;
        };
        let Some(id) = r.xc_fx_guid(t, fx) else {
            return;
        };
        self.ses.view.set_strips(&self.ses.strips);
        let moves = match how {
            Some(How::Follow(p)) => self.follow_moves(t, fx, Some(p)),
            _ => Vec::new(),
        };
        self.ses.key_pop = Some(KeyPop {
            track,
            fx: id,
            recipes,
            recipe: recipes.then_some(0),
            heard: Heard::default(),
            of: String::new(),
            moves,
            froms: Vec::new(),
        });
        self.key_froms();
        let Some(data) = self.ses_key_data() else {
            self.ses.key_pop = None;
            return;
        };
        let th = self.ses_theme();
        let (mx, my) = self.ses.view.mouse;
        let (x, y, w, _) = (self.ses.view.dev_rect(&th, col, shown)).unwrap_or((mx, my, 0.0, 0.0));
        let gap = 6.0 * th.scale;
        self.ses.view.open_pop(Pop::key_panel(
            POP_KEY,
            data,
            x + w + gap,
            x - gap,
            y - 2.0 * gap,
        ));
        self.ses.view.pop_from = Some(Hit::Strip(col, Part::FxKey(shown)));
        self.ses_kick();
    }

    /// L'effet dont le panneau est ouvert, ou qu'il soit rendu : sa colonne,
    /// sa rangee.
    fn key_here(&self) -> Option<(usize, usize)> {
        let q = self.ses.key_pop.as_ref()?;
        let col = self.ses.ses.col_of(&q.track)?;
        let c = self.ses.at.get(col)?;
        let fx = self.r.xc_fx_index(c.t?, &q.fx)?;
        Some((col, c.devs.iter().position(|d| d.fx == fx)?))
    }

    /// Les pistes que l'effet peut ecouter : celles de la Session qui ne
    /// tourneraient pas en rond, et celle qu'il ecoute.
    fn key_froms(&mut self) {
        let Some((col, shown)) = self.key_here() else {
            return;
        };
        let cur = self
            .dev_at(col, shown)
            .and_then(|(_, d)| Some(d.key.as_ref()?.srcs.first()?.guid.clone()));
        let mut v: Vec<String> = (self.ses.ses.cols.iter().enumerate())
            .filter(|(i, c)| {
                !c.held
                    && *i != col
                    && (!self.ses.view.loops(*i, col) || cur.as_ref() == Some(&c.track.guid))
            })
            .map(|(_, c)| c.track.guid.clone())
            .collect();
        if let Some(g) = cur.filter(|g| !v.contains(g)) {
            v.insert(0, g);
        }
        if let Some(q) = &mut self.ses.key_pop {
            q.froms = v;
        }
    }

    /// Ou en est la mesure (0..1) quand quelque chose joue, ses temps, sa
    /// duree : l'horloge de la Session si un clip joue, sinon le transport.
    fn ses_bar(&self) -> (Option<f64>, f64, f64) {
        let r = self.r;
        if self.ses_alive() {
            let tl = &self.ses.ses.tl;
            let qpb = tl.qpb.max(0.25);
            let srate = self.host.audio_srate().max(8000.0);
            let b = tl.beat(self.host.audio_now());
            return (Some(b.rem_euclid(qpb) / qpb), qpb, qpb * tl.fpb / srate);
        }
        let ps = r.play_state();
        let plays = ps & play::PLAYING != 0 && ps & play::PAUSED == 0;
        let pos = if plays {
            r.play_position()
        } else {
            r.cursor_position()
        };
        let (start, (num, den), bpm) = r.measure_at(pos);
        let qpb = (f64::from(num) * 4.0 / f64::from(den.max(1))).max(0.25);
        let at = (r.time_to_qn(pos) - start).rem_euclid(qpb) / qpb;
        (plays.then_some(at), qpb, qpb * 60.0 / bpm.max(1.0))
    }

    /// Tout ce que montre le panneau, relu.
    fn ses_key_data(&self) -> Option<KeyData> {
        let r = self.r;
        let pop = self.ses.key_pop.as_ref()?;
        let (col, shown) = self.key_here()?;
        let (t, d) = self.dev_at(col, shown)?;
        let row = self.ses.strips.get(col)?.fx.get(shown)?;
        let (at, beats, secs) = self.ses_bar();
        let bar = Bar {
            heard: &pop.heard,
            beats,
            secs,
            head: at.map(|v| v as f32),
        };
        let mut data = match d.key.as_ref().map(|q| (q, q.how)) {
            Some((_, How::House(k))) => {
                let set = key_set(&r, t, d.fx, k)?;
                let base = set.push(k).map_or(0.0, |(p, _)| self.key_rest(t, d.fx, p));
                ear::house_panel(k, &set, base, &bar)
            }
            Some((q, How::Pins)) => {
                let vol = (q.srcs.first()).map_or(0.0, |s| r.xc_send_get(s.t, s.i, c"D_VOL"));
                ear::pins_panel(vol, &row.name)
            }
            Some((_, How::Follow(p))) => ear::follow_panel(
                pop.moves.iter().map(|m| m.1.clone()).collect(),
                pop.moves.iter().position(|m| m.0 == p),
                &self.follow_read(t, d.fx, p),
                &bar,
            ),
            None => KeyData::default(),
        };
        let plain = plain_track(&self.ses_theme());
        (data.from, data.color) = match &row.key {
            Some(k) => (k.name.clone(), k.color),
            None => ("No track".into(), plain),
        };
        data.to = row.name.clone();
        if pop.recipes && d.key.is_some() {
            data.recipes = ear::recipes();
            data.recipe = pop.recipe;
        }
        let cols = &self.ses.ses.cols;
        data.froms = pop
            .froms
            .iter()
            .map(|g| {
                let (name, color) = match cols.iter().find(|c| c.track.guid == *g) {
                    Some(c) => (c.track.name.clone(), c.track.color),
                    None => (r.xc_track(g)).map_or_else(Default::default, |t| r.xc_track_name(t)),
                };
                (name, color.map_or(plain, |(r, g, b)| cp_gfx::rgb(r, g, b)))
            })
            .collect();
        let cur = d.key.as_ref().and_then(|q| q.srcs.first());
        data.src = cur.and_then(|s| pop.froms.iter().position(|g| *g == s.guid));
        Some(data)
    }

    /// Le panneau ouvert suit ce qui joue et ce qui change ailleurs ;
    /// l'effet parti, il se ferme.
    fn ses_key_live(&mut self, peaks: &HashMap<String, [f32; 2]>) {
        if self.ses.key_pop.is_none() {
            return;
        }
        if self.ses.view.pop.as_ref().is_none_or(|p| p.ctx != POP_KEY) {
            self.ses_key_close();
            return;
        }
        let now = self
            .key_here()
            .and_then(|(c, k)| self.dev_at(c, k))
            .map(|(_, d)| {
                d.key.as_ref().map_or((String::new(), 0.0), |q| {
                    let of = q.srcs.first().map_or(String::new(), |s| s.guid.clone());
                    (of, heard(q, peaks))
                })
            });
        let at = self.ses_bar().0;
        if let (Some(q), Some((of, peak))) = (&mut self.ses.key_pop, now) {
            if q.of != of {
                q.heard = Heard::default();
                q.of = of;
            }
            if let Some(at) = at {
                q.heard.put(at, peak);
            }
        }
        let data = self.ses_key_data();
        let r = self.r;
        // Parti (retire, annule, un autre projet) ? Deplace dans sa chaine,
        // la passe des effets le retrouve.
        let gone = (self.ses.key_pop.as_ref())
            .and_then(|q| r.xc_fx_index(r.xc_track(&q.track)?, &q.fx))
            .is_none();
        let view = &mut self.ses.view;
        if gone {
            view.pop = None;
            view.pop_from = None;
            view.mark();
            self.ses_key_close();
        } else if let (Some(d), Some(p)) = (data, view.pop.as_mut()) {
            let was = p.stamp();
            p.set_key(d);
            if p.stamp() != was {
                view.mark();
            }
        }
    }

    /// Le panneau se ferme : on n'entend plus ce que l'effet ecoute.
    pub(super) fn ses_key_close(&mut self) {
        let here = self.key_here();
        if self.ses.key_pop.take().is_none() {
            return;
        }
        self.ses_edit_end();
        let r = self.r;
        if let Some((t, d)) = here.and_then(|(c, k)| self.dev_at(c, k)) {
            if let Some(k) = d.kind {
                if key_set(&r, t, d.fx, k).is_some_and(|s| s.listen) {
                    r.xc_undo("CP Session: sidechain listen", || {
                        put_key(&r, t, d.fx, k, Field::Listen, 0.0);
                    });
                }
            }
        }
        self.ses.view.mark();
    }

    /// Un geste du panneau.
    pub(super) fn ses_key_out(&mut self, out: Out) {
        let k = match out {
            Out::Key(k) => k,
            Out::Closed => return self.ses_key_close(),
            _ => return,
        };
        let Some((col, shown)) = self.key_here() else {
            return;
        };
        let Some((t, d)) = self.dev_now(col, shown) else {
            return;
        };
        let r = self.r;
        let how = d.key.as_ref().map(|q| q.how);
        // Ce que couvre son bouton Amount.
        let span = match how {
            Some(How::House(q)) => key_set(&r, t, d.fx, q).map_or(Span::One(false), |s| s.span(q)),
            Some(How::Follow(_)) => Span::Two,
            _ => Span::One(false),
        };
        match k {
            KeyOut::Knob { i, v, done } => {
                self.key_edits(col, shown, &[ear::knob_edit(i, v, span)], done);
            }
            KeyOut::Point {
                amount,
                release,
                done,
            } => {
                let e = [
                    ear::knob_edit(0, amount, span),
                    ear::knob_edit(2, release, span),
                ];
                self.key_edits(col, shown, &e, done);
            }
            KeyOut::Flip => {
                let q = d.key.as_ref();
                let a = q.and_then(|q| match q.how {
                    How::House(k) => key_set(&r, t, d.fx, k).map(|s| s.shown(k)),
                    How::Follow(p) => Some(self.follow_read(t, d.fx, p).amount),
                    How::Pins => None,
                });
                if let (Some(q), Some(a)) = (q, a) {
                    r.xc_undo("CP Session: flip sidechain", || {
                        self.key_edit(t, d.fx, q, KeyEdit::Amount(-a));
                    });
                    self.key_touch(col, shown);
                }
            }
            KeyOut::Listen(on) => {
                if let Some(How::House(q)) = how {
                    r.xc_undo("CP Session: sidechain listen", || {
                        put_key(&r, t, d.fx, q, Field::Listen, f64::from(u8::from(on)));
                    });
                }
            }
            KeyOut::Band(b) => {
                if let Some(How::House(q)) = how {
                    r.xc_undo("CP Session: sidechain band", || {
                        put_key(&r, t, d.fx, q, Field::Band, b as f64);
                    });
                }
            }
            KeyOut::Move(i) => {
                r.xc_undo("CP Session: sidechain target", || match how {
                    Some(How::House(q)) => self.key_target(t, d.fx, q, i + 1),
                    Some(How::Follow(p)) => self.key_follow(t, &d, p, i),
                    _ => {}
                });
                self.ses_strips(true);
            }
            KeyOut::From(i) => {
                let g = (self.ses.key_pop.as_ref()).and_then(|q| q.froms.get(i).cloned());
                if let Some(a) = g.and_then(|g| r.xc_track(&g)) {
                    self.key_from(a, col, shown, None);
                    // Un tiers qui vient de se mettre a suivre : ses
                    // reglages se proposent.
                    if let Some((t, d)) = self.dev_at(col, shown) {
                        if let Some(How::Follow(p)) = d.key.as_ref().map(|q| q.how) {
                            let v = self.follow_moves(t, d.fx, Some(p));
                            if let Some(q) = &mut self.ses.key_pop {
                                q.moves = v;
                            }
                        }
                    }
                }
            }
            KeyOut::Recipe(i) => self.key_recipe(col, shown, i),
            KeyOut::Remove => {
                self.ses.view.pop = None;
                self.ses.view.pop_from = None;
                self.ses_key_close();
                self.ses_key_remove(col, shown);
            }
            KeyOut::Open => r.xc_fx_float(t, d.fx, true),
        }
        // Le panneau relit tout de suite ce qu'il vient de changer.
        if let Some(data) = self.ses_key_data() {
            if let Some(p) = self.ses.view.pop.as_mut() {
                p.set_key(data);
            }
        }
        self.ses.view.mark();
    }

    /// Un autre reglage suit, avec les memes temps.
    fn key_follow(&self, t: Tk, d: &DevAt, old: usize, i: usize) {
        let pair = d.key.as_ref().and_then(|q| q.pair);
        let to = (self.ses.key_pop.as_ref()).and_then(|q| q.moves.get(i));
        let (Some(pair), Some((p, name))) = (pair, to) else {
            return;
        };
        if *p == old {
            return;
        }
        let f = self.follow_read(t, d.fx, old);
        self.follow_stop(t, d.fx, old);
        let f = Follow {
            amount: f.amount.abs().max(0.05) * ear::move_sign(name),
            base: self.key_rest(t, d.fx, *p),
            ..f
        };
        self.follow_start(t, d.fx, *p, pair, &f);
    }

    /// Une recette : un autre de nos effets a la place de celui-la, sur la
    /// meme piste, avec les memes temps.
    fn key_recipe(&mut self, col: usize, shown: usize, i: usize) {
        let r = self.r;
        let Some(rec) = ear::RECIPES.get(i) else {
            return;
        };
        let Some((t, d)) = self.dev_now(col, shown) else {
            return;
        };
        let Some(src) = d.key.as_ref().and_then(|q| q.srcs.first()) else {
            return;
        };
        let was = d.kind.and_then(|k| key_set(&r, t, d.fx, k));
        let id = r.xc_undo("CP Session: sidechain recipe", || {
            if !crate::fxc_soft::delete(&r, t, d.fx) {
                return None;
            }
            let fx = r.xc_fx_add(t, &add_name(rec.kind), Some(d.fx))?;
            for (p, v) in rec.vals {
                r.xc_set(t, fx, *p, *v);
            }
            self.key_connect(src.t, (t, fx), (Some(rec.kind), Ears::House), None, None);
            if let Some(w) = was {
                put_key(&r, t, fx, rec.kind, Field::Attack, w.attack);
                put_key(&r, t, fx, rec.kind, Field::Release, w.release);
                put_key(&r, t, fx, rec.kind, Field::Band, w.band as f64);
            }
            r.xc_fx_guid(t, fx)
        });
        if let (Some(q), Some(id)) = (&mut self.ses.key_pop, id) {
            q.fx = id;
            q.recipe = Some(i);
        }
        self.ses_strips(true);
    }

    /// Les noms des effets qui ont une entree laterale (le menu d'ajout) :
    /// ceux qu'on connait d'avance, ceux qu'on a deja vus.
    pub(crate) fn ses_ears(&self) -> HashSet<String> {
        let known = KNOWN_EARS.iter().map(|s| s.to_string());
        self.ses.ears.iter().cloned().chain(known).collect()
    }
}

/// L'auto-test (la phase Session de `reaper-test`) : un vrai branchement,
/// relu dans REAPER, puis retire et annule.
impl App {
    /// `what` : « a <source> <piste> <autre> » branche, « b ... » (apres
    /// une seconde de lecture) mesure, retire, annule.
    pub(super) fn ses_key_selftest(&mut self, what: &str) -> String {
        use cp_sessionview::Act;
        let r = self.r;
        let w: Vec<&str> = what.split_whitespace().collect();
        let [step, kick, bass, pad] = w[..] else {
            return "key args=0".into();
        };
        self.ses_refresh_tracks();
        self.ses_strips(true);
        let col = |a: &App, g: &str| a.ses.ses.col_of(g);
        let (Some(ck), Some(cb), Some(cp)) = (col(self, kick), col(self, bass), col(self, pad))
        else {
            return "key cols=0".into();
        };
        // Les envois de la source vers `to` : (canaux, MIDI, mode).
        let sends = |to: &str| -> Vec<(i32, i32, i32, i32)> {
            let (Some(a), Some(b)) = (r.xc_track(kick), r.xc_track(to)) else {
                return Vec::new();
            };
            let g = |i: usize, k: &std::ffi::CStr| r.xc_send_get(a, i, k) as i32;
            (r.xc_sends(a).iter().enumerate())
                .filter(|(_, s)| s.dest == b)
                .map(|(i, _)| {
                    (
                        g(i, c"I_SRCCHAN"),
                        g(i, c"I_DSTCHAN"),
                        g(i, c"I_MIDIFLAGS"),
                        g(i, c"I_SENDMODE"),
                    )
                })
                .collect()
        };
        let val = |g: &str, k: &str| r.xc_track(g).map_or(-1.0, |t| r.xc_track_value(t, k)) as i32;
        let pins = |g: &str, fx: usize| {
            let t = r.xc_track(g);
            [2, 3].map(|p| t.and_then(|t| r.xc_fx_pin(t, fx, false, p)).unwrap_or(0))
        };
        let set = |g: &str, fx: usize| {
            let t = r.xc_track(g)?;
            key_set(&r, t, fx, Kind::Compressor)
        };
        let keyed = |a: &App, c: usize, k: usize| {
            let f = a.ses.strips.get(c).and_then(|s| s.fx.get(k));
            f.and_then(|f| f.key.clone())
        };
        let bit = |b: bool| u8::from(b);
        if step == "a" {
            self.ses_act(Act::SidechainNew { col: ck, dest: cb });
            let label = r.xc_undo_label();
            let one = sends(bass);
            let wired = one == [(0, 2, 31, 3)]
                && val(bass, "I_NCHAN") >= 4
                && val(bass, "C_MAINSEND_NCH") == 2
                && pins(bass, 0) == [4, 8]
                && set(bass, 0).is_some_and(|s| s.target == 1);
            let shown = keyed(self, cb, 0).is_some_and(|q| q.name == "CPS key kick")
                && (self.ses.strips[ck].sends.iter()).any(|s| s.key == Some((cb, 0)))
                && self.ses.view.pop.as_ref().is_some_and(|p| p.ctx == POP_KEY);
            self.ses.view.set_strips(&self.ses.strips);
            let round = self.ses.view.loops(cb, ck) && !self.ses.view.loops(ck, cb);
            // Une deuxieme source : sa paire a elle.
            self.ses_act(Act::SidechainNew { col: cp, dest: cb });
            let second = pins(bass, 1) == [16, 32]
                && val(bass, "I_NCHAN") >= 6
                && val(bass, "C_MAINSEND_NCH") == 2;
            // Les tiers : ReaComp (quatre entrees), ReaEQ (deux).
            let mut io = Vec::new();
            if let Some(t) = r.xc_track(pad) {
                for n in ["ReaComp", "ReaEQ"] {
                    let k = r.xc_fx_add(t, n, None);
                    io.push(k.and_then(|k| r.xc_fx_io(t, k)));
                }
            }
            self.ses_strips(true);
            for fx in 0..2 {
                self.ses_act(Act::Sidechain {
                    col: ck,
                    dest: cp,
                    fx,
                    param: None,
                });
            }
            let comp = pins(pad, 0) == [4, 8] && sends(pad).len() == 1;
            let follow = self.dev_now(cp, 1).and_then(|(t, d)| {
                let q = d.key?;
                let How::Follow(p) = q.how else { return None };
                Some((
                    q.pair == Some(2) && on(&r, t, d.fx, p, "mod.active"),
                    p,
                    self.follow_read(t, d.fx, p),
                ))
            });
            return format!(
                "key wired={} shown={} round={} second={} comp={} follow={} | {one:?} n={} main={} pins={:?} set={:?} undo=« {label} » io={io:?} {follow:?}",
                bit(wired),
                bit(shown),
                bit(round),
                bit(second),
                bit(comp),
                bit(follow.is_some_and(|f| f.0)),
                val(bass, "I_NCHAN"),
                val(bass, "C_MAINSEND_NCH"),
                pins(bass, 0),
                set(bass, 0),
            );
        }
        // Ce que la lecture a fait bouger.
        let level = |a: &App, c: usize| keyed(a, c, 0).map_or(0.0, |q| q.level);
        let lev = level(self, cb);
        let source = r.track_peak(kick);
        let moved = self.dev_now(cp, 1).and_then(|(t, d)| {
            let q = d.key?;
            let How::Follow(p) = q.how else { return None };
            Some((r.xc_get(t, d.fx, p) - q.rest).abs())
        });
        // Sans carte son, rien n'arrive.
        let hears = lev > 0.5 && moved.is_some_and(|m| m > 0.1);
        // Le panneau : l'oreille, puis il se ferme et elle se coupe ; le sens
        // retourne, et rendu.
        self.ses_key_open(cb, 0, false);
        self.ses_key_out(Out::Key(KeyOut::Listen(true)));
        let heard = set(bass, 0).is_some_and(|s| s.listen);
        self.ses_key_out(Out::Key(KeyOut::Flip));
        let flip = set(bass, 0).is_some_and(|s| s.amount < 0.0);
        self.ses_key_out(Out::Key(KeyOut::Flip));
        self.ses.view.pop = None;
        self.ses_key_close();
        let ear = heard && flip && set(bass, 0).is_some_and(|s| !s.listen && s.amount > 0.0);
        // Retirer : la cle, puis l'envoi, puisque personne d'autre n'ecoute.
        self.ses_act(Act::KeyRemove { col: cb, fx: 0 });
        let label = r.xc_undo_label();
        let gone = sends(bass).is_empty() && set(bass, 0).is_some_and(|s| s.target == 0);
        // Annuler : tout revient d'un seul pas.
        r.main_on_command(40029);
        let back = sends(bass) == [(0, 2, 31, 3)] && set(bass, 0).is_some_and(|s| s.target == 1);
        // L'envoi que deux effets ecoutent reste tant qu'il en reste un.
        self.ses_strips(true);
        self.ses_act(Act::KeyRemove { col: cp, fx: 0 });
        let kept = sends(pad).len() == 1;
        self.ses_act(Act::KeyRemove { col: cp, fx: 1 });
        let freed = sends(pad).is_empty();
        // Un bouton tourne : un seul pas.
        let knob = |a: &App| a.dev_now(cb, 0).map_or(-1.0, |(t, d)| r.xc_get(t, d.fx, 0));
        let was = knob(self);
        for (i, v) in [0.3, 0.35, 0.4].into_iter().enumerate() {
            self.ses_act(Act::FxKnob {
                col: cb,
                fx: 0,
                p: 0,
                v,
                done: i == 2,
            });
        }
        let turned = (knob(self) - 0.4).abs() < 0.02;
        r.main_on_command(40029);
        let undone = (knob(self) - was).abs() < 1e-3;
        self.ses_strips(true);
        self.ses_act(Act::SendRemove { col: ck, k: 0 });
        let cut = sends(bass).is_empty() && set(bass, 0).is_some_and(|s| s.target == 0);
        format!(
            "key ear={} gone={} back={} kept={} freed={} knob={} cut={} hears={} mute={} source={source:.3} level={lev:.3} moved={:.3} | undo=« {label} » {was:.3}",
            bit(ear),
            bit(gone),
            bit(back),
            bit(kept),
            bit(freed),
            bit(turned && undone),
            bit(cut),
            bit(hears),
            bit(source < 1e-4),
            moved.unwrap_or(-1.0),
        )
    }
}

/// Le nom de pose d'un de nos effets.
fn add_name(kind: Kind) -> String {
    let file = kind.spec().file;
    let stem = file.strip_suffix(".jsfx").unwrap_or(file);
    cp_fxlist::house::find(stem).map_or_else(
        || format!("JS:CP FX Constellation/{file}"),
        |k| cp_fxlist::house::HOUSE[k].add_name(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Chaque effet qui ecoute se pose, et se reconnait une fois pose.
    #[test]
    fn a_house_effect_adds_and_reads_back() {
        for k in cp_fxc::house::ALL {
            let n = add_name(k);
            assert!(n.starts_with("JS:CP FX Constellation/CP_FC_"), "{n}");
            let i = cp_fxlist::house::find(&n).unwrap();
            assert_eq!(Kind::of_name(cp_fxlist::house::HOUSE[i].name), Some(k));
        }
    }
}
