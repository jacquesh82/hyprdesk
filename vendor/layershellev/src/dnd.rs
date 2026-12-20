//! Glisser-déposer de fichiers vers les surfaces (ajout de hyprdesk) :
//! `wl_data_device`, offres en `text/uri-list`. Entrée, mouvement, sortie et
//! dépôt deviennent des `DispatchMessage::Dnd*` ; dès l'entrée, la liste des
//! fichiers est lue auprès de l'application source, dans un fil à part (délai
//! borné), pour que la surface sache ce qu'elle survole sans figer le glisser,
//! puis resservie au dépôt. Les chemins d'une application Flatpak ne s'ouvrent
//! pas ici : l'application peut poser un crochet ([`set_dnd_portal`]) qui
//! échange sa clé du portail contre de vrais chemins.

use std::collections::HashMap;
use std::ffi::OsString;
use std::io::Read;
use std::os::fd::AsFd;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use wayland_client::backend::ObjectId;
use wayland_client::protocol::wl_data_device::{self, WlDataDevice};
use wayland_client::protocol::wl_data_device_manager::{DndAction, WlDataDeviceManager};
use wayland_client::protocol::wl_data_offer::{self, WlDataOffer};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, delegate_noop};

use crate::WindowState;
use crate::events::DispatchMessageInner;
use crate::id;

/// Listes de fichiers lues, de la préférée à la moins bonne : freedesktop, KDE.
const LISTS: [&str; 2] = ["text/uri-list", "application/x-kde4-urilist"];

/// Clé du portail de transfert (GTK 4, puis GTK 3).
const PORTAL: [&str; 2] = [
    "application/vnd.portal.filetransfer",
    "application/vnd.portal.files",
];

/// Lecture d'un type : durée et taille au plus. La source n'est pas sûre.
const READ_WAIT: Duration = Duration::from_secs(3);
const MAX_LIST: usize = 16 << 20;

type Portal = Box<dyn Fn(&[u8]) -> Option<Vec<PathBuf>> + Send + Sync>;

static PORTAL_HOOK: OnceLock<Portal> = OnceLock::new();

/// Pose le crochet qui échange une clé du portail de transfert contre des
/// chemins ; appelé hors de la boucle Wayland, il peut attendre D-Bus. Un seul
/// par processus (`false` s'il l'était déjà).
pub fn set_dnd_portal(
    hook: impl Fn(&[u8]) -> Option<Vec<PathBuf>> + Send + Sync + 'static,
) -> bool {
    PORTAL_HOOK.set(Box::new(hook)).is_ok()
}

