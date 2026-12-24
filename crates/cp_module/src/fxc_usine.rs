//! L'ATELIER DES SONS D'USINE : une recette en texte (`usine/<nom>.txt`)
//! devient un preset. Il ne sert qu'a fabriquer les presets livres
//! (`cp_fxc::factory`), depuis l'auto-test : la recette se monte sur une
//! piste neuve comme l'utilisateur l'aurait fait a la main (la Source, les
//! effets, les formes, les liens, le pad, les macros), puis se capture par le
//! chemin de « Save ». Un preset livre se rappelle donc comme tous les autres.
//!
//! Une ligne par chose :
//! ```text
//! src Shape=0.6; Filter Type=LP24        un reglage de Source (0..1, ou le mot)
//! fx Chorus; Rate=0.5; Mix=40            un effet maison, en ses unites
//! shape 1 Pitch; mode oneshot; ms 90; pol uni; p 0 1 0 -4; p 1 0 0 0
//! link src.Cutoff < S1:0.30 NOTE:0.2:bi  une ou plusieurs sources
//! pad src.Cutoff < x 0.35                la course d'un bord a l'autre
//! macro 1 Bite 0.0
//! at 0.5 0.5                             la place du pad
//! walk 0.12                              il se promene seul, a cette vitesse
//! ```
//! Une cible : `src.<reglage>`, `<Effet>.<reglage>`, `S1.Rate`, `S1.Amount`.
//! Une source : `S1`..`S16`, `M1`..`M8`, `NOTE`, `VEL`, `RAND`, `OCT` ; sa
//! profondeur signee, puis `uni` ou `bi` ; entre crochets, une source sur sa
//! profondeur (`S1:0.2[M2:0.3]`).

use std::collections::BTreeMap;

use cp_fxc::house::Kind;
use cp_fxc::model::{Nav, PState, Src, pkey};
use cp_fxc::slots::{FxKind, Pol, bridge, shapes};
use cp_fxcview::{Act, Ctl};
use cp_ui::Mods;

use crate::App;

/// L'atelier est ouvert : un REAPER a part, lance pour lui (`CP_USINE`).
pub(crate) fn open() -> bool {
    std::env::var("CP_USINE").is_ok()
}

type Res<T> = Result<T, String>;

fn num(s: &str) -> Res<f64> {
    s.trim()
        .parse::<f64>()
        .map_err(|_| format!("not a number: '{s}'"))
}

/// « Rate (Hz) » se nomme « Rate », « Shape Soft-Hard-Tube-Fold » « Shape ».
fn bare(s: &str) -> &str {
    let s = s.split(" (").next().unwrap_or(s).trim();
    match s.rsplit_once(' ') {
        Some((a, b)) if b.contains('-') => a,
        _ => s,
    }
}

fn source(s: &str) -> Res<i32> {
    let n = |s: &str| s.parse::<i32>().ok();
    match s {
        "NOTE" => Ok(231),
        "VEL" => Ok(232),
        "RAND" => Ok(233),
        "OCT" => Ok(234),
        _ => match s.split_at_checked(1) {
            Some(("S", k)) => n(k).filter(|k| (1..=16).contains(k)).map(|k| 300 + k),
            Some(("M", k)) => n(k).filter(|k| (1..=8).contains(k)).map(|k| 210 + k),
            _ => None,
        }
        .ok_or(format!("unknown source '{s}'")),
    }
}

/// `S1:0.3:bi[M2:0.2]`
fn link(s: &str) -> Res<Src> {
    let (own, sub) = match s.split_once('[') {
        Some((a, b)) => (a, Some(b.strip_suffix(']').ok_or("missing ]")?)),
        None => (s, None),
    };
    let mut it = own.split(':');
    let slot = source(it.next().unwrap_or(""))?;
    let mut l = Src::new(slot, num(it.next().ok_or(format!("no depth: '{s}'"))?)?);
    l.pol = match it.next() {
        Some("uni") => Some(Pol::Uni),
        Some("bi") => Some(Pol::Bi),
        Some(x) => return Err(format!("unknown polarity '{x}'")),
        None => None,
    };
    if let Some(b) = sub {
        l.dmods.push(link(b)?);
    }
    Ok(l)
}

