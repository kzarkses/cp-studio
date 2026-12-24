//! Les presets du Sampler, purs : le texte, la comparaison, l'application.
//!
//! - Un preset de KIT : les 16 pads (leur son, tous leurs reglages, le
//!   preset de pad pose sur chacun) et le gain de l'effet. Charge, il pose
//!   tout en un seul pas d'annulation ([`load_kit`]).
//! - Un preset de PAD : les reglages d'un pad, son son en option. Il ne
//!   porte ni la place du pad (ses notes) ni Mute / Solo : pose sur un autre
//!   pad, il en change le son, pas la place ([`PadPreset::applied`]).
//! - Le texte est versionne (`cp_sampler_kit 1`, `cp_sampler_pad 1`), une
//!   cle par ligne, chaque reglage par son nom ([`P::key`]) : une cle
//!   inconnue s'ignore, une cle absente garde le defaut, une valeur hors
//!   plage revient dans la plage. Un son absent du disque garde son chemin :
//!   il se signale ([`KitPreset::missing`]), il ne se perd pas.
//! - Les fichiers : `Data/CP_Studio/sampler/kits/<nom>.txt` et
//!   `Data/CP_Studio/sampler/pads/<nom>.txt` ([`file_name`]) ; la boite aux
//!   lettres de chaque kit est a cote (`sampler/<kit>.txt`). Les presets
//!   d'usine des pads sont ecrits ici, en code ([`factory`]) : aucun fichier
//!   a livrer.

use crate::{Kit, P, PADS, PER_PAD, Pad, flags, param};

/// La premiere ligne d'un preset de kit (le format et sa version).
pub const KIT_HEADER: &str = "cp_sampler_kit 1";
/// La premiere ligne d'un preset de pad.
pub const PAD_HEADER: &str = "cp_sampler_pad 1";
/// Les dossiers, sous `Data/CP_Studio/sampler/`.
pub const KITS_DIR: &str = "kits";
pub const PADS_DIR: &str = "pads";

/// Les drapeaux qui font le son d'un pad (un preset de pad les porte) ;
/// Mute et Solo restent au pad.
pub const SOUND_FLAGS: u32 = flags::REVERSE | flags::GATE | flags::LOOP;

/// Ce qu'un preset de pad enregistre : tout sauf la place (les notes).
pub const PAD_FIELDS: [P; 12] = [
    P::Volume,
    P::Pan,
    P::Tune,
    P::Start,
    P::End,
    P::Attack,
    P::Decay,
    P::Sustain,
    P::Release,
    P::Choke,
    P::Out,
    P::Flags,
];

/// Les mots des drapeaux dans un fichier (lisibles, et un bit deplace un
/// jour ne change pas le sens d'un preset).
const FLAG_WORDS: [(u32, &str); 5] = [
    (flags::REVERSE, "reverse"),
    (flags::GATE, "hold"),
    (flags::LOOP, "loop"),
    (flags::MUTE, "mute"),
    (flags::SOLO, "solo"),
];

fn flags_text(f: u32) -> String {
    let w: Vec<&str> = FLAG_WORDS
        .iter()
        .filter(|(b, _)| f & b != 0)
        .map(|(_, n)| *n)
        .collect();
    if w.is_empty() {
        "none".into()
    } else {
        w.join(" ")
    }
}

/// Des mots (ou un nombre, ecrit a la main) ; les mots inconnus s'ignorent.
fn flags_parse(s: &str) -> Option<f64> {
    if let Ok(n) = s.parse::<f64>() {
        return Some(n);
    }
    let mut f = 0u32;
    for w in s.split([' ', ',', '|']).filter(|w| !w.is_empty()) {
        let w = w.to_ascii_lowercase();
        if let Some((b, _)) = FLAG_WORDS.iter().find(|(_, n)| *n == w) {
            f |= b;
        }
    }
    Some(f64::from(f))
}

/// Le texte d'une valeur : le plus court qui se relit au bit pres.
fn value_text(p: P, v: f64) -> String {
    if p == P::Flags {
        flags_text(v.max(0.0) as u32)
    } else {
        format!("{v}")
    }
}

/// Une valeur lue, ramenee dans la plage ; `None` : illisible (la cle est
/// ignoree, le defaut reste).
fn value_parse(p: P, s: &str) -> Option<f64> {
    let s = s.trim();
    let v = if p == P::Flags {
        flags_parse(s)?
    } else {
        s.parse::<f64>().ok()?
    };
    v.is_finite().then(|| p.clamp(v))
}

/// La plage du gain de l'effet (dB, `slider4`).
const GAIN: (f64, f64) = (-60.0, 12.0);

