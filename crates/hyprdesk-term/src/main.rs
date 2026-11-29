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
            application_id: "io.github.jacquesh82.HyprTerm".into(),
            ..Default::default()
        },
        ..Default::default()
    })
    // Mindlog Terminal embarquée : HyprTerm l'a partout, installée ou non.
    .font(include_bytes!("../../../assets/fonts/mindlog-terminal/MindlogTerminal-Regular.ttf").as_slice())
    .font(include_bytes!("../../../assets/fonts/mindlog-terminal/MindlogTerminal-Bold.ttf").as_slice())
    .font(include_bytes!("../../../assets/fonts/mindlog-terminal/MindlogTerminal-Italic.ttf").as_slice())
    .font(include_bytes!("../../../assets/fonts/mindlog-terminal/MindlogTerminal-BoldItalic.ttf").as_slice())
    .run();
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("hyprterm : {e}");
            std::process::ExitCode::FAILURE
        }
    }
}
