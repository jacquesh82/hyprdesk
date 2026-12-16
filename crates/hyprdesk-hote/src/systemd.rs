//! systemd.

use crate::{Commande, Hote, ServiceUtilisateur, activation_dbus};

pub struct Systemd;

impl Hote for Systemd {
    fn id(&self) -> &'static str {
        "systemd"
    }

    fn transmettre(&self, variables: &[&str]) -> Commande {
        activation_dbus(&["--systemd"], variables)
    }

    fn service_utilisateur(&self) -> Option<&dyn ServiceUtilisateur> {
        Some(self)
    }
}

impl ServiceUtilisateur for Systemd {
    fn actif(&self, service: &str) -> Commande {
        utilisateur(&["is-active", "--quiet", service])
    }

    fn couper(&self, service: &str) -> Commande {
        utilisateur(&["disable", "--now", service])
    }
}

fn utilisateur(arguments: &[&str]) -> Commande {
    Commande::new("systemctl", ["--user"].iter().chain(arguments))
}
