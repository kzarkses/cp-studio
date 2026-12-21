# CP Studio — vers un écosystème complet

Le bilan du 2026-12-19 et l'ordre des chantiers qui en sort. Mis à jour le
2026-12-20 : ce qui est fait est coché dans chaque phase.

Demande de Cedric, ce jour-là : « faire le point sur tout » depuis la perte du
20 novembre. Le moteur a été refait en Rust, mais toutes les fonctions
d'avant ne sont pas revenues. Il veut :
- une Session à la hauteur d'Ableton : l'enregistrer dans l'arrangeur, tout à
  portée de main, ouvrir un clip audio dans l'éditeur ;
- la logique des modificateurs (Alt, Ctrl, Shift + clic ou glisser) respectée
  dans toutes les extensions : « c'est essentiel pour le workflow » ;
- FX Constellation en hub : déplacer les onglets, composer l'interface (le
  Sound Gen à côté des effets, le Seq à côté du Sound Gen), chaque module à
  part entière, et même autonome.

**Comment le bilan a été fait.** Sept agents ont relevé chacun une zone, en
lisant l'ancienne suite et le code Rust au commit 1e3c7c4. L'ancienne suite,
ce sont les feuilles de route survivantes, `Recherche/`, le CLAUDE.md de fin
octobre et les mémoires. L'architecture du hub a eu une contre-expertise.
Les autres relevés sont un seul passage : revoir chaque point dans le code
avant d'y toucher. Les relevés complets, avec leurs preuves `fichier:ligne`,
sont dans `reference/bilan_2026-12-19.md`.

## 1. Où on en est

| zone | état | ce qui manque surtout |
|---|---|---|
| Moteur audio | complet, identique au bit à l'ancien C++, 8 h sans perte | l'étirement et les prises jamais écoutés |
| Places, ancrage, Transport | au-dessus de l'ancienne suite | glisser une icône, écran étroit ; Sampler et Harmony sans nos onglets de docker |
| Navigateur de fichiers | au-dessus (vrai glisser Windows, Recordings) | écoute toujours sur 1/2 ; ouvrir un son dans l'éditeur ; Ctrl/Shift+clic |
| FX Browser | remplace même la liste de REAPER | effets de prise, d'entrée et de monitoring ; presets |
| Guitar Tab | l'application la plus aboutie | détection à régler sur ses prises de la Godin |
| Harmony | neuve (2 décembre) | à juger avec la Godin |
| Session | le cœur est là, et mieux qu'avant | la main (contrôle, sélection, scènes), Arrange Rec complet, case audio dans l'éditeur |
| Éditeur | piano roll MIDI solide, fidèle à REAPER | trois défauts dans une case ; l'audio presque entier |
| FX Constellation | presque entier | mise en page figée, fenêtres autonomes, ce qui passait par gmem |
| Sampler | le maillon faible | jamais entendu, 16 pads, ni vélocité ni découpe |
| Modificateurs | chaque vue a sa logique, codée à la main | une table commune |
| Anciens modules | vidéo, PaintSynth, sélecteur de couleur, analyseurs perdus | 56 actions mortes dans REAPER |

### La Session

Le lancement est daté à l'échantillon et tourne fenêtre fermée. Scènes,
capture, Motion, prises MIDI et audio, overdub, Free et Follow, cases audio
(tempo, Stretch, région), tranches de mixage, arrangement tu, Back to
Arrangement, Arrange Rec : tout existe.

Ce qui manque :
- **La main.** Aucune action REAPER à part « Session - open » : rien pour un
  contrôleur ou une pédale. Pas de sélection multiple, pas de
  copier/coller/dupliquer, pas de gestion des scènes (nom, insérer,
  supprimer). Le clavier est codé en dur. Ctrl+Z ne rend que la dernière case
  effacée.
