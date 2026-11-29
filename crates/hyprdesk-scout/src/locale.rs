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
                .unwrap_or(&environment)
                .to_ascii_lowercase()
                .starts_with("fr"),
        )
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
            "File system" => "Système de fichiers",
            "Trash" => "Corbeille",
            "Smart folders" => "Dossiers intelligents",
            "Remove saved search" => "Retirer la recherche",
            "Remove favorite" => "Retirer des favoris",
            "Add to favorites" => "Ajouter aux favoris",
            "Operations" => "Opérations",
            "Settings" => "Réglages",
            "Back" => "Précédent",
            "Forward" => "Suivant",
            "Parent folder" => "Dossier parent",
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
            "Zoom in" => "Agrandir",
            "Zoom out" => "Réduire",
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
            "Show hidden files" => "Afficher les fichiers cachés",
            "Hide hidden files" => "Masquer les fichiers cachés",
            "Show sidebar" => "Afficher la barre latérale",
            "Hide sidebar" => "Masquer la barre latérale",
            "Show inspector" => "Afficher l’inspecteur",
            "Hide inspector" => "Masquer l’inspecteur",
            "Split view" => "Double panneau",
            "Sort" => "Trier",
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
            "Move to Trash" => "Mettre à la corbeille",
            "Restore" => "Restaurer",
            "Delete permanently" => "Supprimer définitivement",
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
            "Cancel" => "Annuler",
            "Close" => "Fermer",
            "Confirm" => "Confirmer",
            "Save" => "Enregistrer",
            "Working…" => "En cours…",
            "Completed" => "Terminé",
            "Cancelled" => "Annulé",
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
            "Text size" => "Taille du texte",
            "Sidebar width" => "Largeur de la barre latérale",
            "Inspector width" => "Largeur de l’inspecteur",
            "Restore session" => "Restaurer la session",
            "Default view" => "Vue par défaut",
            "Fit" => "Ajuster",
            "Rotate" => "Tourner",
            "Fullscreen" => "Plein écran",
            "Previous item" => "Élément précédent",
            "Next item" => "Élément suivant",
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
