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
//! tels que la source les a écrits.

use std::io::Read;
use std::os::fd::{FromRawFd, OwnedFd};
use std::sync::{Mutex, OnceLock};

use sctk::data_device_manager::data_device::DataDeviceData;
use sctk::reexports::client::protocol::wl_data_device::WlDataDevice;
use sctk::reexports::client::protocol::wl_data_device_manager::DndAction;
use sctk::reexports::client::protocol::wl_surface::WlSurface;
use sctk::reexports::client::{Connection, Proxy};

/// Type des listes de fichiers.
pub const URI_LIST: &str = "text/uri-list";

/// Types acceptés, du préféré au moins bon : listes de fichiers (freedesktop,
/// KDE), lien de Firefox (UTF-16), texte (chemins ou URI, une par ligne).
pub const ACCEPTED: [&str; 6] = [
    URI_LIST,
    "application/x-kde4-urilist",
    "text/x-moz-url",
    "text/plain;charset=utf-8",
    "UTF8_STRING",
    "text/plain",
];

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

static HOOK: OnceLock<Hook> = OnceLock::new();
/// Surface survolée par un glisser accepté, et le type qui sera lu.
static CURRENT: Mutex<Option<(usize, String)>> = Mutex::new(None);

/// Pose le crochet qui reçoit les glissers de fichiers ; un seul par
/// processus (`false` s'il l'était déjà).
pub fn set_dnd_hook(hook: impl Fn(DndEvent) + Send + Sync + 'static) -> bool {
    HOOK.set(Box::new(hook)).is_ok()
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
    let mut fds = [0; 2];
    // Sûreté : `fds` a la taille que `pipe2` attend.
    if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
        return;
    }
    // Sûreté : descripteurs neufs, chacun possédé une seule fois.
    let (read, write) = unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) };
    sctk::data_device_manager::data_offer::receive_to_fd(offer.inner(), mime.clone(), write);
    let _ = conn.flush();
    let (x, y) = (offer.x, offer.y);
    let conn = conn.clone();
    // La source peut être ce processus même, servie par un autre fil : la
    // lecture ne doit pas bloquer celui du presse-papiers.
    let _ = std::thread::Builder::new().name("dnd-receive".into()).spawn(move || {
        let mut data = Vec::new();
        let _ = std::fs::File::from(read).take(64 << 20).read_to_end(&mut data);
        // Accepté à l'entrée, lâché avec une action choisie : `finish` est
        // permis (sinon le compositeur n'aurait pas envoyé `drop`).
        offer.finish();
        let _ = conn.flush();
        emit(DndEvent::Drop { surface, x, y, mime, data, action });
    });
}
