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
//! # Le canal vivant ([`live`]) et la boite aux lettres ([`mailbox`])
//!
//! Les points vont au JSFX par la MEMOIRE PARTAGEE de REAPER (gmem,
//! [`live::NAME`]) : chaque instance a sa cle (prise a son premier @init),
//! le module lui donne une region et y ecrit chaque slot dans un de deux
//! tampons, sa version en dernier ; @block copie un slot quand sa version
//! change et refuse une copie que le module recrivait pendant qu'il la
//! lisait. Aucun fichier sur le fil audio (avant le 21 decembre au soir,
//! @block ouvrait un fichier neuf a chaque ecriture : des trous dans le
//! son). Le JSFX garde ses points dans son @serialize (un projet rouvert,
//! une annulation les retrouvent sans rien d'autre), y compris ce que le
//! canal tient et que @block n'a pas encore pris.
//!
//! La boite aux lettres reste pour un REAPER sans gmem pour les extensions :
//! le texte de la forme ([`Shape::to_text`], versionne) dans
//! `Data/CP_Studio/shapes/shape_<n>.txt` (un JSFX ne lit que des chemins
//! absolus ou relatifs a `Data/`), puis `n` dans le curseur « Points » du
//! slot ; @slider (jamais @block) la relit quand `n` change. Une boite
//! illisible garde les points d'avant et leve son bit dans le curseur des
//! erreurs.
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
//! | 2 | Rate (Hz) | 0,01 .. 1000 | 1 |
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
//! Puis l'indice 208 : `- Mailbox errors` (masque des slots) ; 209 et 210 :
//! `- Live key` et `- Live region` (le canal vivant). 211 curseurs (le
//! Sampler en a 251 ; REAPER en permet 256). Bandes APPEND-ONLY, un
//! `_COUNT` par bande ([`jsfx::SLOT_BAND_COUNT`], [`jsfx::COUNT`],
//! [`jsfx::LIVE_BAND_COUNT`]).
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
//! 1 a 1024, la boite absente, l'etat relu sans boite ni canal, le MIDI
//! intact, 25 et 60 editions par seconde. Ecart permis 1e-9 ; mesure le
//! 2026-12-21 : 2,2e-16 au pire (les memes operations dans le meme ordre).
//! Les comparaisons du JSFX entre nombres non entiers sont EXACTES (`===`,
//! `!==`) : celles d'EEL2 (`==`, `!=`) tiennent pour egal un ecart sous
//! 0,00001, et un raccord de 6e-6 s'y perdait (vu a 60 editions par
//! seconde). Des fautes glissees dans le JSFX (hachage,
//! depart, relacher, lissage, arc, triolet, pedale, Play, phase, base, etat,
//! CC 123, MIDI, recherche du segment) sont toutes attrapees. Le cout, pire
//! cas (16 slots de 64 points tires, lisses) : 0,85 % d'un coeur.
//!
//! # Dans la WorkStation (l'etape 2, 21 decembre)
//!
//! - Le JSFX est le moteur des modulateurs d'une piste : pose apres le
//!   clavier de la fenetre (Keys), le sequenceur et le JSFX Notes, avant
//!   l'instrument (ses formes suivent les notes qui y arrivent). Le module
//!   ecrit les points par la boite aux lettres, les reglages par les
//!   curseurs ; il lit a chaque image la sortie et la tete des formes
//!   allumees (`cp_module/src/fxc_shapes.rs`).
//! - Une forme du slot n est la source `300 + n` (`cp_fxc::slots::shapes`) ;
//!   un lien lit son curseur « Out » ; ses reglages continus (vitesse, duree,
//!   amount, lissage, hasard) se menent.
//! - Les modulateurs d'une piste sont une liste de formes
//!   (`cp_fxc::mods::TrackMods`, `P_EXT:CPS_SHAPES`) ; les globaux, des
//!   boucles du projet copiees dans chaque piste qui s'en sert, meme forme et
//!   meme graine (leur numero) : la meme valeur partout.
//! - LA MIGRATION, au meme son (`cp_fxc::migrate`, `cp_fxc::mods::to_shapes`)
//!   : chaque LFO de la banque `CP_Mod LFO` devient une boucle (presets
//!   exacts, phase, synchro vers la division de meme duree), chaque ENV 1-4
//!   une forme SUSTAIN (le retard tenu, la refrappe au sommet et le relacher
//!   exponentiel d'ENV sont des regles du coureur) ; les liens suivent par la
//!   table de la piste (`CPS_SHAPE_FROM`), qui sert aussi aux instantanes
//!   d'avant. Mesure contre les JSFX d'avant joues par le vrai EEL2 :
//!   `cp_fxc/tests/migrate_exact.rs`.
//! - Pas repris : le canal rapide (gmem `CP_FXC_FAST`) de la banque ; le
//!   S&H d'un autre LFO (du bruit) ; « une fois par Play » (TRIGGER).
//!
//! # Le grand editeur (l'etape 3, 21 decembre)
//!
//! `cp_fxcview::big` (la maquette `project/ShapeEditor.dc.html`) : une carte
//! par-dessus la WorkStation (PANELS ou PATCH), ouverte par le bouton
//! d'agrandissement de l'editeur compact, un double-clic sur la tuile d'une
//! forme ou sur son noeud de PATCH. Chaque geste passe par [`edit`] : poser,
//! tirer, enlever un point ; courber un segment par son losange ([`Shape::bend`]),
//! le redresser puis en faire une marche ([`Shape::cycle_seg`]), marche <->
//! pente ([`Shape::toggle_step`]) ; l'etiquette SUSTAIN tiree
//! ([`Shape::sus_to`]) ; le pinceau cale sur GRID X ; les aimants (GRID X,
//! SNAP Y en marches ou dans une gamme du sequenceur ; Maj : libre) ;
//! retourner, effacer. Le module ecrit les points par le canal vivant : une
//! fois par image au plus pendant un geste (ses points seuls : aucun
//! reglage relu ni recrit), et au relachement, qui fait le pas d'annulation
//! de REAPER (`cp_module/src/fxc_shapes.rs`, `shape_draw`).
//!
//! # Dans CP Source : la modulation a la frequence audio (21 decembre)
//!
//! Un lien d'une forme vers un reglage de CP Source ne passe plus par le
//! lien de REAPER (une valeur par bloc audio) : la forme court AUSSI dans
//! CP Source, a l'echantillon, par le meme coureur. [`Runner`] est une forme
//! et son ETAT ([`Core`]) : CP Source garde une forme par slot et un etat
//! par voix (TRIGGER, ONE-SHOT et SUSTAIN repartent a la note de chaque
//! voix). [`Core::render`] rend la sortie a chaque echantillon, exactement
//! ce que `advance(1)` puis `finish()` y rendraient ; [`Core::strike_at`] et
//! [`Core::release_at`] partent du niveau que la voix fait entendre, au rang
//! de note donne (le hasard de la n-ieme note, comme la copie de la piste).
//!
//! L'enveloppe d'ampli de CP Source est une forme ([`amp`]) : generee de
//! ses reglages DAHDSR a la loi exacte, ou dessinee, ses reglages devenant
//! des raccourcis sur le dessin.
//!
//! # Le raccord (21 decembre, « des clics quand je modifie les courbes »)
//!
//! Une forme qui change en courant (ses points, son point SUSTAIN, sa phase
//! ; un autre mode, une autre division, une autre polarite, une autre
//! graine) garde sa phase et son etat, et sa sortie ne saute jamais : l'ecart
//! a ce qui sortait retombe en ligne droite a zero en [`GLIDE_S`] (20 ms).
//! Le coureur, le JSFX et CP Source font le meme raccord ; sans changement,
//! la sortie reste la forme au bit pres. Les preuves : `tests_glide.rs`
//! (le seuil d'un claquement y est justifie), `tests/jsfx_exact.rs` (le vrai
//! JSFX sous 25 editions par seconde), `cp_source` (`tests_mod.rs`).
//!
//! # La vitesse calee ([`rate`])
//!
//! Calee, le bouton RATE (ou TIME) parcourt les trente divisions par duree
//! reelle, de la plus lente a la plus rapide (`1/2`, `1/4d`, `1/2t`, `1/4`
//! ...) ; SYNC qu'on allume prend la division la plus proche de la vitesse,
//! qu'on eteint la vitesse de la division.

pub mod amp;
pub mod edit;
pub mod jsfx;
pub mod live;
pub mod mailbox;
pub mod model;
pub mod presets;
pub mod rate;
pub mod runner;
pub mod text;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_glide;
#[cfg(test)]
mod tests_live;

pub use edit::{SnapY, snap_x, snap_y};
pub use model::{
    DIV_NAMES, Div, MAX_POINTS, Mode, Point, Seg, Shape, clamp01, curve_f, hash, sine_f, value_at,
};
pub use presets::Preset;
pub use runner::{Clock, Core, Edge, GLIDE_S, Gate, Runner, State, TICK};
