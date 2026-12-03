//! Import d'un thème d'icônes FreeDesktop.org (MLG-520), depuis Thème →
//! Thèmes : une archive (`.tar.gz`, `.tar.xz`, `.tar.zst`, `.zip`…) ou un
//! dossier.
//!
//! L'archive est extraite par `bsdtar` dans un dossier de transit voisin de
//! la destination : il refuse les chemins absolus, `..` et l'écriture à
//! travers un lien. Chaque dossier qui porte un `index.theme` valide
//! (`[Icon Theme]` et `Directories=`) est un thème ; une archive en contient
//! souvent plusieurs (variantes claire, sombre…). Ils sont installés dans
//! `$XDG_DATA_HOME/icons` ; un thème déjà installé du même nom n'est pas
//! écrasé.

use std::path::{Path, PathBuf};

/// Archive plus lourde refusée.
const MAX_ARCHIVE: u64 = 2 << 30;

/// Motifs proposés par le sélecteur de fichier.
pub const GLOBS: &[&str] = &[
    "*.tar.gz",
    "*.tgz",
    "*.tar.xz",
    "*.txz",
    "*.tar.bz2",
    "*.tar.zst",
    "*.tar",
    "*.zip",
    "*.7z",
];

/// Dossier des thèmes d'icônes de l'utilisateur.
pub fn user_icons_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .map(|d| d.join("icons"))
}

/// Compte rendu d'un import.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Imported {
    /// Thèmes installés (nom de dossier).
    pub installed: Vec<String>,
    /// Thèmes déjà présents, laissés tels quels.
    pub existing: Vec<String>,
}

/// Un `index.theme` de thème d'icônes : section `[Icon Theme]` et liste de
/// dossiers (un thème de curseurs seul n'en a pas).
pub fn is_icon_theme(dir: &Path) -> bool {
    let Ok(index) = std::fs::read_to_string(dir.join("index.theme")) else {
        return false;
    };
    let mut in_section = false;
    for line in index.lines().map(str::trim) {
        if line.starts_with('[') {
            in_section = line == "[Icon Theme]";
        } else if in_section
            && let Some(value) = line.strip_prefix("Directories")
            && let Some(value) = value.trim_start().strip_prefix('=')
        {
            return !value.trim().is_empty();
        }
    }
    false
}

/// Nom de dossier acceptable pour un thème installé.
fn usable_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && !name.contains('/')
        && name != "hicolor"
        && name != crate::smartui::THEME_NAME
}

/// Thèmes sous `root` (lui-même compris), sur `depth` niveaux ; ni lien, ni
/// descente sous un thème trouvé.
pub fn find_themes(root: &Path, depth: usize) -> Vec<PathBuf> {
    if is_icon_theme(root) {
        return vec![root.to_path_buf()];
    }
    if depth == 0 {
        return Vec::new();
    }
    let Ok(read) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = read
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .collect();
    dirs.sort();
    dirs.into_iter()
        .flat_map(|d| find_themes(&d, depth - 1))
        .collect()
}

