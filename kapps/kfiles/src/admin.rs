//! Reprise en administrateur d'une opération refusée.
//!
//! Quand une opération s'arrête sur un refus d'accès, HyprFiles demande le
//! mot de passe et la reprend par `sudo` : `sudo -S -k -- <hyprfiles>
//! as-root …` relance ce même exécutable en root, qui joue la partie restante
//! de l'opération avec le moteur habituel (`operations::execute`) et rend son
//! bilan en JSON sur la sortie standard. Le mot de passe passe par l'entrée
//! standard de sudo, jamais par les arguments, et s'efface de la mémoire.
//!
//! La corbeille d'un fichier système n'est pas celle de l'utilisateur : un
//! élément que la corbeille refuse est proposé à la suppression définitive,
//! et le dialogue le dit.

use crate::{
    backend::Password,
    fs::Cancel,
    operations::{self, Collision, Operation, Outcome, Phase, Progress},
};
use std::{
    ffi::OsString,
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::PathBuf,
};
use tokio::process::Command;
use zeroize::Zeroizing;

/// Sous-commande du processus root.
pub const COMMAND: &str = "as-root";

/// La part d'une opération qui reste à faire en administrateur.
#[derive(Debug, Clone)]
pub enum Privileged {
    Create {
        parent: PathBuf,
        name: String,
        directory: bool,
    },
    Rename {
        source: PathBuf,
        name: String,
    },
    Transfer {
        sources: Vec<PathBuf>,
        destination: PathBuf,
        cut: bool,
        collision: Collision,
    },
    Erase(Vec<PathBuf>),
    Link {
        source: PathBuf,
        destination: PathBuf,
        symbolic: bool,
    },
}

/// Reprise proposée : l'opération, et si elle remplace une mise à la
/// corbeille par une suppression définitive.
#[derive(Debug, Clone)]
pub struct Retry {
    pub operation: Privileged,
    pub from_trash: bool,
}

#[derive(Debug, Clone)]
pub enum Failure {
    /// Mot de passe refusé par sudo : le redemander.
    Password,
    Other(String),
}

impl Retry {
    /// Ce qui reste à faire après un refus d'accès. Les opérations s'arrêtent
    /// au premier échec, dans l'ordre : le reste commence après les éléments
    /// faits ou passés.
    pub fn after(operation: &Operation, outcome: &Outcome) -> Option<Self> {
        if !outcome.denied || outcome.cancelled {
            return None;
        }
        let done = outcome.completed + outcome.skipped;
        let rest = |paths: &[PathBuf]| {
            paths
                .get(done..)
                .filter(|p| !p.is_empty())
                .map(<[_]>::to_vec)
        };
        let (operation, from_trash) = match operation {
            Operation::Create {
                parent,
                name,
                directory,
            } => (
                Privileged::Create {
                    parent: parent.clone(),
                    name: name.clone(),
                    directory: *directory,
                },
                false,
            ),
            Operation::Rename { source, name } => (
                Privileged::Rename {
                    source: source.clone(),
                    name: name.clone(),
                },
                false,
            ),
            Operation::Transfer {
                sources,
                destination,
                cut,
                collision,
            } => (
                Privileged::Transfer {
                    sources: rest(sources)?,
                    destination: destination.clone(),
                    cut: *cut,
                    collision: *collision,
                },
                false,
            ),
            Operation::Trash(paths) => (Privileged::Erase(rest(paths)?), true),
            Operation::Erase(paths) => (Privileged::Erase(rest(paths)?), false),
            Operation::Link {
                source,
                destination,
                symbolic,
            } => (
                Privileged::Link {
                    source: source.clone(),
                    destination: destination.clone(),
                    symbolic: *symbolic,
                },
                false,
            ),
            _ => return None,
        };
        Some(Self {
            operation,
            from_trash,
        })
    }
}

