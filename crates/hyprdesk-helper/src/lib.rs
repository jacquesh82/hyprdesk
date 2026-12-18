//! hyprdesk-helper : tout ce que hyprdesk fait en root (MLG-507).
//!
//! Avant, chaque geste d'administration lançait `pkexec` sur l'outil du
//! système (`lpadmin`, `gpasswd`, `paccache`, un script `sh`…), avec
//! l'action générique de polkit (« exécuter un programme en root »). Le
//! helper est un petit binaire sans interface : un verbe par geste, des
//! arguments vérifiés ici même en root (jamais de shell, jamais de chemin
//! fourni par l'utilisateur), et une action polkit par famille de verbes,
//! avec un message qui dit ce qui est demandé.
//!
//! - [`Verb`] : les gestes, leur ligne de commande (`args`) et sa lecture
//!   (`parse`), vérifiée.
//! - [`plan`] : ce que le helper fait pour un verbe (programmes, fichiers).
//! - [`trust`] : le helper à lancer, appartenant à root.
//! - [`client`] : l'appel par pkexec, côté hyprdesk.
//! - [`policy`] : la politique polkit, générée d'après les familles.
//! - [`gpu`] : la bascule du GPU de passthrough (lecture sans root, bascule
//!   et choix du démarrage en root).
//! - [`greeter`] : l'écran de connexion (greetd), configuration et bascule.
//! - [`remote`] : le bureau à distance (RustDesk), service et options.
//! - [`cgroup`] : les cgroups d'une session donnés à son propriétaire.

pub mod cgroup;
pub mod check;
pub mod client;
pub mod gpu;
pub mod greeter;
pub mod plan;
pub mod policy;
pub mod remote;
pub mod trust;

use hyprdesk_i18n::tr;

/// Version du protocole (verbes et arguments) : hyprdesk la lit par
/// `hyprdesk-helper verbs` avant d'appeler, un helper plus ancien n'est pas
/// appelé pour un verbe qu'il ne connaît pas.
pub const PROTOCOL: u32 = 1;

/// Versions de chaque paquet gardées par le ménage du cache (`paccache -k`).
pub const PACKAGE_CACHE_KEEP: u32 = 2;
/// Taille gardée des journaux (`journalctl --vacuum-size`).
pub const JOURNAL_KEEP: &str = "500M";
/// Règle polkit « un seul mot de passe par mise à jour » (MLG-160).
pub const UPDATES_RULE_PATH: &str = "/etc/polkit-1/rules.d/50-hyprdesk-updates.rules";
pub const UPDATES_RULE: &str = include_str!("../../../packaging/polkit/50-hyprdesk-updates.rules");

/// Familles de verbes : premier argument du helper, et une action polkit
/// chacune (`org.freedesktop.policykit.exec.argv1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Family {
    Printer,
    Group,
    Cleanup,
    Locale,
    UpdatesRule,
    /// Bascule du GPU de passthrough et choix du démarrage (phase 2).
    Gpu,
    /// Mise à jour du système par son gestionnaire de paquets (phase 2).
    Updates,
    /// Écran de connexion : greetd, sa configuration, la bascule (phase 3).
    Greeter,
    /// Bureau à distance : RustDesk, son service et ses options (MLG-607).
    Remote,
    /// Cgroups de la session, pour les groupes de HyprPerf sans systemd.
    Cgroup,
}

impl Family {
    pub const ALL: [Family; 10] = [
        Family::Printer,
        Family::Group,
        Family::Cleanup,
        Family::Locale,
        Family::UpdatesRule,
        Family::Gpu,
        Family::Updates,
        Family::Greeter,
        Family::Remote,
        Family::Cgroup,
    ];

    /// Mot de la ligne de commande.
    pub fn word(self) -> &'static str {
        match self {
            Family::Printer => "printer",
            Family::Group => "group",
            Family::Cleanup => "cleanup",
            Family::Locale => "locale",
            Family::UpdatesRule => "updates-rule",
            Family::Gpu => "gpu",
            Family::Updates => "updates",
            Family::Greeter => "greeter",
            Family::Remote => "remote",
            Family::Cgroup => "cgroup",
        }
    }

    pub fn from_word(w: &str) -> Option<Family> {
        Family::ALL.into_iter().find(|f| f.word() == w)
    }
}

