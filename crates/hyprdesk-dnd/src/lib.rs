//! Glisser-déposer de fichiers sous Wayland pour les applications iced de
//! hyprdesk : HyprFiles, HyprTerm (MLG-561, MLG-562).
//!
//! iced (par winit) ne sait ni ouvrir un glissé Wayland vers une autre
//! application, ni recevoir des fichiers lâchés sur ses fenêtres. Ce crate
//! fait les deux sur la connexion Wayland des fenêtres :
//!
//! - **source** ([`start`]) : un glissé qui offre `text/uri-list`, en copie,
//!   sur un `wl_data_device` à lui, ouvert le temps du glissé ;
//! - **cible** : les fichiers lâchés sur une fenêtre enregistrée arrivent en
//!   [`Event::Received`], un texte en [`Event::Text`]. Hyprland n'envoie les glisser qu'au premier
//!   `wl_data_device` du client, celui du presse-papiers de iced : la copie
//!   complétée de smithay-clipboard (vendor/smithay-clipboard) les reçoit et
//!   les passe ici.
//!
//! Chaque fenêtre s'enregistre dès son ouverture ([`register`], avec
//! [`handles`]) ; l'abonnement [`events`] porte la suite à l'application.
//! Hors de Linux, tout est inerte.
//!
//! Le module `clipboard` copie et colle des fichiers avec les mêmes types que
//! le glissé.

use iced::futures::Stream;
use iced::window;
use std::path::PathBuf;

#[cfg(target_os = "linux")]
pub mod clipboard;
#[cfg(target_os = "linux")]
pub mod dialog;
#[cfg(target_os = "linux")]
mod offer;
#[cfg(target_os = "linux")]
mod pipe;
#[cfg(target_os = "linux")]
mod portal;
#[cfg(target_os = "linux")]
mod source;
#[cfg(target_os = "linux")]
mod target;

/// Trace des glissés, pour comprendre ce qu'une application offre ou prend
/// (MLG-599) : une ligne par étape dans `$XDG_RUNTIME_DIR/hyprdesk-dnd.log`
/// (256 Kio au plus, recommencé au-delà). `HYPRDESK_DND_TRACE=0` la coupe.
pub fn trace(line: &str) {
    use std::io::Write;
    if std::env::var_os("HYPRDESK_DND_TRACE").is_some_and(|v| v == "0") {
        return;
    }
    let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR") else {
        return;
    };
    let path = std::path::Path::new(&dir).join("hyprdesk-dnd.log");
    let fresh = std::fs::metadata(&path).is_ok_and(|m| m.len() > 256 << 10);
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(!fresh)
        .write(true)
        .truncate(fresh)
        .open(&path);
    if let Ok(mut file) = file {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        let program = std::env::args()
            .next()
            .and_then(|a| {
                std::path::Path::new(&a)
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
            })
            .unwrap_or_default();
        let _ = writeln!(
            file,
            "{}.{:03} {program}[{}] {line}",
            now.as_secs(),
            now.subsec_millis(),
            std::process::id()
        );
    }
}

/// Ce que l'application apprend.
#[derive(Debug, Clone)]
pub enum Event {
    /// Un glissé parti de cette fenêtre a été pris par une application.
    Dropped(window::Id),
    /// Personne ne l'a pris : lâché sur le bureau, ou sur une application qui
    /// ne prend pas de fichiers.
    Refused(window::Id),
    /// Fichiers lâchés sur cette fenêtre, au point `at` (coordonnées de la
    /// fenêtre).
    Received {
        window: window::Id,
        at: iced::Point,
        paths: Vec<PathBuf>,
    },
    /// Texte lâché sur cette fenêtre, qui n'est pas une liste de fichiers :
    /// une sélection, un lien.
    Text {
        window: window::Id,
        at: iced::Point,
        text: String,
    },
}

/// Pointeurs bruts d'une fenêtre, en entiers pour passer entre fils.
#[derive(Debug, Clone, Copy)]
pub struct Handles {
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    display: usize,
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    surface: usize,
}

