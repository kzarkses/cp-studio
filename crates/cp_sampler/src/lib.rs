//! CP Sampler : le kit, sans REAPER (testable).
//!
//! Un kit est une piste qui porte l'effet « CP Sampler »
//! (`cp_module/src/cp_sampler.jsfx`) : 16 pads, chaque reglage d'un pad est
//! un PARAMETRE de l'effet. Ce module sait :
//! - ou vit chaque parametre (son index dans l'effet), sa plage, son defaut ;
//! - ce que la piste garde du kit (`P_EXT:CPS_SAMPLER` : le numero du kit et
//!   le chemin de chaque pad) ;
//! - ce que l'effet lit dans sa boite aux lettres (une ligne par pad charge) ;
//! - les presets : un kit entier, ou les reglages d'un pad ([`preset`]).
//!
//! Plan et etat : `ROADMAP_Sampler.md`.

pub mod mailbox;
pub mod preset;

/// Les pads d'un effet.
pub const PADS: usize = 16;
/// Les parametres d'un pad.
pub const PER_PAD: usize = 15;
/// L'index (0..) du premier parametre du premier pad (`slider5`).
pub const FIRST: usize = 4;
/// La note du premier pad par defaut (C1, la grosse caisse General MIDI).
pub const BASE_NOTE: u8 = 36;

/// Le nom de l'effet a ajouter (`TrackFX_AddByName`).
pub const FX_ADD: &str = "JS:CP_Studio/cp_sampler.jsfx";
/// Le nom sous lequel REAPER le montre (sa ligne `desc:`).
pub const FX_DESC: &str = "CP Sampler";
/// Le fichier de l'effet, sous `Effects/`.
pub const FX_FILE: &str = "CP_Studio/cp_sampler.jsfx";
/// La cle de la piste.
pub const EXT_KEY: &str = "CPS_SAMPLER";

/// Les parametres de l'effet qui ne sont pas ceux d'un pad (index 0..).
pub mod param {
    /// Le numero du kit (le nom de sa boite aux lettres).
    pub const KIT: usize = 0;
    /// Le compteur : l'effet relit sa boite quand il change.
    pub const REV: usize = 1;
    /// La banque (pads 16 * banque ..).
    pub const BANK: usize = 2;
    /// Le gain de l'effet (dB).
    pub const GAIN: usize = 3;
    /// Sorties (ecrites par l'effet) : les pads charges (masque).
    pub const LOADED: usize = 244;
    /// Les pads qui jouent (masque).
    pub const PLAYING: usize = 245;
    /// Le pad en chargement + 1, et sa progression en fraction (0 : rien).
    pub const LOADING: usize = 246;
    /// Les pads dont le fichier n'a pas pu se lire (masque).
    pub const ERRORS: usize = 247;
    /// Le pad de la derniere voix lancee (-1 : aucune).
    pub const LAST_PAD: usize = 248;
    /// Sa position dans le fichier (0..1).
    pub const LAST_POS: usize = 249;
    /// Le compteur de la derniere boite lue.
    pub const MAILBOX: usize = 250;
    /// Le nombre de parametres de l'effet.
    pub const COUNT: usize = 251;
}

/// Les drapeaux d'un pad (son parametre `Flags`).
pub mod flags {
    /// Joue a l'envers.
    pub const REVERSE: u32 = 1;
    /// Tenu : s'eteint au relacher (sinon one-shot).
    pub const GATE: u32 = 2;
    /// Boucle sa plage (tenu).
    pub const LOOP: u32 = 4;
    pub const MUTE: u32 = 8;
    pub const SOLO: u32 = 16;
}

/// Un parametre d'un pad.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum P {
    Key,
    KeyHigh,
    Root,
    Volume,
    Pan,
    Tune,
    Start,
    End,
    Attack,
    Decay,
    Sustain,
    Release,
    Choke,
    Out,
    Flags,
}

