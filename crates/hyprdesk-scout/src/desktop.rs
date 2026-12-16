use crate::{
    model::{Entry, Kind},
    preview::{self, Preview},
};
use hyprdesk_theme_client::desktop::{self, Preferences};
use iced::{
    futures::{SinkExt, Stream},
    stream,
    widget::image::Handle,
};
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use std::{
    collections::{HashMap, HashSet},
    io::{BufReader, Read},
    path::{Path, PathBuf},
    time::Duration,
};

pub const APP_ID: &str = "io.github.jacquesh82.HyprFiles";
pub const QUICK_LOOK_ID: &str = "io.github.jacquesh82.HyprFiles.QuickLook";
/// Fenêtre d'archive (MLG-592).
pub const ARCHIVE_ID: &str = "io.github.jacquesh82.HyprFiles.Archive";

#[derive(Debug, Clone, Default)]
pub struct Desktop {
    pub preferences: Option<Preferences>,
    /// Icônes trouvées, par nom (design ou thème).
    icons: HashMap<String, Handle>,
    /// Dossier des icônes du design (SmartUI).
    apps: PathBuf,
    /// Noms cherchés, absents du design comme du thème.
    missing: HashSet<String>,
    /// Noms en cours de recherche.
    pending: HashSet<String>,
    /// Relevé du bureau : une réponse d'un relevé précédent est écartée.
    generation: u64,
}

/// Noms d'icône à chercher hors du fil de l'interface.
#[derive(Debug, Clone)]
pub struct IconRequest {
    generation: u64,
    names: Vec<String>,
    preferences: Preferences,
    apps: PathBuf,
}

const ICONS: &[&str] = &[
    "folder",
    "user-home",
    "user-trash",
    "drive-harddisk",
    "image-x-generic",
    "text-x-generic",
    "application-pdf",
    "application-zip",
    "audio-x-generic",
    "video-x-generic",
    "application-x-executable",
    APP_ID,
    QUICK_LOOK_ID,
];

impl Desktop {
    pub fn icon(&self, name: &str) -> Option<&Handle> {
        self.icons.get(name)
    }

    /// Noms d'icône d'un élément, dans l'ordre où ils sont cherchés : ceux du
    /// bureau hyprdesk pour le même type MIME (MLG-515), puis le dernier
    /// recours.
    pub fn entry_names(&self, entry: &Entry) -> Vec<String> {
        if entry.kind == Kind::Special {
            return vec!["application-x-executable".into()];
        }
        let is_dir = entry.kind == Kind::Directory;
        let mut names = hyprdesk_files::icons::names(&entry.path, is_dir);
        names.extend(hyprdesk_files::icons::fallback(is_dir).map(String::from));
        names
    }

    /// Icône d'un élément : le premier de ses noms trouvé.
    pub fn entry_icon(&self, entry: &Entry) -> Option<&Handle> {
        self.entry_names(entry)
            .iter()
            .find_map(|name| self.icons.get(name))
    }

    /// Noms encore jamais cherchés parmi `names` : à chercher. Rien sans
    /// thème publié par le bureau (HyprFiles seul : ses propres images).
    pub fn want(&mut self, names: impl IntoIterator<Item = String>) -> Option<IconRequest> {
        let preferences = self.preferences.clone()?;
        let mut fresh: Vec<String> = names
            .into_iter()
            .filter(|n| {
                !self.icons.contains_key(n)
                    && !self.missing.contains(n)
                    && !self.pending.contains(n)
            })
            .collect();
        fresh.sort();
        fresh.dedup();
        if fresh.is_empty() {
            return None;
        }
        self.pending.extend(fresh.iter().cloned());
        Some(IconRequest {
            generation: self.generation,
            names: fresh,
            preferences,
            apps: self.apps.clone(),
        })
    }

    /// Réponse d'une recherche : les icônes trouvées, et les noms absents.
    pub fn resolved(&mut self, generation: u64, found: Vec<(String, Option<Handle>)>) {
        if generation != self.generation {
            return;
        }
        for (name, handle) in found {
            self.pending.remove(&name);
            match handle {
                Some(handle) => {
                    self.icons.insert(name, handle);
                }
                None => {
                    self.missing.insert(name);
                }
            }
        }
    }

