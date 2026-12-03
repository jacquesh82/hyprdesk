//! Ce que fait le helper pour un verbe, séparé de l'exécution : les tests et
//! `hyprdesk-helper --dry-run` le lisent sans root.

use crate::Verb;

/// Une étape, dans l'ordre.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Un outil du système, trouvé dans ses dossiers (jamais par le PATH de
    /// l'appelant), avec ses arguments.
    Run {
        program: &'static str,
        args: Vec<String>,
    },
    /// Un fichier écrit d'un coup (renommage), mode 0644, contenu compilé
    /// dans le helper.
    Write {
        path: &'static str,
        contents: &'static str,
    },
    /// Un fichier retiré (absent : rien à faire).
    Remove { path: &'static str },
    /// La ligne ajoutée à `/etc/locale.gen` si elle n'y est pas active ;
    /// refusée si le système ne la connaît pas.
    LocaleEnable { line: String },
}

/// Fichier des langues à générer.
pub const LOCALE_GEN: &str = "/etc/locale.gen";
/// Langues prises en charge (Debian, Ubuntu ; absent ailleurs).
pub const LOCALE_SUPPORTED: &str = "/usr/share/i18n/SUPPORTED";

/// Dossiers où chercher les outils, dans l'ordre.
pub const SYSTEM_DIRS: [&str; 4] = ["/usr/bin", "/usr/sbin", "/bin", "/sbin"];

pub fn plan(v: &Verb) -> Vec<Step> {
    let run = |program: &'static str, args: &[&str]| Step::Run {
        program,
        args: args.iter().map(|s| s.to_string()).collect(),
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
        Verb::PrinterDiscovery => vec![run("systemctl", &["enable", "--now", crate::AVAHI])],
        Verb::GroupMember { login, group, add } => vec![run(
            "gpasswd",
            &[if *add { "-a" } else { "-d" }, login, group],
        )],
        Verb::GroupCreate { name } => vec![run("groupadd", &[name])],
        Verb::GroupDelete { name } => vec![run("groupdel", &[name])],
        Verb::CleanupPackageCache => vec![Step::Run {
            program: "paccache",
            args: vec!["-r".into(), format!("-k{}", crate::PACKAGE_CACHE_KEEP)],
        }],
        Verb::CleanupJournal => vec![Step::Run {
            program: "journalctl",
            args: vec![format!("--vacuum-size={}", crate::JOURNAL_KEEP)],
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
        Step::Run { program, args } => {
            let mut v = vec![program.to_string()];
            v.extend(args.iter().cloned());
            v.join(" ")
        }
        Step::Write { path, .. } => format!("write {path}"),
        Step::Remove { path } => format!("remove {path}"),
        Step::LocaleEnable { line } => format!("enable {line:?} in {LOCALE_GEN}"),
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
