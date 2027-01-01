//! Read-only desktop preferences for native clients of Hyprdesk.

use serde::{Deserialize, Serialize};
use std::{
    io::Read,
    path::{Path, PathBuf},
};

pub const SMARTUI_THEME: &str = "hyprdesk-smartui";
pub const SCHEMA: u32 = 1;

pub fn published_path() -> PathBuf {
    super::published_path().with_file_name("desktop.json")
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Preferences {
    pub schema: u32,
    pub smartui: bool,
    pub icon_theme: Option<String>,
    pub font: Option<String>,
    pub text_scale: f32,
    pub language: String,
    pub terminal: Vec<String>,
    #[serde(default)]
    pub index_socket: Option<PathBuf>,
    /// Change quand les icônes du thème SmartUI changent (pack dessiné) :
    /// les clients relisent leurs icônes.
    #[serde(default)]
    pub icons_stamp: u64,
    /// Pack SmartUI des fichiers et des emplacements, indépendant des
    /// icônes d'applications (`smartui`) : actif par défaut.
    #[serde(default = "yes")]
    pub smartui_pack: bool,
    /// Profil de fenêtres de hyprdesk (MLG-648) : `hyprland`, `windows` ou
    /// `macos`. Du texte, pour qu'un profil ajouté plus tard ne rende pas
    /// tout le document illisible. Absent avec un hyprdesk plus ancien.
    #[serde(default)]
    pub window_profile: Option<String>,
    /// « Mouvement réduit » choisi par l'utilisateur. Un pack peut aussi le
    /// demander : [`crate::motion::reduced`] réunit les deux. Absent avec un
    /// hyprdesk plus ancien.
    #[serde(default)]
    pub reduced_motion: bool,
}

fn yes() -> bool {
    true
}

impl Preferences {
    pub fn read(path: &Path) -> Option<Self> {
        let mut data = Vec::new();
        std::fs::File::open(path)
            .ok()?
            .take(16_385)
            .read_to_end(&mut data)
            .ok()?;
        if data.len() > 16_384 {
            return None;
        }
        let value: Self = serde_json::from_slice(&data).ok()?;
        (value.schema == SCHEMA && (0.75..=2.).contains(&value.text_scale)).then_some(value)
    }
}

pub fn smartui_slug(name: &str) -> String {
    let name: String = name
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let name = name.trim_start_matches('.');
    if name.is_empty() {
        "_".into()
    } else {
        name.into()
    }
}

pub fn smartui_apps(data: &Path) -> PathBuf {
    data.join("icons").join(SMARTUI_THEME).join("scalable/apps")
}

pub fn smartui_icon(apps: &Path, name: &str) -> PathBuf {
    apps.join(format!("{}.svg", smartui_slug(name)))
}

/// Contextes du pack de fichiers et d'emplacements du thème SmartUI
/// (MLG-519), dossiers voisins de `scalable/apps`.
pub const SMARTUI_PACK: [&str; 2] = ["mimetypes", "places"];

/// Nom d'icône du pack, gardé tel quel (la recherche freedesktop des autres
/// applications le demande exact) : minuscules, chiffres, `.+_-`, sans point
/// en tête.
pub fn pack_name(name: &str) -> Option<&str> {
    (!name.is_empty()
        && !name.starts_with('.')
        && name.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'+' | b'_' | b'-')
        }))
    .then_some(name)
}

/// Icône SmartUI d'un nom : celle du pack (types de fichiers, emplacements,
/// si `pack`) d'abord, sinon celle d'une application (si `app`). Un nom du
/// pack peut aussi avoir été redessiné en icône d'application (raccourci du
/// bureau « Dossier personnel », ancienne icône `application-pdf`) : la
/// tuile carrée ne doit pas cacher l'icône du type.
pub fn smartui_find(apps: &Path, name: &str, pack: bool, app: bool) -> Option<PathBuf> {
    if pack
        && let Some(name) = pack_name(name)
        && let Some(scalable) = apps.parent()
        && let Some(found) = SMARTUI_PACK
            .iter()
            .map(|context| scalable.join(context).join(format!("{name}.svg")))
            .find(|p| p.is_file())
    {
        return Some(found);
    }
    let app = app.then(|| smartui_icon(apps, name))?;
    app.is_file().then_some(app)
}
