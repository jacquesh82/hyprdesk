//! Ajout hyprdesk : réception de fichiers glissés (`text/uri-list`).
//!
//! Le périphérique de données du presse-papiers est le premier que
//! l'application crée ; Hyprland n'envoie qu'à ce premier-là les événements
//! d'un glisser-déposer. Sans ce module, ils étaient ignorés : aucune
//! application iced ne recevait de fichiers sous Wayland.
//!
//! Rien ne change tant qu'aucun crochet n'est posé ([`set_dnd_hook`]). Avec
//! un crochet, toute offre qui propose l'un des types de [`ACCEPTED`] est
//! acceptée (copie, déplacement ou « demander », copie de préférence) ; le
//! premier type offert de la liste est lu au dépôt, dans un fil à part,
//! puis l'offre est terminée. L'application reçoit le type et les octets
//! tels que la source les a écrits ; un second crochet ([`set_more_hook`])
//! peut demander un autre type quand le premier ne suffit pas (chemins d'un
//! bac à sable : la clé du portail). La source n'est pas sûre : taille et
//! durée de la lecture sont bornées.

use std::io::{Error, ErrorKind, Read};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use sctk::data_device_manager::data_device::DataDeviceData;
use sctk::reexports::client::protocol::wl_data_device::WlDataDevice;
use sctk::reexports::client::protocol::wl_data_device_manager::DndAction;
use sctk::reexports::client::protocol::wl_data_offer::WlDataOffer;
use sctk::reexports::client::protocol::wl_surface::WlSurface;
use sctk::reexports::client::{Connection, Proxy};

/// Type des listes de fichiers.
pub const URI_LIST: &str = "text/uri-list";

/// Types acceptés, du préféré au moins bon : listes de fichiers (freedesktop,
/// KDE), lien de Firefox (UTF-16), fichiers du portail (applications Flatpak),
/// texte.
pub const ACCEPTED: [&str; 10] = [
    URI_LIST,
    "application/x-kde4-urilist",
    "text/x-moz-url",
    "application/vnd.portal.filetransfer",
    "application/vnd.portal.files",
    "text/plain;charset=utf-8",
    "UTF8_STRING",
    "text/plain",
    "TEXT",
    "STRING",
];

/// Le plus qu'un dépôt puisse porter.
pub const MAX_DROP: usize = 16 << 20;
/// Attente de la source, pour chaque type demandé.
pub const DROP_WAIT: Duration = Duration::from_secs(5);

/// Ce que l'application apprend d'un glisser au-dessus de ses surfaces.
/// `surface` : le pointeur `wl_surface*` de la surface survolée.
#[derive(Debug, Clone)]
pub enum DndEvent {
    /// Un glisser entre dans la surface : les types que la source offre,
    /// celui qui sera lu (`None` : rien d'accepté), les actions qu'elle
    /// permet (`wl_data_device_manager.dnd_action`, en bits).
    Enter {
        surface: usize,
        x: f64,
        y: f64,
        offered: Vec<String>,
        chosen: Option<String>,
        actions: u32,
    },
    /// Il s'y déplace.
    Motion { surface: usize, x: f64, y: f64 },
    /// Il en sort (aussi après un dépôt).
    Leave { surface: usize },
    /// Lâché : le type lu et ses octets tels que la source les a écrits ;
    /// `action` est celle du compositeur au dépôt (en bits).
    Drop { surface: usize, x: f64, y: f64, mime: String, data: Vec<u8>, action: u32 },
}

type Hook = Box<dyn Fn(DndEvent) + Send + Sync>;

/// Type lu, ses octets, types offerts → type à lire à la place, s'il en faut un.
type More = Box<dyn Fn(&str, &[u8], &[String]) -> Option<String> + Send + Sync>;

static HOOK: OnceLock<Hook> = OnceLock::new();
static MORE: OnceLock<More> = OnceLock::new();
/// Surface survolée par un glisser accepté, et le type qui sera lu.
static CURRENT: Mutex<Option<(usize, String)>> = Mutex::new(None);

/// Pose le crochet qui reçoit les glissers de fichiers ; un seul par
/// processus (`false` s'il l'était déjà).
pub fn set_dnd_hook(hook: impl Fn(DndEvent) + Send + Sync + 'static) -> bool {
    HOOK.set(Box::new(hook)).is_ok()
}

/// Pose le crochet qui, au dépôt, demande un autre type que le premier lu ; son
/// résultat remplace le premier s'il est lisible.
pub fn set_more_hook(
    hook: impl Fn(&str, &[u8], &[String]) -> Option<String> + Send + Sync + 'static,
) -> bool {
    MORE.set(Box::new(hook)).is_ok()
}

fn emit(event: DndEvent) {
    if let Some(hook) = HOOK.get() {
        hook(event);
    }
}

