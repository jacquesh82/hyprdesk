use crate::model::{Mode, decode_path, encode_path};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    env, fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

#[derive(Debug, Clone)]
pub struct Roots {
    pub home: PathBuf,
    pub config: PathBuf,
    pub data: PathBuf,
    pub state: PathBuf,
}

impl Roots {
    pub fn new() -> Self {
        let home = env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| env::current_dir().unwrap_or_else(|_| PathBuf::from("/")));
        let xdg = |key: &str, fallback: &str| {
            env::var_os(key)
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .unwrap_or_else(|| home.join(fallback))
        };
        Self {
            config: xdg("XDG_CONFIG_HOME", ".config"),
            data: xdg("XDG_DATA_HOME", ".local/share").join("hyprfiles"),
            state: xdg("XDG_STATE_HOME", ".local/state").join("hyprfiles"),
            home,
        }
    }

    /// `$XDG_DATA_HOME`, commun à toutes les applications.
    pub fn data_home(&self) -> PathBuf {
        self.data.parent().unwrap_or(&self.data).to_owned()
    }

    pub fn settings(&self) -> PathBuf {
        self.config.join("hyprfiles/config.json")
    }

    pub fn user_dirs(&self) -> Vec<(String, PathBuf)> {
        let content = fs::read_to_string(self.config.join("user-dirs.dirs")).unwrap_or_default();
        [
            ("DESKTOP", "Desktop"),
            ("DOCUMENTS", "Documents"),
            ("DOWNLOAD", "Downloads"),
            ("PICTURES", "Pictures"),
            ("MUSIC", "Music"),
            ("VIDEOS", "Videos"),
            ("PROJECTS", "Projects"),
        ]
        .into_iter()
        .filter_map(|(key, fallback)| {
            let prefix = format!("XDG_{key}_DIR=\"");
            let path = content
                .lines()
                .find_map(|line| {
                    let raw = line.trim().strip_prefix(&prefix)?.strip_suffix('"')?;
                    let mut parsed = String::new();
                    let mut chars = raw.chars();
                    while let Some(c) = chars.next() {
                        parsed.push(if c == '\\' { chars.next()? } else { c });
                    }
                    if let Some(relative) = parsed.strip_prefix("$HOME/") {
                        Some(self.home.join(relative))
                    } else {
                        Some(PathBuf::from(parsed))
                    }
                })
                .unwrap_or_else(|| self.home.join(fallback));
            (path.is_absolute() && path != self.home && path.is_dir()).then(|| (key.into(), path))
        })
        .collect()
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Appearance {
    #[default]
    Hyprdesk,
    Dark,
    Light,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub version: u16,
    pub name: String,
    pub appearance: Appearance,
    pub accent: Option<String>,
    pub language: Option<String>,
    pub show_hidden: bool,
    pub sidebar: bool,
    pub inspector: bool,
    pub sidebar_width: f32,
    pub inspector_width: f32,
    /// Icônes de la grille, et des lignes de la liste et des colonnes.
    pub icon_size: f32,
    pub row_size: f32,
    pub text_size: f32,
    pub restore_session: bool,
    /// Aperçu d'un binaire inconnu : son début en hexadécimal (MLG-463) ;
    /// sinon sa fiche seule.
    pub preview_hex: bool,
    pub file_manager_dbus: bool,
    pub default_mode: Mode,
    /// Chaque dossier garde la vue, le tri et les tailles qu'on y choisit
    /// (voir `crate::folder_views`).
    pub remember_views: bool,
    /// Profil de comportement (MLG-647). Ses valeurs en vigueur sont
    /// `keymap`, `default_mode` et `layout`.
    pub behavior: crate::behavior::Profile,
    /// Profil « Comme le bureau » (MLG-648) : `behavior` suit celui de
    /// hyprdesk. Vrai pour une nouvelle installation seulement : un fichier
    /// de réglages qui n'en dit rien garde son profil.
    #[serde(default = "no")]
    pub behavior_follows_desktop: bool,
    /// Retouches des autres profils.
    pub behavior_kept: crate::behavior::Kept,
    /// Colonnes de la vue Liste : visibles, ordre, largeurs (MLG-577).
    pub list_columns: crate::columns::ListColumns,
    /// Jeu de raccourcis clavier (MLG-559).
    pub keymap: crate::keymap::Keymap,
    /// Place des blocs de la fenêtre et ordre des sections (MLG-563).
    pub layout: crate::layout::Layout,
    pub terminal: Vec<String>,
    pub favorites: Vec<Vec<u8>>,
    pub smart: Vec<SavedSearch>,
    pub tags: Vec<crate::metadata::Tag>,
    pub plugins: crate::plugins::Plugins,
    pub tour_seen: bool,
}

fn no() -> bool {
    false
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: 1,
            name: "KFiles".into(),
            appearance: Appearance::Hyprdesk,
            accent: None,
            language: None,
            show_hidden: false,
            sidebar: true,
            inspector: false,
            sidebar_width: 205.,
            inspector_width: 260.,
            icon_size: crate::zoom::ICON_DEFAULT,
            row_size: crate::zoom::ROW_DEFAULT,
            text_size: 14.,
            restore_session: true,
            preview_hex: false,
            file_manager_dbus: false,
            default_mode: Mode::Icons,
            remember_views: true,
            behavior: crate::behavior::Profile::default(),
            behavior_follows_desktop: true,
            behavior_kept: crate::behavior::Kept::default(),
            list_columns: crate::columns::ListColumns::default(),
            keymap: crate::keymap::Keymap::Hyprfiles,
            layout: crate::layout::Layout::default(),
            terminal: Vec::new(),
            favorites: Vec::new(),
            smart: Vec::new(),
            tags: Vec::new(),
            plugins: crate::plugins::Plugins::default(),
            tour_seen: false,
        }
    }
}