impl P {
    pub const ALL: [P; PER_PAD] = [
        P::Key,
        P::KeyHigh,
        P::Root,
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

    /// Son rang dans un pad.
    pub fn k(self) -> usize {
        self as usize
    }

    /// L'index du parametre de l'effet pour le pad `pad` (0..16).
    pub fn index(self, pad: usize) -> usize {
        FIRST + pad * PER_PAD + self.k()
    }

    /// Le pad et le parametre d'un index de l'effet.
    pub fn of_index(i: usize) -> Option<(usize, P)> {
        if !(FIRST..FIRST + PADS * PER_PAD).contains(&i) {
            return None;
        }
        let j = i - FIRST;
        Some((j / PER_PAD, P::ALL[j % PER_PAD]))
    }

    /// Le nom du reglage dans un fichier de preset : stable, jamais son
    /// rang (un reglage ajoute ne decale pas les autres).
    pub fn key(self) -> &'static str {
        match self {
            P::Key => "key",
            P::KeyHigh => "key_high",
            P::Root => "root",
            P::Volume => "volume",
            P::Pan => "pan",
            P::Tune => "tune",
            P::Start => "start",
            P::End => "end",
            P::Attack => "attack",
            P::Decay => "decay",
            P::Sustain => "sustain",
            P::Release => "release",
            P::Choke => "choke",
            P::Out => "out",
            P::Flags => "flags",
        }
    }

    /// Le reglage d'un nom de [`P::key`].
    pub fn from_key(s: &str) -> Option<P> {
        P::ALL.into_iter().find(|p| p.key() == s)
    }

    /// Le pas du curseur de l'effet : deux valeurs a moins d'un demi-pas
    /// l'une de l'autre sont la meme (REAPER peut arrondir ce qu'on ecrit).
    pub fn step(self) -> f64 {
        match self {
            P::Key | P::KeyHigh | P::Root | P::Choke | P::Out | P::Flags => 1.0,
            P::Volume | P::Attack | P::Decay | P::Release => 0.1,
            P::Pan | P::Tune => 0.01,
            P::Start | P::End => 0.0001,
            P::Sustain => 0.001,
        }
    }

    /// Deux valeurs de ce reglage sont-elles la meme (a un demi-pas pres) ?
    pub fn same(self, a: f64, b: f64) -> bool {
        (a - b).abs() <= self.step() * 0.5 + 1e-9
    }

    /// La plage (comme dans l'effet).
    pub fn range(self) -> (f64, f64) {
        match self {
            P::Key | P::KeyHigh | P::Root => (0.0, 127.0),
            P::Volume => (-60.0, 12.0),
            P::Pan => (-1.0, 1.0),
            P::Tune => (-48.0, 48.0),
            P::Start | P::End | P::Sustain => (0.0, 1.0),
            P::Attack => (0.0, 2000.0),
            P::Decay | P::Release => (0.0, 10000.0),
            P::Choke => (0.0, 16.0),
            P::Out => (0.0, 7.0),
            P::Flags => (0.0, 31.0),
        }
    }

    /// La valeur par defaut pour le pad `pad` (de la banque 0).
    pub fn default_for(self, pad: usize) -> f64 {
        match self {
            P::Key | P::KeyHigh | P::Root => (BASE_NOTE as usize + pad) as f64,
            P::End | P::Sustain => 1.0,
            P::Decay => 200.0,
            P::Release => 30.0,
            _ => 0.0,
        }
    }

    /// Une valeur ramenee dans la plage (et au pas entier pour ce qui compte).
    pub fn clamp(self, v: f64) -> f64 {
        let (lo, hi) = self.range();
        let v = if v.is_finite() { v.clamp(lo, hi) } else { lo };
        match self {
            P::Key | P::KeyHigh | P::Root | P::Choke | P::Out | P::Flags => v.round(),
            _ => v,
        }
    }

