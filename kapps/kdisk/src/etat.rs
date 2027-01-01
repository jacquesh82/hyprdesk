//! Ce que HyprDisk retient d'une ouverture à l'autre :
//! `$XDG_STATE_HOME/hyprdisk/etat.json`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Etat {
    /// La carte plutôt que les anneaux.
    pub carte: bool,
    /// La longueur des fichiers plutôt que la place sur le disque.
    pub apparente: bool,
}

pub fn maison() -> PathBuf {
    std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .map_or_else(|| "/".into(), PathBuf::from)
}

/// Chemin affiché, le dossier personnel abrégé en `~`.
pub fn tilde(p: &Path, maison: &Path) -> String {
    match p.strip_prefix(maison) {
        Ok(r) if r.as_os_str().is_empty() => "~".into(),
        Ok(r) if maison != Path::new("/") => format!("~/{}", r.display()),
        _ => p.display().to_string(),
    }
}

/// Un chemin saisi : `~` développé ; absolu seulement.
pub fn chemin_saisi(s: &str, maison: &Path) -> Option<PathBuf> {
    let s = s.trim();
    let p = match s.strip_prefix('~') {
        Some("") => maison.to_path_buf(),
        Some(r) => maison.join(r.strip_prefix('/')?),
        None => PathBuf::from(s),
    };
    p.is_absolute().then_some(p)
}

fn fichier() -> PathBuf {
    std::env::var_os("XDG_STATE_HOME")
        .filter(|v| !v.is_empty())
        .map_or_else(|| maison().join(".local/state"), PathBuf::from)
        .join("hyprdisk/etat.json")
}

/// Un fichier absent ou abîmé rend l'état de départ.
pub fn lire() -> Etat {
    std::fs::read(fichier())
        .ok()
        .and_then(|o| serde_json::from_slice(&o).ok())
        .unwrap_or_default()
}

/// Écrit à part puis renommé : jamais de fichier à moitié écrit.
pub fn ecrire(e: &Etat) -> std::io::Result<()> {
    let f = fichier();
    let dossier = f.parent().unwrap_or(Path::new("/"));
    std::fs::create_dir_all(dossier)?;
    let tmp = dossier.join(format!(".etat.{}.tmp", std::process::id()));
    std::fs::write(&tmp, serde_json::to_vec_pretty(e)?)?;
    std::fs::rename(&tmp, &f).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chemins() {
        let m = Path::new("/home/moi");
        assert_eq!(tilde(m, m), "~");
        assert_eq!(tilde(&m.join("a/b"), m), "~/a/b");
        assert_eq!(tilde(Path::new("/usr"), m), "/usr");
        assert_eq!(tilde(Path::new("/usr"), Path::new("/")), "/usr");
        assert_eq!(chemin_saisi(" ~/a ", m), Some(m.join("a")));
        assert_eq!(chemin_saisi("~", m), Some(m.into()));
        assert_eq!(chemin_saisi("~autre", m), None);
        assert_eq!(chemin_saisi("relatif", m), None);
        assert_eq!(chemin_saisi("/usr", m), Some("/usr".into()));
    }
}