/// Premier type de `wanted` que l'offre propose.
fn pick(offered: &[String], wanted: &[&'static str]) -> Option<&'static str> {
    wanted
        .iter()
        .find(|t| offered.iter().any(|o| o == *t))
        .copied()
}

/// Type à accepter : une liste, ou la clé du portail si elle sert.
fn accepted(offered: &[String]) -> Option<&'static str> {
    pick(offered, &LISTS).or_else(|| {
        PORTAL_HOOK.get()?;
        pick(offered, &PORTAL)
    })
}

/// Attente de la liste des fichiers à l'entrée : une source prompte allume le
/// survol aussitôt ; une source lente le fait au mouvement suivant.
const ENTER_WAIT: Duration = Duration::from_millis(30);

/// Attente de la liste au dépôt, la lecture (commencée à l'entrée) n'étant pas
/// encore finie. La boucle attend : court, pour qu'une source muette ne fige
/// pas les surfaces.
const DROP_WAIT: Duration = Duration::from_secs(1);

/// État du glisser-déposer en cours.
#[derive(Default, Debug)]
pub struct DndState {
    pub(crate) device: Option<WlDataDevice>,
    /// Types annoncés par chaque offre.
    offers: HashMap<ObjectId, Vec<String>>,
    current: Option<WlDataOffer>,
    surface: Option<id::Id>,
    pos: (f64, f64),
    /// Lecture en cours des fichiers de l'offre sur la surface. Wayland crée
    /// une offre à chaque entrée : une lecture par surface survolée.
    reading: Option<(ObjectId, Receiver<Vec<PathBuf>>)>,
    /// Fichiers de l'offre sur la surface, une fois lus.
    paths: Option<(ObjectId, Vec<PathBuf>)>,
}

impl DndState {
    /// Fichiers de la lecture en cours, s'ils arrivent dans le délai (une
    /// seule fois) ; ils restent ensuite dans `paths` pour le dépôt.
    fn take_read(&mut self, wait: Duration) -> Option<Vec<PathBuf>> {
        let (_, rx) = self.reading.as_ref()?;
        let paths = match rx.recv_timeout(wait) {
            Ok(paths) => paths,
            Err(RecvTimeoutError::Timeout) => return None,
            Err(RecvTimeoutError::Disconnected) => Vec::new(),
        };
        let (offer, _) = self.reading.take()?;
        self.paths = Some((offer, paths.clone()));
        Some(paths)
    }

    fn forget(&mut self) {
        self.reading = None;
        self.paths = None;
    }
}

delegate_noop!(@<T> WindowState<T>: ignore WlDataDeviceManager);

impl<T> Dispatch<WlDataOffer, ()> for WindowState<T> {
    fn event(
        state: &mut Self,
        offer: &WlDataOffer,
        event: wl_data_offer::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        if let wl_data_offer::Event::Offer { mime_type } = event {
            state.dnd.offers.entry(offer.id()).or_default().push(mime_type);
        }
    }
}

impl<T: 'static> Dispatch<WlDataDevice, ()> for WindowState<T> {
    fn event(
        state: &mut Self,
        _device: &WlDataDevice,
        event: wl_data_device::Event,
        _data: &(),
        conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        match event {
            wl_data_device::Event::DataOffer { id } => {
                state.dnd.offers.insert(id.id(), Vec::new());
            }
            wl_data_device::Event::Enter {
                serial,
                surface,
                x,
                y,
                id,
            } => {
                let target = state.get_id_from_surface(&surface);
                state.dnd.surface = target;
                state.dnd.pos = (x, y);
                state.dnd.forget();
                let mut paths = Vec::new();
                if let Some(offer) = &id {
                    let offered = state
                        .dnd
                        .offers
                        .get(&offer.id())
                        .cloned()
                        .unwrap_or_default();
                    if let Some(mime) = accepted(&offered) {
                        // Déplacement permis : une source qui ne propose que
                        // lui serait refusée. La copie reste préférée.
                        if offer.version() >= 3 {
                            offer.set_actions(DndAction::Copy | DndAction::Move, DndAction::Copy);
                        }
                        offer.accept(serial, Some(mime.into()));
                        state.dnd.reading = Some((offer.id(), receive(offer, conn, offered)));
                        paths = state.dnd.take_read(ENTER_WAIT).unwrap_or_default();
                    } else {
                        offer.accept(serial, None);
                    }
                }
                state.dnd.current = id;
                state
                    .message
                    .push((target, DispatchMessageInner::DndEnter { x, y, paths }));
            }
            wl_data_device::Event::Motion { x, y, .. } => {
                state.dnd.pos = (x, y);
                state
                    .message
                    .push((state.dnd.surface, DispatchMessageInner::DndMotion { x, y }));
                // Liste lue après l'entrée : l'entrée est redite avec ses
                // fichiers, pour que la surface sache ce qu'elle survole.
                if let Some(paths) = state.dnd.take_read(Duration::ZERO)
                    && !paths.is_empty()
                {
                    state
                        .message
                        .push((state.dnd.surface, DispatchMessageInner::DndEnter { x, y, paths }));
                }
            }
            wl_data_device::Event::Leave => {
                if let Some(offer) = state.dnd.current.take() {
                    state.dnd.offers.remove(&offer.id());
                    offer.destroy();
                }
                state.dnd.forget();
                // Après un dépôt, le compositeur envoie encore `leave` : la
                // surface, déjà servie, n'a plus de sortie à recevoir.
                if let Some(target) = state.dnd.surface.take() {
                    state
                        .message
                        .push((Some(target), DispatchMessageInner::DndLeave));
                }
            }
            wl_data_device::Event::Drop => {
                let Some(offer) = state.dnd.current.take() else {
                    return;
                };
                let files = state
                    .dnd
                    .offers
                    .remove(&offer.id())
                    .is_some_and(|m| accepted(&m).is_some());
                // La lecture lancée à l'entrée, attendue si elle n'est pas finie.
                let _ = state.dnd.take_read(DROP_WAIT);
                let paths = match state.dnd.paths.take() {
                    Some((o, p)) if files && o == offer.id() => p,
                    _ => Vec::new(),
                };
                state.dnd.forget();
                if offer.version() >= 3 && files {
                    offer.finish();
                }
                offer.destroy();
                let (x, y) = state.dnd.pos;
                state.message.push((
                    state.dnd.surface.take(),
                    DispatchMessageInner::DndDrop { x, y, paths },
                ));
            }
            wl_data_device::Event::Selection { id } => {
                // Presse-papiers : rien à en faire ici ; l'offre précédente est oubliée.
                if let Some(offer) = id {
                    state.dnd.offers.remove(&offer.id());
                }
            }
            _ => {}
        }
    }

    wayland_client::event_created_child!(WindowState<T>, WlDataDevice, [
        wl_data_device::EVT_DATA_OFFER_OPCODE => (WlDataOffer, ()),
    ]);
}