impl Settings {
    pub fn load(roots: &Roots) -> Result<Self, String> {
        let Some(mut settings) = read::<Self>(&roots.settings())? else {
            return Ok(Self::default());
        };
        if settings.version != 1 || settings.name.trim().is_empty() {
            return Err("Unsupported settings version or empty application name".into());
        }
        // Le nom d'avant, écrit tel quel dans les réglages : pas un choix (MLG-830).
        if settings.name == "HyprFiles" {
            settings.name = Self::default().name;
        }
        settings.sidebar_width = settings.sidebar_width.clamp(140., 420.);
        settings.inspector_width = settings.inspector_width.clamp(180., 440.);
        let within = |value: f32, range: std::ops::RangeInclusive<f32>| {
            value.clamp(*range.start(), *range.end())
        };
        settings.icon_size = within(settings.icon_size, crate::zoom::ICON);
        settings.row_size = within(settings.row_size, crate::zoom::ROW);
        settings.text_size = settings.text_size.clamp(12., 22.);
        settings.layout.normalize();
        settings.behavior_kept.normalize();
        settings.list_columns.normalize();
        let mut endpoints = std::collections::HashSet::new();
        settings.plugins.connections.retain_mut(|connection| {
            connection.validate() && endpoints.insert(connection.uri.clone())
        });
        Ok(settings)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedSearch {
    pub name: String,
    pub root: Vec<u8>,
    pub query: String,
    #[serde(default)]
    pub backend: crate::plugins::SearchBackend,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedTab {
    pub path: Vec<u8>,
    pub mode: Mode,
}

impl SavedTab {
    pub fn new(path: &Path, mode: Mode) -> Self {
        Self {
            path: encode_path(path),
            mode,
        }
    }

    pub fn into_path(self) -> (PathBuf, Mode) {
        (decode_path(self.path), self.mode)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedWindow {
    pub tabs: Vec<SavedTab>,
    pub active: usize,
}

pub fn read<T: DeserializeOwned>(path: &Path) -> Result<Option<T>, String> {
    let handle = match fs::File::open(path) {
        Ok(handle) => handle,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("{} · {e}", path.display())),
    };
    let mut bytes = Vec::new();
    handle
        .take(1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > 1024 * 1024 {
        return Err(format!("{} · 1 MiB limit", path.display()));
    }
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|e| format!("{} · {e}", path.display()))
}

pub fn save(path: &Path, value: &impl Serialize) -> Result<(), String> {
    let parent = path.parent().ok_or("Missing settings directory")?;
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let mut file = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
    serde_json::to_writer_pretty(&mut file, value).map_err(|e| e.to_string())?;
    file.write_all(b"\n")
        .and_then(|_| file.as_file().sync_all())
        .map_err(|e| e.to_string())?;
    file.persist(path).map_err(|e| e.to_string())?;
    Ok(())
}
