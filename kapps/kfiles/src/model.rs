use serde::{Deserialize, Serialize};
use std::{
    ffi::{OsStr, OsString},
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    time::SystemTime,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    #[default]
    Icons,
    List,
    Columns,
    Gallery,
}

impl Mode {
    pub const ALL: [Self; 4] = [Self::Icons, Self::List, Self::Columns, Self::Gallery];

    /// La vue montre d'elle-même l'aperçu de l'élément choisi.
    pub fn previews(self) -> bool {
        matches!(self, Self::Columns | Self::Gallery)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    Local(PathBuf),
    Trash,
    /// Fichiers récents partagés avec GTK et Qt/KDE (MLG-600).
    Recent,
    Search {
        root: PathBuf,
        query: String,
        backend: crate::plugins::SearchBackend,
    },
}

impl Place {
    pub fn root(&self) -> Option<&Path> {
        match self {
            Self::Local(path) | Self::Search { root: path, .. } => Some(path),
            Self::Trash | Self::Recent => None,
        }
    }

    /// Les éléments montrés viennent de plusieurs dossiers.
    pub fn scattered(&self) -> bool {
        !matches!(self, Self::Local(_))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Directory,
    Image,
    Text,
    Pdf,
    Media,
    Archive,
    File,
    Special,
}

impl Kind {
    /// Les types que propose le filtre d'une vue ; « Autres » (`File`)
    /// recouvre aussi les fichiers spéciaux.
    pub const FILTERS: [Self; 7] = [
        Self::Directory,
        Self::Image,
        Self::Text,
        Self::Pdf,
        Self::Media,
        Self::Archive,
        Self::File,
    ];

    /// Un élément de ce type passe-t-il le filtre `self` ?
    pub fn admits(self, kind: Kind) -> bool {
        self == kind || (self == Self::File && kind == Self::Special)
    }
}

#[derive(Debug, Clone)]
pub struct Entry {
    pub path: PathBuf,
    pub name: OsString,
    pub label: String,
    pub kind: Kind,
    pub link: bool,
    pub size: u64,
    pub modified: Option<SystemTime>,
    pub mode: u32,
    pub uid: u32,
    pub gid: u32,
    pub trash: Option<trash::TrashItem>,
}

impl Entry {
    pub fn is_dir(&self) -> bool {
        self.kind == Kind::Directory
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sort {
    #[default]
    Name,
    Size,
    Type,
    Modified,
    /// Par dossier, là où ils sont plusieurs (MLG-788).
    Location,
}

impl Sort {
    const ALL: [Self; 5] = [
        Self::Name,
        Self::Location,
        Self::Size,
        Self::Type,
        Self::Modified,
    ];

    /// Les tris qui ont un sens dans `place`.
    pub fn choices(place: &Place) -> impl Iterator<Item = Self> + use<> {
        let scattered = place.scattered();
        Self::ALL
            .into_iter()
            .filter(move |sort| scattered || *sort != Self::Location)
    }
}

/// Le dossier d'un élément ; celui d'origine dans la corbeille.
fn folder(entry: &Entry) -> Option<&Path> {
    match &entry.trash {
        Some(item) => Some(&item.original_parent),
        None => entry.path.parent(),
    }
}

pub fn sort(entries: &mut [Entry], sort: Sort, descending: bool) {
    entries.sort_by(|a, b| {
        b.is_dir().cmp(&a.is_dir()).then_with(|| {
            let key = match sort {
                Sort::Name => std::cmp::Ordering::Equal,
                Sort::Size => a.size.cmp(&b.size),
                Sort::Type => a.kind.cmp(&b.kind),
                Sort::Modified => a.modified.cmp(&b.modified),
                Sort::Location => folder(a).cmp(&folder(b)),
            };
            let order = key
                .then_with(|| natural(a.name.as_bytes(), b.name.as_bytes()))
                .then_with(|| a.path.cmp(&b.path));
            if descending { order.reverse() } else { order }
        })
    });
}

fn natural(mut a: &[u8], mut b: &[u8]) -> std::cmp::Ordering {
    use std::cmp::Ordering::Equal;
    while let (Some(&left), Some(&right)) = (a.first(), b.first()) {
        if left.is_ascii_digit() && right.is_ascii_digit() {
            let length = |s: &[u8]| s.iter().take_while(|c| c.is_ascii_digit()).count();
            let (digits_a, rest_a) = a.split_at(length(a));
            let (digits_b, rest_b) = b.split_at(length(b));
            let trim = |s: &[u8]| s.iter().take_while(|c| **c == b'0').count();
            let digits_a = &digits_a[trim(digits_a)..];
            let digits_b = &digits_b[trim(digits_b)..];
            let order = digits_a
                .len()
                .cmp(&digits_b.len())
                .then(digits_a.cmp(digits_b));
            if order != Equal {
                return order;
            }
            a = rest_a;
            b = rest_b;
        } else {
            let order = left.to_ascii_lowercase().cmp(&right.to_ascii_lowercase());
            if order != Equal {
                return order;
            }
            a = &a[1..];
            b = &b[1..];
        }
    }
    a.len().cmp(&b.len())
}

pub fn display_name(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    display_component(name)
}

pub fn display_component(name: &OsStr) -> String {
    // Keep directional controls and line breaks out of filenames displayed in the UI.
    name.to_string_lossy()
        .chars()
        .flat_map(|c| {
            if c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}') {
                c.escape_default().collect::<Vec<_>>()
            } else {
                vec![c]
            }
        })
        .collect()
}

pub fn encode_path(path: &Path) -> Vec<u8> {
    path.as_os_str().as_bytes().to_vec()
}

pub fn decode_path(bytes: Vec<u8>) -> PathBuf {
    PathBuf::from(OsString::from_vec(bytes))
}

pub fn parse_path(value: &OsStr, base: &Path, home: &Path) -> PathBuf {
    let path = Path::new(value);
    if let Ok(relative) = path.strip_prefix("~") {
        home.join(relative)
    } else if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    }
}

pub fn valid_name(value: &str) -> bool {
    !value.is_empty() && value != "." && value != ".." && !value.contains(['/', '\0'])
}

pub fn byte_size(size: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = size as f64;
    let mut unit = 0;
    while value >= 1024. && unit < UNITS.len() - 1 {
        value /= 1024.;
        unit += 1;
    }
    if unit == 0 {
        format!("{size} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

pub fn date(value: Option<SystemTime>) -> String {
    value.map_or_else(
        || "—".into(),
        |value| {
            chrono::DateTime::<chrono::Local>::from(value)
                .format("%Y-%m-%d %H:%M")
                .to_string()
        },
    )
}
