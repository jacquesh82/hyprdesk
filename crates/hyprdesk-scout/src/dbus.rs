use crate::cli::{Request, from_uri};
use hyprdesk_files::show::{self, NAME, Owner};
use iced::{
    futures::{SinkExt, Stream},
    stream,
};
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    process::{ExitCode, Stdio},
    time::Duration,
};
use zbus::{connection::Builder, fdo};

const PATH: &str = "/org/freedesktop/FileManager1";
/// Le service s'arrête après ce temps sans demande ; le bus le relance.
const IDLE: Duration = Duration::from_secs(30);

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

pub fn subscription() -> impl Stream<Item = Result<Request, String>> {
    stream::channel(8, async |mut output| {
        // Le service posé pour l'utilisateur répond déjà, HyprFiles ouvert ou
        // non : prendre le nom ici ne ferait que le lui disputer.
        if show::owner(&crate::config::Roots::new().data_home())
            .is_ok_and(|o| o == Owner::HyprFiles)
        {
            return;
        }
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
                    if output.send(Ok(request)).await.is_err() {
                        break;
                    }
                }
            }
            Err(error) => {
                let _ = output.send(Err(format!("{NAME} · {error}"))).await;
            }
        }
    })
}

/// `hyprdesk-scout --show-in-folder on | off | serve`.
pub fn command(arguments: &[OsString]) -> ExitCode {
    let data = crate::config::Roots::new().data_home();
    let result = match arguments {
        [word] if word == "on" => program()
            .and_then(|program| show::enable(&data, &program))
            .and_then(|changed| {
                if show::owner(&data)? == Owner::Other {
                    return Err(std::io::Error::other(format!(
                        "{} belongs to another program and was kept",
                        show::service_file(&data).display()
                    )));
                }
                Ok(changed)
            })
            .map(|changed| changed.then(reload)),
        [word] if word == "off" => show::disable(&data).map(|changed| changed.then(reload)),
        [word] if word == "serve" => serve().map(|()| None),
        _ => {
            eprintln!("{}", crate::cli::USAGE);
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(_) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("hyprdesk-scout · {NAME}: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Le programme que le bus lancera : celui-ci. Sous Nix, le binaire est
/// derrière un script qui pose son environnement : celui du `PATH`.
fn program() -> std::io::Result<PathBuf> {
    let own = std::env::current_exe()?;
    if !own.starts_with("/nix/store") {
        return Ok(own);
    }
    Ok(std::env::var_os("PATH")
        .into_iter()
        .flat_map(|path| std::env::split_paths(&path).collect::<Vec<_>>())
        .map(|folder| folder.join("hyprdesk-scout"))
        .find(|program| program.is_absolute() && program.is_file())
        .unwrap_or(own))
}

fn runtime() -> std::io::Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
}

/// dbus-broker ne relit les services que si on le lui demande. Sans bus
/// joignable, le fichier sera lu à la prochaine session.
fn reload() {
    let Ok(runtime) = runtime() else { return };
    let ask = async {
        let connection = zbus::Connection::session().await?;
        fdo::DBusProxy::new(&connection)
            .await?
            .reload_config()
            .await
            .map_err(zbus::Error::from)
    };
    // Le délai doit naître dans le moteur tokio, pas avant lui.
    let _ = runtime.block_on(async { tokio::time::timeout(Duration::from_secs(3), ask).await });
}

/// Le service, sans fenêtre : chaque demande est confiée à `hyprdesk-scout
/// reveal`, qui la passe à HyprFiles s'il tourne ou l'ouvre.
fn serve() -> std::io::Result<()> {
    let program = std::env::current_exe()?;
    runtime()?.block_on(async {
        let (sender, mut receiver) = tokio::sync::mpsc::channel(8);
        let connection = Builder::session()
            .and_then(|b| b.serve_at(PATH, FileManager(sender)))
            .and_then(|b| b.name(NAME))
            .map_err(std::io::Error::other)?
            .build()
            .await
            .map_err(std::io::Error::other)?;
        while let Ok(Some(request)) = tokio::time::timeout(IDLE, receiver.recv()).await {
            launch(&program, request);
        }
        // Une demande arrivée pendant l'arrêt est encore servie ; après, le
        // bus relance le service.
        let _ = connection.release_name(NAME).await;
        while let Ok(Some(request)) =
            tokio::time::timeout(Duration::from_millis(200), receiver.recv()).await
        {
            launch(&program, request);
        }
        Ok(())
    })
}

fn launch(program: &Path, request: Request) {
    let Some(arguments) = arguments(request) else {
        return;
    };
    let mut command = match systemd_run() {
        // Sous systemd, ce qui naît d'un service du bus meurt avec lui :
        // HyprFiles, et ce qu'on ouvre depuis lui, partent dans leur scope.
        Some(run) => {
            let mut command = tokio::process::Command::new(run);
            command
                .args(["--user", "--scope", "--quiet", "--collect", "--"])
                .arg(program);
            command
        }
        None => tokio::process::Command::new(program),
    };
    let child = command
        .args(arguments)
        .env_remove("DBUS_STARTER_ADDRESS")
        .env_remove("DBUS_STARTER_BUS_TYPE")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .process_group(0)
        .spawn();
    // Le processus fini est ramassé par tokio.
    if let Err(error) = child {
        eprintln!("hyprdesk-scout · {NAME}: {error}");
    }
}

/// La ligne de commande qui porte cette demande.
fn arguments(request: Request) -> Option<Vec<OsString>> {
    let (words, paths): (&[&str], _) = match request {
        Request::Open { paths, .. } => (&["open", "--"], paths),
        Request::RevealItems {
            paths,
            properties: true,
        } => (&["reveal", "--properties"], paths),
        Request::RevealItems { paths, .. } => (&["reveal"], paths),
        _ => return None,
    };
    Some(
        words
            .iter()
            .map(OsString::from)
            .chain(paths.into_iter().map(PathBuf::into_os_string))
            .collect(),
    )
}

/// `systemd-run`, si un gestionnaire systemd utilisateur tourne.
fn systemd_run() -> Option<PathBuf> {
    let runtime = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?);
    if !runtime.join("systemd/private").exists() {
        return None;
    }
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|folder| folder.join("systemd-run"))
        .find(|program| program.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::{Cli, parse};

    /// Ce que le service transmet revient identique à HyprFiles.
    #[test]
    fn requests_survive_the_command_line() {
        let roots = crate::config::Roots::new();
        let files = || {
            vec![
                PathBuf::from("/a b/é.txt"),
                PathBuf::from("/c/--properties"),
            ]
        };
        for (paths, properties) in [(files(), false), (files(), true), (vec!["/x".into()], true)] {
            let line = arguments(Request::RevealItems {
                paths: paths.clone(),
                properties,
            });
            match parse(line.unwrap(), &roots) {
                Ok(Cli::Run(Request::RevealItems {
                    paths: got,
                    properties: flag,
                })) => assert_eq!((got, flag), (paths, properties)),
                _ => panic!("reveal"),
            }
        }
        let line = arguments(Request::RevealItems {
            paths: vec!["/x".into()],
            properties: false,
        });
        assert!(matches!(
            parse(line.unwrap(), &roots),
            Ok(Cli::Run(Request::Reveal(path))) if path == Path::new("/x")
        ));
        let line = arguments(Request::Open {
            paths: files(),
            windows: false,
        });
        assert!(matches!(
            parse(line.unwrap(), &roots),
            Ok(Cli::Run(Request::Open { paths, windows: false })) if paths == files()
        ));
        assert!(parse(vec!["reveal".into(), "--properties".into()], &roots).is_err());
    }
}
