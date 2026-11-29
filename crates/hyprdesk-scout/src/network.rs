use crate::{
    backend::{self, Answers, Password},
    plugins::Protocol,
};
use std::{
    ffi::OsString,
    fs,
    net::Ipv6Addr,
    os::unix::ffi::OsStringExt,
    path::{Component, Path, PathBuf},
    str::FromStr,
};
use tokio::process::Command;

#[derive(Debug, Clone)]
pub struct Server {
    pub protocol: Protocol,
    pub uri: String,
    user: Option<String>,
    host: String,
    port: Option<u16>,
    path: Vec<u8>,
}

impl Server {
    pub fn parse(protocol: Protocol, value: &str) -> Result<Self, String> {
        let value = value.trim();
        if value.len() > 4096 || value.chars().any(char::is_control) || value.contains(['#', '?']) {
            return Err(invalid());
        }
        let (scheme, tail) = value.split_once("://").ok_or_else(invalid)?;
        if !protocol.matches(scheme) {
            return Err(invalid());
        }
        let (authority, path) = tail.split_once('/').unwrap_or((tail, ""));
        let (user, host) = match authority.split_once('@') {
            Some((user, host)) => {
                if !identifier(user, b"._-") {
                    return Err(invalid());
                }
                (Some(user.to_owned()), host)
            }
            None => (None, authority),
        };
        let (host, port) = if let Some(inner) = host.strip_prefix('[') {
            let (address, suffix) = inner.split_once(']').ok_or_else(invalid)?;
            Ipv6Addr::from_str(address).map_err(|_| invalid())?;
            let suffix = if suffix.is_empty() {
                None
            } else {
                Some(suffix.strip_prefix(':').ok_or_else(invalid)?)
            };
            (format!("[{address}]"), suffix)
        } else {
            let (host, port) = host
                .split_once(':')
                .map_or((host, None), |(host, port)| (host, Some(port)));
            if !identifier(host, b".-_") {
                return Err(invalid());
            }
            (host.to_owned(), port)
        };
        let port = port
            .map(|value| {
                value
                    .parse::<u16>()
                    .ok()
                    .filter(|port| *port > 0)
                    .ok_or_else(invalid)
            })
            .transpose()?;
        let path = decode_path(path.as_bytes())?;
        if matches!(protocol, Protocol::Smb | Protocol::Nfs) && path.is_empty() {
            return Err(invalid());
        }
        let mut uri = format!("{}://{authority}", scheme.to_ascii_lowercase());
        if !path.is_empty() || tail.ends_with('/') {
            uri.push('/');
            uri.push_str(&encode_path(&path));
        }
        Ok(Self {
            protocol,
            uri,
            user,
            host,
            port,
            path,
        })
    }

    fn ssh_source(&self) -> OsString {
        let user = self
            .user
            .as_ref()
            .map_or_else(String::new, |user| format!("{user}@"));
        let mut source = format!("{user}{}:", self.host).into_bytes();
        if !self.path.is_empty() || self.uri.ends_with('/') {
            source.push(b'/');
            source.extend_from_slice(&self.path);
        }
        OsString::from_vec(source)
    }
}

fn identifier(value: &str, extra: &[u8]) -> bool {
    !value.is_empty()
        && value.as_bytes()[0].is_ascii_alphanumeric()
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || extra.contains(&b))
}

fn decode_path(path: &[u8]) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::with_capacity(path.len());
    let mut cursor = 0;
    while let Some(&byte) = path.get(cursor) {
        let byte = if byte == b'%' {
            let hex = path
                .get(cursor + 1..cursor + 3)
                .and_then(|hex| std::str::from_utf8(hex).ok())
                .ok_or_else(invalid)?;
            cursor += 2;
            u8::from_str_radix(hex, 16).map_err(|_| invalid())?
        } else {
            byte
        };
        if byte.is_ascii_control() {
            return Err(invalid());
        }
        bytes.push(byte);
        cursor += 1;
    }
    Ok(bytes)
}

fn encode_path(value: &[u8]) -> String {
    use std::fmt::Write;
    let mut output = String::new();
    for byte in value {
        if byte.is_ascii_alphanumeric() || b"/-._~".contains(byte) {
            output.push(char::from(*byte));
        } else {
            let _ = write!(output, "%{byte:02X}");
        }
    }
    output
}

fn invalid() -> String {
    "Invalid server address or embedded credentials / Adresse invalide ou identifiants intégrés"
        .into()
}

#[derive(Debug, Clone)]
pub struct Mount {
    pub server: Server,
    pub path: Option<PathBuf>,
}

#[derive(Debug, Clone, Default)]
pub struct Credentials {
    pub password: Password,
    pub domain: String,
    pub anonymous: bool,
}

pub fn available(protocol: Protocol) -> bool {
    let executable = |name: &str| {
        std::env::var_os("PATH")
            .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(name).is_file()))
    };
    if protocol == Protocol::Sshfs {
        return executable("sshfs") && executable("fusermount3");
    }
    let backend = match protocol {
        Protocol::Smb => "gvfsd-smb",
        Protocol::Nfs => "gvfsd-nfs",
        _ => "gvfsd-dav",
    };
    executable("gio")
        && [
            "/usr/lib",
            "/usr/libexec",
            "/usr/lib/gvfs",
            "/usr/local/libexec",
        ]
        .iter()
        .any(|dir| Path::new(dir).join(backend).is_file())
}

