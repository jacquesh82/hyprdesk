//! Instance unique, comme HyprPerf et HyprFiles : la première fenêtre tient
//! `$XDG_RUNTIME_DIR/hyprstore/control.sock` (dossier en 0700, gardé par un
//! verrou) ; une seconde ouverture lui passe `page=…;search=…;app=…`, donne
//! le focus à la fenêtre existante et s'arrête. Le pair doit être le même
//! utilisateur. Une demande ouvre une vue, elle n'installe jamais rien.

use std::io::{BufRead, BufReader, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use hyprdesk_store::chemins::Chemins;
use iced::futures::{SinkExt, Stream};

use super::{Demande, Message, Page};

pub enum Role {
    /// Première fenêtre : le serveur est prêt.
    Serveur,
    /// Une fenêtre existait : la demande lui a été passée.
    Transmis,
    /// Pas d'instance unique possible (pas de dossier privé) : on ouvre.
    Seul,
}

static ECOUTE: OnceLock<Mutex<Option<UnixListener>>> = OnceLock::new();
static VERROU: OnceLock<std::fs::File> = OnceLock::new();

/// Valeur sans `;` ni saut de ligne (séparateurs du protocole).
fn propre(v: &str) -> String {
    v.chars()
        .map(|c| if c == ';' || c.is_control() { ' ' } else { c })
        .collect()
}

pub(super) fn encoder(d: &Demande) -> String {
    format!(
        "page={};search={};app={}\n",
        d.page.map(Page::id).unwrap_or_default(),
        d.recherche.as_deref().map(propre).unwrap_or_default(),
        d.app.as_deref().map(propre).unwrap_or_default()
    )
}

pub(super) fn decoder(ligne: &str) -> Demande {
    let mut d = Demande::default();
    for champ in ligne.trim_end_matches('\n').split(';') {
        match champ.split_once('=') {
            Some(("page", v)) => d.page = Page::lire(v),
            Some(("search", v)) if !v.is_empty() => d.recherche = Some(v.to_string()),
            Some(("app", v)) if !v.is_empty() => d.app = Some(v.to_string()),
            _ => {}
        }
    }
    d
}

/// Prend la place de première fenêtre, ou passe la demande à celle qui l'a.
pub fn prendre(chemins: &Chemins, d: &Demande) -> Role {
    let Some(dir) = chemins.runtime.clone() else {
        return Role::Seul;
    };
    if std::fs::DirBuilder::new().mode(0o700).create(&dir).is_err() && !dir.is_dir() {
        return Role::Seul;
    }
    // SAFETY : getuid ne peut pas échouer.
    let uid = unsafe { libc::getuid() };
    let prive = std::fs::symlink_metadata(&dir)
        .is_ok_and(|m| m.is_dir() && m.uid() == uid && m.mode() & 0o077 == 0);
    if !prive {
        return Role::Seul;
    }
    let Ok(verrou) = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(dir.join("lock"))
    else {
        return Role::Seul;
    };
    let socket = dir.join("control.sock");
    // SAFETY : descripteur valide, tenu par `verrou`.
    let pris = unsafe { libc::flock(verrou.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0;
    if !pris {
        return match transmettre(&socket, d) {
            Ok(()) => {
                lever_la_fenetre();
                Role::Transmis
            }
            Err(_) => Role::Seul,
        };
    }
    let _ = std::fs::remove_file(&socket);
    let Ok(l) = UnixListener::bind(&socket) else {
        return Role::Seul;
    };
    let _ = VERROU.set(verrou);
    let _ = ECOUTE.set(Mutex::new(Some(l)));
    Role::Serveur
}

fn transmettre(socket: &Path, d: &Demande) -> std::io::Result<()> {
    let debut = std::time::Instant::now();
    let mut c = loop {
        match UnixStream::connect(socket) {
            Ok(c) => break c,
            Err(_) if debut.elapsed() < Duration::from_millis(400) => {
                std::thread::sleep(Duration::from_millis(20))
            }
            Err(e) => return Err(e),
        }
    };
    c.set_write_timeout(Some(Duration::from_secs(2)))?;
    c.set_read_timeout(Some(Duration::from_secs(2)))?;
    c.write_all(encoder(d).as_bytes())?;
    let mut ok = String::new();
    BufReader::new(c).read_line(&mut ok)?;
    if ok.trim() == "ok" {
        Ok(())
    } else {
        Err(std::io::Error::other("refusé"))
    }
}

/// Focus à la fenêtre existante (Hyprland, configuration Lua).
fn lever_la_fenetre() {
    let _ = std::process::Command::new("hyprctl")
        .arg("dispatch")
        .arg(format!(
            "hl.dsp.focus({{ window = \"class:{}\" }})",
            hyprdesk_store::APP_ID
        ))
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

/// Demandes des ouvertures suivantes.
pub fn demandes() -> impl Stream<Item = Message> {
    iced::stream::channel(4, async |mut out| {
        let Some(l) = ECOUTE
            .get()
            .and_then(|m| m.lock().ok().and_then(|mut l| l.take()))
        else {
            return;
        };
        if l.set_nonblocking(true).is_err() {
            return;
        }
        let Ok(l) = tokio::net::UnixListener::from_std(l) else {
            return;
        };
        // SAFETY : getuid ne peut pas échouer.
        let uid = unsafe { libc::getuid() };
        loop {
            let Ok((c, _)) = l.accept().await else {
                continue;
            };
            if !c.peer_cred().is_ok_and(|p| p.uid() == uid) {
                continue;
            }
            use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
            let mut r = tokio::io::BufReader::new(c);
            let mut ligne = String::new();
            if tokio::time::timeout(Duration::from_secs(2), r.read_line(&mut ligne))
                .await
                .is_err()
                || ligne.len() > 4096
            {
                continue;
            }
            let _ = r.get_mut().write_all(b"ok\n").await;
            if out.send(Message::Demande(decoder(&ligne))).await.is_err() {
                return;
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demande_aller_retour() {
        let d = Demande {
            page: Some(Page::Installees),
            recherche: Some("vlc;\nrm".into()),
            app: Some("org.videolan.VLC".into()),
            demo: false,
        };
        let e = decoder(&encoder(&d));
        assert_eq!(e.page, Some(Page::Installees));
        assert_eq!(
            e.recherche.as_deref(),
            Some("vlc  rm"),
            "séparateurs neutralisés"
        );
        assert_eq!(e.app.as_deref(), Some("org.videolan.VLC"));
        let vide = decoder("page=;search=;app=\n");
        assert!(vide.page.is_none() && vide.recherche.is_none() && vide.app.is_none());
        assert!(decoder("x").page.is_none());
    }
}
