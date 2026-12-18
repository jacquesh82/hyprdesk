//! HyprNote (`hyprdesk-note`) : bloc-notes de hyprdesk, texte brut et
//! Markdown. Une fenêtre par session ; une seconde ouverture lui passe le
//! fichier demandé.

mod app;
mod coloration;
mod config;
mod instance;
mod langue;
mod plugins;
mod ui;

use std::path::PathBuf;

use app::Demande;

const AIDE: &str = "\
hyprdesk-note (HyprNote) — bloc-notes, texte brut et Markdown

Usage : hyprnote [<fichier>] [--new] [--folder <dossier>]

  <fichier>   ouvre ce fichier (créé à l'enregistrement s'il n'existe pas)
  --new       commence une nouvelle note
  --folder    dossier des notes pour cette fenêtre
              (sinon « dossier » de ~/.config/hyprnote/config.json,
              sinon <Documents>/Notes)
";

#[derive(Debug, Default, PartialEq)]
struct Ligne {
    demande: Demande,
    dossier: Option<PathBuf>,
}

fn lire(args: &[String]) -> Result<Option<Ligne>, String> {
    let absolu = |s: &str| std::path::absolute(s).map_err(|e| format!("{s} : {e}"));
    let mut l = Ligne::default();
    let mut fichier = |s: &str| -> Result<(), String> {
        if l.demande.fichier.is_some() {
            return Err("un seul fichier à la fois".into());
        }
        l.demande.fichier = Some(absolu(s)?);
        Ok(())
    };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-h" | "--help" | "--aide" => return Ok(None),
            "-V" | "--version" => {
                println!("hyprdesk-note {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            "-n" | "--new" | "--nouvelle" => l.demande.nouvelle = true,
            "--folder" | "--dossier" => {
                let v = it.next().ok_or("--folder : dossier manquant")?;
                l.dossier = Some(absolu(v)?);
            }
            "--" => {
                for f in it.by_ref() {
                    fichier(f)?;
                }
            }
            _ if a.starts_with('-') => return Err(format!("option inconnue : {a}")),
            _ => fichier(a)?,
        }
    }
    Ok(Some(l))
}

fn main() -> std::process::ExitCode {
    langue::choisir();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let l = match lire(&args) {
        Ok(Some(l)) => l,
        Ok(None) => {
            print!("{AIDE}");
            return std::process::ExitCode::SUCCESS;
        }
        Err(e) => {
            eprintln!("hyprdesk-note : {e}\n\n{AIDE}");
            return std::process::ExitCode::from(2);
        }
    };
    // Un dossier à part demande sa propre fenêtre.
    if l.dossier.is_none() && matches!(instance::prendre(&l.demande), instance::Role::Transmis) {
        return std::process::ExitCode::SUCCESS;
    }
    let (demande, dossier) = (l.demande, l.dossier);
    let resultat = iced::application(
        move || app::App::ouvrir(demande.clone(), dossier.clone()),
        app::App::update,
        app::App::view,
    )
    .title(app::App::titre)
    .theme(app::App::theme)
    .subscription(app::App::subscription)
    .exit_on_close_request(false)
    .window(iced::window::Settings {
        size: iced::Size::new(1000.0, 660.0),
        min_size: Some(iced::Size::new(420.0, 320.0)),
        platform_specific: iced::window::settings::PlatformSpecific {
            application_id: hyprdesk_note::APP_ID.into(),
            ..Default::default()
        },
        ..Default::default()
    })
    .font(include_bytes!("../../../assets/fonts/mindlog/Mindlog-Regular.ttf").as_slice())
    .font(include_bytes!("../../../assets/fonts/mindlog/Mindlog-SemiBold.ttf").as_slice())
    .default_font(iced::Font::with_name("Mindlog"))
    .run();
    if let Err(e) = resultat {
        eprintln!("hyprdesk-note : {e}");
        return std::process::ExitCode::FAILURE;
    }
    std::process::ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ligne_de_commande() {
        let l = |v: &[&str]| lire(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        let a = l(&["--folder", "/n", "/tmp/a.md", "--new"])
            .unwrap()
            .unwrap();
        assert_eq!(a.dossier, Some("/n".into()));
        assert_eq!(a.demande.fichier, Some("/tmp/a.md".into()));
        assert!(a.demande.nouvelle);
        let r = l(&["a.md"]).unwrap().unwrap().demande.fichier.unwrap();
        assert!(r.is_absolute() && r.ends_with("a.md"));
        assert!(l(&["--", "-a.md"]).unwrap().is_some());
        assert!(l(&["a", "b"]).is_err());
        assert!(l(&["--nope"]).is_err());
        assert!(l(&["--folder"]).is_err());
        assert!(l(&["-h"]).unwrap().is_none());
    }
}
