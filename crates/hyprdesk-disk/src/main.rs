//! HyprDisk (`hyprdesk-disk`, commande `hyprdisk`) : ce qui prend la place
//! sur un disque, en anneaux, en carte et en listes ; ou dans le terminal.

mod app;
mod etat;
mod portail;
mod rapport;
mod ui;

use std::path::PathBuf;
use std::process::ExitCode;

use hyprdesk_disk::analyse::Mesure;
use hyprdesk_i18n::tr_lines;

const AIDE: &str = "\
hyprdesk-disk (HyprDisk) : ce qui prend la place sur un disque
Usage : hyprdisk [dossier]                       ouvre la fenêtre (dossier personnel par défaut)
        hyprdisk --print|--json [--apparent] [dossier]
  --print      écrit le résultat dans le terminal, sans fenêtre
  --json       la même chose en JSON, tailles en octets
  --apparent   longueur des fichiers plutôt que place prise sur le disque";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Sortie {
    #[default]
    Fenetre,
    Texte,
    Json,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Ligne {
    sortie: Sortie,
    apparente: bool,
    dossier: Option<PathBuf>,
}

/// `Ok(None)` : l'aide est demandée.
fn lire(args: impl Iterator<Item = std::ffi::OsString>) -> Result<Option<Ligne>, String> {
    let mut l = Ligne::default();
    let mut options = true;
    for a in args {
        match a.to_str().filter(|s| options && s.starts_with('-')) {
            Some("-h" | "--help") => return Ok(None),
            Some("--print") => l.sortie = Sortie::Texte,
            Some("--json") => l.sortie = Sortie::Json,
            Some("--apparent") => l.apparente = true,
            Some("--") => options = false,
            Some(_) => return Err(a.to_string_lossy().into_owned()),
            None if l.dossier.is_none() => l.dossier = Some(a.into()),
            None => return Err(a.to_string_lossy().into_owned()),
        }
    }
    Ok(Some(l))
}

/// Le fichier de configuration de hyprdesk : seule sa langue est lue.
fn config_hyprdesk() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map_or_else(|| etat::maison().join(".config"), PathBuf::from)
        .join("hypr/hyprdesk.lua")
}

fn main() -> ExitCode {
    hyprdesk_i18n::init_cli(&config_hyprdesk());
    if std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == "--version" || a == "-V")
    {
        println!("hyprdesk-disk {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    let ligne = match lire(std::env::args_os().skip(1)) {
        Ok(Some(l)) => l,
        Ok(None) => {
            println!("{}", tr_lines(AIDE));
            return ExitCode::SUCCESS;
        }
        Err(e) => {
            eprintln!("hyprdisk : {e} ?\n\n{}", tr_lines(AIDE));
            return ExitCode::from(2);
        }
    };
    let mesure = if ligne.apparente {
        Mesure::Apparente
    } else {
        Mesure::Disque
    };
    let dossier = ligne.dossier.unwrap_or_else(etat::maison);
    // Un chemin absolu et sans lien : celui que montre le fil d'Ariane.
    let dossier = std::fs::canonicalize(&dossier).unwrap_or(dossier);
    match ligne.sortie {
        Sortie::Fenetre => {}
        s => return rapport::ecrire(&dossier, mesure, s == Sortie::Json),
    }
    let mesure = ligne.apparente.then_some(mesure);
    let resultat = iced::application(
        move || app::App::ouvrir(dossier.clone(), mesure),
        app::App::update,
        ui::vue,
    )
    .title(app::App::titre)
    .theme(app::App::theme)
    .subscription(app::App::subscription)
    .exit_on_close_request(false)
    .window(iced::window::Settings {
        size: iced::Size::new(1240.0, 840.0),
        min_size: Some(iced::Size::new(420.0, 480.0)),
        platform_specific: iced::window::settings::PlatformSpecific {
            application_id: hyprdesk_disk::APP_ID.into(),
            ..Default::default()
        },
        ..Default::default()
    })
    .font(include_bytes!("../../../assets/fonts/mindlog/Mindlog-Regular.ttf").as_slice())
    .font(include_bytes!("../../../assets/fonts/mindlog/Mindlog-SemiBold.ttf").as_slice())
    .default_font(iced::Font::with_name("Mindlog"))
    .run();
    if let Err(e) = resultat {
        eprintln!("hyprdesk-disk : {e}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Chaque ligne de l'aide a sa traduction.
    #[test]
    fn aide_traduite() {
        let en = hyprdesk_i18n::catalog();
        for l in AIDE.lines() {
            assert!(en.contains_key(l), "sans anglais : {l:?}");
        }
    }

    #[test]
    fn ligne_de_commande() {
        let l = |v: &[&str]| lire(v.iter().map(Into::into));
        assert_eq!(l(&[]), Ok(Some(Ligne::default())));
        let a = l(&["--json", "--apparent", "/usr"]).unwrap().unwrap();
        assert_eq!(a.sortie, Sortie::Json);
        assert!(a.apparente);
        assert_eq!(a.dossier, Some("/usr".into()));
        let b = l(&["--", "--print"]).unwrap().unwrap();
        assert_eq!(b.dossier, Some("--print".into()));
        assert_eq!(b.sortie, Sortie::Fenetre);
        assert_eq!(l(&["--help"]), Ok(None));
        assert!(l(&["--nope"]).is_err());
        assert!(l(&["/a", "/b"]).is_err());
    }
}
