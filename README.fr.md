# hyprdesk

[English version](README.md)

[![Vérifications](https://github.com/jacquesh82/hyprdesk/actions/workflows/ci.yml/badge.svg)](https://github.com/jacquesh82/hyprdesk/actions/workflows/ci.yml)
[![Licence : GPL v3+](https://img.shields.io/badge/licence-GPL--3.0--or--later-blue)](LICENSE)
![Hyprland 0.57+](https://img.shields.io/badge/Hyprland-0.57%2B-58e1ff)
![Rust 1.99+](https://img.shields.io/badge/Rust-1.99%2B-dea584)

**Un environnement de bureau complet pour [Hyprland](https://hyprland.org),
bâti sur les standards freedesktop.org, qui reste en retrait jusqu'à ce que
vous l'appeliez.**

![bureau hyprdesk : HyprFiles affiche un dossier Images en vignettes, HyprTerm un git log en couleurs, devant la barre, les icônes du bureau, l'horloge, le calendrier et le dock](assets/screenshots/desktop.png)

hyprdesk fait de Hyprland un bureau complet sans renoncer aux tuiles. Il
réunit barre, dock, lanceur, icônes et widgets du bureau, notifications,
écrans de connexion et de verrouillage, et un tiroir de réglages. Tout est
natif, en Rust : un démon dessine le bureau, et de petits binaires dédiés
tiennent le verrouillage, l'écran de connexion, l'agent polkit et le moteur
de thème. Le tout se règle depuis le tiroir ou en Lua.

hyprdesk est désormais un vrai bureau, et non des widgets posés sur un
compositeur : il suit les spécifications
[freedesktop.org](https://www.freedesktop.org) et se déclare comme bureau
de la session (`XDG_CURRENT_DESKTOP=hyprdesk:Hyprland`). Il sert les interfaces que
les applications attendent de GNOME ou de KDE : les portails XDG (dialogue
de fichiers, partage d'écran, captures, impression, raccourcis
globaux…), les notifications, la zone de notification, l'agent polkit, le
Secret Service, l'accessibilité par AT-SPI, les applications par défaut et
le démarrage automatique. Les applications GTK, Qt, Electron et Flatpak
trouvent leurs dialogues et leurs services en place, dessinés par hyprdesk.
Voir [freedesktop, servi par hyprdesk](#freedesktop-servi-par-hyprdesk).

Vos fenêtres restent en mosaïque. `SUPER + D` fait monter le bureau
par-dessus ; quittez-le, elles reprennent leur place. hyprdesk écrit aussi
la configuration de Hyprland à votre place : raccourcis, clavier, écrans,
layouts. Hyprland vérifie chaque écriture, et tout changement peut être
annulé.

[Points forts](#points-forts) · [Installation](#installation) · [Prise en main](#prise-en-main) · [Configuration](#configuration) · [Moteur de thème](#moteur-de-thème) · [Guide d'utilisation](docs/GUIDE.fr.md) · [Contribuer](#contribuer)

[![Connexion sur l'écran greetd de hyprdesk devant une vidéo en boucle, SUPER + D vers le dock puis le bureau complet, un fichier trouvé par la recherche :f, LYRA qui corrige un raccourci en double après accord, SmartUI qui propose de nouvelles icônes, un code myMFA saisi dans un formulaire, puis le carton final](assets/screenshots/hyprdesk-demo.gif)](assets/screenshots/hyprdesk-demo.mp4)

<sub>Film de 70 secondes, en anglais ; cliquer dessus pour la vidéo avec le son.</sub>

**Nouveau en 0.5 :** hyprdesk tourne [sans systemd](#avec-ou-sans-systemd),
sous OpenRC ; deux applications le rejoignent,
[HyprNote et HyprCalc](#ses-propres-applications) ; et les fenêtres peuvent se
comporter [à la façon de Windows 11 ou de macOS](#les-fenêtres-à-votre-façon).
[Notes de version](https://github.com/jacquesh82/hyprdesk/wiki/Release-Notes-0.5.1) (anglais)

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
Chacune marche aussi sans hyprdesk et a son propre dépôt.

| Application | Ce qu'elle fait |
| --- | --- |
| **[HyprFiles](docs/hyprfiles/README.md)** ([dépôt](https://github.com/jacquesh82/hyprfiles)) | Gestionnaire de fichiers : onglets, quatre vues, miniatures des images et des vidéos, Coup d'œil, archives chiffrées, et un comportement hyprdesk, macOS ou Windows 11 en un clic |
| **[HyprTerm](docs/hyprterm/README.md)** ([dépôt](https://github.com/jacquesh82/hyprterm)) | Terminal au moteur de kitty : profils, onglets scindés, palette de commandes, plugins Lua bridés, images, mots de passe du trousseau |
| **HyprPerf** ([dépôt](https://github.com/jacquesh82/hyprperf)) | Moniteur système qui plafonne, gèle ou arrête chaque application comme un groupe |
| **HyprNote**, nouveau en 0.5 ([dépôt](https://github.com/jacquesh82/hyprnote)) | Bloc-notes en texte brut et Markdown : aperçu en direct, recherche dans toutes les notes, et des notes qui restent des fichiers ordinaires |
| **HyprCalc**, nouveau en 0.5 ([dépôt](https://github.com/jacquesh82/hyprcalc)) | Calculatrice standard et scientifique, avec le graphe de six fonctions au plus, utilisable aussi au terminal (`hyprcalc '2*(3+4)'`) |

| ![HyprNote : une note Markdown, le texte à gauche et l'aperçu à droite, à côté de la liste des notes](packaging/miroirs/hyprnote/screenshots/split.png) | ![HyprCalc en mode scientifique : les touches et l'historique à gauche, trois fonctions tracées en couleurs à droite](packaging/miroirs/hyprcalc/screenshots/scientific.png) |
| --- | --- |

### Avec ou sans systemd

hyprdesk tourne aussi sous **OpenRC** avec elogind ; il a été essayé sur
Artix. Une seule ligne de démarrage, `hyprdesk start`, sert pour tous les
systèmes d'init : elle relance le bureau après un plantage et tient son
journal (`hyprdesk logs`). La veille et l'extinction passent par logind ou
elogind. L'installateur, l'écran de connexion, les sauvegardes, le choix de
carte graphique gardé au démarrage et les groupes de HyprPerf y marchent
aussi, et `hyprdesk doctor` décrit le système hôte.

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
palette elles aussi. Voir le chapitre [Moteur de thème](#moteur-de-thème).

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

`SUPER + E` ouvre [HyprFiles](docs/hyprfiles/README.md) (`hyprdesk files`).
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

Au-delà des portails, hyprdesk suit les spécifications qu'on attend d'un
bureau. Il se nomme dans `XDG_CURRENT_DESKTOP` (et répare la variable quand
un gestionnaire de connexion en pose une autre), lit les entrées de bureau,
les thèmes d'icônes et les répertoires XDG de base et de l'utilisateur,
range les applications par défaut dans `hyprdesk-mimeapps.list` et lance ce
que liste `~/.config/autostart`. Il sert la zone de notification
StatusNotifierItem avec ses menus, le Secret Service (par myMFA),
l'inhibition de veille et l'accessibilité par AT-SPI, et pilote les lecteurs
multimédias par MPRIS. Le dialogue de fichiers liste les fichiers récents de
`recently-used.xbel`, et HyprFiles suit la spécification de la corbeille et
répond à `org.freedesktop.FileManager1` : **Afficher dans le dossier**,
depuis n'importe quelle application, l'ouvre.

| ![Dialogue d'impression d'un PDF : imprimante, pages, copies, recto verso, orientation, format du papier, couleur et pages par feuille, avec l'aperçu de la feuille](assets/screenshots/print-dialog.png) | ![Un navigateur demande d'ajouter le lanceur d'une application web : icône, nom modifiable, adresse, boutons Annuler et Ajouter](assets/screenshots/add-launcher.png) |
| --- | --- |

### Et aussi

**Sauvegarde** de votre home par restic, vers un disque ou un dossier, avec
un module de barre et la restauration depuis les Réglages. Les **permissions**
accordées aux applications se relisent et se retirent dans les Réglages.

![Réglages → Sauvegarde : dernière copie il y a 12 minutes, boutons Sauvegarder maintenant et Parcourir les copies, un disque externe pour destination et une copie toutes les heures](assets/screenshots/settings-backup.png)

### Connexion, verrouillage et trousseau

hyprdesk propose un écran de connexion greetd facultatif avec fond vidéo, et
un verrouillage natif avec PAM et empreintes, à enregistrer depuis les
Réglages. L'écran de verrouillage et l'écran de connexion sont de petits
binaires dédiés : redémarrer ou mettre à jour hyprdesk ne les emporte
jamais. Le trousseau facultatif **myMFA** ajoute mots de passe et codes 2FA
(`:2fa`, `:mdp` dans le lanceur), tient le Secret Service et s'ouvre à la
connexion.

### Lua de bout en bout

Les Réglages s'enregistrent dans `settings.lua`. Pour vos dotfiles,
`hyprdesk.lua` passe avant et se recharge à l'enregistrement ; une ligne
fautive est signalée avec son fichier et son numéro. Widgets et modules de
barre sont de simples fichiers Lua. Une douzaine de plugins sont livrés :
réseau, Bluetooth, batterie, mises à jour avec progression, captures,
éclairage nocturne, bascule de carte graphique en passthrough, et d'autres.
Ceux qui ne sont pas dans la barre par défaut s'y ajoutent depuis
Réglages → Barre.

### Sans risque à essayer

Avant de toucher à quoi que ce soit, l'installateur garde l'état d'origine.
`./scripts/uninstall.sh --restore` remet chaque fichier, service et paquet
comme avant. Chaque page des Réglages a son bouton **Par défaut…**, et
`hyprdesk export` emballe tout votre setup (hyprdesk, Hyprland, thèmes,
images) dans une archive à importer sur une autre machine.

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

</details>

## Installation

Lancez l'installateur depuis un terminal, dans votre session Hyprland. Il
vérifie le système et montre les options retenues avant de modifier quoi que
ce soit.

| Critère | Détails |
| --- | --- |
| Système | Linux x86_64 ou aarch64, systemd, ou OpenRC avec elogind, une session utilisateur ordinaire, et un accès `sudo` |
| Bureau | Hyprland 0.57+ et un pilote Vulkan ou GL |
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
`scripts/install_nightly_build.sh`. L'assistant demande d'abord comment
installer hyprdesk :

- **Dans Hyprland** (le choix par défaut d'une première installation) :
  votre session Hyprland et votre gestionnaire de connexion restent, et
  hyprdesk démarre depuis `hyprland.lua`.
- **Bureau complet** : l'écran de connexion hyprdesk (greetd) et une
  session « hyprdesk » en plus.

Dans les deux modes, le dialogue de fichiers, les applications par défaut et
les portails suivent hyprdesk. Pour changer de mode, relancez l'installation
(`--mode full|hyprland`) ; revenir à *dans Hyprland* rend votre gestionnaire
de connexion d'avant. L'assistant demande ensuite la langue, le clavier et
les intégrations. Par défaut, il installe le bureau avec HyprNote et HyprCalc
(`--no-note-calc` les écarte) ; LYRA et myMFA restent décochés tant que vous ne les choisissez pas.

Sous Wayland, l'assistant est une fenêtre de hyprdesk. À la première
installation, le paquet de la release est d'abord téléchargé et vérifié
pour l'ouvrir, et rien n'est installé avant votre confirmation. Les étapes
administrateur passent par votre agent polkit. Hors Wayland, ou avec
`--no-gui`, les mêmes questions sont posées au terminal. Au premier
démarrage, un assistant visuel passe en revue écrans, clavier, thème, barre
et applications par défaut.

### Paquets

| Distribution | Paquet de la release 0.5.1 |
| --- | --- |
| Debian, Ubuntu (amd64) | [hyprdesk_0.5.1-1_amd64.deb](https://github.com/jacquesh82/hyprdesk/releases/download/v0.5.1/hyprdesk_0.5.1-1_amd64.deb) |
| Fedora, openSUSE (x86_64) | [hyprdesk-0.5.1-1.x86_64.rpm](https://github.com/jacquesh82/hyprdesk/releases/download/v0.5.1/hyprdesk-0.5.1-1.x86_64.rpm) |
| Arch Linux (x86_64) | [hyprdesk-0.5.1-1-x86_64.pkg.tar.zst](https://github.com/jacquesh82/hyprdesk/releases/download/v0.5.1/hyprdesk-0.5.1-1-x86_64.pkg.tar.zst) |

HyprNote et HyprCalc ont leur propre paquet, `hyprdesk-apps`, sur la
[même page de release](https://github.com/jacquesh82/hyprdesk/releases/tag/v0.5.1) ;
l'installateur l'ajoute tant que vous les laissez cochés.

Deux autres recettes installent la même release : **Gentoo**, sous OpenRC ou
systemd ([`packaging/gentoo`](packaging/gentoo)), et **NixOS** unstable
([`packaging/nix`](packaging/nix)). Les paquets demandent Hyprland 0.57 et
glibc 2.43 au moins : Arch, Artix, Debian sid, Fedora 44 et suivantes.

Chaque release porte aussi `SHA256SUMS`, sa signature Sigstore et une
nomenclature CycloneDX (`hyprdesk.cdx.json`). Sur Arch,
[`packaging/arch/PKGBUILD`](packaging/arch/PKGBUILD) construit le tag de la
release par `makepkg -si`. Il n'est pas encore sur l'AUR.

**Ce qui est posé.** Le paquet pose ses binaires dans `/usr/bin`, une
compilation du dépôt dans `~/.local/bin` : `hyprdesk` (le démon et ses
commandes), `hyprdesk-lock`, `hyprdesk-greeter`, `hyprdesk-polkit`,
`hyprdesk-theme-engine`, `hyprdesk-portal` (les portails freedesktop),
`hyprdesk-index` (l'index de fichiers de `:f`, MLG-465) et `hyprdesk-scout`, le gestionnaire de fichiers HyprFiles, avec son lien
`hyprfiles`. Le paquet 0.5.1 les porte tous, avec le terminal HyprTerm
(`hyprdesk-term`, lien `hyprterm`) et le moniteur système HyprPerf
(`hyprdesk-perfmon`, lien `hyprperf`). `install.sh`, `update.sh` et `uninstall.sh` les
traitent tous de la même façon, et le bilan d'installation vérifie chacun.

**HyprFiles seul.** [`packaging/hyprfiles/`](packaging/hyprfiles/) empaquette
`hyprdesk-scout` sans le bureau : `makepkg -si` dans ce dossier sur Arch, ou
`bash packaging/hyprfiles/install.sh` après
`cargo build --release --locked -p hyprdesk-scout` pour `~/.local/bin`. Le
paquet hyprdesk l'inclut déjà : les deux ne s'installent jamais côte à côte.

**HyprTerm seul.** [`packaging/hyprterm/`](packaging/hyprterm/) fait de même
pour `hyprdesk-term` et son lien `hyprterm` (`makepkg -si`, ou
`bash packaging/hyprterm/install.sh` après
`cargo build --release --locked -p hyprdesk-term`).

**HyprNote et HyprCalc seuls.** [`packaging/hyprnote/`](packaging/hyprnote/)
et [`packaging/hyprcalc/`](packaging/hyprcalc/) ont chacun un `install.sh`, à
lancer après `cargo build --release --locked -p hyprdesk-note -p hyprdesk-calc`.

**Miroirs publics.** HyprFiles, HyprTerm, HyprPerf, HyprNote, HyprCalc et
HyprIndex (le démon d'index de fichiers, `crates/hyprdesk-index`) ont chacun
leur dépôt ([hyprfiles](https://github.com/jacquesh82/hyprfiles),
[hyprterm](https://github.com/jacquesh82/hyprterm),
[hyprperf](https://github.com/jacquesh82/hyprperf),
[hyprnote](https://github.com/jacquesh82/hyprnote),
[hyprcalc](https://github.com/jacquesh82/hyprcalc),
[hyprindex](https://github.com/jacquesh82/hyprindex)), avec leur paquet et
leur CI. Ce dépôt-ci fait foi : chaque push sur
`main` qui les touche est synchronisé par `scripts/miroir.sh`
(`.github/workflows/miroirs.yml`, manifestes dans `packaging/miroirs/`), un
commit par synchronisation qui cite celui de hyprdesk. Les tickets et les
pull requests se font ici.

**Les autres composants seuls** (MLG-461, MLG-462). Cinq autres binaires tournent
sans le démon hyprdesk, chacun avec son `install.sh` et son `uninstall.sh`
dans `packaging/<composant>/` : compilé depuis ce dépôt ou donné par
`--binary`, avec `--bin-dir`, `--dry-run`, et ses dépendances prises dans la
table ci-dessous (proposées comme le fait l'installation ; gestes root par
`pkexec` ou `sudo`) :

| Composant | Dossier | Sans le démon | Ce que pose le script |
| --- | --- | --- | --- |
| Verrouillage, `hyprdesk-lock` | [`packaging/lock/`](packaging/lock/) | oui : couleurs et fond par défaut (le `lock.json` du démon est absent) | le binaire, `/etc/pam.d/hyprdesk-lock` (jamais écrasé) ; affiche les lignes `hl.bind` et `hypridle` ; PKGBUILD |
| Écran de connexion, `hyprdesk-greeter` | [`packaging/greeter/`](packaging/greeter/) | oui : greetd le lance avant toute session, et il ouvre n'importe quelle session | copies root dans `/usr/local/bin` de `hyprdesk-greeter` et de `hyprdesk`, qui ne sert que d'outil `greeter setup` (le démon n'est jamais lancé) ; greetd, `/etc/greetd`, PAM, la bascule au prochain démarrage (`--no-enable` la saute) |
| Agent polkit, `hyprdesk-polkit` | [`packaging/polkit/`](packaging/polkit/) | oui, avec son propre service utilisateur ou une ligne de `hyprland.lua` (sinon le démon le supervise) | le binaire, `hyprdesk-polkit.service`, activé et démarré ; il s'efface quand hyprdesk est installé ; PKGBUILD |
| Moteur de thème, `hyprdesk-theme-engine` | [`packaging/theme-engine/`](packaging/theme-engine/) | oui : une ligne de commande, sans Lua ni iced | le binaire seul ; PKGBUILD |
| Portail, `hyprdesk-portal` | [`packaging/portal/`](packaging/portal/) | oui (MLG-462) : il dessine lui-même ses cartes, dialogue de fichiers et Coup d'œil compris, au thème par défaut ; seul Wallpaper demande le bureau | le binaire, son activation D-Bus, `hyprdesk.portal` (sans Wallpaper), les préférences du bureau de la session (`~/.config/xdg-desktop-portal/<bureau>-portals.conf`, seulement s'il manque), puis le portail relancé sans demande en cours ; PKGBUILD |

Le paquet hyprdesk installé, les scripts s'arrêtent : il fournit déjà ces
binaires. `scripts/install.sh` installe tout comme avant, et reprend un
agent polkit seul posé auparavant.

Les **dépendances facultatives** viennent d'une seule table,
[`packaging/dependances.tsv`](packaging/dependances.tsv) : une ligne par
programme, avec la fonction qu'il sert et son paquet sur chaque
distribution.

| Programme | Fonction | Arch | Debian, Ubuntu | Fedora | openSUSE |
| --- | --- | --- | --- | --- | --- |
| `restic` | Sauvegarde | `restic` | `restic` | `restic` | `restic` |
| `tesseract` | Texte en direct (OCR) | `tesseract` | `tesseract-ocr` | `tesseract` | `tesseract-ocr` |
| `soffice` | Coup d'œil des documents Office | `libreoffice-fresh` | `libreoffice-core` | `libreoffice-core` | `libreoffice` |

L'installateur et `update.sh` la lisent et proposent ce qui manque
(`--optional-deps ask|all|none`). Sur Arch, un paquet hors des dépôts
officiels vient avec sa ligne `yay -S` ou `paru -S` quand l'un d'eux est
installé. `hyprdesk doctor` et les listes de dépendances des paquets suivent
la même table. Un programme absent ne coupe que sa propre fonction.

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
| `CTRL + F2` | Donne le clavier à la barre de l'écran actif : flèches et Tab d'un module au suivant, Entrée l'ouvre, Échap rend le clavier |
| `CTRL + F3` | Donne le clavier au dock de l'écran actif (bureau masqué : il paraît sous les fenêtres, en place) |
| `CTRL + F8` | Donne le clavier aux bulles à l'écran, sinon ouvre le centre de notifications |
| `CTRL + F6` | Donne le clavier au volet des Réglages : il s'ouvre s'il est fermé, et ne se referme pas |
| `CTRL + F1` | Bascule l'accès clavier complet : Tab atteint chaque commande des Réglages, ou seulement les champs |
| `ALT + SUPER + Escape` | Ouvre « Forcer à quitter » : une ligne par application, confirmation en deux temps, puis ses fenêtres sont tuées |
| `SUPER + SHIFT + L` | Ouvre ou referme LYRA, l'assistant IA |
| `SUPER + R` | Recherche des applications. `:f` fouille les fichiers, `:r` cherche un réglage, `:clip` le presse-papiers, `:2fa` et `:mdp` le trousseau myMFA |
| `SUPER + E` | Ouvre les fichiers (HyprFiles) |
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
| `hyprdesk settings [page]` | Ouvre les Réglages, ou saute à une page |
| `hyprdesk files` / `find` / `index query <mot>` | Ouvre HyprFiles, la recherche de fichiers, ou cherche au terminal |
| `hyprdesk panorama [show\|hide\|preview]` | Pilote le Panorama, ou l'essaie en fenêtre |
| `hyprdesk assistant` / `ask <titre> <texte>` | Ouvre LYRA, ou lance une conversation depuis un script |
| `hyprdesk config get\|set\|list\|history\|reset` | Lit et change les réglages, parcourt les instantanés, revient aux valeurs par défaut |
| `hyprdesk-theme-engine list` / `use <pack>` | Liste les packs de thème, ou change de thème depuis un script |
| `hyprdesk export` / `import <archive>` | Partage ou restaure un setup entier (`--theme` pour le thème seul) |
| `hyprdesk check [fichier]` | Vérifie une configuration Lua sans toucher au démon |
| `hyprdesk status` / `doctor` | État de la session, ou diagnostic des dépendances |
| `hyprdesk --help` | Toutes les commandes |

## Moteur de thème

`hyprdesk-theme-engine` est un petit binaire dédié qui tient le thème. Il
trouve les packs, calcule la palette complète, écrit les fichiers de chaque
application, les recharge et rend compte de ce qu'il a fait. Réglages →
Thème, l'assistant de premier lancement, `hyprdesk config set theme.*` et
LYRA passent tous par lui : le pack actif fait foi, les réglages `theme.*`
en sont le miroir. Un thème posé en ligne de commande apparaît dans les
Réglages, et inversement.

### Ce qui suit le thème

| Application | Ce que le moteur écrit | Quand ça se voit |
| --- | --- | --- |
| Hyprland | Un fragment généré : bordures, espacements, arrondis, flou, animations | Aussitôt (`hyprctl reload`) ; `--mode hot` montre un aperçu sans rien écrire |
| hyprdesk, verrouillage et connexion | Rien : ils lisent la palette publiée | Aussitôt |
| GTK 3 et 4 | Votre thème GTK de base recoloré au pack, installé sous `hyprdesk-<pack>` | Aussitôt dans les applications GTK 3 ouvertes, Brave et Firefox compris |
| Qt | `qt6ct/colors/hyprdesk.conf` ; à choisir une fois dans qt6ct | Au relancement de l'application |
| kitty, hyprlock | Un fichier inclus, un fragment sourcé | Aussitôt, au prochain verrouillage |
| Polices, icônes, curseurs, sons | Les réglages GNOME et les clés de hyprdesk | Aussitôt ; les curseurs à la session suivante |
| Toute autre application | Un fichier déclaré par le pack (`[targets.<nom>]`) | Par un rechargement borné : signal, socket, gsettings |

Les applications qui prennent le thème se choisissent dans **Réglages →
Modules du thème**. La désinstallation retire tout ce que le moteur a
écrit et remet votre thème GTK de base.

### Les packs

Sept packs sont livrés : **Ardoise** (par défaut), **Clair**, **Verre**,
**Ambre**, **Encre**, **Forêt** et **Contraste élevé**. Un pack est un
dossier avec un manifeste `theme.toml`, et au besoin des gabarits et des
fonds d'écran. Il fixe des couleurs sémantiques (fond, surface, texte,
accent, réussite, attention, danger…) pour une variante sombre et une
claire, l'opacité et le flou de chaque surface de hyprdesk, quelques
options de Hyprland, les polices, icônes, curseurs et sons. Les couleurs
absentes sont dérivées avec un contraste lisible, et un pack peut hériter
d'un autre.

```toml
[meta]
id = "sauge"
name = "Sauge"
version = "1.0.0"

[inherits]
themes = ["ardoise"]

[palette]
bg = "#18201b"
fg = "#eef3ee"
accent = "#8fbf9a"

[variant.light]
palette.bg = "#f3f6f2"
palette.fg = "#18201b"

[effects.bar]
opacity = 0.80
blur = true
```

Vos packs vont dans `~/.local/share/hyprdesk/themes/<id>/` et passent avant
ceux du système et ceux livrés. Quand `hyprdesk-theme-engine watch` tourne,
le thème actif suit chaque enregistrement.

**Un pack n'exécute jamais de code.** Les rechargements sont pris dans une
liste fermée (signal, socket kitty, gsettings, hyprctl), les options de
Hyprland viennent d'une liste blanche et tiennent sur une ligne, et les
fichiers rendus sont vérifiés ligne à ligne : ni `exec`, ni `source`, ni
`bind`, ni `env`. Une archive `.hyprtheme` est bornée en taille : un pack
venu d'ailleurs s'installe sans risque. Si une application ne prend pas le
thème, ses fichiers et réglages reviennent en arrière ; les autres gardent
le nouveau.

### Commandes

```bash
hyprdesk-theme-engine list                        # packs, origine, pack actif
hyprdesk-theme-engine use verre --variant light   # changer de thème
hyprdesk-theme-engine use foret --mode dry-run    # voir ce qui changerait, sans rien écrire
hyprdesk-theme-engine verify                      # contrôler le contraste du texte et de l'accent
hyprdesk-theme-engine recolor --from ~/Images/mer.jpg   # construire un pack depuis une image
hyprdesk-theme-engine install sauge.hyprtheme     # ajouter un pack (archive ou dossier)
hyprdesk-theme-engine export sauge --out sauge.hyprtheme
hyprdesk-theme-engine palette --format css        # la palette en json, env, css ou hex
```

`HYPRDESK_THEME=clair:light` impose un thème le temps d'une commande, comme
`GTK_THEME`. `hyprdesk-theme-engine --help` liste toutes les commandes, et
la [spécification](docs/THEME-ENGINE.md) détaille le manifeste, les
gabarits et les cibles.

### Vos propres applications

À chaque changement de thème, le moteur publie la palette résolue dans
`~/.local/state/hyprdesk/theme-engine/palette.json`, avec un numéro de
révision qui ne bouge que si les couleurs changent. Les applications lancées
depuis hyprdesk reçoivent aussi `HYPRDESK_BG`, `HYPRDESK_FG`,
`HYPRDESK_ACCENT` et les autres variables `HYPRDESK_*`. Une application Rust
suit le thème à chaud avec la crate `hyprdesk-theme-client`, qui ne dépend
ni du démon ni d'iced.
[Intégrer une application au thème](docs/THEME-CLIENT.md) indique le bon
canal pour chaque sorte d'application.

## Documentation

- [Guide d'utilisation](docs/GUIDE.fr.md) : chaque fonction en détail,
  options d'installation, dépannage
- [Composer un bandeau Panorama](docs/PANORAMA.md)
- [Guide avancé](docs/ADVANCED.md) (anglais) : architecture et référence de
  configuration
- [Moteur de thème](docs/THEME-ENGINE.md) et
  [intégrer une application au thème](docs/THEME-CLIENT.md)
- [Écrire un plugin](docs/WRITING_PLUGINS.md) (anglais) et
  [plugins, widgets et lanceur](docs/PLUGINS.md) (conception interne)
- [SDK](docs/SDK.md) : étendre hyprdesk, le piloter et s'y intégrer, et
  référence du [socket de commande](docs/CONTROL.md)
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

Le dépôt est un espace de travail Cargo : le paquet `hyprdesk`
(bibliothèque, démon et commandes `hyprdesk`, et quatre binaires dédiés dans
`src/bin/` : `hyprdesk-lock`, `hyprdesk-greeter`, `hyprdesk-polkit` et
`hyprdesk-theme-engine`), plus
`crates/hyprdesk-auth` (PAM, fprintd), `crates/hyprdesk-i18n`
(traductions) et `crates/hyprdesk-theme-client` (la palette du thème pour
les autres applications). Le [guide de développement](docs/ADVANCED.md#development) et
le [guide de contribution](CONTRIBUTING.md) (en anglais) couvrent build,
vérifications et pull requests.

## Crédits et licence

Copyright © 2026 Jacques HULLU. hyprdesk est un logiciel libre, sous
[licence publique générale GNU, version 3 ou toute version ultérieure](LICENSE)
(GPL-3.0-or-later).

- [Hyprland](https://hyprland.org), le compositeur dans lequel vit hyprdesk ;
- [iced](https://github.com/iced-rs/iced), la boîte à outils d'interface, avec
  des copies patchées de `layershellev`, `iced_layershell` et `sessionlockev`
  ([exwlshelleventloop](https://github.com/waycrate/exwlshelleventloop)) dans
  `vendor/` (MIT) ;
- la police [Mindlog](https://github.com/jacquesh82/mindlog.fonts), embarquée
  sous [SIL Open Font License 1.1](assets/fonts/mindlog/OFL.txt) ;
- [mindlog.hyprland_tools](https://github.com/jacquesh82/mindlog.hyprland_tools),
  maison de LYRA et de l'IPC Hyprland `hyprpanel-core` ;
- le trousseau myMFA, de
  [mindlog.mymfa.clients](https://github.com/lelabnet-creator/mindlog.mymfa.clients).

La liste complète des dépendances vit dans `Cargo.lock`.