pub async fn mount(server: Server, credentials: Credentials) -> Result<Mount, String> {
    if server.protocol == Protocol::Sshfs {
        return mount_sshfs(server).await;
    }
    if credentials.password.get().len() > 240
        || credentials.domain.len() > 160
        || credentials.password.get().chars().any(char::is_control)
        || credentials.domain.chars().any(char::is_control)
    {
        return Err("Invalid credentials / Identifiants invalides".into());
    }
    if let Some(path) = gvfs_path(&server.uri).await {
        return Ok(Mount {
            server,
            path: Some(path),
        });
    }
    let mut command = Command::new("gio");
    command.env("LC_ALL", "C").arg("mount");
    if credentials.anonymous {
        command.arg("--anonymous");
    }
    command.arg("--").arg(&server.uri);
    let answers = (!credentials.anonymous && server.protocol != Protocol::Nfs).then(|| Answers {
        user: server.user.clone(),
        domain: credentials.domain,
        password: credentials.password,
    });
    backend::checked(backend::run(command, 40, 32_768, answers).await?)?;
    let path = gvfs_path(&server.uri).await;
    Ok(Mount { server, path })
}

async fn gvfs_path(uri: &str) -> Option<PathBuf> {
    let mut command = Command::new("gio");
    command
        .env("LC_ALL", "C")
        .args(["info", "-a", "standard::type", "--", uri]);
    let data = backend::checked(backend::run(command, 6, 32_768, None).await.ok()?).ok()?;
    let conventional = PathBuf::from(format!(
        "/run/user/{}/gvfs",
        rustix::process::geteuid().as_raw()
    ));
    let runtime_base = runtime().map(|path| path.join("gvfs"));
    let output = std::str::from_utf8(&data).ok()?;
    let path = output
        .lines()
        .find_map(|line| line.strip_prefix("local path: "))
        .map(PathBuf::from)?;
    let within = |base: &Path| path.starts_with(base) && path != base;
    ((within(&conventional) || runtime_base.as_deref().is_some_and(within))
        && !path.components().any(|c| c == Component::ParentDir))
    .then_some(path)
}

struct EmptyMountDirectory(PathBuf);

impl Drop for EmptyMountDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir(&self.0);
    }
}

fn runtime() -> Option<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
}

async fn mount_sshfs(server: Server) -> Result<Mount, String> {
    let base = runtime().ok_or("XDG_RUNTIME_DIR")?;
    let root = base.join("hyprfiles-mounts");
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};
    let mut builder = fs::DirBuilder::new();
    builder.mode(0o700);
    if let Err(error) = builder.create(&root)
        && error.kind() != std::io::ErrorKind::AlreadyExists
    {
        return Err(error.to_string());
    }
    let meta = fs::symlink_metadata(&root).map_err(|e| e.to_string())?;
    if !meta.is_dir()
        || meta.uid() != rustix::process::geteuid().as_raw()
        || meta.mode() & 0o077 != 0
    {
        return Err("Invalid mount directory / Répertoire de montage invalide".into());
    }
    let local = tempfile::tempdir_in(&root)
        .map_err(|e| e.to_string())?
        .keep();
    // Use an empty-directory cleanup only. Recursive removal would enter a live mount.
    let stage = EmptyMountDirectory(local.clone());
    let mut command = Command::new("sshfs");
    command.arg(server.ssh_source()).arg(&local)
        .args(["-o", "BatchMode=yes,StrictHostKeyChecking=yes,ConnectTimeout=10,ServerAliveInterval=10,ServerAliveCountMax=2"]);
    if let Some(port) = server.port {
        command.args(["-p", &port.to_string()]);
    }
    backend::checked(backend::run(command, 25, 8192, None).await?)?;
    if !crate::fs::mounts().contains(&local) {
        return Err("SSHFS mount was not created / Le montage SSHFS n’a pas été créé".into());
    }
    drop(stage); // remove_dir fails for an active mount.
    Ok(Mount {
        server,
        path: Some(local),
    })
}

pub async fn unmount(mount: &Mount) -> Result<(), String> {
    let mut command;
    if mount.server.protocol == Protocol::Sshfs {
        let path = mount.path.as_ref().ok_or("Missing SSHFS mount path")?;
        command = Command::new("fusermount3");
        command.args(["-u", "--"]).arg(path);
        backend::checked(backend::run(command, 12, 8192, None).await?)?;
        let _ = fs::remove_dir(path);
    } else {
        command = Command::new("gio");
        command
            .args(["mount", "--unmount", "--"])
            .arg(&mount.server.uri);
        backend::checked(backend::run(command, 20, 8192, None).await?)?;
    }
    Ok(())
}

pub struct NetworkForm {
    pub protocol: Protocol,
    pub address: String,
    pub credentials: Credentials,
}

impl NetworkForm {
    pub fn new(protocol: Protocol) -> Self {
        Self {
            protocol,
            address: String::new(),
            credentials: Credentials::default(),
        }
    }
}
