//! Serveur unique (MLG-452), comme gnome-terminal : le premier HyprTerm
//! tient un socket privé (`$XDG_RUNTIME_DIR/hyprterm/control.sock`, gardé par
//! un verrou), les suivants lui passent leur demande (programme, dossier,
//! environnement) et s'arrêtent aussitôt. Une nouvelle fenêtre s'ouvre ainsi
//! sans démarrer de processus ni recharger les polices.
//!
//! Même mécanisme que HyprFiles (`hyprdesk-scout/src/ipc.rs`) : dossier en
//! 0700 au nom de l'utilisateur, pair vérifié (`SO_PEERCRED`), trame JSON
//! préfixée de sa taille, réponse d'un octet.

use crate::cli::Args;
use crate::request::Request;
use crate::secrets::Secret;
use iced::futures::{SinkExt, Stream};
use iced::stream;
use rustix::fs::{CWD, FlockOperation, Mode, OFlags};
use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const VERSION: u16 = 1;
/// Taille maximale d'une demande (l'environnement y passe).
const LIMIT: usize = 1 << 20;
const WAIT: Duration = Duration::from_secs(3);
/// Attente de la réponse à une commande à distance.
const ANSWER: Duration = Duration::from_secs(130);
/// Texte d'un écran et de son historique compris.
const ANSWER_LIMIT: usize = 64 << 20;

#[derive(Serialize, Deserialize)]
struct Frame {
    version: u16,
    command: Vec<Vec<u8>>,
    cwd: Option<Vec<u8>>,
    working_directory: Option<Vec<u8>>,
    hold: bool,
    tab: bool,
    env: Vec<(Vec<u8>, Vec<u8>)>,
    #[serde(default)]
    profile: Option<String>,
    #[serde(default)]
    preferences: bool,
    #[serde(default)]
    layout: Option<String>,
}

/// Commande à distance (`hyprterm @ …`).
#[derive(Serialize, Deserialize)]
struct RemoteFrame {
    remote: Vec<String>,
    #[serde(default)]
    password: String,
}

/// Réponse à une commande à distance.
#[derive(Debug, Serialize, Deserialize)]
pub struct Answer {
    #[serde(default)]
    pub ok: Option<serde_json::Value>,
    #[serde(default)]
    pub error: Option<String>,
}

/// Ce qui arrive par le socket.
#[derive(Debug, Clone)]
pub enum Incoming {
    Open(Box<Request>),
    Remote {
        args: Vec<String>,
        password: Secret,
        reply: Answering,
    },
}

/// Où répondre à une commande à distance ; une seule réponse part.
#[derive(Debug, Clone)]
pub struct Answering(tokio::sync::mpsc::Sender<Answer>);

impl Answering {
    pub fn send(&self, r: Result<serde_json::Value, String>) {
        let a = match r {
            Ok(v) => Answer {
                ok: Some(v),
                error: None,
            },
            Err(e) => Answer {
                ok: None,
                error: Some(e),
            },
        };
        let _ = self.0.try_send(a);
    }
}

impl Frame {
    fn encode(r: &Request) -> Frame {
        let bytes = |s: &OsString| s.as_bytes().to_vec();
        let path = |p: &PathBuf| p.as_os_str().as_bytes().to_vec();
        Frame {
            version: VERSION,
            command: r.args.command.iter().map(bytes).collect(),
            cwd: r.cwd.as_ref().map(path),
            working_directory: r.args.working_directory.as_ref().map(path),
            hold: r.args.hold,
            tab: r.args.tab,
            env: r.env.iter().map(|(k, v)| (bytes(k), bytes(v))).collect(),
            profile: r.args.profile.clone(),
            preferences: r.args.preferences,
            layout: r.args.layout.clone(),
        }
    }

