//! Graphiques d'occupation d'un dossier (MLG-468), anneaux et carte : ceux de
//! HyprDisk (`crates/hyprdesk-disk`), aux couleurs du thème de hyprdesk.

use iced::{Color, Element};

use crate::config::Rgba;

pub use hyprdesk_disk::graphe::{ANNEAUX_MAX, Forme, Graphe};

/// La couleur du `i`-ième sous-dossier direct au niveau `niveau`.
pub fn couleur_branche(i: usize, niveau: usize, accent: Rgba, bg: Rgba) -> Color {
    hyprdesk_disk::couleurs::branche(i, niveau, super::color(accent, 1.0), super::color(bg, 1.0))
}

/// Le graphique posé à sa hauteur dans les Réglages.
pub fn vue<'a, M: 'a>(g: Graphe<M>) -> Element<'a, M> {
    let h = match g.forme {
        Forme::Anneaux => 420.0,
        Forme::Carte => 380.0,
    };
    hyprdesk_disk::graphe::vue(g, h)
}