/// Un geste d'administration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verb {
    /// Imprimante sans pilote (IPP Everywhere), activée.
    PrinterAdd {
        queue: String,
        uri: String,
        description: String,
    },
    PrinterRemove {
        queue: String,
    },
    /// Reprend (`true`) ou suspend une file.
    PrinterEnable {
        queue: String,
        enable: bool,
    },
    /// Allume Avahi, et au démarrage.
    PrinterDiscovery,
    GroupMember {
        login: String,
        group: String,
        add: bool,
    },
    GroupCreate {
        name: String,
    },
    GroupDelete {
        name: String,
    },
    CleanupPackageCache,
    CleanupJournal,
    /// Ajoute la ligne à `/etc/locale.gen` si elle n'y est pas active, puis
    /// `locale-gen`.
    LocaleGenerate {
        line: String,
    },
    UpdatesRule {
        on: bool,
    },
    /// Bascule le GPU `address` vers `target`, maintenant et/ou aux prochains
    /// démarrages (`persist`).
    GpuApply {
        target: gpu::Target,
        address: String,
        persist: gpu::Persist,
    },
    /// Applique les choix gardés pour le démarrage (service hyprdesk-gpu :
    /// lancé par systemd, pas par pkexec).
    GpuBoot,
    /// Met à jour les paquets du système, sans question.
    UpdatesSystem {
        manager: Manager,
    },
    /// Installe greetd et cage.
    GreeterPackages,
    /// Configure greetd pour l'écran de hyprdesk, d'après le profil préparé
    /// (absent : le profil installé).
    GreeterInstall {
        profile: Option<String>,
    },
    /// Bascule sur greetd au prochain démarrage.
    GreeterEnable,
    /// Revient au gestionnaire de connexion d'avant.
    GreeterRestore,
    /// Allume la prise en main à distance : options du réseau local seul,
    /// accord demandé, service allumé et au démarrage.
    RemoteOn {
        approve: remote::Approve,
    },
    /// Change l'accord demandé, service laissé tel quel.
    RemoteApprove {
        approve: remote::Approve,
    },
    /// Éteint le service, et au démarrage.
    RemoteOff,
    /// Pose (ou efface, vide) le mot de passe permanent, lu sur l'entrée.
    RemotePassword,
    /// Donne à l'appelant le cgroup de sa propre session.
    CgroupDelegate,
}

/// Gestionnaire de paquets du système (mise à jour par le helper).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Manager {
    Pacman,
    Apt,
    Dnf,
    Zypper,
}

impl Manager {
    pub const ALL: [Manager; 4] = [Manager::Pacman, Manager::Apt, Manager::Dnf, Manager::Zypper];

    /// Identifiant, celui de la source des mises à jour de hyprdesk.
    pub fn word(self) -> &'static str {
        match self {
            Manager::Pacman => "pacman",
            Manager::Apt => "apt",
            Manager::Dnf => "dnf",
            Manager::Zypper => "zypper",
        }
    }

    pub fn from_word(w: &str) -> Option<Manager> {
        Manager::ALL.into_iter().find(|m| m.word() == w)
    }
}

impl Verb {
    pub fn family(&self) -> Family {
        match self {
            Verb::PrinterAdd { .. }
            | Verb::PrinterRemove { .. }
            | Verb::PrinterEnable { .. }
            | Verb::PrinterDiscovery => Family::Printer,
            Verb::GroupMember { .. } | Verb::GroupCreate { .. } | Verb::GroupDelete { .. } => {
                Family::Group
            }
            Verb::CleanupPackageCache | Verb::CleanupJournal => Family::Cleanup,
            Verb::LocaleGenerate { .. } => Family::Locale,
            Verb::UpdatesRule { .. } => Family::UpdatesRule,
            Verb::GpuApply { .. } | Verb::GpuBoot => Family::Gpu,
            Verb::UpdatesSystem { .. } => Family::Updates,
            Verb::GreeterPackages
            | Verb::GreeterInstall { .. }
            | Verb::GreeterEnable
            | Verb::GreeterRestore => Family::Greeter,
            Verb::RemoteOn { .. }
            | Verb::RemoteApprove { .. }
            | Verb::RemoteOff
            | Verb::RemotePassword => Family::Remote,
            Verb::CgroupDelegate => Family::Cgroup,
        }
    }

