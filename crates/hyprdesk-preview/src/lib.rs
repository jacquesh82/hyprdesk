//! Aperçus de hyprdesk, sans interface (MLG-462) : ce que le Coup d'œil
//! montre d'un chemin et comment il le produit. Partagés par le démon (Coup
//! d'œil, panneau du Lanceur), le portail `hyprdesk-portal` (dialogue de
//! fichiers) et HyprFiles : ni iced, ni iced_layershell, ni le démon.
//!
//! - [`quicklook`] : type d'un chemin, texte et coloration, `ffprobe`, onde,
//!   outils de vignettes, PDF, Office (LibreOffice), HTML (Firefox), cache,
//!   indicateur de rendu ([`quicklook::Rendus`]) ;
//! - [`rendu`] : l'aperçu d'un chemin produit hors du fil de l'interface
//!   (images décodées, pages, lignes colorées), abandonnable ;
//! - [`dirstats`] : occupation d'un dossier (MLG-417) et son cache ;
//! - [`media_player`] : le lecteur des sons et des vidéos (MLG-437), un
//!   processus à part, et son protocole ;
//! - [`modele`], [`rendu3d`] : un modèle 3D (GLB) lu et dessiné ;
//!   `visionneuse` (facultatif, seul à dépendre d'iced) : le widget qui le
//!   fait tourner ;
//! - [`categories`] : catégories de fichiers d'après l'extension.

pub mod categories;
pub mod dirstats;
pub mod media_player;
pub mod modele;
pub mod quicklook;
pub mod rendu;
pub mod rendu3d;
#[cfg(feature = "visionneuse")]
pub mod visionneuse;

// Traductions : `crate::tr!` et `crate::i18n` comme dans hyprdesk.
pub use hyprdesk_i18n as i18n;
pub use hyprdesk_i18n::tr;
