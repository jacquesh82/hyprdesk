//! Back-end de démonstration (« fixture ») : un petit catalogue en mémoire,
//! des opérations simulées, **aucune** lecture ni écriture du système.
//!
//! Réservé aux tests et à `--demo`. Il ne peut pas passer pour un vrai : son
//! identifiant est [`BackendId::Fixture`], son nom dit « Démonstration », sa
//! sonde renvoie `demo: true` et ses sources sont de type
//! [`TypeSource::Demonstration`].

use std::collections::BTreeMap;
use std::sync::Mutex;

use crate::backend::{
    Backend, BackendStatus, ObservedChange, RefreshReport, SearchQuery, TransactionResult,
};
use crate::capacites::{Capabilities, Capability};
use crate::erreur::BackendError;
use crate::modele::{
    AppMetadata, BackendId, Confinement, Disponibilite, EtatInstallation, InstalledInstance,
    Integrite, PackageCandidate, PackageDetails, PackageRef, PolitiqueConfiance, Scope, Source,
    TrustAssessment, TypeSource, UpdateCandidate,
};
use crate::operation::{
    Action, ApprovedPlan, ChangeKind, Motif, OperationContext, OperationEvent, OperationRequest,
    OperationState, Phase, PlannedChange, TransactionPlan,
};

/// Source unique de la démonstration.
pub const SOURCE: &str = "demo";

/// Entrée du catalogue de démonstration.
struct Entree {
    id: &'static str,
    nom: &'static str,
    resume: &'static str,
    version: &'static str,
    deps: &'static [&'static str],
    appstream: &'static str,
    categorie: &'static str,
}

const CATALOGUE: &[Entree] = &[
    Entree {
        id: "demo-player",
        nom: "Demo Player",
        resume: "Lecteur multimédia fictif",
        version: "2.1.0",
        deps: &["demo-codecs"],
        appstream: "org.example.DemoPlayer",
        categorie: "AudioVideo",
    },
    Entree {
        id: "demo-codecs",
        nom: "Demo Codecs",
        resume: "Bibliothèque fictive tirée par Demo Player",
        version: "1.4.2",
        deps: &[],
        appstream: "",
        categorie: "",
    },
    Entree {
        id: "demo-editor",
        nom: "Demo Editor",
        resume: "Éditeur de texte fictif",
        version: "0.9.3",
        deps: &[],
        appstream: "org.example.DemoEditor",
        categorie: "Development",
    },
    Entree {
        id: "demo-paint",
        nom: "Demo Paint",
        resume: "Logiciel de dessin fictif",
        version: "3.0.0",
        deps: &[],
        appstream: "org.example.DemoPaint",
        categorie: "Graphics",
    },
];

/// Panne simulée, pour exercer les chemins d'erreur.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Panne {
    /// Le gestionnaire « est occupé » à l'exécution.
    Occupe,
    /// L'exécution perd le contact après la première modification.
    ContactPerdu,
    /// Le plan change entre la validation et l'exécution.
    PlanChangeant,
}

#[derive(Debug, Default)]
struct Etat {
    /// Paquets installés : identifiant natif → (version, dépendance ?).
    installes: BTreeMap<String, (String, bool)>,
    /// Versions disponibles modifiées (mises à jour simulées).
    disponibles: BTreeMap<String, String>,
    panne: Option<Panne>,
}

pub struct FixtureBackend {
    etat: Mutex<Etat>,
}

impl Default for FixtureBackend {
    fn default() -> Self {
        Self::nouveau()
    }
}

impl FixtureBackend {
    /// Démonstration avec Demo Editor installé en version ancienne (une
    /// mise à jour à proposer).
    pub fn nouveau() -> Self {
        let mut etat = Etat::default();
        etat.installes
            .insert("demo-editor".into(), ("0.9.1".into(), false));
        Self {
            etat: Mutex::new(etat),
        }
    }

    pub fn avec_panne(self, panne: Panne) -> Self {
        self.etat().panne = Some(panne);
        self
    }

