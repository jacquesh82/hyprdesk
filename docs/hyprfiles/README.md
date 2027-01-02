# KFiles · kinesis-scout

KFiles est le gestionnaire de fichiers natif de Hyprdesk. Il utilise les fenêtres Iced 0.14 sous Wayland ou X11 avec WGPU et un rendu logiciel de secours. Il fonctionne aussi dans une session Linux autonome.

## Construire et installer

Depuis la racine du dépôt, avec Rust stable 1.99 ou plus récent.

```sh
cargo build --release --locked -p hyprdesk-scout
target/release/kinesis-scout --detach open "$HOME/Documents"
bash packaging/hyprfiles/install.sh
```

L’installation utilisateur expose `kinesis-scout` et son alias `hyprfiles` dans `~/.local/bin`. Elle installe une entrée de bureau, une icône et les métadonnées AppStream dans le répertoire de données XDG. `xdg-utils` ouvre les fichiers dans leur application associée et GNU `cp` assure les copies. Le Coup d’œil PDF requiert `pdftoppm` et `prlimit`. La commande de terminal reprend le rôle Terminal publié par Hyprdesk et se replie sur `xdg-terminal-exec` en autonome. L’option `--detach` rend la main dès le lancement. Les erreurs du premier processus détaché sont consignées sous `$XDG_STATE_HOME/hyprfiles/launch.log`.

Pour installer le paquet Arch autonome depuis le dépôt.

```sh
cd packaging/hyprfiles
makepkg -si
```

Le paquet autonome et le paquet Hyprdesk complet fournissent les mêmes fichiers d’installation sous `/usr`. Le paquet Hyprdesk complet inclut Scout. Dans Hyprdesk, le rôle **Fichiers** privilégie l’application explicitement choisie dans **Réglages → Applications**. En l’absence de choix, il utilise KFiles quand son binaire et son entrée de bureau sont disponibles. La commande `hyprdesk browse [CHEMIN]` suit ce rôle. `hyprdesk reveal CHEMIN` et Ctrl+Entrée depuis la recherche de fichiers ouvrent le dossier avec le fichier sélectionné dans KFiles.

L’association système `inode/directory` s’active au choix avec `bash packaging/hyprfiles/install.sh --default` ou `xdg-mime default io.github.jacquesh82.HyprFiles.desktop inode/directory`. `bash packaging/hyprfiles/uninstall.sh` retire les fichiers installés en conservant les réglages, la session et les tags.

## Naviguer

| Action | Raccourci |
| --- | --- |
| Grille, liste, colonnes de Miller, galerie | Ctrl+1 à Ctrl+4 |
| Agrandir, réduire, taille d’origine | Ctrl++, Ctrl+-, Ctrl+0, ou Ctrl+molette |
| Double panneau | Ctrl+5 |
| Nouvel onglet, nouvelle fenêtre | Ctrl+T, Ctrl+N |
| Fermer ou rouvrir un onglet | Ctrl+W, Ctrl+Maj+T |
| Changer d’onglet | Ctrl+Tab, Ctrl+Maj+Tab |
| Modifier le chemin, rechercher | Ctrl+L, Ctrl+F |
| Historique et parent | Alt+←, Alt+→, Alt+↑ ou Retour arrière |
| Fichiers cachés et favori | Ctrl+H, Ctrl+D |
| Coup d’œil et propriétés | Espace, Alt+Entrée |
| Renommer ou créer un dossier | F2, Ctrl+Maj+N |
| Copier, couper, coller et annuler | Ctrl+C, Ctrl+X, Ctrl+V, Ctrl+Z |
| Mettre à la corbeille ou supprimer avec confirmation | Suppr, Maj+Suppr |
| Palette de commandes | Ctrl+P |
| Relancer la visite guidée | F1 |