impl App {
    /// Monte la recette sur une piste neuve, choisie. Le plan pose ensuite ce
    /// que les liens demandent (le Mod Mix, Notes) : la capture attend.
    pub(crate) fn fxc_usine_build(&mut self, text: &str) -> Res<()> {
        let r = self.r;
        let t = r.xc_insert_track_end().ok_or("no track")?;
        for o in (0..r.xc_track_count()).filter_map(|i| r.xc_track_index(i)) {
            r.xc_set_track_value(o, "I_SELECTED", (o == t) as u8 as f64);
        }
        if self.fxc.win.is_none() {
            self.fxc_open();
        }
        self.fxc.view.patch.on = false;
        let guid = r.xc_guid(t).unwrap_or_default();
        self.fxc_arrive(Some(t), guid);
        self.fxc_act(Act::Click(Ctl::StartSynth, Mods::default()));
        self.fxc_ensure_bridge();
        // Un reglage de CP Source ecrit a l'instant se relit encore a son
        // ancienne valeur : ce que la recette a ecrit, ici.
        let mut written = BTreeMap::new();
        for (n, l) in text.lines().enumerate() {
            let l = l.trim();
            if l.is_empty() || l.starts_with('#') {
                continue;
            }
            self.usine_line(l, &mut written)
                .map_err(|e| format!("line {}: {e}", n + 1))?;
        }
        self.fxc_read_values(true);
        self.fxc_changed();
        self.fxc_apply();
        Ok(())
    }

    fn usine_line(&mut self, l: &str, written: &mut BTreeMap<usize, f64>) -> Res<()> {
        let r = self.r;
        let t = self.fxc_t().ok_or("no track")?;
        let (word, rest) = l.split_once(' ').ok_or("empty line")?;
        let rest = rest.trim();
        match word {
            "src" => {
                for kv in rest.split(';').filter(|x| !x.trim().is_empty()) {
                    let (k, v) = kv.split_once('=').ok_or(format!("no value: '{kv}'"))?;
                    let i = self.usine_param("src", k.trim())?.1;
                    let v = v.trim();
                    let v = match cp_source::enum_names(i)
                        .and_then(|n| n.iter().position(|x| x.eq_ignore_ascii_case(v)))
                    {
                        Some(k) => cp_source::enum_value(i, k).unwrap_or(0.0),
                        None => num(v)?,
                    };
                    let fx = self.fxc_source_fx().ok_or("no source")?;
                    r.xc_set(t, fx, i, v);
                    written.insert(i, v);
                }
            }
            "fx" => {
                let mut it = rest.split(';').map(str::trim);
                let kind = it.next().unwrap_or("");
                // Toujours a la fin, avant le bridge.
                let at = self.fxc.chain.find(FxKind::Bridge);
                self.fxc_insert(&format!("JS:CP FX Constellation/CP_FC_{kind}.jsfx"), at)
                    .ok_or(format!("no effect '{kind}'"))?;
                for kv in it.filter(|x| !x.is_empty()) {
                    let (k, v) = kv.split_once('=').ok_or(format!("no value: '{kv}'"))?;
                    let (fx, p) = self.usine_param(kind, k.trim())?;
                    let k = Kind::of_name(&r.xc_fx_name(t, fx)).ok_or("not ours")?;
                    r.xc_set(t, fx, p, k.norm(p, num(v)?));
                }
            }
            "shape" => {
                let (n, rest) = rest.split_once(' ').ok_or("no name")?;
                let n: u8 = n.parse().map_err(|_| "bad slot")?;
                let (name, body) = rest.split_once(';').ok_or("no shape")?;
                let body: Vec<&str> = body.split(';').map(str::trim).collect();
                let mut s = cp_fxc::mods::shape_of_line(&body.join(";")).ok_or("bad shape")?;
                s.seed = 1000 + u32::from(n);
                if !self.mods_wake(n) {
                    return Err("no shapes".into());
                }
                let fx = self.fxc_ensure_shapes().ok_or("no shapes")?;
                self.shape_put(t, fx, n as usize, &s, true, Some(true));
                let slot = shapes::code(n as usize);
                self.fxc.own.set_shape(slot, s, true);
                self.fxc.own.rename(slot, name.trim());
                self.own_save();
                self.mods_changed();
            }
            "link" => {
                let (to, from) = rest.rsplit_once('<').ok_or("no '<'")?;
                let srcs: Vec<Src> = from
                    .split_whitespace()
                    .map(link)
                    .collect::<Res<Vec<Src>>>()?;
                let first = srcs.first().ok_or("no source")?.clone();
                for s in srcs.iter().filter(|s| (231..=234).contains(&s.slot)) {
                    self.mods_own_note(s.slot);
                }
                let ps = self.usine_target(to, written)?;
                // Un reglage suit le pad OU des sources.
                if ps.sel {
                    return Err(format!("'{to}' is already led"));
                }
                (ps.range, ps.inv) = (first.depth.abs(), first.depth < 0.0);
                (ps.sel, ps.x, ps.y, ps.srcs) = (true, false, false, srcs);
            }
            "pad" => {
                let (to, how) = rest.rsplit_once('<').ok_or("no '<'")?;
                let (axis, d) = how.trim().split_once(' ').ok_or("no range")?;
                let d = num(d)?;
                let ps = self.usine_target(to, written)?;
                if ps.sel {
                    return Err(format!("'{to}' is already led"));
                }
                (ps.range, ps.inv, ps.sel) = (d.abs(), d < 0.0, true);
                (ps.x, ps.y) = (axis.contains('x'), axis.contains('y'));
            }
            "macro" => {
                let mut it = rest.split_whitespace();
                let n: usize = it.next().and_then(|x| x.parse().ok()).ok_or("bad macro")?;
                let name = it.next().ok_or("no name")?.replace('_', " ");
                let v = num(it.next().ok_or("no value")?)?;
                let b = self.fxc_ensure_bridge().ok_or("no bridge")?;
                r.xc_set_raw(t, b, bridge::MACRO_IN + n - 1, v);
                self.fxc.macros[n - 1] = v;
                self.fxc.t.macro_names[n - 1] = name;
            }
            "at" => {
                let (x, y) = rest.split_once(' ').ok_or("no place")?;
                let (x, y) = (num(x)?, num(y)?);
                let p = &mut self.fxc.t.pad;
                (p.x, p.y, p.ax, p.ay) = (x, y, x, y);
            }
            "walk" => {
                let p = &mut self.fxc.t.pad;
                (p.nav, p.nav_on, p.walk_speed) = (Nav::Walk, true, num(rest)?);
            }
            _ => return Err(format!("unknown word '{word}'")),
        }
        Ok(())
    }

