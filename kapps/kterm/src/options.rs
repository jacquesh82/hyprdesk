//! Options lues à chaque frappe (complétion, texte fantôme…), tirées des
//! réglages ([`crate::config`]), et dossier d'état de HyprTerm.

use crate::config::Config;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    /// Complétion à la saisie et Ctrl+clic sur un mot.
    pub completion: bool,
    /// Script d'intégration chargé dans le shell lancé (MLG-574) ; vaut
    /// pour les terminaux ouverts ensuite.
    pub shell_integration: bool,
    /// Texte fantôme : suite proposée d'après l'historique (MLG-575).
    pub ghost: bool,
}

impl From<&Config> for Options {
    fn from(c: &Config) -> Options {
        Options {
            completion: c.completion,
            shell_integration: c.shell_integration,
            ghost: c.ghost,
        }
    }
}

/// Ancien fichier des options (avant les profils), lu une dernière fois
/// comme valeurs de départ.
pub fn legacy_file() -> Option<PathBuf> {
    state_dir().map(|d| d.join("options.json"))
}

/// Dossier d'état de HyprTerm (options, historique).
pub fn state_dir() -> Option<PathBuf> {
    let abs = |name: &str| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    abs("HYPRTERM_STATE_DIR").or_else(|| {
        if cfg!(windows) {
            abs("LOCALAPPDATA").map(|p| p.join("HyprTerm"))
        } else {
            abs("XDG_STATE_HOME")
                .or_else(|| std::env::home_dir().map(|h| h.join(".local/state")))
                .map(|p| p.join("hyprterm"))
        }
    })
}
