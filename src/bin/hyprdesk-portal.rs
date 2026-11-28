//! `hyprdesk-portal` : binaire dédié du backend de portail hyprdesk
//! (`org.freedesktop.impl.portal.desktop.hyprdesk`, MLG-384). Tient le nom du
//! backend sur le bus de session, activé par D-Bus ou supervisé par systemd :
//! redémarrer ou mettre à jour le démon ne le coupe pas. Les interfaces du
//! portail servies par hyprdesk s'y branchent une à une ; sans interface
//! servie, il tient le nom et attend (le portail ne l'appelle pas).
//!
//!   hyprdesk-portal          le socle, jusqu'à l'arrêt

use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let _config = match hyprdesk::companion::start(hyprdesk::companion::PORTAL, &mut args) {
        Ok(c) => c,
        Err(code) => return code,
    };
    match args.first().map(String::as_str) {
        None => {
            // Journal comme le démon (HYPRDESK_LOG réglable, sans le bruit du
            // rendu : ce binaire ne dessine rien).
            let filter = tracing_subscriber::EnvFilter::try_from_env("HYPRDESK_LOG")
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
            tracing_subscriber::fmt()
                .with_env_filter(filter)
                .with_target(false)
                .init();
            match tokio::runtime::Runtime::new() {
                Ok(rt) => rt.block_on(hyprdesk::portal_socle::service()),
                Err(e) => {
                    tracing::error!("portail : moteur async : {e}");
                    ExitCode::FAILURE
                }
            }
        }
        Some(_) => {
            eprintln!("{}", hyprdesk::tr!("usage : hyprdesk-portal"));
            ExitCode::from(2)
        }
    }
}