fn gain_parse(s: &str) -> Option<f64> {
    let v = s.trim().parse::<f64>().ok()?;
    v.is_finite().then(|| v.clamp(GAIN.0, GAIN.1))
}

fn gain_same(a: f64, b: f64) -> bool {
    (a - b).abs() <= 0.05 + 1e-9
}

/// Une ligne de texte : un saut de ligne n'y entre jamais.
fn one_line(s: &str) -> String {
    s.replace(['\r', '\n'], "")
}

/// Deux pads sonnent-ils pareil (le son, chaque reglage a un demi-pas pres) ?
/// Le nom du preset pose n'en fait pas partie.
pub fn same_pad(a: &Pad, b: &Pad) -> bool {
    a.path == b.path
        && P::ALL.iter().all(|&p| {
            if p == P::Flags {
                a.flags() == b.flags()
            } else {
                p.same(a.get(p), b.get(p))
            }
        })
}

// ---------------------------------------------------------------------------
// Le preset de kit
// ---------------------------------------------------------------------------

/// Un kit entier : ses 16 pads (son, reglages, preset de pad) et son gain.
#[derive(Clone, Debug, PartialEq)]
pub struct KitPreset {
    pub gain: f64,
    pub pads: Vec<Pad>,
}

impl Default for KitPreset {
    fn default() -> KitPreset {
        KitPreset {
            gain: 0.0,
            pads: (0..PADS).map(Pad::new).collect(),
        }
    }
}

impl KitPreset {
    /// Le kit tel qu'il est.
    pub fn capture(kit: &Kit) -> KitPreset {
        let mut pads = kit.pads.clone();
        pads.resize_with(PADS, || Pad::new(0));
        for (i, p) in pads.iter_mut().enumerate().skip(kit.pads.len()) {
            *p = Pad::new(i);
        }
        KitPreset {
            gain: kit.gain,
            pads,
        }
    }

    /// Le kit s'est-il eloigne de ce preset (un son, un reglage, le gain) ?
    pub fn differs(&self, kit: &Kit) -> bool {
        !gain_same(self.gain, kit.gain)
            || kit.pads.len() != self.pads.len()
            || self
                .pads
                .iter()
                .zip(&kit.pads)
                .any(|(a, b)| !same_pad(a, b))
    }

    /// Les pads dont le son n'est pas sur le disque (`exists` le dit).
    pub fn missing(&self, exists: impl Fn(&str) -> bool) -> Vec<usize> {
        self.pads
            .iter()
            .enumerate()
            .filter(|(_, p)| p.path.as_deref().is_some_and(|f| !exists(f)))
            .map(|(i, _)| i)
            .collect()
    }
}

/// Le texte d'un preset de kit : l'en-tete, le gain, puis une section
/// `[pad N]` par pad (N de 1 a 16), chaque reglage ecrit.
pub fn encode_kit(pr: &KitPreset) -> String {
    let mut s = String::with_capacity(PADS * 256);
    s.push_str(KIT_HEADER);
    s.push('\n');
    s.push_str(&format!("gain={}\n", pr.gain));
    for (i, pad) in pr.pads.iter().enumerate().take(PADS) {
        s.push_str(&format!("[pad {}]\n", i + 1));
        if let Some(n) = &pad.preset {
            s.push_str(&format!("preset={}\n", one_line(n)));
        }
        if let Some(f) = &pad.path {
            s.push_str(&format!("path={}\n", one_line(f)));
        }
        for p in P::ALL {
            s.push_str(&format!("{}={}\n", p.key(), value_text(p, pad.get(p))));
        }
    }
    s
}

/// Ou en est la lecture d'un preset de kit.
#[derive(Clone, Copy)]
enum Sec {
    Kit,
    Pad(usize),
    /// Une section qu'on ne connait pas : ses lignes s'ignorent.
    Skip,
}

