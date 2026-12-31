//! Erreur commune à toutes les crates Cortex.
//!
//! Une seule énumération, des variantes par domaine : chaque couche
//! transforme ses erreurs natives en [`Erreur`] sans perdre le contexte.

use thiserror::Error;

/// Erreur de Cortex, traversant les couches et l'IPC.
#[derive(Debug, Error)]
pub enum Erreur {
    #[error("configuration invalide : {0}")]
    Configuration(String),
    #[error("IPC : {0}")]
    Ipc(String),
    #[error("stockage : {0}")]
    Stockage(String),
    #[error("sémantique : {0}")]
    Semantique(String),
    #[error("décision : {0}")]
    Decision(String),
    #[error("apprentissage : {0}")]
    Apprentissage(String),
    #[error("planification : {0}")]
    Planification(String),
    #[error("contexte : {0}")]
    Contexte(String),
    #[error("permission refusée : {0}")]
    Permission(String),
    #[error("capacité indisponible : {0}")]
    Capacite(String),
    #[error("budget dépassé : {0}")]
    Budget(String),
    #[error("indisponible : {0}")]
    Indisponible(String),
    #[error("{0}")]
    Autre(String),
}

/// Résultat courant de Cortex.
pub type Resultat<T> = Result<T, Erreur>;

impl From<std::io::Error> for Erreur {
    fn from(e: std::io::Error) -> Self {
        Erreur::Ipc(e.to_string())
    }
}
