//! Sources explicitement choisies dans l'explorateur de fichiers.

use std::{
    collections::BTreeSet,
    ffi::OsString,
    fs::{self, File, OpenOptions},
    io::{self, Read},
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::{Component, Path, PathBuf},
};

const MAX_BYTES: u64 = 1024 * 1024;

fn registry(o: &super::Options) -> PathBuf {
    o.repository_state_dir().join("selected-sources.json")
}

fn decode(path: Vec<u8>) -> Result<PathBuf, String> {
    if path.contains(&0) {
        return Err("Invalid backup source path".into());
    }
    let path = PathBuf::from(OsString::from_vec(path));
    if !path.is_absolute()
        || path == Path::new("/")
        || path.components().any(|part| part == Component::ParentDir)
    {
        return Err("Invalid backup source path".into());
    }
    Ok(path)
}

pub fn encode(paths: impl IntoIterator<Item = PathBuf>) -> Vec<Vec<u8>> {
    paths
        .into_iter()
        .map(|path| path.as_os_str().as_bytes().to_vec())
        .collect()
}

pub fn decode_input(input: impl Read) -> Result<Vec<PathBuf>, String> {
    let mut bytes = Vec::new();
    input
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("Backup source list is too large".into());
    }
    let paths: Vec<Vec<u8>> = serde_json::from_slice(&bytes).map_err(|error| error.to_string())?;
    paths.into_iter().map(decode).collect()
}

pub fn list(o: &super::Options) -> Result<Vec<PathBuf>, String> {
    read(&registry(o))
}

fn read(path: &Path) -> Result<Vec<PathBuf>, String> {
    match File::open(path) {
        Ok(file) => decode_input(file),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error.to_string()),
    }
}

pub fn edit(o: &super::Options, add: bool, paths: Vec<PathBuf>) -> Result<Vec<PathBuf>, String> {
    edit_registry(&registry(o), add, paths)
}

fn edit_registry(registry: &Path, add: bool, paths: Vec<PathBuf>) -> Result<Vec<PathBuf>, String> {
    let dir = registry.parent().ok_or("Missing backup state directory")?;
    fs::create_dir_all(dir).map_err(|error| error.to_string())?;
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join("selected-sources.lock"))
        .map_err(|error| error.to_string())?;
    lock.lock().map_err(|error| error.to_string())?;
    let mut selected: BTreeSet<_> = read(registry)?.into_iter().collect();
    if add {
        for path in &paths {
            fs::symlink_metadata(path).map_err(|error| format!("{} · {error}", path.display()))?;
        }
        selected.extend(paths);
    } else {
        for path in paths {
            selected.remove(&path);
        }
    }
    let selected: Vec<_> = selected.into_iter().collect();
    let json = serde_json::to_string(&encode(selected.iter().cloned()))
        .map_err(|error| error.to_string())?;
    if json.len() as u64 > MAX_BYTES {
        return Err("Backup source list is too large".into());
    }
    crate::theme_engine::state::atomic_write(registry, &json).map_err(|error| error.to_string())?;
    Ok(selected)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_exact_paths_and_forgets_them_even_if_they_disappear() {
        let temp = std::env::temp_dir().join(format!(
            "hyprdesk-backup-selections-{}",
            rand::random::<u64>()
        ));
        fs::create_dir(&temp).unwrap();
        let registry = temp.join("selections.json");
        let file = temp.join(OsString::from_vec(b"test, \xff\n".to_vec()));
        fs::write(&file, b"backup").unwrap();
        let input = serde_json::to_vec(&encode([file.clone()])).unwrap();
        let selected =
            edit_registry(&registry, true, decode_input(input.as_slice()).unwrap()).unwrap();
        assert_eq!(selected, std::slice::from_ref(&file));
        assert_eq!(
            edit_registry(&registry, true, vec![file.clone()]).unwrap(),
            selected
        );
        fs::remove_file(&file).unwrap();
        assert!(
            edit_registry(&registry, false, vec![file])
                .unwrap()
                .is_empty()
        );
        assert!(decode(b"/home/user/../file".to_vec()).is_err());
        fs::remove_file(registry).unwrap();
        fs::remove_file(temp.join("selected-sources.lock")).unwrap();
        fs::remove_dir(temp).unwrap();
    }
}