/// Relit un preset de kit ; `None` : ce n'est pas un preset de kit de cette
/// version.
pub fn decode_kit(s: &str) -> Option<KitPreset> {
    let s = s.strip_prefix('\u{feff}').unwrap_or(s);
    let mut lines = s.lines();
    if lines.next()?.trim() != KIT_HEADER {
        return None;
    }
    let mut pr = KitPreset::default();
    let mut sec = Sec::Kit;
    for ln in lines {
        let t = ln.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if t.starts_with('[') {
            sec = t
                .strip_prefix("[pad ")
                .and_then(|r| r.strip_suffix(']'))
                .and_then(|n| n.trim().parse::<usize>().ok())
                .filter(|n| (1..=PADS).contains(n))
                .map_or(Sec::Skip, |n| Sec::Pad(n - 1));
            continue;
        }
        let Some((k, v)) = ln.split_once('=') else {
            continue;
        };
        let k = k.trim();
        match sec {
            Sec::Kit => {
                if k == "gain" {
                    if let Some(g) = gain_parse(v) {
                        pr.gain = g;
                    }
                }
            }
            Sec::Pad(i) => {
                let pad = &mut pr.pads[i];
                match k {
                    "path" => pad.path = Some(v.to_string()).filter(|v| !v.is_empty()),
                    "preset" => {
                        pad.preset = Some(v.trim().to_string()).filter(|v| !v.is_empty());
                    }
                    _ => {
                        if let Some((p, x)) =
                            P::from_key(k).and_then(|p| Some((p, value_parse(p, v)?)))
                        {
                            pad.v[p.k()] = x;
                        }
                    }
                }
            }
            Sec::Skip => {}
        }
    }
    Some(pr)
}

// ---------------------------------------------------------------------------
// Le preset de pad
// ---------------------------------------------------------------------------

/// Les reglages d'un pad (ceux qu'il porte : les autres restent ceux du pad
/// ou il se pose), son son en option.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PadPreset {
    /// Le son ; `None` : le pad garde le sien.
    pub path: Option<String>,
    pub v: [Option<f64>; PER_PAD],
}

impl PadPreset {
    /// Les reglages d'un pad ([`PAD_FIELDS`]), avec son son si `with_sample`.
    pub fn capture(pad: &Pad, with_sample: bool) -> PadPreset {
        let mut v = [None; PER_PAD];
        for p in PAD_FIELDS {
            v[p.k()] = Some(if p == P::Flags {
                f64::from(pad.flags() & SOUND_FLAGS)
            } else {
                pad.get(p)
            });
        }
        PadPreset {
            path: if with_sample { pad.path.clone() } else { None },
            v,
        }
    }

    pub fn get(&self, p: P) -> Option<f64> {
        self.v[p.k()]
    }

    /// Le meme, avec une valeur (les presets d'usine s'ecrivent ainsi).
    pub fn with(mut self, p: P, v: f64) -> PadPreset {
        self.v[p.k()] = Some(p.clamp(v));
        self
    }

    /// Ce que devient `pad` sous ce preset : ses reglages, son son s'il en
    /// porte un ; Mute et Solo du pad restent (et ses notes : un preset de
    /// pad n'en porte jamais).
    pub fn applied(&self, pad: &Pad) -> Pad {
        let mut n = pad.clone();
        for p in PAD_FIELDS {
            let Some(v) = self.get(p) else { continue };
            n.v[p.k()] = if p == P::Flags {
                let keep = pad.flags() & !SOUND_FLAGS;
                f64::from(keep | (v.max(0.0) as u32 & SOUND_FLAGS))
            } else {
                p.clamp(v)
            };
        }
        if self.path.is_some() {
            n.path = self.path.clone();
        }
        n
    }

    /// Le pad s'est-il eloigne de ce preset (ce que le preset porte) ?
    pub fn differs(&self, pad: &Pad) -> bool {
        !same_pad(&self.applied(pad), pad)
    }
}

/// Le texte d'un preset de pad : l'en-tete, le son s'il en porte un, puis
/// les reglages qu'il porte.
pub fn encode_pad(pr: &PadPreset) -> String {
    let mut s = String::with_capacity(512);
    s.push_str(PAD_HEADER);
    s.push('\n');
    if let Some(f) = &pr.path {
        s.push_str(&format!("path={}\n", one_line(f)));
    }
    for p in P::ALL {
        if let Some(v) = pr.get(p) {
            s.push_str(&format!("{}={}\n", p.key(), value_text(p, v)));
        }
    }
    s
}

/// Relit un preset de pad ; les notes (s'il y en a, ecrites a la main) sont
/// ignorees, Mute et Solo aussi.
pub fn decode_pad(s: &str) -> Option<PadPreset> {
    let s = s.strip_prefix('\u{feff}').unwrap_or(s);
    let mut lines = s.lines();
    if lines.next()?.trim() != PAD_HEADER {
        return None;
    }
    let mut pr = PadPreset::default();
    for ln in lines {
        let t = ln.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let Some((k, v)) = ln.split_once('=') else {
            continue;
        };
        let k = k.trim();
        if k == "path" {
            pr.path = Some(v.to_string()).filter(|v| !v.is_empty());
            continue;
        }
        let Some(p) = P::from_key(k).filter(|p| PAD_FIELDS.contains(p)) else {
            continue;
        };
        if let Some(x) = value_parse(p, v) {
            pr.v[p.k()] = Some(if p == P::Flags {
                f64::from(x as u32 & SOUND_FLAGS)
            } else {
                x
            });
        }
    }
    Some(pr)
}

