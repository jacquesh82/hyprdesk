//! Le helper à lancer en root : celui du paquet (`/usr/bin`), sinon celui
//! posé en root par `scripts/install.sh --from-source` (`/usr/local/bin`) ;
//! jamais une copie que l'utilisateur peut remplacer (MLG-152). Le paquet
//! kinesis_desktop a le sien, dans son dossier.

use std::path::Path;

use hyprdesk_compositeur::bureau::{Bureau, bureau};

pub const PACKAGED: &str = "/usr/bin/hyprdesk-helper";
pub const LOCAL: &str = "/usr/local/bin/hyprdesk-helper";
pub const KINESIS: &str = "/usr/lib/kinesis_desktop/hyprdesk-helper";

/// L'ordre de préférence de chaque bureau : le sien d'abord. Celui de l'autre
/// paquet reste un repli, c'est le même programme.
fn ordre(b: Bureau) -> [&'static str; 3] {
    match b {
        Bureau::Hyprdesk => [PACKAGED, LOCAL, KINESIS],
        Bureau::Kinesis => [KINESIS, PACKAGED, LOCAL],
    }
}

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
    ordre(bureau())
        .into_iter()
        .filter(|p| root_owned(Path::new(p)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chaque_bureau_a_le_sien() {
        assert_eq!(ordre(Bureau::Hyprdesk)[0], PACKAGED);
        assert_eq!(ordre(Bureau::Kinesis)[0], KINESIS);
        assert!(KINESIS.starts_with(hyprdesk_compositeur::bureau::DOSSIER));
    }
}
