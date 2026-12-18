//! Source : glissé Wayland vers les autres applications (MLG-561).
//!
//! Sur la connexion de la fenêtre (comme le presse-papiers de iced), une file
//! d'événements à part, servie par un fil dédié, avec son propre `wl_pointer`
//! (pour la série du dernier appui). Hyprland ne sert le presse-papiers et
//! les entrées de glisser qu'au premier `wl_data_device` du client, qui doit
//! rester celui du presse-papiers de iced : le nôtre ne sert qu'à lancer des
//! glissés (Hyprland l'accepte de n'importe lequel) et ne vit que le temps de
//! chacun. Gardé ouvert, il passait premier dès que iced recréait le sien, et
//! plus rien ne se collait dans les champs de saisie (MLG-621).

use crate::offer::Files;
use crate::{Event, pipe, registry};
use iced::window;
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

struct Shared {
    conn: Connection,
    qh: QueueHandle<State>,
    manager: WlDataDeviceManager,
    seat: WlSeat,
}

/// `None` : pas de Wayland, ou un compositeur sans glisser-déposer.
static SHARED: OnceLock<Option<Shared>> = OnceLock::new();
/// Série du dernier appui reçu par le pointeur de HyprFiles.
static SERIAL: Mutex<Option<u32>> = Mutex::new(None);
/// Périphérique du glissé en cours, rendu dès qu'il finit.
static DEVICE: Mutex<Option<WlDataDevice>> = Mutex::new(None);

/// Remplace le périphérique du glissé ; l'ancien est rendu au compositeur.
fn set_device(next: Option<WlDataDevice>) {
    let old = std::mem::replace(&mut *DEVICE.lock().unwrap_or_else(|e| e.into_inner()), next);
    if let Some(old) = old
        && old.version() >= 2
    {
        old.release();
    }
}

#[derive(Default)]
struct State {
    seat: Option<WlSeat>,
    manager: Option<WlDataDeviceManager>,
    pointer: Option<WlPointer>,
}

/// Source d'un glissé : la fenêtre d'où il part et ce qu'il porte.
struct Source {
    window: window::Id,
    files: Files,
}

/// Lie le pointeur et le gestionnaire de données sur la connexion de la
/// fenêtre ; une seule fois par processus. À appeler dès l'ouverture de la
/// première fenêtre, pour que le pointeur ait déjà vu l'appui qui lance le
/// glissé.
pub fn init(display: usize) {
    SHARED.get_or_init(|| connect(display));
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
    let shared = Shared {
        conn,
        qh,
        manager,
        seat,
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
    if hyprdesk_files::uri::list(paths).is_empty() {
        return false;
    }
    let files = Files {
        paths: paths.to_vec(),
        cut: false,
        clipboard: false,
    };
    let types = files.types();
    // Sûreté : `surface` est le `wl_surface` de la fenêtre, ouverte.
    let Ok(id) = (unsafe { ObjectId::from_ptr(WlSurface::interface(), surface as *mut _) }) else {
        return false;
    };
    let Ok(origin) = WlSurface::from_id(&shared.conn, id) else {
        return false;
    };
    let source = shared
        .manager
        .create_data_source(&shared.qh, Source { window, files });
    for mime in types {
        source.offer(mime.into());
    }
    // Copier, déplacer (un gestionnaire de fichiers déplace lui-même, selon
    // ses règles et les touches tenues) ou demander (menu de KDE).
    if shared.manager.version() >= 3 {
        source.set_actions(DndAction::Copy | DndAction::Move | DndAction::Ask);
    }
    crate::trace(&format!("source : glissé de {} élément(s)", paths.len()));
    let device = shared.manager.get_data_device(&shared.seat, &shared.qh, ());
    device.start_drag(Some(&source), &origin, None, serial);
    set_device(Some(device));
    shared.conn.flush().is_ok()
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
            wl_data_source::Event::Send { mime_type, fd } => {
                // Dans un fil à part : le portail se fait attendre, et une
                // cible peut ne jamais lire ce qu'elle a demandé.
                let files = data.files.clone();
                pipe::send(fd, move || {
                    let bytes = files.bytes(&mime_type);
                    crate::trace(&format!(
                        "source : demandé {mime_type}, {}",
                        bytes
                            .as_ref()
                            .map_or("rien à donner".into(), |b| format!("{} octets", b.len()))
                    ));
                    bytes
                });
            }
            wl_data_source::Event::Target { mime_type } => {
                crate::trace(&format!("source : la cible prendrait {mime_type:?}"));
            }
            wl_data_source::Event::Action { dnd_action } => {
                crate::trace(&format!("source : action {dnd_action:?}"));
            }
            // Le dépôt a eu lieu : le fantôme peut partir, même si
            // l'application tarde à dire qu'elle a fini.
            wl_data_source::Event::DndDropPerformed => registry::emit(Event::Dropped(data.window)),
            // Hyprland 0.57 n'envoie que celui-ci, sans `dnd_drop_performed`
            // (relevé le 2026-12-06, dépôt dans Brave).
            wl_data_source::Event::DndFinished => {
                crate::trace("source : dépôt fini");
                source.destroy();
                set_device(None);
                registry::emit(Event::Dropped(data.window));
            }
            wl_data_source::Event::Cancelled => {
                crate::trace("source : annulé (personne n'a pris le dépôt)");
                source.destroy();
                set_device(None);
                registry::emit(Event::Refused(data.window));
            }
            _ => {}
        }
    }
}
