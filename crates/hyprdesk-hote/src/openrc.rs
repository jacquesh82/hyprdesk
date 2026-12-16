//! OpenRC. Ses services d'utilisateur (0.60) ne servent à aucun des
//! programmes que hyprdesk pilote : ils sont traités comme absents.

use crate::{
    COURANTS, Commande, Connexion, Demarrage, Fichier, GREETD, Hote, Service, ServiceDemarrage,
    ServiceUtilisateur, Services, activation_dbus,
};
use std::path::Path;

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

    fn connexion(&self) -> Option<&dyn Connexion> {
        Some(connexion_sous(Path::new("/")))
    }

    fn demarrage(&self) -> Option<&dyn Demarrage> {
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

/// Le lien d'un script dans le niveau `default` : présent, il part au
/// démarrage.
fn niveau(script: &str) -> String {
    format!("/etc/runlevels/default/{script}")
}

fn ajouter(script: &str) -> Commande {
    Commande::new("rc-update", ["add", script, "default"])
}

/// Ce que fait `rc-update del`, qui échoue quand le script n'y était déjà plus.
fn enlever(script: &str) -> Commande {
    Commande::new("rm", ["-f", &niveau(script)])
}

impl Services for OpenRc {
    fn installe(&self, s: Service) -> Commande {
        Commande::new("test", ["-e", &format!("/etc/init.d/{}", script(s))])
    }

    fn actif(&self, s: Service) -> Commande {
        Commande::new("rc-service", [script(s), "status"])
    }

    fn au_demarrage(&self, s: Service) -> Commande {
        Commande::new("test", ["-e", &niveau(script(s))])
    }

    fn activer(&self, s: Service) -> Vec<Commande> {
        vec![
            ajouter(script(s)),
            Commande::new("rc-service", ["--ifstopped", script(s), "start"]),
        ]
    }

    fn couper(&self, s: Service) -> Vec<Commande> {
        vec![
            Commande::new("rc-service", ["--ifstarted", script(s), "stop"]),
            enlever(script(s)),
        ]
    }
}

/// Artix, Alpine : chaque gestionnaire de connexion a son script.
struct UnScriptChacun;

/// Gentoo (`gui-libs/display-manager-init`) : un script `display-manager` pour
/// tous, qui lance celui que nomme `DISPLAYMANAGER`.
struct UnScriptPourTous;

const COMMUN: &str = "display-manager";
const REGLAGE: &str = "/etc/conf.d/display-manager";

/// La convention que `racine` suit.
pub(crate) fn connexion_sous(racine: &Path) -> &'static dyn Connexion {
    if racine.join("etc/init.d").join(COMMUN).exists() {
        &UnScriptPourTous
    } else {
        &UnScriptChacun
    }
}

/// Le script se déclare gestionnaire de connexion (`provide display-manager`).
fn se_declare(texte: &str) -> bool {
    texte.lines().any(|l| {
        let mut mots = l.split_whitespace();
        mots.next() == Some("provide") && mots.any(|m| m == COMMUN)
    })
}

impl Connexion for UnScriptChacun {
    fn nom(&self, court: &str) -> String {
        court.to_string()
    }

    /// Deux à la fois, après une bascule interrompue : celui qui n'est pas
    /// greetd, pour que la bascule suivante le retire.
    fn en_place(&self, racine: &Path) -> Option<String> {
        let mut noms: Vec<String> = std::fs::read_dir(racine.join("etc/runlevels/default"))
            .ok()?
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| {
                n == GREETD
                    || COURANTS.contains(&n.as_str())
                    || std::fs::read_to_string(racine.join("etc/init.d").join(n))
                        .is_ok_and(|t| se_declare(&t))
            })
            .collect();
        noms.sort_by_key(|n| (n == GREETD, n.clone()));
        noms.into_iter().next()
    }

    fn installe(&self, dm: &str) -> Commande {
        Commande::new("test", ["-e", &format!("/etc/init.d/{dm}")])
    }

    fn actif(&self, dm: &str) -> Commande {
        Commande::new("rc-service", [dm, "status"])
    }

    fn prendre(&self, ancien: Option<&str>) -> Vec<Commande> {
        [ajouter(GREETD)]
            .into_iter()
            .chain(ancien.map(enlever))
            .collect()
    }

    fn rendre(&self, dm: &str) -> Vec<Commande> {
        vec![ajouter(dm), enlever(GREETD)]
    }
}

