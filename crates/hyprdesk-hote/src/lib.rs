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
    /// Le gestionnaire de connexion de la machine, si l'on sait le lire et en
    /// changer.
    fn connexion(&self) -> Option<&dyn Connexion>;
    /// Les services que hyprdesk pose lui-même au démarrage de la machine.
    fn demarrage(&self) -> Option<&dyn Demarrage>;
    /// hyprdesk y met-il son écran de connexion ?
    fn pose_l_ecran_de_connexion(&self) -> bool {
        self.connexion().is_some()
    }
    /// Une session ouverte par PAM a-t-elle déjà son bus D-Bus ? Sinon, c'est
    /// à l'écran de connexion de le lancer.
    fn ouvre_un_bus(&self) -> bool {
        false
    }
    /// Y garde-t-il le pilote de la carte graphique au démarrage ?
    fn garde_le_pilote(&self) -> bool {
        self.demarrage().is_some()
    }
    /// Où lire les messages du noyau, pour un message d'erreur.
    fn messages_du_noyau(&self) -> &'static str {
        "dmesg"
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

/// Le gestionnaire de connexion que hyprdesk met à la place d'un autre.
pub const GREETD: &str = "greetd";
/// Les autres, dans l'ordre où l'on y revient quand celui d'avant est inconnu.
pub const COURANTS: [&str; 4] = ["gdm", "sddm", "lightdm", "ly"];

/// Le gestionnaire de connexion. Chacun porte le nom que l'hôte lui donne
/// (`gdm.service`, `gdm`) ; [`nom_court`] les rend comparables. Les bascules
/// valent pour le prochain démarrage : la session en cours ne bouge pas.
pub trait Connexion {
    /// Le nom qu'a ici `court` (`gdm`).
    fn nom(&self, court: &str) -> String;
    /// Celui qui part au démarrage, lu sous `racine`.
    fn en_place(&self, racine: &Path) -> Option<String>;
    fn installe(&self, dm: &str) -> Commande;
    fn actif(&self, dm: &str) -> Commande;
    /// greetd à la place d'`ancien`. Chaque commande doit réussir.
    fn prendre(&self, ancien: Option<&str>) -> Vec<Commande>;
    /// `dm` à la place de greetd. `dm` est posé par la première commande, qui
    /// doit réussir ; les suivantes retirent greetd, au mieux : la machine ne
    /// reste jamais sans écran de connexion.
    fn rendre(&self, dm: &str) -> Vec<Commande>;
    /// greetd retiré sans rien à sa place : `None` si la machine n'a pas de
    /// console où se connecter, lu sous `racine`.
    fn rendre_la_console(&self, racine: &Path) -> Option<Vec<Commande>>;
    /// Le terminal virtuel de greetd : `voulu` s'il est libre.
    fn terminal(&self, racine: &Path, voulu: Option<i64>) -> i64;
    /// Le service de greetd, à écrire avant [`Connexion::prendre`] quand la
    /// machine n'en a pas, lu sous `racine`.
    fn service_de_greetd(&self, _racine: &Path) -> Option<Fichier> {
        None
    }
}

/// `gdm` pour `gdm.service` comme pour `gdm`.
pub fn nom_court(dm: &str) -> &str {
    dm.trim_end_matches(".service")
}

/// Un service à hyprdesk : un programme lancé une fois au démarrage, les
/// pilotes chargés, avant l'écran de connexion.
#[derive(Debug, Clone)]
pub struct ServiceDemarrage {
    /// `hyprdesk-gpu`.
    pub nom: &'static str,
    /// Qui a écrit le fichier, en commentaire.
    pub origine: &'static str,
    pub description: &'static str,
    /// Le programme (chemin entier) et ses arguments.
    pub commande: String,
    /// Sans ce fichier, rien n'est lancé.
    pub si_fichier: &'static str,
}

/// Un fichier à écrire tel quel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fichier {
    pub chemin: String,
    pub contenu: String,
    pub mode: u32,
}