    pub fn initial() -> Self {
        // Les essais ne dépendent pas des réglages du bureau du poste.
        if cfg!(test) {
            return Self::default();
        }
        Self {
            preferences: Preferences::read(&desktop::published_path()),
            ..Self::default()
        }
    }
}

fn load_icon(path: &Path) -> Option<Handle> {
    let file = preview::open_regular(&path.canonicalize().ok()?).ok()?;
    let length = file.metadata().ok()?.len();
    if length > 1024 * 1024 {
        return None;
    }
    if path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"))
    {
        let mut data = Vec::new();
        file.take(256 * 1024 + 1).read_to_end(&mut data).ok()?;
        if data.len() > 256 * 1024 || data.starts_with(&[0x1f, 0x8b]) {
            return None;
        }
        if let Ok(Preview::Image { handle, .. }) = preview::render_svg(&data, 224) {
            return Some(handle);
        }
        return None;
    }
    let mut reader = image::ImageReader::new(BufReader::new(file))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(1024);
    limits.max_image_height = Some(1024);
    limits.max_alloc = Some(12 * 1024 * 1024);
    reader.limits(limits);
    let rgba = reader.decode().ok()?.thumbnail(224, 224).into_rgba8();
    Some(Handle::from_rgba(
        rgba.width(),
        rgba.height(),
        rgba.into_raw(),
    ))
}

/// Cherche les noms d'une demande (fichiers lus : hors du fil de l'interface).
pub fn resolve(request: IconRequest) -> (u64, Vec<(String, Option<Handle>)>) {
    let found = request
        .names
        .into_iter()
        .map(|name| {
            let handle = resolve_icon(&name, &request.preferences, &request.apps);
            (name, handle)
        })
        .collect();
    (request.generation, found)
}

/// Icône dessinée par le design actif (SmartUI), s'il en a une.
fn design_icon(name: &str, preferences: &Preferences, apps: &Path) -> Option<Handle> {
    load_icon(&desktop::smartui_find(
        apps,
        name,
        preferences.smartui_pack,
        preferences.smartui,
    )?)
}

fn resolve_icon(name: &str, preferences: &Preferences, apps: &Path) -> Option<Handle> {
    if let Some(icon) = design_icon(name, preferences, apps) {
        return Some(icon);
    }
    // Sans thème imposé par hyprdesk : celui du système (comme le bureau).
    let system = hyprdesk_files::icons::system_theme();
    let theme = preferences
        .icon_theme
        .as_deref()
        .filter(|name| *name != desktop::SMARTUI_THEME)
        .or(system.as_deref());
    let lookup = freedesktop_icons::lookup(name).with_size(192);
    let path = match theme {
        Some(theme) => lookup.with_theme(theme).find()?,
        None => lookup.find()?,
    };
    load_icon(&path)
}

pub fn snapshot(path: &Path, apps: &Path) -> Desktop {
    let Some(preferences) = Preferences::read(path) else {
        return Desktop::default();
    };
    static GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let mut icons = HashMap::new();
    let mut missing = HashSet::new();
    for name in ICONS {
        match design_icon(name, &preferences, apps) {
            Some(handle) => {
                icons.insert(name.to_string(), handle);
            }
            None => match resolve_icon(name, &preferences, apps) {
                Some(handle) => {
                    icons.insert(name.to_string(), handle);
                }
                None => {
                    missing.insert(name.to_string());
                }
            },
        }
    }
    Desktop {
        preferences: Some(preferences),
        icons,
        apps: apps.to_path_buf(),
        missing,
        pending: HashSet::new(),
        generation: GENERATION.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
    }
}

