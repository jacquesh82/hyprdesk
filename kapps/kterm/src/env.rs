//! Environnement du programme lancé.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Dossiers où chercher une entrée terminfo.
fn terminfo_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(t) = std::env::var_os("TERMINFO") {
        dirs.push(PathBuf::from(t));
    }
    if let Some(home) = std::env::var_os("HOME") {
        dirs.push(Path::new(&home).join(".terminfo"));
    }
    if let Some(list) = std::env::var_os("TERMINFO_DIRS") {
        dirs.extend(std::env::split_paths(&list));
    }
    dirs.extend(["/usr/share/terminfo", "/usr/lib/terminfo", "/etc/terminfo"].map(PathBuf::from));
    dirs
}

/// L'entrée terminfo `name` est installée.
pub fn has_terminfo(name: &str) -> bool {
    let Some(first) = name.chars().next() else {
        return false;
    };
    let hex = format!("{:x}", first as u32);
    terminfo_dirs()
        .iter()
        .any(|d| d.join(first.to_string()).join(name).exists() || d.join(&hex).join(name).exists())
}

/// `TERM` annoncé : `xterm-kitty` (protocoles de kitty) si son entrée
/// terminfo est installée, sinon `xterm-256color`.
pub fn term() -> &'static str {
    if has_terminfo("xterm-kitty") {
        "xterm-kitty"
    } else {
        "xterm-256color"
    }
}

/// Variables posées pour le programme.
pub fn vars() -> Vec<(OsString, OsString)> {
    vec![
        ("TERM".into(), term().into()),
        ("COLORTERM".into(), "truecolor".into()),
        ("TERM_PROGRAM".into(), "HyprTerm".into()),
        (
            "TERM_PROGRAM_VERSION".into(),
            env!("CARGO_PKG_VERSION").into(),
        ),
    ]
}

/// Variables héritées à retirer : celles d'un kitty parent, qui feraient
/// croire au programme qu'il tourne dans kitty.
pub fn removed() -> Vec<OsString> {
    std::env::vars_os()
        .map(|(k, _)| k)
        .filter(|k| {
            k.to_str()
                .is_some_and(|k| k.starts_with("KITTY_") || k == "WINDOWID" || k == "VTE_VERSION")
        })
        .collect()
}