/// Demande la liste des fichiers à l'application source et la lit dans un
/// fil à part ([`READ_WAIT`] au plus par type) : la boucle Wayland ne s'y
/// bloque pas.
fn receive(offer: &WlDataOffer, conn: &Connection, offered: Vec<String>) -> Receiver<Vec<PathBuf>> {
    let (tx, rx) = mpsc::channel();
    let list = pick(&offered, &LISTS).and_then(|mime| request(offer, conn, mime));
    let (offer, conn) = (offer.clone(), conn.clone());
    // Sans fil, l'émetteur tombe avec la fermeture : lecture vide.
    let _ = std::thread::Builder::new()
        .name("dnd-uri-list".into())
        .spawn(move || {
            let mut paths = list
                .and_then(read_all)
                .map(|data| parse_uri_list(&data))
                .unwrap_or_default();
            // Liste vide, ou chemins d'un bac à sable : la clé du portail.
            let portal = (paths.is_empty() || paths.iter().any(|p| !reachable(p)))
                .then(|| PORTAL_HOOK.get().zip(pick(&offered, &PORTAL)))
                .flatten();
            if let Some((hook, mime)) = portal
                && let Some(files) = request(&offer, &conn, mime)
                    .and_then(read_all)
                    .and_then(|key| hook(&key))
                && !files.is_empty()
            {
                paths = files;
            }
            let _ = tx.send(paths);
        });
    rx
}

/// Le chemin s'ouvre ici, sans passer par le portail des documents.
fn reachable(path: &std::path::Path) -> bool {
    let documents = std::env::var_os("XDG_RUNTIME_DIR").map(|d| PathBuf::from(d).join("doc"));
    !documents.is_some_and(|d| path.starts_with(d)) && path.symlink_metadata().is_ok()
}

fn request(offer: &WlDataOffer, conn: &Connection, mime: &str) -> Option<UnixStream> {
    let (read, write) = UnixStream::pair().ok()?;
    offer.receive(mime.into(), write.as_fd());
    let _ = conn.flush();
    Some(read)
}

