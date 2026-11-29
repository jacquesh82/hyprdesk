//! HyprTerm : terminal iced, autonome, intégré à hyprdesk quand il est là
//! (thème en direct). Une fenêtre, un shell (onglets et panneaux : MLG-452).

mod app;
mod cli;
mod env;

fn main() -> std::process::ExitCode {
    let args = match cli::parse(std::env::args_os().skip(1)) {
        Ok(cli::Cli::Run(a)) => a,
        Ok(cli::Cli::Print(msg)) => {
            println!("{msg}");
            return std::process::ExitCode::SUCCESS;
        }
        Err(e) => {
            eprintln!("hyprterm : {e}");
            return std::process::ExitCode::from(2);
        }
    };
    let result = iced::application(
        move || app::App::boot(args.clone()),
        app::App::update,
        app::App::view,
    )
    .title(app::App::title)
    .subscription(app::App::subscription)
    .theme(app::App::theme)
    .window(iced::window::Settings {
        size: iced::Size::new(900.0, 560.0),
        platform_specific: iced::window::settings::PlatformSpecific {
            application_id: "hyprterm".into(),
            ..Default::default()
        },
        ..Default::default()
    })
    .run();
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("hyprterm : {e}");
            std::process::ExitCode::FAILURE
        }
    }
}
