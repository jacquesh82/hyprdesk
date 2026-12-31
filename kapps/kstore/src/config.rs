//! Configuration de HyprStore (`config.toml`, spécification §10.3).
//!
//! Fichier absent : valeurs par défaut, rien n'est écrit. Fichier illisible
//! ou invalide : valeurs par défaut et un avertissement, le fichier n'est
//! pas écrasé (l'utilisateur garde ce qu'il a écrit). Une clé inconnue est
//! ignorée, une clé absente prend sa valeur par défaut.

use std::path::Path;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    /// Thème de hyprdesk s'il est là, sinon clair ou sombre selon le système.
    #[default]
    System,
    Light,
    Dark,
}

/// Mouvements réduits : `system` suit le réglage du bureau.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mouvement {
    #[default]
    System,
    Reduce,
    Full,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ui {
    pub theme: Theme,
    /// `auto`, `fr` ou `en`.
    pub locale: String,
    pub reduce_motion: Mouvement,
}

impl Default for Ui {
    fn default() -> Self {
        Self {
            theme: Theme::System,
            locale: "auto".into(),
            reduce_motion: Mouvement::System,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Catalogue {
    pub refresh_on_launch: bool,
    pub cache_max_age_hours: u32,
    /// Plafond du cache des icônes et captures (Mio).
    pub media_cache_mb: u32,
}

impl Default for Catalogue {
    fn default() -> Self {
        Self {
            refresh_on_launch: true,
            cache_max_age_hours: 24,
            media_cache_mb: crate::medias::PLAFOND_MIO as u32,
        }
    }
}

/// Périmètre proposé par défaut à l'installation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PerimetreParDefaut {
    /// Demander à chaque fois.
    #[default]
    Ask,
    User,
    System,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    /// Ordre de préférence des familles de sources (§7.5) ; configurable,
    /// ce n'est pas un classement de sécurité.
    pub preferred_sources: Vec<String>,
    pub default_scope: PerimetreParDefaut,
    /// Montrer les bibliothèques et paquets sans application.
    pub show_technical_packages: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            preferred_sources: vec![
                "native-official".into(),
                "flatpak".into(),
                "appimage".into(),
            ],
            default_scope: PerimetreParDefaut::Ask,
            show_technical_packages: false,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Securite {
    /// Constructions communautaires (AUR, après le MVP).
    pub allow_community_builds: bool,
    /// Téléchargements sans somme ni signature (AppImage). Ne désactive
    /// jamais les contrôles d'un gestionnaire natif.
    pub allow_unverified_downloads: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MisesAJour {
    /// Toujours faux par défaut : rien ne s'installe sans confirmation.
    pub automatic_install: bool,
    pub notify: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Confidentialite {
    /// Aucune télémétrie n'existe ; le réglage reste faux.
    pub telemetry: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub ui: Ui,
    pub catalog: Catalogue,
    pub preferences: Preferences,
    pub security: Securite,
    pub updates: MisesAJour,
    pub privacy: Confidentialite,
}

/// Configuration lue, avec ce qui a empêché de la lire.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lecture {
    pub config: Config,
    pub avertissement: Option<String>,
}

impl Config {
    /// Lit `config.toml` ; jamais d'échec (voir l'en-tête du module).
    pub fn lire(fichier: &Path) -> Lecture {
        let texte = match std::fs::read_to_string(fichier) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Lecture {
                    config: Config::default(),
                    avertissement: None,
                };
            }
            Err(e) => {
                return Lecture {
                    config: Config::default(),
                    avertissement: Some(format!("{} : {e}", fichier.display())),
                };
            }
        };
        match toml::from_str::<Config>(&texte) {
            Ok(mut config) => {
                // Pas de télémétrie, quoi qu'écrive le fichier.
                config.privacy.telemetry = false;
                Lecture {
                    config,
                    avertissement: None,
                }
            }
            Err(e) => Lecture {
                config: Config::default(),
                avertissement: Some(format!("{} : {}", fichier.display(), e.message())),
            },
        }
    }

    /// Écrit `config.toml` d'un coup (fichier temporaire puis renommage).
    pub fn ecrire(&self, fichier: &Path) -> std::io::Result<()> {
        let texte = toml::to_string_pretty(self).map_err(std::io::Error::other)?;
        if let Some(d) = fichier.parent() {
            std::fs::create_dir_all(d)?;
        }
        let tmp = fichier.with_extension("toml.tmp");
        std::fs::write(&tmp, texte)?;
        std::fs::rename(&tmp, fichier)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn absent_donne_les_valeurs_par_defaut_sans_rien_ecrire() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("hyprstore/config.toml");
        let l = Config::lire(&f);
        assert_eq!(l.config, Config::default());
        assert_eq!(l.avertissement, None);
        assert!(!f.exists());
        assert!(!l.config.privacy.telemetry);
        assert!(!l.config.updates.automatic_install);
    }

    #[test]
    fn exemple_de_la_specification() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("config.toml");
        std::fs::write(
            &f,
            r#"
[ui]
theme = "dark"
locale = "fr"

[catalog]
cache_max_age_hours = 6

[preferences]
preferred_sources = ["flatpak", "native-official"]
default_scope = "user"

[privacy]
telemetry = true

[inconnu]
x = 1
"#,
        )
        .unwrap();
        let l = Config::lire(&f);
        assert_eq!(l.avertissement, None);
        let c = l.config;
        assert_eq!(c.ui.theme, Theme::Dark);
        assert_eq!(c.ui.locale, "fr");
        assert_eq!(c.ui.reduce_motion, Mouvement::System);
        assert_eq!(c.catalog.cache_max_age_hours, 6);
        assert!(c.catalog.refresh_on_launch);
        assert_eq!(c.preferences.preferred_sources[0], "flatpak");
        assert_eq!(c.preferences.default_scope, PerimetreParDefaut::User);
        assert!(!c.privacy.telemetry, "jamais de télémétrie");
    }

    #[test]
    fn invalide_garde_le_fichier() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("config.toml");
        std::fs::write(&f, "[ui\ntheme = 3").unwrap();
        let l = Config::lire(&f);
        assert_eq!(l.config, Config::default());
        assert!(l.avertissement.is_some());
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "[ui\ntheme = 3");
    }

    #[test]
    fn aller_retour() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("a/b/config.toml");
        let mut c = Config::default();
        c.ui.theme = Theme::Light;
        c.security.allow_unverified_downloads = true;
        c.ecrire(&f).unwrap();
        assert_eq!(Config::lire(&f).config, c);
        assert!(!f.with_extension("toml.tmp").exists());
    }
}
