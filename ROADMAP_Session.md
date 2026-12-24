# CP Session — la feuille de route

Le lanceur de clips de CP Studio, refait en Rust. Commencé le 2026-11-23 au
soir, à la demande de Cedric : « Session, implémenté complètement ».

La spécification est l'ancienne Session (Lua, perdue le 2026-11-20). Il en
reste :
- `CP_Session.lua` du 25 octobre, dans l'historique de Claude ;
- `ROADMAP_Chantiers.md`, intact ;
- les analyses de `Recherche/` ;
- `Loop.lua` et `Cells.lua`, mais seulement dans leur version d'août.

Un inventaire complet en a été tiré le 2026-11-23. Ce qui suit en garde les
règles. Les numéros de ligne renvoient à cet ancien fichier.

## Ce que Cedric a tranché (2026-11-23)

- **Pas de plafond au nombre de colonnes.** Le moteur passe à 128 ports. Le
  port 0 reste à l'écoute du navigateur, et la colonne k joue sur le port
  k + 1.
- **L'overdub fait partie de la Session.**
- **Les colonnes-groupes restent de côté.**
- **Un clip MIDI est gardé dans le projet, sans item caché.** L'éditeur
  l'ouvre.

## L'architecture

| pièce | rôle |
|---|---|
| `cp_engine::lanes` | Le clip MIDI de chaque port, joué dans le fil audio, daté à l'échantillon. Il ne dépend d'aucun battement du fil principal. |
| l'extension du chargeur (`ExtApi`) | Les lanes, l'arrêt daté d'une voix, l'annulation d'un lancement et l'écriture d'une prise en WAV, **sans changer l'ABI**. Un chargeur plus ancien dit seulement que la fonction manque. |
| `cp_session` | Le modèle, pur et testé : colonnes, cases, scènes, lancement quantifié, prises, overdub, suites de lecture (Motion), enregistrement dans le projet. |
| `cp_sessionview` | La vue : grille, en-têtes, scènes, ligne d'arrêt, barre d'outils, tranche de mixage. Elle traduit chaque geste en une `Act`. |
| `cp_module/src/session.rs` | L'application dans REAPER : pistes, état du projet, moteur, éditeur, arrangement. |

**Le temps.** Le moteur ne connaît que l'échantillon. La Session tient une
ligne de temps qui lie les frames du moteur aux noires (`Timeline`). Elle a
deux modes :
- **Free** : la Session a sa propre horloge, qui part au premier lancement et
  joue même transport arrêté ;
- **Follow** : elle suit le transport de REAPER, et donc la clock externe.

Chaque lancement est daté à une frame du moteur, puis posté tout de suite. La
frontière tombe à l'échantillon, même si le fil principal s'arrête.

## Ce qu'elle fait — l'état

✅ fait (avec ses essais), ☐ à faire. Construite dans la nuit du 23 au
24 novembre ; l'auto-test dans le vrai REAPER passe (voir plus bas).

**Le moteur** (dans le chargeur, réinstallé cette nuit-là)
- ✅ Les lanes MIDI : un clip par port, daté à l'échantillon, dans le fil
  audio. Dix minutes sans une note décalée, des blocs de 97 frames.
- ✅ Un autre clip remplace le premier au frame exact. Un arrêt daté. Un
  tempo qui change sans saut. Une édition sans relance.
- ✅ L'annulation d'un lancement qui attend.
- ✅ Les notes probables, tirées à chaque passe.
- ✅ L'arrêt daté d'une voix. La prise écrite en WAV.
- ✅ 128 ports : pas de plafond au nombre de colonnes (127 colonnes).

**Le modèle** (`cp_session`, 28 essais)
- ✅ Les colonnes et les cases :
  - une colonne = une piste montrée dans la console ;
  - une piste disparue qui porte des clips reste, « tenue » (son menu leur
    donne une piste) ;
  - les scènes : au moins 8, et une rangée vide en bas.
- ✅ Le lancement :
  - Q, et sa tolérance ;
  - le début de la case ou le verrou de phase ;
  - recliquer annule un lancement qui attend, ou arrête à la frontière ;
  - un arrêt n'a pas de tolérance.
- ✅ Les scènes. Ctrl garde les autres colonnes. Une case qui joue déjà n'est
  plus arrêtée.
