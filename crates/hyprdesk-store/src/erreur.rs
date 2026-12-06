//! Erreurs métier (spécification §8.3). Chacune porte un code stable
//! ([`ErrorCode`]) qui décide du comportement de l'interface, et un message
//! dans la langue de l'interface.

use serde::{Deserialize, Serialize};

use crate::capacites::Capability;
use crate::langue::{t, tf};
use crate::modele::BackendId;
use crate::operation::OperationState;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum BackendError {
    /// Le back-end manque ou ne répond pas : actions désactivées,
    /// diagnostics proposés.
    BackendUnavailable {
        backend: BackendId,
        raison: String,
    },
    /// Fonction absente : masquée ou désactivée avec explication.
    UnsupportedCapability {
        capacite: Capability,
    },
    /// Le gestionnaire réel est occupé (verrou de pacman…).
    Busy {
        detenteur: Option<String>,
    },
    /// Hors ligne : pas de nouvelle tentative en boucle.
    NetworkUnavailable,
    /// Authentification refusée ou abandonnée : arrêt, aucun contournement.
    AuthenticationDenied,
    /// Signature invalide : la transaction ou le fichier est bloqué.
    SignatureInvalid {
        cible: String,
    },
    /// Le plan revérifié diffère du plan validé : nouvelle confirmation.
    PlanChanged,
    /// Le consentement a dépassé sa durée de validité.
    PlanExpired,
    /// Conflit rendu par le solveur du back-end, tel quel.
    DependencyConflict {
        details: String,
    },
    /// Espace insuffisant : rien n'est supprimé automatiquement.
    InsufficientSpace {
        necessaire: Option<u64>,
        disponible: Option<u64>,
    },
    /// Le système est dans un état à réparer par les moyens officiels du
    /// back-end (actions proposées).
    RecoveryRequired {
        actions: Vec<String>,
    },
    /// Communication perdue pendant une mutation : réconcilier avant toute
    /// nouvelle opération qui toucherait les mêmes paquets.
    OutcomeUnknown,
    /// Annulation coopérative honorée.
    Cancelled,
    NotFound {
        cible: String,
    },
    /// Transition refusée par la machine à états (erreur de programmation
    /// ou d'ordre des événements, jamais à cacher).
    InvalidTransition {
        de: OperationState,
        vers: OperationState,
    },
    /// Toute autre erreur du back-end, avec son message.
    Other {
        message: String,
    },
}

/// Code stable d'une erreur (journaux, historique, choix du comportement).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ErrorCode {
    BackendUnavailable,
    UnsupportedCapability,
    Busy,
    NetworkUnavailable,
    AuthenticationDenied,
    SignatureInvalid,
    PlanChanged,
    PlanExpired,
    DependencyConflict,
    InsufficientSpace,
    RecoveryRequired,
    OutcomeUnknown,
    Cancelled,
    NotFound,
    InvalidTransition,
    Other,
}

impl ErrorCode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::BackendUnavailable => "BackendUnavailable",
            Self::UnsupportedCapability => "UnsupportedCapability",
            Self::Busy => "Busy",
            Self::NetworkUnavailable => "NetworkUnavailable",
            Self::AuthenticationDenied => "AuthenticationDenied",
            Self::SignatureInvalid => "SignatureInvalid",
            Self::PlanChanged => "PlanChanged",
            Self::PlanExpired => "PlanExpired",
            Self::DependencyConflict => "DependencyConflict",
            Self::InsufficientSpace => "InsufficientSpace",
            Self::RecoveryRequired => "RecoveryRequired",
            Self::OutcomeUnknown => "OutcomeUnknown",
            Self::Cancelled => "Cancelled",
            Self::NotFound => "NotFound",
            Self::InvalidTransition => "InvalidTransition",
            Self::Other => "Other",
        }
    }

    /// Une nouvelle tentative automatique est-elle permise ? Jamais pour un
    /// refus, une signature, un conflit ou un résultat inconnu.
    pub fn reessai_automatique(self) -> bool {
        matches!(self, Self::Busy)
    }

    /// Faut-il revoir le plan avec l'utilisateur ?
    pub fn replanifier(self) -> bool {
        matches!(self, Self::PlanChanged | Self::PlanExpired)
    }
}

impl BackendError {
    pub fn code(&self) -> ErrorCode {
        match self {
            Self::BackendUnavailable { .. } => ErrorCode::BackendUnavailable,
            Self::UnsupportedCapability { .. } => ErrorCode::UnsupportedCapability,
            Self::Busy { .. } => ErrorCode::Busy,
            Self::NetworkUnavailable => ErrorCode::NetworkUnavailable,
            Self::AuthenticationDenied => ErrorCode::AuthenticationDenied,
            Self::SignatureInvalid { .. } => ErrorCode::SignatureInvalid,
            Self::PlanChanged => ErrorCode::PlanChanged,
            Self::PlanExpired => ErrorCode::PlanExpired,
            Self::DependencyConflict { .. } => ErrorCode::DependencyConflict,
            Self::InsufficientSpace { .. } => ErrorCode::InsufficientSpace,
            Self::RecoveryRequired { .. } => ErrorCode::RecoveryRequired,
            Self::OutcomeUnknown => ErrorCode::OutcomeUnknown,
            Self::Cancelled => ErrorCode::Cancelled,
            Self::NotFound { .. } => ErrorCode::NotFound,
            Self::InvalidTransition { .. } => ErrorCode::InvalidTransition,
            Self::Other { .. } => ErrorCode::Other,
        }
    }

