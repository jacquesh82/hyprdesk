use crate::{
    app::Message,
    cli::{Request, from_uri},
};
use iced::{
    futures::{SinkExt, Stream},
    stream,
};
use std::path::PathBuf;
use zbus::{connection::Builder, fdo};

const NAME: &str = "org.freedesktop.FileManager1";
const PATH: &str = "/org/freedesktop/FileManager1";

struct FileManager(tokio::sync::mpsc::Sender<Request>);

impl FileManager {
    fn send(
        &self,
        uris: Vec<String>,
        create: impl FnOnce(Vec<PathBuf>) -> Request,
    ) -> fdo::Result<()> {
        if uris.is_empty() || uris.len() > 48 {
            return Err(fdo::Error::InvalidArgs(
                "Expected 1–48 local file URIs".into(),
            ));
        }
        let paths = uris
            .iter()
            .map(|uri| {
                (uri.len() <= 12 * 1024)
                    .then(|| from_uri(uri.as_ref()))
                    .flatten()
            })
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| fdo::Error::InvalidArgs("Expected local file URIs".into()))?;
        self.0
            .try_send(create(paths))
            .map_err(|_| fdo::Error::Failed("HyprFiles is busy".into()))
    }
}

#[zbus::interface(name = "org.freedesktop.FileManager1")]
impl FileManager {
    fn show_folders(&self, uris: Vec<String>, _startup_id: String) -> fdo::Result<()> {
        self.send(uris, |paths| Request::Open {
            paths,
            windows: false,
        })
    }

    fn show_items(&self, uris: Vec<String>, _startup_id: String) -> fdo::Result<()> {
        self.send(uris, |paths| Request::RevealItems {
            paths,
            properties: false,
        })
    }

    fn show_item_properties(&self, uris: Vec<String>, _startup_id: String) -> fdo::Result<()> {
        self.send(uris, |paths| Request::RevealItems {
            paths,
            properties: true,
        })
    }
}

pub fn subscription() -> impl Stream<Item = Message> {
    stream::channel(8, async |mut output| {
        let (sender, mut receiver) = tokio::sync::mpsc::channel(8);
        let connect = async {
            Builder::session()?
                .name(NAME)?
                .serve_at(PATH, FileManager(sender))?
                .build()
                .await
        };
        match connect.await {
            Ok(_connection) => {
                while let Some(request) = receiver.recv().await {
                    if output.send(Message::Begin(request)).await.is_err() {
                        break;
                    }
                }
            }
            Err(error) => {
                let _ = output
                    .send(Message::Feedback(None, Err(format!("{NAME} · {error}"))))
                    .await;
            }
        }
    })
}
