//! Archives (MLG-564) : « Compresser… » et « Extraire ici » du menu
//! contextuel.
//!
//! `bsdtar` (libarchive, présent avec pacman) fait tout : le format d'une
//! archive créée suit son extension (`-a`). Sans lui, `tar`, `zip`/`unzip`
//! et `7z` prennent le relais selon le format. L'archive est écrite à part
//! puis posée sous un nom libre : rien n'est écrasé, une annulation ne
//! laisse rien derrière elle.

use crate::fs::cancelled;
use std::{
    ffi::{OsStr, OsString},
    fs,
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::AtomicBool,
    thread,
    time::Duration,
};

/// Formats proposés à la compression, dans l'ordre des boutons.
pub const FORMATS: [&str; 5] = [".zip", ".tar.gz", ".tar.xz", ".tar.zst", ".7z"];

/// Extensions reconnues à l'extraction (les plus longues d'abord).
const READABLE: [&str; 18] = [
    ".tar.gz",
    ".tar.xz",
    ".tar.zst",
    ".tar.bz2",
    ".tar.lz",
    ".tar.lzma",
    ".tar.Z",
    ".tgz",
    ".txz",
    ".tzst",
    ".tbz2",
    ".tbz",
    ".tar",
    ".zip",
    ".7z",
    ".rar",
    ".cpio",
    ".xar",
];

/// Le format de compression que désigne la fin de `name`.
pub fn format_of(name: &str) -> Option<&'static str> {
    let lower = name.to_lowercase();
    FORMATS
        .into_iter()
        .find(|format| lower.ends_with(format) && lower.len() > format.len())
}

/// `name` avec le format `format` à la place du sien.
pub fn with_format(name: &str, format: &str) -> String {
    let base = format_of(name).map_or(name, |old| &name[..name.len() - old.len()]);
    format!("{base}{format}")
}

/// Le nom d'une archive sans son extension, `None` si ce n'en est pas une.
pub fn stem(name: &str) -> Option<&str> {
    let lower = name.to_lowercase();
    READABLE
        .into_iter()
        .find(|ext| lower.ends_with(&ext.to_lowercase()) && lower.len() > ext.len())
        .map(|ext| &name[..name.len() - ext.len()])
}

/// Un fichier qui se laisse extraire.
pub fn is_archive(path: &Path) -> bool {
    path.file_name()
        .and_then(OsStr::to_str)
        .and_then(stem)
        .is_some()
}

/// Les formats qu'un outil du poste sait écrire.
pub fn writable() -> Vec<&'static str> {
    let bsdtar = crate::apps::which("bsdtar");
    FORMATS
        .into_iter()
        .filter(|format| {
            bsdtar
                || match *format {
                    ".zip" => crate::apps::which("zip"),
                    ".7z" => crate::apps::which("7z"),
                    _ => crate::apps::which("tar"),
                }
        })
        .collect()
}

/// Nom proposé pour l'archive de ces éléments.
pub fn suggested_name(sources: &[PathBuf]) -> String {
    match sources {
        [one] => {
            let name = one
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            // « photo.jpg » → « photo.zip » ; un dossier garde son nom.
            let base = if one.is_dir() {
                name.as_str()
            } else {
                Path::new(&name)
                    .file_stem()
                    .and_then(OsStr::to_str)
                    .unwrap_or(&name)
            };
            format!("{base}.zip")
        }
        _ => "Archive.zip".into(),
    }
}

/// Le dossier qui contient tous ces éléments (leur parent commun).
fn common_parent(sources: &[PathBuf]) -> io::Result<PathBuf> {
    let mut parent: Option<PathBuf> = None;
    for source in sources {
        let dir = source
            .parent()
            .ok_or_else(|| io::Error::other("Missing parent"))?;
        parent = Some(match parent {
            None => dir.to_owned(),
            Some(current) => {
                let mut common = PathBuf::new();
                for (a, b) in current.components().zip(dir.components()) {
                    if a != b {
                        break;
                    }
                    common.push(a);
                }
                common
            }
        });
    }
    parent.ok_or_else(|| io::Error::other("Nothing to compress"))
}

/// Compresse `sources` dans `archive` (format d'après son extension), sous
/// un nom libre du même dossier : « Archive (2).zip » si le nom est pris.
/// Rend le chemin posé.
pub fn compress(sources: &[PathBuf], archive: &Path, cancel: &AtomicBool) -> io::Result<PathBuf> {
    let name = archive
        .file_name()
        .and_then(OsStr::to_str)
        .ok_or_else(|| io::Error::other("Invalid archive name"))?;
    let format = format_of(name).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "Unknown archive format / Format d’archive inconnu",
        )
    })?;
    let destination = archive
        .parent()
        .ok_or_else(|| io::Error::other("Missing destination"))?;
    let parent = common_parent(sources)?;
    let relative: Vec<OsString> = sources
        .iter()
        .map(|s| {
            s.strip_prefix(&parent)
                .map(|r| r.as_os_str().to_owned())
                .map_err(|_| io::Error::other("Invalid source"))
        })
        .collect::<io::Result<_>>()?;
    let stage = tempfile::Builder::new()
        .prefix(".hyprfiles-archive-")
        .tempdir_in(destination)?;
    let staged = stage.path().join(format!("archive{format}"));
    let mut command = if crate::apps::which("bsdtar") {
        let mut c = Command::new("bsdtar");
        c.arg("-a").arg("-c").arg("-f").arg(&staged).arg("--");
        c
    } else {
        match format {
            ".zip" => {
                // zip lit les options partout : « ./ » protège un nom en « - ».
                let mut c = Command::new("zip");
                c.args(["-r", "-y", "-q"]).arg(&staged);
                command_names(&mut c, &relative);
                return finish(c, &parent, cancel, &staged, archive);
            }
            ".7z" => {
                let mut c = Command::new("7z");
                c.args(["a", "-bd", "-y", "--"]).arg(&staged);
                c
            }
            _ => {
                let mut c = Command::new("tar");
                c.arg("-a").arg("-c").arg("-f").arg(&staged).arg("--");
                c
            }
        }
    };
    command.args(&relative);
    finish(command, &parent, cancel, &staged, archive)
}

