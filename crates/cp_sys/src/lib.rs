//! La seule porte vers REAPER et Windows.
//!
//! Tout le code `unsafe` du projet vit dans ce crate. Les autres crates le
//! refusent a la compilation (`unsafe_code = "deny"` dans le Cargo.toml racine) :
//! ils ne voient que des fonctions sures.
//!
//! - [`reaper`] : le point d'entree de l'extension, `Register`, `GetFunc`.
//! - [`win`] : fenetres, peinture GDI, horloge locale.
//! - [`dylib`] : charger / decharger le module rechargeable.
//! - [`host`] : cote chargeur, la table offerte au module.
//! - [`module`] : cote module, la table offerte au chargeur et la macro
//!   [`export_module!`].
//! - [`rt`] : les primitives temps reel (l'anneau sans verrou du fil audio).
//! - [`pcm`] : `PCM_source` dans les deux sens (notre source tiree par REAPER,
//!   une source de REAPER lue par nous).
//! - [`audio`] : le crochet de bloc, l'apercu permanent, l'ouverture de fichiers.
//! - [`ui`] : afficher une image, souris, clavier, curseurs, menus,
//!   presse-papiers, l'heure exacte et la cadence de l'ecran.
//! - [`font`] : les lettres, pour le cache de `cp_gfx` : DirectWrite comme
//!   Chrome (`dwrite`), GDI a defaut.
//! - [`rui`] : REAPER cote interface (dockers, crochet clavier, actions a
//!   bascule, ExtState, crochet souris).
//! - [`setup`] : ce que l'installateur demande a Windows (compression, dossiers,
//!   raccourci, polices).
//! - [`shm`] : une memoire partagee nommee, vue par deux DLL du processus
//!   (le module et le plugin CP Source), en cases atomiques.
//! - [`wasapi`], [`services`], [`procs`] : le gardien d'Audio Check (la vitesse
//!   a laquelle Windows avale le son, relancer un service, les programmes).
//! - [`release`] : REAPER prete la carte son au gardien, le temps d'une
//!   reparation.

pub use cp_abi as abi;

pub mod audio;
pub mod audition;
pub mod clap;
pub mod cores;
pub mod dark;
mod dwrite;
pub mod dylib;
pub mod folders;
pub mod font;
pub mod fxb;
pub mod fxc;
pub mod fxtap;
pub mod grow;
pub mod guard;
pub mod host;
pub mod image;
pub mod irq;
pub mod items;
pub mod ktrace;
pub mod midi_in;
pub mod module;
pub mod overlay;
pub mod paged;
pub mod pcm;
pub mod pitch;
pub mod procs;
pub mod project;
pub mod reaper;
pub mod release;
pub mod rt;
pub mod rui;
pub mod services;
pub mod sess;
pub mod setup;
pub mod shell;
pub mod shm;
pub mod tab;
mod taptext;
pub mod theme;
pub mod tracks;
pub mod transport;
pub mod ui;
pub mod under;
pub mod wasapi;
pub mod win;

pub use guard::guard;
