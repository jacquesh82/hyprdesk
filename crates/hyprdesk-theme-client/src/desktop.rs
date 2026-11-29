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
