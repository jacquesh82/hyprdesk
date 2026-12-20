//! HyprNote (`hyprdesk-note`) : bloc-notes de hyprdesk, texte brut et
//! Markdown. Autant de fenêtres que voulu, une par processus ; ouvrir un
//! fichier déjà ouvert donne le focus à sa fenêtre (instance.rs).

mod app;
mod coloration;
mod config;
mod explorateur;
mod fouille;
mod instance;
mod langue;
mod plugins;
mod ui;

use std::path::PathBuf;

use app::Demande;

const AIDE: &str = "\
hyprdesk-note (HyprNote) — bloc-notes, texte brut et Markdown

Usage : hyprnote [<fichier>] [--new] [--new-window] [--folder <dossier>]

  <fichier>     ouvre ce fichier (créé à l'enregistrement s'il n'existe pas) ;
                déjà ouvert : sa fenêtre passe devant, sur son onglet ; une
                fenêtre HyprNote sur ce bureau : un onglet chez elle
  --new         commence une nouvelle note
  --new-window  une fenêtre de plus, même sur un fichier déjà ouvert
                (sans fichier, une seconde fenêtre commence une nouvelle note)
  --folder    dossier des notes pour cette fenêtre
              (sinon « dossier » de ~/.config/hyprnote/config.json,
              sinon <Documents>/Notes)
";

#[derive(Debug, Default, PartialEq)]
struct Ligne {
    demande: Demande,
    dossier: Option<PathBuf>,
    fenetre: bool,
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
            "-w" | "--new-window" | "--fenetre" => l.fenetre = true,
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
    let (mut demande, dossier) = (l.demande, l.dossier);
    match instance::prendre(&demande, l.fenetre) {
        instance::Role::Transmis => return std::process::ExitCode::SUCCESS,
        // Une fenêtre de plus, sans fichier : une page blanche plutôt que la
        // dernière note, sans doute déjà ouverte à côté.
        instance::Role::Fenetre { autres: true } if demande.fichier.is_none() => {
            demande.nouvelle = true;
        }
        instance::Role::Fenetre { .. } => {}
    }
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
    instance::quitter();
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
        assert!(l(&["--new-window"]).unwrap().unwrap().fenetre);
    }
}
