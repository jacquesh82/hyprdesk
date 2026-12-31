//! Contrat des back-ends (spécification §7.2), en synchrone : l'interface
//! l'appelle dans `spawn_blocking`, la bibliothèque reste sans runtime.
//!
//! Les fonctions facultatives ont une implémentation par défaut qui renvoie
//! `UnsupportedCapability` : un back-end ne déclare que ce qu'il fait, et
//! [`Backend::capabilities`] doit le dire.

use serde::{Deserialize, Serialize};

use crate::capacites::{Capabilities, Capability};
use crate::erreur::BackendError;
use crate::modele::{
    BackendId, InstalledInstance, PackageCandidate, PackageDetails, PackageRef, Source,
    UpdateCandidate,
};
use crate::operation::{
    ApprovedPlan, ChangeKind, OperationContext, OperationRequest, TransactionPlan,
};

/// État d'un back-end après sonde (opération non destructive).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackendStatus {
    pub available: bool,
    pub version: Option<String>,
    /// Ce qui manque ou ce qui a été trouvé, en clair.
    pub detail: Option<String>,
    /// Données fictives : affiché partout où le back-end apparaît.
    pub demo: bool,
}

/// Compte rendu d'un rafraîchissement des métadonnées.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefreshReport {
    pub sources_refreshed: usize,
    pub warnings: Vec<String>,
}

/// Recherche dans un back-end.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchQuery {
    pub text: String,
    pub limit: Option<usize>,
}

impl SearchQuery {
    pub fn texte(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            limit: None,
        }
    }
}

/// Changement constaté après la transaction, en relisant l'inventaire.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObservedChange {
    pub package: PackageRef,
    pub kind: ChangeKind,
    pub version: Option<String>,
}

/// Issue d'une exécution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransactionResult {
    pub plan_id: String,
    pub observed: Vec<ObservedChange>,
    /// Écarts entre le plan et l'inventaire relu (jamais tus).
    pub divergences: Vec<String>,
}

/// Contrat d'un back-end.
pub trait Backend: Send + Sync {
    fn id(&self) -> BackendId;

    /// Sonde non destructive : présence, version, état.
    fn probe(&self) -> Result<BackendStatus, BackendError>;

    /// Ce que ce back-end sait faire ici (d'après la sonde).
    fn capabilities(&self) -> Capabilities;

    /// Sources connues du back-end.
    fn sources(&self) -> Result<Vec<Source>, BackendError> {
        Err(BackendError::UnsupportedCapability {
            capacite: Capability::Repositories,
        })
    }

    fn refresh(&self, _ctx: &OperationContext) -> Result<RefreshReport, BackendError> {
        Err(BackendError::UnsupportedCapability {
            capacite: Capability::Refresh,
        })
    }

    fn search(&self, _query: &SearchQuery) -> Result<Vec<PackageCandidate>, BackendError> {
        Err(BackendError::UnsupportedCapability {
            capacite: Capability::Search,
        })
    }

    fn details(&self, _target: &PackageRef) -> Result<PackageDetails, BackendError> {
        Err(BackendError::UnsupportedCapability {
            capacite: Capability::Search,
        })
    }

    fn installed(&self) -> Result<Vec<InstalledInstance>, BackendError> {
        Err(BackendError::UnsupportedCapability {
            capacite: Capability::Inventory,
        })
    }

    /// Paquets propriétaires de fichiers installés (metainfo, Desktop
    /// Entries) : rattachement d'une application à son paquet, prouvé par
    /// le gestionnaire. Les fichiers sans propriétaire sont omis.
    fn proprietaires(
        &self,
        _fichiers: &[std::path::PathBuf],
    ) -> Result<Vec<(std::path::PathBuf, PackageRef)>, BackendError> {
        Err(BackendError::UnsupportedCapability {
            capacite: Capability::Inventory,
        })
    }

    fn updates(&self) -> Result<Vec<UpdateCandidate>, BackendError> {
        Err(BackendError::UnsupportedCapability {
            capacite: Capability::Updates,
        })
    }

    /// Plan résolu par le gestionnaire natif, sans rien modifier.
    fn plan(&self, _request: &OperationRequest) -> Result<TransactionPlan, BackendError> {
        Err(BackendError::UnsupportedCapability {
            capacite: Capability::Plan,
        })
    }

    /// Exécute un plan approuvé : revalide d'abord, puis mute, puis relit
    /// l'inventaire. Lit `ctx.annulation` aux seuls points d'arrêt sûrs.
    fn execute(
        &self,
        _plan: &ApprovedPlan,
        _ctx: &OperationContext,
    ) -> Result<TransactionResult, BackendError> {
        Err(BackendError::UnsupportedCapability {
            capacite: Capability::Install,
        })
    }
}
