//! Séquence récente d'actions, bornée.
//!
//! Les habitudes se lisent dans les dernières actions autorisées : une
//! file circulaire de genres d'actions, de taille fixe, sans croissance
//! ni rétention longue — le stockage durable des habitudes relève du
//! service ([`cortex_memory`]), pas de ce tampon de travail.

use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

/// File circulaire des dernières actions observées.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sequence {
    actions: VecDeque<String>,
    capacite: usize,
}

impl Sequence {
    /// Séquence vide d'une capacité donnée.
    pub fn nouvelle(capacite: usize) -> Self {
        Sequence {
            actions: VecDeque::with_capacity(capacite),
            capacite: capacite.max(1),
        }
    }

    /// Ajoute une action en fin de séquence, évacuant la plus ancienne.
    pub fn ajouter(&mut self, action: impl Into<String>) {
        if self.actions.len() == self.capacite {
            self.actions.pop_front();
        }
        self.actions.push_back(action.into());
    }

    /// Nombre d'actions retenues.
    pub fn longueur(&self) -> usize {
        self.actions.len()
    }

    /// Itère du plus ancien au plus récent.
    pub fn iter(&self) -> impl Iterator<Item = &str> {
        self.actions.iter().map(|s| s.as_str())
    }

    /// Compte les occurrences d'un genre d'action dans la séquence.
    pub fn occurrences(&self, action: &str) -> usize {
        self.actions.iter().filter(|a| a.as_str() == action).count()
    }

    /// Dernière action, si la séquence n'est pas vide.
    pub fn derniere(&self) -> Option<&str> {
        self.actions.back().map(|s| s.as_str())
    }

    /// La sous-séquence `mots` apparaît-elle, consécutive, dans l'ordre ?
    pub fn contient_suite(&self, mots: &[&str]) -> bool {
        let n = mots.len();
        if n == 0 || self.actions.len() < n {
            return false;
        }
        // Copie bornée (la séquence est de taille fixe) pour fenêtrer
        // proprement : `make_contiguous` exige un emprunt mutable.
        let contigu: Vec<&str> = self.actions.iter().map(|s| s.as_str()).collect();
        contigu.windows(n).any(|f| f == mots)
    }

    /// Vide la séquence (réinitialisation de l'apprentissage).
    pub fn vider(&mut self) {
        self.actions.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn borne_la_taille() {
        let mut s = Sequence::nouvelle(3);
        for a in ["a", "b", "c", "d"] {
            s.ajouter(a);
        }
        assert_eq!(s.longueur(), 3);
        let v: Vec<_> = s.iter().collect();
        assert_eq!(v, ["b", "c", "d"]);
        assert_eq!(s.derniere(), Some("d"));
    }

    #[test]
    fn detecte_une_suite() {
        let mut s = Sequence::nouvelle(8);
        for a in ["ouvrir_editeur", "ouvrir_terminal", "ouvrir_doc"] {
            s.ajouter(a);
        }
        assert!(s.contient_suite(&["ouvrir_editeur", "ouvrir_terminal"]));
        assert!(!s.contient_suite(&["ouvrir_terminal", "ouvrir_editeur"]));
        assert_eq!(s.occurrences("ouvrir_terminal"), 1);
    }
}
