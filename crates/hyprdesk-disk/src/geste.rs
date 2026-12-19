//! Ce qu'on accepte de mettre à la corbeille.

use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

/// `chemin` peut aller à la corbeille : ni le dossier personnel ni un dossier
/// qui le contient, ni un point de montage, ni la corbeille elle-même ; et
/// son dossier est à l'utilisateur.
pub fn jetable(chemin: &Path, maison: &Path) -> bool {
    let Some(parent) = chemin.parent() else {
        return false;
    };
    if chemin.file_name().is_none()
        || maison.starts_with(chemin)
        || chemin
            .components()
            .any(|c| c.as_os_str() == "Trash" || c.as_os_str().as_bytes().starts_with(b".Trash-"))
    {
        return false;
    }
    let (Ok(m), Ok(p)) = (
        std::fs::symlink_metadata(chemin),
        std::fs::symlink_metadata(parent),
    ) else {
        return false;
    };
    m.dev() == p.dev() && inscriptible(parent)
}

fn inscriptible(dossier: &Path) -> bool {
    let Ok(c) = CString::new(dossier.as_os_str().as_bytes()) else {
        return false;
    };
    // SAFETY : `c` est une chaîne C valide pendant l'appel.
    unsafe { libc::access(c.as_ptr(), libc::W_OK | libc::X_OK) == 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn garde_fous() {
        let t = tempfile::tempdir().unwrap();
        let maison = t.path().join("moi");
        let films = maison.join("films");
        let corbeille = maison.join(".local/share/Trash/files");
        std::fs::create_dir_all(&films).unwrap();
        std::fs::create_dir_all(&corbeille).unwrap();
        assert!(jetable(&films, &maison));
        assert!(!jetable(&maison, &maison));
        assert!(!jetable(t.path(), &maison));
        assert!(!jetable(Path::new("/"), &maison));
        assert!(!jetable(&corbeille, &maison));
        assert!(!jetable(&maison.join("absent"), &maison));
        assert!(!jetable(Path::new("/proc"), &maison), "point de montage");
    }
}
