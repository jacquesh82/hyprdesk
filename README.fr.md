# hyprdesk

[English version](README.md)

[![Vérifications](https://github.com/jacquesh82/hyprdesk/actions/workflows/ci.yml/badge.svg)](https://github.com/jacquesh82/hyprdesk/actions/workflows/ci.yml)
[![Licence : GPL v3+](https://img.shields.io/badge/licence-GPL--3.0--or--later-blue)](LICENSE)
![Hyprland 0.57+](https://img.shields.io/badge/Hyprland-0.57%2B-58e1ff)
![Rust 1.99+](https://img.shields.io/badge/Rust-1.99%2B-dea584)

**Un environnement de bureau complet pour [Hyprland](https://hyprland.org),
bâti sur les standards freedesktop.org, qui reste en retrait jusqu'à ce que
vous l'appeliez.**

![bureau hyprdesk : KFiles affiche un dossier Images en vignettes, KTerm un git log en couleurs, devant la barre, les icônes du bureau, l'horloge, le calendrier et le dock](assets/screenshots/desktop.png)

hyprdesk fait de Hyprland un bureau complet sans renoncer aux tuiles. Il
réunit barre, dock, lanceur, icônes et widgets du bureau, notifications,
écrans de connexion et de verrouillage, et un tiroir de réglages. Tout est
natif, en Rust : un démon dessine le bureau, et de petits binaires dédiés
tiennent le verrouillage, l'écran de connexion, l'agent polkit et le moteur
de thème. Le tout se règle depuis le tiroir ou en Lua.

C'est un vrai bureau, et non des widgets posés sur un compositeur : il suit
les spécifications [freedesktop.org](https://www.freedesktop.org), se déclare
comme bureau de la session et sert ce que les applications attendent de GNOME
ou de KDE (portails, notifications, zone de notification, polkit, Secret
Service, AT-SPI). Les applications GTK, Qt, Electron et Flatpak trouvent leurs
dialogues en place, dessinés par hyprdesk.

Vos fenêtres restent en mosaïque. `SUPER + D` fait monter le bureau
par-dessus ; quittez-le, elles reprennent leur place. hyprdesk écrit aussi
la configuration de Hyprland à votre place : raccourcis, clavier, écrans,
layouts. Hyprland vérifie chaque écriture, et tout changement peut être
annulé.

[Points forts](#points-forts) · [Installation](#installation) · [Prise en main](#prise-en-main) · [Configuration](#configuration) · [Thèmes](docs/THEMES.fr.md) · [Guide d'utilisation](docs/GUIDE.fr.md) · [Contribuer](#contribuer)

[![Connexion sur l'écran greetd de hyprdesk devant une vidéo en boucle, SUPER + D vers le dock puis le bureau complet, un fichier trouvé par la recherche :f, LYRA qui corrige un raccourci en double après accord, SmartUI qui propose de nouvelles icônes, un code myMFA saisi dans un formulaire, puis le carton final](assets/screenshots/hyprdesk-demo.gif)](assets/screenshots/hyprdesk-demo.mp4)

<sub>Film de 70 secondes, en anglais ; cliquer dessus pour la vidéo avec le son.</sub>

**Nouveau en 0.6.0 :** hyprdesk existe en deux bureaux, sur Hyprland et
[sur Kinesis](#sur-kinesis--kinesis_desktop), notre propre compositeur. Les
Réglages s'ouvrent dans leur fenêtre, [KDisk](#ses-propres-applications)
montre ce qui occupe vos disques, et le Panorama répond au doigt. KFiles gère
les partitions et met ses copies en pause, et les applications prennent des
noms Kinesis. Trois correctifs de sécurité concernent l'import de thèmes, les
mises à jour automatiques et D-Bus.
[Notes de version](https://github.com/jacquesh82/hyprdesk/wiki/Release-Notes-0.6.0) (anglais)

Depuis la 0.5, hyprdesk tourne aussi [sans systemd](#et-aussi), et les
fenêtres peuvent se comporter
[à la façon de Windows 11 ou de macOS](#les-fenêtres-à-votre-façon).

## Points forts

### Un bureau à la demande

`SUPER + D` passe par trois modes : masqué, dock seul, et bureau complet
avec fond d'écran, icônes et widgets. En bureau complet, les fenêtres
flottent par-dessus et retrouvent leur mosaïque quand vous le quittez.
Chaque workspace garde son mode d'une session à l'autre, et chaque écran
suit le workspace qu'il affiche. Les fonds (images, diaporamas, **vidéos en
boucle**) se règlent par écran ou par workspace, et un thème se tire de
n'importe quelle image.

La barre reprend celle de macOS : les menus à gauche, la fenêtre active et
les espaces de travail au centre, les icônes d'état, le centre de contrôle
et l'horloge à droite. Les widgets ne se recouvrent jamais : quand l'écran
change de taille ou que le tiroir des Réglages s'ouvre, chacun prend la
place libre la plus proche de son ancrage. Le nom d'une icône du bureau
tient sur deux lignes, et la sélection le couvre en entier.

### Ses propres applications

hyprdesk vient avec des applications natives qui partagent son thème.
Chacune a son paquet, marche sans hyprdesk, et est cochée par défaut dans
l'installateur.

| Application | Ce qu'elle fait |
| --- | --- |
| **[KFiles](docs/hyprfiles/README.md)** ([dépôt](https://github.com/jacquesh82/kfiles)) | Gestionnaire de fichiers : onglets, quatre vues avec zoom, miniatures des images et des vidéos, Coup d'œil, Informations avec droits d'accès, compression Btrfs et sauvegarde, archives chiffrées, et un comportement hyprdesk, macOS ou Windows 11 en un clic |
| **[KTerm](docs/hyprterm/README.md)** ([dépôt](https://github.com/jacquesh82/kterm)) | Terminal au moteur de kitty : profils, onglets scindés où le clavier suit la souris, palette de commandes, plugins Lua bridés, images, mots de passe du trousseau |
| **KNotes** ([dépôt](https://github.com/jacquesh82/knotes)) | Éditeur de texte pour les notes, le Markdown et les fichiers de configuration : onglets et fenêtres, explorateur et recherche de fichiers, plan des titres, couleurs syntaxiques (JSON, YAML, XML, TOML, INI), chemin JSON et XPath, mise en forme automatique, sélection en colonne, fichiers de toute taille (des journaux de plusieurs gigaoctets), LYRA et plugins Lua |
| **KCalc** ([dépôt](https://github.com/jacquesh82/kcalc)) | Calculatrice standard et scientifique, avec le graphe de six fonctions au plus, utilisable aussi au terminal (`hyprcalc '2*(3+4)'`) |
| **KDisk** | Analyseur d'occupation des disques : anneaux ou carte de n'importe quel dossier, types de fichiers, plus gros fichiers, corbeille en deux clics ; tout l'arbre reste en mémoire, on entre dans un dossier sans attendre. Aussi au terminal (`hyprdisk --print`, `--json`) |
| **KPerf** ([dépôt](https://github.com/jacquesh82/kperf)) | Moniteur système qui plafonne, gèle ou arrête chaque application comme un groupe |
| **KStore** (avant-première) | Centre logiciel : parcourt et fouille les dépôts pacman (Arch), avec les descriptions et captures AppStream ; l'installation viendra dans une prochaine version |

| ![KNotes : une note Markdown, le texte à gauche et l'aperçu à droite, à côté de la liste des notes](packaging/miroirs/hyprnote/screenshots/split.png) | ![KCalc en mode scientifique : les touches et l'historique à gauche, trois fonctions tracées en couleurs à droite](packaging/miroirs/hyprcalc/screenshots/scientific.png) |
| --- | --- |

### Hyprland réglé depuis les Réglages

Disposez les écrans, réglez clavier et pavé tactile, changez un raccourci en
appuyant sur la nouvelle combinaison, choisissez un layout par workspace ou
découpez un écran en zones (de 1×2 à 3×3). Animations, bordures, règles de
fenêtres, profil de rendu et carte graphique qui dessine chaque image se
règlent aussi. hyprdesk écrit les fichiers que charge `hyprland.lua`
(`binds.lua`, `inputs.lua`, `monitors.lua`, `autostart.lua`…) et les fait
vérifier par Hyprland. Si Hyprland signale une nouvelle erreur, le fichier
d'avant revient. Un changement d'écrans s'annule seul au bout de
12 secondes si vous ne le gardez pas, et 30 jours d'instantanés de la
configuration permettent de revenir à n'importe quel point.

### Un thème, toutes les applications

Choisissez un thème : Hyprland, hyprdesk, les applications GTK 3 et 4
(Brave et Firefox compris), les applications Qt et kitty le suivent
à chaud, jusqu'aux polices, icônes, curseurs et sons. Sept packs sont
livrés (Ardoise, Clair, Verre, Ambre, Encre, Forêt, Contraste élevé), et
n'importe quelle image peut en donner un nouveau. Un pack n'est que des
données, jamais du code : une archive `.hyprtheme` venue d'ailleurs
s'installe sans risque, et vos propres applications peuvent suivre la
palette elles aussi. Voir [le moteur de thème](docs/THEMES.fr.md).

### Panorama : une seconde vie pour les écrans bandeau et tactiles

Un écran très allongé (2560×720, 1920×480…), tactile ou non, devient un
plein écran à pages qu'on fait glisser. Il peut afficher un lecteur, des
services vidéo et musique, des webradios, des graphiques système avec un
gestionnaire de tâches, des horloges et des raccourcis tactiles. Un module
YouTube suit les vues et le rythme d'une chaîne. Les
compositions sont libres (forest, telemetry, studio, cinématique) et
l'écran se découpe jusqu'à neuf zones. Pas d'écran bandeau ? Réservez une
bande Panorama sur un écran ordinaire, ou essayez-le en fenêtre avec
`hyprdesk panorama preview`. Une vidéo en lecture dans le Panorama
retient la veille, image dans l'image comprise.

| ![Panorama sur un bandeau 2560×720 en trois zones : lecteur, horloge et cartes système](assets/screenshots/panorama-split.png) | ![Composition Forest : graphiques du processeur, de la mémoire, du disque et de la charge à côté d'une horloge à aiguilles](assets/screenshots/panorama-forest.png) |
| --- | --- |

### LYRA, une assistante qui connaît votre session

LYRA est facultative. Elle explique un réglage ou corrige un conflit de
raccourcis avec ce que hyprdesk sait de votre session : écrans, workspaces,
raccourcis, applications. Vous approuvez chaque commande qu'elle propose,
souvent après un aperçu en direct. Elle passe par votre abonnement Claude
Code, Codex ou Zcode. Dites « Lyra » depuis le Panorama pour lui parler ;
la reconnaissance et la voix tournent hors ligne. **SmartUI** redessine les
icônes des applications dans un même style.

### Chaque fichier à une frappe

`SUPER + E` ouvre [KFiles](docs/hyprfiles/README.md) (`hyprdesk files`).
La loupe du dock, `:f` dans le lanceur ou `hyprdesk find` cherchent dans un
index de votre home et des volumes montés, par nom, chemin ou catégorie, en
quelques millisecondes ; inotify le tient à jour. Le lanceur trouve aussi
une application par son nom générique, ses mots-clés et sa commande
(« scout », « fichiers »…).

**Espace** sur un fichier ouvre le **Coup d'œil**, une vraie fenêtre qu'on
déplace par `ALT + glisser`. Il montre les images, les PDF, les documents
Office (premières pages, par LibreOffice), les pages web telles qu'elles
s'affichent (Firefox sans interface, réseau et JavaScript coupés), et lit
vidéos et sons, avec barre de position, volume et `K` pour la pause. Sur un
dossier, il montre en graphique ce qui occupe la place, par catégorie et par
sous-dossier. Un indicateur paraît quand un aperçu prend du temps.

Les boîtes **Ouvrir** et **Enregistrer** de toutes les applications sont
celles de hyprdesk : une vraie fenêtre rattachée à l'application, avec
filtres par type, panneau d'aperçu rétractable, Espace pour le Coup d'œil et
`CTRL + F` pour chercher dans l'index.

| ![Coup d'œil sur une page HTML rendue comme dans un navigateur, image et feuille de style comprises, avec les boutons Source, Afficher dans le dossier, Ouvrir avec et Ouvrir](assets/screenshots/quick-look-web-page.png) | ![Coup d'œil lisant une vidéo, avec barre de position, temps écoulé et volume](assets/screenshots/quick-look-video.png) |
| --- | --- |
| ![Coup d'œil sur un dossier : une barre par catégorie de fichiers (images, vidéos, documents, code) et ses plus gros sous-dossiers](assets/screenshots/quick-look-folder.png) | ![Boîte Ouvrir de hyprdesk pour Firefox : barre latérale, liste filtrée sur les images, panneau d'aperçu, boutons Coup d'œil et Recherche](assets/screenshots/file-dialog-open.png) |

### Les fenêtres à votre façon

En bureau complet, choisissez le comportement des fenêtres dans **Réglages →
Fenêtres → Style** : Hyprland, **Windows 11** ou **macOS**. Chaque style règle
les barres de titre et leurs boutons, ce qui fait passer une fenêtre au
premier plan, et ses touches. Ancrez une fenêtre sur une moitié, un quart ou
tout l'écran avec les flèches, ou en glissant sa barre de titre vers un bord.
Les workspaces en mosaïque ne changent jamais.

L'**Exposé** (`CTRL + Bas`) range les fenêtres du workspace en vignettes.
Les **coins actifs** lancent une action, au besoin seulement avec une touche
tenue. La barre montre le **menu de l'application active**, et un **menu
global** pour celles qui en publient un (automatique quand le focus ne suit
pas la souris). **Emoji et symboles** s'ouvre par `SUPER + CTRL + Espace`,
et le **Texte en direct** (`CTRL + Impr`) copie le texte d'une zone de
l'écran (OCR).

| ![Exposé : les six fenêtres du workspace 1 en vignettes sous la rangée des workspaces, avec un filtre par titre ou application](assets/screenshots/expose.png) | ![Emoji et symboles : une recherche « main » liste les emoji de mains, avec les teintes de peau de celui qui est choisi](assets/screenshots/emoji-symbols.png) |
| --- | --- |

### freedesktop, servi par hyprdesk

Partout où hyprdesk sait servir une interface freedesktop, il est le choix
par défaut, et `hyprdesk doctor` dit qui tient chacune. Les dialogues du
portail sont de vraies fenêtres, rattachées à l'application qui demande,
modales pour elle seule et déplaçables par `ALT + glisser` : fichiers,
**Ouvrir avec**, permissions (caméra, position…), captures et pipette,
**partage d'écran** (écran, fenêtre ou zone ; un indicateur reste dans la
barre pendant le partage), **raccourcis globaux** des applications,
**impression** par CUPS, applications en arrière-plan et fond d'écran. Les
notifications, la zone de notification et l'agent polkit sont aussi ceux de
hyprdesk.

Au-delà des portails, hyprdesk se nomme dans `XDG_CURRENT_DESKTOP`, suit
les répertoires XDG, les entrées de bureau, les thèmes d'icônes, les
applications par défaut et le démarrage automatique, sert la zone de
notification StatusNotifierItem, le Secret Service (par myMFA), l'inhibition
de veille et AT-SPI, et pilote les lecteurs multimédias par MPRIS. KFiles
suit la spécification de la corbeille et répond à
`org.freedesktop.FileManager1` : **Afficher dans le dossier**, depuis
n'importe quelle application, l'ouvre. Les fichiers copiés ou glissés passent
d'une application à l'autre, bacs à sable Flatpak compris.

| ![Dialogue d'impression d'un PDF : imprimante, pages, copies, recto verso, orientation, format du papier, couleur et pages par feuille, avec l'aperçu de la feuille](assets/screenshots/print-dialog.png) | ![Un navigateur demande d'ajouter le lanceur d'une application web : icône, nom modifiable, adresse, boutons Annuler et Ajouter](assets/screenshots/add-launcher.png) |
| --- | --- |

### Et aussi

- **Avec ou sans systemd.** hyprdesk tourne aussi sous OpenRC avec elogind
  (essayé sur Artix et Gentoo). Une seule ligne de démarrage,
  `hyprdesk start`, relance le bureau après un plantage et tient son journal
  (`hyprdesk logs`).
- **Connexion, verrouillage et trousseau.** Un écran de connexion greetd
  facultatif avec fond vidéo, et un verrouillage natif avec PAM et
  empreintes. Ce sont de petits binaires dédiés : redémarrer ou mettre à jour
  hyprdesk ne les emporte jamais. Le trousseau facultatif **myMFA** ajoute
  mots de passe et codes 2FA (`:2fa`, `:mdp` dans le lanceur), tient le
  Secret Service et s'ouvre à la connexion.
- **Sauvegarde** de votre home par restic, vers un disque ou un dossier,
  avec un module de barre et la restauration depuis les Réglages. Les
  **permissions** accordées aux applications s'y relisent et s'y retirent.
- **Lua de bout en bout.** Les Réglages s'enregistrent dans `settings.lua` ;
  `hyprdesk.lua` passe avant pour vos dotfiles et se recharge à
  l'enregistrement. Widgets et modules de barre sont de simples fichiers Lua,
  et une douzaine de plugins sont livrés (réseau, Bluetooth, batterie, mises
  à jour, captures, éclairage nocturne, passthrough de carte graphique…).
- **Sans risque à essayer.** L'installateur garde l'état d'origine, et
  `./scripts/uninstall.sh --restore` remet chaque fichier, service et paquet.
  Chaque page des Réglages a son bouton **Par défaut…**, et `hyprdesk export`
  emballe tout votre setup dans une archive.

<details>
<summary>Plus de captures</summary>

| Bureau et dock | Réglages et apparence |
| --- | --- |
| ![Disposition et réglages des écrans](assets/screenshots/screens.png) | ![Réglages des widgets, avec horloge, calendrier et système sur le bureau](assets/screenshots/widgets.png) |
| ![Mode lanceur seul](assets/screenshots/mode-launcher.png) | ![Réglages → Bureau](assets/screenshots/settings-desktop.png) |
| ![Mode bureau masqué](assets/screenshots/mode-hidden.png) | ![Réglages → Clavier et souris](assets/screenshots/settings-input.png) |
| ![Réglages → Barre](assets/screenshots/bar.png) | ![Layouts par workspace](assets/screenshots/layouts.png) |
| ![Lanceur d'applications](assets/screenshots/launcher.png) | ![Réglages → Animations](assets/screenshots/settings-animations.png) |
| ![Icônes du bureau](assets/screenshots/icons.png) | ![Réglages → Lanceur (dock)](assets/screenshots/settings-launcher.png) |
| ![Réglages → Fond d'écran](assets/screenshots/wallpaper.png) | ![Réglages → Thème](assets/screenshots/theme.png) |
| ![Transitions du bureau et fondu entre les fonds](assets/screenshots/effects.png) | ![À propos et informations système](assets/screenshots/settings-about.png) |
| ![Composition Telemetry : horloge à volets, lecteur et jauges circulaires](assets/screenshots/panorama-telemetry.png) | ![Composition Studio : grande horloge et lecteur](assets/screenshots/panorama-studio.png) |
| ![Tiroir de LYRA : aperçu en direct et demande d'approbation d'une commande](assets/screenshots/assistant-chat.png) | ![Génération des icônes SmartUI](assets/screenshots/settings-smartui.png) |
| ![Réglages → Sauvegarde : dernière copie il y a 12 minutes, boutons Sauvegarder maintenant et Parcourir les copies, un disque externe pour destination et une copie toutes les heures](assets/screenshots/settings-backup.png) | |

</details>

## Installation

Lancez l'installateur depuis un terminal, dans votre session Hyprland. Il
vérifie le système et montre les options retenues avant de modifier quoi que
ce soit.

| Critère | Détails |
| --- | --- |
| Système | Linux x86_64 ou aarch64, systemd, ou OpenRC avec elogind, une session utilisateur ordinaire, et un accès `sudo` |
| Compositeur | Kinesis, installé avec le bureau ; ou Hyprland 0.57+, installé avant |
| Affichage | un pilote Vulkan ou GL |
| Gestionnaire de paquets | pacman (Arch), apt (Debian/Ubuntu), dnf (Fedora) ou zypper (openSUSE) |
| Construction | Rust et ~4 Gio libres, seulement pour compiler le dépôt ou LYRA et myMFA |

```bash
git clone https://github.com/jacquesh82/hyprdesk
cd hyprdesk
./scripts/install.sh
```

`scripts/install.sh` télécharge le paquet de la
[dernière release](https://github.com/jacquesh82/hyprdesk/releases/latest),
l'installe avec votre gestionnaire de paquets et met en place le reste. Pour
compiler le dépôt en l'état, lancez plutôt
`scripts/install_nightly_build.sh`. L'assistant demande d'abord le
compositeur, le programme qui affiche les fenêtres :

- **Kinesis** (par défaut) : le paquet `kinesis_desktop` apporte le
  compositeur et le bureau ensemble. Rien d'autre n'est demandé, et un
  Hyprland déjà là garde sa session.
- **Hyprland** : le paquet `hyprdesk`, sur votre Hyprland. La version 0.57 ou
  plus doit être installée avant ; sinon, l'installation s'arrête avant toute
  modification.

`--compositor kinesis|hyprland` répond d'avance. Un bureau déjà installé garde
son compositeur quand l'installation est relancée. `kinesis_desktop` est
dans les releases depuis la 0.6.0. Vient ensuite la façon d'installer le
bureau :

- **Installation complète** (le choix par défaut avec Kinesis, à la première
  installation) : l'écran de connexion Kinesis (greetd) et ses entrées de
  session. Il remplace votre gestionnaire de connexion, qui revient si vous
  changez de mode ou désinstallez.
- **Dans la session courante** (le choix par défaut sur Hyprland) : votre
  gestionnaire de connexion et votre session restent. Kinesis démarre depuis
  `hyprland.lua` ; avec le compositeur Kinesis, une session
  « kinesis_desktop » s'ajoute à la liste.

Ce qui manque au poste, prérequis et programmes facultatifs, est dit dès le
compositeur choisi, avant toute modification.

Dans les deux modes, le dialogue de fichiers, les applications par défaut et
les portails suivent hyprdesk. Pour changer de mode, relancez l'installation
(`--mode full|session`) ; choisir la session courante rend votre gestionnaire
de connexion d'avant. L'assistant demande ensuite la langue, le clavier et
les intégrations. Par défaut, il installe le bureau avec ses applications,
chacune sa case (`--no-hyprterm`, `--no-apps`…) ; LYRA et myMFA restent
décochés tant que vous ne les choisissez pas.

Sous Wayland, l'assistant est une fenêtre de hyprdesk. À la première
installation, le paquet de la release est d'abord téléchargé et vérifié
pour l'ouvrir, et rien n'est installé avant votre confirmation. Les étapes
administrateur passent par votre agent polkit. Hors Wayland, ou avec
`--no-gui`, les mêmes questions sont posées au terminal. Au premier
démarrage, un assistant visuel passe en revue écrans, clavier, thème, barre
et applications par défaut.

### Paquets

| Paquet | Debian, Ubuntu (amd64) | Fedora, openSUSE (x86_64) | Arch Linux (x86_64) | Dépôt |
| --- | --- | --- | --- | --- |
| **Le bureau** (`hyprdesk`) | [.deb](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/hyprdesk_0.6.0-1_amd64.deb) | [.rpm](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/hyprdesk-0.6.0-1.x86_64.rpm) | [.pkg.tar.zst](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/hyprdesk-0.6.0-1-x86_64.pkg.tar.zst) | [jacquesh82/hyprdesk](https://github.com/jacquesh82/hyprdesk) |
| **Le bureau sur Kinesis** (`kinesis_desktop`) | [.deb](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/kinesis-desktop_0.6.0-1_amd64.deb) | [.rpm](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/kinesis_desktop-0.6.0-1.x86_64.rpm) | [.pkg.tar.zst](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/kinesis_desktop-0.6.0-1-x86_64.pkg.tar.zst) | [jacquesh82/hyprdesk](https://github.com/jacquesh82/hyprdesk) |
| **KFiles** (`hyprfiles`) | [.deb](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/hyprfiles_0.6.0-1_amd64.deb) | [.rpm](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/hyprfiles-0.6.0-1.x86_64.rpm) | [.pkg.tar.zst](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/hyprfiles-0.6.0-1-x86_64.pkg.tar.zst) | [jacquesh82/kfiles](https://github.com/jacquesh82/kfiles) |
| **KTerm** (`hyprterm`) | [.deb](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/hyprterm_0.6.0-1_amd64.deb) | [.rpm](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/hyprterm-0.6.0-1.x86_64.rpm) | [.pkg.tar.zst](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/hyprterm-0.6.0-1-x86_64.pkg.tar.zst) | [jacquesh82/kterm](https://github.com/jacquesh82/kterm) |
| **KNotes** (`hyprnote`) | [.deb](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/hyprnote_0.6.0-1_amd64.deb) | [.rpm](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/hyprnote-0.6.0-1.x86_64.rpm) | [.pkg.tar.zst](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/hyprnote-0.6.0-1-x86_64.pkg.tar.zst) | [jacquesh82/knotes](https://github.com/jacquesh82/knotes) |
| **KCalc** (`hyprcalc`) | [.deb](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/hyprcalc_0.6.0-1_amd64.deb) | [.rpm](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/hyprcalc-0.6.0-1.x86_64.rpm) | [.pkg.tar.zst](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/hyprcalc-0.6.0-1-x86_64.pkg.tar.zst) | [jacquesh82/kcalc](https://github.com/jacquesh82/kcalc) |
| **KDisk** (`hyprdisk`) | [.deb](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/hyprdisk_0.6.0-1_amd64.deb) | [.rpm](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/hyprdisk-0.6.0-1.x86_64.rpm) | [.pkg.tar.zst](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/hyprdisk-0.6.0-1-x86_64.pkg.tar.zst) | dans hyprdesk |
| **KPerf** (`hyprperf`) | [.deb](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/hyprperf_0.6.0-1_amd64.deb) | [.rpm](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/hyprperf-0.6.0-1.x86_64.rpm) | [.pkg.tar.zst](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/hyprperf-0.6.0-1-x86_64.pkg.tar.zst) | [jacquesh82/kperf](https://github.com/jacquesh82/kperf) |
| **KStore (avant-première)** (`hyprstore`) | [.deb](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/hyprstore_0.6.0-1_amd64.deb) | [.rpm](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/hyprstore-0.6.0-1.x86_64.rpm) | [.pkg.tar.zst](https://github.com/jacquesh82/hyprdesk/releases/download/v0.6.0/hyprstore-0.6.0-1-x86_64.pkg.tar.zst) | dans hyprdesk |

Le paquet `hyprdesk` ne contient que le bureau ; chaque application
s'installe avec lui ou seule
([page de la release](https://github.com/jacquesh82/hyprdesk/releases/tag/v0.6.0)).
Les dépôts des applications sont des miroirs de celui-ci, avec leur propre
paquet et leur CI ; de même pour [hyprindex](https://github.com/jacquesh82/hyprindex),
l'index de fichiers du paquet `hyprdesk`. Tickets et pull requests se font ici.
**Mise à jour à la main depuis la 0.5.1 ? Installez les paquets des
applications avec `hyprdesk`**, sinon KFiles, KTerm, KPerf et
KStore disparaissent ; `scripts/update.sh` s'en charge pour vous.
**Gentoo** ([`packaging/gentoo`](packaging/gentoo)) et **NixOS**
([`packaging/nix`](packaging/nix)) ont des recettes pour la même release. Les
paquets demandent Hyprland 0.57 et glibc 2.39 : Arch, Artix, Debian 13 et sid,
Ubuntu 24.04 et suivantes, Fedora 43 et suivantes.

[Paquets, composants et miroirs](docs/INSTALL.fr.md) détaille ce que pose
chaque paquet, comment compiler une application ou un composant seul
(verrouillage, écran de connexion, agent polkit, portail, moteur de thème),
les miroirs publics et les programmes facultatifs que propose
l'installateur.

### Sur Kinesis : kinesis_desktop

hyprdesk est le bureau d'Hyprland. Le même bureau existe pour
[Kinesis](https://github.com/lelabnet-creator/mindlog.kinesis), notre compositeur
en Rust, sous le nom `kinesis_desktop` : son paquet, sa session, sa commande et
ses dépendances, sans rien d'Hyprland. Les deux s'installent côte à côte.
L'installateur le choisit par défaut ; il est dans les releases depuis la 0.6.0.
[Deux bureaux, deux paquets](docs/INSTALL.fr.md#deux-bureaux-deux-paquets) dit
ce qui les sépare et comment le construire.

### Mettre à jour et désinstaller

```bash
./scripts/update.sh                # relève puis applique les mises à jour (--check, --yes)
./scripts/uninstall.sh --dry-run   # ce qui changerait, sans rien toucher
./scripts/uninstall.sh             # récapitulatif, confirmation, puis désinstallation
./scripts/uninstall.sh --restore   # tout remettre exactement comme avant hyprdesk
```

Les options d'installation, les intégrations et ce que rend la
désinstallation sont dans le
[guide d'utilisation](docs/GUIDE.fr.md#installation-en-détail).

## Prise en main

| Raccourci | Action |
| --- | --- |
| `SUPER + D` | Mode suivant : masqué → dock → bureau complet → masqué |
| `SUPER + ALT + D` | Fait apparaître ou disparaître le dock, fenêtres en place |
| `SUPER + CTRL + D` | Masque le bureau et le dock |
| `SUPER + SHIFT + D` | Ouvre les Réglages |
| `CTRL + F2` / `F3` / `F8` / `F6` | Donne le clavier à la barre, au dock, aux notifications ou aux Réglages (`CTRL + F1` : accès clavier complet) |
| `ALT + SUPER + Escape` | Ouvre « Forcer à quitter » : une ligne par application, confirmation en deux temps, puis ses fenêtres sont tuées |
| `SUPER + SHIFT + L` | Ouvre ou referme LYRA, l'assistant IA |
| `SUPER + R` | Recherche des applications. `:f` fouille les fichiers, `:r` cherche un réglage, `:clip` le presse-papiers, `:2fa` et `:mdp` le trousseau myMFA |
| `SUPER + E` | Ouvre les fichiers (KFiles) |
| `Espace` | Coup d'œil sur le fichier choisi (bureau, dialogue de fichiers, `:f`) |
| `SUPER + CTRL + Espace` | Emoji et symboles |
| `SUPER + Tab` | Change de fenêtre (`SUPER + SHIFT + Tab` recule) |
| `CTRL + Up` | Vue des workspaces : glisser les fenêtres d'un workspace à l'autre |
| `CTRL + Bas` | Exposé : les fenêtres du workspace en vignettes |
| `Impr` / `SUPER + Impr` / `ALT + Impr` | Capture une zone, l'écran ou une fenêtre |
| `CTRL + Impr` | Texte en direct : copie le texte d'une zone |
| `SUPER + L` | Verrouille la session |
| `SUPER + Échap` | Sortie de secours |

hyprdesk respecte les raccourcis déjà présents dans `hyprland.lua`. Là où il
en manque un essentiel (workspaces 1 à 10, maximiser, épingler, écran
suivant…), il le pose sur une combinaison libre. **Réglages → Raccourcis** et
`hyprdesk keys` listent toutes les liaisons actives avec leur ligne
d'origine.

## Configuration

Ouvrez les Réglages depuis le dock, ou sautez à une page avec
`hyprdesk settings screens`. Les changements s'appliquent en direct et
s'enregistrent dans `settings.lua`. La bascule **Configuration avancée**, au
pied de la navigation, révèle toutes les pages.

Pour un setup versionné dans vos dotfiles, éditez
`~/.config/hypr/hyprdesk.lua`. Il est livré tout en commentaires, passe avant
les Réglages, et reste facultatif.

```lua
hd.wallpaper({ path = "~/.wallpapers/default.jpg" })
hd.bar({ left = { "menus", "workspaces", "window" }, right = { "tray", "volume", "session" } })
hd.icon({ app = "firefox" })
hd.widget("clock", { anchor = "top-right", format = "%H:%M" })
```

La [référence de configuration](docs/ADVANCED.md#configuration-reference)
(en anglais) liste toutes les clés, et [Écrire un plugin](docs/WRITING_PLUGINS.md)
(en anglais) couvre widgets et modules de barre.

### Ligne de commande

| Commande | À quoi elle sert |
| --- | --- |
| `hyprdesk show` / `launcher-only` / `hide` | Règle le mode du bureau du workspace |
| `hyprdesk settings [page]` | Ouvre les Réglages, ou saute à une page (aussi `hyprdesk-settings [page]`, ou `kinesis-settings` sur Kinesis, même bureau arrêté) |
| `hyprdesk files` / `find` / `index query <mot>` | Ouvre KFiles, la recherche de fichiers, ou cherche au terminal |
| `hyprdesk panorama [show\|hide\|preview]` | Pilote le Panorama, ou l'essaie en fenêtre |
| `hyprdesk assistant` / `ask <titre> <texte>` | Ouvre LYRA, ou lance une conversation depuis un script |
| `hyprdesk config get\|set\|list\|history\|reset` | Lit et change les réglages, parcourt les instantanés, revient aux valeurs par défaut |
| `hyprdesk-theme-engine list` / `use <pack>` | Liste les packs de thème, ou change de thème depuis un script |
| `hyprdesk export` / `import <archive>` | Partage ou restaure un setup entier (`--theme` pour le thème seul) |
| `hyprdesk check [fichier]` | Vérifie une configuration Lua sans toucher au démon |
| `hyprdesk status` / `doctor` | État de la session, ou diagnostic des dépendances |
| `hyprdesk start` / `restart` / `logs [-f]` | Démarre hyprdesk, relance son démon, ou lit son journal |
| `hyprdesk window snap <left\|right\|up\|down>` | Ancre la fenêtre active en bureau complet |
| `hyprdesk --help` | Toutes les commandes |

## Documentation

- [Guide d'utilisation](docs/GUIDE.fr.md) : chaque fonction en détail,
  options d'installation, dépannage
- [Paquets, composants et miroirs](docs/INSTALL.fr.md)
- [Le moteur de thème](docs/THEMES.fr.md) : ce qui suit le thème, packs,
  commandes, vos applications ; sa [spécification](docs/THEME-ENGINE.md) et
  [intégrer une application au thème](docs/THEME-CLIENT.md)
- [Composer un bandeau Panorama](docs/PANORAMA.md)
- [Guide avancé](docs/ADVANCED.md) (anglais) : architecture et référence de
  configuration
- [Écrire un plugin](docs/WRITING_PLUGINS.md) (anglais) et
  [plugins, widgets et lanceur](docs/PLUGINS.md) (conception interne)
- [SDK](docs/SDK.md) : étendre hyprdesk, le piloter et s'y intégrer, et
  référence du [socket de commande](docs/CONTROL.md)
- [Wiki](https://github.com/jacquesh82/hyprdesk/wiki) (anglais) :
  installation, compatibilité, dépannage et notes de chaque version
- [Journal des versions](CHANGELOG.md) (anglais)

## Contribuer

Pour un rapport de bogue, indiquez ce que vous attendiez, ce qui s'est passé,
et le plus court chemin pour le reproduire. **Réglages → À propos** copie les
versions de hyprdesk, du système, de Hyprland et de LYRA pour votre rapport.
[Ouvrir un ticket](https://github.com/jacquesh82/hyprdesk/issues).

Utilisez **Rust 1.99 ou plus** et des builds verrouillés sur `Cargo.lock`.

```bash
cargo test --locked --workspace
bash scripts/verify.sh
cargo run --locked -- preview
```

Le dépôt est un espace de travail Cargo. Le paquet `hyprdesk` contient le
démon, ses commandes et les binaires dédiés de `src/bin/` (`hyprdesk-lock`,
`kgreeter`, `hyprdesk-polkit`, `hyprdesk-theme-engine`). Dans
[`kapps/`](kapps/README.md) vivent les applications autonomes : KFiles, KTerm,
KPerf, KStore, KNotes, KCalc, KDisk et KChat, la fenêtre de LYRA (un espace de
travail à part). Dans `crates/`, l'index de fichiers (`hyprdesk-index`) et les
bibliothèques qu'elles partagent, comme `hyprdesk-files` (objets fichiers, icônes,
recherche), `kthemes` (la palette pour les autres
applications), `hyprdesk-auth` (PAM, fprintd), `hyprdesk-i18n`
(traductions) et `hyprdesk-compositeur` (ce qui distingue Hyprland de
Kinesis). Le [guide de développement](docs/ADVANCED.md#development) et
le [guide de contribution](CONTRIBUTING.md) (en anglais) couvrent build,
vérifications et pull requests.

## Crédits et licence

Copyright © 2026 Jacques HULLU. hyprdesk est un logiciel libre, sous
[licence publique générale GNU, version 3 ou toute version ultérieure](LICENSE)
(GPL-3.0-or-later).

- [Hyprland](https://hyprland.org), le compositeur dans lequel vit hyprdesk ;
- [Kinesis](https://github.com/lelabnet-creator/mindlog.kinesis), celui de
  `kinesis_desktop` ;
- [iced](https://github.com/iced-rs/iced), la boîte à outils d'interface, avec
  des copies patchées de `layershellev`, `iced_layershell` et `sessionlockev`
  ([exwlshelleventloop](https://github.com/waycrate/exwlshelleventloop)) dans
  `vendor/` (MIT) ;
- la police [Mindlog](https://github.com/jacquesh82/mindlog.fonts), embarquée
  sous [SIL Open Font License 1.1](assets/fonts/mindlog/OFL.txt) ;
- [mindlog.hyprland_tools](https://github.com/jacquesh82/mindlog.hyprland_tools),
  maison du serveur d'outils de LYRA et de l'IPC Hyprland `hyprpanel-core` ;
- le trousseau myMFA, de
  [mindlog.mymfa.clients](https://github.com/lelabnet-creator/mindlog.mymfa.clients).

La liste complète des dépendances vit dans `Cargo.lock`.
