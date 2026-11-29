//! `hyprdesk-index` : le démon d'index de fichiers (recherche `:f` du
//! lanceur, HyprFiles, sélecteur de fichiers), en binaire dédié (MLG-465).
//! Il ne lie ni iced, ni Lua : l'index, sa veille inotify et sa socket.
//!
//! hyprdesk le lance (au démarrage avec `index.autostart`, sinon au premier
//! `:f`) avec les réglages `index.*` en arguments ; `hyprdesk index daemon`
//! lui passe la main. Le client reste `hyprdesk index query|status|rebuild|stop`.

use std::process::ExitCode;

use hyprdesk::fileindex::{self, IndexConfig, Ressources};

fn usage() -> String {
    let profils: Vec<&str> = Ressources::TOUS.iter().map(|r| r.as_str()).collect();
    format!(
        "{}\n\n  --resources {}\n      {}\n  --paths /a,/b  --exclude nom,nom  --exclude-regex re,re\n  --exclude-ext iso,vdi  --exclude-cat vidéos  --max-size Mio\n  --interval s  --max-watches n  --owner pid",
        hyprdesk::tr!("usage : hyprdesk-index [options]"),
        profils.join(" | "),
        hyprdesk::tr!(
            "consommation : minimal (1 fil, priorité la plus basse, ¼ de cœur au plus), low (défaut), normal"
        ),
    )
}

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    // `hyprdesk-index daemon …` : même chose que sans le mot
    if args.first().is_some_and(|a| a == "daemon") {
        args.remove(0);
    }
    let mut config_path = hyprdesk::config::default_path();
    if let Some(i) = args.iter().position(|a| a == "--config" || a == "-c") {
        if let Some(p) = args.get(i + 1) {
            config_path = p.into();
        }
        args.drain(i..(i + 2).min(args.len()));
    }
    hyprdesk::i18n::init_cli(&config_path);
    match args.first().map(String::as_str) {
        Some("-V" | "--version") => {
            println!("hyprdesk-index {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        Some("-h" | "--help") => {
            println!("{}", usage());
            return ExitCode::SUCCESS;
        }
        _ => {}
    }
    if let Some(i) = args.iter().position(|a| a == "--resources")
        && let Some(v) = args.get(i + 1)
        && Ressources::parse(v).is_none()
    {
        eprintln!(
            "{}",
            hyprdesk::tr!(
                "--resources « {v} » inconnu (minimal, low, normal) : profil low",
                v = v
            )
        );
    }
    hyprdesk::fileindex::init_tracing();
    let config = IndexConfig::depuis_args(&args);
    let proprietaire = fileindex::proprietaire_args(&args);
    match fileindex::daemon::run(config, proprietaire) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{}", hyprdesk::tr!("démon d'index : {e}", e = e));
            ExitCode::FAILURE
        }
    }
}
