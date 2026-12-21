//! SHAPE : LE MODELE UNIQUE DE LA MODULATION (CP Studio, 21 decembre 2026).
//!
//! « Une modulation est une valeur qui varie dans le temps. Ou bien sa forme
//! boucle, ou bien elle s'arrete au bout de sa course. Elle peut varier au
//! hasard a chaque cycle. Elle peut aller par marches comme un sequenceur,
//! ou suivre une forme tres precise et complexe comme une enveloppe. Un seul
//! modele global, et chaque type devient un preset. » (Cedric)
//!
//! La reference est la maquette validee de l'editeur
//! (`project/ShapeEditor.dc.html`, son `renderVals` et ses PRESETS).
//!
//! # Le modele ([`Shape`])
//!
//! - Des POINTS (x, y de 0 a 1 ; au plus [`MAX_POINTS`]), x croissants, le
//!   premier a 0, le dernier a 1. Chaque point porte le SEGMENT qui part de
//!   lui ([`Seg`]) : une courbe exponentielle de tension k (0 : droite), une
//!   marche (la valeur tenue), ou un arc de sinus (u de -1 a +1).
//! - LE SINUS : un segment dedie plutot que des points en nombre. Quatre
//!   arcs aux points de la maquette (0 ; 0,25 ; 0,5 ; 0,75 ; 1) font
//!   exactement `0,5 + 0,5 sin(2 pi x)` ; la maquette y posait des courbes
//!   exponentielles (k = -1,8 / 1,8) qui l'approchent a quelques pour cent.
//!   L'arc garde le geste de la maquette (le losange regle u comme il regle
//!   k) et sert aussi au hasard lisse (un S entre deux valeurs).
//! - Les reglages : le MODE et son point SUSTAIN ; la vitesse (`hz`, LOOP et
//!   TRIGGER), la duree (`ms`, ONE-SHOT et SUSTAIN), ou la SYNCHRO (une
//!   division par passe : 1/64 a 8 mesures, droite, pointee, triolet,
//!   [`Div`]) ; la polarite (le neutre 0 ou 0,5), `amount`, le lissage
//!   (`smooth`, ms) ; le HASARD (`random`) et sa graine ; `phase`, le
//!   decalage de depart d'une boucle (pour reprendre un LFO d'avant a la
//!   meme phase).
//!
//! # L'evaluation
//!
//! [`value_at`] : la forme dessinee a x. Le segment est le premier dont
//! l'arrivee est apres x. Le HASARD bouge chaque point de `(h - 0,5) x
//! random`, h le hachage de (graine, rang de la note, cycle, point) sur des
//! entiers exacts ([`model::hash`]) : chaque copie, sur chaque piste, et le
//! JSFX tirent le meme nombre. Une boucle fermee (dernier point a la hauteur
//! du premier) prend pour son dernier point le premier du cycle suivant :
//! elle reste continue, hasard compris.
//!
//! # Les modes ([`Mode`], [`Runner`])
//!
//! - LOOP : tourne sans fin. Calee et transport en marche, sa position EST
//!   `beat / division` (deux pistes, meme valeur) ; libre, elle repart de 0
//!   a chaque Play ; a l'arret, elle tourne librement au tempo.
//! - TRIGGER : tourne, repart du debut a chaque note.
//! - ONE-SHOT : chaque note la lance une fois ; elle tient sa valeur de fin.
//!   Avant la premiere note : la valeur du depart.
//! - SUSTAIN : chaque note la lance jusqu'au point SUSTAIN, tenu tant qu'une
//!   note (ou la pedale) dure ; au relacher, elle joue la fin.
//! - Une note neuve en ONE-SHOT / SUSTAIN part du NIVEAU COURANT quand le
//!   premier segment y passe (comme l'ampli de CP Source et ENV 1-4 du JSFX
//!   Notes) ; son bout compris tant que la note court (une refrappe au
//!   sommet d'une attaque y reste). Un premier segment en MARCHE suivi d'une
//!   montee (le retard d'une enveloppe) : la marche TIENT le niveau courant,
//!   puis la montee repart de lui (le retard d'ENV refrappee). Un relacher
//!   avant le point SUSTAIN joue la fin depuis le niveau atteint (mise a
//!   l'echelle : un relacher exponentiel reste exactement celui d'ENV).
//! - Le temps : la position avance a l'echantillon (une note agit a son
//!   echantillon), calculee `base + pas x compte` (jamais par sommes : la
//!   meme au bit pres quelle que soit la decoupe en blocs). Le lissage vit
//!   sur une grille absolue de 32 echantillons ; la sortie se calcule a la
//!   fin du bloc, exacte, lissee depuis le dernier pas. Sans lissage, deux
//!   copies calees rendent la meme valeur quelle que soit leur grille. Aucune
//!   allocation : la forme est un tableau fixe.
//!
//! # La boite aux lettres ([`mailbox`])
//!
//! Le module ecrit le texte de la forme ([`Shape::to_text`], versionne) dans
//! `Data/CP_Studio/shapes/shape_<n>.txt` (pas `%TEMP%` : un JSFX ne lit que
//! des chemins absolus ou relatifs a `Data/`, le chemin du CP Sampler), puis
//! pose `n` dans le curseur « Points » du slot. Le JSFX relit la boite quand
//! `n` change, garde les points dans son @serialize (un projet rouvert, une
//! annulation les retrouvent sans la boite). Une boite illisible garde les
//! points d'avant et leve son bit dans le curseur des erreurs.
//!
//! # Le JSFX « FX Constellation - Shapes » ([`jsfx`])
//!
//! 16 slots de 13 curseurs, l'indice (0..) d'un curseur = `13 x slot +
//! champ` ; les sorties sont cachees (« - »), lues par les liens de REAPER :
//!
//! | champ | curseur | course | defaut |
//! |---|---|---|---|
//! | 0 | On | 0 / 1 | 0 |
//! | 1 | Mode | 0 LOOP, 1 TRIGGER, 2 ONE-SHOT, 3 SUSTAIN | 0 |
//! | 2 | Rate (Hz) | 0,01 .. 50 | 1 |
//! | 3 | Sync | 0 libre, 1..30 ([`DIV_NAMES`]) | 19 (1 bar) |
//! | 4 | Time (ms) | 1 .. 60000 | 500 |
//! | 5 | Polarity | 0 uni, 1 bi | 1 |
//! | 6 | Amount | 0 .. 1 | 1 |
//! | 7 | Smooth (ms) | 0 .. 5000 | 0 |
//! | 8 | Random | 0 .. 1 | 0 |
//! | 9 | - Seed | 0 .. 1000000 | 0 |
//! | 10 | - Points (la boite) | 0 .. 1000000 | 0 |
//! | 11 | - Out (LA sortie) | 0 .. 1 | 0,5 |
//! | 12 | - Phase (la tete) | 0 .. 1 | 0 |
//!
//! Puis l'indice 208 : `- Mailbox errors` (masque des slots). 209 curseurs
//! (le Sampler en a 251 ; REAPER en permet 256). Bandes APPEND-ONLY, un
//! `_COUNT` par bande ([`jsfx::SLOT_BAND_COUNT`], [`jsfx::COUNT`]).
//!
//! Le MIDI de la piste (notes, pedale CC 64, CC 120 / 121 / 123) mene
//! TRIGGER, ONE-SHOT et SUSTAIN ([`Gate`]) ; il ressort tel quel (sysex
//! compris). Le transport donne le tempo, la mesure et `beat_position`.
//!
//! L'EXACTITUDE : `tests/jsfx_exact.rs` joue le JSFX par le vrai EEL2
//! (`tools/eel_real`, eelrun) et le compare a la fin de chaque bloc au
//! [`Runner`] : chaque mode, la synchro (pointee, triolet, 3/4, 6/8, 7/8,
//! tempo qui change), SUSTAIN (point au debut, au bout, relacher tot, fin
//! plate), le depart depuis le niveau courant, le hasard (copies, Play qui
//! remet le compte), les douze presets, des formes de 64 points, des blocs de
//! 1 a 1024, la boite absente, l'etat relu sans boite, le MIDI intact. Ecart
//! permis 1e-9 ; mesure le 2026-12-21 : 5,6e-17 au pire (les memes
//! operations dans le meme ordre). Des fautes glissees dans le JSFX (hachage,
//! depart, relacher, lissage, arc, triolet, pedale, Play, phase, base, etat,
//! CC 123, MIDI, recherche du segment) sont toutes attrapees. Le cout, pire
//! cas (16 slots de 64 points tires, lisses) : 0,85 % d'un coeur.
//!
//! # Ce que l'etape 2 doit faire (le cablage dans la WorkStation)
//!
//! 1. Installer le JSFX (`cp_module/src/fxc_sync.rs`, `FILES`) et le poser
//!    sur une piste qui a des modulateurs (a la place de `CP_Mod LFO`, et du
//!    bloc ENV du JSFX Notes, qui garde ses sources de note NOTE, VEL, RAND,
//!    OCT). Ecrire les boites (le dossier se cree), un `n` neuf par ecriture.
//! 2. MIGRER, au meme son :
//!    - un slot LFO de la banque (forme, vitesse, synchro, phase, lissage,
//!      courbe, mode, polarite, pas, graine) devient une forme : Sine /
//!      Triangle / Saw up (Ramp) / Saw down (Saw) / Square (la largeur
//!      `0,5 + courbe x 0,45` en marches) / Steps (n marches de `pas / 63`)
//!      en LOOP ; Random / S&H en marches tirees (random 1, la graine
//!      gardee) ; la phase dans `phase` ; la synchro d'avant (1/16 .. 32
//!      bars, mesure de 4 noires) vers la division la plus proche (16 et 32
//!      mesures n'existent pas ici : `hz` au tempo, ou 8 bars) ; « One-shot »
//!      et « Loop resync » d'avant repartaient au Play : ici, TRIGGER mene
//!      par les notes (pas d'equivalent exact du « One-shot » d'avant, une
//!      fois par Play). Le lissage d'avant (constante t / 3 par bloc)
//!      devient `smooth` = 1000 t / 3 ms. La courbe (`v^(2^(3 c))`) ne se
//!      reprend exactement que sur des formes faites de droites (la tension
//!      par segment l'approche). La mesure d'avant valait 4 noires quelle que
//!      soit la signature ; ici « bar » suit la signature.
//!    - ENV n (retard, attaque lineaire, maintien, chute et relachement de
//!      constante t / 4, palier, synchro) devient une forme SUSTAIN : la duree
//!      totale `ms` = somme des etapes, les points aux bornes ; la chute et
//!      le relachement sont des courbes k = -ln(1e5) ~ -11,51 sur 2,88 t (la
//!      loi d'ENV a 1e-5 pres, son extinction comprise) ; le point SUSTAIN au
//!      bout de la chute. La refrappe depuis le niveau courant, le retard
//!      tenu, la refrappe au sommet et le relacher exponentiel depuis le
//!      niveau atteint sont ceux d'ENV. Le fondu de 5 ms de CC 120 devient
//!      un relacher.
//! 3. Les LIENS : chaque lien qui lit une sortie de la banque (`bank::out`)
//!    ou d'ENV (`notes::env_p(n, 7)`) se recale sur `jsfx::param(slot,
//!    Field::Out)` (et sa neutralite, `Field::Polarity`).
//! 4. La liste des modulateurs de la piste (`cp_fxc/src/mods.rs`,
//!    `TrackMods` : LFO 1..8, ENV 201..204) devient une liste de formes : un
//!    modulateur = un slot du JSFX Shapes, son nom, sa couleur, sa forme (le
//!    texte, pour l'editeur). Les globaux (`Mods`) deviennent des formes
//!    LOOP calees dont les copies portent la meme graine.
//! 5. Les questions ouvertes : le canal rapide (gmem `CP_FXC_FAST`, 32
//!    echantillons) de la banque n'est pas repris (le Sound Gen qui le lisait
//!    est converti en CP Source) ; le Sequenceur reste a part.

pub mod edit;
pub mod jsfx;
pub mod mailbox;
pub mod model;
pub mod presets;
pub mod runner;
pub mod text;

#[cfg(test)]
mod tests;

pub use edit::{SnapY, snap_x, snap_y};
pub use model::{
    DIV_NAMES, Div, MAX_POINTS, Mode, Point, Seg, Shape, clamp01, curve_f, hash, sine_f, value_at,
};
pub use presets::Preset;
pub use runner::{Clock, Edge, Gate, Runner, State, TICK};
