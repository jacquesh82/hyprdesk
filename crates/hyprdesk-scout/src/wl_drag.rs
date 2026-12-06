//! Glissé Wayland vers les autres applications (MLG-561).
//!
//! iced ne sait pas ouvrir un glissé Wayland : sans ce module, des fichiers
//! glissés hors de HyprFiles n'arrivaient qu'au bureau hyprdesk, par sa socket
//! (`hyprdesk_files::bridge`). Brave, Firefox ou une application GTK ne
//! recevaient rien.
//!
//! HyprFiles partage la connexion Wayland de ses fenêtres (comme le fait déjà
//! le presse-papiers de iced) sur une file d'événements à lui, servie par un
//! fil dédié. Il y lie son propre `wl_pointer`, pour connaître le numéro de
//! série du dernier appui, et son `wl_data_device`. Quand un glissé sort de la
//! fenêtre au-dessus d'une autre application, [`start`] ouvre un vrai glissé
//! (`start_drag`) qui offre `text/uri-list`, en copie.
//!
//! La fin du glissé revient par [`outcomes`] : déposé, ou refusé. Un dépôt
//! refusé (le bureau hyprdesk ne parle pas le glisser-déposer Wayland) retombe
//! sur le pont du bureau.

use iced::futures::Stream;
use iced::futures::channel::mpsc;
use iced::stream;
use iced::window;
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use wayland_client::backend::{Backend, ObjectId};
use wayland_client::protocol::wl_data_device::{self, WlDataDevice};
use wayland_client::protocol::wl_data_device_manager::{DndAction, WlDataDeviceManager};
use wayland_client::protocol::wl_data_offer::{self, WlDataOffer};
use wayland_client::protocol::wl_data_source::{self, WlDataSource};
use wayland_client::protocol::wl_pointer::{self, WlPointer};
use wayland_client::protocol::wl_registry::{self, WlRegistry};
use wayland_client::protocol::wl_seat::{self, WlSeat};
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum, event_created_child,
};

/// Type offert : la liste d'URI que lisent navigateurs et gestionnaires de
/// fichiers.
const URI_LIST: &str = "text/uri-list";

/// Fin d'un glissé Wayland.
#[derive(Debug, Clone)]
pub enum Outcome {
    /// Lâché sur une application qui l'a accepté.
    Dropped(window::Id),
    /// Personne ne l'a pris : lâché sur le bureau, ou sur une application qui
    /// ne prend pas de fichiers.
    Refused(window::Id),
}

/// Pointeurs bruts de la fenêtre, en entiers pour passer entre fils.
#[derive(Debug, Clone, Copy)]
pub struct Handles {
    display: usize,
    pub surface: usize,
}

/// Connexion de la fenêtre, si elle est Wayland.
pub fn handles(window: &dyn iced::window::Window) -> Option<Handles> {
    use raw_window_handle::{RawDisplayHandle, RawWindowHandle};
    let display = match window.display_handle().ok()?.as_raw() {
        RawDisplayHandle::Wayland(d) => d.display.as_ptr() as usize,
        _ => return None,
    };
    let surface = match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Wayland(w) => w.surface.as_ptr() as usize,
        _ => return None,
    };
    Some(Handles { display, surface })
}

struct Shared {
    conn: Connection,
    qh: QueueHandle<State>,
    manager: WlDataDeviceManager,
    device: WlDataDevice,
}

/// `None` : pas de Wayland, ou un compositeur sans glisser-déposer.
static SHARED: OnceLock<Option<Shared>> = OnceLock::new();
/// Série du dernier appui reçu par le pointeur de HyprFiles.
static SERIAL: Mutex<Option<u32>> = Mutex::new(None);
/// Vers l'abonnement de iced.
static OUTPUT: Mutex<Option<mpsc::Sender<Outcome>>> = Mutex::new(None);

#[derive(Default)]
struct State {
    seat: Option<WlSeat>,
    manager: Option<WlDataDeviceManager>,
    pointer: Option<WlPointer>,
}

/// Source d'un glissé : la fenêtre d'où il part et ce qu'il porte.
struct Source {
    window: window::Id,
    uris: String,
}

/// Lie le pointeur et le périphérique de données sur la connexion de la
/// fenêtre ; une seule fois par processus. À appeler dès l'ouverture de la
/// première fenêtre, pour que le pointeur ait déjà vu l'appui qui lance le
/// glissé.
pub fn init(handles: Handles) {
    SHARED.get_or_init(|| connect(handles.display));
}

fn connect(display: usize) -> Option<Shared> {
    // Sûreté : `display` est le `wl_display` de winit, vivant tant que
    // l'application tourne ; la connexion ne le ferme pas (affichage
    // étranger).
    let backend = unsafe { Backend::from_foreign_display(display as *mut _) };
    let conn = Connection::from_backend(backend);
    let mut queue: EventQueue<State> = conn.new_event_queue();
    let qh = queue.handle();
    conn.display().get_registry(&qh, ());
    let mut state = State::default();
    // Les globaux, puis les capacités du siège (qui créent le pointeur).
    queue.roundtrip(&mut state).ok()?;
    queue.roundtrip(&mut state).ok()?;
    let manager = state.manager.clone()?;
    let seat = state.seat.clone()?;
    let device = manager.get_data_device(&seat, &qh, ());
    let shared = Shared {
        conn,
        qh,
        manager,
        device,
    };
    std::thread::Builder::new()
        .name("hyprfiles-dnd".into())
        .spawn(move || while queue.blocking_dispatch(&mut state).is_ok() {})
        .ok()?;
    Some(shared)
}

