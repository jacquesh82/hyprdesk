# Roadmap de HyprFiles

## Disponible dans le binaire

- Navigation locale avec favoris, chemins modifiables, historique, onglets, fenêtres et double panneau. Les vues grille, liste, colonnes de Miller et galerie utilisent des fenêtres de rendu bornées.
- Recherche directe avec filtres ou recherche via l’index `:f` de Hyprdesk. Dossiers intelligents et tags xattr avec repli SQLite. Les volumes montés sont détectés sous Linux et accessibles dans la barre latérale.
- Gestionnaire de plugins avec activation séparée de SMB, NFS, WebDAV et SSHFS. Visite guidée au premier lancement avec Coup d’œil et recherche indexée.
- Plugin Sauvegarde avec sélection de sources et restauration contextuelle par date depuis le dépôt Restic de Hyprdesk.
- Coup d’œil et inspecteur avec images raster, SVG sans ressources externes, PDF via Poppler, texte, Markdown, cible de lien ; documents de bureautique (LibreOffice), pages HTML (Firefox), vignettes et lecture des sons et des vidéos (ffmpeg, libmpv) par la crate commune du Coup d’œil de hyprdesk ; aperçu hexadécimal borné d’un binaire inconnu, en option. Le GIF affiche une image fixe.
- Création, renommage, copie, déplacement, duplication, liens, corbeille et restauration. Les conflits offrent l’arrêt, l’ignorance ou la conservation des deux noms. Les opérations et leurs erreurs sont visibles dans le centre d’opérations. Certaines opérations sont annulables pendant la session.
- Thèmes clair, sombre et Hyprdesk, configuration XDG, raccourcis de navigation et actions, commande autonome et intégration au rôle Fichiers. Packaging Arch autonome et installation avec le paquet Hyprdesk. Le bus FileManager1 est opt-in.

## À développer ou valider

- **Gestion locale** · déplacement de dossiers entre volumes, résolution interactive des conflits avec remplacement, fusion et aperçu, historique durable et reprise des opérations après interruption, renommage par lots, permissions, ACL et archives. La conservation des xattrs est vérifiée pour les déplacements intervolumes de fichiers et de liens.
- **Navigation et organisation** · réorganisation et épinglage des onglets, réorganisation des favoris, redimensionnement par glissement, colonnes de métadonnées extensibles, tri secondaire, groupement, règles de raccourcis configurables et autocomplétion des chemins.
- **Miniatures et aperçus** · cache disque Freedesktop, décodage réduit dès la lecture pour davantage de formats, lecture audio et vidéo intégrée, GIF animé, aperçus bureautiques et de contenu d’archives, EXIF et sommes de contrôle.
- **Système** · montage et éjection UDisks2, favoris réseau et reconnexion, presse-papiers de fichiers interapplications et glisser-déposer Wayland dans les deux sens. Le backend reçoit `FileDropped` quand winit transmet un dépôt. La version Wayland utilisée ne fournit pas cette chaîne complète.
- **Interface** · éditeur de barre d’outils, validation du lecteur d’écran, raccourcis personnalisables, transparence et VFX optionnels, test multi-écrans et scaling fractionnaire.
- **Recherche et métadonnées** · index autonome, pagination et résultats progressifs, recherche structurée, import/export de tags, suivi des renommages externes et règles de groupement.
