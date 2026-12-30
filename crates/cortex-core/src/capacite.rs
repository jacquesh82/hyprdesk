//! Capacités annoncées par le service.
//!
//! Une application interroge `capabilities()` avant d'utiliser une
//! fonction : selon le profil, selon la présence du modèle sémantique,
//! selon l'apprentissage activé, certaines fonctions sont absentes — et
//! l'application doit s'adapter, jamais essayer dans l'espoir d'un résultat.

use crate::profil::Profil;
use serde::{Deserialize, Serialize};

/// Une capacité du service.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Capacite {
    /// Publication d'événements et mise à jour du contexte.
    Evenements,
    /// Contexte courant maintenu par le service.
    Contexte,
    /// Décisions par règles déterministes.
    Regles,
    /// Décisions par heuristiques pondérées.
    Heuristiques,
    /// Apprentissage comportemental (LinUCB), activé et isolé par profil.
    Apprentissage,
    /// Recherche lexicale, sans aucun modèle.
    RechercheLexicale,
    /// Recherche et similarité sémantiques (modèle chargé).
    Semantique,
    /// Regroupement de contenus.
    Regroupement,
    /// Détection de doublons.
    Doublons,
    /// Classification par prototypes (intentions).
    Classification,
    /// Planification (séquences déterministes, GOAP borné).
    Planification,
    /// Mémoire persistante (base locale).
    MemoirePersistante,
    /// Suggestions prédictives discrètes.
    Suggestions,
}

/// Un modèle chargé ou disponible.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Modele {
    /// Nom du modèle (`lexique`, `blink-multilingual-64M-int8`…).
    pub nom: String,
    /// Dimensions d'embedding, si le modèle en produit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dimensions: Option<usize>,
    /// Taille des poids en MiB, si connue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taille_mio: Option<u64>,
}

/// Ensemble de capacités, annoncé à la connexion.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Capacites {
    /// Version du protocole.
    pub protocole: u32,
    /// Profil de fonctionnement du service.
    pub profil: Profil,
    /// Capacités effectives.
    pub capacites: Vec<Capacite>,
    /// Modèles disponibles ou chargés.
    pub modeles: Vec<Modele>,
}

impl Capacites {
    /// Capacités d'un service désactivé : rien, mais la connexion répond.
    pub fn desactive() -> Self {
        Capacites {
            protocole: crate::VERSION_PROTOCOLE,
            profil: Profil::Desactive,
            capacites: Vec::new(),
            modeles: Vec::new(),
        }
    }

    /// La capacité est-elle annoncée ?
    pub fn contient(&self, c: Capacite) -> bool {
        self.capacites.contains(&c)
    }

    /// Capacités du profil Noyau (Core) : règles, heuristiques, lexical,
    /// apprentissage facultatif, aucune modèle obligatoire.
    pub fn pour(profil: Profil, modele_charge: Option<Modele>, apprentissage: bool) -> Self {
        use Capacite::*;
        let mut capacites = Vec::new();
        match profil {
            Profil::Desactive => {}
            Profil::Noyau => {
                capacites.extend([
                    Evenements,
                    Contexte,
                    Regles,
                    Heuristiques,
                    RechercheLexicale,
                    MemoirePersistante,
                    Suggestions,
                ]);
            }
            Profil::Intelligent | Profil::Avance => {
                capacites.extend([
                    Evenements,
                    Contexte,
                    Regles,
                    Heuristiques,
                    RechercheLexicale,
                    MemoirePersistante,
                    Suggestions,
                ]);
                if modele_charge.is_some() {
                    capacites.extend([Semantique, Regroupement, Doublons, Classification]);
                }
            }
        }
        if apprentissage && profil.autorise_apprentissage() {
            capacites.push(Capacite::Apprentissage);
        }
        if profil != Profil::Desactive {
            capacites.push(Capacite::Planification);
        }
        let mut modeles = Vec::new();
        if profil != Profil::Desactive {
            modeles.push(Modele {
                nom: "lexique".into(),
                dimensions: None,
                taille_mio: None,
            });
        }
        if let Some(m) = modele_charge {
            modeles.push(m);
        }
        Capacites {
            protocole: crate::VERSION_PROTOCOLE,
            profil,
            capacites,
            modeles,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noyau_sans_semantique() {
        let c = Capacites::pour(Profil::Noyau, None, false);
        assert!(c.contient(Capacite::Regles));
        assert!(c.contient(Capacite::RechercheLexicale));
        assert!(!c.contient(Capacite::Semantique));
        assert!(!c.contient(Capacite::Apprentissage));
        assert_eq!(c.profil, Profil::Noyau);
    }

    #[test]
    fn intelligent_avec_modele() {
        let m = Modele {
            nom: "blink-multilingual-64M-int8".into(),
            dimensions: Some(256),
            taille_mio: Some(64),
        };
        let c = Capacites::pour(Profil::Intelligent, Some(m.clone()), true);
        assert!(c.contient(Capacite::Semantique));
        assert!(c.contient(Capacite::Regroupement));
        assert!(c.contient(Capacite::Apprentissage));
        assert!(c.modeles.contains(&m));
    }

    #[test]
    fn desactive_ne_propose_rien() {
        let c = Capacites::desactive();
        assert!(c.capacites.is_empty());
        assert_eq!(c.profil, Profil::Desactive);
    }
}
