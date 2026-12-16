//! Le système hôte, derrière une seule interface (MLG-626).
//!
//! hyprdesk ne connaît aucun système d'init : il se supervise lui-même, et
//! parle à logind ou elogind par D-Bus. Reste ce qui appartient à la machine
//! ou à d'autres programmes : transmettre les variables de la session, piloter
//! les services d'autres que lui. Chaque init a ici son fichier ; en prendre un
//! autre en charge, c'est en ajouter un.
//!
//! Les commandes sont rendues comme des données, jamais lancées ici : le
//! helper root les met dans son plan, Réglages les affiche, et les tests
//! vérifient OpenRC depuis un poste systemd.

mod aucun;
mod openrc;
mod systemd;

use std::path::Path;
use std::sync::OnceLock;

/// Un programme et ses arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Commande {
    pub programme: &'static str,
    pub arguments: Vec<String>,
}

impl Commande {
    fn new<S: AsRef<str>>(
        programme: &'static str,
        arguments: impl IntoIterator<Item = S>,
    ) -> Commande {
        Commande {
            programme,
            arguments: arguments
                .into_iter()
                .map(|a| a.as_ref().to_string())
                .collect(),
        }
    }

    /// À lancer tel quel ; l'appelant choisit quoi faire des sorties.
    pub fn préparer(&self) -> std::process::Command {
        let mut c = std::process::Command::new(self.programme);
        c.args(&self.arguments);
        c
    }

    /// Lancée sans rien montrer : a-t-elle réussi ? Pour les questions
    /// (« tourne-t-il ? »), jamais pour les gestes.
    pub fn réussit(&self) -> bool {
        use std::process::Stdio;
        self.préparer()
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    }
}

/// Un service de la machine que hyprdesk regarde ou pilote. Chaque hôte lui
/// donne le nom qu'il a chez lui.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Service {
    Avahi,
    RustDesk,
    Firewalld,
    Ufw,
    Nftables,
    Iptables,
}

/// Ce que hyprdesk demande au système hôte.
pub trait Hote: Sync {
    /// Le mot de [`VARIABLE`], pour doctor et les essais.
    fn id(&self) -> &'static str;
    /// Donne ces variables de la session aux programmes que D-Bus démarre.
    fn transmettre(&self, variables: &[&str]) -> Commande;
    /// Les services de la machine, si l'on sait les piloter.
    fn services(&self) -> Option<&dyn Services>;
    /// Les services de l'utilisateur, si l'hôte en a.
    fn service_utilisateur(&self) -> Option<&dyn ServiceUtilisateur>;
    /// hyprdesk sait-il poser ses propres services au démarrage de la machine
    /// (écran de connexion, choix de la carte graphique) ?
    fn pose_au_demarrage(&self) -> bool {
        false
    }
}

/// Les services de la machine. Les trois questions se lisent au code de
/// sortie ; les gestes demandent root.
pub trait Services {
    fn installe(&self, s: Service) -> Commande;
    fn actif(&self, s: Service) -> Commande;
    fn au_demarrage(&self, s: Service) -> Commande;
    /// Allume le service, maintenant et au démarrage.
    fn activer(&self, s: Service) -> Vec<Commande>;
    /// L'éteint, maintenant et au démarrage.
    fn couper(&self, s: Service) -> Vec<Commande>;
}

/// Les services de l'utilisateur tenus par l'hôte, ceux d'autres programmes
/// ou les anciennes unités de hyprdesk.
pub trait ServiceUtilisateur {
    /// Réussit si le service tourne.
    fn actif(&self, service: &str) -> Commande;
    /// Arrête le service, et ne le lance plus à l'ouverture de la session.
    fn couper(&self, service: &str) -> Commande;
    /// Une demande au gestionnaire, dans ses mots à lui (`stop x.service`) :
    /// qui l'emploie lit ou règle les unités de ce gestionnaire.
    fn appel(&self, arguments: &[&str]) -> Commande;
}

/// Force l'hôte pour un essai : `systemd`, `openrc` ou `aucun`.
pub const VARIABLE: &str = "HYPRDESK_HOTE";

static HOTES: [&dyn Hote; 3] = [&systemd::Systemd, &openrc::OpenRc, &aucun::Aucun];

/// L'hôte de ce poste, détecté une fois.
pub fn hote() -> &'static dyn Hote {
    static HOTE: OnceLock<&'static dyn Hote> = OnceLock::new();
    *HOTE.get_or_init(|| {
        let voulu = std::env::var(VARIABLE).ok();
        choisir(voulu.as_deref(), Path::new("/"))
    })
}

/// L'hôte que la machine montre, sans égard à [`VARIABLE`] : pour le helper
/// root, qui ne se laisse pas guider par l'environnement.
pub fn hote_de_la_machine() -> &'static dyn Hote {
    choisir(None, Path::new("/"))
}