    /// Le texte d'une valeur.
    pub fn format(self, v: f64) -> String {
        match self {
            P::Key | P::KeyHigh | P::Root => note_name(v.round() as i32),
            P::Volume => {
                if v <= -59.95 {
                    "-inf dB".into()
                } else {
                    format!("{v:+.1} dB")
                }
            }
            P::Pan => {
                if v.abs() < 0.005 {
                    "C".into()
                } else if v < 0.0 {
                    format!("{:.0}L", -v * 100.0)
                } else {
                    format!("{:.0}R", v * 100.0)
                }
            }
            P::Tune => format!("{v:+.2} st"),
            P::Start | P::End => format!("{:.1}%", v * 100.0),
            P::Sustain => format!("{:.0}%", v * 100.0),
            P::Attack | P::Decay | P::Release => {
                if v >= 1000.0 {
                    format!("{:.2} s", v / 1000.0)
                } else {
                    format!("{v:.0} ms")
                }
            }
            P::Choke => {
                if v < 0.5 {
                    "Off".into()
                } else {
                    format!("{v:.0}")
                }
            }
            P::Out => format!("{}/{}", 2 * v.round() as i32 + 1, 2 * v.round() as i32 + 2),
            P::Flags => format!("{}", v as u32),
        }
    }
}

/// Le nom d'une note comme REAPER par defaut : 60 = C4 (la grosse caisse
/// General MIDI, 36, est donc C2).
pub fn note_name(n: i32) -> String {
    const N: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    let n = n.clamp(0, 127);
    format!("{}{}", N[(n % 12) as usize], n / 12 - 1)
}

/// Un pad tel que CP Studio le voit : son fichier, la valeur de ses
/// parametres (lus sur l'effet), le preset de pad pose dessus.
#[derive(Clone, Debug, PartialEq)]
pub struct Pad {
    pub path: Option<String>,
    pub v: [f64; PER_PAD],
    /// Le nom du dernier preset de pad pose ou enregistre (le point d'un
    /// preset modifie se mesure contre lui). Il suit le son d'un pad a
    /// l'autre (echange, copie).
    pub preset: Option<String>,
}

impl Pad {
    pub fn new(pad: usize) -> Pad {
        let mut v = [0.0; PER_PAD];
        for p in P::ALL {
            v[p.k()] = p.default_for(pad);
        }
        Pad {
            path: None,
            v,
            preset: None,
        }
    }

    pub fn get(&self, p: P) -> f64 {
        self.v[p.k()]
    }

    pub fn flags(&self) -> u32 {
        self.get(P::Flags).max(0.0) as u32
    }

    pub fn has(&self, f: u32) -> bool {
        self.flags() & f != 0
    }

    /// Le nom montre : le fichier sans son dossier ni son extension.
    pub fn name(&self) -> Option<String> {
        let p = self.path.as_deref()?;
        let file = p.rsplit(['/', '\\']).next().unwrap_or(p);
        let stem = match file.rfind('.') {
            Some(i) if i > 0 => &file[..i],
            _ => file,
        };
        Some(stem.to_string())
    }

    /// Joue-t-il sur plusieurs notes (chromatique) ?
    pub fn chromatic(&self) -> bool {
        self.get(P::KeyHigh) > self.get(P::Key)
    }
}

/// Le kit : son numero (le nom de sa boite aux lettres), ses pads, son
/// gain, le preset de kit pose dessus.
#[derive(Clone, Debug, PartialEq)]
pub struct Kit {
    pub kid: u32,
    pub pads: Vec<Pad>,
    /// Le gain de l'effet (dB, le parametre [`param::GAIN`]).
    pub gain: f64,
    /// Le nom du dernier preset de kit pose ou enregistre.
    pub preset: Option<String>,
}

impl Kit {
    pub fn new(kid: u32) -> Kit {
        Kit {
            kid,
            pads: (0..PADS).map(Pad::new).collect(),
            gain: 0.0,
            preset: None,
        }
    }

    /// Ce que la piste garde : `v1`, `kid=N`, `kp=preset du kit`, puis
    /// `pad=chemin` par pad charge et `p<pad>=preset du pad`. Une lecture
    /// plus ancienne saute les cles qu'elle ne connait pas.
    pub fn to_ext(&self) -> String {
        let one = |s: &str| s.replace(['\r', '\n'], "");
        let mut s = format!("v1\nkid={}\n", self.kid);
        if let Some(n) = &self.preset {
            s.push_str(&format!("kp={}\n", one(n)));
        }
        for (i, p) in self.pads.iter().enumerate() {
            if let Some(path) = &p.path {
                s.push_str(&format!("{i}={path}\n"));
            }
            if let Some(n) = &p.preset {
                s.push_str(&format!("p{i}={}\n", one(n)));
            }
        }
        s
    }

