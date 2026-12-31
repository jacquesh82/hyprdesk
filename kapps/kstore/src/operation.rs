//! Cycle de vie des opérations (spécification §8.1 à §8.3) : demande, plan,
//! consentement, machine à états, événements et annulation coopérative.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::Sender;

use serde::{Deserialize, Serialize};

use crate::erreur::BackendError;
use crate::langue::t;
use crate::modele::{BackendId, PackageRef, Scope};

// ---------------------------------------------------------------------------
// Demande et plan

/// Action demandée par l'utilisateur.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Install,
    Remove,
    /// Mise à jour de paquets choisis.
    Update,
    /// Mise à niveau complète du back-end (pacman : jamais de `-Sy` seul).
    FullUpgrade,
}

impl Action {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Install => "install",
            Self::Remove => "remove",
            Self::Update => "update",
            Self::FullUpgrade => "full_upgrade",
        }
    }
}

/// Demande d'opération, avant tout plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OperationRequest {
    pub backend: BackendId,
    pub action: Action,
    pub cibles: Vec<PackageRef>,
    pub scope: Scope,
}

/// Nature d'un changement prévu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeKind {
    Install,
    Remove,
    Upgrade,
    Downgrade,
    Reinstall,
}

/// Pourquoi un paquet est touché.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Motif {
    /// Demandé par l'utilisateur.
    Explicite,
    /// Tiré par le solveur du back-end.
    Dependance,
}

/// Changement prévu, tel que le back-end l'a résolu (le plan décrit les
/// effets observés ; il n'invente aucune solution).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannedChange {
    pub package: PackageRef,
    pub kind: ChangeKind,
    pub motif: Motif,
    pub from: Option<String>,
    pub to: Option<String>,
}

/// Plan d'une transaction.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransactionPlan {
    pub id: String,
    pub request: OperationRequest,
    pub changes: Vec<PlannedChange>,
    pub download_size: Option<u64>,
    /// Variation de l'espace occupé (négative pour une suppression).
    pub installed_delta: Option<i64>,
    pub warnings: Vec<String>,
    /// Empreinte de fraîcheur : change dès que le plan résolu change.
    pub fingerprint: u64,
    pub created_at: u64,
}

impl TransactionPlan {
    /// Plan d'une demande : l'empreinte est calculée ici, sur une forme
    /// canonique (ordre des changements indifférent).
    pub fn nouveau(request: OperationRequest, changes: Vec<PlannedChange>) -> Self {
        let fingerprint = empreinte(&request, &changes);
        Self {
            id: nouvel_id("plan"),
            request,
            changes,
            download_size: None,
            installed_delta: None,
            warnings: Vec::new(),
            fingerprint,
            created_at: crate::maintenant(),
        }
    }
}

/// Empreinte d'un plan : action, périmètre, cibles et changements résolus,
/// triés. Deux résolutions identiques donnent la même empreinte.
pub fn empreinte(request: &OperationRequest, changes: &[PlannedChange]) -> u64 {
    let mut cibles: Vec<String> = request.cibles.iter().map(PackageRef::cle).collect();
    cibles.sort();
    let mut lignes: Vec<String> = changes
        .iter()
        .map(|c| {
            format!(
                "{}>{:?}>{:?}>{}>{}",
                c.package.cle(),
                c.kind,
                c.motif,
                c.from.as_deref().unwrap_or(""),
                c.to.as_deref().unwrap_or("")
            )
        })
        .collect();
    lignes.sort();
    let canon = format!(
        "{}\n{}\n{}\n{}\n{}",
        request.backend.as_str(),
        request.action.as_str(),
        request.scope.as_str(),
        cibles.join("\n"),
        lignes.join("\n")
    );
    crate::fnv1a(canon.as_bytes())
}

/// Durée de validité par défaut d'un consentement.
pub const VALIDITE_PAR_DEFAUT: u64 = 15 * 60;

