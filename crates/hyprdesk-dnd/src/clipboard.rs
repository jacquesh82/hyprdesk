//! Fichiers copiés ou coupés, pour toutes les applications : Nautilus et
//! Dolphin savent s'ils sont coupés, une application Flatpak reçoit une clé
//! du portail, un éditeur les chemins.
//!
//! wl-copy n'offre qu'un type à la fois. Ici, l'application se relance
//! elle-même (`<application> clipboard-serve`, voir [`COMMAND`]) en un petit
//! processus sans fenêtre qui tient la sélection par le protocole
//! data-control, sert chaque type demandé, et finit quand autre chose est
//! copié. Comme avec wl-copy, la copie survit ainsi à la fenêtre. Sans
//! data-control, wl-copy reste le recours.
//!
//! Tout attend d'autres processus : à appeler hors du fil de l'interface.

use crate::offer::Files as Offer;
use crate::{pipe, portal};
use hyprdesk_files::clipboard as base;
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::process::{Command, ExitCode, Stdio};
use std::time::Duration;
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_registry, wl_seat};
use wayland_client::{Connection, Dispatch, QueueHandle, event_created_child};

pub use base::Files;

/// Premier argument du processus qui tient la sélection : le `main` de
/// l'application doit alors appeler [`serve`], avant toute autre chose.
pub const COMMAND: &str = "clipboard-serve";

/// Attente du processus lancé : la sélection est prise en quelques
/// millisecondes.
const START_WAIT: Duration = Duration::from_secs(3);
/// Le plus que [`serve`] lise sur son entrée.
const MAX_LIST: u64 = 16 << 20;

/// Met des fichiers dans le presse-papiers. Seulement depuis une application
/// dont le `main` connaît [`COMMAND`].
pub fn write(paths: &[PathBuf], cut: bool) -> io::Result<()> {
    if hyprdesk_files::uri::list(paths).is_empty() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "no local file"));
    }
    match spawn(paths, cut) {
        Ok(()) => {
            base::unmark();
            Ok(())
        }
        Err(e) => {
            crate::trace(&format!("presse-papiers : repli sur wl-copy, {e}"));
            base::write(paths, cut)
        }
    }
}

fn spawn(paths: &[PathBuf], cut: bool) -> io::Result<()> {
    // `/proc/self/exe` reste lançable après une mise à jour du binaire.
    let mut child = Command::new("/proc/self/exe")
        .arg(COMMAND)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let pipes = child.stdin.take().zip(child.stdout.take());
    let text = base::gnome_text(paths, cut);
    let ready = pipes
        .ok_or_else(|| io::Error::other("pipes"))
        .and_then(|(mut stdin, stdout)| {
            stdin.write_all(text.as_bytes())?;
            drop(stdin);
            smithay_clipboard::dnd::read_bounded(stdout.into(), 16, START_WAIT)
        });
    let ready = ready.is_ok_and(|said| said == b"ok");
    if !ready {
        let _ = child.kill();
    }
    // Le processus vit tant que la sélection est à lui : quelqu'un doit
    // recueillir sa fin.
    std::thread::Builder::new()
        .name("hyprdesk-clipboard".into())
        .spawn(move || child.wait())?;
    if ready {
        Ok(())
    } else {
        Err(io::Error::other("data-control unavailable"))
    }
}

/// Fichiers du presse-papiers : ceux de [`hyprdesk_files::clipboard::read`],
/// ou ceux du portail quand ils viennent d'un bac à sable.
pub fn read() -> io::Result<Option<Files>> {
    let found = base::read()?;
    if found.as_ref().is_some_and(|f| !portal::needed(&f.paths)) {
        return Ok(found);
    }
    for mime in [portal::MIME, portal::MIME_GTK3] {
        if base::offers(mime)
            && let Some(key) = base::raw(mime)?
            && let Some(paths) = portal::files(&key)
        {
            // Les fichiers d'un bac à sable ne se déplacent pas : lecture
            // seule.
            return Ok(Some(Files { paths, cut: false }));
        }
    }
    Ok(found)
}

/// Tient la sélection jusqu'à ce qu'elle passe à un autre : les fichiers sont
/// lus sur l'entrée (`copy` ou `cut`, puis les URI), « ok » écrit une fois la
/// sélection prise.
pub fn serve() -> ExitCode {
    let mut text = String::new();
    if io::stdin()
        .lock()
        .take(MAX_LIST)
        .read_to_string(&mut text)
        .is_err()
    {
        return ExitCode::FAILURE;
    }
    let Some(files) = base::parse_gnome(&text) else {
        return ExitCode::FAILURE;
    };
    // Sûreté : `setsid` n'a pas d'argument, le nom est une chaîne C. Le
    // processus quitte la session de l'application (un Ctrl+C dans son
    // terminal ne vide pas la copie) et porte un nom (lancé par
    // /proc/self/exe, il s'appellerait « exe »).
    unsafe {
        libc::setsid();
        libc::prctl(libc::PR_SET_NAME, c"hyprdesk-clip".as_ptr());
    }
    let offer = Offer {
        paths: files.paths,
        cut: files.cut,
        clipboard: true,
    };
    match hold(offer) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            crate::trace(&format!("presse-papiers : {e}"));
            ExitCode::FAILURE
        }
    }
}

