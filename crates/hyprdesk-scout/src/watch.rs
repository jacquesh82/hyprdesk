use crate::app::Message;
use hyprdesk_theme_client::ThemeClient;
use iced::{
    futures::{SinkExt, Stream},
    stream, window,
};
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use std::{path::PathBuf, time::Duration};

pub fn directories(
    (id, paths): &(window::Id, Vec<PathBuf>),
) -> impl Stream<Item = Message> + use<> {
    let id = *id;
    let paths = paths.clone();
    stream::channel(4, async move |mut output| {
        let (events, mut pending) = tokio::sync::mpsc::channel(1);
        let Ok(mut watcher) = RecommendedWatcher::new(
            move |event: notify::Result<notify::Event>| {
                if event.is_ok_and(|event| !event.kind.is_access()) {
                    let _ = events.try_send(());
                }
            },
            notify::Config::default(),
        ) else {
            return;
        };
        for path in &paths {
            let _ = watcher.watch(path, RecursiveMode::NonRecursive);
        }
        while pending.recv().await.is_some() {
            tokio::time::sleep(Duration::from_millis(140)).await;
            let _ = pending.try_recv();
            if output
                .send(Message::Watch(id, paths.clone()))
                .await
                .is_err()
            {
                return;
            }
        }
    })
}

pub fn palette() -> impl Stream<Item = Message> + use<> {
    stream::channel(4, async |mut output| {
        let client = ThemeClient::new();
        let (tx, mut rx) = tokio::sync::watch::channel(None);
        let _watcher = client.subscribe(move |palette| {
            let _ = tx.send(Some(palette.clone()));
        });
        if let Ok(palette) = client.palette() {
            let _ = output.send(Message::Palette(palette)).await;
        }
        while rx.changed().await.is_ok() {
            let palette = rx.borrow_and_update().clone();
            if let Some(palette) = palette
                && output.send(Message::Palette(palette)).await.is_err()
            {
                break;
            }
        }
    })
}