pub fn watch((path, apps): &(PathBuf, PathBuf)) -> impl Stream<Item = Desktop> + use<> {
    let (path, apps) = (path.clone(), apps.clone());
    stream::channel(4, async move |mut output| {
        let (tx, mut rx) = tokio::sync::mpsc::channel(1);
        let (watched_path, watched_apps) = (path.clone(), apps.clone());
        let mut watcher = RecommendedWatcher::new(
            move |event: notify::Result<notify::Event>| {
                if event.is_ok_and(|event| {
                    !event.kind.is_access()
                        && event.paths.iter().any(|event| {
                            watched_path.starts_with(event)
                                || watched_apps.starts_with(event)
                                || (event.parent() == Some(&watched_apps)
                                    && ICONS.iter().any(|name| {
                                        desktop::smartui_icon(&watched_apps, name) == *event
                                    }))
                        })
                }) {
                    let _ = tx.try_send(());
                }
            },
            notify::Config::default(),
        )
        .ok();
        let mut registered = HashSet::new();
        loop {
            if let Some(watcher) = &mut watcher {
                registered.retain(|dir: &PathBuf| dir.is_dir());
                for dir in [path.as_path(), apps.as_path()]
                    .into_iter()
                    .flat_map(|path| path.ancestors())
                    .skip(1)
                    .filter(|dir| dir.is_dir() && dir.parent().is_some())
                {
                    if !registered.contains(dir)
                        && watcher.watch(dir, RecursiveMode::NonRecursive).is_ok()
                    {
                        registered.insert(dir.to_path_buf());
                    }
                }
            }
            let (path, apps) = (path.clone(), apps.clone());
            if let Ok(value) = tokio::task::spawn_blocking(move || snapshot(&path, &apps)).await
                && output.send(value).await.is_err()
            {
                break;
            }
            if rx.recv().await.is_none() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(120)).await;
            let _ = rx.try_recv();
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(path: &str, kind: Kind) -> Entry {
        Entry {
            path: PathBuf::from(path),
            name: Path::new(path).file_name().unwrap_or_default().to_owned(),
            label: String::new(),
            kind,
            link: false,
            size: 0,
            modified: None,
            mode: 0,
            uid: 0,
            gid: 0,
            trash: None,
        }
    }

    fn handle() -> Handle {
        Handle::from_rgba(1, 1, vec![0; 4])
    }

    fn desktop() -> Desktop {
        Desktop {
            preferences: Some(Preferences {
                schema: 1,
                smartui: false,
                icon_theme: None,
                font: None,
                text_scale: 1.0,
                language: "fr".into(),
                terminal: Vec::new(),
                index_socket: None,
                icons_stamp: 0,
                smartui_pack: false,
                window_profile: None,
            }),
            generation: 7,
            ..Desktop::default()
        }
    }

    /// Icône d'un fichier : le premier de ses noms trouvé, dans l'ordre du
    /// bureau ; chaque nom cherché une seule fois ; réponse d'un relevé
    /// précédent écartée (MLG-515).
    #[test]
    fn icons_follow_the_desktop_rule() {
        let mut d = desktop();
        let dir = entry("/nulle/part/d", Kind::Directory);
        let file = entry("/nulle/part/a.zzz-inconnu", Kind::File);
        assert_eq!(
            d.entry_names(&dir),
            ["folder"],
            "jamais l'icône d'un document"
        );
        assert_eq!(d.entry_names(&file), ["text-x-generic"]);
        let names = d.entry_names(&dir).into_iter().chain(d.entry_names(&file));
        let request = d.want(names).expect("à chercher");
        assert_eq!(request.names, ["folder", "text-x-generic"]);
        assert!(d.want(d.entry_names(&dir)).is_none(), "déjà en cours");
        d.resolved(6, vec![("folder".into(), Some(handle()))]);
        assert!(d.entry_icon(&dir).is_none(), "relevé périmé");
        d.resolved(
            7,
            vec![
                ("folder".into(), Some(handle())),
                ("text-x-generic".into(), None),
            ],
        );
        assert!(d.entry_icon(&dir).is_some());
        assert!(
            d.entry_icon(&file).is_none(),
            "absent du thème : image de HyprFiles"
        );
        assert!(
            d.want(d.entry_names(&file)).is_none(),
            "absent : plus cherché"
        );
        assert_eq!(d.entry_names(&dir)[0], "folder");
        // HyprFiles seul (pas de thème publié) : rien à chercher.
        assert!(Desktop::default().want(["folder".to_string()]).is_none());
    }
}
