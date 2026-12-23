//! Mise en veille de la machine (MLG-739) : plus de dessin, et la file de la
//! carte graphique vidée avant qu'elle ne s'éteigne.
//!
//! Le pilote NVIDIA peut perdre un travail en cours pendant la veille ; au
//! réveil, tout ce qui en attend la fin attend pour toujours. logind annonce
//! la veille (`PrepareForSleep`) et la retarde tant qu'un verrou « delay »
//! est tenu : le temps de finir le dessin en cours, et rien de plus. Sans
//! logind ni elogind, rien ne change.

use std::time::{Duration, Instant};

use iced::advanced::graphics::gpu;
use iced::futures::channel::mpsc::Sender;
use iced::futures::{SinkExt, Stream, StreamExt};
use iced::stream;
use zbus::zvariant::OwnedFd;

use crate::app::Message;

/// Temps laissé à la carte pour finir ; logind accorde cinq secondes.
const DRAIN: Duration = Duration::from_millis(500);

pub fn subscription() -> impl Stream<Item = Message> {
    stream::channel(1, async |out| {
        if let Err(e) = follow(out).await {
            // Bus ou logind absent : HyprTerm marche, sans cette précaution.
            log::warn!("annonce des veilles indisponible : {e}");
        }
        gpu::release();
    })
}

async fn follow(mut out: Sender<Message>) -> zbus::Result<()> {
    let bus = zbus::Connection::system().await?;
    let logind = zbus::Proxy::new(
        &bus,
        "org.freedesktop.login1",
        "/org/freedesktop/login1",
        "org.freedesktop.login1.Manager",
    )
    .await?;
    let mut signals = logind.receive_signal("PrepareForSleep").await?;
    let mut delay = Some(inhibit(&logind).await?);
    while let Some(signal) = signals.next().await {
        if signal.body().deserialize::<bool>()? {
            gpu::hold();
            let start = Instant::now();
            let empty = tokio::task::spawn_blocking(|| gpu::drain(DRAIN))
                .await
                .unwrap_or(false);
            crate::journal::note(&format!(
                "veille annoncée : dessin suspendu, travaux de la carte {} ({} ms)",
                if empty { "finis" } else { "encore en cours" },
                start.elapsed().as_millis()
            ));
            // La machine peut s'endormir.
            delay = None;
        } else {
            gpu::release();
            crate::journal::note("réveil annoncé : dessin repris");
            // Tout message fait redessiner toutes les fenêtres.
            if out.send(Message::Awake).await.is_err() {
                break;
            }
            if delay.is_none() {
                delay = Some(inhibit(&logind).await?);
            }
        }
    }
    Ok(())
}

async fn inhibit(logind: &zbus::Proxy<'_>) -> zbus::Result<OwnedFd> {
    logind
        .call(
            "Inhibit",
            &(
                "sleep",
                "HyprTerm",
                hyprdesk_i18n::tr("Finir le dessin en cours"),
                "delay",
            ),
        )
        .await
}
