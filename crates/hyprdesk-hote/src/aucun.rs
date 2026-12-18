//! Init inconnu : rien n'est piloté, le reste de hyprdesk marche.

use crate::{Commande, Connexion, Demarrage, Hote, ServiceUtilisateur, Services, activation_dbus};

pub struct Aucun;

impl Hote for Aucun {
    fn id(&self) -> &'static str {
        "aucun"
    }

    fn transmettre(&self, variables: &[&str]) -> Commande {
        activation_dbus(&[], variables)
    }

    fn service_utilisateur(&self) -> Option<&dyn ServiceUtilisateur> {
        None
    }

    fn services(&self) -> Option<&dyn Services> {
        None
    }

    fn connexion(&self) -> Option<&dyn Connexion> {
        None
    }

    fn demarrage(&self) -> Option<&dyn Demarrage> {
        None
    }
}
