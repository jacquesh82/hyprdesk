//! Historique d'annulation : des copies du texte, prises avant chaque groupe
//! de modifications. Une frappe continue compte pour un seul pas.

use std::time::{Duration, Instant};

/// Au-delà de ce silence, la frappe suivante ouvre un nouveau pas.
const PAUSE: Duration = Duration::from_millis(900);
const PAS_MAX: usize = 300;
/// Mémoire maximale des copies, en octets.
const POIDS_MAX: usize = 48 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Genre {
    Frappe,
    Effacement,
    /// Collage, mise en forme, retour à la ligne : toujours un pas à part.
    Autre,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Copie {
    pub texte: String,
    /// Ligne et colonne (octets) du curseur.
    pub curseur: (usize, usize),
}

#[derive(Debug, Default)]
pub struct Historique {
    passe: Vec<Copie>,
    futur: Vec<Copie>,
    dernier: Option<(Genre, Instant)>,
}

impl Historique {
    /// À appeler avant chaque modification ; `copie` n'est demandée que si un
    /// nouveau pas commence.
    pub fn avant(&mut self, genre: Genre, quand: Instant, copie: impl FnOnce() -> Copie) {
        let suite = genre != Genre::Autre
            && self
                .dernier
                .is_some_and(|(g, t)| g == genre && quand.duration_since(t) < PAUSE);
        self.dernier = Some((genre, quand));
        self.futur.clear();
        if suite {
            return;
        }
        self.passe.push(copie());
        let mut poids: usize = self.passe.iter().map(|c| c.texte.len()).sum();
        let mut trop = self.passe.len().saturating_sub(PAS_MAX);
        for c in &self.passe[..trop] {
            poids -= c.texte.len();
        }
        while poids > POIDS_MAX && trop + 1 < self.passe.len() {
            poids -= self.passe[trop].texte.len();
            trop += 1;
        }
        self.passe.drain(..trop);
    }

    pub fn annuler(&mut self, actuel: impl FnOnce() -> Copie) -> Option<Copie> {
        let c = self.passe.pop()?;
        self.futur.push(actuel());
        self.dernier = None;
        Some(c)
    }

    pub fn retablir(&mut self, actuel: impl FnOnce() -> Copie) -> Option<Copie> {
        let c = self.futur.pop()?;
        self.passe.push(actuel());
        self.dernier = None;
        Some(c)
    }

    pub fn peut_annuler(&self) -> bool {
        !self.passe.is_empty()
    }

    pub fn peut_retablir(&self) -> bool {
        !self.futur.is_empty()
    }
}
