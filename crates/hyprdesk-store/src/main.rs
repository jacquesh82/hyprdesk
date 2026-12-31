//! HyprStore (`kinesis-store`, lien `hyprstore`) : centre logiciel de
//! hyprdesk — paquets natifs, Flatpak et AppImage derrière un catalogue.

mod ui;

use hyprdesk_store::{Registre, chemins::Chemins, diagnostics::Rapport, langue};
use ui::{Demande, Page};

const AIDE: &str = "\
kinesis-store (KStore) — centre logiciel : paquets natifs, Flatpak, AppImage

Usage : kinesis-store [--page <page>] [--search <texte>] [--app <id AppStream>] [--demo]
        kinesis-store --diagnostics [--demo]
        kinesis-store --version

  --page         page ouverte : accueil, applications, categories, installees,
                 mises-a-jour, operations, paquets, sources, parametres, diagnostics
  --search       recherche ouverte (n'installe rien)
  --app          application cherchée par son identifiant AppStream (n'installe rien)
  --demo         ajoute le back-end de démonstration (données fictives)
  --diagnostics  système, outils, back-ends, caches, en texte
";

fn lire(args: &[String]) -> Result<Option<(Demande, bool)>, String> {
    let mut d = Demande::default();
    let mut diagnostics = false;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let (cle, valeur) = match a.split_once('=') {
            Some((c, v)) if c.starts_with("--") => (c, Some(v.to_string())),
            _ => (a.as_str(), None),
        };
        let mut valeur = || {
            valeur
                .clone()
                .or_else(|| it.next().cloned())
                .ok_or_else(|| format!("{cle} : valeur manquante"))
        };
        match cle {
            "-h" | "--help" | "--aide" => return Ok(None),
            "-V" | "--version" => {
                println!("{} {}", hyprdesk_store::BINAIRE, hyprdesk_store::VERSION);
                std::process::exit(0);
            }
            "--demo" => d.demo = true,
            "--diagnostics" => diagnostics = true,
            "--page" => {
                let v = valeur()?;
                d.page = Some(Page::lire(&v).ok_or_else(|| format!("page inconnue : {v}"))?);
            }
            "--search" | "--recherche" => d.recherche = Some(valeur()?),
            "--app" => d.app = Some(valeur()?),
            _ => return Err(format!("option inconnue : {a}")),
        }
    }
    Ok(Some((d, diagnostics)))
}

fn main() -> std::process::ExitCode {
    langue::choisir();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (demande, diagnostics) = match lire(&args) {
        Ok(Some(v)) => v,
        Ok(None) => {
            print!("{AIDE}");
            return std::process::ExitCode::SUCCESS;
        }
        Err(e) => {
            eprintln!("kinesis-store : {e}\n\n{AIDE}");
            return std::process::ExitCode::from(2);
        }
    };
    let Some(chemins) = Chemins::depuis_env() else {
        eprintln!("kinesis-store : HOME absent, dossiers XDG introuvables");
        return std::process::ExitCode::FAILURE;
    };
    if diagnostics {
        let registre = if demande.demo {
            Registre::avec_demo()
        } else {
            Registre::systeme()
        };
        print!("{}", Rapport::rassembler(&chemins, &registre).texte());
        return std::process::ExitCode::SUCCESS;
    }
    // Une seule fenêtre : une seconde ouverture lui passe la demande, la
    // remonte et s'arrête.
    if let ui::instance::Role::Transmis = ui::instance::prendre(&chemins, &demande) {
        return std::process::ExitCode::SUCCESS;
    }
    // « Mouvement réduit » du bureau, suivi tant que la fenêtre vit.
    let _mouvement =
        hyprdesk_theme_client::motion::follow_reduced(wonderful_iced::motion::set_reduced);
    let result = iced::application(
        move || ui::App::boot(chemins.clone(), demande.clone()),
        ui::App::update,
        ui::App::view,
    )
    .title(ui::App::title)
    .theme(ui::App::theme)
    .subscription(ui::App::subscription)
    .window(iced::window::Settings {
        size: iced::Size::new(1200.0, 800.0),
        min_size: Some(iced::Size::new(760.0, 520.0)),
        platform_specific: iced::window::settings::PlatformSpecific {
            application_id: hyprdesk_store::APP_ID.into(),
            ..Default::default()
        },
        ..Default::default()
    })
    .font(include_bytes!("../../../assets/fonts/mindlog/Mindlog-Regular.ttf").as_slice())
    .font(include_bytes!("../../../assets/fonts/mindlog/Mindlog-SemiBold.ttf").as_slice())
    .default_font(iced::Font::with_name("Mindlog"))
    .run();
    if let Err(e) = result {
        eprintln!("kinesis-store : {e}");
        return std::process::ExitCode::FAILURE;
    }
    std::process::ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ligne_de_commande() {
        let a = |v: &[&str]| lire(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        let (d, diag) = a(&["--page", "mises-a-jour", "--search=vlc", "--demo"])
            .unwrap()
            .unwrap();
        assert_eq!(d.page, Some(Page::MisesAJour));
        assert_eq!(d.recherche.as_deref(), Some("vlc"));
        assert!(d.demo && !diag);
        let (d, _) = a(&["--app", "org.videolan.VLC"]).unwrap().unwrap();
        assert_eq!(d.app.as_deref(), Some("org.videolan.VLC"));
        assert!(a(&["--diagnostics"]).unwrap().unwrap().1);
        assert!(a(&["--help"]).unwrap().is_none());
        assert!(a(&["--page"]).is_err());
        assert!(a(&["--page", "nulle-part"]).is_err());
        assert!(
            a(&["--installer", "vlc"]).is_err(),
            "aucune option n'installe"
        );
    }
}
