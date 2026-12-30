//! Contrat de décision : la frontière entre Cortex et ses applications.
//!
//! Une décision est toujours structurée : un contexte, une question, une
//! liste fermée de choix possibles. Le moteur évalue, classe, justifie —
//! et peut s'abstenir. L'application hôte vérifie les permissions et
//! exécute : le moteur recommande, il n'agit jamais seul.
//!
//! Un score algorithmique n'est jamais présenté comme une probabilité sans
//! calibration : [`GenreScore`] distingue classement, heuristique et
//! probabilité calibrée.

use crate::budget::BudgetLatence;
use crate::ids::{IdProfil, IdRequete};
use crate::valeur::Traits;
use serde::{Deserialize, Serialize};
use std::time::Instant;

/// Genre de décision demandée. Noms de fil au fil de la spécification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GenreDecision {
    /// Proposer la (ou les) meilleure(s) action(s) parmi les choix.
    #[serde(rename = "suggest_action")]
    SuggestionAction,
    /// Classer tous les choix.
    #[serde(rename = "ranking")]
    Classement,
    /// Attribuer les choix à des catégories (classification par prototypes).
    #[serde(rename = "classification")]
    Classification,
}

/// Un choix possible, fourni par l'application : Cortex ne propose jamais
/// d'action hors de cette liste fermée.
///
/// Sur le fil, un choix simple est une chaîne brute (`"group_tabs"`) ;
/// un choix détaillé (étiquette, sensibilité, caractéristiques) est un
/// objet. Les deux formes se lisent et se réécrivent l'une vers l'autre.
#[derive(Debug, Clone, PartialEq)]
pub struct Choix {
    /// Identifiant stable de l'action (`group_tabs`, `create_workspace`…).
    pub id: String,
    /// Étiquette éventuelle, affichable telle quelle.
    pub etiquette: Option<String>,
    /// Action sensible : jamais exécutée depuis une simple prédiction,
    /// toujours soumise à validation.
    pub sensible: bool,
    /// Caractéristiques propres au choix (coût déclaré, objet visé…).
    pub meta: Traits,
}

impl Choix {
    /// Choix simple, identifié par son nom.
    pub fn nom(id: impl Into<String>) -> Self {
        Choix {
            id: id.into(),
            etiquette: None,
            sensible: false,
            meta: Traits::new(),
        }
    }

    /// Choix sensible : jamais exécuté depuis une simple prédiction.
    pub fn sensible(mut self) -> Self {
        self.sensible = true;
        self
    }

    /// Le choix est-il trivial (sérialisable en chaîne brute) ?
    fn trivial(&self) -> bool {
        self.etiquette.is_none() && !self.sensible && self.meta.is_empty()
    }
}

impl From<String> for Choix {
    fn from(id: String) -> Self {
        Choix::nom(id)
    }
}

impl From<&str> for Choix {
    fn from(id: &str) -> Self {
        Choix::nom(id)
    }
}

/// Formes d'un choix sur le fil : chaîne brute ou objet détaillé.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum OrigineChoix {
    Nom(String),
    Detail(ChampsChoix),
}

/// Champs détaillés d'un choix, tels que sérialisés.
#[derive(Serialize, Deserialize)]
struct ChampsChoix {
    id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    etiquette: Option<String>,
    #[serde(default)]
    sensible: bool,
    #[serde(default, skip_serializing_if = "crate::valeur::est_vide")]
    meta: Traits,
}

impl Serialize for Choix {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if self.trivial() {
            serializer.serialize_str(&self.id)
        } else {
            ChampsChoix {
                id: self.id.clone(),
                etiquette: self.etiquette.clone(),
                sensible: self.sensible,
                meta: self.meta.clone(),
            }
            .serialize(serializer)
        }
    }
}

impl<'de> Deserialize<'de> for Choix {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match OrigineChoix::deserialize(deserializer)? {
            OrigineChoix::Nom(id) => Ok(Choix::nom(id)),
            OrigineChoix::Detail(c) => Ok(Choix {
                id: c.id,
                etiquette: c.etiquette,
                sensible: c.sensible,
                meta: c.meta,
            }),
        }
    }
}

/// Nature du score rendu. Noms de fil au fil de la spécification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GenreScore {
    /// Ordre relatif uniquement : comparer deux scores a du sens,
    /// les lire comme des probabilités n'en a pas.
    #[serde(rename = "ranking")]
    Classement,
    /// Heuristique pondérée : somme bornée de termes explicites.
    #[serde(rename = "heuristic")]
    Heuristique,
    /// Probabilité calibrée : réservée aux moteurs qui calibrent réellement.
    #[serde(rename = "calibrated_probability")]
    ProbabiliteCalibree,
}

