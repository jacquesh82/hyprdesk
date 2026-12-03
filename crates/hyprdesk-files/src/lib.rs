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
//! - [`bridge`] : glisser de HyprFiles au bureau et retour (MLG-515).

pub mod bridge;
pub mod clipboard;
pub mod icons;
pub mod selection;
pub mod transfer;
pub mod uri;

#[cfg(test)]
mod tests;
