//! Réglages : `~/.config/hyprnote/config.json`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Affichage {
    #[default]
    Edition,
    Double,
    Lecture,
}

/// Ce que montre le volet de gauche (MLG-720, MLG-724).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Vue {
    #[default]
    Notes,
    /// Les titres de la note (MLG-742).
    Plan,
    Fichiers,
    Recherche,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Dossier des notes ; vide : `<Documents>/Notes`.
    pub dossier: Option<PathBuf>,
    pub affichage: Affichage,
    pub volet: bool,
    pub chasse_fixe: bool,
    /// Numéros de ligne dans une marge (NOTE.7).
    pub numeros: bool,
    /// Retour à la ligne des lignes longues ; sinon défilement de côté
    /// (NOTE.8).
    pub retour: bool,
    /// Panneau ouvert à droite : le plugin, ou la liste des plugins
    /// (MLG-714).
    pub panneau: Option<String>,
    /// Explorateur de fichiers (plugin intégré, MLG-720) : activé.
    pub explorateur: bool,
    /// Notes, fichiers ou recherche dans les fichiers.
    pub vue: Vue,
    /// Racine de l'explorateur ; vide : le dossier du fichier courant.
    pub racine_fichiers: Option<PathBuf>,
    /// Fichiers cachés (commençant par un point) montrés.
    pub caches: bool,
    pub taille: f32,
    /// Dernière note ouverte.
    pub derniere: Option<PathBuf>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            dossier: None,
            affichage: Affichage::Edition,
            volet: true,
            chasse_fixe: false,
            numeros: false,
            retour: true,
            panneau: None,
            explorateur: true,
            vue: Vue::Notes,
            racine_fichiers: None,
            caches: false,
            taille: 16.0,
            derniere: None,
        }
    }
}

pub const TAILLES: std::ops::RangeInclusive<f32> = 10.0..=32.0;

pub fn fichier() -> Option<PathBuf> {
    let var = |k: &str| {
        std::env::var_os(k)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let base = var("XDG_CONFIG_HOME").or_else(|| Some(var("HOME")?.join(".config")))?;
    Some(base.join("hyprnote/config.json"))
}

/// Réglages lus, et s'il est permis de les réécrire : un fichier illisible
/// (faute de frappe à la main) n'est jamais remplacé.
pub fn lire(f: &Path) -> (Config, bool) {
    let mut c: Config = match std::fs::read(f) {
        Ok(o) => match serde_json::from_slice(&o) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("hyprdesk-note : {} : {e}", f.display());
                return (Config::default(), false);
            }
        },
        Err(e) => {
            return (Config::default(), e.kind() == std::io::ErrorKind::NotFound);
        }
    };
    c.taille = if c.taille.is_finite() {
        c.taille.clamp(*TAILLES.start(), *TAILLES.end())
    } else {
        16.0
    };
    c.dossier = c.dossier.filter(|d| d.is_absolute());
    (c, true)
}

pub fn ecrire(f: &Path, c: &Config) -> std::io::Result<()> {
    let dossier = f
        .parent()
        .ok_or_else(|| std::io::Error::other("config.json"))?;
    std::fs::create_dir_all(dossier)?;
    let tmp = dossier.join(format!(".config.{}.tmp", std::process::id()));
    std::fs::write(&tmp, serde_json::to_vec_pretty(c)?)?;
    std::fs::rename(&tmp, f).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aller_retour_et_fichier_abime() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("x/config.json");
        assert_eq!(lire(&f), (Config::default(), true));
        let c = Config {
            affichage: Affichage::Double,
            taille: 20.0,
            ..Default::default()
        };
        ecrire(&f, &c).unwrap();
        assert_eq!(lire(&f), (c, true));
        std::fs::write(&f, r#"{"taille": 900, "dossier": "relatif"}"#).unwrap();
        let (c, _) = lire(&f);
        assert_eq!((c.taille, c.dossier), (32.0, None));
        std::fs::write(&f, "{").unwrap();
        assert_eq!(lire(&f), (Config::default(), false));
    }
}