/// Les services de hyprdesk au démarrage de la machine.
pub trait Demarrage {
    fn fichier(&self, s: &ServiceDemarrage) -> Fichier;
    /// Une fois le fichier écrit. Chaque commande doit réussir.
    fn poser(&self, s: &ServiceDemarrage) -> Vec<Commande>;
    /// Avant d'effacer le fichier, au mieux.
    fn avant_retrait(&self, s: &ServiceDemarrage) -> Vec<Commande>;
    /// Après, au mieux.
    fn apres_retrait(&self) -> Vec<Commande>;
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
    }

    fn lignes(v: Vec<Commande>) -> Vec<String> {
        v.iter().map(ligne).collect()
    }

    /// Une racine d'essai, effacée à la fin.
    struct Racine(std::path::PathBuf);
    impl Racine {
        fn new(nom: &str) -> Racine {
            let d = std::env::temp_dir().join(format!("hyprdesk-{nom}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).unwrap();
            Racine(d)
        }
        fn ecrire(&self, chemin: &str, contenu: &str) {
            let p = self.0.join(chemin);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, contenu).unwrap();
        }
    }
    impl Drop for Racine {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Les deux fonctions s'ouvrent l'une sans l'autre ; un hôte qui en ouvre
    /// une sait la servir.
    #[test]
    fn ce_que_chaque_hote_pose() {
        for h in HOTES {
            let (ecran, pilote) = match h.id() {
                "systemd" => (true, true),
                "openrc" => (true, true),
                _ => (false, false),
            };
            assert_eq!(h.pose_l_ecran_de_connexion(), ecran, "{}", h.id());
            assert_eq!(h.garde_le_pilote(), pilote, "{}", h.id());
            assert_eq!(h.ouvre_un_bus(), h.id() == "systemd");
        }
        assert!(aucun::Aucun.connexion().is_none());
        assert!(aucun::Aucun.demarrage().is_none());
    }

    /// Les commandes d'avant MLG-653, à l'identique.
    #[test]
    fn connexion_par_systemd() {
        let c = systemd::Systemd.connexion().unwrap();
        assert_eq!(c.nom("gdm"), "gdm.service");
        assert_eq!(
            ligne(&c.installe("gdm.service")),
            "systemctl cat -- gdm.service"
        );
        assert_eq!(
            ligne(&c.actif("gdm.service")),
            "systemctl is-active --quiet gdm.service"
        );
        assert_eq!(
            lignes(c.prendre(Some("gdm.service"))),
            [
                "systemctl disable gdm.service",
                "systemctl enable greetd.service"
            ]
        );
        assert_eq!(lignes(c.prendre(None)), ["systemctl enable greetd.service"]);
        assert_eq!(
            lignes(c.rendre("gdm.service")),
            [
                "systemctl enable --force gdm.service",
                "systemctl disable greetd.service"
            ]
        );
        let r = Racine::new("connexion-systemd");
        assert_eq!(c.en_place(&r.0), None);
        // greetd.service y écarte lui-même la console de son terminal.
        assert_eq!(c.terminal(&r.0, None), 1);
        assert_eq!(c.terminal(&r.0, Some(2)), 2);
        assert!(c.rendre_la_console(&r.0).is_none());
        assert!(c.service_de_greetd(&r.0).is_none());
        std::fs::create_dir_all(r.0.join("etc/systemd/system")).unwrap();
        std::os::unix::fs::symlink(
            "/usr/lib/systemd/system/gdm.service",
            r.0.join("etc/systemd/system/display-manager.service"),
        )
        .unwrap();
        assert_eq!(c.en_place(&r.0).as_deref(), Some("gdm.service"));
        assert_eq!(nom_court("gdm.service"), "gdm");
        assert_eq!(nom_court("gdm"), "gdm");
    }

    /// Artix, Alpine : un script par gestionnaire (relevés sur Artix).
    #[test]
    fn connexion_par_openrc() {
        let r = Racine::new("connexion-openrc");
        let c = openrc::connexion_sous(&r.0);
        assert_eq!(c.nom("gdm"), "gdm");
        assert_eq!(c.en_place(&r.0), None);
        let dm = "depend() {\n    need localmount\n    provide xdm display-manager\n}\n";
        for (nom, texte) in [
            ("sshd", "depend() {\n\tprovide sshd\n}\n"),
            // Nommé dans un commentaire ou un ordre : pas un gestionnaire.
            (
                "autre",
                "# provide display-manager\nbefore display-manager\n",
            ),
            ("greetd", dm),
            ("monecran", dm),
        ] {
            r.ecrire(&format!("etc/init.d/{nom}"), texte);
        }
        // Installé mais hors du niveau : il ne part pas au démarrage.
        assert_eq!(c.en_place(&r.0), None);
        for nom in ["autre", "greetd", "sshd"] {
            r.ecrire(&format!("etc/runlevels/default/{nom}"), "");
        }
        assert_eq!(c.en_place(&r.0).as_deref(), Some("greetd"));
        // Bascule restée à mi-chemin : l'autre est rendu, pour être retiré.
        r.ecrire("etc/runlevels/default/monecran", "");
        assert_eq!(c.en_place(&r.0).as_deref(), Some("monecran"));
        // Sans console, greetd ne part pas seul ; avec, il rend la main.
        assert!(c.rendre_la_console(&r.0).is_none());
        assert_eq!(c.terminal(&r.0, Some(1)), 1);
        for n in [1, 2, 7] {
            r.ecrire(&format!("etc/runlevels/default/agetty.tty{n}"), "");
        }
        assert_eq!(
            lignes(c.rendre_la_console(&r.0).unwrap()),
            ["rm -f /etc/runlevels/default/greetd"]
        );
        // Un terminal pris par une console n'est pas pour greetd.
        assert_eq!(c.terminal(&r.0, Some(1)), 8);
        assert_eq!(c.terminal(&r.0, Some(3)), 3);
        assert_eq!(c.terminal(&r.0, None), 8);
        // Celui de la distribution est gardé ; sans lui, le nôtre, reconnu
        // ensuite comme gestionnaire de connexion.
        assert!(c.service_de_greetd(&r.0).is_none());
        std::fs::remove_file(r.0.join("etc/init.d/greetd")).unwrap();
        let f = c.service_de_greetd(&r.0).unwrap();
        assert_eq!((f.chemin.as_str(), f.mode), ("/etc/init.d/greetd", 0o755));
        assert!(openrc::se_declare(&f.contenu));
        assert_eq!(ligne(&c.installe("gdm")), "test -e /etc/init.d/gdm");
        assert_eq!(ligne(&c.actif("gdm")), "rc-service gdm status");
        // Le nouveau d'abord : jamais sans écran de connexion.
        assert_eq!(
            lignes(c.prendre(Some("gdm"))),
            [
                "rc-update add greetd default",
                "rm -f /etc/runlevels/default/gdm"
            ]
        );
        assert_eq!(lignes(c.prendre(None)), ["rc-update add greetd default"]);
        assert_eq!(
            lignes(c.rendre("gdm")),
            [
                "rc-update add gdm default",
                "rm -f /etc/runlevels/default/greetd"
            ]
        );
    }

    /// Gentoo : un seul script, réglé par `DISPLAYMANAGER`.
    #[test]
    fn connexion_par_openrc_gentoo() {
        let r = Racine::new("connexion-gentoo");
        r.ecrire("etc/init.d/display-manager", "");
        r.ecrire(
            "etc/conf.d/display-manager",
            "CHECKVT=7\n#DISPLAYMANAGER=\"xdm\"\nDISPLAYMANAGER=\"GDM\" # le mien\n",
        );
        let c = openrc::connexion_sous(&r.0);
        assert_eq!(c.en_place(&r.0), None, "hors du niveau");
        r.ecrire("etc/runlevels/default/display-manager", "");
        assert_eq!(c.en_place(&r.0).as_deref(), Some("gdm"));
        let pose = |dm: &str| {
            format!(
                "sed -i s/^[[:space:]]*DISPLAYMANAGER=.*/DISPLAYMANAGER=\"{dm}\"/ /etc/conf.d/display-manager"
            )
        };
        assert_eq!(
            lignes(c.prendre(Some("gdm"))),
            [
                pose("greetd"),
                "rc-update add display-manager default".to_string()
            ]
        );
        assert_eq!(lignes(c.rendre("gdm")), [pose("gdm")]);
        // Consoles tenues par init (Gentoo, Alpine).
        assert!(c.rendre_la_console(&r.0).is_none());
        r.ecrire(
            "etc/inittab",
            "c1:12345:respawn:/sbin/agetty 38400 tty1 linux\n\
             #c7:12345:respawn:/sbin/agetty 38400 tty7 linux\n\
             tty2::respawn:/sbin/getty 38400 tty2\n",
        );
        assert_eq!(
            lignes(c.rendre_la_console(&r.0).unwrap()),
            ["rm -f /etc/runlevels/default/display-manager"]
        );
        assert_eq!(c.terminal(&r.0, Some(1)), 7);
        assert_eq!(c.terminal(&r.0, Some(2)), 7);
        // La commande, sur le fichier d'essai.
        let conf = r.0.join("etc/conf.d/display-manager");
        let mut sed = c.prendre(None).remove(0);
        *sed.arguments.last_mut().unwrap() = conf.display().to_string();
        assert!(sed.réussit());
        assert_eq!(c.en_place(&r.0).as_deref(), Some("greetd"));
        // Une valeur qui n'est pas un nom n'est pas rendue.
        r.ecrire("etc/conf.d/display-manager", "DISPLAYMANAGER=\"a/b\"\n");
        assert_eq!(c.en_place(&r.0), None);
    }

    fn service_d_essai() -> ServiceDemarrage {
        ServiceDemarrage {
            nom: "hyprdesk-essai",
            origine: "Écrit par hyprdesk.",
            description: "hyprdesk : essai",
            commande: "/usr/bin/hyprdesk-helper gpu boot".into(),
            si_fichier: "/etc/hyprdesk/essai",
        }
    }

    #[test]
    fn demarrage_par_systemd() {
        let s = service_d_essai();
        let d = systemd::Systemd.demarrage().unwrap();
        let f = d.fichier(&s);
        assert_eq!(f.chemin, "/etc/systemd/system/hyprdesk-essai.service");
        assert_eq!(f.mode, 0o644);
        assert_eq!(
            f.contenu,
            "# Écrit par hyprdesk.\n\
             [Unit]\n\
             Description=hyprdesk : essai\n\
             After=systemd-modules-load.service systemd-udev-settle.service\n\
             Before=display-manager.service greetd.service\n\
             ConditionPathExists=/etc/hyprdesk/essai\n\
             \n\
             [Service]\n\
             Type=oneshot\n\
             ExecStart=/usr/bin/hyprdesk-helper gpu boot\n\
             \n\
             [Install]\n\
             WantedBy=multi-user.target\n"
        );
        assert_eq!(
            lignes(d.poser(&s)),
            [
                "systemctl daemon-reload",
                "systemctl enable hyprdesk-essai.service"
            ]
        );
        assert_eq!(
            lignes(d.avant_retrait(&s)),
            ["systemctl disable hyprdesk-essai.service"]
        );
        assert_eq!(lignes(d.apres_retrait()), ["systemctl daemon-reload"]);
    }

    #[test]
    fn demarrage_par_openrc() {
        let s = service_d_essai();
        let d = openrc::OpenRc.demarrage().unwrap();
        let f = d.fichier(&s);
        assert_eq!(f.chemin, "/etc/init.d/hyprdesk-essai");
        assert_eq!(f.mode, 0o755, "OpenRC ne lance qu'un script exécutable");
        assert!(f.contenu.starts_with("#!/sbin/openrc-run\n"));
        assert!(f.contenu.contains("\tbefore display-manager "));
        assert!(
            f.contenu
                .contains("\t[ -e /etc/hyprdesk/essai ] || return 0\n")
        );
        // Le script est du shell valable.
        let r = Racine::new("demarrage-openrc");
        r.ecrire("script", &f.contenu);
        assert!(Commande::new("sh", ["-n", r.0.join("script").to_str().unwrap()]).réussit());
        assert_eq!(
            lignes(d.poser(&s)),
            ["rc-update add hyprdesk-essai default"]
        );
        assert_eq!(
            lignes(d.avant_retrait(&s)),
            ["rm -f /etc/runlevels/default/hyprdesk-essai"]
        );
        assert!(d.apres_retrait().is_empty());
    }
}
