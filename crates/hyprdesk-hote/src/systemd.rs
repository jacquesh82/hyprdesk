//! systemd.

use crate::{Commande, Hote, Service, ServiceUtilisateur, Services, activation_dbus};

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

    fn services(&self) -> Option<&dyn Services> {
        Some(self)
    }

    fn pose_au_demarrage(&self) -> bool {
        true
    }
}

fn unité(s: Service) -> &'static str {
    match s {
        Service::Avahi => "avahi-daemon.service",
        Service::RustDesk => "rustdesk.service",
        Service::Firewalld => "firewalld.service",
        Service::Ufw => "ufw.service",
        Service::Nftables => "nftables.service",
        Service::Iptables => "iptables.service",
    }
}

impl Services for Systemd {
    fn installe(&self, s: Service) -> Commande {
        Commande::new("systemctl", ["cat", unité(s)])
    }

    fn actif(&self, s: Service) -> Commande {
        Commande::new("systemctl", ["is-active", "--quiet", unité(s)])
    }

    fn au_demarrage(&self, s: Service) -> Commande {
        Commande::new("systemctl", ["is-enabled", "--quiet", unité(s)])
    }

    fn activer(&self, s: Service) -> Vec<Commande> {
        vec![Commande::new("systemctl", ["enable", "--now", unité(s)])]
    }

    fn couper(&self, s: Service) -> Vec<Commande> {
        vec![Commande::new("systemctl", ["disable", "--now", unité(s)])]
    }
}

impl ServiceUtilisateur for Systemd {
    fn actif(&self, service: &str) -> Commande {
        utilisateur(&["is-active", "--quiet", service])
    }

    fn couper(&self, service: &str) -> Commande {
        utilisateur(&["disable", "--now", service])
    }

    fn appel(&self, arguments: &[&str]) -> Commande {
        utilisateur(arguments)
    }
}

fn utilisateur(arguments: &[&str]) -> Commande {
    Commande::new("systemctl", ["--user"].iter().chain(arguments))
}