fn current() -> Option<(usize, String)> {
    CURRENT.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn set_current(current: Option<(usize, String)>) {
    *CURRENT.lock().unwrap_or_else(|e| e.into_inner()) = current;
}

fn surface_key(surface: &WlSurface) -> usize {
    surface.id().as_ptr() as usize
}

pub(crate) fn enter(device: &WlDataDevice, x: f64, y: f64, surface: &WlSurface) {
    set_current(None);
    if HOOK.get().is_none() {
        return;
    }
    let Some(offer) = device.data::<DataDeviceData>().and_then(DataDeviceData::drag_offer) else {
        return;
    };
    let offered = offer.with_mime_types(|types| types.to_vec());
    let chosen = ACCEPTED.iter().find(|t| offered.iter().any(|o| o == *t)).map(|t| t.to_string());
    let surface = surface_key(surface);
    let actions = offer.source_actions.bits();
    if let Some(mime) = &chosen {
        offer.accept_mime_type(offer.serial, Some(mime.clone()));
        // « Demander » permis : sans lui, une source qui ne propose que
        // celui-là (menu de KDE) serait refusée. Résolu en copie au dépôt.
        offer.set_actions(DndAction::Copy | DndAction::Move | DndAction::Ask, DndAction::Copy);
        set_current(Some((surface, mime.clone())));
    } else {
        offer.accept_mime_type(offer.serial, None);
    }
    emit(DndEvent::Enter { surface, x, y, offered, chosen, actions });
}

pub(crate) fn motion(x: f64, y: f64) {
    if let Some((surface, _)) = current() {
        emit(DndEvent::Motion { surface, x, y });
    }
}

pub(crate) fn leave() {
    if let Some((surface, _)) = current() {
        set_current(None);
        emit(DndEvent::Leave { surface });
    }
}

pub(crate) fn drop_performed(conn: &Connection, device: &WlDataDevice) {
    let Some((surface, mime)) = current() else {
        return;
    };
    let Some(offer) = device.data::<DataDeviceData>().and_then(DataDeviceData::drag_offer) else {
        return;
    };
    let action = offer.selected_action.bits();
    // « Demander » doit être résolu avant `finish` (sinon erreur de
    // protocole) : la copie, sans danger pour la source.
    if offer.selected_action.contains(DndAction::Ask) {
        offer.set_actions(DndAction::Copy, DndAction::Copy);
    }
    let offered = offer.with_mime_types(|types| types.to_vec());
    let (x, y) = (offer.x, offer.y);
    let conn = conn.clone();
    // Demandé ici, avant tout autre événement ; lu dans un fil à part : la
    // source peut être ce processus même, servie par un autre fil, et la
    // lecture ne doit pas bloquer celui du presse-papiers.
    let first = request(&conn, offer.inner(), &mime);
    let _ = std::thread::Builder::new().name("dnd-receive".into()).spawn(move || {
        let mut mime = mime;
        let mut data = first.and_then(|fd| read_bounded(fd, MAX_DROP, DROP_WAIT));
        let more = MORE.get().and_then(|more| {
            more(&mime, data.as_deref().unwrap_or_default(), &offered)
                .filter(|next| *next != mime && offered.contains(next))
        });
        if let Some(next) = more
            && let Ok(bytes) = request(&conn, offer.inner(), &next)
                .and_then(|fd| read_bounded(fd, MAX_DROP, DROP_WAIT))
            && !bytes.is_empty()
        {
            mime = next;
            data = Ok(bytes);
        }
        // Accepté à l'entrée, lâché avec une action choisie : `finish` est
        // permis (sinon le compositeur n'aurait pas envoyé `drop`).
        offer.finish();
        let _ = conn.flush();
        let data = data.unwrap_or_default();
        emit(DndEvent::Drop { surface, x, y, mime, data, action });
    });
}

/// Demande `mime` à la source ; le côté à lire du tube.
fn request(conn: &Connection, offer: &WlDataOffer, mime: &str) -> std::io::Result<OwnedFd> {
    let mut fds = [0; 2];
    // Sûreté : `fds` a la taille que `pipe2` attend.
    if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
        return Err(Error::last_os_error());
    }
    // Sûreté : descripteurs neufs, chacun possédé une seule fois.
    let (read, write) = unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) };
    sctk::data_device_manager::data_offer::receive_to_fd(offer, mime.to_owned(), write);
    let _ = conn.flush();
    Ok(read)
}

/// Lit un tube jusqu'à sa fermeture : `max` octets et `wait` au plus, une
/// erreur au-delà (une liste coupée en route ne vaut rien).
pub fn read_bounded(fd: OwnedFd, max: usize, wait: Duration) -> std::io::Result<Vec<u8>> {
    let deadline = Instant::now() + wait;
    let mut file = std::fs::File::from(fd);
    let mut data = Vec::new();
    let mut buffer = [0; 16 << 10];
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(ErrorKind::TimedOut.into());
        }
        let mut poll = libc::pollfd { fd: file.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        // Sûreté : un seul `pollfd`, vivant pendant l'appel.
        match unsafe { libc::poll(&mut poll, 1, left.as_millis().clamp(1, 60_000) as i32) } {
            0 => continue,
            n if n < 0 => {
                let err = Error::last_os_error();
                if err.kind() == ErrorKind::Interrupted {
                    continue;
                }
                return Err(err);
            },
            _ => (),
        }
        match file.read(&mut buffer) {
            Ok(0) => return Ok(data),
            Ok(n) if data.len() + n > max => return Err(ErrorKind::InvalidData.into()),
            Ok(n) => data.extend_from_slice(&buffer[..n]),
            Err(err) if err.kind() == ErrorKind::Interrupted => (),
            Err(err) => return Err(err),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn pipe() -> (OwnedFd, std::fs::File) {
        let mut fds = [0; 2];
        // Sûreté : comme dans `request`.
        unsafe {
            assert_eq!(libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC), 0);
            (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1]).into())
        }
    }

    #[test]
    fn lecture_bornee() {
        let wait = Duration::from_millis(80);
        let (read, mut write) = pipe();
        write.write_all(b"abc").unwrap();
        drop(write);
        assert_eq!(read_bounded(read, 3, wait).unwrap(), b"abc");
        // Trop gros.
        let (read, mut write) = pipe();
        write.write_all(b"abcd").unwrap();
        drop(write);
        assert_eq!(read_bounded(read, 3, wait).unwrap_err().kind(), ErrorKind::InvalidData);
        // Une source qui ne ferme jamais.
        let (read, _write) = pipe();
        assert_eq!(read_bounded(read, 3, wait).unwrap_err().kind(), ErrorKind::TimedOut);
    }
}