/// Dit à l'application que la sélection est prise, et rend ses tubes.
fn announce() -> io::Result<()> {
    let mut out = io::stdout().lock();
    out.write_all(b"ok")?;
    out.flush()?;
    let null = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/null")?;
    for fd in [0, 1] {
        // Sûreté : `null` est ouvert ; 0 et 1 sont remplacés, pas fermés deux
        // fois.
        if unsafe { libc::dup2(std::os::fd::AsRawFd::as_raw_fd(&null), fd) } < 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

struct Holder {
    offer: Offer,
    done: bool,
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Holder {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for Holder {
    fn event(
        _: &mut Self,
        _: &wl_seat::WlSeat,
        _: wl_seat::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

/// Le même protocole sous ses deux noms : `ext-data-control-v1`, et
/// `wlr-data-control` des compositeurs plus anciens.
macro_rules! data_control {
    ($module:ident, $($path:ident)::+, $manager:ident, $device:ident, $source:ident, $offer:ident,
     $manager_mod:ident, $device_mod:ident, $source_mod:ident, $offer_mod:ident) => {
        mod $module {
            use super::*;
            use $($path)::+::{
                $manager_mod::{self, $manager},
                $device_mod::{self, $device},
                $source_mod::{self, $source},
                $offer_mod::{self, $offer},
            };

            /// `None` : le compositeur ne connaît pas ce protocole.
            pub fn hold(offer: &Offer, conn: &Connection) -> Option<io::Result<()>> {
                let (globals, mut queue) = registry_queue_init::<Holder>(conn).ok()?;
                let qh = queue.handle();
                let manager: $manager = globals.bind(&qh, 1..=1, ()).ok()?;
                let seat: wl_seat::WlSeat = globals.bind(&qh, 1..=1, ()).ok()?;
                let source = manager.create_data_source(&qh, ());
                for mime in offer.types() {
                    source.offer(mime.into());
                }
                let device = manager.get_data_device(&seat, &qh, ());
                device.set_selection(Some(&source));
                let mut state = Holder { offer: offer.clone(), done: false };
                let mut run = || -> io::Result<()> {
                    queue.roundtrip(&mut state).map_err(io::Error::other)?;
                    announce()?;
                    while !state.done {
                        queue.blocking_dispatch(&mut state).map_err(io::Error::other)?;
                    }
                    Ok(())
                };
                Some(run())
            }

            impl Dispatch<$manager, ()> for Holder {
                fn event(_: &mut Self, _: &$manager, _: $manager_mod::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
            }

            impl Dispatch<$device, ()> for Holder {
                fn event(state: &mut Self, _: &$device, event: $device_mod::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
                    match event {
                        // Seule la sélection nous intéresse, pas son contenu.
                        $device_mod::Event::DataOffer { id } => id.destroy(),
                        $device_mod::Event::Finished => state.done = true,
                        _ => {}
                    }
                }
                event_created_child!(Holder, $device, [
                    $device_mod::EVT_DATA_OFFER_OPCODE => ($offer, ()),
                ]);
            }

            impl Dispatch<$offer, ()> for Holder {
                fn event(_: &mut Self, _: &$offer, _: $offer_mod::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
            }

            impl Dispatch<$source, ()> for Holder {
                fn event(state: &mut Self, _: &$source, event: $source_mod::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
                    match event {
                        $source_mod::Event::Send { mime_type, fd } => {
                            let offer = state.offer.clone();
                            pipe::send(fd, move || offer.bytes(&mime_type));
                        }
                        $source_mod::Event::Cancelled => state.done = true,
                        _ => {}
                    }
                }
            }
        }
    };
}

data_control!(
    ext,
    wayland_protocols::ext::data_control::v1::client,
    ExtDataControlManagerV1,
    ExtDataControlDeviceV1,
    ExtDataControlSourceV1,
    ExtDataControlOfferV1,
    ext_data_control_manager_v1,
    ext_data_control_device_v1,
    ext_data_control_source_v1,
    ext_data_control_offer_v1
);
data_control!(
    wlr,
    wayland_protocols_wlr::data_control::v1::client,
    ZwlrDataControlManagerV1,
    ZwlrDataControlDeviceV1,
    ZwlrDataControlSourceV1,
    ZwlrDataControlOfferV1,
    zwlr_data_control_manager_v1,
    zwlr_data_control_device_v1,
    zwlr_data_control_source_v1,
    zwlr_data_control_offer_v1
);

fn hold(offer: Offer) -> io::Result<()> {
    let conn = Connection::connect_to_env().map_err(io::Error::other)?;
    let result = ext::hold(&offer, &conn)
        .or_else(|| wlr::hold(&offer, &conn))
        .unwrap_or_else(|| Err(io::Error::other("no data-control protocol")));
    // Une demande reçue juste avant la fin est encore servie.
    pipe::wait_sends(Duration::from_secs(10));
    result
}
