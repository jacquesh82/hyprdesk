# Sécurité de KFiles

Le gestionnaire travaille avec les droits de la session. Les chemins et les noms Linux restent représentés par `PathBuf` et `OsStr` jusqu’au rendu. Les commandes externes reçoivent leurs arguments directement. L’ouverture explicite et la prévisualisation suivent des chemins de code distincts.

Les copies sont réalisées dans un emplacement de préparation privé. La publication doit échouer si la cible existe déjà. Les liens symboliques sont copiés comme liens et exclus du parcours récursif. Une copie annulée est nettoyée avant de revenir à l’interface. Une opération sur plusieurs éléments signale sa progression et toute réussite partielle.

Les aperçus lisent un volume borné de données et appliquent des limites au décodage raster. Les textes HTML et les scripts sont lus comme du texte. Les formats actifs et les ressources distantes exigent des fournisseurs dédiés et une validation séparée.

La corbeille s’appuie sur les conventions Freedesktop. Une erreur de mise à la corbeille ne déclenche aucune suppression de secours. Voir la [spécification Freedesktop Trash](https://specifications.freedesktop.org/trash/latest/).

## Limites et récupération

Les opérations locales utilisent `renameat2(RENAME_NOREPLACE)` pour la publication et la restauration. Le déplacement intervolume contrôle contenu, mode, propriétaire, date et xattrs avant la suppression de la source. Pour un dossier, les droits de tout ce qu’il contient sont vérifiés avant la copie, et un dossier où un autre volume est monté est refusé ; rien n’est supprimé si un élément a changé depuis la comparaison. Si un conflit survient pendant le retrait, la copie publiée est conservée. Après une interruption forcée, les dossiers privés `.hyprfiles-copy-*` et `.hyprfiles-source-*` peuvent contenir des données à examiner. Le journal des tâches et l’annulation vivent en mémoire.

L’IPC écoute dans `$XDG_RUNTIME_DIR/hyprfiles` après validation de la propriété et des permissions, contrôle l’UID transmis par le noyau et borne la taille des requêtes et le temps de lecture. Le service FileManager1 revendique le nom sur le seul bus de session, sans remplacer un propriétaire en place ni un fichier de service posé par un autre programme ; il n’accepte que des chemins locaux, 48 au plus, et les montre sans les ouvrir.

Le fournisseur Poppler reçoit le PDF par un descripteur, impose un plafond d’entrée, de mémoire, de CPU, de taille de sortie et un délai d’exécution. Le processus garde les droits de la session. Le SVG désactive les ressources externes et incorporées. La lecture de texte est limitée aux premiers octets et les liens du Markdown sont inactifs. Les miniatures résident en mémoire.
