mod admin;
mod app;
mod apps;
mod archive;
mod archive_content;
mod backend;
mod backup;
mod bands;
mod behavior;
mod browser;
mod checksum;
mod chooser;
mod cli;
mod columns;
mod complete;
mod config;
mod dbus;
mod desktop;
mod filename;
mod finder;
mod folder_views;
mod fs;
mod hyprland;
mod info;
mod ipc;
mod keymap;
mod keyring;
mod lasso;
mod layout;
mod locale;
mod metadata;
mod model;
mod network;
mod occupancy;
mod operations;
mod pace;
mod player;
mod plugins;
mod pointer;
mod portal;
mod preview;
mod searching;
mod status;
mod tab_scroll;
mod terminal;
mod theme;
mod tour;
mod udisks;
mod ui;
mod watch;
mod zoom;

fn main() -> std::process::ExitCode {
    let mut arguments: Vec<_> = std::env::args_os().skip(1).collect();
    // Reprise en administrateur d'une opération refusée, lancée par sudo
    // depuis HyprFiles : rien d'autre, ni configuration ni fenêtre.
    if arguments.first().is_some_and(|arg| arg == admin::COMMAND) {
        return admin::main(arguments.split_off(1));
    }
    // Processus sans fenêtre qui tient les fichiers copiés (presse-papiers).
    #[cfg(target_os = "linux")]
    if arguments
        .first()
        .is_some_and(|arg| arg == hyprdesk_dnd::clipboard::COMMAND)
    {
        return hyprdesk_dnd::clipboard::serve();
    }
    let roots = config::Roots::new();
    // Le lecteur des sons et des vidéos de l'aperçu (MLG-463), lancé par
    // HyprFiles lui-même : un processus à part, comme pour le Coup d'œil.
    if arguments.first().is_some_and(|arg| arg == "media-player") {
        let args: Vec<String> = arguments[1..]
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        return hyprdesk_preview::media_player::cli(&args);
    }
    // Dialogue Ouvrir / Enregistrer du portail (MLG-597) : la demande sur
    // l'entrée standard, les réponses sur la sortie, relayées par une
    // socket depuis la fenêtre de choix (ce processus ou celui qui tourne).
    if arguments
        .first()
        .is_some_and(|arg| arg == hyprdesk_files::chooser::COMMAND)
    {
        return choose(roots);
    }
    // « Afficher dans le dossier » des autres applications (MLG-789) : le
    // service que lance le bus, sans fenêtre, et ce qui le pose.
    if arguments
        .first()
        .is_some_and(|arg| arg == hyprdesk_files::show::OPTION)
    {
        return dbus::command(&arguments[1..]);
    }
    let detach = arguments.first().is_some_and(|arg| arg == "--detach");
    if detach {
        arguments.remove(0);
    }
    let request = match cli::parse(arguments.clone(), &roots) {
        Ok(cli::Cli::Run(request)) => request,
        Ok(cli::Cli::Print(message)) => {
            println!("{message}");
            return std::process::ExitCode::SUCCESS;
        }
        Err(error) => {
            eprintln!("{error}");
            return std::process::ExitCode::from(2);
        }
    };
    if detach {
        use std::process::{Command, Stdio};
        let result = (|| -> std::io::Result<_> {
            let executable = std::env::current_exe()?;
            std::fs::create_dir_all(&roots.state)?;
            let log = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(roots.state.join("launch.log"))?;
            Command::new("setsid")
                .args(["-f", "--"])
                .arg(executable)
                .args(&arguments)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(log)
                .status()
        })();
        return match result {
            Ok(status) if status.success() => std::process::ExitCode::SUCCESS,
            Ok(status) => {
                eprintln!("kinesis-scout: {status}");
                std::process::ExitCode::FAILURE
            }
            Err(error) => {
                eprintln!("kinesis-scout: {error}");
                std::process::ExitCode::FAILURE
            }
        };
    }
    run(roots, request, None)
}

/// `hyprfiles choose` : lit la demande, ouvre la socket des réponses, puis
/// la confie à HyprFiles qui tourne ou lance HyprFiles avec elle.
fn choose(roots: config::Roots) -> std::process::ExitCode {
    let mut line = String::new();
    let ask = std::io::stdin()
        .read_line(&mut line)
        .ok()
        .and_then(|_| hyprdesk_files::chooser::Ask::parse(&line));
    let Some(ask) = ask else {
        eprintln!("hyprfiles choose: expected a request on standard input");
        return std::process::ExitCode::from(2);
    };
    let (listener, reply) = match ipc::reply_socket() {
        Ok(socket) => socket,
        Err(error) => {
            eprintln!("hyprfiles choose: {error}");
            return std::process::ExitCode::FAILURE;
        }
    };
    let relay = ipc::relay_choice(listener, reply.clone());
    let request = cli::Request::Choose {
        ask: Box::new(ask),
        reply,
    };
    run(roots, request, Some(relay))
}

fn run(
    roots: config::Roots,
    request: cli::Request,
    relay: Option<std::thread::JoinHandle<()>>,
) -> std::process::ExitCode {
    let dropping = matches!(request, cli::Request::Drop { .. });
    let server = match ipc::start(&request) {
        Ok(ipc::Endpoint::Forwarded) => {
            // Un choix confié à HyprFiles qui tourne : on attend sa réponse.
            if let Some(relay) = relay {
                let _ = relay.join();
            }
            return std::process::ExitCode::SUCCESS;
        }
        // Un dépôt va à une fenêtre ouverte : sans HyprFiles lancé, rien à faire.
        Ok(_) if dropping => {
            eprintln!("kinesis-scout: no KFiles window to drop into");
            return std::process::ExitCode::FAILURE;
        }
        Ok(ipc::Endpoint::Server(server)) => Some(server),
        Ok(ipc::Endpoint::Disabled) => None,
        Err(error) => {
            eprintln!("kinesis-scout · IPC: {error}");
            return std::process::ExitCode::FAILURE;
        }
    };
    let result = iced::daemon(
        move || app::App::boot(roots.clone(), request.clone(), server.clone()),
        app::App::step,
        app::App::view,
    )
    .title(app::App::title)
    .theme(app::App::theme)
    .subscription(app::App::subscription)
    .executor::<Executor>()
    .font(include_bytes!("../../../assets/fonts/mindlog/Mindlog-Regular.ttf").as_slice())
    .font(include_bytes!("../../../assets/fonts/mindlog/Mindlog-SemiBold.ttf").as_slice())
    .default_font(iced::Font::with_name("Mindlog"))
    .run();
    hyprdesk_files::bridge::clear_selection();
    if let Err(error) = result {
        eprintln!("kinesis-scout: {error}");
        return std::process::ExitCode::FAILURE;
    }
    std::process::ExitCode::SUCCESS
}

struct Executor(tokio::runtime::Runtime);

impl iced::Executor for Executor {
    fn new() -> std::io::Result<Self> {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .max_blocking_threads(8)
            .thread_name("hyprfiles-worker")
            .enable_all()
            .build()
            .map(Self)
    }

    fn spawn(&self, future: impl Future<Output = ()> + Send + 'static) {
        drop(self.0.spawn(future));
    }

    fn enter<T>(&self, f: impl FnOnce() -> T) -> T {
        let _guard = self.0.enter();
        f()
    }

    fn block_on<T>(&self, future: impl Future<Output = T>) -> T {
        self.0.block_on(future)
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod app_tests;