/// La ligne `DISPLAYMANAGER` du réglage. `dm` est un nom relu par
/// [`Connexion::en_place`] ou trouvé installé.
fn regler(dm: &str) -> Commande {
    Commande::new(
        "sed",
        [
            "-i",
            &format!("s/^[[:space:]]*DISPLAYMANAGER=.*/DISPLAYMANAGER=\"{dm}\"/"),
            REGLAGE,
        ],
    )
}

impl Connexion for UnScriptPourTous {
    fn nom(&self, court: &str) -> String {
        court.to_string()
    }

    fn en_place(&self, racine: &Path) -> Option<String> {
        let sous = |p: &str| racine.join(p.trim_start_matches('/'));
        if std::fs::symlink_metadata(sous(&niveau(COMMUN))).is_err() {
            return None;
        }
        let texte = std::fs::read_to_string(sous(REGLAGE)).ok()?;
        let valeur = texte
            .lines()
            .filter_map(|l| l.trim_start().strip_prefix("DISPLAYMANAGER="))
            .next_back()?;
        let nom = valeur
            .split('#')
            .next()?
            .trim()
            .trim_matches(['"', '\''])
            .to_lowercase();
        let sur = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
        (!nom.is_empty() && nom.chars().all(sur)).then_some(nom)
    }

    fn installe(&self, dm: &str) -> Commande {
        Commande::new(
            "test",
            [
                "-x",
                &format!("/usr/bin/{dm}"),
                "-o",
                "-x",
                &format!("/usr/sbin/{dm}"),
            ],
        )
    }

    /// Le script commun ne dit pas lequel tourne : son fichier de PID, oui.
    fn actif(&self, dm: &str) -> Commande {
        Commande::new(
            "test",
            [
                "-e",
                &format!("/run/{dm}.pid"),
                "-o",
                "-e",
                &format!("/run/{dm}/{dm}.pid"),
            ],
        )
    }

    fn prendre(&self, _ancien: Option<&str>) -> Vec<Commande> {
        vec![regler(GREETD), ajouter(COMMUN)]
    }

    fn rendre(&self, dm: &str) -> Vec<Commande> {
        vec![regler(dm)]
    }
}

impl Demarrage for OpenRc {
    fn fichier(&self, s: &ServiceDemarrage) -> Fichier {
        Fichier {
            chemin: format!("/etc/init.d/{}", s.nom),
            contenu: format!(
                "#!/sbin/openrc-run\n\
                 # {}\n\
                 \n\
                 description=\"{}\"\n\
                 \n\
                 depend() {{\n\
                 \tneed localmount\n\
                 \tafter modules udev-settle\n\
                 \tbefore display-manager greetd\n\
                 }}\n\
                 \n\
                 start() {{\n\
                 \t[ -e {} ] || return 0\n\
                 \tebegin \"$description\"\n\
                 \t{}\n\
                 \teend $?\n\
                 }}\n",
                s.origine, s.description, s.si_fichier, s.commande
            ),
            mode: 0o755,
        }
    }

    fn poser(&self, s: &ServiceDemarrage) -> Vec<Commande> {
        vec![ajouter(s.nom)]
    }

    fn avant_retrait(&self, s: &ServiceDemarrage) -> Vec<Commande> {
        vec![enlever(s.nom)]
    }

    fn apres_retrait(&self) -> Vec<Commande> {
        Vec::new()
    }
}
