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
4. **La guitare en direct** — FAITE le 2026-12-02, `reaper-test` : un accord
   gratte entendu, avec son doigte, et une note en Melody. Harmony ecoute
   l'entree de la piste armee (la choisie d'abord), comme l'accordeur ; un
   bouton guitare dans la barre coupe ou reprend l'ecoute. L'oreille
   (`cp_harmony::listen`) voit l'attaque, retire le spectre d'avant
   (l'accord precedent qui sonne encore) et compare le reste aux 3 500
   doigtes de l'outil : l'accord et ses cases. Une note seule : la note dont
   les harmoniques pesent le plus dans ce qui est neuf ; une note liee :
   YIN. Mesure sur des cordes pincees de synthese : 95 % des 336 accords
   grattes nommes comme leurs notes, une suite ii-V-I qui sonne encore
   entendue juste, **103 a 109 ms** de la premiere corde a la decision (une
   note : 100 a 110 ms), plus la latence d'entree de la carte (ecrite dans
   le journal a chaque ecoute), plus une image. A juger avec la Godin.
   Une recherche note par note (Klapuri) se trompait d'octave ; le reseau
   de Guitar Tab coute 383 ms par fenetre de 2 s : trop lent en direct.
5. **Vers Guitar Tab** — FAITE le 2026-12-02, `reaper-test` : le morceau
   ecrit, Guitar Tab le relit (transcrit, depuis son MIDI, toutes ses
   notes). Une icone guitare sur chaque idee et sur la rangee Song : au
   curseur d'edition, sur la guitare choisie dans REAPER (sinon la premiere,
   sinon une neuve), Harmony pose le couple que Guitar Tab connait : sur la
   piste audio, la suite jouee par les cordes de l'outil (un guide, a
   remplacer en s'enregistrant) ; sur la piste tab, l'item MIDI lie, chaque
   accord au doigte choisi (chacun pres du precedent), une corde par canal.
   Une prise sans analyse mais avec son MIDI se lit depuis le MIDI : rien a
   transcrire, rien a changer dans Guitar Tab. Les sections du morceau
   deviennent des regions de REAPER (« A · Verse »). Un seul pas
   d'annulation.
   Pas encore : la melodie d'une idee dans la tab (il lui faut un doigte),
   les noms d'accords d'Harmony dans la partition (Guitar Tab nomme les
   siens a partir des notes), les sections encadrees dans la tab, la grille
   d'accords par le moteur Pages.
