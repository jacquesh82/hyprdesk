//! Archives (MLG-564) : « Compresser… » et « Extraire ici » du menu
//! contextuel ; plugin Compression, chiffrement et mot de passe (MLG-586).
//!
//! Le chiffrement passe par 7-Zip : zip en AES-256, 7z en AES-256 avec les
//! noms chiffrés. Le mot de passe va sur l'entrée standard de `7z`, jamais
//! sur sa ligne de commande (lisible de tout le poste dans `ps`). Une
//! archive zip, 7z ou rar s'extrait par 7-Zip quand il est là : il sait
//! dire qu'il faut un mot de passe, ou que celui donné est faux.
//!
//! `bsdtar` (libarchive, présent avec pacman) fait tout : le format d'une
//! archive créée suit son extension (`-a`). Sans lui, `tar`, `zip`/`unzip`
//! et `7z` prennent le relais selon le format. L'archive est écrite à part
//! puis posée sous un nom libre : rien n'est écrasé, une annulation ne
//! laisse rien derrière elle.

use crate::fs::{Signal, cancelled};
use std::{
    ffi::{OsStr, OsString},
    fs,
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, ExitStatus, Stdio},
    thread,
    time::Duration,
};

/// Formats proposés à la compression, dans l'ordre des boutons.
pub const FORMATS: [&str; 7] = [
    ".zip", ".7z", ".tar.gz", ".tar.xz", ".tar.zst", ".tar.bz2", ".tar",
];

/// Les formats qui se chiffrent (par 7-Zip).
pub fn encryptable(format: &str) -> bool {
    matches!(format, ".zip" | ".7z")
}

/// 7-Zip, qui chiffre et déchiffre : `7z` (paquet 7zip), sinon `7za`.
pub fn seven_zip() -> Option<&'static str> {
    ["7z", "7za", "7zz"]
        .into_iter()
        .find(|tool| crate::apps::which(tool))
}

/// Une archive qui demande un mot de passe : aucun n'a été donné
/// (`wrong` faux), ou celui donné ne l'ouvre pas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Locked {
    pub wrong: bool,
}

impl std::fmt::Display for Locked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.wrong {
            "Wrong password / Mot de passe incorrect"
        } else {
            "Password required / Mot de passe requis"
        })
    }
}

impl std::error::Error for Locked {}

/// L'archive verrouillée que décrit `error`, s'il en vient une.
pub fn locked(error: &io::Error) -> Option<Locked> {
    error.get_ref()?.downcast_ref::<Locked>().copied()
}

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
    let seven = seven_zip().is_some();
    FORMATS
        .into_iter()
        .filter(|format| {
            bsdtar
                || match *format {
                    ".zip" => crate::apps::which("zip") || seven,
                    ".7z" => seven,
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
pub fn compress(
    sources: &[PathBuf],
    archive: &Path,
    password: Option<&str>,
    cancel: &Signal,
) -> io::Result<PathBuf> {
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
    // Chiffrée : 7-Zip seul, le mot de passe sur son entrée standard (il le
    // demande une fois quand ce n'est pas un terminal).
    if let Some(password) = password.filter(|p| !p.is_empty()) {
        if !encryptable(format) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Only .zip and .7z can be encrypted / Seuls .zip et .7z se chiffrent",
            ));
        }
        let tool = seven_zip().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "Encryption requires 7-Zip (7zip) / Le chiffrement demande 7-Zip (7zip)",
            )
        })?;
        let mut c = Command::new(tool);
        c.args(["a", "-bd", "-y", "-p"]);
        if format == ".zip" {
            c.args(["-tzip", "-mem=AES256"]);
        } else {
            c.args(["-t7z", "-mhe=on"]);
        }
        c.arg(&staged).arg("--").args(&relative);
        c.current_dir(&parent);
        run_with(c, cancel, Some(password))?;
        cancelled(cancel)?;
        return place(&staged, archive);
    }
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
                let mut c = Command::new(seven_zip().unwrap_or("7z"));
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
    cancel: &Signal,
    staged: &Path,
    archive: &Path,
) -> io::Result<PathBuf> {
    command.current_dir(parent);
    run(command, cancel)?;
    cancelled(cancel)?;
    place(staged, archive)
}