// ---------------------------------------------------------------------------
// Poser un preset
// ---------------------------------------------------------------------------

impl Kit {
    /// Pose un preset de kit : tout change (les sons, les reglages, les
    /// presets des pads, le gain). Rend les parametres a ecrire sur l'effet
    /// (tous).
    pub fn apply_kit(&mut self, pr: &KitPreset, name: &str) -> Vec<(usize, f64)> {
        let mut w = Vec::with_capacity(PADS * PER_PAD + 1);
        self.gain = pr.gain.clamp(GAIN.0, GAIN.1);
        w.push((param::GAIN, self.gain));
        self.pads.resize_with(PADS, || Pad::new(0));
        for (i, dst) in self.pads.iter_mut().enumerate() {
            let mut src = pr.pads.get(i).cloned().unwrap_or_else(|| Pad::new(i));
            for p in P::ALL {
                src.v[p.k()] = p.clamp(src.get(p));
                w.push((p.index(i), src.get(p)));
            }
            *dst = src;
        }
        self.preset = Some(name.to_string());
        w
    }

    /// Pose un preset de pad sur le pad `pad`. Rend les parametres a ecrire
    /// (ceux que le preset porte) et si le son du pad a change.
    pub fn apply_pad(
        &mut self,
        pad: usize,
        pr: &PadPreset,
        name: &str,
    ) -> (Vec<(usize, f64)>, bool) {
        let Some(old) = self.pads.get(pad) else {
            return (Vec::new(), false);
        };
        let mut n = pr.applied(old);
        let paths = n.path != old.path;
        n.preset = Some(name.to_string());
        let w = PAD_FIELDS
            .iter()
            .filter(|p| pr.get(**p).is_some())
            .map(|&p| (p.index(pad), n.get(p)))
            .collect();
        self.pads[pad] = n;
        (w, paths)
    }
}

/// Ce que poser un preset demande a l'hote : REAPER dans le module, un faux
/// dans les tests. L'ordre est la regle : `begin`, les `set`, `keep`, `end`
/// -- UN pas d'annulation ; `end` suit toujours `begin`, meme a vide.
pub trait Host {
    /// Le pas d'annulation s'ouvre. Rend le kit tel qu'il est (pose s'il
    /// n'existait pas) ; `None` : rien ne se fera.
    fn begin(&mut self) -> Option<Kit>;
    /// Un parametre de l'effet.
    fn set(&mut self, index: usize, v: f64);
    /// Le kit a change : la piste le garde ; `paths` : ses sons aussi (la
    /// boite aux lettres, le compteur de l'effet).
    fn keep(&mut self, kit: &Kit, paths: bool);
    /// Le pas d'annulation se ferme, nomme.
    fn end(&mut self, what: &str);
}

/// Charge un preset de kit : tous les reglages et tous les sons, en un seul
/// pas d'annulation. Rend le kit pose (`None` : il n'a pas pu l'etre).
pub fn load_kit(pr: &KitPreset, name: &str, h: &mut impl Host) -> Option<Kit> {
    let what = format!("CP Sampler: kit preset '{name}'");
    let Some(mut kit) = h.begin() else {
        h.end(&what);
        return None;
    };
    for (k, v) in kit.apply_kit(pr, name) {
        h.set(k, v);
    }
    h.keep(&kit, true);
    h.end(&what);
    Some(kit)
}

/// Pose un preset de pad sur le pad `pad`, en un seul pas d'annulation.
pub fn load_pad(pad: usize, pr: &PadPreset, name: &str, h: &mut impl Host) -> Option<Kit> {
    let what = format!("CP Sampler: pad {} preset '{name}'", pad + 1);
    let Some(mut kit) = h.begin().filter(|k| pad < k.pads.len()) else {
        h.end(&what);
        return None;
    };
    let (w, paths) = kit.apply_pad(pad, pr, name);
    for (k, v) in w {
        h.set(k, v);
    }
    h.keep(&kit, paths);
    h.end(&what);
    Some(kit)
}

// ---------------------------------------------------------------------------
// Les noms, les listes, l'usine
// ---------------------------------------------------------------------------

/// Un nom de preset sur pour un fichier : ce que Windows refuse devient
/// « _ », sans espace ni point au bout (Windows les retire), 64 signes au
/// plus. Vide : pas de nom.
pub fn clean_name(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"/\\|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .take(64)
        .collect();
    s.trim().trim_end_matches(['.', ' ']).to_string()
}

