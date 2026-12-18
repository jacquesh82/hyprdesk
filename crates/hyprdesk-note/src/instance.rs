//! Fenêtres de HyprNote : autant que la personne en ouvre, une par
//! processus. Chacune tient `$XDG_RUNTIME_DIR/hyprnote/<pid>.sock` (dossier
//! en 0700) qui répond à « as-tu ce fichier ? » et prend « ouvre ceci ».
//!
//! Une ouverture, dans l'ordre :
//! - fichier déjà ouvert : sa fenêtre passe devant, sur son onglet ;
//! - une fenêtre HyprNote sur le bureau actif (Hyprland) : un onglet chez
//!   elle ;
//! - sinon une fenêtre. `--new-window` va droit à la fenêtre.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use iced::futures::channel::mpsc;
use iced::futures::{SinkExt, Stream, StreamExt};

use crate::app::{Demande, Message};

/// Ce que devient ce processus.
#[derive(Debug, PartialEq, Eq)]
pub enum Role {
    /// Une fenêtre à ouvrir ; `autres` : d'autres fenêtres sont ouvertes.
    Fenetre { autres: bool },
    /// Une autre fenêtre a pris l'ouverture et passe devant.
    Transmis,
}

/// Fichiers ouverts dans cette fenêtre, lus par le fil qui répond.
static OUVERTS: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
/// Ouvertures reçues, vers l'application.
static RECUES: Mutex<Option<mpsc::UnboundedReceiver<Demande>>> = Mutex::new(None);
/// Prise de cette fenêtre, retirée en partant.
static PRISE: Mutex<Option<PathBuf>> = Mutex::new(None);

fn dossier() -> Option<PathBuf> {
    let r = std::env::var_os("XDG_RUNTIME_DIR").filter(|v| !v.is_empty())?;
    let dir = PathBuf::from(r).join("hyprnote");
    if std::fs::DirBuilder::new().mode(0o700).create(&dir).is_err() && !dir.is_dir() {
        return None;
    }
    // SAFETY : getuid ne peut pas échouer.
    let uid = unsafe { libc::getuid() };
    std::fs::symlink_metadata(&dir)
        .is_ok_and(|m| m.is_dir() && m.uid() == uid && m.mode() & 0o077 == 0)
        .then_some(dir)
}

/// Même fichier, quel que soit le chemin pris pour le nommer.
pub fn meme(a: &Path, b: &Path) -> bool {
    let c = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    a == b || c(a) == c(b)
}

/// Les fichiers que tient cette fenêtre (après chaque message).
pub fn tenir(chemins: Vec<PathBuf>) {
    let mut o = OUVERTS.lock().unwrap_or_else(|e| e.into_inner());
    if *o != chemins {
        *o = chemins;
    }
}

/// Cherche le fichier dans les autres fenêtres, puis prend sa propre prise.
/// `seule` : une fenêtre de plus, sans chercher (`--new-window`).
pub fn prendre(d: &Demande, seule: bool) -> Role {
    let fichier = d.fichier.as_deref();
    let Some(dir) = dossier() else {
        return Role::Fenetre { autres: false };
    };
    let mut vivantes: Vec<(u32, PathBuf)> = Vec::new();
    let mut prises: Vec<PathBuf> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "sock"))
        .collect();
    prises.sort();
    for p in prises {
        match demander(&p, fichier.filter(|_| !seule)) {
            // Fenêtre partie sans ranger (arrêt brutal) : sa prise traîne.
            Err(_) => {
                let _ = std::fs::remove_file(&p);
            }
            Ok(false) => {
                if let Some(pid) = pid_de(&p) {
                    vivantes.push((pid, p));
                }
            }
            // Elle montre l'onglet de ce fichier, et passe devant.
            Ok(true) => {
                if transmettre(&p, d).is_ok()
                    && let Some(pid) = pid_de(&p)
                {
                    lever(pid);
                }
                return Role::Transmis;
            }
        }
    }
    // Une fenêtre sur ce bureau : un onglet chez elle.
    if !seule
        && let Some((pid, p)) = sur_ce_bureau(&vivantes)
        && transmettre(&p, d).is_ok()
    {
        lever(pid);
        return Role::Transmis;
    }
    let autres = !vivantes.is_empty();
    let (envoi, recues) = mpsc::unbounded();
    *RECUES.lock().unwrap_or_else(|e| e.into_inner()) = Some(recues);
    let prise = dir.join(format!("{}.sock", std::process::id()));
    let _ = std::fs::remove_file(&prise);
    if let Ok(l) = UnixListener::bind(&prise) {
        *PRISE.lock().unwrap_or_else(|e| e.into_inner()) = Some(prise);
        let _ = std::thread::Builder::new()
            .name("hyprnote fenêtres".into())
            .spawn(move || repondre(l, envoi, &OUVERTS));
    }
    Role::Fenetre { autres }
}