/// Importe `source` (archive ou dossier) dans `dest` (bloquant : à appeler
/// hors du fil de l'interface).
pub fn import(source: &Path, dest: &Path) -> Result<Imported, String> {
    std::fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    if source.is_dir() {
        let themes = find_themes(source, 2);
        return install(&themes, dest, |from, to| {
            let status = std::process::Command::new("cp")
                .arg("-a")
                .arg("--")
                .arg(from)
                .arg(to)
                .status()
                .map_err(|e| e.to_string())?;
            status
                .success()
                .then_some(())
                .ok_or_else(|| crate::i18n::tr("copie du thème impossible").to_string())
        });
    }
    let size = std::fs::metadata(source).map_err(|e| e.to_string())?.len();
    if size > MAX_ARCHIVE {
        return Err(crate::i18n::tr("archive trop lourde (2 Gio au plus)").into());
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    let staging = dest.join(format!(".import-{}-{nanos}", std::process::id()));
    std::fs::create_dir(&staging).map_err(|e| e.to_string())?;
    let result = (|| {
        let out = std::process::Command::new("bsdtar")
            .arg("-x")
            .arg("-f")
            .arg(source)
            .arg("-C")
            .arg(&staging)
            .arg("--no-same-owner")
            .output()
            .map_err(|e| crate::tr!("bsdtar introuvable : {e}", e = e))?;
        if !out.status.success() {
            return Err(crate::tr!(
                "archive illisible : {e}",
                e = String::from_utf8_lossy(&out.stderr).trim()
            ));
        }
        let themes = find_themes(&staging, 3);
        install(&themes, dest, |from, to| {
            std::fs::rename(from, to).map_err(|e| e.to_string())
        })
    })();
    let _ = std::fs::remove_dir_all(&staging);
    result
}

fn install(
    themes: &[PathBuf],
    dest: &Path,
    place: impl Fn(&Path, &Path) -> Result<(), String>,
) -> Result<Imported, String> {
    if themes.is_empty() {
        return Err(crate::i18n::tr(
            "aucun thème d'icônes (pas d'index.theme avec [Icon Theme] et Directories)",
        )
        .into());
    }
    let mut report = Imported::default();
    for theme in themes {
        let Some(name) = theme
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|n| usable_name(n))
        else {
            continue;
        };
        let to = dest.join(name);
        if to.exists() {
            report.existing.push(name.to_string());
            continue;
        }
        place(theme, &to)?;
        report.installed.push(name.to_string());
    }
    if report.installed.is_empty() && report.existing.is_empty() {
        return Err(crate::i18n::tr("aucun thème d'icônes au nom utilisable").into());
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Dossier temporaire retiré à la fin du test.
    struct Tmp(PathBuf);
    impl Tmp {
        fn path(&self) -> &Path {
            &self.0
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn tempdir() -> Tmp {
        use std::sync::atomic::{AtomicU32, Ordering};
        static N: AtomicU32 = AtomicU32::new(0);
        let d = std::env::temp_dir().join(format!(
            "hyprdesk-icon-import-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&d).unwrap();
        Tmp(d)
    }

    fn theme(root: &Path, name: &str) -> PathBuf {
        let d = root.join(name);
        std::fs::create_dir_all(d.join("scalable/mimetypes")).unwrap();
        std::fs::write(
            d.join("index.theme"),
            format!(
                "[Icon Theme]\nName={name}\nDirectories=scalable/mimetypes\n\n[scalable/mimetypes]\nSize=64\nType=Scalable\nContext=MimeTypes\n"
            ),
        )
        .unwrap();
        std::fs::write(d.join("scalable/mimetypes/text-x-generic.svg"), "<svg/>").unwrap();
        d
    }

    #[test]
    fn reconnait_un_theme_d_icones() {
        let root = tempdir();
        let t = theme(root.path(), "Pack");
        assert!(is_icon_theme(&t));
        let cursors = root.path().join("Curseurs");
        std::fs::create_dir_all(&cursors).unwrap();
        std::fs::write(
            cursors.join("index.theme"),
            "[Icon Theme]\nName=C\nInherits=x\n",
        )
        .unwrap();
        assert!(
            !is_icon_theme(&cursors),
            "curseurs seuls : pas de Directories"
        );
        assert_eq!(find_themes(root.path(), 2), [t]);
    }

    #[test]
    fn importe_un_dossier_sans_ecraser() {
        let src = tempdir();
        let dest = tempdir();
        theme(&src.path().join("pack"), "Clair");
        theme(&src.path().join("pack"), "Sombre");
        let r = import(&src.path().join("pack"), dest.path()).unwrap();
        assert_eq!(r.installed, ["Clair", "Sombre"]);
        assert!(
            dest.path()
                .join("Sombre/scalable/mimetypes/text-x-generic.svg")
                .is_file()
        );
        let r = import(&src.path().join("pack"), dest.path()).unwrap();
        assert_eq!(r.existing, ["Clair", "Sombre"], "déjà là : laissés");
        assert!(import(dest.path().join("Clair/scalable").as_path(), dest.path()).is_err());
    }

    #[test]
    fn importe_une_archive() {
        if std::process::Command::new("bsdtar")
            .arg("--version")
            .output()
            .is_err()
        {
            return;
        }
        let src = tempdir();
        let dest = tempdir();
        theme(&src.path().join("Tela-main"), "Tela-test");
        let archive = src.path().join("tela.tar.gz");
        assert!(
            std::process::Command::new("bsdtar")
                .arg("-czf")
                .arg(&archive)
                .arg("-C")
                .arg(src.path())
                .arg("Tela-main")
                .status()
                .unwrap()
                .success()
        );
        let r = import(&archive, dest.path()).unwrap();
        assert_eq!(r.installed, ["Tela-test"]);
        assert!(dest.path().join("Tela-test/index.theme").is_file());
        let left: Vec<_> = std::fs::read_dir(dest.path())
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.file_name())
            .collect();
        assert_eq!(left, ["Tela-test"], "transit retiré");
    }
}
