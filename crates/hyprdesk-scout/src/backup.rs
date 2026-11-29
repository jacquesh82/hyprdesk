use crate::{
    backend,
    model::{decode_path, encode_path},
};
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
        let paths: Vec<_> = paths.iter().map(|path| encode_path(path)).collect();
        let json = serde_json::to_vec(&paths).map_err(|error| error.to_string())?;
        if json.len() > LIMIT {
            return Err("Backup selection is too large / La sélection est trop grande".into());
        }
        backend::run_with_input(command, 12, LIMIT, &json).await?
    };
    let bytes = backend::checked(output)?;
    let paths: Vec<Vec<u8>> = serde_json::from_slice(&bytes).map_err(|error| error.to_string())?;
    Ok(paths.into_iter().map(decode_path).collect())
}