/// Un hôte par son mot, pour les tests.
pub fn par_id(id: &str) -> Option<&'static dyn Hote> {
    HOTES.into_iter().find(|h| h.id() == id)
}

/// L'hôte `voulu` s'il est connu, sinon celui que `racine` montre.
fn choisir(voulu: Option<&str>, racine: &Path) -> &'static dyn Hote {
    if let Some(h) = voulu.and_then(par_id) {
        return h;
    }
    if racine.join("run/systemd/system").is_dir() {
        &systemd::Systemd
    } else if racine.join("run/openrc").is_dir() {
        &openrc::OpenRc
    } else {
        &aucun::Aucun
    }
}

/// `dbus-update-activation-environment`, avec ou sans transmission à l'hôte.
fn activation_dbus(options: &[&str], variables: &[&str]) -> Commande {
    Commande::new(
        "dbus-update-activation-environment",
        options.iter().chain(variables),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ligne(c: &Commande) -> String {
        format!("{} {}", c.programme, c.arguments.join(" "))
    }

    #[test]
    fn hote_choisi() {
        let racine = std::env::temp_dir().join(format!("hyprdesk-hote-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&racine);
        assert_eq!(choisir(None, &racine).id(), "aucun");
        std::fs::create_dir_all(racine.join("run/openrc")).unwrap();
        assert_eq!(choisir(None, &racine).id(), "openrc");
        std::fs::create_dir_all(racine.join("run/systemd/system")).unwrap();
        assert_eq!(choisir(None, &racine).id(), "systemd");
        // Forcé, ou mot inconnu.
        assert_eq!(choisir(Some("openrc"), &racine).id(), "openrc");
        assert_eq!(choisir(Some("runit"), &racine).id(), "systemd");
        let _ = std::fs::remove_dir_all(&racine);
    }

    #[test]
    fn variables_transmises() {
        let v = ["WAYLAND_DISPLAY", "HYPRLAND_INSTANCE_SIGNATURE"];
        assert_eq!(
            ligne(&systemd::Systemd.transmettre(&v)),
            "dbus-update-activation-environment --systemd WAYLAND_DISPLAY HYPRLAND_INSTANCE_SIGNATURE"
        );
        for h in [&openrc::OpenRc as &dyn Hote, &aucun::Aucun] {
            assert_eq!(
                ligne(&h.transmettre(&v)),
                "dbus-update-activation-environment WAYLAND_DISPLAY HYPRLAND_INSTANCE_SIGNATURE"
            );
        }
    }

    #[test]
    fn services_de_l_utilisateur() {
        let s = systemd::Systemd.service_utilisateur().unwrap();
        assert_eq!(
            ligne(&s.couper("x.service")),
            "systemctl --user disable --now x.service"
        );
        assert_eq!(
            ligne(&s.actif("x.service")),
            "systemctl --user is-active --quiet x.service"
        );
        assert!(openrc::OpenRc.service_utilisateur().is_none());
        assert!(aucun::Aucun.service_utilisateur().is_none());
    }

    #[test]
    fn services_de_la_machine() {
        let lignes = |v: Vec<Commande>| v.iter().map(ligne).collect::<Vec<_>>();
        let s = systemd::Systemd.services().unwrap();
        assert_eq!(
            ligne(&s.actif(Service::Ufw)),
            "systemctl is-active --quiet ufw.service"
        );
        assert_eq!(
            lignes(s.activer(Service::Avahi)),
            ["systemctl enable --now avahi-daemon.service"]
        );
        assert_eq!(
            lignes(s.couper(Service::RustDesk)),
            ["systemctl disable --now rustdesk.service"]
        );
        let o = openrc::OpenRc.services().unwrap();
        assert_eq!(
            ligne(&o.installe(Service::Avahi)),
            "test -e /etc/init.d/avahi-daemon"
        );
        assert_eq!(
            ligne(&o.actif(Service::Avahi)),
            "rc-service avahi-daemon status"
        );
        assert_eq!(
            ligne(&o.au_demarrage(Service::RustDesk)),
            "test -e /etc/runlevels/default/rustdesk"
        );
        assert_eq!(
            lignes(o.activer(Service::RustDesk)),
            [
                "rc-update add rustdesk default",
                "rc-service --ifstopped rustdesk start"
            ]
        );
        assert_eq!(
            lignes(o.couper(Service::RustDesk)),
            [
                "rc-service --ifstarted rustdesk stop",
                "rm -f /etc/runlevels/default/rustdesk"
            ]
        );
        assert!(aucun::Aucun.services().is_none());
        assert!(systemd::Systemd.pose_au_demarrage());
        assert!(!openrc::OpenRc.pose_au_demarrage());
    }
}
