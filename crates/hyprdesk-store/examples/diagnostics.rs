//! Rapport de la page Diagnostics, en attendant la fenêtre :
//! `cargo run -p hyprdesk-store --example diagnostics [-- --demo]`.
//! Crée au besoin les bases de HyprStore dans ses dossiers XDG, rien d'autre.

use hyprdesk_store::{Registre, chemins::Chemins, diagnostics::Rapport, langue};

fn main() {
    langue::choisir();
    let Some(chemins) = Chemins::depuis_env() else {
        eprintln!("HOME absent : dossiers XDG introuvables");
        std::process::exit(1);
    };
    let registre = if std::env::args().any(|a| a == "--demo") {
        Registre::avec_demo()
    } else {
        Registre::systeme()
    };
    print!("{}", Rapport::rassembler(&chemins, &registre).texte());
}