/// Code de justification : fermé et explicable, extensible par une chaîne.
///
/// Sur le fil, une raison connue s'écrit en `snake_case`
/// (`comportement_repete`) ; toute autre chaîne circule telle quelle
/// (`similar_products`, `repeated_comparison_behavior`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Raison {
    /// Raison du catalogue.
    Nomme(NomRaison),
    /// Raison nommée par un moteur, hors catalogue.
    Autre(String),
}

/// Catalogue des raisons fournies par les moteurs de Cortex.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NomRaison {
    /// Contenus fortement similaires.
    Similarite,
    /// Comportement répété observé pour ce choix.
    ComportementRepete,
    /// Choix fréquemment accepté dans ce contexte.
    SouventAccepte,
    /// Choix fréquemment refusé dans ce contexte.
    SouventRefuse,
    /// Contexte correspondant à un prototype connu.
    ContexteConnu,
    /// Règle déterministe s'appliquant.
    Regle,
    /// Topologie d'écrans favorisant le choix.
    TopologieEcrans,
    /// Associations d'applications observées.
    ApplicationsAssociees,
    /// Séquence d'actions récurrente reconnue.
    SequenceRecurrente,
    /// Utilisation fréquente récente.
    UsageRecent,
}

/// Motif d'abstention : le moteur a le droit de ne rien proposer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MotifAbstention {
    /// Données insuffisantes pour juger.
    DonneesInsuffisantes,
    /// Choix trop ambigus.
    Ambiguite,
    /// Budget de latence ou de ressources dépassé.
    BudgetDepasse,
    /// Seuls des choix sensibles restent en lice : abstention obligatoire.
    ActionSensible,
    /// Aucun choix valide.
    AucunChoixValide,
}

/// Une abstention, toujours accompagnée de son motif.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Abstention {
    pub motif: MotifAbstention,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// Un choix évalué, avec sa justification.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActionScoree {
    /// Identifiant du choix évalué.
    pub action: String,
    /// Score brut du moteur (comparabilité garantie seulement au sein
    /// d'une même réponse d'un même moteur).
    pub score: f64,
    /// Nature du score.
    pub score_kind: GenreScore,
    /// Justifications.
    pub reasons: Vec<Raison>,
}

/// Requête de décision, telle qu'échangée sur l'IPC (noms de champs au fil
/// de la spécification : `context`, `decision`, `choices`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RequeteDecision {
    /// Version du contrat (1).
    pub version: u32,
    /// Application demandeuse.
    pub application: String,
    /// Profil d'isolation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profil: Option<IdProfil>,
    /// Caractéristiques de contexte autorisées.
    pub context: Traits,
    /// Genre de décision demandée.
    pub decision: GenreDecision,
    /// Liste fermée des choix possibles.
    pub choices: Vec<Choix>,
    /// Plafond de latence demandé.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget: Option<BudgetLatence>,
}

impl RequeteDecision {
    /// Requête de version courante, prête à compléter.
    pub fn nouvelle(
        application: impl Into<String>,
        decision: GenreDecision,
        choices: Vec<Choix>,
    ) -> Self {
        RequeteDecision {
            version: crate::VERSION_PROTOCOLE,
            application: application.into(),
            profil: None,
            context: Traits::new(),
            decision,
            choices,
            budget: None,
        }
    }
}

/// Réponse de décision : classement, moteur responsable, justifications —
/// ou abstention motivée.
///
/// Le contrat porte deux formes superposées : la forme riche (`scores`
/// complet) et les champs de compatibilité de la spécification (`action`,
/// `score`, `score_kind`, `engine`, `reasons`), qui reflètent le meilleur
/// choix. Les deux formes se lisent ; la sérialisation remplit les deux.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReponseDecision {
    /// Identifiant de la requête servie.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<IdRequete>,
    /// Meilleur choix, `None` en cas d'abstention.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
    /// Score du meilleur choix (champ de compatibilité).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub score: Option<f64>,
    /// Nature du score du meilleur choix (champ de compatibilité).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub score_kind: Option<GenreScore>,
    /// Classement complet, du meilleur au pire.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scores: Vec<ActionScoree>,
    /// Justifications du meilleur choix (champ de compatibilité).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reasons: Vec<Raison>,
    /// Abstention motivée, présente si et seulement si `action` est absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub abstained: Option<Abstention>,
    /// Moteur ayant produit la réponse.
    pub engine: MoteurId,
    /// Durée de calcul du moteur, en ms.
    #[serde(default)]
    pub duration_ms: u64,
}