- **Arrange Rec** écrit seulement à l'arrêt du transport, par-dessus les items
  déjà là. Il oublie les clips qui jouaient avant qu'on le lance, les overdubs
  et les éditions faits pendant la prise, la probabilité. Il écrit l'audio
  d'une colonne à instrument sur la piste de l'instrument, et une prise audio
  30 à 90 ms trop tard. Lancé en Free, il coupe tout.
- **Une case audio** ne s'ouvre pas dans l'éditeur : un clic montre son chemin.
- **Perdus depuis l'ancienne Session** : la probabilité et l'accolade (le
  moteur les joue, rien ne les règle), l'automation de clip, la recette audio
  (ADSR, Tune, Pitch, ENV), les envois et les pastilles FXC/Sampler dans la
  tranche, le clavier remappable, la reprise des cases au Play.

### L'éditeur

Il reprend la table souris de Cedric, ses raccourcis MIDI relus dans REAPER,
sa molette, la palette (accords, arpèges, euclidien, humanize, quantize), les
bends et la saisie pas à pas. Une case MIDI s'édite en direct, même quand elle
joue.

Dans une case de Session, trois défauts :
- Ctrl+Z lance l'annulation de REAPER : il défait la dernière action du
  projet, pas la note ;
- un clic sur une note envoie le curseur de REAPER au temps de la case : si
  REAPER joue, la lecture saute ;
- chaque édition remet la probabilité des notes à 100 % ; le muet se perd.

Côté audio, il n'a que les bords, les fondus, le gain, la hauteur, la vitesse,
inverser et normaliser, et seulement sur un item. Manquent la case audio, la
sélection dans l'onde, les transitoires, la découpe vers les pads, ADSR/ENV,
la recette, AUTO, l'accolade, « lire d'ici », le warp.

### FX Constellation

Refait la nuit du 24 au 25 novembre : pad, Walk et Figures, ROLL, pools,
liens natifs et adoption des projets, Mod Mix, liens sur liens, Map, banques,
macros, presets exacts, snapshots, capture, Sound Gen, séquenceur.

Manquent :
- ce qui passait par gmem : routes rapides (LFO et Seq vers le Sound Gen à
  32 échantillons), sample du Sound Gen ;
- l'enregistrement du clavier de la fenêtre en item MIDI ;
- les vues des effets maison ;
- **les fenêtres autonomes** : avant la perte, le Sound Gen (`CP_SoundGen.lua`)
  et les LFO (`CP_ModLFO`, lancé avec REAPER) avaient chacun leur fenêtre.

La vue est un cadre fixe : trois colonnes, un seul panneau au centre
(Params, Sound Gen ou Seq), un ordre figé. Tous les panneaux suivent la même
piste et se parlent par l'état de la vue (survol, choix du slot, Map). Les
panneaux se construisent déjà dans un rectangle : ce qui bloque le hub, c'est
la géométrie, pas les panneaux.

### Les modificateurs

Ils ne sont une donnée nulle part : chaque vue teste Shift, Ctrl et Alt dans
son propre code. L'éditeur et Guitar Tab suivent REAPER ; les autres non. Les
écarts qui comptent :
- la molette de la Session est à l'envers de REAPER (nue, elle fait défiler
  les colonnes) ;
- Ctrl+clic sur Solo veut dire « exclusif » dans la Session, « toutes les
  pistes » dans Guitar Tab ;
- Arm, dans la Session, désarme d'un clic nu toutes les pistes du projet ;
- un effet de piste a quatre grammaires (Session, FX Browser, Guitar Tab, FXC) ;
- le réglage fin est sur Shift partout sauf la molette des cadrans FXC
  (Ctrl), et la valeur saute quand on appuie sur Shift en plein geste (FXC,
  Transport) ;
- des faders sautent sous la souris (Guitar Tab, FXC, navigateur) ;
- des clics droits agissent au lieu d'ouvrir un menu ;
- le bouton du milieu ne marche que dans 3 fenêtres sur 9 ; la traduction de
  la souris est recopiée 9 fois.

### Côté REAPER

