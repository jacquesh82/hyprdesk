//! Profils de fonctionnement de Cortex.
//!
//! Quatre profils, du plus pauvre au plus riche ; aucun profil supérieur
//! n'est nécessaire au fonctionnement des profils inférieurs. Le profil
//! se lit dans la configuration et pilote les capacités annoncées.

use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

/// Profil de fonctionnement du service.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum Profil {
    /// Cortex désactivé : aucun service nécessaire.
    Desactive,
    /// Règles déterministes, heuristiques, recherche lexicale, LinUCB
    /// facultatif : aucune modèle obligatoire, empreinte minimale.
    Noyau,
    /// Noyau + modèle sémantique Model2Vec, recherche et regroupement
    /// sémantiques, personnalisation.
    Intelligent,
    /// Intelligent + extensions futures (modèles spécialisés, planification
    /// avancée, fournisseur LLM local optionnel).
    Avance,
}

impl Profil {
    /// Nom court du profil, tel qu'échangé sur l'IPC.
    pub fn nom(&self) -> &'static str {
        match self {
            Profil::Desactive => "disabled",
            Profil::Noyau => "core",
            Profil::Intelligent => "smart",
            Profil::Avance => "advanced",
        }
    }

    /// Le profil exige-t-il un modèle sémantique (chargé à la demande) ?
    pub fn charge_modele_semantique(&self) -> bool {
        matches!(self, Profil::Intelligent | Profil::Avance)
    }

    /// Le profil autorise-t-il l'apprentissage comportemental (LinUCB) ?
    pub fn autorise_apprentissage(&self) -> bool {
        matches!(self, Profil::Noyau | Profil::Intelligent | Profil::Avance)
    }
}

impl FromStr for Profil {
    type Err = Erreur;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "disabled" | "desactive" | "désactivé" => Ok(Profil::Desactive),
            "core" | "noyau" => Ok(Profil::Noyau),
            "smart" | "intelligent" => Ok(Profil::Intelligent),
            "advanced" | "avance" | "avancé" => Ok(Profil::Avance),
            autre => Err(Erreur::Configuration(format!(
                "profil inconnu : {autre:?} (attendu : disabled, core, smart, advanced)"
            ))),
        }
    }
}

impl fmt::Display for Profil {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.nom())
    }
}

use crate::erreur::Erreur;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noms_stables() {
        assert_eq!(Profil::Desactive.to_string(), "disabled");
        assert_eq!(Profil::Noyau.to_string(), "core");
        assert_eq!(Profil::Intelligent.to_string(), "smart");
        assert_eq!(Profil::Avance.to_string(), "advanced");
    }

    #[test]
    fn lecture_aller_retour() {
        for p in [
            Profil::Desactive,
            Profil::Noyau,
            Profil::Intelligent,
            Profil::Avance,
        ] {
            assert_eq!(Profil::from_str(&p.to_string()).unwrap(), p);
        }
        assert_eq!(Profil::from_str("noyau").unwrap(), Profil::Noyau);
        assert!(Profil::from_str("rapide").is_err());
    }
}
