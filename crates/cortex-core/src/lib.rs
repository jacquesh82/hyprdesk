//! Kinesis Cortex — socle commun du moteur d'intelligence.
//!
//! Cortex est un moteur d'intelligence décisionnelle natif, léger, autonome
//! et local : il mutualise la compréhension du contexte, l'apprentissage des
//! préférences et la proposition d'actions entre les applications de
//! l'écosystème Kinesis (bureau, navigateur Frost, futures applications).
//!
//! Cette crate ne dépend de rien hors sérialisation : elle porte les types
//! partagés par toutes les autres crates et par le protocole IPC.
//!
//! - [`evenement`] : événements publiés par les applications (bureau, navigateur) ;
//! - [`decision`] : contrat de décision — une requête structurée, une liste
//!   fermée de choix, une réponse expliquée et réversible, avec abstention ;
//! - [`budget`] : budgets de ressources et de latence, mesurables ;
//! - [`profil`] : profils de fonctionnement (désactivé, noyau, intelligent, avancé) ;
//! - [`capacite`] : capacités annoncées par le service ;
//! - [`valeur`] : valeurs typées des caractéristiques de contexte ;
//! - [`erreur`] : erreur commune ;
//! - [`xdg`] : chemins conformes aux conventions XDG ;
//! - [`ids`] : identifiants et références opaques ;
//! - [`sequence`] : séquence récente d'actions, bornée ;
//! - [`generateur`] (fonction `generateur`) : données synthétiques reproductibles.
//!
//! Principes non négociables (voir docs/cortex/) : local, hors ligne, CPU,
//! aucune télémétrie, comportement explicable, abstention toujours possible.
#![forbid(unsafe_code)]

pub mod budget;
pub mod capacite;
pub mod decision;
pub mod erreur;
pub mod evenement;
pub mod ids;
pub mod profil;
pub mod sequence;
pub mod valeur;
pub mod xdg;

#[cfg(feature = "generateur")]
pub mod generateur;

pub use budget::Budgets;
pub use capacite::{Capacite, Capacites, Modele};
pub use decision::{
    Abstention, ActionScoree, Choix, ClasseCout, GenreDecision, GenreScore, MoteurDecision,
    MoteurId, MotifAbstention, NomRaison, Raison, ReponseDecision, RequeteDecision,
};
pub use erreur::{Erreur, Resultat};
pub use evenement::{EcranId, EspaceId, Evenement, EvenementGenre, FenetreId};
pub use ids::{IdEvenement, IdProfil, IdRequete, ReferenceOpaque};
pub use profil::Profil;
pub use valeur::{DeCouples, Traits, Valeur};

/// Version du protocole IPC et des contrats de décision portés par cette crate.
pub const VERSION_PROTOCOLE: u32 = 1;

/// Identifiant de l'application hôte lorsque l'émetteur n'en déclare pas :
/// réservé au service lui-même (événements internes, diagnostics).
pub const APPLICATION_SERVICE: &str = "cortex";