**Réglages → Comportement** pose d’un clic la manière de faire de **hyprdesk**, de **macOS** ou de **Windows 11** : le jeu de raccourcis, la vue par défaut et la place de la barre de chemin. Ce que vous changez ensuite (vue, raccourcis, disposition) est gardé pour ce profil et revient avec lui ; **Rétablir ce profil** rend ses préréglages. **Comme le bureau** prend le profil choisi dans hyprdesk (Réglages → Fenêtres → Style) et change avec lui, fenêtres ouvertes comprises ; c’est le choix de départ d’une nouvelle installation, une installation existante garde son profil. Sans hyprdesk, c’est le profil hyprdesk. Dans un dialogue Ouvrir ou Enregistrer, Entrée valide toujours, même avec le profil macOS, où elle renomme ailleurs.

**Chaque dossier garde sa vue** : icônes, liste, colonnes ou galerie, ordre de tri et taille des icônes, tels que vous les y avez laissés, y compris après un redémarrage. Un dossier jamais réglé prend la vue par défaut, triée par nom ; seul ce que vous changez est retenu (trier un dossier par date ne fige pas sa vue). Parcourus depuis la vue Colonnes, les sous-dossiers y restent, sauf s’ils ont leur propre vue. Un dossier renommé ou déplacé dans KFiles garde la sienne. **Trier et filtrer → Rétablir la vue de ce dossier** l’oublie ; **Réglages → Retenir la vue de chaque dossier** arrête tout, et **Oublier les vues** repart de zéro. Le filtre par type, les colonnes de la liste et les fichiers cachés ne sont pas propres à un dossier, et une fenêtre Ouvrir ou Enregistrer ne retient rien. Les vues sont dans `~/.local/state/hyprfiles/folder-views.json`.

Ce tableau est le jeu **KFiles**. **Réglages → Raccourcis clavier** propose aussi ceux de l’**Explorateur** Windows (Retour arrière revient au dossier précédent, Alt+D ou F4 pour le chemin, Ctrl+E ou F3 pour rechercher, Ctrl+D met à la corbeille), du **Finder** (⌘ devient Ctrl : Ctrl+↑ parent, Ctrl+↓ ouvrir, Ctrl+[ et Ctrl+] pour l’historique, Entrée renomme, Ctrl+Retour arrière met à la corbeille, Ctrl+I les informations, Ctrl+Maj+. les fichiers cachés) ou de **Nautilus** (Alt+flèches, Alt+Origine pour le dossier personnel, Ctrl+I, F9 pour la barre latérale, Ctrl+1 liste et Ctrl+2 grille ; Retour arrière n’y navigue pas). Les touches du tableau restent valables quand le jeu choisi ne les reprend pas. Les menus, les bulles de la barre d’outils et la visite guidée affichent les touches du jeu choisi.

**Zoom.** Ctrl+molette, les touches ci-dessus ou le curseur au bout de la barre d’état changent la taille des icônes de la vue active : la grille d’un côté, la liste et les colonnes de l’autre. L’élément choisi reste en place pendant le zoom. En liste, à partir de 32 px, les images et les vidéos montrent leur vignette. Dans la galerie et le Coup d’œil, c’est l’image qui s’agrandit, jusqu’à 8 fois ; elle se déplace alors au glissé. Le pourcentage de la barre d’état rend la taille d’origine. Les tailles sont gardées d’une session à l’autre et se règlent aussi dans **Réglages**. Sur un clavier français, Ctrl et les chiffres de la rangée marchent sans Maj.

En vue liste et en vue colonnes, les noms trop longs se terminent par une ellipse. Survolez un nom pour l’afficher en entier ou ouvrez ses propriétés avec Alt+Entrée.

