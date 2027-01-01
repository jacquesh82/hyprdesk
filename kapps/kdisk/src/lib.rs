//! HyprDisk — ce qui prend la place sur un disque, sans la fenêtre.
//!
//! - [`analyse`] : parcours parallèle d'un dossier, gardé en entier : on
//!   entre ensuite dans n'importe quel sous-dossier sans relire le disque ;
//! - [`lieux`] : les volumes montés et leur espace ;
//! - [`geste`] : ce qu'on accepte de mettre à la corbeille ;
//! - [`graphe`] (fonction `graphe`, iced) : anneaux et carte, communs à la
//!   fenêtre et à Réglages → Stockage de hyprdesk ; [`couleurs`] : les leurs.

pub mod analyse;
#[cfg(feature = "graphe")]
pub mod couleurs;
pub mod geste;
#[cfg(feature = "graphe")]
pub mod graphe;
pub mod lieux;

pub const APP_ID: &str = "io.github.jacquesh82.HyprDisk";