/// Consentement local à un plan : lié à une action, des cibles, un
/// périmètre, une empreinte et une durée de validité.
///
/// Ce n'est **pas** une autorisation : le helper privilégié ne le prend
/// jamais pour une preuve suffisante, l'autorisation reste celle de polkit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovedPlan {
    pub plan: TransactionPlan,
    pub approved_at: u64,
    pub valid_for: u64,
}

impl ApprovedPlan {
    pub fn approuver(plan: TransactionPlan, maintenant: u64, valid_for: u64) -> Self {
        Self {
            plan,
            approved_at: maintenant,
            valid_for,
        }
    }

    pub fn expire(&self, maintenant: u64) -> bool {
        maintenant >= self.approved_at.saturating_add(self.valid_for)
    }

    /// Revalidation avant mutation : le plan recalculé par le back-end doit
    /// porter la même demande et la même empreinte, dans le délai.
    pub fn revalider(&self, frais: &TransactionPlan, maintenant: u64) -> Result<(), BackendError> {
        if self.expire(maintenant) {
            return Err(BackendError::PlanExpired);
        }
        if frais.request != self.plan.request || frais.fingerprint != self.plan.fingerprint {
            return Err(BackendError::PlanChanged);
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Machine à états

/// États d'une opération (§8.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OperationState {
    Requested,
    Planning,
    AwaitingConfirmation,
    Authorizing,
    Queued,
    Revalidating,
    Running,
    Verifying,
    Succeeded,
    /// Opération parente dont une partie des enfants a réussi.
    PartiallySucceeded,
    Cancelled,
    Failed,
    RecoveryRequired,
    /// Communication perdue pendant une mutation : à réconcilier avec
    /// l'état réel du back-end avant toute opération conflictuelle.
    OutcomeUnknown,
}

impl OperationState {
    pub const TOUS: [Self; 14] = [
        Self::Requested,
        Self::Planning,
        Self::AwaitingConfirmation,
        Self::Authorizing,
        Self::Queued,
        Self::Revalidating,
        Self::Running,
        Self::Verifying,
        Self::Succeeded,
        Self::PartiallySucceeded,
        Self::Cancelled,
        Self::Failed,
        Self::RecoveryRequired,
        Self::OutcomeUnknown,
    ];

    /// Plus aucune transition possible.
    pub fn terminal(self) -> bool {
        matches!(
            self,
            Self::Succeeded
                | Self::PartiallySucceeded
                | Self::Cancelled
                | Self::Failed
                | Self::RecoveryRequired
        )
    }

    /// Une mutation du système peut être en cours ou son effet est
    /// incertain : aucune autre opération conflictuelle ne démarre.
    pub fn bloquant(self) -> bool {
        matches!(
            self,
            Self::Revalidating | Self::Running | Self::Verifying | Self::OutcomeUnknown
        )
    }

    /// Transition permise par `Operation::transition`. `Running → Cancelled`
    /// n'y figure pas : il passe par `Operation::annulation_sure`.
    pub fn vers_permis(self, vers: Self) -> bool {
        use OperationState::*;
        matches!(
            (self, vers),
            (Requested, Planning)
                | (Planning, AwaitingConfirmation)
                | (Planning, Failed)
                | (AwaitingConfirmation, Cancelled)
                | (AwaitingConfirmation, Authorizing)
                | (Authorizing, Queued)
                | (Authorizing, Failed)
                | (Authorizing, Cancelled)
                | (Queued, Revalidating)
                | (Queued, Cancelled)
                | (Revalidating, AwaitingConfirmation)
                | (Revalidating, Running)
                | (Revalidating, Failed)
                | (Running, Verifying)
                | (Running, RecoveryRequired)
                | (Running, Failed)
                | (Running, OutcomeUnknown)
                | (Verifying, Succeeded)
                | (Verifying, RecoveryRequired)
                | (Verifying, Failed)
                | (Verifying, OutcomeUnknown)
                // Réconciliation : l'état relu chez le back-end tranche.
                | (OutcomeUnknown, Succeeded)
                | (OutcomeUnknown, Failed)
                | (OutcomeUnknown, RecoveryRequired)
        )
    }

    pub fn nom(self) -> &'static str {
        t(match self {
            Self::Requested => "Demandée",
            Self::Planning => "Préparation du plan",
            Self::AwaitingConfirmation => "En attente de confirmation",
            Self::Authorizing => "Autorisation",
            Self::Queued => "En file d'attente",
            Self::Revalidating => "Revérification",
            Self::Running => "En cours",
            Self::Verifying => "Vérification",
            Self::Succeeded => "Réussie",
            Self::PartiallySucceeded => "Réussie en partie",
            Self::Cancelled => "Annulée",
            Self::Failed => "Échouée",
            Self::RecoveryRequired => "Réparation nécessaire",
            Self::OutcomeUnknown => "Résultat inconnu",
        })
    }
}

impl std::fmt::Display for OperationState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.nom())
    }
}

