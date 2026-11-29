//! Débit du moteur seul (analyseur + écran), sans rendu :
//! `cargo run --release -p hyprterm-vt --example debit -- fichier…`
use hyprterm_vt::{Handler, Parser, Screen};

/// Écran qui ne fait rien : coût de l'analyseur seul.
struct Rien;
impl Handler for Rien {}
use std::time::Instant;

fn main() {
    for path in std::env::args().skip(1) {
        let data = std::fs::read(&path).expect("lecture");
        let mut screen = Screen::new(69, 91, 10_000);
        let mut parser = Parser::new();
        let start = Instant::now();
        for chunk in data.chunks(64 * 1024) {
            parser.feed(chunk, &mut screen);
        }
        let s = start.elapsed().as_secs_f64();
        let mut p = Parser::new();
        let t = Instant::now();
        for chunk in data.chunks(64 * 1024) {
            p.feed(chunk, &mut Rien);
        }
        println!("  analyseur seul : {:.3} s", t.elapsed().as_secs_f64());
        println!(
            "{path} : {:.1} Mo en {s:.3} s ({:.0} Mo/s)",
            data.len() as f64 / 1e6,
            data.len() as f64 / 1e6 / s
        );
    }
}
