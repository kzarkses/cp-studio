# CP Studio — ce qu'un agent doit savoir avant de toucher a quoi que ce soit

CP Studio est la suite de Cedric pour REAPER, reecrite en Rust, entierement en
natif : une extension REAPER, sans Lua. Elle remplace CP_Scripts (Lua + C++),
dont le depot a ete efface le 2026-11-20.

**Par ou commencer : `ROADMAP_CPStudio.md`** (les exigences de Cedric, ce qui
est fait, tout ce qui reste, dans l'ordre, avec un critere de fin par etape),
**puis `ROADMAP_Ecosysteme.md`** : le bilan du 2026-12-19 face a l'ancienne
suite et a Ableton, et l'ordre des chantiers qui en sort (modificateurs,
Session, editeur, hub FX Constellation, Sampler). Ses releves detailles, avec
preuves : `reference/bilan_2026-12-19.md`.

## 1. D'ou on vient

- Le materiel de l'ancien depot est sur `E:\CP_Scripts_recovery_20261120`
  (lire `LISEZMOI.md` la-bas). Trois copies : E:, `D:\CP_Scripts_sauvegarde`,
  Google Drive de Cedric (`Mon Drive\CP_Scripts_sauvegarde`).
- L'ancien moteur C++ (audio + dessin) sert de REFERENCE au portage : on le
  compile a cote du code Rust, on donne les memes entrees aux deux, et ils
  doivent rendre la meme sortie (son echantillon par echantillon, pixels).
- Ce qui a ete decide et pourquoi : Rust pour que le compilateur attrape les
  erreurs de memoire et de fils AVANT qu'elles fassent tomber REAPER chez
  Cedric ; tout natif parce que la seule raison de l'ancienne separation C++ /
  Lua (une extension ne se recharge pas) est levee par le rechargement a chaud.

## 2. Comment c'est range

