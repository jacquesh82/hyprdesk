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

pub mod check;
pub mod client;
pub mod plan;
pub mod policy;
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
/// Découverte des imprimantes (DNS-SD).
pub const AVAHI: &str = "avahi-daemon.service";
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
}

impl Family {
    pub const ALL: [Family; 5] = [
        Family::Printer,
        Family::Group,
        Family::Cleanup,
        Family::Locale,
        Family::UpdatesRule,
    ];

    /// Mot de la ligne de commande.
    pub fn word(self) -> &'static str {
        match self {
            Family::Printer => "printer",
            Family::Group => "group",
            Family::Cleanup => "cleanup",
            Family::Locale => "locale",
            Family::UpdatesRule => "updates-rule",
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
            _ => {
                return Err(hyprdesk_i18n::tr!(
                    "commande inconnue : {c}",
                    c = args.join(" ")
                ));
            }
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
            Verb::PrinterDiscovery
            | Verb::CleanupPackageCache
            | Verb::CleanupJournal
            | Verb::UpdatesRule { .. } => Ok(()),
        }
    }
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
        ] {
            assert!(p(a).is_err(), "{a:?}");
        }
    }
}
