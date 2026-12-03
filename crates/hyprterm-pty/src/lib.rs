//! Pseudo-terminal de HyprTerm.

use std::ffi::OsString;
use std::path::PathBuf;

#[cfg(unix)]
mod unix;
#[cfg(unix)]
pub use unix::{Pty, user_shell};
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{Pty, user_shell};

/// Taille du terminal, en cellules et en pixels.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Size {
    pub rows: u16,
    pub cols: u16,
    pub pixel_width: u16,
    pub pixel_height: u16,
}

/// Programme à lancer.
#[derive(Debug, Clone, Default)]
pub struct Spawn {
    /// Programme ; le shell par défaut de la plateforme si vide.
    pub program: Option<PathBuf>,
    pub args: Vec<OsString>,
    /// Sous Unix, lancer en shell de connexion (`argv[0]` préfixé de `-`).
    pub login: bool,
    pub cwd: Option<PathBuf>,
    /// Variables à poser (en plus de l'environnement hérité).
    pub env: Vec<(OsString, OsString)>,
    /// Variables à retirer de l'environnement hérité.
    pub env_remove: Vec<OsString>,
    pub size: Size,
}

/// Ce qui a la main dans le terminal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Foreground {
    /// Groupe de processus au premier plan.
    pub pgid: i32,
    /// Nom du programme (`/proc/<pgid>/comm`).
    pub name: Option<String>,
    /// Dossier courant du programme (`/proc/<pgid>/cwd`).
    pub cwd: Option<PathBuf>,
    /// L'écho est coupé : le programme lit un mot de passe.
    pub echo_off: bool,
}
