//! `hyprdesk-portal` : binaire dédié du backend de portail hyprdesk
//! (`org.freedesktop.impl.portal.desktop.hyprdesk`, MLG-384). Tient le nom du
//! backend sur le bus de session, activé par D-Bus ou supervisé par systemd :
//! redémarrer ou mettre à jour le démon ne le coupe pas. Les interfaces du
//! portail servies par hyprdesk s'y branchent une à une ; sans interface
//! servie, il tient le nom et attend (le portail ne l'appelle pas).
//!
//!   hyprdesk-portal          le socle, jusqu'à l'arrêt
//!   hyprdesk-portal --selecteur-partage [--allow-token]
//!                            le sélecteur du partage d'écran, lancé par
//!                            xdg-desktop-portal-hyprland (MLG-428)
//!   hyprdesk-portal media-player …
//!                            le lecteur d'une vidéo ou d'un son du Coup
//!                            d'œil du dialogue de fichiers (MLG-462), le
//!                            même que `hyprdesk media-player`
//!   hyprdesk-portal index daemon …
//!                            l'index des fichiers (Ctrl+F du dialogue),
//!                            lancé par le dialogue quand il manque, le même
//!                            que `hyprdesk index daemon` : le portail seul
//!                            n'a pas le binaire hyprdesk (MLG-462)
//!   hyprdesk-portal relancer le socle remplacé puis le frontend relancés,
//!                            sans demande en cours (5 s d'attente au plus) :
//!                            packaging/portal/install.sh (MLG-462)

use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let config = match hyprdesk::companion::start(hyprdesk::companion::PORTAL, &mut args) {
        Ok(c) => c,
        Err(code) => return code,
    };
    match args.first().map(String::as_str) {
        None => {
            journal();
            // Le dialogue de fichiers prend le thème de cette configuration.
            hyprdesk::portal_fichiers::configurer(config);
            match tokio::runtime::Runtime::new() {
                Ok(rt) => rt.block_on(hyprdesk::portal_socle::service()),
                Err(e) => {
                    tracing::error!("portail : moteur async : {e}");
                    ExitCode::FAILURE
                }
            }
        }
        Some("media-player") => hyprdesk::media_player::cli(&args[1..]),
        Some("index") if args.get(1).map(String::as_str) == Some("daemon") => {
            journal();
            let config = hyprdesk::fileindex::config_du_demon(&args[2..]);
            let proprietaire = hyprdesk::fileindex::proprietaire_du_demon(&args[2..]);
            match hyprdesk::fileindex::daemon::run(config, proprietaire) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("{}", hyprdesk::tr!("démon d'index : {e}", e = e));
                    ExitCode::FAILURE
                }
            }
        }
        Some("relancer") => {
            journal();
            if hyprdesk::portal_relance::relancer_maintenant() {
                println!("{}", hyprdesk::tr!("portail relancé : socle et frontend"));
                ExitCode::SUCCESS
            } else {
                println!(
                    "{}",
                    hyprdesk::tr!(
                        "portail non relancé : une demande est en cours ; il relira tout à la prochaine connexion"
                    )
                );
                ExitCode::from(3)
            }
        }
        Some(a) if a == hyprdesk::portal_screencast::OPTION_SÉLECTEUR => {
            hyprdesk::portal_partage::sélecteur(&args[1..])
        }
        Some(_) => {
            eprintln!("{}", hyprdesk::tr!("usage : hyprdesk-portal"));
            ExitCode::from(2)
        }
    }
}

/// Journal comme le démon (HYPRDESK_LOG réglable, sans le bruit du rendu).
fn journal() {
    let filter = tracing_subscriber::EnvFilter::try_from_env("HYPRDESK_LOG").unwrap_or_else(|_| {
        tracing_subscriber::EnvFilter::new(
            "info,wgpu_core=warn,wgpu_hal=warn,naga=warn,iced_wgpu=warn",
        )
    });
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .init();
}