impl ReponseDecision {
    /// Réponse avec un choix gagnant, formulée dans les deux formes.
    pub fn gagnant(
        request_id: Option<IdRequete>,
        gagnant: ActionScoree,
        moteur: MoteurId,
        debut: Instant,
    ) -> Self {
        ReponseDecision {
            request_id,
            action: Some(gagnant.action.clone()),
            score: Some(gagnant.score),
            score_kind: Some(gagnant.score_kind),
            scores: vec![gagnant],
            reasons: Vec::new(),
            abstained: None,
            engine: moteur,
            duration_ms: debut.elapsed().as_millis() as u64,
        }
    }

    /// Réponse d'abstention.
    pub fn abstient(
        request_id: Option<IdRequete>,
        abstention: Abstention,
        moteur: MoteurId,
        debut: Instant,
    ) -> Self {
        ReponseDecision {
            request_id,
            action: None,
            score: None,
            score_kind: None,
            scores: Vec::new(),
            reasons: Vec::new(),
            abstained: Some(abstention),
            engine: moteur,
            duration_ms: debut.elapsed().as_millis() as u64,
        }
    }

    /// Complète la forme riche depuis la forme plate (lecture d'une réponse
    /// écrite par un ancien émetteur), et inversement.
    pub fn normaliser(&mut self) {
        if self.scores.is_empty() {
            if let (Some(action), Some(score)) = (&self.action, self.score) {
                self.scores.push(ActionScoree {
                    action: action.clone(),
                    score,
                    score_kind: self.score_kind.unwrap_or(GenreScore::Classement),
                    reasons: self.reasons.clone(),
                });
            }
        } else if let Some(top) = self.scores.first() {
            self.action = Some(top.action.clone());
            self.score = Some(top.score);
            self.score_kind = Some(top.score_kind);
            if self.reasons.is_empty() {
                self.reasons = top.reasons.clone();
            }
        }
    }

    /// Score du meilleur choix, pour compatibilité de contrat.
    pub fn score(&self) -> Option<f64> {
        self.score.or_else(|| self.scores.first().map(|s| s.score))
    }

    /// Nature du score du meilleur choix.
    pub fn score_kind(&self) -> Option<GenreScore> {
        self.score_kind
            .or_else(|| self.scores.first().map(|s| s.score_kind))
    }

    /// Justifications du meilleur choix.
    pub fn reasons(&self) -> &[Raison] {
        if self.reasons.is_empty() {
            self.scores
                .first()
                .map(|s| s.reasons.as_slice())
                .unwrap_or(&[])
        } else {
            &self.reasons
        }
    }
}

/// Identifiant d'un moteur de décision.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(untagged)]
pub enum MoteurId {
    /// Moteurs fournis.
    Nomme(NomMoteur),
    /// Moteur ajouté par une application ou un futur modèle.
    Personnalise(String),
}

/// Moteurs fournis par Cortex.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NomMoteur {
    /// Règles déterministes.
    Regles,
    /// Heuristiques pondérées.
    Heuristiques,
    /// Similarité sémantique (prototypes).
    Semantique,
    /// Contextual Bandit linéaire (LinUCB).
    Linucb,
    /// Thompson Sampling (prévu, interface).
    Thompson,
    /// Chaînes de Markov (prévu, interface).
    Markov,
    /// Classificateur bayésien (prévu, interface).
    Bayes,
    /// Petit réseau neuronal (prévu, interface).
    Neuronal,
}

/// Classe de coût d'un moteur : le routeur choisit toujours le moteur le
/// moins coûteux capable de répondre. L'ordre des variantes est l'ordre
/// de préférence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClasseCout {
    /// Règles déterministes : table, comparaisons — négligeable.
    Deterministe,
    /// Heuristiques arithmétiques sur le contexte courant — négligeable.
    Heuristique,
    /// Similarité sémantique sur vecteurs en cache — léger.
    Semantique,
    /// Bandit linéaire : produit matrice-vecteur sur d faible — léger.
    Bandit,
    /// Classification légère — moyen.
    Classifieur,
    /// Modèle neuronal spécialisé — le plus coûteux, jamais requis.
    Neuronal,
}