/// Connexion Wayland de la fenêtre ; `None` hors de Wayland. À passer à
/// `iced::window::run`.
pub fn handles(window: &dyn iced::window::Window) -> Option<Handles> {
    #[cfg(target_os = "linux")]
    {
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
    #[cfg(not(target_os = "linux"))]
    {
        let _ = window;
        None
    }
}

/// Une fenêtre ouverte : elle peut lancer des glissés et recevoir des
/// fichiers. La première prépare la connexion, pour que l'appui qui lancera
/// un glissé soit déjà vu.
pub fn register(window: window::Id, handles: Handles) {
    #[cfg(target_os = "linux")]
    {
        source::init(handles.display);
        target::init();
        registry::insert(window, handles.surface);
    }
    #[cfg(not(target_os = "linux"))]
    let _ = (window, handles);
}

/// Fenêtre fermée.
pub fn unregister(window: window::Id) {
    #[cfg(target_os = "linux")]
    registry::remove(window);
    #[cfg(not(target_os = "linux"))]
    let _ = window;
}

/// Ouvre un glissé Wayland de `paths` depuis la fenêtre `window`, dont le
/// bouton est encore appuyé. `false` si ce n'est pas possible (pas de
/// Wayland, fenêtre inconnue, aucun appui vu).
pub fn start(window: window::Id, paths: &[PathBuf]) -> bool {
    #[cfg(target_os = "linux")]
    {
        registry::surface(window).is_some_and(|surface| source::start(window, surface, paths))
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (window, paths);
        false
    }
}

/// Fichiers d'une clé du portail de transfert, reçue d'une application
/// Flatpak. Attend D-Bus : hors du fil de l'interface.
#[cfg(target_os = "linux")]
pub fn portal_files(key: &[u8]) -> Option<Vec<PathBuf>> {
    portal::files(key)
}

/// Abonnement aux événements de glisser-déposer.
pub fn events() -> impl Stream<Item = Event> {
    iced::stream::channel(8, async |output| {
        #[cfg(target_os = "linux")]
        registry::set_output(output);
        #[cfg(not(target_os = "linux"))]
        drop(output);
        std::future::pending::<()>().await;
    })
}

/// Fenêtres enregistrées et sortie vers l'abonnement.
#[cfg(target_os = "linux")]
mod registry {
    use super::Event;
    use iced::futures::channel::mpsc;
    use iced::window;
    use std::collections::HashMap;
    use std::sync::Mutex;

    static WINDOWS: Mutex<Option<HashMap<window::Id, usize>>> = Mutex::new(None);
    static OUTPUT: Mutex<Option<mpsc::Sender<Event>>> = Mutex::new(None);

    fn with<T>(f: impl FnOnce(&mut HashMap<window::Id, usize>) -> T) -> T {
        let mut guard = WINDOWS.lock().unwrap_or_else(|e| e.into_inner());
        f(guard.get_or_insert_with(HashMap::new))
    }

    pub fn insert(window: window::Id, surface: usize) {
        with(|map| map.insert(window, surface));
    }

    pub fn remove(window: window::Id) {
        with(|map| map.remove(&window));
    }

    pub fn surface(window: window::Id) -> Option<usize> {
        with(|map| map.get(&window).copied())
    }

    pub fn window(surface: usize) -> Option<window::Id> {
        with(|map| map.iter().find_map(|(w, s)| (*s == surface).then_some(*w)))
    }

    pub fn set_output(output: mpsc::Sender<Event>) {
        *OUTPUT.lock().unwrap_or_else(|e| e.into_inner()) = Some(output);
    }

    pub fn emit(event: Event) {
        if let Some(output) = OUTPUT.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            let _ = output.try_send(event);
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use iced::futures::StreamExt;

    /// Un événement émis par un fil Wayland arrive à l'abonnement.
    #[test]
    fn event_reaches_subscription() {
        let mut stream = Box::pin(events());
        let waker = iced::futures::task::noop_waker();
        let mut cx = std::task::Context::from_waker(&waker);
        assert!(stream.poll_next_unpin(&mut cx).is_pending());
        let id = window::Id::unique();
        registry::emit(Event::Refused(id));
        match stream.poll_next_unpin(&mut cx) {
            std::task::Poll::Ready(Some(Event::Refused(got))) => assert_eq!(got, id),
            other => panic!("{other:?}"),
        }
    }

    /// Une surface enregistrée retrouve sa fenêtre ; retirée, plus rien.
    #[test]
    fn surfaces_map_to_windows() {
        let id = window::Id::unique();
        registry::insert(id, 0xdead);
        assert_eq!(registry::window(0xdead), Some(id));
        assert_eq!(registry::surface(id), Some(0xdead));
        registry::remove(id);
        assert_eq!(registry::window(0xdead), None);
    }
}