    /// Arguments du helper (après son chemin).
    pub fn args(&self) -> Vec<String> {
        let f = self.family().word();
        let v = |s: &[&str]| -> Vec<String> {
            std::iter::once(f)
                .chain(s.iter().copied())
                .map(str::to_string)
                .collect()
        };
        match self {
            Verb::PrinterAdd {
                queue,
                uri,
                description,
            } => {
                let mut a = v(&["add", queue, uri]);
                if !description.is_empty() {
                    a.push(description.clone());
                }
                a
            }
            Verb::PrinterRemove { queue } => v(&["remove", queue]),
            Verb::PrinterEnable { queue, enable } => {
                v(&[if *enable { "enable" } else { "disable" }, queue])
            }
            Verb::PrinterDiscovery => v(&["discovery"]),
            Verb::GroupMember { login, group, add } => v(&[
                if *add { "add-member" } else { "remove-member" },
                login,
                group,
            ]),
            Verb::GroupCreate { name } => v(&["create", name]),
            Verb::GroupDelete { name } => v(&["delete", name]),
            Verb::CleanupPackageCache => v(&["package-cache"]),
            Verb::CleanupJournal => v(&["journal"]),
            Verb::LocaleGenerate { line } => v(&["generate", line]),
            Verb::UpdatesRule { on } => v(&[if *on { "on" } else { "off" }]),
            Verb::GpuApply {
                target,
                address,
                persist,
            } => v(&["apply", target.as_str(), address, persist.as_str()]),
            Verb::GpuBoot => v(&["boot"]),
            Verb::UpdatesSystem { manager } => v(&["system", manager.word()]),
            Verb::GreeterPackages => v(&["packages"]),
            Verb::GreeterInstall { profile: None } => v(&["install"]),
            Verb::GreeterInstall {
                profile: Some(path),
            } => v(&["install", path]),
            Verb::GreeterEnable => v(&["enable"]),
            Verb::GreeterRestore => v(&["restore"]),
            Verb::RemoteOn { approve } => v(&["on", approve.word()]),
            Verb::RemoteApprove { approve } => v(&["approve", approve.word()]),
            Verb::RemoteOff => v(&["off"]),
            Verb::RemotePassword => v(&["password"]),
            Verb::CgroupDelegate => v(&["delegate"]),
        }
    }

    /// Lit une ligne de commande du helper et la vérifie.
    pub fn parse(args: &[String]) -> Result<Verb, String> {
        let a: Vec<&str> = args.iter().map(String::as_str).collect();
        let s = |x: &str| x.to_string();
        let v = match a.as_slice() {
            ["printer", "add", q, u] => Verb::PrinterAdd {
                queue: s(q),
                uri: s(u),
                description: String::new(),
            },
            ["printer", "add", q, u, d] => Verb::PrinterAdd {
                queue: s(q),
                uri: s(u),
                description: s(d),
            },
            ["printer", "remove", q] => Verb::PrinterRemove { queue: s(q) },
            ["printer", "enable", q] => Verb::PrinterEnable {
                queue: s(q),
                enable: true,
            },
            ["printer", "disable", q] => Verb::PrinterEnable {
                queue: s(q),
                enable: false,
            },
            ["printer", "discovery"] => Verb::PrinterDiscovery,
            ["group", "add-member", l, g] => Verb::GroupMember {
                login: s(l),
                group: s(g),
                add: true,
            },
            ["group", "remove-member", l, g] => Verb::GroupMember {
                login: s(l),
                group: s(g),
                add: false,
            },
            ["group", "create", n] => Verb::GroupCreate { name: s(n) },
            ["group", "delete", n] => Verb::GroupDelete { name: s(n) },
            ["cleanup", "package-cache"] => Verb::CleanupPackageCache,
            ["cleanup", "journal"] => Verb::CleanupJournal,
            ["locale", "generate", l] => Verb::LocaleGenerate { line: s(l) },
            ["updates-rule", "on"] => Verb::UpdatesRule { on: true },
            ["updates-rule", "off"] => Verb::UpdatesRule { on: false },
            ["gpu", "apply", t, a, p] => match (gpu::Target::parse(t), gpu::Persist::parse(p)) {
                (Some(target), Some(persist)) => Verb::GpuApply {
                    target,
                    address: s(a),
                    persist,
                },
                _ => return Err(unknown(args)),
            },
            ["gpu", "boot"] => Verb::GpuBoot,
            ["greeter", "packages"] => Verb::GreeterPackages,
            ["greeter", "install"] => Verb::GreeterInstall { profile: None },
            ["greeter", "install", path] => Verb::GreeterInstall {
                profile: Some(s(path)),
            },
            ["greeter", "enable"] => Verb::GreeterEnable,
            ["greeter", "restore"] => Verb::GreeterRestore,
            ["remote", "on", a] => match remote::Approve::from_word(a) {
                Some(approve) => Verb::RemoteOn { approve },
                None => return Err(unknown(args)),
            },
            ["remote", "approve", a] => match remote::Approve::from_word(a) {
                Some(approve) => Verb::RemoteApprove { approve },
                None => return Err(unknown(args)),
            },
            ["remote", "off"] => Verb::RemoteOff,
            ["remote", "password"] => Verb::RemotePassword,
            ["cgroup", "delegate"] => Verb::CgroupDelegate,
            ["updates", "system", m] => match Manager::from_word(m) {
                Some(manager) => Verb::UpdatesSystem { manager },
                None => return Err(unknown(args)),
            },
            _ => return Err(unknown(args)),
        };
        v.validate()?;
        Ok(v)
    }

