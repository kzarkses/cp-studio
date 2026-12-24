//! Les kits d'usine du Sampler.
//!
//! Six batteries SYNTHETISEES par notre code ([`kits`]) : rien a telecharger,
//! aucune licence, le meme rendu a chaque fois. Deux batteries ENREGISTREES,
//! dans le domaine public (CC0), livrees en fichiers : `kits/` a cote de ce
//! code (`SOURCES.txt` dit d'ou vient chaque coup), posees par l'installation.
//!
//! - Un kit = seize coups, toujours aux memes places ([`Role`]) : un motif
//!   ecrit sur l'un se joue sur les autres.
//! - Un coup rendu commence sans silence, finit a zero, a une crete bornee et
//!   un niveau percu fixe par sa place ([`Role::level`]) : la balance d'un kit
//!   est faite, et les kits se valent.
//! - Les fichiers se font a la demande ([`files`]).
//!
//! Pur, sans REAPER : le module dit ou est le dossier.

mod dsp;
pub mod files;
pub mod kits;
pub mod measure;
mod preset;
mod voice;
pub mod wav;

pub use dsp::SR;
pub use preset::preset;

/// La version des recettes : elle change des qu'un coup change, et les
/// fichiers deja faits se refont.
pub const VERSION: u32 = 1;

/// Les places d'un kit, dans l'ordre des pads (notes 36 a 51).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Role {
    Kick,
    Rim,
    Snare,
    Clap,
    /// La seconde frappe du contretemps : un claquement de doigts, une autre
    /// caisse claire.
    Backbeat,
    LowTom,
    ClosedHat,
    /// La percussion grave.
    Low,
    PedalHat,
    MidTom,
    OpenHat,
    /// La percussion qui tinte.
    Bell,
    /// Ce qui se secoue.
    Shake,
    Crash,
    HighTom,
    Ride,
}

impl Role {
    pub const ALL: [Role; 16] = [
        Role::Kick,
        Role::Rim,
        Role::Snare,
        Role::Clap,
        Role::Backbeat,
        Role::LowTom,
        Role::ClosedHat,
        Role::Low,
        Role::PedalHat,
        Role::MidTom,
        Role::OpenHat,
        Role::Bell,
        Role::Shake,
        Role::Crash,
        Role::HighTom,
        Role::Ride,
    ];

    /// Le pad (0..16).
    pub fn pad(self) -> usize {
        self as usize
    }

    /// Le niveau percu voulu (LUFS sur 100 ms) et la crete a ne pas passer
    /// (dB) : la balance d'une batterie. Un motif charge, seize coups a leur
    /// pleine force, reste sous 0 dB (mesure dans l'effet, `tests/effect.rs`).
    pub fn level(self) -> (f64, f64) {
        match self {
            Role::Kick => (-13.0, -4.0),
            Role::Snare => (-17.5, -4.0),
            Role::Clap => (-18.5, -4.5),
            Role::Backbeat => (-19.5, -4.5),
            Role::LowTom | Role::MidTom | Role::HighTom => (-17.5, -5.0),
            Role::Rim => (-22.5, -5.0),
            Role::Low => (-20.0, -5.0),
            Role::Bell => (-23.5, -6.0),
            Role::ClosedHat => (-27.0, -7.0),
            Role::PedalHat => (-28.0, -7.0),
            Role::OpenHat => (-25.0, -7.0),
            Role::Shake => (-27.0, -7.0),
            Role::Crash => (-21.0, -5.0),
            Role::Ride => (-24.5, -7.0),
        }
    }
}

/// Un kit d'usine.
pub struct Kit {
    pub name: &'static str,
    /// Une ligne pour l'infobulle.
    pub about: &'static str,
    /// Le nom de chaque pad (et de son fichier).
    pub pads: [&'static str; 16],
    /// Sa recette ; `None` : un kit enregistre, livre en fichiers.
    pub make: Option<kits::Recipe>,
}

impl Kit {
    /// Un kit d'usine par son nom.
    pub fn find(name: &str) -> Option<&'static Kit> {
        KITS.iter().find(|k| k.name.eq_ignore_ascii_case(name))
    }
}

