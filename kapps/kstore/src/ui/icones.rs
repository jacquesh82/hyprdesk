//! Icônes d'applications par le thème d'icônes FreeDesktop (thème GTK de
//! l'utilisateur, puis hicolor, puis /usr/share/pixmaps). Sans icône, la
//! carte montre l'initiale de l'application : jamais l'icône d'une autre.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Racines de recherche, dans l'ordre de la spécification.
pub fn racines() -> Vec<PathBuf> {
    let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty());
    let home = var("HOME").map(PathBuf::from);
    let mut r = Vec::new();
    if let Some(h) = &home {
        r.push(h.join(".icons"));
    }
    match var("XDG_DATA_HOME").map(PathBuf::from) {
        Some(d) => r.push(d.join("icons")),
        None => r.extend(home.iter().map(|h| h.join(".local/share/icons"))),
    }
    let dirs = var("XDG_DATA_DIRS").unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    r.extend(std::env::split_paths(&dirs).map(|d| d.join("icons")));
    r
}

/// Thème d'icônes GTK (`gtk-icon-theme-name` de settings.ini).
pub fn theme_gtk() -> Option<String> {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    ["gtk-4.0/settings.ini", "gtk-3.0/settings.ini"]
        .iter()
        .find_map(|f| std::fs::read_to_string(config.join(f)).ok())
        .and_then(|s| theme_dans(&s))
}

pub fn theme_dans(settings: &str) -> Option<String> {
    settings.lines().find_map(|l| {
        let (k, v) = l.split_once('=')?;
        (k.trim() == "gtk-icon-theme-name")
            .then(|| v.trim().trim_matches('"').to_string())
            .filter(|v| !v.is_empty())
    })
}

const TAILLES: [&str; 8] = [
    "scalable", "48x48", "64x64", "96x96", "128x128", "256x256", "32x32", "24x24",
];

/// Chemin de l'icône `nom` (nom du thème, ou chemin absolu).
pub fn chercher(nom: &str, themes: &[String], racines: &[PathBuf]) -> Option<PathBuf> {
    if nom.is_empty() || nom.contains("..") {
        return None;
    }
    let p = Path::new(nom);
    if p.is_absolute() {
        return p.is_file().then(|| p.to_path_buf());
    }
    for theme in themes.iter().map(String::as_str).chain(["hicolor"]) {
        for racine in racines {
            let base = racine.join(theme);
            if !base.is_dir() {
                continue;
            }
            for taille in TAILLES {
                for ext in ["svg", "png"] {
                    let f = base.join(taille).join("apps").join(format!("{nom}.{ext}"));
                    if f.is_file() {
                        return Some(f);
                    }
                }
            }
        }
    }
    ["svg", "png"]
        .iter()
        .map(|e| Path::new("/usr/share/pixmaps").join(format!("{nom}.{e}")))
        .find(|f| f.is_file())
}

/// Cache des icônes résolues.
#[derive(Debug, Default)]
pub struct Icones {
    themes: Vec<String>,
    racines: Vec<PathBuf>,
    vues: HashMap<String, Option<PathBuf>>,
}

impl Icones {
    pub fn nouveau() -> Self {
        Self {
            themes: theme_gtk().into_iter().collect(),
            racines: racines(),
            vues: HashMap::new(),
        }
    }

    pub fn resoudre(&mut self, nom: &str) -> Option<PathBuf> {
        if let Some(v) = self.vues.get(nom) {
            return v.clone();
        }
        let v = chercher(nom, &self.themes, &self.racines);
        self.vues.insert(nom.to_string(), v.clone());
        v
    }
}

/// Initiale affichée sans icône.
pub fn initiale(nom: &str) -> String {
    nom.chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_else(|| "?".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_et_initiale() {
        assert_eq!(
            theme_dans("[Settings]\ngtk-icon-theme-name=Papirus-Dark\n").as_deref(),
            Some("Papirus-Dark")
        );
        assert_eq!(theme_dans("gtk-icon-theme-name="), None);
        assert_eq!(initiale("vlc"), "V");
        assert_eq!(initiale("  "), "?");
    }

    #[test]
    fn recherche_dans_le_theme_puis_hicolor() {
        let d = tempfile::tempdir().unwrap();
        let r = d.path().join("icons");
        let f = r.join("hicolor/48x48/apps/demo.png");
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(&f, b"png").unwrap();
        let g = r.join("Mon-Theme/scalable/apps/demo.svg");
        std::fs::create_dir_all(g.parent().unwrap()).unwrap();
        std::fs::write(&g, b"svg").unwrap();
        let racines = vec![r];
        assert_eq!(chercher("demo", &["Mon-Theme".into()], &racines), Some(g));
        assert_eq!(chercher("demo", &[], &racines), Some(f));
        assert_eq!(chercher("absente", &[], &racines), None);
        assert_eq!(chercher("../x", &[], &racines), None);
    }
}
