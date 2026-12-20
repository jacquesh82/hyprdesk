//! Ce que fait le helper pour un verbe, séparé de l'exécution : les tests et
//! `hyprdesk-helper --dry-run` le lisent sans root.

use crate::gpu::{Persist, Target};
use crate::{Manager, Verb, remote};
use hyprdesk_hote::{Commande, Hote, Service, Services};

/// Une étape, dans l'ordre.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Un outil du système, trouvé dans ses dossiers (jamais par le PATH de
    /// l'appelant), avec ses arguments.
    Run {
        program: &'static str,
        args: Vec<String>,
        /// Variables ajoutées à l'environnement réduit.
        env: &'static [(&'static str, &'static str)],
    },
    /// Un fichier écrit d'un coup (renommage), mode 0644, contenu compilé
    /// dans le helper.
    Write {
        path: &'static str,
        contents: &'static str,
    },
    /// Un fichier retiré (absent : rien à faire).
    Remove {
        path: &'static str,
    },
    /// La ligne ajoutée à `/etc/locale.gen` si elle n'y est pas active ;
    /// refusée si le système ne la connaît pas.
    LocaleEnable {
        line: String,
    },
    /// Bascule du GPU (module [`crate::gpu`]) : pilotes, sysfs, service du
    /// démarrage.
    GpuApply {
        target: Target,
        address: String,
        persist: Persist,
    },
    /// Choix du démarrage appliqués (service hyprdesk-gpu).
    GpuBoot,
    /// Écran de connexion (module [`crate::greeter`]).
    GreeterPackages,
    GreeterInstall {
        profile: Option<String>,
    },
    GreeterEnable,
    GreeterRestore,
    /// Mot de passe permanent de RustDesk, lu sur l'entrée du helper (jamais
    /// dans la ligne de commande du helper ni dans `--dry-run`).
    RemotePassword,
    /// Le cgroup de la session donné à l'appelant (module [`crate::cgroup`]).
    CgroupDelegate,
    /// Ce que le système hôte ne permet pas, et pourquoi : toujours refusé.
    Refuse(&'static str),
}

/// Fichier des langues à générer.
pub const LOCALE_GEN: &str = "/etc/locale.gen";
/// Langues prises en charge (Debian, Ubuntu ; absent ailleurs).
pub const LOCALE_SUPPORTED: &str = "/usr/share/i18n/SUPPORTED";

/// Dossiers où chercher les outils, dans l'ordre.
pub const SYSTEM_DIRS: [&str; 4] = ["/usr/bin", "/usr/sbin", "/bin", "/sbin"];
/// PATH des outils lancés en root.
pub const SYSTEM_PATH: &str = "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin";

/// Aucun gestionnaire de services connu.
const SANS_SERVICES: &str = "ce système ne laisse pas hyprdesk piloter ses services";
/// Le pilote de la carte graphique au démarrage est un service que hyprdesk
/// écrit lui-même.
const SANS_DEMARRAGE: &str =
    "hyprdesk ne sait poser ses services au démarrage de la machine qu'avec systemd ou OpenRC";
const SANS_ECRAN: &str = "hyprdesk ne sait poser son écran de connexion qu'avec systemd ou OpenRC";

/// Avec systemd, l'arbre des cgroups est à lui.
const DEJA_DELEGUE: &str = "systemd tient déjà les groupes de cette session : rien à déléguer";

/// Le plan de `v` sur cette machine.
pub fn plan(v: &Verb) -> Vec<Step> {
    plan_pour(v, hyprdesk_hote::hote_de_la_machine())
}