Les 56 actions enregistrées sous `CP_Scripts` pointent vers des scripts
effacés. Quatre touches y mènent : Tab (`CP_ViewFX.lua`), Z
(`CP_DeleteUnderMouse.lua`), C (`CP_ColorPicker.lua`), Ctrl+Alt+X
(`CP_MediaExplorer.lua`). Le double-clic sur un item lance encore
`CP_Editor.lua`. Les outils ImGui de 2025 (Media Properties Toolbar, Track
Navigator, Granulator, Meta Mixer, TTM) survivent en Lua, mais aucune action
ne les lance.

## 2. Les pièges d'aujourd'hui

À connaître tant qu'ils ne sont pas corrigés :
- Session : basculer Free/Follow fait un Panic ; changer d'onglet de projet
  coupe tout ; une seule prise audio à la fois ; une colonne à instrument
  rejoue ses cases audio sur une piste sœur, sans ses effets. (Arm comme
  REAPER depuis le 19 au soir.)
- Un rechargement du module arrête ce que joue la Session : rien ne se
  construit pendant qu'on joue.
- Éditeur sur une case : Ctrl+V colle à 0 quand la case est arrêtée ; un
  bend posé ne s'écrit pas. (Ctrl+Z, curseur et probabilité réglés le 19.)
- Le Sound Gen remplace le son de sa piste.
- **Non résolu (20 décembre)** : le séquenceur de FXC en « Keys arp » ne
  réagit pas aux notes d'un clip de la Session (il réagit au clavier). Le
  code du JSFX traite les deux pareil ; à mesurer : le clip fait-il sonner
  le Sound Gen en « Keys thru » ? REAPER jouait-il ? Et « le playhead
  scintille » : la fenêtre reste à identifier.

## 3. La feuille de route

Chaque phase se termine par quelque chose que Cedric peut utiliser seul. Les
efforts sont des ordres de grandeur.

### Phase 0 — Le 19 décembre au soir

- ✅ **Une case audio de la Session s'ouvre dans l'éditeur.** Demande du
  jour : « surtout pouvoir lire un clip audio venant de Session, et décider
  de sa taille, loop ». Un clic sur le corps de la case (ou « Edit in the
  Editor ») montre tout le fichier, en mesures à la vitesse de la case, avec
  la région qui joue en clair. Les bords se tirent, calés sur la grille
  (Shift : sans magnétisme) ; on tire la région entière pour la déplacer ;
  « ÷2 » et « ×2 » ; double-clic sur la longueur = le fichier entier ; la
  boucle (ou une fois par passe) ; le gain. Si la case joue, sa voix suit
  tout de suite et la boucle repart à sa place dans la mesure (elle reste
  calée sur les autres) ; la passe suit la région. La tête de lecture est
  celle de la voix. Une case Stretch garde sa version cuite jusqu'à son
  prochain lancement. Ctrl+Z dans une case ne défait plus une action du
  projet (« pas encore » dans la barre d'état).
- La jam : REAPER donne le tempo, rien d'autre ne se construit.

### Phase 1 — La grammaire des modificateurs (~2 j)

Le socle de tout le reste : chaque vue construite ensuite en hérite.
- `cp_ui::gesture`, pur et testé : le masque Shift 1, Ctrl 2, Alt 4, Win 8
  (celui de `reaper-mouse.ini`), les gestes, quatre familles de zones (objets,
  temps, réglages, cadres), une table (zone, geste, touches) → action. Les
  défauts sont la grammaire commune ; chaque vue déclare ses exceptions ;
  les écarts de Cedric vont dans un fichier lisible.
- Trois aides partagées : la sélection (clic, Ctrl, Shift, lasso), le réglage
  relatif (Shift fin sans saut, molette = un cran, double-clic = défaut),
  l'appui ou le glisser (le geste se décide au seuil de 4 px).
- Un seul traducteur de la souris pour toutes les fenêtres (bouton du milieu
  partout).
- Puis vue par vue : la Session d'abord, puis FXC, le Sampler, le navigateur,
  Guitar Tab, Harmony.

La grammaire proposée est dans le relevé (section 5). À trancher avec
Cedric : la molette nue sur un bouton (régler ou défiler).

**Fait le 2026-12-19 au soir** (en autonomie, chacun avec ses essais) :
- ✅ Session : la molette comme REAPER (nue = scènes, Alt = colonnes, Ctrl =
  hauteur, Shift = largeur des colonnes), la molette sur un fader, un pan
  ou un envoi le tourne d'un cran ; Arm comme REAPER (un clic = cette piste,
  Ctrl+Alt = elle seule parmi les colonnes ; avant : tout le projet
  désarmé). Décidé en autonomie, réversible : à confirmer avec Cedric.