/// Passage d'un état à un autre, daté.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Passage {
    pub state: OperationState,
    pub at: u64,
}

/// Une opération : un plan, son parcours d'états, son issue.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Operation {
    pub id: String,
    /// Identifiant de corrélation (journaux, événements, historique).
    pub correlation: String,
    /// Opération parente (« tout mettre à jour » : un enfant par back-end).
    pub parent: Option<String>,
    pub request: OperationRequest,
    pub plan: Option<TransactionPlan>,
    pub state: OperationState,
    pub history: Vec<Passage>,
    pub error: Option<BackendError>,
}

impl Operation {
    pub fn nouvelle(request: OperationRequest) -> Self {
        let id = nouvel_id("op");
        Self {
            correlation: id.clone(),
            id,
            parent: None,
            request,
            plan: None,
            state: OperationState::Requested,
            history: vec![Passage {
                state: OperationState::Requested,
                at: crate::maintenant(),
            }],
            error: None,
        }
    }

    /// Enfant d'une opération parente : même corrélation.
    pub fn enfant(parent: &Operation, request: OperationRequest) -> Self {
        let mut o = Self::nouvelle(request);
        o.parent = Some(parent.id.clone());
        o.correlation = parent.correlation.clone();
        o
    }

    /// Applique une transition permise, refuse les autres.
    pub fn transition(&mut self, vers: OperationState) -> Result<(), BackendError> {
        if !self.state.vers_permis(vers) {
            return Err(BackendError::InvalidTransition {
                de: self.state,
                vers,
            });
        }
        self.passer(vers);
        Ok(())
    }

    /// `Running → Cancelled`, seulement quand le back-end a confirmé que
    /// l'annulation à ce moment est sûre (rien n'a encore été modifié, ou
    /// le gestionnaire a annulé lui-même proprement).
    pub fn annulation_sure(&mut self, confirmee_par_le_backend: bool) -> Result<(), BackendError> {
        if self.state != OperationState::Running || !confirmee_par_le_backend {
            return Err(BackendError::InvalidTransition {
                de: self.state,
                vers: OperationState::Cancelled,
            });
        }
        self.passer(OperationState::Cancelled);
        Ok(())
    }

    /// Échec avec son erreur structurée, depuis un état qui le permet.
    pub fn echouer(&mut self, erreur: BackendError) -> Result<(), BackendError> {
        let vers = match erreur.code() {
            crate::ErrorCode::RecoveryRequired => OperationState::RecoveryRequired,
            crate::ErrorCode::OutcomeUnknown => OperationState::OutcomeUnknown,
            crate::ErrorCode::Cancelled if self.state != OperationState::Running => {
                OperationState::Cancelled
            }
            _ => OperationState::Failed,
        };
        self.transition(vers)?;
        self.error = Some(erreur);
        Ok(())
    }

    fn passer(&mut self, vers: OperationState) {
        self.state = vers;
        self.history.push(Passage {
            state: vers,
            at: crate::maintenant(),
        });
    }
}