impl Privileged {
    /// L'élément concerné (le premier s'il y en a plusieurs), pour le dialogue.
    pub fn subject(&self) -> PathBuf {
        match self {
            Self::Create { parent, name, .. } => parent.join(name),
            Self::Rename { source, .. } | Self::Link { source, .. } => source.clone(),
            Self::Transfer { sources, .. } | Self::Erase(sources) => {
                sources.first().cloned().unwrap_or_default()
            }
        }
    }

    /// L'opération telle que la liste des opérations la montre.
    pub fn operation(&self) -> Operation {
        match self.clone() {
            Self::Create {
                parent,
                name,
                directory,
            } => Operation::Create {
                parent,
                name,
                directory,
            },
            Self::Rename { source, name } => Operation::Rename { source, name },
            Self::Transfer {
                sources,
                destination,
                cut,
                collision,
            } => Operation::Transfer {
                sources,
                destination,
                cut,
                collision,
            },
            Self::Erase(paths) => Operation::Erase(paths),
            Self::Link {
                source,
                destination,
                symbolic,
            } => Operation::Link {
                source,
                destination,
                symbolic,
            },
        }
    }

    pub fn len(&self) -> usize {
        match self {
            Self::Transfer { sources, .. } | Self::Erase(sources) => sources.len(),
            _ => 1,
        }
    }

    /// Arguments de la sous-commande root.
    fn args(&self) -> Vec<OsString> {
        let mut args: Vec<OsString> = vec![COMMAND.into()];
        match self {
            Self::Create {
                parent,
                name,
                directory,
            } => {
                args.push("create".into());
                args.push(if *directory { "dir" } else { "file" }.into());
                args.push(parent.clone().into());
                args.push(name.into());
            }
            Self::Rename { source, name } => {
                args.extend(["rename".into(), source.clone().into(), name.into()]);
            }
            Self::Transfer {
                sources,
                destination,
                cut,
                collision,
            } => {
                args.push("transfer".into());
                args.push(if *cut { "move" } else { "copy" }.into());
                args.push(
                    match collision {
                        Collision::Stop => "stop",
                        Collision::Skip => "skip",
                        Collision::KeepBoth => "keep",
                    }
                    .into(),
                );
                args.push(destination.clone().into());
                args.extend(sources.iter().cloned().map(Into::into));
            }
            Self::Erase(paths) => {
                args.push("erase".into());
                args.extend(paths.iter().cloned().map(Into::into));
            }
            Self::Link {
                source,
                destination,
                symbolic,
            } => {
                args.push("link".into());
                args.push(if *symbolic { "symbolic" } else { "hard" }.into());
                args.push(source.clone().into());
                args.push(destination.clone().into());
            }
        }
        args
    }
}

/// Lit les arguments de la sous-commande (sans `as-root`).
fn parse(mut args: Vec<OsString>) -> Result<Operation, String> {
    let absolute = |arg: OsString| {
        let path = PathBuf::from(arg);
        if path.is_absolute() {
            Ok(path)
        } else {
            Err(format!("Not an absolute path: {}", path.display()))
        }
    };
    let text = |arg: OsString| arg.into_string().map_err(|_| "Invalid name".to_owned());
    if args.is_empty() {
        return Err("Missing operation".into());
    }
    let verb = args.remove(0);
    let mut args = args.into_iter();
    let mut next = || args.next().ok_or_else(|| "Missing argument".to_owned());
    let operation = match verb.as_bytes() {
        b"create" => {
            let directory = next()? == "dir";
            Operation::Create {
                parent: absolute(next()?)?,
                name: text(next()?)?,
                directory,
            }
        }
        b"rename" => Operation::Rename {
            source: absolute(next()?)?,
            name: text(next()?)?,
        },
        b"transfer" => {
            let cut = next()? == "move";
            let collision = match next()?.as_bytes() {
                b"skip" => Collision::Skip,
                b"keep" => Collision::KeepBoth,
                _ => Collision::Stop,
            };
            let destination = absolute(next()?)?;
            let sources = args.map(absolute).collect::<Result<Vec<_>, _>>()?;
            Operation::Transfer {
                sources,
                destination,
                cut,
                collision,
            }
        }
        b"erase" => Operation::Erase(args.map(absolute).collect::<Result<Vec<_>, _>>()?),
        b"link" => {
            let symbolic = next()? == "symbolic";
            Operation::Link {
                source: absolute(next()?)?,
                destination: absolute(next()?)?,
                symbolic,
            }
        }
        _ => return Err("Unknown operation".into()),
    };
    if operation.len() == 0 {
        return Err("Nothing to do".into());
    }
    Ok(operation)
}

