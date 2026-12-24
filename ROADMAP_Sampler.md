# CP Sampler — la feuille de route

Les kits de pads de CP Studio, refaits en Rust. Commencé la nuit du 28 au
29 novembre 2026, à la demande de Cedric (« Fais tout ce que tu proposes »,
après la proposition : le Sampler comme application suivante).

L'ancien Sampler (Lua, perdu le 2026-11-20) sert de guide, pas de modèle :
mémoires `project-kit-sampler-jsfx` et `project-sampler`, et son instrument
encore installé, `Effects/CP_Scripts/CP_KitSampler.jsfx` (10 octobre). On en
garde les fonctions, pas la façon.

## Ce qui est décidé (cette nuit, en autonomie)

- **Un kit = une piste + l'effet « CP Sampler » (JSFX).** C'est la règle de
  CP Studio : les effets restent en JSFX, parce qu'une extension ne peut pas
  se placer dans une chaîne d'effets. Le MIDI d'un item, d'un clip de la
  Session ou du clavier arrive donc au kit comme à n'importe quel instrument.
- **16 pads par effet.** Notes 36 à 51 par défaut (la carte General MIDI :
  36 grosse caisse, 38 caisse claire, 42 charleston). Un kit de plus de
  16 sons pose un deuxième effet sur la même piste (banque 2, notes
  suivantes) : à faire.
- **Chaque réglage d'un pad est un PARAMÈTRE de l'effet** (15 par pad) :
  REAPER l'enregistre, l'automation le lit, FX Constellation le module.
  L'ancien n'exposait que le volume ; tout le reste passait par `gmem`, hors
  de portée de l'automation.
- **Le chemin d'un son passe par une boîte aux lettres**, pas par `gmem`
  (une extension n'y a pas accès) :
  - le module écrit `Data/CP_Studio/sampler/<kit>/<compteur>.txt` (une ligne
    par pad ; un fichier par compteur depuis le 2026-12-24, voir « Les kits
    d'usine ») ;
  - il monte un compteur, un paramètre caché de l'effet ;
  - l'effet relit la boîte quand le compteur change, et ne recharge que les
    pads dont le chemin a changé.
  Un chemin relatif se cherche dans le dossier de l'effet, puis dans
  `Data/` (documentation des JSFX). L'effet garde ses chemins dans son état
  (`@serialize`) : un projet ouvert ailleurs, sans la boîte, se recharge seul.
- **Le chargement se fait par morceaux** (64 k échantillons par bloc audio) :
  charger un son ne fait pas de trou dans ce qui joue. L'ancien chargeait
  d'un coup dans `@block`.
- **Le kit vu par CP Studio** est gardé dans la piste (`P_EXT:CPS_SAMPLER` :
  le numéro du kit et le chemin de chaque pad). Une annulation de REAPER
  ramène la piste et l'effet ensemble.
- **Un clic sur un pad le joue** par la piste (`Audition` : la note passe
  par ses effets, comme l'éditeur fait entendre une note).
- **Un pad peut jouer chromatiquement** : il a une plage de notes et une
  note racine. Un instrument (un son sur tout le clavier) est un pad qui
  couvre le clavier.

## L'architecture

| pièce | rôle |
|---|---|
| `cp_module/src/fxc_jsfx/CP Sampler.jsfx` | l'instrument : 16 pads, 32 voix, 8 paires de sorties, interpolation cubique, enveloppe A/D/S/R, étouffement (choke), lecture à l'envers, boucle, jeu tenu (gate) |
| `cp_sampler` | le kit, pur et testé : les pads, la place de chaque paramètre, le texte de la piste, la boîte aux lettres ; les presets (`preset.rs` : le texte, la comparaison, l'ordre d'un chargement, l'usine) |
| `cp_samplerview` | la vue : la barre des presets (`bar.rs`), la grille 4 × 4, le pad choisi (forme d'onde et sa plage, boutons) ; chaque geste rend une `Act` |
| `cp_module/src/sampler.rs` | l'application dans REAPER : la piste du kit, l'effet, les dépôts de fichiers, l'écoute ; les presets dans `sampler_presets.rs` (fichiers, menus, un pas d'annulation) |
| `tools/eel_real` | le vrai compilateur EEL2 (WDL) qui joue l'instrument hors de REAPER : notes, sons, enveloppes (repris de l'ancien dépôt) |

## L'état

✅ fait, ☐ à faire.

- ✅ L'instrument, joué par le vrai EEL2 (`tools/eel_real/sampler_test.py`,
  31 essais au bit près) :
  - la boîte aux lettres lue au compteur ;
  - la matière depuis le frame de la note ;
  - Tune, l'envers, la plage, le chromatique (racine, octaves) ;
  - le relâcher et la rampe de fin, l'étouffement en 5 ms, datés à
    l'échantillon ;
  - la sortie choisie, la vélocité, CC 120, muet et solo ;
  - un son de 3 s qui se charge sans toucher à ce qui joue ;
  - une boîte relue qui ne recharge que ce qui change ;
  - un fichier absent signalé.
  Ces essais ont trouvé un défaut : le relâcher tombait au début du bloc.
- ✅ Le modèle du kit (`cp_sampler`) : chaque paramètre vérifié contre le
  fichier de l'effet (place, plage, défaut, nom), le texte de la piste, la
  boîte, l'échange de deux pads.
- ✅ La vue et ses planches (`cp_samplerview`).
- ✅ L'application : action « CP Studio: Sampler - open », l'icône (un
  tambour) ajoutée une fois à CP Transport, l'onglet du sélecteur, les trois
  places, les dépôts de fichiers, l'écoute par la piste.
- ✅ L'auto-test dans REAPER : un kit posé sur une piste neuve, ses
  251 paramètres, la piste et la boîte écrites, le compteur monté.
- ☐ Vérifié dans REAPER avec le son : l'effet qui lit sa boîte et charge,
  un pad qui sonne. La carte son de Cedric était éteinte la nuit du 28 au
  29 ; l'auto-test le mesure.

## Les presets (2026-12-21)

Demande de Cedric : « J'aimerais avoir des presets dans Sampler. »

- **Deux niveaux.** Un preset de KIT : les 16 pads, leur son (le chemin),
  tous leurs réglages, le preset de chaque pad, le gain. Un preset de PAD :
  les réglages du pad choisi (volume, pan, hauteur, plage, A/D/S/R,
  étouffement, sortie, Reverse / Hold / Loop), son son en option. Un preset
  de pad ne porte jamais la place du pad (ses notes) ni Mute / Solo : posé
  sur un autre pad, il en change le son, pas la place.
- **La barre du haut, comme la WorkStation** : `KIT ‹ champ › 💾` puis
  `PAD ‹ champ › 💾`, mêmes jetons (`cp_ui::tokens`). ‹ › posent le preset
  d'avant / d'après ; le champ ouvre la liste (enregistrer, enregistrer
  sous, avec le son, renommer, supprimer) ; clic droit sur un groupe :
  renommer, supprimer ; le point ambre : le kit (ou le pad) s'est éloigné
  du preset posé, à un demi-pas du curseur de l'effet près.
- **Les fichiers** : `Data/CP_Studio/sampler/kits/<nom>.txt` et
  `.../pads/<nom>.txt`, du texte versionné (`cp_sampler_kit 1`,
  `cp_sampler_pad 1`), une clé par ligne, chaque réglage par son nom. Un son
  absent du disque garde son chemin et se marque sur son pad (le point
  rouge, « File not found »), un message compte les absents.
- **Charger un kit = un seul pas d'annulation** (le kit posé s'il n'existait
  pas, chaque réglage, la boîte aux lettres). La piste garde le nom du
  preset du kit et de chaque pad : l'annulation le ramène.
- **Neuf presets de pad d'usine**, écrits en code : Init, Pluck, Long,
  Reverse, Chop, Swell, Loop, Octave down, Octave up. Un preset de
  l'utilisateur du même nom les cache.
- La WorkStation n'a pas de raccourci clavier de preset : le Sampler non
  plus.

## Les kits d'usine (2026-12-24)

Demande : « Ce serait top de pouvoir créer des drumkits usine pour
notre sampler. Ainsi, je pourrais directement utiliser des drumkits de base
pour tester rapidement des sons avec les synthés. »

- **Six kits synthétisés par notre code** (`cp_drums`) : Eight, Nine, Dust,
  Trap, Industrial, Minimal. Rien n'est échantillonné, aucune licence. Leurs
  sons se font au premier besoin (un clic sur le kit : 50 à 210 ms, une seule
  fois) dans `Data/CP_Studio/sampler/factory/<Kit>/<Pad>.wav`, 48 kHz 24 bits.
  Un fichier manquant se refait, un fichier d'une vieille version aussi ; un
  fichier que l'utilisateur a retouché ne se touche jamais (chaque son porte
  sa version et son empreinte).