- ✅ Réglages sans saut : FX Constellation (boutons, curseurs devenus
  relatifs, molette fine sur Shift), CP Transport (tempo, vitesse), Guitar
  Tab (faders de volume relatifs). Shift en plein geste ne fait plus sauter
  la valeur.
- ✅ Le bouton du milieu (la main) : Session, FX Constellation, FX Browser ;
  le Sampler et Harmony le reçoivent.
- ✅ Menus et infobulles : un clic ailleurs ou la souris qui s'éloigne
  ferment un menu ; les sous-menus attendent (200 ms) et tolèrent la
  diagonale ; un clic cache l'infobulle (`popwatch.rs`).
- ☐ Le socle commun `cp_ui::gesture` (la table en donnée) : les correctifs
  ci-dessus sont faits vue par vue, la table reste à écrire.
- ✅ (20/12, 7b7590a) Clic droit = menu là où il agissait, l'action d'avant
  en première ligne : pan de la Session, axe de ROLL et macro de FXC, bouton
  FX de Guitar Tab, forme d'onde du navigateur.
- ☐ Double-clic = défaut là où il manque ; Ctrl/Shift+clic dans les listes
  du navigateur.

### Phase 2 — La Session, à la Ableton (~5 à 7 j)

- **La main** : des actions REAPER (lancer la case choisie, scène N, scène
  suivante, prise, overdub, Stop all, Panic, Arrange Rec) que REAPER sait
  apprendre en MIDI ; la sélection multiple ; copier, coller, dupliquer des
  cases ; les scènes (nom, insérer, supprimer, dupliquer, couleur) ; le
  clavier en données ; l'annulation de la grille (refusée le 23 novembre, à
  reposer).
- **Arrange Rec complet** : les clips qui jouent déjà, les overdubs et les
  éditions pendant la prise, la piste de son d'une colonne à instrument, la
  prise audio calée, le mixer de la Session en automation ; sortir sans
  arrêter le transport ; que faire des items déjà là (remplacer ou écrire dans
  une nouvelle lane : à trancher).
- **La case audio complète dans l'éditeur** (suite de la phase 0) : fondus,
  hauteur, Stretch, et les réglages entendus pendant que la case joue.
- Le décompte, la capture MIDI (garder ce qu'on vient de jouer),
  l'arrangement vers la Session.
- Plus tard : l'apprentissage MIDI dans la grille avec le retour des LED d'un
  contrôleur.

**Fait le 2026-12-19 au soir** :
- ✅ Les actions REAPER `CPSTUDIO_SES_*` : lancer ou arrêter la case choisie,
  la scène puis la suivante, scènes 1 à 8, arrêter la colonne, tout
  arrêter, Panic, Capture, Arrange Rec, Overdub, déplacer la sélection.
- ✅ La sélection multiple (Ctrl+clic, Shift+clic en rectangle, Échap),
  Ctrl+C / Ctrl+V / Ctrl+D, Suppr (Ctrl+Z rend le groupe) ; les scènes :
  insérer (Ctrl+I, menu), dupliquer, supprimer, ce qui joue suit.
- ✅ Arrange Rec : ce qui joue déjà entre au journal ; l'audio d'une
  colonne à instrument va sur sa piste de son ; une prise audio part à sa
  place (plus 30 à 90 ms trop tard).
- ✅ La tranche comme REAPER : effets et envois redimensionnables, les envois
  (niveau, couper, retirer, ajouter).
- ✅ (20/12, 47202e7) Le nom et la couleur d'une scène (clic droit sur sa
  gouttière ; la gouttière s'élargit dès qu'une scène a un nom).