/// Ordres du parent sur l'entrée standard du processus root : les
/// caractères de commande d'un terminal, absents d'un mot de passe (celui
/// que sudo n'aurait pas demandé reste dans le tube).
const PAUSE: u8 = 0x13;
const RESUME: u8 = 0x11;

/// Suit les ordres du parent jusqu'à la fin de l'entrée, qui annule.
fn obey(mut input: impl std::io::Read, signal: &Cancel) {
    let mut orders = [0; 256];
    while let Ok(count @ 1..) = input.read(&mut orders) {
        for order in &orders[..count] {
            match *order {
                PAUSE => signal.pause(true),
                RESUME => signal.pause(false),
                _ => {}
            }
        }
    }
    signal.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Le processus root : joue l'opération, écrit son avancement ligne à ligne
/// (`{"progress":[éléments,copiés,à copier,comparés,à comparer,étape]}`)
/// puis son bilan en JSON. Une première ligne d'avancement part aussitôt :
/// elle dit au parent que sudo a accepté le mot de passe. L'entrée standard
/// porte la pause et la reprise ; fermée par le parent, elle annule.
pub fn main(args: Vec<OsString>) -> std::process::ExitCode {
    use std::io::Write;
    use std::time::{Duration, Instant};
    let operation = match parse(args) {
        Ok(operation) => operation,
        Err(error) => {
            eprintln!("hyprfiles {COMMAND}: {error}");
            return std::process::ExitCode::from(2);
        }
    };
    let cancel = Cancel::default();
    // Seul un tube fermé vaut annulation : une entrée vide (/dev/null)
    // finirait aussitôt et annulerait tout.
    let piped = rustix::fs::fstat(std::io::stdin())
        .is_ok_and(|stat| rustix::fs::FileType::from_raw_mode(stat.st_mode).is_fifo());
    if piped {
        let cancel = cancel.clone();
        std::thread::spawn(move || obey(std::io::stdin().lock(), &cancel));
    }
    let mut out = std::io::stdout().lock();
    let mut line = |progress: Progress| {
        let _ = writeln!(
            out,
            "{}",
            serde_json::json!({
                "progress": [
                    progress.items,
                    progress.bytes,
                    progress.total_bytes,
                    progress.checked,
                    progress.total_checked,
                    progress.phase.code(),
                ]
            })
        );
        let _ = out.flush();
    };
    line(Progress::default());
    let mut last = Instant::now();
    let mut sent = (0, Phase::default());
    let outcome = operations::execute(operation, &cancel, |progress| {
        let step = (progress.items, progress.phase);
        if step != sent || last.elapsed() >= Duration::from_millis(200) {
            sent = step;
            last = Instant::now();
            line(progress);
        }
    });
    let bytes = |path: &PathBuf| path.as_os_str().as_bytes().to_vec();
    let report = serde_json::json!({
        "completed": outcome.completed,
        "skipped": outcome.skipped,
        "cancelled": outcome.cancelled,
        "errors": outcome.errors,
        "relocations": outcome
            .relocations
            .iter()
            .map(|(from, to)| (bytes(from), bytes(to)))
            .collect::<Vec<_>>(),
    });
    println!("{report}");
    std::process::ExitCode::SUCCESS
}

#[derive(serde::Deserialize)]
struct Report {
    completed: usize,
    skipped: usize,
    #[serde(default)]
    cancelled: bool,
    errors: Vec<String>,
    relocations: Vec<(Vec<u8>, Vec<u8>)>,
}

#[derive(serde::Deserialize)]
struct Line {
    progress: (usize, u64, u64, u64, u64, u8),
}

/// Ce que rapporte une reprise en administrateur.
#[derive(Debug, Clone)]
pub enum Event {
    /// Avancement ; le premier dit que sudo a accepté le mot de passe.
    Progress(Progress),
    Done(Result<Outcome, Failure>),
}

/// Lance la reprise par sudo, le mot de passe sur l'entrée standard, et
/// rapporte son avancement. `cancel` levé ferme l'entrée du processus root,
/// qui s'arrête proprement ; une pause lui est écrite (l'utilisateur ne peut pas lui envoyer de signal).
pub fn run(
    operation: Privileged,
    password: Password,
    cancel: Cancel,
) -> impl iced::futures::Stream<Item = Event> {
    iced::stream::channel(16, async move |mut output| {
        use iced::futures::SinkExt;
        let mut sender = output.clone();
        let mut progress = move |event| {
            let _ = sender.try_send(event);
        };
        let result = drive(operation, password, cancel, &mut progress).await;
        let _ = output.send(Event::Done(result)).await;
    })
}

async fn drive(
    operation: Privileged,
    password: Password,
    cancel: Cancel,
    progress: &mut impl FnMut(Event),
) -> Result<Outcome, Failure> {
    use std::process::Stdio;
    use std::sync::atomic::Ordering;
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    let other = |error: std::io::Error| Failure::Other(format!("sudo · {error}"));
    let executable = std::env::current_exe().map_err(other)?;
    // -S : mot de passe lu sur l'entrée standard ; -k : jamais d'accès
    // mémorisé, le mot de passe saisi est vérifié ; invite vide.
    let mut process = Command::new("sudo")
        .env("LC_ALL", "C")
        .args(["-S", "-k", "-p", "", "--"])
        .arg(executable)
        .args(operation.args())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(other)?;
    let mut stdin = process.stdin.take();
    if let Some(writer) = &mut stdin {
        let mut input = Zeroizing::new(password.get().as_bytes().to_vec());
        input.push(b'\n');
        writer.write_all(&input).await.map_err(other)?;
        writer.flush().await.map_err(other)?;
    }
    drop(password);
    let stdout = process
        .stdout
        .take()
        .ok_or(Failure::Other("stdout".into()))?;
    let mut stderr = process
        .stderr
        .take()
        .ok_or(Failure::Other("stderr".into()))?;
    let errors = tokio::spawn(async move {
        let mut bytes = Vec::new();
        let _ = (&mut stderr).take(8192).read_to_end(&mut bytes).await;
        bytes
    });
    let mut lines = BufReader::new(stdout).lines();
    let mut report = None;
    let mut held = false;
    let mut tick = tokio::time::interval(std::time::Duration::from_millis(200));
    loop {
        tokio::select! {
            line = lines.next_line() => match line {
                Ok(Some(line)) => {
                    if let Ok(Line {
                        progress: (items, bytes, total_bytes, checked, total_checked, phase),
                    }) = serde_json::from_str::<Line>(&line)
                    {
                        progress(Event::Progress(Progress {
                            items,
                            bytes,
                            total_bytes,
                            checked,
                            total_checked,
                            phase: Phase::of(phase),
                        }));
                    } else if let Ok(value) = serde_json::from_str::<Report>(&line) {
                        report = Some(value);
                    }
                }
                Ok(None) | Err(_) => break,
            },
            _ = tick.tick() => {
                if cancel.load(Ordering::Relaxed) {
                    // Entrée fermée : le processus root lève son annulation.
                    stdin.take();
                } else if cancel.paused() != held
                    && let Some(writer) = &mut stdin
                {
                    held = !held;
                    let _ = writer.write_all(&[if held { PAUSE } else { RESUME }]).await;
                    let _ = writer.flush().await;
                }
            }
        }
    }
    let _ = process.wait().await;
    let stderr = errors.await.unwrap_or_default();
    if let Some(report) = report {
        return Ok(Outcome {
            completed: report.completed,
            skipped: report.skipped,
            cancelled: report.cancelled,
            errors: report.errors,
            relocations: report
                .relocations
                .into_iter()
                .map(|(from, to)| {
                    (
                        OsString::from_vec(from).into(),
                        OsString::from_vec(to).into(),
                    )
                })
                .collect(),
            ..Outcome::default()
        });
    }
    let message = String::from_utf8_lossy(&stderr);
    if message.contains("incorrect password")
        || message.contains("Sorry, try again")
        || message.contains("no password was provided")
        || message.contains("Authentication failure")
    {
        return Err(Failure::Password);
    }
    Err(Failure::Other(
        message
            .lines()
            .map(str::trim)
            .rfind(|line| !line.is_empty())
            .map_or_else(|| "sudo".to_owned(), str::to_owned),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_round_trip() {
        let operation = Privileged::Transfer {
            sources: vec!["/etc/a b".into(), "/etc/c".into()],
            destination: "/opt".into(),
            cut: true,
            collision: Collision::KeepBoth,
        };
        let mut args = operation.args();
        assert_eq!(args.remove(0), COMMAND);
        match parse(args).unwrap() {
            Operation::Transfer {
                sources,
                destination,
                cut,
                collision,
            } => {
                assert_eq!(sources, vec![PathBuf::from("/etc/a b"), "/etc/c".into()]);
                assert_eq!(destination, PathBuf::from("/opt"));
                assert!(cut);
                assert_eq!(collision, Collision::KeepBoth);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn orders_reach_the_root_process() {
        use std::io::Write;
        use std::sync::atomic::Ordering;
        let (input, mut parent) = std::io::pipe().unwrap();
        let signal = Cancel::default();
        let child = {
            let signal = signal.clone();
            std::thread::spawn(move || obey(input, &signal))
        };
        let wait = |done: &dyn Fn() -> bool| {
            let start = std::time::Instant::now();
            while !done() {
                assert!(start.elapsed().as_secs() < 5);
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        };
        parent.write_all(b"mot de passe\n").unwrap();
        parent.write_all(&[PAUSE]).unwrap();
        wait(&|| signal.paused());
        parent.write_all(&[RESUME]).unwrap();
        wait(&|| !signal.paused());
        assert!(!signal.load(Ordering::Relaxed));
        drop(parent);
        child.join().unwrap();
        assert!(signal.load(Ordering::Relaxed));
    }

    #[test]
    fn relative_paths_are_refused() {
        assert!(parse(vec!["erase".into(), "etc/passwd".into()]).is_err());
        assert!(parse(vec!["erase".into()]).is_err());
    }

    #[test]
    fn refused_access_is_flagged() {
        use std::os::unix::fs::PermissionsExt;
        if rustix::process::geteuid().is_root() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let locked = dir.path().join("locked");
        std::fs::create_dir(&locked).unwrap();
        let file = locked.join("file");
        std::fs::write(&file, b"x").unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o555)).unwrap();
        let operation = Operation::Erase(vec![file.clone()]);
        let outcome = operations::execute(operation.clone(), &Cancel::default(), |_| {});
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(outcome.denied, "{:?}", outcome.errors);
        let retry = Retry::after(&operation, &outcome).unwrap();
        assert!(!retry.from_trash);
        assert!(matches!(retry.operation, Privileged::Erase(paths) if paths == vec![file]));
    }

    #[test]
    fn retry_keeps_what_is_left() {
        let operation = Operation::Trash(vec!["/a".into(), "/b".into(), "/c".into()]);
        let outcome = Outcome {
            completed: 1,
            denied: true,
            ..Outcome::default()
        };
        let retry = Retry::after(&operation, &outcome).unwrap();
        assert!(retry.from_trash);
        match retry.operation {
            Privileged::Erase(paths) => assert_eq!(paths, vec![PathBuf::from("/b"), "/c".into()]),
            other => panic!("{other:?}"),
        }
        let refused = Outcome::default();
        assert!(Retry::after(&operation, &refused).is_none());
    }
}
