//! Disposition des Réglages (`general.settings_layout`, MLG-616) : la
//! barre latérale par groupes d'origine, ou l'une des cinq dispositions
//! inspirées de Windows 11, de macOS et One UI, d'iOS et Android, des
//! Préférences Système classiques et de GNOME/KDE. Toutes rangent les
//! paquets dans les mêmes neuf catégories ([`CATEGORIES`]).

/// Une façon de présenter les Réglages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum Disposition {
    /// Barre latérale par groupes, onglets du paquet ouvert dessous.
    #[default]
    Liste,
    /// A · Windows 11 : barre des catégories et page d'accueil.
    Accueil,
    /// B · macOS et One UI : catégories repliables, une seule ouverte,
    /// résumé sous chaque volet.
    Replis,
    /// C · iOS et Android : accueil, catégorie, volet ; un écran à la fois.
    Niveaux,
    /// D · Préférences Système classiques : grille d'icônes de tous les
    /// volets ; la recherche allume ceux qui correspondent.
    Grille,
    /// E · GNOME et KDE : rail d'icônes, la recherche d'abord, récents.
    Recherche,
}

impl Disposition {
    pub const ALL: [Disposition; 6] = [
        Disposition::Liste,
        Disposition::Accueil,
        Disposition::Replis,
        Disposition::Niveaux,
        Disposition::Grille,
        Disposition::Recherche,
    ];

    /// Mot de la configuration (`settings_layout = "…"`).
    pub fn value(self) -> &'static str {
        match self {
            Disposition::Liste => "liste",
            Disposition::Accueil => "accueil",
            Disposition::Replis => "replis",
            Disposition::Niveaux => "niveaux",
            Disposition::Grille => "grille",
            Disposition::Recherche => "recherche",
        }
    }

    /// Mot de la configuration lu ; quelques synonymes anglais.
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s.trim().to_lowercase().as_str() {
            "liste" | "list" | "sidebar" => Disposition::Liste,
            "accueil" | "home" => Disposition::Accueil,
            "replis" | "collapsible" | "folds" => Disposition::Replis,
            "niveaux" | "levels" | "drill" => Disposition::Niveaux,
            "grille" | "grid" | "icons" => Disposition::Grille,
            "recherche" | "search" => Disposition::Recherche,
            _ => return None,
        })
    }

    /// Le réglage tel qu'écrit ; vide ou inconnu : la liste d'origine.
    pub fn of(s: &str) -> Self {
        Self::parse(s).unwrap_or_default()
    }

    /// Nom montré dans le choix de l'en-tête.
    pub fn label(self) -> &'static str {
        match self {
            Disposition::Liste => "Liste par groupes",
            Disposition::Accueil => "Accueil et catégories",
            Disposition::Replis => "Catégories repliables",
            Disposition::Niveaux => "Trois niveaux",
            Disposition::Grille => "Grille d'icônes",
            Disposition::Recherche => "Recherche d'abord",
        }
    }

    /// Une colonne de navigation à gauche (la liste, l'accueil, les replis,
    /// le rail de la recherche) ; sinon le contenu prend toute la largeur.
    pub fn has_nav(self) -> bool {
        !matches!(self, Disposition::Niveaux | Disposition::Grille)
    }
}

impl std::fmt::Display for Disposition {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(crate::i18n::tr(self.label()))
    }
}

/// Une catégorie : neuf en tout, chaque paquet dans une seule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Categorie {
    pub id: &'static str,
    pub label: &'static str,
    /// Icône (nom freedesktop ou glyphe intégré de `ui/icons.rs`).
    pub icon: &'static str,
    /// Paquets, dans l'ordre de la catégorie.
    pub ids: &'static [&'static str],
}

/// Les paquets intégrés en neuf catégories (canevas de MLG-616).
pub const CATEGORIES: &[Categorie] = &[
    Categorie {
        id: "reseau",
        label: "Réseau et partage",
        icon: "network-wireless",
        ids: &["network", "bt", "share", "remote", "printers"],
    },
    Categorie {
        id: "ecrans",
        label: "Écrans et apparence",
        icon: "video-display",
        ids: &[
            "screens",
            "colors",
            "wallpaper",
            "screensaver",
            "theme",
            "apptheme",
            "animations",
            "icons",
        ],
    },
    Categorie {
        id: "bureau",
        label: "Bureau et fenêtres",
        icon: "user-desktop",
        ids: &[
            "desktop",
            "dock",
            "widgets",
            "bar",
            "panorama",
            "modules",
            "windows",
            "workspaces",
            "layouts",
        ],
    },
    Categorie {
        id: "son",
        label: "Son et notifications",
        icon: "preferences-system-notifications",
        ids: &["sound", "notifications", "focus", "screentime"],
    },
    Categorie {
        id: "saisie",
        label: "Clavier et souris",
        icon: "input-keyboard",
        ids: &["input", "keys", "accessibility"],
    },
    Categorie {
        id: "recherche",
        label: "Recherche et IA",
        icon: "ai-assistant",
        ids: &["launcher", "index", "assistant"],
    },
    Categorie {
        id: "comptes",
        label: "Comptes et sécurité",
        icon: "system-lock-screen",
        ids: &["lock", "passwords", "login", "users", "accounts", "privacy"],
    },
    Categorie {
        id: "systeme",
        label: "Système",
        icon: "help-about",
        ids: &[
            "about",
            "storage",
            "energy",
            "autostart",
            "language",
            "datetime",
            "backup",
            "history",
            "apps",
            "terminal",
        ],
    },
    Categorie {
        id: "avance",
        label: "Avancé",
        icon: "hyprdesk-advanced",
        ids: &["plugins", "performance", "hyprconfig"],
    },
];

/// La catégorie d'identifiant `id`.
pub fn categorie(id: &str) -> Option<&'static Categorie> {
    CATEGORIES.iter().find(|c| c.id == id)
}

/// La catégorie qui range le paquet `page`.
pub fn categorie_de(page: &str) -> Option<&'static Categorie> {
    CATEGORIES.iter().find(|c| c.ids.contains(&page))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mots_aller_retour() {
        for d in Disposition::ALL {
            assert_eq!(Disposition::parse(d.value()), Some(d));
        }
        assert_eq!(Disposition::of(""), Disposition::Liste);
        assert_eq!(Disposition::of("nulle-part"), Disposition::Liste);
        assert_eq!(Disposition::of(" Grid "), Disposition::Grille);
        assert!(!Disposition::Grille.has_nav() && Disposition::Recherche.has_nav());
    }

    #[test]
    fn categories_sans_doublon() {
        let mut vus = std::collections::HashSet::new();
        for c in CATEGORIES {
            assert!(!c.ids.is_empty(), "{} vide", c.id);
            for id in c.ids {
                assert!(vus.insert(*id), "{id} dans deux catégories");
            }
        }
        assert_eq!(CATEGORIES.len(), 9);
        assert_eq!(categorie_de("remote").map(|c| c.id), Some("reseau"));
        assert_eq!(categorie("avance").map(|c| c.ids.len()), Some(3));
    }
}