Coup d’œil ouvre une fenêtre dédiée. Espace et Échap la ferment, les flèches parcourent les fichiers et F11 alterne entre plein écran et fenêtre. Les images peuvent être tournées et agrandies. La galerie et la dernière colonne utilisent le même aperçu. Pour un dossier, l’aperçu montre son occupation : barre par catégorie de fichiers et sa légende, plus gros sous-dossiers, âge du calcul et **Actualiser**. Les rendus viennent de la crate commune du Coup d’œil de hyprdesk (`crates/hyprdesk-preview`), avec ses caches, et marchent sans hyprdesk installé : les documents de bureautique (docx, xlsx, odt, pptx…) montrent leurs premières pages, converties par LibreOffice et feuilletées par **Page** ; une page HTML est rendue par Firefox, sinon sa source s’affiche ; une vidéo montre sa vignette, un son sa pochette ou sa forme d’onde, avec durée, titre et artiste, et **Lire** les joue dans l’aperçu par libmpv ; un modèle 3D (GLB) tourne quand on le glisse, la molette le grossit, le bouton droit le déplace et un double clic revient à la première vue. Un outil absent est nommé dans l’aperçu (installer LibreOffice, Firefox, ffmpeg ou mpv). L’occupation d’un dossier reprend le cache que partagent le Coup d’œil et le dialogue de fichiers de hyprdesk. Un binaire inconnu montre sa fiche ; son début en hexadécimal est une option des réglages (**Montrer les binaires inconnus en hexadécimal**).

Dans la corbeille, le menu **Actions** propose **Restaurer**, **Supprimer définitivement** et **Vider la corbeille**. Le vidage est aussi accessible depuis l’en-tête. Une confirmation indique le nombre d’éléments avant toute suppression définitive.

Saisissez une recherche puis Entrée pour parcourir le dossier courant et ses sous-dossiers. Les critères disponibles comprennent `type:pdf`, `ext:rs`, `name:rapport`, `tag:travail`, `size:>100MB`, `modified:last-week`, `content:hyprland` et `path:Documents`. Les opérateurs `AND`, `OR`, `NOT` et les guillemets sont disponibles. **Enregistrer la recherche** ajoute un dossier intelligent. Le menu **Tags** crée et assigne des tags à la sélection. Les tags utilisent les xattrs et se replient sur SQLite. Le filtre d’un tag dans la barre latérale lit le registre des fichiers étiquetés de `tags.sqlite` (tenu à chaque pose de tag et suivi par les déplacements faits dans KFiles) : seul le premier filtre sous une racine parcourt le disque, pour reprendre les tags posés avant le registre.

## Visite guidée et plugins

**Suivre une copie.** Au bout de la barre de chemin, l’opération en cours montre ce qu’elle fait, sa vitesse et le temps restant, avec **Pause** (puis **Reprendre**) et **Arrêter**. Un clic dessus ouvre **Opérations**, qui ajoute la quantité faite et l’heure de fin estimée. La pause vaut pour les copies, les déplacements et les archives, y compris en administrateur ; elle ne survit pas à la fermeture de KFiles. Vers un autre disque, un déplacement copie, puis relit et compare tout (**Vérification de la copie**) avant de supprimer l’original : le temps restant compte les deux. Arrêté avant cette suppression, il laisse l’original en place et retire la copie commencée.

