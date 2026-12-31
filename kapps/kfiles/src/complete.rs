//! Complétion de la barre d'adresse (Ctrl+L, MLG-518).
//!
//! Pendant la saisie, les dossiers qui prolongent le dernier segment du
//! chemin sont proposés sous le champ. Tab complète (le préfixe commun
//! d'abord, comme un shell), les flèches choisissent, Entrée ouvre. `~` et
//! les chemins relatifs au dossier affiché sont compris ; les dossiers
//! cachés ne sont proposés que si le segment commence par un point.

use std::path::{Path, PathBuf};

/// Propositions au plus.
pub const MAX: usize = 12;

/// Dossier à lire et segment à compléter d'une saisie ; `prefix` : ce qui
/// est gardé tel que tapé devant chaque proposition. `None` pour une adresse
/// réseau (`smb://…`).
#[derive(Debug, PartialEq, Eq)]
pub struct Query {
    pub dir: PathBuf,
    pub prefix: String,
    pub segment: String,
}

pub fn query(value: &str, cwd: &Path, home: &Path) -> Option<Query> {
    if value.contains("://") {
        return None;
    }
    // `~` seul : le dossier personnel, à compléter après sa barre.
    let value = if value == "~" { "~/" } else { value };
    let (prefix, segment) = match value.rfind('/') {
        Some(i) => (&value[..=i], &value[i + 1..]),
        None => ("", value),
    };
    let dir = if prefix.is_empty() {
        cwd.to_path_buf()
    } else if let Some(rest) = prefix.strip_prefix("~/") {
        home.join(rest)
    } else if Path::new(prefix).is_absolute() {
        PathBuf::from(prefix)
    } else {
        cwd.join(prefix)
    };
    Some(Query {
        dir,
        prefix: prefix.to_string(),
        segment: segment.to_string(),
    })
}

/// Propositions pour une saisie : `prefix` + nom de dossier + `/`, triées
/// sans tenir compte de la casse. Lit le disque : hors du fil de l'interface.
pub fn complete(value: &str, cwd: &Path, home: &Path) -> Vec<String> {
    let Some(q) = query(value, cwd, home) else {
        return Vec::new();
    };
    let Ok(read) = std::fs::read_dir(&q.dir) else {
        return Vec::new();
    };
    let wanted = q.segment.to_lowercase();
    let hidden = q.segment.starts_with('.');
    let mut names: Vec<String> = read
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let dir = entry.file_type().ok()?.is_dir()
                || (entry.file_type().ok()?.is_symlink() && entry.path().is_dir());
            (dir && (hidden || !name.starts_with('.')) && name.to_lowercase().starts_with(&wanted))
                .then_some(name)
        })
        .collect();
    names.sort_by_key(|name| name.to_lowercase());
    names.truncate(MAX);
    names
        .into_iter()
        .map(|name| format!("{}{name}/", q.prefix))
        .collect()
}

/// Tab : la saisie complétée. La proposition choisie s'il y en a une ;
/// sinon le préfixe commun à toutes s'il allonge la saisie ; sinon la
/// première.
pub fn tab(value: &str, completions: &[String], pick: Option<usize>) -> Option<String> {
    if let Some(chosen) = pick.and_then(|i| completions.get(i)) {
        return Some(chosen.clone());
    }
    let first = completions.first()?;
    let common = completions.iter().skip(1).fold(first.as_str(), |acc, c| {
        let len = acc
            .char_indices()
            .zip(c.chars())
            .take_while(|((_, a), b)| a == b)
            .last()
            .map_or(0, |((i, a), _)| i + a.len_utf8());
        &acc[..len]
    });
    Some(if common.chars().count() > value.chars().count() {
        common.to_string()
    } else {
        first.clone()
    })
}

/// Flèche haut ou bas : la proposition choisie suivante, en boucle.
pub fn step(pick: Option<usize>, len: usize, delta: isize) -> Option<usize> {
    if len == 0 {
        return None;
    }
    Some(match pick {
        None if delta < 0 => len - 1,
        None => 0,
        Some(i) => (i as isize + delta).rem_euclid(len as isize) as usize,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_splits_the_last_segment() {
        let (cwd, home) = (Path::new("/srv/here"), Path::new("/home/u"));
        let q = |v: &str| query(v, cwd, home).unwrap();
        assert_eq!(
            q("/usr/sh"),
            Query {
                dir: "/usr/".into(),
                prefix: "/usr/".into(),
                segment: "sh".into()
            }
        );
        assert_eq!(q("~/Doc").dir, PathBuf::from("/home/u/"));
        assert_eq!(q("~/Doc").prefix, "~/");
        assert_eq!(q("~").dir, PathBuf::from("/home/u/"));
        assert_eq!(q("sub/x").dir, PathBuf::from("/srv/here/sub/"));
        assert_eq!(q("x").dir, PathBuf::from("/srv/here"));
        assert_eq!(q("x").prefix, "");
        assert_eq!(query("smb://nas/share", cwd, home), None);
    }

    #[test]
    fn complete_lists_matching_folders() {
        let root = tempfile::tempdir().unwrap();
        for dir in ["Documents", "docs", "Downloads", ".dotfiles", "Music"] {
            std::fs::create_dir(root.path().join(dir)).unwrap();
        }
        std::fs::write(root.path().join("dossier.txt"), "").unwrap();
        std::os::unix::fs::symlink(root.path().join("Music"), root.path().join("do-link")).unwrap();
        let base = format!("{}/", root.path().display());
        let names = |v: &str| complete(&format!("{base}{v}"), root.path(), root.path());
        assert_eq!(
            names("do"),
            [
                format!("{base}do-link/"),
                format!("{base}docs/"),
                format!("{base}Documents/"),
                format!("{base}Downloads/"),
            ],
            "dossiers seuls, casse ignorée, liens vers un dossier compris"
        );
        assert_eq!(names("Dow"), [format!("{base}Downloads/")]);
        assert_eq!(
            names(".d"),
            [format!("{base}.dotfiles/")],
            "cachés sur demande"
        );
        assert!(!names("").iter().any(|n| n.contains(".dotfiles")));
        // Relatif au dossier affiché : la saisie gardée telle quelle.
        assert_eq!(
            complete("Mu", root.path(), Path::new("/nulle/part")),
            ["Music/"]
        );
        assert!(complete("/nulle/part/x", root.path(), root.path()).is_empty());
    }

    #[test]
    fn tab_completes_like_a_shell() {
        let c = vec!["/a/Documents/".to_string(), "/a/Downloads/".to_string()];
        assert_eq!(
            tab("/a/D", &c, None).as_deref(),
            Some("/a/Do"),
            "préfixe commun"
        );
        assert_eq!(
            tab("/a/Do", &c, None).as_deref(),
            Some("/a/Documents/"),
            "puis la première"
        );
        assert_eq!(
            tab("/a/Do", &c, Some(1)).as_deref(),
            Some("/a/Downloads/"),
            "choisie"
        );
        assert_eq!(tab("/a/x", &[], None), None);
        let accents = vec!["/é/Été/".to_string(), "/é/Étude/".to_string()];
        assert_eq!(tab("/é/", &accents, None).as_deref(), Some("/é/Ét"));
    }

    #[test]
    fn arrows_cycle_through_completions() {
        assert_eq!(step(None, 3, 1), Some(0));
        assert_eq!(step(None, 3, -1), Some(2));
        assert_eq!(step(Some(2), 3, 1), Some(0));
        assert_eq!(step(Some(0), 3, -1), Some(2));
        assert_eq!(step(Some(1), 0, 1), None);
    }
}