/// État d'une opération parente d'après ses enfants. Tant qu'un enfant est
/// actif, le parent est `Running` ; un résultat inconnu ou une réparation
/// l'emporte sur la réussite partielle.
pub fn etat_parent(enfants: &[OperationState]) -> OperationState {
    use OperationState::*;
    if enfants.is_empty() {
        return Succeeded;
    }
    if enfants
        .iter()
        .any(|e| !e.terminal() && *e != OutcomeUnknown)
    {
        return Running;
    }
    if enfants.contains(&OutcomeUnknown) {
        return OutcomeUnknown;
    }
    if enfants.contains(&RecoveryRequired) {
        return RecoveryRequired;
    }
    let reussis = enfants.iter().filter(|e| **e == Succeeded).count();
    let partiels = enfants.contains(&PartiallySucceeded);
    if reussis == enfants.len() {
        Succeeded
    } else if reussis > 0 || partiels {
        PartiallySucceeded
    } else if enfants.iter().all(|e| *e == Cancelled) {
        Cancelled
    } else {
        Failed
    }
}

// ---------------------------------------------------------------------------
// Événements et contexte

/// Phase d'exécution annoncée par le back-end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Resolving,
    Downloading,
    CheckingIntegrity,
    Installing,
    Removing,
    Configuring,
    Finalizing,
}

impl Phase {
    pub fn nom(self) -> &'static str {
        t(match self {
            Self::Resolving => "Résolution",
            Self::Downloading => "Téléchargement",
            Self::CheckingIntegrity => "Contrôle d'intégrité",
            Self::Installing => "Installation",
            Self::Removing => "Suppression",
            Self::Configuring => "Configuration",
            Self::Finalizing => "Finalisation",
        })
    }
}

/// Événements typés (§8.3).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum OperationEvent {
    PhaseChanged {
        phase: Phase,
    },
    /// `fraction` absente : progression indéterminée (le back-end ne donne
    /// pas de valeur fiable). Jamais 1.0 avant `Completed`.
    Progress {
        fraction: Option<f32>,
    },
    PackageChanged {
        package: PackageRef,
        kind: ChangeKind,
        version: Option<String>,
    },
    Warning {
        message: String,
    },
    AuthorizationRequired {
        action: Action,
    },
    UserInputRequired {
        question: String,
    },
    Completed {
        state: OperationState,
    },
}

/// Événement rattaché à son opération.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Evenement {
    pub correlation: String,
    pub at: u64,
    pub event: OperationEvent,
}

/// Demande d'annulation coopérative : le back-end la lit entre deux étapes
/// sûres ; personne n'envoie de signal au gestionnaire système.
#[derive(Debug, Clone, Default)]
pub struct Annulation(Arc<AtomicBool>);