fn command_names(command: &mut Command, names: &[OsString]) {
    for name in names {
        let mut dotted = OsString::from("./");
        dotted.push(name);
        command.arg(dotted);
    }
}

fn finish(
    mut command: Command,
    parent: &Path,
    cancel: &AtomicBool,
    staged: &Path,
    archive: &Path,
) -> io::Result<PathBuf> {
    command.current_dir(parent);
    run(command, cancel)?;
    cancelled(cancel)?;
    place(staged, archive)
}

/// Pose `staged` sous le nom de `target`, ou le premier nom libre.
fn place(staged: &Path, target: &Path) -> io::Result<PathBuf> {
    let directory = target
        .parent()
        .ok_or_else(|| io::Error::other("Missing destination"))?;
    let name = target
        .file_name()
        .ok_or_else(|| io::Error::other("Invalid name"))?;
    for index in 0..10_000 {
        let candidate = directory.join(free_name(name, index));
        match crate::operations::move_noreplace(staged, &candidate) {
            Ok(()) => return Ok(candidate),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "No available name / Aucun nom disponible",
    ))
}

/// `name`, puis « name (2).tar.gz »… : le numéro passe avant l'extension
/// d'archive entière.
fn free_name(name: &OsStr, index: usize) -> OsString {
    if index == 0 {
        return name.to_owned();
    }
    let text = name.to_string_lossy();
    let (base, ext) = match stem(&text) {
        Some(base) => (base.to_owned(), text[base.len()..].to_owned()),
        None => {
            let path = Path::new(name);
            match (path.file_stem(), path.extension()) {
                (Some(s), Some(e)) => (
                    s.to_string_lossy().into_owned(),
                    format!(".{}", e.to_string_lossy()),
                ),
                _ => (text.into_owned(), String::new()),
            }
        }
    };
    format!("{base} ({}){ext}", index + 1).into()
}

/// Extrait `archive` dans son dossier : un seul élément à la racine de
/// l'archive y est posé tel quel, plusieurs vont dans un dossier au nom de
/// l'archive. Rend le chemin posé.
pub fn extract(archive: &Path, cancel: &AtomicBool) -> io::Result<PathBuf> {
    let directory = archive
        .parent()
        .ok_or_else(|| io::Error::other("Missing parent"))?;
    let name = archive
        .file_name()
        .and_then(OsStr::to_str)
        .ok_or_else(|| io::Error::other("Invalid archive name"))?;
    let base = stem(name).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "Unknown archive format / Format d’archive inconnu",
        )
    })?;
    let stage = tempfile::Builder::new()
        .prefix(".hyprfiles-extract-")
        .tempdir_in(directory)?;
    let out = stage.path().join("out");
    fs::create_dir(&out)?;
    let lower = name.to_lowercase();
    let command = if crate::apps::which("bsdtar") {
        let mut c = Command::new("bsdtar");
        c.arg("-x").arg("-f").arg(archive).arg("-C").arg(&out);
        c
    } else if lower.ends_with(".zip") {
        let mut c = Command::new("unzip");
        c.arg("-q").arg(archive).arg("-d").arg(&out);
        c
    } else if lower.ends_with(".7z") || lower.ends_with(".rar") {
        let mut c = Command::new("7z");
        let mut target = OsString::from("-o");
        target.push(&out);
        c.args(["x", "-bd", "-y"])
            .arg(target)
            .arg("--")
            .arg(archive);
        c
    } else {
        let mut c = Command::new("tar");
        c.arg("-x").arg("-f").arg(archive).arg("-C").arg(&out);
        c
    };
    run(command, cancel)?;
    cancelled(cancel)?;
    let entries: Vec<_> = fs::read_dir(&out)?.collect::<io::Result<_>>()?;
    match entries.as_slice() {
        [] => Err(io::Error::other("Empty archive / Archive vide")),
        [one] => place(&one.path(), &directory.join(one.file_name())),
        _ => place(&out, &directory.join(base)),
    }
}

/// Lance `command` jusqu'au bout, ou l'arrête à l'annulation ; une sortie
/// en échec rend ses premiers messages d'erreur.
fn run(mut command: Command, cancel: &AtomicBool) -> io::Result<()> {
    let log = tempfile::tempfile()?;
    let mut process = command
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(log.try_clone()?)
        .spawn()?;
    loop {
        if let Err(error) = cancelled(cancel) {
            let _ = process.kill();
            let _ = process.wait();
            return Err(error);
        }
        match process.try_wait()? {
            Some(status) if status.success() => return Ok(()),
            Some(status) => {
                let mut log = log;
                log.seek(SeekFrom::Start(0))?;
                let mut bytes = Vec::new();
                log.take(2048).read_to_end(&mut bytes)?;
                let message = String::from_utf8_lossy(&bytes);
                let kind = if message.contains("Permission denied") {
                    io::ErrorKind::PermissionDenied
                } else {
                    io::ErrorKind::Other
                };
                return Err(io::Error::new(
                    kind,
                    format!("{status} · {}", message.trim()),
                ));
            }
            None => thread::sleep(Duration::from_millis(40)),
        }
    }
}
