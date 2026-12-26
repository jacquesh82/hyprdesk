use crate::{config::Roots, model::parse_path};
use std::{
    ffi::{OsStr, OsString},
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::PathBuf,
};

pub const USAGE: &str = "HyprFiles · hyprdesk-scout
Usage: hyprdesk-scout [--detach] [PATH ...]
       hyprdesk-scout open [--new-tab | --new-window] PATH ...
       hyprdesk-scout reveal [--properties] PATH ...
       hyprdesk-scout preview PATH
       hyprdesk-scout search QUERY [PATH]
       hyprdesk-scout search \":f QUERY\" [PATH]
       hyprdesk-scout trash
       hyprdesk-scout settings | plugins
       hyprdesk-scout drop [--copy | --move] [--window TITLE] PATH ...
       hyprdesk-scout choose < REQUEST   (file chooser of the hyprdesk portal)
       hyprdesk-scout --show-in-folder on | off   (answer Show in folder of other apps)";

#[derive(Debug, Clone)]
pub enum Request {
    Restore,
    Open {
        paths: Vec<PathBuf>,
        windows: bool,
    },
    Reveal(PathBuf),
    RevealItems {
        paths: Vec<PathBuf>,
        properties: bool,
    },
    Preview(PathBuf),
    Search(String, PathBuf),
    Trash,
    Settings,
    Plugins,
    /// Fichiers lâchés depuis le bureau hyprdesk sur une fenêtre HyprFiles
    /// (MLG-515) : déposés dans le dossier qu'elle affiche. `window` : son
    /// titre, pour choisir la fenêtre ; Ctrl ou Maj tenus au lâcher.
    Drop {
        paths: Vec<PathBuf>,
        window: Option<String>,
        keys: hyprdesk_files::transfer::Keys,
    },
    /// Dialogue Ouvrir / Enregistrer du portail (MLG-597) : la demande, et
    /// la socket où `hyprfiles choose` attend les réponses.
    Choose {
        ask: Box<hyprdesk_files::chooser::Ask>,
        reply: PathBuf,
    },
}

pub enum Cli {
    Run(Request),
    Print(&'static str),
}

pub fn parse(mut args: Vec<OsString>, roots: &Roots) -> Result<Cli, String> {
    let Some(first) = args.first().and_then(|arg| arg.to_str()) else {
        return Ok(Cli::Run(if args.is_empty() {
            Request::Restore
        } else {
            Request::Open {
                paths: paths(args, roots)?,
                windows: false,
            }
        }));
    };
    let path = |value: OsString| paths(vec![value], roots).map(|mut path| path.remove(0));
    let request = match first {
        "-h" | "--help" => return Ok(Cli::Print(USAGE)),
        "-V" | "--version" => {
            return Ok(Cli::Print(concat!(
                "hyprdesk-scout ",
                env!("CARGO_PKG_VERSION")
            )));
        }
        "trash" if args.len() == 1 => Request::Trash,
        "settings" if args.len() == 1 => Request::Settings,
        "plugins" if args.len() == 1 => Request::Plugins,
        "reveal" if args.len() == 2 && args[1] != "--properties" => {
            Request::Reveal(path(args.remove(1))?)
        }
        "reveal" if args.len() > 2 => {
            args.remove(0);
            let properties = args[0] == "--properties";
            if properties {
                args.remove(0);
            }
            Request::RevealItems {
                paths: paths(args, roots)?,
                properties,
            }
        }
        "preview" if args.len() == 2 => Request::Preview(path(args.remove(1))?),
        "search" if matches!(args.len(), 2 | 3) => {
            let root = if args.len() == 3 {
                path(args.remove(2))?
            } else {
                roots.home.clone()
            };
            let query = args
                .remove(1)
                .into_string()
                .map_err(|_| "Invalid search text")?;
            Request::Search(query, root)
        }
        "drop" => {
            args.remove(0);
            let mut keys = hyprdesk_files::transfer::Keys::default();
            let mut window = None;
            loop {
                match args.first().and_then(|arg| arg.to_str()) {
                    Some("--copy") => keys.ctrl = true,
                    Some("--move") => keys.shift = true,
                    Some("--window") if args.len() > 1 => {
                        args.remove(0);
                        window = Some(
                            args[0]
                                .clone()
                                .into_string()
                                .map_err(|_| "Invalid window title")?,
                        );
                    }
                    Some("--") => {
                        args.remove(0);
                        break;
                    }
                    Some(option) if option.starts_with('-') => {
                        return Err(format!("Unknown option {option}"));
                    }
                    _ => break,
                }
                args.remove(0);
            }
            if args.is_empty() {
                return Err(USAGE.into());
            }
            Request::Drop {
                paths: paths(args, roots)?,
                window,
                keys,
            }
        }
        "open" => {
            args.remove(0);
            let mut windows = false;
            match args.first().and_then(|arg| arg.to_str()) {
                Some("--new-window") => {
                    args.remove(0);
                    windows = true;
                }
                Some("--new-tab" | "--") => {
                    args.remove(0);
                }
                Some(option) if option.starts_with('-') => {
                    return Err(format!("Unknown option {option}"));
                }
                _ => {}
            }
            if args.first().is_some_and(|arg| arg == "--") {
                args.remove(0);
            }
            if args.is_empty() {
                args.push(roots.home.clone().into_os_string());
            }
            Request::Open {
                paths: paths(args, roots)?,
                windows,
            }
        }
        "reveal" | "preview" | "search" | "trash" | "settings" | "plugins" => {
            return Err(USAGE.into());
        }
        "--" => {
            args.remove(0);
            Request::Open {
                paths: paths(args, roots)?,
                windows: false,
            }
        }
        option if option.starts_with('-') => {
            return Err(format!("Unknown option {option}\n{USAGE}"));
        }
        _ => Request::Open {
            paths: paths(args, roots)?,
            windows: false,
        },
    };
    Ok(Cli::Run(request))
}

fn paths(args: Vec<OsString>, roots: &Roots) -> Result<Vec<PathBuf>, String> {
    let cwd = std::env::current_dir().unwrap_or_else(|_| roots.home.clone());
    args.into_iter()
        .map(|arg| {
            if arg.as_bytes().starts_with(b"file:") {
                from_uri(&arg)
                    .ok_or_else(|| format!("Invalid local file URI · {}", arg.to_string_lossy()))
            } else {
                Ok(parse_path(&arg, &cwd, &roots.home))
            }
        })
        .collect()
}

pub fn from_uri(value: &OsStr) -> Option<PathBuf> {
    let raw = value.as_bytes().strip_prefix(b"file://")?;
    let raw = raw.strip_prefix(b"localhost").unwrap_or(raw);
    if !raw.starts_with(b"/") {
        return None;
    }
    let mut result = Vec::new();
    let mut i = 0;
    while i < raw.len() {
        let byte = if raw[i] == b'%' {
            let hex = std::str::from_utf8(raw.get(i + 1..i + 3)?).ok()?;
            i += 2;
            u8::from_str_radix(hex, 16).ok()?
        } else {
            if matches!(raw[i], b'?' | b'#') {
                return None;
            }
            raw[i]
        };
        if byte == 0 {
            return None;
        }
        result.push(byte);
        i += 1;
    }
    Some(PathBuf::from(OsString::from_vec(result)))
}
