//! Plugin Terminal (MLG-593) : « Ouvrir dans un terminal » et les
//! applications en terminal, avec HyprTerm ou le terminal choisi. Chaque
//! terminal connu reçoit le dossier par son option à lui (un terminal à
//! serveur unique, comme GNOME Terminal, ignorerait le dossier courant du
//! processus qui le lance) et la commande à lancer par la sienne.

use std::{ffi::OsString, path::Path};

/// Un terminal connu : son programme, son nom, et comment lui dire le
/// dossier de départ et la commande à lancer.
#[derive(Debug, PartialEq, Eq)]
pub struct Known {
    pub program: &'static str,
    pub name: &'static str,
    /// Sous-commande à placer d'abord (`wezterm start`).
    start: &'static [&'static str],
    dir: Dir,
    /// Ce qui précède la commande à lancer.
    exec: &'static [&'static str],
}

#[derive(Debug, PartialEq, Eq)]
enum Dir {
    /// `--option DOSSIER`.
    Separate(&'static str),
    /// `--option=DOSSIER`.
    Joined(&'static str),
    /// Seulement le dossier courant du processus.
    Cwd,
}

/// Les terminaux connus, HyprTerm d'abord.
pub const KNOWN: [Known; 11] = [
    Known {
        program: "hyprterm",
        name: "HyprTerm",
        start: &[],
        dir: Dir::Separate("--working-directory"),
        exec: &["-e"],
    },
    Known {
        program: "kitty",
        name: "kitty",
        start: &[],
        dir: Dir::Separate("--directory"),
        exec: &[],
    },
    Known {
        program: "alacritty",
        name: "Alacritty",
        start: &[],
        dir: Dir::Separate("--working-directory"),
        exec: &["-e"],
    },
    Known {
        program: "foot",
        name: "foot",
        start: &[],
        dir: Dir::Joined("--working-directory="),
        exec: &[],
    },
    Known {
        program: "wezterm",
        name: "WezTerm",
        start: &["start"],
        dir: Dir::Separate("--cwd"),
        exec: &["--"],
    },
    Known {
        program: "ghostty",
        name: "Ghostty",
        start: &[],
        dir: Dir::Joined("--working-directory="),
        exec: &["-e"],
    },
    Known {
        program: "kgx",
        name: "GNOME Console",
        start: &[],
        dir: Dir::Joined("--working-directory="),
        exec: &["--"],
    },
    Known {
        program: "gnome-terminal",
        name: "GNOME Terminal",
        start: &[],
        dir: Dir::Joined("--working-directory="),
        exec: &["--"],
    },
    Known {
        program: "konsole",
        name: "Konsole",
        start: &[],
        dir: Dir::Separate("--workdir"),
        exec: &["-e"],
    },
    Known {
        program: "xfce4-terminal",
        name: "Xfce Terminal",
        start: &[],
        dir: Dir::Joined("--working-directory="),
        exec: &["-x"],
    },
    Known {
        program: "xterm",
        name: "xterm",
        start: &[],
        dir: Dir::Cwd,
        exec: &["-e"],
    },
];

/// Le lanceur de terminal de freedesktop, quand rien n'est choisi ni trouvé.
pub const FALLBACK: &str = "xdg-terminal-exec";

/// Le terminal connu que lance `program` (chemin ou nom).
pub fn known(program: &str) -> Option<&'static Known> {
    let name = Path::new(program).file_name()?.to_str()?;
    KNOWN.iter().find(|known| known.program == name)
}

/// Les terminaux connus présents sur le poste.
pub fn installed() -> Vec<&'static Known> {
    KNOWN
        .iter()
        .filter(|known| crate::preview::executable(known.program))
        .collect()
}

/// La commande du terminal : celle choisie dans HyprFiles, sinon celle du
/// bureau (hyprdesk : HyprTerm par défaut), sinon HyprTerm s'il est là,
/// sinon `xdg-terminal-exec`.
pub fn resolve(chosen: &[String], desktop: &[String], hyprterm: bool) -> Vec<String> {
    if !chosen.is_empty() {
        chosen.to_vec()
    } else if !desktop.is_empty() {
        desktop.to_vec()
    } else if hyprterm {
        vec![KNOWN[0].program.into()]
    } else {
        vec![FALLBACK.into()]
    }
}

/// Le nom à montrer pour une commande de terminal.
pub fn label(command: &[String]) -> String {
    let Some(program) = command.first() else {
        return FALLBACK.into();
    };
    known(program).map_or_else(
        || {
            Path::new(program)
                .file_name()
                .map_or_else(|| program.clone(), |n| n.to_string_lossy().into_owned())
        },
        |known| known.name.into(),
    )
}

