//! Glisser entre HyprFiles et le bureau hyprdesk (MLG-515).
//!
//! iced ne sait pas ouvrir un glissé Wayland vers une autre application.
//! Mais sous Wayland, le relâchement revient à la surface où le glissé a
//! commencé, même hors d'elle. Le pont s'appuie sur ce fait :
//!
//! - **HyprFiles → bureau** : un glissé relâché hors de la fenêtre demande
//!   au démon hyprdesk (sa socket de commande) ce qui est sous le pointeur
//!   ([`ask_desktop`]). La réponse est un dossier, la Corbeille, une prise en
//!   charge par le bureau lui-même, ou rien. HyprFiles fait le transfert avec
//!   son propre moteur (conflits, Annuler).
//! - **Bureau → HyprFiles** : une icône lâchée sur une fenêtre HyprFiles est
//!   passée à HyprFiles par sa ligne de commande ([`drop_args`] :
//!   `hyprdesk-scout drop …`), qui la dépose dans le dossier affiché.
//!
//! Sans hyprdesk, [`ask_desktop`] échoue : HyprFiles reste autonome.
//!
//! Hors de sa fenêtre, HyprFiles ne peut rien dessiner : pendant qu'un
//! glissé en sort, il demande au bureau d'afficher l'icône sous le pointeur
//! ([`show_ghost`] : `drag-ghost show <uri>…`, puis `drag-ghost hide`).
//!
//! Requête sur la socket de hyprdesk (une ligne) :
//! `drop-query <auto|copy|move> <uri> <uri>…` ; réponse :
//! `folder <uri>`, `trash`, `taken` ou `none`.

use crate::transfer::Keys;
use crate::uri;
use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

/// Mot de la requête.
pub const QUERY: &str = "drop-query";

/// Attente maximale de la réponse du bureau.
const WAIT: Duration = Duration::from_secs(3);

/// Ce que le bureau fait d'un dépôt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeskTarget {
    /// À déposer dans ce dossier : un dossier du bureau, ou ~/Bureau (les
    /// icônes y sont déjà placées sous le pointeur).
    Folder(PathBuf),
    /// Lâché sur la Corbeille du bureau.
    Trash,
    /// Le bureau s'en est chargé (icônes-raccourcis, sans toucher au fichier).
    Taken,
}

fn keys_word(keys: Keys) -> &'static str {
    if keys.ctrl {
        "copy"
    } else if keys.shift {
        "move"
    } else {
        "auto"
    }
}

fn word_keys(word: &str) -> Option<Keys> {
    Some(match word {
        "copy" => Keys {
            ctrl: true,
            shift: false,
        },
        "move" => Keys {
            ctrl: false,
            shift: true,
        },
        "auto" => Keys::default(),
        _ => return None,
    })
}

/// Ligne de requête (sans `\n`) ; `None` sans chemin local absolu.
pub fn query_line(paths: &[PathBuf], keys: Keys) -> Option<String> {
    let uris: Vec<String> = paths.iter().filter_map(|p| uri::from_path(p)).collect();
    (!uris.is_empty()).then(|| format!("{QUERY} {} {}", keys_word(keys), uris.join(" ")))
}

/// Requête reçue : ce qui suit `drop-query `.
pub fn parse_query(rest: &str) -> Option<(Keys, Vec<PathBuf>)> {
    let mut words = rest.split_whitespace();
    let keys = word_keys(words.next()?)?;
    let paths: Vec<PathBuf> = words.map(uri::to_path).collect::<Option<_>>()?;
    (!paths.is_empty()).then_some((keys, paths))
}

/// Réponse du bureau (sans `\n`).
pub fn reply_line(target: Option<&DeskTarget>) -> String {
    match target {
        Some(DeskTarget::Folder(path)) => match uri::from_path(path) {
            Some(u) => format!("folder {u}"),
            None => "none".into(),
        },
        Some(DeskTarget::Trash) => "trash".into(),
        Some(DeskTarget::Taken) => "taken".into(),
        None => "none".into(),
    }
}

pub fn parse_reply(line: &str) -> Option<DeskTarget> {
    let line = line.trim();
    match line {
        "trash" => Some(DeskTarget::Trash),
        "taken" => Some(DeskTarget::Taken),
        _ => line
            .strip_prefix("folder ")
            .and_then(uri::to_path)
            .map(DeskTarget::Folder),
    }
}

