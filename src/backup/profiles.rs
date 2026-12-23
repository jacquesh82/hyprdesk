//! Réglages de chaque dépôt et détection des dépôts sur une destination locale.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::tiling::OptValue;

use super::{Destination, Options};

const PREFIX: &str = "backup.profile:";
const METADATA: &str = "backup.profiles";
const LEGACY: &str = "legacy_repository";

type PluginOptions = BTreeMap<String, BTreeMap<String, OptValue>>;

fn repository(value: &str, home: &Path) -> Option<String> {
    match Destination::parse(value, home)? {
        Destination::Disk(path) | Destination::Folder(path) => path
            .components()
            .collect::<PathBuf>()
            .to_str()
            .map(str::to_owned),
        Destination::Sftp(repo) => Some(repo),
    }
}

pub(super) fn legacy_repository(options: &PluginOptions) -> Option<String> {
    match options.get(METADATA)?.get(LEGACY)? {
        OptValue::Str(repo) => Some(repo.clone()),
        _ => None,
    }
}

/// Les outils existants lisent et modifient les options du profil actif dans
/// `ui.backup`. Au changement de dépôt, on range ces valeurs avec leur dépôt.
pub fn switch_destination(options: &mut PluginOptions, value: String, home: &Path) {
    let key = crate::design_options::store("backup");
    let mut active = options.remove(&key).unwrap_or_default();
    let old = active.remove("destination");
    let previous = match old.as_ref() {
        Some(OptValue::Str(old)) => repository(old, home),
        _ => None,
    };
    let next = repository(&value, home);
    if previous != next {
        let legacy = legacy_repository(options);
        if legacy.is_none()
            && let Some(repo) = previous.as_ref().or(next.as_ref())
        {
            options
                .entry(METADATA.into())
                .or_default()
                .insert(LEGACY.into(), OptValue::Str(repo.clone()));
        }
        if let Some(repo) = previous {
            active.extend(old.map(|value| ("destination".into(), value)));
            options.insert(format!("{PREFIX}{repo}"), std::mem::take(&mut active));
        }
        if let Some(repo) = next.as_ref()
            && let Some(remembered) = options.remove(&format!("{PREFIX}{repo}"))
        {
            active = remembered;
        } else {
            active
                .entry("sources".into())
                .or_insert_with(|| OptValue::Str(String::new()));
            active
                .entry("schedule".into())
                .or_insert_with(|| OptValue::Str("off".into()));
        }
    }
    if !value.is_empty() {
        active.insert("destination".into(), OptValue::Str(value));
    }
    options.insert(key, active);
}

/// Réglages du profil de `destination`, sans changer de profil actif : son
/// état et ses copies se lisent quel que soit le dépôt en service.
pub fn options_for(g: &crate::config::General, destination: &str, home: &Path) -> Options {
    let mut g = g.clone();
    switch_destination(&mut g.plugin_options, destination.to_owned(), home);
    super::options(&g)
}

pub fn saved_repositories(options: &PluginOptions) -> impl Iterator<Item = &str> {
    options.iter().filter_map(|(key, settings)| {
        if !key.starts_with(PREFIX) {
            return None;
        }
        match settings.get("destination")? {
            OptValue::Str(value) => Some(value.as_str()),
            _ => None,
        }
    })
}

pub(super) fn storage_dir(root: PathBuf, options: &Options, home: &Path) -> PathBuf {
    let Some(legacy) = options.legacy_repository.as_deref() else {
        return root;
    };
    let repo = repository(&options.destination, home).unwrap_or_default();
    if repo == legacy {
        return root;
    }
    // Le chemin du dépôt peut contenir des séparateurs, ou dépasser la
    // longueur d'un nom de fichier. L'encodage est stable et sans collision.
    use std::fmt::Write;
    repo.as_bytes()
        .chunks(96)
        .fold(root.join("profiles"), |dir, chunk| {
            let mut name = String::with_capacity(chunk.len() * 2);
            for byte in chunk {
                let _ = write!(name, "{byte:02x}");
            }
            dir.join(name)
        })
}

pub fn is_repository(path: &Path) -> bool {
    path.join("config").is_file()
        && path.join("data").is_dir()
        && path.join("keys").is_dir()
        && path.join("snapshots").is_dir()
}

