//! HyprStore — bibliothèque du centre logiciel de hyprdesk.
//!
//! Sans iced ni tokio : le modèle, le contrat des back-ends et le cycle de
//! vie des opérations se testent seuls, et hyprdesk peut les reprendre sans
//! la fonction `ui`. Tout est bloquant : l'interface appelle les back-ends
//! hors de son fil (`spawn_blocking`).
//!
//! - [`modele`] : identités, métadonnées, paquets, sources, confiance ;
//! - [`capacites`] : ce qu'un back-end sait faire, déclaré explicitement ;
//! - [`erreur`] : erreurs métier (spécification §8.3) ;
//! - [`operation`] : plans, consentement, machine à états (§8.1), événements ;
//! - [`backend`] : le contrat [`Backend`] (§7.2, en synchrone) ;
//! - [`registre`] : back-ends présents et diagnostics ;
//! - [`chemins`], [`config`] : dossiers XDG et `config.toml` ;
//! - [`stockage`] : catalogue (cache) et historique, deux bases SQLite ;
//! - [`detection`], [`commande`] : la machine, lue sans rien modifier ;
//! - [`diagnostics`] : le rapport de la page Diagnostics ;
//! - [`fixture`] : back-end de démonstration, réservé aux tests et à `--demo`.
//!
//! Conception : `design-plans/hyprstore/CONCEPTION.md` du dépôt hyprdesk ;
//! spécification : `hyprdesk-store.md`.

pub mod appstream;
pub mod backend;
pub mod capacites;
pub mod catalogue;
pub mod chemins;
pub mod commande;
pub mod config;
pub mod detection;
pub mod diagnostics;
pub mod erreur;
pub mod fixture;
pub mod langue;
pub mod medias;
pub mod modele;
pub mod operation;
pub mod pacman;
pub mod registre;
pub mod stockage;

pub use backend::Backend;
pub use capacites::{Capabilities, Capability};
pub use erreur::{BackendError, ErrorCode};
pub use modele::BackendId;
pub use operation::{OperationContext, OperationState};
pub use registre::Registre;

/// Nom du binaire (lancé par hyprdesk, la barre, le lanceur).
pub const BINAIRE: &str = "hyprdesk-store";

/// Lien court installé à côté du binaire.
pub const LIEN: &str = "hyprstore";

/// Identifiant d'application Wayland (classe de la fenêtre dans Hyprland).
pub const APP_ID: &str = "io.github.jacquesh82.HyprStore";

/// Nom affiché.
pub const NOM: &str = "HyprStore";

/// Version de la crate.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Secondes depuis l'époque Unix (0 si l'horloge est avant 1970).
pub fn maintenant() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Empreinte FNV-1a 64 bits : stable d'une version de Rust à l'autre (elle
/// est gardée dans l'historique), contrairement à `DefaultHasher`.
pub fn fnv1a(octets: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &o in octets {
        h ^= u64::from(o);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fnv1a_connu() {
        // Valeurs de référence de FNV-1a 64.
        assert_eq!(fnv1a(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a(b"a"), 0xaf63_dc4c_8601_ec8c);
    }
}
