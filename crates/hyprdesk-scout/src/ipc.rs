use crate::{
    cli::Request,
    model::{decode_path, encode_path},
};
use iced::{
    futures::{SinkExt, Stream},
    stream,
};
use rustix::fs::{CWD, FlockOperation, Mode, OFlags};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Read, Write},
    os::unix::{
        fs::{DirBuilderExt, MetadataExt},
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const VERSION: u16 = 1;
const LIMIT: usize = 64 * 1024;
const WAIT: Duration = Duration::from_secs(3);

#[derive(Serialize, Deserialize)]
struct Frame {
    version: u16,
    request: Wire,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case")]
enum Wire {
    Activate,
    Open {
        paths: Vec<Vec<u8>>,
        windows: bool,
    },
    Reveal {
        path: Vec<u8>,
    },
    Preview {
        path: Vec<u8>,
    },
    RevealItems {
        paths: Vec<Vec<u8>>,
        properties: bool,
    },
    Search {
        query: String,
        root: Vec<u8>,
    },
    Trash,
    Settings,
    Plugins,
    Drop {
        paths: Vec<Vec<u8>>,
        window: Option<String>,
        copy: bool,
        #[serde(rename = "move")]
        cut: bool,
    },
    Choose {
        ask: Box<hyprdesk_files::chooser::Ask>,
        reply: Vec<u8>,
    },
}

impl Wire {
    fn encode(request: &Request) -> Self {
        match request {
            Request::Restore => Self::Activate,
            Request::Open { paths, windows } => Self::Open {
                paths: paths.iter().map(|path| encode_path(path)).collect(),
                windows: *windows,
            },
            Request::Reveal(path) => Self::Reveal {
                path: encode_path(path),
            },
            Request::RevealItems { paths, properties } => Self::RevealItems {
                paths: paths.iter().map(|p| encode_path(p)).collect(),
                properties: *properties,
            },
            Request::Preview(path) => Self::Preview {
                path: encode_path(path),
            },
            Request::Search(query, path) => Self::Search {
                query: query.clone(),
                root: encode_path(path),
            },
            Request::Trash => Self::Trash,
            Request::Settings => Self::Settings,
            Request::Plugins => Self::Plugins,
            Request::Drop {
                paths,
                window,
                keys,
            } => Self::Drop {
                paths: paths.iter().map(|p| encode_path(p)).collect(),
                window: window.clone(),
                copy: keys.ctrl,
                cut: keys.shift,
            },
            Request::Choose { ask, reply } => Self::Choose {
                ask: ask.clone(),
                reply: encode_path(reply),
            },
        }
    }

    fn decode(self) -> Option<Request> {
        let path = |bytes: Vec<u8>| {
            if !bytes.starts_with(b"/") || bytes.len() > 4096 || bytes.contains(&0) {
                return None;
            }
            Some(decode_path(bytes))
        };
        match self {
            Self::Activate => Some(Request::Restore),
            Self::Open { paths, windows } if paths.len() <= 48 => Some(Request::Open {
                paths: paths.into_iter().map(path).collect::<Option<_>>()?,
                windows,
            }),
            Self::Open { .. } => None,
            Self::Reveal { path: data } => Some(Request::Reveal(path(data)?)),
            Self::RevealItems { paths, properties } if paths.len() <= 48 => {
                Some(Request::RevealItems {
                    paths: paths.into_iter().map(path).collect::<Option<_>>()?,
                    properties,
                })
            }
            Self::RevealItems { .. } => None,
            Self::Preview { path: data } => Some(Request::Preview(path(data)?)),
            Self::Search { query, root } if query.len() <= 4096 => {
                Some(Request::Search(query, path(root)?))
            }
            Self::Search { .. } => None,
            Self::Trash => Some(Request::Trash),
            Self::Settings => Some(Request::Settings),
            Self::Plugins => Some(Request::Plugins),
            Self::Drop {
                paths,
                window,
                copy,
                cut,
            } if paths.len() <= 1024 && window.as_ref().is_none_or(|w| w.len() <= 4096) => {
                Some(Request::Drop {
                    paths: paths.into_iter().map(path).collect::<Option<_>>()?,
                    window,
                    keys: hyprdesk_files::transfer::Keys {
                        ctrl: copy,
                        shift: cut,
                    },
                })
            }
            Self::Drop { .. } => None,
            Self::Choose { ask, reply } => Some(Request::Choose {
                ask,
                reply: path(reply)?,
            }),
        }
    }
}

pub enum Endpoint {
    Forwarded,
    Server(Arc<Server>),
    Disabled,
}

pub struct Server {
    listener: UnixListener,
    path: PathBuf,
    _lock: fs::File,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

pub fn start(request: &Request) -> io::Result<Endpoint> {
    let Some(runtime) = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from) else {
        return Ok(Endpoint::Disabled);
    };
    if !runtime.is_absolute() {
        return Ok(Endpoint::Disabled);
    }
    let uid = rustix::process::geteuid().as_raw();
    if !private(&runtime, uid)? {
        return Ok(Endpoint::Disabled);
    }
    let folder = runtime.join("hyprfiles");
    let mut builder = fs::DirBuilder::new();
    builder.mode(0o700);
    match builder.create(&folder) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error),
    }
    if !private(&folder, uid)? {
        return Ok(Endpoint::Disabled);
    }
    let socket = folder.join("control.sock");
    let path = folder.join("lock");
    let lock = fs::File::from(rustix::fs::openat(
        CWD,
        path,
        OFlags::CREATE | OFlags::RDWR | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::RUSR | Mode::WUSR,
    )?);
    match rustix::fs::flock(&lock, FlockOperation::NonBlockingLockExclusive) {
        Ok(()) => {}
        Err(rustix::io::Errno::WOULDBLOCK) => {
            forward(&socket, request)?;
            return Ok(Endpoint::Forwarded);
        }
        Err(error) => return Err(error.into()),
    }
    match fs::remove_file(&socket) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let listener = UnixListener::bind(&socket)?;
    listener.set_nonblocking(true)?;
    Ok(Endpoint::Server(Arc::new(Server {
        listener,
        path: socket,
        _lock: lock,
    })))
}