impl Annulation {
    pub fn demander(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn demandee(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// Contexte passé au back-end pour une opération.
#[derive(Debug, Clone)]
pub struct OperationContext {
    pub correlation: String,
    pub annulation: Annulation,
    events: Option<Sender<Evenement>>,
    termine: Arc<AtomicBool>,
}

impl OperationContext {
    pub fn nouveau(correlation: impl Into<String>, events: Option<Sender<Evenement>>) -> Self {
        Self {
            correlation: correlation.into(),
            annulation: Annulation::default(),
            events,
            termine: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Contexte muet (essais, rafraîchissements sans suivi).
    pub fn muet() -> Self {
        Self::nouveau(nouvel_id("ctx"), None)
    }

    /// Émet un événement. Une progression est plafonnée sous 100 % tant
    /// que `Completed` n'est pas émis ; un récepteur fermé n'arrête rien.
    pub fn emettre(&self, mut event: OperationEvent) {
        match &mut event {
            OperationEvent::Progress { fraction: Some(f) } => {
                let plafond = if self.termine.load(Ordering::SeqCst) {
                    1.0
                } else {
                    0.99
                };
                *f = if f.is_finite() {
                    f.clamp(0.0, plafond)
                } else {
                    0.0
                };
            }
            OperationEvent::Completed { .. } => self.termine.store(true, Ordering::SeqCst),
            _ => {}
        }
        if let Some(tx) = &self.events {
            let _ = tx.send(Evenement {
                correlation: self.correlation.clone(),
                at: crate::maintenant(),
                event,
            });
        }
    }

    pub fn phase(&self, phase: Phase) {
        self.emettre(OperationEvent::PhaseChanged { phase });
    }

    pub fn progression(&self, fraction: Option<f32>) {
        self.emettre(OperationEvent::Progress { fraction });
    }

    /// `Err(Cancelled)` si l'annulation est demandée : à appeler aux points
    /// où s'arrêter ne laisse rien à moitié fait.
    pub fn point_d_arret(&self) -> Result<(), BackendError> {
        if self.annulation.demandee() {
            Err(BackendError::Cancelled)
        } else {
            Ok(())
        }
    }
}

/// Identifiant unique dans la machine : préfixe, secondes, pid, compteur.
pub fn nouvel_id(prefixe: &str) -> String {
    static COMPTEUR: AtomicU64 = AtomicU64::new(0);
    let n = COMPTEUR.fetch_add(1, Ordering::Relaxed);
    format!(
        "{prefixe}-{:x}-{:x}-{n:x}",
        crate::maintenant(),
        std::process::id()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modele::Scope;
    use OperationState::*;

    /// Transitions permises : exactement celles du diagramme de §8.1, plus
    /// les sorties de `OutcomeUnknown` par réconciliation.
    const PERMISES: &[(OperationState, OperationState)] = &[
        (Requested, Planning),
        (Planning, AwaitingConfirmation),
        (Planning, Failed),
        (AwaitingConfirmation, Cancelled),
        (AwaitingConfirmation, Authorizing),
        (Authorizing, Queued),
        (Authorizing, Failed),
        (Authorizing, Cancelled),
        (Queued, Revalidating),
        (Queued, Cancelled),
        (Revalidating, AwaitingConfirmation),
        (Revalidating, Running),
        (Revalidating, Failed),
        (Running, Verifying),
        (Running, RecoveryRequired),
        (Running, Failed),
        (Running, OutcomeUnknown),
        (Verifying, Succeeded),
        (Verifying, RecoveryRequired),
        (Verifying, Failed),
        (Verifying, OutcomeUnknown),
        (OutcomeUnknown, Succeeded),
        (OutcomeUnknown, Failed),
        (OutcomeUnknown, RecoveryRequired),
    ];

    fn requete() -> OperationRequest {
        OperationRequest {
            backend: BackendId::Fixture,
            action: Action::Install,
            cibles: vec![paquet("demo-player")],
            scope: Scope::System,
        }
    }

    fn paquet(id: &str) -> PackageRef {
        PackageRef {
            backend: BackendId::Fixture,
            source_id: "demo".into(),
            native_id: id.into(),
            arch: None,
            branch: None,
            scope: Scope::System,
        }
    }

    fn operation_en(etat: OperationState) -> Operation {
        let mut o = Operation::nouvelle(requete());
        o.state = etat;
        o
    }

    #[test]
    fn toutes_les_transitions_permises_et_interdites() {
        for de in OperationState::TOUS {
            for vers in OperationState::TOUS {
                let attendu = PERMISES.contains(&(de, vers));
                let mut o = operation_en(de);
                let r = o.transition(vers);
                assert_eq!(r.is_ok(), attendu, "{de:?} → {vers:?}");
                if attendu {
                    assert_eq!(o.state, vers);
                    assert_eq!(o.history.last().unwrap().state, vers);
                } else {
                    assert_eq!(o.state, de, "état inchangé après refus");
                    assert_eq!(r, Err(BackendError::InvalidTransition { de, vers }));
                }
            }
        }
    }

    #[test]
    fn les_etats_terminaux_n_ont_aucune_sortie() {
        for de in OperationState::TOUS.into_iter().filter(|e| e.terminal()) {
            for vers in OperationState::TOUS {
                assert!(!de.vers_permis(vers), "{de:?} → {vers:?}");
            }
        }
        // OutcomeUnknown n'est pas terminal : il attend la réconciliation.
        assert!(!OutcomeUnknown.terminal());
        assert!(OutcomeUnknown.bloquant());
        // PartiallySucceeded ne s'atteint que par etat_parent.
        for de in OperationState::TOUS {
            assert!(!de.vers_permis(PartiallySucceeded));
        }
    }

    #[test]
    fn annulation_en_cours_seulement_si_sure() {
        let mut o = operation_en(Running);
        assert!(o.transition(Cancelled).is_err());
        assert!(o.annulation_sure(false).is_err());
        assert_eq!(o.state, Running);
        o.annulation_sure(true).unwrap();
        assert_eq!(o.state, Cancelled);
        // Hors de Running, annulation_sure ne sert pas.
        let mut q = operation_en(Queued);
        assert!(q.annulation_sure(true).is_err());
        assert_eq!(q.state, Queued);
    }

    #[test]
    fn parcours_complet_et_replanification() {
        let mut o = Operation::nouvelle(requete());
        for e in [
            Planning,
            AwaitingConfirmation,
            Authorizing,
            Queued,
            Revalidating,
            // Plan modifié : retour à la confirmation.
            AwaitingConfirmation,
            Authorizing,
            Queued,
            Revalidating,
            Running,
            Verifying,
            Succeeded,
        ] {
            o.transition(e).unwrap();
        }
        assert_eq!(o.history.len(), 13);
        assert_eq!(o.history.first().unwrap().state, Requested);
    }

    #[test]
    fn echec_selon_le_code() {
        let mut o = operation_en(Running);
        o.echouer(BackendError::OutcomeUnknown).unwrap();
        assert_eq!(o.state, OutcomeUnknown);
        let mut o = operation_en(Running);
        o.echouer(BackendError::RecoveryRequired { actions: vec![] })
            .unwrap();
        assert_eq!(o.state, RecoveryRequired);
        let mut o = operation_en(Queued);
        o.echouer(BackendError::Cancelled).unwrap();
        assert_eq!(o.state, Cancelled);
        // En cours, une annulation remontée sans confirmation est un échec.
        let mut o = operation_en(Running);
        o.echouer(BackendError::Cancelled).unwrap();
        assert_eq!(o.state, Failed);
        let mut o = operation_en(Planning);
        o.echouer(BackendError::DependencyConflict {
            details: "x".into(),
        })
        .unwrap();
        assert_eq!(o.state, Failed);
        assert!(o.error.is_some());
        // Depuis un état terminal : refusé, erreur non écrasée.
        let mut o = operation_en(Succeeded);
        assert!(o.echouer(BackendError::NetworkUnavailable).is_err());
        assert!(o.error.is_none());
    }

    #[test]
    fn parent_d_apres_ses_enfants() {
        assert_eq!(etat_parent(&[Succeeded, Succeeded]), Succeeded);
        assert_eq!(etat_parent(&[Succeeded, Failed]), PartiallySucceeded);
        assert_eq!(etat_parent(&[Succeeded, Cancelled]), PartiallySucceeded);
        assert_eq!(etat_parent(&[Failed, Failed]), Failed);
        assert_eq!(etat_parent(&[Failed, Cancelled]), Failed);
        assert_eq!(etat_parent(&[Cancelled, Cancelled]), Cancelled);
        assert_eq!(etat_parent(&[Succeeded, Running]), Running);
        assert_eq!(etat_parent(&[Succeeded, OutcomeUnknown]), OutcomeUnknown);
        assert_eq!(
            etat_parent(&[Succeeded, RecoveryRequired]),
            RecoveryRequired
        );
        assert_eq!(
            etat_parent(&[PartiallySucceeded, Failed]),
            PartiallySucceeded
        );
        assert_eq!(etat_parent(&[]), Succeeded);
    }

    #[test]
    fn enfant_garde_la_correlation() {
        let p = Operation::nouvelle(requete());
        let e = Operation::enfant(&p, requete());
        assert_eq!(e.parent.as_deref(), Some(p.id.as_str()));
        assert_eq!(e.correlation, p.correlation);
        assert_ne!(e.id, p.id);
    }

    #[test]
    fn empreinte_stable_et_sensible() {
        let chg = |id: &str, to: &str| PlannedChange {
            package: paquet(id),
            kind: ChangeKind::Install,
            motif: Motif::Dependance,
            from: None,
            to: Some(to.into()),
        };
        let a = TransactionPlan::nouveau(requete(), vec![chg("a", "1"), chg("b", "2")]);
        let b = TransactionPlan::nouveau(requete(), vec![chg("b", "2"), chg("a", "1")]);
        assert_eq!(a.fingerprint, b.fingerprint, "ordre indifférent");
        assert_ne!(a.id, b.id);
        let c = TransactionPlan::nouveau(requete(), vec![chg("a", "1"), chg("b", "3")]);
        assert_ne!(a.fingerprint, c.fingerprint, "version résolue différente");
        let mut r = requete();
        r.scope = Scope::User;
        let d = TransactionPlan::nouveau(r, vec![chg("a", "1"), chg("b", "2")]);
        assert_ne!(a.fingerprint, d.fingerprint, "périmètre différent");
    }

    #[test]
    fn consentement_lie_et_limite() {
        let plan = TransactionPlan::nouveau(requete(), vec![]);
        let ok = ApprovedPlan::approuver(plan.clone(), 1000, 60);
        let frais = TransactionPlan::nouveau(requete(), vec![]);
        assert_eq!(ok.revalider(&frais, 1059), Ok(()));
        assert_eq!(ok.revalider(&frais, 1060), Err(BackendError::PlanExpired));
        let mut autre = requete();
        autre.action = Action::Remove;
        let change = TransactionPlan::nouveau(autre, vec![]);
        assert_eq!(ok.revalider(&change, 1001), Err(BackendError::PlanChanged));
    }

    #[test]
    fn progression_jamais_a_100_avant_la_fin() {
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx = OperationContext::nouveau("c1", Some(tx));
        ctx.progression(Some(1.0));
        ctx.progression(Some(f32::NAN));
        ctx.progression(None);
        ctx.emettre(OperationEvent::Completed { state: Succeeded });
        ctx.progression(Some(1.0));
        let recus: Vec<_> = rx.try_iter().map(|e| e.event).collect();
        assert_eq!(
            recus,
            vec![
                OperationEvent::Progress {
                    fraction: Some(0.99)
                },
                OperationEvent::Progress {
                    fraction: Some(0.0)
                },
                OperationEvent::Progress { fraction: None },
                OperationEvent::Completed { state: Succeeded },
                OperationEvent::Progress {
                    fraction: Some(1.0)
                },
            ]
        );
    }

    #[test]
    fn annulation_cooperative() {
        let ctx = OperationContext::muet();
        assert!(ctx.point_d_arret().is_ok());
        let copie = ctx.clone();
        copie.annulation.demander();
        assert_eq!(ctx.point_d_arret(), Err(BackendError::Cancelled));
        // Récepteur absent ou fermé : émettre ne panique pas.
        ctx.phase(Phase::Installing);
        let (tx, rx) = std::sync::mpsc::channel();
        drop(rx);
        OperationContext::nouveau("x", Some(tx)).phase(Phase::Finalizing);
    }

    #[test]
    fn noms_traduits() {
        for e in OperationState::TOUS {
            assert!(
                crate::langue::EN.iter().any(|(k, _)| *k == e.nom()),
                "{e:?}"
            );
        }
    }
}