/// Pose `staged` sous le nom de `target`, ou le premier nom libre.
pub(crate) fn place(staged: &Path, target: &Path) -> io::Result<PathBuf> {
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
pub fn extract(archive: &Path, password: Option<&str>, cancel: &Signal) -> io::Result<PathBuf> {
    let directory = archive
        .parent()
        .ok_or_else(|| io::Error::other("Missing parent"))?;
    extract_to(archive, directory, password, cancel)
}

/// Comme [`extract`], dans `directory` (vue d'archive, MLG-592).
pub fn extract_to(
    archive: &Path,
    directory: &Path,
    password: Option<&str>,
    cancel: &Signal,
) -> io::Result<PathBuf> {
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
    let lockable = [".zip", ".7z", ".rar"]
        .iter()
        .any(|ext| lower.ends_with(ext));
    // zip, 7z, rar : 7-Zip d'abord, qui reconnaît une archive chiffrée. Le
    // mot de passe (ou rien) sur son entrée standard : sans lui, 7z le
    // demande, lit la fin de l'entrée et s'arrête.
    if lockable && let Some(tool) = seven_zip() {
        let mut c = Command::new(tool);
        let mut target = OsString::from("-o");
        target.push(&out);
        c.args(["x", "-bd", "-y"])
            .arg(target)
            .arg("--")
            .arg(archive);
        if let Err(error) = run_with(c, cancel, Some(password.unwrap_or(""))) {
            return Err(lock_of(error, password));
        }
        cancelled(cancel)?;
        return settle(&out, directory, base);
    }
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
    if let Err(error) = run(command, cancel) {
        // Sans 7-Zip, bsdtar ou unzip ne savent rien d'un mot de passe.
        let text = error.to_string().to_lowercase();
        if lockable && (text.contains("encrypt") || text.contains("passphrase")) {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "Encrypted archive: install 7-Zip (7zip) / Archive chiffrée : installez 7-Zip (7zip)",
            ));
        }
        return Err(error);
    }
    cancelled(cancel)?;
    settle(&out, directory, base)
}

/// L'échec d'un 7-Zip : « Wrong password », « Cannot open encrypted
/// archive », ou la question restée sans réponse (« Enter password »,
/// « Break signaled ») disent l'archive verrouillée.
pub(crate) fn lock_of(error: io::Error, password: Option<&str>) -> io::Error {
    let text = error.to_string();
    let lock = [
        "Wrong password",
        "open encrypted",
        "Enter password",
        "Break signaled",
    ]
    .iter()
    .any(|sign| text.contains(sign));
    if lock {
        io::Error::other(Locked {
            wrong: password.is_some_and(|p| !p.is_empty()),
        })
    } else {
        error
    }
}

/// Pose ce qui est sorti de l'archive : un seul élément tel quel, plusieurs
/// dans un dossier au nom de l'archive.
fn settle(out: &Path, directory: &Path, base: &str) -> io::Result<PathBuf> {
    let entries: Vec<_> = fs::read_dir(out)?.collect::<io::Result<_>>()?;
    match entries.as_slice() {
        [] => Err(io::Error::other("Empty archive / Archive vide")),
        [one] => place(&one.path(), &directory.join(one.file_name())),
        _ => place(out, &directory.join(base)),
    }
}

/// Le message d'un outil en échec : ses lignes d'erreur (7-Zip en écrit
/// au milieu de son compte rendu), sinon ses dernières lignes.
fn summary(log: &str) -> String {
    let lines: Vec<&str> = log
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let errors: Vec<&str> = lines
        .iter()
        .copied()
        .filter(|l| {
            let lower = l.to_lowercase();
            lower.contains("error")
                || lower.contains("password")
                || lower.contains("cannot")
                || lower.contains("break signaled")
                || lower.contains("denied")
                || lower.contains("encrypt")
                || lower.contains("passphrase")
        })
        .take(6)
        .collect();
    if errors.is_empty() {
        lines[lines.len().saturating_sub(3)..].join(" · ")
    } else {
        errors.join(" · ")
    }
}

