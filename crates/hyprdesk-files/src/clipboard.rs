//! Fichiers coupés ou copiés, dans le presse-papiers Wayland : ce que
//! HyprFiles copie se colle sur le bureau, dans Nautilus ou Dolphin, et
//! l'inverse.
//!
//! - Écriture : `hyprdesk_dnd::clipboard` offre tous les types ; ici, le
//!   repli, `wl-copy --type text/uri-list` (le type que GTK, Qt, Thunar et
//!   les autres savent coller). wl-copy n'offre qu'un type : le
//!   « couper » de HyprFiles et du bureau passe par une marque dans
//!   `$XDG_RUNTIME_DIR`, qui ne vaut que si le presse-papiers porte encore
//!   les mêmes fichiers.
//! - Lecture : `x-special/gnome-copied-files` d'abord (Nautilus, Nemo,
//!   Caja : `copy` ou `cut` puis les URI), sinon `text/uri-list` avec
//!   `application/x-kde-cutselection` (Dolphin) ou la marque.
//!
//! Les appels lancent wl-copy ou wl-paste et attendent leur fin : à faire
//! hors du fil de l'interface. Un presse-papiers qui ne répond pas est
//! abandonné après [`WAIT`].

use crate::uri;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub const URI_LIST: &str = "text/uri-list";
pub const GNOME: &str = "x-special/gnome-copied-files";
/// `1` quand les fichiers de la liste d'URI sont coupés (Dolphin).
pub const KDE_CUT: &str = "application/x-kde-cutselection";
/// Le plus qu'une liste de fichiers puisse peser.
const MAX: u64 = 16 << 20;

/// Attente maximale d'un wl-paste : l'application source peut être figée.
pub const WAIT: Duration = Duration::from_secs(2);

/// Marque du « couper » : même contenu que `x-special/gnome-copied-files`.
const MARK: &str = "hyprdesk-files-cut";

/// Fichiers du presse-papiers ; `cut` : à déplacer au collage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Files {
    pub paths: Vec<PathBuf>,
    pub cut: bool,
}

/// Met des fichiers dans le presse-papiers.
pub fn write(paths: &[PathBuf], cut: bool) -> io::Result<()> {
    let list = uri::list(paths);
    if list.is_empty() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "no local file"));
    }
    let mut child = Command::new("wl-copy")
        .args(["--type", URI_LIST])
        .stdin(Stdio::piped())
        // wl-copy reste en fond pour servir le presse-papiers : il ne doit
        // pas garder les sorties de l'appelant.
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    child
        .stdin
        .take()
        .ok_or_else(|| io::Error::other("wl-copy stdin"))?
        .write_all(list.as_bytes())?;
    let status = child.wait()?;
    if !status.success() {
        return Err(io::Error::other(format!("wl-copy: {status}")));
    }
    if let Some(dir) = runtime_dir() {
        mark(&dir, paths, cut)?;
    }
    Ok(())
}

/// Fichiers du presse-papiers : `Ok(None)` s'il porte autre chose (ou
/// rien), `Err` s'il est injoignable (pas de session Wayland, wl-paste
/// absent ou figé) : l'appelant peut alors garder sa propre copie.
pub fn read() -> io::Result<Option<Files>> {
    // wl-paste sort en erreur quand le presse-papiers est vide.
    let Some(types) = run(Command::new("wl-paste").arg("--list-types"))? else {
        return Ok(None);
    };
    let types = String::from_utf8_lossy(&types);
    let has = |t: &str| types.lines().any(|line| line.trim() == t);
    if has(GNOME) {
        let data = raw(GNOME)?.unwrap_or_default();
        return Ok(parse_gnome(&String::from_utf8_lossy(&data)));
    }
    if has(URI_LIST) {
        let data = raw(URI_LIST)?.unwrap_or_default();
        let paths = uri::parse_list(&String::from_utf8_lossy(&data));
        if paths.is_empty() {
            return Ok(None);
        }
        let cut = has(KDE_CUT) && raw(KDE_CUT)?.is_some_and(|data| data.first() == Some(&b'1'))
            || runtime_dir().is_some_and(|dir| marked_cut(&dir, &paths));
        return Ok(Some(Files { paths, cut }));
    }
    Ok(None)
}

