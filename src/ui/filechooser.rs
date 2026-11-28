//! Dialogue de fichiers hyprdesk (MLG-380), côté démon : l'abonnement qui
//! publie l'implémentation `org.freedesktop.impl.portal.FileChooser`
//! (`crate::filechooser::bus`) et relaie ses demandes à `App`.
//!
//! Tant que la carte n'est pas là, une demande laissée sans
//! [`Responder::shown`](crate::filechooser::bus::Responder::shown) part à
//! l'implémentation gtk : l'application reçoit toujours un dialogue.

use iced::Task;
use iced::futures::{SinkExt, Stream};

use super::{App, Msg};
use crate::filechooser::bus::{self, Event};

/// Abonnement : tient le nom de l'implémentation et relaie ses demandes.
/// Le nom tenu par un autre démon hyprdesk (redémarrage) : en file, repris
/// quand il le rend.
pub fn stream() -> impl Stream<Item = Event> {
    iced::stream::channel(
        8,
        async move |mut out: iced::futures::channel::mpsc::Sender<Event>| {
            let conn = match zbus::Connection::session().await {
                Ok(c) => c,
                Err(e) => {
                    tracing::warn!("dialogue de fichiers : bus de session : {e}");
                    return;
                }
            };
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
            match bus::start(&conn, Some(tx)).await {
                Ok(true) => tracing::info!(
                    "dialogue de fichiers : {} servi par hyprdesk",
                    crate::filechooser::BUS_NAME
                ),
                Ok(false) => {
                    tracing::info!(
                        "dialogue de fichiers : {} tenu par un autre programme",
                        crate::filechooser::BUS_NAME
                    );
                    return;
                }
                Err(e) => {
                    tracing::warn!("dialogue de fichiers : {e}");
                    return;
                }
            }
            while let Some(ev) = rx.recv().await {
                if out.send(ev).await.is_err() {
                    break;
                }
            }
            drop(conn);
        },
    )
}

impl App {
    pub(super) fn filechooser_event(&mut self, ev: Event) -> Task<Msg> {
        match ev {
            // Pas encore de carte : la demande lâchée part à gtk.
            Event::Ask { id, req, .. } => {
                tracing::debug!(
                    "dialogue de fichiers : demande {id} ({}, {}) relayée à gtk",
                    req.method.name(),
                    req.app_id
                );
            }
            Event::Close { .. } => {}
        }
        Task::none()
    }
}
