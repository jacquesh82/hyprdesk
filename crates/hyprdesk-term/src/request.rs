use crate::cli::Args;
use std::ffi::OsString;
use std::path::PathBuf;

/// Une demande d'ouverture : la ligne de commande, le dossier et
/// l'environnement du lanceur, que le terminal ouvert reprend.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Request {
    pub args: Args,
    /// Dossier du lanceur (`--working-directory` l'emporte).
    pub cwd: Option<PathBuf>,
    /// Environnement du lanceur ; vide : celui du serveur.
    pub env: Vec<(OsString, OsString)>,
}

impl Request {
    /// La demande de ce processus.
    pub fn here(args: Args) -> Request {
        Request {
            args,
            cwd: std::env::current_dir().ok(),
            env: std::env::vars_os().collect(),
        }
    }
}
