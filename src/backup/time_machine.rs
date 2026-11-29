//! Parcours et restauration d'une sélection de l'explorateur.

use super::{Options, Snapshot, failure, parse_ls, ready, restic, restore, snapshots};
use serde::Serialize;
use std::{
    collections::HashSet,
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    process::Stdio,
};

#[derive(Serialize)]
pub struct Version {
    id: String,
    short_id: String,
    date: String,
}

#[derive(Serialize)]
pub struct RestoreResult {
    source: PathBuf,
    destination: Option<PathBuf>,
    error: Option<String>,
}

pub fn validate_paths(paths: &[PathBuf]) -> Result<(), String> {
    if paths.is_empty() {
        return Err(crate::i18n::tr("Sélection vide").into());
    }
    if paths.iter().any(|path| path.to_str().is_none()) {
        return Err(crate::i18n::tr("La restauration par date requiert des chemins UTF-8").into());
    }
    Ok(())
}

fn overlaps(snapshot: &Snapshot, paths: &[PathBuf]) -> bool {
    snapshot.paths.is_empty()
        || snapshot.paths.iter().any(|source| {
            let source = Path::new(source);
            !source.is_absolute()
                || paths
                    .iter()
                    .any(|path| path.starts_with(source) || source.starts_with(path))
        })
}

pub fn history(o: &Options, paths: &[PathBuf]) -> Result<Vec<Version>, String> {
    validate_paths(paths)?;
    Ok(snapshots(o)?
        .into_iter()
        .rev()
        .filter(|snapshot| overlaps(snapshot, paths))
        .map(|snapshot| Version {
            id: snapshot.id,
            short_id: snapshot.short_id,
            date: snapshot
                .time
                .with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M:%S")
                .to_string(),
        })
        .collect())
}

fn validate_id(id: &str) -> Result<(), String> {
    if id.len() != 64 || !id.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(crate::i18n::tr("Identifiant d’instantané invalide").into());
    }
    Ok(())
}

pub fn available(o: &Options, id: &str, paths: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    validate_id(id)?;
    validate_paths(paths)?;
    let dest = ready(o)?;
    // An exact path filter avoids walking the descendants of a selected directory.
    let mut child = restic(
        &dest.repository(),
        &["ls".into(), "--json".into(), id.into()],
    )
    .args(paths)
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .spawn()
    .map_err(|error| error.to_string())?;
    let stdout = child.stdout.take().expect("piped stdout");
    let stderr = child.stderr.take().expect("piped stderr");
    let stderr = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = stderr.take(65_536).read_to_end(&mut bytes);
        bytes
    });
    let wanted: HashSet<_> = paths.iter().collect();
    let mut found = HashSet::new();
    let mut read_error = None;
    for line in BufReader::new(stdout).lines() {
        match line {
            Ok(line) => {
                for node in parse_ls(&line) {
                    if wanted.contains(&node.path) {
                        found.insert(node.path);
                    }
                }
            }
            Err(error) => {
                read_error = Some(error.to_string());
                let _ = child.kill();
                break;
            }
        }
    }
    let status = child.wait().map_err(|error| error.to_string())?;
    let stderr = stderr.join().unwrap_or_default();
    if let Some(error) = read_error {
        return Err(error);
    }
    if !status.success() {
        return Err(failure(&std::process::Output {
            status,
            stdout: Vec::new(),
            stderr,
        }));
    }
    Ok(paths
        .iter()
        .filter(|path| found.contains(*path))
        .cloned()
        .collect())
}

pub fn restore_selected(
    o: &Options,
    id: &str,
    paths: Vec<PathBuf>,
) -> Result<Vec<RestoreResult>, String> {
    validate_id(id)?;
    validate_paths(&paths)?;
    let snapshot = snapshots(o)?
        .into_iter()
        .find(|snapshot| snapshot.id == id)
        .ok_or_else(|| crate::tr!("instantané introuvable : {id}", id = id))?;
    Ok(paths
        .into_iter()
        .map(|source| {
            let (destination, error) = match restore(o, &snapshot, &source) {
                Ok(destination) => (Some(destination), None),
                Err(error) => (None, Some(error)),
            };
            RestoreResult {
                source,
                destination,
                error,
            }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_keeps_snapshot_sources_inside_or_around_the_selection() {
        let snapshot = super::super::parse_snapshots(
            r#"[{"time":"2025-01-01T10:00:00Z","paths":["/home/me/Docs"]}]"#,
        )
        .pop()
        .unwrap();
        assert!(overlaps(&snapshot, &[PathBuf::from("/home/me")]));
        assert!(overlaps(&snapshot, &[PathBuf::from("/home/me/Docs/a")]));
        assert!(!overlaps(&snapshot, &[PathBuf::from("/home/me/Docs-old")]));
    }
}
