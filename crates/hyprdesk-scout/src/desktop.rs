use crate::{
    app::Message,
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

#[derive(Debug, Clone, Default)]
pub struct Desktop {
    pub preferences: Option<Preferences>,
    icons: HashMap<&'static str, Handle>,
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

    pub fn initial() -> Self {
        Self {
            preferences: Preferences::read(&desktop::published_path()),
            ..Self::default()
        }
    }
}

pub fn icon_name(entry: &Entry) -> &'static str {
    match entry.kind {
        Kind::Directory => "folder",
        Kind::Image => "image-x-generic",
        Kind::Text => "text-x-generic",
        Kind::Pdf => "application-pdf",
        Kind::Archive => "application-zip",
        Kind::Media
            if entry.path.extension().is_some_and(|ext| {
                ["mp3", "flac", "ogg", "wav"]
                    .iter()
                    .any(|format| ext.eq_ignore_ascii_case(format))
            }) =>
        {
            "audio-x-generic"
        }
        Kind::Media => "video-x-generic",
        Kind::Special => "application-x-executable",
        Kind::File => "text-x-generic",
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

fn resolve_icon(name: &str, preferences: &Preferences, apps: &Path) -> Option<Handle> {
    if preferences.smartui
        && let Some(icon) = load_icon(&desktop::smartui_icon(apps, name))
    {
        return Some(icon);
    }
    let theme = preferences
        .icon_theme
        .as_deref()
        .filter(|name| *name != desktop::SMARTUI_THEME);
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
    let icons = ICONS
        .iter()
        .filter_map(|name| resolve_icon(name, &preferences, apps).map(|handle| (*name, handle)))
        .collect();
    Desktop {
        preferences: Some(preferences),
        icons,
    }
}

pub fn watch((path, apps): &(PathBuf, PathBuf)) -> impl Stream<Item = Message> + use<> {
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
                && output.send(Message::Desktop(value)).await.is_err()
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