/// Le dossier privé de HyprFiles dans `$XDG_RUNTIME_DIR`, créé au besoin.
fn private_folder() -> io::Result<PathBuf> {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or_else(|| io::Error::other("XDG_RUNTIME_DIR is not set"))?;
    let uid = rustix::process::geteuid().as_raw();
    if !private(&runtime, uid)? {
        return Err(io::Error::other("XDG_RUNTIME_DIR is not private"));
    }
    let folder = runtime.join("hyprfiles");
    let mut builder = fs::DirBuilder::new();
    builder.mode(0o700);
    match builder.create(&folder) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error),
    }
    if !private(&folder, uid)? {
        return Err(io::Error::other("HyprFiles runtime folder is not private"));
    }
    Ok(folder)
}

/// `hyprfiles choose` (MLG-597) : la socket où la fenêtre de choix écrit
/// ses réponses, quel que soit le processus qui la tient.
pub fn reply_socket() -> io::Result<(UnixListener, PathBuf)> {
    let path = private_folder()?.join(format!("choose-{}.sock", std::process::id()));
    let _ = fs::remove_file(&path);
    let listener = UnixListener::bind(&path)?;
    Ok((listener, path))
}

/// Relaie les réponses de la fenêtre de choix vers la sortie standard,
/// une ligne chacune, et la fin de l'entrée standard (le portail renonce)
/// vers la fenêtre, qui se ferme. La sortie standard est ensuite fermée :
/// le portail a sa réponse, et HyprFiles peut continuer sans lui.
pub fn relay_choice(listener: UnixListener, path: PathBuf) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let connection = accept_within(&listener, Duration::from_secs(15));
        let _ = fs::remove_file(&path);
        drop(listener);
        if let Some(connection) = connection {
            if let Ok(watch) = connection.try_clone() {
                std::thread::spawn(move || {
                    let mut sink = [0u8; 256];
                    let mut input = io::stdin();
                    while matches!(input.read(&mut sink), Ok(n) if n > 0) {}
                    let _ = watch.shutdown(std::net::Shutdown::Both);
                });
            }
            let mut out = io::stdout();
            for line in io::BufRead::lines(io::BufReader::new(connection)).map_while(Result::ok) {
                if writeln!(out, "{line}").and_then(|()| out.flush()).is_err() {
                    break;
                }
            }
        }
        // Plus rien n'ira au portail : un `println!` plus tard ne doit pas
        // échouer sur un tube fermé.
        if let Ok(null) = fs::OpenOptions::new().write(true).open("/dev/null") {
            use std::os::fd::AsRawFd;
            // SAFETY : dup2 sur deux descripteurs ouverts, sans autre effet.
            unsafe { libc::dup2(null.as_raw_fd(), 1) };
        }
    })
}

