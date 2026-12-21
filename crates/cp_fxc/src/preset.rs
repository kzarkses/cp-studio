//! Les presets et les snapshots de FX Constellation.
//!
//! - Un **preset** dit tout ce qu'on entend sur la piste. Depuis la version 2
//!   (2026-11-25), c'est la chaine telle que REAPER la range ([`crate::chain`]
//!   : chaque effet, son etat entier, les donnees des JSFX, l'ordre, les
//!   liens), l'etat de la piste (`CPS_FXC`) et ses cles (`FXC_ROUTES`, les
//!   reglages ranges du Sound Gen...). La version 1 refaisait chaque effet
//!   par son nom ; elle se lit encore. Il vit dans un fichier a lui
//!   (`<ressources>/CP_Studio/FX Constellation/<nom>.fxc`).
//! - Un **snapshot** est le mapping et le pad, rangé DANS un preset : il ne
//!   touche que les effets qu'il connait (par leur nom).
//!
//! Ce qu'on garde d'un parametre est la BASE (l'ancre), jamais la valeur
//! jouee : sinon le decalage du pad se cuit et le son derive a chaque aller
//! retour.

use std::collections::BTreeMap;

use crate::model::{PState, Pad, Track, pkey, split_pkey};
use crate::store::{decode_pad, decode_param, encode_pad, encode_param};

const HEADER: &str = "cps_fxc_preset 2";
const HEADER_V1: &str = "cps_fxc_preset 1";

/// Un effet de la chaine d'un preset.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PresetFx {
    /// Le nom montre (`TrackFX_GetFXName`).
    pub name: String,
    /// Le nom d'origine (`fx_name`), celui que `TrackFX_AddByName` reconnait.
    pub ident: String,
    /// Le nom donne par l'utilisateur (vide : aucun).
    pub renamed: String,
    pub enabled: bool,
    pub detached: bool,
    /// Le preset de l'effet (`TrackFX_GetPreset`).
    pub preset: String,
    /// L'etat entier : (`vst_chunk` | `clap_chunk`, donnees).
    pub chunk: Option<(String, String)>,
    /// Toutes les valeurs, normalisees (le repli sans etat).
    pub raw: Vec<f64>,
    /// Ce que portent ses parametres (par indice), avec leur nom.
    pub params: BTreeMap<usize, (String, PState)>,
}

/// Un snapshot : le mapping et le pad.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub pad: Pad,
    pub macros: [f64; 8],
    pub macro_names: [String; 8],
    /// Les effets qu'il connait (par nom) et leur contournement.
    pub fx: Vec<(String, bool)>,
    /// « nom de l'effet||nom du parametre » → ce qu'il porte.
    pub params: BTreeMap<String, PState>,
    /// Les reglages de la banque locale (normalises), s'il y en avait une :
    /// un snapshot d'avant les formes (le module les rend aux formes qui ont
    /// pris ses slots, `mods::CODES_KEY`).
    pub bank: Option<Vec<f64>>,
    /// Les formes de la piste : (source 301..316, texte de la forme sur une
    /// ligne, `mods::shape_line`).
    pub shapes: BTreeMap<i32, String>,
    /// Les reglages internes menes par des sources (comme le preset).
    pub internal: BTreeMap<(String, usize), PState>,
}

/// Un preset.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Preset {
    pub pad: Pad,
    pub macros: [f64; 8],
    pub macro_names: [String; 8],
    pub fx: Vec<PresetFx>,
    /// Le Sound Gen : allume, et ses valeurs normalisees.
    pub sg: Option<(bool, Vec<f64>)>,
    pub seq: Option<Vec<f64>>,
    pub bank: Option<Vec<f64>>,
    /// Les liens internes (`FXC_ROUTES`).
    pub routes: String,
    /// Les reglages des effets internes menes par des sources : (genre,
    /// indice) → ce qu'ils portent ([`Internals`]).
    pub internal: BTreeMap<(String, usize), PState>,
    pub snapshots: BTreeMap<String, Snapshot>,
    /// La chaine de la piste, ligne par ligne ([`crate::chain::chain_lines`]).
    /// Presente : le rappel est exact ; absente : un preset de version 1.
    pub chain: Option<Vec<String>>,
    /// L'etat de la piste (`store::encode`), tel quel.
    pub state: Option<String>,
    /// Les cles de piste qui vont avec (`FXC_ROUTES`, `CP_FXC_detached`,
    /// les reglages ranges).
    pub exts: BTreeMap<String, String>,
}

/// Une valeur sur une ligne.
fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c => o.push(c),
        }
    }
    o
}