/// Les kits d'usine, dans l'ordre du menu.
pub static KITS: [Kit; 8] = [
    Kit {
        name: "Eight",
        about: "Analog box, round and long",
        pads: [
            "Kick",
            "Rim",
            "Snare",
            "Clap",
            "Snap",
            "Low Tom",
            "Closed Hat",
            "Conga",
            "Pedal Hat",
            "Mid Tom",
            "Open Hat",
            "Cowbell",
            "Shaker",
            "Crash",
            "High Tom",
            "Ride",
        ],
        make: Some(kits::eight),
    },
    Kit {
        name: "Nine",
        about: "House and techno, dry and punchy",
        pads: [
            "Kick",
            "Rim",
            "Snare",
            "Clap",
            "Snare 2",
            "Low Tom",
            "Closed Hat",
            "Bongo",
            "Pedal Hat",
            "Mid Tom",
            "Open Hat",
            "Clave",
            "Tambourine",
            "Crash",
            "High Tom",
            "Ride",
        ],
        make: Some(kits::nine),
    },
    Kit {
        name: "Dust",
        about: "Lo-fi, 12 bits and tape",
        pads: [
            "Kick",
            "Rim",
            "Snare",
            "Clap",
            "Snare 2",
            "Low Tom",
            "Closed Hat",
            "Conga",
            "Pedal Hat",
            "Mid Tom",
            "Open Hat",
            "Block",
            "Shaker",
            "Crash",
            "High Tom",
            "Ride",
        ],
        make: Some(kits::dust),
    },
    Kit {
        name: "Trap",
        about: "Long sub kick in F, wide claps, tiny hats",
        pads: [
            "Kick",
            "Rim",
            "Snare",
            "Clap",
            "Snap",
            "Low Tom",
            "Closed Hat",
            "Zap",
            "Pedal Hat",
            "Mid Tom",
            "Open Hat",
            "Cowbell",
            "Shaker",
            "Crash",
            "High Tom",
            "Ride",
        ],
        make: Some(kits::trap),
    },
    Kit {
        name: "Industrial",
        about: "Metal, distortion, noise",
        pads: [
            "Kick",
            "Rim",
            "Snare",
            "Clap",
            "Slam",
            "Low Tom",
            "Closed Hat",
            "Barrel",
            "Pedal Hat",
            "Mid Tom",
            "Open Hat",
            "Anvil",
            "Chain",
            "Crash",
            "High Tom",
            "Ride",
        ],
        make: Some(kits::industrial),
    },
    Kit {
        name: "Minimal",
        about: "Clicks, blips, small sounds",
        pads: [
            "Kick",
            "Rim",
            "Snare",
            "Clap",
            "Snap",
            "Low Tom",
            "Closed Hat",
            "Drop",
            "Pedal Hat",
            "Mid Tom",
            "Open Hat",
            "Clave",
            "Grain",
            "Crash",
            "High Tom",
            "Ride",
        ],
        make: Some(kits::minimal),
    },
    Kit {
        name: "Studio",
        about: "Recorded kit, dry and close",
        pads: [
            "Kick",
            "Rim",
            "Snare",
            "Clap",
            "Rimshot",
            "Low Tom",
            "Closed Hat",
            "Conga",
            "Pedal Hat",
            "Mid Tom",
            "Open Hat",
            "Cowbell",
            "Tambourine",
            "Crash",
            "High Tom",
            "Ride",
        ],
        make: None,
    },
    Kit {
        name: "Jazz",
        about: "Recorded kit, open and light",
        pads: [
            "Kick",
            "Rim",
            "Snare",
            "Clap",
            "Rimshot",
            "Low Tom",
            "Closed Hat",
            "Conga",
            "Pedal Hat",
            "Mid Tom",
            "Open Hat",
            "Cowbell",
            "Shaker",
            "Crash",
            "High Tom",
            "Ride",
        ],
        make: None,
    },
];

/// Un rendu a la frequence du rendu, avant la mise au niveau.
pub struct Take {
    l: Vec<f64>,
    r: Option<Vec<f64>>,
}

/// Un coup au centre.
fn mono(l: Vec<f64>) -> Take {
    Take { l, r: None }
}