    fn etat(&self) -> std::sync::MutexGuard<'_, Etat> {
        // Un essai qui a paniqué ne doit pas empoisonner les suivants.
        self.etat.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn reference(native_id: &str) -> PackageRef {
        PackageRef {
            backend: BackendId::Fixture,
            source_id: SOURCE.into(),
            native_id: native_id.into(),
            arch: None,
            branch: None,
            scope: Scope::System,
        }
    }

    fn entree(native_id: &str) -> Option<&'static Entree> {
        CATALOGUE.iter().find(|e| e.id == native_id)
    }

    fn version_disponible(etat: &Etat, native_id: &str) -> Option<String> {
        etat.disponibles
            .get(native_id)
            .cloned()
            .or_else(|| Self::entree(native_id).map(|e| e.version.to_string()))
    }

    fn candidat(etat: &Etat, e: &Entree) -> PackageCandidate {
        let Entree {
            id,
            nom,
            resume,
            categorie,
            ..
        } = *e;
        let metadata = AppMetadata {
            name: nom.into(),
            summary: resume.into(),
            categories: if categorie.is_empty() {
                vec![]
            } else {
                vec![categorie.into()]
            },
            locale: Some("fr".into()),
            origin: BackendId::Fixture.as_str().into(),
            ..AppMetadata::default()
        };
        PackageCandidate {
            package: Self::reference(id),
            version: Self::version_disponible(etat, id).unwrap_or_default(),
            metadata,
            download_size: Some(1 << 20),
            installed_size: Some(4 << 20),
            disponibilite: Disponibilite::Disponible,
            trust: TrustAssessment {
                origin: BackendId::Fixture.nom().into(),
                integrite: Integrite::Aucune,
                source_trust: PolitiqueConfiance::NonApprouvee,
                confinement: Confinement::Inconnu,
                inconnues: vec![
                    crate::langue::t("démonstration : données fictives, aucune opération réelle")
                        .into(),
                ],
            },
        }
    }

    /// Changements résolus pour une demande, d'après l'état courant.
    fn resoudre(etat: &Etat, req: &OperationRequest) -> Result<Vec<PlannedChange>, BackendError> {
        let mut changes = Vec::new();
        let mut ajouter = |id: &str, motif: Motif| -> Result<(), BackendError> {
            let Some(e) = Self::entree(id) else {
                return Err(BackendError::NotFound { cible: id.into() });
            };
            let dispo = Self::version_disponible(etat, id);
            let deja = etat.installes.get(id).map(|(v, _)| v.clone());
            let change = match req.action {
                Action::Install if deja.is_some() => None,
                Action::Install => Some((ChangeKind::Install, None, dispo)),
                Action::Remove => match deja {
                    Some(v) => Some((ChangeKind::Remove, Some(v), None)),
                    None => return Err(BackendError::NotFound { cible: id.into() }),
                },
                Action::Update | Action::FullUpgrade => match deja {
                    Some(v) if Some(&v) != dispo.as_ref() => {
                        Some((ChangeKind::Upgrade, Some(v), dispo))
                    }
                    _ => None,
                },
            };
            if let Some((kind, from, to)) = change
                && !changes
                    .iter()
                    .any(|c: &PlannedChange| c.package.native_id == id)
            {
                changes.push(PlannedChange {
                    package: Self::reference(id),
                    kind,
                    motif,
                    from,
                    to,
                });
                if req.action == Action::Install {
                    for dep in e.deps {
                        if !etat.installes.contains_key(*dep) {
                            changes.push(PlannedChange {
                                package: Self::reference(dep),
                                kind: ChangeKind::Install,
                                motif: Motif::Dependance,
                                from: None,
                                to: Self::version_disponible(etat, dep),
                            });
                        }
                    }
                }
            }
            Ok(())
        };
        if req.action == Action::FullUpgrade {
            let ids: Vec<String> = etat.installes.keys().cloned().collect();
            for id in ids {
                ajouter(&id, Motif::Explicite)?;
            }
        } else {
            if req.cibles.is_empty() {
                return Err(BackendError::autre("demande sans cible"));
            }
            for c in &req.cibles {
                if c.backend != BackendId::Fixture {
                    return Err(BackendError::NotFound {
                        cible: c.native_id.clone(),
                    });
                }
                ajouter(&c.native_id, Motif::Explicite)?;
            }
        }
        Ok(changes)
    }

    /// Simule l'arrivée d'une nouvelle version (essais de mises à jour).
    pub fn publier(&self, native_id: &str, version: &str) {
        self.etat()
            .disponibles
            .insert(native_id.into(), version.into());
    }
}