    /// Les arguments sont sûrs pour root : même vérification côté hyprdesk
    /// (avant pkexec, pour une erreur sans mot de passe) et côté helper.
    pub fn validate(&self) -> Result<(), String> {
        match self {
            Verb::PrinterAdd {
                queue,
                uri,
                description,
            } => {
                check::queue(queue)?;
                check::printer_uri(uri)?;
                check::description(description)
            }
            Verb::PrinterRemove { queue } | Verb::PrinterEnable { queue, .. } => {
                check::queue(queue)
            }
            Verb::GroupMember { login, group, .. } => {
                check::name(login)?;
                check::name(group)
            }
            Verb::GroupCreate { name } | Verb::GroupDelete { name } => check::name(name),
            Verb::LocaleGenerate { line } => check::locale_line(line),
            Verb::GpuApply { address, .. } => check::pci_address(address),
            Verb::GreeterInstall {
                profile: Some(path),
            } => {
                if greeter::path_ok(path) {
                    Ok(())
                } else {
                    Err(tr("chemin du profil invalide").to_string())
                }
            }
            Verb::PrinterDiscovery
            | Verb::CleanupPackageCache
            | Verb::CleanupJournal
            | Verb::UpdatesRule { .. }
            | Verb::GpuBoot
            | Verb::UpdatesSystem { .. }
            | Verb::GreeterPackages
            | Verb::GreeterInstall { profile: None }
            | Verb::GreeterEnable
            | Verb::GreeterRestore
            | Verb::RemoteOn { .. }
            | Verb::RemoteApprove { .. }
            | Verb::RemoteOff
            | Verb::RemotePassword
            | Verb::CgroupDelegate => Ok(()),
        }
    }
}

fn unknown(args: &[String]) -> String {
    hyprdesk_i18n::tr!("commande inconnue : {c}", c = args.join(" "))
}

/// Le helper ne tourne qu'en root.
pub fn is_root() -> bool {
    // SAFETY : geteuid ne lit que l'identité du processus.
    unsafe { libc::geteuid() == 0 }
}