- **Deux kits enregistrés, en CC0** : Studio (Big Rusty Drums, VCSL) et Jazz
  (Virtuosity Drums, VCSL), 4,7 Mo dans le dépôt, avec la licence et la source
  de chaque son. `cargo xtask install` et `bundle` les posent ; sans leurs
  fichiers, ils ne sont pas proposés.
- **Mêmes places partout** (carte General MIDI, 36 à 51) : un motif joue sur
  tous les kits. Pads : Kick, Rim, Snare, Clap, contretemps, Low Tom, Closed Hat,
  un son propre au kit, Pedal Hat, Mid Tom, Open Hat, un son propre, un son
  propre, Crash, High Tom, Ride. Les trois charlestons s'étouffent (groupe 1).
- **Mesuré, pas écouté** : départ sous 1 ms, crête bornée, niveau de chaque
  place à 2 dB près d'un kit à l'autre, la grosse caisse de Trap accordée sur
  fa (43,65 Hz), aucun kit trop proche d'un autre. L'effet réel joue le même
  motif sur les huit : crêtes de -4,1 à -0,1 dB. L'oreille n'a pas jugé.
- **Dans le Sampler** : la liste des presets de kit (les siens, puis
  « Factory »), ‹ › passent dedans, un kit sans son les propose en tuiles. Un
  preset à lui du même nom cache celui d'usine. **Dans la Session** : clic
  droit sur « + », « Drum kit ».
- **Un défaut trouvé en chemin** : annuler un kit laissait les sons du kit
  d'après (REAPER garde l'état de l'effet avant que l'effet ait lu sa boîte).
  Il y a maintenant une boîte par compteur, 200 gardées par kit.
- ☐ Jugés à l'oreille : les niveaux entre kits, le caractère.
- ☐ Des couches de vélocité pour les kits enregistrés (l'effet n'en a pas).

**Après la V1**
- ☐ Une banque de plus (pads 17 à 64).
- ☐ Un pad ouvert dans l'éditeur (sa plage, son enveloppe).
- ☐ Glisser une tranche de l'éditeur sur les pads.
- ☐ Les couches de vélocité.