- ✅ (20/12, 702f114) Une prise MIDI (ou un overdub) se voit en direct dans
  l'éditeur, en rouge ; la case relue quand elle se pose, et l'éditeur relit
  une case changée ailleurs (un geste après un overdub n'efface plus rien).
- ✅ (20/12, 3db428d) La clock MIDI externe suivie en lecture, même sans
  Start (la vitesse de lecture suit le maître, « EXT » au transport).
- ✅ (21/12) La tranche suit la grammaire : un effet s'ouvre au clic (la
  rangée montrée n'était pas sa place dans la chaîne), Ctrl+clic le
  contourne, Alt+clic le retire, on le glisse (Ctrl : copie) ; un envoi
  ouvre son panneau au clic (Ctrl+clic : couper) ; le solo comme REAPER ;
  le sidechain au glisser (la sortie d'une tranche sur un effet : 3/4).
- ✅ (21/12) Un pattern du séquenceur devient un clip de la Session (sa
  puce glissée, ou son menu), à la loi du JSFX.
- ☐ Le clavier en données ; le décompte ; la capture MIDI ; sortir
  d'Arrange Rec sans arrêter ; les items déjà là.

### Phase 3 — L'éditeur complet (~6 à 10 j)

- ✅ **La case sûre** (2026-12-19) : sa propre annulation (Ctrl+Z / Ctrl+Y,
  200 pas), un curseur à elle (le clic ne déplace plus celui de REAPER), la
  probabilité gardée, le muet (`Note.mute`, écrit « ,m », jamais joué).
- ✅ (20/12, 702f114) La longueur d'une case à la poignée : une bande au
  pied de la règle, sa fin se tire (calée sur les mesures, Maj : la grille),
  la puce « 2 bars » ouvre la liste des longueurs, la molette ajoute une
  mesure.
- ✅ (20/12, 69dadec) L'accolade (le début de la boucle, une poignée au
  pied de la règle) et la lane de probabilité (l'icône de la lane du bas
  bascule velocité / chance).
- « Lire d'ici » (touche le moteur des lanes : chargeur, REAPER fermé).
- Les transitoires et la découpe vers les pads du Sampler.
- ADSR/ENV et l'établi d'un son (la recette, ses envois).
- AUTO, l'automation de clip, puis le warp.
- Ouvrir un son du navigateur ou un pad du Sampler.

### Phase 4 — La WorkStation (décidée le 20 décembre)

Cedric met FX Constellation au centre (à la place de l'arrangement) et s'en
sert comme endroit central pour créer ; la Session à droite, l'éditeur en bas,
le navigateur et le Sampler à gauche. Ce n'est plus un module : c'est le
centre de travail. Il devient **la WorkStation** ; « Constellation » reste le
nom du pad XY et de la randomisation. Maquette validée le 20 décembre :
https://claude.ai/artifact/2ZcZTwVqxJhTQh63rZ6epy (elle remplace celle du
hub).

Ses modules : la Source (OSC, wavetable, sample, granulaire), les
modulateurs, la Constellation (pad XY et ROLL), les macros, le séquenceur,
la chaîne d'effets avec ses paramètres exposés, le clavier.

**Un seul modèle de modulation.** Plus d'onglets Track / Global, plus de
piste CP MOD : un « + » crée un modulateur (sans limite, nommé, coloré), on
le tire sur n'importe quel bouton de n'importe quelle piste. REAPER ne lie un
paramètre qu'à un effet de sa piste : CP Studio pose une copie cachée du
modulateur sur chaque piste qu'il touche, et toutes calculent la même valeur
(même horloge, même hasard tiré). Un modulateur qui suit des notes et module
une autre piste : CP Studio pose l'envoi MIDI tout seul.

**La Source en plugin Rust** (CLAP/VST3, construit dans le dépôt) : le
wavetable, le sample et le granulaire, plus rapides et plus polyphoniques
qu'en JSFX ; le Sound Gen continue de marcher en attendant.

**Ajouter un effet** : un menu rapide à la souris, le même partout ; le FX
Browser entier devient la catégorie Effets d'un navigateur général à
catégories (Favoris, Effets, Instruments, Patchs, Samples, MIDI, Kits,
Enregistrements).

L'ordre :
1. ✅ La maquette, jugée (20/12).
2. ✅ (20/12) Le menu rapide d'ajout d'effet (`Pop::finder`) : la chaîne
   de la WorkStation, la ligne d'effet vide de la Session, le bouton FX de
   Guitar Tab ; favoris et récents, tout le catalogue à la recherche, « All
   effects… » ouvre le navigateur entier.
3. ✅ (20/12, c342457, d4041ed, 96dafdf) Le modèle de modulation unique : le socle. Les liens des projets
   existants sont repris. Le plan (relevé du 20/12 : aujourd'hui une banque
   `CP_Mod LFO` de 8 slots par piste, et une banque globale `CP_Mod MIDI`
   sur la piste cachée « CP MOD » qui atteint les autres pistes en CC 14
   bits ; les liens sont des plinks, plusieurs sources par paramètre passent
   par le bus Mod Mix) :
   a. `CP_Mod LFO` déterministe : le hasard (Random, S&H) tiré d'un hachage
      du numéro de cycle et d'une graine par slot (nouveaux curseurs en fin
      de fichier) ; la phase libre repart déjà à chaque Play.
   b. `cp_fxc::mods` : les modulateurs du projet (id, nom, couleur, les
      réglages d'un slot), en ProjExtState ; sur chaque piste, la table
      modulateur → slot local (`P_EXT:CPS_MODMAP`). Un modulateur n'a pas de
      limite dans le projet ; une piste en porte 8 à la fois (une banque).
   c. Le panneau Modulators : une liste unique (les modulateurs du projet,
      puis les sources de la piste : ENV, SEQ, NOTE…, macros) ; « + » en
      crée un ; le choisir le pose sur la piste ; un réglage changé passe à
      toutes ses copies ; lier un bouton d'une autre piste = la suivre et
      tirer le même modulateur.
   d. Reprise : chaque slot local allumé devient un modulateur du projet ;
      la banque globale est recopiée dans les pistes qui la lisent (les
      liens MIDI remplacés par des plinks locaux), puis la piste CP MOD n'est
      plus créée.
4. ✅ (20/12, 96bffec) Les panneaux qu'on place (`cp_ui::layout`) et le nom
   WorkStation : sept panneaux, onglets qu'on tire, coutures, dispositions
   Classic (défaut) et Studio (la maquette).
5. ✅ (20/12, a577392) Le navigateur général à catégories (Everything,
   Favorites, Effects, Instruments, Patches, Samples, MIDI, Recordings).
6. ✅ (20/12, b15471b, afe9464, d0c04c0) La Source en plugin Rust :
   « CP Source », un instrument CLAP (16 voix ; oscillateur qui se
   transforme, table de huit ondes, sample, granulaire ; filtre, enveloppe ;
   22 réglages de 0 à 1). `cp_source` (le moteur, pur), `cp_sys::clap` (la
   porte CLAP écrite à la main, son faux hôte `Bench`), `cp_source_clap`
   (le plugin), `cargo xtask source` (l'installe). Dans la WorkStation :
   l'onglet Source la mène (chaque bouton modulable), « + Source » la pose
   et range le Sound Gen, un WAV déposé ou choisi dans le navigateur lui
   arrive par une boîte aux lettres. Auto-test REAPER : posée, un WAV
   reçu, son nom montré.
   Reste : les autres formats que WAV (MP3, FLAC… à décoder par REAPER),
   la forme d'onde du son dans l'onglet, ses propres tables d'ondes, le
   VST3.
7. ✅ (20/12, canevas MTShfrNUSZWNH2ccnNMJFW validé) Le design de la
   WorkStation : le bouton à une ligne (le nom, la valeur au geste ; une
   bulle pour les petits), lier d'un clic en mode Map (2538ccf) ; une
   disposition par taille (sous 900, sous 1300, au-delà ; 2d0db1e) ; le
   séquenceur compact (ee5c548) ; la Source en bandes, accordéon ou
   empilée selon la place (44ecc2c) ; la barre sur une ligne, les modes
   du pad chez lui, des tuiles compactes (329b0bc).
8. ✅ (20/12, a5ecf05) CP Source : trois sons superposés (A, B, C, chacun
   son mode et son son ; filtre et enveloppe partagés ; « + Layer »).
9. ✅ (20-21/12, 7dcadc8 puis 59351a8, 69da8c0) La WorkStation comme la
   maquette, et une seule Source :
   - le dessin sur des jetons communs (rayons, polices, couleurs), le texte
     par DirectWrite comme Chrome, CP Source cachée des listes d'effets ;
   - CP Source v0.3 (128 réglages : PLAY notes/bourdon, poly/mono, glide,
     anti-repliement, gammes, FM, bruit, filtre à 6 types, ampli DAHDSR
     calé au tempo) ; l'onglet Source la montre toujours, le premier geste
     la pose ;
   - une piste Sound Gen se convertit seule à l'arrivée (un pas
     d'annulation, après l'arrêt de la lecture) ;
   - le clavier de la fenêtre joue en vrai MIDI (JSFX « Keys » en tête) ;
     ENV 1-4 sont des enveloppes de note du JSFX Notes, ENV 1 suit l'AMP.
   Auto-test REAPER : PASS (conversion, CP Source cachée, clavier, preset).
10. ✅ (21/12, e229fb9 à 0568c83) La modulation à la fréquence audio dans
   CP Source, et l'ampli en forme (moteur, plugin, routage ; l'interface
   attend sa maquette) :
   - une forme liée à un réglage de CP Source court aussi DANS CP Source, à
     l'échantillon et par voix (TRIGGER, ONE-SHOT, SUSTAIN à la note de
     chaque voix ; LOOP une fois pour toutes, calée comme sa copie de la
     piste) ; modulation d'amplitude, de hauteur, d'index de FM et de
     coupure à la fréquence audio ; le lien de REAPER reste à profondeur
     nulle (la base, l'anneau, la poignée de profondeur : le même modèle) ;
   - la table par une boîte aux lettres (« Mod Table »), une profondeur par
     route en paramètre CLAP (« Depth 1..32 », à l'échantillon,
     automatisable), l'état CPSRC4 (aucun fichier à la réouverture) ;
   - l'ampli d'une voix est une forme : générée des réglages DAHDSR (le son
     de la v0.3 à 4e-5 près) ou dessinée, DLY/A/H/D/S/R en raccourcis ;
   - coût, pire cas (16 voix, 8 routes à 1 kHz par voix) : 185 ms par
     seconde de son contre 61 sans modulation (release ; la v0.3 : 54).
   Reste : voir les routes internes ; les sources de note par voix (NOTE,
   VEL, RAND) ; à entendre dans REAPER.
11. ✅ (21/12) L'ampli de la Source se dessine (la maquette
   `SourceAmpShape`) : la bande AMP montre la forme qui joue (générée, ou
   dessinée et ses boutons en raccourcis), ses points clés tournent Delay,
   A, Hold, D, S, R ; un point posé ou une courbe la rend dessinée (la
   boîte aux lettres de CP Source, les formes « follow AMP » la prennent) ;
   le retour à l'ADSR, les presets (ADSR, Pluck, Pad, Swell, Gate), le
   grand éditeur ouvert sur l'ampli ; Vel passe de PLAY à l'AMP (la note
   douce s'y dessine). Reste : à manipuler et à entendre dans REAPER.

Restent de l'ancien plan du hub : un panneau dans sa propre fenêtre (le
standalone), remplacer ce que faisait gmem, enregistrer le clavier en item
MIDI.

