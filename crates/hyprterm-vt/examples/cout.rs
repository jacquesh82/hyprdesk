//! Coût par opération élémentaire de l'écran.
use hyprterm_vt::{Parser, Screen};
use std::time::Instant;

fn run(name: &str, data: &[u8], scrollback: usize) {
    let mut best = f64::MAX;
    for _ in 0..5 {
        let mut screen = Screen::new(69, 91, scrollback);
        let mut parser = Parser::new();
        let t = Instant::now();
        for chunk in data.chunks(64 * 1024) {
            parser.feed(chunk, &mut screen);
        }
        best = best.min(t.elapsed().as_secs_f64());
    }
    println!("{name:<28} {:>7.1} ms", best * 1e3);
}

fn main() {
    let n = 3_000_000;
    run("LF seuls, historique 10k", &b"\n".repeat(n), 10_000);
    run("LF seuls, sans historique", &b"\n".repeat(n), 0);
    run("7 car. + LF, hist. 10k", &b"1234567\n".repeat(n), 10_000);
    run(
        "7 car. + CR LF, hist. 10k",
        &b"1234567\r\n".repeat(n),
        10_000,
    );
    run("texte 24 Mo sans LF", &b"abcdefgh".repeat(n), 10_000);
}
