//! Ajout hyprdesk : réception de fichiers glissés (`text/uri-list`).
//!
//! Le périphérique de données du presse-papiers est le premier que
//! l'application crée ; Hyprland n'envoie qu'à ce premier-là les événements
//! d'un glisser-déposer. Sans ce module, ils étaient ignorés : aucune
//! application iced ne recevait de fichiers sous Wayland.
//!
//! Rien ne change tant qu'aucun crochet n'est posé ([`set_dnd_hook`]). Avec
//! un crochet, toute offre qui propose `text/uri-list` est acceptée (copie ou
//! déplacement, copie de préférence) ; la liste est lue au dépôt, dans un fil
//! à part, puis l'offre est terminée.

use std::io::Read;
use std::os::fd::{FromRawFd, OwnedFd};
use std::sync::{Mutex, OnceLock};

use sctk::data_device_manager::data_device::DataDeviceData;
use sctk::reexports::client::protocol::wl_data_device::WlDataDevice;
use sctk::reexports::client::protocol::wl_data_device_manager::DndAction;
use sctk::reexports::client::protocol::wl_surface::WlSurface;
use sctk::reexports::client::{Connection, Proxy};

/// Type accepté.
pub const URI_LIST: &str = "text/uri-list";

/// Ce que l'application apprend d'un glisser au-dessus de ses surfaces.
/// `surface` : le pointeur `wl_surface*` de la surface survolée.
#[derive(Debug, Clone)]
pub enum DndEvent {
    /// Un glisser de fichiers entre dans la surface.
    Enter { surface: usize, x: f64, y: f64 },
    /// Il s'y déplace.
    Motion { surface: usize, x: f64, y: f64 },
    /// Il en sort (aussi après un dépôt).
    Leave { surface: usize },
    /// Lâché : la liste `text/uri-list` telle que la source l'a écrite.
    Drop { surface: usize, x: f64, y: f64, uri_list: String },
}

type Hook = Box<dyn Fn(DndEvent) + Send + Sync>;

static HOOK: OnceLock<Hook> = OnceLock::new();
/// Surface survolée par un glisser de fichiers accepté.
static CURRENT: Mutex<Option<usize>> = Mutex::new(None);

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

fn current() -> Option<usize> {
    *CURRENT.lock().unwrap_or_else(|e| e.into_inner())
}

fn set_current(surface: Option<usize>) {
    *CURRENT.lock().unwrap_or_else(|e| e.into_inner()) = surface;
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
    if !offer.with_mime_types(|types| types.iter().any(|t| t == URI_LIST)) {
        return;
    }
    offer.accept_mime_type(offer.serial, Some(URI_LIST.to_string()));
    offer.set_actions(DndAction::Copy | DndAction::Move, DndAction::Copy);
    let surface = surface_key(surface);
    set_current(Some(surface));
    emit(DndEvent::Enter { surface, x, y });
}

pub(crate) fn motion(x: f64, y: f64) {
    if let Some(surface) = current() {
        emit(DndEvent::Motion { surface, x, y });
    }
}

pub(crate) fn leave() {
    if let Some(surface) = current() {
        set_current(None);
        emit(DndEvent::Leave { surface });
    }
}

pub(crate) fn drop_performed(conn: &Connection, device: &WlDataDevice) {
    let Some(surface) = current() else {
        return;
    };
    let Some(offer) = device.data::<DataDeviceData>().and_then(DataDeviceData::drag_offer) else {
        return;
    };
    let mut fds = [0; 2];
    // Sûreté : `fds` a la taille que `pipe2` attend.
    if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
        return;
    }
    // Sûreté : descripteurs neufs, chacun possédé une seule fois.
    let (read, write) = unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) };
    sctk::data_device_manager::data_offer::receive_to_fd(
        offer.inner(),
        URI_LIST.to_string(),
        write,
    );
    let _ = conn.flush();
    let (x, y) = (offer.x, offer.y);
    let conn = conn.clone();
    // La source peut être ce processus même, servie par un autre fil : la
    // lecture ne doit pas bloquer celui du presse-papiers.
    let _ = std::thread::Builder::new().name("dnd-receive".into()).spawn(move || {
        let mut uri_list = String::new();
        let _ = std::fs::File::from(read).read_to_string(&mut uri_list);
        // Accepté à l'entrée, lâché avec une action choisie : `finish` est
        // permis (sinon le compositeur n'aurait pas envoyé `drop`).
        offer.finish();
        let _ = conn.flush();
        emit(DndEvent::Drop { surface, x, y, uri_list });
    });
}
