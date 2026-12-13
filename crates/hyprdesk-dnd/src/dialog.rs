//! Fenêtre de dialogue pour une autre application (MLG-600) : rattachée à
//! la fenêtre de celle-ci (xdg-foreign v2 : le `parent_window`
//! « wayland:<handle> » du portail) et modale pour elle (xdg-dialog v1).
//!
//! Comme la source de glisser, une file d'événements à part sur la
//! connexion Wayland de la fenêtre. L'`xdg_toplevel` vient de la copie
//! d'iced_winit (`iced_winit::platform::wayland::xdg_toplevel`), iced ne le
//! transmettant pas. Les objets vivent jusqu'à [`detach`] : les détruire
//! défait le rattachement.

use crate::Handles;
use iced::window;
use std::collections::HashMap;
use std::sync::Mutex;
use wayland_client::backend::{Backend, ObjectId};
use wayland_client::protocol::wl_registry::{self, WlRegistry};
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle};
use wayland_protocols::xdg::dialog::v1::client::xdg_dialog_v1::{self, XdgDialogV1};
use wayland_protocols::xdg::dialog::v1::client::xdg_wm_dialog_v1::{self, XdgWmDialogV1};
use wayland_protocols::xdg::foreign::zv2::client::zxdg_imported_v2::{self, ZxdgImportedV2};
use wayland_protocols::xdg::foreign::zv2::client::zxdg_importer_v2::{self, ZxdgImporterV2};
use wayland_protocols::xdg::shell::client::xdg_toplevel::XdgToplevel;

/// Ce qui tient le rattachement d'une fenêtre.
struct Attached {
    imported: Option<ZxdgImportedV2>,
    dialog: Option<XdgDialogV1>,
    conn: Connection,
    _queue: EventQueue<State>,
}

static ATTACHED: Mutex<Option<HashMap<window::Id, Attached>>> = Mutex::new(None);

#[derive(Default)]
struct State {
    importer: Option<ZxdgImporterV2>,
    dialogs: Option<XdgWmDialogV1>,
}

/// Ce que le rattachement a pu faire.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Outcome {
    /// Fenêtre fille de celle de l'application (xdg-foreign).
    pub parent: bool,
    /// Modale (xdg-dialog).
    pub modal: bool,
}

/// Rattache la fenêtre `window` à celle de l'application (`parent` : le
/// handle exporté, sans « wayland: ») et la rend modale si `modal`.
/// `toplevel` : son `xdg_toplevel`. Ce que le compositeur n'offre pas est
/// laissé de côté.
pub fn attach(
    window: window::Id,
    handles: Handles,
    toplevel: Option<usize>,
    parent: Option<&str>,
    modal: bool,
) -> Result<Outcome, String> {
    // Sûreté : `display` est le `wl_display` de winit, vivant tant que
    // l'application tourne ; la connexion ne le ferme pas.
    let backend = unsafe { Backend::from_foreign_display(handles.display as *mut _) };
    let conn = Connection::from_backend(backend);
    let mut queue: EventQueue<State> = conn.new_event_queue();
    let qh = queue.handle();
    conn.display().get_registry(&qh, ());
    let mut state = State::default();
    queue.roundtrip(&mut state).map_err(|e| e.to_string())?;
    let mut outcome = Outcome::default();
    let mut imported = None;
    if let (Some(handle), Some(importer)) = (parent.filter(|h| !h.is_empty()), &state.importer) {
        // Sûreté : `surface` est le `wl_surface` de la fenêtre, ouverte.
        let id = unsafe { ObjectId::from_ptr(WlSurface::interface(), handles.surface as *mut _) }
            .map_err(|e| e.to_string())?;
        let surface = WlSurface::from_id(&conn, id).map_err(|e| e.to_string())?;
        let foreign = importer.import_toplevel(handle.to_owned(), &qh, ());
        foreign.set_parent_of(&surface);
        imported = Some(foreign);
        outcome.parent = true;
    }
    let mut dialog = None;
    if let (Some(pointer), Some(dialogs)) = (toplevel, &state.dialogs) {
        // Sûreté : l'`xdg_toplevel` de winit, vivant tant que la fenêtre
        // l'est ; ce proxy n'en détruit rien.
        let id = unsafe { ObjectId::from_ptr(XdgToplevel::interface(), pointer as *mut _) }
            .map_err(|e| e.to_string())?;
        let toplevel = XdgToplevel::from_id(&conn, id).map_err(|e| e.to_string())?;
        let d = dialogs.get_xdg_dialog(&toplevel, &qh, ());
        if modal {
            d.set_modal();
            outcome.modal = true;
        }
        dialog = Some(d);
    }
    conn.flush().map_err(|e| e.to_string())?;
    if imported.is_some() || dialog.is_some() {
        ATTACHED
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_or_insert_with(HashMap::new)
            .insert(
                window,
                Attached {
                    imported,
                    dialog,
                    conn,
                    _queue: queue,
                },
            );
    }
    Ok(outcome)
}

/// La fenêtre se ferme : le rattachement est défait.
pub fn detach(window: window::Id) {
    let attached = ATTACHED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_mut()
        .and_then(|m| m.remove(&window));
    if let Some(a) = attached {
        if let Some(d) = a.dialog {
            d.destroy();
        }
        if let Some(i) = a.imported {
            i.destroy();
        }
        let _ = a.conn.flush();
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
        if let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        {
            if interface == ZxdgImporterV2::interface().name {
                state.importer = Some(registry.bind(name, version.min(1), qh, ()));
            } else if interface == XdgWmDialogV1::interface().name {
                state.dialogs = Some(registry.bind(name, version.min(1), qh, ()));
            }
        }
    }
}

macro_rules! sans_evenement {
    ($($t:ty => $e:ty),* $(,)?) => {$(
        impl Dispatch<$t, ()> for State {
            fn event(_: &mut Self, _: &$t, _: $e, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
        }
    )*};
}

sans_evenement!(
    ZxdgImporterV2 => zxdg_importer_v2::Event,
    ZxdgImportedV2 => zxdg_imported_v2::Event,
    XdgWmDialogV1 => xdg_wm_dialog_v1::Event,
    XdgDialogV1 => xdg_dialog_v1::Event,
    XdgToplevel => wayland_protocols::xdg::shell::client::xdg_toplevel::Event,
);