### Phase 5 — Le Sampler complet (~4 à 6 j)

Entendu dans REAPER (la boîte aux lettres relue, un pad qui sonne) ; un kit
neuf jouable d'un contrôleur ; plus de 16 pads (banques) ; la vélocité
(couches, plages) ; la vue d'un pad (note, racine, enveloppe) ; la découpe et
le lien avec l'éditeur ; les modificateurs des pads (Ctrl+glisser copie,
Alt+clic vide) ; l'import d'un ancien kit.

### Phase 6 — Le ménage et ce qui manque encore (au fil de l'eau)

- ✅ (20/12, 70f588a et 6588237) Les actions mortes reprises par le module
  (reconnues à leur fichier absent, rien ne change dans les réglages de
  REAPER) : le double-clic sur un item ouvre l'éditeur, Tab FX
  Constellation, Ctrl+Alt+X le navigateur, Z refait (`cp_sys::under` : une
  enveloppe, une piste ou un dossier, un item, une zone de razor), C refait
  (une grille de couleurs à la souris, pistes sinon items).
- ✅ (21/12, 344fb7b et 79e7c75) Le Sampler et Harmony ancrables comme les
  autres : nos onglets de docker (`DockTabs`) dans leurs vues, une ligne
  chacun dans `docking::DOCK_VIEWS` (la branche `_ =>` de `dock_tabs_tick`
  est partie).