/// Un outil lancé pour une opération : suspendu, repris et arrêté avec elle.
pub(crate) struct Tool {
    process: Child,
    held: bool,
}

impl Tool {
    pub(crate) fn spawn(command: &mut Command) -> io::Result<Self> {
        Ok(Self {
            process: command.spawn()?,
            held: false,
        })
    }

    fn stdin(&mut self) -> Option<ChildStdin> {
        self.process.stdin.take()
    }

    /// Suit la pause et l'arrêt ; rend l'état de sortie une fois fini.
    pub(crate) fn poll(&mut self, signal: &Signal) -> io::Result<Option<ExitStatus>> {
        use rustix::process::{Pid, Signal as Order, kill_process};
        cancelled(signal)?;
        let status = self.process.try_wait()?;
        if status.is_none() && signal.paused() != self.held {
            self.held = !self.held;
            let order = if self.held { Order::STOP } else { Order::CONT };
            kill_process(Pid::from_child(&self.process), order)?;
        }
        Ok(status)
    }
}

/// Arrêt, erreur : l'outil ne survit pas à l'opération, même suspendu.
impl Drop for Tool {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

/// Lance `command` jusqu'au bout, ou l'arrête à l'annulation ; une sortie
/// en échec rend ses premiers messages d'erreur.
pub(crate) fn run(command: Command, cancel: &Signal) -> io::Result<()> {
    run_with(command, cancel, None)
}

/// [`run_with`], en gardant la sortie standard de l'outil (une liste).
pub(crate) fn capture(
    mut command: Command,
    cancel: &Signal,
    input: Option<&str>,
) -> io::Result<String> {
    let mut out = tempfile::tempfile()?;
    command.stdout(Stdio::from(out.try_clone()?));
    execute(command, cancel, input, true)?;
    out.seek(SeekFrom::Start(0))?;
    let mut bytes = Vec::new();
    out.read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// [`run`], avec `input` (un mot de passe) écrit sur l'entrée standard puis
/// fermée ; les deux sorties vont au journal (7-Zip écrit ses erreurs sur
/// l'une ou l'autre).
pub(crate) fn run_with(
    mut command: Command,
    cancel: &Signal,
    input: Option<&str>,
) -> io::Result<()> {
    command.stdout(Stdio::null());
    execute(command, cancel, input, false)
}

/// Lance `command` ; `kept` : sa sortie standard est déjà dirigée (sinon,
/// avec une entrée, elle va au journal : 7-Zip y écrit ses erreurs).
fn execute(
    mut command: Command,
    cancel: &Signal,
    input: Option<&str>,
    kept: bool,
) -> io::Result<()> {
    let log = tempfile::tempfile()?;
    command
        .env("LC_ALL", "C")
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stderr(log.try_clone()?);
    if input.is_some() && !kept {
        command.stdout(Stdio::from(log.try_clone()?));
    }
    let mut process = Tool::spawn(&mut command)?;
    if let Some(input) = input
        && let Some(mut stdin) = process.stdin()
    {
        use std::io::Write;
        let mut line = zeroize::Zeroizing::new(input.to_owned());
        line.push('\n');
        // Un outil qui n'attend rien ferme son entrée : sans importance.
        let _ = stdin.write_all(line.as_bytes());
    }
    loop {
        match process.poll(cancel)? {
            Some(status) if status.success() => return Ok(()),
            Some(status) => {
                // La fin du journal : 7-Zip y écrit ses erreurs, après la
                // liste de ce qu'il a traité.
                let mut log = log;
                let length = log.seek(SeekFrom::End(0))?;
                log.seek(SeekFrom::Start(length.saturating_sub(8192)))?;
                let mut bytes = Vec::new();
                log.read_to_end(&mut bytes)?;
                let message = summary(&String::from_utf8_lossy(&bytes));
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
