//! Barre d'état (MLG-585) : ce que contient le dossier, ce qui est
//! sélectionné et la place libre du volume.

use crate::model::Entry;
use std::{collections::HashSet, path::Path, path::PathBuf};

/// Les comptes du dossier affiché et de la sélection.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Summary {
    pub folders: usize,
    pub files: usize,
    pub selected: usize,
    /// Taille des fichiers sélectionnés (les dossiers n'y comptent pas).
    pub selected_size: u64,
    pub selected_folders: usize,
}

pub fn summary(entries: &[Entry], selected: &HashSet<PathBuf>) -> Summary {
    let mut s = Summary::default();
    for entry in entries {
        let chosen = selected.contains(&entry.path);
        if entry.is_dir() {
            s.folders += 1;
            if chosen {
                s.selected += 1;
                s.selected_folders += 1;
            }
        } else {
            s.files += 1;
            if chosen {
                s.selected += 1;
                s.selected_size += entry.size;
            }
        }
    }
    s
}

/// Place libre pour l'utilisateur et taille du volume qui porte `path`.
pub fn free_space(path: &Path) -> Option<(u64, u64)> {
    let stat = rustix::fs::statvfs(path).ok()?;
    let block = stat.f_frsize.max(1);
    Some((stat.f_bavail * block, stat.f_blocks * block))
}