/// Le fichier d'un preset (dans son dossier).
pub fn file_name(name: &str) -> String {
    format!("{}.txt", clean_name(name))
}

/// Le nom d'un preset d'apres son fichier ; `None` : pas un preset.
pub fn name_of(file: &str) -> Option<String> {
    let stem = file
        .strip_suffix(".txt")
        .or_else(|| file.strip_suffix(".TXT"))?;
    (!stem.trim().is_empty()).then(|| stem.to_string())
}

/// Les presets a montrer : ceux de l'utilisateur (dans l'ordre donne), puis
/// ceux d'usine qu'aucun des siens ne cache. (nom, d'usine)
pub fn list<'a>(
    user: &[String],
    factory: impl IntoIterator<Item = &'a str>,
) -> Vec<(String, bool)> {
    let mut v: Vec<(String, bool)> = user.iter().map(|n| (n.clone(), false)).collect();
    for n in factory {
        if !user.iter().any(|u| u.eq_ignore_ascii_case(n)) {
            v.push((n.to_string(), true));
        }
    }
    v
}

/// [`list`] des presets de pad (les kits d'usine sont dans `cp_drums`).
pub fn pad_list(user: &[String]) -> Vec<(String, bool)> {
    list(user, factory().iter().map(|(n, _)| *n))
}

/// Le preset d'apres (`dir` > 0) ou d'avant dans une liste qui boucle ;
/// sans preset courant : le premier, ou le dernier.
pub fn step<S: AsRef<str>>(list: &[S], cur: Option<&str>, dir: i32) -> Option<usize> {
    let n = list.len() as i64;
    if n == 0 {
        return None;
    }
    let at = cur.and_then(|c| list.iter().position(|s| s.as_ref() == c));
    Some(match (at, dir >= 0) {
        (None, true) => 0,
        (None, false) => n as usize - 1,
        (Some(i), _) => (i as i64 + if dir >= 0 { 1 } else { -1 }).rem_euclid(n) as usize,
    })
}

/// Les presets d'usine des pads : des formes qui vont a tout son. Ils ne
/// touchent ni au volume, ni au panoramique, ni a la plage jouee, ni a la
/// sortie (sauf Init, qui remet le pad a zero, et Chop, qui met les
/// tranches dans un groupe d'etouffement).
pub fn factory() -> Vec<(&'static str, PadPreset)> {
    // L'enveloppe et le mode : ce qui fait la forme d'un son.
    let shape = |a: f64, d: f64, s: f64, r: f64, f: u32| {
        PadPreset::default()
            .with(P::Attack, a)
            .with(P::Decay, d)
            .with(P::Sustain, s)
            .with(P::Release, r)
            .with(P::Flags, f64::from(f))
    };
    let mut init = PadPreset::default();
    for p in PAD_FIELDS {
        init = init.with(p, p.default_for(0));
    }
    vec![
        // Le pad tel qu'il est ne : plein, sans forme.
        ("Init", init),
        // Court et sec : l'attaque, puis plus rien en 180 ms.
        ("Pluck", shape(0.0, 180.0, 0.0, 40.0, 0)),
        // Tenu tant que la touche l'est, une longue queue au relacher.
        ("Long", shape(10.0, 200.0, 1.0, 2500.0, flags::GATE)),
        // A l'envers, une attaque douce (la fin du son arrive d'abord).
        ("Reverse", shape(20.0, 200.0, 1.0, 30.0, flags::REVERSE)),
        // Une tranche : joue tant qu'on tient, coupee net, et les autres
        // tranches du groupe 1 se coupent entre elles.
        (
            "Chop",
            shape(0.0, 200.0, 1.0, 8.0, flags::GATE).with(P::Choke, 1.0),
        ),
        // Monte lentement, tenu, s'eteint lentement.
        ("Swell", shape(800.0, 200.0, 1.0, 1200.0, flags::GATE)),
        // Boucle Start..End tant qu'on tient.
        (
            "Loop",
            shape(5.0, 200.0, 1.0, 150.0, flags::GATE | flags::LOOP),
        ),
        ("Octave down", PadPreset::default().with(P::Tune, -12.0)),
        ("Octave up", PadPreset::default().with(P::Tune, 12.0)),
    ]
}

/// Un preset d'usine par son nom.
pub fn factory_preset(name: &str) -> Option<PadPreset> {
    factory()
        .into_iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, p)| p)
}

#[cfg(test)]
#[path = "preset_tests.rs"]
mod tests;