/// Tout ce que la source écrit, dans les bornes ; `None` au-delà : une liste
/// coupée en route ne vaut rien.
fn read_all(mut read: UnixStream) -> Option<Vec<u8>> {
    let deadline = Instant::now() + READ_WAIT;
    let mut data = Vec::new();
    let mut buffer = [0; 16 << 10];
    loop {
        let left = deadline.checked_duration_since(Instant::now())?;
        read.set_read_timeout(Some(left.max(Duration::from_millis(1))))
            .ok()?;
        match read.read(&mut buffer) {
            Ok(0) => return Some(data),
            Ok(n) if data.len() + n > MAX_LIST => return None,
            Ok(n) => data.extend_from_slice(&buffer[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
    }
}

/// `text/uri-list` → chemins locaux (`file://`, encodage `%XX` décodé, octet
/// par octet : un nom de fichier n'est pas forcément de l'UTF-8).
pub fn parse_uri_list(list: &[u8]) -> Vec<PathBuf> {
    list.split(|b| *b == b'\n')
        .map(<[u8]>::trim_ascii)
        .filter(|l| !l.starts_with(b"#"))
        .filter_map(|l| l.strip_prefix(b"file://"))
        .filter_map(|rest| {
            // `file://hote/chemin` : on garde le chemin.
            let start = rest.iter().position(|b| *b == b'/')?;
            let path = percent_decode(&rest[start..]);
            // Aucun nom de fichier ne porte d'octet nul.
            (!path.contains(&0)).then(|| PathBuf::from(OsString::from_vec(path)))
        })
        .collect()
}

fn percent_decode(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(h), Some(l)) = (hex(bytes[i + 1]), hex(bytes[i + 2]))
        {
            out.push((h * 16 + l) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn liste_d_uri() {
        let l = parse_uri_list(
            b"# commentaire\r\nfile:///home/moi/Mes%20Images/a.png\r\nfile://hote/tmp/b\nhttps://x\nfile:///a%00b\n",
        );
        assert_eq!(
            l,
            [
                PathBuf::from("/home/moi/Mes Images/a.png"),
                PathBuf::from("/tmp/b")
            ]
        );
        assert_eq!(percent_decode(b"%C3%A9t%C3%A9"), "été".as_bytes());
        assert_eq!(percent_decode("100%é".as_bytes()), "100%é".as_bytes());
        assert_eq!(percent_decode(b"fin%"), b"fin%");
        assert_eq!(percent_decode(b"%E9"), [0xe9]);
    }

    #[test]
    fn type_accepte() {
        let offered = |types: &[&str]| types.iter().map(|t| t.to_string()).collect::<Vec<_>>();
        assert_eq!(
            accepted(&offered(&["text/plain", LISTS[1], LISTS[0]])),
            Some(LISTS[0])
        );
        assert_eq!(accepted(&offered(&[LISTS[1]])), Some(LISTS[1]));
        assert_eq!(accepted(&offered(&["text/plain"])), None);
    }

    #[test]
    fn lecture_servie_une_fois_puis_gardee_pour_le_depot() {
        let id = wayland_client::backend::ObjectId::null();
        let mut dnd = DndState::default();
        let (tx, rx) = mpsc::channel();
        dnd.reading = Some((id.clone(), rx));
        // Pas encore lue : rien, la lecture reste en attente.
        assert_eq!(dnd.take_read(Duration::ZERO), None);
        assert!(dnd.reading.is_some());
        tx.send(vec![PathBuf::from("/a.desktop")]).unwrap();
        assert_eq!(
            dnd.take_read(Duration::ZERO),
            Some(vec![PathBuf::from("/a.desktop")])
        );
        // Servie une fois ; gardée pour le dépôt.
        assert_eq!(dnd.take_read(Duration::ZERO), None);
        assert_eq!(dnd.paths, Some((id.clone(), vec![PathBuf::from("/a.desktop")])));
        // Fil tombé sans réponse : lecture vide, pas d'attente sans fin.
        let (tx, rx) = mpsc::channel::<Vec<PathBuf>>();
        drop(tx);
        dnd.reading = Some((id, rx));
        assert_eq!(dnd.take_read(DROP_WAIT), Some(Vec::new()));
        dnd.forget();
        assert!(dnd.reading.is_none() && dnd.paths.is_none());
    }
}
