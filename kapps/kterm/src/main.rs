//! HyprTerm : terminal iced, autonome, intégré à hyprdesk quand il est là
//! (thème en direct). Un serveur unique tient toutes les fenêtres, leurs
//! onglets et leurs panneaux (MLG-452).

#![cfg_attr(windows, windows_subsystem = "windows")]

mod app;
mod cli;
mod complete;
mod composition;
mod config;
mod dock;
mod env;
mod finder;
mod history;
mod hypr;
#[cfg(unix)]
mod integration;
#[cfg(unix)]
mod ipc;
mod journal;
mod memoire;
mod notify;
mod options;
mod picker;
mod plugins;
mod prefs;
#[cfg(unix)]
mod remote;
mod request;
mod secrets;
mod settings_cli;
mod shortcuts;
mod suggest;
mod term;
mod tint;
mod ui;
#[cfg(unix)]
mod veille;

fn main() -> std::process::ExitCode {
    // Au double-clic, aucune console n'est créée. Depuis un shell, rattache
    // ses flux pour que --help et les erreurs de lancement y restent lisibles.
    #[cfg(windows)]
    let from_console = unsafe {
        use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
        AttachConsole(ATTACH_PARENT_PROCESS) != 0
    };
    // Langue : HYPRDESK_LANG, sinon le réglage `language` de hyprdesk s'il
    // est installé, sinon l'environnement.
    let config = hyprdesk_compositeur::bureau::dossier_config().join("hyprdesk.lua");
    hyprdesk_i18n::init_cli(&config);
    let args = match cli::parse(std::env::args_os().skip(1)) {
        Ok(cli::Cli::Run(a)) => a,
        Ok(cli::Cli::Print(msg)) => {
            println!("{}", hyprdesk_i18n::tr_lines(&msg));
            return std::process::ExitCode::SUCCESS;
        }
        Ok(cli::Cli::Settings(a)) => return settings_cli::run(&a),
        #[cfg(unix)]
        Ok(cli::Cli::Remote(a)) => return remote::client(a),
        #[cfg(windows)]
        Ok(cli::Cli::Remote(_)) => {
            eprintln!(
                "hyprterm : {}",
                hyprdesk_i18n::tr("la commande à distance n'existe pas encore sous Windows")
            );
            return std::process::ExitCode::from(2);
        }
        Err(e) => {
            eprintln!("hyprterm : {}", hyprdesk_i18n::tr_lines(&e));
            return std::process::ExitCode::from(2);
        }
    };
    // Dit ici, où l'erreur se lit, plutôt que dans la fenêtre du serveur.
    if let Some(name) = &args.layout
        && let Err(e) = composition::named(name)
    {
        eprintln!("hyprterm : {e}");
        return std::process::ExitCode::from(2);
    }
    let request = request::Request::here(args);
    #[cfg(windows)]
    let request = request::Request {
        cwd: if from_console {
            request.cwd
        } else {
            std::env::home_dir().or(request.cwd)
        },
        ..request
    };
    #[cfg(unix)]
    let server = if request.args.standalone {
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
    // Journal des gels et des arrêts brutaux : seulement pour le processus
    // qui tient les fenêtres, pas celui qui transmet sa demande au serveur.
    journal::init();
    let result = iced::daemon(
        move || {
            app::App::boot(
                request.clone(),
                #[cfg(unix)]
                server.clone(),
            )
        },
        |app: &mut app::App, message| journal::busy(|| app.update(message)),
        app::App::view,
    )
    .executor::<memoire::Executor>()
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
        Ok(()) => {
            journal::stopped("fin ordinaire");
            std::process::ExitCode::SUCCESS
        }
        Err(e) => {
            journal::stopped(&format!("erreur : {e}"));
            eprintln!("hyprterm : {e}");
            std::process::ExitCode::FAILURE
        }
    }
}
