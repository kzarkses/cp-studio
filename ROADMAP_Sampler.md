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
  - le module écrit `Data/CP_Studio/sampler/<kit>.txt` (une ligne par pad) ;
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
| `cp_sampler` | le kit, pur et testé : les pads, la place de chaque paramètre, le texte de la piste, la boîte aux lettres |
| `cp_samplerview` | la vue : la grille 4 × 4, le pad choisi (forme d'onde et sa plage, boutons) ; chaque geste rend une `Act` |
| `cp_module/src/sampler.rs` | l'application dans REAPER : la piste du kit, l'effet, les dépôts de fichiers, l'écoute |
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

**Après la V1**
- ☐ Une banque de plus (pads 17 à 64).
- ☐ Un pad ouvert dans l'éditeur (sa plage, son enveloppe).
- ☐ Glisser une tranche de l'éditeur sur les pads.
- ☐ Les couches de vélocité.
