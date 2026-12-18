//! Fenêtres de HyprNote : autant que la personne en ouvre, une par
//! processus. Chacune tient `$XDG_RUNTIME_DIR/hyprnote/<pid>.sock` (dossier
//! en 0700) et répond à une seule question : « as-tu ce fichier ? ». Une
//! ouverture d'un fichier déjà ouvert donne le focus à sa fenêtre plutôt
//! que d'en ouvrir une seconde dessus ; le reste ouvre une fenêtre.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

/// Ce que devient ce processus.
#[derive(Debug, PartialEq, Eq)]
pub enum Role {
    /// Une fenêtre à ouvrir ; `autres` : d'autres fenêtres sont ouvertes.
    Fenetre { autres: bool },
    /// Le fichier était ouvert ailleurs : sa fenêtre a le focus.
    Montre,
}

/// Fichier de la note de cette fenêtre, lu par le fil qui répond.
static OUVERT: Mutex<Option<PathBuf>> = Mutex::new(None);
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
fn meme(a: &Path, b: &Path) -> bool {
    let c = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    a == b || c(a) == c(b)
}

/// La note que montre cette fenêtre (après chaque message).
pub fn tenir(chemin: Option<&Path>) {
    let mut o = OUVERT.lock().unwrap_or_else(|e| e.into_inner());
    if o.as_deref() != chemin {
        *o = chemin.map(Path::to_path_buf);
    }
}

/// Cherche le fichier dans les autres fenêtres, puis prend sa propre prise.
/// `seule` : une fenêtre de plus, sans chercher (`--new-window`).
pub fn prendre(fichier: Option<&Path>, seule: bool) -> Role {
    let Some(dir) = dossier() else {
        return Role::Fenetre { autres: false };
    };
    let mut autres = false;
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
            Ok(false) => autres = true,
            Ok(true) => {
                if let Some(pid) = p.file_stem().and_then(|s| s.to_str()) {
                    lever(pid);
                }
                return Role::Montre;
            }
        }
    }
    let prise = dir.join(format!("{}.sock", std::process::id()));
    let _ = std::fs::remove_file(&prise);
    if let Ok(l) = UnixListener::bind(&prise) {
        *PRISE.lock().unwrap_or_else(|e| e.into_inner()) = Some(prise);
        let _ = std::thread::Builder::new()
            .name("hyprnote fenêtres".into())
            .spawn(move || repondre(l));
    }
    Role::Fenetre { autres }
}

/// Retire la prise de cette fenêtre.
pub fn quitter() {
    if let Some(p) = PRISE.lock().unwrap_or_else(|e| e.into_inner()).take() {
        let _ = std::fs::remove_file(p);
    }
}

/// « As-tu ce fichier ? » (sans fichier : « es-tu là ? »).
fn demander(prise: &Path, fichier: Option<&Path>) -> std::io::Result<bool> {
    let mut c = UnixStream::connect(prise)?;
    c.set_write_timeout(Some(Duration::from_millis(500)))?;
    c.set_read_timeout(Some(Duration::from_millis(500)))?;
    let q = serde_json::json!({ "fichier": fichier }).to_string();
    c.write_all(format!("{q}\n").as_bytes())?;
    let mut r = String::new();
    BufReader::new(c).read_line(&mut r)?;
    Ok(r.trim() == "oui")
}

fn repondre(l: UnixListener) {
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
        let demande = serde_json::from_str::<serde_json::Value>(ligne.trim())
            .ok()
            .and_then(|v| v.get("fichier")?.as_str().map(PathBuf::from));
        let oui = demande.is_some_and(|f| {
            OUVERT
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_deref()
                .is_some_and(|o| meme(o, &f))
        });
        let _ = (&c).write_all(if oui { b"oui\n" } else { b"non\n" });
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
fn lever(pid: &str) {
    if !pid.chars().all(|c| c.is_ascii_digit()) {
        return;
    }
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
        std::thread::spawn(move || repondre(l));
        tenir(Some(&f));
        assert!(demander(&prise, Some(&f)).unwrap());
        // Un autre chemin vers le même fichier.
        let detour = d.path().join(".").join("a.md");
        assert!(demander(&prise, Some(&detour)).unwrap());
        assert!(!demander(&prise, Some(&d.path().join("b.md"))).unwrap());
        assert!(!demander(&prise, None).unwrap());
        // Prise sans fenêtre derrière.
        assert!(demander(&d.path().join("2.sock"), None).is_err());
    }
}