/// Message de refus hors de root (pkexec le lance).
pub fn not_root() -> &'static str {
    tr(
        "hyprdesk-helper se lance en root, par pkexec : hyprdesk l'appelle pour ses gestes d'administration.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> Vec<Verb> {
        vec![
            Verb::PrinterAdd {
                queue: "HP_Tango".into(),
                uri: "ipps://tango.local:631/ipp/print".into(),
                description: "Bureau".into(),
            },
            Verb::PrinterAdd {
                queue: "q".into(),
                uri: "ipp://10.0.0.2/ipp/print".into(),
                description: String::new(),
            },
            Verb::PrinterRemove { queue: "q".into() },
            Verb::PrinterEnable {
                queue: "q".into(),
                enable: true,
            },
            Verb::PrinterEnable {
                queue: "q".into(),
                enable: false,
            },
            Verb::PrinterDiscovery,
            Verb::GroupMember {
                login: "camille".into(),
                group: "video".into(),
                add: true,
            },
            Verb::GroupMember {
                login: "camille".into(),
                group: "video".into(),
                add: false,
            },
            Verb::GroupCreate {
                name: "atelier".into(),
            },
            Verb::GroupDelete {
                name: "atelier".into(),
            },
            Verb::CleanupPackageCache,
            Verb::CleanupJournal,
            Verb::LocaleGenerate {
                line: "fr_FR.UTF-8 UTF-8".into(),
            },
            Verb::UpdatesRule { on: true },
            Verb::UpdatesRule { on: false },
            Verb::GpuApply {
                target: gpu::Target::Display,
                address: "0000:01:00.0".into(),
                persist: gpu::Persist::Next,
            },
            Verb::GpuApply {
                target: gpu::Target::Vfio,
                address: "0000:0a:00.0".into(),
                persist: gpu::Persist::Session,
            },
            Verb::GpuBoot,
            Verb::UpdatesSystem {
                manager: Manager::Pacman,
            },
            Verb::UpdatesSystem {
                manager: Manager::Apt,
            },
            Verb::GreeterPackages,
            Verb::GreeterInstall { profile: None },
            Verb::GreeterInstall {
                profile: Some("/run/user/1000/hyprdesk/greeter-profile.json".into()),
            },
            Verb::GreeterEnable,
            Verb::GreeterRestore,
            Verb::RemoteOn {
                approve: remote::Approve::PasswordClick,
            },
            Verb::RemoteApprove {
                approve: remote::Approve::Click,
            },
            Verb::RemoteApprove {
                approve: remote::Approve::Password,
            },
            Verb::RemoteOff,
            Verb::RemotePassword,
            Verb::CgroupDelegate,
        ]
    }

    /// Chaque verbe se relit tel qu'il s'écrit, et chaque famille a ses
    /// verbes.
    #[test]
    fn aller_retour() {
        for v in all() {
            assert_eq!(Verb::parse(&v.args()), Ok(v.clone()), "{v:?}");
            assert_eq!(v.args()[0], v.family().word());
        }
        for f in Family::ALL {
            assert!(all().iter().any(|v| v.family() == f), "{f:?}");
            assert_eq!(Family::from_word(f.word()), Some(f));
        }
    }

    /// Ce qui n'est pas un verbe, ou dont un argument n'est pas sûr, est
    /// refusé avant toute exécution.
    #[test]
    fn refus() {
        let p = |a: &[&str]| Verb::parse(&a.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        for a in [
            &[][..],
            &["printer"],
            &["printer", "add", "q"],
            &["printer", "remove", "-x"],
            &["printer", "remove", "a b"],
            &["printer", "add", "q", "file:///etc/shadow"],
            &["printer", "add", "q", "ipp://h/p", "a\nb"],
            &["group", "create", "Root"],
            &["group", "add-member", "camille", "../etc"],
            &["locale", "generate", "fr_FR.UTF-8 UTF-8; rm -rf /"],
            &["locale", "generate", "fr_FR.UTF-8"],
            &["updates-rule", "maybe"],
            &["cleanup", "journal", "1K"],
            &["sh", "-c", "id"],
            &["gpu", "apply", "nvidia", "01:00.0", "session"],
            &["gpu", "apply", "nvidia", "0000:01:00.0/../x", "session"],
            &["gpu", "apply", "amdgpu", "0000:01:00.0", "session"],
            &["gpu", "apply", "nvidia", "0000:01:00.0", "forever"],
            &["gpu", "boot", "now"],
            &["updates", "system"],
            &["updates", "system", "yay"],
            &["updates", "system", "pacman", "--overwrite=*"],
            &["greeter", "install", "profil.json"],
            &["greeter", "install", "/run/user/1000/../../etc/shadow"],
            &["greeter", "setup", "install"],
            &["greeter", "enable", "now"],
            &["remote", "on"],
            &["remote", "on", "both"],
            &["remote", "approve", "click", "-x"],
            &["remote", "password", "secret"],
            &["remote", "off", "now"],
            // Ni session ni utilisateur au choix : ceux de l'appelant.
            &["cgroup", "delegate", "1"],
        ] {
            assert!(p(a).is_err(), "{a:?}");
        }
    }
}
