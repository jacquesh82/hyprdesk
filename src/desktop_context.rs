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
        window_profile: Some(g.window_profile.as_str().into()),
        reduced_motion: g.reduced_motion,
    }
}

/// Un réglage publié a changé. Tout champ de [`preferences`] tiré des
/// réglages doit être ici, sinon les autres applications ne le voient qu'au
/// démarrage suivant.
pub fn changed(o: &General, n: &General) -> bool {
    o.launcher.smartui != n.launcher.smartui
        || o.icon_pack != n.icon_pack
        || o.icon_theme != n.icon_theme
        || o.font != n.font
        || o.text_scale != n.text_scale
        || o.language != n.language
        || o.terminal != n.terminal
        || o.apps.get("terminal") != n.apps.get("terminal")
        || o.window_profile != n.window_profile
        || o.reduced_motion != n.reduced_motion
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::window_profile::Profile;

    #[test]
    fn le_mouvement_reduit_est_publie_a_chaud() {
        let before = General::default();
        let after = General {
            reduced_motion: true,
            ..before.clone()
        };
        assert!(changed(&before, &after));
        assert!(!preferences(&before).reduced_motion);
        assert!(preferences(&after).reduced_motion);
    }

    /// MLG-648 : changer le profil de fenêtres republie, et le profil se
    /// relit tel que HyprFiles l'attend.
    #[test]
    fn le_profil_de_fenetres_est_publie_a_chaud() {
        let before = General::default();
        assert!(!changed(&before, &before.clone()));
        let dir = std::env::temp_dir().join(format!("hyprdesk-contexte-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("desktop.json");
        for (profile, name) in [
            (Profile::Macos, "macos"),
            (Profile::Windows, "windows"),
            (Profile::Hyprland, "hyprland"),
        ] {
            let after = General {
                window_profile: profile,
                ..before.clone()
            };
            assert_eq!(changed(&before, &after), profile != Profile::Hyprland);
            publish(&path, &preferences(&after)).unwrap();
            let read = Preferences::read(&path).unwrap();
            assert_eq!(read.window_profile.as_deref(), Some(name));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
