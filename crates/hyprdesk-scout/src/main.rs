mod app;
mod browser;
mod cli;
mod config;
mod dbus;
mod fs;
mod ipc;
mod locale;
mod metadata;
mod model;
mod occupancy;
mod operations;
mod preview;
mod theme;
mod ui;
mod watch;

fn main() -> std::process::ExitCode {
    let roots = config::Roots::new();
    let request = match cli::parse(std::env::args_os().skip(1).collect(), &roots) {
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
    let server = match ipc::start(&request) {
        Ok(ipc::Endpoint::Forwarded) => return std::process::ExitCode::SUCCESS,
        Ok(ipc::Endpoint::Server(server)) => Some(server),
        Ok(ipc::Endpoint::Disabled) => None,
        Err(error) => {
            eprintln!("hyprdesk-scout · IPC: {error}");
            return std::process::ExitCode::FAILURE;
        }
    };
    let result = iced::daemon(
        move || app::App::boot(roots.clone(), request.clone(), server.clone()),
        app::App::update,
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
    if let Err(error) = result {
        eprintln!("hyprdesk-scout: {error}");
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