impl Backend for FixtureBackend {
    fn id(&self) -> BackendId {
        BackendId::Fixture
    }

    fn probe(&self) -> Result<BackendStatus, BackendError> {
        Ok(BackendStatus {
            available: true,
            version: Some(crate::VERSION.into()),
            detail: Some(
                crate::langue::t("démonstration : données fictives, aucune opération réelle")
                    .into(),
            ),
            demo: true,
        })
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities::de(&[
            Capability::Search,
            Capability::Inventory,
            Capability::Updates,
            Capability::Refresh,
            Capability::Plan,
            Capability::Install,
            Capability::Remove,
            Capability::FullUpgrade,
            Capability::Cancel,
            Capability::Repositories,
            Capability::SystemScope,
        ])
    }

    fn sources(&self) -> Result<Vec<Source>, BackendError> {
        Ok(vec![Source {
            id: SOURCE.into(),
            backend: BackendId::Fixture,
            kind: TypeSource::Demonstration,
            name: BackendId::Fixture.nom().into(),
            uri: None,
            enabled: true,
            trust: PolitiqueConfiance::NonApprouvee,
            synchronise: None,
        }])
    }

    fn refresh(&self, ctx: &OperationContext) -> Result<RefreshReport, BackendError> {
        ctx.phase(Phase::Downloading);
        ctx.progression(None);
        Ok(RefreshReport {
            sources_refreshed: 1,
            warnings: vec![],
        })
    }

    fn search(&self, query: &SearchQuery) -> Result<Vec<PackageCandidate>, BackendError> {
        let etat = self.etat();
        let q = query.text.to_lowercase();
        let mut out: Vec<PackageCandidate> = CATALOGUE
            .iter()
            .filter(|e| {
                q.is_empty()
                    || e.id.contains(&q)
                    || e.nom.to_lowercase().contains(&q)
                    || e.resume.to_lowercase().contains(&q)
            })
            .map(|e| Self::candidat(&etat, e))
            .collect();
        if let Some(n) = query.limit {
            out.truncate(n);
        }
        Ok(out)
    }

    fn details(&self, target: &PackageRef) -> Result<PackageDetails, BackendError> {
        let etat = self.etat();
        let e = Self::entree(&target.native_id).ok_or_else(|| BackendError::NotFound {
            cible: target.native_id.clone(),
        })?;
        Ok(PackageDetails {
            candidate: Self::candidat(&etat, e),
            dependencies: e.deps.iter().map(|d| d.to_string()).collect(),
            appstream_ids: if e.appstream.is_empty() {
                vec![]
            } else {
                vec![e.appstream.into()]
            },
            conflicts: Vec::new(),
            files: None,
        })
    }

    fn installed(&self) -> Result<Vec<InstalledInstance>, BackendError> {
        Ok(self
            .etat()
            .installes
            .iter()
            .map(|(id, (v, dep))| InstalledInstance {
                package: Self::reference(id),
                version: v.clone(),
                installation: None,
                etat: if *dep {
                    EtatInstallation::Dependance
                } else {
                    EtatInstallation::Installe
                },
                launcher: None,
            })
            .collect())
    }

    fn updates(&self) -> Result<Vec<UpdateCandidate>, BackendError> {
        let etat = self.etat();
        Ok(etat
            .installes
            .iter()
            .filter_map(|(id, (v, _))| {
                let to = Self::version_disponible(&etat, id)?;
                (to != *v).then(|| UpdateCandidate {
                    package: Self::reference(id),
                    from: v.clone(),
                    to,
                    download_size: Some(1 << 20),
                })
            })
            .collect())
    }

