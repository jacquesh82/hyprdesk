//! Déposer des objets dans un dossier : déplacer ou copier, et ce qui ne
//! peut pas y aller.

use std::path::{Path, PathBuf};

/// Touches tenues au dépôt.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Keys {
    pub ctrl: bool,
    pub shift: bool,
}

/// Déplacer (`true`) ou copier : Ctrl copie, Maj déplace ; sans touche,
/// déplacé sur le même volume, copié vers un autre.
pub fn cut(keys: Keys, first: &Path, destination: &Path) -> bool {
    if keys.ctrl {
        false
    } else if keys.shift {
        true
    } else {
        same_volume(first, destination)
    }
}

/// Même système de fichiers : un déplacement y est un simple renommage.
pub fn same_volume(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    match (std::fs::symlink_metadata(a), std::fs::metadata(b)) {
        (Ok(a), Ok(b)) => a.dev() == b.dev(),
        _ => false,
    }
}

/// Objets qui peuvent aller dans `destination` : ni le dossier dans
/// lui-même ou dans un de ses descendants, ni un objet déjà dans ce dossier
/// (le déposer là ne ferait rien).
pub fn droppable(paths: impl IntoIterator<Item = PathBuf>, destination: &Path) -> Vec<PathBuf> {
    paths
        .into_iter()
        .filter(|path| !destination.starts_with(path) && path.parent() != Some(destination))
        .collect()
}

/// Un des objets porte déjà son nom dans `destination` : le dépôt passe par
/// la confirmation (Remplacer, Conserver les deux, Ignorer).
pub fn conflicts(sources: &[PathBuf], destination: &Path) -> bool {
    sources.iter().any(|source| {
        source
            .file_name()
            .is_some_and(|name| destination.join(name).symlink_metadata().is_ok())
    })
}
