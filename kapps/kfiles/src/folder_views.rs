//! Vue de chaque dossier : ce qu'on y a choisi (vue, tri, tailles) se
//! retrouve en y revenant, au prochain démarrage aussi.
//!
//! Seul ce qui a été choisi est noté : un dossier trié par date garde la vue
//! par défaut, et la suit quand elle change. Un dossier absent d'ici n'a que
//! les valeurs par défaut.
//!
//! Le filtre par type n'est pas retenu : des fichiers manqueraient sans
//! raison apparente en revenant dans le dossier.

use crate::{
    config,
    model::{Mode, Place, Sort, decode_path, encode_path},
};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Dossiers gardés, et place de leurs chemins : le fichier reste loin de la
/// limite de lecture des réglages (1 Mio). Les plus anciens partent d'abord.
const FOLDERS: usize = 1000;
const PATHS: usize = 256 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Order {
    pub by: Sort,
    pub descending: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FolderView {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<Mode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order: Option<Order>,
    /// Icônes de la grille, et des lignes de la liste et des colonnes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon_size: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row_size: Option<f32>,
}

/// Un chemin lisible dans le fichier, en octets s'il n'est pas en UTF-8.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
enum Name {
    Text(String),
    Bytes(Vec<u8>),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Folder {
    path: Name,
    view: FolderView,
}

/// Le fichier tel qu'écrit.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Saved {
    version: u16,
    folders: Vec<Folder>,
}

/// Les vues retenues, la dernière changée à la fin.
#[derive(Debug, Clone, Default)]
pub struct FolderViews(Vec<(PathBuf, FolderView)>);

/// Sous quel nom la vue d'un lieu est retenue. Une recherche n'en a pas : elle
/// se montre comme le dossier d'où elle part. La corbeille et les récents ont
/// un nom relatif, qu'aucun dossier ne porte.
pub fn key(place: &Place) -> Option<PathBuf> {
    match place {
        Place::Local(path) => path.is_absolute().then(|| path.clone()),
        Place::Trash => Some("trash".into()),
        Place::Recent => Some("recent".into()),
        Place::Search { .. } => None,
    }
}

impl FolderViews {
    pub fn file(state: &Path) -> PathBuf {
        state.join("folder-views.json")
    }

    pub fn load(state: &Path) -> Result<Self, String> {
        let file = Self::file(state);
        let Some(saved) = config::read::<Saved>(&file)? else {
            return Ok(Self::default());
        };
        if saved.version != 1 {
            return Err(format!("{} · unsupported version", file.display()));
        }
        let within = |value: f32, range: std::ops::RangeInclusive<f32>| {
            value.clamp(*range.start(), *range.end())
        };
        let mut views = Self::default();
        for Folder { path, mut view } in saved.folders {
            let path = match path {
                Name::Text(text) => PathBuf::from(text),
                Name::Bytes(bytes) => decode_path(bytes),
            };
            view.icon_size = view.icon_size.map(|v| within(v, crate::zoom::ICON));
            view.row_size = view.row_size.map(|v| within(v, crate::zoom::ROW));
            views.set(path, view);
        }
        Ok(views)
    }

    pub fn saved(&self) -> Saved {
        Saved {
            version: 1,
            folders: self
                .0
                .iter()
                .map(|(path, view)| Folder {
                    path: path.to_str().map_or_else(
                        || Name::Bytes(encode_path(path)),
                        |text| Name::Text(text.into()),
                    ),
                    view: *view,
                })
                .collect(),
        }
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn get(&self, path: &Path) -> Option<&FolderView> {
        self.0
            .iter()
            .find_map(|(known, view)| (known == path).then_some(view))
    }

    /// Retient `view` ; une vue sans aucun choix s'oublie.
    pub fn set(&mut self, path: PathBuf, view: FolderView) {
        self.forget(&path);
        if view == FolderView::default() {
            return;
        }
        self.0.push((path, view));
        // Un chemin qui n'est pas en UTF-8 s'écrit un octet par ligne.
        let cost = |path: &Path| {
            let len = path.as_os_str().len();
            if path.to_str().is_some() {
                len
            } else {
                len * 16
            }
        };
        let mut total: usize = self.0.iter().map(|(path, _)| cost(path)).sum();
        while self.0.len() > FOLDERS || (total > PATHS && self.0.len() > 1) {
            total -= cost(&self.0.remove(0).0);
        }
    }

    /// Vrai si `path` était retenu.
    pub fn forget(&mut self, path: &Path) -> bool {
        let before = self.0.len();
        self.0.retain(|(known, _)| known != path);
        self.0.len() != before
    }

    /// Un dossier renommé ou déplacé emporte sa vue et celles de ses
    /// sous-dossiers ; vrai si une vue a suivi.
    pub fn relocate(&mut self, from: &Path, to: &Path) -> bool {
        let moved: Vec<_> = self
            .0
            .iter()
            .filter_map(|(path, view)| {
                let rest = path.strip_prefix(from).ok()?;
                // `join("")` ajouterait une barre finale.
                let next = if rest.as_os_str().is_empty() {
                    to.to_path_buf()
                } else {
                    to.join(rest)
                };
                Some((path.clone(), next, *view))
            })
            .collect();
        for (old, _, _) in &moved {
            self.forget(old);
        }
        let any = !moved.is_empty();
        for (_, next, view) in moved {
            self.set(next, view);
        }
        any
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{ffi::OsString, os::unix::ffi::OsStringExt};

    fn by_date() -> FolderView {
        FolderView {
            order: Some(Order {
                by: Sort::Modified,
                descending: true,
            }),
            ..Default::default()
        }
    }

    #[test]
    fn views_survive_a_restart_even_for_names_that_are_not_utf8() {
        let root = tempfile::tempdir().unwrap();
        let odd = PathBuf::from(OsString::from_vec(b"/tmp/\xff\xfe".to_vec()));
        let mut views = FolderViews::default();
        views.set("/home/é".into(), by_date());
        views.set(
            odd.clone(),
            FolderView {
                mode: Some(Mode::Gallery),
                icon_size: Some(96.),
                ..Default::default()
            },
        );
        config::save(&FolderViews::file(root.path()), &views.saved()).unwrap();
        let read = FolderViews::load(root.path()).unwrap();
        assert_eq!(read.len(), 2);
        assert_eq!(read.get(Path::new("/home/é")), Some(&by_date()));
        assert_eq!(read.get(&odd).unwrap().icon_size, Some(96.));
    }

    #[test]
    fn a_missing_file_is_empty_and_a_broken_one_is_an_error() {
        let root = tempfile::tempdir().unwrap();
        assert_eq!(FolderViews::load(root.path()).unwrap().len(), 0);
        std::fs::write(FolderViews::file(root.path()), "{").unwrap();
        assert!(FolderViews::load(root.path()).is_err());
    }

    #[test]
    fn the_file_stays_readable_however_many_folders_are_set() {
        let root = tempfile::tempdir().unwrap();
        let odd = |n: usize| {
            let mut name = format!("/{n}/").into_bytes();
            name.resize(4000, 0xff);
            PathBuf::from(OsString::from_vec(name))
        };
        let mut views = FolderViews::default();
        for n in 0..FOLDERS + 20 {
            views.set(format!("/d/{n}").into(), by_date());
        }
        assert_eq!(views.len(), FOLDERS);
        assert!(
            views.get(Path::new("/d/0")).is_none(),
            "le plus ancien part"
        );
        for n in 0..60 {
            views.set(odd(n), by_date());
        }
        config::save(&FolderViews::file(root.path()), &views.saved()).unwrap();
        let read = FolderViews::load(root.path()).unwrap();
        assert!(read.get(&odd(59)).is_some());
    }

    #[test]
    fn a_moved_folder_takes_its_views_along() {
        let mut views = FolderViews::default();
        for path in ["/a", "/a/b", "/ab"] {
            views.set(path.into(), by_date());
        }
        assert!(views.relocate(Path::new("/a"), Path::new("/z")));
        for (path, known) in [("/a", false), ("/z", true), ("/z/b", true), ("/ab", true)] {
            assert_eq!(views.get(Path::new(path)).is_some(), known, "{path}");
        }
        assert!(!views.relocate(Path::new("/nowhere"), Path::new("/y")));
    }

    #[test]
    fn a_view_without_any_choice_is_not_kept() {
        let mut views = FolderViews::default();
        views.set("/a".into(), by_date());
        views.set("/a".into(), FolderView::default());
        assert_eq!(views.len(), 0);
    }
}