    fn plan(&self, request: &OperationRequest) -> Result<TransactionPlan, BackendError> {
        if request.backend != BackendId::Fixture {
            return Err(BackendError::autre("demande adressée à un autre back-end"));
        }
        if request.scope != Scope::System {
            return Err(BackendError::UnsupportedCapability {
                capacite: Capability::UserScope,
            });
        }
        let etat = self.etat();
        let changes = Self::resoudre(&etat, request)?;
        let mut plan = TransactionPlan::nouveau(request.clone(), changes);
        let n = plan.changes.len() as u64;
        plan.download_size = Some(n << 20);
        plan.installed_delta = Some(
            plan.changes
                .iter()
                .map(|c| match c.kind {
                    ChangeKind::Remove => -(4 << 20),
                    ChangeKind::Install => 4 << 20,
                    _ => 0,
                })
                .sum(),
        );
        plan.warnings.push(
            crate::langue::t("démonstration : données fictives, aucune opération réelle").into(),
        );
        Ok(plan)
    }

    fn execute(
        &self,
        approuve: &ApprovedPlan,
        ctx: &OperationContext,
    ) -> Result<TransactionResult, BackendError> {
        // Revalidation sous le contrôle du back-end, avant toute mutation.
        let panne = self.etat().panne.clone();
        if panne == Some(Panne::PlanChangeant) {
            self.publier("demo-codecs", "9.9.9");
        }
        let frais = self.plan(&approuve.plan.request)?;
        approuve.revalider(&frais, crate::maintenant())?;
        if panne == Some(Panne::Occupe) {
            return Err(BackendError::Busy {
                detenteur: Some("fixture".into()),
            });
        }

        ctx.phase(Phase::Downloading);
        ctx.progression(Some(0.1));
        // Rien n'est encore modifié : s'arrêter ici est sûr.
        ctx.point_d_arret()?;

        let total = approuve.plan.changes.len().max(1) as f32;
        let mut observed = Vec::new();
        for (i, c) in approuve.plan.changes.iter().enumerate() {
            ctx.phase(match c.kind {
                ChangeKind::Remove => Phase::Removing,
                _ => Phase::Installing,
            });
            {
                let mut etat = self.etat();
                match c.kind {
                    ChangeKind::Remove => {
                        etat.installes.remove(&c.package.native_id);
                    }
                    _ => {
                        let dep = c.motif == Motif::Dependance;
                        etat.installes.insert(
                            c.package.native_id.clone(),
                            (c.to.clone().unwrap_or_default(), dep),
                        );
                    }
                }
            }
            ctx.emettre(OperationEvent::PackageChanged {
                package: c.package.clone(),
                kind: c.kind,
                version: c.to.clone(),
            });
            if panne == Some(Panne::ContactPerdu) {
                return Err(BackendError::OutcomeUnknown);
            }
            ctx.progression(Some(0.1 + 0.8 * (i + 1) as f32 / total));
        }

        // Vérification : l'inventaire relu doit refléter le plan.
        ctx.phase(Phase::Finalizing);
        let installes = self.installed()?;
        let mut divergences = Vec::new();
        for c in &approuve.plan.changes {
            let present = installes
                .iter()
                .find(|i| i.package.native_id == c.package.native_id);
            let ok = match c.kind {
                ChangeKind::Remove => present.is_none(),
                _ => present.is_some_and(|i| Some(&i.version) == c.to.as_ref()),
            };
            if ok {
                observed.push(ObservedChange {
                    package: c.package.clone(),
                    kind: c.kind,
                    version: c.to.clone(),
                });
            } else {
                divergences.push(c.package.native_id.clone());
            }
        }
        ctx.emettre(OperationEvent::Completed {
            state: if divergences.is_empty() {
                OperationState::Succeeded
            } else {
                OperationState::RecoveryRequired
            },
        });
        Ok(TransactionResult {
            plan_id: approuve.plan.id.clone(),
            observed,
            divergences,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::operation::{Evenement, VALIDITE_PAR_DEFAUT};

    fn demande(action: Action, ids: &[&str]) -> OperationRequest {
        OperationRequest {
            backend: BackendId::Fixture,
            action,
            cibles: ids.iter().map(|i| FixtureBackend::reference(i)).collect(),
            scope: Scope::System,
        }
    }

    fn approuver(b: &FixtureBackend, r: &OperationRequest) -> ApprovedPlan {
        ApprovedPlan::approuver(b.plan(r).unwrap(), crate::maintenant(), VALIDITE_PAR_DEFAUT)
    }

    #[test]
    fn ne_peut_pas_passer_pour_un_vrai() {
        let b = FixtureBackend::nouveau();
        let s = b.probe().unwrap();
        assert!(s.demo);
        assert!(b.id().est_demo());
        assert!(b.id().nom().contains("Démonstration"));
        let src = b.sources().unwrap();
        assert_eq!(src[0].kind, TypeSource::Demonstration);
        let c = &b.search(&SearchQuery::texte("player")).unwrap()[0];
        assert_eq!(c.trust.source_trust, PolitiqueConfiance::NonApprouvee);
        assert!(!c.trust.inconnues.is_empty());
        let p = b.plan(&demande(Action::Install, &["demo-paint"])).unwrap();
        assert!(p.warnings.iter().any(|w| w.contains("fictives")));
    }

    #[test]
    fn recherche_et_details() {
        let b = FixtureBackend::nouveau();
        assert_eq!(
            b.search(&SearchQuery::texte("")).unwrap().len(),
            CATALOGUE.len()
        );
        assert_eq!(b.search(&SearchQuery::texte("ÉDITEUR")).unwrap().len(), 1);
        let d = b
            .details(&FixtureBackend::reference("demo-player"))
            .unwrap();
        assert_eq!(d.dependencies, vec!["demo-codecs"]);
        assert_eq!(d.appstream_ids, vec!["org.example.DemoPlayer"]);
        assert_eq!(
            b.details(&FixtureBackend::reference("inconnu"))
                .unwrap_err()
                .code(),
            crate::ErrorCode::NotFound
        );
    }

    #[test]
    fn installation_avec_dependance_puis_suppression() {
        let b = FixtureBackend::nouveau();
        let (tx, rx) = std::sync::mpsc::channel::<Evenement>();
        let ctx = OperationContext::nouveau("t1", Some(tx));
        let r = demande(Action::Install, &["demo-player"]);
        let ap = approuver(&b, &r);
        assert_eq!(ap.plan.changes.len(), 2, "dépendance tirée");
        let res = b.execute(&ap, &ctx).unwrap();
        assert!(res.divergences.is_empty());
        assert_eq!(res.observed.len(), 2);
        let inst = b.installed().unwrap();
        assert!(inst.iter().any(
            |i| i.package.native_id == "demo-codecs" && i.etat == EtatInstallation::Dependance
        ));
        let evts: Vec<_> = rx.try_iter().map(|e| e.event).collect();
        assert_eq!(
            evts.last(),
            Some(&OperationEvent::Completed {
                state: OperationState::Succeeded
            })
        );
        // Jamais 100 % avant la fin.
        assert!(evts.iter().all(|e| !matches!(
            e,
            OperationEvent::Progress { fraction: Some(f) } if *f >= 1.0
        )));
        // Déjà installé : plan vide.
        assert!(b.plan(&r).unwrap().changes.is_empty());
        let ap = approuver(&b, &demande(Action::Remove, &["demo-player"]));
        b.execute(&ap, &OperationContext::muet()).unwrap();
        assert!(
            !b.installed()
                .unwrap()
                .iter()
                .any(|i| i.package.native_id == "demo-player")
        );
    }

    #[test]
    fn mises_a_jour_et_mise_a_niveau_complete() {
        let b = FixtureBackend::nouveau();
        let u = b.updates().unwrap();
        assert_eq!(u.len(), 1);
        assert_eq!((u[0].from.as_str(), u[0].to.as_str()), ("0.9.1", "0.9.3"));
        let r = OperationRequest {
            cibles: vec![],
            ..demande(Action::FullUpgrade, &[])
        };
        let ap = approuver(&b, &r);
        assert_eq!(ap.plan.changes[0].kind, ChangeKind::Upgrade);
        b.execute(&ap, &OperationContext::muet()).unwrap();
        assert!(b.updates().unwrap().is_empty());
    }

    #[test]
    fn plan_change_avant_execution() {
        let b = FixtureBackend::nouveau().avec_panne(Panne::PlanChangeant);
        let ap = approuver(&b, &demande(Action::Install, &["demo-player"]));
        assert_eq!(
            b.execute(&ap, &OperationContext::muet()),
            Err(BackendError::PlanChanged)
        );
        assert!(
            !b.installed()
                .unwrap()
                .iter()
                .any(|i| i.package.native_id == "demo-player")
        );
    }

    #[test]
    fn plan_expire() {
        let b = FixtureBackend::nouveau();
        let r = demande(Action::Install, &["demo-paint"]);
        let ap = ApprovedPlan::approuver(b.plan(&r).unwrap(), 0, 1);
        assert_eq!(
            b.execute(&ap, &OperationContext::muet()),
            Err(BackendError::PlanExpired)
        );
    }

    #[test]
    fn occupe_et_contact_perdu() {
        let b = FixtureBackend::nouveau().avec_panne(Panne::Occupe);
        let ap = approuver(&b, &demande(Action::Install, &["demo-paint"]));
        assert_eq!(
            b.execute(&ap, &OperationContext::muet())
                .unwrap_err()
                .code(),
            crate::ErrorCode::Busy
        );
        let b = FixtureBackend::nouveau().avec_panne(Panne::ContactPerdu);
        let ap = approuver(&b, &demande(Action::Install, &["demo-paint"]));
        assert_eq!(
            b.execute(&ap, &OperationContext::muet()),
            Err(BackendError::OutcomeUnknown)
        );
    }

    #[test]
    fn annulation_avant_toute_modification() {
        let b = FixtureBackend::nouveau();
        let ap = approuver(&b, &demande(Action::Install, &["demo-paint"]));
        let ctx = OperationContext::muet();
        ctx.annulation.demander();
        assert_eq!(b.execute(&ap, &ctx), Err(BackendError::Cancelled));
        assert!(
            !b.installed()
                .unwrap()
                .iter()
                .any(|i| i.package.native_id == "demo-paint")
        );
    }

    #[test]
    fn perimetre_utilisateur_non_pris_en_charge() {
        let b = FixtureBackend::nouveau();
        let mut r = demande(Action::Install, &["demo-paint"]);
        r.scope = Scope::User;
        assert_eq!(
            b.plan(&r).unwrap_err().code(),
            crate::ErrorCode::UnsupportedCapability
        );
        assert!(!b.capabilities().a(Capability::UserScope));
    }

    /// Parcours complet piloté par la machine à états, comme le fera le
    /// centre des opérations.
    #[test]
    fn parcours_d_une_operation() {
        use crate::operation::Operation;
        use OperationState::*;
        let b = FixtureBackend::nouveau();
        let mut op = Operation::nouvelle(demande(Action::Install, &["demo-paint"]));
        op.transition(Planning).unwrap();
        let plan = b.plan(&op.request).unwrap();
        op.plan = Some(plan.clone());
        op.transition(AwaitingConfirmation).unwrap();
        op.transition(Authorizing).unwrap();
        op.transition(Queued).unwrap();
        op.transition(Revalidating).unwrap();
        let ap = ApprovedPlan::approuver(plan, crate::maintenant(), VALIDITE_PAR_DEFAUT);
        op.transition(Running).unwrap();
        let ctx = OperationContext::nouveau(op.correlation.clone(), None);
        let res = b.execute(&ap, &ctx).unwrap();
        op.transition(Verifying).unwrap();
        op.transition(if res.divergences.is_empty() {
            Succeeded
        } else {
            RecoveryRequired
        })
        .unwrap();
        assert_eq!(op.state, Succeeded);
    }
}
