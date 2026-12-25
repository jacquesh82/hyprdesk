//! Disques et partitions, communs à HyprFiles et à HyprDisk (MLG-787).
//!
//! - [`modele`] : un disque, ses partitions, son espace libre, et ce qu'on
//!   refuse d'y faire ;
//! - [`udisks`] (fonction `udisks`) : lecture et gestes par UDisks2, qui
//!   demande lui-même l'authentification ;
//! - [`panneau`] (fonction `ui`) : la vue et ses formulaires.

pub mod espace;
pub mod modele;
#[cfg(feature = "ui")]
pub mod panneau;
#[cfg(feature = "udisks")]
pub mod udisks;