| crate | role |
|---|---|
| `cp_abi` | le contrat binaire entre le chargeur et le module (la SEULE frontiere binaire) |
| `cp_sys` | la seule porte vers REAPER et Windows, et les primitives temps reel (`rt`) : tout le code `unsafe` est ici |
| `cp_engine` | le moteur audio (voix, ports, vivier, horloge), en Rust sur, sans REAPER |
| `cp_audio` | le moteur DANS REAPER : apercu permanent par port, crochet de bloc, decodage des fichiers par REAPER sur un fil de travail, pics de forme d'onde ; l'entree de la carte son pour l'accordeur (`capture`, un anneau rempli dans le crochet, ABI 7) |
| `cp_oracle` | l'ancien moteur C++ compile en DLL, pour comparer `cp_engine` a lui, et le programme C++ qui verifie nos tables virtuelles contre le SDK (tests seulement) |
| `cp_gfx` | le moteur de dessin : rasteriseur a couverture exacte, chemins, texte (cache de glyphes), PNG, sans Windows |
| `cp_ui` | le toolkit : theme, evenements, icones Lucide (SVG), champ de saisie, defilement ; `topbar` : LA barre du haut, une seule source (mesures, fond, cases, titre) lue par la WorkStation et la Session, un essai compare leurs pixels ; `pop::tracks` : la liste des pistes |
| `cp_browser` | le navigateur de fichiers (jalon 1), sans Windows : il se teste avec le vrai moteur et se dessine en PNG. En tete, Recordings (le dossier d'enregistrement de REAPER, `GetProjectPathEx`), le plus recent d'abord, relu quand le disque change ; puis les dossiers de Cedric (ExtState `browser_folders`, ajout par la boite de Windows ou import des raccourcis de l'Explorateur de medias). Les bases MediaDB sont cherchees, plus montrees. Couleurs : `Theme::reaper` (listes de REAPER) |
| `cp_tab` | CP Guitar Tab : Basic Pitch (reseau, poids Apache-2.0 dans `src/bp_weights.bin`, voir NOTICE), decodage des notes, reechantillonnage, doigte, MusicXML, l'accordeur (`tuner`, YIN, juste au centieme) ; teste contre onnxruntime (`tools/make_fixture.py`) |
| `cp_transport` | CP Transport, la barre qui remplace le transport de REAPER (transport, compteur, tempo, icones d'actions, selecteur de vues, accordeur dans le compteur a l'arret ou a sa place au centre), sans Windows : chaque geste rend une `Act` ; habille du theme de REAPER par un `Skin` |
| `cp_tabview` | L'arrangeur de CP Guitar Tab, sans Windows : des pistes de guitare hautes (en-tete : armer, entree, ecoute, M/S, deux volumes, son de la tab ; couches audio / MIDI / partition / tab alignees), une tablature par item (corrections, fantomes, detection reglable par item), l'inspecteur ; chaque geste rend une `Act` (planches `%TEMP%\cp_tabview_*.png`) |
| `cp_roll` | le modele de notes de l'editeur, pur (porte de `Roll.lua`) : selection, gestes, transformations, gammes ; `feel` = ce qu'une case JOUE de ses notes (transposition, velocite, gate, swing, humain, chance, gamme), une seule regle pour le moteur, l'export et le dessin ; `make` = les six outils qui ecrivent des notes (Chord, Arp, Euclid, Strum, Chop, Ramp), toujours dans la gamme ; `beats` = les rythmes de batterie tout prets, ecrits par sons et poses sur les notes du kit par le nom de ses pads ; le canal d'une note ne change jamais (Guitar Tab y range la corde) |
| `cp_editview` | la fenetre de l'editeur, sans Windows : piano roll (Fit / Notes, couleurs par canal, hauteur ou velocite, velocite) et clip audio (onde, rognage, fondus, gain, hauteur, vitesse) ; la table souris et la molette de l'utilisateur ; une fenetre plus grande montre les memes rangs et les memes noires, plus grands (`hold` : la reference est ce qu'on montre, en nombres reels, et ne change que par un zoom ou un defilement) ; le panneau de gauche (`panel`) : une bande d'icones, une section ouverte et une epinglee (Clip, Feel, Notes, Time, Make ; Clip, Sound, Amp, Time pour l'audio), et les notes JOUEES dessinees par-dessus les notes ecrites ; chaque geste rend des `Act`, et une case s'ecrit toujours en entier (`CellLive` pendant le geste, `CellCommit` au lacher) (planches `%TEMP%\cp_editview_*.png`) |
| `cp_sampler` | le kit du Sampler, pur : les pads, la place de chaque parametre de l'effet « CP Sampler » (`cp_module/src/cp_sampler.jsfx`), ce que la piste garde (`P_EXT:CPS_SAMPLER`), la boite aux lettres de l'effet (`mailbox` : un fichier par compteur, sinon une annulation relit celle du geste d'apres) |
| `cp_drums` | les kits d'usine du Sampler : six synthetises par notre code (`kits.rs`, memes places partout, 24 bits, faits au premier besoin sous `Data/CP_Studio/sampler/factory/`, refaits quand `VERSION` monte), deux enregistres en CC0 (`kits/`, avec leur licence et leurs sources, poses par `cargo xtask install` et `bundle`). Une recette changee = monter `VERSION`. Planches et mesures : `%TEMP%\cp_drums_*.png`, `cp_drums_mesures.txt` |
| `cp_samplerview` | la vue du Sampler, sans Windows : la grille 4 x 4, le pad choisi (forme d'onde et sa plage, boutons) ; chaque geste rend une `Act` (planches `%TEMP%\cp_sampler_*.png`) |
| `cp_harmony` | CP Harmony, le cerveau, pur : accords et tonalites (couleurs), ce qu'un accord peut etre et ou il peut aller (propositions, chemins, cycles), doigtes de guitare, une melodie sous six humeurs, idees et morceau (`ROADMAP_Harmony.md`) ; il rend exactement ce que rendait la maquette approuvee ; l'oreille (`listen` : l'accord gratte compare aux doigtes connus, la note jouee), la voix de l'outil (`pluck` : corde, passe-bas, salle ; le rendu d'une suite) |
| `cp_harmonyview` | la vue de CP Harmony, sans Windows : Orbit, Circle, Tonnetz, le panneau (l'accord joue, ses lectures, son doigte, les suivants, les chemins), Played / Ideas / Song et le glisser-deposer, le mode Melody (la carte des routes des humeurs, la saisie) ; chaque geste rend une `Act` (planches `%TEMP%\cp_harmony_*.png`) |
| `cp_scope` | Scope, voir le son, sans Windows : `Source` recoit le son au fil de l'eau (sonie BS.1770, crete vraie, onde par mesure) et ne coute rien au silence ; neuf vues (Spectrum, Loudness, Goniometer, Wave, Spectrogram, Field, Notes, Terrain, Bloom) dans des panneaux qu'on choisit, deux sources au plus, le plein ecran ; `mini` = les memes en petit, posees par `cp_module/src/scopemini.rs` dans le transport, dans la tranche Master de Session et derriere la courbe d'EQ 3 : l'hote dessine le fond, `Mini` les marques, et les images s'arretent quand le son s'arrete (planches `%TEMP%\cp_scope_*.png`) |
| `cp_source` | la Source de la WorkStation, pure (v0.3) : l'instrument (16 voix, notes ou bourdon ; trois couches oscillateur, table d'ondes, sample, granulaire, nees en sinus, chacune son allumage : A allumee, B et C non ; filtre, enveloppe DAHDSR calable), ses 168 parametres de 0 a 1 (128 du son dont 3 sorties, 33 de la modulation interne, « A On », la source et le type de la FM de chaque couche ; un neuf se pose A LA FIN), la lecture des WAV, la boite aux lettres d'un son, la table de la modulation par une memoire partagee du processus (`modlive`, `cp_sys::shm`, sans fichier). L'ampli est une forme (`cp_shape::amp`, le son de la v0.3 a 4e-5 pres, oracle `v03.rs`) ; LA MODULATION INTERNE (`modu`, `modrt`) : une forme liee a un de ses reglages y court a l'echantillon et par voix (une table de 16 formes et 32 routes, une profondeur par route), le lien de REAPER reste a profondeur nulle (`cp_fxc::srcmod`, `cp_module/src/fxc_srcmod.rs`) Dans la WorkStation : un instrument du systeme (cache, hors de ROLL) ; le clavier de la fenetre joue du vrai MIDI par le JSFX « FX Constellation - Keys » (en tete de chaine), les modulateurs de la piste sont des formes (`cp_shape`) ; une forme SUSTAIN peut suivre l'ampli (« follow AMP », l'ENV 1 d'avant) ; une piste du Sound Gen se convertit quand la WorkStation y arrive (`cp_fxc::convert`, `cp_module/src/fxc_convert.rs`) |
| `cp_fxcview` | la vue de la WorkStation, pure (ni REAPER ni fenetre) : ses panneaux, PATCH, ses gestes rendus en actes. LES OSCILLATEURS (`osc`, la maquette `Osc.dc.html`) : A, B, C toujours la, une taille fixe et les memes places dans les quatre modes, en lignes ou en cartes ; un reglage sans effet est estompe (`Live::acts`) et ROLL le laisse, sauf choisi a la main. LA FM d'une couche (clic droit sur son bouton) vient d'une couche, d'elle-meme ou du bruit, en phase, lineaire, exponentielle, anneau ou amplitude ; l'onde se dessine par la loi du moteur (`cp_source::fm_draw`). LES EFFETS (`device`) : UNE liste, dans l'ordre de la chaine ; le de d'un effet (eteint : ROLL le laisse, ses modulations restent) et sa punaise (`CP_FXC_pin` : garde sa place ; `CP_FXC_last` : en fin de chaine). LES AXES DE ROLL (`axisui`) portent leur reglage sur leur pastille : tirer, ou le clic droit. UN REGLAGE MENE (une source ou le pad : `PState::led`, jamais « a des sources ») montre sa base, un geste ecrit sa base. UNE PISTE SANS WORKSTATION (`start`, `cp_module::fxc_blank`) le dit et ne recoit rien avant « Synth » ou « Effects ». LA PISTE (`topbar`, `cp_module::fxc_track`) : sa couleur, son numero et son nom dans la barre, de quoi en changer (fleches, molette, liste, Alt+gauche / droite) ; changer de piste la choisit dans REAPER et emmene le verrou. Les planches des tests : `%TEMP%\cp_fxc_*.png` |
| `cp_shape` | Shape, le modele unique de la modulation, pur : des points (courbe, marche, arc de sinus), quatre modes (LOOP, TRIGGER, ONE-SHOT, SUSTAIN), vitesse, duree ou division, hasard par cycle ; le coureur exact (`Runner` : une forme et son etat `Core`, que CP Source fait courir par voix ; `Core::render` a l'echantillon, au bit pres), l'ampli en forme (`amp` : la loi DAHDSR, les raccourcis sur un dessin), les douze presets, l'edition, le texte, LE CANAL VIVANT (`live` : les points par la memoire partagee gmem, que l'extension atteint par la machine EEL2 de REAPER, `cp_sys::fxc::Gmem` (`eel_gmem_attach` + `NSEEL_*` ; REAPER ne lui donne PAS `gmem_attach/read/write`, qui sont aux scripts), une region par instance, deux tampons et une version, sans fichier ; la boite aux lettres n'est plus qu'un repli, relu par @slider, jamais @block) et la carte du JSFX « FX Constellation - Shapes » (16 formes par piste, prouve egal au coureur par le vrai EEL2, `tests/jsfx_exact.rs`). LE RACCORD : une forme qui change en courant (points, mode, division, polarite, graine) garde sa phase et son etat, sa sortie glisse en 20 ms (`GLIDE_S`), au coureur, au JSFX et dans CP Source ; calee, le bouton RATE parcourt les divisions par duree reelle (`rate`). Dans la WorkStation : les modulateurs d'une piste (`cp_fxc::mods`, sources 301..316) ; les LFO de la banque et ENV 1-4 d'avant y migrent au meme son (`cp_fxc::migrate`, `cp_module/src/fxc_shapes.rs`, `cp_fxc/tests/migrate_exact.rs`) ; les enveloppes d'un Sound Gen converti y vont tout droit, a la loi exacte (`cp_fxc::convert::sg_env_shapes`, sans JSFX Notes). Le grand editeur (`cp_fxcview::big`, la maquette `ShapeEditor.dc.html`) : une carte par-dessus la WorkStation, chaque geste par `cp_shape::edit`, ecrit une fois par image au plus (ses points seuls, par le canal vivant : ni reglage relu, ni piste, ni liens) et au relachement (le chemin entier, un pas d'annulation) ; chaque image ne repeint que la colonne qui change ; le journal dit ce qu'un geste a coute (« Shapes, un geste ») ; planches `%TEMP%\cp_fxc_big_*.png`. La bande AMP de la Source (`cp_fxcview::amp`, la maquette `SourceAmpShape.dc.html`, le modele `cp_fxc::srcamp`) : le puits montre l'ampli qui joue (genere ou dessine) et le dessine sur place ; ses points cles tournent Delay, A, Hold, D, S, R ; poser un point ou courber rend l'ampli dessine (`P_EXT:CPS_SRCAMP`, la table de CP Source, `cp_module/src/fxc_srcamp.rs`), les boutons en raccourcis ; presets, retour a l'ADSR, le grand editeur sur l'ampli (`amp::AMP_SLOT`) ; planches `%TEMP%\cp_fxc_amp_*.png` |
| `cp_source_clap` | « CP Source.clap » : `cp_source` en plugin CLAP (instrument stereo) par la porte `cp_sys::clap` ; 168 reglages (128 du son, « Mod Table », « Depth 1..32 », « A On », « A..C FM From », « A..C FM Type »), l'etat CPSRC4 (la table de la modulation dedans) ; teste par le faux hote `Bench`, installe par `cargo xtask source` |
| `cp_theme` | Le theme de REAPER lu tel quel, sans Windows : zip, DEFLATE, PNG (identique a WIC sur 3473 icones), images a bord rose (`Nine`), vignettes d'etats (`Frames`), images par echelle (`150/`, `200/`) |
| `cp_setup` | le paquet d'installation « CP Studio Setup.exe » : REAPER portable, la suite et les reglages de ce PC en UN fichier a double-cliquer (blocs LZMS de Windows au bout du programme) ; les chemins, la carte son et les projets absents s'adaptent, les mots de passe restent ici ; n'emporte que la configuration, ce qui est a nous, et les dependances REELLES du reste (`used` : suivies depuis les touches, menus, macros, modeles et le registre de ReaPack) |
| `cp_check` | « Audio Check.exe », un programme a part, pour n'importe quel PC (Windows 10, droits d'administrateur) : il ecoute les coeurs 20 s (`cp_sys::ktrace`, une session ETW a lui), dit quel pilote bloque celui de la carte son (`judge`, pur), et deplace les interruptions de son controleur sur un coeur calme (`cp_sys::irq`, le reglage documente de Windows, effet au redemarrage, Undo rend celui d'avant). Planches `%TEMP%\audio_check_*.png` ; `--example read_etl` relit une trace deja prise. Son GARDIEN (`guard`, `--guard`) tourne sans fenetre par une tache de Windows : quand une sortie joue, il compare ce que Windows y puise a la vitesse de la carte (`cp_sys::wasapi`, `drift` pur), et relance le service audio quand elle derape ; REAPER lui prete la carte (`cp_sys::release`, `lend_card` du chargeur), jamais s'il joue ; jamais non plus pendant qu'un programme tient un micro. Pose dans `Program Files\Audio Check` (journal `guard.log`) par le bouton Guard ou `--guard-on`. `--example guard_watch` mesure sans reparer |
| `cp_hot` | le rechargement a chaud : surveiller, copier, charger, passer l'etat |
| `cp_loader` | `reaper_cp_studio.dll`, la petite DLL FIXE que REAPER charge au demarrage |
| `cp_module` | `cp_module.dll`, tout le code de CP Studio, recharge a chaud |
| `cp_fixture` | un module minuscule pour tester le rechargement |
| `xtask` | `cargo xtask check / module / install / source / reaper-test / bundle / audio-check` |

Le chargeur tient TOUT ce que REAPER et Windows connaissent (battement,
actions, classe de fenetre, fenetres) et le transmet au module courant. Les
fenetres survivent donc a un rechargement, et le nouveau code les repeint.

LES PLACES NATIVES (ABI 6, `cp_loader/src/places.rs`) : une de nos vues A LA
PLACE d'une vue de REAPER (l'arrangement, le transport). On masque la vue
native, on lit le rectangle que REAPER continue de calculer pour elle, et on y
pose la notre. C'est le chargeur qui tient la place (gardien a chaque
battement) et qui la rend : quand le module la rend, tombe en faute, quand
notre vue meurt, a l'arret. Un transport natif qui reapparait, c'est Cedric
qui l'a rallume : on lui cede. Une vue posee ne recoit pas ses touches par
REAPER : le crochet clavier les lui livre (`rui::deliver`). Une fenetre peut
etre sans clavier (`set_keyless` : le transport).

Le moteur audio vit dans le chargeur (`cp_audio`) : une retouche du module ne
coupe jamais le son. Le module le pilote par `HostApi::audio` (ABI 2) avec des
entiers a generation (clips, voix) : 0 n'est jamais valide, un handle perime est
refuse. Changer le moteur = reinstaller le chargeur, REAPER ferme.

LE FIL AUDIO SE TIENT LOIN DU COEUR 0 (`cp_audio::place`, `cp_sys::cores`) :
Windows y met les interruptions, et le pilote NVIDIA l'y bloquait jusqu'a 2 ms
(mesure le 2026-12-24 ; un bloc de 64 dure 1,45 ms). Le crochet place son propre
fil a son premier bloc, un fil neuf se place a son tour ; une preference de
Windows 10 (« CPU sets »), rien sur un PC de moins de quatre coeurs. Le journal
le dit (« fil audio ... : loin du coeur 0 »).

## 3. Les regles non negociables

1. **`unsafe` n'existe que dans `cp_sys`.** Les autres crates le refusent a la
   compilation. Seules exceptions : les trois points d'entree exportes, generes
   par `export_reaper_plugin!`, `export_module!` et `export_clap!` (le plugin
   « CP Source »), et `cp_oracle`, qui pilote
   une DLL C++ et n'est jamais livre. Chaque bloc `unsafe` porte un commentaire
   `SAFETY:` (clippy le verifie).
2. **Aucune panique ne traverse une frontiere `extern "C"`.** Elle ferait
   avorter REAPER avec le projet ouvert. Tout point d'entree passe par
   `cp_sys::guard`. Un module qui panique est mis de cote jusqu'a la
   construction suivante ; REAPER continue.
3. **Le module ne confie jamais a REAPER ou a Windows un pointeur vers son
   propre code** (son code disparait au rechargement) et ne lance jamais un fil
   qui survive a `shutdown`.
4. **Jamais de verrou tenu pendant un appel vers le module** : il rappelle
   l'hote. Et jamais d'attente sur un chemin reentrant : `try_lock`, et `BUSY`
   si c'est occupe.
5. **L'ABI est un entier.** Le monter = recompiler les deux cotes et reinstaller
   le chargeur REAPER ferme. Un module d'un autre ABI est refuse et l'ancien
   reste en place.
6. **La cible est un PC de 2005** : pas de `target-cpu=native`, rien au-dela de
   SSE2. Le runtime C est lie dans la DLL (`crt-static`).
7. **Le module se recompile en moins de 20 s** (`cargo xtask module` le mesure ;
   0,6 s le 2026-11-21). Au-dela, on redecoupe.
8. **Aucune dependance externe pour l'instant.** En ajouter une est une
   decision (temps de compilation, chaine d'approvisionnement), pas un reflexe.
- L'ANNULATION. Un reglage d'effet ecrit HORS d'un bloc d'annulation en fait un,
  « Edit FX parameter », 0,4 s apres (mesure le 23 decembre) : ce que le module
  ecrit de lui-meme (une table deduite, une boite aux lettres) ne passe donc
  jamais par un reglage, sinon Ctrl+Z tombe au milieu d'un geste et « Refaire »
  se perd ; un bloc clos a 0 n'y change rien et casse le pas suivant. A
  l'inverse, un effet dont AUCUN curseur n'a ete ecrit garde son ancien etat
  dans le pas : des points passes par gmem ne s'annulent que si un curseur est
  reecrit au relachement, dans le bloc (`App::shape_put`).

- LA PRISE DE SCOPE (`cp_sys::fxtap`, `cp_module/src/scope/tap.rs`). Regarder
  une piste pose un JSFX au bout de sa chaine ; le module l'ignore A LA SOURCE :
  tout compte d'effets de `cp_sys` passe par `chain_len`, tout ajout a la fin
  par `chain_slot` (un essai le garde). Son identite se LIT, jamais ne
  s'ecrit. La maitre n'a aucun
  effet : le chargeur garde ce qui sort de la carte (`cp_audio::outtap`, EXT 3)
  et `App::scp_master` rend la source unique que toutes les vues partagent ;
  `App::scp_eq` rend ce qui entre dans un EQ 3.
- UN EFFET POSE SANS PAS D'ANNULATION passe par le TEXTE de la piste
  (`cp_sys::taptext`). `TrackFX_AddByName`, `TrackFX_CopyToTrack` et
  `TrackFX_Delete` posent chacun un pas, meme dans un bloc clos a 0 ;
  `SetTrackStateChunk` n'en pose aucun, garde Refaire, et ne recharge rien
  (chaque effet se reconnait a son `FXID`). Un effet qui tourne part vide de
  son contenu, sinon il relit son etat. ⚠ Un effet HORS LIGNE ou MANQUANT part
  EN ENTIER, sinon ses reglages sont perdus : le signe sur est `fx_ident` vide.
  Apres coup tout est relu, et la piste reprend son texte au moindre manque.
- LES PISTES SE CALCULENT EN AVANCE (deux dixiemes de seconde) : ce qu'un JSFX
  ecrit dans gmem n'est pas encore entendu. `scope/ring.rs` lit par la
  `play_position` de chaque bloc, sinon une piste devancerait la maitre. gmem se
  lit par bloc (`Gmem::read_block` : 3200 valeurs en 0,03 ms, 0,25 une a une).

- LES TOUCHES GLOBALES. Un raccourci que l'utilisateur a declare « global »
  dans REAPER (section 102 de `reaper-kb.ini` : Ctrl+Z, par exemple) part AVANT
  le crochet « accelerator » : aucune vue ne le voyait. Le chargeur repond a
  `hwnd_info` (`cp_loader/src/views.rs`, `Early`) : la vue visee traite la
  touche tout de suite, et ce qu'elle ne prend pas reste global. Rien a faire
  dans une vue neuve : son crochet clavier suffit. Une case de la Session
  s'annule par son histoire (`cp_module/src/cellhist.rs`), jamais par REAPER.

- LES MODIFICATEURS DE LA SOURIS, les memes dans toutes les vues : Maj = fin (ou
  sans aimant), Ctrl + glisser = copier, Ctrl + clic = basculer, Alt + clic =
  enlever, double-clic = le defaut, clic droit = le menu. AltGr vaut Alt a la
  souris (`cp_module/src/modkey.rs`), pas au clavier.

## 4. Travailler

- `cargo xtask check` avant chaque commit : formatage, clippy sans
  avertissement, tous les tests.
- `cargo xtask module` : reconstruit le module. REAPER, s'il tourne, le
  recharge seul en environ 1 s (sondage 250 ms + stabilite 300 ms + 30 ms
  d'echange). La construction cassee est refusee, l'ancien module reste.
- `cargo xtask install` : seulement quand le CHARGEUR change. REAPER doit etre
  ferme (la commande le dit s'il ne l'est pas). Ecrit aussi
  `UserPlugins\reaper_cp_studio.module`, qui pointe sur le module de
  developpement (`target\debug\cp_module.dll`).
- `cargo xtask source` : construit le plugin CLAP « CP Source » et le copie en
  `%LOCALAPPDATA%\Programs\Common\CLAP\CP Source.clap` (`install` le fait
  aussi). Un plugin ne se recharge pas a chaud : si REAPER le tient, le nouveau
  prend effet a son prochain demarrage. REAPER le voit apres un examen des
  plugins (au demarrage, ou F5 dans sa liste d'effets).
- `cargo xtask bundle [dossier]` : refait « CP Studio Setup.exe » (REAPER doit
  etre ferme). Il porte la licence de REAPER et des reglages personnels :
  JAMAIS dans le depot, jamais partage. Il installe dans
  `%LOCALAPPDATA%\Programs\CP Studio`, sans droits d'administrateur, sans
  toucher a un REAPER deja la. REAPER 7.75 n'est portable que si le
  `reaper.ini` a cote de `reaper.exe` porte la ligne `wnd_state` : sans elle,
  il ouvre `%APPDATA%\REAPER`. Un REAPER d'essai se lance donc avec
  `-cfgfile <chemin entier>\reaper.ini`, qui force le dossier.
  `"CP Studio Setup.exe" --into <dossier>` : un essai, tout dans ce dossier.
  Il dit ce qui voyage et ce qui reste ; `cp_bundle` avec la sortie `-` le dit
  sans rien ecrire. Un script absent de CE PC garde sa ligne dans
  `reaper-kb.ini` : CP Studio reprend les actions de l'ancienne suite, dont il
  ne reste que ces lignes et les touches qui les visent.
- Dans REAPER : actions `CP Studio: Show status`, `CP Studio: Reload module
  now`. Journal : `%APPDATA%\REAPER\cp_studio.log` (la session precedente dans
  `cp_studio.prev.log`).
- Retirer CP Studio de REAPER : supprimer `UserPlugins\reaper_cp_studio.dll`
  (REAPER ferme).

## 5. Ce que les tests prouvent, et ce qu'ils ne prouvent pas

- `cp_hot/tests/reload.rs` : chargement, rechargement avec passage de l'etat,
  panique rattrapee, construction cassee refusee, dechargement, menage.
- `cp_sys/tests/fake_reaper.rs` : le VRAI `reaper_cp_studio.dll` charge par un
  faux REAPER avec les structures exactes du SDK : version refusee,
  enregistrements, actions, rechargement par le battement, fermeture.
  Il compile dans un dossier FIXE, `%TEMP%\cp_fake_reaper` : depuis deux copies
  de travail a la fois il se trompe (« cannot find ») ; donner alors un TEMP a
  chacune.
- `cp_sys/tests/fake_reaper.rs` joue aussi le FIL AUDIO de REAPER : crochet
  « pre », chaque apercu tire sa source par la table virtuelle, crochet
  « post ». La boucle de test s'y repete exactement, aucun compteur de perte ne
  bouge.
- `cp_oracle/tests/pcm_abi.rs` : un programme C++ compile contre le SDK appelle
  notre `PCM_source` par ses methodes C++, nous tend une source C++ que nous
  appelons par notre table, et donne la disposition des structures
  (`PCM_source_transfer_t`, `preview_register_t`, `audio_hook_register_t`).
  Le SDK est cherche dans `$REAPER_SDK`, sinon `../reaper-sdk/sdk`.
- `cp_audio` : a vitesse 1 la sortie est la matiere au bit pres, une section
  joue exactement sa matiere, le decodage rend chaque echantillon a sa place,
  les pics encadrent le vrai min/max a tout zoom.
- `cp_oracle/tests/differential.rs` : `cp_engine` contre l'ancien moteur C++,
  sur les memes commandes. Sorties IDENTIQUES AU BIT, memes dates de bloc, memes
  etats publies. Des scenarios par comportement, plus 300 graines de fuzz. Il a
  ete verifie qu'il mord : un ordre de multiplication change (1 ULP) et un
  fondu de 4 ms au lieu de 5 sont tous deux attrapes.
- `cargo xtask reaper-test` : le VRAI REAPER, lance depuis un dossier vide
  avec `CP_STUDIO_SELFTEST=quit`, en silence (gain 0). Il relit deux WAV par
  REAPER au bit pres, fait tourner le moteur (compteurs de pertes), pose une
  section dans le projet vide, ouvre le navigateur, mesure la cadence de
  l'ecran et les images en retard, l'ancre puis le rend flottant, photographie
  ses fenetres dans `%TEMP%\cp_selftest`. Puis les places natives : CP
  Transport pose exactement sur le transport natif masque, qui lui cede la
  place quand on le rallume ; le navigateur a la place de l'arrangement (ses
  touches, le rechargement a chaud, Arrange / Browser), et sa place d'origine
  rendue. REAPER doit etre ferme. A lancer
  apres chaque changement du chargeur. A la fin, xtask ARRETE REAPER : le
  test laisse un projet sans nom modifie (« Quit » demandait « enregistrer ? »
  et attendait), et une sortie propre reecrirait reaper.ini, la configuration
  de Cedric, avec l'etat que le test laisse. Les boites encore ouvertes sont
  citees (« Error opening devices » : sa carte son est eteinte).
- `cp_browser` : ses tests ecrivent des PNG (`%TEMP%\cp_browser_*.png`) :
  les REGARDER apres un changement de dessin. Idem `cp_transport`
  (`%TEMP%\cp_transport_*.png`) ; `cargo test -p cp_transport -- --ignored`
  l'habille du theme COURANT de la machine (`cp_transport_skin_*.png`).
- `cp_theme` : un faux theme dont on connait chaque pixel
  (`tests/fixtures/theme.zip`, `tools/make_fixture.py`) ; `--ignored` compare
  notre PNG a WIC sur `Data/toolbar_icons` et decode tout le theme courant.
- Les icones de CP Studio dans REAPER : les images NATIVES d'abord (theme
  courant, puis `Data/toolbar_icons`), a leur taille et a l'echelle de l'ecran,
  jamais reduites a la main (c'est ce qui floutait). Lucide seulement a defaut.
- `cp_tab` : le reseau contre le VRAI modele (onnxruntime) a 1e-4 pres, les
  notes d'un signal connu, le reechantillonnage (hauteur, amplitude, pas de
  repliement), le doigte, les mesures du MusicXML. Regenerer la reference :
  un venv avec `onnx onnxruntime numpy`, `nmp.onnx` de spotify/basic-pitch,
  puis `tools/make_fixture.py` (jamais dans le depot comme dossier courant).
- Un echec « apercus tires 0 fois » avec une boite « Error opening devices »
  sur la photo : l'interface audio de Cedric est eteinte (ASIO), ce n'est pas
  le code.
- `tools/eel_real` : nos JSFX juges par le VRAI compilateur EEL2 (celui de
  WDL, que REAPER embarque). `tools/eel_real/build.cmd` construit
  `eelcheck.exe` (un JSFX compile-t-il, toutes sections) et `eelrun.exe` (un
  JSFX joue sur un scenario : notes datees, curseurs, fichiers .wav et
  texte, gmem ; il compte les fichiers ouverts par section : aucun sur le
  fil audio) dans `%TEMP%\cp_eel_real`, HORS du depot (a reconstruire
  apres un changement d'eelrun : un test qui ne trouve pas `opens` le dit) ; il faut WDL dans
  `%USERPROFILE%\dev\WDL` et Visual Studio. `python
  tools/eel_real/sampler_test.py` joue le CP Sampler sur des sons dont on
  connait chaque echantillon (31 essais).
- Ils ne prouvent ni l'oreille ni le geste reel (glisser-deposer, clavier dans
  un docker). C'est Cedric qui ecoute et qui manipule.

## 5 bis. Le portage du moteur audio

- La reference est `reference/cp_native` (voir `reference/PROVENANCE.md` : un
  instantane du 2026-10-25 au matin, ce qui est prouve et ce qui ne l'est pas).
- **Le Rust suit le C++ operation par operation**, memes types (f32 / f64),
  meme ordre. Ne jamais « simplifier » une expression du rendu sans relancer
  l'oracle : deux ordres d'operations ne donnent pas les memes bits.
- Deux ecarts VOULUS, sans effet sur les cas normaux : chaque port possede ses
  voix (deux ports peuvent etre rendus en meme temps sans rien partager), et un
  clip voyage dans la commande qui le lance (`Arc`) : une voix ne perd jamais sa
  matiere en plein son, et la memoire n'est jamais liberee dans le fil audio.
  Les lectures sont bornees au tampon (l'ancien C++ lisait hors du tampon sur
  une position negative).
- Pas encore porte : les lanes MIDI (`cp_lanes.cpp` est incomplet, l'oracle
  utilise un bouchon) et la clock externe.
- Le cote REAPER (`cp_audio`, A1) : un apercu MATERIEL (`PlayPreviewEx`, sortie
  1/2) par port, jamais arrete. Pas un apercu de piste : il passerait par le
  rendu anticipe de REAPER, en avance et par gros blocs, et l'horloge du
  crochet ne serait plus celle du bloc tire.

## 6. Travailler avec Cedric

- En francais, phrases courtes, questions en gras. « Discutons » = un echange
  ecrit avec UNE recommandation, jamais un questionnaire a choix multiples.
- Il teste tout lui-meme : ne jamais lui dire de tester, ne jamais classer
  « non teste » comme un risque.
- Autonomie complete donnee = aller au bout sans s'arreter pour valider.
- Textes de l'interface en anglais ; commentaires du code en francais sans
  accents.
- Commits atomiques, en francais sans accents, `git commit -F <fichier>`, avec
  la ligne `Co-Authored-By`. Jamais `git stash`.

## 7. Ce qui a coute un depot entier

- **Ne jamais lancer un outil tiers avec un dossier de valeur comme dossier
  courant** (MuseScore 4 `-o x.mscx` a efface le contenu de son dossier
  courant). Lancer depuis un dossier vide du scratchpad. Cargo et git, eux,
  tournent dans le depot.
- **Jamais d'effacement recursif.** Le code efface des fichiers NOMMES.
- **Pousser apres chaque commit** sur `origin`
  (https://github.com/kzarkses/cp-studio, PUBLIC, choix de Cedric) : le 20
  novembre, trois mois de travail n'existaient que dans le `.git` local. Rien
  de prive dans le depot : ni jeton, ni mot de passe, ni donnee personnelle.
