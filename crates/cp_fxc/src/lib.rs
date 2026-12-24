//! FX Constellation, le modele : ce que la fenetre montre et ce que REAPER
//! doit recevoir, sans REAPER.
//!
//! - [`slots`] : les sources de modulation (l'espace d'adresses de l'ancienne
//!   version) et la carte des curseurs des JSFX internes ;
//! - [`model`] : une piste (ses parametres suivis, son pad, ses macros) ;
//! - [`links`] : les liens natifs voulus pour une piste (le plan) ;
//! - [`order`] : dans quel ordre ecrire ce plan pendant que le son tourne ;
//! - [`adopt`] : le modele refait depuis les liens d'un projet ;
//! - [`store`] : l'etat d'une piste en texte ;
//! - [`roll`] : ROLL, le randomiseur ;
//! - [`rollall`] : ROLL partout (chaque bouton de la WorkStation, la
//!   portee, le menu de chaque bouton, l'histoire des tirages) ;
//! - [`rollmod`] : les axes de modulation de ROLL (XY, MO, R, N) sur chaque
//!   bouton de la portee, pas seulement les parametres d'effets suivis ;
//! - [`pad`] : le mode granulaire, la marche et les figures (pour
//!   l'affichage) ;
//! - [`preset`] : les presets et snapshots ;
//! - [`chain`] : la chaine d'une piste en texte (le rappel exact) ;
//! - [`convert`] : une piste du Sound Gen convertie en CP Source (et en
//!   enveloppes du JSFX Notes) ;
//! - [`migrate`] : les LFO de la banque et les enveloppes ENV 1-4 d'avant
//!   deviennent des formes (`cp_shape`), au meme son ;
//! - [`jsfx`] : les curseurs d'un JSFX lus dans son texte (leur defaut, leur
//!   course, leur forme) ;
//! - [`srcmod`] : la table de la modulation interne de CP Source, faite du
//!   plan (les formes qui courent dans CP Source, a l'echantillon) ;
//! - [`srcamp`] : l'ampli de CP Source en forme (la bande AMP : la forme qui
//!   joue, ses boutons en raccourcis, ses presets, les formes qui le
//!   suivent) ;
//! - [`seqclip`] : un pattern du sequenceur rendu en notes (un clip MIDI de
//!   la Session), a la loi du JSFX.
//! - [`house`] : les effets maison (le catalogue, leurs curseurs lus dans
//!   leur texte, le device de chacun : ses boutons, sa queue, son affichage).
//! - [`init`] : Init, la piste comme a la premiere visite (ce qu'elle
//!   oublie, ce qu'elle garde, les defauts qu'elle reprend).

pub mod adopt;
pub mod batch;
pub mod chain;
pub mod chords;
pub mod convert;
pub mod factory;
pub mod house;
pub mod init;
pub mod jsfx;
pub mod key;
pub mod links;
pub mod migrate;
pub mod model;
pub mod mods;
pub mod mods_old;
pub mod order;
pub mod pad;
pub mod preset;
pub mod roll;
pub mod rollall;
pub mod rollear;
pub mod rollfx;
pub mod rollkind;
pub mod rollmod;
pub mod rollsafe;
pub mod seqclip;
pub mod seqpat;
pub mod slots;
pub mod srcamp;
pub mod srcmod;
pub mod store;

#[cfg(test)]
mod convert_tests;
#[cfg(test)]
mod tests;
