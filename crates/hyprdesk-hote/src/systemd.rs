//! systemd.

use crate::{
    Commande, Connexion, Demarrage, Fichier, GREETD, Hote, Service, ServiceDemarrage,
    ServiceUtilisateur, Services, activation_dbus,
};
use std::path::Path;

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

    fn connexion(&self) -> Option<&dyn Connexion> {
        Some(self)
    }

    fn demarrage(&self) -> Option<&dyn Demarrage> {
        Some(self)
    }

    /// Celui de `user@.service`.
    fn ouvre_un_bus(&self) -> bool {
        true
    }

    fn messages_du_noyau(&self) -> &'static str {
        "journalctl -k"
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

/// Alias du gestionnaire de connexion activé.
const LIEN: &str = "etc/systemd/system/display-manager.service";

impl Connexion for Systemd {
    fn nom(&self, court: &str) -> String {
        format!("{court}.service")
    }

    fn en_place(&self, racine: &Path) -> Option<String> {
        std::fs::read_link(racine.join(LIEN))
            .ok()?
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
    }

    fn installe(&self, dm: &str) -> Commande {
        Commande::new("systemctl", ["cat", "--", dm])
    }

    fn actif(&self, dm: &str) -> Commande {
        Commande::new("systemctl", ["is-active", "--quiet", dm])
    }

    /// L'ancien d'abord : il tient l'alias, qu'`enable` ne prend pas de force.
    fn prendre(&self, ancien: Option<&str>) -> Vec<Commande> {
        ancien
            .map(|dm| Commande::new("systemctl", ["disable", dm]))
            .into_iter()
            .chain([Commande::new("systemctl", ["enable", &self.nom(GREETD)])])
            .collect()
    }

    fn rendre(&self, dm: &str) -> Vec<Commande> {
        vec![
            // `--force` : l'alias passe de greetd à `dm`.
            Commande::new("systemctl", ["enable", "--force", dm]),
            Commande::new("systemctl", ["disable", &self.nom(GREETD)]),
        ]
    }

    /// Rien ne dit ici qu'une console attend : refusé, comme avant.
    fn rendre_la_console(&self, _racine: &Path) -> Option<Vec<Commande>> {
        None
    }

    /// `greetd.service` écarte lui-même la console du tty1.
    fn terminal(&self, _racine: &Path, voulu: Option<i64>) -> i64 {
        voulu.unwrap_or(1)
    }
}

impl Demarrage for Systemd {
    fn fichier(&self, s: &ServiceDemarrage) -> Fichier {
        Fichier {
            chemin: format!("/etc/systemd/system/{}.service", s.nom),
            contenu: format!(
                "# {}\n\
                 [Unit]\n\
                 Description={}\n\
                 After=systemd-modules-load.service systemd-udev-settle.service\n\
                 Before=display-manager.service greetd.service\n\
                 ConditionPathExists={}\n\
                 \n\
                 [Service]\n\
                 Type=oneshot\n\
                 ExecStart={}\n\
                 \n\
                 [Install]\n\
                 WantedBy=multi-user.target\n",
                s.origine, s.description, s.si_fichier, s.commande
            ),
            mode: 0o644,
        }
    }

    fn poser(&self, s: &ServiceDemarrage) -> Vec<Commande> {
        vec![
            Commande::new("systemctl", ["daemon-reload"]),
            Commande::new("systemctl", ["enable", &format!("{}.service", s.nom)]),
        ]
    }

    fn avant_retrait(&self, s: &ServiceDemarrage) -> Vec<Commande> {
        vec![Commande::new(
            "systemctl",
            ["disable", &format!("{}.service", s.nom)],
        )]
    }

    fn apres_retrait(&self) -> Vec<Commande> {
        vec![Commande::new("systemctl", ["daemon-reload"])]
    }
}