/// Le plan de `v` sur l'hôte donné.
pub fn plan_pour(v: &Verb, hote: &dyn Hote) -> Vec<Step> {
    let service =
        |geste: fn(&dyn Services, Service) -> Vec<Commande>, s: Service| match hote.services() {
            Some(h) => geste(h, s)
                .into_iter()
                .map(|c| Step::Run {
                    program: c.programme,
                    args: c.arguments,
                    env: &[],
                })
                .collect(),
            None => vec![Step::Refuse(SANS_SERVICES)],
        };
    let refus = match v {
        Verb::GreeterInstall { .. } | Verb::GreeterEnable | Verb::GreeterRestore => {
            (!hote.pose_l_ecran_de_connexion()).then_some(SANS_ECRAN)
        }
        Verb::GpuApply {
            persist: Persist::Boot | Persist::Next,
            ..
        } => (!hote.garde_le_pilote()).then_some(SANS_DEMARRAGE),
        _ => None,
    };
    if let Some(raison) = refus {
        return vec![Step::Refuse(raison)];
    }
    let run = |program: &'static str, args: &[&str]| Step::Run {
        program,
        args: args.iter().map(|s| s.to_string()).collect(),
        env: &[],
    };
    match v {
        Verb::PrinterAdd {
            queue,
            uri,
            description,
        } => {
            let mut a = vec!["-p", queue, "-E", "-v", uri, "-m", "everywhere"];
            if !description.is_empty() {
                a.extend(["-D", description]);
            }
            vec![run("lpadmin", &a)]
        }
        Verb::PrinterRemove { queue } => vec![run("lpadmin", &["-x", queue])],
        Verb::PrinterEnable { queue, enable } => vec![run(
            if *enable { "cupsenable" } else { "cupsdisable" },
            &[queue],
        )],
        Verb::PrinterDiscovery => service(|h, s| h.activer(s), Service::Avahi),
        Verb::GroupMember { login, group, add } => vec![run(
            "gpasswd",
            &[if *add { "-a" } else { "-d" }, login, group],
        )],
        Verb::GroupCreate { name } => vec![run("groupadd", &[name])],
        Verb::GroupDelete { name } => vec![run("groupdel", &[name])],
        Verb::CleanupPackageCache => vec![Step::Run {
            program: "paccache",
            args: vec!["-r".into(), format!("-k{}", crate::PACKAGE_CACHE_KEEP)],
            env: &[],
        }],
        Verb::CleanupJournal => vec![Step::Run {
            program: "journalctl",
            args: vec![format!("--vacuum-size={}", crate::JOURNAL_KEEP)],
            env: &[],
        }],
        Verb::LocaleGenerate { line } => vec![
            Step::LocaleEnable { line: line.clone() },
            run("locale-gen", &[]),
        ],
        Verb::UpdatesRule { on: true } => vec![Step::Write {
            path: crate::UPDATES_RULE_PATH,
            contents: crate::UPDATES_RULE,
        }],
        Verb::UpdatesRule { on: false } => vec![Step::Remove {
            path: crate::UPDATES_RULE_PATH,
        }],
        Verb::GpuApply {
            target,
            address,
            persist,
        } => vec![Step::GpuApply {
            target: *target,
            address: address.clone(),
            persist: *persist,
        }],
        Verb::GpuBoot => vec![Step::GpuBoot],
        Verb::GreeterPackages => vec![Step::GreeterPackages],
        Verb::GreeterInstall { profile } => vec![Step::GreeterInstall {
            profile: profile.clone(),
        }],
        Verb::GreeterEnable => vec![Step::GreeterEnable],
        Verb::GreeterRestore => vec![Step::GreeterRestore],
        // Options d'abord : service arrêté, `rustdesk --option` n'écrit que
        // la configuration de root, que le démarrage recopie chez
        // l'utilisateur ; service allumé, elles s'appliquent à chaud.
        Verb::RemoteOn { approve } => {
            let mut v: Vec<Step> = remote::LAN
                .iter()
                .chain(approve.options().iter())
                .map(|(k, x)| run(remote::PROGRAM, &["--option", k, x]))
                .collect();
            v.extend(service(|h, s| h.activer(s), Service::RustDesk));
            v
        }
        Verb::RemoteApprove { approve } => approve
            .options()
            .iter()
            .map(|(k, x)| run(remote::PROGRAM, &["--option", k, x]))
            .collect(),
        Verb::RemoteOff => service(|h, s| h.couper(s), Service::RustDesk),
        Verb::RemotePassword => vec![Step::RemotePassword],
        Verb::CgroupDelegate if hote.id() == "systemd" => vec![Step::Refuse(DEJA_DELEGUE)],
        Verb::CgroupDelegate => vec![Step::CgroupDelegate],
        // Les commandes de hyprdesk avant le helper (MLG-31), sans question.
        Verb::UpdatesSystem { manager } => match manager {
            Manager::Pacman => vec![run("pacman", &["-Syu", "--noconfirm"])],
            Manager::Apt => vec![
                run("apt-get", &["update"]),
                Step::Run {
                    program: "apt-get",
                    args: vec!["-y".into(), "upgrade".into()],
                    env: &[("DEBIAN_FRONTEND", "noninteractive")],
                },
            ],
            Manager::Dnf => vec![run("dnf", &["-y", "upgrade", "--refresh"])],
            Manager::Zypper => vec![run("zypper", &["--non-interactive", "update"])],
        },
    }
}