    /// La demande, si elle est sensée : chemins absolus sans octet nul,
    /// variables bien formées.
    fn decode(self) -> Option<Request> {
        if self.version != VERSION || self.command.len() > 4096 || self.env.len() > 4096 {
            return None;
        }
        let path = |b: Vec<u8>| -> Option<PathBuf> {
            (b.starts_with(b"/") && b.len() <= 4096 && !b.contains(&0))
                .then(|| PathBuf::from(OsString::from_vec(b)))
        };
        let cwd = match self.cwd {
            Some(b) => Some(path(b)?),
            None => None,
        };
        let working_directory = match self.working_directory {
            Some(b) => Some(path(b)?),
            None => None,
        };
        if self.command.iter().any(|a| a.contains(&0)) {
            return None;
        }
        let env = self
            .env
            .into_iter()
            .map(|(k, v)| {
                (!k.is_empty() && !k.contains(&b'=') && !k.contains(&0) && !v.contains(&0))
                    .then(|| (OsString::from_vec(k), OsString::from_vec(v)))
            })
            .collect::<Option<_>>()?;
        Some(Request {
            args: Args {
                command: self.command.into_iter().map(OsString::from_vec).collect(),
                working_directory,
                hold: self.hold,
                tab: self.tab,
                standalone: false,
                profile: self.profile,
                preferences: self.preferences,
                layout: self.layout,
            },
            cwd,
            env,
        })
    }
}

pub enum Endpoint {
    /// Un serveur tournait : la demande lui est passée.
    Forwarded,
    /// Ce processus devient le serveur.
    Server(Arc<Server>),
    /// Pas de dossier d'exécution privé : processus seul.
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

impl std::hash::Hash for Server {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.path.hash(state);
    }
}

/// Dossier du socket : `$XDG_RUNTIME_DIR/hyprterm`, ou `HYPRTERM_RUNTIME_DIR`
/// (essais isolés).
pub fn folder() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("HYPRTERM_RUNTIME_DIR").map(PathBuf::from) {
        return d.is_absolute().then_some(d);
    }
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from)?;
    runtime.is_absolute().then(|| runtime.join("hyprterm"))
}

pub fn start(request: &Request) -> io::Result<Endpoint> {
    let Some(folder) = folder() else {
        return Ok(Endpoint::Disabled);
    };
    let uid = rustix::process::geteuid().as_raw();
    if let Some(parent) = folder.parent()
        && !private(parent, uid)?
        && std::env::var_os("HYPRTERM_RUNTIME_DIR").is_none()
    {
        return Ok(Endpoint::Disabled);
    }
    match fs::DirBuilder::new().mode(0o700).create(&folder) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    if !private(&folder, uid)? {
        return Ok(Endpoint::Disabled);
    }
    let socket = folder.join("control.sock");
    let lock = fs::File::from(rustix::fs::openat(
        CWD,
        folder.join("lock"),
        OFlags::CREATE | OFlags::RDWR | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::RUSR | Mode::WUSR,
    )?);
    match rustix::fs::flock(&lock, FlockOperation::NonBlockingLockExclusive) {
        Ok(()) => {}
        Err(rustix::io::Errno::WOULDBLOCK) => {
            forward(&socket, request)?;
            return Ok(Endpoint::Forwarded);
        }
        Err(e) => return Err(e.into()),
    }
    match fs::remove_file(&socket) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let listener = UnixListener::bind(&socket)?;
    listener.set_nonblocking(true)?;
    Ok(Endpoint::Server(Arc::new(Server {
        listener,
        path: socket,
        _lock: lock,
    })))
}

fn private(path: &Path, uid: u32) -> io::Result<bool> {
    let m = fs::symlink_metadata(path)?;
    Ok(m.is_dir() && m.uid() == uid && m.mode() & 0o077 == 0)
}

