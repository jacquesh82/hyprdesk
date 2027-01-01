//! Capacités d'un back-end, déclarées explicitement : une fonction absente
//! d'ici est masquée ou désactivée avec son explication, jamais proposée.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::langue::t;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Capability {
    Search,
    Inventory,
    Updates,
    Refresh,
    Plan,
    Install,
    Remove,
    FullUpgrade,
    Cancel,
    Rollback,
    Repositories,
    Permissions,
    Launch,
    UserScope,
    SystemScope,
}

impl Capability {
    pub const TOUTES: [Self; 15] = [
        Self::Search,
        Self::Inventory,
        Self::Updates,
        Self::Refresh,
        Self::Plan,
        Self::Install,
        Self::Remove,
        Self::FullUpgrade,
        Self::Cancel,
        Self::Rollback,
        Self::Repositories,
        Self::Permissions,
        Self::Launch,
        Self::UserScope,
        Self::SystemScope,
    ];

    pub fn nom(self) -> &'static str {
        t(match self {
            Self::Search => "recherche",
            Self::Inventory => "inventaire",
            Self::Updates => "mises à jour",
            Self::Refresh => "rafraîchissement",
            Self::Plan => "planification",
            Self::Install => "installation",
            Self::Remove => "suppression",
            Self::FullUpgrade => "mise à niveau complète",
            Self::Cancel => "annulation",
            Self::Rollback => "retour arrière",
            Self::Repositories => "dépôts",
            Self::Permissions => "permissions",
            Self::Launch => "lancement",
            Self::UserScope => "périmètre utilisateur",
            Self::SystemScope => "périmètre système",
        })
    }
}

impl std::fmt::Display for Capability {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.nom())
    }
}

/// Ensemble de capacités.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capabilities(BTreeSet<Capability>);

impl Capabilities {
    pub fn aucune() -> Self {
        Self::default()
    }

    pub fn de(caps: &[Capability]) -> Self {
        Self(caps.iter().copied().collect())
    }

    pub fn avec(mut self, c: Capability) -> Self {
        self.0.insert(c);
        self
    }

    pub fn a(&self, c: Capability) -> bool {
        self.0.contains(&c)
    }

    /// `Ok` si la capacité est là, sinon l'erreur métier à remonter.
    pub fn exiger(&self, c: Capability) -> Result<(), crate::BackendError> {
        if self.a(c) {
            Ok(())
        } else {
            Err(crate::BackendError::UnsupportedCapability { capacite: c })
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = Capability> + '_ {
        self.0.iter().copied()
    }

    pub fn est_vide(&self) -> bool {
        self.0.is_empty()
    }

    /// Liste lisible (« recherche, inventaire… » ou « aucune »).
    pub fn texte(&self) -> String {
        if self.0.is_empty() {
            return t("aucune").to_string();
        }
        self.iter()
            .map(Capability::nom)
            .collect::<Vec<_>>()
            .join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exiger_renvoie_non_pris_en_charge() {
        let c = Capabilities::de(&[Capability::Search]);
        assert!(c.exiger(Capability::Search).is_ok());
        assert_eq!(
            c.exiger(Capability::Install),
            Err(crate::BackendError::UnsupportedCapability {
                capacite: Capability::Install
            })
        );
    }

    #[test]
    fn toutes_ont_un_nom_traduit() {
        for c in Capability::TOUTES {
            let fr = c.nom();
            assert!(
                crate::langue::EN.iter().any(|(k, _)| *k == fr),
                "sans anglais : {fr}"
            );
        }
    }
}
