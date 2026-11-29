# HyprFiles · hyprdesk-scout

HyprFiles est le gestionnaire de fichiers natif de Hyprdesk. Il utilise les fenêtres Iced 0.14 sous Wayland ou X11 avec WGPU et un rendu logiciel de secours. Il fonctionne aussi dans une session Linux autonome.

## Construire et installer

Depuis la racine du dépôt, avec Rust stable 1.99 ou plus récent.

```sh
cargo build --release --locked -p hyprdesk-scout
target/release/hyprdesk-scout open "$HOME/Documents"
bash packaging/hyprfiles/install.sh
```

L’installation utilisateur expose `hyprdesk-scout` et son alias `hyprfiles` dans `~/.local/bin`. Elle installe une entrée de bureau, une icône et les métadonnées AppStream dans le répertoire de données XDG. `xdg-utils` ouvre les fichiers dans leur application associée et GNU `cp` assure les copies. Le Coup d’œil PDF requiert `pdftoppm` et `prlimit`. La commande de terminal par défaut utilise `xdg-terminal-exec`.

Pour installer le paquet Arch autonome depuis le dépôt.

```sh
cd packaging/hyprfiles
makepkg -si
```

Le paquet autonome et le paquet Hyprdesk complet fournissent les mêmes fichiers d’installation sous `/usr`. Le paquet Hyprdesk complet inclut Scout. Dans Hyprdesk, le rôle **Fichiers** privilégie l’application explicitement choisie dans **Réglages → Applications**. En l’absence de choix, il utilise HyprFiles quand son binaire et son entrée de bureau sont disponibles. La commande `hyprdesk browse [CHEMIN]` suit ce rôle. `hyprdesk reveal CHEMIN` et Ctrl+Entrée depuis la recherche de fichiers ouvrent le dossier avec le fichier sélectionné dans HyprFiles.

L’association système `inode/directory` s’active au choix avec `bash packaging/hyprfiles/install.sh --default` ou `xdg-mime default io.github.jacquesh82.HyprFiles.desktop inode/directory`. `bash packaging/hyprfiles/uninstall.sh` retire les fichiers installés en conservant les réglages, la session et les tags.

## Naviguer

| Action | Raccourci |
| --- | --- |
| Grille, liste, colonnes de Miller, galerie | Ctrl+1 à Ctrl+4 |
| Double panneau | Ctrl+5 |
| Nouvel onglet, nouvelle fenêtre | Ctrl+T, Ctrl+N |
| Fermer ou rouvrir un onglet | Ctrl+W, Ctrl+Maj+T |
| Changer d’onglet | Ctrl+Tab, Ctrl+Maj+Tab |
| Modifier le chemin, rechercher | Ctrl+L, Ctrl+F |
| Historique et parent | Alt+←, Alt+→, Alt+↑ |
| Fichiers cachés et favori | Ctrl+H, Ctrl+D |
| Coup d’œil et propriétés | Espace, Alt+Entrée |
| Renommer ou créer un dossier | F2, Ctrl+Maj+N |
| Copier, couper, coller et annuler | Ctrl+C, Ctrl+X, Ctrl+V, Ctrl+Z |
| Mettre à la corbeille ou supprimer avec confirmation | Suppr, Maj+Suppr |
| Palette de commandes | Ctrl+P |

Coup d’œil ouvre une fenêtre dédiée. Espace et Échap la ferment, les flèches parcourent les fichiers et F11 alterne entre plein écran et fenêtre. Les images peuvent être tournées et agrandies. La galerie et la dernière colonne utilisent le même aperçu. Pour un dossier, l’aperçu montre son occupation : barre par catégorie de fichiers et sa légende, plus gros sous-dossiers, âge du calcul et **Actualiser**. Elle vient de `hyprdesk dirstats --json`, avec le cache que partagent le Coup d’œil et le dialogue de fichiers de hyprdesk ; sans hyprdesk, l’aperçu le dit. Dans la corbeille, le menu **Actions** propose la restauration et la suppression avec confirmation.

Saisissez une recherche puis Entrée pour parcourir le dossier courant et ses sous-dossiers. Les critères disponibles comprennent `type:pdf`, `ext:rs`, `name:rapport`, `tag:travail`, `size:>100MB`, `modified:last-week`, `content:hyprland` et `path:Documents`. Les opérateurs `AND`, `OR`, `NOT` et les guillemets sont disponibles. **Enregistrer la recherche** ajoute un dossier intelligent. Le menu **Tags** crée et assigne des tags à la sélection. Les tags utilisent les xattrs et se replient sur SQLite. Le filtre d’un tag dans la barre latérale parcourt le dossier personnel.

## Ligne de commande

```sh
hyprfiles
hyprfiles open --new-tab "$HOME/Documents"
hyprfiles open --new-window /tmp
hyprfiles reveal "$HOME/Documents/rapport.pdf"
hyprfiles preview "$HOME/Documents/rapport.pdf"
hyprfiles search 'type:pdf OR ext:md' "$HOME/Documents"
hyprfiles trash
hyprfiles settings
```

Le socket versionné transmet les requêtes à l’instance de la session. Les chemins locaux et les URI `file://` sont acceptés. `hyprfiles --help` affiche les options disponibles.

## Réglages

Le fichier `$XDG_CONFIG_HOME/hyprfiles/config.json` utilise le schéma 1. Il est créé lors d’un changement de réglage. Modifier ce fichier application fermée pour contrôler son nom, l’accent ou le terminal.

```json
{
  "version": 1,
  "name": "HyprFiles",
  "appearance": "hyprdesk",
  "accent": "#b5a9ff",
  "language": "fr",
  "default_mode": "icons",
  "sidebar_width": 205,
  "inspector_width": 260,
  "icon_size": 56,
  "text_size": 14,
  "restore_session": true,
  "file_manager_dbus": false,
  "terminal": ["foot"]
}
```

Les apparences `dark`, `light` et `hyprdesk` sont disponibles. L’apparence Hyprdesk suit la palette publiée à chaud, avec une palette autonome sombre au démarrage sans Hyprdesk. Le fichier de session se trouve sous `$XDG_STATE_HOME/hyprfiles/` et les métadonnées de secours sous `$XDG_DATA_HOME/hyprfiles/`. Lorsque `file_manager_dbus` est activé, l’instance ouverte écoute `org.freedesktop.FileManager1` sur le bus de session si le nom est libre. [Spécification FileManager1](https://wiki.freedesktop.org/Specifications/file-manager-interface/)

Voir la [roadmap](ROADMAP.md) pour les limites actuelles et le périmètre restant.