fn forward(socket: &Path, request: &Request) -> io::Result<()> {
    let data = serde_json::to_vec(&Frame::encode(request))?;
    if data.len() > LIMIT {
        return Err(io::Error::other("demande trop grande"));
    }
    let mut c = {
        // Le serveur peut être en train de démarrer : socket pas encore là.
        let start = std::time::Instant::now();
        loop {
            match UnixStream::connect(socket) {
                Ok(c) => break c,
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
                    ) && start.elapsed() < Duration::from_millis(300) =>
                {
                    std::thread::sleep(Duration::from_millis(15))
                }
                Err(e) => return Err(e),
            }
        }
    };
    send(&mut c, &data)?;
    let mut status = [0];
    c.read_exact(&mut status)?;
    if status[0] == 1 {
        Ok(())
    } else {
        Err(io::Error::other("demande refusée par le serveur"))
    }
}

fn send(c: &mut UnixStream, data: &[u8]) -> io::Result<()> {
    c.set_read_timeout(Some(WAIT))?;
    c.set_write_timeout(Some(WAIT))?;
    c.write_all(&(data.len() as u32).to_be_bytes())?;
    c.write_all(data)
}

/// Passe une commande à distance au HyprTerm qui tourne.
pub fn remote(args: Vec<String>, password: String) -> io::Result<Answer> {
    let none = || io::Error::other(hyprdesk_i18n::tr("aucun KTerm ne tourne"));
    let mut c =
        UnixStream::connect(folder().ok_or_else(none)?.join("control.sock")).map_err(|_| none())?;
    let data = serde_json::to_vec(&RemoteFrame {
        remote: args,
        password,
    })?;
    if data.len() > LIMIT {
        return Err(io::Error::other("demande trop grande"));
    }
    send(&mut c, &data)?;
    // Un trousseau verrouillé demande son mot de passe : il faut le temps.
    c.set_read_timeout(Some(ANSWER))?;
    let mut size = [0; 4];
    c.read_exact(&mut size)?;
    let size = u32::from_be_bytes(size) as usize;
    if size > ANSWER_LIMIT {
        return Err(io::Error::other("réponse trop grande"));
    }
    let mut data = vec![0; size];
    c.read_exact(&mut data)?;
    Ok(serde_json::from_slice(&data)?)
}

/// Demandes reçues par le serveur.
pub fn subscription(server: &Arc<Server>) -> impl Stream<Item = Incoming> + use<> {
    let server = server.clone();
    stream::channel(12, async move |mut out| {
        let Ok(listener) = server
            .listener
            .try_clone()
            .and_then(tokio::net::UnixListener::from_std)
        else {
            return;
        };
        let uid = rustix::process::geteuid().as_raw();
        while let Ok((mut c, _)) = listener.accept().await {
            if !c.peer_cred().is_ok_and(|p| p.uid() == uid) {
                continue;
            }
            let request = tokio::time::timeout(WAIT, receive(&mut c))
                .await
                .ok()
                .flatten();
            let status = match request {
                Some(Received::Open(r)) => {
                    if out.send(Incoming::Open(r)).await.is_err() {
                        return;
                    }
                    1
                }
                Some(Received::Remote(f)) => {
                    let (tx, rx) = tokio::sync::mpsc::channel(1);
                    let m = Incoming::Remote {
                        args: f.remote,
                        password: Secret::new(f.password),
                        reply: Answering(tx),
                    };
                    if out.send(m).await.is_err() {
                        return;
                    }
                    // La réponse attend à part : d'autres demandes passent.
                    tokio::spawn(answer(c, rx));
                    continue;
                }
                None => 0,
            };
            let _ = tokio::time::timeout(WAIT, c.write_all(&[status])).await;
        }
    })
}

enum Received {
    Open(Box<Request>),
    Remote(RemoteFrame),
}

async fn answer(
    mut c: tokio::net::UnixStream,
    mut rx: tokio::sync::mpsc::Receiver<Answer>,
) -> Option<()> {
    let a = tokio::time::timeout(ANSWER, rx.recv()).await.ok()??;
    let data = serde_json::to_vec(&a).ok()?;
    let sent = async {
        c.write_all(&(data.len() as u32).to_be_bytes()).await?;
        c.write_all(&data).await
    };
    tokio::time::timeout(WAIT, sent).await.ok()?.ok()
}