/// Le programme et ses arguments pour ouvrir `command` dans `dir` et, si
/// `run` n'est pas vide, y lancer ce programme.
pub fn command(
    command: &[String],
    dir: Option<&Path>,
    run: &[OsString],
) -> (OsString, Vec<OsString>) {
    let (program, user) = command
        .split_first()
        .map_or((FALLBACK, &[][..]), |(p, a)| (p.as_str(), a));
    let mut args: Vec<OsString> = Vec::new();
    match known(program) {
        Some(known) => {
            // Des arguments donnés par l'utilisateur remplacent la
            // sous-commande (il l'a sans doute écrite).
            if user.is_empty() {
                args.extend(known.start.iter().map(OsString::from));
            }
            args.extend(user.iter().map(OsString::from));
            if let Some(dir) = dir {
                match known.dir {
                    Dir::Separate(option) => {
                        args.push(option.into());
                        args.push(dir.into());
                    }
                    Dir::Joined(option) => {
                        let mut joined = OsString::from(option);
                        joined.push(dir);
                        args.push(joined);
                    }
                    Dir::Cwd => {}
                }
            }
            if !run.is_empty() {
                args.extend(known.exec.iter().map(OsString::from));
            }
        }
        None => {
            args.extend(user.iter().map(OsString::from));
            if !run.is_empty() && program != FALLBACK {
                args.push("-e".into());
            }
        }
    }
    args.extend(run.iter().cloned());
    (program.into(), args)
}

/// Le choix proposé dans les Plugins.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub kind: ChoiceKind,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChoiceKind {
    /// Rien de choisi : comme le bureau.
    Desktop,
    Known(&'static str),
    Custom,
}

impl std::fmt::Display for Choice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

/// Le choix qui correspond à la commande enregistrée.
pub fn current(chosen: &[String], custom: bool) -> ChoiceKind {
    match chosen {
        [] if !custom => ChoiceKind::Desktop,
        [program] if !custom => known(program)
            .filter(|known| known.program == program)
            .map_or(ChoiceKind::Custom, |known| ChoiceKind::Known(known.program)),
        _ => ChoiceKind::Custom,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(program: &str, dir: Option<&str>, run: &[&str]) -> Vec<String> {
        let run: Vec<OsString> = run.iter().map(OsString::from).collect();
        let (program, args) = command(
            &program.split(' ').map(String::from).collect::<Vec<_>>(),
            dir.map(Path::new),
            &run,
        );
        std::iter::once(program)
            .chain(args)
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn chaque_terminal_recoit_le_dossier_et_la_commande_a_sa_facon() {
        assert_eq!(
            line("hyprterm", Some("/a b"), &[]),
            ["hyprterm", "--working-directory", "/a b"]
        );
        assert_eq!(
            line("/usr/bin/gnome-terminal", Some("/x"), &["htop"]),
            [
                "/usr/bin/gnome-terminal",
                "--working-directory=/x",
                "--",
                "htop"
            ]
        );
        assert_eq!(
            line("wezterm", Some("/x"), &["vim", "f"]),
            ["wezterm", "start", "--cwd", "/x", "--", "vim", "f"]
        );
        assert_eq!(line("kitty", None, &["htop"]), ["kitty", "htop"]);
        assert_eq!(line("xterm", Some("/x"), &[]), ["xterm"]);
        // Inconnu : « -e », sauf le lanceur freedesktop.
        assert_eq!(
            line("monterm --large", Some("/x"), &["htop"]),
            ["monterm", "--large", "-e", "htop"]
        );
        assert_eq!(line(FALLBACK, None, &["htop"]), [FALLBACK, "htop"]);
    }

    #[test]
    fn hyprfiles_puis_le_bureau_puis_hyprterm() {
        let s = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(resolve(&s(&["kitty"]), &s(&["hyprterm"]), true), ["kitty"]);
        assert_eq!(resolve(&[], &s(&["foot"]), true), ["foot"]);
        assert_eq!(resolve(&[], &[], true), ["hyprterm"]);
        assert_eq!(resolve(&[], &[], false), [FALLBACK]);
        assert_eq!(label(&s(&["/usr/bin/kgx"])), "GNOME Console");
        assert_eq!(label(&s(&["monterm", "-x"])), "monterm");
        assert_eq!(current(&[], false), ChoiceKind::Desktop);
        assert_eq!(current(&s(&["kitty"]), false), ChoiceKind::Known("kitty"));
        assert_eq!(current(&s(&["kitty", "-1"]), false), ChoiceKind::Custom);
        assert_eq!(current(&s(&["kitty"]), true), ChoiceKind::Custom);
    }
}