/// Un moteur de décision.
///
/// Le trait est object-safe : les moteurs vivent derrière `Arc<dyn
/// MoteurDecision>` dans le service. `evaluer` renvoie `None` pour
/// s'abstenir — le routeur passe alors au moteur suivant, plus coûteux.
pub trait MoteurDecision: Send + Sync {
    /// Identifiant du moteur.
    fn identifiant(&self) -> MoteurId;
    /// Classe de coût, pour le choix du moteur le moins coûteux.
    fn classe_cout(&self) -> ClasseCout;
    /// Le moteur est-il prêt (modèle chargé, données suffisantes) ?
    fn pret(&self) -> bool;
    /// Évalue la requête ; `None` pour s'abstenir.
    fn evaluer(&self, requete: &RequeteDecision) -> Option<ReponseDecision>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exemple_de_la_specification() {
        // Requête de l'exemple (section 4 de la spécification), telle quelle.
        let json = r#"{
          "version": 1,
          "application": "kinesis-frost",
          "context": {"tab_count": 8, "similarity": 0.94, "activity": "product_research"},
          "decision": "suggest_action",
          "choices": ["group_tabs", "compare_products", "create_workspace", "ignore"]
        }"#;
        let requete: RequeteDecision = serde_json::from_str(json).unwrap();
        assert_eq!(requete.application, "kinesis-frost");
        assert_eq!(requete.choices.len(), 4);
        assert_eq!(requete.choices[0], Choix::nom("group_tabs"));
        assert_eq!(
            requete
                .context
                .get("tab_count")
                .and_then(|v| v.comme_nombre()),
            Some(8.0)
        );
        assert_eq!(requete.decision, GenreDecision::SuggestionAction);
    }

    #[test]
    fn exemple_de_reponse() {
        // Réponse de l'exemple de la spécification, telle quelle.
        let json = r#"{
          "action": "compare_products",
          "score": 0.92,
          "score_kind": "ranking",
          "engine": "linucb",
          "reasons": ["similar_products", "repeated_comparison_behavior"]
        }"#;
        let reponse: ReponseDecision = serde_json::from_str(json).unwrap();
        assert_eq!(reponse.action.as_deref(), Some("compare_products"));
        assert_eq!(reponse.score(), Some(0.92));
        assert_eq!(reponse.score_kind(), Some(GenreScore::Classement));
        assert_eq!(
            reponse.reasons(),
            &[
                Raison::Autre("similar_products".into()),
                Raison::Autre("repeated_comparison_behavior".into())
            ]
        );
        assert_eq!(reponse.engine, MoteurId::Nomme(NomMoteur::Linucb));
    }

    #[test]
    fn forme_riche_compatible() {
        // La forme riche se lit, et sa réécriture porte aussi la forme plate.
        let json = r#"{
          "request_id": 12,
          "action": "group_tabs",
          "score": 0.5,
          "score_kind": "heuristic",
          "scores": [
            {"action": "group_tabs", "score": 0.5, "score_kind": "heuristic",
             "reasons": ["comportement_repete"]},
            {"action": "ignore", "score": 0.1, "score_kind": "heuristic", "reasons": []}
          ],
          "reasons": ["comportement_repete"],
          "engine": "heuristiques",
          "duration_ms": 3
        }"#;
        let reponse: ReponseDecision = serde_json::from_str(json).unwrap();
        assert_eq!(reponse.scores.len(), 2);
        assert_eq!(
            reponse.reasons(),
            &[Raison::Nomme(NomRaison::ComportementRepete)]
        );
        let reecrite = serde_json::to_string(&reponse).unwrap();
        assert!(reecrite.contains("\"scores\""));
        assert!(reecrite.contains("\"comportement_repete\""));
    }

    #[test]
    fn choix_detailles_bidirectionnels() {
        let choix = vec![
            Choix::nom("group_tabs"),
            Choix {
                id: "open_terminal".into(),
                etiquette: Some("Ouvrir un terminal".into()),
                sensible: true,
                meta: Traits::new(),
            },
        ];
        let json = serde_json::to_string(&choix).unwrap();
        assert_eq!(
            json,
            r#"["group_tabs",{"id":"open_terminal","etiquette":"Ouvrir un terminal","sensible":true}]"#
        );
        let relus: Vec<Choix> = serde_json::from_str(&json).unwrap();
        assert_eq!(relus, choix);
    }

    #[test]
    fn ordre_des_couts() {
        assert!(ClasseCout::Deterministe < ClasseCout::Heuristique);
        assert!(ClasseCout::Heuristique < ClasseCout::Semantique);
        assert!(ClasseCout::Semantique < ClasseCout::Bandit);
        assert!(ClasseCout::Neuronal > ClasseCout::Classifieur);
    }
}