/// Ouvre un glissé Wayland depuis la surface `surface` de la fenêtre
/// `window`. `false` si ce n'est pas possible (pas de Wayland, aucun appui
/// vu) : le glissé interne continue.
pub fn start(window: window::Id, surface: usize, paths: &[PathBuf]) -> bool {
    let Some(shared) = SHARED.get().and_then(Option::as_ref) else {
        return false;
    };
    let Some(serial) = *SERIAL.lock().unwrap_or_else(|e| e.into_inner()) else {
        return false;
    };
    let uris = hyprdesk_files::uri::list(paths);
    if uris.is_empty() {
        return false;
    }
    // Sûreté : `surface` est le `wl_surface` de la fenêtre, ouverte.
    let Ok(id) = (unsafe { ObjectId::from_ptr(WlSurface::interface(), surface as *mut _) }) else {
        return false;
    };
    let Ok(origin) = WlSurface::from_id(&shared.conn, id) else {
        return false;
    };
    let source = shared
        .manager
        .create_data_source(&shared.qh, Source { window, uris });
    source.offer(URI_LIST.into());
    if shared.manager.version() >= 3 {
        source.set_actions(DndAction::Copy);
    }
    shared
        .device
        .start_drag(Some(&source), &origin, None, serial);
    shared.conn.flush().is_ok()
}

/// Fins des glissés Wayland, pour l'abonnement de iced.
pub fn outcomes() -> impl Stream<Item = Outcome> {
    stream::channel(4, async |output| {
        *OUTPUT.lock().unwrap_or_else(|e| e.into_inner()) = Some(output);
        std::future::pending::<()>().await;
    })
}

fn emit(outcome: Outcome) {
    if let Some(output) = OUTPUT.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        let _ = output.try_send(outcome);
    }
}

impl Dispatch<WlRegistry, ()> for State {
    fn event(
        state: &mut Self,
        registry: &WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        else {
            return;
        };
        match interface.as_str() {
            "wl_seat" if state.seat.is_none() => {
                state.seat = Some(registry.bind(name, version.min(5), qh, ()));
            }
            "wl_data_device_manager" if state.manager.is_none() => {
                state.manager = Some(registry.bind(name, version.min(3), qh, ()));
            }
            _ => {}
        }
    }
}

impl Dispatch<WlSeat, ()> for State {
    fn event(
        state: &mut Self,
        seat: &WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(caps),
        } = event
            && caps.contains(wl_seat::Capability::Pointer)
            && state.pointer.is_none()
        {
            state.pointer = Some(seat.get_pointer(qh, ()));
        }
    }
}

impl Dispatch<WlPointer, ()> for State {
    fn event(
        _: &mut Self,
        _: &WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_pointer::Event::Button {
            serial,
            state: WEnum::Value(wl_pointer::ButtonState::Pressed),
            ..
        } = event
        {
            *SERIAL.lock().unwrap_or_else(|e| e.into_inner()) = Some(serial);
        }
    }
}

impl Dispatch<WlDataDeviceManager, ()> for State {
    fn event(
        _: &mut Self,
        _: &WlDataDeviceManager,
        _: <WlDataDeviceManager as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlDataDevice, ()> for State {
    fn event(
        _: &mut Self,
        _: &WlDataDevice,
        event: wl_data_device::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        // HyprFiles ne reçoit rien par ce périphérique (le presse-papiers est
        // celui de iced) : chaque offre est rendue aussitôt.
        if let wl_data_device::Event::DataOffer { id } = event {
            id.destroy();
        }
    }

    event_created_child!(State, WlDataDevice, [
        wl_data_device::EVT_DATA_OFFER_OPCODE => (WlDataOffer, ()),
    ]);
}

impl Dispatch<WlDataOffer, ()> for State {
    fn event(
        _: &mut Self,
        _: &WlDataOffer,
        _: wl_data_offer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlDataSource, Source> for State {
    fn event(
        _: &mut Self,
        source: &WlDataSource,
        event: wl_data_source::Event,
        data: &Source,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_data_source::Event::Send { mime_type, fd } if mime_type == URI_LIST => {
                let mut file = std::fs::File::from(fd);
                let _ = file.write_all(data.uris.as_bytes());
            }
            // Le dépôt a eu lieu : le fantôme peut partir, même si
            // l'application tarde à dire qu'elle a fini.
            wl_data_source::Event::DndDropPerformed => emit(Outcome::Dropped(data.window)),
            // Hyprland 0.57 n'envoie que celui-ci, sans `dnd_drop_performed`
            // (relevé le 2026-12-06, dépôt dans Brave).
            wl_data_source::Event::DndFinished => {
                source.destroy();
                emit(Outcome::Dropped(data.window));
            }
            wl_data_source::Event::Cancelled => {
                source.destroy();
                emit(Outcome::Refused(data.window));
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::futures::StreamExt;

    /// La fin d'un glissé, émise par le fil Wayland, arrive à l'abonnement.
    #[test]
    fn outcome_reaches_subscription() {
        let mut stream = Box::pin(outcomes());
        let waker = iced::futures::task::noop_waker();
        let mut cx = std::task::Context::from_waker(&waker);
        assert!(stream.poll_next_unpin(&mut cx).is_pending());
        let id = window::Id::unique();
        emit(Outcome::Refused(id));
        match stream.poll_next_unpin(&mut cx) {
            std::task::Poll::Ready(Some(Outcome::Refused(got))) => assert_eq!(got, id),
            other => panic!("{other:?}"),
        }
    }
}
