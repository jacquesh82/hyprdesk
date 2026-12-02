//! HyprTerm : terminal iced, autonome, intégré à hyprdesk quand il est là
//! (thème en direct). Un serveur unique tient toutes les fenêtres, leurs
//! onglets et leurs panneaux (MLG-452).

mod app;
mod cli;
mod dock;
mod env;
mod hypr;
mod ipc;
mod shortcuts;
mod term;
mod ui;

fn main() -> std::process::ExitCode {
    // Langue : HYPRDESK_LANG, sinon le réglage `language` de hyprdesk s'il
    // est installé, sinon l'environnement.
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::Path::new(&h).join(".config")))
        .unwrap_or_default()
        .join("hypr/hyprdesk.lua");
    hyprdesk_i18n::init_cli(&config);
    let args = match cli::parse(std::env::args_os().skip(1)) {
        Ok(cli::Cli::Run(a)) => a,
        Ok(cli::Cli::Print(msg)) => {
            println!("{}", hyprdesk_i18n::tr_lines(&msg));
            return std::process::ExitCode::SUCCESS;
        }
        Err(e) => {
            eprintln!("hyprterm : {}", hyprdesk_i18n::tr_lines(&e));
            return std::process::ExitCode::from(2);
        }
    };
    let request = ipc::Request::here(args.clone());
    let server = if args.standalone {
        None
    } else {
        match ipc::start(&request) {
            // Un HyprTerm tournait : il ouvre la fenêtre, celui-ci s'arrête.
            Ok(ipc::Endpoint::Forwarded) => return std::process::ExitCode::SUCCESS,
            Ok(ipc::Endpoint::Server(s)) => Some(s),
            Ok(ipc::Endpoint::Disabled) => None,
            Err(e) => {
                eprintln!(
                    "{}",
                    hyprdesk_i18n::tr!(
                        "hyprterm : serveur indisponible ({e}), processus seul",
                        e = e
                    )
                );
                None
            }
        }
    };
    let result = iced::daemon(
        move || app::App::boot(request.clone(), server.clone()),
        app::App::update,
        app::App::view,
    )
    .title(app::App::title)
    .subscription(app::App::subscription)
    .theme(app::App::theme)
    // Mindlog Terminal embarquée : HyprTerm l'a partout, installée ou non ;
    // Mindlog pour l'interface (onglets, menus), comme HyprFiles.
    .font(
        include_bytes!("../../../assets/fonts/mindlog-terminal/MindlogTerminal-Regular.ttf")
            .as_slice(),
    )
    .font(
        include_bytes!("../../../assets/fonts/mindlog-terminal/MindlogTerminal-Bold.ttf")
            .as_slice(),
    )
    .font(
        include_bytes!("../../../assets/fonts/mindlog-terminal/MindlogTerminal-Italic.ttf")
            .as_slice(),
    )
    .font(
        include_bytes!("../../../assets/fonts/mindlog-terminal/MindlogTerminal-BoldItalic.ttf")
            .as_slice(),
    )
    .font(include_bytes!("../../../assets/fonts/mindlog/Mindlog-Regular.ttf").as_slice())
    .default_font(iced::Font::with_name("Mindlog"))
    .run();
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("hyprterm : {e}");
            std::process::ExitCode::FAILURE
        }
    }
}