Les clés et disques USB reconnus par UDisks2 apparaissent dès le branchement dans **Supports amovibles**, une section repliable de la barre latérale. **Monter** ouvre le volume une fois le montage confirmé. L’icône **Démonter** libère le volume et garde son entrée visible jusqu’à son retrait. KFiles utilise l’autorisation système pour ces opérations. Sur une installation autonome, le paquet `udisks2` fournit ce service. [Documentation UDisks2](https://storaged.org/doc/udisks2-api/latest/gdbus-org.freedesktop.UDisks2.Filesystem.html)

Le plugin **Sauvegarde** ajoute aux copies Hyprdesk les fichiers et dossiers choisis avec **Actions → Ajouter à la sauvegarde Hyprdesk**. La liste est accessible dans **Plugins → Sauvegarde → Gérer**. Hyprdesk conserve sa destination, son calendrier et ses exclusions. Une source sélectionnée qui n’est plus accessible reste dans la liste et son absence est signalée lors de la copie.

Pour retrouver une version, sélectionnez un ou plusieurs fichiers ou dossiers, puis ouvrez **Time Machine (Sauvegarde)** dans le menu contextuel. Choisissez une date pour vérifier quels éléments y figurent et cliquez sur **Restaurer les éléments disponibles**. KFiles affiche le résultat pour chaque élément. Les copies datées sont créées à côté des éléments actuels et les noms déjà utilisés reçoivent un numéro. Cette restauration nécessite des chemins encodés en UTF-8.

La visite guidée s’ouvre au premier lancement de l’explorateur. Elle explique la navigation, les quatre vues, **Coup d’œil** avec Espace et les deux modes de recherche. Les flèches changent d’étape, Entrée avance et Échap ferme la visite. Relancez-la avec F1 ou depuis **Actions → Visite guidée**.

**Actions → Plugins**, **Réglages → Plugins** et `hyprfiles plugins` ouvrent le gestionnaire. Une recherche demande d’abord l’**Index Hyprdesk**, le même service que le lanceur. KFiles parcourt ensuite le disque si l’index ne trouve rien, ne répond pas ou donne un chemin qui n’existe plus : dans ce dernier cas, depuis l’ancien emplacement, en remontant dossier par dossier jusqu’au dossier ouvert, sans relire ce qui a déjà été vu, et en s’arrêtant au premier niveau où un résultat apparaît. `:local facture` force le parcours direct, `:f facture` l’index quand **Recherche directe** est le moteur par défaut. Les recherches par tag, avec `OR` ou sans nom (`ext:pdf`) parcourent le disque. Un dossier intelligent mémorise aussi le moteur qui l’a créé.

Avec le démon fourni par cette version de Hyprdesk, le dossier courant est pris en compte avant le classement et le plafond de 200 résultats. Les anciens démons continuent à répondre et Scout filtre alors les résultats reçus. Utilisez `:local` pour les dossiers hors index ou pour les noms de fichiers non UTF-8.

Les plugins réseau s’activent indépendamment. Cliquez sur **Connecter** dans le gestionnaire ou saisissez l’adresse dans la barre de chemin avec Ctrl+L. Les montages ouverts par Scout figurent dans le gestionnaire et les chemins exposés localement apparaissent dans la barre latérale.

Pour SMB, une adresse de serveur seule comme `smb://nas.local/` permet de **Lister les partages** et de choisir lequel monter. Une adresse complète comme `smb://nas.local/documents` ouvre directement le partage.

| Plugin | Adresse | Dépendances Arch |
| --- | --- | --- |
| SMB | `smb://utilisateur@nas.local/partage` | `gvfs`, `gvfs-smb` |
| NFS | `nfs://nas.local/export` | `gvfs`, `gvfs-nfs` |
| WebDAV | `davs://utilisateur@serveur.local/documents` | `gvfs`, `gvfs-dnssd` |
| SSHFS | `sshfs://utilisateur@serveur.local/home/utilisateur` | `sshfs`, `fuse3` |

Les partages mémorisés apparaissent sous **Réseau** dans la barre latérale, dès l’ouverture de KFiles. Cliquez sur un partage pour le monter ou ouvrir son dossier. Le gestionnaire **Plugins → Connexions mémorisées** permet aussi de les retrouver. Décochez **Mémoriser cette connexion** avant le montage pour utiliser une connexion temporaire. **Déconnecter** démonte le partage. **Oublier** retire le profil et son mot de passe du trousseau.

Les fichiers SMB, NFS et WebDAV passent par le pont FUSE de GVfs. Scout enregistre les adresses et les réglages dans sa configuration. Les mots de passe des connexions mémorisées sont conservés dans le trousseau de la session (Secret Service : gnome-keyring, KWallet, KeePassXC, myMFA…), auquel KFiles parle directement, sans `secret-tool`. Un trousseau verrouillé demande à être ouvert. Lorsqu’il est indisponible ou que la demande est refusée, Scout mémorise l’adresse et vous invite à ressaisir le mot de passe au prochain montage. SSHFS utilise l’agent SSH et les clés déjà enregistrées dans `known_hosts`. [Paquets GVfs](https://archlinux.org/packages/extra/x86_64/gvfs/) · [Secret Service](https://specifications.freedesktop.org/secret-service/latest/) · [Manuel SSHFS](https://man.archlinux.org/man/sshfs.1)

## Ligne de commande

```sh
hyprfiles
hyprfiles open --new-tab "$HOME/Documents"
hyprfiles open --new-window /tmp
hyprfiles reveal "$HOME/Documents/rapport.pdf"
hyprfiles preview "$HOME/Documents/rapport.pdf"
hyprfiles search ':local type:pdf OR ext:md' "$HOME/Documents"
hyprfiles search ':f facture' "$HOME/Documents"
hyprfiles plugins
hyprfiles trash
hyprfiles settings
```

Le socket versionné transmet les requêtes à l’instance de la session. Les chemins locaux et les URI `file://` sont acceptés. `hyprfiles --help` affiche les options disponibles.

## Réglages

Le fichier `$XDG_CONFIG_HOME/hyprfiles/config.json` utilise le schéma 1. Il est créé lors d’un changement de réglage. Modifier ce fichier application fermée pour contrôler son nom, l’accent ou le terminal.

```json
{
  "version": 1,
  "name": "KFiles",
  "appearance": "hyprdesk",
  "accent": "#b5a9ff",
  "language": "fr",
  "default_mode": "icons",
  "behavior": "hyprdesk",
  "keymap": "hyprfiles",
  "layout": {
    "top": ["toolbar"],
    "bottom": ["footer"],
    "left": ["sidebar"],
    "right": ["inspector"],
    "sections": [0, 4, 5, 1, 2, 3]
  },
  "sidebar_width": 205,
  "inspector_width": 260,
  "icon_size": 56,
  "row_size": 21,
  "text_size": 14,
  "restore_session": true,
  "file_manager_dbus": false,
  "terminal": ["foot"]
}
```

Les apparences `dark`, `light` et `hyprdesk` sont disponibles ; les jeux de raccourcis `hyprfiles`, `explorer`, `finder` et `nautilus`. Les profils de comportement sont `hyprdesk`, `macos` et `windows` ; changer `behavior` à la main ne change pas `keymap`, `default_mode` ni `layout`, que les Réglages posent avec lui, et `behavior_kept` garde les retouches des autres profils ; `behavior_follows_desktop` fait suivre à `behavior` le profil du bureau. L’apparence Hyprdesk suit à chaud la palette et la typographie publiées. Les icônes SmartUI validées sont prioritaires quand SmartUI est actif dans Hyprdesk. Scout suit le thème d’icônes du bureau et utilise ses icônes embarquées en dernier recours. Hyprdesk publie aussi la langue, la police utilisateur, l’échelle de texte et le terminal. Les choix explicites de Scout pour la langue et le terminal restent prioritaires. Le fichier de session se trouve sous `$XDG_STATE_HOME/hyprfiles/` et les métadonnées de secours sous `$XDG_DATA_HOME/hyprfiles/`. « Afficher dans le dossier » des autres applications (`org.freedesktop.FileManager1`) arrive à KFiles, ouvert ou non, une fois son service posé : hyprdesk le fait quand KFiles est le gestionnaire choisi, et `kinesis-scout --show-in-folder on` (ou `off`) sans hyprdesk. Sans ce service, `file_manager_dbus` fait écouter l’instance ouverte si le nom est libre. [Spécification FileManager1](https://wiki.freedesktop.org/Specifications/file-manager-interface/)

**Réglages → Disposition de la fenêtre → Recomposer les blocs…** (aussi dans la palette de commandes) passe la fenêtre en mode Disposition : chaque bloc porte son nom et se glisse vers un autre bord ou entre deux autres. Les fichiers restent au centre ; la barre d’outils et la barre d’état vont en haut ou en bas, la barre latérale et l’inspecteur à gauche ou à droite, dans l’ordre voulu. Les sections de la barre latérale se réordonnent de la même façon. **Terminé** ou Échap quitte le mode, **Disposition d’origine** revient au départ. La disposition est enregistrée dans `layout` : `top`, `bottom`, `left` et `right` listent les blocs (`toolbar`, `footer`, `sidebar`, `inspector`) de haut en bas ou de gauche à droite ; `sections` ordonne les sections (0 favoris, 1 emplacements, 2 dossiers intelligents, 3 étiquettes, 4 réseau, 5 supports amovibles). Un bloc absent ou sur un bord qui ne lui convient pas reprend sa place d’origine.

Voir la [roadmap](ROADMAP.md) pour les limites actuelles et le périmètre restant.
