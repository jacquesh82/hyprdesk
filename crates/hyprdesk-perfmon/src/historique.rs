//! Anneau de valeurs pour les courbes (les N derniers relevés).

use std::collections::VecDeque;

/// Les `capacite` dernières valeurs, la plus ancienne d'abord.
#[derive(Debug, Clone)]
pub struct Anneau {
    capacite: usize,
    valeurs: VecDeque<f32>,
}

impl Anneau {
    pub fn new(capacite: usize) -> Self {
        Self {
            capacite: capacite.max(1),
            valeurs: VecDeque::with_capacity(capacite),
        }
    }

    pub fn pousser(&mut self, v: f32) {
        if self.valeurs.len() == self.capacite {
            self.valeurs.pop_front();
        }
        self.valeurs.push_back(if v.is_finite() { v } else { 0.0 });
    }

    pub fn capacite(&self) -> usize {
        self.capacite
    }

    pub fn valeurs(&self) -> impl ExactSizeIterator<Item = f32> + '_ {
        self.valeurs.iter().copied()
    }

    pub fn derniere(&self) -> Option<f32> {
        self.valeurs.back().copied()
    }

    /// Plus grande valeur gardée (échelle des courbes de débit).
    pub fn maximum(&self) -> f32 {
        self.valeurs.iter().copied().fold(0.0, f32::max)
    }
}

impl Default for Anneau {
    fn default() -> Self {
        Self::new(120)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anneau_borne() {
        let mut a = Anneau::new(3);
        for v in [1.0, 2.0, 3.0, 4.0, f32::NAN] {
            a.pousser(v);
        }
        assert_eq!(a.valeurs().collect::<Vec<_>>(), vec![3.0, 4.0, 0.0]);
        assert_eq!(a.maximum(), 4.0);
        assert_eq!(a.derniere(), Some(0.0));
    }
}
