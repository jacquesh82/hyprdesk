//! Budgets de ressources et de latence.
//!
//! Les valeurs par défaut reprennent les objectifs de la spécification
//! (section 10) : ce sont des budgets à mesurer, jamais des performances
//! annoncées. Le service refuse de dépasser un budget explicite plutôt que
//! de le violer silencieusement.

use serde::{Deserialize, Serialize};

/// Budgets de ressources du service Cortex, par profil de fonctionnement.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Budgets {
    /// CPU au repos, pourcentage d'un cœur (objectif : < 0,1 %).
    pub cpu_pct_repos_max: f64,
    /// RAM additionnelle au repos, en MiB (objectif Core : < 30).
    pub ram_mio_repos_max: u64,
    /// RAM additionnelle avec le modèle sémantique chargé (objectif : < 150).
    pub ram_mio_modele_max: u64,
    /// Latence p95 d'une décision déterministe, en ms (objectif : < 1).
    pub latence_decision_deterministe_ms: u64,
    /// Latence p95 d'une décision comportementale, en ms (objectif : < 5).
    pub latence_decision_comportementale_ms: u64,
    /// Latence p95 d'un embedding court à chaud, en ms (objectif : < 10).
    pub latence_embedding_ms: u64,
    /// Latence p95 d'un aller-retour IPC simple, en ms (objectif : < 20).
    pub latence_ipc_ms: u64,
}

impl Default for Budgets {
    fn default() -> Self {
        Budgets {
            cpu_pct_repos_max: 0.1,
            ram_mio_repos_max: 30,
            ram_mio_modele_max: 150,
            latence_decision_deterministe_ms: 1,
            latence_decision_comportementale_ms: 5,
            latence_embedding_ms: 10,
            latence_ipc_ms: 20,
        }
    }
}

/// Plafond de latence demandé pour une opération (ms) : une requête qui
/// déclare un budget se verra refuser une réponse au-delà.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BudgetLatence(pub u64);

impl Default for BudgetLatence {
    fn default() -> Self {
        BudgetLatence(50)
    }
}