- ✅ (21/12, c1354d3) Une croix sur chaque onglet de nos dockers (et le
  bouton du milieu sur l'onglet) ferme la vue, au lacher, par la ligne de
  son icone dans CP Transport (`tview::VIEW_OPS`) : la bande de REAPER
  cachee, rien ne fermait une vue ancree.
- ✅ (20/12, 3db428d) L'écoute du navigateur et d'Harmony passe par la piste
  choisie (sinon les sorties 1/2), le navigateur dit où.
- ✅ (19/12, 601d8d2) Les effets maison `CP_FC_*.jsfx` dans le dépôt,
  installés par CP Studio. ☐ Leurs vues.
- ✅ (20/12, 3db428d) Les effets du système (CP Sampler, le synthé de
  Guitar Tab, FXC) cachés partout, une seule liste (`cp_fxlist::is_internal`).
- La fenêtre des liaisons (les raccourcis réglables, l'ancien CP_Keymap).
- Plus tard, s'il les redemande : l'inspecteur des items, les analyseurs, la
  vidéo (`ROADMAP_Video.md` de l'ancien dépôt), PaintSynth.

### Phase 7 — La livraison

Celle de `ROADMAP_CPStudio.md`, phase F.

## 4. Les décisions ouvertes

À poser à Cedric au moment du chantier, une à la fois :
- Arrange Rec sur une piste qui a déjà des items : remplacer, ou une nouvelle
  lane ?
- Éteindre Arrange Rec : arrêter le transport (aujourd'hui) ou laisser jouer ?
- Transport arrêté en Follow : tout oublier (aujourd'hui, comme Ableton) ou
  reprendre les cases au Play (comme l'ancienne Session) ?
- Arm dans la Session : exclusif (Ableton) ou bascule (REAPER) ?
- Un clic sur une case vide crée un clip : garder, ou le double-clic ?
- Les lanes de CC et de pitchbend dans l'éditeur : toujours non ?
- Le hub : une seule piste pour tous les panneaux ? une disposition par
  machine, par projet, ou nommée (« Jam », « Sound design ») ?

## 5. Ce que l'écosystème ne fera pas

Repris des feuilles de route : le modèle de patterns de FL, un tempo ou une
signature par scène, les modes de lancement Gate et Repeat, la saisie de notes
au clavier de l'ordinateur.