/// Retire la prise de cette fenêtre.
pub fn quitter() {
    if let Some(p) = PRISE.lock().unwrap_or_else(|e| e.into_inner()).take() {
        let _ = std::fs::remove_file(p);
    }
}

fn pid_de(prise: &Path) -> Option<u32> {
    prise.file_stem()?.to_str()?.parse().ok()
}

fn echanger(prise: &Path, q: serde_json::Value) -> std::io::Result<String> {
    let mut c = UnixStream::connect(prise)?;
    c.set_write_timeout(Some(Duration::from_millis(500)))?;
    c.set_read_timeout(Some(Duration::from_millis(500)))?;
    c.write_all(format!("{q}\n").as_bytes())?;
    let mut r = String::new();
    BufReader::new(c).read_line(&mut r)?;
    Ok(r.trim().to_owned())
}

/// « As-tu ce fichier ? » (sans fichier : « es-tu là ? »).
fn demander(prise: &Path, fichier: Option<&Path>) -> std::io::Result<bool> {
    Ok(echanger(prise, serde_json::json!({ "fichier": fichier }))? == "oui")
}

/// « Ouvre ceci » : la fenêtre en fait un onglet.
fn transmettre(prise: &Path, d: &Demande) -> std::io::Result<()> {
    match echanger(prise, serde_json::json!({ "ouvrir": d }))?.as_str() {
        "ok" => Ok(()),
        _ => Err(std::io::Error::other("refusé")),
    }
}

/// Fenêtre HyprNote du bureau actif parmi `vivantes`, la plus récemment
/// active d'abord. Sans Hyprland : aucune.
fn sur_ce_bureau(vivantes: &[(u32, PathBuf)]) -> Option<(u32, PathBuf)> {
    let lire = |quoi: &str| -> Option<serde_json::Value> {
        let o = std::process::Command::new("hyprctl")
            .args(["-j", quoi])
            .stderr(std::process::Stdio::null())
            .output()
            .ok()?;
        if !o.status.success() {
            return None;
        }
        serde_json::from_slice(&o.stdout).ok()
    };
    let bureau = lire("activeworkspace")?.get("id")?.as_i64()?;
    let clients = lire("clients")?;
    let mut ici: Vec<(i64, u32)> = clients
        .as_array()?
        .iter()
        .filter(|c| c["class"].as_str() == Some(hyprdesk_note::APP_ID))
        .filter(|c| c["workspace"]["id"].as_i64() == Some(bureau))
        .filter_map(|c| {
            let pid = u32::try_from(c["pid"].as_i64()?).ok()?;
            Some((c["focusHistoryID"].as_i64().unwrap_or(i64::MAX), pid))
        })
        .collect();
    ici.sort();
    ici.into_iter()
        .find_map(|(_, pid)| vivantes.iter().find(|(p, _)| *p == pid).cloned())
}

/// Ouvertures passées par les autres lancements.
pub fn demandes() -> impl Stream<Item = Message> {
    iced::stream::channel(4, async |mut out| {
        let Some(mut recues) = RECUES.lock().unwrap_or_else(|e| e.into_inner()).take() else {
            return;
        };
        while let Some(d) = recues.next().await {
            if out.send(Message::Demande(d)).await.is_err() {
                return;
            }
        }
    })
}

