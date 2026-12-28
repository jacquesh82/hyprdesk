# Le découpage du démon

Décidé par Jacques le 2026-12-28. Le démon garde le bureau de tous les jours (barre, dock, lanceur, bureau, vues des fenêtres, notifications et panneaux). Il est découpé à l'intérieur, et ce qui est lourd, rare ou risqué devient un programme à part.

Ce fichier est à la fois le plan et le carnet de la boucle de réalisation. Branche : `demon/decoupage`, partie de `origin/main` (`edcd728a`).

## Pourquoi

Mesuré le 2026-12-28 :

- `App` (`src/ui/mod.rs`) a environ 164 champs, `Msg` environ 144 variantes, et 134 fichiers complètent `App`.
- Panorama fait environ 35 000 lignes. Son code lit surtout son propre état et la configuration.
- Le pilote graphique a déjà figé le démon (MLG-687) : la barre, le dock et Panorama tombent alors ensemble.
- Un programme graphique séparé prend 13 à 31 Mio de mémoire propre et 58 à 164 Mio sur la carte graphique. C'est pourquoi les parties toujours affichées restent ensemble.

## Le modèle à suivre

Le Coup d'œil (`src/ui/quicklook.rs`, MLG-462) est déjà un composant autonome. Il a son état, ses messages, sa vue et ses abonnements ; l'hôte lui prête une `Apparence` et un `Contexte`, et fait ce qu'il lui rend (`Sortie`). `src/ui/quicklook_demon.rs` est son hôte dans le démon.

Chaque morceau suit le même chemin : **composant d'abord, dans le démon, sans rien changer à l'écran ; programme ensuite.** Un composant qui marche dans le démon n'a plus qu'à changer d'hôte.

## File

Un ticket est pris dans l'ordre, quand ses dépendances sont faites.

| Ticket | Quoi | Fait quand | État |
|---|---|---|---|
| DECOUPAGE.1 | Crate commune, première moitié : couleurs, types du thème, `theme_engine::{color, design, resolve}` et ce qu'ils demandent | la crate compile seule, sans dépendre de `hyprdesk` ni de Lua ; ses essais passent chez elle ; les anciens chemins restent valables par réexport | à faire |
| DECOUPAGE.2 | Crate commune, seconde moitié : `tokens`, `tone`, `icons`, `kinetic`, `glass` | mêmes critères ; les vues d'essai sont identiques au pixel près avant et après | à faire (1) |
| DECOUPAGE.3 | Panorama devient un composant : état, messages, mise à jour et abonnements à lui | aucun `impl App` sous `src/ui/plugins/panorama/surface` ; ses essais passent ; vues identiques | à faire (2) |
| DECOUPAGE.4 | Programme `hyprdesk-panorama`, tenu par le superviseur | il ne démarre que s'il y a un écran bandeau et que le module est allumé ; le figer ou le tuer laisse la barre et le dock vivants, et il revient ; `hyprdesk panorama …` marche comme avant | à faire (3) |
| DECOUPAGE.5 | Panorama : paquets des deux bureaux, `doctor`, documentation | les essais à sec des paquets passent ; `docs/PANORAMA.md` et `docs/ADVANCED.md` le disent | à faire (4) |
| DECOUPAGE.6 | Notifications (`toasts`) : leur état et leurs messages | un seul champ dans `App`, une seule variante dans `Msg` ; vues identiques | à faire (2) |
| DECOUPAGE.7 | Dock : de même | mêmes critères | à faire (6) |
| DECOUPAGE.8 | Barre : de même | mêmes critères | à faire (7) |
| DECOUPAGE.9 | Lanceur et recherche : de même | mêmes critères | à faire (8) |
| DECOUPAGE.10 | Programme `hyprdesk-quicklook` | `hyprdesk quicklook <fichier>`, la recherche et le bureau l'ouvrent, et le clavier revient d'où il venait ; un fichier qui le fait planter laisse le démon vivant | à faire (2) |
| REGLAGES-PROG.7 | Retirer le tiroir des Réglages du démon. Ticket existant ; l'accord demandé est donné le 2026-12-28 | critère du ticket : aucun accès n'ouvre plus le tiroir, mémoire mesurée avant et après | attend REGLAGES-PROG.5 (autre session) |
| DECOUPAGE.11 | Fenêtre myMFA, assistant d'accueil et assistant d'installation : hors du démon | chacun s'ouvre dans son processus ; leur état quitte `App` | à faire (2) |
| DECOUPAGE.12 | LYRA : son tiroir dans un programme à part | ouverture, conversation et raccourci comme avant ; le démon ne lie plus son code | à faire (11) |
| DECOUPAGE.13 | Bilan : mémoire, carte graphique, champs d'`App`, variantes de `Msg`, avant et après | les chiffres sont ici, mesurés sur la même session isolée | à faire (tous) |

## Un tour

1. Prendre le premier ticket ouvert dont les dépendances sont faites. Trop gros pour un tour, il est coupé ici en étapes qui compilent chacune.
2. Relever l'état avant : essais verts, vues concernées.
3. Déplacer avant de réécrire. Un tour ne change pas l'aspect ni le comportement, sauf si le ticket le demande.
4. Passer la porte : `scripts/verify.sh`. Pour un changement de vue, comparer aussi les images de `hyprdesk preview` avant et après.
5. Commiter sur `demon/decoupage`, en français, une chose par commit, avec le numéro du ticket.
6. Noter le résultat dans le journal ci-dessous et avancer l'état dans la file.
7. Deux échecs de suite sur le même point : écrire le blocage ici et passer au ticket suivant.

## Limites

- **Aucun envoi :** ni `push`, ni demande de fusion, ni publication, ni dépôt dans Plane.
- **Rien sur la session de l'utilisateur :** ni installation, ni redémarrage du démon, ni écriture dans `~/.config/hypr`, `~/.config/kinesis` ou `~/.local/bin`. Les essais graphiques tournent dans une session isolée (`xvfb-run`, ou le bac de Kinesis), avec leurs propres `XDG_RUNTIME_DIR` et `XDG_CONFIG_HOME`.
- **Fermer un essai par son numéro de processus**, jamais par `pkill` sur un nom : `hyprdesk` tourne aussi pour de vrai.
- **Les autres worktrees** (`~/.cache/claude-hyprdesk-*`) sont à d'autres sessions : lecture seule.
- **Fichiers temporaires :** `TMPDIR=target/tmp` dans ce worktree. Pas `/tmp`, qui est petit et en mémoire.
- **Machine partagée :** d'autres sessions compilent. `CARGO_BUILD_JOBS=6` et `nice`.
- **Rien de déclaré fait sans l'avoir vu marcher.** Ce qui demande un vrai écran bandeau ou le poste de Jacques est noté dans « Ce qui attend Jacques ».

## Ce qui attend Jacques

- L'essai de Panorama sur un vrai écran bandeau tactile (DECOUPAGE.4).

## Journal

- 2026-12-28 : plan écrit, branche ouverte.