/// Un coup large : la meme recette tiree deux fois (la graine paire a gauche,
/// l'impaire a droite ; ce qui depend de `graine / 2` est commun aux deux).
/// `width` : 0 les confond, 1 les laisse entieres.
fn wide(width: f64, seed: u64, make: impl Fn(u64) -> Vec<f64>) -> Take {
    let (mut a, mut b) = (make(seed * 2), make(seed * 2 + 1));
    dsp::unit_peak(&mut a);
    dsp::unit_peak(&mut b);
    let len = a.len().max(b.len());
    a.resize(len, 0.0);
    b.resize(len, 0.0);
    for (x, y) in a.iter_mut().zip(&mut b) {
        let (m, s) = (0.5 * (*x + *y), 0.5 * width * (*x - *y));
        (*x, *y) = (m + s, m - s);
    }
    Take { l: a, r: Some(b) }
}

/// Un coup fini, a [`SR`] : mono, ou deux cotes de meme longueur.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub l: Vec<f32>,
    pub r: Option<Vec<f32>>,
}

impl Hit {
    pub fn peak(&self) -> f64 {
        measure::peak(&self.l).max(self.r.as_deref().map_or(0.0, measure::peak))
    }

    /// Le plus fort des deux cotes, a chaque instant.
    pub fn envelope(&self) -> Vec<f32> {
        match &self.r {
            Some(r) => self
                .l
                .iter()
                .zip(r)
                .map(|(a, b)| a.abs().max(b.abs()))
                .collect(),
            None => self.l.iter().map(|a| a.abs()).collect(),
        }
    }

    pub fn loudness(&self) -> f64 {
        measure::loudness(&self.l, self.r.as_deref())
    }
}

/// Rend un coup d'une recette.
pub fn render(make: kits::Recipe, role: Role) -> Hit {
    finish(make(role), role)
}

/// Redescend a 48 kHz, retire le continu, coupe la queue inaudible en la
/// menant a zero, et met au niveau de la place.
fn finish(t: Take, role: Role) -> Hit {
    let side = |x: &[f64]| {
        let mut y = dsp::down(x);
        let mut f = dsp::Svf::at(20.0, 0.7, SR as f64);
        y.iter_mut().for_each(|v| *v = f.run(*v).hp);
        y
    };
    let mut l = side(&t.l);
    let mut r = t.r.as_deref().map(side);
    let top = |x: &[f64]| x.iter().fold(0.0f64, |a, v| a.max(v.abs()));
    let p = top(&l).max(r.as_deref().map_or(0.0, top)).max(1e-9);
    let floor = p * 0.001;
    let last = |x: &[f64]| x.iter().rposition(|v| v.abs() > floor).unwrap_or(0);
    let end = last(&l).max(r.as_deref().map_or(0, last)) + 1;
    // La queue : un dixieme du coup, de 3 a 60 ms, en cosinus jusqu'a zero.
    let fade = (end / 10).clamp(SR * 3 / 1000, SR * 60 / 1000).min(end);
    // Le depart : un dixieme de milliseconde, invisible sur une attaque.
    let rise = SR / 10_000;
    let shape = |x: &mut Vec<f64>| {
        x.resize(end, 0.0);
        for (i, v) in x[end - fade..].iter_mut().enumerate() {
            let u = (i + 1) as f64 / fade as f64;
            *v *= 0.5 + 0.5 * (std::f64::consts::PI * u).cos();
        }
        for (i, v) in x.iter_mut().take(rise).enumerate() {
            *v *= i as f64 / rise as f64;
        }
    };
    shape(&mut l);
    if let Some(r) = &mut r {
        shape(r);
    }
    let as32 = |x: &[f64], g: f64| x.iter().map(|v| (v * g) as f32).collect::<Vec<f32>>();
    let raw = Hit {
        l: as32(&l, 1.0 / p),
        r: r.as_deref().map(|r| as32(r, 1.0 / p)),
    };
    let (want, ceil) = role.level();
    let up = (want - raw.loudness()).min(ceil - measure::db(raw.peak()));
    let g = 10f64.powf(up / 20.0) / p;
    Hit {
        l: as32(&l, g),
        r: r.as_deref().map(|r| as32(r, g)),
    }
}

#[cfg(test)]
mod tests;