fn repondre(
    l: UnixListener,
    envoi: mpsc::UnboundedSender<Demande>,
    ouverts: &'static Mutex<Vec<PathBuf>>,
) {
    // SAFETY : getuid ne peut pas échouer.
    let uid = unsafe { libc::getuid() };
    for c in l.incoming().flatten() {
        let a_soi = uid_du_pair(&c).is_some_and(|u| u == uid);
        if !a_soi {
            continue;
        }
        let _ = c.set_read_timeout(Some(Duration::from_millis(500)));
        let mut ligne = String::new();
        let mut r = BufReader::new(&c);
        if r.read_line(&mut ligne).is_err() {
            continue;
        }
        let v = serde_json::from_str::<serde_json::Value>(ligne.trim()).unwrap_or_default();
        let reponse: &[u8] = if let Some(d) = v.get("ouvrir") {
            let d: Demande = serde_json::from_value(d.clone()).unwrap_or_default();
            if envoi.unbounded_send(d).is_ok() {
                b"ok\n"
            } else {
                b"non\n"
            }
        } else {
            let f = v.get("fichier").and_then(|f| f.as_str()).map(PathBuf::from);
            let oui = f.is_some_and(|f| {
                ouverts
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .iter()
                    .any(|o| meme(o, &f))
            });
            if oui { b"oui\n" } else { b"non\n" }
        };
        let _ = (&c).write_all(reponse);
    }
}

/// Propriétaire de l'autre bout.
fn uid_du_pair(c: &UnixStream) -> Option<u32> {
    use std::os::fd::AsRawFd;
    let mut cred = libc::ucred {
        pid: 0,
        uid: 0,
        gid: 0,
    };
    let mut n = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY : tampon et longueur valides, descripteur tenu par `c`.
    let r = unsafe {
        libc::getsockopt(
            c.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&mut cred as *mut libc::ucred).cast(),
            &mut n,
        )
    };
    (r == 0).then_some(cred.uid)
}

/// Focus à la fenêtre de ce processus (Hyprland, configuration Lua).
fn lever(pid: u32) {
    let _ = std::process::Command::new("hyprctl")
        .arg("dispatch")
        .arg(format!("hl.dsp.focus({{ window = \"pid:{pid}\" }})"))
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

/// Ouvre une autre fenêtre, sur une nouvelle note.
pub fn nouvelle_fenetre() {
    // Après une mise à jour, l'exécutable en cours peut avoir été remplacé :
    // le nom de PATH, alors.
    let exe = std::env::current_exe()
        .ok()
        .filter(|p| p.exists())
        .unwrap_or_else(|| PathBuf::from("hyprdesk-note"));
    let mut c = std::process::Command::new(exe);
    c.arg("--new-window").arg("--new");
    {
        use std::os::unix::process::CommandExt;
        c.process_group(0);
    }
    if let Err(e) = c.spawn() {
        eprintln!("hyprdesk-note : nouvelle fenêtre : {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn une_fenetre_repond_pour_son_fichier() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("a.md");
        std::fs::write(&f, "x").unwrap();
        let prise = d.path().join("1.sock");
        let l = UnixListener::bind(&prise).unwrap();
        let (envoi, mut recues) = mpsc::unbounded();
        static OUVERTS_ESSAI: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
        *OUVERTS_ESSAI.lock().unwrap() = vec![d.path().join("autre.md"), f.clone()];
        std::thread::spawn(move || repondre(l, envoi, &OUVERTS_ESSAI));
        assert!(demander(&prise, Some(&f)).unwrap());
        // Un autre chemin vers le même fichier.
        let detour = d.path().join(".").join("a.md");
        assert!(demander(&prise, Some(&detour)).unwrap());
        assert!(!demander(&prise, Some(&d.path().join("b.md"))).unwrap());
        assert!(!demander(&prise, None).unwrap());
        // « Ouvre ceci » arrive à l'application.
        let o = Demande {
            fichier: Some(d.path().join("c.md")),
            nouvelle: false,
        };
        transmettre(&prise, &o).unwrap();
        assert_eq!(recues.try_recv().ok(), Some(o));
        assert_eq!(pid_de(Path::new("/r/hyprnote/42.sock")), Some(42));
        // Prise sans fenêtre derrière.
        assert!(demander(&d.path().join("2.sock"), None).is_err());
    }
}
