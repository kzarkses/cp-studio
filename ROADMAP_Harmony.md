# CP Harmony — la feuille de route

Jouer des accords (guitare ou clavier MIDI), les voir nommés en direct, et
voir où ils peuvent aller : des propositions en couleurs, des cercles, des
cycles, pour se laisser emmener et composer. Poser une mélodie et l'entendre
sous plusieurs humeurs. Garder ce qui plaît, en faire un morceau (A, B,
refrain…), puis l'écrire en tablature et en partition.

Demandé par Cedric le 2 décembre 2026 (« Grosse discussion »). Maquette
interactive approuvée le même jour (« J'adore »), puis sa partie « garder et
organiser » refaite et approuvée (« C'est bon comme ça. On peut partir sur
l'implémentation ») : https://claude.ai/artifact/GPLb4NrHwzzfnF2Kmg4gzz

## Ce qui est décidé

- **Jazz d'abord**, et la pop jazz chantée, « belle mais subtile » : deux
  styles (Jazz, Pop jazz) qui changent ce que le cerveau propose en premier.
- **Un outil à part** (une icône à droite de CP Transport), qui parle à
  Guitar Tab : tous les modules forment un écosystème.
- **La guitare de Cedric : une Godin 5th Avenue, branchée par un jack** (pas
  de micro hexaphonique). La guitare en direct passe donc par l'entrée de la
  carte son.
- **La couleur dit la tonalité où un accord mène** : les 12 tonalités font le
  tour de la roue dans l'ordre des quintes. Dans une tonalité, la
  sous-dominante penche côté bémols, la dominante côté dièses ; la tension
  donne la clarté (une dominante brille, une tonique repose). La distance au
  centre dit l'effort.
- **Trois vues pour naviguer** : Orbit (les propositions autour de l'accord
  joué ; en haut la même fondamentale, à droite une quinte au-dessus), Circle
  (les 24 tonalités, le voyage, un clic = une destination), Tonnetz (la
  grille où deux voisins partagent deux notes).
- **Garder et organiser, en trois étages** : Played (tout ce qui est joué,
  gardé seul), Ideas (des suites gardées, avec la durée de chaque accord, et
  leur mélodie), Song (des sections qui RENVOIENT à une idée : changer A
  change tous les A). Glisser-déposer partout (insérer, remplacer au milieu
  d'un accord, sortir pour retirer, Ctrl pour copier), clic droit glissé pour
  choisir (les gestes de REAPER de Cedric), clic droit pour le menu, un seul
  Ctrl+Z pour tout.
- **Le son de l'outil** (écouter une proposition, une idée, le morceau) :
  des cordes pincées (Karplus-Strong) préparées une fois, chargées dans le
  moteur audio de CP Studio comme des clips. Un accord = quelques notes
  lancées à leur frame. Aucune piste ajoutée au projet, aucun changement du
  chargeur.

## Les étapes

1. **Le cerveau, `cp_harmony`** — FAIT le 2026-12-02. Pur, testé : il rend
   exactement ce que rendait la maquette (mêmes propositions, chemins,
   doigtés, humeurs ; les sorties de référence viennent de son code joué par
   Node).
2. **La vue, `cp_harmonyview`** — FAITE le 2026-12-02 : Orbit, Circle, Tonnetz, le panneau (l'accord
   joué, ses lectures, son doigté, les huit suivants, les chemins), le
   tableau Played / Ideas / Song et ses gestes, le mode Melody (la carte des
   routes, les humeurs, le clavier de saisie). Fini quand chaque geste de la
   maquette rend sa `Act` dans les tests et que les planches PNG montrent les
   vues.
3. **L'application dans REAPER** (`cp_module/src/harmony.rs`) — FAITE le
   2026-12-02, `reaper-test` PASS : son icône, ses
   places (arrangement, docker, flottante), le clavier MIDI en direct (des
   accords pour la carte, des notes pour la mélodie), le son, le tableau
   gardé dans le projet. Fini quand `reaper-test` ouvre l'outil, lui fait
   jouer un accord par le moteur et relit le tableau du projet.
4. **La guitare en direct** : l'entrée de la carte son (`cp_audio::capture`) ;
   les notes seules par l'accordeur (YIN, déjà juste au centième), les
   accords par leurs classes de hauteur. Le délai se MESURE avant d'être
   annoncé.
5. **Vers Guitar Tab** : une idée ou le morceau devient un item MIDI sur la
   piste de tab d'une guitare (la corde = le canal, le doigté choisi), avec
   les noms d'accords et les sections ; la grille d'accords par le moteur
   Pages.