fn unesc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            o.push(c);
            continue;
        }
        match it.next() {
            Some('n') => o.push('\n'),
            Some('r') => o.push('\r'),
            Some('t') => o.push('\t'),
            Some(x) => o.push(x),
            None => o.push('\\'),
        }
    }
    o
}

fn list(v: &[f64]) -> String {
    v.iter()
        .map(|x| {
            let s = format!("{x:.6}");
            let s = s.trim_end_matches('0').trim_end_matches('.');
            if s.is_empty() || s == "-0" {
                "0".to_string()
            } else {
                s.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(",")
}

fn unlist(s: &str) -> Vec<f64> {
    s.split(',').filter_map(|x| x.trim().parse().ok()).collect()
}

fn clean(s: &str) -> String {
    s.replace(['\t', '\n', '\r'], " ")
}

fn encode_macros(out: &mut Vec<String>, pre: &str, v: &[f64; 8], names: &[String; 8]) {
    for i in 0..8 {
        out.push(format!(
            "{pre}macro {} {:.6}\t{}",
            i + 1,
            v[i],
            clean(&names[i])
        ));
    }
}

fn decode_macro(rest: &str, v: &mut [f64; 8], names: &mut [String; 8]) {
    let (head, name) = rest.split_once('\t').unwrap_or((rest, ""));
    let mut it = head.split_whitespace();
    let (Some(n), Some(x)) = (it.next(), it.next()) else {
        return;
    };
    if let (Ok(n), Ok(x)) = (n.parse::<usize>(), x.parse::<f64>()) {
        if (1..=8).contains(&n) {
            v[n - 1] = x.clamp(0.0, 1.0);
            names[n - 1] = name.to_string();
        }
    }
}

pub fn encode(p: &Preset) -> String {
    let mut out = vec![HEADER.to_string(), format!("pad {}", encode_pad(&p.pad))];
    encode_macros(&mut out, "", &p.macros, &p.macro_names);
    for (i, f) in p.fx.iter().enumerate() {
        out.push(format!(
            "fx {i} enabled={} detached={}",
            f.enabled as u8, f.detached as u8
        ));
        out.push(format!("fx.name {i}\t{}", clean(&f.name)));
        out.push(format!("fx.ident {i}\t{}", clean(&f.ident)));
        if !f.renamed.is_empty() {
            out.push(format!("fx.renamed {i}\t{}", clean(&f.renamed)));
        }
        if !f.preset.is_empty() {
            out.push(format!("fx.preset {i}\t{}", clean(&f.preset)));
        }
        if let Some((k, d)) = &f.chunk {
            out.push(format!("fx.chunk {i} {k}\t{}", clean(d)));
        }
        if !f.raw.is_empty() {
            out.push(format!("fx.raw {i}\t{}", list(&f.raw)));
        }
        for (pi, (name, ps)) in &f.params {
            let e = encode_param("_", ps);
            let rest = e.trim_start_matches("p _ ");
            out.push(format!("fx.p {i} {pi}\t{}\t{rest}", clean(name)));
        }
    }
    if let Some((on, v)) = &p.sg {
        out.push(format!("sg {}\t{}", *on as u8, list(v)));
    }
    if let Some(v) = &p.seq {
        out.push(format!("seq\t{}", list(v)));
    }
    if let Some(v) = &p.bank {
        out.push(format!("bank\t{}", list(v)));
    }
    if !p.routes.is_empty() {
        out.push(format!("routes\t{}", clean(&p.routes)));
    }
    for ((k, i), ps) in &p.internal {
        let e = encode_param("_", ps);
        let rest = e.trim_start_matches("p _ ");
        out.push(format!("int {k} {i}\t{rest}"));
    }
    for (name, s) in &p.snapshots {
        out.push(format!("snap\t{}", clean(name)));
        out.push(format!("snap.pad {}", encode_pad(&s.pad)));
        encode_macros(&mut out, "snap.", &s.macros, &s.macro_names);
        for (n, by) in &s.fx {
            out.push(format!("snap.fx {}\t{}", *by as u8, clean(n)));
        }
        for (k, ps) in &s.params {
            let e = encode_param("_", ps);
            let rest = e.trim_start_matches("p _ ");
            out.push(format!("snap.p\t{}\t{rest}", clean(k)));
        }
        if let Some(v) = &s.bank {
            out.push(format!("snap.bank\t{}", list(v)));
        }
        for (code, line) in &s.shapes {
            out.push(format!("snap.shape {code}\t{}", clean(line)));
        }
        for ((k, i), ps) in &s.internal {
            let e = encode_param("_", ps);
            let rest = e.trim_start_matches("p _ ");
            out.push(format!("snap.int {k} {i}\t{rest}"));
        }
    }
    for (k, v) in &p.exts {
        out.push(format!("ext {}\t{}", clean(k).replace(' ', "_"), esc(v)));
    }
    // Les blocs en dernier : « state N » puis N lignes telles quelles.
    if let Some(s) = &p.state {
        let lines: Vec<&str> = s.lines().collect();
        out.push(format!("state {}", lines.len()));
        out.extend(lines.iter().map(|l| l.to_string()));
    }
    if let Some(c) = &p.chain {
        out.push(format!("chain {}", c.len()));
        out.extend(c.iter().map(|l| l.replace(['\r', '\n'], "")));
    }
    out.join("\n")
}

pub fn decode(s: &str) -> Option<Preset> {
    let mut lines = s.lines();
    let head = lines.next()?.trim();
    if head != HEADER && head != HEADER_V1 {
        return None;
    }
    let mut p = Preset::default();
    let mut snap: Option<(String, Snapshot)> = None;
    let fx_at = |p: &mut Preset, i: usize| -> Option<usize> {
        if i > 4096 {
            return None;
        }
        while p.fx.len() <= i {
            p.fx.push(PresetFx::default());
        }
        Some(i)
    };
    while let Some(l) = lines.next() {
        let l = l.trim_end_matches('\r');
        let (head, tail) = l.split_once('\t').unwrap_or((l, ""));
        let mut w = head.split_whitespace();
        let what = w.next().unwrap_or("");
        let idx =
            |w: &mut std::str::SplitWhitespace<'_>| w.next().and_then(|x| x.parse::<usize>().ok());
        match what {
            "pad" => p.pad = decode_pad(head.trim_start_matches("pad").trim()),
            "macro" => decode_macro(
                l.trim_start_matches("macro "),
                &mut p.macros,
                &mut p.macro_names,
            ),
            "fx" => {
                if let Some(i) = idx(&mut w).and_then(|i| fx_at(&mut p, i)) {
                    for kv in w {
                        match kv {
                            "enabled=1" => p.fx[i].enabled = true,
                            "detached=1" => p.fx[i].detached = true,
                            _ => {}
                        }
                    }
                }
            }
            "fx.name" | "fx.ident" | "fx.renamed" | "fx.preset" | "fx.raw" => {
                if let Some(i) = idx(&mut w).and_then(|i| fx_at(&mut p, i)) {
                    let f = &mut p.fx[i];
                    match what {
                        "fx.name" => f.name = tail.to_string(),
                        "fx.ident" => f.ident = tail.to_string(),
                        "fx.renamed" => f.renamed = tail.to_string(),
                        "fx.preset" => f.preset = tail.to_string(),
                        _ => f.raw = unlist(tail),
                    }
                }
            }
            "fx.chunk" => {
                if let (Some(i), Some(k)) = (idx(&mut w), w.next()) {
                    if let Some(i) = fx_at(&mut p, i) {
                        p.fx[i].chunk = Some((k.to_string(), tail.to_string()));
                    }
                }
            }
            "fx.p" => {
                let (Some(i), Some(pi)) = (idx(&mut w), idx(&mut w)) else {
                    continue;
                };
                let Some(i) = fx_at(&mut p, i) else { continue };
                let (name, rest) = tail.split_once('\t').unwrap_or((tail, ""));
                if let Some((_, ps)) = decode_param(&format!("_ {rest}")) {
                    p.fx[i].params.insert(pi, (name.to_string(), ps));
                }
            }
            "sg" => {
                let on = w.next() == Some("1");
                p.sg = Some((on, unlist(tail)));
            }
            "seq" => p.seq = Some(unlist(tail)),
            "bank" => p.bank = Some(unlist(tail)),
            "routes" => p.routes = tail.to_string(),
            "ext" => {
                if let Some(k) = w.next() {
                    p.exts.insert(k.to_string(), unesc(tail));
                }
            }
            "state" | "chain" => {
                // Un bloc : les N lignes suivantes, telles quelles.
                let n = idx(&mut w).unwrap_or(0);
                let block: Vec<String> = lines
                    .by_ref()
                    .take(n)
                    .map(|x| x.trim_end_matches('\r').to_string())
                    .collect();
                if what == "state" {
                    p.state = Some(block.join("\n"));
                } else {
                    p.chain = Some(block);
                }
            }
            "int" | "snap.int" => {
                let (Some(k), Some(i)) = (w.next(), idx(&mut w)) else {
                    continue;
                };
                if let Some((_, ps)) = decode_param(&format!("_ {tail}")) {
                    let key = (k.to_string(), i);
                    if what == "int" {
                        p.internal.insert(key, ps);
                    } else if let Some((_, s)) = snap.as_mut() {
                        s.internal.insert(key, ps);
                    }
                }
            }
            "snap" => {
                if let Some((n, s)) = snap.take() {
                    p.snapshots.insert(n, s);
                }
                snap = Some((tail.to_string(), Snapshot::default()));
            }
            "snap.shape" => {
                if let (Some((_, s)), Some(code)) =
                    (snap.as_mut(), w.next().and_then(|x| x.parse::<i32>().ok()))
                {
                    s.shapes.insert(code, tail.to_string());
                }
            }
            "snap.pad" | "snap.macro" | "snap.fx" | "snap.p" | "snap.bank" => {
                let Some((_, s)) = snap.as_mut() else {
                    continue;
                };
                match what {
                    "snap.pad" => s.pad = decode_pad(head.trim_start_matches("snap.pad").trim()),
                    "snap.macro" => decode_macro(
                        l.trim_start_matches("snap.macro "),
                        &mut s.macros,
                        &mut s.macro_names,
                    ),
                    "snap.fx" => s.fx.push((tail.to_string(), w.next() == Some("1"))),
                    "snap.p" => {
                        let (k, rest) = tail.split_once('\t').unwrap_or((tail, ""));
                        if let Some((_, ps)) = decode_param(&format!("_ {rest}")) {
                            s.params.insert(k.to_string(), ps);
                        }
                    }
                    _ => s.bank = Some(unlist(tail)),
                }
            }
            _ => {}
        }
    }
    if let Some((n, s)) = snap.take() {
        p.snapshots.insert(n, s);
    }
    Some(p)
}

/// Les effets internes d'une piste dont un snapshot (ou un preset v1) garde
/// les reglages menes : le GUID de chacun (aucun : il n'y est pas). Les GUID
/// changent d'une piste ou d'un rappel a l'autre ; le snapshot les range par
/// genre (« sg », « seq », « source », « notes », « bank », « bridge »,
/// « shapes »).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Internals {
    pub sg: Option<String>,
    pub seq: Option<String>,
    /// CP Source, l'instrument de la WorkStation.
    pub source: Option<String>,
    /// « FX Constellation - Notes » : les reglages des enveloppes ENV 1-4.
    pub notes: Option<String>,
    pub bank: Option<String>,
    pub bridge: Option<String>,
    /// « FX Constellation - Shapes » : les reglages des formes.
    pub shapes: Option<String>,
}

impl Internals {
    /// (genre, GUID) de chaque effet interne.
    fn kinds(&self) -> [(&'static str, Option<&str>); 7] {
        [
            ("sg", self.sg.as_deref()),
            ("seq", self.seq.as_deref()),
            ("source", self.source.as_deref()),
            ("notes", self.notes.as_deref()),
            ("bank", self.bank.as_deref()),
            ("bridge", self.bridge.as_deref()),
            ("shapes", self.shapes.as_deref()),
        ]
    }
}

/// Les reglages des effets internes menes (par une source, ou par un axe du
/// pad), par genre d'effet.
pub fn internal_capture(t: &Track, fx: &Internals) -> BTreeMap<(String, usize), PState> {
    let kinds = fx.kinds();
    let mut out = BTreeMap::new();
    for (k, ps) in &t.params {
        // Mene : une source, ou le pad seul sur un axe.
        let led = (ps.sel && !ps.srcs.is_empty()) || ps.pad_drives();
        if !led {
            continue;
        }
        let Some((fg, i)) = split_pkey(k) else {
            continue;
        };
        if let Some((kind, _)) = kinds.iter().find(|(_, g)| *g == Some(fg)) {
            out.insert((kind.to_string(), i), ps.clone());
        }
    }
    out
}

/// Rend a la piste ce qu'un snapshot dit des effets internes : ce qu'ils
/// portaient s'en va, puis chaque reglage retrouve son effet par son genre.
/// Un genre inconnu, ou un effet absent de la piste, ne se pose nulle part
/// (jamais sur un autre effet).
pub fn internal_restore(t: &mut Track, fx: &Internals, int: &BTreeMap<(String, usize), PState>) {
    internal_restore_with(t, fx, int, &|_, _| None);
}

/// [`internal_restore`], et un reglage du Sound Gen (« sg ») sur une piste
/// convertie (CP Source, plus de Sound Gen) : il part sur sa cible de CP
/// Source (`convert::sg_param_target`), ses profondeurs a l'echelle ; sa
/// base est la valeur que la cible a (`base(genre, curseur)`, « source »),
/// sinon la sienne. Un temps d'une enveloppe ENV 2-4 ne va nulle part (sa
/// forme le dessine). Une piste qui garde son Sound Gen (contourne) le lui
/// rend.
pub fn internal_restore_with(
    t: &mut Track,
    fx: &Internals,
    int: &BTreeMap<(String, usize), PState>,
    base: &dyn Fn(&str, usize) -> Option<f64>,
) {
    use crate::convert::{Target, sg_param_target, sg_remap_state};
    let kinds = fx.kinds();
    let ours: Vec<&str> = kinds.iter().filter_map(|(_, g)| *g).collect();
    t.params
        .retain(|k, _| split_pkey(k).is_none_or(|(fg, _)| !ours.contains(&fg)));
    let guid = |kind: &str| kinds.iter().find(|(k, _)| *k == kind).and_then(|(_, g)| *g);
    for ((kind, i), ps) in int {
        if kind == "sg" && fx.sg.is_none() {
            let (k2, j) = match sg_param_target(*i) {
                Target::Source(j) => ("source", j),
                Target::Drop => continue,
            };
            let Some(g) = guid(k2) else { continue };
            let b = base(k2, j).unwrap_or(ps.base);
            let key = pkey(g, j);
            // Deja posee (un reglage du meme genre) : la premiere reste.
            t.params
                .entry(key)
                .or_insert_with(|| sg_remap_state(ps, *i, b));
            continue;
        }
        if let Some(g) = guid(kind) {
            t.params.insert(pkey(g, *i), ps.clone());
        }
    }
}

/// Les sources qu'un preset lit : les liens des parametres suivis (ses
/// effets, ses reglages internes, ceux de ses snapshots, liens sur liens
/// compris) et les axes de ses pads. Triees, sans doublon. (Une conversion
/// du Sound Gen en fait les formes des enveloppes qu'il lira.)
pub fn preset_sources(p: &Preset) -> Vec<i32> {
    fn walk(s: &crate::model::Src, out: &mut Vec<i32>) {
        out.push(s.slot);
        for d in &s.dmods {
            walk(d, out);
        }
    }
    fn state(ps: &PState, out: &mut Vec<i32>) {
        if ps.sel {
            for s in &ps.srcs {
                walk(s, out);
            }
        }
    }
    // Un axe du pad a 0 n'est mene par rien.
    fn axes(pad: &Pad, out: &mut Vec<i32>) {
        out.extend([pad.src_x, pad.src_y].into_iter().filter(|&c| c != 0));
    }
    let mut out = Vec::new();
    for f in &p.fx {
        for (_, ps) in f.params.values() {
            state(ps, &mut out);
        }
    }
    for ps in p.internal.values() {
        state(ps, &mut out);
    }
    axes(&p.pad, &mut out);
    for s in p.snapshots.values() {
        for ps in s.params.values().chain(s.internal.values()) {
            state(ps, &mut out);
        }
        axes(&s.pad, &mut out);
    }
    out.sort();
    out.dedup();
    out
}

/// Un snapshot d'avant le 2026-12-20 rangeait CP Source comme un effet de
/// l'utilisateur, par son nom (« CLAPi: CP Source (CP Studio)||Shape ») :
/// ses reglages menes, par indice, d'apres `names`, les noms des
/// parametres de la CP Source de la piste (jamais ses boites aux lettres,
/// que ROLL a pu tirer). Vide quand le snapshot la range par genre
/// (« source »).
pub fn legacy_source(s: &Snapshot, names: &[String]) -> BTreeMap<usize, PState> {
    if s.internal.keys().any(|(k, _)| k == "source") {
        return BTreeMap::new();
    }
    let Some(label) =
        s.fx.iter()
            .map(|f| f.0.as_str())
            .find(|l| crate::slots::is_source(l))
    else {
        return BTreeMap::new();
    };
    names
        .iter()
        .enumerate()
        .filter(|(i, _)| crate::slots::source_modulable(*i))
        .filter_map(|(i, nm)| {
            s.params
                .get(&format!("{label}||{nm}"))
                .map(|ps| (i, ps.clone()))
        })
        .collect()
}

/// Le prochain nom libre « Snapshot<N> » (calcule au clic : « + » ne doit
/// jamais ecraser un snapshot).
pub fn next_snapshot_name(p: &Preset) -> String {
    let n = p
        .snapshots
        .keys()
        .filter_map(|k| k.strip_prefix("Snapshot")?.parse::<u32>().ok())
        .max()
        .unwrap_or(0);
    format!("Snapshot{}", n + 1)
}

/// Un nom de fichier sur pour un nom de preset.
pub fn file_name(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || " -_.()'".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!("{}.fxc", s.trim())
}