/// Au plus quatre niveaux sous le dossier choisi. La recherche s'arrête à
/// la racine d'un dépôt et ne suit pas les liens vers d'autres dossiers.
pub fn discover(root: &Path) -> std::io::Result<Vec<String>> {
    let mut pending = vec![(root.to_path_buf(), 0)];
    let mut repositories = Vec::new();
    while let Some((path, depth)) = pending.pop() {
        if is_repository(&path) {
            if let Some(repo) = path.to_str() {
                repositories.push(repo.to_owned());
            }
        } else if depth < 4 {
            let entries = match fs::read_dir(&path) {
                Ok(entries) => entries,
                Err(error) if depth == 0 && error.kind() != std::io::ErrorKind::NotFound => {
                    return Err(error);
                }
                Err(_) => continue,
            };
            pending.extend(entries.filter_map(|entry| {
                let entry = entry.ok()?;
                entry
                    .file_type()
                    .ok()?
                    .is_dir()
                    .then(|| (entry.path(), depth + 1))
            }));
        }
    }
    repositories.sort();
    Ok(repositories)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{config, design_options, settings::Settings};

    #[test]
    fn preserves_legacy_and_independent_profiles_across_settings_reload() {
        let root = PathBuf::from("/state/hyprdesk/backup");
        let home = Path::new("/home/u");
        let mut settings = Settings::default();
        let plugin = design_options::store("backup");
        let options = settings.plugin_options.get_or_insert_default();
        options.insert(
            plugin.clone(),
            BTreeMap::from([
                ("destination".into(), OptValue::Str("/disk/legacy".into())),
                ("exclude".into(), OptValue::Str("*.iso".into())),
            ]),
        );
        switch_destination(options, "/disk/other".into(), home);
        options
            .get_mut(&plugin)
            .unwrap()
            .insert("keep_daily".into(), OptValue::Num(5.0));

        let lua = settings.to_lua();
        let loaded = config::lua::load_chunks(
            &[(lua, "settings.lua".into(), config::Origin::Settings)],
            home,
        )
        .unwrap();
        let mut restarted = Settings::from_config(&loaded.config);
        let other = super::super::options(&loaded.config.general);
        assert!(other.source_paths(home).is_empty());
        assert!(other.exclude.is_empty());
        assert_eq!(other.schedule, super::super::Schedule::Off);
        assert_eq!(other.keep.daily, 5);
        assert_ne!(storage_dir(root.clone(), &other, home), root);

        let options = restarted.plugin_options.as_mut().unwrap();
        assert_eq!(
            saved_repositories(options).collect::<Vec<_>>(),
            ["/disk/legacy"]
        );
        switch_destination(options, "/disk/legacy".into(), home);
        let legacy = super::super::options(&restarted.apply_to(&config::Config::default()).general);
        assert_eq!(legacy.source_paths(home), [home]);
        assert_eq!(legacy.exclude, ["*.iso"]);
        assert_eq!(legacy.schedule, super::super::Schedule::Hourly);
        assert_eq!(
            storage_dir(root, &legacy, home),
            Path::new("/state/hyprdesk/backup")
        );
    }

    #[test]
    fn finds_existing_repositories_beneath_the_destination() {
        let root =
            std::env::temp_dir().join(format!("hyprdesk-repositories-{}", rand::random::<u64>()));
        for path in [
            root.join("A"),
            root.join("nested/B"),
            root.join("A/data/pack"),
        ] {
            for name in ["data", "keys", "snapshots"] {
                fs::create_dir_all(path.join(name)).unwrap();
            }
            fs::write(path.join("config"), "").unwrap();
        }
        std::os::unix::fs::symlink(root.join("A"), root.join("link")).unwrap();
        let repos = discover(&root).unwrap();
        let direct = discover(&root.join("A")).unwrap();
        fs::remove_dir_all(&root).unwrap();
        let a = root.join("A").to_str().unwrap().to_owned();
        let b = root.join("nested/B").to_str().unwrap().to_owned();
        assert_eq!(direct, std::slice::from_ref(&a));
        assert_eq!(repos, [a, b]);
    }
}
