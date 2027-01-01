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
    /// Profil à prendre (`--profile`) ; celui de départ sinon.
    pub profile: Option<String>,
    /// Ouvrir les préférences plutôt qu'un terminal.
    pub preferences: bool,
    /// Composition à rouvrir (`--layout`).
    pub layout: Option<String>,
}

#[derive(Debug, PartialEq)]
pub enum Cli {
    Run(Args),
    Print(String),
    /// `hyprterm config …`, `hyprterm plugin …`.
    Settings(Vec<String>),
    /// `hyprterm @ …` : commande à distance.
    Remote(Vec<String>),
}

pub const USAGE: &str = "\
Usage : hyprterm [options] [-e programme [arguments…]]
        hyprterm config [list|get|set|unset] …   réglages
        hyprterm plugin [list|enable|disable] …  plugins
        hyprterm @ commande …                    commande à distance

  -e, --                       lance ce programme au lieu du shell
  -d, --working-directory DIR  dossier de départ
  -p, --profile NOM            profil à prendre
  -l, --layout NOM             rouvre une composition enregistrée
      --hold                   garde la fenêtre ouverte à la fin du programme
      --preferences            ouvre les préférences\n";

#[cfg(unix)]
const SERVER_OPTIONS: &str = "\
\x20     --tab                    ouvre un onglet dans la dernière fenêtre
      --standalone             processus à part (sans le serveur commun)\n";
#[cfg(windows)]
const SERVER_OPTIONS: &str = "";

fn usage() -> String {
    format!(
        "{USAGE}{SERVER_OPTIONS}\
\x20 -h, --help                   cette aide
  -V, --version                version"
    )
}

pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Cli, String> {
    let mut a = Args::default();
    let mut it = args.into_iter().peekable();
    // Les sous-commandes : un programme se lance toujours par « -e ».
    let first = it.peek().and_then(|a| a.to_str()).map(str::to_owned);
    if let Some(sub @ ("config" | "plugin" | "@")) = first.as_deref() {
        let mut rest = it
            .skip(usize::from(sub == "@"))
            .map(|a| {
                a.into_string()
                    .map_err(|_| hyprdesk_i18n::tr("argument illisible (pas de l'UTF-8)").into())
            })
            .collect::<Result<Vec<String>, String>>()?;
        return Ok(if sub == "@" {
            Cli::Remote(std::mem::take(&mut rest))
        } else {
            Cli::Settings(rest)
        });
    }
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
            Some("-p" | "--profile") => {
                a.profile = Some(
                    it.next()
                        .and_then(|p| p.into_string().ok())
                        .ok_or(hyprdesk_i18n::tr("--profile attend un nom de profil"))?,
                );
            }
            Some("-l" | "--layout") => {
                a.layout = Some(
                    it.next()
                        .and_then(|p| p.into_string().ok())
                        .ok_or(hyprdesk_i18n::tr("--layout attend un nom de composition"))?,
                );
            }
            Some("--hold") => a.hold = true,
            Some("--preferences") => a.preferences = true,
            #[cfg(unix)]
            Some("--tab") => a.tab = true,
            Some("--standalone") => a.standalone = true,
            Some("-h" | "--help") => return Ok(Cli::Print(usage())),
            Some("-V" | "--version") => {
                return Ok(Cli::Print(format!(
                    "hyprterm {}",
                    env!("CARGO_PKG_VERSION")
                )));
            }
            Some(s) if s.starts_with("--profile=") => {
                a.profile = Some(s["--profile=".len()..].into());
            }
            Some(s) if s.starts_with("--layout=") => {
                a.layout = Some(s["--layout=".len()..].into());
            }
            Some(s) if s.starts_with("--working-directory=") => {
                a.working_directory = Some(s["--working-directory=".len()..].into());
            }
            _ => {
                return Err(format!(
                    "{}\n\n{}",
                    hyprdesk_i18n::tr!("argument inconnu : {a}", a = arg.to_string_lossy()),
                    usage()
                ));
            }
        }
    }
    // Une composition dit déjà le programme, le dossier et le profil.
    if a.layout.is_some()
        && (!a.command.is_empty() || a.working_directory.is_some() || a.profile.is_some())
    {
        return Err(hyprdesk_i18n::tr("--layout ne va pas avec -e, -d ni -p").into());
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
        #[cfg(unix)]
        assert!(matches!(p(&["--tab", "--standalone"]), Ok(Cli::Run(a)) if a.tab && a.standalone));
        #[cfg(windows)]
        assert!(p(&["--tab"]).is_err());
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
        assert!(
            matches!(p(&["--profile=Serveurs"]), Ok(Cli::Run(a)) if a.profile.as_deref() == Some("Serveurs"))
        );
        assert!(matches!(p(&["config", "list"]), Ok(Cli::Settings(v)) if v == ["config", "list"]));
        assert!(matches!(p(&["@", "ls"]), Ok(Cli::Remote(v)) if v == ["ls"]));
        for l in [&["--layout=Mon travail"][..], &["-l", "Mon travail"]] {
            assert!(matches!(p(l), Ok(Cli::Run(a)) if a.layout.as_deref() == Some("Mon travail")));
        }
        assert!(p(&["--layout"]).is_err());
        assert!(p(&["-l", "x", "-e", "htop"]).is_err());
        // Un programme nommé « config » se lance par -e.
        assert!(matches!(p(&["-e", "config"]), Ok(Cli::Run(_))));
        assert!(p(&["-e"]).is_err());
        assert!(p(&["--nimporte"]).is_err());
        assert!(matches!(p(&["--help"]), Ok(Cli::Print(_))));
    }
}
