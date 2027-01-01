use crate::{
    backend,
    model::{decode_path, encode_path},
};
use serde::{Deserialize, de::DeserializeOwned};
use std::path::PathBuf;
use tokio::process::Command;

const LIMIT: usize = 1024 * 1024;

pub enum Request {
    List,
    Add(Vec<PathBuf>),
    Remove(PathBuf),
}

pub fn available() -> bool {
    std::env::var_os("PATH").is_some_and(|path| {
        std::env::split_paths(&path).any(|directory| directory.join("hyprdesk").is_file())
    })
}

pub async fn selections(request: Request) -> Result<Vec<PathBuf>, String> {
    let (operation, paths) = match request {
        Request::List => ("list", Vec::new()),
        Request::Add(paths) => ("add", paths),
        Request::Remove(path) => ("remove", vec![path]),
    };
    let mut command = Command::new("hyprdesk");
    command.args(["backup", "selections", operation]);
    let output = if paths.is_empty() {
        backend::run(command, 12, LIMIT, None).await?
    } else {
        backend::run_with_input(command, Some(12), LIMIT, &selection_input(&paths)?).await?
    };
    let bytes = backend::checked(output)?;
    let paths: Vec<Vec<u8>> = serde_json::from_slice(&bytes).map_err(|error| error.to_string())?;
    Ok(paths.into_iter().map(decode_path).collect())
}

#[derive(Clone, Debug, Deserialize)]
pub struct Version {
    pub id: String,
    pub short_id: String,
    pub date: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct RestoreResult {
    pub source: PathBuf,
    pub destination: Option<PathBuf>,
    pub error: Option<String>,
}

pub struct Timeline {
    pub request: u64,
    pub paths: Vec<PathBuf>,
    pub versions: Vec<Version>,
    pub selected: Option<usize>,
    pub found: Option<Vec<PathBuf>>,
    pub busy: Option<Work>,
    pub results: Option<Vec<RestoreResult>>,
    pub error: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Work {
    History,
    Check,
    Restore,
}

impl Timeline {
    pub fn new(request: u64, paths: Vec<PathBuf>) -> Self {
        Self {
            request,
            paths,
            versions: Vec::new(),
            selected: None,
            found: None,
            busy: Some(Work::History),
            results: None,
            error: None,
        }
    }

    pub fn can_restore(&self) -> bool {
        self.busy.is_none()
            && self.results.is_none()
            && self.found.as_ref().is_some_and(|paths| !paths.is_empty())
    }
}

pub async fn history(paths: Vec<PathBuf>) -> Result<Vec<Version>, String> {
    time_machine("history", None, Some(60), &paths).await
}

pub async fn check(id: String, paths: Vec<PathBuf>) -> Result<Vec<PathBuf>, String> {
    time_machine("available", Some(&id), Some(90), &paths).await
}

pub async fn restore(id: String, paths: Vec<PathBuf>) -> Result<Vec<RestoreResult>, String> {
    time_machine("restore", Some(&id), None, &paths).await
}

async fn time_machine<T: DeserializeOwned>(
    operation: &str,
    snapshot: Option<&str>,
    timeout: Option<u64>,
    paths: &[PathBuf],
) -> Result<T, String> {
    let mut command = Command::new("hyprdesk");
    command
        .args(["backup", "time-machine", operation])
        .args(snapshot);
    let output =
        backend::run_with_input(command, timeout, 8 * LIMIT, &selection_input(paths)?).await?;
    serde_json::from_slice(&backend::checked(output)?).map_err(|error| error.to_string())
}

fn selection_input(paths: &[PathBuf]) -> Result<Vec<u8>, String> {
    let paths: Vec<_> = paths.iter().map(|path| encode_path(path)).collect();
    let json = serde_json::to_vec(&paths).map_err(|error| error.to_string())?;
    if json.len() > LIMIT {
        return Err("Backup selection is too large / La sélection est trop grande".into());
    }
    Ok(json)
}
