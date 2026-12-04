//! Publie les réglages effectifs utiles aux autres applications natives.

use crate::{apps, config::General, theme_engine::state};
use hyprdesk_theme_client::desktop::{self, Preferences};
use std::path::Path;

pub fn preferences(g: &General) -> Preferences {
    let terminal = apps::role("terminal")
        .and_then(|role| apps::command(role, &g.apps, &g.terminal))
        .and_then(|command| shlex::split(&command))
        .unwrap_or_default();
    Preferences {
        schema: desktop::SCHEMA,
        smartui: g.launcher.smartui,
        icon_theme: g.icon_theme.clone(),
        font: g.font.clone(),
        text_scale: g.text_scale.clamp(0.75, 2.0),
        language: g.language.clone(),
        terminal,
        index_socket: Some(crate::fileindex::proto::socket_path()),
        icons_stamp: crate::smartui::stamp(),
        smartui_pack: g.icon_pack,
    }
}

pub fn publish(path: &Path, preferences: &Preferences) -> anyhow::Result<()> {
    if Preferences::read(path).as_ref() != Some(preferences) {
        state::atomic_write(path, &serde_json::to_string_pretty(preferences)?)?;
    }
    Ok(())
}

static CHANGE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static PUBLICATION: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn next_change() -> u64 {
    CHANGE.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1
}

pub fn publish_change(change: u64, general: &General) -> anyhow::Result<()> {
    let _guard = PUBLICATION.lock().unwrap_or_else(|e| e.into_inner());
    if change == CHANGE.load(std::sync::atomic::Ordering::Relaxed) {
        publish(&desktop::published_path(), &preferences(general))?;
    }
    Ok(())
}
