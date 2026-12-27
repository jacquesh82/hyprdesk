//! Objets fichiers : les règles que HyprFiles et le bureau hyprdesk
//! partagent, pour qu'une icône de fichier se comporte pareil dans l'un et
//! dans l'autre (MLG-509, design-plans/objets-fichiers/PLAN.md).
//!
//! HyprFiles fait foi : ces règles sont les siennes, sorties de son code.
//! Rien ici ne dépend d'iced ni de hyprdesk ; HyprFiles reste autonome (la
//! crate part avec lui dans son miroir public).
//!
//! - [`selection`] : clic, Ctrl+clic, Maj+clic, lasso ;
//! - [`transfer`] : déplacer ou copier un dépôt, et où il peut aller ;
//! - [`clipboard`] : fichiers coupés ou copiés dans le presse-papiers
//!   Wayland, lisibles par les autres gestionnaires de fichiers ;
//! - [`uri`] : chemins en URI `file://` et retour ;
//! - [`icons`] : icône d'un fichier d'après son type MIME (MLG-515) ;
//! - [`bridge`] : glisser de HyprFiles au bureau et retour (MLG-515) ;
//! - [`recent`] : fichiers récents partagés (GTK, Qt/KDE) ;
//! - [`search`] : langage de recherche de HyprFiles, repris par HyprNote
//!   (MLG-724) ;
//! - [`chooser`] : HyprFiles en dialogue Ouvrir / Enregistrer du portail
//!   (MLG-597) ;
//! - [`show`] : « Afficher dans le dossier » des autres applications
//!   (MLG-789).

pub mod bridge;
pub mod chooser;
pub mod clipboard;
pub mod icons;
pub mod recent;
pub mod search;
pub mod selection;
pub mod show;
pub mod transfer;
pub mod uri;

#[cfg(test)]
mod tests;