    /// Le reglage d'une cible, sa base prise ou il est.
    fn usine_target(&mut self, s: &str, written: &BTreeMap<usize, f64>) -> Res<&mut PState> {
        let (who, what) = s
            .trim()
            .split_once('.')
            .ok_or(format!("bad target '{s}'"))?;
        let (fx, mut p) = self.usine_param(who, what)?;
        if who == "src" {
            p = cp_source::link_target(p);
        }
        let t = self.fxc_t().ok_or("no track")?;
        let key = pkey(&self.fxc.chain.fx[fx].guid, p);
        let base = match (who, written.get(&p)) {
            ("src", Some(v)) => *v,
            _ => self.r.xc_get(t, fx, p),
        };
        let ps = self.fxc.t.param_mut(&key);
        ps.base = base;
        Ok(ps)
    }

    fn usine_param(&self, who: &str, what: &str) -> Res<(usize, usize)> {
        let t = self.fxc_t().ok_or("no track")?;
        let miss = || format!("no control '{who}.{what}'");
        if who == "src" {
            let fx = self.fxc_source_fx().ok_or("no source")?;
            let p = cp_source::PARAMS
                .iter()
                .position(|p| p.0.eq_ignore_ascii_case(what))
                .ok_or_else(miss)?;
            return Ok((fx, p));
        }
        if let Some(n) = who.strip_prefix('S').and_then(|n| n.parse::<usize>().ok()) {
            let fx = self.fxc.chain.find(FxKind::Shapes).ok_or("no shapes")?;
            let f = match what {
                "Rate" => shapes::Field::Rate,
                "Amount" => shapes::Field::Amount,
                "Time" => shapes::Field::Time,
                _ => return Err(miss()),
            };
            return Ok((fx, shapes::p(n, f)));
        }
        let file = format!("CP_FC_{who}.jsfx");
        let fx = (0..self.r.xc_fx_count(t))
            .rev()
            .find(|&i| {
                Kind::of_name(&self.r.xc_fx_name(t, i)).is_some_and(|k| k.spec().file == file)
            })
            .ok_or(format!("no effect '{who}'"))?;
        (0..self.r.xc_param_count(t, fx))
            .find(|&p| bare(&self.r.xc_param_name(t, fx, p)).eq_ignore_ascii_case(what))
            .map(|p| (fx, p))
            .ok_or_else(miss)
    }

    /// Le preset fini, tel que « Save » l'ecrirait.
    pub(crate) fn fxc_usine_text(&mut self) -> Res<String> {
        self.fxc_save_now();
        let p = self.fxc_capture().ok_or("nothing to capture")?;
        Ok(cp_fxc::preset::encode(&p))
    }
}