    pub fn autre(message: impl Into<String>) -> Self {
        Self::Other {
            message: message.into(),
        }
    }
}

/// Taille lisible (octets, Kio, Mio, Gio).
pub fn taille(octets: u64) -> String {
    const U: [&str; 4] = ["o", "Kio", "Mio", "Gio"];
    let mut v = octets as f64;
    let mut i = 0;
    while v >= 1024.0 && i + 1 < U.len() {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{octets} {}", U[0])
    } else {
        format!("{v:.1} {}", U[i])
    }
}

impl std::fmt::Display for BackendError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = match self {
            Self::BackendUnavailable { backend, raison } => {
                tf("{} est indisponible : {}", &[backend, raison])
            }
            Self::UnsupportedCapability { capacite: c } => {
                tf("Fonction non prise en charge par ce back-end : {}", &[c])
            }
            Self::Busy { detenteur: None } => t("Le gestionnaire de paquets est occupé").into(),
            Self::Busy { detenteur: Some(d) } => {
                tf("Le gestionnaire de paquets est occupé : {}", &[d])
            }
            Self::NetworkUnavailable => t("Réseau indisponible").into(),
            Self::AuthenticationDenied => t("Authentification refusée").into(),
            Self::SignatureInvalid { cible } => tf("Signature invalide : {}", &[cible]),
            Self::PlanChanged => {
                t("Le plan a changé depuis sa validation : il faut le revoir").into()
            }
            Self::PlanExpired => t("Le plan validé a expiré : il faut le revoir").into(),
            Self::DependencyConflict { details } => tf("Conflit de dépendances : {}", &[details]),
            Self::InsufficientSpace {
                necessaire: Some(n),
                disponible: Some(d),
            } => tf(
                "Espace disque insuffisant : {} nécessaires, {} disponibles",
                &[&taille(*n), &taille(*d)],
            ),
            Self::InsufficientSpace { .. } => t("Espace disque insuffisant").into(),
            Self::RecoveryRequired { actions } => {
                tf("Réparation nécessaire : {}", &[&actions.join(" ; ")])
            }
            Self::OutcomeUnknown => {
                t("Résultat inconnu : l'état réel sera relu avant toute autre opération").into()
            }
            Self::Cancelled => t("Opération annulée").into(),
            Self::NotFound { cible } => tf("Introuvable : {}", &[cible]),
            Self::InvalidTransition { de, vers } => {
                tf("Transition interdite : {} → {}", &[de, vers])
            }
            Self::Other { message } => tf("Erreur du back-end : {}", &[message]),
        };
        f.write_str(&s)
    }
}

impl std::error::Error for BackendError {}

#[cfg(test)]
mod tests {
    use super::*;

    fn exemples() -> Vec<BackendError> {
        vec![
            BackendError::BackendUnavailable {
                backend: BackendId::Pacman,
                raison: "absent".into(),
            },
            BackendError::UnsupportedCapability {
                capacite: Capability::Rollback,
            },
            BackendError::Busy { detenteur: None },
            BackendError::Busy {
                detenteur: Some("/var/lib/pacman/db.lck".into()),
            },
            BackendError::NetworkUnavailable,
            BackendError::AuthenticationDenied,
            BackendError::SignatureInvalid {
                cible: "vlc".into(),
            },
            BackendError::PlanChanged,
            BackendError::PlanExpired,
            BackendError::DependencyConflict {
                details: "a et b".into(),
            },
            BackendError::InsufficientSpace {
                necessaire: Some(3 << 20),
                disponible: Some(1 << 20),
            },
            BackendError::InsufficientSpace {
                necessaire: None,
                disponible: None,
            },
            BackendError::RecoveryRequired {
                actions: vec!["pacman -Dk".into()],
            },
            BackendError::OutcomeUnknown,
            BackendError::Cancelled,
            BackendError::NotFound { cible: "x".into() },
            BackendError::InvalidTransition {
                de: OperationState::Succeeded,
                vers: OperationState::Running,
            },
            BackendError::autre("boum"),
        ]
    }

    #[test]
    fn codes_et_messages() {
        for e in exemples() {
            let msg = e.to_string();
            assert!(!msg.is_empty() && !msg.contains("{}"), "{msg}");
            // L'historique garde l'erreur structurée : aller-retour JSON.
            let json = serde_json::to_string(&e).unwrap();
            let relu: BackendError = serde_json::from_str(&json).unwrap();
            assert_eq!(relu, e);
            assert!(json.contains("\"code\""), "{json}");
        }
        assert_eq!(
            BackendError::InsufficientSpace {
                necessaire: Some(3 << 20),
                disponible: Some(1 << 20)
            }
            .to_string(),
            "Espace disque insuffisant : 3.0 Mio nécessaires, 1.0 Mio disponibles"
        );
    }

    #[test]
    fn politiques_de_reessai() {
        assert!(ErrorCode::Busy.reessai_automatique());
        for c in [
            ErrorCode::AuthenticationDenied,
            ErrorCode::SignatureInvalid,
            ErrorCode::OutcomeUnknown,
            ErrorCode::NetworkUnavailable,
        ] {
            assert!(!c.reessai_automatique(), "{c:?}");
        }
        assert!(ErrorCode::PlanChanged.replanifier());
        assert!(ErrorCode::PlanExpired.replanifier());
    }
}