    /// Relit ce que `to_ext` a ecrit (les parametres restent ceux par defaut :
    /// ils se lisent sur l'effet).
    pub fn from_ext(s: &str) -> Option<Kit> {
        let mut lines = s.lines();
        if lines.next()?.trim() != "v1" {
            return None;
        }
        let mut kit = Kit::new(0);
        for ln in lines {
            if let Some(k) = ln.strip_prefix("kid=") {
                kit.kid = k.trim().parse().ok()?;
            } else if let Some(n) = ln.strip_prefix("kp=") {
                kit.preset = Some(n.to_string()).filter(|n| !n.is_empty());
            } else if let Some((i, v)) = ln.split_once('=') {
                if let Ok(i) = i.parse::<usize>() {
                    if i < PADS && !v.is_empty() {
                        kit.pads[i].path = Some(v.to_string());
                    }
                } else if let Some(Ok(i)) = i.strip_prefix('p').map(str::parse::<usize>) {
                    if i < PADS && !v.is_empty() {
                        kit.pads[i].preset = Some(v.to_string());
                    }
                }
            }
        }
        (kit.kid != 0).then_some(kit)
    }

    /// La boite aux lettres : `pad chemin` par pad charge (le pad compte
    /// depuis 0, banque comprise).
    pub fn mailbox(&self, bank: usize) -> String {
        let mut s = String::new();
        for (i, p) in self.pads.iter().enumerate() {
            if let Some(path) = &p.path {
                // Une ligne par pad : un chemin ne contient jamais de saut de
                // ligne (Windows le refuse), on le garde par prudence.
                let path = path.replace(['\r', '\n'], "");
                s.push_str(&format!("{} {}\n", bank * PADS + i, path));
            }
        }
        s
    }

    /// Copie un pad sur un autre : le son et ses reglages passent, la place
    /// (les notes) de l'arrivee reste. Rend les parametres a ecrire.
    pub fn copy(&mut self, from: usize, to: usize) -> Vec<(usize, f64)> {
        if from == to || from >= PADS || to >= PADS {
            return Vec::new();
        }
        let keep = [P::Key, P::KeyHigh, P::Root];
        let mut n = self.pads[from].clone();
        for p in keep {
            n.v[p.k()] = self.pads[to].get(p);
        }
        self.pads[to] = n;
        P::ALL
            .iter()
            .filter(|p| !keep.contains(p))
            .map(|&p| (p.index(to), self.pads[to].get(p)))
            .collect()
    }

    /// Echange deux pads : le son et ses reglages passent, la place (les
    /// notes) reste. Rend les parametres a ecrire sur l'effet (index, valeur).
    pub fn swap(&mut self, a: usize, b: usize) -> Vec<(usize, f64)> {
        if a == b || a >= PADS || b >= PADS {
            return Vec::new();
        }
        let (pa, pb) = (self.pads[a].clone(), self.pads[b].clone());
        let keep = [P::Key, P::KeyHigh, P::Root];
        let mut na = pb.clone();
        let mut nb = pa.clone();
        for p in keep {
            na.v[p.k()] = pa.get(p);
            nb.v[p.k()] = pb.get(p);
        }
        self.pads[a] = na;
        self.pads[b] = nb;
        let mut w = Vec::new();
        for pad in [a, b] {
            for p in P::ALL {
                if !keep.contains(&p) {
                    w.push((p.index(pad), self.pads[pad].get(p)));
                }
            }
        }
        w
    }
}

/// Un numero de kit tire d'une graine (le temps, un compteur) : 1..2^24-1,
/// exact dans un parametre de l'effet.
pub fn kid_from(seed: u64) -> u32 {
    let mut x = seed ^ 0x9E37_79B9_7F4A_7C15;
    x ^= x >> 33;
    x = x.wrapping_mul(0xFF51_AFD7_ED55_8CCD);
    x ^= x >> 33;
    ((x % 16_777_214) + 1) as u32
}

#[cfg(test)]
mod tests;
