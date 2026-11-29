//! Ligne de commande.

use std::ffi::OsString;
use std::path::PathBuf;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Args {
    /// Programme et arguments (`-e`) ; le shell de l'utilisateur si vide.
    pub command: Vec<OsString>,
    pub working_directory: Option<PathBuf>,
    /// Garder la fenêtre ouverte quand le programme se termine.
    pub hold: bool,
    /// Nouvel onglet dans la dernière fenêtre plutôt qu'une fenêtre.
    pub tab: bool,
    /// Processus à part, sans passer par le serveur.
    pub standalone: bool,
}

#[derive(Debug, PartialEq)]
pub enum Cli {
    Run(Args),
    Print(String),
}

pub const USAGE: &str = "\
Usage : hyprterm [options] [-e programme [arguments…]]

  -e, --                       lance ce programme au lieu du shell
  -d, --working-directory DIR  dossier de départ
      --hold                   garde la fenêtre ouverte à la fin du programme
      --tab                    ouvre un onglet dans la dernière fenêtre
      --standalone             processus à part (sans le serveur commun)
  -h, --help                   cette aide
  -V, --version                version";

pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Cli, String> {
    let mut a = Args::default();
    let mut it = args.into_iter();
    while let Some(arg) = it.next() {
        match arg.to_str() {
            Some("-e" | "--" | "--execute") => {
                a.command = it.by_ref().collect();
                if a.command.is_empty() {
                    return Err(hyprdesk_i18n::tr("-e attend un programme").into());
                }
            }
            Some("-d" | "--working-directory" | "--directory") => {
                a.working_directory = Some(
                    it.next()
                        .ok_or(hyprdesk_i18n::tr("--working-directory attend un dossier"))?
                        .into(),
                );
            }
            Some("--hold") => a.hold = true,
            Some("--tab") => a.tab = true,
            Some("--standalone") => a.standalone = true,
            Some("-h" | "--help") => return Ok(Cli::Print(USAGE.into())),
            Some("-V" | "--version") => {
                return Ok(Cli::Print(format!(
                    "hyprterm {}",
                    env!("CARGO_PKG_VERSION")
                )));
            }
            Some(s) if s.starts_with("--working-directory=") => {
                a.working_directory = Some(s["--working-directory=".len()..].into());
            }
            _ => {
                return Err(format!(
                    "{}\n\n{USAGE}",
                    hyprdesk_i18n::tr!("argument inconnu : {a}", a = arg.to_string_lossy())
                ));
            }
        }
    }
    Ok(Cli::Run(a))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(v: &[&str]) -> Result<Cli, String> {
        parse(v.iter().map(OsString::from))
    }

    #[test]
    fn parsing() {
        assert_eq!(p(&[]), Ok(Cli::Run(Args::default())));
        let Ok(Cli::Run(a)) = p(&["--tab", "--standalone"]) else {
            panic!()
        };
        assert!(a.tab && a.standalone);
        let Ok(Cli::Run(a)) = p(&["-d", "/tmp", "--hold", "-e", "htop", "-d"]) else {
            panic!()
        };
        assert_eq!(
            a.working_directory.as_deref(),
            Some(std::path::Path::new("/tmp"))
        );
        assert!(a.hold);
        assert_eq!(
            a.command,
            vec![OsString::from("htop"), OsString::from("-d")]
        );
        assert!(p(&["-e"]).is_err());
        assert!(p(&["--nimporte"]).is_err());
        assert!(matches!(p(&["--help"]), Ok(Cli::Print(_))));
    }
}