/// Octets du presse-papiers pour un type ; `None` s'il ne l'offre pas.
pub fn raw(mime: &str) -> io::Result<Option<Vec<u8>>> {
    run(Command::new("wl-paste").args(["--no-newline", "--type", mime]))
}

/// Le presse-papiers offre-t-il ce type ?
pub fn offers(mime: &str) -> bool {
    run(Command::new("wl-paste").arg("--list-types"))
        .ok()
        .flatten()
        .is_some_and(|types| {
            String::from_utf8_lossy(&types)
                .lines()
                .any(|line| line.trim() == mime)
        })
}

/// Le presse-papiers porte des fichiers (pour offrir « Coller ») ; `None`
/// s'il est injoignable.
pub fn offers_files() -> Option<bool> {
    let types = run(Command::new("wl-paste").arg("--list-types")).ok()?;
    Some(types.is_some_and(|types| {
        String::from_utf8_lossy(&types).lines().any(|line| {
            let line = line.trim();
            // La clé du portail : fichiers copiés dans un bac à sable.
            matches!(line, URI_LIST | GNOME) || line == "application/vnd.portal.filetransfer"
        })
    }))
}

/// Après le collage de fichiers coupés : ils ont changé de place, le
/// presse-papiers est vidé (comme Nautilus) pour ne pas les recoller.
pub fn cut_pasted() {
    unmark();
    let _ = Command::new("wl-copy")
        .arg("--clear")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// `copy` ou `cut`, puis une URI par ligne.
pub fn parse_gnome(text: &str) -> Option<Files> {
    let mut lines = text.lines();
    let cut = match lines.next()?.trim() {
        "cut" => true,
        "copy" => false,
        _ => return None,
    };
    let paths: Vec<PathBuf> = lines.filter_map(uri::to_path).collect();
    (!paths.is_empty()).then_some(Files { paths, cut })
}

/// L'inverse de [`parse_gnome`].
pub fn gnome_text(paths: &[PathBuf], cut: bool) -> String {
    let mut text = String::from(if cut { "cut" } else { "copy" });
    for uri in paths.iter().filter_map(|path| uri::from_path(path)) {
        text.push('\n');
        text.push_str(&uri);
    }
    text
}

/// Oublie la marque du « couper » : la sélection le dit elle-même.
pub fn unmark() {
    if let Some(dir) = runtime_dir() {
        let _ = std::fs::remove_file(dir.join(MARK));
    }
}

/// Note ce que porte le presse-papiers, coupé ou copié.
pub(crate) fn mark(dir: &Path, paths: &[PathBuf], cut: bool) -> io::Result<()> {
    let target = dir.join(MARK);
    if !cut {
        return match std::fs::remove_file(&target) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    let tmp = dir.join(format!("{MARK}.{}", std::process::id()));
    std::fs::write(&tmp, gnome_text(paths, cut))?;
    std::fs::rename(tmp, target)
}

/// La marque dit « couper » pour exactement ces fichiers.
pub(crate) fn marked_cut(dir: &Path, paths: &[PathBuf]) -> bool {
    std::fs::read_to_string(dir.join(MARK))
        .ok()
        .and_then(|text| parse_gnome(&text))
        .is_some_and(|files| files.cut && files.paths == paths)
}

fn runtime_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|dir| dir.is_dir())
}

/// Sortie d'une commande, abandonnée après [`WAIT`] ; `None` si elle a
/// répondu par un échec (wl-paste : presse-papiers vide, type absent).
fn run(command: &mut Command) -> io::Result<Option<Vec<u8>>> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut stdout = child
        .stdout
        .take()
        .ok_or_else(|| io::Error::other("stdout"))?;
    let reader = std::thread::spawn(move || {
        let mut out = Vec::new();
        // Au-delà, le tube se ferme et wl-paste finit en erreur.
        stdout.by_ref().take(MAX).read_to_end(&mut out).map(|_| out)
    });
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if start.elapsed() > WAIT {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::new(io::ErrorKind::TimedOut, "wl-paste"));
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let out = reader
        .join()
        .map_err(|_| io::Error::other("wl-paste reader"))??;
    Ok(status.success().then_some(out))
}