- ✅ La capture d'une scène : rien ne se relance, rien n'est écrasé.
- ✅ La prise MIDI et la prise audio :
  - Rec : la longueur (1 à 32 mesures, ou Free : jusqu'au second clic) ;
  - In : l'attente (0 à 4 mesures, un clic la compte), à part de Rec ;
  - une prise part toujours sur une mesure, quelle que soit Q ;
  - la colonne s'arrête au début de la prise, à la même frontière ;
  - le clip tourne en phase à la fin de la prise ;
  - recliquer annule la prise ou la finit (arrondie à la mesure).
- ✅ L'overdub : une prise par passe, fondue dans la boucle.
- ✅ Les cases audio :
  - la région et la passe ;
  - Loop, ou one-shot à chaque passe ;
  - le tempo de la source, avec sa raison ;
  - le taux ajusté à 2 % près ;
  - Stretch : la version cuite, et la hauteur qui change le temps d'une
    passe en attendant ;
  - sur une piste à instrument, une piste de son sœur.
- ✅ Motion : les 7 suites de lecture, datées à la fin de la passe.
- ✅ Free et Follow :
  - un tempo qui change re-ancre sans saut ;
  - un saut du transport recale ce qui joue et revise ce qui attend.
- ✅ Arrange Rec : un journal de ce qui joue, écrit à l'arrêt.
- ✅ L'enregistrement dans le projet (`CP_Session2`) et la reprise de
  l'ancienne Session.

**La vue** (`cp_sessionview`, planches PNG et gestes)
- ✅ La grille, la barre d'outils, les tranches de mixage, la colonne
  fantôme, le défilement.
- ✅ Les gestes et le clavier de l'ancienne Session ; Espace reste à REAPER.
- ✅ Tout se nomme au survol : aucune phrase à l'écran.

**L'application** (`cp_module/src/session.rs`)
- ✅ L'action, l'icône dans CP Transport, l'onglet du sélecteur, les trois
  places.
- ✅ Les menus :
  - de la case : couleur, longueur, signature, tempo, lecture, lancement ;
  - de la colonne : suites de lecture, cacher, effacer, piste neuve ;
  - de Q et de Rec ;
  - de la tranche : entrée, sortie MIDI, automation, effets.
- ✅ Une case MIDI s'ouvre dans l'éditeur : ses notes reviennent à la case
  et s'entendent tout de suite. La tête suit la lane.
- ✅ Des fichiers déposés :
  - de l'Explorateur, ou du navigateur avec son passage ;
  - sur une case, puis les cases vides en dessous ;
  - sur « + », une piste neuve.
- ✅ Une case glissée dans l'arrangement : un item sur la piste sous la
  souris, à l'instant sous la souris (calé).
- ✅ L'auto-test dans le vrai REAPER :
  - un clip MIDI joué par sa lane fait sonner ReaSynth dans sa piste ;
  - une case audio sonne dans la sienne ;
  - la panique arrête tout ;
  - Arrange Rec écrit un item de 12 notes, ce qui a joué.

**Relu à part** (le 2026-11-24, un sous-agent qui n'avait pas écrit le
code) : les règles du fil audio tiennent (rien n'y alloue, ne libère, ni
n'attend). Il a trouvé 10 défauts, tous corrigés, chacun avec un essai qui
échouait avant :
- une note tenue à une frontière (un arrondi) ;
- un lancement en retard hors phase ;
- le tempo qui changeait sous un clip qui attend ;
- l'overdub qui passait dans le clip suivant ;
- des prises jamais rendues au moteur ;
- une prise relancée transport arrêté ;
- un déplacement qui perdait ce qui joue ;
- un one-shot muet pendant qu'une case attend ;
- le journal d'Arrange Rec après un saut ;
- l'édition d'un clip qui attend.

**Reste**
- ✅ Taire l'arrangement sous une colonne qui joue (2026-11-29, accord de
  Cedric) : comme Ableton, une colonne qui part fait taire les items de sa
  piste (lanes fixes, aucune ne joue ; mesuré le 24 : la piste se tait,
  l'aperçu de la Session passe). Il reste tu après l'arrêt ; Back to
  Arrangement (orange tant que des pistes sont tenues) arrête la Session à
  la frontière et rend chaque piste telle qu'elle était quand sa colonne
  s'est tue. L'état s'enregistre dans le projet. Une piste que Cedric rend
  lui-même n'est plus tenue. Vérifié dans REAPER : une piste normale
  2/0 → 0/1, une piste déjà en lanes fixes 2/0,0 → 2/1,0. Pas mesuré : le
  son sous l'arrangement tu (la carte son était éteinte).
- ✅ Une case audio s'ouvre dans l'éditeur (2026-12-19) : le fichier entier,
  la région en clair, ses bords et la région entière qui se tirent (calés),
  ÷2 et ×2, la boucle ou une fois par passe, le gain, la tête de sa voix.
  Si elle joue, sa voix suit tout de suite (`Session::audio_changed` :
  `voice_region`, puis un saut croisé seulement s'il faut la remettre à sa
  place dans la mesure) ; sa passe suit la région. Une case Stretch attend
  son prochain lancement (sa version cuite vaut pour l'ancienne région).
  Reste : les fondus, la hauteur, le Stretch en direct.
- ✅ La tranche suit la grammaire commune (2026-12-21, demandes de Cedric :
  « un clic sur un insert n'ouvre pas sa fenetre », « un clic sur un envoi
  n'ouvre pas ses reglages », « les modificateurs ne marchent pas ») :
  - un effet : clic = sa fenetre flottante (ou la ferme, comme la console
    de REAPER) ; Ctrl+clic (ou Shift) = contourner ; Alt+clic = retirer
    (un pas d'annulation) ; glisser = le deplacer dans sa chaine ou dans
    une autre tranche, Ctrl au lacher = le copier ; clic droit = son menu.
    Le defaut : la rangee montree etait prise pour la place dans la chaine,
    et les effets du systeme (en tete d'une piste de la WorkStation) ne se
    montrent pas ; tout passe par la vraie place (`session/mix.rs`) ;
  - un envoi : clic = son panneau (le notre, compact : volume, pan, coupe,
    phase, mono, MIDI, mode, canaux de depart et d'arrivee, 3/4 toujours
    offert ; la fenetre de routage de REAPER ne s'ouvre pas sur un envoi,
    elle reste au menu de l'envoi) ; glisser = le niveau (Shift : fin, sans
    saut) ; double-clic = 0 dB ; Ctrl+clic = couper ; Alt+clic = retirer ;
    clic droit = son menu ;
  - le solo comme REAPER (et Guitar Tab, `cp_ui::gesture::SoloHow`) ;
    le fader : clic droit = un menu (0 dB, -6, silence, une valeur) ; le
    vide d'une tranche : clic droit = le menu de la piste ; une case glissee
    copie selon Ctrl AU LACHER ; la molette horizontale : Alt = zoom.
- ✅ Le sidechain au glisser (2026-12-21) : la sortie d'une tranche (la prise
  ronde a droite du pan) ou une ligne d'envoi vide, portee sur un effet
  d'une autre tranche : « Sidechain → ReaComp », un envoi 1/2 → 3/4 sans
  MIDI, la piste d'arrivee a 4 canaux, les entrees 3/4 de l'effet sur ces
  canaux s'il en a (un pas d'annulation). Lachee ailleurs sur la colonne :
  un envoi 1/2 simple. Reste a REAPER : le detecteur d'un compresseur
  (ReaComp : « Detector input » sur l'auxiliaire) se regle dans l'effet.
- ✅ Un pattern du sequenceur de la WorkStation devient un clip (2026-12-21) :
  sa puce se glisse sur la Session (le glisser commun) ou « Send to Session
  ▸ » dans son menu ; la colonne de sa piste, la case visee ou la premiere
  libre en dessous. Les notes d'un tour a la loi du JSFX
  (`cp_fxc::seqclip`, prouve par le vrai EEL2) : la chance devient la
  probabilite de la note, le glisse un legato (un tic de recouvrement), la
  mutation et l'arpege ne se rendent pas.
- ☐ L'automation d'un clip (les courbes de l'ancien AUTO).
- ☐ Le clavier virtuel de REAPER n'entre pas dans une prise : elle lit les
  entrées matérielles.
- ☐ L'arrangement sous Arrange Rec : les items s'ajoutent par-dessus ceux
  qui y sont.
- ☐ L'oreille de Cedric : les prises, l'overdub, Follow avec une clock
  externe.
- ☐ Petits restes de la relecture :
  - un port qui joue hors d'une piste (sortie matérielle) n'a pas de liste
    MIDI : ses notes se perdent ;
  - un port remis à zéro oublie ses notes tenues sans les relâcher.

## Ce qu'on refuse (repris de l'ancienne Session)

- Le modèle de patterns de FL, un tempo ou une signature par scène, les modes de lancement Gate et Repeat, la saisie de notes au clavier de l'ordinateur.
- Un undo général de la grille. Ctrl+Z rend seulement la dernière case effacée.
- Écraser une rangée pleine en capturant une scène.
- Taire les items de l'arrangement un par un : les lanes fixes le font.
