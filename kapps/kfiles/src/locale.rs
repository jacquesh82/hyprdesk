use crate::{
    config::Appearance,
    model::{Kind, Mode, Sort},
};

#[derive(Debug, Default, Clone, Copy)]
pub struct Lang(bool);

impl Lang {
    pub fn new(preference: Option<&str>) -> Self {
        let environment = ["LC_ALL", "LC_MESSAGES", "LANG"]
            .into_iter()
            .find_map(|key| std::env::var(key).ok().filter(|val| !val.is_empty()))
            .unwrap_or_default();
        Self(
            preference
                .filter(|value| !value.is_empty() && *value != "auto")
                .unwrap_or(&environment)
                .to_ascii_lowercase()
                .starts_with("fr"),
        )
    }

    /// La même langue pour les notes des rendus communs (crate
    /// `hyprdesk-preview`, MLG-463) : « installer LibreOffice »…
    pub fn share(self) -> Self {
        use hyprdesk_preview::i18n::{Lang as Shared, set};
        set(if self.0 { Shared::Fr } else { Shared::En });
        self
    }

    pub fn french(self) -> bool {
        self.0
    }

    pub fn mode(self, mode: Mode) -> &'static str {
        match mode {
            Mode::Icons => self.get("Icons"),
            Mode::List => self.get("List"),
            Mode::Columns => self.get("Columns"),
            Mode::Gallery => self.get("Gallery"),
        }
    }

    pub fn sort(self, sort: Sort) -> &'static str {
        match sort {
            Sort::Name => self.get("Name"),
            Sort::Size => self.get("Size"),
            Sort::Type => self.get("Type"),
            Sort::Modified => self.get("Modified"),
            Sort::Location => self.get("Location"),
        }
    }

    pub fn appearance(self, appearance: Appearance) -> &'static str {
        match appearance {
            Appearance::Light => self.get("Light"),
            Appearance::Dark => self.get("Dark"),
            Appearance::Hyprdesk => "Hyprdesk",
        }
    }

    pub fn kind(self, kind: Kind) -> &'static str {
        match kind {
            Kind::Directory => self.get("Folder"),
            Kind::Image => "Image",
            Kind::Text => self.get("Text"),
            Kind::Pdf => "PDF",
            Kind::Media => self.get("Media"),
            Kind::Archive => "Archive",
            Kind::File => self.get("File"),
            Kind::Special => self.get("Special file"),
        }
    }

    /// Libellé d'un type dans le filtre de la vue : au pluriel, comme une
    /// catégorie.
    pub fn kind_filter(self, kind: Kind) -> &'static str {
        match kind {
            Kind::Directory => self.get("Folders"),
            Kind::Image => self.get("Images"),
            Kind::Text => self.get("Text"),
            Kind::Pdf => "PDF",
            Kind::Media => self.get("Audio and video"),
            Kind::Archive => self.get("Archives"),
            Kind::File | Kind::Special => self.get("Others"),
        }
    }

    /// « sélectionné » s'accorde en français ; « selected » ne varie pas.
    pub fn selected(self, count: usize) -> &'static str {
        match (self.0, count) {
            (true, 1) => "sélectionné",
            (true, _) => "sélectionnés",
            (false, _) => "selected",
        }
    }

    pub fn get(self, label: &'static str) -> &'static str {
        if !self.0 {
            return label;
        }
        match label {
            "Home" => "Accueil",
            "DESKTOP" => "Bureau",
            "DOCUMENTS" => "Documents",
            "DOWNLOAD" => "Téléchargements",
            "PICTURES" => "Images",
            "MUSIC" => "Musique",
            "VIDEOS" => "Vidéos",
            "PROJECTS" => "Projets",
            "Favorites" => "Favoris",
            "Locations" => "Emplacements",
            "Location" => "Emplacement",
            "Removable devices" => "Supports amovibles",
            "Mount" => "Monter",
            "Unmount" => "Démonter",
            "Manage partitions…" => "Gérer les partitions…",
            "Format…" => "Formater…",
            "See what takes up space" => "Voir ce qui prend la place",
            "Partitions and formatting" => "Partitions et formatage",
            "Opening volume…" => "Ouverture du volume…",
            "Unmounting volume…" => "Démontage du volume…",
            "This volume is no longer available" => "Ce volume n’est plus disponible",
            "The volume operation timed out" => "Le délai de l’opération sur le volume est dépassé",
            "File system" => "Système de fichiers",
            "Trash" => "Corbeille",
            "Smart folders" => "Dossiers intelligents",
            "Remove saved search" => "Retirer la recherche",
            "Remove favorite" => "Retirer des favoris",
            "Add to favorites" => "Ajouter aux favoris",
            "Operations" => "Opérations",
            "Settings" => "Réglages",
            "Plugins" => "Plugins",
            "Backup" => "Sauvegarde",
            "Time Machine (Backup)" => "Time Machine (Sauvegarde)",
            "Choose a backup date" => "Choisir une date de sauvegarde",
            "No backup dates for this selection" => {
                "Aucune date de sauvegarde pour cette sélection"
            }
            "Loading backup dates…" => "Chargement des dates de sauvegarde…",
            "Checking this backup…" => "Vérification de cette sauvegarde…",
            "Restoring from backup…" => "Restauration depuis la sauvegarde…",
            "The selected items are absent from this backup" => {
                "Les éléments sélectionnés sont absents de cette sauvegarde"
            }
            "Selected items available" => "Éléments sélectionnés disponibles",
            "Dated copies will appear alongside the current items." => {
                "Les copies datées seront créées à côté des éléments actuels."
            }
            "Restore available items" => "Restaurer les éléments disponibles",
            "Add to Hyprdesk backup" => "Ajouter à la sauvegarde Hyprdesk",
            "Hyprdesk backup sources" => "Éléments à sauvegarder avec Hyprdesk",
            "Requires Hyprdesk" => "Requiert Hyprdesk",
            "Manage" => "Gérer",
            "Hyprdesk includes these items in its configured backups." => {
                "Hyprdesk inclut ces éléments dans les sauvegardes configurées."
            }
            "Add selected items" => "Ajouter les éléments sélectionnés",
            "No items selected for backup" => "Aucun élément sélectionné pour la sauvegarde",
            "Hyprdesk index (:f)" => "Index Hyprdesk (:f)",
            "Hyprdesk index" => "Index Hyprdesk",
            "Direct search" => "Recherche directe",
            "Default search engine" => "Moteur de recherche par défaut",
            "Use :f or :local to select an engine for a single search." => {
                "Utilisez :f ou :local pour choisir le moteur d’une recherche."
            }
            "Network" => "Réseau",
            "Available" => "Disponible",
            "Requires" => "Requiert",
            "Connect" => "Connecter",
            "Connect to server" => "Se connecter à un serveur",
            "Connect to a server" => "Se connecter à un serveur",
            "Manage connections" => "Gérer les connexions",
            "Enable the corresponding network plugin first" => {
                "Activez d’abord le plugin réseau correspondant"
            }
            "Disconnect" => "Déconnecter",
            "Cancel connection" => "Annuler la connexion",
            "Connecting…" => "Connexion…",
            "List shares" => "Lister les partages",
            "Looking for shares…" => "Recherche des partages…",
            "Available shares" => "Partages disponibles",
            "No shares listed. If you know the share name, add it to the address." => {
                "Aucun partage listé. Si vous connaissez son nom, ajoutez-le à l’adresse."
            }
            "Mounted, local path unavailable" => {
                "Montage actif, chemin local indisponible. Vérifiez le pont FUSE de GVfs."
            }
            "Server address" => "Adresse du serveur",
            "Remember this connection" => "Mémoriser cette connexion",
            "Saved connections" => "Connexions mémorisées",
            "Forget" => "Oublier",
            "Connection saved; the keyring could not save the password." => {
                "Connexion mémorisée. Le trousseau n’a pas pu enregistrer le mot de passe."
            }
            "The saved password is unavailable. Unlock the keyring or enter the password." => {
                "Mot de passe mémorisé indisponible. Déverrouillez le trousseau ou saisissez le mot de passe."
            }
            "The saved password could not be removed. Unlock the keyring and try again." => {
                "Le mot de passe n’a pas pu être supprimé. Déverrouillez le trousseau et réessayez."
            }
            "Guest" => "Invité",
            "Domain (optional)" => "Domaine (facultatif)",
            "Password (if required)" => "Mot de passe (si nécessaire)",
            "SSHFS uses your SSH agent and known_hosts." => {
                "SSHFS utilise votre agent SSH et le fichier known_hosts."
            }
            "Use davs:// for an encrypted connection." => {
                "Utilisez davs:// pour une connexion chiffrée."
            }
            "Guided tour" => "Visite guidée",
            "Skip tour" => "Passer la visite",
            "Continue" => "Continuer",
            "Finish" => "Terminer",
            "Navigate your files" => "Parcourir vos fichiers",
            "Choose a view" => "Choisir une vue",
            "Switch views" => "Changer de vue",
            "Search locally or in the index" => "Rechercher localement ou dans l’index",
            "Manage plugins" => "Gérer les plugins",
            "Space" => "Espace",
            "Alt+Enter" => "Alt+Entrée",
            ":f invoice" => ":f facture",
            ":local invoice" => ":local facture",
            "Choose a folder in the sidebar, double-click a folder to open it, or type its path. Tabs keep their own history and selection." => {
                "Choisissez un dossier dans la barre latérale, ouvrez-le par double-clic ou saisissez son chemin. Chaque onglet garde son historique et sa sélection."
            }
            "Use Icons for a grid, List for details, Columns to explore folder levels, or Gallery for a larger preview." => {
                "La grille montre les icônes, la liste affiche les détails, les colonnes parcourent les niveaux de dossiers et la galerie agrandit l’aperçu."
            }
            "Select a file and press Space to preview it. Use the arrow keys to move between files, then press Space or Escape to close the preview." => {
                "Sélectionnez un fichier et appuyez sur Espace pour l’aperçu. Les flèches parcourent les fichiers. Espace ou Échap ferme Coup d’œil."
            }
            "Type :f invoice to use the same Hyprdesk index as the launcher. Type :local invoice to scan the current folder and its subfolders directly." => {
                "Saisissez :f facture pour utiliser le même index Hyprdesk que le lanceur. Saisissez :local facture pour parcourir le dossier courant et ses sous-dossiers."
            }
            "Use Plugins to choose a search engine and enable SMB, NFS, WebDAV or SSHFS individually. Open this tour again from the Actions menu." => {
                "Ouvrez Plugins pour choisir le moteur de recherche et activer SMB, NFS, WebDAV ou SSHFS séparément. Retrouvez la visite dans le menu Actions."
            }

            "Back" => "Précédent",
            "Forward" => "Suivant",
            "Parent folder" => "Dossier parent",
            "Home folder" => "Dossier personnel",
            "Encrypt with a password" => "Chiffrer avec un mot de passe",
            "Requires 7-Zip (7zip package)" => "Demande 7-Zip (paquet 7zip)",
            "Confirm password" => "Confirmer le mot de passe",
            "AES-256. With .7z, file names are encrypted too." => {
                "AES-256. En .7z, les noms des fichiers sont chiffrés aussi."
            }
            "Enter a password" => "Saisissez un mot de passe",
            "The passwords do not match" => "Les mots de passe ne concordent pas",
            "Only .zip and .7z can be encrypted" => "Seuls .zip et .7z se chiffrent",
            "Encrypted archive" => "Archive chiffrée",
            "This archive is protected by a password." => {
                "Cette archive est protégée par un mot de passe."
            }
            "Wrong password. Try again." => "Mot de passe incorrect. Réessayez.",
            "Extract" => "Extraire",
            "Compression" => "Compression",
            "zip, 7z, tar.gz, tar.xz, tar.zst, tar.bz2; encryption with 7-Zip" => {
                "zip, 7z, tar.gz, tar.xz, tar.zst, tar.bz2 ; chiffrement par 7-Zip"
            }
            "zip, tar.gz, tar.xz, tar.zst, tar.bz2; install 7-Zip (7zip) for 7z and encryption" => {
                "zip, tar.gz, tar.xz, tar.zst, tar.bz2 ; installez 7-Zip (7zip) pour 7z et le chiffrement"
            }
            "folder" => "dossier",
            "folders" => "dossiers",
            "file" => "fichier",
            "files" => "fichiers",
            "free of" => "libres sur",
            "Hidden files shown" => "Fichiers cachés montrés",
            "Hidden files hidden" => "Fichiers cachés masqués",
            "Checksums" => "Sommes de contrôle",
            "Compute checksums" => "Calculer les sommes",
            "Computing checksums…" => "Calcul des sommes…",
            "Click a checksum to copy it" => "Cliquez sur une somme pour la copier",
            "Paste a checksum to verify" => "Coller une somme à vérifier",
            "Not an MD5, SHA-1, SHA-256 or SHA-512 checksum" => {
                "Ni MD5, ni SHA-1, ni SHA-256, ni SHA-512"
            }
            "Matches" => "Concorde",
            "Does not match" => "Ne concorde pas",
            "MD5, SHA-1, SHA-256 and SHA-512 in Get Info" => {
                "MD5, SHA-1, SHA-256 et SHA-512 dans les Informations"
            }
            "Open" => "Ouvrir",
            "Open in new tab" => "Ouvrir dans un onglet",
            "Open in new window" => "Ouvrir dans une fenêtre",
            "New tab" => "Nouvel onglet",
            "Close tab" => "Fermer l’onglet",
            "Duplicate tab" => "Dupliquer l’onglet",
            "Reopen closed tab" => "Rouvrir l’onglet fermé",
            "New window" => "Nouvelle fenêtre",
            "Detach tab" => "Détacher l’onglet",
            "Path" => "Chemin",
            "Edit path" => "Saisir un chemin",
            "Search filenames or enter a filter" => "Rechercher un nom ou saisir un filtre",
            "Search" => "Rechercher",
            "Search actions" => "Rechercher une action",
            "Command palette" => "Palette de commandes",
            "If a name already exists" => "Si un nom existe déjà",
            "Zoom in" => "Zoom avant",
            "Zoom out" => "Zoom arrière",
            "Reset zoom" => "Zoom d’origine",
            "Zoom" => "Zoom",
            "Page" => "Page",
            "Previous page" => "Page précédente",
            "Next page" => "Page suivante",
            "Tags" => "Tags",
            "Create tag" => "Créer un tag",
            "Remove tag" => "Supprimer le tag",
            "Tag name" => "Nom du tag",
            "Choose a unique tag name" => "Choisissez un nom de tag unique",
            "Clear search" => "Quitter la recherche",
            "Save search" => "Enregistrer la recherche",
            "Icons" => "Icônes",
            "List" => "Liste",
            "Columns" => "Colonnes",
            "Gallery" => "Galerie",
            "Refresh" => "Actualiser",
            "Select all" => "Tout sélectionner",
            "Copying" => "Copie",
            "Checking the copy" => "Vérification de la copie",
            "Finishing" => "Finalisation",
            "Paused" => "En pause",
            "Waiting" => "En attente",
            "Stopping…" => "Arrêt en cours…",
            "Resume" => "Reprendre",
            "Stop" => "Arrêter",
            "Moving" => "Déplacement",
            "Administrator rights" => "Droits d’administrateur",
            "This operation needs administrator rights." => {
                "Cette opération demande les droits d’administrateur."
            }
            "The trash can't take these items without administrator rights. Delete them permanently instead?" => {
                "La corbeille ne peut pas prendre ces éléments sans les droits d’administrateur. Les supprimer définitivement ?"
            }
            "Password" => "Mot de passe",
            "Incorrect password" => "Mot de passe incorrect",
            "Authenticate" => "S’authentifier",
            "Show hidden files" => "Afficher les fichiers cachés",
            "Hide hidden files" => "Masquer les fichiers cachés",
            "Show sidebar" => "Afficher la barre latérale",
            "Hide sidebar" => "Masquer la barre latérale",
            "Show inspector" => "Afficher l’inspecteur",
            "Hide inspector" => "Masquer l’inspecteur",
            "Split view" => "Double panneau",
            "Sort" => "Trier",
            // Tri et filtre par type de la vue (barre d'outils).
            "Sort and filter" => "Trier et filtrer",
            "All types" => "Tous les types",
            "Folders" => "Dossiers",
            "Images" => "Images",
            "Audio and video" => "Audio et vidéo",
            "Archives" => "Archives",
            "No items of this type" => "Aucun élément de ce type",
            "Clear type filter" => "Retirer le filtre de type",
            "Name" => "Nom",
            "Size" => "Taille",
            "Type" => "Type",
            "Modified" => "Modification",
            "Link target" => "Cible du lien",
            "Permissions" => "Permissions",
            "Owner" => "Propriétaire",
            "Dimensions" => "Dimensions",
            "Folder" => "Dossier",
            "Text" => "Texte",
            "Media" => "Média",
            "File" => "Fichier",
            "Special file" => "Fichier spécial",
            "Loading…" => "Chargement…",
            "Rendering the preview…" => "Rendu de l’aperçu…",
            "Converting the document…" => "Conversion du document…",
            "Duration" => "Durée",
            "Play" => "Lire",
            "Pause" => "Pause",
            "Playback unavailable: install mpv (libmpv)" => {
                "Lecture indisponible : installer mpv (libmpv)"
            }
            "Title" => "Titre",
            "Artist" => "Artiste",
            "Album" => "Album",
            "Show unknown binary files in hexadecimal" => {
                "Montrer les binaires inconnus en hexadécimal"
            }
            "Preview unavailable" => "Aperçu indisponible",
            "Computing folder usage…" => "Calcul de l'occupation…",
            "Folder usage needs hyprdesk (hyprdesk dirstats)" => {
                "L'occupation du dossier demande hyprdesk (hyprdesk dirstats)"
            }
            "Folder usage unavailable" => "Occupation indisponible",
            "at least" => "au moins",
            "Largest subfolders" => "Plus gros sous-dossiers",
            "Files in this folder" => "Fichiers de ce dossier",
            "Updating…" => "Mise à jour…",
            "No selection" => "Aucune sélection",
            "Select a file to preview it" => "Sélectionnez un fichier à prévisualiser",
            "This folder is empty" => "Ce dossier est vide",
            "No results" => "Aucun résultat",
            "No results in the folders that could be read" => {
                "Aucun résultat dans les dossiers qui ont pu être lus"
            }
            "Searching…" => "Recherche en cours…",
            "No items in the trash" => "La corbeille est vide",
            "Partial results" => "Résultats partiels",
            "items" => "éléments",
            "selected" => "sélectionnés",
            "Actions" => "Actions",
            "Quick Look" => "Coup d’œil",
            "Get Info" => "Informations",
            "Create folder" => "Créer un dossier",
            "Create file" => "Créer un fichier",
            "Rename" => "Renommer",
            "Copy" => "Copier",
            "Cut" => "Couper",
            "Paste" => "Coller",
            "Duplicate" => "Dupliquer",
            "Copy path" => "Copier le chemin",
            "Copy to other pane" => "Copier vers l’autre panneau",
            "Move to other pane" => "Déplacer vers l’autre panneau",
            "Create symbolic link" => "Créer un lien symbolique",
            "Create hard link" => "Créer un lien physique",
            "Open in terminal" => "Ouvrir dans un terminal",
            "Terminal" => "Terminal",
            "Like the desktop" => "Comme le bureau",
            "Other command…" => "Autre commande…",
            "Terminal to use" => "Terminal à utiliser",
            "“Open in terminal” on a folder and on the background; terminal apps open there too" => {
                "« Ouvrir dans un terminal » sur un dossier et sur le fond ; les applications en terminal s’y ouvrent aussi"
            }
            "The folder and the command are added in the way of known terminals; otherwise -e" => {
                "Le dossier et la commande sont ajoutés à la façon des terminaux connus ; sinon -e"
            }
            // MLG-564 : applications et archives du menu contextuel.
            "Open with" => "Ouvrir avec",
            "Open with…" => "Ouvrir avec…",
            "Compress…" => "Compresser…",
            "Compress" => "Compresser",
            "Extract here" => "Extraire ici",
            "Compressing" => "Compression",
            "Extracting" => "Extraction",
            "Search applications" => "Chercher une application",
            "Recommended applications" => "Applications recommandées",
            "Other applications" => "Autres applications",
            "No application found" => "Aucune application trouvée",
            "Always use for this file type" => "Toujours utiliser pour ce type de fichier",
            "Default" => "Par défaut",
            "Unknown archive format" => {
                "Format d’archive inconnu : .zip, .tar.gz, .tar.xz, .tar.zst ou .7z"
            }
            "Move to Trash" => "Mettre à la corbeille",
            "Restore" => "Restaurer",
            "Delete permanently" => "Supprimer définitivement",
            "Empty Trash" => "Vider la corbeille",
            "The Trash is empty" => "La corbeille est vide",
            "This permanently deletes these items from the Trash." => {
                "Ces éléments seront supprimés définitivement de la corbeille."
            }
            "This permanently deletes the selected items from the Trash." => {
                "Les éléments sélectionnés seront définitivement supprimés de la corbeille."
            }
            "This permanently deletes the selected files and folders." => {
                "Les fichiers et dossiers sélectionnés seront définitivement supprimés."
            }
            "You cannot undo this operation." => "Cette opération est irréversible.",
            "Keep both" => "Conserver les deux",
            "Skip conflicts" => "Ignorer les conflits",
            "Stop on conflict" => "Arrêter en cas de conflit",
            "Copy or move files" => "Copier ou déplacer des fichiers",
            "Undo" => "Annuler l’opération",
            "Redo" => "Rétablir l’opération",
            "Nothing to undo" => "Rien à annuler",
            "Nothing to redo" => "Rien à rétablir",
            "Cancel" => "Annuler",
            "Close" => "Fermer",
            "Confirm" => "Confirmer",
            "Save" => "Enregistrer",
            "Working…" => "En cours…",
            "Completed" => "Terminé",
            "Cancelled" => "Annulé",
            "list truncated" => "liste tronquée",
            "Reading the archive…" => "Lecture de l'archive…",
            "Extract to" => "Extraire dans",
            "Choose…" => "Choisir…",
            "Extracting to" => "Extraction vers",
            "Extracted to" => "Extrait dans",
            "Show" => "Afficher",
            "Extract selection" => "Extraire la sélection",
            "Extract all" => "Tout extraire",
            "No folder chooser: type the path" => "Pas de sélecteur de dossier : saisir le chemin",
            "Choose a folder to extract to" => "Choisir un dossier où extraire",
            "Open archive…" => "Ouvrir l'archive…",
            "Empty archive" => "Archive vide",
            "Contents" => "Contenu",
            "Keep it" => "Garder l'existant",
            "Recent" => "Récents",
            "No recent files" => "Aucun fichier récent",
            "Replace" => "Remplacer",
            "File name" => "Nom du fichier",
            "Files to save:" => "Fichiers à enregistrer :",
            "Choose a file" => "Choisissez un fichier",
            "Choose a folder" => "Choisissez un dossier",
            "Give the file a name" => "Donnez un nom au fichier",
            "This name is reserved" => "Ce nom est réservé",
            "This folder does not exist" => "Ce dossier n'existe pas",
            "uncompressed" => "décompressés",
            "Its names are encrypted: open it to give the password." => {
                "Ses noms sont chiffrés : l'ouvrir pour donner le mot de passe."
            }
            "Failed" => "Échec",
            "Skipped" => "Ignorés",
            "No file operations yet" => "Aucune opération pour le moment",
            "Wait for the current operation or cancel it before closing" => {
                "Attendez la fin de l’opération en cours ou annulez-la avant de fermer"
            }
            "Invalid file name" => "Nom de fichier invalide",
            "The destination must be a local folder" => "La destination doit être un dossier local",
            "Appearance" => "Apparence",
            "Light" => "Clair",
            "Dark" => "Sombre",
            "Icon size" => "Taille des icônes",
            "Icon size in lists" => "Taille des icônes des listes",
            "Text size" => "Taille du texte",
            "Sidebar width" => "Largeur de la barre latérale",
            "List columns" => "Colonnes de la liste",
            "List columns…" => "Colonnes de la liste…",
            "Reset columns" => "Colonnes d’origine",
            "Inspector width" => "Largeur de l’inspecteur",
            "Restore session" => "Restaurer la session",
            "Remember the view of each folder" => "Retenir la vue de chaque dossier",
            "Icons or list, sort order and icon size, as you last set them in the folder. Other folders use the default view." => {
                "Icônes ou liste, ordre de tri et taille des icônes, tels que vous les avez laissés dans le dossier. Les autres dossiers prennent la vue par défaut."
            }
            "Forget views" => "Oublier les vues",
            "Reset this folder’s view" => "Rétablir la vue de ce dossier",
            "Window layout" => "Disposition de la fenêtre",
            "Arrange blocks…" => "Recomposer les blocs…",
            "Reset layout" => "Disposition d’origine",
            "Layout" => "Disposition",
            "Drag a block to another edge or between two others; sidebar sections reorder too. Esc to finish." => {
                "Glissez un bloc vers un autre bord ou entre deux autres ; les sections de la barre latérale se réordonnent aussi. Échap pour terminer."
            }
            "Done" => "Terminé",
            "Toolbar" => "Barre d’outils",
            "Sidebar" => "Barre latérale",
            "Inspector" => "Inspecteur",
            "Status bar" => "Barre d’état",
            "Path bar" => "Barre de chemin",
            "Files" => "Fichiers",
            "Sections" => "Sections",
            "hidden" => "masqué",
            "Default view" => "Vue par défaut",
            "Behavior" => "Comportement",
            "Restore this profile" => "Rétablir ce profil",
            "With your changes" => "Avec vos retouches",
            "Same as the desktop" => "Comme le bureau",
            "Now:" => "En ce moment :",
            "Changes with Settings → Windows → Style in hyprdesk." => {
                "Change avec Réglages → Fenêtres → Style de hyprdesk."
            }
            "hyprdesk does not give its window profile: the hyprdesk profile is used." => {
                "hyprdesk n’indique pas son profil de fenêtres : le profil hyprdesk s’applique."
            }
            "Keys" => "Touches",
            "View" => "Vue",
            "at the top" => "en haut",
            "at the bottom" => "en bas",
            "The view, shortcuts and layout below belong to the chosen profile; each profile keeps its own." => {
                "La vue, les raccourcis et la disposition ci-dessous sont ceux du profil choisi ; chaque profil garde les siens."
            }
            "Keyboard shortcuts" => "Raccourcis clavier",
            "Explorer" => "Explorateur",
            "Fit" => "Ajuster",
            "Rotate" => "Tourner",
            "Fullscreen" => "Plein écran",
            "Previous item" => "Élément précédent",
            "Next item" => "Élément suivant",
            // Informations en onglets (MLG-732).
            "General" => "Général",
            "Access rights" => "Droits",
            "Read" => "Lecture",
            "Write" => "Écriture",
            "Execute" => "Exécution",
            "Group" => "Groupe",
            "Others" => "Autres",
            "Apply" => "Appliquer",
            "Reset" => "Rétablir",
            "Remove" => "Retirer",
            "Apply to enclosed items" => "Appliquer aux éléments contenus",
            "Folders get these rights; files get read and write, and keep their execute bit. For a folder, execute means entering it." => {
                "Les dossiers prennent ces droits ; les fichiers en prennent la lecture et l’écriture, et gardent leur exécution. Pour un dossier, l’exécution permet d’y entrer."
            }
            "Applies to the selected items:" => "S’applique aux éléments sélectionnés :",
            "The items have different rights: those of the first one are shown." => {
                "Les éléments n’ont pas tous les mêmes droits : ceux du premier sont affichés."
            }
            "Only the owner can change these rights." => {
                "Seul le propriétaire peut changer ces droits."
            }
            "was" => "avant",
            "items changed" => "éléments changés",
            "refused" => "refusés",
            "Counting the selection…" => "Décompte de la sélection…",
            "Largest selected items" => "Plus gros éléments sélectionnés",
            "Selected files" => "Fichiers sélectionnés",
            "Transparent compression" => "Compression transparente",
            "Follows the volume" => "Suit le volume",
            "no compression" => "sans compression",
            "Off" => "Désactivée",
            "Volume default" => "Celle du volume",
            "None" => "Aucune",
            "Applies to data written from now on; a folder passes it on to the items created inside." => {
                "S’applique aux données écrites désormais ; un dossier la transmet aux éléments qu’on y crée."
            }
            "Compression set" => "Compression réglée",
            "Recompress existing data" => "Recompresser les données existantes",
            "Existing data recompressed." => "Données existantes recompressées.",
            "Rewrites the data: space shared with snapshots is duplicated." => {
                "Récrit les données : la place partagée avec les instantanés est dupliquée."
            }
            "Install btrfs-progs to recompress existing data." => {
                "Installez btrfs-progs pour recompresser les données existantes."
            }
            "Transparent compression needs a Btrfs file system." => {
                "La compression transparente demande un système de fichiers Btrfs."
            }
            "Archive" => "Archive",
            "Turn on the Compression plugin to create archives." => {
                "Activez le plugin Compression pour créer des archives."
            }
            "Turn on the Backup plugin to back up these items." => {
                "Activez le plugin Sauvegarde pour sauvegarder ces éléments."
            }
            "Backup needs hyprdesk, which is not installed." => {
                "La sauvegarde demande hyprdesk, qui n’est pas installé."
            }
            "Backed up" => "Sauvegardé",
            "Backed up with" => "Sauvegardé avec",
            "Not backed up" => "Non sauvegardé",
            _ => label,
        }
    }

    pub fn user_dir(self, key: &str) -> &str {
        match key {
            "DESKTOP" => {
                if self.0 {
                    "Bureau"
                } else {
                    "Desktop"
                }
            }
            "DOCUMENTS" => "Documents",
            "DOWNLOAD" => {
                if self.0 {
                    "Téléchargements"
                } else {
                    "Downloads"
                }
            }
            "PICTURES" => {
                if self.0 {
                    "Images"
                } else {
                    "Pictures"
                }
            }
            "MUSIC" => {
                if self.0 {
                    "Musique"
                } else {
                    "Music"
                }
            }
            "VIDEOS" => {
                if self.0 {
                    "Vidéos"
                } else {
                    "Videos"
                }
            }
            "PROJECTS" => {
                if self.0 {
                    "Projets"
                } else {
                    "Projects"
                }
            }
            _ => key,
        }
    }
}