async fn receive(c: &mut tokio::net::UnixStream) -> Option<Received> {
    let size = c.read_u32().await.ok()? as usize;
    if size == 0 || size > LIMIT {
        return None;
    }
    let mut data = vec![0; size];
    c.read_exact(&mut data).await.ok()?;
    if let Ok(f) = serde_json::from_slice::<RemoteFrame>(&data) {
        return Some(Received::Remote(f));
    }
    let r = serde_json::from_slice::<Frame>(&data).ok()?.decode()?;
    Some(Received::Open(Box::new(r)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn demande() -> Request {
        Request {
            args: Args {
                command: vec!["htop".into(), "-d".into(), "10".into()],
                working_directory: Some("/srv".into()),
                hold: true,
                tab: true,
                standalone: false,
                profile: Some("Serveurs".into()),
                preferences: false,
                layout: Some("Mon travail".into()),
            },
            cwd: Some("/home/moi".into()),
            env: vec![("SSH_AUTH_SOCK".into(), "/run/agent".into())],
        }
    }

    #[test]
    fn trame_aller_retour() {
        let r = demande();
        let back = Frame::encode(&r).decode().unwrap();
        assert_eq!(back, r);
        // Octets non UTF-8 gardés.
        let mut r = demande();
        r.args.command = vec![OsString::from_vec(vec![b'a', 0xff])];
        assert_eq!(Frame::encode(&r).decode().unwrap(), r);
    }

    #[test]
    fn trames_refusées() {
        let mut f = Frame::encode(&demande());
        f.cwd = Some(b"relatif".to_vec());
        assert!(f.decode().is_none());
        let mut f = Frame::encode(&demande());
        f.env.push((b"A=B".to_vec(), b"x".to_vec()));
        assert!(f.decode().is_none());
        let mut f = Frame::encode(&demande());
        f.command.push(b"a\0b".to_vec());
        assert!(f.decode().is_none());
        let mut f = Frame::encode(&demande());
        f.version = 99;
        assert!(f.decode().is_none());
    }

    #[test]
    fn second_lancement_transmis() {
        // Un serveur dans un dossier jetable ; la seconde demande lui arrive.
        let dir = std::env::temp_dir().join(format!("hyprterm-ipc-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        // SAFETY : test seul à lire cette variable.
        unsafe { std::env::set_var("HYPRTERM_RUNTIME_DIR", &dir) };
        let Endpoint::Server(server) = start(&demande()).unwrap() else {
            panic!("pas serveur")
        };
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let got = rt.block_on(async {
            use iced::futures::StreamExt;
            let mut s = Box::pin(subscription(&server));
            let sender =
                std::thread::spawn(|| start(&demande()).map(|e| matches!(e, Endpoint::Forwarded)));
            let got = tokio::time::timeout(Duration::from_secs(5), s.next()).await;
            (got, sender.join().unwrap())
        });
        assert!(got.1.unwrap(), "seconde instance transmise");
        let Some(Incoming::Open(r)) = got.0.unwrap() else {
            panic!("pas une ouverture")
        };
        assert_eq!(*r, demande());
        // Une commande à distance reçoit sa réponse.
        let answer = rt.block_on(async {
            use iced::futures::StreamExt;
            let mut s = Box::pin(subscription(&server));
            let sender = std::thread::spawn(|| remote(vec!["ls".into()], "clé".into()));
            let m = tokio::time::timeout(Duration::from_secs(5), s.next()).await;
            let Some(Incoming::Remote {
                args,
                password,
                reply,
            }) = m.unwrap()
            else {
                panic!("pas une commande")
            };
            assert_eq!((args, password.expose()), (vec!["ls".to_owned()], "clé"));
            reply.send(Ok(serde_json::json!([1])));
            while !sender.is_finished() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            sender.join().unwrap().unwrap()
        });
        assert_eq!(answer.ok, Some(serde_json::json!([1])));
        drop(server);
        let _ = fs::remove_dir_all(&dir);
    }
}
