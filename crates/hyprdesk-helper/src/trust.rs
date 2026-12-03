//! Le helper à lancer en root : celui du paquet (`/usr/bin`), sinon celui
//! posé en root par `scripts/install.sh --from-source` (`/usr/local/bin`) ;
//! jamais une copie que l'utilisateur peut remplacer (MLG-152).

use std::path::Path;

pub const PACKAGED: &str = "/usr/bin/hyprdesk-helper";
pub const LOCAL: &str = "/usr/local/bin/hyprdesk-helper";

/// Fichier sûr pour root : appartient à root, n'est modifiable ni par le
/// groupe ni par les autres, dans un dossier qui ne l'est pas non plus, et
/// n'est pas un lien.
pub fn root_owned(path: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let safe = |m: &std::fs::Metadata| m.uid() == 0 && m.mode() & 0o022 == 0;
    let Ok(m) = std::fs::symlink_metadata(path) else {
        return false;
    };
    m.is_file()
        && safe(&m)
        && path
            .parent()
            .and_then(|d| std::fs::metadata(d).ok())
            .is_some_and(|d| safe(&d))
}

/// Les helpers sûrs, dans l'ordre de préférence.
pub fn installed() -> Vec<&'static str> {
    [PACKAGED, LOCAL]
        .into_iter()
        .filter(|p| root_owned(Path::new(p)))
        .collect()
}