fn accept_within(listener: &UnixListener, limit: Duration) -> Option<UnixStream> {
    listener.set_nonblocking(true).ok()?;
    let start = std::time::Instant::now();
    while start.elapsed() < limit {
        match listener.accept() {
            // Le dossier est privé (0700) : seul l'utilisateur s'y connecte.
            Ok((connection, _)) => {
                connection.set_nonblocking(false).ok()?;
                return Some(connection);
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(20))
            }
            Err(_) => return None,
        }
    }
    None
}

fn private(path: &Path, uid: u32) -> io::Result<bool> {
    let metadata = fs::symlink_metadata(path)?;
    Ok(metadata.is_dir() && metadata.uid() == uid && metadata.mode() & 0o077 == 0)
}

fn forward(socket: &Path, request: &Request) -> io::Result<()> {
    let data = serde_json::to_vec(&Frame {
        version: VERSION,
        request: Wire::encode(request),
    })?;
    if data.len() > LIMIT {
        return Err(io::Error::other("IPC request exceeds 64 KiB"));
    }
    let mut connection = {
        let start = std::time::Instant::now();
        loop {
            match UnixStream::connect(socket) {
                Ok(connection) => break connection,
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
                    ) && start.elapsed() < Duration::from_millis(300) =>
                {
                    std::thread::sleep(Duration::from_millis(15))
                }
                Err(error) => return Err(error),
            }
        }
    };
    connection.set_read_timeout(Some(WAIT))?;
    connection.set_write_timeout(Some(WAIT))?;
    connection.write_all(&(data.len() as u32).to_be_bytes())?;
    connection.write_all(&data)?;
    let mut status = [0];
    connection.read_exact(&mut status)?;
    if status[0] == 1 {
        Ok(())
    } else {
        Err(io::Error::other("IPC request rejected"))
    }
}

pub fn subscription(server: &Arc<Server>) -> impl Stream<Item = Request> + use<> {
    let server = server.clone();
    stream::channel(12, async move |mut output| {
        let Ok(listener) = server
            .listener
            .try_clone()
            .and_then(tokio::net::UnixListener::from_std)
        else {
            return;
        };
        let uid = rustix::process::geteuid().as_raw();
        while let Ok((mut connection, _)) = listener.accept().await {
            if !connection.peer_cred().is_ok_and(|creds| creds.uid() == uid) {
                continue;
            }
            let request = tokio::time::timeout(WAIT, receive(&mut connection))
                .await
                .ok()
                .flatten();
            let status = if let Some(request) = request {
                if output.send(request).await.is_err() {
                    return;
                }
                1
            } else {
                0
            };
            let _ = tokio::time::timeout(WAIT, connection.write_all(&[status])).await;
        }
    })
}

async fn receive(connection: &mut tokio::net::UnixStream) -> Option<Request> {
    let size = connection.read_u32().await.ok()? as usize;
    if size == 0 || size > LIMIT {
        return None;
    }
    let mut data = vec![0; size];
    connection.read_exact(&mut data).await.ok()?;
    let frame: Frame = serde_json::from_slice(&data).ok()?;
    if frame.version == VERSION {
        frame.request.decode()
    } else {
        None
    }
}

impl std::hash::Hash for Server {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.path.hash(state);
    }
}
