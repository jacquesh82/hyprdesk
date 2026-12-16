//! OpenRC. Ses services d'utilisateur (0.60) ne servent à aucun des
//! programmes que hyprdesk pilote : ils sont traités comme absents.

use crate::{Commande, Hote, Service, ServiceUtilisateur, Services, activation_dbus};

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

    fn services(&self) -> Option<&dyn Services> {
        Some(self)
    }
}

/// Le script du service dans `/etc/init.d` (relevé sur Artix, OpenRC 0.64).
fn script(s: Service) -> &'static str {
    match s {
        Service::Avahi => "avahi-daemon",
        Service::RustDesk => "rustdesk",
        Service::Firewalld => "firewalld",
        Service::Ufw => "ufw",
        Service::Nftables => "nftables",
        Service::Iptables => "iptables",
    }
}

/// Son lien dans le niveau `default` : présent, il part au démarrage.
fn niveau(s: Service) -> String {
    format!("/etc/runlevels/default/{}", script(s))
}

impl Services for OpenRc {
    fn installe(&self, s: Service) -> Commande {
        Commande::new("test", ["-e", &format!("/etc/init.d/{}", script(s))])
    }

    fn actif(&self, s: Service) -> Commande {
        Commande::new("rc-service", [script(s), "status"])
    }

    fn au_demarrage(&self, s: Service) -> Commande {
        Commande::new("test", ["-e", &niveau(s)])
    }

    fn activer(&self, s: Service) -> Vec<Commande> {
        vec![
            Commande::new("rc-update", ["add", script(s), "default"]),
            Commande::new("rc-service", ["--ifstopped", script(s), "start"]),
        ]
    }

    fn couper(&self, s: Service) -> Vec<Commande> {
        vec![
            Commande::new("rc-service", ["--ifstarted", script(s), "stop"]),
            // Ce que fait `rc-update del`, qui échoue quand le service n'y
            // était déjà plus.
            Commande::new("rm", ["-f", &niveau(s)]),
        ]
    }
}
