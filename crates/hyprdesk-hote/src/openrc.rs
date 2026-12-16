//! OpenRC. Ses services d'utilisateur (0.60) ne servent à aucun des
//! programmes que hyprdesk pilote : ils sont traités comme absents.

use crate::{Commande, Hote, ServiceUtilisateur, activation_dbus};

pub struct OpenRc;

impl Hote for OpenRc {
    fn id(&self) -> &'static str {
        "openrc"
    }

    fn transmettre(&self, variables: &[&str]) -> Commande {
        activation_dbus(&[], variables)
    }

    fn service_utilisateur(&self) -> Option<&dyn ServiceUtilisateur> {
        None
    }
}