/// `locale.gen` avec la ligne ajoutée, ou `None` si elle y est déjà active.
pub fn locale_gen_with(current: &str, line: &str) -> Option<String> {
    if current.lines().any(|l| l.trim_end() == line) {
        return None;
    }
    let mut s = current.to_string();
    if !s.is_empty() && !s.ends_with('\n') {
        s.push('\n');
    }
    s.push_str(line);
    s.push('\n');
    Some(s)
}

/// Le texte d'une étape, pour `--dry-run`.
pub fn describe(s: &Step) -> String {
    match s {
        Step::Run { program, args, env } => {
            let mut v: Vec<String> = env.iter().map(|(k, x)| format!("{k}={x}")).collect();
            v.push(program.to_string());
            v.extend(args.iter().cloned());
            v.join(" ")
        }
        Step::Write { path, .. } => format!("write {path}"),
        Step::Remove { path } => format!("remove {path}"),
        Step::LocaleEnable { line } => format!("enable {line:?} in {LOCALE_GEN}"),
        Step::GpuApply {
            target,
            address,
            persist,
        } => format!(
            "switch GPU {address} to {} ({})",
            target.as_str(),
            persist.as_str()
        ),
        Step::GpuBoot => "apply the GPU drivers kept for boot".to_string(),
        Step::GreeterPackages => "install greetd and cage".to_string(),
        Step::GreeterInstall { profile } => format!(
            "configure greetd for the hyprdesk login screen ({})",
            profile.as_deref().unwrap_or("installed profile")
        ),
        Step::GreeterEnable => "switch to greetd at next boot".to_string(),
        Step::GreeterRestore => "switch back to the previous display manager".to_string(),
        Step::CgroupDelegate => {
            "give the caller the cgroup of their own elogind session".to_string()
        }
        Step::Refuse(_) => "refused: not possible on this system".to_string(),
        Step::RemotePassword => {
            "set the RustDesk permanent password read from standard input".to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imprimante_et_langue() {
        let p = plan(&Verb::PrinterAdd {
            queue: "q".into(),
            uri: "ipp://h/p".into(),
            description: "-D".into(),
        });
        assert_eq!(
            p,
            vec![Step::Run {
                program: "lpadmin",
                args: [
                    "-p",
                    "q",
                    "-E",
                    "-v",
                    "ipp://h/p",
                    "-m",
                    "everywhere",
                    "-D",
                    "-D"
                ]
                .map(String::from)
                .to_vec(),
                env: &[],
            }]
        );
        assert_eq!(
            describe(&plan(&Verb::CleanupPackageCache)[0]),
            "paccache -r -k2"
        );
        let p = plan(&Verb::LocaleGenerate {
            line: "fr_FR.UTF-8 UTF-8".into(),
        });
        assert_eq!(p.len(), 2);
        assert!(matches!(
            p[1],
            Step::Run {
                program: "locale-gen",
                ..
            }
        ));
    }

    /// Avec systemd, on ne touche pas à son arbre.
    #[test]
    fn cgroups_de_la_session() {
        assert_eq!(
            plan_pour(&Verb::CgroupDelegate, hote("systemd")),
            [Step::Refuse(DEJA_DELEGUE)]
        );
        for h in ["openrc", "aucun"] {
            assert_eq!(
                plan_pour(&Verb::CgroupDelegate, hote(h)),
                [Step::CgroupDelegate]
            );
        }
    }

    /// MLG-607 : options du réseau local seul et de l'accord, puis le
    /// service ; jamais le mot de passe dans le plan.
    #[test]
    fn bureau_a_distance() {
        let d = |v: Verb| {
            plan_pour(&v, hote("systemd"))
                .iter()
                .map(describe)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            d(Verb::RemoteOn {
                approve: remote::Approve::Password
            }),
            [
                "rustdesk --option direct-server Y",
                "rustdesk --option enable-lan-discovery Y",
                "rustdesk --option custom-rendezvous-server 127.0.0.1",
                "rustdesk --option relay-server 127.0.0.1",
                "rustdesk --option approve-mode password",
                "rustdesk --option verification-method use-permanent-password",
                "systemctl enable --now rustdesk.service",
            ]
        );
        assert_eq!(
            d(Verb::RemoteApprove {
                approve: remote::Approve::Click
            }),
            [
                "rustdesk --option approve-mode click",
                "rustdesk --option verification-method use-temporary-password",
            ]
        );
        assert_eq!(
            d(Verb::RemoteOff),
            ["systemctl disable --now rustdesk.service"]
        );
        assert_eq!(plan(&Verb::RemotePassword), [Step::RemotePassword]);
    }

    fn hote(id: &str) -> &'static dyn Hote {
        hyprdesk_hote::par_id(id).unwrap()
    }

    /// MLG-628 : les services par l'hôte, et ce qu'il ne sait pas faire,
    /// refusé.
    #[test]
    fn selon_l_hote() {
        let d = |v: &Verb, h: &str| {
            plan_pour(v, hote(h))
                .iter()
                .map(describe)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            d(&Verb::PrinterDiscovery, "systemd"),
            ["systemctl enable --now avahi-daemon.service"]
        );
        assert_eq!(
            d(&Verb::PrinterDiscovery, "openrc"),
            [
                "rc-update add avahi-daemon default",
                "rc-service --ifstopped avahi-daemon start"
            ]
        );
        assert_eq!(
            plan_pour(&Verb::RemoteOff, hote("aucun")),
            [Step::Refuse(SANS_SERVICES)]
        );
        let gpu = |persist| Verb::GpuApply {
            target: Target::Nvidia,
            address: "0000:01:00.0".into(),
            persist,
        };
        for h in ["systemd", "openrc"] {
            assert_eq!(
                plan_pour(&Verb::GreeterEnable, hote(h)),
                [Step::GreeterEnable]
            );
        }
        assert_eq!(
            plan_pour(&Verb::GreeterEnable, hote("aucun")),
            [Step::Refuse(SANS_ECRAN)]
        );
        for v in [gpu(Persist::Boot), gpu(Persist::Next)] {
            for h in ["systemd", "openrc"] {
                assert!(matches!(
                    plan_pour(&v, hote(h))[..],
                    [Step::GpuApply { .. }]
                ));
            }
            assert_eq!(plan_pour(&v, hote("aucun")), [Step::Refuse(SANS_DEMARRAGE)]);
        }
        // La bascule à chaud ne demande rien au démarrage.
        assert!(matches!(
            plan_pour(&gpu(Persist::Session), hote("aucun"))[..],
            [Step::GpuApply { .. }]
        ));
    }

    #[test]
    fn mises_a_jour_du_systeme() {
        let d = |m| {
            plan(&Verb::UpdatesSystem { manager: m })
                .iter()
                .map(describe)
                .collect::<Vec<_>>()
        };
        assert_eq!(d(Manager::Pacman), ["pacman -Syu --noconfirm"]);
        assert_eq!(
            d(Manager::Apt),
            [
                "apt-get update",
                "DEBIAN_FRONTEND=noninteractive apt-get -y upgrade"
            ]
        );
        assert_eq!(d(Manager::Dnf), ["dnf -y upgrade --refresh"]);
        assert_eq!(d(Manager::Zypper), ["zypper --non-interactive update"]);
    }

    #[test]
    fn ligne_de_locale_gen() {
        let l = "fr_FR.UTF-8 UTF-8";
        assert_eq!(locale_gen_with("fr_FR.UTF-8 UTF-8  \n", l), None);
        assert_eq!(
            locale_gen_with("#fr_FR.UTF-8 UTF-8", l).as_deref(),
            Some("#fr_FR.UTF-8 UTF-8\nfr_FR.UTF-8 UTF-8\n")
        );
        assert_eq!(
            locale_gen_with("", l).as_deref(),
            Some("fr_FR.UTF-8 UTF-8\n")
        );
    }
}
