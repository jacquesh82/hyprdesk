//! Options choisies dans les menus, retenues d'un lancement à l'autre
//! (MLG-573) : `$XDG_STATE_HOME/hyprterm/options.json`. Les profils
//! (MLG-453) garderont les réglages ; ceci n'est que l'état de l'application.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    /// Complétion à la saisie et Ctrl+clic sur un mot.
    pub completion: bool,
    /// Script d'intégration chargé dans le shell lancé (MLG-574) ; vaut
    /// pour les terminaux ouverts ensuite.
    pub shell_integration: bool,
    /// Texte fantôme : suite proposée d'après l'historique (MLG-575).
    pub ghost: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            completion: true,
            shell_integration: true,
            ghost: true,
        }
    }
}

/// Fichier des options : `HYPRTERM_STATE_DIR` (essais), sinon l'état XDG de
/// l'utilisateur, `%LOCALAPPDATA%` sous Windows.
fn path() -> Option<PathBuf> {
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

impl Options {
    /// Options enregistrées ; celles de départ si le fichier manque ou ne
    /// se lit pas.
    pub fn load() -> Options {
        path()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    /// Enregistre (fichier remplacé d'un coup). Un échec n'empêche rien :
    /// l'option vaut pour cette session.
    pub fn save(self) {
        let Some(p) = path() else { return };
        let Some(dir) = p.parent() else { return };
        if std::fs::create_dir_all(dir).is_err() {
            return;
        }
        let tmp = p.with_extension("json.tmp");
        if let Ok(text) = serde_json::to_vec_pretty(&self)
            && std::fs::write(&tmp, text).is_ok()
        {
            let _ = std::fs::rename(&tmp, &p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_de_départ_et_fichier_partiel() {
        assert!(Options::default().completion);
        // Un fichier d'une autre version : les champs absents gardent leur
        // valeur de départ, les inconnus sont ignorés.
        let o: Options = serde_json::from_str(r#"{"autre": 1}"#).unwrap();
        assert!(o.completion && o.shell_integration && o.ghost);
        let o: Options = serde_json::from_str(r#"{"completion": false}"#).unwrap();
        assert!(!o.completion && o.shell_integration);
    }
}
