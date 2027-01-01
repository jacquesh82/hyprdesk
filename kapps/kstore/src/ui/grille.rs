//! Grille et tableau virtualisés : seules les lignes visibles (plus une
//! marge) sont construites ; des espaces tiennent la place des autres.

use std::ops::Range;

/// Largeur minimale d'une carte et écart entre cartes.
pub const CARTE_MIN: f32 = 260.0;
pub const ECART: f32 = 12.0;
/// Hauteur d'une rangée de cartes (carte + écart).
pub const PAS_CARTE: f32 = 116.0 + ECART;
/// Hauteur d'une ligne de tableau.
pub const PAS_LIGNE: f32 = 38.0;

/// Nombre de colonnes pour une largeur de contenu.
pub fn colonnes(largeur: f32) -> usize {
    (((largeur + ECART) / (CARTE_MIN + ECART)).floor() as usize).max(1)
}

/// Lignes à construire : visibles, plus une marge de chaque côté.
pub fn visibles(lignes: usize, pas: f32, offset: f32, hauteur: f32) -> Range<usize> {
    let premiere = (offset.max(0.0) / pas) as usize;
    let debut = premiere.saturating_sub(2).min(lignes);
    let fin = premiere
        .saturating_add((hauteur.max(1.0) / pas).ceil() as usize)
        .saturating_add(3)
        .min(lignes);
    debut..fin.max(debut)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colonnes_selon_la_largeur() {
        assert_eq!(colonnes(100.0), 1);
        assert_eq!(colonnes(CARTE_MIN * 2.0 + ECART), 2);
        assert_eq!(colonnes(CARTE_MIN * 2.0 + ECART - 1.0), 1);
        assert_eq!(colonnes(1000.0), 3);
    }

    #[test]
    fn fenetre_visible() {
        // 10 000 lignes : on n'en construit qu'une poignée.
        let r = visibles(10_000, 38.0, 38.0 * 5000.0, 600.0);
        assert!(r.start <= 5000 && r.end > 5000 + 15);
        assert!(r.len() < 30);
        assert_eq!(visibles(3, 38.0, 0.0, 600.0), 0..3);
        assert_eq!(visibles(0, 38.0, 0.0, 600.0), 0..0);
        // Défilement au-delà de la fin (liste raccourcie) : vide, pas de panique.
        let r = visibles(5, 38.0, 10_000.0, 600.0);
        assert!(r.is_empty());
    }
}