/// Mot des demandes de fantôme.
pub const GHOST: &str = "drag-ghost";

/// Demande de fantôme reçue : ce qui suit `drag-ghost ` ; `Some(paths)`
/// pour l'afficher, `Some(vide)` pour le retirer.
pub fn parse_ghost(rest: &str) -> Option<Vec<PathBuf>> {
    let mut words = rest.split_whitespace();
    match words.next()? {
        "hide" => Some(Vec::new()),
        "show" => {
            let paths: Vec<PathBuf> = words.map(uri::to_path).collect::<Option<_>>()?;
            (!paths.is_empty()).then_some(paths)
        }
        _ => None,
    }
}

/// Ligne de demande : afficher l'icône de `paths` (vide : la retirer).
pub fn ghost_line(paths: &[PathBuf]) -> String {
    let uris: Vec<String> = paths.iter().filter_map(|p| uri::from_path(p)).collect();
    if uris.is_empty() {
        format!("{GHOST} hide")
    } else {
        format!("{GHOST} show {}", uris.join(" "))
    }
}

/// Le bureau affiche (ou retire, `paths` vide) l'icône des éléments glissés
/// hors de la fenêtre. Sans réponse attendue ; sans hyprdesk, rien.
pub fn show_ghost(paths: &[PathBuf]) {
    let Some(socket) = hyprdesk_socket() else {
        return;
    };
    // Un seul fil d'envoi : afficher puis retirer arrivent dans cet ordre.
    static SENDER: OnceLock<Mutex<Sender<(PathBuf, String)>>> = OnceLock::new();
    let sender = SENDER.get_or_init(|| {
        let (tx, rx) = channel::<(PathBuf, String)>();
        std::thread::spawn(move || {
            for (socket, line) in rx {
                if let Ok(mut stream) = UnixStream::connect(socket) {
                    let _ = stream.set_write_timeout(Some(WAIT));
                    let _ = stream.set_read_timeout(Some(WAIT));
                    let _ = stream.write_all(format!("{line}\n").as_bytes());
                    let _ = stream.shutdown(std::net::Shutdown::Write);
                    let _ = stream.read(&mut [0; 64]);
                }
            }
        });
        Mutex::new(tx)
    });
    if let Ok(tx) = sender.lock() {
        let _ = tx.send((socket, ghost_line(paths)));
    }
}

/// Socket de commande du démon hyprdesk de la session Hyprland.
fn hyprdesk_socket() -> Option<PathBuf> {
    let runtime = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?);
    let instance = std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE")?;
    Some(runtime.join("hypr").join(instance).join("hyprdesk.sock"))
}

/// Demande au bureau ce qu'il fait de `paths` lâchés sous le pointeur ;
/// `Ok(None)` s'il n'en veut pas (pas de bureau sous le pointeur), `Err`
/// sans hyprdesk.
pub fn ask_desktop(paths: &[PathBuf], keys: Keys) -> io::Result<Option<DeskTarget>> {
    let line = query_line(paths, keys)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no local path"))?;
    let socket = hyprdesk_socket()
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no Hyprland session"))?;
    let mut stream = UnixStream::connect(socket)?;
    stream.set_read_timeout(Some(WAIT))?;
    stream.set_write_timeout(Some(WAIT))?;
    stream.write_all(format!("{line}\n").as_bytes())?;
    stream.shutdown(std::net::Shutdown::Write)?;
    let mut reply = String::new();
    stream.take(64 * 1024).read_to_string(&mut reply)?;
    Ok(parse_reply(&reply))
}

/// Arguments de `hyprdesk-scout` pour déposer `paths` dans la fenêtre
/// HyprFiles de titre `window` (le bureau les passe tels quels).
pub fn drop_args(paths: &[PathBuf], keys: Keys, window: Option<&str>) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec!["drop".into()];
    match keys_word(keys) {
        "copy" => args.push("--copy".into()),
        "move" => args.push("--move".into()),
        _ => {}
    }
    if let Some(title) = window {
        args.push("--window".into());
        args.push(title.into());
    }
    args.push("--".into());
    args.extend(paths.iter().map(|p| p.as_os_str().to_owned()));
    args
}
