//! Transfert de fichiers avec les applications Flatpak
//! (`org.freedesktop.portal.FileTransfer`, MLG-599) : dans un bac à sable, un
//! chemin de l'hôte ne s'ouvre pas, et un chemin du bac à sable ne veut rien
//! dire ici. L'application qui donne dépose ses fichiers au portail des
//! documents et n'envoie qu'une clé ; celle qui reçoit l'échange contre des
//! chemins qu'elle peut ouvrir.
//!
//! Les appels attendent le bus : à faire hors du fil de l'interface.

use std::collections::HashMap;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;
use zbus::zvariant::{OwnedFd, Value};

/// Types qui portent une clé du portail (GTK 4, puis GTK 3).
pub const MIME: &str = "application/vnd.portal.filetransfer";
pub const MIME_GTK3: &str = "application/vnd.portal.files";
/// Attente du portail ; son premier appel démarre le service.
const WAIT: Duration = Duration::from_secs(4);
/// Descripteurs par message : la limite de D-Bus est de 253, celle du
/// portail de 16.
const BATCH: usize = 16;

/// Le portail oublie un transfert quand la connexion qui l'a ouvert se
/// ferme : une connexion pour tout le processus, sur un fil à elle.
fn bus() -> Option<&'static (tokio::runtime::Runtime, zbus::Connection)> {
    static BUS: OnceLock<Option<(tokio::runtime::Runtime, zbus::Connection)>> = OnceLock::new();
    BUS.get_or_init(|| {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("hyprdesk-dnd-bus")
            .enable_all()
            .build()
            .ok()?;
        let conn = runtime
            .block_on(async { tokio::time::timeout(WAIT, zbus::Connection::session()).await })
            .ok()?
            .ok()?;
        Some((runtime, conn))
    })
    .as_ref()
}

fn call<T>(
    work: impl AsyncFnOnce(zbus::Proxy<'static>) -> zbus::Result<T>,
    what: &str,
) -> Option<T> {
    let (runtime, conn) = bus()?;
    let result = runtime.block_on(async {
        tokio::time::timeout(WAIT, async {
            let proxy = zbus::Proxy::new(
                conn,
                "org.freedesktop.portal.Documents",
                "/org/freedesktop/portal/documents",
                "org.freedesktop.portal.FileTransfer",
            )
            .await?;
            work(proxy).await
        })
        .await
    });
    match result {
        Ok(Ok(value)) => Some(value),
        Ok(Err(e)) => {
            crate::trace(&format!("portail : {what} refusé, {e}"));
            None
        }
        Err(_) => {
            crate::trace(&format!("portail : {what} sans réponse"));
            None
        }
    }
}

/// Clé du portail pour `paths`, en lecture seule ; `None` sans portail.
pub fn key(paths: &[PathBuf]) -> Option<String> {
    let fds: Vec<OwnedFd> = paths
        .iter()
        .filter_map(|p| {
            std::fs::OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_PATH | libc::O_CLOEXEC)
                .open(p)
                .ok()
        })
        .map(|f| OwnedFd::from(std::os::fd::OwnedFd::from(f)))
        .collect();
    if fds.is_empty() {
        return None;
    }
    call(
        async |proxy| {
            let options: HashMap<&str, Value> =
                HashMap::from([("writable", false.into()), ("autostop", true.into())]);
            let key: String = proxy.call("StartTransfer", &(options,)).await?;
            let mut fds = fds;
            while !fds.is_empty() {
                let batch: Vec<OwnedFd> = fds.drain(..fds.len().min(BATCH)).collect();
                let none: HashMap<&str, Value> = HashMap::new();
                proxy
                    .call::<_, _, ()>("AddFiles", &(&key, batch, none))
                    .await?;
            }
            Ok(key)
        },
        "dépôt",
    )
}

/// Fichiers d'une clé reçue d'une autre application.
pub fn files(key: &[u8]) -> Option<Vec<PathBuf>> {
    let key = std::str::from_utf8(key).ok()?.trim_end_matches('\0').trim();
    // Une clé du portail est un nombre ou un jeton court.
    if key.is_empty() || key.len() > 256 || key.chars().any(char::is_control) {
        return None;
    }
    let files: Vec<String> = call(
        async |proxy| {
            let none: HashMap<&str, Value> = HashMap::new();
            proxy.call("RetrieveFiles", &(key, none)).await
        },
        "lecture",
    )?;
    let files: Vec<PathBuf> = files
        .into_iter()
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .collect();
    (!files.is_empty()).then_some(files)
}

/// Un de ces chemins ne s'ouvre pas ici (bac à sable), ou passe par le
/// portail des documents : la clé, si la source en offre une, donne mieux.
pub fn needed(paths: &[PathBuf]) -> bool {
    let documents = std::env::var_os("XDG_RUNTIME_DIR").map(|d| Path::new(&d).join("doc"));
    paths.is_empty()
        || paths.iter().any(|p| {
            documents.as_ref().is_some_and(|d| p.starts_with(d)) || p.symlink_metadata().is_err()
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Le portail de transfert rend une clé, et la clé rend les fichiers,
    /// au-delà d'un message aussi. Passe par la session D-Bus : `cargo test
    /// -- --ignored`, dans un `dbus-run-session`.
    #[test]
    #[ignore]
    fn portail_de_transfert() {
        let dir = tempfile::tempdir().unwrap();
        let paths: Vec<PathBuf> = (0..40)
            .map(|i| dir.path().join(format!("glissé {i}.txt")))
            .collect();
        for p in &paths {
            std::fs::write(p, "x").unwrap();
        }
        let key = key(&paths).expect("clé");
        assert_eq!(files(key.as_bytes()), Some(paths));
    }

    #[test]
    fn cles_refusees() {
        assert_eq!(files(b""), None);
        assert_eq!(files(b"a\nb"), None);
        assert_eq!(files(&[b'a'; 300]), None);
        assert_eq!(files(b"\xff\xfe"), None);
    }

    #[test]
    fn chemins_a_demander() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("f");
        std::fs::write(&file, "").unwrap();
        assert!(!needed(std::slice::from_ref(&file)));
        assert!(needed(&[file, "/nexiste/pas".into()]));
        assert!(needed(&[]));
    }
}
